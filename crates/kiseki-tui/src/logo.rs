//! Kiseki 8-bit pixel terminal window logo (adapted 1:1 from `assets/logo.svg`).
//!
//! Renders either as crisp TrueColor half-blocks (`▀▄█`, 22 cols × 11 rows) or
//! as a 100% pure-ASCII box fallback (`22 cols × 9 rows`) when color is
//! disabled or the terminal is constrained. Never depends on Nerd Font glyphs.

use kiseki_types::Color;
use ratatui::style::{Color as RColor, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::BorderType;

/// Terminal color / glyph rendering capability for TUI & CLI banners.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TuiColorMode {
    /// Full 24-bit TrueColor RGB + full-frame theme background fill.
    TrueColor,
    /// 256-color fallback (e.g. macOS `Apple_Terminal`, which lacks 24-bit RGB).
    Ansi256,
    /// `NO_COLOR` or `TERM=dumb`: zero ANSI color escapes, pure ASCII chrome.
    Plain,
}

impl TuiColorMode {
    pub fn border_type(self) -> BorderType {
        match self {
            Self::Plain => BorderType::Plain,
            Self::TrueColor | Self::Ansi256 => BorderType::Rounded,
        }
    }

    pub fn spinner(self, tick: usize) -> &'static str {
        const BRAILLE: &[&str] = &["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
        const ASCII: &[&str] = &["-", "\\", "|", "/"];
        match self {
            Self::Plain => ASCII[tick % ASCII.len()],
            Self::TrueColor | Self::Ansi256 => BRAILLE[tick % BRAILLE.len()],
        }
    }

    pub fn map_rgb(self, c: (u8, u8, u8)) -> RColor {
        match self {
            Self::TrueColor => RColor::Rgb(c.0, c.1, c.2),
            Self::Ansi256 => RColor::Indexed(rgb_to_ansi256(c.0, c.1, c.2)),
            Self::Plain => RColor::Reset,
        }
    }

    pub fn frame_style(self, swatch: &ThemeSwatch) -> Style {
        match self {
            Self::Plain => Style::default(),
            Self::TrueColor | Self::Ansi256 => Style::default()
                .bg(self.map_rgb(swatch.bg))
                .fg(self.map_rgb(swatch.fg)),
        }
    }

    pub fn highlight_style(self, swatch: &ThemeSwatch) -> Style {
        match self {
            Self::Plain => Style::default().add_modifier(Modifier::REVERSED),
            Self::TrueColor | Self::Ansi256 => Style::default().bg(self.map_rgb(swatch.surface)),
        }
    }
}

/// Converts an sRGB triplet to the nearest xterm-256 color index (16..=255).
pub fn rgb_to_ansi256(r: u8, g: u8, b: u8) -> u8 {
    // 6x6x6 color cube (indices 16..=231)
    const STEPS: [u8; 6] = [0, 95, 135, 175, 215, 255];
    let nearest_step = |v: u8| -> (u8, u8) {
        let mut best_idx = 0u8;
        let mut best_dist = u16::MAX;
        for (i, &s) in STEPS.iter().enumerate() {
            let d = v.abs_diff(s) as u16;
            if d < best_dist {
                best_dist = d;
                best_idx = i as u8;
            }
        }
        (best_idx, STEPS[best_idx as usize])
    };
    let (ri, rv) = nearest_step(r);
    let (gi, gv) = nearest_step(g);
    let (bi, bv) = nearest_step(b);
    let cube_idx = 16 + 36 * ri + 6 * gi + bi;
    let cube_err = sq_dist((r, g, b), (rv, gv, bv));

    // 24-step grayscale ramp (indices 232..=255: 8, 18, ..., 238)
    let avg = ((r as u16 + g as u16 + b as u16) / 3) as u8;
    let gray_step = avg.saturating_sub(8) / 10;
    let gray_step = gray_step.min(23);
    let gv_gray = 8 + 10 * gray_step;
    let gray_idx = 232 + gray_step;
    let gray_err = sq_dist((r, g, b), (gv_gray, gv_gray, gv_gray));

    if gray_err < cube_err {
        gray_idx
    } else {
        cube_idx
    }
}

fn sq_dist(a: (u8, u8, u8), b: (u8, u8, u8)) -> u32 {
    let dr = a.0 as i32 - b.0 as i32;
    let dg = a.1 as i32 - b.1 as i32;
    let db = a.2 as i32 - b.2 as i32;
    (dr * dr + dg * dg + db * db) as u32
}

/// Detects the active terminal color capability from standard environment hints.
pub fn detect_color_mode() -> TuiColorMode {
    detect_color_mode_from(
        std::env::var_os("NO_COLOR").is_some(),
        std::env::var("TERM").ok().as_deref(),
        std::env::var("TERM_PROGRAM").ok().as_deref(),
        std::env::var("COLORTERM").ok().as_deref(),
    )
}

pub(crate) fn detect_color_mode_from(
    no_color: bool,
    term: Option<&str>,
    term_program: Option<&str>,
    colorterm: Option<&str>,
) -> TuiColorMode {
    if no_color || term.is_some_and(|t| t == "dumb") {
        return TuiColorMode::Plain;
    }
    let has_truecolor = colorterm.is_some_and(|ct| {
        let lower = ct.to_ascii_lowercase();
        lower.contains("truecolor") || lower.contains("24bit")
    });
    if !has_truecolor && term_program.is_some_and(|tp| tp.eq_ignore_ascii_case("apple_terminal")) {
        return TuiColorMode::Ansi256;
    }
    TuiColorMode::TrueColor
}

/// Mode-adapted Ratatui colors derived from a [`ThemeSwatch`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SwatchColors {
    pub mode: TuiColorMode,
    pub bg: RColor,
    pub surface: RColor,
    pub border: RColor,
    pub fg: RColor,
    pub muted: RColor,
    pub accent: RColor,
    pub secondary: RColor,
    pub tertiary: RColor,
    pub star: RColor,
    pub green: RColor,
    pub yellow: RColor,
    pub red: RColor,
}

impl SwatchColors {
    pub fn map(&self, c: (u8, u8, u8)) -> RColor {
        self.mode.map_rgb(c)
    }
}

/// Compact color palette used to tint the TUI chrome and Kiseki 8-bit logo live.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThemeSwatch {
    pub bg: (u8, u8, u8),
    pub surface: (u8, u8, u8),
    pub border: (u8, u8, u8),
    pub fg: (u8, u8, u8),
    pub muted: (u8, u8, u8),
    pub accent: (u8, u8, u8),
    pub secondary: (u8, u8, u8),
    pub tertiary: (u8, u8, u8),
    pub star: (u8, u8, u8),
    pub dot_red: (u8, u8, u8),
    pub dot_yellow: (u8, u8, u8),
    pub dot_green: (u8, u8, u8),
}

impl Default for ThemeSwatch {
    /// Starlight 8-Bit brand defaults matching `assets/logo.svg`.
    fn default() -> Self {
        Self {
            bg: (10, 15, 37),            // #0A0F25
            surface: (23, 32, 70),       // #172046
            border: (122, 162, 247),     // #7AA2F7
            fg: (232, 236, 255),         // #E8ECFF
            muted: (92, 101, 153),       // #5C6599
            accent: (255, 130, 184),     // #FF82B8
            secondary: (102, 240, 255),  // #66F0FF
            tertiary: (180, 142, 254),   // #B48EFE
            star: (255, 229, 163),       // #FFE5A3
            dot_red: (255, 107, 139),    // #FF6B8B
            dot_yellow: (255, 213, 128), // #FFD580
            dot_green: (114, 241, 184),  // #72F1B8
        }
    }
}

impl ThemeSwatch {
    #[allow(clippy::too_many_arguments)]
    pub fn from_theme_colors(
        bg: Color,
        surface: Color,
        border: Color,
        fg: Color,
        muted: Color,
        accent: Color,
        secondary: Color,
        tertiary: Color,
        star: Color,
        dot_red: Color,
        dot_yellow: Color,
        dot_green: Color,
    ) -> Self {
        Self {
            bg: bg.rgb(),
            surface: surface.rgb(),
            border: border.rgb(),
            fg: fg.rgb(),
            muted: muted.rgb(),
            accent: accent.rgb(),
            secondary: secondary.rgb(),
            tertiary: tertiary.rgb(),
            star: star.rgb(),
            dot_red: dot_red.rgb(),
            dot_yellow: dot_yellow.rgb(),
            dot_green: dot_green.rgb(),
        }
    }

    pub fn r_bg(self) -> RColor {
        rgb(self.bg)
    }

    pub fn r_surface(self) -> RColor {
        rgb(self.surface)
    }

    pub fn r_border(self) -> RColor {
        rgb(self.border)
    }

    pub fn r_fg(self) -> RColor {
        rgb(self.fg)
    }

    pub fn r_muted(self) -> RColor {
        rgb(self.muted)
    }

    pub fn r_accent(self) -> RColor {
        rgb(self.accent)
    }

    pub fn r_secondary(self) -> RColor {
        rgb(self.secondary)
    }

    pub fn r_tertiary(self) -> RColor {
        rgb(self.tertiary)
    }

    pub fn r_star(self) -> RColor {
        rgb(self.star)
    }

    pub fn r_green(self) -> RColor {
        rgb(self.dot_green)
    }

    pub fn r_yellow(self) -> RColor {
        rgb(self.dot_yellow)
    }

    pub fn r_red(self) -> RColor {
        rgb(self.dot_red)
    }

    pub fn for_mode(self, mode: TuiColorMode) -> SwatchColors {
        SwatchColors {
            mode,
            bg: mode.map_rgb(self.bg),
            surface: mode.map_rgb(self.surface),
            border: mode.map_rgb(self.border),
            fg: mode.map_rgb(self.fg),
            muted: mode.map_rgb(self.muted),
            accent: mode.map_rgb(self.accent),
            secondary: mode.map_rgb(self.secondary),
            tertiary: mode.map_rgb(self.tertiary),
            star: mode.map_rgb(self.star),
            green: mode.map_rgb(self.dot_green),
            yellow: mode.map_rgb(self.dot_yellow),
            red: mode.map_rgb(self.dot_red),
        }
    }
}

fn rgb(c: (u8, u8, u8)) -> RColor {
    RColor::Rgb(c.0, c.1, c.2)
}

/// 22×22 pixel matrix faithfully derived from `assets/logo.svg`:
/// - `B`: neon outer frame (`border`)
/// - `C`: top-left / bottom-left corner pixel (`secondary`)
/// - `P`: top-right / bottom-right corner & cursor `_` (`accent`)
/// - `T`: titlebar fill (`surface`)
/// - `R`, `Y`, `G`: traffic-light window dots (`dot_red`, `dot_yellow`, `dot_green`)
/// - `D`: midnight CRT window body (`bg`)
/// - `>`: glowing `>` prompt chevron (`secondary`)
/// - `S`: 4-point Kiseki star (`star`)
/// - `W`: star center highlight (`#FFFFFF`)
/// - `K`: companion sparkle (`tertiary`)
/// - `L`: subtle bottom CRT scanline bar (`surface`)
/// - `.`: transparent outside window
const FULL_LOGO_GRID: [&str; 22] = [
    ".CBBBBBBBBBBBBBBBBBBP.",
    "CTTTTTTTTTTTTTTTTTTTTP",
    "BTRDTYDTGDTTTTTTTTTTTB",
    "BTTTTTTTTTTTTTTTTTTTTB",
    "BBBBBBBBBBBBBBBBBBBBBB",
    "BDDDDDDDDDDDDDDDDDDDDB",
    "BDDDDDDDDDDDDDDDSDDDDB",
    "BDDDDDDDDDDPDDDSWSDDDB",
    "BDDD>>DDDDDDDDDSSSDDDB",
    "BDDDD>>DDDDDDDDDSDDDDB",
    "BDDDDD>>DDDDDDDDDDDDDB",
    "BDDDDDD>>DDDDDDDDDKDDB",
    "BDDDDD>>DDDDDDDDDDDDDB",
    "BDDDD>>DDDDDDDDDDDDDDB",
    "BDDD>>DDDddddddDDDDDDB",
    "BDDDDDDDDPPPPPPDDDKDDB",
    "BDDDDDDDDPPPPPPDDKKDDB",
    "BDDDDDDDDDDDDDDDDDDDDB",
    "BDDLLLLLLLLLLLLLLLLDDB",
    "BDDDDDDDDDDDDDDDDDDDDB",
    "CDDDDDDDDDDDDDDDDDDDDP",
    ".CBBBBBBBBBBBBBBBBBBP.",
];

/// Compact 12×10 pixel matrix (12 cols × 5 rows in half-blocks) for CLI banners.
const MINI_LOGO_GRID: [&str; 10] = [
    ".CBBBBBBBBP.",
    "BTRTYTGTTTTB",
    "BBBBBBBBBBBB",
    "BDD>DDDDSDDB",
    "BDDD>DDSWSDb",
    "BDD>DDDDSDDB",
    "BDDDDPPPDKDB",
    "BDDLLLLLLDDB",
    "BDDDDDDDDDDB",
    ".CBBBBBBBBP.",
];

fn pixel_color(ch: char, s: &ThemeSwatch) -> Option<(u8, u8, u8)> {
    match ch {
        '.' => None,
        'B' | 'b' => Some(s.border),
        'C' => Some(s.secondary),
        'P' => Some(s.accent),
        'T' | 'L' => Some(s.surface),
        'R' => Some(s.dot_red),
        'Y' => Some(s.dot_yellow),
        'G' => Some(s.dot_green),
        'D' | 'd' => Some(s.bg),
        '>' => Some(s.secondary),
        'S' => Some(s.star),
        'W' => Some((255, 255, 255)),
        'K' => Some(s.tertiary),
        _ => None,
    }
}

/// Renders the Kiseki logo for Ratatui, honoring [`TuiColorMode`].
pub fn logo_ratatui_lines_for_mode(swatch: &ThemeSwatch, mode: TuiColorMode) -> Vec<Line<'static>> {
    if mode != TuiColorMode::TrueColor {
        return ascii_logo_ratatui_lines_for_mode(swatch, mode);
    }
    let mut lines = Vec::with_capacity(FULL_LOGO_GRID.len() / 2);
    for pair in FULL_LOGO_GRID.chunks_exact(2) {
        let top_chars: Vec<char> = pair[0].chars().collect();
        let bot_chars: Vec<char> = pair[1].chars().collect();
        let mut spans = Vec::with_capacity(top_chars.len());
        for (tc, bc) in top_chars.into_iter().zip(bot_chars) {
            let top = pixel_color(tc, swatch);
            let bot = pixel_color(bc, swatch);
            let span = match (top, bot) {
                (None, None) => Span::raw(" "),
                (Some(t), None) => Span::styled("▀", Style::default().fg(rgb(t))),
                (None, Some(b)) => Span::styled("▄", Style::default().fg(rgb(b))),
                (Some(t), Some(b)) if t == b => Span::styled("█", Style::default().fg(rgb(t))),
                (Some(t), Some(b)) => Span::styled("▀", Style::default().fg(rgb(t)).bg(rgb(b))),
            };
            spans.push(span);
        }
        lines.push(Line::from(spans));
    }
    lines
}

/// Renders the 22×11 TrueColor half-block Kiseki logo for Ratatui.
pub fn logo_ratatui_lines(swatch: &ThemeSwatch, ascii_only: bool) -> Vec<Line<'static>> {
    if ascii_only {
        ascii_logo_ratatui_lines_for_mode(swatch, detect_color_mode())
    } else {
        logo_ratatui_lines_for_mode(swatch, TuiColorMode::TrueColor)
    }
}

/// Pure-ASCII 22×9 fallback logo (100% 1-col ASCII, zero alignment drift).
pub fn ascii_logo_ratatui_lines(swatch: &ThemeSwatch) -> Vec<Line<'static>> {
    ascii_logo_ratatui_lines_for_mode(swatch, TuiColorMode::TrueColor)
}

/// Pure-ASCII 22×9 fallback logo adapted to [`TuiColorMode`] (`Plain` emits zero ANSI color).
pub fn ascii_logo_ratatui_lines_for_mode(
    swatch: &ThemeSwatch,
    mode: TuiColorMode,
) -> Vec<Line<'static>> {
    let (border, prompt, cursor, star, r, y, g) = if mode == TuiColorMode::Plain {
        let plain = Style::default();
        (
            plain,
            plain.add_modifier(Modifier::BOLD),
            plain.add_modifier(Modifier::BOLD),
            plain.add_modifier(Modifier::BOLD),
            plain,
            plain,
            plain,
        )
    } else {
        let pal = swatch.for_mode(mode);
        (
            Style::default().fg(pal.border),
            Style::default()
                .fg(pal.secondary)
                .add_modifier(Modifier::BOLD),
            Style::default().fg(pal.accent).add_modifier(Modifier::BOLD),
            Style::default().fg(pal.star).add_modifier(Modifier::BOLD),
            Style::default().fg(pal.red),
            Style::default().fg(pal.yellow),
            Style::default().fg(pal.green),
        )
    };

    vec![
        Line::from(Span::styled("+--------------------+", border)),
        Line::from(vec![
            Span::styled("| ", border),
            Span::styled("o", r),
            Span::raw(" "),
            Span::styled("o", y),
            Span::raw(" "),
            Span::styled("o", g),
            Span::raw("              "),
            Span::styled("|", border),
        ]),
        Line::from(Span::styled("+--------------------+", border)),
        Line::from(vec![
            Span::styled("|", border),
            Span::raw("              "),
            Span::styled("*", star),
            Span::raw("     "),
            Span::styled("|", border),
        ]),
        Line::from(vec![
            Span::styled("|", border),
            Span::raw("   "),
            Span::styled("\\", prompt),
            Span::raw("         "),
            Span::styled("-*-", star),
            Span::raw("    "),
            Span::styled("|", border),
        ]),
        Line::from(vec![
            Span::styled("|", border),
            Span::raw("    "),
            Span::styled(">", prompt),
            Span::raw("         "),
            Span::styled("*", star),
            Span::raw("     "),
            Span::styled("|", border),
        ]),
        Line::from(vec![
            Span::styled("|", border),
            Span::raw("   "),
            Span::styled("/", prompt),
            Span::raw("   "),
            Span::styled("_____", cursor),
            Span::raw("        "),
            Span::styled("|", border),
        ]),
        Line::from(vec![
            Span::styled("|", border),
            Span::raw("                    "),
            Span::styled("|", border),
        ]),
        Line::from(Span::styled("+--------------------+", border)),
    ]
}

/// Renders the compact 12×5 Kiseki window logo as ANSI strings for CLI banners.
pub fn render_mini_cli_logo(swatch: &ThemeSwatch, color: bool) -> Vec<String> {
    let mode = if color {
        detect_color_mode()
    } else {
        TuiColorMode::Plain
    };
    if mode == TuiColorMode::Plain {
        return vec![
            "+----------+".to_string(),
            "| o o o    |".to_string(),
            "+----------+".to_string(),
            "|  > _   * |".to_string(),
            "+----------+".to_string(),
        ];
    }
    let mut out = Vec::with_capacity(MINI_LOGO_GRID.len() / 2);
    for pair in MINI_LOGO_GRID.chunks_exact(2) {
        let mut line = String::new();
        for (tc, bc) in pair[0].chars().zip(pair[1].chars()) {
            let top = pixel_color(tc, swatch);
            let bot = pixel_color(bc, swatch);
            match (mode, top, bot) {
                (_, None, None) => line.push(' '),
                (TuiColorMode::TrueColor, Some((r, g, b)), None) => {
                    line.push_str(&format!("\x1b[38;2;{r};{g};{b}m▀\x1b[0m"));
                }
                (TuiColorMode::TrueColor, None, Some((r, g, b))) => {
                    line.push_str(&format!("\x1b[38;2;{r};{g};{b}m▄\x1b[0m"));
                }
                (TuiColorMode::TrueColor, Some(t), Some(b)) if t == b => {
                    line.push_str(&format!("\x1b[38;2;{};{};{}m█\x1b[0m", t.0, t.1, t.2));
                }
                (TuiColorMode::TrueColor, Some((tr, tg, tb)), Some((br, bg, bb))) => {
                    line.push_str(&format!(
                        "\x1b[38;2;{tr};{tg};{tb};48;2;{br};{bg};{bb}m▀\x1b[0m"
                    ));
                }
                (TuiColorMode::Ansi256, Some((r, g, b)), None) => {
                    let fg = rgb_to_ansi256(r, g, b);
                    line.push_str(&format!("\x1b[38;5;{fg}m▀\x1b[0m"));
                }
                (TuiColorMode::Ansi256, None, Some((r, g, b))) => {
                    let fg = rgb_to_ansi256(r, g, b);
                    line.push_str(&format!("\x1b[38;5;{fg}m▄\x1b[0m"));
                }
                (TuiColorMode::Ansi256, Some(t), Some(b)) if t == b => {
                    let fg = rgb_to_ansi256(t.0, t.1, t.2);
                    line.push_str(&format!("\x1b[38;5;{fg}m█\x1b[0m"));
                }
                (TuiColorMode::Ansi256, Some((tr, tg, tb)), Some((br, bg, bb))) => {
                    let fg = rgb_to_ansi256(tr, tg, tb);
                    let bg = rgb_to_ansi256(br, bg, bb);
                    line.push_str(&format!("\x1b[38;5;{fg};48;5;{bg}m▀\x1b[0m"));
                }
                (TuiColorMode::Plain, _, _) => unreachable!(),
            }
        }
        out.push(line);
    }
    out
}

/// True when the terminal likely lacks TrueColor or `NO_COLOR` is active.
pub fn prefer_ascii_logo() -> bool {
    detect_color_mode() != TuiColorMode::TrueColor
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_logo_grid_rows_have_uniform_width() {
        for row in FULL_LOGO_GRID {
            assert_eq!(row.chars().count(), 22);
        }
    }

    #[test]
    fn mini_logo_grid_rows_have_uniform_width() {
        for row in MINI_LOGO_GRID {
            assert_eq!(row.chars().count(), 12);
        }
    }

    #[test]
    fn renders_both_halfblock_and_ascii_variants() {
        let swatch = ThemeSwatch::default();
        assert_eq!(logo_ratatui_lines(&swatch, false).len(), 11);
        assert_eq!(logo_ratatui_lines(&swatch, true).len(), 9);
        assert_eq!(render_mini_cli_logo(&swatch, true).len(), 5);
        assert_eq!(render_mini_cli_logo(&swatch, false).len(), 5);
    }

    #[test]
    fn detects_apple_terminal_and_no_color_modes() {
        assert_eq!(
            detect_color_mode_from(
                true,
                Some("xterm-256color"),
                Some("ghostty"),
                Some("truecolor")
            ),
            TuiColorMode::Plain
        );
        assert_eq!(
            detect_color_mode_from(false, Some("dumb"), None, None),
            TuiColorMode::Plain
        );
        assert_eq!(
            detect_color_mode_from(false, Some("xterm-256color"), Some("Apple_Terminal"), None),
            TuiColorMode::Ansi256
        );
        assert_eq!(
            detect_color_mode_from(
                false,
                Some("xterm-256color"),
                Some("ghostty"),
                Some("truecolor")
            ),
            TuiColorMode::TrueColor
        );

        let swatch = ThemeSwatch::default();
        for line in ascii_logo_ratatui_lines_for_mode(&swatch, TuiColorMode::Plain) {
            for span in line.spans {
                assert!(
                    span.style.fg.is_none() && span.style.bg.is_none(),
                    "Plain/NO_COLOR mode must not emit fg/bg colors"
                );
            }
        }
    }
}
