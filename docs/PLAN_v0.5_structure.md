# v0.5: structure before release

**State:** complete 2026-12-23. More of the C++ shell can follow ([below](#after-the-c-trial)). The screens and what they do stay as they are; [PLAN_v0.5.md](PLAN_v0.5.md) is the plan for features.

v0.5 took the app out of v0.4's one big state machine (`nav.rs`), but its own `ui.rs` was growing the same way: 29 of the
34 commits to `cinder-app5/src` after v0.4.5 changed it. By 12-23 it had 3,064 lines, a drawing function of 672, a tap
function of 495 and 93 fields. This plan moves each feature's state, drawing and taps into its own file, and adds checks for
the things nobody would notice getting worse.

## Steps

| Step | What | State |
|---|---|---|
| 1a | Pictures through `Ui` itself (every screen and sheet), and a count of the memory requests a frame makes | done 12-23 |
| 1b | The player thread has its own build option, `CINDER_ASYNC_PLAYER`; the simulator runs with it on and off | done 12-23 |
| 2a | Stopping a speaker never holds the screen | done 12-23 |
| 2b | `--audit5` in CI, a reason beside every stub, speed marks in `daylog.py`, a limit on the program's size | done 12-23 |
| 3a | List pages (Sound, Bluetooth, USB, FM, USB-DAC, Audiobooks, Wi-Fi, Rules, Settings) share one path and one kept layout: `ui/set_page.rs` | done 12-23 |
| 3b | One part of the C++ shell compiled on its own, as a trial: NFC | done 12-23 |
| 4 | Sheets and Places: `ui/sheets_ui.rs`, `ui/places_ui.rs` | done 12-23 |
| 5 | The Library, Now Playing, Up Next, the item pages and lyrics: `ui/{library,now,up,page,lyrics}_ui.rs` | done 12-23 |
| 6 | Loose fields on `Ui` move into small structs beside their code: `Trial`, `Toast`, `TypingUi`, `VizUi`, `Slide`, `Motion`, `UpNextUi`, `LyricsUi`, `LibraryUi` | done 12-23 |
| 7 | What v0.5 borrows from v0.4's `library.rs` moves to `cinder-ui/src/song_lists.rs` | done 12-23 |

**Done when** `ui.rs` is under about 1,500 lines, its drawing and tap functions under about 150 each, and a new list page
takes one line in `Screen` and one in `set_page`, with every picture unchanged.

**Result, 12-23:**

| | Before | After |
|---|---|---|
| `ui.rs` | 3,064 lines | 1,171 |
| The drawing function | 672 | 169, a list of steps |
| The tap function | 495 | 86 |
| Fields on `Ui` | 94 | 61 |
| Memory requests a frame, Settings / Look / Sound | 232 / 262 / 294 | 134 / 110 / 104 |

Scrolling Settings on the player costs the same processor time as before: painting the frame is most of it, not the layout.

## Where a screen lives now

- `ui.rs`: the `Screen` and `Sheet` lists, `Ui`, and the order things are drawn, tapped and dragged in. No feature's own code.
- `ui/<feature>_ui.rs`: its state in a small struct, its draw, its taps, its drag.
- A page that is one list of rows needs no drawing: its rows go in `Ui::set_page` (`ui/set_page.rs`), which keeps the layout too.
- `ui/scene_tests.rs` draws every screen and sheet through `Ui` and compares with `scenes.txt`. `ui/perf_tests.rs` holds the
  limit on memory requests for each list page.

## Not part of this

- **More crates, or removing v0.4.** v0.4 is the released version and the way back from v0.5. Decided after v0.5.0.
- **A screen trait or a UI framework.** Plain structs with their functions beside them do the job.
- **The rest of the C++ shell.** 32 headers are still compiled inside `main.cpp`. What the trial costs and gains decides the next one.
- **Time limits in CI.** The runners vary too much; memory requests per frame are the same on every run, so those have the limit.

## After the C++ trial

`bt_nfc.cpp` needed five names from the shell (`shell.h`) and the shell needs five calls from it. What the other headers borrow,
counted 12-23 by compiling or scanning each one:

| Header | Lines | Borrows beyond `shell.h` |
|---|---|---|
| `net_radio.h`, `usb_dac.h` | 289, 587 | nothing: the work is a header for the 16 and 24 names others use |
| `battery_vitals.h`, `sound_chain.h` | 416, 784 | 4 each |
| `fm_radio.h`, `contents_taken.h`, `backlight_boot_nc.h` | | about 10 each |
| `bt_link.h`, `bt_connect.h`, `bt_radio.h`, `bt_volume.h` | | 19 to 49, mostly from each other: move them as one group |
| `alarm_stop.h`, `power_idle.h`, `dev_channel.h`, `fm_bt_receiver.h`, `scrobbler.h` | | 27 to 49 |
| `decoders.h` | | 114 |
