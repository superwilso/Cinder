# The off-device harness

Boots the **real** `cinder-home/src/main.cpp` on a build machine, against fake Sony services and a
virtual clock, and asserts on the sequence of calls it makes.

```sh
cinder-home/harness/run.sh              # every scenario  (~2 s, from scratch)
cinder-home/harness/run.sh boot         # one scenario
CINDER_HARNESS_TRACE=1 cinder-home/harness/run.sh boot   # …and dump the trace if it fails
```

No device, no cross-compiler, no network. Nothing to install beyond a C++ compiler and python3.

## Why

Every Bluetooth and battery defect this project has shipped so far has been a defect in a **call
sequence**, not in a value:

| defect | what it actually was |
|---|---|
| "Bluetooth never reconnects" | the paired list and the notification listener were only set up when the user opened the Bluetooth screen |
| the switch and the radio disagreed | the switch believed its own last state instead of reading the radio |
| `SetSelectUsingEq` never applied | a call that was never made at all |
| the DSP reconcile was skipped | it ran only `if (g_settings_loaded)` |
| BT playback ate the battery | four services polled at ~2 Hz for the life of the process |

None of those are visible in a unit test of a pure function, and every one of them is obvious in a
boot trace. The pure-logic headers (`bt_switch.h`, `bt_poll.h`, `db_sig.h`, …) test the *rules*; this
tests whether the app **runs** them, when, and how often.

## How it works

* **`stubs.cpp` (generated, `gen_stubs.py`)** — one recording stub for each of the ~230 `cinder_*`
  functions the app calls, with signatures taken from the real headers so a stub cannot drift from
  the thing it replaces. Each stub records the call and returns a value the test can script.
* **`fake_pst.cpp`** — the three Sony service clients `main.cpp` links against directly. The app
  reaches them through raw vtable slot indices; the slot→method map is **generated from those call
  sites** (`gen_slotmap.py`), because the hand-written first version had `AddListener`'s two slots
  swapped and reported a working bring-up as a missing one. The Bluetooth fake is stateful: it
  models the status enum `main.cpp` documents (7 = off, 2 = on, 3 = connected), and a connect
  against a powered-down radio is accepted and silently dropped — the device behaviour that made
  "Bluetooth doesn't connect automatically" so hard to see.
* **`fake_easel.cpp`** — Sony's app framework, implemented against the same hand-recovered
  `easel_abi.hpp` the device build uses, and driving the same lifecycle appmgr does
  (Initialize → PostInitialize → Activate → Foreground). Booting *is* the test.
* **`fakeinput.cpp`** — a touchscreen and a button block. The app reads `/dev/input/event*`
  directly: `opendir`, a non-blocking `open` per node, `EVIOCGABS` to find the panel and its
  coordinate range, `EVIOCGRAB` to hold it, then a `read()` per node per frame. The nodes here are
  real **FIFOs** in the fake tree with the harness holding the write ends, so the app's own `read()`
  is untouched — it opens a path, gets a pipe, and reads `input_event` structs exactly as it would
  from the driver. Only `opendir`, `ioctl` and `poll` are faked around that. The panel reports
  0..480 / 0..800 so raw and UI coordinates are the same thing and a scenario's numbers are the
  navigator's numbers.
* **`fakefs.cpp`** — the device's sysfs, procfs and `/contents`, as far as the app can tell. Nearly
  everything cinder-home knows about its hardware it reads from an absolute path — the battery
  percentage, whether a charger is attached, whether the headphones are plugged in — so `fopen` and
  `open` are overridden to serve those from a private tree, and anything not placed there falls
  through to the real filesystem, where absent still means absent. `stat` goes through the same tree
  (the library-change check stats `/db/MTPDB.dat`); `access` deliberately does **not**: it is a
  presence check a scenario wants answered honestly. One cost of that: the shell finds the backlight
  node with `access(W_OK)`, so without help it never finds one and `set_backlight` (the day and
  Night levels, the wake restore) does nothing. A scenario that needs it names the node's real place
  in `cinder_backlight.conf` (`backlight_node_reachable()` in scenarios.cpp). Files can
  also be scheduled to CHANGE part way through a run (`cinder_harness_fs_write_at`), which is what
  makes edges — the headphones coming out, a PC appearing — into scenarios. Every open is traced,
  because "opened once per second for the life of the process" is a defect this project has already
  had to fix once.
* **`harness.cpp`** — the trace store, the scripting table, and a **virtual clock**. `usleep`,
  `sleep`, `clock_gettime` and `time` are defined here and win over libc, so sleeping does not wait,
  it advances a counter. Two virtual minutes of device time cost a few milliseconds.

  Advancing it is discrete-event scheduling: every sleeping thread registers the virtual time it
  wants to wake at, and the clock jumps to the **earliest** of those, but only once no thread is
  still executing app code. The obvious alternative — "one thread owns the clock, claimed by the
  first to sleep" — looked right and was wrong: the app's own `healthy_timer` is a detached thread
  created by the frame loop one statement before the frame loop's first sleep, and it sleeps for
  nine seconds and exits. Lose that race and the clock jumped nine seconds in one step and then
  belonged to a dead thread. It passed locally and hung in CI.

  **The trace ends at the budget.** The app does not stop when the budget runs out: its frame loop
  runs on through finalize and while the checks are read, and how far virtual time gets before the
  harness's own thread reaches finalize depends on how busy the machine is (3.2 s on a loaded one,
  enough for `zappin-aba-stale-uri` to count a fourth preview). So app calls after the budget are not
  recorded; the lifecycle (`easel:…`, such as `OnFinalize`) still is.

## The real UI

Run from the repository root. Each scenario boots the shell and the selected Rust UI in a new
process. The trace records service calls, storage handover and the backlight.

```sh
export CINDER_HARNESS_FIXTURE=1
CINDER_HARNESS_REAL_FFI=1 cinder-home/harness/run.sh
CINDER_HARNESS_REAL_FFI=1 CINDER_HARNESS_APP=5 cinder-home/harness/run.sh
```

CI uses these commands. The fixture creates a temporary database from cinder-db's three-song
test library. The queue starts on the second song, on SD, then plays the internal song. A skip
or an incomplete suite fails CI. The temporary directory is removed on exit.

Unset `CINDER_HARNESS_FIXTURE` to use a capture or run without a map. Both versions run
`real-player` and `real-night-dark` with no map. v0.5 also runs `real-welcome` on an empty
library and checks that tapping Huge saves the choice. To exercise a capture, export
`CINDER_HARNESS_MAP` pointing to a `tools/map_player.sh` directory with a library and a saved queue.
Only the temporary copy gets the test settings. Keep captures and traces private.

| Scenario | Expected result |
|---|---|
| `real-resume-play` | One press starts the restored queue in order at the chosen index |
| `real-resume-skip` | Next before the first Play starts the following song in the restored queue |
| `real-msc-play` | Automatic USB storage starts once and playback works after unplugging |
| `real-bt-tap` | The same paired row disconnects once and reconnects once |
| `real-usb-ask` (v0.5) | Storage waits for the choice, then playback works after unplugging |
| `real-usb-charge` (v0.5) | The drives stay mounted and Play works with the cable connected |

With the fixture or a complete map expect six passes on v0.4 and nine on v0.5, with zero skips. Without one the runner
reports the missing cases as skipped. The individual binary returns 77 for a skipped case.
Pass a scenario name to either command to run just that case. Set `CINDER_HARNESS_TRACE=1`
for the trace on failure.

## The player's thread

`CINDER_HARNESS_ASYNC=1` builds the shell with `CINDER_ASYNC_PLAYER` (`player_worker.h`) into its
own folder, `.harness*-async`. Add it to any of the commands above; CI runs the stub one and v0.5 with it.

The harness does not link `player_shim.cpp`: the player calls are stubs. In this build
`gen_stubs.py --async` reads the shim for which calls it hands over and which wait, and puts the
same `worker::via` / `worker::direct` in front of those stubs. A call made on the thread also leaves
`player_thread:<name>` in the trace.

It proves what the shell does when a start, a skip or a seek returns before the player has done it.
It does not test the shim's own code on the thread (`tools/playershim_dev_selftest.cpp` and
`player_worker_selftest.cpp` cover part of that), or how Sony's libraries take being called from it.
A call handed to the thread is stamped with the virtual time it ran, not the time it was asked for.

## Calls that cost time

Stubs answer instantly, and that is not a neutral default: it quietly makes every scenario a test of
an infinitely fast device, where no amount of tapping can back the app up. `carry_out` runs on the
render thread and every transport action inside it is a synchronous Sony round trip, so on hardware
a press costs a wait, not an event — and the whole frame loop is stopped for it.

`cinder_harness_script_delay(name, ms)` makes a call sleep `ms` of **virtual** time before it
returns, on the app's own thread, which is exactly what a blocking IPC does on the device. That is
what made the `rapid-skip-touch` defect visible off-device: forty taps in four seconds left the app
still issuing skips 13 s after the last one, with housekeeping having run once in fifteen seconds.
Nothing else in the suite could see it, because with an instant `NextTrack` the backlog cannot form.

Costs one global load per stub call while no delay is armed, so the long scenarios are unaffected.

## Two things that behave differently here

* **`poll()` is virtualised, `alarm()` is not.** The frame loop waits on its input descriptors with
  `poll()` once input is up, which is right on the device and would run the harness in *real* time —
  a 70-second scenario took 70 seconds. It now asks the kernel whether anything is ready right now,
  and if not sleeps the timeout on the virtual clock; scheduled input events are part of what the
  clock stops for, so a tap aimed at t=50s arrives at t=50s.
* **`alarm()` is real time.** The virtual clock covers sleeping, not signals, so the app's own
  construction watchdog and every `run_guarded` budget are measured in wall-clock seconds. Scenarios
  therefore cannot exercise the guard timeouts cheaply — a renderer that fails to initialise takes
  20 real seconds to trip the watchdog, which is why that case is explored by hand rather than
  pinned as a scenario.
* **`system` and `popen` never run anything.** They are recorded and return success and null
  respectively, so every setuid helper "fails" — which is usually the case worth testing (three of
  the defects found so far live in what happens when a helper does not work), but it does mean a
  scenario cannot observe a helper's effect, only that it was asked for.

## What it does not do

* **It is not a device session.** The fakes answer the way `analysis/` says the services answer;
  where those notes are wrong, the harness is confidently wrong with them. What it proves is that
  the app does the right thing *given* those answers.
* **It does not build the shipping binary.** `cinder-home/build.sh` does — ARM, glibc ≤ 2.23,
  libc++ ABI, qemu preflight. A harness pass says nothing about whether the thing links for the
  device.
* **The navigator is a stub.** `fakeinput.cpp` delivers real touch and button events (below), so
  everything between a raw evdev code and `cinder_input`/`cinder_tap` is covered — but what the
  navigator *decides* is Rust, and it returns "no action" here. `cinder-ui`'s 404 tests cover that
  half; a scenario that needs an action to actually happen scripts the return value.
* **Only the services a scenario opts into are faked.** The Bluetooth receiver scenario can enable
  a small `BtPlayerService` fake to observe AAC/LDAC capability calls and the existing wait order;
  every ordinary scenario leaves it disabled. NFC and the USB manager still take their missing
  service paths, while the display fake covers the two panel operations exercised off-device.

The `rx-codec-*` scenarios exercise receiver call sequencing with the opt-in fake. Its codec
response is a fixed fixture value; these scenarios do not claim that a phone negotiated LDAC or
validate the codec shown by the UI.

## Adding a scenario

Add a function and a row to `kScenarios` in `scenarios.cpp`. Set up the world
(`cinder_harness_script*`, `cinder_harness_bt_*`), pick a budget, call `cinder_harness_run()`, then
assert on `cinder_harness_count / _arg / _first_ms / _last_ms / _count_between / _before`.

Each scenario runs in **its own process** — `main.cpp`'s bring-up is one-shot static state, so a
second boot in the same process would not be a boot.
