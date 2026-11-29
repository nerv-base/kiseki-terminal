//! Ultra-simple "One-Enter" interactive `kiseki init` wizard.
//!
//! Default path for normal users: pick a theme (`↑`/`↓`) and press `Enter`.
//! Advanced toggles stay tucked behind a `c` customize drawer so the initial
//! screen stays effortless and uncluttered. If an existing user Prompt config
//! (Oh My Posh / Starship) is detected, an explicit inline prompt-policy choice
//! is surfaced directly on the main screen (ADR-006).

use crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use kiseki_types::{KisekiError, Lang, PromptPolicy, RenderingProfile, Result};
use ratatui::layout::{Alignment, Constraint, Direction, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, List, ListItem, ListState, Paragraph, Wrap};
use ratatui::Frame;

use crate::logo::{
    detect_color_mode, logo_ratatui_lines_for_mode, SwatchColors, ThemeSwatch, TuiColorMode,
};
use crate::picker::TerminalGuard;
use crate::{InitWizardChoices, InitWizardInput, PickerItem};

/// Keyboard-independent wizard events for deterministic unit testing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WizardEvent {
    Up,
    Down,
    ToggleCustomize,
    CycleProfile,
    CyclePromptPolicy,
    ToggleAliases,
    ToggleRenderOnly,
    Confirm,
    Cancel,
}

/// Terminal outcome of [`InitWizardSession::handle`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WizardOutcome {
    Continue,
    Confirm(InitWizardChoices),
    Cancel,
}

/// Rendering-agnostic state machine for the one-Enter `kiseki init` wizard.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InitWizardSession {
    pub input: InitWizardInput,
    pub cursor: usize,
    pub profile: RenderingProfile,
    pub prompt_policy: PromptPolicy,
    pub render_only: bool,
    pub aliases: bool,
    pub customize_open: bool,
}

impl InitWizardSession {
    pub fn new(input: InitWizardInput) -> Self {
        let defaults = InitWizardChoices::non_interactive(&input);
        let cursor = input
            .themes
            .iter()
            .position(|item| item.id == defaults.theme)
            .unwrap_or(0);
        Self {
            // Interactive init defaults to full aesthetic experience (ADR-007):
            // prompt/enable curated font installation unless user toggles off.
            profile: defaults.profile,
            prompt_policy: defaults.prompt_policy,
            render_only: defaults.render_only,
            aliases: defaults.aliases,
            cursor,
            customize_open: false,
            input,
        }
    }

    pub fn current_theme(&self) -> Option<&PickerItem> {
        self.input.themes.get(self.cursor)
    }

    pub fn to_choices(&self) -> InitWizardChoices {
        let theme = self
            .current_theme()
            .map(|item| item.id.clone())
            .or_else(|| self.input.default_theme.clone())
            .unwrap_or_else(|| "nerv-eva".to_string());
        InitWizardChoices {
            theme,
            profile: self.profile,
            prompt_policy: self.prompt_policy,
            render_only: self.render_only,
            aliases: self.aliases,
        }
    }

    pub fn handle(&mut self, ev: WizardEvent) -> WizardOutcome {
        match ev {
            WizardEvent::Up => {
                if !self.input.themes.is_empty() {
                    self.cursor = if self.cursor == 0 {
                        self.input.themes.len() - 1
                    } else {
                        self.cursor - 1
                    };
                }
                WizardOutcome::Continue
            }
            WizardEvent::Down => {
                if !self.input.themes.is_empty() {
                    self.cursor = (self.cursor + 1) % self.input.themes.len();
                }
                WizardOutcome::Continue
            }
            WizardEvent::ToggleCustomize => {
                self.customize_open = !self.customize_open;
                WizardOutcome::Continue
            }
            WizardEvent::CycleProfile => {
                self.profile = next_profile(self.profile);
                WizardOutcome::Continue
            }
            WizardEvent::CyclePromptPolicy => {
                self.prompt_policy = next_prompt_policy(self.prompt_policy);
                WizardOutcome::Continue
            }
            WizardEvent::ToggleAliases => {
                self.aliases = !self.aliases;
                WizardOutcome::Continue
            }
            WizardEvent::ToggleRenderOnly => {
                self.render_only = !self.render_only;
                WizardOutcome::Continue
            }
            WizardEvent::Confirm => WizardOutcome::Confirm(self.to_choices()),
            WizardEvent::Cancel => WizardOutcome::Cancel,
        }
    }
}

fn next_profile(current: RenderingProfile) -> RenderingProfile {
    match current {
        RenderingProfile::Balanced => RenderingProfile::Eco,
        RenderingProfile::Eco => RenderingProfile::Static,
        RenderingProfile::Static => RenderingProfile::Ultra,
        RenderingProfile::Ultra => RenderingProfile::Accessibility,
        RenderingProfile::Accessibility => RenderingProfile::Balanced,
    }
}

fn next_prompt_policy(current: PromptPolicy) -> PromptPolicy {
    match current {
        PromptPolicy::PaletteOnly => PromptPolicy::ManagedTemplate,
        PromptPolicy::ManagedTemplate => PromptPolicy::Disabled,
        PromptPolicy::Disabled => PromptPolicy::PaletteOnly,
    }
}

pub(crate) fn run(input: InitWizardInput) -> Result<Option<InitWizardChoices>> {
    let mut session = InitWizardSession::new(input);
    let mut guard = TerminalGuard::enter()?;
    let color_mode = detect_color_mode();

    loop {
        guard.draw(|frame| draw_wizard(frame, &session, color_mode))?;

        let Event::Key(key) = event::read().map_err(|e| KisekiError::other(e.to_string()))? else {
            continue;
        };
        if key.kind == KeyEventKind::Release {
            continue;
        }
        if key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL) {
            return Ok(None);
        }

        let ev = match key.code {
            KeyCode::Up | KeyCode::Char('k') => Some(WizardEvent::Up),
            KeyCode::Down | KeyCode::Char('j') => Some(WizardEvent::Down),
            KeyCode::Enter => Some(WizardEvent::Confirm),
            KeyCode::Esc | KeyCode::Char('q') => Some(WizardEvent::Cancel),
            KeyCode::Char('c') => Some(WizardEvent::ToggleCustomize),
            KeyCode::Char('p') | KeyCode::Tab
                if session.customize_open || session.input.user_prompt_config =>
            {
                Some(WizardEvent::CyclePromptPolicy)
            }
            KeyCode::Char('m') if session.customize_open => Some(WizardEvent::CycleProfile),
            KeyCode::Char('a') if session.customize_open => Some(WizardEvent::ToggleAliases),
            KeyCode::Char('r') if session.customize_open => Some(WizardEvent::ToggleRenderOnly),
            _ => None,
        };

        if let Some(ev) = ev {
            match session.handle(ev) {
                WizardOutcome::Continue => {}
                WizardOutcome::Confirm(choices) => return Ok(Some(choices)),
                WizardOutcome::Cancel => return Ok(None),
            }
        }
    }
}

fn draw_wizard(frame: &mut Frame<'_>, session: &InitWizardSession, color_mode: TuiColorMode) {
    let area = frame.area();
    let lang = session.input.lang;
    let swatch = session
        .current_theme()
        .map(|item| item.swatch)
        .unwrap_or_default();
    let pal = swatch.for_mode(color_mode);

    let outer = Block::default()
        .style(color_mode.frame_style(&swatch))
        .borders(Borders::ALL)
        .border_type(color_mode.border_type())
        .border_style(Style::default().fg(pal.border))
        .title(Line::from(vec![
            Span::raw(" "),
            Span::styled(
                "KISEKI TERMINAL v2",
                Style::default()
                    .fg(pal.accent)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                lang.pick(" · 一键初始化 ", " · Quick Setup "),
                Style::default().fg(pal.fg),
            ),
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

    if inner.height < 8 || inner.width < 28 {
        let msg = Paragraph::new(lang.pick(
            "按 Enter 立即应用默认配置，按 Esc 取消",
            "Press Enter to apply defaults, or Esc to cancel",
        ))
        .style(Style::default().fg(pal.fg))
        .wrap(Wrap { trim: true });
        frame.render_widget(msg, inner);
        return;
    }

    let vertical = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(6), Constraint::Length(2)])
        .split(inner);

    let main_area = vertical[0];
    let footer_area = vertical[1];

    if main_area.width >= 82 {
        let cols = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Length(28), Constraint::Min(48)])
            .split(main_area);
        draw_logo_sidebar(frame, cols[0], session, &swatch, &pal);
        draw_setup_column(frame, cols[1], session, &swatch, &pal);
    } else {
        draw_setup_column(frame, main_area, session, &swatch, &pal);
    }

    let hint = if session.customize_open {
        lang.pick(
            "↑/↓ 主题 · Enter 应用 · m 档位 · p Prompt · a 别名 · r 只读 · c 收起",
            "↑/↓ theme · Enter apply · m tier · p prompt · a alias · r readonly · c hide",
        )
    } else if session.input.user_prompt_config {
        lang.pick(
            "↑/↓ 选主题 · p 切 Prompt · Enter 开始 · c 自定义 · Esc 取消",
            "↑/↓ theme · p prompt · Enter start · c customize · Esc cancel",
        )
    } else {
        lang.pick(
            "↑/↓ 选主题 · Enter 立即应用 · c 自定义选项 · Esc 取消",
            "↑/↓ pick theme · Enter apply · c customize · Esc cancel",
        )
    };
    let footer = Paragraph::new(Line::from(vec![
        Span::raw(" "),
        Span::styled(hint, Style::default().fg(pal.muted)),
    ]))
    .block(
        Block::default()
            .borders(Borders::TOP)
            .border_style(Style::default().fg(pal.surface)),
    );
    frame.render_widget(footer, footer_area);
}

fn draw_logo_sidebar(
    frame: &mut Frame<'_>,
    area: Rect,
    session: &InitWizardSession,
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

    let mut info = Vec::new();
    if let Some(theme) = session.current_theme() {
        info.push(
            Line::from(Span::styled(
                theme.name.clone(),
                Style::default()
                    .fg(pal.fg)
                    .add_modifier(Modifier::BOLD),
            ))
            .alignment(Alignment::Center),
        );
        if pal.mode != TuiColorMode::Plain {
            info.push(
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
        if let Some(sub) = &theme.subtitle {
            info.push(Line::raw(""));
            info.push(
                Line::from(Span::styled(
                    sub.clone(),
                    Style::default().fg(pal.muted),
                ))
                .alignment(Alignment::Center),
            );
        }
    }
    frame.render_widget(Paragraph::new(info).wrap(Wrap { trim: true }), rows[1]);
}

fn draw_setup_column(
    frame: &mut Frame<'_>,
    area: Rect,
    session: &InitWizardSession,
    swatch: &ThemeSwatch,
    pal: &SwatchColors,
) {
    let narrow = area.width < 66;
    let env_height = match (session.input.v1_detected, narrow) {
        (true, true) => 5,
        (true, false) | (false, true) => 4,
        (false, false) => 3,
    };
    let prompt_height = if session.input.user_prompt_config && !session.customize_open {
        if narrow { 4 } else { 3 }
    } else {
        0
    };
    let custom_height = if session.customize_open { 6 } else { 0 };

    let sections = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Min(5),
            Constraint::Length(env_height),
            Constraint::Length(prompt_height),
            Constraint::Length(custom_height),
        ])
        .split(area);

    // 1. Theme selector (always focused — pick & Enter!)
    let items: Vec<ListItem<'static>> = session
        .input
        .themes
        .iter()
        .enumerate()
        .map(|(idx, item)| {
            let selected = idx == session.cursor;
            let pointer = if selected { "▸ " } else { "  " };
            let name_style = if selected {
                Style::default()
                    .fg(pal.accent)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(pal.fg)
            };
            let mut spans = vec![
                Span::styled(pointer, Style::default().fg(pal.accent)),
                Span::styled(format!("{:<16}", item.id), name_style),
            ];
            if pal.mode != TuiColorMode::Plain {
                let item_pal = item.swatch.for_mode(pal.mode);
                spans.push(Span::styled("█", Style::default().fg(item_pal.accent)));
                spans.push(Span::styled("█", Style::default().fg(item_pal.secondary)));
                spans.push(Span::styled("█", Style::default().fg(item_pal.star)));
                spans.push(Span::raw("  "));
            } else {
                spans.push(Span::raw(" "));
            }
            spans.push(Span::styled(item.name.clone(), Style::default().fg(pal.fg)));
            ListItem::new(Line::from(spans))
        })
        .collect();

    let lang = session.input.lang;
    let list = List::new(items)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .border_type(pal.mode.border_type())
                .border_style(Style::default().fg(pal.accent))
                .title(Span::styled(
                    lang.pick(
                        " 选择首发主题（按 Enter 直接生效） ",
                        " Pick Starter Theme (Enter to apply) ",
                    ),
                    Style::default()
                        .fg(pal.fg)
                        .add_modifier(Modifier::BOLD),
                )),
        )
        .highlight_style(pal.mode.highlight_style(swatch));
    let mut state = ListState::default();
    if !session.input.themes.is_empty() {
        state.select(Some(session.cursor));
    }
    frame.render_stateful_widget(list, sections[0], &mut state);

    // 2. Smart Defaults summary bar
    let terminal = session
        .input
        .detected_terminal
        .as_deref()
        .unwrap_or(lang.pick("自动探测", "auto-detect"));
    let shell = session
        .input
        .detected_shell
        .as_deref()
        .and_then(|s| s.rsplit(['/', '\\']).next())
        .filter(|s| !s.is_empty())
        .unwrap_or(lang.pick("当前 Shell", "current shell"));
    let mode = if session.render_only {
        "render-only"
    } else {
        lang.pick("非侵入自动挂载", "non-invasive mount")
    };
    let mut summary_lines = vec![Line::from(vec![
        Span::styled("✓ ", Style::default().fg(pal.green)),
        Span::styled(
            match lang {
                Lang::Zh => format!(
                    "环境: {terminal} · {shell} · 档位 {} · {mode}",
                    profile_label(session.profile, lang)
                ),
                Lang::En => format!(
                    "Env: {terminal} · {shell} · Tier {} · {mode}",
                    profile_label(session.profile, lang)
                ),
            },
            Style::default().fg(pal.fg),
        ),
    ])];
    if session.input.v1_detected {
        summary_lines.push(Line::from(vec![
            Span::styled("✦ ", Style::default().fg(pal.star)),
            Span::styled(
                lang.pick(
                    "检测到 v1 旧版配置 — 确认后将自动备份、清理旧钩子并迁移偏好",
                    "Legacy v1 config found — auto backup, cleanup & migrate on confirm",
                ),
                Style::default().fg(pal.yellow),
            ),
        ]));
    }
    let summary = Paragraph::new(summary_lines)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .border_type(pal.mode.border_type())
                .border_style(Style::default().fg(pal.surface))
                .title(Span::styled(
                    lang.pick(" 智能默认 ", " Smart Defaults "),
                    Style::default().fg(pal.muted),
                )),
        )
        .wrap(Wrap { trim: true });
    frame.render_widget(summary, sections[1]);

    // 3. Conditional Prompt choice when user already has OMP/Starship (ADR-006)
    if sections[2].height > 0 {
        let prompt_bar = Paragraph::new(prompt_policy_line(session.prompt_policy, pal, lang))
            .wrap(Wrap { trim: true })
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .border_type(pal.mode.border_type())
                    .border_style(Style::default().fg(pal.yellow))
                    .title(Span::styled(
                        lang.pick(
                            " 检测到已有 Prompt 配置（按 p 切换） ",
                            " Existing Prompt Detected (press p to cycle) ",
                        ),
                        Style::default().fg(pal.yellow),
                    )),
            );
        frame.render_widget(prompt_bar, sections[2]);
    }

    // 4. Optional customize drawer (opened via `c`)
    if sections[3].height > 0 {
        let lines = vec![
            Line::from(vec![
                Span::styled(" [m] ", Style::default().fg(pal.accent)),
                Span::styled(
                    lang.pick("渲染档位: ", "Render tier: "),
                    Style::default().fg(pal.muted),
                ),
                Span::styled(
                    profile_label(session.profile, lang),
                    Style::default().fg(pal.fg),
                ),
            ]),
            Line::from(vec![
                Span::styled(" [p] ", Style::default().fg(pal.accent)),
                Span::styled(
                    lang.pick("Prompt : ", "Prompt     : "),
                    Style::default().fg(pal.muted),
                ),
                Span::styled(
                    prompt_label(session.prompt_policy, lang),
                    Style::default().fg(pal.fg),
                ),
            ]),
            Line::from(vec![
                Span::styled(" [a] ", Style::default().fg(pal.accent)),
                Span::styled(
                    lang.pick("短别名  : ", "Aliases    : "),
                    Style::default().fg(pal.muted),
                ),
                Span::styled(
                    if session.aliases {
                        lang.pick("开启 theme / themes", "On (theme / themes)")
                    } else {
                        lang.pick("关闭（推荐，仅用 kiseki）", "Off (recommended, use kiseki)")
                    },
                    Style::default().fg(pal.fg),
                ),
            ]),
            Line::from(vec![
                Span::styled(" [r] ", Style::default().fg(pal.accent)),
                Span::styled(
                    lang.pick("写入模式: ", "Write mode : "),
                    Style::default().fg(pal.muted),
                ),
                Span::styled(
                    if session.render_only {
                        lang.pick("render-only（不改宿主配置）", "render-only (no host edits)")
                    } else {
                        lang.pick("正常托管（自动兼容软链接）", "Managed (symlink-safe)")
                    },
                    Style::default().fg(pal.fg),
                ),
            ]),
        ];
        let drawer = Paragraph::new(lines).block(
            Block::default()
                .borders(Borders::ALL)
                .border_type(pal.mode.border_type())
                .border_style(Style::default().fg(pal.secondary))
                .title(Span::styled(
                    lang.pick(" 自定义选项（按 c 收起） ", " Customize (c to hide) "),
                    Style::default().fg(pal.secondary),
                )),
        );
        frame.render_widget(drawer, sections[3]);
    }
}

fn prompt_policy_line(policy: PromptPolicy, pal: &SwatchColors, lang: Lang) -> Line<'static> {
    let opt = |target: PromptPolicy, label: &'static str| {
        if policy == target {
            Span::styled(
                format!("● {label}  "),
                Style::default()
                    .fg(pal.accent)
                    .add_modifier(Modifier::BOLD),
            )
        } else {
            Span::styled(format!("○ {label}  "), Style::default().fg(pal.muted))
        }
    };
    Line::from(vec![
        Span::raw(" "),
        opt(
            PromptPolicy::PaletteOnly,
            lang.pick("仅注入配色（保留原布局）", "Palette only"),
        ),
        opt(
            PromptPolicy::ManagedTemplate,
            lang.pick("备份并启用官方模板", "Full template"),
        ),
        opt(PromptPolicy::Disabled, lang.pick("跳过", "Skip")),
    ])
}

fn profile_label(profile: RenderingProfile, lang: Lang) -> &'static str {
    match (profile, lang) {
        (RenderingProfile::Static, Lang::Zh) => "Static（纯静态零 GPU）",
        (RenderingProfile::Static, Lang::En) => "Static (no GPU)",
        (RenderingProfile::Eco, Lang::Zh) => "Eco（低功耗轻特效）",
        (RenderingProfile::Eco, Lang::En) => "Eco (low power)",
        (RenderingProfile::Balanced, Lang::Zh) => "Balanced（推荐 60fps）",
        (RenderingProfile::Balanced, Lang::En) => "Balanced (60fps)",
        (RenderingProfile::Ultra, Lang::Zh) => "Ultra（全特效）",
        (RenderingProfile::Ultra, Lang::En) => "Ultra (full FX)",
        (RenderingProfile::Accessibility, Lang::Zh) => "Accessibility（高对比无动画）",
        (RenderingProfile::Accessibility, Lang::En) => "Accessibility (no motion)",
    }
}

fn prompt_label(policy: PromptPolicy, lang: Lang) -> &'static str {
    match (policy, lang) {
        (PromptPolicy::PaletteOnly, Lang::Zh) => "仅注入配色（保留原布局）",
        (PromptPolicy::PaletteOnly, Lang::En) => "Palette only (keep layout)",
        (PromptPolicy::ManagedTemplate, Lang::Zh) => "启用主题完整模板",
        (PromptPolicy::ManagedTemplate, Lang::En) => "Theme managed template",
        (PromptPolicy::Disabled, Lang::Zh) => "跳过 Prompt 管理",
        (PromptPolicy::Disabled, Lang::En) => "Skip prompt management",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_input(user_prompt_config: bool) -> InitWizardInput {
        InitWizardInput {
            themes: vec![
                PickerItem::new("nerv-eva", "NERV UNIT-02"),
                PickerItem::new("starlight-8bit", "Starlight 8-Bit"),
            ],
            detected_terminal: Some("ghostty".into()),
            detected_shell: Some("/bin/zsh".into()),
            v1_detected: true,
            user_prompt_config,
            default_render_only: false,
            default_theme: Some("nerv-eva".into()),
            default_profile: None,
            lang: Lang::Zh,
        }
    }

    #[test]
    fn detected_default_profile_is_preserved() {
        let mut input = sample_input(false);
        input.default_profile = Some(RenderingProfile::Static);
        let session = InitWizardSession::new(input);
        assert_eq!(session.profile, RenderingProfile::Static);
    }

    #[test]
    fn one_enter_confirms_safe_defaults() {
        let mut session = InitWizardSession::new(sample_input(true));
        assert!(!session.customize_open);
        assert_eq!(session.prompt_policy, PromptPolicy::PaletteOnly);
        let outcome = session.handle(WizardEvent::Confirm);
        match outcome {
            WizardOutcome::Confirm(choices) => {
                assert_eq!(choices.theme, "nerv-eva");
                assert_eq!(choices.profile, RenderingProfile::Balanced);
                assert_eq!(choices.prompt_policy, PromptPolicy::PaletteOnly);
                assert!(!choices.aliases);
            }
            other => panic!("expected Confirm, got {other:?}"),
        }
    }

    #[test]
    fn customize_toggles_and_navigation_work() {
        let mut session = InitWizardSession::new(sample_input(false));
        assert_eq!(session.prompt_policy, PromptPolicy::ManagedTemplate);
        session.handle(WizardEvent::Down);
        session.handle(WizardEvent::ToggleCustomize);
        assert!(session.customize_open);
        session.handle(WizardEvent::CycleProfile);
        session.handle(WizardEvent::CyclePromptPolicy);
        session.handle(WizardEvent::ToggleAliases);
        session.handle(WizardEvent::ToggleRenderOnly);

        let choices = session.to_choices();
        assert_eq!(choices.theme, "starlight-8bit");
        assert_eq!(choices.profile, RenderingProfile::Eco);
        assert_eq!(choices.prompt_policy, PromptPolicy::Disabled);
        assert!(choices.aliases);
        assert!(choices.render_only);
    }

    #[test]
    fn cancel_returns_cancel_without_mutating() {
        let mut session = InitWizardSession::new(sample_input(false));
        assert_eq!(session.handle(WizardEvent::Cancel), WizardOutcome::Cancel);
    }
}
