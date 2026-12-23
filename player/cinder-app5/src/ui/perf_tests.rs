//! How often a frame asks for memory when little or nothing changed. A page's second frame, and one
//! while a finger drags it, have a ceiling: about a quarter over what they took when it was set.
//! `cargo test --release -p cinder-app5 a_second_frame -- --nocapture` prints the table.

use super::scene_tests::{bt_devices, in_child, player, reset, snapshot, CHILD};
use super::*;
use crate::{bt, sound, wifi};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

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
