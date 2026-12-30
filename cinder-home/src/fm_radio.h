// fm_radio.h — the FM radio, pause on unplug, the noise-cancelling probe, and the FM long jobs run a slice per frame.
//
// Moved out of main.cpp (2026-12-15); behaviour unchanged. Not self-contained: included once, inside main.cpp's anonymous namespace, at the point where this section used to sit, and relies on everything declared above it there.
#pragma once

// ── FM radio ────────────────────────────────────────────────────────────────────────────────
// The tuner shim (cinder-audio/src/tuner_shim.cpp) owns the two Sony services and the ADC route;
// this is only the glue that keeps the UI in step and paints while the slow parts run.
//
// SEEK AND SCAN ARE SLOW ON PURPOSE. Sony's own auto-tune finds nothing on this hardware and
// GetSignalLevel reads 1 at every frequency, so a station can only be found by MEASURING the
// audio — about 0.14 s per 100 kHz step for a seek, 0.45 s for a scan. Both paint every step so
// the dial visibly sweeps rather than freezing.
static bool g_fm_on = false;
static void fmrec_stop_now(const char* toast);   // FM recording, below

// Called from inside the shim for every frequency a seek passes through.
static void fm_on_step(int khz) {
    cinder_fm_report_khz(khz);
    if (g_screen_on) cinder_render_tick();      // the sweep has to be VISIBLE
}
static void fm_on_progress(int pct) {
    cinder_fm_report_scan_progress(pct);
    if (g_screen_on) cinder_render_tick();
}

// The radio goes back to the jack once the Bluetooth bridge's thread has let go of hw:0,1 (ldac_stop
// only asks): started at once, AudioInPlayerService could find it busy and stay silent.
static bool g_fm_want_jack = false;

// Radio off: the bridge goes too, or it holds hw:0,1 and the transmitter for nobody.
static void fm_bt_end() {
    g_fm_want_jack = false;
    if (!cinder_fm_bt_out()) return;
    ldac_stop();
    cinder_fm_report_bt_out(0);
}

// Every loop pass.
static void fm_bt_tick() {
    if (!g_fm_on || g_ldac_alive) return;
    if (!g_fm_want_jack) {
        if (!cinder_fm_bt_out()) return;
        cinder_fm_report_bt_out(0);   // it ended by itself: no headphones, or they went
    }
    g_fm_want_jack = false;
    clog_("fm-bt: the bridge has let go - radio back to the headphone jack");
    run_guarded("loop: FM back to the jack", 8, []() {
        const int rc = cinder_tuner_audio_start();
        if (rc != 0) { char m[64]; std::snprintf(m, sizeof m, "fm-bt: audio start rc=%d", rc); clog_(m); }
    });
}

static void fm_power_fn() {
    const bool want = cinder_fm_playing() != 0;
    if (want) {
        // The aerial is the headphone cable. Report it so the screen can say "no aerial" instead
        // of looking broken when the jack is empty — they are indistinguishable by ear.
        FILE* af = std::fopen("/sys/class/switch/cxd3778gf_antenna/state", "r");
        int ant = 0;
        if (af) { if (std::fscanf(af, "%d", &ant) != 1) ant = 0; std::fclose(af); }
        cinder_fm_report_antenna(ant);
        // RELEASE THE MUSIC TRACK, do not merely pause it.
        //
        // SoundServiceFw allows only ONE track of a given type ("Cannot create multiple tracks that
        // have same type"), and AudioInPlayerService creates one to carry the radio. Pausing leaves
        // the player's track alive — cinder_audio.h says so outright: after play_tracks the graph
        // sits in OMX_StatePause "with the SoundService track created but silent". So a paused
        // player still owns the slot, AudioIn::Play() returns 1, and FM is silent with every other
        // call reporting success. Measured 2026-08-18: `AudioIn rc=1 state=0` with the tuner in
        // state 2 and the ADC routed.
        //
        // close_player releases it. Playback comes back through the normal play path, which issues
        // a fresh SetTrackSequence — the same thing the USB-MSC handover does for the same reason.
        //
        // FM also MIXES with playback rather than replacing it (measured — both audible at once),
        // so this is needed twice over: for the track slot, and so the radio is not playing over
        // an album.
        if (g_playing) set_transport(false);
        cinder_audio_release_sequence();
        cinder_audio_close_player();
        int rc = cinder_tuner_start(cinder_fm_khz());
        g_fm_on = (rc == 0);
        char m[128];
        std::snprintf(m, sizeof m, "fm: start(%d kHz) rc=%d antenna=%d tunerState=%d",
                      cinder_fm_khz(), rc, ant, cinder_tuner_state());
        clog_(m);
        cinder_fm_report_playing(g_fm_on ? 1 : 0);
        if (g_fm_on) cinder_fm_report_khz(cinder_tuner_get_khz());
    } else {
        fmrec_stop_now("Saved to FM Recordings");
        fm_bt_end();
        cinder_tuner_stop();
        g_fm_on = false;
        cinder_fm_report_playing(0);
        // The player was released on the way in; re-init so the next ▶ has a controller to talk to,
        // and a sequence to play when it does.
        cinder_audio_init("cinder");
        cinder_resume_rearm();
    }
}

// Switch the radio off from the shell's side (the sleep timer). fm_power_fn follows the screen's
// switch, which still says ON here, so this is its off branch on its own; the report puts the
// screen's switch back in step.
static void fm_off_now() {
    if (!g_fm_on) return;
    fmrec_stop_now("Saved to FM Recordings");
    fm_bt_end();
    cinder_tuner_stop();
    g_fm_on = false;
    cinder_fm_report_playing(0);
    cinder_audio_init("cinder");
    cinder_resume_rearm();
}

// FM RECORDING (the `fmrec` component). Whichever process reads the radio writes the WAV: Sony's
// AudioInPlayerService on the jack, through the preloaded src/cinder-fmrec.c, or the Bluetooth
// bridge below. This side only names the file in FMREC_CTL, deletes it to stop, and reads
// FMREC_STATE for what the reader did. See src/fmrec.h.
//
// One recording per reader: BT OUT moves the radio from one reader to the other, so switching it
// ends the recording rather than leaving two half-files.
static const char* const FMREC_LIB = "/system/vendor/cinder/lib/preload/AudioInPlayerService.so";
static const char* const FMREC_DIR = "/contents/MUSIC/FM Recordings";
static bool g_fmrec_on = false;
static long long g_fmrec_t0 = 0;

static bool fm_recording() { return g_fmrec_on; }


static bool fmrec_installed() {
    struct stat st;
    return ::stat(FMREC_LIB, &st) == 0 && st.st_size > 0;
}

static void fmrec_stop_now(const char* toast) {
    if (!g_fmrec_on) return;
    ::unlink(FMREC_CTL);
    g_fmrec_on = false;
    cinder_fm_report_rec(-1);
    if (toast) cinder_toast(toast);
    clog_("fm-rec: stopped");
}

static void fm_record_fn() {
    if (!cinder_fm_record()) { fmrec_stop_now("Saved to FM Recordings"); return; }
    if (g_fmrec_on) return;
    if (!g_fm_on) { cinder_toast("Turn the radio on first"); return; }
    ::mkdir("/contents/MUSIC", 0777);
    ::mkdir(FMREC_DIR, 0777);
    time_t now = time(nullptr);
    struct tm lt;
    localtime_r(&now, &lt);
    char path[200];
    std::snprintf(path, sizeof path, "%s/FM %.1f MHz %04d-%02d-%02d %02d.%02d.%02d.wav", FMREC_DIR,
                  cinder_fm_khz() / 1000.0, lt.tm_year + 1900, lt.tm_mon + 1, lt.tm_mday,
                  lt.tm_hour, lt.tm_min, lt.tm_sec);
    ::unlink(FMREC_STATE);
    // Written whole under a temporary name and renamed, so a reader never sees half a path.
    char tmp[64];
    std::snprintf(tmp, sizeof tmp, "%s.tmp", FMREC_CTL);
    FILE* f = std::fopen(tmp, "w");
    if (!f) { cinder_toast("Couldn't start recording"); return; }
    std::fprintf(f, "%s\n", path);
    ::fchmod(::fileno(f), 0644);
    std::fclose(f);
    if (::rename(tmp, FMREC_CTL) != 0) { ::unlink(tmp); cinder_toast("Couldn't start recording"); return; }
    g_fmrec_on = true;
    g_fmrec_t0 = now_ms();
    cinder_fm_report_rec(0);
    char m[260];
    std::snprintf(m, sizeof m, "fm-rec: recording to %s", path);
    clog_(m);
}

// Once a second while recording: the elapsed time for the button, and whether the reader is still
// writing. A reader that never starts (nothing reading the radio, a full drive) is noticed within
// three seconds and said in words.
static void fm_rec_tick() {
    // REC on the FM screen only when the recorder is installed. Asked once, on the first tick.
    static bool told = false;
    if (!told) { told = true; cinder_fm_set_rec_available(fmrec_installed() ? 1 : 0); }
    if (!g_fmrec_on) return;
    const int secs = (int)((now_ms() - g_fmrec_t0) / 1000);
    cinder_fm_report_rec(secs);
    if (secs < 3) return;
    char st[128] = {0};
    FILE* f = std::fopen(FMREC_STATE, "r");
    if (f) { if (!std::fgets(st, sizeof st, f)) st[0] = 0; std::fclose(f); }
    st[std::strcspn(st, "\r\n")] = 0;
    if (st[0] == '1') return;
    char m[160];
    std::snprintf(m, sizeof m, "fm-rec: the reader %s", st[0] ? st + 2 : "never started");
    clog_(m);
    fmrec_stop_now(st[0] == '0' && std::strstr(st, "full") ? "Recording stopped: the drive is full"
                                                          : "Recording stopped");
}

// The signal meter. Three register reads through the shim, so it is cheap enough to ride the 1 Hz
// housekeeping tick rather than needing a thread of its own. Only meaningful while the tuner is
// powered — with the chip down the registers describe nothing, so the meter is cleared instead.
static void fm_signal_fn() {
    if (!g_fm_on) { cinder_fm_report_signal(-1, 0, cinder_tuner_hw()); return; }
    int rssi = cinder_tuner_signal();
    int st = cinder_tuner_stereo();
    cinder_fm_report_signal(rssi, st > 0 ? 1 : 0, cinder_tuner_hw());
}

// GetFrequency has been MEASURED returning 0 immediately after a start on device. The UI clamps
// whatever it is handed into the band, so a 0 does not show as "unknown" — it drags the dial to
// 87.5 and leaves it there. Every read-back therefore goes through this: report a frequency only
// when one was actually read, and otherwise leave the UI showing what the user set.
static void fm_report_actual() {
    int back = cinder_tuner_get_khz();
    if (back > 0) cinder_fm_report_khz(back);
}

static void fm_tune_fn() {
    if (!g_fm_on) return;
    cinder_tuner_set_khz(cinder_fm_khz());
    // Report what the radio HOLDS: SetFrequency rejects out-of-band values and keeps the previous
    // one, so echoing the request back would show a frequency that is not tuned.
    fm_report_actual();
}

// Give hw:0,1 back before we go.
//
// MEASURED 2026-08-18: AudioInPlayerService opens the capture on Play() and closes it only on
// Stop(). It does NOT notice its client dying — SIGKILL the client mid-play and `pcm1c` stays
// `RUNNING` for the rest of the boot, with every later open returning -EBUSY. Reproduced three
// times, and three clean start/stop cycles never leaked, so the trigger is specifically an exit
// that skips Stop().
//
// So every DELIBERATE exit calls this. It is NOT called from the fault handler: that path's whole
// contract is to die fast so appmgr reboots and the bad-boot counter reverts, and a Sony IPC call
// made from a signal handler after a SIGSEGV could hang instead of returning — trading a leaked
// PCM for a hung Home app is a bad trade. A hard crash therefore still leaks it, and the recovery
// for that is the reboot which is already happening.
void fm_release_capture() {
    if (!g_fm_on) return;
    clog_("fm: releasing hw:0,1 before exit (the service will not do it for us)");
    run_guarded("exit: FM stop", 6, []() { cinder_tuner_stop(); });
    g_fm_on = false;
}

// ── PAUSE ON UNPLUG ─────────────────────────────────────────────────────────────────────────
//
// Pulling the headphones out should stop the music, not broadcast it. Sony's own player does this
// and Cinder did not, because nothing was watching the jack.
//
// The device offers two ways to see it and this uses the switch rather than the ALSA control: it is
// a 3-byte sysfs read with no mixer round-trip, and it reports the KIND of thing plugged in, not
// just presence — `cxd3778gf_h2w` is the standard Android headset switch (0 = nothing,
// non-zero = headphone/headset). `numid=33 'jack status se'` is the same fact through amixer, and
// costs a fork.
//
// EDGE-TRIGGERED, on the 1→0 transition only. Level-triggering would fight the user: pause once on
// unplug, and never again until something is plugged back in. The first observation after boot only
// seeds the state — a device that BOOTS with nothing in the jack must not pause anything.
//
// The FM aerial is the same cable (analysis/RE_fm_tuner.md), so an unplug also means the radio has
// lost its antenna. That is logged rather than acted on: FM going quiet is self-evident on the
// screen, and stopping the tuner from here would fight the FM screen's own power button.
const char* const JACK_SWITCH = "/sys/class/switch/cxd3778gf_h2w/state";
static int g_jack_sw = -1;     // the switch as last read
static int g_jack_last = -1;   // the route (jack_edge.h): 0 empty, 1 3.5 mm, 2 balanced; -1 = not yet observed
static bool jack_balanced() { return g_jack_last == CINDER_JACK_BTL; }

// The plug TYPE without asking every second: it can only change with the jack switch, so it is read for
// 3 s after a switch edge (the driver settles it after its debounce) and kept otherwise. Never waits for
// the driver (driver_read.h): until a new answer lands, this is the old one.
static DriverRead g_jack_type{cinder_codec_get_jack_se};
static DriverRead g_jack_btl{cinder_codec_get_jack_btl};   // the balanced jack, asked with it
static int jack_se_cached() {
    static int seen_jack = -2;
    static long long reread_until = 0;
    const long long t = now_ms();
    if (g_jack_sw != seen_jack) { seen_jack = g_jack_sw; reread_until = t + 3000; }
    if (g_jack_type.last() < 0 || t < reread_until) g_jack_type.ask();
    if (t < reread_until) g_jack_btl.ask();   // not on -1: a player without the control stays there
    return g_jack_type.last();
}

const char* const ANTENNA_SWITCH = "/sys/class/switch/cxd3778gf_antenna/state";
static int g_antenna_last = -1;

// ── NOISE CANCELLING PROBE (issue #27) ──────────────────────────────────────────────────────────
//
// Read-only. Sony's NC needs its own earphones (IER-NW500N and the like), which the developer does
// not have, so this writes what an owner of a pair needs to send: /contents/cinder_nc_probe.txt.
// Sony's rule (NcServiceImpl::MakeValidity, stock libNcServiceFw.so 0x32808): NC is valid when the
// plug is in, it is a 5-pin plug (the ucom switch below), the output is the single-ended jack, the
// earphone model is NW750N / NW500N / NC31, and the driver can run it. The file records each
// input to that rule, the 11 NC controls, and Sony's own NC log lines from logcat.
//
// Runs 3 s after the codec starts reading a 5-pin plug (`jack status se` item 3), or at startup
// and on every jack change with `nc_probe` in cinder_advanced.conf. Nothing is written for anyone
// with ordinary headphones.
//
// v0.3.17-rc2 triggered on the `cxd3778gf_ucom` switch instead, and so never fired (#27): that
// switch is the codec microcontroller's health (Sony's EmgMsg "HungUp"), 0 for everyone. Still
// recorded below. analysis/RE_noise_cancel.md.
const char* const UCOM_SWITCH = "/sys/class/switch/cxd3778gf_ucom/state";

static void nc_probe_dump(const char* why) {
    FILE* o = std::fopen("/contents/cinder_nc_probe.txt", "a");
    if (!o) return;
    std::fprintf(o, "=== nc-probe %s (uptime %d s) ===\n", why, read_int_file("/proc/uptime"));
    int feat = -1;
    if (void* h = dlopen("libDmpFeature.so", RTLD_NOW)) {
        typedef bool (*fn)();
        if (fn f = (fn)dlsym(h, "_ZN3pst10dmpfeature10DmpFeature21IsFeaturedNoiseCancelEv")) feat = f();
    }
    std::fprintf(o, "IsFeaturedNoiseCancel=%d\n", feat);
    std::fprintf(o, "switch ucom=%d h2w=%d\n", read_int_file(UCOM_SWITCH), read_int_file(JACK_SWITCH));
    struct stat st;
    std::fprintf(o, "nc engine (dnc_core.ko) loaded=%d ambient filter=%d\n",
                 ::stat("/proc/icx_audio_dnc_data", &st) == 0,
                 ::stat("/system/usr/share/audio_dac/ambient480_nw500n.bin", &st) == 0);
    static const char* const ctls[] = {
        "noise cancel mode", "noise cancel status", "noise cancel headphone type",
        "user noise cancel gain", "user ambient gain", "base noise cancel gain left",
        "base noise cancel gain right", "base noise cancel gain save", "nc ignore jack state",
        "jack mode", "jack status se", "headphone amp", "output device",
    };
    for (const char* c : ctls) {
        char v[64];
        if (cinder_codec_describe(c, v, sizeof v) < 0) std::snprintf(v, sizeof v, "(none)");
        std::fprintf(o, "ctl '%s' = %s\n", c, v);
    }
    std::fclose(o);
    // Sony's own reasoning: NcServiceImpl logs HpModel, each validity input and the driver writes
    // under the NC tag. In a background shell, never here: this runs inside the guarded 1 Hz jack
    // tick, and the first cut ran `logcat -d` in-line, overran the guard's 4 s and cost the boot its
    // Sony IPC (2026-10-18). `&` returns at once; the exec'd shell holds no binder fd.
    std::system("( logcat -d -v time 2>&1 | grep -E '\\|NC  \\||NcService|NcMonitor' | tail -n 60;"
                "  echo '=== end' ) >> /contents/cinder_nc_probe.txt 2>/dev/null &");
    clog_("nc-probe: wrote /contents/cinder_nc_probe.txt");
}

static void nc_probe_tick(int jse, bool jack_changed) {
    static int last = -1, due = -1;
    if (jse != last) {
        if (jse == JACK_5PIN || adv_on("nc_probe")) due = 3;
        last = jse;
    } else if (jack_changed && adv_on("nc_probe")) {
        due = 3;
    }
    if (due > 0 && --due == 0) {
        due = -1;
        char why[48];
        std::snprintf(why, sizeof why, "jack status se=%d", jse);
        nc_probe_dump(why);
    }
}

// Which amplifier Sony's side put on the balanced jack, once, 4 s after the plug went in: Cinder never
// selects it, so a log that says anything but 2 is why that jack is silent. Read off this thread.
static DriverRead g_jack_amp{cinder_codec_get_hp_amp};
static void balanced_amp_note(bool plugged_in) {
    static int due = 0;
    if (plugged_in) due = 5;
    if (due == 0 || (--due > 0 && !jack_balanced())) return;
    if (due == 1) g_jack_amp.ask();
    if (due != 0 || !jack_balanced()) return;
    char m[96];
    std::snprintf(m, sizeof m, "jack: balanced plug, headphone amp item %d (2 = smaster-btl%s)", g_jack_amp.last(),
                  g_jack_amp.last() == 2 ? "" : ": this jack may be SILENT");
    clog_(m);
}

void jack_watch_tick() {
    // The FM screen's aerial note. It used to be told only when the radio was switched ON, and the
    // UI starts from "no aerial" — so with the cable in and the radio off (the state you scan in),
    // the screen said "NO AERIAL — PLUG IN WIRED HEADPHONES". Reported 2026-09-30. Reported to the
    // UI on every change of the switch, and once at boot, from this same 1 Hz tick.
    int ant = read_int_file(ANTENNA_SWITCH);
    if (ant >= 0 && ant != g_antenna_last) {
        g_antenna_last = ant;
        cinder_fm_report_antenna(ant);
    }
    const int sw = read_int_file(JACK_SWITCH);
    if (sw < 0) return;                        // no such node on this unit: feature simply absent
    const bool moved = g_jack_sw >= 0 && g_jack_sw != sw;
    g_jack_sw = sw;
    const int jse = jack_se_cached();
    const int now = cinder_jack_route(sw, jse, g_jack_btl.last());
    nc_probe_tick(jse, moved);
    if (now < 0) return;                       // the balanced plug is out and the other jack not read yet
    const int prev = g_jack_last;
    g_jack_last = now;
    balanced_amp_note(prev != now && now == CINDER_JACK_BTL);
    if (prev < 0) {                            // first read of the boot: seed only, never act
        char m[96];
        std::snprintf(m, sizeof m, "jack: %s at startup (state=%d)",
                      now == CINDER_JACK_BTL ? "balanced headphones present"
                                             : now ? "headphones present" : "nothing in the jack", sw);
        clog_(m);
        return;
    }
    // ANY jack edge resyncs the volume — not just the unplug the pause below cares about.
    //
    // A jack transition is a `funcarch::OutputDevice` change, and Sony's volume framework reacts to
    // one by re-applying ITS OWN cached level to the codec master: `VolumeAdlerOut::Reset` reads
    // the value it stashed at `this+0xf8` on its last `SetVolume` and pushes it through
    // `SetMasterVolume` (analysis/RE_volume_service.md §5). Cinder writes the mixer directly and so
    // never updates that cache, which means the two numbers drift apart and Sony's wins at every
    // route change.
    //
    // MEASURED on this device 2026-09-07 — Cinder's own log caught it:
    //     volume: resync after screen wake — hw 63/120 != UI 94/120, re-applying
    // 63 was Sony's remembered level, 94 was ours, and the drift sat there until a screen wake
    // 587 s into the boot happened to notice. This is also, almost certainly, the mechanism behind
    // the older "Bluetooth volume can become disconnected after it reconnects" report that
    // `volume_resync` was written for: same cause, a different route change.
    //
    // Verify-first, so it reads the mixer and only writes on a genuine mismatch — it cannot fight
    // a level the user just set, and costs one read when everything is already in step.
    //
    // ON THE EDGE ONLY. This tick is the ~1 Hz housekeeping one, so an ungated call here is a mixer
    // read and — while the two levels disagree, which can be the whole session — a log line EVERY
    // SECOND. The first version of this cost 17,862 lines in the harness's `log-volume` scenario
    // against a budget of 300, which is the flash-wear rule in retry_log() restated as a test. A
    // transition is the only thing Sony's Reset reacts to, so it is the only thing worth reacting
    // to here.
    //
    // The 1 Hz rate is also why a quick out-and-back on the cable can go unseen: both edges land
    // between two samples and `prev == now`. That is a limit of the polling, not of the resync —
    // the levels are still reconciled on the next screen wake, and a real unplug lasts longer than
    // a second.
    // Line out ends at any edge of the jack: the next thing plugged in may be earphones. The UI
    // lowers its level to a safe one and this writes it, before the resync below reads the mixer.
    if (moved || prev != now) {
        if (prev != now && now == CINDER_JACK_BTL) clog_("jack: balanced headphones in (4.4 mm)");
        if (cinder_line_out_jack_change()) {
            clog_("jack: line out off (the plug changed), volume lowered");
            g_vol_line_out_off = true;
        }
        volume_resync_soon("jack change");
    }

    if (!cinder_jack_should_pause(prev, now)) return;   // see src/jack_edge.h
    clog_(prev == CINDER_JACK_BTL ? "jack: balanced headphones UNPLUGGED" : "jack: headphones UNPLUGGED");
    if (g_fm_on) clog_("jack: the FM aerial is that cable — reception is gone until it is back");
    if (g_playing) {
        clog_("jack: pausing playback");
        set_transport(false);
        run_guarded("jack: pause", 6, []() { cinder_audio_pause(); });
    }
}

// ── FM long jobs, driven a slice per frame ──────────────────────────────────────────────────
//
// carry_out runs on the RENDER thread (input_pump sits above cinder_render_tick in the same loop),
// so anything slow here is a frozen screen. A ~10 s scan froze it for ten seconds — reported from
// the device 2026-08-18 — and a 1-4 s seek both froze it and made its own dial sweep invisible,
// since the thread that would paint the sweep was the one stuck in the loop.
//
// So the action now only STARTS the job and returns; fm_job_tick() advances it one channel per
// frame from the pump loop. A slice is the chip's own ~45 ms tune time, so the loop drops to
// ~16 fps during a sweep instead of stopping, and the progress bar reports real work.
static int g_fm_job = 0;         // 0 = none, 1 = scan, 2 = seek
static bool g_fm_job_was_on = false;

static void fm_job_tick_inner() {
    if (g_fm_job == 1) {
        int pct = cinder_tuner_scan_step();
        if (pct >= 0) { cinder_fm_report_scan_progress(pct); return; }
        int found[8] = {0};
        int n = cinder_tuner_scan_collect(found, 8);
        cinder_fm_report_stations(found, n);
        // The sweep left the chip wherever it finished; put it back on the user's frequency.
        cinder_tuner_set_khz(cinder_fm_khz());
        fm_report_actual();
        g_fm_job = 0;
        char m[96];
        std::snprintf(m, sizeof m, "fm: scan (chip RSSI) found %d station(s)", n);
        clog_(m);
    } else if (g_fm_job == 2) {
        int cur = 0;
        int r = cinder_tuner_seek_step(&cur);
        if (r == 0) {                       // still walking — drive the dial from the hardware
            if (cur > 0) cinder_fm_report_khz(cur);
            return;
        }
        if (r > 0) cinder_fm_report_khz(r);
        else       fm_report_actual();      // nothing found: show where the radio actually sits
        g_fm_job = 0;
    }
}

// Guarded like every other slice of work: short budget, because ONE slice is milliseconds. A hang
// inside it is a bus fault, not a long scan, and must not take the frame loop with it.
void fm_job_tick() {
    if (g_fm_job == 0) return;
    run_guarded("pump: FM job slice", 4, fm_job_tick_inner);
}

// Cancel whatever is running. `collect` doubles as the scan's cancel — it peak-picks whatever was
// gathered and restores the chip either way.
static void fm_job_cancel() {
    if (g_fm_job == 1) {
        int found[8] = {0};
        int n = cinder_tuner_scan_collect(found, 8);
        cinder_fm_report_stations(found, n);
        cinder_tuner_set_khz(cinder_fm_khz());
        clog_("fm: scan cancelled");
    } else if (g_fm_job == 2) {
        cinder_tuner_seek_abort();
        fm_report_actual();
        clog_("fm: seek cancelled");
    }
    g_fm_job = 0;
}

static void fm_seek_fn() {
    if (!g_fm_on) return;
    if (g_fm_job != 0) { fm_job_cancel(); return; }
    // Same split as the scan: the chip walks the band by itself, so all we do is poll — and polling
    // a slice per frame is what makes the dial sweep VISIBLE rather than a jump after a freeze.
    if (cinder_tuner_hw()) {
        if (cinder_tuner_seek_begin(cinder_fm_khz(), cinder_fm_seek_dir())) {
            g_fm_job = 2;
            return;
        }
        clog_("fm: seek_begin refused — falling back to the audio seek");
    }
    int found = cinder_tuner_seek(cinder_fm_khz(), cinder_fm_seek_dir(), fm_on_step);
    if (found) cinder_fm_report_khz(found);
    else fm_report_actual();
}

static void fm_scan_fn() {
    // The register scan reads the chip's own RSSI, so it needs neither the capture PCM nor
    // AudioInPlayerService and can sweep with the radio still up — the shim mutes the chip for the
    // duration and unmutes after. The AUDIO scan is the one that has to own hw:0,1, and hence the
    // one that has to stop the radio first and rebuild it afterwards.
    const bool hw = cinder_tuner_hw() != 0;
    const bool was = g_fm_on;
    // Already sweeping? The screen's SCAN button is also its cancel, and this is that press.
    if (g_fm_job != 0) { fm_job_cancel(); return; }
    // REGISTER PATH: start a chunked job and get out of the render thread's way. Everything below
    // is the audio fallback, which has no way to be sliced — it owns the capture PCM for a fixed
    // window per step — and still blocks. That path only exists when cinder-fm is not installed.
    if (hw) {
        if (cinder_tuner_scan_begin(87500, 108000)) {
            g_fm_job = 1;
            g_fm_job_was_on = was;
            cinder_fm_report_scan_progress(0);
            clog_("fm: scan started (chip RSSI, sliced per frame)");
            return;
        }
        clog_("fm: scan_begin refused — falling back to the audio sweep");
    }
    if (!hw && was) { cinder_tuner_stop(); g_fm_on = false; }
    cinder_tuner_set_progress_cb(fm_on_progress);
    int found[8] = {0};
    int n = cinder_tuner_scan(87500, 108000, found, 8);
    cinder_tuner_set_progress_cb(nullptr);
    cinder_fm_report_stations(found, n);
    if (!hw && was) {
        int rc = cinder_tuner_start(cinder_fm_khz());
        g_fm_on = (rc == 0);
        cinder_fm_report_playing(g_fm_on ? 1 : 0);
    } else if (hw) {
        // The sweep left the chip wherever it finished; put it back on the user's frequency.
        cinder_tuner_set_khz(cinder_fm_khz());
        // Only echo a read-back that actually read. GetFrequency has been seen to return 0 right
        // after a start on device, and the UI clamps whatever it is given into the band — so a 0
        // would silently drag the dial to 87.5 and leave it there.
        fm_report_actual();
    }
    char m[96];
    std::snprintf(m, sizeof m, "fm: scan (%s) found %d station(s)", hw ? "chip RSSI" : "audio", n);
    clog_(m);
}


// Radio out over Bluetooth. The tuner keeps playing; what changes is where the audio goes.
//
// FM audio is analogue into the codec, so it can only leave over Bluetooth by being DIGITISED
// first — `analog input device` = tuner puts it on the ADC, and hw:0,1 is where it lands. From
// there it is the same bridge USB-DAC uses, with a different source.
//
// The aerial and the output are INDEPENDENT: the cable only has to be in the jack to receive, not
// to be listened to. Cable in for reception, audio on LDAC.
//
// AudioInPlayerService and the bridge both want hw:0,1, so they cannot both run. Switching BT
// output on stops the local audio path; switching it off brings it back.
static void fm_btout_fn() {
    const bool want = cinder_fm_bt_out() != 0;
    fmrec_stop_now("Recording saved: changing the output ends it");
    if (!g_fm_on) { cinder_fm_report_bt_out(0); clog_("fm-bt: radio is off — nothing to send"); return; }
    if (want) {
        cinder_tuner_audio_stop();      // release hw:0,1 from AudioInPlayerService
        // PROVE the source before claiming to send it. MEASURED 2026-08-18: AudioInPlayerService
        // opens hw:0,1 and does NOT release it on Stop — the substream stays RUNNING for the rest
        // of the boot, and every open returns -EBUSY. Without this check the bridge starts, the
        // button lights, and nothing is transmitted, which is the worst of the three outcomes.
        int rms = cinder_tuner_capture_rms(300);
        if (rms < 0) {
            cinder_tuner_audio_start();          // put the radio back on the jack
            cinder_fm_report_bt_out(0);
            clog_("fm-bt: hw:0,1 is held by another process (-EBUSY) — cannot bridge. The radio "
                  "stays on the headphone jack.");
            return;
        }
        char m[128];
        std::snprintf(m, sizeof m, "fm-bt: capture source RMS=%d (0 would be silence)", rms);
        clog_(m);
        fmbt_start();
        g_fm_want_jack = !g_ldac_alive;
        cinder_fm_report_bt_out(g_ldac_alive ? 1 : 0);
        clog_(g_ldac_alive ? "fm-bt: bridging radio to Bluetooth" : "fm-bt: bridge failed to start");
    } else {
        ldac_stop();
        g_fm_want_jack = true;          // fm_bt_tick hands hw:0,1 back to the local path
        cinder_fm_report_bt_out(0);
    }
}
