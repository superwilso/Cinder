# Map your player

For anyone with a Sony Walkman Cinder does not run on yet (NW-A30/A40 series, ZX300, WM1A/Z) who
would like to help. You do one thing; the maintainer works from what it produces. Nothing is
installed, and the player is not changed.

## What you do

1. **Back up first** with [wbrt](https://github.com/unknown321/wbrt). Cinder's survey changes
   nothing, but it runs through Sony's updater, and a backup is the one thing that undoes anything.
2. Download the latest `cinder-installer` from the Releases page and run it from a terminal
   (administrator on Windows, root on Linux):

   ```
   cinder-installer --survey
   ```

   Use the player in mass-storage mode (plugged in as a drive). The installer stages a read-only
   package and tells the player to restart into its updater. The player drops off USB for a
   minute or two and starts again as it was.
3. When the player is back and shows as a drive, run **the same command again**:

   ```
   cinder-installer --survey
   ```

   It reads what the player wrote, checks it for anything personal, prints a report and saves two
   files (on the Desktop on Windows, otherwise the current folder): `cinder-survey.tar` and
   `cinder-survey-summary.txt`.
4. Open `cinder-survey-summary.txt` and look. Then attach both files to a
   [new issue](../../../issues/new/choose) and say which player and firmware you have.

`--survey-full` also copies a few of Sony's audio, Bluetooth and USB libraries. Do that only if the
maintainer asks: they are Sony's files and an issue is public.

## What it collects, and what it cannot see

It reads the player's `/system`: firmware properties, the model name, the list and SHA-256 of
Sony's libraries and programs, text configs (`asound.conf` and similar), the kernel version, the
CPU, the partition sizes and the model key (a constant of the model, not of your player). It
removes MAC addresses, serial numbers and network names before it writes anything, and the
installer checks again before saving.

It cannot see the running player: which processes and sound devices exist, FM, Wi-Fi, the
charger. If your player has adb (Walkman One turns it on), the second step is
`python3 tools/device_map/device_map.py` from a copy of this repository. See the
[cinder-sony-analysis](https://github.com/superwilso/cinder-sony-analysis) guide.

## For the maintainer

- The package is `cinder-home/deploy/survey.sh` packed by `cinder-home/tools/pack_upg.sh`
  (`cinder_survey[.nw-wm1a].upg`); the installer side is `installer/src/survey.rs`.
- Test: `cinder-home/tools/test_survey.sh` runs the script against a fake player and checks it
  reads only, scrubs, and reports. `KEEP_TAR=<file>` keeps the archive;
  `CINDER_SURVEY_TAR=<file> cargo test real_script -- --ignored --nocapture` runs it through the
  installer's reader and fit report.
- A model gate (refusing to install on an unlisted model) needs a way to tell models apart
  first: under Walkman One the key is the WM1A's on every model. The survey is how to find one.
- Only the two keys Cinder already packages are supported. A stock A30-series player needs a
  package sealed for its own key; Wampy says its stock firmware is unusable, so Walkman One is the
  route.
