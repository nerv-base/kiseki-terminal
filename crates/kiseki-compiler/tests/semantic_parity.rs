//! Cross-target semantic parity integration tests.
//!
//! Constructs synthetic themes where **every single semantic token carries a
//! unique value** (no accidental aliasing between `surfaces.crust` and
//! `ui.tabBarBg`, or `diff.addFg` and `diff.inlineAddBg`), compiles the full
//! ecosystem artifact map in one shot, parses every output back, and asserts
//! that all targets preserve the exact same semantic meaning—including
//! reversible unit conversions (`0..100%`, `1 - opacity`, sRGB floats, 16-bit
//! RGB, macOS `1.25x` CoreText scaling, WezTerm layered background compositing)
//! and light/dark + rendering-profile invariants.

use std::collections::BTreeMap;

use kiseki_compiler::windows_terminal::WtVisualPayload;
use kiseki_compiler::{compile, CompileInput, CompileOptions};
use kiseki_schema::tokens::{
    FzfBorder, FzfOverrides, MacosTitlebarStyle, PromptSegmentColors, SafeZoneSide,
    TerminalOverrides, TypographyStyle,
};
use kiseki_schema::{
    AccentTokens, AnsiTokens, AtmosphereTokens, Author, CodeSafeZone, Composition, CursorShape,
    FastfetchFieldLabels, FastfetchOverrides, FontWeight, InteractionTokens, LayerKind,
    OverrideTokens, Padding, PaletteTokens, PartialDiffTokens, PartialSyntaxTokens,
    PartialUiTokens, PromptOverrides, PromptPreset, ResolvedTheme, SemanticTokens,
    ShaderAtmosphere, ShaderParamValue, SurfaceTokens, TextTokens, ThemeManifest, ThemePack,
    ThemeTokens, TypographyTokens, UserOverrides, WallpaperAlignment, WallpaperAtmosphere,
    WallpaperFit, WindowAtmosphere, SCHEMA_VERSION,
};
use kiseki_types::{Appearance, Color, PromptPolicy, RenderingProfile, ThemeId};
use serde_json::Value;

const NERV_GLSL: &str = include_str!("../../../themes/nerv-eva/shaders/live.glsl");
const NERV_HLSL: &str = include_str!("../../../themes/nerv-eva/shaders/live.hlsl");
const NERV_LOGO: &str = include_str!("../../../themes/nerv-eva/assets/logo.txt");

fn hex(raw: &str) -> Color {
    Color::parse_hex(raw).expect("valid test hex")
}

/// Builds a dark theme where every single color token across L1, L2 and L5 has
/// a globally unique hex code so any wrong-slot mapping fails immediately.
fn distinct_dark_pack() -> ThemePack {
    let manifest = ThemeManifest {
        schema_ref: None,
        schema_version: SCHEMA_VERSION,
        id: ThemeId::new("parity-dark").unwrap(),
        name: "Parity Dark".to_string(),
        name_i18n: None,
        subtitle: Some("Cross-target parity fixture".to_string()),
        subtitle_i18n: None,
        version: "1.0.0".to_string(),
        appearance: Appearance::Dark,
        category: Default::default(),
        tuned_for: Vec::new(),
        paired_theme: Some(ThemeId::new("parity-light").unwrap()),
        tags: vec!["dark".to_string()],
        authors: vec![Author {
            name: "kiseki".to_string(),
            url: None,
        }],
        license: "MIT".to_string(),
        credits_file: "CREDITS.md".to_string(),
        layers: vec![
            LayerKind::Palette,
            LayerKind::Syntax,
            LayerKind::Ui,
            LayerKind::Atmosphere,
            LayerKind::Typography,
            LayerKind::Overrides,
        ],
        min_engine_version: None,
        preview: None,
        previews: None,
        provenance: None,
    };

    let mut params = BTreeMap::new();
    params.insert("scanPeriodSec".to_string(), ShaderParamValue::Number(7.5));
    params.insert(
        "glitchIntervalSec".to_string(),
        ShaderParamValue::Number(6.0),
    );
    params.insert(
        "narrowFadeAspect".to_string(),
        ShaderParamValue::Number(1.2),
    );
    params.insert("heartbeatHz".to_string(), ShaderParamValue::Number(1.9));
    params.insert("hexCellPx".to_string(), ShaderParamValue::Number(46.0));

    let tokens = ThemeTokens {
        schema_ref: None,
        schema_version: SCHEMA_VERSION,
        palette: PaletteTokens {
            surfaces: SurfaceTokens {
                crust: hex("#040506"),
                mantle: hex("#0A0B0D"),
                base: hex("#0E1014"),
                surface0: hex("#161920"),
                surface1: hex("#1F242E"),
                surface2: hex("#323A4A"),
                overlay0: hex("#545F75"),
                overlay1: hex("#7E8BA6"),
            },
            text: TextTokens {
                primary: hex("#F1F4FA"),
                secondary: hex("#D4DCF0"),
                muted: hex("#8B98B5"),
                inverse: hex("#050608"),
            },
            accents: AccentTokens {
                primary: hex("#F26C29"),
                secondary: hex("#E03A52"),
                tertiary: hex("#52C4F5"),
            },
            semantic: SemanticTokens {
                error: hex("#F54251"),
                warning: hex("#F7CA54"),
                success: hex("#42E38F"),
                info: hex("#5CA8FF"),
                hint: hex("#C28CFF"),
            },
            interaction: InteractionTokens {
                cursor: hex("#FA8132"),
                cursor_text: hex("#07080B"),
                selection_bg: hex("#362038"),
                selection_fg: hex("#FDF6FF"),
                match_bg: hex("#453118"),
                match_fg: hex("#FFE29E"),
            },
            ansi: AnsiTokens {
                black: hex("#111319"),
                red: hex("#E63946"),
                green: hex("#3ED985"),
                yellow: hex("#F2B830"),
                blue: hex("#4A9FF5"),
                magenta: hex("#D966C8"),
                cyan: hex("#3DD9D2"),
                white: hex("#D9E0EE"),
                bright_black: hex("#69758C"),
                bright_red: hex("#FF6B78"),
                bright_green: hex("#7AF2B0"),
                bright_yellow: hex("#FFE07D"),
                bright_blue: hex("#85C4FF"),
                bright_magenta: hex("#F29BE6"),
                bright_cyan: hex("#7FF2EC"),
                bright_white: hex("#FAFCFF"),
            },
        },
        syntax: Some(PartialSyntaxTokens {
            keyword: Some(hex("#FF5468")),
            operator: Some(hex("#F77F38")),
            function: Some(hex("#61D6FF")),
            method: Some(hex("#8CE4FF")),
            r#type: Some(hex("#F5C242")),
            variable: Some(hex("#EBF0FA")),
            parameter: Some(hex("#FFB46E")),
            property: Some(hex("#73BAFF")),
            string: Some(hex("#69E8A4")),
            escape: Some(hex("#9AF7C6")),
            number: Some(hex("#FF9E57")),
            boolean: Some(hex("#FFAB6B")),
            constant: Some(hex("#E89EFF")),
            comment: Some(hex("#8291B0")),
            punctuation: Some(hex("#9AA8C4")),
            tag: Some(hex("#ED4C67")),
            attribute: Some(hex("#F7D16B")),
            r#macro: Some(hex("#CC85FF")),
            invalid: Some(hex("#FF3347")),
        }),
        diff: Some(PartialDiffTokens {
            add_fg: Some(hex("#35D680")),
            add_bg: Some(hex("#102B1F")),
            delete_fg: Some(hex("#F2495A")),
            delete_bg: Some(hex("#301319")),
            change_fg: Some(hex("#F2C044")),
            change_bg: Some(hex("#2E2612")),
            inline_add_bg: Some(hex("#1A4A33")),
            inline_delete_bg: Some(hex("#521D27")),
            context_fg: None,
            hunk_header_fg: None,
        }),
        ui: Some(PartialUiTokens {
            window_frame: Some(hex("#3A4357")),
            window_frame_unfocused: Some(hex("#1B202B")),
            // Deliberately distinct from `surfaces.crust` (#040506) to catch crust aliasing!
            tab_bar_bg: Some(hex("#080B12")),
            tab_bar_unfocused_bg: Some(hex("#05070C")),
            tab_active_bg: Some(hex("#1C2230")),
            tab_active_fg: Some(hex("#F6F8FC")),
            tab_inactive_bg: Some(hex("#11151F")),
            tab_inactive_fg: Some(hex("#73819E")),
            statusline_bg: Some(hex("#181D29")),
            statusline_fg: Some(hex("#E4EAF7")),
            border: Some(hex("#3D475C")),
            border_focused: Some(hex("#F57A33")),
            panel_bg: Some(hex("#131721")),
        }),
        markdown: None,
        agent: None,
        atmosphere: Some(AtmosphereTokens {
            window: Some(WindowAtmosphere {
                opacity: 0.92,
                unfocused_opacity: 0.84.into(),
                blur: true,
                blur_radius: Some(24),
                use_mica: true,
                padding: Some(Padding { x: 14, y: 10 }),
            }),
            wallpaper: Some(WallpaperAtmosphere {
                path: "assets/wallpaper.png".to_string(),
                opacity: Some(0.65),
                unfocused_opacity: Some(0.35),
                alignment: Some(WallpaperAlignment::TopRight),
                fit: Some(WallpaperFit::Contain),
                code_safe_zone: Some(CodeSafeZone {
                    side: SafeZoneSide::Left,
                    start_x: 0.0,
                    end_x: 0.58,
                }),
                variants: None,
            }),
            shader: Some(ShaderAtmosphere {
                glsl: Some("shaders/live.glsl".to_string()),
                hlsl: Some("shaders/live.hlsl".to_string()),
                profiles: vec![RenderingProfile::Eco, RenderingProfile::Balanced],
                default_profile: Some(RenderingProfile::Balanced),
                params,
            }),
        }),
        typography: Some(TypographyTokens {
            style: Some(TypographyStyle::Modern),
            families: vec![
                "JetBrainsMono Nerd Font".to_string(),
                "Maple Mono NF CN".to_string(),
            ],
            size_pt: Some(12.0),
            line_height: Some(1.32),
            weight: Some(FontWeight::Medium),
            ligatures: Some(true),
        }),
        overrides: Some(OverrideTokens {
            terminal: Some(TerminalOverrides {
                cursor_shape: Some(CursorShape::Underline),
                cursor_blink: Some(true),
                macos_titlebar_style: Some(MacosTitlebarStyle::Transparent),
            }),
            prompt: Some(PromptOverrides {
                preset: Some(PromptPreset::ShrineRibbon),
                badge_text: Some("P1".to_string()),
                ok_label: Some("OK".to_string()),
                error_label: Some("NG".to_string()),
                prompt_symbol: Some("❯".to_string()),
                console_title_prefix: Some("PARITY".to_string()),
                segment_colors: Some(PromptSegmentColors {
                    badge_bg: Some(hex("#D93848")),
                    badge_fg: Some(hex("#FFF5EB")),
                    path_bg: Some(hex("#1A202E")),
                    path_fg: Some(hex("#EDF2FC")),
                    git_bg: Some(hex("#211A2B")),
                    git_fg: Some(hex("#B899FF")),
                }),
            }),
            fzf: Some(FzfOverrides {
                border: Some(FzfBorder::Rounded),
                prompt: Some("❯ ".to_string()),
                pointer: Some("▶".to_string()),
                marker: Some("★".to_string()),
            }),
            fastfetch: Some(FastfetchOverrides {
                logo_path: Some("assets/logo.txt".to_string()),
                header_title: Some("PARITY CHECK".to_string()),
                field_labels: Some(FastfetchFieldLabels {
                    title: Some("USER".to_string()),
                    os: Some("OS".to_string()),
                    shell: Some("SH".to_string()),
                    terminal: Some("TERM".to_string()),
                    cpu: Some("CPU".to_string()),
                    memory: Some("RAM".to_string()),
                    uptime: Some("UP".to_string()),
                }),
            }),
            claude_code: None,
            opencode: None,
            pi: None,

            ..Default::default()
        }),
    };

    ThemePack { manifest, tokens }
}

/// Builds a light theme pack for verifying light-appearance derivation,
/// WCAG AAA accessibility repair (darkening), shader `KISEKI_IS_LIGHT` and
/// dark/light flag propagation across targets.
fn distinct_light_pack() -> ThemePack {
    let mut pack = distinct_dark_pack();
    pack.manifest.id = ThemeId::new("parity-light").unwrap();
    pack.manifest.name = "Parity Light".to_string();
    pack.manifest.appearance = Appearance::Light;
    pack.manifest.paired_theme = Some(ThemeId::new("parity-dark").unwrap());
    pack.tokens.palette = PaletteTokens {
        surfaces: SurfaceTokens {
            crust: hex("#E6E9EF"),
            mantle: hex("#EFF1F5"),
            base: hex("#FAFAFC"),
            surface0: hex("#ECEFF4"),
            surface1: hex("#DCE0E8"),
            surface2: hex("#BCC3D0"),
            overlay0: hex("#8C95A6"),
            overlay1: hex("#6C7587"),
        },
        text: TextTokens {
            primary: hex("#1E2330"),
            secondary: hex("#3B4254"),
            muted: hex("#636C80"),
            inverse: hex("#FAFAFC"),
        },
        accents: AccentTokens {
            primary: hex("#C94712"),
            secondary: hex("#B81D3A"),
            tertiary: hex("#1565A8"),
        },
        semantic: SemanticTokens {
            error: hex("#C61F36"),
            warning: hex("#9A6500"),
            success: hex("#147A47"),
            info: hex("#1962B5"),
            hint: hex("#6B3BB8"),
        },
        interaction: InteractionTokens {
            cursor: hex("#C94712"),
            cursor_text: hex("#FAFAFC"),
            selection_bg: hex("#D4E1F5"),
            selection_fg: hex("#171C26"),
            match_bg: hex("#FCE5B6"),
            match_fg: hex("#261D0A"),
        },
        ansi: AnsiTokens {
            black: hex("#2E3440"),
            red: hex("#BF1E33"),
            green: hex("#177A44"),
            yellow: hex("#8F6000"),
            blue: hex("#1B5FAD"),
            magenta: hex("#8C2D8C"),
            cyan: hex("#0E7573"),
            white: hex("#DCE0E8"),
            bright_black: hex("#5E677A"),
            bright_red: hex("#D62840"),
            bright_green: hex("#1B8F50"),
            bright_yellow: hex("#A67000"),
            bright_blue: hex("#2471C9"),
            bright_magenta: hex("#A33BA3"),
            bright_cyan: hex("#118A87"),
            bright_white: hex("#FFFFFF"),
        },
    };
    // Omit authored L2 so light-mode L1->L2 derivation is also exercised.
    pack.tokens.syntax = None;
    pack.tokens.diff = None;
    pack.tokens.ui = None;
    pack
}

fn compile_all(theme: &ResolvedTheme, macos_font_scale: bool) -> kiseki_compiler::CompileOutput {
    let options = CompileOptions::new("/cfg/kiseki", "/themes/parity")
        .with_font_families(theme.typography.families.clone())
        .with_macos_font_scale(macos_font_scale)
        .with_prompt_policy(PromptPolicy::ManagedTemplate);
    compile(
        &CompileInput::new(theme, options)
            .with_glsl(Some(NERV_GLSL))
            .with_hlsl(Some(NERV_HLSL))
            .with_logo(Some(NERV_LOGO)),
    )
    .expect("compile succeeds")
}

#[test]
fn wt_live_wallpaper_geometry_matches_native_static_settings() {
    use WallpaperAlignment::{BottomLeft, BottomRight, Center, TopLeft, TopRight};
    use WallpaperFit::{Contain, Cover, Fill};

    for (alignment, fit, native_anchor, anchor, native_fit, live_scale) in [
        (
            Some(BottomRight),
            Some(Cover),
            "bottomRight",
            "1.0, 1.0",
            "uniformToFill",
            "min",
        ),
        (
            Some(TopRight),
            Some(Contain),
            "topRight",
            "1.0, 0.0",
            "uniform",
            "max",
        ),
        (
            Some(BottomLeft),
            Some(Cover),
            "bottomLeft",
            "0.0, 1.0",
            "uniformToFill",
            "min",
        ),
        (
            Some(TopLeft),
            Some(Contain),
            "topLeft",
            "0.0, 0.0",
            "uniform",
            "max",
        ),
        (
            Some(Center),
            Some(Fill),
            "center",
            "0.5, 0.5",
            "fill",
            "fill",
        ),
        (None, None, "center", "0.5, 0.5", "uniformToFill", "min"),
    ] {
        let mut pack = distinct_dark_pack();
        let wallpaper = pack
            .tokens
            .atmosphere
            .as_mut()
            .unwrap()
            .wallpaper
            .as_mut()
            .unwrap();
        wallpaper.alignment = alignment;
        wallpaper.fit = fit;
        let render = |profile| compile_all(&ResolvedTheme::from_pack(&pack, profile), false);
        let still = render(RenderingProfile::Static);
        let native =
            WtVisualPayload::from_json(still.artifacts.get("wt-visual.json").unwrap()).unwrap();
        let field = |key, fallback| {
            native
                .defaults
                .get(key)
                .and_then(Value::as_str)
                .unwrap_or(fallback)
        };
        assert_eq!(field("backgroundImageAlignment", "center"), native_anchor);
        assert_eq!(
            field("backgroundImageStretchMode", "uniformToFill"),
            native_fit
        );

        let live = render(RenderingProfile::Balanced);
        let shader = live.artifacts.get("shaders/active.hlsl").unwrap();
        assert!(
            shader.contains("imgUV = kiseki_wallpaper_uv(uv, texSize, imgSize,"),
            "{native_anchor}/{native_fit}: shader does not use theme wallpaper geometry"
        );
        if live_scale == "fill" {
            assert!(shader.contains("return uv;"));
        } else {
            assert!(shader.contains(&format!("(1.0 - span) * float2({anchor})")));
            assert!(shader.contains(&format!("texelPerPx = {live_scale}(ratio.x, ratio.y)")));
            assert_eq!(shader.contains("all(imageUV >= 0.0)"), fit == Some(Contain));
        }
    }
}

fn parse_kv_eq(content: &str) -> BTreeMap<String, Vec<String>> {
    let mut map: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = trimmed.split_once('=') {
            map.entry(k.trim().to_string())
                .or_default()
                .push(v.trim().to_string());
        }
    }
    map
}

fn parse_kv_space(content: &str) -> BTreeMap<String, Vec<String>> {
    let mut map: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = trimmed.split_once(char::is_whitespace) {
            map.entry(k.trim().to_string())
                .or_default()
                .push(v.trim().to_string());
        }
    }
    map
}

fn iterm_dict_to_color(val: &Value) -> Color {
    let r = (val["Red Component"].as_f64().unwrap() * 255.0).round() as u8;
    let g = (val["Green Component"].as_f64().unwrap() * 255.0).round() as u8;
    let b = (val["Blue Component"].as_f64().unwrap() * 255.0).round() as u8;
    Color::from_rgb(r, g, b)
}

#[test]
fn all_terminals_preserve_identical_color_typography_and_atmosphere_semantics() {
    let pack = distinct_dark_pack();
    let theme = ResolvedTheme::from_pack(&pack, RenderingProfile::Balanced);
    let output = compile_all(&theme, false);
    assert!(!output.diagnostics.has_fatal(), "{:?}", output.diagnostics);

    let p = &theme.palette;
    let u = &theme.ui;
    let ansi = p.ansi.as_indexed();

    // --- 1. Ghostty ---
    let ghostty = parse_kv_eq(output.artifacts.get("ghostty.conf").unwrap());
    assert_eq!(ghostty["background"][0], p.surfaces.base.to_hex());
    assert_eq!(ghostty["foreground"][0], p.text.primary.to_hex());
    assert_eq!(ghostty["cursor-color"][0], p.interaction.cursor.to_hex());
    assert_eq!(
        ghostty["cursor-text"][0],
        p.interaction.cursor_text.to_hex()
    );
    assert_eq!(
        ghostty["selection-background"][0],
        p.interaction.selection_bg.to_hex()
    );
    assert_eq!(
        ghostty["selection-foreground"][0],
        p.interaction.selection_fg.to_hex()
    );
    for (i, c) in ansi.iter().enumerate() {
        assert!(
            ghostty["palette"].contains(&format!("{i}={c}")),
            "ghostty missing ANSI {i}={c}"
        );
    }
    assert_eq!(ghostty["background-opacity"][0], "0.9200");
    assert_eq!(ghostty["unfocused-split-opacity"][0], "0.8400");
    assert_eq!(ghostty["background-blur"][0], "24");
    assert_eq!(ghostty["window-padding-x"][0], "14");
    assert_eq!(ghostty["window-padding-y"][0], "10");
    assert_eq!(ghostty["font-size"][0], "12.00");
    assert_eq!(ghostty["adjust-cell-height"][0], "32%");
    assert_eq!(ghostty["cursor-style"][0], "underline");
    assert_eq!(ghostty["cursor-style-blink"][0], "true");
    assert_eq!(ghostty["background-image-opacity"][0], "0.6500");
    assert_eq!(ghostty["background-image-position"][0], "top-right");
    assert_eq!(ghostty["background-image-fit"][0], "contain");

    // --- 2. Windows Terminal ---
    let wt = WtVisualPayload::from_json(output.artifacts.get("wt-visual.json").unwrap()).unwrap();
    assert_eq!(wt.scheme["background"], p.surfaces.base.to_hex());
    assert_eq!(wt.scheme["foreground"], p.text.primary.to_hex());
    assert_eq!(wt.scheme["cursorColor"], p.interaction.cursor.to_hex());
    assert_eq!(
        wt.scheme["selectionBackground"],
        p.interaction.selection_bg.to_hex()
    );
    assert_eq!(wt.scheme["purple"], p.ansi.magenta.to_hex());
    assert_eq!(wt.scheme["brightPurple"], p.ansi.bright_magenta.to_hex());
    let wt_ui = wt.ui_theme.as_ref().unwrap();
    assert_eq!(wt_ui["tabRow"]["background"], u.tab_bar_bg.to_hex());
    assert_eq!(wt_ui["tab"]["background"], u.tab_active_bg.to_hex());
    assert_eq!(
        wt_ui["tab"]["unfocusedBackground"],
        u.tab_inactive_bg.to_hex()
    );
    assert_eq!(wt_ui["window"]["applicationTheme"], "dark");
    assert_eq!(wt_ui["window"]["frame"], u.window_frame.to_hex());
    assert_eq!(wt.defaults["opacity"], 92);
    assert_eq!(wt.defaults["unfocusedAppearance"]["opacity"], 84);
    assert_eq!(wt.defaults["useAcrylic"], true);
    assert_eq!(wt.top_level_use_mica, Some(true));
    assert_eq!(wt.defaults["padding"], "14, 10, 14, 10");
    assert_eq!(wt.defaults["font"]["size"], 12.0);
    assert_eq!(wt.defaults["font"]["cellHeight"], "1.32");
    assert_eq!(wt.defaults["font"]["weight"], "medium");
    assert_eq!(wt.defaults["cursorShape"], "underscore");

    // --- 3. Kitty ---
    let kitty = parse_kv_space(output.artifacts.get("kitty.conf").unwrap());
    assert_eq!(kitty["background"][0], p.surfaces.base.to_hex());
    assert_eq!(kitty["foreground"][0], p.text.primary.to_hex());
    assert_eq!(kitty["cursor"][0], p.interaction.cursor.to_hex());
    assert_eq!(
        kitty["cursor_text_color"][0],
        p.interaction.cursor_text.to_hex()
    );
    assert_eq!(
        kitty["selection_background"][0],
        p.interaction.selection_bg.to_hex()
    );
    assert_eq!(
        kitty["selection_foreground"][0],
        p.interaction.selection_fg.to_hex()
    );
    // Must map `ui.tab_bar_bg`, NOT `surfaces.crust`!
    assert_eq!(kitty["tab_bar_background"][0], u.tab_bar_bg.to_hex());
    assert_ne!(kitty["tab_bar_background"][0], p.surfaces.crust.to_hex());
    assert_eq!(kitty["active_tab_background"][0], u.tab_active_bg.to_hex());
    assert_eq!(kitty["active_tab_foreground"][0], u.tab_active_fg.to_hex());
    assert_eq!(
        kitty["inactive_tab_background"][0],
        u.tab_inactive_bg.to_hex()
    );
    assert_eq!(
        kitty["inactive_tab_foreground"][0],
        u.tab_inactive_fg.to_hex()
    );
    assert_eq!(kitty["active_border_color"][0], u.border_focused.to_hex());
    assert_eq!(kitty["inactive_border_color"][0], u.border.to_hex());
    for (i, c) in ansi.iter().enumerate() {
        assert_eq!(kitty[&format!("color{i}")][0], c.to_hex());
    }
    assert_eq!(kitty["background_opacity"][0], "0.9200");
    assert_eq!(kitty["background_blur"][0], "24");
    assert_eq!(kitty["window_padding_width"][0], "10 14");
    assert_eq!(kitty["font_size"][0], "12.00");
    assert_eq!(kitty["modify_font"][0], "cell_height 132%");
    assert_eq!(kitty["cursor_shape"][0], "underline");
    assert_eq!(kitty["cursor_blink_interval"][0], "-1");
    // Kitty `background_tint` is `1.0 - wallpaper_opacity` (1.0 - 0.65 = 0.35).
    assert_eq!(kitty["background_tint"][0], "0.3500");
    assert_eq!(kitty["background_image_layout"][0], "scaled");

    // --- 4. WezTerm ---
    let wezterm = output.artifacts.get("wezterm.lua").unwrap();
    for needle in [
        format!("foreground = \"{}\"", p.text.primary),
        format!("background = \"{}\"", p.surfaces.base),
        format!("cursor_bg = \"{}\"", p.interaction.cursor),
        format!("cursor_fg = \"{}\"", p.interaction.cursor_text),
        format!("selection_bg = \"{}\"", p.interaction.selection_bg),
        format!("selection_fg = \"{}\"", p.interaction.selection_fg),
        format!("split = \"{}\"", u.border),
        // Must map `ui.tab_bar_bg`, NOT `surfaces.crust`!
        format!("tab_bar = {{\n      background = \"{}\"", u.tab_bar_bg),
        format!(
            "active_tab = {{ bg_color = \"{}\", fg_color = \"{}\" }}",
            u.tab_active_bg, u.tab_active_fg
        ),
        format!(
            "inactive_tab = {{ bg_color = \"{}\", fg_color = \"{}\" }}",
            u.tab_inactive_bg, u.tab_inactive_fg
        ),
        "config.font_size = 12.00".to_string(),
        "config.line_height = 1.32".to_string(),
        "config.window_background_opacity = 0.9200".to_string(),
        "config.macos_window_background_blur = 24".to_string(),
        "config.window_padding = { left = 14, right = 14, top = 10, bottom = 10 }".to_string(),
        "config.default_cursor_style = \"BlinkingUnderline\"".to_string(),
        // Layered wallpaper compositing over `surfaces.base` with fit & alignment
        format!("source = {{ Color = \"{}\" }}", p.surfaces.base),
        "width = \"Contain\"".to_string(),
        "height = \"Contain\"".to_string(),
        "horizontal_align = \"Right\"".to_string(),
        "vertical_align = \"Top\"".to_string(),
        // Contain: base stays at window_opacity (0.9200), file layer uses W * B = 0.92 * 0.65 = 0.5980.
        "opacity = 0.5980".to_string(),
    ] {
        assert!(
            wezterm.contains(&needle),
            "wezterm missing {needle:?}\n{wezterm}"
        );
    }
    for c in ansi {
        assert!(wezterm.contains(&c.to_hex()), "wezterm missing ANSI {c}");
    }

    // --- 5. iTerm2 ---
    let iterm_doc: Value =
        serde_json::from_str(output.artifacts.get("iterm2-dynamic-profile.json").unwrap()).unwrap();
    let iterm = &iterm_doc["Profiles"][0];
    assert_eq!(
        iterm_dict_to_color(&iterm["Background Color"]),
        p.surfaces.base
    );
    assert_eq!(
        iterm_dict_to_color(&iterm["Foreground Color"]),
        p.text.primary
    );
    assert_eq!(
        iterm_dict_to_color(&iterm["Cursor Color"]),
        p.interaction.cursor
    );
    assert_eq!(
        iterm_dict_to_color(&iterm["Cursor Text Color"]),
        p.interaction.cursor_text
    );
    assert_eq!(
        iterm_dict_to_color(&iterm["Selection Color"]),
        p.interaction.selection_bg
    );
    assert_eq!(
        iterm_dict_to_color(&iterm["Selected Text Color"]),
        p.interaction.selection_fg
    );
    for (i, c) in ansi.iter().enumerate() {
        assert_eq!(iterm_dict_to_color(&iterm[format!("Ansi {i} Color")]), *c);
    }
    // Transparency = 1.0 - 0.92 = 0.08
    assert!((iterm["Transparency"].as_f64().unwrap() - 0.08).abs() < 1e-4);
    assert_eq!(iterm["Blur"], true);
    assert_eq!(iterm["Blur Radius"], 24.0);
    assert_eq!(iterm["Vertical Spacing"], 1.32);
    assert_eq!(iterm["Cursor Type"], 0); // Underline
    assert_eq!(iterm["Blinking Cursor"], true);
    // Blend = 1.0 - 0.65 = 0.35; Mode 3 = Aspect Fit (Contain)
    assert!((iterm["Blend"].as_f64().unwrap() - 0.35).abs() < 1e-4);
    assert_eq!(iterm["Background Image Mode"], 3);

    // --- 6. Alacritty ---
    let alacritty: toml::Value =
        toml::from_str(output.artifacts.get("alacritty.toml").unwrap()).unwrap();
    assert_eq!(
        alacritty["colors"]["primary"]["background"].as_str(),
        Some(p.surfaces.base.to_hex().as_str())
    );
    assert_eq!(
        alacritty["colors"]["primary"]["foreground"].as_str(),
        Some(p.text.primary.to_hex().as_str())
    );
    assert_eq!(
        alacritty["colors"]["cursor"]["cursor"].as_str(),
        Some(p.interaction.cursor.to_hex().as_str())
    );
    assert_eq!(
        alacritty["colors"]["cursor"]["text"].as_str(),
        Some(p.interaction.cursor_text.to_hex().as_str())
    );
    assert_eq!(
        alacritty["colors"]["selection"]["background"].as_str(),
        Some(p.interaction.selection_bg.to_hex().as_str())
    );
    assert_eq!(
        alacritty["colors"]["selection"]["text"].as_str(),
        Some(p.interaction.selection_fg.to_hex().as_str())
    );
    assert_eq!(
        alacritty["colors"]["normal"]["magenta"].as_str(),
        Some(p.ansi.magenta.to_hex().as_str())
    );
    assert_eq!(
        alacritty["colors"]["bright"]["magenta"].as_str(),
        Some(p.ansi.bright_magenta.to_hex().as_str())
    );
    assert_eq!(alacritty["window"]["opacity"].as_float(), Some(0.92));
    assert_eq!(alacritty["window"]["blur"].as_bool(), Some(true));
    assert_eq!(alacritty["window"]["padding"]["x"].as_integer(), Some(14));
    assert_eq!(alacritty["window"]["padding"]["y"].as_integer(), Some(10));
    assert_eq!(
        alacritty["cursor"]["style"]["shape"].as_str(),
        Some("Underline")
    );
    assert_eq!(
        alacritty["cursor"]["style"]["blinking"].as_str(),
        Some("On")
    );

    // --- 7. Apple Terminal ---
    let apple: kiseki_compiler::apple_terminal::VisualSettings =
        serde_json::from_str(output.artifacts.get("apple-terminal.json").unwrap()).unwrap();
    assert_eq!(apple.background, p.surfaces.base);
    assert_eq!(apple.text, p.text.primary);
    assert_eq!(apple.bold_text, p.accents.primary);
    assert_eq!(apple.cursor, p.interaction.cursor);
    assert_eq!(apple.ansi, ansi);
    assert_eq!(apple.font_size, Some(12.0));
}

#[test]
fn macos_font_scaling_is_identical_across_all_macos_terminals() {
    let pack = distinct_dark_pack();
    let theme = ResolvedTheme::from_pack(&pack, RenderingProfile::Balanced);
    // 12.0pt * 1.25 = 15.0pt
    let output = compile_all(&theme, true);

    assert!(output
        .artifacts
        .get("ghostty.conf")
        .unwrap()
        .contains("font-size = 15.00"));
    assert!(output
        .artifacts
        .get("kitty.conf")
        .unwrap()
        .contains("font_size 15.00"));
    assert!(output
        .artifacts
        .get("wezterm.lua")
        .unwrap()
        .contains("config.font_size = 15.00"));
    assert!(output
        .artifacts
        .get("alacritty.toml")
        .unwrap()
        .contains("size = 15.00"));
    let apple: kiseki_compiler::apple_terminal::VisualSettings =
        serde_json::from_str(output.artifacts.get("apple-terminal.json").unwrap()).unwrap();
    assert_eq!(apple.font_size, Some(15.0));
    let iterm: Value =
        serde_json::from_str(output.artifacts.get("iterm2-dynamic-profile.json").unwrap()).unwrap();
    assert_eq!(
        iterm["Profiles"][0]["Normal Font"],
        "JetBrainsMono Nerd Font 15"
    );
    // Windows Terminal stays on the 96 DPI baseline.
    let wt = WtVisualPayload::from_json(output.artifacts.get("wt-visual.json").unwrap()).unwrap();
    assert_eq!(wt.defaults["font"]["size"], 12.0);
}

#[test]
fn prompts_shells_and_tier2_tools_share_exact_syntax_diff_and_ui_semantics() {
    let pack = distinct_dark_pack();
    let theme = ResolvedTheme::from_pack(&pack, RenderingProfile::Balanced);
    let output = compile_all(&theme, false);

    let p = &theme.palette;
    let s = &theme.syntax;
    let d = &theme.diff;
    let u = &theme.ui;
    let seg = theme
        .overrides
        .as_ref()
        .unwrap()
        .prompt
        .as_ref()
        .unwrap()
        .segment_colors
        .as_ref()
        .unwrap();

    // --- Prompts: OMP + Starship share preset motif, labels & segment colors ---
    let omp_raw = output.artifacts.get("prompt.omp.json").unwrap();
    let starship_raw = output.artifacts.get("starship-palette.toml").unwrap();
    let starship: toml::Value = toml::from_str(starship_raw).unwrap();
    assert!(omp_raw.contains("「") && starship_raw.contains("「"));
    assert!(omp_raw.contains("P1") && starship_raw.contains("P1"));
    assert!(omp_raw.contains("OK") && starship_raw.contains("OK"));
    assert!(omp_raw.contains("NG") && starship_raw.contains("NG"));
    assert!(omp_raw.contains("❯") && starship_raw.contains("❯"));
    let sp = &starship["palettes"]["kiseki"];
    assert_eq!(
        sp["badge_bg"].as_str(),
        Some(seg.badge_bg.unwrap().to_hex().as_str())
    );
    assert_eq!(
        sp["badge_fg"].as_str(),
        Some(seg.badge_fg.unwrap().to_hex().as_str())
    );
    assert_eq!(
        sp["path_bg"].as_str(),
        Some(seg.path_bg.unwrap().to_hex().as_str())
    );
    assert_eq!(
        sp["path_fg"].as_str(),
        Some(seg.path_fg.unwrap().to_hex().as_str())
    );
    assert_eq!(
        sp["git_bg"].as_str(),
        Some(seg.git_bg.unwrap().to_hex().as_str())
    );
    assert_eq!(
        sp["git_fg"].as_str(),
        Some(seg.git_fg.unwrap().to_hex().as_str())
    );
    assert_eq!(
        sp["border"].as_str(),
        Some(p.surfaces.surface2.to_hex().as_str())
    );

    // --- Shells: Zsh, Fish, PowerShell all map the same `syntax.*` slots ---
    let zsh = output.artifacts.get("env.zsh").unwrap();
    let fish = output.artifacts.get("env.fish").unwrap();
    let ps1 = output.artifacts.get("env.ps1").unwrap();
    for (slot_zsh, slot_fish, slot_ps1, color) in [
        ("reserved-word", "fish_color_keyword", "Keyword", s.keyword),
        ("command", "fish_color_command", "Command", s.function),
        (
            "single-quoted-argument",
            "fish_color_quote",
            "String",
            s.string,
        ),
        ("comment", "fish_color_comment", "Comment", s.comment),
        ("redirection", "fish_color_operator", "Operator", s.operator),
        ("unknown-token", "fish_color_error", "Error", s.invalid),
    ] {
        assert!(
            zsh.contains(&format!("ZSH_HIGHLIGHT_STYLES[{slot_zsh}]='fg={color}")),
            "zsh {slot_zsh}"
        );
        let bare = color.to_hex();
        let bare = bare.trim_start_matches('#');
        assert!(
            fish.contains(&format!("set -g {slot_fish} {bare}")),
            "fish {slot_fish}"
        );
        assert!(
            ps1.contains(&format!("{slot_ps1} = '{color}'")),
            "ps1 {slot_ps1}"
        );
    }

    // --- Editors + bat + OpenCode share exact `syntax.*` slots ---
    let nvim = output.artifacts.get("nvim/kiseki.lua").unwrap();
    let vim = output.artifacts.get("vim/kiseki.vim").unwrap();
    let helix: toml::Value =
        toml::from_str(output.artifacts.get("helix/kiseki.toml").unwrap()).unwrap();
    let bat = output.artifacts.get("bat/Kiseki.tmTheme").unwrap();
    let opencode: Value =
        serde_json::from_str(output.artifacts.get("opencode.json").unwrap()).unwrap();

    for (nvim_hl, helix_key, oc_key, color) in [
        ("Keyword", "keyword", "syntaxKeyword", s.keyword),
        ("Function", "function", "syntaxFunction", s.function),
        ("String", "string", "syntaxString", s.string),
        ("Comment", "comment", "syntaxComment", s.comment),
        ("Type", "type", "syntaxType", s.type_),
        ("Number", "constant.numeric", "syntaxNumber", s.number),
        ("Operator", "operator", "syntaxOperator", s.operator),
    ] {
        let hex = color.to_hex();
        assert!(
            nvim.contains(&format!("hl('{nvim_hl}', {{ fg = '{hex}'")),
            "nvim {nvim_hl}"
        );
        assert!(
            vim.contains(&format!("hi {nvim_hl} guifg={hex}")),
            "vim {nvim_hl}"
        );
        assert_eq!(
            helix[helix_key].as_str(),
            Some(hex.as_str()),
            "helix {helix_key}"
        );
        assert!(
            bat.contains(&format!("<string>{hex}</string>")),
            "bat {nvim_hl}"
        );
        // OpenCode themes inline resolved hex values; `defs` stays empty.
        assert_eq!(
            opencode["theme"][oc_key].as_str(),
            Some(hex.as_str()),
            "opencode {oc_key}"
        );
    }

    // --- Diff inline backgrounds must NOT alias foregrounds ---
    let delta = output.artifacts.get("delta.gitconfig").unwrap();
    assert!(delta.contains(&format!("plus-style = syntax \"{}\"", d.add_bg)));
    assert!(delta.contains(&format!("plus-emph-style = syntax \"{}\"", d.inline_add_bg)));
    assert!(delta.contains(&format!("minus-style = syntax \"{}\"", d.delete_bg)));
    assert!(delta.contains(&format!(
        "minus-emph-style = syntax \"{}\"",
        d.inline_delete_bg
    )));
    assert!(nvim.contains(&format!("hl('TabLineFill', {{ bg = '{}' }})", u.tab_bar_bg)));
    assert!(nvim.contains(&format!(
        "hl('DiffText', {{ fg = '{}', bg = '{}', bold = true }})",
        d.change_fg, d.inline_add_bg
    )));

    // --- UI chrome across tmux / lazygit / btop / OpenCode ---
    let tmux = output.artifacts.get("tmux.conf").unwrap();
    let lazygit = output.artifacts.get("lazygit.yml").unwrap();
    let btop = output.artifacts.get("btop/kiseki.theme").unwrap();
    assert!(tmux.contains(&format!(
        "pane-active-border-style \"fg={}\"",
        u.border_focused
    )));
    assert!(lazygit.contains(&format!("- '{}'", u.border_focused)));
    assert!(btop.contains(&format!("theme[cpu_box]=\"{}\"", u.border_focused)));
    assert_eq!(
        opencode["theme"]["borderActive"].as_str(),
        Some(u.border_focused.to_hex().as_str())
    );
}

#[test]
fn light_theme_semantics_and_accessibility_hold_across_all_targets() {
    let light_pack = distinct_light_pack();
    let balanced = ResolvedTheme::from_pack(&light_pack, RenderingProfile::Balanced);

    // Light UI derivation stays perceptually light rather than plunging dark.
    assert!(
        balanced.ui.tab_bar_unfocused_bg.to_oklch().l > 0.75,
        "light unfocused tab bar turned too dark: {:?}",
        balanced.ui.tab_bar_unfocused_bg
    );

    let output = compile_all(&balanced, false);
    let wt = WtVisualPayload::from_json(output.artifacts.get("wt-visual.json").unwrap()).unwrap();
    assert_eq!(
        wt.ui_theme.as_ref().unwrap()["window"]["applicationTheme"],
        "light"
    );
    assert!(output
        .artifacts
        .get("nvim/kiseki.lua")
        .unwrap()
        .contains("vim.o.background = 'light'"));
    assert!(output
        .artifacts
        .get("vim/kiseki.vim")
        .unwrap()
        .contains("set background=light"));
    assert!(output
        .artifacts
        .get("delta.gitconfig")
        .unwrap()
        .contains("dark = false"));

    // Shader header marks light appearance and still validates with naga!
    let glsl = output.artifacts.get("shaders/active.glsl").unwrap();
    assert!(glsl.contains("#define KISEKI_IS_LIGHT 1"));
    let glsl_report = kiseki_shader::validate_glsl(&balanced, NERV_GLSL);
    assert!(
        glsl_report.is_ok(),
        "light GLSL failed naga validation: {:?}",
        glsl_report.diagnostics
    );

    // Composing a light palette onto a dark base theme propagates Light appearance.
    let dark_pack = distinct_dark_pack();
    let composed = ResolvedTheme::resolve(
        &dark_pack,
        RenderingProfile::Balanced,
        &Composition {
            palette: Some(ThemeId::new("parity-light").unwrap()),
            ..Default::default()
        },
        &UserOverrides::default(),
        std::slice::from_ref(&light_pack),
    )
    .unwrap();
    assert_eq!(composed.appearance, Appearance::Light);

    // Accessibility profile on a light theme repairs contrast to WCAG AAA by
    // darkening foregrounds and stripping all wallpaper/blur/transparency.
    let accessible = ResolvedTheme::from_pack(&light_pack, RenderingProfile::Accessibility);
    let contrast = accessible.contrast_report();
    assert!(contrast.is_compliant(), "{contrast:?}");
    for check in &contrast.checks {
        assert!(
            check.ratio >= 6.99,
            "light accessibility {} only reached {:.2}:1",
            check.name,
            check.ratio
        );
    }
    let acc_out = compile_all(&accessible, false);
    assert!(!acc_out.artifacts.contains("shaders/active.glsl"));
    assert!(!acc_out.artifacts.contains("shaders/active.hlsl"));
    let acc_ghostty = acc_out.artifacts.get("ghostty.conf").unwrap();
    assert!(
        acc_ghostty.contains("background-image =\n"),
        "{acc_ghostty}"
    );
    assert!(acc_ghostty.contains("custom-shader =\n"), "{acc_ghostty}");
    assert!(
        acc_ghostty.contains("custom-shader-animation = false\n"),
        "{acc_ghostty}"
    );
    assert!(
        acc_ghostty.contains("background-blur = false\n"),
        "{acc_ghostty}"
    );
    assert!(
        acc_ghostty.contains("background-opacity = 1.0000"),
        "{acc_ghostty}"
    );
    assert!(acc_out
        .artifacts
        .get("kitty.conf")
        .unwrap()
        .contains("background_image none"));
    assert!(acc_out
        .artifacts
        .get("kitty.conf")
        .unwrap()
        .contains("background_blur 0"));
    assert!(acc_out
        .artifacts
        .get("wezterm.lua")
        .unwrap()
        .contains("config.background = nil"));
    assert!(acc_out
        .artifacts
        .get("wezterm.lua")
        .unwrap()
        .contains("config.macos_window_background_blur = 0"));
    let acc_wt =
        WtVisualPayload::from_json(acc_out.artifacts.get("wt-visual.json").unwrap()).unwrap();
    assert_eq!(acc_wt.defaults["opacity"], 100);
    assert_eq!(acc_wt.defaults["useAcrylic"], false);
    assert_eq!(acc_wt.top_level_use_mica, Some(false));
    assert!(!acc_wt.defaults.contains_key("backgroundImage"));
    let acc_iterm: Value = serde_json::from_str(
        acc_out
            .artifacts
            .get("iterm2-dynamic-profile.json")
            .unwrap(),
    )
    .unwrap();
    assert_eq!(acc_iterm["Profiles"][0]["Transparency"], 0.0);
    assert_eq!(acc_iterm["Profiles"][0]["Blur"], false);
    assert_eq!(acc_iterm["Profiles"][0]["Background Image Location"], "");
}

#[test]
fn linux_opengl_ghostty_bridge_and_wt_unfocused_wallpaper_opacity_are_emitted() {
    let pack = distinct_dark_pack();
    let balanced = ResolvedTheme::from_pack(&pack, RenderingProfile::Balanced);
    let options = CompileOptions::new("/cfg/kiseki", "/themes/parity")
        .with_font_families(balanced.typography.families.clone())
        .with_glsl_y_origin(kiseki_shader::GlslYOrigin::BottomLeft);
    let out = compile(
        &CompileInput::new(&balanced, options)
            .with_glsl(Some(NERV_GLSL))
            .with_hlsl(Some(NERV_HLSL)),
    )
    .expect("compile succeeds");
    let glsl = out.artifacts.get("shaders/active.glsl").unwrap();
    assert!(glsl.contains("#define KISEKI_Y_IS_DOWN 0\n"), "{glsl}");
    assert!(glsl.contains("vec4 kiseki_sample_ch0(vec2 uv)"), "{glsl}");
    assert!(
        glsl.contains(
            "kiseki_theme_mainImage(fragColor, vec2(fragCoord.x, kiseki_res.y - fragCoord.y))"
        ),
        "{glsl}"
    );

    // Static WT profile forwards wallpaper.unfocusedOpacity into unfocusedAppearance.
    let static_theme = ResolvedTheme::from_pack(&pack, RenderingProfile::Static);
    let static_out = compile_all(&static_theme, false);
    let wt =
        WtVisualPayload::from_json(static_out.artifacts.get("wt-visual.json").unwrap()).unwrap();
    assert_eq!(wt.defaults["unfocusedAppearance"]["opacity"], 84);
    assert_eq!(
        wt.defaults["unfocusedAppearance"]["backgroundImageOpacity"],
        0.35
    );
}
