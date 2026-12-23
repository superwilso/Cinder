//! The song sheet (a hold on a song, or the title on Now Playing): its rows and what each does.

use super::*;

/// A row of the song sheet.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Act {
    PlayNext,
    AddUp,
    /// In Up Next, on a song still to come: move that row to next, in place of a second copy.
    MoveNext,
    /// In Up Next, on a song still to come: take that row out.
    RemoveUp,
    Like,
    Info,
    Album,
    Artist,
    AddTo,
    Sleep,
    Lyrics,
    Output,
    /// Keep with next, or Unlink where it is kept.
    Glue,
}

/// The song sheet's rows for song `id` (0 or unknown: the playing file is not in the library).
/// `queued`: the sheet was opened in Up Next on a song still to come, so it moves or removes that
/// row instead of adding a second copy (owner, 12-21).
// ponytail: Output joins with their screens.
pub(super) fn acts(s: &Snapshot, id: i64, queued: bool) -> Vec<Act> {
    if s.song(id).is_none() {
        return Vec::new();
    }
    let mut out = Vec::new();
    if s.now_id != Some(id) {
        out.extend(match queued {
            true => [Act::MoveNext, Act::RemoveUp],
            false => [Act::PlayNext, Act::AddUp],
        });
    }
    out.extend([Act::Like, Act::AddTo, Act::Info, Act::Album, Act::Artist]);
    if s.now_id == Some(id) {
        if s.lyrics.is_some() {
            out.insert(0, Act::Lyrics);
        }
        out.extend([Act::Sleep, Act::Output]);
    }
    out
}

pub(super) fn act_icon(a: Act) -> cinder_ui::kit::Icon {
    use cinder_ui::icons as i;
    match a {
        Act::PlayNext | Act::MoveNext => i::queue_next,
        Act::AddUp | Act::AddTo => i::queue,
        Act::RemoveUp => i::close,
        Act::Like => i::heart,
        Act::Info => i::note,
        Act::Album => i::folder,
        Act::Artist => i::person,
        Act::Sleep => i::moon,
        Act::Lyrics => i::list_view,
        Act::Output => i::bt,
        Act::Glue => i::chain,
    }
}

pub(super) fn act_word(
    s: &Snapshot,
    id: i64,
    a: Act,
    offer: Option<&glue_ui::Offer>,
) -> &'static str {
    cinder_ui::i18n::text(match a {
        Act::Glue if offer.is_some_and(|o| o.linked().is_some()) => "Unlink",
        Act::Glue => "Keep with next",
        Act::PlayNext => "Play next",
        Act::AddUp => "Add to Up Next",
        Act::MoveNext => "Move to next",
        Act::RemoveUp => "Remove from Up Next",
        Act::Like if s.liked.contains(&id) => "Unlike",
        Act::Like => "Like",
        Act::Info => "Song info and rating",
        Act::Album => "Go to album",
        Act::Artist => "Go to artist",
        Act::AddTo => "Add to playlist",
        Act::Sleep => "Sleep timer",
        Act::Lyrics => "Lyrics",
        Act::Output => "Output",
    })
}

pub(super) fn act_sub(s: &Snapshot, id: i64, a: Act, offer: Option<&glue_ui::Offer>) -> String {
    let Some(r) = s.song(id) else {
        return String::new();
    };
    match a {
        Act::Album => {
            pages::find_album(s, r.album_id, &r.art).map_or(String::new(), |a| a.name.clone())
        }
        Act::Artist => r.group_artist().to_string(),
        // The scope it is kept in, or the song it would be kept with.
        Act::Glue => offer.map_or(String::new(), |o| match o.linked() {
            Some(sc) => glue_ui::scope_words(sc).to_string(),
            None => s.song(o.next()).map_or(String::new(), |n| n.title.clone()),
        }),
        Act::Output => match crate::bt::connected() {
            n if n.is_empty() => cinder_ui::i18n::text("Headphone jack").to_string(),
            n => n,
        },
        Act::Lyrics => s.lyrics.as_ref().map_or(String::new(), |l| l.summary()),
        Act::Sleep => match Sleep::get() {
            Sleep::Off => cinder_ui::i18n::text("Off. Tap to set").to_string(),
            on => sleep_words(on),
        },
        _ => String::new(),
    }
}

impl Ui {
    pub(super) fn open_actions(&mut self, id: i64) {
        self.about = id;
        // Only Up Next's own sheet moves or removes the row: after a library shuffle every song
        // is queued, and each page's sheet lost Play next and Add to Up Next (owner, 12-22).
        self.up_at = match self.screen {
            Screen::UpNext => self.q().next().iter().position(|x| *x == id),
            _ => None,
        };
        self.offer = self.offer_for(id);
        self.sheet = Some(Sheet::Actions);
    }

    /// A row of the song sheet.
    pub(super) fn act(&mut self, a: Act) {
        let id = self.about;
        let Some(r) = self.snap.song(id).cloned() else {
            return;
        };
        match a {
            Act::PlayNext | Act::AddUp => {
                self.queued(&[id], a == Act::PlayNext, None);
            }
            // The row the sheet was opened on: Up Next may have moved on since, so look again.
            Act::MoveNext | Act::RemoveUp => {
                let k = self.q().next().iter().position(|x| *x == id);
                if let Some(k) = k {
                    self.up_swiped(k, a == Act::MoveNext);
                }
            }
            Act::Like => self.cmds.push(Cmd::Like(id)),
            Act::Info => self.go(Screen::Page(Kind::Info(id))),
            Act::Album => self.go(Screen::Page(pages::album_of(&r))),
            Act::Artist => self.go(Screen::Page(Kind::Artist(r.group_artist().into()))),
            Act::Sleep => Sleep::get().step().set(),
            Act::Lyrics => self.go(Screen::Lyrics),
            // The caller opens its page: that one asks the shell for something.
            Act::Output => {}
            Act::Glue => self.glue_row(),
            Act::AddTo => {
                (self.typing.adding, self.pick_scroll) = (vec![id], 0);
                self.sheet = Some(Sheet::Pick);
            }
        }
    }
}
