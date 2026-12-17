//! Interactive Space multi-select prompt toolchain checklist (`kiseki prompt toolchains`).
//!
//! Displays all built-in Tier 1 (languages/runtimes), Tier 2 (shell environments),
//! and Tier 3 (cloud/infra/build/pkg) toolchains with local installation detection,
//! per-tier quick toggles (`1`/`2`/`3`), default reset (`d`), and full toggle (`a`).

use crossterm::event::{Event, KeyCode, KeyEventKind, KeyModifiers};
use kiseki_types::{Lang, PromptToolchain, Result, ToolchainTier};
use ratatui::layout::{Alignment, Constraint, Direction, Layout};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, List, ListItem, ListState, Paragraph, Wrap};
use ratatui::Frame;

use crate::logo::{detect_color_mode, ThemeSwatch, TuiColorMode};
use crate::picker::TerminalGuard;

/// One prompt toolchain entry shown in the interactive checklist.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PromptToolchainItem {
    pub toolchain: PromptToolchain,
    /// Whether any probe binary for this toolchain was found on `$PATH`.
    pub installed: bool,
    /// Currently checked state.
    pub selected: bool,
}

/// Keyboard-independent input events for deterministic unit testing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PromptToolchainsEvent {
    Up,
    Down,
    PageUp,
    PageDown,
    Home,
    End,
    Toggle,
    ToggleTier(ToolchainTier),
    ResetDefaults,
    ToggleAll,
    Confirm,
    Cancel,
}

/// Outcome of handling one event in [`PromptToolchainsSession`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PromptToolchainsOutcome {
    Continue,
    Confirm(Vec<PromptToolchain>),
    Cancel,
}

/// Rendering-agnostic state machine for the Space multi-select prompt toolchain picker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PromptToolchainsSession {
    title: String,
    items: Vec<PromptToolchainItem>,
    cursor: usize,
    swatch: ThemeSwatch,
    lang: Lang,
}

impl PromptToolchainsSession {
    pub fn new(title: impl Into<String>, items: Vec<PromptToolchainItem>, lang: Lang) -> Self {
        Self {
            title: title.into(),
            items,
            cursor: 0,
            swatch: ThemeSwatch::default(),
            lang,
        }
    }

    pub fn with_swatch(mut self, swatch: ThemeSwatch) -> Self {
        self.swatch = swatch;
        self
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn items(&self) -> &[PromptToolchainItem] {
        &self.items
    }

    pub fn cursor(&self) -> usize {
        self.cursor
    }

    pub fn selected_toolchains(&self) -> Vec<PromptToolchain> {
        self.items
            .iter()
            .filter(|item| item.selected)
            .map(|item| item.toolchain)
            .collect()
    }

    pub fn handle(&mut self, ev: PromptToolchainsEvent) -> PromptToolchainsOutcome {
        match ev {
            PromptToolchainsEvent::Up => {
                if !self.items.is_empty() {
                    self.cursor = if self.cursor == 0 {
                        self.items.len() - 1
                    } else {
                        self.cursor - 1
                    };
                }
                PromptToolchainsOutcome::Continue
            }
            PromptToolchainsEvent::Down => {
                if !self.items.is_empty() {
                    self.cursor = (self.cursor + 1) % self.items.len();
                }
                PromptToolchainsOutcome::Continue
            }
            PromptToolchainsEvent::PageUp => {
                self.cursor = self.cursor.saturating_sub(8);
                PromptToolchainsOutcome::Continue
            }
            PromptToolchainsEvent::PageDown => {
                if !self.items.is_empty() {
                    self.cursor = (self.cursor + 8).min(self.items.len() - 1);
                }
                PromptToolchainsOutcome::Continue
            }
            PromptToolchainsEvent::Home => {
                self.cursor = 0;
                PromptToolchainsOutcome::Continue
            }
            PromptToolchainsEvent::End => {
                if !self.items.is_empty() {
                    self.cursor = self.items.len() - 1;
                }
                PromptToolchainsOutcome::Continue
            }
            PromptToolchainsEvent::Toggle => {
                if let Some(item) = self.items.get_mut(self.cursor) {
                    item.selected = !item.selected;
                }
                PromptToolchainsOutcome::Continue
            }
            PromptToolchainsEvent::ToggleTier(tier) => {
                let all_selected = self
                    .items
                    .iter()
                    .filter(|item| item.toolchain.tier() == tier)
                    .all(|item| item.selected);
                let target = !all_selected;
                for item in &mut self.items {
                    if item.toolchain.tier() == tier {
                        item.selected = target;
                    }
                }
                PromptToolchainsOutcome::Continue
            }
            PromptToolchainsEvent::ResetDefaults => {
                for item in &mut self.items {
                    item.selected = item.toolchain.default_enabled();
                }
                PromptToolchainsOutcome::Continue
            }
            PromptToolchainsEvent::ToggleAll => {
                let all_selected = self.items.iter().all(|item| item.selected);
                let target = !all_selected;
                for item in &mut self.items {
                    item.selected = target;
                }
                PromptToolchainsOutcome::Continue
            }
            PromptToolchainsEvent::Confirm => {
                PromptToolchainsOutcome::Confirm(self.selected_toolchains())
            }
            PromptToolchainsEvent::Cancel => PromptToolchainsOutcome::Cancel,
        }
    }
}

pub(crate) fn run(mut session: PromptToolchainsSession) -> Result<Option<Vec<PromptToolchain>>> {
    let mut guard = TerminalGuard::enter()?;
    let color_mode = detect_color_mode();
    let mut needs_redraw = true;
    loop {
        if needs_redraw {
            guard.draw(|frame| draw_prompt_toolchains(frame, &session, color_mode))?;
        }

        let event = guard.read_event(None)?;
        needs_redraw = matches!(event, Some(Event::Resize(..)));
        let Some(Event::Key(key)) = event else {
            continue;
        };
        if key.kind == KeyEventKind::Release {
            continue;
        }
        if key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL) {
            return Ok(None);
        }

        let ev = match key.code {
            KeyCode::Up | KeyCode::Char('k') => Some(PromptToolchainsEvent::Up),
            KeyCode::Down | KeyCode::Char('j') => Some(PromptToolchainsEvent::Down),
            KeyCode::PageUp => Some(PromptToolchainsEvent::PageUp),
            KeyCode::PageDown => Some(PromptToolchainsEvent::PageDown),
            KeyCode::Home | KeyCode::Char('g') => Some(PromptToolchainsEvent::Home),
            KeyCode::End | KeyCode::Char('G') => Some(PromptToolchainsEvent::End),
            KeyCode::Char(' ') => Some(PromptToolchainsEvent::Toggle),
            KeyCode::Char('1') => Some(PromptToolchainsEvent::ToggleTier(ToolchainTier::Tier1)),
            KeyCode::Char('2') => Some(PromptToolchainsEvent::ToggleTier(ToolchainTier::Tier2)),
            KeyCode::Char('3') => Some(PromptToolchainsEvent::ToggleTier(ToolchainTier::Tier3)),
            KeyCode::Char('d') | KeyCode::Char('D') => Some(PromptToolchainsEvent::ResetDefaults),
            KeyCode::Char('a') | KeyCode::Char('A') => Some(PromptToolchainsEvent::ToggleAll),
            KeyCode::Enter => Some(PromptToolchainsEvent::Confirm),
            KeyCode::Esc | KeyCode::Char('q') => Some(PromptToolchainsEvent::Cancel),
            _ => None,
        };

        if let Some(ev) = ev {
            needs_redraw = true;
            match session.handle(ev) {
                PromptToolchainsOutcome::Continue => {}
                PromptToolchainsOutcome::Confirm(selected) => return Ok(Some(selected)),
                PromptToolchainsOutcome::Cancel => return Ok(None),
            }
        }
    }
}

fn draw_prompt_toolchains(
    frame: &mut Frame<'_>,
    session: &PromptToolchainsSession,
    color_mode: TuiColorMode,
) {
    let area = frame.area();
    let swatch = &session.swatch;
    let pal = swatch.for_mode(color_mode);
    let lang = session.lang;

    let outer = Block::default()
        .style(color_mode.frame_style(swatch))
        .borders(Borders::ALL)
        .border_type(color_mode.border_type())
        .border_style(Style::default().fg(pal.border))
        .title(Line::from(vec![
            Span::raw(" "),
            Span::styled(
                "KISEKI PROMPT",
                Style::default().fg(pal.accent).add_modifier(Modifier::BOLD),
            ),
            Span::styled(" · ", Style::default().fg(pal.muted)),
            Span::styled(session.title.clone(), Style::default().fg(pal.fg)),
            Span::raw(" "),
        ]))
        .title_bottom(
            Line::from(Span::styled(
                " kisekiterm.dev ",
                Style::default().fg(pal.muted),
            ))
            .alignment(Alignment::Right),
        );

    let inner = outer.inner(area);
    frame.render_widget(outer, area);

    if inner.height < 6 || inner.width < 32 {
        let msg = Paragraph::new(lang.pick(
            "窗口过小，按 Enter 确认或 Esc 取消",
            "Window too small — Enter to confirm or Esc to cancel",
        ))
        .style(Style::default().fg(pal.fg))
        .wrap(Wrap { trim: true });
        frame.render_widget(msg, inner);
        return;
    }

    let summary_height = if inner.width < 92 { 3 } else { 2 };
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(summary_height),
            Constraint::Min(3),
            Constraint::Length(2),
        ])
        .split(inner);

    let selected_count = session.items.iter().filter(|i| i.selected).count();
    let total_count = session.items.len();
    let detected_count = session.items.iter().filter(|i| i.installed).count();
    let summary = match lang {
        Lang::Zh => format!(
            "  已选 {selected_count}/{total_count} 项 · 本机检测到 {detected_count} 个工具链（T1/T2 按项目文件或壳环境自动触发，T3 按需开启）"
        ),
        Lang::En => format!(
            "  Selected {selected_count}/{total_count} · {detected_count} detected locally (T1/T2 auto-trigger by project/env; T3 opt-in)"
        ),
    };
    frame.render_widget(
        Paragraph::new(summary)
            .style(Style::default().fg(pal.muted))
            .wrap(Wrap { trim: true }),
        chunks[0],
    );

    let use_icons = color_mode != TuiColorMode::Plain;
    let list_items: Vec<ListItem<'static>> = session
        .items
        .iter()
        .enumerate()
        .map(|(idx, item)| {
            let tc = item.toolchain;
            let is_cur = idx == session.cursor;
            let pointer = if is_cur { "▸ " } else { "  " };
            let checkbox = if item.selected { "[✓] " } else { "[ ] " };
            let checkbox_style = if item.selected {
                Style::default().fg(pal.green).add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(pal.muted)
            };
            let tier_style = match tc.tier() {
                ToolchainTier::Tier1 => Style::default().fg(pal.accent),
                ToolchainTier::Tier2 => Style::default().fg(pal.green),
                ToolchainTier::Tier3 => Style::default().fg(pal.secondary),
            };
            let name_style = if is_cur {
                Style::default().fg(pal.accent).add_modifier(Modifier::BOLD)
            } else if item.selected {
                Style::default().fg(pal.fg)
            } else {
                Style::default().fg(pal.muted)
            };

            let mut spans = vec![
                Span::styled(pointer, Style::default().fg(pal.accent)),
                Span::styled(checkbox, checkbox_style),
                Span::styled(format!("{} ", tc.tier().short_badge()), tier_style),
            ];
            if use_icons {
                spans.push(Span::styled(format!("{} ", tc.icon()), name_style));
            }
            spans.push(Span::styled(format!("{:<11}", tc.as_str()), name_style));
            spans.push(Span::styled(
                format!(" {:<11}", tc.display_name()),
                Style::default().fg(if item.selected { pal.fg } else { pal.muted }),
            ));
            if item.installed {
                spans.push(Span::styled(
                    lang.pick(" [已装]", " [found]"),
                    Style::default().fg(pal.green),
                ));
            } else {
                spans.push(Span::styled("        ", Style::default().fg(pal.muted)));
            }
            spans.push(Span::styled(
                format!("  {}", tc.description(lang)),
                Style::default().fg(pal.muted),
            ));
            ListItem::new(Line::from(spans))
        })
        .collect();

    let list = List::new(list_items)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .border_type(color_mode.border_type())
                .border_style(Style::default().fg(pal.border))
                .title(lang.pick(
                    " Prompt 工具链段（Oh My Posh + Starship） ",
                    " Prompt Toolchain Segments (Oh My Posh + Starship) ",
                )),
        )
        .highlight_style(color_mode.highlight_style(swatch));
    let mut state = ListState::default();
    if !session.items.is_empty() {
        state.select(Some(session.cursor));
    }
    frame.render_stateful_widget(list, chunks[1], &mut state);

    let footer = lang.pick(
        " ↑/↓ 移动 · Space 勾选 · 1/2/3 切换分层 · d 恢复默认 · a 全选 · Enter 确认 · q/Esc 取消",
        " ↑/↓ move · Space toggle · 1/2/3 toggle tier · d defaults · a all · Enter confirm · q/Esc cancel",
    );
    frame.render_widget(
        Paragraph::new(footer)
            .style(Style::default().fg(pal.muted))
            .block(
                Block::default()
                    .borders(Borders::TOP)
                    .border_style(Style::default().fg(pal.surface)),
            ),
        chunks[2],
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_items() -> Vec<PromptToolchainItem> {
        PromptToolchain::ALL
            .iter()
            .copied()
            .map(|tc| PromptToolchainItem {
                toolchain: tc,
                installed: matches!(tc, PromptToolchain::Rust | PromptToolchain::Bun),
                selected: tc.default_enabled(),
            })
            .collect()
    }

    #[test]
    fn toggles_single_tier_and_resets_defaults() {
        let mut session =
            PromptToolchainsSession::new("Prompt Toolchains", sample_items(), Lang::En);
        assert_eq!(session.selected_toolchains().len(), 19);

        // Toggle Tier 3 on -> all 32 enabled.
        session.handle(PromptToolchainsEvent::ToggleTier(ToolchainTier::Tier3));
        assert_eq!(
            session.selected_toolchains().len(),
            PromptToolchain::ALL.len()
        );

        // Toggle Tier 3 off -> back to 19.
        session.handle(PromptToolchainsEvent::ToggleTier(ToolchainTier::Tier3));
        assert_eq!(session.selected_toolchains().len(), 19);

        // Space toggles Rust off.
        session.handle(PromptToolchainsEvent::Toggle);
        assert!(!session
            .selected_toolchains()
            .contains(&PromptToolchain::Rust));

        // Reset defaults restores Rust.
        session.handle(PromptToolchainsEvent::ResetDefaults);
        assert!(session
            .selected_toolchains()
            .contains(&PromptToolchain::Rust));
        assert_eq!(session.selected_toolchains().len(), 19);
    }

    #[test]
    fn toggle_all_and_confirm_and_cancel() {
        let mut session =
            PromptToolchainsSession::new("Prompt Toolchains", sample_items(), Lang::Zh);
        session.handle(PromptToolchainsEvent::ToggleAll);
        assert_eq!(
            session.selected_toolchains().len(),
            PromptToolchain::ALL.len()
        );
        session.handle(PromptToolchainsEvent::ToggleAll);
        assert!(session.selected_toolchains().is_empty());

        session.handle(PromptToolchainsEvent::Down);
        session.handle(PromptToolchainsEvent::Toggle);
        assert_eq!(
            session.handle(PromptToolchainsEvent::Confirm),
            PromptToolchainsOutcome::Confirm(vec![PromptToolchain::Bun])
        );
        assert_eq!(
            session.handle(PromptToolchainsEvent::Cancel),
            PromptToolchainsOutcome::Cancel
        );
    }
}
