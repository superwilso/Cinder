# Making a style

> **Styles are v0.4.** v0.5 draws from theme folders instead: see [Themes](PLAN_v0.5.md#themes-v2).

A **style** changes how Cinder is laid out and drawn: type, shapes, how a row or a switch looks,
and Now Playing's whole screen. It's Rust, compiled into the player, and chosen in
**Settings ▸ Display ▸ Style**. There is no runtime UI framework: a style is a few plain drawing
functions over a fixed canvas, which is what keeps the player fast on a 1 GHz Cortex-A7.

Read [`DESIGN_GUIDE.md`](DESIGN_GUIDE.md) first. Its rules apply to every style, above all: a style
**never brings its own colours** (it draws with the palette's tokens), it leaves the status bar
alone, and every tap target stays at least 44 × 44 px.

## What a style can change

Everything a style can change is one trait, `Look`, in
[`player/cinder-ui/src/style.rs`](../player/cinder-ui/src/style.rs). Every method has Cinder's own
drawing as its default, so a style overrides only what it redesigns.

| Method | What it draws | Where it shows |
|---|---|---|
| `np_layout`, `np_render` | Now Playing: where every control is, and the screen | Now Playing |
| `row` | A list row (usually through `kit::row_dressed` with your own `RowDress`) | Every settings screen, Bluetooth, Wi-Fi, playlists |
| `section_label` | A section label, with an optional action on the right | The same |
| `chips` | A row of choices | Display, the Menu, the pull-down panel, the DAC EQ, the receiver |
| `switch` | An on/off switch | Rows with a switch |
| `primary_button` | The screen's one main action | SensMe today; new screens use it |
| `strip` | A one-line state strip under a header | Bluetooth, Wi-Fi, internet radio, device, storage |
| `header_title`, `back_glyph` | The header's title type and its back mark | Every screen with a header |
| `np_bar` | The Now Playing bar at the foot of browsing screens | Library, Settings, everything with the bar |
| `lib_type` | The (family, weight) of the Library's list text; the size stays | Songs, Albums, Artists, Playlists, album/artist/playlist pages |
| `lib_tabs` | The Library's tab strip | The Library |
| `lib_sel`, `lib_rule`, `lib_playing` | A list row's chosen mark, the rule under it, the playing mark | Every Library list and page |
| `lib_band`, `lib_side_button` | The shuffle or Play band, and the square button beside it | The Library, album, artist and playlist pages |

What stays the same in every style: the status bar, the Library's covers and scrollbar, and screens
that draw their own controls (Sound's A/B switch and paths, for example). The Library's grid
captions, group headings, A–Z rail and empty state follow `lib_type`.

The Library is the screen that scrolls, so its hooks are cheap by rule: `lib_type` is a lookup per
row, and nothing a style draws in the Library may cost more per row than Cinder's own drawing (no
dotted rules between rows: a dotted line is 240 single-pixel fills). `render_bench` times the Songs
list in every style:

```sh
cargo test -p cinder-ui --release --test render_bench -- --ignored --nocapture
```

## The one rule: draw inside the boxes

Every box a finger can land on is fixed and shared with the tap test: `kit::ROW_H()`,
`kit::CHIP_H` and `kit::chip_span`, `kit::BUTTON_H`, `kit::SWITCH_W` × `kit::SWITCH_H`,
`chrome::np_bar_rect()` and `chrome::NP_BAR_PLAY_W`. A style changes what is drawn **inside** them
and returns the same y below. It never moves a box, so `nav.rs` never has to know which style is
on, and a style can't draw a control in one place and answer for it in another.

Fit text into a box with `widgets::fit`; never size a box from its text. The UI-scale slider grows
the type, not the boxes.

Now Playing is the exception that proves the rule: a style may move its controls, but only by
returning them from `np_layout`, which the tap test reads too.

## Adding one

1. **Copy a style file.** [`styles/terminal.rs`](../player/cinder-ui/src/styles/terminal.rs) dresses
   everything; [`styles/clock.rs`](../player/cinder-ui/src/styles/clock.rs) is the smallest (it
   reuses Nocturne's layout and kit). Rename the unit struct, its `name`, `token` and `about`.
   - `token` is what `cinder_settings.conf` stores (`style=…`). Lower case; never change it once a
     release has shipped it.
   - Write `about` as `crate::i18n::text("…")` so the translation tools find it.
2. **Register it** in `style.rs`: a variant in `Style`, its place in `Style::ALL`, and one line in
   `Style::look`. That's the only file that names every style.
3. **Override what you redesign.** To dress the kit like another style, put
   `kit_from!(super::terminal::Terminal);` (or `nocturne::Nocturne`) in your `impl Look`. For rows,
   make a `kit::RowDress` (title and subtitle type, the chosen row's mark, the rule, the "opens"
   mark) and pass it to `kit::row_dressed`: the trail, the fitting and the boxes stay shared.
4. **Look at it.** Add your style to the style sweep in
   [`player/cinder-host/src/main.rs`](../player/cinder-host/src/main.rs) (search for
   `STYLE sweep`) and, for Now Playing, the per-style previews above it. Then:

   ```sh
   cd player
   cargo run --release -p cinder-host      # writes every preview to player/out/
   ```

5. **Run the gates.** They cover every style in `Style::ALL` without being told about yours:

   ```sh
   cargo test --release -p cinder-ui       # the Now Playing contract, and ui_overflow:
                                           # every screen in every style, every UI scale,
                                           # hostile strings, text on the panel and apart
   cargo run --release -p cinder-host -- --check   # Cinder's own previews must not move
   cargo run --release -p cinder-host -- --bless   # after looking at your new PNGs
   ```

6. **Open a pull request** with the new previews attached.

## Limits worth knowing

- **ASCII for your own glyphs.** A character the bundled fonts lack falls back to Sony's font
  chain, which costs about 80 MB and has run the player out of memory. Draw rules and marks as
  pixels (`fill_rect`, the dotted helpers in `styles/mod.rs`), not box-drawing characters.
- **Nothing per frame that allocates or resamples.** Some screens redraw 20 times a second. A
  cover is scaled once per track (`art::draw_fitted`).
- **One accent thing per screen,** more or less. The selection mark, the primary button and the
  playing state are where it belongs.
- **A style that differs only in colour is a palette,** not a style: see [`PALETTES.md`](PALETTES.md).

## The styles today

| Style | Now Playing | Kit, header and bar |
|---|---|---|
| Cinder | Full-bleed cover, big controls | Washes, hairlines, chevrons (the default) |
| Nocturne | Inset cover, light type, outlined play ring | Light type, inset rules, pill switches, underlined chips, an outlined button; the Library in light type with outlined bands |
| Terminal | Framed cover, mono capitals, a rail of cells | Mono type, dotted rules, a `>` cursor, bracketed chips and button, a bar of cells; the Library in mono with a bracketed tab |
| Cassette | Reels that wind, piano keys | Terminal's |
| Clock | A large clock where the cover was | Nocturne's |
| Winamp | A `.wsz` skin from the drive | Terminal's |

## The Library's page in a theme (v0.5)

A v0.5 theme says how the Library starts. On the player, Settings ▸ Look ▸ Library changes two of these,
the layout and the lists, and that choice wins until **As the theme has it** is tapped. The rest is the
theme's alone.

| Key | Words | Unset |
|---|---|---|
| `library.layout` | `name` (the header's name picks the list), `tabs`, `tabs-below`, `front` (a page of cards), `slim` | `name` |
| `library.shuffle` | `bar`, `button`, `off` | a button on `front` and `slim`, else a bar |
| `library.rows` | `roomy`, `normal`, `close` | `normal` |
| `library.covers` | `square`, `round`, `none` | `square` |
| `library.headings` | `on`, `off`: artist headings on Albums, sorted by artist | `off` |
| `library.lists` | in order, by commas or spaces: `songs albums artists playlists audiobooks folders genres recent` | the first six |
| `library.row` | any of `cover time dots`, or `none` | all three |

Folders is listed while the player's Folders setting is on, and Audiobooks while it is installed; at least
one list always shows. `library.row` is every song row's, in the Library and elsewhere.

Band heights, for `library.<big|huge>.…` under `size.`:

| Key | Big / Huge | |
|---|---|---|
| `switch_h` | 58 / 68 | the Music, Books and Folders words; 44 or more |
| `tabs_h` | 54 / 64 | the tabs; 44 or more, as some lists have no other way in |
| `shuffle_h` | 76 / 88 | the Shuffle bar with its 12 px of air; `0` takes it away |
| `tools_h` | 56 / 64 | Sort and Filter; `0` takes the line away |
| `row_h` | | a row; `tabs` and `tabs-below` draw it 8 px lower, `slim` 22 px lower |

## Variations of a theme (v0.5)

A small change to a theme does not need a theme of its own. A **variation** is a theme folder whose
`theme.conf` names another and says only what differs. Look ▸ Theme gives the two one tile, with the number of
variations on it. Tap the tile, then a variation to try it for 15 seconds. Choose **Keep** or **Go back**.

**Small text and bigger covers in rc4.** With the bundled themes installed, open
**Settings ▸ Look ▸ Theme**. These are the choices for [#78](https://github.com/superwilso/Cinder/issues/78).

| To change | Tile | Variation |
|---|---|---|
| Text and rows below Big | Cinder | Tiny, Small or Medium |
| Edge-to-edge cover at Big | Nocturne or Terminal | Big |
| Smaller letters in those two themes | Nocturne or Terminal | Small |
| Fewer buttons along the bottom | Big Art | Tidy |

**Settings ▸ Size** still offers **Big** (130%) and **Huge** (150%). Start at Big to see the three
smaller steps. Tiny, Small and Medium set `size.text` to 70, 80 and 90 per cent of the selected
size. The numbers are relative to Big or Huge. Choosing Normal under Cinder restores the base
theme. In the [theme editor](https://superwilso.github.io/cinder-themes/make/), start from a
base theme, choose **Make a variation** and set **Letters ▸ Size text** from 70 to 100.
Download the ZIP and copy the extracted theme folder into `cinder_themes`. A setting of 80
writes `size.text = 80` in `theme.conf`.

```text
format        = 2
name          = Big Art Tidy      # its name everywhere else
variation.of  = big-art           # the folder of the theme it starts from
variation.name = Tidy             # its short name under the tile
layout.big.like   = 400,458
layout.big.extras = default       # take the line away: Cinder's own is back
```

| Key | Where | |
|---|---|---|
| `variation.of` | the variation | The folder name of the theme it starts from |
| `variation.name` | either | The short name in the sheet, up to 16 characters. Left out: the base says `Normal`; a variation says its `name` without the base's name in front, or else all of it |
| `variation.group` | the base | The tile's name when it has variations, up to 16 characters. Left out: the base's `name` |
| `variation.whole` | the variation | `yes`: the file is a complete theme. Nothing is taken from the base, it only shares the tile |
| `KEY = default` | a variation | The base's line for `KEY` is left out |

- A variation is its base's lines with its own put over them, key by key, before anything is read. So the
  limits and the warnings judge the finished theme.
- A `layout.all.X` line also takes away the base's `layout.big.X`, `layout.crop.X` and `layout.huge.X`.
- `name`, `about`, `author`, `version` and `variation.` lines are never taken from the base.
- A picture or font the variation's folder lacks is the base's. The size limits count both folders together.
- One step only: the base cannot be a variation itself.
- The base of a theme on the drive is looked for on the drive, then among the built-in themes, then in the
  themes bundle. A theme of the bundle never takes a folder from the drive as its base.
- A variation whose base is missing or does not load does not load either, and says why. A checker that has
  only the one file (the editor on the themes site) says it is a variation and cannot read it alone.
- A `variation.whole` theme needs nothing from its base, so it loads without it, on a tile of its own.
- The player holds 128 themes: the drive's folders first, then the bundle's. A variation counts as one of them,
  Cinder's own seven do not. A theme left out is listed under Look ▸ Theme with the reason. The others cost
  nothing until that page is opened: a start reads the day and the night theme only.

## Cassette tapes and Winamp skins

Cassette and Winamp draw pictures from the drive, so new looks need no Rust. Nothing of any tape,
reel or skin ships with Cinder. The folders are read from internal storage (`/contents`), not the
SD card.

### Where Cinder looks

| What | Folders, first match wins |
|---|---|
| Tapes | `cinder_cassette/tape/<name>/`, then `wampy/skins/cassette/tape/<name>/` |
| Reels | `cinder_cassette/reel/<name>/`, then `wampy/skins/cassette/reel/<name>/` |
| Winamp skins | `<name>.wsz` at the top of the drive, then in `wampy/skins/winamp/` |

Wampy's folders use the same layout, so tapes and skins made for Wampy work as they are. Wampy's
own `config.ini` is not read.

### A tape folder

- **The picture:** the first picture in the folder by name, 800 × 480 (the panel on its side).
- **`config.txt` (optional):** `key: value` lines; `#` starts a comment. Unknown keys are skipped.

| Key | What it sets | Default |
|---|---|---|
| `reel` | The reel folder to use | `other` |
| `reelx`, `reely` | Where the reel's top-left corner goes | 134, 160 |
| `artistx`, `artisty`, `artistformat` | Where the artist line goes, and what it says | 83, 82, `$ARTIST` |
| `titlex`, `titley`, `titleformat` | The title line | 83, 117, `$TITLE` |
| `albumx`, `albumy`, `albumformat` | The album line (−1 hides it) | hidden, `$ALBUM` |
| `titlewidth` | The widest a line may be, in px | 600 |
| `durationformat` | `printf` style: `%1$` minutes, `%2$` seconds, `%3$` hours | `%1$02d:%2$02d` |
| `textcolor` | Text colour, `#RRGGBB` | black |

A format line can use `$title`, `$artist`, `$album`, `$year`, `$track` and `$duration`. In capitals
(`$TITLE`) the value is printed in capitals.

### A reel folder

Either of these:

- **Separate frames:** every picture in the folder, shown in name order.
- **An atlas:** one picture named `atlas` plus `atlas.txt`, with one line `x y w h` per frame.

A frame shows for 55 ms while the song plays, 120 frames at most. A tape and its reel hold 4 million
pixels together, as the player shares its memory with everything else: of a reel past that, every second
frame is kept and shows twice as long.

### Picture formats

JPEG, PNG, BMP, or ETC1 `.pkm` (how Wampy stores a finished tape and reel atlas).

### One tape for one album

A `cassette.txt` in a music folder picks the tape and reel for the songs in it:

```
tape: <name>
reel: <name>
```

### Picking one

In v0.5: **Settings ▸ Look ▸ Theme**, pick a Cassette or Winamp theme, then choose your tape or skin
in the row under the list.

In v0.4: **Settings ▸ Display ▸ Style ▸ Cassette** (or **Winamp**), then tap it again for the list of
tapes or skins on the drive. With a tape loaded, the left third of the screen is previous, the middle is
play/pause, the right third is next, and the top-right corner opens the Menu.

If a tape doesn't show in v0.4, the installer's **Fix a problem ▸ Save a report** writes
`cinder-report.txt`. Its line starting `cinder-ffi: tape` says which folder was read and how many
reel frames were found.
