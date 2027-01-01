//! "Keep with next" on the screens: which joins the lists show, what the song sheet offers, and the
//! choice of where a join holds. The joins themselves are `glue.rs`; a playlist's own are in the
//! playlist (`lists::Edit::Join`).

use super::*;
use crate::glue::{self, Link, Scope};
use crate::shelf::Place;

/// What the screen draws as brackets, worked out once a frame.
#[derive(Default)]
pub(super) struct Joins {
    /// Every join the lists know of, as ids.
    links: Vec<Link<i64>>,
    /// Item `i` of the open page is kept with item `i + 1`.
    pub page: Vec<bool>,
    /// Up Next's, or an edited playlist's: row `k` is kept with row `k + 1`.
    pub up: Vec<bool>,
    /// The playing song is kept with the first song after it.
    pub now: bool,
}

/// What the held song can be kept with, and where.
#[derive(Clone, Debug)]
pub(super) struct Offer {
    id: i64,
    next: i64,
    /// Where it can hold, narrowest first. Everywhere is always last.
    scopes: Vec<Scope>,
    /// Where it already is kept with `next`.
    linked: Option<Scope>,
    /// The song's place in the list it was held in.
    at: usize,
}

impl Offer {
    pub(super) fn next(&self) -> i64 {
        self.next
    }

    pub(super) fn linked(&self) -> Option<&Scope> {
        self.linked.as_ref()
    }
}

pub(super) fn scope_words(s: &Scope) -> &'static str {
    let text = cinder_ui::i18n::text;
    match s {
        Scope::Everywhere => text("Everywhere"),
        Scope::Album(_) => text("This album"),
        Scope::Artist(_) => text("This artist"),
        Scope::Playlist(_) => text("This playlist"),
    }
}

/// The saved joins that apply to songs in the library, with the glue of these playlists.
pub(super) fn links_for(s: &Snapshot, playlists: &[i64]) -> Vec<Link<i64>> {
    let mut out = glue::links().in_library(|p| s.files.id.get(p).copied());
    for pid in playlists {
        let Some(row) = s.playlists.iter().find(|p| p.id == *pid) else {
            continue;
        };
        for (k, pair) in row.track_list.windows(2).enumerate() {
            if row.glued.get(k + 1) == Some(&true) {
                out.push(Link {
                    scope: Scope::Playlist(*pid),
                    from: pair[0].object_id,
                    to: pair[1].object_id,
                });
            }
        }
    }
    out
}

/// `ids[k]` is kept with `ids[k + 1]`, in a list started from `place`.
fn flags(links: &[Link<i64>], place: Option<&Place>, ids: &[i64]) -> Vec<bool> {
    let pairs = glue::holding(links, place);
    ids.windows(2)
        .map(|w| pairs.get(&w[0]) == Some(&w[1]))
        .collect()
}

impl Joins {
    /// The Library's song list: row `k` is kept with row `k + 1`. A list started there has no
    /// album, artist or playlist, so only Everywhere joins hold.
    pub(super) fn songs(&self, ids: impl Iterator<Item = i64>) -> Vec<bool> {
        if self.links.is_empty() {
            return Vec::new();
        }
        flags(&self.links, None, &ids.collect::<Vec<_>>())
    }
}

fn scopes_of(place: Option<&Place>) -> Vec<Scope> {
    let mut v = match place {
        Some(Place::Album(_, n)) => vec![Scope::Album(n.clone())],
        Some(Place::Artist(n)) => vec![Scope::Artist(n.clone())],
        Some(Place::Playlist(id, _)) => vec![Scope::Playlist(*id)],
        _ => vec![],
    };
    v.push(Scope::Everywhere);
    v
}

/// `rows` with Keep with next after Add to playlist, when the held song has a next one.
pub(super) fn with_glue(mut rows: Vec<Act>, offered: bool) -> Vec<Act> {
    if offered {
        let at = rows
            .iter()
            .position(|a| *a == Act::AddTo)
            .map_or(rows.len(), |i| i + 1);
        rows.insert(at, Act::Glue);
    }
    rows
}

impl Ui {
    /// Read the joins again and work out the brackets of the screen that is open. Run on each draw:
    /// a few lookups, and a playlist's glue only for the lists in play.
    pub(super) fn refresh_joins(&mut self) {
        let s = self.snap.clone();
        // One at a time: `here` locks the queue too.
        let src = self.q().src.clone();
        let here = self.here();
        let mixed = self.play_for_list();
        let lists: Vec<i64> = [&src, &here, &self.source(), &mixed]
            .into_iter()
            .flatten()
            .filter_map(|p| match p {
                Place::Playlist(id, _) => Some(*id),
                _ => None,
            })
            .collect();
        let links = links_for(&s, &lists);
        let mut j = Joins::default();
        match &self.screen {
            Screen::UpNext => {
                let q = self.q();
                let seq: Vec<i64> = q
                    .now()
                    .into_iter()
                    .chain(q.next().iter().copied())
                    .collect();
                let all = flags(&links, q.src.as_ref(), &seq);
                (j.now, j.up) = match q.now() {
                    Some(_) => (
                        all.first() == Some(&true),
                        all.iter().skip(1).copied().collect(),
                    ),
                    None => (false, all),
                };
            }
            Screen::EditList(id) => {
                let place = Place::Playlist(*id, String::new());
                j.up = flags(&links, Some(&place), &list_ids(&s, *id));
            }
            Screen::Page(_) => {
                let ids: Vec<i64> = self
                    .page
                    .items
                    .iter()
                    .map(|i| if let Item::Song(id, _) = i { *id } else { 0 })
                    .collect();
                // Play for…'s songs come from the list it was mixed from, not from the page.
                let place = match &self.screen {
                    Screen::Page(Kind::PlayFor) => mixed,
                    _ => self.source(),
                };
                j.page = flags(&links, place.as_ref(), &ids);
            }
            _ => {}
        }
        self.q().set_links(links.clone());
        j.links = links;
        self.joins = j;
    }

    /// What a hold on song `id` can do, from the list it was held in.
    pub(super) fn offer_for(&self, id: i64) -> Option<Offer> {
        let q = self.q();
        let (seq, place): (Vec<i64>, Option<Place>) = match &self.screen {
            Screen::Page(Kind::Album(..) | Kind::Artist(_) | Kind::Playlist(_)) => {
                (self.page.songs.clone(), self.source())
            }
            Screen::EditList(pid) => (list_ids(&self.snap, *pid), self.here()),
            Screen::UpNext | Screen::NowPlaying => (
                q.now()
                    .into_iter()
                    .chain(q.next().iter().copied())
                    .collect(),
                q.src.clone(),
            ),
            _ => return None,
        };
        let at = seq.iter().position(|s| *s == id)?;
        let next = *seq.get(at + 1).filter(|n| **n != id)?;
        let scopes = match &self.screen {
            Screen::UpNext | Screen::NowPlaying => vec![Scope::Everywhere],
            _ => scopes_of(place.as_ref()),
        };
        // Unlink looks in every scope that holds here, as the bracket does: from Up Next a new
        // join is Everywhere, but an album or playlist join of the list it came from is shown, and
        // must be undone, too (12-20: the bracket showed and the sheet offered another join).
        let linked = scopes_of(place.as_ref()).into_iter().find(|sc| {
            self.joins
                .links
                .iter()
                .any(|l| l.scope == *sc && l.from == id && l.to == next)
        });
        Some(Offer {
            id,
            next,
            scopes,
            linked,
            at,
        })
    }

    /// The song sheet's rows for the held song, with Keep with next where it applies.
    pub(super) fn acts_now(&self) -> Vec<Act> {
        with_glue(
            acts(&self.snap, self.about, self.up_at.is_some()),
            self.offer.is_some(),
        )
    }

    /// The playlist editor's tap on row `k`: keep it with the song above in this playlist, or
    /// unlink it (the 12-03 board's gesture; Everywhere is the song sheet's). The first row has
    /// nothing above it.
    pub(super) fn join_tap(&mut self, pid: i64, k: usize) {
        if k == 0 {
            return;
        }
        let glued = self.snap.playlists.iter().find(|p| p.id == pid);
        let on = !glued.and_then(|p| p.glued.get(k).copied()).unwrap_or(false);
        self.cmds.push(Cmd::List(Edit::Join(pid, k, on)));
        let scope = scope_words(&Scope::Playlist(pid));
        self.say(&if on {
            cinder_ui::ui_format!("Kept with next: {scope}", scope = scope)
        } else {
            cinder_ui::ui_format!("Unlinked: {scope}", scope = scope)
        });
    }

    /// The Keep with next row: unlink where it is joined, ask where when there is a choice.
    pub(super) fn glue_row(&mut self) {
        let Some(o) = self.offer.clone() else { return };
        match (&o.linked, o.scopes.len()) {
            (Some(scope), _) => {
                self.sheet = None;
                self.unjoin(&o, scope.clone());
            }
            (None, 1) => {
                self.sheet = None;
                self.join(&o, Scope::Everywhere);
            }
            _ => self.sheet = Some(Sheet::Glue),
        }
    }

    fn join(&mut self, o: &Offer, scope: Scope) {
        // Named, as Unlink is: the same pair can be kept in one album and free everywhere else.
        let kept = cinder_ui::ui_format!("Kept with next: {scope}", scope = scope_words(&scope));
        let say = match &scope {
            Scope::Playlist(pid) => {
                self.cmds.push(Cmd::List(Edit::Join(*pid, o.at + 1, true)));
                Ok(())
            }
            _ => {
                let path = |id| self.snap.files.path.get(&id).cloned();
                match (path(o.id), path(o.next)) {
                    (Some(a), Some(b)) => glue::link(scope, &a, &b),
                    _ => Err(glue::Refusal::Unkeepable),
                }
            }
        };
        match say {
            Ok(()) => self.say(&kept),
            Err(e) => self.say(e.words()),
        }
    }

    fn unjoin(&mut self, o: &Offer, scope: Scope) {
        match &scope {
            Scope::Playlist(pid) => {
                // From Up Next `o.at` is the queue's row: the flag is on the playlist's own row.
                let ids = list_ids(&self.snap, *pid);
                let pair =
                    |i: &usize| ids.get(*i) == Some(&o.id) && ids.get(i + 1) == Some(&o.next);
                let at = Some(o.at)
                    .filter(pair)
                    .or_else(|| (0..ids.len()).find(pair));
                if let Some(at) = at {
                    self.cmds.push(Cmd::List(Edit::Join(*pid, at + 1, false)));
                }
            }
            _ => {
                let path = self.snap.files.path.get(&o.id);
                if let Some(Err(e)) = path.map(|p| glue::unlink(&scope, p)) {
                    return self.say(e.words());
                }
            }
        }
        let words = cinder_ui::ui_format!("Unlinked: {scope}", scope = scope_words(&scope));
        self.say(&words);
    }

    /// The scope choice: where this join should hold.
    pub(super) fn draw_glue(
        c: &mut Canvas,
        t: &Theme,
        f: &FontSet,
        size: Size,
        o: Option<&Offer>,
        title: &str,
    ) {
        let Some(o) = o else { return };
        // The next song is the row under the held one; each row's second line says where the join holds.
        let everywhere = cinder_ui::i18n::text("In every list and every shuffle");
        let rows: Vec<Row> = o
            .scopes
            .iter()
            .map(|s| {
                let row = Row::new(scope_words(s)).icon(Some(cinder_ui::icons::chain));
                match s {
                    Scope::Album(n) | Scope::Artist(n) => row.sub(n),
                    Scope::Everywhere => row.sub(everywhere),
                    Scope::Playlist(_) => row,
                }
            })
            .collect();
        let kicker = cinder_ui::i18n::text("KEEP WITH NEXT");
        sheet5::song_actions(c, t, f, size, kicker, title, &rows);
    }

    pub(super) fn tap_glue(&mut self, y: i32) -> i32 {
        let Some(o) = self.offer.clone() else {
            self.sheet = None;
            return ACT_NONE;
        };
        match sheet5::song_actions_hit(self.size, o.scopes.len(), y) {
            SheetHit::Item(i) => {
                self.sheet = None;
                self.join(&o, o.scopes[i].clone());
            }
            SheetHit::Close => self.sheet = None,
            SheetHit::Panel => {}
        }
        ACT_NONE
    }
}
