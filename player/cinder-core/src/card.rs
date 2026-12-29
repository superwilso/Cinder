//! The SD card's size and free space, asked for in the background and read without waiting.
//!
//! An exFAT card is served by a program of its own (FUSE). While Sony's scanner reads the whole card,
//! which it does after every USB session, that program can leave one `statvfs` unanswered for longer
//! than the 8 s the render thread is given, and the watchdog then ends Cinder (#83). So nothing on
//! that thread asks the card: it calls [`ask`], and shows what [`space`] last heard.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};

/// Where the player mounts the card.
pub const DIR: &str = "/contents_ext";

static SEEN: Mutex<(i32, i32)> = Mutex::new((0, 0));
static ASKING: AtomicBool = AtomicBool::new(false);
static REV: AtomicU64 = AtomicU64::new(0);

fn seen() -> MutexGuard<'static, (i32, i32)> {
    SEEN.lock().unwrap_or_else(|e| e.into_inner())
}

/// (total, free) MB as last heard; (0, 0) before the first answer and without a card.
pub fn space() -> (i32, i32) {
    *seen()
}

/// Bumped when an answer differs from the one before.
pub fn rev() -> u64 {
    REV.load(Ordering::SeqCst)
}

/// Ask the card again. Returns at once; a question still open is not asked twice.
pub fn ask() {
    ask_with(|| crate::library::statvfs_mb(DIR));
}

/// [`ask`] with another way to read the card (the tests').
pub fn ask_with(read: impl FnOnce() -> (i32, i32) + Send + 'static) {
    if ASKING.swap(true, Ordering::SeqCst) {
        return;
    }
    let spawned = std::thread::Builder::new()
        .name("cinder-card".into())
        .spawn(move || {
            let got = read();
            let was = std::mem::replace(&mut *seen(), got);
            ASKING.store(false, Ordering::SeqCst);
            if was != got {
                REV.fetch_add(1, Ordering::SeqCst);
            }
        });
    if spawned.is_err() {
        ASKING.store(false, Ordering::SeqCst);
    }
}

/// [`space`] for the shell, and [`rev`] as the result.
///
/// # Safety
/// `total_mb` and `free_mb` are NULL or point to an int.
#[no_mangle]
pub unsafe extern "C" fn cinder_card_space(
    total_mb: *mut libc::c_int,
    free_mb: *mut libc::c_int,
) -> libc::c_int {
    let rev = rev();
    let (total, free) = space();
    if let Some(t) = total_mb.as_mut() {
        *t = total;
    }
    if let Some(f) = free_mb.as_mut() {
        *f = free;
    }
    rev as libc::c_int
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;
    use std::time::{Duration, Instant};

    fn wait_for(rev_was: u64) {
        let t0 = Instant::now();
        while rev() == rev_was {
            assert!(t0.elapsed() < Duration::from_secs(10), "no answer");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    #[test]
    fn a_card_that_does_not_answer_keeps_nobody_waiting() {
        let was = rev();
        ask_with(|| (244_384, 200_000));
        wait_for(was);

        let was = rev();
        let (answer, card) = channel();
        ask_with(move || card.recv().unwrap());
        // The card is silent: the last answer stands, and a second question is not put beside it.
        ask_with(|| panic!("asked twice"));
        let (mut total, mut free) = (0, 0);
        assert_eq!(
            unsafe { cinder_card_space(&mut total, &mut free) },
            was as i32
        );
        assert_eq!((total, free), (244_384, 200_000));

        answer.send((244_384, 199_000)).unwrap();
        wait_for(was);
        assert_eq!(space(), (244_384, 199_000));

        // Taken out: no card, and it can be asked again.
        let was = rev();
        ask_with(|| (0, 0));
        wait_for(was);
        assert_eq!(space(), (0, 0));
    }
}
