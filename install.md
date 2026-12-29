# Install — build, flash, and iterate on Cinder for the NW-A55

**If you just want to run Cinder, read [§A](#a-the-easy-way--the-installer) and stop there.**
Everything after it is for building from source: from a fresh Linux box to a device running
Cinder, then the fast adb iteration loop. For that, read [§2 First-time
install](#2-first-time-install) once and [§4 Iterate via adb](#4-iterate-via-adb)
forever after.

> **Read [`RECOVERY.md`](RECOVERY.md) before flashing anything.** This device
> has no public DFU/EDL recovery path — a bad flash means a full `wbrt` eMMC
> restore. Cinder's safety model (bad-boot counter, crash supervisor, escape
> ladder ordered so each rung depends on strictly less than the one it rescues)
> exists because of a real brick during development.

---
## TLDR:
1. **Back up the player with [wbrt](https://github.com/unknown321/wbrt)**. 
  Cinder's own `cinder-rescue` (on
   [Releases](../../releases)) can take a second backup and repair just the partitions a boot loop
   broke ([`RECOVERY.md`](RECOVERY.md) Step 3), but it has only run on my player, so keep the wbrt
   backup too.
2. Download the installer from [Releases](../../releases):
   - **Windows:** `cinder-installer-windows-x64.exe`. Accept the administrator prompt; the last step
     needs raw drive access.
   - **Linux:** `cinder-installer-linux-x64`, run with `sudo`.
   - **macOS** (experimental): `cinder-installer-macos`, run with `sudo`.
3. Connect the Walkman in USB mass-storage mode, run the installer, choose **Install** and your
   options. The player reboots into its updater, installs, and starts Cinder. **Leave the cable in
   until it does.**

The installer also has **Update** and **Uninstall** (restores Sony's app; music
and settings are untouched).
The `.exe` is unsigned; check it against `SHA256SUMS` on the release.

**Want to try what's coming?** The [edge](../../releases/tag/edge) pre-release is an untested build
of the newest commit, published now and then between releases. It installs the same way, it can be
broken, and running the latest release's installer puts you back. Mention the version it prints
(`…-edge.<commit>`) when you report something.

## A. The easy way — the installer

Download **`cinder-installer-windows-x64.exe`** from the
[latest release](../../releases/latest). Connect the Walkman by USB in **mass-storage mode**, so
it shows up as a drive, and run it. Windows asks for administrator rights (the last step needs
them), and the installer opens in your web browser: it tells you what is on the player, what each
option does, and what will happen before anything does. It works offline and loads nothing from the
internet; the page is served by the installer to your computer alone.

`cinder-installer-linux-x64` is published alongside it and opens the same page, looking for the
player under `/media`, `/run/media`, `/mnt` and `/Volumes` — **run it with `sudo`**, because the
final upgrade command is a raw SCSI passthrough. The page opens in your own browser, as you.

`cinder-installer-macos` (Apple silicon and Intel) is **experimental**, though people have
installed with it on Intel Macs. It is unsigned, so in Terminal, from the folder it downloaded to
(the same page then opens in your browser):

```sh
xattr -d com.apple.quarantine cinder-installer-macos
chmod +x cinder-installer-macos
sudo ./cinder-installer-macos
```

If it stages the files but cannot send the last command, finish on Linux or Windows; see
[the platform note](#a1-what-actually-triggers-the-update) below.

The installer carries everything it needs inside the one file: the device binaries, the component
catalogue and both `.UPG` packages. **No separate download, no WSL, no usbipd, no driver install,
and no network connection.**

#### Checking a download

Every release has `SHA256SUMS` and a GitHub build attestation for each file. Next to the downloads:

```bash
sha256sum -c --ignore-missing SHA256SUMS                          # Linux, macOS
gh attestation verify cinder-installer-windows-x64.exe -R superwilso/Cinder
```

On Windows, `Get-FileHash .\cinder-installer-windows-x64.exe -Algorithm SHA256` and compare it
with the line in `SHA256SUMS`. The checksums say the file is intact; the attestation (GitHub CLI
2.49 or later) says it was built by this repository's release workflow from the tagged commit, and
an uploaded replacement cannot fake it. The player files inside (`cinder-payload.tar.gz`) are built
on GitHub from the same tag and checked byte for byte against `cinder-home/dist/PAYLOAD.sha256`.

The Windows `.exe` is **unsigned**, so SmartScreen warns about an unknown publisher. That is what
any unsigned program gets, not evidence either way; the checks above are the evidence.

### A.0 Install, update, uninstall

Started with no options — a double-click, or `sudo ./cinder-installer-macos` — the installer opens
a page in your browser, on every OS. With an option (`--update`, `--yes`, a drive) or with
`--console` it is the text interface instead. Both drive the same code. Pictures of the page:
[docs/SCREENSHOTS.md](docs/SCREENSHOTS.md#the-installer).

The page offers what the player's state calls for: Install, or Update to the version the installer
carries (it reads the version the player actually runs, from `cinder_running.txt`, which Cinder
writes at each start), and **Fix a problem**: start Cinder again after it failed to start, use
Sony's player once or until you say otherwise, save a report for a bug, tidy up old install files,
or remove Cinder. Those are the same files RECOVERY.md describes making by hand.

**Install** shows the component picker, stages what you chose, and flashes. The last page,
Device, also has **Build**: keep **Stable**, which is for almost everyone. **Developer** is the same
player with a USB command line (adb) and test tools, for helping find a bug when someone asks you
for it; anyone with a USB cable can run commands on a player with it. **Update** keeps whichever
you chose.

**Update** is the same mechanics — the device-side installer is idempotent, and re-running it is
how a new build lands — with one difference that matters: it reads
`cinder_components.conf` back off the player and starts from *your* answers rather than the
catalogue defaults. Without that, every update silently reset a customised install.

**Uninstall** stages `cinder_home_uninstall.upg` as `NW_WM_FW.UPG` and nothing else, so the player
restores Sony's launch config from the backup the install made and deletes Cinder's binaries. Your
music, playlists and settings on the data partition are untouched. It is a no-op on a device that
never had Cinder, so running it to be sure is harmless.

### A.0.1 How it knows what is on the player

It reads the device's own records. The storage root a Walkman exposes over USB **is** the device's
`/contents`, so `install_cinderhome.sh`'s log and the component conf it read are both plain files
on the drive the host has just mounted — no agent, no handshake, nothing to install first.

The log is append-only across every install and uninstall the player has ever run, so the
installer reduces it to the **last** session and reports one of four states:

| | |
|---|---|
| Cinder is installed | The last package was an install and the device's final sanity gate passed. |
| Cinder was removed | The last package was the uninstaller; the player is on the stock UI. |
| The last install aborted safely | The sanity gate failed and the device reverted `.appcfg` to stock. That is the **safe** failure — the player boots — but Cinder is not running, and it is reported as a failure rather than a tick. |
| The last package did not finish | A banner with no terminator: interrupted, or still in flight. |

**Update** is only offered for the first and last of those. On the other two there is nothing to
update and a fresh install is the only correct action.

### A.0.2 From the command line

Every action has a flag, so the whole thing scripts:

```
cinder-installer --install            # pick components, stage, flash
cinder-installer --update             # keep the choices already on the player
cinder-installer --uninstall          # restore the stock Sony player
cinder-installer --dry-run            # walk the whole flow, write nothing, flash nothing
cinder-installer --gui --dry-run      # ...in the page, writing nothing
cinder-installer --clean              # delete staged payload files left in the drive root
cinder-installer --check              # ask GitHub whether a newer release exists
cinder-installer -y                   # no questions: saved-or-default answers, then go
cinder-installer --console            # the text interface instead of the page
cinder-installer D:\                  # name the player instead of searching for it
```

With no action given it does what the player's state implies: update what is there, install what
is not. **Removal is never implied** — it is only ever done when asked for by name.

`--dry-run` walks the entire flow — finds the player, reads its state, applies the component
selection, resolves the plan and reports every file with its size — and **writes nothing and
flashes nothing**. It is safe to point at a real, connected Walkman. Use it to try the interface,
or to see exactly what an install would do before letting it. `--gui --dry-run` does the same in
the page, which says it is in practice mode.

`--clean` removes the payload files a previous install left in the storage root. The device's own
installer prints *"left staged binary at /contents/cinder-home (safe to delete once cinder-home is
confirmed)"* and nothing has ever deleted them, so they accumulate a few MB per install in the
root of your music drive. It is never automatic: those files are the fallback if a flash has to be
repeated, and "confirmed" means *after the player has booted into it*, which only you can judge.
`cinder_components.conf` is deliberately **not** swept up with them — it is the record of your
component choices and the thing an update reads back.

`--check` is the only part of the program that touches the network, it only runs when asked, and
it changes nothing: the installer carries its own copy of Cinder, so a newer release means
downloading a newer installer. Everything else works with no connection at all.

### A.0.3 The component picker

The page lists every option with its explanation and, under it, what it changes on the player.
An option that needs another (AAC over Bluetooth needs "Mono and soundscapes over music") switches
that one on with it and says so. In the text interface each option is explained once, then
listed: type a number to switch it on or off (or to step through its choices), `?6` to read about
item 6 again, `i` to install (or `u` to update).

```
  Cinder install  (channel: stable)
  player: D:\
  ------------------------------------------------------------
    1  [x]  FM radio: signal meter and fast scan
    2  [x]  Charger details on the battery screen
    3  [x]  Library search (new)
    4  [x]  Audiobooks (new)
    5  [x]  Scrobble log (for Last.fm)
    6       Headphone volume curve: Sony standard (default)
    7       Sound signature (Walkman One modes): Sony standard (default)
    8  [x]  Mono and soundscapes over music
  ------------------------------------------------------------

   <number> switch on/off or change   ?<number> read about it   i install   q quit
```

Every word of it comes from [`cinder-home/deploy/components.conf`](cinder-home/deploy/components.conf).
To change what an option says, change it there; the reasons behind each option are kept there too,
as `#` notes the installer never shows.

It finds the player on its own; if you have several drives it asks.

Then leave it alone. It stages the files, tells the player to reboot into its updater, and the
player applies the package and restarts by itself. **It drops off USB while it works — that is
expected.** Leave the cable in and do not touch it until it comes back.

The installer only copies files. The firmware write is done by the player's own updater, which is
what keeps this program unable to brick anything by itself. Every file it writes is **read back
and compared** before anything is triggered — a short write to a FAT32 volume otherwise becomes a
truncated `.UPG` that the updater runs anyway, surfacing on the player rather than on the PC where
it could still be fixed.

### A.1 What actually triggers the update

**Nothing on the player does.** This generation has no update entry in its own menus — not under
Settings, not anywhere. The upgrade is always triggered by the host over USB, and it is one
12-byte vendor SCSI command that tells the player to reboot into its updater and look for
`NW_WM_FW.UPG` on the data partition.

| Host | How the command is sent | Needs |
|---|---|---|
| Windows | The installer sends it directly (SCSI pass-through on the drive's volume handle) | **Run as administrator** — Windows grants raw volume access to nothing less |
| Linux | The installer sends it directly (`SG_IO`), the same command `tools/flash.sh` ends with | `sudo` |
| macOS (experimental) | macOS refuses SCSI passthrough for a mounted disk, so the installer unmounts the volume (`diskutil unmountDisk`), takes the player's USB interface from macOS's driver, and sends the same command as raw USB mass storage (`installer/src/bot.rs`) | `sudo`; if macOS will not let go of the interface, finish on Linux/Windows |

> Until v0.3.1 the Windows installer sent this command by launching **Sony's own
> `SoftwareUpdateTool.exe`**, which it carried inside itself. It sends the command directly now.
> The visible difference is the UAC prompt at startup: raw access to the player's drive is a right
> Windows does not give an ordinary process, and the installer asks for it up front rather than
> staging every file and then failing at the last step.

> Until v0.1.9 this document told you to eject the drive and pick
> **Settings ▸ Device Settings ▸ Update** on the player. **That menu does not exist**, on any
> platform — and the published Linux binary exited immediately with "must be run as the Windows
> release .exe" before it staged anything. If you followed either, nothing was installed.

To go back to stock, copy `cinder_home_uninstall.upg` to the storage root as `NW_WM_FW.UPG` and
trigger the update the same way — the installer does this for you, or `tools/flash.sh uninstall`
does it from a development checkout. Cinder never modifies the stock Qt binary — only its 78-byte
`.appcfg` launch config, and the original is kept alongside as `.appcfg.real`.

### What the components are

**Part of every install** — not offered as choices since 2026-09-12, because turning any of them off
removes something the player cannot do without (`components.conf` explains the decision):

| helper | what it is for |
|---|---|
| `cinder-power` | Power off / Restart. Sony's power service can't serve those while Cinder is the Home app — its shutdown barrier waits on an ACK Cinder never sends — so a small helper calls `reboot(2)`. |
| `cinder-msc` | USB mass storage, i.e. putting music on the player over USB. Both privileged steps are root-only. |
| `cinder-umount` | Releases `/contents` during that handoff. |
| `cinder-clock` | Setting the clock. Nothing in Sony's libraries exposes a clock setter, so the kernel is the only route and that needs `CAP_SYS_TIME`. |
| `cinder-voltable` | Loads the chosen volume curve at every boot. With `voltable` set to `region` it is never run. |

**The choices** — the name the installer shows, then its id for `configure.sh --set`:

Most are on for a new install; untick what you do not want, or start from **Only the basics**. An
Update keeps your answers, and leaves off what your player was never asked about.

| option (id) | default | what it does | without it |
|---|---|---|---|
| FM radio: signal meter and fast scan (`fm`) | on | A signal-strength meter and a station scan that takes about a second | The radio still plays; no meter, and a scan takes about a minute |
| Charger details on the battery screen (`battery`) | on | The charger's own readings: charging state, faults, charge current and voltage | The battery screen still shows level, health, voltage and temperatures |
| Library search (`search`) | on | A search button in the Library | — |
| Audiobooks (`audiobooks`) | on | **Audiobooks** in Places, which opens the books in a `LEARNING` folder on the player or the SD card, one folder per book. Each book remembers where you stopped and carries on from there. See [Audiobooks](#audiobooks) | The files in `LEARNING` are ordinary music |
| Scrobble log (`scrobble`) | on | Logs the songs you finish to `.scrobbler.log` for a Last.fm uploader | Nothing logged; an existing log is kept. **Leave it on with Wampy's scrobbler**: Cinder steps aside while that one runs, so nothing is logged twice |
| Headphone volume curve (`voltable`) | Sony standard | How much each volume step changes the loudness. See [The volume curve tables](#the-volume-curve-tables) | — |
| Sound signature (`signature`) | Sony standard | Walkman One's Plus modes, to compare by ear. See [below](#the-sound-signature) | — |
| Mono and soundscapes over music (`preload`) | on | The Mono switch works on the jack and Bluetooth, and soundscapes play over music, with or without Wampy. It puts a small program in front of Sony's audio services and edits Sony's start-up script, with a guard that undoes it if a start fails. An Update ticks it on a player where the old `mono` option was working | Mono works only for USB-DAC → Bluetooth, and a soundscape pauses while music plays |
| Faster start-up (`fast-boot`) | **off** | The player starts about 2 seconds sooner: Sony's start-up firmware checks for the touch screen, sound chip and NFC chip are skipped once they have found nothing to do, and run again by themselves after a Sony update | Sony's checks run on every start, as on a player without Cinder |
| Track previews (`preview`) | on | **Preview** in Places plays 4 or 15 seconds of each song in Up Next. See [`docs/TRACK_PREVIEWS.md`](docs/TRACK_PREVIEWS.md) | — |
| ATRAC files (`atrac`) | on | Plays `.oma` and `.aa3` files (not copy-protected ones). Switches `preload` on | They do not play |
| FM radio: record to the player (`fmrec`) | on | A record button on the radio; WAV files in `MUSIC/FM Recordings`. Switches `preload` on | The radio does not record |
| Low-latency USB DAC (`llusbdac`) | **off** | About 50 ms of delay in USB DAC mode, headphone jack only. Loads a kernel module. NW-A50 series only | USB DAC with its usual delay |
| Bluetooth: send AAC (`bt-aac`) | on | AAC for headphones that have it, such as AirPods. Switches `preload` on | Those headphones get SBC |
| Bluetooth: SBC XQ (`bt-sbc-xq`) | **off** | SBC at about 550 kbps. Switches `bt-aac` on | SBC at 328 kbps |
| Wi-Fi (`wifi`) | on | **Wi-Fi** in Places. Experimental | No network |
| Faster kernel (`kernel`) | **off** | Sony's kernel rebuilt with fixes. It writes the boot partition: take a `cinder-rescue` backup first. NW-A50 series only | Sony's kernel |
| Themes bundle (`themes`) | on | More themes in Settings ▸ Look ▸ Theme, cassettes and Winamp-style among them | The built-in themes, and any you copy to the player |
| Fonts for themes (`theme-fonts`) | on | Six extra fonts that some themes use | — |

The list also has the menu language (English, Simplified Chinese) and the fonts for Arabic,
Hebrew and Devanagari song names.

How each one works, and why it is optional, is in the `#` notes in
[`components.conf`](cinder-home/deploy/components.conf).

**A player that ran Walkman One.** Its settings file (`CFW/settings.txt` on the player) can still
be on the drive after a revert. On a first install the installer reads it and starts from the
matching sound options: Walkman One's lower gain picks the Smooth (NW-WM1A) volume curve, and a
Plus mode picks the same sound signature. The installer says what it set before you confirm, and
you can change either. Nothing else is taken: its region setting matches Cinder's default curve
(no region cap), and its signature, DAC mode and colour settings do not reach the sound on a player
without Walkman One. Once Cinder has saved its own
choices on the player, the file is not read again.

Eight setuid-root helpers exist: the five above, and three that come with a choice (`fm`, `battery`
and `wifi`). Those are choices for the reason the helpers are listed at all: each buys one feature
with one piece of attack surface, and where the player works without it you should be able to
decline it.

### The "sound signature"

**In short:** this recreates Walkman One's "Plus" sound modes from your own player's files, so you
can compare them by ear. Measured at the headphone jack, none of them changes the sound. The ones
that hold the processor at a higher speed use more battery while music plays.

| the installer shows | id | what changes | battery |
|---|---|---|---|
| Sony standard (default) | `stock` | nothing | — |
| Walkman One Plus v1 | `pv1` | audio path and processor speed, as Walkman One ships it | more while playing |
| Walkman One Plus v2 | `pv2` | the other audio path and processor speed, as Walkman One ships it | more while playing |
| Faster processor only | `clock` | processor speed only | more while playing |
| Plus v1 audio path only | `hw1` | Plus v1's audio path only | no change |
| Plus v2 audio path only | `hw2` | Plus v2's audio path only | no change |

**How it works.** This patches **three bytes** of the stock audio HAL (`libaudiohal-adleralsa.so`). The bytes are
ASCII digits inside string literals — no code changes. They control two things: **which ALSA PCM
device** the output stream opens, and **the CPU clock floor** held during playback.

| variant | ALSA path | CPU floor | |
|---|---|---|---|
| `stock` | `hw:0,0` + `hw:0,4` | 1.04 GHz | Sony original, no change |
| `pv1` | both `hw:0,0` | 1.3 GHz | as shipped by Walkman One |
| `pv2` | both `hw:0,4` | 1.3 GHz | as shipped by Walkman One |
| `clock` | untouched | 1.3 GHz | floor only |
| `hw1` | both `hw:0,0` | untouched | path only, no battery cost |
| `hw2` | both `hw:0,4` | untouched | path only, no battery cost |

`pv1` and `pv2` reproduce Walkman One's variants byte-for-byte from your own stock library with no
firmware flash. `clock`, `hw1` and `hw2` are combinations Walkman One doesn't ship — they split its
two effects apart so each can be judged separately. **The 1.3 GHz floor costs battery whenever
audio is playing.** Full derivation:
[`analysis/RE_walkmanone_extract.md`](analysis/RE_walkmanone_extract.md).

Expect a small difference, if any. unknown321 measured an NW-A50's line output with each of Walkman
One's plus modes and sound signatures against stock and found the same signal every time —
[*There is more!* in Making of sound settings](https://github.com/unknown321/wampy/blob/master/MAKING_OF_VOLUME_TABLES.md#there-is-more),
in the Wampy repository, which also explains what the external tunings actually are. Cinder's own
jack measurement of the two ALSA paths agrees
([`analysis/RE_headphone_amp_modes.md`](analysis/RE_headphone_amp_modes.md)). The variants are here
so you can hear that for yourself without flashing anything.

**On Walkman One with an external tuning installed, this setting does nothing.** Walkman One's boot
script replaces the audio HAL on every boot with its own Normal, Plus v1 or Plus v2 copy, chosen by
`PMV`/`PMD` in `CFW/settings.txt` and the Hold switch at power-on, so Walkman One's own modes stay
yours to pick exactly as before. Check `CFW/boot_log.txt` for "external tuning is installed" and
"Using the … mode". On Walkman One without an external tuning, Cinder's choice is kept.

Change it later on the device, without reinstalling:

```sh
cinder-signature.sh status
cinder-signature.sh set pv2
cinder-signature.sh revert
```

It verifies the library against a known checksum before touching it, keeps a pristine `.stock`
backup, and rebuilds every variant from that backup — so variants never stack and a revert is
exact. Takes effect on the next reboot, because the HAL is loaded at play time.

### The volume curve tables

**In short:** the *Headphone volume curve* option decides how much each step of the volume control
changes the loudness at the jack. **Sony standard** is the default. **Smooth (NW-WM1A)** makes every
step count; the installer fetches the Sony file it needs from Sony's own update server (below).

| the installer shows | id | what you get |
|---|---|---|
| Sony standard (default) | `stock` | Your player's own curve, **without Sony's regional volume limit**. Steps 40–60 and 100–120 change nothing ([measured](analysis/RE_volume_pop.md)) |
| Smooth (NW-WM1A) | `wm1a` | Every step changes the volume, in smaller steps near the top. Same maximum. The installer fetches Sony's file |
| Walkman One | `w1` | Walkman One's curve. It measured the same as Sony standard. The installer fetches Sony's file |
| Sony, with region limit | `region` | Whatever your player used before Cinder, including the quieter regional limit if it has one |

**The regional limit.** Players sold where Sony restricts headphone volume (Wampy measured the EU
`CEW2` and Korean `KR3` regions) load a quieter table at boot. Cinder replaces it on every boot
unless you choose **Sony, with region limit**, so on those players **the same volume number is louder than on Sony's
firmware. Turn the volume down before the first boot.** Elsewhere `stock` is the table you already
had. Sound ▸ Volume limit, Sony's safe-listening cap, is separate and still works.

The Smooth and Walkman One tables **are not part of the NW-A50's firmware**. They are in Sony's
NW-WM1 series firmware, on the same update server, and Cinder may not ship them. So when you choose
one of those two curves, the installer (the release after v0.3.19) downloads the 36 KB of Sony's
NW-WM1 3.02 firmware that holds all three tables, checks each one's SHA-256 and copies them to the
player's drive. That is the only time it goes online for this, and a failed download stops the
install before anything is written.

> **Needs the release after v0.3.4.** The v0.3.4 installer does not look for your copy; with it,
> `wm1a` and `w1` still leave the stock curve in place and say so in the log.

| choice | file you need | SHA-256 the installer checks |
|---|---|---|
| `wm1a` | `ov_127x.tbl` (and `ov_dsd_127x.tbl` for DSD) | `b5dd878b0484c43312f3a93c6675d40d546f78ef7494684991eea0aef8651320` (DSD: `b777b7e2786f952797e82830d5d17565d03a4758555436a376bf6daff5e50ac7`) |
| `w1` | `ov_1280.tbl` | `0902981b0b00b5f98eb04d00713f4ddc96f4bb91af76289d8cce15486c30a9c7` |

**Where to get them by hand** (an older installer, or no network on the PC). Any one of these
works — the bytes are the same:

* **From Sony, with one command** (Linux or WSL): `tools/sony_tables.sh /mnt/e` downloads Sony's
  NW-WM1 series firmware 3.02 from Sony's update server, unpacks it, checks each table's SHA-256 and
  copies the three tables to the drive you name (here `E:`). It needs `7z` and the `upgtool` that
  `tools/cloud_setup.sh` builds.
* **By hand from the same firmware:** `NW-WM1_V3_02.dmg` → `NW_WM_FW.UPG` → sector 6 →
  `usr/share/audio_dac/`.
* **From the [cinder-sony-analysis releases](https://github.com/superwilso/cinder-sony-analysis/releases)**,
  where they are kept with their checksums and an explanation of why they live there.

**How, by hand.** Copy the file to the **top of the player's drive**, next to the `MUSIC` folder, choose
**Smooth (NW-WM1A)** (or **Walkman One**), and install or update. The install log then says
`volume table: installed ov_127x.tbl from /contents/ov_127x.tbl (SHA-256 matches Sony's)`, and after
the reboot `cinderhome.log` says `volume curve: wm1a applied`. You can delete the file from the
drive afterwards — the installer keeps its own copy in `/system`.

If Wampy or Walkman One is already on the player, the installer also finds their copies of these
same tables, so nothing needs copying there.

**What is checked.** A file only counts if its SHA-256 is exactly Sony's (the table above); anything
else is logged as `WARN: … is not Sony's ov_127x.tbl … — not installed` and the stock curve stays.
The copy is re-checked after it lands in `/system`, and the setuid helper that loads it reads only
fixed paths in root-owned directories — never the drive — and checks each file's own checksum
against the table it expects, so a file with the right name but the wrong contents is skipped. A
malformed table fed to the amplifier is the risk this guards against. On Walkman One the helper
finds W1's own copy of the WM1A table, so nothing needs copying there.

**Why Cinder does not just include them.** The tables are Sony's copyrighted files. Cinder cannot
put someone else's files under its own licence or ship them inside its
installer. Keeping them out of this repository and out of every release is the same rule that took
Sony's UI assets and decompilations out of the tree. Copying a table
from a firmware you own onto a player you own, for it to work with other software, is a different
thing from redistributing it.

> **Every choice except *Sony, with region limit* lifts the regional limit.** The EU tables (`ov_*_cew`) set the
> analogue amplifier exactly like the others but lower two digital stages, which is why they measure
> quieter at the jack. Smooth (`wm1a`) is also louder than Sony standard around 60–80 on every player, so start low.

### Wampy stopped working in Sony's player

Wampy switches itself off after three starts without Sony's player, and a start into Cinder counts as one.
Set `badBoots` to 0 under `[wampy]` in `wampy/config.ini` on the player's drive, then restart into Sony's
player. You don't need to install Wampy again.

### Audiobooks

Tick **Audiobooks** and put each book in its own folder inside a `LEARNING` folder at the top of the
player's drive (or of the SD card), the same folder Sony's own player uses for language study:

```
LEARNING/
  Ursula K. Le Guin/
    The Dispossessed/    01.mp3  02.mp3  03.mp3 …
    The Lathe of Heaven/ 01.mp3  02.mp3 …
```

Name the files so they sort in reading order (`01`, `02`, … or `Chapter 1`, `Chapter 2`; numbers
count as numbers, so `Chapter 2` comes before `Chapter 10`). The folder that holds the files is the
book, and the folder above it, if it is not `LEARNING` itself, is the author.

**Places** then has **Audiobooks**, the list of books. Open a book to resume it where you stopped:
the chapter and the second are remembered for each book on its own, so two books by one author never
disturb each other. A book you reach the last ten seconds of counts as finished and starts again
from the first chapter.

While this is on, the files in `LEARNING` are not shown among your songs, albums and artists, and
the shuffles leave them out. Untick it and **Update** and they are ordinary music again. Where you
had got to is kept in `cinder_books.tsv` on the drive (see [`docs/TRACK_DATA.md`](docs/TRACK_DATA.md))
and survives both.

**Settings ▸ Library ▸ Audiobooks in Folders** shows the `LEARNING` folder in the Library's Folders too.
*Play as audiobooks* opens the book's page and keeps your place, always in order. *Play as music* treats
the files like any folder of songs, so Shuffle and Repeat apply.

### Choosing components without the GUI

`cinder-home/tools/configure.sh` is the same picker as a shell script, driving the same catalogue:

```bash
cinder-home/tools/configure.sh                                   # interactive
cinder-home/tools/configure.sh --set signature=pv2 --disable search --defaults
cinder-home/tools/configure.sh --show                            # print current selection
```

It writes `dist/<channel>/cinder_components.conf`, which is what the device-side installer reads.

### Adding a component

Add one line to [`cinder-home/deploy/components.conf`](cinder-home/deploy/components.conf) with an
indented description under it. That file is the single source of truth — `configure.sh` parses it,
the installer embeds it, and `install_cinderhome.sh` gates on the variables it declares. Nothing
hardcodes a component list.

```
id | VARNAME | bool|enum:a,b,c | default | title
    Description, indented. Shown by ?<n> in both pickers.
```

> **How the device reads the answers.** `install_cinderhome.sh` *parses* `cinder_components.conf`;
> it never sources it. `/contents` is vfat and writable by anyone who plugs the player in, so
> sourcing would execute whatever was left in that file, as root, inside the updater. Every value
> is whitelist-validated against the type declared in the catalogue before use.

### Building the installer

```bash
cd installer
CINDER_CHANNEL=stable cargo build --release                                  # native
CINDER_CHANNEL=stable cargo build --release --target x86_64-pc-windows-gnu   # .exe, from Linux
```

The Windows cross-build needs mingw (`apt install mingw-w64`). The installer is dependency-free
Rust and embeds the device binaries, both `.UPG` packages and the component catalogue at compile
time, so a single file is all an end user needs. `build.rs` fails loudly if a payload file is
missing rather than shipping an incomplete installer — so build the device side first (§1–§2).

`cargo check --target x86_64-pc-windows-gnu` compiles the Windows-only code (the SCSI
pass-through, the WinINet release check) without needing a linker, which is worth running before a
release even from Linux.

**`[dependencies]` is empty and stays empty.** This is the one artefact an end user runs, and every
crate added is a crate somebody has to trust in order to plug in a music player. That constraint is
why the window is a page the installer serves itself (`src/web.rs`, `src/page.html`: a small HTTP
server on 127.0.0.1 with a random port and token, no toolkit, nothing fetched), and why
the release check rides Windows' own WinINet (or `curl`/`wget` elsewhere) rather than an HTTPS
stack. It is also what keeps the advisory scan in CI trivially green.

The `.exe` needs `cinder-installer.manifest` embedded, which asks Windows for administrator rights
up front (the SCSI pass-through needs them).
`build.rs` passes it to the **MSVC** linker, which is what every published build uses; the GNU
target skips it (it would need `windres`) and prints a warning saying so.

Releases are cut by [`.github/workflows/release.yml`](.github/workflows/release.yml) on a `v*` tag.
It builds **only** the installer; the ARM binaries it embeds are built by `tools/release.sh` on a
maintainer's machine, because reproducing that cross toolchain on a hosted runner is a lot of
machinery for no gain. Only their checksums are committed (`cinder-home/dist/PAYLOAD.sha256`); the
files ride on each release as `cinder-payload.tar.gz`. **To build the installer from a fresh
clone, run `tools/fetch_payload.sh` first**: it downloads the last release's payload and checks it.

---

## 0. What you're installing

Cinder is **not an Android APK**. It's a cross-compiled ARM hard-float Linux
binary (a C++ "shell" + Rust UI/FFI staticlib) that runs in place of Sony's
stock Qt player on the NW-A55's embedded Linux, while keeping Sony's audio
services (DSP, codecs, LDAC, EQ) intact underneath via binder IPC.

Two install paths exist, for two different situations:

| Path | When | How |
|---|---|---|
| **First-time install** | Cinder is not yet on the device | USB-MSC + Sony `.UPG` firmware updater (`tools/flash.sh`) |
| **Iteration** | Cinder dev channel is already running | adb push + atomic swap (`tools/cinder-install.sh`) |

There is no overlap. adb does not exist on a stock device — the **dev channel
of cinder-home enables adbd at boot** (`main.cpp` `deferred_up`), so adb only
becomes available *after* the first install. The stable channel never enables
adb.

### Cinder does not require Wampy (2026-09-10)

Cinder is a **complete** replacement — it does not need Wampy, Walkman One, or any
other mod installed first, and it does not read anything they leave behind.

That was not always strictly true, and the difference was one line. The reference
device had been through Wampy, and Wampy's `init.wampy.rc` contains:

```
on post-fs-data
    insmod /system/lib/modules/radio-si4708icx.ko
```

**Sony ships that module and never loads it.** There is no `insmod` for it anywhere in
the stock ramdisk (checked against the extracted boot image: `init.rc`,
`init.project.rc`, `init.hagoromo.rc`, `init.usbcfg*.rc`). Without it there is no
`/proc/regmon/Si4708icx`, and every FM feature that reads the tuner's registers —
the graded signal meter, hardware seek, the one-second band scan — silently falls back
to a ~90-second audio scan. Cinder had been inheriting a working tuner from a mod it
replaced, without owning the reason it worked.

`cinder-fm` now loads the module itself when `/proc/regmon/Si4708icx` is absent, and the
launcher runs `cinder-fm` at every boot. Nothing goes into the boot image: the ramdisk is
rebuilt from the boot partition on each boot, so an edit there would not survive without a
flash. Verified from a clean state on 2026-09-10 — module unloaded and the regmon
directory gone (exactly a stock install), then `cinder-fm` → module `Live`, both nodes
`0666`, exit 0.

**What Cinder does NOT need from Wampy**, despite finding it on the reference device:

| Left by Wampy | Needed? |
|---|---|
| `insmod radio-si4708icx.ko` (`init.wampy.rc`) | **Was.** Cinder now does this itself. |
| `libsound_service_fw.so` | No — it is `LD_PRELOAD`ed into Sony's `SoundServiceFw` so *Wampy's own UI* can drive it. Cinder uses binder IPC and never loads it. |
| `libdmp_feature.so` | No — same, for `MediaStoreService`. |
| `pstserver` | No. It pumps `pst::core::Framework`'s event looper for Wampy; cinder-home runs its own pump in-process. |

If you are removing Wampy from a device Cinder is already on, note that
`/system/vendor/unknown321/lib/` holds the **only** copies of those two libraries, and
Sony's services have them mapped while the `LD_PRELOAD` is in effect. Deleting that
directory on a live device takes out audio and the media database. Removing Wampy's
binary is safe; removing its libraries is not, until the `LD_PRELOAD` that references
them is gone too.

---

## 1. Prerequisites

### 1.1 Host environment

Cinder is built on **WSL2 Ubuntu** (per `CLAUDE.md`). A bare-metal Linux box
works too. macOS is not supported (the cross toolchain setup assumes Linux).

Required packages:

```bash
sudo apt update
sudo apt install -y \
    git binwalk dtc file readelf strings nm qemu-arm-static \
    cargo rustup clang clang-18 lld llvm \
    python3 python3-pip \
    android-tools-adb \
    libssl-dev pkg-config \
    gcc-arm-linux-gnueabihf \
    exfat-fuse exfatprogs
```

Plus the musl cross-compiler for the static setuid helpers:

```bash
# Option A: distro package
sudo apt install -y musl-tools arm-linux-musleabihf-gcc

# Option B (if distro package unavailable): musl.cc prebuilt
mkdir -p ~/toolchains
cd ~/toolchains
curl -fLO https://musl.cc/arm-linux-musleabihf-cross.tgz
tar xf arm-linux-musleabihf-cross.tgz
# Put on PATH: export PATH="$HOME/toolchains/arm-linux-musleabihf-cross/bin:$PATH"
```

### 1.2 The two toolchains `build.sh` checks for

`cinder-home/build.sh` will refuse to start without both of these. They take
~10 minutes to set up the first time and are the most common reason a fresh
clone won't build.

#### 1.2.1 libc++ 3.9.0 headers (device ABI match)

The device runs libcxx-3.9.0 (clang 3.9, Chromium-OS, 2016). Its
`std::function` layout (24B, functor ptr @+16) differs from modern libc++ —
building with libc++18 **corrupts the `CuiAppModule` callbacks → hang in
`OnInitialize` on device**. You MUST use the 3.9.0 headers for the C++ shell:

```bash
mkdir -p ~/toolchains
cd ~/toolchains
curl -fLO https://releases.llvm.org/3.9.0/libcxx-3.9.0.src.tar.xz
tar xf libcxx-3.9.0.src.tar.xz
# -> ~/toolchains/libcxx-3.9.0.src/include
```

The default path `build.sh` looks for is `$LIBCXX_V1` →
`~/toolchains/libcxx-3.9.0.src/include`. Override with:

```bash
export LIBCXX_V1=/path/to/libcxx-3.9.0.src/include
```

#### 1.2.2 glibc-2.23 sysroot (xenial armhf)

The device is glibc 2.23 (2016). The host's cross-gcc is glibc 2.39, which
emits `GLIBC_2.28..2.34` symbol refs the device's `ld-2.23` **refuses**. The
fix is a glibc-2.23 sysroot built from Ubuntu 16.04 "xenial" armhf `.debs`:

```bash
mkdir -p ~/toolchains/xenial-armhf-sysroot
cd ~/toolchains/xenial-armhf-sysroot
B=http://ports.ubuntu.com/ubuntu-ports/pool/main/g/glibc
curl -fLO $B/libc6-dev_2.23-0ubuntu11.3_armhf.deb
curl -fLO $B/libc6_2.23-0ubuntu11.3_armhf.deb
for d in *.deb; do dpkg-deb -x "$d" sysroot; done
# -> ~/toolchains/xenial-armhf-sysroot/sysroot
```

The default path `build.sh` looks for is `$DEVSYS` →
`~/toolchains/xenial-armhf-sysroot/sysroot`. Override with:

```bash
export DEVSYS=/path/to/sysroot
```

### 1.3 Rust target

```bash
rustup target add arm-unknown-linux-gnueabihf
```

### 1.4 Rockbox tooling (`upgtool`, `scsitool`)

Required only for the first-time install (the `.UPG` packer and the SCSI
backchannel that triggers the Sony updater). Built by the project's own
analysis pipeline:

```bash
make phase1    # builds upgtool + scsitool under artifacts/
```

This also requires the firmware-analysis dependencies listed in `CLAUDE.md`
Part B. If you only want to iterate via adb (Cinder is already installed),
you can skip this step.

### 1.5 Verify the toolchain

```bash
# All four should resolve:
[ -f "$LIBCXX_V1/functional" ] && echo "libc++ 3.9.0 OK" || echo "MISSING: libc++ 3.9.0"
[ -d "$DEVSYS/usr/lib/arm-linux-gnueabihf" ] && echo "glibc 2.23 sysroot OK" || echo "MISSING: sysroot"
rustup target list --installed | grep -q arm-unknown-linux-gnueabihf && echo "Rust target OK" || echo "MISSING: rust target"
command -v arm-linux-musleabihf-gcc >/dev/null && echo "musl cross OK" || echo "MISSING: musl cross"
```

---

## 2. First-time install

> **Brick warning.** This path writes to the device's firmware-update slot.
> `exec_file.sh` clears the upgrade flag before running, so a failed payload
> does not boot-loop — but a wedged payload still requires `wbrt` eMMC restore.
> Take a `wbrt` backup first (see `RECOVERY.md` Step 4; `cinder-rescue dump` in Step 3 takes the same backup) and never overwrite it.

### 2.1 Build

```bash
# From the repo root:
bash cinder-home/build.sh dev
bash cinder-home/tools/pack_upg.sh dev
```

Use **`dev`** for the first install — it enables adb at boot, which you need
for iteration. `stable` exists for daily-use builds with no adb.

`build.sh` runs six stages: Rust `cinder-ffi` staticlib → C++ shell
(`-stdlib=libc++ -fno-rtti`) → glibc-2.23 compat shim → link against xenial
2.23 crt + device shared libs → GLIBC ≤2.23 ceiling gate + guard self-test +
qemu construction preflight + 44-case launcher recovery matrix → static setuid
helpers (`cinder-umount`, `cinder-power`, `cinder-msc`, …).
Everything lands in `cinder-home/dist/dev/`.

### 2.2 Put the device in USB-MSC mode

On the stock Walkman UI: **Settings → USB Mode → Mass Storage** (not MTP, not
ADB — those don't expose the block device).

Then plug the device into the host. On WSL2 you also need `usbipd` to pass
the USB device through from Windows:

```powershell
# Admin PowerShell on Windows
usbipd list                       # find the Walkman BUSID (PID 054C:0CA0 = MSC mode)
usbipd bind --busid <BUSID>
usbipd attach --wsl --busid <BUSID>
```

Verify from WSL:

```bash
lsblk | grep -i sony              # should see /dev/sdX
```

### 2.3 Push the binaries

The `.UPG` payload does NOT contain the `cinder-home` binary — it expects the
binary and the setuid helpers to already be staged at the root of the device's
user partition (`/contents` on the device, mounted as the FAT partition you
see over USB).

```bash
# Stage every binary the installer needs. Each one is a separate push.
sudo tools/flash.sh --push cinder-home/dist/dev/cinder-home
sudo tools/flash.sh --push cinder-home/dist/dev/cinder-umount
sudo tools/flash.sh --push cinder-home/dist/dev/cinder-power
sudo tools/flash.sh --push cinder-home/dist/dev/cinder-msc
```

`flash.sh --push` mounts the device's FAT partition, copies the file to its
root, syncs, and unmounts. If you skip a helper, the installer silently
degrades (no `cinder-umount` → USB-MSC cannot unmount `/contents` as uid 100).

### 2.4 Flash the install payload

```bash
sudo tools/flash.sh cinder-home/dist/dev/cinder_home_install.upg
```

This copies the `.UPG` to the device root as `NW_WM_FW.UPG`, asks for
confirmation, then fires `scsitool do_fw_upgrade`. The Walkman:

1. Reboots into the Sony UPDATER
2. Runs `exec_file.sh` (clears the fw-upgrade flag — brick-safe)
3. Runs `install_cinderhome.sh` as root (atomic copy, repoints
   `HgrmMediaPlayerApp.appcfg`, installs the launcher)
4. Reboots into Cinder

The device drops off USB during the upgrade — that's expected.

### 2.5 Verify the first boot

Wait ~20 s after the reboot (cinder-home's deferred adb bring-up takes a
moment), then:

```bash
adb devices                       # expect one Sony VID 054C device
adb shell ps | grep cinder        # cinder-home should be running
adb shell tail /contents/cinderhome.log
```

If the screen paints and the log is free of `GUARD` recoveries, you're in.
If it boot-loops or lands on stock, see [§6 Troubleshooting](#6-troubleshooting).

### 2.6 First-boot escape hatch (important)

**Boot with the USB cable connected → stock.** This is rung 0 of the escape
ladder in `RECOVERY.md` and works no matter how broken the filesystem is. The
cost is that charging at boot also lands on stock — disable that for
cable-heavy dev with `/data/cinder/cable_escape_off` (or
`/contents/cinderhome_cable_off`).

**Or press POWER while the Sony logo is showing → stock** (verified on the
player 2026-09-11). Cable-free, and it needs no filesystem either: the
launcher asks the kernel whether the power key went down again during boot.
Press it once or twice while the logo is up — a press in the first second or
two happens before the kernel is running and is not recorded, and one after
the launcher runs (~10 s) is too late. Holding POWER to switch the player on
never counts, however long you hold it, because that is a single press.

For the first install, **boot with the cable UNPLUGGED** so Cinder actually
runs.

---

## 3. Build channels

`build.sh` builds two channels from one tree. They never clobber each other
(artifacts land in `dist/<channel>/`).

| Channel | Use | adb | Notes |
|---|---|---|---|
| `dev` (default for iteration) | Active development | **Enabled at boot** | Adds a visible "CINDER DEV" marker; `cinder-probe` (the RE workbench) ships |
| `stable` | Daily use | **Never** | No adb, no probe, no dev marker |

```bash
bash cinder-home/build.sh dev        # dev channel
bash cinder-home/build.sh stable     # stable channel
bash cinder-home/tools/pack_upg.sh dev     # pack the .UPG payloads
```

### 3.1 Build warnings you can ignore

Two warnings show up on every clean build. Neither indicates a problem:

```
clang++-18: warning: argument unused during compilation: '-stdlib=libc++'
cinder-home/src/main.cpp:4389:13: warning: unused function 'prop_equals'
```

- **`-stdlib=libc++` unused**: `build.sh` passes this flag to the `-c`
  compile-only step where it has no effect (it's a linker flag). The libc++
  headers are already selected explicitly via `-nostdinc++ -isystem
  "$LIBCXX_V1"`. Vestigial; harmless.
- **`prop_equals` unused**: leftover from an earlier refactor (commit
  `bf15b26`) that removed the only caller. Dead code, harmless. Delete the
  function (around `main.cpp:4389`) if it bothers you.

### 3.2 Build without a device

The Rust UI and a host-side simulator can be built with no cross toolchain
and no device:

```bash
cd player
cargo build --release -p cinder-host    # renders every screen to PNG
cargo build --release -p cinder-sim --bin device    # 480x800 window, real navigator
```

Useful for UI iteration without the device bring-up cost.

---

## 4. Iterate via adb

Once the dev channel is installed and running, this is your normal loop.
**Seconds per iteration, no USB-MSC, no `.UPG` reflash.**

### 4.1 The one-command installer

```bash
./tools/cinder-install.sh
```

This is the recommended way to iterate. It does, in order:

1. Build the dev channel (`bash cinder-home/build.sh dev`)
2. Push `cinder-home` to `/data/local/tmp/cinder-home.new` (ext4, safe from
   MSC — never use `/contents` for adb pushes, see [§5 MSC trap](#5-the-msc-mode-trap))
3. Back up the current binary to `/data/cinder/cinder-home.last` (for
   `--rollback`)
4. Arm `/data/cinder/no_respawn` (the project's documented kill switch —
   prevents the crash supervisor from respawning)
5. Kill the running `cinder-home` cleanly (launcher stays alive as appmgr's
   direct child, so appmgr does NOT reboot)
6. `mount -o remount,rw /system` (works now that cinder-home isn't holding
   files open — falls back to `mount -t ext4 -o rw,remount /emmc@android
   /system` if plain remount fails, matching the installer pattern)
7. Atomic swap: `cp` to `.tmp` → `cmp` → `mv` (a torn write leaves the old
   binary intact)
8. `mount -o remount,ro /system` + `sync` + `reboot`

Full options:

```bash
./tools/cinder-install.sh                # build dev + install + reboot (default)
./tools/cinder-install.sh --no-build     # skip build, install existing dist/dev/
./tools/cinder-install.sh --stable       # use stable channel (NO adb next boot!)
./tools/cinder-install.sh --full         # also push + chmod 4755 the setuid helpers
./tools/cinder-install.sh --rollback     # restore previous binary from /data/cinder/
./tools/cinder-install.sh --logs         # tail /contents/cinderhome.log
./tools/cinder-install.sh --status       # device + install health check
./tools/cinder-install.sh -h             # help
```

### 4.2 Manual adb swap (what the installer does, expanded)

If you want to see exactly what's happening, or the installer fails and you
need to debug:

```bash
# 1. Build
bash cinder-home/build.sh dev

# 2. Push to /data/local/tmp (NOT /contents — see §5)
adb push cinder-home/dist/dev/cinder-home /data/local/tmp/cinder-home.new

# 3. Arm no-respawn + kill cinder-home (releases /system)
adb shell 'touch /data/cinder/no_respawn && kill $(pidof cinder-home)'
sleep 2

# 4. Atomic swap
adb shell 'mount -o remount,rw /system && \
           cp /data/local/tmp/cinder-home.new /system/vendor/cinder/bin/cinder-home.tmp && \
           cmp /data/local/tmp/cinder-home.new /system/vendor/cinder/bin/cinder-home.tmp && \
           mv /system/vendor/cinder/bin/cinder-home.tmp /system/vendor/cinder/bin/cinder-home && \
           sync && mount -o remount,ro /system'

# 5. Disarm no-respawn + reboot
adb shell 'rm /data/cinder/no_respawn && reboot'
```

### 4.3 Why `--no-build` exists

If you're debugging a build failure, you can push a known-good binary without
rebuilding:

```bash
./tools/cinder-install.sh --no-build
```

### 4.4 When to use `--full`

Use `--full` when you've changed any of the setuid helpers
(`cinder-umount`, `cinder-power`, `cinder-msc`, …). It pushes
each helper, atomically swaps it in, and restores the `4755 root:root`
permissions. Without `--full`, helpers stay at whatever's on the device —
they only change when you do a full `.UPG` reinstall.

### 4.5 adb setup gotchas

- **No auth prompt on this device.** `adb devices` will never show
  "unauthorized" — the old adbd has no auth. You get a root shell directly.
- **Driver install on Windows.** If `adb devices` is empty from native
  Windows: Device Manager → the Walkman's ADB interface may need the generic
  "Android ADB Interface" driver (Google USB driver, "have disk" install).
- **WSL2 + adb.** Two options (see `docs/adb_setup.md` §1):
  - **Option A (recommended):** Talk to the Windows adb server from WSL.
    `export ADB_SERVER_SOCKET=tcp:$(ip route show default | awk '{print $3}'):5037`
  - **Option B:** `usbipd attach --wsl --busid <BUSID>` for native USB in
    WSL. Re-run after every replug/reboot, or use `--auto-attach`.

### 4.6 Logs and inspection

```bash
./tools/cinder-install.sh --logs                        # tail the boot log
adb shell tail -f /tmp/cinder_msc.log                   # while USB-MSC mode is active
adb shell ps | grep cinder                              # is it running?
adb pull /db/MTPDB.dat artifacts/device_pull/MTPDB.dat  # real library DB
adb shell 'cat /proc/asound/card0/pcm*p/sub0/status'    # which ALSA device is live
adb shell getprop | grep -iE 'usb|sony'                 # gadget mode, platform props
adb push cinder-home/dist/dev/cinder-probe /tmp/ && adb shell 'chmod 755 /tmp/cinder-probe'   # diagnostic binary
# /tmp is tmpfs and EXECUTABLE; /contents is mounted noexec, so a probe pushed there will not run.
adb shell 'LD_LIBRARY_PATH=/system/vendor/sony/lib:/system/lib:/usr/lib \
  /system/vendor/cinder/bin/cinder-probe --discover'   # PlayStatus offset map; NOT /contents (noexec)
```

---

## 5. The MSC mode trap

> **Never toggle USB-MSC mode while iterating via adb.**

This is the single most common way to lose work on this project. The sequence
that bites you:

1. `adb push foo /contents/foo` — file lands on the vfat partition
2. You enable MSC mode (Settings → USB Mode → Mass Storage, or from the
   Cinder settings menu)
3. The device **unmounts `/contents` from its own filesystem** and exports
   the underlying block device to the PC as a USB drive
4. MSC mode's LUN setup can write the backing file / reformat the exported
   view. If the vfat unmount was unclean (documented failure mode — see
   `cinder-home/STATUS.md` lines 361–366), the just-pushed file gets lost
5. You disable MSC mode. `/contents` remounts. The file is gone.

**The rule:** `/contents` is for the one-time first install (§2) and for the
user-facing "transfer music from PC" feature. Once you have adb up, stay in
adb. Push to `/data/local/tmp` instead — it's ext4, journaled, never touched
by MSC.

If you need to push a file the user-facing way (e.g. a config file at the
root of `/contents`), use the Cinder UI's own USB-MSC feature, push from the
PC, eject cleanly, then return to adb.

---

## 6. Troubleshooting

### 6.1 `mount: Device or resource busy` on `/system` remount

**Cause:** the running `cinder-home` has files open on `/system` (libraries,
the binary itself), so the kernel refuses the remount.

**Fix:** kill cinder-home first, with the no-respawn flag armed so the crash
supervisor doesn't respawn it:

```bash
adb shell 'touch /data/cinder/no_respawn && kill $(pidof cinder-home)'
sleep 2
# Now the remount will succeed.
```

This is exactly what `./tools/cinder-install.sh` does automatically.

### 6.2 `cp: can't stat '/contents/cinder-home.new': No such file or directory`

**Cause:** you pushed to `/contents` and then toggled MSC mode. See [§5 The
MSC mode trap](#5-the-msc-mode-trap).

**Fix:** push to `/data/local/tmp` instead. Use `./tools/cinder-install.sh`,
which does this by default.

### 6.3 Build fails: `ERR: libc++ 3.9.0 headers not at $LIBCXX_V1`

You haven't set up the libc++ 3.9.0 headers. See [§1.2.1](#121-libc-390-headers-device-abi-match).

### 6.4 Build fails: `ERR: glibc-2.23 sysroot not at $DEVSYS`

You haven't set up the xenial sysroot. See [§1.2.2](#122-glibc-223-sysroot-xenial-armhf).

### 6.5 Build fails: `ERROR: arm-linux-musleabihf-gcc not found`

You need the musl cross-compiler for the static setuid helpers. See [§1.1](#11-host-environment).

### 6.6 Build succeeds but device hangs in `OnInitialize`

You built with the wrong libc++ headers (probably modern libc++18 instead of
3.9.0). The `CuiAppModule` callback ABI is corrupted. Re-check `$LIBCXX_V1`
points at the 3.9.0 tree and rebuild.

### 6.7 Build succeeds but device refuses to boot the binary

Check the GLIBC ceiling. `build.sh` runs `gate_glibc` which fails the build
if the binary needs `GLIBC_2.24+`, but if you bypassed it:

```bash
arm-linux-gnueabihf-readelf -V cinder-home/dist/dev/cinder-home | grep GLIBC
```

The device is glibc 2.23 — any `GLIBC_2.24+` symbol will fail to load.
Usually means the xenial sysroot wasn't actually used (re-check `$DEVSYS`).

### 6.8 cinder-home installed but boots to stock

Possible causes, in order of likelihood:

1. **USB cable was plugged in at boot.** Rung 0 of the escape ladder → stock.
   Unplug and reboot.
1. **POWER was pressed while the Sony logo showed.** The power-key escape →
   stock, for that boot only. The next boot is Cinder again. To check:
   `adb shell 'dmesg | grep -a "Power Key generate"'` on the boot after it
   shows the press that did it, at 2 s or later.
2. **Bad-boot counter hit `MAXBAD=4`.** Cinder crashed 4 times in a row and
   the counter reverted to stock. Check `/contents/cinderhome.log` for crash
   patterns. Clear with `tools/flash.sh --clear-latch` (over MSC).
3. **`/data/cinder/no_respawn` is armed.** Remove it: `adb shell rm
   /data/cinder/no_respawn` (if adb is up) or delete via USB-MSC.

### 6.9 adb devices is empty

1. Is the dev channel actually installed? adb only exists once cinder-home
   dev is running. `adb shell getprop sys.usb.state` should say
   `mass_storage,adb` or `mtp,adb`.
2. If on Windows: driver issue. See [§4.5](#45-adb-setup-gotchas).
3. If on WSL2: did you `usbipd attach --wsl --busid <BUSID>` after the last
   replug/reboot?
4. Wait ~20 s after boot — cinder-home's deferred adb bring-up isn't
   instant.

### 6.10 The install UPG fails to apply

The Sony updater's ambient shell utilities are unreliable (documented in
`install_cinderhome.sh` header — a bare `wc -c` returned 0, causing a
false-abort on a good copy). The installer works around this by using
`/xbin/busybox` for every op. If you're seeing install failures, check:

```bash
# Re-attach in MSC mode and read the install log:
sudo tools/flash.sh --log
```

---

## 7. Recovery

Cinder's safety model is documented in [`RECOVERY.md`](RECOVERY.md). The
short version, in escalation order (each rung depends on strictly less than
the one below it):

| # | Escape | Depends on |
|---|--------|-----------|
| 0 | Boot with USB cable connected → stock | Nothing |
| 0b | Press POWER while the Sony logo shows → stock | Nothing — the kernel's own log and a shell |
| 1 | Bad-boot counter hits `MAXBAD=4` → stock | A writable `/data` (ext4) |
| 2 | `/contents/cinderhome_off` over USB-MSC → stock | A mountable `/contents` + a PC |
| 3 | `/contents/cinderhome_clear` → clears the latch, retries | Same |
| 4 | Flash `cinder_home_uninstall.upg` | The Sony updater boots |
| 5 | `wbrt` eMMC restore | Nothing — but it wipes `/contents` |

**Rung 0 is the important one.** Plug the cable in, power on, and you land
on stock — no matter how broken the filesystem is. With no cable to hand,
rung 0b does the same: press POWER while the Sony logo is showing.

### 7.1 Rollback to the previous binary

If a single iteration is bad but the device is still bootable (Cinder runs
but crashes, or you don't like the new behavior):

```bash
./tools/cinder-install.sh --rollback
```

This restores `/data/cinder/cinder-home.last` (which `cinder-install.sh`
saves before every swap) and reboots. Only one level of undo — if the
rollback is also bad, fall through the ladder above.

### 7.2 Full uninstall

```bash
sudo tools/flash.sh uninstall
```

Removes the wrapper entirely and restores the original scrobbler. See
[`UNINSTALL.md`](UNINSTALL.md) for details.

### 7.3 wbrt eMMC restore (last resort)

Native Windows only. Tool: `github.com/unknown321/wbrt/releases`. Driver:
MediaTek VCOM (`VID_0E8D&PID_2000`). Full procedure in `RECOVERY.md` Step 4.

**Take a fresh `wbrt` Backup before you Restore** — a restore rewrites the
whole eMMC, and `/contents` (music library, playlists, `.scrobbler.log`) is
inside it. Save to a **new filename**; never overwrite the known-good image.

---

## 8. Quick reference

```bash
# First-time install (Cinder not yet on device):
bash cinder-home/build.sh dev
bash cinder-home/tools/pack_upg.sh dev
# → put device in MSC mode, attach via usbipd if WSL2
sudo tools/flash.sh --push cinder-home/dist/dev/cinder-home
sudo tools/flash.sh --push cinder-home/dist/dev/cinder-umount
sudo tools/flash.sh --push cinder-home/dist/dev/cinder-power
sudo tools/flash.sh --push cinder-home/dist/dev/cinder-msc
sudo tools/flash.sh cinder-home/dist/dev/cinder_home_install.upg
# → unplug USB, boot, wait 20s

# Iteration (Cinder dev already running):
./tools/cinder-install.sh                    # build + push + swap + reboot
./tools/cinder-install.sh --logs             # tail boot log
./tools/cinder-install.sh --status           # health check
./tools/cinder-install.sh --rollback         # restore previous binary

# Recovery:
# Boot with USB plugged in → stock (rung 0, always works)
sudo tools/flash.sh --clear-latch            # clear bad-boot latch (rung 3)
sudo tools/flash.sh uninstall                # full uninstall (rung 4)
# wbrt eMMC restore                          # last resort (rung 5)
```

---

## Editing settings off the player

Everything on the Settings pages lives in one text file, `cinder_settings.conf`, at the top of the
player's storage. The installer also puts two reference files beside it:

- `cinder_settings.example.conf` lists every setting, one per line and commented out, with its
  default and what it accepts, in the order of the Settings pages.
- `cinder_advanced.conf.example` lists the rarely needed switches (power, own FLAC engine, and so on).

To change settings from a computer: put the player in USB mode, open `cinder_settings.conf` in a
plain text editor, add or edit a line copied from the example (without the `#`), save, and restart
Cinder. For an advanced switch, copy `cinder_advanced.conf.example` to `cinder_advanced.conf` and
remove the `#` in front of the lines you want.

A line Cinder cannot use is ignored and that setting keeps its default, so a typo cannot stop it
starting. To reset every setting, use **Settings ▸ System ▸ Reset settings**. Cinder changes only
the line of the setting you change, so your comments stay. Settings that only v0.5 has (their names
start with `v5_`) are in `cinder_v5.conf` beside it. A browser page for this, beside the theme
editor, is planned.

## See also

- [`README.md`](README.md) — project overview, why, repo layout
- [`RECOVERY.md`](RECOVERY.md) — full recovery runbook, escape ladder, crash supervisor
- [`UNINSTALL.md`](UNINSTALL.md) — uninstall procedure
- [`CLAUDE.md`](CLAUDE.md) — full environment setup, host pipeline, device procedure writeup
- [`docs/adb_setup.md`](docs/adb_setup.md) — adb setup details (Windows + WSL2)
- [`docs/ROADMAP.md`](docs/ROADMAP.md) — what is planned, and where help is wanted; [`docs/DEVICE_CHECKLIST.md`](docs/DEVICE_CHECKLIST.md) — the device run sheet
- [`cinder-home/STATUS.md`](cinder-home/STATUS.md) — feature status matrix, what works / what doesn't
- [`cinder-home/build.sh`](cinder-home/build.sh) — the build script itself (heavily commented)
- [`tools/flash.sh`](tools/flash.sh) — the MSC + UPG flasher (heavily commented)
- [`tools/cinder-install.sh`](tools/cinder-install.sh) — the adb installer (heavily commented)
