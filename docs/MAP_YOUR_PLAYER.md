# Map your player

For anyone with a Sony Walkman Cinder does not run on yet (NW-A40 series, WM1A/Z) who
would like to help. You do one thing; the maintainer works from what it produces. Nothing is
installed, and the player is not changed.

**Do not install Cinder on these players**, only survey them. The installer reads the player's
model from `ro.model.number` in `/system/build.prop` and stops, changing nothing, on anything but an
NW-A50 or NW-A30 series player or an NW-ZX300. An NW-A30 series player or a ZX300 on Walkman One
installs for testing: see the README's player table.

## What you do

1. **Back up first** with [wbrt](https://github.com/unknown321/wbrt). Cinder's survey changes
   nothing, but it runs through Sony's updater, and a backup is the one thing that undoes anything.
2. Download the latest `cinder-installer` from the Releases page and start it (on Windows:
   right-click, **Run as administrator**; on Linux: with `sudo`). Plug the player in as a drive
   (USB storage mode). Its page opens in your browser.
3. Choose **Survey your player** (on the first screen, or the last card once a player is connected).
4. **Start the survey.** The player restarts into Sony's updater, reads its system files and starts
   again as it was, in about two minutes. Leave the cable in. When its drive is back the page saves
   the result by itself.
5. Optional, **Map the running player**: needs adb. Walkman One turns adb on by itself; get Google's
   [SDK Platform-Tools](https://developer.android.com/tools/releases/platform-tools) and unzip the
   `platform-tools` folder next to the installer. About ten minutes.
6. Open `cinder-survey-summary.txt` inside **`cinder-survey.zip`** (on the Desktop on Windows,
   otherwise the folder you started the installer from) and look. Then attach the zip to a
   [new issue](../../../issues/new/choose) and say which player and firmware you have.

Without the page: `cinder-installer --survey`, wait for the player to restart, run it again. The
second run also maps the running player if adb sees it. `--survey-full` also copies a few of Sony's
audio, Bluetooth and USB libraries (in the page: a tick box). Do that only if the maintainer asks:
they are Sony's files and an issue is public.

## What it collects, and what it cannot see

It reads the player's `/system`: firmware properties, the model name, the list and SHA-256 of
Sony's libraries and programs, text configs (`asound.conf` and similar), the kernel version, the
CPU, the partition sizes and the model key (a constant of the model, not of your player). It
removes MAC addresses, serial numbers and network names before it writes anything, and the
installer checks again before saving.

The updater cannot see the running player (processes, sockets, sound devices, sysfs, FM, Wi-Fi,
the charger). That is the optional live map, in the zip's `live/` folder: the same read-only
collection as `tools/device_map/device_map.py`, with the same scrubbing and leak check.

## For the maintainer

- The package is `cinder-home/deploy/survey.sh` packed by `cinder-home/tools/pack_upg.sh`
  (`cinder_survey[.nw-wm1a].upg`); the installer side is `installer/src/survey.rs` (updater survey) and
  `installer/src/livemap.rs` (live map over adb). The map has no `SUMMARY.md`; `summary()` in
  `device_map.py` writes one from the unzipped `live/` folder.
- Test: `cinder-home/tools/test_survey.sh` runs the script against a fake player and checks it
  reads only, scrubs, and reports. `KEEP_TAR=<file>` keeps the archive;
  `CINDER_SURVEY_TAR=<file> cargo test real_script -- --ignored --nocapture` runs it through the
  installer's reader and fit report.
- The model gate: Walkman One gives every model the WM1A's key, so the key cannot tell them
  apart. `ro.model.number` can (`NW-A50Series`, `NW-A30Series`; found by the NW-A36 survey, #68).
  `install_cinderhome.sh` reads it before any write (`cinder-home/tools/test_model.sh`), and
  `cinder-kernel.sh` reads it again before it writes the boot partition. Both also read
  `ro.product.board`: `BBDMP3_linux` is the ZX300's and is never taken as another player, and a ZX300
  needs that one or Walkman One's `BBDMP2_linux`. An A50 is `NW-A50Series` on `BBDMP5_linux` or
  `BBDMP2_linux`; a model number or board that is missing or does not agree is refused, and so is
  a board number (`/sys/module/icx_pm_helper/parameters/icx_bid2`) other than an A50's 0.
- Only the two keys Cinder already packages are supported; the installer refuses any other and shows it. A stock A30-series player needs a
  package sealed for its own key; Wampy says its stock firmware is unusable, so Walkman One is the
  route.
