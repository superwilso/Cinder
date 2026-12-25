//! UI-only localization. Domain values and user metadata are never translated implicitly.
//!
//! English source messages are stable catalog keys. The render context is thread-local so a
//! preview or another test cannot change a different renderer's language. A guard restores the
//! previous context, including on early return. Outside rendering, domain models remain English.
//!
//! A language's words are a file of its own (`parts.rs`); without it, the language is English.
use std::cell::Cell;
use std::collections::HashMap;
use std::sync::OnceLock;

#[path = "i18n_catalog.rs"]
mod catalog;

/// Generated from `locales/languages.json`, so adding a language is a data change.
pub use catalog::Language;
pub(crate) use catalog::FONTS;

impl Language {
    /// The language a saved or installer-written tag names. Case and `-`/`_` do not matter, so
    /// the device installer's `ZH_CN` and the settings file's `zh-CN` are the same language.
    pub fn parse(token: &str) -> Option<Self> {
        let norm = |t: &str| t.trim().to_ascii_lowercase().replace('_', "-");
        let want = norm(token);
        Self::ALL.into_iter().find(|l| norm(l.tag()) == want)
    }

    /// [`Language::parse`], with English for anything unknown or missing.
    pub fn from_token(token: &str) -> Self {
        Self::parse(token).unwrap_or_default()
    }

    /// The tag that is saved: `en`, `zh-CN`.
    pub fn token(self) -> &'static str {
        self.tag()
    }

    /// The one after this in [`Language::ALL`], wrapping.
    pub fn next(self) -> Self {
        crate::next_in(&Self::ALL, self)
    }

    /// English, or a language whose words are there to be read.
    pub fn usable(self) -> bool {
        self.words().is_none_or(|w| w.read().is_some())
    }
}

/// The installer's Language checkboxes (`install_cinderhome.sh`) write the ticked tags here.
pub const INSTALLED_PATH: &str = "/data/cinder/languages";

/// The ticked tags in the file at `path`, one per line, e.g. `EN` and `ZH_CN`, less any whose words
/// cannot be read. No file, or nothing in it that names a language, is an empty list: English only.
pub fn installed(path: &str) -> Vec<Language> {
    std::fs::read_to_string(path)
        .unwrap_or_default()
        .split_whitespace()
        .filter_map(Language::parse)
        .filter(|l| l.usable())
        .collect()
}

thread_local! {
    static CURRENT: Cell<Language> = const { Cell::new(Language::English) };
}

#[must_use]
pub struct LanguageGuard(Language, std::marker::PhantomData<std::rc::Rc<()>>);

impl Drop for LanguageGuard {
    fn drop(&mut self) {
        CURRENT.with(|value| value.set(self.0));
    }
}

/// Enter the owning App's language for one render; does not mutate models or global preferences.
pub fn enter(language: Language) -> LanguageGuard {
    LanguageGuard(
        CURRENT.with(|value| value.replace(language)),
        std::marker::PhantomData,
    )
}

/// The language this thread is rendering in.
pub fn current() -> Language {
    CURRENT.with(Cell::get)
}

/// `English<tab>translation` lines, as `tools/generate_locales.py` writes them.
fn table(words: &'static [u8]) -> HashMap<&'static str, &'static str> {
    std::str::from_utf8(words)
        .unwrap_or_default()
        .lines()
        .filter_map(|l| l.split_once('\t'))
        .map(|(k, v)| (unescape(k), unescape(v)))
        .collect()
}

fn unescape(s: &'static str) -> &'static str {
    if !s.contains('\\') {
        return s;
    }
    let mut chars = s.chars();
    let mut out = String::with_capacity(s.len());
    while let Some(c) = chars.next() {
        out.push(match c {
            '\\' => match chars.next() {
                Some('t') => '\t',
                Some('n') => '\n',
                Some('r') => '\r',
                other => other.unwrap_or('\\'),
            },
            c => c,
        });
    }
    out.leak()
}

/// The current language's words for `key`; None in English and where it has none.
pub fn translated(key: &str) -> Option<&'static str> {
    type Table = OnceLock<HashMap<&'static str, &'static str>>;
    static TABLES: [Table; Language::ALL.len()] = [const { OnceLock::new() }; Language::ALL.len()];
    let language = current();
    let words = language.words()?;
    TABLES[language as usize]
        .get_or_init(|| words.read().map(table).unwrap_or_default())
        .get(key)
        .copied()
}

/// Translate an explicitly identified UI message. Unknown messages remain readable as supplied.
pub fn text(source: &str) -> &str {
    translated(source).unwrap_or(source)
}

/// Translate a message whose visible English wording is shared by more than one UI meaning.
/// `key` is an explicit semantic catalog identity; English keeps the supplied source wording.
pub fn text_with_key<'a>(source: &'a str, key: &str) -> &'a str {
    translated(key).unwrap_or(source)
}

/// `template` with `{{` and `}}` made one brace and `put` writing each placeholder, given what
/// stands between its braces. None as soon as `put` has nothing to write.
fn splice<'t>(
    template: &'t str,
    mut put: impl FnMut(&'t str, &mut String) -> Option<()>,
) -> Option<String> {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(at) = rest.find(['{', '}']) {
        out.push_str(&rest[..at]);
        let brace = &rest[at..=at];
        rest = &rest[at + 1..];
        if let Some(after) = rest.strip_prefix(brace) {
            out.push_str(brace);
            rest = after;
        } else if brace == "{" {
            let end = rest.find('}').unwrap_or(rest.len());
            put(&rest[..end], &mut out)?;
            rest = rest.get(end + 1..).unwrap_or("");
        } else {
            out.push_str(brace);
        }
    }
    out.push_str(rest);
    Some(out)
}

/// Format a known message key with owned, named arguments at the display boundary.
/// Inserted values are appended verbatim and are never parsed as message syntax.
pub fn format_template(source: &str, args: &[(&str, &str)]) -> String {
    let mut positional = args.iter();
    splice(text(source), |hole, out| {
        let name = hole.split(':').next().unwrap_or(hole).trim();
        let value = if name.is_empty() {
            positional.next()
        } else {
            args.iter().find(|(key, _)| *key == name)
        };
        match value {
            Some((_, value)) => out.push_str(value),
            None => {
                out.push('{');
                out.push_str(name);
                out.push('}');
            }
        }
        Some(())
    })
    .unwrap_or_default()
}

/// `translation` of `key`, for `ui_format!`: `values` holds what Rust made of each of the key's
/// placeholders, in the key's order, each followed by U+001F. None (show the English) if they do
/// not match up, as when a value holds that character itself.
pub fn fill(translation: &str, key: &str, values: &str) -> Option<String> {
    let mut values = values.split_terminator('\u{1f}');
    let mut args = Vec::new();
    splice(key, |hole, _| {
        args.push((hole, values.next()?));
        Some(())
    })?;
    if values.next().is_some() {
        return None;
    }
    // `{}` and `{:.1}` are taken in turn; a named one by all it says.
    let unnamed = |hole: &str| hole.is_empty() || hole.starts_with(':');
    let mut positional = args.iter().filter(|a| unnamed(a.0));
    splice(translation, |hole, out| {
        let value = if unnamed(hole) {
            positional.next()
        } else {
            args.iter().find(|a| a.0 == hole)
        };
        out.push_str(value?.1);
        Some(())
    })
}

/// What `ui_format!` expands to for a template with placeholders. The values are formatted a
/// second time, as English, only when [`fill`] gives up.
#[doc(hidden)]
#[macro_export]
macro_rules! ui_filled {
    ($key:literal, $values:literal $(, $($args:tt)*)?) => {{
        let filled = $crate::i18n::translated($key).and_then(|words| {
            $crate::i18n::fill(words, $key, &format!($values $(, $($args)*)?))
        });
        match filled {
            Some(text) => text,
            None => format!($key $(, $($args)*)?),
        }
    }};
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contexts_restore_and_unknown_messages_fall_back() {
        assert_eq!(text("Settings"), "Settings");
        {
            let _chinese = enter(Language::SimplifiedChinese);
            assert_eq!(text("Settings"), "设置");
            assert_eq!(text("Untranslated new message"), "Untranslated new message");
            {
                let _english = enter(Language::English);
                assert_eq!(text("Settings"), "Settings");
            }
            assert_eq!(text("Settings"), "设置");
        }
        assert_eq!(text("Settings"), "Settings");
    }

    #[test]
    fn persisted_tokens_are_independent_of_display_names() {
        for language in [Language::English, Language::SimplifiedChinese] {
            assert_eq!(Language::from_token(language.token()), language);
            assert_eq!(language.next().next(), language);
        }
        assert_eq!(Language::from_token("broken"), Language::English);
        assert_eq!(Language::from_token(""), Language::English);
    }

    #[test]
    fn english_only_feature_copy_does_not_require_catalog_changes() {
        let name = "Settings {Off} 中文";
        for language in [Language::English, Language::SimplifiedChinese] {
            let _language = enter(language);
            assert_eq!(text("New feature label"), "New feature label");
            assert_eq!(
                text_with_key("New feature label", "Untranslated feature identity"),
                "New feature label"
            );
            let expected = format!("New feature 3: {name}");
            assert_eq!(
                crate::ui_format!("New feature {count}: {name}", count = 3, name = name),
                expected
            );
            assert_eq!(
                format_template(
                    "New feature {count}: {name}",
                    &[("count", "3"), ("name", name)]
                ),
                expected
            );
        }
    }

    /// Values go where the translation puts them, however it orders or repeats them; a value is
    /// never read as part of the template.
    #[test]
    fn values_are_put_into_the_translation() {
        // The key, what `ui_filled!` formats for it, a translation, what comes out.
        for (key, values, words, out) in [
            ("{a} of {b}", "1\u{1f}2\u{1f}", "{b}里的{a}", Some("2里的1")),
            ("{n} and {n}", "3\u{1f}3\u{1f}", "{n}{n}", Some("33")),
            ("{} of {}", "1\u{1f}2\u{1f}", "{}/{}", Some("1/2")),
            (
                "{name}: {} {n:.1}",
                "Kit\u{1f}x\u{1f}2.5\u{1f}",
                "{n:.1} {} {name}",
                Some("2.5 x Kit"),
            ),
            ("{{x}} {v}", "{v}\u{1f}", "}} {v} {{", Some("} {v} {")),
            ("{v}", "\u{1f}", "[{v}]", Some("[]")),
            ("{a}{b}", "1\u{1f}\u{1f}2\u{1f}", "{b}{a}", None),
            ("{a}", "1\u{1f}", "{z}", None),
        ] {
            assert_eq!(fill(words, key, values).as_deref(), out, "{key}");
        }
        let _chinese = enter(Language::SimplifiedChinese);
        let name = "a\u{1f}{name}";
        assert_eq!(
            crate::ui_format!("Added to {name}", name = name),
            format!("Added to {name}"),
            "a value with the separator in it: English, whole"
        );
        assert_eq!(
            crate::ui_format!("Added to {name}", name = "{name} {0}"),
            "已加入 {name} {0}"
        );
        assert_eq!(
            crate::ui_format!("BUFFER : {:.1} MS", 2.25f32),
            "缓冲：2.2 毫秒"
        );
    }

    #[test]
    fn words_files_are_unescaped() {
        let t = table(b"a\\tb\tc\\nd\\\\n\nno tab here\nk\tv\n");
        assert_eq!(t.len(), 2);
        assert_eq!(t["a\tb"], "c\nd\\n");
        assert_eq!(t["k"], "v");
    }

    #[test]
    fn a_renderer_cannot_change_another_threads_language() {
        let _chinese = enter(Language::SimplifiedChinese);
        std::thread::spawn(|| assert_eq!(text("Settings"), "Settings"))
            .join()
            .unwrap();
        assert_eq!(text("Settings"), "设置");
    }

    #[test]
    fn saved_playlist_count_is_localized_as_ui_copy() {
        let cases = [
            (
                "Saved to Playlists · 1 song",
                vec![],
                "Saved to Playlists · 1 song",
                "已保存到播放列表 · 1 首歌曲",
            ),
            (
                "Saved to Playlists · {n} songs",
                vec![("n", "3")],
                "Saved to Playlists · 3 songs",
                "已保存到播放列表 · 3 首歌曲",
            ),
        ];
        for (key, args, english, chinese) in cases {
            assert_eq!(format_template(key, &args), english);
            {
                let _language = enter(Language::SimplifiedChinese);
                assert_eq!(format_template(key, &args), chinese);
            }
            assert_eq!(format_template(key, &args), english);
        }
    }

    #[test]
    fn identified_templates_translate_at_display_and_preserve_inserted_metadata() {
        let name = "Up Next — Settings {Off} 中文";
        let _chinese = enter(Language::SimplifiedChinese);
        assert_eq!(
            format_template("Added to {name}", &[("name", name)]),
            format!("已加入 {name}")
        );
        assert_eq!(
            format_template("Cover: {label}", &[("label", "Settings")]),
            "封面：Settings"
        );
        let special = "Settings | Off — 中文 \"quoted\" {brace}";
        assert_eq!(
            format_template("Added to {name}", &[("name", special)]),
            format!("已加入 {special}")
        );
    }
}
