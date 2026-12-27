//! Present thread — overlaps rasterization with presentation.
//!
//! WHY: a frame costs raster (~16.2 ms) + present (~16.6 ms software blit+flip) and the two were
//! serial, so the pump could never beat ~33 ms/frame ≈ 30 fps (measured, `cinder-probe --bench`).
//! Neither half is easy to make much cheaper — the present is vsync/ioctl-bound — but they use
//! different resources (CPU raster vs display DMA/ioctl wait), so running them on two threads makes
//! the frame cost max(raster, present) ≈ 16.6 ms ≈ 60 fps, with no change to what is drawn.
//!
//! SHAPE: a single-slot handoff, not a queue. The render thread finishes a frame and `submit`s it
//! by SWAPPING its canvas buffer with a recycled one (no copy, no allocation after the first two
//! frames — allocation churn has already caused one on-device OOM abort). The present thread takes
//! the frame, releases the slot immediately (that release is the parallelism), pushes pixels, then
//! recycles the buffer. Steady state is exactly 3 buffers: the canvas, one in flight, one spare.
//!
//! ESCAPE-LADDER CONTRACT (do not weaken):
//!  - `submit` BLOCKS while the previous frame is still queued. Normally that wait is
//!    (present − raster) ≈ sub-millisecond; but if the present thread ever wedges (driver hang —
//!    the class of failure that froze the panel on 2026-07-26), the NEXT submit blocks forever and
//!    the shell's per-frame `alarm(8)` watchdog fires → _exit → launcher bad-boot counter → stock.
//!    A dropping/replacing queue would instead let the app run "healthy" over a frozen panel,
//!    which is exactly the hole that disabled rung 1 of the ladder once already.
//!  - `FRAMES_PRESENTED` increments only AFTER a present call returns (pixels pushed, ioctl
//!    done). The shell gates its "first frame painted" health signal on that counter, so an
//!    async present can never claim health for a frame that hasn't reached the glass.
//!
//! The presenter is constructed on the present thread (`start` takes an opener closure), so a
//! failed open is reported before any frame is queued.
//!
//! Escape: `/contents/cinder_nothread` (or `CINDER_NOTHREAD=1`) keeps the old synchronous present
//! (see `cinder_render_init`) — strictly less machinery, per the ladder rule.

use crate::display::FRAMES_PRESENTED;
use std::ops::Range;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{Arc, Condvar, Mutex};

/// The present thread's id and that of the thread that last asked for [`smooth`], 0 for none.
static PRESENTER: AtomicI32 = AtomicI32::new(0);
static DRAWER: AtomicI32 = AtomicI32::new(0);

fn thread_id() -> i32 {
    // SAFETY: no arguments, cannot fail. (glibc 2.23 has no gettid of its own.)
    unsafe { libc::syscall(libc::SYS_gettid) as i32 }
}

/// Sony's sound thread runs at nice -15 and takes the core for some 40 ms, three times a second:
/// with everything else at 0, a moving picture stops each time (2026-12-23). A little under it, the
/// screen gets a third of the core meanwhile, and the sound card holds 700 ms or more.
const SMOOTH_NICE: i32 = -12;

/// Give the calling thread its place in the queue for the processor: -20 is first, 0 is usual. The
/// player lets any program ask (RLIMIT_NICE 40). Threads and programs it starts begin at 0 again.
pub fn renice(nice: i32) {
    renice_thread(0, nice);
}

fn renice_thread(tid: i32, nice: i32) {
    const SCHED_RESET_ON_FORK: libc::c_int = 0x4000_0000;
    // SAFETY: two plain system calls on a thread id; a refusal leaves things as they were.
    unsafe {
        let normal: libc::sched_param = std::mem::zeroed();
        libc::sched_setscheduler(tid, libc::SCHED_OTHER | SCHED_RESET_ON_FORK, &normal);
        libc::setpriority(libc::PRIO_PROCESS, tid as _, nice);
    }
}

/// Smooth motion from now until it is turned off, for the thread that asks, which draws, and the
/// present thread. Only for a picture that moves by itself and a sound with a long buffer: not
/// Bluetooth. Any thread may turn it off. Costs a swap when nothing changes.
pub fn smooth(on: bool) {
    static ON: AtomicBool = AtomicBool::new(false);
    if ON.swap(on, Ordering::Relaxed) == on {
        return;
    }
    if on {
        DRAWER.store(thread_id(), Ordering::Relaxed);
    }
    for tid in [&DRAWER, &PRESENTER].map(|t| t.load(Ordering::Relaxed)) {
        if tid != 0 {
            renice_thread(tid, if on { SMOOTH_NICE } else { 0 });
        }
    }
}

/// Anything that can push a finished frame to the panel. `Framebuffer` on device; mocks in the
/// tests below.
pub trait PresentTarget: Send {
    /// Only `rows` of `buf` are this frame's; the others are an old one's and stay as they show.
    fn present(&mut self, buf: &[u32], rows: Range<usize>);
}

pub struct PresentThread {
    shared: Arc<Shared>,
    handle: Option<std::thread::JoinHandle<()>>,
}

struct Shared {
    slot: Mutex<Slot>,
    cv: Condvar,
}

#[derive(Default)]
struct Slot {
    /// A finished frame waiting for the present thread (depth 1 — see module doc).
    frame: Option<(Vec<u32>, Range<usize>)>,
    /// A recycled buffer for the next submit's swap.
    spare: Option<Vec<u32>>,
    shutdown: bool,
}

impl PresentThread {
    /// Spawn the thread and construct the presenter on it. Blocks until the
    /// opener reports; a failed open joins the thread and returns its error, so the caller can
    /// fall back exactly as if it had called the opener itself.
    pub fn start<P, F>(open: F) -> Result<PresentThread, String>
    where
        P: PresentTarget + 'static,
        F: FnOnce() -> Result<P, String> + Send + 'static,
    {
        let shared = Arc::new(Shared {
            slot: Mutex::new(Slot::default()),
            cv: Condvar::new(),
        });
        let sh = shared.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        let handle = std::thread::Builder::new()
            .name("cinder-present".into())
            .spawn(move || {
                PRESENTER.store(thread_id(), Ordering::Relaxed);
                let mut presenter = match open() {
                    Ok(p) => {
                        let _ = tx.send(Ok(()));
                        p
                    }
                    Err(e) => {
                        let _ = tx.send(Err(e));
                        return;
                    }
                };
                loop {
                    let (buf, rows) = {
                        let mut g = sh.slot.lock().unwrap();
                        loop {
                            if let Some(b) = g.frame.take() {
                                break b;
                            }
                            if g.shutdown {
                                return;
                            }
                            g = sh.cv.wait(g).unwrap();
                        }
                    };
                    // Slot is free NOW — wake a blocked submit before the (slow) present, so the
                    // render thread rasterizes the next frame while this one goes to the panel.
                    sh.cv.notify_all();
                    presenter.present(&buf, rows);
                    FRAMES_PRESENTED.fetch_add(1, Ordering::SeqCst);
                    sh.slot.lock().unwrap().spare = Some(buf);
                    sh.cv.notify_all(); // wakes wait_presented
                }
            })
            .map_err(|e| format!("spawn present thread: {e}"))?;
        match rx.recv() {
            Ok(Ok(())) => Ok(PresentThread {
                shared,
                handle: Some(handle),
            }),
            Ok(Err(e)) => {
                let _ = handle.join();
                Err(e)
            }
            Err(_) => Err("present thread died during presenter init".into()),
        }
    }

    /// Hand a finished frame over by swapping `canvas_buf` with a recycled buffer. The swapped-in
    /// buffer holds a stale frame, which is fine: every screen render begins with a full
    /// `c.fill(bg)` (the same invariant the reused-canvas optimisation already relies on), and of a
    /// frame that draws only some `rows` only those are shown.
    ///
    /// Blocks while the previous frame is still queued — that backpressure is the escape-ladder
    /// contract (module doc), not an implementation convenience.
    pub fn submit(&self, canvas_buf: &mut Vec<u32>, rows: Range<usize>) {
        let mut g = self.shared.slot.lock().unwrap();
        while g.frame.is_some() && !g.shutdown {
            g = self.shared.cv.wait(g).unwrap();
        }
        if g.shutdown {
            return;
        }
        let mut buf = g
            .spare
            .take()
            .unwrap_or_else(|| vec![0u32; canvas_buf.len()]);
        if buf.len() != canvas_buf.len() {
            buf.resize(canvas_buf.len(), 0);
        }
        std::mem::swap(canvas_buf, &mut buf);
        g.frame = Some((buf, rows));
        drop(g);
        self.shared.cv.notify_all();
    }

    /// Block until at least `target` frames have completed presentation. Used by the bench to
    /// time the true present cost through the thread, and available to anything that must know
    /// pixels reached the panel (not just that a frame was submitted).
    pub fn wait_presented(&self, target: u64) {
        let mut g = self.shared.slot.lock().unwrap();
        while FRAMES_PRESENTED.load(Ordering::SeqCst) < target && !g.shutdown {
            g = self.shared.cv.wait(g).unwrap();
        }
    }
}

impl Drop for PresentThread {
    fn drop(&mut self) {
        {
            self.shared.slot.lock().unwrap().shutdown = true;
        }
        self.shared.cv.notify_all();
        if let Some(h) = self.handle.take() {
            let _ = h.join(); // the presenter drops on its own thread
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    /// Records every presented frame's first pixel. `delay_ms` simulates a slow present so the
    /// backpressure path is exercised. NOTE: FRAMES_PRESENTED is process-global and other tests
    /// (or parallel test threads) bump it too, so all assertions here use this mock's own state.
    struct Mock {
        seen: Arc<Mutex<Vec<u32>>>,
        count: Arc<AtomicUsize>,
        delay_ms: u64,
    }

    impl PresentTarget for Mock {
        fn present(&mut self, buf: &[u32], _rows: Range<usize>) {
            if self.delay_ms > 0 {
                std::thread::sleep(std::time::Duration::from_millis(self.delay_ms));
            }
            self.seen.lock().unwrap().push(buf[0]);
            self.count.fetch_add(1, Ordering::SeqCst);
        }
    }

    fn wait_count(count: &AtomicUsize, want: usize) {
        let t0 = std::time::Instant::now();
        while count.load(Ordering::SeqCst) < want {
            assert!(t0.elapsed().as_secs() < 5, "present thread never caught up");
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }

    /// On for the thread that draws, off again from any other, as the screen going dark needs.
    #[test]
    fn smooth_motion_is_turned_off_from_another_thread() {
        // SAFETY: reads a number.
        let nice = |tid| unsafe { libc::getpriority(libc::PRIO_PROCESS, tid as _) };
        std::thread::spawn(move || {
            let me = thread_id();
            smooth(true);
            // A computer may refuse the raise itself; the player does not.
            assert!([0, SMOOTH_NICE].contains(&nice(me)));
            assert_eq!(DRAWER.load(Ordering::Relaxed), me);
            std::thread::spawn(|| smooth(false)).join().unwrap();
            assert_eq!(nice(me), 0);
        })
        .join()
        .unwrap();
    }

    #[test]
    fn frames_flow_through_in_order() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let count = Arc::new(AtomicUsize::new(0));
        let (s2, c2) = (seen.clone(), count.clone());
        let t = PresentThread::start(move || {
            Ok(Mock {
                seen: s2,
                count: c2,
                delay_ms: 0,
            })
        })
        .unwrap();
        let mut canvas = vec![0u32; 64];
        for v in [11u32, 22, 33] {
            canvas[0] = v;
            t.submit(&mut canvas, 0..1);
        }
        wait_count(&count, 3);
        assert_eq!(*seen.lock().unwrap(), vec![11, 22, 33]);
    }

    /// Depth-1 handoff: with a slow present, submits must block rather than drop — losing frames
    /// would be a display glitch, and NOT blocking would break the watchdog contract.
    #[test]
    fn backpressure_blocks_instead_of_dropping() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let count = Arc::new(AtomicUsize::new(0));
        let (s2, c2) = (seen.clone(), count.clone());
        let t = PresentThread::start(move || {
            Ok(Mock {
                seen: s2,
                count: c2,
                delay_ms: 40,
            })
        })
        .unwrap();
        let mut canvas = vec![0u32; 64];
        let t0 = std::time::Instant::now();
        for v in 1..=4u32 {
            canvas[0] = v;
            t.submit(&mut canvas, 0..1);
        }
        // 4 submits against a 40 ms present: at least two must have waited for the pipe to drain.
        assert!(
            t0.elapsed().as_millis() >= 60,
            "submits did not backpressure"
        );
        wait_count(&count, 4);
        assert_eq!(
            *seen.lock().unwrap(),
            vec![1, 2, 3, 4],
            "a frame was dropped"
        );
    }

    #[test]
    fn drop_joins_cleanly_mid_present() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let count = Arc::new(AtomicUsize::new(0));
        let t = PresentThread::start(move || {
            Ok(Mock {
                seen,
                count,
                delay_ms: 30,
            })
        })
        .unwrap();
        let mut canvas = vec![7u32; 64];
        t.submit(&mut canvas, 0..1);
        drop(t); // joins; must not hang or panic while the mock sleeps
    }

    #[test]
    fn failed_open_propagates_error() {
        let r = PresentThread::start(|| Err::<Mock, String>("no display for you".into()));
        match r {
            Err(e) => assert!(e.contains("no display")),
            Ok(_) => panic!("open error was swallowed"),
        }
    }
}
