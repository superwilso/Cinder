#!/usr/bin/env python3
"""Build Cinder's translation files from player/cinder-ui/locales/. Standard library only.

    python3 tools/generate_locales.py              write everything below
    python3 tools/generate_locales.py --check      fail if any of it is stale (CI runs this)
    python3 tools/generate_locales.py --status     how complete each language is
    python3 tools/generate_locales.py --status de  ...and every string German still lacks
    python3 tools/generate_locales.py --new de     start locales/de.json with every string, blank

It writes, per language other than English, locales/<tag>.words (the file the player reads);
player/cinder-ui/src/i18n_catalog.rs (the app's small tables) and, from locales/scripts.json (the
scripts song names are drawn in), text/scripts.rs; cinder-home/deploy/parts.list (each file, the
installer boxes that bring it and whether each is ticked by default); and the language and script
boxes in deploy/components.conf.

docs/LOCALIZATION.md is the guide. English is the source: the keys of every locale file are the
English UI strings, and a blank or missing translation shows the English one.
"""

import argparse
import json
import re
import textwrap
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
LOCALES = ROOT / "player/cinder-ui/locales"
CATALOG = ROOT / "player/cinder-ui/src/i18n_catalog.rs"
COMPONENTS = ROOT / "cinder-home/deploy/components.conf"
PARTS = ROOT / "cinder-home/deploy/parts.list"
FONTS = ROOT / "player/cinder-ui/assets/fonts"
SCRIPT_TABLE = ROOT / "player/cinder-ui/src/text/scripts.rs"
SCRIPT_FONTS = FONTS / "script"
# The themes' fonts are named where the app reads them; their box is written by hand in components.conf.
THEME_FONTS = ROOT / "player/cinder-ui/src/text/theme_fonts.rs"
THEME_BOX = "theme-fonts"
# tools/bundle_themes.py packs it.
BUNDLE, BUNDLE_BOX = "themes.zip", "themes"
# The library that joins letters (player/cinder-shape): on the player with any script's box.
SHAPE_LIB = "libcinder_shape.so"
SOURCES = [ROOT / "player/cinder-ui/src", ROOT / "player/cinder-ffi/src", ROOT / "player/cinder-app5/src", ROOT / "player/cinder-core/src"]
# A `{…}`, past any `{{` or `}}` before it.
PLACEHOLDER = re.compile(r"\{\{|\}\}|(\{[^{}]*\})")
STRING = r'"((?:[^"\\]|\\.)*)"'
# The calls whose first literal is a catalog key; text_with_key's key is its SECOND literal.
CALLS = [
    re.compile(r"i18n::text\(\s*" + STRING),
    # `text("…")` where a file aliases it (`use crate::i18n::text`, `let text = cinder_ui::i18n::text`).
    re.compile(r"(?<![\w:.])text\(\s*" + STRING),
    re.compile(r"ui_format!\(\s*" + STRING),
    re.compile(r"notify_format\(\s*" + STRING),
    re.compile(r"format_template\(\s*" + STRING),
    re.compile(r"text_with_key\(\s*" + STRING + r"\s*,\s*" + STRING),
]


# Tables whose strings reach `text(...)` through a variable at draw time, so no call names them.
# Per file: the row shapes whose literals are shown (keys and settings tokens are not matched).
TABLES = {
    "player/cinder-app5/src/prefs.rs": [
        # ("Label", "Subtitle", What): a Settings row
        re.compile(r"\(\s*" + STRING + r"\s*,\s*" + STRING + r"\s*,\s*(?:What::)?[A-Z]\w*"),
        # ("token", "Word"): a choice option; only the word is shown
        re.compile(r"(?<![\w!])\(\s*\"[^\"]*\"\s*,\s*" + STRING + r"\s*\)"),
        # Group::X => "Title"
        re.compile(r"Group::\w+\s*=>\s*" + STRING),
        # Size::Big => "Big"
        re.compile(r"Size::\w+\s*=>\s*" + STRING),
    ],
}


def quote(value):
    return json.dumps(value, ensure_ascii=False)


def placeholders(text):
    return [p for p in PLACEHOLDER.findall(text) if p]


def component_id(tag):
    return "lang-" + tag.lower()


def markers(what):
    return f"# >>> {what}: written by tools/generate_locales.py, do not edit between the markers\n", f"# <<< {what}\n"


def scripts():
    """locales/scripts.json, checked."""
    out = json.loads((LOCALES / "scripts.json").read_text(encoding="utf8"))
    for script in out:
        for field in ("id", "name", "about", "regular", "bold", "family", "notice", "licence"):
            if not isinstance(script.get(field), str) or not script[field]:
                raise SystemExit(f"scripts.json: {script.get('id', '?')} needs a {field!r}")
        if not re.fullmatch(r"font-[a-z0-9]+(-[a-z0-9]+)*", script["id"]):
            raise SystemExit(f"scripts.json: id {script['id']!r} must be font-<name>, lower case")
        for field in ("regular", "bold", "notice"):
            if not (re.fullmatch(r"[\w.-]+", script[field]) and (SCRIPT_FONTS / script[field]).is_file()):
                raise SystemExit(f"scripts.json: {script['id']}: no file {script[field]!r} in {SCRIPT_FONTS.relative_to(ROOT)}")
        ranges = script.get("ranges")
        if not (ranges and all(re.fullmatch(r"[0-9A-F]{4,6}-[0-9A-F]{4,6}", r) for r in ranges)):
            raise SystemExit(f"scripts.json: {script['id']}: ranges are like \"0590-05FF\"")
    return out


def languages():
    langs = json.loads((LOCALES / "languages.json").read_text(encoding="utf8"))
    if not langs or langs[0]["tag"] != "en":
        raise SystemExit("languages.json: English (en) must be the first entry")
    for lang in langs:
        for field in ("tag", "id", "name", "english", "word"):
            if not isinstance(lang.get(field), str) or not lang[field]:
                raise SystemExit(f"languages.json: {lang.get('tag', '?')} needs a {field!r}")
        if not re.fullmatch(r"[A-Z][A-Za-z]*", lang["id"]):
            raise SystemExit(f"languages.json: id {lang['id']!r} must be a CamelCase word")
        if not re.fullmatch(r"[a-z]{2,3}(-[A-Za-z0-9]{2,8})*", lang["tag"]):
            raise SystemExit(f"languages.json: {lang['tag']!r} is not a BCP 47 tag like de or pt-BR")
        font = lang.get("font")
        if font is not None and not (re.fullmatch(r"[\w.-]+", font) and (FONTS / font).is_file()):
            raise SystemExit(f"languages.json: {lang['tag']}: no font {font!r} in {FONTS.relative_to(ROOT)}")
    files = {p.stem for p in LOCALES.glob("*.json")} - {"languages", "scripts"}
    tags = {lang["tag"] for lang in langs[1:]}
    if files != tags:
        raise SystemExit(
            "every locales/<tag>.json needs an entry in languages.json and the other way round: "
            f"files {sorted(files)}, entries {sorted(tags)}"
        )
    return langs


def translations(tag):
    """English -> translation, without the blanks (a blank is an untranslated string)."""
    pairs = json.loads((LOCALES / f"{tag}.json").read_text(encoding="utf8"))
    for english, value in pairs.items():
        if not isinstance(value, str):
            raise SystemExit(f"{tag}.json: the translation of {english!r} must be a string")
    return {k: v for k, v in pairs.items() if v}


def unescape(literal):
    return re.sub(
        r"\\(u\{([0-9a-fA-F]+)\}|.)",
        lambda m: chr(int(m.group(2), 16)) if m.group(2) else {"n": "\n", "t": "\t"}.get(m.group(1), m.group(1)),
        literal,
    )


def source_keys():
    """English strings the code passes to a translation call directly. Labels that reach the
    catalog through a constant or a table are not seen here; the locale files carry those."""
    keys = set()
    for folder in SOURCES:
        for path in folder.rglob("*.rs"):
            if path in (CATALOG, CATALOG.with_name("i18n.rs")):  # i18n.rs: its tests' made-up keys
                continue
            text = path.read_text(encoding="utf8")
            for call in CALLS:
                for m in call.finditer(text):
                    keys.add(unescape(m.groups()[-1]))
            for table in TABLES.get(str(path.relative_to(ROOT)), []):
                for m in table.finditer(text):
                    keys.update(unescape(g) for g in m.groups() if g)
    return keys


def all_keys(langs):
    keys = source_keys()
    for lang in langs[1:]:
        keys |= set(json.loads((LOCALES / f"{lang['tag']}.json").read_text(encoding="utf8")))
    return keys


def fonts(langs):
    """Each language font once, with the languages that draw from it."""
    out = {}
    for lang in langs[1:]:
        if "font" in lang:
            out.setdefault(lang["font"], []).append(lang)
    return out


def words(pairs):
    """locales/<tag>.words: `English<tab>translation` lines, sorted; \\ \t \n \r are escaped."""
    esc = lambda v: v.replace("\\", "\\\\").replace("\t", "\\t").replace("\n", "\\n").replace("\r", "\\r")
    return "".join(f"{esc(k)}\t{esc(v)}\n" for k, v in sorted(pairs.items()))


def theme_fonts():
    names = re.findall(r'font!\("([\w.-]+\.ttf)"\)', THEME_FONTS.read_text(encoding="utf8"))
    if not names:
        raise SystemExit(f"{THEME_FONTS.name}: no font!(\"….ttf\") line found")
    return names


def parts_list(langs, scripts, conf):
    """`conf` is components.conf as it will be written: each box's default comes from it."""
    defaults = dict(re.findall(r"^([a-z0-9-]+) \| \w+ \| bool \| ([01]) \|", conf, re.M))
    rows = [(f"{l['tag']}.words", [component_id(l["tag"])]) for l in langs[1:]]
    rows += [(font, [component_id(l["tag"]) for l in ls]) for font, ls in fonts(langs).items()]
    rows += [(s[weight], [s["id"]]) for s in scripts for weight in ("regular", "bold")]
    if scripts:
        rows.append((SHAPE_LIB, [s["id"] for s in scripts]))
    rows += [(font, [THEME_BOX]) for font in theme_fonts()]
    rows.append((BUNDLE, [BUNDLE_BOX]))
    missing = {i for _, ids in rows for i in ids} - set(defaults)
    if missing:
        raise SystemExit(f"{COMPONENTS.name}: no checkbox for {', '.join(sorted(missing))}")
    return (
        "# Generated by tools/generate_locales.py. Do not edit.\n"
        "# <file> <component id>=<default>...: the player gets the file when one of these boxes is ticked.\n"
        "# The default is the answer for a box the saved choices (cinder_components.conf) do not name.\n"
    ) + "".join(f"{f} {' '.join(f'{i}={defaults[i]}' for i in ids)}\n" for f, ids in sorted(rows))


def entry(ident, default, title, paras):
    """One checkbox of components.conf."""
    body = "\n\n".join(textwrap.fill(p, 96, initial_indent="    ", subsequent_indent="    ") for p in paras)
    var = "CINDER_" + ident.upper().replace("-", "_")
    return f"{ident} | {var} | bool | {default} | {title}\n{body}\n    ! Nothing outside Cinder.\n"


def between(conf, what, entries):
    """`conf` with `entries` between the two marker lines of `what`."""
    begin, end = markers(what)
    head, found, rest = conf.partition(begin)
    _, closed, tail = rest.partition(end)
    if not (found and closed):
        raise SystemExit(f"{COMPONENTS.name} needs the two marker lines: {begin!r} and {end!r}")
    return head + begin + "\n".join(entries) + end + tail


def components(langs, scripts):
    """components.conf with one checkbox per language, and one per script, between their markers."""
    entries = []
    for lang in langs:
        tag, title = lang["tag"], lang["name"]
        if tag == "en":
            paras = [
                "The player's menus and messages in English.",
                "Tick more than one language to get Settings > System > Language, where you switch "
                "between them. With none ticked, the player uses English.",
            ]
        else:
            title += f" ({lang['english']})"
            paras = [
                f"The player's menus and messages in {lang['english']}. The names of your songs, "
                "artists and albums stay as they are."
            ]
        entries.append(entry(component_id(tag), int(tag == "en"), f"Language: {title}", paras))
    conf = between(COMPONENTS.read_text(encoding="utf8"), "languages", entries)
    return between(conf, "scripts", [entry(s["id"], 0, s["name"], [s["about"]]) for s in scripts])


def script_table(scripts):
    """text/scripts.rs: each script's fonts and the characters drawn in them."""
    out = [
        "// Generated by tools/generate_locales.py from player/cinder-ui/locales/scripts.json. Do not\n"
        "// edit: change the JSON and run the tool (docs/LOCALIZATION.md).\n\n"
        "use crate::parts::Part;\n\n"
        "/// Each script's Regular and Bold.\n"
        "#[rustfmt::skip]\n#[allow(long_running_const_eval)]\n"
        f"pub(super) static FONTS: [[Part; 2]; {len(scripts)}] = [\n"
    ]
    for s in scripts:
        out.append(f"    // {s['id']}\n    [\n")
        for weight in ("regular", "bold"):
            out.append(
                f"        Part::new({quote(s[weight])}, include_bytes!({quote('../../assets/fonts/script/' + s[weight])})),\n"
            )
        out.append("    ],\n")
    out.append("];\n\n/// The script `c` is drawn in, as a row of [`FONTS`].\n")
    out.append("#[rustfmt::skip]\npub(super) fn script_of(c: char) -> Option<u8> {\n    match c as u32 {\n")
    for n, s in enumerate(scripts):
        ranges = " | ".join("0x{}..=0x{}".format(*r.split("-")) for r in s["ranges"])
        out.append(f"        {ranges} => Some({n}),\n")
    out.append("        _ => None,\n    }\n}\n")
    return "".join(out)


def catalog(langs):
    per = {lang["id"]: translations(lang["tag"]) for lang in langs[1:]}
    ids = [lang["id"] for lang in langs]
    font_files = sorted(fonts(langs))
    out = [
        "// Generated by tools/generate_locales.py from player/cinder-ui/locales/. Do not edit:\n"
        "// change the JSON and run the tool (docs/LOCALIZATION.md).\n\n"
        "use crate::parts::Part;\n\n"
        "/// A UI language. The first one is the source every other is translated from.\n"
        "#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]\npub enum Language {\n"
        "    #[default]\n",
    ]
    out += [f"    {i},\n" for i in ids]
    out.append("}\n\n#[rustfmt::skip]\nimpl Language {\n")
    out.append(f"    pub const ALL: [Language; {len(ids)}] = [{', '.join('Language::' + i for i in ids)}];\n")
    for field, doc in [
        ("tag", "The BCP 47 tag that is saved and that the installer passes on."),
        ("name", "The language's name in itself, as its own speakers read it."),
        ("english", "The language's name in English."),
        ("word", "The word for \\\"language\\\" in this language, for the Settings row."),
    ]:
        out.append(f'    #[doc = "{doc}"]\n    pub fn {field}(self) -> &\'static str {{\n        match self {{\n')
        out += [f"            Language::{lang['id']} => {quote(lang[field])},\n" for lang in langs]
        out.append("        }\n    }\n")
    static = lambda tag: "WORDS_" + tag.upper().replace("-", "_")
    out.append("    /// Its translations, a file of its own; None for English, the source.\n")
    out.append("    pub fn words(self) -> Option<&'static Part> {\n        match self {\n")
    out.append(f"            Language::{ids[0]} => None,\n")
    out += [f"            Language::{l['id']} => Some(&{static(l['tag'])}),\n" for l in langs[1:]]
    out.append("        }\n    }\n")
    out.append("    /// Its own UI font, for a script Cinder's fonts lack: a number below [`FONTS`], and the file.\n")
    out.append("    pub(crate) fn font(self) -> Option<(usize, &'static Part)> {\n        match self {\n")
    for lang in langs:
        font = lang.get("font") if lang["tag"] != "en" else None
        value = f"Some(({font_files.index(font)}, &FONT_{font_files.index(font)}))" if font else "None"
        out.append(f"            Language::{lang['id']} => {value},\n")
    out.append("        }\n    }\n}\n\n")
    out.append(f"/// How many different language fonts there are.\npub(crate) const FONTS: usize = {len(font_files)};\n")
    for name, path, file in [(static(l["tag"]), "locales", f"{l['tag']}.words") for l in langs[1:]] + [
        (f"FONT_{n}", "assets/fonts", f) for n, f in enumerate(font_files)
    ]:
        out.append(
            "\n#[rustfmt::skip]\n#[allow(long_running_const_eval)]\n"
            f"static {name}: Part = Part::new({quote(file)}, include_bytes!({quote(f'../{path}/{file}')}));\n"
        )

    out.append(
        "\n/// Format a UI template in the current language. Rust checks the arguments: each template with\n"
        "/// placeholders formats its English, and its values alone for the translation (`ui_filled!`).\n"
        "#[macro_export]\nmacro_rules! ui_format {\n"
    )
    for english in sorted(set().union(*per.values()) if per else ()):
        holes = placeholders(english)
        if not holes:
            continue
        for i in ids[1:]:
            t = per[i].get(english)
            if t is not None and sorted(holes) != sorted(placeholders(t)):
                raise SystemExit(f"{i}: the placeholders in the translation of {english!r} differ from English")
        values = '"' + "".join(quote(p)[1:-1] + "\\u{1f}" for p in holes) + '"'
        out.append(
            f"    ({quote(english)} $(, $($args:tt)*)?) => {{\n"
            f"        $crate::ui_filled!({quote(english)}, {values} $(, $($args)*)?)\n    }};\n"
        )
    out.append("    ($fmt:literal $(, $($args:tt)*)?) => { format!($fmt $(, $($args)*)?) };\n}\n")
    return "".join(out)


def outputs(langs):
    """Every file the tool writes, and its text."""
    out = {LOCALES / f"{l['tag']}.words": words(translations(l["tag"])) for l in langs[1:]}
    named = scripts()
    conf = components(langs, named)
    out.update({
        CATALOG: catalog(langs),
        SCRIPT_TABLE: script_table(named),
        PARTS: parts_list(langs, named, conf),
        COMPONENTS: conf,
    })
    return out


def status(langs, tag):
    keys = all_keys(langs)
    for lang in langs[1:]:
        done = translations(lang["tag"])
        print(f"{lang['tag']:8} {lang['english']:24} {len(keys & set(done))} of {len(keys)} translated")
        if tag == lang["tag"]:
            for k in sorted(keys - set(done)):
                print("    " + quote(k))


def new(langs, tag):
    path = LOCALES / f"{tag}.json"
    if path.exists():
        raise SystemExit(f"{path.relative_to(ROOT)} already exists")
    path.write_text(json.dumps({k: "" for k in sorted(all_keys(langs))}, ensure_ascii=False, indent=2) + "\n", encoding="utf8")
    print(f"wrote {path.relative_to(ROOT)}: fill in the blanks. Then add {tag} to languages.json")
    print("and run this tool.")


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--check", action="store_true")
    parser.add_argument("--status", nargs="?", const="", metavar="TAG")
    parser.add_argument("--new", metavar="TAG")
    args = parser.parse_args()

    if args.new:
        return new(languages(), args.new)
    langs = languages()
    if args.status is not None:
        return status(langs, args.status)
    out = outputs(langs)
    for path in LOCALES.glob("*.words"):
        if path not in out:
            raise SystemExit(f"{path.relative_to(ROOT)} belongs to no language: delete it")
    for path, body in out.items():
        if args.check:
            if not path.exists() or path.read_text(encoding="utf8") != body:
                raise SystemExit(f"{path.relative_to(ROOT)} is stale: run python3 tools/generate_locales.py")
        elif not path.exists() or path.read_text(encoding="utf8") != body:
            path.write_text(body, encoding="utf8", newline="\n")


if __name__ == "__main__":
    main()
