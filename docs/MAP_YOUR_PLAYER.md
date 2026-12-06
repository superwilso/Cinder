# Map your player

For anyone with a Sony Walkman Cinder does not run on yet (NW-A30/A40 series, ZX300, WM1A/Z) who
would like to help. You do one thing; the maintainer works from what it produces. Nothing is
installed, and the player is not changed.

**Do not install Cinder on these players**, only survey them. Walkman One gives the A30, A40 and
A50 series the same model key, so the installer cannot yet tell them apart and would not stop you.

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
- A model gate (refusing to install on an unlisted model) needs a way to tell models apart
  first: under Walkman One the key is the WM1A's on every model. The survey is how to find one.
- Only the two keys Cinder already packages are supported; the installer refuses any other and shows it. A stock A30-series player needs a
  package sealed for its own key; Wampy says its stock firmware is unusable, so Walkman One is the
  route.
