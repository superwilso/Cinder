//! "Add to playlist": which lists it offers, in what order, their second lines and what a tap does.

use super::*;
use cinder_ui::model::PlaylistRow;
use cinder_ui::sheet5::pick;

/// The lists songs can be added to (the player's own), the newest edit first.
pub(super) fn pick_items(s: &Snapshot) -> Vec<&PlaylistRow> {
    let mut mine: Vec<_> = s.playlists.iter().filter(|p| p.user).collect();
    mine.sort_by(|a, b| a.by_edited(b));
    mine
}

/// "12 songs, edited 3 days ago", in local days; only the count with no date. An edit more than
/// six days old, or ahead of the clock, is told by its date.
fn second_line(tracks: u32, at: Option<i64>, now: i64) -> String {
    use cinder_ui::ui_format;
    let songs = cinder_ui::lib5::n_songs(tracks as usize);
    let Some(at) = at else {
        return songs;
    };
    let (was, is) = (now_ui::local_time(at), now_ui::local_time(now));
    let day = |t: &libc::tm| {
        cinder_ui::clockset::days_from_civil(t.tm_year + 1900, t.tm_mon + 1, t.tm_mday)
    };
    match day(&is) - day(&was) {
        0 => ui_format!("{songs}, edited today", songs = songs),
        1 => ui_format!("{songs}, edited yesterday", songs = songs),
        n @ 2..=6 => ui_format!("{songs}, edited {n} days ago", songs = songs, n = n),
        _ => {
            let year = (was.tm_year != is.tm_year).then_some(was.tm_year + 1900);
            let date = cinder_ui::lock5::short_date(was.tm_mday, was.tm_mon as usize, year);
            ui_format!("{songs}, edited {date}", songs = songs, date = date)
        }
    }
}

pub(super) fn draw_pick(
    c: &mut Canvas,
    t: &Theme,
    f: &FontSet,
    size: Size,
    s: &Snapshot,
    scroll: i32,
) {
    let now = crate::backend::now_unix();
    let items: Vec<pick::Pick> = pick_items(s)
        .into_iter()
        .map(|p| pick::Pick {
            name: &p.name,
            sub: second_line(p.tracks, p.edited_at, now),
            album: p.cover_album_id,
            art: &p.art,
        })
        .collect();
    pick::draw(c, t, f, size, &s.thumbs, &items, scroll);
}

impl Ui {
    /// Open "Add to playlist" for these songs. `name` starts a new one off.
    pub(super) fn add_to_list(&mut self, ids: Vec<i64>, name: String) {
        (self.typing.adding, self.typing.adding_name) = (ids, name);
        (self.pick_scroll, self.sheet, self.dirty) = (0, Some(Sheet::Pick), true);
    }

    /// "Add to playlist": a new one, or one of the player's own.
    pub(super) fn tap_pick(&mut self, y: i32) {
        let items = pick_items(&self.snap);
        match pick::hit(self.size, items.len(), self.pick_scroll, y) {
            SheetHit::Item(i) => {
                let to = i.checked_sub(1).map(|k| items[k].id);
                self.sheet = None;
                let ids = std::mem::take(&mut self.typing.adding);
                match to {
                    Some(id) => self.edit(Edit::Add(id, ids)),
                    None => {
                        let start = std::mem::take(&mut self.typing.adding_name);
                        self.name(Naming::New(ids), &start);
                    }
                }
            }
            SheetHit::Close => self.sheet = None,
            SheetHit::Panel => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(id: i64, name: &str, user: bool, edited_at: Option<i64>) -> PlaylistRow {
        PlaylistRow {
            id,
            name: name.into(),
            user,
            edited_at,
            ..Default::default()
        }
    }

    #[test]
    fn lists_come_newest_edit_first_then_by_name() {
        let s = Snapshot {
            playlists: std::sync::Arc::new(vec![
                list(1, "Zed", true, None),
                list(2, "Old", true, Some(100)),
                list(3, "Smart", false, Some(900)),
                list(4, "Abe", true, None),
                list(5, "New", true, Some(500)),
                list(6, "Also new", true, Some(500)),
            ]),
            ..Snapshot::default()
        };
        let names: Vec<&str> = pick_items(&s).iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["Also new", "New", "Old", "Abe", "Zed"]);
    }

    #[test]
    fn the_second_line_says_when() {
        // Midday, so whole days back stay whole days in any zone.
        let day = 86_400;
        let now = cinder_ui::clockset::days_from_civil(2026, 12, 26) * day + day / 2;
        let ago = |d: i64| second_line(12, Some(now - d * day), now);
        assert_eq!(ago(0), "12 songs, edited today");
        assert_eq!(ago(1), "12 songs, edited yesterday");
        assert_eq!(ago(3), "12 songs, edited 3 days ago");
        assert_eq!(ago(6), "12 songs, edited 6 days ago");
        assert_eq!(ago(7), "12 songs, edited 19 Dec");
        assert_eq!(ago(47), "12 songs, edited 9 Nov");
        assert_eq!(ago(412), "12 songs, edited 9 Nov 2025");
        // The clock behind the stamp: the date, not "today".
        assert_eq!(ago(-3), "12 songs, edited 29 Dec");
        assert_eq!(ago(-10), "12 songs, edited 5 Jan 2027");
        assert_eq!(second_line(1, None, now), "1 song");
        assert_eq!(second_line(12, None, now), "12 songs");
    }
}
