# Device verification checklist

**What this is.** One ordered list of everything that can only be settled with the NW-A55 in hand,
consolidated from the places it was scattered: the old roadmap's P0 table, `STATUS.md`'s running
"device-unverified" notes, `docs/DEVICE_TESTS.md` (the ear tests), the old `ldac-bridge/TEST.md`,
`docs/BATTERY_BT.md` and the audits. Where a detailed procedure already exists this file links to it
rather than restating it. **The open rows grouped by setup are in
[`ROADMAP.md`](ROADMAP.md), Device tests.**

**Written 2026-08-24, after a working day of off-device work that produced fourteen fixes across two
PRs and touched nothing on hardware.** That is the point: the list below is what that work owes.

Ordered by **safety gradient** first (things that cannot affect boot, then things that can) and by
payoff within each phase. Every item says what to do, what a PASS looks like, and what to do if it
fails.

---

## Rules that do not bend

These are not preferences. Each one is written from something that already went wrong.

1. **A current `wbrt` backup exists before any write.** It is the only thing that recovers a brick on
   this device — there is no public USB DFU/EDL path for the audio SoC. A backup is
   device-specific: never restore one unit's dump to another, it overwrites the serial and the
   factory calibration with no recovery.
2. **Never write `/proc/regmon/<chip>/value.`** Reading the codec's registers is free; writing one
   changes the audio hardware under the running player, and the codec is the one part of this device
   with no software recovery path.
3. **Never write to the `BtTransmitterService` PCM fd without the handshake.** PCM sent while the
   connection is parsing frames is read as a type and a length, and a garbage length reaches
   `operator new[]` inside a core Sony service. That rebooted the device twice on 2026-08-11.
4. **Do not guess vtable slot indices** into Sony services. Recover them, or leave the feature off.
5. **Boot with the cable OUT.** A cable at boot is itself an escape route to stock; using it up on an
   ordinary boot means it is not there when a boot goes wrong. For a **cable-heavy session** —
   flash, reboot, flash, reboot, which otherwise lands on stock every time — take the opt-out
   explicitly and give it back at the end:
   ```sh
   sudo tools/flash.sh --cable-off     # cable at boot no longer escapes to stock
   sudo tools/flash.sh --cable-on      # PUT IT BACK when the session ends
   ```
   It is a **loan, not a setting** (`cinder-install.sh` treats its `/data` twin the same way):
   while it is set, rung 0 — the one escape that needs no filesystem, no shell and no working
   counter — is gone, and you will not notice until the boot you needed it. Rung 1 (the bad-boot
   counter, MAXBAD=4) still covers a build that will not start.
6. **Probe before repointing `.appcfg`.** The probe path has no easel lifecycle, so it cannot affect
   boot. Nothing that can affect boot happens until a probe run looks clean.

---

## Before the device is touched at all

| # | Check | Why it is here and not in CI |
|---|---|---|
| 0.1 | **`cinder-home/build.sh [stable\|dev]` passes** | This is the only gate that does the ARM link, the **GLIBC ≤ 2.23 ceiling** and the **qemu construction preflight**. CI deliberately does not carry the cross toolchain, so a green CI says nothing about whether the thing links for the device. **This gate earned its keep on 2026-08-25**: the tree did not compile for ARM at all — `2e95c3a` silenced an unused-parameter warning by commenting out a name that the `#if defined(__arm__)` body still used, which only host builds can skip. Note `build.sh` is not executable in a fresh checkout; run it as `bash build.sh dev`. |
| 0.2 | **`cinder-home/harness/run.sh` passes** | Thirteen scenarios, ~8 s — the strongest offline check of the app's *behaviour*, and what the fixes below were written against. **`build.sh` now runs it**, so 0.1 covers this; run it alone when iterating. |
| 0.3 | **`tools/release.sh`** if flashing a release | Rebuilds both channels, records their checksums in `PAYLOAD.sha256`, and uploads the files for the release workflow, which refuses any byte that does not match. |
| 0.4 | Escape ladder intact | Bad-boot counter → auto-revert → crash supervisor → kill switch → `wbrt` restore. `cinder-home/tools/test_launcher.sh` covers it offline and **now runs in CI**, so a green tick already says this. Run it by hand only if you changed the launcher. *(55 cases as a normal user; one of them uses `chmod`, which does not bind uid 0, so it skips itself when the suite is run as root.)* |

---

## Phase 0 — zero boot risk (probe and adb only)

Nothing here loads the easel lifecycle, so none of it can affect whether the device boots.

| # | Item | Do | PASS | If it fails |
|---|---|---|---|---|
| 0a | ~~**`ldac-bridge/TEST.md`** — the headline feature, **0% validated**~~ **Q1 PASS 2026-08-25** | `cinder-probe --ldac` (no flash, no stock boot needed) | `GetSocketName` = `pst::services::bttransmitterservice`, socket connected | **Q2 still open**: no capture PCM exists until the gadget is in UAC mode with a PC feeding audio, and that drops adb — hands-on |
| 0b | ~~**`cinder-probe --analyzer`** — has never been run once~~ **PASS 2026-08-25** | With music playing (`--pump` alongside) | Frames arrive | Recorded: **12 bands, LINEAR values ~0…1.7e6**, not dBFS |
| 0c | ~~**A `PlayStatus` dump with music actually playing**~~ **PASS 2026-08-25** | `cinder-probe --pump` | Position advances, `ALSA pcm4p = RUNNING`, listener fires | Also settled **3d**: `duration_raw` is **milliseconds**. Note `--play` is the framework-DEAD control and cannot connect — use `--pump` |
| 0d | ~~**`cinder-probe --discover`**~~ **PASS 2026-08-26** | `--discover <report> <media path>` on a FRESH BOOT | Non-zero PlayStatus bytes | **Done — full offset map recovered**: position `+0x48`, duration `+0x4c`, channels `+0x5c`, bits `+0x60`, rate `+0x64`, bitrate `+0x68`, playstate `+0x00`. The zeros were never "nothing was playing": `cinder-home` held the audio output, so `WMX_AudioOutput::Open()` failed `OMX_ErrorHardware` and the log blamed the file (`GAP_E_UNSUPPORT_FORMAT`). Run playback probes before touching the app. |
| 0e | **MediaStore re-scan probe** (§1a of the 08-23 audit) — **first half DONE 2026-08-25** | ~~Recover the `MediaStoreClient` vtable~~; then `strace -f` the `hagodaemon` hosting MediaStoreService across a stock USB-MSC disconnect | ~~The slot map~~, **and** whether a scan is app-driven at all | **No vtable needed**: `MediaScanner` is exported concretely — ctor takes `IMediaStoreService*`, plus `Scan()`/`ScanFile()`/`Cancel()`. `strace` is on the device at `/system/xbin/strace`; the MSC half still needs a real disconnect, which kills adb |

> **USB-MSC itself is confirmed working on device (2026-08-26).** What 0e still needs is not MSC but the `strace` ACROSS a disconnect, which kills adb — so it has to be started detached, survive the disconnect, and be read back afterwards.
| 0f | ~~**`--btwho`, `--inpath 2`, `--userpreset`**~~ **PASS 2026-08-25 (BT half pending a peer)** | With a peer linked and music playing | Consistent with the RE notes | `--userpreset` and `--inpath 2` match the notes exactly and the chain is restored on exit. `--btwho` read `GetBtStatus=7` (off) with nothing connected — the with-a-peer half needs headphones. **One anomaly:** under selector 2, `Eq6band` also reports `isproc is 1` — see the 08-25 results |

> **On 0e, and why the `strace` half is the important half.** §1a of the 08-23 audit raises a
> possibility worth settling before any IPC is written: the scan may not be app-driven at all. If
> `MediaStoreService` watches the volume being mounted, then Cinder's problem is that `cinder-msc`
> does the unmount and remount **itself** (`mount(2)` directly, because uid 100 cannot use init's
> path) and no Sony service is in the loop at the moment the volume changes. **The fix would then be
> in `cinder-msc`, not in a vtable call** — much cheaper and much safer.
>
> I could not narrow this off-device: `artifacts/` is gitignored and empty in a fresh clone, so the
> extracted rootfs and the full `init*.rc` are not here (`analysis/4a_init_system.txt` and
> `4b_init_flow.txt` are 2 and 46 lines — summaries, not the scripts). Re-running `make phase2`
> would recover them and might answer it without the device, and that is worth an hour before the
> next session.
>
> The half that IS settled: **once the database changes, Cinder notices and reloads it, once, then
> settles.** That is the `library-changed` harness scenario. So the remaining work is the trigger
> alone, not the trigger plus the reload.

---

## Phase 1 — first boot of the new build

Flash `dist/dev/`, cable **out**.

| # | Item | PASS |
|---|---|---|
| 1a | ~~It paints~~ **PASS 2026-08-26** | A frame reaches the glass; the boot animation does not stay latched |
| 1b | ~~Library loads~~ **PASS 2026-08-26** | Album/artist/song counts look right for a 304-album library |
| 1c | ~~**Bad-boot counter cleared**~~ **PASS 2026-08-26** | `healthy: bad-boot counter cleared` in `/contents/cinderhome.log` within ~10 s of first paint |
| 1d | ~~Type scale and non-Latin rendering~~ **PASS 2026-08-26** | Eyeball; nothing clipped, no tofu |
| 1e | ~~Touch navigation lands where drawn~~ **PASS 2026-08-26** | Taps hit the row you aimed at. *(Narrower than it was: the harness now covers the decode — a contact becomes a tap, a drag becomes a drag and a fling, and the raw codes map to the right buttons. What is left here is the panel's ACTUAL coordinate range, which the harness invents, and whether the drawn geometry matches the hit test.)* |
| 1f | ~~Vol± reaches the hardware~~ **PASS 2026-08-26** | One audible press. *(The ramp curve, its stop-on-release and its stuck-key dead-man are covered off-device; that the mixer write is audible is not.)* |
| 1g | ~~Transport buttons~~ **PASS 2026-08-26** | Each does what it says |
| 1h | ~~Idle screen-off, and **it wakes**~~ **PASS 2026-08-26** | Blank it; wake by touch **and** by Power. A failed wake is indistinguishable from a dead device |

---

## Phase 2 — what this session changed (none of it has touched hardware)

Everything in this phase was written against the harness or by reading call sites. The harness
proves the app *does the thing*; it cannot prove the thing is the right thing to do to the hardware.

### 2A. Bluetooth (PR #3, merged — reasoned from call-site audits, all device-unverified)

| # | Item | Do | PASS | If it fails |
|---|---|---|---|---|
| 2A.1 | **Auto-reconnect to a WH-1000XM4 after a reboot** | Reboot with the headphones off; then power them on | They connect without opening Settings ▸ Bluetooth | The paired table and the notification listener are now read/registered at boot; check the log for `bt-paired: N device(s)` and `bt-scan: AddListener rc=0` |
| 2A.2 | **NFC tap pairs and connects** | Tap the headphones to the NFC pad, cold | Pairs *and* links, with no Settings visit | The arm block is now wall-clock paced (10 tries, 2 s apart). Check it armed at all |
| 2A.3 | **The Bluetooth switch matches the radio** | Toggle it; also boot with the radio left on by stock | The switch and the radio never disagree | The reconcile needs three consecutive `GetBtStatus == 7` reads to decide "off" — see `src/bt_switch.h` |
| 2A.4 | **The Bluetooth screen names the connected device** | With a peer linked and playing | The name, not "No device connected" | The address is the signal, not the return value |
| 2A.5 | **Enhanced Mode / absolute volume** | Change volume from the headphones | The UI level follows | `bt_apply_enhanced_mode("boot")` now runs at boot |
| 2A.6 | **A Devices tap while the radio is already paging** — new 2026-09-15 — **PASS once 2026-09-15** (dev build flashed that day) | Bluetooth ▸ Devices: tap the headphones' row while a reconnect is under way (headphones off, tap, then switch them on) | The tap logs `bt-paired: row N: a connect is already on the air — asking for this device the moment it ends`; the spinner stays on the row and more taps send nothing; the link follows within seconds. Seen: one tap at 65.68 s held behind the reconnect's page, linked at 70.61 s | Before the fix, 23 of 24 taps were refused `RequestConnection rc=0` and dropped. A `bt-reconnect: retry … rc=0` about a second before the link is the link already forming, not a failure |

### 2B. Sound (PR #3, merged)

| # | Item | Do | PASS |
|---|---|---|---|
| 2B.1 | ~~**The DSP reconcile with NO settings file**~~ **PASS 2026-08-26 (machine half)** | Settings file moved aside, booted: `apply EQ` 9.014 s and `apply sound chain` 9.225 s both ran from defaults, library loaded 3438/337/198. **The audible half needs ears** and was not tested |
| 2B.2 | **Source Direct really bypasses everything** | Turn it on with a big EQ curve set | The EQ stops being audible, and the UI warns it is bypassed |
| 2B.3 | **DSEE AI — the open question** | A/B by ear on a lossy file | *Unknown.* It is labelled UNVERIFIED, not removed, because nobody has measured it inert — unlike high gain, which was |
| 2B.4 | Tone Control vs the 10-band EQ | Switch between them | Exactly one is audible; `isproc is 1` for the selected one |

### 2C. Bluetooth battery work (PR #4 — the numbers are measured off-device, the milliamps are not)

| # | Item | Do | PASS | If it fails |
|---|---|---|---|---|
| 2C.1 | **Pause-on-disconnect is still instant** | Walk out of range / power the headphones off mid-track | Playback pauses within a second | **This is the thing the polling work was not allowed to break.** The relaxed intervals are gated on `g_bt_listener_on`; if `AddListener` failed, every interval returns to its old value. Check the log for the registration |
| 2C.2 | **Track changes still show up** | Let an album play through | Now Playing follows every boundary | The URI round trip is now gated on a duration change or a backwards position jump, with a 30 s backstop |
| 2C.3 | **The codec readout is still right** | Connect LDAC, then something SBC-only | The negotiated codec updates | Polled at 60 s now, with event bypasses |
| 2C.4 | **`tools/btpower.sh` before/after** | `start bt` → unplug → play with the screen off → `report bt`. Same window length, three times, against `jack` and `idle` | A number | **No battery saving is claimed yet.** The work reduction is arithmetic; nobody has measured the milliamps |

### 2D. The seven "work on a timer that never stops" fixes (all found and fixed off-device today)

These are the ones with the least hardware exposure and the most reasoning behind them. See
[`AUDIT_2026-08-24_stalled_bringup.md`](archive/AUDIT_2026-08-24_stalled_bringup.md).

| # | Item | Do | PASS | Notes |
|---|---|---|---|---|
| 2D.1 | ~~**A stalled bring-up is survivable**~~ **PASS 2026-08-26 (machine half)** | Ran: DB renamed away, cable escape borrowed so adb stayed up | First paint 3.455 s, the 25 s guard around the DB open unwinds cleanly, process alive and painting 11+ min, RSS 28028 -> 26532 KB. **Still needs a finger:** nobody touched the panel while the DB was missing, so the input arm remains reasoned, not observed |
| 2D.2 | ~~**…and it stays quiet**~~ **FAILED then FIXED + re-measured 2026-08-26** | It did not: **61,086 bytes / 10 min**. Two throttles one layer apart and only the top one existed — the shell's `retry_log` line printed once, but `cinder-ffi`'s own db-open error printed unthrottled inside the 1 Hz retry. Latched it, and gave the retry a 1 s -> 30 s back-off. Now **1,082 bytes / 10 min (56x less)**, 1 db-open line, 2 retry lines. `stalled-bringup` in the harness asserted the old 1 Hz and was updated |
| 2D.3 | **Log volume in normal use** | Play for an hour, screen on | The log grows by tens of lines, not tens of thousands | Every line is an `fflush` to vfat |
| 2D.4 | **Auto power-off fires, and its guards hold** | Set it to 5 min. Test idle (fires), playing (does not), on a charger (does not) | Exactly that | The five-minute back-off only matters when the helper *fails*, which should not happen on a healthy install |
| 2D.5 | **The `cinder-power` helper still works** | Power off from the UI | It powers off | If the log says "helper missing or setuid bit lost", the install lost a `chmod 4755` — that is the real bug, not the back-off |
| 2D.6 | **USB-MSC round trip** | Cable in, copy a file, cable out | The drive appears with a medium; `/contents` remounts; the app carries on | If the LUN comes up empty, the ladder now backs off ten seconds instead of blocking the render thread — the UI should stay responsive while it is wedged |
| 2D.7 | **Headphone unplug still pauses** | Pull the jack mid-track | Pauses within a second | Measured 496 ms off-device |

---

## Phase 3 — the older batch, still unverified

From the old roadmap's P0 table. Thirty-three commits deep at the time it was written; nothing since has
changed their status.

> **3a, 3c, 3e and 3f no longer need a finger on the glass.** They are all visible in the
> position/URI the listener already reports, so `cinder-probe --transport <trackA> <trackB>` settles
> all four by measurement — built and pushed 2026-08-25 but **not yet run** (the device left the
> bus first). Run it before doing any of these by hand.

| # | Item | PASS |
|---|---|---|
| 3a | ~~**Play-by-index**~~ **PASS 2026-08-26** | `play_tracks({A,B}, start=1)` played B (`pos=1000/318333`). The primitive under tap-a-row is correct. |
| 3b | ~~**Playlists** — a playlist row plays the whole list in saved order, plain and shuffled~~ **PASS 2026-08-26** | Both bands work; PLAY is not shuffle |
| 3c | ~~**Drag-to-seek** — `media_origin_t::Begin == 0`~~ **PASS 2026-08-26** | `before=1000 after=63000/318333`, twice. Origin 0 is BEGIN (absolute). **Note:** the RAW `cinder_audio_seek_ms_origin()` is a no-op while streaming (`SeekTime(): Bad parameter. ignored`) — the shipping `cinder_audio_seek_ms()` pauses first and was always fine; the probe did not, which is what made the first two runs read INCONCLUSIVE. |
| 3d | ~~**`duration_raw` is milliseconds**~~ **CONFIRMED 2026-08-25** | `268333` for a 4:28 track. It is milliseconds. |
| 3e | ~~**Repeat-one**~~ **FIXED + PASS 2026-08-26** | **`OneTrackMode::On` is 2, not 1.** 0 and 1 both stop at the end; 2 wraps (`318333/318333 -> 1000`, still playing, same URI). Repeat-one had never worked — right moment, wrong value, and `SetOneTrackMode` is `void` so nothing complained. Swept with `cinder-probe --repeatsweep`. |
| 3f | ~~**Repeat-all** — what the play state does when a queue runs out~~ **OBSERVED 2026-08-26** | At the boundary position pins at duration and `playing` goes 1 -> 0; URI unchanged, no reset. `playing == 0 && pos >= tot` is the repeat-all trigger. Do **not** use `state` (128 -> 1 here, but 1 also appears mid-track). |
| 3g | **Backlight / brightness** — ~~five levels~~ **PASS**; **BACKLIGHT OFF was broken — FIXED 2026-08-26** | Levels 1–5 and reboot-persistence confirmed on device. The 6th stop did nothing: `cinder_get_brightness()` ended `.clamp(1, 5)`, so the UI's level 0 reached the shell as 1 and the shell's `if (lvl == 0)` fully-off branch was dead code. Now clamps 0..5. Safe because 0 is never persisted (`brightness_restore`) and Hold/Power restores it. **Re-test the OFF stop.** |
| 3h | ~~**The 07-26 → 07-28 batch** — escape ladder, screenshot, the pager, accents, A–Z rail, the render optimisation~~ **PASS 2026-08-26** | One clean dev boot and an eyeball |
| 3i | ~~**GPU/EGL present path** — dev channel only, opt-in, **measured slower**~~ **DELETED 2026-10-05** (`AUDIT_2026-10-05_ponytail.md` C2) | — |

---

## Phase 4 — measurements nobody has taken

| # | Item | Why it matters |
|---|---|---|
| 4a | ~~**The codec question**~~ **ANSWERED 2026-08-26 — hypothesis does NOT hold** | Measured on a live LDAC link, playing. The driver already powers the headphone stage down for Bluetooth (`PHV_L/R` `0xE4`->`0x00`, `HPOUT2_CTRL1` `0x0F`->`0x00`), so `bt` is strictly BELOW `jack`, not equal to it. What stays on (`OSC`, `BLK_ON0 0x0F`, `SD_ENABLE 0x05`, `DNC1_START 0x50`) is on in **idle** too — an idle cost, not a Bluetooth one — and the no-jack idle column (taken with the jack EMPTY) shows the headphone amp biased with nothing plugged in at all, so Bluetooth is the CHEAPEST state at the codec. Connected and playing are identical at the codec. No register written. See [`BATTERY_BT.md`](BATTERY_BT.md); the power figure is still unmeasured |
| 4b | **A soak.** Nothing has ever run for hours — **first data points 2026-08-25, both good** | Memory growth, log growth within one long boot, and the art cache's first build across 304 albums are all unmeasured. Measured so far, over one ~42 min boot: RSS **39996 → 40008 KB** in 737 s (VSZ flat at 144488) and the log **did not grow at all** over 261 s idle with the screen off (10580 B at both samples). Nothing like a leak, but this is tens of minutes, not hours, and mostly idle |
| 4c | **Boot time and battery life against stock** — **boot half MEASURED 2026-08-26; stock comparison and drain still open** | This is goal #1's entire claim, and it has never been measured. The battery half now runs itself: `tools/battery_track.sh start` leaves an on-device sampler logging one line a minute to `/data/cinder/battery_track.tsv` while the player is USED normally, and `tools/battery_track.sh report` splits it into %/h per state (idle/playing x screen on/off), excluding charging. Leave it a day or two, then read it. **Boot time, Cinder half: 13.2 s from kernel boot to first pixel** — two boots agreeing (13.31 s and 13.16 s), from `/proc/<pid>/stat` starttime against `render_driver: first frame painted`. That EXCLUDES the preloader, so it is not a stopwatch number, and **the comparison against stock needs a human** because stock has no adb. The battery half has 123 samples but all of them on the cable — no discharging intervals yet. |
| 4d | **`dacdat` volume tables** — do this one deliberately | [`DEVICE_TESTS.md` §5](DEVICE_TESTS.md) |
| 4e | **Volume-change POP below volume 100** | [`DEVICE_TESTS.md` §12](DEVICE_TESTS.md) |

---

## Phase 5 — ear tests

These need ears, not instruments. All of them live in [`DEVICE_TESTS.md`](DEVICE_TESTS.md) with full
procedures: the EQ signal path (§1), Tone Control (§2), VPT / DC Phase / DSEE HX Custom / Vinyl
character labels (§3), Walkman One's sound signature with headphones off (§4), Sony's saved setups
(§9), the NW-WM1A volume curve (§11).

---

## What the harness cannot tell us, and therefore what this list cannot skip

The off-device harness boots the real `main.cpp` against fakes. It is worth being explicit about the
shape of its blind spots, because "the harness passes" has already been mistaken for "this works".

* **The ABI.** The fakes answer the way `analysis/` says the services answer. Where those notes are
  wrong, the harness is confidently wrong with them. Phase 0f exists for this.
* **The ARM link, the GLIBC 2.23 ceiling, the libc++ ABI.** Nothing off-device compiles for the
  target. That is what item 0.1 is for.
* **Whether a write did anything.** `system()` and `popen()` are recording stubs there, so every
  setuid helper "fails". The failure paths are therefore well tested and the success paths are not
  tested at all — 2D.5 and 2D.6 exist because of this.
* **`alarm()` and the guard budgets.** The virtual clock covers sleeping, not signals, so
  `run_guarded`'s timeouts and the construction watchdog are measured in real seconds and cannot be
  exercised cheaply.
* **UI input — partly closed, 2026-08-24.** The harness now presents `/dev/input/event*` as real
  FIFOs, so the path from a raw evdev code to `cinder_input`/`cinder_tap` is covered. Two things
  are still device-only: the panel's **actual** coordinate range (the harness reports 0..480/0..800
  so its numbers are the navigator's numbers, which is convenient and untrue), and what the
  navigator then *does* — that is Rust, stubbed here, and covered instead by `cinder-ui`'s 404
  tests.
* **`dlopen`ed services** — NFC, the display service, the USB manager. Off-device they take their
  degraded branch, so 2A.2 in particular has had no automated exercise at all.
* **`cinder-audio`'s shims** — 2,500 lines that are the entire IPC surface to PlayerService,
  EffectCtrlDmp, the tuner and the power manager. They sit behind the harness's stub boundary and
  have **no tests of any kind** (`SHORTCOMINGS.md` §A2).
* **Audio.** Obviously. Nothing off-device can hear anything.

---

## Open from 2026-09-07/08 — measured code shipped, verification outstanding

These are all device-gated and all have the code already installed. None of them is a guess: each
names the exact evidence that would settle it.

| # | Check | How | What decides it |
|---|---|---|---|
| 5.1 | **Volume limit actually caps** | Settings ▸ Volume limit → `SAFE LEVEL`, then hold volume up | Stops at **63/120**, not 120; `OFF` gives the headroom straight back. AVLS was measured to enforce (`--avls enforce`: asked 91, got 63) but it enforces inside `VolumeAdlerOut::SetVolume`, which Cinder never calls — so this verifies Cinder's OWN clamp in `apply_volume`, not Sony's |
| 5.2 | **The BT fine-volume stutter is gone** | Bluetooth ▸ Audio quality ▸ Fine volume on, then press volume | No click per press. The cause was `bt_trim_tick` calling `fx_cache_drop()`, which forced the cold path and re-asserted `SetEq10Band(true)` — re-instantiating the DSP filter mid-stream |
| 5.3 | **Bluetooth reads `MIN`, not `MUTE`** | Turn the BT volume to the bottom | `MIN`. AVRCP 0 is the sink's floor, and no firmware lever can mute an A2DP sink — Sony's own `VolumeA2dpOut::SetVolume` is a stub (`analysis/RE_volume_service.md`) |
| 5.4 | **DSEE HX / AI is not another high gain** | Play a **lossy** file (MP3/AAC — on lossless there is nothing above the cutoff to restore), then `/tmp/pv --dseemeter` | Top three bands move on, bottom three do not, and the third pass returns. A null result is the same evidence high gain was cut on — measure before claiming it works. Supersedes 2B.3 |
| 5.5 | **A battery number, at last** | `tools/battery_track.sh start 60`, then **unplug** and use it for hours; `tools/battery_track.sh report` | Any discharge interval at all. Every sample ever recorded is `Charging`/`Full` on the cable, which is why 2C.4 still says no saving is claimed |

Repository decision, not a device test: **the history rewrite** (`tools/rewrite_history.sh`). It takes Sony's files and the superseded `dist/` build
output out of every commit, has been rehearsed on a scratch mirror, and force-pushes, which cannot
be undone — so it waits for the owner. Sony's files can move to a repository of their own first
(rehearsed; `tools/sony_paths.txt` lists them). Until then `.githooks/pre-push` still warns when a
non-release push carries `dist/stable`.

---

## Open from 2026-09-11 — the power-key escape, the band and the release

11.5, 11.6 (the Bluetooth queue) and 11.12 (palettes) **passed on 2026-09-11**, and the shuffle band
passed with one change asked for, which is 11.7 now. 11.1 is answered — the kernel does log a press
made during boot, through `kpd:` lines rather than the ones it named. **11.2 passed at 23:40 on the
fixed launcher**, after the first version was found unable to fire at all. Results:
[`DEVICE_TESTS.md`](DEVICE_TESTS.md) "RESULTS 2026-09-11 (evening)".

| # | Item | Do | PASS | If it fails |
|---|---|---|---|---|
| 11.3 | **A quiet boot never goes to stock** | Five boots, power pressed only to turn it on — held briefly, then held for ~3 s | Cinder every time | A false positive is the exact trap the cable escape set. `dmesg \| grep -a "Power Key generate"` for a stray `pressed=1` at ≥ 2 s. The ~0.43 s `pressed=1` is the PMIC's boot-time reading and never counts |
| 11.4 | **Only after 11.2 and 11.3 pass:** decide the cable escape | Keep, narrow to a PC connection, or remove | — | The cable escape stays exactly as it is until then |
| 11.7 | **NEW PLAYLIST slides away with the band** — **PASS 2026-10-24** (adb, screenshots): both slide away, the rows meet the tabs, both return mid-list; a tap on the hidden row's spot opened the playlist under it | Library ▸ Playlists, with enough playlists to scroll: scroll down, then up mid-list | NEW PLAYLIST goes up under the tabs with the band, the rows meet the tab strip, and both come back on the way up — tappable the moment it is back | A tap on its old spot while hidden must open a playlist or nothing, never the keyboard |
| 11.8 | **Power key after a guard recovery** | Hard to force. If `GUARD RECOVERED` ever appears again: press power, touch the screen | The UI stays responsive (screen may stay lit); log carries the fault record after a forced restart | A frozen UI = a fifth unguarded Sony call; the fault record now survives to say which |
| 11.9 | **The release installer, end to end** — what a stranger will run. **PASS 2026-10-01, owner-reported: "all of the installers are working."** RE-OPENED 2026-09-12: the Windows handoff was replaced that day (it no longer launches Sony's updater; it sends the vendor SCSI command itself and asks for administrator), so a pass recorded before that date does not cover the path a stranger now runs | From the GitHub release, on Windows: `cinder-installer-windows-x64.exe` → Install, **cable left in** → boots into Cinder → restart with the cable still in → Sony's player (the post-install pass is spent) → Update, cable in → boots into Cinder → Uninstall → Install again | Each step lands; the window names the state the player is really in; the first boot after each install or update logs `cinderhome-launch: cable escape stood down for this boot` and the restart after it does not; music, playlists and settings survive all four | `cinder_home_install.log` in the drive root says which step. A revert by the device's sanity gate must read as reverted, not as a tick |
| 11.10 | ~~**USB-DAC → LDAC, the whole path** — the headline, never run end to end~~ **PASS 2026-09-12, owner-reported; LOG CAPTURED 2026-09-15 (v0.3.7 dev build)**: headphones linked on LDAC (`bt-sound: codec:0x02`), `cinder-msc: dac uac OK`, the host streamed 44.1 kHz / 32-bit, `ldac: handshake accepted`, capture `S32_LE` stereo RUNNING, `FIRST CAPTURE READ ok`, then `session ended after 8497664 frames (192 s at 44100 Hz)` when USB-DAC was switched off: 192.7 s carried against 193.1 s streamed, with no stall, recovery or reconnect line. `usb-dac: reclaimed the player after DAC (init rc=0)`. Still unlogged: the 3.5 mm leg with no Bluetooth link | Headphones on LDAC; Menu ▸ USB-DAC on; play audio on the PC into the Walkman | Sound in the headphones; the Bluetooth screen names LDAC | The transmit half is proven (STATUS.md, 2026-08-11), so silence points at capture: log for `snd_pcm_open` / `-EBUSY` on the UAC card |
| 11.11 | **Which model is this unit?** | Read the label on the back of the player | Record it in README ▸ Supported devices | `/contents` reads 55 GB — the 64 GB NW-A57, not the 16 GB NW-A55 the README used to name. The README now says "64 GB"; correct it if the label disagrees |
| 11.12 | **Palettes** | Copy `player/cinder-ui/palettes/slate.palette` and `paper.palette` into `cinder_palettes/` on the player's storage over USB; unplug; Settings ▸ Palette | Both appear and each repaints the UI; Paper's Accent row reads SET BY PALETTE; the choice survives a reboot; a deliberately broken file is skipped and `cinderhome.log` says why | Nothing listed: the log line `palettes: cannot read` names the error. Folder read at boot but not after USB: check Settings was re-opened, which is the rescan trigger |

---

## Open from 2026-09-13 — the community round: battery, exFAT cards, scrobbles

Came out of the first public thread (r/walkman) and the owner's own report. The scrobbler stand-down
and the new storage log lines **passed on 2026-09-13** on the reference device; the rest needs a
state the desk cannot produce. Detail: CHANGELOG `[Unreleased]`.

| # | Item | Do | PASS | If it fails |
|---|---|---|---|---|
| 13.1 | **The player powers itself off on a flat battery** — never happened before this build: the guard read `status` and the driver says `Not charging` on battery | Run it down off the cable, screen off or on | At ≤10 % a "Battery N% — charge soon" toast; at ≤3 % "Battery critical — shutting down" and the player turns off. Next boot's `bootreason` is `power_key` | Stays on at 0 %: `grep -a "power:" /contents/cinderhome.log.1`. No line at all means the guard never decided — read `usb/online` and `dc/online` on battery |
| 13.2 | **An exFAT card survives USB mode** (any card over 32 GB, or one the player formatted) | Card in; Settings ▸ USB mode; copy a file; leave USB mode | `cinder-msc: exFAT SD card remounted at /contents_ext`, then `storage: SD card mounted at /contents_ext (fuse.exfatfuse)`; the card's albums still play; Settings ▸ Storage shows the card | `exFAT SD card did not remount (mount.exfat rc=…)` names the failure. The automatic re-scan must say it was SKIPPED — a scan with the card missing is the data-loss case |
| 13.3 | **A FAT32 card still survives USB mode** (regression check — `cinder-msc` changed) | The same round trip on the reference card | `storage: SD card mounted at /contents_ext (vfat)`, and the usual post-transfer re-scan runs | `mount /contents_ext failed errno=…` from the vfat path |
| 13.4 | **Settings ▸ Storage shows the card** — **Card in, 2026-10-24**: the SD figures were cut off at 120 % ("SD 108…"); fixed the same day, the card is the row's second line ("SD 108 / 238 GB"). Card out not run | Open Settings with the card in, then with it out | `… GB, SD N / M GB` with it in; internal only with it out. A card in the slot but unmounted reads `SD not mounted` | Row unchanged after a state change: look for the `storage:` line that should have refreshed it |
| 13.5 | **The reporter's library appears** (1 TB, formatted by the player; music on stock, `library loaded — 0 tracks` in Cinder while the card was mounted and readable) | Their `cinderhome.log` from a boot with this build | `library by storage — … SD N` with N > 0, and their albums on screen. At most a `[cinder-db] a track row would not read and was skipped` line, never an empty library | `track query FAILED — <reason>` names the column. `SD 0` with the card mounted and no failure line → the store really lacks its rows: Settings ▸ Database |
| 13.6 | **Does Sony's `_cew` region table change the level at the jack?** The 2026-09-04 "no EU cap" result swept only the analogue attenuator, and the two tables are identical there — they differ in the digital stages (`analysis/RE_volume_tables.md`, amended 2026-09-13). Wampy measured CEW2/KR3 units quieter | **Nothing on anyone's head.** Jack → PC line input, the tone file and settings from `RE_headphone_amp_modes.md` §2, `master volume` 60. `cinder-voltable eu`, step the volume 59 → 60 so the table is written, record; the same with `cinder-voltable stock`; reboot to restore | Levels at 1 kHz that differ by more than the rig's 0.02 dB repeatability, `eu` lower. The difference in dB is the number the RE doc is missing | Identical levels: on this output path the two digital stages cancel. Record that — Wampy's result then needs a CEW2/KR3 unit, not this one |
| 13.7 | **Lyrics show and follow the song** — new; embedded tags and `.lrc` | Play *Amy Winehouse – Love Is A Losing Game* (synced `LYRICS` tag) and *The Smiths – Is It Really So Strange* (plain CRLF tag); tap the title block on Now Playing ▸ Lyrics. Then put a timestamped `Song.lrc` beside a song with the same name and play it | Synced: a `Lyrics · Synced, N lines` row; the page highlights the sung line and keeps it in view; a drag stops the following. Plain: `Lyrics · N lines`, verse breaks kept, no highlight. A `.lrc` replaces the tag's lyrics. A song with neither has no Lyrics row | No row on a tagged song: the key must be `LYRICS`/`UNSYNCEDLYRICS` (FLAC). No row for a `.lrc`: the names must match apart from the extension (`.lrc` / `.LRC`). Garbled words: note the file's encoding |
| 13.9 | **The WM1A volume curve from a table the user brings** — new; the reference device had it copied in over adb, not by an install. **PARTIAL 2026-09-14** (reference device, Wampy installed): the install step, run as root, refused a junk `/contents/ov_127x.tbl` and installed all three tables from Wampy's copies with matching hashes; `cinder-voltable wm1a` then applied from Cinder's directory and `--volcurve` read vol 40 → 0x54 (84), vol 60 → 0x7C (124), monotonic. **The boot check failed first time**: `mkdir -p` under root's umask 077 made both directories 0700, so the uid-100 launcher logged `needs Sony's ov_127x.tbl` with the file present — fixed (explicit `chmod 755`); the next boot logged `volume curve: wm1a applied` at 25 s. (a) and (c) pass by the install step run over adb; still to do: the same through a real install, and (b), a player without Wampy. Also: a sweep while the codec is in standby prints `?` for every step; the probe now wakes it | (a) Wampy installed, nothing on the drive: install with `wm1a`. (b) A player without Wampy: put `ov_127x.tbl` and `ov_dsd_127x.tbl` from the cinder-sony-analysis release at the top of the drive, install with `wm1a`. (c) Any other file renamed `ov_127x.tbl` on the drive | Install log `volume table: installed ov_127x.tbl from … (SHA-256 matches Sony's)`; boot log `volume curve: wm1a applied`; `cinder-probe --volcurve` monotonic (vol 40 → PHV 84, vol 60 → 124). (c): `WARN: /contents/ov_127x.tbl is not Sony's ov_127x.tbl` and the stock curve | Boot log `needs Sony's ov_127x.tbl`: nothing reached `/system/vendor/unknown321/usr/share/cinder/audio_dac` — read the install log's `volume table:` and `WARN:` lines. A browser may have renamed the download (`ov_127x (1).tbl`) |
| 13.8 | **Library search, the install option** — new, off by default | Install with Library search ticked; Library ▸ the magnifier; type part of a title; tap a result. Then Update with it unticked | `deferred_up: library search enabled` in `cinderhome.log`; the keyboard is already up, the count changes on every key, the tap plays that song; after the Update the magnifier is gone | No magnifier with it ticked: the install log's `library search:` line says whether `/data/cinder/search_on` was written |
| 13.10 | **Mono (accessibility) over USB-DAC → LDAC** — new. This is the ONLY path on the device that can sum the channels; `analysis/RE_mono_audio.md` §1–5 is why. The row on Sound says so, so this test is also the test of whether that sentence is true | Sound ▸ the **MONO** button in the Balance row, then engage USB-DAC and connect LDAC headphones. Play something with a hard-panned stereo image (an early Beatles mix is the classic). Then switch MONO off and re-engage USB-DAC | `cinderhome.log` prints `ldac: mono downmix ON` when the bridge session starts, and both ears carry the whole mix. With it off, the same track pans again. The Balance slider is drawn dead while MONO is on, and its readout says BOTH CHANNELS | Nothing changed but the log says ON: the downmix is in `ldac_pump`, so it only applies to frames the BRIDGE carries — check the session actually started (`ldac: FIRST CAPTURE READ ok`). Log says off after toggling it: the flag is read once per session, so re-engage USB-DAC rather than toggling mid-stream |
| 13.12 | **Two readings that decide what a system-wide mono costs** — **DONE 2026-09-16** (libasound is NEEDED with `snd_pcm_writei` via the PLT; SoundServiceFw holds the transmitter socket; see 13.13 for what was built on them). No writes, no risk, five minutes. `analysis/RE_mono_audio.md` §7.7 is the reasoning; these are the only two facts a host cannot establish | (a) `readelf -d /system/vendor/sony/lib/libaudiohal-adleralsa.so \| grep NEEDED` and `readelf -r … \| grep snd_pcm`. (b) With LDAC playing, `ls -l /proc/*/fd 2>/dev/null \| grep -i bttransmitter` to find which `hagoromo` holds the transmitter socket | (a) tells us whether the jack shim can be an `LD_PRELOAD` interposing `snd_pcm_writei` (libasound in NEEDED, relocations present) or has to be a replacement HAL (`dlopen`'d, like cinder-home does). (b) names the process the Bluetooth shim would preload into | `readelf` absent on device: pull the `.so` over adb and read it on the host. No socket found: A2DP may not have been streaming — start playback first, and note that the name is abstract, so it appears with a leading NUL |
| 13.11 | **Mono on the 3.5 mm jack — the one unswept lever.** Superseded for Wampy players by 13.13; still the only jack route that would need no Wampy. NOT a bug to fix: §1–6 of `analysis/RE_mono_audio.md` closes every other cheap route. This item settles §8 by measurement instead of leaving it open. (§7 is the separate, larger answer to "what would a system-wide toggle take" — two LD_PRELOAD shims — and 13.12 is its first step.) | With the bench rig from `analysis/RE_headphone_amp_modes.md` (1 kHz hard-panned tone, capture at the jack), sweep `Audio I2sout Mch Config` through 0..6 with `amixer -c0`, capturing both channels at each. It is an MTK-side mixer control, not a codec register, and a mixer value does not survive a reboot — so this is reversible. Restore `5,6` afterwards | Either one value produces L and R carrying the same summed signal — in which case mono reaches the jack and the Sound row can stop qualifying itself — or none does, and §8 is closed | Output silent or mis-routed at some values: expected, that is what a sweep is for. Reboot restores it. **Do not** extend this to codec registers |
| 13.13 | **Mono on the jack and Bluetooth (`libcinder_mono.so`)** — new, needs Wampy. **PASS 2026-09-16** for the library itself: with the flag set by hand, `jack: pcm … fmt 2 — summing`, then over LDAC `bt: fd 17 handshake: 2 ch, 44100 Hz` → `bt: fd 17 — summing`, the stream stayed up and nothing rebooted. Still to see: the owner hearing it, the same through the Sound ▸ MONO button, and an install from the .UPG | Install with `mono` ticked on a Wampy player. Boot, play a hard-panned track on the jack, toggle Sound ▸ **MONO**; connect LDAC headphones and toggle again. Then reinstall with `mono` unticked | `cinderhome.log`: `mono: libcinder_mono.so is loaded in SoundServiceFw`. `/tmp/cinder_mono.log`: `mono ON`, `jack: … summing`, `bt: fd N — summing`, `mono off`. Unticked: `cinder_home_install.log` says `mono: Wampy's library restored` and Wampy still works | Log empty after playback: check its mode is `-rw-rw-rw-` (a root-owned 0600 log is how the first build hid every line). `SAFE MODE` in the log: two uncleared loads; `rm /data/cinder/mono_shim_boots` and reboot. Anything wrong: `touch /data/cinder/mono_shim_off` (processing off, Wampy still loaded) |
| 13.14 | **Clear Bass, Sony's own (six-band EQ band 0)** — new. Silent reading **PASS 2026-09-16**: under Custom 1, band 0 took +10 and read back 10.0 dB, and the service logged `Eq6band … isproc is 1` next to `Eq10band … isproc is 1` (selector 2). **Measured FAIL 2026-09-17:** no change at the jack under either selector or at −10, with a ten-band control on the same rig reading +7.9 dB (`analysis/RE_clear_bass.md` §4). Blocked on RE of what engages the six-band filter. `analysis/RE_clear_bass.md` | Play a bass-heavy track. `cinder-probe --clearbass 10 20` (selector untouched), then `--clearbass 10 20 1`, then `--clearbass -10 20`. By hand the probe needs `LD_LIBRARY_PATH=/system/vendor/sony/lib:/system/vendor/unknown321/lib:/system/lib:/usr/lib:/lib` | +10: deep bass clearly up, mid-bass slightly leaner. −10: bass thinner. Each hold ends with `clearbass: restored selector=…` and the sound returns to what it was | Audible only under selector 1: `Eq6band::UpdateProcCond`'s this+0x178 field is the selector, and a Cinder Clear Bass row would have to choose between it and the 10-band EQ. Nothing audible under either: check `logcat` for `effect param eq6band,band=0` — if absent, the write never reached the service |

## Open from 2026-09-18 — SensMe channels, and the battery gauge

Came out of `228190c` and [`AUDIT_2026-09-18.md`](archive/AUDIT_2026-09-18.md). **Everything here is
device-unverified**: the host side is proven by 599 tests and 48 harness scenarios, and none of that
can see a scanner, a cell or a screen. 14.1–14.3 need a PC with a tagger on it; 14.4–14.6 need
only time on battery, or none at all.

| # | Item | Do | PASS | If it fails |
|---|---|---|---|---|
| 14.1 | **SensMe channels, end to end** — new, opt-in (`sensme`, off by default). The tag → akey path is already proven twice (`analysis/RE_sensme_musiccenter.md` §9 FLAC, §10 MP3); what has never run is Cinder reading those rows and playing a channel | Install with **SensMe channels** ticked. Tag a dozen tracks with `flint sync --apply` (or Music Center), copy them to `/contents/MUSIC`, unplug, let the scanner run. Menu ▸ **SensMe** | `cinderhome.log`: `deferred_up: sensme channels enabled` and `cinder-ffi: sensme: N analysed tracks in M channels`. The list shows those channels with counts; a channel opens onto its tracks; PLAY plays the channel and the next track is another member, not that track's album | The screen says "No analysed tracks": the scanner found no tag. Check `object_ext_int` akey 50 for one of the objects (`tools/` has the MTPDB pull) — rows present but no channels means the akey names differ on this firmware, which `Db::sensme` logs |
| 14.2 | **Which channel is which** — the id → name table is **inferred** from the order of Sony's own channel thumbnails and nothing else (audit C2) | With the same tracks on **stock** (boot with the cable in), open Sony's SensMe screen and note which channel a known track appears in. Its bitmask is in MTPDB akey 50: bit `id + 1` | The name stock shows matches `cinder_db::SENSME_CHANNELS[id]` for every track checked | Any mismatch: correct that one array — it is the only place in Cinder that knows a channel's name — and say in the commit which track settled it |
| 14.3 | **The interop claim: Music Center and Flint are the same to Cinder** | Tag one copy of a track with Flint and another with Music Center; put both on the player; let the scanner run; pull `MTPDB.dat` | Both objects carry the same akeys 50/52-56/60 and land in the same channels. (Music Center's may also carry 51/58/59 — that is expected and must change nothing) | Different channels for the same audio: compare the two tags with `flint inspect`. A difference in the CHUNKS is the interesting case; a difference in tag SIZE is not |
| 14.4 | **How far this cell's gauge moves without the charge moving** — the owner's 22% → 58% arrived seconds after the cable went in, and the fix (slew-limiting) was reasoned from a charging log, not from either case in the wild (audit B1) | `adb shell 'tail -f /contents/cinderhome.log'`. (a) Off the cable, play loudly with the screen on for a few minutes. (b) Then plug the charger in and watch the same lines | Lines of the form `battery: sysfs says N%, reporting M% (voltage_now … uV, charger in/out) — a jump / load sag on a voltage-derived gauge`. In (a) the raw value falls and recovers when playback stops; in (b) it jumps up the moment the cable lands. The status bar moves by a point at a time throughout both | No such line and the bar still jumps: the divergence never reached 5 points — record the numbers anyway, they calibrate the slew rate |
| 14.5 | **A transient dip cannot power the player off** — the harness pins it (`batt-dip`), the device never has | During 14.4, watch the reported level and keep playing | The player stays on, and the level never steps more than one point per 10 s | It powers off with real charge left: `grep -a "power:" /contents/cinderhome.log`, and note what the raw value was doing at the time |
| 14.6 | **The Battery row stops calling an unplugged charger a fault** — reported 2026-09-18: `FAULT 2` with nothing plugged in (audit B3a) | Settings ▸ Device with the cable out, then with it in | Out: `ON BATTERY`, and the raw register footer unchanged. In: `CHARGING` (or `READY`/`CHARGE DONE`), and a real fault code still shows as `FAULT n`. The log carries `charger reports fault code N with no input attached` once | Still `FAULT n` with the cable out: the charger-detect nodes disagreed with the cable — read `usb/online` and `dc/online` |

## Open from 2026-09-21 — shuffle and the queue, from the 09-06 audit

[`AUDIT_2026-09-06_queue_playback.md`](archive/AUDIT_2026-09-06_queue_playback.md) found and fixed twelve
defects, and its own verification table ends "**nothing here is device-verified**". Three of the
twelve (its §3, §8, §9) are arguments about a `Render` the host cannot construct — read and
reasoned, never measured. This section is that list turned into things to do, so the work stops
living only inside an audit nobody re-reads. None of it needs a flash: any build from v0.3.9 on
carries all twelve fixes.

| # | Item | Do | PASS | If it fails |
|---|---|---|---|---|
| 15.1 | **Shuffle on a paused player stays silent** (audit §3) — the fix is FFI-side and the host has no `Render` to prove it with | Boot. Do NOT press ▶. Tap the shuffle icon on Now Playing | Nothing is audible, and `cinderhome.log` carries neither `queue: apply now` nor `play_tracks` | Music starts: the not-playing branch is flushing the queue again — `cinder_shuffle_set` in `lib.rs`, and note whether a resume position existed |
| 15.2 | **Repeat-all restarts a queue-edited album at track 1** (audit §6) | Repeat-all on. Play an album, swipe-queue one track from the middle, let it run to the end | The lap starts at **track 1**, and the log says `repeat-all: queue ended — restarting it from the first track` exactly once | It restarts mid-album: the sequence was truncated by the edit, so the lap is re-issuing what was left rather than the album |
| 15.3 | **Repeat-all does not fire on a pause near a track end** (audit §7) | Repeat-all on, mid-album. Pause about a second before a track ends; wait ten seconds | Nothing happens — no lap, no skip. The log has no `repeat-all` line | A lap fires: the end-of-queue test is reading a pause as an ended track (`g_playing` is intent, not state) |
| 15.4 | **A queue edit made before the first ▶ survives** (audit §9) | Boot. Before pressing ▶ at all, swipe-queue a song. Then press ▶ | It plays after the resumed track, and Up Next shows it throughout | It is lost: the edit was owed against a sequence that did not exist yet, and the resume replaced it |
| 15.5 | **What the play state does when a queue simply runs out** — the one thing repeat-all's end detection is built on, and it has never been watched (the old roadmap) | Repeat-all OFF. Play the last track of a short queue to its end, with `adb shell tail -f /contents/cinderhome.log` running | Record what `cinder_audio_is_playing()` and the position out-parameters do at the boundary: whether the player stops, holds the last frame, or reports the track again | Nothing in the log: raise the playback-poll logging for one session rather than guessing — this item exists to be observed, not to pass |


## Open from 2026-09-21 — installing on a model-swapped player (Walkman One)

> **Owner report, 2026-10-01:** Walkman One is tested and running with Cinder on the owner's current player, and
> every installer works. That answers what this section exists to ask — whether a W1 player can
> take Cinder at all. The rows below stay as the record of how it was checked.

An NW-A55 running Walkman One reports the **NW-WM1A** KAS (`nvpstr kas` →
`e8d171a5…26c`) and `mid: 128G`, so every NW-A50-sealed `.UPG` is refused by Sony's updater without
a word — measured 2026-09-21, full write-up in
[`analysis/RE_walkmanone_extract.md`](../analysis/RE_walkmanone_extract.md). A WM1A-sealed package now
builds (`cinder-home/tools/pack_upg.sh dev nw-wm1a`) and round-trips off-device. Nothing below has
touched hardware.

**This needs a flash**, and the player already runs a modified firmware — take a wbrt backup before
16.2 and do not run it on a player you cannot restore.

| # | Item | Do | PASS | If it fails |
|---|---|---|---|---|
| 16.1 | ~~**The key really is what decides it**~~ **SETTLED 2026-09-21 (second session)** | — | The KAS names the key, not a family: on Walkman One `kas` = `nw-wm1a` while `fpi` = `NW-WM1Z`. **Both are rewritten, to different models**, and `fpi` is what Sony's own packages check. **All three of W1's NVP images (`conf_a/b/c`) carry the same KAS**, so one `nw-wm1a` package covers every Walkman One A50 install | — |
| 16.2 | **A WM1A-sealed package installs on a Walkman One player** | Stage the binaries, then flash `cinder-home/dist/dev/cinder_home_install.nw-wm1a.upg`. Cable in through the reboot | `/contents/cinder_home_install.log` **and** `/contents/cinderhome.log` both exist afterwards, `/system/vendor/unknown321/bin` is populated, and the player boots Cinder | Still stock and still no `cinderhome.log`: the key is not the only gate — capture `.appcfg`, the uptime, and whether the updater screen appeared at all |
| 16.4 | **Walkman One's settings processor still runs with Cinder as the Home app** | After 16.2: `adb shell tail -40 /contents/CFW/boot_log.txt` | A new boot entry appears, the eight settings are read, and the mode/gain/DAC lines say "initialized" — **not** "The [WM1Z] tuning was not applied" | If the log does not advance at all, `/sbin/boot_complete.sh` is not running and every audio claim in `docs/PLAN_walkman_one_parity.md` §3 is void. If it advances but falls back to "Normal (no tuning)", the `TMD5`/NVRAM guard tripped — something wrote `mmcblk0p3` |
| 16.5 | **Clear Bass, with the stock UI as the working reference** | Cable OUT. Set Clear Bass from Walkman One's own Sound Settings, then compare the service log and effect state against what `cinder-probe --clearbass` writes | The difference names what `Eq6band::UpdateProcCond` is waiting for — the `no desired value, skip` branch | Falls back to recreating the curve on Cinder's ten-band, which already measures +7.9 dB (`analysis/RE_clear_bass.md` §4, `docs/PLAN_walkman_one_parity.md` §4) |
| 16.3 | **Cinder on top of Walkman One actually works**, not just installs | After 16.2: play a track, check the volume curve line in `cinderhome.log`, and toggle the sound signature | Audio plays and the log names the curve it loaded; W1's own DAC tables are already resident, so a mismatch shows up as a curve load failure, not silence | Note which component failed — W1 ships a different `/system/usr/share/audio_dac/` set, so `voltable` and `signature` are the two expected to disagree |

> **Update 2026-09-21 (second session).** The package is now **staged and verified on the player**:
> `/contents/NW_WM_FW.UPG` is byte-identical to `cinder-home/dist/dev/cinder_home_install.nw-wm1a.upg`
> (md5 `b6674bff…`), the staged `cinder-home` matches `dist/dev/cinder-home`, and the launcher ships
> inside the payload rather than beside it. `/contents/cinderhome.log` and
> `/system/vendor/unknown321/bin` are both still absent, so nothing has run. **16.2 is prepared and
> unrun.** Walkman One keeps `/opt2/stock/conf_bk` (the player's original NVP) and `nv_bk` (its
> original NVRAM) — that restores *identity*, not partitions, and is not a substitute for a wbrt
> backup.

### Not in scope of the above

The installer does **not** read the player's key and cannot warn about a mismatch; it reports success
because the staging half did succeed. Doing it over MSC means reading NVP off the raw device rather
than over adb. Logged here so the gap is not rediscovered as a bug.


## Recording results

Append findings to [`DEVICE_TESTS.md`](DEVICE_TESTS.md) in the style of its "RESULTS 2026-08-17"
section — what was run, what happened, and what it settles — and update the status column of
whatever table above the item came from. An item that passes should stop being on this list; an item
that fails should gain a root cause, not just a retry.

---

## How a pass gets recorded here

Two kinds of PASS appear above, and the difference matters more as more of them accumulate.

**Log-backed.** A date and a captured artefact: a `cinderhome.log` excerpt, a `cinder-probe` dump,
a `dmesg` line, a measurement. Everything struck through before 2026-09-11 is this kind, and each
one names what was seen.

**Owner-reported.** The owner ran it and it worked, with nothing captured. `11.10` on 2026-09-12 is
this kind. It is recorded because the person who ran it is the one who built it and there is no
reason to doubt it — and it is labelled, because a feature this project has described for months as
"0% validated" should not silently become "verified" on a sentence, and because the *detail* a log
would have carried is what the next debugging session needs: which LDAC quality was negotiated,
whether the capture opened first time, what the Bluetooth screen named.

If you have the player and five minutes, re-run 11.10 with `adb shell 'tail -f /contents/cinderhome.log'`
running and paste the excerpt into `cinder-home/STATUS.md`. That upgrades the row and costs nothing.


## 17 — After the 2026-09-21 Walkman One boot loop

> ## RESOLVED — 2026-09-21, later the same day. Cinder runs on Walkman One 3.02.
>
> `ps` on a W1 boot: `system 830 495 /system/vendor/unknown321/bin/cinder-home`. The full easel
> handshake completes (`ToInitialize → ToPostInitialize → ToActivate → OnForeground`),
> `/data/cinder/bootcount` reads `0` — cinder-home's own "painted and proved healthy" signal — the
> cable pass is spent, and 77 KB of `cinderhome.log` has no errors in it.
>
> **The cause was ours, not Walkman One's.** `install_cinderhome.sh` created `/data/cinder` with
> `mkdir -p` as root under `umask 077` → **`0700 root:root`**. The launcher and cinder-home run as
> **uid 100**, which on this player *is* the user `system` (`/etc/passwd`: `system:…:100:100:`),
> because appmgr's service line `hagoromo2` is `user system` and the Home app inherits it. Deleting a
> file needs write permission on the **directory**, so the launcher could not spend
> `cable_pass_once` — `CABLE_PASS_SPENT` stayed `0` and **the rung-0 cable escape fired on every
> boot**, `exec`ing Sony's player. It could not write `bootcount` or its breadcrumb either, and
> `/contents` is not mounted that early, so the other breadcrumb path failed too.
>
> **Why that read as a boot loop, and then as "the launcher never ran".** The resulting state — Sony's
> app up, no `bootcount`, no breadcrumb, an unspent cable pass — is indistinguishable from *appmgr
> never exec'd the launcher*. That conclusion was drawn twice before the permission bits settled it.
> **A launcher that ran and took an escape looks exactly like one that never ran, unless it can write
> somewhere.** A probe script that logs only to `/data/cinder` or `/contents` proves nothing at boot;
> use `/var/log` (init makes it `0777`) or `/tmp`.
>
> **Two hypotheses tested and killed** — record them so they are not retried: the ABI theory (dead, see
> below), and `.appcfg.real` sitting inside appmgr's `readdir_r` scan directory
> `/system/vendor/sony/bin` declaring the same `name:`. The backup was moved to
> `/system/vendor/unknown321/` and the boot retried: **no change**. appmgr does honour an absolute
> `command:`.
>
> **Correction to the rule recorded at the bottom of this section.** On this session's live install
> `data_is_mounted()` did **not** false-negative — the log read `state: /data (/emmc@usrdata) mounted`
> and the cable pass was written normally. What *did* bite is the installer's tail: `umount /data`
> succeeded on the live system, leaving `/data` unmounted on a running player until
> `/system/bin/mount_partition usrdata` put it back. That is the live-system hazard to fix, not the
> sentinel.
>
> **What made the diagnosis possible**, and what to keep using: `ADB=1` in
> `/contents/CFW/settings.txt` (persists adb across W1 boots), `icx_syslog` started by hand
> (`setprop ctl.start icx_syslog` — W1 never starts it), and
> [`cinder-home/deploy/cinder-guard.sh`](../cinder-home/deploy/cinder-guard.sh), which sits below
> appmgr and made each attempt survivable. Mechanism and measurements:
> [`analysis/RE_walkmanone_extract.md`](../analysis/RE_walkmanone_extract.md), third session.


**What happened.** Cinder was installed onto a player running Walkman One 3.02 by running
`install_cinderhome.sh` directly as root over adb (the Sony updater refused the package — see
below). The install itself was clean: `.appcfg` repointed, all nine binaries placed with their
setuid bits, `.appcfg.real` backed up, launcher written. On reboot **the player boot-looped, and
the loop survived a cable-in boot** — rung 0 of the escape ladder, which needs no filesystem.
Recovered with wbrt.

**A loop that outlives rung 0 is happening before or beneath the launcher.** The first hypothesis — that
`cinder-home` is built against stock 1.02 libraries and fails appmgr's handshake on 3.02 — **was
tested off-device the same evening and is dead**: all 13 Sony libraries Cinder links against export
identical symbols, and `libeaselcore`/`libeaselcui`/`libpstcore`/`libappmgrservice` are
byte-identical between the two firmwares. **The cause is currently unknown**; see
[`VISION_four_builds.md`](VISION_four_builds.md) §2. 17.1 is now the step that matters.

**Two separate findings from the same attempt, worth keeping:**

* The Sony updater **did** run and rejected the package explicitly. `nvp zr 26 4` (NVP node 26,
  *FWUP result*) read `45 55 50 47` = `EUPG` = `E_UPGFILE`, which the recovery ramdisk's
  `install_update_script/icx_start_update.sh` sets when **`fwpchk -f … -c` (md5 & signature)
  fails**.

  > **CORRECTED 2026-09-22.** This bullet used to read "a correctly `nw-wm1a`-sealed package is
  > still refused… necessary and not sufficient". **That was not measured.** The package refused
  > on 09-21 was the **`nw-a50`** one — `pack_upg.sh` only learned to take a model later the same
  > day, and `CHANGELOG.md` records the nw-wm1a package as "built and round-trip-checked, and has
  > not yet been installed on hardware". Whether ANY `.UPG` installs on Walkman One is therefore
  > **open**, not closed, and 18.1 below is the test that settles it. The `fwpchk`-key note stays
  > a hypothesis, not a finding.
* The updater can be triggered without `flash.sh`/`scsitool` and without root on the host:
  `nvpflag fup 0x70555766` over adb, then reboot. It is self-clearing (`nvpflag fup -1` on every
  failure path), so a rejected package cannot loop the updater.

> **Rule added by this session.** `install_cinderhome.sh` is written to run **inside the Sony
> updater**, where nothing else holds `/system` or `/data`. Running it on a live system works but
> its `data_is_mounted()` sentinel false-negatives (the sentinel is designed for the updater's
> ramdisk and survives on a real, already-mounted `/data`), so `DATA_MOUNTED=0` and **the cable
> pass is silently not written**. That has to be written by hand afterwards, or the first boot
> lands on stock. If direct-install becomes a supported path, that check needs a live-system branch.

> **State after recovery, 2026-09-21.** wbrt restored the player to **stock firmware, not Walkman
> One**, with USB-MSC up and **no adb** (stock ships adb off; `/system/vendor/sony/bin/AdbEnabler`
> exists but needs a shell to run, which is the chicken-and-egg). Two consequences:
>
> * **17.4 and 17.6–17.7 do not apply until Walkman One is reinstalled** — there is no
>   `/sbin/boot_complete.sh`, no `/contents/CFW/settings.txt` and no `clv` tint on stock. (When W1
>   *is* reinstalled, adb comes back for free by adding a line `ADB=1` to `CFW/settings.txt` over
>   MSC — that block runs outside the `TMD5` guard, so it works even in the "tuning not applied"
>   state. On stock there is no such hook.)
> * **This is not a setback for builds ① and ②.** Stock is Cinder's known-good target; it is where
>   the stock-like UI skin gets built and where everything except the firmware axis can proceed.
>   **17.3 is now the priority, and it needs no device at all.**
>
> Getting adb back on stock means flashing something that enables it — the dev-channel Cinder
> package self-enables adb — which needs either `tools/flash.sh` (root on the host) or the
> end-user installer. Owner's call; nothing below is blocked on it except 17.1–17.2.

### Phase A — no boot risk at all (read-only, stock firmware running)

| # | Item | Do | PASS |
|---|---|---|---|
| 17.1 | **Get the evidence off the player before anything overwrites it** | `adb pull /contents/cinderhome.log`, `adb pull /contents/cinder_home_install.log`, and `adb shell ls -la /data/cinder/` | Either the launcher wrote breadcrumbs (→ the loop is **above** the launcher, and the log names the rung) or it wrote nothing (→ the loop is **beneath** it, i.e. appmgr) |
| 17.2 | **Does `cinder-home` start on 3.02 at all?** — the decisive, loop-proof test | With the **stock app still Home**, run the binary from a shell: `adb shell 'LD_LIBRARY_PATH=/system/vendor/sony/lib:/system/vendor/unknown321/lib:/system/lib:/usr/lib:/lib /path/to/cinder-home'`. It cannot take Foreground and will exit — that is expected | A **link error, missing symbol or SIGSEGV appears immediately**. That is the answer. This cannot loop the device because nothing repoints `.appcfg` |
| 17.3 | ~~**Which Sony libraries differ between 1.02 and 3.02?**~~ **DONE 2026-09-21, off-device: 0 symbol differences across all 13 Cinder-linked libs; easel/appmgr byte-identical. 65 of the full set identical, 18 differ — of those Cinder links, only `libEffectCtrlDmp.so` and `libMediaStoreServiceClient.so`, both same-exports/different-code** | Off-device: symbol-diff Walkman One's `/system/vendor/sony/lib` against the catalogued 1.02 set in the Sony-files repo (`firmware/nw-a50/1.02/system/symbols/`) | A list of changed/removed exports. If `easel`/appmgr-facing symbols moved, 17.2's failure is explained and the fix is a per-firmware build |
| 17.4 | **Confirm the wbrt restore put Walkman One back intact** | `adb shell 'nvpstr kas; nvpstr fpi; nvpflag -x mid; cat /opt2/sig; tail -30 /contents/CFW/boot_log.txt'` | `kas` nw-wm1a, `fpi` NW-WM1Z, `/opt2/sig` `wm1z`, and a fresh boot entry. **Note whether it still says "tuning was not applied"** — it did before the loop, so that is pre-existing, not damage |
| 17.5 | **NVRAM state, for the external-tuning question** | `adb shell 'md5sum /dev/block/mmcblk0p3'`, compare with `/opt2/stock/nv_bk` | Equal ⇒ no tuning applied. Records the baseline before any tuning work, and is exactly the test Walkman One's own boot script uses |

### Phase B — cheap, still no install

| # | Item | Do | PASS |
|---|---|---|---|
| 17.6 | **Clear Bass with the stock UI as reference** (was 16.5) | Cable **out**. Set Clear Bass in Walkman One's Sound Settings, then compare the service log and effect state against what `cinder-probe --clearbass` writes | The difference names what `Eq6band::UpdateProcCond` waits for. Do **not** run `cinder-probe` playback paths while the stock app owns the player |
| 17.7 | **Read `clv`** | `adb shell 'nvpflag -x clv'` against `COL` in `/contents/CFW/settings.txt` | They agree. Confirms Cinder can honour the icon tint for free |

### Phase C — only after 17.1–17.3 have an answer

| # | Item | PASS |
|---|---|---|
| 17.8 | A `cinder-home` that **starts** under 3.02 (however it is achieved) | 17.2 runs clean |
| 17.9 | Re-attempt the install, **cable pass written by hand**, wbrt backup current | Cinder paints |

**Do not re-attempt an install on Walkman One before 17.2 answers.** The failure mode is a boot
loop below the escape ladder, and the only way out of it is the one that was just used.

---

## Open from 2026-09-22 — can a Walkman One user install a RELEASE?

> **Owner report, 2026-10-01:** yes — the owner's own player is Walkman One running Cinder, and "all of the installers
> are working".

Cinder **runs** on Walkman One: proven twice now, and 2026-09-22 added an install onto a live W1
3.02 player over adb that came up clean with the cable in (`cable escape stood down — the pass is
spent`), plus FM through the register path, the firmware line in the install log, and the `Base`
row on Settings ▸ Device. **None of that is the path a stranger uses.** Everything below is about
the release artifacts, not the app.

| # | Item | Do | PASS | If it fails |
|---|---|---|---|---|
| 18.1 | ~~**Does an `nw-wm1a`-sealed `.UPG` install on Walkman One at all?**~~ **ANSWERED 2026-10-30 (#41): not with the KAS alone.** On a Walkman One 3.02 A55 (kas `e8d171a5…`), the plain `nw-wm1a` package stopped at `CHECK MD5 & SIGNATURE` (`failed to check md5 & signature`, fur `EUPG`); the same payload sealed with Walkman One's passkey (`upgtool -w`, now what `pack_upg.sh` does for `nw-wm1a`) ran to `COMPLETE` (fur `CMPL`) and Cinder came up as the Home app. The running system's `/bin/fwpchk` says the opposite (plain OK, `-w` refused), so test W1 packages through the updater only. Original row: The one open question that decides the shape of everything else here. See the correction above — this has never been measured | `bash cinder-home/tools/pack_upg.sh dev nw-wm1a`, stage `cinder_home_install.nw-wm1a.upg` on the drive, `nvpflag fup 0x70555766` over adb, reboot. Read the result back with `nvp zr 26 4` | The updater runs and Cinder is installed. `nvp zr 26 4` is NOT `45 55 50 47` (`EUPG`) | `EUPG` again = W1's `fwpchk` really does mutate the key, and **W1 needs a non-`.UPG` install route** (a documented adb/script path). That is a release-notes decision, not a bug |
| 18.2 | **The release packs a Walkman One package** | `tools/release.sh` calls `pack_upg.sh stable` with no model, so `dist/stable/` carries `nw-a50` only. Add the `nw-wm1a` pack (and the uninstall) once 18.1 says a package is worth shipping | Both packages in `dist/stable/`, both round-trip-checked | Gated on 18.1: if no `.UPG` installs on W1, shipping a second one is worse than useless — it looks like support that does not exist |
| 18.3 | **The end-user installer knows which player it is talking to** | `installer/src/` has no model or KAS awareness: one package, one vendor SCSI command. A W1 player silently drops it | The installer reads the player's KAS (or model) and picks the package, or says plainly that this player needs the W1 route | Silence is the whole problem here — the 09-21 session was spent on a failure that wrote nothing anywhere |
| 18.4 | **Uninstall on Walkman One** — `cinder_home_uninstall.upg` has never run there | After 18.1, uninstall and confirm W1's own player returns | W1 boots its own Home app; `.appcfg.real` restored | A player that cannot be uninstalled is not shippable to strangers |
| 18.5 | **The stable channel on W1** — everything proven so far is `dev`, which self-enables adb. Stable has no adb, and on W1 that means no diagnosis at all unless `ADB=1` is set in `/contents/CFW/settings.txt` | Install stable on W1; boot; break nothing | Cinder paints, and the install log names the firmware | The install log is the only channel left: it is why `firmware:` was added to it on 09-22 |
| 18.6 | **`cinder-guard.sh` is still not wired into any installer** — and it is W1-specific (it hooks `bootswitcher.sh`, the only persistent point upstream of appmgr). It is the sole backstop below the launcher's own counter | Decide: ship it for W1 installs, or leave it a manual step documented in the W1 route | A W1 install either installs the guard or says why it does not | Init blocks on the script that calls it, which is why it was not wired in on 09-21. That trade needs a decision, not a default |

---

## 19 — 2026-09-28 — the redesign's first two passes, and three community requests

**ALL PASS — 19.1 to 19.16, on the owner's A55, 2026-09-28** (dev build `b2a428d1`, installed over
adb, one reboot). Kept as the run sheet for the next time these screens change.

Everything here is host-tested and in the golden previews (`docs/archive/PLAN_redesign_2026-09.md` Parts A
and B). No flash is needed: a dev build installed over adb and one reboot covers the lot. The first
two rows change what the owner sees at every boot, so they come first.

| # | Item | Do | PASS | If it fails |
|---|---|---|---|---|
| 19.1 | **The player opens on the Library** (the new default home) | Reboot | The Library is on screen after boot; Back reaches Now Playing | A player that opens on a blank Library (scan not yet in) should still land there once the library arrives — `home_pending` |
| 19.2 | **Menu ▸ START ON** | Pick each chip, reboot after *Now Playing* and after *Last screen* (leave it on an album first) | The player opens where chosen; *Last screen* reopens the album | `home_screen` / `home_last` in `cinder_settings.conf` say what was saved |
| 19.3 | **Settings ▸ Display** | Palette, Accent swatches, Night, Volume chips, Size slider, Visualiser | Each does what it did on the old Settings rows | — |
| 19.4 | **Minimal volume readout** | Display ▸ Volume: *Minimal*, press Vol± | A thin accent bar across the top, gone after the usual timeout | — |
| 19.5 | **Bluetooth ▸ THIS DEVICE** | Connect LDAC headphones | *Sound quality* shows the LDAC rate and opens the codec screen; *PAIR NEW* in the section label opens pairing | — |
| 19.6 | **Lyrics chip** | Play a song with an `.lrc` or embedded lyrics, then one without | LYRICS chip top-left on the first, none on the second; one tap opens the words | The chip is drawn from `has_lyrics()`; the words arrive with the track change |
| 19.7 | **Pull-down panel OFF (the default)** | Drag down from the status bar on the Library and on Settings | The list scrolls exactly as before; nothing opens | Any claim with the setting off is a regression: `cinder_quick_pull_begin` must return 0 |
| 19.8 | **Pull-down panel ON** | Settings ▸ Pull-down panel on. Drag down from the status bar about a finger's width | The panel opens; brightness, Bluetooth, night and sleep chips work; a tap below it or Back closes it; a drag started below the status bar still scrolls | A short pull (under 60 px) must open nothing and must not register as a status-bar tap (the Menu) |
| 19.9 | **Long names** | A headphone name over 30 characters; an album with a long artist credit | Both fit (ellipsis) instead of running off the screen | The text audit (`cinder-host --audit`) is the host check for these |
| 19.10 | **Palette picker** | Copy `slate.palette`, `paper.palette` and one broken file into `cinder_palettes/`; unplug; Display ▸ Palette | All listed with swatches; tap one and the screen repaints; *Added* puts the newest copy first; the broken file sits under SKIPPED with its reason | An *Added* order that looks random means the files' mtimes did not survive the copy — the sort falls back to name for equal times |
| 19.11 | **SensMe grid** | Menu ▸ SensMe with a tagged library | Tiles with counts; a tile opens its channel; the button shuffles all; with *Follow the time of day* on, the tile for the hour says NOW and the button plays it | A NOW tile on the wrong channel for the hour is the boundary table in `sensme::time_channel_id` — Cinder's guess, not Sony's |
| 19.12 | **Bluetooth debug log** | Bluetooth ▸ THIS DEVICE ▸ Debug log on; connect and disconnect headphones; switch it off | A toast names `cinder-bt-log-<time>.btsnoop` on the drive, and Wireshark opens it | "Could not read the Bluetooth log" = mtkbt wrote it 0600 root: `adb shell ls -l /tmp/hci_sniffer_log_*`. The fix is a setuid copy (like `cinder-clock`) or a chmod from the launcher — decide then |
| 19.13 | **Sound quality** | Bluetooth ▸ THIS DEVICE ▸ Sound quality with LDAC headphones connected; tap SBC, then LDAC, then *Connection priority* | The strip reads `<NAME> · LDAC`; each tap applies as it did from the old page (the same `BtCodecChanged`); with SBC chosen the LDAC rows go and VOLUME CONTROL moves up | A strip saying `CODEC 0x.. · ASKED FOR LDAC` while LDAC plays means the raw byte changed meaning — check `link_codec_name` |
| 19.14 | **Device screen** — **On the cable, PASS 2026-10-24**: FULL with a grey bar, then CHARGING with the accent bar; CHARGER flickered to "Needs the battery helper" after each battery tick, fixed the same day (stable over 16 s); on the installed fix, CHARGING held through eight seconds of ticks. On battery not run | Settings ▸ Device, on battery and then on the cable; scroll to the end | The strip shows the status word; the bar fills in the accent only while charging; CHARGER reads a state with the helper installed, or "Needs the battery helper" without it | — |
| 19.15 | **Help & controls** — **PASS 2026-10-24** (adb): one list, the replay starts at Welcome and ends back on Help | Menu ▸ Help & controls; scroll to the end; tap *Replay the introduction*; swipe through it | One list; the replay starts at Welcome and finishing it lands back on Help | The Menu used to open the intro directly; a Menu row that still does is an old build |
| 19.16 | **Sound strip** | Sound with every effect on, at the largest text size | Two lines under the header; the second ends with the output (`3.5MM` or `BT·…`) | — |

---

## 20 — 2026-09-28 — R3's queue extras

**ALL PASS — 20.1 to 20.5, on the owner's A55, 2026-09-28** (dev build `3912e3b8`, installed over
adb, one reboot). Kept as the run sheet for the next time the queue changes.

Host-tested (unit tests, and three harness scenarios for stop-after). Needs a dev build and one
reboot. Play something first.

| # | Item | Do | PASS | If it fails |
|---|---|---|---|---|
| 20.1 | **Save Up Next** | Play an album; Up Next ▸ SAVE (NOW PLAYING heading) ▸ DONE | Toast "Saved to Playlists · N songs"; Library ▸ Playlists has it with the playing song and everything after, in order; you stay on Up Next | A playlist with 0 songs = the library DB did not resolve the rows (`cinder-ffi: Up Next saved as …` in the log says how many) |
| 20.2 | **Stop after this song** (jack) | Settings ▸ Sleep timer to END OF SONG (or the pull-down ▸ *Song*), mid-song | Now Playing shows SLEEP AT SONG END; the song plays to its end and pauses; ▶ plays the next song; the sleep row is back to OFF | A second of the NEXT song before the pause = the extrapolated pause missed and the fallback caught it (log: `stop-after: the next song began`). Note it — `STOP_AFTER_LEAD_MS` may need to grow |
| 20.3 | **Stop after this song** (Bluetooth) | As 20.2 with headphones | The same | — |
| 20.4 | **Repeat album** (jack, then BT) | Play an album from its 1st song, queue a song from another album after it (swipe right), tap repeat until ALBUM shows; skip to the album's last song | After it the album's FIRST song plays, not the queued one, and Up Next highlights it | Log `repeat album — lapping N songs` 2.5 s before the end. A click at the lap on BT is the known cost of the re-issue (the same as the queue rebuild) |
| 20.5 | **Repeat album off again** | During 20.4, tap repeat to *one* then *off* before the album's last song ends | After the last song the queued song plays — the rest of the list came back | If the album laps anyway, the re-derive on leaving album (`queue_pending`) did not fire |


---

## 21 — 2026-09-29 — DAC EQ, 32-bit FLAC, linear amp

> **Owner report, 2026-10-01:** the BT receiver works (21.7 and 21.9 were already PASS). The report did not single
> out 21.10 (Use Sony's receiver), the DAC EQ or the linear amp, so those rows say what they said.

Host-tested; the DAC EQ helper's tables were also written and read back on the W1 reference player
(`analysis/RE_codec_tone_table.md` §4). Needs a dev build and one reboot, and wired headphones for
21.1–21.3. Start with the volume low.

| # | Item | Do | PASS | If it fails |
|---|---|---|---|---|
| 21.1 | **DAC EQ is audible** | Wired headphones, music playing. Sound ▸ Advanced ▸ DAC EQ: drag BASS to −12, then TREBLE to −12 | Bass clearly thinner; then the top dulls too. Reset brings both back | Log `dac eq: … -> rc=0` but no change = the kernel did not reload the block (re-plug the headphones: that forces `adjust_tone_control`). `rc=4` = no Sony tone table on this player |
| 21.2 | **Boost lowers, never clips** | TREBLE to +6 | Treble tilts up and the rest gets quieter; no distortion on loud tracks | Distortion = the pre-gain is not reaching the codec; check the log line's curve |
| 21.3 | **Source Direct holds it flat** | With BASS at −12, Sound ▸ Advanced ▸ Source Direct on, then off | Full bass with Direct on; thin again with it off; the DAC EQ screen says "held flat" while Direct is on | A click at each change is worth noting (reload pop) — count them |
| 21.4 | **32-bit FLAC skipped** | Tap "Anything" (Sprain) in its album | Toast "Skipped a 32-bit FLAC…"; the next song plays; no AUDIO STOPPED banner. Log: `FLAC wider than 24 bits — skipped` | AUDIO STOPPED = the file reached PlayerService: `cinder-ffi` should log how many undecodable paths it loaded at startup |
| 21.5 | **32-bit FLAC alone** | Play the Sprain album on shuffle; then play the song on its own from search | Shuffle: no toast, the song never comes up. Alone: "Can't play a 32-bit FLAC…", nothing starts | — |
| 21.7 | **BT Receiver** — **PASS 2026-09-29, owner-reported (Windows PC, 48 kHz, 33 s)** | Bluetooth ▸ RECEIVER MODE › ▸ on; pair from a phone/PC; confirm the code on the Walkman; play | Sound at the jack; the page says Playing from <name> | Logcat `BtPlayerService`: AVSNK 2 waiting / 4 connected / 5 streaming. Stuck at 4 = nothing sent yet; check the PC's output device |
| 21.8 | **BT Receiver from an iPhone** | As 21.7 from iOS | Pairs | Failed 2026-09-29: "NW-A50series is not supported" before any code appeared |
| 21.9 | **BT Receiver from an iPhone, with the page cancel** (2026-09-30 build) — **PASS 2026-09-30, owner-reported: iPhone and Windows paired and played; both negotiated AAC (codec byte 0x03), snoop-confirmed** | Headphones OFF so the reconnect ladder is paging; open the Receiver page, switch on, pair from the iPhone | Pairs; log has `rx: RequestCancelConnection rc=` before `EnterFuncMode(A2dpSink)`, then `RequestStartConnectWait rc=1 … sink status 2` | `sink status 1` = the entry still lost the race: the log should then show `re-issuing connect-wait` within ~5 s. With HCI snoop on (`--btlink hci on`): EIR must list AudioSink and Write Scan Enable must be 0x03 |
| 21.11 | **Pair and Connect while the player searches for other headphones** (2026-12-30) — **PARTLY 2026-12-30**, NW-ZX300 on Walkman One: Connect during a search for the switched-off pair was asked for after 0.5 s and linked after 3.5 s, music played. Pair during a search, an NFC tap and an A50 are open | One pair of headphones paired and switched off, a second pair not paired yet. Bluetooth off and on; scan at once and tap Pair on the second pair within 30 s. When it is paired, tap Connect | Paired and linked within about 5 s each. Log: `Pairing(row 0): RequestCancelConnection rc=`, then `the radio is free, Pairing rc=1` and `result byte=1`; then `RequestConnection rc=1` within 3 s of the tap | Before, on an NW-ZX300: Pairing refused for 23 s (`result byte=0`), Connect asked for 63 s after the tap. `RequestCancelConnection` three times = the page did not end; it then waits as before |
| 21.10 | **Use Sony's receiver** (2026-09-30 build) | Receiver page ▸ Use Sony's receiver ▸ Restart | Stock boots straight into its BT receiver; pair the iPhone there. Restart → back in Cinder, music plays | Log: `sony-rx: stored function was N`, `SetInt(6) ok … reads back 6`. Stock opened on music instead = the resume key is not what setFuncTree reads (RE_findings "Receiver via stock"). Back in Cinder: `sony-rx: restored stock's function to N` and `FuncMode at boot = 0`; a `2` there must be followed by `EnterFuncMode(MediaPlay)`. No sound in Cinder afterwards = FuncMode was left in sink — report it |
| 21.12 | **A waiting Pair or Connect does not cross into Receiver mode** — PARTLY VERIFIED 2026-12-30 (NW-A55: Connect tapped during the player's own search, then Receiver on: nothing was asked for in 107 s of Receiver mode. The Connect had gone out 0.6 s after the tap, so one still waiting, and Pair, are covered by tests only) | With paired headphones switched off and Bluetooth just turned on (the player is searching), tap Pair on a second pair (or Connect on another paired device), and switch Receiver on at once. Wait a minute, switch it off | No pairing and no connect in Receiver mode. After it the player may look for the last headphones again, as after any drop. Log, while Receiver is on: no `the radio is free, Pairing`, no `RequestConnection` for it | A `Pairing rc=` or `RequestConnection rc=` after `rx: entering receiver mode` |
| 21.13 | **NFC and the Devices rows in Receiver mode** — DEVICE-UNVERIFIED | In Receiver mode: tap NFC headphones; then pair a phone to the player and play. Leave the mode and tap the headphones again | Log `nfc: receiver mode is on — tap ignored`; the phone pairs and plays as before; afterwards the tap works | The phone cannot pair or play, or the headphones do not answer a tap after leaving |
| 21.14 | **Bluetooth switched on just before Receiver mode** — DEVICE-UNVERIFIED | Bluetooth off, paired headphones on. Switch Bluetooth on and switch Receiver on within a second | The headphones are not connected by the player. Log: `rx: entering receiver mode`, no `RequestLastDeviceConnection` after it | `bt: RequestLastDeviceConnection() rc=` after `rx: entering receiver mode` |
| 21.6 | **Linear headphone amp** | `docs/PLAN_sound_2026-09-29.md` §1 | As written there | As written there |


---

## 22 — 2026-09-29 — Library views

> **Owner report, 2026-10-01:** shipped in 0.3.14 and in use on the owner's Walkman One player, reported as working
> along with most of what the 10-01 audit (C1) listed as host-tested only. Not reported row by row,
> so the rows below are still the way to say exactly what passed.

Host-tested (hit tests for every grid tile and compact row, the A-Z jump, persistence) and in the
golden previews (`library_*_grid`, `library_*_compact`). Needs a dev build and one reboot. The one
thing only the device can say is whether 96 px covers load fast enough while the grid scrolls.

| # | Item | Do | PASS | If it fails |
|---|---|---|---|---|
| 22.1 | **The view button** | Library ▸ the icon left of the ORDER caption (left of search when search is installed). Tap it on each tab | Albums and Artists: list → grid → compact → list. Songs: list ↔ compact. Playlists: list ↔ grid. A toast names each view; the first item on screen stays first | A tap that opens search or cycles ORDER instead = the zones overlap at this text size; note Settings ▸ Display ▸ Size |
| 22.2 | **Grid covers** — **PASS 2026-10-24** (adb): real covers within half a second of a four-swipe fling | Albums in grid; fling down a long library, then back up | Real covers within a frame or two of each line appearing; no stall on the fling | Gradients that never turn into covers = the 96 px files are missing from the art cache (`/data/cinder/art`, `*.t96`); a stall = too many loads per frame (`GRID_LOADS_PER_FRAME`, cinder-ffi) |
| 22.3 | **Grid taps** — **Albums PASS 2026-10-24** (adb): the cover and the name both open the album. Artists grid not run | Tap a cover, then an album's name under its cover | Both open that album; on Artists the right-hand tile opens the artist, not shuffle | Wrong album = render and hit test disagree; screenshot it |
| 22.4 | **Kept after a reboot** | Leave Albums in grid and Songs compact; reboot | Both come back that way (`lib_views=list,grid,…` in `cinder_settings.conf`) | — |

## 23 — 2026-09-29 — Design styles (Now Playing)

> **Owner report, 2026-10-01:** shipped in 0.3.14 and in use on the owner's Walkman One player, reported as working
> along with most of what the 10-01 audit (C1) listed as host-tested only. Not reported row by row,
> so the rows below are still the way to say exactly what passed.

Host-tested: the style contract (every target ≥ 44 px, no overlaps, reachable at its middle), the
overflow audit at every UI scale, taps, scrub and page swipe per style, and persistence. Golden
previews `now_playing_nocturne_*`, `now_playing_terminal_*`. Needs a dev build and one reboot. Only
the device can say whether the inset cover costs a visible frame on a track change, and whether
the styles read at arm's length.

| # | Item | Do | PASS | If it fails |
|---|---|---|---|---|
| 23.1 | **Pick a style** | Settings ▸ Display ▸ STYLE · NOW PLAYING ▸ tap Nocturne, then Terminal, then Cinder, going back to Now Playing each time | Now Playing is redrawn in that style at once; Library and Settings stay as they were | A chip that picks the wrong style = the chip row and its hit test disagree at this text size |
| 23.2 | **Every control, per style** | In Nocturne and in Terminal: play/pause, prev, next, shuffle, repeat (all four modes), heart, the title (Track information), each toolbar slot, the band under the status bar (Menu) | Each does what its label says, first time | Note the control and the style; a miss means the layout and the draw disagree |
| 23.3 | **Seek and pages** | Drag along the rail; swipe left and right across the cover; swipe below it | The rail follows the finger and seeks on release; the cover swipe turns cover → spectrum → level; below it, a swipe skips | — |
| 23.4 | **Track change cost** | Terminal or Nocturne, cover page; skip through ten tracks with real covers | The new cover appears with the new title, no stutter in the visualiser | A visible hitch = the one-time 480 → 396/400 px resample (`art::draw_fitted`) is too slow; note it |
| 23.5 | **Night and 140%** | Night on; then Display ▸ Size at 140% | Cover dimmed; nothing runs off the panel; the times stay on screen | Screenshot it |
| 23.6 | **Kept after a reboot** | Leave Nocturne picked; reboot | Nocturne again (`style=nocturne` in `cinder_settings.conf`) | — |

## 24 — 2026-09-29 — The visualiser's own FFT (PCM tap)

> **Owner report, 2026-10-01:** shipped in 0.3.14 and in use on the owner's Walkman One player, reported as working
> along with most of what the 10-01 audit (C1) listed as host-tested only. Not reported row by row,
> so the rows below are still the way to say exactly what passed.

Host-tested: the slot header layout as read off the device, slot choice by timestamp, stereo to
mono, a window running on into the next slot, format refusal, a missing queue file, band
placement for 12–64 bands, and the Bands row. The layout was read on this player 2026-09-29
(`docs/PLAN_pcm_visualiser.md`). Needs a dev build and one reboot. Only the device can say whether
the bars are in time with what you hear.

| # | Item | Do | PASS | If it fails |
|---|---|---|---|---|
| 24.1 | **The tap draws** | Play a library track, Now Playing, visualiser on. `adb shell 'grep "pcm tap" /contents/cinderhome.log \| tail -3'` | A line every 15 s: `heard N ms (+D by the queue) … the card played M ms …, 0 packets missed; F frames in 15.0 s`, with N within 50 of M for a song started with the visualiser on, and F near 15 times the Frame rate | Packets missed: the reading thread is held up. N far from M: send the lines. **PASS 12-23**, 16 and 24 bit, start, pause, seek, skip and gapless |
| 24.2 | **In time** | Wired. A track with a hard kick drum; watch the lowest bars, then skip and seek | Each kick lifts the left bars as you hear it, not before or after; nothing moves in the silence after a skip | Bars early or late: note by roughly how much |
| 24.3 | **Bands** | Settings ▸ Display ▸ Visualiser ▸ Bands: step through 12, 24, 36, 48, 64, going back to Now Playing each time | That many columns, every one moving, none stuck at the bottom | A column that never moves = a band with no bin; note the count |
| 24.4 | **Sony's analyzer is off** | While playing with the visualiser on: `adb shell 'cut -d" " -f14,15 /proc/$(pgrep -f "hagodaemon AudioAnalyzerService" \| tail -1)/stat; sleep 20; cut -d" " -f14,15 /proc/$(pgrep -f "hagodaemon AudioAnalyzerService" \| tail -1)/stat'` (or the owner's own before/after) | The analyzer's CPU ticks barely move (was 160 ticks in 20 s, 7.9% of a core) | Ticks still climbing = the shell is still starting it; the tap is not staying fresh |
| 24.5 | **Fallback** | Play FM radio (or USB-DAC) with the visualiser on | The visualiser still moves (Sony's analyzer, interpolated) | Flat bars = the switch-over left nothing drawing |
| 24.6 | **In time over Bluetooth** | The same as 24.2 with earbuds | As 24.2 | The lead is a guess here (`LEAD_NO_CARD_US`): say early or late and by roughly how much, and which earbuds |
| 24.7 | **Smooth** | Wired, Frame rate 45, any style, a minute of a busy song | No stops and no jumps; no click or gap in the sound | Note the song and the time, then the log |

## 25 — 2026-10-04 — R4: ratings, play counts, smart playlists, the playlist editor

**UNVERIFIED — nothing in this section has run on a player.** Host-tested (748 player tests), in
the golden previews (`album_rated`, `artist_played`, `library_playlists_smart`,
`playlist_page_smart`, `playlist_edit*`, `view_edit*`), and driven by touch in the simulator. Needs
a dev build and one reboot. The files are in [`TRACK_DATA.md`](TRACK_DATA.md).

What only the device can say: whether the files survive a reboot and a cable, whether a write to
`/contents` is ever felt in the audio or the UI, and whether a play is counted at the right moment.

| # | Item | Do | PASS | If it fails |
|---|---|---|---|---|
| 25.1 | **Rate a song** | Play a song; tap its title on Now Playing; tap the 4th star on the Rating row | Four stars lit at once; wait 5 s, then `adb shell cat /contents/cinder_stats.tsv` shows the song's path with `4` | No file = `stats not written (…)` in `cinderhome.log` says why. A hitch in the audio at the write is worth noting, with the file's size |
| 25.2 | **Clear it** | Tap the 4th star again | No stars; after 5 s the song's line is gone (or its rating is `0` if it has plays) | — |
| 25.3 | **Survives a reboot** | Rate two songs, wait 5 s, reboot | Both ratings are back on Track information; log has `track stats: N rated or played` with N ≥ 2 | N = 0 with the file intact = the file was read before `/contents` was up. The next rating must MERGE, not replace: rate a third song and check all three lines are in the file |
| 25.4 | **A play is counted** | Play a 3-minute song past its half-way point | Within ~5 s of the half-way point the song's `plays` goes up by one and `last_played` is the player's clock | Counted at the start, or twice = `stats::Listen`; note the song's length |
| 25.5 | **A skipped song is not** | Play 10 s of a song, skip | Its count does not change | — |
| 25.6 | **Counted with scrobbling off** | With `/contents/cinder_no_scrobble` present (or the install option off), repeat 25.4 | The count still goes up; `.scrobbler.log` does not grow | — |
| 25.7 | **Album and artist pages** | Open the album of a rated song; then its artist | Album: stars top right. Artist: albums newest first, stars beside the rated album, MOST PLAYED above SONGS with the song from 25.4 | Albums in A–Z order = the year did not parse; note what the album row says |
| 25.8 | **USB hand-over** | Rate a song and at once (within 3 s) Settings ▸ USB mode | On the PC, `cinder_stats.tsv` already has the rating | Missing = the flush before `EnterUsbMsc` did not run |
| 25.9 | **A file edited on the PC** | In USB mode, add a line for another song by hand (`path<TAB>5<TAB>0<TAB>0`); turn USB off | After the library reloads, that song shows five stars | — |
| 25.10 | **Make a smart playlist** | Library ▸ Playlists ▸ SMART; Name ▸ type a name ▸ DONE; RATING 4+; SAVE | You land on its page: SMART PLAYLIST, the rated songs. `cat /contents/cinder_views.conf` has `[name]` and `rating=4` | No file = the save did not run: any tap should trigger it, so tap something and look again |
| 25.11 | **It follows the ratings** | Rate another song 5; open the smart playlist | The song is in it | — |
| 25.12 | **Play and shuffle it** | PLAY, then SHUFFLE on its page; tap a row | It plays as that list, in order / shuffled / from the row; Next stays inside the list | Plays the song's album instead = it went through `PlayIndex` |
| 25.13 | **Survives a reboot** | Reboot | The smart playlist is at the top of the Playlists tab with its diamond | Gone = `cinder_views.conf` was read before `/contents` was up; the next save must keep what is in the file |
| 25.14 | **Edit a playlist** | One of your own playlists ▸ EDIT. Drag a row by ≡ past two others; × another; UNDO; × again; DONE | Toast "Playlist saved"; the page shows the new order; the `.m3u8` has it, and a `#CINDER-EDITED:` line; the Playlists tab shows EDITED on it | The drag scrolls the list instead of lifting the row = the shell did not offer the contact to `cinder_reorder_begin` on this screen |
| 25.15 | **Long list** | In the editor of a playlist longer than the screen, hold a row and drag it to the bottom edge | The list scrolls under the row and it lands where it is dropped | — |
| 25.16 | **Back does not save** | EDIT, remove two rows, swipe Back | Toast "Changes not saved"; the playlist is unchanged | — |
| 25.17 | **A member on a missing card** | A playlist with tracks on the SD card: take the card out, reboot, EDIT, move a row, DONE; put the card back, reboot | The card's tracks are still in the playlist | Tracks lost = `Store::reorder` did not keep unresolved entries; keep the `.m3u8` before and after |
| 25.18 | **Shuffle by album** | Settings ▸ Shuffle to ALBUMS; play a playlist that spans several albums; tap shuffle on Now Playing; open Up Next | Toast "Shuffled by album"; the playing album's remaining songs come first, then whole albums, each in order. Shuffle off restores the playlist's order | — |
| 25.19 | **Shuffle by artist** | Settings ▸ Shuffle to ARTISTS; Library ▸ Songs ▸ Shuffle all songs; then Up Next ▸ MIX | Whole artists, album by album | Slow or a stall on the whole library = note the time; the deal is one pass, but the sequence hand-over is the known 512-track path |
| 25.20 | **Kept after a reboot** | Leave Shuffle on ALBUMS; reboot | Still ALBUMS (`shuffle_by=albums` in `cinder_settings.conf`) | — |

## 26 — 2026-09-30 — R5: sound profiles per output, the grouped Sound screen, effects parity

(§25 is left for the R4 work — ratings, play counts, playlists — built beside this in another
branch.)

**2026-10-18: rows 26.4, 26.6 (the profile half), 26.8 (the per-output half) and 26.9 are retired.**
Profiles per output were replaced by Sound ▸ Presets with A/B as a compare (owner's call); the
new rows are in `ROADMAP.md`, Device tests. 26.2 still stands as "A and B are whole sounds".

**Nothing in this section has run on a player.** It was built host-only, with no device attached.
Host-tested: the profile data model and every route edge (734 Rust tests in the player workspace), the settings round
trip including a file from before R5 and a damaged one, the atomic settings write, the grouped
Sound list's layout, hit test and scroll at every UI scale, two harness scenarios for the shell's
half (`profile-route`, `profile-same`), goldens `sound_*`, `profiles*`, `bluetooth_*`. The C++
compiles and links for the device (ARM, glibc 2.23, libc++ 3.9). Needs a dev build and one reboot.

Every Sony call this section depends on is marked in the source as **signature from disassembly,
unverified on device**: the `fx-verify` read-back getters called from inside `cinder-home`
(26.3), and the whole of `SoundServiceSettingsDmp` (26.7).

| # | Item | Do | PASS | If it fails |
|---|---|---|---|---|
| 26.1 | **The grouped Sound screen** | Menu ▸ Sound. Scroll to the end and back. Tap each switch; tap VPT and DC Phase through their values; drag Balance; tap MONO and CENTRE; tap Equalizer; tap Advanced | Profile row, then ENHANCE (Equalizer, DSEE HX, ClearAudio+), SPACE (VPT, DC Phase, Vinyl), LEVEL (Normalizer, Balance), then Advanced. The signal path stays put while the list scrolls under it. Every tap lands on the row under the finger; a vertical drag that starts on the Balance track moves the knob, one that starts anywhere else scrolls | A tap that lands one row off after scrolling = render and hit test disagree: note the row and roughly how far it was scrolled |
| 26.2 | **A and B are whole profiles** | On A: DSEE HX on, VPT Club, an EQ curve, Advanced ▸ Tone Control on with Bass +4. Tap **B**. Then tap **A** | B: everything at its own values (fresh: all off, Tone Control off). A: every one of those back, Advanced included. Toast `Profile B · Headphone jack`. Audible change both ways | Advanced values that do not follow = `SoundSetup` missing a field. Mono and the linear amp must NOT change with A/B — that is intended |
| 26.3 | **The read-back works from inside cinder-home** (unverified signatures) | After 26.2: `adb shell 'grep fx-verify /contents/cinderhome.log \| tail -5'` | `fx-verify(…): ok, N values read back as sent` with N ≈ 30 | `…differ:` listing nearly every value that is switched ON reading 0 = the getters get no reply in-app (the probe needs its own Framework pump for them). The profile still applied; the read-back is then removed or given a pump. A FEW values differing = a real mismatch: send the line |
| 26.4 | **Bluetooth uses its own profile** | Sound ▸ Profile row ▸ tap **Bluetooth** so it reads B. Set B up differently from A (it is not live, so: go back, tap B in the header, tune it, tap A). Connect headphones. Disconnect them | On connect: toast `Profile B for Bluetooth`, the Sound header shows B, the headphones play B's tuning. On disconnect: toast `Profile A for Headphone jack`, the jack plays A's. Log: `profile: bt connect -> profile B for Bluetooth`, then `profile: bt disconnect -> profile A for the 3.5 mm jack`, each followed by an `fx-verify` line | No `profile:` line on disconnect = `apply_profile_if_switched` is not reached on that edge. Toast but no audible change = see 26.5 |
| 26.5 | **Which effects actually run on Bluetooth** (goal 7; [`RESEARCH_bt_dsp_2026-09-30.md`](RESEARCH_bt_dsp_2026-09-30.md) §6) | Headphones connected, music playing. `adb logcat -c`; switch ONE effect on; wait 2 s; `adb logcat -d \| grep isproc`. Repeat for the 10-band EQ, Tone Control, VPT, DC Phase, Dynamic Normalizer, Clear Phase, Vinyl, DSEE HX. Then the same on the jack | Per effect, `<Class>::UpdateProcCond … isproc is 1` on switch-on. Expected from the static read: 1 for the EQ and Tone Control on both routes; the others unknown | An effect at `isproc is 0` on Bluetooth and 1 on the jack is not applied over A2DP: its row must say so on that route. Record the table of results in the research note |
| 26.6 | **USB-DAC's profile, and whether effects reach PC audio** | Profiles ▸ USB-DAC to B. Enter USB-DAC mode with a PC streaming, jack output. Then the `isproc` read of 26.5 | Toast and log line as 26.4 (`usb-dac switch`). `isproc` lines appear when an effect is toggled, and B's EQ is audible on the PC's audio | No `isproc` lines at all = Sony's chain is not in the USB-DAC path. Not a defect: the row's subtitle ("effects on PC audio unverified") becomes "Balance only", and this row is closed as measured |
| 26.7 | **`SoundServiceSettingsDmp` reads** (unverified signatures; read-only) | `adb push cinder-probe /tmp/pv`; with the launcher's `LD_LIBRARY_PATH`: `/tmp/pv --soundsettings` | Six lines `soundsettings: <name> = <n>` with n ≥ 0, then `done, pump ticks=N` with N > 0. `logcat` shows the sound service's own `GetParams` lines | `-2` = the library threw on an empty reply (its `std::stoi` is unguarded) — the shim caught it; that key has no value on this model. `-1` = the client could not be built. A hang names the row it stopped on (each is logged before it is read). Do not write these settings until the values are understood |
| 26.8 | **Kept after a reboot, and across an upgrade** | With jack = A, Bluetooth = B and both tuned: reboot with headphones off | Sound shows A with A's tuning (the boot is on the jack even if the file was last written on Bluetooth). `cinder_settings.conf` has `profile_jack=a`, `profile_bt=b`, `profile_usb=…` and `bank_adv=` / `bank_tone=` lines. No `cinder_settings.conf.tmp` left on the drive. On the FIRST boot after upgrading from 0.3.14: B has the same Advanced values A had (they were shared before), nothing sounds different | A stale `.tmp` file = the rename failed on this card's filesystem: send `ls -la /contents/cinder_settings*` |
| 26.9 | **Bluetooth ▸ Sound profile** | Bluetooth screen, THIS DEVICE | Three rows — Sound quality, Sound profile (value A or B), Debug log — all above the RECEIVER MODE link, none overlapping it; five paired devices still fit above. The row opens Sound profiles | Overlap with the footer at a large text size: screenshot it |

## 27 — 2026-10-04 — Boot to stock hands Sony's EQ back

Reported on r/walkman 2026-10-04: after Boot to stock, the stock equalizer changes nothing. Cause
(read from the code, not yet measured): Cinder sets `SetSelectUsingEq(2)` (10-band) and the sound
service keeps it; stock uses the six-band (1) and never calls the selector. Fix: `boot_to_stock()`
sends selector 1 and Source Direct off before the restart (`stock_handback_fn`, harness scenario
`stock-handback`).

| # | Item | Do | PASS | If it fails |
|---|---|---|---|---|
| 27.1 | **Reproduce on the old build first** | On v0.3.14: Settings ▸ Boot to stock. In Sony's player, play a track on the jack and push the equalizer's bass to the top and back | No audible change (the report) | If the EQ works, the cause is something else: stop and read `adb logcat \| grep isproc` in stock before trusting the fix |
| 27.2 | **The hand-back** | On this build: Settings ▸ Boot to stock. Same EQ test in Sony's player | The equalizer is audible. `cinderhome.log` from the Cinder boot before it holds `boot-to-stock: handed the EQ selector back … flushed` | Line says the flush FAILED: the stock boot's log should then hold `stock-eq: EQ selector 2 -> 1`. Line says flushed but EQ still dead: the selector is not what stock reads; `cinder-probe --fx` after returning shows `SelectUsingEq` |
| 27.3 | **Cinder takes its EQ again** | Restart from stock into Cinder; Menu ▸ Sound ▸ Equalizer, push a band | Audible; `fx-verify` (26.3) or `cinder-probe --fx` shows `SelectUsingEq=2` | Cinder's EQ dead after a stock visit: the boot apply did not re-send the selector |
| 27.4 | **Use Sony's receiver takes the same path** | Receiver ▸ Use Sony's receiver ▸ Restart (with 21.10) | The log line of 27.2 before the restart | — |
| 27.5 | **The other roads to stock** (2026-10-04: the launcher hands the EQ back) | From Cinder, with a cable in and `cable_escape_off` removed, reboot so the cable escape fires. Try Sony's EQ | The equalizer is audible. `/data/cinder/cinderhome.log` holds `stock-eq: EQ selector 2 -> 1`; `/data/cinder/eq_owned` is gone | No log line and the marker still there = the launcher on the player is older than the app (reinstall). Line present, EQ dead = the selector is not the cause: `cinder-probe --fx` in stock |
| 27.6 | **It runs once** | Reboot into stock again by the same route | No second `stock-eq:` line | A second line = the marker was written by something other than a Cinder start |
| 27.7 | **Uninstall is not covered** | Uninstall with Cinder's EQ in use, without a Boot to stock first | Sony's EQ is probably dead until a preset is picked or the player is reset: record what happens | — |

## 28 — 2026-10-04 — Soundscapes

Host-tested ([`SPEC_soundscapes.md`](SPEC_soundscapes.md) "Tests"): the generator, the shim through
`LD_PRELOAD`, the mix hook on the Bluetooth stream, the page, and the shell's line and route in the
harness. **Needs a release or dev build with the new `libcinder_mono.so`** for 28.5–28.7, and
Wampy's preload for those three at all. Start with the volume low: a soundscape at 100% on its own
is as loud as music.

| # | Item | Do | PASS | If it fails |
|---|---|---|---|---|
| 28.1 | **On its own, through the jack** | Wired headphones, nothing playing. Menu ▸ Soundscapes ▸ Rain | Rain within a second; the strip says ON ITS OWN · HEADPHONES. Log: `soundscape: playing on its own through hw:0,4 at 44100 Hz` | Strip WAITING FOR THE OUTPUT + `cannot open the jack (… busy)` = Sony's sound service still holds the PCM after a pause: wait 30 s and note whether it ever lets go. Opened but silent = the codec is muted while the player is stopped — note `amixer -c0 cget name='playback mute'` |
| 28.2 | **On its own, over Bluetooth** | Headphones linked over Bluetooth, nothing playing | Rain in the headphones; strip ON ITS OWN · BLUETOOTH. Log: `ldac: handshake accepted`, then `soundscape: playing on its own over Bluetooth` | `handshake REJECTED` = the link negotiated 48 kHz: report it (the player sends 44.1 kHz). No socket = the source did not open; send the `ldac:` lines |
| 28.3 | **Music takes the output back** | During 28.1, play a song; pause it; play again. Repeat over Bluetooth (28.2) | The song starts at once every time, with no error and no AUDIO STOPPED banner. Log: `soundscape: the output is free for the music` before each start; after the pause the soundscape comes back within a few seconds | A song that fails to start = the yield did not finish in 300 ms (`yield TIMED OUT`): that is a defect to report before anything else on this list |
| 28.4 | **What it costs** | Soundscape on its own, screen off, 10 min: `adb shell 'cat /proc/$(pgrep cinder-home)/stat \| cut -d" " -f14,15'` before and after, for Rain and for Fire | Under 5% of one core | Higher: note which sound; the self-test's host cost table says which part is heavy |
| 28.5 | **Over library music, jack** (Wampy installed) | Play a song, then Menu ▸ Soundscapes ▸ Beach, With music at 30% | The beach under the song; strip OVER THE MUSIC. `/tmp/cinder_mono.log`: `jack: soundscape mixed in (fmt 2, 2 ch, 44100 Hz)`. Volume buttons move both together | `rate never seen` in the log = the HAL commits its rate some other way: send the log. Clicks = report the sound and the track's format |
| 28.6 | **Over library music, Bluetooth** (Wampy installed) | As 28.5 over LDAC | The beach under the song in the headphones. `bt: soundscape mixed in (fmt 2, 2 ch, 44100 Hz)`; the stream stays up | A dropout or a reboot: stop, send `/tmp/cinder_mono.log` and `last_kmsg`; `touch /data/cinder/mono_shim_off` takes the hooks out |
| 28.7 | **Two levels** | During 28.5, pause: the soundscape should rise to the On its own level (through the shim if Sony keeps writing, else the shell's own player) | Quieter under music, fuller alone, with no jump at either edge | No change on pause = the line was not rewritten: `cat /tmp/cinder_ambient` before and after |
| 28.8 | **Over USB-DAC → LDAC** | USB-DAC to Bluetooth from a PC playing music, soundscape on | The soundscape under the PC's audio; strip OVER USB-DAC / RADIO | Nothing: the pump read `g_amb_want_sound` as 0 — send `soundscape:` lines |
| 28.9 | **Without Wampy (Walkman One)** | As 28.5 on a W1 player | Strip SILENT WHILE MUSIC PLAYS while the song plays; the soundscape comes back on pause | It plays over the music anyway = something else preloads the shim: interesting, report it |
| 28.10 | **Sleep timer** | Soundscape on its own, sleep timer 15 min (or Song) | When it fires the soundscape fades out and the switch reads off | — |

## 29 — 2026-10-04 — Visualisers from the decoded audio

Host-tested (`viz::signal_tests`, `vizsig` tests, golden previews `viz_signal_*`). The tap itself
is §24; this is what is now drawn from it. Needs a dev build and one reboot.

| # | Item | Do | PASS | If it fails |
|---|---|---|---|---|
| 29.1 | **Scope** | Now Playing ▸ spectrum page, style Scope, a track with a steady bass note | A waveform that stands still on a held note and changes shape with the music | A crawling trace on a steady tone = the trigger never fires (very quiet input): note the track |
| 29.2 | **Stereo field** | Style Stereo field: a mono recording, then a wide stereo one | Mono: a vertical line and the correlation bar at the right end. Wide: a cloud, the bar nearer the middle | Lying on its side = the channels are swapped or inverted somewhere: report it |
| 29.3 | **Meters** | Style Meters, a loud master | Bars near the right; peaks briefly at the end; held ticks wait 1.5 s then fall | Pinned at full scale on quiet music = the samples are mis-scaled (24-bit read as 16) |
| 29.4 | **Spectrogram** | Style Spectrogram for 10 s | Five seconds of history scrolling left; a kick drum is a bright stripe at the bottom | — |
| 29.5 | **Bands only** | FM (or USB-DAC) with Scope chosen | "Needs library playback" on the spectrum page; Spectrogram and the bar styles still draw | A blank page = the fallback text failed |
| 29.6 | **Cost** | Spectrum page, each new style, 20 s: cinder-home's `/proc/<pid>/stat` ticks | Close to Bars' | Much higher for Stereo or Spectrogram: note which |

## 30 — 2026-10-04 — The owner's decisions on R4 and R5

Host-tested (790+ player tests, golden previews `artist*`, `view_edit*`, `profiles*`, `menu*`).
Needs a dev build and one reboot.

| # | Item | Do | PASS | If it fails |
|---|---|---|---|---|
| 30.1 | **Menu** — **PASS 2026-10-24** (adb): no Equalizer row; Sound ▸ Equalizer opens DAC EQ (the owner's equalizer is the DAC's) | Open the Menu | No Equalizer row; Sound ▸ Equalizer opens the equalizer | — |
| 30.2 | **Artist page** — **PASS 2026-10-24** (adb): SONGS · 48 folded, SHOW ALL opens it and reads HIDE, a second tap folds it | Library ▸ Artists ▸ an artist with albums | Albums, then `SONGS · n` with SHOW ALL and no song rows. Tap the header: the list opens, the word reads HIDE. Tap again: folded. Shuffle artist still plays every track | Rows under a folded header = the fold was not applied to the hit test |
| 30.3 | **Shuffle per smart playlist** | Playlists ▸ a smart playlist ▸ EDIT ▸ SHUFFLE: Albums ▸ SAVE, then its Shuffle band | Whole albums, each in track order, in a random album order. `cinder_views.conf` holds `shuffle=albums`. With Settings chosen it follows Settings ▸ Shuffle | Songs at random with Albums chosen = the view's mode did not reach the deal; send the file |
| 30.4 | **Mono per profile** | Sound profiles ▸ ALSO PER PROFILE ▸ Mono on. Profile A: Mono on. Switch to B: Mono off. Switch back and forth | Mono follows the profile (with Wampy's shim: audible; without: the switch and `/tmp/cinder_mono` follow). With the row off again, mono is one value for both | The file `/tmp/cinder_mono` not following = `mono_flag_apply` did not run on the switch |
| 30.5 | **DAC EQ and amp per profile** | The same with DAC EQ (a different curve in A and B) and Linear amp | Log: one `dac eq:` line per switch, only when the curves differ; `hp amp:` follows within a few seconds | A `dac eq:` line on every route change with equal curves = the compare failed |
| 30.6 | **Nothing changes by default** | A player upgraded from the previous build, all three rows Off | Mono, the amp and the DAC EQ behave as before across A/B and route changes | — |

## 31 — 2026-10-04 — Idle with Bluetooth, and what stays powered behind a dark panel

Measured on the cable, Walkman One, 2026-10-04 (`/proc/clkmgr/pll_test`, `subsys_test`, `clk_test`):

| | screen dark, before stage 1 | stage 1 |
|---|---|---|
| VENCPLL (295.75 MHz, feeds the display bus) | ON | off |
| `SYS_DIS` (display power domain) and 13 display clocks | on | off |
| `SYS_CONN` (WiFi/Bluetooth chip's domain), Bluetooth switched off | on | off |
| UNIVPLL, USB0 | on (the cable) | on (the cable) |

So everything the dark panel still costs is switched off by stage 1, and stage 1 does not run in
the first 180 s of a boot, for the first 60 s of idle, or at all while playing over Bluetooth.

| # | Item | Do | PASS | If it fails |
|---|---|---|---|---|
| 31.1 | **The quiet poll** | Bluetooth on, nothing connected, screen dark for 6 minutes; `grep -c "BT route poll" ` is not logged, so instead: switch the headphones on | They connect and the UI shows them within a second or two of the link, as before. Log: `bt: link state changed (listener)` | Connects but the UI lags up to a minute = the listener did not fire for this link: report it; `btpoll` falls back to 3 s only when the listener is not registered |
| 31.2 | **Stage 1 while playing over Bluetooth** — **RUN 2026-10-04, PASS** on Walkman One with LDAC headphones, and the default since | Headphones connected and playing, screen off, listen for 5 minutes | The music does not stop or stutter. Log: `suspend: stage 1 also while playing over Bluetooth (default…)`, then `suspend: idle 5 s -> early suspend`. Measured: display domain off, 1285 -> 931 interrupts/s, link up through four entries and exits | Music stops or the link drops: the log says `the Bluetooth link went away during stage 1` and it stops for that boot. `touch /contents/cinder_no_suspend_bt` keeps it off. Still wanted: a second pair of headphones, and a long listen |
| 31.5 | **Idle blank locks after five minutes** | Settings ▸ screen-off timer 30 s. Leave it. Touch the dark screen after 1 minute, then leave it 6 minutes and touch again | First touch wakes it. After 6 minutes touch does nothing and Power wakes it. Log: `screen: dark for 5 min after the idle timeout -> locked` | Touch still wakes it after 6 minutes = the lock did not run; Power does not wake it = report the log |
| 31.6 | **Bluetooth auto off** | Settings ▸ Bluetooth auto off on. Bluetooth on, pause, screen off, leave 11 minutes | Bluetooth switch reads off; log: `bt: idle 10 min with the screen off -> radio off`. Playing over Bluetooth for 11 minutes with the screen off does NOT switch it off | Radio off mid-song = `audible` was wrong for that route: report the log |
| 31.3 | **What Bluetooth costs idle** | Bluetooth ON, nothing connected, screen dark, 6 minutes: `adb shell 'grep -E "SYS_CONN" /proc/clkmgr/subsys_test'` | Record `state(0)` or `state(1)` in stage 1. `state(1)` = the radio's domain stays powered for as long as Bluetooth is switched on, and an automatic radio-off after N minutes without a link would be worth building | — |
| 31.4 | **Framebuffer blank** (not run: needs the owner) | Screen dark, before stage 1: `echo 4 > /sys/class/graphics/fb0/blank`, read `grep VENCPLL /proc/clkmgr/pll_test`, then `echo 0 > …/blank` | VENCPLL off while blanked and the panel comes back on the next wake = the display can be switched off the moment the screen goes dark, without stage 1, which would cover Bluetooth playback too | VENCPLL stays ON = this kernel's blank does nothing; stage 1 is the only switch |

## 32 — 2026-10-04 — The hagodaemon wrapper (a preload on a player without Wampy)

Installed by hand over adb on the owner's Walkman One player on 2026-10-04; since 2026-10-05 it
is the `preload` component (§35), which is what installs and removes it. `/proc/clkmgr`
is not involved. Measured that day: 28 services start through it, `/proc/<SoundServiceFw>/environ`
holds the `LD_PRELOAD` and no other service's does, `/tmp/cinder_mono.log` reads `loaded into
SoundServiceFw`, `audio flowed — load count cleared`, and `mono ON` / `jack: … summing` when the
flag is set. Framebuffer blank (31.4) was also run: it changes nothing on this kernel.

**Measured the same day with the headphone jack recorded by a PC** (`ffmpeg -f dshow`, stereo,
48 kHz), which settles 32.1 and 32.2 on the jack without ears:

| | off | on |
|---|---|---|
| Mono (`/tmp/cinder_mono`): level of left minus right, above 200 Hz | −48.2 dB | **−91.8 dB** (the sum unchanged at −41) |
| White noise over a song (`/tmp/cinder_ambient`): level above 14 kHz | −67.1 dB | −49.6 dB at 300/1000, −39.1 dB at 1000/1000, −68.1 dB off again |
| Stage 1 entered mid-song (72 s recorded, noise bed at full) | — | no gap of 3 ms or more |

32.3 (Bluetooth) is still nobody's measurement.

| # | Item | Do | PASS | If it fails |
|---|---|---|---|---|
| 32.1 | **Mono by ear** | Sound ▸ Mono on, a track with hard left/right panning, wired headphones | Both ears the same; off again restores the stereo picture | Log says summing and the ears disagree = the hook is on a PCM that is not the one playing |
| 32.2 | **Soundscape over music, jack** | Play a song, Menu ▸ Soundscapes ▸ Beach, With music 30% | The beach under the song; strip OVER THE MUSIC; `/tmp/cinder_mono.log`: `jack: soundscape mixed in` | Strip still says SILENT WHILE MUSIC PLAYS = Cinder did not see `/tmp/cinder_mono_shim` |
| 32.3 | **The same over Bluetooth** | 32.1 and 32.2 with headphones linked over LDAC | As on the jack; the stream stays up. Log: `bt: …` lines | A dropout or a restart: `touch /data/cinder/mono_shim_off`, reboot, report the log |
| 32.4 | **Off switch** | `touch /data/cinder/preload_off`, reboot | No `LD_PRELOAD` on SoundServiceFw, no `/tmp/cinder_mono_shim`; everything else as before | — |
| 32.5 | **Removing it** | `sh /system/vendor/cinder/bin/cinder-preload.sh remove` as root with `/system` writable, reboot (by hand: `mv hagodaemon.real hagodaemon`) | `cinder-preload.sh status` says `wrapper: not installed` and `bootswitcher.sh: Sony's` | — |

## 33 — 2026-10-04 — Suspend to RAM (stage 2), Sony's idle state

Background: `analysis/RE_sony_idle_baseline.md`. Opt-in, `/contents/cinder_ram_suspend`. **Have the
player in hand:** if it does not wake, hold Power until it restarts. Keep `cable_escape_off` armed.

| # | Item | Do | PASS | If it fails |
|---|---|---|---|---|
| 33.1 | **It suspends and Power wakes it** — **RUN 2026-10-05, PASS** | File present, boot, wait 4 minutes, nothing playing, Bluetooth not connected. Pull the cable, screen off, leave 3 minutes, press Power | Screen lights (it may take a second). Log: `suspend: idle and off the cable -> releasing the wakelock`, then `suspend: resumed from RAM`; `icx_pm_helper/resume_count` above 0 | No wake: hold Power to restart, delete the file over USB, report `/proc/last_kmsg` |
| 33.2 | **USB comes back** — **RUN 2026-10-28 on stock 1.02, STABLE v0.3.21-rc1: PASS** (wakelock released at 364 s, Power, `resumed from RAM (r12=0x20)`, cable in: `PC host detected — auto-entering mass storage` 3 s after the resume; usb-resume: already CONFIGURED, nothing to do). **RUN 2026-10-05: FAIL; with the board-ID fix the same evening, PARTIAL** (gadget `CONFIGURED` 5 s after the plug and Windows listed it, then the port stopped answering on re-enumeration; `analysis/RE_usb_after_resume.md`). **RUN 2026-10-26 on stock 1.02, dev build: PASS** — suspended at 209 s, Power at 211 s, cable in: the gadget was already `CONFIGURED` as `mass_storage,adb` by Sony's own USB manager, `usb-resume` had nothing to do, and adb answered once usbipd re-attached | After 33.1, plug the cable in | The PC sees the player; charging starts | Dead until a restart = the 2026-09-04 `a_idle` fault is still there: stage 2 stays opt-in |
| 33.3 | **Plugging in wakes it** | Suspended, plug the cable in without pressing anything | The charge light / PC connection appears | Nothing until Power = a suspended player on a charger does not charge: a blocker for making it default |
| 33.4 | **Never under music** | Play on the jack, screen off 3 minutes; the same over Bluetooth | Music never stops; no `releasing the wakelock` line | It stopped: delete the file, report the log |
| 33.5 | **How often it wakes by itself** | Leave it suspended 30 minutes | `resume_count` rises by a handful at most | Dozens = something is waking it; `spm_r12` names the source |

## 34 — 2026-10-04 — One definition of "audible" (radio and USB-DAC with the screen off)

| # | Item | Do | PASS | If it fails |
|---|---|---|---|---|
| 34.1 | **FM with the screen off** | FM Radio on, a station playing, screen off, listen 2 minutes | The station keeps playing. No `codec: idle 30 s` line and no `suspend: idle … early suspend` line while it plays | Sound stops at 30 s = the codec was put in standby: report the log |
| 34.2 | **USB-DAC with the screen off** | USB mode DAC, the PC playing, screen off 2 minutes; jack and then LDAC | Sound continues on both | As 34.1 |
| 34.3 | **Sleep timer and the radio** | FM on, sleep timer 15 min (or the shortest), wait | The radio switches off; log `sleep timer expired -> radio off`; the FM screen shows it off | Station still playing = `fm_off_now` did not run |
| 34.4 | **Auto power off and Bluetooth auto off under the radio** | Both on, FM playing, screen off, 35 minutes | Still playing; the player and Bluetooth still on | Either acted = the source was not counted |
| 34.5 | **Bluetooth auto off** — **RUN 2026-10-04, PASS** | Bluetooth on, nothing playing, screen off 10 minutes | Log `bt: idle 10 min with the screen off -> radio off`, then `bt: toggle OFF` (seen at 632.9 s, ten minutes after the blank) | — |
| 34.6 | **Sleep after USB-DAC, by Stop** (#82) — **RUN 2026-12-28 on an NW-ZX300 (Walkman One 3.02, 4.4 mm): PASS**, open on the A50 | More than 3 minutes after boot: USB-DAC on, play from a computer, Stop, screen off | `suspend: idle 5 s -> early suspend`, then `codec: idle 30 s`, in either order, within about a minute | Neither line = something still counts as sound (`audible_now`) |
| 34.7 | **Sleep after USB-DAC, by the cable** (#82) — **RUN 2026-12-28 on an NW-ZX300 (Walkman One 3.02, 4.4 mm): PASS** for the first pull, the short one not tried; open on the A50 | As 34.6, but pull the cable while the computer plays. Then once more, putting it back within 5 seconds | `usb-dac: cable out for 10 s -> leaving USB-DAC mode`, then the lines of 34.6. A cable put back in time keeps the mode on | The mode stays on = `usb_connected()` still says yes |
| 34.8 | **USB-DAC comes back with the computer** | USB-DAC on, play from a computer, pull the cable, wait 15 s, plug it into the computer again. Then the same with a wall charger. Then the same, but play a song on the player before plugging in | `usb-dac: a computer is back -> USB-DAC mode again` and the sound goes on without a press; the charger only charges; after a song the usual question comes | "A computer is connected" instead = auto-MSC was first |
| 34.9 | **USB-DAC with a dark screen, low latency and Bluetooth** | USB-DAC on with low latency, play from a computer, screen off for two minutes. Then the same with low latency off and Bluetooth headphones connected | The sound goes on both times, and the log has no `codec: idle 30 s` and no `left early suspend` line from that time. Stop the music on the computer: the player may sleep again | |



## 35 — 2026-10-05 — The `preload` component (the wrapper, packaged) and its trial

`deploy/cinder-preload.sh` installs the wrapper, the guard and the six lines in
`/system/bin/bootswitcher.sh`; `deploy/cinder-guard.sh` decides at every boot whether Sony's
`hagodaemon` goes back. Host cases: `tools/test_preload.sh` (42), `tools/test_guard.sh` (32).
**Have the player in hand** for anything below that has not been run: if a boot hangs, hold Power.

**Run on the owner's Walkman One player 2026-10-05, over adb (`tools/cinder-install.sh --preload`):**
the boot script was already the patched one and was left alone; guard log `first boot of this
build - on trial until it has played audio`; Cinder log `wrapper: this boot came up through
cinder-hagowrap`; `/data/cinder/hago_play` appeared on Play and became `hago_ok` five seconds
later; the next boot logged `confirmed - the last boot played audio through it` and
`/db/cinder-guard/hago_ok` holds the wrapper's checksum; the boot after that said nothing.

| # | Item | Do | PASS | If it fails |
|---|---|---|---|---|
| 35.1 | **The trial confirms itself** — **RUN 2026-10-05, PASS** | Install with the component on, boot, play 10 s, reboot | Guard log (`/db/cinder-guard/log`): `on trial` then `confirmed`; mono still reaches the jack | `putting Sony's binary back` = the proof files were not there: read `/data/cinder/hago_*` and the Cinder log |
| 35.2 | **From the `.UPG`, on a player with no Wampy and no guard** | Tick `preload` in the installer, install, boot | Install log: `preload: bootswitcher.sh now calls the guard`, `installed: wrapper …`; the player boots to Cinder; `mono: libcinder_mono.so is loaded` | Install log says which step refused; Sony's `hagodaemon` is unchanged in every refusal |
| 35.3 | **The guard puts Sony's program back** | Install with the component on and boot once, playing nothing. Power off, plug the cable in and power on so it lands on Sony's player (cable escape armed), then restart once | Guard log: `the last boot came up, nothing played yet - still on trial` for the boot onto Sony's player, then `the last boot never reached Cinder - putting Sony's binary back`. `cinder-preload.sh status`: `wrapper: not installed` | Still a wrapper = the guard is not being called: `sha256sum /system/bin/bootswitcher.sh` and send it |
| 35.4 | **Turned off, it comes off** | Install again with `preload` unticked | Install log: `Sony's hagodaemon is back in place`, `bootswitcher.sh is Sony's again`, `guard removed`; boots normally | — |
| 35.5 | **On stock firmware 1.02** | 35.2 on a player that is not Walkman One | As 35.2 | `bootswitcher.sh is not the script this was written for` = a third variant of the file exists: send its sha256 |

## 36 — 2026-10-05 — What is powered during playback, and the Bluetooth disturbance

The owner's report: the player feels warmer during playback, and a slight disturbance about three
minutes into untouched Bluetooth listening. Measured that day on the jack (no Bluetooth sink was
available): screen-off playback in stage 1 is 10% of one core, 94 interrupts/s, 26 °C at the CPU
sensor; `/sys/devices/platform/mt-pmic/*_STATUS` shows which supplies are on
(`analysis/RE_sony_idle_baseline.md` has the table). A thread at normal priority is woken up to
46 ms late during playback whether or not stage 1 is entering; one at the sound service's priority
never more than 8 ms. So stage 1 does not stall the CPU on entry. The first stage 1 entry of the
logged Bluetooth session was at 193.8 s after boot (the 180 s boot grace), and the owner pressed
Previous on the headphones 7 s later: the disturbance is most likely that entry, on the radio's
side. Not proven.

| # | Item | Do | PASS | If it fails |
|---|---|---|---|---|
| 36.1 | **The disturbance, with the log** | Boot, link headphones, play, screen off, do not touch it for 5 minutes. When you hear it, press Vol+ then Vol− at once | `/tmp/cinder_mono.log` has `bt: late` lines at that second, or none. Match against `suspend: idle 5 s -> early suspend` in `cinderhome.log` | Lines at stage 1 entry = the entry is the cause: `/contents/cinder_no_suspend_bt` stops stage 1 on Bluetooth. No lines at all = the stall is past the sound service, in the radio |
| 36.2 | **Pause from the headphones** | Playing over Bluetooth, press pause on the headphones; press again | Pauses, then plays. Log: `input: KEY code=201` then `carry_out: play/pause` | Nothing = the key arrives on a node Cinder does not read: send the log |
| 36.3 | **Codec standby with the screen lit** | Playing over Bluetooth, screen on for a minute | Log: `codec: … DAC/amp to standby` once, and not again at every wake | Repeats at each wake = the route flag dropped: send the log |
| 36.4 | **NFC after a wake** — pause and resume **RUN 2026-10-05, PASS** (log) | Screen dark for a minute, wake it, hold NFC headphones to the mark | They pair or connect as before. Log: `nfc: polling stopped while the screen is dark`, `nfc: polling again, Start(1) rc=0` | No reaction to a tag = Start without Open does not re-arm the reader: report it; the old behaviour is one line (`nfc_dark`) |
| 36.5 | **Warmth** | A normal hour of Bluetooth listening in a pocket | Not warmer than before | Still warm: run `tools/idle_probe.sh arm` during playback off the cable and send the result |

## 37 — 2026-10-15 — Audiobooks

Host-tested: 27 tests, three harness scenarios, the screen in the overflow and golden gates.
**2026-10-15: the PR author (plaquette) installed it on their NW-A55 and reports it works and is "already very good"**
(reported as a whole, so the rows below are not ticked individually). Row 37.11 (series): the same author reports it worked as described on their NW-A55 with MP3 files; M4B and
FLAC / Ogg / Opus have not been tried on a player. One assumption is unmeasured: that Sony's scanner files the
contents of `LEARNING` as ordinary audio rows (`media_type = 1`) in `/db/MTPDB.dat`. Its scanner is
configured for `MUSIC` and `LEARNING` (`g_ms_dirs`), so it should, but no player has been asked.

**It is an installer option, off by default (`audiobooks`, id 5 in the picker).** Every row below
needs it ticked; row 37.0 is the install itself.

Setup: on the player, `LEARNING/<author>/<book>/` with three or four MP3 or M4A files named so they
sort in order (`01`, `02`, …), two books by one author, and a few songs in `MUSIC/`. Let Sony's
scanner pick them up (reconnect from the PC, or the rescan Cinder triggers after USB mass storage).

| # | Item | Do | PASS | If it fails |
|---|---|---|---|---|
| 37.0 | **The option, ticked and unticked** | Install with Audiobooks ticked; read the install log. Then Update with it unticked | `audiobooks: on` and `/data/cinder/audiobooks_on` exists; after the Update `audiobooks: off`, the file is gone, the Music/Books switch is gone and the `LEARNING` files are back among the songs | No `audiobooks:` line = the installer predates the option; the flag missing with `on` printed = `/data` was not writable: send the install log |
| 37.1 | **The scanner lists them, and music stays clean** | Start Cinder after the copy. Read `cinderhome.log` | `cinder-ffi: audiobooks: 2 books, N chapters`. Songs, Albums, Artists and Folders show no chapter of either book. Shuffle all plays only music | No `audiobooks:` line = the files are not `media_type = 1` rows: send `sqlite3 /db/MTPDB.dat "select filename,media_type from object_body where filename like '%LEARNING%'"` |
| 37.2 | **The Music/Books switch** | Open the Library | The title reads "Music", underlined; nothing overlaps at any text size (Settings ▸ Display). Tap it: the Audiobooks list, one row per book, "N CHAPTERS", the title now reading "Books"; tap that: back to the Library on the tab you left. With the Library or the list open, go to Now Playing and tap its Library button: it opens the side you were last on. Remove `LEARNING` and reconnect: the title is "Library" again and nothing in it is tappable | Overlap = send the text size and a screenshot |
| 37.3 | **Start, stop, resume** | Tap a book. Let chapter 1 play for a minute, press pause, power off. Boot, open Audiobooks | The row reads "CH 1 OF N · 1:0x". Tap it: it plays chapter 1 from about where you stopped (within a second of the saved position) | Starts at 0:00 = the seek after the hand-over did not land: `PlayBook(...): chapter 1 of N at … ms` in the log shows what was asked; send it |
| 37.4 | **Chapters carry on, and the place follows** | Let a book run across a chapter boundary. Pause in chapter 2 | The row reads "CH 2 OF N". Resume from the list lands in chapter 2 | Row says chapter 1 = the place is saved on a five-second tick, so check the pause was forced: `/contents/cinder_books.tsv` |
| 37.5 | **Two books, two places** | Listen to book A for a minute, then to book B for a minute. Tap A, then B | Each resumes at its own place; neither disturbed the other | |
| 37.6 | **Music and books do not cross** | Play a song, then tap a book, then a song again | The song starts at 0:00, never seeked to a book's offset | A song starting part-way = an offset leaked: send the log |
| 37.7 | **Finished** | Seek the last chapter of a short book to its last 10 s and let it end | Row reads "FINISHED"; tapping it starts at chapter 1, 0:00 | |
| 37.8 | **Over Bluetooth** | 37.3 with headphones | Same result. The seek after the hand-over is the one the boot resume does, but not yet seen on the Bluetooth route | |
| 37.9 | **The file survives a PC** | Connect to the PC, open `cinder_books.tsv`, change one position, save, eject | The next resume of that book starts at the edited position | A reset position = the PC copy was overwritten: send both versions |
| 37.10 | **Books are grouped under their author** | Put `LEARNING/Author A/Book 1`, `…/Book 2` and `LEARNING/Author B/Book 3` on the player; open the Music/Books switch (tap "Music") | `Author A` heading with Book 1, Book 2 slightly indented below, then `Author B` with Book 3. Tapping a heading does nothing; tapping a book resumes it | A heading that plays, or a book listed twice = send a photo |
| 37.11 | **Series** | Tag the first file of three books by `Author A` with `series` = `Series A` and `series-part` = `1`, `2`, `10` (an MP3; an M4B and a FLAC with the same names if you have them), leave a fourth book untagged; open the Music/Books switch (tap "Music") | Under `Author A`: a `Series A` heading, then `1. …`, `2. …`, `10. …` in that order, indented further than before; the untagged book after them with no heading and no number. Tapping the `Series A` heading does nothing | A series missing for one format = send that file's tags (`ffprobe -show_format`) |

## 38 — 2026-10-18 — v0.3.17 results on the owner's Walkman One player

| # | Item | Result |
|---|---|---|
| 38.1 | **Queue edit in place, across the song's end** | **PASS** (owner, daily use, headphone jack): a song queued mid-track plays next, from 0:00, with no break. Not yet itemised on Bluetooth or with shuffle on |
| 38.2 | **The installer's Clear Bass step** (`install_cinderhome.sh` §1h's commands, run by hand) | **PASS:** the release's `cinder-chain.sh` ran `status`, `set clearbass` (already set), `set default` (original restored, md5 `845e27e9…`), `set clearbass` (patched, md5 `6f594882…`, original kept as `.stock`). Not yet run from the Windows installer's picker |
| 38.3 | **ClearAudio+ on Walkman One** | **Off, as expected:** `DmpFeature::IsFeaturedClearAudioPlus` = 0, and the sound service's own getter reads 0 (`cinder-probe --eqsel`: `ClearAudio+=0 SourceDirect=0`). The probe crashed on exit after reading (`PC=0`, teardown); the Home app was unaffected |
| 38.4 | **Bluetooth auto off during wired listening** | **Not run:** the switch is off on this player (`bt_idle_off=0`), so it never fires. Turn on Bluetooth ▸ Turn off when idle, play on the jack, screen dark 10 min, then look for `bt: 10 min dark, music on the jack, no link -> radio off` |
| 38.5 | **NC probe, start-up path** (`nc_probe` in `cinder_advanced.conf`) | **PASS** on the second build: the file was written 13 s into the boot with every control read, no guard trip. The first build ran `logcat -d` inside the guarded jack tick, overran its 4 s and left that boot without Sony IPC (no audio until the next restart); `logcat` now runs in a background shell. Logcat lines came back empty for the Home app's user on Walkman One. Not run with a Sony NC earphone: that is for the issue #27 reporter |
| 38.6 | **The NC engine on Walkman One** (2026-10-19, no earphones) | **PASS:** `cinder-voltable nc-load` from a clean module state: rc 0, `cxd3778gf_dnc_core` loaded, 42 nodes under `/proc/icx_audio_dnc_data`, no `check_data` error for the seven rebuilt gain tables (a one-bit change IS rejected). Forced with `nc ignore jack state` on, type `nw500n`, gain 15: `noise cancel status` = `nc` for `ainc` and `train`, `ambient` for `ambient1`. All set back. analysis/RE_noise_cancel.md |
| 38.7 | **Noise cancelling with Sony NC earphones** (v0.3.17-rc3) | **Open — needs the earphones** (the #27 reporter). Plug in: Sound shows "Noise cancelling" at the top within a second, log `nc: Sony NC earphones in (5-pin plug)`. Pick the earphone, then Automatic: log `nc: cinder-voltable nc-load -> rc=0` (W1 only) and `nc: mode ainc, earphones nw500n -> written, status nc`; cancellation is heard. Pause 60 s: still cancelling (no `codec: idle 30 s` line). Unplug: the row goes. `cinder_nc_probe.txt` appears 3 s after the plug |
| 38.8 | **Sound ▸ Advanced holds VPT, DC Phase and Vinyl** (v0.3.17-rc3) | **Open:** the three rows at the top of Advanced change the sound exactly as they did on Sound; the list scrolls to the DAC EQ row and the banner; Sound has no More effects row |

## 39 — 2026-10-23 — New options: ATRAC, FM recording, album sound, volume curve, CUE, styles

Host-tested only, except where a row says otherwise. ATRAC and FM recording need the `preload`
component (the hagodaemon wrapper) and their own options ticked; each takes effect at the next
start of Sony's services, which is a restart of the player.

| # | Item | Do | PASS | If it fails |
|---|---|---|---|---|
| 39.1 | **ATRAC from the installer** (`atrac`) | Install with `preload` and `atrac` ticked. Copy a SonicStage `.aa3`/`.oma` to `MUSIC/`, rescan, play it | Install log `atrac: installed`; `logcat` has `ATRAC enabled.` once after the start; the file plays. Already PASS by hand-install 10-22 | `atrac needs the 'preload' component` = the wrapper is not in place; `ATRAC disabled.` = the library is not loaded: `ls /system/vendor/unknown321/lib/preload/` |
| 39.2 | **FM recording on the jack** (`fmrec`) | Install with `preload` and `fmrec`. FM ▸ ON, then RECORD; after 20 s tap it again | The button reads `● REC 0:xx` and counts; `MUSIC/FM Recordings/FM 93.9 MHz <date> <time>.wav` exists and plays the radio. The writer itself PASSed by hand 10-22 (7.9 s WAV) | No file and a `fm-rec: the reader never started` line = AudioIn is not reading (`/proc/asound/card0/pcm1c/sub0/status`) or the library is not loaded |
| 39.3 | **FM recording over BT OUT, and BT OUT itself** | Headphones on Bluetooth: FM ▸ BT OUT, listen, then RECORD for 20 s | The radio sounds right in the headphones (it went through a 32-bit conversion until 10-23, so this is also the first real test of FM over Bluetooth); the WAV plays at the right speed | Fast or garbled audio = send the `fm-bt:`/`ldac:` lines |
| 39.4 | **Album and song sound** | Save two presets (Sound ▸ Presets). Play an album; tap the title ▸ ALBUM until it reads P1, then on one song SONG until P2. Skip through the album, then play another album, then come back | P1 on the album's songs, P2 on that one song only; the other album gets the sound from before; back on the first album, P1 again. Restart mid-album, then play another album: the sound from before still comes back | A sound that sticks after the restart = send `cinder_settings.conf` (the `album_prev_` and `album_sound` lines; song entries start with an invisible \x1e) |
| 39.5 | **Volume curve** | Sound ▸ Advanced ▸ Volume curve ▸ Use every step. Change the volume from 100 to 120 with music playing quietly | Each step from 100 to 120 changes the level (it did not before); `volume curve: curve stock 0 17 33 50 67 83 100 -> rc=0` in the log; `/contents/cinder_voltable.conf` reads `curve,stock,…`. Switch off: `volume curve: off -> stock rc=0`. **Needs an Update install for the curve to come back after a restart** (the launcher learns the `curve,` line there). 10-23: the straight-line curve was written to the codec by hand and accepted (rebuilt table byte-identical to Sony's) | rc 4 = no Sony table found; rc 5 = the write failed |
| 39.6 | **CUE sheet** | Put an album as one FLAC + `.cue` in `MUSIC/`, rescan, open its album page, tap the third track | The page lists the CUE tracks with lengths and the header counts them (log: `CUE sheets — 1 album(s)`); the tap plays from the third track's start. Now Playing names the CUE track and changes name at each boundary; ▷ jumps to the next CUE track's start, ◁ to this one's start (after 3 s) or the one before; at the last track ▷ goes to the next file; Track information shows `CUE sheet · N tracks` | Titles not changing = no sheet found beside the file (name it like the audio file) |
| 39.7 | **Cassette and Clock styles** | Settings ▸ Display ▸ Style ▸ Cassette, then Clock | Every control works as in Terminal (Cassette) and Nocturne (Clock); Cassette's reels turn while playing; Clock shows the status bar's time | Send a photo |
| 39.9 | **Winamp skin** | **Needs the dev build (shell action 61, Stop).** Copy two classic `.wsz` (e.g. Winamp's base skin from your own copy) to the top of the drive; Settings ▸ Display ▸ Style ▸ Winamp; play an album; hold the player with its top to the left | Log `Winamp skin <name>: loaded`; the window fills the top of the landscape screen, three playlist rows under it; the time counts, the title scrolls when long, the spectrum moves. Try every control: ▶ ‖ ■ (pauses at 0:00) ◁ ▷, shuffle, repeat, volume (the level changes, no portrait HUD), balance, the seek bar (tap and drag), EQ, PL (playlist full screen, its title bar back), ⏏ (Settings), a playlist row, the time (remaining), the visualiser (spectrum, scope, off). Display ▸ Winamp chip again: the next skin, and it stays after a restart | `no readable main.bmp` = send the skin's name; ■ not going back to 0:00 = send the `carry_out: stop` lines; a button answering for its neighbour = send a photo and which one |
| 39.10 | **Cassette tape** | Copy a tape folder (an 800×480 JPEG and its `config.txt`) to `cinder_cassette/tape/<name>/` and a reel's frames to `cinder_cassette/reel/other/`; Display ▸ Style ▸ Cassette; play | Log `tape <name> loaded, reel other: N frame(s)`; the tape fills the screen on its side, the text where `config.txt` puts it, the reel turning while playing and still when paused; left / middle / right thirds do ◁ ▶‖ ▷, the top right corner opens the Menu; no status bar or HUD across it. A `cassette.txt` in an album's folder switches tape for that album only | A long freeze when the album changes = the decode (note how long); `stopped at N frames (memory cap)` = a reel too large |
| 39.8 | **The guided installer** | Install with the window: Start (pick "Everything"), step through the six group pages, review, install. Then Update | The review lists what each ticked option changes; Update opens on the review with the player's own choices | |
| 39.11 | **Out of Wampy's folder** (A4) — **`.UPG` PATH PASS 2026-10-28**: v0.3.19 stable installed, then v0.3.21-rc1's Update (15 choices kept): `migrate: Cinder's files are out of /system/vendor/unknown321, and the folder is gone`, launcher and setuid helpers in `/system/vendor/cinder`, library loaded | Before: `adb shell 'ls -R /system/vendor/unknown321; cat /system/vendor/sony/bin/HgrmMediaPlayerApp.appcfg.real'`. Install the dev `.UPG` (the `nw-wm1a` one on Walkman One), boot, play a song for five seconds, then reboot once more | Install log: `backed up Sony's .appcfg -> .appcfg.real` (on a player whose backup named the launcher) and `migrate: Cinder's files are out of /system/vendor/unknown321`. `ls -l /system/vendor/cinder /system/vendor/cinder/bin` shows 755 folders and the setuid helpers `-rwsr-xr-x`; the `.appcfg` names `/system/vendor/cinder/bin/cinderhome-launch.sh`; `.appcfg.real` says `command: HgrmMediaPlayerApp`. Cinder starts; with `preload`, `/db/cinder-guard/log` shows the new wrapper on trial and then confirmed; Bluetooth AAC still offered with `bt-aac`; USB storage, Power off and the FM screen work (each is a helper in the new folder). **10-24 over adb, through the dev install (not the `.UPG`): PASS** for the install log's two lines, 755 folders, seven setuid helpers, both `.appcfg` files, `unknown321/` holding only `rollback`, the wrapper confirmed after 5 s of audio, and the FM screen opening. Left: the `.UPG` path, USB storage, Power off, `bt-aac` | No Home app = boot with the cable in (rung 0) and send `/contents/cinder_home_install.log`. `left there: …` naming anything but Wampy's files or `rollback` = send the line |

## 40 — 2026-10-24 — Library fixes from the overnight adb pass

| # | Item | Do | PASS | If it fails |
|---|---|---|---|---|
| 40.1 | **The playing row** — **PASS 2026-10-24** (adb): Stratosphere's page marks Gold Dust (track 3), the one paused; Hi-fi, which does not hold it, marks no row | Play a song from the middle of an album; open that album, then a playlist without the song | The album page marks the playing song only; the playlist page marks none | Row 1 marked on a page that is not playing: the page is not following the playing song |
| 40.2 | **Bookmark Lists** — **Listing and opening PASS 2026-10-24** (adb, flag on for the test and removed after) | Add `sony_bookmarks` to `cinder_advanced.conf`, reboot; Playlists ▸ Bookmark List 1 ▸ Play | The lists Sony's player made appear, open with covers and no edit bar, and play | A list missing: send `/cache/bookmark01.json` |
| 40.3 | **"1 track"** | A playlist or album with one song | Its row reads "1 track"; the playlist page's Play reads "1 TRACK · IN ORDER" | "1 tracks" |
| 40.4 | **Whole chip labels** — **Layout PASS 2026-10-24** (adb, 120 %): START ON reads Library · Now Playing · Menu · Last screen; Style is two lines of three, every name whole. Tapping a style not run (it would change the owner's setting) | Menu; Settings ▸ Display; tap each style chip | No "…" in any chip; each chip picks its own style | A chip picking its neighbour: the hit test and the drawing disagree |

## 41 — 2026-10-24 — Low-latency USB DAC, skins list, swap prev/next, title drag, user font, Bluetooth wake

| # | Item | Do | PASS | If it fails |
|---|---|---|---|---|
| 41.1 | **Low-latency USB DAC** — **with the owner present: it loads a kernel module** — **RUN 2026-10-26, owner's NW-A55 on stock 1.02, dev build: PASS** (hand-placed module, not yet through the installer): `finit_module rc=0`, no oops, adb kept; Windows played through it, sound at the jack, good lip sync. With cinder-llusbdac's v0.2.0 patch and `gui=0`, no overlay and the stats on Cinder's page. Same day, switching without a restart: DAC off unloads it (`cinder-msc llusbdac-off`, `delete_module rc=0`, `init audio_func success`), load → unload twice with no reboot, and DAC mode with Low latency off then came up on Sony's path (`card4 UAC2_Gadget`, Sony's player service started). Left: an install through the installer, and a stream through Sony's path after an unload (needs Windows to own the USB port) | Install with "Low-latency USB DAC" ticked. Settings ▸ USB-DAC: Low latency on, then the switch on. Play from a PC, then restart the player | Install log `llusbdac: installed`; `cinderhome.log` `usb-dac: low latency — cinder-msc llusbdac rc=0`; the PC finds a sound card named LLUSBDAC; sound at the jack; after the restart the switch is off again | A freeze or restart: hold Power, untick the option and Update. `rc=1` = send the `cinder-msc: llusbdac:` line (`finit_module` errno) |
| 41.2 | **Skins list** | Two `.wsz` at the top of the drive. Display ▸ Style ▸ Winamp, then Winamp again; tap the second skin. The same with Cassette and two tapes | The list names both, the one in use marked; the tap loads it and goes back; it stays after a restart | |
| 41.3 | **Swap prev/next** | Add `swap_prev_next` to `/contents/cinder_advanced.conf`, press the side ⏭ | It goes to the previous track; without the line, the next | |
| 41.4 | **Drag the Winamp title** | Winamp view with a long title; drag along the title, then press it without moving | The title follows the finger and scrolls on from there; the still press opens Track information | |
| 41.5 | **Your own font** | Copy a Latin TTF under 2 MB to the top of the drive as `cinder_font.ttf`, restart | Log `cinder_font.ttf: in use for the UI's text`; the Library and Settings text is in it; Chinese or other scripts still draw | Log says "not used" = not a font or over 2 MB |
| 41.6 | **Bluetooth sleeps and wakes** | Bluetooth on, headphones off, screen off for 10 minutes; then press any button | Log `radio off (Turn off when idle)` then `the player is in use again -> radio on`; turn the headphones on and they connect | **PASS** 10-28 (dev, owner's A55): see 43.11 |

## 42 — 2026-10-28 — cinder-rescue: full restore, wbrt backups, the DA download and the driver

Windows, the player on Cinder and working, the new `cinder-rescue-windows-x64.exe` in an empty
folder (no `DA.bin`). Rows in order: each is safer than the next. Use a **fresh** backup (42.2) for
every restore row: an older one rolls `/data`, the library and the logs back to its day.

| # | Test | Steps | Pass | Result |
|---|---|---|---|---|
| 42.1 | **DA download** | `cinder-rescue info`, then download mode | Prints "Fetching https://raw.githubusercontent.com/bkerler/mtkclient/…/MTK_DA_V5.bin", "Saved it as DA.bin", then the chip `0x8590` and eMMC CID, and the player restarts. A second `info` downloads nothing | **PASS 2026-10-28** (Windows, owner's A55 on stock 1.02): fetched mtkclient's `MTK_DA_V5.bin` (2023 build), loaded it, chip `0x8590 0xcb01 0x0102`, CID `15010043 4B544134 320202B2 EACA8553` (same as 10-26), restarted |
| 42.2 | **Fresh backup** | `cinder-rescue dump --out fresh.bin` (~21 min) | Ends "Verified: all 38 partitions match" | **PASS 2026-10-28** from the page (Back up): 1280 s, "Verified: all 38 partitions match" |
| 42.3 | **Full dry run** | `cinder-rescue restore --from fresh.bin --parts all --dry-run` | "Same player as the backup (chip and eMMC ID)"; most partitions "already the same"; a few MiB differ in `cache`, `var`, `db`, `usrdata` or `option*` (written since the dump). Nothing written; the player restarts into Cinder | **PASS 2026-10-28** from the page, an hour after 42.2: same player by chip + eMMC ID; mbr…android, nvp and the rest the same; differing: cache 1, var 14, db 5, option1 1, option2 2, option3 2, usrdata 5 MiB (30 of 2,351 MiB); nothing written, restarted into Cinder |
| 42.4 | **wbrt-style proof** | Copy `fresh.bin.manifest`, delete its `chip` and `emmc-cid` lines (as a wbrt backup has none), run 42.3 again | "No eMMC ID … the player must have serial 5194859", then "Same player as the backup (serial 5194859)" | **PASS 2026-10-28** from the page (`--parts bootimg,nvp --dry-run` to keep it short): "No eMMC ID … must have serial 5194859", "Same player as the backup (serial 5194859)", both the same, restarted |
| 42.5 | **Full restore** | Put the manifest back, then `cinder-rescue restore --from fresh.bin --parts all` | Every partition either "already the same" or "wrote the N of M MiB that differed and read them back"; no error. Then the player starts (by itself, or unplug and hold POWER if the tool says so) into Cinder with the library and settings as they were | **PASS 2026-10-28** from the page, from 42.2's backup: same player by chip + eMMC ID; wrote and read back cache 1, var 15, db 5, option1 1, option2 2, option3 2, usrdata 5 MiB (≈10 min, most of it comparing option3's 1 GB); the rest left alone; restarted by itself into Cinder (`cinder-home` up at 13 s) |
| 42.6 | **No driver** (optional, a second PC without wbrt) | Run `info` before any driver; then `cinder-rescue driver` as administrator; then `info` | First: "cannot be opened … run `cinder-rescue driver`" within two seconds. After the driver: 42.1's pass | |

## 43 — 2026-10-28 — v0.3.21-rc1 release checks, driven over adb

The `.UPG` path without the PC's SCSI command: the installer stages to a local folder (it stops at
"could not find the block device"), `adb push` the files to `/contents`, then
`nvpflag fup 0x70555766` (Sony's own "firmware update flag", the one the SCSI command sets) and
`adb shell reboot`. The updater clears the flag (exec_file). Needs adb, so dev or a boot where
Sony's USB manager still has it.

| # | Test | Result |
|---|---|---|
| 43.1 | Update from v0.3.19 stable to rc1 | **PASS**: see 39.11 |
| 43.2 | rc1 stable first boot | **PASS**: library, suspend on by default, auto USB storage, the USB keepalive re-drove the gadget once by itself |
| 43.3 | Uninstall (rc1's package) | **PASS**: Sony's `.appcfg`, `hagodaemon` and boot script back, guard and binaries gone; booted into Sony's player. The bad-backup case: 43.8 |
| 43.4 | Install through the rc1 window's guided pages (owner) | **Installed, with a bug**: `mono` off + `preload` on (what the option text suggests without Wampy) dropped preload, AAC, SBC XQ and FM recording ("preload needs 'mono' as well"). **Fixed 10-28** (the shim stages for either; the device checks the file, not `mono`) and **device-verified** with the owner's same choices through a dev Update: all five installed |
| 43.5 | USB after a suspend, stable rc1 | **PASS**: see 33.2 |
| 43.7 | A playlist over 4,096 songs (dev, owner's A55) | **PASS**: a 9,010-line `.m3u8` (the library twice, absolute `/contents_ext` paths) in `cinder_playlists`; 11 playlists read in 89 ms at boot; the Playlists grid shows "zz Long test 9010 tracks" (fb0 capture). Removed after |
| 43.8 | Uninstall when the launcher backup names Cinder (the 09-22 state; the 10-24 fix) | **PASS**: `.appcfg.real` set to Cinder's own launcher lines, then rc1's uninstall package: `the .appcfg.real backup is missing or names Cinder's launcher - writing Sony's own`, `restored stock .appcfg`, full removal; booted into Sony's player in USB storage (owner) |
| 43.9 | The WM1A curve with no file copying (installer fetches Sony's tables) | **PASS** in a real install from the window (dev installer, owner): `installed ov_127x.tbl … (SHA-256 matches Sony's)`, the DSD table the same, `volume curve: wm1a applied` at boot |
| 43.10 | **v0.3.21-rc2's own release**, Update with `mono` off and `preload` on | **PASS**: rc2's installer staged `libcinder_mono.so` for `preload` alone; the player: `preload: installed`, `bt-aac: installed`, `fmrec: installed`, `llusbdac: installed`, `sbc xq: on` |
| 43.11 | Bluetooth sleeps and wakes (41.6), dev | **PASS**, twice: `idle 10 min with the screen off -> radio off` at 1175 s and 1828 s; a button press gave `the player is in use again -> radio on` within 4 s; on the second wake the headphones came back by themselves, `link is up again — ladder disarmed` 16 s after the press |
| 43.12 | Low-latency USB DAC, switched on from the player (dev, Windows 11 host) | **PASS** (owner listened, wired headphones): Windows lists the audio function as `LLUSBDAC (WALKMAN)` (PID 0B8B, MI_00), so llusbdac owns the gadget; plays cleanly. adb was not reachable from Windows in this mode (its interface had no adb driver), so llusbdac's own counters were not read |
| 43.13 | **`mono` retired** (dev Update, same choices): `preload` carries mono on every player | **Stock PASS 2026-10-30; Wampy half open.** Owner's player (stock, no Wampy): the Update log has no `mono:` lines, `preload: installed`, and Mono still sums on the jack and Bluetooth. **Jack PASS 2026-10-30** (dev `.UPG` Update over adb + `nvpflag fup`; updater `COMPLETE`; components line has no `mono`, `preload: installed`, `libcinder_mono.so` mapped in SoundServiceFw). A 1 kHz left-only / 1.5 kHz right-only test track recorded at the jack: Mono on, both tones on both channels at the same level (L = R, −33.6 / −32.6 dB); Mono off, each tone on its own side only (−25.8 dB vs −77.8 dB, about 52 dB separation, at the method's floor). **Bluetooth PASS 2026-10-30** (owner listening, the same track: each side in both ears with Mono on, one ear each with it off). **Stock half done.** **Needs a player with Wampy** (a community tester): (a) one where `mono` was working, Update through the window: the options show "Mono and soundscapes over music" ticked, the log says `mono: Wampy's library restored to …libsound_service_fw.so` then `preload: installed`, and after a boot both Wampy's sound features and Mono work; `/tmp/cinder_mono.log` has no `SAFE MODE` |
| 43.6 | Back to the owner's dev build (dev Update, same choices) | Done; `cable_escape_off` re-armed |

Also seen: the window lets `Clear Bass (Walkman One 3.02 only)` be picked on stock; the device skips
it with a WARN. Harmless, but the window could hide it off Walkman One.

## 44 — 2026-11-13 — Native DSD, DAC EQ starting points, Walkman One settings carried over

Dev build on the owner's player (stock firmware, `CINDER_VOLTABLE=wm1a`), driven over adb.

| # | Test | Result |
|---|---|---|
| 44.1 | Settings ▸ Playback ▸ **Play DSD natively** on, reboot, play a DSD64 `.dsf` on wired headphones | **PASS** (measured, jack recorded on a PC): log `sound: DSD native on the headphone jack (settings rc 0 0)` 5.5 s into boot (10.0 s after the 11-13 update); the open output is `dsdenc` (pcm2p) `DSD_U8`. A 1 kHz / 500 Hz test tone at −6 dB: no dropouts or clicks in 8 s, 4 dB quieter than converted, noise floor the same, second harmonic −53 dB (converted −64 dB; the test file is a 2nd-order modulator with heavy ultrasonic noise, so this may be the PC input, not the player). Not yet heard by ear. With the WM1A curve DSD is quiet below volume 80 (Sony's DSD table) |
| 44.2 | The same switch off | **PASS**: log `sound: DSD converted to PCM on the headphone jack (settings rc 0 0)` at once; the replay is `cxd3778gf-icx-lowpower` S32_LE 176400; tone −24.5 dBFS, THD −60 dB |
| 44.3 | Only `builtin_dsd_process_mode=1` sent | **Converts** (pcm4p). Both keys are needed; `se_hp_dsd_native_enabled` reads back 0 even when it took effect |
| 44.4 | DAC EQ ▸ the four starting points (Bass +, Treble +, Treble −, Voice), pink noise at 44.1 and 48 kHz | **Found a bug, fixed, PASS.** Before: every band acted at 4× its frequency (Treble + read +0.5 dB at 16 kHz instead of +2.7; Voice tilted up instead of lifting the mids), matching a 176.4 kHz model within 0.5 dB an octave. The codec runs its biquads at 4× the family rate whatever the stream rate (a 44.1 kHz WAV went out at 44100). `codec_eq.h` now designs at 176.4 / 192 kHz; after the update all four presets match their labelled curves within ~0.4 dB an octave on both families. The DAC EQ does not act on native DSD (all four read the same on the DSD tone) |
| 44.5 | Installer on a player with a leftover `CFW/settings.txt` and no saved Cinder choices | Host-tested and a dry run on a copy of the drive: `GMD=1` ticks the Smooth curve, `PMD=0` ticks the matching signature. The owner's real file (`PMD=1`, `GMD=0`, saved choices present) changes nothing, as it should |

## 45 — 2026-11-13 — Covers on network speakers, `cinder.local`

| # | Test | Result |
|---|---|---|
| 45.1 | Phone remote on, Wi-Fi connected; from a PC on the same network `ping cinder.local`, then open `http://cinder.local:8080` | **PASS** (Windows 11): log `cinder-ffi: mdns: cinder.local -> 192.168.0.225`; `ping` resolved `cinder.local [192.168.0.225]`; the page answered 200. The remote page shows "or cinder.local:8080" under the address (Big view fits) |
| 45.2 | The same from an iPhone and from an Android phone's browser | Open. iOS resolves `.local`; some Android browsers do not (the number stays first on the page) |
| 45.3 | Settings ▸ Wi-Fi ▸ Speakers: cast an album with an embedded cover to a UPnP speaker (Sonos), then to a Google Cast device | Open. Pass = the cover shows in the Sonos app / on the TV for each song; an album with only a `cover.jpg` in its folder shows it too |
| 45.4 | Sound ▸ Advanced ▸ **Crossfeed**, a hard-left test tone (100 Hz + 5 kHz) on the jack, recorded on a PC | **PASS**: log `crossfeed ON`, `jack: crossfeed (fmt 2, 44100 Hz)`. Off: right channel at the floor (−74 dB). On: 100 Hz left −47.8, right −52.4 dB (4.6 dB apart; designed 4.5); 5 kHz right −70.6 dB, 26 dB under the left. Not yet heard over Bluetooth |
| 45.5 | Night on + Settings ▸ Now Playing ▸ Cover colours, a bright cover (Boris, *Pink*) | **PASS** after the fix: a dark magenta background, text readable. Before: a near-white page behind dim text (inverted) |

## 46 — 2026-11-13 — ReplayGain

Test files: two 15 s FLAC tones at −12 dBFS on one album, track 1 at 1 kHz tagged track −6.02 dB,
track 2 at 500 Hz tagged 0 dB, both album −12.04 dB. Recorded from the jack on a PC.

| # | Test | Result |
|---|---|---|
| 46.1 | Sound ▸ Advanced ▸ **ReplayGain**: tap through Off → Per track → Per album → Off | **PASS** 2026-11-14: the pill read PER TRACK, PER ALBUM, then off; log `cinder-ffi: replaygain -6.02 dB` and the sound library `replaygain 8389187/16777216`; Off removes `/tmp/cinder_rg` |
| 46.2 | Per track, play the album through on the jack | **PASS**: song 1 −53.8 dB, song 2 −47.8 dB (5.98 dB apart; designed 6.02). Off: −47.8 dB (Dynamic Normalizer off for the test) |
| 46.3 | Per album, the same | **PASS**: both −59.8 dB, 12.03 dB under Off (designed 12.04), level within 0.01 dB |
| 46.4 | Per track, at the change from song 1 to song 2: how late the level follows the song | **PASS** after the fix (2026-11-14, five changes): the level starts to move at the change and is there within 0.15 s; the end of song 1 is untouched. A tapped song is at its level within 0.08 s. Before: the first 0.98 s of song 2 played at song 1's level. The gain now follows the sequence's own "moved to the next song" signal (`sequence(2,0)` in the log), which comes a second before Sony reports the song |
| 46.5 | Per track over Bluetooth headphones | Open. Pass = the same 6 dB between the songs, by ear; the log shows the gain on the `bt` route |


## 47 — 2026-11-14 — Do the sound settings change the sound?

Pink noise (FLAC) on the jack, recorded on a PC, compared per octave against the same noise with
the setting off. Volume raised to 116 for the test so the noise sits 30+ dB over the recording's
own floor (at 56 it sat only ~25 dB over, and those readings wandered by ±2 dB). Two off/on pairs each.

| # | Test | Result |
|---|---|---|
| 47.1 | Sound ▸ Advanced ▸ **Clear Bass** at +10, Dynamic Normalizer off | **PASS**: 31.5 Hz +6.4/+6.9 dB, 63 Hz +8.3/+8.5 dB, 125 Hz +4.2/+4.2 dB, 250 Hz and up within 0.6 dB. Read-back: selector 1, six-band band 0 = 10. Off returns to within 0.3 dB in every octave |
| 47.2 | The same with the Dynamic Normalizer on | **PASS**, smaller: 31.5 Hz +4.5/+5.0, 63 Hz +5.9/+5.9, 125 Hz +2.5/+3.1. The normalizer takes back about 2.5 dB of the boost |
| 47.3 | VPT, Vinyl, Clear Phase, DSEE AI | Open. Rough readings at volume 56 (03:40, near the floor): VPT Club/Hall/Matrix +1.3 to +2.2 dB overall, DSEE AI +2.6 to +3.9 dB, Studio, Vinyl and Clear Phase no change seen. Re-run at volume 116 |

## 48 — 2026-11-14 — Headphone EQ

Test profile `cinder_eq/Test ParametricEQ.txt`: `Preamp: -6 dB`, `Filter 1: ON PK Fc 1000 Hz Gain 6
dB Q 1`, `Filter 2: ON LSC Fc 100 Hz Gain -6 dB Q 0.7` — expected: 1 kHz at 0 dB, 10 kHz at −6 dB,
30 Hz at −12 dB, against the same pink noise with the row off. Recorded from the jack on a PC.

| # | Test | Result |
|---|---|---|
| 48.1 | No `cinder_eq` folder: tap Sound ▸ Advanced ▸ Headphone EQ | **Pass 11-15** — toast "Copy AutoEQ profiles to cinder_eq", row OFF, control file removed |
| 48.2 | The test profile, tap the row; pink noise on the jack | **Pass 11-15** — toast "Test (1/1)", row ON "Test", log `jack: headphone EQ playing (fmt 2, 44100 Hz)`. Music, same 12 s segment off/on, PC noise power subtracted (vol 86): 63 Hz −10.6 (want −11.1), 100 −8.7 (−8.9), 250 −5.6 (−5.8), 1 k −0.3 (−0.1), 2 k −4.1 (−4.1), 10 k −5.7 (−6.0); 31.5 Hz −9.4 (−11.9) is the rig (11 dB over its floor) |
| 48.3 | The same file at 96 kHz (a 24/96 FLAC) | Open — no FLAC over 48 kHz in the library (internal; SD search stopped part-way) |
| 48.4 | Over Bluetooth headphones | Open. Pass = log `bt: headphone EQ playing`; by ear, the bass cut is plain |
| 48.5 | Power off and on with the profile chosen | **Pass 11-15** — after the update reboot: same control file (md5), `headphone EQ playing` on the first song |
| 48.6 | A real AutoEQ profile for the owner's headphones, by ear | Open |

## 49 — 2026-11-14 — Media servers

Needs a UPnP/DLNA media server on the same Wi-Fi: MiniDLNA, Jellyfin, Plex, or Windows Media
Player's "Stream media" sharing on a PC, with a folder holding FLAC, MP3 and one M4A.

| # | Test | Result |
|---|---|---|
| 49.1 | Wi-Fi on and connected; Settings ▸ Wi-Fi ▸ Media servers | **Passed 2026-12-14** (v0.4): the test server and a MusicBee library, in under 6 s |
| 49.2 | Open the server, then folders down to an album; Back up again | Open. Pass = each level lists the server's folders and songs (artist · album under each), Back goes up one level, then leaves |
| 49.3 | Tap the first FLAC song, on the jack | Open. Pass = it plays (log `radio: a song from a media server`), strip `PLAYING · <title> (1/n) · TAP TO STOP` |
| 49.4 | Let it reach the end of the song | Open. Pass = the next song starts by itself and the strip counts on; an M4A in the folder is passed over |
| 49.5 | Tap the strip; then play a song from the library | Open. Pass = the strip stops it; library play also stops it |
| 49.6 | The same over Bluetooth headphones | Open |
| 49.7 | While a server song plays: open Now Playing; press play/pause twice, then next, then previous | Open. Pass = title, artist and the server's cover; the bar moves; pause holds and play goes on (log has no new `radio: a song from a media server` for the resume); next/previous change song |
| 49.8 | In a folder, Search this server ▸ a word from an artist's name | Open. Pass = a level of matching songs (or the server's own error in the strip, if it has no search); a result plays |
| 49.9 | v0.4: open a folder that ends in a picture (`tools/fake_media_server.py`, Albums ▸ the first artist ▸ the first album) | **Passed 2026-12-14**: its three songs are listed at once; before 0.4.6-rc2 it stayed on "Opening…" |

v0.5's page is Wi-Fi ▸ Servers. With no server at home, `tools/fake_media_server.py` is one (run it with
Windows Python when the PC is WSL). Its songs are tones, each of its own pitch.

| # | Test | Result |
|---|---|---|
| 49.10 | Wi-Fi ▸ Servers, with a server on and then with it off ▸ Look again | **Passed 2026-12-14** (v0.5 dev), the test server and a MusicBee library listed in under 5 s. "None found" not seen on the player |
| 49.11 | Open folders down to an album, Back up again; open the folder of 3000 songs, Show more, Show the ones before | **Passed 2026-12-14.** Folders, Back, the 3000-song folder and both steps. Scrolling it made 40 frames over 50 ms in six flicks; none after the page kept its layout |
| 49.12 | Play a song; pause, go on, next, previous; let it end | **Passed 2026-12-14.** Recorded from the jack: 220 Hz for 20 s, then 275 Hz within the same second. The first run found 22 kHz streams playing at double speed (fixed, `radio_out.h`) |
| 49.13 | The same album's last song, and a song that is missing on the server | **Passed 2026-12-14**, the last song on v0.5 and the missing one on v0.4 (49.16; the same code in both) |
| 49.14 | While a server's song plays: pick a library song; then the radio; then FM | Half done, 2026-12-14: a library pick and a radio station each stopped it at once. Open: FM |
| 49.15 | Search this server ▸ a word from a title | **Passed 2026-12-14.** |
| 49.16 | v0.4: play a song that is missing on the server | **Passed 2026-12-14**: "The song could not be played", nothing playing. Before, it stayed as the song playing |

## 50 — 2026-11-15 — Sony's DSD converter settings (`dsd_conv_gain_mode`, `dsd_conv_filter_type`)

Test file `tools/mkdsf.c` (DSD64, tones 1–21 kHz at −24 dBFS each), converted output (native off
in the service only), volume 96, jack recorded on a PC (48 kHz, so the filter is seen up to 21 kHz).
Keys set with `cinder-probe --dsdnative KEY=VALUE`; each takes effect at the next track start.
Sony's own values read back gain 2, filter 1.

| # | Test | Result |
|---|---|---|
| 50.1 | gain 2, filter 1 (Sony's), three times | **Measured**: S32_LE 176400 (`pcm4p`); repeat runs agree within 0.07 dB at every tone |
| 50.2 | gain 1 | **+1.33 dB at every tone** (1–21 kHz, within 0.08 dB of each other): a plain level step |
| 50.3 | gain 0, or filter 0 | **Not a setting**: the service skips the converter and opens its native DSD output (`fmt 48`, DSD_U8) with `se_hp_dsd_native_enabled` at 0 — silence and a low thump (peak −15.8 dBFS at volume 96, above the music). Never offer 0 |
| 50.4 | filter 2, gain 3 | Not tried: the converter library asserts below 2 and 3 (an abort in the sound service) |

## 51 — 2026-11-15 — Kernel, start-up speed and battery

Sony's kernel rebuilt from its GPL source (`kernel/`). Test kernels are booted from RAM over the
bootloader's fastboot (`kernel/README.md`, Testing), which writes nothing: the next restart is
back on the kernel in flash. Headphones were in the jack for every measurement below. Start-up
times are from power-on.

| # | Test | Result |
|---|---|---|
| 51.1 | Patched kernel from RAM: Sony's modules, Cinder, 15 min of music on the jack | **Pass 11-15**, after `MTK_CM4_SUPPORT=yes` was added to the build: without it the low-power playback path did not open and Sony's hang checker restarted the player about 10 s into playback |
| 51.2 | `fast-boot` installed; two normal starts from flash | **Pass 11-15**: the first ran Sony's firmware checks and kept the stamp; the second skipped them. Sony's services 8.14 → 6.04 s, Cinder 10.08 → 7.90 s, all 28 services up |
| 51.3 | LZO kernel from RAM, against XZ | **Measured 11-15**: the kernel's first timer 1.30 s after the bootloader (two boots), XZ 2.70 s |
| 51.4 | Patch 0007 from RAM: the touch panel powers up beside the other drivers | **Pass 11-16**: userspace 2.57 s, was 2.88 s; the panel stays `event1`. The owner tapped and scrolled through Cinder on the kernel with 0008 too: touch fine |
| 51.5 | Sony's four `setprop` calls in `bootswitcher.sh`, sent in the background (a RAM ramdisk) | **Measured 11-15**: Sony's services a further 1.2 s sooner, properties correct. Ships only in a boot image |
| 51.6 | Flash the patched kernel to the boot partition (`bootimg`) | **Pass 11-16**. The bootloader refuses `fastboot flash boot` ("Security deny"), so p8 was written from the player with `dd` (kernel/README.md, Installing) and read back to the same checksum. Started from flash: all 28 services, Cinder, touch `event1`, music playing. The kernel starts 3.4 s after power-on. p8 backed up first; the bootloader untouched |
| 51.7 | Bluetooth headphones on and connected, music for ~10 min, screen off | Open. Measures the kernel's share of Bluetooth playback (BTIF interrupts against the encoder), on Sony's kernel then the patched one |
| 51.8 | Battery levers judged | **Measured 11-15**: Sony's logger `icx_syslog` 0 CPU and 0 bytes written in 2 min, 24 wakeups (leave it on); `DEBUG_PREEMPT` off made no measurable difference over 5 min of playback (leave it as Sony built it). Screen off, playing: 3.3% CPU, 97 timer wakeups/s, of which Cinder 3/s and Sony's MediaStoreService and WMPortService 30/s |
| 51.9 | Repeat 51.8's playback numbers with nothing in the jack | Open. The codec's state may differ with no headphones; compare against 51.8 |
| 51.10 | Wakeup sources, screen off, cable in (deep idle is blocked on the cable), interrupts per second over 120 s, same daily kernel from RAM for every run | **Measured 11-16**. Before: 87.4 playing, 45.6 paused. Sources: Sony's KeyService and LED threads (100 ms select timeouts, one process) 20/s, `khubd_poll` 9/s, PlayerService's 100 ms sleep 10/s (playing only, left alone: it is in the playback path), Cinder 3/s. The 12/s kworker is the CPU hotplug governor's deferrable timer: it runs only when something else woke the CPU |
| 51.11 | `preload` wrapper gives Sony's key/LED process 50 ms of timer slack (two boots, trial guard confirmed) | **Pass 11-16**: 87.4 → 72.0 playing, 45.6 → 36.9 paused. Audio played through it, no underruns. Open: hold a button on Sony's own screens (stock fallback) and check it still acts |
| 51.12 | Kernel patch 0008: `khubd_poll` looks once a second with nothing on the USB host port | **Pass 11-16** from RAM: 87.4 → 78.8 playing, 45.6 → 38.5 paused. With 51.11: **62.3 playing (−29%), 25.6 paused (−44%)**. Not tried: the owner has no USB DAC (with one attached, Sony's 100 ms check comes back unchanged) |
| 51.13 | Battery run off the cable with 51.11 + 51.12: screen off, music for an hour, battery voltage before and after, against the same hour on Sony's kernel and wrapper | Open. Needs the owner to unplug. The only measure of what the wakeups cost: deep idle is impossible on the cable |
| 51.14 | Dev crash reports: a restart, then a start after it | **Pass 11-16**: each start after a restart left a `cinder_reports/<time>-restart` folder (log, kernel log, restart reason, kernel messages). Not seen yet: a real freeze or crash |
| 51.15 | Wi-Fi ▸ Network ▸ Router's WPS button, then the router's button | **Pass 11-16** on the owner's router: joined (2.4 GHz, −76 dBm), the network saved (file 0600), then the clock set, 83 plays sent to ListenBrainz and the update check ran on the same connect. With no button pressed it waits 2 min, gives up and saves nothing |
| 51.16 | `cinderhome_clear` on the drive after a bad-boot revert | Open. The launcher's `rm -f` never removed the latch on this shell (11-16, the player stayed on stock); fixed and on the player, not yet tried. A revert by the boot guard (`cinder-guard.sh`, which puts Sony's Home app back) is not cleared this way |
| 51.17 | Playlist cover picker and editor Name/Cover rows | **Pass 11-17** on the owner's "piano": the page's rows have no ×; Cover ▸ an album ("Cover: Blue" toast, the editor row says Blue), a picture copied into `cinder_playlists` (listed with its thumbnail after the next playlist reload, shown on the page and, after a fix the same day, on the Playlists grid tile), Automatic again; EDIT ▸ Name renamed the playlist in the page, the tab and the `.m3u8` |
| 51.18 | Tapping the playing song again | **Pass 11-17**: "New York City Serenade" played from its album, then tapped in the "piano" playlist: "This is the current song" appeared, playback carried on (0:58 and counting, no new play in the log), and "Play the rest of the playlist next" put the other two songs right after it in Up Next |
| 51.19 | `kernel` option: install, remove, install | Pass 11-16 over adb with `cinder-kernel.sh` (the installer's own call): install → boots Cinder's kernel (built 2025-01-01 stamp); a second install writes nothing; remove → partition md5 = Sony's dump, boots Sony's 2019 kernel; install again → boots. bootcount 0 every time.. **Installer path Pass 11-17**: the installer's `--update` (dev, the owner's options plus `kernel`) staged and run by Sony's updater (`nvpflag fup`): the install log says "kernel: Cinder's kernel is already in place", the partition md5 is unchanged (6a3346d7…), it boots Cinder's kernel, bootcount 0, `components:` ends `kernel=1` |
| 51.20 | Wi-Fi sync with the screen dark | **Pass 11-17**: Share the drive on, screen off 5 min: pings answered, two 50 MB uploads at 1.9 MB/s, `wlan_early_suspend` never called; a Flint sync over the address after the empty-song fix left 0 empty files and a clean plan. Still open: a full library sync over Wi-Fi with the screen dark the whole time |
| 51.21 | Early first frame (renderer up at onPostInitialize) | **Pass 11-17**, four boots: first frame 0.83–1.08 s after start (was 1.37–1.45), audio ready 2.99–3.55 s (was 4.18), bad-boot counter cleared every boot, the queue and settings restored, `/data/cinder/cinder_settings.conf` mirror written and identical. Still open: a boot where `/contents` is unreadable reads the mirror (log line "settings from") |
| 51.22 | Fonts parsed in the background (renderer ready without them) | **Pass 11-17**, three boots: renderer open 51 ms after init (was 707 ms of fonts + display), first frame 0.37–0.49 s after init, 0.52–0.88 s after start; text, title weights and the mono clock drawn correctly; bad-boot counter cleared each boot |
| 51.23 | Wi-Fi with a server on sleeps after 10 min dark and unused | **Pass 11-17**: Share the drive + phone remote on, screen dark at 123 s: "servers unused 10 min" at 723 s, Wi-Fi off, early suspend at 729 s; Power at 733 s brought Wi-Fi back and the share served again at 748 s. Still open: a phone with the remote page open keeps it awake past 10 min |
| 51.24 | AVRCP watcher: volume keeps working after the player redials the headphones (`preload`) | **Open; 2 owner rounds 11-18 linked with AVRCP up, so the watcher had nothing to do (no failing case seen yet).** Built 11-18 (`cinder-btwatch.c`, loaded as `BtCommonService.2.so`; "watching for A2DP without AVRCP" logged on the owner's player). Headphones on, music playing; then off for 30 s and on again, five times, pressing volume after each. Pass: volume moves the headphones every time, no "Reconnecting headphones to restore volume" toast; `cinderhome.log` has `bt-vol: 15 s after connecting AvSrc=5 Avrcp=2` per link, and any line in `/tmp/cinder_btwatch.log` (mirrored as `btwatch:` from the next build) shows AVRCP asked for and the next check reading 2 |
| 51.25 | Settings changed live over adb (`tools/devset.sh`, dev build) | **Pass 11-18**: `devset.sh accent=3` turned the accent blue within a second (log: "dev: settings re-read from the file"), `devset.sh restore` put it back |
| 51.26 | Held volume button on Bluetooth moves one step per tick | **Pass 11-18** (dev build, owner's headphones, LDAC, held over adb): down 1.5 s went 25 → 1, up 1.6 s went 4 → 36, 4 units a tick, stopping at the release, no jump back. Before the fix a held up ran the bar ahead and snapped back to 38 (plan Phase 0, Open) |
| 51.27 | Cinder's own sound-service track (Phase 3 spike, `cinder-probe --sstrack` / `--sstflac FILE`) | **Pass 11-18.** Jack: 440 Hz and a Rumours FLAC through `hw:0,4` (decoded by Cinder at 22× real time), a 32-bit FLAC as `S32_LE`, clean deletes. Bluetooth (owner listening, LDAC): the track went to the headphones by itself, and a +10 dB bass EQ set live was heard on it. Trap: a probe that dies holding its track silences music until a reboot |
| 51.28 | Cinder's own FLAC engine (`own_engine` in `cinder_advanced.conf`) | **Partly passed 11-18 (night).** A 512-song all-FLAC queue went to the engine (track open 44.1 kHz 16-bit, `hw:0,4` advancing at the right rate); play, pause (PCM stops), resume, seek by tap, the restored resume position, repeat one, next, previous (history within 3 s, restart after), and an automatic song change with the PCM never stopping and Now Playing following (title, length, position). 11-19: the end of the queue frees the track and repeat-all restarts it through the engine; crossfade (`crossfade=4`) starts the fade 4.0 s before the end and the new song is heard 0.6 s later (timestamped trace). 11-24 (devctl, album 242, 5 songs): album skip past the last album leaves the song playing (as Next on the last song); previous album goes to song 1, and on song 1 restarts it; the end of the queue closes the track (no PCM left running); repeat album now laps the last song into song 1 gaplessly (it replayed the last song before the 11-24 engine fix). Not driven: album skip between two albums (needs Up Next by taps), a 32-bit FLAC through the engine (none in the library), the handover to another format (the library is all FLAC) **Timed 12-25** on v0.5, wired, screen on, from the press to the first sound (middle and worst, ms). Sony's player: next 1276 / 1313, previous 969 / 1063, seek 884 / 1026. Cinder's: next 722 / 1079, previous 518 / 1027, seek 849 / 1027, play after pause 370 to 630. Processor with the screen off: 189 ms a second against 158 and 216 in two readings of Sony's, so no clear saving. |
| 51.29 | Cinder's own library index (`touch /tmp/cinder_index.scan`, dev build) | **Pass 11-19.** 4,914 tracks and 441 albums, identical to MTPDB, ids carried over; first scan 43 s, unchanged rescan 3.3 s; 22 tag differences, all repeated-ARTIST or trailing-space cases (the index keeps the main artist). Open: add, remove and rename over USB; a reboot mid-scan |
| 51.30 | Album grid scrolling (night) and cover loading | **Pass 11-19.** Drag frames 43 ms → 13–16 ms at night; mid-fling every tile shows its cover (the 48 px thumbnail until the 96 px one loads). Owner to confirm by feel |
| 51.31 | Bluetooth core from outside Sony's stack (`btspike [s]`, `cinder-home/tools/btspike.c`; Sony's Bluetooth OFF) | **Passed 11-19.** `/dev/stpbt` opened (WMT powered the core), the five power-on commands, reset, inquiry mode and inquiry all returned status 0; closing powered the core off. With the owner's headphones in pairing mode, `btspike 15` listed them at −58 dBm (GO, exit 0) |
| 51.32 | Bluetooth through Linux's own stack (load `compat.ko`, `bluetooth.ko`, `hci_vhci.ko` from `wifi/out/bt`; `CINDER_BT_ALT=1 btbridge -w 60 &` then `btpair ADDR 5`; headphones in pairing mode) | **Passed 11-19** except the ear: hci0 up, paired in 1.2 s, endpoints SBC/AAC/LDAC, AAC configured, 5 s tone sent (215 frames, none lost). Open: the owner confirms the tone was heard |
| 51.33 | First key press after a full sleep (paused, off the cable, untouched 40 s, so the player suspends to RAM): press Play once | **Pass 11-19** (owner, first press): log `woken by a side key`, then `replayed as Play` 1.0 s later. The driver drops the press that wakes the player (`get_md_adc_val(ADIN1) failed` in dmesg); Cinder replays it as Play when `eint_sta` shows the key line woke it. Owner: "took a second or two"; the grace was then cut 0.6 → 0.15 s (re-check by feel) |
| 51.34 | Same as 51.33 with Next and Prev | Open (owner unsure they worked first time). Expected now: the press starts playback of the current song instead of skipping, because which key woke the player cannot be read. Owner decides whether that is acceptable |
| 51.35 | A key pressed in the second after Cinder lets the player suspend (pause, unplug, wait ~25 s, press Play when the log shows `releasing the wakelock`) | Open. 11-19: Play 1.3 s into suspend entry started playback, the kernel suspended under it, audio looped and only a forced restart got out. Now the key takes the wakelock back first (`a key during suspend entry`), and no suspend starts within 10 s of a key. Pass = plays normally, no hang |
| 51.36 | Album page + button, artist page + button (with and without music playing) | **Pass 11-23** (devctl): album + while paused → toast "Album added to Up Next", Up Next 22 → 73 MIN (the album's 51), the paused song unchanged; artist + while playing → toast, the song played on (22 s → 32 s) |
| 51.37 | 3.5 mm volume: hold speed and how soon the sound follows | Open. Measured 11-19: the mixer moves 14–50 ms after a press (screen on or off), in that test. Owner: holding was slow (350 ms before the ramp, then 1 step per 120 ms for 1.5 s). 11-22: 250 ms, single steps for 1 s, full sweep 4.6 s (was 5.6). 11-22 capture rig: the sound follows the mixer within 50–100 ms (single writes 106→70→106: each step settles inside one 50 ms window), and the mixer follows the key (2 s hold, polled on the player: steps from 0.2 s after the press, none after release). Those runs did not record the HOLD switch position. At volume ~100, one step is ~0.33 dB and the first second moves only ~3 dB. See 51.37a for a separate report. |
| 51.37a | Delayed volume response in a pocket with the screen off and physical HOLD on | **Open, reported 12-18.** During playback, press and hold Volume Up or Down. The change in loudness often becomes audible only after release. Owner confirmed the 3.5 mm jack on 12-20. Build unconfirmed. Dev logs now group input age, press, repeat, requested level and mixer completion by press number. Use tools/daylog.py to compare first write and release. The logging build is on the player since 12-20: with the screen on and HOLD off, one press each way reached the mixer 16–20 ms after the key. **Measured 12-21 from the owner's pocket:** with HOLD on and the screen dark, every press reached the mixer within 53 ms of the key and kept stepping while held (level 20–31, one step per 120 ms). One release was wrong: its last queued step landed 545 ms after the key came up. Fixed 12-21 (the release writes it at once), not on the player yet. Audible response is still to check. With a low starting volume and headphones off ears or a capture rig, test both directions on battery. Compare HOLD on and off with the screen dark, then repeat with the screen on. Record physical press and release, first and last mixer changes and audible response. Check that the level changes promptly during the press and stops changing on release. |
| 51.38 | Side key from full sleep (cable out): Play within ~0.2 s | **Pass 11-22** (owner: "the resume works"). 11-22: the resume was seen up to 1 s late and the replay up to 1 s after that; now 100 ms polls for 5 s after the wakelock goes, and the dark poll stops at the replay deadline. Owner: pause, unplug, wait for `releasing the wakelock`, press Play: sound should follow at once |
| 51.39 | Play from a dark screen, codec asleep, jack | 11-22 Pass (measured, `devctl.sh latency`): 1.41 s → 1.06 s press to stream; codec awake 0.49 s. The rest is the driver's 0.79 s wake |
| 51.40 | Screen wake does not freeze the UI | 11-22 Pass (dev stall log): 0.75 s + 1.2 s → 36 ms of housekeeping; codec wakes in the background |
| 51.41 | USB session on a Mac: Eject returns to Cinder; big library reload does not freeze (#57) | Open. 11-22: reload in the background (2.9 s, 4,900 songs, no stall until the swap-in, ~1 s); eject = every LUN emptied for 3 ticks. Needs a Mac (reporter) or Windows "Eject" |
| 51.42 | Hold a folder in Folders → Add to playlist adds its whole tree (#56) | **Pass 11-23** (devctl): hold one folder, tick two → "3 selected" + ADD → New playlist named "3 folders" → 39 songs (12 + 12 + 15) in folder order. Found: the band says "Name it, then add this track" and the header caption is cut (fixed after) |
| 51.43 | Glue in a playlist: editor tap glues/unglues, bracket shows; Shuffle keeps glued songs together and in order; Up Next shuffle too | **Pass 11-23** (devctl, queue.conf read after each step): three songs glued in the editor (bracket in the editor and on the playlist page, two `#CINDER-GLUE` lines in the file); three playlist Shuffles put the run at 34–36, 7–9, 6–8, in order; transport shuffle on → still together, off → back to 1–3 |
| 51.44 | Internet radio, Wi-Fi off or lost mid-stream (#59): silence, no repeating second | **Pass 11-22** (owner, by ear: Wi-Fi off mid-station). 11-22 device, from the log: `wlan0` taken down under Radio Paradise → read-ahead drained, `radio: nothing from the network — silence until it returns`, the stream ended 24 s later; Wi-Fi off from Settings → `radio: stopped` at once, the library's song back on Now Playing. 11-22: while starved the output gets 50 ms of silence per 50 ms with nothing from the network (log `radio: nothing from the network — silence until it returns`); Wi-Fi off ends the stream first (`Wi-Fi is off`). Owner: play a station, turn Wi-Fi off; then walk out of range with it on |
| 51.46 | Phase 4 (a): the sound service's A2DP stream reaches Cinder's own socket | **Pass 11-22** (devctl, owner's headphones connected): `/tmp/cinder_a2dp_target` + `cinder-probe --a2dp-listen` got the type-1 frame (44.1 kHz, 2 ch) and 17 s of processed PCM at the A2DP rate; removing the file put the next Play back on Sony's transmitter. Next: our own A2DP source behind it (4a) |
| 51.47 | Phase 4a: Cinder's own Bluetooth stack plays the sound service's stream (`cinder-home/tools/btsource_run.sh start ADDR`, headphones on; `stop` after) | **Pass 11-22** (devctl, CMF Buds Pro 2): linked with Sony's saved key (pairing off), AAC 131 kb/s, 0 frames lost over several runs, suspended on pause; the buds read our service directory (SDP), opened remote control (AVRCP), reported absolute volume 64/127; the player's volume keys stepped it 64 → 72 → 64 (accepted); `stop` gave the buds back to Sony's stack. Open (owner): the buds' own play/pause/skip buttons (log `headphones pressed`), listening for dropouts and Sony's effects (an EQ change should be audible), the headphones' return after the case |
| 51.48 | Bluetooth with the screen dark: the 1040 MHz cap now applies (was jack only) | Open. The 11-10 runs measured LDAC at 24% of a core with the clock at 1040 already. Owner: an album on LDAC (Best) with the screen off; listen for dropouts. Log: `cpu: screen dark -> max 1040 MHz` |
| 51.49 | What still wakes the player, per thread (`tools/wakeups.sh 120`, screen off and quiet, playing then paused) | **Read 11-23** (paused, screen off, cable in, display quiet after 30 s, 120 s): 94 interrupts/s. Top: `rcu_preempt` 20.6/s, `kworker/0:1` 17.0, WMPortService two threads 12.2 + 8.6 (KeyService and LED selects, already slackened 11-16), adbd ~19 (the cable), cinder-home 2.4. **MediaStoreService does not appear**, so its 5 ms select loop is not an idle cost; measure once more while playing before chasing it |
| 51.50 | Where Cinder's start goes before its first frame (read `cinderhome.log` after a normal boot: process start → `cb:onPostInitialize`, where drawing now begins) | **Read 11-23.** Process start → `cb:onPostInitialize` 0.06 s → renderer open 0.21 s → settings and palettes loaded 0.41 s → first frame 0.74 s (that first pass took 304 ms) → `onActivate` 1.93 s. Cinder draws 1.2 s before Sony's framework is ready, so "paint a plain frame earlier" has only the 0.4 s of settings and the first raster left to win; not worth a decision now |
| 51.51 | Album length, Up Next time left, artist photos: open an album (length after the track count), Up Next (`N MIN LEFT`, counts down), then copy a square `<Artist>.jpg` into `cinder_artists` on the drive, unplug, and look at the Artists tab within a minute | **Pass 11-23** (devctl): Midnight Marauders reads "1993 · 14 TRACKS · 51 MIN"; Up Next "22 MIN" (5:16 left + 16:58 after); a photo in `cinder_artists/` → `artist photos: 1 loaded` after a reload, drawn square on the Artists tab. Found: it sat 9 px right of the cover column (fixed after) |
| 51.52 | Library styles: in Nocturne and Terminal (Display ▸ Style), fling the Songs and Albums lists with `devctl.sh stalls` running, and compare with Cinder | **Pass 11-23** (devctl, 8 flings each of Songs and Albums per style, music playing): raster per drag frame Cinder 6.5–14.4 ms, Nocturne 10.3–11.9, Terminal 7.9–13.5; peaks 32–67 ms in all three, Cinder included. Found: Terminal cuts the Library title to "Libra…" |
| 51.53 | Scroll copy, page 0 only while a list moves: fling Songs and Albums with `devctl.sh stalls` running and read the `scroll timing` lines (copy was ~5 ms over 3 pages; expect ~1.7 ms over 1). Then stop, wait 2 s, lock and unlock, and reboot once: no frozen older UI behind the live one, no boot animation on top | **Pass 11-23** (owner by eye: no stale frame after a fling; log: `1 pages` while moving) |
| 51.54 | `long_ring` (Advanced): headphone playback with the 2 MB low-power ring. `touch /contents/cinder_long_ring`, restart, play; then pause/resume, skip, seek, and change an EQ band with the screen on | **Pass 11-24 after a fix** (jack rig, flag set by hand): ring 524288 frames (11.9 s), `starts at 22050 frames`, songs start as before. Found: every pause skipped ~12 s (resumed at 23.5 s after the ear stopped at 10.8) and Now Playing then ran 12 s behind — Sony's player resumes from its decode point; Sony's own 1 s ring loses ~0.8 s the same way. Fixed (`cinder_audio_pause` seeks back to the reported position): resume within 0.5 s of the ear, Now Playing matches at the next pause, seek while playing jumps at once. Battery A/B 11-24 (off the cable, screen off, jack, `tools/ring_ab_device.sh`): deep idle entries 91/min → 3.2/min with the long ring, but context switches (~260/s) and CPU busy (~20 %) unchanged, and the battery difference is inside the noise (voltage_now updates only every ~30 min; 40-min halves are too short). **No measured gain; it stays as an opt-in.** Open question: why fewer deep idle entries do not mean less CPU work (dpidle block counters per reason, next time) |
| 51.55 | Test kernel `UNDERVOLT_MV=1090 LP_RING_MB=8` booted from RAM with `long_ring` on: ring ~2 M frames, 30 min of playback off the cable | Open. 11-24 run on the 4 MB ring (the 8 MB allocation halved at boot): void, playback stopped after 2 min (paused, headphones out), no fault; rerun. 1090 mV alone: **Pass 11-23** (15 min md5 stress at 1040 MHz, 2,058 identical sums; ~17 min screen-off jack playback, no kernel error beyond the usual 55) |
| 51.56 | `LDO_VCAMD` and `LDO_VCAM_AF` off while playing (`echo 0 > /sys/devices/platform/mt-pmic/LDO_VCAMD_STATUS`, then `…VCAM_AF…`), owner holding the player: sound, keys, touch, NFC, FM, charging LED, then `echo 1` | Open. No driver but the absent camera's uses them (`analysis/RE_lowest_power_wired.md` §3) |
| 51.57 | AirPlay song titles: play from an iPhone (Music app, a song with a cover) to the player over AirPlay, then skip a song on the phone | **Pass 11-24** (owner, iPhone: title, artist and cover; the skip was not recorded separately). Host-tested (`tools/airplay_meta_selftest.cpp`, `live.rs` tests). Pass = Now Playing shows the phone's title, artist and cover within a few seconds and follows the skip; stopping AirPlay brings back the library song |
| 51.58 | AirPlay 2 to the jack, its own output: play a song from an iPhone, pause and play on the phone, then turn the phone's Wi-Fi off and on mid-song and play again; finally press Play on the player | **Pass 11-24** (owner: works; installed 09:56, receiver log 0 "busy"). 11-23: connected but silent, the receiver's first connection was cancelled inside an ALSA probe and left `hw:0,4` open, so every later open was busy; fixed in `wifi/airplay/tinysvcmdns-airplay2.patch` (`audio_alsa.c`). Pass = sound every time, `grep -c 'is busy' /tmp/cinder_airplay.log` = 0, Play on the player ends AirPlay and the library plays |
| 51.59 | Own Bluetooth stack, each codec (Phase 4b): `CINDER_BT_CODEC=ldac cinder-home/tools/btsource_run.sh start ADDR`, then `aac`, then `sbc` (`stop` between); play a song each time, then LDAC again from the next room | Open. Host and qemu tested (`tools/test_bt_enc.sh`). Pass = `btsource` logs `streaming: LDAC` / `AAC` / `SBC` and the headphones' app (or their voice prompt) names the same codec; clean sound in all three; no drops at LDAC in the next room (if there are, the adaptive rate is next) |
| 51.60 | Kernel HCI driver (Phase 4c): bootcount 0 and the cable escape armed; Sony's Bluetooth off through Cinder; `insmod compat.ko`, `bluetooth.ko`, `hci_stp.ko alt=1` (from `wifi/out/bt/`, after `wifi/build-bluetooth.sh`); `hciconfig hci0 up` or btspike's up + inquiry; then down, `rmmod hci_stp`, Sony's Bluetooth on again | Open. Built, never loaded. Pass = hci0 up with the alt address, an inquiry finds the headphones, `dmesg` has no `hci_stp:` errors, and Sony's stack connects normally afterwards. A panic here reboots the player: run it with the owner holding it |
| 51.61 | `long_ring` at song ends, on the jack rig: a queue with a song shorter than the ring (under 12 s, or 24 s on a 4 MB-ring kernel) between two normal ones; then pause in the last 10 s of a normal song, and pause inside the short song; play to the end of the queue | Open. The ring is a FIFO, so the audio itself should run on gaplessly. Sony's player moves its "current song" when it DECODES the next one (the sequence callback is 1.24 s ahead of the ear on Sony's 1 s ring), so with a 12–24 s ring: does Now Playing / the scrobble change before the song is heard; does a pause there resume in the right song (the pause seek-back uses Sony's position); does the queue's last song play to its end or get cut by up to the ring length? |
| 51.62 | `long_ring`: skip to the next or previous song while playing on the jack, several times, then with the normal 1 s ring for comparison | Open. **Owner 11-25: bad skipping (audio breaks up) when skipping a track with the long ring on.** `long_ring` switched off on the owner's player 11-25 (`long_ring=0` in `cinder_advanced.conf`) until fixed. Suspect: a skip flushes or refills a 12 s ring (a 2 MB DMA buffer) where Sony's player expects 1 s; record a skip on the rig and look for gaps or repeats |
| 51.63 | Visualiser CPU cost: play on the jack with Now Playing showing, screen on; `top -m 5 -d 5` for 1 min with each kind (a band style, a PCM style, visualiser off) | Open. Never measured (Sony's analyzer alone is 7.9 % of a core). Decides whether v0.5 moves the visualiser to its own overlay layer (`docs/PLAN_v0.5.md`, step D3) |
| 51.64 | v0.5 first run (`docs/PLAN_v0.5.md` P2): `tools/cinder-install.sh --v5 --keep-escape`. Now Playing at Big: play/pause, next and previous (buttons, side keys, swipe), tap the title (this song's actions, Close), Places in the toolbar (Back closes it). `tools/devctl.sh shot` next to `out/v5/cinder-np-big.png`; `tools/devctl.sh stalls` while a song plays. Then `tools/cinder-install.sh --rollback --keep-escape` | **Run 1 11-25: black screen.** v0.5 drew (fb0 page 0 read back: Now Playing, toolbar, "Nothing playing") but `cinder_get_brightness()` was a stub answering 0, and the shell set the backlight to 0. Fixed: `cinder-app5/src/settings.rs` answers the getters the shell applies (brightness, BT on, volume, BT volume, balance, screen-off, auto-off, codec, mono) from the v0.4 settings file, never 0. Found too: `--rollback` reinstalled the current binary (fixed); v0.4 put back with a normal install. Settings and advanced files byte-identical before/after. **Run 2 11-25: pass for what v0.5 has.** Screen lit (backlight 255) and Now Playing drawn as the board; the screen-off timeout works; the real library built in the app (4,944 tracks, `build_library` 929 ms) with no stall over 53 ms (the shell's loop pass at the boot-animation stop) (**corrected 11-30: wrong.** The log of that boot has a 1,248 ms loop stall while the library builds); Play reaches the shell (`carry_out: play/pause`); Places opens from the toolbar. Not testable yet: playback, title tap, clock and battery (queue restore and the position report are not in v0.5 yet: "resume — nothing saved"). Rolled back to v0.4; settings, advanced and queue byte-identical; bootcount 0, escape armed. Rerun once the queue is in v0.5. **Run 3 11-30 (Library, devctl): pass.** Library opened from the toolbar with the real library (A–Z, chips, return bar); a tapped song played (`carry_out: play selected track`, `SetTrackSequence OK`, PCM RUNNING), its row marked and the return bar showing it with Pause. Covers are placeholders (no thumbnails in v0.5 yet). Owner: "a bit small": Big is to be drawn at v0.4's 130 % (it was about 105 %), Huge at 150 %. **Found: Power never woke the screen** (v0.5 answered Power with nothing; the shell needs `CINDER_ACT_SLEEP`): fixed in `cinder-app5/src/ui.rs`, not yet on the player. **Found: `--rollback` after two `--v5` installs restored the first v0.5 build**: the second install had backed up v0.5 over v0.4; the swap script now keeps a v0.4 backup when the binary it replaces is v0.5. v0.4 put back with a normal install; settings, queue and resume byte-identical to the 11-30 backup **Run 4 11-30 (devctl, e6255e7): pass, with bugs found.** Big at 130 % on the panel (cover 480 × 420, 88 px rows); Power off, on, off again (backlight 255 ↔ 0); Sort sheet: choices and Z–A reorder; Most played matches `cinder_stats.tsv` (10, 8, 7, 7, 7); Filter: Hi-Res and Genre (110 genres, scrolls, a pick filters, an edge swipe returns to Filter); Albums and Artists sort; a tapped artist plays (PCM RUNNING). `hi-res tracks: 0` is the library (also on v0.4). Found and fixed in the tree, **not yet on the player**: the Play/Pause button stayed on Pause after a pause (the position report was a stub; it now also drives the times, the clock and the battery); the view picker wore the song sheet's "THIS SONG". Found, open: the boot library build blocks the shell's loop (2,186 ms; 1,248–1,823 ms on earlier v0.5 boots); the first CJK title cost one 1,393 ms pass (repeating it cost none, so the font load is the likely cause). Rolled back; queue, resume, settings, advanced, play counts and `cinder_bt.conf` byte-identical; bootcount 0, escape file present. **Run 5 11-30 (devctl): pass.** Pause shows Play and stops the PCM, Play resumes; times, seek bar, clock and battery move; the view picker is the radio sheet; Songs kept Z–A while Albums kept its own order. Boot library build on its own thread (v0.5 default; `no_async_library` stops it): no loop pass over ~300 ms while it builds (was 2,186 ms; the ~245 ms passes in a dev log there are the paced wait), first frame to touch 2.77 s (run 4: 2.86 s), build 1,785 ms (1,982 ms inline), one boot of each; playback after it works. Two earlier tries the same evening were slower to touch (4.26 s: full-rate frames and boot-animation kills starved the build; 3.21 s: housekeeping ran before touch opened) and are fixed. Not tried: Bluetooth with the radio on at boot, a boot with the cable out, a cold battery boot. Rolled back; seven files byte-identical; bootcount 0, escape file present |
| 51.65 | D1 queued flip: `touch /contents/cinder_fb_queue`, restart Cinder, wait 15 s, then scroll a long list and play/pause for a minute. Log: `cinder: fb queued flip ON`. **The screen may flicker or freeze**: `rm /contents/cinder_fb_queue` and restart puts the old flip back | Open. Expect scroll frames limited by the raster (~8 ms) instead of the flip (~14.5 ms): `devctl.sh` scroll timing. Watch for tearing (a frame half old, half new), a frozen image, and the boot animation coming back |
| 51.66 | Scrobble names (v0.4 dev build): play to the listen mark (half the song or 4 min) one song credited "A, B" whose album artist is A, one "A feat. B", one with two ARTIST values, and one band with "&" or "," in its name; then `tail -4 /contents/.scrobbler.log` | Open. Pass = artist A with the title ending "(feat. B)" for the first three (no second "(feat. …)" where the title has one already), and the band's name whole with its title unchanged |
| 51.67 | v0.5 Up Next and playlists (`docs/PLAN_v0.5.md` P3), on a backed-up player: play an album; from a song's … sheet Play next one song and Add to Up Next another; both reach the player within a second without a break in the sound (`housekeeping`/queue lines in the log, no reopen). Drag a row by its handle and by a hold; take one out by its cross and by a swipe; Mix; Clear (two taps): the playing song finishes and stops. ▷ straight after Play next plays that song; ◁ twice walks back through what was heard. Shuffle on and off puts the album's order back; repeat album laps. Like a song and rate it: `cinder_liked.conf` and `cinder_stats.tsv` change by that row only. Make a playlist, add, reorder, delete: the `.m3u8` in `/contents/cinder_playlists`. Roll back to v0.4: its Up Next, likes, ratings and playlists read the same files. | **Run 1 12-01 (devctl, v0.5 on 94c0738 plus fixes): most of it passes.** Pass: v0.4's queue, song and place come back; boot volume 14 and the volume keys (each step saved); Play next, Add to Up Next, drag by the handle, cross, swipe and Mix, all "edit in place" with the sound running; Clear asks; next and previous; Like adds and Unlike removes one row of `cinder_liked.conf`; Add to playlist writes the list. **Found and fixed:** every skip restarted the song (the CUE stub answered 0); an alarm was armed for midnight (the alarm stub answered 0; the RTC alarm is clear again); the first play after a start began at 0:00 (shared shell, v0.4 too: fixed, verified on both); long titles never slid; a place of another song was saved after a queue restore. Rolled back by a normal v0.4 install: settings, queue, place, likes, loved, advanced and Bluetooth files byte-identical, bootcount 0, escape kept. Back up `/contents*/MUSIC/*.m3u8` too before playlist tests: Add to playlist lists those files. **Run 2 12-01: the rest passes** (hold-drag; shuffle on and off; ▷ past the end; repeat album; rating; playlist make, add, reorder, delete; Clear's second tap; the owner's playlist files byte-identical). Found and fixed: ▷ on the last song went to the song the service was opened at (v0.4 too, 51.71); an edit emptied other lists with relative paths; the card's playlists were missing (now re-read when the card mounts: 14 lists, seen on screen). |
| 51.68 | v0.5 Now Playing sizes and the Shelf (`docs/PLAN_v0.5.md`), on a backed-up player, after `tools/cinder-install.sh --v5 --keep-escape`: Now Playing at Big and Huge, with Look ▸ Cover at By size, Crop and Whole; play an album, go to its third song, seek to about a minute, then play another album; swipe up from the bottom edge; Carry on; Up Next ▸ Clear, then Carry on; pin an album and a moment, open both; Edit, take one off; restart Cinder and swipe up again | **Pass 12-01** (devctl): Now Playing at Big and Huge with By size, Crop and Whole; set aside and Carry on at the right second, the swap, Clear then Carry on, pins, a pinned moment, Edit, a restart. Found and fixed: the first start left with rc 42 after 22 s (a lock taken twice), only some of v0.4's pins were read, Done moved while editing. The message itself was not caught on a screenshot (tests cover it). Loop passes of 50–78 ms come 3–8 times in 10 s with the screen on and music playing, with or without a sheet; drawing is 6–12 ms of it. Left: the Size sheet does not grow at Huge. |
| 51.69 | Update command lost to a USB reset (#62): Sony's `UsbDeviceConnectionMonitor` waits 200 ms after a status change and acts on the last one only. (a) Linux, player in USB storage with the current build's package staged: `scsitool … do_fw_upgrade` with a USB reset straight after (under 200 ms); (b) the same with the reset 2 s later. (c) Update from the Mac installer, with and without a microSD card. (d) #62's black screen | Open. Expected: (a) stays on, no restart; (b) runs the updater; (c) runs the updater, the page says Confirmed. (a)/(b) need root on the PC, (c) a Mac (reporter). (d) not diagnosed: needs the player's `cinderhome.log` and `.1` from that start |
| 51.70 | v0.5 themes (`docs/PLAN_v0.5.md` T1), with one good and one broken theme in `/contents/cinder_themes` and one broken palette: Look ▸ Theme, Colours and Theme at night; Keep, Go back, nothing for 15 s, a restart mid-trial, Power ▸ Use Cinder's theme; Night by the clock | **Pass 12-01** (by hand and devctl). Go back and Keep right for four themes; alone it went back after 15,008 ms; the broken theme listed with both reasons, also in `verdicts.tsv`; the broken palette listed, gone after it was deleted; Accent hidden for Paper; a restart mid-trial started in Cinder's theme; Power's row took a kept theme off; a Night theme kept beside the day's. A frame after a theme change: loop pass 60–65 ms, as without one. Covers dim and small in Night |
| 51.71 | ▷ on the last song (v0.4): play an album's third song from the album page, skip to its last song, then ▷ once more with repeat off and on | **Pass 12-01** (devctl, repeat off): song 16 of 16, then song 1, opened from song 3. Repeat on not run |
| 51.72 | Bluetooth idle wake (v0.4): Bluetooth on with nothing connected until the idle switch-off, then wake the screen; read `stall:` lines | **Pass 12-01** (10 dark minutes, Power): no loop pass over 50 ms, one housekeeping of 63 ms. The first build still froze 771 ms, in the NFC reader's Open, now on its own thread (reader opened 0.7 s later, Start accepted). At that wake the radio took 1.47 s against a 0.9 s limit and the connect was refused; the limit is now 3 s (switched on by hand: connect accepted at 0.48 s). Not run: a tag tap after the change; a connect at an idle wake with headphones near |
| 51.73 | No scan before an update: copy `NW_WM_FW.UPG` onto the player in USB storage, eject, and read `cinderhome.log` before anything else. Again with music only | Open. Expected: the first logs that the scan was skipped, the second scans. Take the file off again if no update is wanted |
| 51.74 | v0.5 prototype answers (`docs/PLAN_v0.5.md`): Now Playing at Big with the whole 480 px cover, and Look ▸ Cover ▸ Crop; Night with "Next songs at night" on (tap opens Up Next); Songs: tap and drag the A–Z rail, a date sort shows the scroll bar; Places ▸ Settings ▸ Back shows Places, also by the left-edge swipe | **Partly passed 12-02** (devctl, library of 5,002 songs): whole cover at Big; the rail's M jumped to "M" (The Cure), a drag to the foot ended on Y; Places ▸ Settings, then the left-edge swipe, showed Places again. Not run: Crop, Night with next songs (would change settings), the scroll bar on a date sort |
| 51.75 | Audiobook speed: `PlayController::SetPlaySpeed(PlaySpeed)` (num, denom; Sony's log prints both) at 3/4 and 3/2 on a spoken track, then `ResetPlaySpeed`; does pitch stay (DPC), does gapless survive | Open. Probe only, no UI yet |
| 51.76 | USB-DAC meters on the headphone jack: with a computer playing to the player in USB-DAC mode, open the gadget capture (`ldac_find_capture`) as a second reader after the host streams; does Sony's jack playback skip or stop | Open. Bluetooth out needs no test: the bridge already holds the samples |
| 51.77 | Bluetooth receiver stalls with an iPhone on AAC (issue #64): receiver mode on, codec preference Auto, iPhone connected and playing for an hour with the screen off. Does the audio start to loop and then stop, and does the log (Fix a problem ▸ Save a report) show `rx: sink` lines with play status still 5 while nothing is heard? Repeat with the preference set to LDAC or SBC (no AAC offered): does it still stall. When it stalls, record whether leaving and re-entering receiver mode, or pausing and playing on the phone, brings the sound back without a restart | Open. Cinder reads only the sink's connection and play state once a second (`rx_poll_ipc`), so a stalled stream that still reports 'streaming' is not noticed. The answer decides whether a stall watchdog (restart the session with `rx_reconfigure_codec` after N seconds of no audio) is worth building, and on which signal |
| 51.78 | v0.5 Library layouts: tap the square beside Search; Albums at Grid 2, 3 and 5 across, Songs Compact, Artists Grid 1; scroll a long grid fast and watch the covers fill (cached ones at once, sharp ones over 96 px after); restart and check each view kept its layout; Settings ▸ Library ▸ Edge bar at Scroll bar and Off | **Pass 12-02** (devctl, 453 albums): v0.4's `lib_views=list,grid,list,grid` read on first start; Compact, Grid 1, 2, 3, 5 all drawn with real covers within 0.4 s of opening, sharp (decoded) covers at Grid 2 and 1 within a second, none blank after a fast A–Z drag at Grid 5; saved as `v5_layout=compact,grid5,grid1,grid2` and kept over a reboot; Edge bar Scroll bar and Off work and Off was kept; Huge shows Shuffle as its icon. Note: picking a view closes the Show sheet (no Done needed) |
| 51.79 | v0.5 dev commands and a theme's size keys: `tools/devctl.sh cmd 'find <word>'` lists matching albums as `id name — artist (n songs)`; `cmd 'album <id> 2'` starts that album at its second song; `cmd state` shows `playing=1` and its title. Then a test theme folder with `size.now_playing.big.title_px = 36`: on trial, Now Playing's title is larger and the controls have not moved | Half done, 2026-12-02. `find`, `album 9 2` (The Low End Theory from song 2, `playing=1`) and `state` pass. `state` showed the file name as the title and no artist: with `own_index` on, the Library dropped every SD-card song (141 of 5069), now fixed in `cinder_db::index::tracks`. Look ▸ Top bar on: clock, badge and battery above Library, Albums and an album page, the header below them. Still to do: the test theme on trial, and an album page's More by row (`devctl` has no swipe) |
| 51.80 | v0.5 Look ▸ Theme ▸ Adjust: Look lists Brightness, Theme, Colours, Day or night, Theme at night, Top bar and the night times; Accent is under Colours. Tap Cinder's tile again: Adjust opens. Cover ▸ Crop: Now Playing's cover fills the width. Turn the volume: the minimal readout. Switch to Big Art: its own Crop, full readout; back to Cinder: Crop kept. Reboot: still Crop. A player that had v0.4's Track number on shows it on in Adjust | **Pass 12-03** (devctl, v0.5 dev then rolled back to v0.4): Look shows the seven rows; Cinder's tile tapped again opened Adjust; Crop saved as `v5_adj.cinder.np.cover=1` and filled the width, kept over a reboot; the minimal readout drew as a 3 px bar; Big Art on trial drew its own Crop and the full readout; v0.4's switches were all off, so the carry-over only marked itself done. Not checked: a player with v0.4's Track number on (`tests.rs` covers it). Note: a long title on the cropped layout scrolls and is cut at the left edge while it does |
| 51.81 | v0.5 Look ▸ Theme ▸ Adjust draws: turn on Track number, Cover tint and Lyrics line. Now Playing shows "n / total" between the times, its background (status bar included) takes the cover's colour and no other screen does, and on a song with synced lyrics the line being sung sits across the cover's foot and moves on with the song. Night with the small cover: the line sits above the next songs. A song without synced lyrics shows no band | **Pass 12-03** (devctl, v0.5 dev then rolled back to v0.4): the three switches saved as `v5_adj.cinder.np.*=1`; "6 / 27" and "2 / 14" drew between the times; the background went from (13,12,11) to (30,20,14) on Now Playing, status bar included, and Up Next stayed (13,12,11); on Electric Relaxation (.lrc) the line moved on with the song; at Night the line sat under the small cover. Found: a "♬" intro line drew as a box (no font has it); such lines now draw no band (`np5` test), not re-checked on the player |
| 51.82 | v0.5 slots on the other screens (`docs/PLAN_v0.5.md` T4, 12-06), on a backed-up player after `tools/cinder-install.sh --v5 --keep-escape`, with a theme in `/contents/cinder_themes` holding the `zz-slots` lines of `player/cinder-host/src/v5.rs`. At Big: the lock shows the date above a large clock, a small cover with the title beside it, the hint at the foot; the return bar sits under the Library header and a tap on it (not Play) opens Now Playing, Play pauses; song rows have no cover, the album after the artist, an accent bar on the playing song; Places shows nine tiles in three columns and the list under them scrolls if needed, Close still closes. At Huge: the lock is a cover band with no clock; rows have the cover on the right and no •••. Hold a song row in Songs, an album and search: its actions open. On Up Next, hold a row and let go without moving: its actions open; hold and move: it moves, nothing opens | — |
| 51.83 | v0.5 dev session 2 (built 12-07 → 12-08), on a backed-up player after `tools/cinder-install.sh --v5 --keep-escape`, cable escape re-armed. Settings tree: the root lists Size, Look, Sound, Playback, Library, Controls, Power, Clock and alarm, System, in that order; every row opens its page and Back returns to the row. At Big and Huge no row text clips. Send: a screenshot of the root at Huge | **Pass** 12-24, Big and Huge: the order as written, with Moods after Library; every page opened, Back returned, no row cut. |
| 51.84 | v0.5 System ▸ Language: pick 简体中文, then English. Expect the whole screen to change at once, no restart, no missing characters (boxes). The choice is v0.4's `language` key, so a v0.4 boot keeps it. Send: a screenshot in 简体中文, and the `language=` line | **PASS 12-25.** The whole screen changes at once both ways, no missing characters, `language=zh-CN` and back to `en`. Again 12-25 with the words as a file and every line translated: Settings, Sound, the equalizer and its presets, Library, Up Next, Places and Now Playing, no missing characters. Found and fixed: Up Next's "1 song" stayed in the old language until the queue changed |
| 51.85 | v0.5 System ▸ Storage: bars for the player and the SD card, then music by format. Expect the free space to match the computer's view of the drives within 1 %. Send: the screenshot and the computer's numbers | **Pass 12-24** (Huge): 3452 MB of 55.9 GB and 121.5 of 238.3 GB, as the player's own `df` says to 1 MB. One bar mixes MB and GB. |
| 51.86 | v0.5 System ▸ Reset settings (two taps). Copy `/contents/cinder_settings.conf` and `cinder_v5.conf` off the player first and put them back after. Expect the settings back to defaults; the library, what is playing and the Shelf kept. Send: the log lines from the reset | **Pass** 12-24: size, theme, night and sound back to defaults at once (log `settings reset — re-applying the whole chain`); the song, Up Next, the Shelf, FM stations, sound presets and volume kept. The Bluetooth icon showed for six seconds with the radio off, then corrected itself. |
| 51.87 | v0.5 Playback ▸ Shuffle at Albums, then Artists, then Spread; tap Shuffle on Songs each time. Expect Up Next grouped by album (whole albums in order), by artist, then spread (no two songs by one artist side by side). The key is v0.4's `shuffle_by`. Send: an Up Next screenshot for each | **Pass 12-24**, 5,155 songs each time, read from the saved queue: Songs mixed; Albums 463 whole albums, every track in order; Artists 279 artists, each in one run; Spread never two songs by one artist side by side. |
| 51.88 | v0.5 Controls ▸ Swipe up / Swipe down on Now Playing: try each choice (Shelf, Up Next, Library; Off, Places, Library). Expect each swipe to open what it names, and Off to do nothing. Send: which choice did something else, if any | **Pass 12-24** (Huge): up opens the Shelf and Up Next, down opens Places, each as chosen. Later the same day, Big: Library both ways, and Off does nothing. |
| 51.89 | v0.5 Library ▸ Database: the hero shows the song, album and artist counts, with Player and SD card bars. Rebuild (two taps): expect about two minutes for 5,000 songs and the counts back as before. Do not reboot or unplug while it runs (a cut rescan empties MTPDB). Send: the counts before and after, and the time it took | **Pass** 12-24: 113.7 s, and 5,155 songs, 463 albums and 279 artists before and after. Found and fixed: nothing said it was running (it says "Rebuilding…" now, seen on the player), and the bars counted audiobook chapters. |
| 51.90 | v0.5 Sound ▸ Even the volume at Tags, then Normaliser, then Off, on a loud and a quiet song. Expect Tags to level songs that carry ReplayGain tags, the Normaliser to level all of them, Off to do neither. Send: what you heard, and the `rg` lines from the log | **Part pass** 12-24: Tags put 0.43 of full scale on a tagged song (`mono-shim: … replaygain`), Off 1.0 again, live while it played. Open: by ear, and the Normaliser. |
| 51.91 | v0.5 Sound ▸ Line out on with headphones out of the jack and an amp in. Expect the level held (the volume keys do nothing); pulling the plug ends Line out and drops the level to 30 if it was higher; a reboot starts with it off. On Bluetooth it does nothing. Send: the log lines at the plug change. **Turn the amp down first** | Open |
| 51.92 | v0.5 Clock and alarm: Set the clock to a time two minutes ahead, then power off and on: the time kept. Set the alarm for three minutes ahead, screen off: expect the player to wake and play what was playing. Then put the clock back right. Send: the log from the wake | Open |
| 51.93 | v0.5 Controls ▸ toolbar tiles: tap a slot, pick a button; pick one already used and expect the two to swap. Now Playing's toolbar shows the new order at once and after a restart. Send: a Now Playing screenshot | **Pass 12-24** (Huge): button 3 given Library, already on button 1: the list says *Swaps with button 1*, the two swapped, and Now Playing showed it at once and after a restart. |
| 51.94 | v0.5 Visualiser: tap the cover (visualiser shows), swipe it (next style), hold it (the chooser); Look ▸ Visualiser options (Response, Bands, Level scale, Range, Frame rate) change it live. Then its cost: `top` for 30 s at Frame rate 20 and at 45, screen on, playing (51.63). Send: the two CPU figures and any style that drew wrong | **Pass** 12-24, wired: the tap, the swipe and the chooser; five styles drew right; bands, scale, range and peaks changed live. The app's share of a core with Bars: 35 % at 20 frames a second, 48 % at 30, 77 % at 45; 3 % on the cover. |
| 51.95 | v0.5 Library ▸ Delete music from the player on. Copy one test file onto the player first (never a library song). Song info ▸ Delete, two taps within 3 s. Expect the toast "Deleted …", the file gone from the drive, and the Library without it after about 20 s. Then on a read-only file: the toast says it could not be deleted. Send: the toasts and the `delete` log lines | **Pass** 12-24: "Deleted …" for two test songs, the files gone and the Library without them after the scan; a file that could not be deleted said so and stayed (log `0 deleted, 1 kept`). Found and fixed: the deleted song's menu came back; the final fix is covered by a test, not seen on the player. |
| 51.96 | v0.5 Wi-Fi: Places ▸ Wi-Fi, switch on, Networks, join a network with its password (the note under the title says what Done does). Expect the joined card with the network's name. Forget it (two taps): it leaves the list of known networks. Wi-Fi options ▸ Join at start, reboot: joined again without a tap. Send: screenshots of the joined card and the `wifi` log lines | Open |
| 51.97 | v0.5 parity look from 12-06 → 12-07 (G1–G9, P1–P8): album, artist and playlist pages (data lines, STATS, + Up Next), a smart playlist, history above Now Playing in Up Next, and tapping the playing song in an album (keeps playing; Undo in the toast puts the old Up Next back). Send: anything that looks unlike the canvas | **Part pass** 12-25: the album page, and tapping its playing song keeps it playing; "Playing next — 10 songs" with Undo, and Undo brought back the old 18 songs. Open: the artist and playlist pages against the canvas. |
| 51.98 | v0.5 W5 (12-08), after `tools/cinder-install.sh --v5 --keep-escape`: System ▸ Updates with Wi-Fi off (Check now says Join Wi-Fi first), Wi-Fi on (the check runs on joining when Check when Wi-Fi connects is on), Check now (Checking…, then the newest), the Ready state; Clock and alarm ▸ Set from the internet on join, Time zone to UTC+1 and back | **Pass 12-08 (devctl), with bugs found.** All of it as written; Ready seen through `/contents/cinder_update_reinstall` (deleted after; Install not pressed). Found: the zone is not saved (`/data/cinder/wifi/utc_offset` is root's; cinder-home cannot write it), a zone change drops the seconds, the Ready line said "v0.4.4" (fixed in the tree), the battery read 100 % in v0.5 and 85 % in v0.4 on the same cable. Rolled back; settings, likes, playlists, play counts and queue byte-identical; bootcount 0, escape re-armed |
| 51.99 | v0.5 W5 fixes (12-08), after `tools/cinder-install.sh --v5 --keep-escape`: Clock and alarm ▸ Time zone to UTC+1, compare the seconds with a PC, reboot, open Time zone again; System ▸ Updates in each state, one tap on Install; Library ▸ search (keyboard) | **Pass 12-08 (devctl, `devctl fbshot`).** UTC+1 moved the clock one hour with the seconds kept (player 16:59:46, PC 15:59:47 over adb); after a reboot the picker still read UTC+1; back to UTC matched the PC. Updates: outlined Check now and the facts (Installed, Channel Dev, Last checked); Wi-Fi on ran the check (Ready through `/contents/cinder_update_reinstall`, deleted after): "Cinder 0.4.4 is ready", "About 51 MB" from the release (the old constant said 35), orange Install; with Wi-Fi off as a guard, one tap showed "Tap again to install" and went back to Install by itself within 4 s; nothing staged. Search: keyboard with no return bar. Found and fixed after: a sync on joining left the kept zone in place (the zone is now kept with the file's value at the pick, and a changed file wins); not yet on the player. Battery read 86 % at boot and rose to 100 % on the cable as sysfs did (shell behaviour, both versions). Rolled back; 18 state files byte-identical (resume included); bootcount 0, escape in place |
| 51.45 | Now Playing follows a live source; Play/Pause controls it | Radio + FM **Pass 11-22** (devctl): ICY song/artist · station, gradient cover, time counting; Play pauses and resumes the stream with the library left paused; FM shows "89.1 MHz / FM radio", Play turns FM off, the library song comes back. Open: DLNA, AirPlay, receiver, USB DAC. Radio: station or ICY song and artist, paused state. Each of these should show on Now Playing and the mini-player, and the library song should come back after: DLNA "Play to this player", AirPlay (Play ends it), FM (frequency; Play turns FM off), Bluetooth receiver (phone and codec), USB DAC (format). Skips do nothing while live. Owner: AirPlay, receiver and USB DAC need a phone or PC |

**Decision for the owner.** Cinder's first frame waits 2.4–3.5 s for Sony's app framework
(`onActivate`). Drawing could start about 2.8 s sooner, but Cinder's settings are on `/contents`,
which may not be readable that early, so the first frame could show the default theme and volume
for a moment. Either find what Sony's library waits for, or paint a plain frame early and the real
interface once it can.

## 52 — 2026-12-04 — Survey this player (read-only)

| # | What | Do | Expect | If not |
|---|---|---|---|---|
| 52.1 | The survey leaves the player as it was | **Done 12-05 on the A55 (stock + Cinder)**: package pushed over adb, `nvpflag fup`; `/system/vendor/{sony,cinder}` hashes identical, Cinder booted, `cable_escape_off` kept. Walkman One still to do | Identical hashes | Any difference: stop. Send `cinder-survey.txt` and `exec.txt` |
| 52.2 | Windows: the page starts and collects | Run the installer as administrator, **Survey your player** > **Start the survey** | The player restarts by itself; the page saves `cinder-survey.zip` when the drive is back | Copy the page's Details |
| 52.3 | Nothing personal got through | Read `cinder-survey-summary.txt` in the zip; search the unzipped files for the serial and a MAC | None | Do not publish; report which file |
| 52.4 | The first other model: an NW-A36 on Walkman One (#68) | Their run; they attach the zip | A fit report; `cpu_hardware` settles MT8590 or MT8127 | An updater that drops the package (the key differs): the player boots as it was; send `cinder-survey.txt` |
| 52.5 | The installer refuses a player that is not A50-series (#68) | — | **Done 12-07 the new way**: the A36 survey showed `ro.model.number=NW-A30Series` (stock A50: `NW-A50Series`). `install_cinderhome.sh` reads it before any write: A50 or no value installs as before, A30 installs without the kernel and llusbdac, anything else stops (`cinder-home/tools/test_model.sh`, 6 cases). `cinder-kernel.sh` checks again before writing the boot partition (`test_kernel.sh`) | — |

## 53 — 2026-12-06 — GitHub fixes (#67, #69)

| # | What | Do | Expect | If not |
|---|---|---|---|---|
| 53.1 | A speaker stays chosen after the queue ends (#67) | Settings ▸ Wi-Fi ▸ Speakers, play a short album to a speaker until it ends; within 10 minutes, play another album from the Library; also once with the screen off for 5 minutes in between | The toast "Played to the end · songs you play in the next 10 minutes go to …"; the second album plays on the speaker; Wi-Fi still connected after 5 minutes dark | Log lines with `cast:` and `wifi:` |
| 53.2 | Sony's fonts read lazily (#69) | `cinder-probe --fontchain 0x65E5` from `/tmp` with `LD_LIBRARY_PATH=/system/vendor/sony/lib:/system/vendor/cinder/lib:/system/lib` | **Pass 12-06**: font id 17, VmRSS +5,588 kB (was +82 MB) | — |
| 53.3 | Korean next to Japanese on the player | A Korean-tagged song and a Japanese one in the library; open both in Songs, then Now Playing for each | Both names drawn, no boxes; no pause opening the first one | A photo, and the `stall:` lines of the log |
| 53.4 | Receiver: audio sticks then stops, restart needed (#64) | Cable OUT (on the cable it never happened in 25 min, 12-06). Receiver on, iPhone over AAC; let the screen go dark; when it sticks, plug the cable in BEFORE restarting and pull `logcat -d`, `cinderhome.log` | Plays on; tapping the status bar's left no longer ends it (fixed 12-06) | 12-06 run: not reproduced; the three "disconnects" were status-bar taps. hagodaemon ~5% CPU, clock ≥1040 MHz off the cable |

## 54 — 2026-12-07 — NW-A30 series on Walkman One (#68), tester rows

[An NW-A36 tester](https://github.com/superwilso/Cinder/discussions/68) reported 54.1–54.4
passed on Walkman One with v0.4.5-rc11, including FM recording and Wi-Fi. On v0.5, check
automatic Bluetooth reconnect, AirPlay artwork and LDAC continuity, and the complete WebDAV address.

For the NW-A36 owner, in this order, after a wbrt backup. Cinder's own A55 rows are 54.5 and 54.6.

| # | What | Do | Expect | If not |
|---|---|---|---|---|
| 54.1 | Install on the A36 | The pre-release installer, FM ticked, Wi-Fi not ticked | The install log (`cinder_home_install.log` on the drive) says `model: a30` and `fm: NW-A30 tuner fix installed`; Cinder starts | Send `cinder_home_install.log`; the player falls back to Walkman One by itself after failed starts |
| 54.2 | FM tuner registers | Headphones in (they are the aerial). `adb shell ls /proc/regmon/Si4708icx` and `dmesg \| grep -i -e a30fm -e si4708` | The folder exists; dmesg has `cinder_a30fm: 2-0010 holds mkl17z32vda4_fw` and no `-16` after it | Send the dmesg lines; FM keeps the slow audio scan, nothing else changes |
| 54.3 | FM works | Cinder ▸ FM: scan, then play a station; watch the signal meter | Scan takes seconds, the meter moves, a station plays | Note which part fails: no stations (chip or aerial), stations but no sound (audio path) |
| 54.4 | Wi-Fi, as a separate step | Install again with Wi-Fi ticked; Settings ▸ Wi-Fi, scan, join a network | Networks listed; connects | Send the log (Fix a problem ▸ Save a report) |
| 54.5 | A55 regression (Cinder) | `tools/cinder-install.sh --full --keep-escape`, re-arm the escape | Log says `model: a50`; FM meter, Wi-Fi and playback as before | **Pass 12-07** (dev build over adb, which does not run `install_cinderhome.sh`): its model-block run on the player by hand read `NW-A50Series` → `a50`; after the reboot cinder-home up, bootcount 0, escape back, the new cinder-fm loaded `radio_si4708icx` and opened both regmon nodes 0666, no `cinder_a30fm` installed. Not checked: a full `.UPG` install log |
| 54.6 | A55 refuses the FM fix (Cinder) | insmod `cinder_a30fm.ko` by hand | **Pass 12-07**: `No such device`; the 19 I2C devices, 2-0010 `Si4708icx`, regmon and dmesg unchanged | — |

## 55 — 2026-12-07 — Tapes and skins from Wampy's folders (#70)

| # | What | Do | Expect | If not |
|---|---|---|---|---|
| 55.1 | A Wampy-built tape and a Winamp skin show | On a player with Wampy's tapes in `wampy/skins/cassette/` (a `tape.pkm`, a reel as `atlas.pkm` + `atlas.txt`) and a `.wsz` in `wampy/skins/winamp/`: Display ▸ Style ▸ Cassette, play; tap Cassette again; then Winamp, tap it again | Log `tape <name> loaded from /contents/wampy/skins/cassette/tape/<name>, reel <reel>: 57 frame(s)` (Wampy's reels have 57); the tape fills the screen on its side and the reel turns; both lists show Wampy's names; the skin draws | The log lines with `tape`, `reel` and `Winamp skin`, and a photo |
| 55.2 | A .pkm test tape on the A55 (Cinder) | A test tape made on the PC (our own picture saved as `.pkm`) in `/contents/wampy/skins/cassette/tape/test/`, then the same steps | The log names the Wampy folder; the tape draws | **Pass 12-07** (dev build, devset + devctl): `tape test loaded from /contents/wampy/skins/cassette/tape/test, reel testreel: 4 frame(s)`; the tape drew on its side with the text where `config.txt` put it and an atlas frame at the reel's place. Test files removed, state `run-2026-12-07b` loaded |


## 56 — 2026-12-07 — The playing song picked up; a Wi-Fi speaker plays on

| # | What | Do | Expect | If not |
|---|---|---|---|---|
| 56.1 | Tap the playing song in another list | Play a playlist; open the playing song's album; tap that song; then tap Undo on the toast | No restart; toast "Playing next — N songs" with Undo; Undo puts the playlist back as Up Next, song still playing | **Pass 12-07** (owner, dev build): log `pick up? … code Some(8)` for playlist → album and album → playlist, edit in place each time, no restart |
| 56.2 | A Sonos plays on at a song's end | Settings ▸ Wi-Fi ▸ Speakers, play an album on a Sonos; screen off; let two songs end | The next song starts each time; no `cast: ended on <speaker> — <speaker> stopped` in the log | The log lines with `cast:` |
| 56.3 | A song queued during a cast | While casting, swipe a song onto Up Next (plays next) | It plays on the speaker after the song playing; the song playing does not skip or restart | The log lines with `cast:` |


## 57 — 2026-12-08 — USB storage and "When a cable is in" (v0.5)

| # | What | Do | Expect | If not |
|---|---|---|---|---|
| 57.1 | Ask (the default), v0.5 | Settings ▸ System ▸ Storage ▸ When a cable is in = Ask; plug into a computer | The sheet "A computer is connected" comes up once, music keeps playing. "Use as USB storage" shows the USB storage screen and the drives appear on the computer (same as Storage ▸ Use as USB storage); Disconnect, Back or unplugging gives them back. "Close" and "Charge only" close it and nothing else happens. Unplug and plug again: it asks again | The log line `usb-msc: PC host detected — asking`; no sheet and no line: `cinder_usb_cable_mode` is not 1 (`v5_usb_cable`) |
| 57.2 | Storage, v0.5 | Set it to Storage; plug in | The storage screen comes up at once and the drives appear, as v0.4 does | `usb-msc: PC host detected — auto-entering mass storage` |
| 57.3 | Charge only, v0.5 | Set it to Charge only; plug in | Nothing happens, music plays on. Storage ▸ Use as USB storage still hands the drives over | A sheet or the storage screen coming up: the setting did not reach the shell |
| 57.4 | v0.4 unchanged | On a v0.4 build, plug in a computer | The old TURN OFF screen and the drives at once, as before: no sheet, no setting | `usb-msc: PC host detected — asking` in a v0.4 log means `cinder_usb_cable_mode` is not 0 |

## 58 — 2026-12-08 — v0.4.5-rc12, before v0.4.5 goes stable

Install rc12 from its release (the real installer, not a dev build). 56.2 and 56.3 too, if a speaker is at hand.

| # | What | Do | Expect | If not |
|---|---|---|---|---|
| 58.1 | The drive address fits | Settings ▸ Size = the biggest; Wi-Fi on; Wi-Fi ▸ Options ▸ Share the drive on | The whole address shows under the row, with no "…" (`http://` may be left off) | A photo of the row |
| 58.2 | Radio with a wrong clock | Settings ▸ Clock: set the year to 2001 (any year before 2020); play an https internet radio station | It stops with "Set the clock first: secure stations need today's date". Set the clock back (or join Wi-Fi to sync), play again: it plays | The log lines with `radio` |
| 58.3 | Radio with the right clock | Play a station whose address is wrong or down | "The station did not answer", as before | The log lines with `radio` |

## 59 — 2026-12-08 — v0.5 W6: first start, Help, the build, the charging sign

A `CINDER_APP=5` dev build. Back up the settings first; afterwards put `v5_intro` back as it was.

| # | What | Do | Expect | If not |
|---|---|---|---|---|
| 59.1 | The first start | Remove `v5_intro` from the v0.5 settings; restart | The welcome page: the song count, Size, Theme, four gestures, Start. Start opens Now Playing. Restart again: it does not show | **Pass 12-08 (devctl).** First v0.5 start opened Welcome ("Your music, 5080 songs"), `v5_intro=1` saved at once; Start opened Now Playing; after `adb shell reboot` it did not show again |
| 59.2 | Help | Places ▸ Help; then First start | The six gestures; First start opens the welcome page | **Pass 12-08.** Places ▸ Help: the six gestures; First start opened Welcome; Back from Help reopened Places |
| 59.3 | The build | Settings ▸ System ▸ About | "Cinder 0.5.0-dev" over "Build" and the commit | **Pass 12-08.** "Cinder 0.5.0-dev / Build 7be7bdd+" (+ = tree had changes) |
| 59.4 | The charging sign | Cable in; then Battery care on at 90 %; then cable out | A bolt before the number that pulses once a second; steady when held; gone without the cable. Settings ▸ Power's first row says the same in words | **Half pass 12-08.** On the cable: the bolt pulses (bolt brightness 145 → 232 → 145 over 3 shots) and Power reads "93 %, charging". Open: steady when held, gone without the cable (the cable cannot be pulled remotely). Note: with Battery care on, sysfs still said `Charging` at 93 %, so "held" shows only once the charger reports `Not charging` |
| 59.5 | The zone file wins | Change the time zone file the way a sync does; restart | The file's zone shows, not the one picked on the player (the half of 51.99 not yet run) | **Failed, fixed, then passed 12-08.** v0.5 read `/data/cinder/wifi/utc_offset` directly, but that folder is root 0700 (it holds the Wi-Fi passwords) and cinder-home runs as `system`, so the file was never seen and a pick never gave way. Now the value comes from `cinder-wifi status` (`utc_offset=`) and is kept as `v5_zone_file`. Re-run: pick UTC+1 with the file at 0, file set to 7200, Wi-Fi on (internet clock off): Time zone read UTC+2, the clock did not move. All test changes undone |

## 60 — 2026-12-08 — v0.5 T5: the seven built-in themes

A `CINDER_APP=5` dev build. Back up the settings first; afterwards put `v5_theme`, `v5_theme_night`
and any `v5_adj.*` back as they were.

| # | What | Do | Expect | If not |
|---|---|---|---|---|
| 60.1 | The list | Settings ▸ Look ▸ Theme | Seven tiles: Cinder, Big Art, Ledger, Paper Soft, Nocturne, Terminal, Clock. Each one tried shows its trial bar; Keep holds it; a trial left alone goes back | **PASS 2026-12-08** (dev build): seven tiles; Big Art, Ledger, Terminal and Clock each tried; Keep held Big Art (`v5_theme=big-art`); Go back and a 15 s timeout both went back. After Go back, the old theme's top half stayed on screen for under 3 s before the new frame |
| 60.2 | Taps land where drawn | Each new theme's Now Playing: every control once | Ledger: `[SHUF] [LIKED] [RPT]` in their own row, the facts open the song's actions. Big Art: shuffle, like and repeat at the toolbar's right end. Clock: the small cover swaps to the visualiser | **PARTLY 2026-12-08**: Big Art's toolbar heart and Ledger's `[LIKED]` each lit on one tap and cleared on a second. Shuffle, repeat and Clock's cover not tapped on purpose (they change playback state) |
| 60.3 | Big Art's top | Big Art, a song with a light cover | The cover runs under the status bar; the clock and battery stay readable on its darkened top | **PASS 2026-12-08**: clock, FLAC badge and battery readable over a dark cover; a light cover not tried |
| 60.4 | Mono with a CJK title | Terminal, then Ledger; play a song with a Chinese or Japanese title | The title shows (no boxes); the first use may pause a moment while the font loads; no restart | Open: no CJK title in the queue. Terminal's upper-case title, `// NOW PLAYING [FLAC]`, cell rail and word transport all drew |
| 60.5 | Clock's date | Clock, at Big and Huge; then Language ▸ 中文 | The time and today's date where the cover was; the date in the player's language | **PASS (English) 2026-12-08**: time and "Tuesday 8 December" where the cover was, at Big. Huge and 中文 not tried |
| 60.6 | Night | Ledger and Clock at night | Their own layout stays (no small-cover swap); Adjust has no Cover or night rows for them | **PASS (layout) 2026-12-08**: at 22:00 Ledger and Clock kept their own layouts; Big Art's small cover sat below the status bar. Adjust not opened (its rows are host-tested) |

## 61 — 2026-12-09 — v0.5: FM radio and USB-DAC screens

A `CINDER_APP=5` dev build, installed with `--keep-escape`. Back up the settings first; `fm_khz` and
`fm_stations` are v0.4's own keys and change when you tune or scan. Wired headphones in for FM (their
cable is the aerial). Entering USB-DAC mode drops adb until it ends.

| # | What | Do | Expect | If not |
|---|---|---|---|---|
| 61.1 | FM opens and plays | Places ▸ FM radio; On | The frequency, STEREO or MONO, the signal segments and the dial's needle; sound in the headphones. Off greys the frequency and says OFF | Open |
| 61.2 | Tuning | Tap the dial; drag along it; −0.1 and +0.1; ◀ Seek and Seek ▶ | The needle follows the finger and the sound follows it; the steps stop at 87.5 and 108.0; a seek lands on the next station and the dial moves there | Open |
| 61.3 | Stations | Save station on two frequencies; Scan the band; tap a station; Remove station on one | Save adds the dial's station and the button turns to Remove; "Scanning… N %" and nothing else answers; the scan adds what it finds (more than six is fine) and keeps the saved ones; a tap tunes, the playing one filled; Remove takes it out. After a reboot the stations and the dial are kept | Open |
| 61.4 | No aerial | Unplug the headphones on the FM screen | The note about the headphone cable shows; plugging back in clears it | Open |
| 61.5 | BT out and record | With Bluetooth headphones: BT out. If recording is installed: Record, wait, Record again | FM plays on the Bluetooth headphones (BT out filled); "● Recording 0:12" counts, and a file is written | Open |
| 61.6 | USB-DAC ready | Places ▸ USB-DAC | "Ready", Output with Headphone jack chosen (Bluetooth when headphones are connected), Low latency only if llusbdac is installed, Start. Bluetooth with nothing connected opens Bluetooth | **Pass** 12-24: Ready, Headphone jack chosen, Low latency (the module is installed), Start; Bluetooth with nothing connected opened Bluetooth. |
| 61.7 | USB-DAC plays | Start; play from a computer; Stop | The rate line ("96 kHz, 24 bit" or what the computer sends), the path, the running time counting each second, drops with low latency; sound in the headphones or on Bluetooth. Low latency refuses a change while on. Stop returns to Ready and adb comes back. The level bars stay flat (no live levels yet) | Open |
| 61.8 | USB-DAC says what it plays | On the jack: Start, then play from a computer; change the rate on the computer; pause it. Again with Low latency on | "44.1 kHz, 24 bit" or what the computer is set to, within a second or two, on the page and on Now Playing; the new rate after the change; "Waiting for the computer" once the computer closes its output | Open |

## 62 — 2026-12-09 — v0.5: Folders and Audiobooks

A `CINDER_APP=5` dev build, installed with `--keep-escape`. Back up the settings,
`/contents/cinder_books.tsv` and `/contents/cinder_books_marks.tsv` first. The audiobook rows need the
Audiobooks component and at least two books (one folder each) under `LEARNING`.

| # | What | Do | Expect | If not |
|---|---|---|---|---|
| 62.1 | Folders | Library ▸ Show ▸ Folders; open a folder, then a folder in it; Back twice; Places ▸ Folders | With one storage the top shows its folders (no single root row); a folder's name in the header; subfolders first with "N songs", then its songs; Back goes up one level, then leaves. Places opens Folders at the top. With an SD card both roots are listed | Passed 12-09 (SD card in: both roots listed by path) |
| 62.2 | Folders plays | Tap the third song in a folder; swipe a song; Shuffle inside a folder | That folder plays from the tapped song in file order; the swipe adds one song to Up Next; Shuffle plays everything from that folder down. Sort is A–Z or Z–A only and reverses the folders, not the songs; Layout offers List and Compact | Passed 12-09 (shuffle on: the tapped song first, then the folder shuffled) |
| 62.3 | Folders off | Settings ▸ Library ▸ Folders off | Folders leaves Show and Places | Passed 12-09 after a fix: the Library stayed on Folders once it was off; it now falls back to Songs |
| 62.4 | The books | Places ▸ Audiobooks | Books by author (and series); "Not started, N chapters", "Chapter 3 of 12, 2 h left" or "Finished". Without the component, Places has no Audiobooks row and `LEARNING` files are songs | Open |
| 62.5 | Resume across a reboot | Open a book; Resume; listen a minute; pause; `adb shell reboot`; open it again | Resume starts at the saved chapter and second (no jump back to 0:00 first); after the reboot the place is the same, and v0.4 on the same player shows the same place | Open |
| 62.6 | Bookmarks | Bookmark while it plays; tap the mark; tap its × | "Bookmarked"; the mark lists as "Chapter · 12:40"; a tap plays from there; × removes it. The marks file holds the line until removed | Open |
| 62.7 | Sleep at chapter end | Book page ▸ Sleep at chapter end On; let the chapter end | Playback pauses at the chapter's end and the option is Off again. Music with the option on plays on | Open |
| 62.8 | Speed (test only) | No control yet: find whether PlayerService can play a book faster without a pitch shift | A note in the plan saying whether a Speed row can be built | Open |

## 63 — 2026-12-12 — Recovery after a crash: the guard re-arm and the crash streak

Host-tested only (`cinder-home/tools/test_guard.sh`, `crashstreak_selftest.cpp`). Needs the dev build with `--preload` on the player. Back up first; a failed boot lands on stock and `tools/flash.sh install` brings it back.

| # | What | Do | Expect | If not |
|---|---|---|---|---|
| 63.1 | One crash is survived | Wait for a real fatal exit (there is no test hook, and never `kill -11` cinder-home), then watch the next boot | `crash_streak` reads 1, `bootcount` stays 0, the next boot is Cinder | Open |
| 63.2 | A second crash latches | Repeat within 10 minutes | `crash_streak` reads 2, `bootcount` is 4, the next boot is stock | Open |
| 63.3 | Ten healthy minutes clear it | After a boot with `crash_streak` set, wait 10 minutes | The file is gone | Open |
| 63.4 | The guard brings Cinder back | `adb shell` as root: put Sony's `.appcfg.real` over the `.appcfg`, drop `/contents/cinderhome_clear` (or `tools/flash.sh --clear-latch`), reboot | `/db/cinder-guard/log` says "putting Cinder back", the boot comes up on Cinder, the clear file is gone (the launcher consumed it) | Open |
| 63.5 | The fault record names the thread | Next real fault | The log has `fault thread: <name> tid=…` and a `stack:` line before the backtrace | Open |

## 64 — 2026-12-13 — Receiver stall (#64), soft restart, respawn

| # | What | Do | Expect | If not |
|---|---|---|---|---|
| 64.1 | Receiver, screen off | Cable OUT, iPhone on AAC, receiver on, let the screen go dark, 30 min | Plays on; the log has no `early suspend` while `rx: sink` shows 5 | **12-13: no crash, no early suspend**, sink 5 from 191 s to 1425 s (about 20 min). Disconnects seen: Back tapped at 40 s (by design), sink 5→4→5 for 10 s at 81 s, Hold ended the mode at 170 s (fixed, 64.5) |
| 64.2 | Old behaviour, for comparison | Only if 64.1 stalls: check the log for `early suspend`; if there is none, try `Use Sony's receiver` (21.10) with the screen dark | Says whether Sony's receiver stalls on its own | Open: then reverse engineering (analysis/RE_bt_receiver.md) |
| 64.3 | Soft restart | `adb shell 'touch /tmp/cinder_fake_ipc_dead; chown system:system /tmp/cinder_fake_ipc_dead'` (dev) | Cinder restarts in ~5 s, same uptime, same song and position, plays on the first press | **Pass 12-13** (jack; Bluetooth not tried). Found the same evening: with a song PLAYING at the restart, Play then did nothing (Sony's log: `Cannot create multiple tracks that have same type`). Fixed by closing the player first, and passed again on v0.5: `Sony's player let go`, plays on from the same spot |
| 64.4 | Soft restart over Bluetooth | 64.3 with headphones connected and music playing | The link and playback come back | Open |
| 64.5 | Hold with the Receiver on | Receiver streaming; flip Hold on, then off | Keeps playing under the lock screen; comes back to the Receiver page | **Pass 12-13** (iPhone on AAC; Hold on for 1.3 s, the mode and the stream stayed, touch worked again after). A longer Hold with the screen dark is not logged yet |
| 64.6 | The second restart is the player's | Dev build, up more than 10 min, music on the jack: do 64.3 twice (the second once music plays again) | First: Cinder restarts. Second: the banner says AUDIO STOPPED — RESTARTING, the player restarts by itself and comes back to Cinder, paused where it was, `bootcount` 0 | **Pass 12-13** on v0.5: the player restarted by itself 4 s after the second one and came back to Cinder, paused at the same spot, `bootcount` 0. The banner was not caught in a picture |
| 64.7 | A cast that stops by itself (v0.4) | Cast an album, let the speaker reach its second song, then switch Wi-Fi off in Settings. Press ▶ | The title stays the speaker's song, and that song plays on the player from the speaker's place | Open on a speaker. Found in the owner's log 12-14 (Gimme Shelter played as "Live With Me"). **Pass 12-14** for the resume alone: a list restored at 0:30 of the song the player held at 2:02 played from 0:30 |
| 64.8 | FM or radio, then a song (v0.4) | FM on, pick a song; Wi-Fi radio on, pick a song | Each goes off and the song plays | **Pass 12-14** (devctl): `carry_out: FM off for a song`, `radio: the output is free`; the phone remote's page answered in the same run |

## 65 — 2026-12-13 — v0.5: the rest of Sound, Presets, and Soundscapes

Needs v0.5 on the player, with the installer's volume curve and "Mono and soundscapes over music" options.

| # | What | Do | Expect | If not |
|---|---|---|---|---|
| 65.1 | The equalizer on the jack | Sound ▸ Equalizers ▸ DAC EQ, switch on, drag Bass to the top and let go | Clearly more bass once the finger lifts; the log has `dac eq: applied` | Open |
| 65.2 | It follows the output | Set the ten bands to Rock, connect Bluetooth headphones, then disconnect | Bluetooth has Rock; the jack has the DAC EQ again, each within a second or two | Open |
| 65.3 | Volume curve | Equalizers ▸ Volume curve ▸ Smooth, then Mine, drag 60, then Sony | Each is heard at volume 60; Sony puts Sony's back; Mine returns as it was left | Open |
| 65.4 | Headphone EQ and Crossfeed | Copy an AutoEQ profile to `cinder_eq`, pick it; More effects ▸ Crossfeed on | Both are heard; both are still on after a restart | Open |
| 65.5 | Soundscapes | Places ▸ Soundscapes: tap Rain while paused, then play a song, move both levels, tap Rain again | Rain on its own, then under the music at its own level, then off; the line under the tiles says which | Open |
| 65.6 | Noise cancelling | Needs Sony's NC earphones | The row appears with the plug and goes with it; each mode is heard | Open |
| 65.8 | Now Playing says what is heard | Pause a song, turn FM on, open Now Playing; next, back; lock; then pick a song. Again with USB-DAC | The frequency, then the saved stations; the same on the lock screen and return bar; the pick turns FM off and shows the song. USB-DAC shows From the PC and its rate | Open |
| 65.9 | Presets | Sound ▸ Presets: save the sound as Train, change the equalizer, save it as Home, tap Train, then Home. Rename one, delete the other (two taps) | Each tap is heard within a second; the names are still there after a restart | Open |
| 65.10 | An album's own sound | With Home loaded, play an album, tap Train and switch on Remember for this album. Play another album, then the first one again | The other album has Home again; the first brings Train, with a message | Open |
| 65.11 | Compare | Copy A to B, switch to B, change the equalizer, then A and B a few times while a song plays | Only that change is heard, with no gap in the song; pressing it changes nothing else | Open |
| 65.12 | Fine volume | Bluetooth headphones on: Bluetooth ▸ Sound quality ▸ Fine volume ▸ 2 dB, then press Volume up slowly | Steps between the headphones' own; the number on screen has the half decibels; no jump in loudness at a full step | Open |
| 65.13 | Text sizes | Look at Songs, Now Playing and Settings at Big, then Settings ▸ Size ▸ Huge, at arm's length and with Chinese or Japanese titles | Big reads as well as Sony's own player and Huge is clearly larger; no text is cut off or touches its neighbour | **Part pass 12-24, v0.5**: 20 pages at Huge by day and 5 by night in the shared theme, no word cut or touching another. Every page in English and Chinese at both sizes: a test on the computer (`no_words_overlap_in_any_language`), which found the Playlists count over Shuffle (fixed). Open: by eye at arm's length. |
| 65.14 | Bars that hide | In Songs scroll down, stop half way, scroll up, flick to the end and back to the top; then use the A–Z bar, and tap a ••• once it has gone. The same on a long album and in Settings | Both bars follow the finger without stutter, never stay half hidden, and are there at the top and the end; a letter lands on its first song; the A–Z bar fades in and out smoothly; taps hit the row you see | Partly 12-13 (adb swipes in Songs): both bars hide going down and come back going up, the A–Z bar shows only around the scroll. Open: how it feels under a finger, the ends, albums, Settings |
| 65.15 | Link icon and Quick panel | With Bluetooth on and nothing connected, connect the headphones; turn Wi-Fi off, then on; start a pairing search and leave the page. Then pull down the Quick panel, tap the word Bluetooth, and go back; the same for Wi-Fi; then tap each switch | The icon beside the battery is faint when on, bright once linked, and goes when both are off; its ring turns while searching and connecting and stops after; each name opens its page without switching anything, each switch switches without leaving the panel | Partly 12-13: Wi-Fi's name opens its page and switches nothing; the icon is faint with its ring while joining, bright once joined, gone when off. Open: Bluetooth |
| 65.16 | Now Playing's bar and buttons | Play a song at Big, then at Huge; press previous and next a few times | The clock, codec, link icon and battery are whole and easy to read in the shorter bar; the buttons are larger and easy to hit | Open |
| 65.17 | Internet radio | Wi-Fi ▸ Internet radio: play a saved station, press next and back, then ▶. Find a station for "jazz", play one, Save another. Open Now Playing and the lock screen | It plays within a few seconds; next and back step through the saved ones; the station and what it plays show everywhere; the saved one is in `cinder_radio.txt` | Passed on the player 12-14: sound in 2 s, next, pause, the stream's title on Now Playing, the jazz search. Open: Save, the lock screen, and how it sounds |
| 65.18 | Speakers | With a song playing, Wi-Fi ▸ Speakers ▸ Play here. Skip, pause, drag the bar, press the volume buttons, like a song, let two songs pass | The player goes quiet and the speaker plays on from the same place; Now Playing follows it (codec badge reads CAST); both songs are in `.scrobbler.log` | Partly, 12-14: the search found a Sonos One. Open: playing on it |
| 65.19 | Picks and edits during a cast | Start an album from the Library; add a song with Play next; then Play on this player | The album starts on the speaker; the added song comes next; the player carries on from the speaker's place | Open |
| 65.20 | A speaker that goes away | Switch the speaker off during a cast, then press ▶ | A message says why it ended; ▶ plays the song here from that place | Open |
| 65.21 | Receiver with a phone | Bluetooth on, then Bluetooth ▸ Receiver, switch on. Choose "Walkman" on an iPhone, then on an Android phone, and play | The page asks to pair with the same number as the phone; then it says who is connected and in which codec; the sound comes from the jack | Partly, 12-14: it waits, stays on when the page is left, stops FM, and a song picked in Songs ends it and plays. Open: with a phone |
| 65.22 | The title leads back | Play FM, USB-DAC, Internet radio, a media server's song and the receiver in turn; tap the title on Now Playing | Each opens its own screen; the server's song opens its folder | Partly, 12-14: FM and the receiver. Open: the other three |
| 65.23 | The player's own thread (development builds, v0.4 and v0.5) | Skip ten times fast; pick a song while it skips; pause straight after a pick; drag the bar straight after Play; then use USB storage with a song open; then an evening's normal use | The screen never stands still; what plays is what was asked last; USB storage opens. `tools/devctl.sh stalls` has nothing over about 200 ms at a pick or skip. If music stops answering: put an empty `cinder_no_player_thread` on the drive and restart | Partly, 12-14: all but USB storage and normal use, on both (v0.4 at most 208 ms, v0.5 about 120 ms; before: 966–1027 ms). **12-16** overnight use found a 621 ms loop on Next, including 573 ms in the interval around `viz_analyzer_tick()`. Afternoon comparison in 70.3. A 229 ms loop without the visualiser exceeds the target. USB storage and an evening on the revised build still open. |
| 65.7 | Back to v0.4 | Install v0.4 again | The same presets, album sounds, A and B, DAC EQ, curve, crossfeed and soundscape settings | Open |

## 66 — 2026-12-15 — v0.5 T6–T8: theme fonts and a theme's own files

Needs a v0.5 development build and the theme folders from the themes site (or made by hand) in `cinder_themes`.

| # | What | Do | Expect | If not |
|---|---|---|---|---|
| 66.1 | The four fonts | Copy four themes, one each with `type.font = serif`, `slab`, `narrow`, `clear`. Pick each in Settings ▸ Look ▸ Theme; open Now Playing, Songs, an album and the lock, at Big and Huge | Every text in that font, nothing cut or overlapping; the clock and numbers keep the mono face | **PASS 2026-12-15** (Now Playing, Songs, an album, Settings; all four at Big, Clear and Own Font also at Huge): nothing cut or overlapping, clock and times mono. Lock not run: it needs the Hold switch, which is never injected over adb (host pictures cover it) |
| 66.2 | Memory with a theme font | `adb shell touch /tmp/cinder_mem.report`, then the `mem (asked)` line in the log, before and after picking a font theme | About 2 MB more, not more than 3 | **FAILED 2026-12-15**: fresh start on Framed (no theme font) 55.9 MB RSS; Test serif picked and kept, Now Playing at Huge: 59.7 MB (+3.8 MB, heap in use +3.4 MB). The three weights each parse on first use and stay; switching through five font themes reached 77.7 MB |
| 66.3 | A cover frame | A theme with `picture.frame = frame.png`; play a song with a cover, then one without; open Night | The frame sits on the cover's edge, dimmed at night; scrolling and skipping feel no slower | **PARTLY 2026-12-15**: the frame sits on the cover's edge at Huge, and on the small cover at night, dimmed. A song without a cover and skipping not tried (they change playback) |
| 66.4 | A theme's own font | A theme with `type.font.file = Own.ttf`; pick it | All the sans text in that font; a missing or broken file makes the theme refused with a reason in Look ▸ Theme | **PASS 2026-12-15**: all sans text in the file's face (one weight, so titles are not bold); Missing font: "Gone.ttf: No such file or directory (os error 2)"; Broken font: "Bad.ttf is not a font Cinder can read". Both ✗ tiles, reason on tap |
| 66.5 | A background is refused | A theme with `picture.background = x.png` | Look ▸ Theme lists it as refused: "not supported by this version of Cinder yet" | **PASS 2026-12-15**: ✗ tile; a tap names lines 3 and 4 with that reason. `verdicts.tsv` in the folder agrees |
| 66.6 | Back to v0.4 | Install v0.4 again with those folders still there | v0.4 starts as before; it does not read themes | **PASS 2026-12-15**: v0.4 dev started, no theme lines in the log; settings, queue, resume point and Shelf put back as before, test folders removed |

## 67 — 2026-12-15 — v0.5 themes round 2: any part gone, new keys, 12 shared themes

Needs a v0.5 development build and the 12 folders from cinder-themes `themes/` copied to `cinder_themes`. Back up settings and the queue first; nothing goes to speakers.

| # | What | Do | Expect | If not |
|---|---|---|---|---|
| 67.1 | The 12 themes | Pick each in Settings ▸ Look ▸ Theme; open Now Playing, Songs and the lock, at Big and Huge, by day and at night | Each as on its page on the themes site; none refused | **PASS 2026-12-15** (Huge, by day, on trial): all 12 drawn as on the site, `verdicts.tsv` says ok for each (23 warnings, all Bare's deleted parts). Two-Tone's split cut through the artist at Huge: moved to 352 the same day. Big and Night not run on the player (host pictures cover them); lock not run (Hold switch). Re-run 2026-12-15 (afternoon): Magazine by night now uses the big cover (`np.night_cover = big`), whole title shown; Two-Tone's moved split seen by day at Huge, all text on the navy half. Lock still not run (Hold switch) |
| 67.2 | Font memory, again (66.2) | `adb shell touch /tmp/cinder_mem.report` and read the `mem (asked)` line: on Cinder's theme, then Magazine (three fonts), then Cinder's theme again | Magazine about 1 MB over Cinder's theme, not more than 3; back on Cinder's theme it falls back | **PASS 2026-12-15**: Cinder's theme 55.6 MB RSS (in use 28.8); Magazine 57.4 (+1.7, was +3.8 for one font in 66.2); back on Cinder's theme after trying all 12, in use 29.0 (+0.2: freed) but RSS 58.0, the allocator keeping freed pages (a `malloc_trim` after a theme change would hand them back). Re-run 2026-12-15 with `malloc_trim` a second after a theme change: Cinder's theme 56.2 MB RSS (in use 28.8); after trying eleven themes and back, **52.9 MB** RSS (in use 29.2): **PASS**, the pages go back |
| 67.3 | Frame and sticker speed | On Vinyl, Stickers and Poster: skip ten songs, scroll Songs, open and close Now Playing | No slower than on Cinder's theme; the round cover, label and stickers right on every song | **PARTLY 2026-12-15**: Vinyl's round cover and label, Stickers' two stickers and Poster's title right on the song shown; skipping and scrolling not run (they change playback). **PASS 2026-12-15 (afternoon)**: ten skips each on Vinyl, Stickers and Poster, cover, label, stickers and title right on the last song; Songs scrolled on Vinyl; Now Playing opened from the mini player. Seen: pausing within a second of a skip leaves the old song's times shown until the next Play |
| 67.4 | Fades and two colours | Dusk, Neon and Two-Tone, by day and at night | Smooth fade, no bands; Two-Tone's text readable on both halves; night is dark | **PARTLY 2026-12-15**: Dusk, Neon and Two-Tone by day: smooth fades, Two-Tone readable on both halves after the split fix; night not run on the player. **PASS 2026-12-15 (afternoon)**: Dusk, Neon, Two-Tone and Magazine tried by night (Theme at night page): dark, readable; Neon's long title scrolls |
| 67.5 | Bare: no toolbar, no skip | Pick Bare, play | The play key, Next and Prev keys and Hold Power all work; the pull-down still opens; Hold Power ▸ Use Cinder's theme leads back | **PASS 2026-12-15**: Bare picked; Prev key restarts the song and Next reaches the app (`carry_out: next`); the pull-down opens the quick panel (no Settings in it, so Hold Power stays the way out, as the warning says). Hold Power not pressed. Re-run 2026-12-15: ▷ while paused straight after a start did nothing on every theme and in v0.4 (the list waits for the first ▶); fixed, ▷ now starts the next song, seen in v0.4 and v0.5 |
| 67.6 | Pixel's own buttons | Pick Pixel; play, pause, skip, shuffle, repeat | Its pixel pictures on every button, each where a tap works | **PARTLY 2026-12-15**: Pixel's six pictures drawn on its buttons; taps not tried. **PASS 2026-12-15 (afternoon)**: play, pause, next, prev, shuffle and repeat tapped; each did what it shows; shuffle and repeat put back to off |
| 67.7 | Sidebar's column | Pick Sidebar; tap prev, play, next | Each tap does what it shows | **PARTLY 2026-12-15**: Sidebar's column (prev, play, next) drawn; taps not tried. **PASS 2026-12-15 (afternoon)**: play, pause, next and prev in the column each did what it shows |
| 67.8 | Back to v0.4 | Install v0.4 dev again with the folders still there | v0.4 starts as before; settings, queue and Shelf as before; remove the test folders | **PASS 2026-12-15**: v0.4 dev back; settings, queue, resume point and Shelf identical to the backups, `cinder_v5.conf` put back, test folders removed. Again 2026-12-15 (afternoon): v0.4 dev back, `cinder_v5.conf` put back, queue restored with `devctl queue restore`, all six files identical to the backups, test folder removed |
| 67.9 | Receipt and toolbar changes | Start with the theme toolbar, a multi-song queue and a different theme. Try Receipt, inspect Now Playing immediately, then Go back. Repeat with a personal toolbar. | Receipt offers Places, Library, Up Next and Sound in that order and shows the queue position. Go back restores the previous toolbar. A personal toolbar wins on both screens. Check for overlap at Big, Crop and Huge. | Open. Host checked the gallery and switching toolbars on 12-15 |
| 67.10 | Hearts and long names | By day and night try Bare and Poster at their defaults, then with Whole at Big and Huge. Play a long title and album on Sidebar and Terminal. Wait at least 4 s. | Bare hides the heart at Big Whole and Huge. Poster shows it in Crop and Huge, hides it at Big Whole. Check the visible hearts work and undo the change. Sidebar shortens long text clear of the controls. Terminal scrolls long titles after a pause. Record readability and any overlap. | Open. Host pictures only on 12-15 |

## 68 — 2026-12-15 — v0.5 sessions A2–A4: saving, skipping, lyrics, Bluetooth

Needs a v0.5 development build. Back up settings, the queue, resume, Shelf and `cinder_v5.conf` first; play only to headphones.

| # | What | Do | Expect | If not |
|---|---|---|---|---|
| 68.1 | A restart keeps everything | Install v0.5 dev over v0.4 with a queue paused mid-song | The same song and place come back, paused; the queue, resume, Shelf and both settings files are byte-identical to before (nothing rewritten that did not change) | **PASS 2026-12-15**: She's Got Balls at 2:51, paused; all six files identical. |
| 68.2 | Pause just after a skip | Playing: `devctl.sh cmd next pause` (no gap), then Next and pause 0.4 s apart | Now Playing shows the new song with its own time and length | **PASS 2026-12-15**: High Voltage 0:01 / −4:12 and It's a Long Way to the Top 0:00 at its own 5:01. |
| 68.3 | Rapid skips | Playing: five Nexts in a row, then pause | Lands five songs on, with that song's length; no stall | **PASS 2026-12-15**: track 1 → track 6 (Can I Sit Next to You Girl, −4:11); housekeeping stalls 4–10 ms only. |
| 68.4 | Tap a lyric to seek | A song with a timed `.lrc`: title ▸ Lyrics, tap a line ahead, then one behind | The song jumps to exactly that line's time, both ways | **PASS 2026-12-15**: 86 140 ms and 77 250 ms, the two lines' timestamps exactly. Lyrics open from the song's actions (the cover chip is off since 12-02). |
| 68.5 | Bluetooth on, buds reconnect | Bluetooth switched on with the buds open; tap their row | Connected, volume follows the buds | **PASS, slow 2026-12-15**: CMF Buds Pro 2 connected ~55 s after the switch; Sony's side said "connecting" for 30 s with no link, then the retry got through. AVRCP volume worked. Worth a look in A4. |
| 68.6 | `devctl queue restore` on v0.5 | Restore a saved queue while another song is loaded. Repeat on the same song with a different saved time | Before ▶, Now Playing shows the saved song and time. ▶ resumes there | **FAIL 2026-12-15 (dev tool only)**. Now Playing kept the previous song until ▶. The first fix updated the title but a paused service kept reporting 0:26 from the old song. **PASS 2026-12-15** after rejecting the stale sample in both the queue and UI. Restored a different song at 0:11, then the same song at 0:23. Both held before Play. The service sought to 23000 ms. The original queue returned to 0:03 and resumed there. |

## 69 — 2026-12-15 — v0.5 against the canvas: queue feedback, holds, playlist chips, bars

Needs a v0.5 development build. Back up settings, the queue, resume, Shelf and `cinder_v5.conf` first; play only to headphones.

| # | What | Do | Expect | If not |
|---|---|---|---|---|
| 69.1 | A row follows the finger | Library ▸ Songs: drag a row right slowly, then left; let go short of 60 px once | The row slides; the layer under it says Add to Up Next / Play next and turns accent at about 60 px; short of that nothing is added and the row eases home | **PASS 2026-12-15** on Songs. A 35 px drag returned without adding. Saw the orange Add to Up Next and Play next layers in mid-drag and both cards on release. Exact colour threshold checked on host only. |
| 69.2 | Added card and Undo | Swipe a song right, then an album right, then tap Undo on the card | Card: the title, then "Nth in Up Next" / "N songs, from Nth in Up Next"; gone after 4 s; Undo puts Up Next back | **PARTLY 2026-12-15**. A right swipe showed the song and 6th in Up Next. Held + on an album showed nine songs playing next and Undo restored +12 to +3. Album swipe still to check. |
| 69.3 | Up Next count | Add two songs, look at the return bar, open Up Next | "+2" on the bar; it clears once Up Next opens | **PASS 2026-12-15**. +1 then +2, seven songs in Up Next, no badge on returning to Songs. |
| 69.4 | Up Next row swipe | In Up Next swipe a row right, another left | Right plays it next, left takes it out; both cards offer Undo | **PASS 2026-12-15**. Right moved the third row to first. Left removed the second, seven songs became six. Both cards offered Undo and restored the previous order and count. |
| 69.5 | Back from the edge never queues | On a song list, swipe right from the very left edge, short (about 1 cm) and long | Short: nothing (no card); long: Back | Note: dev builds log `edge-back near miss` **PASS 2026-12-15**. Starting 4 or 5 px from the edge, 73 px stayed in Songs with no card. 406 px returned to Now Playing. Neither added a song. |
| 69.6 | A–Z letter popup | Library ▸ Artists sorted by name: drag down the A–Z rail | Each letter shows in the toast as the finger passes it | |
| 69.7 | Holds on whole items | Hold an album row, a grid cover, Library Shuffle, a page's "+" (gone 12-21: Play next and Play later buttons, 72.32) | Album/cover: the item sheet (Play next, Add to Up Next, Shuffle it, Add to playlist, Open); Shuffle: Shuffle by; "+": the page plays next | **PARTLY 2026-12-15**. The album grid hold opened all five actions, Open reached the album. Holding + queued its nine songs next. **PASS for menu actions 12-16**. Row hold showed the five actions and Shuffle opened Shuffle by with four choices, both with row swipes off. Owner to judge the hold delay. |
| 69.8 | Playlist editor chips | Edit a playlist: Cover, then Add songs | Cover lists Automatic and its albums and changes the cover; Add songs opens the Library | |
| 69.9 | Moving bars | Play a song with its row on screen, then pause | The bars move while playing and lie still on pause; `devctl.sh log` frame times stay inside budget | **PARTLY 2026-12-15**. The indicator moved during wired playback and stood still on pause. No isolated frame timings for the bars in the log. See 69.14 |
| 69.10 | Two toasts | Up Next ▸ clear what you played; turn the pull-down off and pull from the top | "Cleared what you played"; "The pull-down panel is off: Settings ▸ Controls" | |
| 69.11 | Settings ▸ Library ▸ Swipe a row | Try Right adds, Swapped and Off on a song and an album page. Restart with Off, then return to Right adds | Right adds to the end and left plays next. Swapped reverses both labels and actions. Off survives restart, with no slide or change, including Up Next. Holds still work | **PARTLY 2026-12-15**. Both default directions worked. Swapped reversed the labels and the actions in Songs and left added from the album page. **12-16** Off survived a restart. A drag in Songs showed no slide. Swipes in the album and Up Next made no change. Holds worked. Right adds selected again in the morning. |
| 69.12 | Next songs at night | With the small cover and next songs on, swipe right then left on the second row and tap Undo. Repeat with lyrics at Huge on the first visible row. Tap a row | Right does nothing. Left removes the displayed song. Undo restores its place. Playback stays put. Tap opens Up Next | |
| 69.13 | Hold a Shelf pin | Hold an album, artist, playlist and saved moment. Try Play next, Undo, Open and Back. Repeat in Edit | The item menu acts on that pin. Open follows the pin, including a moment’s time. Back from a collection returns to the Shelf. No menu in Edit | |
| 69.14 | Settings ▸ Library ▸ Moving bars | Compare ten seconds of frame times and CPU with the playing row visible, on and off. Leave off through a restart, then restore the original setting | On by default, about six motion frames per second. Off leaves the bars still with no periodic repaint from them | **PARTLY 2026-12-15/16**. Same wired song and album row. Cinder used 12.3% of one core with motion (124 ticks in 10.08 s), 3.4% off (34 in 10.12 s). Off survived a restart, with identical screenshots while playing. Short samples on consecutive builds. Frame rate and battery impact still open |
| 69.15 | Toast position | Repeat 69.10 at Big and Huge. Try a toast with Undo on Now Playing, day and night | Left-aligned inverse strip with 24 px side margins, above the bottom bar. A long message can wrap. Only the Undo button undoes | |

## 70 — 2026-12-16 — v0.5 overnight playback

The first overnight run logged two jack write failures (`-32`, 5,513 frames requested each).
Both fell within the interval from the idle Wi-Fi off request to its result. Seven other such
intervals during music had no recorded error. The number of frames requested does not measure
lost audio. The shim logs only the first three failures per process.

Use a v0.5 **dev** build with Wi-Fi installed, wired headphones only, Bluetooth disconnected,
a long local album, AirPlay switched off, no server, downloads, cast or network playback. Keep volume, display state
and power source the same. Save the existing queue, Shelf, settings and resume point first.
Start the control run with Wi-Fi already off. For normal shutdown and the deferral trial,
start joined. Play, darken the screen and leave the buttons alone for at least 150 s. Wake and
restore the starting state. Aim for ten cycles per condition across more than one boot.
Save both logs before each restart. Alternate conditions and note audible gaps and track boundaries.

| # | What | Do | Expect | Result |
|---|---|---|---|---|
| 70.1 | Normal automatic Wi-Fi off | With no trial marker, compare `wifi: off helper mono_ms` in `/contents/cinderhome.log` to jack errors in `/tmp/cinder_mono.log` (seconds × 1000). Also try Wi-Fi already off. | No underrun. Record errors inside and outside the helper interval separately. | **Observed 12-16** on the previous build, two errors near automatic shutdown. Afternoon pilot on one dev boot, same song. One underrun in two normal timer runs, 1,562 ms into a 2,121 ms helper call. No error with Wi-Fi already off (one full control plus a 146 s pilot). See timing note below. |
| 70.2 | Defer automatic shutdown during wired music | On the dev build, `adb shell touch /tmp/cinder_wifi_hold_playing` before the idle timeout. Repeat 70.1. Then pause while still dark, and separately try manual Wi-Fi Off. Remove the test file with `adb shell rm -f /tmp/cinder_wifi_hold_playing`. | One deferral log per hold. Wi-Fi stays on while playing and sleeps on the next eligible tick after pause. Manual Off still works. Compare failures with 70.1. | **Pilot passed 12-16**. Two deferrals, no new underrun while playing, both shut down after pause. Manual Off still worked during playback with the marker present. Marker removed. More boots and battery comparison open. |
| 70.3 | Delays during skips and FM | Repeat 65.23 with the visualiser on and off. Separately time entering and leaving FM. | Record loop and housekeeping times separately from audio errors. In v0.5 dev, compare `viz: player busy` and `stall: viz` with Next and the loop time. Once the worker finishes, the bars should recover. Turn off the screen during a skip too. | **Observed 12-16**. Entering FM took a 1518 ms loop, leaving took 576 ms. Neither coincided with the jack errors. **12-16 afternoon**. Ten rapid skips reached the same expected song. Worst UI loop 229 ms off and 110 ms on. Ten spaced skips with the visualiser on peaked at 139 ms. Screen went dark during the fourth skip in a separate run. No logged analyzer deferral or slow transition, so the fallback path needs another run. FM still took 742 ms entering and 503 ms leaving. |

**Timing note, 12-16.** In the failing run the kernel throttled real-time work on CPU 0
for about 40 ms starting 12 ms before the failed write. Throttling also appeared on the
successful idle shutdown and after both pauses. The logs cannot identify the responsible
thread or prove that throttling alone caused the underrun. A manual shutdown with the
screen awake took 528 ms and had no error. Compare more runs before changing defaults.
Keep the kernel scheduler settings unchanged.

**Likely cause, 12-21.** The thread is probably the Wi-Fi driver's `soc_tx_thread`: it spins at
real-time priority for about 1 s when the link goes, and triggered the same throttling in 72.25.
`wifi-up.sh` sets it to normal priority since then. Repeat 70.1 on that build; the link to the
underrun is not proven.

**Second boot, 12-17.** Four more screen-off windows on USB power, same wired
track. Neither the jack log nor the kernel reported a new underrun. The first normal
shutdown took 1,807 ms. At the next wake the hardware volume corrected from 25 to
the requested 12, so this window is separate from the matched repeat. For live
settings reloads, check the mixer as well as the settings file before Play.

| Condition | Recorded progress | Wi-Fi result |
|---|---:|---|
| Normal shutdown, initial observation | 162 s | Off in 1,807 ms |
| Deferred during playback | 156 s | Stayed on until pause, then off in 1,380 ms |
| Already off | 162 s | Stayed off throughout |
| Normal shutdown, verified mixer level | 161 s | Off in 1,891 ms |

One untimed setup woke Wi-Fi before the manual Off finished. Wait for the interface
to go down before starting the control. Both normal shutdowns and the post-pause
shutdown again hit real-time throttling. More boots and battery comparisons remain.

## 71 — 2026-12-16 — Detail actions, Settings, album scrolling, Library and Wi-Fi

Use v0.5 dev at Big and Huge. Repeat with a theme that puts the playing bar at the top.
Back up the queue, Shelf, resume and settings first. Use headphones only.

| # | What | Do | Expect | Result |
|---|---|---|---|---|
| 71.1 | Full-width actions | Open an album, artist, playlist, smart playlist, book and song info. Try Play, Shuffle, +, hold +, Edit, Rules and Bookmark where present. | One 72 px row under the cover. Play and Shuffle equally wide. Queue adds at the end, hold plays next. Tap targets match. No overlap with first track or stars. | **Big, 12-16**. Detail action row passed on the player. **Huge, 12-17**, long album with top return bar. Title, full-width actions and first track clear. Other page types and action taps at Huge open. |
| 71.2 | Settings without a playing bar | While paused, open Settings. Scroll to the last row. Tap low on either side. Go back, then open the Library, FM and Wi-Fi. | Settings uses the whole screen. No blank strip below the header or at the foot, no hidden play target. Music and source pages keep their bar. | **Big, 12-16**. Full-height Settings passed on the player. **Huge, 12-17**. Scrolled to System. Low taps at both sides opened System and playback stayed paused. Wi-Fi and Library retained their bars. FM return still open at Huge. |
| 71.3 | Long album | Compare an album that fits with a long one. Scroll, drag the right edge to both ends and let go. Wait for the bar to fade. Tap the row menu. Repeat with Edge bar Off. | Bar only when content overflows and scrolling. First and last items reachable, no jump into a song. Fades after release. Off hides it and disables the drag. | **Big, 12-16**. Album scroll bar passed on the player. **Huge, top return bar, 12-17.** Upper drag missed before the fix. With the patched build a drag on the visible bar from (465, 217) down to y=789 reached the final stats. Edge bar Off and row menu at Huge still open. |
| 71.4 | Library header | At Big, then Huge: open Songs, Albums, Artists, Playlists and Folders. Tap Sort, Filter, layout, Search (if installed) and Shuffle. Scroll down and back up. | Sort, Filter, layout and Search share the top row; Shuffle spans the row under it with the right count (none on Folders). Each tap opens what it shows. The header slides away on scroll and back at the top. | **Big, 12-16**. Header chips, right edge of Shuffle and slide-away passed on the player. **Huge, 12-17**. Top return bar, Songs and Albums counts and header placement checked. Sort, Filter, Layout, Search and Show opened from Songs. Albums header and upper return bar slid away and back. Other views and Shuffle still open at Huge. |
| 71.5 | AirPlay in v0.5 (owner: needs an iPhone) | Places ▸ Wi-Fi: switch AirPlay on. From the iPhone, play a song with a cover to "Walkman (Cinder)". Pause and play on the phone, skip a song, then stop AirPlay. | The status reads "Choose it in the AirPlay list", then "Playing from AirPlay". Now Playing shows the sender's title, artist, cover and a clock that stops on pause; a skip changes all of them. After stopping, the library's song comes back. | Host tests passed at Big and Huge for title return, sender clock, queue protection and visualiser restoration. On the player try Shuffle, Repeat, Like and dragging the clock during AirPlay. Check artwork on rapid skips and the local song, order, repeat mode and position after stopping. |
| 71.6 | Phone remote in v0.5 | Places ▸ Wi-Fi ▸ Phone at Big and Huge. On a trusted network, enable before joining, then join. Open the displayed address in a browser, pair, change the code and reload. Check the song and timer. With headphones off your ears, try pause, play, previous, next and both volume buttons. Repeat with the display asleep. Disconnect, rejoin, forget phones with two taps, then switch off. | Offline note until joined. A paired browser survives a code change and reconnect. Each press acts once. No stale skip after reconnect. Forget asks for a code again. Off stops serving. Check Wi-Fi idle behaviour with the page open and closed. | Host switch tests passed at both sizes. Loopback pairing, button queue, forget, disconnect and switch-off passed. Real player and phone still open. |
| 71.6a | Paired phone library in v0.5 | Save queue, position and likes. With wired headphones off ears, browse artist and album, search, page through Songs, play now, add to end, play next, jump and toggle Like twice. Repeat with the panel asleep. Rescan or change the queue with a selection open. Try during AirPlay and after a reconnect. Restart and check the queue, then restore the saved state. | Art or fallback, correct track and order on both screens. One action per tap. No stale jumps or likes, no local edits during AirPlay. Queue and position survive restart. | Host browser passed with a synthetic library, including rescan, AirPlay handoff and reconnect. Queue restoration passed in a unit test. Player and physical phone open. |
| 71.6b | Phone uploads in v0.5 | Pair a phone and open Add music. Send one song, then three at once. Delete one song from the player, then wait for the library to catch up. Turn USB storage on with the cable in and try another upload. Start a large upload and plug in the computer under Storage. Turn USB storage off and send again. | Songs appear under Uploads after one rescan, with the deletion in the same rescan. No part file is left. During USB storage the page says the computer has the drive. A running upload stops and nothing half-written appears on the computer. Sending works again after Disconnect. | Host loopback tests passed for each case. Player and phone open. |
| 71.7 | Send plays in v0.5 | With a test log and test accounts, try Places ▸ Wi-Fi ▸ Options at Big and Huge. Switch on before joining and while connected. Rejoin, let the 15-minute poll run and disable before another join. Try both services and a refused sign-in. | Only enabled accounts get new listens. Check timestamps and independent progress after a retry. Off keeps logging locally. The last send result clears on switch-off. | Host 12-17. Big and Huge taps passed. Simulated account responses passed UTC correction, skipped plays, one refusal, catch-up and no repeat. Player 12-17. Big and Huge labels fit. Joining with Send plays off made no send attempt. With the radio off, Options opened at Huge and the radio stayed off. Real delivery still open. |

## 72 — 2026-12-20 — v0.5 as the everyday player

Use v0.5 all day and note the clock time and the song when something is wrong. Each evening, with the cable in:
`python3 tools/daylog.py NEW_FOLDER` copies both logs and lists freezes, crashes, sound, Bluetooth, Wi-Fi and sleep problems;
`--at HH:MM` shows the log around a time. The player keeps only two logs, so do it every evening.

| # | What | Do | Expect | Result |
|---|---|---|---|---|
| 72.1 | Three days in a row | Normal use. Day 1 wired, 2 Bluetooth and Wi-Fi, 3 Huge, night and a shared theme, 4 FM, audiobooks, phone remote and AirPlay. | No crash, no lost queue or position, no sound dropout on three days in a row. | 12-20 had 1.4 h awake with no crash or sound error and two 0.3 s freezes. Restarted count 12-22 after the Wi-Fi Options hang on 12-21. On 12-22 the first 30 minutes logged on the audit build had no crash, audio error or loop over 200 ms after startup. Queue, position, Shelf, settings and likes matched the post-install copy at the first check. Full days still open. **Passed 12-24:** 12-22, 12-23 and 12-24 without a crash, lost queue, lost position or sound error in the log. The player was lightly used on the last two. |
| 72.2 | Pause after a skip | Skip or seek, then press Pause straight away, five times each on the screen and the side key. | The button changes with the press. | **Pass 12-20** (v0.5 dev). Five times each on the screen and the side key, Play showed every time. Before the fix the button followed 1–3 s late. |
| 72.3 | Clock lines in the log | Use the player over an hour, with sleeps. | `clock: date time` every 10 min awake and after each sleep; `--at` finds the moment. | **Part pass 12-20**: a line at the start and every 10 min for 2.4 h, and `--at` found the moment. The line after a sleep is open, the cable kept the player awake. |
| 72.4 | A theme made in the editor | In the editor, add a frame, a sticker and a font, change the return bar and the tiles, Download. Unzip into `/contents/cinder_themes` and choose it. | The player shows what the editor showed. | **Pass 12-20** (v0.5 dev, Big): frame, sticker, font, return bar at the top and tiles matched on Now Playing, Places and Library. |
| 72.5 | Settings from a computer, v0.5 | Start a song, then connect USB storage. On the themes site open Player settings, open the drive, change one equalizer band and one Look setting, save, eject, unplug. Then put both back the same way. | Both apply at once. The volume and the queue stay, and the music can go on. | **Part pass 12-20** (v0.5 dev): files edited by the page's code were copied over adb, then a real USB storage session ended with Disconnect. The equalizer band and the theme applied at once, the volume stayed at 58 with `volume=20` in the file, the queue stayed and the song played on. A second session put both back. The screen stood still for 2.0 and 2.3 s at the end of each session, at least 1.2 s of it the drive coming back. Open: saving from the page to the real drive, and ending by unplugging. |
| 72.6 | Settings from a computer, v0.4 | The same on v0.4, then restart before touching anything. | Both are there after the restart. | Open |
| 72.7 | Only audiobooks (#72) (owner: take the SD card out) | With no music in internal memory or the card out, start the player. Open the Menu, then the Library. | The Menu counts the audiobooks, the Library opens them, and one plays. v0.5: Library and Welcome point to Places. | Open |
| 72.8 | Next while paused | Play a song from a list, pause, press Next once on the screen and once on the side key. Then press Previous at 0:00, screen and side key. | Title and times change within a second of the first press, and the player stays paused, also after Previous, with no sound. Play then starts the shown song from 0:00. | **Pass** 12-20 night, v0.5 dev. Screen and side key, Next twice and Previous twice: the new title and 0:00 within 0.8 s each time, still paused, no playback stream running. Play then started the shown song from 0:00. Host: the queue test, and harness `prev-paused` / `prev-playing` |
| 72.9 | Keep with next, v0.5 | Hold a song in an album page, choose Keep with next, then This album. Do it again in Up Next with another song, choosing Everywhere. Turn Shuffle on in Up Next and in the album, play through, then reopen the sheet on a kept song and choose Unlink. Restart the player. Also look at Up Next at Huge: the bracket beside the drag handles and across the Next up label. | Brackets show on the kept rows. The kept songs always play together, in order, however it is shuffled. After the restart the brackets are still there, and Unlink names where each was kept. | **Pass** 12-20 night and 12-21, but Up Next at Huge is not looked at. Album pair and Up Next pair: brackets, toast, saved by path, kept after restarts. The album's Shuffle kept the pair in order; Unlink named the scope and emptied the file. Found and fixed 12-20: Up Next's Mix split a pair, and an album or playlist pair offered Keep with next instead of Unlink |
| 72.10 | Amp standby off the screen's thread | Wired, nothing playing, screen lit and the jack empty for 40 s; then over Bluetooth, playing with the screen lit for 10 s. `python3 tools/daylog.py DIR --no-pull` after. | No `stall: loop pass` near `codec: idle 30 s` or `codec: on Bluetooth 3 s` (each was 285–298 ms before); `codec: standby took N ms` follows each. | **Part pass** 12-20 night. Wired, jack empty, screen lit: `codec: standby took 287 ms`, no `stall: loop pass` near it (housekeeping 8 ms). Found and fixed: a Play after standby woke the codec twice (787 ms, then 1278 ms); one wake after the fix. Bluetooth part open. Host: selftest `codec_standby`, harness `codec-bt-lit`, `codec-jack-lit`, `codec-refused` |
| 72.11 | Share the drive, v0.5 | Turn Send plays off. In Wi-Fi ▸ Options switch Share the drive on and join Wi-Fi. From Windows map the address, copy an album in. Start a large copy, then open USB storage on the player; Disconnect; switch off; restart. | Both addresses (drive and "SD card: …-sd") show. The album appears after one rescan about 20 s after the last file. Under USB storage the copy stops, no part file stays and the mapped drive refuses; after Disconnect it works again. Off hides the address; after a restart the switch and address are the same. | 12-21: both addresses; a list, upload (1.35 MB/s), identical download, new folder and delete; a wrong code is refused; a new album appeared by itself; switch, code and address the same after a restart. Found and fixed: the switch froze the player; a new album was listed without its songs for about 3 minutes. 12-25: USB storage opened 13 s into a 90 MB copy: the copy ended, the share answered 503 meanwhile, no part file was left, and it took a new file after Disconnect. **Pass** |
| 72.12 | Up Next song menu | In Up Next hold a played song: the menu. In Up Next hold a song still to come: choose Move to next, then on another Remove from Up Next. From an album page or the Library hold a song that is also in Up Next: Play next and Add to Up Next. Tap a played song in Up Next. Keep with next on a song in an album. | In Up Next a song still to come offers Move to next and Remove from Up Next, and each moves or removes that row with no second copy. A replayed song says "Playing again" and Up Next's header reads Playing again. Keep with next's message names the scope. Chain and person icons on Keep with next and Go to artist. | **Pass** 12-21, in Up Next and from an album page: Move to next and Remove from Up Next leave no second copy, each with Undo; Playing again; the Keep with next message names This album. 12-22: the two rows show only in Up Next now; seen on the player after a library shuffle |
| 72.13 | Preview, v0.5 | Install with the Preview option, so Places shows Preview. With 5 or more songs in Up Next and playing, choose Preview ▸ 4 seconds. Skip with ▷ and ◁, pause and resume once, tap Keep. Start again with 15 seconds, tap the card, press Play. Also try it with FM on. Also on v0.4: one Preview and Keep (its handoff check moved to shared code). | Clips run one after another and the card reads Preview n of m. Keep restarts that song from 0:00 with Up Next the same from there. After stopping, Play resumes the old song at its old place with its old Up Next. Plays, Last.fm log and album sound unchanged by the clips. FM refuses with a message. v0.4 behaves as before. | **Part pass** 12-21: clips, ▷ and ◁, Keep from 0:00 with Up Next intact, stop then Play back at the old song and place, no change to plays or the scrobble log. Found and fixed, checked on the player: the card miscounted between clips and covered ◁ ▷ and play. 12-24: with FM on, choosing a length said "Preview is unavailable in this audio mode" and FM played on. Open: v0.4 |
| 72.14 | Play to this player, v0.5 | Turn Send plays off. Wi-Fi ▸ Options ▸ Play to this player on, join Wi-Fi. In a phone DLNA app cast a song, pause, resume, stop. During the cast tap Shuffle, Repeat and Like. Switch it off. | "Walkman (Cinder)" appears in the app. The song plays; the row reads Playing and the title is on Now Playing. Pause, resume and stop work. Shuffle, Repeat and Like say "Use the sending device". Afterwards the local queue and position are as they were. Off removes the player from the app. | **Part pass** 12-21, from a script speaking DLNA: title on Now Playing, Pause holds the place and Play goes on from it, Stop, "Use the sending device", the local song and Up Next unchanged. Found and fixed: the switch froze the player; the sender saw "loading" and its Pause stopped the song. Open: a phone app |
| 72.15 | Bluetooth Debug log, v0.5 | Bluetooth ▸ Debug log on, connect the buds, play 30 s, switch it off. Restart. | The row says Recording; switching off saves the log to the drive with a message. After the restart the switch is off. | Open |
| 72.16 | A sound for one song, v0.5 | Play a song, load a preset, Sound ▸ Presets ▸ Remember for this song. Skip to another song of the album and back. Switch it off. | The song brings its preset with "… for this song"; the next song gets the album's or the earlier sound; off gives the album's or earlier sound back. | **Pass** 12-21: the song brings its preset with "Preset 1a for this song", the next song gets the earlier sound, off gives it back |
| 72.17 | Your own artist photos, v0.5 | Copy a JPG named after an artist to `cinder_artists` on the player, a PNG for another to the card, and one escaped name (`AC%2FDC.jpg`). Restart. Hold an artist: Hide photo; restart; Show photo. | The photos show in the Artists list, grid and artist page; the player's copy wins over the card's. Hidden shows the album cover in all three and stays hidden after the restart; Show brings it back. The files are unchanged. | **Pass** 12-21: the escaped name, the player's copy over the card's, list, grid, artist page and Search; Hide photo at once and still hidden after restarts; Show photo brings it back. Found and fixed: Search showed the album cover |
| 72.18 | Keep with next in the playlist editor | Edit a playlist, tap its third song, then play the playlist on shuffle; tap it again. | The tap says "Kept with next: This playlist" and a bracket joins songs 2 and 3; on shuffle they play together in order. The second tap unlinks. | **Pass** 12-21: join, bracket, message, unlink; three shuffles of a four-song list each kept the pair together and in order |
| 72.19 | CUE album, v0.5 | Open a one-file FLAC album with a `.cue`. Tap track 3. Press ▷ and ◁ inside the file, ◁ past 3 s, ▷ on the last track and ◁ on the first. | The page lists the sheet's tracks with their lengths. Track 3 plays from its start with its title on Now Playing. ▷/◁ move between tracks; ◁ past 3 s restarts the track; at the ends the usual next or previous song plays. The scrobble log names the track. | Open |
| 72.20 | Playlist picture, v0.5 | Put 2–3 pictures in `/contents/cinder_covers`, one over 8 MB. On a playlist, choose Cover ▸ Picture. Pick one. Then delete the file and reopen Playlists. | Only the small pictures are listed. The picked one shows in the Playlists list, the grid and the playlist page. With the file gone the cover goes back to automatic. | **Pass** 12-21: the 8 MB picture was left out; the picked one showed in the grid, the page and the editor. With the file deleted the cover went back to automatic at the next library read |
| 72.21 | Likes import, v0.5 | Put a `cinder_liked_import.tsv` from likesync in `/contents` and restart Cinder. Restart again. | The likes appear and the file becomes `.tsv.done`. The second start does not import again. | **Pass** 12-21: 190 liked, 7 not on the player, the file renamed; the next starts did not import again |
| 72.22 | Network pages offline, v0.5 | With Wi-Fi installed but not joined, open Radio, Media servers and Speakers. | Each says "Join a Wi-Fi network first" and does not search. | **Pass** 12-21: with Wi-Fi off, and with it on but still joining, all three say so and do not search; Media servers searched by itself once joined |
| 72.23 | Fetch lyrics and art, v0.5 | Send plays off first, Wi-Fi joined. Pick an album with no cover and a song with no lyrics, turn on Wi-Fi ▸ Options ▸ Fetch missing album art and Fetch missing lyrics, and play the song. Then play a song with your own `.lrc` and `cover.jpg`. Leave Wi-Fi idle a few minutes during a fetch. | Within a minute `cover.jpg` is in the folder and a `.lrc` beside the song, both shown without a restart; the log says "saved". Your own files stay unchanged and nothing is asked. Wi-Fi does not shut off mid-fetch. | **Part pass** 12-21: a test album got its `.lrc` and `cover.jpg` within 15 s, both shown without a restart; an instrumental was asked once ("LRCLIB has none"); a song with its own lyrics and cover was not asked and its folder is unchanged. Open: Wi-Fi idle during a fetch |
| 72.24 | Full Library shuffle, v0.5 | With over 1,024 playable songs, clear filters, shuffle Songs, then hold Shuffle and choose Albums. Compare queue counts. Start a long queue, jump to a song with over 512 still to come, let playback cross the service handoff, use Next and Previous, then restart and resume. | Up Next contains the full selection including the current song. Each album stays in disc and track order from the first deal. The handoff preserves the song and position without a gap, jump, repeat or early stop. Resume retains the remaining order. | **Pass** 12-21, 5,155 songs: Songs and Albums each queue every song once; all 463 albums in one piece and in track order. At row 496 the next 512 went in under the playing song (`queue: flush at track boundary`, `edit in place: n=512`), and 497 and 498 followed by themselves, screen dark. ◁ went back over the boundary; a restart kept the song, place and order |
| 72.25 | Wi-Fi off with one core awake | Dev build. Join Wi-Fi, wait, take core 1 down (`echo 0 > /sys/devices/system/cpu/cpu1/online`), switch Wi-Fi off, bring the core back. Then walk out of range with the screen on. | No `stall: loop pass` over about 250 ms, `wifi: off helper` under about 0.7 s, no new `RT throttling activated` in `dmesg`. | **Pass 12-21** (two rounds): worst 245 ms, helper 594 and 458 ms, no throttling. Before: 1,631–1,848 ms and 2.0–2.3 s, three of three. Cause: the driver's `soc_tx_thread` spins for about 1 s at real-time priority when the link goes; `wifi-up.sh` now sets it to normal. Walking out of range is open. |
| 72.26 | Receiver on and off without a freeze | Dev build. Bluetooth ▸ Receiver: on and off while paused, on while a song plays, on and off within half a second, and pick a song in Up Next while it is on. Then once with a phone streaming. | The screen keeps moving; the switch and the mode agree after each; the picked song plays. | **Pass 12-21** without a phone: worst loop pass 103 ms (was 1,242), the fast pair ends off and music plays, the picked song played after one 694 ms pass (it has to wait for the player). With a phone streaming is open. |
| 72.27 | Play for…, v0.5 | Places ▸ Play for…: 30 min, Other up to 3 h, each From. Tap a song, then Play. Save and name it. Hold an album ▸ Play for…. Shelf ▸ carry on with the old queue. | The total is at most the time chosen; nothing changes until Play or a song tap; the list plays in the shown order; the old queue is on the Shelf and comes back at its song and place; no `loop pass` over 100 ms from a choice. | **Pass 12-21**, 5,155 songs: 15, 30, 40 min and 3 h came out exact; a held album 30:00, and 4:51 for 5 min; worst pass 83 ms at 3 h. The old queue (512 rows) came back the same at its song and place. A real pause tap 0.8 s after carrying on: worst pass 61 ms (`devctl cmd state` there blocks for up to 1.8 s: the tool asks the player on the screen's thread). Not seen on the player: a list that runs over (host-tested). |
| 72.28 | Plug headphones in and out | Dev build. With the screen on and a song playing, plug headphones in and out five times, 3 s apart. Once more within 3 s of picking a song. Then turn the volume one step up and down. Repeat once with the screen off. | The screen keeps moving; no `stall: loop pass` over about 250 ms; the loudness is right after each plug, with no jump. | Host-tested (`jack-plug-lit`), installed 12-21; needs a hand on the plug. Before the fix: 731 ms, 12-21. |
| 72.29 | Moods and Similar songs, v0.5 | Check a small index with Flint, send and eject. Compare six lists and a seed with the desktop. Repeat with the full library, Big and Huge, day and night. Play, Shuffle, add, Save, hold Library Shuffle with filters, choose a playing mood in Play for… and hide Moods in Settings. | Full ranked pool shuffles beyond 512, ten neighbours exclude the seed, playlist survives reload. No change to ordinary shuffle, repeat or linked runs. Check Shelf, memory delta, first touch, audio and suspend. | **Part pass 12-21**, 5,155 songs, Big, night theme, index copied over adb: 5,111 matched, 511 songs per mood, the same six counts as the host. Shuffle on Calm put all 511 in Up Next and played; Similar songs gave a list without the seed; Play for… offered Calm and gave 30:00 from it; Settings shows the coverage. Worst pass 101 ms, 62 MB after use. Open: sending from Flint over USB, day theme, suspend, Bluetooth. 12-25: holding Shuffle with the Liked filter on and picking Uplifting put 17 of 194 liked songs in Up Next. |
| 72.30 | Moods transfer recovery, v0.5 | On test media, rescan after USB, rebuild the database, remove or change the card, test a moved or duplicate recording and an incomplete inactive pair. Remove the index through Flint. | Current valid pair survives interruption. One entry per recording, internal first. Missing or different card contributes no stale entries. Resend restores moved files. Without data, settings explain setup and ordinary playback works. | Pending hardware. Host fixtures only. |
| 72.31 | Moods pages and Song info as designed, v0.5 | Places ▸ Moods, a mood, Song info ▸ Similar songs, Mood settings and Back from each. Hold Library Shuffle ▸ Mood. In Song info tap a star, Playlist and the artist's name. Big and Huge. | Moods is a page with the return bar, and the way back is the same steps. A mood starts with its length and buttons, no cover. Stars stand beside the cover, Playlist opens the picker, the name opens the artist. No pause on opening. | **Pass 12-22**, a centred theme, Big and Huge, 5,155 songs: Moods, a mood, Song info, Similar songs and Back from each; a star set and cleared, the playlist picker, the artist's name, hold Shuffle ▸ Mood. No pause over 100 ms. Found: at Huge "Similar songs" was drawn over the clock. Fixed in the tree (a centred title now stops before it); look once more after the next install. Mood settings not opened. |
| 72.32 | Play next and Play later on lists, v0.5 | With a song playing: on an album tap Play next, on an artist Play later, then open Up Next. On a playlist tap Edit beside the cover; on a smart one Rules; on a mood Save. Big and Huge. | The album follows the playing song, the artist's songs are at the end, each with its toast. Edit opens the editor, Rules the rules, Save the name keyboard. No word is cut or shrunk at Huge. | **Part pass 12-22**, Big, paused: an album's 11 songs went straight after the current one, an artist's 255 to the end, each with its toast; Edit opened the editor, Save the name keyboard. At Huge the words on album and mood pages are whole. 12-24, Huge, playing: an album's 14 songs went straight after the current one, with the toast and Undo. Open: Rules (no smart playlist on the player). |
| 72.33 | Wake as the player falls asleep | Cable out, nothing playing. Let the screen go off by itself and press Power 15 to 17 s later. Five times. | Each press lights the screen in under 0.5 s. | Before: 1.22, 1.27 and 1.30 s in 3 of 40 presses (12-22). Fixed build on the player since 12-22: ordinary wakes hold the screen 60 ms at most. The five presses need a hand on the button. |
| 72.34 | Radio between Bluetooth and the jack | Headphones on Bluetooth, a wired pair in the jack. Radio on, send it to Bluetooth, back to the jack, to Bluetooth again, then turn the radio off. Play a song. | Each change is heard within about 2 s; after off, the song plays on Bluetooth. | Host-tested only. Needs both headphones and a station. |
| 72.35 | A list from the card, with the card out, v0.4 | Play songs from the SD card, turn off, take the card out, start, turn off, put it back, start. | The list and place are back. | Host-tested only. Needs a hand on the card. |
| 72.36 | USB storage while an update downloads | Dev build with Wi-Fi. Start an update's download and plug into a computer. | The player says to wait, and offers USB storage once the download is over. | Host-tested only. |
| 72.37 | Missing card on v0.5 | Use a backed-up player with an all-card queue and a second list on the Shelf. Pause partway through a song and shut down. Start without the card, shut down without playing anything, reinsert the card and start again. Repeat with a new internal list chosen while the card is out. | The first run keeps both lists, song and time. The second keeps the new choice and the separate Shelf list. | Host-tested 12-22 with old and new saves. Card removal and reinsertion still open. |
| 72.38 | Renumbered songs on v0.5 | On test media save a shuffled queue and a second list on the Shelf. Include a repeated file. After a database rebuild with Cinder closed, check both lists by file, resume, undo Shuffle and check history. Remove the playing file during USB storage and resume again. Repeat a skip and pause on a full library while timing the saves. | Files and order follow the rebuild. The correct copy resumes at its time. A replacement never takes its place. A neighbouring song starts at zero. No audible gap or stalled input. | Host-tested 12-22. **Part pass 12-22**, 5,148 songs in Up Next: the saved file grew from 63 to 186 KB with the path marks, the longest wait on play, skip and pause was 170 ms, and queue, place and Shelf came back the same after two installs. The rebuild itself, audio and rollback are open. |
| 72.39 | Pins for every page, v0.5 | Open Moods, a mood, a Settings page, a folder and a book, and pin each from the Shelf. Go to Now Playing and open each pin. Restart and open one again. Remove them with Edit. | Each pin opens its own page with its name on it. At six the Shelf says it is full. | **Pass 12-22**: Moods, Calm and Storage pinned, opened and removed. 12-24: a folder and a book pinned from their pages, opened from Now Playing, there and opening after a restart, removed with Edit. |
| 72.40 | Skip and seek while paused | Pause and press ▷ at once. Then pause, drag the bar and press Play within 2 s. Then seek while playing. | The new song shows 0:00. Play starts from the new place on the first press. | **Pass 12-22**, wired, dev commands. Before: the old song's time on the new song, and Play did nothing. A seek while playing takes 0.3–0.8 s in Sony's player, off the screen's thread. |
| 72.41 | Memory handed back, v0.5 dev | Let the screen go off, wait 3 s, `adb shell touch /tmp/cinder_mem.report`, read the `mem` lines. Press Power three times. | `mem: free pages handed back` once each time the screen goes off, `rss` near 52 MB. Waking is no slower. | **Pass 12-22**: 64.5 → 51.7 MB in 4 ms. 51.5 MB through three more screen-offs (0–1 ms each), no loop pass over 60 ms. After hours of use: open |
| 72.42 | Clock and toolbar steppers, v0.5 | Note the time first. Settings ▸ Clock: tap − and + on each part, hold one, change the zone, then put it back. Controls: change the number of toolbar buttons, tap one and pick what it opens, then put it back. Big and Huge. | One step a tap, faster while held, stops on release. The clock is right after Set. The toolbar on Now Playing matches. | **Pass** 12-24, Big: the time zone went up two and back, one step a tap, and the clock followed. Later the same day, Big: the toolbar from four buttons to five and back, what one opens, the steppers held, and Set. At Huge the same, every name whole. |
| 72.43 | Visualiser tiles, v0.5 | Hold the visualiser on Now Playing with a song playing and try each tile. | Each tile shows its own shape, and the chosen one is what plays. No pause on opening. | **Pass** 12-24, Big: the 13 tiles each show their own shape, and each choice is what played. |
| 72.44 | USB-DAC and receiver on Now Playing, v0.5 | Plug into a computer, open USB-DAC, press the round button and play from the computer. Open Now Playing. Repeat with the Bluetooth receiver and a phone. | The round button starts and stops. Now Playing and the return bar show Stop and nothing that does not work. The meters move, or rest if Sony's analyser does not hear this source: note which. | **Part pass 12-22**: the page opens and rests. Needs a computer and a phone playing. |
| 72.45 | Clock and battery in one place, v0.5 | Go between Now Playing, the Library, USB-DAC and Settings. | The clock and battery do not move up or down. | **Pass 12-22**, Big: same height and right edge on Now Playing, Songs and USB-DAC. |
| 72.46 | Places at both sizes, v0.5 | Open Places at Big, then at Huge, in Cinder's look and one shared theme. | Tiles, words and icons are larger at Huge, and no word is cut. | **Pass.** Big 12-22; Huge 12-23, at night in the shared Cinder Soft: every page Places opens except Help, nothing cut. |
| 72.47 | Search order, v0.5 | Library ▸ Search: type two letters, then an artist's name, then a song title. | The closest names are first. Typing stays quick. | **Pass 12-22** for two letters, 5,155 songs: names starting with them came first, 52 ms at most. |
| 72.48 | Low latency after a hand-made install | USB-DAC ▸ Low latency on, Start, play from a computer to wired headphones. | The switch is there; sound plays with a short delay; Stop puts the normal USB-DAC back. | **Part pass 12-22:** the 12-11 install came without the module and deleted the one in place, so the switch was gone. Fixed in the install script (host test). Released module put back by hand (SHA-256 matches), switch on the page after a restart. **Open:** Start with it on, first time on Cinder's own kernel. |
| 72.49 | Any colour as the accent, v0.5 | Settings ▸ Look ▸ Colours: tap the last dot, then a few of the 56 colours, by day and by night. Press *Go back*, then pick one and press *Keep*. Switch to Paper: *Keep its own*, then *Use mine*. | Each colour is on at once and words on it can be read. Go back restores the old one. | **Part pass 12-22:** at Big by day, the page, one colour and Go back. **12-23**, Huge by night: a colour, Go back and the Paper choice, both ways. Found: words on a dark accent stay full white at night. Open: that fix, and Keep on a colour of your own. |
| 72.50 | A theme's cards, round corners and pattern, v0.5 | Put Cinder Soft and Neon on in turn. Open Now Playing, Songs, Places and the lock. Scroll Songs fast in both. | Cards, round covers and pill switches are drawn. Scrolling is as smooth as in Cinder's own look. | **Part pass 12-22:** Cinder Soft on Now Playing, Places, Settings and at night. **12-23:** Songs and Places in Neon; a fast scroll of Songs costs the same in Neon, Cinder and Cinder Soft (788, 790 and 775 CPU ticks). Open: the lock. |
| 72.51 | A theme's own words and boxes, v0.5 | Copy a theme with `layout.big.text.1`, `layout.big.box.1`, `shape.cover = arch`, `cover.filter = halftone`, `page.pattern = stars`, `rail = wave`, `layout.big.lock.bar.1` and `layout.big.lock.icon.1` (`heart`, `state`) over. Play a song, skip, like it, pause, change the day, lock the screen. | The words follow the song and the clock. The cover has its shape and dots. The lock's seek bar moves with the song. Nothing is left behind after a skip. | **Part pass 12-23:** arch, halftone, stars, the wave, words, a box and the live clock on Now Playing. Open: the lock (it needs the Hold switch). |
| 72.52 | An install cut short, v0.5 | Player backed up, cable escape armed. Start `tools/cinder-install.sh --v5 --keep-escape` and pull the cable while it is still copying, before it says it is swapping anything. Start the player. Then install again, whole. **Never pull the cable during a `.UPG` update.** | The old build starts as before, with its settings, queue and playlists. The second install works. | Not run. |
| 72.53 | A full drive, v0.5 | Fill internal memory to a few MB with one large test file. Change a setting, like a song, edit a playlist, play five songs, restart. Delete the test file and do it once more. | Nothing old is lost: settings, likes, Up Next and playlists are the last ones that could be saved, never empty files. It says so where a save fails. | **Part pass 12-23**, with writing blocked instead of a full drive: *Settings not saved yet* once, the line at the top of Settings, saved by itself once writing worked again. **12-24, the player's own `/data` really full** (Up Next, place, Shelf): a skip and a setting while full lost nothing, no empty file, and both saved themselves once there was room. The settings copy there stays one change behind until the next change. Open: the music drive really full. |
| 72.54 | Eight hours without a stop, v0.5 | Charged, cable out. A shuffled queue on wired headphones for eight hours, screen used now and then. `touch /tmp/cinder_mem.report` after ten minutes and at the end; then `tools/daylog.py`. Repeat on Bluetooth. | No dropout, crash or restart. Memory within 2 MB of the first reading. The battery used, an hour, goes in 4c. | **Part pass** 12-25: eight hours on the jack in Shuffle, volume 0, cable in: no crash, restart or sound error, and 48.4 MB at the end against 49.6 MB after ten minutes. Open: cable out (battery used), screen used now and then, Bluetooth. |
| 72.55 | Back to v0.4 and forward again | With v0.5's queue, Shelf, playlists and settings saved: `--rollback`, play, change a setting, then `--v5` again. | v0.4 starts with the library and plays. Back on v0.5 its queue, Shelf and theme are as they were. | **Pass 12-24.** v0.4 (12-20 build) started with 5,155 songs and the same place, played, skipped and saved Repeat. Back on v0.5: Shelf, pins, theme, sizes, likes, the list and its unshuffled order identical, Repeat as v0.4 left it. Up Next's Earlier songs are shorter: v0.4 keeps fewer. Found in v0.4: Repeat and Shuffle were saved one press late (fixed). |
| 72.56 | USB storage while music plays, v0.5 | Play from the card, plug into a computer, use USB storage, copy an album in, eject, unplug. Five times, once pulling the cable without ejecting. | The music stops cleanly; the library and place come back each time; the new album is there. | Not run as a set. |
| 72.57 | Stopping a speaker that does not answer, v0.5 | On the PC: `python.exe tools/fake_speaker.py`. Wi-Fi ▸ Speakers, *Play here* on "Test speaker", then `curl http://IP:8210/mode/hang`, and Stop on the player | The page changes at once; no `stall: loop` near the tap; the song keeps the speaker's place | **Pass 12-23**: no pause logged, place kept (0:35), the speaker got its Stop when it answered again |
| 72.58 | A Back swipe that starts level with a slider, v0.5 | Sound, scrolled so Balance is at mid-height: swipe in from the left edge at its height. The same on FM at the dial and on Now Playing at the seek bar | The page goes back (Now Playing opens what Back opens there); the slider, station and place stay | **Pass 12-23** on Sound at Huge: Balance stayed at the centre. FM and Now Playing are covered by a test |
| 72.59 | v0.5 after its code was moved into a file per feature | Every Places tile at Big and Huge: open, scroll, Back. Sort, Filter, Genre, Views, Layout and Size sheets; search; Up Next row drag; lyrics; theme try-out; song, album and artist pages | Everything as before | **Pass 12-23.** The same flings through Songs cost 434 processor ticks (445 before); 53 MB of memory (52 before). The sheets were checked at Big only |
| 72.60 | A mood in Play for…, v0.5 | Places ▸ Play for… ▸ Mood at Big and Huge: tap above the sheet, then Mood ▸ Energetic, Mix again, Mood ▸ Calm, Library. Then Play from a mood | The sheet covers the list and closes without a change; the button says the mood; the songs are that mood's; Library turns the button back into Mood; nothing plays until Play; no `loop pass` over 100 ms | **Pass 12-23** at Big and Huge. Longest pass 71 ms. Playing a mood put the old list on the Shelf. |
| 72.61 | Accounts from the phone page, v0.5 | With a test account: pair a browser, More ▸ Accounts, link and unlink ListenBrainz, then Last.fm. Try a wrong token, and once with USB storage open. | The page says linked with the name, or why not. A wrong token leaves the old account linked. With USB storage open it says the drive is in use, never "not linked". Neither the page nor the log shows a token. | **Part pass 12-23**, from a computer. Pairing works; an unpaired browser is refused; a badly formed token or key is refused; Last.fm refuses an unknown key; a ListenBrainz test account shows its name and unlinks; nothing secret in the log. Open: linking a real account, and trying it with USB storage open. |
| 72.62 | New music on a slow speaker, v0.5 | On the PC: `python.exe tools/fake_speaker.py`, then `curl http://IP:8210/mode/slow`. Play here, Stop, then Play here again at once. | The second list plays and is not stopped by the first Stop. The screen never waits. | **Pass 12-23.** Stop took 3 s; the new songs started only after it and kept playing. No pause over 50 ms. |
| 72.63 | Forget and the paired list, v0.5 | Two paired devices: Bluetooth ▸ Forget, tap one, wait for *Tap again*, tap the other. | The question moves to the other device. Nothing is forgotten until one is tapped twice. | Not run: needs two paired devices. |
| 72.64 | The visualiser turned on mid-song | Wired, off ears. Start a song with the visualiser off, turn it on a minute in, then lock and wake on a song of another sample rate. | The log finds the card both times, not the fixed guess; the bars move at once. | **Part pass 12-23.** Turned on 35 s into a song, and again after sleep and a new song: the card was found both times, 0 packets missed. **PASS 12-25** with test songs at 48 and 96 kHz: turned on 20 s into the first, asleep over the change, both drawn, 0 packets missed. Found and fixed: each wake started and stopped Sony's analyzer for nothing, 0.27 s of it on the screen's loop (the fix is not on the player yet). |
| 72.65 | Deep sleep after Cinder's own sound | Wired. Read `dpidle_switch` in `/sys/power/idle_state`, play a soundscape for a few seconds, stop it, read it again. The same with an internet radio station and with AirPlay. | 1 before and after. | **Part pass 12-23**: 1 after a soundscape, three times, and after a song started over one (it stayed 0 before the fix). **12-25, internet radio:** still 1 while a station played and after it stopped, no underrun. Open: AirPlay. |
| 72.66 | A signed update over Wi-Fi | After the first signed release candidate is out: from a build older than it, Settings ▸ Updates ▸ Install. Before that, the same against a release with no signature. | The signed one installs and starts. The unsigned one says it is not signed, and nothing new is at the top of the drive. | Not run |
| 72.67 | The Wi-Fi password as dots, v0.5 | Wi-Fi ▸ a locked network: type, Show, Hide, leave and come back, then Done. At Big and Huge. | Dots until Show, dots again on return, and the network joins. | Part pass 12-23 (Big, night): dots, Show, Hide and Back. Joining with it not run. Found: the keyboard starts on capitals, so a hidden password begins with one unseen. |
| 72.68 | The speaker's volume slider, v0.5 | On the PC: `python.exe tools/fake_speaker.py`. Play here on "Test speaker", drag Volume to the end, back to 0, then use the volume keys. | One change per drag, at the number shown; the keys move the slider. | **Pass 12-23**: 100, 0 and one key press sent one SetVolume each; the slider followed the key. |
| 72.69 | The alarm's sound and volume, v0.5 | On headphones, volume 60; Clock and alarm ▸ Volume 40, alarm two minutes ahead. Last song, Liked and A sound once each, one of them asleep; once over playing music; once pressing Volume up during it; once restarting during it. | The sound picked, at 40; 60 again about 5 s after it stops. Over music nothing changes. Liked leaves the old Up Next on the Shelf. After Volume up the new level stays. After the restart the volume is 60. | Part pass 12-23, on the jack's output with the cable in: Last song, Liked (screen off) and A sound each played at the set level, read back from the codec; 67 came back 5 s after pausing; Volume up kept 41; nothing changed over music; after a restart during it the volume was 67 and the soundscape off; the old list stayed on the Shelf. Not run: real sleep with the cable out, Bluetooth. |
| 72.70 | A restart after Wi-Fi was used | Join Wi-Fi, switch it off, let the screen go off, wait 20 s, `adb shell reboot`; five times. Then five with Wi-Fi still on, as an update does it. Someone must be there to force a restart. | It comes back each time. | **Hung once, 12-23 22:17**: USB went, the panel stayed lit on the Wi-Fi page, a forced restart was needed. Cinder's log ends idle with no fault. **Cause found and forced, 12-23 22:54:** not Wi-Fi. Sony's `icx_pm_helper` driver removes its `/sys` files at shutdown while holding the lock each of them needs, and Cinder read one of them once a second; a read at that moment stops the restart for good. A test program that reads the file in a loop hung the first restart it tried, and the kernel's own trace shows both sides waiting. Cinder now reads it only while the wakelock is released (0 reads in the simulator, 299 in five minutes before). Eleven restarts without a forced collision came back. With the cable out it slept 8 h in RAM and came back (12-24, log `resumed from RAM`, no fault after). **Kernel patch 0012**, booted from memory: with the file read without a pause, the installed kernel hung 2 of 2 restarts and the patched one came back 3 of 3. Not installed on a player yet. |
| 72.71 | About, and a bug report | Settings ▸ About: compare Options installed with `cinder_components.conf`; open Licences; Save a bug report, then look at the folder on a computer. | The count is right; the row says Saving, then where it went; the folder holds the logs, `info.txt` and what the kernel allows, with no song names or addresses. | **Pass 12-23**: 18 options, as the file says; Licences opens and scrolls; the report held both logs, the kernel log, the last crash log, the restart reason and `info.txt`, with no song, path, address, network name or serial number. |
| 72.72 | Night follows Brightness, v0.5 | Night on, dark room. Step Brightness from 1 to 5 in Settings ▸ Look, then in the pull-down. Also in Paper Soft, and with a deep blue accent. | Each tap shows at once. Step 1 can still be read, words on the accent are not brighter than the rest, and day looks unchanged. | **Part pass** 12-24, Big, in the pull-down: each tap shows at once, the brightest pixel is 15, 37 and 71 of 255 at steps 1, 3 and 5, day is as before. 12-25: Paper Soft steps the same (16, 40 and 77 of 255). With a violet accent, words on the accent are white at 32, 75 and 146: brighter than the rest, and as dark as they can be and still be read on that colour. Open: by eye in a dark room. |
| 72.73 | Covers after a skip, v0.5 | Play an album and skip four times, then skip to another album. Look at the Shelf's pins too. | On one album the cover never changes. Another album shows its cover at once, a little soft, then sharp. | **Pass** 12-24: two skips inside an album kept the sharp cover, an album already seen came up sharp, and one returned to came up soft, then sharp. The Shelf's pins not looked at. Before the fix a plain stand-in showed for 2.0 to 2.6 s. |
| 72.74 | A scroll that starts on a slider, v0.5 | Alarm on. In Settings ▸ Clock, Sound and FM drag the page up with the finger starting on a slider; then slide one, and tap one. | The page scrolls and glides, and the slider keeps its value. Sliding and tapping still set it. | **Pass** 12-24 on Clock and alarm: the page moved and the volume stayed at 40; a slide set 82, a tap 110. Sound and FM not tried. |
| 72.75 | No freeze while the library is checked | Rebuild the library in Settings (or `tools/devctl.sh cmd rescan`), then scroll the Library for two minutes. `python3 tools/daylog.py DIR --no-pull` after. | No `stall: loop pass` over 100 ms while `rescan:` lines are written, except where a list is rebuilt once. | **Pass** 12-24, 5,155 songs: two stalls, 105 and 162 ms, each as the list was rebuilt. Before: 19 of 270 to 620 ms in two minutes (the owner's log). Host: selftest `db_content`, scenario `rescan-draws`. |
| 72.76 | Back from the left edge | Swipe in from the left edge with a short thumb movement, ten times, on lists and Now Playing. | Each goes back. No song is queued or skipped by one. | **Part pass** 12-24: 72 px from the edge goes back from the Library, with nothing queued. Open: ten by thumb. Before: 14 swipes in four minutes stopped at 70 to 98 px of the 100 needed. Host: scenario `edge-back`. |
| 72.77 | Not saved, said and tried again, v0.5 | Back up first. Fill `/contents`, then like, rate, bookmark and keep two songs together. Free the space, touch nothing for 15 s, restart. | Each says it is not saved. After the restart all four are there. | **Pass 12-25.** 12-24: with those three files blocked (not a drive that is really full), a like, a rating and a pair each said so, and were in their files within 14 s of unblocking, untouched; the log has one line for it, not one every ten seconds. A bookmark did the same later that day. 12-25, with `/contents` really full (0 bytes free): a like, a rating and a pair each said "Not saved: the storage is busy or full", and all three were in their files 25 s after space was freed, untouched, and still there after a restart. (The bookmark goes the same way as the pair; tried only with its file blocked.) |
| 72.78 | A backup put back stays back, v0.5 | Copy the player's files with Flint. Change a bookmark, a kept-together pair, a radio station and a theme; put the copy back over USB; disconnect; make one more bookmark. | The old four are back without a restart, and the new bookmark did not undo them. | **Part pass** 12-24: an older pair, station list and theme, written to the drive during a USB storage session, were there after Disconnect; the older pair showed in Up Next without a restart, and a new pair joined it. Later that day a bookmark deleted on the player and put back over USB was there after leaving USB storage, without a restart, and a new one joined it. Open: the same with Flint doing the copying |
| 72.79 | AAC on headphones that refuse a song's rate (#73) | AAC chosen. On AirPods: a 44.1 kHz song, then a 48 kHz one, then 44.1 again; compare the speed with the jack. On headphones that accept (XM4): the same. Note the Bluetooth service's processor time while converting. | Right speed and no clicks on both. On AirPods the log says `converting`; on the XM4 it does not. | |
| 72.80 | How fast each shared theme draws, v0.5 | `tools/devset.sh` or the picker for each theme, then the same six flings in Songs. | No theme much slower than Cinder. | **Pass** 12-25, all 12 shared themes and Cinder, Cinder Soft and Paper Soft: 4.9 to 5.7 s of processor time for the six flings, 3 to 13 slow frames, worst 67 to 98 ms. Cinder itself: 5.0 s, 8, 98 ms. |

### v0.5 rows still open, by what they need (12-25)

One sitting per line. The first line needs nobody at the player.

| You need | Rows |
|---|---|
| The player and a computer | 51.96, 51.97, 57.1–3, 61.7, 72.36, 72.38, 72.52, 72.53, 72.56, 72.65 (AirPlay), 72.78 (with Flint); by night and other themes: 72.29, 72.72; finish 72.5, 72.6, 72.11, 72.13 (v0.4), 72.23 |
| Wired headphones, ears and a hand | 51.90, 51.92, 61.1–4 (the cord is the aerial), 62.4–8, 65.1, 65.3–5, 65.8–13, 72.28, 72.33, 72.54 |
| Bluetooth headphones | 61.5, 64.4, 65.2, 72.10, 72.15, 72.34 (and a wired pair), 72.63 (two pairs) |
| A phone | 64.1, 71.5 (iPhone), 71.6, 71.6a, 71.6b, 72.14, 72.61 (or a computer's browser), 72.44 |
| A computer playing sound to the player | 72.44, 72.48 |
| An album with a `.cue` | 72.19 |
| An amplifier, Sony's 5-pole headphones, or the SD card out | 51.91 · 65.6 · 72.7, 72.30, 72.35, 72.37 |

63.1–5 (crash recovery) are read from a fault that happens by itself, never forced.

## 73 — 2026-12-25 — song names in Arabic, Hebrew and Devanagari

Only a player can show these. Install with the three song-name boxes ticked, and have a few songs named in each script.

| # | What | Do | Expect | Result |
|---|---|---|---|---|
| 73.1 | The first Arabic page | Restart, then open a list with Arabic names at once. Then Hebrew and Hindi. | Letters joined, Arabic and Hebrew right to left, no visible wait. No "not used" line in `cinderhome.log`. | **Pass** 12-25, test songs with the three boxes on: letters joined, right to left, mixed titles in the right order, in the list, compact and grid layouts, Up Next and Now Playing, at Big and Huge. The first page of a new script took 72 to 174 ms once. No "not used" line. Found and fixed: in Compact, the dot between song and artist stood on the far side of a right-to-left artist. |
| 73.2 | Long names scrolling | A long Arabic or Hebrew title on Now Playing, at Big and Huge; then six flings through Songs with names in each script. | The title starts at its right end and scrolls; flings are as smooth as with Latin names. | **Pass** 12-25: a long title starts at its right end; six flings through Songs drew full frames in 14 ms, as with Latin names. |
| 73.3 | Memory | Read the memory line in the log before and after pages in all three scripts. | A few MB more at most, and it stays there. | **Pass** 12-25: 57.9 MB with nothing ticked, 59.0 MB with everything ticked and all three scripts shown. |
| 73.4 | Start-up time | Time a cold start with all three boxes ticked, and with none. | No difference you can see. | **Pass** 12-25: first picture after 0.65 s with nothing ticked, 0.64 to 0.81 s with everything. With the menus in Chinese 0.89 to 0.94 s, out of a 17 s start. |
| 73.5 | A dev install, and the library missing | `tools/cinder-install.sh` with a new build; then remove `/system/vendor/cinder/parts/libcinder_shape.so` and restart. | The dev install replaces the library (no "another version" line). Without it Cinder starts and those names draw as with nothing ticked. | **Part pass** 12-25: library missing, and library damaged: Cinder starts, those names show boxes, one line in the log for the damaged one. The same with a cut Arabic font, a damaged Hebrew one, a missing Hindi one and damaged Chinese words (English menus). Left: a dev install over an older library. |
| 73.6 | Unticked again | Install with the three boxes off. | `/system/vendor/cinder/parts` holds none of their files. | **Pass** 12-25: the installer's lines run on the player in a scratch folder: everything ticked 26 files, Hebrew alone 3, the defaults 17, nothing 0. |
| 73.7 | A serif theme at Big | A theme with `type.font = serif`, Songs at Big, an Arabic title over an artist with accents (Å). | The tails may just reach the accents (1–3 px in the pictures): acceptable, or worth moving the line. | |

## 74 — 2026-12-25 — fonts for themes

Only a player can show these. Have a theme with `type.font = serif` in `cinder_themes`.

| # | What | Do | Expect | Result |
|---|---|---|---|---|
| 74.1 | An update from the player, box never seen | On a player installed before this release, update from the player itself, then pick the serif theme. | The theme draws in serif; `/system/vendor/cinder/parts` holds 17 `.ttf` theme fonts; no line about them on the theme page. | |
| 74.2 | Unticked | Install with "Fonts for themes" off, restart, pick the serif theme. | Words draw in the normal font, nothing cut or overlapping; Look ▸ Theme says the font needs the box; one "not installed" line a file in `cinderhome.log`, none repeating. | **Pass** 12-25 with the fonts taken off the player: Magazine draws in the normal font, the note is on Look ▸ Theme under the tiles, one line a file in the log. Your own `cinder_font.ttf` was used in place of the missing one. |
| 74.3 | Stays off | Update from the player after 74.2. | The fonts are still not installed. | |
| 74.4 | First page in a theme face | With the box on, restart with the serif theme chosen. | No visible wait before the first page. | **Pass** 12-25: Magazine chosen, no wait; all 12 shared themes drew in their own fonts from the files. |

## 75 — 2026-12-26 — v0.5.0-rc2: a darker night, and fixes from rc1

| # | What | Do | Expect | Result |
|---|---|---|---|---|
| 75.1 | How dark the backlight goes | `cinder-power night1` to `night5` at night, reading register F400A0A0 | 4, 8, 20, 45, 101 of 1024, steady and readable; refused by day | **Pass** 12-26: the owner saw every step from 101 to 4 steady, twice; the helper set all five, answered 7 by day, and waited while the screen slept |
| 75.2 | Night in use | A night or two with Night on: change Brightness, let the screen sleep and wake it, open the pull-down | Darker than rc1 at every step but the fifth. No flicker. At a wake Sony's level may show for a blink | |
| 75.3 | Night ends | Night until a time a few minutes ahead, screen on; then the same with it off | The day level comes back, at once or at the next wake | |
| 75.4 | A swipe taken back | Swipe a song right, hold, bring it back, let go. The same from the left edge | Nothing plays, nothing is queued, no Back | **Pass** 12-26: a song in Songs and one in Search, dragged out and back; queue and song unchanged. The left edge is run in the simulator only. |
| 75.5 | The playing song tapped | Play an album, queue two songs, tap the playing song in the album | It plays on, Up Next is unchanged, no message. Paused, it plays | **Pass** 12-26 in Songs: one song queued, the paused song tapped; it played on, Up Next unchanged, no message |
| 75.6 | Pins after a rebuild | Pin a song's place, rebuild the database with Cinder stopped, start | The pin opens the same song | |
| 75.7 | The update's bar | Update over Wi-Fi from the player | "Downloaded, x of y MB" grows until Unpacking | |
| 75.8 | Day's lowest step | Brightness 1, then 2, by day; let the screen sleep and wake it at 1 | 1 is clearly darker than 2 and stays so after a wake; register F400A0A0 reads 0x3C at 1 | **Pass** 12-26: 0x3C at step 1, 0x6E at 2, 0x94 at 3; 0x3C again after a wake. At night 0x4, 0x8, 0x14, 0x2D, 0x65, and 0x4 after a wake |
| 75.9 | Swipe in Search | Search, hide the keys, swipe a song, an album and an artist, both ways; Undo | Each slides and queues as its Library row does; Undo takes it back | **Pass** 12-26 for a song and an artist, to the right, and Undo. An album and the left swipe are tested on the PC |
| 75.10 | Side bar at once | Open Songs, drag from the right edge without scrolling first; then tap there before any scroll. The same in a long album | The drag brings the bar in and moves the list; the tap opens the row's menu | **Pass** 12-26 in Songs. A long album is tested on the PC |
| 75.11 | Add to playlist | Open it with several playlists; add a song to an old one and open it again | Covers and dates are right, the list just used is first, New playlist opens the keyboard | **Pass** 12-26 for covers, dates and order. Adding a song was not tried, to leave the playlists alone |
| 75.12 | Check now | Settings ▸ System ▸ Updates, "Check when Wi-Fi connects" off, on Wi-Fi: tap Check now | "Checking…" for a few seconds, then the newest or a newer release. Before the fix it stayed there | |
| 75.13 | Likes import replaces | Like a song on the player, then put a likes import from the computer on the drive without that song, and one song on the card; open Library ▸ Liked. Do it once with the card out | The song left out is no longer liked and the rest match the import. With the card out, likes for its songs are there again when it is back | |
| 75.14 | A book after shuffled music | Shuffle and Repeat all on, play music; resume a book, let a chapter end; play music, then carry on with the book from the Shelf | Chapters in order, Shuffle and Repeat off, the last chapter ends the book and marks it finished. Repeat one stays if it was on | |
| 75.15 | Swipes to every place | Settings, Controls: set Swipe up to Bluetooth, then Folders; the same for down | Bluetooth opens with its paired list filled in; Folders opens the Library on Folders. Back returns |**Pass** 12-27: up to Bluetooth (the log reads the paired list again), down to Folders, Back from both. The other places by test only |
| 75.16 | Audiobooks in the Library | Library, tap its name, tap Audiobooks; with Folders on, the same at Huge | The Audiobooks screen; Back returns to the Library | **Pass** 12-27 at Big with Folders off: listed last, opens. With no books it says how to add them. Huge remains open. **Retested 12-30** on A55 rc4 dev, Big, Folders off. The Library name menu listed Audiobooks, opened the empty LEARNING instructions and returned to Songs. Places also listed Audiobooks. |
| 75.17 | Folders into a playlist | Library ▸ Folders: hold a folder, tap a second one, Add to playlist, choose or make a playlist. Then hold a folder and press Back | Both show ticks and the buttons count them. The playlist holds every song below both, in the list's order. Back ends the picking and stays on Folders | **Pass** 12-27: two folders (12 + 15 songs) into a new playlist, in order; then the whole of the player's own memory with its subfolders into the same one, no song twice; Back. The SD card's 5,014 not tried |
| 75.18 | Library layouts | Settings ▸ Look ▸ Library: each of Tabs, Tabs below, Front page, Slim, at Big and Huge; scroll Songs, open an album, come back | Every button answers where it is drawn; no stutter when scrolling; the A–Z bar lands on its letter. Name is as before | **Pass** 12-27: all five drawn at Big and Huge, buttons tapped at Big. Nine flings through Songs cost 305 to 318 processor ticks in the new layouts, 333 in Name. A–Z drag in Name and Tabs |
| 75.19 | Lists shown and ordered | Lists: hide one, turn Genres and Recently added on, drag one by its grip with a slow and a fast finger | The row follows the finger; the page does not scroll under it; Library shows that order after a restart | **Pass** 12-27: tapped off and on, dragged at Big slowly and at Huge fast; the order was there after a restart. As the theme has it gives the theme's back |
| 75.20 | Genres and Recently added | Open Genres, one genre, Back; open Recently added after copying new music | The genre's songs; Back returns to the genre list where it was; the new songs are first | **Part pass** 12-27: 112 genres A to Z, a genre's 44 songs, Back to the list. New music was not copied |
| 75.21 | The front page and books | Front page: each card and Back; a recent cover. With Audiobooks: Resume on the book card | The list opens and Back returns to the front page; Resume plays the book where it was | **Part pass** 12-27: cards, Back and a recent cover. No book on the player to resume |
| 75.22 | An artist's albums by year | Library ▸ Albums ▸ Sort ▸ Release date, then open an artist; Reverse; then Title | Newest first, oldest first, A to Z; playing the artist follows the list | **Pass** 12-27: three albums of one artist, all three orders. Playing the artist by test only |
| 75.23 | Start on ▸ Last screen | Settings ▸ Playback ▸ Start on ▸ Last screen. Restart from the Library scrolled down, then from Now Playing | The Library at the same place; then Now Playing | **Pass** 12-27, both |

## 76 — 2026-12-27 — v0.5.0-rc4: themes with pictures, and less memory

| # | What | How | Expect | Result |
|---|---|---|---|---|
| 76.1 | Less memory | After a restart: `VmRSS` and `VmHWM` of `cinder-home` at rest, after scrolling Songs, and with the screen dark | Well under rc3's at each; scrolling takes no more processor time | **Pass** 12-27: at rest 64.3 → 48.1 MB, after Songs 64.4 → 48.3, dark 51.8 → 34.5, most ever 70.7 → 57.0. Three flings through Songs 5.0 s of work → 5.1 |
| 76.2 | A Cassette theme | Look ▸ Theme ▸ Cassette Clear; play, pause, skip with the piano keys, lock and unlock | The reels turn only while a song plays; each key goes down under the finger and does what it says | **Pass** 12-27: reels turn only while a song plays, each key goes down while it is on and does its job, the same after lock and unlock. How a key feels under a finger is the owner's to judge |
| 76.3 | A Winamp theme | Winamp Ember; drag the song and volume bars, scroll its list and tap a song | The bars follow the finger, the list scrolls and the tapped song plays | **Pass** 12-27: the volume and song bars follow, a 38-song list scrolls to its end and stops there, a tapped song plays |
| 76.4 | A skin and a tape of your own | Copy a `.wsz` to the player and a tape to `cinder_cassette/tape`; pick each under Look ▸ Theme. Then a damaged one | Each is worn within a second or two, music does not stutter; the damaged one shows the theme's own pictures and says so | **Pass** 12-27: a skin and a tape made for the test, each worn within 2 s while music played; a cut-off skin and a cut-off tape showed the theme's own pictures, and the page said so for the skin |
| 76.5 | Theme pictures over a night | A Cassette theme with Night on, then off; screen off and on while a song plays | Dimmed as covers are; back at once after a wake | |
| 76.6 | The Library's place | Sort Songs by artist, scroll down, let the screen turn off by itself, restart | The Library opens on Songs, by artist, at the same song | **Pass** 12-27: sorted by artist, scrolled, dark by itself, restarted: the same list, order and song |
| 76.7 | Themes bundle | Install without the box, then with it | Without: none of the bundle's is listed, and a Cassette theme in use becomes Cinder's. With: all are back | |
| 76.8 | Back to the themes | Look ▸ Theme, scroll down, tap a theme: let the 15 seconds run out; again with Go back; again with a swipe back; again with Keep | The theme page is there again where it was, each time; after Keep, Now Playing stays | **Pass** 12-27: after 15 seconds and by a swipe back the themes were there, scrolled where they were; Keep stayed on Now Playing. Go back is tested on the PC |
| 76.9 | Text size by theme | Cinder Small, then Cinder Medium, at Big and at Huge: Songs, an album, Settings, Search, Up Next | Smaller letters and lower rows everywhere, nothing cut, rows still easy to hit | **Pass** 12-27: Small at Big and Huge, Medium at Huge, in Songs, Settings, Search, Up Next and Places: nothing cut. The one-line song rows keep their height, which is already the least a finger can hit |
| 76.10 | Reels cost little | `top` for `cinder-home` while a Cassette theme plays, screen on | Well under the 46 % of a core it took when the whole page was redrawn | **Pass** 12-27: Cassette Clear 45.8 % of a core → 18, then 16 with faster blending, Cassette Deck with its visualiser 26, Winamp Ember 32 while its title slides; Cinder 5 |
| 76.11 | Theme memory | Note `VmRSS` of `cinder-home`, wear twelve themes with pictures one after another, then Cinder; note it again | Within a few MB of the start | **Pass** 12-27: 34.1 MB, then 35.3 after twelve switches among the Cassette, Winamp and Vinyl themes; never over 41 |
| 76.12 | A likes import, good and damaged | Put a likes import with one row that has no tab on the drive, restart; then the whole list with one song less | Damaged: likes unchanged, the file still there, the log says why. Good: one like less, the file renamed `.done`; like a song and restart: it is still liked | **Pass** 12-27: 193 likes, the damaged file refused and left, "a row is damaged" in the log; the good one made 192 and was renamed. The like after it is tested on the PC |
| 76.13 | Shortcuts past the front page | Library layout Front page: open Folders by the swipe on Now Playing, and a list pinned to the Shelf. Then leave the Library from inside a genre and come back | Folders and the list open, not the front page; coming back opens the front page | **Pass** 12-27 for Folders by the swipe, All albums and Liked from the Shelf, Back from each, and a genre left. The back arrow in Folders opened the list picker; fixed the same evening |
| 76.14 | Big Art Tidy | Pick it at Big and at Huge, by day and at Night; tap Shuffle, Repeat and the heart | Four icons in the bottom bar; Shuffle and Repeat beside the play buttons, the heart beside the title; each does its job | **Pass** 12-27: both sizes, day and Night; Shuffle, Repeat and the heart each do their job |
| 76.15 | Taps on what lies over the cover | Big Art, then Big Art Tidy and Poster at Huge: tap the title, the heart, then the bare cover | The title opens the song's menu, the heart fills, only the bare cover swaps to the visualiser | **Pass** 12-27 in Big Art Tidy at Big. Big Art and Poster: the PC's test only |
| 76.16 | Theme variations | Look ▸ Theme: tap Winamp, then a variation; let the 15 seconds run out, again with Go back and a swipe back; then Keep one. Again under Theme at night, and at Huge. Wear a `.wsz` skin on Winamp Pocket | One tile a family with its number; the sheet is there again after each way back, gone after Keep; each variation draws as the theme of that name did; the skin goes on | **Pass** 12-28: page, count and sheet; time out, Go back, Back and Keep; the night page; Big and Huge. The skin on Winamp Pocket: the PC's test only |
| 76.17 | A damaged index and a settings file from Windows | Overwrite three pages in the middle of `/db/cinder/library.db`, and add a comment with a Windows-1252 letter to `cinder_settings.conf`; restart; change a setting | The log says the index is damaged and starts it again, and every song is there; the setting is saved and the other lines are as they were | **Pass** 12-28: rebuilt in 36 s, 5155 songs; volume saved, nothing else changed |
| 76.18 | A USB hand-over that is refused | "When a cable is in" on Use as USB storage; start an FM recording, then connect to a computer. Stop the recording and replug | One attempt, the recording goes on, and Play works afterwards; after the replug the drive is on the computer | |
| 76.19 | A damaged page in Sony's library | Overwrite one leaf page of `object_body` in `/db/MTPDB.dat` (keep a copy on the PC), restart | The log says the store was damaged and the snapshot was restored; both files are what they were, every song is there | **Pass** 12-28: noticed 2.5 s after the start, `MTPDB.dat` byte for byte the good copy, 5155 songs |
| 76.20 | Always a way to Settings | Settings ▸ Controls: press − until it stops. Then wear Bare and tap the foot of Now Playing, then set Adjust ▸ Cover to Crop and tap each toolbar button. Then Settings ▸ System at Huge: tap the last visible sliver of Reset settings once | Places or Settings stays on the bar; Bare opens Places, and with the cover cropped each button does its own job; the page moves so the whole question shows (do not tap again) | |
| 76.21 | Cinder Tiny | Look ▸ Theme, Cinder's variations: Cinder Tiny, then Small and Medium, at Big. Look at Songs, Now Playing, Up Next and Settings, by day and at night | Three clear steps under Big; Tiny can still be read and its rows still be hit; nothing is cut | **Partial 12-30** on A55 rc4 dev. Size offered Big (130%) and Huge (150%). At Big by day, Now Playing showed distinct Tiny, Small and Medium previews and Go back restored the starting theme. The other screens, row taps and Night remain open. |
| 76.22 | Two-Tone's lists | Wear Two-Tone by day: Songs, an album, the lock screen | Every title can be read down to the foot of the page; Now Playing still has its navy half | |
| 76.23 | Many themes | Copy 100 theme folders to `cinder_themes` (copies of one, each with its own folder name), wear one of them, restart; note the time to Now Playing and `VmRSS`, then again without them. Open Look ▸ Theme and scroll. Plug in the cable, use the drive, unplug | The same start and memory within a second and a few MB; "Loading…", then every tile; the page scrolls smoothly; the 128 limit is named for the ones left out; the worn theme is still on after USB | |
| 76.24 | Pictures at night, and Big Art | Stickers and Vinyl Single at Night in the dark; Big Art with a white cover | The stickers and the record's label are as dim as the cover; title and artist can be read | **Partial 12-30** on A55 rc4 dev at Big by day. Nocturne Big and Terminal Big filled the width. Big Art Tidy moved Shuffle and Repeat beside playback. A bright lower cover left little contrast behind the title in Tidy. Check the base theme and Night separately. |
| 76.25 | Brightness on the way to stock (#83) | Night on. (a) Settings ▸ System ▸ Boot to stock. (b) Back in Cinder, screen off with Power, then restart into stock through the cable (`cable_escape_off` removed). Then with a 30 s screen timeout: plug into a computer, wait a minute, eject and unplug. Then restart in Night and switch to Day | Stock is lit both times; for (b) `/data/cinder/cinderhome.log` holds `SetLCDBacklightBrightness(2)` near `stock-eq`. The screen stays on 30 s after USB storage. Day is as bright as before the restart | |
| 76.26 | Free space of a big SD card (#83) | With an exFAT card full of music: Settings ▸ System ▸ Storage ▸ Use as USB storage, copy a few albums to the card, eject; Cinder comes back on Storage. Scroll there for a minute while Sony's scan runs. Then take the card out and put it back | No freeze and no restart; the SD card's bar shows the new free space within a few seconds of the card answering; it goes and comes back with the card; the log has no `WATCHDOG` line | |
| 76.27 | AAC after a pause and a skip (#73) | AirPods on AAC, a 44.1 kHz song: play, pause 10 s, play on for a minute; skip twice; pick another song while one plays. Then the same on headphones that accept (XM4, CMF) | Right speed and no silence every time. With AirPods `/tmp/cinder_aac.log` says `the headphones refused a new rate: the link stays at 48000 Hz` and `converting` at each start; with the others neither line | |
| 76.28 | Audiobooks in Folders (#76) | Settings ▸ Library ▸ Audiobooks in Folders says Play as audiobooks before you touch it. Library ▸ Folders ▸ LEARNING: open a book, Resume. Then Play as music: open the same folder, Shuffle on, tap a chapter, swipe one to Up Next, open its •••. Shuffle all from the top folder. Then Off | As audiobooks: the book's own page, in order, your place kept, and Shuffle says why not. As music: the folder's files follow Shuffle and Repeat. Shuffling the music never plays a chapter. Off: LEARNING is gone from Folders at once | **12-30, rc4 dev** on A55 with the component installed, Folders disabled and no saved book choice. The book choice read Off, as in rc4. Main changes the default to Play as audiobooks. Retest there with Folders enabled and a book on the drive. Both LEARNING folders were empty. |
| 76.29 | A new install with the usual options | On stock 1.02: install with the window and change nothing on the options page. Play a song for 5 s, restart twice. Join Wi-Fi; play over Bluetooth with AAC; open Search and Audiobooks. Then Update from an older install whose saved choices have Wi-Fi off | Every option marked on works after both restarts. The Update opens with Wi-Fi off and nothing new ticked | |
| 76.30 | ReplayGain under Repeat one | Sound ▸ Even the volume at Tags, Repeat one. Queue a quiet-tagged song before a loud-tagged one and let the first go round twice; then press Next | The second time round is as loud as the first, with no step; the log shows the wrap as `sequence(2,0)` or not at all. Next may play its first second at the last song's level, then its own | |
| 76.31 | USB storage refused says why | Start an FM recording, plug into a computer and tap Settings ▸ System ▸ Storage ▸ Use as USB storage | "Stop the FM recording first" shows, and the recording goes on | |
| 76.32 | SBC's clock (#73) | Bluetooth ▸ Debug log on, connect with **SBC**, play a 44.1 kHz song for 20 s, then the same with SBC XQ; run `analysis/tools/a2dp_timing.py` on the capture. Listen on the XM4 and the CMF. On AirPods if someone has them | RTP time advances 44100 a second (it was 176400). Sound as before on headphones that worked. On AirPods: sound at all | |

## 77 — 2026-12-30 — NW-ZX300 on Walkman One, tester rows

Results are from one 64 GB ZX300 on Walkman One 3.02, installed over adb with only `power`, `msc` and
`umount` ticked. The builds were the port on `d6f50d71` (2026-12-28) and on `40d15595` (2026-12-30). The
later one was started, played a song and gave 77.15; every other result is from the earlier one.

| # | What | How | Expect | Result |
|---|---|---|---|---|
| 77.1 | What the player calls itself | Read-only, over adb: `getprop ro.model.number; getprop ro.product.board`, and the same two lines in `/system/build.prop` | `NW-ZX300Series`, with `BBDMP2_linux` (Walkman One) or `BBDMP3_linux` (stock). Any other pair makes the installer refuse | **PASS on Walkman One** 2026-12-28; its kernel is configured for `BBDMP3_linux`. A stock ZX300 has not been read |
| 77.2 | Install with the installer | After a full backup: the installer's window with its usual options, Walkman One package. Compare `mmcblk0p8` before and after | The log says `model: zx300`, `skipped` for every option left out, and `volume curve: region`. `/system/vendor/cinder/bin` has no `cinder-kernel.sh` and no `cinder-bootimg`. The boot partition is identical | Open. The script itself has installed over adb, with those options already unticked; the boot partition was not compared |
| 77.3 | The options let through | Clock, battery detail, Search, Audiobooks, previews and scrobbling ticked: set the clock, open each screen | As on an A50. If the ZX300 has no `/proc/regmon/bq24262`, the battery page shows less and nothing else changes | Open: none has run on a ZX300 |
| 77.4 | First run | Screen, touch in all four corners, side buttons, Hold, five minutes of use | Nothing stuck, the bad-boot counter back at 0 | **PASS** 2026-12-28, the counter cleared 9 to 11 s into the boot |
| 77.5 | The way back to Sony's player | With the cable in, restart; without it, press POWER once or twice while the logo shows; then Settings ▸ System ▸ Boot to stock | Sony's player every time | **PASS** 2026-12-28 for the first two; Boot to stock was not tried |
| 77.6 | The 4.4 mm jack | Screen on, play on 4.4 mm; pull the plug; put it back; play; then put a 3.5 mm plug in beside it and take that one out | Sound on 4.4 mm. The log says `jack: balanced headphones in (4.4 mm)` and `headphone amp item 2`. Pulling 4.4 mm pauses within 2 s; the 3.5 mm plug changes nothing | **Partly** 2026-12-28: sound, both log lines and the pause, with FLAC and DSD. A 3.5 mm plug beside it was not tried |
| 77.7 | What the switch reads | `cat /sys/class/switch/cxd3778gf_h2w/state` after each step of 77.6 | 4 with the balanced plug in, 3 after it comes out, 0 or 2 for a 3.5 mm plug | 0, 2 and 4 were read 2026-12-28; the 3 was not |
| 77.8 | Unplugging in the dark | Play on 4.4 mm, screen off for 20 s, pull the plug, wait 20 s, screen on | Paused before the screen comes on. Sony's own player saw a 4.4 mm plug go in only after a wake, because the codec driver sleeps in stage 1 | **Partly** 2026-12-28: it was paused when the screen came on; when it paused was not seen |
| 77.9 | The linear amplifier option on 4.4 mm | Sound ▸ Linear headphone amplifier on with the balanced plug in, play; then move to 3.5 mm | 4.4 mm plays on; the 3.5 mm jack gets the linear amp | Open. Covered by scenarios `jack-btl-stays` and `jack-linear-amp` |
| 77.10 | Native DSD, switch never touched | A DSD64 `.dsf` on 3.5 mm, then on 4.4 mm, in Sony's player and in Cinder; read `/proc/asound/card0/pcm*p/sub0/hw_params` | The same in both players: Cinder sends nothing until its switch has been on | **PASS** 2026-12-28: `DSD_U8` 88200 on `pcm2p`, both jacks, both players. The mode reads 1 and `persist.sys.sony.icx.sehp.dsd` is 1; `se_hp_dsd_native_enabled` reads back 0 all the same, as on the A50 (44.3) |
| 77.11 | The native DSD switch, on and off again | Settings ▸ Playback ▸ Play DSD natively on, then off; start the same `.dsf` again on each jack, read the same files | Still `DSD_U8` on `pcm2p`. The log says `mode 1, 1 at start; 3.5 mm -1, 1 at start` | **PASS on 4.4 mm** 2026-12-28, with that log line. 3.5 mm was not tried |
| 77.12 | How loud native DSD is | The same `.dsf` on 4.4 mm at the same volume step, in Sony's player and then in Cinder | The same level: both use the table the boot script loaded | Open: one try gave no usable comparison |
| 77.13 | Sleep | Nothing playing, screen off, more than three minutes after the start; wake with POWER and with a side button | `codec: idle 30 s` and `suspend: idle 5 s -> early suspend`, and everything works after the wake | **PASS** 2026-12-28 for stage 1: five wakes, and 39 minutes dark with the deep-idle count climbing. Suspend to RAM was kept off (`/contents/cinder_no_ram_suspend`) |
| 77.14 | Suspend to RAM | Without that file: off the cable, nothing playing, screen off for an hour; then POWER | It wakes, and plays. If it does not wake, hold POWER until it restarts, and put the file back | Open: never run on a ZX300, and on by default |
| 77.15 | Bluetooth | Pair headphones, play for ten minutes with the screen off, then a 4.4 mm plug in and out while they play | As on an A50; the plug changes nothing while the headphones play | **Partly** 2026-12-30: Technics EAH-AZ100 paired and played music. Linked on LDAC (`bt-sound: codec:0x02`), but slowly: pairing failed until 44 s after the radio came on and asked for the last device, and Connect waited 63 s behind the ladder's next request (`a connect is already on the air`), then linked in 3 s. Probably pages to other paired headphones that were not there; the log does not name the device. A dark screen and the plug were not checked |
| 77.16 | The same switch on an A50 | On an A50: headphones out while a song plays; Play DSD natively on, then off; Linear headphone amplifier on, then off | As before this change. After the off, the DSD line in the log reads `mode 2, 2 at start; 3.5 mm 0, 0 at start` on stock firmware, and may say `mode 1, 1 at start` on Walkman One, and a `.dsf` converts again (pcm4p) | Open |
| 77.17 | An A50 is still read as one | On stock 1.02 and on Walkman One: `ro.model.number` and `ro.product.board` in `/system/build.prop` as the updater mounts it, then install | `NW-A50Series` with `BBDMP5_linux` (stock) or `BBDMP2_linux` (Walkman One); the log says `model: a50`, and `kernel` and `llusbdac`, when ticked, go in. A player that reads anything else is refused | **Partly** 2026-12-30, NW-A55 on stock 1.02, read over adb: `NW-A50Series`, `BBDMP5_linux`, board number (`icx_bid2`) 0, and Sony's updater kernel has that number too; the installer's check, run on the player from adb, says `a50`. An install from a `.UPG`, and Walkman One, are open |
| 77.18 | The native DSD switch against the real service | After a restart, switch Play DSD natively on and off within a second or two, and again while music plays; read the log's `native DSD` lines | `at start` is the same in every line of one run, and a `.dsf` converts again on an A50 after off. A real half-failed write cannot be forced on a player; only the harness covers it | **Partly** 2026-12-30, NW-A55: on and off twice, `mode 2, 0 at start` in all four lines and both given back. Playing a `.dsf`, and switching while music plays, are open |

## 78 — 2026-12-31 — Vinyl characters send Sony's presets

| # | Test | Do | Expect | Fail means |
|---|---|---|---|---|
| 78.1 | **Each Vinyl character is heard** — DEVICE-UNVERIFIED | Headphones on the jack, ClearAudio+ and Direct off, a quiet acoustic track. Sound ▸ Vinyl on, then in Advanced go through Standard, Turntable, Arm Resonance, Surface Noise | Each differs from Vinyl off; Surface Noise adds crackle and hiss. The log's `fx-verify` line shows no `vinyltype` difference | No difference at all: note whether ClearAudio+ was on, and repeat row 26.5's `isproc` check for Vinyl |

## 79 — 2027-01-01 — Shuffle by page, Undo, Keep, hold to seek

| # | Test | Do | Expect | Fail means |
|---|---|---|---|---|
| 79.1 | **Shuffle does what its page says** — DEVICE-UNVERIFIED | Library ▸ Albums ▸ Shuffle, then look at Up Next; the same on Songs | Albums: each album whole and in order. Songs: single songs mixed | `shuffle_page()` in `lib_page_ui.rs` |
| 79.2 | **Undo on Up Next** — DEVICE-UNVERIFIED | Add, move and remove songs, then tap Undo until it is grey. Clear, let the song change, Undo | Each change comes back, and the music never stops or restarts | `queue/undo.rs` |
| 79.3 | **Hold ◁ ▷** — DEVICE-UNVERIFIED | In a song, tap each key, then hold each for 3 seconds; again with the screen off | A tap skips as you let go. A hold moves the time, and the song goes there once, without skipping | `hold_seek.h`; the log says what the keys sent |
| 79.4 | **Keep on the Shelf** — DEVICE-UNVERIFIED | Shelf ▸ hold a Carry on card ▸ Keep. Play four other albums, restart, carry on with it | It is still there with its pin mark, all its songs and the last place | `shelf5.conf` should hold `kept=1` |
| 79.5 | **The back arrow's words** — DEVICE-UNVERIFIED | Open an album from Now Playing, from Albums and from an artist | The words name the page the arrow opens | `back_words()` in `page_ui.rs` |
| 79.6 | **Audiobook pins keep your place (#94)** — DEVICE-UNVERIFIED | Use a chapter pin saved on rc3, then repeat with a new Now Playing pin after Resume from the Library's Audiobooks tab. Listen into a later chapter, pause, note the time and play music. Tap the pin, then Resume. | The pin opens the book page and leaves the music playing. Resume starts at the noted chapter and time, with later chapters in order. A music pin still plays from its pinned time. | Record the pin's build and both chapter numbers and times. |
| 79.7 | **Keep on the last song (#94)** — DEVICE-UNVERIFIED | With Repeat off, carry on with a kept album. Switch to another list 10 seconds into the last song. Carry on with the album again, let it finish and start another list. | The card stays marked Keep and resumes the last song at 0:10 with the full album in Up Next. After the song finishes, the card no longer appears. | Record the last reported position and duration and which list you switched to. |
