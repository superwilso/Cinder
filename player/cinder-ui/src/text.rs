//! Text engine: fontdue rasteriser (theme faces: ab_glyph) + bundled OFL fonts (Hanken Grotesk sans,
//! JetBrains Mono mono). embedded-graphics' built-in fonts are bitmap-only, so
//! we rasterise glyph coverage with fontdue and alpha-blend onto the Canvas.
//! `tracking` is letter-spacing in em (multiplied by px size), per the design.

use crate::canvas::Canvas;
use crate::i18n::Language;
use ab_glyph::{Font as _, ScaleFont as _};
use embedded_graphics::pixelcolor::Rgb888;
use fontdue::{Font, FontSettings, Metrics, OutlineBounds};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::LazyLock;

mod ink;
#[cfg(feature = "scripts")]
mod scripts;
#[cfg(feature = "scripts")]
mod shape;
#[cfg(feature = "scripts")]
mod shape_lib;
mod theme_fonts;
mod user_font;
pub(crate) use theme_fonts::{index as theme_font, missing as theme_font_missing};
pub use user_font::USER_FONT_MAX;

/// `Family::Theme`'s slot for the theme's own font file (`type.font.file`), past the six faces.
pub(crate) const FILE_FACE: u8 = 6;

// ── UI text scale (Settings ▸ UI scale) ─────────────────────────────────────────────────────
// One global multiplier applied to every `TextStyle::size`, by BOTH `measure` and `draw`. Doing
// it here (rather than scaling the call sites) is what keeps truncation, centring and
// right-alignment exact at any scale: the two functions can never disagree about a glyph's width.
// Row heights and hit-test geometry are deliberately NOT scaled — the panel is 480×800 and the
// tap targets are tuned to it, so scaling layout would silently desync every hit test. What the
// slider gives you is bigger (or denser) TYPE inside the same, already-correct rows.

/// Scale steps, in percent. Discrete on purpose: the glyph cache is keyed on rasterised pixel
/// size, so a continuous scale would grow it without bound. Seven stops still read as a slider.
pub const SCALE_STEPS: [u32; 7] = [80, 90, 100, 110, 120, 130, 140];
/// Index into `SCALE_STEPS` for the native (100%) size — the default.
pub const SCALE_DEFAULT_IDX: usize = 2;

static SCALE_PCT: AtomicU32 = AtomicU32::new(100);

/// Set the global UI text scale in percent (clamped to the `SCALE_STEPS` range).
pub fn set_scale_pct(pct: u32) {
    let lo = SCALE_STEPS[0];
    let hi = SCALE_STEPS[SCALE_STEPS.len() - 1];
    SCALE_PCT.store(pct.clamp(lo, hi), Ordering::Relaxed);
}

/// The global UI text scale in percent (100 = native).
pub fn scale_pct() -> u32 {
    SCALE_PCT.load(Ordering::Relaxed)
}

/// Nearest `SCALE_STEPS` index for the current scale (for the Settings slider knob).
pub fn scale_idx() -> usize {
    let cur = scale_pct();
    SCALE_STEPS
        .iter()
        .enumerate()
        .min_by_key(|(_, &s)| s.abs_diff(cur))
        .map(|(i, _)| i)
        .unwrap_or(SCALE_DEFAULT_IDX)
}

/// Apply `SCALE_STEPS[idx]` (index clamped into range).
pub fn set_scale_idx(idx: usize) {
    set_scale_pct(SCALE_STEPS[idx.min(SCALE_STEPS.len() - 1)]);
}

/// Test-only serialisation for the scale.
///
/// `SCALE_PCT` is process-global — there is exactly one UI per process on the device, so that is
/// the right shape for production. But `cargo test` runs tests on several threads, so a test that
/// sets 140% will corrupt any concurrent test that measures or renders TEXT, wherever it lives.
/// (Observed: `settings::tests::scrolling_never_paints_over_the_header` passed alone and failed in
/// the full run.) Every test that changes the scale — or depends on it, which means every test
/// that renders — takes this ONE crate-wide lock, and the guard restores 100% on the way out even
/// if the test panics.
///
/// **It is not reentrant.** It is a plain `std::sync::Mutex`, so a test that takes it twice hangs
/// forever rather than failing — and `nav.rs` wraps it in a local `lock_scale()`, so "this test
/// does not mention `scale_guard`" is not the same as "this test does not hold it". Check for the
/// alias before adding a guard to an existing test.
///
/// **What it costs to forget.** `chrome::degraded_tests::the_banner_keeps_the_battery_indicator`
/// rendered the status strip without taking it, and on 2026-09-12 it failed a release push with
/// "drew 374 px where the normal strip draws 286" — 286 x 1.3, i.e. a concurrent test's 130%
/// scale, reported as a banner bug in a test that had nothing to do with the scale. Thirteen
/// rendering tests were missing the guard that day. The pixel-only tests (`art.rs` gradients,
/// `library.rs`'s art cache) deliberately do NOT take it: no text, nothing to corrupt, and they
/// stay parallel.
#[cfg(test)]
pub fn scale_guard() -> ScaleGuard {
    static SCALE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let g = ScaleGuard(SCALE_LOCK.lock().unwrap_or_else(|e| e.into_inner()));
    set_scale_pct(100);
    g
}

#[cfg(test)]
pub struct ScaleGuard(#[allow(dead_code)] std::sync::MutexGuard<'static, ()>);

#[cfg(test)]
impl Drop for ScaleGuard {
    fn drop(&mut self) {
        set_scale_pct(100);
    }
}

/// The TOUCH multiplier for the current UI scale: the slider above 100% also grows the few header
/// controls whose targets are not already rows — the back chevron and its hit zone, the Library's
/// SORT/ORDER chip. Never below 1.0: 80% and 90% make the type denser, but a smaller target is not
/// something anyone asks for on a panel with no d-pad.
///
/// Reported 2026-09-30 (r/walkman): the library tabs, Back and Sort were "pretty small", and the
/// user "kept hitting the Menu or the Shelf buttons when trying to sort". Raising the text size
/// helped the tabs — their zones follow the measured labels — and did nothing for the other two,
/// because their geometry was fixed.
#[inline]
pub fn touch_scale() -> f32 {
    let pct = scale_pct().max(100) as i32;
    // Big view grows them too, whatever the text size is.
    let pct = if crate::scale::large() {
        pct.max(crate::scale::LARGE_PCT)
    } else {
        pct
    };
    pct as f32 / 100.0
}

/// A type size at the current UI scale: what `draw` and `measure` actually use.
#[inline]
pub fn scaled(size: f32) -> f32 {
    size * scale_pct() as f32 / 100.0
}

#[derive(Clone, Copy, PartialEq)]
pub enum Family {
    Sans,
    Mono,
    /// A v0.5 `type.font` face (`theme_fonts`), standing in for Sans.
    Theme(u8),
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Weight {
    Light,
    Regular,
    SemiBold,
    Bold,
    ExtraBold,
}

/// Glyph cache key: which font (family<<3 | weight), the char, and the EXACT size.
///
/// The size used to be quantised to 0.25 px, on the reasoning that the sizes in use are a small
/// fixed set. They are — until the UI scale multiplies them (80/100/120/140%), after which two
/// roles a quarter of a pixel apart land in one bucket and **share whichever rasterisation
/// happened first in this process**. That makes a glyph's pixels depend on which screen was drawn
/// before it: rendering the SensMe previews ahead of the UI-scale sweep moved 48 pixels of one "F"
/// on `uiscale_140_library`, `uiscale_140_upnext` and `uiscale_120_upnext` — screens the change had
/// nothing to do with (found 2026-09-18 by the golden gate, which is the only reason it was ever
/// visible).
///
/// Keying on the exact size costs at most one more entry per distinct (font, char, size) actually
/// drawn, which is what the cache was always bounded by, and makes the render a pure function of
/// the screen again. `f32` has no `Eq`/`Hash`, so the bits are the key — sizes come from the same
/// arithmetic every frame, so equal sizes have equal bits.
/// Entries before the glyph cache starts over. See `FontSet::glyph`.
const GLYPH_CACHE_MAX: usize = 8192;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct GlyphKey {
    font: u8,
    ch: char,
    /// The size's exact bits (`f32::to_bits`) — see above for why this is not a bucket.
    size_q: u32,
}

/// Device font fallback chain, tried in order for any codepoint the bundled fonts lack.
///
/// Hanken Grotesk and JetBrains Mono are Latin-focused: Hanken has **no Cyrillic, Greek, CJK or
/// Thai at all**, and neither has CJK. On a Walkman that matters — a library with Japanese,
/// Chinese, Korean, Russian or Thai tags renders every one of those characters as a `.notdef`
/// box. (Advance widths stay non-zero, so layout doesn't collapse; it's purely wrong glyphs.)
///
/// Sony already ships full coverage on the device for its own Qt UI, so we borrow it rather than
/// bloating the binary. Nothing is redistributed — these are read at runtime from the device's
/// own `/system`, and the paths simply don't exist on a host, where the chain is a no-op.
/// Coverage verified against the extracted rootfs (see `tests/font_coverage.rs`):
///   SST-Roman          Cyrillic, Greek, Latin-ext — Sony's own corporate face  (87 KB)
///   SSTJpPro-Regular   JP kana+kanji, Hans, ♪♥ symbols                         (2.9 MB)
///   NotoSansKR-Regular Hangul (+ JP/Hans)                                      (4.5 MB)
///   DFPGothicPW5       Traditional Chinese / BIG5-HK                           (10 MB)
///   NotoSansThai       Thai                                                    (34 KB)
///
/// **Order is not arbitrary.** `SSTJpPro` also covers Cyrillic and Greek, but as *full-width*
/// glyphs (16 px advance at 16 px, vs ~9.6 proportional) — a Russian title resolved to it renders
/// v e r y   s p a c e d   o u t. `SST-Roman` is proportional, tiny, and is the typeface Sony's
/// own UI uses, so it goes first and the CJK faces only ever get scripts they are actually right
/// for. Each is loaded ONLY when a glyph misses, so a Latin-only library pays for none of it.
///
/// Note `SSTUI-Roman.ttf` is deliberately absent: fontdue cannot parse it (see
/// `analysis/RE_sony_fonts.md`). `SSTUI-Bold.ttf` parses fine — the pair are not interchangeable.
const FALLBACK_FONTS: &[&str] = &[
    "SST-Roman.otf",
    "SSTJpPro-Regular.otf",
    "NotoSansKR-Regular.otf",
    "DFPGothicPW5-BIG5HK-SONY-20140613.ttf",
    "NotoSansThai-Regular.ttf",
];

/// Where those live on the device. Overridable so the host harness and tests can point at the
/// extracted rootfs and render real non-Latin text without a device.
const FALLBACK_DIR: &str = "/system/vendor/sony/lib/fonts";

/// One of Sony's fonts, read a glyph at a time (#69, 12-06). fontdue parses every outline when it
/// loads a font: SSTJpPro was +82 MB on the player and NotoSansKR ~129 MB, so only one CJK face
/// could ever be resident and a library with Japanese and Korean showed one of them as boxes.
/// ab_glyph reads the tables in place, so a face costs its file (2.9 MB, 4.5 MB, 10 MB) and every
/// script draws at once.
pub(crate) struct Lazy(ab_glyph::FontRef<'static>);

impl Lazy {
    /// ab_glyph's scale is the font's height (ascent - descent); fontdue's `px` is the em.
    fn scale(&self, px: f32) -> ab_glyph::PxScale {
        let em = self.0.units_per_em().unwrap_or(1000.0);
        ab_glyph::PxScale::from(px * self.0.height_unscaled() / em)
    }

    fn has(&self, ch: char) -> bool {
        self.0.glyph_id(ch).0 != 0
    }

    fn advance(&self, ch: char, px: f32) -> f32 {
        let f = self.0.as_scaled(self.scale(px));
        f.h_advance(self.0.glyph_id(ch))
    }

    /// The same shape as `fontdue::Font::rasterize`: metrics with y up from the baseline, and
    /// linear coverage rows from the top-left.
    fn rasterize(&self, ch: char, px: f32) -> (Metrics, Vec<u8>) {
        self.rasterize_id(self.0.glyph_id(ch), px)
    }

    fn rasterize_id(&self, id: ab_glyph::GlyphId, px: f32) -> (Metrics, Vec<u8>) {
        let advance_width = self.0.as_scaled(self.scale(px)).h_advance(id);
        let glyph = id.with_scale_and_position(self.scale(px), ab_glyph::point(0.0, 0.0));
        let Some(o) = self.0.outline_glyph(glyph) else {
            return (
                Metrics {
                    advance_width,
                    ..Metrics::default()
                },
                Vec::new(),
            );
        };
        let b = o.px_bounds();
        let (w, h) = (b.width() as usize, b.height() as usize);
        let mut cov = vec![0u8; w * h];
        o.draw(|x, y, c| {
            if let Some(px) = cov.get_mut(y as usize * w + x as usize) {
                *px = (c.clamp(0.0, 1.0) * 255.0).round() as u8;
            }
        });
        let m = Metrics {
            xmin: b.min.x as i32,
            ymin: -(b.max.y as i32),
            width: w,
            height: h,
            advance_width,
            advance_height: 0.0,
            bounds: OutlineBounds {
                xmin: b.min.x,
                ymin: -b.max.y,
                width: b.width(),
                height: b.height(),
            },
        };
        (m, cov)
    }
}

/// The font a character resolved to: a bundled one, parsed whole, or one of Sony's, read lazily.
#[derive(Clone, Copy)]
enum Face<'a> {
    Full(&'a Font),
    Lazy(&'static Lazy),
}

impl Face<'_> {
    fn has(self, ch: char) -> bool {
        match self {
            Face::Full(f) => f.lookup_glyph_index(ch) != 0,
            Face::Lazy(f) => f.has(ch),
        }
    }

    fn advance(self, ch: char, px: f32) -> f32 {
        match self {
            Face::Full(f) => f.metrics(ch, px).advance_width,
            Face::Lazy(f) => f.advance(ch, px),
        }
    }

    fn rasterize(self, ch: char, px: f32) -> (Metrics, Vec<u8>) {
        match self {
            Face::Full(f) => f.rasterize(ch, px),
            Face::Lazy(f) => f.rasterize(ch, px),
        }
    }
}

/// `l`'s own UI font (an OFL subset, for a script Cinder's fonts lack) and its glyph-cache id,
/// loaded when a render first needs a glyph. None when it has none or its file is not there: the
/// character then takes the road of any other the bundled fonts lack, to Sony's.
#[inline(never)] // called for each language in turn: one copy, however many there are
fn ui_font(l: Language) -> Option<(u8, &'static Font)> {
    // Ids 8.., below the fallbacks' 16.
    const _: () = assert!(crate::i18n::FONTS <= 8);
    static LOADED: [std::sync::OnceLock<Option<Font>>; crate::i18n::FONTS] =
        [const { std::sync::OnceLock::new() }; crate::i18n::FONTS];
    let (n, part) = l.font()?;
    let font = LOADED[n].get_or_init(|| {
        part.read()
            .and_then(|b| Font::from_bytes(b, FontSettings::default()).ok())
    });
    Some((8 + n as u8, font.as_ref()?))
}

/// The language font that has `ch`: the current language's, and in [`with_fixed_ui_glyphs`] any
/// language's.
fn language_glyph(ch: char) -> Option<(u8, &'static Font)> {
    let has = |l| ui_font(l).filter(|(_, f)| f.lookup_glyph_index(ch) != 0);
    has(crate::i18n::current()).or_else(|| {
        FIXED_UI_GLYPHS
            .with(std::cell::Cell::get)
            .then(|| Language::ALL.into_iter().find_map(has))
            .flatten()
    })
}

thread_local! {
    static FIXED_UI_GLYPHS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Render fixed multilingual UI chrome (the Language row names every installed language in its own
/// script) with the bundled subset, whatever the UI language. Keep the scope around that text
/// only; user metadata keeps its normal chain.
pub fn with_fixed_ui_glyphs<T>(draw: impl FnOnce() -> T) -> T {
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            FIXED_UI_GLYPHS.with(|value| value.set(self.0));
        }
    }
    let previous = FIXED_UI_GLYPHS.with(|value| value.replace(true));
    let _restore = Restore(previous);
    draw()
}

/// Every distinct bundled font, as (family, weight) pairs that `pick` maps to different files.
/// Order matters only for looks — the first one carrying the glyph wins — so the regular weights
/// come first and the display weights last.
const BUNDLED_ORDER: [(Family, Weight); 7] = [
    (Family::Sans, Weight::Regular),
    (Family::Mono, Weight::Regular),
    (Family::Sans, Weight::SemiBold),
    (Family::Sans, Weight::Bold),
    (Family::Mono, Weight::Bold),
    (Family::Mono, Weight::Light),
    (Family::Sans, Weight::ExtraBold),
];

/// Is `ch` in a script that fallback #`i` is actually for?
///
/// The chain is five fonts totalling ~18 MB on disk. Read lazily (`Lazy`) that is what they cost,
/// but parsed by fontdue it was ~250 MB, and a symbol that walked the chain OOM-killed the app.
/// Each font is still only opened for the scripts it exists to provide. Anything not listed (arrows, geometric shapes,
/// dingbats, emoji, currency, maths) resolves to `.notdef` without touching the disk.
fn fallback_covers_script(i: usize, ch: char) -> bool {
    let c = ch as u32;
    match i {
        // SST-Roman: Latin-1/Extended, Greek, Cyrillic — Sony's own proportional corporate face.
        0 => {
            (0x0080..=0x024F).contains(&c)
                || (0x0370..=0x03FF).contains(&c)
                || (0x0400..=0x052F).contains(&c)
        }
        // SSTJpPro: Japanese — kana, CJK punctuation, unified ideographs, compatibility, fullwidth.
        1 => {
            (0x3000..=0x30FF).contains(&c)
                || (0x3400..=0x9FFF).contains(&c)
                || (0xF900..=0xFAFF).contains(&c)
                || (0xFF00..=0xFFEF).contains(&c)
        }
        // NotoSansKR: Hangul jamo, compatibility jamo, extended-A/B, syllables.
        2 => {
            (0x1100..=0x11FF).contains(&c)
                || (0x3130..=0x318F).contains(&c)
                || (0xA960..=0xA97F).contains(&c)
                || (0xAC00..=0xD7FF).contains(&c)
        }
        // DFPGothic: Traditional Chinese — only reached for ideographs SSTJpPro did not have. And
        // the only one of Sony's with ḥ ḷ ṃ ṇ ṛ ṣ ṭ (names from Arabic and Indian languages), at
        // the price of the whole file in memory, 10 MB, as for any character it is asked for.
        3 => {
            (0x3400..=0x9FFF).contains(&c)
                || (0xF900..=0xFAFF).contains(&c)
                || (0x1E00..=0x1EFF).contains(&c)
        }
        // NotoSansThai.
        4 => (0x0E00..=0x0E7F).contains(&c),
        _ => false,
    }
}

/// Would the DEVICE font chain be asked for `ch` at all? True for the scripts the Sony fonts exist
/// to provide (Latin-1/Greek/Cyrillic, CJK, Hangul, Thai) — i.e. library CONTENT we delegate.
///
/// Everything else — symbols, arrows, dingbats, punctuation — is chrome, and must come from the
/// bundled fonts. Tests use this to tell "unresolvable because the device fonts are not on this
/// host" from "unresolvable anywhere", which is the only one that is a bug.
pub fn device_chain_covers(ch: char) -> bool {
    (0..FALLBACK_FONTS.len()).any(|i| fallback_covers_script(i, ch))
}

/// Lazily-resolved fallback slot. Fonts live for the process lifetime (leaked once), which is
/// what lets `resolve` hand back a plain reference out of a `RefCell`.
enum Slot {
    Untried,
    Absent,
    Ready(&'static Lazy),
}

/// The bundled fonts, each parsed the first time anything needs it. Parsing all seven is 0.7 s
/// on the player (11-17: 707 ms of the 810 ms before the first frame, with one or two cores
/// online at boot), so [`FontSet::load`] parses them on a thread of their own and the first
/// frame waits only for the ones it draws with.
fn parse(b: &[u8]) -> Font {
    Font::from_bytes(b, FontSettings::default()).expect("font parse")
}
static BUNDLED: [LazyLock<Font>; 7] = [
    LazyLock::new(|| parse(include_bytes!("../assets/fonts/HankenGrotesk-Regular.ttf"))),
    LazyLock::new(|| parse(include_bytes!("../assets/fonts/HankenGrotesk-SemiBold.ttf"))),
    LazyLock::new(|| parse(include_bytes!("../assets/fonts/HankenGrotesk-Bold.ttf"))),
    LazyLock::new(|| {
        parse(include_bytes!(
            "../assets/fonts/HankenGrotesk-ExtraBold.ttf"
        ))
    }),
    LazyLock::new(|| parse(include_bytes!("../assets/fonts/JetBrainsMono-Light.ttf"))),
    LazyLock::new(|| parse(include_bytes!("../assets/fonts/JetBrainsMono-Regular.ttf"))),
    LazyLock::new(|| parse(include_bytes!("../assets/fonts/JetBrainsMono-Bold.ttf"))),
];

pub struct FontSet {
    fallbacks: RefCell<Vec<Slot>>,
    /// The user's own font (`set_user_font`), drawn for every Sans weight. None = the bundled one.
    user_sans: RefCell<Option<&'static Font>>,
    /// The theme's own font the glyph cache was filled from (its address): a different one empties it.
    file_font: std::cell::Cell<usize>,
    /// The `type.font` face (`Family::Theme`) the glyph cache was last filled from.
    theme_face: std::cell::Cell<u8>,
    /// Times a lookup has gone past both bundled families into the device chain, and which
    /// characters did it. Diagnostic only (see `chain_walks`/`chain_chars`); the regression test
    /// asserts the count is zero for UI chrome and prints the set when it is not.
    chain_walks: std::cell::Cell<u32>,
    chain_chars: RefCell<std::collections::BTreeSet<char>>,
    /// Characters NO font on the device could supply — the ones that render as a `.notdef` box.
    /// This is the set that actually matters for chrome; see `unresolved_chars`.
    unresolved: RefCell<std::collections::BTreeSet<char>>,
    // Rasterising a glyph allocates + does real work; the UI re-draws the same glyphs every frame
    // (especially while scrolling / the visualiser animates), so we cache (metrics, coverage
    // bitmap) per glyph. Single-threaded access (render runs under the cinder-ffi mutex), so a
    // RefCell suffices. Capped at GLYPH_CACHE_MAX.
    glyph_cache: RefCell<HashMap<GlyphKey, (Metrics, std::sync::Arc<Vec<u8>>)>>,
    #[cfg(feature = "scripts")]
    shaper: shape::Shaper,
}

impl FontSet {
    /// For the memory line: (glyph-cache bitmap bytes, glyph-cache entries, device chain fonts
    /// parsed). A parsed chain font is tens of megabytes (see `fallback`).
    pub fn mem_report(&self) -> (usize, usize, usize) {
        let g = self.glyph_cache.borrow();
        let bytes = g.values().map(|(_, b)| b.len()).sum();
        let chain = self
            .fallbacks
            .borrow()
            .iter()
            .filter(|s| matches!(s, Slot::Ready(_)))
            .count();
        (bytes, g.len(), chain)
    }

    pub fn load() -> Self {
        let _ = std::thread::Builder::new()
            .name("cinder-fonts".into())
            .spawn(|| {
                BUNDLED.iter().for_each(|f| {
                    LazyLock::force(f);
                });
                // So that the first Arabic or Hindi name does not wait for it.
                #[cfg(feature = "scripts")]
                shape_lib::library();
            });
        FontSet {
            fallbacks: RefCell::new((0..FALLBACK_FONTS.len()).map(|_| Slot::Untried).collect()),
            user_sans: RefCell::new(None),
            file_font: std::cell::Cell::new(0),
            theme_face: std::cell::Cell::new(u8::MAX),
            chain_walks: std::cell::Cell::new(0),
            chain_chars: RefCell::new(std::collections::BTreeSet::new()),
            unresolved: RefCell::new(std::collections::BTreeSet::new()),
            glyph_cache: RefCell::new(HashMap::new()),
            #[cfg(feature = "scripts")]
            shaper: Default::default(),
        }
    }

    /// Fallback #`i`, opened on first demand. A missing/unparseable file is remembered as
    /// `Absent` so a device without Sony's fonts costs exactly one failed `read` per font, ever.
    fn fallback(&self, i: usize) -> Option<&'static Lazy> {
        if let Slot::Ready(f) = self.fallbacks.borrow()[i] {
            return Some(f);
        }
        if matches!(self.fallbacks.borrow()[i], Slot::Absent) {
            return None;
        }
        let dir = std::env::var("CINDER_FONT_DIR").unwrap_or_else(|_| FALLBACK_DIR.to_string());
        // Leak: at most five files, read once, alive until exit anyway. Buys a 'static ref so
        // `resolve` can return it alongside a `&self`-bound primary font.
        // ponytail: read into RAM (2.9-10 MB a face); mmap would make it page cache if it matters.
        let loaded = std::fs::read(format!("{dir}/{}", FALLBACK_FONTS[i]))
            .ok()
            .and_then(|b| ab_glyph::FontRef::try_from_slice(Box::leak(b.into_boxed_slice())).ok())
            .map(|f| &*Box::leak(Box::new(Lazy(f))));
        self.fallbacks.borrow_mut()[i] = match loaded {
            Some(f) => Slot::Ready(f),
            None => Slot::Absent,
        };
        loaded
    }

    /// Pick the font that actually has `ch`, plus its cache id. Order: the requested font, then the
    /// OTHER BUNDLED FAMILY, then the device chain — and the device chain only for scripts the
    /// fallback in question actually covers. If nothing has it, returns the primary so the caller
    /// still gets `.notdef` metrics and the text keeps its shape.
    ///
    /// ── WHY THE ORDER AND THE GATE EXIST (2026-08-19, a device OOM) ─────────────────────────
    /// This used to go straight from "the requested font lacks it" to loading Sony's fonts. Two
    /// things made that fatal on a 467 MB device:
    ///
    ///   1. **The sibling bundled family was never tried.** JetBrains Mono carries the arrows and
    ///      geometric shapes Hanken Grotesk lacks (▸ ◁ ▷ ↕ ▶ ◀ ─ ≡ ⇒) *and* full Cyrillic. A
    ///      `Family::Sans` run containing `▸` therefore skipped a font already in memory and went
    ///      to disk.
    ///   2. **Nothing gated the chain by script.** fontdue parses every glyph outline at load:
    ///      measured on device, SSTJpPro-Regular costs **+82 MB of RSS** and the whole chain about
    ///      **250 MB**. So one character that no font covers loaded all five fonts and the kernel
    ///      killed the app:
    ///
    ///      ```text
    ///      Out of memory: Kill process 1700 (cinder-probe) score 514
    ///      Killed process 1700 (cinder-probe) total-vm:265164kB, anon-rss:251472kB
    ///      ```
    ///
    ///      In cinder-home that is not a crash, it is a REBOOT — appmgr reboots the device when its
    ///      foreground app dies. The reported symptom was "the device crashes on the 3rd page of
    ///      the welcome screens": that page, alone in the UI, draws `Settings ▸ Theme` in Sans.
    ///
    /// The gate is deliberately strict: a symbol, arrow or dingbat NEVER loads a fallback. Those
    /// are chrome and belong in the bundled fonts. Since 12-06 (#69) Sony's fonts are read a glyph
    /// at a time (`Lazy`), so the chain costs its ~18 MB of files, not 250 MB, and every script can
    /// be resident at once.
    fn resolve(&self, fam: Family, w: Weight, ch: char) -> (u8, Face<'_>) {
        // A theme face whose file is not there is Sans altogether: measured as it is drawn.
        #[cfg(feature = "theme-fonts")]
        let fam = match fam {
            Family::Theme(i)
                if i != FILE_FACE && theme_fonts::face(i, theme_fonts::slot(w)).is_none() =>
            {
                Family::Sans
            }
            f => f,
        };
        let id = Self::font_index(fam, w);
        let primary = self.pick_face(fam, w);
        // Space has no outline in some fonts but is never "missing" — skip the chain for it, and
        // for ASCII generally, which is the overwhelmingly common case and always covered.
        if (ch as u32) < 0x80 || primary.has(ch) {
            return (id, primary);
        }
        if let Some((id, font)) = language_glyph(ch) {
            return (id, Face::Full(font));
        }
        // A theme's face or the listener's font lacks the letter: Cinder's Sans at the same weight,
        // so a Vietnamese word is not partly in another weight or face.
        if fam != Family::Mono {
            let own = Self::font_index(Family::Sans, w);
            if BUNDLED[own as usize].lookup_glyph_index(ch) != 0 {
                return (own, Face::Full(&BUNDLED[own as usize]));
            }
        }
        for i in 0..FALLBACK_FONTS.len() {
            if !fallback_covers_script(i, ch) {
                continue;
            }
            self.chain_walks.set(self.chain_walks.get() + 1);
            self.chain_chars.borrow_mut().insert(ch);
            if let Some(f) = self.fallback(i) {
                if f.has(ch) {
                    // ids 16.. are the fallbacks, so they can't collide with `font_index`'s 0..6.
                    return (16 + i as u8, Face::Lazy(f));
                }
            }
        }
        // Last, the other bundled family (and its other weights) — already in memory, so this is a
        // lookup rather than a load. It comes AFTER the chain on purpose: Cyrillic and Greek exist
        // in JetBrains Mono, but Sony's proportional SST-Roman is the right face for a sans run,
        // and this is the tier that catches what the chain is not for — the arrows and geometric
        // shapes (▸ ◁ ▷ ↕ ▶ ◀ ─ ≡ ⇒) that only the mono face carries.
        for (f2, w2) in BUNDLED_ORDER {
            if f2 == fam && w2 == w {
                continue;
            }
            let alt = self.pick(f2, w2);
            if alt.lookup_glyph_index(ch) != 0 {
                return (Self::font_index(f2, w2), Face::Full(alt));
            }
        }
        // NOTHING HAS IT. The guard on this used to be a test that could not fail: it filtered
        // `chain_chars` to symbols, but `fallback_covers_script` gates every symbol out BEFORE that
        // set is touched, so the assertion was vacuous — it watched a set the code cannot put a
        // symbol into. This is the honest signal: reached only when the requested font lacked the
        // glyph (checked at the top), every script-eligible fallback missed, and every other
        // bundled face missed too. Whatever lands here draws a `.notdef` box on the device.
        self.unresolved.borrow_mut().insert(ch);
        (id, primary)
    }

    /// Characters that no font could supply, so they rendered as `.notdef`. Empty is the invariant
    /// for UI chrome; a test prints the set when it is not.
    pub fn unresolved_chars(&self) -> Vec<char> {
        self.unresolved.borrow().iter().copied().collect()
    }

    /// How many times a glyph lookup has reached the DEVICE font chain (i.e. past both bundled
    /// families). Zero for anything the bundled fonts cover. Tests assert on it; nothing else
    /// reads it.
    pub fn chain_walks(&self) -> u32 {
        self.chain_walks.get()
    }

    /// The distinct characters that reached the device chain, formatted for a test failure.
    pub fn chain_chars(&self) -> String {
        self.chain_chars
            .borrow()
            .iter()
            .map(|c| format!("U+{:04X} {c:?}", *c as u32))
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// Stable font index for the cache key (matches `pick`'s selection).
    fn font_index(fam: Family, w: Weight) -> u8 {
        match fam {
            Family::Sans => match w {
                Weight::Light | Weight::Regular => 0,
                Weight::SemiBold => 1,
                Weight::Bold => 2,
                Weight::ExtraBold => 3,
            },
            Family::Mono => match w {
                Weight::Light => 4,
                Weight::Regular | Weight::SemiBold => 5,
                Weight::Bold | Weight::ExtraBold => 6,
            },
            // After the fallbacks' 16.., the language fonts' 8.. and the 0..6 above.
            Family::Theme(i) => 24 + 3 * i + theme_fonts::slot(w) as u8,
        }
    }

    /// The look's `type.font` face changed (or went): the bitmaps drawn from the old one go too.
    fn drop_stale_theme_glyphs(&self) {
        let l = crate::look::active();
        let want = theme_font(l.font).unwrap_or(u8::MAX);
        if self.theme_face.replace(want) != want {
            let first = 24 + 3 * want as u32;
            self.glyph_cache.borrow_mut().retain(|k, _| {
                let f = k.font as u32;
                f < 24
                    || (first..first + 3).contains(&f)
                    || (f >= 24 + 3 * FILE_FACE as u32 && l.files.font.is_some())
            });
        }
    }

    /// Cached rasterisation: returns the glyph metrics + an Rc to its coverage bitmap. Misses
    /// rasterise once and insert; hits are a hashmap lookup (no allocation/raster work).
    fn glyph(
        &self,
        fam: Family,
        w: Weight,
        ch: char,
        size: f32,
    ) -> (Metrics, std::sync::Arc<Vec<u8>>) {
        if let (Family::Theme(FILE_FACE), Some(f)) = (fam, &crate::look::active().files.font) {
            let at = std::sync::Arc::as_ptr(&f.0) as usize;
            if self.file_font.replace(at) != at {
                self.glyph_cache.borrow_mut().clear();
            }
        }
        self.drop_stale_theme_glyphs();
        let (font_id, font) = self.resolve(fam, w, ch);
        let key = GlyphKey {
            font: font_id,
            ch,
            size_q: size.to_bits(),
        };
        if let Some(hit) = self.glyph_cache.borrow().get(&key) {
            return (hit.0, hit.1.clone());
        }
        let (m, bitmap) = font.rasterize(ch, size);
        let rc = std::sync::Arc::new(bitmap);
        let mut cache = self.glyph_cache.borrow_mut();
        // ponytail: drop-all at the cap, not LRU. Latin chrome is a few hundred entries; only a
        // library full of distinct CJK titles gets here (~4 MB), and a redraw re-rasterises the
        // same pixels because the key is the exact size.
        if cache.len() >= GLYPH_CACHE_MAX {
            cache.clear();
        }
        cache.insert(key, (m, rc.clone()));
        (m, rc)
    }

    fn pick(&self, fam: Family, w: Weight) -> &Font {
        if fam == Family::Theme(FILE_FACE) {
            return crate::look::active()
                .files
                .font
                .as_ref()
                .map_or(&BUNDLED[0], |f| &f.0);
        }
        // The listener's font stands in for Cinder's Sans only: a theme's face or file wins.
        if let (Family::Sans, Some(f)) = (fam, *self.user_sans.borrow()) {
            return f;
        }
        match fam {
            Family::Sans => match w {
                Weight::Light | Weight::Regular => &BUNDLED[0],
                Weight::SemiBold => &BUNDLED[1],
                Weight::Bold => &BUNDLED[2],
                Weight::ExtraBold => &BUNDLED[3],
            },
            Family::Mono => match w {
                Weight::Light => &BUNDLED[4],
                Weight::Regular | Weight::SemiBold => &BUNDLED[5],
                Weight::Bold | Weight::ExtraBold => &BUNDLED[6],
            },
            // Theme faces are read in place (`pick_face`); only a build without them gets here.
            Family::Theme(_) => &BUNDLED[0],
        }
    }

    /// `pick`, except a `type.font` face, which is read a glyph at a time (`theme_fonts`).
    fn pick_face(&self, fam: Family, w: Weight) -> Face<'_> {
        #[cfg(feature = "theme-fonts")]
        if let Family::Theme(i) = fam {
            if i != FILE_FACE {
                if let Some(face) = theme_fonts::face(i, theme_fonts::slot(w)) {
                    return Face::Lazy(face);
                }
            }
        }
        Face::Full(self.pick(fam, w))
    }
}

/// DIAGNOSTIC hook for `cinder-probe --fontchain`: resolve `ch` through the real chain (loading
/// whatever fallback that takes) and rasterise it at a typical UI size, returning the font id that
/// answered — `u8::MAX` if nothing covered it and the primary's `.notdef` was used. Kept next to
/// `resolve` so it cannot drift from what the renderer actually does.
pub fn probe_glyph(fonts: &FontSet, ch: char) -> u8 {
    let (id, font) = fonts.resolve(Family::Sans, Weight::Regular, ch);
    let covered = font.has(ch);
    let _ = font.rasterize(ch, 16.0);
    if covered {
        id
    } else {
        u8::MAX
    }
}

/// `draw` on the panel turned on its side (`winamp::to_land`): `(x, baseline)` and `max_w` are
/// landscape pixels, and a glyph that would cross `x + max_w` is not drawn, nor any after it.
/// Returns the pen x after.
pub fn draw_land(
    canvas: &mut Canvas,
    fonts: &FontSet,
    (x, baseline): (f32, f32),
    s: &str,
    st: &TextStyle,
    max_w: f32,
) -> f32 {
    let size = scaled(st.size);
    let track = st.tracking * size;
    let w = crate::canvas::W as i32;
    let mut pen = x;
    for ch in s.chars() {
        let (m, bitmap) = fonts.glyph(st.fam, st.weight, ch, size);
        if pen + m.advance_width > x + max_w {
            break;
        }
        let gx0 = (pen + m.xmin as f32).round() as i32;
        let gy0 = (baseline - (m.height as f32 + m.ymin as f32)).round() as i32;
        for gy in 0..m.height {
            for gx in 0..m.width {
                let a = bitmap[gy * m.width + gx];
                if a > 0 {
                    let (lx, ly) = (gx0 + gx as i32, gy0 + gy as i32);
                    canvas.blend(w - 1 - ly, lx, st.color, a);
                }
            }
        }
        pen += m.advance_width + track;
    }
    pen
}

/// False for a font whose character map claims more characters than exist. fontdue visits every
/// character a map claims when it loads a font, so one damaged 12-byte group saying "4 billion
/// characters" is a load that never ends (found by fuzzing 2026-11-11), on the thread that draws.
/// Only the three map formats that list ranges can do it: 4, 12 and 13.
/// A TTF/OTF read as a font, or None: not a font, or a map that would never finish loading.
pub fn parse_font(bytes: Vec<u8>) -> Option<Font> {
    if !cmap_is_sane(&bytes) {
        return None;
    }
    Font::from_bytes(bytes, FontSettings::default()).ok()
}

pub fn cmap_is_sane(b: &[u8]) -> bool {
    let u16_at = |at: usize| {
        b.get(at..at + 2)
            .map(|v| u16::from_be_bytes([v[0], v[1]]) as usize)
    };
    let u32_at = |at: usize| {
        b.get(at..at + 4)
            .map(|v| u32::from_be_bytes([v[0], v[1], v[2], v[3]]) as usize)
    };
    let Some(tables) = u16_at(4) else {
        return true; // not a font: the parser says so
    };
    let Some(cmap) = (0..tables)
        .map(|i| 12 + 16 * i)
        .find(|&rec| b.get(rec..rec + 4) == Some(b"cmap"))
        .and_then(|rec| u32_at(rec + 8))
    else {
        return true;
    };
    const ALL: u64 = 0x11_0000; // every Unicode code point
    for i in 0..u16_at(cmap + 2).unwrap_or(0) {
        let Some(sub) = u32_at(cmap + 8 + 8 * i).map(|o| cmap + o) else {
            return true;
        };
        let mut claimed = 0u64;
        match u16_at(sub) {
            Some(4) => {
                let segs = u16_at(sub + 6).unwrap_or(0) / 2;
                for k in 0..segs {
                    let (Some(end), Some(start)) = (
                        u16_at(sub + 14 + 2 * k),
                        u16_at(sub + 16 + 2 * segs + 2 * k),
                    ) else {
                        break;
                    };
                    claimed += (end as u64 + 1).saturating_sub(start as u64);
                }
            }
            Some(12 | 13) => {
                for g in 0..u32_at(sub + 12).unwrap_or(0) {
                    let (Some(start), Some(end)) =
                        (u32_at(sub + 16 + 12 * g), u32_at(sub + 20 + 12 * g))
                    else {
                        break;
                    };
                    claimed += (end as u64 + 1).saturating_sub(start as u64);
                    if claimed > ALL {
                        return false;
                    }
                }
            }
            _ => {}
        }
        if claimed > ALL {
            return false;
        }
    }
    true
}

#[derive(Clone, Copy)]
pub struct TextStyle {
    pub fam: Family,
    pub weight: Weight,
    pub size: f32,
    pub color: Rgb888,
    pub tracking: f32, // em
}

/// Pixel width of `s` rendered with `st` (advances + tracking).
/// MUST resolve per-char exactly as `draw` does. A fallback glyph is typically full-width where
/// the primary's `.notdef` is half — measuring against the primary while drawing from the
/// fallback would silently desync every truncation, centring and right-alignment on the screen.
pub fn measure(fonts: &FontSet, s: &str, st: &TextStyle) -> f32 {
    #[cfg(feature = "scripts")]
    if let Some(line) = fonts.shaper.line(s, st.weight) {
        return shape::width(fonts, &line, st);
    }
    let size = scaled(st.size);
    let track = st.tracking * size;
    s.chars()
        .map(|ch| {
            let (_, font) = fonts.resolve(st.fam, st.weight, ch);
            font.advance(ch, size) + track
        })
        .sum()
}

/// Every byte offset a prefix of `s` may end at, in order. Text that is cut or wrapped ends only
/// there: after any character, or, where letters are joined, after a whole cluster.
pub fn cuts<'a>(fonts: &FontSet, s: &'a str, st: &TextStyle) -> impl Iterator<Item = usize> + 'a {
    #[cfg(feature = "scripts")]
    let shaped: Option<Vec<usize>> = fonts.shaper.line(s, st.weight).map(|l| l.cuts());
    #[cfg(not(feature = "scripts"))]
    let shaped: Option<Vec<usize>> = None;
    let _ = (fonts, st);
    let plain = shaped
        .is_none()
        .then(|| s.char_indices().map(|(i, c)| i + c.len_utf8()));
    shaped
        .into_iter()
        .flatten()
        .chain(plain.into_iter().flatten())
}

/// `s` is read right to left, so a line that scrolls starts at its right end.
pub fn rtl(fonts: &FontSet, s: &str, st: &TextStyle) -> bool {
    #[cfg(feature = "scripts")]
    if let Some(line) = fonts.shaper.line(s, st.weight) {
        return line.rtl;
    }
    let _ = (fonts, s, st);
    false
}

/// Blend one glyph with its pen at (`pen`, `baseline`).
fn blit(
    canvas: &mut Canvas,
    (m, bitmap): (&Metrics, &[u8]),
    (pen, baseline): (f32, f32),
    color: Rgb888,
    audit: bool,
) {
    let gx0 = (pen + m.xmin as f32).round() as i32;
    // fontdue: bitmap top is `ymin + height` above the baseline.
    let gy0 = (baseline - (m.height as f32 + m.ymin as f32)).round() as i32;
    for gy in 0..m.height {
        for gx in 0..m.width {
            let a = bitmap[gy * m.width + gx];
            if a > 0 {
                if audit {
                    canvas.blend_text(gx0 + gx as i32, gy0 + gy as i32, color, a);
                } else {
                    canvas.blend(gx0 + gx as i32, gy0 + gy as i32, color, a);
                }
            }
        }
    }
}

/// Draw `s` with its baseline at (`x`, `baseline`). Returns the pen x after.
pub fn draw(
    canvas: &mut Canvas,
    fonts: &FontSet,
    x: f32,
    baseline: f32,
    s: &str,
    st: &TextStyle,
) -> f32 {
    let size = scaled(st.size);
    let track = st.tracking * size;
    let mut pen = x;
    // The collision audit (`Canvas::track_text`) is asked about ONCE per call, so with it off —
    // always, at runtime — the glyph loop is the plain blend it always was.
    let audit = canvas.tracking_text();
    if audit {
        canvas.text_run(s);
    }
    #[cfg(feature = "scripts")]
    if let Some(line) = fonts.shaper.line(s, st.weight) {
        return shape::draw(canvas, fonts, (x, baseline), &line, st);
    }
    for ch in s.chars() {
        let (m, bitmap) = fonts.glyph(st.fam, st.weight, ch, size); // cached rasterise
        blit(canvas, (&m, &bitmap), (pen, baseline), st.color, audit);
        pen += m.advance_width + track;
    }
    pen
}

#[cfg(test)]
mod localization_tests {
    use super::*;
    #[test]
    fn a_user_font_takes_over_sans_and_junk_is_refused() {
        let fonts = FontSet::load();
        assert!(!fonts.set_user_font(b"not a font".to_vec()));
        let st = |fam| TextStyle {
            fam,
            weight: Weight::Bold,
            size: 20.0,
            color: Rgb888::new(0, 0, 0),
            tracking: 0.0,
        };
        let mono = include_bytes!("../assets/fonts/JetBrainsMono-Regular.ttf").to_vec();
        assert!(fonts.set_user_font(mono));
        let w = |fam| measure(&fonts, "iiiWWW", &st(fam));
        assert_eq!(w(Family::Sans), {
            // The Mono family's Regular is the same file, and a monospace font: equal widths.
            let m = TextStyle {
                weight: Weight::Regular,
                ..st(Family::Mono)
            };
            measure(&fonts, "iiiWWW", &m)
        });
    }
    #[test]
    fn a_language_font_draws_its_own_language_and_the_fixed_labels() {
        assert!(language_glyph('中').is_none());
        with_fixed_ui_glyphs(|| assert!(language_glyph('中').is_some()));
        let _language = crate::i18n::enter(Language::SimplifiedChinese);
        assert_eq!(language_glyph('中').map(|f| f.0), Some(8));
        assert!(language_glyph('A').is_none());
    }
    /// Every character of every translation draws from the fonts Cinder ships, never the player's
    /// own: a glyph only Sony's fonts have costs tens of MB, and one none has can run the player
    /// out of memory. The Settings row's language names are checked the same way, in English.
    #[test]
    fn every_translation_draws_from_the_bundled_fonts() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("locales");
        let names: String = crate::i18n::Language::ALL
            .iter()
            .flat_map(|l| [l.name(), l.word()])
            .collect();
        let mut checks = vec![(
            crate::i18n::Language::English,
            "languages.json".into(),
            names,
        )];
        for l in &crate::i18n::Language::ALL[1..] {
            let file = format!("{}.json", l.tag());
            checks.push((
                *l,
                file.clone(),
                std::fs::read_to_string(dir.join(&file)).unwrap(),
            ));
        }
        for (language, file, text) in checks {
            let _language = crate::i18n::enter(language);
            let fonts = FontSet::load();
            // Only the language names get the fixed-label scope; a translation gets exactly what
            // its language gets at run time.
            let check = || {
                for ch in text
                    .chars()
                    .filter(|c| !c.is_whitespace() && !c.is_control())
                {
                    assert!(
                        probe_glyph(&fonts, ch) != u8::MAX && fonts.chain_walks() == 0,
                        "locales/{file}: {ch:?} (U+{:04X}) is not in Cinder's bundled fonts; \
                         docs/LOCALIZATION.md, \"Fonts\"",
                        ch as u32
                    );
                }
            };
            if language == crate::i18n::Language::English {
                with_fixed_ui_glyphs(check)
            } else {
                check()
            }
        }
    }
    #[test]
    fn raw_metadata_is_not_automatically_translated_by_the_text_engine() {
        let _scale = scale_guard();
        let fonts = FontSet::load();
        let st = TextStyle {
            fam: Family::Sans,
            weight: Weight::Regular,
            size: 16.0,
            color: Rgb888::new(255, 255, 255),
            tracking: 0.0,
        };
        let mut en = Canvas::new();
        draw(&mut en, &fonts, 20.0, 40.0, "Settings", &st);
        let _language = crate::i18n::enter(crate::i18n::Language::SimplifiedChinese);
        let mut zh = Canvas::new();
        draw(&mut zh, &fonts, 20.0, 40.0, "Settings", &st);
        assert_eq!(en.buf, zh.buf, "a song named Settings must keep its title");
    }
}

#[cfg(test)]
mod cmap_tests {
    use super::*;

    /// Where a font's first format-12 character map starts.
    fn format12(b: &[u8]) -> usize {
        let be = |at: usize, n: usize| {
            b[at..at + n]
                .iter()
                .fold(0usize, |v, x| v << 8 | *x as usize)
        };
        let rec = (0..be(4, 2))
            .map(|i| 12 + 16 * i)
            .find(|&r| &b[r..r + 4] == b"cmap")
            .unwrap();
        let cmap = be(rec + 8, 4);
        (0..be(cmap + 2, 2))
            .map(|i| cmap + be(cmap + 8 + 8 * i, 4))
            .find(|&sub| be(sub, 2) == 12)
            .expect("a format-12 map")
    }

    #[test]
    fn a_font_claiming_more_characters_than_exist_is_refused_before_it_is_parsed() {
        let good = include_bytes!("../assets/fonts/JetBrainsMono-Light.ttf");
        for font in [
            good as &[u8],
            include_bytes!("../assets/fonts/HankenGrotesk-Regular.ttf"),
            include_bytes!("../assets/fonts/CinderHansUI-Regular.otf"),
        ] {
            assert!(cmap_is_sane(font), "a real font passes");
        }
        assert!(cmap_is_sane(b"not a font"), "left to the parser to refuse");
        assert!(cmap_is_sane(&good[..good.len() / 3]), "a cut-off copy too");

        // One group's last character moved to 0xFFFFFFFF: the load that did not end.
        let mut bad = good.to_vec();
        let end_of_first_group = format12(&bad) + 16 + 4;
        bad[end_of_first_group..end_of_first_group + 4].copy_from_slice(&[0xff; 4]);
        assert!(!cmap_is_sane(&bad));
        let t0 = std::time::Instant::now();
        assert!(!FontSet::load().set_user_font(bad));
        assert!(
            t0.elapsed() < std::time::Duration::from_secs(5),
            "refused at once"
        );
        assert!(
            FontSet::load().set_user_font(good.to_vec()),
            "and a good one is still taken"
        );
    }

    /// A glyph read lazily lands where fontdue's would: same box to a pixel, same advance, the
    /// same ink to a few percent. Otherwise a Japanese title next to a Latin one would sit wrong.
    #[test]
    fn lazy_faces_draw_like_fontdue() {
        let path = "../../analysis/binwalk/6.bin/_6.bin.extracted/ext-root/vendor/sony/lib/fonts/SSTJpPro-Regular.otf";
        let Ok(bytes) = std::fs::read(path) else {
            eprintln!("skip: extracted rootfs fonts absent (run `make phase2`)");
            return;
        };
        let full = Font::from_bytes(bytes.clone(), FontSettings::default()).unwrap();
        let lazy =
            Lazy(ab_glyph::FontRef::try_from_slice(Box::leak(bytes.into_boxed_slice())).unwrap());
        for (ch, px) in [('日', 16.0), ('語', 24.0), ('あ', 31.5), ('ア', 48.0)] {
            let (a, ca) = full.rasterize(ch, px);
            let (b, cb) = lazy.rasterize(ch, px);
            let near = |x: i64, y: i64| (x - y).abs() <= 1;
            assert!(
                near(a.xmin.into(), b.xmin.into())
                    && near(a.ymin.into(), b.ymin.into())
                    && near(a.width as i64, b.width as i64)
                    && near(a.height as i64, b.height as i64),
                "{ch} at {px}: fontdue {a:?}, lazy {b:?}"
            );
            assert!(
                (a.advance_width - b.advance_width).abs() < 0.01,
                "{ch}: advance"
            );
            let ink = |c: &[u8]| c.iter().map(|&v| v as f64).sum::<f64>();
            let (ia, ib) = (ink(&ca), ink(&cb));
            assert!(
                (ia - ib).abs() / ia < 0.04,
                "{ch} at {px}: ink {ia} vs {ib}"
            );
        }
    }
}
