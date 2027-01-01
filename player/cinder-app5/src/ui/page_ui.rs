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
            // Not what the page is, which its own title says: where its arrow goes.
            if matches!(kind, Kind::Album(..) | Kind::Artist(_)) {
                let back = self.back_words();
                self.page.head = back;
            }
            let label = self.delete_label();
            self.page.set_delete(label);
            let max = self.page_max();
            self.page_scroll = self.page_scroll.clamp(0, max);
        }
    }

    /// The name of the screen Back leads to, for an album's or artist's header.
    fn back_words(&self) -> String {
        use crate::shelf::Place;
        use cinder_ui::i18n::text;
        let to = self
            .trail
            .last()
            .map_or(&Screen::NowPlaying, |left| &left.0);
        match to {
            Screen::NowPlaying => text("Now Playing").into(),
            Screen::Library => lib5::heading(&self.snap.library, &self.lib).into(),
            Screen::UpNext => text("Up Next").into(),
            Screen::Search => text("Search").into(),
            Screen::Page(kind) => match kind {
                Kind::Album(id, name) => Place::Album(*id, name.clone()).name(&self.snap),
                Kind::Artist(name) => Place::Artist(name.clone()).name(&self.snap),
                Kind::Info(_) => text("Song info").into(),
                Kind::AlbumInfo(..) => text("Album info").into(),
                Kind::ArtistInfo(_) => text("Artist info").into(),
                Kind::PlaylistInfo(_) => text("Playlist info").into(),
                Kind::Playlist(id) => {
                    let smart = self.snap.playlists.iter().any(|p| p.id == *id && p.smart);
                    text(if smart { "Smart playlist" } else { "Playlist" }).into()
                }
                Kind::Book(_) => text("Audiobook").into(),
                Kind::PlayFor => text("Play for…").into(),
                Kind::Moods => text("Moods").into(),
                Kind::Mix(mix) => mix.title().into(),
            },
            Screen::EditList(id) => super::up_ui::list_name(&self.snap, *id),
            Screen::Settings(g) => crate::prefs::title(*g).into(),
            Screen::Rules => crate::smart::title().into(),
            Screen::Bt(p) => crate::bt::title(*p).into(),
            Screen::Wifi(p) => crate::wifi::title(*p).into(),
            Screen::Sound(p) => crate::sound::title(*p).into(),
            Screen::Lyrics => text("Lyrics").into(),
            Screen::Fm => text("FM radio").into(),
            Screen::UsbDac => text("USB-DAC").into(),
            Screen::Books => crate::books::title().into(),
            // Passed through, with no name of their own.
            Screen::Usb | Screen::Name(_) => text("Back").into(),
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
                        self.add_to_list(songs, String::new());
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
                    return self.play_row(&songs, at);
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
    use crate::ui::tests::{draw, test_ui};
    use std::sync::Arc;

    /// Back on an artist's page after the library was read twice: the second can land where the
    /// first was.
    #[test]
    fn a_page_is_built_again_for_a_library_at_the_old_ones_address() {
        let _turn = crate::settings::fresh();
        let mut u = test_ui();
        let sample = cinder_ui::Library::sample();
        let name = sample.songs[0].group_artist().to_string();
        let blank = Arc::new(Snapshot::default());
        let first = Arc::new(Snapshot {
            library: Arc::new(sample),
            ..(*blank).clone()
        });
        u.go(Screen::Page(Kind::Artist(name.clone())));
        draw(&mut u, &first);
        assert!(!u.page.songs.is_empty());
        u.screen = Screen::NowPlaying;
        draw(&mut u, &blank);
        // Another library at the very same address: nothing else holds the first one now.
        let mut s = Arc::into_inner(first).expect("the snapshot was let go");
        *Arc::get_mut(&mut s.library).expect("and its library") = Default::default();
        let s = Arc::new(s);
        u.screen = Screen::Page(Kind::Artist(name));
        draw(&mut u, &s);
        assert!(u.page.songs.is_empty(), "the old library's songs");
    }

    /// An album's or artist's header says where Back goes, and Back goes there.
    #[test]
    fn the_words_by_the_arrow_say_where_it_leads() {
        let _turn = crate::settings::fresh();
        let s = Arc::new(crate::ui::scene_tests::snapshot());
        let mut u = test_ui();
        let a = s.library.albums_flat()[0];
        let album = Screen::Page(Kind::Album(a.album_id, a.art.clone()));
        let info = Screen::Page(Kind::Info(s.library.songs[0].object_id));
        let artist = Screen::Page(Kind::Artist(a.artist.clone()));
        let genre = s.library.genres[0].clone();
        let head = |u: &mut Ui, way: &[&Screen], words: &str| {
            u.go(Screen::NowPlaying);
            for to in way {
                u.go((*to).clone());
                draw(u, &s);
            }
            assert_eq!(u.page.head, words, "{way:?}");
            u.back();
            draw(u, &s);
            let before = way.len().checked_sub(2).map(|i| way[i]);
            assert_eq!(&u.screen, before.unwrap_or(&Screen::NowPlaying));
        };
        head(&mut u, &[&info, &album], "Song info");
        head(&mut u, &[&artist], "Now Playing");
        head(&mut u, &[&artist, &album], &a.artist);
        head(&mut u, &[&album, &artist], &a.name);
        head(&mut u, &[&Screen::Search, &album], "Search");
        head(&mut u, &[&Screen::UpNext, &album], "Up Next");
        for (view, words) in [(View::Albums, "Albums"), (View::Songs, "Songs")] {
            u.lib.set_view(view);
            head(&mut u, &[&Screen::Library, &album], words);
        }
        u.lib.set_view(View::Genres);
        u.lib.genre = Some(genre.id);
        u.go(Screen::NowPlaying);
        u.screen = Screen::Library;
        u.go(album.clone());
        draw(&mut u, &s);
        assert_eq!(u.page.head, genre.name);
    }
}
