//! The Lyrics screen: the words as laid out, the line being sung, drawing, drags and taps.

use super::*;
use cinder_ui::lyrics::Lyrics;
use std::sync::Weak;

pub(super) struct LyricsUi {
    /// The words as laid out (for which lyrics, at which size), the line shown, and whether the
    /// list follows the song. The `Weak` keeps the next words off the old ones' address.
    pub(super) words: Option<(Weak<Lyrics>, Size, lyr5::Laid)>,
    pub(super) line: Option<usize>,
    pub(super) follow: bool,
    /// A tapped timed lyric, in ms: `scrub_end` hands it to the shell once.
    pub(super) seek: Option<i32>,
}

impl Default for LyricsUi {
    fn default() -> LyricsUi {
        LyricsUi {
            words: None,
            line: None,
            follow: true,
            seek: None,
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_lyrics(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    s: &Snapshot,
    size: Size,
    lyr: &LyricsUi,
    at: i32,
    now: &lib5::Playing,
) {
    let l = lyr.words.as_ref().map(|w| &w.2);
    lyr5::render(c, t, f, &s.thumbs, size, l, lyr.line, at, now);
}

impl Ui {
    /// The words of the song playing, the line it is on, and the scroll that shows it.
    pub(super) fn settle_lyrics(&mut self, s: &Snapshot) {
        let now = s.lyrics.as_ref().map(|l| (Arc::as_ptr(l), self.size));
        if self.lyr.words.as_ref().map(|w| (w.0.as_ptr(), w.1)) != now {
            self.lyr.words = s.lyrics.as_ref().map(|l| {
                let laid = lyr5::lay(&self.fonts, &self.theme, self.size, l);
                (Arc::downgrade(l), self.size, laid)
            });
            (self.page_scroll, self.lyr.follow) = (0, true);
        }
        self.lyr.line = s.lyrics.as_ref().and_then(|l| l.current(s.now_ms()));
        if let (true, Some(i), Some(w)) = (self.lyr.follow, self.lyr.line, &self.lyr.words) {
            self.page_scroll = w.2.follow(self.size, i);
        }
    }

    pub(super) fn tap_lyrics(&mut self, x: i32, y: i32) -> i32 {
        let l = self.lyr.words.as_ref().map(|w| &w.2);
        match lyr5::hit(self.size, l, self.page_scroll, x, y) {
            Some(LyrHit::Back) => self.back(),
            Some(LyrHit::Return) => self.go(Screen::NowPlaying),
            Some(LyrHit::PlayPause) => return self.play_pause(),
            Some(LyrHit::Line(i)) => {
                self.lyr.follow = true;
                let at = self
                    .snap
                    .lyrics
                    .as_ref()
                    .and_then(|l| l.lines.get(i))
                    .and_then(|line| line.at_ms);
                if let Some(ms) =
                    at.filter(|&ms| self.snap.total_ms > 0 && ms < self.snap.total_ms as u32)
                {
                    self.lyr.seek = Some(ms as i32);
                    return ACT_LYRIC_SEEK;
                }
            }
            None => {}
        }
        ACT_NONE
    }

    pub(super) fn drag_lyrics(&mut self, dy: i32) {
        let max = self
            .lyr
            .words
            .as_ref()
            .map_or(0, |w| w.2.max_scroll(self.size));
        self.page_scroll = (self.page_scroll + dy).clamp(0, max);
        self.lyr.follow &= dy == 0;
        self.dirty = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::tests::{at_address, draw, test_ui};
    use cinder_ui::lyrics::Line;

    /// The new words can land where the last ones shown were freed.
    #[test]
    fn a_later_songs_words_are_never_the_earlier_songs() {
        let _turn = crate::settings::fresh();
        let mut u = test_ui();
        let blank = Arc::new(Snapshot::default());
        let song = |lines: u32| {
            let line = |_| Line {
                at_ms: None,
                text: "words".into(),
            };
            Arc::new(Snapshot {
                lyrics: Some(Arc::new(Lyrics {
                    lines: (0..lines).map(line).collect(),
                })),
                ..(*blank).clone()
            })
        };
        let at = |s: &Snapshot| Arc::as_ptr(s.lyrics.as_ref().unwrap()) as usize;
        let first = song(20);
        let freed = at(&first);
        u.go(Screen::Lyrics);
        draw(&mut u, &first);
        // Back to Now Playing, and the song ends: its words are freed.
        u.back();
        draw(&mut u, &blank);
        drop(first);
        // Songs later, one's words are put at the same address, if the allocator may.
        let s = &at_address(freed, || song(200), |s| at(s));
        u.go(Screen::Lyrics);
        draw(&mut u, s);
        let fresh = lyr5::lay(&u.fonts, &u.theme, u.size, s.lyrics.as_ref().unwrap());
        let shown = &u.lyr.words.as_ref().unwrap().2;
        assert_eq!(shown.max_scroll(u.size), fresh.max_scroll(u.size));
    }
}
