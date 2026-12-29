//! The sheets over a screen: each one's drawing beside its taps, and the drags of those that
//! scroll. What a sheet's own file already has stays there.

use super::*;

/// The Filter sheet's rows: what is drawn and what a tap does come from the same list.
#[derive(Clone, Copy)]
enum Filter {
    Yours,
    Smart,
    Liked,
    HiRes,
    Genre,
}

fn filters(st: &lib5::State) -> &'static [Filter] {
    match st.view {
        View::Playlists => &[Filter::Yours, Filter::Smart],
        // Folders show the drive as it is: the title says so, with no rows.
        View::Genres if st.song_rows() => &[Filter::Liked, Filter::HiRes],
        View::Folders | View::Books | View::Genres => &[],
        _ => &[Filter::Liked, Filter::HiRes, Filter::Genre],
    }
}

/// The Sort sheet's direction pair: one wording for every sort, as the live player's. Folders only
/// sort by name.
fn dir_words(view: View) -> [&'static str; 2] {
    match view {
        View::Folders => ["A to Z", "Reversed"],
        _ => ["A to Z, newest, most", "Reversed"],
    }
}

/// The genre picker's items: (filter, name, songs), "Any genre" first, then most songs first.
fn genre_items(lib: &cinder_ui::model::Library) -> Vec<(Option<i64>, String, u32)> {
    let mut g: Vec<_> = lib
        .genres
        .iter()
        .map(|r| (Some(r.id), r.name.clone(), r.tracks))
        .collect();
    g.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| a.1.cmp(&b.1)));
    g.insert(0, (None, cinder_ui::i18n::text("Any genre").to_string(), 0));
    g
}

fn genre_name(lib: &cinder_ui::model::Library, g: Option<i64>) -> String {
    g.and_then(|id| lib.genres.iter().find(|r| r.id == id))
        .map_or_else(
            || cinder_ui::i18n::text("Any").to_string(),
            |r| r.name.clone(),
        )
}

impl Ui {
    /// The sheet that is up, if any, over the screen `draw` has just drawn. `here` is the place
    /// the Shelf would keep.
    pub(super) fn draw_sheet(
        &mut self,
        s: &std::sync::Arc<Snapshot>,
        t: &Theme,
        here: Option<crate::shelf::Place>,
    ) {
        let Some(sheet) = self.sheet else {
            return;
        };
        if sheet == Sheet::Places {
            return self.draw_places(s, t);
        }
        let (c, f) = (&mut self.canvas, &self.fonts);
        match sheet {
            Sheet::Actions => {
                let (kicker, title) = match s.song(self.about) {
                    Some(r) if s.now_id != Some(self.about) => ("SONG", r.title.as_str()),
                    _ => ("THIS SONG", s.title.as_str()),
                };
                let acts = glue_ui::with_glue(
                    acts(s, self.about, self.up_at.is_some()),
                    self.offer.is_some(),
                );
                let subs: Vec<String> = acts
                    .iter()
                    .map(|a| act_sub(s, self.about, *a, self.offer.as_ref()))
                    .collect();
                let rows: Vec<Row> = acts
                    .iter()
                    .zip(&subs)
                    .map(|(a, sub)| {
                        Row::new(act_word(s, self.about, *a, self.offer.as_ref()))
                            .sub(sub)
                            .icon(Some(act_icon(*a)))
                    })
                    .collect();
                let kicker = cinder_ui::i18n::text(kicker);
                sheet5::song_actions(c, t, f, self.size, kicker, title, &rows);
            }
            Sheet::Places => {}
            Sheet::Preview => Self::draw_preview_sheet(c, t, f, self.size),
            Sheet::Views => draw_views(c, t, f, self.size, &self.lib),
            Sheet::Menu => {
                let names = MENU.map(cinder_ui::i18n::text);
                let head = ("", cinder_ui::i18n::text("More"));
                sheet5::sort(c, t, f, self.size, head, &names, names.len(), false, None);
            }
            Sheet::Sort => draw_sort(c, t, f, self.size, &self.lib, &s.library),
            Sheet::Filter => draw_filter(c, t, f, self.size, &self.lib, &s.library),
            Sheet::UsbAsk => {
                let rows = crate::usb::ask_rows();
                let l = cinder_ui::set5::lay_tight(f, t, self.size, &rows);
                let head = ("", crate::usb::ask_title(), "Close");
                sheet5::rows(c, t, f, self.size, head, &rows, &l);
            }
            Sheet::BtPrompt => {
                if let Some(p) = crate::bt::prompt() {
                    let (rows, _) = crate::bt::prompt_rows(&p);
                    let l = cinder_ui::set5::lay_tight(f, t, self.size, &rows);
                    let head = ("", crate::bt::prompt_title(&p), "Close");
                    sheet5::rows(c, t, f, self.size, head, &rows, &l);
                }
            }
            Sheet::Shelf => {
                let q = self.queue.lock().unwrap();
                shelf_ui::draw(
                    c,
                    t,
                    f,
                    s,
                    &q,
                    self.size,
                    &self.asked,
                    here,
                    self.shelf_edit,
                );
            }
            Sheet::Family(k) => {
                let night = self.screen == Screen::Settings(crate::prefs::Group::ThemesNight);
                if let Some((title, rows, _)) = crate::prefs::family_rows(s, night, k as usize) {
                    let l = cinder_ui::set5::lay_tight(f, t, self.size, &rows);
                    let head = ("", &*title, "Close");
                    let at = self.pick_scroll;
                    sheet5::rows_at(c, t, f, self.size, head, &rows, &l, at);
                }
            }
            Sheet::Refused(i) => {
                let (title, rows) = Self::refused_rows(s, i as usize);
                let l = cinder_ui::set5::lay_tight(f, t, self.size, &rows);
                let head = ("", &*title, "Close");
                let at = self.pick_scroll;
                sheet5::rows_at(c, t, f, self.size, head, &rows, &l, at);
            }
            Sheet::Quick | Sheet::Power => {
                let g = group_of(sheet);
                let (rows, _) = crate::prefs::rows(g, s, None);
                let l = cinder_ui::set5::lay_tight(f, t, self.size, &rows);
                let head = ("", crate::prefs::title(g), "Close");
                sheet5::rows(c, t, f, self.size, head, &rows, &l);
            }
            Sheet::Layout => layout_ui::draw_layout(c, t, f, self.size, &self.lib),
            Sheet::Cover(id) => Ui::draw_cover(
                c,
                t,
                f,
                (self.size, &self.snap, self.pick_scroll),
                self.cover_pictures.as_deref(),
                self.cover_listing.is_some(),
                id,
            ),
            Sheet::Item => Ui::draw_item(c, t, f, self.size, &self.item),
            Sheet::Glue => {
                let name = |id| s.song(id).map_or("", |r| r.title.as_str());
                let next = self.offer.as_ref().map_or("", |o| name(o.next()));
                let title = format!("{} \u{2192} {next}", name(self.about));
                Ui::draw_glue(c, t, f, self.size, self.offer.as_ref(), &title);
            }
            Sheet::Moods => {
                let title = cinder_ui::i18n::text("Shuffle by mood");
                mood_ui::draw(c, t, f, self.size, title, None);
            }
            Sheet::PlayForMood => {
                let title = cinder_ui::i18n::text("Play a mood");
                mood_ui::draw(c, t, f, self.size, title, self.play_for.mood());
            }
            Sheet::ShuffleBy => {
                let by = self.queue.lock().unwrap().by;
                Ui::draw_shuffle_by(c, t, f, self.size, by)
            }
            Sheet::Viz => {
                let (sel, over) = (crate::viz::chosen(), crate::viz::over());
                let at = (self.pick_scroll, viz_ui::seed());
                sheet5::viz::draw(c, t, f, self.size, sel, over, at);
            }
            Sheet::Tool(i) => Ui::draw_tool(c, t, f, self.size, i as usize),
            Sheet::Size => draw_size(c, t, f, self.size),
            Sheet::Pick => draw_pick(c, t, f, self.size, s, self.pick_scroll),
            Sheet::Genre => {
                let at = (self.lib.genre, self.lists.genre_scroll);
                draw_genre(c, t, f, self.size, &s.library, at);
            }
        }
    }

    pub(super) fn tap_sheet(&mut self, sheet: Sheet, x: i32, y: i32) -> i32 {
        match sheet {
            Sheet::Actions => return self.tap_actions(y),
            Sheet::Places => return self.tap_places(x, y),
            Sheet::Views => self.tap_views(x, y),
            Sheet::Menu => {
                let hit = sheet5::sort_hit(self.size, MENU.len(), false, x, y);
                match hit {
                    SheetHit::Item(0) => self.sheet = Some(Sheet::Filter),
                    SheetHit::Item(_) => self.sheet = Some(Sheet::Layout),
                    SheetHit::Close => self.sheet = None,
                    SheetHit::Panel => {}
                }
            }
            Sheet::Preview => {
                let hit = Self::preview_sheet_hit(self.size, x, y);
                if let SheetHit::Item(i) = hit {
                    return self.start_preview(i);
                }
                self.close_after(sheet, hit);
            }
            Sheet::Sort => self.tap_sort(x, y),
            Sheet::Filter => self.tap_filter(y),
            Sheet::BtPrompt => return self.tap_prompt(x, y),
            Sheet::UsbAsk => return self.tap_usb_ask(x, y),
            // Any tap puts the reason away.
            Sheet::Family(k) => self.tap_family(k as usize, x, y),
            Sheet::Refused(_) => self.sheet = None,
            Sheet::Shelf => return self.tap_shelf(x, y),
            Sheet::Quick | Sheet::Power => return self.tap_rows(sheet, x, y),
            Sheet::Size => self.tap_size(y),
            Sheet::Layout => self.tap_layout(x, y),
            Sheet::Cover(id) => self.tap_cover_sheet(id, y),
            Sheet::Item => return self.tap_item(y),
            Sheet::Glue => return self.tap_glue(y),
            Sheet::Moods => return self.tap_mood_sheet(y),
            Sheet::PlayForMood => self.tap_play_for_mood(y),
            Sheet::ShuffleBy => return self.tap_shuffle_by(y),
            Sheet::Tool(i) => self.tap_tool(i as usize, y),
            Sheet::Viz => self.tap_viz_sheet(x, y),
            Sheet::Pick => self.tap_pick(y),
            Sheet::Genre => self.tap_genre(y),
        }
        ACT_NONE
    }

    /// Scroll the sheet, if it is one that scrolls.
    pub(super) fn drag_sheet(&mut self, dy: i32) -> bool {
        let max = match self.sheet {
            Some(Sheet::Places) => {
                self.drag_places(dy);
                return true;
            }
            Some(Sheet::Genre) => {
                let max = sheet5::genre_max_scroll(genre_items(&self.snap.library).len());
                self.lists.genre_scroll = (self.lists.genre_scroll + dy).clamp(0, max);
                self.dirty = true;
                return true;
            }
            Some(Sheet::Cover(id)) => sheet5::genre_max_scroll(self.cover_rows(id)),
            Some(Sheet::Pick) => sheet5::pick::max_scroll(self.size, pick_items(&self.snap).len()),
            Some(Sheet::Viz) => sheet5::viz::max_scroll(),
            Some(Sheet::Refused(i)) => {
                let (_, rows) = Self::refused_rows(&self.snap, i as usize);
                let l = cinder_ui::set5::lay_tight(&self.fonts, &self.theme, self.size, &rows);
                sheet5::rows_max_scroll(&l)
            }
            Some(Sheet::Family(k)) => {
                let night = self.screen == Screen::Settings(crate::prefs::Group::ThemesNight);
                crate::prefs::family_rows(&self.snap, night, k as usize).map_or(
                    0,
                    |(_, rows, _)| {
                        let l =
                            cinder_ui::set5::lay_tight(&self.fonts, &self.theme, self.size, &rows);
                        sheet5::rows_max_scroll(&l)
                    },
                )
            }
            _ => return false,
        };
        self.pick_scroll = (self.pick_scroll + dy).clamp(0, max);
        self.dirty = true;
        true
    }

    /// A choice or Close puts the sheet away, unless the choice has put another up.
    fn close_after(&mut self, sheet: Sheet, hit: SheetHit) {
        if hit != SheetHit::Panel && self.sheet == Some(sheet) {
            self.sheet = None;
        }
    }

    fn tap_views(&mut self, x: i32, y: i32) {
        let views = Self::picker(&self.lib);
        let hit = sheet5::sort_hit(self.size, views.len(), false, x, y);
        if let SheetHit::Item(i) = hit {
            let page = self.lib.choice.now().arrange() != lib5::arrange::Arrange::Name;
            match views.get(i) {
                // `name` has no Books list of its own: its page is another screen.
                Some(View::Books) if !page => {
                    self.sheet = None;
                    self.open_books();
                }
                Some(v) => self.set_view(*v),
                None => {}
            }
        }
        self.close_after(Sheet::Views, hit);
    }

    fn tap_sort(&mut self, x: i32, y: i32) {
        let avail = self.lib.view.sorts_for(&self.snap.library);
        let hit = sheet5::sort_hit(self.size, avail.len(), true, x, y);
        match hit {
            SheetHit::Item(i) => {
                match avail.get(i) {
                    Some(&sort) => self.lib.set_sort(sort),
                    None => (self.lib.desc, self.lib.scroll_px) = (i > avail.len(), 0),
                }
                self.save_sorts();
            }
            SheetHit::Close => self.sheet = None,
            SheetHit::Panel => {}
        }
    }

    fn tap_filter(&mut self, y: i32) {
        let rows = filters(&self.lib);
        match sheet5::filter_hit(rows.len(), y) {
            SheetHit::Item(i) => {
                let flag = match rows[i] {
                    Filter::Yours => &mut self.lib.own,
                    Filter::Smart => &mut self.lib.smart,
                    Filter::Liked => &mut self.lib.liked,
                    Filter::HiRes => &mut self.lib.hires,
                    Filter::Genre => {
                        self.lists.genre_scroll = 0;
                        self.sheet = Some(Sheet::Genre);
                        return;
                    }
                };
                *flag = !*flag;
                self.lib.scroll_px = 0;
            }
            SheetHit::Close => self.sheet = None,
            SheetHit::Panel => {}
        }
    }

    /// The genre picker goes back to Filter, chosen or closed.
    fn tap_genre(&mut self, y: i32) {
        let items = genre_items(&self.snap.library);
        match sheet5::genre_hit(items.len(), self.lists.genre_scroll, y) {
            SheetHit::Item(i) => {
                self.lib.genre = items[i].0;
                self.lib.scroll_px = 0;
                self.sheet = Some(Sheet::Filter);
            }
            SheetHit::Close => self.sheet = Some(Sheet::Filter),
            SheetHit::Panel => {}
        }
    }

    fn tap_actions(&mut self, y: i32) -> i32 {
        let hit = sheet5::song_actions_hit(self.size, self.acts_now().len(), y);
        if let SheetHit::Item(i) = hit {
            let act = self.acts_now()[i];
            if act == Act::Output {
                self.sheet = None;
                return self.open_bt(crate::bt::Page::Main);
            }
            self.act(act);
            // The sleep timer's row stays up, to be stepped again.
            if self.acts_now().get(i) == Some(&Act::Sleep) {
                return ACT_NONE;
            }
        }
        self.close_after(Sheet::Actions, hit);
        ACT_NONE
    }
}

/// The Slim page's three dots.
const MENU: [&str; 2] = ["Filter", "Show as"];

fn draw_views(c: &mut Canvas, t: &Theme, f: &FontSet, size: Size, st: &lib5::State) {
    let views = Ui::picker(st);
    let names: Vec<&str> = views.iter().map(|v| v.name()).collect();
    let sel = views.iter().position(|v| *v == st.view).unwrap_or(0);
    let head = ("", cinder_ui::i18n::text("Show"));
    sheet5::sort(c, t, f, size, head, &names, sel, false, None);
}

fn draw_sort(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    size: Size,
    st: &lib5::State,
    lib: &cinder_ui::model::Library,
) {
    let v = st.view;
    let avail = v.sorts_for(lib);
    let names: Vec<&str> = avail.iter().map(|&i| v.sorts()[i].0).collect();
    let sel = avail.iter().position(|&i| i == st.sort).unwrap_or(0);
    let head = (&*v.name().to_uppercase(), cinder_ui::i18n::text("Sort"));
    let dir = Some(dir_words(v));
    sheet5::sort(c, t, f, size, head, &names, sel, st.desc, dir);
}

fn draw_filter(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    size: Size,
    st: &lib5::State,
    lib: &cinder_ui::model::Library,
) {
    let kicker = st.view.name().to_uppercase();
    let title = match st.view {
        View::Folders => "Folders are not filtered",
        _ => "Filter",
    };
    let head = (&*kicker, cinder_ui::i18n::text(title));
    let g = genre_name(lib, st.genre);
    let row = |k: &Filter| {
        let (label, sub, on) = match k {
            Filter::Yours => (
                "Yours",
                "Playlists you can change on the player",
                Some(st.own),
            ),
            Filter::Smart => ("Smart", "Playlists made from rules", Some(st.smart)),
            Filter::Liked => ("Liked", "Songs you like", Some(st.liked)),
            Filter::HiRes => (
                "Hi-Res",
                "Better than CD: 24-bit, or above 48 kHz",
                Some(st.hires),
            ),
            Filter::Genre => ("Genre", g.as_str(), None),
        };
        sheet5::Switch { label, sub, on }
    };
    let rows: Vec<sheet5::Switch> = filters(st).iter().map(row).collect();
    sheet5::filter(c, t, f, size, head, &rows);
}

/// `at`: the genre chosen, and the picker's scroll.
fn draw_genre(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    size: Size,
    lib: &cinder_ui::model::Library,
    at: (Option<i64>, i32),
) {
    let items = genre_items(lib);
    let sel =
        at.0.and_then(|g| items.iter().position(|it| it.0 == Some(g)))
            .unwrap_or(0);
    let rows: Vec<(&str, u32)> = items.iter().map(|it| (it.1.as_str(), it.2)).collect();
    let head = ("", cinder_ui::i18n::text("Genre"));
    sheet5::genres(c, t, f, size, head, &rows, sel, at.1);
}

/// Its taps: `tap_size`, with the other settings.
fn draw_size(c: &mut Canvas, t: &Theme, f: &FontSet, size: Size) {
    let sel = (size == Size::Huge) as usize;
    let text = cinder_ui::i18n::text;
    let names = ["Big, text 130 %", "Huge, text 150 %"];
    let head = ("", text("Size"));
    sheet5::sort(c, t, f, size, head, &names, sel, false, None);
}
