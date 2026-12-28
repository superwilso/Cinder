//! How the Library page is arranged: the words of a theme's `library.*`. The player has two of its
//! own, the layout and the lists (`v5_lib_*`), and they go over the theme's; the theme's over
//! Cinder's.

use super::View;

crate::look::variants!(
    /// The page: `name` is the header's name as a picker, Cinder's own.
    Arrange { Name = "name", Tabs = "tabs", TabsBelow = "tabs-below", Front = "front", Slim = "slim" }
);
crate::look::variants!(
    /// Where Shuffle is. A page left alone draws its own.
    ShuffleAt { Bar = "bar", Button = "button", Off = "off" }
);
crate::look::variants!(
    /// The rows' height beside the layout's own.
    Spacing { Normal = "normal", Roomy = "roomy", Close = "close" }
);
crate::look::variants!(Covers { Square = "square", Round = "round", None = "none" });
crate::look::variants!(
    /// Artist headings on Albums, while they are sorted by artist.
    Headings { Off = "off", On = "on" }
);

/// The lists, in the order they are shown. At least one.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Lists {
    n: u8,
    v: [View; 8],
}

impl Default for Lists {
    fn default() -> Self {
        use View::*;
        Lists::of(&[Songs, Albums, Artists, Playlists, Books, Folders])
    }
}

impl Lists {
    fn of(views: &[View]) -> Lists {
        let mut l = Lists {
            n: 0,
            v: [View::Songs; 8],
        };
        views.iter().for_each(|v| l.push(*v));
        l
    }

    /// A list already there stays where it is.
    pub fn push(&mut self, v: View) {
        if !self.contains(&v) {
            self.v[self.n as usize] = v;
            self.n += 1;
        }
    }

    /// `songs, albums, books`: words of [`View::token`], by commas or spaces.
    pub fn parse(s: &str) -> Option<Lists> {
        let mut l = Lists::of(&[]);
        for w in s.split([',', ' ']).filter(|w| !w.is_empty()) {
            l.push(View::ALL.into_iter().find(|v| v.token() == w)?);
        }
        (l.n > 0).then_some(l)
    }

    pub fn word(&self) -> String {
        self.iter().map(|v| v.token()).collect::<Vec<_>>().join(",")
    }

    pub fn iter(&self) -> impl Iterator<Item = View> + '_ {
        self.v[..self.n as usize].iter().copied()
    }

    pub fn contains(&self, v: &View) -> bool {
        self.v[..self.n as usize].contains(v)
    }

    /// Without `v`, unless it is the last one.
    pub fn without(&self, v: View) -> Lists {
        match self.iter().filter(|w| *w != v).collect::<Vec<_>>() {
            rest if rest.is_empty() => *self,
            rest => Lists::of(&rest),
        }
    }

    /// With the list at `from` moved to `to`.
    pub fn moved(&self, from: usize, to: usize) -> Lists {
        let mut v: Vec<View> = self.iter().collect();
        if from < v.len() && to < v.len() {
            let x = v.remove(from);
            v.insert(to, x);
        }
        Lists::of(&v)
    }
}

/// What a theme or the player sets; `None` is left to the next in line.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Choice {
    pub layout: Option<Arrange>,
    pub shuffle: Option<ShuffleAt>,
    pub rows: Option<Spacing>,
    pub covers: Option<Covers>,
    pub headings: Option<Headings>,
    pub lists: Option<Lists>,
}

impl Choice {
    /// `key = word`; an `Err` says what the key wants.
    pub fn set(&mut self, key: &str, word: &str) -> Result<(), String> {
        fn take<T>(to: &mut Option<T>, got: Option<T>, wants: String) -> Result<(), String> {
            *to = Some(got.ok_or(format!("wants {wants}"))?);
            Ok(())
        }
        match key {
            "layout" => take(&mut self.layout, Arrange::parse(word), Arrange::words()),
            "shuffle" => take(
                &mut self.shuffle,
                ShuffleAt::parse(word),
                ShuffleAt::words(),
            ),
            "rows" => take(&mut self.rows, Spacing::parse(word), Spacing::words()),
            "covers" => take(&mut self.covers, Covers::parse(word), Covers::words()),
            "headings" => take(&mut self.headings, Headings::parse(word), Headings::words()),
            "lists" => {
                let words = View::ALL.map(View::token).join(" ");
                take(
                    &mut self.lists,
                    Lists::parse(word),
                    format!("one or more of {words}"),
                )
            }
            _ => Err("is not a key".into()),
        }
    }

    /// This one's choices, the other's where it has none.
    pub fn or(&self, other: &Choice) -> Choice {
        Choice {
            layout: self.layout.or(other.layout),
            shuffle: self.shuffle.or(other.shuffle),
            rows: self.rows.or(other.rows),
            covers: self.covers.or(other.covers),
            headings: self.headings.or(other.headings),
            lists: self.lists.or(other.lists),
        }
    }

    /// The player's choice over the active theme's: what the page is drawn by.
    pub fn now(&self) -> Choice {
        self.or(&crate::look::active().library)
    }

    pub fn arrange(&self) -> Arrange {
        self.layout.unwrap_or_default()
    }

    /// Where Shuffle is: as set, else the page's own (a button on the front page and Slim).
    pub fn shuffle_at(&self, page: Arrange) -> ShuffleAt {
        self.shuffle.unwrap_or(match page {
            Arrange::Front | Arrange::Slim => ShuffleAt::Button,
            _ => ShuffleAt::Bar,
        })
    }

    /// The lists as shown: Folders while its setting is on (at the end if the order leaves it out),
    /// Audiobooks while there is that component.
    pub fn shown(&self, folders: bool, books: bool) -> Lists {
        let l = self.lists.unwrap_or_default();
        let mut out = Lists::of(&[]);
        l.iter()
            .filter(|v| (folders || *v != View::Folders) && (books || *v != View::Books))
            .for_each(|v| out.push(v));
        if folders {
            out.push(View::Folders);
        }
        if out.n == 0 {
            out.push(View::Songs);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_players_choice_wins_over_the_themes_and_cinders_is_name() {
        let mut theme = Choice::default();
        theme.set("layout", "tabs").unwrap();
        theme.set("covers", "round").unwrap();
        let mut mine = Choice::default();
        assert_eq!(mine.or(&theme).arrange(), Arrange::Tabs);
        mine.set("layout", "slim").unwrap();
        let got = mine.or(&theme);
        assert_eq!(
            (got.arrange(), got.covers),
            (Arrange::Slim, Some(Covers::Round))
        );
        assert_eq!(Choice::default().arrange(), Arrange::Name);
        assert_eq!(got.shuffle_at(Arrange::Slim), ShuffleAt::Button);
        assert_eq!(got.shuffle_at(Arrange::Tabs), ShuffleAt::Bar);
    }

    #[test]
    fn words_are_read_and_refused_with_a_reason() {
        let mut c = Choice::default();
        for (k, w) in [("layout", "wide"), ("lists", ""), ("lists", "songs,films")] {
            assert!(c.set(k, w).unwrap_err().starts_with("wants"), "{k}={w}");
        }
        assert_eq!(c, Choice::default());
        c.set("lists", "genres, songs,genres").unwrap();
        assert_eq!(c.lists.unwrap().word(), "genres,songs");
    }

    #[test]
    fn folders_follow_their_own_setting_and_one_list_stays() {
        let c = Choice::default();
        assert_eq!(
            c.shown(false, false).word(),
            "songs,albums,artists,playlists"
        );
        assert_eq!(
            c.shown(true, true).word(),
            "songs,albums,artists,playlists,audiobooks,folders"
        );
        let mut c = Choice::default();
        c.set("lists", "folders,songs").unwrap();
        assert_eq!(c.shown(false, true).word(), "songs");
        let one = Lists::parse("songs").unwrap();
        assert_eq!(one.without(View::Songs), one);
        assert_eq!(
            Lists::default().moved(0, 2).word(),
            "albums,artists,songs,playlists,audiobooks,folders"
        );
    }
}
