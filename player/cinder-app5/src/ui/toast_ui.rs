//! The toast: a message over the return bar for a moment, with Undo after some taps.

use super::*;

/// How long a message stays over the return bar.
const TOAST: Duration = Duration::from_millis(1800);
/// A toast with Undo stays long enough to reach it.
const TOAST_UNDO: Duration = Duration::from_millis(4000);

/// The toast's foot: where a bottom bar would start.
pub(super) fn toast_bot(screen: &Screen, v: np5::Shown, trial: bool) -> i32 {
    let bot = match screen {
        // Preview's card stays up while clips play: ◁ ▷ and play stay clear of it.
        Screen::NowPlaying if crate::preview::holding() => np5::cover_foot(v),
        Screen::NowPlaying => np5::toolbar_top(v),
        Screen::Settings(_) => cinder_ui::canvas::H as i32,
        _ => lib5::ret_top(v.size),
    };
    match trial {
        true => bot.min(cinder_ui::theme5::trial_top(v.size)),
        false => bot,
    }
}

#[derive(Default)]
pub(super) struct Toast {
    pub(super) on: Option<(String, Instant)>,
    /// The toast carries Undo for the playing song's tap (owner 12-07).
    pub(super) undo: bool,
    /// The last message the backend sent that was shown.
    pub(super) said: u64,
}

impl Toast {
    /// Take the message down once it has been up long enough.
    pub(super) fn expire(&mut self) {
        let life = if self.undo { TOAST_UNDO } else { TOAST };
        if self.on.as_ref().is_some_and(|t| t.1.elapsed() > life) {
            self.on = None;
        }
    }

    pub(super) fn draw(&self, c: &mut Canvas, t: &Theme, f: &FontSet, bot: i32) {
        if let Some((words, _)) = &self.on {
            if self.undo {
                sheet5::toast_with(c, t, f, bot, words, cinder_ui::i18n::text("Undo"));
            } else {
                sheet5::toast(c, t, f, bot, words);
            }
        }
    }
}

impl Ui {
    pub fn say(&mut self, words: &str) {
        self.toast.on = Some((words.to_string(), Instant::now()));
        self.toast.undo = false;
        self.fx.note = None;
        self.dirty = true;
    }

    /// The toast's foot: where a bottom bar would start.
    pub(super) fn toast_bot(&self) -> i32 {
        toast_bot(&self.screen, self.np(), self.trial.at.is_some())
    }

    /// A tap on the toast's Undo: true when it was one.
    pub(super) fn toast_tap(&mut self, x: i32, y: i32) -> bool {
        let hit = self.toast.on.is_some()
            && self.toast.undo
            && sheet5::toast_action_hit(self.toast_bot(), x, y);
        if hit {
            // Undo: the newest change to Up Next, the song playing on.
            self.toast.on = None;
            self.q().undo();
        }
        hit
    }
}
