//! `Image(src, alt, aspectRatio?, radius?, fit?)` drawn with Cairo, and the safe native
//! placeholders for the web-only `YouTube` and `HtmlView`.
//!
//! Images load only through an explicit [`ImagePolicy`]: `data:` URIs always (inline bytes,
//! as upstream), files under the host's asset directory when one is set, and `http(s)` only
//! through a fetcher the host supplies (the SDK has no network client). Every source is held
//! to byte, pixel and time limits; anything else shows the empty photo placeholder, with
//! `alt` as the accessible label either way.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use gtk::gdk_pixbuf::{Pixbuf, PixbufLoader};
use gtk::glib;
use gtk::prelude::*;

use super::area::{DataArea, follow_width};
use super::icon;
use super::paint::{Palette, rounded_rect, set_source};
use crate::node::RenderNode;
use crate::registry::{ComponentFactory, NodeContext, UpdateOutcome};

/// Completes a host fetch with the bytes of the image or an error message.
pub type ImageFetchDone = Box<dyn FnOnce(Result<Vec<u8>, String>)>;

type Fetcher = Rc<dyn Fn(&str, ImageFetchDone)>;

/// Where `Image` may load from, and how much it may load.
///
/// ```no_run
/// use openui_gtk::{ImageFactory, ImagePolicy, Library, OpenUiView, ViewOptions};
/// # gtk::init().unwrap();
/// let view = OpenUiView::new(Library::intelligent_ui(), ViewOptions::default());
/// let policy = ImagePolicy::default().with_asset_dir("/usr/share/my-app/images");
/// view.register_component("Image", ImageFactory::new(policy)).unwrap();
/// ```
#[derive(Clone)]
pub struct ImagePolicy {
    asset_dir: Option<PathBuf>,
    fetcher: Option<Fetcher>,
    max_bytes: usize,
    max_pixels: u64,
    timeout: Duration,
    /// Host fetches in flight at once (shared by every image of this policy).
    gate: Rc<FetchGate>,
}

/// At most `max` host fetches at once; the rest wait in order (M5 network concurrency).
struct FetchGate {
    max: Cell<usize>,
    running: Cell<usize>,
    queue: RefCell<std::collections::VecDeque<Box<dyn FnOnce()>>>,
}

impl FetchGate {
    fn new(max: usize) -> Rc<Self> {
        Rc::new(Self { max: Cell::new(max), running: Cell::new(0), queue: RefCell::default() })
    }

    /// Runs `start` now when a slot is free, else when one frees up.
    fn run(&self, start: Box<dyn FnOnce()>) {
        if self.running.get() < self.max.get().max(1) {
            self.running.set(self.running.get() + 1);
            start();
        } else {
            self.queue.borrow_mut().push_back(start);
        }
    }

    /// A fetch ended (answer or timeout): the next one starts.
    fn release(&self) {
        let next = self.queue.borrow_mut().pop_front();
        match next {
            Some(start) => start(),
            None => self.running.set(self.running.get().saturating_sub(1)),
        }
    }
}

impl Default for ImagePolicy {
    /// `data:` URIs only; 8 MiB, 24 megapixels, 10 s, 4 host fetches at once.
    fn default() -> Self {
        Self {
            asset_dir: None,
            fetcher: None,
            max_bytes: 8 << 20,
            max_pixels: 24_000_000,
            timeout: Duration::from_secs(10),
            gate: FetchGate::new(4),
        }
    }
}

impl ImagePolicy {
    /// Allows relative paths (and `file:` URLs) that stay inside `dir` after resolving
    /// symlinks and `..`.
    pub fn with_asset_dir(mut self, dir: impl Into<PathBuf>) -> Self {
        self.asset_dir = Some(dir.into());
        self
    }

    /// Allows `http(s)` sources, fetched by `fetch(url, done)`; call `done` once with the
    /// bytes (on the GTK main thread). Without a fetcher web URLs show the placeholder.
    pub fn with_http_fetcher(mut self, fetch: impl Fn(&str, ImageFetchDone) + 'static) -> Self {
        self.fetcher = Some(Rc::new(fetch));
        self
    }

    /// Largest encoded image accepted, in bytes.
    pub fn with_max_bytes(mut self, bytes: usize) -> Self {
        self.max_bytes = bytes;
        self
    }

    /// Largest decoded image accepted, in pixels (width × height), checked before decoding.
    pub fn with_max_pixels(mut self, pixels: u64) -> Self {
        self.max_pixels = pixels;
        self
    }

    /// How long a host fetch may take before the placeholder stays.
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    /// At most `n` host fetches in flight at once for images under this policy (default 4);
    /// the others wait in order. Their time limit starts when they start.
    pub fn with_max_concurrent_fetches(mut self, n: usize) -> Self {
        self.gate = FetchGate::new(n);
        self
    }

    /// Host fetches running now (tests and inspectors).
    pub fn fetches_in_flight(&self) -> usize {
        self.gate.running.get()
    }
}

/// Where a `src` points, after the policy.
#[derive(Debug, PartialEq)]
pub enum Source {
    Data(Vec<u8>),
    File(PathBuf),
    Web(String),
    /// Not loadable, with the reason (shown in the tooltip).
    Rejected(&'static str),
}

/// Classifies `src` under `policy` (no I/O except resolving asset paths).
pub fn classify(src: &str, policy: &ImagePolicy) -> Source {
    let src = src.trim();
    if src.is_empty() {
        return Source::Rejected("no source");
    }
    let lower = src.get(..8).unwrap_or(src).to_ascii_lowercase();
    if lower.starts_with("data:") {
        return match decode_data_uri(src) {
            Some(b) if b.len() > policy.max_bytes => Source::Rejected("image is too large"),
            Some(b) => Source::Data(b),
            None => Source::Rejected("unreadable data: URI"),
        };
    }
    if lower.starts_with("http://") || lower.starts_with("https://") {
        return if policy.fetcher.is_some() {
            Source::Web(src.to_string())
        } else {
            Source::Rejected("web images are off")
        };
    }
    let path = if lower.starts_with("file:") {
        match glib::filename_from_uri(src) {
            Ok((p, _)) => p,
            Err(_) => return Source::Rejected("bad file URL"),
        }
    } else if src.contains(':') && !Path::new(src).is_absolute() {
        return Source::Rejected("unsupported scheme");
    } else {
        PathBuf::from(src)
    };
    let Some(dir) = &policy.asset_dir else { return Source::Rejected("local files are off") };
    match confine(dir, &path) {
        Some(p) => Source::File(p),
        None => Source::Rejected("outside the asset directory"),
    }
}

/// `path` resolved inside `dir`, or `None` when it escapes (or does not exist).
fn confine(dir: &Path, path: &Path) -> Option<PathBuf> {
    let root = dir.canonicalize().ok()?;
    let joined = if path.is_absolute() { path.to_path_buf() } else { root.join(path) };
    let real = joined.canonicalize().ok()?;
    (real.starts_with(&root) && real.is_file()).then_some(real)
}

fn decode_data_uri(src: &str) -> Option<Vec<u8>> {
    let (head, data) = src.split_once(',')?;
    let head = head.to_ascii_lowercase();
    if !head.starts_with("data:image/") {
        return None;
    }
    if head.ends_with(";base64") {
        let clean: String = data.chars().filter(|c| !c.is_whitespace()).collect();
        let bytes = glib::base64_decode(&clean);
        (!bytes.is_empty()).then_some(bytes)
    } else {
        glib::Uri::unescape_bytes(data, None).ok().map(|b| b.to_vec())
    }
}

/// Decodes `bytes`, refusing images over `max_pixels` before any pixel is allocated.
pub fn decode(bytes: &[u8], max_pixels: u64) -> Result<Pixbuf, String> {
    let loader = PixbufLoader::new();
    let too_big = Rc::new(Cell::new(false));
    let flag = too_big.clone();
    loader.connect_size_prepared(move |l, w, h| {
        if w <= 0 || h <= 0 || (w as u64) * (h as u64) > max_pixels {
            flag.set(true);
            // A 0×0 size makes the format loaders stop before they allocate the image. (A 1×1
            // size is not enough: the PNG loader allocates the full image and scales after,
            // which a 60000×60000 header turned into an out-of-memory kill; M5.)
            l.set_size(0, 0);
        }
    });
    // Small writes, so nothing after an oversized header is even looked at.
    let mut wrote = Ok(());
    for piece in bytes.chunks(16 << 10) {
        wrote = loader.write(piece);
        if wrote.is_err() || too_big.get() {
            break;
        }
    }
    let closed = loader.close();
    if too_big.get() {
        return Err("image has too many pixels".into());
    }
    wrote.and(closed).map_err(|e| e.to_string())?;
    loader.pixbuf().ok_or_else(|| "not an image".into())
}

const CACHE_MAX: usize = 48;

thread_local! {
    /// Decoded images with their encoded size, by resolved source (`data:` text, canonical
    /// file path, or URL), so re-renders and repeated photos decode once. Shared by all views:
    /// an entry is only used after the asking view's own policy accepted the source and only
    /// within its byte and pixel limits (M5: no cross-view policy bypass).
    static CACHE: RefCell<HashMap<String, (Pixbuf, usize)>> = RefCell::new(HashMap::new());
}

fn cache_key(source: &Source, src: &str) -> Option<String> {
    match source {
        Source::Data(_) => Some(format!("data|{src}")),
        Source::File(p) => Some(format!("file|{}", p.display())),
        Source::Web(u) => Some(format!("web|{u}")),
        Source::Rejected(_) => None,
    }
}

fn cache_get(key: &str, policy: &ImagePolicy) -> Option<Pixbuf> {
    let (pb, bytes) = CACHE.with(|c| c.borrow().get(key).cloned())?;
    let pixels = pb.width() as u64 * pb.height() as u64;
    (bytes <= policy.max_bytes && pixels <= policy.max_pixels).then_some(pb)
}

fn cache_put(key: &str, pb: &Pixbuf, bytes: usize) {
    CACHE.with(|c| {
        let mut c = c.borrow_mut();
        if c.len() >= CACHE_MAX {
            // ponytail: drops everything at the cap; an LRU if hosts show many images.
            c.clear();
        }
        c.insert(key.to_string(), (pb.clone(), bytes));
    });
}

/// What the photo shows.
#[derive(Clone, Debug, PartialEq)]
pub enum Phase {
    Empty(String),
    Loading,
    Loaded,
}

pub struct ImageState {
    pub src: RefCell<String>,
    pub pixbuf: RefCell<Option<Pixbuf>>,
    pub phase: RefCell<Phase>,
    pub ratio: Cell<f64>,
    pub radius: Cell<f64>,
    pub contain: Cell<bool>,
    /// Bumped per load so late answers for an old `src` are dropped.
    generation: Cell<u64>,
    /// Frame time (µs) of the shimmer while loading; `None` draws it at rest (no animations).
    pub(super) shimmer_at: Cell<Option<i64>>,
}

/// One sweep of the loading shimmer (upstream: 1.4s linear, infinite).
const SHIMMER_US: i64 = 1_400_000;

/// Animates the shimmer while the photo loads (upstream `::before` on a loading photo);
/// stops on its own once the phase changes. Reduced motion (GTK animations off): a still band.
fn start_shimmer(area: &DataArea, st: &Rc<ImageState>) {
    st.shimmer_at.set(None);
    if !area.settings().is_gtk_enable_animations() {
        return;
    }
    let weak = Rc::downgrade(st);
    area.add_tick_callback(move |a, clock| {
        let Some(st) = weak.upgrade() else { return glib::ControlFlow::Break };
        if *st.phase.borrow() != Phase::Loading {
            st.shimmer_at.set(None);
            return glib::ControlFlow::Break;
        }
        st.shimmer_at.set(Some(clock.frame_time()));
        a.queue_draw();
        glib::ControlFlow::Continue
    });
}

/// The shimmer band's center as a fraction of the width: from 1.2 to -0.2 per sweep, right to
/// left like upstream's `background-position: 120% -> -120%`; at rest, the middle.
pub fn shimmer_center(frame_us: Option<i64>) -> f64 {
    match frame_us {
        Some(t) => 1.2 - 1.4 * (t.rem_euclid(SHIMMER_US) as f64 / SHIMMER_US as f64),
        None => 0.5,
    }
}

/// Upstream rule: 0.2 < ratio < 5, else 1.5.
pub fn aspect_ratio(v: Option<f64>) -> f64 {
    match v {
        Some(r) if r.is_finite() && r > 0.2 && r < 5.0 => r,
        _ => 1.5,
    }
}

/// Radius tokens in px (upstream tokens), px numbers, default "lg".
pub fn radius_px(node: &RenderNode) -> f64 {
    match node.prop("radius") {
        None => 12.0,
        Some(v) => match (v.as_str(), v.as_f64()) {
            (Some("sm"), _) => 6.0,
            (Some("md"), _) => 10.0,
            (Some("lg"), _) => 12.0,
            (Some("xl"), _) => 14.0,
            (Some("full"), _) => 999.0,
            (_, Some(px)) if px.is_finite() && px >= 0.0 => px.min(999.0),
            _ => 12.0,
        },
    }
}

/// A decoded image with the size of its encoded bytes (for the cache's limit check).
type Loaded = Result<(Pixbuf, usize), String>;

fn decode_sized(bytes: &[u8], max_pixels: u64) -> Loaded {
    decode(bytes, max_pixels).map(|pb| (pb, bytes.len()))
}

fn finish(area: &glib::WeakRef<DataArea>, st: &ImageState, key: Option<&str>, generation: u64, result: Loaded) {
    if st.generation.get() != generation {
        return;
    }
    match result {
        Ok((pb, bytes)) => {
            if let Some(key) = key {
                cache_put(key, &pb, bytes);
            }
            *st.pixbuf.borrow_mut() = Some(pb);
            *st.phase.borrow_mut() = Phase::Loaded;
        }
        Err(e) => {
            *st.pixbuf.borrow_mut() = None;
            *st.phase.borrow_mut() = Phase::Empty(e);
        }
    }
    if let Some(a) = area.upgrade() {
        refresh_tooltip(&a, st);
        a.queue_draw();
    }
}

fn refresh_tooltip(area: &DataArea, st: &ImageState) {
    let tip = match &*st.phase.borrow() {
        Phase::Empty(reason) if !st.src.borrow().trim().is_empty() => Some(format!("Image not shown: {reason}")),
        _ => None,
    };
    area.set_tooltip_text(tip.as_deref());
}

fn load(area: &DataArea, st: &Rc<ImageState>, policy: &ImagePolicy) {
    let src = st.src.borrow().clone();
    let generation = st.generation.get() + 1;
    st.generation.set(generation);
    let weak = area.downgrade();
    // The policy decides first; the shared cache only saves decoding work afterwards.
    let source = classify(&src, policy);
    let key = cache_key(&source, &src);
    if let Some(pb) = key.as_deref().and_then(|k| cache_get(k, policy)) {
        finish(&weak, st, None, generation, Ok((pb, 0)));
        return;
    }
    let key = key.as_deref();
    match source {
        Source::Rejected(why) => finish(&weak, st, None, generation, Err(why.into())),
        Source::Data(bytes) => finish(&weak, st, key, generation, decode_sized(&bytes, policy.max_pixels)),
        Source::File(path) => {
            let result = match std::fs::metadata(&path) {
                Ok(m) if m.len() as usize > policy.max_bytes => Err("image is too large".into()),
                Ok(_) => {
                    std::fs::read(&path).map_err(|e| e.to_string()).and_then(|b| decode_sized(&b, policy.max_pixels))
                }
                Err(e) => Err(e.to_string()),
            };
            finish(&weak, st, key, generation, result);
        }
        Source::Web(url) => {
            *st.phase.borrow_mut() = Phase::Loading;
            *st.pixbuf.borrow_mut() = None;
            start_shimmer(area, st);
            let Some(fetch) = policy.fetcher.clone() else { return };
            let (timeout, max_bytes, max_pixels) = (policy.timeout, policy.max_bytes, policy.max_pixels);
            let gate = policy.gate.clone();
            let (st, key) = (st.clone(), key.map(str::to_string));
            policy.gate.run(Box::new(move || {
                // The image may have changed source while this fetch waited for a slot.
                if st.generation.get() != generation || weak.upgrade().is_none() {
                    gate.release();
                    return;
                }
                let done_once = Rc::new(Cell::new(false));
                // Time limit: after it, the answer is ignored and the placeholder stays.
                {
                    let (weak, st, done_once, gate) = (weak.clone(), st.clone(), done_once.clone(), gate.clone());
                    glib::timeout_add_local_once(timeout, move || {
                        if !done_once.replace(true) {
                            gate.release();
                            finish(&weak, &st, None, generation, Err("timed out".into()));
                        }
                    });
                }
                let done: ImageFetchDone = Box::new(move |result| {
                    if done_once.replace(true) {
                        return;
                    }
                    gate.release();
                    let result = result.and_then(|b| {
                        if b.len() > max_bytes {
                            Err("image is too large".into())
                        } else {
                            decode_sized(&b, max_pixels)
                        }
                    });
                    finish(&weak, &st, key.as_deref(), generation, result);
                });
                fetch(&url, done);
            }));
        }
    }
}

pub(super) fn paint(area: &DataArea, cr: &gtk::cairo::Context, w: f64, h: f64, st: &ImageState) {
    let pal = Palette::of(area);
    let r = st.radius.get().min(w / 2.0).min(h / 2.0);
    rounded_rect(cr, 0.0, 0.0, w, h, r);
    cr.clip();
    set_source(cr, &pal.ink_alpha(0.045), 1.0);
    let _ = cr.paint();
    match (&*st.phase.borrow(), &*st.pixbuf.borrow()) {
        (Phase::Loaded, Some(pb)) => {
            let (iw, ih) = (pb.width() as f64, pb.height() as f64);
            let scale = if st.contain.get() { (w / iw).min(h / ih) } else { (w / iw).max(h / ih) };
            let (dw, dh) = (iw * scale, ih * scale);
            cr.translate((w - dw) / 2.0, (h - dh) / 2.0);
            cr.scale(scale, scale);
            cr.set_source_pixbuf(pb, 0.0, 0.0);
            cr.source().set_filter(gtk::cairo::Filter::Good);
            let _ = cr.paint();
        }
        (Phase::Loading, _) => {
            // A soft canvas-colored band sweeping across (upstream: 55% canvas at its middle).
            let x = shimmer_center(st.shimmer_at.get()) * w;
            let band = w * 0.45;
            let g = gtk::cairo::LinearGradient::new(x - band, 0.0, x + band, h * 0.18);
            let c = pal.canvas();
            let (r, gr, b) = (c.red() as f64, c.green() as f64, c.blue() as f64);
            g.add_color_stop_rgba(0.0, r, gr, b, 0.0);
            g.add_color_stop_rgba(0.5, r, gr, b, 0.55);
            g.add_color_stop_rgba(1.0, r, gr, b, 0.0);
            let _ = cr.set_source(&g);
            let _ = cr.paint();
        }
        _ => {
            let size = (w.min(h) * 0.22).clamp(20.0, 44.0);
            icon::draw(cr, "image", (w - size) / 2.0, (h - size) / 2.0, size, &pal.ink_alpha(0.22), 1.5);
        }
    }
}

fn apply(area: &DataArea, st: &Rc<ImageState>, node: &RenderNode, policy: &ImagePolicy) {
    let alt = node.prop("alt").and_then(|v| v.to_display_text()).unwrap_or_default();
    area.update_property(&[gtk::accessible::Property::Label(alt.trim())]);
    st.ratio.set(aspect_ratio(node.f64_prop("aspectRatio")));
    st.radius.set(radius_px(node));
    st.contain.set(node.str_prop("fit") == Some("contain"));
    let w = area.width();
    if w > 0 {
        area.set_content_height((w as f64 / st.ratio.get()).round().max(1.0) as i32);
    }
    let src = node.str_prop("src").unwrap_or("").to_string();
    if *st.src.borrow() != src || st.generation.get() == 0 {
        *st.src.borrow_mut() = src;
        load(area, st, policy);
    }
    refresh_tooltip(area, st);
    area.queue_draw();
}

/// `Image` factory with a host [`ImagePolicy`]. The built-in registration uses
/// `ImagePolicy::default()` (data: URIs only); register your own to allow more.
pub struct ImageFactory {
    policy: ImagePolicy,
}

impl ImageFactory {
    pub fn new(policy: ImagePolicy) -> Self {
        Self { policy }
    }
}

impl ComponentFactory for ImageFactory {
    fn create(&self, node: &RenderNode, _ctx: &NodeContext) -> gtk::Widget {
        let area = DataArea::new(gtk::AccessibleRole::Img);
        area.add_css_class("openui-image");
        area.set_hexpand(true);
        // Keep the ratio in a row of taller siblings.
        area.set_valign(gtk::Align::Start);
        let st = Rc::new(ImageState {
            src: RefCell::new(String::new()),
            pixbuf: RefCell::new(None),
            phase: RefCell::new(Phase::Empty("no source".into())),
            ratio: Cell::new(1.5),
            radius: Cell::new(12.0),
            contain: Cell::new(false),
            generation: Cell::new(0),
            shimmer_at: Cell::new(None),
        });
        area.set_state(st.clone());
        let weak = Rc::downgrade(&st);
        area.set_draw_func(move |a, cr, w, h| {
            if let (Some(st), Some(a)) = (weak.upgrade(), a.downcast_ref::<DataArea>()) {
                paint(a, cr, w as f64, h as f64, &st);
            }
        });
        let weak = Rc::downgrade(&st);
        follow_width(&area, move |w| weak.upgrade().map_or(1, |st| (w as f64 / st.ratio.get()).round() as i32));
        area.set_content_height(160);
        apply(&area, &st, node, &self.policy);
        area.upcast()
    }

    fn update(&self, widget: &gtk::Widget, _old: &RenderNode, new: &RenderNode, _ctx: &NodeContext) -> UpdateOutcome {
        let Some(area) = widget.downcast_ref::<DataArea>() else { return UpdateOutcome::Replace };
        let Some(st) = area.state::<ImageState>() else { return UpdateOutcome::Replace };
        apply(area, &st, new, &self.policy);
        UpdateOutcome::Updated
    }

    fn dispose(&self, widget: &gtk::Widget, _ctx: &NodeContext) {
        // A pending fetch or timeout finds a newer generation and does nothing.
        if let Some(st) = DataArea::state_of::<ImageState>(widget) {
            st.generation.set(st.generation.get() + 1);
        }
    }
}

/// Test hook view of an image: (phase, decoded size, aspect ratio).
pub type ImageInfo = (Phase, Option<(i32, i32)>, f64);

/// Test hook: see [`ImageInfo`].
pub fn info(widget: &gtk::Widget) -> Option<ImageInfo> {
    let st = DataArea::state_of::<ImageState>(widget)?;
    let size = st.pixbuf.borrow().as_ref().map(|p| (p.width(), p.height()));
    let phase = st.phase.borrow().clone();
    Some((phase, size, st.ratio.get()))
}

// ------------------------------------------------------------ web-only placeholders

/// The 11-character id of a YouTube video id or URL.
pub fn youtube_id(v: &str) -> Option<String> {
    let v = v.trim();
    let ok = |s: &str| s.len() == 11 && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    if ok(v) {
        return Some(v.to_string());
    }
    let uri = glib::Uri::parse(v, glib::UriFlags::NONE).ok()?;
    let host = uri.host()?.to_ascii_lowercase();
    let path = uri.path();
    let id = if host == "youtu.be" {
        path.trim_start_matches('/').split('/').next().map(str::to_string)
    } else if host == "youtube.com"
        || host.ends_with(".youtube.com")
        || host == "youtube-nocookie.com"
        || host.ends_with(".youtube-nocookie.com")
    {
        if path == "/watch" {
            uri.query().and_then(|q| q.split('&').find_map(|kv| kv.strip_prefix("v=")).map(str::to_string))
        } else {
            let mut parts = path.trim_start_matches('/').split('/');
            match parts.next() {
                Some("embed" | "shorts" | "live" | "v") => parts.next().map(str::to_string),
                _ => None,
            }
        }
    } else {
        None
    };
    id.filter(|s| ok(s))
}

/// `YouTube(video, title?)` and `HtmlView(html, height?, title?)`: embedded web content is out
/// of scope for a native renderer (no WebView), so both show a card that says so. A valid
/// YouTube video gets a button that asks the host to open it (`open_url`).
pub struct EmbedPlaceholder {
    pub youtube: bool,
}

fn embed_apply(card: &gtk::Box, node: &RenderNode, youtube: bool) {
    let title = node.prop("title").and_then(|v| v.to_display_text()).filter(|t| !t.trim().is_empty());
    let id = if youtube { node.str_prop("video").and_then(youtube_id) } else { None };
    let heading = title.unwrap_or_else(|| if youtube { "YouTube video".into() } else { "Interactive page".into() });
    let note = if youtube {
        if id.is_some() { "Video playback is not embedded in this app." } else { "This video link is not valid." }
    } else {
        "Interactive HTML is not shown in this native app."
    };
    let mut c = card.first_child();
    let mut labels = Vec::new();
    while let Some(w) = c {
        c = w.next_sibling();
        labels.push(w);
    }
    if let Some(l) = labels.get(1).and_then(|w| w.first_child()).and_downcast::<gtk::Label>() {
        l.set_text(&heading);
    }
    if let Some(l) = labels.get(1).and_then(|w| w.last_child()).and_downcast::<gtk::Label>() {
        l.set_text(note);
    }
    if let Some(b) = labels.get(2) {
        b.set_visible(id.is_some());
        b.set_widget_name(&id.map(|i| format!("https://www.youtube.com/watch?v={i}")).unwrap_or_default());
    }
}

impl ComponentFactory for EmbedPlaceholder {
    fn create(&self, node: &RenderNode, ctx: &NodeContext) -> gtk::Widget {
        let card = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        card.add_css_class("openui-embed");
        let glyph = gtk::DrawingArea::new();
        glyph.set_content_width(28);
        glyph.set_content_height(28);
        glyph.set_valign(gtk::Align::Center);
        let name = if self.youtube { "youtube" } else { "code-xml" };
        glyph.set_draw_func(move |a, cr, w, _| {
            let pal = Palette::of(a);
            icon::draw(cr, name, 0.0, 0.0, w as f64, &pal.muted(), 1.75);
        });
        let text = gtk::Box::new(gtk::Orientation::Vertical, 2);
        text.set_hexpand(true);
        let title = gtk::Label::new(None);
        title.set_xalign(0.0);
        title.set_wrap(true);
        title.add_css_class("openui-embed-title");
        let note = gtk::Label::new(None);
        note.set_xalign(0.0);
        note.set_wrap(true);
        note.add_css_class("openui-embed-note");
        text.append(&title);
        text.append(&note);
        card.append(&glyph);
        card.append(&text);
        if self.youtube {
            let open = gtk::Button::with_label("Open video");
            open.set_valign(gtk::Align::Center);
            let handle = ctx.handle().clone();
            open.connect_clicked(move |b| {
                let url = b.widget_name();
                if url.starts_with("https://www.youtube.com/") {
                    handle.open_url(&url);
                }
            });
            card.append(&open);
        }
        embed_apply(&card, node, self.youtube);
        card.upcast()
    }

    fn update(&self, widget: &gtk::Widget, _old: &RenderNode, new: &RenderNode, _ctx: &NodeContext) -> UpdateOutcome {
        let Some(card) = widget.downcast_ref::<gtk::Box>() else { return UpdateOutcome::Replace };
        embed_apply(card, new, self.youtube);
        UpdateOutcome::Updated
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sources_follow_the_policy() {
        let p = ImagePolicy::default();
        assert!(
            matches!(classify("data:image/png;base64,iVBORw0KGgo=", &p), Source::Data(b) if b.starts_with(b"\x89PNG"))
        );
        assert_eq!(classify("data:text/html,<b>x</b>", &p), Source::Rejected("unreadable data: URI"));
        assert_eq!(classify("https://example.com/a.png", &p), Source::Rejected("web images are off"));
        assert_eq!(classify("javascript:alert(1)", &p), Source::Rejected("unsupported scheme"));
        assert_eq!(classify("photo.png", &p), Source::Rejected("local files are off"));
        assert_eq!(classify("  ", &p), Source::Rejected("no source"));
        let web = ImagePolicy::default().with_http_fetcher(|_, _| {});
        assert_eq!(classify("https://example.com/a.png", &web), Source::Web("https://example.com/a.png".into()));
        let tiny = ImagePolicy::default().with_max_bytes(4);
        assert_eq!(classify("data:image/png;base64,iVBORw0KGgo=", &tiny), Source::Rejected("image is too large"));
    }

    #[test]
    fn asset_paths_stay_inside_the_directory() {
        let dir = std::env::temp_dir().join(format!("openui-img-test-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("sub/a.png"), b"x").unwrap();
        std::fs::write(dir.with_extension("secret"), b"x").unwrap();
        let p = ImagePolicy::default().with_asset_dir(&dir);
        assert!(matches!(classify("sub/a.png", &p), Source::File(_)));
        assert_eq!(classify("../openui-img-test.secret", &p), Source::Rejected("outside the asset directory"));
        assert_eq!(classify("/etc/passwd", &p), Source::Rejected("outside the asset directory"));
        assert_eq!(classify("missing.png", &p), Source::Rejected("outside the asset directory"));
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_file(dir.with_extension("secret"));
    }

    #[test]
    fn ratio_and_youtube_ids() {
        assert_eq!(aspect_ratio(Some(2.0)), 2.0);
        assert_eq!(aspect_ratio(Some(5.0)), 1.5);
        assert_eq!(aspect_ratio(Some(0.1)), 1.5);
        assert_eq!(aspect_ratio(None), 1.5);
        assert_eq!(youtube_id("dQw4w9WgXcQ").as_deref(), Some("dQw4w9WgXcQ"));
        assert_eq!(youtube_id("https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=3").as_deref(), Some("dQw4w9WgXcQ"));
        assert_eq!(youtube_id("https://youtu.be/dQw4w9WgXcQ").as_deref(), Some("dQw4w9WgXcQ"));
        assert_eq!(youtube_id("https://www.youtube.com/embed/dQw4w9WgXcQ").as_deref(), Some("dQw4w9WgXcQ"));
        assert_eq!(youtube_id("https://evil.example/watch?v=dQw4w9WgXcQ"), None);
        assert_eq!(youtube_id("not a video"), None);
    }
}
