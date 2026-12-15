// probe_viz_transport.h — --analyzer, --vizlab, --transport and --repeatsweep.
//
// Moved out of probe.cpp (2026-12-15); behaviour unchanged. Not self-contained: included once into probe.cpp at the point where this section used to sit, and relies on the helpers, includes and statics declared above it there.
#pragma once

// The analyzer body, run INSIDE Framework::StartForApplication with a Pump() thread going — see
// analyzer_probe below for why that is not optional.
static int analyzer_job(int mode) {
    std::fprintf(stderr, "[cinder-probe] analyzer: cinder_analyzer_start(mode=%d, 20Hz, default) …\n", mode);
    std::fflush(stderr);
    wd_arm(12);
    int rc = cinder_analyzer_start(mode, 20.0f, 0);
    wd_disarm();
    std::fprintf(stderr, "[cinder-probe] analyzer: start returned %d (%s)\n", rc,
        rc == 0 ? "OK" :
        rc == -1 ? "dlopen failed (lib absent)" :
        rc == -2 ? "missing symbol (dlsym)" :
        rc == -3 ? "GetInstance returned NULL" :
        rc == -4 ? "already started" : "?");
    std::fflush(stderr);
    if (rc != 0) return 1;

    clog_("analyzer: watching for spectrum frames (8s) — play audio now …");
    int vals[16];
    for (int i = 0; i < 16; ++i) {
        // Just wait — no render tick. See analyzer_job_entry: this process must not draw.
        int frames = cinder_analyzer_frames();
        if (i % 2 == 0) {
            int n = cinder_analyzer_last(vals, 16);
            std::fprintf(stderr, "[cinder-probe] analyzer: frames=%d bands=%d  vals[0..7]= %d %d %d %d %d %d %d %d\n",
                frames, n, vals[0], vals[1], vals[2], vals[3], vals[4], vals[5], vals[6], vals[7]);
            std::fflush(stderr);
        }
        usleep(500000);
    }
    int total = cinder_analyzer_frames();
    wd_arm(8); cinder_analyzer_stop(); wd_disarm();
    if (total > 0) {
        clog_("analyzer: PASS — frames flowed. The visualiser will work; note the printed band range "
              "(spectrum::from_bands auto-detects dBFS vs linear, so it should need no change). The "
              "shell enables the analyzer BY DEFAULT — cinder_viz.conf only turns it OFF.");
        return 0;
    }
    clog_("analyzer: started but NO frames — try the other mode (--analyzer 0), confirm audio is "
          "playing, or the service emits only while its own screen is foregrounded.");
    return 2;
}

static void analyzer_job_entry() {
    install_diagnostics();
    pst::core::Framework& fw = pst::core::Framework::GetReference();
    std::fprintf(stderr, "[cinder-probe] analyzer: job running (fw=%p) — starting Pump() thread\n",
                 (void*)&fw);
    g_pump_run = true;
    pthread_t th;
    if (pthread_create(&th, nullptr, pump_thread, &fw) != 0) {
        clog_("analyzer: pthread_create FAILED"); _exit(1);
    }
    usleep(300000);
    std::fprintf(stderr, "[cinder-probe] analyzer: %u pump ticks before connect\n", g_pump_ticks);
    // DELIBERATELY NO cinder_render_init(). The Home app is normally running while this probe is
    // used, and it owns the framebuffer: opening fb0 a second time and then calling
    // cinder_render_tick() would paint THIS process's (blank, Lock-screen) UI over the live app.
    // The frame counter lives in the listener and increments whether or not a renderer exists —
    // cinder_set_spectrum simply returns early when there is none — so the diagnostic loses
    // nothing. The old version did init a renderer "so set_spectrum has a target", which was true
    // and unnecessary.
    _exit(analyzer_job(g_an_mode));
}

// --analyzer [mode] — THE ENTRY POINT.
//
// This MUST run with pst::core::Framework started and pumped, and for a long time it did not.
// AudioAnalyzerService is a Sony service client exactly like PlayerService: the call marshals a
// request and the REPLY is dispatched by the framework's event looper. With no looper the
// out-params stay uninitialised and the service never does anything — which is the entire reason
// playback appeared broken for weeks (Connect "returned" a pointer, IsConnected read true from
// stack garbage, and the service logged nothing at all).
//
// So the old version of this probe would have reported "started but NO frames" on a perfectly good
// device, and the obvious conclusion — that the SetPassband fix did not work — would have been
// wrong. Same shape as the bug it was meant to help diagnose.
static int analyzer_probe(int mode) {
    g_an_mode = mode;
    install_diagnostics();
    clog_("analyzer: Framework::GetReference() …");
    pst::core::Framework& fw = pst::core::Framework::GetReference();
    std::fprintf(stderr, "[cinder-probe] analyzer: got Framework=%p BinderLastError=%d\n",
                 (void*)&fw, pst::core::Framework::GetBinderLastError());
    clog_("analyzer: StartForApplication(finish_job, true) …");
    int sr = fw.StartForApplication(std::function<void()>(&pump_finish), true);
    std::fprintf(stderr, "[cinder-probe] analyzer: StartForApplication returned %d\n", sr);
    analyzer_job_entry();
    return 0; // unreachable: analyzer_job_entry _exit()s with the real status
}

// ── --vizlab: measure the analyzer instead of guessing at it ─────────────────────────────────
//
// Everything the visualiser's quality depends on is a property of Sony's service that we can only
// read off the device: what the twelve-band ceiling really is, what Q does to the numbers, what
// SetCalcSamples changes, the true emit rate, and — the one that decides whether 24 bands are
// possible at all — how a running stream behaves when the passband table is swapped underneath it.
// Each phase leaves the previous state behind deliberately, so the run reads as one experiment.
//
// PLAY MUSIC while this runs. Takes ~30 s.

// The 12 log-spaced centres the shim now defaults to (32 Hz .. 16 kHz, ratio 1.76).
static const int kCentres12[12] = { 32, 56, 100, 175, 305, 540, 950, 1670, 2930, 5160, 9080, 16000 };
// 24 log-spaced centres over the same span (ratio 1.31); the even entries are set A, odd are set B,
// so alternating A and B gives a 24-band display at half the temporal rate — IF the swap is clean.
static const int kCentres24[24] = {
      32,   42,   55,   72,   94,  123,  161,  211,  277,  363,  475,  622,
     815, 1068, 1399, 1833, 2401, 3146, 4121, 5399, 7073, 9266, 12139, 16000 };

// Wall-clock milliseconds, monotonic — the swap COST is the whole question in P5, so it is
// measured rather than inferred from how many frames landed between two generations.
static unsigned vl_now_ms() {
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (unsigned)(ts.tv_sec * 1000u + ts.tv_nsec / 1000000u);
}

static void vl_set(const int* hz, const float* q, int n, const char* what) {
    cinder_passband_t pb[24];
    for (int i = 0; i < n && i < 24; ++i) { pb[i].hz = hz[i]; pb[i].q = q[i]; }
    wd_arm(6);
    unsigned t0 = vl_now_ms();
    int rc = cinder_analyzer_set_bands(pb, n);
    unsigned cost = vl_now_ms() - t0;
    wd_disarm();
    std::fprintf(stderr, "[vizlab] set_bands(%d) %-22s -> rc=%d in %u ms\n", n, what, rc, cost);
    std::fflush(stderr);
}

static void vl_set_q(float q, const char* what) {
    float qs[12];
    for (int i = 0; i < 12; ++i) qs[i] = q;
    vl_set(kCentres12, qs, 12, what);
}

// Print every frame that arrived since `from`, and return the new watermark. `detail` prints one
// line per frame (used for the swap test); otherwise only per-band min/max across the window.
static int vl_report(int from, const char* label, bool detail) {
    const int to = cinder_analyzer_log_count();
    int vals[24], gen = 0; unsigned ts = 0, prev_ts = 0;
    int lo[24], hi[24]; long long sum[24]; int cnt = 0, bands = 0;
    for (int i = 0; i < 24; ++i) { lo[i] = 0x7fffffff; hi[i] = 0; sum[i] = 0; }
    long long dt_sum = 0; int dt_n = 0;
    for (int i = from; i < to; ++i) {
        int n = cinder_analyzer_log_get(i, &ts, &gen, vals, 24);
        if (n <= 0) continue;
        if (n > bands) bands = n;
        unsigned prev_prev = prev_ts;
        if (prev_ts) { dt_sum += (long long)(ts - prev_ts); dt_n++; }
        prev_ts = ts;
        cnt++;
        for (int b = 0; b < n && b < 24; ++b) {
            if (vals[b] < lo[b]) lo[b] = vals[b];
            if (vals[b] > hi[b]) hi[b] = vals[b];
            sum[b] += vals[b];
        }
        if (detail) {
            // Values scaled to thousands: the question here is the SHAPE either side of a swap,
            // and twelve ten-digit numbers per line does not let an eye see a shape.
            std::fprintf(stderr, "[vizlab]   f%-4d gen=%-3d +%-4ums  %7d %7d %7d %7d %7d %7d %7d %7d %7d %7d %7d %7d\n",
                i, gen, dt_n ? (unsigned)(ts - prev_prev) : 0u,
                vals[0]/1000, vals[1]/1000, vals[2]/1000, vals[3]/1000, vals[4]/1000, vals[5]/1000,
                vals[6]/1000, vals[7]/1000, vals[8]/1000, vals[9]/1000, vals[10]/1000, vals[11]/1000);
        }
    }
    if (cnt == 0) {
        std::fprintf(stderr, "[vizlab] %-26s NO FRAMES\n", label);
        std::fflush(stderr);
        return to;
    }
    std::fprintf(stderr, "[vizlab] %-26s frames=%-4d bands=%-3d mean_dt=%lldms\n",
                 label, cnt, bands, dt_n ? dt_sum / dt_n : 0);
    for (int b = 0; b < bands && b < 24; ++b) {
        std::fprintf(stderr, "[vizlab]   band%-3d min=%-10d avg=%-10lld max=%-10d\n",
                     b, lo[b] == 0x7fffffff ? 0 : lo[b], sum[b] / cnt, hi[b]);
    }
    std::fflush(stderr);
    return to;
}

static int vizlab_job() {
    clog_("vizlab: starting analyzer (SPECTRUM, 20 Hz, service-default window) …");
    wd_arm(12);
    int rc = cinder_analyzer_start(CINDER_ANALYZER_SPECTRUM, 20.0f, 0);
    wd_disarm();
    std::fprintf(stderr, "[vizlab] start rc=%d\n", rc);
    if (rc != 0) { clog_("vizlab: start failed — nothing else can be measured"); return 1; }

    int wm = cinder_analyzer_log_count();
    usleep(2000000);
    wm = vl_report(wm, "P0 default table (Q=1.75)", false);

    // P1 — the twelve-band ceiling. If the service really ignores entries past the 12th, the frames
    // keep arriving with n=12 after a 24-entry table is installed. If it does NOT, this is where we
    // find out, and the whole 24-band question is answered in one line.
    float q24[24];
    for (int i = 0; i < 24; ++i) q24[i] = 3.7f;   // contiguous at a 1.31 ratio
    vl_set(kCentres24, q24, 24, "24 bands (cap test)");
    usleep(2000000);
    wm = vl_report(wm, "P1 24-band table", false);

    // P2 — what Q does. Sony's own player uses 456; the ctor default is 10; contiguous is 1.75.
    vl_set_q(456.0f, "Q=456 (Sony's app)");
    usleep(2000000);
    wm = vl_report(wm, "P2a Q=456", false);
    vl_set_q(10.0f, "Q=10 (service default)");
    usleep(2000000);
    wm = vl_report(wm, "P2b Q=10", false);
    vl_set_q(1.75f, "Q=1.75 (contiguous)");
    usleep(2000000);
    wm = vl_report(wm, "P2c Q=1.75", false);

    // P3 — the detector window (SetCalcSamples). Short = twitchy, long = smeared; this is the
    // "time window" a desktop analyser exposes.
    for (unsigned w : { 512u, 4096u, 16384u }) {
        wd_arm(6);
        int wrc = cinder_analyzer_set_window(w);
        wd_disarm();
        std::fprintf(stderr, "[vizlab] set_window(%u) -> rc=%d\n", w, wrc);
        usleep(2000000);
        char lbl[48];
        std::snprintf(lbl, sizeof lbl, "P3 window=%u", w);
        wm = vl_report(wm, lbl, false);
    }

    // P4 — the emit rate. Ask for 60 Hz and see what mean_dt comes back as.
    wd_arm(8); cinder_analyzer_stop(); wd_disarm();
    usleep(300000);
    wd_arm(12);
    rc = cinder_analyzer_start(CINDER_ANALYZER_SPECTRUM, 60.0f, 0);
    wd_disarm();
    std::fprintf(stderr, "[vizlab] restart at 60 Hz rc=%d\n", rc);
    wm = cinder_analyzer_log_count();
    usleep(2000000);
    wm = vl_report(wm, "P4 update_rate=60", false);

    // P5 — THE ONE THAT DECIDES 24 BANDS. Alternate set A and set B every 150 ms and print every
    // frame, so the settling behaviour after a coefficient swap is visible frame by frame: the
    // question is how many frames carry the transient before the values are trustworthy again.
    int hzA[12], hzB[12]; float qA[12];
    for (int i = 0; i < 12; ++i) { hzA[i] = kCentres24[i * 2]; hzB[i] = kCentres24[i * 2 + 1]; qA[i] = 3.7f; }
    // P5a — DOES a swap on a live stream land at all, and after how many frames? Interleaved
    // half-step tables cannot answer that: their profiles are so alike that a swap that never
    // applied and a swap that applied instantly look identical. Two tables that share no band at
    // all can: LOW is twelve centres under 500 Hz, HIGH is twelve above 2 kHz, and on any real
    // music their profiles are unmistakably different.
    static const int hzLOW[12]  = { 32, 45, 62, 85, 118, 160, 200, 250, 300, 355, 420, 500 };
    static const int hzHIGH[12] = { 2000, 2500, 3150, 4000, 5000, 6300, 8000, 10000, 11200, 12500, 14000, 16000 };
    clog_("vizlab: P5a LOW table (all <500 Hz) then HIGH (all >2 kHz) — a swap that lands shows a "
          "different SHAPE, and the frame it changes on is its latency");
    vl_set(hzLOW, qA, 12, "LOW (<500 Hz)");
    usleep(1200000);
    wm = vl_report(wm, "P5a LOW", true);
    vl_set(hzHIGH, qA, 12, "HIGH (>2 kHz)");
    usleep(1200000);
    wm = vl_report(wm, "P5a HIGH", true);

    // P5c — THE UNAMBIGUOUS ONE, and it needs no assumption about the music. Every band in the
    // table is given the SAME centre frequency: twelve identical filters must report twelve nearly
    // identical magnitudes. If the reported frame still looks like a spectrum — a descending curve
    // — then the table we installed is not the one being analysed, whatever the call returned.
    // P5a compares two tables against a moving target (the music) and can be argued with; this
    // cannot.
    {
        int flat[12];
        for (int rep = 0; rep < 2; ++rep) {
            const int hz = rep == 0 ? 100 : 8000;
            for (int i = 0; i < 12; ++i) flat[i] = hz;
            char lbl[48];
            std::snprintf(lbl, sizeof lbl, "FLAT all-%d Hz", hz);
            vl_set(flat, qA, 12, lbl);
            usleep(1500000);
            char rlbl[48];
            std::snprintf(rlbl, sizeof rlbl, "P5c flat %d Hz", hz);
            wm = vl_report(wm, rlbl, false);
        }
        // And the same flat table applied the way the shell applies one — installed BEFORE Start —
        // to separate "the service ignores SetPassband entirely" from "it only reads the table when
        // the monitor thread starts".
        wd_arm(8); cinder_analyzer_stop(); wd_disarm();
        usleep(300000);
        for (int i = 0; i < 12; ++i) flat[i] = 8000;
        vl_set(flat, qA, 12, "FLAT all-8000 (pre-start)");
        wd_arm(12);
        rc = cinder_analyzer_start(CINDER_ANALYZER_SPECTRUM, 20.0f, 0);
        wd_disarm();
        std::fprintf(stderr, "[vizlab] restart with flat table rc=%d\n", rc);
        wm = cinder_analyzer_log_count();
        usleep(1500000);
        wm = vl_report(wm, "P5c flat 8 kHz at Start", false);
    }

    // P5d — THE FEASIBILITY TEST for a 24-band display, made unambiguous the same way P5c was.
    // Alternating two REAL half-tables cannot be read frame by frame (band 3 of set A and band 3
    // of set B are different frequencies, both plausible numbers). Alternating two FLAT tables can:
    // every frame is a single number, and 100 Hz and 8 kHz are far enough apart in any music that
    // "which table produced this frame" is obvious. If the printed value alternates cleanly with
    // the generation, a multiplexed 24-band display is possible; if it lags or sticks, it is not.
    {
        int flatA[12], flatB[12];
        for (int i = 0; i < 12; ++i) { flatA[i] = 100; flatB[i] = 8000; }
        clog_("vizlab: P5d alternating FLAT 100 Hz / FLAT 8 kHz every 100 ms — the value must "
              "follow the generation for a multiplexed display to be possible");
        // Swept over the detector window as well, because the first run's answer was "the value
        // does swing, but it RAMPS over ~3 frames" — and a ramp is the level detector's own
        // averaging, which is the one part of that we can shorten. If a small window makes the
        // step land in one frame, a multiplexed 24-band display is on; if not, the ceiling stands.
        // DWELL SWEEP. One 100 ms run cannot separate "the swap does not land" from "the swap
        // lands but the filters have not settled": a bandpass needs several cycles of its own
        // centre frequency before its level means anything, which at 100 Hz is tens of ms before
        // the detector even starts averaging. So the table is alternated at four dwell times, and
        // what matters is the RATIO between the two tables' readings — at a dwell where the swap is
        // really being observed, the 100 Hz table and the 8 kHz table cannot report the same
        // number on music.
        for (int dwell_ms : { 1000, 500, 250, 100 }) {
            std::fprintf(stderr, "[vizlab] --- P5d dwell=%d ms ---\n", dwell_ms);
            wm = cinder_analyzer_log_count();
            for (int k = 0; k < 8; ++k) {
                vl_set(k % 2 ? flatB : flatA, qA, 12, k % 2 ? "flat 8 kHz" : "flat 100 Hz");
                usleep(dwell_ms * 1000);
            }
            char lbl[48];
            std::snprintf(lbl, sizeof lbl, "P5d dwell=%dms", dwell_ms);
            wm = vl_report(wm, lbl, true);
        }
    }

    // P5b — only meaningful if P5a showed the swap landing: alternate the two interleaved halves
    // of a 24-band table as fast as the emit rate allows, which is what a 24-band display would
    // have to do for every frame it drew.
    clog_("vizlab: P5b alternating the two halves of a 24-band table every 50 ms");
    wm = cinder_analyzer_log_count();
    for (int k = 0; k < 8; ++k) {
        vl_set(k % 2 ? hzB : hzA, qA, 12, k % 2 ? "set B (odd)" : "set A (even)");
        usleep(50000);
    }
    wm = vl_report(wm, "P5b A/B multiplex", true);

    wd_arm(8); cinder_analyzer_stop(); wd_disarm();
    clog_("vizlab: done. Frame values above are Sony's raw amplitudes (linear).");
    return 0;
}

static void vizlab_job_entry() {
    install_diagnostics();
    pst::core::Framework& fw = pst::core::Framework::GetReference();
    g_pump_run = true;
    pthread_t th;
    if (pthread_create(&th, nullptr, pump_thread, &fw) != 0) { clog_("vizlab: pthread_create FAILED"); _exit(1); }
    usleep(300000);
    // No cinder_render_init() — same reason as --analyzer: the Home app owns the framebuffer.
    _exit(vizlab_job());
}

static int vizlab_probe() {
    install_diagnostics();
    pst::core::Framework& fw = pst::core::Framework::GetReference();
    int sr = fw.StartForApplication(std::function<void()>(&pump_finish), true);
    std::fprintf(stderr, "[vizlab] StartForApplication returned %d\n", sr);
    vizlab_job_entry();
    return 0; // unreachable
}

// The --pump job: runs INSIDE pst::core::Framework::StartForApplication, i.e. with the framework
// up, plus our own Pump() thread so binder replies get dispatched even though (unlike a Sony app)
// nothing else is driving the loop. Everything else is identical to --play, so a difference in
// outcome isolates exactly one variable: the event loop.
static void pump_job() {
    install_diagnostics();
    pst::core::Framework& fw = pst::core::Framework::GetReference();
    std::fprintf(stderr, "[cinder-probe] pump: job running (fw=%p) — starting Pump() thread\n",
                 (void*)&fw);
    g_pump_run = true;
    pthread_t th;
    if (pthread_create(&th, nullptr, pump_thread, &fw) != 0) {
        clog_("pump: pthread_create FAILED"); _exit(1);
    }
    usleep(300000);
    std::fprintf(stderr, "[cinder-probe] pump: %u ticks before connect\n", g_pump_ticks);
    clog_("pump: cinder_audio_init(\"cinderprobe\") …");
    wd_arm(12);
    int ai = cinder_audio_init("cinderprobe");
    wd_disarm();
    std::fprintf(stderr, "[cinder-probe] pump: audio_init=%d BinderLastError=%d\n",
                 ai, pst::core::Framework::GetBinderLastError());
    int waited = 0;
    while (!cinder_audio_is_connected() && waited < 50) { usleep(100000); ++waited; }
    std::fprintf(stderr, "[cinder-probe] pump: IsConnected=%d after %d ms (%u ticks)\n",
                 cinder_audio_is_connected(), waited * 100, g_pump_ticks);
    // Reclaim a "Music" track leaked into hagodaemon by an earlier session that died without
    // shutting down (SoundService allows exactly one per type). Harmless when nothing is open.
    wd_arm(8);
    cinder_audio_close_player();
    wd_disarm();
    wd_arm(15);
    int pr = cinder_audio_play_tracks(
        const_cast<const char* const*>(g_pump_argv + 2), g_pump_argc - 2, 0);
    wd_disarm();
    std::fprintf(stderr, "[cinder-probe] pump: play_tracks=%d BinderLastError=%d\n",
                 pr, pst::core::Framework::GetBinderLastError());
    char uri[512];
    bool resumed = false;
    for (int i = 1; i <= 14; ++i) {
        sleep(1);
        int cur = -1, tot = -1;
        cinder_audio_position(&cur, &tot);
        wd_arm(8);
        int n = cinder_audio_current_uri(uri, sizeof uri);
        wd_disarm();
        std::fprintf(stderr,
                     "[cinder-probe] pump: t+%ds ticks=%u events=%u pos=%d/%d uri(%d)=%s\n",
                     i, g_pump_ticks, cinder_audio_listener_events(), cur, tot,
                     n, n > 0 ? uri : "(none)");
        // The graph reaches OMX_StatePause and stays there: position never moves. Escalate ONCE
        // to Resume() — the engine-level unpause — and keep watching the same counters, so the
        // log shows unambiguously whether Resume is the missing Play transition.
        if (!resumed && i >= 3 && cur <= 0) {
            resumed = true;
            clog_("pump: position not advancing — trying Resume() …");
            wd_arm(8); cinder_audio_resume(); wd_disarm();
        }
        // Which PCM device did Sony's stack actually open? This is the CPU-vs-hardware-DAC
        // answer: hw:0,4 = cxd3778gf-icx-lowpower (the low-power S-Master DAC path),
        // 0 = hires-out, 1 = standard, 2/3 = DSD.
        if (i == 5 || i == 12) {
            for (int d = 0; d <= 5; ++d) {
                char p[96];
                std::snprintf(p, sizeof p, "/proc/asound/card0/pcm%dp/sub0/status", d);
                FILE* f = std::fopen(p, "r");
                if (!f) continue;
                char st[64] = {0};
                if (std::fgets(st, sizeof st, f)) {
                    char* nl = std::strchr(st, '\n'); if (nl) *nl = 0;
                    if (std::strcmp(st, "closed") != 0)
                        std::fprintf(stderr, "[cinder-probe] pump:   ALSA pcm%dp = %s\n", d, st);
                }
                std::fclose(f);
            }
        }
        std::fflush(stderr);
    }
    clog_("pump: DONE — is audio playing?");
    // Release the player before dying, or the next run inherits a stuck Music track.
    // CINDER_KEEPPLAYING=1 leaves it running (to listen to the result over the headphones).
    const char* keep = getenv("CINDER_KEEPPLAYING");
    if (!(keep && keep[0] == '1')) { wd_arm(8); cinder_audio_close_player(); wd_disarm(); }
    std::fflush(stderr);
    // _exit for the same reason as --play: static teardown runs through Sony's stale vtables.
    _exit(pr == 0 ? 0 : 1);
}

// ── --transport : the Phase-3 playback unknowns, settled by measurement not by eye ──────────────
//
// Four items in DEVICE_CHECKLIST Phase 3 share a shape — a value RE recovered that nothing on the
// device ever confirmed — and all four are visible in the position/URI the listener already
// reports, so none of them actually needs a finger on the glass:
//
//   3a play-by-index   play_tracks(paths, n, start=1) must start on the SECOND path
//   3c drag-to-seek    media_origin_t::Begin == 0 — seek to a known ms, read the position back
//   3e repeat-one      OneTrackMode::On (== 2, measured 2026-08-26) — park near the end, see if
//                      the SAME uri restarts
//   3f queue end       no repeat-all primitive is known; this records what the state DOES
//
// Runs inside StartForApplication with the pump going, exactly like --pump; without that every
// value below is uninitialised stack.
//   --transport <trackA> <trackB>
static const char* base_(const char* p) {
    const char* s = std::strrchr(p, '/');
    return s ? s + 1 : p;
}

// Wait for the position to be reported at all (the listener needs one update), then settle.
static int tpos_(int* cur, int* tot, int tries) {
    for (int i = 0; i < tries; ++i) {
        sleep(1);
        *cur = -1; *tot = -1;
        if (cinder_audio_position(cur, tot) && *tot > 0) return 1;
    }
    return 0;
}

// The engine REJECTS SeekTime while it is streaming — MediaEnginePlayer.cc:221 logs
// "SeekTime(): Bad parameter. ignored" for every origin and every offset, including 0.
// cinder_audio_seek_ms() already knows this and wraps the call in a transport-level
// pause/resume; cinder_audio_seek_ms_origin() is the RAW call and does not. Driving the raw
// one mid-playback is what made 3c and 3e read INCONCLUSIVE on 2026-08-26 — the seek never
// happened, so 3e never reached the end either. Pause around it, exactly like the shipping path.
static int seek_origin_paused(int origin, int ms) {
    const bool resume = cinder_audio_is_playing() != 0;
    if (resume) cinder_audio_pause();
    int rc = cinder_audio_seek_ms_origin(origin, ms);
    if (resume) cinder_audio_play();
    return rc;
}

// ── --repeatsweep : find the real OneTrackMode::On ───────────────────────────────────────────
// {Off=0,On=1} is an assumption in playerservice_abi.hpp that the device refused on 2026-08-26:
// repeat-one applied BEFORE SetTrackSequence still let the track run to the end and stop. The
// value is a plain int serialised inside the sequence, so sweep it and watch for a wrap. Each
// value costs one seek to 6 s from the end plus ~10 s of watching.
static void repeatsweep_job() {
    install_diagnostics();
    pst::core::Framework& fw = pst::core::Framework::GetReference();
    g_pump_run = true;
    pthread_t th;
    if (pthread_create(&th, nullptr, pump_thread, &fw) != 0) {
        clog_("repeatsweep: pthread_create FAILED"); _exit(1);
    }
    usleep(300000);
    int ai = cinder_audio_init("cinder-probe-repeatsweep");
    std::fprintf(stderr, "[cinder-probe] repeatsweep: audio_init=%d IsConnected=%d\n",
                 ai, cinder_audio_is_connected());
    if (ai != 0) { clog_("repeatsweep: not connected"); _exit(1); }

    const char* T = g_pump_argv[2];
    int lo = 0, hi = 7;
    if (g_pump_argc > 3) lo = hi = atoi(g_pump_argv[3]);
    int cur = 0, tot = 0, n = 0; char uri[512];

    for (int v = lo; v <= hi; ++v) {
        std::fprintf(stderr, "[cinder-probe] repeatsweep: ── OneTrackMode = %d ──\n", v);
        cinder_audio_set_one_track_raw(v);
        const char* solo[1] = { T };
        wd_arm(15); cinder_audio_play_tracks(solo, 1, 0); wd_disarm();
        char base0[512] = {0};
        wd_arm(8); cinder_audio_current_uri(base0, sizeof base0); wd_disarm();
        if (!tpos_(&cur, &tot, 8) || tot < 12000) { clog_("repeatsweep: no position/duration"); continue; }
        wd_arm(10); seek_origin_paused(0, tot - 6000); wd_disarm();
        int wrapped = 0;
        for (int i = 0; i < 12; ++i) {
            sleep(1);
            cinder_audio_position(&cur, &tot);
            wd_arm(8); n = cinder_audio_current_uri(uri, sizeof uri); wd_disarm();
            int playing = cinder_audio_is_playing();
            std::fprintf(stderr, "[cinder-probe] repeatsweep: v=%d t+%ds pos=%d/%d playing=%d uri=%s\n",
                         v, i + 1, cur, tot, playing, n > 0 ? base_(uri) : "(none)");
            if (cur >= 0 && cur < 5000 && playing) { wrapped = 1; break; }
        }
        std::fprintf(stderr, "[cinder-probe] repeatsweep: v=%d -> %s\n",
                     v, wrapped ? "REPEATED (this is On)" : "stopped at end");
        if (wrapped) {
            std::fprintf(stderr, "[cinder-probe] repeatsweep: RESULT OneTrackMode::On == %d\n", v);
            break;
        }
    }
    cinder_audio_set_one_track_raw(-1);
    cinder_audio_release_sequence();
}

static void transport_job() {
    install_diagnostics();
    pst::core::Framework& fw = pst::core::Framework::GetReference();
    std::fprintf(stderr, "[cinder-probe] transport: job running (fw=%p) — starting Pump()\n",
                 (void*)&fw);
    g_pump_run = true;
    pthread_t th;
    if (pthread_create(&th, nullptr, pump_thread, &fw) != 0) {
        clog_("transport: pthread_create FAILED"); _exit(1);
    }
    usleep(300000);
    wd_arm(12); int ai = cinder_audio_init("cindertrans"); wd_disarm();
    int waited = 0;
    while (!cinder_audio_is_connected() && waited < 50) { usleep(100000); ++waited; }
    std::fprintf(stderr, "[cinder-probe] transport: audio_init=%d IsConnected=%d\n",
                 ai, cinder_audio_is_connected());
    if (ai != 0) { clog_("transport: not connected — nothing below would mean anything"); _exit(1); }
    wd_arm(8); cinder_audio_close_player(); wd_disarm();

    const char* A = g_pump_argv[2];
    const char* B = g_pump_argv[3];
    char uri[512];
    int cur = -1, tot = -1;
    int pass3a = 0, pass3c = 0, pass3e = 0;

    // ── 3a — play-by-index ───────────────────────────────────────────────────────────────────
    clog_("transport: [3a] play_tracks({A,B}, start=1) — expect the SECOND track");
    const char* two[2] = { A, B };
    wd_arm(15);
    int pr = cinder_audio_play_tracks(two, 2, 1);
    wd_disarm();
    tpos_(&cur, &tot, 8);
    wd_arm(8); int n = cinder_audio_current_uri(uri, sizeof uri); wd_disarm();
    std::fprintf(stderr, "[cinder-probe] transport: [3a] play_tracks=%d pos=%d/%d uri=%s\n",
                 pr, cur, tot, n > 0 ? base_(uri) : "(none)");
    if (n > 0 && std::strcmp(base_(uri), base_(B)) == 0) {
        pass3a = 1; clog_("transport: [3a] PASS — start index selected the second path");
    } else {
        std::fprintf(stderr, "[cinder-probe] transport: [3a] FAIL — wanted %s\n", base_(B));
    }

    // ── 3c — seek origin: is media_origin_t::Begin really 0? ─────────────────────────────────
    // Begin=0 means the ms is measured from the START of the track, so seeking to 60 s must land
    // at ~60 s whatever the current position is. If 0 were really Current, it would land at
    // now+60 s instead — which is the 2026-07-28 bug: the bar follows the finger, audio does not.
    if (tot > 70000) {
        clog_("transport: [3c] seek_ms_origin(origin=0, 60000) — expect ~60000, not now+60000");
        // Let the engine settle first. Seeking at pos=73 ms — before the demuxer has really
        // started — read back 0/0 and made this INCONCLUSIVE on an otherwise good run.
        for (int w = 0; w < 20 && cur < 1000; ++w) { usleep(200000); cinder_audio_position(&cur, &tot); }
        int before = cur;
        wd_arm(10); int sr = seek_origin_paused(0, 60000); wd_disarm();
        sleep(3);
        cinder_audio_position(&cur, &tot);
        std::fprintf(stderr, "[cinder-probe] transport: [3c] seek rc=%d before=%d after=%d/%d\n",
                     sr, before, cur, tot);
        if (cur > 56000 && cur < 70000) {
            pass3c = 1;
            clog_("transport: [3c] PASS — origin 0 is BEGIN (absolute); drag-to-seek lands where dropped");
        } else if (cur > before + 50000) {
            clog_("transport: [3c] FAIL — origin 0 behaves as CURRENT (relative). Begin is NOT 0.");
        } else {
            clog_("transport: [3c] INCONCLUSIVE — position did not move as either origin predicts");
        }
    } else {
        clog_("transport: [3c] SKIPPED — track shorter than 70 s, pick a longer one");
    }

    // ── 3e — repeat-one: does the OneTrackMode::On we ship actually repeat? ──────────────────
    // Park 6 s from the end with repeat-one ON. If On==1 the SAME uri restarts near zero; if the
    // enum is wrong the sequence advances to the next track instead.
    clog_("transport: [3e] set_repeat_one(1), then park 6 s from the end …");
    wd_arm(8); int rr = cinder_audio_set_repeat_one(1); wd_disarm();
    std::fprintf(stderr, "[cinder-probe] transport: [3e] set_repeat_one=%d (0=applied live)\n", rr);
    char before_uri[512] = {0};
    wd_arm(8); cinder_audio_current_uri(before_uri, sizeof before_uri); wd_disarm();
    if (tot > 12000) {
        wd_arm(10); seek_origin_paused(0, tot - 6000); wd_disarm();
        int wrapped = 0, changed = 0;
        for (int i = 0; i < 14; ++i) {
            sleep(1);
            cinder_audio_position(&cur, &tot);
            wd_arm(8); n = cinder_audio_current_uri(uri, sizeof uri); wd_disarm();
            if (n > 0 && std::strcmp(base_(uri), base_(before_uri)) != 0) changed = 1;
            if (cur >= 0 && cur < 5000) wrapped = 1;
            std::fprintf(stderr, "[cinder-probe] transport: [3e] t+%ds pos=%d/%d uri=%s\n",
                         i + 1, cur, tot, n > 0 ? base_(uri) : "(none)");
            if (wrapped || changed) break;
        }
        if (wrapped && !changed) {
            pass3e = 1;
            clog_("transport: [3e] PASS — same track restarted: the OneTrackMode::On we ship (2) repeats");
        } else if (changed) {
            clog_("transport: [3e] FAIL — the sequence ADVANCED with repeat-one on: wrong On value");
        } else {
            clog_("transport: [3e] INCONCLUSIVE — never reached the end inside the window");
        }
    }

    // ── 3e-sticky — the SAME question, asked down the path that actually works ───────────────
    // 3e above sets repeat-one on a sequence the service is ALREADY pulling from. player_shim's
    // own comment flags that as the unsynchronised case: SetOneTrackMode there is a store into an
    // object we own, made after SetTrackSequence has already handed the service its copy. If that
    // is the reason 3e did not repeat, then the enum is fine and only the LIVE toggle is broken —
    // a different bug with a different fix. cinder_audio_play_tracks applies the sticky flag
    // BEFORE SetTrackSequence, so setting it first and building a fresh single-track sequence
    // asks purely "is the shipped OneTrackMode::On right", with no live-toggle in the way.
    clog_("transport: [3e-sticky] set_repeat_one(1) FIRST, then a fresh single-track sequence …");
    wd_arm(8); int rs = cinder_audio_set_repeat_one(1); wd_disarm();
    std::fprintf(stderr, "[cinder-probe] transport: [3e-sticky] set_repeat_one=%d (1=sticky only, no live seq)\n", rs);
    {
        const char* solo[1] = { B };
        wd_arm(15); cinder_audio_play_tracks(solo, 1, 0); wd_disarm();
        char s_uri[512] = {0};
        wd_arm(8); cinder_audio_current_uri(s_uri, sizeof s_uri); wd_disarm();
        if (tpos_(&cur, &tot, 8) && tot > 12000) {
            wd_arm(10); seek_origin_paused(0, tot - 6000); wd_disarm();
            int wrapped = 0, changed = 0;
            for (int i = 0; i < 14; ++i) {
                sleep(1);
                cinder_audio_position(&cur, &tot);
                wd_arm(8); n = cinder_audio_current_uri(uri, sizeof uri); wd_disarm();
                if (n > 0 && std::strcmp(base_(uri), base_(s_uri)) != 0) changed = 1;
                if (cur >= 0 && cur < 5000) wrapped = 1;
                std::fprintf(stderr,
                             "[cinder-probe] transport: [3e-sticky] t+%ds pos=%d/%d playing=%d uri=%s\n",
                             i + 1, cur, tot, cinder_audio_is_playing(), n > 0 ? base_(uri) : "(none)");
                if (wrapped || changed) break;
            }
            if (wrapped && !changed) {
                pass3e = 1;
                clog_("transport: [3e-sticky] PASS — the shipped OneTrackMode::On IS correct; the live "
                      "toggle in cinder_audio_set_repeat_one is what does not reach the service.");
            } else if (changed) {
                clog_("transport: [3e-sticky] FAIL — advanced even on the sticky path: wrong On value");
            } else {
                clog_("transport: [3e-sticky] FAIL — parked at the end and stopped. Repeat-one does "
                      "not repeat on either path; wrong On value, or the mode needs more than this enum.");
            }
        }
    }

    // ── 3f — what happens when the queue runs out (no repeat-all primitive is known) ──────────
    // Not a pass/fail: the checklist asks for an OBSERVATION of the play state at the boundary.
    clog_("transport: [3f] repeat-one OFF, single-track sequence, park 6 s from the end …");
    wd_arm(8); cinder_audio_set_repeat_one(0); wd_disarm();
    const char* one[1] = { A };
    wd_arm(15); cinder_audio_play_tracks(one, 1, 0); wd_disarm();
    if (tpos_(&cur, &tot, 8) && tot > 12000) {
        wd_arm(10); seek_origin_paused(0, tot - 6000); wd_disarm();
        for (int i = 0; i < 14; ++i) {
            sleep(1);
            cinder_audio_position(&cur, &tot);
            wd_arm(8); n = cinder_audio_current_uri(uri, sizeof uri); wd_disarm();
            std::fprintf(stderr,
                         "[cinder-probe] transport: [3f] t+%ds pos=%d/%d playing=%d state=%u uri=%s\n",
                         i + 1, cur, tot, cinder_audio_is_playing(), cinder_audio_play_state(),
                         n > 0 ? base_(uri) : "(none)");
        }
        clog_("transport: [3f] OBSERVATION recorded above — read the state/playing columns at the "
              "boundary; that is what a repeat-all would have to override.");
    }

    std::fprintf(stderr, "[cinder-probe] transport: SUMMARY 3a=%s 3c=%s 3e=%s (3f is an observation)\n",
                 pass3a ? "PASS" : "FAIL", pass3c ? "PASS" : "FAIL/INCONCLUSIVE",
                 pass3e ? "PASS" : "FAIL/INCONCLUSIVE");
    const char* keep = getenv("CINDER_KEEPPLAYING");
    if (!(keep && keep[0] == '1')) { wd_arm(8); cinder_audio_close_player(); wd_disarm(); }
    g_pump_run = false;
    std::fflush(nullptr);
    _exit((pass3a && pass3c && pass3e) ? 0 : 2);
}
