//! Interactive Ratatui theme picker (`kiseki pick`) with lazy-loaded Gallery tab.

use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::{Arc, Once};
use std::time::Duration;

use crossterm::cursor::Show;
use crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use crossterm::execute;
use crossterm::terminal::{
    disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen,
};
use kiseki_types::{Appearance, Lang, Result};
use ratatui::backend::{Backend, CrosstermBackend};
use ratatui::layout::{Alignment, Constraint, Direction, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, List, ListItem, ListState, Paragraph, Wrap};
use ratatui::{Frame, Terminal};
use ratatui_image::picker::ProtocolType;
use ratatui_image::{FilterType, Resize, StatefulImage};

use crate::logo::{
    detect_color_mode, logo_ratatui_lines_for_mode, SwatchColors, ThemeSwatch, TuiColorMode,
};
use crate::preview_img::{
    center_rect, clear_kitty_graphics, detect_image_picker, sanitize_graphics_cells,
    PreviewImageFetcher, PreviewImageManager, PreviewImageSource, PreviewLookup, PreviewSlot,
};
use crate::{
    GalleryLoadState, GalleryPickerItem, PickerAction, PickerCategoryFilter, PickerInput,
    PickerSession, PickerTab,
};

pub(crate) type GalleryLoader =
    Arc<dyn Fn() -> Result<Vec<GalleryPickerItem>> + Send + Sync + 'static>;

static TUI_ACTIVE: AtomicBool = AtomicBool::new(false);
static PANIC_HOOK_INSTALLED: Once = Once::new();

fn restore_terminal_best_effort() {
    let _ = disable_raw_mode();
    let mut stdout = io::stdout();
    let _ = execute!(stdout, LeaveAlternateScreen, Show);
}

fn install_panic_hook() {
    PANIC_HOOK_INSTALLED.call_once(|| {
        let prev = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            // Works even under release `panic = "abort"`, where `Drop` does not run.
            if TUI_ACTIVE.swap(false, Ordering::SeqCst) {
                restore_terminal_best_effort();
            }
            prev(info);
        }));
    });
}

/// RAII terminal guard guaranteeing alternate screen & raw mode are restored,
/// including on panic under `panic = "abort"` release builds.
pub(crate) struct TerminalGuard {
    terminal: Terminal<CrosstermBackend<Box<dyn io::Write>>>,
    kitty_cleanup: bool,
    #[cfg(unix)]
    hangup: crate::tty::HangupGuard,
}

impl TerminalGuard {
    pub fn enter() -> Result<Self> {
        install_panic_hook();
        #[cfg(unix)]
        let hangup = crate::tty::HangupGuard::new()?;
        let writer: Box<dyn io::Write> = Box::new(io::stdout());
        let terminal = Terminal::new(CrosstermBackend::new(writer))?;
        enable_raw_mode()?;
        let mut guard = Self {
            terminal,
            kitty_cleanup: false,
            #[cfg(unix)]
            hangup,
        };
        TUI_ACTIVE.store(true, Ordering::SeqCst);
        #[cfg(unix)]
        crate::tty::configure_poll_reads()?;
        execute!(guard.terminal.backend_mut(), EnterAlternateScreen)?;
        guard.terminal.hide_cursor()?;
        guard.clear()?;
        Ok(guard)
    }

    pub fn set_kitty_cleanup(&mut self, enabled: bool) {
        self.kitty_cleanup = enabled;
    }

    pub fn clear(&mut self) -> Result<()> {
        // Note: intentionally do NOT send Kitty `a=d,d=A` here! Virtual
        // placements (`U=1`) disappear automatically when their placeholder
        // cells are overwritten, whereas deleting all Kitty images mid-session
        // invalidates `StatefulKitty` entries still cached in `PreviewImageManager`.
        // Full Kitty memory cleanup runs once in `Drop` on TUI exit.
        self.terminal.backend_mut().clear()?;
        self.terminal.swap_buffers();
        Ok(())
    }

    pub fn read_event(&mut self, timeout: Option<Duration>) -> Result<Option<Event>> {
        #[cfg(unix)]
        if !self.hangup.poll_event(timeout)? {
            return Ok(None);
        }
        #[cfg(not(unix))]
        if let Some(timeout) = timeout {
            if !event::poll(timeout)? {
                return Ok(None);
            }
        }
        Ok(Some(event::read()?))
    }

    pub fn draw<F>(&mut self, render: F) -> Result<()>
    where
        F: FnOnce(&mut Frame<'_>),
    {
        #[cfg(unix)]
        self.hangup.check()?;
        self.terminal.draw(render)?;
        Ok(())
    }
}

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        TUI_ACTIVE.store(false, Ordering::SeqCst);
        if self.kitty_cleanup {
            clear_kitty_graphics(self.terminal.backend_mut(), ProtocolType::Kitty);
        }
        let _ = disable_raw_mode();
        let _ = execute!(self.terminal.backend_mut(), LeaveAlternateScreen);
        if self.terminal.show_cursor().is_err() {
            *self.terminal.backend_mut() = CrosstermBackend::new(Box::new(io::sink()));
        }
    }
}

fn spawn_gallery_load(
    session: &mut PickerSession,
    loader: &Option<GalleryLoader>,
) -> Option<Receiver<Result<Vec<GalleryPickerItem>>>> {
    let load_fn = loader.as_ref()?.clone();
    session.set_gallery_state(GalleryLoadState::Loading);
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(load_fn());
    });
    Some(rx)
}

#[derive(Default)]
struct Spinner {
    tick: usize,
    visible: bool,
}

impl Spinner {
    fn symbol(&mut self, mode: TuiColorMode) -> &'static str {
        self.visible = true;
        mode.spinner(self.tick)
    }
}

pub(crate) fn run(
    session: &mut PickerSession,
    loader: Option<GalleryLoader>,
    preview_fetcher: Option<PreviewImageFetcher>,
    preview_cache_dir: Option<std::path::PathBuf>,
) -> Result<()> {
    let mut guard = TerminalGuard::enter()?;
    let color_mode = detect_color_mode();
    let mut preview_mgr = preview_fetcher.and_then(|fetcher| {
        let picker = detect_image_picker()?;
        if picker.protocol_type() == ProtocolType::Kitty {
            guard.set_kitty_cleanup(true);
        }
        Some(PreviewImageManager::new_with_cache(
            picker,
            fetcher,
            preview_cache_dir,
        ))
    });
    let mut search_mode = false;
    let mut lightbox = false;
    let mut last_had_image = false;
    let mut last_preview_src: Option<PreviewImageSource> = None;
    let mut gallery_rx: Option<Receiver<Result<Vec<GalleryPickerItem>>>> = None;
    let mut spinner = Spinner::default();
    let mut needs_redraw = true;

    loop {
        if let Some(rx) = gallery_rx.as_ref() {
            let state = match rx.try_recv() {
                Ok(Ok(items)) => Some(GalleryLoadState::Ready(items)),
                Ok(Err(error)) => Some(GalleryLoadState::Failed(error.to_string())),
                Err(TryRecvError::Disconnected) => Some(GalleryLoadState::Failed(
                    "gallery loader exited unexpectedly".to_string(),
                )),
                Err(TryRecvError::Empty) => None,
            };
            if let Some(state) = state {
                session.set_gallery_state(state);
                gallery_rx = None;
                needs_redraw = true;
            }
        }

        if let Some(mgr) = preview_mgr.as_mut() {
            let current_preview = session.current_preview_source();
            if current_preview != last_preview_src {
                if let Some(src) = current_preview.as_ref() {
                    mgr.request(src.clone());
                }
            }
            let preview_changed = mgr.poll();
            let now_has_image = current_preview
                .as_ref()
                .is_some_and(|src| matches!(mgr.get_mut(src), PreviewLookup::Ready(_)));
            needs_redraw |= preview_changed && !last_had_image && current_preview.is_some();
            if (needs_redraw || preview_changed) && now_has_image && !mgr.has_pending_work() {
                for neighbor in session.adjacent_local_preview_sources() {
                    mgr.prefetch(neighbor);
                    if mgr.has_pending_work() {
                        break;
                    }
                }
            }
            // Clear graphics buffer when switching between non-virtual graphics
            // images (iTerm2 / Sixel) or leaving an image for a text fallback.
            // Kitty virtual placements (`U=1`) and Halfblocks overwrite cleanly
            // via normal Ratatui cell diffing without needing a full clear.
            let needs_clear = matches!(
                mgr.protocol_type(),
                ProtocolType::Iterm2 | ProtocolType::Sixel
            ) && last_had_image
                && (!now_has_image || last_preview_src != current_preview);
            if needs_clear {
                guard.clear()?;
                needs_redraw = true;
            }
            last_had_image = now_has_image;
            last_preview_src = current_preview;
        }

        if needs_redraw {
            spinner.visible = false;
            guard.draw(|frame| {
                draw_picker(
                    frame,
                    session,
                    search_mode,
                    lightbox,
                    color_mode,
                    &mut spinner,
                    preview_mgr.as_mut(),
                )
            })?;
            needs_redraw = false;
        }

        let pending = gallery_rx.is_some()
            || preview_mgr
                .as_ref()
                .is_some_and(PreviewImageManager::has_pending_work);
        let timeout = pending.then_some(Duration::from_millis(45));
        let key = match guard.read_event(timeout)? {
            None if spinner.visible => {
                spinner.tick = spinner.tick.wrapping_add(1);
                needs_redraw = true;
                continue;
            }
            Some(Event::Resize(..)) => {
                needs_redraw = true;
                continue;
            }
            Some(Event::Key(key)) if key.kind != KeyEventKind::Release => key,
            _ => continue,
        };
        if key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL) {
            session.cancel();
            return Ok(());
        }

        let view = |session: &PickerSession, search_mode, lightbox| {
            (
                session.tab(),
                session.cursor(),
                session.gallery_cursor(),
                session.gallery_sort(),
                session.category_filter(),
                session.query().len(),
                search_mode,
                lightbox,
            )
        };
        let before = view(session, search_mode, lightbox);
        let input = if matches!(key.code, KeyCode::Tab | KeyCode::BackTab) {
            if !session.gallery_enabled() {
                continue;
            }
            search_mode = false;
            guard.clear()?;
            Some(PickerInput::SwitchTab)
        } else if lightbox {
            match key.code {
                KeyCode::Esc | KeyCode::Char('p') | KeyCode::Char(' ') | KeyCode::Char('q') => {
                    lightbox = false;
                    guard.clear()?;
                    None
                }
                KeyCode::Up | KeyCode::Char('k') | KeyCode::Left => Some(PickerInput::Up),
                KeyCode::Down | KeyCode::Char('j') | KeyCode::Right => Some(PickerInput::Down),
                KeyCode::Home | KeyCode::Char('g') => Some(PickerInput::Home),
                KeyCode::End | KeyCode::Char('G') => Some(PickerInput::End),
                KeyCode::Enter => Some(PickerInput::Enter),
                _ => continue,
            }
        } else if search_mode {
            match key.code {
                KeyCode::Esc => {
                    session.clear_query();
                    search_mode = false;
                    None
                }
                KeyCode::Enter => {
                    search_mode = false;
                    None
                }
                KeyCode::Up => Some(PickerInput::Up),
                KeyCode::Down => Some(PickerInput::Down),
                KeyCode::Backspace => Some(PickerInput::Backspace),
                KeyCode::Char('u' | 'w') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                    session.clear_query();
                    None
                }
                KeyCode::Char(ch)
                    if !key
                        .modifiers
                        .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
                {
                    Some(PickerInput::Char(ch))
                }
                _ => continue,
            }
        } else {
            match key.code {
                KeyCode::Up | KeyCode::Char('k') => Some(PickerInput::Up),
                KeyCode::Down | KeyCode::Char('j') => Some(PickerInput::Down),
                KeyCode::Home | KeyCode::Char('g') => Some(PickerInput::Home),
                KeyCode::End | KeyCode::Char('G') => Some(PickerInput::End),
                KeyCode::Enter => Some(PickerInput::Enter),
                KeyCode::Char('p') | KeyCode::Char(' ') if preview_mgr.is_some() => {
                    lightbox = true;
                    guard.clear()?;
                    None
                }
                KeyCode::Char('s') if session.tab() == PickerTab::Gallery => {
                    Some(PickerInput::CycleSort)
                }
                KeyCode::Char('r')
                    if session.tab() == PickerTab::Gallery
                        && matches!(session.gallery_state(), GalleryLoadState::Failed(_)) =>
                {
                    if gallery_rx.is_none() {
                        gallery_rx = spawn_gallery_load(session, &loader);
                        needs_redraw = gallery_rx.is_some();
                    }
                    None
                }
                KeyCode::Char('f') | KeyCode::Right => Some(PickerInput::CycleCategory),
                KeyCode::Left => Some(PickerInput::PrevCategory),
                KeyCode::Esc => {
                    if !session.query().is_empty() {
                        session.clear_query();
                        None
                    } else {
                        let empty = match session.tab() {
                            PickerTab::Local => session.visible_indices().is_empty(),
                            PickerTab::Gallery => session.visible_gallery_indices().is_empty(),
                        };
                        if empty && session.category_filter() != PickerCategoryFilter::All {
                            session.reset_category_filter();
                            None
                        } else {
                            Some(PickerInput::Cancel)
                        }
                    }
                }
                KeyCode::Char('q') => Some(PickerInput::Cancel),
                KeyCode::Char('/') => {
                    search_mode = true;
                    None
                }
                KeyCode::Backspace if !session.query().is_empty() => Some(PickerInput::Backspace),
                _ => continue,
            }
        };

        if let Some(input) = input {
            let action = session.handle(input);
            // Lazily spawn the gallery index load the first time the user enters Gallery.
            if session.tab() == PickerTab::Gallery
                && matches!(session.gallery_state(), GalleryLoadState::Idle)
                && gallery_rx.is_none()
            {
                gallery_rx = spawn_gallery_load(session, &loader);
            }
            match action {
                PickerAction::Select(_)
                | PickerAction::InstallGallery(_)
                | PickerAction::Cancel => return Ok(()),
                PickerAction::Preview(_) | PickerAction::None => {}
            }
        }
        needs_redraw |= before != view(session, search_mode, lightbox);
    }
}

fn draw_picker(
    frame: &mut Frame<'_>,
    session: &PickerSession,
    search_mode: bool,
    lightbox: bool,
    color_mode: TuiColorMode,
    spinner: &mut Spinner,
    preview_mgr: Option<&mut PreviewImageManager>,
) {
    let area = frame.area();
    let lang = session.lang();
    let swatch = session.active_swatch();
    let pal = swatch.for_mode(color_mode);

    let mut title_spans = vec![
        Span::raw(" "),
        Span::styled(
            "KISEKI",
            Style::default().fg(pal.accent).add_modifier(Modifier::BOLD),
        ),
        Span::styled(" · ", Style::default().fg(pal.muted)),
    ];
    if session.gallery_enabled() {
        let local_style = if session.tab() == PickerTab::Local {
            Style::default().fg(pal.accent).add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(pal.muted)
        };
        let gallery_style = if session.tab() == PickerTab::Gallery {
            Style::default().fg(pal.accent).add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(pal.muted)
        };
        title_spans.push(Span::styled(
            match lang {
                Lang::Zh => format!("本地主题 ({})", session.items().len()),
                Lang::En => format!("Local ({})", session.items().len()),
            },
            local_style,
        ));
        title_spans.push(Span::styled("  │  ", Style::default().fg(pal.muted)));
        let gallery_label = match (session.gallery_state(), lang) {
            (GalleryLoadState::Ready(list), Lang::Zh) => format!("✦ 社区市场 ({})", list.len()),
            (GalleryLoadState::Ready(list), Lang::En) => format!("✦ Gallery ({})", list.len()),
            (GalleryLoadState::Loading, Lang::Zh) => "✦ 社区市场 (加载中...)".to_string(),
            (GalleryLoadState::Loading, Lang::En) => "✦ Gallery (loading...)".to_string(),
            (_, Lang::Zh) => "✦ 社区市场 [Tab]".to_string(),
            (_, Lang::En) => "✦ Gallery [Tab]".to_string(),
        };
        title_spans.push(Span::styled(gallery_label, gallery_style));
        title_spans.push(Span::raw(" "));
    } else {
        title_spans.push(Span::styled(
            lang.pick("主题选择器 ", "Theme Picker "),
            Style::default().fg(pal.fg),
        ));
    }

    let outer = Block::default()
        .style(color_mode.frame_style(&swatch))
        .borders(Borders::ALL)
        .border_type(color_mode.border_type())
        .border_style(Style::default().fg(pal.border))
        .title(Line::from(title_spans))
        .title_bottom(
            Line::from(vec![Span::styled(
                " kisekiterm.dev ",
                Style::default().fg(pal.muted),
            )])
            .alignment(Alignment::Right),
        );

    let inner = outer.inner(area);
    frame.render_widget(outer, area);

    if inner.height < 6 || inner.width < 24 {
        let fallback = Paragraph::new(lang.pick(
            "窗口过小，请拉宽终端后重试（Esc 退出）",
            "Window too small — widen terminal (Esc to quit)",
        ))
        .style(Style::default().fg(pal.fg));
        frame.render_widget(fallback, inner);
        return;
    }

    if lightbox {
        draw_lightbox(frame, inner, session, &swatch, &pal, spinner, preview_mgr);
        return;
    }

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(4), Constraint::Length(2)])
        .split(inner);

    let main_area = chunks[0];
    let footer_area = chunks[1];
    let preview_available = preview_mgr.is_some();

    let list_area = if main_area.width >= 82 {
        let left_width = if preview_available && main_area.width >= 104 {
            (main_area.width * 40 / 100).clamp(38, 48)
        } else if preview_available && main_area.width >= 94 {
            34
        } else {
            28
        };
        let cols = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Length(left_width), Constraint::Min(46)])
            .split(main_area);
        draw_brand_panel(frame, cols[0], session, &swatch, &pal, spinner, preview_mgr);
        cols[1]
    } else {
        main_area
    };
    match session.tab() {
        PickerTab::Local => {
            draw_local_list_panel(frame, list_area, session, search_mode, &swatch, &pal)
        }
        PickerTab::Gallery => draw_gallery_list_panel(
            frame,
            list_area,
            session,
            search_mode,
            &swatch,
            &pal,
            spinner,
        ),
    }

    draw_footer(
        frame,
        footer_area,
        session,
        search_mode,
        preview_available,
        &pal,
    );
}

fn draw_brand_panel(
    frame: &mut Frame<'_>,
    area: Rect,
    session: &PickerSession,
    swatch: &ThemeSwatch,
    pal: &SwatchColors,
    spinner: &mut Spinner,
    mut preview_mgr: Option<&mut PreviewImageManager>,
) {
    let lang = session.lang();
    let preview_src = session.current_preview_source();
    let proto_label = preview_mgr.as_ref().map(|m| m.protocol_label());
    let has_ready_image = match (&mut preview_mgr, &preview_src) {
        (Some(mgr), Some(src)) => matches!(mgr.get_mut(src), PreviewLookup::Ready(_)),
        _ => false,
    };
    let is_loading_image = match (&mut preview_mgr, &preview_src) {
        (Some(mgr), Some(src)) => matches!(mgr.get_mut(src), PreviewLookup::Loading),
        _ => false,
    };

    let top_height = if has_ready_image {
        ((area.height as usize) * 52 / 100).clamp(11, 17) as u16
    } else if is_loading_image {
        13
    } else {
        12
    };

    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(top_height), Constraint::Min(3)])
        .split(area);

    if has_ready_image {
        if let (Some(mgr), Some(src)) = (preview_mgr, preview_src.as_ref()) {
            let label = proto_label.unwrap_or("Preview");
            let preview_block = Block::default()
                .borders(Borders::ALL)
                .border_type(pal.mode.border_type())
                .border_style(Style::default().fg(pal.border))
                .title(Span::styled(
                    lang.pick(" 实机截图 [p 大图] ", " Preview [p zoom] "),
                    Style::default().fg(pal.accent),
                ))
                .title_bottom(
                    Line::from(Span::styled(
                        format!(" {label} "),
                        Style::default().fg(pal.muted),
                    ))
                    .alignment(Alignment::Right),
                );
            let img_inner = preview_block.inner(rows[0]);
            frame.render_widget(preview_block, rows[0]);
            if let PreviewLookup::Ready(proto) = mgr.get_mut(src) {
                if img_inner.width >= 4 && img_inner.height >= 2 {
                    let resize = Resize::Fit(Some(FilterType::Triangle));
                    let fitted = proto.size_for(resize.clone(), img_inner.as_size());
                    let target = center_rect(img_inner, fitted.width, fitted.height);
                    frame.render_stateful_widget(
                        StatefulImage::new().resize(resize),
                        target,
                        proto,
                    );
                    sanitize_graphics_cells(frame.buffer_mut(), target);
                }
            }
        }
    } else {
        let mut logo_lines = logo_ratatui_lines_for_mode(swatch, pal.mode);
        for line in &mut logo_lines {
            *line = line.clone().alignment(Alignment::Center);
        }
        if is_loading_image {
            let spinner = spinner.symbol(pal.mode);
            logo_lines.push(
                Line::from(Span::styled(
                    match lang {
                        Lang::Zh => format!("{spinner} 加载实机截图中..."),
                        Lang::En => format!("{spinner} Loading screenshot..."),
                    },
                    Style::default().fg(pal.secondary),
                ))
                .alignment(Alignment::Center),
            );
        }
        frame.render_widget(Paragraph::new(logo_lines), rows[0]);
    }

    let mut meta_lines = Vec::new();
    match session.tab() {
        PickerTab::Local => {
            if let Some(item) = session.current() {
                push_swatch_header(&mut meta_lines, &item.name, item.appearance, pal);
                if item.id.starts_with('@') {
                    meta_lines.push(
                        Line::from(Span::styled(
                            item.id.clone(),
                            Style::default().fg(pal.accent),
                        ))
                        .alignment(Alignment::Center),
                    );
                }
                let mut badge_parts = vec![format!("[{}]", item.category.short_badge())];
                if let Some(ver) = item.version.as_deref().filter(|v| !v.is_empty()) {
                    badge_parts.push(format!("v{ver}"));
                }
                if item.has_wallpaper {
                    badge_parts.push(lang.pick("壁纸", "Wallpaper").to_string());
                }
                if item.has_shader {
                    badge_parts.push("Shader".to_string());
                }
                meta_lines.push(
                    Line::from(Span::styled(
                        badge_parts.join(" · "),
                        Style::default().fg(pal.secondary),
                    ))
                    .alignment(Alignment::Center),
                );
                let mut credit_parts = Vec::new();
                if let Some(author) = item.author.as_deref().filter(|a| !a.is_empty()) {
                    credit_parts.push(format!("by {author}"));
                }
                if let Some(lic) = item.license.as_deref().filter(|l| !l.is_empty()) {
                    credit_parts.push(lic.to_string());
                }
                if !credit_parts.is_empty() {
                    meta_lines.push(
                        Line::from(Span::styled(
                            credit_parts.join(" · "),
                            Style::default().fg(pal.fg),
                        ))
                        .alignment(Alignment::Center),
                    );
                }
                if !item.tuned_for.is_empty() {
                    meta_lines.push(
                        Line::from(Span::styled(
                            format!(
                                "{}: {}",
                                session.lang().pick("精调", "Tuned"),
                                item.tuned_for.join(", ")
                            ),
                            Style::default().fg(pal.tertiary),
                        ))
                        .alignment(Alignment::Center),
                    );
                }
                if let Some(ap) = item.agent_preview {
                    let surface_txt = if ap.transparent {
                        session
                            .lang()
                            .pick("透底 transparent", "surface: transparent")
                    } else {
                        session.lang().pick("实心 solid", "surface: solid")
                    };
                    meta_lines.push(
                        Line::from(Span::styled(surface_txt, Style::default().fg(pal.muted)))
                            .alignment(Alignment::Center),
                    );
                    if pal.mode != TuiColorMode::Plain {
                        meta_lines.push(
                            Line::from(vec![
                                Span::styled("MD ", Style::default().fg(pal.muted)),
                                Span::styled("██", Style::default().fg(pal.map(ap.heading))),
                                Span::styled("██", Style::default().fg(pal.map(ap.code))),
                                Span::styled(" ± ", Style::default().fg(pal.muted)),
                                Span::styled("██", Style::default().fg(pal.map(ap.diff_add))),
                                Span::styled("██", Style::default().fg(pal.map(ap.diff_del))),
                                Span::styled(" AI ", Style::default().fg(pal.muted)),
                                Span::styled("██", Style::default().fg(pal.map(ap.assistant))),
                                Span::styled("██", Style::default().fg(pal.map(ap.thinking))),
                                Span::styled("██", Style::default().fg(pal.map(ap.permission))),
                            ])
                            .alignment(Alignment::Center),
                        );
                    }
                }
                if let Some(sub) = &item.subtitle {
                    meta_lines.push(Line::raw(""));
                    meta_lines.push(
                        Line::from(Span::styled(sub.clone(), Style::default().fg(pal.muted)))
                            .alignment(Alignment::Center),
                    );
                }
            }
        }
        PickerTab::Gallery => {
            if let Some(item) = session.current_gallery() {
                push_swatch_header(&mut meta_lines, &item.name, item.appearance, pal);
                meta_lines.push(
                    Line::from(Span::styled(
                        item.id.clone(),
                        Style::default().fg(pal.accent),
                    ))
                    .alignment(Alignment::Center),
                );
                meta_lines.push(
                    Line::from(Span::styled(
                        format!("★ {}  ↓ {}  v{}", item.stars, item.downloads, item.version),
                        Style::default().fg(pal.star),
                    ))
                    .alignment(Alignment::Center),
                );
                let mut caps = vec![format!("[{}]", item.category.short_badge())];
                if item.has_wallpaper {
                    caps.push(session.lang().pick("壁纸", "Wallpaper").to_string());
                }
                if item.has_shader {
                    caps.push("Shader".to_string());
                }
                if !item.wcag_grade.is_empty() {
                    caps.push(item.wcag_grade.clone());
                }
                meta_lines.push(
                    Line::from(Span::styled(
                        caps.join(" · "),
                        Style::default().fg(pal.secondary),
                    ))
                    .alignment(Alignment::Center),
                );
                let mut credit_parts = Vec::new();
                if !item.author.is_empty() {
                    credit_parts.push(format!("by {}", item.author));
                }
                if !item.license.is_empty() {
                    credit_parts.push(item.license.clone());
                }
                if !credit_parts.is_empty() {
                    meta_lines.push(
                        Line::from(Span::styled(
                            credit_parts.join(" · "),
                            Style::default().fg(pal.fg),
                        ))
                        .alignment(Alignment::Center),
                    );
                }
                if !item.repo.is_empty() {
                    meta_lines.push(
                        Line::from(Span::styled(
                            item.repo.clone(),
                            Style::default().fg(pal.muted),
                        ))
                        .alignment(Alignment::Center),
                    );
                }
                if !item.subtitle.is_empty() {
                    meta_lines.push(Line::raw(""));
                    meta_lines.push(
                        Line::from(Span::styled(
                            item.subtitle.clone(),
                            Style::default().fg(pal.muted),
                        ))
                        .alignment(Alignment::Center),
                    );
                }
            }
        }
    }

    let meta = Paragraph::new(meta_lines).wrap(Wrap { trim: true });
    frame.render_widget(meta, rows[1]);
}

fn draw_lightbox(
    frame: &mut Frame<'_>,
    area: Rect,
    session: &PickerSession,
    swatch: &ThemeSwatch,
    pal: &SwatchColors,
    spinner: &mut Spinner,
    preview_mgr: Option<&mut PreviewImageManager>,
) {
    let lang = session.lang();
    let modal_w = (area.width.saturating_mul(94) / 100).max(area.width.min(40));
    let modal_h = (area.height.saturating_mul(94) / 100).max(area.height.min(12));
    let modal = center_rect(area, modal_w, modal_h);
    frame.render_widget(Clear, modal);

    let (title_text, id_text, meta_bar, subtitle_text, action_label) = match session.tab() {
        PickerTab::Local => match session.current() {
            Some(item) => {
                let mut parts = Vec::new();
                if let Some(author) = item.author.as_deref().filter(|a| !a.is_empty()) {
                    parts.push(format!("by {author}"));
                }
                if let Some(ver) = item.version.as_deref().filter(|v| !v.is_empty()) {
                    parts.push(format!("v{ver}"));
                }
                if let Some(lic) = item.license.as_deref().filter(|l| !l.is_empty()) {
                    parts.push(lic.to_string());
                }
                parts.push(format!("[{}]", item.category.short_badge()));
                if item.has_wallpaper {
                    parts.push(lang.pick("壁纸", "Wallpaper").to_string());
                }
                if item.has_shader {
                    parts.push("Shader".to_string());
                }
                (
                    item.name.clone(),
                    item.id.clone(),
                    parts.join(" · "),
                    item.subtitle.clone().unwrap_or_default(),
                    lang.pick("Enter 应用主题", "Enter apply"),
                )
            }
            None => (
                String::new(),
                String::new(),
                String::new(),
                String::new(),
                "",
            ),
        },
        PickerTab::Gallery => match session.current_gallery() {
            Some(item) => {
                let mut parts = Vec::new();
                if !item.author.is_empty() {
                    parts.push(format!("by {}", item.author));
                }
                parts.push(format!("v{}", item.version));
                if !item.license.is_empty() {
                    parts.push(item.license.clone());
                }
                parts.push(format!("★ {}", item.stars));
                parts.push(format!("↓ {}", item.downloads));
                if !item.repo.is_empty() {
                    parts.push(item.repo.clone());
                }
                if item.has_wallpaper {
                    parts.push(lang.pick("壁纸", "Wallpaper").to_string());
                }
                if item.has_shader {
                    parts.push("Shader".to_string());
                }
                if !item.wcag_grade.is_empty() {
                    parts.push(item.wcag_grade.clone());
                }
                (
                    item.name.clone(),
                    item.id.clone(),
                    parts.join(" · "),
                    item.subtitle.clone(),
                    if item.installed {
                        lang.pick("Enter 启用主题", "Enter activate")
                    } else {
                        lang.pick("Enter 安装并启用", "Enter install & apply")
                    },
                )
            }
            None => (
                String::new(),
                String::new(),
                String::new(),
                String::new(),
                "",
            ),
        },
    };

    let proto_badge = preview_mgr
        .as_ref()
        .map(|m| m.protocol_label())
        .unwrap_or("Text");

    let block = Block::default()
        .style(pal.mode.frame_style(swatch))
        .borders(Borders::ALL)
        .border_type(pal.mode.border_type())
        .border_style(Style::default().fg(pal.accent))
        .title(Line::from(vec![
            Span::styled(" ✦ ", Style::default().fg(pal.accent)),
            Span::styled(
                title_text,
                Style::default().fg(pal.fg).add_modifier(Modifier::BOLD),
            ),
            Span::styled(format!(" ({id_text}) "), Style::default().fg(pal.muted)),
        ]))
        .title_bottom(
            Line::from(Span::styled(
                format!(" {proto_badge} "),
                Style::default().fg(pal.secondary),
            ))
            .alignment(Alignment::Right),
        );

    let inner = block.inner(modal);
    frame.render_widget(block, modal);

    let caption_height = if subtitle_text.is_empty() { 3 } else { 4 };
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(6), Constraint::Length(caption_height)])
        .split(inner);

    let canvas = rows[0];
    let caption_area = rows[1];
    let preview_src = session.current_preview_source();

    match (preview_mgr, preview_src.as_ref()) {
        (Some(mgr), Some(src)) => match mgr.get_mut_for_slot(src, PreviewSlot::Lightbox) {
            PreviewLookup::Ready(proto) => {
                if canvas.width >= 6 && canvas.height >= 4 {
                    let resize = Resize::Fit(Some(FilterType::Triangle));
                    let fitted = proto.size_for(resize.clone(), canvas.as_size());
                    let target = center_rect(canvas, fitted.width, fitted.height);
                    frame.render_stateful_widget(
                        StatefulImage::new().resize(resize),
                        target,
                        proto,
                    );
                    sanitize_graphics_cells(frame.buffer_mut(), target);
                }
            }
            PreviewLookup::Loading => {
                let spinner = spinner.symbol(pal.mode);
                let msg = Paragraph::new(vec![
                    Line::raw(""),
                    Line::from(Span::styled(
                        match lang {
                            Lang::Zh => format!("{spinner} 正在加载高分辨率实机截图..."),
                            Lang::En => format!("{spinner} Loading theme screenshot..."),
                        },
                        Style::default().fg(pal.secondary),
                    ))
                    .alignment(Alignment::Center),
                ]);
                frame.render_widget(msg, canvas);
            }
            PreviewLookup::Unavailable => {
                let msg = Paragraph::new(vec![
                    Line::raw(""),
                    Line::from(Span::styled(
                        lang.pick(
                            "该主题暂未附带实机截图预览（previews/preview.png）",
                            "No preview screenshot available for this theme",
                        ),
                        Style::default().fg(pal.muted),
                    ))
                    .alignment(Alignment::Center),
                ]);
                frame.render_widget(msg, canvas);
            }
        },
        _ => {
            let msg = Paragraph::new(vec![
                Line::raw(""),
                Line::from(Span::styled(
                    lang.pick(
                        "该主题暂未附带实机截图预览",
                        "No preview screenshot available for this theme",
                    ),
                    Style::default().fg(pal.muted),
                ))
                .alignment(Alignment::Center),
            ]);
            frame.render_widget(msg, canvas);
        }
    }

    let hint = match lang {
        Lang::Zh => format!("↑/↓ 切换主题 · {action_label} · Tab 切换列表 · p/Space/Esc 关闭大图"),
        Lang::En => format!("↑/↓ prev/next · {action_label} · Tab switch tab · p/Space/Esc close"),
    };
    let mut caption_lines =
        vec![
            Line::from(Span::styled(meta_bar, Style::default().fg(pal.secondary)))
                .alignment(Alignment::Center),
        ];
    if !subtitle_text.is_empty() {
        caption_lines.push(
            Line::from(Span::styled(subtitle_text, Style::default().fg(pal.fg)))
                .alignment(Alignment::Center),
        );
    }
    caption_lines.push(
        Line::from(Span::styled(hint, Style::default().fg(pal.muted))).alignment(Alignment::Center),
    );
    let caption = Paragraph::new(caption_lines).block(
        Block::default()
            .borders(Borders::TOP)
            .border_style(Style::default().fg(pal.surface)),
    );
    frame.render_widget(caption, caption_area);
}

fn format_id_col(id: &str, width: usize) -> String {
    let char_len = id.chars().count();
    if char_len <= width {
        format!("{id:<width$}")
    } else if width > 1 {
        let truncated: String = id.chars().take(width - 1).collect();
        format!("{truncated}…")
    } else {
        id.chars().take(width).collect()
    }
}

fn push_swatch_header(
    lines: &mut Vec<Line<'static>>,
    name: &str,
    appearance: Appearance,
    pal: &SwatchColors,
) {
    let appearance_tag = match appearance {
        Appearance::Dark => "DARK",
        Appearance::Light => "LIGHT",
    };
    lines.push(
        Line::from(vec![
            Span::styled(
                name.to_string(),
                Style::default().fg(pal.fg).add_modifier(Modifier::BOLD),
            ),
            Span::raw(" "),
            Span::styled(
                format!("[{appearance_tag}]"),
                Style::default().fg(pal.muted),
            ),
        ])
        .alignment(Alignment::Center),
    );
    if pal.mode != TuiColorMode::Plain {
        lines.push(
            Line::from(vec![
                Span::styled("██", Style::default().fg(pal.accent)),
                Span::raw(" "),
                Span::styled("██", Style::default().fg(pal.secondary)),
                Span::raw(" "),
                Span::styled("██", Style::default().fg(pal.tertiary)),
                Span::raw(" "),
                Span::styled("██", Style::default().fg(pal.star)),
                Span::raw(" "),
                Span::styled("██", Style::default().fg(pal.green)),
            ])
            .alignment(Alignment::Center),
        );
    }
}

fn draw_search_bar(
    frame: &mut Frame<'_>,
    area: Rect,
    query: &str,
    search_mode: bool,
    pal: &SwatchColors,
    lang: Lang,
) {
    let search_border = if search_mode { pal.accent } else { pal.muted };
    let search_text = if search_mode {
        format!("/ {query}_")
    } else {
        format!("/ {query}")
    };
    let search = Paragraph::new(search_text)
        .style(Style::default().fg(pal.fg))
        .block(
            Block::default()
                .borders(Borders::ALL)
                .border_type(pal.mode.border_type())
                .border_style(Style::default().fg(search_border))
                .title(lang.pick(" 搜索主题 ", " Search Themes ")),
        );
    frame.render_widget(search, area);
}

fn draw_local_list_panel(
    frame: &mut Frame<'_>,
    area: Rect,
    session: &PickerSession,
    search_mode: bool,
    swatch: &ThemeSwatch,
    pal: &SwatchColors,
) {
    let lang = session.lang();
    let constraints = if search_mode || !session.query().is_empty() {
        vec![Constraint::Length(3), Constraint::Min(3)]
    } else {
        vec![Constraint::Length(0), Constraint::Min(3)]
    };
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints(constraints)
        .split(area);

    if rows[0].height > 0 {
        draw_search_bar(frame, rows[0], session.query(), search_mode, pal, lang);
    }

    let id_col = if area.width >= 68 {
        24
    } else if area.width >= 56 {
        20
    } else {
        15
    };
    let visible = session.visible_indices();
    let mut selected_row = None;
    let list_items: Vec<ListItem<'static>> = visible
        .iter()
        .enumerate()
        .map(|(row_idx, &item_idx)| {
            let item = &session.items()[item_idx];
            let is_cur = item_idx == session.cursor();
            if is_cur {
                selected_row = Some(row_idx);
            }
            let pointer = if is_cur { "▸ " } else { "  " };
            let active_dot = if item.active { "● " } else { "○ " };
            let dot_style = if item.active {
                Style::default().fg(pal.green)
            } else {
                Style::default().fg(pal.muted)
            };
            let title_style = if is_cur {
                Style::default().fg(pal.accent).add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(pal.fg)
            };
            let badge = item
                .badge
                .as_deref()
                .map(|b| format!(" [{b}]"))
                .unwrap_or_default();

            let mut line1 = vec![
                Span::styled(pointer, Style::default().fg(pal.accent)),
                Span::styled(active_dot, dot_style),
                Span::styled(format_id_col(&item.id, id_col), title_style),
                Span::raw(" "),
            ];
            if pal.mode != TuiColorMode::Plain {
                let item_pal = item.swatch.for_mode(pal.mode);
                line1.push(Span::styled("█", Style::default().fg(item_pal.accent)));
                line1.push(Span::styled("█", Style::default().fg(item_pal.secondary)));
                line1.push(Span::styled("█", Style::default().fg(item_pal.star)));
                line1.push(Span::raw("  "));
            } else {
                line1.push(Span::raw(" "));
            }
            line1.push(Span::styled(
                format!("[{}] ", item.category.short_badge()),
                Style::default().fg(pal.tertiary),
            ));
            line1.push(Span::styled(item.name.clone(), Style::default().fg(pal.fg)));
            line1.push(Span::styled(badge, Style::default().fg(pal.muted)));
            ListItem::new(Line::from(line1))
        })
        .collect();

    let cat_label = session.category_filter().label_for(lang);
    let count_title = match lang {
        Lang::Zh => format!(
            " 本地主题 ({}/{}) · 分类: {} [f] ",
            visible.len(),
            session.items().len(),
            cat_label
        ),
        Lang::En => format!(
            " Local Themes ({}/{}) · Category: {} [f] ",
            visible.len(),
            session.items().len(),
            cat_label
        ),
    };
    let list_block = Block::default()
        .borders(Borders::ALL)
        .border_type(pal.mode.border_type())
        .border_style(Style::default().fg(pal.border))
        .title(Span::styled(count_title, Style::default().fg(pal.fg)));

    if list_items.is_empty() {
        let empty = Paragraph::new(lang.pick(
            "未找到匹配的主题，按 Esc 清除筛选条件",
            "No matching themes. Press Esc to clear filter.",
        ))
        .style(Style::default().fg(pal.muted))
        .wrap(Wrap { trim: true })
        .block(list_block);
        frame.render_widget(empty, rows[1]);
        return;
    }

    let list = List::new(list_items)
        .block(list_block)
        .highlight_style(pal.mode.highlight_style(swatch));
    let mut state = ListState::default();
    state.select(selected_row);
    frame.render_stateful_widget(list, rows[1], &mut state);
}

fn draw_gallery_list_panel(
    frame: &mut Frame<'_>,
    area: Rect,
    session: &PickerSession,
    search_mode: bool,
    swatch: &ThemeSwatch,
    pal: &SwatchColors,
    spinner: &mut Spinner,
) {
    let lang = session.lang();
    let constraints = if search_mode || !session.query().is_empty() {
        vec![Constraint::Length(3), Constraint::Min(3)]
    } else {
        vec![Constraint::Length(0), Constraint::Min(3)]
    };
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints(constraints)
        .split(area);

    if rows[0].height > 0 {
        draw_search_bar(frame, rows[0], session.query(), search_mode, pal, lang);
    }

    let sort_label = session.gallery_sort().label_for(lang);
    let list_block = |title: String| {
        Block::default()
            .borders(Borders::ALL)
            .border_type(pal.mode.border_type())
            .border_style(Style::default().fg(pal.border))
            .title(Span::styled(title, Style::default().fg(pal.fg)))
    };

    match session.gallery_state() {
        GalleryLoadState::Idle | GalleryLoadState::Loading => {
            let spinner = spinner.symbol(pal.mode);
            let text = match lang {
                Lang::Zh => format!(
                    "\n  {spinner} 正在从 Kiseki Gallery 加载社区主题索引...\n\n  按 Tab 可随时切回本地主题。"
                ),
                Lang::En => format!(
                    "\n  {spinner} Loading community themes from Kiseki Gallery...\n\n  Press Tab anytime to return to Local themes."
                ),
            };
            let title = match lang {
                Lang::Zh => format!(" ✦ 社区市场 · 排序: {sort_label} "),
                Lang::En => format!(" ✦ Gallery · Sort: {sort_label} "),
            };
            let msg = Paragraph::new(text)
                .style(Style::default().fg(pal.muted))
                .wrap(Wrap { trim: true })
                .block(list_block(title));
            frame.render_widget(msg, rows[1]);
        }
        GalleryLoadState::Failed(err) => {
            let text = match lang {
                Lang::Zh => format!(
                    "\n  暂无法加载社区市场索引：\n  {err}\n\n  按 r 重试，或检查网络/代理、运行 `kiseki gallery refresh`，按 Tab 返回本地主题。"
                ),
                Lang::En => format!(
                    "\n  Unable to load Gallery index:\n  {err}\n\n  Press r to retry, check network/proxy or run `kiseki gallery refresh`. Press Tab for Local."
                ),
            };
            let msg = Paragraph::new(text)
                .style(Style::default().fg(pal.muted))
                .wrap(Wrap { trim: true })
                .block(list_block(
                    lang.pick(" ✦ 社区市场 (离线) ", " ✦ Gallery (offline) ")
                        .to_string(),
                ));
            frame.render_widget(msg, rows[1]);
        }
        GalleryLoadState::Ready(all) => {
            let visible = session.visible_gallery_indices();
            let cat_label = session.category_filter().label_for(lang);
            let block = list_block(match lang {
                Lang::Zh => format!(
                    " ✦ 社区市场 ({}/{}) · 分类: {} [f] · 排序: {} [s] ",
                    visible.len(),
                    all.len(),
                    cat_label,
                    sort_label
                ),
                Lang::En => format!(
                    " ✦ Gallery ({}/{}) · Category: {} [f] · Sort: {} [s] ",
                    visible.len(),
                    all.len(),
                    cat_label,
                    sort_label
                ),
            });
            if visible.is_empty() {
                let empty = Paragraph::new(if all.is_empty() {
                    lang.pick(
                        "\n  社区市场目前还没有收录主题。\n  运行 `kiseki theme init my-theme` 成为首批创作者！",
                        "\n  No community themes listed yet.\n  Run `kiseki theme init my-theme` to be among the first creators!",
                    )
                } else {
                    lang.pick(
                        "\n  未找到匹配的社区主题，按 Esc 清除筛选条件。",
                        "\n  No matching Gallery themes. Press Esc to clear filter.",
                    )
                })
                .style(Style::default().fg(pal.muted))
                .wrap(Wrap { trim: true })
                .block(block);
                frame.render_widget(empty, rows[1]);
                return;
            }

            let id_col = if area.width >= 68 {
                24
            } else if area.width >= 56 {
                20
            } else {
                15
            };
            let mut selected_row = None;
            let list_items: Vec<ListItem<'static>> = visible
                .iter()
                .enumerate()
                .map(|(row_idx, &item_idx)| {
                    let item = &all[item_idx];
                    let is_cur = item_idx == session.gallery_cursor();
                    if is_cur {
                        selected_row = Some(row_idx);
                    }
                    let pointer = if is_cur { "▸ " } else { "  " };
                    let mark = if item.installed { "✓ " } else { "+ " };
                    let mark_style = if item.installed {
                        Style::default().fg(pal.green)
                    } else {
                        Style::default().fg(pal.secondary)
                    };
                    let id_style = if is_cur {
                        Style::default().fg(pal.accent).add_modifier(Modifier::BOLD)
                    } else {
                        Style::default().fg(pal.fg)
                    };

                    let mut line = vec![
                        Span::styled(pointer, Style::default().fg(pal.accent)),
                        Span::styled(mark, mark_style),
                        Span::styled(format_id_col(&item.id, id_col), id_style),
                        Span::raw(" "),
                    ];
                    if pal.mode != TuiColorMode::Plain {
                        let item_pal = item.swatch.for_mode(pal.mode);
                        line.push(Span::styled("█", Style::default().fg(item_pal.accent)));
                        line.push(Span::styled("█", Style::default().fg(item_pal.secondary)));
                        line.push(Span::styled("█", Style::default().fg(item_pal.star)));
                        line.push(Span::raw("  "));
                    } else {
                        line.push(Span::raw(" "));
                    }
                    line.push(Span::styled(
                        format!("[{}] ", item.category.short_badge()),
                        Style::default().fg(pal.tertiary),
                    ));
                    line.push(Span::styled(item.name.clone(), Style::default().fg(pal.fg)));
                    line.push(Span::styled(
                        format!("  ★{} ↓{}", item.stars, item.downloads),
                        Style::default().fg(pal.muted),
                    ));
                    ListItem::new(Line::from(line))
                })
                .collect();

            let list = List::new(list_items)
                .block(block)
                .highlight_style(pal.mode.highlight_style(swatch));
            let mut state = ListState::default();
            state.select(selected_row);
            frame.render_stateful_widget(list, rows[1], &mut state);
        }
    }
}

fn draw_footer(
    frame: &mut Frame<'_>,
    area: Rect,
    session: &PickerSession,
    search_mode: bool,
    preview_available: bool,
    pal: &SwatchColors,
) {
    let lang = session.lang();
    let hint = if search_mode {
        lang.pick(
            "输入筛选 · ↑/↓ 移动 · Enter 确认 · Ctrl+U 清空 · Esc 清除",
            "Type to filter · ↑/↓ move · Enter done · Ctrl+U clear · Esc reset",
        )
    } else if session.tab() == PickerTab::Gallery {
        if matches!(session.gallery_state(), GalleryLoadState::Failed(_)) {
            lang.pick(
                "r 重试加载 · Tab 回本地 · q/Esc 退出",
                "r retry · Tab local · q/Esc quit",
            )
        } else if preview_available {
            lang.pick(
                "↑/↓ 浏览 · Enter 安装启用 · p 大图预览 · f 分类 · s 排序 · / 搜索 · Tab 本地 · q 退出",
                "↑/↓ browse · Enter install · p zoom · f cat · s sort · / search · Tab local · q quit",
            )
        } else {
            lang.pick(
                "↑/↓ 浏览 · Enter 安装启用 · f 分类 · s 排序 · / 搜索 · Tab 本地 · q 退出",
                "↑/↓ browse · Enter install · f cat · s sort · / search · Tab local · q quit",
            )
        }
    } else if session.gallery_enabled() {
        if preview_available {
            lang.pick(
                "↑/↓ 选择 · Enter 应用 · p 大图预览 · f 分类 · / 搜索 · Tab 社区市场 · q/Esc 退出",
                "↑/↓ select · Enter apply · p zoom · f cat · / search · Tab gallery · q/Esc quit",
            )
        } else {
            lang.pick(
                "↑/↓ 选择 · Enter 应用 · f 分类 · / 搜索 · Tab 社区市场 · q/Esc 退出",
                "↑/↓ select · Enter apply · f cat · / search · Tab gallery · q/Esc quit",
            )
        }
    } else {
        lang.pick(
            "↑/↓ 选择 · Enter 应用主题 · f 分类 · / 搜索 · q/Esc 退出",
            "↑/↓ select · Enter apply · f cat · / search · q/Esc cancel",
        )
    };
    let line = Line::from(vec![
        Span::styled(" ", Style::default()),
        Span::styled(hint, Style::default().fg(pal.muted)),
    ]);
    let bar = Paragraph::new(line).block(
        Block::default()
            .borders(Borders::TOP)
            .border_style(Style::default().fg(pal.surface)),
    );
    frame.render_widget(bar, area);
}
