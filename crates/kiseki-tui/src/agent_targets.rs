//! Interactive Space multi-select Coding Agent target picker (RFC-0007 §6.2).
//!
//! Automatically puts detected Coding Agents at the top, keeps undetected ones
//! selectable below, and lets users toggle with `Space`, toggle all detected
//! with `a`, and confirm with `Enter`.

use crossterm::event::{Event, KeyCode, KeyEventKind, KeyModifiers};
use kiseki_types::{Lang, Result};
use ratatui::layout::{Alignment, Constraint, Direction, Layout};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, List, ListItem, ListState, Paragraph, Wrap};
use ratatui::Frame;

use crate::logo::{detect_color_mode, ThemeSwatch, TuiColorMode};
use crate::picker::TerminalGuard;

/// One Coding Agent entry shown in the Space multi-select checklist.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentTargetItem {
    /// Adapter ID (`claude-code`, `opencode`, `codex`, ...).
    pub id: String,
    /// Human display name (`Claude Code`, `OpenCode`, `Codex CLI`).
    pub name: String,
    /// Whether the host binary or config directory was detected on this machine.
    pub installed: bool,
    /// Short location or detection note (e.g. `~/.claude/themes/kiseki.json`).
    pub detail: String,
    /// Short capability note (e.g. native hot-reload / transparent support).
    pub note: String,
    /// Currently checked state.
    pub selected: bool,
}

/// Keyboard-independent input events for deterministic unit testing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentTargetsEvent {
    Up,
    Down,
    Home,
    End,
    Toggle,
    ToggleAllDetected,
    Confirm,
    Cancel,
}

/// Outcome of handling one event in [`AgentTargetsSession`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentTargetsOutcome {
    Continue,
    Confirm(Vec<String>),
    Cancel,
}

/// Rendering-agnostic state machine for the Space multi-select Agent picker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentTargetsSession {
    title: String,
    items: Vec<AgentTargetItem>,
    cursor: usize,
    swatch: ThemeSwatch,
    lang: Lang,
}

impl AgentTargetsSession {
    /// Creates a new checklist session, sorting detected agents first while
    /// preserving relative order within each group.
    pub fn new(title: impl Into<String>, mut items: Vec<AgentTargetItem>, lang: Lang) -> Self {
        items.sort_by_key(|item| !item.installed);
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

    pub fn items(&self) -> &[AgentTargetItem] {
        &self.items
    }

    pub fn cursor(&self) -> usize {
        self.cursor
    }

    pub fn lang(&self) -> Lang {
        self.lang
    }

    pub fn selected_ids(&self) -> Vec<String> {
        self.items
            .iter()
            .filter(|item| item.selected)
            .map(|item| item.id.clone())
            .collect()
    }

    pub fn handle(&mut self, ev: AgentTargetsEvent) -> AgentTargetsOutcome {
        match ev {
            AgentTargetsEvent::Up => {
                if !self.items.is_empty() {
                    self.cursor = if self.cursor == 0 {
                        self.items.len() - 1
                    } else {
                        self.cursor - 1
                    };
                }
                AgentTargetsOutcome::Continue
            }
            AgentTargetsEvent::Down => {
                if !self.items.is_empty() {
                    self.cursor = (self.cursor + 1) % self.items.len();
                }
                AgentTargetsOutcome::Continue
            }
            AgentTargetsEvent::Home => {
                self.cursor = 0;
                AgentTargetsOutcome::Continue
            }
            AgentTargetsEvent::End => {
                if !self.items.is_empty() {
                    self.cursor = self.items.len() - 1;
                }
                AgentTargetsOutcome::Continue
            }
            AgentTargetsEvent::Toggle => {
                if let Some(item) = self.items.get_mut(self.cursor) {
                    item.selected = !item.selected;
                }
                AgentTargetsOutcome::Continue
            }
            AgentTargetsEvent::ToggleAllDetected => {
                let any_detected = self.items.iter().any(|item| item.installed);
                if any_detected {
                    let all_detected_selected = self
                        .items
                        .iter()
                        .filter(|item| item.installed)
                        .all(|item| item.selected);
                    let target = !all_detected_selected;
                    for item in &mut self.items {
                        if item.installed {
                            item.selected = target;
                        }
                    }
                } else {
                    let all_selected = self.items.iter().all(|item| item.selected);
                    for item in &mut self.items {
                        item.selected = !all_selected;
                    }
                }
                AgentTargetsOutcome::Continue
            }
            AgentTargetsEvent::Confirm => AgentTargetsOutcome::Confirm(self.selected_ids()),
            AgentTargetsEvent::Cancel => AgentTargetsOutcome::Cancel,
        }
    }
}

pub(crate) fn run(mut session: AgentTargetsSession) -> Result<Option<Vec<String>>> {
    let mut guard = TerminalGuard::enter()?;
    let color_mode = detect_color_mode();
    let mut needs_redraw = true;
    loop {
        if needs_redraw {
            guard.draw(|frame| draw_agent_targets(frame, &session, color_mode))?;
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
            KeyCode::Up | KeyCode::Char('k') => Some(AgentTargetsEvent::Up),
            KeyCode::Down | KeyCode::Char('j') => Some(AgentTargetsEvent::Down),
            KeyCode::Home | KeyCode::Char('g') => Some(AgentTargetsEvent::Home),
            KeyCode::End | KeyCode::Char('G') => Some(AgentTargetsEvent::End),
            KeyCode::Char(' ') => Some(AgentTargetsEvent::Toggle),
            KeyCode::Char('a') | KeyCode::Char('A') => Some(AgentTargetsEvent::ToggleAllDetected),
            KeyCode::Enter => Some(AgentTargetsEvent::Confirm),
            KeyCode::Esc | KeyCode::Char('q') => Some(AgentTargetsEvent::Cancel),
            _ => None,
        };

        if let Some(ev) = ev {
            needs_redraw = true;
            match session.handle(ev) {
                AgentTargetsOutcome::Continue => {}
                AgentTargetsOutcome::Confirm(selected) => return Ok(Some(selected)),
                AgentTargetsOutcome::Cancel => return Ok(None),
            }
        }
    }
}

fn draw_agent_targets(
    frame: &mut Frame<'_>,
    session: &AgentTargetsSession,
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
                "KISEKI AGENT",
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

    if inner.height < 6 || inner.width < 28 {
        let msg = Paragraph::new(lang.pick(
            "窗口过小，按 Enter 确认或 Esc 取消",
            "Window too small — Enter to confirm or Esc to cancel",
        ))
        .style(Style::default().fg(pal.fg))
        .wrap(Wrap { trim: true });
        frame.render_widget(msg, inner);
        return;
    }

    let summary_height = if inner.width < 84 { 3 } else { 2 };
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(summary_height),
            Constraint::Min(3),
            Constraint::Length(2),
        ])
        .split(inner);

    let selected_count = session.items.iter().filter(|i| i.selected).count();
    let detected_count = session.items.iter().filter(|i| i.installed).count();
    let summary = match lang {
        Lang::Zh => format!(
            "  已探测 {detected_count} 个 Coding Agent · 已勾选 {selected_count} 个（取消勾选自动清理对应 kiseki 主题文件）"
        ),
        Lang::En => format!(
            "  Detected {detected_count} Coding Agent(s) · {selected_count} selected (unchecking removes its kiseki drop-in file)"
        ),
    };
    frame.render_widget(
        Paragraph::new(summary)
            .style(Style::default().fg(pal.muted))
            .wrap(Wrap { trim: true }),
        chunks[0],
    );

    let list_items: Vec<ListItem<'static>> = session
        .items
        .iter()
        .enumerate()
        .map(|(idx, item)| {
            let is_cur = idx == session.cursor;
            let pointer = if is_cur { "▸ " } else { "  " };
            let checkbox = if item.selected { "[✓] " } else { "[ ] " };
            let checkbox_style = if item.selected {
                Style::default().fg(pal.green).add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(pal.muted)
            };
            let name_style = if is_cur {
                Style::default().fg(pal.accent).add_modifier(Modifier::BOLD)
            } else if item.installed {
                Style::default().fg(pal.fg)
            } else {
                Style::default().fg(pal.muted)
            };
            let status_span = if item.installed {
                Span::styled(
                    lang.pick("已探测", "detected"),
                    Style::default().fg(pal.green),
                )
            } else {
                Span::styled(
                    lang.pick("未检测到", "not detected"),
                    Style::default().fg(pal.muted),
                )
            };

            let mut spans = vec![
                Span::styled(pointer, Style::default().fg(pal.accent)),
                Span::styled(checkbox, checkbox_style),
                Span::styled(format!("{:<16}", item.name), name_style),
                Span::raw(" "),
                status_span,
            ];
            if !item.detail.is_empty() {
                spans.push(Span::styled(
                    format!("  ({})", item.detail),
                    Style::default().fg(pal.muted),
                ));
            }
            if !item.note.is_empty() {
                spans.push(Span::styled(
                    format!(" · {}", item.note),
                    Style::default().fg(pal.secondary),
                ));
            }
            ListItem::new(Line::from(spans))
        })
        .collect();

    let list = List::new(list_items)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .border_type(color_mode.border_type())
                .border_style(Style::default().fg(pal.border))
                .title(lang.pick(" 目标 Coding Agent ", " Target Coding Agents ")),
        )
        .highlight_style(color_mode.highlight_style(swatch));
    let mut state = ListState::default();
    if !session.items.is_empty() {
        state.select(Some(session.cursor));
    }
    frame.render_stateful_widget(list, chunks[1], &mut state);

    let footer = lang.pick(
        " ↑/↓ 移动 · Space 勾选 · a 全选已探测 · Enter 确认 · q/Esc 取消",
        " ↑/↓ move · Space toggle · a toggle detected · Enter confirm · q/Esc cancel",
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

    fn sample_items() -> Vec<AgentTargetItem> {
        vec![
            AgentTargetItem {
                id: "codex".into(),
                name: "Codex CLI".into(),
                installed: false,
                detail: "~/.codex/themes/kiseki.tmTheme".into(),
                note: ".tmTheme".into(),
                selected: false,
            },
            AgentTargetItem {
                id: "claude-code".into(),
                name: "Claude Code".into(),
                installed: true,
                detail: "~/.claude/themes/kiseki.json".into(),
                note: "hot-reload".into(),
                selected: true,
            },
            AgentTargetItem {
                id: "opencode".into(),
                name: "OpenCode".into(),
                installed: true,
                detail: "~/.config/opencode/themes/kiseki.json".into(),
                note: "transparent".into(),
                selected: false,
            },
        ]
    }

    #[test]
    fn sorts_detected_agents_first_and_toggles_with_space() {
        let mut session = AgentTargetsSession::new("Test Theme", sample_items(), Lang::En);
        assert_eq!(session.items()[0].id, "claude-code");
        assert_eq!(session.items()[1].id, "opencode");
        assert_eq!(session.items()[2].id, "codex");

        // Move to opencode and toggle on with Space.
        session.handle(AgentTargetsEvent::Down);
        session.handle(AgentTargetsEvent::Toggle);
        assert_eq!(
            session.handle(AgentTargetsEvent::Confirm),
            AgentTargetsOutcome::Confirm(vec!["claude-code".into(), "opencode".into()])
        );
    }

    #[test]
    fn toggle_all_detected_selects_then_clears_detected_only() {
        let mut session = AgentTargetsSession::new("Test Theme", sample_items(), Lang::Zh);
        // Initially only claude-code is selected, so ToggleAllDetected selects both detected.
        session.handle(AgentTargetsEvent::ToggleAllDetected);
        assert_eq!(session.selected_ids(), vec!["claude-code", "opencode"]);
        // Pressing again clears both detected.
        session.handle(AgentTargetsEvent::ToggleAllDetected);
        assert!(session.selected_ids().is_empty());
        assert_eq!(
            session.handle(AgentTargetsEvent::Cancel),
            AgentTargetsOutcome::Cancel
        );
    }
}
