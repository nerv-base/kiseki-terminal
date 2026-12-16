//! In-terminal real screenshot preview engine (Kitty / iTerm2 / Sixel / Halfblocks).
//!
//! Strictly network-free (ADR-016): raw image bytes are provided by the caller
//! via [`PreviewImageFetcher`] (local theme files or `kiseki-gallery`'s disk-cached
//! thumbnail fetcher). Image decoding and downscaling happen off the UI thread
//! with strict dimension/memory limits so TUI frames stay smooth.

use std::collections::{HashMap, VecDeque};
use std::io::{self, Cursor, IsTerminal, Write};
use std::num::NonZeroU16;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use crossterm::cursor::{MoveTo, Show};
use crossterm::execute;
use image::imageops::FilterType;
use image::{DynamicImage, GenericImageView, ImageReader, Limits, RgbImage};
use ratatui::backend::CrosstermBackend;
use ratatui::buffer::{Buffer, CellDiffOption};
use ratatui::layout::{Rect, Size};
use ratatui::style::{Color, Modifier};
use ratatui::{Terminal, TerminalOptions, Viewport};
use ratatui_image::picker::{cap_parser::QueryStdioOptions, Picker, ProtocolType};
use ratatui_image::protocol::StatefulProtocol;
use ratatui_image::{Image, Resize};

use crate::logo::{detect_color_mode, rgb_to_ansi256, TuiColorMode};

/// Maximum raw compressed image payload accepted for decoding (8 MiB).
pub const MAX_PREVIEW_IMAGE_BYTES: usize = 8 * 1024 * 1024;
/// Maximum decoded dimension on either axis (prevents decompression bombs).
const MAX_DECODE_DIMENSION: u32 = 8192;
/// Maximum decoded pixel allocation (128 MiB).
const MAX_DECODE_ALLOC_BYTES: u64 = 128 * 1024 * 1024;
/// Downscale large screenshots on the worker thread so TUI re-encodes and disk
/// cache reads stay near-instant even for 4K source previews.
const MAX_WORKING_WIDTH: u32 = 960;
const MAX_WORKING_HEIGHT: u32 = 600;
/// Maximum number of decoded theme previews retained in RAM per picker session.
const MAX_CACHE_ENTRIES: usize = 32;
/// Disk budget for pre-decoded `.kimg` preview thumbnails under `<cache>/previews/`.
const MAX_DISK_CACHE_BYTES: u64 = 48 * 1024 * 1024;
const DISK_CACHE_MAGIC: &[u8; 4] = b"KIMG";
static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Identifies where a theme's preview screenshot comes from.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum PreviewImageSource {
    /// Installed or bundled local theme (resolved by `ThemeLibrary::preview_image_bytes`).
    LocalTheme(String),
    /// Community Gallery theme thumbnail (resolved by `GalleryClient::fetch_thumbnail_bytes`).
    GalleryThumb { cache_key: String, url: String },
}

/// Callback supplied by `kiseki-cli` so `kiseki-tui` stays 100% network-free.
pub type PreviewImageFetcher =
    Arc<dyn Fn(&PreviewImageSource) -> Option<Vec<u8>> + Send + Sync + 'static>;

/// Human-readable label for the active terminal graphics protocol.
pub const fn protocol_label(protocol: ProtocolType) -> &'static str {
    match protocol {
        ProtocolType::Kitty => "Kitty",
        ProtocolType::Iterm2 => "iTerm2",
        ProtocolType::Sixel => "Sixel",
        ProtocolType::Halfblocks => "Halfblocks",
    }
}

/// Detects the best supported terminal image protocol and cell pixel size.
///
/// Returns `None` when graphics previews are disabled (`NO_COLOR`, `TERM=dumb`,
/// `KISEKI_NO_PREVIEW=1`, or `KISEKI_IMAGE_PROTOCOL=off`).
///
/// Inside TUI sessions, call this **after** entering the alternate screen and
/// **before** reading keyboard events, as required by `ratatui-image`.
pub fn detect_image_picker() -> Option<Picker> {
    if detect_color_mode() == TuiColorMode::Plain || is_preview_disabled_by_env() {
        return None;
    }

    let forced = std::env::var("KISEKI_IMAGE_PROTOCOL")
        .ok()
        .map(|v| v.trim().to_ascii_lowercase());
    if matches!(forced.as_deref(), Some("off" | "none" | "0" | "false")) {
        return None;
    }
    if matches!(forced.as_deref(), Some("halfblocks" | "blocks")) {
        return Some(Picker::halfblocks());
    }

    // GNU `screen` without tmux does not reliably handle graphics queries;
    // jump straight to Unicode Halfblocks so nothing corrupts the display.
    let in_screen = std::env::var_os("STY").is_some() && std::env::var_os("TMUX").is_none();
    let mut picker = if in_screen {
        Picker::halfblocks()
    } else {
        query_image_picker().unwrap_or_else(Picker::halfblocks)
    };

    if let Some(proto_name) = forced.as_deref() {
        match proto_name {
            "kitty" => picker.set_protocol_type(ProtocolType::Kitty),
            "iterm2" | "iterm" => picker.set_protocol_type(ProtocolType::Iterm2),
            "sixel" => picker.set_protocol_type(ProtocolType::Sixel),
            _ => {}
        }
    }

    Some(picker)
}

fn query_image_picker() -> Option<Picker> {
    use crossterm::terminal::{disable_raw_mode, enable_raw_mode, is_raw_mode_enabled};

    #[cfg(unix)]
    crate::tty::check_stdio().ok()?;
    #[cfg(not(unix))]
    if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        return None;
    }
    let already_raw = is_raw_mode_enabled().ok()?;
    if !already_raw {
        enable_raw_mode().ok()?;
    }
    let picker = Picker::from_query_stdio_with_options(QueryStdioOptions {
        timeout_ms: 500,
        ..Default::default()
    });
    if !already_raw {
        let _ = disable_raw_mode();
    }
    picker.ok()
}

/// Returns true when the user disabled terminal image previews via environment.
pub fn is_preview_disabled_by_env() -> bool {
    if let Ok(raw) = std::env::var("KISEKI_NO_PREVIEW") {
        let lower = raw.trim().to_ascii_lowercase();
        if matches!(lower.as_str(), "1" | "true" | "yes" | "on") {
            return true;
        }
    }
    if let Ok(raw) = std::env::var("KISEKI_IMAGE_PROTOCOL") {
        let lower = raw.trim().to_ascii_lowercase();
        if matches!(lower.as_str(), "off" | "none" | "0" | "false") {
            return true;
        }
    }
    false
}

/// Safely decodes raw PNG / WebP / JPEG bytes with decompression-bomb limits
/// and downscales very high-resolution screenshots to working preview bounds.
pub fn decode_preview_image(bytes: &[u8]) -> Option<DynamicImage> {
    if bytes.is_empty() || bytes.len() > MAX_PREVIEW_IMAGE_BYTES {
        return None;
    }
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_DECODE_DIMENSION);
    limits.max_image_height = Some(MAX_DECODE_DIMENSION);
    limits.max_alloc = Some(MAX_DECODE_ALLOC_BYTES);
    reader.limits(limits);

    let img = reader.decode().ok()?;
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 {
        return None;
    }
    if w > MAX_WORKING_WIDTH || h > MAX_WORKING_HEIGHT {
        Some(img.resize(MAX_WORKING_WIDTH, MAX_WORKING_HEIGHT, FilterType::Triangle))
    } else {
        Some(img)
    }
}

/// Computes a fast 128-bit content hash key for a raw preview image payload.
///
/// Keying the disk cache by raw source bytes guarantees automatic invalidation
/// whenever a theme's `previews/preview.png` or remote thumbnail changes.
fn preview_content_key(bytes: &[u8]) -> String {
    let mut h1: u64 = 0xcbf2_9ce4_8422_2325;
    let mut h2: u64 = 0x8422_2325_cbf2_9ce4;
    for (idx, &b) in bytes.iter().enumerate() {
        h1 ^= u64::from(b);
        h1 = h1.wrapping_mul(0x0000_0100_0000_01b3);
        h2 ^= u64::from(b).wrapping_add((idx as u64) & 0xff);
        h2 = h2.wrapping_mul(0x0000_0100_0000_01b3).rotate_left(7);
    }
    format!("{h1:016x}{h2:016x}-{:x}", bytes.len())
}

fn read_kimg_cache(path: &Path) -> Option<DynamicImage> {
    let data = std::fs::read(path).ok()?;
    if data.len() < 12 || &data[0..4] != DISK_CACHE_MAGIC {
        return None;
    }
    let w = u32::from_le_bytes(data[4..8].try_into().ok()?);
    let h = u32::from_le_bytes(data[8..12].try_into().ok()?);
    if w == 0 || h == 0 || w > MAX_WORKING_WIDTH || h > MAX_WORKING_HEIGHT {
        return None;
    }
    let expected = (w as usize).checked_mul(h as usize)?.checked_mul(3)?;
    if data.len() != 12 + expected {
        return None;
    }
    let rgb = RgbImage::from_raw(w, h, data[12..].to_vec())?;
    Some(DynamicImage::ImageRgb8(rgb))
}

fn write_kimg_cache(cache_dir: &Path, path: &Path, img: &DynamicImage) {
    if std::fs::create_dir_all(cache_dir).is_err() {
        return;
    }
    let rgb = img.to_rgb8();
    let (w, h) = rgb.dimensions();
    if w == 0 || h == 0 || w > MAX_WORKING_WIDTH || h > MAX_WORKING_HEIGHT {
        return;
    }
    let raw = rgb.as_raw();
    let mut out = Vec::with_capacity(12 + raw.len());
    out.extend_from_slice(DISK_CACHE_MAGIC);
    out.extend_from_slice(&w.to_le_bytes());
    out.extend_from_slice(&h.to_le_bytes());
    out.extend_from_slice(raw);

    let seq = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let tmp = cache_dir.join(format!(".tmp-{}-{seq}", std::process::id()));
    if std::fs::write(&tmp, &out).is_ok() {
        if std::fs::rename(&tmp, path).is_err() {
            let _ = std::fs::remove_file(&tmp);
        } else {
            prune_kimg_cache(cache_dir);
        }
    } else {
        let _ = std::fs::remove_file(&tmp);
    }
}

fn prune_kimg_cache(cache_dir: &Path) {
    let Ok(rd) = std::fs::read_dir(cache_dir) else {
        return;
    };
    let mut files: Vec<(PathBuf, u64, SystemTime)> = Vec::new();
    let mut total: u64 = 0;
    for entry in rd.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("kimg") {
            continue;
        }
        if let Ok(meta) = entry.metadata() {
            if meta.is_file() {
                let len = meta.len();
                let mtime = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
                total = total.saturating_add(len);
                files.push((path, len, mtime));
            }
        }
    }
    if total <= MAX_DISK_CACHE_BYTES {
        return;
    }
    files.sort_by_key(|(_, _, mtime)| *mtime);
    for (path, len, _) in files {
        if total <= MAX_DISK_CACHE_BYTES {
            break;
        }
        if std::fs::remove_file(&path).is_ok() {
            total = total.saturating_sub(len);
        }
    }
}

/// Decodes raw PNG / WebP / JPEG preview bytes using an optional on-disk
/// pre-decoded `.kimg` cache so subsequent launches skip PNG/WebP decompression
/// and downscaling completely (< 1ms hit).
pub fn decode_preview_image_cached(bytes: &[u8], cache_dir: Option<&Path>) -> Option<DynamicImage> {
    if bytes.is_empty() || bytes.len() > MAX_PREVIEW_IMAGE_BYTES {
        return None;
    }
    if let Some(dir) = cache_dir {
        let key = preview_content_key(bytes);
        let cache_path = dir.join(format!("{key}.kimg"));
        if let Some(hit) = read_kimg_cache(&cache_path) {
            return Some(hit);
        }
        let decoded = decode_preview_image(bytes)?;
        write_kimg_cache(dir, &cache_path, &decoded);
        return Some(decoded);
    }
    decode_preview_image(bytes)
}

/// Centers a fitted `inner` size inside `container`.
pub fn center_rect(container: Rect, inner_width: u16, inner_height: u16) -> Rect {
    let w = inner_width.min(container.width);
    let h = inner_height.min(container.height);
    let x = container.x + (container.width.saturating_sub(w)) / 2;
    let y = container.y + (container.height.saturating_sub(h)) / 2;
    Rect::new(x, y, w, h)
}

/// Clears any Kitty graphics placements on the terminal to prevent ghost pixels
/// when leaving the alternate screen completely.
pub fn clear_kitty_graphics<W: Write>(writer: &mut W, protocol: ProtocolType) {
    if protocol == ProtocolType::Kitty {
        let _ = writer.write_all(b"\x1b_Ga=d,d=A\x1b\\");
        let _ = writer.flush();
    }
}

/// Fixes `ratatui 0.30` `BufferDiff` width accounting and foreground SGR sync
/// for terminal graphics escape cells written by `ratatui-image` (Kitty,
/// iTerm2, Sixel).
///
/// Without `CellDiffOption::ForcedWidth(1)`, `ratatui-core`'s `BufferDiff`
/// measures the raw escape sequence string with `unicode_width`, causing it to
/// skip dozens of unrelated cells to the right of the image on the same rows.
/// Trailing `\x1b[39m` + `cell.fg = Color::Reset` ensures terminals where
/// `\x1b[s`/`\x1b[u` do not save SGR attributes (such as Ghostty) never leak
/// the Kitty image-ID foreground color into neighboring borders or text, while
/// deliberately **preserving `cell.bg`** so fractional-row transparent padding
/// inside Kitty images blends seamlessly into the active theme panel background
/// instead of flashing the terminal's underlying default background color.
pub fn sanitize_graphics_cells(buf: &mut Buffer, area: Rect) {
    let one = NonZeroU16::new(1).expect("1 is non-zero");
    for y in area.top()..area.bottom() {
        for x in area.left()..area.right() {
            let Some(cell) = buf.cell_mut((x, y)) else {
                continue;
            };
            if cell.symbol().contains('\x1b') {
                if !cell.symbol().ends_with("\x1b[39m") {
                    let mut patched = cell.symbol().to_string();
                    patched.push_str("\x1b[39m");
                    cell.set_symbol(&patched);
                }
                cell.fg = Color::Reset;
                cell.modifier = Modifier::empty();
                cell.set_diff_option(CellDiffOption::ForcedWidth(one));
            }
        }
    }
}

/// Which viewport slot is rendering the preview image.
///
/// Keeping separate [`StatefulProtocol`] instances for the side preview box
/// and the full-screen Lightbox prevents re-encoding and re-transmitting
/// Kitty/iTerm2/Sixel graphics whenever the user toggles `p` ↔ `Esc`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreviewSlot {
    Side,
    Lightbox,
}

/// Lookup status returned by [`PreviewImageManager::get_mut_for_slot`].
pub enum PreviewLookup<'a> {
    Ready(&'a mut StatefulProtocol),
    Loading,
    Unavailable,
}

struct ReadyPreview {
    image: DynamicImage,
    side: StatefulProtocol,
    lightbox: Option<StatefulProtocol>,
}

enum CacheEntry {
    Ready(Box<ReadyPreview>),
    Unavailable,
}

/// Asynchronous debounced preview image loader + dual-slot LRU cache for `kiseki pick`.
pub struct PreviewImageManager {
    picker: Picker,
    req_tx: Sender<PreviewImageSource>,
    resp_rx: Receiver<Option<DynamicImage>>,
    cache: HashMap<PreviewImageSource, CacheEntry>,
    lru: VecDeque<PreviewImageSource>,
    pending_debounce: Option<(PreviewImageSource, Instant)>,
    inflight: Option<PreviewImageSource>,
}

impl PreviewImageManager {
    pub fn new(picker: Picker, fetcher: PreviewImageFetcher) -> Self {
        Self::new_with_cache(picker, fetcher, None)
    }

    pub fn new_with_cache(
        picker: Picker,
        fetcher: PreviewImageFetcher,
        cache_dir: Option<PathBuf>,
    ) -> Self {
        let (req_tx, req_rx) = mpsc::channel();
        let (resp_tx, resp_rx) = mpsc::channel();

        std::thread::spawn(move || {
            while let Ok(source) = req_rx.recv() {
                let image = fetcher(&source)
                    .and_then(|bytes| decode_preview_image_cached(&bytes, cache_dir.as_deref()));
                if resp_tx.send(image).is_err() {
                    break;
                }
            }
        });

        Self {
            picker,
            req_tx,
            resp_rx,
            cache: HashMap::new(),
            lru: VecDeque::new(),
            pending_debounce: None,
            inflight: None,
        }
    }

    pub fn protocol_type(&self) -> ProtocolType {
        self.picker.protocol_type()
    }

    pub fn protocol_label(&self) -> &'static str {
        protocol_label(self.picker.protocol_type())
    }

    /// Requests that `source` be loaded (debounced to keep scrolling silky smooth).
    pub fn request(&mut self, source: PreviewImageSource) {
        if self.inflight.as_ref() == Some(&source) {
            self.pending_debounce = None;
            return;
        }
        if self.cache.contains_key(&source) {
            self.pending_debounce = None;
            self.touch_lru(&source);
            return;
        }
        if let Some((pending, _)) = &self.pending_debounce {
            if pending == &source {
                return;
            }
        }
        let delay = match &source {
            PreviewImageSource::LocalTheme(_) => Duration::from_millis(15),
            PreviewImageSource::GalleryThumb { .. } => Duration::from_millis(110),
        };
        self.pending_debounce = Some((source, Instant::now() + delay));
    }

    /// Quietly pre-warms a nearby local preview when the worker is otherwise idle.
    pub fn prefetch(&mut self, source: PreviewImageSource) {
        if self.has_pending_work() || self.cache.contains_key(&source) {
            return;
        }
        self.start_fetch(source);
    }

    fn start_fetch(&mut self, source: PreviewImageSource) {
        if self.req_tx.send(source.clone()).is_ok() {
            self.inflight = Some(source);
        } else {
            self.insert_entry(source, CacheEntry::Unavailable);
        }
    }

    /// Flushes any due debounced requests and harvests completed worker results.
    /// Returns `true` if cache state changed and the UI should redraw immediately.
    pub fn poll(&mut self) -> bool {
        let mut changed = false;

        if let Some(source) = self.inflight.take() {
            let image = match self.resp_rx.try_recv() {
                Ok(image) => image,
                Err(TryRecvError::Empty) => {
                    self.inflight = Some(source);
                    return false;
                }
                Err(TryRecvError::Disconnected) => None,
            };
            let entry = match image {
                Some(img) => {
                    let side = self.picker.new_resize_protocol(img.clone());
                    CacheEntry::Ready(Box::new(ReadyPreview {
                        image: img,
                        side,
                        lightbox: None,
                    }))
                }
                None => CacheEntry::Unavailable,
            };
            self.insert_entry(source, entry);
            changed = true;
        }

        if let Some((source, _)) = self
            .pending_debounce
            .take_if(|(_, deadline)| Instant::now() >= *deadline)
        {
            self.start_fetch(source);
            changed = true;
        }

        changed
    }

    /// True while a debounced or background image fetch is in progress.
    pub fn has_pending_work(&self) -> bool {
        self.inflight.is_some() || self.pending_debounce.is_some()
    }

    /// Looks up the side-panel rendering state for `source`.
    pub fn get_mut(&mut self, source: &PreviewImageSource) -> PreviewLookup<'_> {
        self.get_mut_for_slot(source, PreviewSlot::Side)
    }

    /// Looks up the rendering state for `source` in a specific viewport `slot`
    /// (`Side` or `Lightbox`).
    pub fn get_mut_for_slot(
        &mut self,
        source: &PreviewImageSource,
        slot: PreviewSlot,
    ) -> PreviewLookup<'_> {
        if self.inflight.as_ref() == Some(source)
            || self
                .pending_debounce
                .as_ref()
                .is_some_and(|(pending, _)| pending == source)
        {
            return PreviewLookup::Loading;
        }
        let picker = &self.picker;
        match self.cache.get_mut(source) {
            Some(CacheEntry::Ready(ready)) => match slot {
                PreviewSlot::Side => PreviewLookup::Ready(&mut ready.side),
                PreviewSlot::Lightbox => {
                    let proto = ready
                        .lightbox
                        .get_or_insert_with(|| picker.new_resize_protocol(ready.image.clone()));
                    PreviewLookup::Ready(proto)
                }
            },
            Some(CacheEntry::Unavailable) | None => PreviewLookup::Unavailable,
        }
    }

    fn insert_entry(&mut self, key: PreviewImageSource, entry: CacheEntry) {
        self.cache.insert(key.clone(), entry);
        self.touch_lru(&key);
        while self.lru.len() > MAX_CACHE_ENTRIES {
            if let Some(oldest) = self.lru.pop_front() {
                self.cache.remove(&oldest);
            }
        }
    }

    fn touch_lru(&mut self, key: &PreviewImageSource) {
        if let Some(pos) = self.lru.iter().position(|k| k == key) {
            self.lru.remove(pos);
        }
        self.lru.push_back(key.clone());
    }
}

/// Renders a theme preview screenshot inline to stdout for CLI commands
/// (`kiseki theme info` and `kiseki gallery info`).
///
/// Automatically uses Kitty Graphics, iTerm2 Inline, Sixel, or Unicode
/// Halfblocks, and safely no-ops when stdout is not a TTY or color/previews
/// are disabled. Returns the active protocol label when an image was rendered.
pub fn render_inline_preview_stdout(
    bytes: &[u8],
    max_cols: u16,
    max_rows: u16,
) -> Option<&'static str> {
    render_inline_preview_stdout_cached(bytes, max_cols, max_rows, None)
}

/// Same as [`render_inline_preview_stdout`] backed by the fast `.kimg` decoded
/// preview disk cache under `cache_dir`.
pub fn render_inline_preview_stdout_cached(
    bytes: &[u8],
    max_cols: u16,
    max_rows: u16,
    cache_dir: Option<&Path>,
) -> Option<&'static str> {
    if !io::stdout().is_terminal() || is_preview_disabled_by_env() {
        return None;
    }
    let color_mode = detect_color_mode();
    if color_mode == TuiColorMode::Plain {
        return None;
    }
    let img = decode_preview_image_cached(bytes, cache_dir)?;
    let (term_cols, term_rows) = crossterm::terminal::size().unwrap_or((80, 24));
    let avail_cols = term_cols.saturating_sub(4).min(max_cols);
    let avail_rows = term_rows.saturating_sub(6).min(max_rows);
    if avail_cols < 16 || avail_rows < 6 {
        return None;
    }

    // Interactive TTY (both stdin & stdout): use ratatui-image's protocol detection
    // and inline viewport so Kitty / iTerm2 / Sixel / Halfblocks all work seamlessly.
    if io::stdin().is_terminal() {
        let picker = detect_image_picker()?;
        let proto_type = picker.protocol_type();
        let label = protocol_label(proto_type);
        let target = Size::new(avail_cols, avail_rows);
        let proto = picker
            .new_protocol(img.clone(), target, Resize::Fit(Some(FilterType::Triangle)))
            .ok()?;
        let img_area = proto.size();
        if img_area.width == 0 || img_area.height == 0 {
            return None;
        }
        if render_protocol_inline_viewport(&proto, img_area).is_ok() {
            return Some(label);
        }
    }

    // Fallback when stdin is piped or inline viewport query failed:
    // emit clean indented Unicode Halfblocks directly with zero stdin reads.
    render_halfblocks_stdout(&img, avail_cols, avail_rows, color_mode).ok()?;
    Some("Halfblocks")
}

fn render_protocol_inline_viewport(
    proto: &ratatui_image::protocol::Protocol,
    img_area: Size,
) -> io::Result<()> {
    let backend = CrosstermBackend::new(io::stdout());
    let mut terminal = Terminal::with_options(
        backend,
        TerminalOptions {
            viewport: Viewport::Inline(img_area.height),
        },
    )?;
    let mut rendered_bottom = 0u16;
    terminal.draw(|frame| {
        let vp = frame.area();
        let indent = if vp.width > img_area.width + 2 { 2 } else { 0 };
        let draw_rect = Rect::new(
            vp.x + indent,
            vp.y,
            img_area.width.min(vp.width.saturating_sub(indent)),
            img_area.height.min(vp.height),
        );
        rendered_bottom = vp.bottom();
        frame.render_widget(Image::new(proto), draw_rect);
        sanitize_graphics_cells(frame.buffer_mut(), draw_rect);
    })?;
    let last_row = rendered_bottom.saturating_sub(1);
    execute!(terminal.backend_mut(), MoveTo(0, last_row), Show)?;
    let mut stdout = io::stdout();
    writeln!(stdout)?;
    stdout.flush()?;
    Ok(())
}

/// Direct stdout Halfblocks fallback (zero cursor queries, zero stdin reads).
fn render_halfblocks_stdout(
    img: &DynamicImage,
    max_cols: u16,
    max_rows: u16,
    color_mode: TuiColorMode,
) -> io::Result<()> {
    let target_px_w = u32::from(max_cols);
    let target_px_h = u32::from(max_rows) * 2;
    let resized = img
        .resize(target_px_w, target_px_h, FilterType::Triangle)
        .to_rgba8();
    let (w, h) = resized.dimensions();
    if w == 0 || h == 0 {
        return Ok(());
    }

    let mut out = io::BufWriter::new(io::stdout().lock());
    let mut y = 0u32;
    while y < h {
        write!(out, "  ")?;
        for x in 0..w {
            let top = resized.get_pixel(x, y);
            let bot = if y + 1 < h {
                *resized.get_pixel(x, y + 1)
            } else {
                *top
            };
            match color_mode {
                TuiColorMode::TrueColor => {
                    write!(
                        out,
                        "\x1b[38;2;{};{};{}m\x1b[48;2;{};{};{}m▀",
                        top[0], top[1], top[2], bot[0], bot[1], bot[2]
                    )?;
                }
                TuiColorMode::Ansi256 => {
                    let fg = rgb_to_ansi256(top[0], top[1], top[2]);
                    let bg = rgb_to_ansi256(bot[0], bot[1], bot[2]);
                    write!(out, "\x1b[38;5;{fg}m\x1b[48;5;{bg}m▀")?;
                }
                TuiColorMode::Plain => {}
            }
        }
        writeln!(out, "\x1b[0m")?;
        y += 2;
    }
    out.flush()
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageFormat, Rgba, RgbaImage};

    fn make_png(width: u32, height: u32) -> Vec<u8> {
        let img = RgbaImage::from_fn(width, height, |x, y| {
            Rgba([(x % 255) as u8, (y % 255) as u8, 200, 255])
        });
        let mut buf = Cursor::new(Vec::new());
        DynamicImage::ImageRgba8(img)
            .write_to(&mut buf, ImageFormat::Png)
            .unwrap();
        buf.into_inner()
    }

    #[test]
    fn decode_preview_image_handles_valid_and_invalid_inputs() {
        assert!(decode_preview_image(&[]).is_none());
        assert!(decode_preview_image(b"not an image").is_none());

        let small = make_png(64, 36);
        let decoded = decode_preview_image(&small).expect("valid png");
        assert_eq!(decoded.dimensions(), (64, 36));

        // High-res image is safely downscaled within working bounds.
        let large = make_png(1920, 1080);
        let scaled = decode_preview_image(&large).expect("valid 1080p png");
        assert!(scaled.width() <= MAX_WORKING_WIDTH);
        assert!(scaled.height() <= MAX_WORKING_HEIGHT);
    }

    #[test]
    fn center_rect_centers_inner_within_container() {
        let outer = Rect::new(10, 5, 40, 20);
        let centered = center_rect(outer, 20, 10);
        assert_eq!(centered, Rect::new(20, 10, 20, 10));
    }

    #[test]
    fn preview_manager_loads_and_caches_async_images() {
        let png = make_png(160, 90);
        let fetcher: PreviewImageFetcher = Arc::new(move |src| match src {
            PreviewImageSource::LocalTheme(id) if id == "yanami-anna" => Some(png.clone()),
            _ => None,
        });
        let mut mgr = PreviewImageManager::new(Picker::halfblocks(), fetcher);
        let key = PreviewImageSource::LocalTheme("yanami-anna".into());
        mgr.request(key.clone());

        let start = Instant::now();
        let mut ready = false;
        while start.elapsed() < Duration::from_secs(2) {
            mgr.poll();
            if matches!(mgr.get_mut(&key), PreviewLookup::Ready(_)) {
                ready = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(15));
        }
        assert!(ready, "expected preview image to become ready");

        let missing = PreviewImageSource::LocalTheme("missing".into());
        mgr.request(missing.clone());
        let start = Instant::now();
        let mut unavailable = false;
        while start.elapsed() < Duration::from_secs(2) {
            mgr.poll();
            if matches!(mgr.get_mut(&missing), PreviewLookup::Unavailable)
                && !mgr.has_pending_work()
            {
                unavailable = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(15));
        }
        assert!(unavailable, "missing image should settle to Unavailable");
    }

    #[test]
    fn preview_manager_coalesces_while_busy_and_returns_to_idle() {
        let barrier = Arc::new(std::sync::Barrier::new(2));
        let worker = barrier.clone();
        let first = PreviewImageSource::LocalTheme("first".into());
        let skipped = PreviewImageSource::LocalTheme("skipped".into());
        let latest = PreviewImageSource::LocalTheme("latest".into());
        let blocked = first.clone();
        let fetcher = Arc::new(move |source: &PreviewImageSource| {
            if source == &blocked {
                worker.wait();
            }
            None
        });
        let mut mgr = PreviewImageManager::new(Picker::halfblocks(), fetcher);
        mgr.prefetch(first);
        mgr.request(skipped.clone());
        mgr.pending_debounce.as_mut().unwrap().1 = Instant::now();
        assert!(!mgr.poll());
        mgr.request(latest.clone());
        assert!(matches!(mgr.get_mut(&skipped), PreviewLookup::Unavailable));
        assert!(matches!(mgr.get_mut(&latest), PreviewLookup::Loading));
        barrier.wait();
        let deadline = Instant::now() + Duration::from_secs(2);
        while mgr.has_pending_work() {
            assert!(Instant::now() < deadline, "preview manager did not settle");
            mgr.poll();
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(mgr.cache.contains_key(&latest));
        assert!(!mgr.cache.contains_key(&skipped));
    }

    #[test]
    fn sanitize_graphics_cells_prevents_buffer_diff_skipping_right_panel() {
        let full = Rect::new(0, 0, 90, 6);
        let prev = Buffer::empty(full);
        let mut next = Buffer::empty(full);

        // Simulate a Kitty unicode-placeholder row written by ratatui-image 10.x
        // at x=2..22 on y=2, with normal right-panel text starting at x=26.
        let panel_bg = Color::Rgb(14, 24, 34);
        let img_rect = Rect::new(2, 2, 20, 1);
        let fake_kitty = format!(
            "\x1b[s\x1b[38;2;12;34;56m\u{10EEEE}\u{305}\u{305}{}\x1b[u\x1b[19C\x1b[0B",
            "\u{10EEEE}".repeat(19)
        );
        next[(2, 2)].set_symbol(&fake_kitty).set_bg(panel_bg);
        for x in 3..22 {
            #[allow(deprecated)]
            next[(x, 2)].set_skip(true);
        }
        next.set_string(
            26,
            2,
            "▸ ○ nerv-eva [TERM] NERV UNIT-02",
            ratatui::style::Style::default(),
        );

        // Without sanitization, ratatui 0.30's BufferDiff skips past x=26!
        let unsanitized_xs: Vec<u16> = prev
            .diff(&next)
            .into_iter()
            .filter(|&(_, y, _)| y == 2)
            .map(|(x, _, _)| x)
            .collect();
        assert!(
            !unsanitized_xs.contains(&26),
            "expected unsanitized kitty cell to demonstrate BufferDiff skip bug"
        );

        // After sanitization, every right-panel cell at x>=26 is preserved in the diff,
        // and cell.bg stays matched to the panel background (preventing dark-bar flash).
        sanitize_graphics_cells(&mut next, img_rect);
        let sanitized_xs: Vec<u16> = prev
            .diff(&next)
            .into_iter()
            .filter(|&(_, y, _)| y == 2)
            .map(|(x, _, _)| x)
            .collect();
        assert!(sanitized_xs.contains(&2), "image cell must be emitted");
        assert!(
            sanitized_xs.contains(&26) && sanitized_xs.contains(&30) && sanitized_xs.contains(&40),
            "right-panel text cells must not be skipped: {sanitized_xs:?}"
        );
        assert!(next[(2, 2)].symbol().ends_with("\x1b[39m"));
        assert_eq!(next[(2, 2)].fg, Color::Reset);
        assert_eq!(next[(2, 2)].bg, panel_bg);
    }

    #[test]
    fn decoded_preview_disk_cache_roundtrips_and_invalidates_on_change() {
        let dir = tempfile::tempdir().unwrap();
        let png1 = make_png(320, 180);
        let png2 = make_png(240, 135);

        let img1 = decode_preview_image_cached(&png1, Some(dir.path())).expect("first decode");
        assert_eq!(img1.dimensions(), (320, 180));
        let kimg_files: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .flatten()
            .filter(|e| e.path().extension().and_then(|s| s.to_str()) == Some("kimg"))
            .collect();
        assert_eq!(kimg_files.len(), 1, "expected 1 cached .kimg file");

        // Second load hits fast .kimg cache and matches dimensions.
        let hit = decode_preview_image_cached(&png1, Some(dir.path())).expect("cache hit");
        assert_eq!(hit.dimensions(), (320, 180));

        // Different source bytes produce a distinct cache key (zero stale hits).
        let img2 = decode_preview_image_cached(&png2, Some(dir.path())).expect("second decode");
        assert_eq!(img2.dimensions(), (240, 135));
    }
}
