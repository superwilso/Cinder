//! v0.5's size tables as data (`docs/PLAN_v0.5.md` Themes v2, T3). Each screen keeps its numbers
//! for Big and Huge in a `Geo` struct next to its code; [`size_table!`] gives that struct the
//! limits of every field, the parser a theme's keys go through, and the list of keys.
//!
//! A theme sets one number as `size.<table>.<size>.<field> = n`, for example
//! `size.now_playing.huge.title_px = 40`. The listener's Size (Big or Huge) picks the column; a
//! theme only changes the numbers in it. Whether the result still works on the screen (targets
//! big enough, nothing overlapping) is the contract's job (T4); the limits here keep each number
//! sane on its own.

use crate::{lib5, np5, shelf5};

/// One number in a table: whole pixels, or a text or icon size that may have a fraction.
pub trait Num: Copy {
    const WHOLE: bool;
    fn read(s: &str) -> Option<Self>;
    fn value(self) -> f32;
}

impl Num for i32 {
    const WHOLE: bool = true;
    fn read(s: &str) -> Option<i32> {
        s.parse().ok()
    }
    fn value(self) -> f32 {
        self as f32
    }
}

impl Num for f32 {
    const WHOLE: bool = false;
    fn read(s: &str) -> Option<f32> {
        s.parse::<f32>().ok().filter(|v| v.is_finite())
    }
    fn value(self) -> f32 {
        self
    }
}

/// A field of a table: its key and its limits, both ends allowed.
#[derive(Clone, Copy, Debug)]
pub struct Field {
    pub key: &'static str,
    pub whole: bool,
    pub lo: f32,
    pub hi: f32,
}

/// `v` as a `T` within `lo..=hi`, or what the key wants.
pub fn read<T: Num>(v: &str, lo: f32, hi: f32) -> Result<T, String> {
    match T::read(v) {
        Some(x) if (lo..=hi).contains(&x.value()) => Ok(x),
        _ => Err(format!(
            "wants {} from {lo} to {hi}",
            if T::WHOLE {
                "a whole number"
            } else {
                "a number"
            }
        )),
    }
}

/// A size table: its fields, and one of them set from a theme's text.
pub trait Table: Copy {
    const FIELDS: &'static [Field];
    fn set(&mut self, field: &str, v: &str) -> Result<(), String>;
    fn get(&self, field: &str) -> Option<f32>;
}

/// Declare a screen's size table: the struct, and for each field the limits a theme must stay
/// within. The numbers themselves stay in the screen's `const BIG`/`HUGE`.
macro_rules! size_table {
    (
        $(#[$m:meta])*
        $vis:vis struct $geo:ident {
            $( $(#[$fm:meta])* $f:ident : $ty:ident = $lo:literal ..= $hi:literal ),+ $(,)?
        }
    ) => {
        $(#[$m])*
        #[derive(Clone, Copy, Debug, PartialEq)]
        $vis struct $geo {
            $( $(#[$fm])* pub(crate) $f: $ty ),+
        }

        impl $crate::sizes::Table for $geo {
            const FIELDS: &'static [$crate::sizes::Field] = &[$(
                $crate::sizes::Field {
                    key: stringify!($f),
                    whole: <$ty as $crate::sizes::Num>::WHOLE,
                    lo: $lo as f32,
                    hi: $hi as f32,
                }
            ),+];

            fn set(&mut self, field: &str, v: &str) -> Result<(), String> {
                match field {
                    $( stringify!($f) => {
                        self.$f = $crate::sizes::read::<$ty>(v, $lo as f32, $hi as f32)?;
                        Ok(())
                    } )+
                    _ => Err(format!("has no field `{field}`")),
                }
            }

            fn get(&self, field: &str) -> Option<f32> {
                match field {
                    $( stringify!($f) => Some(<$ty as $crate::sizes::Num>::value(self.$f)), )+
                    _ => None,
                }
            }
        }
    };
}
pub(crate) use size_table;

const NOW_PLAYING: [&str; 3] = ["big", "crop", "huge"];
const BIG_HUGE: [&str; 2] = ["big", "huge"];

/// Every size table, with the active theme's numbers in it. `Default` is Cinder's.
#[derive(Clone, Debug, PartialEq)]
pub struct Sizes {
    /// `size.text`: every letter drawn from a font, in percent of the listener's Size.
    /// The rows follow ([`tall`], [`Sizes::shrink`]).
    pub(crate) text: i32,
    /// Now Playing at Big, Big with the cover cropped, and Huge.
    pub(crate) now_playing: [np5::Geo; 3],
    /// Now Playing's layout slots, by the same columns (`layout.<size>.<slot>`).
    pub(crate) np_slots: [np5::Slots; 3],
    /// The Library, and the pages and search that share its header, rows and return bar.
    pub(crate) library: [lib5::Geo; 2],
    /// `library` with Look ▸ Top bar on: the status bar above, the header 6 px shorter under it.
    /// Kept in step by [`Sizes::set`], so a theme's numbers carry over.
    pub(crate) library_bar: [lib5::Geo; 2],
    pub(crate) shelf: [shelf5::Geo; 2],
    /// The other screens' layout slots, at Big and Huge (`layout.<size>.<screen>.<part>`).
    pub(crate) lock: [crate::lock5::Slots; 2],
    pub(crate) ret: [crate::parts5::RetSlots; 2],
    pub(crate) rows: [crate::rows5::RowSlots; 2],
    pub(crate) places: [crate::sheet5::Grid; 2],
    /// A theme's own words and boxes (`decor`): Now Playing's columns, then the lock's Big and Huge.
    pub(crate) decor: [crate::decor::Decor; 3],
    pub(crate) lock_decor: [crate::decor::Decor; 2],
    /// The parts made of a theme's own pictures (`scene`), by Now Playing's columns.
    pub(crate) scene: [crate::scene::Scene; 3],
    /// `np.turn = left`: Now Playing on its side. `np.bar = hide`: no status bar over it.
    pub(crate) turned: bool,
    pub(crate) bar_hidden: bool,
}

fn with_bar(g: lib5::Geo) -> lib5::Geo {
    lib5::Geo {
        top: g.top + crate::chrome::STATUS_H,
        head_h: g.head_h - 6,
        ..g
    }
}

impl Default for Sizes {
    fn default() -> Self {
        Sizes {
            text: 100,
            now_playing: [np5::BIG, np5::BIG_CROP, np5::HUGE],
            np_slots: Default::default(),
            library: [lib5::BIG, lib5::HUGE],
            library_bar: [with_bar(lib5::BIG), with_bar(lib5::HUGE)],
            shelf: [shelf5::BIG, shelf5::HUGE],
            lock: Default::default(),
            ret: Default::default(),
            rows: Default::default(),
            places: [np5::Size::Big, np5::Size::Huge].map(crate::sheet5::Grid::of),
            decor: Default::default(),
            lock_decor: Default::default(),
            scene: Default::default(),
            turned: false,
            bar_hidden: false,
        }
    }
}

fn set_in<G: Table>(t: &mut [G], sizes: &[&str], rest: &str, v: &str) -> Result<(), String> {
    let Some((size, field)) = rest.split_once('.') else {
        return Err(format!("wants a size and a field: {}", sizes.join(" | ")));
    };
    let Some(i) = sizes.iter().position(|s| *s == size) else {
        return Err(format!("names size `{size}`: {}", sizes.join(" | ")));
    };
    t[i].set(field, v).map_err(|e| format!("{e}, got `{v}`"))
}

fn list<G: Table>(out: &mut Vec<Key>, table: &'static str, t: &[G], sizes: &[&'static str]) {
    for (g, size) in t.iter().zip(sizes) {
        for f in G::FIELDS {
            out.push(Key {
                key: format!("size.{table}.{size}.{}", f.key),
                default: g.get(f.key).unwrap_or_default(),
                field: *f,
            });
        }
    }
}

/// One theme key for a size, with Cinder's value: the list Flint and the editor check against.
#[derive(Clone, Debug)]
pub struct Key {
    pub key: String,
    pub default: f32,
    pub field: Field,
}

/// How small `size.text` goes. Never over 100: Huge is the way up, and pages leave no room past it.
pub const TEXT: std::ops::RangeInclusive<i32> = 70..=100;

/// The least a row shrinks to: a finger still hits it.
const ROW_MIN: i32 = 56;

/// A row of `h` px at the active theme's text size.
pub(crate) fn tall(h: i32) -> i32 {
    shrunk(h, crate::look::active().sizes.text)
}

fn shrunk(h: i32, pct: i32) -> i32 {
    (h * pct / 100).max(h.min(ROW_MIN))
}

/// The Library's heights at `pct` percent; its letters shrink where they are drawn. The return bar
/// stays: its words sit by its middle, and it is there to be hit.
fn smaller(g: lib5::Geo, pct: i32) -> lib5::Geo {
    if pct == 100 {
        return g;
    }
    let part = |v: i32| (v * pct + 50) / 100;
    // Letters round to whole pixels, so the second line keeps two more than its share.
    let line = (g.sub_base - g.title_base) * pct / 100 + 3;
    let row_h = shrunk(g.row_h, pct);
    lib5::Geo {
        head_h: shrunk(g.head_h, pct),
        chips_h: g.chips_h - 2 * (g.chip_h - shrunk(g.chip_h, pct)),
        chip_h: shrunk(g.chip_h, pct),
        row_h,
        // The arranged Library's bands.
        switch_h: shrunk(g.switch_h, pct),
        tabs_h: shrunk(g.tabs_h, pct),
        shuffle_h: shrunk(g.shuffle_h, pct),
        tools_h: shrunk(g.tools_h, pct),
        cover: part(g.cover),
        title_base: part(g.title_base),
        sub_base: part(g.title_base) + line,
        row_max: row_h + part(g.row_max - g.row_h),
        ..g
    }
}

impl Sizes {
    /// `size.text`, read before a theme's other lines, so those have the last word.
    pub(crate) fn shrink(&mut self, v: &str) -> Result<(), String> {
        let (lo, hi) = (*TEXT.start() as f32, *TEXT.end() as f32);
        let pct = read::<i32>(v, lo, hi).map_err(|e| format!("{e}, got `{v}`"))?;
        self.text = pct;
        self.library = self.library.map(|g| smaller(g, pct));
        self.library_bar = self.library.map(with_bar);
        Ok(())
    }

    /// `rest` is the key after `size.`: `<table>.<size>.<field>`.
    pub fn set(&mut self, rest: &str, v: &str) -> Result<(), String> {
        let (table, rest) = rest.split_once('.').unwrap_or((rest, ""));
        match table {
            "now_playing" => set_in(&mut self.now_playing, &NOW_PLAYING, rest, v),
            "library" => {
                set_in(&mut self.library, &BIG_HUGE, rest, v)?;
                self.library_bar = self.library.map(with_bar);
                Ok(())
            }
            "shelf" => set_in(&mut self.shelf, &BIG_HUGE, rest, v),
            _ => Err("names a table: now_playing | library | shelf".into()),
        }
    }

    /// `rest` is the key after `layout.`: `<size>.<slot>` for Now Playing, `<size>.<screen>.<part>`
    /// for the lock, the return bar (`return` alone is its height and edge), song rows and
    /// Places. `Ok(false)` is a key for a screen that has no slots yet.
    pub fn set_layout(&mut self, rest: &str, v: &str) -> Result<bool, String> {
        let Some((size, slot)) = rest.split_once('.') else {
            return Ok(false);
        };
        let (screen, part) = slot.split_once('.').unwrap_or((slot, ""));
        let other = matches!(screen, "lock" | "return" | "row" | "places");
        if size == "all" {
            if other {
                return Err("`all` is for Now Playing's parts: name `big` or `huge`".into());
            }
            for size in NOW_PLAYING {
                if !self.set_layout(&format!("{size}.{slot}"), v)? {
                    return Ok(false);
                }
            }
            return Ok(true);
        }
        let Some(i) = NOW_PLAYING.iter().position(|s| *s == size) else {
            return Ok(false);
        };
        if crate::decor::is(slot) {
            return self.decor[i].set(slot, v, self.turned).map(|_| true);
        }
        if crate::scene::is(slot) {
            return self.scene[i].set(slot, v, self.turned).map(|_| true);
        }
        if !other {
            return np5::slots::set(&mut self.now_playing[i], &mut self.np_slots[i], slot, v)
                .map(|_| true);
        }
        let Some(i) = BIG_HUGE.iter().position(|s| *s == size) else {
            return Err(format!("names size `{size}`: {}", BIG_HUGE.join(" | ")));
        };
        match screen {
            "lock" if crate::decor::is(part) => self.lock_decor[i].set(part, v, false)?,
            "lock" => crate::lock5::slots::set(&mut self.lock[i], part, v)?,
            "return" => {
                crate::parts5::ret::set(&mut self.library[i], &mut self.ret[i], part, v)?;
                self.library_bar = self.library.map(with_bar);
            }
            "row" => {
                crate::rows5::set(&mut self.library[i], &mut self.rows[i], part, v)?;
                self.library_bar = self.library.map(with_bar);
            }
            _ => crate::sheet5::grid::set(&mut self.places[i], part, v)?,
        }
        Ok(true)
    }

    /// The parts of Now Playing (or the lock) that a `layout.` key places at Big or Huge: each with
    /// its box and the line that puts it there. Feeding a line back gives the same box.
    pub fn parts(&self, lock: bool, huge: bool) -> Vec<(String, crate::slots::Spot)> {
        let size = if huge {
            np5::Size::Huge
        } else {
            np5::Size::Big
        };
        self.parts_of(lock, np5::shown(size, np5::Cover::Whole))
    }

    /// [`parts`](Self::parts) of Now Playing as `v` lays it out, the cropped cover's own column too.
    /// The lock has no such column: Big's.
    pub fn parts_of(&self, lock: bool, v: np5::Shown) -> Vec<(String, crate::slots::Spot)> {
        let i = usize::from(v.size == np5::Size::Huge);
        let (size, prefix, mut parts) = if lock {
            let g = &self.library[i];
            (
                BIG_HUGE[i],
                "lock.",
                crate::lock5::slots::lines(&self.lock[i], g.title_px, g.sub_px),
            )
        } else {
            let c = np5::col(v);
            (
                NOW_PLAYING[c],
                "",
                np5::slots::lines(&self.now_playing[c], &self.np_slots[c], v),
            )
        };
        // The boxes under everything come first: the editor puts later ones on top.
        let own = if lock {
            &self.lock_decor[i]
        } else {
            &self.decor[np5::col(v)]
        };
        let (boxes, words): (Vec<_>, Vec<_>) =
            (own.spots().into_iter()).partition(|s| crate::decor::BOXES.contains(&s.slot));
        // Turned, only words, boxes and the theme's own pictures are drawn.
        if !lock && self.turned {
            parts.clear();
        }
        parts.splice(0..0, boxes);
        if !lock {
            let scene = self.scene[np5::col(v)].spots(self.turned);
            let (pics, controls): (Vec<_>, Vec<_>) =
                (scene.into_iter()).partition(|s| s.slot.starts_with("pic."));
            parts.splice(0..0, pics);
            parts.extend(controls);
        }
        parts.extend(words);
        if !lock && v.small {
            parts = np5::slots::at_night(
                &self.now_playing[np5::col(v)],
                &self.np_slots[np5::col(v)],
                v,
                parts,
            );
            let key = |p: &crate::slots::Spot| match p.edit {
                crate::slots::Edit::Style => np5::slots::NIGHT_COVER.to_string(),
                _ => format!("layout.{size}.{}", p.slot),
            };
            return parts.into_iter().map(|p| (key(&p), p)).collect();
        }
        let key = |p: &crate::slots::Spot| format!("layout.{size}.{prefix}{}", p.slot);
        parts.into_iter().map(|p| (key(&p), p)).collect()
    }

    /// Whether the theme draws words of its own on any screen.
    pub fn has_words(&self) -> bool {
        (self.decor.iter().chain(&self.lock_decor)).any(|d| d.has_words())
    }

    /// Whether some words of the theme's own hold the live field `field`, on any screen.
    pub(crate) fn words_name(&self, field: &str) -> bool {
        (self.decor.iter().chain(&self.lock_decor)).any(|d| d.names(field))
            || self.scene.iter().any(|s| s.names(field))
    }

    /// Every size key, in order, with Cinder's value and its limits.
    pub fn keys() -> Vec<Key> {
        let d = Sizes::default();
        let mut out = Vec::new();
        list(&mut out, "now_playing", &d.now_playing, &NOW_PLAYING);
        list(&mut out, "library", &d.library, &BIG_HUGE);
        list(&mut out, "shelf", &d.shelf, &BIG_HUGE);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cinder_s_own_numbers_are_within_their_limits() {
        for k in Sizes::keys() {
            let f = k.field;
            assert!(
                (f.lo..=f.hi).contains(&k.default),
                "{} = {} is outside {}..={}",
                k.key,
                k.default,
                f.lo,
                f.hi
            );
        }
    }

    /// `size.text`: the letters and the rows shrink together, a theme's own number for a row wins
    /// wherever its line stands, and nothing goes past what the pages have room for.
    #[test]
    fn a_theme_s_text_size_takes_the_rows_along() {
        let _scale = crate::text::scale_guard();
        let theme = |body: &str| crate::look::DataLook::parse_lenient("small", body);
        let (d, errs) = theme("name = Small\nformat = 2\nsize.text = 75 # a comment\n");
        assert!(errs.is_empty(), "{errs:?}");
        assert_eq!(
            [&d.sizes.library[0], &d.sizes.library[1]].map(|g| g.row_h),
            [66, 78]
        );
        assert_eq!(d.sizes.library_bar[0].row_h, 66);
        crate::look::with_active(&d, || {
            assert_eq!(crate::text::scaled(28.0), 21.0);
            assert_eq!(crate::text::scaled(15.0), 13.0, "still to be read");
            assert_eq!([tall(84), tall(64), tall(40)], [63, 56, 40]);
        });
        assert_eq!((crate::text::scaled(28.0), tall(84)), (28.0, 84));
        let (d, errs) =
            theme("name = S\nformat = 2\nsize.library.big.row_h = 90\nsize.text = 75\n");
        assert!(errs.is_empty(), "{errs:?}");
        assert_eq!(d.sizes.library[0].row_h, 90);
        for bad in ["69", "101", "80.5", "small", ""] {
            let (d, errs) = theme(&format!("name = S\nformat = 2\nsize.text = {bad}\n"));
            assert_eq!((errs.len(), d.sizes.text), (1, 100), "`{bad}`: {errs:?}");
        }
        // Whatever the theme says, Cinder's numbers stay within the editor's limits.
        for pct in TEXT {
            for g in [lib5::BIG, lib5::HUGE].map(|g| smaller(g, pct)) {
                for f in lib5::Geo::FIELDS {
                    let v = g.get(f.key).unwrap();
                    assert!((f.lo..=f.hi).contains(&v), "{pct} %: {} = {v}", f.key);
                }
            }
        }
    }

    /// Rounding must not push a row's two lines into each other at any size (92 % did).
    #[test]
    fn long_and_tall_names_fit_at_every_text_size() {
        let _scale = crate::text::scale_guard();
        for pct in [70, 75, 82, 88, 92, 96] {
            let body = format!("name = S\nformat = 2\nsize.text = {pct}\n");
            let (d, _) = crate::look::DataLook::parse_lenient("small", &body);
            assert_eq!(crate::hostile::check(d), [""; 0], "{pct} %");
        }
    }

    /// The line each part reports puts it back where it is: for every shipped theme, both sizes.
    #[test]
    fn a_part_s_line_gives_the_same_box_back() {
        for d in crate::look::builtins() {
            for (lock, huge) in [(false, false), (false, true), (true, false), (true, true)] {
                let before = d.sizes.parts(lock, huge);
                assert!(!before.is_empty());
                for (key, p) in &before {
                    let mut s = d.sizes.clone();
                    let rest = key.strip_prefix("layout.").unwrap();
                    assert_eq!(
                        s.set_layout(rest, &p.value),
                        Ok(true),
                        "{}: {key} = {}",
                        d.id,
                        p.value
                    );
                    assert_eq!(s.parts(lock, huge), before, "{}: {key} = {}", d.id, p.value);
                }
            }
        }
    }

    #[test]
    fn a_size_key_sets_one_number_in_one_column() {
        let mut s = Sizes::default();
        s.set("now_playing.huge.title_px", "40").unwrap();
        assert_eq!(s.now_playing[2].title_px, 40.0);
        assert_eq!(s.now_playing[0], np5::BIG);
        s.set("library.big.row_h", "96").unwrap();
        assert_eq!(s.library[0].row_h, 96);
    }

    #[test]
    fn the_top_bar_table_follows_the_library_s() {
        let mut s = Sizes::default();
        let bar = crate::chrome::STATUS_H;
        assert_eq!(s.library_bar[0].top, lib5::BIG.top + bar);
        assert_eq!(s.library_bar[1].head_h, lib5::HUGE.head_h - 6);
        s.set("library.huge.head_h", "80").unwrap();
        assert_eq!(s.library_bar[1].head_h, 74);
        assert_eq!(s.library_bar[1].row_h, s.library[1].row_h);
    }

    #[test]
    fn a_bad_size_key_says_what_it_wants() {
        let mut s = Sizes::default();
        let e = |s: &mut Sizes, k, v| s.set(k, v).unwrap_err();
        assert!(e(&mut s, "nope.big.x", "1").contains("now_playing | library | shelf"));
        assert!(e(&mut s, "library.small.row_h", "1").contains("big | huge"));
        assert!(e(&mut s, "library.big.wat", "1").contains("no field `wat`"));
        assert!(e(&mut s, "library.big.row_h", "9.5").contains("a whole number"));
        assert!(e(&mut s, "library.big.row_h", "9999").contains("got `9999`"));
        assert!(e(&mut s, "now_playing.big.title_px", "NaN").contains("a number"));
        assert_eq!(s, Sizes::default());
    }
}
