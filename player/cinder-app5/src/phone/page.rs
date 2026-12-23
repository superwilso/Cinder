//! The phone page: phone.html with its words put into the player's language.
use cinder_ui::i18n::text;

const PAGE: &str = include_str!("../phone.html");

pub(super) fn page() -> std::borrow::Cow<'static, str> {
    localized_page(crate::prefs::language()).into()
}

fn localized_page(language: cinder_ui::i18n::Language) -> String {
    // HTTP workers run outside the renderer's thread-local language context.
    let _guard = cinder_ui::i18n::enter(language);
    let mut html = PAGE.replace("{{lang}}", language.tag());
    for (key, label) in [
        ("{{playing}}", text("Now Playing")),
        ("{{library}}", text("Library")),
        ("{{queue}}", text("Up Next")),
        ("{{search}}", text("Search")),
        ("{{artists}}", text("Artists")),
        ("{{albums}}", text("Albums")),
        ("{{songs}}", text("Songs")),
        ("{{playnow}}", text("Play now")),
        ("{{playnext}}", text("Play next")),
        ("{{add}}", text("Add to Up Next")),
        ("{{like}}", text("Like")),
        ("{{unlike}}", text("Unlike")),
        ("{{back}}", text("Back")),
        ("{{more}}", text("More")),
        ("{{none}}", text("No results")),
        ("{{cancel}}", text("Cancel")),
        ("{{loading}}", text("Loading…")),
        ("{{changed}}", text("The player changed. Choose again.")),
        (
            "{{readonly}}",
            text("Library controls are unavailable during loading or external playback."),
        ),
        ("{{queued}}", text("Added to Up Next")),
        ("{{nextok}}", text("Playing next")),
        ("{{emptyqueue}}", text("Up Next is empty")),
        ("{{addmusic}}", text("Add music")),
        (
            "{{pickfiles}}",
            text("Choose music files to put on the player"),
        ),
        ("{{sending}}", text("Sending")),
        ("{{sentok}}", text("Sent")),
        ("{{notsent}}", text("Not sent")),
        (
            "{{usbheld}}",
            text("The computer has the drive. Try again when USB storage is off."),
        ),
        (
            "{{catchup}}",
            text("The library updates a minute or two after the last file."),
        ),
        ("{{accounts}}", text("Accounts")),
        ("{{lfown}}", text("Last.fm gives each person their own key.")),
        ("{{lfmake}}", text("Make yours on last.fm (any name will do)")),
        ("{{lfpassword}}", text("Then paste both here. Your password stays on last.fm.")),
        ("{{apikey}}", text("API key")),
        ("{{secret}}", text("Shared secret")),
        ("{{signin}}", text("Sign in")),
        ("{{allowhint}}", text("On last.fm, press “Yes, allow access”, then come back here.")),
        ("{{openlf}}", text("Open last.fm")),
        ("{{allowed}}", text("I allowed it")),
        ("{{startagain}}", text("Start again")),
        ("{{signedin}}", text("Signed in as")),
        ("{{signout}}", text("Sign out")),
        ("{{againout}}", text("Tap again to sign out")),
        ("{{lbget}}", text("Copy your user token from listenbrainz.org")),
        ("{{usertoken}}", text("User token")),
        ("{{link}}", text("Link")),
        ("{{linked}}", text("Linked")),
        ("{{unlink}}", text("Unlink")),
        ("{{againunlink}}", text("Tap again to unlink")),
        ("{{sendoff}}", text("Send plays is off. Turn it on on the player: Places ▸ Wi-Fi ▸ Options.")),
        ("{{sendnote}}", text("Linking an account switches Send plays on. Plays already kept on the player are sent too.")),
        ("{{trusted}}", text("Use only on a trusted Wi-Fi network.")),
        ("{{working}}", text("Working…")),
        ("{{noanswer}}", text("No answer from the player. Try again.")),
        ("{{remote}}", text("Phone remote")),
        ("{{volume}}", text("Volume")),
        ("{{prev}}", text("Previous track")),
        ("{{next}}", text("Next track")),
        ("{{play}}", text("Play or pause")),
        ("{{up}}", text("Volume up")),
        ("{{down}}", text("Volume down")),
        ("{{empty}}", text("Nothing playing")),
        ("{{lost}}", text("Disconnected · retrying…")),
    ] {
        html = html.replace(key, &cinder_core::cast::escape(label));
    }
    html
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn worker_renders_the_selected_language() {
        let html = localized_page(cinder_ui::i18n::Language::from_token("zh-CN"));
        assert!(html.contains("lang=\"zh-CN\"") && html.contains("添加红心"));
        assert!(!html.contains("{{"));
    }
}
