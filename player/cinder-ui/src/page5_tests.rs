//! `page5`'s tests: where things are placed, and that taps land on them.

mod page {
    use super::super::*;

    /// The smart playlist's tile is no palette's colour: it still follows Night's step.
    #[test]
    fn the_smart_tile_follows_nights_step() {
        let lit = |t: Theme| {
            let mut c = Canvas::new();
            smart_tile(&mut c, &t, 0, 0, 100);
            c.to_rgb_bytes()[0]
        };
        assert_eq!(lit(Theme::night()), 0x47);
        assert_eq!(lit(Theme::night().scaled(22)), 15);
    }

    /// Every target answers where it is placed, scrolled or not; chips wrap inside the margins.
    #[test]
    fn taps_land_on_what_is_drawn() {
        let _scale = crate::text::scale_guard();
        let (f, t) = (FontSet::load(), Theme::day());
        let chip = |w: &str| Chip {
            word: w.into(),
            main: false,
            icon: None,
            at: Spot::Row,
        };
        let chips = ["Like", "Add to playlist", "Album", "Artist"].map(chip);
        let mut items = vec![
            Item::Sec("ALBUMS"),
            Item::Album(1, "A".into(), "2020".into()),
        ];
        items.extend((0..12).map(|i| Item::Song(i, Some(i as u32 + 1))));
        items.push(Item::Field(
            "File",
            "/contents/MUSIC/A very long artist name/A longer album name/01 a song.flac".into(),
        ));
        for size in [Size::Big, Size::Huge] {
            let mut p = Page {
                size,
                head: "Song info",
                title: "A title that takes two lines at this width",
                sub: "Artist",
                facts: &[],
                rail: 0,
                links: true,
                bottom: false,
                round: false,
                smart: false,
                bare: false,
                cover: None,
                album: 0,
                art: "x",
                stars: Some(3),
                chips: &chips,
                items: &items,
                joined: &[],
                above: &[],
                scroll: 0,
            };
            let l = lay(&f, &t, &p);
            let tp = top(size);
            assert_eq!(hit(&p, &l, 30, tp - 20), Some(PageHit::Back));
            let x0 = SIDE + hero(size) + 16;
            let at = hit(&p, &l, x0 + 3 * star_pitch(&p) + 5, tp + l.stars_y + 10);
            assert_eq!(at, Some(PageHit::Star(4)));
            assert!(x0 + 5 * star_pitch(&p) <= W as i32, "five stars fit");
            for (i, &(x, y, w, _)) in l.chips.iter().enumerate() {
                assert!(x >= SIDE && x + w <= W as i32 - SIDE);
                assert_eq!(hit(&p, &l, x + 5, tp + y + 5), Some(PageHit::Chip(i)));
            }
            assert!(l.chips[0].1 >= l.stars_y + STAR_H);
            let last = l.items.len() - 1;
            assert!(l.items[last].3 > 60, "a long path wraps");
            p.scroll = l.max_scroll(size);
            assert!(p.scroll > 0);
            let y = tp + l.items[last - 1].1 - p.scroll + 10;
            assert_eq!(hit(&p, &l, 240, y), Some(PageHit::Item(last - 1)));
            assert_eq!(hit(&p, &l, 470, y), Some(PageHit::More(last - 1)));
            assert_eq!(hit(&p, &l, 470, 795), Some(PageHit::PlayPause));
            assert_eq!(hit(&p, &l, 100, 795), Some(PageHit::Return));
        }
    }

    /// Play and Shuffle share the row under the cover, Play next and Play later the one beneath,
    /// and Edit is beside the cover: at both sizes, for a short name and a long one.
    #[test]
    fn the_buttons_stand_in_two_rows_and_edit_beside_the_cover() {
        let _scale = crate::text::scale_guard();
        let (f, t) = (FontSet::load(), Theme::day());
        let chips = crate::preview::chips(&["Play", "Shuffle", "Play next", "Play later", "Edit"]);
        let facts = ["14 songs".to_string(), "Updated 3 days ago".into()];
        let long = "A playlist with a name that takes two lines of the header at least";
        for (size, title, bare) in [
            (Size::Big, "Walk home", false),
            (Size::Huge, "Walk home", false),
            (Size::Big, long, false),
            (Size::Huge, long, false),
            (Size::Big, "", true),
            (Size::Huge, "", true),
        ] {
            let p = Page {
                size,
                head: "Playlist",
                title,
                sub: "Added in the last 30 days",
                facts: if bare { &[] } else { &facts },
                rail: 0,
                links: false,
                bottom: false,
                round: false,
                smart: false,
                bare,
                cover: None,
                album: 0,
                art: "x",
                stars: None,
                chips: &chips,
                items: &[],
                joined: &[],
                above: &[],
                scroll: 0,
            };
            let l = lay(&f, &t, &p);
            let end = W as i32 - SIDE;
            let [play, shuffle, next, later, edit] = l.chips[..] else {
                panic!("five buttons");
            };
            for (a, b) in [(play, shuffle), (next, later)] {
                assert_eq!((a.0, b.0 + b.2), (SIDE, end), "a row fills the width");
                assert_eq!((a.1, a.2, a.3), (b.1, b.2, b.3), "equal shares");
                assert_eq!(b.0, a.0 + a.2 + CHIP_GAP);
            }
            assert_eq!(next.1, play.1 + play.3 + CHIP_GAP);
            assert!(edit.0 >= text_x(&p) && edit.0 + edit.2 == end);
            assert!(edit.1 + edit.3 < play.1 && play.1 >= hero(size) * !bare as i32);
            let text = l.facts_y + l.facts_lh * p.facts.len() as i32;
            assert!(bare || edit.1 >= text, "{size:?}: clear of the facts");
            assert_eq!(l.foot, next.1 + next.3);
            for (i, &(x, y, w, h)) in l.chips.iter().enumerate() {
                let at = hit(&p, &l, x + w / 2, top(size) + y + h / 2);
                assert_eq!(at, Some(PageHit::Chip(i)));
            }
        }
    }

    /// A page shorter than the screen grows its rows to fill it, none past `row_max`, and a tap
    /// lands on the row as drawn; a page that already fills the screen keeps its heights.
    #[test]
    fn a_short_page_fills_the_body() {
        let _scale = crate::text::scale_guard();
        let (f, t) = (FontSet::load(), Theme::day());
        for size in [Size::Big, Size::Huge] {
            let g = lib5::geo(size);
            let body = lib5::ret_top(size) - top(size);
            let page = |items: &[Item]| {
                let p = Page {
                    size,
                    head: "Album",
                    title: "T",
                    sub: "",
                    facts: &[],
                    rail: 0,
                    links: false,
                    bottom: false,
                    round: false,
                    smart: false,
                    bare: false,
                    cover: None,
                    album: 0,
                    art: "x",
                    stars: None,
                    chips: &[],
                    items,
                    joined: &[],
                    above: &[],
                    scroll: 0,
                };
                let l = lay(&f, &t, &p);
                (p.items.to_vec(), l)
            };
            let few: Vec<Item> = (0..3)
                .map(|i| Item::Album(i, "A".into(), "2020".into()))
                .collect();
            let (items, l) = page(&few);
            assert!(
                l.items.iter().all(|r| r.3 <= g.row_max),
                "none past row_max"
            );
            assert!(l.items.iter().all(|r| r.3 > g.row_h), "all grew");
            let p = Page {
                size,
                head: "",
                title: "T",
                sub: "",
                facts: &[],
                rail: 0,
                links: false,
                bottom: false,
                round: false,
                smart: false,
                bare: false,
                cover: None,
                album: 0,
                art: "x",
                stars: None,
                chips: &[],
                items: &items,
                joined: &[],
                above: &[],
                scroll: 0,
            };
            let last = l.items[2];
            let y = top(size) + last.1 + last.3 - 4;
            assert_eq!(hit(&p, &l, 240, y), Some(PageHit::Item(2)));
            // Enough rows to fill the body leave nothing to share out.
            let many: Vec<Item> = (0..12)
                .map(|i| Item::Album(i, "A".into(), "2020".into()))
                .collect();
            let (_, l) = page(&many);
            assert!(l.items.iter().all(|r| r.3 == g.row_h));
            // Few enough that every row hits its cap: the rows end short of the body.
            let (_, l) = page(&few[..1]);
            assert_eq!(l.items[0].3, g.row_max);
            assert!(l.h < body);
            // In between, the body is filled exactly.
            let some: Vec<Item> = (0..4)
                .map(|i| Item::Album(i, "A".into(), "2020".into()))
                .collect();
            let (_, l) = page(&some);
            let (a, b) = (l.items[0], l.items[3]);
            assert!(b.1 + b.3 + 16 == l.h && l.h <= body && a.3 <= g.row_max);
        }
    }
}

mod play_for {
    use super::super::*;
    use crate::set5::{Kind, Row};

    fn rows(over: bool) -> Vec<Row> {
        let row = |label: &str, sub: &str, kind| Row {
            label: label.into(),
            sub: sub.into(),
            kind,
        };
        let w = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let mut r = vec![row(
            "How long",
            "",
            Kind::Pick(w(&["15 min", "30 min", "60 min", "Other"]), 3),
        )];
        r.push(row("", "", Kind::Stepper("10 min".into())));
        if over {
            r.push(row(
                "From",
                "",
                Kind::Pick(w(&["The Complete Village Vanguard Recordings, 1961"]), 0),
            ));
            r.push(row(
                "",
                "",
                Kind::Pick(w(&["Library", "Forgotten", "Unplayed"]), usize::MAX),
            ));
        } else {
            r.push(row(
                "From",
                "",
                Kind::Pick(w(&["Library", "Forgotten", "Unplayed"]), 0),
            ));
        }
        r.push(row("17:20", "1 song", Kind::Total));
        r.push(row(
            "Nothing here is as short as 10 minutes.",
            "",
            Kind::Note,
        ));
        r.push(row(
            "",
            "",
            Kind::Actions(w(&["Play", "Mix again", "Save"])),
        ));
        r
    }

    /// Every target of the header answers where it is drawn, scrolled or not; the cover's old
    /// place is not the cover; songs below still answer.
    #[test]
    fn the_header_answers_where_it_is_drawn() {
        let _scale = crate::text::scale_guard();
        let (f, t) = (FontSet::load(), Theme::day());
        let items: Vec<Item> = (0..8).map(|i| Item::Song(i, None)).collect();
        for size in [Size::Big, Size::Huge] {
            for over in [false, true] {
                let above = rows(over);
                for scroll in [0, 90] {
                    let p = Page {
                        size,
                        head: "Play for…",
                        title: "",
                        sub: "",
                        facts: &[],
                        rail: 0,
                        links: false,
                        bottom: false,
                        round: false,
                        smart: false,
                        bare: false,
                        cover: None,
                        album: 0,
                        art: "",
                        stars: None,
                        chips: &[],
                        items: &items,
                        joined: &[],
                        above: &above,
                        scroll,
                    };
                    let l = lay(&f, &t, &p);
                    let (tp, rt) = (top(size), lib5::ret_top(size));
                    let (a, _) = l.above.as_ref().unwrap();
                    let mut boxes = Vec::new();
                    for i in 0..above.len() {
                        for (k, (x, y, w, h)) in a.opt_rects(i).into_iter().enumerate() {
                            assert!(x >= SIDE && x + w <= W as i32 - SIDE, "{size:?} row {i}");
                            assert!(h >= 56, "{size:?} row {i} is {h} high");
                            let sy = tp + y - scroll;
                            if sy >= tp && sy + h <= rt {
                                let got = hit(&p, &l, x + w / 2, sy + h / 2);
                                let want = PageHit::Above(crate::set5::SetHit::Opt(i, k));
                                assert_eq!(got, Some(want), "{size:?} scroll {scroll} row {i}");
                            }
                            boxes.push((x, y, w, h));
                        }
                    }
                    for (n, a) in boxes.iter().enumerate() {
                        for b in &boxes[n + 1..] {
                            let apart = a.0 + a.2 <= b.0
                                || b.0 + b.2 <= a.0
                                || a.1 + a.3 <= b.1
                                || b.1 + b.3 <= a.1;
                            assert!(apart, "{size:?} {a:?} overlaps {b:?}");
                        }
                    }
                    if scroll == 0 {
                        assert_ne!(hit(&p, &l, SIDE + 10, tp + 10), Some(PageHit::Cover));
                    }
                    let (_, its) = l.rects(size);
                    for (i, &(x, y, w, h)) in its.iter().enumerate() {
                        let sy = y - scroll;
                        if sy >= tp && sy + h <= rt {
                            assert_eq!(hit(&p, &l, x + 100, sy + h / 2), Some(PageHit::Item(i)));
                            assert_eq!(hit(&p, &l, x + w - 20, sy + h / 2), Some(PageHit::More(i)));
                        }
                    }
                }
            }
        }
    }

    /// The Moods page: every tile and the row under them answer where they are drawn, fit above
    /// the return bar, and there is no cover to tap. A mood's page starts with its buttons.
    #[test]
    fn mood_tiles_fill_the_screen_and_answer() {
        let _scale = crate::text::scale_guard();
        let (f, t) = (FontSet::load(), Theme::day());
        let mut items = vec![Item::Tile(Glyph::Calm, "Calm", "9 songs".into()); 6];
        items.push(Item::Link(Glyph::Gear, "Mood settings"));
        let chips = crate::preview::chips(&["Play", "Shuffle", "Play next", "Play later", "Save"]);
        let data = crate::preview::AlbumData::new(&Default::default());
        for size in [Size::Big, Size::Huge] {
            let mut p = Page {
                bare: true,
                sub: "",
                chips: &[],
                items: &items,
                ..data.page(size, "", "", "")
            };
            let l = lay(&f, &t, &p);
            assert_eq!(l.max_scroll(size), 0, "{size:?} fits");
            for (i, (x, y, w, h)) in l.rects(size).1.into_iter().enumerate() {
                assert!(h >= 84 && y + h <= lib5::ret_top(size));
                for (x, y) in [(x.max(1), y), (x + w - 1, y + h - 1)] {
                    assert_eq!(hit(&p, &l, x, y), Some(PageHit::Item(i)), "{size:?} {i}");
                }
            }
            (p.chips, p.sub) = (&chips, "9 songs");
            let l = lay(&f, &t, &p);
            for (i, (x, y, w, h)) in l.rects(size).0.into_iter().enumerate() {
                let at = hit(&p, &l, x + w / 2, y + h / 2);
                assert_eq!(at, Some(PageHit::Chip(i)), "{size:?}");
            }
        }
    }
}
