use super::*;

/// Both sizes, cropped and whole.
fn every() -> [Shown; 4] {
    let v = |size, crop| Shown {
        size,
        crop,
        small: false,
        ends: false,
    };
    use Size::{Big, Huge};
    [v(Big, true), v(Big, false), v(Huge, false), v(Huge, true)]
}

const ALL: [Hit; 7] = [
    Hit::Like,
    Hit::Info,
    Hit::Shuffle,
    Hit::Prev,
    Hit::PlayPause,
    Hit::Next,
    Hit::Repeat,
];

#[test]
fn every_control_has_a_target_at_least_56_px() {
    for size in every() {
        for n in 2..=5 {
            let l = layout(size, true, n);
            for h in ALL
                .iter()
                .copied()
                .chain((0..n as u8).map(Hit::Toolbar))
                .chain([Hit::Lyrics])
            {
                let (_, _, w, ht) = l
                    .at(h)
                    .unwrap_or_else(|| panic!("{size:?}: no {h:?}"))
                    .bounds();
                let min = if h == Hit::Lyrics { 44 } else { 56 };
                assert!(w >= min && ht >= min, "{size:?} {h:?} is {w}x{ht}");
            }
        }
    }
}

#[test]
fn a_tap_on_each_drawn_control_answers_that_control() {
    for size in every() {
        let g = geo(size);
        let l = layout(size, false, 4);
        let ty = g.row_top + g.row_h / 2;
        let r = row(g, &Slots::default());
        let want = [
            Hit::Shuffle,
            Hit::Prev,
            Hit::PlayPause,
            Hit::Next,
            Hit::Repeat,
        ];
        assert_eq!(r.iter().map(|b| b.0).collect::<Vec<_>>(), want);
        for (_, x, _, _) in &r {
            let h = r.iter().find(|b| b.1 == *x).unwrap().0;
            assert_eq!(l.hit(*x, ty), Some(h), "{size:?}");
        }
        let (hx, hy, hw, hh) = heart_rect(g, &Slots::default());
        assert_eq!(l.hit(hx + hw / 2, hy + hh / 2), Some(Hit::Like));
        assert_eq!(l.hit(SIDE + 10, g.title_top + 10), Some(Hit::Info));
        for i in 0..4 {
            assert_eq!(l.hit(i * 120 + 60, 790), Some(Hit::Toolbar(i as u8)));
        }
    }
}

#[test]
fn the_rail_band_belongs_to_the_rail() {
    for size in every() {
        let l = layout(size, true, 5);
        for y in l.rail.grab_top..=l.rail.grab_bot {
            for x in (0..480).step_by(8) {
                assert_eq!(
                    l.hit(x, y),
                    None,
                    "{size:?} ({x},{y}) is a target inside the rail band"
                );
            }
        }
    }
}

#[test]
fn nothing_runs_off_the_screen_or_into_anything() {
    let _scale = crate::text::scale_guard();
    let f = FontSet::load();
    let t = Theme::day();
    let np = NowPlaying {
        title: "Atlas Hands (a much longer remix title that has to scroll)",
        artist: "Benjamin Francis Leftwich",
        ..sample()
    };
    for size in every() {
        let mut c = Canvas::new();
        c.track_text();
        render(
            &mut c,
            &t,
            &f,
            &np,
            size,
            &[
                Tool::Library,
                Tool::UpNext,
                Tool::Bluetooth,
                Tool::Places,
                Tool::Settings,
            ],
        );
        assert_eq!(c.oob_x(), 0, "{size:?}");
        assert!(
            c.text_collisions().is_empty(),
            "{size:?}: {:?}",
            c.text_collisions()
        );
    }
}

#[test]
fn tool_tokens_round_trip() {
    for t in Tool::ALL {
        assert_eq!(Tool::from_token(t.token()), Some(t));
    }
    assert_eq!(Tool::from_token("nope"), None);
}

/// Night's own layout: every control where the day has it, the song beside its small cover, and
/// nothing over the edge; the cover is dimmer than the day's either way.
#[test]
fn night_is_a_small_dim_cover_with_the_song_beside_it() {
    let _scale = crate::text::scale_guard();
    let f = FontSet::load();
    let np = NowPlaying {
        title: "Atlas Hands (a much longer remix title that has to scroll)",
        ..sample()
    };
    for day in every() {
        let v = Shown { small: true, ..day };
        let (l, d) = (layout(v, true, 4), layout(day, true, 4));
        for h in [Hit::Like, Hit::PlayPause, Hit::Next, Hit::Toolbar(0)] {
            assert_eq!(l.at(h), d.at(h), "{v:?} {h:?} stays put");
        }
        let (x, y, w, h) = l.at(Hit::Lyrics).unwrap().bounds();
        assert_eq!(l.hit(x + w / 2, y + h / 2), Some(Hit::Lyrics));
        let (_, y, _, h) = l.at(Hit::Info).unwrap().bounds();
        assert_eq!(l.hit(300, y + h / 2), Some(Hit::Info));
        let mut c = Canvas::new();
        c.track_text();
        render(&mut c, &Theme::night(), &f, &np, v, &Tool::DEFAULT);
        assert_eq!(c.oob_x(), 0);
        assert!(c.text_collisions().is_empty(), "{:?}", c.text_collisions());
        let light = |t: &Theme, v| {
            let mut c = Canvas::new();
            render(&mut c, t, &f, &np, v, &Tool::DEFAULT);
            c.to_rgb_bytes().iter().map(|b| *b as u64).sum::<u64>()
        };
        let (small, big) = (light(&Theme::night(), v), light(&Theme::night(), day));
        assert!(small * 3 < big && big < light(&Theme::day(), day));
    }
}

/// The owner's rule (12-01): the cover and the controls share the room, so no band of the screen
/// is left over between them.
#[test]
fn nothing_between_the_cover_and_the_toolbar_is_left_empty() {
    for v in every() {
        let g = geo(v);
        let play = (
            g.row_top + g.row_h / 2 - g.buttons()[2].0 / 2,
            g.buttons()[2].0,
        );
        let mut bands = vec![
            g.cover(),
            (g.title_top, g.heart),
            (g.rail_band().0, g.rail_band().1 - g.rail_band().0),
            (g.times_base - g.times_px as i32, g.times_px as i32),
            play,
            (g.bar_top, crate::canvas::H as i32 - g.bar_top),
        ];
        // At Big, Play stands between the times (owner 12-14): they share a band.
        if v.size == Size::Big {
            assert!(clears_the_times(g, &Slots::default()), "{v:?}");
            assert!(
                bands[3].0 >= g.rail_bot - 2,
                "{v:?}: the times are on the bar"
            );
            bands.remove(3);
        }
        assert_eq!(g.cover().0, g.top);
        for w in bands.windows(2) {
            let gap = w[1].0 - (w[0].0 + w[0].1);
            assert!((-2..=24).contains(&gap), "{v:?}: {gap} px between {w:?}");
        }
    }
    assert!(!shown(Size::Big, Cover::BySize).crop);
    assert!(!shown(Size::Huge, Cover::BySize).crop);
    assert!(shown(Size::Huge, Cover::Crop).crop);
    assert!(!shown(Size::Big, Cover::Whole).crop);
}

/// The album follows the artist at Big (owner 12-14), cut where the line ends and never scrolling;
/// a live source, Huge and Night's small cover have none.
#[test]
fn the_album_follows_the_artist_at_big() {
    let _scale = crate::text::scale_guard();
    let f = FontSet::load();
    let t = Theme::day();
    let px = |np: &NowPlaying, v: Shown| {
        let mut c = Canvas::new();
        render(&mut c, &t, &f, np, v, &Tool::DEFAULT);
        c.to_rgb_bytes()
    };
    let of = |artist: &'static str, album: &'static str| NowPlaying {
        artist,
        album,
        ..sample()
    };
    let (with, none) = (of("Low", "Hey What"), of("Low", ""));
    for v in every() {
        let shows = v.size == Size::Big;
        assert_eq!(px(&with, v) != px(&none, v), shows, "{v:?}");
        let v = Shown { small: true, ..v };
        assert!(px(&with, v) == px(&none, v), "{v:?}");
    }
    // Cropped, the artist leaves a long album one letter's room: it stays out.
    let (long, none) = (sample(), of(sample().artist, ""));
    assert!(px(&long, every()[0]) == px(&none, every()[0]));
    assert!(px(&long, every()[1]) != px(&none, every()[1]));
}

/// "Next songs at night" (owner 12-01): only beside the small cover, clear of every target, and
/// tall enough for its rows.
#[test]
fn the_next_songs_sit_in_nights_empty_middle() {
    for (v, line) in every().into_iter().flat_map(|v| [(v, false), (v, true)]) {
        assert_eq!(next_rect(v, line), None, "{v:?}");
        let small = Shown { small: true, ..v };
        let (x, y, w, h) = next_rect(small, line).unwrap();
        let rows = if line { 1 } else { 2 };
        assert!(h >= rows * 64, "{small:?} line={line}: {h} px");
        let l = layout(small, true, 4);
        for py in (y..y + h).step_by(4) {
            for px in (x..x + w).step_by(8) {
                assert_eq!(l.hit(px, py), None, "{small:?} ({px},{py})");
            }
        }
    }
}

/// Adjust's Lyrics line (owner 12-03): across the cover's foot, inside the cover; beside Night's
/// small cover, under the cover and above the next songs. Never on a target.
#[test]
fn the_lyric_line_sits_on_the_cover_or_nights_middle() {
    for v in every() {
        for v in [v, Shown { small: true, ..v }] {
            let (x, y, w, h) = line_rect(v);
            let (cx, cy, cw, ch) = cover_rect(v);
            if v.small {
                assert!(y > cy + ch, "{v:?}: under the small cover");
                let (_, ny, _, _) = next_rect(v, true).unwrap();
                assert!(y + h <= ny, "{v:?}: above the next songs");
            } else {
                assert!(
                    x >= cx && x + w <= cx + cw && y >= cy && y + h == cy + ch,
                    "{v:?}"
                );
            }
            let l = layout(v, false, 4);
            for py in (y..y + h).step_by(4) {
                for px in (x..x + w).step_by(8) {
                    assert_eq!(l.hit(px, py), None, "{v:?} ({px},{py})");
                }
            }
        }
    }
}

/// A marker line ("♬", from a real .lrc) or a blank one draws no band; words do.
#[test]
fn the_lyric_line_skips_markers() {
    let f = FontSet::load();
    let t = Theme::day();
    let v = shown(Size::Big, Cover::BySize);
    let drawn = |line: &str| {
        let mut c = Canvas::new();
        c.fill(t.bg);
        let before = c.to_rgb_bytes();
        render_line(&mut c, &t, &f, v, line);
        c.to_rgb_bytes() != before
    };
    assert!(!drawn("♬"));
    assert!(!drawn("  "));
    assert!(drawn("Relax yourself, girl"));
}

/// With nothing to draw, the visualiser says why in words that can be read: the second line was
/// 11 px at every size, the only text that small in v0.5 (seen on the player at Huge, 12-24).
#[test]
fn an_empty_visualiser_says_why_in_words_that_can_be_read() {
    let _scale = crate::text::scale_guard();
    let f = FontSet::load();
    let np = NowPlaying {
        viz_size: viz::ON,
        viz_levels: None,
        ..sample()
    };
    for day in every() {
        for small in [false, true] {
            let v = Shown { small, ..day };
            let mut c = Canvas::new();
            c.track_text();
            viz::draw(&mut c, &Theme::day(), &f, &np, v);
            assert!(c.text_collisions().is_empty(), "{v:?}");
            let blank = Canvas::new().to_rgb_bytes();
            let px = c.to_rgb_bytes();
            let row = W * 3;
            let inked: Vec<usize> = (0..crate::H)
                .filter(|y| px[y * row..][..row] != blank[y * row..][..row])
                .collect();
            let (_, y, _, h) = viz::viz_rect(v);
            let (first, last) = (inked[0] as i32, *inked.last().unwrap() as i32);
            assert!(
                first >= y && last < y + h,
                "{v:?}: {first}..{last} leaves its box"
            );
            // The last line is all capitals: its height is the letters' height.
            let line = inked
                .windows(2)
                .rev()
                .take_while(|w| w[1] == w[0] + 1)
                .count()
                + 1;
            assert!(line >= 12, "{v:?}: letters {line} px high");
        }
    }
}
