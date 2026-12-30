# Cinder

[![ci](https://github.com/superwilso/Cinder/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/superwilso/Cinder/actions/workflows/ci.yml)
[![release](https://img.shields.io/github/v/release/superwilso/Cinder?include_prereleases&sort=date&filter=v*)](https://github.com/superwilso/Cinder/releases)
[![downloads](https://img.shields.io/endpoint?url=https://raw.githubusercontent.com/superwilso/Cinder/badges/downloads.json)](https://github.com/superwilso/Cinder/releases)
[![license](https://img.shields.io/badge/license-PolyForm%20Noncommercial-blue)](LICENSE)

### **A replacement music player/firmware for the Sony NW-A50 series.**
It replaces Sony's music app and keeps Sony's audio services, effects and DAC path
underneath. Install it from a PC over USB, Sony's app remains backed up and starts back up automatically if Cinder doesn't run

<p align="center">
  <img src="docs/screenshots/now-playing.png" width="220" alt="Now playing">
  <img src="docs/screenshots/up-next.png" width="220" alt="Up Next queue">
  <img src="docs/screenshots/library-albums.png" width="220" alt="Album library">
</p>

## What you get

- **Faster:** The whole app takes up around 10 MB
- **Wi-Fi:** Unlocks the MediaTek's full capabilities bringing the A50 up to speed with the android DAPs
- **A Queue:** Heavily inspired by Apple's queue implementation, with some other added niceties
- **Bluetooth Unlocked:** FM radio, USB DAC and AAC all unlocked over BT with improved codec support and all of Sony's features still included
- **All of Sony's sound features:** DSEE HX and DSEE AI, VPT, Clear Phase, DC Phase Linearizer,
  Vinyl Processor, Clear Bass, the 10-band EQ and tone control, an EQ in the DAC chip itself, named presets (system, album or song) and your own volume curve
- **Better battery:** With the screen off, Cinder powers the display hardware down and lets the chip
  reach its deepest idle state.
- **Extras:** Scrobbler, lyrics, Moods (mixes and similar songs, sorted on your PC by
  [Flint](https://github.com/superwilso/flint)), themes and colour palettes ([share and download them](https://superwilso.github.io/cinder-themes/)).
- **Your layout:** Open on Now Playing, the Library or Places. Seven themes (Cinder, Nocturne,
  Terminal, Clock, Big Art, Ledger and Paper Soft), two text sizes (Big and Huge), a Now Playing
  toolbar you choose, and a pull-down panel for quick settings.
- **Your language:** Menus in English and Simplified Chinese, and song names in Arabic, Persian,
  Hebrew, Hindi and Marathi, each chosen in the installer. There is a
  [guide](docs/LOCALIZATION.md) for adding another.
## Screenshots

The screens, from Now Playing to the installer: [`docs/SCREENSHOTS.md`](docs/SCREENSHOTS.md).
## Status

I use Cinder daily, but I tend to update over adb so some updater bugs might slip past me. Every [`CHANGELOG.md`](CHANGELOG.md) entry says whether
it has run on hardware (*device-verified*). Per-feature state: [`cinder-home/STATUS.md`](cinder-home/STATUS.md).

**Known issues and limitations**

- **v0.3.9 doesn't start after a fresh install** ([#16](../../issues/16)). Install any newer
  release over it.
- **Bluetooth receiver mode (Walkman as a speaker) is experimental.** It has played from a Windows
  PC and from iPhones. A phone's sound can stall, and Cinder then restarts the player
  ([#64](../../issues/64)).
- **Experimental options**: the faster kernel and the low-latency USB DAC (both off unless you tick them), Wi-Fi,
  FM recording, ATRAC playback and the macOS installer. Each one's state is in [`cinder-home/STATUS.md`](cinder-home/STATUS.md).
- **One test unit.** Other NW-A50-series models share its firmware but haven't been tried.
- **macOS is experimental.** Owners have installed with the macOS installer, but I have no Mac to test it on. Please get in contact if you have one and want to help with development!

## Supported players
| Model | Firmware| Status |
|---|---|---|
|NW-A50| Stock, Walkman One and Wampy| **Supported.** Cinder will install over the top of any combination of the three. Specific tested version are 1.02 stock and 3.02 W1. See ([Walkman One](#walkman-one)) for any quirks.
|NW-A30 series (A35, A36, A37)| Walkman One | **Testing (pre-release).** An NW-A35 and an NW-A36 owner have installed it; on the A36, FM and Wi-Fi work ([#68](../../discussions/68)). The installer leaves out the two parts built for the A50's board (the faster kernel and the low-latency USB DAC) and adds a fix that lets the FM tuner register. Please send the install log. Stock A30 firmware uses another package key, so the installer only reaches an A30 that runs Walkman One.
|NW-ZX300 | Walkman One | **Testing.** Runs on one 64 GB player, installed over adb: screen, touch, buttons, both jacks, native DSD, USB-DAC and early suspend work. Bluetooth pairs and plays, but Connect waits while an earlier request is still on the air (63 s in the one log read). Suspend to RAM has not been tried. The installer leaves out the kernel, FM (it has no tuner), Wi-Fi, the low-latency USB DAC and everything that goes into Sony's services, and keeps the player's own volume table. A stock ZX300 uses another package key, so the installer only reaches one that runs Walkman One. Please send the install log.
|A40, WM1A/Z, DMP-Z1| Any | **Unsupported.** The installer stops before it changes anything. Run **Survey this player** instead (read-only, see [`docs/MAP_YOUR_PLAYER.md`](docs/MAP_YOUR_PLAYER.md)) and open an issue with the result. See ([Help Wanted](#help-wanted)).

A [device report](../../issues/new/choose) for a row marked "should work" or "not tried" helps,
whether it works or not.

### Help Wanted

I only have an NW-A55, so Cinder only gets tested on an A55. If you have one of these and don't
mind trying test builds, please [open an issue](../../issues/new/choose) and say what you have:

- **An NW-A30 series player** (A35, A36, A37) on Walkman One. It installs and runs; more reports
  of what does and does not work are needed.
- **An NW-ZX300** on Walkman One. It has run on one player; a first install with the installer, and
  the 3.5 mm jack beside a 4.4 mm plug, are what most need a report.
- **An NW-A40 series player** (A45, A46, A47). Cinder does not install on it yet: run **Survey this
  player** and attach the result.
- **A Mac.** The macOS installer is experimental: an update, with and without a microSD card, is
  what most needs a report.

You don't need to be able to code: installing a build, describing what happens, and attaching
`cinderhome.log` is the whole job. Back up with [wbrt](https://github.com/unknown321/wbrt) first.

## Installing

> [!WARNING]
> **First, back up your player with [wbrt](https://github.com/unknown321/wbrt)** (Windows only), and keep the
> file. If a player won't start any more, that backup is what brings it back.

[`install.md`](install.md) or  [`UNINSTALL.md`](UNINSTALL.md).

### With Wampy installed

You don't need to uninstall Wampy first. Wampy is left alone but will not show up while Cinder is installed. For mono and soundscapes the `preload` install option loads Cinder's library into Sony's sound service after Wampy's, and Wampy's library still loads. Cinder will stand down on scrobbling if wampy's scrobbler is detected so no doubling up by accident.



### If something goes wrong

- **Boot with the USB cable connected** → Sony's player. Needs no filesystem. (The first boot after
  an install ignores the cable once.)
- **A file named `cinderhome_off` on the drive** → Sony's player until you delete it.
  `cinderhome_clear` clears a latched failure and tries Cinder again.
- **A build that fails to start** reverts to Sony's player by itself after four boots.
- **A player that doesn't start at all** still has MediaTek's download mode, before any of its
  software: restore your wbrt backup, or put back just the broken partitions with
  `cinder-rescue restore`.

Read [`RECOVERY.md`](RECOVERY.md) **before** you need it. Attach `cinderhome.log` (root of the
drive) to any issue.

### Walkman One

Walkman One changes the key Sony's updater accepts, and the installer asks the player for its key and
writes the package that key opens. Everything in Cinder works there except:

- **VPT Surround, Clear Phase and DSEE AI** aren't in Walkman One's sound library. Cinder shows
  them as unavailable rather than letting a tap do nothing.
- **Clear Bass** isn't in Walkman One's sound effects either. The install option *Clear Bass
  (Walkman One 3.02 only)* puts it back, in place of the DC Phase Linearizer.
- **Noise cancelling** (Sony's NC earphones): Walkman One never starts Sony's noise-cancelling
  engine, so Cinder starts it when you switch NC on. Ambient sound isn't available: Walkman One
  removed its filter.
- **Other versions** of Walkman One haven't been tried.

#### Other quirks and notices:
- **Sound:** Walkman One's plus modes are in Cinder's
  *Sound signature* option. Its other tunings are other
  models' firmware and can't be replicated. Measured at the jack, neither changes the signal ([unknown321's measurements](https://github.com/unknown321/wampy/blob/master/MAKING_OF_VOLUME_TABLES.md#there-is-more)).
- **Volume curve:** Cinder removes Sony's regional volume limit by default; the *Headphone volume
  curve* option **Sony, with region limit** keeps it. **Smooth (NW-WM1A)** is a choice there too, if
  you supply Sony's table file ([how](install.md#the-volume-curve-tables)).
- **Reverting to stock first** works; Cinder installs on stock 1.02. If it then doesn't start,
  you're on v0.3.9 ([#16](../../issues/16)): use a newer release.

Teardown of Walkman One: [`analysis/RE_walkmanone_extract.md`](analysis/RE_walkmanone_extract.md).

## Contributing and building

Issues and pull requests are welcome. **The most useful contribution is a device report:** run one
item from [`docs/DEVICE_CHECKLIST.md`](docs/DEVICE_CHECKLIST.md) and post the result, pass or fail.

Designing a palette, a screen or a whole style? Start with
[`docs/DESIGN_GUIDE.md`](docs/DESIGN_GUIDE.md).

[`CONTRIBUTING.md`](CONTRIBUTING.md) 

Docs index: [`docs/README.md`](docs/README.md).

| Path | Contents |
|---|---|
| `cinder-home/` | The C++ Home app: lifecycle, watchdogs, glue to Sony's services, the LDAC bridge, the installer payload |
| `player/` | The Rust app (`cinder-app5`, with `cinder-ffi` for v0.4), the screens (`cinder-ui`), the library reader, and host tools that render screens to PNG |
| `installer/` | The end-user installer (Windows GUI and text UI), dependency-free Rust |
| `rescue/` | `cinder-rescue`: back up, verify and restore the eMMC over MediaTek's download mode |
| `cinder-aac/` | The Bluetooth AAC encoder option |
| `analysis/`, `docs/` | Reverse-engineering notes, audits and plans |

UI work can be rendered with: `cd player && cargo run --release -p cinder-host -- --v5 cinder`

**The device build needs a matched cross toolchain; see [`install.md`](install.md) and
[`CLAUDE.md`](CLAUDE.md) Parts A–D.**

## Related projects

| | |
|---|---|
| [Wampy](https://github.com/unknown321/wampy) | Skinnable replacement UI for the whole MT8590 Walkman family. Its `MAKING_OF` write-ups mapped this platform first. |
| [wbrt](https://github.com/unknown321/wbrt) | Full eMMC backup and restore. Brick insurance for everything here. |
| [Walkman One](https://www.mrwalkman.com/) | Sony's player with region and feature locks removed. |
| [Rockbox `nwztools`](https://github.com/Rockbox/rockbox/tree/master/utils/nwztools) | `.UPG` packing, per-model keys and the NVP map. |
| [scrobbler](https://github.com/unknown321/scrobbler) | On-device Last.fm scrobbling. If installed, Cinder's scrobbler steps aside. |
| [Flint](https://github.com/superwilso/flint) / [Sony-sync](https://github.com/superwilso/Sony-sync) | The developer's PC sync tools. Flint sorts music into Moods and syncs likes and scrobbles. |
## About
> This is a personal project that was made for myself. If people want to tweak it and adapt it to
> their own use, please do, but I can't promise features or support in the future. Raise issues in the issues
> section if you find them **Back up before you install**
> ([how](#installing)), and if you have the time and skill, please contribute pull requests.
>
> I have deliberately not included any way to sponsor or pay for this project. I want it to be free,
> and I don't want the obligation for support that comes with payment; as I said, I made this for me.
>
> I am aware that using AI to create this is an unpopular decision, but I do not have the time or
> skill to make it in a "morally correct" way. Every feature that is added is based on whether I think
> it will be useful, helpful or if it is requested. This project came from me wanting something that
> didn't exist to the level I wanted it at the time.
>
> I do hope in time a community will form around this project and that people will support it and use
> it in every way that they want to. I hope Cinder does what you want it to; if not, make a request!
> The best way to support it is to test, give feedback and patch.
>
> **Cinder is still in testing and development, whatever GitHub's labels say. Updates are always
> being pushed (at the moment at least).**


## License

Cinder is free to use, change and share for any non-commercial purpose: your own player, study,
hobby projects, clubs and charities. Selling it, or building it into something you sell, is not
allowed. The terms are the [PolyForm Noncommercial License 1.0.0](LICENSE). Releases up to v0.3.18
were MIT, and those copies stay MIT; contributions made before the change keep their MIT notice.

Bundled fonts are SIL OFL 1.1 (`*-OFL.txt` beside each). The fdk-aac encoder that the `bt-aac`
option installs has its own licence ([`cinder-aac/NOTICE.fdk-aac`](cinder-aac/NOTICE.fdk-aac)). The repository
contains no Sony code or artwork; the reverse-engineering notes describe interfaces only. Rockbox's `nwztools` (GPL) is used as an external tool, not vendored.

Not affiliated with or endorsed by Sony. "Walkman" and "SensMe" are Sony's marks.

Much of the reverse engineering, documentation and code was written by AI (If you couldn't tell), supervised and
checked by me. 
