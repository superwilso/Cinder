# Translating Cinder

Cinder's menus and messages can be shown in more than one language. English is the source, and
every other language is a translation of it. The installer has one checkbox per language: whoever
installs picks the languages they want, and if they pick more than one, Settings › Language
switches between them on the player.

You do not need to know Rust to translate. You need Python 3 and a text editor. A Rust toolchain
lets you check your work on screen before you send it, but the pull request checks will do that
for you if you don't have one.

## Add a language

The example adds German (`de`). Use the [BCP 47 tag](https://www.w3.org/International/questions/qa-choosing-language-tags)
for your language: `de`, `fr`, `pt-BR`, `zh-TW`.

1. **Say you are starting.** Open an issue with the *Translation* template, so two people don't
   translate the same language at once.
2. **Make the file.** From the repository root:

   ```sh
   python3 tools/generate_locales.py --new de
   ```

   This writes `player/cinder-ui/locales/de.json` with every English string Cinder shows, each
   with a blank translation.
3. **Register the language.** Add an entry to `player/cinder-ui/locales/languages.json`:

   ```json
   {
     "tag": "de",
     "id": "German",
     "name": "Deutsch",
     "english": "German",
     "word": "Sprache"
   }
   ```

   `name` is the language's name in itself. `word` is your word for "language": the Settings row
   is titled with that word in every installed language, such as `Language / Sprache`, so a reader
   stuck in a language they can't read can still find it. `id` is the English name as one
   CamelCase word. The order of the list is the order the languages are offered in. A script
   Cinder's fonts don't have also needs `"font"` (see "Fonts" below).
4. **Translate.** Fill in the blanks in `de.json`. The rules are below. You don't have to finish:
   a blank string shows in English, so a partial translation is still useful.
5. **Generate and check:**

   ```sh
   python3 tools/generate_locales.py
   python3 tools/generate_locales.py --status de
   ```

   The first command writes everything else from your two files, including the installer's
   checkbox for your language. The second shows how much is done and lists every string still
   blank.
6. **Open a pull request** with everything `git status` shows: your two JSON files, and what the
   tool wrote (`de.words`, `i18n_catalog.rs`, `parts.list` and `components.conf`).

There is no code to edit, by hand or otherwise. The player gets your translation as a file of its
own, only if someone ticks its checkbox, so a new language doesn't make the app bigger.

## Rules for translating

- **The key is the English, the value is yours.** Change only the right-hand side:
  `"Sleep timer": "Schlaftimer"`. Never edit a key: the player finds a translation by it.
- **Keep every `{…}` exactly as it is.** `"Added to {name}"` must keep `{name}`, and
  `"Slot {} cleared"` its `{}`. Move them wherever your grammar needs them. The generator stops
  with an error if a translation's placeholders differ from the English.
- **Leave `%s` alone too.** A few messages come from Cinder's C++ side and use `%s` the same way.
- **Copy the case.** English labels in capitals (`SHOW`, `SAFE LEVEL`) are drawn small, and the
  capitals keep them readable. Use capitals where your script has them. Where it doesn't, write
  the label normally.
- **Keep it short.** The screen is 480 pixels wide. If your translation is much longer than the
  English, the test suite will tell you where it runs out of room (`tests/ui_overflow.rs`).
- **Don't translate names.** Leave Sony, LDAC, ClearAudio+, DSEE, Walkman One, Flint and Wampy as
  they are. Your users' own song, artist and album names are never translated; the player keeps
  them apart from the UI text.
- **One English word can have two meanings.** Where it does, the code gives one of them its own
  key, which describes the meaning (`"Sound-space section"` for the `SPACE` heading, as opposed to
  the space bar). Translate what the key describes.

## Fonts

The player can draw a translation only from the fonts Cinder ships. A character those fonts don't
have makes it fall back to Sony's own fonts, which costs tens of megabytes and can run the player
out of memory. So the test suite draws every character of every translation, and it fails with
the file and character if one is missing:

```
locales/de.json: 'Ж' (U+0416) is not in Cinder's bundled fonts; docs/LOCALIZATION.md, "Fonts"
```

- **Latin-script languages** (German, French, Spanish, Portuguese, Polish…) draw from Cinder's own
  fonts. If the check names a character, use a common alternative where your language has one, or
  say so in your issue.
- **Chinese, and other languages written with CJK characters**, draw from a small subset of Noto
  Sans CJK that holds only the characters the translations use. Set
  `"font": "CinderHansUI-Regular.otf"` in your `languages.json` entry and rebuild the subset
  (below). Japanese needs Japanese glyph shapes, so it will need its own subset: ask in an issue
  first.
- **Any other script** (Cyrillic, Thai…) needs a font of its own: put it, with its licence, in
  `player/cinder-ui/assets/fonts` and name it in `"font"`. It is installed with your language and
  only then. Cinder's fonts do have Greek, so try a Greek translation against the check first.
  Menus in a script that joins letters or reads from right to left (Arabic, Hebrew, Devanagari)
  also need work that isn't done: song names in these draw properly (below), but the menus were
  not designed for them and the screens are not mirrored. Open an issue before you start.

To rebuild the CJK subset after adding characters, install the pinned dependency and download the
source font:

```sh
python3 -m pip install fonttools==4.63.0
python3 tools/subset_ui_font.py /path/to/NotoSansCJKsc-Regular.otf
```

The source is [Noto Sans CJK SC Regular](https://github.com/notofonts/noto-cjk/blob/main/Sans/OTF/SimplifiedChinese/NotoSansCJKsc-Regular.otf),
SHA-256 `2c76254f6fc379fddfce0a7e84fb5385bb135d3e399294f6eeb6680d0365b74b`. The tool refuses any
other file, and the same source and tool always give the same subset, so a reviewer can rebuild it
and compare. The subset is under the SIL Open Font License 1.1; keep
`player/cinder-ui/assets/fonts/CinderHansUI-OFL.txt` with it.

## Song names in another script

This is separate from the menu language. Song, artist and album names are drawn from Cinder's
fonts and Sony's, which between them have Latin, Greek, Cyrillic, Chinese, Japanese, Korean and
Thai. Arabic, Hebrew and Devanagari each have an installer box. Ticking one puts that script's
fonts on the player, and `libcinder_shape.so`, which joins the letters and puts right-to-left text
in its order. Without them the app is no bigger and those names show as they did before.

A further script is data only. For Bengali, say:

1. Put a Regular and a Bold font and their licence in `player/cinder-ui/assets/fonts/script/`
   (unhinted TrueType, under the OFL or a licence like it).
2. Add an entry to `player/cinder-ui/locales/scripts.json`:

   ```json
   {
     "id": "font-bengali",
     "name": "Song names in Bengali",
     "about": "Draws Bengali names of songs, artists and albums with their joined letters. ...",
     "ranges": ["0980-09FF"],
     "regular": "NotoSansBengali-Regular.ttf",
     "bold": "NotoSansBengali-Bold.ttf",
     "family": "Noto Sans Bengali",
     "notice": "NotoSansBengali-OFL.txt",
     "licence": "OFL-1.1"
   }
   ```

   `name` and `about` are what the installer shows; say in `about` how much it adds. `ranges`
   are the script's Unicode blocks.
3. Run `python3 tools/generate_locales.py`, then `python3 tools/third_party_licenses.py` for the
   Licences page.
4. Commit everything `git status` shows. There is no code to edit.

What it does not do: right-to-left text stays on the left of its row; a word cut with "…" ends in
its final letter shape; only the first 2,000 bytes of a name are shaped; and lettering drawn one
character at a time (the Winamp skin's sideways text, the split-flap decoration) is not joined.

## See it on screen

With a Rust toolchain, render every screen in your language:

```sh
mkdir -p /tmp/cinder-de && cd /tmp/cinder-de
cargo run --manifest-path /path/to/Cinder/player/Cargo.toml --release -p cinder-host -- --language de
```

The pictures land in `out/` in the folder you run it from. Before you send the pull request, look
at Settings, Sound, Advanced, the menus, a few messages and a confirmation dialog. Then run the
tests the pull request runs:

```sh
python3 tools/generate_locales.py --check
cargo test --manifest-path player/Cargo.toml --release
```

## Keep a translation up to date

New features arrive in English first. Missing translations never fail a build or hold up a release:
the new strings simply show in English. To see what your language is missing:

```sh
python3 tools/generate_locales.py --status de
```

The list holds every string a locale file already has a key for, plus the strings the code passes
straight to a translation call, in v0.4 (`cinder-ui`, `cinder-ffi`) and v0.5 (`cinder-app5`) alike.
The generator also reads v0.5's Settings table in `cinder-app5/src/prefs.rs`: row labels,
subtitles, group titles and choice words. An English string you see on the player but not in the
list reaches the screen through some other table or a constant. Add it to your file by hand, with the English
exactly as it appears, and it will be picked up.

## For developers

- **Mark UI text where it is drawn.** Use `i18n::text("English label")` for fixed text and
  `ui_format!("{n} tracks", n = count)` for text with values. Keep database values, actions,
  settings keys, paths and Sony's return values in English, and translate only at the display
  boundary.
- **Never translate user data.** Pass track, artist, album, playlist and device names as arguments
  to the UI text, and never through `i18n::text` themselves.
- **Messages that wait to be shown.** A message kept in `App` until it is drawn uses
  `notify_format(key, args)`, so it is formatted in the language in use when it appears. External
  error text goes through `notify_raw` and is never looked up.
- **Two meanings, one English word.** Use `i18n::text_with_key("SPACE", "Sound-space section")`
  where the code knows which one it means.
- **Language state.** Each `App` has its language and the list the installer offered
  (`set_languages`, read from `/data/cinder/languages` by `cinder-ffi`). The settings file stores
  the tag (`language=zh-CN`), and a tag that isn't installed is ignored. `i18n::enter` sets the
  language for one render on the current thread and puts the previous one back when it drops.
- **Generated code and files.** `generate_locales.py` writes `locales/<tag>.words` (the file the
  player reads), `i18n_catalog.rs` (the `Language` enum, its tables, each file's length and
  checksum, and the `ui_format!` arms), `text/scripts.rs`, `cinder-home/deploy/parts.list` and the
  language and script boxes in `components.conf`. Edit none of them. An arm formats the English and, for a translation, each
  value on its own; `i18n::fill` puts the values where the translated sentence has them, so Rust
  checks the arguments once and no code grows with the number of languages. CI runs
  `generate_locales.py --check`.
- **Parts.** A language's words and font, a script's fonts and the shaping library are *parts*
  (`parts.rs`). The v0.5 player build reads them from `/system/vendor/cinder/parts`; tests, the
  host and the harness have the files compiled in (`bundled-parts`) and the library linked
  (`shape-linked`). v0.4 and the theme editor have the words compiled in and no shaping at all. A
  missing, damaged or other-version words file means English, and Settings › Language doesn't offer
  that language; a missing font or library draws names as before. `CINDER_PARTS_DIR` moves the
  folder, and `tools/test_parts_files.sh` runs the tests that way. The themes' fonts
  (`text/theme_fonts.rs`) are parts too. Each `parts.list` line gives every box's default, the
  answer when the player's saved choices don't name it.
- **The shaping library** (`player/cinder-shape`, HarfRust and unicode-bidi) is one C function.
  `cinder-home/build.sh` builds it before the app, which carries its length and checksum and opens
  no other. It catches its own panics. `cinder-home/tools/test_shape_lib.sh` tests it, on the PC
  and under the player's glibc.
- **On the device.** `install_cinderhome.sh` writes every ticked `CINDER_LANG_*` tag to
  `/data/cinder/languages`, one per line, without knowing the list, and copies the files
  `parts.list` names for the ticked boxes. With no language ticked, or none of the tags known, the
  player is English only.
