# Pictures, moving parts and buttons in a theme

What a `theme.conf` can put on Now Playing besides Cinder's own parts: pictures, reels, buttons, sliders,
letters out of a picture, a visualiser and an Up Next list. The Cassette and Winamp themes in the
Themes bundle are made of nothing else, so a copy of one of their folders
([`player/cinder-ui/themes-bundle/`](../player/cinder-ui/themes-bundle)) is a starting point for your own.

Everything here works beside the keys a theme already has. A part of Cinder's you don't want is deleted
as ever (`layout.all.page = none`). Pictures lie under your boxes and Cinder's parts, your buttons, sliders, letters,
visualiser and list over them, and your own words on top.

## Sheets

A sheet is a PNG in the theme's folder that parts are cut from.

```text
sheet.keys          = keys.png          # a name of your own: a-z, 0-9, -, up to 16 letters; up to 16 sheets
sheet.digits        = digits.png
sheet.digits.cells  = 9x13 digits       # a sheet of letters: each cell's size, and what is in them
```

After a cell's size comes `digits` (0 to 9, then `-` and a space, in one row), `classic` (the three rows of
a Winamp `text.bmp`), or the letters themselves, in reading order: `9x13 ABCDEF0123456789:`. A `digits`
sheet has no colon, so a time reads `1 47`.

Limits: 1 MB a file, 4 MB a folder, 4096 px a side, 24 MB of pixels in all (4 bytes a pixel). Each size
may also hold 4 million pixels once the parts are cut and scaled (moving pictures, button faces, slider
pieces). A theme past one of them is refused, with the reason.

## The whole page

| Key | Values | |
|---|---|---|
| `np.bar` | `show`, `hide` | The status bar over Now Playing |
| `np.turn` | `none`, `left` | `left`: the page on its side, 800 × 480, read with the player turned so that its top end is on the left. Only the parts below and your own words and boxes are drawn on a turned page, and there is no status bar |
| `art.from` | `none`, `wsz`, `tape` | The listener may pick a Winamp skin or a cassette tape from the drive to take the theme's pictures' place |

## Parts

Each is a `layout.<size>.` line, like every other part. `<size>` is `big`, `crop` or `huge`, or **`all`**
for the three at once; a line for one size wins over `all`, whichever comes first. `none` takes a part away.
`x,y WxH` is the box on the page in pixels. `colour` takes what the other parts take, and `dim` for `sub`.

### `pic.1` to `pic.24`: pictures

```text
layout.all.pic.1 = 0,44 480x300 sheet tape                          # the whole sheet, fitted to the box
layout.all.pic.2 = 90,150 110x110 sheet reel at 0,0 220x220 turn 33 # a piece of it, turning
layout.all.pic.3 = 0,160 480x200 sheet film at 0,0 120x50 frames 12 across 4 every 55
layout.all.pic.4 = 80,140 130x130 disc colour dim size 130 to 60    # a pack of tape, unwinding
layout.all.pic.5 = 300,60 40x40 cover circle                        # the song's cover
layout.all.pic.6 = 45,45 16x16 sheet marks at 0,0 9x9 sharp when playing
```

| Word | What it does |
|---|---|
| `sheet NAME` | Where it comes from, with `at x,y WxH` for a piece of it |
| `cover` | The song's cover |
| `disc` | A filled circle, with `colour` |
| `smooth`, `sharp` | How it is enlarged. `smooth` unless you say; `sharp` keeps pixel art crisp |
| `circle` | Cut round |
| `turn N` | Turns N times a minute (1 to 120) while the song plays; `back` turns it the other way |
| `frames N` | 2 to 120 pictures the size of the piece `at` gives (the first of them), side by side; `across M` of them in a row (all of them unless you say). Shown in turn, each for `every MS` (40 to 1000; 55 unless you say), while the song plays |
| `size A to B` | A `disc`'s width at the song's start and at its end |
| `when STATE` | Only while: `playing paused stopped shuffle repeat repeat-one liked` |

They are drawn in number order: a window's frame goes after the reel behind it. Pictures that don't move
cost nothing extra a frame, however many there are. At most 8 may move. Moving parts are drawn 18 times a
second at most, and only while the song plays on an unlocked Now Playing with no sheet over it.

### `button.1` to `button.24`

```text
layout.all.button.1 = 28,632 78x64 do prev sheet keys at 0,0 78x64 down 0,64
layout.all.button.2 = 280,155 82x26 do shuffle sheet shuf at 28,0 47x15 down 28,15 on 28,30 on-down 28,45 sharp
layout.all.button.3 = 0,0 266x480 do prev                           # no picture: a place to tap
```

`do`: `back play-pause play pause stop prev next shuffle repeat like lyrics info library up-next places settings
look sound bluetooth shelf sleep visualiser time`. `stop` pauses and goes to the start; `time` swaps the time
played and the time left in your letters and words; `back` goes back, as a swipe in from the left edge does; `look` opens Settings ▸ Look.

`down`, `on` and `on-down` give the corner of the same-sized piece for a pressed button, one whose setting is
on, and both (`play` and `play-pause` are on while the song plays). One you leave out is the plain picture. The target is the box, and a near miss counts (3 px,
18 px at Huge) where it is on nothing else. Where boxes overlap, the higher number wins.

### `back`: a back arrow

```text
layout.all.back = 16,48            # its top-left corner, like `like`
```

One of Cinder's own parts: an arrow in the style of the lyrics chip, 64 × 56, that does what a swipe in from the
left edge does. No theme has it unless it says so. For a picture of your own, or on a turned page, use a button
with `do back`.

### `slider.1` to `slider.4`

```text
layout.all.slider.1 = 28,126 433x18 do seek sheet posbar at 0,0 248x10 thumb 248,0 29x10 thumb-down 278,0 sharp
layout.all.slider.2 = 187,100 119x23 do volume sheet volume at 0,0 68x13 levels 28 step 15 thumb 15,422 14x11 sharp
```

`do`: `seek`, `volume`, `balance`. `levels N step PX` (2 to 120): N backgrounds, one under another, PX apart,
picked by the value. Without a `sheet` it is drawn as the theme's `rail`, in `colour` (on a turned page, as
a plain line). A slider is dragged sideways; `seek` seeks when the finger lifts.

### `letters.1` to `letters.6`

```text
layout.all.letters.1 = 84,45 w110 sheet digits size 23 align right sharp "{played}"
layout.all.letters.2 = 194,47 w269 sheet text size 11 slide sharp "{title} - {artist}"
```

`size` is their height, 8 to 160; the width follows the cell. The words and live fields are those of `text.1`. `slide`:
words too long for the box move along it. A letter the sheet lacks is a space, so a title with other scripts
is better as a `text` line.

### `viz` and `list`

```text
layout.all.viz  = 42,75 133x28 colours #ef3110 #d6b521 #29ce10       # top to bottom, 1 to 16 of them
layout.all.list = 14,237 446x540 row 34 size 18 colour #00ff00 now #ffffff on #0000c6 ground #000000
```

- `viz`: the listener's visualiser in a place of its own, beside the cover instead of over it, from 16 × 8 and
  no wider than 480. It shows from the start, and a tap
  turns it off or on. Without `colours` it takes the theme's.
- `list`: Up Next. A row plays its song, a drag moves the list; it opens at the playing song, and goes back to
  it with the next one. `row` is 20 to 200 (56 unless you say), `size` 10 to 72 (22). `colour` is the words',
  `now` the playing song's, `on` its background, `ground` the box's (left as it is unless you say).

## Night

The parts are dimmed as covers are. A theme with parts of its own keeps them at night: Cinder's small night
cover stays away.

## A skin or a tape from the drive

With `art.from`, a row under the theme in **Look** lists what is on the drive. The one picked is turned into
the keys above, so it can do nothing a theme can't:

- **`wsz`:** each sheet named as in the skin (`main titlebar cbuttons numbers text posbar shufrep volume
  balance playpaus monoster pledit`) is replaced by the skin's. One the skin lacks stays the theme's. The
  skin's `pledit.txt` and `viscolor.txt` set the colours of `list` and `viz`.
- **`tape`:** the tape's picture, its reel and its `config.txt` become a turned page that takes the place of
  all of the theme's parts. The left third is previous, the middle play and pause, the right third next, and
  the top right corner opens Places.

A tape's `$TITLE`, `$ARTIST`, `$ALBUM`, `$year` and `$track` are live fields a theme's own words can use
too: `{TITLE} {ARTIST} {ALBUM}` (in capitals), `{year}` and `{track}` (the song's number on its album).

Where Cinder looks for them, and a tape folder's own files: [`STYLES.md`](STYLES.md).
