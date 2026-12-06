//! iTerm2 Dynamic Profile generation with Parent Profile inheritance (RFC-0003 §5.2).
//!
//! Only pure visual properties are emitted (`Background Color`, `Foreground Color`,
//! `Ansi 0..15 Color`, `Normal Font`, `Transparency`, `Blur`, `Background Image Location`).
//! Non-visual behaviour keys (`Silence Bell`, `Unlimited Scrollback`, `Option Key Sends`,
//! `Command`, `Working Directory`) are strictly forbidden so the user inherits
//! 100% of their original profile behaviour via `Dynamic Profile Parent Name`.

use std::borrow::Cow;
use std::path::Path;

use kiseki_schema::{CursorShape, ResolvedTheme, WallpaperFit};
use kiseki_types::{Color, Diagnostic, KisekiError, Result};
use serde::Serialize;
use serde_json::Value;

/// Stable profile name written to `DynamicProfiles/kiseki-terminal.json`.
pub const DYNAMIC_PROFILE_NAME: &str = "Kiseki Active";
/// Stable GUID used so iTerm2 updates the profile in place on every switch.
pub const DYNAMIC_PROFILE_GUID: &str = "kiseki-v2-active";
/// Optional dedicated Coding Agent profile name (`DynamicProfiles/kiseki-agent.json`, RFC-0007 §5.3).
pub const AGENT_DYNAMIC_PROFILE_NAME: &str = "Kiseki Agent";
/// Stable GUID for the dedicated Coding Agent Dynamic Profile.
pub const AGENT_DYNAMIC_PROFILE_GUID: &str = "kiseki-v2-agent";

/// Identifies the single profile in a Kiseki dynamic profile file, including
/// files generated before the dedicated Agent profile existed.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum DynamicProfile {
    Active,
    Agent,
}

impl DynamicProfile {
    /// Check the entire document before replacing or deleting a host file. An
    /// additional profile, a custom setting, or extra top-level data is user data.
    pub fn owns(self, bytes: &[u8]) -> bool {
        let Ok(Value::Object(doc)) = serde_json::from_slice(bytes) else {
            return false;
        };
        let profiles = doc.get("Profiles").and_then(Value::as_array);
        let Some([Value::Object(profile)]) = profiles.map(Vec::as_slice) else {
            return false;
        };
        let (name, guid) = match self {
            Self::Active => (DYNAMIC_PROFILE_NAME, DYNAMIC_PROFILE_GUID),
            Self::Agent => (AGENT_DYNAMIC_PROFILE_NAME, AGENT_DYNAMIC_PROFILE_GUID),
        };
        let tags = profile.get("Tags").and_then(Value::as_array);
        doc.len() == 1
            && profile.get("Name").and_then(Value::as_str) == Some(name)
            && profile.get("Guid").and_then(Value::as_str) == Some(guid)
            && matches!(tags.map(Vec::as_slice), Some([owner, theme])
                if owner == "Kiseki" && theme.as_str().is_some_and(|id| !id.is_empty()))
            && COLOR_KEYS.iter().all(|key| profile.contains_key(*key))
            && (0..16).all(|index| profile.contains_key(&format!("Ansi {index} Color")))
            && profile
                .iter()
                .all(|(key, value)| generated_setting(key, value))
    }
}

const COLOR_KEYS: &[&str] = &[
    "Background Color",
    "Foreground Color",
    "Bold Color",
    "Cursor Color",
    "Cursor Text Color",
    "Selection Color",
    "Selected Text Color",
    "Link Color",
];

fn generated_setting(key: &str, value: &Value) -> bool {
    match key {
        // These three were checked against the expected slot above.
        "Guid" | "Name" | "Tags" => true,
        "Dynamic Profile Parent Name" | "Normal Font" | "Background Image Location" => {
            value.is_string()
        }
        "ASCII Ligatures" | "Blur" | "Blinking Cursor" => value.is_boolean(),
        "Vertical Spacing"
        | "Transparency"
        | "Blur Radius"
        | "Cursor Type"
        | "Blend"
        | "Background Image Mode" => value.is_number(),
        _ => {
            let ansi = key
                .strip_prefix("Ansi ")
                .and_then(|key| key.strip_suffix(" Color"));
            let is_ansi = ansi
                .is_some_and(|s| matches!(s.parse::<u8>(), Ok(i) if i < 16 && i.to_string() == s));
            if !is_ansi && !COLOR_KEYS.contains(&key) {
                return false;
            }
            let Some(color) = value.as_object() else {
                return false;
            };
            color.len() == 5
                && color.get("Color Space").and_then(Value::as_str) == Some("sRGB")
                && [
                    "Red Component",
                    "Green Component",
                    "Blue Component",
                    "Alpha Component",
                ]
                .iter()
                .all(|key| {
                    color
                        .get(*key)
                        .and_then(Value::as_f64)
                        .is_some_and(|n| (0.0..=1.0).contains(&n))
                })
        }
    }
}

/// Renders `generated/iterm2-dynamic-profile.json`.
pub fn render(
    theme: &ResolvedTheme,
    font_families: &[String],
    wallpaper: Option<&Path>,
    macos_font_scale: impl Into<crate::MacOsFontScale>,
    parent_name: Option<&str>,
) -> Result<String> {
    render_named(
        theme,
        font_families,
        wallpaper,
        macos_font_scale,
        parent_name,
        DYNAMIC_PROFILE_NAME,
        DYNAMIC_PROFILE_GUID,
    )
}

/// Renders `generated/agents/iterm2-profile.json` for side-by-side Coding Agent sessions (RFC-0007 §5.3).
pub fn render_agent_profile(
    theme: &ResolvedTheme,
    font_families: &[String],
    wallpaper: Option<&Path>,
    macos_font_scale: impl Into<crate::MacOsFontScale>,
    parent_name: Option<&str>,
) -> Result<String> {
    render_named(
        theme,
        font_families,
        wallpaper,
        macos_font_scale,
        parent_name,
        AGENT_DYNAMIC_PROFILE_NAME,
        AGENT_DYNAMIC_PROFILE_GUID,
    )
}

#[derive(Serialize)]
struct ItermColor {
    #[serde(rename = "Alpha Component")]
    alpha: f64,
    #[serde(rename = "Blue Component")]
    blue: f64,
    #[serde(rename = "Color Space")]
    color_space: &'static str,
    #[serde(rename = "Green Component")]
    green: f64,
    #[serde(rename = "Red Component")]
    red: f64,
}

#[derive(Serialize)]
struct ItermProfile<'a> {
    #[serde(rename = "ASCII Ligatures", skip_serializing_if = "Option::is_none")]
    ascii_ligatures: Option<bool>,
    #[serde(rename = "Ansi 0 Color")]
    ansi_0: ItermColor,
    #[serde(rename = "Ansi 1 Color")]
    ansi_1: ItermColor,
    #[serde(rename = "Ansi 10 Color")]
    ansi_10: ItermColor,
    #[serde(rename = "Ansi 11 Color")]
    ansi_11: ItermColor,
    #[serde(rename = "Ansi 12 Color")]
    ansi_12: ItermColor,
    #[serde(rename = "Ansi 13 Color")]
    ansi_13: ItermColor,
    #[serde(rename = "Ansi 14 Color")]
    ansi_14: ItermColor,
    #[serde(rename = "Ansi 15 Color")]
    ansi_15: ItermColor,
    #[serde(rename = "Ansi 2 Color")]
    ansi_2: ItermColor,
    #[serde(rename = "Ansi 3 Color")]
    ansi_3: ItermColor,
    #[serde(rename = "Ansi 4 Color")]
    ansi_4: ItermColor,
    #[serde(rename = "Ansi 5 Color")]
    ansi_5: ItermColor,
    #[serde(rename = "Ansi 6 Color")]
    ansi_6: ItermColor,
    #[serde(rename = "Ansi 7 Color")]
    ansi_7: ItermColor,
    #[serde(rename = "Ansi 8 Color")]
    ansi_8: ItermColor,
    #[serde(rename = "Ansi 9 Color")]
    ansi_9: ItermColor,
    #[serde(rename = "Background Color")]
    background_color: ItermColor,
    #[serde(rename = "Background Image Location")]
    background_image_location: Cow<'a, str>,
    #[serde(
        rename = "Background Image Mode",
        skip_serializing_if = "Option::is_none"
    )]
    background_image_mode: Option<u8>,
    #[serde(rename = "Blend", skip_serializing_if = "Option::is_none")]
    blend: Option<f64>,
    #[serde(rename = "Blinking Cursor", skip_serializing_if = "Option::is_none")]
    blinking_cursor: Option<bool>,
    #[serde(rename = "Blur")]
    blur: bool,
    #[serde(rename = "Blur Radius", skip_serializing_if = "Option::is_none")]
    blur_radius: Option<f64>,
    #[serde(rename = "Bold Color")]
    bold_color: ItermColor,
    #[serde(rename = "Cursor Color")]
    cursor_color: ItermColor,
    #[serde(rename = "Cursor Text Color")]
    cursor_text_color: ItermColor,
    #[serde(rename = "Cursor Type")]
    cursor_type: u8,
    #[serde(
        rename = "Dynamic Profile Parent Name",
        skip_serializing_if = "Option::is_none"
    )]
    parent_name: Option<&'a str>,
    #[serde(rename = "Foreground Color")]
    foreground_color: ItermColor,
    #[serde(rename = "Guid")]
    guid: &'a str,
    #[serde(rename = "Link Color")]
    link_color: ItermColor,
    #[serde(rename = "Name")]
    name: &'a str,
    #[serde(rename = "Normal Font", skip_serializing_if = "Option::is_none")]
    normal_font: Option<String>,
    #[serde(rename = "Selected Text Color")]
    selected_text_color: ItermColor,
    #[serde(rename = "Selection Color")]
    selection_color: ItermColor,
    #[serde(rename = "Tags")]
    tags: [&'a str; 2],
    #[serde(rename = "Transparency")]
    transparency: f64,
    #[serde(rename = "Vertical Spacing", skip_serializing_if = "Option::is_none")]
    vertical_spacing: Option<f64>,
}

#[derive(Serialize)]
struct ItermDocument<'a> {
    #[serde(rename = "Profiles")]
    profiles: [ItermProfile<'a>; 1],
}

fn render_named(
    theme: &ResolvedTheme,
    font_families: &[String],
    wallpaper: Option<&Path>,
    macos_font_scale: impl Into<crate::MacOsFontScale>,
    parent_name: Option<&str>,
    profile_name: &str,
    profile_guid: &str,
) -> Result<String> {
    let palette = &theme.palette;
    let ansi = palette.ansi.as_indexed();

    let parent_name = parent_name
        .map(str::trim)
        .filter(|name| !name.is_empty() && *name != profile_name);

    // Typography
    let normal_font = font_families.first().map(|primary| {
        let size = theme.typography.size_pt.unwrap_or(11.0);
        let effective = macos_font_scale.into().points(size);
        if (effective.fract()).abs() < 0.01 {
            format!("{primary} {effective:.0}")
        } else {
            format!("{primary} {effective:.1}")
        }
    });
    let vertical_spacing = theme.typography.line_height.map(round4);
    let ascii_ligatures = theme.typography.ligatures;

    // Transparency & Blur
    let transparency = round4((1.0 - theme.window_opacity.clamp(0.0, 1.0)).clamp(0.0, 1.0));
    let blur = theme
        .atmosphere
        .window
        .as_ref()
        .is_some_and(|window| window.blur);
    let blur_radius = if blur {
        let radius = theme
            .atmosphere
            .window
            .as_ref()
            .and_then(|window| window.blur_radius)
            .unwrap_or(16);
        Some(f64::from(radius))
    } else {
        None
    };

    // Cursor shape (0 = Underline, 1 = Vertical Bar, 2 = Box)
    let cursor = theme
        .overrides
        .as_ref()
        .and_then(|overrides| overrides.terminal.as_ref())
        .and_then(|terminal| terminal.cursor_shape)
        .unwrap_or(CursorShape::Block);
    let cursor_type = match cursor {
        CursorShape::Underline => 0,
        CursorShape::Bar => 1,
        CursorShape::Block | CursorShape::BlockHollow => 2,
    };
    let blinking_cursor = theme
        .overrides
        .as_ref()
        .and_then(|overrides| overrides.terminal.as_ref())
        .and_then(|terminal| terminal.cursor_blink);

    // Wallpaper
    let (background_image_location, blend, background_image_mode) = if let Some(wallpaper) =
        wallpaper.filter(|_| theme.wallpaper_opacity.is_none_or(|o| o > 0.0))
    {
        let opacity = theme.wallpaper_opacity.unwrap_or(0.5).clamp(0.0, 1.0);
        // 0 = Stretch (fill), 2 = Aspect Fill (cover), 3 = Aspect Fit (contain)
        let image_mode = match theme
            .atmosphere
            .wallpaper
            .as_ref()
            .and_then(|w| w.fit)
            .unwrap_or(WallpaperFit::Cover)
        {
            WallpaperFit::Fill => 0,
            WallpaperFit::Cover => 2,
            WallpaperFit::Contain => 3,
        };
        (
            wallpaper.to_string_lossy(),
            Some(round4((1.0 - opacity).clamp(0.0, 1.0))),
            Some(image_mode),
        )
    } else {
        (Cow::Borrowed(""), None, None)
    };

    let document = ItermDocument {
        profiles: [ItermProfile {
            ascii_ligatures,
            ansi_0: iterm_color(ansi[0]),
            ansi_1: iterm_color(ansi[1]),
            ansi_10: iterm_color(ansi[10]),
            ansi_11: iterm_color(ansi[11]),
            ansi_12: iterm_color(ansi[12]),
            ansi_13: iterm_color(ansi[13]),
            ansi_14: iterm_color(ansi[14]),
            ansi_15: iterm_color(ansi[15]),
            ansi_2: iterm_color(ansi[2]),
            ansi_3: iterm_color(ansi[3]),
            ansi_4: iterm_color(ansi[4]),
            ansi_5: iterm_color(ansi[5]),
            ansi_6: iterm_color(ansi[6]),
            ansi_7: iterm_color(ansi[7]),
            ansi_8: iterm_color(ansi[8]),
            ansi_9: iterm_color(ansi[9]),
            background_color: iterm_color(palette.surfaces.base),
            background_image_location,
            background_image_mode,
            blend,
            blinking_cursor,
            blur,
            blur_radius,
            bold_color: iterm_color(palette.text.primary),
            cursor_color: iterm_color(palette.interaction.cursor),
            cursor_text_color: iterm_color(palette.interaction.cursor_text),
            cursor_type,
            parent_name,
            foreground_color: iterm_color(palette.text.primary),
            guid: profile_guid,
            link_color: iterm_color(palette.semantic.info),
            name: profile_name,
            normal_font,
            selected_text_color: iterm_color(palette.interaction.selection_fg),
            selection_color: iterm_color(palette.interaction.selection_bg),
            tags: ["Kiseki", theme.id.as_str()],
            transparency,
            vertical_spacing,
        }],
    };
    serde_json::to_string_pretty(&document).map_err(|error| KisekiError::Json(error.to_string()))
}

fn iterm_color(color: Color) -> ItermColor {
    ItermColor {
        alpha: 1.0,
        blue: round6(f64::from(color.b()) / 255.0),
        color_space: "sRGB",
        green: round6(f64::from(color.g()) / 255.0),
        red: round6(f64::from(color.r()) / 255.0),
    }
}

fn round4(value: f64) -> f64 {
    (value * 10_000.0).round() / 10_000.0
}

fn round6(value: f64) -> f64 {
    (value * 1_000_000.0).round() / 1_000_000.0
}

/// Injects `"Dynamic Profile Parent Name"` into an already-compiled dynamic profile JSON.
pub fn with_parent_name(raw_json: &str, parent_name: &str) -> Result<String> {
    let parent = parent_name.trim();
    if parent.is_empty() || parent == DYNAMIC_PROFILE_NAME {
        return Ok(raw_json.to_string());
    }
    let mut doc: Value =
        serde_json::from_str(raw_json).map_err(|error| KisekiError::Json(error.to_string()))?;
    if let Some(profile) = doc
        .get_mut("Profiles")
        .and_then(Value::as_array_mut)
        .and_then(|arr| arr.first_mut())
        .and_then(Value::as_object_mut)
    {
        profile.insert(
            "Dynamic Profile Parent Name".to_string(),
            Value::String(parent.to_string()),
        );
    }
    serde_json::to_string_pretty(&doc).map_err(|error| KisekiError::Json(error.to_string()))
}

/// Static validation: JSON parses and contains zero non-visual keys.
pub fn lint(content: &str) -> Vec<Diagnostic> {
    let mut diagnostics = Vec::new();
    let parsed: Value = match serde_json::from_str(content) {
        Ok(value) => value,
        Err(error) => {
            diagnostics.push(Diagnostic::error(
                "adapter.iterm2.invalid-json",
                format!("generated iTerm2 dynamic profile is not valid JSON: {error}"),
            ));
            return diagnostics;
        }
    };
    const FORBIDDEN: &[&str] = &[
        "Silence Bell",
        "Unlimited Scrollback",
        "Option Key Sends",
        "Right Option Key Sends",
        "Command",
        "Custom Command",
        "Working Directory",
        "Triggers",
    ];
    if let Some(profiles) = parsed.get("Profiles").and_then(Value::as_array) {
        for profile in profiles {
            if let Some(obj) = profile.as_object() {
                for key in FORBIDDEN {
                    if obj.contains_key(*key) {
                        diagnostics.push(Diagnostic::error(
                            "adapter.iterm2.non-visual-key",
                            format!("iTerm2 dynamic profile must not set `{key}`"),
                        ));
                    }
                }
            }
        }
    }
    diagnostics
}

#[cfg(test)]
mod tests {
    use super::*;
    use kiseki_schema::ThemePack;
    use kiseki_types::RenderingProfile;
    use serde_json::json;
    use std::path::PathBuf;

    fn theme(profile: RenderingProfile) -> ResolvedTheme {
        let pack = ThemePack {
            manifest: serde_json::from_str(include_str!("../../../themes/nerv-eva/manifest.json"))
                .unwrap(),
            tokens: serde_json::from_str(include_str!("../../../themes/nerv-eva/tokens.json"))
                .unwrap(),
        };
        ResolvedTheme::from_pack(&pack, profile)
    }

    #[test]
    fn renders_parent_inheriting_visual_only_profile() {
        let raw = render(
            &theme(RenderingProfile::Balanced),
            &["JetBrainsMono Nerd Font".to_string()],
            Some(&PathBuf::from("/themes/nerv-eva/assets/wallpaper.png")),
            true,
            Some("Default"),
        )
        .unwrap();
        let parsed: Value = serde_json::from_str(&raw).unwrap();
        let profile = &parsed["Profiles"][0];
        assert_eq!(profile["Name"], DYNAMIC_PROFILE_NAME);
        assert_eq!(profile["Guid"], DYNAMIC_PROFILE_GUID);
        assert_eq!(profile["Dynamic Profile Parent Name"], "Default");
        assert!(profile["Ansi 0 Color"].is_object());
        assert!(profile["Ansi 15 Color"].is_object());
        assert!(profile.get("Silence Bell").is_none());
        assert!(profile.get("Unlimited Scrollback").is_none());
        assert!(lint(&raw).is_empty());
    }

    #[test]
    fn ownership_requires_a_complete_generated_profile_of_the_expected_kind() {
        let theme = theme(RenderingProfile::Balanced);
        let raw = render(&theme, &[], None, false, None).unwrap();
        assert!(DynamicProfile::Active.owns(raw.as_bytes()));
        assert!(!DynamicProfile::Agent.owns(raw.as_bytes()));
        let agent = render_agent_profile(&theme, &[], None, false, Some("Default")).unwrap();
        assert!(DynamicProfile::Agent.owns(agent.as_bytes()));
        let original: Value = serde_json::from_str(&raw).unwrap();
        let mut custom_color = original["Profiles"][0]["Background Color"].clone();
        custom_color["note"] = json!("keep");
        for (key, value) in [
            ("Normal Font", json!({"my preference": 1})),
            ("Background Color", custom_color),
            ("Command", json!("my shell")),
            ("Tags", json!(["Kiseki", "test", "personal"])),
        ] {
            let mut personal = original.clone();
            personal["Profiles"][0][key] = value;
            assert!(
                !DynamicProfile::Active.owns(&serde_json::to_vec(&personal).unwrap()),
                "{key}"
            );
        }
        let identity_only = json!({"Profiles": [{"Name": DYNAMIC_PROFILE_NAME, "Guid": DYNAMIC_PROFILE_GUID, "Tags": ["Kiseki", "test"]}]});
        assert!(!DynamicProfile::Active.owns(&serde_json::to_vec(&identity_only).unwrap()));
    }

    #[test]
    fn lint_catches_non_visual_behaviour_keys() {
        let bad =
            r#"{"Profiles":[{"Name":"Kiseki Active","Silence Bell":true,"Option Key Sends":2}]}"#;
        let diagnostics = lint(bad);
        assert_eq!(diagnostics.len(), 2);
        assert!(diagnostics.iter().all(Diagnostic::is_fatal));
    }
}
