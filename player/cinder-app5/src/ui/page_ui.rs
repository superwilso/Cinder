//! The item pages (album, artist, playlist, mix, info): what they show, their drawing and taps.

use super::*;

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_page(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    s: &Snapshot,
    size: Size,
    page: &Built,
    scroll: i32,
    album: bool,
    asked: Option<Want>,
    joins: &glue_ui::Joins,
    hide: &mut cinder_ui::hide5::Hide,
    now: &lib5::Playing,
) {
    let mut p = page_view(size, page, scroll);
    p.joined = &joins.page;
    // An empty list wants no cover: not the last page's either.
    let real = s.covers[1].as_ref().filter(|c| Some(c.0) == asked);
    p.cover = real.filter(|_| page.cover_want().is_some()).map(|c| &*c.1);
    let l = page5::lay(f, t, &p);
    hide.fit(scroll, l.max_scroll(size), size);
    if album {
        p.rail = hide.shade();
    }
    page5::render(c, t, f, &s.thumbs, &|id| s.song(id), &p, &l, now);
}

impl Ui {
    /// The page brought up to date with the snapshot before it is drawn, and its scroll kept in it.
    pub(super) fn settle_page(&mut self, s: &std::sync::Arc<Snapshot>) {
        if let Screen::Page(kind) = &self.screen {
            if *kind == Kind::PlayFor {
                let pf = &self.play_for;
                self.page.update_with(pf.rev(), s, || pf.build(s));
            } else {
                if let Kind::Mix(crate::moods::Mix::Similar(id)) = kind {
                    if s.moods.contains(*id)
                        && !s.related.iter().any(|(key, _)| key == id)
                        && self.related_request != Some((*id, s.mood_rev))
                    {
                        self.cmds.push(Cmd::Similar(*id));
                        self.related_request = Some((*id, s.mood_rev));
                    }
                }
                self.page.update(kind, s);
            }
            let label = self.delete_label();
            self.page.set_delete(label);
            let max = self.page_max();
            self.page_scroll = self.page_scroll.clamp(0, max);
        }
    }

    pub(super) fn page_max(&self) -> i32 {
        let p = page_view(self.size, &self.page, 0);
        page5::lay(&self.fonts, &self.theme, &p).max_scroll(self.size)
    }

    pub(super) fn page_hit(&self, x: i32, y: i32) -> Option<PageHit> {
        let p = page_view(self.size, &self.page, self.page_scroll);
        let l = page5::lay(&self.fonts, &self.theme, &p);
        page5::hit(&p, &l, x, y)
    }

    pub(super) fn tap_page(&mut self, kind: Kind, x: i32, y: i32) -> i32 {
        match self.page_hit(x, y) {
            Some(PageHit::Back) => self.back(),
            Some(PageHit::Return) => self.go(Screen::NowPlaying),
            Some(PageHit::PlayPause) => return self.play_pause(),
            Some(PageHit::Cover) => {
                let info = match &kind {
                    Kind::Album(id, name) => Some(Kind::AlbumInfo(*id, name.clone())),
                    Kind::Artist(name) => Some(Kind::ArtistInfo(name.clone())),
                    Kind::Playlist(id) => Some(Kind::PlaylistInfo(*id)),
                    _ => None,
                };
                if let Some(k) = info {
                    self.go(Screen::Page(k));
                }
            }
            // The same star again clears the rating, as v0.4.
            Some(PageHit::Star(n)) => {
                if let Kind::Info(id) = kind {
                    let n = if self.snap.rating(id) == n { 0 } else { n };
                    self.cmds.push(Cmd::Rate(id, n));
                }
            }
            Some(hit @ (PageHit::Chip(_) | PageHit::Sub)) => {
                let mut songs = self.page.songs.clone();
                let act = match hit {
                    PageHit::Chip(i) => self.page.acts.get(i).copied(),
                    _ => Some(Do::Artist),
                };
                match act {
                    Some(Do::Play) => return self.play(&songs, 0),
                    Some(Do::SaveMix) => self.name(Naming::New(songs), &self.page.title.clone()),
                    Some(Do::Shuffle) => {
                        if let Kind::Mix(m) = kind {
                            return self.start_mix(m, songs);
                        }
                        self.q().deal_ids(&mut songs, self.source().as_ref());
                        return self.play(&songs, 0);
                    }
                    Some(row @ (Do::Next | Do::Later)) => {
                        let label = Some(self.page.title.clone()).filter(|t| !t.is_empty());
                        self.queued(&songs, row == Do::Next, label);
                    }
                    Some(Do::AddTo) => {
                        (self.typing.adding, self.pick_scroll) = (songs, 0);
                        self.sheet = Some(Sheet::Pick);
                    }
                    Some(Do::Like) => self.cmds.extend(songs.first().map(|id| Cmd::Like(*id))),
                    Some(Do::Resume) => return self.resume_book(&kind),
                    Some(Do::Mark) => self.mark_book(&kind),
                    Some(Do::Edit) => match kind {
                        Kind::Playlist(id) | Kind::PlaylistInfo(id) if is_smart_id(id) => {
                            self.open_rules(Some(id))
                        }
                        Kind::Playlist(id) | Kind::PlaylistInfo(id) => {
                            self.go(Screen::EditList(id))
                        }
                        _ => {}
                    },
                    Some(Do::Album | Do::Artist) => {
                        let album = act == Some(Do::Album);
                        let r = songs.first().and_then(|id| self.snap.song(*id));
                        if let Some(r) = r {
                            let kind = match (album, &kind) {
                                (true, _) => pages::album_of(r),
                                // An album's own artist, not its first song's guest.
                                (false, Kind::Album(id, name) | Kind::AlbumInfo(id, name)) => {
                                    Kind::Artist(
                                        pages::find_album(&self.snap, *id, name)
                                            .map_or(r.group_artist(), |a| &a.artist)
                                            .to_string(),
                                    )
                                }
                                _ => Kind::Artist(r.group_artist().into()),
                            };
                            self.go(Screen::Page(kind));
                        }
                    }
                    None => {}
                }
            }
            Some(PageHit::Item(i)) => match self.page.items[i].clone() {
                Item::Song(id, _) => {
                    let songs = self.page.songs.clone();
                    let at = songs.iter().position(|s| *s == id).unwrap_or(0);
                    return self.play(&songs, at);
                }
                Item::Album(id, name, _) => self.go(Screen::Page(Kind::Album(id, name))),
                Item::Tile(..) => return self.open_mood(i),
                Item::Link(..) => match kind {
                    Kind::Info(id) => {
                        self.go(Screen::Page(Kind::Mix(crate::moods::Mix::Similar(id))));
                    }
                    _ => self.go(Screen::Settings(Group::Moods)),
                },
                Item::Delete(_) => return self.tap_delete(),
                Item::Row { .. } | Item::Toggle(..) => return self.tap_book_line(&kind, i, false),
                _ => {}
            },
            Some(PageHit::More(i)) => match self.page.items[i] {
                Item::Song(id, _) => self.open_actions(id),
                Item::Row { .. } => return self.tap_book_line(&kind, i, true),
                _ => {}
            },
            Some(PageHit::Above(hit)) => return self.tap_play_for(hit),
            None => {}
        }
        ACT_NONE
    }
}

pub(super) fn page_view(size: Size, b: &Built, scroll: i32) -> Page<'_> {
    Page {
        size,
        head: &b.head,
        title: &b.title,
        sub: &b.sub,
        facts: &b.facts,
        rail: 0,

        links: matches!(
            b.kind(),
            Some(Kind::Album(..) | Kind::Info(_) | Kind::AlbumInfo(..))
        ),
        bottom: matches!(
            b.kind(),
            Some(Kind::Info(_) | Kind::AlbumInfo(..) | Kind::ArtistInfo(_) | Kind::PlaylistInfo(_))
        ),
        round: matches!(b.kind(), Some(Kind::Artist(_) | Kind::ArtistInfo(_))),
        smart: b.smart,
        bare: matches!(b.kind(), Some(Kind::Moods | Kind::Mix(_))),
        cover: None,
        album: b.album,
        art: &b.art,
        stars: b.stars,
        chips: &b.chips,
        items: &b.items,
        joined: &[],
        above: &b.above,
        scroll,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::tests::{at_address, draw, test_ui};
    use std::sync::Arc;

    /// Back on an artist's page after the library was read twice: the second can land where the
    /// first was.
    #[test]
    fn a_page_is_built_again_for_a_library_at_the_old_ones_address() {
        let _turn = crate::settings::fresh();
        let mut u = test_ui();
        let sample = cinder_ui::Library::sample();
        let name = sample.songs[0].group_artist().to_string();
        // One snapshot's other parts, so that only the library differs.
        let blank = Arc::new(Snapshot::default());
        let library = |empty: bool| {
            let lib = if empty {
                Default::default()
            } else {
                cinder_ui::Library::sample()
            };
            Arc::new(Snapshot {
                library: Arc::new(lib),
                ..(*blank).clone()
            })
        };
        let at = |s: &Snapshot| Arc::as_ptr(&s.library) as usize;
        let first = library(false);
        let freed = at(&first);
        u.go(Screen::Page(Kind::Artist(name.clone())));
        draw(&mut u, &first);
        assert!(!u.page.songs.is_empty());
        u.screen = Screen::NowPlaying;
        draw(&mut u, &blank);
        drop(first);
        let s = at_address(freed, || library(true), |s| at(s));
        assert_eq!(
            at(&s),
            freed,
            "the allocator gave another address: nothing is tested"
        );
        u.screen = Screen::Page(Kind::Artist(name));
        draw(&mut u, &s);
        assert!(u.page.songs.is_empty(), "the old library's songs");
    }
}
