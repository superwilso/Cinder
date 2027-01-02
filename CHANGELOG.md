# Changelog

All notable changes to Cinder are recorded here.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow
[Semantic Versioning](https://semver.org/spec/v2.0.0.html). While the major version is `0`, the
minor version moves for anything user-visible and the patch version for fixes.

**Entries are honest about verification.** A line marked *device-verified* was executed on real
hardware. A line marked *device-unverified* is code-complete and gated on a hardware session — a
distinction this project tracks deliberately, because most of what ships here cannot be proven by
a test suite. See [`cinder-home/STATUS.md`](cinder-home/STATUS.md) for the standing matrix.

This file was backfilled from git history on 2026-09-01. Releases before then are summarised at the
level the commit history supports; from `v0.1.6` onward, entries are written as changes land.

## [Unreleased]

### Fixed

- **Carry on remembers your place in the last song of a kept list** (#94). You can switch to
  another list even in the first 30 seconds. Once the last song finishes, the list leaves the
  Shelf. *Covered by tests, device-unverified.*

## [0.5.0] — 2026-12-25

- **A waiting Bluetooth Pair or Connect no longer fires around Receiver mode.** A Pair, a Connect or an NFC tap that
  was waiting for the radio is dropped when Receiver mode starts, and all three are refused while it is on. Switching
  Bluetooth on just before it no longer connects the last headphones into it. *Covered by tests; device-unverified.*
- **A player whose model cannot be read is no longer taken for an NW-A50.** The installer, the faster kernel and the
  survey want both the model number and the board to say A50; otherwise nothing is changed. They also read the
  number Sony's kernel takes from the circuit board, so A50 firmware on another player is refused. Taking Cinder's
  kernel out again works on any player. *Covered by tests; device-unverified.*
- **Play DSD natively, switched off after the sound service took only half of the switch, gives back what the player
  started with.** *Covered by tests; device-unverified.*
- **NW-ZX300 on Walkman One, for testing.** The installer accepts it by model number and board, and leaves out what
  is made for the A50's board or goes into Sony's services: the kernel, FM, Wi-Fi, the low-latency USB DAC, faster
  start-up, AAC, SBC XQ, ATRAC and mono. The volume table stays the player's own. *Device-verified on one 64 GB
  player, installed over adb; not with the installer, and not on stock firmware.*
- **The ZX300's 4.4 mm jack.** Pulling its plug pauses, a 3.5 mm plug beside it changes nothing, and the linear
  amplifier option leaves it alone. *Sound and the pause are device-verified; the rest is covered by tests.*
- **Play DSD natively, switched off again, gives back what the player started with.** An A50 converts, as before; a
  ZX300 that plays DSD natively by itself goes on doing so. *Device-verified on the 4.4 mm jack.*

- **USB storage that cannot start now says why**, such as while FM is recording: before, the screen only went back.
  *Covered by tests; device-unverified.*
- **ReplayGain keeps the song's own level under Repeat one.** The second time round it could play at the next
  song's gain. *Covered by tests; device-unverified.*
- **The screen no longer stops when a playlist's cover pictures are listed from a slow card.** The list opens at
  once and fills when the card answers. *Covered by tests; device-unverified.*
- **The installer's player survey no longer says the faster kernel or the low-latency USB DAC fits a model they
  were not built for.** Both are for the NW-A50 series; any other model reads DIFFERS. *Covered by tests.*
- **The player sleeps again after USB-DAC** ([#82](https://github.com/superwilso/Cinder/issues/82)). Once a computer
  had played through it, Cinder went on counting that as sound until a restart: no codec standby, no early suspend
  and no switching off when idle. *Covered by a test; device-verified on an NW-ZX300, not run on an A50.*
- **The player no longer goes to sleep while a computer plays through it at low latency or to Bluetooth.** Neither
  counted as sound playing, so with a dark screen the headphone amplifier could be put to standby, the processor
  could start to suspend, and off the charger the player could switch itself off. The low-latency half was found by
  [@omegaatt36](https://github.com/omegaatt36). *Covered by tests; device-unverified.*
- **The Cinder Themes website makes everything a theme can hold.** Pictures, buttons, sliders and reels by hand, the
  pictures on the other screens, the Library's look and Now Playing on its side. Drop in a Winamp skin (`.wsz`) to get
  a theme you can change, make a variation of a theme, or get all shared themes in one download. *Tested in Chromium;
  not in Safari, Firefox or on a phone.*
- **USB-DAC ends ten seconds after its cable is pulled** ([#82](https://github.com/superwilso/Cinder/issues/82)).
  Without Stop it stayed on with no computer, and the player never slept. Plug the computer in again and
  USB-DAC goes on by itself, unless you pressed Stop or played something on the player in between. *Covered by tests;
  ending it is device-verified on an NW-ZX300, coming back is device-unverified.*
- **A theme's own pictures can be on every screen, not only Now Playing.** New `skin.` lines dress the page, the
  header, buttons, chips, Shuffle, list rows, switches, sheets and the return bar
  ([`docs/THEME_PICTURES.md`](docs/THEME_PICTURES.md)). Themes without them look as before. *Covered by tests;
  device-unverified.*
- **Sony's player no longer starts on a black screen after Cinder crashed or was restarted with the screen dark or
  in Night** ([#83](https://github.com/superwilso/Cinder/issues/83)). The player keeps the last brightness over a
  restart, and nothing put it back. Day also returns to full after a restart in Night. *Covered by tests;
  device-unverified.*
- **Audiobooks are in the Library's Folders**
  ([#76](https://github.com/superwilso/Cinder/issues/76)). Under Settings ▸ Library ▸ Audiobooks in Folders,
  *Play as audiobooks* opens each book in order and keeps your place. *Play as music* follows Shuffle and Repeat.
  *Off* hides books from Folders. With no saved choice, rc4 starts at *Off*. The next build defaults to
  *Play as audiobooks*. *Library entry verified on a player. Folder playback tested on the host.*
- **A new install has most options on:** Wi-Fi, AAC over Bluetooth, mono and soundscapes, search, audiobooks,
  previews, ATRAC and FM recording. Untick any, or start from *Only the basics*. The faster kernel, faster start-up,
  low-latency USB DAC and SBC XQ stay off unless ticked. An Update changes none of your choices. *Covered by tests;
  device-unverified.*
- **Cinder no longer crashes after a USB storage session with a big SD card in**
  ([#83](https://github.com/superwilso/Cinder/issues/83)). Settings ▸ Storage asked the card for its free space while
  it drew the page. Sony's scanner reads the card at that moment, the answer took over 8 seconds, and Cinder's own
  watchdog took it for a freeze. The card is asked in the background now, in v0.4 too. *Covered by tests;
  device-unverified.*
- **A slow SD card no longer freezes Cinder when a song starts** with ReplayGain on, or in v0.4. Reading the song's
  tags could be cut off halfway after 8 seconds, and everything after it waited for good. It may take its time now.
  *Covered by a test; device-unverified.*
- **SBC sound carries the right time** ([#73](https://github.com/superwilso/Cinder/issues/73)). Sony's software
  stamps SBC packets with a clock four times too fast. Most headphones ignore that; it is probably why AirPods stay
  silent on SBC and SBC XQ. Needs the *AAC over Bluetooth* or *SBC XQ* option installed. With thanks to MoonWalk, whose notes
  pointed at it. *Covered by a test; device-unverified.*
- **AAC on AirPods keeps playing after a pause or a skip** ([#73](https://github.com/superwilso/Cinder/issues/73)).
  AirPods refuse 44.1 kHz, and Sony's Bluetooth service then reports the refused rate as the link's from the second
  play on. Cinder believed it: the music ran too fast for a few seconds and stopped. The refusal is remembered now.
  *Covered by a test that plays both; device-unverified.*
- **The screen stays on when a USB storage session ends**
  ([#83](https://github.com/superwilso/Cinder/issues/83)). The time the computer had the player counted as idle, so
  the screen went dark a second later. *Covered by a test; device-unverified.*
- **Themes with card rows show the Clock page's time again,** and the grips in Up Next: the card was drawn
  over them. *Covered by a test.*
- **Tapping a song that cannot be played starts the next one,** not the first of the list. With Cinder's own index
  on, a song Sony's scanner passed over is listed but cannot be played yet. *Covered by a test.*
- **A Cassette or Winamp theme takes less of the processor while it plays.** A turning reel or the visualiser no
  longer lays out the parts of the page it cannot change: Cassette Deck went from 44 % of a core to 33 %.
  *Device-verified.*
- **A lit screen with nothing moving wakes the player less,** 20 times a second instead of 60. The gain is small:
  paused and lit, about 2.1 % of a core before and 1.9 % after. *Device-verified.*
- **Scrolling the Library does less work in a big one.** The list was sorted again on every frame while the chips
  slid away or the A–Z rail faded. *Timed on a PC; scrolling looks right on the player.*
- **Typing in Search does less work.** It built new text for every song on every letter. *Timed on a PC only.*
- **The library loads a little faster.** One step read every song's tags a second time; with 30,000 songs on a PC
  it went from 80 ms to 36. *Timed on a PC only.*
- **Help and Welcome say where the Shelf really is, in v0.5.** Help named v0.4's swipe from the bottom edge; it is
  a swipe up on Now Playing, and if you gave that swipe to something else both say how to get it back.
  *Device-unverified.*
- **Empty pages say what to do, in v0.5.** An empty Library says to copy music over USB, and "Loading…" until it
  has been read; an empty Up Next no longer says to swipe a row with Swipe a row off. *Covered by tests.*
- **A theme's Adjust page lists its Winamp skins or cassettes,** and no longer offers a lyrics line or cover tint
  that the theme cannot show. *Covered by a test.*
- **Two small wordings, in v0.5:** Welcome calls the Day or night choice by that name, not "Theme", and saving
  Up Next offers its name in your language. *Device-unverified.*
- **With Cinder's own index on, Albums lists the songs the Library has.** A song the index had and Sony's library
  did not was listed under Songs and on no album, and a deleted song stayed on its album. *Covered by a test.*
- **A playlist change that could not be saved is not shown as made.** With the drive full it stayed on screen,
  and adding the song again answered "Already in" without ever writing it. *Covered by a test.*
- **A library store left with no songs no longer replaces the safety copy of your library.** A rebuild cut off
  half-way can leave one. (One cut off with only some of your songs back still replaces it.) Removing all your
  music still gives an empty library. *Covered by a test.*
- **A play made while the drive is full or read-only is kept for the scrobble log** and written with the next
  one, also after you have plugged into a computer to make room, unless the player is switched off first.
  It was dropped. One the drive took only part of is not written twice. *Covered by a test.*
- **A radio station whose .pls or .m3u list arrives in pieces plays.** Only the first piece was read, which
  could leave half an address. *Covered by a test.*
- **A very long Bluetooth name no longer pushes Pair and Cancel off the screen.** The pairing question cuts
  the name short. *Device-unverified.*
- **The toolbar keeps a way to Settings.** Pressing − once in Settings ▸ Controls took Places off, and then
  nothing opened it or Settings again. The bar now keeps Places or Settings unless the top bar or a swipe opens
  Places, and a player that lost both has Places back. *Device-unverified.*
- **A very long Bluetooth name no longer pushes Pair and Cancel, or Forget's question, off the screen.** The
  pairing question and the Forget list cut the name short. *Device-unverified.*
- **The theme Bare has a way out.** It has no toolbar and had nothing else that led to the Library or Settings,
  so once kept it could not be changed. Where it shows no toolbar (the cover whole), the strip along the foot
  of Now Playing now opens Places. *Device-unverified.*
- **A question is always on the screen.** Reset settings, or another row that asks for a second tap, could be
  half below the screen: the first tap asked where it could not be read, and a second tap did it. The page now
  moves to show the question. *Device-unverified.*
- **Plays made after the player's clock was set back are sent, and none twice.** They stayed unsent until
  the clock passed the old time (an hour in autumn, a year after a wrong year). *Covered by a test.*
- **The installer offers Update, not Install, when the install log was deleted from the drive.** It said the
  player ran Cinder and then offered a fresh install with the usual options, dropping your own. *Covered by a
  test.*
- **A player Cinder was removed from is no longer reported as running it.** The installer went on saying
  "This player runs Cinder", and with the install log deleted it offered Update and Remove. *Covered by a
  test.*
- **The installer says when your saved choices are gone.** With `cinder_components.conf` deleted from the
  player, Update showed the usual options as "the options already on the player", and installing them removed
  Wi-Fi, languages and whatever else you had ticked. A file cut off before its first choice counts as gone, in
  the text menus too. *Covered by a test.*
- **cinder-rescue keeps a backup's manifest when the player will not restart after the copy.** Without it the
  backup lost the eMMC ID a restore checks. The player is also restarted when the manifest cannot be written
  (disk full). *Covered by a test.*
- **The installer names v0.5's menus.** It sent you to Settings ▸ Device & storage ▸ USB mode, which is v0.4's:
  it is Settings ▸ System ▸ Storage ▸ Use as USB storage. *Covered by a test.*
- **With two players connected, the installer no longer moves a job to the other one.** If the one you chose
  was unplugged, Install went ahead on the second without saying. It now stops and says so. *Covered by a test.*
- **The sound signature can be set again after its first try was cut off** (player full or switched off while
  the install was saving Sony's original). It was refused at every later install. *Covered by a test.*
- **A refused USB hand-over is tried once, not over and over.** With something on the player still holding
  the drive (an FM recording), and "When a cable is in" on storage, it was retried every second, stopping the
  music each time. Play now works afterwards too. Replug, or choose USB storage, to try again. *Covered by a
  test.*
- **An update from the player no longer drops your options when `cinder_components.conf` is gone.** With the
  file deleted from the drive, the update installed the defaults: Wi-Fi, its saved network and the languages
  were removed. It now says so and asks for one update from a computer. *Covered by a test.*
- **A `cinderhome_clear` file that cannot be removed is no longer obeyed at every start,** which would
  have reset the crash count each time. *Covered by a test.*
- **A fault in Cinder's screens no longer puts you on Sony's player at once.** A Rust panic was taken for a
  broken memory heap. It is now counted like any other crash: the player restarts into Cinder, and only a
  second one within ten minutes leads to Sony's player. *Device-unverified.*
- **The Library can be laid out five ways.** Settings ▸ Look ▸ Library: **Tabs**, **Tabs below**, **Front
  page**, **Slim**, or **Name**, which is the page as it was. **As the theme has it** puts it back.
  *Device-verified, except the front page's card for a book.*
- **You choose the Library's lists and their order.** Settings ▸ Look ▸ Library ▸ Lists: tap to show or
  hide, drag the grip to move. *Device-verified.*
- **Two new lists: Genres and Recently added.** They start hidden; turn them on under Lists.
  *Device-verified, except Recently added after new music was copied.*
- **A theme can redesign the Library:** its layout, where Shuffle is, the rows' height, square, round or no
  covers, artist headings on Albums, which lists it starts with and what a row shows
  ([how](docs/STYLES.md#the-librarys-page-in-a-theme-v05)). *Device-verified.*
- **Audiobooks play in order again.** With Shuffle on, a book's chapters were shuffled, and Repeat all or
  album started it over. Starting a book, or carrying on with it from the Shelf, now turns those off, as v0.4
  did. Repeat one stays as it was. *Device-unverified.*
- **Audiobooks are back in the Library.** Tap the Library's name: they are under the other lists. *Device-verified.*
- **A list on the Shelf keeps the songs whose card is out.** Carrying on with it played what was there and
  dropped the rest for good. It still plays what is there; the whole list stays on the Shelf. *Device-unverified.*
- **All of v0.4's pinned pages come along.** Audiobooks, internet radio, FM, USB-DAC, Bluetooth receiver, Tone,
  DAC and Volume curve pins were dropped on the way to v0.5. *Device-unverified.*
- **Swiping up or down on Now Playing can open more.** Sound, Equalizer, Bluetooth and Folders are back, and up
  and down offer the same places. *Bluetooth and Folders device-verified.*
- **An artist's albums can go by year again.** They follow the Library's album sort: Release date gives newest or
  oldest first, any other sort A to Z. Playing the artist follows the same order
  ([#61](https://github.com/superwilso/Cinder/issues/61)). *The page is device-verified; playing in that order is not.*
- **A damaged likes file from the PC no longer clears your likes.** One bad row and the whole file is left where
  it is, with nothing changed. A file is also never taken twice, so likes added since are kept, and a full drive
  no longer leaves the player and its list saying different things. A card that could not be written to as the file
  was taken no longer brings the unliked songs back. A song liked on one album is no longer liked on another album
  too at each sync. *Device-verified, except the card and the second album.*
- **Likes by an artist whose name starts with `#`** cross to the PC and back like any other. They were read as
  comments and dropped. *Device-unverified.*
- **Changing themes gives the memory back.** The pictures and the font of a theme you switched away from stayed in
  memory until the next restart. *Device-verified.*
- **The update from the player stops if the old package cannot be removed**, before it replaces any file.
  *Device-unverified.*
- **Start on ▸ Last screen is back.** It opens the Library, at your place, if that is where you left the player, and
  Now Playing otherwise. *Device-verified.*
- **The Library remembers its sort and your place.** Each list keeps the order you sorted it in, and the
  Library opens on the same list, scrolled where you left it, after a restart. The place is noted when you
  leave the Library or the screen goes off. Filters and search words are not kept, so no song seems to be
  missing. *Device-verified.*
- **Back on Now Playing goes back.** Opened from another screen (the clock, Return, a Shelf card), a swipe in
  from the left edge returns to that screen and list, scrolled where you were. It did nothing in 0.5.0.
  ([#51](https://github.com/superwilso/Cinder/issues/51)) *Device-unverified.*
- **A theme can add a back arrow to Now Playing.** `layout.big.back = 16,48` (also `crop` and `huge`)
  places it; it does what the swipe does. No built-in theme has one, and Night's small cover leaves it out.
  *Device-unverified.*
- **Cassette and Winamp are back, as themes.** Three cassettes and four Winamp windows, drawn for Cinder. A
  Winamp theme can wear a `.wsz` skin from the player and a cassette theme your own tape folder, picked under
  Look ▸ Theme; a `cassette.txt` beside an album still names its tape. Whoever used either in v0.4 keeps it.
  *Device-unverified.*
- **Themes can put their own pictures on Now Playing.** Pictures, turning reels, buttons, sliders, letters cut
  from a sheet, a visualiser and a list of what is next, on a page that can lie on its side
  ([how](docs/THEME_PICTURES.md)). *Device-unverified.*
- **Variations of a theme share one tile.** A small change to a theme is a variation of it: Look ▸ Theme shows
  one tile with their number on it, a tap slides them up, and a tap on one tries it. A theme file says
  `variation.of = <folder>` and only what differs ([how](docs/STYLES.md#variations-of-a-theme-v05)). The
  bundle's small changes (Big, Small, Tidy, the other Winamps and cassettes) are variations now; each draws as
  it did. *Device-unverified.*
- **A bundle of ready-made themes.** The installer's **Themes bundle** adds 49 themes to Look ▸ Theme. It is on
  unless you untick it, and unticked they take no room. Paper Shelves, Card Index,
  Front Room and Daybook show the new Library layouts. *Device-unverified.*
- **Small text for Nocturne, Terminal and Big Art.** The bundle has a Small variation of each, behind the theme's
  own tile: the same screens with smaller letters and more rows. *Device-unverified.*
- **More new looks in the bundle.** Small text: Card Index Small and Shelves Small. Bigger or quieter Now
  Playing screens: Nocturne Margins, Poster Masthead, Vinyl Single, Neon Wave, Dusk Moon and Terminal Panes.
  Words first: Bare Title, Ledger Counter, Magazine Index and Paper Soft Book. Also Clock Bedside for the night
  and Sidebar Left for a left thumb. With a cover nearly as wide as the screen, also at night: Stickers Big,
  Receipt Photo and Big Buttons Art. *Device-unverified.*
- **Up to 128 themes, and only the ones in use are read.** However many are installed, a start and a return from
  USB read the day theme and the night theme only; the rest are read when Look ▸ Theme is opened. Themes on the
  drive come first, then the bundle's, and a variation counts as one. One too many is listed with the reason.
  *Device-unverified.*
- **Fixed: a theme's stickers and cover frame stayed bright at night.** They dim with the cover now.
  *Device-unverified.*
- **Fixed: Big Art's clock and artist line could not be read on a pale cover.** The shade under them is darker
  and the artist is as white as the title.
  *Device-unverified.*
- **A theme can set how large text is.** `size.text = 80` draws every screen at 80 % of the size picked on the
  player (70 to 100), and rows get lower with it, down to what a finger can hit. *Device-verified.*
- **Three smaller text sizes** join Big and Huge ([#78](https://github.com/superwilso/Cinder/issues/78)).
  With Size set to Big, open Settings ▸ Look ▸ Theme ▸ Cinder and try Tiny, Small or Medium.
  [How variations work](docs/STYLES.md#variations-of-a-theme-v05). *Verified on the player in Now Playing at Big by day.*
- **The big cover is back.** Choose Big under Nocturne or Terminal in the bundled themes
  ([#78](https://github.com/superwilso/Cinder/issues/78)). *Edge-to-edge covers verified on the player at Big by day.*
- **Big Art with fewer buttons in the bottom bar.** The theme Big Art Tidy, in the bundle, has Shuffle and Repeat
  beside the play buttons and the heart beside the title
  ([#78](https://github.com/superwilso/Cinder/issues/78)). *Device-verified.*
- **A second playlist with the same name shows up.** Naming a new playlist like one you had hid one of the two,
  though its file was on the player. Both are listed now. *Device-verified.*
- **A playlist reads back as it was written.** A line break in a song's title added a song that does not exist, and
  a file with `%20` in its name was lost from the list. *Device-unverified.*
- **Every track of a one-file album (CUE) is named and scrobbled.** A track with the same title as the file, or as
  the track before it, was passed over. After a restart in the middle of such an album, Now Playing named the file and
  ▷ left the album. *Device-unverified.*
- **A settings or list file edited on Windows keeps working.** A comment or name in Windows' own letters stopped
  every later setting from being saved, or turned the name into boxes. A first smart playlist behind an editor's
  mark is no longer lost. *The settings file is device-verified.*
- **The reasons a theme did not load can all be read.** The page did not scroll, and a theme with many mistakes showed
  the first few. *Device-verified.*
- **Toolbar words at the two sides are no longer cut early.** Vinyl at Huge said "Libra…". *Device-verified.*
- **An empty Genres list says so.** It said "No music yet" when no song had a genre. *Covered by a test.*
- **A damaged library index is built again** instead of failing at every start. *Device-verified.*
- **A fetched cover that breaks off on the way is not kept.** On a weak link or a full drive half a picture was
  saved as `cover.jpg` and never fetched again. *Device-unverified.*
- **A Google Cast speaker that is switched off is noticed in 20 seconds.** The player showed it as playing for
  up to a quarter of an hour. *Device-unverified.*
- **Copying over a file through the shared drive keeps the old one if the copy fails.** It was deleted first, so a
  full drive lost it. *Device-unverified.*
- **A dead HLS radio station is given up after a minute**, as other stations are after 20 s. It showed as playing
  over silence until you stopped it. *Device-unverified.*
- **A half-written library of Sony's is recognised.** One kind of damage passed the check: the Library came up
  empty and the good copy kept for restoring was overwritten with the damaged one. *Device-verified.*
- **A play after the drive was full is not lost.** It was written onto the end of the line the full drive had cut
  short. *Device-unverified.*
- **A media server that does not count its results shows them all**, not the first 200. *Device-unverified.*
- **A library being rescanned is no longer taken for a damaged one**, which put the backup over the store as it
  was being written. *Device-unverified.*
- **What a theme lays over the cover takes its own tap.** In Big Art, tapping the title opened the visualiser, and
  so did a heart placed on the cover. The title opens the song's menu and the heart likes the song, as elsewhere. Holding a
  theme's button over the visualiser no longer opens the visualiser's own menu.
  *Device-verified in Big Art Tidy; Big Art, Poster and the visualiser hold on a PC only.*
- **Cassette and Winamp themes have tiles you can tell apart.** Look ▸ Theme sketches their reels, keys and lists.
  *Device-unverified.*
- **Trying a theme brings you back to the themes.** When the 15 seconds run out, on Go back, or with Back, Look ▸
  Theme opens where you left it. It ended on Now Playing
  ([#77](https://github.com/superwilso/Cinder/issues/77)). *Device-unverified.*
- **Only what is in use is loaded.** The fonts are read a letter at a time, only the theme in use has its
  pictures in memory, Moods is not read while it is off, and covers kept for scrolling are let go when the
  screen goes dark. *Device-unverified.*
- **Whole folders go into a playlist again.** In Library ▸ Folders, hold a folder to pick it, tap any
  others, then **Add to playlist**: every song in them goes in, subfolders too, as v0.4 did
  ([#56](https://github.com/superwilso/Cinder/issues/56)).

- **The screen gets much darker at night.** Night's backlight went no lower than about 10 %, which is
  Sony's own limit. It now goes down to 0.4 %, and the five Brightness steps move the backlight itself, so
  colours stay clearer. The brightest night step is as it was. Where the player refuses, Night looks as before.
  *Levels device-verified; the night use is not yet.*
- **Brightness 1 by day is darker.** Steps 1 and 2 looked the same. The first is now about half as bright;
  the others are as they were. *Device-verified.*
- **A swipe you take back does nothing.** Swiping a song to queue it, then bringing it back before letting go,
  played the song. The same goes for a Back or skip swipe. *Device-verified for a song.*
- **Tapping the song that is playing leaves Up Next alone.** In the place it plays from, the tap put the rest
  of the album in again and undid what you had queued or moved. *Device-verified.*
- **Swipe to queue in Search.** A song, album or artist among the results slides as it does in the Library,
  with the same Undo. *Device-verified.*
- **Add to playlist is easier to read.** New playlist is a button in the theme's colour. Each playlist has its
  cover, its songs and when it was last edited, and the newest edit comes first. Library ▸ Playlists can sort
  by **Recently edited** as well. *The sheet is device-verified; the sort is not.*
- **The side bar works at once.** A drag up or down the right edge brings in the letters or the scroll bar and
  moves the list, with no scroll first. A tap there still opens the row's ••• menu. *Device-verified.*
- **Pins stay with their songs.** After the library's database was rebuilt while Cinder was off, a song pinned
  to the Shelf could open another one. A pin whose card is out waits for it. *Device-unverified.*
- **Songs unliked on Last.fm or the computer are unliked on the player too.** The likes Flint sends were only
  ever added, so an unliked song stayed and the next sync loved it again. Likes for songs on a card that is out
  stay unless they were unliked too, and an import that could not be saved waits for the next start.
  *Device-unverified.*
- **Check now looks for an update with automatic checks off.** Off is the default, and there the page said
  "Checking…" until the next restart. An install also fetches the release you agreed to, even if an automatic
  check finds a newer one meanwhile, and puts its package on the drive after all its files.
  *Device-unverified.*
- **An update over Wi-Fi shows how far the download is.** The bar vanished as soon as the download began.
  *Device-unverified.*

- **v0.5 is now the player.** Releases carry the new screens; v0.4 is built only with `CINDER_APP=4`.
  Your library, queue, place, playlists, likes and sound settings carry over. v0.4's 140 % text
  size becomes Huge and every other size Big, unless you chose a size in v0.5. The start screen and
  swipe choices carry over where v0.5 has them. To go back, run a v0.4 installer. *Run in the
  simulator; device-unverified.*
- **One version number.** v0.4 and v0.5 builds report the same version.
- **Song names in Arabic, Persian, Hebrew, Hindi and Marathi.** Each script has a box in the installer,
  off by default. Letters are joined, and Arabic and Hebrew read right to left. Menus stay in their own
  language. *Device-verified.*
- **You only get the languages you tick.** Chinese and the names above are separate files, copied when
  their box is ticked and removed when it is not. The app is smaller for everyone else, and a language
  added later will not make it bigger. *Device-verified.*
- **Fonts for themes is an option in the installer,** ticked by default. Without it, a theme that asks
  for one of the six extra fonts uses Cinder's normal one, and Look ▸ Theme says so.
  *Device-verified.*
- **Your own font works in v0.5.** A `cinder_font.ttf` (up to 2 MB) at the top of the drive replaces
  Cinder's text; a theme's own font wins over it. It is read again after USB storage, and removing the
  file brings Cinder's back. *Device-verified.*
- **A letter your font or a theme's font lacks keeps its weight.** Bold Vietnamese was drawn partly in
  regular weight. ḥ, ṇ, ṣ, ṭ and others like them were empty boxes; they now come from one of Sony's
  fonts on the player. *Device-verified.*
- **The installer no longer offers SensMe channels.** v0.5 has Moods in their place. The v0.4 installer
  still has the option. *Host-tested.*
- **A screen you come back to is up to date, in v0.5.** After likes, playlists or the library changed
  elsewhere, the Library, Search, Lyrics or an open page could now and then show the old ones, and
  Search and the Playlists view could crash. *Covered by tests.*
- **Turning Shuffle off after playing a song from the history no longer ends the list, in v0.5.** The
  song went to the very end, so the music stopped after it. The song it interrupted now comes next,
  also after ◁. *Covered by a test.*
- **Dragging an equalizer band keeps the headphone jack on its own equalizer, in v0.5.** On a player
  whose equalizer was never set, the jack was on the other one after a restart. *Covered by a test.*
- **Chinese is complete and reads better.** More than 450 texts that were still in English are
  translated, and about 215 are reworded so each thing has one name everywhere. Chinese and Japanese
  lines break where they should, and dates are in the language's own order. *Covered by tests. The new
  wording has not been checked by a Chinese speaker yet: corrections are welcome.*
- **Songs without tags say so, in v0.5.** Their album and artist are "Unknown album" and "Unknown
  artist" in the Library, on their pages and on the Shelf; the names were blank. *Covered by a test.*
- **The Library says what it is waiting for, in v0.5:** "Loading…", or that it did not load. It said
  "No music yet" for both.
- **Lists keep what is on a card that is out, in v0.5.** A set-aside list on the Shelf was deleted by a
  tap, or by a rebuild of the library, while its card was out or still being read; and a rebuild could
  save the part of Up Next that was found over the whole one. *Covered by tests.*
- **Powering off keeps the last seconds, in v0.5:** the volume, a like or rating, an audiobook's place,
  the FM station and anything still waiting to be saved. Up Next made before the first play is saved
  too. *Covered by tests, except the audiobook and FM.*
- **A file sent again over Wi-Fi after a stall arrives.** The second copy ended in an error when the
  first gave up. *Covered by a test.*
- **Audiobook chapters stay in playlists, in v0.5.** Editing a playlist that held one hid it, and moving
  a song then removed it from the file; saving Up Next with a book in it made an empty playlist.
  *Covered by a test.*
- **The Up Next row you drag is the one that moves, in v0.5,** also when the song ends while you hold it.
  *Covered by a test.*
- **One of something is "1 song", in v0.5,** not "1 songs", and long counts are grouped everywhere.
  Storage changes to GB from 1 GB, in v0.4 too. *Covered by tests.*
- **A song's menu stays about its song, in v0.5.** Going back to a menu after opening another song's
  showed the second song, so Unlike or Keep with next there would have changed the wrong one.
  *Covered by a test.*
- **An audiobook keeps its cover and name everywhere, in v0.5:** Up Next, Now Playing, the Shelf and the
  phone remote. *Covered by a test.*
- **Waking the player with the visualiser on no longer stalls.** Sony's analyzer was started and stopped
  again before the music was found, a pause of about 0.3 s. *Covered by a test.*
- **What you make is saved, or Cinder says so and keeps trying, in v0.5.** Likes, ratings, bookmarks
  and songs kept together that could not be written (a full drive) were only noted in the log, and
  could be gone after a restart. Each now says it is not saved and is tried again every ten seconds,
  as settings are. "Bookmarked" shows once it is written. *Device-verified.*
- **A file that cannot be read is never written over.** One failed read of the ratings, the audiobook
  places or the songs kept together could leave only the newest change in the file. v0.4 shares the
  first two. *Covered by tests.*
- **Files a Mac leaves behind are not songs.** With Cinder's own library index on, the hidden `._` file
  beside each copied song was listed as a song. *Covered by a test.*
- **A backup put back over USB stays back, in v0.5.** Bookmarks, audiobook places and songs kept
  together are read again when the computer lets go of the drive. *Device-verified for songs kept
  together.*
- **A change to the Shelf's pins is one write, in v0.5,** so an interruption cannot leave a mix of old
  and new pins. *Covered by a test.*
- **Rebuilding the library says so, in v0.5.** Library ▸ Database shows "Rebuilding…" until it is done,
  and to keep the player on. Its bars no longer count audiobook chapters as songs.
  *Device-verified.*
- **Deleting a song closes its menu, in v0.5.** The deleted song's menu came back, and once the library
  had caught up it was empty and named after another song. *Covered by a test.*
- **An open folder or audiobook stays open when the library changes, in v0.5.** After a rescan the page
  could show another folder or book. *Covered by a test.*
- **Carry on names a folder or an audiobook, in v0.5,** where it said "Folders" or "Up Next".
  *Device-verified for an audiobook.*
- **Every toolbar button's name is whole in Controls, in v0.5,** with five buttons and at Huge too.
  "Bluetooth" was cut. *Device-verified.*
- **The busy ring keeps off the page's title, in v0.5.** With Bluetooth and Wi-Fi off, it was drawn
  over the end of a centred title while the library was read. *Device-verified.*
- **A pin's name is never broken inside a word, in v0.5.** "Alexandra" was split over two lines at
  Huge; it is drawn a little smaller instead. A second line no longer starts with a gap.
  *Device-verified; the gap is covered by a test.*
- **Notes keep clear of their switch, in v0.5.** Some ran to within a few pixels of it, and lines broke
  one word early. *Covered by the recorded previews.*
- **The artist and the times are larger on Now Playing at Big, in v0.5.** The artist is 24 px (was 22),
  the times 20 (was 17, or 18 with the cropped cover). Themes that set their own sizes keep them.
  *Device-verified.*
- **Places counts Up Next as Up Next does, in v0.5:** what is still to come. It was one more. Mood
  settings writes "5,111 of 5,155" like every other count.
  *Device-verified for Up Next.*
- **Two texts at Huge, in v0.5.** The visualiser's "play something" line was too small to read. On
  Playlists, without the Search option or with a hundred lists, the count ran into the word Shuffle.
  *Covered by tests.*
- **Repeat and Shuffle are saved when you press them, in v0.4.** Each was saved one press late, so a
  player switched off right after could come back with the old choice. *Covered by a test.*
- **The screen keeps moving while the library is checked for new songs.** After a rescan or a USB
  session it froze for about 0.3 s, up to twice every ten seconds for two minutes. v0.4 shares this.
  *Device-verified, v0.5.*
- **Swiping back from the left edge needs less travel.** 60 pixels instead of 100, as every other
  sideways swipe; many ordinary swipes stopped short and did nothing. v0.4 shares this. *Device-verified, v0.5.*
- **Help says how to get back to Sony's player, in v0.5.** Its first four lines, as in v0.4. The
  Quick panel's line says when the panel is switched off. *Covered by a test.*
- **Covers come up at once after a skip, in v0.5.** The next song on the same album keeps its sharp
  cover; before, a plain stand-in showed for two seconds or more while the picture was read again.
  Another album shows its small cover until the sharp one is ready. *Device-verified.*
- **Scrolling past a slider no longer moves it, in v0.5.** A scroll that began on a slider changed it,
  the alarm's volume and the FM dial too, and did not scroll. *Device-verified.*
- **Night follows the Brightness row again, in v0.5.** Its five steps dim the colours and covers at
  night, as in v0.4; before, the row did nothing then. White words on a deep accent colour are
  dimmed at night too. *Covered by tests.*
- **A swipe up chosen in v0.4 works in v0.5.** If it opened the menu, the sound pages, Bluetooth or
  Folders, it did nothing; it now opens the Shelf, as Settings says. *Covered by a test.*
- **Updates over Wi-Fi are signed.** The player installs one only if the maintainer signed it on their
  own computer, and every file matches. Before, it trusted whatever the release page held. v0.4 shares
  this. *Device-unverified: needs the first signed release.*
- **The Wi-Fi password shows as dots, in v0.5.** Show beside it reveals it until you leave the page.
  *Device-unverified.*
- **The alarm has its own sound and volume, in v0.5.** Clock and alarm chooses the last song, liked
  songs shuffled, or your soundscape. Your old volume comes back once it stops. *Device-unverified.*
- **The alarm plays after a restart with nothing to resume.** It stayed silent then, in v0.4 too.
  *Covered by tests.*
- **Save a bug report from the player, in v0.5.** Settings ▸ About ▸ Save a bug report puts the logs in
  `cinder_reports` on the drive, with song names, paths, Bluetooth addresses and device names taken
  out. The installer's report is cleaned the same way. Still look through it before you share it.
  *The player's report is device-verified.*
- **About says more, in v0.5:** how many options are installed, and a Licences page.
  *Device-verified.*
- **A restart no longer hangs now and then.** The screen froze and only holding Power helped. Sony's
  kernel can lock up if a file Cinder read every second is read while the player shuts down. Cinder
  now reads it only when it has to. v0.4 had this too. The `kernel`
  option also mends Sony's driver, so nothing else can cause it. *The hang was forced on a player and
  traced. Cinder's fix is covered by tests; the kernel's came back three times out of three under the
  same test, where the old one hung both times.*
- **A speaker's volume has a slider, in v0.5.** It is under the playing speaker in Wi-Fi ▸ Speakers.
  *Device-verified against a test speaker.*
- **The visualiser moves with the music.** It used to run up to a second early, by an amount that
  changed. It now follows what you hear through starts, skips, seeks and gapless albums, draws
  24-bit songs in full detail, and no longer stops for a moment several times a second. The Frame
  rate setting gives the rate it says, the low bands show twice the detail, and with Level scale on
  Auto a fade-out sinks. v0.4 shares the timing, the 24-bit songs and the detail.
  *Device-verified 12-23 on v0.5, wired; over Bluetooth the timing is a guess.*
- **Moods and Similar songs, in v0.5.** Send offline analysis from Flint, then open Places ▸
  Moods or Song info ▸ Similar songs. Shuffle the full mood, add songs to Up Next or save a
  playlist. Hold Library Shuffle to use a mood once. Settings ▸ Moods controls visibility and
  tap behaviour. Play for… can use the playing mood. *Device-verified 12-21, except sending from
  Flint over USB.*
- **Moods and Song info, in v0.5, drawn as designed.** Moods is a page of its own with larger tiles,
  and a mood opens on its buttons and songs, with their total length. In Song info the stars stand
  beside the cover, facts share lines, ReplayGain is there, and Playlist replaces Artist: tap the
  artist's name for their page. The buttons on every info page are lower.
  *Device-verified 12-22.*
- **Play next and Play later on every list, in v0.5.** Albums, artists, playlists and moods have
  Play and Shuffle, then Play next and Play later under them, in place of the + that had to be held
  to play next. A playlist's Edit (or a smart one's Rules) stands under its name, and a mood's Save
  beside its length. *Device-verified 12-22, except Rules.*
- **Pin more pages to the Shelf, in v0.5.** Moods, a mood's songs, Similar songs, Play for…, FM, USB-DAC,
  the Bluetooth receiver, Audiobooks and a single book, a folder, Noise cancelling and every Wi-Fi
  page can be pinned. Settings pages such as Theme, Storage and Updates said "Pinned" but kept
  an empty pin that took one of the six places. *Device-verified 12-22 for Moods, a mood and Storage.*
- **v0.5 uses about 13 MB less memory.** Memory it no longer needs goes back to the system when the
  screen goes off. *Device-verified 12-22: 64.5 MB before, 51.7 after.*
- **Stopping a speaker no longer freezes the screen, in v0.5.** A speaker that was slow to answer
  held the player for up to a second when you stopped it or played something here instead.
  *Device-verified 12-23.*
- **Lists stop at their end while you drag, with v0.5 in Chinese.** The end was measured from the
  English page, so a drag could stop short of the last row or run past it. Holding − or + on Clock and
  alarm missed its row for the same reason. *Covered by tests.*
- **A Back swipe no longer moves a slider (v0.5).** Started at the left edge level with Balance, the FM
  dial or the seek bar, it moved that instead of going back. *Device-verified 12-23 on Balance.*
- **Play answers after you seek while paused (v0.4 and v0.5).** Pause, move the bar, and press Play
  within about three seconds: the press did nothing, because the jump looked like music playing.
  *Device-verified 12-22.*
- **A song skipped to while paused starts at 0:00, in v0.5.** Pausing and pressing ▷ within a second
  gave the new song the old one's time on screen and in the saved place. *Device-verified 12-22.*
- **Long page names stay clear of the clock, in v0.5.** In themes that centre the name, "Similar
  songs" at Huge was drawn over the clock. *Host-tested, device-unverified.*
- **v0.5's screens checked against their design.** Bluetooth and Wi-Fi show devices and networks as
  cards with a button, and tiles for the rest. Restart, Rebuild, Set the clock and the like are
  buttons, not rows. Icons have smooth edges. The keyboard is as wide as the screen and grows at
  Huge, as do Places and Up Next's buttons. Audiobooks show how much is heard, Colours shows each
  palette's three colours, FM shows Scan and Record without scrolling, and the Power menu gains
  Screen off. About says which firmware Cinder is installed on. *Host-tested, device-unverified.*
- **Search puts the closest names first, in v0.5.** A name that is what you typed comes first, then
  names that start with it, then a word that starts with it, then the rest. For songs the title
  counts before the artist, and the artist before the album. The best three artists, three albums and
  eight songs come first, with the others under *More*. Before, results were in alphabetical order.
  *Device-verified 12-22 with a two-letter search.*
- **Any colour as the accent, in v0.5.** Settings ▸ Look ▸ Colours: the last dot opens 56 colours, each
  one readable on the background in use. A tap puts it on at once, with *Go back* and *Keep* below. A
  palette with an accent of its own keeps it, or *Use mine* puts yours there. *Host-tested,
  device-unverified.*
- **Every choice in a theme now shows, in v0.5.** Rows as cards, round corners on covers, tiles and
  buttons, square, pill and tick switches, bracket chips, the marks for the chosen row, and the weight of
  titles and rows were in the theme files but Cinder's own were drawn. *Host-tested, device-unverified.*
- **Themes can draw more, in v0.5.** Your own words on Now Playing and the lock, with the track number,
  album, next song, time or battery in them; boxes and lines; seek bars and small signs (a heart,
  playing or paused, shuffle) that follow the song, on the lock screen too; covers as a circle, arch, hexagon, ticket, slant or
  diamond; covers in greys, two colours or newspaper dots; a pattern on the page; a shadow, misprint or
  outline behind the title; and a wave, ruler or dots as the seek bar. *Host-tested, device-unverified.*
- **The clock and battery stay put, in v0.5.** They moved down a little between Now Playing and the
  Library. *Device-verified 12-22.*
- **Places grows at Huge, in v0.5,** and its words are larger at both sizes. Themes can now set its
  title, the tiles' icon, words, spacing and outline, and the list's height, words and icons.
  *Device-verified 12-22 at Big; Huge and themes host-tested.*
- **Clock, visualiser, USB-DAC and toolbar pages redrawn, in v0.5.** Set the clock with − and + on
  each part, and hold one to go faster; the time zone is on the same page. The visualisers are chosen
  from pictures. USB-DAC has a round start and stop button, and Now Playing shows only Stop while
  the sound comes from a computer or a phone. In Controls, pick the number of toolbar buttons, then
  tap a button to choose what it opens. *Host-tested; the USB-DAC page was opened on the player 12-22.*
- **Words that were cut short now fit, in v0.5.** "Rename", "Delete" and album lengths lost their
  ends at Huge. They are drawn a little smaller or on two lines instead.
  *Host-tested, device-unverified.*
- **Faster wake and smoother Artists.** Pressing Power just as the player fell asleep could take over
  a second, because the screen waited for the sound and touch drivers. Cinder now reads and switches
  them on another thread. In v0.5, scrolling Artists no longer stutters on its round pictures, and
  leaving USB storage says "Getting your music ready…". *Host-tested, device-unverified.*

- **What you did last is kept, in more cases (v0.4 and v0.5).** *Host-tested, device-unverified.*
  - A like, a rating or a playlist change made while the library is being read again is no longer
    lost.
  - Up Next and lists on the Shelf saved by v0.5 follow the same files when a library rebuild
    changes their song numbers, even while Cinder is closed.
  - If the current song disappears during USB storage, the next song starts at the beginning.
  - Starting without the SD card keeps the saved queue and place in v0.5, whether all of its songs
    are on the card or only some, until you play the next song or change Up Next.
  - Bookmarks, smart playlists and likes whose file could not be read are not written over.
- **Deleting an album keeps songs another album shares** (Flint's shared folders). Before, the other
  album lost them too. *Host-tested, device-unverified.*
- **A playlist song that is gone stays gone.** With several songs called "01 Intro.flac", another
  album's was played in its place. *Host-tested, device-unverified.*
- **FM and Bluetooth.** Turning the radio off now also stops sending it to Bluetooth, and going back
  to the headphone jack waits until the jack is free. *Device-unverified.*
- **The first tap after a wake works.** After a touch on a screen that Power had turned off, the next
  real tap was ignored. *Host-tested, device-unverified.*
- **USB storage and updates.** USB storage waits while an update downloads, a slow hand-over can no
  longer leave its screen stuck, and the player does not take the drive back while the computer
  still holds it. *Device-unverified.*
- **Safer installs.** Every helper is compared byte for byte before it is put in place, the saved
  original kernel is checked before it is written back, and a cut-short backup is refused by
  cinder-rescue. `cinder_wifi.txt` stays on the drive if a line in it could not be used.
  *Host-tested.*

- **Settings that could not be saved are kept, in v0.5.** On a full drive a change used to be lost
  without a word. Cinder now says so once, keeps a line at the top of Settings, and tries again until
  the change is saved. *Device-verified 2026-12-23 with writing blocked, not on a full drive.*
- **Last.fm and ListenBrainz from the phone page, in v0.5.** Link or unlink an account under *More*,
  as in v0.4. *Host-tested; a ListenBrainz test account on the player
  2026-12-23.*
- **Smaller v0.5 fixes.** *Tap again* to forget a Bluetooth device stays with the device you tapped,
  even if the list changes order. A tap on a Wi-Fi network or Bluetooth device whose row
  has just been taken by another does nothing. New music on a speaker that is slow to stop is no
  longer silenced by the old stop. *Host-tested; the slow speaker on the player 2026-12-23.*
- **The visualiser keeps time when turned on half way through a song (v0.4 and v0.5).** With wired
  headphones it used to guess the delay until playback next stopped. Two overlapping pieces of sound
  are no longer drawn twice. *Host-tested; turning it on mid-song on the player 2026-12-23.*
- **The CPU sleeps deeply again after a soundscape, the radio or AirPlay on wired headphones (v0.4
  and v0.5).** It used to stay lightly awake until the next song, which cost some
  battery. *Device-verified 2026-12-23 with a soundscape; not yet with the radio or AirPlay.*
- **A mood in Play for…, in v0.5.** *Mood* under *From* opens the six moods, and the list comes from
  the one you pick. Tap it again to change. It shows once your music has been analysed with Flint.
  *Device-verified 2026-12-23.*
- **Play for…, in v0.5.** Choose 15, 30 or 60 minutes, or any time from 5 minutes to 3 hours, and
  Cinder picks whole songs that come as close to it as they can. Open it from Places, or hold an
  album, artist or playlist. Pick from that list, the library, songs you have forgotten or ones you
  have never played. Songs you keep together stay together. *Mix again* deals another list and
  *Save* makes it a playlist. Nothing changes until *Play*, which puts your queue on the Shelf.
  *Device-verified 12-21.*

- **Two freezes fixed (v0.4 and v0.5).** Switching Wi-Fi off, or leaving its range, could stop the
  screen for 1.6 to 1.8 s on an idle player: the Wi-Fi driver's thread held the one awake core. It
  now takes its turn, and switching off takes about 0.5 s instead of 2. In development builds, turning
  the Bluetooth Receiver on or off no longer stops the screen (1.2 s before, 0.1 s now); picking a
  song while it is on still waits 0.7 s for the player. *Device-verified 12-21.*

- **No freeze when headphones go in or out (v0.4 and v0.5).** With the screen on, plugging or
  unplugging could stop it for about 0.7 s, because Cinder waited for the sound chip to finish
  switching. The wait is off the screen's thread now, and the volume still follows the new plug.
  *Device-unverified.*

- **Shuffle the whole library in v0.5.** Up Next keeps every playable song in the selected
  list, including tracks beyond the first 512. Choosing Albums groups tracks in disc and
  track order from the first shuffle. *Device-verified 12-21.*

- **A + for a new playlist, in v0.5.** In Library ▸ Playlists the button under Search names a new,
  empty playlist and opens it, ready for *Add songs*, which opens the song list. The list's first
  row, which opens the rules page, now says *New smart playlist*. *Device-verified 12-21.*
- **Likes survive a library rebuild (v0.4 and v0.5).** Likes were saved by the player's own song
  numbers, which are dealt again when its database is rebuilt: most likes then pointed at nothing,
  and `cinder_loved.tsv` told the PC they were unliked. Each like now also keeps its file's path,
  artist and title in `cinder_liked.conf`. A song that is away (card out) keeps its like, and a
  renamed file is found by its name. Older versions can still read the file. *Device-verified 12-21.*
- **New music shows whole (v0.4 and v0.5).** With Cinder's own index on, a new album was listed
  without its songs for some minutes after a copy. *Host-tested.*
- **Fixed in v0.5:** turning on *Play to this player* or *Share the drive* froze the player until
  it restarted itself. In *Play to this player* the phone's Pause stopped the song. Editing a
  playlist is quicker. An empty playlist wore the last page's cover. Search shows an artist's own
  photo. Preview's card counts clips correctly and sits over the cover, clear of ◁ ▷ and play.
  *Device-verified 12-21.*
- **Share the drive in v0.5.** Under Wi-Fi ▸ Options, turn on *Share the drive* and map the player
  (and its SD card, as a second address) as a network drive on a computer, or sync to it with Flint,
  as in v0.4. It uses v0.4's switch and address code, so a mapped drive keeps working. While a
  computer has the player in USB storage mode the share refuses requests, and a copy in progress is
  stopped and its part file deleted, as phone uploads are. Music copied in appears after one rescan.
  The server moved to the shared core; v0.4 is unchanged. *Host-tested, device-unverified.*
- **Preview in v0.5 (install option).** Places ▸ *Preview* plays 4 or 15 seconds of each song in
  Up Next, one after another, from its chorus where the library knows it. *Keep* plays the song in
  full as your queue; stopping, then Play, returns to the song and place you had. Clips never count
  as plays or scrobbles and do not set an album's sound. v0.5 no longer shows the old SensMe
  channels switch: Moods replaces it. *Host-tested, device-unverified.*
- **Bluetooth Debug log in v0.5.** The Bluetooth page has v0.4's *Debug log* switch: it records the
  radio's traffic for a bug report and saves it to the drive when switched off or full. It starts off
  after every restart. *Host-tested, device-unverified.*
- **Play to this player in v0.5.** Under Wi-Fi ▸ Options, *Play to this player* lets a phone or
  computer cast music to the Walkman from a DLNA app, as in v0.4. Now Playing shows the title the app
  sends; your own queue waits, paused, where you left it, and Shuffle, Repeat and Like point you to
  the sending device. *Host-tested, device-unverified.*
- **A sound for one song, and Device ▸ Base, in v0.5.** Sound ▸ Presets has *Remember for this
  song* beside *Remember for this album*: the song brings that preset ahead of its album's (v0.4's
  per-song lines, so a rollback keeps them). System ▸ Device ends with *Base*, the firmware Cinder
  is installed on (Sony stock or Walkman One), as in v0.4. *Host-tested.*
- **Your own artist photos in v0.5.** A JPG or PNG named after the artist in `cinder_artists` (on the
  player or the card, or Walkman One's `ARTIST-PHOTOS`) replaces the album cover in the Artists list,
  the grid and the artist page, as in v0.4. Hold an artist to *Hide photo* or *Show photo*; the
  choice is kept and the file is never touched. *Host-tested, device-unverified.*
- **Keep with next from the playlist editor.** Tap a song while editing a playlist to keep it with
  the song above (in this playlist); tap again to unlink. A line under the songs says how.
  *Host-tested.*
- **CUE albums in v0.5.** An album ripped as one file with a `.cue` sheet lists its tracks on the
  album page, as in v0.4. Tapping a track plays from its start, ◁ and ▷ move between tracks inside
  the file, and Now Playing and the scrobble log name the track. Songs and Up Next still show the
  file as one entry, as v0.4 does. *Host-tested, device-unverified.*
- **A picture as a playlist's cover, in v0.5.** Put JPG or PNG files in a `cinder_covers` folder on
  the player or the card, then choose Cover ▸ Picture on a playlist. The choice is saved in the
  playlist file the way v0.4 saves it, so both versions show the same picture. A picture that is
  gone, or over 8 MB, falls back to the automatic cover. *Host-tested, device-unverified.*
- **Likes from the PC, in v0.5.** A `cinder_liked_import.tsv` from likesync is merged into your
  likes when the library loads, and the file is renamed `.done`, as in v0.4.
  *Host-tested, device-unverified.*
- **Fetch missing lyrics and album art, in v0.5.** Wi-Fi ▸ Options has v0.4's two switches back,
  off by default. With Wi-Fi joined, the song playing gets lyrics from LRCLIB and its album a cover
  from MusicBrainz, saved beside the music, and they show straight away. Your own `.lrc` and cover
  files are never replaced, and lyrics are written whole or not at all. v0.4 now uses the same
  code. *Host-tested, device-unverified.*
- **Network pages say when Wi-Fi is off.** Radio, Media servers and Speakers show "Join a Wi-Fi
  network first" instead of searching while the player is not on a network. *Host-tested.*
- **Choice sheets grow at Huge.** The Size, Shuffle by, View and Preview length sheets now use the
  taller Huge rows the song menu already had (92 px instead of 80), as far as the screen allows.
  Sort keeps its compact rows so seven choices and the direction fit. *Host-tested.*
- **Up Next's song menu moves a queued song instead of copying it.** Inside Up Next, the menu of a song
  still to come offers *Move to next* and *Remove from Up Next*. Every other page keeps *Play next*
  and *Add to Up Next*.
  Tapping a played song still plays it again, now with a "Playing again" message and the header
  *Playing again* while it plays. *Keep with next* says where the link holds ("Kept with next: This
  album"), and it and *Go to artist* have their own icons (a chain, a person). *Play next* and *Add to
  Up Next* are now a pair: the same list, with the arrow on the top line or the bottom one.
  *Host-tested.*
- **The last volume step lands when you let go.** With the screen off, the final step of a held
  volume key could reach the 3.5 mm jack about half a second after the release. It is now written
  on the release itself. *Host-tested.*
- **Keep with next in v0.5 (first piece).** Hold a song and choose *Keep with next* to keep it
  with the song below it: that one always plays right after it, in every shuffle mode (Songs, Albums, Artists, Spread,
  the Shuffle buttons on pages, and Up Next's *Mix*). In an album or an artist's page you pick *This album* /
  *This artist* or *Everywhere*; in a playlist, *This playlist* (its own `#CINDER-GLUE`, as v0.4)
  or *Everywhere*. A thin bracket marks kept songs in Up Next, album and playlist lists, and
  *Unlink* names where a song is kept. Joins are kept by file path in `glue5.conf`, so a rescan
  keeps them and a deleted song's go with it. A song follows only one song, and a circle is
  refused. v0.4 does not read the file; playlist glue it reads as before. The Library's song list
  shows Everywhere joins as brackets too.
- **Phone uploads in v0.5, off while a computer has the drive.** A paired browser can send music
  files from the new Add music tab, through the same checks as v0.4 (music names only, one folder,
  2 GB, no replacing a file, a part file removed if the phone drops). Uploads and Delete music share
  the shell's single rescan. While USB storage is on, uploads are refused with a message on the
  page, and one running when the computer takes the drive is stopped and deleted, never left half
  written. *Host-tested, device-unverified.*
- **Next while paused names the song at once, and Previous stays paused.** The first Next on a paused
  player left the old title and time on screen until the next one; it now follows the press. Previous
  at the start of a paused song started the song before it; it now loads it paused, as Next does (v0.4
  too, through the shared shell). *Host-tested, device-unverified.*
- **No freeze when the headphone amp goes to standby.** Putting the DAC and amp to standby held the
  screen for about 0.3 s each time (after 30 s idle, or 3 s into Bluetooth playback with the screen
  lit); it is now written off the screen's thread, as waking it already was, and a Play after
  standby wakes it once, not twice. *Checked on the player on the jack; Bluetooth not yet.*
- **The Play button follows at once.** After a skip or a seek, Pause stopped the sound but the button
  could show "playing" for another 1 to 3 seconds. It now changes with the press. The same shell code
  serves v0.4. *Host-tested, device-unverified.*
- **The theme editor reaches every screen.** Songs, Album, Places and Equalizer have parts to click as Now
  Playing and the lock do: the return bar, the rows, the tiles and more, each with its choices. You can add your
  own pictures and font, drag stickers, and download the whole folder as a zip. *Tested in a browser.*

- **Send plays** under Places ▸ Wi-Fi ▸ Options sends new listens to ListenBrainz and Last.fm
  using accounts already set up on the player. It keeps the v0.4 preference and defaults off
  on a new setup. Options is available with Wi-Fi off so you can choose before connecting.
  Switching it off leaves the local log intact. *Layout checked at Big and Huge. Live delivery unverified.*

- **Album scrolling** now takes drags over the full height of the visible scroll bar, including
  the strip near the top that used to scroll the songs in the opposite direction.

- **Phone remote** under Places ▸ Wi-Fi ▸ Phone lets a paired browser see the playing song,
  pause or resume, skip and adjust volume on the same Wi-Fi network. New code changes the
  pairing code. Forget phones clears remembered browsers after confirmation. A paired phone
  can now show cached covers, like the current song, search the library, browse artists,
  albums and songs, play a song now or next, add it to the end and jump in Up Next.
  Library actions pause during external playback.
  *Host-tested, device-unverified.*

- **AirPlay** has its switch and status under Wi-Fi, and Now Playing shows the sender's song,
  artist, cover and clock while it plays. Shuffle, Repeat and Like leave the local queue and
  song alone while receiving. The local visualiser returns when AirPlay stops. *Device-unverified.*
- **Library header** is two rows on every library page: Sort, Filter, layout and Search share
  the top row with their captions back, and a full-width Shuffle with the song or album count
  sits under them. *Checked on the player at Big. Huge still open.*
- **Detail pages** put larger buttons in a full row below the cover. Play and Shuffle get
  equal space and the queue button is wider. *Checked on the player at Big. Huge still open.*
- **Settings** uses the space at the foot of the screen for more settings. The playing bar
  stays on music and source screens. *Checked on the player at Big. Huge still open.*
- **Long albums** show a draggable scroll bar while scrolling. It fades like the Library bar
  and follows the Edge bar setting. *Checked on the player at Big. Huge still open.*
- **Theme gallery** previews open with each theme's starting cover, toolbar and queue count.
  The editor still lets you inspect each layout separately. *Host-verified.*
- **Trying a theme** shows its toolbar on the first frame and restores the previous one on
  Go back. Your own toolbar still takes priority. *Device-unverified.*
- **Restoring a queue** updates Now Playing before you press Play, even when another song
  was loaded. *Device-verified 12-15, including the saved time.*
- **Swipe a row** in Settings ▸ Library lets you reverse the queue gestures or turn them off.
  By default, swiping right adds to the end and swiping left plays next. *Device-verified in Songs, including Off across a restart.*
- **Next songs at night** lets you swipe left under the small cover to remove a song and tap
  Undo to put it back. Swiping right there leaves playback alone. *Device-unverified.*
- **Hold a music pin on the Shelf** to play it next, queue it, shuffle it, add it to a playlist
  or open it. *Device-unverified.*
- **Moving bars** run at six frames per second while the playing row is visible. Turn them off
  in Settings ▸ Library for a still indicator. *Motion and Off device-verified, frame rate checked on host.*
- **Short messages** sit above the toolbar or return bar in a left-aligned strip with reversed
  colours. Longer messages can wrap to a second line. *Device-unverified.*
- **Themes can be made and shared in a browser, for v0.5.** The cinder-themes site shows every theme and
  palette drawn by Cinder itself, and has an editor that draws the real screens and gives the player's
  verdict as you type; it also comes as one file that works offline. Themes can pick six more fonts
  (serif, slab, narrow, clear, round, pixel), and a theme can bring a frame for the cover and a font of its own. Flint
  installs shared themes. *Not yet on a player.*
- **Trying themes no longer keeps memory.** A second after a theme change the freed memory goes back to the
  system: after trying eleven themes Cinder used less than before the first. *Device-verified.*
- **Themes can do almost anything.** Any part of Now Playing or the lock can be left out, and parts can go
  anywhere, over the cover or each other; only what cannot be drawn, or is too slow, is refused, and the
  rest is shown as a warning. New: a round cover, a fade or two colours behind the page, a colour, font and
  size for each part, stickers, a theme's own play and skip pictures, and the transport as a column. A
  frame or stickers no longer slow Now Playing (drawn once a song). The editor deletes, adds back and
  drags parts, with yellow warnings and red refusals. Twelve new shared themes. Theme fonts are freed when
  the theme changes. *Not yet on a player.*
- **Internet radio and speakers in v0.5.** Wi-Fi has a tile for each. Internet radio plays the stations
  in v0.4's `cinder_radio.txt`, finds new ones by name, genre or town (radio-browser.info), and takes a
  station's address typed in; next and back step through the saved ones, and Now Playing shows the
  station and what it says is on. Speakers plays Up Next on a Sonos, a Chromecast or another DLNA
  speaker: play, skip, the bar, lyrics, hearts, scrobbles and the volume buttons all follow it, songs
  you pick go to it, and "Play on this player" brings the music back to the same place. Speakers found
  once are listed at once. Radio and the speaker search are checked on the player; playing on a
  speaker is not, yet.
- **Media servers in v0.5.** Wi-Fi ▸ Servers finds DLNA servers on the network, opens their folders,
  searches them and plays their songs over Wi-Fi: play, skip and the bar follow, Now Playing shows the
  title, artist and cover, and one song starts the next. A song the player cannot play says so.
  Long folders open 200 at a time. *Device-verified on the headphone jack.*
- **Bluetooth receiver in v0.5.** Bluetooth ▸ Receiver: a phone or PC plays through the headphone jack. The
  page asks about pairing, says who is connected and in which codec, and picks the codec. It stays on when
  you leave the page; its switch, or any other music, ends it. *Device-verified up to waiting for a phone;
  a phone playing is not, yet.*
- **The title on Now Playing leads back to its source, in v0.5.** FM, USB-DAC, Internet radio and the
  receiver open their own screens, and a media server's song opens its folder.
- **New music shows up without a restart, in v0.5 and v0.4.** With Cinder's own library index on,
  Rebuild (and a rescan after a copy) updated Sony's library but not the index until the next start,
  and v0.5 never updated it at all.
- **Finding a station no longer loses the station list.** If `cinder_radio.txt` held a character saved in
  an old Windows encoding, or could not be read for a moment, v0.4 wrote the new station over the whole
  list. It now leaves the file alone and says so.
- **Larger play and skip buttons, in v0.5.** On Now Playing at Big, the track times are smaller and sit at
  the ends of the bar, and play, previous and next grow up between them. The album's name follows the
  artist's. The other built-in themes keep their own sizes.
- **Larger icons and one clock size, in v0.5.** Now Playing's bottom buttons are icons alone, 40 %
  larger (a theme can still ask for the words: `toolbar = labels`). The clock and the battery number
  are the same size on every screen, and larger on Now Playing, as is the codec badge.
- **A shorter top bar and larger playing buttons, in v0.5.** The line with the clock and the battery
  on Now Playing and the lock screen is 36 px instead of 44, in every theme. Shuffle, previous, play,
  next and repeat get the room, so they are larger to see and to hit.
- **Lists get the whole screen while you scroll, in v0.5.** Scrolling down slides the Library's
  Shuffle / Sort / Filter strip and the playing bar away; scrolling up brings both back, and they are
  always there at the top and the end of a list. The playing bar does the same on album, artist,
  playlist and settings pages. The A–Z bar (or scroll bar) fades in while you scroll and out 1.5 s
  later, so rows and covers use the full width. Not yet checked on the player.
- **One icon for Bluetooth, Wi-Fi and loading, in v0.5.** Beside the battery on every screen: the
  Wi-Fi sign, with the Bluetooth rune as its dot when both are on. Bright is connected, faint is on
  with nothing connected, and a ring turns round it while the player searches, connects or loads; the
  ring used to turn only while the library loaded. To make room, the sleep timer is a moon with the
  minutes left (END for the end of the song), in Look ▸ Top bar too, and the word NIGHT is gone. Not
  yet checked on the player.
- **The Quick panel opens Bluetooth and Wi-Fi, in v0.5.** Tap the name for its page, the switch to
  turn it on or off. Each shows what it is connected to. At Huge the Wi-Fi row no longer runs under
  Close. Not yet checked on the player.
- **Larger text in v0.5.** At Big, the default, list and settings text is now the size of Sony's own
  player or a little larger; it was 6 to 10 % smaller. Huge goes up with it, about 18 % over Big. Every
  page, sheet and built-in theme moved together. With the whole cover showing, Now Playing's artist
  line has less room and stays smaller than Sony's; Look ▸ Cover ▸ Crop gives it the full size. Not
  yet checked on the player.
- **Presets, Compare and fine Bluetooth volume in v0.5.** Sound ▸ Presets keeps the whole sound under a
  name: save, load, rename, delete. "Remember for this album" lets an album bring its preset and puts
  yours back after it. Compare holds two sounds, A and B, to switch between while you listen. Fine
  volume (Bluetooth ▸ Sound quality) splits one step of the headphones into half decibels, over 1, 2
  or 3 dB. v0.4's presets, albums and A/B sounds are there already. Not yet checked on the player.
- **v0.5's Now Playing shows what you hear.** With FM or USB-DAC on, it kept showing the last song,
  paused. Now Playing, the lock screen and the return bar now show the station or the computer's
  sound instead; next and back step through saved stations, and the title opens that source's page.
  A file that is not in the library no longer wears the last song's cover. Not yet checked on the
  player.
- **The rest of Sound, and Soundscapes, in v0.5.** Sound ▸ Equalizers gains DAC EQ (five bands in the
  codec, for the headphone jack), Volume curve (Sony, Smooth or Mine) and Headphone EQ; More effects
  gains Crossfeed; Noise cancelling appears while Sony's earphones are in. Places ▸ Soundscapes has the
  ten sounds and a level for each case: on its own, and with music. All on v0.4's settings. Not yet
  checked on the player.
- **v0.5's equalizer works on the headphone jack.** It was silent there: Sony's ten bands were held
  flat for the codec's, and the codec was never given its curve. The last position of a dragged
  slider or the radio dial could also be saved without being applied.
- **Folders and Audiobooks in v0.5.** The Library's Show list has Folders: the drive as it is, a
  folder at a time, its subfolders and then its songs; a song plays its folder from there, and Back
  goes up a level. Places ▸ Audiobooks lists the books by author with how far you are, and a book's
  page has Resume, Bookmark, its bookmarks, its chapters (Heard, how far in, or how long) and Sleep at
  chapter end. The place is the same file v0.4 keeps, so both versions resume the same spot. Folders
  checked on the player; with Folders turned off the Library now falls back to Songs instead of staying
  in the last folder. Audiobooks not yet checked on the player.
- **FM radio and USB-DAC in v0.5.** Places ▸ FM radio shows the frequency large, STEREO or MONO,
  the signal and a dial you tap or drag to tune, with ±0.1, Seek, Scan, Bluetooth out and Record.
  Save station keeps the one on the dial, as many as you like; a scan adds what it finds and never
  drops a saved one. Places ▸ USB-DAC is laid out like Now Playing: the computer's rate and bit depth, where
  the sound goes, the running time and drops, Low latency and Start. Both drive the same player
  services as v0.4. Not yet checked on the player.
- **Seven built-in themes, each a file.** v0.4's Nocturne, Terminal and Clock come back as themes,
  and Big Art, Ledger and Paper Soft now look as designed: Big Art's cover runs to the top with the
  title on it, Ledger shows the time played largest with the song's facts beside a small cover, and
  Clock puts the time and date where the cover was. Themes can now use a mono font, dashed lines,
  capital headers, a seek bar of cells, and words in place of icons. A listener on v0.4's Nocturne,
  Terminal or Clock keeps it.
- **v0.5 has a first start, Help and a charging sign.** A welcome page shows once (how much music was
  found, Size, Theme and four gestures); Places ▸ Help lists the gestures and opens it again. A bolt
  before the battery number pulses while charging and holds steady when full or held at 90 % by
  Battery care (#71), and Settings ▸ Power leads with the battery in words. About names the build.
  Checked on the player 12-08, except the steady and no-cable states of the bolt.
- **v0.5's time zone sees a sync's change.** It read a file it has no right to open, so a zone picked
  on the player never gave way to the zone a sync measured; it now takes the value from the Wi-Fi
  status. Checked on the player 12-08.
- **v0.5 has Wi-Fi:** a Wi-Fi place (switch, the joined network, Options), Networks (join, type a
  password, forget with a second tap, look again, add a network by name) and Join at start, all on
  v0.4's settings and the shell's own Wi-Fi worker.
- **v0.5 has USB storage and "When a cable is in":** the USB storage screen with Disconnect; System
  ▸ Storage gains "Use as USB storage" and "When a cable is in" (Ask, Storage, Charge only). Ask
  brings up "A computer is connected" once each time a computer is plugged in. v0.4 still enters
  storage at once, as before.
- **v0.5 has the visualiser:** tap the cover on Now Playing to swap it for the visualiser, swipe
  it for the next of the 13 styles (its name fades in), hold it to choose. Look ▸ Visualiser has
  the chooser, Over the cover (the cover dimmed behind it), Peak markers, and v0.4's analyser
  settings with every option v0.4 has (Response, Bands, Level scale, Range, Frame rate), read
  from the same settings.
- **v0.5 can delete music:** Library ▸ "Delete music from the player" (v0.4's setting) adds
  "Delete from the player" to Song info and Album info; a second tap within 3 s deletes, then the
  library rescans.
- **v0.5 Settings are laid out as designed:** Size, Look, Sound, Playback, Library, Controls,
  Power and System, each setting in one place. Sound is reachable from Settings and gains an
  Equalizers page (Equalizer, Tone control, Clear Bass) and an Output section (Volume limit,
  Native DSD); the Edge bar moves to Look and Start on to Playback. Choice rows are equal columns.
- **v0.5 Settings gain Storage, Language and Reset settings** (System), **Shuffle** (what the
  Shuffle button mixes: songs, albums, artists or spread; v0.4's setting) and **swipe up / swipe
  down on Now Playing** (Controls). Language switches the words at once; Reset keeps the library,
  what is playing and the Shelf.
- **v0.5 Settings gain Clock and alarm, Database, Even the volume, Line out and toolbar tiles.**
  Clock and alarm sets the hour and minute and the alarm (v0.4's settings); Library ▸ Database
  counts the songs, rebuilds and shows how many are on the player and the card; Sound ▸ Even the
  volume picks Off, Tags (ReplayGain, with Album gain) or Sony's normaliser; Line out locks the
  jack's volume; Controls shows the toolbar as tiles, and tapping one picks its button.

### Fixed

- **Audiobook pins keep your latest place** (#94). Even a chapter pinned in an earlier build opens
  the book page. Tap Resume to continue from where you stopped, with the remaining chapters in order.
  Music pins still start at the time you pinned. *Covered by tests, device-unverified.*
- **Vinyl processor: Standard now does something, and each character is the one named.** Cinder sent
  the list position as Sony's preset number. Preset 0, "Standard", has every part of the effect
  switched off, and "Surface Noise" had no noise in it. Cinder now sends the four presets Sony's own
  player sends. *Read from the player's preset file and Sony's app; not yet heard on a player.*
- **Shuffle on Albums plays whole albums again.** In the usual Library layout it mixed single songs. Songs shuffles
  songs, Artists goes an artist at a time, and the button says which. *Covered by tests; device-unverified.*
- **The words beside the back arrow on an album or artist page say where it goes** (#92). *Covered by tests;
  device-unverified.*

### Added

- **Hold ◁ or ▷ to go back or forward in a song** (#93). The time moves on the seek bar while you hold, and the song
  goes there when you let go. A short press still skips, now as you let go. *Covered by tests; device-unverified.*
- **Undo on the Up Next page**, for the last ten changes. It still works after the song changes. *Covered by tests;
  device-unverified.*
- **Keep a list in the Shelf's Carry on** (#94). Hold its card and tap Keep: it stays, with all its songs and your
  latest place, until it has played out. Two can be kept.
  *Covered by tests; device-unverified.*

## [0.4.6] — 2026-12-25

- **AAC plays at the right speed on AirPods (#73).** They keep the Bluetooth link at 48 kHz and refuse the
  change to a song's 44.1, so most music played 9 % fast. Such songs are now converted to the link's
  rate; headphones that accept the change get the song as it is. *Host-tested with a stand-in for such
  headphones; device-unverified.*
- **The place in a song is kept after a rescan, in v0.4.** When the library was read again while a song
  played, its place was not saved until the next song, so a restart went back to where the rescan began.
  *Host-tested.*

- **Change the player's settings on a computer (#66).** The themes site has a
  [Player settings](https://superwilso.github.io/cinder-themes/settings/) page: it opens the player's drive in
  Chrome or Edge (other browsers: the settings files), shows every setting by name with its choices, and
  writes only the lines you change. Nothing leaves the browser. v0.5 uses the new settings as soon as you
  unplug, with the volume left alone; v0.4 needs a restart. *Host-tested.*
- **Audiobooks without music can be reached (#72).** With only audiobooks on the player, the Menu said
  Empty and the Library said there was no music. The Menu now counts the audiobooks, and the Library
  opens them. *Host-tested.*
- **Picking and skipping songs no longer freezes the screen, in development builds.** A skip held the screen
  for about a second and a pick for 0.8 s, all inside Sony's player. Those calls now have a thread of their
  own. An empty file `cinder_no_player_thread` on the drive turns that off from the next start. Release
  builds do not have it yet. *Device-verified on the headphone jack.*
- **A seek straight after Play lands.** For about a second after a song started, dragging the bar moved the
  bar and not the music. *Device-verified.*
- **An install no longer removes the low-latency USB DAC.** A package copied over by hand does not carry
  the module, and the install deleted the one already there, so the Low latency switch disappeared while
  the option stayed on. The install now keeps it when it is the right version. *Host-tested.*
- **Next works before the first Play after a start.** The list waits in Cinder until the first ▶, so ▷
  pressed before it did nothing. It now starts the next song. *Device-verified, in v0.4 and v0.5.*

- **Radio stations and streams under 44.1 kHz play at the right speed.** On the headphone jack a
  22 kHz stream, usual for talk radio, played twice as fast and an octave high. Cinder now converts
  anything under 44.1 kHz first. *Device-verified.*
- **A media server's song that cannot be fetched says so.** Now Playing stayed on it, as if it played.
  *Device-verified.*
- **A media server's folder lists up to 5,000 songs, not 2,000.**
- **A Sonos is no longer listed as a media server.** Its songs only open on another Sonos.
- **A media server's folder that ends in a picture or a video opens.** The player asked for the rest of
  it for ever. *Device-verified.*
- **A playlist finds a song the PC renamed.** The playlist kept the old file name, so it counted the
  song and did not show it. The song is now found again by the artist and title the playlist keeps.
  *Host-tested.*
- **One artist, one entry, whichever apostrophe the tags use.** An album tagged D'Angelo and one
  tagged D’Angelo were two artists. The spelling most songs have is the one shown. *Host-tested.*
- **Picking a song turns FM off.** Both could play at once. With USB-DAC on, a song that starts is
  what Now Playing shows. *Device-verified for FM; USB-DAC not yet checked on the player.*
- **Bluetooth Receiver with the screen off (#64).** Cinder no longer enters early suspend while the
  receiver is on. It did, off the cable, and an iPhone's stream could stick and loop, after which
  leaving the mode hung. *Device-unverified: needs a long screen-off session with a phone.*
- **Hold no longer switches the Receiver off.** Flipping the switch left the Receiver page, which
  ended the stream. *Device-verified with an iPhone, a short flip.*
- **Songs cast to a speaker are scrobbled and counted.** None were. *Device-verified on a Sonos.*
- **Play goes on with the speaker's song after a cast stops by itself.** When Wi-Fi went off or the
  speaker was lost, Now Playing kept the speaker's song, but Play went on with the song the cast had
  begun with, under the wrong title. It now plays the song shown, from where the speaker got to.
  *Host-tested; the resume itself is device-verified.*
- **A hung Sony call restarts Cinder, not the player.** Cinder now restarts itself once per boot and
  comes back paused where it was. It lets go of Sony's player first: with a song playing, the old
  session kept the audio and nothing would play afterwards. If Sony's player does not let go, the
  player restarts instead (see the next entry). *Device-verified with a test hook on the dev build.*
- **A second one restarts the player by itself.** The banner now says AUDIO STOPPED — RESTARTING. It
  waits until the player has been up ten minutes, and while a computer has the drives or an update is
  being written; until then it says RESTART, as before. *Device-verified with the same test hook.*
- **A hung Sony call with a computer connected no longer flashes the USB screen every second.** The
  automatic USB storage waits for the restart. *Host-tested.*
- **A respawned Cinder brings itself up.** After a crash restart it came back with no library and no
  audio, because Sony's app manager only foregrounds the first run. *Device-verified.*
- **One crash no longer lands you on stock.** A second within ten minutes still does.
  *Device-unverified.*
- **"Start Cinder again" also works after the boot guard switched Cinder off.** *Device-unverified.*

## [0.4.5] — 2026-12-11

### Fixed

- **Internet radio says "Set the clock first" when the clock is wrong.** With the clock reset to
  before 2020, every secure (https) station failed its certificate check and showed "The station
  did not answer" (reported from an NW-A36). *Device-unverified.*
- **Wi-Fi ▸ Options ▸ Share the drive shows the whole address.** At a bigger text size the address
  was cut with "…", so it could not be typed into a computer (reported from an NW-A36). It now drops
  `http://`, then the card's `(-sd)`, until it fits. *Device-unverified.*
- **A Wi-Fi speaker stopped after every song.** Cinder read the position a stopped speaker reported
  (0:00:00 on a Sonos, it seems) as "stopped near the start", so the cast ended instead of going on.
  Only the position heard while it played counts now.
  *Device-unverified.*
- **Songs queued while playing on a Wi-Fi speaker never reached it.** The speaker now gets the new
  Up Next after the song playing. *Device-unverified.*
- **Cassette tapes and Winamp skins made for Wampy now show** (#70). Tapes stored as Wampy builds
  them (`tape.pkm`, and a reel as `atlas.pkm` with `atlas.txt`) were skipped, so Cassette fell back
  to Cinder's drawn tape. Cinder now reads ETC1 `.pkm` pictures and reel atlases, and looks in
  Wampy's folders on the drive (`wampy/skins/cassette/`, `wampy/skins/winamp/`) as well as its own.
- Survey this player: the live map now removes the storage chip's serial (`emmc_boot_serial`, in the
  kernel command line and the kernel log) and the kernel's random boot and install IDs. The NW-A36
  survey's owner had to take them out by hand.
- **A Wi-Fi speaker stays chosen after the queue ends (#67).** When the last song finished on a
  speaker, the cast ended, so the next album played on the player and Wi-Fi went off two minutes
  after the screen. For ten minutes after the end, songs you play go to the same speaker, and Wi-Fi
  stays on for it. Stopping the cast ends that early. *Device-unverified.*
- **Korean, Japanese and Chinese names draw together (#69).** Only one of Sony's CJK fonts could
  be loaded per start, because reading one took 82 MB or more of memory. A library with Japanese
  and Korean names showed whichever came second as empty boxes. Sony's fonts are now read one
  character at a time: the first Japanese character costs 5.6 MB on the player instead of 82 MB,
  and every script can draw at once. This also removes the pause the first CJK title caused.
  *Device-verified* for memory; Korean next to Japanese checked on the computer only.
- **A tap on the status bar no longer turns Bluetooth receiver mode off (#64).** The left of the
  status bar opens Now Playing, which closed the receiver page, and closing that page ends receiver
  mode. Mid-song it looked like the phone had disconnected. While the receiver is on, that part of
  the bar now does nothing. *Device-verified* cause (three taps in one session); the fix is tested
  on the computer.
- **Updates take on Walkman One versions other than 3.02 (#62).** When the installer cannot ask
  the player for its key (macOS, or no administrator rights), it reads the drive instead. It took
  Cinder's log as saying "stock" on any Walkman One but 3.02, staged the stock-keyed package, and
  Sony's updater dropped it without a word. Cinder now logs the firmware at every start, from the
  same marker the player-side install reads, and the installer falls back to that install's answer
  for older logs. *Device-unverified.*
- **Skipping past the last song starts the list's first one.** After playback had been opened in the
  middle of a list, ▷ on the last song could go back to that middle song, not the first.
  *Device-verified.*
- **No freeze of about a second when Bluetooth wakes from idle.** The render loop waited up to 0.9 s
  for the radio, then 0.75 s for the NFC reader to open. The radio is now checked on the next frames,
  and the reader opens on its own thread. The radio gets 3 s to come up before the connect is tried: with
  0.9 s a wake could be refused and left to the next retry. *Device-verified: no pass over 63 ms on the
  wake, 57 ms when switched on by hand (was 998 and 771).*
- **No library scan right before an update's restart.** When an update was copied to the player over
  USB, ejecting started a scan that the update's restart could interrupt, which is known to leave an
  empty library. The scan is skipped for that session, and the log says so; music copied in the same session
  is found by the next scan. *Harness-tested; device-unverified.*
- **A launcher cut off while being copied is refused.** The install checks looked for a line well before
  the launcher's end, so a copy cut after it passed. They now require the last line.
- **The drive share's password and the phone remote's code are never a fixed value.** If the random
  source could not be read they came out as `aaaaaaaa` and `000000`; Cinder now waits until it can.
- **A `.wsz` skin cannot run the player out of memory.** Only a skin's own sheets are unpacked, with a
  limit on the total.
- The links on a release page work (they were 404, *Read RECOVERY.md first* included).
- `make clean-all` is gone: it deleted the tracked notes in `analysis/`.
- `cinder-bootimg` stops when it is out of memory, and what it writes is on the disk before it says so.
- `probe` and the player shim keep their hex dumps inside their buffers, and an FM recording's
  permissions are set before it takes its final name.
- **Updating from a Mac reaches the player** (#62). The player answers the update command at once but
  acts on it 200 ms later, and only on the last USB event it saw. The Mac installer let go of the
  USB connection straight after the answer, macOS reset it, and that reset could replace the update
  request: the player stayed on the old version. The installer now keeps the connection until the
  player has restarted, uses one connection for the whole exchange, and no longer takes a broken
  connection for success. *Found by reading the player's and libusb's code; not run on a Mac.*
- The installer no longer says "The update did not take" while the player is still on its way to
  restarting. It waits four minutes.
- "Save a report" includes the start before the last one, where a black screen leaves its log.
- **The first play after a start continues where you stopped.** The song came back and the bar
  showed the saved place, but playback began at 0:00: the rule "another song at the front of an
  edited queue starts from zero" also caught the player that had just started and was on no song.
  The same fix covers the first play after USB storage, FM and USB-DAC. *Device-verified after a
  restart; the other three device-unverified.*
- `cinder-home/tools/screenshot.sh`: its last-resort route (reading the panel) works again.
- **Updating with a microSD card in the player installs the update** (#62). The player writes its
  marker file to a card too, so the installer saw two "players" and could copy the update to the
  card, where the player's updater never looks: it reinstalled the old package still on the
  player, and the page said "The update did not take". The installer now offers only the
  player's own storage when a card is in. The update steps also say why the cable stays in: the
  update's own restart is the one time a cable does not send the player to Sony's player.
- **`tools/cinder-install.sh --rollback` restores v0.4 after two v0.5 installs in a row.** The second
  install backed up the first v0.5 build over the kept v0.4 binary, so a rollback put v0.5 back.
- **An artist's albums are no longer in a random-looking order** (#61). Albums from the same year,
  or with no year, were listed in the order they reached the player; they are now in title order,
  after the newest year first.
- **`tools/cinder-install.sh --rollback` now restores the previous binary.** It backed up the
  current binary over the one it was about to restore, so a rollback reinstalled what was already
  there.
- **Auto power-off no longer switches the player off mid-song.** After 30 minutes of listening
  with the screen off and no button pressed, one late position update could make Cinder think
  nothing was playing, and it powered off; pausing after a long listen powered off at once the same
  way. The countdown now starts when the music stops. *Device-verified: a 74-minute screen-off listen
  with no button pressed stayed on.*
- **`long_ring`: pausing no longer skips about 12 seconds of the song.** The long ring is
  dropped on a pause, and Sony's player resumed from where it had decoded to, a whole ring
  ahead; Now Playing then ran 12 s behind the music. Cinder now puts the player back at the
  position you heard when it pauses. *Device-verified on a jack capture rig (pause, resume and
  seek).*

### Changed

- **Tapping the song that is playing, in an album, a playlist or any list, plays that list from it
  without restarting the song.** Up Next becomes that list; the toast says how many songs play next
  and has **Undo**, which puts the old Up Next back. The "This is the current song" question is gone.
  *Device-verified.*
- **When a delete fails, Cinder says how many files could not go** ("1 of 10 files could not be
  deleted"), in v0.4 and v0.5.
- The installer stops, before it changes anything, on a player that is neither NW-A50 nor NW-A30
  series (an A40, say, on Walkman One, which gives every model the same key). `cinder-kernel.sh`
  also refuses to write its kernel to anything but an NW-A50.
- v0.5 text, switches, rows and sheets use the live player's sizes: page titles shrink when long
  instead of being cut, settings rows keep one height, sheets have a kicker and a title, Sort ticks
  its choice and says "A to Z, newest, most" or "Reversed".
- Releases 0.1 to 0.3 are in [`docs/CHANGELOG-0.1-0.3.md`](docs/CHANGELOG-0.1-0.3.md).
- The Bluetooth and NFC code is out of `main.cpp`, in five files (`bt_radio.h`, `bt_volume.h`,
  `bt_link.h`, `bt_nfc.h`, `bt_connect.h`).
- **Scrobbles name the main artist, and guests go in the title.** A song credited "Ezra Collective,
  Olivia Dean" or "Eminem feat. Royce da 5′9″" was logged under that whole credit, which Last.fm
  treats as an artist of its own. The log now takes the main artist from the file's own tags: the
  first of several ARTIST values (or Picard's ARTISTS), the album artist when the credit starts with
  it, or the name before "feat.". The guests join the title as "(feat. …)" unless it already names
  them. Band names such as AC/DC or Earth, Wind & Fire are never split. Every uploader of
  `.scrobbler.log` (the player's own, Flint, others) gets the same names.
- **An artist's albums are in plain A–Z order by default, and you can pick another** (#61). Tap the
  order at the right of the ALBUMS header to switch between A–Z, newest first and oldest first;
  the choice is remembered. rc2 listed the newest year first, then titles.
- **Big view is the default.** A first start, or a settings file from before the switch existed,
  opens in Big view. A saved choice is kept, so a player set to the normal size stays that way.

### Added

- **v0.5 matches the live player on the design board** (*device-unverified*; previews only, progress
  in the Feature map of [`docs/PLAN_v0.5.md`](docs/PLAN_v0.5.md)):
  - album, artist and playlist pages name what they are, carry two data lines under the title
    (year, songs, length, format and bit depth, genre), end with a STATS strip, and have a "+"
    button that adds the page's songs to Up Next; albums end with "More <genre>";
  - tapping a page's cover opens Album, Artist or Playlist info: size, format and bit depth, Hi-Res,
    ReplayGain, when a playlist was updated, an artist's years; dates read "today", "3 days ago";
  - smart playlists: rules for when a song was added, its rating, when it was played, its format and
    the order, made from "New playlist" and changed with "Rules". They are saved views in
    `/contents/cinder_views.conf`, so v0.4 shows them too;
  - Library ▸ Folders switch (on by default): off takes Folders out of Places;
  - the A–Z rail in every Library layout, round artists, search results under ARTISTS / ALBUMS /
    SONGS, a liked mark on song rows, the live volume readout, outline icons in Settings;
  - Up Next shows Previously played above Now Playing and opens at Now Playing.
- `tools/live_compare/`: pictures each screen of v0.4, v0.5 and the live player side by side.
- **NW-A30 series on Walkman One, for testing** (#68; *device-unverified*: surveyed on one NW-A36,
  not yet installed on one). The installer reads the model from `ro.model.number`, leaves out the
  faster kernel and the low-latency USB DAC (both built for the A50's board), and installs
  `cinder_a30fm.ko` with FM: on the A30, Sony's board code leaves a dead WM1 microcontroller on the
  FM tuner's I2C address, and the module gives the address back so the signal meter and fast scan
  work. On an A50 the module refuses to load and changes nothing (checked on the A55).
- **Survey this player**, in the installer's page and as `cinder-installer --survey`, for a model
  Cinder does not run on yet (#68). A read-only package reads the player's firmware files in Sony's
  updater; with adb, a second step maps the running player (processes, sockets, sound devices,
  sysfs). Both are checked for serial numbers and addresses and saved as one `cinder-survey.zip` to
  attach to an issue, with a "does Cinder fit?" report. A key Cinder has no package for is refused
  and shown. `--survey-full` (a tick box) also copies Sony's audio, Bluetooth and USB libraries, only
  when the maintainer asks. The updater survey is *device-verified* on an NW-A55 on stock firmware;
  no other model yet.
- Every third-party licence text, in `THIRD_PARTY_LICENSES.txt` in `cinder-extras.zip`.
- CI checks v0.5's app against `cinder.h` and boots it in the harness, builds the payload on pull
  requests that touch any of its sources, and reports the tests' coverage.
- **Big cover in Nocturne** (#63). Settings ▸ Now Playing ▸ **Big cover** draws Nocturne's cover
  full width under the status bar, where the Cinder style puts it, instead of the inset one. The
  codec line moves to the status bar, which already shows it. Off by default.

### Security

- The CI jobs run with read-only repository permissions, and so do the release's build jobs. The
  actions other people publish are pinned to a commit in the release and edge workflows.

## [0.4.4] — 2026-11-24

### Added

- **Big cover at night** (Settings ▸ Now Playing, off by default; #60). Night normally shows a
  small, dark cover; with this on it shows the full cover and the day screen instead, still in the
  night colours and with the cover dimmed to match, so it does not light up a dark room.
- **`long_ring` (Advanced, off by default): longer sleeps during headphone playback.** The
  player's low-power playback path lets the main processor sleep until its music buffer is nearly
  empty; Sony's software asks for a 1 s buffer. With `long_ring` in `cinder_advanced.conf` Cinder
  asks for the largest the kernel allows (2 MB, about 12 s of CD-quality music), so the processor
  wakes about ten times less often. The research behind it is `analysis/RE_lowest_power_wired.md`.
  *Known issue: skipping to another song while it is on can break up the audio; leave it off for
  now.* No battery gain was measured on the player.
- **AirPlay shows the song.** Now Playing shows the title, artist and cover the sending phone or
  computer names, instead of just "AirPlay", and the song's own time and length when the
  sender gives them. Both receivers (AirPlay and AirPlay 2) now pass the
  sender's song details to Cinder. *Device-verified from an iPhone (AirPlay 2).*
- **Holding the Library scrollbar shows the letter you are at**, in a large square in the middle of
  the list, as Sony's player does. On every sort that has the A–Z rail (Z–A artist sorts included).
  *Host-tested; device-tested on Songs.*
- **Styles now dress the settings screens and the Library too.** Nocturne (and Clock) and Terminal
  (and Cassette and Winamp) restyle the rows, section labels, choice chips, switches, the main
  button, the header and the Now Playing bar, not only Now Playing; in the Library, the list type,
  the tabs, the shuffle/Play bands, the chosen and playing marks and the rules between rows (album,
  artist and playlist pages too). Every tap target stays where it was.
  Making your own style is one file now: see `docs/STYLES.md`. *Host-tested (previews, and every
  screen in every style at every text size); device-unverified.*

- **Album pages show the album's length** beside the year and track count, and **Up Next shows
  the time left** (the rest of the playing track and everything after it). Either is left out
  when a track's length is unknown, rather than show a wrong total. *Host-tested; device-unverified.*
- **Artist photos on the Artists tab.** Put `<Artist>.jpg` or `.png` in a `cinder_artists` folder
  on the player or the card, named as the artist shows in the tab; a name with `/` is written
  `%2F` (`AC%2FDC.jpg`). Photos made for Patchman's `ARTIST-PHOTOS` folder work too. Cropped to a
  square, cached once, and loaded in the background after the drive is ready. *Host-tested;
  device-unverified.*
- **Glue songs together in a playlist.** In the playlist editor, tap a song to glue it to the one
  above; a bracket joins them. Glued songs always play together and in order however the playlist
  is shuffled. Saved in the playlist file as a comment line other players ignore, and kept across
  a restart. The playlist's own page shows the bracket too. *Host-tested; device-unverified.*

- **Now Playing shows whatever is playing.** Internet radio (station, song and artist), a song sent
  with "Play to this player", AirPlay, FM (the frequency), the Bluetooth receiver (the phone and
  codec) and the USB DAC (the format) now take over Now Playing and the mini-player while they play,
  instead of the last library song, shown paused. Play/Pause acts on them: it pauses a stream and
  ends AirPlay or FM; the skip buttons do nothing. The library's song comes back when they stop.
  *Device-verified* for internet radio and FM; the others are untested on a player.

- **Add folders to a playlist (#56).** In Folders, hold a folder to select it, tap more folders to
  select them too, then ADD: "Add to playlist" opens with every song in them and in the folders
  below them. Back cancels the selection. A new playlist made from one folder is named after it.

- **Add to Up Next from the album and artist pages.** A + button beside Shuffle (album) and the
  dice (artist) puts the whole album, or all of the artist's songs, at the end of Up Next without
  replacing what is playing.

- **Cinder can play FLAC itself** (being tested, off by default: `own_engine` in
  `cinder_advanced.conf`). A queue that is all FLAC is decoded by Cinder and played through Sony's
  sound service, so Sony's effects, volume and Bluetooth still apply, and 32-bit FLAC, which Sony's
  player can't decode, plays. A queue that starts with FLAC and reaches another format hands over
  to Sony's player at that song. `crossfade=N` in the same file fades songs into each other over
  N seconds (off by default, so albums stay gapless).

### Changed

- **Bluetooth playback with the screen dark holds the CPU at 1040 MHz**, as the jack already did.
  1300 MHz costs about 28% more energy per cycle, and LDAC needs about a quarter of a core at 1040.
  *Device-unverified* (listening check: an album on LDAC with the screen off).
- **Holding volume up or down gets going sooner.** The hold starts stepping after 0.25 s instead of
  0.35 s and speeds up after one second instead of 1.5 s, so a full sweep takes about 4.6 s instead
  of 5.6 s. A tap is still exactly one step.

- **The first screen appears sooner still.** The player's fonts are now read in the background,
  and the first screen waits only for the ones it shows: the renderer is ready in about 50 ms
  instead of 800 ms, and the first frame arrives 0.5–0.9 s after Cinder starts.

- **Lists scroll with less work per frame:** while a list moves, only the page the screen shows is
  written (about 3 ms less per frame); the other two catch up when it stops. *Host-built;
  device-unverified.*

### Fixed

- **Turning Wi-Fi off no longer freezes the screen** for about eight seconds while the AirPlay
  receiver shuts down. *Device-verified.*
- **Repeat album on Cinder's own FLAC playback** (the `own_engine` test switch) played the
  album's last song again instead of going back to its first. *Device-verified.*
- **AirPlay 2 shows up on iPhones.** The receiver crashed a few seconds after it started
  whenever a phone or computer on the network looked for AirPlay speakers, so the player never
  appeared in the list. Its network announcement had one entry longer than the built-in
  announcer allowed. Once listed, connecting failed too: the receiver stopped the moment a phone
  paired, asking the system for random numbers in a way the player's kernel does not offer. It
  now reads them the older way. And when the first song arrived, Cinder itself closed (the player
  went back to Sony's app) if nothing had played on the jack since it started; the audio output
  now gets ready on its own. AirPlay 2 also converted every song to a format Cinder heard as
  noise, and with the screen dark the jack's amplifier was switched off 30 s into a song (internet
  radio too); both are fixed. On the jack, AirPlay 2 now plays straight to the output, timed by
  it, instead of through Cinder: the stutters, speed-ups and crackle are gone (Bluetooth still
  goes through Cinder). A phone that dropped its first connection and reconnected used to leave
  the output locked, so the player showed as connected but played nothing; it no longer does.
  *Device-verified, reconnect fix included.*
- **"Play this now?" no longer asks once the songs you added have played.** Adding a song to Up
  Next and letting it play left the question switched on, so starting anything new asked about an
  Up Next that held only the rest of the album.
- Adding folders to a playlist: the New playlist band says "these songs", not "this track", and
  the header shows the song count instead of a cut-off folder name.
- Folders: a long folder name stops before its track count instead of running into it.
- Artists tab: an artist photo lines up with the covers on the other rows.
- A header title a little too wide for its space is drawn slightly smaller before it is cut
  ("Library" in the Terminal style read "Libra…").
- **Sorting songs by length** put an hour-long track among the one-minute ones (its "1:02:03" was
  read as minutes and seconds).
- **Internet radio no longer repeats the last second when Wi-Fi drops (#59).** When a station
  stopped sending (Wi-Fi off, a weak signal), the headphone output kept replaying the last second of
  sound until the stream ended. It now plays silence until the sound returns, and turning Wi-Fi off
  ends the stream (and AirPlay) cleanly first. *Device-verified.*

- **The player no longer looks frozen after copying music to it (#57).** After a USB session the
  library is reloaded in the background instead of stopping the screen while it loads (about 7 s
  for a 28,000-song card, and again each time the scan found more). *Device-verified* on a
  4,900-song library: the reload runs in the background in 2.9 s and holds the screen for 0.14 s
  at its end (a little less now). *Device-unverified* on a large
  card and on a Mac.

- **Ejecting the player on the computer ends the USB session (#57).** "Eject" on a Mac or "Safely
  remove" on Windows used to leave the player on its USB screen until the cable came out. Ejecting
  every drive it offered now returns it to Cinder, and it stays out of USB mode until the cable is
  unplugged. *Device-unverified.*

- **Covers missing on some MP3s now show (#57).** For some files the library recorded where the
  cover starts one byte too early, so the picture never loaded (582 albums in one report). Cinder
  now finds the start of the picture itself.

- **Waking the screen no longer freezes it for about two seconds.** Waking the headphone
  amplifier from standby, and reading the headphone type while it woke, both waited on the sound
  chip on the screen's own thread. That now happens in the background, and with nothing in the
  jack the amplifier is no longer woken at all. *Device-verified:* 2 s to 0.04 s.

- **Play starts sooner with the screen off.** A press now starts waking the headphone amplifier at
  once and runs the processor at full speed for three seconds. From a pause long enough for the
  amplifier to sleep, the music starts about 0.35 s sooner (1.41 s to 1.06 s to the stream, on
  the jack). After the player has slept fully, a side key is acted on in about 0.1 s instead of up
  to two. *Device-verified.*

- **Smoother album grid with large text.** Scaling each cover up to the larger tiles took about a
  frame per cover as they scrolled in; it is about four times as fast now. *Device-verified:* the
  slowest frame in a fling went from 45 ms to about 17 ms. Covers are now also read and scaled
  off the screen's thread, so the first scroll through the grid no longer stutters while they load.
  *Device-unverified.*

- **The player could hang with looping sound if Play was pressed just as it went to sleep.** A key
  pressed in the second after a paused player starts to sleep now stops the sleep before it acts,
  and the player no longer sleeps within 10 s of a key press. *Device-unverified.*

- **Play works on the first press after the player has been asleep.** Sony's key driver drops the
  press that wakes the player, so Play had to be pressed twice. Cinder now plays when a side key
  wakes it. Which key it was can't be read, so Next, Prev or volume pressed to wake a paused
  player also start playback. *Device-verified.*

- **The side buttons no longer light the screen.** Play, skip and volume work with the screen
  dark; Power or a touch lights it.

- **▶ could stay silent after resuming.** If the player was paused on the same song that a
  saved queue resumes from, ▶ updated the list but never started playing.

- **Wi-Fi no longer keeps the player awake forever.** With the phone remote, Share the drive or
  Play to this player switched on, Wi-Fi stayed up and the player never slept, so a player left
  in a drawer drained its battery. Now Wi-Fi switches off after ten minutes with the screen dark
  and nothing connected; the screen or a button brings it back. A sync or a phone using the
  player keeps it awake.
- **Volume keeps reaching Bluetooth headphones after the player reconnects them.** When the
  player redialled headphones, the music came back but the channel that carries volume sometimes
  did not, so the volume buttons did nothing until Cinder hung up and redialled. With the
  `preload` component Cinder now opens that channel itself a few seconds after the link comes up,
  with no hang-up; without it, Cinder checks 15 seconds after every connect and repairs the link
  straight away instead of waiting for you to press volume.
- **Installing over adb is no longer refused because album covers filled the player's storage.**
  The cover cache moved from the player's small settings area (35 MB, shared with the installer)
  to the library database's area (94 MB), and moves its existing covers over by itself.
- **Album covers appear straight away when you scroll the album grid quickly.** The grid used to
  show coloured blocks that turned into covers one by one; it now shows each album's small cover
  at once and sharpens it when the full one has loaded.
- **The album grid scrolls smoothly at night again.** Night mode dimmed each cover pixel by pixel
  with slow arithmetic; a drag frame took 43 ms on the player and now takes 13–16 ms.
- **Holding a volume button with Bluetooth headphones moves them one step at a time again.** On
  headphones that claim absolute volume, the bar ran several steps ahead of what was sent, then
  jumped back.

## [0.4.3] — 2026-11-17

### Changed

- **The player starts faster.** Cinder's first screen now paints while Sony's framework is still
  starting, instead of after it: the first frame arrives 0.35–0.6 s sooner (about 2.5 s sooner on
  a slow start), and playback is ready about a second sooner. Settings are now also kept on the
  player's internal data partition, so an early start reads them even when the music partition
  is not readable yet.

## [0.4.2] — 2026-11-17

### Added

- **The SD card over Wi-Fi.** Settings ▸ Wi-Fi ▸ Options ▸ Share the drive now shares the card
  too, at the same address with `-sd` on the end (`http://<player>:8081/<code>-sd`; the row shows
  it as `…/<code>(-sd)`). Map it as a
  second drive and Flint syncs to both, as it does over the cable:
  `flint sync <library> --to W:\ --to X:\`. With no card in, that address answers nothing.
- **Faster kernel (installer option `kernel`, off by default, experimental).** The player's own
  kernel, rebuilt from the source Sony published, with fixes: it starts about 1.5 seconds sooner,
  wakes the processor less often with the screen off, and no longer crashes or hangs in three of
  Sony's drivers. Only the boot partition is written: the original is saved to the drive first as
  `cinder_boot_original.img`, the new image is read back after writing (the original goes straight
  back if it differs), and unticking the option or uninstalling puts the original back. Back the
  player up with cinder-rescue first. *On one NW-A55, the option's own script installed it, removed
  it (the boot partition read back byte for byte as Sony's) and installed it again, each followed
  by a restart; not yet run from inside the installer.*
- **Join Wi-Fi with the router's WPS button.** Settings ▸ Wi-Fi ▸ Network has a "Router's WPS
  button" row: tap it, press the button on the router within two minutes, and the player joins and
  saves the network without a password typed. *Joined the owner's router on a player; with no
  button pressed it gives up after two minutes and leaves the saved networks alone.*
- **Crash reports on the dev build.** When the last start did not end in Cinder's own power off,
  restart or update, the dev build saves Cinder's log, the kernel's log from before the restart and
  the restart reason in `cinder_reports` on the drive (the newest ten), ready to attach to a report.

- **Alarm (Settings ▸ Power ▸ Alarm, off by default).** Wakes the player and plays what was playing
  at a time of day, by the clock in the top bar; hour and minute buttons, then "Turn the alarm on".
  It sets the player's clock chip to wake it from sleep, so it works with the screen off. An alarm
  missed by more than ten minutes (the player was switched off) does not play late. *Host-tested;
  the clock chip's alarm was set and cleared on a player; waking from sleep and from power off not
  yet tried, which needs the USB cable out.*
- **Line out (Settings ▸ Playback, off by default).** Fixes the volume for an amplifier or a car's
  aux input: the volume keys and the skin's slider stop changing it. Pulling the plug, or plugging
  anything in, turns it off and brings the volume down to 30 if it was louder, because the next
  thing in the jack may be earphones. It is off again after every restart for the same reason. The
  codec's own line outputs were measured first: they do not reach the 3.5 mm jack (it went silent).
  *Host-tested; not yet tried on a player.*
- **Faster start-up (installer option `fast-boot`, off by default).** The player starts about 2
  seconds sooner. On every start, Sony's software checks whether the touch screen, sound chip and
  NFC chip need new firmware, and every Sony service waits for it (1.9 s on an NW-A55). With this
  option the checks are skipped once they have found nothing to do, and run again by themselves if
  a Sony update changes the firmware. Measured on a player: Sony's services start 2.1 s sooner and
  Cinder 2.2 s sooner.
- **Headphone EQ (Sound ▸ Advanced, off by default).** Plays a parametric EQ profile for your
  headphones: copy the `ParametricEQ.txt` files AutoEQ publishes (or any file in the same format, as
  Equalizer APO reads) into a folder named `cinder_eq` on the player, and each tap of the row moves to
  the next one, then off. Works on the headphone jack and over Bluetooth, after Sony's effects, at
  every common sample rate from 32 to 384 kHz. Any boost is paid for by a cut in level, so it never
  clips. A file it cannot read is refused whole, and the message names the line. Measured on a
  player's headphone jack: within 0.5 dB of the profile's curve from 63 Hz to 12.5 kHz. The signal
  path on the Sound screen names it (and Crossfeed) while it plays.
- **Media servers (Settings ▸ Wi-Fi).** Plays from a music server on your home network: a NAS with
  MiniDLNA, Jellyfin, Plex, Emby, Serviio, Kodi, or a PC sharing its music over UPnP/DLNA. The page
  finds the servers, opens their folders (Back goes up one), and a tap on a song plays it and then
  the rest of the folder. MP3, AAC, FLAC and WAV play; a song in another format is listed and passed
  over, unless the server also offers it as MP3 or WAV. Now Playing shows the song, its cover and
  how far in it is; play/pause pauses it, and next and previous move through the folder. **Search
  this server**, at the top of every folder, finds songs by title, artist or album (on servers that
  answer searches). The strip at the top of the page shows what is playing; tap it to stop.
  *Host-tested against a simulated server; not yet tried with a real one.*
- **The installer recommends "Mono and soundscapes over music".** Crossfeed, ReplayGain, the
  Headphone EQ, Mono on the jack and Bluetooth, and soundscapes over music all run in it, so while
  it is off the installer says so beside the option and again on the last page before installing.
  It stays off unless you tick it. Sound ▸ Advanced also says when one of those three needs it,
  instead of showing it on and doing nothing.
- **Play DSD natively (Settings ▸ Playback).** DSD files go to the headphone jack as 1-bit, the way
  the codec can play them, instead of being converted to PCM first. Sony's own firmware for this
  model always converts; the switch asks its sound service for the native output it already
  contains. Off by default. On the Smooth volume curve DSD is very quiet below volume 80, because
  that curve's DSD steps start there. *Measured on a stock A55 2026-11-12: a DSD64 file opened
  Sony's DSD output (`DSD_U8`) instead of 32-bit PCM, and went back to PCM with the switch off.
  Not yet listened to.*
- **DAC EQ starting points.** Four chips under the sliders (Bass +, Treble +, Treble −, Voice)
  set all five bands at once; any band can be moved afterwards. Mostly cuts, small boosts, because
  a boost lowers everything else.
- **The installer keeps Walkman One's sound.** On a first install, a player that still has Walkman
  One's settings file starts with the matching options: its lower gain picks the Smooth (NW-WM1A)
  volume curve, a Plus mode picks the same sound signature. Its other settings do not change the
  sound. Cinder's own saved choices always win on an update.

- **Covers on network speakers.** A cast to a speaker or TV now sends each song's cover with it
  (UPnP `albumArtURI`, Google Cast `images`), served by the player from the picture inside the
  file or the cover image in its folder, undecoded. *Host-tested; not yet seen on a real speaker.*

- **`cinder.local`.** While the phone remote or the drive share is on, the player answers to
  `cinder.local` on the home network, so a phone or PC can open `http://cinder.local:8080` instead
  of typing the address. iPhones, Macs, Windows 10 and later, and Linux resolve it; some Android
  browsers do not, so the page still shows the number first. *Device-verified from Windows 11:
  `cinder.local` resolved to the player and the page answered.*

- **Crossfeed** (Sound ▸ Advanced, off by default). Lets each ear hear a little of the other
  side's low end, as from a pair of speakers, so hard-panned recordings stop being tiring on
  headphones. Anything in the centre passes exactly unchanged; a hard-panned bass note reaches the
  far ear 4.5 dB down, treble stays where it was panned. Works on the jack and over Bluetooth,
  after Sony's effects; it stands aside while Mono is on. *Measured on the jack: a hard-left bass
  note reaches the right channel 4.6 dB down; not yet heard over Bluetooth.*

- **Settings ▸ Now Playing ▸ Lyrics button** (off by default). The Lyrics button at the top left
  of Now Playing now appears only with this switched on. The lyrics are still on Track
  information either way.

- **ReplayGain** (Sound ▸ Advanced, off by default). Plays every song, or every album, at the same
  loudness, from the ReplayGain tags a tagger (foobar2000, MusicBee, beets, Mp3tag) already wrote:
  FLAC, MP3 and M4A. Tap the row for Off, Per track or Per album; an album keeps its own quiet and
  loud songs in Per album. A boost is held under the song's peak, so it never clips, and a change
  of level fades over a fraction of a second instead of clicking. Untagged songs play as they are.
  Works on the jack and over Bluetooth, after Sony's effects, with the install option **Mono and
  soundscapes over music**. *Measured on the jack: 5.98 dB per track and 12.03 dB per album
  against 6.02 and 12.04 tagged; at a change of song the new level is there within 0.15 s. Not yet
  heard over Bluetooth.*

- **Settings ▸ Shuffle ▸ Spread.** A fourth choice beside Songs, Albums and Artists: every song
  at random, with each artist's songs spaced out through the list, so one artist does not come up
  three times running. Also a choice for a smart playlist. Songs stays the default. *Host-tested;
  not yet on a device.*
- **Cover colours (Settings ▸ Now Playing).** Now Playing's background takes the colour of the album
  art, mixed in only as far as the text keeps its contrast, so every palette stays as readable as
  it was. Off by default; at night the background stays black. Asked for on Head-Fi.
  *Device-verified 2026-11-11* (a yellow cover turned the band under the art dark olive; frames
  still ~6 ms).

### Fixed

- **Wi-Fi stopped answering a few minutes after the screen went dark.** With a server on (Share
  the drive, the phone remote, Play to this player, AirPlay), the player still went into its
  screen-off power state, and Sony's Wi-Fi driver stops sending there and does not start again:
  pings and uploads went unanswered until Wi-Fi was switched off and on. Now a server on Wi-Fi
  keeps the player out of that state (it costs battery while a server is on with the screen dark).
  *On the player: 5 minutes dark with the share on, then pings answered and two 50 MB uploads ran
  at 1.9 MB/s.*
- **A playlist's picture cover now shows on the Playlists grid**, not only on the playlist's own
  page: the grid tile drew the first song's album whatever was picked. *On the player.*
- **A Wi-Fi sync could leave a song empty.** Windows uploads a file over the share when it is
  closed; on a slow upload it stops waiting after about two minutes, renames the file while the
  upload is still arriving, and drops the error. The rename then put the empty file the upload
  started with in place of the song (6 songs on 11-17, from Flint). Now a rename waits for the
  upload it depends on, is refused if that upload broke off, and an empty file is never put in
  place of a song; a refused rename fails in Windows, so the copier keeps the old song and tries
  again. *Host-tested by replaying the request order from a trace of the failing sync.*

- **Songs with several artists scrobble to the main one.** A FLAC tagged with more than one
  `ARTIST` (`Amy Winehouse`, `Ade Omotayo`, `Zalon Thompson`) was scrobbled to the last of them,
  which is the one Sony's music database keeps. Cinder now reads the song's own tags and sends the
  first. Last.fm and ListenBrainz take one artist per play.
- **Lyrics that showed as one long block now show line by line.** Some taggers write the lyrics'
  line breaks as a bare `n`, so the whole song arrived as one line, synced or not
  (`…for myselfn[00:21.50]Out of some blue…`). Cinder now puts those breaks back, in Japanese and
  Chinese lyrics too. On the owner's library this fixed 297 of 2,419 songs with lyrics. 
- **Lyrics copied with a website's page text no longer show it.** Some taggers copy the whole
  page from letras.mus.br into the tag, so the lyrics ended in a long paragraph of buttons, credits
  and adverts ("Add to favorites Add to Playlist Font size…"). Cinder now stops at the first of
  those, in English or Spanish; an instrumental whose tag held only the page shows no lyrics. On the
  owner's library: 138 songs.
- **The "tap the playing song" question reads right when paused.** It is titled "This is the
  current song", and its last row is "Cancel" instead of "Keep playing".
- **Clearing a bad-boot revert from the drive:** `cinderhome_clear` on the drive did nothing, so a
  player that had switched to Sony's player stayed there until Cinder was installed again. It now
  works.
- **Auto power-off on unplugging:** a player left on the charger for longer than the auto
  power-off time switched off the moment it was unplugged. Unplugging now starts the countdown
  again.
- **Album grid covers:** a player that started on the album grid showed gradients instead of
  covers until the library was rebuilt. The grid now waits for the covers to be ready instead of
  giving up on them.
- **Deleting an album whose files are already gone:** Cinder said it could not delete it, and the
  album stayed listed. A file that is already gone now counts as deleted, and the library updates.
- **Removing a song that is in Up Next twice could put the other copy back in the wrong place**
  when shuffle was turned off. The copy removed is now the one forgotten.

- **Cover colours with Night on turned Now Playing inside out.** With a bright cover (Boris,
  *Pink*), the background went near white behind Night's dim text: contrast is a ratio, and a
  white page "kept" it. The background now stays on the dark side of the text it started on.

- **The DAC EQ played every band at four times its frequency.** The codec runs its five filters at
  four times the family rate (176.4 or 192 kHz), and Cinder designed them for 44.1 or 48 kHz, so
  Bass "100 Hz" worked at about 400 Hz and Treble "10 kHz" at about 40 kHz, where nobody hears it.
  Found with the jack recorded on a PC: pink noise through each preset matched a 176.4 kHz model
  within 0.5 dB an octave. Settings people already saved now sound as their labels say.
- **Now Playing follows a speaker properly while casting.** With the music on a speaker (Wi-Fi ▸
  Speakers), the progress bar and times jumped every second between the speaker's position and the
  paused player's own, and when the speaker moved on to the next song the title changed but the
  old cover and heart stayed, and a drag on the bar did nothing (it seeked the paused player). Now
  the position is the speaker's alone, a drag seeks the speaker (Sonos and other UPnP speakers, and
  Chromecast), and each new song brings its cover, its heart, Up Next's place, Track information
  and lyrics with it. The heart likes the speaker's song, not the paused one.
- **Track information is there after a restart.** It was filled only when the player started a
  song itself, so it stayed empty after a restart until then (and through a whole cast). *Found in the player's log of 2026-11-11 (a cast to
  a Sonos One); fixed and tested on the host, not yet watched on a speaker.*
- **The Storage page shows the SD card.** Its bar was missing whenever the card was mounted after
  the library was built, because the card's size was read once, then. It is read again whenever
  storage is reported, and the first time the card is seen mounted. *Seen on the player
  2026-11-11 (a 238 GB card, no bar). Host-tested; the bar was there after the fix, on a start
  where the card happened to mount in time anyway, so the late case is not yet seen fixed.*
- **An update on the player waits for a battery.** Settings ▸ Wi-Fi ▸ Install update now refuses
  under 30% with no cable in ("Charge first: updating needs 30% or a cable"). Nothing checked
  before, and Sony's own updater on the player does not either. *Host-tested.*
- **The phone remote no longer stalls.** It answered one connection at a time, so one idle
  connection (browsers open spares) held the next request for 15 s, and a song being sent held
  everything for as long as it took. Each connection has its own thread now, eight at most, one
  upload at a time. *Device-verified 2026-11-11: 14.9 s behind an idle connection before, 0.02 s
  after; a ninth connection is told to try again.*
- **A damaged skin or font can no longer stop the player.** A Winamp skin whose `pledit.txt` had a
  character outside ASCII inside a colour (an old Latin-1 skin does) ended the Home app, at every
  start while that skin was chosen. A `cinder_font.ttf` whose character map claimed four billion
  characters never finished loading. Both are refused now. *Found by fuzzing (2.4 million damaged
  files and answers through every parser, on a PC and as 32-bit ARM code); host-tested, and the
  same fuzz finds nothing in either after the fix.*
- **Wi-Fi no longer says it failed just before it connects.** Joining was given 30 s; on a home
  network at a fair signal it sometimes takes longer (37 s, twice on 2026-11-11), so the page
  said "did not join a network in 30 s" and then connected. It waits 60 s. *The slow join was
  measured on the player; the join after the fix took 7 s, so the longer wait has not been needed
  there yet.*
- **Soundscapes are the same sound on the player as in the tests.** Rain, Storm, Stream and Fire
  each drew two random numbers inside one function call, which C lets a compiler work out in
  either order: the tests' compiler and the player's chose differently, so the tests measured a
  sound the player did not make. One draw a line now, and the self-tests run under both
  compilers. The sounds are as random as before; nothing about their character changes.
- **Internet radio lists every station.** The list showed only the stations that fit on one screen
  (seven with Big view) and never scrolled, so the rest of `cinder_radio.txt` (up to 200) could not
  be played. It scrolls now, with FIND on its label moving with it.

### Changed

- **Share the drive stays on across restarts**, like the phone remote: switch it on once and the
  share starts whenever Wi-Fi connects. It is still off on a fresh install.


- **Chinese (zh-CN): translations for this release's new screens:** the playlist editor's Name and
  Cover rows, the cover picker, the "current song" question and the Wi-Fi WPS row.
- **Playlists: name, cover and removal live in EDIT.** The editor has Name and Cover rows at the
  top. Cover opens a picker (also opened by tapping the cover): Automatic, each album in the list,
  or any picture copied into the `cinder_playlists` folder on the drive. The × on each row of the
  playlist page is gone, because it was too easy to hit by accident; songs are removed in EDIT,
  which has UNDO and saves only at DONE. *Host-tested; not yet tried on a player.*
- **Tapping the song that is already playing asks first.** From an album, a playlist or any list,
  tapping the playing song offers "Play the rest of the … next" (the rest of that list goes after
  the current song, which keeps playing), "Start the … from here", or "Keep playing", instead of
  restarting it. *Host-tested; not yet tried on a player.*
- **Easier to read and tap (a UI audit).** Section labels, captions and hints are brighter (4.5:1
  contrast in Cinder's palettes, was 2.9:1). Instructions read as sentences instead of tiny
  capitals ("Tap Done to save, or Back to cancel"), and nothing is smaller than 11 px. The keyboard's
  gaps and edges type the nearest key, SCAN and PAIR NEW answer a taller area, and a selected option
  is ringed in the accent instead of filled with it.
- **Fewer wakeups for Sony's buttons and lights (with `preload`).** Sony's key and LED services
  each wake the processor ten times a second, whether or not a button is held or a light blinks.
  The `preload` wrapper now lets the system run those wakeups together with others it was doing
  anyway. Measured on a player with the screen off: about a fifth fewer wakeups during playback
  (87 to 72 a second) and when paused (46 to 37). Sony's own screens may notice a held button up to
  0.05 s later. Cinder reads the buttons itself, so it is unaffected.
- **The Headphone EQ refuses a filter that would run away.** The sound service now checks every
  filter it is handed is stable and in range, and plays without EQ otherwise, so a damaged control
  file can never turn into full-scale noise. AutoEQ files and media-server answers were also
  fuzzed (200,000 mangled inputs each): no crash, and every accepted profile designs stable filters
  at every rate from 32 to 384 kHz.
- **Internet radio and "Play to this player" decode AAC with a current decoder.** They used the
  firmware's own AAC decoder from 2019, which lacks the fixes made to it since, on streams from any
  station or anyone on the network. The Wi-Fi option now carries fdk-aac 2.0.3's decoder, built from
  source, and falls back to the firmware's only if it is missing. On a player the two decoders'
  output differs by at most 1 bit on AAC-LC (HE-AAC: a difference 91 dB down). *Not yet heard on a
  station: the player's saved Wi-Fi network was cleared.*
- **Wi-Fi option rebuilt on OpenSSL 3.5.9 and wpa_supplicant 2.12.** OpenSSL 3.0 left support on
  2026-09-07; 3.5 is the long-term series (to 2030). wpa_supplicant 2.12 carries the fixes since 2.10,
  among them CVE-2023-52160 (an enterprise network saved without a server name to check). curl and
  both AirPlay receivers use the new OpenSSL too. *Scanning checked on a player; joining a network
  not yet.*
- **Releases ship the player files GitHub builds from the public source.** Each release now builds
  the device payload on GitHub and publishes only if every file is byte-identical to the
  maintainer's own build (v0.4.2-rc4 was the first to match, 83 of 83 files). Anyone can rebuild a
  release's player files from this repository and check them against `cinder-home/dist/PAYLOAD.sha256`.
- **The player's files can be built on GitHub.** The build links against stand-ins made from the
  device libraries' symbol lists instead of the firmware, and comes out byte for byte the same
  (checked against v0.4.2-rc2: every file Cinder compiles matched). The Wi-Fi option and the AAC
  encoder no longer carry a build date, so they repeat exactly too. The `payload` workflow does
  this on every tag and checks it against the release's manifest.
- **Shuffling partway through a list plays the songs you have not heard first.** The songs
  before the one playing go to the end, still shuffled, instead of being dealt back in among the
  rest. By album, the playing album still comes round to its start first.
- **"Random artist" picks the artist an album is filed under**, case-blind, like every other
  grouping. A guest on one song is no longer an artist it can land on.
- **Shuffling by album favours full albums.** An album is dealt early in proportion to its
  songs, up to eight, so singles and EPs drift towards the end instead of turning up every few
  albums (a fifth of the albums on the owner's player have one or two songs). Applies to the
  Albums band, Settings ▸ Shuffle ▸ Albums and a playlist shuffled by album.
- **The Library opens on the tab and sort orders you left it on**, after a restart too, whatever
  Settings ▸ Start on says. Before, only Start on ▸ Last screen kept them; the list/grid choice for
  each tab was already kept.
- **Queue edits, shuffle and repeat no longer reread the whole library** each time; the file list
  is read once when the library loads.
- **Shuffle by album from the Library band** treats songs with no album as single songs, rather
  than one big album of them.
- Clear Bass's row now says *deep-bass boost*: it lifts the octaves under about 150 Hz (+8.4 dB at
  63 Hz at +10, measured on the jack) and nothing above 250 Hz.

## [0.4.1] — 2026-11-10

### Added

- **The phone remote does much more, and remembers your phone.** Besides the buttons and sending
  music, the page on your phone now shows the cover and how far into the song you are, likes the
  song, and has the library: search, albums, artists and playlists, each with Play, Shuffle, Play
  next and Add to Up Next. Up Next is there too, and a tap jumps to a song in it. A phone enters the
  code once and comes straight in after that (Wi-Fi ▸ Phone remote ▸ Forget phones clears them), and
  the switch now stays on across restarts, serving whenever Wi-Fi is connected. Under More you can
  sign the player in to Last.fm (with your own API key, approved on last.fm, so your password is
  never typed into the player) or ListenBrainz, which also switches on Send plays.
  *Device-unverified.*
- **A busy ring in the top bar.** While the player is working on something that takes seconds — a
  library scan, a Bluetooth or speaker search, a connect, Wi-Fi coming up, a station tuning in — a
  small turning ring sits just left of ☰, on every screen, and goes when the work is done.
  *Device-unverified.*
- **The installer is a page in your browser, on Windows, macOS and Linux.** Double-click it (or run
  `sudo ./cinder-installer-macos`) and it opens a page that says what is on the player, offers what
  fits (install, update, or nothing to do), explains every option and what it changes on the
  player, says what will happen before it happens, and follows the player through it. It replaces
  the Windows window and the text interface macOS and Linux had; the text interface is still there
  with `--console` and every command-line option. The page is served by the installer to your
  computer alone (a random port and address), loads nothing from the internet, and works with
  screen readers, zoom, and light or dark mode. Pictures: `docs/SCREENSHOTS.md`.
- **Fix a problem, in the installer.** Start Cinder again after it failed to start, use Sony's
  player for one start or until you say otherwise, save a report for a bug, tidy up old install
  files, or remove Cinder. These used to mean making files by hand or running `tools/flash.sh` on
  Linux (RECOVERY.md steps 1 and 2).
- **The installer knows which Cinder the player runs.** Cinder writes its version to
  `cinder_running.txt` on the drive at each start, and the installer compares it with the one it
  carries: it offers Update only when there is something newer, and after an update, reconnecting
  the player confirms it took. Before, it showed what the last installer had copied, which looked
  the same whether or not the player had installed it.
- **Internet radio can be pinned to the shelf** (#55). Opening the pin loads the station list.
  *Device-verified.*
- **Wi-Fi networks can be imported from a file** (#55). Put `cinder_wifi.txt` on the player's drive,
  one network a line as `Name | password`, and turning Wi-Fi on saves them and deletes the file.
  See [`wifi/README.md`](wifi/README.md#on-the-player). *Device-verified.*
- **Wi-Fi networks that ask for a username and password** (#55): WPA2 enterprise, PEAP or TTLS,
  added through the same file as `Name | username | password`, with the network's domain as a
  fourth field to check its server. *Device-verified that the player saves and loads such a
  network; joining one is unverified (no enterprise network to hand).*
- **The radio logs its dropouts.** In any minute with a problem, the log counts underruns, frames
  the decoder could not read, and seconds spent waiting for the network.
- **Wi-Fi in the Menu and the pull-down** (discussion #53). With the Wi-Fi option installed, the
  Menu has a **Wi-Fi** row after Bluetooth (it says the network you're on, or Off), and the
  pull-down panel has a Wi-Fi switch under Bluetooth's: the switch switches, the name opens
  Settings ▸ Wi-Fi. Without the option neither appears. With SensMe, Preview and Wi-Fi all
  installed the Menu has twelve rows, too many to fit, so it scrolls as it does in Big view.
  *Device-verified* (the Menu row opens Settings ▸ Wi-Fi; the pull-down switch joined the network
  and turned Wi-Fi off again, its supply rail back to 0).
- **Menu icons (off by default).** **Settings ▸ Buttons & gestures ▸ Menu icons** puts an icon
  beside each Menu row: a grid for Library, a folder, a note for SensMe, the radio, a speaker for
  Sound, waves for Soundscapes, Bluetooth, Wi-Fi, USB, play for Preview, the gear and a question
  mark (discussion #53). The pull-down's rows get theirs too (and Night a moon). *Device-verified*
  in Big view.
- **Smart playlists: an ADDED rule** (#23). Any · 7 days · 30 days · 90 days · Year: the songs
  that came onto the player in that time, by the library's own date. Saved as `added=` in
  `cinder_views.conf`; a file from before has no key and means any.

- **Install an update from the player.** When the update check (Settings ▸ Wi-Fi ▸ Options ▸
  Check for updates) finds a newer release, the strip on the Wi-Fi page says **Cinder v… is ready
  · tap to install**. Tap it and confirm, and the player downloads the release (35 MB), checks it
  against the release's checksums, puts the files on the drive just as the PC installer does, and
  restarts into Sony's updater. Every choice made in the installer stays: the player keeps its own
  `cinder_components.conf`, and Walkman One players get their own .UPG. It needs 30% battery or a
  cable, and the player does not sleep or switch itself off while it downloads. If anything fails,
  the strip says what and the player stays as it was. A file named `cinder_update_reinstall` at
  the top of the drive offers the newest release even when it is the one installed (a repair).
  *Not yet run on a player.*

- **Last.fm over Wi-Fi, set up by Flint.** Settings ▸ Wi-Fi ▸ Options ▸ **Send plays** (it was
  *Send plays to ListenBrainz*) now sends to Last.fm too, when Flint has put the session on the
  player (`flint scrobble --player-sends`, or its checkbox in Flint's window): after each connect
  and every 15 minutes, like ListenBrainz. The newest play sent is kept in `.scrobbler.log.lastfm`,
  and Flint leaves those plays out when it sends from the PC, so none goes twice. No password ever
  reaches the player; revoking the session on last.fm, or deleting `cinder_lastfm.txt`, stops it.
  *Not yet run on a player.*

### Fixed

- **Wi-Fi that joined slowly had no address.** When joining took longer than 30 s, the player
  stopped waiting before asking the router for an address. Wi-Fi then showed as connected while
  nothing on the internet worked. It now keeps asking in the background. *Seen twice on the
  owner's network on 11-10; the fix is device-unverified.*
- **The installer offers a reinstall when the player already runs its version.** The button used to
  read "Change Cinder's options", which looked like nothing could be updated. It now reads
  "Reinstall Cinder …" and explains when to use it.
- **The headphone amplifier sleeps during Bluetooth playback again after a reconnect.** Over
  Bluetooth the jack's DAC and amplifier are not used, and Cinder put them to sleep after 30 s.
  When the headphones reconnected and the screen went dark within that time, the player's own
  low-power mode started first, and in that mode the driver did not act on the switch: in a
  measured 3-minute LDAC run, they stayed powered the whole time. On Bluetooth they now sleep 3 s
  after the link is up, before that mode can start. The jack keeps its 30 s, so a pause between
  tracks does not switch the amplifier off. *Device-verified.*
- **The touchscreen works sooner after start-up: 2.5 s after the first screen appears, from 4.2 s**
  (6.9 s on developer builds). The EQ and sound chain and the album-cover thumbnails now load
  after the screen answers, once it has been left alone for 1.5 s or just before the first thing
  that plays or changes a setting, so moving between screens never waits for them. Covers fill in
  a couple of seconds later. Developer builds also moved two diagnostics to the first dark screen
  and no longer hold the screen for adb's 1 s USB pause. *Device-verified (developer build).*
- **MP3 radio stations no longer crackle** (#55). The radio decoded each network read to its last
  byte, and the MP3 decoder treats a frame cut off at the end as damage: it threw that piece away
  and lost the data the next frame borrows from it. On Radio Paradise that was 188 to 252 damaged
  frames a minute, about one in ten. It now waits until a whole frame is in: 0 in three minutes
  on the same station. AAC and HLS stations were not affected. *Device-verified.*
- **The Wi-Fi updater will offer 0.4.1 to people on its release candidates.** It compared only the
  numbers, so 0.4.1 looked the same as 0.4.1-rc2 and was never offered; a final release now counts
  as newer than its own candidates. Candidates also carry their full name from now on: the Firmware
  row says `0.4.1-rc2`, not `0.4.1`. Players already on rc1 or rc2 report plain `0.4.1`, so they
  will be offered the next version after it, not 0.4.1 itself; reinstall to get it sooner.
- **A long song title no longer costs most of a processor while the screen is on.** A title or
  artist too long for its line scrolls, and Now Playing repainted the whole screen for it 60 times
  a second: 78% of a core on the player, against 3% for a title that fits. It now repaints when
  the text has moved a pixel (32 times a second), and not at all while the line rests at either
  end.
- **The library no longer empties when USB storage starts during a scan.** Leaving USB storage
  asks for a library scan, and going straight back in handed the drives to the PC while that scan
  was still running. The scan then found no files and removed all 4,769 tracks; they came back only
  as the next scans rebuilt the library, over several minutes. USB storage now cancels a running
  scan before it hands the drives over. *Device-verified: back in USB storage under a second after
  leaving, with the scan running; all 4,769 tracks stayed.*
- **`tools/cinder-install.sh` no longer spends its one-boot cable pass before the reboot.** It
  waited for adb to return without first waiting for it to drop, so it removed the pass while the
  player was still shutting down, and a player left on the cable could start on stock firmware.
  A failed copy to the player now stops the install with the file's name instead of ending
  without a word.
- **The touchscreen answers about a second sooner after start-up.** Starting up checked all
  eight input devices for another program holding them, and letting go of each took the kernel
  120 ms; only the touchscreen is checked now. Dev builds also waited 3 seconds to write one adb
  line to the log, and no longer do.
- **A Bluetooth connect or scan no longer costs most of a processor while it runs.** The ring of
  dots that turns while the player connects or scans made every screen repaint 60 times a second
  for up to 30 seconds, including screens that do not show it. It now repaints when the ring
  moves (8 times a second), and only on the two Bluetooth screens.
- **Two root helpers no longer pass the app's environment to the shell they start.** `cinder-msc`
  and `cinder-voltable` run Sony's tools through a root shell, and that shell inherited whatever
  environment the caller had, `LD_PRELOAD` included. Nothing on the player used this, but a fault
  in the app could have become root through it. Both now start from a fixed environment
  (`src/clean_env.h`).
- **Downloads refuse anything but HTTPS, redirects included** (the update, lyrics, covers,
  scrobbles and the radio search).
- **Sound ▸ Direct now bypasses the effects on Sony's stock firmware.** Stock has no Source Direct
  (Sony's feature table says so), and the sound service quietly ignored the request. The Sound page
  said everything was bypassed while VPT, Clear Bass and the EQ kept playing. Where Sony has no
  Source Direct, Direct now switches every effect off, Clear Bass to 0 and the EQ flat; Walkman One
  still uses Sony's own bypass. *Device-verified: the sound service now reads VPT off and the
  10-band EQ selected and flat.*
- **The jack volume no longer jumps after a Bluetooth disconnect or a screen wake.** Sony's volume
  service kept its own copy of the jack level, never updated, and wrote it back over Cinder's (58
  against 37 on one player) until Cinder corrected it a moment later. Cinder now tells the service
  each level once it settles. *Device-verified: the service's copy reads the same as the mixer.*
- **Putting headphones away no longer costs screen-off Bluetooth its power saving.** One lost link
  during early suspend switched early suspend off on Bluetooth for the rest of the boot, and
  headphones going back in their case counted as one. A link that drops just after the headphones
  sent pause is now treated as theirs. *Proven in the test harness; device-unverified.*
- **Dependency advisory:** SQLite (through `rusqlite`) moved to 0.41 for RUSTSEC-2026-0459.
- **Reset preferences now takes the Library's FOLDERS link away too.** The Folders tab switch went
  off, but the link stayed on the Library until the player restarted. Host-tested.
- **Pausing from a phone app no longer starts the song again** (Play to this player). Pause
  stopped the stream, so Play began it from 0:00 and the app showed 0:00 while paused. Pause now
  holds the stream and lets the headphone output go; Play goes on from where it was (verified on the
  player from a DLNA controller: paused at 0:11 for 20 s, went on at 0:11). A pause longer than five
  minutes loses the place, and Play starts the song again.
- **Internet radio ▸ FIND failed about one search in three** with "The secure connection failed (is
  the clock right?)". The clock was fine: radio-browser.info resets some connections mid-handshake.
  A handshake that never finished is asked again (nothing was sent yet), and that error no longer
  blames the clock. A failed search now says "The search failed" with the reason, not "No stations
  found". On the player: 4 of 4 searches, against 3 failures in 5 before.
- **Fetch missing album art gave up about half the time**, because MusicBrainz answers 503 when it
  is busy, even to requests 3 s apart. The search is asked again, up to five times, waiting longer
  each time.

- **Wi-Fi turned itself off again on a player that had never joined a network (#55).** The
  switch asked the radio to join the saved network, there was none, and the switch fell back to
  off a second or two later, so **Network** could never list anything to join. Now the radio comes
  up with nothing to join, the status reads **ON · NOT CONNECTED**, and the scan works.
  *Device-verified* (helper run on the player with the saved network moved aside: on, then a scan
  listing two networks; then from the screen: Network opened at once while Wi-Fi was still
  switching on, and SCAN listed four networks).
- **Switching Wi-Fi off while it was busy left the radio on.** A tap that came while Wi-Fi was
  still joining, or polling its status, was thrown away, so the switch said off and the chip stayed
  powered. Every request now waits its turn and runs when the one before it ends.
- **Network could hang on "Looking for networks…" and ignore SCAN.** Opened while Wi-Fi was still
  switching on, its scan was one of those thrown-away requests, no list ever came, and the page
  waited for one forever. The scan now waits its turn too, and the page always gets an answer.
- **Wi-Fi's options no longer run off the edge in Big view.** Four second lines were cut short
  ("Joins your network when the player sta…"); they are shorter now.

### Changed

- **An option that needs another switches it on.** Bluetooth AAC, SBC XQ, ATRAC files and FM
  recording all work through "Mono and soundscapes over music" (and SBC XQ through AAC), which a
  sentence in their descriptions said and the installer did not enforce: tick AAC alone and the
  player got no AAC (reported on Head-Fi). The installer now ticks the needed option too and says
  so; `components.conf` records it as an `& id` line.
- **Joining a Wi-Fi network keeps the others.** The player remembered one network: joining a new one
  replaced it. Joining now adds to the list, and Forget removes only the network the player is on.
  *Device-verified.*
- **Wi-Fi powers off when the player is idle.** After two minutes with the screen off, Wi-Fi
  turns fully off, and it comes back when the screen or a button is used (about ten seconds to
  rejoin). It stays on while something needs it: internet radio or AirPlay playing, a speaker fed from the
  player, **Share the drive**, **Play to this player**, the phone remote, or AirPlay switched on.
  Off, every Wi-Fi supply rail is down; connected and idle, the radio added about 22 interrupts
  and 100 task switches a second (measured with the screen on). *Device-verified:* off 2 minutes
  after the screen went dark, rejoined when it woke. Once in two tries, turning off took 21 s
  with the driver holding the processor; the other took 1.8 s.
- **Wi-Fi checks its status every minute with the screen off**, instead of every 15 seconds.
- **The radio leaves 802.11 power save only while the player serves the network** (Share the
  drive, Play to this player, the phone remote, AirPlay, or a speaker playing from the player).
  In power save a phone or computer waited 4-20 s for each answer from the player, or gave up;
  awake, 0.02-0.12 s. The rest of the time power save stays on.

## [0.4.0] — 2026-11-05

### Added

- **FLAC and WAV in the network player.** Internet radio and **Play to this player** now play
  FLAC (by [dr_flac](cinder-home/third_party/dr_flac), public domain, Ogg FLAC not included) and
  WAV (integer PCM, 8 to 32 bit), so a phone can send lossless songs, and the player now tells
  controllers it takes them. 24-bit is played as 16-bit. A rate the headphone jack will not take
  (a hi-res file) is resampled to 44.1 or 48 kHz, the way Bluetooth always was. Checked off the
  player: every frame of 14 real library files decoded identically through the streaming path.
  *Device-unverified.*
- **Delete music (off by default).** **Settings ▸ Library ▸ Delete music** puts **DELETE** in the
  header of **Track information** (the playing song) and of each **album page** (the whole album),
  each behind a confirmation that says it cannot be undone. The files go from the player's storage,
  with the song's `.lrc`; an album folder left holding only its cover, cue sheet, lyrics or rip log
  goes too (the folder directly under `/contents` or the SD card never does). A song of a CUE album
  is one file with the rest, so its DELETE asks about the album. A song still to come leaves Up
  Next, the playing one is skipped, and the library rescans a moment later. Only files under
  `/contents` and the SD card can be deleted. *Device-unverified.*
- **Wi-Fi (new, experimental, off by default).** The player's Wi-Fi radio, which Sony never
  used, as the installer option **Device ▸ Wi-Fi**. **Settings ▸ Wi-Fi** has the switch, a status
  line, **Network** (the networks in range, strongest first, with a password keyboard; WPA2 and
  WPA3, not WEP; tap the joined one to forget it) and **Options ›**, four switches, each off unless switched on:
  - **Turn on at start.**
  - **Set the clock**: from a time server each time Wi-Fi connects, clock and RTC. It keeps your
    time zone: the player has none, so the zone is read from the clock you set, rounded to 15
    minutes, and only the drift is corrected.
  - **Send plays to ListenBrainz**: the `.scrobbler.log`'s finished songs, in real UTC, after each
    connect and every 15 minutes. Put your ListenBrainz token in `cinder_listenbrainz.txt` on the
    drive. The log is left as it is for Flint and other uploaders.
  - **Check for updates**: once a day, says when a newer Cinder release is out.
  - **Fetch missing lyrics**: a song that starts with no lyrics is looked up on LRCLIB (free, no
    account) and its words, synced when LRCLIB has them, saved beside it as a `.lrc`.
  - **Fetch missing album art**: a song playing with no cover (none in the file, no image in its
    folder) has its album looked up on MusicBrainz and the front cover fetched from the Cover Art
    Archive (both free, no account), saved as `cover.jpg` in the album's folder and shown at once.
    Only a folder that holds that album alone gets one, and the title must match: a plain album wins
    over a compilation or fan release of the same name.

  **Internet radio** (Settings ▸ Wi-Fi ▸ Internet radio): MP3 and AAC stations (AAC-LC and HE-AAC,
  decoded by the player's own firmware library), Icecast/SHOUTcast or HLS (`.m3u8`, MPEG-TS,
  packed-audio or fragmented-MP4 segments, so BBC and Radio France streams play), from `cinder_radio.txt` on the
  drive (`Name | URL`, an .m3u, or .pls links; the install writes a starter list of six when there
  is none), through the headphone jack or Bluetooth, with the song title stations send. **FIND**
  searches radio-browser.info (free, community-kept) by name or genre and lists only stations the
  player can play; tap one and it is added to `cinder_radio.txt` and plays.
  Music, FM, USB-DAC and the receiver take the output back and stop it.

  **Speakers** (Settings ▸ Wi-Fi ▸ Speakers): play Up Next on a speaker on the home network — any
  UPnP/DLNA media renderer (network speakers such as Sonos, most network AV receivers and smart
  TVs, Kodi) and any Google Cast device (Chromecast Audio, Google and Nest speakers, speakers and
  TVs with Chromecast built in; found by mDNS, the TLS through the Wi-Fi option's `openssl`). The
  page searches the network when it opens; tap a speaker and the music moves there
  from the same song and second, and the player pauses. The player serves each song's own file
  (FLAC, MP3, AAC/ALAC, WAV, AIFF, Ogg, Opus; not DSD) and sends the next one when the speaker
  finishes; play/pause, skip and the volume keys work the speaker, Now Playing shows its song and
  position, and a song or album chosen in the library plays there too. **Play here** brings the
  music back to the player where the speaker was. Tested against a simulated UPnP speaker and a
  simulated Cast device; not yet against real ones.

  **Play to this player** (Settings ▸ Wi-Fi ▸ Options, off unless switched on): the player shows
  up on the network as a UPnP/DLNA speaker, "Walkman (Cinder)", so a phone app (BubbleUPnP and
  the like), Windows' "Cast to device" or a music server's app can play on it; the music comes out
  of the jack or Bluetooth through the internet radio's player, so MP3, AAC, FLAC, WAV and HLS
  links play, and the app moves on to its next song when one ends. Stop works; pause
  stops and play starts the song again; seeking is not offered; the volume stays the player's
  own. UPnP has no lock: while the switch is on, anyone on the same network can play on the
  player. *Tested with Home Assistant's UPnP client (search, every action, events); not yet on the
  player or with a phone app.*

  **Share the drive** (Settings ▸ Wi-Fi ▸ Options, on until the player restarts): the player's
  drive as a WebDAV share at the address the switch shows (`http://<player>:8081/<code>`), so a
  computer maps it as a drive letter (Windows: Map network drive; macOS: Finder ▸ Connect to
  Server) and copies music to it, or syncs with Flint over Wi-Fi (`flint sync <library> --to
  Z:\MUSIC`), as over the cable. The code is the lock (ten wrong tries lock the share for a minute);
  files arrive under a hidden name and are renamed into place only when complete; nothing is
  served while the drive is on USB storage; the library rescans once the copying has stopped for
  20 seconds. Windows refuses to copy files over 50 MB *from* a share until its WebClient limit is
  raised (registry `HKLM\SYSTEM\CurrentControlSet\Services\WebClient\Parameters`,
  `FileSizeLimitInBytes` = `4294967295`, then restart the WebClient service); copying *to* the
  player is not limited. *Tested from Windows 11's own WebDAV client (folders, a 60 MB copy, rename,
  delete, free space) and with Flint 0.2.4-rc1 (sync, a second run with nothing to copy, a removal);
  not yet on the player.*

  **Phone remote** (Settings ▸ Wi-Fi ▸ Phone remote, on for one boot at a time): a page on the
  home network, `http://<player>:8080`, locked by a 6-digit code the player shows (new each time;
  five wrong tries lock it for a minute). It shows the song playing, has play/pause, previous,
  next and volume, and sends music to the player: files land in `MUSIC/Uploads` and the library
  rescans itself.

  **AirPlay** (Settings ▸ Wi-Fi ▸ AirPlay): the player shows up as "Walkman (Cinder)" to iPhones and
  Macs and plays what they send, through the jack or Bluetooth. Shairport Sync (MIT), built for
  AirPlay 2 with its PTP clock nqptp (GPL-2.0), which the Wi-Fi helper starts as root for ports
  319 and 320 and which then stops being root; a payload without the AirPlay 2 files, or a player
  where nqptp will not start, gets AirPlay 1. *AirPlay 2 is built but not yet tried from an
  iPhone.*

  The driver is built from Sony's own GPL kernel source (`wifi/`, GPL-2.0, its own LICENSE), with
  static `wpa_supplicant` 2.10, `iw` and `curl` 8.22 with Mozilla's CA list; each player gets its
  own fixed address. The keyboard gained a third page (`#+=`) with the rest of the ASCII symbols,
  so any Wi-Fi password can be typed. *Device-verified on one player (installed through Sony's
  updater; joined from the page; clock set from NTP, 63 s of drift corrected; HTTPS to GitHub and
  ListenBrainz with certificate checks; the update check; a ListenBrainz send refused for a wrong
  token; internet radio from three stations through the jack, titles shown, Play handing back to
  music; the phone remote from a computer on the network, code, buttons and an upload landing in
  the library). Not yet verified: WPA3 against a WPA3 network, a real ListenBrainz account,
  internet radio and AirPlay over Bluetooth, AirPlay from an iPhone (the receiver answers on the
  player; nothing has sent to it yet), and the battery cost.*
- **One installer, both builds.** Every installer (releases and edge) now carries the developer
  build as well as stable, and **Device ▸ Build** picks one: Stable, for almost everyone, or
  Developer, which adds adb and test tools. Files the two share are stored once, and Update keeps
  the build the player has, including on players installed before this. For releases, the
  developer payload is not committed: `tools/release.sh` records its checksums in
  `PAYLOAD.sha256` and uploads it to a draft release, and every installer build refuses it unless
  it matches. *Host-tested, with the Build drop-down checked in the real Windows window; no release
  has been cut with it yet.*
- **The device payload is no longer committed.** `cinder-home/dist/stable` follows `dist/dev` out
  of git: only `PAYLOAD.sha256` stays, and each release carries the files as
  `cinder-payload.tar.gz`. `tools/fetch_payload.sh` downloads them and refuses any file the
  manifest does not describe; CI and the release workflow run it before building an installer, and
  a fresh clone runs it once. Every release used to add about 8 MB of binaries to the history that
  every clone downloads. *Host-tested (fresh clone, tampered archive refused); not yet run on
  GitHub.*
- **Edge builds.** An untested build of the newest commit, for trying what's coming, on the
  [edge](https://github.com/superwilso/Cinder/releases/tag/edge) pre-release with installers for
  Windows, Linux and macOS. A maintainer publishes one with `tools/edge.sh`, which builds the
  player's payload locally and has GitHub build the installers around it
  (`.github/workflows/edge.yml`). An edge installer names its commit (`0.3.22-edge.<commit>`), and
  the update check never offers one to anybody. *The payload build and the installer build around
  it run locally; the workflow has not run on GitHub yet.*

### Changed

- **A version can have its own release page.** `.github/release-notes/vX.Y.Z.md`, when there is
  one, goes at the top of that version's release (its `-rcN` pre-releases too), with its images
  taken from the tag's own tree; the install and verify text every release shares follows. 0.4.0
  has one. The README screenshots gained Wi-Fi options, Internet radio, Speakers, Phone remote and
  Delete music, re-rendered by `tools/render_screenshots.sh` like the rest.

- **No more cut-off sentences at large text sizes.** The USB Storage screen wraps its text
  instead of cutting it with "…" in Big view, and its TURN OFF button moves down to make room.
  At 140% text without Big view, the Receiver notes, its footer, the Bluetooth and Sound
  subtitles and the NFC hint use the shorter wording or a second line, as Big view already did.
  Normal size is unchanged. *USB Storage cut off on the owner's player; the fix is host-tested,
  with three new USB Storage previews.*
- **Scrolling starts without the stall.** The CPU idles at 598 MHz and the governor takes a few
  frames to speed it up, so the first frames of every drag drew at half speed. While the screen is
  on, the CPU's lowest speed is now 1040 MHz; screen off goes back to 598 MHz. 598 to 1040 MHz run
  at the same voltage, so the same work should cost the same energy, done sooner. *Measured on the
  owner's player, album grid in Big view: a scrolling frame drew in 9-11 ms with 21-31 ms spikes,
  now 7-8 ms with 10-12 ms at worst. Battery effect not measured.*
- **Settings has pages.** The Settings screen now fits without scrolling (Big view's taller rows
  still scroll): Display, Big view, Brightness and the sleep timer, then one row per topic
  (Playback, Now Playing, Library, Buttons & gestures, Power, Device & storage, System). Each topic
  opens its own page. Back, by the edge swipe or the arrow, returns to Settings with that topic
  selected and scrolled into view. This replaces the "More settings" fold-out. *Pages and the edge
  swipe checked on the owner's player in Big view; the arrow and the scroll fix host-tested.*

### Fixed

- **An album whose first song's cover will not load now takes the cover from its other songs**
  (#53, plaquette). The album page and the grid read each album's cover from ONE song, the first
  the media database names a picture for; when that picture would not decode (or the song was
  re-tagged after the scan), the album drew a coloured square while its other songs showed their
  cover on Now Playing. The cache builder now tries the album's other songs, and an album opened
  with no cover yet looks through its songs once, in the background, and shows what it finds.
  *Host-tested (a test album whose first song's art is broken gets its second song's cover);
  device-unverified.*
- **A playlist's Shuffle follows Settings ▸ Shuffle** (#53, plaquette). The Shuffle band on a
  playlist's page, and "Random playlist · shuffled" on the Playlists tab, always shuffled song by
  song; set to albums or artists they now keep each album (or artist) together, as the transport's
  shuffle and a saved view's band already did. *Host-tested; device-unverified.*
- **Bluetooth logs no longer report a skip as a late write.** The late-write check timed every
  stream against the one before it, so the first write after a track skip (which opens a new
  connection to the transmitter) counted as late: 83 of 107 "bt: late" lines in one evening's
  log were that. Each stream is now timed on its own. *Host-tested (a new test fails without the
  fix, also under qemu with the player's libc); device-unverified.*

---

Releases 0.1.0 to 0.3.22: [`docs/CHANGELOG-0.1-0.3.md`](docs/CHANGELOG-0.1-0.3.md).

[Unreleased]: https://github.com/superwilso/Cinder/compare/v0.5.0-rc4...HEAD
[0.5.0]: https://github.com/superwilso/Cinder/compare/v0.4.6...v0.5.0-rc4
[0.4.6]: https://github.com/superwilso/Cinder/compare/v0.4.5...v0.4.6
[0.4.5]: https://github.com/superwilso/Cinder/compare/v0.4.4...v0.4.5
[0.4.4]: https://github.com/superwilso/Cinder/compare/v0.4.3...v0.4.4
[0.4.3]: https://github.com/superwilso/Cinder/compare/v0.4.2...v0.4.3
[0.4.2]: https://github.com/superwilso/Cinder/compare/v0.4.1...v0.4.2
[0.4.1]: https://github.com/superwilso/Cinder/compare/v0.4.0...v0.4.1
[0.4.0]: https://github.com/superwilso/Cinder/compare/v0.3.22...v0.4.0
