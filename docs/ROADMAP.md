# Roadmap

What is planned for Cinder and Flint, and where help is welcome. Feature state lives in
[`../cinder-home/STATUS.md`](../cinder-home/STATUS.md), and what shipped in
[`../CHANGELOG.md`](../CHANGELOG.md). To help with anything here, open an issue saying which item
you are taking, or report a result there.

## Now: v0.5.0, the next major release

v0.5 is the app from here on: v0.5.0 release candidates are out, the final release follows once it has had some days of use. v0.4 gets fixes only. Big is the normal size. The core
screens, receiver, media servers, 12 shared themes and the [theme editor](PLAN_v0.5.md#the-themes-site-t6t8)
are built. The immediate work is reliable playback, settings and queue recovery, followed by the
remaining screens and player tests.

[Looking ahead](PLAN_v0.5.md#looking-ahead) covers selectable links between songs, *Play for…*
to fit whole songs into a time budget, an optional private listening journal and offline mood and
similar-song mixes analysed by Flint. Moods takes the place of [SensMe channels](PLAN_sensme_sync.md);
Preview still uses the chorus starts in existing SensMe data.
The [feature map](PLAN_v0.5.md#feature-map-every-v04-feature-and-its-v05-home) tracks each screen.

## Built, waiting for a test on a player

Each has a row in [`DEVICE_CHECKLIST.md`](DEVICE_CHECKLIST.md) §41:

- **Low-latency USB DAC**, an installer option that fetches
  [cinder-llusbdac](https://github.com/superwilso/cinder-llusbdac) (zhangboyang's llusbdac, built
  for the NW-A50 kernel), and a Low latency switch on the USB-DAC screen.
- **Bluetooth that sleeps and wakes:** the radio switches off after ten idle minutes and back on
  when the player is used (screen on or any button).
- **Cinder's own FLAC playback** (`own_engine` in `cinder_advanced.conf`): FLAC decoded by Cinder
  and played through Sony's sound service, so 32-bit FLAC works and Sony's effects stay. The next
  steps after it, Cinder's own library index and an own Bluetooth stack, are in
  [`PLAN_hardware_first.md`](PLAN_hardware_first.md).
- **Look and buttons:** swapping ⏮ and ⏭, and dragging a long Winamp title.

## Also being built

- **A backup tool that can rescue a player stuck in a boot loop.** Built 2026-10-26 as
  `cinder-rescue` (`rescue/`, [`RECOVERY.md`](../RECOVERY.md) Step 3): back up, verify, and
  restore only the partitions a boot loop breaks, only to the player the backup came from. Backup
  and restore have run on one A55 under Windows. It ships with each release. Left: the help wanted below.

## Later

- **Settings from a computer** (#66): the page is built (12-20, on the themes site). Left: a check on a player, and
  opening it from Flint.
- **Flint 0.3** ([`PLAN_redesign_2026-09.md`](archive/PLAN_redesign_2026-09.md) Part C): setup, convert-on-transfer,
  copying, the palette preview; SensMe tags for M4A ([`PLAN_sensme_sync.md`](PLAN_sensme_sync.md)).
- **The installer's window** (the same plan, Part D).
- **The audio sources agree with each other** ([`PLAN_audio_unification.md`](PLAN_audio_unification.md), eight
  gaps): mono and the visualiser on every source, one Now Playing, one volume scale.
- **Three listening decisions** ([`PLAN_sound_2026-09-29.md`](PLAN_sound_2026-09-29.md)): the linear headphone amp,
  the WM1A volume curve as the default, and the "Experimental" label on DAC EQ.
- **Generated files that keep themselves current** (screenshots, counts, the docs index), and signing the
  installers ([`PLAN_2026-09-14.md`](archive/PLAN_2026-09-14.md) E7, E8).
- CUE tracks listed in Songs; the RMT-NWS20 remote.

## Help wanted

**v0.5 testing and design.** Try the theme editor on phones, Safari and Firefox. Share themes for
the gallery and report clipped labels with the theme, size and screen. Useful development work
includes a small, labelled test collection for comparing mood channels. Keep personal listening
data and player captures private.

**Paired phone controls.** On a v0.5 development build, try browsing the library
with the Walkman screen asleep. Check Up Next after a rescan and after reconnecting
([§71.6a](DEVICE_CHECKLIST.md)). Leave pairing codes and addresses out of reports.

**Testers with a Mac.** The installer has a macOS build (Apple silicon and Intel, one binary). It
is experimental until someone installs, updates and removes Cinder with it on a real Mac, on stock
firmware and on Walkman One. What matters most now is an **update**, with and without a microSD card
(#62, checklist 51.69). Steps are in [`../install.md`](../install.md).

**Device tests.** If you have an NW-A50-series player, the rows in
[`DEVICE_CHECKLIST.md`](DEVICE_CHECKLIST.md) are what turns host-tested features into verified
ones. Read its safety rules first. Grouped by what each needs:

| Session | Rows | Setup |
|---|---|---|
| Since 0.3.17 | §37 audiobooks; Sound ▸ Presets; the DAC EQ at the jack; 38.1 the queue on Bluetooth; 38.7 NC; AAC and SBC XQ from the installer; the receiver's codec choice with an Android phone (LDAC) | NC earphones for 38.7 |
| Standalone features | §39: ATRAC, FM recording, album sound, the volume curve, CUE sheets, the Cassette, Clock and Winamp styles, the guided installer | a `.wsz` skin, a CUE album |
| Daily use | 19.x–30.x, 11.7, 11.12, 13.4, 13.7, 13.8, 15.1–15.5 | none |
| Bluetooth | 2A.1–2A.5, 2C.1–2C.3, 5.2, 5.3, 21.10, 26.x, 28.2, 28.6, 31.5, 31.6, 32.3, 36.1, 36.2, 38.4 | headphones |
| Sony's own firmware | the EQ chain with `preload` on (a +10 dB band must be audible over Bluetooth) | a player on stock firmware |
| Power | 5.5 a discharge number; §33, §34, 36.3–36.5 | `tools/battery_track.sh` |
| Walkman One | 18.2–18.6, and installing a `.UPG` on a Walkman One player | a Walkman One player |
| Since 0.4.0 | §45 casting and the phone remote, §48 headphone EQ, §49 media servers, 51.41 USB on a Mac, 51.66 scrobble names, 51.69 the Mac installer | a Mac, iPhone, speaker or media server |

**Research.** Each of these is open and needs no code to start:

- **Buttons on Apple (CTIA) headphones.** Wampy found no difference in `regmon`. A capture of what
  the jack sees on a press would settle whether it can work.
- **What each sound effect costs on its own:** DSEE HX, the normalizer, Vinyl, Clear Bass
  (`tools/ssfw_cost.sh`).
- **Two 10 Hz pollers in Sony's services** (KeyService's `select()`, DisplayService's LED thread):
  about 20 of the 36 wakeups a second at idle. Measure off the cable before patching either.
- **Noise cancelling:** the ambient filter Walkman One removed, and whether the DAC EQ and the
  linear amp interact with NC.
- **DSEE AI**, and the SensMe channel id → name table.
- **Wi-Fi.** The MT8590 has a Wi-Fi radio and the player ships its firmware
  (`/system/etc/firmware/WIFI_RAM_CODE_8590`); Sony's kernel leaves out the driver and `cfg80211`.
  **It works:** built from Sony's own kernel source, an NW-A55 scanned, joined a WPA2 network and
  downloaded at about 8 Mbit/s (2026-11-04). It is now the opt-in install option **Device ▸ Wi-Fi**
  with **Settings ▸ Wi-Fi**: clock sync, ListenBrainz, an update check, lyrics and album-art
  fetch, internet radio (MP3, AAC, HLS) and a phone remote with upload
  ([`wifi/README.md`](../wifi/README.md)). Open: WPA3 on a real WPA3 network, the battery cost,
  internet radio over Bluetooth, HLS playlists in byte ranges, adb over
  Wi-Fi, and streaming services.
- **AirPlay receiver.** shairport-sync (its own licence, ALAC and an mDNS responder built in) with
  its `stdout` output into the same path internet radio plays through (jack, or Bluetooth at
  44.1 kHz, which is AirPlay's own rate). AirPlay 1 built and answering on the player. AirPlay 2
  built (`wifi/build-airplay2.sh`: shairport-sync with nqptp started as root by the Wi-Fi helper
  for ports 319/320, then dropping to the app's user); not yet tried from an iPhone.
- **Playing on network speakers.** Built: **Settings ▸ Wi-Fi ▸ Speakers** casts Up Next to any
  UPnP/DLNA media renderer (Sonos, network AV receivers, smart TVs, Kodi; SSDP, AVTransport,
  RenderingControl) and any Google Cast device (mDNS, Cast v2 over TLS, the Default Media
  Receiver), each song's own file served by the player. The UPnP side has played on a real Sonos
  One (2026-11-11); Google Cast has only met a simulated device. Reports from other speakers are
  wanted. Open: hi-res files beyond what a speaker takes (Sonos
  stops at 24-bit/48 kHz, 16-bit on S1, and plays no DSD) are skipped rather than converted; the
  player's live output (radio, Cinder's sound effects) is not cast; AirPlay speakers need AirPlay
  sending (RAOP), not built.
- **Wireless sync.** Built: **Share the drive** (Settings ▸ Wi-Fi ▸ Options) serves the drive
  over WebDAV, which Windows and macOS map as a drive, and Flint syncs to that as to the cable.
  The SD card is a second address (`…/<code>-sd`), mapped as a second drive. Open: folder COPY
  within the share.
- **The player as a network speaker.** Built: **Play to this player** (Settings ▸ Wi-Fi ▸
  Options) is a UPnP/DLNA media renderer that plays what a controller sends through the internet
  radio's decoders (MP3, AAC, FLAC, WAV). Open: pause that holds the place, seeking, and the
  controller's volume slider.
- **Playing from a music server.** Built: **Settings ▸ Wi-Fi ▸ Media servers** finds UPnP/DLNA
  media servers (MiniDLNA on a NAS, Jellyfin, Plex, Emby, Serviio, Kodi), browses their folders and
  plays a song and the rest of its folder through the internet radio's decoders, with Now Playing,
  the transport keys and search. Open: ALAC and AAC in MP4 (listed, not played, unless the server
  also offers MP3 or WAV), the folder in Up Next, seeking, and a pause that keeps its place past five
  minutes. Reports from real servers are wanted.
- **USB audio out to an external DAC.** Sony's player app has USB-host audio output code
  (`UsbHostDevice`, DSD output mode); nobody has tried it with a host cable and a DAC.
- **`cinder-rescue` on Linux and macOS.** It builds for both (libusb) but has only run on Windows.
  A `cinder-rescue dump` of your player (read-only) and a `verify` of it is the useful report.
  Results so far, licences and open questions:
  [`RESEARCH_other_repos_backup_2026-10.md`](RESEARCH_other_repos_backup_2026-10.md).

**Other models** (ZX300, WM1A/Z, A40, A30): start from antiheroriot's ZX300 branch as a pull
request. No code needed to help: if your player has adb (Walkman One turns it on), a map of it is
the first step. `python3 tools/device_map/device_map.py` reads it over adb without changing
anything, scrubs the serial number and addresses, and writes a folder to attach to an issue; the
steps are in [cinder-sony-analysis](https://github.com/superwilso/cinder-sony-analysis#map-your-own-player--nw-a40-nw-a30-and-others).
The harness then boots Cinder's shell on it and lists every path Cinder expects that your model
does not have. The installer reads the player's model: it installs on the A50 series and, for testing, the A30
series and the ZX300 on Walkman One, and stops on any other before it changes anything.

**Translations:** [`LOCALIZATION.md`](LOCALIZATION.md) has the workflow. Every translation has to
draw from the bundled fonts; a test checks it.
