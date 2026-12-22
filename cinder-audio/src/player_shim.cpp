// player_shim.cpp — C++ implementation of the cinder_audio.h C ABI. Wraps Sony's exported
// PlayerService client (libPlayerServiceClient.so). Built with clang -stdlib=libc++ and
// linked against the device libPlayerServiceClient/.../libc++ (same toolchain as cinder-home;
// see ../README.md). STATUS: built + linked into cinder-home/cinder-probe; control calls
// RE-verified; PlayStatus is read for the URI (+0x6c) — position/duration offsets pending the
// on-device hex dump (cinder_audio_dump_status, used by cinder-probe --discover).
#include "playerservice_abi.hpp"
#include "cinder_audio.h"
#include "play_motion.h"
#include "player_worker.h"

#include <atomic>
#include <cstdlib>
#include <functional>
#include <pthread.h>
#include <signal.h>
#include <time.h>
#include <unistd.h>
#include <memory>
#include <string>
#include <vector>
#include <cstring>
#include <cstdio>

namespace ps = pst::services::playerservice;
namespace pl = pst::playservice;

namespace psu = pst::services::playerservice::util;

// libPlayerServiceClientUtil exports ONLY the base-object dtor (D2) for Node<UriInfo>, but our
// unique_ptr<Node>/delete emit complete-object (D1) calls. Node has no virtual bases, so D1==D2:
// define the mangled D1 as an extern "C" forwarder to Sony's exported D2.
extern "C" void _ZN3pst8services13playerservice4util4NodeINS2_7UriInfoEED2Ev(void*);
extern "C" void _ZN3pst8services13playerservice4util4NodeINS2_7UriInfoEED1Ev(void* p) {
    _ZN3pst8services13playerservice4util4NodeINS2_7UriInfoEED2Ev(p);
}

namespace pst { namespace core {
class Framework {
public:
    static Framework& GetReference();
    int  StartForApplication(std::function<void()> job, bool flag);
    bool Pump(bool short_timeout);
};
} }

namespace {
std::shared_ptr<ps::PlayController> g_ctrl;
// The active TrackSequence. SetTrackSequence ships only an int handle over IPC; the service
// PULLS tracks by calling back into this object (Alloc/AllocNext/OnNextTrack...) for as long
// as the sequence plays — so WE must keep it alive. Replaced (freeing the previous one) on
// every play_tracks call, dropped at shutdown.
std::shared_ptr<pl::TrackSequence> g_seq;
// The SAME object as g_seq, kept at its concrete type so repeat-one can be set on it. g_seq is an
// aliasing shared_ptr over this one, so there is exactly one object and one refcount.
std::shared_ptr<psu::NodeTrackSequence<psu::UriInfo>> g_nts;
// Sticky repeat-one preference. Applied to every sequence AT CONSTRUCTION (before the service is
// ever told about it, so nothing can be mid-read), and applied live when the user toggles it.
bool g_repeat_one = false;
static int g_repeat_raw = -1;  // DIAGNOSTIC: >=0 overrides the OneTrackMode value the next sequence carries
// The last sequence we built, kept so it can be re-issued verbatim. Only used by the dev-channel
// re-issue probe below — but it is also exactly what an "insert into the queue" feature will need,
// because PlayerService has no insert: the only way to change the queue is to hand it a new
// sequence.
std::vector<std::string> g_last_uris;
int g_last_start = 0;

// ── PlayEventListener (RE_playerservice_sound.md §2 — vtable MAPPED from the On* forwarders) ──
// Device result 2026-07-26: Connect(NULL) "poll mode" was a qemu-era assumption and it is WRONG —
// with a NULL listener the client never finishes registering (IsConnected stays false,
// GetCurrentStatus returns nonzero, SetTrackSequence is rejected). So we implement the listener.
// The controller stores it at this+0x30 and calls THROUGH ITS VTABLE only (no size assumption on
// our object beyond the vptr), with slots:
//   0,1 ~dtor(D1/D0)   2 onPlayStatusUpdated(uint, PlayStatus const&)
//   3 onPlayTimeUpdated(int cur_ms, int total_ms)   4 (unmapped)   5 onNextTrack(mode)
//   6 onPrevTrack(mode)
// A standalone clang/Itanium class with virtuals in exactly that order produces that vtable.
// Slots 7..10 are no-op padding: if the service ever forwards an unmapped event, it lands in a
// harmless empty virtual instead of past the end of the vtable. Callbacks arrive on a binder
// thread → everything they touch is atomic; readers poll the atomics.
std::atomic<int>      g_cb_pos_ms{-1};
std::atomic<int>      g_cb_dur_ms{-1};
std::atomic<unsigned> g_cb_state{0};
std::atomic<unsigned> g_cb_events{0};   // total callbacks seen — 0 = listener never fired
std::atomic<long long> g_cb_moved_at_ms{0};  // CLOCK_MONOTONIC ms when the position last changed

// ── the sequence's own callback: the EARLY "moved to the next song" ──────────────────────────
// Sony's player pulls each next track from our sequence, and the sequence tells the function it
// was built with. Measured 2026-11-14 (two 15 s songs, jack recorded, every signal timed on the
// monotonic clock): reason 2 arrives as the new song's first samples reach the sound service,
// on an automatic change and on a Next press alike; onPlayTimeUpdated for the new song comes a
// full second later (the jack's ALSA buffer is one second), and that is the first the shell's
// poll can see. Reason 0 is an in-place edit, reason 5 the end of the list; the int was 0 each
// time. Nothing arrives on a Previous press or a new sequence (the shell starts those itself).
//
// ReplayGain is what needs it early: cinder-ffi keeps the next song's gain in one file and the
// playing song's in another, and the change of song is a rename of the first over the second.
// Done HERE, on Sony's callback thread, with one syscall and no lock: the sequence's own mutex
// is held, and the shell's loop may be asleep with the screen off.
// The two names are cinder-ffi's (`replaygain_flag`); with ReplayGain off neither file exists.
static void on_sequence(int reason, int arg) {
    const bool next = reason == 2;
    const int rc = next ? std::rename("/tmp/cinder_rg_next", "/tmp/cinder_rg") : -1;
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    std::fprintf(stderr, "[cinder-audio] sequence(%d,%d) at %ld.%03ld%s\n", reason, arg,
                 (long)ts.tv_sec, ts.tv_nsec / 1000000L,
                 !next ? "" : rc == 0 ? ": next song's gain in" : ": no gain waiting");
}

class CinderPlayListener {
public:
    virtual ~CinderPlayListener() {}                                         // slots 0,1
    virtual void onPlayStatusUpdated(unsigned state, const pl::PlayStatus&) { // slot 2
        g_cb_state.store(state, std::memory_order_relaxed);
        g_cb_events.fetch_add(1, std::memory_order_relaxed);
    }
    virtual void onPlayTimeUpdated(int currentMs, int totalMs) {              // slot 3
        // Note when the position last actually MOVED. The onPlayStatusUpdated state enum is not
        // calibrated yet (cinder_audio_play_state exposes it raw for that), and a moving position
        // is an unambiguous "really playing" regardless of what the enum turns out to mean:
        // the service keeps sending updates while paused, it just repeats the same value.
        if (currentMs != g_cb_pos_ms.load(std::memory_order_relaxed)) {
            struct timespec ts;
            clock_gettime(CLOCK_MONOTONIC, &ts);
            g_cb_moved_at_ms.store((long long)ts.tv_sec * 1000 + ts.tv_nsec / 1000000,
                                   std::memory_order_relaxed);
        }
        g_cb_pos_ms.store(currentMs, std::memory_order_relaxed);
        g_cb_dur_ms.store(totalMs, std::memory_order_relaxed);
        g_cb_events.fetch_add(1, std::memory_order_relaxed);
    }
    virtual void onUnmapped4() {}                                             // slot 4
    virtual void onNextTrack(int) { g_cb_events.fetch_add(1, std::memory_order_relaxed); } // 5
    virtual void onPrevTrack(int) { g_cb_events.fetch_add(1, std::memory_order_relaxed); } // 6
    virtual void pad7() {}
    virtual void pad8() {}
    virtual void pad9() {}
    virtual void pad10() {}
};
CinderPlayListener g_listener;

// ── pst::core::Framework pump (THE fix for "playback does nothing", 2026-07-27) ───────────────
// Sony's client proxies are asynchronous: a call marshals a request and the REPLY is delivered by
// pst::core::Framework's event looper. Nothing in Cinder ever drove that looper — main.cpp's own
// comment notes easel's pump never fires for a non-Qt CuiAppModule, but the consequence was
// missed: every PlayerService out-param stayed UNINITIALISED. Connect "returned" a 0xb6xxxxxx
// pointer, IsConnected read uninitialised stack as true, SetTrackSequence "failed with 99" — all
// garbage, and the service logged nothing because no transaction ever completed.
// Driving Framework::Pump() makes the same calls return real values (Connect rc=0,
// SetTrackSequence OK, listener callbacks with real position/duration).
// Wampy's pstserver does exactly this (artifacts/repos/wampy/pstserver/main.cpp): GetReference,
// StartForApplication, then Pump in a loop on its own thread.
//
// We do NOT call StartForApplication here: in cinder-home easel::ApplicationBase::run already
// constructs an easel::Framework, which calls it. Calling GetReference BEFORE that happens
// returns a zero-initialised singleton and Pump() then segfaults (proved in cinder-probe), so
// start this only once the app lifecycle is up — cinder-home starts it from deferred_up().

std::atomic<unsigned> g_pump_ticks{0};
volatile bool g_pump_run = false;
pthread_t     g_pump_th = 0;
int           g_pump_interval_ms = 20;

// Is the Framework actually STARTED? GetReference() is a Meyers singleton that happily hands back
// a zero-initialised object if nothing called StartForApplication yet, and Pump() then dereferences
// its event queue and segfaults (cinder-probe reproduced exactly that: SIGSEGV at addr 0x14).
// Pump reads that queue from `this+0x38` (disasm libpstcore @0x1e6a0 `ldr r0, [r4, #0x38]`), so a
// null there is the precise "not started yet" signal.
//
// This guard exists because a crash on THIS thread is not survivable the way the rest of our Sony
// calls are: run_guarded wraps the *spawn*, not the thread body, so a segfault here kills
// cinder-home, which feeds the launcher's bad-boot counter and eventually reverts the device to
// stock. Not pumping degrades to "no playback"; crashing costs the user a manual recovery.
// If the offset is ever wrong the check simply stops discriminating — it cannot make things worse.
bool framework_started(pst::core::Framework& fw) {
    void* queue = *reinterpret_cast<void* const*>(reinterpret_cast<const char*>(&fw) + 0x38);
    return queue != nullptr;
}

void* pump_main(void*) {
    // SIGALRM belongs to cinder-home's render worker (per-frame watchdog + run_guarded); a guard
    // alarm delivered here would fail its owner check and _exit the process.
    sigset_t sa; sigemptyset(&sa); sigaddset(&sa, SIGALRM);
    pthread_sigmask(SIG_BLOCK, &sa, nullptr);
    pst::core::Framework& fw = pst::core::Framework::GetReference();
    // Wait (up to ~5 s) for the app lifecycle to have started it, then refuse rather than crash.
    for (int i = 0; i < 50 && g_pump_run && !framework_started(fw); ++i) {
        struct timespec w; w.tv_sec = 0; w.tv_nsec = 100000000L;
        nanosleep(&w, nullptr);
    }
    // Log the probed word either way: if playback is ever dead with "never started" in the log,
    // this one line says whether the +0x38 guess went stale rather than leaving it a mystery.
    std::fprintf(stderr, "[cinder-audio] pump: Framework=%p queue@+0x38=%p\n", (void*)&fw,
                 *reinterpret_cast<void* const*>(reinterpret_cast<const char*>(&fw) + 0x38));
    if (!framework_started(fw)) {
        std::fprintf(stderr, "[cinder-audio] pump: Framework never started — NOT pumping "
                             "(playback + progress will be unavailable, but we stay alive)\n");
        g_pump_run = false;
        return nullptr;
    }
    while (g_pump_run) {
        fw.Pump(true);
        g_pump_ticks.fetch_add(1, std::memory_order_relaxed);
        // Re-read the interval every iteration so the shell can slow us down when the panel goes
        // dark (cinder_audio_pump_set_interval). Pump(true) returns immediately when idle — without
        // a sleep it spins a core flat (measured ~380k calls/s in cinder-probe).
        int ms = g_pump_interval_ms;
        if (ms < 1) ms = 1;
        struct timespec ts;
        ts.tv_sec  = ms / 1000;
        ts.tv_nsec = (long)(ms % 1000) * 1000000L;
        nanosleep(&ts, nullptr);
    }
    return nullptr;
}

// When this shim last sent Pause or Stop, or a seek while paused; 0 after a Play. See play_motion.h.
std::atomic<long long> g_halted_at_ms{0};
// When it last sent Play; 0 after a Pause or Stop.
std::atomic<long long> g_started_at_ms{0};

inline int change_state(pl::playstate_t s) {
    if (!g_ctrl) return -1;
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    const long long now = (long long)ts.tv_sec * 1000 + ts.tv_nsec / 1000000;
    const bool play = s == pl::playstate_t::Play;
    g_halted_at_ms.store(play ? 0 : now, std::memory_order_relaxed);
    g_started_at_ms.store(play ? now : 0, std::memory_order_relaxed);
    return g_ctrl->ChangePlayState(s);
}

// Minimal JSON string escaping for the Node schema (paths can contain " \ and control chars).
void json_escape_into(std::string& out, const char* s) {
    for (; *s; ++s) {
        unsigned char c = static_cast<unsigned char>(*s);
        if (c == '"' || c == '\\') { out += '\\'; out += static_cast<char>(c); }
        else if (c < 0x20) { char b[8]; std::snprintf(b, sizeof b, "\\u%04x", c); out += b; }
        else out += static_cast<char>(c);
    }
}
} // namespace

#include "engine.hpp"

// Dev builds only: time the Sony calls that start a song, to see which one the screen waits in.
// A stable build compiles none of it (CHANNEL_DEF in build.sh passes -DCINDER_DEV=1 to every file).
#ifdef CINDER_DEV
#define DEV_STAMP(v) const long long v = eng::now_ms()
#define DEV_LOG(...) std::fprintf(stderr, __VA_ARGS__)
#else
#define DEV_STAMP(v)
#define DEV_LOG(...)
#endif

namespace {
// Hand the music track to the engine: PlayerService must let go of it first (a paused player keeps
// it; only ClosePlayer releases it — see fm_power_fn in cinder-home).
void release_for_engine() {
    if (!g_ctrl) return;
    change_state(pl::playstate_t::Stop);
    g_seq.reset();
    g_nts.reset();
    g_ctrl->ClosePlayer();
}
} // namespace

extern "C" {

int cinder_audio_init(const char* name) {
    ps::PlayerService* svc = ps::PlayerService::GetInstance();
    if (!svc) return -1;
    g_ctrl = svc->getPlayController(name ? name : "cinder");
    if (!g_ctrl) return -2;
    // Real listener by default (Connect(NULL) never completes registration — see the listener
    // block above). CINDER_NOLISTENER=1 keeps the old NULL connect for on-device A/B via probe.
    pst::playservice::PlayEventListener* l = nullptr;
    const char* nol = getenv("CINDER_NOLISTENER");
    if (!(nol && nol[0] == '1'))
        l = reinterpret_cast<pst::playservice::PlayEventListener*>(&g_listener);
    // Connect's return is meaningful ONLY with the framework pump running: the wrapper reads an
    // out-param the reply fills, and returns 0 on success / that out-param on failure (disasm
    // @0x2f32: `if (out == 0) { this->listener = l; return 0; }`). With no pump the reply never
    // arrives and this is uninitialised stack. It is also the gate on the listener actually being
    // registered, so a nonzero rc means no position callbacks will ever fire — retry rather than
    // reporting success, which is what the old `Connect(nullptr); return 0;` did.
    int rc = -1;
    for (int attempt = 0; attempt < 5; ++attempt) {
        if (attempt) {
            struct timespec ts; ts.tv_sec = 0; ts.tv_nsec = 200000000L;  // 200 ms backoff
            nanosleep(&ts, nullptr);
        }
        rc = g_ctrl->Connect(l);
        std::fprintf(stderr, "[cinder-audio] Connect(%s) attempt=%d rc=%d\n",
                     l ? "listener" : "NULL", attempt, rc);
        if (rc == 0) break;
    }
    if (rc != 0) {
        std::fprintf(stderr, "[cinder-audio] Connect FAILED (rc=%d) — no transport, no listener. "
                             "Is the Framework pump running?\n", rc);
        g_ctrl.reset();
        return -3;
    }
    return 0;
}

// Start the Framework WITHOUT the easel app lifecycle — for a short-lived helper process only
// (`cinder-home --stock-eq`). The app itself gets its Framework from ApplicationBase::run and must
// never call this. Same call cinder-probe has made on every run since 2026-07-27.
int cinder_audio_framework_start(void) {
    pst::core::Framework& fw = pst::core::Framework::GetReference();
    if (framework_started(fw)) return 0;
    fw.StartForApplication(std::function<void()>([]() {}), true);
    return framework_started(fw) ? 0 : -1;
}

int cinder_audio_pump_start(int interval_ms) {
    if (g_pump_run) return 0;
    if (const char* off = getenv("CINDER_NOPUMP")) if (off[0] == '1') return -2;
    if (interval_ms > 0) g_pump_interval_ms = interval_ms;
    g_pump_run = true;
    if (pthread_create(&g_pump_th, nullptr, pump_main, nullptr) != 0) {
        g_pump_run = false;
        std::fprintf(stderr, "[cinder-audio] pump: pthread_create FAILED\n");
        return -1;
    }
    std::fprintf(stderr, "[cinder-audio] pump: started (%d ms interval)\n", g_pump_interval_ms);
    return 0;
}

void cinder_audio_pump_set_interval(int interval_ms) {
    if (interval_ms > 0) g_pump_interval_ms = interval_ms;
}

unsigned cinder_audio_pump_ticks(void) {
    return g_pump_ticks.load(std::memory_order_relaxed);
}

int cinder_audio_is_connected(void) {
    return g_ctrl && g_ctrl->IsConnected() ? 1 : 0;
}

int cinder_audio_position(int* cur_ms, int* total_ms) {
    if (cur_ms)   *cur_ms   = g_cb_pos_ms.load(std::memory_order_relaxed);
    if (total_ms) *total_ms = g_cb_dur_ms.load(std::memory_order_relaxed);
    return g_cb_pos_ms.load(std::memory_order_relaxed) >= 0 ? 1 : 0;
}

unsigned cinder_audio_listener_events(void) {
    return g_cb_events.load(std::memory_order_relaxed);
}

unsigned cinder_audio_play_state(void) {
    return g_cb_state.load(std::memory_order_relaxed);
}

int cinder_audio_is_playing(void) {
    // "The position moved recently." onPlayTimeUpdated lands ~1x/sec, so 2500 ms tolerates one
    // dropped update without flickering the transport glyph. This is deliberately derived from
    // observed motion rather than from onPlayStatusUpdated's state int, whose encoding is not
    // calibrated — see cinder_audio_play_state. A Pause we sent wins over motion that is still
    // recent (play_motion.h, #50).
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    long long now = (long long)ts.tv_sec * 1000 + ts.tv_nsec / 1000000;
    return play_motion_playing(now, g_cb_moved_at_ms.load(std::memory_order_relaxed),
                               g_halted_at_ms.load(std::memory_order_relaxed));
}

static int resume_now() {
    if (!g_ctrl) return -1;
    int rc = g_ctrl->Resume();
    std::fprintf(stderr, "[cinder-audio] Resume rc=%d\n", rc);
    return rc;
}
int cinder_audio_resume(void) { return worker::direct(resume_now); }

int cinder_audio_suspend(void) {
    return worker::direct([] { return g_ctrl ? g_ctrl->Suspend() : -1; });
}

static int close_now() {
    eng::stop();
    if (!g_ctrl) return -1;
    int rc = g_ctrl->ClosePlayer();
    std::fprintf(stderr, "[cinder-audio] ClosePlayer rc=%d\n", rc);
    return rc;
}
int cinder_audio_close_player(void) { return worker::direct(close_now); }

static int shutdown_now() {
    // ClosePlayer BEFORE Disconnect: it releases the service-side player and with it the
    // SoundService "Music" track. Skipping it leaks that track inside hagodaemon (which outlives
    // us), and the next process to try to play gets "Cannot create multiple tracks that have
    // same type" -> WMX_AudioOutput::Open() 0x80001009 -> a loaded track that never makes sound.
    eng::stop();
    if (g_ctrl) { g_ctrl->ClosePlayer(); g_ctrl->Disconnect(); }
    g_ctrl.reset();
    g_seq.reset();
    // BOTH handles refer to the same object; dropping only one keeps it alive and would leave
    // cinder_audio_set_repeat_one writing into a sequence the service has already released.
    g_nts.reset();
    return 0;
}
void cinder_audio_shutdown(void) { worker::direct(shutdown_now); }

} // extern "C"

static int start_tracks(const char* const* uris, int count, int start, bool play = true) {
    if (start < 0 || start >= count) start = 0;
    if (eng::takes(uris, count, start)) {
        release_for_engine();
        g_last_uris.assign(uris, uris + count);
        g_last_start = start;
        const int rc = eng::play(uris, count, start);
        return rc == 0 && !play ? eng::pause() : rc;
    }
    eng::stop();   // a queue the engine does not take: PlayerService needs the track back

    // Build the Node-tree JSON: a root container whose children are the track leaves, in play
    // order. "format" is the int Sony's own psk::FileUtil::GetFormatFromFilename maps from the
    // path (-1 = unsupported; the root container's format is never consulted, use -1 too).
    std::string json;
    json.reserve(64 + static_cast<size_t>(count) * 96);
    json += "{\"uri\":\"/\",\"format\":-1,\"children\":[";
    for (int i = 0; i < count; ++i) {
        int fmt = psu::psk::FileUtil::GetFormatFromFilename(std::string(uris[i]));
        if (i) json += ',';
        json += "{\"uri\":\"";
        json_escape_into(json, uris[i]);
        json += "\",\"format\":";
        char n[16]; std::snprintf(n, sizeof n, "%d", fmt);
        json += n;
        json += '}';
    }
    json += "]}";

    psu::NodeJsonUtil<psu::UriInfo, psu::UriInfoPolicy> jsonUtil;
    std::unique_ptr<psu::Node<psu::UriInfo>> node = jsonUtil.ConvJsonStringToNode(json);
    if (!node) return -2;

    auto nts = std::make_shared<psu::NodeTrackSequence<psu::UriInfo>>(
        std::move(node), start,
        std::function<void(psu::UpdateReason, int)>([](psu::UpdateReason r, int i) {
            on_sequence((int)r, i);
        }));
    // Upcast to the TrackSequence base WITHOUT pointer adjustment: the C1 ctor disasm stores a
    // single primary vtable at object+0, so the base subobject is at offset 0. Aliasing
    // shared_ptr shares nts's control block (destruction still runs ~NodeTrackSequence).
    std::shared_ptr<pl::TrackSequence> seq(nts, reinterpret_cast<pl::TrackSequence*>(nts.get()));

    // Keep the sequence alive BEFORE handing it over. SetTrackSequence ships only
    // {playerId, startIndex, 0} over IPC (disasm @0x3245) — our object is never sent; the service
    // pulls tracks by calling back through the controller, which holds the seq at +0x38. So the
    // object must outlive the call, and a rejected call must not leave a dangling one either.
    g_seq = seq;
    g_nts = nts;
    g_last_uris.assign(uris, uris + count);
    g_last_start = start;
    // Apply the sticky repeat mode BEFORE SetTrackSequence: at this point the service has never
    // seen this object, so there is no reader to race with.
    //
    // ONLY WHEN REPEAT IS ON. Sony's OneTrackMode enum values are undocumented and 0/1 is an
    // assumption; calling this unconditionally would put a new, unverified call into the play path
    // on EVERY track — a path that was verified working on 2026-07-27 before this call existed.
    // Leaving it out when repeat is off keeps that path byte-identical to the verified one, so a
    // wrong guess about the enum can only ever affect users who turned repeat on.
    if (g_repeat_raw >= 0) nts->SetOneTrackMode(static_cast<psu::OneTrackMode>(g_repeat_raw));
    else if (g_repeat_one) nts->SetOneTrackMode(psu::OneTrackMode::On);
    DEV_STAMP(t0);
    int rc = g_ctrl->SetTrackSequence(seq);
    DEV_STAMP(t1);
    if (rc != 0) {
        // The raw service code, not a flattened -3: this is a wire reject and its value is the
        // only thing that distinguishes "player busy" from "bad sequence" from "not connected".
        std::fprintf(stderr, "[cinder-audio] SetTrackSequence REJECTED rc=%d (0x%08x) "
                             "connected=%d count=%d start=%d\n",
                     rc, (unsigned)rc, (int)g_ctrl->IsConnected(), count, start);
        g_seq.reset();
        g_nts.reset();
        return -3;
    }
    // PAUSE, then PLAY — the OMX lifecycle, not an optimisation. Measured 2026-07-27:
    // SetTrackSequence leaves the graph at OMX_StateIdle (demuxer open, renderer Loaded->Idle).
    // ChangePlayState(Pause) takes Idle -> OMX_StatePause and is where SoundService actually
    // creates the Music track. Only from Pause is Executing reachable; going straight from Idle
    // to Play is what produced the binder error + reboot on the first attempt.
    // CINDER_PLAYSTATE overrides the prepare value for re-calibration.
    pl::playstate_t prep = pl::playstate_t::Pause;
    if (const char* ov = getenv("CINDER_PLAYSTATE"))
        prep = static_cast<pl::playstate_t>(atoi(ov));
    int pr = g_ctrl->ChangePlayState(prep);
    DEV_STAMP(t2);
    std::fprintf(stderr, "[cinder-audio] SetTrackSequence OK; prepare ChangePlayState(%d) rc=%d\n",
                 (int)prep, pr);
    if (pr != 0) return pr;
    if (!play) return 0;   // the graph is at Pause on the new song: the next Play starts it
    int rr = g_ctrl->ChangePlayState(pl::playstate_t::Play);
    DEV_LOG("[cinder-audio] start took: sequence %lld ms, prepare %lld ms, play %lld ms\n",
            t1 - t0, t2 - t1, eng::now_ms() - t2);
    std::fprintf(stderr, "[cinder-audio] ChangePlayState(Play=2) rc=%d\n", rr);
    return rr;
}

extern "C" {

int cinder_audio_play_tracks(const char* const* uris, int count, int start) {
    if (!g_ctrl || !uris || count <= 0) return -1;
    for (int i = 0; i < count; ++i) if (!uris[i]) return -1;
    const std::vector<std::string> list(uris, uris + count);   // the caller's may be gone by then
    return worker::via(worker::kStart, [list, start] {
        std::vector<const char*> p;
        p.reserve(list.size());
        for (const std::string& u : list) p.push_back(u.c_str());
        return start_tracks(p.data(), (int)p.size(), start);
    });
}

int cinder_audio_load_tracks(const char* const* uris, int count, int start) {
    if (!g_ctrl || !uris || count <= 0) return -1;
    for (int i = 0; i < count; ++i) if (!uris[i]) return -1;
    const std::vector<std::string> list(uris, uris + count);
    return worker::via(worker::kStart, [list, start] {
        std::vector<const char*> p;
        p.reserve(list.size());
        for (const std::string& u : list) p.push_back(u.c_str());
        return start_tracks(p.data(), (int)p.size(), start, false);
    });
}

// Change the queue WITHOUT restarting the track. SetTrackSequence reopens the player, so a queue
// edit handed over that way restarts the song (or, at a boundary, the first second of the next
// one). The service never holds the list: it calls back into OUR NodeTrackSequence for the next
// track when it needs one, so swapping the tree under Sony's own EditNode lock is enough.
// `uris[start]` must be the track that is playing. 0 = applied; anything else = nothing changed
// and the caller should fall back to cinder_audio_play_tracks.
static int edit_sequence(const char* const* uris, int count, int start) {
    if (eng::active()) {
        const int rc = eng::edit(uris, count, start);
        if (rc == 0) { g_last_uris.assign(uris, uris + count); g_last_start = start; }
        return rc;
    }
    if (!g_ctrl || !g_nts || !uris || count <= 0 || start < 0 || start >= count) return -1;
    if (g_last_uris.empty() || g_last_start < 0 || g_last_start >= (int)g_last_uris.size()) return -1;
    std::string json = "{\"uri\":\"/\",\"format\":-1,\"children\":[";
    for (int i = 0; i < count; ++i) {
        if (!uris[i]) return -1;
        if (i) json += ',';
        json += "{\"uri\":\"";
        json_escape_into(json, uris[i]);
        json += "\",\"format\":";
        json += std::to_string(psu::psk::FileUtil::GetFormatFromFilename(std::string(uris[i])));
        json += '}';
    }
    json += "]}";
    psu::NodeJsonUtil<psu::UriInfo, psu::UriInfoPolicy> ju;
    std::unique_ptr<psu::Node<psu::UriInfo>> node = ju.ConvJsonStringToNode(json);
    if (!node) return -2;
    psu::Node<psu::UriInfo>* fresh = node.get();
    // EditNode finds the current track again BY NODE ID once the callback returns, and a tree built
    // from JSON has all-new ids. So the playing track's id is carried over to its new node, inside
    // the lock, and the sequence never points anywhere else. Layout from the disassembly: a node is
    // 32 bytes, +0 holds a pointer to its child vector (begin at +0), +0xc is the id.
    unsigned int cur_id = 0;
    g_nts->GetCurrentIndexes(nullptr, nullptr, &cur_id);
    g_nts->EditNode(std::function<int(psu::Node<psu::UriInfo>&, int)>(
        [fresh, start, cur_id](psu::Node<psu::UriInfo>& root, int) {
            root = std::move(*fresh);
            root.ConnectToParent(nullptr);
            char* kids = **reinterpret_cast<char***>(&root);
            std::memcpy(kids + (std::size_t)start * 32 + 0xc, &cur_id, sizeof cur_id);
            return 0;
        }));
    int item = -1;
    g_nts->GetCurrentIndexes(&item, nullptr, nullptr);
    if (item != start) g_nts->MoveTo(start);
    int now = -1;
    g_nts->GetCurrentIndexes(&now, nullptr, nullptr);
    std::fprintf(stderr, "[cinder-audio] edit in place: n=%d start=%d (sequence said %d, now %d)\n",
                 count, start, item, now);
    g_last_uris.assign(uris, uris + count);
    g_last_start = start;
    return now == start ? 0 : -3;
}
int cinder_audio_edit_sequence(const char* const* uris, int count, int start) {
    return worker::direct([=] { return edit_sequence(uris, count, start); });
}

int cinder_audio_play(void) {
    return worker::via(worker::kState, [] {
        return eng::active() ? eng::resume() : change_state(pl::playstate_t::Play);
    });
}
static int pause_now() {
    if (eng::active()) return eng::pause();
    const int pos = g_cb_pos_ms.load(std::memory_order_relaxed);
    const int rc = change_state(pl::playstate_t::Pause);
    // LONG RING (`long_ring`, the mono shim's 12 s low-power ring): a pause drops the ring, but
    // PlayerService resumes from where it had DECODED to, so every pause skipped ~12 s and Now
    // Playing then ran 12 s behind the ear (measured on the jack rig 2026-11-24). Its reported
    // position follows the ear, so seek it back there while paused. Sony's 1 s ring has the same
    // flaw (~0.8 s per pause), left as Sony has it.
    if (rc == 0 && pos > 0 && ::access("/tmp/cinder_long_ring", F_OK) == 0) cinder_audio_seek_ms_origin(0, pos);
    return rc;
}
int cinder_audio_pause(void) { return worker::via(worker::kState, pause_now); }

// Stop playback AND drop our pinned track sequence, so PlayerService releases the current
// track's file descriptor. Needed before handing /contents to the PC over USB-MSC: a paused
// service keeps the media file open, and any open fd under /contents makes init's
// unmount_msc1 fail EBUSY → the LUN write fails → the PC sees a reader with no medium.
/// Repeat-ALL. PlayerService has no primitive for it: OneTrackMode repeats ONE track and there is
/// nothing that loops a sequence. But the shim already holds the URIs it last handed over, so
/// "start the same queue again from the top" is just play_tracks with the list we already have —
/// no state for the shell to keep, and no risk of it re-deriving a different queue than the one
/// actually playing.
///
/// The shell calls this when it sees the queue boundary: position pinned at duration and playing
/// gone 1 -> 0 with the URI unchanged (measured 2026-08-26, DEVICE_TESTS.md 3f).
static int restart_now() {
    if (!g_ctrl || g_last_uris.empty()) return -1;
    // COPY first: play_tracks reassigns g_last_uris, so pointers into it would dangle mid-call.
    const std::vector<std::string> v = g_last_uris;
    std::vector<const char*> p;
    p.reserve(v.size());
    for (const std::string& u : v) p.push_back(u.c_str());
    return cinder_audio_play_tracks(p.data(), (int)p.size(), 0);
}
int cinder_audio_restart_sequence(void) { return worker::direct(restart_now); }

static int reissue_now(int dup_after_current) {
    // Re-hand PlayerService a sequence WHILE IT IS PLAYING, and touch nothing else — no
    // ChangePlayState, no seek. This answers the one question that decides whether an Apple-style
    // "Play Next" is buildable: the service has no insert operation, so adding a track to the queue
    // can only mean building a new NodeTrackSequence and calling SetTrackSequence again. If that is
    // transparent, Play Next is a small feature. If it restarts or stops the track, inserts have to
    // be deferred to a track boundary and it is a completely different design.
    //
    // `dup_after_current` duplicates the entry after the current one, which is the closest thing to
    // a real insert without needing another file on hand.
    if (!g_ctrl || g_last_uris.empty()) return -1;
    std::vector<std::string> v = g_last_uris;
    if (dup_after_current) {
        std::size_t at = (std::size_t)g_last_start + 1;
        if (at > v.size()) at = v.size();
        v.insert(v.begin() + at, v[(std::size_t)g_last_start]);
    }
    std::string json = "{\"children\":[";
    for (std::size_t i = 0; i < v.size(); ++i) {
        int fmt = psu::psk::FileUtil::GetFormatFromFilename(v[i]);
        if (i) json += ",";
        json += "{\"uri\":\"";
        for (char ch : v[i]) { if (ch == '"' || ch == '\\') json += '\\'; json += ch; }
        json += "\",\"format\":" + std::to_string(fmt) + "}";
    }
    json += "]}";
    psu::NodeJsonUtil<psu::UriInfo, psu::UriInfoPolicy> ju;
    std::unique_ptr<psu::Node<psu::UriInfo>> node = ju.ConvJsonStringToNode(json);
    if (!node) return -2;
    auto nts = std::make_shared<psu::NodeTrackSequence<psu::UriInfo>>(
        std::move(node), g_last_start,
        std::function<void(psu::UpdateReason, int)>([](psu::UpdateReason r, int i) {
            on_sequence((int)r, i);
        }));
    std::shared_ptr<pl::TrackSequence> seq(nts, reinterpret_cast<pl::TrackSequence*>(nts.get()));
    g_seq = seq;
    g_nts = nts;
    if (g_repeat_raw >= 0) nts->SetOneTrackMode(static_cast<psu::OneTrackMode>(g_repeat_raw));
    else if (g_repeat_one) nts->SetOneTrackMode(psu::OneTrackMode::On);
    int rc = g_ctrl->SetTrackSequence(seq);
    std::fprintf(stderr, "[cinder-audio] reissue: n=%d start=%d dup=%d SetTrackSequence rc=%d\n",
                 (int)v.size(), g_last_start, dup_after_current, rc);
    return rc;
}
int cinder_audio_reissue_sequence(int dup) { return worker::direct([dup] { return reissue_now(dup); }); }

static int repeat_one_now(int on) {
    g_repeat_one = (on != 0);
    { std::lock_guard<std::mutex> g(eng::E.mu); eng::E.repeat_one = g_repeat_one; }
    if (!g_nts) return 1;  // no sequence yet — it will be applied when the next one is built
    // Turning repeat OFF still has to reach the live sequence, or it would stay on until the next
    // track. This is the only place Off is ever sent, and only after On was sent first.
    // Live change on a sequence the service is already pulling from. This is a single enum store
    // into an object we own; it is not synchronised, and it is the one part of this path that
    // wants a device to confirm rather than an argument. If it ever misbehaves, the fallback is to
    // drop this call and let the sticky flag apply from the next track onward.
    g_nts->SetOneTrackMode(g_repeat_one ? psu::OneTrackMode::On : psu::OneTrackMode::Off);
    return 0;
}
int cinder_audio_set_repeat_one(int on) { return worker::direct([on] { return repeat_one_now(on); }); }

/// DIAGNOSTIC ONLY — drives NodeTrackSequence::SetOneTrackMode with a RAW value so the probe can
/// sweep it. OneTrackMode{Off=0,On=1} is an assumption that has never held up on device: on
/// 2026-08-26 a track with On==1 applied BEFORE SetTrackSequence still ran to the end and stopped,
/// on both the sticky and the live path. This is a plain int stored into a client-side struct and
/// serialised, not a vtable guess, so sweeping it is safe. Nothing in the shipping path calls this.
int cinder_audio_set_one_track_raw(int v) {
    g_repeat_raw = v;                       // applied by the NEXT sequence, before SetTrackSequence
    if (g_nts && v >= 0) g_nts->SetOneTrackMode(static_cast<psu::OneTrackMode>(v));
    return 0;
}

static int release_now() {
    if (eng::active()) { eng::stop(); return 0; }
    int rc = change_state(pl::playstate_t::Stop);
    g_seq.reset();
    g_nts.reset();
    return rc;
}
int cinder_audio_release_sequence(void) { return worker::direct(release_now); }

static int next_now() {
    if (eng::active()) return eng::next_track();
    DEV_STAMP(t0);
    const int rc = g_ctrl ? g_ctrl->NextTrack() : -1;
    DEV_LOG("[cinder-audio] next took %lld ms\n", eng::now_ms() - t0);
    return rc;
}
int cinder_audio_next_track(void) { return worker::via(worker::kCall, next_now); }
// ◁ AND ◁◁ PASS A REAL OPTION, NEVER NULL. Both of these used to pass `nullptr`, and Sony's client
// dereferences it before it checks anything — see the disassembly quoted over PrevTrackOption in
// playerservice_abi.hpp. The fault landed inside a guarded call, which latches `g_ipc_dead` and
// takes audio, Bluetooth and the idle screen-off down for the rest of the boot; the user-visible
// shape is "the UI still works but nothing plays and the screen won't sleep". Zero-initialised is
// the no-special-request case, and the object is what makes the call survivable at all.
static int prev_now() {
    if (eng::active()) return eng::prev_track();
    if (!g_ctrl) return -1;
    const pl::PrevTrackOption opt = {};
    DEV_STAMP(t0);
    const int rc = g_ctrl->PrevTrack(&opt);
    DEV_LOG("[cinder-audio] previous took %lld ms\n", eng::now_ms() - t0);
    return rc;
}
int cinder_audio_prev_track(void) { return worker::via(worker::kPrev, prev_now); }
static int next_group_now() {
    if (eng::active()) return eng::next_group();
    return g_ctrl ? g_ctrl->NextGroup() : -1;
}
int cinder_audio_next_group(void) { return worker::via(worker::kCall, next_group_now); }
static int prev_group_now() {
    if (eng::active()) return eng::prev_group();
    if (!g_ctrl) return -1;
    const pl::PrevGroupOption opt = {};
    return g_ctrl->PrevGroup(&opt);
}
int cinder_audio_prev_group(void) { return worker::via(worker::kCall, prev_group_now); }

/// Seek. NOTE SeekTime IS `void` — the RE disasm (PlayerService client @0x13200, see
/// analysis/G_player_ipc/RE_findings.md) packs
/// {session, origin, ms} and calls proxy vtable+0x48 with a response slot it then DISCARDS, exactly
/// like NextTrack. It used to be declared `int` here and the shell logged "seek REJECTED" whenever
/// the leftover r0 happened to be non-zero, which was pure noise: a rejected seek and an accepted
/// one are indistinguishable from the caller. So 0 here means "sent", not "worked".
static int seek_now(int ms) {
    if (eng::active()) return eng::seek_ms(ms);
    if (!g_ctrl) return -1;
    // THE ENGINE WILL NOT SEEK WHILE IT IS STREAMING. Drag-to-seek moved the bar and never moved
    // the audio, and the reason was not the parameters: with playback running, EVERY origin (swept
    // 0..11), milliseconds, seconds, and even an offset of ZERO came back from
    // MediaEnginePlayer.cc:221 as "SeekTime(): Bad parameter. ignored". A seek to the start of the
    // track cannot be a bad parameter — so it was never the argument, it was the state.
    //
    // Sony's own app agrees: it wraps every seek in dmpapp::AudioPlayerImplStateSeek, which carries
    // a PlayState alongside the origin and offset. (Wampy never hits this at all — it asks the
    // stock app to seek over a socket, so the direct path had never been driven by anything.)
    //
    // Pause first and the identical call lands exactly. MEASURED 2026-07-28 against a live track:
    // targets 20 s / 30 s / 150 s, forwards and backwards, three for three, and zero "Bad
    // parameter" in logcat. Suspend()/Resume() — the engine-level pause — does NOT work; it has to
    // be the transport-level ChangePlayState.
    // Nor does SetPartialMode(ms, -1), tried 2026-12-22: it returns in 2 ms and the position reads
    // `ms`, but the sound plays on from where it was, the position stands still and the next seeks
    // are refused.
    //
    // Only resume if we interrupted something: seeking inside a PAUSED track must leave it paused.
    // Timed in three parts, because "seek feels slow" has three possible owners and they need
    // different fixes: our IPC round trips (move them off the render thread), the engine's own
    // pause/resume transition (nothing we can do), or the demuxer reposition (likewise).
    auto now_ms_ = []() {
        struct timespec ts; clock_gettime(CLOCK_MONOTONIC, &ts);
        return (long long)ts.tv_sec * 1000 + ts.tv_nsec / 1000000;
    };
    long long t0 = now_ms_();
    // A song started a moment ago streams before the first position says so: a seek right after Play
    // was sent with no pause and went nowhere (measured 2026-12-14).
    const long long started = g_started_at_ms.load(std::memory_order_relaxed);
    const bool resume = cinder_audio_is_playing() != 0 || (started != 0 && t0 - started < PLAY_MOTION_MS);
    if (resume) change_state(pl::playstate_t::Pause);
    long long t1 = now_ms_();
    // Paused, and staying so: the jump this makes is not the song playing (play_motion.h).
    if (!resume && started == 0) g_halted_at_ms.store(t1, std::memory_order_relaxed);
    int rc = cinder_audio_seek_ms_origin(0, ms);
    long long t2 = now_ms_();
    if (resume) change_state(pl::playstate_t::Play);
    long long t3 = now_ms_();
    std::fprintf(stderr, "[cinder-audio] seek %d ms: pause=%lldms seek=%lldms play=%lldms total=%lldms\n",
                 ms, t1 - t0, t2 - t1, t3 - t2, t3 - t0);
    std::fflush(stderr);
    return rc;
}
int cinder_audio_seek_ms(int ms) { return worker::via(worker::kSeek, [ms] { return seek_now(ms); }); }

// The engine reached a song it does not play (not FLAC): give PlayerService the queue from there.
// Called from the shell's thread, which is the only one that drives Sony's player.
int cinder_audio_engine_poll(void) {
    std::vector<std::string> u;
    int idx = 0;
    long long ms = 0;
    if (!eng::take_handover(u, idx, ms) || idx < 0 || idx >= (int)u.size()) return 0;
    std::vector<const char*> p;
    p.reserve(u.size());
    for (const auto& s : u) p.push_back(s.c_str());
    const int rc = cinder_audio_play_tracks(p.data(), (int)p.size(), idx);
    if (rc == 0 && ms > 0) cinder_audio_seek_ms((int)ms);
    std::fprintf(stderr, "[cinder-audio] engine: PlayerService took the queue at #%d rc=%d\n", idx, rc);
    return 1;
}

/// Same, with the origin selectable. The `media_origin_t` VALUES are unverified (Begin=0/Current=1
/// is an RE guess), and drag-to-seek moving the bar without moving the audio is exactly what a
/// wrong origin looks like — so the dev-channel `/tmp/cinder_seek.req` probe drives this directly
/// to settle it against a real playing track. Everything else goes through cinder_audio_seek_ms.
static int seek_origin_now(int origin, int ms) {
    if (eng::active()) return eng::seek_ms(ms);
    if (!g_ctrl) return -1;
    g_ctrl->SeekTime(static_cast<pl::media_origin_t>(origin), ms);
    return 0;
}
int cinder_audio_seek_ms_origin(int origin, int ms) {
    return worker::direct([=] { return seek_origin_now(origin, ms); });
}

static int current_uri_now(char* buf, int cap) {
    if (eng::active()) return buf ? eng::current_uri(buf, cap) : -1;
    if (!g_ctrl || !buf || cap <= 0) return -1;
    pl::PlayStatus st{};
    if (g_ctrl->GetCurrentStatus(st) != 0) return -2;
    // PlayStatus.uri is a real libc++ std::string at offset +0x6c — CONFIRMED by RE'ing
    // PlayerService::ConverPlayStatus (analysis/RE_playerservice_sound.md §1: dst+0x6c =
    // std::string assigned from the wire URI). GetCurrentStatus fills it, so it's a valid string
    // (empty SSO if no track; heap-allocated if the URI > ~22 chars).
    std::string* uri =
        reinterpret_cast<std::string*>(reinterpret_cast<char*>(&st) + 0x6c);
    int n = static_cast<int>(uri->size());
    if (n >= cap) n = cap - 1;
    if (n < 0) n = 0;
    std::memcpy(buf, uri->data(), static_cast<size_t>(n));
    buf[n] = '\0';
    // We model PlayStatus as an opaque blob (no dtor runs at scope exit), so a long (heap)
    // URI string would LEAK every poll (~1/s). Destruct it explicitly to free that heap.
    // (Safe for the empty-SSO case too — no-op.)
    uri->~basic_string();
    return n;
}
int cinder_audio_current_uri(char* buf, int cap) {
    return worker::direct([=] { return current_uri_now(buf, cap); });
}

static int dump_status_now(char* buf, int cap) {
    if (!g_ctrl || !buf || cap < 8) return -1;
    pl::PlayStatus st{};
    if (g_ctrl->GetCurrentStatus(st) != 0) return -2;
    // Hex-dump the first 128 bytes of the filled struct (the int fields — playstate/position/
    // duration/track — live in 0..0x6c; the URI std::string is at +0x6c). 16 bytes per line with
    // the offset, so position/duration ms values can be matched by eye on device.
    const unsigned char* p = reinterpret_cast<const unsigned char*>(&st);
    int n = 0;
    for (int row = 0; row < 128; row += 16) {
        if (n > cap - 60) break;
        n += std::snprintf(buf + n, cap - n, "+0x%02x:", row);
        for (int i = 0; i < 16 && n < cap; ++i) n += std::snprintf(buf + n, cap - n, " %02x", p[row + i]);
        if (n < cap - 1) buf[n++] = '\n';
    }
    buf[n < cap ? n : cap - 1] = '\0';
    // Free the heap URI string at +0x6c (same leak fix as current_uri).
    auto* uri = reinterpret_cast<std::string*>(reinterpret_cast<char*>(&st) + 0x6c);
    uri->~basic_string();
    return n;
}
int cinder_audio_dump_status(char* buf, int cap) {
    return worker::direct([=] { return dump_status_now(buf, cap); });
}

} // extern "C"
