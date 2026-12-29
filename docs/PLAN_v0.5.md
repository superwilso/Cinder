# Cinder v0.5.0: a new app on today's shell

> **State (2026-12-23)** · In development. [Looking ahead](#looking-ahead) sets the order, [What is left](#what-is-left) tracks remaining work and the [feature map](#feature-map-every-v04-feature-and-its-v05-home) compares individual screens.

**Where it stands**

| Phase | State |
|---|---|
| P0 Foundations, P1 Look v2 core | done |
| P2 Now Playing | built, ran on a player (rows 51.64, 51.67, 51.68) |
| P3 Library, Up Next, Song info, playlists, search, lyrics | built, ran on a player (51.67). A–Z rail and scroll bar built 12-02 (51.74). List / Compact / Grid 1–5 with the Layout sheet and the Edge bar setting built 12-02 (51.78). Smart playlists built 12-06; Folders built 12-09 |
| P4 Settings, Size sheet, toolbar | built, including Updates, internet time and time zone (51.98–99) and the battery readings. Installed options design chosen, implementation open |
| P5 Every other screen | Shelf, lock, quick panel, volume, Power menu, Bluetooth, Sound built; also FM, USB-DAC, receiver and media servers. [Remaining screens and additions](#looking-ahead) |
| P6 Themes v2 | T0–T4 done (12-01 → 12-06); T5 built 12-08 (DEVICE_CHECKLIST 60); T6–T8 built 12-15 (DEVICE_CHECKLIST 66), round 2 by day (free placement, new keys, 12 themes; DEVICE_CHECKLIST 67): see [the themes site](#the-themes-site-t6t8) |
| P7 Switch-over | code, docs and build switched 12-25 in the simulator. Left: the gates in [E](#d-screen-and-player-checks-then-e-switch-over--58-days) on a player, then the release |

v0.5 is what `cinder-home/build.sh` builds. `CINDER_APP=4` builds v0.4 for a last fix release, into
`dist/v4-<channel>`. v0.5 is not released yet, and v0.4 gets fixes only.

**Size (owner 2026-11-30, after the first look on the player):** v0.4's 130 % text is v0.5's 100 %,
as the Size sheet board already said: **Big, the default, is text 130 %** (built first at about
105 %, which looked small on the player) and **Huge is 150 %**, for anyone who wants more or needs
it. Big keeps the full-width cover; Huge keeps the inset one (the full width takes too much room
there). Compact stays under Advanced. **Changed 12-01 (owner): the cover is whole by default.** At Big it
is 480 × 480 and the title (30/18 px), time bar, play row (88 px) and toolbar (76 px) give way; at
Huge it is 328, as before. Crop is the other choice under Look ▸ Cover, with the earlier layout. New boards "Size v2" on the canvas; the build follows them.
**Changed 12-13 (owner): Big matches the stock player's letters or is a little larger, and Huge is a
step up from that.** Measured on 480 × 800 captures of Walkman One, whose app has the same
text-size code and font files as stock 1.02 (it changes row heights and gaps only): rows are SST 26 px
with a 22 px second line. SST's letters are about 7 % taller than Hanken Grotesk's at the same size, so Big's
rows are 28 / 24 px (were 25 / 21) and Huge's 33 / 28 (were 29 / 24). Now Playing at Big with the whole
cover is 34 / 24 (stock: about 33 / 26, under a 400 px cover).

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
| Type | a size and weight for each role, and the font: one of the built-in ones (below), or the theme's own |
| Shape | corners, cover corners, lines |
| Parts | one variant for each: row, chosen row, chip, switch, play, button, header, return bar, toolbar, sheet, seek bar, icons |
| Sizes | every number in the screens' size tables, within its limits, for Big and for Huge |
| Layout | slots (left, top, width, height) on Now Playing, lock, Places, the return bar and list rows |
| Assets, last | a background, a cover frame, one font: 2 MB in all |

- **Theme and Palette are two choices.** A theme suggests its colours; Look ▸ Colours can put any
  palette on it. A palette chosen in v0.4 carries over.
- **Size is the listener's** (Big or Huge), never the theme's.
- **Built-in fonts (owner 12-14).** `type.font` takes `sans` and `mono` today; six more join it, so a theme
  can change its voice without shipping a file:

  | `type.font` | Face | For |
  |---|---|---|
  | `serif` | Source Serif 4 | a book or hi-fi look |
  | `slab` | Zilla Slab | labels, cassettes |
  | `round` | Nunito | soft, friendly |
  | `narrow` | Barlow Condensed | long titles at Huge |
  | `clear` | Atkinson Hyperlegible | the easiest to read |
  | `pixel` | Pixelify Sans | old players |

  All are meant to be under the SIL Open Font License; check each licence, and keep its OFL file beside it. Each is cut
  to Latin and punctuation, in the two or three weights the roles use. Only the theme in use loads its font
  (the fonts are parsed on first use). A character a face lacks draws in Cinder's sans, then the existing chain.
  Before a face goes in: every role's text fits at Big and Huge (`--check-theme`), and the memory it adds is
  measured on the player.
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
  the seek band is 44 px or more and clear; nothing to tap in the top 36 px; hostile strings fit at both
  sizes; its own colours are readable; it stays within its budget. Slots are resolved once, at load.
- **Never stuck.** A theme is on trial until Keep (it goes back by itself after 15 s, and Cinder starts
  in its own theme if a trial was still on). Power's menu has "Use Cinder's theme" while another is on.
- **Built in:** Cinder (a test proves the files draw exactly as the code does), Big Art, Paper Soft,
  Ledger, and v0.4's Nocturne, Terminal and Clock remade as files. Cassette and Winamp are theme files too, in the themes bundle (rc4).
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

This replaces the 2026-09-14 "skins only" decision in [`PLAN_skins.md`](archive/PLAN_skins.md) and
[`PLAN_now_playing_layouts.md`](archive/PLAN_now_playing_layouts.md). Two worries from those documents and
how v0.5 answers them:
- **Speed:** layouts are resolved once at load, not every frame.
- **Taps landing in the wrong place:** drawing and taps read the same rectangles.

Decided 2026-12-02 (the "Themes v2 · the full plan" board):

| Question | Decision |
|---|---|
| A theme and size (`density`) | A suggestion only. The listener's Size wins; a theme that names a size shows "Made for Huge · Use Huge" in its trial bar, and one tap switches. It never switches by itself |
| `base =` | Built as `variation.of` (12-28): any theme as the base, one level deep ([variations](STYLES.md#variations-of-a-theme-v05)). The editor still works on a whole file |
| `author`, `about`, `version` | Added in T3. The player shows author and about under the name; Flint compares `version` |
| Editor home (T6) | GitHub Pages on cinder-themes. It stands alone and also works offline; Flint carries a copy as an extra (owner 12-14: nobody has to use Flint) |
| Licence of shared themes | MIT, as the cinder-themes repo; stated on the submit form |
| Speed check | In: Now Playing and Songs cost no more than Cinder's + 10 % in `render_bench` (T4 contract) |
| Fuzzing | In: `proptest` over the parser (T3) and the slot resolver (T4); a theme can be refused, never crash |
| Not taken | Text-size floors per role; reloading themes when USB storage mode ends |
| Now Playing's switches (12-03) | Theme keys with the theme's own value; the listener's change is kept per theme in Adjust. Built 12-03 |

### The themes site (T6–T8)
Planned 2026-12-02. [cinder-themes](https://github.com/superwilso/cinder-themes) becomes a site on GitHub
Pages for themes and palettes: a gallery, an editor, and a way to submit. Cinder's own README and docs stay
on GitHub. The pages go on the design canvas for the owner's comments before they are built (drawn 12-14).

Static HTML that the repo's CI generates, as it writes `GALLERY.md` today. There is no web framework.

**Three separate things (owner 12-14).** Nothing on the site needs Flint, and Cinder needs neither:
- **Cinder** loads any theme folder in `/contents/cinder_themes`, however it got there.
- **The site** makes, checks, downloads and submits themes in a browser. A small service worker keeps it
  working offline after the first visit. Each theme's page gives the copy-by-hand steps first, Flint's after.
- **Flint** adds one-click install and carries the editor for offline use: the site's one-file editor, fetched when
  Flint's release is built. It has no editor of its own.

Colours, as on the canvas (owner 12-14: plain ones): white with black text, or dark grey at night; light grey behind
the player pictures; Cinder's orange for the main action only; red and green for the check's verdict.

| Page | What it shows |
|---|---|
| Gallery (home) | Every theme and palette: name, author, Now Playing and Songs previews, a day/night switch, "Made for Huge". Filters: themes or palettes, light or dark |
| A theme's page | Six screens at Big and Huge, by day and by night; its `theme.conf`; Download (the folder as a zip) and how to copy it over; Flint's way after that; its licence (MIT) |
| Editor | Cinder's own drawing code as WebAssembly. The keys as controls on the left, from the generated key list; a live 480×800 screen on the right; the contract's verdicts as you edit; Export the folder, or Submit it |
| Submit | The issue form: one `theme.conf` pasted in, as palettes are now. A theme with assets comes as a pull request |

**One check, the same pixels:**
- On every push, CI runs `cinder-host --check-theme` (T4), built from a pinned Cinder tag. Its speed
  check (25 % over Cinder's own; 10 % until 12-22, before cards and round covers were drawn) compares medians of seven interleaved rounds (12-15; it had refused a fine theme
  once in 12 runs). It checks each theme and renders its preview PNGs. Palettes keep the flint-core checker.
- `actions/deploy-pages` publishes the generated site.
- The editor is `cinder-ui` built for `wasm32-unknown-unknown`. Its only dependencies are embedded-graphics
  and ab_glyph, and its fonts are bundled. Tried 12-14: it builds as it is, draws Now Playing from a
  `theme.conf` in 2–5 ms, the same screens as on the player, and is 705 KB to download. A small `cinder-wasm` crate in Cinder exports one call: draw this
  screen, at this size, by day or night, with this `theme.conf`, giving RGBA pixels and the verdicts.

**Built 12-15 (one night, uncommitted until the owner commits):**
- **Cinder:** `cinder-ui/src/preview.rs` draws the six screens for any theme (the host's previews use it too);
  the long-names check moved into `cinder-ui` (`hostile.rs`); `keys.rs` lists every key; `cinder-host --site
  THEMES PALETTES OUT` writes the site's pictures, `site.json` and `keys.json` (the contract is
  `site/FORMAT.md` in cinder-themes); the speed check compares medians (round 2). `cinder-wasm` is the
  editor's module: 2.29 MB, 0.83 MB compressed (the fonts are most of it), 3–4 ms a screen, and the same pixels
  as the host for all 168 built-in pictures (`cinder-wasm/check.mjs`; one colour level apart at most).
- **Fonts:** `type.font = serif | slab | narrow | clear | round | pixel` (Source Serif 4 renamed Cinder Serif, Zilla Slab,
  Barlow Condensed, Atkinson Hyperlegible, Nunito, Pixelify Sans; Latin cuts made by `assets/fonts/make_theme_fonts.py`). A
  cargo feature (`theme-fonts`) keeps them out of v0.4. On the player they are parts (the installer's "Fonts for themes",
  on by default); without them a theme draws Sans and its page says so. Each is read in place a glyph at a time
  (like Sony's fonts, `ab_glyph`), so a face in use costs its drawn glyphs, not a parsed font (a parsed one was
  1.5-2.3 MB), and the lock lays the artist under the title's measured height, so all six fit the hostile names.
- **A theme's own files:** `picture.frame = <file>.png` (a square, at most 480, drawn over the cover) and
  `type.font.file = <file>.ttf`; 4 MB a folder, 1 MB a file, plain names. **`picture.background` is built
  but switched off** (`BACKGROUNDS` in `look/files.rs`): a full-screen picture made a frame 64 % slower at
  best against the 10 % budget, so the player refuses the key as "not supported yet".
- **The site** (cinder-themes `site/`): plain Python builds it, no packages; gallery, a page per theme and
  palette, the editor at `make/`, the share page, a service worker, the issue form and `accept.yml` for
  themes, `site.yml` for Pages. `cinder.ref` names the Cinder version it builds (`main` until v0.5's tag).
  The editor is also one file, `cinder-theme-editor.html`, that works with no internet.
- **Flint:** a Themes button beside Shared palettes: the list, Install (never over a folder you have),
  the site, and the editor (the one file inside a release build, the web page otherwise). `flint themes`
  does the same from the command line.

**Built 12-15 by day (round 2, the owner's "almost anything"):**
- **Refused or warned.** The contract (`contract.rs`, `contract/warn.rs`) refuses only what cannot be drawn
  or loaded: a part off the panel, a size the code cannot draw, bad syntax, keys or files, and more than 10 %
  slower than Cinder. Everything else is a warning: parts that overlap, a target under 56 px, a deleted
  part, text that is cut, and a Now Playing with no way to Places or Settings (Hold Power ▸ Use Cinder's
  theme always leads out). Warnings reach `--check-theme`, `site.json`, the wasm verdict and `verdicts.tsv`.
- **Any part can go.** Every Now Playing part, each of the five transport buttons and each lock part can be
  `none` (`np5/none.rs`); parts go anywhere, and a tap goes to the part drawn last.
- **New keys:** `layout.<size>.transport = column x,y`; `day|night.bg.to` (a fade) and `.bg.split` (two
  colours); `shape.cover = circle`; `colour.<title|artist|rail|transport|toolbar|times>`;
  `type.<title|artist|times|toolbar>.font|size` (the title 12–72 px); `picture.sticker.1-4 = f.png @ x,y`
  (192 px, panel places); `picture.icon.<play|pause|next|prev|shuffle|repeat>` (96 px).
- **Speed.** The round cover, the frame, the stickers and Big Art's veil are one picture made once per song,
  size and look and copied each frame (`np5/paint.rs`; four kept, freed when the theme changes), so the
  frame themes went from −13…+21 % to −7…+3 %. `--check-theme` compares medians of seven rounds, so the
  verdict no longer changes from run to run.
- **Fonts free.** A theme font is read in place a glyph at a time and its glyphs are dropped when the theme
  changes (retested in 67.2 on 12-15).
- **The editor:** click a part, Delete it or Add it back, drag it anywhere, arrow keys 2 px; yellow
  outlines for warnings, red for a refusal; "Make the title narrower".
- **12 shared themes** in cinder-themes, each made to use the new keys: bare, big-buttons, dusk, magazine,
  neon, pixel, poster, receipt, sidebar, stickers, two-tone, vinyl. All tried on a player at Huge by day (67.1).

**Built 12-20 (editor v3):**
- **Parts on all six screens.** `cinder-ui/src/spots5.rs` says where each part is, from the functions that draw and
  take taps. `free` parts drag (Now Playing, the lock), `words` parts have choices (the return bar, rows, tiles),
  `style` parts open their key's control. Rows and tiles do not drag: the player only has choices for them.
- **A theme's own files in the editor.** The module takes pictures and fonts as bytes (`file`, `unfile`) and checks them with
  the player's own rules (`look/files.rs`, `attach_held`); PNGs go through the player's decoder
  (`cinder-core/src/png_rgba.rs`). The page keeps them in IndexedDB, and opens and downloads zips.
- **Size:** 2.68 MB, 1.16 MB compressed (1.08 before it). `cinder-wasm/check.mjs` now compares the shared themes too,
  with their files attached.

**Order (11 days):**
1. The site's skeleton (with the service worker) and the gallery from CI; the theme issue form; `accept.yml` for themes. 2 days.
2. The editor, with the built-in fonts in its type control. 4 days, and 1 for the six fonts.
3. Flint's Shared themes (as Shared palettes: `themes/index.txt`, installed to
   `/contents/cinder_themes/<id>/`), and a built copy of the site bundled in Flint. 2 days.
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

## Looking ahead

The next milestone combines the remaining P5 screens with three new ways to listen and a choice
of where linked songs stay together. Keep the current shell and the v0.4 recovery path. Work through
A–E in order, revisiting the estimate after the first six sessions. Allow **32–51 engineering days**
before extra time waiting for hardware or a release soak. These are estimates, with the largest
uncertainty in offline music analysis. [Completed steps](archive/PLAN_v0.5_done_steps.md) cover
the earlier layout and theme work.

**Audit baseline, 15 December.** Cinder `317ff80`, Flint `4e40990` and cinder-themes `b6be778`.
The player, installer, rescue and Flint suites passed before these changes. The host matched 498
v0.4 and 1,904 v0.5 reference images. All 12 shared themes passed the checker, with layout warnings
below. Two checks exposed gaps that the ordinary test runs missed.

- On a saved library the real-UI simulator passed 5/5 on v0.4 and 2/5 on v0.5. Welcome intercepted
  playback taps, USB now defaults to Ask and a disconnected Bluetooth row still requested another
  disconnect. Session 1 separated first start from resume, exercised all three cable choices and
  fixed the stale row. [Harness instructions](../cinder-home/harness/README.md#the-real-ui).
  Including Next before Play, **6/6 and 9/9** passed with no skips. A simulator cannot confirm
  actual radio or drive behaviour.
- `bash tools/check_contracts.sh` found different default faint colours in Cinder and Flint
  (`murk.palette` day contrast 4.66 vs 2.86). **Fixed 12-15:** Flint and the themes template now
  use Cinder's colours; the check reports the contracts identical.

### A. Protect existing libraries and playback · 4–6 days

| Session | Work and exit test |
|---|---|
| 1 · Simulator | **Done 12-15.** Keep a first start, the six common scenarios and both additional USB paths green. |
| 2 · Persistence | **Built 12-15; a restart checked on the player (DEVICE_CHECKLIST 68.1).** Settings read `/contents/cinder_settings.conf` and fall back to the `/data/cinder` mirror (shared in `cinder-core`); v0.5's choices stay in `cinder_v5.conf`. Queue, position and Shelf are written atomically off the UI thread, and a file is marked saved only when its write succeeded. Left: upgrade and rollback on a player. |
| 3 · Playback | **Built 12-15, checked on the player (68.2–68.4):** a pause just after a skip shows the new song's time, rapid skips land right, Next before the first Play starts the next song, and a tapped lyric seeks to its line. Left: rapid skips, sleep and USB on the dev player worker, then 65.23 for an evening before changing its default. |
| 4 · Hardware | Recheck receiver recovery (#64, §§63–64 and 65.21), Bluetooth reconnect, cast stopping remotely, and USB §§57, 59.4. Record actual results in the [device checklist](DEVICE_CHECKLIST.md). |
| 5 · Themes | Palettes agree (12-15). Magazine's night title and Sidebar's cover were fixed 12-15. The gallery now uses each theme’s starting cover, toolbar and count. Theme trials switch toolbars immediately (host checked 12-15). Left on the player are Bare and Poster hearts, Sidebar long albums, Terminal Huge, Receipt and the 12 lock screens (67.1, 67.9–67.10). Sidebar's single remaining-time readout is intentional. |
| 6 · Automation | **Done 12-15.** A generated three-song library (SD and internal) runs the mapped scenarios on both versions in CI, which fails on a skipped or missing case. |

**12-15 host follow-up.** Restoring over a loaded queue now refreshes the song and clock before
Play. Settings ▸ Library has Swipe a row and Moving bars (six frames per second by default).
Night queue rows support left swipe and Undo. Music pins open the item sheet on hold. Toasts
sit above the bar. [68.6](DEVICE_CHECKLIST.md) passed after the paused service's old time was also
excluded from the UI. Finish the open checks in §69. On the same album row, short samples used
12.3% of one core with motion and 3.4% off. Check frame timing and battery separately.

**12-16 overnight.** Two jack underruns coincided with idle Wi-Fi shutdown. Compare normal
shutdown, Wi-Fi already off and the dev-only deferral in [§70](DEVICE_CHECKLIST.md) before
changing automatic sleep. Separately, repeat 65.23 with and without the visualiser. One Next
press coincided with a 621 ms loop, including 573 ms around the visualiser check. The v0.5
dev shell now defers analyzer changes while the player worker is busy with the screen on.
It checks again when the worker finishes and logs the duration of slow transitions. Verify
on the player before changing the worker default.

**12-17 repeat.** Four further wired windows on USB power logged no underrun, including
two normal Wi-Fi shutdowns. Deferral released on pause. Keep the existing policy until
the longer comparison and battery checks in §70 are complete.

**12-22 persistence follow-up.** Up Next, the play position and lists on the Shelf keep v0.4's
numeric lines. A `#files=` comment pairs song numbers with 64-bit keys derived from file paths.
At startup v0.5 resolves each key against the current library. A missing or ambiguous file
cannot pass its position to a different song. v0.4 skips comments. A list saved by an older
build still needs its original song numbers until v0.5 first saves it. Replacing the contents
of a file at the same path is indistinguishable from keeping that song.

Host checks cover a missing card, a rebuilt database, repeated songs and a position saved
separately. The v0.4 reader restored a v0.5 queue and position with unchanged song numbers.
Check [72.37–38](DEVICE_CHECKLIST.md) on the player, including the cost of saving a
full-library queue. The upgrade and rollback rehearsal is still open.

### B. Finish the existing screens · 9–14 days

**Session 7, 12-16.** The AirPlay switch, status, sender metadata, artwork, clock and title
return are built. Check them with an iPhone ([71.5](DEVICE_CHECKLIST.md)). While receiving,
verify that playback controls leave the paused local queue and position intact. Finish checking
USB-DAC, internet radio and server folder returns (65.22). FM and receiver returns passed.

**Phone remote, expanded 12-20 (session 7).** Places ▸ Wi-Fi ▸ Phone reuses the
existing switch and paired browsers. The server and button queue are now in `cinder-core`.
v0.4 supplies its full page. v0.5 supplies a playback page with title, artist, time, previous,
play/pause, next and volume. Its listener binds to the connected Wi-Fi address. The backend
opens and stops it, changes codes and forgets phones. Button presses take the shell's
normal input path. Test the real device and browser against [71.6](DEVICE_CHECKLIST.md).

A paired v0.5 browser shows cached art and can like the current song. Browse artists,
albums and songs or search by name. Songs load 100 at a time. Pick one to play now,
play next or add to the end. Up Next shows up to three previous entries, the current
song and 199 more. Tap a song to jump to its existing queue position.

The HTTP worker reads snapshots. Each edit is checked on arrival and again when the
shell takes it through the normal queue or Like path. A new listener or library
invalidates old selections. Likes and jumps also require a matching queue and playing
song. Library edits are unavailable during external playback, including AirPlay.
The shared listener's uploads reach v0.5 since 12-20 and account linking since 12-23 (see below).
Loopback browser tests passed. Check [71.6a](DEVICE_CHECKLIST.md) on hardware next.

**Phone uploads, built 12-20.** The phone page has an Add music tab. Uploads use the one shared
path in `cinder-core` (`remote/upload.rs`): paired browsers only, music names only, one folder,
2 GB, a part file renamed in only when whole. They count toward the shell's single rescan with
Delete music. USB storage excludes them: the screen sets a flag as it opens, uploads are refused
(423, shown on the page) and a running upload is stopped and its part file deleted before the
shell unmounts. Stopping beats waiting because a slow phone would hold the computer, and a
half-written file on a drive the computer reads cannot be taken back. Host tests cover both
orders. Check [71.6b](DEVICE_CHECKLIST.md).

**Phone account linking, built 12-23.** The page's More tab holds Add music and Accounts. Both
versions share one path in `cinder-core` (`remote/account.rs`): paired browsers only, and refused
(423) while a computer has the drive, so a linked account never looks unlinked. Check
[72.61](DEVICE_CHECKLIST.md).

Include Share the drive (WebDAV for internal storage and the card) and Play to this player
(inbound UPnP/DLNA) in the Wi-Fi options review. v0.4 offers both.
v0.5 reports casting and Phone remote in `cinder_wifi_serving`. Check idle timers while serving
and after a disconnect. Verify that network transfers and USB storage cannot write together.
Uploads and deletions share the shell’s rescan notification. Test both together. Follow with
art, lyrics and source details.

**Send plays, built 12-17.** Places ▸ Wi-Fi ▸ Options uses the existing `wifi_lb` switch.
It defaults off and honours a saved v0.4 choice. Options opens even with Wi-Fi off so
the listener can opt out before joining. While connected, switching it on asks the
Wi-Fi worker to send immediately. Joining and the 15-minute poll also check for new plays.
ListenBrainz and Last.fm use their existing account files and independent progress marks.
Local logging continues with the switch off. Test real account delivery in 71.7. Accounts
are linked from the phone page.

Finish the library interactions, Preview and the remaining Sound, Look and System rows
[listed below](#what-is-left). Compare every installed option with the feature map. Exercise the
disabled, offline and empty cases. Every call needed by a release feature must have a working
implementation or a documented reason why the control is unavailable.

#### Automatic library care while charging

**First Wi-Fi expansion after parity, chosen 12-16.** Proposed behaviour and test order follow.
Estimate separately from the original B budget.

1. Start with a read-only summary of missing album covers, artist photos, lyrics and listens
   waiting to sync. List the services each task contacts. Keep covers, portraits, lyrics and history separate
   and opt-in. Use only configured scrobbling accounts. Never upload the listening journal.
2. Reuse the existing MusicBrainz and Cover Art Archive, LRCLIB, ListenBrainz and Last.fm
   paths in `cinder-core/src/net.rs`. Start when external power and a known Wi-Fi connection
   are available and playback is idle. Respect manual Wi-Fi Off. Stop before USB storage,
   a library scan or a competing sync, and on unplug or playback. Release the radio when done.
3. Check embedded and neighbouring files before lookup and again before writing. Preserve
   local edits, skip uncertain matches, deduplicate per album and bound retries. Use temporary
   files and publish only complete results without replacing user files. Keep separate upload
   checkpoints for each service. Show counts for completed, skipped and retryable items.
4. Test a small fixture first. Include a hand-edited lyric, an existing cover, a duplicate album,
   a wrong match, a dropped connection, unplug, playback, full disk and restart. Repeat the run
   to check for duplicate uploads and unnecessary requests. Measure battery and wired audio
   continuity before expanding the trial.

#### Artist photos and removal

**Decision 12-16.** Remove only Cinder downloads. Personal photos can be hidden. Both
choices persist until the listener explicitly restores them.

- Restore v0.4’s JPG and PNG support in the Artists list, grid and artist page. Honour the
  existing escaped names and folder order from `cinder-ffi/src/artist_photos.rs`, including
  `cinder_artists` on both drives and `ARTIST-PHOTOS` on internal storage. Personal images
  take priority over downloads. Use the existing album artwork when a portrait is absent.
- Offer artist photos separately in charging-time care. Fetch only missing portraits from
  an approved source. Require a reliable identity match, skip ambiguous names and preserve
  source, credit and licence. Keep originals and thumbnails in a managed cache away from
  user folders. Avoid reading or decoding from the render thread.
- In artist actions, show the origin and **Hide photo** for a personal image or **Remove
  download** for a managed one. Save the suppression first, then remove only the recorded,
  unchanged managed file and derived thumbnails. A file changed by the user is personal.
  Never delete by artist name, follow a link outside the cache or remove an album cover.
- A suppressed artist always falls back to album art. Persist by stable identity across
  rescans, reboots, drive changes, cache clearing and sync. Recheck before publishing any
  in-flight download. **Restore photo** unhides a personal image immediately or allows the
  next eligible fetch. Enabling the setting again does not clear suppressions.
- In **Manage artist photos**, show downloaded count and space, hidden and removed entries,
  per-artist restore and confirmed **Remove all downloads** with the same suppression rules.
  Test conflicting sources, two artists with the same name, a replaced file, offline restore,
  interrupted cleanup, a returning SD card and unchanged hashes of all personal files.

### C. New listening features · 14–23 days

**Linked songs and Play for… · 4–6 days.** Start with the bracket gesture from the 7 December
prototype (session 8). Hold a song and choose *Keep with next*, or tap the join in the playlist
editor. Offer *This playlist* or *Everywhere* there, and the current album or artist versus
*Everywhere* in those lists. Show the scope when unlinking. Draw brackets in context and in Up Next.
Retain `#CINDER-GLUE` for playlist occurrences, including duplicates. Store broader links separately
by stable identity. Reject cycles and conflicting neighbours. Feed resolved runs into `deal_glued`
for every shuffle mode. Test reorder, deletion, relaunch, rescan and rollback.
*First piece built 12-20:* hold-a-song sheet row with scope choice, `glue.rs` (joins by path in `glue5.conf`),
runs fed to `deal_glued` in every mode, brackets in Up Next and on pages, tests for each case above.
Left: the join tap and hint in the playlist editor, brackets in the Library song list and search.

Open *Play for…* from Places or a collection (session 9). Pick 15, 30, 60 minutes or a custom
duration and choose the current collection, library, forgotten or unplayed music, or a mood when
available. Fit whole songs and whole linked runs under the limit, up to 512 tracks. Exclude books
and unknown lengths. Show the actual total. When every song is longer than the time, show the
closest list and say so. Preview the list,
regenerate or save it without disturbing playback. Park the current queue on the Shelf before
starting the new one. Test exact fits, a single oversized run, cancellation and restoration.
*Built 12-21* (`play_for.rs`, `ui/play_for_ui.rs`, `playfor5.rs`). The From row can use a playing mood, and *Mood* under it opens the six in a sheet (12-23).

**Listening journal · 3–5 days.** An optional, local history, off by default (session 10).
Count actual listens and time once, excluding Preview and duplicate playback events. Group sessions
after 30 minutes of inactivity. Keep at most 10,000 events with 64-bit timestamps. Offer the last
7 days, 30 days or all retained history, top artists and albums, and reopen a session as a playlist.
Pause recording and clear history independently of play totals and the scrobble log. Test clock
changes, long pauses, deleted tracks, restarts and the retention limit. No uploads.

**Offline moods and similar songs · 7–12 days.** Selected for the first PC trial on 12-16
(session 11). Test six fixed presets and recommendations from a starting song first.
Benchmark [Vibe-Embed](https://huggingface.co/Divi19/vibe-embed) against hand-labelled examples
and [existing SensMe channels](PLAN_sensme_sync.md). Try precomputed mood vectors with the matching
small audio encoder. Measure agreement, CPU time per album, RAM and download size, and review
redistribution terms before choosing a model. Start with Calm, Focus, Uplifting, Energetic,
Melancholy and Dance. Cache by content and model version. Write a compact versioned sidecar
for offline channels and nearest songs, leaving music files unchanged. The same optional Flint
job should work in the GUI and CLI on Windows, macOS and Linux. Keep legacy SensMe tags and
chorus data readable. If analysis is absent, stale or invalid, ordinary playback still works.

**Feasibility check, 12-16.** The quantised Vibe-Embed v1.2 audio model ran locally on two
CPU threads. Decoding and embedding 96 tracks by different artists took 150 seconds for 6.1 hours
of audio. For each track, compare the five closest of the other 95. The full vectors matched
at least one of the eight SensMe mood channels in 50.6% of these pairs, against 28.5% of all
pairs. Keeping 128 values per song as signed bytes retained 96.5% of the full vectors’ top-five
picks. A 5,000-track library needs about 625 KiB for those vectors before identifiers and
headers. This checks storage and similarity. Blind listening and labelled mood, genre and
language tests are still needed before picking a model. No model ships with this build.

**Listening pilot, 12-16.** Each preset averages three text embeddings, then normalises the
result. Only the authoring step uses the text encoder. Rank each mood independently by cosine
with the full audio embedding. Assigning just one mood put 44 of 96 songs in Melancholy.
Independent top tens cover 46 different songs. The compact file kept all 60 mood picks and
463 of 480 neighbour picks from full precision. That measures compression, not listening quality.
The first listening pilot compared 18 mood pairs and six similar-song pairs against middle-ranked
songs with a “neither” choice. Keep the six presets for further trials. The larger 288-track
test kept 1,368 of 1,440 neighbour picks. Check whether a short list offers a useful choice when
the closest match falls short. Test on other libraries before integrating the optional analysis in Flint.

**Flint prototype, 12-20.** The opt-in CLI pilot reads a folder or a list of FLAC and
MP3 files, caches one full vector per audio key and revision and publishes the index
atomically. The encoder and presets stay separate. On a 384-recording sample, a
fresh encode reproduced the 288 earlier rows byte for byte. The compact index kept
60/60 top-ten mood picks and 1,828/1,920 top-five neighbours compared with full
precision. The follow-up compared mood ranks 6–10 with middle picks and similar-song
ranks 1–3 with 4–10. Keep six overlapping presets. Try five suggestions immediately
visible and five more by scrolling from Song info ▸ Similar Songs. The desktop concept
uses this arrangement. Test Melancholy again with new examples, repeated artists
and more libraries before considering any change to ranking. No score cutoff.

**First integrated build, 12-21.** Flint analyses audio on the computer. Its CLI and
Moods controls preview six ranked lists, find neighbours and check a transfer before sending
it. The model and presets remain separate evaluation assets. Distribution review is open.

On Cinder, open Places ▸ Moods, or hold Library Shuffle and choose Mood for one shuffle
within the current selection. The six lists overlap. Each takes the best 10% of distinct
playable recordings, rounded down, with at least ten when available and no upper cap.
The quick action intersects that ranking with the current view. Song info ▸ Similar songs
shows up to ten other recordings. Play, Shuffle, add to Up Next or Save an ordinary playlist.
Settings ▸ Moods shows coverage and controls visibility and tap behaviour. A playing mood
also appears in Play for… ▸ From, where *Mood* opens all six in a sheet (12-23). Song Radio follows the first listening trial.

Flint matches recording keys on the mounted drives. Converted copies need a verified
source and output pair unless directly analysed. The internal `cinder_moods` directory
contains two index and map pairs. Flint verifies both files in the inactive slot before
replacing `current`. Each UTF-8 map binds the index and map body by Adler-32 and records
a card identifier, recording keys, volume numbers, file sizes and relative MUSIC paths.
Cinder loads this on a worker, checks the mounted card marker, resolves current playable
paths and prefers internal copies. It tries the previous pair on corruption. Resend after
moving or replacing music. The player cannot detect a same-size replacement at the same
path. Device checks 72.29–72.30 remain open.

**Experimental index.** From `player/`, run
`cargo run -p cinder-core --example mood_review -- FILE` on a small sample to print all six
top tens and five neighbours per song. Append `--more` for ten neighbours. The example queries every seed, so its cost grows
quadratically. Cinder uses the companion map to find each recording.

- The 24-byte header holds `CMOOD001`, `VE12P001`, a little-endian u32 count and a
  little-endian u32 Adler-32 of all rows. Change the second identifier with the encoder,
  preprocessing or presets. Limit the pilot to 32,768 rows (under 5 MiB).
- Sort by the first 16 bytes of SHA-256 over the UTF-8 Flint content key. Store that key
  prefix once per recording, followed by six little-endian signed 16-bit cosine scores
  (round after scaling by 32,767) in the order above. Append the first 128 audio values
  divided by their maximum absolute value, scaled by 127 and rounded to signed bytes.
  This uses 156 bytes per row, about 762 KiB for 5,000 songs including the header.
- The reader rejects unknown revisions, bad checksums, invalid ranges and duplicate keys.
  Filter absent recordings before ranking. Break ties by key. Similar songs use cosine
  on the signed bytes and exclude the seed. Repeat the host checks for interrupted transfers,
  card changes and rebuilt player databases on hardware.

### D. Screen and player checks, then E. switch-over · 5–8 days

**D · P5 and P6.** Draw each new screen in PlayIt before building it. Compare v0.4 where applicable,
the prototype, v0.5 and finally the 480 × 800 player. Check Big and Huge, day and night, long and
translated labels, CJK, missing art, empty libraries, back navigation and live touches. The release
gate includes all 12 themes within the 10% speed allowance, UI handoffs within 1 ms, 16 ms raster
and at most 8 MB extra memory against the baseline. Check audio continuity, suspend and battery
on the device. Record any agreed exception beside the check it changes.

**E · P7.** Rehearse upgrade, interruption, rollback and recovery on a populated player. Compare
settings, playlists, Shelf, resume and library before and after. Keep the dev escape route through
RC testing. Once the gates pass, update the default build, installer, release script, changelog and
help together. Keep v0.4 on fixes and v0.5 private until P7.

**Settings from a computer (#66), built 12-20.** `cinder-ui/src/settings_keys.rs` is the one list of settings for both
versions; `cinder-host --site` writes it as `settings.json` for the page on the themes site. Tests hold it to the
player's own Settings pages (`settings_list.rs`) and to v0.4's file (`settings_example.rs`): a new setting goes in that
list too. v0.5 takes the files again when USB storage ends (`reread.rs`), except the volume, shuffle, repeat, line out
and the Bluetooth radio. Device rows 72.5 and 72.6.

After v0.5, consider podcasts, Subsonic, deeper Bluetooth changes,
additional player models and power work. Evaluate each against offline usefulness, memory, battery
and recovery cost before scheduling it.

## What is left
On 12-22, `cinder-app5` has **9** stubbed shell calls, down from 31 on 12-20, 41 before AirPlay
and 128 on 12-02. Preview's 19 calls and the Bluetooth debug log's two were built 12-21. The old
SensMe channels switch (`cinder_set_sensme_enabled`) stays a stub on purpose: Moods replaces it. Use `python3 tools/gen_app5_stubs.py --check` to
verify the generated list in `player/cinder-app5/src/stubs.rs`. Count screens and device
checks separately from shell calls.

| Area | Missing in v0.5 |
|---|---|
| First start and Help | rows 59.1–3 and 59.5 passed. Finish the cable-out check for the charging sign (#71, 59.4) |
| Sizes | the choice sheets grow at Huge since 12-21; check them on the player. Also check theme adjustments. Skins and tapes come after v0.5.0 |
| Now Playing | nothing left: the DLNA title was built 12-21 with Play to this player (`play_to.rs`, `live.rs`). AirPlay (sender's song, cover, clock) was built 12-16 (`airplay.rs`, checklist 71.5). FM, USB-DAC, internet radio and speakers were built 12-13. The visualiser was built 12-08 |
| Wi-Fi | nothing left to build. Accounts from the phone page were built 12-23 (72.61); linking a real account is untested. Fetch missing lyrics and album art were built 12-21 (72.23). Share the drive and Play to this player were built 12-21 (DEVICE_CHECKLIST 72.11, 72.14); phone uploads 12-20 (71.6b). Phone library, queue and likes are built (71.6a). Send plays is built (71.7). Internet time, time zone and Updates are built (51.98–99); the AirPlay switch, status and phone playback controls 12-16. Networks (join, forget, Join at start) were built 12-08, internet radio and speakers 12-13 (DEVICE_CHECKLIST 65.17 to 65.20), media servers 12-14 (49.10 to 49.16) |
| FM, USB-DAC, BT receiver | hand tests. Line out was built 12-07, FM and USB-DAC 12-09, the receiver 12-14 |
| Sound | nothing left: Remember for this song was built 12-21 (72.16). Presets, Compare, fine volume, DAC EQ, volume curve, headphone EQ, crossfeed, noise cancelling and Soundscapes were built 12-13 (DEVICE_CHECKLIST 65) |
| Device | Installed options: every option changeable on the player, installed over Wi-Fi with the update download (owner's choice 12-21; comes after v0.5.0, decided 12-23). The Bluetooth debug log and the Base row were built 12-21; the battery readings were already there. Device, Storage, the clock, the alarm, Language, Reset and boot to stock are built (12-02 to 12-08) |
| Library | audiobook Speed and Moods need player tests; the journal comes after v0.5.0. Moods also needs a Flint release that makes the index without Python. Built 12-21: Play for… (72.27), Preview (72.13), your own artist photos (72.17), the editor join tap and Library list brackets (72.18), CUE tracks (72.19), a picture as a playlist cover (72.20), likes import (72.21); legacy SensMe is dropped for Moods. Shuffle by and Delete music were built 12-07 and 12-08, Folders and Audiobooks 12-09 |
| Gestures | Test the new gestures on the player (DEVICE_CHECKLIST 69). Holds on whole items, Shelf music pins, Shuffle and a page's "+", night row removal, the live row slide, swipe choices and the A–Z letter popup were built 12-15. Tap a timed lyric to seek was built 12-15 |

## Phases
Each phase ends with `tools/ci_checks.sh` green and v0.4's behaviour unchanged.

| Phase | Delivers |
|---|---|
| P0 Foundations | `cinder-core` with the services that have no UI ties moved out unchanged. `cinder-app5` exporting all of `cinder.h`, with the command/snapshot/UI-thread core and a stall test. A build switch (`CINDER_APP=5`, dev channel only). The shell harness run against it. |
| P1 Look v2 core | Tokens (shape and density added), component variants, the Cinder theme as files, the checker, `cinder-host --v5` previews. |
| P2 Now Playing | Big and Huge sizes. A toolbar you choose, icons alone since 12-13 (default: Library, Up Next, Bluetooth, Places). Tap the title for this song's actions. The Places sheet and the return bar. First run on a player. |
| P3 Library, Up Next, Song info | A header with the view picker, one Shuffle / Sort / Filter bar, grid and list, search, Up Next. A Song info page for any song, opened from a row's actions or from the title. |
| P4 Settings | Eight groups and the Size sheet, with every settings page reviewed. |
| P5 Every other screen | Each screen analysed, redesigned and built, ticked against [`STATUS.md`](../cinder-home/STATUS.md) so no feature is lost: the [feature map](#feature-map-every-v04-feature-and-its-v05-home) is the list. |
| P6 Open themes | Steps T0 to T8 under [Themes v2](#themes-v2). T0 to T3 come before any more screens: [looking ahead](#looking-ahead). |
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
- The return bar is 72 px and shows the artist. Settings pages use that space for their rows (12-16).
- **Library header (12-16, owner pick):** two rows of chips: Sort, Filter, layout and Search share the top row,
  a full-width Shuffle with the view's count spans the one under it (`lib5.rs`; Big 148 px, Huge 164 px).
- **Added 12-13 (owner, canvas):** the Library's chips and the return bar leave as a list scrolls down
  and come back as it scrolls up; the A–Z rail shows only around a scroll (1.5 s, fading in and out), over the rows
  (`hide5.rs`). They slide with the finger, settle to the nearer side, and are always there at the
  list's top and foot, so no band is ever empty. Up Next (rows are dragged there), Lyrics (it scrolls
  by itself) and Search keep their bar.
- **Added 12-13 (owner, canvas):** one icon beside the battery for Bluetooth, Wi-Fi and loading
  (`chrome::link`): bright is linked, faint is on, the ring is v0.4's busy rule (library, Bluetooth
  search and connect, Wi-Fi, FM scan). The bar has no NIGHT, and the sleep timer is a moon and the
  time left, so the format badge always fits. In the Quick panel a name opens its page and the switch
  switches (`set5::Kind::Door`).
- Options in a row stretch to the full width.
- Detail actions fill a 72 px row below the cover (12-16), 56 px on the info pages, which are for
  their facts (12-21). Play and Shuffle share the widest
  spaces, with 88 px for the queue button. Album pages use the fading Library scroll bar when
  their content overflows. Numbered songs take 64 px rows at Big. Player checks are in §71.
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
row, the gestures and the opt-ins. `tools/featuremap_board.py` draws it as the canvas's Feature map board;
rerun it after editing this section.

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

The 8 December prototype added Updates, charging, empty states, Wi-Fi failures, the keyboard,
pairing codes, live sources, Preview controls, station search, server folders, playlist covers and
CUE rows. Design coverage and implementation are tracked separately below.

### Getting around
| v0.4 | v0.5 home | Live player | v0.5 built | Decision |
|---|---|---|---|---|
| Menu screen (12 rows) | Places sheet: 6 tiles + a list | same (tiles scroll when they do not fit) | done; look differs (B3 Places) | merge: every Menu row is a tile or a list row |
| Menu ▸ Start on (Library, Now Playing, Menu, Last screen) | Settings ▸ Buttons and gestures ▸ Start on | same | done | keep; "Menu" becomes "Places" |
| Settings ▸ Menu icons (opt-in) | none | cut | — | cut: Places always draws icons |
| Status bar (clock, format badge, battery, busy ring) | Now Playing and the lock screen. Elsewhere clock and battery sit beside the title; Look ▸ Top bar (off) puts the bar back everywhere but the lock screen, with Places (☰) and the Shelf (bookmark); built 12-02 (`v5_top_bar`, the Library table's `library_bar` copy) | clock + battery number beside the title, no battery icon; a bolt before the number on a cable (#71, 12-08); lock hides the clock | partial: G1 | keep (owner 12-01) |
| Tap the clock: Now Playing | same | same | done | keep |
| Swipe in from the left edge: back | same. Back is always the step before: it reopens the sheet a page came from, keeps the list's place, and from Now Playing (reached by the clock or the return bar) goes back to the screen left | same | done | keep, grown (owner 12-01) |
| Swipe up: Shelf (pins, "this place") | Shelf: Carry on (the last three Up Nexts, with their place), six pins of anything, Pin this | same | done for what v0.5 has | keep, grown (owner 12-01): a music pin opens its page, v0.4's pins carry over. **Built** for every page with something to come back to (12-22): a folder, a book, moods, Play for…, FM, USB-DAC, receiver, Wi-Fi pages and all of Settings. A single station is still open |
| Pull down: quick panel (brightness, night, sleep, Bluetooth, Wi-Fi) (opt-in) | same | same | done; look differs (B3) | keep, on by default in v0.5 (owner 11-30); the switch stays |
| One-tap return to Now Playing (Now Playing bar) | Return bar on every screen | same | done | keep |
| Lock screen (a real keylock) | Lock | same | done; look differs (B3) | keep |
| First-run onboarding | Onboarding | Welcome page | built 12-08 (one page, shown once: `v5_intro`) | keep |
| Help & controls | Places list ▸ Help | same | built 12-08 | keep |
| USB storage mode (modal) | same, plus Storage ▸ When a cable is in (Ask, USB storage, Charge only) | same | all three choices tested in the simulator. Player rows 57.1–57.4 remain | keep |
| Keyboard (search, rename, Wi-Fi password) | same | on-screen keyboard | done (12-08: the Wi-Fi password, with a note under the title) | keep |
| Volume HUD (Full, Minimal) | same; the theme's own style (Cinder: Minimal), changed in Adjust | 438×64 readout, bar 8, number 20 bold | done (12-06) | keep |
| Side keys, Power, Hold | shell, unchanged | — | done (shell) | keep |

### Now Playing
| v0.4 | v0.5 home | Live player | v0.5 built | Decision |
|---|---|---|---|---|
| Transport, drag-to-seek, shuffle, repeat, like | Now Playing | same | done | keep |
| Pager: cover, spectrum, level, and its dots | Tap the cover to swap cover and visualiser; swipe it for the next style; hold it to choose | tap the cover to swap; a fading label | built 12-08 with the visualiser | merge: all 13 styles, the level page is the Meters style, and a label that fades replaces the dots (owner comment 11-30; the gestures are a proposal) |
| Toolbar button (Bluetooth, Sound, EQ, Menu) | Toolbar of 4 you choose (default Library, Up Next, Bluetooth, Places) | same; icons ~2 px, labels ink 600 | done (12-06) | merge |
| Track number "3 / 12" (opt-in) | Look ▸ Theme ▸ Adjust; drawn between the times (12-03) | shown, does nothing yet (owner 12-03) | done | keep |
| Cover tint (opt-in) | Look ▸ Theme ▸ Adjust; Now Playing only, status bar included, as v0.4 (12-03) | same | done | keep |
| Lyrics on Now Playing (opt-in) | Look ▸ Theme ▸ Adjust ▸ Lyrics line: the line being sung across the cover's foot; at Night with the small cover, above the next songs (one fits at Huge) (12-03); also in the song sheet | same | done (12-03) | keep |
| Big cover at night (#60), big cover in Nocturne (#63) | Look ▸ Theme ▸ Adjust: Cover Whole or Crop, Big cover at night, per theme (12-03) | same | done | keep (owner 12-01) |
| Back arrow on Now Playing (opt-in) | Buttons and gestures | same | done | a part a theme can place (`layout.<size>.back`), owner 12-26 |
| Swipe up / swipe down destinations | Buttons and gestures | same | done (12-07) | keep |
| Styles: Cinder, Nocturne, Terminal, Cassette, Clock, Winamp, Data | Look ▸ Theme | themes | done (themes) | merge: themes. Nocturne, Terminal and Clock become theme files; Cassette and Winamp are theme files with pictures of their own (owner 12-26) |
| Winamp skins, cassette tapes | Look ▸ Theme, under the list while one is on | Skins and Tapes pages | done | as themes in the bundle, which can wear your own skin or tape (owner 12-26) |
| Visualiser (13 styles, cover veil, analyser settings) | hold the cover to choose; the analyser under Look ▸ Visualiser | Visualiser page | built 12-08 (not yet on a player) | keep |
| Title tap | Song sheet: lyrics, song info, go to album/artist, add to playlist, sleep, output. Live titles return to the source or server folder | same | built for local songs, FM, USB-DAC, internet radio, receiver, server songs and AirPlay. Player checks in 65.22 and 71.5 | keep (new) |

### Library
| v0.4 | v0.5 home | Live player | v0.5 built | Decision |
|---|---|---|---|---|
| Tabs: Songs, Albums, Artists, Playlists | View picker in the header | same | done | keep |
| Folders (Menu row; Folders tab opt-in) | A view in the picker, and a Places list row | a view, and Library ▸ Folders (on); off hides it in Show and Places | built 12-09: the view, its Places row and the switch; passed on the player 12-09 (DEVICE_CHECKLIST 62.1–62.3) | merge; the switch stays, under Settings ▸ Library, on by default (owner 12-06) |
| Library styles (list, grid) | An icon beside Search: List, Compact, or Grid with 1 to 5 across, per view. Albums open as Grid 3, the rest as lists. Built 12-02: saved as `v5_layout` (v0.4's `lib_views` read first); grid covers load off the UI thread at the cell's size (the cached 96, then the song's picture for cells over 96 px). At Huge the Shuffle chip shrinks to its icon when the words do not fit | same | done | keep, grown (owner 12-01) |
| Sort per tab | Sort sheet (per view, remembered) | same | done | keep |
| Genre filter screen | Filter sheet ▸ Genre | same | done | merge |
| Saved views (added, rating, played, format, sort) | Filter sheet, and smart playlists | same | done 12-06: smart playlists are saved views (P8) | merge |
| Shuffle by songs, albums, artists, spread | Shuffle chip (hold for "Shuffle by") | same | built 12-15. Holding the chip and Playback ▸ Shuffle share v0.4's `shuffle_by` | keep |
| A–Z jump rail | Lists in letter order; any other order has a scroll bar. Built 12-02 (`rail5.rs`), with the Edge bar setting (A–Z, Scroll bar, Off) under Library | A–Z on Songs, Albums, Artists; letters with songs in accent, 16/600 | done (12-06) | keep, grown (owner 12-01) |
| Swipe a row to queue | Settings ▸ Library ▸ Swipe a row | Right adds, Swapped or Off | built 12-15. List rows slide and Undo restores the queue. Grid and playlist editor gestures still lack a live slide | keep |
| Album page, artist page (albums, every song, photo) | same | the bar names the page; two data lines; STATS at the foot; the cover opens its info; buttons under the cover at both sizes, fading album scroll bar | pages built. Your own artist photos and Hide photo built 12-21 (72.17); downloaded photos come with [photo management](#artist-photos-and-removal) | keep |
| Search (opt-in) | Search in the Library header | back chevron + clear ×; section heads | done; look differs (B3) | keep, still opt-in |
| Playlists: new, smart, edit, cover, add songs, pick | Playlists view + Add to playlist sheet | same, with glue | built: smart playlists (P8), Cover and Add songs; pictures from the drive and glue 12-21 | keep |
| Track information | Song info page, for any song | Song info; albums, artists and playlists have their own info (12-06) | done for songs; P3 for the rest | merge (new page) |
| Rating, liked, delete (opt-in) | Song info page | same | built 12-08: delete on Song info and Album info (not yet on a player) | keep |
| Settings ▸ Ignore "The", database, delete music | Settings ▸ Library | same | partial (12-07): Database page built (counts, Rebuild, songs on the player and the card); Rebuild is v0.4's Database tap (the same rescan), so no separate "Check for changes"; delete music built 12-08 | keep |
| SensMe (opt-in) | Places list, if on | same | missing | keep legacy tags and chorus points alongside optional offline analysis |
| Audiobooks (opt-in) | Places list, if on. A book opens on a page like an album's: Resume, bookmarks, its chapters, sleep at chapter end, speed if a test shows it can be done | a book page like an album’s | built 12-09 except Speed (DEVICE_CHECKLIST 62) | keep, grown (owner 12-01) |
| Preview (opt-in) | Places list, if on | setup and playing controls | built 12-21 (72.13) | keep |

### Up Next
| v0.4 | v0.5 home | Live player | v0.5 built | Decision |
|---|---|---|---|---|
| Up Next: drag, remove, clear, mix, save as playlist, time left, previously played | Up Next | Previously played above Now Playing, shown by scrolling up; opens at Now Playing | done (12-06) | keep |

### Sound
| v0.4 | v0.5 home | Live player | v0.5 built | Decision |
|---|---|---|---|---|
| Sound: DSEE, Vinyl, VPT, DC Phase, normaliser, balance and mono, presets, EQ | Places ▸ Sound | same | done; look differs (B3) | keep |
| Advanced: Clear Phase, DSEE AI, DSEE HX custom, Vinyl type, Tone control, headphone amp, DAC EQ, Clear Bass, volume curve, crossfeed, ReplayGain, headphone EQ | Sound ▸ More effects | same | built: ReplayGain 12-07 (Sound ▸ Even the volume: Off, Tags, Normaliser; Album gain); crossfeed here, DAC EQ, volume curve and headphone EQ under Sound ▸ Equalizers, 12-13 | keep |
| EQ, Tone, DAC EQ, Volume curve, Presets screens | under Sound | same | built 12-13 (`presets.rs`, `sound_pages.rs`; rows 65.1–65.3, 65.9–65.11), not checked on the player | keep |
| Noise cancelling (Sony NC earphones only) | under Sound, when they are in | same | built 12-13 | keep |
| Soundscapes | Places list | same | built 12-13 | keep |

### Bluetooth, radio, Wi-Fi
| v0.4 | v0.5 home | Live player | v0.5 built | Decision |
|---|---|---|---|---|
| Bluetooth: devices, pair new, NFC, connect, forget | Places tile + toolbar | device cards + 4 tiles | partial. Row reconnect fixed in the simulator, look differs (B3) | keep |
| Codec, LDAC quality, Enhanced Mode, fine volume | Bluetooth ▸ Sound quality | a quality hero card | partial: look differs (B3); fine volume built 12-13 (65.12) | keep |
| Bluetooth debug log | Advanced | same | built 12-21 on the Bluetooth page (72.15) | Advanced |
| BT Receiver | Bluetooth ▸ Receiver | the pairing code on the page; it stays on when the page is left, until its switch or other music ends it | done (12-14), untested with a phone | keep |
| FM radio (scan, presets, record if installed) | Places list, as v0.4's screen: big frequency, signal, dial, ±0.1 and seek, saved stations (any number) | same | built 12-09 (`fm.rs`, `fm5.rs`; row 61.1–61.5): the dial drags to tune; an empty station slot does nothing, as v0.4 | keep (owner 12-01) |
| USB-DAC (low latency, to Bluetooth) | Places list, laid out as Now Playing: level meters in the cover's place (a tap shows the visualiser), the rate, the output, Start and Stop. Reading the DAC's sound live needs a test | same | built 12-09 (`usbdac.rs`, `dac5.rs`; rows 61.6–61.7): the meters rest flat and do not swap to the visualiser until the sound can be read; Output shows the route, as v0.4 has no choice | keep (owner 12-01) |
| Wi-Fi: networks, AirPlay, phone remote, internet radio, media servers, play to speakers, Share the drive, Play to this player | Places tile ▸ Wi-Fi. Speakers are remembered: known ones show at once, greyed until they answer, new ones as they are found; hold one to forget it (v0.4 searches each time) | station search and server folders | partial (12-20). Networks, internet radio, speakers, media servers and AirPlay built. Phone pairing, transport, library, queue and likes built. Uploads, account linking, Share the drive and Play to this player open | keep, grown (owner 12-01) |
| Wi-Fi options: fetch art and lyrics, clock, updates, scrobbles, start with Wi-Fi | Wi-Fi ▸ Options | same | built. Join at start, clock, Updates and Send plays; art and lyrics 12-21 (72.23) | keep |
| Settings ▸ Wi-Fi row | none | cut | — | cut: the Places tile is one tap closer |

### Settings (eight groups and the Size sheet)
Size, Look, Sound, Playback, Library, Controls, Power, Clock and alarm, System. Updates, time
zone, internet time, battery readings and the USB cable choices are built. The Installed options
page remains open. Delete music uses the Library switch `delete_music` and a second tap within
three seconds on Song info or Album info. The visualiser has its own switch `v5_viz_on` and
uses the cover tap, swipe and hold. Pick rows use equal columns of 56 px chips.

| v0.4 | v0.5 home | Live player | v0.5 built | Decision |
|---|---|---|---|---|
| Big view, big bar, big icons; Display ▸ Text size | Size sheet: Big (stock's letters), Huge (about 18 % more), Compact under Advanced | same | Big and Huge built. The sheet grows from 80 to 92 px per row. Check on the player. | merge: one choice sets text, rows, bar and icons |
| Display: palette, accent, night (auto, from, until), volume HUD | Look (palettes and the accent under Colours; the volume HUD in Adjust) | same | done | keep |
| Brightness | Look's first row, and the quick panel | same | done | keep (owner 11-30: easy to reach) |
| Sleep timer row | song sheet and quick panel | cut | — | cut: both are closer than Settings |
| Playback: shuffle default, volume limit, line out, native DSD | Playback (Start on, Keep Up Next on the Shelf); volume limit, line out and native DSD under Sound ▸ Output | same | done (12-07) | keep |
| Pull-down panel switch, Hold buttons | Controls (with the toolbar) | same | done (12-07), with the toolbar slot tiles (tap a tile, pick its button; a button already used swaps) and the swipe choices | keep |
| Screen off, auto off, Bluetooth idle off, alarm, battery care | Power; the alarm under Clock and alarm | same | alarm under Clock and alarm, with its sound and volume (12-23), cable choice under System ▸ Storage | keep |
| Battery, Device (vital signs), Storage, USB mode, clock | Power (battery), System (Device, Storage), Clock and alarm | same | Battery readings, Device, Storage, Clock and alarm built. USB mode is under Storage ▸ When a cable is in. | keep |
| Restart, power off | System | same | done | keep |
| Language, boot to stock, reset | System | same | done (12-07) | keep |
| Firmware and Model rows | System ▸ About | same | done; also options installed, Licences and Save a bug report (12-23) | merge: one row |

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
| G6 | A–Z rail on Songs, Albums and Artists; letters with songs in accent, 16/700 | done (12-06), grid too. v0.5 shows the rail only when the list is longer than the screen, and since 12-13 only around a scroll; live always shows it on an A–Z sort |
| G7 | Volume readout 440×64, bar 8, number 24 bold | done (12-06) |
| G8 | Song rows: liked badge before the time; ••• smaller and dimmer; playing bars | done (12-06) |
| G9 | Artists drawn round (list, page, search) | done (12-06) |
| P1 | The page bar names the page (Album, Artist, Playlist, Smart playlist); two data lines under the name | done (12-06): album "year · songs · min" + "FLAC 16/44 · genre", artist "genre · years" + "albums · songs", playlist "songs · min" + "Updated …"; the title uses live's size and shrinks when long |
| P2 | STATS at the foot of album, artist and playlist pages: songs, length, plays and one of the page's own | done (12-06); dates are relative, as live (owner 12-06) |
| P3 | Tapping the cover opens Album, Artist or Playlist info, laid out like Song info | done (12-06), with size, format and bit depth, Hi-Res, ReplayGain, playlist Updated, artist years and first added (owner 12-06). The page header scrolls away with the list, where live pins it (owner 12-06) |
| P4 | At Big and Huge the page buttons run full width under the cover | built (updated 12-21). Play and Shuffle share the first row, Play next and Play later (60 px) the second; Edit, Rules or Save stand beside the name |
| P5 | Up Next: Previously played above Now Playing, shown by scrolling up; Up Next opens at Now Playing | done (12-06) |
| P6 | Library ▸ Folders switch, on by default; off hides Folders in Show and Places | built 12-09: the switch, Places and the Folders view in Show |
| P7 | "More <genre>" after an album's songs | done (12-06) |
| P8 | Smart playlists: rules (Added, Rating, Played, Format, Sort), a Rules page, a Smart filter, the smart tile as the cover | done (12-06). They are saved views in `/contents/cinder_views.conf`, the file v0.4's saved views use, so both builds see them. A new one gets a Name row, which live does not have |

### Listening additions

| # | Live player | v0.5 built |
|---|---|---|
| L1 | Keep with next and brackets drawn. Add scope and unlink choices | built 12-20: Keep with next on the song sheet, scopes, Unlink, brackets in Up Next and pages. 12-21: editor join tap, Library song list brackets, the Up Next menu |
| L2 | Play for… from Places or a collection, proposed | built 12-21 (72.27): one page, both ways in, closest list always shown, Save, the old queue on the Shelf. The playing mood can be used in *From*. *Mood* there opens the six in a sheet (12-23, 72.60) |
| L3 | Listening journal, proposed | planned, opt-in |
| L4 | Moods and similar songs, selected | Flint, transfer and native v0.5 pages built 12-21. Hardware checks 72.29–72.30 pending |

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
