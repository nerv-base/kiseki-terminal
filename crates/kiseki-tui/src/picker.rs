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
use kiseki_types::{Appearance, KisekiError, Lang, Result};
use ratatui::backend::CrosstermBackend;
use ratatui::layout::{Alignment, Constraint, Direction, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, List, ListItem, ListState, Paragraph, Wrap};
use ratatui::{Frame, Terminal};

use crate::logo::{
    detect_color_mode, logo_ratatui_lines_for_mode, SwatchColors, ThemeSwatch, TuiColorMode,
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
    terminal: Terminal<CrosstermBackend<io::Stdout>>,
}

impl TerminalGuard {
    pub fn enter() -> Result<Self> {
        install_panic_hook();
        enable_raw_mode().map_err(|e| KisekiError::other(e.to_string()))?;
        let mut stdout = io::stdout();
        if let Err(err) = execute!(stdout, EnterAlternateScreen) {
            let _ = disable_raw_mode();
            return Err(KisekiError::other(err.to_string()));
        }
        let backend = CrosstermBackend::new(stdout);
        let mut terminal = match Terminal::new(backend) {
            Ok(term) => term,
            Err(err) => {
                restore_terminal_best_effort();
                return Err(KisekiError::other(err.to_string()));
            }
        };
        TUI_ACTIVE.store(true, Ordering::SeqCst);
        let _ = terminal.hide_cursor();
        let _ = terminal.clear();
        Ok(Self { terminal })
    }

    pub fn draw<F>(&mut self, render: F) -> Result<()>
    where
        F: FnOnce(&mut Frame<'_>),
    {
        self.terminal
            .draw(render)
            .map_err(|e| KisekiError::other(e.to_string()))?;
        Ok(())
    }
}

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        TUI_ACTIVE.store(false, Ordering::SeqCst);
        let _ = disable_raw_mode();
        let _ = execute!(self.terminal.backend_mut(), LeaveAlternateScreen);
        let _ = self.terminal.show_cursor();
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

pub(crate) fn run(session: &mut PickerSession, loader: Option<GalleryLoader>) -> Result<()> {
    let mut guard = TerminalGuard::enter()?;
    let color_mode = detect_color_mode();
    let mut search_mode = false;
    let mut gallery_rx: Option<Receiver<Result<Vec<GalleryPickerItem>>>> = None;
    let mut tick: usize = 0;

    loop {
        if let Some(rx) = gallery_rx.as_ref() {
            match rx.try_recv() {
                Ok(Ok(items)) => {
                    session.set_gallery_state(GalleryLoadState::Ready(items));
                    gallery_rx = None;
                }
                Ok(Err(error)) => {
                    session.set_gallery_state(GalleryLoadState::Failed(error.to_string()));
                    gallery_rx = None;
                }
                Err(TryRecvError::Disconnected) => {
                    session.set_gallery_state(GalleryLoadState::Failed(
                        "gallery loader exited unexpectedly".to_string(),
                    ));
                    gallery_rx = None;
                }
                Err(TryRecvError::Empty) => {}
            }
        }

        guard.draw(|frame| draw_picker(frame, session, search_mode, color_mode, tick))?;

        let poll_ms = if gallery_rx.is_some() { 80 } else { 250 };
        if !event::poll(Duration::from_millis(poll_ms))
            .map_err(|e| KisekiError::other(e.to_string()))?
        {
            tick = tick.wrapping_add(1);
            continue;
        }

        let Event::Key(key) = event::read().map_err(|e| KisekiError::other(e.to_string()))? else {
            continue;
        };
        if key.kind == KeyEventKind::Release {
            continue;
        }
        if key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL) {
            session.cancel();
            return Ok(());
        }

        let input = if search_mode {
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
                KeyCode::Tab | KeyCode::BackTab => {
                    search_mode = false;
                    Some(PickerInput::SwitchTab)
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
                _ => None,
            }
        } else {
            match key.code {
                KeyCode::Up | KeyCode::Char('k') => Some(PickerInput::Up),
                KeyCode::Down | KeyCode::Char('j') => Some(PickerInput::Down),
                KeyCode::Home | KeyCode::Char('g') => Some(PickerInput::Home),
                KeyCode::End | KeyCode::Char('G') => Some(PickerInput::End),
                KeyCode::Enter => Some(PickerInput::Enter),
                KeyCode::Tab | KeyCode::BackTab => Some(PickerInput::SwitchTab),
                KeyCode::Char('s') if session.tab() == PickerTab::Gallery => {
                    Some(PickerInput::CycleSort)
                }
                KeyCode::Char('r')
                    if session.tab() == PickerTab::Gallery
                        && matches!(session.gallery_state(), GalleryLoadState::Failed(_)) =>
                {
                    if gallery_rx.is_none() {
                        gallery_rx = spawn_gallery_load(session, &loader);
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
                _ => None,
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
    }
}

fn draw_picker(
    frame: &mut Frame<'_>,
    session: &PickerSession,
    search_mode: bool,
    color_mode: TuiColorMode,
    tick: usize,
) {
    let area = frame.area();
    let lang = session.lang();
    let swatch = session.active_swatch();
    let pal = swatch.for_mode(color_mode);

    let mut title_spans = vec![
        Span::raw(" "),
        Span::styled(
            "KISEKI",
            Style::default()
                .fg(pal.accent)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(" · ", Style::default().fg(pal.muted)),
    ];
    if session.gallery_enabled() {
        let local_style = if session.tab() == PickerTab::Local {
            Style::default()
                .fg(pal.accent)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(pal.muted)
        };
        let gallery_style = if session.tab() == PickerTab::Gallery {
            Style::default()
                .fg(pal.accent)
                .add_modifier(Modifier::BOLD)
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

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(4), Constraint::Length(2)])
        .split(inner);

    let main_area = chunks[0];
    let footer_area = chunks[1];

    if main_area.width >= 82 {
        let cols = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Length(28), Constraint::Min(48)])
            .split(main_area);
        draw_brand_panel(frame, cols[0], session, &swatch, &pal);
        match session.tab() {
            PickerTab::Local => {
                draw_local_list_panel(frame, cols[1], session, search_mode, &swatch, &pal)
            }
            PickerTab::Gallery => {
                draw_gallery_list_panel(frame, cols[1], session, search_mode, &swatch, &pal, tick)
            }
        }
    } else {
        match session.tab() {
            PickerTab::Local => {
                draw_local_list_panel(frame, main_area, session, search_mode, &swatch, &pal)
            }
            PickerTab::Gallery => {
                draw_gallery_list_panel(frame, main_area, session, search_mode, &swatch, &pal, tick)
            }
        }
    }

    draw_footer(frame, footer_area, session, search_mode, &pal);
}

fn draw_brand_panel(
    frame: &mut Frame<'_>,
    area: Rect,
    session: &PickerSession,
    swatch: &ThemeSwatch,
    pal: &SwatchColors,
) {
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(12), Constraint::Min(3)])
        .split(area);

    let mut logo_lines = logo_ratatui_lines_for_mode(swatch, pal.mode);
    for line in &mut logo_lines {
        *line = line.clone().alignment(Alignment::Center);
    }
    frame.render_widget(Paragraph::new(logo_lines), rows[0]);

    let mut meta_lines = Vec::new();
    match session.tab() {
        PickerTab::Local => {
            if let Some(item) = session.current() {
                push_swatch_header(&mut meta_lines, &item.name, item.appearance, pal);
                meta_lines.push(
                    Line::from(Span::styled(
                        format!("[{}]", item.category.short_badge()),
                        Style::default().fg(pal.secondary),
                    ))
                    .alignment(Alignment::Center),
                );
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
                        session.lang().pick("透底 transparent", "surface: transparent")
                    } else {
                        session.lang().pick("实心 solid", "surface: solid")
                    };
                    meta_lines.push(
                        Line::from(Span::styled(
                            surface_txt,
                            Style::default().fg(pal.muted),
                        ))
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
                        Line::from(Span::styled(
                            sub.clone(),
                            Style::default().fg(pal.muted),
                        ))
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
                        format!("★ {}  ↓ {}  v{}", item.stars, item.downloads, item.version),
                        Style::default().fg(pal.star),
                    ))
                    .alignment(Alignment::Center),
                );
                let mut caps = Vec::new();
                if item.has_wallpaper {
                    caps.push(session.lang().pick("壁纸", "Wallpaper"));
                }
                if item.has_shader {
                    caps.push("Shader");
                }
                if !item.wcag_grade.is_empty() {
                    caps.push(item.wcag_grade.as_str());
                }
                if !caps.is_empty() {
                    meta_lines.push(
                        Line::from(Span::styled(
                            caps.join(" · "),
                            Style::default().fg(pal.secondary),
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
                if !item.author.is_empty() {
                    meta_lines.push(
                        Line::from(Span::styled(
                            format!("by {}", item.author),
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
                Style::default()
                    .fg(pal.fg)
                    .add_modifier(Modifier::BOLD),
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

    let id_col = if area.width >= 60 { 18 } else { 15 };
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
                Style::default()
                    .fg(pal.accent)
                    .add_modifier(Modifier::BOLD)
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
                Span::styled(format!("{:<width$}", item.id, width = id_col), title_style),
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
    tick: usize,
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
            let spinner = pal.mode.spinner(tick);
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

            let id_col = if area.width >= 60 { 18 } else { 15 };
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
                        Style::default()
                            .fg(pal.accent)
                            .add_modifier(Modifier::BOLD)
                    } else {
                        Style::default().fg(pal.fg)
                    };

                    let mut line = vec![
                        Span::styled(pointer, Style::default().fg(pal.accent)),
                        Span::styled(mark, mark_style),
                        Span::styled(format!("{:<width$}", item.id, width = id_col), id_style),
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
        } else {
            lang.pick(
                "↑/↓ 浏览 · Enter 安装启用 · f 分类 · s 排序 · / 搜索 · Tab 本地 · q 退出",
                "↑/↓ browse · Enter install · f cat · s sort · / search · Tab local · q quit",
            )
        }
    } else if session.gallery_enabled() {
        lang.pick(
            "↑/↓ 选择 · Enter 应用 · f 分类 · / 搜索 · Tab 社区市场 · q/Esc 退出",
            "↑/↓ select · Enter apply · f cat · / search · Tab gallery · q/Esc quit",
        )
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
