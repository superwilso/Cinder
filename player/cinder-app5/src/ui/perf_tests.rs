//! How often a frame asks for memory when little or nothing changed. A page's second frame, and one
//! while a finger drags it, have a ceiling: about a quarter over what they took when it was set.
//! `cargo test --release -p cinder-app5 a_second_frame -- --nocapture` prints the table.

use super::scene_tests::{bt_devices, in_child, player, reset, snapshot, CHILD, STILL};
use super::*;
use crate::{bt, sound, wifi};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::atomic::Ordering;

thread_local! {
    static ASKED: Cell<u64> = const { Cell::new(0) };
}

/// The system's allocator, counting what each thread asks of it.
struct Counting;

impl Counting {
    fn count() {
        // `try_with`: a thread on its way out still allocates.
        let _ = ASKED.try_with(|n| n.set(n.get() + 1));
    }
}

// SAFETY: every call is passed to `System` as it came.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        Self::count();
        System.alloc(l)
    }
    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
        Self::count();
        System.alloc_zeroed(l)
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, size: usize) -> *mut u8 {
        Self::count();
        System.realloc(p, l, size)
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        System.dealloc(p, l)
    }
}

#[global_allocator]
static COUNTING: Counting = Counting;

/// One draw: what it asked for, and how long it took.
fn frame(u: &mut Ui, s: &Arc<Snapshot>) -> (u64, u128) {
    let (t0, before) = (Instant::now(), ASKED.with(Cell::get));
    u.draw(s);
    let n = ASKED.with(Cell::get) - before;
    (n, t0.elapsed().as_micros())
}

#[test]
#[ignore = "a_second_frame_asks_for_little_memory runs it in a process of its own"]
fn perf_worker() {
    if std::env::var_os(CHILD).is_none() {
        return;
    }
    let dir = std::env::temp_dir().join(format!("app5-perf-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let base = Arc::new(snapshot());
    let album = pages::album_of(&base.library.songs[0]);
    let pages: [(&str, Screen, u64); 18] = [
        ("sound main", Screen::Sound(sound::Page::Main), 130),
        ("sound dac", Screen::Sound(sound::Page::Dac), 66),
        ("bt main", Screen::Bt(bt::Page::Main), 251),
        ("bt devices (forget)", Screen::Bt(bt::Page::Forget), 118),
        ("wifi main", Screen::Wifi(wifi::Page::Main), 183),
        (
            "server folder of 200",
            Screen::Wifi(wifi::Page::Folder(1)),
            1350,
        ),
        ("usb storage", Screen::Usb, 66),
        ("fm", Screen::Fm, 99),
        ("usb-dac", Screen::UsbDac, 80),
        ("books", Screen::Books, 104),
        ("rules", Screen::Rules, 144),
        ("settings all", Screen::Settings(Group::All), 168),
        ("settings look", Screen::Settings(Group::Look), 138),
        ("settings playback", Screen::Settings(Group::Playback), 88),
        ("library songs", Screen::Library, 268),
        ("up next", Screen::UpNext, 180),
        ("album page", Screen::Page(album), 253),
        ("now playing", Screen::NowPlaying, 125),
    ];
    println!(
        "{:22}{:>9}{:>8}{:>9}{:>8}{:>9}{:>8}",
        "page (big)", "still", "us", "again", "us", "drag 7", "us"
    );
    let mut moved = Vec::new();
    let mut over = Vec::new();
    for (name, screen, ceiling) in pages {
        let _turn = reset(&dir);
        bt_devices();
        unsafe { wifi::cinder_set_wifi_status(c"state=connected\n".as_ptr(), c"".as_ptr()) };
        crate::servers::fake_folder(200);
        let mut u = player(Size::Big, &base);
        u.screen = screen;
        for _ in 0..4 {
            u.draw(&base);
        }
        let (a, b) = (frame(&mut u, &base), frame(&mut u, &base));
        u.drag(7);
        let d = frame(&mut u, &base);
        println!(
            "{name:22}{:>9}{:>8}{:>9}{:>8}{:>9}{:>8}",
            a.0, a.1, b.0, b.1, d.0, d.1
        );
        if a.0 != b.0 {
            moved.push(name);
        }
        for (what, n) in [("unchanged", b.0), ("dragged", d.0)] {
            if n > ceiling {
                over.push(format!("{name}, {what}: {n} requests, ceiling {ceiling}"));
            }
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
    assert!(moved.is_empty(), "two unchanged frames differ: {moved:?}");
    assert!(over.is_empty(), "a frame asks for more: {over:#?}");
}

#[test]
fn a_second_frame_asks_for_little_memory() {
    print!("{}", in_child("ui::perf_tests::perf_worker"));
}

/// A key typed in Search looks at every song: it must not ask for memory for each.
#[test]
fn a_key_in_search_asks_for_no_memory_per_song() {
    let mut lib = cinder_ui::Library::sample();
    let some = lib.songs.clone();
    while lib.songs.len() < 2000 {
        lib.songs.extend_from_slice(&some);
    }
    for q in ["o", "zzz of"] {
        let before = ASKED.with(Cell::get);
        std::hint::black_box(cinder_ui::type5::results(&lib, q));
        let n = ASKED.with(Cell::get) - before;
        assert!(n < 100, "{q:?}: {n} requests for {} songs", lib.songs.len());
    }
}

/// What a frame of the reels' rows may ask for, per cent of a whole frame's.
const REELS_PCT: u64 = 60;

#[test]
#[ignore = "run by a_frame_of_a_few_rows_shows_the_same_and_costs_less, in a process of its own"]
fn band_worker() {
    if std::env::var_os(CHILD).is_none() {
        return;
    }
    let dir = std::env::temp_dir().join(format!("app5-band-{}", std::process::id()));
    let _turn = reset(&dir);
    cinder_ui::hide5::set_bar(0);
    // The visualiser's still shape must not move with the clock between two draws.
    STILL.store(true, Ordering::SeqCst);
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../cinder-ui/themes-bundle");
    let decode = cinder_core::png_rgba::decode_png_rgba;
    let builtins = cinder_ui::palette::builtins();
    let (themes, bad) = cinder_ui::look::read_folder(std::path::Path::new(root), &builtins, decode);
    assert!(bad.is_empty() && !themes.is_empty(), "{bad:?}");
    let s = Arc::new(snapshot());
    for theme in themes {
        let id = theme.id.clone();
        cinder_ui::look::set_active(theme);
        for size in [Size::Big, Size::Huge] {
            let mut u = player(size, &s);
            u.screen = Screen::NowPlaying;
            u.draw(&s);
            let (first, _) = frame(&mut u, &s);
            let whole = u.canvas.buf.clone();
            let (sc, turned) = cinder_ui::scene::here(u.np());
            let parts = [sc.moving_rows(turned), sc.viz_rows(turned)];
            let strips = (0..800).step_by(23).map(|y| Some((y, (y + 23).min(800))));
            for rows in parts.into_iter().chain(strips).flatten() {
                u.canvas.buf.fill(0x00ff_00ff);
                u.canvas.set_band(Some(rows));
                let (n, _) = frame(&mut u, &s);
                u.canvas.set_band(None);
                let at = rows.0 as usize * 480..rows.1 as usize * 480;
                assert!(
                    u.canvas.buf[at.clone()] == whole[at],
                    "{id}: rows {rows:?} differ from a whole frame's"
                );
                if id == "cassette-deck" && parts[0] == Some(rows) {
                    println!("{id}: a whole frame {first} requests, the reels' rows {n}");
                    assert!(n * 100 < first * REELS_PCT, "{n} of {first}");
                }
            }
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// The moving parts of a theme are drawn a few rows at a time, many times a second.
#[test]
fn a_frame_of_a_few_rows_shows_the_same_and_costs_less() {
    print!("{}", in_child("ui::perf_tests::band_worker"));
}

#[test]
#[ignore = "run by a_band_frame_does_not_put_off_a_sliding_title, in a process of its own"]
fn slide_worker() {
    if std::env::var_os(CHILD).is_none() {
        return;
    }
    let dir = std::env::temp_dir().join(format!("app5-slide-{}", std::process::id()));
    let _turn = reset(&dir);
    cinder_ui::hide5::set_bar(0);
    // A long title under the reels' rows, and a short slide inside them.
    let theme = dir.join("themes/slides");
    std::fs::create_dir_all(&theme).unwrap();
    let bundled = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../cinder-ui/themes-bundle/cassette-deck"
    );
    for png in ["count.png", "hub.png"] {
        std::fs::copy(format!("{bundled}/{png}"), theme.join(png)).unwrap();
    }
    let conf = "name = Slides\nformat = 2\n\
        sheet.count = count.png\nsheet.count.cells = 28x46 0123456789:\nsheet.hub = hub.png\n\
        layout.all.page = none\nlayout.all.title = none\n\
        layout.all.pic.1 = 0,200 56x56 sheet hub turn 33\n\
        layout.all.letters.1 = 80,205 w124 sheet count size 46 slide \"{played}\"\n\
        layout.all.text.1 = 20,600 w300 size 32 \"{title}\"\n";
    std::fs::write(theme.join("theme.conf"), conf).unwrap();
    let decode = cinder_core::png_rgba::decode_png_rgba;
    let builtins = cinder_ui::palette::builtins();
    let (mut themes, bad) = cinder_ui::look::read_folder(&dir.join("themes"), &builtins, decode);
    assert!(bad.is_empty(), "{bad:?}");
    cinder_ui::look::set_active(themes.remove(0));
    let mut s = snapshot();
    s.title = "A title far too long for its box, so it slides along and back again".into();
    s.elapsed = "88:88".into();
    let s = Arc::new(s);
    let mut u = player(Size::Big, &s);
    u.screen = Screen::NowPlaying;
    // 2.1 s in: the title is on its way, the letters wait at their far end for 1.4 s more.
    let draw = |u: &mut Ui, rows| {
        cinder_ui::widgets::set_marquee_ms(2100);
        u.canvas.set_band(rows);
        u.draw(&s);
        u.canvas.set_band(None);
    };
    u.title_slides();
    draw(&mut u, None);
    u.title_slides();
    let rows = cinder_ui::scene::here(u.np()).0.moving_rows(false);
    assert!(rows.is_some());
    draw(&mut u, rows);
    u.title_slides();
    std::thread::sleep(std::time::Duration::from_millis(80));
    assert!(u.title_slides(), "the title's next frame is overdue");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A frame of the reels' rows says when its own lines move next, not when the others do.
#[test]
fn a_band_frame_does_not_put_off_a_sliding_title() {
    in_child("ui::perf_tests::slide_worker");
}
