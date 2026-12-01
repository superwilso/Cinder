# Plan: hardware first

> **State (2026-12-01): Live.** The plan for everything below the app (audio, Bluetooth, library index, boot). Order: [Next steps](#next-steps-2026-11-19-evening); its player tests are rows 51.x of [`DEVICE_CHECKLIST.md`](DEVICE_CHECKLIST.md).

Started 2026-11-18. The question: if the NW-A50's hardware is the only limit, what should Cinder
stop depending on? This file is the plan and the research ledger. Each phase has its research gate
(what must be known before code), what it removes, and how it is checked on a player.

## The finding behind it

Cinder runs inside Sony's userland and drives about 28 closed services. Most of the project's
hardest bugs come from that layer, not from the hardware:

- reboots when a Sony service restarts or one IPC call hangs (`fr_hang`, the shutdown barrier);
- the library store, written by Sony's scanner, which an unclean shutdown can corrupt;
- PlayerService's FLAC decoder (libFLAC 1.3.2) cannot play 32-bit files;
- Bluetooth: an opaque stack (`mtkbt` + `libBtMw`), connect jams, volume that stops working.

The hardware is reachable without that layer: the kernel builds from Sony's source, the
CXD3778GF is a plain ALSA card with six playback devices (hi-res, standard, DSD, low-power), the
Bluetooth controller has a raw HCI character device (`/dev/stpbt`), and Cinder already decodes
MP3 and AAC itself (internet radio, media servers, "Play to this player").

**The order below takes what each step gives back for the least risk first.** Every phase stands
on its own; none needs a later one.

## Measured 2026-11-18 (owner's NW-A55, dev build)

| What | Reading | Source |
|---|---|---|
| Bluetooth listening, screen off | 9.7 %/h (62 mV/h), 0.82 h | `tools/battery_track.sh report`; the tracker's `pcm` column only sees the jack, so it filed this as "idle" |
| Screen on | 51.7 %/h, 0.19 h (thin) | same run |
| Suspend to RAM when idle off the cable | works (`resumed from RAM r12=0x20` after Power) | `cinderhome.log` |
| Suspends that end within 6–20 s without a key | 3 in a row after a Bluetooth drop: `r12=0x7fffffff`, `0x7fffffff`, `0x400` (LOW_BAT) | `cinderhome.log` 2800–2850 s |
| `cinder-home` resident memory | 115 MB of 467 MB; 32 MB free | `/proc/*/status` |
| Sony services resident | each `hagodaemon` 1.2–11.7 MB, plus a 1 MB `logwrapper` per service | same |
| AVRCP down while A2DP streams | `AvSrc=5 Avrcp=1` after player-initiated connects: 7 volume steps unanswered, one Cinder repair (hang-up + redial) | `cinderhome.log` 4148–4697 s |

## Phase 0 — Bluetooth volume and the drops it causes

**What is wrong.** When the player redials the headphones (`RequestLastDeviceConnection`), A2DP
comes up and AVRCP sometimes does not. Volume presses then reach nothing, and Cinder's repair
(`bt_vol_watch.h`) hangs up and redials once per boot. That repair is a disconnect the listener
hears. The headphones connecting by themselves did not show it.

**Where Sony decides.** `libBtMw.so` `FUN_00027920` (the A2DP source state handler): on the
connect event it records whether the previous state was 3 (`+0x4d = state == 3`), and on the next
event connects AVRCP only if that flag is set — directly (`btmwAvrcpSrcConnect`) or after
1 s through timer `0x52`. A connect that completes from any other state never opens AVRCP, and
nothing retries. `btmwAvrcpSrcConnect` is exported.

**Research gate — answered 2026-11-18.**
1. *Which states miss the connect:* not needed for the fix below, which does not depend on why.
2. `btmwTimerStart(id, n, unit, fn, arg)` is exported, takes its own mutex (safe from any
   thread), and runs `fn` on the middleware's timer thread (unit 1 = ms). Timer `0x52`'s callback
   (file `0x1878d`, not exported) checks the A2DP state and opens AVRCP. A watcher can pass its
   own callback that calls the exported `btmwAvrcpSrcConnect()`; that function does nothing
   unless AVRCP is disconnected (`+8 == 1`), but it does not check A2DP, so the watcher must.
3. `cinder-hagowrap` already loads `HAGO_DIR/<first service name>.so` into any service:
   `preload/BtCommonService.so` lands in `hagoromo27`, which maps `libBtMw.so` (checked on the
   player). Readers: `btmwAvSrcGetInstance()` (+4 = A2DP state, 5 while streaming) and
   `btmwAvrcpSrcIsDisconnected()`.

**Fix, two steps.**
- *a, Cinder only:* 4 s after any link-up, read `GetAvrcpConnectionStatus`; A2DP up and AVRCP down
  → repair at once (before anyone presses volume), allowed more than once per boot, never twice
  within a minute.
- *b, the real one:* a watcher in the Bluetooth process that opens AVRCP on the middleware's
  thread when A2DP is up without it for 2 s. No hang-up.

**Open, noted 2026-11-18 for later.** Twice right after a connect, holding volume up made the
headphones report 40 → 72 (and 40 → 76), then a report of exactly 38 with no key pressed, then
the climb resumed. Part of it was Cinder's held-key repeat advancing the bar several steps per
tick on a sink that claims absolute volume (fixed the same day: Bluetooth repeat is one step per
tick). Who sends the 38 is not known: Sony's transmitter or VolumeService pushing a stored level,
or the headphones. If it still happens with the repeat fix, look here first; an own Bluetooth
stack (Phase 4) would remove the question.

**Check.** Headphones off, reboot, switch them on and let the reconnect ladder link them, ten
times: `Avrcp=2` within 3 s every time, no `bt-vol: … no answer` lines, no redial.

## Phase 1 — Battery

**Research gate.**
1. Make the tracker honest: count Bluetooth playback (Cinder's own state, not the jack PCM) so
   "idle" means idle.
2. `r12=0x7fffffff` after a suspend: an aborted suspend (woken before the CPU went down) or a
   reading taken too early. `icx_pm_helper` and `/proc/last_kmsg` say which.
3. The screen-on cost split: backlight vs the 1040 MHz floor Cinder holds while the screen is on
   (the scroll-stall fix) vs the render loop. One reading each, same brightness.
4. Bluetooth listening: a stock-firmware reading with the same headphones and codec, to know
   whether 9.7 %/h is Cinder's cost or the radio's.

**Lead, 2026-11-18.** After the headphones dropped (case closed, screen dark), three suspends in
a row ended 6–20 s in with `r12=0x7fffffff` twice and `0x400` (LOW_BAT) once. The reconnect
ladder retried at each resume, but its timer runs on Cinder's clock, which stops in suspend: the
retry is what an overdue timer does on waking, not the waker. What ends these suspends is open.
`spm_r12` is copied from SPM's PCM register 9 only after SPM really slept
(`mt_spm_sleep.c` `spm_output_wake_reason`), so `0x7fffffff` is a value SPM returned, not a stale
one. The kernel prints its own decode on each resume (`[SPM] wake up by … (r12)(raw_sta)`):
the next time it happens, `dmesg | grep "wake up by"` before the buffer rolls.

**Levers, in order of expected size.** The 1040 MHz floor only while a finger is down or a
scroll is moving; nothing in Cinder's loop waking with the screen off; the aborted suspends;
Sony's 10 Hz pollers (`KeyService`, the LED thread).

**Check.** `tools/battery_track.sh` runs of at least an hour per state, before and after.

## Phase 2 — Cinder's own library index

**Today.** `cinder-db` reads Sony's `/db/MTPDB.dat`; Sony's `MediaScanner` writes it; Cinder
keeps a known-good copy and restores it on damage (`db_snapshot_keep`/`_restore`). PlayerService
takes plain paths (`NodeTrackSequence` passes a `uri` starting with `/` through untouched), so
playback does not need Sony's index. `cinder_stats.tsv` is already keyed by path. The queue
(`queue.conf`, `resume.conf`) and playlists hold MTPDB object ids.

**Plan.** A Cinder scanner: walk `/contents/MUSIC` and the card, compare size + mtime with its own
index (SQLite on `/contents`), read tags only for what changed. Object ids carry over: on the
first run each track takes its MTPDB id by path, new tracks get ids above the highest; the queue
and playlists keep working untouched. Sony's scanner is no longer called by Cinder.

**Research gate.**
1. Tag readers for every format the player lists: FLAC, MP3 (ID3v2.2–2.4, v1), MP4/M4A/ALAC,
   WAV, AIFF, DSF, DFF, APE, WMA (ASF), and the embedded art each carries. Cinder already reads
   several for lyrics and ReplayGain.
2. SensMe. The channel bitmask is computed on the player by Sony's `Smu` code inside
   `libMediaStoreService.so` (`0x540dc` → `0x568a8`), not exported. **Decided:** Cinder keeps
   asking Sony's scanner to run in the background, and the index takes only the SensMe values
   from MTPDB, by path. A damaged MTPDB then costs SensMe data until the next scan, not the
   library.
3. *Measured:* the owner's card holds 4,835 files under `MUSIC` (4,773 FLAC); a full walk takes
   2.4 s; reading the first 8 KB of 400 files from a cold cache took 13.7 s through the shell
   (34 ms a file, fork included), so a first scan is 1–2 minutes and later ones read only changed
   files.
4. What else reads MTPDB: Sony's stock UI after "boot to stock" (it rescans itself), and Sony's
   own MediaStoreService scans after USB (cannot be stopped from Cinder; it no longer matters).

**Built 2026-11-19 (night): the index, not yet the switch.** `cinder_db::index` (player/cinder-db/src/
index.rs): walks `/contents/MUSIC` and `/contents_ext/MUSIC`, skips files whose size and mtime are
unchanged, reads FLAC tags (STREAMINFO length, Vorbis comments; an ID3v2 tag in front is skipped),
keeps each track's MTPDB id by path and gives new files ids above MTPDB's, drops rows for files that
are gone. One small write per changed file, so a reboot mid-scan costs only that row. Lives in
`/db/cinder/library.db` (ext4, never shared over USB, ~80 MB free): `/data` is a 35 MB partition
and an install needs about 8.5 MB of it free (a 1.7 MB index there blocked one); a night on
`/contents` showed FAT doubling a first scan (91 s against 43 s). Dev hook: `touch /tmp/cinder_index.scan` logs the comparison with MTPDB.

On the owner's player: **4,914 tracks and 441 albums, identical to MTPDB, every id carried over**;
first scan 43 s, a scan with nothing changed 3.3 s. 22 tracks differ, all deliberately: where a file
repeats ARTIST (`Dead Calm` + `Masumi`) Sony keeps the last value and the index the first (the main
artist), and Sony keeps a trailing space in a title that the index trims. Other formats are indexed
by path with the file name as title (no ID3/MP4 reader yet; the owner's library has none).

Next: the UI's `Library` built from the index instead of MTPDB (albums by album artist + album, ids
unchanged so queue/playlists/likes/stats keep working, SensMe values joined from MTPDB by path),
then a scan after USB and at boot instead of asking Sony's scanner, then ID3 and MP4 readers.

**Check.** Same track, album and artist counts as MTPDB on the owner's library (passed for the
index); add/remove/rename over USB shows up in seconds; a forced reboot mid-scan loses nothing.

## Phase 3 — Cinder decodes, Sony's sound service still plays

**Found 2026-11-18.** `libSoundService.so` is a public client library:
`SoundService::CreateTrack(TrackType, TrackParam const&, Err*, vector<string> const&)` returns an
`AudioTrack` with `Start`, `Write(TrackBuffer{ptr,size}, …)`, `Pause`, `Stop`, `Drop`,
`SendEos`, `SetMute`, `SetSourceType`; there is a `DsdTrackParam` overload for native DSD. Five
Sony players use it (PlayerService, AudioInPlayer, BtPlayer, OneTrackPlayer,
UsbDeviceAudioPlayer). `AudioInPlayerExhal` is the template: `MakeTrackParam` fills rate (+0),
bits (+4: 16/24/32), channels (+8), bytes per sample (+0x2c: 2/3/4) and fixed fields;
`CreateTrack(type 0, …)`; then `Write` loops a period at a time. The service applies Sony's whole
effect chain (DSEE HX, the EQs, VPT, DC Phase, Vinyl), the output power policy, and routes to
Bluetooth itself (it holds the transmitter socket).

**So Cinder can own decoding and keep every Sony effect.** It removes PlayerService's limits:
32-bit FLAC, the IPC hangs, the queue rebuilds; and gives true gapless and crossfade, because
Cinder writes one continuous stream.

**Research gate.**
1. *Answered:* every Sony player (PlayerService, BtPlayer, USB-DAC, AudioIn) creates **type 0**
   (`music`), so they are mutually exclusive by design; the client creates the shared memory
   (`shm_open` `O_CREAT|O_EXCL|O_RDWR`, mode 0660) and Sony's `system` user is uid 100, the
   same as `cinder-home`, so permissions are not in the way. `TrackParam` is 0x64 bytes;
   AudioIn's fill (above) covers 44.1–192 kHz at 16/24/32 bits.
2. *Answered:* with nothing playing there is no `TK_MUSIC` shared memory, so PlayerService holds
   no track while stopped. Still to see on the player: effects and Bluetooth routing on a track
   PlayerService did not create (first spike), and what `SetSourceType` must say for DSEE HX.
3. Decoders: FLAC (pure Rust), MP3 (minimp3, in tree), AAC/ALAC (FDK in tree / pure Rust ALAC),
   WAV/AIFF, DSD (raw, through the DSD track). WMA, APE and MQA stay on PlayerService: the engine
   falls back per file.
4. Seek, pause, position reporting and the analyzer tap with Cinder as the producer.

**Spike, 2026-11-18: PASS on the jack.** `cinder-probe --sstrack [s] [hz]` (dlopens
`libSoundService.so`, runs as uid 100 via `busybox setuidgid system`) played a 440 Hz tone through
Cinder's own type-0 track: `pcm4p` (`hw:0,4`, the jack's music output) RUNNING, 5.0 s written in
4.1 s with no short writes (the service's queue paces `Write`), the track and its shared memory
gone after delete. The call order is AudioInPlayerExhal's: CreateTrack → Init (+0x08) →
GetTrackEnvironment (+0x0c, period 8192 bytes at 44.1/16) → Start (+0x10) → Write (+0x14) … →
Drop (+0x2c) → Stop (+0x30) → delete (+0x04). Start without Init answers 1 ("track is not
started").

**Two traps learned.** (1) A track whose process dies without deleting it is never freed:
PlayerService then cannot create its own and music is silent until a reboot (happened twice in
the spike; the probe now releases its track from the crash handler). The engine must delete its
track on every exit path, and the launcher's supervisor must know a dead `cinder-home` can leave
one. (2) A paused PlayerService keeps its track; it has to be closed
(`cinder_audio_release_sequence` + `cinder_audio_close_player`, as FM does) before Cinder's track
can exist. Dev flag for that: `touch /tmp/cinder_player.release`.

**Cinder's own FLAC decoder, 2026-11-18.** `player/cinder-core/src/flac.rs`: 4- to 32-bit,
i64 prediction, CRC-8-checked frame sync, SEEKTABLE or bisection seek, C interface
`cinder_flac_open/info/read/seek/close`. Host tests: five fixtures (16-bit LPC and fixed, 24-bit
96 kHz, 32-bit, mono) and five of the owner's tracks decode to their own STREAMINFO MD5; seeks are
sample-exact. On the player (`cinder-probe --sstflac <file> [s]`): a 16-bit Rumours track played
through Cinder's track at **22× real time** (about 4.5 % of a core); a 32-bit test file played as
**`S32_LE` at the DAC**, 28× real time — the file class that hangs PlayerService. (The owner's
"Sprain – Anything" is now 16-bit in the library, so no real 32-bit track was at hand.)

**Bluetooth and effects: PASS 2026-11-18** (owner listening, LDAC headphones). The same Rumours
track through Cinder's track went to the headphones by itself — no jack PCM open, BTIF at about
500 interrupts a second — and with Sony's 10-band EQ moved to +10/+10/+6 dB on the lowest bands
(`devset.sh eq=…`, applied live) the owner heard the change. So a Cinder-decoded track gets Sony's
routing and effect chain exactly as PlayerService's does. Phase 3's gate is passed: next is the
engine (FLAC through Cinder's track, PlayerService kept for every other format).

**The engine, built 2026-11-18** (`cinder-audio/src/engine.hpp`, off unless `own_engine` is in
`cinder_advanced.conf`). An all-FLAC queue goes to Cinder's track; any other queue stays with
PlayerService, which is closed first so its track is free. Songs of one format follow each other
in one track (gapless); a change of rate or depth drains, then opens a new track. Play, pause,
seek, next and previous (song and album), Up Next edits, repeat one, ReplayGain and position all
go through it. Mono plays on both sides; files with more than two channels are skipped. Because
the device build aborts on a Rust panic, the decoder was fuzzed with 35,000 damaged copies of the
fixtures (`damaged_files_never_panic`, `CINDER_FLAC_FUZZ=N` for more); it found a seek underflow
on truncated files, now fixed, and the predictors now wrap instead of overflowing. Installed on the
owner's player with `own_engine` on. **Device test, 11-18 night (checklist 51.28):** play, pause, resume, seek, the resume position, repeat one, next, previous and an automatic song change (PCM never stops; Now Playing follows) pass. Not yet driven: album skip, 32-bit through the engine, end of queue.

**Mixed queues and crossfade, built 2026-11-18 (night).** The engine now takes any queue whose
first song is FLAC; at the first song that is not (reached by playing on, or by a skip), it plays
out and hands the whole queue to PlayerService at that song (`cinder_audio_engine_poll`, on the
shell's 1 s housekeeping, because Sony's player is driven from that thread only). One way only:
PlayerService keeps the queue it was handed. Not device-tested: the owner's library is all FLAC
(no other audio file on either store). Crossfade: `crossfade=N` (seconds) in
`cinder_advanced.conf`, off by default; between songs of the same rate and depth the next song is
opened N seconds before the end and mixed in with linear gains; repeat one, a pause or a seek
cancel it. On the player with `crossfade=4`: the next song started during the old one with the PCM
never stopping and Now Playing following; the timestamped trace (11-19) shows the fade starting
4.0 s before the end and the new song heard 0.6 s later. The owner's ear decides the curve. The end
of the queue frees the track, and repeat-all restarts it through the engine. A seek that arrived
while a start was still opening the track used to be dropped (`go` only jumped when `playing`);
the engine now tracks "paused by the listener" instead.

**Check.** The owner's library plays end to end with effects audibly on, over the jack and LDAC;
the 32-bit file plays; gapless album shows no gap at the jack (capture rig).

## Phase 4 — Own Bluetooth stack (spike first)

**Found.** `/dev/stpbt` (MTK's HCI channel, 192:0, `system`) exists; the kernel has no Bluetooth
core (`CONFIG_BT` unset, no `/dev/vhci`). The Wi-Fi work already built kernel modules from Sony's
tree plus backports; Bluetooth is in the same backports.

**What it would give.** An open stack (BlueZ) with a known connect and reconnect policy, the
headphones' battery level, codec control, and logs. LDAC from Android's open encoder (Apache 2.0),
aptX from an open implementation, AAC from the FDK already shipped.

**What it costs.** Everything Sony's Bluetooth services do today must exist again: A2DP source and
sink (receiver mode), AVRCP both ways, NFC pairing, the BLE remote. Weeks, not days.

**Spike (go/no-go, read-only to Sony's setup).** Build `bluetooth.ko` + `hci_vhci.ko`; with
`mtkbt` stopped, bridge `/dev/stpbt` to `/dev/vhci`; `btmgmt info` must show the controller and a
scan must find the headphones. Open: whether the chip needs vendor init commands beyond what the
WMT driver does at power-on.

**Read 2026-11-18 (kernel source and firmware, nothing run).** The MT8590 uses the built-in
`conn_soc` driver: opening `/dev/stpbt` powers the Bluetooth core on through WMT
(`mtk_wcn_wmt_func_on`) and closing it powers it off; `read`/`write` pass raw H4 bytes from STP's
queue, so a bridge must split the stream into whole packets before handing each to `/dev/vhci`.
The vendor init lives in `libbtdrv.so` (`BT_InitDevice` → `GORM_Init`): it reads the 64-byte NVRAM
record `/data/BT_Addr` (address, voice, codec, radio, sleep, feature, TX power offset and coex
fields, per its own log format) and sends vendor HCI commands built from it, starting with
`GORMcmd_HCC_Set_Local_BD_Addr`.

**The power-on commands, decoded 2026-11-18** (`bt_init_script_consys`, seven builders in
`libbtdrv.so`; `persist.mtk.wcn.combo.chipid` selects the table; offsets are into the 64-byte
`/data/BT_Addr` record, whose fields run address 6, voice 2, codec 4, radio 6, sleep 7, feature 2,
TX power offset 3, coex 6):

| # | HCI opcode | Parameters | What |
|---|---|---|---|
| 1 | `0x1009` then `0xFC1A` | 6 bytes, record 0x00 | read the chip's address, then set the one in the record |
| 2 | `0xFC79` | 6 bytes, record 0x0C | radio settings |
| 3 | `0xFC93` | 3 bytes, record 0x1B | TX power offset |
| 4 | `0xFC7A` | 7 bytes, record 0x12 | sleep mode |
| 5 | `0x0C03` | none | HCI Reset |
| 6 | `0xFCBE` | `05` | firmware log on, only if `persist.bt.contdebuglog` is set |
| 7 | `0xFC5F` | 42 bytes, fixed | firmware log setup, same condition |

So a BlueZ bridge needs no firmware download and no undocumented handshake: open `/dev/stpbt`
(WMT powers the core), send 1–5 built from `/data/BT_Addr`, then hand the stream to `/dev/vhci`.
Commands 6–7 are optional.

**Bridge for the spike only.** A `/dev/vhci` bridge puts a user process in the path of every
packet (hundreds of wake-ups a second on LDAC). Shipping, the same job belongs in a small kernel
module that registers an `hci_dev` and calls STP directly (`mtk_wcn_stp_send_data` /
`_receive_data`, the functions `stp_chrdev_bt.c` wraps), with no user-space hop, which is fewer
copies than Sony's own stack (`mtkbt` also reads `/dev/stpbt` from user space). It ships with the
kernel option (partition 8). Battery: Bluetooth listening is dominated by BTIF interrupts (about
500 a second), not the codec, so the bigger lever is fewer, larger transfers; measure the
interrupt rate under BlueZ against Sony's before deciding. The voice, codec, feature and coex fields are not sent at power-on
(Sony's stack may send them later, at SCO or coex time; the HCI trace would show it).

## Phase 5 — Boot time and memory

**Measured 2026-11-18, an hour after boot:** 46 MB resident (34 MB anonymous), so most of the
115 MB below grows with use (art, fonts, the library model), not at start.

**The memory line, 2026-11-18.** `cinder-home` logs `mem (…)` every 30 minutes (and on
`touch /tmp/cinder_mem.report`, dev builds): resident, malloc's heap, and the UI's own holdings
(`cinder_mem_report`: thumbnails, covers, Now Playing art, scaled and gradient caches, glyphs,
device fallback fonts parsed, library size). First reading, a minute after boot: resident 47 MB,
heap 30 MB (27.8 MB in use) plus 5.7 MB mmapped; thumbnails 3 MB (441), Now Playing art 0.7 MB,
glyphs 18 KB, no fallback font parsed; 4,914 songs, 268 albums. About 24 MB of the heap is not in
those counters yet (library rows, parsed bundled fonts, Sony's client libraries). The 30-minute
lines over a day of use show what grows toward the 115 MB below.

**Measured earlier.** Of `cinder-home`'s 115 MB, 94 MB is anonymous mappings and 14 MB heap; libraries
are small. The split inside the 94 MB needs Cinder's own counters (art caches, parsed fonts, the
library model, frame buffers).

**Research gate.** Why `cinder-home` holds 115 MB (art caches, fonts, framebuffer shadows); which
Sony services Cinder never calls (candidates: OneTrackPlayer, AudioAnalyzer, Recorder,
RemoteCmdInjCtrl, Nfc, Memmon, Update) and whether `appmgr` or the shutdown barrier waits on
them. Removing a service is a boot-image (`init.hagoromo.rc`) change on partition 8, which the
kernel option already writes.

**Read 2026-11-24 (boot script, firmware, Cinder's source; nothing run).** Every service runs in
its own `hagodaemon` (28 `sub_sm` daemons). The master, `hagoromo1`, is started with
`daemonNum=28`, and `libpstcore.so`'s `ServiceManager` counts sub-daemons in
(`SetDaemonSubCount`, `NotifyReady`), so readiness waits for all 28 and removing one means
removing its `service` block **and** lowering `daemonNum` to match, or the master waits for a
daemon that never comes. `ServiceManager::TimeMeasure` / `GetLatestLog` suggest Sony logs its own
per-service start times: read those on the player first (no change needed) to see which daemons
are slow, before choosing. Candidates by Cinder's use (a name search of `cinder-home/src`,
`player/cinder-ffi/src` and `cinder-audio`):

| Daemon | Service | Cinder uses it? |
|---|---|---|
| hagoromo10 | OneTrackPlayerService | no |
| hagoromo15 | RecorderService | no (FM recording is Cinder's own `fmrec`, through AudioIn) |
| hagoromo21 | RemoteCmdInjCtrlDaemon | no |
| hagoromo26 | MemmonService | no |
| hagoromo7 | UpdateService | not by name; the on-player update arms Sony's boot-time updater through NVP (`cinder-power update`), so check the updater does not call it before removing |
| hagoromo4 | EventRouter | not by name, but Sony's own services may route through it: keep |
| hagoromo16 | AudioAnalyzerService | **yes** (the analyzer shim) |
| hagoromo25 | NfcService | **yes** (NFC) |
| hagoromo12 | NcServiceFw | **yes** (noise cancelling) |

Sony's services also call one another, so a "no" here is a candidate, not a verdict: each removal
is one boot with the cable escape armed, then a check that playback, Bluetooth, USB and power off
still work (power off waits on an ACK from every service, so fewer services also shortens it).

**Check.** The boot timeline (`docs/` boot measurements) before and after; free memory after an
hour of use.

## Next steps (2026-11-19, evening)

**Done 11-19:** the engine's timing (no fault), the library index (identical to MTPDB, MP3/MP4
readers, re-read on a rules change), `/data` headroom (art cache and index on `/db`), the
no-screen command channel (`devctl.sh cmd`, `queue save|restore`), and Phase 4's spike in full:
the core powers on from our code, Linux's stack drives it over a vhci bridge, pairs, reads the
endpoints and sends AAC (51.31, 51.32). Details are in each phase above.

The order: finish what is nearly finished, then answer the one question that decides how the
Bluetooth stack is built, then build it in steps that each stand alone. Owner-only steps are
marked; everything else runs with the player on the cable.

1. **Finish Phase 3 on the player** (about 1 h, no owner). *11-22:* through the engine (marker
   `/contents/cinder_own_engine`), an all-FLAC album starts, Next steps through it, Next on the last
   song does nothing (as Sony's player), the queue ends cleanly at the end; **gapless passes on the
   rig** (a DJ-mix join: no 1 ms window under −36 dB, music −26, floor −47). Repeat-album was
   inconclusive (the jack was unplugged at that moment, and one `now #9` line named the next file):
   re-run it. Still open: the 32-bit FLAC. Drive album skip, end of queue and
   repeat-album through the engine with `devctl.sh cmd`; play a 32-bit FLAC through the engine
   (needs one 32-bit file the owner agrees to add, or a path in `/tmp` the dev channel can play).
   Then the gapless check on the capture rig (owner plugs the jack lead in).
   *11-24 (devctl):* album skip at both edges, end of queue and repeat album pass through the engine; repeat album needed a fix (a queue edit renumbered the list under the engine thread's own indices, `engine.hpp` `rebase`). Left: a skip between two albums, the 32-bit FLAC.
2. **Phase 2 to default** (a week of use, then 30 min). `own_index` on for the owner's daily use;
   the 30-minute memory line and a scan log per boot show cost and drift. If nothing differs for
   a week, the index becomes the default source and MTPDB the fallback; a Sony rescan cut short
   by a reboot (which can leave MTPDB with 0 tracks) stops emptying the Library. SensMe keeps Sony's scanner.
3. **Phase 4 research gate: where Sony's effects go on Bluetooth** (half a day, read-only). Today
   Sony's sound service applies DSEE, the EQs and the rest, then hands PCM to the transmitter
   over the `bttransmitterservice` socket (type-1 handshake frame first, documented). Our own
   stack must take that processed PCM, or Bluetooth listening loses the effects. Questions: does
   the sound service route to that socket only while Sony's stack reports a connection; can our
   process own the socket name with Sony's Bluetooth stopped; what frame types 0/1/2 carry. The
   answer picks the design: (a) our stack sits behind Sony's socket and keeps every effect, or
   (b) Cinder's engine feeds our encoder directly and the effects are Cinder's own (EQ only).

   **Answered 11-22 (read-only: decompilations + one `/proc/net/unix` read on the player):**
   - *Who decides.* `BtTransmitterService` reports AvSrc status → `ConnMgrServiceFw`
     (`AvsrcListener`: status 4 or 5 = connected) → `PathMgrServiceFw::InformDeviceEnabled(device,
     enabled)` sets a per-device flag (`this+0x78+dev*4`) → `ResolveOutputDevice` /
     `GetSuitableMediaPlayDevice` rank 5 (A2DP) over 4 (UAC), 3, 1/2 (headphones) → the sound
     service's `RendererDmpMaster` maps the output device to a HAL (`GetMapDevToAudioHal`) and builds
     `libaudiohal-a2dpsnksingletrack` → `AudioHalOutA2dpSnk::SetOutputParam` connects the socket
     (`IpcSocketClient::Open`: `[u32 1][u32 28][28 B]`, then PCM). So the sound service sends to the
     socket **only while PathMgr has A2DP enabled**, and PathMgr learns that from Sony's stack.
   - *Who owns the name.* `@pst::services::bttransmitterservice` is bound and listening with
     Bluetooth **off** (`bt_on=0`, read 11-22): Sony's service binds it when it starts, not on a
     connection. Our process cannot take the name while Sony's service runs.
   - *Frames.* type 0 = no payload, 1 = 28-byte PCM config (+4 channels, +20 a flag, +24 rate Hz;
     switches the fd to raw S16 PCM), 2 = 12 bytes (not yet decoded). Unknown type = close.
   - **So (a) is reachable with what Cinder already has:** `libcinder_mono.so` is already loaded in
     SoundServiceFw — wrap `connect()` there and point the A2DP HAL's `\0pst::services::
     bttransmitterservice` at our own listener while our stack is up (Sony's service keeps its name,
     untouched); and tell PathMgr A2DP is enabled (`InformDeviceEnabled` over pst, the client pattern
     `cinder-probe` already uses for PathMgr `SetPath`). Effects stay; volume needs care (VolumeService
     treats device 5 as AVRCP absolute volume). **Owner chose (a), 11-22: keep the effects.**
   - **Data path proven on the player, 11-22.** `libcinder_mono.so` now redirects the A2DP HAL's
     `connect()` while `/tmp/cinder_a2dp_target` names an abstract socket (no file = no change; host
     test in `tools/mono_shim_test.c`, also under qemu). With Sony's Bluetooth connected (so PathMgr
     already routes to A2DP) and `cinder-probe --a2dp-listen cinder.a2dp 20` listening, Play sent the
     sound service's stream to the probe: type-1 frame `02 00 00 00 … 10 00 00 00 44 ac 00 00`
     (2 ch, flag 16, 44100 Hz), then 176 kB/s of PCM after Sony's effects (real stereo music in the
     5 s capture), closed on pause. Target removed → the next Play went to Sony's transmitter again.
     No pst calls were needed while Sony's link is up; with our own stack in its place,
     `InformDeviceEnabled(A2DP, 1)` is what keeps PathMgr routing there. First device test
     (owner present, pst calls into core services): `InformDeviceEnabled(A2DP, 1)` with a probe
     listening on a test name behind the connect() wrap; expect the type-1 frame, then PCM.
4. **Phase 4a: an A2DP source that stays connected** (2–3 days, owner for listening). In one
   process, still on the vhci bridge: keep link keys in `/data/cinder/bt/` and load them at start
   (no pairing mode after the first time); reconnect to the last device; real music instead of
   a tone (from step 3's choice); AVRCP for volume and the buttons. Opt-in switch, Sony's stack
   stopped while it runs and started again after. Check: an album end to end, volume, pause from
   the headphones, a walk out of range and back.

   **Built 11-22 (first slice, device test pending):**
   - *The route.* PathMgr has no IPC call that sets the A2DP flag; only ConnMgr's listener does, on
     Sony's stack's word. `cinder-pathwatch.c` (preload, PathMgrServiceFw.so) stands in front of
     `PathMgrServiceServiceImpl::Start()` (a PLT call inside Sony's library) to learn the object,
     then holds the flag with Sony's own `InformDeviceEnabled(A2DP, 1)` while
     `/tmp/cinder_a2dp_target` is fresh, and releases it when it goes stale. The mono shim's
     redirect ignores a target older than 5 s too, so a stack that died holds nothing.
   - *The link.* `cinder-home/tools/btsource.c` loads the key Sony's stack saved for the headphones
     (`/data/Bluetooth/devdb/devdb`: 0x80-byte records, address, trusted, key, key type 5) into the
     kernel with pairing off: a wrong key fails the link and cannot create a pairing that replaces
     Sony's. It connects AVDTP with the player's real address, reconnects every 5 s while the
     headphones are away, takes the redirected stream (rate and channels from the type-1 frame),
     and sends AAC at the real-time pace, suspending on pause.
   - *Remote control (11-22 later).* The buds asked for SDP and, refused, never opened AVRCP.
     `cinder-home/tools/bt_ctl.h` answers SDP (A2DP source, AVRCP target, AVRCP controller with
     category 2) and AVRCP: their buttons go to Cinder's command channel, absolute volume is read and
     set. Cinder's volume keys step it while the target is fresh (`own_bt_volume_step`, via
     `/tmp/cinder_bt_volume`). With absolute volume the stream plays at 0 dB (the buds apply the
     volume, as under Sony's stack); without it, −20 dB (`/tmp/cinder_bt_gain` live).
   - *Capture.* `btbridge` writes every packet as btsnoop with `CINDER_BT_SNOOP` (the runner sets it;
     `btsource_run.sh snoop DIR`).
   - *Run it.* `cinder-home/tools/build_bt.sh`, then `cinder-home/tools/btsource_run.sh
     start ADDR | gain DB | log | stop` (Sony's Bluetooth off and on again through Cinder's switch,
     the dev command `bt 0|1`). Host test: `cinder-home/tools/test_pathwatch.sh`.
   - *Next in 4a:* Cinder's screen and route follow the own stack (today it believes the jack is in
     use: the jack's EQ profile, no Bluetooth panel), accepting the headphones' own reconnect,
     answering their AVDTP commands properly (a general reject today), the opt-in switch, one
     process instead of btbridge + btsource.
5. **Phase 4b: codecs** (2 days). LDAC from Android's open encoder (Apache 2.0, its own folder and
   licence like `cinder-aac/`), SBC (a small encoder of our own), AAC already done. Check: the
   headphones report each codec; no drops at 990 kb/s LDAC in the next room.
   *Built 2026-11-24, host- and qemu-tested, not yet on headphones.* `tools/bt_codec.h` picks LDAC,
   then AAC, then SBC from the headphones' endpoints and builds each configuration (LDAC passed
   over when the media channel's MTU is under 679 + 13 bytes); `tools/bt_enc.h` puts the three
   encoders behind one call: AAC as before, LDAC from AOSP's libldac (`cinder-aac/build_ldac.sh`,
   pinned commit, `-fsigned-char` because its tables keep -1 in plain `char`), and SBC from the
   firmware's own `libsbc_enc.so` (BlueZ's interface), so no SBC encoder of our own was needed.
   `CINDER_BT_CODEC=ldac|aac|sbc` allows one codec, to try each. Checks: `tools/bt_codec_selftest.cpp`,
   and `tools/test_bt_enc.sh` under qemu with the player's libraries (SBC decoded back by the
   firmware's own decoder at a 68–70 dB tone SNR; LDAC HQ at 909 kbit/s at 44.1 kHz, 990 at 48 kHz,
   every packet within the MTU). Open: LDAC's adaptive rate (AOSP's `abr/`, fed by the send
   queue), and Sony's certification note in libldac's NOTICE before LDAC ships to anyone.
6. **Phase 4c: the kernel HCI driver** (2–3 days). Replace the vhci bridge with a module that
   registers an `hci_dev` and calls STP directly, so no user process wakes for every packet.
   Measure BTIF interrupts and battery against Sony's stack with the same headphones and codec.
   Ships with the kernel option (partition 8 only; the little kernel is never touched).
   *Designed and built 2026-11-24, not yet loaded* ([`analysis/DESIGN_hci_stp.md`](../analysis/DESIGN_hci_stp.md)):
   STP already has a BlueZ mode that hands each Bluetooth packet to a registered callback, and
   every call needed is exported by the kernel image, so `wifi/bt/hci_stp.c` is an ordinary module
   (`wifi/build-bluetooth.sh` → `out/bt/hci_stp.ko`) loaded next to `bluetooth.ko`; no partition 8
   change after all. It runs btbridge's power-on commands as the device's setup and keeps its
   feature-page fix.
7. **Phase 4d: what Sony's stack does that ours must too** (a week, in pieces). Receiver mode
   (A2DP sink), headphone battery level, NFC pairing, the BLE remote. Until each exists, the
   switch hands that job back to Sony's stack.
8. **Phase 1, battery** (owner: an hour a run, the player left alone). Make the tracker count
   Bluetooth playback, then before/after readings for the engine, the index and our Bluetooth
   stack. Runs fit in any night the owner does not need the player.
9. **Phase 5, boot and memory** (after step 2). A day of 30-minute memory lines first; then which
   Sony services Cinder never calls and whether the boot waits on them (partition 8 change).

Phase 0's watcher (51.24) is passive: it needs a redial that loses AVRCP, which has not happened
since it was built. It is checked whenever the owner's headphones redial.

## Limits this removes

| Limit today | Phase |
|---|---|
| Volume stops reaching Bluetooth headphones; the repair hangs up | 0 |
| A 32-bit FLAC hangs playback | 3 |
| Gaps between tracks, no crossfade under Sony's player | 3 |
| Library lost or 0 tracks after an unclean shutdown mid-scan | 2 |
| New music waits for Sony's scanner (rounds of up to 60) | 2 |
| No headphone battery level; connect jams | 4 |
| 17 s boot, 32 MB free | 5 |
