# Cinder documentation

Many files land in this directory over time, most of them dated audits. This index says which
one to open and, just as importantly, which ones are **history rather than current state** — several
were accurate on the day they were written and have been overtaken since. Where that is true it says
so on the row.

A tester with a model Cinder does not run on yet starts at [`MAP_YOUR_PLAYER.md`](MAP_YOUR_PLAYER.md).

The four documents that are always current live outside this directory:

| | |
|---|---|
| [`../README.md`](../README.md) | What Cinder is, and how to install it. |
| [`../RECOVERY.md`](../RECOVERY.md) | **Read before flashing anything.** No public DFU or EDL path exists for this device. |
| [`../cinder-home/STATUS.md`](../cinder-home/STATUS.md) | The feature matrix — current state, kept current rather than aspirational. |
| [`../VISION.md`](../VISION.md) | The living goals list and the rationale. |

---

## Where each thing lives

One home for each kind of fact; a copy elsewhere goes stale and is believed first.

| Question | Home |
|---|---|
| What is planned, and where can I help? | [`ROADMAP.md`](ROADMAP.md) |
| What comes next for v0.5? | [Looking ahead](PLAN_v0.5.md#looking-ahead) and the [feature map](PLAN_v0.5.md#feature-map-every-v04-feature-and-its-v05-home) |
| Work below the app: audio, Bluetooth, library index, boot | [`PLAN_hardware_first.md`](PLAN_hardware_first.md) |
| Anything that needs a player | [`DEVICE_CHECKLIST.md`](DEVICE_CHECKLIST.md) |
| What works today | [`../cinder-home/STATUS.md`](../cinder-home/STATUS.md) |
| What shipped | [`../CHANGELOG.md`](../CHANGELOG.md), before 0.4 [`CHANGELOG-0.1-0.3.md`](CHANGELOG-0.1-0.3.md) |

Every PLAN, SPEC and VISION file starts with a **State** line: live, reference, superseded, done or proposal,
and where its open items went.

## Live

| Document | What it is |
|---|---|
| [`ROADMAP.md`](ROADMAP.md) | **What is planned, and where help is wanted:** what is being built next, testers with a Mac, device tests grouped by setup, open research, other models and translations. |
| [`PLAN_v0.5.md`](PLAN_v0.5.md) | **Cinder v0.5.0 (2026-11-24).** A new app on the same shell: the redesign, drawing on its own thread with no stalls, and Themes v2 that let people design their own UI. Crates, threads, phases, release checks and the [listening features planned for v0.5](PLAN_v0.5.md#looking-ahead). |
| [`PLAN_v0.5_structure.md`](PLAN_v0.5_structure.md) | **v0.5's code before release (2026-12-23).** Each feature's state, drawing and taps in its own file, and checks for speed and size. |
| [`PLAN_hardware_first.md`](PLAN_hardware_first.md) | **Hardware is the only limit (2026-11-18).** What Sony's software still decides that the hardware doesn't, and the plan to take it back in phases: Bluetooth volume after a redial, battery, Cinder's own library index, Cinder's own decoder and playback engine, an own Bluetooth stack, boot time and memory. Each phase has its research, measurements and state. |
| [`PLAN_audio_unification.md`](PLAN_audio_unification.md) | **Every audio source on every output.** Library, soundscape, FM, the Bluetooth receiver and USB-DAC against the jack and Bluetooth: what each gets (audible test, sleep timer, mono, DSP, visualiser, volume), what changed 2026-10-04 and what is left |
| [`DEVICE_CHECKLIST.md`](DEVICE_CHECKLIST.md) | **The run sheet.** Every device-gated item in the project in one ordered list, safety rules first, with what a PASS looks like for each. If you have the player in your hand, this is the file. |
| [`DEVICE_TESTS.md`](DEVICE_TESTS.md) | The backlog of things only ears or a hand can settle, ordered by payoff. |

## Guides and formats

| Document | What it is |
|---|---|
| [`DESIGN_GUIDE.md`](DESIGN_GUIDE.md) | **Designing for Cinder.** The one guide for anyone making a palette, a mockup or a style: the device, the three layers (palette, style, accent), the screen's bands, colour tokens, type roles, touch targets, gestures, glyphs, Now Playing's must-haves, performance limits, and how to contribute. |
| [`PALETTES.md`](PALETTES.md) | Writing a palette: the colour keys, the readability rules the player enforces, and previewing one on a PC. |
| [`THEME_PICTURES.md`](THEME_PICTURES.md) | What a v0.5 `theme.conf` can put on Now Playing: pictures, turning reels, buttons, sliders, letters from a picture, a visualiser and a list. |
| [`SCREENSHOTS.md`](SCREENSHOTS.md) | Every screen in one gallery, rendered by `cinder-host`, plus the Windows installer. The README links here instead of carrying the tables. |
| [`MONO.md`](MONO.md) | **Mono, and why Cinder stands on its own.** What Sound ▸ MONO does, the install option that puts it in Sony's sound service, its safety, and how it led to Cinder needing nothing else installed. |
| [`COMPARE_cinder_sony.md`](COMPARE_cinder_sony.md) | **Cinder against Sony's firmware, in pictures:** what Cinder replaces, the effect chain by firmware, what Clear Bass does at the jack, what the effects cost the processor, and what Bluetooth costs during jack playback. Measured 2026-10-11 on one Walkman One player. |
| [`DEVICE_SHELL_GOTCHAS.md`](DEVICE_SHELL_GOTCHAS.md) | The device's busybox is not your shell. Written after an install reported success while doing three things wrong. Read before writing anything that runs on the player. |
| [`SHORTCOMINGS.md`](SHORTCOMINGS.md) | Standing reference: what is structurally weak about the project and its repository, with evidence per claim. Cited by section ID (A1, B1, D4…) from other documents. |
| [`BATTERY_BT.md`](BATTERY_BT.md) | Battery during Bluetooth playback: the measurement method first, then the finding. Written before any optimisation on purpose. |
| [`PLAYLISTS.md`](PLAYLISTS.md) | Playlists made on the device (`.m3u8` under `/contents`, negative ids). |
| [`TRACK_DATA.md`](TRACK_DATA.md) | Ratings, play counts and saved views: where each lives, and the two file formats (`cinder_stats.tsv`, `cinder_views.conf`). |
| [`LIKES_SYNC.md`](LIKES_SYNC.md) | The liked-songs device ⇄ PC contract, and the TSV format it crosses as. |
| [`BLUETOOTH_RECEIVER.md`](BLUETOOTH_RECEIVER.md) | The player as a Bluetooth receiver: how it works and what it needs. |
| [`STYLES.md`](STYLES.md) | Adding a v0.4 design style (Rust). v0.5's themes are files: [`PLAN_v0.5.md`](PLAN_v0.5.md#themes-v2). |
| [`TRACK_PREVIEWS.md`](TRACK_PREVIEWS.md) | Preview (Zappin): short samples of songs before choosing one. |
| [`LOCALIZATION.md`](LOCALIZATION.md) | Translating Cinder: the workflow and the font check. |
| [`RESEARCH_other_repos_backup_2026-10.md`](RESEARCH_other_repos_backup_2026-10.md) | **Other repos worth knowing, and a universal backup tool.** What the Walkman tuning guide, wbrt, the MediaTek flash tools and llusbdac offer Cinder (licences first), and a sketch of a cross-platform backup tool with a restore that checks the model and serial. README-level research; nothing was run on a device. |

## Reference — how the device actually behaves

| Document | What it is |
|---|---|
| [`baseline_v1.4.md`](baseline_v1.4.md) | The NW-A55 technical baseline, with explicit trust tiers per claim (`[Verified]` / inferred). The longest-lived document here. |
| [`AUDIT_2026-08-18_device_vs_sony.md`](archive/AUDIT_2026-08-18_device_vs_sony.md) | What the hardware can do versus what Sony's services expose. Prompted by the FM result: the chip could seek and measure signal; `TunerPlayerService` could not. |
| [`adb_setup.md`](adb_setup.md) | adb on the dev channel — fast iteration and reverse-engineering access. |
| [cinder-sony-analysis](https://github.com/superwilso/cinder-sony-analysis) | **Reverse-engineering without the player.** The Sony-derived material kept out of this repository: a scrubbed map of a running NW-A55 (services, sockets, kernel config, I2C, mixer), catalogues of the A50 and ZX100 firmware images (files, hashes, dependencies, every exported symbol), and the Clear Bass tables and decompilations. Regenerated with [`../tools/device_map/device_map.py`](../tools/device_map/device_map.py) and [`../tools/firmware_catalogue.py`](../tools/firmware_catalogue.py). |

## Built: how it was designed

| Document | What it is |
|---|---|
| [`SPEC_soundscapes.md`](SPEC_soundscapes.md) | Menu ▸ Soundscapes (2026-10-04): ten procedural ambient sounds, how each is made, where it plays (over library music through the mono shim, over USB-DAC and the radio, or on its own through the shell's player), the rule that music always gets the output back, and the tests. Device run: checklist §25. |
| [`SPEC_queue_v2.md`](SPEC_queue_v2.md) | Up Next v2 as a context chain — the design (revised 2026-09-22 after two reviews) behind Up Next as one list and the queue extras. |
| [`PLAN_pcm_visualiser.md`](PLAN_pcm_visualiser.md) | **The visualiser from the decoded audio.** PlayerService's PCM queue in `/dev/shm` is readable by cinder-home, so our own FFT can replace Sony's 12-band analyzer for library playback: the layout found, the safety rules (`pread`, never `mmap`), and the order. |
| [`PLAN_sound_2026-09-29.md`](PLAN_sound_2026-09-29.md) | **Sound settings.** Which levers change the signal (region table, volume curve, headphone amp, Sony DSP, tone table) and which don't (Walkman One's signatures and tuning), what the live codec tables hold, and the order: linear-amp listening test, then the curve decision, then decoding the tone and device-gain tables. |
| [`PLAN_sensme_sync.md`](PLAN_sensme_sync.md) | SensMe channels: where the analysis comes from, why tagging the copy on the player is the route, and the PC tool ([Flint](https://github.com/superwilso/flint)) that writes it. M0 device-proven; M1/M2 landed 2026-09-18. |
| [`PLAN_bluetooth_stack.md`](PLAN_bluetooth_stack.md) | Reaching the Bluetooth stack below Sony's services. Rewritten 2026-08-19 from measurement — the earlier route was wrong. |
| [`PLAN_walkman_one_parity.md`](PLAN_walkman_one_parity.md) | Feature parity with Walkman One, row by row, and what each gap costs. Its USB-DAC row ("recovered, not shipped") disagrees with `STATUS.md` and checklist 11.10 — see `AUDIT_2026-10-01.md` D3. |
| [`PERF_PLAN_2026-08-20.md`](PERF_PLAN_2026-08-20.md) | The remaining list-render cost, against measured `render_bench` numbers rather than estimates. Its P2/P3/P6-half landed; **P4 and P5 are still open** — see `AUDIT_BATTERY_PERF_2026-09-05.md` §B5, which also argues they should be re-costed after the compiler-profile change rather than taken at these numbers. |

## Superseded or done

Kept in [`archive/`](archive/) because code comments and other documents cite their sections. Nothing in
them is still to do except where their State line says so.

| Document | What it is |
|---|---|
| [`PLAN_v0.5_done_steps.md`](archive/PLAN_v0.5_done_steps.md) | v0.5's finished theme steps (T2–T5 and steps 3, 4) in full, moved out of `PLAN_v0.5.md`'s order table on 2026-12-09. |
| [`PLAN_big_view.md`](archive/PLAN_big_view.md) | **Big view**, v0.4's default size since 0.4.5: what one switch does, page by page. |
| [`PLAN_design_styles.md`](archive/PLAN_design_styles.md) | **Design styles.** Nocturne and Terminal for Now Playing (built 2026-09-29), the pure layout both draw and tap read, the contract every style passes, and the order for the rest: the kit, the header, Lock and Menu, the Library. |
| [`PLAN_skins.md`](archive/PLAN_skins.md) | Swappable UIs: palettes (done), then skins behind one layout contract — the coupling measured, the design, and the order. |
| [`PLAN_now_playing_layouts.md`](archive/PLAN_now_playing_layouts.md) | **Custom Now Playing screens, shared as files.** A bounded `.layout` format for Now Playing only (an exception to "skins only" that the owner has to accept), the checks the player applies, sharing through the community repo and Flint, and the order: Now Playing `LayoutMap` first. |
| [`PLAN_redesign_2026-09.md`](archive/PLAN_redesign_2026-09.md) | **The redesign ledger.** Every screen in the 2026-09 design handoff (Cinder, Flint, the installer) and every promised feature the handoff does not draw — the goals, Walkman One parity, the community's requests — each with a state and a phase. What landed first, and where the build departs from the mock on purpose. |
| [`SPEC_redesign_2026-09.md`](SPEC_redesign_2026-09.md) | The redesign's spec: the shared row / section / switch / chip anatomy, the tokens, and each screen's changes. `player/cinder-ui/src/kit.rs` is held to it. |
| [`PLAN_2026-09-14.md`](archive/PLAN_2026-09-14.md) | **The 2026-09-14 audit and forward plan** (its Part E order is superseded by `ROADMAP.md`). Every offline gate re-run against v0.3.4, what is open and in what order, the revised skins contract, and how the maintainer watch works. |
| [`PLAN_community_2026-09-23.md`](archive/PLAN_community_2026-09-23.md) | **What users reported and asked for** (GitHub #14/#16, the r/walkman thread): each bug with its root cause and state, the feature requests ranked, and the facts each reply needs. |

## Proposals nobody has decided

| Document | What it is |
|---|---|
| [`VISION_four_builds.md`](VISION_four_builds.md) | **Draft for selection (2026-09-21).** Cinder as a full firmware replacement: four builds, what can go in each, and the decisions the owner has to make. Nothing in it is decided. |
| [`SPEC_cinder_one.md`](SPEC_cinder_one.md) | **A proposal (2026-09-22), nothing built.** The concrete design behind `VISION_four_builds.md` §7's "Cinder One — yes or no?". |

## Audits

Each is a point-in-time pass with the tree SHA it was run against. Newer audits supersede older
ones where they overlap; the header of each says what it covers. The July to September 2026 ones are in [`archive/`](archive/).

| Audit | Scope | Standing |
|---|---|---|
| [`AUDIT_2026-12-22.md`](AUDIT_2026-12-22.md) | **Speed, v0.5 against its design, every v0.5 screen, and all the code**, before v0.5's release. The slow wake as the player falls asleep, words cut at Huge, edits lost during a library reload, songs renumbered by a rebuilt database, installs that could keep a cut-short file, and every parser fuzzed again. | **Most recent full pass.** §5 is the code findings and what is open. |
| [`AUDIT_2026-11-11.md`](AUDIT_2026-11-11.md) | **Stability, the network code, and what the hardware still offers.** Every gate re-run, the player probed over adb and over its own Wi-Fi, 2.4 million damaged files and answers through every parser (as 32-bit ARM code too), the C++ decoders under sanitizers, thirteen findings (nine fixed the same day: the Storage page losing the SD card, an update with no battery check, a skin and a font that could stop the player), and sixteen ranked openings: ReplayGain, crossfeed and a parametric EQ at the existing sound hook, a media-server browser, USB sound out (the kernel already has it). | §5 is the findings and their state, §7 the suggested order. |
| [`AUDIT_2026-10-18_sound_power.md`](AUDIT_2026-10-18_sound_power.md) | Every sound setting with its battery cost, as an inventory. | Starting inventory; figures cited by row. |
| [`AUDIT_2026-10-05_ponytail.md`](AUDIT_2026-10-05_ponytail.md) | **What can be deleted or merged**, all four repositories. Done: 13 dead FFI exports, 18 dead UI items, 15 dead audio shims, five hand-rolled saves without fsync routed through `write_atomic`, a test that never ran, the self-test list that had drifted to 13/12/11 across CI/build.sh/pre-push, and 9 build outputs untracked. Proposed: `cinder-probe` out of the stable payload (48 % of it), the 4.7×-slower GPU path, `ldac-bridge`, `cinder-device`, Flint's duplicated sync pipeline and the cross-repo palette port. | **Most recent repository/simplification pass.** Part G is its ordered list. |
| [`AUDIT_2026-10-01.md`](AUDIT_2026-10-01.md) | **Cinder and Flint together**: every offline gate in both repositories re-run, the 0.3.12–0.3.14 code read, Flint read end to end, and the contracts between the two checked by test (scrobble log, likes, palettes, playlists, the sync root). Two cross-repo defects: Flint's sync roots at the drive and sweeps `MUSIC/`, and Flint sent `#TZ/UNKNOWN` scrobble times unconverted. Feature proposals for both. | Most recent pass over both programs. Its next list is history. |
| [`RESEARCH_bt_dsp_2026-09-30.md`](RESEARCH_bt_dsp_2026-09-30.md) | Does Sony's DSP reach the Bluetooth path (goal 7)? Static findings from `libSoundServiceFw.so` kept apart from what has been measured: the EQ and Tone Control have Bluetooth tables, four effects are gated by tables not yet decoded, nothing has been measured at a sink. Ends with the `isproc` test that settles it. | **Current.** Open until checklist 26.5 is run. |
| [`AUDIT_2026-09-28_power_sound_w1.md`](archive/AUDIT_2026-09-28_power_sound_w1.md) | Battery, performance and sound, measured on Walkman One. Screen-off kept the display pipeline scanning at 60 Hz; stage-1 early suspend is now on by default (idle and jack playback) and device-verified, including a cable pulled mid-suspend that had blocked deep idle. Also: the rescan loop after USB-MSC (13 rebuilds for no new music) and Play doing nothing after MSC. Sound: bit-perfect for CD audio; the owner's W1 tuning is not applied. | Most recent **power/sound** pass. Part D is its open list. |
| [`AUDIT_2026-09-23.md`](archive/AUDIT_2026-09-23.md) | The gates re-run, plus the Walkman One, boot-guard and install-mount work since 09-18. Five fixed: the boot guard's rescue (and two other `.appcfg` restores) wrote the file unreadable to uid 100; a `/data` sentinel left by live installs made the next update skip the cable pass (it was on the owner's player); the mount test was never in CI; the installer could not say why a player ignored an install; a misplaced doc comment. Recorded: v0.3.9, the Latest release, cannot start after a fresh install. | Part D is the ordered next list. |
| [`AUDIT_2026-09-18.md`](archive/AUDIT_2026-09-18.md) | The gates re-run, plus the seams SensMe and the battery report exposed. Three fixed: a voltage-derived battery gauge the app chased and that could power the player off on one sagged sample; a glyph cache that made a character's pixels depend on which screen was drawn first (and drew some text at the wrong size at UI scale 140%); and SensMe itself, whose research and device proofs were finished while nothing in `player/` mentioned it. Five findings left open with reasons, including channel names that are inferred rather than verified. | Current; superseded as the next-steps list by `AUDIT_2026-09-23.md`. Part E is still the device session it needs. |
| [`AUDIT_2026-09-06_ui.md`](archive/AUDIT_2026-09-06_ui.md) | The UI and its consistency across the device — every screen read as code and looked at as pixels. Nine defects, all fixed (Folders reserving a Now Playing bar it never drew, the Menu's inert back chevron, an invisible and mis-scaled scrollbar on both pickers, a caption claiming NFC was not wired when it works, a Receiver switch that could not be moved, and no empty state on any Library tab). Four consistency findings reported and deliberately not fixed — row heights, the type scale, the header's right slot, and three different scrolling experiences. Also: the committed preview screenshots are two stale, divergent sets totalling 26 MB. | Most recent **UI** pass. Its Part C is the open design list and Part D an open repo decision. |
| [`AUDIT_2026-09-06_queue_playback.md`](archive/AUDIT_2026-09-06_queue_playback.md) | The queue and playback system end to end: the queue/context model, the resolve-and-flush layer, the shell's transport and end-of-queue watcher, the sequence shim. Twelve defects, all twelve fixed — among them a swipe that queued a track and never told the shell, Up Next naming the previous song for the whole of a queued one, SHUFFLE starting playback on a paused player, and repeat-all both looping a truncated sequence and firing on a pause near the end of any track. | Current; supersedes the queue/playback half of `AUDIT_2026-08-16.md`. |
| [`AUDIT_BATTERY_PERF_2026-09-05.md`](archive/AUDIT_BATTERY_PERF_2026-09-05.md) | Battery, performance and optimisation, whole tree. Twelve findings ranked by impact × effort, each tied to `file:line`. The headline is measured: the player is compiled `opt-level = "z"`, and `2` is 2.2–3.2× faster for +4.6% size. Also finds the early-suspend lever shipping disabled, the 2026-08-18 N+1 freeze surviving at four more call sites, and a fork-free volume path already written but never wired up. | Most recent **battery/performance** pass. Its Part D is the ordered work list; Part C is what must not be undone. |
| [`AUDIT_2026-09-01.md`](archive/AUDIT_2026-09-01.md) | Repository, CI and release process, plus a defect pass over the guard/watchdog machinery. Found `main` red, two open defects in the guard, and 863 MB of committed binaries in a 1.3 GB `.git`. | Most recent **repository** pass. Its Part D is the open decision list. |
| [`AUDIT_2026-08-26_bluetooth.md`](archive/AUDIT_2026-08-26_bluetooth.md) | Pairing, connecting, NFC tap-to-pair. | Most recent Bluetooth pass. |
| [`AUDIT_2026-08-24_deep_sweep.md`](archive/AUDIT_2026-08-24_deep_sweep.md) | Cross-thread state, the setuid helpers, the untested shim layer, panic reachability in Rust, the SQL. | Current. |
| [`AUDIT_2026-08-24_stalled_bringup.md`](archive/AUDIT_2026-08-24_stalled_bringup.md) | One defect: a bring-up that never completes froze the whole app. Found off-device by the harness's first exploratory run. | Fixed; kept as the worked example of what the harness is for. |
| [`AUDIT_2026-08-23_sound_effects.md`](archive/AUDIT_2026-08-23_sound_effects.md) | The DSP/effects chain. Five defects, all fixed. | Current. |
| [`AUDIT_2026-08-23_three_reports.md`](archive/AUDIT_2026-08-23_three_reports.md) | Three user-reported defects run to root cause. | Current. |
| [`AUDIT_2026-08-16.md`](archive/AUDIT_2026-08-16.md) | Sony functional parity, queue/playback behaviour, and a measured performance + battery sweep. | Largely worked off; its ordering superseded the ROADMAP's. Its queue/playback half is superseded by `AUDIT_2026-09-06_queue_playback.md`. |
| [`AUDIT_2026-07-26.md`](archive/AUDIT_2026-07-26.md) | Full project audit — every existing and planned feature against the code. | **History.** Useful for the touch-input sweep in §F6b; otherwise overtaken. |

## History — accurate when written, overtaken since

`ROADMAP.md` (2026-07-28 plan), `PRODUCTION_READINESS.md` (gap list), `FLASH_NEXT.md` (run sheet),
`audit_notes.md` and `open-questions.md` were deleted on 2026-10-05: their open items are in
[`ROADMAP.md`](ROADMAP.md), and git keeps the files.

---

## Conventions used in these documents

* **A claim states its evidence class.** *Measured* means a number was taken; *device-verified*
  means it was executed on hardware; *inferred* means it was reasoned from the binaries and has not
  been run. Documents that mix the three say which is which per claim, and the ones that do not are
  the ones that have misled a later session.
* **Dated filenames are deliberate.** An audit is a photograph, not a specification. When one is
  overtaken it is not edited into agreement — it is superseded, and the newer document says so.
* **Section IDs are stable.** `SHORTCOMINGS.md §A1` means the same thing in six months.
