//! Interactive Ratatui theme picker (with optional Gallery tab), one-Enter
//! init wizard, and Kiseki 8-bit logo.
//!
//! Zero Nerd Font dependency: all borders, swatches and logos use standard
//! Unicode box-drawing / half-block characters with an automatic pure-ASCII
//! fallback when `NO_COLOR` or `TERM=dumb` is active.

pub mod agent_targets;
pub mod logo;
pub mod picker;
pub mod preview_img;
pub mod prompt_toolchains;
#[cfg(unix)]
mod tty;
pub mod wizard;

use std::io::IsTerminal;

use kiseki_types::{
    Appearance, Lang, PromptPolicy, PromptToolchain, RenderingProfile, Result, ThemeCategory,
};

pub use agent_targets::{
    AgentTargetItem, AgentTargetsEvent, AgentTargetsOutcome, AgentTargetsSession,
};
pub use logo::{
    detect_color_mode, render_mini_cli_logo, rgb_to_ansi256, ThemeSwatch, TuiColorMode,
};
pub use preview_img::{
    render_inline_preview_stdout, render_inline_preview_stdout_cached, PreviewImageFetcher,
    PreviewImageSource,
};
pub use prompt_toolchains::{
    PromptToolchainItem, PromptToolchainsEvent, PromptToolchainsOutcome, PromptToolchainsSession,
};
pub use wizard::{InitWizardSession, WizardEvent, WizardOutcome};

/// Enables Windows console virtual terminal processing so ANSI/TrueColor
/// output renders cleanly in classic Windows PowerShell 5.1 (`conhost.exe`).
pub fn enable_ansi_support() {
    #[cfg(windows)]
    {
        let _ = crossterm::ansi_support::supports_ansi();
    }
}

/// Active tab in the interactive picker.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PickerTab {
    #[default]
    Local,
    Gallery,
}

/// Sort mode inside the Gallery tab.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum GallerySortMode {
    #[default]
    Trending,
    Downloads,
    Stars,
    Updated,
}

impl GallerySortMode {
    pub const fn next(self) -> Self {
        match self {
            Self::Trending => Self::Downloads,
            Self::Downloads => Self::Stars,
            Self::Stars => Self::Updated,
            Self::Updated => Self::Trending,
        }
    }

    pub const fn label(self) -> &'static str {
        self.label_for(Lang::Zh)
    }

    pub const fn label_for(self, lang: Lang) -> &'static str {
        match (self, lang) {
            (Self::Trending, Lang::Zh) => "热门",
            (Self::Trending, Lang::En) => "Trending",
            (Self::Downloads, Lang::Zh) => "下载",
            (Self::Downloads, Lang::En) => "Downloads",
            (Self::Stars, _) => "Stars",
            (Self::Updated, Lang::Zh) => "最新",
            (Self::Updated, Lang::En) => "Updated",
        }
    }
}

/// Category filter inside the theme picker (RFC-0007 §6.3).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PickerCategoryFilter {
    #[default]
    All,
    Terminal,
    Agent,
}

impl PickerCategoryFilter {
    pub const fn next(self) -> Self {
        match self {
            Self::All => Self::Terminal,
            Self::Terminal => Self::Agent,
            Self::Agent => Self::All,
        }
    }

    pub const fn prev(self) -> Self {
        match self {
            Self::All => Self::Agent,
            Self::Terminal => Self::All,
            Self::Agent => Self::Terminal,
        }
    }

    pub const fn matches(self, category: ThemeCategory) -> bool {
        match self {
            Self::All => true,
            Self::Terminal => category.matches_filter(Some(ThemeCategory::Terminal)),
            Self::Agent => category.matches_filter(Some(ThemeCategory::Agent)),
        }
    }

    pub const fn label_for(self, lang: Lang) -> &'static str {
        match (self, lang) {
            (Self::All, Lang::Zh) => "全部",
            (Self::All, Lang::En) => "All",
            (Self::Terminal, Lang::Zh) => "终端",
            (Self::Terminal, Lang::En) => "Terminal",
            (Self::Agent, _) => "Agent",
        }
    }
}

/// Semantic preview swatch shown in the picker detail panel for Coding Agent themes (RFC-0007 §6.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AgentPreviewInfo {
    pub transparent: bool,
    pub assistant: (u8, u8, u8),
    pub heading: (u8, u8, u8),
    pub code: (u8, u8, u8),
    pub diff_add: (u8, u8, u8),
    pub diff_del: (u8, u8, u8),
    pub thinking: (u8, u8, u8),
    pub permission: (u8, u8, u8),
}

/// One row in the local theme picker or init wizard.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PickerItem {
    /// Theme identifier (`nerv-eva`).
    pub id: String,
    /// Display name (`NERV UNIT-02`, or localized `八奈见杏菜`).
    pub name: String,
    /// Optional alternate-language display name included in cross-language search.
    pub name_alt: Option<String>,
    /// One-line tagline / subtitle.
    pub subtitle: Option<String>,
    /// Optional alternate-language subtitle included in cross-language search.
    pub subtitle_alt: Option<String>,
    pub appearance: Appearance,
    /// Primary theme category (`terminal` / `agent` / `universal`).
    pub category: ThemeCategory,
    /// Coding agents the author explicitly tuned this theme on.
    pub tuned_for: Vec<String>,
    /// Optional Agent/Markdown/Diff semantic colors shown in detail panel.
    pub agent_preview: Option<AgentPreviewInfo>,
    /// True when this is the currently active theme.
    pub active: bool,
    /// Optional short badge (`built-in`, `02`).
    pub badge: Option<String>,
    /// Author display string (e.g. `"Kiseki Team"`, `"Alice"`).
    pub author: Option<String>,
    /// Semantic version string (e.g. `"2.0.4"`).
    pub version: Option<String>,
    /// SPDX license identifier (e.g. `"MIT"`).
    pub license: Option<String>,
    /// Whether this theme pack ships a wallpaper image.
    pub has_wallpaper: bool,
    /// Whether this theme pack ships a live GLSL/HLSL shader.
    pub has_shader: bool,
    /// True when the pack includes a preview screenshot (`previews/preview.png`, etc.).
    pub has_preview: bool,
    /// Palette colors used to live-tint the TUI & 8-bit Kiseki logo.
    pub swatch: ThemeSwatch,
}

impl PickerItem {
    pub fn new(id: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            name_alt: None,
            subtitle: None,
            subtitle_alt: None,
            appearance: Appearance::Dark,
            category: ThemeCategory::Terminal,
            tuned_for: Vec::new(),
            agent_preview: None,
            active: false,
            badge: None,
            author: None,
            version: None,
            license: None,
            has_wallpaper: false,
            has_shader: false,
            has_preview: false,
            swatch: ThemeSwatch::default(),
        }
    }

    pub fn with_name_alt(mut self, name_alt: impl Into<String>) -> Self {
        self.name_alt = Some(name_alt.into());
        self
    }

    pub fn with_subtitle(mut self, subtitle: impl Into<String>) -> Self {
        self.subtitle = Some(subtitle.into());
        self
    }

    pub fn with_subtitle_alt(mut self, subtitle_alt: impl Into<String>) -> Self {
        self.subtitle_alt = Some(subtitle_alt.into());
        self
    }

    pub fn with_badge(mut self, badge: impl Into<String>) -> Self {
        self.badge = Some(badge.into());
        self
    }

    pub fn with_appearance(mut self, appearance: Appearance) -> Self {
        self.appearance = appearance;
        self
    }

    pub fn with_category(mut self, category: ThemeCategory) -> Self {
        self.category = category;
        self
    }

    pub fn with_tuned_for(mut self, tuned_for: Vec<String>) -> Self {
        self.tuned_for = tuned_for;
        self
    }

    pub fn with_agent_preview(mut self, preview: AgentPreviewInfo) -> Self {
        self.agent_preview = Some(preview);
        self
    }

    pub fn with_swatch(mut self, swatch: ThemeSwatch) -> Self {
        self.swatch = swatch;
        self
    }

    pub fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }

    pub fn with_has_preview(mut self, has_preview: bool) -> Self {
        self.has_preview = has_preview;
        self
    }

    pub fn with_author(mut self, author: impl Into<String>) -> Self {
        self.author = Some(author.into());
        self
    }

    pub fn with_version(mut self, version: impl Into<String>) -> Self {
        self.version = Some(version.into());
        self
    }

    pub fn with_license(mut self, license: impl Into<String>) -> Self {
        self.license = Some(license.into());
        self
    }

    pub fn with_capabilities(mut self, has_wallpaper: bool, has_shader: bool) -> Self {
        self.has_wallpaper = has_wallpaper;
        self.has_shader = has_shader;
        self
    }
}

/// One community theme entry shown inside the TUI `Gallery` tab.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GalleryPickerItem {
    pub id: String,
    pub name: String,
    /// Optional alternate-language display name included in cross-language search.
    pub name_alt: Option<String>,
    pub subtitle: String,
    /// Optional alternate-language subtitle included in cross-language search.
    pub subtitle_alt: Option<String>,
    pub appearance: Appearance,
    pub category: ThemeCategory,
    pub tuned_for: Vec<String>,
    pub version: String,
    pub author: String,
    pub license: String,
    pub repo: String,
    pub stars: u64,
    pub downloads: u64,
    /// `trendingScore * 1000` rounded to integer for deterministic `Ord`/`Eq`.
    pub trending_milli: u64,
    pub updated_at: String,
    pub has_wallpaper: bool,
    pub has_shader: bool,
    pub wcag_grade: String,
    pub installed: bool,
    /// Optional CDN preview thumbnail URL (`preview.thumbUrl`, WebP).
    pub thumb_url: Option<String>,
    pub swatch: ThemeSwatch,
}

/// Background load state for the TUI `Gallery` tab.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum GalleryLoadState {
    #[default]
    Idle,
    Loading,
    Ready(Vec<GalleryPickerItem>),
    Failed(String),
}

/// What the picker is asking the CLI to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PickerAction {
    /// Commit a locally available theme (Enter in Local tab).
    Select(String),
    /// Install (if needed) and activate a community theme (Enter in Gallery tab).
    InstallGallery(String),
    /// Live-preview the theme without persisting (Space / cursor move).
    Preview(String),
    /// Exit without changing anything (Esc / q / Ctrl+C).
    Cancel,
    /// Nothing yet.
    None,
}

/// Keyboard-independent input events, so the state machine is testable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PickerInput {
    Up,
    Down,
    Home,
    End,
    Enter,
    Space,
    Cancel,
    Backspace,
    SwitchTab,
    CycleSort,
    CycleCategory,
    PrevCategory,
    Char(char),
}

/// Picker state machine. Rendering-agnostic on purpose.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PickerSession {
    items: Vec<PickerItem>,
    cursor: usize,
    query: String,
    action: PickerAction,
    tab: PickerTab,
    category_filter: PickerCategoryFilter,
    gallery_enabled: bool,
    gallery_state: GalleryLoadState,
    gallery_cursor: usize,
    gallery_sort: GallerySortMode,
    lang: Lang,
}

impl PickerSession {
    /// Creates a session, placing the cursor on the active theme when present.
    pub fn new(items: Vec<PickerItem>, active: Option<&str>) -> Self {
        let cursor = active
            .and_then(|active| items.iter().position(|item| item.id == active))
            .unwrap_or(0);
        Self {
            items,
            cursor,
            query: String::new(),
            action: PickerAction::None,
            tab: PickerTab::Local,
            category_filter: PickerCategoryFilter::All,
            gallery_enabled: false,
            gallery_state: GalleryLoadState::Idle,
            gallery_cursor: 0,
            gallery_sort: GallerySortMode::Trending,
            lang: Lang::Zh,
        }
    }

    pub fn with_gallery_enabled(mut self, enabled: bool) -> Self {
        self.gallery_enabled = enabled;
        self
    }

    pub fn with_category_filter(mut self, filter: PickerCategoryFilter) -> Self {
        self.category_filter = filter;
        let vis = self.visible_indices();
        if !vis.contains(&self.cursor) {
            self.cursor = vis.first().copied().unwrap_or(0);
        }
        self
    }

    pub fn category_filter(&self) -> PickerCategoryFilter {
        self.category_filter
    }

    pub fn with_lang(mut self, lang: Lang) -> Self {
        self.lang = lang;
        self
    }

    pub fn lang(&self) -> Lang {
        self.lang
    }

    pub fn items(&self) -> &[PickerItem] {
        &self.items
    }

    pub fn cursor(&self) -> usize {
        self.cursor
    }

    pub fn tab(&self) -> PickerTab {
        self.tab
    }

    pub fn gallery_enabled(&self) -> bool {
        self.gallery_enabled
    }

    pub fn gallery_state(&self) -> &GalleryLoadState {
        &self.gallery_state
    }

    pub fn gallery_cursor(&self) -> usize {
        self.gallery_cursor
    }

    pub fn gallery_sort(&self) -> GallerySortMode {
        self.gallery_sort
    }

    pub fn set_gallery_state(&mut self, state: GalleryLoadState) {
        self.gallery_state = state;
        self.gallery_cursor = self.visible_gallery_indices().first().copied().unwrap_or(0);
    }

    pub fn query(&self) -> &str {
        &self.query
    }

    pub fn action(&self) -> &PickerAction {
        &self.action
    }

    pub fn take_action(&mut self) -> PickerAction {
        std::mem::replace(&mut self.action, PickerAction::None)
    }

    /// The local item under the cursor.
    pub fn current(&self) -> Option<&PickerItem> {
        self.items.get(self.cursor)
    }

    /// The gallery item under the cursor when Gallery items are loaded.
    pub fn current_gallery(&self) -> Option<&GalleryPickerItem> {
        match &self.gallery_state {
            GalleryLoadState::Ready(list) => list.get(self.gallery_cursor),
            _ => None,
        }
    }

    /// Active swatch across either tab.
    pub fn active_swatch(&self) -> ThemeSwatch {
        match self.tab {
            PickerTab::Local => self.current().map(|i| i.swatch).unwrap_or_default(),
            PickerTab::Gallery => self
                .current_gallery()
                .map(|i| i.swatch)
                .or_else(|| self.current().map(|i| i.swatch))
                .unwrap_or_default(),
        }
    }

    /// Preview screenshot source for the currently highlighted item (if any).
    pub fn current_preview_source(&self) -> Option<PreviewImageSource> {
        match self.tab {
            PickerTab::Local => self
                .current()
                .filter(|item| item.has_preview)
                .map(|item| PreviewImageSource::LocalTheme(item.id.clone())),
            PickerTab::Gallery => self.current_gallery().and_then(|item| {
                item.thumb_url
                    .as_deref()
                    .filter(|u| !u.is_empty())
                    .map(|url| PreviewImageSource::GalleryThumb {
                        cache_key: item.id.clone(),
                        url: url.to_string(),
                    })
            }),
        }
    }

    /// Adjacent local preview sources (`next`, `prev`) used for idle background
    /// prefetching (strictly local files — never triggers unsolicited network calls).
    pub fn adjacent_local_preview_sources(&self) -> Vec<PreviewImageSource> {
        if self.tab != PickerTab::Local {
            return Vec::new();
        }
        let visible = self.visible_indices();
        if visible.len() <= 1 {
            return Vec::new();
        }
        let pos = visible
            .iter()
            .position(|idx| *idx == self.cursor)
            .unwrap_or(0);
        let next_idx = visible[(pos + 1) % visible.len()];
        let prev_idx = visible[if pos == 0 { visible.len() - 1 } else { pos - 1 }];
        let mut out = Vec::new();
        for idx in [next_idx, prev_idx] {
            if idx == self.cursor {
                continue;
            }
            if let Some(item) = self.items.get(idx).filter(|i| i.has_preview) {
                let src = PreviewImageSource::LocalTheme(item.id.clone());
                if !out.contains(&src) {
                    out.push(src);
                }
            }
        }
        out
    }

    /// Indices currently visible in the Local tab under category filter + search query.
    pub fn visible_indices(&self) -> Vec<usize> {
        let needle = self.query.trim().to_lowercase();
        self.items
            .iter()
            .enumerate()
            .filter(|(_, item)| {
                if !self.category_filter.matches(item.category) {
                    return false;
                }
                needle.is_empty()
                    || item.id.to_lowercase().contains(&needle)
                    || item.name.to_lowercase().contains(&needle)
                    || item
                        .name_alt
                        .as_deref()
                        .is_some_and(|alt| alt.to_lowercase().contains(&needle))
                    || item
                        .subtitle
                        .as_deref()
                        .is_some_and(|sub| sub.to_lowercase().contains(&needle))
                    || item
                        .subtitle_alt
                        .as_deref()
                        .is_some_and(|alt| alt.to_lowercase().contains(&needle))
                    || item
                        .author
                        .as_deref()
                        .is_some_and(|a| a.to_lowercase().contains(&needle))
                    || item
                        .tuned_for
                        .iter()
                        .any(|agent| agent.to_lowercase().contains(&needle))
            })
            .map(|(index, _)| index)
            .collect()
    }

    /// Sorted + filtered indices in the Gallery tab.
    pub fn visible_gallery_indices(&self) -> Vec<usize> {
        let GalleryLoadState::Ready(list) = &self.gallery_state else {
            return Vec::new();
        };
        let needle = self.query.trim().to_lowercase();
        let mut indices: Vec<usize> = list
            .iter()
            .enumerate()
            .filter(|(_, item)| {
                if !self.category_filter.matches(item.category) {
                    return false;
                }
                needle.is_empty()
                    || item.id.to_lowercase().contains(&needle)
                    || item.name.to_lowercase().contains(&needle)
                    || item
                        .name_alt
                        .as_deref()
                        .is_some_and(|alt| alt.to_lowercase().contains(&needle))
                    || item.subtitle.to_lowercase().contains(&needle)
                    || item
                        .subtitle_alt
                        .as_deref()
                        .is_some_and(|alt| alt.to_lowercase().contains(&needle))
                    || item.author.to_lowercase().contains(&needle)
                    || item.repo.to_lowercase().contains(&needle)
                    || item
                        .tuned_for
                        .iter()
                        .any(|agent| agent.to_lowercase().contains(&needle))
            })
            .map(|(idx, _)| idx)
            .collect();

        indices.sort_by(|&a, &b| {
            let lhs = &list[a];
            let rhs = &list[b];
            let ord = match self.gallery_sort {
                GallerySortMode::Trending => rhs
                    .trending_milli
                    .cmp(&lhs.trending_milli)
                    .then_with(|| rhs.downloads.cmp(&lhs.downloads))
                    .then_with(|| rhs.stars.cmp(&lhs.stars)),
                GallerySortMode::Downloads => rhs.downloads.cmp(&lhs.downloads),
                GallerySortMode::Stars => rhs.stars.cmp(&lhs.stars),
                GallerySortMode::Updated => rhs.updated_at.cmp(&lhs.updated_at),
            };
            ord.then_with(|| lhs.id.cmp(&rhs.id))
        });

        indices
    }

    pub fn move_up(&mut self) {
        match self.tab {
            PickerTab::Local => {
                let visible = self.visible_indices();
                if visible.is_empty() {
                    return;
                }
                let position = visible
                    .iter()
                    .position(|index| *index == self.cursor)
                    .unwrap_or(0);
                let next = if position == 0 {
                    visible.len() - 1
                } else {
                    position - 1
                };
                self.cursor = visible[next];
                self.emit_preview();
            }
            PickerTab::Gallery => {
                let visible = self.visible_gallery_indices();
                if visible.is_empty() {
                    return;
                }
                let position = visible
                    .iter()
                    .position(|index| *index == self.gallery_cursor)
                    .unwrap_or(0);
                let next = if position == 0 {
                    visible.len() - 1
                } else {
                    position - 1
                };
                self.gallery_cursor = visible[next];
                self.action = PickerAction::None;
            }
        }
    }

    pub fn move_down(&mut self) {
        match self.tab {
            PickerTab::Local => {
                let visible = self.visible_indices();
                if visible.is_empty() {
                    return;
                }
                let position = visible
                    .iter()
                    .position(|index| *index == self.cursor)
                    .unwrap_or(0);
                let next = (position + 1) % visible.len();
                self.cursor = visible[next];
                self.emit_preview();
            }
            PickerTab::Gallery => {
                let visible = self.visible_gallery_indices();
                if visible.is_empty() {
                    return;
                }
                let position = visible
                    .iter()
                    .position(|index| *index == self.gallery_cursor)
                    .unwrap_or(0);
                let next = (position + 1) % visible.len();
                self.gallery_cursor = visible[next];
                self.action = PickerAction::None;
            }
        }
    }

    pub fn move_home(&mut self) {
        match self.tab {
            PickerTab::Local => {
                if let Some(first) = self.visible_indices().first().copied() {
                    self.cursor = first;
                    self.emit_preview();
                }
            }
            PickerTab::Gallery => {
                if let Some(first) = self.visible_gallery_indices().first().copied() {
                    self.gallery_cursor = first;
                }
                self.action = PickerAction::None;
            }
        }
    }

    pub fn move_end(&mut self) {
        match self.tab {
            PickerTab::Local => {
                if let Some(last) = self.visible_indices().last().copied() {
                    self.cursor = last;
                    self.emit_preview();
                }
            }
            PickerTab::Gallery => {
                if let Some(last) = self.visible_gallery_indices().last().copied() {
                    self.gallery_cursor = last;
                }
                self.action = PickerAction::None;
            }
        }
    }

    fn emit_preview(&mut self) {
        if let Some(item) = self.current() {
            self.action = PickerAction::Preview(item.id.clone());
        }
    }

    pub fn preview(&mut self) -> PickerAction {
        if self.tab == PickerTab::Local {
            self.emit_preview();
        } else {
            self.action = PickerAction::None;
        }
        self.action.clone()
    }

    pub fn clear_query(&mut self) {
        self.query.clear();
        self.sync_cursors_after_filter();
    }

    pub fn reset_category_filter(&mut self) {
        self.category_filter = PickerCategoryFilter::All;
        self.sync_cursors_after_filter();
    }

    pub fn select(&mut self) -> PickerAction {
        match self.tab {
            PickerTab::Local => {
                if self.visible_indices().contains(&self.cursor) {
                    if let Some(item) = self.current() {
                        self.action = PickerAction::Select(item.id.clone());
                        return self.action.clone();
                    }
                }
                self.action = PickerAction::None;
            }
            PickerTab::Gallery => {
                if self
                    .visible_gallery_indices()
                    .contains(&self.gallery_cursor)
                {
                    if let Some(item) = self.current_gallery() {
                        self.action = PickerAction::InstallGallery(item.id.clone());
                        return self.action.clone();
                    }
                }
                self.action = PickerAction::None;
            }
        }
        self.action.clone()
    }

    pub fn cancel(&mut self) -> PickerAction {
        self.action = PickerAction::Cancel;
        self.action.clone()
    }

    /// Applies one input event and returns the resulting action.
    pub fn handle(&mut self, input: PickerInput) -> PickerAction {
        match input {
            PickerInput::Up => self.move_up(),
            PickerInput::Down => self.move_down(),
            PickerInput::Home => self.move_home(),
            PickerInput::End => self.move_end(),
            PickerInput::Enter => return self.select(),
            PickerInput::Space => return self.preview(),
            PickerInput::Cancel => return self.cancel(),
            PickerInput::SwitchTab => {
                if self.gallery_enabled {
                    self.tab = match self.tab {
                        PickerTab::Local => PickerTab::Gallery,
                        PickerTab::Gallery => PickerTab::Local,
                    };
                    if self.tab == PickerTab::Gallery {
                        let vis = self.visible_gallery_indices();
                        if !vis.contains(&self.gallery_cursor) {
                            self.gallery_cursor = vis.first().copied().unwrap_or(0);
                        }
                    }
                }
                self.action = PickerAction::None;
            }
            PickerInput::CycleSort => {
                if self.tab == PickerTab::Gallery {
                    self.gallery_sort = self.gallery_sort.next();
                    if let Some(first) = self.visible_gallery_indices().first().copied() {
                        self.gallery_cursor = first;
                    }
                }
                self.action = PickerAction::None;
            }
            PickerInput::CycleCategory => {
                self.category_filter = self.category_filter.next();
                self.sync_cursors_after_filter();
                self.action = PickerAction::None;
            }
            PickerInput::PrevCategory => {
                self.category_filter = self.category_filter.prev();
                self.sync_cursors_after_filter();
                self.action = PickerAction::None;
            }
            PickerInput::Backspace => {
                self.query.pop();
                self.sync_cursors_after_filter();
                self.action = PickerAction::None;
            }
            PickerInput::Char(ch) => {
                self.query.push(ch);
                self.sync_cursors_after_filter();
                self.action = PickerAction::None;
            }
        }
        self.action.clone()
    }

    fn sync_cursors_after_filter(&mut self) {
        let vis = self.visible_indices();
        if !vis.contains(&self.cursor) {
            if let Some(first) = vis.first().copied() {
                self.cursor = first;
            }
        }
        let gvis = self.visible_gallery_indices();
        if !gvis.contains(&self.gallery_cursor) {
            if let Some(first) = gvis.first().copied() {
                self.gallery_cursor = first;
            }
        }
    }
}

/// Runs the Ratatui interactive Space multi-select Coding Agent target picker (RFC-0007 §6.2).
///
/// Returns `Ok(None)` when cancelled or when invoked from a non-TTY context.
pub fn run_agent_targets_picker(
    title: impl Into<String>,
    items: Vec<AgentTargetItem>,
    swatch: ThemeSwatch,
    lang: Lang,
) -> Result<Option<Vec<String>>> {
    if !std::io::stdin().is_terminal() || !std::io::stdout().is_terminal() {
        return Ok(None);
    }
    let session = AgentTargetsSession::new(title, items, lang).with_swatch(swatch);
    agent_targets::run(session)
}

/// Runs the interactive Space multi-select prompt toolchain checklist.
///
/// Non-TTY callers return `Ok(None)` so automated runs never block.
pub fn run_prompt_toolchains_picker(
    title: impl Into<String>,
    items: Vec<PromptToolchainItem>,
    swatch: ThemeSwatch,
    lang: Lang,
) -> Result<Option<Vec<PromptToolchain>>> {
    if !std::io::stdin().is_terminal() || !std::io::stdout().is_terminal() {
        return Ok(None);
    }
    let session = PromptToolchainsSession::new(title, items, lang).with_swatch(swatch);
    prompt_toolchains::run(session)
}

/// Runs the Ratatui interactive theme picker (local tab only).
///
/// Non-TTY callers get [`PickerAction::Cancel`] so scripts never block.
pub fn run_picker(items: Vec<PickerItem>, active: Option<&str>) -> Result<PickerAction> {
    let mut session = PickerSession::new(items, active);
    if !std::io::stdin().is_terminal() || !std::io::stdout().is_terminal() {
        return Ok(PickerAction::Cancel);
    }
    picker::run(&mut session, None, None, None).map(|_| session.action().clone())
}

/// Runs the interactive theme picker with a lazy-loaded `Gallery` tab.
///
/// `loader` is only invoked if the user explicitly presses `Tab` to visit the
/// Gallery tab, preserving zero-network startup on the Local tab.
pub fn run_picker_with_gallery<F>(
    items: Vec<PickerItem>,
    active: Option<&str>,
    lang: Lang,
    loader: F,
) -> Result<PickerAction>
where
    F: Fn() -> Result<Vec<GalleryPickerItem>> + Send + Sync + 'static,
{
    run_picker_with_gallery_and_filter(items, active, PickerCategoryFilter::All, lang, loader)
}

/// Same as [`run_picker_with_gallery`] with an initial category filter (`--terminal` / `--agent`).
pub fn run_picker_with_gallery_and_filter<F>(
    items: Vec<PickerItem>,
    active: Option<&str>,
    category_filter: PickerCategoryFilter,
    lang: Lang,
    loader: F,
) -> Result<PickerAction>
where
    F: Fn() -> Result<Vec<GalleryPickerItem>> + Send + Sync + 'static,
{
    run_picker_with_gallery_and_preview(items, active, category_filter, lang, loader, None)
}

/// Runs the interactive theme picker with a lazy-loaded `Gallery` tab AND
/// optional real-screenshot preview fetcher (local files + Gallery thumbnails).
pub fn run_picker_with_gallery_and_preview<F>(
    items: Vec<PickerItem>,
    active: Option<&str>,
    category_filter: PickerCategoryFilter,
    lang: Lang,
    loader: F,
    preview_fetcher: Option<PreviewImageFetcher>,
) -> Result<PickerAction>
where
    F: Fn() -> Result<Vec<GalleryPickerItem>> + Send + Sync + 'static,
{
    run_picker_with_gallery_and_preview_cache(
        items,
        active,
        category_filter,
        lang,
        loader,
        preview_fetcher,
        None,
    )
}

/// Same as [`run_picker_with_gallery_and_preview`] with an on-disk decoded
/// preview cache directory (`<kiseki_cache>/previews`).
pub fn run_picker_with_gallery_and_preview_cache<F>(
    items: Vec<PickerItem>,
    active: Option<&str>,
    category_filter: PickerCategoryFilter,
    lang: Lang,
    loader: F,
    preview_fetcher: Option<PreviewImageFetcher>,
    preview_cache_dir: Option<std::path::PathBuf>,
) -> Result<PickerAction>
where
    F: Fn() -> Result<Vec<GalleryPickerItem>> + Send + Sync + 'static,
{
    let mut session = PickerSession::new(items, active)
        .with_category_filter(category_filter)
        .with_gallery_enabled(true)
        .with_lang(lang);
    if !std::io::stdin().is_terminal() || !std::io::stdout().is_terminal() {
        return Ok(PickerAction::Cancel);
    }
    picker::run(
        &mut session,
        Some(std::sync::Arc::new(loader)),
        preview_fetcher,
        preview_cache_dir,
    )
    .map(|_| session.action().clone())
}

/// Everything `init` detected before presenting the wizard.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InitWizardInput {
    pub themes: Vec<PickerItem>,
    pub detected_terminal: Option<String>,
    pub detected_shell: Option<String>,
    pub v1_detected: bool,
    pub user_prompt_config: bool,
    pub default_render_only: bool,
    pub default_theme: Option<String>,
    pub default_profile: Option<RenderingProfile>,
    pub lang: Lang,
}

/// The choices `init` returns to the CLI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InitWizardChoices {
    pub theme: String,
    pub profile: RenderingProfile,
    pub prompt_policy: PromptPolicy,
    pub render_only: bool,
    pub aliases: bool,
}

impl InitWizardChoices {
    /// Safe defaults for CI and non-interactive runs (ADR-006).
    pub fn non_interactive(input: &InitWizardInput) -> Self {
        let theme = input
            .default_theme
            .clone()
            .or_else(|| input.themes.first().map(|item| item.id.clone()))
            .unwrap_or_else(|| "nerv-eva".to_string());
        let profile = input
            .default_profile
            .unwrap_or(if input.default_render_only {
                RenderingProfile::Static
            } else {
                RenderingProfile::Balanced
            });
        Self {
            theme,
            profile,
            // Never overwrite a hand-authored prompt config silently.
            prompt_policy: if input.user_prompt_config {
                PromptPolicy::PaletteOnly
            } else {
                PromptPolicy::ManagedTemplate
            },
            render_only: input.default_render_only,
            aliases: false,
        }
    }
}

/// Runs the one-Enter Ratatui init wizard.
///
/// Returns `Ok(None)` when the user cancels (`Esc` / `q` / `Ctrl+C`) so `init`
/// exits cleanly with zero host writes. Non-TTY callers receive safe
/// non-interactive defaults wrapped in `Some(...)`.
pub fn run_init_wizard(input: InitWizardInput) -> Result<Option<InitWizardChoices>> {
    if !std::io::stdin().is_terminal() || !std::io::stdout().is_terminal() {
        return Ok(Some(InitWizardChoices::non_interactive(&input)));
    }
    wizard::run(input)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn items() -> Vec<PickerItem> {
        vec![
            PickerItem::new("nerv-eva", "NERV UNIT-02")
                .with_subtitle("tactical")
                .active(true),
            PickerItem::new("kyoto-sakura", "Kyoto Sakura").with_appearance(Appearance::Light),
            PickerItem::new("shinkai-rain", "Shinkai Rain"),
        ]
    }

    fn gallery_items() -> Vec<GalleryPickerItem> {
        vec![
            GalleryPickerItem {
                id: "tokyo-midnight".into(),
                name: "Tokyo Midnight".into(),
                name_alt: Some("东京午夜".into()),
                subtitle: "City pop indigo".into(),
                subtitle_alt: Some("深靛蓝都市夜景".into()),
                appearance: Appearance::Dark,
                category: ThemeCategory::Terminal,
                tuned_for: Vec::new(),
                version: "1.2.0".into(),
                author: "Alice".into(),
                license: "MIT".into(),
                repo: "alice/tokyo-midnight".into(),
                stars: 180,
                downloads: 420,
                trending_milli: 4800,
                updated_at: "2026-11-28T00:00:00Z".into(),
                has_wallpaper: true,
                has_shader: true,
                wcag_grade: "AA".into(),
                installed: false,
                thumb_url: None,
                swatch: ThemeSwatch::default(),
            },
            GalleryPickerItem {
                id: "snow-lotus".into(),
                name: "Snow Lotus".into(),
                name_alt: Some("雪莲".into()),
                subtitle: "Clean daylight".into(),
                subtitle_alt: Some("清爽浅色日光".into()),
                appearance: Appearance::Light,
                category: ThemeCategory::Agent,
                tuned_for: vec!["claude-code".into(), "opencode".into()],
                version: "1.0.0".into(),
                author: "Bob".into(),
                license: "Apache-2.0".into(),
                repo: "bob/snow-lotus".into(),
                stars: 450,
                downloads: 120,
                trending_milli: 3900,
                updated_at: "2026-11-20T00:00:00Z".into(),
                has_wallpaper: false,
                has_shader: false,
                wcag_grade: "AAA".into(),
                installed: true,
                thumb_url: Some(
                    "https://kisekiterm.dev/gallery/thumbs/bob--snow-lotus-abcdef1.webp".into(),
                ),
                swatch: ThemeSwatch::default(),
            },
        ]
    }

    #[test]
    fn session_starts_on_the_active_theme() {
        let session = PickerSession::new(items(), Some("shinkai-rain"));
        assert_eq!(session.cursor(), 2);
        assert_eq!(session.current().unwrap().id, "shinkai-rain");
        let session = PickerSession::new(items(), Some("missing"));
        assert_eq!(session.cursor(), 0);
    }

    #[test]
    fn navigation_wraps_and_previews() {
        let mut session = PickerSession::new(items(), None);
        assert_eq!(
            session.handle(PickerInput::Down),
            PickerAction::Preview("kyoto-sakura".into())
        );
        assert_eq!(
            session.handle(PickerInput::Down),
            PickerAction::Preview("shinkai-rain".into())
        );
        assert_eq!(
            session.handle(PickerInput::Down),
            PickerAction::Preview("nerv-eva".into())
        );
        assert_eq!(
            session.handle(PickerInput::Up),
            PickerAction::Preview("shinkai-rain".into())
        );
        assert_eq!(
            session.handle(PickerInput::Home),
            PickerAction::Preview("nerv-eva".into())
        );
        assert_eq!(
            session.handle(PickerInput::End),
            PickerAction::Preview("shinkai-rain".into())
        );
    }

    #[test]
    fn enter_selects_and_escape_cancels() {
        let mut session = PickerSession::new(items(), None);
        session.handle(PickerInput::Down);
        assert_eq!(
            session.handle(PickerInput::Enter),
            PickerAction::Select("kyoto-sakura".into())
        );
        assert_eq!(
            session.take_action(),
            PickerAction::Select("kyoto-sakura".into())
        );
        assert_eq!(session.take_action(), PickerAction::None);
        let mut session = PickerSession::new(items(), None);
        assert_eq!(session.handle(PickerInput::Cancel), PickerAction::Cancel);
    }

    #[test]
    fn gallery_tab_switches_sorts_and_emits_install_action() {
        let mut session = PickerSession::new(items(), None).with_gallery_enabled(true);
        assert_eq!(session.tab(), PickerTab::Local);
        session.handle(PickerInput::SwitchTab);
        assert_eq!(session.tab(), PickerTab::Gallery);

        session.set_gallery_state(GalleryLoadState::Ready(gallery_items()));
        assert_eq!(session.current_gallery().unwrap().id, "tokyo-midnight");

        // Trending -> Downloads -> Stars (snow-lotus has more stars).
        session.handle(PickerInput::CycleSort);
        assert_eq!(session.gallery_sort(), GallerySortMode::Downloads);
        session.handle(PickerInput::CycleSort);
        assert_eq!(session.gallery_sort(), GallerySortMode::Stars);
        assert_eq!(session.current_gallery().unwrap().id, "snow-lotus");

        assert_eq!(
            session.handle(PickerInput::Enter),
            PickerAction::InstallGallery("snow-lotus".into())
        );
    }

    #[test]
    fn search_filters_and_keeps_cursor_valid() {
        let mut session = PickerSession::new(items(), None);
        for ch in "sakura".chars() {
            session.handle(PickerInput::Char(ch));
        }
        assert_eq!(session.visible_indices(), vec![1]);
        assert_eq!(session.current().unwrap().id, "kyoto-sakura");
        session.handle(PickerInput::Down);
        assert_eq!(session.current().unwrap().id, "kyoto-sakura");
        for _ in 0..2 {
            session.handle(PickerInput::Backspace);
        }
        assert_eq!(session.query(), "saku");
    }

    #[test]
    fn enter_on_empty_filtered_list_does_not_select_hidden_theme() {
        let mut session = PickerSession::new(items(), None);
        for ch in "zzzz-no-match".chars() {
            session.handle(PickerInput::Char(ch));
        }
        assert!(session.visible_indices().is_empty());
        assert_eq!(session.handle(PickerInput::Enter), PickerAction::None);
        session.clear_query();
        assert_eq!(session.visible_indices().len(), 3);
        assert_eq!(
            session.handle(PickerInput::Enter),
            PickerAction::Select("nerv-eva".into())
        );
    }

    #[test]
    fn non_interactive_defaults_are_safe() {
        let input = InitWizardInput {
            themes: items(),
            v1_detected: true,
            user_prompt_config: true,
            default_render_only: true,
            ..InitWizardInput::default()
        };
        let choices = InitWizardChoices::non_interactive(&input);
        assert_eq!(choices.theme, "nerv-eva");
        assert_eq!(choices.prompt_policy, PromptPolicy::PaletteOnly);
        assert!(choices.render_only);
        assert_eq!(choices.profile, RenderingProfile::Static);
        assert!(!choices.aliases);
    }

    #[test]
    fn empty_input_still_produces_a_theme() {
        let choices = InitWizardChoices::non_interactive(&InitWizardInput::default());
        assert_eq!(choices.theme, "nerv-eva");
        assert_eq!(choices.prompt_policy, PromptPolicy::ManagedTemplate);
        assert_eq!(choices.profile, RenderingProfile::Balanced);
    }

    #[test]
    fn picker_category_filter_cycles_and_filters_by_tuned_for() {
        let mixed = vec![
            PickerItem::new("nerv-eva", "NERV").with_category(ThemeCategory::Terminal),
            PickerItem::new("agent-dark", "Agent Dark")
                .with_category(ThemeCategory::Agent)
                .with_tuned_for(vec!["claude-code".into(), "opencode".into()]),
            PickerItem::new("dual-theme", "Dual").with_category(ThemeCategory::Universal),
        ];
        let mut session = PickerSession::new(mixed, None);
        assert_eq!(session.category_filter(), PickerCategoryFilter::All);
        assert_eq!(session.visible_indices(), vec![0, 1, 2]);

        session.handle(PickerInput::CycleCategory);
        assert_eq!(session.category_filter(), PickerCategoryFilter::Terminal);
        assert_eq!(session.visible_indices(), vec![0, 2]);

        session.handle(PickerInput::CycleCategory);
        assert_eq!(session.category_filter(), PickerCategoryFilter::Agent);
        assert_eq!(session.visible_indices(), vec![1, 2]);
        assert_eq!(session.current().unwrap().id, "agent-dark");

        for ch in "claude".chars() {
            session.handle(PickerInput::Char(ch));
        }
        assert_eq!(session.visible_indices(), vec![1]);
    }
}
