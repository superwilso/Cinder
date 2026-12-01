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

- **Skipping past the last song starts the list's first one.** After playback had been opened in the
  middle of a list, ▷ on the last song could go back to that middle song, not the first.
- **No freeze of about a second when Bluetooth wakes from idle.** The render loop waited up to 0.9 s
  for the radio; it now checks on the next frames. *Harness-tested; device-unverified.*
- **No library scan right before an update's restart.** When an update was copied to the player over
  USB, ejecting started a scan that the update's restart could interrupt, which is known to leave an
  empty library. The scan is skipped for that session, and the log says so; music copied in the same session
  is found by the next scan. *Harness-tested; device-unverified.*
- **A launcher cut off while being copied is refused.** The install checks looked for a line well before
  the launcher's end, so a copy cut after it passed. They now require the last line.
- `probe` and the player shim keep their hex dumps inside their buffers, and an FM recording's
  permissions are set before it takes its final name.

### Security

- The CI jobs run with read-only repository permissions.

## [0.4.5] — 2026-11-25

### Fixed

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

- **Big cover in Nocturne** (#63). Settings ▸ Now Playing ▸ **Big cover** draws Nocturne's cover
  full width under the status bar, where the Cinder style puts it, instead of the inset one. The
  codec line moves to the status bar, which already shows it. Off by default.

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

## [0.3.22] — 2026-10-28

### Changed

- **Back works on Now Playing.** The left-edge swipe did nothing there: opening Now Playing (a
  song, the mini player, unlocking) cleared the way back. It now returns to the screen Now Playing
  was opened from, or opens the Library when there is none; never to the Lock screen.
  *Host-tested.*
- **Turning Hold off lights the screen (#51).** It stayed dark until Power. *Device-unverified.*
- **More settings is grouped by topic.** Library, Now Playing (the swipes, the toolbar button,
  the back arrow, the track number), Gestures & buttons (the pull-down panel, Hold), Power saving,
  System, About, so a row is where its subject is.

- **The left-edge swipe for Back is easier to hit.** It had to start in the leftmost 38 px (about
  3 mm of glass) and travel 120 px; on Now Playing a thumb that landed a few millimetres in turned
  the artwork's page or skipped back a track instead. The band is now 56 px (about 5 mm) and the
  travel 100 px, on every screen. Dev builds log a near miss ("edge-back near miss: start x=…") so
  the numbers can be tuned. *Device-unverified.*

- **Bluetooth ▸ Sound quality says what each codec is for.** The codec chips are now a row each,
  Best first, with one line in plain words ("Not sure? This one picks for you", "Apple's · AirPods
  and Beats", "Works with all headphones") and a rough tag of how it sounds (AUTO, HI-RES, HIGH,
  GOOD, BASIC). The sections read "How music is sent" and "LDAC quality", and each LDAC mode says
  what it trades. The page scrolls to the rest. *Host-tested.*
- **Only the ☰ on the top bar opens the Menu (#51).** Any tap along the bar outside the clock, the
  ☰ and the bookmark used to open the Menu, which threw people out of a settings page when a tap
  meant for the back arrow or a top row landed a few pixels high. Those taps now do nothing.
  Verified on the owner's player.
- **The top bar on the USB storage screen.** It shows the clock and battery there now, like every
  screen but onboarding and the Winamp and cassette views. Its taps stay off while the PC has the
  drive, so a stray one cannot interrupt a copy. *Device-unverified.*
- **Big view: bigger covers in lists.** The Albums, Artists and Playlists lists, an artist's
  albums, a playlist's songs and Up Next draw their covers at 60 px instead of 48 in Big view,
  to match the taller rows. Grid covers grow from 96 px to 132, three across. With Big view off
  nothing changes. *Device-unverified.*
- **Albums grid: three packed looks on the ORDER chip.** In grid view, ORDER now steps ARTIST →
  PACKED → PINNED → EDGE → A-Z → ADDED → YEAR. All three keep artist order but drop the header
  lines, so the covers fill every row the way A-Z does. PACKED leaves the artist on each cover's
  second line; PINNED keeps the artist of the top row in a band above the grid as you scroll;
  EDGE marks each artist's first cover with an accent bar and its name in the accent colour. The
  list views keep their four steps. *Device-unverified.*
- **Audiobooks: a Music/Books switch in place of the book button.** With audiobooks in the library
  the Library's title spells "Music" and a tap on it opens the audiobooks, whose list spells
  "Books" in the same place; a tap there returns to the Library on the tab it was left on. The
  small book icon in the Library header is gone, which gives the caption back its room. A library
  with no audiobooks looks as before.
  The switch replaces the screen rather than stacking on it, and the Library button on Now
  Playing opens whichever of the two you last browsed.
- **One install option for mono, with or without Wampy.** "Mono and soundscapes over music"
  (`preload`) now installs beside Wampy too: Wampy's library still loads first and Cinder's after
  it. The old `mono` option, which took the place of Wampy's library in Sony's sound service, is
  gone. Every install puts Wampy's file back where Wampy put it, and an Update ticks the remaining
  option on a player where the old one was working, so mono keeps working there.
  *Device-verified on a stock player without Wampy*, on the jack and over Bluetooth (a
  left-only/right-only test track, Mono on and off); a player with Wampy is not yet (checklist
  43.13).
- **Fewer files on the release page.** The install and uninstall `.UPG` packages and libusb's
  licence are now one download, `cinder-extras.zip`, beside the installer and cinder-rescue for
  each system. Most people need none of it: every installer carries both packages. The zip also
  holds the packages for a player running Walkman One (`.nw-wm1a.upg`), which no release had
  attached before, and a README saying which is which.
- **The installer says which package it put on the player, and why**: `Package: Walkman One's
  (nw-wm1a key) (the player reports Walkman One's key)`, or what it could not read and what it went
  by instead. Sony's updater drops a package sealed for the wrong key without a word, so a report
  of an install that "restarted after a few seconds" (#41) could not say which one it had been
  given.

### Fixed

- **Choosing a codec other than AAC did not switch AAC off.** With the AAC component, AAC stayed
  on after every boot whatever was chosen, and headphones that have AAC connected with it: the
  switch was decided by "is Bluetooth a source yet?", and at boot it is neither source nor
  receiver, so the receiver's setting (AAC on) was sent. Only a sink, or Cinder's receiver mode,
  now gets the receiver's setting; leaving receiver mode sends the codec choice again. *Verified
  on the owner's player: SBC XQ chosen → the CMF Buds Pro 2 connect SBC XQ after a boot and after a
  reconnect; Receiver mode still gets AAC.*
- **SBC XQ could agree an impossible bitpool range.** It kept Sony's minimum of 35, and in Dual
  Channel some headphones stop lower: the CMF Buds Pro 2 came up as "bitpool 35..31", which the
  A2DP rules do not allow and stricter headphones may refuse. The minimum is now 2; the encoder
  still runs at the top of the range. *Verified on the owner's player: "2..39".*
- **Sound quality says when the link is still AAC after you chose another codec**: "AAC stays
  until the headphones reconnect". *Host-tested.*
- **"Shuffle a playlist" did nothing when your playlists are Cinder's own.** The band on the
  Playlists tab picked only from Sony's database, which holds no playlists on a player where
  they were all made in Cinder or synced as `.m3u8` files. It now picks from the playlists the tab
  lists, and skips one the filter leaves empty instead of doing nothing. *Host-tested.*
- **`cinder-home/tools/screenshot.sh` left Cinder saving a screenshot every second.** Its trigger
  file was made by adb's root shell in the sticky `/tmp`, which Cinder cannot delete, so every
  frame after the first saw it again. The script now removes it itself.

- **Settings ▸ Device said WALKMAN ONE on Sony's own firmware.** The test for Walkman One looked
  for `/sbin/boot_complete.sh` and `/opt2`, and Sony's stock 1.02 has both: a 111-byte boot script
  of its own and a stock partition. It now looks for Walkman One's `/system/etc/.mod`, as the
  installer's log and the device map do (both had the same mistake). *Host-tested; checked on a
  stock player over adb.*
- **A player left on a wall charger no longer drops out of Cinder for good (#52).** After the
  screen-off sleep, a cable makes Cinder try to bring the USB port back, and a charger has no
  computer behind it, so every step ran out: over 25 seconds against a 20-second limit, which ends
  the app and holds every later start on Sony's player. The limit now covers the whole attempt,
  and an attempt that finds no computer is not repeated until the cable comes out.
  *Device-unverified.*
- **A big library gets a cover on every row (#46).** The album-cover cache keeps two sizes per
  album, and the larger one took the space the rest of the library's list thumbnails needed:
  on a ~1,200-album library, about 700 albums got covers and the rest a plain colour. Every album
  now gets its list thumbnail first, and the larger cover only where space is left; where it is
  missing, the album page and grid enlarge the thumbnail. *Device-unverified.*
- **The Bluetooth screen names an SBC link (#44).** It showed `CODEC 0x01` where the link was
  SBC: Sony's code for SBC had never been seen on the sending side. It now reads SBC, or SBC XQ
  with that option installed, so asking for LDAC with earphones that lack it reads
  "SBC XQ · ASKED FOR LDAC". Mapped from a user's log. *Device-unverified.*
- **The headphone jack plays again next to Wampy** (#43). With Wampy installed and the Mono and
  soundscapes option on, the jack played music 8.7 times too fast at 384 kHz, which is silence,
  whether the mono switch was on or off; Bluetooth was fine. The player's ALSA library has two
  versions of the call that sets the sample rate, an old one that takes the rate itself and the
  current one that takes its address. Next to Wampy, Cinder's sound hook looked the call up in a
  way that, on the player's system library, returns the old one, so 44,100 arrived as an address
  and ALSA chose its highest rate. It now asks ALSA's library directly, which returns the current
  one. Soundscapes next to Wampy were silent on the jack for the same reason, and play now. The
  hook's test builds a fake ALSA with both versions and runs on the player's own system library;
  it fails without the fix. Checked on a Walkman One player with Wampy 1.14.6: 384 kHz before,
  44.1 kHz after. The FM recorder's hook looked the same call up the same way and now asks ALSA
  directly too (not checked on a player).
- **A large library no longer locks Cinder out of starting** (#46). The album-cover cache filled
  `/data` (35 MB on this player; 12,500 songs on a card were enough), the launcher could then not
  write its bad-boot counter, and every start after that went to Sony's player, so Cinder never
  ran to make room. The cache now stops 4 MB short of full, and the builder stops with it (the
  albums past that draw their gradient). A launcher that finds `/data` full removes the cover
  cache, which rebuilds, and tries again before it gives up, so a player already stuck comes back
  on the first start after the update. The launcher test fills a real 256 KB filesystem to check
  both cases. *The full-disk case is unverified on a player.*
- **◁ on a paused track goes back to 0:00 and stays paused** (#50). Cinder decided "playing" from
  the position having moved in the last 2.5 s, so for 2.5 s after a pause a seek (◁ restarting the
  track, or a drag on the bar) still thought it was playing and resumed it. Reproduced on a player:
  pause, ◁ within a second, and it played. A pause Cinder sent now counts at once; after the same
  2.5 s, movement decides again, so a resume from the headphones still shows. The play button also
  turns to ▶ at once instead of up to 2.5 s late. Host-tested (`playmotion_selftest`); on a player,
  pause then ◁ sits at 0:00 paused, and ◁ while playing still restarts and plays.
- **The first ▶ after a start plays.** With the last session restored, the first press of ▶ (on
  Now Playing, the bar at the bottom, or the play button) sent Sony's player a Pause and only the
  second press played. Cinder's own idea of "playing" started out as yes on every start; it now
  starts as no when there is a session to resume, as the button already showed. Checked on a
  player: one press, music.
- **The sound settings are re-sent to the jack when Bluetooth disconnects.** When the headphones
  disconnected, the sound service rebuilt the jack's chain and Cinder sent nothing again, because it
  believed every setting was already there; it re-sent the chain only on connect. It now re-applies
  the EQ and effects on the disconnect edge too, and writes what the service reads back into
  `cinderhome.log`. *Device-unverified.*
- **No sound on the headphone jack with Mono and soundscapes installed: not fixed yet, now
  diagnosable** (#43, Walkman One 3.02). With the `preload` component the jack is silent, under
  Sony's own player too, while Bluetooth plays; without it both work. The mono library inside
  Sony's sound service now logs which library each of its ALSA calls reaches and the first three
  jack writes that fail, with their error code, and those lines are copied into `cinderhome.log`.
  The library also no longer loads a leftover `libsound_service_fw.wampy.so` (only the retired
  `mono` component made one, and reinstalling Wampy could strand it). That was the suspect in rc5;
  the reporter's player has no such file and the jack is still silent there, so the cause is open.
  On that player the jack wrote audio without an error for two seconds before Bluetooth, and the
  effects read back as sent after the disconnect; nothing was played after it, so the silent moment
  is not in a log yet. Besides the mono library, the `preload` wrapper loads the AAC encoder into
  Sony's Bluetooth service, the ATRAC switch into PlayerService and the FM recorder into
  AudioInPlayerService, and each of them is a candidate.
- **The AAC encoder's log reaches the report** (#44). Its start, stop and link lines are copied into
  `cinderhome.log`, and the stop line now counts how often it fell behind and sent frames back to
  back to catch up, and how far behind it got. Its own file in `/tmp` is now readable by Cinder.
  Logging only: no change to how it sends. *Device-unverified.*
- **install.md: the sound signature has no effect on Walkman One with an external tuning** (#44).
  Walkman One swaps in its own audio HAL on every boot there, chosen by its settings and the Hold
  switch, so its Normal and Plus modes are unaffected by Cinder's choice. Documentation only.
- **Folders listed their tracks by tag, not by file name** (#45). A folder is meant to show its
  files in the order they are on the drive, as Sony's folder view does; it sorted by track number
  and title instead, so an album whose tags have no track numbers came out A-Z by title. It sorts
  by file name now. *Device-unverified.*
- **Library: tapping the view or search button no longer opens the Menu.** A tap landing a
  little high on either button reached the status bar above it. They now claim the bar's bottom
  edge, as the ORDER chip already did.
- **The Audiobooks list could not be pinned to the Shelf.** The bookmark sheet answered "Nothing to
  pin here" on it. It is a place now: it pins as "Audiobooks", is kept across a restart, and a pin
  goes back to it (at the top of the list).
- **A series name with an umlaut printed as "fu¨r".** A tagger on macOS writes "ü" as a "u" and a
  separate accent mark, and the font draws the mark after the letter. The series name read from a
  book's tags now has each such pair joined into the one letter (Latin-1 and Latin Extended-A, so also the Hungarian double acute, breve and dot above).
- **Installing on a player running Walkman One did nothing (#41).** Since 0.3.19 the installer
  has picked the Walkman One package on those players, but that package was sealed with the
  `nw-wm1a` key alone, and Walkman One's updater also wants Walkman One's own passkey. It refused
  the package at its signature check and restarted after a few seconds, with no message. The
  package is now sealed the way Walkman One's own packages are. *Device-verified* on a Walkman One
  A55: the old package was refused (`failed to check md5 & signature`), the new one installed
  Cinder (checklist 18.1).
- **A release cut after an rc kept the newest changelog entries under [Unreleased].** rc1 made
  the version's section and `tools/release.sh` then left later entries where they were, so
  v0.3.21's section was missing cinder-rescue's page, the full restore and the preload fix (now
  filed under it). Later runs merge them into the version's section.

### Added

- **Bluetooth ▸ Sound quality ▸ SBC, beside SBC XQ (#44).** With the SBC XQ component on, a plain
  SBC choice sits next to it. Some headphones' radios cannot carry SBC XQ's 540 kbit/s: a trace
  from a JBL Live Pro 2 showed the player's Bluetooth stack dropping 5.7 % of the packets, steadily,
  which plays as the music speeding up. Choosing SBC restarts Bluetooth with Sony's own SBC
  (about 330 kbit/s), the same way moving between AAC and aptX HD does; choosing anything else
  brings SBC XQ back. Without the component there is no second SBC. *Verified on the owner's
  player: SBC chosen → Bluetooth restarted, the headphones connected Joint Stereo SBC (bitpool
  35..39), not XQ's Dual Channel; SBC XQ chosen → XQ again.*

- **Now Playing: Back arrow and Track number (#51).** Two switches under Settings ▸ More settings
  ▸ Now Playing, both off by default. Back arrow puts an arrow top-left that does what the
  left-edge swipe does (the Lyrics chip moves right of it); Track number shows the song's place in
  what is playing ("3 / 12") in the middle of the top band. *Host-tested.*
- **Hold locks the buttons (#51).** Settings ▸ More settings ▸ Gestures & buttons, off by default:
  under Hold the player's own play, skip and volume buttons do nothing. Power still turns the
  screen on and off, and headphone buttons still work. *Device-unverified.*

- **SBC XQ adjusts to the signal, like LDAC's Best effort (#44).** Ten times a second it asks the
  Bluetooth stack how many packets are waiting to go out, the reading LDAC's own Auto uses: 0
  while the radio keeps up, and at its ceiling of 10 the stack throws music away, which plays as a
  speed-up. Two readings of 4 or more step the rate down (551 → 452 → 364 → 298 kbit/s, one step a
  second at most), a reading of 8 or more two steps at once; ten quiet seconds step it back up,
  and a step up that fills the queue again doubles the wait before the next. The change takes effect on the next frame,
  with no restart and no gap, and never leaves the range the headphones agreed. *Measured on the
  owner's player with a WH-1000XM4 walked out of range: the reading rose to 5 a second and a half
  before the first skipped packets and sat at 10 while 2,993 were skipped. A second walk with the
  first version skipped 195 packets in two bursts; the faster drop and the slower climb answer
  both. Third walk pending.*
- **Bluetooth logs say when audio arrives at the wrong rate or stalls (#44).** The Bluetooth
  service times every codec's audio against its rate: a wait over 150 ms, or 10 s more than 1 %
  off, is logged, with one summary line per stream. For AAC it says outright when the audio and
  the encoder disagree, which would play at the wrong speed. The sound service checks the same
  from its side. *Verified on the owner's player: one line per stream, rate within 0.1 %.*
- **Bluetooth ▸ Sound quality ▸ Best.** A new first choice that offers headphones every codec the
  player can send and lets the link take the best they share: LDAC where they have it, then
  aptX HD or aptX, then AAC (with the AAC component), then SBC. The page says which one it got
  ("Best · LDAC in use"), and LDAC's quality rows stay, since LDAC may be what it picks.
  *Verified on the owner's player: CMF Buds Pro 2 came up LDAC.*
- **For contributors: a map of a real player, a virtual player on it, and saved setups.**
  `tools/map_player.sh OUT` copies what Cinder reads from a player over adb — sysfs, procfs,
  properties, the library database and Cinder's own files — reading only, and skipping the nodes
  known to wedge or crash the player. `cargo run -p cinder-sim --bin player -- OUT` runs the real
  UI and FFI on that copy in a window, or takes `--taps` and `--shot` for scripts.
  `CINDER_HARNESS_MAP=OUT cinder-home/harness/run.sh real-player` boots the shell on the same copy
  and lists every `/sys` and `/proc` path it opened that the player does not have. With
  `CINDER_HARNESS_REAL_FFI=1` the harness links the real UI instead of its recording stubs, so the
  shell and the UI run together on that copy (`real-*` scenarios: the boot, and the first ▶ after
  a restored queue).
  `tools/player_state.sh save|load NAME` keeps named setups of a player (settings, likes, queue;
  never the recovery files) to switch between when chasing a bug.
- **Map your player, whatever the model.** `python3 tools/device_map/device_map.py` now names the
  player and its firmware itself and writes `device-map-<model>-<firmware>/`, with the values
  Cinder reads in `player-map/` (scrubbed and leak-checked like the rest). An NW-A40 or A30 with
  adb (Walkman One has it) can be mapped by its owner, and the harness then lists what Cinder would
  need there. Steps in cinder-sony-analysis's README.
- **For contributors: drive a player without the screen, and read Bluetooth send timing.**
  `tools/devctl.sh` presses buttons, taps, takes screenshots, reads the state and runs Sony's HCI
  trace over adb, with nothing installed. `analysis/tools/a2dp_timing.py` reads a trace and says
  whether audio left the player evenly, with stalls, bursts and a backed-up radio called out.
  Measurements for #44 in `analysis/RE_bt_send_timing.md`.
- **Bluetooth ▸ Debug log keeps recording past 4 MB.** It used to stop at 4 MB, about a minute of
  SBC XQ, which is too short to catch a problem that comes and goes. Each 4 MB part is now saved
  to the drive as it fills and the next one starts, up to 15 parts (60 MB). *Harness-built;
  device-unverified.*
- **Night on a schedule.** Settings ▸ Display ▸ Night is now Off / On / Auto. Auto works like a
  phone's night mode: Night comes on at Starts and goes off at Ends (18:00–23:30 and 05:00–09:00,
  every half hour; 21:00 to 07:00 to begin with), and switching it by hand in between holds until
  the next of the two. A player started during the night wakes in Night. *Device-unverified.*
- **"Make it yours" in the introduction.** A new second page offers the settings people most
  often change, as switches: Big view (and its two extras once it is on), the pull-down panel and
  the Folders tab. Each is the same switch as in Settings. *Device-unverified.*
- **Big view: Bigger top bar and Bigger icons (#51).** Two switches under Settings ▸ Big view,
  shown while it is on and off by default. Bigger top bar grows the clock, the battery, the ☰ and
  the bookmark; Bigger icons grows the arrows, the back arrow and the symbols on every screen but
  Now Playing, which Big view already sizes. *Device-unverified.*
- **Swipe up and Swipe down on Now Playing (#51).** Two new rows in Settings ▸ More settings ▸
  System pick what a swipe in the middle of Now Playing opens: the Menu, Sound, Equalizer, Up Next,
  Bluetooth, Library or Folders. Both are Off by default. A swipe up from the very bottom edge still
  opens the Shelf, and a pull from the top bar still opens the pull-down panel. Verified on the
  owner's player (Sound and Menu).
- **Now Playing's Bluetooth button can be another screen (#51).** Settings ▸ More settings ▸
  System ▸ Now Playing button makes the third button along the bottom Sound, Equalizer or the Menu
  instead of Bluetooth, in every Now Playing style. Bluetooth stays the default, and its page is
  still in the Menu and the pull-down panel. *Device-unverified.*
- **The pull-down panel opens the Bluetooth page (#51).** Tap the name on its Bluetooth row; the
  switch still turns Bluetooth on and off. *Device-unverified.*
- **Library: an opt-in FOLDERS tab** (#45). Settings ▸ More settings ▸ Folders tab puts FOLDERS
  at the end of the Library's tab strip; a tap opens the folder browser and Back comes back to the
  Library. Off by default. The strip fits itself to the width: the gaps close first, then the text
  shrinks, which also stops PLAYLISTS running to the edge at the largest text sizes.
  *Device-unverified.*
- **Save a report.** One button in the installer window (`cinder-installer --report` on the
  command line) saves `cinder-report.txt`, to attach to an issue: the player's install log,
  `exec.txt`, `cinderhome.log`, the component choices, Walkman One's boot log and settings, a
  listing of the top of the drive, which package `NW_WM_FW.UPG` is, the key the player reports and
  the filename its updater looks for, plus the window's own log. No music. *Device-unverified.*

## [0.3.21] — 2026-10-28

### Added

- **`cinder-rescue` has a window on Windows, Linux and macOS.** Double-click it and it opens a page
  in your browser: Back up, Restore (compare first, then a restore you confirm), Backups (check
  one, or give a wbrt backup its manifest) and Connection (test, and on Windows install the USB
  driver, which asks Windows for permission itself). A dark box shows the Play + Volume − steps
  while it waits for the player, with Stop waiting, and a bar follows a backup or a restore. The
  page is served only to this PC: a random port and token, and any other address or host name is
  refused. Every button runs the same command the terminal takes. *Device-verified 10-28 on
  Windows: a backup, a compare, a wbrt-style compare and a full restore were all run from the
  page. Not yet run on Linux or a Mac; the driver button not yet tried.*
- **`cinder-rescue` restores everything wbrt restores, more safely.** *Device-verified 10-28 on the
  A55 (DEVICE_CHECKLIST §42): the DA from mtkclient loaded; a 21-minute backup verified; a full
  compare an hour later found 30 of 2,351 MiB different; the same check passed by serial number
  alone; and a full restore wrote and read back those 31 MiB, left the rest alone, and the player
  started into Cinder with its library.*
  - **`--parts all`** puts back every partition in the backup but your music, including the
    partition table, bootloader, `nvram` and `nvp`. `contents` is never written: a backup holds
    only its first ~400 MB, and writing that over a drive that has changed since would corrupt it.
  - **Only what differs is written.** It compares the player with the backup 64 MiB at a time,
    writes only the 1 MiB pieces that differ, and reads each one back. `--dry-run` says how much
    of each partition differs.
  - **wbrt backups restore too**, proven to be this player's by the serial number in them (they
    record no eMMC ID). A backup of another player is refused; wbrt has no such check.
  - **No DA.bin to find.** Without `--da` it downloads mtkclient's `MTK_DA_V5.bin`, pinned to a
    commit, with wbrt's v1.0.9 release as the fallback, and saves it as `DA.bin`. A DA is used only
    if the two stages sent to the player hash to the ones verified on 10-26; mtkclient's 2023 file
    and wbrt's 2021 one carry the same stages.
  - **`cinder-rescue driver`** (Windows) installs the USB driver as wbrt does. Without a driver,
    it now says so within two seconds instead of waiting five minutes. Without USB access at all
    (WSL), it reports an error instead of crashing.
- **`cinder-rescue`: back up the player and get it out of a boot loop.** A new tool in `rescue/`
  that talks to MediaTek's download mode, which the player enters before any of its software
  runs (hold Play and Volume Down while plugging in). `dump` copies the same range as wbrt, in the
  same raw format, and writes a manifest: chip, eMMC serial and a SHA-256 for each partition.
  `verify` re-reads a backup against it. `restore` puts back only `bootimg`, `recovery`, `android`,
  `usrdata`, `cache`, `var` or `db`, only to the player the backup came from, skips what already
  matches and reads back every write. *Device-verified on the A55 under Windows: a full dump
  matched the player's own reads of every partition the running system leaves alone, and a
  restore of `bootimg`, then of `cache` (contents really different), read back and booted.* Ships
  as `cinder-rescue-windows-x64.exe`, `cinder-rescue-linux-x64` and `cinder-rescue-macos`
  (experimental; not yet run on Linux or a Mac). [`RECOVERY.md`](RECOVERY.md) Step 3 has the steps.
- **Low-latency USB DAC: its numbers on Cinder's own page.** With Low latency on, the USB-DAC
  info box shows the module's state, the PC's format, the buffer, the time streamed, dropouts and
  USB errors, read once a second from `/proc/llusbdac`. Cinder loads the module with `gui=0`, so
  llusbdac no longer draws its own screen over Cinder. The installer fetches cinder-llusbdac v0.2.0, whose patch adds both.
  *Device-verified* 10-26: Windows played through it at the jack with the stats on the page.
- **Low latency switches off without a restart.** Turning USB-DAC off now unloads llusbdac
  (`cinder-msc llusbdac-off`), which puts Sony's own USB audio function back, so the next DAC
  session can be the standard one, with the effects and Bluetooth, straight away. *Device-verified*
  10-26: load and unload twice with no reboot, then Sony's path came up (`card4`).

### Fixed

- **"Mono and soundscapes over music (without Wampy)" installed nothing when "with Wampy" was
  off**, which is what the option's own text suggests on a player without Wampy. The library both
  options use was only copied for "with Wampy", so the player skipped this option and, with it,
  Bluetooth AAC, SBC XQ and FM recording, saying only so in its install log. The installer now
  copies it for either, and the player needs the file, not the other option. *Found installing
  v0.3.21-rc1 through the window on the owner's A55; the fix device-verified with the same choices
  (all five installed).*
- **Soundscapes: Rain, Storm, Beach and Fire had a high, glittery edge.** Measured against field
  recordings, real rain, storms, surf and fires all fall away above 2 kHz. These four rose 6 to 8 dB
  instead. Each now ends with a gentle roll-off for the air between you and the sound. Rain's drops
  are lower and softer, the fire's crackles less hard and its roar quieter. Levels stay matched
  across the sounds. Details in `docs/SPEC_soundscapes.md`. *Device-checked by ear* after the first
  pass ("much better, still slightly sharp for some"); a second, gentler pass followed.
- **Settings ▸ Storage had no status bar, and said "Not read yet" for internal storage** while the
  Settings row beside it read 3.3 / 56 GB. The page left its scroll clip set, which hid the bar
  (now cleared for every screen before the bar is drawn), and its figures were only read while
  the Device screen was open. *Device-verified.*
- **The artist page left a gap beside "Shuffle artist"** for an artist with one album, where the
  Random album button would be, and the gap still answered taps. The band now takes the line.
  Random album's icon is a die rather than the grid that reads as "view". *Device-verified.*
- **The album page showed two shuffle icons side by side.** "Play album" now has a note.
  *Device-verified.*
- **A long album name was cut after about 20 characters**; it now gets two lines when one is not
  enough.
- **A long toast ran off the screen** ("Random album · …"); it ends in "…" inside its box.
- **Big view:** Bluetooth ▸ Sound quality scrolls instead of cutting off Fine volume, and its top
  line no longer ends in "…"; the DAC EQ knobs are bigger; the A–Z rail answers a wider strip.
  *Device-verified.*
- **USB after a suspend to RAM (dev builds).** Sony's own USB manager rebuilds the gadget on
  every cable event and resume, and it dropped adb each time because stock tells it adb is not
  wanted. Dev builds now tell it once at boot (`SetAdbEnabled`), so adb comes back after a
  resume and a cable plug with nothing else to do. *Device-verified* on stock 1.02
  (DEVICE_CHECKLIST 33.2). Stable builds have no adb and are unchanged.
  Sony's manager then rebuilds the gadget with adb in it, sometimes twice in a boot and once with
  the two writes 8 ms apart, too fast for the PC to see; the player then stayed off USB until a
  replug, and the keepalive, seeing adb in the function list, did nothing. It now also checks that
  the PC has configured the gadget: cable in, mass storage + adb, not configured for 5 s, and it
  composes again with the one-second gap the PC needs. *Device-verified*: the natural case
  recovered by itself 7 s after Sony's bounce, and a deliberate bounce in 11 s.
- **The Low-latency USB DAC option can be installed.** The installers up to v0.3.20-rc3 were built
  before cinder-llusbdac's first release, so they had no checksum to accept its module and said so.
  They now pin cinder-llusbdac v0.2.0 (SHA-256 `e4b8dadf…`), checked on the PC and on the player.
  Loading and unloading the module were *device-verified* 10-26 (see Added).

## [0.3.20] — 2026-10-26

### Added

- **Big view** (Settings, under Display; off by default): text at 130 % and every list row, Back,
  Sort and the library tabs 25 % bigger, for anyone who finds the rows and buttons small. The
  Size slider still goes to 140 %. On Now Playing, in every style, a tap anywhere along the
  transport row goes to the nearest control, the heart's target is bigger, and Cinder's style
  draws its controls bigger. The Menu keeps full-height rows and scrolls, Display scrolls,
  Bluetooth shows four paired devices so nothing runs into its footer, and the Lock footer, the
  intro pages and Soundscapes' level rows are laid out for the bigger text. Long captions switch
  to shorter wording, FM's fine-tune buttons, the EQ's presets and handles grow, and Winamp
  skins forgive a wider near miss; what is left is listed in `docs/PLAN_big_view.md`. With it
  off nothing moves (every preview is byte-identical).
  Host-tested; *device-unverified*.
- **A Storage page.** Settings ▸ Storage opens it: how full the internal drive and the SD card
  are, split into music, other files and free space, then the library in numbers (songs, albums,
  artists, genres, playing time, size), where it is, its formats, sample rates and bit depths, and
  the longest song, the biggest album and how much was added in the last 30 days. Read from
  Sony's music database at library build, so it opens instantly and reads no files. Sizes are in
  the units Windows shows. Host-tested; *device-verified* 10-25 for the numbers in the log
  (4,646 tracks, 238 GB card, 149 ms).
- **Audiobooks show their series.** A book whose first chapter is tagged with a series is listed
  under its author in a series heading, its number in front of the title (`3. Title`), the series in
  number order (2 before 2.5 before 10); an author's books that belong to no series follow the
  series. Read from the tags of the book's first chapter: a `series` and a `series-part` tag (or the
  movement name and number, `MVNM` / `MVIN` / `©mvn` / `mvin`) in MP3, M4B / MP4, FLAC, Ogg and Opus
  files (the names Audiobookshelf writes). Host-tested for every format; *device-verified* on an
  NW-A55 (the PR author's) for MP3: the heading, the numbers and the order. M4B and FLAC / Ogg / Opus are
  *device-unverified* (DEVICE_CHECKLIST §37.11).
- **Cinder has a folder of its own.** It lived in `/system/vendor/unknown321`, the folder Wampy's
  installer makes; it now installs to `/system/vendor/cinder`. An Update moves an older install
  across: once the Home app points at the new launcher, Cinder's files leave Wampy's folder by
  name, Wampy's own files stay, and the folder goes only if nothing is left in it. The uninstaller
  clears both. Host-tested (`tools/test_migrate.sh`, in CI); *device-unverified* (DEVICE_CHECKLIST
  §39.11).
- **Sony's Bookmark Lists in Playlists**, opt-in (`sony_bookmarks` in `cinder_advanced.conf`).
  The lists made with Sony's own player show as playlists named as Sony names them, to play; they
  are read, never changed, so they are as they were if Sony's player comes back. Host-tested with
  the files from the owner's player; *device-verified* 10-24 for listing and opening (the owner's
  two lists, with their covers and no edit bar); playing one is not yet tried.
- **The PC can see the player's system space.** Entering USB storage logs `/data`'s free space to
  `cinderhome.log`, where Flint's health card reads it. *Device-unverified.*
- **Low-latency USB DAC**, an installer option (`llusbdac`, off by default, experimental). The
  installer downloads zhangboyang's llusbdac, built for this player by
  [cinder-llusbdac](https://github.com/superwilso/cinder-llusbdac), and checks its SHA-256 on the
  PC and again on the player. Settings ▸ USB-DAC then has a Low latency switch: chosen before DAC
  mode starts, it loads the module (`cinder-msc llusbdac`), which plays to the jack with about
  50 ms of delay and stays until the player restarts. Host-tested; *device-unverified*, and the
  first load is to be done with the owner present (DEVICE_CHECKLIST §41.1).
- **Pick a Winamp skin or a cassette tape from a list.** Tapping the Winamp or Cassette chip again
  in Settings ▸ Display opens the skins (or tapes) on the drive; tapping one loads it. Winamp's own
  ⧉ button still steps to the next. *Device-unverified* (§41.2).
- **Swap the side ⏮ and ⏭ buttons** (`swap_prev_next` in `cinder_advanced.conf`), Wampy's option.
  Headphones' own buttons keep their meaning. *Device-unverified* (§41.3).
- **Drag the Winamp title to read it.** A long title in the Winamp view moves under the finger and
  scrolls on from there; a press that does not move still opens Track information. *Device-unverified*
  (§41.4).
- **Your own font.** A `cinder_font.ttf` (up to 2 MB) at the top of the drive replaces Cinder's text
  font, in every weight; characters it lacks come from the bundled fonts as before. The size limit is
  there because a large font (a CJK one) runs the player out of memory. *Device-unverified* (§41.5).
- **ATRAC files on any player** (`atrac`, off by default, needs `preload`). Sony builds the ATRAC
  decoder into every A50 and switches it off outside Japan with one call,
  `DmpFeature::IsFeaturedAtrac`, asked once when the playback service starts. A one-function
  library loaded into that service answers yes. *Device-verified by hand-install 10-22 on Walkman
  One 3.02: the service logs "ATRAC enabled.", and a SonicStage `.aa3` plays. With the library
  removed it logs "ATRAC disabled." and the same file does not start. The installer path is
  device-unverified.* Files with Sony's OpenMG copy protection still do not play.
- **Record FM radio** (`fmrec`, off by default, needs `preload`). The FM screen gains RECORD,
  which writes a WAV file to `MUSIC/FM Recordings`, named by station and time. On the headphone
  jack a library loaded into Sony's radio service copies what it reads; with BT OUT on, Cinder
  records from its own bridge. The file stays playable if the player stops mid-recording (its
  header is rewritten every five seconds). *Jack recording device-verified by hand-install 10-22:
  a 7.9 s WAV of the radio. The RECORD button, BT OUT recording and the installer path are
  device-unverified.*
- **A preset for each album or song.** Once a preset is saved (Sound ▸ Presets), Track
  information (tap the title on Now Playing) gains ALBUM and SONG beside Add to playlist. Tap
  either to step Off, P1, P2… for the album or the song that is playing. The preset loads whenever
  that album or song starts, a song's preset wins over its album's, and the sound from before
  comes back when something else plays. Deleting a preset takes it off its albums and songs.
  *Device-unverified.*
- **Presets have names, and there can be twelve.** Save current sound opens the keyboard on
  "Preset N": type a name or press DONE to keep the number (Back saves nothing). Each preset row
  has RENAME beside DELETE, and the list scrolls past four. Loading, saving and deleting say the
  name. A name is kept in the settings file as `preset<N>_name`; an older build ignores it.
  *Device-unverified.*
- **Chinese for this release's new screens.** Presets, the volume curve, the Winamp, tape and
  clock styles and FM recording are translated (1113 of 1121 strings). The eight left are the
  Winamp and cassette panel labels (FF, REW, SHUF, SIDE A…), which stay as printed on the deck.
  The words were chosen from characters the bundled font already has. A native speaker should
  read them over.
- **The Sound screens say what costs battery.** An effect that is on and in the path reads
  "On · costs battery" (DSEE HX, the normalizer, VPT, DC Phase, Vinyl, Clear Phase), and the
  10-band EQ says it runs in software. The mode line says whether Sony's effect chain runs: Direct
  skips it, and Custom runs it, measured at about 11 % more drain. In Custom the chosen EQ always
  processes, even flat, so the chain runs whatever else is off. *Host-rendered.*
- **A song Flint stored once shows on both its albums.** When Flint copies one file for a
  recording that is on two albums (an album and a best-of), it writes the other album's entry to
  `flint-shared.tsv` in the folder it syncs into. Cinder reads it with the library and lists the
  song under that album too, with that album's title, artist and track number; an album with no
  other track on the player appears as its own. Both rows play the one file, so plays, likes and
  ratings count once, to it. Sony's player ignores the list. *Device-unverified.*
- **Your own volume curve** (Sound ▸ Advanced ▸ Volume curve, needs the volume-curve option).
  Seven points choose which of Sony's volume steps volume 0, 20, 40 … 120 plays, with a straight
  line between them. "Use every step" spreads 0–120 over Sony's steps 0–100, so the dead steps
  at the top (nothing changes from 100 to 120) are gone. Every step plays one of Sony's own
  register rows, so nothing can be louder than Sony's maximum, and a curve that goes down is
  refused. Applied straight away and at every start; switching it off puts the installer's curve
  back. *Table builder host-tested, including a byte-identical rebuild of Sony's table;
  device-unverified.*
- **CUE sheets.** An album kept as one file (FLAC, APE or WAV) with a `.cue` beside it now plays
  as its tracks: Now Playing names the CUE track that is playing, ◁ and ▷ move between CUE tracks
  inside the file (at either end they skip as usual), and Track information says how many tracks
  the sheet holds. The file plays straight through, so the album stays gapless. The album's page
  lists the CUE tracks with their lengths, and tapping one plays the file from that track; the
  scrobble log gets each CUE track as a song of its own. The Songs tab still lists the file once. *Host-tested (parser, skip rules, the album page, a harness
  scenario for the transport); device-unverified.*
- **Winamp skins** (Settings ▸ Display ▸ Style ▸ Winamp). Copy classic Winamp skins (`.wsz`) to the
  top of the player's drive. Now Playing turns on its side and fills the screen like Winamp: the
  skin's main window across the top, with three rows of Up Next as its playlist under it. Every
  control in the window works:
  - **Transport:** ◁ ▶ ‖ ■ ▷, shuffle and repeat.
  - **Sliders:** volume, balance and the seek bar.
  - **Buttons:** EQ (the equaliser), PL (the playlist full screen and back), ⏏ (Settings), the
    title bar's buttons and the O A I D V bar.
  - **Display:** the time (tap for remaining), and the visualiser (tap for spectrum, oscilloscope,
    off). The clutter bar's V steps Winamp's analyzer looks (normal, fire or line, thick or thin
    bands, with peaks). All three choices are kept across restarts.
  - **Skin shapes:** a skin's `region.txt` cuts the window to its shape.
  - **Playlist:** a row plays it, and a swipe along it pages through the whole queue. Rows are
    in Cinder's own font, in the skin's playlist colours, so every script shows.

  Tapping the Winamp chip again moves to the next skin on the drive, and the choice is remembered.
  Skins saved with RLE compression, as Winamp's own base skin is, are read too. Without a skin, the
  style is Terminal with a line saying how to add one. No skin ships with Cinder. *Host-tested,
  including two real skins rendered off-device; device-unverified.*
- **Your own cassette tapes** (Settings ▸ Display ▸ Style ▸ Cassette). Put a tape folder in
  `cinder_cassette/tape/` and reel frames in `cinder_cassette/reel/` at the top of the drive, laid
  out as Wampy lays them out, so a Wampy tape folder copies straight over: an 800×480 picture,
  the reel's frames, and an optional `config.txt` placing the artist, title and album lines and
  the reel. Now Playing turns on its side and shows the tape. The reel turns while the song
  plays. Tap the left third for ◁, the middle for ▶/‖, the right third for ▷, and the top right
  corner for the Menu. A `cassette.txt` in a music folder (`tape:` and `reel:`) picks the tape
  for the songs in it. Tap the Cassette chip again for the next tape. Without a tape, Cassette is
  Cinder's drawn cassette as before. No tape ships with Cinder. *Host-tested; device-unverified.*
- **Two Now Playing styles: Cassette and Clock** (Settings ▸ Display ▸ Style). Cassette draws the
  song as a tape in a deck: the title and cover on its label, reels that wind from left to right as
  the song plays, and piano keys for the transport. Clock puts a large clock where the cover was,
  and shows it when nothing is playing too. Both keep every control, page and tap target the other
  styles have. *Host-tested (the style contract and every state); device-unverified.*
- **Search finds artists, albums and audiobooks**, listed in that order above the songs. An artist
  or album row opens its page; an audiobook plays from where you stopped.
- **Hold a song to play it next** (opt-in): `hold_play_next` in `cinder_advanced.conf`. A hold on
  Up Next still picks the row up. *Device-unverified.*

- **`cinder_advanced.conf.example` lands on the player's drive with every install**, and Help ▸
  Advanced names it. It now lists every switch Cinder reads, including `nc_probe`,
  `no_ram_suspend` and `mediastore_extra`, which were missing.

- **The Smooth (NW-WM1A) and Walkman One volume curves need no file copying.** Choosing either one
  lets the installer download the 36 KB of Sony's NW-WM1 3.02 firmware that holds the tables, from
  Sony's update server, check their SHA-256 and put them on the player's drive. Nothing is needed
  from Wampy or Walkman One. *Tested against Sony's server; not yet run in a full install.*

- **The 10-band EQ and Tone Control on Sony's own firmware, without Wampy or Walkman One.** Sony's
  stock A50 sound chain has neither filter, so over Bluetooth and USB-DAC Cinder's EQ and Tone
  Control changed nothing unless Wampy or Walkman One had added them. Cinder's sound-service library
  (the `preload` component) now adds both, after the six-band EQ. Walkman One's chain is left as it
  is. *Host- and qemu-tested; device-unverified.*

- **An installer for macOS (experimental).** `cinder-installer-macos`, one file for Apple silicon
  and Intel. It now finishes the install too: macOS will not pass a SCSI command to a mounted disk,
  so the installer unmounts the player's volume and sends the update command as raw USB mass
  storage. Run it with `sudo` (`install.md` has the steps). *Built and type-checked; not yet run
  on a real Mac with a player.*

### Changed

- **Suspend to RAM is on by default**, on stable builds too (`no_ram_suspend` turns it off). USB
  after a resume (DEVICE_CHECKLIST 33.2) is still partial; `cinder-msc usb-resume` now does Sony's
  own port reset and has not yet been run on a player.
- **Bluetooth auto off wakes up again.** After ten idle minutes the radio still switches off, and
  now switches back on when the player is used (the screen on or any button); the headphones
  reconnect 10–15 s later. *Device-unverified* (§41.6).
- **Hints fit at large text sizes.** At 120 % about 20 second lines were cut with "…": notes with
  room under them (the welcome pages, Noise cancelling, Device) now wrap to a second line, and
  the rest are worded shorter. `cargo run -p cinder-host -- --cut 120` lists none but song titles.
- **The installer walks you through it.** Install now asks where to start (Cinder; Cinder with the
  sound options; everything), then shows the options a group at a time (Languages, Library, Radio,
  Sound, Bluetooth, Device), then a review that says, for every option you chose, what it changes
  on the player and how to undo it. Update opens on that review with what is installed now; Back
  walks the groups. The console installer asks the same first question and shows the same
  groups and review. *Window pages checked from their screenshots and console run dry; a real
  install through the new pages has not been run.*

### Fixed

- **Silence over Bluetooth after a boot, on Walkman One.** Music played, but to the empty
  headphone jack: Walkman One 3.02 boots in Sony's "Initial" function mode, which leaves the
  Bluetooth output switched off (stock 1.02 boots in music playback and was never affected). Cinder
  now moves Initial to music playback at every boot. Using the Receiver or USB-DAC first hid it,
  because leaving either sets the right mode. *Device-verified* 10-25 by setting the mode live on
  Walkman One (audio came back at once); the boot step is *device-unverified* there.
- **Power did nothing over a dialog, USB storage or the intro.** All three swallowed the button,
  so a screen that went dark over one of them could only be woken by the Hold switch. Power now
  always toggles the screen. Host-tested; seen on the player 10-25.
- **Dev builds keep adb on stock firmware.** Sony's USB manager drops adb on every cable event
  (a cable in at boot, a plug-in, a wake); Walkman One's own boot script had been starting it
  again. The dev channel now puts it back whenever it goes. *Device-verified* 10-25.
- **Clear Bass on stock firmware.** The row was only offered on Walkman One's patched sound
  library, though stock's own chain already has the six-band EQ it lives in. Host-tested;
  *device-unverified* (is it audible).
- **Bluetooth volume that stops reaching the headphones fixes itself.** Rarely, right after a
  boot, the volume buttons moved the bar but not the headphones until they were disconnected and
  reconnected. Cinder now notices two presses in a row the headphones never answer, says
  "Reconnecting headphones to restore volume", reconnects them once, and plays on if music was
  playing. Only headphones that have answered before are ever reconnected, so ones that never
  report their volume are left alone. The Bluetooth level is also saved when the headphones report
  it, so the next connect returns them to their real level. Host-tested
  (`tools/btvolwatch_selftest.cpp`); *device-unverified* against the fault, which has not been
  reproduced.

- **A long press never fired.** The hold check also asked whether the current touch frame carried
  a position, which every frame's end clears, so it never passed between frames, where the check
  runs. Hold to play next (`hold_play_next`) played the song on the lift instead, and Up Next's
  hold-to-lift never worked by holding. A harness scenario holds a still finger. *Device-verified
  10-24*: a held song shows "Playing next" and stays queued; a held Up Next row lifts.
- **Uninstalling could leave the player with no Home app.** The backup of Sony's launch config
  could hold Cinder's own (the owner's player carried one from 2026-09-22), so the uninstaller
  "restored" Cinder's launcher and then deleted it. The installer, the uninstaller and the boot
  guard now refuse a backup that names Cinder's launcher and write Sony's four lines instead,
  which are the same on stock 1.02 and Walkman One 3.02. Host-tested; *device-unverified*.
- **A playlist's page showed a gradient where its cover goes.** The page draws its cover at
  64 px, a size the cover cache does not keep (it holds the list's 48 px and the grid's 96 px), so
  every playlist page fell back to the gradient, and tapping the cover to change it showed
  nothing changing. It now scales the cover it has. Host-tested; seen on the player 10-24.
- **Settings ▸ Device said "Needs the battery helper" on a player that has it.** For about two
  seconds after every battery reading, the CHARGER row lost the helper's reading and asked for a
  reinstall; the next refresh put READY back. The quick reading now keeps the helper's last one.
  Seen on the player 10-24, and gone on the next build (CHARGING held through eight seconds of
  battery ticks).
- **Settings ▸ Storage cut the card's numbers off.** Internal storage and the card shared one
  value, which ran out of room ("3.4 / 56 GB, SD 108…" at 120 %). The card is now the row's second
  line. Host-tested; seen on the player 10-24.
- **Every album page showed its first track as playing.** The accent row and the playing bars
  were on the last row tapped, which is row 1 when a page opens, so an album that was not playing
  looked as if it were; a playlist's page did the same with its accent row. Both now follow the
  song that is playing. Host-tested; seen on the player 10-24.
- **Chip labels were cut short.** Display's six Style chips sat in one line, which cut every name
  but "Clock" ("Noct…", "Wina…"); they are now two lines of three. And at larger text sizes the
  Menu's START ON chips read "Now Pla…" and "Last scr…": a line of chips too wide for its labels
  now steps down a size, all together, before any label is cut. The Albums and Artists shuffle
  bands' second lines were cut too ("TRACKS IN SEQUEN…"); they now read "RANDOM ALBUMS · TRACKS IN
  ORDER" and "RANDOM ARTIST · SONGS SHUFFLED", whole at every text size. Also whole at 120 % now,
  found by rendering every preview at that size: the NEW PLAYLIST tile ("NAME IT, ADD TRACKS"),
  Nocturne's, Clock's and Cassette's SETTINGS, a playlist row's REMOVE?, and Track information's
  + PLAYLIST. `cargo run -p cinder-host -- --cut 120` lists what is still cut. Host-tested; the
  chips seen fixed on the player 10-24 (layout only; no style was tapped).
- **Sound's signal path left out the Dynamic Normalizer.** With it on, the strip read "SOURCE →
  NO EFFECTS → DAC EQ"; it now names NORMALIZER with the other stages, and the Menu's Sound line
  spells it as the Sound screen does ("Normalizer", not "Normaliser"). Host-tested; the old strip
  was seen on the player 10-24.
- **The search keyboard said "TAP DONE TO SAVE · BACK TO CANCEL".** A search filters as you type
  and Back keeps what was typed, so neither half was true; both searches now say "TAP DONE OR BACK
  TO SEE THE RESULTS". Host-tested; the old line was seen on the player 10-24.
- **"1 tracks".** A count of one read as a plural on album, artist and playlist rows, the
  playlist page's Play button and the artist page; in Chinese the artist and playlist counts got
  an English "s" ("2 曲目s") or stayed English ("3 albums"). Host-tested; seen on the player
  10-24 before the fix.
- **Long playlists are read whole.** A playlist in `cinder_playlists` stopped at 4,096 songs without
  a word, so a 7,000-song MusicBee playlist lost its end. The limit is now 20,000; a 10,000-line
  file reads in 2.5 ms on the PC. *Device-unverified.*
- **Timers no longer stop after 24.8 days awake** (goal 10's audit). The Home app counted
  milliseconds since boot in a 32-bit number, which overflows after 24.8 days without a suspend.
  About sixty timers compare against it: Bluetooth reconnect and volume walks, the bad-boot health
  check, the volume ramp, rescans, battery polls. Past the overflow they could stop firing, or fire
  continually. The clock and every time stored from it are now 64-bit, and so is the mono and
  soundscape shim's in Sony's sound service. The device build now fails if a time is stored in
  32 bits again. Cinder's saved data (play counts, last played, scrobbles, bookmarks) was already
  64-bit. The player's own clock still ends in 2038 (32-bit kernel and glibc), as before.
  *Device-unverified.*
- **FM over Bluetooth (BT OUT) read the radio as 32-bit audio.** The radio's capture is 16-bit,
  and the bridge it shares with USB-DAC → LDAC converted every block as 32-bit, which would have
  sent half the samples at the wrong rate. It now converts each source as what it is. FM over
  Bluetooth has still never been run with headphones connected. *Device-unverified.*
- **Sony's EQ after Boot to stock** ([#35](https://github.com/superwilso/Cinder/issues/35)). The
  hand-back set Sony's EQ selector, but Sony keeps settings in a cache that only reaches storage on
  a flush, a suspend or a shutdown, and Cinder's restart skips all three. Stock came up with
  Cinder's ten-band still selected, so its equalizer did nothing. The hand-back now flushes, and if
  that fails, the launcher sets the selector again on the way into stock. *Device-unverified.*

### Removed

- **The `w1tuning` installer option.** It wrote one of Walkman One's own NVRAM images to the
  player, and nothing it unlocked changes the sound (`analysis/RE_walkmanone_installers.md`). A
  tuning applied earlier stays applied; `cinder_nvram_backup.img` on the drive still holds the
  player's own data.
- **Looking for volume tables in Wampy's folder.** The PC installer fetches Sony's own files.

## [0.3.19] — 2026-10-20

### Changed

- **New licence: PolyForm Noncommercial 1.0.0.** Cinder stays free to use, change and share for
  anything non-commercial; selling it, or building it into a product that is sold, is no longer
  allowed. Releases up to v0.3.18 were MIT, and those copies stay MIT.

### Added

- **The installer installs over Walkman One.** It reads the player's key over USB (the one Sony's
  updater opens a package with, which Walkman One changes) and writes the package made for that
  key; until now a Walkman One player dropped the package without a word. Where the key cannot be
  read (macOS, or without administrator/root rights) it judges from Walkman One's own boot log.
  Walkman One 3.02 is now listed as supported in the README, with what differs there.
  *Device-unverified: this installer has not yet been run on a Walkman One player.*
- **Bluetooth AAC, and SBC XQ, as installer options** (`bt-aac`, `bt-sbc-xq`, both off by
  default, both need the `preload` component). AAC is for AirPods, Beats and other headphones
  without LDAC or aptX. All five codecs are offered: AAC and aptX HD share the stack's fourth
  slot, so moving between those two restarts Bluetooth and reconnects. The Sound quality chips
  show AAC (and SBC XQ) only when this start of the player offers them, three to a row so every
  name fits at the larger text sizes. An AAC link is reported as AAC, not as the SBC Sony's
  status claims. The code is in [`cinder-aac/`](cinder-aac/). *AAC transmit device-verified by
  hand-install 10-20; the installer path and swapping AAC and aptX HD are device-unverified.*
- **Simplified Chinese**, translated by @yin8ruo (#28). Device-verified on stock 1.02 by the
  contributor.
- **Pick your languages in the installer.** Each language is a checkbox, with English ticked by
  default. Tick more than one and Settings › Language switches between them; with one, the row is
  not shown. *Device-unverified.*
- **Anyone can add a language.** [`docs/LOCALIZATION.md`](docs/LOCALIZATION.md) is the guide: one
  JSON file, one registry entry and one installer checkbox, with
  `tools/generate_locales.py --new <tag>` to start and `--status <tag>` to see what is left.
  There is a *Translation* issue template.

## [0.3.18] — 2026-10-19

### Fixed

- **Playlists on the SD card were missing.** Cinder read its playlist files about 2 s into a boot,
  and an exFAT card mounts about 10 s in, so playlists synced into the card's `MUSIC` folder were
  never seen. Sony's own index of them was empty too: its rows from Cinder's library scan carry no
  storage number, and Sony links playlist entries only to tracks that have one. Cinder now reads
  the playlist files again when the card mounts. *Device-verified: 9 playlists back on the owner's
  player.*

## [0.3.17] — 2026-10-18

### Added

- **Presets** (Sound ▸ Presets): save the sound you have now and come back to it. Up to four
  are kept; tapping one loads it, and Delete takes two taps. A preset holds the EQ, every effect
  and the balance; mono, the linear amp and the DAC EQ are in it only if switched on under ALSO
  SAVED. *Host-tested (tests and previews); not yet used on a player.*
- **Noise cancelling with Sony's NC earphones (issue #27).** With an IER-NW500N, MDR-NW750N or
  MDR-NC31 in the jack, a Noise cancelling row appears at the top of Sound. It opens a screen to pick
  the mode (Off, Automatic, Bus or train, Office, and Ambient sound for the IER-NW500N) and which of
  the three earphones you have, because the plug cannot say. On Walkman One, which never loads
  Sony's noise-cancelling engine and deleted its gain tables, Cinder loads the engine and rebuilds
  the tables the first time NC is switched on. Ambient sound is not offered on Walkman One, whose
  ambient filter is gone. While NC is on the DAC stays awake, so it keeps working when paused.
  [`analysis/RE_noise_cancel.md`](analysis/RE_noise_cancel.md). *The engine load and the tables
  are device-verified on a Walkman One player, and so is the codec reporting NC on when forced with
  no earphones. Nothing has been heard, and the row has not appeared on a player: it needs the
  earphones.*
- **A noise cancelling probe (issue #27).** About 3 s after the jack reads a 5-pin plug (Sony's NC
  earphones), Cinder writes `cinder_nc_probe.txt` to the player's storage: Sony's NC feature flag,
  the plug switches, whether the NC engine is loaded, the NC and jack controls, and Sony's NC log
  lines. Nothing is written for ordinary headphones; `nc_probe` in `cinder_advanced.conf` also
  writes it at start and on every jack change. Read-only. *v0.3.17-rc2 waited for the wrong
  switch (`ucom`, the codec microcontroller's health) and so never wrote the file; fixed in rc3.*

- **Audiobooks.** Anything in a `LEARNING` folder at the root of the player or the SD card (Sony's
  own language-study folder) is an audiobook. A **book button** in the Library's header, right of
  the search lens, opens the Audiobooks list, grouped by author: the author's name as a heading, their books
  indented below (a book straight in `LEARNING` has no heading). A book is the folder that holds the
  files (`LEARNING/author/book/*.mp3` is one book, its files the chapters), with where you are
  ("CH 3 OF 12 · 14:05"). Tapping a book plays it from where you left it, in the saved chapter at
  the saved position; every book keeps its own place, saved about every five seconds while it
  plays and at once on a pause, in `cinder_books.tsv` on the drive
  ([`docs/TRACK_DATA.md`](docs/TRACK_DATA.md)). Within ten seconds of the end of the last chapter a
  book counts as finished and starts again from the first chapter. **It is an installer option of
  its own, "Audiobooks (new)", off by default**; the button is drawn only when it is on and
  `LEARNING` holds books. *Host-tested only (30 new tests, 3 new harness scenarios, the new screen
  in the overflow and golden gates); nothing here has run on a player
  ([`docs/DEVICE_CHECKLIST.md`](docs/DEVICE_CHECKLIST.md) §37).*

- **Installer option: Clear Bass (Walkman One 3.02 only)**, off by default. It puts Sony's Clear
  Bass back into Walkman One's sound effects in place of the DC Phase Linearizer, and Cinder then
  shows Sound ▸ Advanced ▸ Clear Bass. Choosing "Leave as it is" on a later Update undoes it, and
  so does Uninstall. Any other player's sound library is left untouched. Only the DC Phase slot
  is offered because it is the only one run on a player. *The patch and the Cinder row are
  device-verified on one Walkman One 3.02 player; the installer step itself is host-tested (19
  checks) and has not been run through an install.*

### Changed

- **Sound ▸ More effects is gone.** VPT Surround, DC Phase and the Vinyl Processor are on Sound ▸
  Advanced with everything else Sony's chain offers, so there is one place for extras rather than
  two. Advanced scrolls. *Host-tested.*
- **The equalizer on the headphone jack is the DAC's own** (Sound ▸ Equalizer on the jack opens
  the DAC EQ). It runs in the DAC chip and costs no processor time, where Sony's 10-band costs
  about 5 % of a core. Bluetooth still uses the 10-band. **Fit my 10-band curve** on the DAC EQ
  screen copies a 10-band curve into the DAC's five bands, and **Use on the headphone jack**
  there puts the 10-band back on the jack. A player that already has a 10-band curve keeps it on
  the jack after the update; the rest start on the DAC. *Host-tested; the DAC EQ itself was
  device-verified 2026-09-29 (tables accepted and read back) but not yet measured at the jack.*
- **A/B on the Sound screen is a compare again, not a profile per output.** Tap A or B to hear
  the two sides; nothing switches by itself when headphones connect or disconnect. Bluetooth ▸
  Sound profile is gone, and the Sound profiles screen is now Presets. Both sides are kept as
  before; which side each output used is no longer read from the settings file.
- **VPT Surround, Clear Phase and DSEE AI say "Not in Walkman One's sound library" on Walkman
  One** and ignore taps. Walkman One's effect chain has none of the three, so they never did
  anything there; it was not ClearAudio+ holding them off. *Device-verified: the player logs
  `sound: Walkman One sound library`; the screens are host-tested.*
- **The three settings that took a value are lines in `cinder_advanced.conf` too:** `suspend_s=`
  (seconds of dark screen before the light sleep), `cpufloor_khz=` (the processor floor while
  playing) and `mediastore_db=` / `mediastore_root=` / `mediastore_dirs=` / `mediastore_extra=`.
  The old files (`cinder_suspend_s`, `cinder_cpufloor.conf`, `cinder_mediastore.conf`) still work
  and win where they exist. *`suspend_s` device-verified on a Walkman One player; the other two
  share its reader and are not yet run.*

- **With the Audiobooks option on, audiobooks are no longer in the music lists.** Files under
  `LEARNING` used to appear in Songs, Albums, Artists, Folders, search and every shuffle; they then
  appear only in Audiobooks. With the option off nothing changes.

- **The Sound page's mode line says what each mode costs the processor.** Measured on a Walkman
  One player with pink noise on the jack: Sony's sound service used 0.6 % of one processor core in
  Direct mode and 10.3 % in Custom with the 10-band equalizer and the Dynamic Normalizer on. About
  half of that is the 10-band equalizer. The effect on battery hours is not measured.
- **Walkman One: the ClearAudio+ mode is not offered.** Cinder asks Sony's firmware whether it has
  ClearAudio+ and shows Direct and Custom where it does not. *Device-verified.*

### Fixed

- **A flat 10-band EQ no longer keeps Sony's effect chain running.** Cinder switched the
  10-band on whenever it sent a curve, flat or not, and any filter that is on makes Sony's sound
  service process every packet. A flat curve now switches it off, so with nothing else on the
  chain is skipped, as in Direct mode. *Host-tested; the saving is not measured.*

- **Adding to the queue no longer interrupts the music.** A queue change used to hand Sony's
  player a whole new track list, which restarts the track, so Cinder held the change until the
  next song began and the first second of that song stuttered. Sony's player asks Cinder for the
  next track when it needs one, so the list is now changed in place and nothing restarts. *Device-
  verified on one Walkman One player on the headphone jack: no dropout in a recording across the
  change, and the queued song played next. Not checked on Bluetooth, with shuffle on, or in the
  last two seconds of a track.* Details: [`analysis/RE_queue_edit.md`](analysis/RE_queue_edit.md).
- **Dev builds: adb survives a start with the cable in.** The USB port was switched off and on
  2 ms apart while adding adb, so the computer never saw a disconnect and stopped talking to the
  player until the cable was re-plugged. It now stays off for one second. *Device-verified: two
  installs in a row came back with no re-plug.*

## [0.3.16] — 2026-10-11

### Added

- **Clear Bass on Walkman One** (experimental, not in the installer yet). Walkman One's sound
  library still contains Sony's Clear Bass but leaves it out of the effect chain. The script
  `cinder-home/deploy/cinder-chain.sh set clearbass` from this repository, pushed to the player
  and run over adb (so a dev build today), puts it back in place of the DC
  Phase Linearizer by changing one byte of the library; it refuses any library it does not
  recognise, keeps the original, and `revert` restores it. Both take effect at the next start.
  Cinder then shows Sound ▸ Advanced ▸ Clear Bass (Off, +2 to +10). While it is on, the 10-band
  equalizer and Tone Control are out of the path, because Sony's firmware runs only one of the
  three. Measured at the headphone jack with pink noise: +10 raises 35 to 90 Hz by about 8 dB and
  lowers everything above 140 Hz by about 2 dB. Source Direct must be off. *Device-verified on
  one Walkman One 3.02 player.*

### Changed

- **The Sound page is short, and says what mode it is in.** One control at the top picks Direct
  (no effects), Custom (your equalizer and effects) or ClearAudio+ (Sony's automatic tuning). It
  replaces the Source Direct switch on Advanced and the ClearAudio+ switch, which silently turned
  most of the page off. Below it are the everyday rows only: Profile, Equalizer, DSEE HX, Dynamic
  Normalizer and Balance. A More effects row unfolds VPT Surround, DC Phase Linearizer, Vinyl
  Processor and Advanced in place. A/B compare is unchanged. No setting changed meaning, so saved
  settings and both profiles carry over. On Walkman One the control has two modes: that firmware
  has no ClearAudio+, and the old switch never did anything there. *Device-verified on a
  Walkman One player; the ClearAudio+ mode on stock firmware is host-tested only.*
- **Bluetooth auto off also acts during wired listening.** With the screen dark, music on the
  3.5 mm jack and no Bluetooth device linked for ten minutes, the radio switches off. It used to
  wait for silence. Measured on a Walkman One player: with the radio on and nothing linked the
  processor never entered its deep idle state during jack playback (0 entries in 3 minutes), and
  with the radio off it entered it 291 times in the same 3 minutes. The saving in hours is not
  measured. The radio does not come back by itself; the switch is in Settings. *The rule is
  host-tested; not yet seen firing on a device.*

- **Suspend to RAM now follows 10 seconds after the screen-off stage** (it was 60), the delay
  Sony's own firmware uses. Still only with `ram_suspend` switched on.
- **Dev builds suspend to RAM when paused off the cable, as Sony's firmware does.** About 15
  seconds after the screen goes dark with nothing playing and no Bluetooth device linked. Power
  wakes it. `no_ram_suspend` in `cinder_advanced.conf` turns it off. Stable builds still need
  `ram_suspend`.
- **USB after a suspend to RAM is restarted the way Sony's firmware does it.** Only for players
  with `ram_suspend` switched on. Sony's USB service resets the port with two writes after a
  resume; Cinder's helper made only the first, and now makes both if the port has not come back
  by itself. *On the owner's player 2026-10-10: suspended, woke on Power, and USB worked after
  the cable went in, without needing the second write.*
- **The installer explains its options in plain words.** Every option was rewritten for the person
  installing: what it does, what you lose without it, and anything you have to do yourself. The
  technical detail moved into notes for developers that the installer never shows. Drop-downs show
  names instead of internal IDs (**Smooth (NW-WM1A)** rather than `wm1a`, **Walkman One Plus v2**
  rather than `pv2`). Each choice gets one sentence, with the current one marked. The description
  keeps its paragraphs, and the window is taller so more of it fits. The text installer explains each
  option once instead of reprinting everything after every keypress. `configure.sh` shows the same
  names. A test fails if an option's text grows past 180 words or mentions internals such as paths,
  `setuid` or ALSA devices.

- **Settings is short.** It opens as ten rows that fit the screen: Display, Brightness, Screen-off
  timer, Sleep timer, Shuffle, Date & time, Device, USB mode, Power off, and **More settings**,
  which unfolds everything else below it (library, power saving, system, about) and folds it away
  again. No row was removed or changed. *On the owner's player 2026-10-05; rows not yet walked.*
- **A sound signature now survives a Walkman One boot.** Walkman One reloads its own copy of the
  audio library at every start, which undid the signature chosen in Cinder's installer. The choice
  is now written to that copy as well. Players on stock firmware are unaffected. *Host-tested (16
  cases), device-unverified.*
- **Installer option: Walkman One external tuning** (off by default, Walkman One players only).
  Applies the tuning that matches the sound signature in your Walkman One settings, from the copy
  Walkman One keeps on the player, so its Plus mode, gain, DAC and colour settings take effect
  without the Windows tool. Your player's own factory data is saved to its drive first as
  `cinder_nvram_backup.img`, the new data is checked before and after it is written, and the
  bootloader is never touched. *Host-tested (17 cases); never run on a player.*
- **One file for the advanced switches.** The switches that were each an empty file on the
  player's storage (`cinder_ram_suspend`, `cinder_no_suspend`, `cinder_no_scrobble` and six more)
  can now be lines in a single `cinder_advanced.conf`;
  [`cinder-home/deploy/cinder_advanced.conf.example`](cinder-home/deploy/cinder_advanced.conf.example)
  lists every one with a sentence each. The old files still work. *Host-tested (two harness
  scenarios), device-unverified.*

### Fixed

- **Settings ▸ Database now finishes a large library in one press.** *Host-built; device-unverified.*
  A newly synced 4,585-track card took nine presses: the rescan stopped after 12 rounds of about
  170 tracks, and also stopped whenever Sony's scanner paused between batches. It now runs up to
  60 rounds, and a quiet store earns another scan; only two scans in a row that find nothing end
  it. A library with nothing new still settles after those two.
- **Album covers went missing after the music moved to a new card.** *Host-tested;
  device-unverified.* Thumbnails are filed under the cover's file path, so every one from the old
  location was left behind for good: 1,015 dead files filled the 35 MB data partition and 118
  albums drew as gradients ("No space left on device" in the log). When a thumbnail cannot be
  written for want of space, the ones no album uses any more are now removed and the write is
  tried again.
- **USB after a suspend to RAM.** The port came back as a host and ignored a cable until a restart (the kernel switches it on every resume unless a board ID reads 3). Cinder now sets that ID for the length of the suspend and puts the player's own value back on waking. *Device-run 2026-10-05 on Walkman One, partly working: the PC listed the player after a resume with no restart, then the port stopped answering when the PC re-enumerated it. Not reliable yet.* (`analysis/RE_usb_after_resume.md`)
- **The first start after an install is no longer logged as a failed one.** The installer removed
  the boot counter, which the boot guard reads as "the launcher never ran", so every install cost
  one of the guard's three tries. It now leaves the counter at 0. *Host-tested.*

## [0.3.15] — 2026-10-05

*Everything below was built host-only with no player attached: host-tested, in the golden
previews, and **not yet run on a device**. The library items are in
`docs/DEVICE_CHECKLIST.md` §25, the sound items in §26, soundscapes in §28 and the new visualisers in §29.*

### Added

- **Ratings.** Tap the title on Now Playing to open Track information; the first row is five stars.
  Tap one to rate the song that is playing, and tap the same star again to clear it. An album's
  page shows the average of its rated tracks, top right, and the artist page shows it beside each
  album. *Host-tested; not yet run on a device (`docs/DEVICE_CHECKLIST.md` §25).*
- **Play counts.** Cinder now counts how often each song is played and when it was last played. A
  play counts the same way a scrobble does: half the song or four minutes. It is counted even if
  the scrobble log is switched off. An artist's page lists their three most played songs once you
  have played something of theirs. *Host-tested; §25.*
- **Smart playlists.** Library ▸ Playlists ▸ **SMART** makes a playlist from rules instead of a
  list: a minimum rating, when it was last played (recent, not lately, never), and the format
  (FLAC, MP3, M4A, Hi-Res), sorted by title, plays, last played, rating or date added. It sits at
  the top of the Playlists tab with a diamond, and always holds whatever matches now. **EDIT** on
  its page changes the rules or deletes it. *Host-tested; §25.*
- **Playlist editing.** **EDIT**, top right of one of your own playlists, opens an editor: drag a
  row by its handle to move it, × to remove it, **UNDO** to take a step back, **DONE** to save.
  Nothing is written until DONE, and Back leaves without saving. *Host-tested; §25.*
- **Shuffle by album or by artist.** **Settings ▸ Shuffle** chooses what the shuffle button (and
  Up Next's MIX) deals: **Songs**, as before; **Albums**, whole albums in a random order, each
  played in its own order; or **Artists**. The album that is playing carries on first. Songs is the
  default. *Host-tested; §25.*
- **An EDITED tag** on a playlist that was changed on the player, so you can see which ones your PC
  has not taken back yet. The mark is one comment line in the `.m3u8`.
- [`docs/TRACK_DATA.md`](docs/TRACK_DATA.md): where ratings, play counts and smart playlists are
  kept (`cinder_stats.tsv` and `cinder_views.conf` on the player's drive) and what the files look
  like, for Flint and for anyone who wants to back them up or edit them.
- **Sound profiles per output.** A and B on the Sound screen are now two whole **profiles** — the
  equalizer, every effect on Sound and on Sound ▸ Advanced, the Tone Control bands and the
  balance — and each output remembers which one it uses: the headphone jack, Bluetooth, and
  USB-DAC. Connect headphones and the player switches to Bluetooth's profile by itself; unplug
  them and it goes back to the jack's. **Sound ▸ Profile** opens a new **Sound profiles** screen to
  pick the letter for each output, and **Copy A to B** starts one profile from the other. Tapping
  A or B in the Sound header picks the profile for the output that is live at that moment. Mono,
  the linear headphone amp and the DAC EQ are not part of a profile. Whether Sony's effects reach
  the PC's audio in USB-DAC mode is not known yet, and that row says so.
- **Bluetooth ▸ Sound profile.** A row under THIS DEVICE shows the profile Bluetooth uses and
  opens Sound profiles.
- **`cinder-probe --soundsettings`** reads six Sony sound settings nothing in Cinder had touched
  before (how DSD is converted to PCM, the LPCM playback mode, the headphone model). Read-only;
  no screen offers them. *Signatures from disassembly, unverified on device.*
- **`cinder-sim --script FILE`** (the `device` binary) drives the real navigator from a list of
  taps, drags and route changes with no window, and writes frames to disk — for machines with no
  X server to send a touch through.

- **Soundscapes** (Menu ▸ Soundscapes). Rain, a storm with distant thunder, a beach, a stream,
  wind, a fire, a night of crickets, and white, pink and dark noise, over the music or on their
  own, with one level for each. None of them is a recording: each is made as it plays, from noise
  and events at random times, so nothing loops (the self-test searches a minute of every sound for
  a repeated second, and for any repeating period). Over library music the sound is mixed in by
  `libcinder_mono.so` after Sony's EQ and before the volume, on the jack and over Bluetooth; that
  library loads only where Wampy is installed, and without it the page says the soundscape is
  silent while music plays. With nothing playing, Cinder plays it itself through the jack or over
  Bluetooth, and gives the output back before any song starts. USB-DAC → LDAC and FM → Bluetooth
  carry it too. The sleep timer switches it off. The `mono` install option's description says it
  now carries soundscapes. *Device-unverified* — checklist §28. Write-up:
  [`docs/SPEC_soundscapes.md`](docs/SPEC_soundscapes.md).
- **Five visualisers drawn from the decoded audio**, not from Sony's twelve analyzer bands:
  **Scope** (the real waveform, triggered so a held note stands still), **Stereo field** (mid and
  side as a cloud, with the left/right correlation under it), **Spectrogram** (five seconds of the
  spectrum, scrolling), **Meters** (left and right RMS, peak and held peak on a dBFS scale) and
  **Radial**. They read the PCM tap, which now returns both channels; on FM, USB-DAC and the
  receiver, where only the analyzer's bands exist, the sample styles say "Needs library playback".
  *Device-unverified* — checklist §29.

- **A smart playlist remembers what its Shuffle band deals.** The editor has a SHUFFLE row:
  Settings (follow Settings ▸ Shuffle, as before), Songs, Albums or Artists. Saved as `shuffle=` in
  `cinder_views.conf`. The transport's shuffle button still follows the setting.
  *Host-tested; not yet run on a device (`docs/DEVICE_CHECKLIST.md` §30).*
- **Mono, the linear amp and the DAC EQ can travel with a sound profile.** Sound profiles ▸ ALSO
  PER PROFILE has a switch for each, all Off by default, so nothing changes until one is switched
  on. Switching one on or off changes nothing that is heard at that moment. Saved as
  `profile_follow=` and `bank_mono=` / `bank_amp=` / `bank_dac_eq=`.
  *Host-tested; not yet run on a device (§30).*

- **The display powers down during Bluetooth playback too.** The screen-off power state that
  already ran during jack playback now runs over Bluetooth by default. Run on Walkman One with
  LDAC headphones on 2026-10-04: entered and left four times over about four minutes, the link
  stayed up, nothing audible, interrupts 1285/s down to 931/s. If the link goes away while it is
  held, it stops for the rest of that boot and the log says so; `/contents/cinder_no_suspend_bt`
  turns it off. *One player, one pair of headphones.*
- **Settings ▸ Bluetooth auto off**, on by default. Bluetooth switches itself
  off after ten minutes with the screen off and nothing playing — no headphones connected, or
  connected and silent. It does not come back by itself. Never acts in USB-DAC mode or while
  receiving. *Host-tested (harness `bt-idle-off`); not yet run on a device (checklist 31.6).*
- **Auto power off defaults to 30 minutes** (it was Off). A paused player with the screen dark
  switches itself off after half an hour instead of running flat. A setting already saved on a
  player is kept as it is; Off is still the first choice on the row.
- **Suspend to RAM (still opt-in, `/contents/cinder_ram_suspend`) follows Sony's own rules.** It
  now waits for a minute of the screen-off state with nothing audible on any output, no Bluetooth
  device connected or connecting, not receiving, and off both the cable and the charger; before,
  it could follow ten seconds after the screen went dark and did not check Bluetooth playback.
  The file is read each time, so deleting it stops it. *Host-tested; device trial is checklist §33.*
- **An idle screen blank locks after five minutes.** The screen-off timer leaves touch awake so a
  touch can wake the screen. Left dark for five minutes it now behaves as if Power had been
  pressed: touch sleeps and only Power wakes it, so a pocket cannot keep lighting the screen.

- **Mono and soundscapes over music without Wampy: the `preload` component, off by default.**
  On a player with no Wampy, Sony's sound service has nowhere to be given a library. This
  component puts a small program in Sony's `hagodaemon`'s place (Sony's kept beside it as
  `hagodaemon.real`): it starts every Sony service exactly as before and adds
  `libcinder_mono.so` for the sound service alone. No boot image is edited. Because that program
  stands in front of every Sony service, it is only ever installed together with a boot guard,
  and only if Sony's boot script (`bootswitcher.sh`) is byte for byte the file Cinder knows — the
  same on stock 1.02 and Walkman One 3.02. On any other, nothing is installed.
  **It is on trial until the player has played five seconds of music.** The guard runs before
  any service starts: a boot that never reaches Cinder, or one where playback was started and
  never ran, and the next boot puts Sony's program back. Cinder leaves the proof itself, so
  nothing has to be confirmed from a PC. While it is on trial, a boot that lands on Sony's player
  (the cable in at power-on) counts as not reaching Cinder: play something once after installing.
  Turning the component off, or uninstalling, puts Sony's program and boot script back.
  `tools/cinder-install.sh --preload` installs it over adb through the same script.
  *Device-verified on the owner's Walkman One player 2026-10-05, over adb: first boot logged "on
  trial", Cinder left its proof, five seconds of music confirmed it, the next boot logged
  "confirmed" and the boot after said nothing. Not yet run: an install from the `.UPG`, a player
  on stock firmware, and the guard actually putting Sony's program back on a real boot (42 + 32
  host cases cover those paths). Bluetooth and soundscapes over music still not heard.*

- **A log of late audio on Bluetooth.** Nothing between Sony's sound service and the headphones
  records a dropout. The mono library sees every byte on its way to the transmitter, so it now
  keeps the time: a write issued more than its own length plus 40 ms after the one before, or a
  send that took more than 40 ms, is written to `/tmp/cinder_mono.log` with the clock. That is
  what lets a noise somebody heard be matched to what the player was doing in that second.
  *Host-tested (the shim suite); no Bluetooth link was available to run it against.*

### Changed

- **The stable install is about 4.8 MB smaller from the next release.** `cinder-probe`, the
  reverse-engineering workbench, was 48 % of the stable payload and nothing on a stable player
  (no adb) could run it; it ships on the dev channel only. The installer offers an old copy on the
  drive for cleanup.
- **The GPU present path is gone**: default off since July and measured 4.7× slower than the
  software framebuffer. With it go `cinder-gpunode` (a setuid-root helper that made four kernel
  graphics nodes world-writable; an install removes an old copy), the `gpunode` install option,
  `/contents/cinder_gpu_on`, and the Home app's link to the Mali driver.
- **Balance moves without starting a shell.** Each step of a balance drag was a `system()` call
  running `amixer`; it is now two ioctls on the codec, with the shell kept as the fallback.
  *Device-unverified.*
- **Release pages carry GitHub's own per-file digests and the build attestation**, with
  `SHA256SUMS` attached, instead of sums pasted into the body (`tools/render_release_notes.sh` is
  gone).

- **NFC stops looking for a tag while the screen is dark.** The reader polled for as long as
  Bluetooth was on, including every hour of screen-off listening. Thirty seconds after the screen
  goes dark the polling stops; it starts again within a frame of the screen lighting. The reader
  is kept open and only the poll is stopped, because closing it cost 0.78 s of frozen input at
  every wake. *Device-verified 2026-10-05 from the log: stopped 31 s after dark, back in 23 ms on
  wake, Power release read 160 ms after the press. A tap-to-pair after a wake has not been tried.*
- **On Bluetooth the codec goes to standby with the screen on too.** Standby waited for a dark
  screen whatever the route, and every wake brought the DAC and headphone amplifier back up: nine
  standbys in twenty minutes of one logged walk, the amplifier driving an empty jack for most of
  the first eleven. When music leaves over Bluetooth the codec is not in the path, lit screen or
  not. The jack is unchanged. Measured on the player: standby is what switches the codec's 2.8 V
  supply off. *Host-tested (harness); not yet run with headphones linked.*
- **Covers are decoded behind the audio.** The cover decoder and the thumbnail builder each take
  about a third of a second of CPU, and with the screen off there is one core online: the one the
  decoder and the Bluetooth encoder run on. Both threads now run at low priority.
  *Host-tested; not measured on the player.*
- **The boot guard's Home app backstop is opt-in.** `cinder-guard.sh` reverted the `.appcfg` to
  Sony's player after three boots that did not prove healthy. The launcher takes the cable escape
  before it touches its counter, so a counter left at 1 by a boot that was switched off early
  stayed at 1 through every boot with the cable in — three of those would have taken Cinder off
  the player with no file on the drive to bring it back. It now runs only where
  `/db/cinder-guard/backstop_on` exists (kept on for a player that had the guard already). The
  wrapper's trial is separate and always on. The guard's log is also bounded now.

- **The display powers down 5 seconds after the screen goes off, not 60.** A dark panel is only
  the backlight: the display clocks and its power domain stay up until then. Waking takes about a
  quarter of a second longer once it has powered down (0.48 s against 0.23 s, measured), so only
  a screen blanked in the last few seconds still wakes at once. Recorded off the headphone jack across
  the change during a song: no gap. `/contents/cinder_suspend_s` still sets the number; `0` is off.
- **The artist page** lists albums newest first.
- **The NEW PLAYLIST row** on the Playlists tab is now two buttons, NEW PLAYLIST and SMART.
- **The Sound screen is regrouped.** A Profile row, then **ENHANCE** (Equalizer, DSEE HX,
  ClearAudio+), **SPACE** (VPT Surround, DC Phase Linearizer, Vinyl Processor) and **LEVEL**
  (Dynamic Normalizer, Balance), then Advanced. Rows use the same switch and value style as
  Settings instead of boxed pills, the Equalizer is one tap away, and ClearAudio+ says what it
  replaces. The list is longer than the screen, so it scrolls under the signal path, which stays
  where it is. The balance slider, MONO and CENTRE are unchanged.
- **Advanced settings follow the profile.** Source Direct, Clear Phase, DSEE AI, DSEE HX Custom,
  the Vinyl character and Tone Control were one set shared by A and B; they now belong to each
  profile. On the first start after updating, B is given the values A had, so nothing sounds
  different until you change it.
- **The profile is checked after it is applied.** When a route change or A/B switches profile, the
  player reads the effect chain back from Sony's sound service and writes one line to its log:
  `fx-verify(…): ok` or the values that differ. *The read-back calls are unverified from inside
  the player; a wall of differences would mean the read-back does not work there, not that the
  profile failed.*
- **Settings are written safely.** The settings file is written to a temporary file, flushed, and
  renamed over the old one, so losing power mid-write leaves the old file or the new one rather
  than half of one.

- **The Menu's Equalizer row is gone.** The equalizer opens from Sound ▸ Equalizer, which also
  says when Tone Control is in the path instead.
- **An artist's page opens with its SONGS list folded.** The header reads `SONGS · n` with SHOW ALL
  beside it; tap it to open the list and again to fold it. Shuffle and the counts still cover every
  track, and an artist with no albums always shows its songs. *Host-tested (§30).*

- **Bluetooth on with nothing connected no longer polls every 3 seconds for ever.** With the panel
  dark, nobody waiting on a connect and the reconnect ladder idle (it never started, or it gave up
  after its twelve tries), the route poll drops to once a minute. Headphones that power on still
  connect and are noticed at once: connect-wait stays armed and the link listener reports it. With
  no listener the poll stays at 3 s. *Host-tested (`btpoll_selftest`); the saving is not measured.*

### Removed

- `ldac-bridge/` (the standalone daemon that could not work; USB-DAC → LDAC lives in cinder-home),
  `player/cinder-device` and `player/deploy/` (the superseded SIGSTOP overlay), the old
  click-driven `cinder-sim` browser (`--bin device` is the simulator), the installer's PNG encoder
  (screenshots are PPM, converted by the script), and the LDAC bring-up dumps. See
  [`docs/AUDIT_2026-10-05_ponytail.md`](docs/AUDIT_2026-10-05_ponytail.md) Part H.

### Fixed

- **Pause from the headphones.** Bluetooth headphones that track the player's state send PLAY
  when they think it is paused and PAUSE when they think it is playing. Only PLAY was mapped, so
  a pause from the headphones did nothing: six presses in a row in the owner's log, and then the
  headphones were switched off. PAUSE and STOP now pause, and never start a paused player.
  *Host-tested (harness); not yet pressed on real headphones.*

- **The FM radio and USB-DAC count as sound.** Every "is the player idle?" decision used its own
  copy of the test, and the copies knew about library music, the Bluetooth receiver and a
  soundscape, not the radio and not USB-DAC. With the screen off, a station or a PC's audio was
  treated as silence: the codec was put in standby under it after 30 seconds, and auto power-off
  and Bluetooth auto off could act mid-programme. There is now one definition (`Audible` in
  `main.cpp`) and all of them use it. The radio and USB-DAC also keep the display's power state
  (stage 1) off until someone has run it under them. *Host-tested; library music re-checked on
  the player in stage 1. The radio and USB-DAC cases are not yet run on a device (checklist §34).*
- **The sleep timer switches the radio off too.** It paused the album and left a station playing.
- **The USB port after a suspend to RAM.** Once a cable is in after a resume, the player waits five
  seconds and then tries to bring the port back itself, logging each step
  (`cinder-msc usb-resume`). *Untested: the trial is checklist 33.2.*

- **The shim could not find ALSA on a player without Wampy.** Its hooks reached the real functions
  with `RTLD_NEXT`, which only sees the global scope; Wampy's library happens to put libasound
  there, and without it every hook answered `-ENOSYS`, no PCM opened and the player restarted when
  music started (Walkman One, 2026-10-04; the guard reverted the wrapper on the next boot). The
  shim now asks libasound itself. `test_mono_shim.sh` loads ALSA privately as well, host and qemu;
  the old shim fails that test the way the player did. *Device-verified on Walkman One.*
- **Visualisers from the decoded audio drew for a split second and stopped.** Sony's queue is
  0.6–1.0 s ahead of what is heard and holds 0.23 s, so the packet for "now" was always gone. The
  tap keeps 1.5 s of its own and draws from that. *Device-verified: `pcm tap … (0 ms off)`.* The
  Visualiser settings page now feeds its preview too.

- **Sony's equalizer works after the cable escape, a bad-boot revert or a crash hand-over.** Only
  Settings ▸ Boot to stock handed the EQ selector back; every other road to Sony's player left its
  equalizer stored and not in the path. The launcher now runs `cinder-home --stock-eq` once, in
  the background, on its way to stock. It is spent before it runs, so it can never run on two
  boots in a row, and Sony's app does not wait for it. *The helper itself was run on a Walkman One
  player on 2026-10-04 (selector 2 → 1 as uid system, Cinder still running); the launcher path is
  covered by 21 new launcher tests and has not been run on a device (§27.5).* **Not covered: a
  full uninstall**, which removes the launcher: use Settings ▸ Boot to stock once before
  uninstalling, or pick any preset in Sony's equalizer afterwards.
- **Scope, Stereo field and Meters stayed empty.** They draw only from the decoded audio, and the
  tap drew nothing unless a 46 ms packet covered the reported position exactly; on the player it
  went a whole session without one. The nearest packet within 750 ms now stands in, and a miss is
  logged (`pcm tap MISS`) with how far off the queue was. *The cause is read from the log (no
  `pcm tap` line, Sony's analyzer started instead); the fix is host-tested and not yet run on a
  device (§24.1, §29).*

- **Sony's equalizer did nothing after Boot to stock.** Cinder switches the player's sound service
  to the 10-band equalizer, and the service remembers that across a restart. Sony's own player
  uses the six-band and never switches back, so its sliders moved and the sound did not change.
  **Boot to stock** and **Use Sony's receiver** now hand the six-band back (and switch Source
  Direct off) before restarting; Cinder takes its own equalizer again the next time it starts.
  To repair a player that is already in this state: start Cinder, update, then Boot to stock.
  Reported on r/walkman. *Host-tested; not yet heard on a device (`docs/DEVICE_CHECKLIST.md`
  §27). Uninstalling, and reaching Sony's player by the cable or the bad-boot escape, do not
  hand it back yet.*
- **Removing a track from a playlist could remove a different one** when the playlist also held a
  track the library could not find (for example one on an SD card that was out). The row is now
  matched to its line in the file first.
- **The signal path no longer ends at Bluetooth when nothing is connected.** With the radio on and
  no headphones linked, the Sound screen said `BT·LDAC` while the audio left by the jack.
- **The spare A/B setup forgot its VPT room and DC Phase filter across a restart.** Only the live
  setup's were saved; both are now.
- **Disconnecting Bluetooth re-applies the jack's sound.** The chain was re-sent when headphones
  connected and never when they left.
- The intro's "What's inside" page counted eight visualiser styles; it names the new ones now.

### Documentation

- `docs/NEXT.md` (now [`docs/ROADMAP.md`](docs/ROADMAP.md)): **the one next-steps list** across all four repositories — the
  owner's decisions, releases, offline work in order, the open device rows grouped by session, where
  the battery saving is left, and Walkman One on stock firmware. `cinder-home/ROADMAP.md`,
  `docs/PRODUCTION_READINESS.md`, `docs/FLASH_NEXT.md`, `docs/audit_notes.md` and
  `docs/open-questions.md` are deleted (their open items moved there), and `CLAUDE.md` drops its
  July history.
- [`docs/RESEARCH_bt_dsp_2026-09-30.md`](docs/RESEARCH_bt_dsp_2026-09-30.md): what is known about
  Sony's effects on the Bluetooth path (the EQ and Tone Control have Bluetooth tables in Sony's
  library; VPT, DC Phase, the Normalizer and Clear Phase are decided by tables not yet decoded;
  nothing has been measured at a sink), and the `logcat` test that settles it.
- The redesign ledger: 2a, 2a/2b and the 2g Sound profile row are built; Part G lists where the
  Sound screen differs from the mock-up and why.

## [0.3.14] — 2026-09-30

### Added

- **Library views.** A new button in the Library header, left of the ORDER caption (and left of
  search when search is installed), switches the tab you are on between layouts: **Grid** — covers
  four across with the name under each — for Albums, Artists and Playlists, and **Compact** — one
  line per item, no covers, the most rows a screen holds — for Songs, Albums and Artists. A tap
  steps to the next view and a toast names it; the item at the top of the screen stays at the top.
  Each tab remembers its own view across restarts. In the grid a tap on a cover or its name opens
  it, and the album accordion is a list-only feature. Grid covers are the 96 px ones the art cache
  already stores, loaded only for the lines on or near the screen. The search button moved 4 px
  left so the ORDER caption is no longer clipped at the largest text size. *Host-tested and in
  the golden previews; not yet run on a device (`docs/DEVICE_CHECKLIST.md` §22).*
- **Now Playing styles.** **Settings ▸ Display ▸ STYLE · NOW PLAYING** chooses how Now Playing
  is laid out:
  - **Cinder**, the screen as it was.
  - **Nocturne**: an inset cover with room around it, a large light title, a thin rail and an
    outlined play ring.
  - **Terminal**: a framed cover, monospace capitals, a rail of cells and bracketed text buttons.

  The palette, accent and night mode apply to every style. The choice is kept across restarts
  (`style=` in `cinder_settings.conf`). Now Playing's layout is now one function that both the
  drawing and the tap handling read, so a control is always tapped where it is drawn. As part of
  that, Prev and Next now respond around their icons, at x 128 and 352 rather than 130 and 350.
  *Host-tested and in the golden previews; not yet run on a device (`docs/DEVICE_CHECKLIST.md`
  §23).*
- **The visualiser runs its own FFT.** For library playback the bars now come from the decoded
  audio itself: Cinder reads the queue PlayerService fills for the sound service (a file in
  `/dev/shm` it is allowed to read, with no change to Sony's files) and runs a 2048-point FFT. Sony's
  AudioAnalyzerService, which is 12 filters and costs about 8% of a core while it runs, is no longer
  started for library playback. It is still used for FM and USB-DAC, and for any format the tap does
  not read yet. **Settings ▸ Display ▸ Visualiser ▸ Bands** chooses 12, 24, 36, 48 or 64 columns;
  with the tap each is a real band. The default stays 36. The settings page's preview is 64 px
  shorter to make room for the row. *Host-tested; not yet run on a device
  (`docs/DEVICE_CHECKLIST.md` §24).*
- **A design guide:** [`docs/DESIGN_GUIDE.md`](docs/DESIGN_GUIDE.md), for anyone designing for
  Cinder. It covers the device, the three layers (palette, style, accent), the screen's bands,
  colour tokens, type roles, touch targets, gestures, safe glyphs, what Now Playing must keep,
  performance limits, and how to contribute a palette, a mockup or a style. The plan for extending
  styles to the other screens is [`docs/PLAN_design_styles.md`](docs/PLAN_design_styles.md).
- **Bigger touch targets with the Size slider.** **Settings ▸ Display ▸ Size** used to scale only
  the text. Above 100% it now also grows the back arrow and its target, and the Library's tabs take
  the empty strip under them. Below 100% the targets stay full size. Reported on r/walkman: the
  tabs, Back and Sort were easy to miss.
- **Use Sony's receiver.** A row on the BT Receiver page restarts the Walkman into Sony's own
  player with its Bluetooth receiver already open (it asks first). The next restart comes back to
  Cinder and puts Sony's saved mode back. *Host-tested; not yet run on a device
  (`docs/DEVICE_CHECKLIST.md` 21.10).*
- **Shared palettes.** Palettes can now be shared and downloaded through
  [superwilso/cinder-themes](https://github.com/superwilso/cinder-themes). Its CI checks each one
  with the player's own rules and draws a gallery from the files. Flint (unreleased) can make a
  palette in an editor, share it through that repository's form, and install shared ones from a
  searchable list. `docs/PALETTES.md` ▸ *Share and download*. *Nothing on the player changed.*

### Changed

- **The Library's SORT/ORDER control is a button now**, with a box round it, instead of a faint
  caption under the Menu and Shelf icons. Taps a little high on it used to open the Menu or the
  Shelf; on the Songs and Albums tabs they now change the order. When the label does not fit at a
  large text size, the button shows just the order ("ARTIST").
- The BT Receiver page's footer now says **EXPERIMENTAL · TESTED WITH WINDOWS AND IPHONE**. It used
  to say *not yet heard at the jack*, which stopped being true on 2026-09-29.
- The codec on the BT Receiver page, and on the Bluetooth page for AAC headphones, is named: Sony's
  code 0x03 is **AAC**. It used to show as *codec 0x03*.

### Fixed

- **BT Receiver works from an iPhone.** Switching the receiver on while Cinder was still trying to
  reconnect Bluetooth headphones left the Walkman visible but not offering itself as a speaker, and
  an iPhone called it *not supported*. Cinder now cancels that reconnect when the receiver starts,
  and asks again every 5 seconds if the receiver is not waiting for a device. Tested 2026-09-30: an
  iPhone and a Windows PC both paired and played (AAC).
- **FM radio on Walkman One.** The tuner is powered up on a Walkman One install, and the FM screen
  reads the aerial (the headphone cable) from the hardware switch instead of reporting *no aerial*
  with the cable in. FM playback tested on a Walkman One player 2026-09-30.

## [0.3.13] — 2026-09-29

The first pass of the 2026-09 redesign is in this release. The ledger for the rest, screen by
screen, is [`docs/PLAN_redesign_2026-09.md`](docs/PLAN_redesign_2026-09.md). The redesign's
entries — all of *Added* and the first eight under *Changed* — and the text fixes at the top of
*Fixed* are host-tested, in the golden previews, and *device-verified 2026-09-28 on the owner's A55*
(`docs/DEVICE_CHECKLIST.md` §19, every row).

### Added

- **Linear headphone amp (experimental, off by default).** Sound ▸ Advanced ▸ **Linear headphone
  amp** drives the jack from the codec's conventional amplifier instead of Sony's S-Master class-D.
  Into a line input it measured about 3 dB louder at the same volume, with half the distortion and
  a flat response where S-Master tilts 0.6 dB toward the treble. Into headphones it is unmeasured,
  and it may cost battery. Cinder re-checks it every second while it is on, because Sony's
  headphone service may reset it when headphones are plugged in; while it is off, Cinder never
  touches the control. *Verified on a Walkman One player 2026-09-29 that the setting survives the
  codec sleeping. The UI and the shell are tested offline; the switch itself has not run on a
  device yet.*
- **Bluetooth Receiver (experimental).** Bluetooth ▸ **RECEIVER MODE ›** now opens a working
  page: switch it on, pair from a phone or PC, and the Walkman plays what it sends through its own
  DAC and headphone amp. It follows Sony's own sequence, read out of the stock player: it pauses
  and releases your music, switches the player's function mode to Bluetooth receiver, waits for a
  connection, becomes discoverable, and starts the sound when a device attaches. The pairing code
  shows on the page. Leaving the page turns it all off and gives your music back, and your
  Bluetooth headphones do not try to reconnect while it is on. That footer link used to be drawn
  with an arrow and answered no tap. *Device-verified 2026-09-29 on a Walkman One player: a
  Windows PC paired, connected and streamed at 48 kHz, and the owner heard it at the jack. An
  iPhone refused to pair ("not supported"), which is not understood yet.*
- **DAC EQ (experimental).** Sound ▸ Advanced ▸ **DAC EQ** is a five-band EQ that runs inside the
  headphone chip, not on the processor: bass shelf at 100 Hz, peaks at 400 Hz, 1.5 kHz and 4 kHz,
  treble shelf at 10 kHz, each from −12 to +6 dB. It costs no battery and works with the Equalizer
  and Tone Control, after both. Wired headphones only. A boost never raises the level; it lowers
  everything else instead, so nothing can clip. Source Direct holds it flat. The chip has always
  had this EQ — Sony uses it only to correct its own noise-cancelling headphones, and loads it flat
  for every other pair. Decode: [`analysis/RE_codec_tone_table.md`](analysis/RE_codec_tone_table.md).
  *On a Walkman One player 2026-09-29 the helper's tables were accepted and read back exactly, and
  a flat EQ reproduced the stock table byte for byte. Nobody has listened to it or measured it at
  the jack yet.*
- **Choose where the player opens.** The Menu has a START ON row of chips: **Library**, Now
  Playing, Menu, or **Last screen**, which reopens the list or album you were in. A HOME tag marks
  the chosen row. **The default is now Library**; pick Now Playing to keep the old behaviour. Back
  from the home screen still reaches Now Playing.
- **Settings ▸ Display.** Palette, Accent, Night, the volume readout, Size and Visualiser, on one
  screen. They were the top five rows of the long Settings list, where they sat beside Restart and
  Reset.
- **A minimal volume readout** (Display ▸ Volume: *Minimal*): a thin bar across the top of the
  screen instead of the pill. The default is still the pill.
- **Bluetooth ▸ THIS DEVICE ▸ Sound quality** shows the LDAC rate (or the codec in use) and opens
  the codec settings.
- **A Bluetooth debug log.** Bluetooth ▸ THIS DEVICE ▸ *Debug log* records the radio's traffic
  (an HCI capture Wireshark opens) and, when switched off, saves it to the drive as
  `cinder-bt-log-<time>.btsnoop` to attach to a "won't connect" report. It is off at every boot and
  stops itself at 4 MB. *Device-verified: the capture is saved to the drive.* If a firmware ever
  writes it where this app cannot read it, the toast says so and the file is still there for
  `adb pull`.
- **SensMe channels as a grid.** Two columns of tiles, each with its track count and a bar for how
  big the channel is, and one button at the foot that shuffles everything analysed. Switch on
  *Follow the time of day* and the button plays the channel for the hour instead (Morning,
  Daytime, Evening, Night, Midnight; the hour boundaries are Cinder's own guess at Sony's).
- **A palette picker.** Settings ▸ Display ▸ Palette lists every palette in `cinder_palettes/`
  with its colours beside its name; tap one to use it, and sort by name or by date added. A file
  the player refuses is listed under SKIPPED with the first thing wrong with it, instead of only in
  the log. The Palette row used to step through the palettes one tap at a time.
- **An optional pull-down panel.** Settings ▸ *Pull-down panel* (off by default): swipe down from
  the status bar for brightness (five levels), Bluetooth on/off, night, and the sleep timer
  (off, 15, 30, 45, 60 minutes). Tap the screen below it, or press Back, to close it. With the
  setting off nothing changes: no gesture, and a drag from the top scrolls as before. The Shelf is
  untouched. Asked for on the r/walkman thread.
- **Lyrics in one tap.** When the playing song has lyrics, Now Playing shows a LYRICS chip in the
  top-left corner of the cover; it opens the Lyrics screen, which was two taps deep behind Track
  information. With no lyrics there is no chip. Asked for on the r/walkman thread.
- **Save Up Next as a playlist.** Up Next ▸ *SAVE* on the NOW PLAYING heading names it on the
  keyboard (the album's name is offered when the list is one album) and saves the playing song and
  everything after it as one of Cinder's playlists. *Host-tested; device-verified 2026-09-28
  (`docs/DEVICE_CHECKLIST.md` 20.1).*
- **Stop after this song.** The sleep timer's last choice, *Song* (Settings ▸ Sleep timer, or the
  pull-down panel), pauses when the playing song ends instead of after a number of minutes. Now
  Playing's badge reads SLEEP AT SONG END while it is set. *Host-tested (three harness scenarios);
  device-verified 2026-09-28 on the jack and over Bluetooth (checklist 20.2, 20.3).*
- **Repeat album.** The repeat button now cycles off → all → **album** → one. Album repeats the
  stretch of Up Next the playing song's album occupies, so a queued song after it waits until
  repeat is turned off. Now Playing captions the icon ALBUM. With shuffle on an album's songs are
  scattered, so there is usually no stretch to repeat and the list carries on — use *one* for a
  single song. *Host-tested; device-verified 2026-09-28 on the jack and over Bluetooth, and turning
  it off again (checklist 20.4, 20.5).*

### Changed

- **Sony's regional volume limit is off by default.** Players sold in regions where Sony restricts
  headphone volume (EU `CEW2` and Korean `KR3` in Wampy's measurements) load a quieter table at
  boot. Cinder now loads the A50's plain table over it on every boot, so on those players each
  volume step is louder than on Sony's firmware; elsewhere nothing changes. The new `voltable`
  value **`region`** keeps the limit. Choosing it in the installer always takes effect, even over
  an existing setting. A missing or unreadable setting never lifts the limit, and Settings ▸ Volume
  limit (Sony's safe-listening cap) is unaffected. Existing installs set to `stock` get the plain
  table from their next boot. *Launcher tests 89/89 and installer tests 53/53 green. Verified on a
  Walkman One player 2026-09-29: after a reboot the log reads `volume curve: stock applied (A50
  curve, no regional limit)`.*
- **The Menu shows what is playing** in a strip under its title; tap it for Now Playing. The
  separate Now Playing and Up Next rows are gone (Up Next is on Now Playing's bottom bar). Every
  row now has a second line saying what is behind it.
- **Settings is grouped** into Display, Playback, Library, System and About, in the redesign's
  row style.
- **Bluetooth:** the on/off switch matches the rest of the app, and *Pair new* moved into the
  PAIRED DEVICES heading.
- **USB-DAC** no longer compares itself with the stock player.
- **Bluetooth ▸ Sound quality** is redrawn: a strip at the top says what the link is doing — the
  headphone, the codec it negotiated, and *ASKED FOR LDAC* when the link fell back to something
  else, which A2DP does without telling anyone. The codec is four chips; LDAC's modes are rows under
  Sony's own names (Sound quality priority 990, Standard 660, Connection priority 330, Best effort
  AUTO); Enhanced Mode and Fine volume sit under VOLUME CONTROL. With Bluetooth off the page is
  drawn faint, as it is inert.
- **Help & controls is one list.** Menu ▸ Help & controls used to reopen the seven-page intro; it
  is now a single page of what to do and how, starting with **the way back to Sony's player**
  (cable in, POWER at the Sony logo, four failed starts, Boot to stock), then getting around, the
  swipes, Now Playing, and the buttons. Its last row replays the intro, which still runs once on
  the first start.
- **Settings ▸ Device** is redrawn in the same style: the status word in a strip, the charge as one
  big number and bar, then plain rows. Without the battery helper the CHARGER section says so in
  one row instead of a dash.
- **Sound's signal path moved to the top**, into a strip under the header: it answers "what am I
  hearing?", so it goes where you look first. It is two lines at every text size, and a long chain
  keeps its end — the output — rather than being cut off before it.
- **Up Next is one list.** *Device-verified 2026-09-23 on the A55 (Walkman One 3.02).* The user
  queue and the album/playlist "context" were two lists, and a queued track always played before
  the rest of the album — so "play this album, then that one" could not be said. Now everything
  after the playing track is one list in play order. Swipe **left** on any song or album = *Play
  next* (straight after the playing track); swipe **right** = *Add to Up Next* (at the very end, so
  an album queued while another plays starts when that one finishes — verified by skipping across
  the boundary). Every upcoming row can be dragged anywhere, swiped away, or tapped to jump to it;
  CLEAR (with a confirmation) empties everything after the playing track. Starting something new
  when you have added tracks by hand asks *Play now, replace Up Next* / *Play now, then Up Next*.
  A resume file written by an older build is read and its queued tracks are put back in place.
- **The list you tap in is the list that plays.** A song tapped in the **Songs** tab now plays the
  Songs list in its current sort and filter, a file tapped in **Folders** plays the folder, and a
  track on an **artist page** plays that artist's tracks. All three used to play the tapped track's
  album instead (the Folders code even said it played the folder). *Host-tested.*
- **Swipe-to-queue works in Search, Folders and SensMe** as it does in every other track list.
- **The intro teaches navigation.** Seven pages: Welcome, *Getting around* (the
  status strip's clock / Menu / Shelf zones, going back, Now Playing's bottom bar), Buttons,
  *Playing & Up Next*, Gestures, What's inside, Done.
- **Sound says what is bypassed.** With ClearAudio+ on, DSEE HX, Vinyl, VPT and DC Phase are dimmed
  with "Off while ClearAudio+ is on", the signal path reads `SOURCE → CLEARAUDIO+ → …`, and the
  Equalizer screen and its Menu row say the EQ is not being heard (also for Tone Control and Source
  Direct). A change to a bypassed row is saved and a toast says so. *Device-verified.*
- **The screen-off state saves real power now.** With the screen off the display hardware kept
  drawing 60 frames a second nobody could see; the player now powers it down (and lowers the memory
  and CPU clocks to their low-voltage step) a minute after the screen goes dark — when idle, and
  while playing through the headphone jack. Nothing changes in what you hear. Measured on a Walkman
  One A55: interrupts 383 → 90 a second while playing, and when idle off the charger the chip now
  reaches its deepest idle state ~36 times a second, which it never did by default. Not over Bluetooth
  yet. To turn it off, put `0` in `cinder_suspend_s` on the drive (or `cinder_no_suspend_playing`
  for playback only). *Device-verified 2026-09-28 (`docs/AUDIT_2026-09-28_power_sound_w1.md`).*
- **The CPU no longer jumps to its top clock while the screen is dark**, and scheduler timing is back
  to the Linux defaults. From the first second the screen goes dark on the headphone jack, the
  top clock is 1040 MHz, the fastest speed that runs at the lowest voltage; it lifts again when the
  screen lights. Walkman One's 0.1 ms scheduler slices cost the audio pipeline ~3% more CPU
  for nothing you can hear, so they're reset at startup. Both go through the `cinder-power` helper.
  To keep W1's values and the full clock, put a file named `cinder_no_cpu_tune` on the drive.
  *Verified on device 2026-09-28: helper, scheduler reset at boot, cap on screen-off. Uncap on wake is harness-tested.*

### Fixed

- **A pairing request from a phone or PC can be answered.** The pairing code only ever drew on
  the Devices screen, so a device pairing TO the Walkman waited on its PIN with nothing shown, and
  gave up. The code now shows on the Receiver page, and from anywhere else Cinder opens Devices
  and wakes the screen. *Device-verified 2026-09-29.*

- **A 32-bit FLAC no longer stops all audio.** Playing one froze Sony's player service and Cinder
  showed "AUDIO STOPPED — RESTART" until a reboot. The player's FLAC decoder is libFLAC 1.3.2,
  which cannot read 32-bit frames: the file opens, then nothing decodes and the player hangs.
  FLAC 1.4 and newer write 32-bit files when asked to, and the owner's library had one. Cinder now
  leaves any FLAC wider than 24 bits out of what it sends to the player, and says so: tapping one
  shows "Can't play a 32-bit FLAC", or "Skipped a 32-bit FLAC" when the rest of the album plays.
  Convert such files to 24-bit to play them. Cause and evidence:
  [`analysis/RE_32bit_flac.md`](analysis/RE_32bit_flac.md). *Cause confirmed on the device
  2026-09-29 (the file's own frame headers); the skip is tested offline and has not run on a
  device yet.*

- **The WM1A volume curve now works on Walkman One.** Walkman One overwrites Sony's
  `ov_127x.tbl` with the A50's own curve on every boot. So choosing `wm1a` logged "applied" but
  loaded the stock curve, dead zones included. `cinder-voltable` now recognises each table by
  its checksum rather than its file name, and also finds W1's untouched copies in
  `/system/etc/.mod/gain/`. The DSD half of `w1` now loads on a stock player too.
  *Verified on a Walkman One player 2026-09-29 with `cinder-probe --volcurve`: before, the amp
  read 0x64 at both 40 and 60; after, it reads 4, 44, 84, 124, 164, 204, 228.*

- **Long names no longer run off the screen or under buttons.** A new audit renders every screen
  with hostile names (90-character titles, Cyrillic and CJK credits, the longest palette name a
  file may give) at every text size, and flags text that leaves the glass, lands on other text, or
  is covered by something drawn over it. It found:
  - a long Bluetooth headphone name ran through **Disconnect** and off the screen;
  - a long artist credit on an **album page** ran off the right edge;
  - a long playlist name as the **Add tracks** title ran off the screen and under its own count;
  - at large text sizes, the **Scan for new devices** hint ran under the SCAN button and the
    **Balance** hint touched the MONO / CENTRE buttons;
  - a palette with a long wide-character name pushed its colour swatch onto the **Palette** title.

  *Host-tested; device-verified 2026-09-28.*

- **Shuffle after starting an album part-way through dropped the tracks before the start point.**
  *Device-verified.* Shuffle now keeps the playing track playing and deals **every** other track in
  the list behind it; turning shuffle off restores the album's order and carries on from the
  playing track. A track in the list twice keeps both copies in their own places.
- **Help & Controls could not be reached with SensMe installed.** The Menu does not scroll and was
  sized for twelve rows; SensMe made thirteen and the last one was drawn below the screen. Rows now
  size to fit, and the *BT Receiver* row — a screen that says it is not available yet — moved to
  Bluetooth ▸ Receiver mode only. *Device-verified.*
- **Albums whose cover is a `Cover.jpg` in the folder showed no art.** Sony's scanner reads only
  embedded art; Cinder now falls back to `cover` / `folder` / `front` / the only image in the
  folder, and caches it for the Library. *Device-verified: 7/7 such albums on the reference library.*
- **An unknown release year printed as "0 · 10 tracks".**
- **Tapping a row inside a list longer than 512 tracks could start the wrong song** (the list was
  cut from the front). The window now always contains the tapped track.
- **The Menu called ClearAudio+ "Clear Phase"**, a different effect.
- **The Sound screen's hint said "OPTION = SWAP"** for a button this player does not have.
- **Up Next's header caption ran into the title at a large UI scale.** *Device-verified.*
- **Clock steps could stop a healthy boot being marked healthy.** The "alive 8 s after first
  paint" check measured with the wall clock; a date set by hand or the 2038 wrap (to 1901) made it
  never pass, and two such boots latch the device into stock. Now monotonic, with a harness
  scenario (`clock-steps-back`) that fails on the old code. The DB snapshot's freshness check and
  two helper timeouts no longer depend on the wall clock either.
- **Play works straight after USB mass storage.** Leaving mass storage (or USB-DAC, or FM) and
  pressing the Play button did nothing until a song was tapped; it now resumes the same song where
  it stopped. *Device-verified 2026-09-28.*
- **No more library churn after connecting to a PC.** Every mass-storage session was followed by up
  to two minutes of rebuilding the whole library over and over — 13 rebuilds and ~60 MB written to
  flash in the case measured, with no new music. It now rebuilds only when the music actually
  changed. *Device-verified 2026-09-28: one scan, no rebuilds, finished in 30 s.*
- **Unplugging while the screen is off no longer blocks the deepest idle state** until the next
  wake. *Device-verified 2026-09-28.*
- **The screen lights faster on Power** after it has been off a while (~0.3 s sooner).

## [0.3.12] — 2026-09-23

### Fixed

- **The installer unmounted `/data` on a running player.** *Sandbox-tested — 10 new cases in
  `cinder-home/tools/test_install_mounts.sh`; device-unverified.* `install_cinderhome.sh` is written
  for the Sony updater, where `/system` and `/data` are its own to mount and to take away again. Run
  on a live system it is a guest, and its tail's blind `umount /data` **succeeded** (observed
  2026-09-21), leaving a running player with no `/data` until `/system/bin/mount_partition usrdata`
  put it back. It can succeed even though the script also "mounted" `/data`, because mounting the
  same filesystem on the same point again stacks a second mount that shadows the first. The script
  now records what was already mounted before it touched anything and undoes only its own work —
  and restores `/system` to `ro` if that is how it found it, rather than leaving a live player's
  `/system` writable. All ten blind unmount sites go through one `cleanup_mounts`.

  The same stacking explains a second symptom: `data_is_mounted()` could report **not** mounted on a
  live system, because its sentinel is written to the real `/data` and is then visible or hidden
  depending on whether our own mount shadowed it. That is why one live install silently skipped the
  cable pass and the next did not. `/proc` is now believed when it says `/data` was already there.

- **The boot guard's rescue would have installed an `.appcfg` the Home-app launcher cannot read.**
  *Mechanism measured on the A55 (2026-09-23); the revert itself not re-run.* `cinder-guard.sh`
  runs under init's umask 077: its own `/db/cinder-guard` files are `0700`/`0600`. So the stock
  `.appcfg` it restores came out `0600 root:root`, and appmgrservice runs as uid 100. The temp file
  is now `chmod 0755` (stock's mode) before the move. The install payload's sanity-gate revert and
  the uninstall restore had the same missing chmod, and both now set it too. Whether the Sony
  updater's umask makes those two bite has never been measured; the chmod is right either way.
  [`docs/AUDIT_2026-09-23.md`](docs/AUDIT_2026-09-23.md) B1–B2.
- **A live install left a file on `/data` that made the next update skip the cable pass.**
  *Sandbox-tested (6 new cases in `test_install_mounts.sh`; 3 fail against the old logic). The
  stray was found on the A55.* The `/data` mount check dropped an empty sentinel file
  unconditionally. On a running player that file landed on the real partition, and nothing removed
  it. The next `.UPG` install saw it after a good mount, decided `/data` was not mounted, and
  skipped the cable pass, so the first boot showed Sony's player: issue #14's symptom again. The
  sentinel now carries this run's token, is only dropped when `/data` is not already mounted, and is
  always removed. `test_install_mounts.sh` also runs in CI now; it never did.

### Added

- **The installer says why a player is not running Cinder.** *Host-tested (3 new tests; fixture
  lines copied from a real `cinderhome.log`).* It reads two more things off the drive and shows
  them under the status, in the console and on the uninstall page:
  - Walkman One's `CFW` folder. On a player still running Walkman One, the updater drops the release
    package without a word. This is a warning, not a refusal, because the folder survives a revert
    to stock.
  - The launcher's last `-> stock` breadcrumb, when it is newer than the last start. This is the
    answer #16 had no way to give.
- **A `Sony` palette — the stock NW-A50 look.** *Validated by the palette checker and rendered
  across all 246 previews; device-unverified.* Pure black, white primary text, grey secondaries,
  Sony's `#333333` dividers and its own muted gold `#c0a565` as the accent — the colours taken from
  the carved QML in `cinder-sony-analysis`' `UI_DESIGN_SPEC.md` §4, not matched by eye. Because
  Walkman One is the same design tightened, with no colour change outside its logo art, this
  reproduces the Walkman One look as well. Colour only: stock's *layout* (88 px rows, the 152 px
  hairline) is a skin, not a palette. This is the first piece of builds ② and ④ in
  [`docs/VISION_four_builds.md`](docs/VISION_four_builds.md).


## [0.3.11] — 2026-09-21

### Fixed

- **Cinder started Sony's player instead of itself on every boot with a cable connected — and left
  no trace of why.** *Device-verified on Walkman One 3.02, 2026-09-21: cinder-home now runs as the
  Home app there.* The installer created its state directory with `mkdir -p /data/cinder` as root
  under `umask 077`, so it came out **`0700 root:root`**. The launcher and cinder-home run as **uid
  100** — which on this player *is* the user `system`, because appmgr's service line (`hagoromo2`) is
  `user system` and the Home app inherits it. Deleting a file needs write permission on the
  *directory*, so the launcher could not spend `cable_pass_once`: `CABLE_PASS_SPENT` stayed `0` and
  the rung-0 cable escape fired every boot. It could not write `bootcount` or its breadcrumb either,
  and `/contents` is not mounted that early, so the second breadcrumb path failed too.
  The directory and the cable-pass file are now `chown 100:100` as well as `chmod`ed — `chmod 755`
  alone, the fix already applied to the volume-table directory higher up in the same installer, is
  not enough for a directory that must be *written* rather than read.

  The state it produced — Sony's app running, no `bootcount`, no breadcrumb, an unspent cable pass —
  is indistinguishable from *"appmgr never exec'd the launcher"*, and that wrong conclusion was drawn
  twice before the permission bits settled it. **A launcher that ran and took an escape looks exactly
  like one that never ran, unless it can write somewhere.** A probe that logs only to `/data/cinder`
  or `/contents` proves nothing at boot; `/var/log` (init makes it `0777`) or `/tmp` do.

### Added

- **`cinder-home/deploy/cinder-guard.sh` — a boot-time backstop that sits below appmgr.**
  *Device-installed and exercised across the 2026-09-21 Walkman One session; simulation-tested for
  both its revert and its reset path.* The launcher's bad-boot counter can only advance if appmgr
  execs the launcher, so it cannot rescue a failure that happens earlier — and a loop below it needs
  wbrt. The guard is called from a six-line hook in `/system/bin/bootswitcher.sh`, the last point
  upstream of `setprop sys.sony.bootmode` (which is what starts class `hagoromo`, and therefore
  appmgr). It counts unproven boots in `/db/cinder-guard/count` and at 3 restores `.appcfg.real`
  over `.appcfg`, so Sony's player returns on its own. It depends on init, `/db` and `/data` only.
  **Not wired into the installer** — init blocks on the script that calls it, and a handful of boots
  is not enough evidence to enable that for everyone. Install steps are in the file's header.

- **What Walkman One actually does, written down.**
  [`analysis/RE_walkmanone_extract.md`](analysis/RE_walkmanone_extract.md) gains the decode of
  `/sbin/boot_complete.sh` — the 1452-line shell script that *is* the mod: the `/system/etc/.mod`
  payload it re-applies on every boot, the `/opt2` state (including full NVP and NVRAM stock
  backups), the settings keys, and the undocumented **`ADB=1`** key that keeps adb alive across W1
  boots. Also the boot order that matters for anything replacing the Home app — `boot_complete.sh`
  blocks init, `adbd` starts **before** the Home app, and `bootswitcher.sh` is the only persistent
  hook upstream of appmgr — and measurements showing the **FM chip is physically present and
  answering on Walkman One** (`DEVICEID 0x1242`), which removes the radio in software identity only.

### Changed

- **The install package can be sealed for a player that is not an NW-A50.** *Device-verified that
  the old behaviour was silent (2026-09-21); the new package is built and round-trip-checked, and has
  not yet been installed on hardware.* A `.UPG` is encrypted with the model's KAS key, and Sony's
  updater refuses one it cannot decrypt without saying so — it boots, fails, reboots, and writes
  nothing. A player running Walkman One has had its model identity rewritten, so an NW-A55 under it
  answers `nvpstr kas` with the **NW-WM1A** key and every NW-A50 package is dropped on the floor. That
  is now a reported diagnosis rather than a mystery: `pack_upg.sh <channel> <model>` takes a model,
  checks it against the list `upgtool` actually knows before packing anything, and writes a
  suffixed file (`cinder_home_install.nw-wm1a.upg`) so the stock package is never overwritten.
  Releases are unchanged — they carry the NW-A50 package only.

## [0.3.10] — 2026-09-21

### Fixed

- **A player that started Sony's app instead of Cinder said nothing about why.** *Sandbox-tested
  (three new `test_launcher.sh` scenarios); device-unverified.* Every rung of the escape ladder hands
  over to Sony's player by `exec`, and all of them run **before** the launcher has chosen a log file —
  so the one thing a person in that situation could send was an install log full of successes and an
  empty drive (#16: a clean install, `/data` mounted, the cable pass written, and no `cinderhome.log`
  at all). On the stable channel there is no adb either, so there was nothing to ask them for. Each
  hand-over now writes one line first, to `/contents/cinderhome.log` **and** `/data/cinder/cinderhome.log`,
  naming the rung: a cable at boot, POWER pressed during boot, `/contents` not mounted, the one-shot
  boot-to-stock, either off flag, a missing binary, a state directory that cannot be written, or the
  bad-boot latch with its count. The line cannot cost an escape: it is a simple command in a subshell
  with its output discarded, never a redirection on `exec` — which is the shape that caused the
  2026-07-26 brick.

## [0.3.9] — 2026-09-20

### Added

- **SensMe channels.** *Host-tested; device-unverified — `docs/DEVICE_CHECKLIST.md` 14.1–14.3.* Browse
  the library by Sony's own analysis of it and play a channel like a station: the channel list leads
  with "Shuffle all analysed", each channel opens onto its tracks behind a PLAY | SHUFFLE band, and a
  tap on a track plays **the channel** from there rather than that track's album.
  **Cinder does not do the analysis and cannot** — it comes from a tag inside each music file,
  written on a PC by Sony's Music Center or by [Flint](https://github.com/superwilso/flint), and the
  player's own scanner turns that tag into the rows Cinder reads. **Either tool works and Cinder
  cannot tell them apart**, which is deliberate: it reads what the scanner computed, never the tag.
  With nothing analysed the screen says so and names both tools instead of drawing an empty list.
- **One new install option**: `sensme` (off by default while it is new). It installs nothing and
  needs no privileges — the installer leaves `/data/cinder/sensme_on`, which the player reads at
  startup to decide whether the Menu offers the screen. The channel data is read at every library
  open either way.

### Fixed

- **An install or update through the installer looked like it had failed and reverted.** *Device-verified
  2026-09-20 on an NW-A55, twice, with the `.UPG` this release publishes: the installer logged
  `state: /data (/emmc@usrdata) mounted`, and on the second flash — cable never unplugged, the
  kernel recording VBUS at 8.96 s — the launcher found the pass on the real partition and Cinder
  came up with the cable in, which is exactly the boot that used to land on Sony's player. Also
  sandbox-tested (new `test_cable_pass.sh`) and `.UPG`-round-trip-verified. The reporter of #14 has
  a recovery that needs no new build (below).* The
  update itself succeeded every time; what failed was the promise that came back with it. The
  installer tells the user not to unplug the player, so the first boot after an update always has
  the cable in — and that boot hit rung 0, the cable escape, and opened Sony's player. v0.3.7's
  answer was a one-shot pass on `/data`: the installer's payload writes it, the launcher spends it,
  the player comes back on Cinder with the cable still in. But the payload writes it from inside
  Sony's UPDATER, which boots from a small ramdisk and mounts only `/contents` — the payload itself
  mounts `/system`, and nothing ever mounted `/data`. Every `/data` write in the install script
  therefore landed on the ramdisk, or failed, and evaporated at reboot behind a `2>/dev/null`:
  the pass never reached the launcher (#14, an NW-A55 on 0.3.4 → 0.3.8 whose player "refused to
  boot into Cinder" after four installs that all worked). The payload now mounts
  `/emmc@usrdata` at `/data` the same way it mounts `/emmc@android` at `/system`; the pass is
  verified by read-back before the log says it was left; and if the mount fails the install log
  says so and names the recovery instead of printing a line that was never true. The same mount
  makes the bad-boot flag clears, the search, sensme and scrobble flags, and the mono safe-mode
  counter survive the reboot they were written for; the uninstall payload mounts `/data` too, so its
  `/data/cinder/off` escape flag and its state cleanup actually land. For anyone already sitting
  on a "failed" 0.3.8 update: the install is on the player — unplug the USB cable, hold POWER to
  switch off, and switch on without the cable. Neither the mount nor the check trusts one source:
  the updater's `/dev` need not carry Sony's `/emmc@*` aliases, so the mount is retried against
  the raw partition, and `/proc` need not be mounted there either, so a sentinel file dropped on
  the ramdisk first decides whether anything really mounted over it — a write to an unmounted
  `/data` reads back `1` exactly like a good one, which is how this survived four installs.

- **The battery percentage jumped by tens of points, and could switch the player off.** *Host- and
  harness-tested; device-unverified.* Reported 2026-09-18: 22%, then 58% seconds after the charger
  went in, then 61%. This device has no fuel gauge — the kernel has every MediaTek state-of-charge
  source disabled, so the level comes from Sony's charger driver, which has only terminal voltage to
  work from (the repo's own 123-sample log has it tracking voltage at r = 0.96, about 4.65 mV per
  point). Load sags the cell; a charger raises it the instant the cable lands; neither moves the
  charge. The level is now slew-limited to one point per ten seconds of real time — still about
  thirty times faster than this player can really discharge — and the status bar, the Device screen and the automatic
  power-off all read that one number, so a sagged sample can no longer take the player down in the
  middle of a track. A wide gap between the raw reading and the reported level is logged once, with
  the voltage and whether a charger is attached. The limit is on TIME, not on readings, so an hour
  spent charging with the screen off is caught up at the first reading after the wake rather than
  crawling back at six points a minute — but only upward: coming down it is still one point per
  reading, because the first sample after a resume is taken at the moment the cell sags hardest and
  the automatic power-off reads this number.
- **With nothing plugged in, Settings ▸ Device reported `FAULT 2`.** *Host-tested;
  device-unverified.* The charger chip has no input then and puts a code in its fault field; the
  player is fine. The row says `ON BATTERY` now. A fault seen while a charger IS attached still
  shows, the raw registers are still on the footer untouched, and a code seen on battery is written
  to the log once rather than shown as a fault.
- **At UI scale 140% some text was drawn at the wrong size**, and a character's pixels depended on
  which screen had been drawn before it. *Host-tested.* The glyph cache bucketed sizes to a quarter
  of a pixel, so two text roles that close together shared whichever rasterisation happened first.
  Found by the golden-pixel gate while adding an unrelated screen.

## [0.3.8] — 2026-09-17

### Added

- **Mono now reaches the headphone jack and Bluetooth, on players with Wampy.** *Device-verified
  2026-09-16 by the library's own log during real playback: summed on the jack, then over LDAC,
  with the stream staying up and no reboot. The owner's listening check is still to come.* Until now
  Sound ▸ MONO could only reach USB-DAC → LDAC, because both the jack and Bluetooth are fed by
  Sony's own sound service. A small library, `libcinder_mono.so`, now runs inside that service
  and sums left and right after all of Sony's effects, halved rather than clipped, while leaving DSD
  and anything that is not plain stereo untouched. It gets there through the one library Sony's
  boot already loads into that service, Wampy's, which it keeps and loads straight back, so Wampy
  keeps working. Without Wampy nothing changes. A crash in that service switches the player off,
  so the library counts its own loads and stands aside after two boots where neither Cinder nor
  any audio started.
- **Two new install options.** `mono` (on by default) installs the library above; turning it
  off or uninstalling puts Wampy's file back. `scrobble` (on by default) lets you turn off the
  `.scrobbler.log`. There is no need to turn it off for unknown321's scrobbler: Cinder already
  writes nothing while that one is running.

### Fixed

- **Tapping headphones in Bluetooth ▸ Devices often did nothing.** *Harness- and host-tested;
  device-verified once 2026-09-15: a tap during the reconnect's own page was held instead of
  refused, and the headphones linked five seconds later.* A tap while the radio was already paging (its own reconnect attempt, or an
  earlier tap) was refused by Sony's transmitter and simply dropped, and the row's "connecting"
  spinner vanished within a frame, so it looked as if nothing had happened: on 2026-09-15, 23 of 24
  taps in 21 seconds were refused that way. A tap during a page is now held and asked for the moment
  the radio is free, a refused tap is retried, NFC taps on paired headphones follow the same rule,
  and the spinner stays until the device connects or 30 seconds pass, without sending more requests.
- **Bluetooth stuttered on the first connection after power-on.** *Harness-tested; device-unverified.*
  The saved codec choice (LDAC quality *Auto*) was sent at boot while the radio was still off, and
  nothing sent it again when the radio came up. Headphones that connected on their own got the
  fixed top LDAC bitrate, which stutters on a weak link, until Bluetooth was switched off and on.
  The choice is now sent whenever the radio is seen coming up.
- **After switching Bluetooth off and on, the volume buttons stopped reaching the headphones.**
  *Harness-tested; device-unverified.* With the switch flipped quickly, the headphones were back
  before Cinder noticed they had gone, so the set-up that follows a new connection never ran:
  no volume listener, no volume walk, no enhanced mode. The next switch then paused playback for a
  "dropped" link that was already back. Switching off now counts as the disconnect straight away.
- **Tapping a device that had just disconnected disconnected it again.** *Host-tested;
  device-unverified.* The paired-device rows kept saying "connected" until the list was read again,
  so each tap meant as "connect" sent another hang-up (11 in a row on 2026-09-16). The rows now
  follow the live connection.
- **After Disconnect, the screen still said connected until the next tap.** *Harness-tested;
  device-unverified.* The hang-up lands about a second after the request, so the check made
  straight after it still found the headphones, and with a device connected the next check was
  30 seconds away. The radio's own disconnect notice re-ran the check but skipped the part that
  asks which device is connected. Now the notice asks, and after a Disconnect tap Cinder checks
  every half second until the link is gone. The same delay made a real drop (headphones switched
  off) take up to 30 seconds to pause playback.

## [0.3.7] — 2026-09-15



### Fixed

- **An install or update through the installer ended on Sony's player.** *Launcher-tested; half
  device-verified 2026-09-15: after a `tools/cinder-install.sh` flash with the cable in, the player
  came up on Cinder, logged the stood-down line and spent the pass. The installer's own write of the
  pass, and the cable boot after it, are not yet verified.* The installer tells people not to
  unplug the player while it updates, so the boot after an install always had a cable in — and a
  cable at power-on is the escape to Sony's
  player, so the install looked as if it had failed. The installer now leaves a one-shot pass on
  `/data`: the next boot starts Cinder with the cable in, and the launcher spends the pass on that
  boot whether or not Cinder starts, so from the boot after it a cable at power-on reaches Sony's
  player again. The launcher honours the pass only if it could delete it; POWER in the logo and the
  bad-boot counter still cover that boot, and cinder-home removes any pass left over once it is
  healthy. `tools/cinder-install.sh` uses the same pass in place of the persistent opt-out it used
  to borrow and give back.
- **The Library sorted lowercase and accented names below "Z".** *Host-tested against names from
  the reference library; device-verified 2026-09-14.* Every list compared names byte by byte, so every
  capital came before every lowercase letter and every accented letter after `z`: 12 of 310
  artists (`alt‐J`, `bôa`, `julie`, `the north` …) and 127 song titles sat under `Zola Jesus`,
  while the A–Z rail filed them under their letters. Artists, albums, songs, folders and playlists
  now share one order: case-blind, accents folded (`bôa` beside `Boa`, `Édith` among the E's),
  names starting with a digit or punctuation first and other scripts after Z, as Sony's own
  scanner groups them. The rail uses the same folding, so `bôa` and `Édith` are reachable from B
  and E. The rail also used to file "The Beatles" under B while the list sorted it under T; the two
  now agree, and the setting below decides which.

### Added

- **Settings ▸ Ignore "The" in artists.** *Host-tested; device-verified 2026-09-14.* Off by default, so
  artists sort as written. On, "The Beatles" sorts among the B's — in the Artists tab, the Albums
  tab's artist groups and Songs sorted by artist, and on the A–Z rail — the way Sony's own player
  files it. Song titles and album names keep their "The" either way. The lists re-sort the moment
  it is switched, an open artist or album page stays on what it was showing, and Reset settings
  turns it off.

### Changed

- **The README shows the installer's real window** instead of an ASCII sketch of it. The pictures
  come from the installer itself: `--screenshots <dir>` (Windows, not in `--help`) renders the
  Home, Options and Confirm pages for a stand-in player, reading no drive, and
  `tools/render_installer_screenshots.sh` runs it from WSL. `tools/release.sh` re-renders them when
  the machine it runs on has Windows interop.
- **Release notes and `SECURITY.md` say which GitHub CLI can check an attestation**: 2.49 or later.
  Ubuntu's packaged 2.45 does not have `gh attestation verify`.
  
## [0.3.6] — 2026-09-14

*Tagged (`fce68fb`) but never pushed or published. v0.3.7 is the first release carrying these
changes, so its links compare against that commit rather than a tag GitHub does not have.*

## [0.3.5] — 2026-09-14

### Added

- **The `wm1a` and `w1` volume curves work from a table you bring.** *Launcher sandbox and host
  checks; device-unverified.* Put Sony's `ov_127x.tbl` (or `ov_1280.tbl`) at the top of the drive,
  or have Wampy installed, which already keeps the same files on the player. The installer takes a
  copy only if its SHA-256 is exactly Sony's, re-checks it after copying it into `/system`, and
  says in the install log which file it used or why it refused one. The setuid helper now looks in
  Sony's directory and then Cinder's, and reads nothing else. Uninstall removes Cinder's copy.
  `install.md` ▸ *The volume curve tables* says where to get them and why Cinder cannot include
  them: they are Sony's files, and Cinder's MIT licence cannot cover them. The v0.3.4 installer
  does not do this; on v0.3.4, `wm1a` and `w1` still need the table already in Sony's directory.
- **Release downloads carry a GitHub build attestation.** *Workflow change; runs for the first time
  on the next tag.* `gh attestation verify <file> -R superwilso/Cinder` shows each installer and
  `.UPG` was built by this repository's release workflow from the tagged commit. The release notes
  and `SECURITY.md` explain how to check (`docs/SHORTCOMINGS.md` D7).

### Changed

- **The README's screenshots are re-rendered at every release.** `tools/render_screenshots.sh` maps
  each image to the cinder-host preview it was copied from, and `tools/release.sh` runs it before
  tagging, so the pictures show the UI the release ships. Fourteen of them were stale.
- **The 432 committed preview PNGs are gone** (32 MB of the August UI). `golden.txt` still fails CI
  on any pixel change, and every CI run now publishes a fresh render as the `ui-previews` artifact.
- **CI checks that the ARM binaries fit the player**: 32-bit ARM, glibc no newer than 2.23, only
  libraries the firmware has, static setuid helpers (`tools/check_arm_payload.sh`). CI still cannot
  link the ARM build — it needs Sony's libraries — so `tools/release.sh` stays the link gate, and
  `docs/SHORTCOMINGS.md` A1 now says so.
- **`install.md`'s component table** matched the installer of 2026-09-11: it offered `power`, `msc`,
  `clock` and `umount` as choices and left out `fm`, `battery`, `search` and `voltable`.

### Security and privacy

- **`SECURITY.md` said Cinder ships twelve setuid-root helpers. It ships eight**, and the list left
  out `cinder-battery`. It also still described the installer as driving Sony's updater, which it no
  longer does. `docs/SHORTCOMINGS.md` repeated the same wrong count.
- **Two real Bluetooth addresses were still in the tree** after the 2026-08-24 redaction: 84 times
  inside the committed HCI capture, and in the retry-mode measurement quoted in `main.cpp`, the
  host harness and the 2026-08-26 Bluetooth audit. Both now use the documentation range, and the
  capture is `hci_reconnect_20260819_redacted.btsnoop`. The original capture is added to
  `tools/rewrite_history.sh`; the addresses stay in older commits until that rewrite is pushed.

## [0.3.4] — 2026-09-13

### Fixed

- **One unusual tag could empty the whole library.** *Reproduced and fixed on the host
  (`tracks_read_legacy_text_and_numbers_stored_as_text` failed with `Utf8Error` on the artist column
  before the change and passes after it); device-unverified on the reporter's library.* Reported
  2026-09-13 on r/walkman: a 1 TB card whose music shows on stock and not in Cinder. Their log settled
  where the fault was not — the card was mounted and its files read fine — and where it was:

  ```
  housekeeping: the library database changed -> reloading library and playlists
  [cinder-db] genres: 1196 entries
  cinder-ffi: library loaded — 0 tracks, 0 albums, 0 artists
  ```

  SQLite types values, not columns, and Sony's scanner stores what the tags said. A legacy-encoded tag
  (Latin-1 "Björk") arrives as text that is not valid UTF-8, and a track number written `03/12` stays
  text inside an integer column. The track query read both with strict types, so one such value made
  the *whole* query an error — and the library build turned that error into an empty list without a
  word. Every column the scanner fills from a tag is now read leniently (invalid UTF-8 replaced,
  `03/12` read as 3), a row that still will not read is skipped and logged instead of taking the
  library with it, and a failed query now logs `track query FAILED — <reason>` rather than showing
  "no music".

- **The player never powered itself off on a flat battery.** *Cause device-verified 2026-09-13;
  the fix is harness-verified, and the shutdown itself is device-unverified (it needs a real
  discharge).* Reported by the owner: "I don't think it actually powers off." Sony's critical-battery
  shutdown lives in the stock Qt app (`ForceShutdown.cpp`), which Cinder replaces, so Cinder's own
  low-battery guard is the only thing that can do it — and that guard decided "on battery" from
  `status == "Discharging"`. This board's battery driver never reports that. Pulling the cable with a
  2 s sysfs logger running:

  ```
  status=Full         cap=100 usb=1 dc=0    on the cable
  status=Not charging cap=94  usb=0 dc=0    cable out: this is what "on battery" looks like
  status=Not charging cap=91  usb=1 dc=0    cable back in, before charging resumes
  status=Charging     cap=99  usb=1 dc=0
  ```

  So every discharge read as charging, the guard returned on its first line, and the player ran to
  the hardware cutoff with no "charge soon" warning and no clean shutdown, `/contents` still mounted
  read-write. The same string also appears with the cable in, so no reading of it separates the two
  states. The guard now asks the charger-detect nodes (`usb/online`, `dc/online`, `ac/online`), and
  falls back to the status string only on a board without them. Manual power-off was already working
  (the same helper, device-verified again today). Four new harness scenarios pin both directions:
  `lowbatt-off`, `lowbatt-discharging`, `lowbatt-charger`, `lowbatt-warn`.

- **An exFAT microSD card stayed unmounted after USB file transfer.** *The mount command is
  device-verified against an exFAT image; the round trip with a real exFAT card is
  device-unverified.* Any card over 32 GB is exFAT, and the player formats a big card that way
  itself. Sony mounts one through FUSE (`mount.exfat` → `exfatfuse`), but `cinder-msc` only knew
  vfat: leaving mass-storage mode it tried a vfat mount twelve times, failed every time, and the card
  was gone for the rest of the boot. It now tells the two apart by the boot sector and remounts exFAT
  with Sony's own script and option string (`batch_sync,waitonfat,noatime,iocharset=UTF-8`,
  recovered from `libStorageMgrServiceFw.so`; the vfat string next to it is refused by `exfatfuse`,
  which is how the two were told apart). On the way *into* mass storage it also waits for the
  `exfatfuse` daemon to exit before handing the card to the PC, so the daemon's buffered writes can
  never overlap the PC's.

- **A library scan could erase the SD card's albums.** *Harness-verified that nothing changes for a
  card-less build; the card path is device-unverified.* The scanner rebuilds the store from what it
  can see, so a scan run while a card is in the slot but unmounted records every album on it as
  deleted. The automatic scan after a USB session now waits for the card, and Settings ▸ Database
  says "SD card not mounted — restart, then scan" instead of scanning.

- **Duplicate scrobbles with unknown321's scrobbler installed.** *Device-verified 2026-09-13 on the
  reference device, which had been running both: the boot logs `scrobble — unknown321/scrobbler is
  running (pid 308) … standing down`, and cinder-home holds no `.scrobbler.log` descriptor. Harness
  scenarios `scrobble-opens` and `scrobble-yields`.* Both scrobblers append to the same
  `.scrobbler.log`, so every play reached Last.fm twice. `/contents/cinder_no_scrobble` could silence
  Cinder's, but only for someone who had noticed the duplicates and found the flag — the reference
  device itself ran both for a week. Cinder now looks for the other scrobbler's process and stands
  its own down while it runs, including when `/contents` is reclaimed mid-boot.

- **A default install could lift Sony's regional volume restriction.** *Found by decoding the table
  files against Wampy's layout; device-unverified — no player from a restricted region has run
  either build.* Sony ships every volume table twice, plain and `_cew`, and its boot script loads
  the quieter `_cew` one on players sold where volume is restricted (Wampy's jack measurements name
  regions CEW2 and KR3). Cinder's launcher re-applied the *plain* table on every boot even with the
  wired volume curve left at `stock`, so on those players a default install made every volume step
  louder than Sony shipped it. `stock` now applies nothing. `wm1a` and `w1` are plain tables and
  still replace Sony's choice; the installer's description of them now says so.

- **The installer offered volume curves a stock player cannot load.** *The missing table and the
  logcat-only failure are device-verified 2026-09-13; the new warnings are covered by launcher test
  scenarios and are device-unverified.* The `voltable` component's `wm1a`
  and `w1` choices load the NW-WM1A's and Walkman One's tables (`ov_127x.tbl`, `ov_1280.tbl`), and
  the installer said both were "already present on every stock device". They are not: a stock
  NW-A50's `/system/usr/share/audio_dac` holds only its own `1291` tables, which Wampy's notes
  confirm. The claim came from a reference device an earlier session had copied the files onto.
  Once they were gone, every boot logged `volume curve: cinder-voltable wm1a FAILED — stock curve
  stays` — to logcat, where nobody would see it — and the player quietly kept the stock curve.
  Cinder does not ship Sony's files, so on a stock player those two choices still do nothing — but
  now visibly. The installer's description says so; the install log warns when the chosen table is
  missing; and at boot `cinderhome.log` says `volume curve: 'wm1a' needs …/ov_127x.tbl, which is not
  part of the stock firmware and is not on this player — stock curve stays` instead of a bare
  FAILED in logcat.

- **Withdrawn: "there is no EU volume cap".** `analysis/RE_volume_tables.md` (2026-09-04) compared
  the two region tables by sweeping the codec's analogue attenuator and found identical curves.
  Decoded field by field, the tables are identical *there* and differ only in the two digital volume
  stages — so the result was guaranteed and showed nothing. The document now carries the decode;
  the jack measurement that settles it is `docs/DEVICE_CHECKLIST.md` 13.6.

### Added

- **Settings ▸ Storage shows the SD card.** *The label is built on device; the row itself has not
  yet been looked at on the panel.* A card in the slot reads `SD 612 / 954 GB`, or
  `SD not mounted` — before, the row showed internal storage only, so a card that had not mounted
  looked the same as one that had. It refreshes when the card's state changes, including a big exFAT
  card whose filesystem check finishes well after boot.
- **The log says where the library is.** *Device-verified 2026-09-13: `library by storage — internal
  2281, SD 1130, unresolved 0` and `storage: SD card mounted at /contents_ext (vfat)`.* One line per
  library open and one per change in the card's mount state, with the filesystem type. "My SD music
  is missing" can now be answered from `cinderhome.log`.
- **Lyrics.** *Host-tested (parser, tag readers, screen, navigation); device-unverified.* Lyrics
  embedded in a song's tags — FLAC `LYRICS` / `UNSYNCEDLYRICS`, MP3 `USLT`, M4A `©lyr` — or a
  `Song.lrc` next to `Song.flac` (the same convention Sony's player uses, and it wins over the tags)
  give Track information a Lyrics row that opens them. Taggers store both timestamped and plain
  lyrics in the same tag, and both work. Timestamped lyrics follow the song: the line being sung is
  highlighted and held a third of the way down the page until you scroll it yourself. The parser
  takes what LRC tools actually write — repeated timestamps on one line, `[offset:]`, per-word
  stamps, and UTF-8, UTF-16 or Windows-1252 text. The highlight moves on the shell's position tick,
  so it can trail a line's start by up to a second. Not read: binary synced ID3 `SYLT` frames, and
  Ogg or DSF tags.
- **Library search, as an install option.** *Host-tested, plus harness scenarios `search-off` and
  `search-on`; device-unverified.* Off by default. When chosen, a magnifier in the Library header
  opens a search with the keyboard already up; results update on every key, matching title, artist
  or album name exactly as "Add tracks" does, and a tap plays the song. It installs no binary — only
  a flag file in `/data/cinder`, written or removed on every install, so an Update that turns it off
  really does. Songs only for now: albums and artists do not appear as results.
- **README: Coming from Walkman One.** Walkman One is listed as untested, with the likeliest failure
  (it changes the updater's key, so stock packages are refused), and a new section points to
  unknown321's write-ups on what Walkman One changes, what actually measures different at the jack,
  and SensMe. The README and the installer no longer call the `signature` component the whole of
  Walkman One's sound signature: it reproduces the plus modes, and the external tunings are another
  model's firmware.

## [0.3.3] — 2026-09-12

### Fixed

- **Text that overflowed its control in the installer window, horizontally this time.**
  *device-unverified — Win32 layout; the arithmetic is checkable by reading it.* The 0.3.2 pass
  fixed three ways text was hidden *vertically*; these are the three ways it was cut off sideways
  or off the bottom without saying so.

  - **Every single-line `STATIC` now carries `SS_ENDELLIPSIS`** — the player-state line on the
    first page, the Options page's own title, and the enum row labels. A Win32 static with no room
    and no ellipsis style simply stops drawing: "Cinder is installed (installer 0.3.0, stable) —
    Thu Sep 11" became "…(installer 0.3.0, sta" with nothing to mark the truncation.
  - **The confirm page scrolls.** It holds the longest text in the program — the action, the
    player, a line per component, the file count, then what the device does and how to recover it
    — and it grows with the catalogue. It was a `STATIC`, so on a short window the tail stopped
    being drawn, and the tail is the recovery sentence. It is a read-only scrolling `EDIT` now,
    the same treatment the component descriptions got.
  - **"Sony's updater" is gone from the text the user reads.** Four places still told them the
    player "reboots into Sony's updater" — true of the device's own updater, but the phrase now
    reads as the PC tool that 0.3.2 stopped shipping. They say "its own updater". The comment in
    `stage.rs` that explains what was removed keeps the name, because there it is the point.

  Known and left: a checkbox label longer than the window would still clip, since a checkbox has
  no ellipsis style and its row is one line tall. The longest in the catalogue today needs about
  310 px of the 560 available at the minimum window size.

- **A flaky test could block a release push, blaming the wrong screen.** *host-only — no device
  behaviour changes.* `cinder-ui`'s UI text scale is a process-global (one UI per process on the
  device, so that is the right shape there), and `text::scale_guard()` exists to serialise the
  tests around it. Thirteen rendering tests never took it. The visible symptom on 2026-09-12 was
  the pre-push gate failing on `chrome::degraded_tests::the_banner_keeps_the_battery_indicator`
  with "drew 374 px where the normal strip draws 286" — 286 x 1.3, i.e. another test's 130% scale
  leaking in, reported as a status-bar defect in a test that has nothing to do with the scale, and
  passing on the retry. All thirteen take the guard now; the pixel-only tests (`art.rs` gradients,
  `library.rs`'s art cache) still do not, because they draw no text and staying parallel is worth
  more. `scale_guard`'s own documentation now carries the trap that made this easy to get wrong:
  the lock is not reentrant, and `nav.rs` holds it through a local `lock_scale()` alias, so a test
  that never mentions `scale_guard` may already own it.

## [0.3.2] — 2026-09-12

### Changed

- **The Windows installer no longer ships Sony's firmware updater.** *device-unverified on Windows —
  compiled for `x86_64-pc-windows-gnu` and read against `ntddscsi.h`; the same twelve bytes have gone
  out from Linux for months, but never yet from Windows.*

  Every Windows installer up to 0.3.0 carried Sony's own `SoftwareUpdateTool.exe`, Sony's
  `WmFwUpdater.dll` and Microsoft's Visual C++ 2010 runtime inside itself, and launched them for the
  last step of an install. That step is one 12-byte vendor SCSI command telling the player to reboot
  into its own updater and apply the `NW_WM_FW.UPG` the installer has already staged — a command
  this project has sent directly from Linux (`SG_IO`) since v0.2.0. Windows now sends it the same
  way, through `DeviceIoControl` / `IOCTL_SCSI_PASS_THROUGH_DIRECT` on the drive's volume handle, so
  no part of Sony's software is in the download.

  **It asks for administrator at startup now.** Windows grants raw volume access to nothing less,
  and asking up front beats staging every file and then failing at the one step that matters. If it
  is refused anyway, both front ends say which step did not happen and that the payload on the
  player is intact.

- **The installer stopped offering to remove things the player needs.** `power`, `msc`, `clock` and
  `umount` were components in `cinder-home/deploy/components.conf`, which means they were checkboxes
  in the picker — and each one's own description said what clearing it cost: "there is no way to
  power the device off from the UI", "this is how files get onto the player", "the clock cannot be
  set at all", and a helper whose only job is to serve `msc`. Those are not choices. All four are
  part of every install now, 60 KB between them, and the picker holds only genuine preferences: the
  FM register helper, the charger-detail reader, the experimental GPU path, the wired volume curve
  and the sound signature. An old `cinder_components.conf` that says `CINDER_MSC=0` is simply no
  longer consulted; the device side already defaulted every one of them to on when the answer was
  absent.

- **One track row height, and a type scale.** *device-unverified — 399 host tests including the
  31-screen panel-overflow matrix pass, and every screen was re-rendered and looked at.*

  The 2026-09-06 audit counted eleven row heights, with a **track row drawn at three of them**
  (68 in the Songs tab, 62 on album/artist/playlist/Up Next lists, 56 in Folders — where a comment
  claimed its 56 was "the same 56 the Songs tab uses"), and 24 font sizes with **six treatments of
  "the name of the thing on this row"**. It left both open as design calls. They were decided on
  2026-09-12 and live in one new file, `player/cinder-ui/src/scale.rs`:

  - **A track row is 62 px everywhere** — the height four of the five lists already used, so the
    fewest screens move; a folder row grows to it (its 48 px cover thumbnail is still missing, and
    `scale.rs` says so). An album, artist or playlist row — a row standing for a *group* of tracks,
    with stacked art and a count — is 68, one number instead of 68-and-70.
  - **Four body sizes, three weights**: 22 title / 19 row label / 16 secondary / 13 caption. Forty-
    three primary row labels across thirteen screens, previously drawn at 16, 17, 18, 19 and 20,
    now name `scale::ROW`. The lock clock (76) and FM dial (86/88) stay one-offs.

  `scale.rs` also records what is deliberately **not** migrated: the 10-12 px caption tier, which
  is the largest group of call sites in the UI and grows by up to 30% on collapse — exactly the
  strings that live in fixed-width badges — and the header's right-hand slot (audit C3), which is
  an API change rather than a number. Both need the overflow matrix re-baselined against rendered
  pixels, not a green test run.

### Fixed

- **Three pieces of the installer's window could not be read.** *device-unverified — Win32 layout,
  no host test can see pixels; each one is arithmetic that can be checked by reading it.*

  All three were layout, not colour. Component descriptions were flattened into a fixed 76-px
  `STATIC`, which clips silently — no scrollbar, no ellipsis — so most of what the longer entries
  say about what a helper does (the `fm` one runs to nine lines at that width) was invisible; the
  panel is a read-only, scrolling `EDIT` now and takes whatever height the page has spare. On the
  Home page the footer line was placed at a fixed offset from the bottom and the action cards at a
  fixed offset from the top, so at the minimum window size grey body text was drawn across the
  Uninstall button's own label. And on the Done page the log control started 18 px above the
  sentence that reports how the install went, covering it.

  The minimum window size is now derived from what the Home page needs (620 × 560 logical, was
  560 × 460 — a minimum that could not show the page it was the minimum for), and the component
  rows tighten their step before they can ever be laid out underneath the description panel.

### Verified

- **USB-DAC → LDAC ran end to end on the unit.** *device-verified 2026-09-12 — owner-reported, no
  log captured.* Goal #3, the reason the project exists: USB audio in from a PC, LDAC out to
  headphones, with the 3.5 mm output still there. The transmit half was proven on 2026-08-11 and
  the socket handshake on 2026-08-25; the whole path had never been executed.
  `docs/DEVICE_CHECKLIST.md` 11.10 records it as owner-reported rather than log-backed, and says
  what a log would still be worth.

  `11.9` (the release installer, end to end) is **re-opened** by the change above: a pass recorded
  before 2026-09-12 does not cover a Windows handoff that was replaced on it.

## [0.3.0] — 2026-09-11

### Added

- **Palettes: Cinder's colours, from a text file.** *device-verified 2026-09-11 — two palettes
  loaded, a broken one skipped with its reasons logged, the choice kept across restarts; 23 host
  tests cover the parser, the readability rules, the Settings row and the pixels.*

  Settings ▸ Palette steps through Cinder's own colours and any `.palette` files in
  `cinder_palettes/` on the player's storage. A palette sets the six neutral colours for day and for
  night and, only if it needs one, an accent of its own. A light palette does — Cinder's six accents
  were tuned against near-black — and then the Accent row says the palette has chosen instead of
  offering swatches that would do nothing. The folder is read at boot and again whenever Settings
  opens, so a palette copied over USB appears without a reboot.

  A palette that would be hard to read is refused and the reason logged, rather than loaded:
  contrast floors for text and accents in both modes, set a margin under what Cinder itself
  measures, and a night background that has to stay dark. On a device with one screen and no other
  way in, an unreadable palette would leave nothing to read your way back out with.
  `cargo run -p cinder-host -- --palette FILE` runs the same check on a PC and draws every screen in
  the palette. Slate and Paper ship as examples in `player/cinder-ui/palettes/`, next to Cinder's
  own values as the template. Guide: `docs/PALETTES.md`; this is step 1 of `docs/PLAN_skins.md`.

- **Every preview screen is pinned by a pixel hash.** `player/cinder-host/golden.txt` holds one hash
  for each of the 228 previews and `cargo test` checks them, so a change that moves a single pixel
  anywhere fails until someone has looked and re-blessed (`cargo run -p cinder-host -- --bless`) —
  and the diff names exactly which screens moved. The palette work was built against it: the colour
  refactor underneath changed no pixel, and the new Settings row changed exactly the 13 previews that
  draw Settings.

- **Press POWER while the Sony logo is showing to boot to stock.** *device-verified 2026-09-11 —
  pressed during the logo, the player came up in Sony's stock UI, and the boot after it was Cinder.
  The version in v0.3.0-rc1 could not fire at all (below); the launcher suite covers nine power-key
  cases built from lines copied off the device. Still open: that a long hold to switch on never
  trips it (`docs/DEVICE_CHECKLIST.md` 11.3), so the cable escape stays until that passes too.*

  Asked for after the cable escape stranded a user who force-restarted while charging. The cable
  escape counts any USB power, so "restart while charging" meant stock on every retry, with nothing
  on the screen to say why — the price it was always known to carry.

  It cannot be "hold POWER until it boots": the launcher runs ~10 s after power-on, and past about
  eight seconds the PMIC's own forced reset takes over (docs/FLASH_NEXT.md). So the launcher asks
  the kernel whether POWER was pressed during boot. The key driver logs every press with its boot
  timestamp. The one report before the driver is ready, at about 0.4 s, is the press that switched
  the player on, so a press two seconds or more in is a second press, made on purpose — and a long
  hold to switch on is still one press, so it never counts. Press once or twice while the logo is
  up: a press in its first second or two comes before the kernel is running, and nothing records it.
  Like the cable escape it needs no filesystem, and it fails toward Cinder: no log, an unreadable
  log, or a line with no timestamp all read as "not pressed".

  **v0.3.0-rc1 shipped a version that could not fire.** It looked for a kernel line that is only
  printed in the first second of boot, so no press ever matched, and its tests passed on a log line
  that was made up rather than copied from the player. A stock boot with another cause was then
  taken as proof it worked. Found from a boot where POWER went down at 3.6 s and Cinder came up.

- **The Library's shuffle band slides away as the list scrolls, and comes back on the way up.**
  *device-verified 2026-09-11; NEW PLAYLIST going with it is device-unverified — 8 host tests cover
  the slide, the no-gap rule and the hit tests; looked at as pixels half-slid and fully hidden.*

  On Songs, Albums, Artists and Playlists the band slides up under the tab strip, tracking the
  finger, and returns the moment the list scrolls up — mid-list, not only at the top. On Playlists
  the NEW PLAYLIST row goes with it and comes back with it. The filter strip on Songs and Albums
  stays reachable at any depth, because it says what the list is showing.

  One offset, `library::band_offset`, is read by the renderer and every hit test, so a tap cannot
  land on a band that has already gone. It is clamped to the scroll position, which is what stops it
  ever opening a strip of bare background above the first row, and what brings the band back on a
  tab switch without anything having to remember to reset it. At rest the screen is pixel-identical
  to before.

### Fixed

- **A song queued over Bluetooth played one track late.** *device-verified 2026-09-11 — the queued
  song played at the boundary and the album carried on, and ◁ with a song queued still went back;
  the decision is a tested pure function and the context step is tested in cinder-ui.*

  Reported 2026-09-11: play an album, queue a song, and the next album track played first, then the
  queue. Over Bluetooth a queue edit is deliberately not issued mid-track (it cuts the end of the
  song over A2DP), so it waits for the track boundary — but by the time a boundary is visible,
  PlayerService has already chosen the next track from the old sequence, which never held the pick.
  The rebuild then led with that track. Turning shuffle off was incidental; any Bluetooth queue edit
  hit it.

  At that boundary the pick now goes first and the context track steps back behind it, so nothing
  is skipped and nothing plays twice. It fires only when an edit was genuinely still owed and the
  context moved forward by exactly one — ◁ and Up Next jumps move it otherwise, and overriding a
  track the user chose would be refusing an instruction. It also closes the documented wired race
  where the early rebuild does not reach the shell before the track ends.

- **After a guard recovery the UI could freeze, and the evidence did not survive the restart.**
  *device-unverified.*

  The 2026-09-10 incident: a seek hung inside Sony's player over Bluetooth, the guard recovered and
  put "audio stopped — restart" on the glass, and then the UI froze. Four Sony calls were still
  reachable after IPC had been declared dead, unguarded, on the render thread — the display
  backlight and touch-panel calls the power key makes, and the now-playing URI read. With Sony's IPC
  wedged, the first power press blocked forever. All four now refuse once IPC is dead; the touch
  path falls through to its sysfs node.

  The log could not say any of this, because the fault record never reached flash: it lives on
  vfat, and the held-power restart that follows a freeze discards unsynced pages. The log ended at
  `touch: seek`, and the diagnosis had to be rebuilt from `/proc/aed`, the boot reason and the
  user's description of the banner. The fault, abort and recovery paths now `fsync` what they write.

  **Not fixed: why the seek hung.** That is inside PlayerService, and the record that would say
  where was exactly what was lost. The next occurrence will be logged.

### Removed

- **Sony's files are out of the tree.** The UI images, QML and English labels extracted from Sony's
  player (`analysis/ui_assets/`, apart from our own `UI_FEATURE_MAP.md`) and the Ghidra
  decompilations of Sony libraries (`analysis/F_appmgr_home/*.c`, `analysis/G_player_ipc/player.c`,
  `analysis/G_bt_nfc/decomp_BtCommonServiceClient.txt`). The findings drawn from them stay. They
  remain in git history — with a device screenshot showing a real album cover — until that is
  rewritten: `tools/rewrite_history.sh` prepares it on a scratch mirror and never pushes, and
  `docs/HISTORY_REWRITE.md` is the decision and the order of operations. The same document has the
  commands that move the files, with their history, to a repository of their own first;
  `tools/sony_paths.txt` is the one list both read. Still in the tree and still
  Sony's: the Windows updater the installer embeds, `installer/sony-updater/`.

## [0.2.0] — 2026-09-10

### Added

- **The installer now installs, updates AND uninstalls, and has a real window.**
  *device-unverified — 46 host tests cover the state machine, the staging plan and the release
  check; the USB handoff itself is a hardware step.*

  The installer was one action wide: it installed. Updating meant running the installer again and
  answering every component question from scratch, and **uninstalling meant reading `UNINSTALL.md`
  and copying a `.UPG` by hand** — even though `cinder_home_uninstall.upg` was built, committed and
  attached to every release the whole time. It was never embedded in the one program a user runs.

  - **Update** reads `cinder_components.conf` back off the player and starts from the user's own
    answers instead of the catalogue defaults. Without that, every update silently reset a
    customised install. The round trip is a test: what one run writes, the next must read back
    unchanged.
  - **Uninstall** stages the uninstall package as `NW_WM_FW.UPG` **and nothing else** — staging the
    binaries beside it would leave the player holding a fresh copy of everything it just removed.
  - **State detection with no device-side cooperation.** The storage root a Walkman exposes over
    USB *is* the device's `/contents`, so `install_cinderhome.sh`'s own append-only log is a plain
    file on the mounted drive. The installer reduces it to the **last** session and distinguishes
    installed / removed / *reverted by the device's sanity gate* / never finished. A reverted
    install is reported as the failure it is rather than as a tick, and Update is only offered
    where there is something to update.
  - **A Win32 GUI**, and no new dependencies: `[dependencies]` is still empty. This is the one
    artefact an end user runs, and a toolkit would have been the largest thing in the project by an
    order of magnitude in order to carry six buttons and a log pane. Double-clicking the `.exe`
    opens the window; running the same binary from a terminal gives the text interface, which is
    what still works over RDP, on Linux and in a script. `GetConsoleProcessList` tells those apart.
  - **`--clean`** removes the payload files a previous install left in the drive root. The device's
    installer has printed *"safe to delete once cinder-home is confirmed"* since the beginning and
    nothing ever deleted them, so they accumulated a few MB per install in the root of the user's
    music drive. `cinder_components.conf` is deliberately excluded — sweeping up the record of the
    user's choices would turn "free up space" into "quietly reset the next update", and that
    exclusion is a test.
  - **`--check`** asks GitHub whether a newer release exists. It is the only part of the program
    that touches the network, it runs only when asked, and it changes nothing — the payload is
    embedded, so an install on a machine that has never been online is a completely ordinary
    install. Windows uses WinINet; elsewhere `curl`/`wget`. Version comparison is numeric, because
    string ordering puts `v0.10.0` before `v0.9.0` and would hide exactly the release a user wants.
  - Every file is **written and read back** before anything is triggered. A short write to a FAT32
    volume otherwise becomes a truncated `.UPG` that the updater runs anyway, surfacing on the
    player rather than on the PC where it could still be fixed.

### Fixed

- **Uninstalling left Sony's audio HAL patched and two setuid-root helpers on the device.**
  *device-unverified — the packaged payload was verified by unpacking the rebuilt `.UPG`.*

  `uninstall_cinderhome.sh` removed eight of the eleven files an install places, and never undid
  the one part of an install that does **not** live under `/system/vendor/unknown321/bin`: the
  three-byte patch to `libaudiohal-adleralsa.so` behind the "sound signature" option. A device the
  user believed was back to stock kept a modified audio HAL and a raised CPU floor, with nothing
  left on it to explain why or undo it.

  The uninstaller now calls `cinder-signature.sh revert` while that helper is still present — it
  restores the pristine `.stock` snapshot and refuses unless its checksum is the known-stock one,
  so it cannot make things worse — and then removes `cinder-battery`, `cinder-voltable` and
  `cinder-signature.sh` along with the rest. `cinder-battery` and `cinder-voltable` are both
  setuid-root, which the script's own comment already forbade outliving the app. The revert is
  best-effort and runs *after* the brick-critical `.appcfg` restore has succeeded, so a failed
  audio revert cannot turn a working uninstall into an aborted one.

- **The release integrity check could not see the two files most likely to be stale.**
  `tools/release.sh`'s byte-for-byte rebuild ran `cinder-home/build.sh stable` and nothing else —
  and `build.sh` does not pack the `.UPG`s, it ends by *printing* "next: pack_upg.sh". So the guard
  written specifically to stop a stale payload shipping rebuilt the binaries beside the packages
  and never the packages themselves. A `.UPG` only changes when a deploy script changes, which
  makes it the one artefact nobody thinks to rebuild — exactly the failure below. `release.sh` now
  repacks both channels' packages inside the comparison. (Packing is byte-reproducible, verified,
  so this does not make every release report a spurious change.)

- **Three shipped binaries were outside the payload manifest.** `cinder-fm`, `cinder-voltable` and
  `cinder-battery` are all marked `required` by the installer's `build.rs` and embedded in every
  installer; two of them are installed setuid-root. None appeared in `PAYLOAD_FILES` in
  `tools/release.sh` or in the matching list in `ci.yml`, so `PAYLOAD.sha256` never covered them
  and a stale or edited copy of any of the three passed verification and shipped. Both lists now
  carry every file the installer embeds.

- **The FM tuner fix was in the deploy script but not in the shipped package.** The
  `cinder-fm` launcher block added to `install_cinderhome.sh` was never packed into
  `cinder_home_install.upg`, so it reached devices flashed from a checkout and nobody installing
  from a release. Both channels repacked; the previously committed package contains zero
  occurrences of the new block and the rebuilt one contains it. A `.UPG` only changes when a deploy
  script changes, which is exactly the case that had been missed.

- **`cinder_uninstall.upg` is a filename that exists nowhere.** `RECOVERY.md` and `UNINSTALL.md`
  both told the reader to flash it; the real name is `cinder_home_uninstall.upg`, and
  `tools/flash.sh uninstall` is the shortcut. `UNINSTALL.md` also carried an unresolved note asking
  the reader to work out which of the two names was correct. Both fixed, and `UNINSTALL.md` now
  leads with the installer instead of an adb ritual.


- **UI and consistency audit — nine defects fixed, one gate gap closed.** *device-unverified — all
  nine are pure UI, host-tested; the audit lists three worth a glance on the next session.*

  Every screen read as code and looked at as pixels. Write-up:
  [`docs/AUDIT_2026-09-06_ui.md`](docs/AUDIT_2026-09-06_ui.md).

  - **Folders reserved the Now Playing bar's 64 px and drew nothing in them** — the same defect
    reported against Up Next on 2026-09-05, on the screen next door. The rule is a test now.
  - **The Menu drew a back chevron that ignored every tap.**
  - **Back out of the folder tree landed on the one-row storage-root list** that entering the tree
    deliberately skips, and needed a second Back to leave.
  - **Both playlist pickers registered a scrollbar drag, drew no scrollbar, and scaled the drag
    against a window 24 px shorter than their own** — so dragging to the bottom of the invisible
    strip stopped short of the end of the list.
  - **The Pairing screen said NFC tap-to-pair "IS NOT WIRED YET"**; it has worked since
    2026-08-17, and the Bluetooth screen advertises it. Two screens, opposite claims.
  - **BT Receiver shipped a toggle that could not be moved** and an unreachable "on" layout. The
    feature is still unwired — the screen now says so instead.
  - **No Library tab had an empty state**, which is what a failed database open actually produces;
    and a filter matching nothing looked identical to a broken library.
  - A magic `91` where `chrome::HEADER_BOTTOM` was meant.

  `BtCodec`, `Device` and `VizSet` had never been rendered by any panel-overflow gate — 3 of 31
  screens, on a canvas that clips silently. All three are in the matrix now and all three pass.

  Reported and deliberately left open, as design decisions rather than audit edits: eleven row
  heights (a track row is drawn at three of them), 24 font sizes with no type scale, seven
  treatments of the header's right-hand slot, and three different scrolling experiences. Also that
  the two committed preview-screenshot directories are stale, divergent and 26 MB.

- **Queue and playback audit — twelve defects, all fixed.** *device-unverified — host tests and the
  off-device harness; see the audit's verification table for what to look for on the next session.*

  A full read of everything between "the user asks for a song" and "PlayerService is holding a
  sequence". Write-up: [`docs/AUDIT_2026-09-06_queue_playback.md`](docs/AUDIT_2026-09-06_queue_playback.md).

  - **Right-swiping a track on the album page queued it and never told the shell.** The arm called
    a wrapper that discarded the returned `Action::QueueChanged`, so the toast and the Up Next row
    appeared and no flush was ever scheduled — the track played wherever the previous sequence
    said. The mirror gesture (left = Play Next) always worked, which is what hid it.
  - **Up Next named the previous song for the whole of a swipe-queued one.** A pick leaves the
    queue when it starts and must not move the context index, so nothing held it and the screen
    asked the context what was playing. It now has its own NOW PLAYING row, and it survives a
    reboot (`pick=` in the resume file) instead of resuming the track it interrupted.
  - **Pressing SHUFFLE on a paused player started playback.** The not-playing branch flushed
    immediately, and a flush ends in `ChangePlayState(Play)`.
  - **Shuffle-off did nothing after a Library "Shuffle …" band** — the icon went dark while the
    sequence stayed permuted. Four of the six shuffle entry points never recorded the order to
    restore.
  - **…and those bands ignored the Hi-Res filter** while their caption named it. On the reference
    library that is the difference between 1 track and 3,463.
  - **Repeat-all looped a truncated sequence** after any queue edit (it replayed the shim's last
    URI list, which a flush leaves as `[current] + queue + tail`), and **fired on a pause inside
    the last 1.5 s of any track**, restarting a twelve-track album from track 1.
  - A queued copy of the *currently playing* track could never be consumed, so it replayed for
    ever and left a phantom Up Next row; tapping a queue row silently emptied the queue and with it
    the "you have a queue" prompt; a queue edit made before the first ▶ after a boot was dropped; a
    stale pending flush fired a needless ~400 ms re-issue near the end of the first track after
    "clear queue"; the Menu's Up Next row read "Queue empty" over a full album; the 512-track cap
    was applied silently on the flush path; and MIX dealt the identical "random" order after every
    boot.

  Gates: 347 `cinder-ui` tests (up from 342), 88 `cinder-ffi`, and 30 harness scenarios (up from
  27). The end-of-queue half of the now-playing poll had been unreachable from any scenario — the
  generated stub for `cinder_audio_position` never filled its out-parameters — so it is hand-written
  in the harness now, and both new repeat-all scenarios fail on the code before this change.

- **USB mass-storage mode refused to start once anything had been played.** *device-verified —
  entered and exited cleanly on the first try after the fix.*

  Sony's `MediaStoreService` keeps the track file open under `/contents` after playback stops, and
  one open fd there is all it takes for the unmount to fail `EBUSY`. Measured with every PCM
  `closed` and the codec in standby: `FD 314 MediaStoreServi -> /contents/MUSIC/.../05 - ….flac`,
  held indefinitely. The mode bounced straight back with
  `/contents will not unmount cleanly (errno=16)`.

  The handover needs three steps and USB-MSC only did two: `set_transport(false)` and
  `cinder_audio_release_sequence()`, but **not `cinder_audio_close_player()`**. Releasing our own
  handles is not the same as releasing the service-side player. Both sibling handovers already did
  all three *and cross-referenced this one as if it did too* — usb-dac: *"same lesson as USB-MSC,
  one layer down"*; fm: *"the same thing the USB-MSC handover does for the same reason"*. That was
  simply not true; this path was the one place the third step was missing. Exit now re-inits the
  controller unconditionally, so a failed remount cannot also cost audio.

- **Every scrobble was timestamped an hour out** (or by whatever the local UTC offset is).
  *device-verified.*

  The log declared `#TZ/UTC`, which the AS/1.1 spec defines as *"the device knows what timezone it
  is in and has already converted"*. This device cannot: there is no timezone setting anywhere in
  Cinder, and `clockset::epoch_from_fields` builds the epoch as `days_from_civil(y,m,d)*86400 +
  h*3600 + …` — it takes the wall-clock time typed on the Clock Set screen and treats it **as if it
  were UTC**. Measured: the device reports `Sun Sep 6 19:11:38 UTC` when true UTC is `18:12:36` —
  **+59 minutes**, exactly the BST offset — so scrobbles landed an hour in the future.

  Now `#TZ/UNKNOWN`, the spec's *"knows the time but not the zone; the PC-side uploader adjusts"*,
  which is what `unknown321/scrobbler` declares for this same hardware. Only affects logs written
  from empty — the header is written once, when the file has zero length — so upload and clear the
  existing `.scrobbler.log` to get the corrected one.

- **`Scrobbler::set_track` now ignores a no-op re-set of the identical track**, which its own
  comment already claimed. The guard lived only in `cinder_render_tick`; that worked, but it made a
  property of the type depend on every caller remembering it, and the cost of forgetting is a
  duplicate scrobble — a re-set restarts the play clock and clears `logged`, so a track over ~8
  minutes has room to cross the threshold twice.

### Added

- **`/contents/cinder_no_scrobble`** stands Cinder's built-in scrobbler down.

  This device can have **two** scrobblers. `unknown321/scrobbler` installs as a boot service
  (`/init.scrobbler.rc`, imported by `/init.rc`) and writes `/data/mnt/internal/.scrobbler.log` —
  the same file as `/contents/.scrobbler.log`, the same volume by another mount path. With both
  alive one play is written twice and the upload produces duplicates. Confirmed on device
  2026-09-06: pid 291 running alongside us, both paths identical in size and mtime.

  **The better fix is their uninstaller**, which removes a whole process and its wakeups rather
  than just silencing ours: `nw-a50.uninstaller.tar.gz` from
  `github.com/unknown321/scrobbler/releases` (v1.0.6.4). Its script was extracted with `upgtool`
  and read before recommending it — `rm -f /system/vendor/unknown321//bin/scrobbler`, delete the
  `import init.scrobbler.rc` line, delete that rc file. No `rm -rf` of the shared vendor directory
  (which also holds `cinder-home`, the setuid helpers and the launcher), and Cinder has no init.rc
  hook to lose: appmgr launches it (`hagodaemon appmgrservice sub_sm` → `cinderhome-launch.sh`),
  not init. So it cannot remove or break Cinder.

  This flag remains for anyone who would rather keep their existing scrobbler: ours cannot simply
  win — theirs is in the boot image and stopping it needs root (`ctl.stop` is refused for uid
  system, the same refusal the USB-MSC path documents) — so this disables the half that is cheap
  to disable.

### Changed

- **Stage-1 early suspend during jack playback: measured, and it does NOT reach deep idle.**
  The `/contents/cinder_suspend_playing` flag stays, off by default, with its rationale corrected.

  Two off-cable runs, same boot, same 60 s threshold, ~3 minutes each:

  | run | state | `dpidle_cnt` |
  |---|---|---:|
  | A | screen off, nothing playing | 0 → **22,184** |
  | B | screen off, playing the jack | 0 → **0** |

  `by_vtg` opens exactly as designed and a **clock** condition takes over as the blocker: the audio
  path holds a clock up for the whole track, and no amount of early suspend changes that. The
  premise the flag was built on — *"usually it is just the DAC that needs to be powered"* — is not
  true of this SoC.

  It did prove one thing: **early suspend during playback is safe off-cable.** 205 s of it while
  playing down the jack and the music never stopped, confirming `RE_early_suspend.md`'s on-cable
  finding on battery too. The flag is kept only for the question it can still answer — the chain
  also runs the mtkfb, emifreq, cpufreq and hotplug handlers, and whether those are worth anything
  during playback needs a battery A/B rather than a counter read.


### Added

- **Opt-in: stage-1 early suspend may now also fire while music plays down the 3.5 mm jack**
  (`/contents/cinder_suspend_playing`). **Off by default; unverified as a battery number.**

  The `!audible` term in the suspend gate was more conservative than this project's own evidence.
  `analysis/RE_early_suspend.md` already ran the whole early-suspend chain during playback and
  measured `pcm4p/sub0` at `RUNNING` before, DURING and after — Sony's driver is playback-aware and
  leaves an open stream alone. Handler 1 of the 16 *is* the codec (`cxd3778gf_i2c_early_suspend`),
  and the chip still answers on I2C afterwards.

  That matters because deep idle on this SoC is gated behind early suspend (`dpidle_handler` ->
  `mt_cpufreq_earlysuspend_status_get`, reported as the misleadingly-named `by_vtg`). Measured on
  device with the screen off and nothing playing: `by_vtg=54871` with **every other block counter at
  zero** — the early-suspend flag is the only thing between this device and deep idle. Screen-off
  while listening is one of the two ways the player is actually used, and it was the one state that
  could never deep-idle.

  **Jack only, never Bluetooth.** Handler 0 of the chain is `wmt_dev_early_suspend` (the WCN combo
  chip), and on A2DP the CPU is feeding a stream the sink buffers ~200 ms of. That is a separate
  experiment with a separate failure mode and this flag does not open it.

  **Suspend-to-RAM is not at risk.** A wakelock blocks autosleep, not early suspend, and an open PCM
  stream means the audio driver holds one — which is exactly why Wampy must take an explicit
  `wampy_fm_lock` for FM (an analogue passthrough that opens no stream) and needs nothing for file
  playback. The platform's own lock is the interlock: stage 1 runs, stage 2 cannot complete while
  audio is open.

  Still off by default because all of the above is read from evidence rather than measured as a
  battery number, and the failure mode is "the music stops". Verification must be **off-cable**
  (on a cable, USB0 blocks deep idle regardless): `dpidle_cnt` must climb *and* the music must still
  be playing.


### Fixed

- **Up Next drew a black bar across the bottom of the screen.** *reported by the user
  2026-09-05; host-verified through the render preview, device-unverified.*

  `up_next::LIST_BOTTOM` is derived from `chrome::NP_BAR_H`, so the screen has always reserved
  the bottom 64 px for the Now Playing return bar — it just never drew one, because `UpNext` was
  missing from `App::shows_np_bar`. The reserved space rendered as bare background.

  Up Next is now on that list, so it gets the same bar every other browsing screen has: play/pause
  in the left zone without leaving the queue, and tap-anywhere-else to return to Now Playing.

  **Expanding the list to full height would have been the wrong repair.** The scrollbar Up Next
  draws is `library::scrollbar`, and `sbar_begin` measures the thumb's travel against the
  *library's* bottom — the comment on `up_next::LIST_BOTTOM` exists precisely to stop those two
  drifting apart. Reclaiming the 64 px would have silently mis-scaled the scrollbar thumb on the
  one screen where the scrollbar is also a drag target.


- **Playback stopped at the end of an album instead of playing what was queued.** *reported by the
  user 2026-09-05; fix is device-unverified — needs a queue added on the last track of an album.*

  A queue edit is deliberately not sent to PlayerService at gesture time: replacing its sequence
  costs a measured 360-450 ms pause/seek/play cycle, so the edit is held and applied either 2.5 s
  before the end of the current track, or at the next track boundary. Over Bluetooth the early path
  is skipped on purpose — a mid-stream rebuild disrupts what the sink has buffered, reported
  2026-08-19 as tracks being "cut off at the end" with a pop — and the code justified that with:
  *"The boundary flush in the track-change handler already covers this case for free."*

  That is true of every track which HAS a boundary after it. **The last track of the sequence does
  not.** No new track ever starts, so the track-change handler never runs, `queue_pending` is never
  consumed, and PlayerService runs off the end of the list it was given. Down the jack the early
  rebuild hides the defect; over Bluetooth nothing fires at all and the music simply stops.

  The early rebuild is now also allowed on Bluetooth **when the current track is the last of the
  issued sequence**, because there the trade inverts: everywhere else it is a brief A2DP disruption
  against the first queued track handing over a fraction later, and skipping is right; here it is a
  brief disruption against the music stopping, and a glitch beats silence. Detected by comparing
  the playing track against the last entry of `pending_play`, which is the sequence as handed to
  the shell and is never rewritten as playback advances.

### Changed

- **The N+1 query defect is fixed at all five call sites, not one.** *device-verified (boot path);
  device-unverified (queue and context taps).* `player/cinder-db` gains `tracks_by_object_ids`
  beside `tracks_by_filenames`; `PlayQueueAt`, `PlayContextAt` and the boot resume now use it.

  `PlayContextAt` is the one that matters most: it resolved one id at a time **on the render thread
  while holding the renderer mutex**, over a list that is the entire library after "Shuffle all
  songs" — the exact configuration behind the 2026-08-18 "toggling shuffle can crash the device"
  report, which was fixed in `play_order_uris` and left standing here. Its start-index walk is
  unchanged: it still iterates `ids` in order and still counts survivors as it goes, because a
  dropped row must slide the tapped index.

  The boot resume also claimed "ONE pass per list" in a comment while running a scan per id. It is
  bounded in practice (this device restores 17 rows) but the saved context is whatever was playing,
  and after shuffle-all that is the whole library, on the boot path. Both lists now resolve from
  one scan.

- **Battery: three small, cheap wins from the audit.** *device-verified (boot clean, 3.44 voluntary
  ctxt/s with the panel dark, against the audit's predicted ~3/s).*

  - **The dark audio pump backs off 250 ms to 500 ms** (B7). The only things riding it are the
    position callback (~1/s) and the track boundary, both consumed by 1 Hz housekeeping, so 250 ms
    was four times finer than anything downstream can observe — and the panel is dark, so nothing
    displays position. Halves the pump's contribution, 4/s to 2/s. Deliberately not 1000 ms: that
    would put the pump on the same period as the housekeeping tick, where they can alias.
  - **The per-frame BT-volume-walk guard is paid only when a walk is in flight** (B8). The tick
    costs one integer test, as its comment says; the `run_guarded` around it costs 4-5 syscalls
    (alarm capture, a 64-entry table scan, `sigsetjmp` with `savemask=1` — an `rt_sigprocmask` —
    and a fresh alarm), 60 times a second with the panel lit, to reach a test that returns. The
    guard still wraps every call that actually walks, which is where a Sony IPC can hang.
  - **A decoded cover only forces a repaint on a screen that can show artwork** (B11). The
    art-cache builder set `dirty` unconditionally: ~340 forced full-screen rasters on a first boot,
    spread over the ~2.7 minutes it runs, most of them repainting a byte-identical Settings or
    Bluetooth screen. `App::shows_album_art()` lists the art-bearing screens positively; getting
    that list wrong is cheap in the safe direction, because the renderer forces a full repaint
    every 5 s regardless.


- **The boot dead time is gone: ~4.6 s to ~0.9 s.** *device-verified.*

  The ~5 s after boot in which the device shows a Cinder screen and answers nothing has been open
  for the whole of this project's life, and every previous attempt aimed at the wrong thing. It was
  blamed on the library build and attacked by moving that build to a thread (reverted, it starved
  the render thread), then on the compiler profile (worth ~5% here), then on SQLite. It was none of
  them. Device instrumentation put **3,802 ms of a 4,570 ms `cinder_db_open` inside
  `refresh_playlists`** — 83% of the whole thing, in a function whose enclosing block a code
  comment described as "all moves and assignments".

  `user_playlist_rows` resolved every entry of every playlist with `track_by_filename`, which runs
  a full `object_body` scan per call: cost is (entries x library size), unbounded in both. This is
  audit B3's site `lib.rs:2166` — which the audit correctly called "the one to fix first" and
  estimated at ~315 ms, not knowing it ran on every boot. `cinder-db` gains
  `tracks_by_filenames`, one scan indexed by basename, and both filename call sites use it.

  | | before | after |
  |---|---:|---:|
  | `refresh_playlists` | 3,802 ms | **133 ms** (28.6x) |
  | `cinder_db_open` | 4,570 ms | **895 ms** (5.1x) |
  | boot window | ~4.6 s | **~0.9 s** |

  The resolver reproduces `track_by_filename`'s three-tier matching exactly — exact, then suffix
  either way round, then first-candidate — against the same candidate set in the same `object_id`
  order, because a playlist row pointing at the *wrong* song is far worse than a slow boot.
  `batch_filename_resolution_matches_single` pins that equivalence over the ambiguous-basename
  case, and it earned its keep immediately: the first implementation indexed `Track.filename` (the
  full path `query_tracks` reconstructs) rather than the bare basename the `ob.filename` column
  actually holds, and resolved nothing at all.

  `build_library` itself is only ~420 ms of the window, and `cinder-home` now logs a one-line
  breakdown of both it and `cinder_db_open` on every boot, so the next person to ask where the
  time goes gets an answer instead of a guess.


- **The Rust half of the player is compiled for speed, not size** (`player/Cargo.toml`).
  `opt-level` was `"z"` from the first commit, with no rationale recorded anywhere in the tree, on
  a device whose constraint is battery rather than flash. It is now `2`. *device-verified.*

  Found by the audit in PR #9, and the headline reproduced exactly on host — 2.0-3.2x across every
  rendering and sorting bench. **On the device it is about 1.1x, not 2-3x**, measured by flashing
  both builds from identical source and reading the windowed raster sampler: `frames 1..300`
  (the only window that follows a fixed boot sequence, so the only comparable one) goes 6.93 ms at
  `"z"` to 6.14 and 6.32 ms across two `2` builds, and the library build goes 4.77 s to ~4.54 s.
  Two `2` builds three percent apart put the noise floor at about +-3%, which a 10% gap clears but
  not by much. **The host bench overstates this device's gain by roughly 2x** — probably because the
  1.5 MB canvas sits in the host's cache and nowhere near the A7's, so a good share of every device
  frame is DRAM bandwidth that no codegen flag can touch. That last part is inference; only the
  direction is measured.

  Two of the audit's numbers did not survive the device. **The size cost is +16.9%, not +4.6%** —
  the audit measured `libcinder_ffi.a`, a static archive that does not ship; the linked, stripped
  ARM binary goes 3,661,868 -> 4,280,388 bytes (+604 KB), which is still nothing against 490 MB
  free on `/system`. And **the boot dead time is not a codegen problem**: the ~4.5 s library build
  moves about 5%, because that path is bundled SQLite, which is branch-heavy rather than loop-heavy
  and is not what `"z"` punished.

- **Hardware volume no longer forks a shell.** `volume_write_now` and `read_volume_hw` ran
  `amixer` through `system()`/`popen()` — two fork+execs per step, up to eight times a second while
  the volume rocker auto-repeats, on the one core the render thread also needs. They now use
  `cinder_codec_set_master_volume` / `..._get_master_volume`, a single ALSA control ioctl that was
  already written, already in the shipped binary and already declared in a header `main.cpp`
  includes — it had simply never been called (audit B4). *device-unverified — needs a volume-key
  press on hardware.*

  Only when the configured mixer is exactly the one the shim drives (card 0, control
  `master volume`). `/contents/cinder_volume.conf` can point the backend elsewhere, and that
  escape hatch keeps the fork; so does any ioctl failure, so this can make volume faster but never
  absent.

- **The gradient cache evicts instead of emptying itself** (`player/cinder-ui/src/art.rs`, audit
  B9). On overflow it called `clear()`, discarding the entries for the ~14 rows *currently on
  screen* along with everything else, so the next frame re-baked all of them — recurring every 64
  distinct album names while scrolling. Entries now carry a last-used tick and the oldest half is
  dropped, which keeps the visible set by construction. The 64-entry cap is unchanged.

### Fixed

- **The raster sampler was measuring the boot, not the UI, and never switched off** (audit B10).
  It reported a single cumulative mean at frame 300; on device those 300 frames span first paint
  (~1.2 s) to about 14.7 s, which is the near-empty boot screen with the render thread starved by
  the synchronous library build. It read 6.21 ms before the compiler-profile change and 6.23 ms
  after — a null result convincing enough to nearly retire the change, and in fact two samples of
  the wrong thing. It now reports each 300-frame window on its own and keeps sampling into real
  use, and it stops completely after 30,000 frames instead of leaving two clock reads and two
  atomic RMWs on the per-frame path for the life of the process.


- **Investigated, then REVERTED: telling the kernel the device went idle.** *(the change is not
  shipped — it wedged the device off-cable; kept here because the RE is worth having and the
  failure is worth not repeating)*
  Turning the screen off wrote the backlight brightness node and called Sony's
  `display_backlight(0)`. Neither touches the kernel PM core. The MTK early-suspend chain — which
  every driver on this SoC registers its low-power handler with — is started only by a write to
  `/sys/power/state`, and nothing on this system was writing it. Result: **the SoC had entered deep
  idle exactly zero times in every boot ever sampled.**

  The blocker was one byte. `dpidle_handler` gates on `mt_cpufreq_earlysuspend_status_get()`, which
  returns `mt_cpufreq_earlysuspend_allow_deepidle_control_vproc` — and the block counter is
  reported as `by_vtg`, which reads like a voltage problem and is nothing of the kind. That name
  cost an hour before the kernel symbol table settled it.

  Cinder was wired to write `mem` on screen blank and `on` on wake. **It does not ship.** Four
  on-cable tests were clean — the chain ran, the panel powered down and came back with a full LCM
  re-init every time. Off-cable it suspended the device to RAM, and **neither the Power key nor
  plugging USB in would wake it.** Forced reboot, which also zeroed the counters the test existed
  to read.

  The chain does not stop at early suspend: it ends with `pm_autosleep_set_state(3)`, the real
  suspend path. On the cable USB holds a wakeup source so it never completes, which is why every
  on-cable run looked like proof. Off-cable and idle, nothing holds one.

  The bad inference is worth naming: Sony's codec driver takes a `CXD3778GF` wakeup source during
  playback, that was measured and is true, and it was used as the safety argument. It protects the
  *playing* case and says nothing about the *idle* case — which is the only case the wiring ever ran
  in. A measurement that is true and irrelevant is more dangerous than one that is simply wrong.

  What survives: the RE (`analysis/RE_early_suspend.md`), and the knowledge that on the cable one
  clock blocks deep idle — `/proc/clkmgr/clk_test` names it `MT_CG_PERI_USB0`, the only clock
  currently on that sits inside the deep-idle condition mask. `main.cpp` carries a do-not-rebuild
  note where the helper was.

- **The DAC and headphone amplifier never went to sleep.** *(mechanism device-verified 2026-09-03;
  the cinder-home wiring is device-unverified — installing it needs a reboot)*
  With the screen off, Bluetooth off, **nothing in the headphone jack** and no PCM substream open
  anywhere, the CXD3778GF was fully awake: blocks enabled, three clock-enable registers non-zero,
  the oscillator running, everything out of reset, the charge pump control bits set and the S-Master
  single-ended path selected. That is the headphone amp powered to drive an empty jack, for as long
  as the device is switched on.

  Sony's driver implements standby properly — writing the control drops the chip so far that regmon
  cannot read a single register over I2C, which is the measurement that matters (a control reporting
  "on" is a flag; `DEVICE_ID=UNREADABLE` is the chip actually powered down). The audio path also
  *clears* standby by itself when a PCM opens. What nothing does is put it back, and the kernel
  early-suspend hook the driver registers never fires because nothing on this system drives that
  chain. So the codec woke for the first sound after boot and stayed awake.

  cinder-home now puts it into standby after 30 s of screen-off and not-playing, and takes it out on
  the way back. This cannot break playback: opening a PCM wakes the codec with no help from
  userspace — verified by putting it to sleep, playing a second of silence, and finding every
  register restored. The 30 s grace stops a pause between tracks cycling the amp.

  Two ioctls on `/dev/snd/controlC0`, no libasound: the binary that would gain the dependency is the
  Home app, and a Home app that will not start is a device recovered by hand. No setuid helper —
  that node is owned by `system` and cinder-home runs as uid 100, which *is* `system` here. The
  control is addressed by name rather than numid, since numid is an artefact of driver registration
  order.

  **This is not the SoC deep-idle block, and the two were explicitly not conflated.** Tested: with
  the codec held in standby for 30 s, `dpidle_cnt` stayed at 0 and `dpidle_block_cnt[by_vtg]` kept
  climbing at an identical ~240/s. Separate problem, still open.

  The power saved is **not measured and cannot be here** — this unit has no `current_now`, only
  `voltage_now`, and a USB cable pins the gauge at Full, so idle draw has to be measured cable-out.
  The case rests on what the registers say is powered.

  Surveyed the other chips at the same time. The **FM tuner is already powered down** (`POWERCFG`
  ENABLE bit clear) and the green LED at full is the charge indicator — neither is a fault. The
  **MTK audio front-end** reads `AFE_DAC_CON0 = 1` (AFE_ON) with no PCM open, which has the same
  shape as the codec finding; left alone rather than guessed at, because its bit meanings are not
  established and guessing at a power register is how devices break. Full detail:
  `analysis/RE_codec_power.md`.

- **A USB cable could delete the microSD library, and did.** *(device-verified 2026-09-03)*
  A third of the reference device's music was missing from the player: 121 album rows in
  `MTPDB.dat` with no tracks behind them, including every album on the card. The internal index was
  perfect — 2326 files in `/contents/MUSIC`, 2326 rows, zero difference in either direction — so
  the fault was entirely on the removable side.

  Sony's storage manager exports removable storage to the PC on **any** USB connection, a charger
  included. Internal storage is exempt, which is why `/contents` and adb survive a cable; the card
  is not, and gets unmounted and handed to the mass-storage gadget as `lun1`. If the media scanner
  is partway through indexing the card at that moment, the partial index is discarded wholesale.
  The evidence was still on the device: `/db/MTPDB.dat.scanning2` held the scanner's checkpoint,
  frozen at `Burial - Untrue/04 - Ghost Hardware.flac`, and a backup DB taken earlier that day had
  **637** external rows where the live one had none. A *completed* index does survive the unmount,
  so this only bites while a scan is in flight — which is exactly the state a new card, or a card
  that has just gained music, is in. Every reconnect restarts the scan from zero.

  Cinder now clears Sony's `AutoExportAsMsc` setting at startup, which stops the export
  transaction being raised at all, so both storages stay mounted across a cable. Nothing is lost:
  deliberate USB transfer still works, because Settings ▸ USB mode goes through init
  (`sys.sony.config`) and never touches StorageMgr. What goes away is the *automatic* handover.
  Cinder re-applies the setting at every startup, and that re-apply is what makes the fix stick.
  The service does write it to NVP (`FNC_MSC_AUTOEXPORT`) and read it back at boot — the round trip
  is right there in the disassembly — but measured after a reboot it was back ON, so it cannot be
  relied on. (That reboot was a kernel panic rather than a clean shutdown, so the clean case is
  unverified rather than disproved; the re-apply covers both, plus a factory reset.)

  Verified on hardware with the cable connected: `Mount(External0) -> 0`,
  `/dev/block/mmcblk1p1` mounted at `/contents_ext`, `lun1 = (empty)`, and hagodaemon reporting
  `status[Mounted]` with adb still up — a combination that was previously unreachable, because the
  card and the PC could not both hold the device at once. Sony's own log states the fix directly:
  `transact ApiId: [Export] to storage: [External0] is disabled`, a line that previously named only
  `[Internal]`.

  Two candidate causes were ruled out with measurements rather than argument. The
  `Not exFAT or failed to access device` line in the log is informational — the card is FAT32 and
  the vfat path works. And `/db`, which had never been measured, has **89 MB free** against a
  5.5 MB database that grows ~1.6 KB per track; `images` stores references into the source FLACs,
  not blobs, so album art costs it nothing. Space was never the constraint, and could not be:
  a full disk cannot retroactively *delete* rows a backup proves existed.

### Added

- `cinder-probe --codec` — reports whether the DAC is asleep and dumps the codec's own power
  registers alongside the control, so the answer comes from the chip rather than from a flag.
  `sleep`/`wake` drive standby; bare invocation is read-only.
- `analysis/RE_codec_power.md` — the codec power finding, and the idle-state survey of the other
  four chips `regmon` exposes.
- `analysis/RE_early_suspend.md` — the kernel disassembly showing that the SoC has never entered
  deep idle under Cinder, why (`by_vtg` is the early-suspend flag, not a voltage check), the
  hardware results, and two corrections to earlier claims made in that same document. Includes how
  the kernel was extracted from the stock `.UPG` offline, since `/dev/kmem` panics this device.
- `cinder-probe --storage` — reads Sony's auto-export setting, and can turn it off/on or mount the
  microSD on demand. Bare invocation is read-only. Also prints `/proc/mounts` and the gadget LUN
  state together, because the card's absence from the mount table only makes sense next to the LUN
  that is holding the block device.
- `analysis/RE_storagemgr.md` — the disassembly behind the above, and the client ABI.
- `analysis/RE_kernel_power.md` and `analysis/kernel/` — the SoC power framework read out of the
  stock kernel image. The SPM wake-source mask (`spm_sleep_wakesrc = 0x01204564`) with the kernel's
  own bit names, MTK's per-scenario golden register settings for `idle`/`dpidle`/`audio_playback`,
  the codec's 210 named registers and the PMIC's 425, and an extractor script that regenerates all
  of it from `vmlinux.bin`. Also documents Sony's `/sys/devices/platform/icx_pm_helper/`, which
  records the wake source and timing of the last suspend and is the post-mortem the failed
  experiment did not have.

  **This corrects the reverted entry above.** That entry says neither the Power key nor USB would
  wake the device, and concluded there was no wake source. The tables say `KP` is genuinely not
  armed, but `EINT` is, the PMIC is EINT 150, and the PMIC power-key interrupt is enabled
  (`INT_CON0 = 0x0420`) — so a wake path existed. The likely failure is in the **resume** path
  instead. Nothing was re-tested: the device has still never completed a suspend/resume
  (`resume_count = 0`), and it will not be retried unattended.
- **Tone-control tables, wired for the first time.** *(device-verified 2026-09-04)*
  Sony loads a `tc_*.tbl` into `/proc/icx_audio_cxd3778gf_data/tct` at every boot and nothing in
  Cinder had ever touched it — it is the other half of what Walkman One sells as a "sound
  signature", and only the volume half was implemented. `cinder-voltable` gained `tone-stock`,
  `tone-w1` and `tone-wm1a`. Separate keys from the volume ones on purpose: applying a volume curve
  must not silently also change tone. Same whitelist-key pattern as before, so a caller still
  cannot name a path (verified: `cinder-voltable ../../etc/passwd` → exit 2).
- `cinder-probe --volcurve [step] [force]` — measures the output volume table by sweeping the
  volume and reading the analogue attenuator (`PHV_L`/`PHV_R`) back at each step. That *is* the
  curve, measured silently with nothing playing, so table comparisons no longer need an ear or a
  recording rig. Restores the original volume, and refuses to sweep with something in the jack
  unless forced.
- `cinder-probe --gain [high|normal] [force]`, and `cinder_codec_get/set_gain_mode`,
  `get/set_playback_latency`, `get_jack_se`, `get/set_master_volume` in the codec shim — the
  S-Master output-gain mode Sony ships disabled. Interlocked: raising gain is refused while
  anything is in the headphone jack, because the failure mode is somebody putting headphones on at
  their usual volume. `normal` is never interlocked — it can only make things quieter.
- `analysis/RE_volume_tables.md` — **a negative result, with the control experiment that makes it
  trustworthy.** The region volume tables (`ov_1291.tbl` vs `ov_1291_cew.tbl`) differ in 7576 bytes,
  always in the quieter direction, and looked exactly like the European output cap. Measured: they
  produce **identical** volume curves. The `limiter_*.bin` files are a second dead end — 3 bytes
  each and byte-identical across regions. Applying the WM1A table in the same session *does* change
  the curve, which is what proves the writes landed and the null result is real. **There is no EU
  cap to lift here.**
- **The SoC entered deep idle for the first time.** *(device-verified 2026-09-04)*
  `dpidle_cnt[0]` went **0 → 78** across three suspend/resume cycles off-cable. Every boot ever
  sampled before this read zero. This is the thing the whole early-suspend investigation was for,
  and it lands exactly where the kernel disassembly said it would: `by_vtg` is the early-suspend
  flag rather than a voltage check, nothing on this system ever set it, and driving the chain opens
  the gate.

  Roughly 39 deep-idle entries per awake window. **`by_vtg` keeps climbing alongside**
  (107569 → 121952), so the gate is intermittent, not permanently open — this is not yet "deep idle
  fixed", and the entry above should not be read that way.

  The SPM wake timer turned out to be unnecessary: `slp_pwake_time` was `-1` for the entire run and
  the device woke anyway, three times, on gaps of 5/168/10 s with `r12=0x20` (GPT — the kernel's own
  timers). It was a safety net that was never needed.

  Now wired into cinder-home as **stage 1** — see the suspend entry below. Stage 2 (the part that
  actually reaches RAM) stays opt-in until the gadget bug is fixed.
- **Remaining: the USB gadget does not re-enumerate after a resume.** The screen comes back, the
  device is fully alive, and the host still never sees it — adb stays down until a reboot. That is
  the entire residue of what was recorded as "the device bricks off-cable".
  `/sys/class/android_usb/android0/enable` is world-writable, so `tools/pmtest.sh` now bounces it
  after leaving suspend. **Untested.**
- **The suspend "wedge" was never a wedge.** *(device-verified 2026-09-04)*
  The device suspends and resumes correctly off-cable — five cycles in one run, `resume_count`
  0→5, `/proc/uptime` gaps of 30/32/32/31/23 s. First completed suspend/resume in the project's
  history.

  With a wake timer armed and nothing holding a wakelock it enters a stable cycle: suspend, wake on
  the timer ~30 s later, stay up for **~18-20 s**, suspend again. That awake window is Sony's own
  resume wakelock — `icx_pm_helper/resume_lock_ms` reads **20000** — a node this investigation had
  already read without realising what it explained.

  It *looks* dead because nothing ever writes `on` back to `/sys/power/state`, so the device never
  leaves the early-suspend state: the panel stays dark through every awake window and a USB replug
  usually lands mid-suspend. A perfectly cycling device is indistinguishable from a hung one from
  the outside, which is exactly how the first attempt got recorded as a wedge.

  **Two earlier diagnoses in this changelog were both wrong** — first "there is no wake source",
  then "the resume path does not complete". The real defect is duller than either: **nothing calls
  the exit.** `echo on > /sys/power/state` takes `autosleep` from `mem` back to `off`, verified.
  cinder-home now calls it on every resume.
- `tools/pmtest.sh` — the harness that got the answer, and self-recovers so a run no longer costs a
  forced reboot. Three things it exists to work around, each found by rehearsing rather than by
  reading: `echo mem > /sys/power/state` is **asynchronous** (so a script that logs on the next line
  logs before anything suspended); the evidence has to outlive the forced reboot that recovers a
  failure, so the log lives on `/contents` and is `sync`'d per line; and **`trap '' HUP` is rejected
  by this shell** — busybox ash wants `trap '' 1 2 15`, and without it the script dies the moment
  the cable is pulled. The detector is `/proc/uptime`, which counts time spent suspended, so a jump
  between two samples taken a second apart *is* the suspend. Lights the LED on resume so success is
  visible with a dead display — note there is only **one** LED on this device and it is also the
  charge indicator, so off-cable any light is the signal and on-cable it means nothing.
- **SoC suspend is wired into cinder-home, in two stages, and stage 1 is device-verified.**
  *(2026-09-04)* Stage 1 takes a wakelock **and then** writes `mem` to `/sys/power/state` — that
  order matters, because `mem` with no lock held arms autosleep and the kernel can reach RAM before
  the next tick. The result is the early-suspend chain running in full (all 15 ES handlers,
  `clkmgr_early_suspend` included) with `try_to_suspend` then declining to go further because
  `active wakeup source: cinder` is ours. Deep-idle gate open, device fully alive, adb up,
  `resume_count` still 0.

  Stage 2 — release the lock and let it reach RAM — is **opt-in behind `/contents/cinder_ram_suspend`**
  and stays that way until the gadget bug above is fixed, because today a suspend-to-RAM costs a
  reboot to undo. Config: `/contents/cinder_suspend_s` is the idle threshold in seconds;
  `/contents/cinder_no_suspend` is an escape hatch checked every tick.

  On resume it does **not** try to work out what woke it. That was tried and it is wrong on this
  SoC: a Power press woke the device in 17 s against a 300 s timer — unambiguously the button — and
  SPM's `R12` still read `0x20`, which decodes as GPT. It writes `on` on any resume without touching
  the panel and lets the ordinary input path light the screen, which cannot mis-classify. Resume
  latency measured **~0.8 s**.
- **Fixed: the codec standby had never once fired on a real boot.** *(device-verified 2026-09-04)*
  Both it and the new suspend gated on `!g_screen_on && !g_playing`, and `g_playing` is *intent*: it
  is initialised `true` and the only place that adopts PlayerService's view sits behind
  `if (have_pos)`, so on a boot where nothing has been played there is no position report and it
  stays true for the life of the process. Measured: screen off since t=33, every ALSA PCM `closed`,
  and at t=304 neither the 30 s standby nor the 60 s suspend had fired.

  This was already written down in `apply_pump_interval()`, and both it and the auto-power-off guard
  work around it — the codec/suspend site was simply missed. Now uses the same idiom as that guard,
  requiring the service to agree and not just our intent:
  `const bool audible = g_playing && cinder_audio_is_playing() != 0;`

  With the fix, on a clean boot: standby at **t=70.579**, 30.3 s after screen-off. Confirmed at the
  hardware level rather than from the log — every `cxd3778gf` register returns `invalid length`
  through regmon while the `mt6323` PMIC answers normally to the identical procedure, which is the
  signature of Sony's standby dropping the chip below I2C reach. Until now the headphone amplifier
  stayed powered to drive an empty jack for the whole session, on every boot.
- **Fixed: a failed read of `/contents` at startup disabled suspend for the whole boot, silently.**
  `/contents` is `/emmc@contents`, and the USB mass-storage gadget rebinds it as a LUN *during boot*
  (`fsg_store_file file=/emmc@contents` at 10.1/11.1/12.7 s) — cinder-home starts at 10.17 s. The
  threshold reader cached `0` on any read miss, so a boot that asked one tick too early never armed.
  It now latches only on an answer worth trusting (a good value, or a readable `/contents` that
  genuinely lacks the file) and retries otherwise — and **logs its decision either way**, where
  before it logged only the enabled case and so stayed silent exactly when it mattered.

  The same window silently cost the launcher its log redirect: `run_home`'s `can_append` probe
  missed, it took the no-redirect branch, and the whole boot's output went to an inherited pty while
  `/contents/cinderhome.log` stayed 0 bytes — which is why the failure above left no evidence of
  itself. `run_home` now falls back to `/data/cinder/cinderhome.log` (ext4, mounted at 3.98 s, never
  touched by the MSC gadget) instead of dropping the redirect.
- **Cinder now answers the framebuffer early-suspend handshake, cutting suspend entry by ~75%.**
  *(2026-09-04)* Every early suspend used to pay a full second to
  `stop_drawing_early_suspend: timeout waiting for userspace to stop drawing` — measured entry cost
  was 1.31 s wall, 1.00 s of it that one handler giving up on an answer nobody was going to send.

  The protocol was read out of the kernel image rather than assumed, and the interesting part is
  that it is the opposite of what the node names suggest: **the acknowledgement is in
  `wait_for_fb_wake`, not `wait_for_fb_sleep`.** Reading `wait_for_fb_wake` is what takes `fb_state`
  from REQUEST_STOP_DRAWING (1) to STOPPED_DRAWING (0) and wakes the queue the early-suspend handler
  is sleeping on; `wait_for_fb_sleep` only waits and reports. So a correct implementation must read
  **both** nodes in order, and must not dawdle between them or the timeout fires anyway.

  Implemented as a dedicated thread (both reads block indefinitely; SIGALRM is blocked on it because
  that signal belongs to the render worker) with `/contents/cinder_no_fbsync` as the escape. It also
  hands Cinder a real late-resume stamp straight from the kernel, which beats noticing a
  `resume_count` change on the next 1 Hz tick.

  **Device-verified**: the timeout line is gone from dmesg entirely and entry latency fell from
  1.31 s to **0.30 s**.
- **`CG_PERI0` bit 24 identified as `I2C0` — and bit 10 = `USB0` is now proven rather than assumed.**
  The `MT_CG_PERI_*` names are a contiguous table in the kernel image, so bit index is table
  position. The deep-idle blocker seen during early suspend, `0x01000400`, is therefore the cable
  (USB0) **plus the codec's I2C bus** — except that on re-measurement I2C0 turned out **not** to be
  a standing blocker at all. Sampled every 2 s across a whole stage-1 window the mask reads
  `0x00000400` throughout, USB0 only; the single sighting of bit 24 came from a window in which this
  investigation was itself hammering `/proc/regmon/cxd3778gf`, i.e. generating the I2C traffic it
  then observed.

  Which leaves the deep-idle picture clean: `by_vtg` is opened by stage 1, and the only remaining
  clock blocker on the cable is the cable. Off-cable there should be nothing left.
- `analysis/RE_kernel_idle_levers.md` — the fb handshake protocol, the PERI0 bit table, the
  connectivity-chip finding, and the closed questions (the CPU path is optimal; AFE is on with no
  audio but does not gate deep idle; the GPU is entirely unused).
- **DEEP IDLE IS OPEN. Off-cable stage 1: `dpidle_cnt[0]` 0 → 18,509.** *(device-verified 2026-09-04)*
  486 s window, 37.8 deep-idle entries per second, `resume_count` **0** throughout — it never went to
  suspend-to-RAM — and USB came straight back on replug with no reboot. That is stage 1 doing exactly
  what it was designed for: the SoC in deep idle continuously while the device stays fully alive.

  **The number that matters is not the 18,509, it is `by_vtg` moving by ZERO** (101039 → 101039
  across all 98 stage-1 samples). Every earlier run had it climbing alongside `dpidle_cnt`, which is
  why this changelog said "the gate is intermittent, not permanently open — this is not yet 'deep
  idle fixed'". That caveat is now retired, and the reason is instructive: it climbed before because
  autosleep kept cycling the device in and out of suspend, clearing and re-setting the early-suspend
  flag each time. Held open by a wakelock, the flag is set once and the gate never blocks again.

  `dpidle_block_mask[CG_PERI0]` also went to literally `0x00000000` once the cable was out — exactly
  what the PERI0 bit table predicted, since USB0 was the only clock blocker on the cable.

  For scale, the previous best was **78**, in short cycles, with the panel cycling dark and the USB
  gadget dead until a forced reboot.

  **This makes stage 2 much less interesting than it looked.** It buys only the delta between deep
  idle and full RAM-off, and pays the unresolved gadget bug for it. Measure the delta first — and
  with no fuel gauge, that means a multi-hour voltage-decay A/B, not a spot check.
- **The DAC no longer stays powered through Bluetooth playback.** The codec standby's first cut
  deliberately kept the amplifier awake on BT ("being conservative in the first cut is worth more
  than the extra saving"), which meant the CXD3778GF was driving an empty jack for the whole of a
  screen-off BT listening session — one of the two ways this device actually gets used. It now goes
  to standby on a linked BT peer even while playing, because A2DP does not route through it.

  Gated on `cinder_get_bt_route()` (a peer that is linked *and* whose name was read back, not merely
  a radio claiming to be up — this device has reported a connection with no peer before). A mid-track
  disconnect self-heals: falling back to the jack opens the local PCM and Sony's driver clears
  standby on PCM open. It deliberately does **not** feed the SoC suspend, which keeps its stricter
  "never while playing anything" rule — early suspend under a live A2DP stream is a separate
  experiment with a separate failure mode.

  **Device-verified 2026-09-04**: standby fired 30 s into an LDAC session with the screen off, a
  track advanced afterwards with the DAC down, every `cxd3778gf` register read back `invalid length`
  while the `mt6323` PMIC answered normally to the identical procedure — and the listener reported
  no audible change at all. Both other directions were checked too: dropping the BT link mid-session
  woke the codec and the audio came out of the jack (Sony's driver clears standby on PCM open, so
  nothing in Cinder had to notice the edge), and — the negative control that actually mattered —
  playing through the jack with the screen off left the codec **awake** for a full minute of
  sampling, confirming the route flag clears rather than going stale and silencing the jack.
- **ATTEMPTED AND REVERTED: moving the library build off the render thread.** *(2026-09-04)*
  *(device-verified 2026-09-04)* The library build is 4837 ms on a 3,456-track library and it ran on
  the render thread, with the frame loop's bring-up gate holding back paint AND input for all of it.

  Two things had to change together, and either alone would have done nothing. `cinder_db_open` took
  cinder-ffi's state lock on its first line and held it across the SQLite open, `build_library`, the
  playlist store and the likes import — so moving it to a worker would only have relocated the stall
  to the render thread's next frame. It now builds against local values and takes the lock once, at
  the end, to install them. And the gate now falls through while the build is in flight, so the loop
  paints and reads input against an empty library until the real one lands and publishes a repaint.

  Measured on device: first frame 2.562 s, build starts 3.217 s, **input live 3.267 s**, build
  finishes 8.062 s. Input comes up 50 ms after the build starts instead of 4.8 s after it ends.

  **It does not work on this device and it is reverted.** The hotplug governor takes cpu1 offline,
  so `/sys/devices/system/cpu/online` reads `0` — there is exactly ONE core. A concurrent build does
  not run "in the background" there; it contends with the render and present threads for the whole
  machine. Measured: about five render-loop iterations across the entire 4.8 s build, even with the
  worker niced to 10.

  It broke two things visibly. The boot animation's last frame was left sitting in the middle of an
  otherwise-drawn Cinder Home for seconds, because the animation dies just after our first paint and
  nothing repainted over it until the build finished. And letting the loop run early meant
  `loop: BT route poll` issued a Sony IPC before hagodaemon was ready — the guard unwound out of it
  (`sig=14`), and an unwound Sony client is dead for the rest of the boot, so audio and Bluetooth
  were gone until a restart.

  Kept from the attempt: `cinder_db_open` now builds WITHOUT holding cinder-ffi's state lock and
  takes it only to install (a strict improvement, and the prerequisite if this is ever retried), and
  the loop's Sony-IPC section is now gated on bring-up having actually finished rather than on the
  loop merely being allowed to run — two different questions the old gate conflated by holding both
  back together. **The boot dead time is back by default**, but the threaded path is KEPT behind
  `/contents/cinder_async_library` rather than deleted — both of its failure modes now have fixes, so
  it is a flag away from being retried. Doing it without the flag needs the paint to make progress
  while the build runs, which on one core means slicing the build, not threading it.
- **Fixed: the boot-animation re-kill was paced by the frame counter.** `n < 300` meant "every
  iteration for the first 300 of them", and how long that is depends on what else the loop is doing
  — ~66 calls while bring-up blocked the loop, ~100 once it no longer did. It is now paced by the
  clock (every 200 ms for the first 3 s, then the existing 5 s ladder to a minute). Found by the
  harness, which caught the change pushing `autooff-idle`'s log budget from 114 to 179 lines against
  a ceiling of 120 — a reminder that budget had six lines of headroom.
- **Partial framebuffer blits: 0.7% of a full blit, measured on device.** *(2026-09-04)* `r.dirty`
  is a bool, so any change repainted and re-blitted the whole 480x800 — a progress bar ticking once
  a second cost exactly as much as a full screen change, and the forced repaint that runs every 5 s
  for the life of the process cost 1.5 MB to the panel plus a heavy ioctl every time.

  The blit now compares each row against what it last wrote and copies only the rows that differ.
  The trade is favourable because of where the memory is: the canvas and the shadow are ordinary
  cached RAM, while the framebuffer is a device mapping where the WRITE is the expensive side, so
  two cached reads to avoid one device-memory write is a good deal at every scale. When nothing
  differs it also **skips the FBIOPUT flip entirely** — the ioctl that occasionally blocks >33 ms —
  which is what makes a genuinely static screen free rather than merely cheap.

  Measured over the first 300 frames of a boot, which is the busiest the screen ever is: **1619 rows
  written of a possible 240,000 — 0.7%.** Verified that pixels still land: fb0 page 0 holds
  1,151,997 non-zero bytes of 1,536,000 with Cinder's background colour in the low bytes, while
  pages 1 and 2 read exactly zero (page-0-only mode, clean init clear).

  It is a pure optimisation of the TRANSFER — the bytes that end up in the framebuffer are exactly
  the bytes a full blit would have put there — so unlike dirty-rect rasterisation it cannot produce
  a wrong pixel. **It is nevertheless INERT as shipped**, because `/contents/cinder_fb_allpages` is
  restored and takes the unconditional path. It also needed a correction on the way: a shadow-based
  blit assumes Cinder is the only writer to fb0, and early in a boot it is not — `icx_bootanimation`
  draws into the same buffer, and a partial blit will not paint over it because the shadow says
  those rows are already correct. Hence the 15 s window after open in which the shadow is distrusted
  entirely. A full write still happens once a minute as insurance against anything else
  touching fb0, and `/contents/cinder_fb_allpages` still forces the old unconditional path.
- **WRONG, AND CORRECTED THE SAME DAY: `/contents/cinder_fb_allpages` is load-bearing.** I removed it
  as a leftover diagnostic and the boot animation immediately appeared on top of the Cinder UI. So
  the paging theory in `docs/DEVICE_SHELL_GOTCHAS.md` is CONFIRMED rather than superseded, and
  `fb0/pan` reading `0,0` is not sufficient evidence that the panel never presents another page. It
  is restored and should stay on; the partial blit below is therefore inert. The original (wrong)
  reasoning, kept because the failure mode is worth remembering:
  `/contents/cinder_fb_allpages` was still present on the device — `touch`ed 2026-08-18 as a one-flag
  ghost-UI test and never undone, so every frame wrote all three fb pages (~4.6 MB) instead of page 0
  (~1.5 MB), on a panel that only ever scans page 0. The ghost it was testing for had a different
  cause entirely (mtkfb returns the previous session's pixels across a reboot), root-caused and fixed
  2026-08-26 with a clear of the mapping at init. The boot log names the active mode — read it.
- **The GPU present path is not worth enabling, and the reason is structural.** `gpu.rs` replaces only
  the PRESENT, not the rasterisation: cinder_ui software-rasterizes the whole frame either way, so
  the GPU path swaps a full-screen memcpy for a full-screen texture upload of the same bytes, plus a
  quad draw, a swap, and powering up MMPLL and the Mali domain. The only gain on offer was vsync
  pacing — and the partial blit above has now made the software path cheaper by two orders of
  magnitude, so the comparison is worse than ever. Left off.
- `analysis/PLAN_deep_idle.md` — the plan for getting the SoC into deep idle without repeating the
  2026-09-04 wedge: `slp_pwake_time` as a hardware self-wake, `icx_pm_helper/resume_count` as the
  single success criterion, phases with explicit abort conditions, and the standing rule that none
  of it gets wired into cinder-home. Plan only — nothing executed.
- `analysis/RE_hardware_surface.md` — inventory of what the audio hardware can do that the firmware
  never asks it to: the S-Master **high-gain output mode** (present, writable, applied live, and
  shipped permanently at `normal`), a headphone-**impedance measurement** block with no driver code
  behind it at all, the S-Master noise-shaper and dither tuning surface, and the codec's
  coefficient RAM. Read-only survey — none of it was written to the device, and the gain mode
  deliberately so, because leaving amplifier gain raised is a hearing-safety matter for the user to
  decide rather than a config default to flip.


## [0.1.9] — 2026-09-02

### Fixed

- **The Linux installer refused to run, and the instructions it would have printed were fiction.**
  Two separate defects that together meant neither non-Windows path installed anything. First,
  `main` opened with `if !cfg!(windows) { exit(2) }` — so `cinder-installer-linux-x64`, which the
  release workflow has been building, testing and publishing on every push, exited immediately with
  "this installer must be run as the Windows release .exe". Every `#[cfg(not(windows))]` branch
  below it was unreachable code. Second, the message those branches would have printed told the
  user to eject the drive and select **Settings ▸ Device Settings ▸ Update** on the player. **The
  NW-A55 has no such menu entry** — this generation is updated only from the host — so a user who
  got past the first defect would have hunted for a button that does not exist while holding a
  correctly staged payload. *Reported from the device.*
- **The Linux installer now finishes the install instead of stopping halfway.** The claim it made
  about itself — that Sony's `SoftwareUpdateTool.exe` "has no equivalent outside Windows" — was
  wrong. The tool's last act is a single 12-byte vendor SCSI command (`fc 00 04 'd' 'b' 'm' 'n'`,
  flag byte 0x80 with an 0x00 fallback), documented by Rockbox's `nwztools/scsitool` and sent by
  this project's own `tools/flash.sh` on every development flash. The installer now sends it
  directly via `SG_IO`, after syncing and unmounting so the payload is actually on the flash before
  the player reboots. This needs root; a permission failure now says so and prints the `sudo`
  command rather than reporting a generic error. Still dependency-free — the ioctl is declared
  inline. *Device-unverified: exercising it reboots a player into its updater.*
- **macOS is now honest rather than wrong.** It cannot send the command at all — raw SCSI there
  needs an IOKit `SCSITaskUserClient`, which the kernel will not grant for a disk it has already
  mounted, which is exactly a staged Walkman. The installer stages the files and says so, and
  points at Linux or Windows to finish.
- The "no Walkman found" hint printed a Windows drive letter (`cinder-installer D:\`) on every
  platform. It now suggests a mount path off Windows.
- `README.md`, `install.md` and the GitHub release body carried the same non-existent-menu
  instruction and the same "no equivalent outside Windows" claim; all three are corrected, and
  `install.md` gains a table of what actually triggers the update on each host.

### Changed

- **The release body is now rendered from a file, with the build's checksums inlined.** It was an
  inline `body:` block in `release.yml` carrying a comment that said "the sums go in the release
  body so a download can be checked without trusting the download itself" — above a step that only
  wrote them to an attached `SHA256SUMS`. Inline YAML cannot hold anything computed, so the comment
  described something the format could not do, and a release body is invisible until it is
  published. The prose now lives in `.github/release-notes.md` with a `{{SHA256SUMS}}` marker, and
  `tools/render_release_notes.sh` — the same script CI runs — substitutes the real sums. It refuses
  to render a body with no sha256 lines in it rather than publish a verification section that looks
  done and is empty. `tools/render_release_notes.sh --preview` shows the body locally.
  (GitHub also displays its own per-asset `sha256:` digest, computed at upload; the two were
  checked against each other on v0.1.8 and agree on all four assets. They cover different steps —
  GitHub's covers storage and transport, these cover the build.)

### Fixed

- **`tools/check_payload_attrs.sh` was committed non-executable, which broke CI.** `ci.yml` invokes
  it as `run: tools/check_payload_attrs.sh`; the blob was mode `100644`, so the runner exited 126
  and took the off-device harness and launcher-recovery steps down with it. It passed locally
  because the working-tree copy had the execute bit — the index did not. `verify_payload_manifest.sh`
  had the same defect and survived only because `release.yml` runs it on `windows-latest`, where
  Git Bash ignores the mode; `release.sh`, `flash.sh` and the battery/BT measurement scripts are all
  documented as bare invocations and were all `100644`. Every one is now `100755`.

## [0.1.8] — 2026-09-02

### Fixed

- **The screen never actually went dark.** `set_backlight` has recorded since 2026-08-19 that the
  sysfs node alone does not darken this panel — measured with the node at 0, DisplayService at 2 and
  the panel still lit — and handles it. But neither path that blanks the screen went through it:
  `screen_auto_off` (idle timeout) and `screen_toggle`'s off-branch each carried their own copy of a
  raw `fputc('0')` to the node and stopped there. So the idle timer and the Power button both
  "turned the screen off" by writing a number the service overrides. Both now call one `panel_dark()`
  that caches the service's level and then zeroes both halves — the duplication is why the defect
  existed twice. *This is a standing bug in its own right and NOT the `g_ipc_dead` wedge; it was
  briefly attributed to that latch while diagnosing v0.1.7, which was wrong.* Two harness scenarios
  (`blank-idle`, `blank-order`) pin it, and both fail against the old code.
- **Losing Sony IPC was completely silent.** When `run_guarded` unwinds a Sony call it latches
  `g_ipc_dead`, and from that moment the device cannot play, pause, skip, drive Bluetooth volume or
  sleep its panel until it is restarted — with the only trace a line in `cinderhome.log`, which
  cannot be read from the device. The status strip now carries a persistent `AUDIO STOPPED —
  RESTART` banner in the codec badge's place, on every screen, set from the guard's recovery path
  through a lock-free atomic (`cinder_set_ipc_dead`) because that path must not take a mutex. The
  banner replaces the badge and the NIGHT label and nothing else — an early version returned before
  the right-hand block and dropped the battery readout, which is the one indicator a degraded device
  most needs. Four host tests.
- **New music copied over USB never appeared.** Nothing asked MediaStore to scan when a transfer
  finished — the DB reload on USB-MSC exit re-reads a store that has never heard of the new album,
  and the only trigger was a Settings row you had to know about. Exiting mass storage now arms the
  same bounded rescan campaign. *Device-unverified.*

### Changed

- **`.gitattributes` pins the release payload to byte-exact.** `release.yml` builds on
  `windows-latest`, where Git's `core.autocrlf` rewrote LF→CRLF at checkout for the two *text*
  members of the payload — so their hashes stopped matching and the v0.1.7 release failed its own
  manifest gate (run 33643552973) with every binary passing and only the text files failing. Nothing
  was stale; the bytes were changed in transit. This was latent from the day the gate was added:
  v0.1.6 was never tagged, so v0.1.7 was the first tag it ever ran on. `cinder-home/dist/**` is now
  `-text`, a new `tools/check_payload_attrs.sh` runs in CI on every push so the gate can no longer
  make its debut during a release, and `verify_payload_manifest.sh` names line endings as the cause
  when only text members fail. It also mattered beyond CI: `cinder-signature.sh` is executed on the
  device, and a CRLF shebang is `#!/bin/sh\r`.

## [0.1.7] — 2026-09-02

### Fixed

- **Skipping back could kill audio, Bluetooth and the screen-off timer for the rest of the boot.**
  `PlayController::PrevTrack` takes a `PrevTrackOption const*` and dereferences it eight
  instructions in, before any null check — there is no null check — and both `cinder_audio_prev_track`
  and `cinder_audio_prev_group` passed `nullptr`. The SIGSEGV landed inside a guarded call, which
  latches `g_ipc_dead` and refuses all further Sony IPC for the boot: the UI kept working while
  playback could not be paused or skipped, the panel would not sleep, the Bluetooth switch read OFF
  while a headphone stayed connected, and the volume rocker no longer drove the BT sink. It needed a
  restart, and the only trace was one line in `cinderhome.log`. Both calls now pass a real
  zero-initialised option. Rare only because `◁` reaches `PrevTrack` just within the 3 s restart
  grace and with no Cinder history to step back through. *Device-verified — diagnosed from
  `cinderhome.log.1` @134.479 (`sig=11 … PrevTrack+0x13`, `addr=(nil)`), whose fault offset is the
  `ldr r2, [r1, #0]` at `libPlayerServiceClient.so` `0x30d4`, to the instruction.*
- **Jumping to a track in Up Next threw away a "Shuffle all songs" order.** The tap emitted
  `PlayIndex`, and `PlayIndex` resolves an object id to its **album** — the only context an object
  id carries — so picking a song four rows down replaced the shuffled library with that song's
  album. The same defect `PlayPlaylistAt` was added for, reached from the other side. Up Next now
  emits `PlayContextAt(row)`: the shell restarts the sequence it already holds at a new index,
  without rebuilding or re-shuffling it. Rows are mapped through the same resolution filter as the
  sequence, so a file deleted since the context was built cannot slide the start onto the wrong
  track. *Device-unverified — two host tests pin it.*
- **Long titles were unreadable.** Now Playing fitted the title to 372px and the artist to whatever
  the codec left, so a classical or remix title lost exactly the part that identifies it
  ("Sinfonia concertante for Violi…"). The title and artist now scroll — dwell, slide, dwell, slide
  back — on both the day and night layouts, clipped to their own box by a new horizontal clip band
  on `Canvas`. List rows keep the ellipsis: forty animating rows would be noise, and a truncated row
  is still enough to pick from. A line that fits is drawn exactly as before and requests no
  repaints, so the common case costs nothing. *Device-unverified — five host tests plus rendered
  frames.*
- **`Settings ▸ Database` only ever scanned part of the library.** One `MediaScanner::Scan()`
  returns `rc=0` and stops well short of the whole tree: measured 2026-09-01, two presses took the
  store from 2,560 → 2,569 → 2,727 tracks, and it stopped there because nobody pressed a third
  time — leaving 696 tracks in 70 whole SD-card album folders absent from `MTPDB.dat`, which is the
  "some albums aren't detected" report. Folders were missing all-or-nothing, never partially, which
  is an interrupted walk rather than a tag or codec problem. A rescan now keeps re-issuing the scan
  from the housekeeping tick until the store stops changing (`db_signature`), bounded at 12 rounds
  10 s apart. *Device-verified as to the symptom and the increments; why one `Scan()` stops early is
  not established — the NULL listener cannot report it.*

- **The UI wedged after a quick run of track skips.** Transport presses were carried out inside
  `input_pump`'s evdev drain loop, where each one is a synchronous ~400 ms Sony round trip — so a
  finger on the glass kept the loop fed and starved the paint, the now-playing poll, the sleep
  timer and the auto power-off for as long as the user kept tapping. Presses are now queued and
  applied one step per frame by `transport_tick()`, the pending steps are net (▷▷×5 then ◁×2 is
  three steps, not seven), the backlog is capped, and the drain loop is bounded at 8 rounds per
  node per frame. Measured off-device: 40 taps in 4 s left the app issuing skips 13.1 s after the
  last one with housekeeping having run once in fifteen seconds; after the fix, 3.7 s and 13 of 15.
  Two harness scenarios (`rapid-skip`, `rapid-skip-touch`) pin it. *Device-unverified — the
  mechanism and the numbers are the harness's.*
- **`SIGALRM` was delivered to the wrong thread, turning recoverable timeouts into boots to stock.**
  `alarm()` is process-directed, and every thread Sony and cinder-ffi create inside `deferred_up()`
  inherited an unblocked `SIGALRM`. A guarded call that timed out usually had its signal land on one
  of the eight threads parked in a condition variable, where the handler fell through to "un-guarded
  hang", latched the bad-boot counter and `_exit(42)`. The handler now forwards a stray `SIGALRM` to
  the watchdog owner with `pthread_kill`. Probabilistic, which is why it read as "spamming skip
  *sometimes* crashes it". *Device-verified — three reboots produced the diagnosis.*
- **Calling back into Sony IPC after a guard recovery crashed the app.** `siglongjmp` out of an IPC
  abandons a half-built `std::string`/`std::vector` inside the client; the next call in dereferences
  it and faults in `libc++`. A five-second cool-down was tried first and was not enough — the object
  is broken, not busy. A recovery now ends Sony IPC for the life of the process: the UI, panel,
  buttons, library and timers survive; audio and Bluetooth need a restart. *Device-verified.*
- **`/contents` unmounted by something else is now reclaimed.** Sony's stack unmounts the music
  volume when a cable appears. Album art read inside that window failed, and the failure was cached
  in `art_key` for the rest of the boot, so an album stayed a grey gradient even after the volume
  came back. `cinder_db_open` now clears `art_key` and `last_track` so the current track re-derives
  immediately, the log and the scrobbler are re-pointed at the reappeared volume, and the mount is
  retried with a back-off.
- **The guard-recovery log line was truncated.** Its buffer was 192 bytes for a 209-byte message, so
  the most important line the fault path prints lost its tail. `-Wformat-truncation` had this red in
  CI.
- **The crash/hang guard could break more than the call it was guarding.** One `run_guarded` served
  every caller, and four of its call sites are not Sony IPC. A slow mount or `statvfs` set
  `g_ipc_dead` and cost the user audio and Bluetooth for the boot; and once that flag was set by
  anything at all, the guard refused *everything* — including the `/contents` reclaim, so one
  recovered transport timeout meant a cable plugged in later left the library missing and the album
  art grey until a reboot. Worse, `siglongjmp` does not run destructors: unwinding out of
  `cinder_db_open`, which holds the render `Mutex` across the SQLite open and library build, left
  that mutex locked with no owner for the life of the process.

  The guard is now three, chosen by what an abandoned call leaves behind — nothing (`GUARD_LOCAL`,
  recover and carry on), a half-built Sony client (`GUARD_IPC`, unchanged), or something that
  outlives the call such as a held mutex or an unreaped `system()` child (`GUARD_FATAL`, never
  unwound — a hang there is a clean labelled `_exit(42)` into the escape ladder, which is what the
  ladder is for). `guard_selftest.cpp` went from 4 tests to 9; the new ones fail on the old logic.
- **Album-art decode did not compile** after `zune-jpeg` 0.5 and `png` 0.18 changed their reader
  traits. Fixed, and `png` 0.18's `output_buffer_size()` now returning `Option` is handled with `?`
  — a second net under the dimension gate, where 0.17 would have allocated on a wrapped value.
  Verified beyond the host suite with a full `cinder-home/build.sh stable`: ARM link clean at
  `GLIBC ≤ 2.18`, under the device's 2.23, with `rusqlite` 0.40's newly bundled SQLite.

- **3.5 mm volume was unresponsive with the screen off.** Reported directly. The volume path was
  not at fault — the frame pacing was. With the panel dark the render loop sleeps in `poll()` to the
  next 1 Hz housekeeping deadline, which is the single biggest battery lever in the app and is right
  for events, because `poll()` returns immediately on one. But two things the rocker needs are not
  events, they are *deadlines* serviced at the top of the loop: the synthesized ramp's next step
  (every 120 ms while held) and the trailing write of a coalesced ramp (an `amixer` write is a
  fork+exec of `/bin/sh`, so steps are batched and the level the user stopped on is written
  afterwards). Nothing woke the loop for either, so releasing the rocker within 150 ms of the last
  write left the final level sitting in `g_vol_pending` until the next housekeeping tick — up to a
  second of nothing after you stopped pressing.

  It only shows with the screen off *deliberately*: an idle blank wakes on any non-Power key, so the
  panel lights, the budget snaps to 16 ms and the defect disappears. Power-off keeps it dark, which
  is the pocket case the rocker exists for. The loop now never sleeps past owed volume work, and
  sleeps exactly as long as before when none is owed. Rule and reasoning in `src/frame_budget.h`,
  checked by `tools/framebudget_selftest.cpp` (the harness cannot reach this — its clock is virtual
  and darkening the panel needs a `carry_out` it stubs).
- **The EQ shim forwarded gains the DSP silently zeroes.** `SetEq10BandValue` takes half-dB units
  and a value outside ±20 does not clamp inside Sony's service — it **zeroes the band**. The UI
  could never produce one (every site in the EQ screen clamps), but the settings loader parses `i8`
  from a file on `/contents`, which is vfat and writable by any PC the player is plugged into. One
  corrupted or hand-edited line silently flattened a band, drew its knob outside the EQ field, and
  was written back out on the next save. Clamped now in the loader *and* in the shim — the loader
  protects Cinder's model, the shim protects the service, which cannot defend itself and fails
  silently. Found while writing `cinder-audio`'s first-ever test (`SHORTCOMINGS.md` §A2).
- **`cinder_get_eq_bands` could leave its output uninitialised.** It returned early when the
  renderer was not up, leaving the caller's `signed char bands[10]` as stack garbage on its way into
  the DSP. Not reachable today, which is how it would have stayed until it wasn't. It now always
  writes all ten, flat when there is nothing to report.
- **`decode_jpeg` had no test.** JPEG is what every cover in a real library is (`magic=FFD8FFE0`,
  embedded in FLACs), and it was the one decoder with no coverage — which is why a semver-major
  bump could break it silently. Three tests added with 8×8 fixtures: RGB channel order, the
  grayscale fan-out branch, and a truncated file.

### Added

- **The Linux installer is published again** (it last shipped in `v0.1.2`). It stages every file and
  then stops — Sony's `SoftwareUpdateTool.exe` performs the USB handoff and has no Linux equivalent
  — and now says so and exits 0 instead of reporting a failure, printing the three manual steps that
  finish the job.
- **Repository groundwork:** `CHANGELOG.md`, `CODE_OF_CONDUCT.md`, issue templates (including one
  for reporting a `DEVICE_CHECKLIST.md` item run on real hardware), a pull-request template with a
  blast-radius section, `docs/README.md` as the documentation index, README badges, and a
  `cargo audit` job in CI with a weekly cron.
- `dependabot.yml`, scoped so it can only propose what CI can actually judge: semver-major updates
  are ignored for every crate the device links, because `cinder-home/build.sh` is the only thing
  that checks this tree against glibc 2.23 and no hosted runner runs it.

### Changed

- `cinder-home/dist/dev/` is no longer tracked. It was 74 of the 117 committed ARM-binary revisions
  in a 1.3 GB `.git`, and it is not what anyone installs — build it with `build.sh dev` when needed.
- `cinder-home/ROADMAP.md` now says which date it is a snapshot of. The forward plan is
  `docs/DEVICE_CHECKLIST.md`.
- **A release can no longer be cut without verification.** `tools/release.sh` rebuilds the stable
  channel and refuses to tag unless every committed byte matches — real, and until now entirely
  opt-in, because `git tag && git push --tags` reaches the workflow directly. The runner cannot
  repeat that comparison (no glibc-2.23 cross toolchain, which is why `dist/` is committed at all),
  so `release.sh` now records what it verified — every payload hash, plus the tag it was verified
  for — and `release.yml` checks the record still describes the tree. A tag cut without the script
  finds a manifest naming the previous version and fails. Shared script, so CI and a contributor run
  the same check (`tools/verify_payload_manifest.sh`). Not a signature; it closes the accident.

*Device-verified 2026-09-01 on an NW-A55: booted in 27.4 s with bootcount 0, library identical at
2560 tracks / 256 albums / 166 artists, zero guard recoveries, zero faults, and the `/contents`
reclaim observed running and succeeding at 13.3 s. Full write-up:
[`docs/AUDIT_2026-09-01.md`](docs/AUDIT_2026-09-01.md).*

## [0.1.5] — 2026-08-30

### Added

- Theme work and album-art handling in the UI (`theme.rs`, `art.rs`), and a wider `cinder-probe`
  (+327 lines of new probes).
- Harness coverage for the `pst` fake service.

### Fixed

- A batch of fixes across `main.cpp`, the FFI boundary and the navigation/settings screens.

## [0.1.4] — 2026-08-26

### Added

- **Device settings page** and a **battery UI**.
- Bluetooth and NFC work, with a full Bluetooth audit written up in
  [`docs/AUDIT_2026-08-26_bluetooth.md`](docs/AUDIT_2026-08-26_bluetooth.md).

### Changed

- Device checks completed and documented — see [`docs/DEVICE_CHECKLIST.md`](docs/DEVICE_CHECKLIST.md).
- `build.sh` and `flash.sh` are executable by default again.

## [0.1.3] — 2026-08-20

### Added

- **One-click Windows install.** The installer now stages the payload and hands off to Sony's own
  `SoftwareUpdateTool.exe`, which performs the USB handoff and reboots the player into Cinder. No
  WSL, `usbipd`, or manual SCSI command.

### Changed

- Release workflow reworked: releases publish directly rather than as drafts, with `SHA256SUMS`
  attached.

## [0.1.2] — 2026-08-20

### Added

- **On-screen keyboard and playlist picker** — this device has no d-pad, so text entry is touch.
- **Liked songs**, with import and a TSV export that crosses to the PC
  ([`docs/LIKES_SYNC.md`](docs/LIKES_SYNC.md)).
- SD-card playlist and likes sync ([`docs/PLAYLISTS.md`](docs/PLAYLISTS.md)).
- Bluetooth disconnect handling, a Bluetooth socket observer, an HCI snoop-log decoder, and a
  self-test for the edge logic.
- Battery-consumption measurement tooling for Bluetooth playback (`tools/btpower*`).

### Changed

- Display backlight control and font fallback both reworked.
- Database rescans paced rather than run per poll.

### Fixed

- Playlist refresh produced duplicates and sorted wrongly.

## [0.1.1] — 2026-08-18

### Added

- **`cinder-fm`** — setuid-root helper giving userspace FM tuner register access via
  `/proc/regmon/Si4708icx`.
- **`cinder-voltable`** — volume-table installation helper.

## [0.1.0] — 2026-08-18

First tagged release.

### Added

- **FM tuner** support.
- **`cinder-clock`** — sets system time and the RTC. The device has no Sony service that sets the
  clock, and `cinder-home` runs as uid 100, so this is a setuid helper doing `settimeofday` plus the
  RTC ioctl.
- **A/B sound setups** — two complete saved sound configurations.
- Advanced sound controls.
- Device test documentation ([`docs/DEVICE_TESTS.md`](docs/DEVICE_TESTS.md)).

### Documented

- The wired-headphone volume-change pop: 26 pops below volume 100 against 1 above, and it is not
  the shell or any mixer control ([`docs/`](docs/)).

[Unreleased]: https://github.com/superwilso/Cinder/compare/v0.4.5-rc2...HEAD
[0.4.5]: https://github.com/superwilso/Cinder/compare/v0.4.4...v0.4.5-rc2
[0.4.4]: https://github.com/superwilso/Cinder/compare/v0.4.3...v0.4.4
[0.4.3]: https://github.com/superwilso/Cinder/compare/v0.4.2...v0.4.3
[0.4.2]: https://github.com/superwilso/Cinder/compare/v0.4.1...v0.4.2
[0.4.1]: https://github.com/superwilso/Cinder/compare/v0.4.0...v0.4.1
[0.4.0]: https://github.com/superwilso/Cinder/compare/v0.3.22...v0.4.0
[0.3.22]: https://github.com/superwilso/Cinder/compare/v0.3.21...v0.3.22-rc1
[0.3.21]: https://github.com/superwilso/Cinder/compare/v0.3.20...v0.3.21-rc1
[0.3.20]: https://github.com/superwilso/Cinder/compare/v0.3.19...v0.3.20-rc3
[0.3.19]: https://github.com/superwilso/Cinder/compare/v0.3.18...v0.3.19
[0.3.18]: https://github.com/superwilso/Cinder/compare/v0.3.17...v0.3.18
[0.3.17]: https://github.com/superwilso/Cinder/compare/v0.3.16...v0.3.17-rc3
[0.3.16]: https://github.com/superwilso/Cinder/compare/v0.3.15...v0.3.16
[0.3.15]: https://github.com/superwilso/Cinder/compare/v0.3.14...v0.3.15-rc1
[0.3.14]: https://github.com/superwilso/Cinder/compare/v0.3.13...v0.3.14
[0.3.13]: https://github.com/superwilso/Cinder/compare/v0.3.12...v0.3.13
[0.3.12]: https://github.com/superwilso/Cinder/compare/v0.3.11...v0.3.12
[0.3.11]: https://github.com/superwilso/Cinder/compare/v0.3.10-rc1...v0.3.11-rc1
[0.3.10]: https://github.com/superwilso/Cinder/compare/v0.3.9...v0.3.10-rc1
[0.3.9]: https://github.com/superwilso/Cinder/compare/v0.3.8...v0.3.9
[0.3.8]: https://github.com/superwilso/Cinder/compare/v0.3.7...v0.3.8
[0.3.7]: https://github.com/superwilso/Cinder/compare/fce68fb...v0.3.7
[0.3.6]: https://github.com/superwilso/Cinder/compare/v0.3.5...fce68fb
[0.3.5]: https://github.com/superwilso/Cinder/compare/v0.3.4...v0.3.5
[0.3.4]: https://github.com/superwilso/Cinder/compare/v0.3.3...v0.3.4
[0.3.3]: https://github.com/superwilso/Cinder/compare/v0.3.2...v0.3.3
[0.3.2]: https://github.com/superwilso/Cinder/compare/v0.3.0...v0.3.2
[0.3.0]: https://github.com/superwilso/Cinder/compare/v0.2.0...v0.3.0
[0.2.0]: https://github.com/superwilso/Cinder/compare/v0.1.9...v0.2.0
[0.1.9]: https://github.com/superwilso/Cinder/compare/v0.1.8...v0.1.9
[0.1.8]: https://github.com/superwilso/Cinder/compare/v0.1.7...v0.1.8
[0.1.7]: https://github.com/superwilso/Cinder/compare/v0.1.5...v0.1.7
[0.1.5]: https://github.com/superwilso/Cinder/compare/v0.1.4...v0.1.5
[0.1.4]: https://github.com/superwilso/Cinder/compare/v0.1.3...v0.1.4
[0.1.3]: https://github.com/superwilso/Cinder/compare/v0.1.2...v0.1.3
[0.1.2]: https://github.com/superwilso/Cinder/compare/v0.1.1...v0.1.2
[0.1.1]: https://github.com/superwilso/Cinder/compare/v0.1.0...v0.1.1
[0.1.0]: https://github.com/superwilso/Cinder/releases/tag/v0.1.0
