# Cinder v0.5.0: a new app on today's shell

> **State (2026-12-01): Live.** The plan for the app; what is left is under [What is left](#what-is-left).

**Where it stands**

| Phase | State |
|---|---|
| P0 Foundations, P1 Look v2 core | done |
| P2 Now Playing | built, ran on a player (rows 51.64, 51.67, 51.68) |
| P3 Library, Up Next, Song info, playlists, search, lyrics | built, ran on a player (51.67). A–Z rail and scroll bar built 12-02 (51.74). List / Compact / Grid 1–5 with the Layout sheet and the Edge bar setting built 12-02 (51.78). Smart playlists built 12-06; Folders is left |
| P4 Settings, Size sheet, toolbar | built for every row that works, unrun |
| P5 Every other screen | Shelf, lock, quick panel, volume, Power menu, Bluetooth, Sound built; the rest is [What is left](#what-is-left) |
| P6 Themes v2 | T0–T4 done (12-01 → 12-06); T5 built 12-08 (DEVICE_CHECKLIST 60); T6–T8 next |
| P7 Switch-over | not started |

Nothing here is public: `CINDER_APP=5 cinder-home/build.sh dev` builds it, and nobody else gets it before
P7. v0.4 gets fixes only until v0.5 replaces it.

**Size (owner 2026-11-30, after the first look on the player):** v0.4's 130 % text is v0.5's 100 %,
as the Size sheet board already said: **Big, the default, is text 130 %** (built first at about
105 %, which looked small on the player) and **Huge is 150 %**, for anyone who wants more or needs
it. Big keeps the full-width cover; Huge keeps the inset one (the full width takes too much room
there). Compact stays under Advanced. **Changed 12-01 (owner): the cover is whole by default.** At Big it
is 480 × 480 and the title (30/18 px), time bar, play row (88 px) and toolbar (76 px) give way; at
Huge it is 328, as before. Crop is the other choice under Look ▸ Cover, with the earlier layout. New boards "Size v2" on the canvas; the build follows them.

## What v0.5 is
v0.5.0 is a separate Cinder app, built alongside v0.4 in this repo. It replaces v0.4 when it is
complete. Its goals:

- **Efficiency and modularity** built in from the start.
- **Themes v2:** people can design their own UI, not only its colours.
- **No stalls.** Drawing has its own thread, so a tap shows at once and anything slow shows that it
  is loading.
- **The 2026-11-24 redesign.** It is Big-first, Now Playing is home, and it has fewer options.

It keeps the C++ shell (`cinder-home/src/main.cpp`) and the C interface (`cinder.h`). Only the Rust
app on top is new.

## Why v0.4 stalls
- **One lock guards everything.** A single `Mutex<Option<Render>>` (`player/cinder-ffi/src/lib.rs`,
  `cell()`) holds UI state, the library, caches, playback, network and settings. About 220 of the 239
  `extern "C"` functions take it.
- **The frame holds that lock throughout.** `cinder_render_tick` keeps it for:
  - the whole raster (about 16 ms);
  - first-use loads: a font up to 2 MB, a `.wsz` file, tape frames up to 24 MB;
  - a synchronous album cover read;
  - the blocking hand-off to the present thread.
- **Other slow work under the lock:**
  - `save_settings`, on every tap;
  - `art_cache_plan`, 457 ms at boot;
  - the end of a library reload, about 144 ms;
  - stats flushes;
  - lyrics loads on a track change.
- **Audio can wait on drawing.** The AirPlay reader feeds the jack and takes the same lock, so audio
  can wait behind a frame.

## The approach: split by data, not a new UI framework
v0.5 reuses the drawing code that exists: `cinder-ui`'s `Canvas`, fonts and glyph cache, icons, the
kit, `present.rs` and `widgets`. It adds no widget tree, no layout engine and no scripting. What
changes is who owns which state and which thread does what.

**Reuse first.** Code that is reused as it is:
- `cinder-db`;
- every service;
- the input classifier;
- the settings file keys.

Every screen is analysed and probably redesigned. Reuse means code, not looks: a v0.4 screen module
is the starting point for its v0.5 screen.

**Fewer options.** Every row and setting is either cut, given a default instead of a switch, merged
into another, or moved to Advanced. Only what survives is built.

**Night keeps a choice (owner 2026-11-25).** Night shows a small, dark cover by default, or the
full cover in the night colours with the cover dimmed (*Big cover at night*, v0.4.5's switch;
since 12-03 a theme's own `np.night_cover`, changed per theme in Adjust). Both are built (12-01), and every cover is drawn at a third of its
light in Night. The middle of the small-cover layout is blank, or the visualiser where it is on;
*Next songs at night* (off) puts the next three there. *Theme at night* (`v5_theme_night`, owner 12-01) comes on with Night and goes with it.

**Nocturne keeps a big cover (2026-11-30, #63).** v0.4's *Big cover* (key `np_big_cover`) draws
Nocturne's cover full width instead of inset. When v0.5 ports the Now Playing styles (P5), Nocturne
offers both.

**Gestures that stay:**
- tap the clock to reach Now Playing;
- swipe in from the left edge to go back;
- swipe up for the Shelf;
- pull down for the quick panel.

### Crates
| Crate | What it holds |
|---|---|
| `cinder-core` (new) | The services, moved out of `cinder-ffi` unchanged so both apps can link them, plus `Backend`: the thread that owns the library, queue, likes, stats and settings. v0.4's `cinder-ffi` then depends on it. |
| `cinder-app5` (new, staticlib) | The v0.5 app: its navigator, its threads, and the same `cinder.h` exports. |
| `cinder-ui` (existing) | Drawing primitives and screen modules for both apps, plus the Themes v2 loader in `look/`. |

### Threads
| Thread | Owns | Talks by |
|---|---|---|
| Shell threads (unchanged) | the device | calling `cinder.h`; calls that change something only enqueue a command |
| Backend | services, library, queue, settings | commands in; a read-only, versioned snapshot out (a pointer swap) |
| IO workers | covers, lyrics, network, file loads | results back to the backend as commands |
| UI | screen state: screen, scroll, sheet, pressed, size | reads the latest snapshot and sends commands; never takes a lock the backend can hold |
| Present | the panel | `present.rs`, as today |

How these threads behave:
- **Taps answer in the same frame.** The pressed look, navigation, scrolling and sheets all happen
  on the UI thread.
- **Side effects show as pending.** A like, a queue edit or a setting shows as pending until the
  backend confirms it.
- **Slow resources show a loading look.** Each one is Loading, Ready or Failed, and the theme draws
  a placeholder while it loads.

**Budgets:**

| Measure | Limit |
|---|---|
| UI thread blocked by the backend | never more than 1 ms |
| Raster at Big or Huge | no more than 16 ms |
| Snapshot publish | no more than 1 ms |
| Extra memory | no more than 8 MB |

### Themes v2
Agreed 2026-12-01; the boards and the playable prototype show it. A theme is a folder,
`/contents/cinder_themes/<id>/`, with one `theme.conf` in the palette file's `key = value` syntax (so
it can be pasted in an issue). A key left out is Cinder's.

| Layer | What it sets |
|---|---|
| Colours | a palette by id, or the palette keys inline, under the palette rules |
| Type | a size and weight for each role |
| Shape | corners, cover corners, lines |
| Parts | one variant for each: row, chosen row, chip, switch, play, button, header, return bar, toolbar, sheet, seek bar, icons |
| Sizes | every number in the screens' size tables, within its limits, for Big and for Huge |
| Layout | slots (left, top, width, height) on Now Playing, lock, Places, the return bar and list rows |
| Assets, last | a background, a cover frame, one font: 2 MB in all |

- **Theme and Palette are two choices.** A theme suggests its colours; Look ▸ Colours can put any
  palette on it. A palette chosen in v0.4 carries over.
- **Size is the listener's** (Big or Huge), never the theme's.
- **What a theme cannot change:** the order and rows of Settings pages, the status bar, the gestures,
  and anything that asks before doing it. It picks the volume readout's style but cannot hide it.
  No scripting.
- **Adjust (owner 12-03, the "Look, shorter" board):** seven Now Playing switches are a theme's
  own values (`np.cover`, `np.count`, `np.tint`, `np.lyrics`, `hud`, `np.night_cover`,
  `np.night_next`), and a listener changes them per theme in Look ▸ Theme ▸ Adjust: its row under
  the tiles, or the chosen tile tapped again. Look keeps Brightness, Theme, Colours, Day or night,
  Theme at night, Top bar and the night times; Accent moved to Colours. Every theme offers all
  seven while Now Playing's geometry is shared; a way to take one away comes with the slots (T4).
  Cinder's own readout is Minimal. Track number sits between the times, Cover tint colours Now
  Playing only, and the Lyrics line runs across the cover's foot (12-03).
- **The contract.** Checked when a theme loads; one failure and it is refused whole, with every reason:
  every required control is present (where parts go, in what order and with how much space, is the theme's choice, owner 12-06); targets are 56 px or more (the lyrics chip 44) and do not overlap;
  the seek band is 44 px or more and clear; nothing to tap in the top 44 px; hostile strings fit at both
  sizes; its own colours are readable; it stays within its budget. Slots are resolved once, at load.
- **Never stuck.** A theme is on trial until Keep (it goes back by itself after 15 s, and Cinder starts
  in its own theme if a trial was still on). Power's menu has "Use Cinder's theme" while another is on.
- **Built in:** Cinder (a test proves the files draw exactly as the code does), Big Art, Paper Soft,
  Ledger, and v0.4's Nocturne, Terminal and Clock remade as files. Cassette and Winamp stay code.
- **One check.** The player, the editor (the drawing code as WebAssembly) and the
  [cinder-themes](https://github.com/superwilso/cinder-themes) CI (`cinder-host --check-theme`) run the
  same Rust. Flint checks keys and ranges from a generated list in `contracts/`.

| Step | What |
|---|---|
| T0 | v0.5 previews hashed in `cinder-host --check` |
| T1 | app5 loads themes and palettes; Look ▸ Theme and Colours; trial; Power menu; verdicts for Flint |
| T2 | `parts5.rs`: one function per part; the v0.5 screens draw through it |
| T3 | one macro per size table: defaults, limits, parser and key list |
| T4 | slots and the contract; `cinder-host --check-theme` |
| T5 | the built-in themes |
| T6 | the editor ([the themes site](#the-themes-site-t6t8)) |
| T7 | cinder-themes and Flint (the same) |
| T8 | assets (the same) |

The short pages that grow and "More by this artist" come after T3, and the remaining screens after T5,
so each is built on parts and tables once.

This replaces the 2026-09-14 "skins only" decision in [`PLAN_skins.md`](PLAN_skins.md) and
[`PLAN_now_playing_layouts.md`](PLAN_now_playing_layouts.md). Two worries from those documents and
how v0.5 answers them:
- **Speed:** layouts are resolved once at load, not every frame.
- **Taps landing in the wrong place:** drawing and taps read the same rectangles.

Decided 2026-12-02 (the "Themes v2 · the full plan" board):

| Question | Decision |
|---|---|
| A theme and size (`density`) | A suggestion only. The listener's Size wins; a theme that names a size shows "Made for Huge · Use Huge" in its trial bar, and one tap switches. It never switches by itself |
| `base =` | Built-in themes only, one level deep |
| `author`, `about`, `version` | Added in T3. The player shows author and about under the name; Flint compares `version` |
| Editor home (T6) | GitHub Pages on cinder-themes, and the same page bundled in Flint for offline use |
| Licence of shared themes | MIT, as the cinder-themes repo; stated on the submit form |
| Speed check | In: Now Playing and Songs cost no more than Cinder's + 10 % in `render_bench` (T4 contract) |
| Fuzzing | In: `proptest` over the parser (T3) and the slot resolver (T4); a theme can be refused, never crash |
| Not taken | Text-size floors per role; reloading themes when USB storage mode ends |
| Now Playing's switches (12-03) | Theme keys with the theme's own value; the listener's change is kept per theme in Adjust. Built 12-03 |

### The themes site (T6–T8)
Planned 2026-12-02. [cinder-themes](https://github.com/superwilso/cinder-themes) becomes a site on GitHub
Pages for themes and palettes: a gallery, an editor, and a way to submit. Cinder's own README and docs stay
on GitHub. The pages go on the design canvas for the owner's comments before they are built.

Static HTML that the repo's CI generates, as it writes `GALLERY.md` today. There is no web framework.

| Page | What it shows |
|---|---|
| Gallery (home) | Every theme and palette: name, author, Now Playing and Songs previews, a day/night switch, "Made for Huge". Filters: themes or palettes, light or dark |
| A theme's page | Six screens at Big and Huge, by day and by night; its `theme.conf`; Download (the folder as a zip); Install with Flint; its licence (MIT) |
| Editor | Cinder's own drawing code as WebAssembly. The keys as controls on the left, from the generated key list; a live 480×800 screen on the right; the contract's verdicts as you edit; Export the folder, or Submit it |
| Submit | The issue form: one `theme.conf` pasted in, as palettes are now. A theme with assets comes as a pull request |

**One check, the same pixels:**
- On every push, CI runs `cinder-host --check-theme` (T4), built from a pinned Cinder tag. It checks each
  theme and renders its preview PNGs. Palettes keep the flint-core checker.
- `actions/deploy-pages` publishes the generated site.
- The editor is `cinder-ui` built for `wasm32-unknown-unknown`. Its only dependencies are embedded-graphics
  and fontdue, and its fonts are bundled. A small `cinder-wasm` crate in Cinder exports one call: draw this
  screen, at this size, by day or night, with this `theme.conf`, giving RGBA pixels and the verdicts.

**Order (10 days):**
1. The site's skeleton and the gallery from CI; the theme issue form; `accept.yml` for themes. 2 days.
2. The editor. 4 days.
3. Flint's Shared themes (as Shared palettes: `themes/index.txt`, installed to
   `/contents/cinder_themes/<id>/`), and the editor bundled in Flint for offline use. 2 days.
4. Assets: a background, a cover frame, one font; 2 MB in all; pull requests only. 2 days.

**Needs first:**
- T3: the size keys, and `author`, `about`, `version`.
- T4: `--check-theme` and the contract.
- T5: the built-in themes, to fill the gallery.

**Licence:**
- The repo, its themes and its checker are MIT.
- The editor's WebAssembly is Cinder's code under PolyForm Noncommercial. The site serves it as Cinder's,
  with that licence's notice and a link to the source.
- CI that fetches Cinder to check a theme distributes nothing.

**Not in it:**
- Cinder's own front page and docs.
- Accounts, ratings, comments.

## GPU and display hardware (researched 2026-11-25)
**Verdict: no GPU rendering. Use the display hardware instead.**

Why not the Mali-450 GPU:
- **It was tried and lost.** A GLES 2 present path was built and measured in 2026-07: 45.6 ms a
  frame against 9.6 ms in software (4.7× slower). It was deleted in 2026-10.
- **Cinder can't reach it safely.** EGL needs `/dev/ion`, `/dev/sw_sync`, `/dev/mtk_disp` and
  `/dev/mtkfb_vsync`, which are root-only. Opening them up once hung the player at boot.
- **It costs power and a rewrite.** The GPU clock (MMPLL) is off while unused, and a GL renderer
  is the new UI framework this plan rules out.
- **A GPU visualiser doesn't avoid this.** It still needs the same GL present path. The
  visualiser's own CPU cost has never been measured, so measure it before moving it anywhere.

Where the frame time really goes:
- The panel runs in video mode. `FBIOPUT_VSCREENINFO` turns the overlay layers off, queues a
  full-screen compose, then **sleeps until the next frame** (up to ~16 ms). That sleep is most of
  the 9–10 ms "flip".
- Raster is always the full screen; only the copy to the framebuffer skips unchanged rows.

What v0.5 does instead, in `cinder-core/src/display.rs`, smallest first:

| Step | Change | Expected gain |
|---|---|---|
| D1 | Flip with `MTKFB_QUEUE_OVERLAY_CONFIG` (returns a fence at once) instead of `FBIOPUT_VSCREENINFO` | the present thread stops sleeping; scroll frames limited by raster (7–8 ms), not present (~14.5 ms) |
| D2 | Dirty rectangles in the raster: redraw only what changed | most frames are a clock, a progress bar or a pressed row |
| D3 | The visualiser in its own small overlay layer (alpha-blended over Now Playing) | it updates without redrawing or copying the screen |
| D4 | Experiment: scroll a pre-drawn strip by moving the layer's source offset | no copy while flinging; limited to the ~1.4 MB spare in the framebuffer |

Rules for this work:
- Never mix the overlay calls with the old pan call: every pan switches layers 1–3 off.
- Never read from `/dev/graphics/fb0`: it is write-combined.
- Each step is a dev-build switch with its own player run, measured with `devctl.sh stalls`.
- D1 lands with P2 (the first run on a player). D2 lands with P2's Now Playing. D3 and D4 come
  after P3.

## The order from here (2026-12-01)

| # | What | Rough size |
|---|---|---|
| T1 | **Done 12-01** (51.70): app5 loads themes and palettes; Look ▸ Theme, Theme at night and Colours; trial; Power menu; verdicts | 1.5 days |
| T2 | `parts5.rs`. **Built 12-02:** chip, button, chosen row, row line, switch, sheet (and its foot and title), seek bar, Play, toolbar and the return bar draw through `parts5.rs`, in the variant the theme names: row `plain`, chip `fill` and `underline`, every switch, and the new keys `rail = thin`, `toolbar = icons \| pill`, `return = slim` (the owner's picks from the parts board). Cinder's previews unchanged; two preview-only themes in `cinder-host` hold the picks in golden5. Left for later: chip `bracket`, row `card`/`mono`, other `row.sel` and `play` variants, the header and icons as parts | done |
| T3 | Size tables as data. **Built 12-02:** `sizes.rs`'s `size_table!` gives Now Playing's, the Library's (shared by pages and search) and the Shelf's tables their limits, parser and key list; a theme sets any number as `size.<table>.<size>.<field> = n` (`cinder-host --theme-keys` lists them); `author`, `about`, `version` parse and load. A seeded fuzz test stands in for `proptest` (no new dependency). Left: where the player shows author and about (canvas first); the other screens' constants join as each screen is redone | done |
| 3, 4 | Short pages grow to fill; albums end with More by this artist. **Built 12-02:** `page5::lay` and `set5::lay_tight` grow a short page's rows up to each kind's `row_max`; an album page ends with More by (the artist's other albums) and More in this genre, up to 6 each (`pages.rs` `Item::Head`). Golden5 previews blessed. On the player: not seen yet (row 51.79) | done |
| T4, T5 | Slots and the contract; the built-in themes. **T4 started 12-02:** `contract.rs` checks every size column when a theme loads (targets 56 px, the way back and seek band 44 or Cinder's own if smaller, Now Playing's bands in order and inside the screen, the five controls fit across, text fits its box, a list keeps room for a row); a failure refuses the theme with each reason. `cinder-host --check-theme FOLDER` runs the same check. Found: Cinder's own seek band at Big is 28 px, under the 44 the plan asks; the header's way back sits in the top 44 px by design (title shares the status row), so that rule is dropped. 12-03: Now Playing's targets are laid out as a tap finds them (`np5::layout_of`, with the theme's numbers) and none may cover another, by day and at night, cover whole or cropped; `--check-theme` times Now Playing and Songs at Big and Huge and refuses a theme over 10 % slower than Cinder (the shipped themes: −1 to +4 %). 12-06: Now Playing's slots, in the LayoutSlots board's words (owner's pick): `layout.<big|crop|huge>.<slot>` for `page` (`cover 432 @ 24,52 lyrics top-right`, any size, or `480x404` for a band; `lyrics none`), `title` (`24,494 w368 align center size 34`), `like`, `rail` (`24,590 w432`, the times follow), `times` (`split | remaining | none`), `transport` (`632 pitch 104 ends repeat,shuffle`) and `toolbar` (where it starts, and the buttons a listener gets until they pick their own). Resolved once at load into the size table and `np5::Slots`, which drawing and taps both read; Few limits (owner 12-06: "give people options"): parts in any order, dead space allowed; the contract refuses only parts on top of each other, off the screen or under the status bar, and targets in the seek band. Not yet: `spectrum`/`clock` pages (no visualiser). 12-06 step 2: the other screens take the same short lines (owner 12-06: a cover-only lock is allowed, Places scrolls, ••• may go, the return bar may sit at the top). `layout.<big|huge>.lock.<part>` for `date` (new, in the player's language), `time`, `cover` (`160 @ 24,560`, or a band `480x300 @ 0,172`), `title`, `artist` (`x,y [w] [size] [align]`, or none) and `hint` (moves, never goes); `return = h64 at top|bottom` with `.cover`, `.play`, `.up`, `.lines` and a new `.progress` line; `row.cover`, `.second`, `.time`, `.more` (right | left | none) and `.playing` for every song list, drawn by one `rows5::song_row`; `places.tiles = 9 cols 3 h104 icon top sub none` and `places.list = cols 1 h64`, scrolling when they do not fit. A long press on a song row opens its actions (Up Next: a held row lifted without moving), so a theme may drop •••. Songs ▸ Compact follows the row lines (no cover there by design) and `return = slim` is the same bar with its own measures, so it takes the bar's lines too; a theme showing more than six tiles gets each place's own icon; search keeps no room for a top bar while the keys are up. One contract file per screen; the `zz-slots` preview shows them all. Hostile strings, measured (12-06): `cinder-host --check-theme` draws Now Playing (whole and cropped), the lock and Songs (list and Compact) at Big and Huge with names that break layouts (accents above the capitals, stacked Thai and Vietnamese marks, CJK, Hangul, right-to-left, one unbroken word, emoji) and the canvas's ink audit on; text past the edge or on other text, or covered on Now Playing or the lock, refuses the theme (`cinder-host/src/hostile.rs`). Cinder's own and the shipped themes pass; a test proves a lock that the contract's estimate passes is caught. On the player the load check stays the contract's geometry: the measured check runs where themes are vetted. **T4 done**. **T5 built 12-08** (owner 12-08: all seven boards in full): Cinder, Big Art, Ledger, Paper Soft, Nocturne, Terminal and Clock ship as files drawn from their canvas boards. New look-wide keys: `type.font` (sans, mono), `type.title.case` (upper), `shape.line` (dashed), `shape.sheet`, `header` (caps, center), `toolbar` caps and text, `rail` cells and edge, and `play = text` as words. New Now Playing slots: `codec`, `clock` (the time and today), `veil` (the cover darkens under the title), `elapsed` (the time played, largest), `facts` (TITLE, ARTIST, ALBUM in place of the title) and `extras` (shuffle, like and repeat in a row of their own, or in the toolbar); `times` takes its line's foot. The cover alone may run under the status bar (Big Art), its taps below it. A theme whose cover is already small keeps its layout at night and has no Cover or night rows in Adjust (owner 12-03). v0.4's Nocturne, Terminal and Clock carry over when no v0.5 theme was picked. The speed check now draws the cover baked, as the app does; all seven pass it, Big Art closest (+6 to +10 %: its cover is 12 % taller). Not taken from the boards: Terminal's cover frame, Huge's lock (the boards draw Big only) | — |
| M | **Match the live player (12-06).** The live player on the design board is the source of truth; v0.5 copies it. Wave 1: G1–G5; wave 2: G6–G9 and P1–P6; then each screen against its three-up picture (`tools/live_compare`); then the missing pages. Progress is in the [Feature map](#feature-map-every-v04-feature-and-its-v05-home) | ~6 days |
| 5 | The remaining screens, each on parts and tables ([What is left](#what-is-left)) | per screen |
| T6–T8 | The editor; cinder-themes and Flint; assets | 10 days |
| P7 | Switch-over and v0.5.0 release candidates | |

Beside it, whenever a player is free: each step's own row (51.67 and 51.68 passed 12-01).

## What is left
Counted from the code on 12-09: `cinder-app5` still stubs 69 of the shell's `cinder_*` calls (128 on
12-02; `tools/gen_app5_stubs.py` writes the list to `cinder-app5/src/stubs.rs`). With what the run notes add:

| Area | Missing in v0.5 |
|---|---|
| Needed before anyone else runs it | nothing: the first start, Help, the build in About and the charging sign (#71) were built 12-08 (row 59 untested on the player) |
| Sizes | the Size sheet does not grow at Huge |
| Now Playing | live sources (radio, AirPlay, DLNA). The visualiser was built 12-08 |
| Wi-Fi | internet radio, speakers, media servers, phone remote, AirPlay, updates, scrobble upload, fetching art and lyrics, the clock from the internet. Networks (join, forget, Join at start) were built 12-08 |
| FM, USB-DAC, BT receiver | the BT receiver; "Playing from" on Now Playing for FM and USB-DAC. Line out was built 12-07, FM and USB-DAC 12-09 |
| Sound | noise cancelling, DAC EQ, volume curve, presets and compare, headphone EQ, crossfeed, soundscapes, Bluetooth fine volume |
| Device | battery detail, time zone. Device, Storage, the clock, the alarm, Language, Reset and boot to stock are built (12-02 to 12-08) |
| Library | the Folders view, playlist covers and glue, hold, live swipe drawing, likes import, CUE tracks, audiobooks, SensMe, Preview. Shuffle by and Delete music were built 12-07 and 12-08 |

## Phases
Each phase ends with `tools/ci_checks.sh` green and v0.4's behaviour unchanged.

| Phase | Delivers |
|---|---|
| P0 Foundations | `cinder-core` with the services that have no UI ties moved out unchanged. `cinder-app5` exporting all of `cinder.h`, with the command/snapshot/UI-thread core and a stall test. A build switch (`CINDER_APP=5`, dev channel only). The shell harness run against it. |
| P1 Look v2 core | Tokens (shape and density added), component variants, the Cinder theme as files, the checker, `cinder-host --v5` previews. |
| P2 Now Playing | Big and Huge sizes. A labelled toolbar you choose (default: Library, Up Next, Bluetooth, Places). Tap the title for this song's actions. The Places sheet and the return bar. First run on a player. |
| P3 Library, Up Next, Song info | A header with the view picker, one Shuffle / Sort / Filter bar, grid and list, search, Up Next. A Song info page for any song, opened from a row's actions or from the title. |
| P4 Settings | Six groups and the Size sheet, with every settings page reviewed. |
| P5 Every other screen | Each screen analysed, redesigned and built, ticked against [`STATUS.md`](../cinder-home/STATUS.md) so no feature is lost: the [feature map](#feature-map-every-v04-feature-and-its-v05-home) is the list. |
| P6 Open themes | Steps T0 to T8 under [Themes v2](#themes-v2). T0 to T3 come before any more screens: [the order from here](#the-order-from-here-2026-12-01). |
| P7 Switch-over | Settings carried over, the installer, v0.5.0 release candidates, v0.4 retired. |

## How each screen is done
1. Render the v0.4 screen at Big size (`cinder-host --big`).
2. Analyse it: what to cut, merge or move, and what matters most on it.
3. Draw the v0.5 board.
4. Build it in `cinder-app5`, starting from the v0.4 module.
5. Compare `cinder-host --v5` previews with the board, then with a screenshot from the player.

## Use the whole screen (owner, 2026-12-01)
480 × 800 is small, so an empty band is content lost. The rules, on the canvas row "Use the whole
screen" and in the code:
- A page's title shares the status bar's row (60 px at Big). A second row exists only for controls.
- The return bar is 72 px and shows the artist; the whole bar still opens Now Playing.
- Options in a row stretch to the full width.
- Album, artist and playlist buttons sit beside the cover; numbered songs take 64 px rows.
- Six or more sliders in a row stand side by side (the equalizer).
- A sheet is as tall as its rows.
- A page shorter than the screen grows its rows, tiles and buttons to fill it (each kind has a limit).
- On Now Playing, the cover and the controls share the room. The whole cover by default: 480 × 480
  at Big, 328 with black sides at Huge; Crop (Look ▸ Theme ▸ Adjust, 12-03) gives the controls more room.
  No Lyrics button on the cover (owner 12-02: fewer things, no setting for it); Lyrics is in this
  song's actions and can be a toolbar slot. A theme may bring the button back as a part (T2).
The playable prototype has every page drawn this way; it is the plan the remaining screens follow.
Decided with it: a swipe on the cover skips songs (it changes the visualiser's style while that
shows); album and artist rows open their page; the Artists view has no "album artists only" filter
(it lists only those) and playlists have no "recently updated" sort (the files keep no such date).

## Feature map: every v0.4 feature and its v0.5 home
This is the list P3–P5 tick off, so nothing from v0.4 is lost. It covers all 58 v0.4 screens
(`cinder-ui/src/nav.rs` `Screen`), every Settings, Display, Sound, Advanced, Bluetooth and Wi-Fi
row, the gestures and the opt-ins.

It is also the parity tracker between v0.4, the live player on the design board and v0.5
(owner 12-06): the live player is the source of truth, and v0.5 copies it.
- **Live player**: what the live player does (`same` = as the v0.5 home says).
- **v0.5 built**: `done`, `partial: …` (what is left), `missing`, or `unchecked` (not yet
  confirmed against the code or the player). The G and P numbers are the rows of
  [Designed after v0.4](#designed-after-v04-live-only-so-far).
- A row is `done` only when its three-up picture from [`tools/live_compare`](../tools/live_compare/README.md)
  matches. The tracker is updated at the end of every wave.

How to read the Decision column:
- **keep**: same feature, new look.
- **merge**: folded into the named place.
- **Advanced**: moved under Advanced.
- **cut**: removed for the stated reason.

The cuts and merges below were agreed on 2026-12-01. An
opt-in stays an opt-in: "if on" means the place shows only when its install option or switch is on.

**Not drawn on the live player yet (checked 12-08).** v0.4 has these and the live player shows a toast or
nothing, so each needs a board before it is built:

| What | v0.4 | Live player |
|---|---|---|
| On-screen keyboard (search, rename, Wi-Fi password) | `keyboard.rs` | a browser text box |
| Bluetooth pairing code (Pair new, Receiver) | `pairing.rs`, `receiver.rs` | none |
| Preview while it plays (clip time, Keep, Skip, done) | `zappin.rs`, `retro_preview.rs` | the setup page only |
| Internet radio: Find a station, a station's screen | `netradio.rs` | toasts |
| Media servers: folders, then songs | `media_server.rs` | a toast |
| Playlist cover: automatic, an album, a picture | `playlist_cover.rs` | none |
| Wi-Fi: join failed, Wi-Fi off, nothing found | `wifi.rs` | none |
| Live sources on Now Playing (radio, FM, AirPlay, media server, receiver, USB-DAC) | 51.45 | a toast |
| Empty states: no music, no audiobooks, SensMe not analysed, no presets, no servers | various | search, filter and Up Next only |
| CUE tracks on an album page | `album_cue` | none |

Drawn 12-08: Updates (ready, downloading, failed, charge first; PlayIt cb09) and the charging sign
(#71: a bolt before the battery number, pulsing while charging, steady when full or held at 90 %, on the
status bar, page headers, lock and Power ▸ Battery; Help ▸ See it in the prototype ▸ Cable; PlayIt be2d), and empty states (no music, audiobooks, SensMe, presets, media servers; Help ▸ Empty player; PlayIt a4f7). On 81fa: Wi-Fi failures, the on-screen keyboard, the pairing code, live sources on Now Playing, Preview while it plays, radio find, server browsing, the playlist cover and CUE rows. Every row of the table above is now drawn.

### Getting around
| v0.4 | v0.5 home | Live player | v0.5 built | Decision |
|---|---|---|---|---|
| Menu screen (12 rows) | Places sheet: 6 tiles + a list | same (tiles scroll when they do not fit) | done; look differs (B3 Places) | merge: every Menu row is a tile or a list row |
| Menu ▸ Start on (Library, Now Playing, Menu, Last screen) | Settings ▸ Buttons and gestures ▸ Start on | same | done | keep; "Menu" becomes "Places" |
| Settings ▸ Menu icons (opt-in) | none | cut | — | cut: Places always draws icons |
| Status bar (clock, format badge, battery, busy ring) | Now Playing and the lock screen. Elsewhere clock and battery sit beside the title; Look ▸ Top bar (off) puts the bar back everywhere but the lock screen, with Places (☰) and the Shelf (bookmark); built 12-02 (`v5_top_bar`, the Library table's `library_bar` copy) | clock + battery number beside the title, no battery icon; a bolt before the number on a cable (#71, 12-08); lock hides the clock | partial: G1 | keep (owner 12-01) |
| Tap the clock: Now Playing | same | same | done | keep |
| Swipe in from the left edge: back | same. Back is always the step before: it reopens the sheet a page came from, keeps the list's place, and from Now Playing (reached by the clock or the return bar) goes back to the screen left | same | done | keep, grown (owner 12-01) |
| Swipe up: Shelf (pins, "this place") | Shelf: Carry on (the last three Up Nexts, with their place), six pins of anything, Pin this | same | done for what v0.5 has | keep, grown (owner 12-01): a music pin opens its page, v0.4's pins carry over. **Built** for what v0.5 has; folders, stations and other pages join with their screens |
| Pull down: quick panel (brightness, night, sleep, Bluetooth, Wi-Fi) (opt-in) | same | same | done; look differs (B3) | keep, on by default in v0.5 (owner 11-30); the switch stays |
| One-tap return to Now Playing (Now Playing bar) | Return bar on every screen | same | done | keep |
| Lock screen (a real keylock) | Lock | same | done; look differs (B3) | keep |
| First-run onboarding | Onboarding | Welcome page | built 12-08 (one page, shown once: `v5_intro`) | keep |
| Help & controls | Places list ▸ Help | same | built 12-08 | keep |
| USB storage mode (modal) | same, plus Storage ▸ When a cable is in (Ask, USB storage, Charge only) | same | built 12-08 (rows 57.1–57.4 untested on the player) | keep |
| Keyboard (search, rename, Wi-Fi password) | same | not drawn (a browser text box) | done (12-08: the Wi-Fi password, with a note under the title) | keep |
| Volume HUD (Full, Minimal) | same; the theme's own style (Cinder: Minimal), changed in Adjust | 438×64 readout, bar 8, number 20 bold | partial: G7 | keep |
| Side keys, Power, Hold | shell, unchanged | — | done (shell) | keep |

### Now Playing
| v0.4 | v0.5 home | Live player | v0.5 built | Decision |
|---|---|---|---|---|
| Transport, drag-to-seek, shuffle, repeat, like | Now Playing | same | done | keep |
| Pager: cover, spectrum, level, and its dots | Tap the cover to swap cover and visualiser; swipe it for the next style; hold it to choose | tap the cover to swap; a fading label | built 12-08 with the visualiser | merge: all 13 styles, the level page is the Meters style, and a label that fades replaces the dots (owner comment 11-30; the gestures are a proposal) |
| Toolbar button (Bluetooth, Sound, EQ, Menu) | Toolbar of 4 you choose (default Library, Up Next, Bluetooth, Places) | same; icons ~2 px, labels ink 600 | partial: G2 | merge |
| Track number "3 / 12" (opt-in) | Look ▸ Theme ▸ Adjust; drawn between the times (12-03) | shown, does nothing yet (owner 12-03) | done | keep |
| Cover tint (opt-in) | Look ▸ Theme ▸ Adjust; Now Playing only, status bar included, as v0.4 (12-03) | same | done | keep |
| Lyrics on Now Playing (opt-in) | Look ▸ Theme ▸ Adjust ▸ Lyrics line: the line being sung across the cover's foot; at Night with the small cover, above the next songs (one fits at Huge) (12-03); also in the song sheet | same | unchecked | keep |
| Big cover at night (#60), big cover in Nocturne (#63) | Look ▸ Theme ▸ Adjust: Cover Whole or Crop, Big cover at night, per theme (12-03) | same | done | keep (owner 12-01) |
| Back arrow on Now Playing (opt-in) | Buttons and gestures | same | unchecked | keep |
| Swipe up / swipe down destinations | Buttons and gestures | same | unchecked | keep |
| Styles: Cinder, Nocturne, Terminal, Cassette, Clock, Winamp, Data | Look ▸ Theme | themes | done (themes) | merge: themes. Nocturne, Terminal and Clock become theme files; Cassette and Winamp stay code in the same list (owner 12-01) |
| Winamp skins, cassette tapes | Look ▸ Theme, under the list while one is on | Skins and Tapes pages | missing | keep |
| Visualiser (13 styles, cover veil, analyser settings) | hold the cover to choose; the analyser under Look ▸ Visualiser | Visualiser page | built 12-08 (not yet on a player) | keep |
| Title tap | Song sheet: lyrics, song info, go to album/artist, add to playlist, sleep, output | same | done | keep (new) |

### Library
| v0.4 | v0.5 home | Live player | v0.5 built | Decision |
|---|---|---|---|---|
| Tabs: Songs, Albums, Artists, Playlists | View picker in the header | same | done | keep |
| Folders (Menu row; Folders tab opt-in) | A view in the picker, and a Places list row | a view, and Library ▸ Folders (on); off hides it in Show and Places | partial: the switch (12-06) hides the Places row; the view is missing | merge; the switch stays, under Settings ▸ Library, on by default (owner 12-06) |
| Library styles (list, grid) | An icon beside Search: List, Compact, or Grid with 1 to 5 across, per view. Albums open as Grid 3, the rest as lists. Built 12-02: saved as `v5_layout` (v0.4's `lib_views` read first); grid covers load off the UI thread at the cell's size (the cached 96, then the song's picture for cells over 96 px). At Huge the Shuffle chip shrinks to its icon when the words do not fit | same | done | keep, grown (owner 12-01) |
| Sort per tab | Sort sheet (per view, remembered) | same | done | keep |
| Genre filter screen | Filter sheet ▸ Genre | same | done | merge |
| Saved views (added, rating, played, format, sort) | Filter sheet, and smart playlists | same | done 12-06: smart playlists are saved views (P8) | merge |
| Shuffle by songs, albums, artists, spread | Shuffle chip (hold for "Shuffle by") | same | partial (12-07): Playback ▸ Shuffle saves v0.4's `shuffle_by`; the hold on the chip is missing | keep |
| A–Z jump rail | Lists in letter order; any other order has a scroll bar. Built 12-02 (`rail5.rs`), with the Edge bar setting (A–Z, Scroll bar, Off) under Library | A–Z on Songs, Albums, Artists; letters with songs in accent, 16/600 | partial: G6 | keep, grown (owner 12-01) |
| Swipe a row to queue | same | same | partial: the row does not move with the finger | keep |
| Album page, artist page (albums, every song, photo) | same | the bar names the page; two data lines; STATS at the foot; the cover opens its info; at Huge the buttons run under the cover | partial: P1–P4 | keep |
| Search (opt-in) | Search in the Library header | back chevron + clear ×; section heads | done; look differs (B3) | keep, still opt-in |
| Playlists: new, smart, edit, cover, add songs, pick | Playlists view + Add to playlist sheet | same, with glue | partial: smart playlists done 12-06 (P8); covers and glue left | keep |
| Track information | Song info page, for any song | Song info; albums, artists and playlists have their own info (12-06) | done for songs; P3 for the rest | merge (new page) |
| Rating, liked, delete (opt-in) | Song info page | same | built 12-08: delete on Song info and Album info (not yet on a player) | keep |
| Settings ▸ Ignore "The", database, delete music | Settings ▸ Library | same | partial (12-07): Database page built (counts, Rebuild, songs on the player and the card); no "Check for changes"; delete music built 12-08 | keep |
| SensMe (opt-in) | Places list, if on | same | missing | replace: v0.5 gets a more modern alternative in its place; what it is is still to be chosen (owner 12-08) |
| Audiobooks (opt-in) | Places list, if on. A book opens on a page like an album's: Resume, bookmarks, its chapters, sleep at chapter end, speed if a test shows it can be done | a book page like an album’s | missing | keep, grown (owner 12-01) |
| Preview (opt-in) | Places list, if on | the setup page; the preview itself not drawn | missing | keep |

### Up Next
| v0.4 | v0.5 home | Live player | v0.5 built | Decision |
|---|---|---|---|---|
| Up Next: drag, remove, clear, mix, save as playlist, time left, previously played | Up Next | Previously played above Now Playing, shown by scrolling up; opens at Now Playing | partial: P5 | keep |

### Sound
| v0.4 | v0.5 home | Live player | v0.5 built | Decision |
|---|---|---|---|---|
| Sound: DSEE, Vinyl, VPT, DC Phase, normaliser, balance and mono, presets, EQ | Places ▸ Sound | same | done; look differs (B3) | keep |
| Advanced: Clear Phase, DSEE AI, DSEE HX custom, Vinyl type, Tone control, headphone amp, DAC EQ, Clear Bass, volume curve, crossfeed, ReplayGain, headphone EQ | Sound ▸ More effects | same | partial: ReplayGain built 12-07 (Sound ▸ Even the volume: Off, Tags, Normaliser; Album gain); no headphone EQ, crossfeed, DAC EQ or volume curve | keep |
| EQ, Tone, DAC EQ, Volume curve, Presets screens | under Sound | same | partial: EQ and Tone only | keep |
| Noise cancelling (Sony NC earphones only) | under Sound, when they are in | same | missing | keep |
| Soundscapes | Places list | same | missing | keep |

### Bluetooth, radio, Wi-Fi
| v0.4 | v0.5 home | Live player | v0.5 built | Decision |
|---|---|---|---|---|
| Bluetooth: devices, pair new, NFC, connect, forget | Places tile + toolbar | device cards + 4 tiles | partial: look differs (B3) | keep |
| Codec, LDAC quality, Enhanced Mode, fine volume | Bluetooth ▸ Sound quality | a quality hero card | partial: look differs (B3) | keep |
| Bluetooth debug log | Advanced | same | missing | Advanced |
| BT Receiver | Bluetooth ▸ Receiver | same, without the pairing code | missing | keep |
| FM radio (scan, presets, record if installed) | Places list, as v0.4's screen: big frequency, signal, dial, ±0.1 and seek, saved stations (any number) | same | built 12-09 (`fm.rs`, `fm5.rs`; row 61.1–61.5): the dial drags to tune; an empty station slot does nothing, as v0.4 | keep (owner 12-01) |
| USB-DAC (low latency, to Bluetooth) | Places list, laid out as Now Playing: level meters in the cover's place (a tap shows the visualiser), the rate, the output, Start and Stop. Reading the DAC's sound live needs a test | same | built 12-09 (`usbdac.rs`, `dac5.rs`; rows 61.6–61.7): the meters rest flat and do not swap to the visualiser until the sound can be read; Output shows the route, as v0.4 has no choice | keep (owner 12-01) |
| Wi-Fi: networks, AirPlay, phone remote, internet radio, media servers, play to speakers | Places tile ▸ Wi-Fi. Speakers are remembered: known ones show at once, greyed until they answer, new ones as they are found; hold one to forget it (v0.4 searches each time) | same, but Find a station and server browsing are toasts | partial (12-08): networks (scan, join with a password, forget); speakers, radio, servers, remote and AirPlay missing | keep, grown (owner 12-01) |
| Wi-Fi options: fetch art and lyrics, clock, updates, scrobbles, start with Wi-Fi | Wi-Fi ▸ Options | same | partial (12-08): Join at start; art, lyrics, clock, updates and scrobbles missing | keep |
| Settings ▸ Wi-Fi row | none | cut | — | cut: the Places tile is one tap closer |

### Settings (eight groups and the Size sheet)
Re-laid out 12-07 to the owner's canvas tree: Size, Look, Sound, Playback, Library, Controls, Power, Clock and alarm, System, one home per setting. Built in v0.5 for every row that works. 12-07: Storage, Language, Reset settings, Shuffle, swipe choices, Database, Even the volume, Line out, Clock and alarm and the toolbar slot tiles are built; Updates and Installed options wait on their settings. Waiting on what they control (owner 12-08: wanted, build when it lands): When a cable is in (Ask, Storage, Charge only) is built with USB storage mode (12-08, on System ▸ Storage); Time zone comes with Set from the internet (Wi-Fi time). Wi-Fi's core is built (12-08: switch, Networks, join, forget, add by name, Join at start); Updates and Set from the internet are next, on top of it. Delete music (owner 12-08: wanted; built 12-08): v0.4's `cinder-ffi/src/delete.rs` moves to a shared crate and v0.5 wires it, as on the canvas (Library switch "Delete music from the player", key `delete_music`; "Delete from the player" at the foot of Song info and Album info, a second tap within 3 s deletes, then the rescan). The Visualiser is built (12-08): cover tap, swipe and hold, the chooser, Look ▸ Visualiser with v0.4's analyser options; on/off is v0.5's own `v5_viz_on`. Not built, as v0.5 has nowhere for it: Back arrow on Now Playing (Now Playing has no back). Pick rows are equal columns of 56 px chips.

| v0.4 | v0.5 home | Live player | v0.5 built | Decision |
|---|---|---|---|---|
| Big view, big bar, big icons; Display ▸ Text size | Size sheet: Big (130 %), Huge (150 %), Compact under Advanced | same | partial: the Size sheet does not grow at Huge | merge: one choice sets text, rows, bar and icons |
| Display: palette, accent, night (auto, from, until), volume HUD | Look (palettes and the accent under Colours; the volume HUD in Adjust) | same | done | keep |
| Brightness | Look's first row, and the quick panel | same | done | keep (owner 11-30: easy to reach) |
| Sleep timer row | song sheet and quick panel | cut | — | cut: both are closer than Settings |
| Playback: shuffle default, volume limit, line out, native DSD | Playback (Start on, Keep Up Next on the Shelf); volume limit, line out and native DSD under Sound ▸ Output | same | partial (12-07): Start on, the Shelf, Volume limit, Native DSD; Shuffle (12-07) and Line out (12-07) done | keep |
| Pull-down panel switch, Hold buttons | Controls (with the toolbar) | same | done (12-07), with the toolbar slot tiles (tap a tile, pick its button; a button already used swaps) and the swipe choices | keep |
| Screen off, auto off, Bluetooth idle off, alarm, battery care | Power; the alarm under Clock and alarm | same | partial (12-07): alarm built under Clock and alarm; no cable choice | keep |
| Battery, Device (vital signs), Storage, USB mode, clock | Power (battery), System (Device, Storage), Clock and alarm | same | partial (12-07): Device, Storage, Clock and alarm done (hour and minute; the date stays); USB mode (12-08, Storage ▸ When a cable is in); battery detail missing | keep |
| Restart, power off | System | same | done | keep |
| Language, boot to stock, reset | System | same | done (12-07) | keep |
| Firmware and Model rows | System ▸ About | same | done | merge: one row |

### Designed after v0.4 (live only so far)
Parts of the live player that v0.4 never had, or that it draws differently from v0.5 today.
They are built in waves: G1–G5 first, then G6–G9 and P1–P6.

| # | Live player | v0.5 built |
|---|---|---|
| G1 | Status bar: clock + battery number, no battery icon; the lock hides the clock | partial (wave 1, 12-06): the number is in; the lock still shows the clock |
| G2 | Icons ~2 px strokes; toolbar icons and labels in ink, weight 600 | done (12-06): outline icons for the Settings root (half circle, phone, battery, crosshair), lyrics and the check mark; Settings root's Size, Playback and Library icons still differ |
| G3 | Switch 52×30, square (a pill when the theme says so), knob 22 | done (wave 1); the pill variant still square |
| G4 | Settings rows a fixed height (80 Big, 92 Huge); Settings root rows 88/96 with accent icons and a mono caps value | done (wave 1); icons wait on G2 |
| G5 | Sheets: a kicker and a title; rows 24/18 with a left icon; "Done" on pickers | done (12-06): Sort's check mark and DIRECTION section with the live wording; sheets without a kicker 16 px shorter. Left: the Filter sheet's rows; the direction buttons are equal halves where live sizes them by their words; at Huge v0.5 keeps 62 px rows so the Sort sheet fits (live overflows; the owner keeps the fitting one) |
| G6 | A–Z rail on Songs, Albums and Artists; letters with songs in accent, 16/700 | done (12-06), grid too. v0.5 shows the rail only when the list is longer than the screen; live always shows it on an A–Z sort |
| G7 | Volume readout 440×64, bar 8, number 24 bold | done (12-06) |
| G8 | Song rows: liked badge before the time; ••• smaller and dimmer; playing bars | done (12-06) |
| G9 | Artists drawn round (list, page, search) | done (12-06) |
| P1 | The page bar names the page (Album, Artist, Playlist, Smart playlist); two data lines under the name | done (12-06): album "year · songs · min" + "FLAC 16/44 · genre", artist "genre · years" + "albums · songs", playlist "songs · min" + "Updated …"; the title uses live's size and shrinks when long |
| P2 | STATS at the foot of album, artist and playlist pages: songs, length, plays and one of the page's own | done (12-06); dates are relative, as live (owner 12-06) |
| P3 | Tapping the cover opens Album, Artist or Playlist info, laid out like Song info | done (12-06), with size, format and bit depth, Hi-Res, ReplayGain, playlist Updated, artist years and first added (owner 12-06). The page header scrolls away with the list, where live pins it (owner 12-06) |
| P4 | At Huge the page buttons run full width under the cover, on every page | done (12-06); the buttons share the width as live does, with "+" (add to Up Next) after Play and Shuffle |
| P5 | Up Next: Previously played above Now Playing, shown by scrolling up; Up Next opens at Now Playing | done (12-06) |
| P6 | Library ▸ Folders switch, on by default; off hides Folders in Show and Places | partial (12-06): the switch and Places are done; v0.5 has no Folders view in Show yet (it is in the missing pages) |
| P7 | "More <genre>" after an album's songs | done (12-06) |
| P8 | Smart playlists: rules (Added, Rating, Played, Format, Sort), a Rules page, a Smart filter, the smart tile as the cover | done (12-06). They are saved views in `/contents/cinder_views.conf`, the file v0.4's saved views use, so both builds see them. A new one gets a Name row, which live does not have |

## Checks
- **Moving code:**
  - test counts are the same before and after;
  - v0.4's golden previews are unchanged;
  - `nm` shows every `cinder_*` symbol in both libraries.
- **Stall test:** while the backend sleeps 500 ms, the UI draws 30 frames, none anywhere near the
  500 ms a wait would cost, and no call from the shell blocks for more than 1 ms. The 16 ms raster
  budget is measured on the player.
- **On a player:** `tools/devctl.sh stalls` shows nothing over 50 ms during a library reload, a
  cover fling or opening Settings.
