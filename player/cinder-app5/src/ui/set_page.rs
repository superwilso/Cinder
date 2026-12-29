//! The pages that are one list of rows (`set5`): what each one says, and its layout, kept between
//! frames for draw, drag and tap. A server's folder has 200 rows, and wrapping their words each
//! frame made the scroll stutter.

use super::*;
use crate::sound;
use cinder_ui::i18n::{self, Language};
use cinder_ui::set5::{self, Laid};
use std::borrow::Cow;

pub(super) struct SetPage {
    pub title: Cow<'static, str>,
    pub rows: Vec<set5::Row>,
    /// A Settings page: laid out with no playing bar.
    pub settings: bool,
}

/// What a layout reads besides its rows. The theme's colours move nothing. Its sizes, faces and row
/// style are the look's, and `look::set_active` leaks each one, so an address is one look's own.
/// The language picks the face of a Chinese or Japanese word the rows do not translate. The fonts
/// are one set a `Ui`, and v0.5 never gives it a user's font.
#[derive(PartialEq)]
struct Key {
    size: Size,
    settings: bool,
    look: usize,
    scale: u32,
    top_bar: bool,
    language: Language,
}

impl Key {
    fn now(size: Size, settings: bool) -> Key {
        Key {
            size,
            settings,
            look: std::ptr::from_ref(cinder_ui::look::active()) as usize,
            scale: cinder_ui::text::scale_pct(),
            top_bar: lib5::top_bar(),
            language: i18n::current(),
        }
    }
}

/// The page as drawn last.
pub(super) struct Kept {
    screen: Screen,
    key: Key,
    pub rows: Vec<set5::Row>,
    pub laid: Arc<Laid>,
    /// Nothing was tapped since: a drag need not ask for the rows.
    pub current: bool,
}

impl Ui {
    /// Sound's rows: a Delete tapped once asks for the second tap.
    pub(super) fn sound_rows(&self, p: sound::Page) -> (Vec<set5::Row>, Vec<sound::Do>) {
        let (mut rows, acts) = sound::rows(p);
        if let Some(r) = (self.sure.and(self.asking)).and_then(|i| rows.get_mut(i)) {
            r.sub = i18n::text("Tap again to delete").into();
            r.kind = set5::Kind::Act(true);
        }
        (rows, acts)
    }

    /// The list page on screen, None on any other screen.
    pub(super) fn set_page(&self, s: &Snapshot) -> Option<SetPage> {
        let asking = self.sure.and(self.asking);
        let (title, rows): (Cow<'static, str>, _) = match self.screen {
            Screen::Sound(p) => (sound::title(p).into(), self.sound_rows(p).0),
            Screen::Bt(p) => (crate::bt::title(p).into(), crate::bt::rows(p, asking).0),
            Screen::Usb => (crate::usb::title().into(), crate::usb::rows()),
            Screen::Fm => (crate::fm::title().into(), crate::fm::rows().0),
            Screen::UsbDac => (crate::usbdac::title().into(), crate::usbdac::rows().0),
            Screen::Books => (
                crate::books::title().into(),
                crate::books::rows(&s.library).0,
            ),
            Screen::Wifi(p) => (crate::wifi::title(p), crate::wifi::rows(p, asking).0),
            Screen::Rules => (
                crate::smart::title().into(),
                crate::smart::rows(&self.rules).0,
            ),
            Screen::Settings(g) => (
                crate::prefs::title(g).into(),
                crate::prefs::rows(g, s, asking).0,
            ),
            _ => return None,
        };
        Some(SetPage {
            title,
            rows,
            settings: matches!(self.screen, Screen::Settings(_)),
        })
    }

    /// `rows` laid out: the kept layout if these are its rows and nothing it reads has changed.
    pub(super) fn set_laid(&self, rows: &[set5::Row], settings: bool) -> Arc<Laid> {
        match &self.kept {
            Some(k) if k.key == Key::now(self.size, settings) && k.rows == rows => k.laid.clone(),
            _ => {
                let lay = if settings { set5::settings } else { set5::lay };
                Arc::new(lay(&self.fonts, &self.theme, self.size, rows))
            }
        }
    }

    /// What now asks for a second tap is scrolled wholly into view: a row or button half off the
    /// screen would ask where nobody can read it, and the second tap would still do it.
    pub(super) fn show_question(&mut self) {
        if self.del.is_some() {
            // Delete is the last thing on its page.
            self.page_scroll = self.page_max();
            return;
        }
        let Some(p) = self.sure.and_then(|_| self.set_page(&self.snap)) else {
            return;
        };
        // The asked row is the first that differs from the page with no question. Not from the page
        // as drawn: a question asked before, further up, has just gone from that one too.
        let sure = self.sure.take();
        let plain = self.set_page(&self.snap);
        self.sure = sure;
        let asked = plain.and_then(|q| p.rows.iter().zip(&q.rows).position(|(a, b)| a != b));
        let laid = self.set_laid(&p.rows, p.settings);
        let Some((y, h)) = asked.and_then(|i| laid.row_y(i)) else {
            return;
        };
        let max = laid.max_scroll(self.size);
        let view = laid.h - max;
        self.page_scroll = self.page_scroll.max(y + h - view).min(y).clamp(0, max);
    }

    /// Row `i` is not the one on screen: the list changed since it was drawn, as when a
    /// network or device comes or goes, and the finger was after another.
    pub(super) fn row_moved(&self, rows: &[set5::Row], i: usize) -> bool {
        let label = |rows: &[set5::Row]| rows.get(i).map(|r| r.label.clone());
        let drawn = self.kept.as_ref().filter(|k| k.screen == self.screen);
        drawn.is_some_and(|k| label(&k.rows) != label(rows))
    }

    /// What `draw` keeps of the page it draws.
    pub(super) fn keep_page(&self, rows: Vec<set5::Row>, settings: bool) -> Kept {
        Kept {
            screen: self.screen.clone(),
            key: Key::now(self.size, settings),
            laid: self.set_laid(&rows, settings),
            rows,
            current: true,
        }
    }

    /// How far the list page on screen scrolls. A drag asks at every step, so the drawn page
    /// answers while it is still the one there.
    pub(super) fn set_max(&self) -> Option<i32> {
        if let Some(k) = &self.kept {
            if k.current && k.screen == self.screen && k.key == Key::now(self.size, k.key.settings)
            {
                return Some(k.laid.max_scroll(self.size));
            }
        }
        let p = self.set_page(&self.snap)?;
        Some(self.set_laid(&p.rows, p.settings).max_scroll(self.size))
    }
}

#[cfg(test)]
mod tests {
    //! The looks, the text scale and the language are the process's, so these run in a child.

    use super::super::scene_tests::{in_child, player, reset, snapshot, CHILD};
    use super::*;
    use crate::wifi;
    use cinder_ui::look::{self, DataLook, FontV, RowV};

    /// The page `u` keeps draws as a new player's would.
    fn as_new(u: &mut Ui, s: &Arc<Snapshot>, what: &str) -> Vec<u32> {
        u.draw(s);
        // A list scrolled away leaves the return bar hidden, and a theme read then is refused.
        cinder_ui::hide5::set_bar(0);
        let mut new = player(u.size, s);
        new.screen = u.screen.clone();
        new.page_scroll = u.page_scroll;
        new.draw(s);
        assert!(
            u.canvas.buf == new.canvas.buf,
            "{what}: not as a new player"
        );
        new.canvas.buf.clone()
    }

    fn drawn(s: &Arc<Snapshot>, screen: Screen) -> Ui {
        cinder_ui::hide5::set_bar(0);
        let mut u = player(Size::Big, s);
        u.screen = screen;
        u.draw(s);
        u
    }

    #[test]
    fn a_kept_page_is_laid_again_when_what_it_reads_changes() {
        print!("{}", in_child("ui::set_page::tests::kept_worker"));
    }

    #[test]
    #[ignore = "a_kept_page_is_laid_again_when_what_it_reads_changes runs it"]
    fn kept_worker() {
        if std::env::var_os(CHILD).is_none() {
            return;
        }
        let dir = std::env::temp_dir().join(format!("app5-kept-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let s = Arc::new(snapshot());
        let _turn = reset(&dir);
        let page = Screen::Settings(Group::Playback);

        // A theme's row style, then its face, each on a page it wraps differently.
        type Change = fn(&mut DataLook);
        let looks: [(&str, Group, Change); 2] = [
            ("theme", Group::Playback, |d| d.row = RowV::Mono),
            ("font", Group::System, |d| d.font = FontV::Pixel),
        ];
        for (what, group, change) in looks {
            let mut u = drawn(&s, Screen::Settings(group));
            let before = u.canvas.buf.clone();
            let mut d = DataLook::default();
            change(&mut d);
            look::with_active(&d, || {
                assert!(as_new(&mut u, &s, what) != before, "{what} shows");
            });
        }

        let mut u = drawn(&s, page.clone());
        cinder_ui::text::set_scale_pct(140);
        as_new(&mut u, &s, "text size");
        cinder_ui::text::set_scale_pct(100);

        // The equaliser's bands take the room there is, and the top bar takes some.
        crate::sound_pages::cinder_set_vol_curve_available(1);
        let mut u = drawn(&s, Screen::Sound(sound::Page::Dac));
        let _ = crate::settings::set("v5_top_bar", "1");
        as_new(&mut u, &s, "top bar");
        let _ = crate::settings::set("v5_top_bar", "0");

        // A slider in the finger's hand, a frame between its moves.
        u.draw(&s);
        let (x, y) = (0..800)
            .map(|y| (30, y))
            .find(|&(x, y)| u.slide_begin(x, y))
            .expect("a band");
        u.draw(&s);
        u.slide_to(x, y + 40);
        u.draw(&s);
        u.slide_end();

        // The same words, another language: a Chinese one is drawn with another face.
        let mut u = drawn(&s, page.clone());
        let words = vec![set5::Row {
            label: "这是一个很长的名字，".repeat(6),
            sub: String::new(),
            kind: set5::Kind::Note,
        }];
        u.kept = Some(u.keep_page(words.clone(), false));
        {
            let _zh = i18n::enter(Language::from_token("zh-CN"));
            let new = set5::lay(&u.fonts, &u.theme, u.size, &words);
            assert_eq!(u.set_laid(&words, false).h, new.h, "language");
            as_new(&mut u, &s, "language");
        }

        // A server's folder: a drag and the frame after it use the layout there is.
        crate::servers::fake_folder(200);
        let mut u = drawn(&s, Screen::Wifi(wifi::Page::Folder(1)));
        let laid = u.kept.as_ref().unwrap().laid.clone();
        u.drag(500);
        u.draw(&s);
        assert_eq!(u.page_scroll, 500);
        assert!(Arc::ptr_eq(&laid, &u.kept.as_ref().unwrap().laid));
        // The scroll slid the return bar away, which a new player's page has not.
        u.hide = Default::default();
        as_new(&mut u, &s, "folder");

        // The shell's drag says no language of its own: the page is still the one drawn in the
        // player's, English here. Asked in another, it would be laid out again at every step.
        u.page_scroll = 0;
        u.kept = Some(u.keep_page(vec![words[0].clone(); 20], false));
        let end = u.kept.as_ref().unwrap().laid.max_scroll(u.size);
        *crate::ui().lock().unwrap() = Some(u);
        {
            let _zh = i18n::enter(Language::from_token("zh-CN"));
            crate::cinder_touch_drag(1_000_000);
        }
        let u = crate::ui().lock().unwrap().take().unwrap();
        assert_eq!(u.page_scroll, end, "the drawn page's end");
        // A − or + held is found in the rows as drawn too.
        let held = |language: &str| {
            let u = drawn(&s, Screen::Settings(Group::Clock));
            *crate::ui().lock().unwrap() = Some(u);
            let _language = i18n::enter(Language::from_token(language));
            let hold = |y| crate::cinder_reorder_begin_hold(420, y);
            let at: Vec<i32> = (0..800).step_by(4).map(hold).collect();
            *crate::ui().lock().unwrap() = None;
            at
        };
        let en = held("en");
        assert!(en.contains(&1));
        assert_eq!(en, held("zh-CN"));

        // A network turns up above another, between the frame and the tap.
        let scan = |t: &std::ffi::CStr| unsafe { wifi::cinder_set_wifi_scan(t.as_ptr()) };
        unsafe { wifi::cinder_set_wifi_status(c"state=on\n".as_ptr(), c"".as_ptr()) };
        scan(c"-50\twpa2\t6162\n-60\twpa2\t6364\n");
        let mut u = drawn(&s, Screen::Wifi(wifi::Page::Networks));
        let long = "61".repeat(32);
        let more = format!("-30\twpa2\t{long}\n-50\twpa2\t6162\n-60\twpa2\t6364\n");
        scan(&std::ffi::CString::new(more).unwrap());
        let (rows, _) = u.wifi_rows(wifi::Page::Networks);
        let i = rows.iter().position(|r| r.label == "cd").expect("the row");
        let l = set5::lay(&u.fonts, &u.theme, u.size, &rows);
        let (top, h) = l.row_y(i).unwrap();
        // Low in the row: as drawn, nothing is there yet.
        let y = set5::top(u.size) + top + h - 6;
        u.tap(100, y);
        assert_eq!(u.screen, Screen::Wifi(wifi::Page::Networks), "not drawn");
        u.draw(&s);
        u.tap(100, y);
        assert_eq!(u.screen, Screen::Name(Naming::WifiPassword(b"cd".to_vec())));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
