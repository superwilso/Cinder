// bt_nfc.cpp — Bluetooth: NFC tap-to-pair: the reader, and when it looks for a tag.
//
// Compiled on its own: bt_nfc.h is what the shell calls, shell.h is what this borrows from it.
//
// THREADS. The listener runs on Sony's framework looper: it writes the tapped address and name under
// g_nfc_mx, then sets g_nfc_tapped. nfc_open_thread only opens the reader. Everything else here,
// nfc_take_tap() included, is the render thread's; the address a tap asked to connect once paired
// is the render thread's alone, so it takes no lock.
#include "bt_nfc.h"

#include <csignal>
#include <cstdint>
#include <cstdio>
#include <dlfcn.h>
#include <pthread.h>

#include "shell.h"

namespace {

// ── NFC tap-to-pair ─────────────────────────────────────────────────────────────────────────────
//
// PROVEN ON DEVICE 2026-08-11, with a WH-1000XM4 held against the rear panel. Until that tap the
// Home app deliberately had no NFC dependency at all (the libNfcService rule: no DT_NEEDED for a
// path whose payload read has never executed). It has now executed, so this wires it — still by
// dlopen, because the rule's second half stands: a library this optional must never be able to stop
// the launcher.
//
// WHAT THE PREVIOUS ROUNDS GOT WRONG. `Start(0)` was called for a fortnight and read as working
// because it "returned 1" and the controller appeared in logcat. `NfcService::Start`
// (libNfcService.so @0x7a40) says otherwise:
//
//     if (state == 3) return 3;                  // already started
//     ret = 1;                                   // the DEFAULT is failure
//     if (mode==1) nf=1; else if (mode==2) nf=2; else if (mode==3) nf=0; else goto out;
//     NF_start2(.., nf); state = 2; ret = 0;
//
// Valid modes are 1, 2, 3 and nothing else; 0 falls straight to the failure exit. The controller
// powering up was `Open`'s NF_initialize, not Start. Mode 1 is the one that reads tags: measured
// rc=0 with GetCurrentMode moving 0 -> 1, and a tag callback within seconds.
//
// The payload, recovered from that tap rather than guessed:
//
//     +0x00  std::vector<uint8_t> addr    00:00:5E:00:53:01
//     +0x0c  uint32               cod     0x240404 (class-of-device: headphones)
//     +0x10  std::vector<uint8_t>         16 bytes — the OOB block
//     +0x1c  std::string          name    "WH-1000XM4"
//
// Only `addr` and `name` are read here. The 16-byte block at +0x10 is almost certainly the OOB
// pairing material, but nothing needs it: `Pairing(addr)` is the same call the Devices screen's
// FOUND rows already use, and it is proven. Reading a field we have no use for would be risk
// without benefit.
static pthread_mutex_t g_nfc_mx = PTHREAD_MUTEX_INITIALIZER;
static std::vector<unsigned char> g_nfc_addr;      // guarded by g_nfc_mx
static std::string                g_nfc_name;      // guarded by g_nfc_mx
static volatile sig_atomic_t      g_nfc_tapped = 0;

struct CinderNfcListener {
    virtual ~CinderNfcListener() {}                                  // slots 0, 1
    virtual void OnBluetoothOob(const void* oob) {                   // slot 2
        if (!oob) return;
        const unsigned char* b = (const unsigned char*)oob;
        const std::vector<unsigned char>* addr =
            reinterpret_cast<const std::vector<unsigned char>*>(oob);
        const std::string* name = reinterpret_cast<const std::string*>(b + 0x1c);
        // Runs on the framework looper: copy under the lock and get out. Everything that talks to a
        // pst client happens on the render thread, same rule as the BT listener.
        pthread_mutex_lock(&g_nfc_mx);
        try {
            g_nfc_addr = *addr;
            g_nfc_name = *name;
        } catch (...) { g_nfc_addr.clear(); g_nfc_name.clear(); }
        pthread_mutex_unlock(&g_nfc_mx);
        g_nfc_tapped = 1;
        // Don't wait out the ~1 Hz housekeeping interval: a tap is a deliberate gesture and the
        // second it costs here is a second of the user holding headphones against the back of the
        // player wondering whether it registered.
        g_house_due = true;
    }
    virtual void OnUnknownTag(const void*) {                         // slot 3
        clog_("nfc: a tag was read but it is not a Bluetooth OOB record — ignoring");
    }
    virtual void OnHostCardEmulation(const void*) {}                 // slot 4
};
static CinderNfcListener g_nfc_listener;   // static: the proxy keeps a RAW pointer
static void* g_nfc_client = nullptr;
static bool  g_nfc_running = false;
static volatile int g_nfc_open = 0; // 0 closed, 1 opening (nfc_open_thread), 2 open, 3 open but Start never returned
static int   g_nfc_arm_tries = 0;   // bounds the retry; see the render loop
static long  g_nfc_start_ms = 0;    // how long the last Start() took: it runs on the render loop
// How hard to try to bring the reader up, and how far apart. BOTH halves matter: the count alone
// is meaningless in a block that runs per-frame (see the render loop's NFC section).
enum { NFC_ARM_TRIES = 10, NFC_ARM_EVERY_MS = 2000 };

enum { VIDX_NfcOpen = 4, VIDX_NfcStart = 5, VIDX_NfcStop = 7, VIDX_NfcClose = 8,
       VIDX_NfcGetCurrentMode = 9, VIDX_NfcAddListener = 10, VIDX_NfcRemoveListener = 11 };

// Open() takes 0.75 s, and it ran on the render loop each time the radio came back from "Turn off
// when idle": a frozen screen (744 and 773 ms, 12-01). Only Open is called here, and nothing else
// touches the client until it is done. If it never comes back the reader stays off, no more.
static void* nfc_open_thread(void*) {
    sigset_t sa; sigemptyset(&sa); sigaddset(&sa, SIGALRM);
    pthread_sigmask(SIG_BLOCK, &sa, nullptr);
    const long long t0 = now_ms();
    try { ((int (*)(void*))(*(void***)g_nfc_client)[VIDX_NfcOpen])(g_nfc_client); } catch (...) {}
    char m[64];
    std::snprintf(m, sizeof m, "nfc: reader opened in %lld ms", now_ms() - t0);
    clog_(m);
    g_nfc_open = 2;
    return nullptr;
}

static void nfc_stop();

// Bring the reader up, in two calls: the first opens it on its own thread, the second, once that is
// done, starts the polling. Safe to call repeatedly; returns false and stays quiet on a device where
// the library is missing, which is the whole reason it is dlopen'd.
static bool nfc_start() {
    if (g_nfc_running) return true;
    static bool tried = false;
    if (!g_nfc_client && !tried) {
        tried = true;
        void* h = dlopen("libNfcService.so", RTLD_NOW);
        if (!h) { clog_("nfc: libNfcService.so unavailable — tap-to-pair off"); return false; }
        typedef void* (*mk)(void);
        mk f = (mk)dlsym(h, "_ZN3pst8services23NfcServiceClientFactory14CreateInstanceEv");
        if (!f) { clog_("nfc: NfcServiceClientFactory symbol missing"); return false; }
        try { g_nfc_client = f(); } catch (...) { g_nfc_client = nullptr; }
    }
    if (!g_nfc_client || g_nfc_open == 1) return false;
    void** vt = *(void***)g_nfc_client;
    typedef int (*fn0)(void*);
    typedef int (*fnu)(void*, const unsigned*);
    typedef int (*fnadd)(void*, void*, const std::string*);
    try {
        if (g_nfc_open == 0) {
            std::string key("");
            ((fnadd)vt[VIDX_NfcAddListener])(g_nfc_client, (void*)&g_nfc_listener, &key);
            g_nfc_open = 1;
            pthread_attr_t at;
            pthread_attr_init(&at);
            pthread_attr_setdetachstate(&at, PTHREAD_CREATE_DETACHED);
            pthread_t th;
            if (pthread_create(&th, &at, nfc_open_thread, nullptr) != 0) nfc_open_thread(nullptr);
            pthread_attr_destroy(&at);
            return false;
        }
        g_nfc_open = 2;
        unsigned mode = 1;                      // the tag-reading mode; see the note above
        const long long nfc_t0 = now_ms();
        int rc = ((fnu)vt[VIDX_NfcStart])(g_nfc_client, &mode);
        g_nfc_start_ms = (long)(now_ms() - nfc_t0);
        int md = ((fn0)vt[VIDX_NfcGetCurrentMode])(g_nfc_client);
        char m[128];
        std::snprintf(m, sizeof m, "nfc: Start(1) rc=%d mode=%d%s", rc, md,
                      (rc == 0 || rc == 3) ? " — tap-to-pair armed" : " — NOT armed");
        clog_(m);
        // Start() alone runs on the render loop. Say so when it is long enough to be felt as a hitch.
        if (g_nfc_start_ms >= 50) {
            std::snprintf(m, sizeof m, "nfc: arming took %ld ms on the render loop", g_nfc_start_ms);
            clog_(m);
        }
        g_nfc_running = (rc == 0 || rc == 3);
    } catch (...) { clog_("nfc: bring-up threw"); g_nfc_running = false; }
    if (!g_nfc_running) nfc_stop();   // the next try opens it again
    return g_nfc_running;
}

static bool g_nfc_paused = false;   // polling stopped for a dark screen; the reader is still open

static void nfc_stop() {
    if (!g_nfc_client || g_nfc_open != 2) return;
    void** vt = *(void***)g_nfc_client;
    typedef int (*fn0)(void*);
    typedef int (*fnrem)(void*, unsigned);
    try {
        if (g_nfc_running) ((fn0)vt[VIDX_NfcStop])(g_nfc_client);
        ((fn0)vt[VIDX_NfcClose])(g_nfc_client);
        ((fnrem)vt[VIDX_NfcRemoveListener])(g_nfc_client, (unsigned)(uintptr_t)&g_nfc_listener);
    } catch (...) {}
    g_nfc_running = false;
    g_nfc_paused = false;
    g_nfc_open = 0;
    clog_("nfc: reader stopped");
}

// ── NO POLLING BEHIND A DARK SCREEN (2026-10-05) ────────────────────────────────────────────────
// The reader looks for a tag for as long as it is started, and it was started for as long as the
// radio was on: every hour of screen-off listening in a pocket, looking for headphones to pair
// with. A tap is done with the player in the hand and the screen lit.
//
// STOP AND START ONLY — the reader stays open and the listener stays registered. The first cut
// used nfc_stop()/nfc_start(), and measured on the player the way back cost 0.78 s ON THE RENDER
// LOOP at every wake (Power pressed at 74.14 s, armed at 74.92 s, and the Power release was not
// read until 1.34 s after the press). Start() alone is under 50 ms; the rest is Open().
// If the bare Start is refused, the reader is closed properly and the bounded arm loop brings it
// up the long way: slower once, never stuck off.
static void nfc_pause() {
    if (!g_nfc_client || !g_nfc_running || g_nfc_paused) return;
    void** vt = *(void***)g_nfc_client;
    typedef int (*fn0)(void*);
    try { ((fn0)vt[VIDX_NfcStop])(g_nfc_client); } catch (...) {}
    g_nfc_paused = true;
    clog_("nfc: polling stopped while the screen is dark (the reader stays open)");
}
static void nfc_resume() {
    if (!g_nfc_client || !g_nfc_running || !g_nfc_paused) return;
    void** vt = *(void***)g_nfc_client;
    typedef int (*fnu)(void*, const unsigned*);
    int rc = -1;
    const long long t0 = now_ms();
    try { unsigned mode = 1; rc = ((fnu)vt[VIDX_NfcStart])(g_nfc_client, &mode); } catch (...) {}
    char m[112];
    std::snprintf(m, sizeof m, "nfc: polling again, Start(1) rc=%d in %lld ms", rc, now_ms() - t0);
    clog_(m);
    g_nfc_paused = false;
    if (rc != 0 && rc != 3) {
        clog_("nfc: the reader would not start again as it stood — closing it and arming from scratch");
        nfc_stop();
    }
}

// The address a tap asked us to connect once the pairing table catches up. Empty = nothing pending.
// A pairing does NOT bring up A2DP by itself, and OnNotifyPairingComplete fires before the link key
// is even visible (see analysis/G_bt_nfc/RE_findings.md, round 2026-07-30d) — so the connect has to
// wait for the paired-list recheck rather than follow the Pairing call.
static std::vector<unsigned char> g_nfc_connect_after_pair;

}  // namespace

bool nfc_tapped() {
    if (!g_nfc_tapped) return false;
    g_nfc_tapped = 0;
    return true;
}

void nfc_take_tap(std::vector<unsigned char>& addr, std::string& name) {
    pthread_mutex_lock(&g_nfc_mx);
    addr.swap(g_nfc_addr);
    name.swap(g_nfc_name);
    pthread_mutex_unlock(&g_nfc_mx);
}

const std::vector<unsigned char>& nfc_connect_after_pair() { return g_nfc_connect_after_pair; }

void nfc_set_connect_after_pair(const std::vector<unsigned char>& addr) {
    g_nfc_connect_after_pair = addr;
}

// Every frame. NFC tap-to-pair. The reader is armed whenever the radio is on and stopped when it is
// off — a tap is only useful if there is a Bluetooth stack to hand the address to, and
// leaving the NFC controller running with the radio down would burn power for nothing.
// Both calls are cheap no-ops once they have taken effect.
void nfc_tick() {
    const bool want_nfc = cinder_get_bt_on() != 0;
    static long long last_nfc_arm_ms = 0;
    // (Opened on its thread and not wanted any more: running is false, and it is closed.)
    if (g_nfc_open != 1 && (want_nfc != g_nfc_running || (!want_nfc && g_nfc_open == 2))) {
        if (!want_nfc) {
            run_guarded("loop: NFC disarm", 8, nfc_stop);
        } else if (g_nfc_open == 2   // opened a moment ago: the second half of that try
                   || (g_nfc_arm_tries < NFC_ARM_TRIES
                       && now_ms() - last_nfc_arm_ms >= NFC_ARM_EVERY_MS)) {
            // BOUNDED, AND PACED ON THE WALL CLOCK.
            //
            // `nfc_start()` leaves g_nfc_running false when it fails, and the test
            // above is "want != have" — so a permanent failure (no libNfcService, a
            // service that refuses every mode) would re-run three IPC calls on EVERY
            // frame, which is the poll-storm shape that caused the audio stutter
            // (docs/DEVICE_TESTS.md section 7). Hence the count.
            //
            // But THIS BLOCK IS NOT THE 1 Hz HOUSEKEEPING — it sits in the per-frame
            // half of the render loop, and the screen is on at boot, so it ran at
            // ~60 Hz. Five attempts paced by nothing were therefore spent in about 80
            // MILLISECONDS of the first frame after deferred init, long before
            // NfcService is answering. The retry that was written to "ride out a
            // service that is still coming up at boot" could not survive one blink of
            // it, and the log line it printed —
            //   nfc: reader would not start — tap-to-pair off for this session
            // — was true for the rest of the session, with no way back short of
            // toggling the radio. Reported 2026-08-23 as "nfc not pairing or
            // connecting automatically with just nfc".
            //
            // A wall-clock gate is what the original comment assumed it had: ten
            // attempts, one every two seconds, is ~20 s of patience for the same three
            // IPC calls the count was there to limit.
            last_nfc_arm_ms = now_ms();
            if (g_nfc_open != 2) g_nfc_arm_tries++;
            run_guarded("loop: NFC arm", 8, []() { nfc_start(); });
            if (g_nfc_open == 2 && !g_nfc_running) g_nfc_open = 3;   // the guard cut it off
            if (!g_nfc_running && g_nfc_open != 1 && g_nfc_arm_tries >= NFC_ARM_TRIES)
                clog_("nfc: reader would not start — tap-to-pair off for this session");
        }
    }
    // A radio toggle is the user asking again, so it re-earns the attempts.
    if (!want_nfc) { g_nfc_arm_tries = 0; last_nfc_arm_ms = 0; }
    // The screen only pauses the poll (see nfc_pause). Thirty dark seconds first, so a
    // glance at the clock costs nothing; back on within a frame of the screen.
    static long long nfc_dark_since_ms = 0;
    if (g_screen_on) nfc_dark_since_ms = 0;
    else if (nfc_dark_since_ms == 0) nfc_dark_since_ms = now_ms();
    const bool nfc_dark = nfc_dark_since_ms != 0 && now_ms() - nfc_dark_since_ms >= 30000;
    if (g_nfc_running && nfc_dark && !g_nfc_paused)
        run_guarded("loop: NFC pause", 8, nfc_pause);
    else if (g_nfc_running && !nfc_dark && g_nfc_paused)
        run_guarded("loop: NFC resume", 8, nfc_resume);
}
