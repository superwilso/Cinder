//! Settings ▸ Look ▸ Library: the player's two choices, the page's layout and its lists
//! (`v5_lib_layout`, `v5_lib_lists`). What else the Library can be is a theme's (`library.*`).

use crate::prefs::{Group, What};
use crate::settings::{self, Save};
use crate::ui::lib_page_ui::choice;
use cinder_ui::i18n::text;
use cinder_ui::lib5::arrange::{Arrange, Lists};
use cinder_ui::lib5::View;
use cinder_ui::set5::{Kind, Row};

/// The layouts in the order the page offers them, and their words.
const LAYOUTS: [(Arrange, &str); 5] = [
    (Arrange::Tabs, "Tabs"),
    (Arrange::TabsBelow, "Tabs below"),
    (Arrange::Front, "Front page"),
    (Arrange::Slim, "Slim"),
    (Arrange::Name, "Name"),
];
const KEYS: [&str; 2] = ["v5_lib_layout", "v5_lib_lists"];

/// The lists the Library shows now.
pub fn shown() -> Lists {
    let folders = settings::flag("v5_folders", true);
    choice().now().shown(folders, crate::books::on())
}

pub fn rows(g: Group) -> (Vec<Row>, Vec<What>) {
    let row = |label: &str, sub: &str, kind| Row {
        label: text(label).to_string(),
        sub: text(sub).to_string(),
        kind,
    };
    let mut out = Vec::new();
    if g == Group::LibLayout {
        let at = choice().now().arrange();
        let words = LAYOUTS.map(|(_, w)| text(w).to_string()).into();
        let sel = LAYOUTS.iter().position(|(a, _)| *a == at).unwrap_or(0);
        out.push((row("Layout", "", Kind::Pick(words, sel)), What::LibLayout));
        let nav = Kind::Nav(String::new());
        let sub = "Which ones, and their order";
        out.push((row("Lists", sub, nav), What::Open(Group::LibLists)));
        // Only once something was changed here.
        if KEYS
            .iter()
            .any(|k| settings::get(k).is_some_and(|v| !v.is_empty()))
        {
            let sub = "Layout and lists";
            out.push((
                row("As the theme has it", sub, Kind::Act(false)),
                What::LibReset,
            ));
        }
    } else {
        let note = "Tap to show or hide. Drag to change the order.";
        out.push((row(note, "", Kind::Note), What::Sec));
        let on = shown();
        let off = View::ALL.into_iter().filter(|v| !on.contains(v));
        // Audiobooks only where that is installed.
        let off = off.filter(|v| *v != View::Books || crate::books::on());
        for (v, is_on) in on.iter().map(|v| (v, true)).chain(off.map(|v| (v, false))) {
            out.push((row(v.name(), "", Kind::Order(v, is_on)), What::LibList(v)));
        }
    }
    out.into_iter().unzip()
}

fn save(key: &str, value: &str) -> Vec<Save> {
    settings::set(key, value).into_iter().collect()
}

/// Audiobooks that are listed but not installed stay in the order, for when they are.
fn save_lists(mut lists: Lists) -> Vec<Save> {
    let listed = choice().now().lists.unwrap_or_default();
    if !crate::books::on() && listed.contains(&View::Books) {
        lists.push(View::Books);
    }
    save(KEYS[1], &lists.word())
}

/// A tap: option `k` of the layouts, a list shown or hidden, or the theme's own again.
pub fn choose(what: What, k: usize) -> Vec<Save> {
    match what {
        What::LibLayout => match LAYOUTS.get(k) {
            Some((a, _)) => save(KEYS[0], a.token()),
            None => Vec::new(),
        },
        // Folders has one switch, the same as Settings ▸ Library's.
        What::LibList(View::Folders) => crate::prefs::flip("v5_folders", true, 0).0,
        What::LibList(v) => {
            let mut lists = shown();
            if lists.contains(&v) {
                lists = lists.without(v);
            } else {
                lists.push(v);
            }
            save_lists(lists)
        }
        What::LibReset => KEYS.iter().flat_map(|k| save(k, "")).collect(),
        _ => Vec::new(),
    }
}

/// The list at `from` of those shown, moved to `to`.
pub fn move_list(from: usize, to: usize) -> Vec<Save> {
    save_lists(shown().moved(from, to))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tap_shows_and_hides_and_the_themes_own_comes_back() {
        let _turn = settings::fresh();
        let has_reset = || rows(Group::LibLayout).1.contains(&What::LibReset);
        assert!(!has_reset());
        choose(What::LibLayout, 3);
        assert_eq!(choice().now().arrange(), Arrange::Slim);
        choose(What::LibList(View::Genres), 0);
        assert!(shown().contains(&View::Genres));
        choose(What::LibList(View::Songs), 0);
        assert!(!shown().contains(&View::Songs));
        // Folders is its own setting.
        choose(What::LibList(View::Folders), 0);
        assert!(!settings::flag("v5_folders", true));
        assert!(!shown().contains(&View::Folders));
        assert!(has_reset());
        choose(What::LibReset, 0);
        assert_eq!(choice().now().arrange(), Arrange::Name);
        assert!(!has_reset());
    }

    #[test]
    fn one_list_always_stays_and_a_drag_moves_it() {
        let _turn = settings::fresh();
        let _ = settings::set("v5_folders", "0");
        move_list(0, 2);
        assert_eq!(shown().iter().nth(2), Some(View::Songs));
        for v in View::ALL {
            if shown().contains(&v) {
                choose(What::LibList(v), 0);
            }
        }
        assert_eq!(shown().iter().count(), 1);
    }

    /// Moved while Audiobooks is not installed: it is listed again once it is.
    #[test]
    fn audiobooks_come_back_after_the_lists_were_moved_without_them() {
        let _serial = crate::tests::SERIAL
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let _turn = settings::fresh();
        let on = |v| crate::books::ON.store(v, std::sync::atomic::Ordering::SeqCst);
        on(false);
        move_list(0, 1);
        let without = shown();
        on(true);
        assert!(!without.contains(&View::Books));
        assert!(shown().contains(&View::Books));
    }

    /// The finer choices are a theme's: a setting of that name changes nothing.
    #[test]
    fn the_player_has_no_say_in_shuffle_rows_covers_or_headings() {
        let _turn = settings::fresh();
        for k in ["shuffle", "rows", "covers", "headings"] {
            let _ = settings::set(&format!("v5_lib_{k}"), "close");
        }
        assert_eq!(choice(), Default::default());
    }
}
