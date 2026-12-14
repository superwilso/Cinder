//! What a tap on the media servers' pages does on the screen (`servers.rs`).

use super::*;
use crate::servers::Then;
use crate::wifi::Page;

impl Ui {
    pub(super) fn server(&mut self, then: Then) -> i32 {
        match then {
            Then::Go(depth) => self.go(Screen::Wifi(Page::Folder(depth))),
            Then::Play => {
                // The radio and FM give way to the song; FM mixes, so its power is the action.
                let fm = self.live.0 == cinder_ui::live::FM;
                // The shell says the same within a second; until then this is not the radio's.
                self.set_live((0, true));
                self.go(Screen::NowPlaying);
                if fm {
                    let part = Some(cinder_ui::fm5::TunerHit::Power);
                    return crate::fm::choose(crate::fm::Do::Tuner, 0, part).unwrap_or(ACT_NONE);
                }
            }
            Then::Act(act) => return act,
            Then::Top => self.page_scroll = 0,
            Then::Type => self.name(Naming::ServerQuery, ""),
        }
        ACT_NONE
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cinder_core::media::{self, Entry, Song};

    #[test]
    fn play_does_not_start_an_armed_library_queue() {
        let _turn = crate::settings::fresh();
        crate::servers::reset();
        let mut u = Ui::new(None, Default::default());
        u.q().insert(&[2, 3], false);
        let song = Entry::Song(Song {
            url: "http://s/1".into(),
            ..Default::default()
        });
        assert!(media::play_from(&[song], 0));
        assert_eq!(u.input(BTN_PLAY), ACT_PLAYPAUSE);
        assert!(u.q().take_armed(), "still waiting for its own ▶");
        crate::servers::reset();
    }
}
