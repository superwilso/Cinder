// harness.cpp — trace recording, call scripting, and the virtual clock.
//
// The clock is the interesting part. main.cpp's frame loop is `do work; usleep(16000)`, and every
// pacing decision in the app (1 Hz housekeeping, the 1 Hz deferred retry, the 15 s BT radio-down
// window, the 30 s now-playing backstop) is read off CLOCK_MONOTONIC. So the harness defines
// usleep/sleep/clock_gettime/time itself: those symbols are undefined in main.o, and a definition
// in a linked object beats libc's. Sleeping does not wait — it ADVANCES a counter. A test that
// wants to know what the app is doing a minute into a Bluetooth session runs that minute in about
// a millisecond, and it runs it the same way every time.
//
// Advancing it is discrete-event scheduling, and it took two wrong versions to get there:
//
//   1. "One owner, claimed by the first thread to sleep." The frame loop sleeps once per frame, so
//      it was expected to claim it. It usually did — but the app's own healthy_timer is a detached
//      thread created BY the frame loop one statement before the frame loop's first usleep, and it
//      sleeps for nine seconds and then exits. Lose that race and the clock jumped to 9 s in one
//      step and then belonged to a dead thread forever. It passed locally and hung in CI.
//   2. Waiters spinning on sched_yield() while they waited for the owner. On a small container the
//      spinners starved the one thread allowed to move the clock; a 20-second scenario burned the
//      whole real-time budget reaching 9 virtual seconds.
//
// So there is no owner. Every sleeping thread registers the virtual time it wants to wake at, and
// the clock jumps to the EARLIEST of those — which is what a discrete-event simulator does, and is
// correct no matter which threads are sleeping. It only jumps once nothing is still executing app
// code, tracked by a per-thread flag that `cinder_harness_record` sets: a thread that is running
// has not yet said when it wants to wake, and jumping past it is exactly the bug above. A thread
// that exits or blocks without ever sleeping again would stop that forever, so after 20 ms of REAL
// time the kernel is asked what each one is doing, and those are dropped (drop_stuck_runners).
#include "harness.h"
#ifdef CINDER_HARNESS_REAL_FFI
#include "cinder.h"
#endif

#include <pthread.h>
#include <sched.h>
#include <semaphore.h>
#include <cstdarg>
#include <cstdio>
#include <cstring>
#include <cstdlib>
#include <map>
#include <string>
#include <utility>
#include <vector>
#include <fcntl.h>
#include <poll.h>
#include <signal.h>
#include <sys/syscall.h>
#include <unistd.h>
#include <time.h>
#ifdef CINDER_ASYNC_PLAYER
#include "player_worker.h"
#endif

namespace {

// A trace entry. The NAME IS AN INTERNED ID, not a string: a six-virtual-hour scenario with the
// panel on is 1.3 million frames and several million calls, and storing a std::string per entry
// spent more time in the allocator than in the app. Interning made the suite five times faster and
// the long scenarios possible at all.
struct Call { int name_id; long long arg; long long at_ms; };
struct Script { std::string name; std::vector<long long> vals; size_t next; };

pthread_mutex_t g_lock = PTHREAD_MUTEX_INITIALIZER;
pthread_cond_t  g_tick = PTHREAD_COND_INITIALIZER;   // broadcast whenever the clock moves
// Passive waiters (the harness's own main thread) poll on this one, which is never signalled. They
// are waiting for the END of the run, so waking them on every clock move — 1.3 million times in a
// six-hour screen-on scenario — is pure cost for a question whose answer changes once.
pthread_cond_t  g_slow = PTHREAD_COND_INITIALIZER;
// The earliest virtual time a PASSIVE waiter is waiting for. They are not woken by every clock
// move, so the clock wakes them when it crosses this — otherwise a run overshot its budget by
// however far the frame loop got during one 20 ms poll, which at these speeds was tens of seconds.
long long g_passive_target = 0;
std::vector<Call>*   g_trace  = nullptr;
std::vector<Script>* g_script = nullptr;
// Scripted per-call delays, indexed by interned name id — a call the app makes that COSTS virtual
// time. See cinder_harness_script_delay in harness.h for why a stub that returns instantly is not
// a neutral default.
std::vector<long long>* g_delay = nullptr;
std::vector<std::string>* g_names = nullptr;                 // id -> name
std::map<std::string, int>* g_name_id = nullptr;             // name -> id
std::vector<std::pair<std::string, long long> >* g_state = nullptr;   // the faked UI state store

long long   g_now_ms   = 0;
static bool g_fake_rx_enabled = false;
static bool g_fake_rx_aac_result = true, g_fake_rx_ldac_result = true;
static int g_fake_rx_sink_status = 1;
static int g_fake_rx_wait_status = 2;
static bool g_fake_rx_ldac_fault = false;
static int g_fake_rx_handle_cookie = 0;
static int g_fake_dmp_handle_cookie = 0;
static bool fake_dmp_false() { return false; }
static bool fake_dmp_true() { return true; }
static int g_fake_sss_handle_cookie = 0;   // libSoundServiceSettingsDmp, for "sound_service_dsd_mode"

// Per-thread role. 0 = not seen yet, RUNNING = executing app code, SLEEPING = parked with a wake
// target registered, PASSIVE = the harness's own main thread, which waits out the run budget and
// must never influence the clock (its target is the whole scenario; letting it count would jump
// straight to the end).
enum { T_NEW = 0, T_RUNNING = 1, T_SLEEPING = 2, T_PASSIVE = 3 };
__thread int t_role = T_NEW;

struct Waiter { pthread_t th; long long target; };
std::vector<Waiter>* g_waiters = nullptr;   // threads parked with a wake target
// Threads known to be executing app code right now, and since when (real ms) each has been seen
// blocked: 0 = it was runnable at the last look. See drop_stuck_runners.
std::map<pid_t, long long>* g_running = nullptr;
long long g_last_move_real = 0;             // real ms of the last clock jump — the stall fallback

struct Lock {
    Lock()  { pthread_mutex_lock(&g_lock); }
    ~Lock() { pthread_mutex_unlock(&g_lock); }
};

void ensure() {
    if (!g_trace)  g_trace  = new std::vector<Call>();
    if (!g_script) g_script = new std::vector<Script>();
    if (!g_waiters) g_waiters = new std::vector<Waiter>();
    if (!g_running) g_running = new std::map<pid_t, long long>();
    if (!g_state) g_state = new std::vector<std::pair<std::string, long long> >();
    if (!g_names) g_names = new std::vector<std::string>();
    if (!g_name_id) g_name_id = new std::map<std::string, int>();
    if (!g_delay) g_delay = new std::vector<long long>();
}

extern "C" void cinder_harness_fs_due(long long now_ms);   // fakefs.cpp
extern "C" void cinder_harness_state_due(long long now_ms);   // below, with the state store
extern "C" void cinder_harness_input_due(long long now_ms);   // fakeinput.cpp
extern "C" int  cinder_harness_input_next(long long* out);    // fakeinput.cpp

// Name -> id, creating the id if this is the first time. Caller holds the lock.
int intern(const char* name) {
    const std::string key(name ? name : "?");
    std::map<std::string, int>::iterator it = g_name_id->find(key);
    if (it != g_name_id->end()) return it->second;
    const int id = (int)g_names->size();
    g_names->push_back(key);
    (*g_name_id)[key] = id;
    return id;
}

// …and the read-only direction, for the query side: -1 means "nothing was ever recorded under that
// name", which every counter below then reports as zero rather than inventing an id for it.
int name_id_of(const char* name) {
    if (!g_name_id) return -1;
    std::map<std::string, int>::const_iterator it = g_name_id->find(std::string(name ? name : "?"));
    return it == g_name_id->end() ? -1 : it->second;
}

// The REAL clock — the harness's own watchdog cannot use the virtual one it is policing.
long long real_ms() {
    struct timespec ts;
    syscall(SYS_clock_gettime, CLOCK_MONOTONIC, &ts);
    return (long long)ts.tv_sec * 1000 + ts.tv_nsec / 1000000;
}

long long g_started_real = 0;

// A frame loop that stops sleeping (a spin, a deadlock, a blocking call we forgot to stub) would
// freeze virtual time and hang the waiters forever. Bound the whole run in REAL seconds.
const long long kRealBudgetMs = 60000;

// The trace printer with no locking of its own: both callers already hold g_lock — the public
// cinder_harness_dump takes it, and the watchdog fires from inside the wait loop, which holds it.
void dump_unlocked(int max_lines) {
    int n = 0;
    std::fprintf(stderr, "--- trace (%zu calls) ---\n", g_trace->size());
    for (auto& c : *g_trace) {
        if (max_lines > 0 && n++ >= max_lines) {
            std::fprintf(stderr, "  ... %zu more\n", g_trace->size() - (size_t)max_lines);
            break;
        }
        std::fprintf(stderr, "  %8lldms  %s(%lld)\n", c.at_ms, (*g_names)[c.name_id].c_str(), c.arg);
    }
}

// Called with g_lock HELD (it is reached from inside the wait loop), so it must not take it again.
void watchdog_or_die() {
    if (g_started_real == 0) g_started_real = real_ms();
    if (real_ms() - g_started_real <= kRealBudgetMs) return;
    std::fprintf(stderr, "\nHARNESS: real-time budget exhausted at virtual t=%lldms — the frame "
                         "loop stopped advancing the clock (spin? unstubbed blocking call?).\n",
                 g_now_ms);
    dump_unlocked(200);
    std::fflush(stderr);
    _exit(3);
}

pid_t my_tid() {
    static __thread pid_t tid = 0;
    if (tid == 0) tid = (pid_t)syscall(SYS_gettid);
    return tid;
}

// This thread is about to execute app code. Called from cinder_harness_record (with the lock held),
// so any thread that touches the app is counted even if it has never slept — which is the whole
// point: the frame loop is mid-frame, not parked, at the moment healthy_timer first sleeps.
void mark_running() {
    if (t_role == T_NEW) { t_role = T_RUNNING; (*g_running)[my_tid()] = 0; }
}

// The kernel's word on one of our threads: 'R' runnable, 'S'/'D' blocked, 0 = it has exited.
char thread_state(pid_t tid) {
    char path[64], line[256];
    std::snprintf(path, sizeof path, "/proc/self/task/%d/stat", (int)tid);
    const int fd = (int)syscall(SYS_openat, AT_FDCWD, path, O_RDONLY);   // not the faked open()
    if (fd < 0) return 0;
    const long n = syscall(SYS_read, fd, line, sizeof line - 1);
    syscall(SYS_close, fd);
    if (n <= 0) return 0;
    line[n] = 0;
    const char* p = std::strrchr(line, ')');   // the name field can hold spaces
    return p && p[1] == ' ' ? p[2] : 0;
}

// Drop the runners that will not say when they want to wake: gone, or blocked for 20 ms. One that
// is runnable is only waiting for a core and is never dropped. Until 12-13 this went by elapsed
// time alone, so on a busy machine the clock jumped past a frame loop that was mid-frame, and
// scenarios that count frames or attempts failed there and nowhere else (async-library-never).
void drop_stuck_runners() {
    const long long now = real_ms();
    for (std::map<pid_t, long long>::iterator it = g_running->begin(); it != g_running->end();) {
        const char st = thread_state(it->first);
        if (st == 0 || (st != 'R' && it->second != 0 && now - it->second >= 20)) {
            g_running->erase(it++);
            continue;
        }
        it->second = st == 'R' ? 0 : it->second != 0 ? it->second : now;
        ++it;
    }
}

// The player's thread has a job and has not said when it wants to wake. The clock, and every other
// thread's wake, waits for it: a virtual frame takes microseconds of real time, so the frame loop
// ran seconds ahead while that thread was still on its way into a scripted delay, and the delay
// then counted from there (rapid-skip-touch, 1 run in 7). Unlike a runner it is never forgotten:
// it blocks in real time only between jobs. Caller holds the lock.
bool player_due() {
#ifdef CINDER_ASYNC_PLAYER
    if (!worker::busy() || worker::here()) return false;
    worker::State& s = worker::st();
    if (s.up.load())
        for (size_t i = 0; i < g_waiters->size(); i++)
            if (pthread_equal((*g_waiters)[i].th, s.th)) return (*g_waiters)[i].target <= g_now_ms;
    return true;
#else
    return false;
#endif
}

void wait_a_moment(bool passive = false);

// …and the other way round: a job's calls wait until every other thread is asleep. Run beside the
// frame that handed it over, the job was sometimes done before that frame looked at busy() and
// sometimes not, and the trace differed from run to run. Caller holds the lock.
void player_turn() {
#ifdef CINDER_ASYNC_PLAYER
    if (!worker::here()) return;
    while (g_running->size() != g_running->count(my_tid())) {
        wait_a_moment();
        watchdog_or_die();
        drop_stuck_runners();
    }
#endif
}

// Jump to the earliest wake time anybody is waiting for, if nothing is still running. Caller holds
// the lock.
void try_advance() {
    if (!g_waiters || g_waiters->empty() || player_due()) return;
    if (!g_running->empty()) {
        // Something is executing app code and has not said when it wants to wake. Normally we wait
        // for it — but a thread that exits without sleeping again would stall the clock for good,
        // and the app has exactly one of those: healthy_timer sleeps nine seconds, clears the
        // bad-boot counter and returns. So after 20 ms of real time with no progress, FORGET the ones
        // that have exited or are blocked — otherwise every later advance pays that 20 ms again,
        // which turned a two-second suite into a four-minute one. A forgotten thread re-counts
        // itself when it next returns from a sleep.
        if (real_ms() - g_last_move_real < 20) return;
        drop_stuck_runners();
        if (!g_running->empty()) return;
    }
    long long earliest = (*g_waiters)[0].target;
    for (size_t i = 1; i < g_waiters->size(); i++)
        if ((*g_waiters)[i].target < earliest) earliest = (*g_waiters)[i].target;
    // A scheduled input event is a wake-up too: stop the clock there rather than stepping over it,
    // or a tap aimed at t=50s would only reach the app when the frame it landed in finished
    // sleeping — up to a second later with the panel dark.
    long long ev = 0;
    if (cinder_harness_input_next(&ev) && ev > g_now_ms && ev < earliest) earliest = ev;
    if (earliest <= g_now_ms) return;
    g_now_ms = earliest;
    if (g_passive_target != 0 && g_now_ms >= g_passive_target) pthread_cond_broadcast(&g_slow);
    // Scheduled changes to the device's world land BEFORE anything observes the new time.
    cinder_harness_fs_due(g_now_ms);
    cinder_harness_state_due(g_now_ms);
    cinder_harness_input_due(g_now_ms);
    g_last_move_real = real_ms();
    pthread_cond_broadcast(&g_tick);
}

void wait_a_moment(bool passive) {   // caller holds the lock; releases it while parked
    struct timespec until;
    syscall(SYS_clock_gettime, CLOCK_REALTIME, &until);
    until.tv_nsec += 20 * 1000000L;
    if (until.tv_nsec >= 1000000000L) { until.tv_sec++; until.tv_nsec -= 1000000000L; }
    pthread_cond_timedwait(passive ? &g_slow : &g_tick, &g_lock, &until);
}

void sleep_for(long long ms) {
    Lock l; ensure();
    if (g_last_move_real == 0) g_last_move_real = real_ms();
    const long long target = g_now_ms + ms;

    if (t_role == T_PASSIVE) {
        // The harness's own main thread: it waits for virtual time to arrive and contributes
        // nothing to when the clock jumps.
        if (g_passive_target == 0 || target < g_passive_target) g_passive_target = target;
        while (g_now_ms < target) {
            try_advance();
            if (g_now_ms >= target) break;
            wait_a_moment(true);
            watchdog_or_die();
        }
        g_passive_target = 0;
        return;
    }

    mark_running();
    t_role = T_SLEEPING;
    g_running->erase(my_tid());
    Waiter w; w.th = pthread_self(); w.target = target;
    g_waiters->push_back(w);
#ifdef CINDER_ASYNC_PLAYER
    if (worker::busy()) pthread_cond_broadcast(&g_tick);   // player_turn may be waiting for this
#endif

    while (g_now_ms < target || player_due()) {
        try_advance();
        // RE-CHECK BEFORE PARKING. In the common case this thread's own wake is the earliest one
        // pending, so try_advance has just moved the clock to exactly what it was waiting for and
        // there is nothing to park for. Parking anyway cost one wait per frame — with the wait
        // bounded at 20 ms of REAL time for the stall fallback, that made every 16 ms virtual frame
        // take 20 ms of wall clock, and a two-second suite ran for four minutes.
        if (g_now_ms >= target && !player_due()) break;
        wait_a_moment();
        watchdog_or_die();
    }

    for (size_t i = 0; i < g_waiters->size(); i++)
        if (pthread_equal((*g_waiters)[i].th, pthread_self())) {
            g_waiters->erase(g_waiters->begin() + (long)i);
            break;
        }
    t_role = T_RUNNING;
    (*g_running)[my_tid()] = 0;
}

} // namespace

extern "C" {

// The hot path. `slot` is a per-call-site cache of the interned id: the generated stubs are called
// millions of times in a long scenario, and looking the name up in a map — under the lock, with a
// string compare — was most of the cost of running one.
// THE TRACE ENDS AT THE BUDGET. The app does not stop when the budget runs out: its frame loop
// keeps going through finalize (which only stops the pump ticker) and while the checks are read.
// How much virtual time passes before the harness's own thread gets round to finalize depends on
// how busy the machine is — 3.2 s on a loaded one, enough for zappin-aba-stale-uri to see a fourth
// preview request (got 4, want 3: 7 runs in 36 with twelve at once, never one at a time). So once
// the clock passes the budget, app calls are no longer recorded and every check reads the same
// window on any machine. The lifecycle (`easel:…`, e.g. OnFinalize) is still recorded: it is the
// harness's own shutdown, and "shut down cleanly" is asserted on it.
static long long g_record_until = 0;   // 0 = no end (before cinder_harness_run sets the budget)

static bool recorded(int id) {   // caller holds the lock
    return g_record_until == 0 || g_now_ms <= g_record_until
        || (*g_names)[(size_t)id].compare(0, 6, "easel:") == 0;
}

// Every trace entry goes through here, the fakes' too, so the budget cut above is one rule.
static void trace_push(int id, long long arg) {   // caller holds the lock
    if (recorded(id)) g_trace->push_back(Call{id, arg, g_now_ms});
}

void cinder_harness_record_cached(int* slot, const char* name, long long arg) {
    Lock l; ensure();
    mark_running();
    player_turn();
    if (*slot < 0) *slot = intern(name);
    trace_push(*slot, arg);
}

void cinder_harness_record(const char* name, long long arg) {
    Lock l; ensure();
    mark_running();   // this thread is executing app code — the clock must not jump past it
    player_turn();
    const int id = intern(name);
    trace_push(id, arg);
}

void cinder_harness_record_until(long long ms) { Lock l; g_record_until = ms; }
// The run is over: the app goes on, and nothing it does is part of the test any more.
int cinder_harness_over(void) { Lock l; return g_record_until != 0 && g_now_ms > g_record_until; }

// For callers that ALREADY HOLD g_lock — currently only the scheduled-filesystem-change hook,
// which the clock invokes from inside try_advance. Taking the lock again there deadlocks: it is a
// plain mutex, not a recursive one.
void cinder_harness_record_locked(const char* name, long long arg) {
    ensure();
    const int id = intern(name);
    trace_push(id, arg);
}

// Zero unless a scenario armed at least one delay, so the stubs' guard is a plain load and the
// millions-of-calls path is untouched by this existing.
int cinder_harness_delays_armed = 0;

void cinder_harness_script_delay(const char* name, long long ms) {
    Lock l; ensure();
    const int id = intern(name);
    if ((int)g_delay->size() <= id) g_delay->resize((size_t)id + 1, 0);
    (*g_delay)[(size_t)id] = ms;
    if (ms > 0) cinder_harness_delays_armed = 1;
}

// Called by the generated stubs, AFTER they have recorded (so the call is in the trace at the time
// it started, which is what a rate assertion wants) and BEFORE they return. Sleeping here is
// sleeping on the app's own thread, exactly as a blocking IPC does on device.
void cinder_harness_delay(int slot) {
    long long ms = 0;
    {
        Lock l; ensure();
        if (slot >= 0 && slot < (int)g_delay->size()) ms = (*g_delay)[(size_t)slot];
    }
    if (ms > 0) sleep_for(ms);
}

int cinder_harness_scripted(const char* name, long long* out) {
    Lock l; ensure();
    for (auto& s : *g_script) {
        if (s.name != name) continue;
        if (s.vals.empty()) return 0;
        size_t i = s.next < s.vals.size() ? s.next : s.vals.size() - 1;
        s.next++;
        if (out) *out = s.vals[i];
        return 1;
    }
    return 0;
}

void cinder_harness_state_set(const char* key, long long value) {
    Lock l; ensure();
    for (size_t i = 0; i < g_state->size(); i++)
        if ((*g_state)[i].first == key) { (*g_state)[i].second = value; return; }
    g_state->push_back(std::make_pair(std::string(key), value));
}

// Scheduled writes to the same store, applied by the clock like cinder_harness_fs_write_at. How a
// scenario says "the user flipped the switch" in the same instant as the tap that carries it: the
// real navigator changes its own state before handing the shell the action, and the shell reads it.
struct StateAt { long long at; std::string key; long long value; };
std::vector<StateAt>* g_state_at = nullptr;

void cinder_harness_state_set_at(long long at_ms, const char* key, long long value) {
    Lock l; ensure();
    if (!g_state_at) g_state_at = new std::vector<StateAt>();
    StateAt s;
    s.at = at_ms;
    s.key = key ? key : "";
    s.value = value;
    g_state_at->push_back(s);
}

// ── NFC ──────────────────────────────────────────────────────────────────────────────────────
// Just enough of NfcService: it opens, starts and hands a tap to the app's listener (slot 2,
// OnBluetoothOob). The record is read as bt_nfc.cpp reads it: address vector at +0, name at +0x1c.
static long long g_nfc_tap_ms = 0;   // 0 = no reader in this scenario, -1 = tap delivered
static int       g_nfc_tap_addr = 0;
static void*     g_nfc_app_listener = nullptr;
static int  fake_nfc_ok(void*) { return 0; }
static int  fake_nfc_listen(void*, void* l, const std::string*) { g_nfc_app_listener = l; return 0; }
static void* fake_nfc_create(void) {
    static void* vt[16];
    static void* obj[1] = { vt };
    for (int i = 0; i < 16; i++) vt[i] = (void*)&fake_nfc_ok;
    vt[10] = (void*)&fake_nfc_listen;
    return obj;
}
void cinder_harness_nfc_tap_at(long long ms, int addr_last) { g_nfc_tap_ms = ms; g_nfc_tap_addr = addr_last; }
static void nfc_due(long long now) {
    if (g_nfc_tap_ms <= 0 || now < g_nfc_tap_ms || !g_nfc_app_listener) return;
    g_nfc_tap_ms = -1;
    alignas(16) static unsigned char rec[0x1c + sizeof(std::string)];
    const unsigned char a[6] = {0x00, 0x00, 0x5E, 0x00, 0x53, (unsigned char)g_nfc_tap_addr};
    new (rec) std::vector<unsigned char>(a, a + 6);
    new (rec + 0x1c) std::string("tag");
    typedef void (*fn)(void*, const void*);
    ((fn)(*static_cast<void***>(g_nfc_app_listener))[2])(g_nfc_app_listener, rec);
}

// Clock lock held.
void cinder_harness_state_due(long long now) {
    nfc_due(now);
    if (!g_state_at) return;
    for (size_t i = 0; i < g_state_at->size();) {
        const StateAt& s = (*g_state_at)[i];
        if (s.at > now) { i++; continue; }
        bool found = false;
        for (size_t j = 0; j < g_state->size(); j++)
            if ((*g_state)[j].first == s.key) { (*g_state)[j].second = s.value; found = true; break; }
        if (!found) g_state->push_back(std::make_pair(s.key, s.value));
        g_state_at->erase(g_state_at->begin() + (long)i);
    }
}

long long cinder_harness_state_get(const char* key, long long fallback) {
    Lock l; ensure();
    for (size_t i = 0; i < g_state->size(); i++)
        if ((*g_state)[i].first == key) return (*g_state)[i].second;
    return fallback;
}

// The app's soft restart (main.cpp ipc_dead_restart_tick) ends the process; here it is recorded.
extern void (*g_ipc_restart_exit)(int);
static void fake_ipc_restart(int rc) { cinder_harness_record("ipc:restart", rc); }

void cinder_harness_reset(void) {
    g_ipc_restart_exit = fake_ipc_restart;
    Lock l; ensure();
    g_trace->clear();
    g_script->clear();
    g_state->clear();
    if (g_state_at) g_state_at->clear();
    g_names->clear();
    g_name_id->clear();
    g_delay->clear();
    cinder_harness_delays_armed = 0;
    g_now_ms = 0;
    g_waiters->clear();
    g_running->clear();
    g_passive_target = 0;
    g_last_move_real = 0;
    g_started_real = 0;
    g_fake_rx_enabled = false;
    g_nfc_tap_ms = 0;
    g_nfc_app_listener = nullptr;
    g_fake_rx_aac_result = g_fake_rx_ldac_result = true;
    g_fake_rx_sink_status = 1;
    g_fake_rx_wait_status = 2;
    g_fake_rx_ldac_fault = false;
}

void cinder_harness_script(const char* name, long long value) {
    cinder_harness_script_seq(name, &value, 1);
}

void cinder_harness_script_seq(const char* name, const long long* vals, int count) {
    Lock l; ensure();
    for (auto& s : *g_script) {
        if (s.name == name) { s.vals.assign(vals, vals + count); s.next = 0; return; }
    }
    Script s; s.name = name; s.vals.assign(vals, vals + count); s.next = 0;
    g_script->push_back(s);
}

int cinder_harness_count(const char* name) {
    Lock l; ensure();
    const int id = name_id_of(name);
    if (id < 0) return 0;
    int n = 0;
    for (auto& c : *g_trace) if (c.name_id == id) n++;
    return n;
}

long long cinder_harness_arg(const char* name, int nth) {
    Lock l; ensure();
    const int id = name_id_of(name);
    if (id < 0) return 0;
    int n = 0;
    for (auto& c : *g_trace) if (c.name_id == id && n++ == nth) return c.arg;
    return 0;
}

long long cinder_harness_first_ms(const char* name) {
    Lock l; ensure();
    const int id = name_id_of(name);
    if (id < 0) return -1;
    for (auto& c : *g_trace) if (c.name_id == id) return c.at_ms;
    return -1;
}

long long cinder_harness_last_ms(const char* name) {
    Lock l; ensure();
    const int id = name_id_of(name);
    if (id < 0) return -1;
    long long r = -1;
    for (auto& c : *g_trace) if (c.name_id == id) r = c.at_ms;
    return r;
}

int cinder_harness_count_between(const char* name, long long from_ms, long long to_ms) {
    Lock l; ensure();
    const int id = name_id_of(name);
    if (id < 0) return 0;
    int n = 0;
    for (auto& c : *g_trace)
        if (c.name_id == id && c.at_ms >= from_ms && c.at_ms < to_ms) n++;
    return n;
}

int cinder_harness_before(const char* a, const char* b) {
    long long fa = cinder_harness_first_ms(a), fb = cinder_harness_first_ms(b);
    if (fa < 0 || fb < 0) return -1;
    if (fa != fb) return fa < fb ? 1 : 0;
    // Same virtual millisecond — fall back to trace order, which is the real answer.
    Lock l; ensure();
    const int ia = name_id_of(a), ib = name_id_of(b);
    for (auto& c : *g_trace) {
        if (c.name_id == ia) return 1;
        if (c.name_id == ib) return 0;
    }
    return -1;
}

int cinder_harness_last_before(const char* a, const char* b) {
    Lock l; ensure();
    const int ia = name_id_of(a), ib = name_id_of(b);
    if (ia < 0 || ib < 0) return -1;
    long long last_a = -1, last_b = -1;
    for (size_t i = 0; i < g_trace->size(); ++i) {
        if ((*g_trace)[i].name_id == ia) last_a = (long long)i;
        if ((*g_trace)[i].name_id == ib) last_b = (long long)i;
    }
    if (last_a < 0 || last_b < 0) return -1;
    return last_a < last_b ? 1 : 0;
}

void cinder_harness_dump(int max_lines) {
    Lock l; ensure();
    dump_unlocked(max_lines);
}

int cinder_harness_each_name(const char* prefix, void (*fn)(const char* name, int count, void* ctx),
                             void* ctx) {
    std::vector<std::pair<std::string, int>> hits;
    {
        Lock l; ensure();
        const size_t n = std::strlen(prefix);
        std::vector<int> count(g_names->size(), 0);
        for (auto& c : *g_trace) count[c.name_id]++;
        for (size_t id = 0; id < g_names->size(); ++id)
            if (count[id] && (*g_names)[id].compare(0, n, prefix) == 0)
                hits.emplace_back((*g_names)[id], count[id]);
    }
    for (auto& h : hits) fn(h.first.c_str(), h.second, ctx);
    return (int)hits.size();
}

void cinder_harness_clock_passive(void) {
    Lock l; ensure();
    if (t_role == T_RUNNING) g_running->erase(my_tid());
    t_role = T_PASSIVE;
}

long long cinder_harness_now_ms(void) { Lock l; return g_now_ms; }

// ── libc overrides: the virtual clock ────────────────────────────────────────────────────────
// These win over libc because main.o leaves them undefined and the linker takes the first
// definition it finds — ours, in this object.

int usleep(useconds_t us) {
    sleep_for((long long)(us / 1000));
    return 0;
}

unsigned int sleep(unsigned int sec) {
    sleep_for((long long)sec * 1000);
    return 0;
}

// worker::settle() waits for the player's thread in 2 ms nanosleeps: on the virtual clock, or the
// loop sits in real time until it is written off as stuck. Every other nanosleep is a real one.
int nanosleep(const struct timespec* req, struct timespec* rem) {
#ifdef CINDER_ASYNC_PLAYER
    if (t_role != T_PASSIVE && worker::busy() && !worker::here()) {
        sleep_for((long long)req->tv_sec * 1000 + req->tv_nsec / 1000000);
        return 0;
    }
#endif
    return (int)syscall(SYS_nanosleep, req, rem);
}

// A thread counts as running from the moment it is created, not from its first call into a fake:
// on a busy machine it may not get a core for a while, and the clock ran 55 s ahead of the library
// thread before it had opened anything. run.sh links with --wrap=pthread_create. The creator waits
// until the new thread has counted itself, so there is no gap between the two.
int __real_pthread_create(pthread_t*, const pthread_attr_t*, void* (*)(void*), void*);

struct Spawn { void* (*fn)(void*); void* arg; sem_t counted; };

static void* spawned(void* p) {
    Spawn* sp = (Spawn*)p;
    void* (*fn)(void*) = sp->fn;
    void* arg = sp->arg;
    { Lock l; ensure(); mark_running(); }
    sem_post(&sp->counted);   // `sp` is on the creator's stack: not ours from here on
    void* r = fn(arg);
    { Lock l; g_running->erase(my_tid()); }
    return r;
}

int __wrap_pthread_create(pthread_t* th, const pthread_attr_t* at, void* (*fn)(void*), void* arg) {
    Spawn sp; sp.fn = fn; sp.arg = arg;
    sem_init(&sp.counted, 0, 0);
    const int rc = __real_pthread_create(th, at, spawned, &sp);
    if (rc == 0) while (sem_wait(&sp.counted) != 0) {}   // EINTR: the app's watchdog uses signals
    sem_destroy(&sp.counted);
    return rc;
}

// The app flushes the player's disks before a power-off. Passed through, that waits for every disk
// of the machine running the tests: autooff-idle asks twelve times, and one mount that does not
// answer hangs it for good (12-13, a snap's FUSE mount under WSL).
void sync(void) { cinder_harness_record("sync", 0); }

// poll(), virtualised. The frame loop waits on its input descriptors with poll() rather than
// usleep() once input is up — which is right on the device (an event returns immediately at any
// budget) and would run the harness in REAL time, because poll is a syscall the virtual clock knows
// nothing about. A 70-second scenario took 70 seconds and tripped the watchdog.
//
// So: ask the kernel whether anything is ready RIGHT NOW, and if not, sleep the timeout on the
// virtual clock and ask once more. Events are written into the fake input FIFOs by the clock itself
// as it crosses their scheduled time, so by the second ask they are there.
int poll(struct pollfd* fds, nfds_t nfds, int timeout) {
    int r = (int)syscall(SYS_poll, fds, (long)nfds, 0);
    if (r != 0 || timeout == 0) return r;
    sleep_for(timeout < 0 ? 1000 : timeout);
    return (int)syscall(SYS_poll, fds, (long)nfds, 0);
}

int clock_gettime(clockid_t clk, struct timespec* ts) {
    // glibc marks ts nonnull, so no null check — a caller passing null is already undefined.
    long long ms;
    { Lock l; ms = g_now_ms; }
    // Wall clock gets an epoch so date maths in the app sees a plausible year, monotonic starts
    // at zero like a freshly booted device.
    // `wall_offset_s` lets a scenario step the WALL clock (a date set by hand, the 2038 wrap) while
    // the monotonic one runs on, which is exactly the split the device has.
    long long base = (clk == CLOCK_REALTIME)
        ? 1756000000LL + cinder_harness_state_get("wall_offset_s", 0) : 0;
    ts->tv_sec  = base + ms / 1000;
    ts->tv_nsec = (ms % 1000) * 1000000;
    return 0;
}

time_t time(time_t* t) {
    long long ms; { Lock l; ms = g_now_ms; }
    time_t v = (time_t)(1756000000LL + cinder_harness_state_get("wall_offset_s", 0) + ms / 1000);
    if (t) *t = v;
    return v;
}

// The mount table as the two cinder-msc modes leave it. Mirrors scenarios.cpp's fixture — kept
// here as well because `system()` has to be able to move it without the scenario's help.
static const char* kMountsWithContents =
    "rootfs / rootfs rw 0 0\n"
    "/emmc@usrdata /data ext4 rw,nodev,noexec,noatime 0 0\n"
    "/emmc@contents /contents vfat rw,noexec,noatime,fmask=0000,dmask=0000 0 0\n";
static const char* kMountsNoContents =
    "rootfs / rootfs rw 0 0\n"
    "/emmc@usrdata /data ext4 rw,nodev,noexec,noatime 0 0\n";

// ── libc overrides: the device surface main.cpp shells out to ────────────────────────────────
// Recorded, not executed. `system("… cinder-msc usb-rescue")` on a build machine would at best do
// nothing and at worst find a same-named binary; in the trace it is a fact the test can assert on.

// ── the app's log, counted ───────────────────────────────────────────────────────────────────
// clog_ writes one prefixed line to stderr per event and fflushes it, and the launcher redirects
// stderr to /contents/cinderhome.log — a file on the fragile vfat partition the user's music also
// lives on. So a log line is a flash write, and a log line ON A TIMER is a flash write per tick
// forever. Two defects of exactly that shape have already shipped (a boot-animation re-kill at
// 62 Hz, and a bootcount retry at 1 Hz that logged its failure every time and accounted for 99.5%
// of a six-hour log). Counting the lines makes the whole class assertable: see the `log-volume`
// scenario.
//
// Only lines carrying the app's own prefix are counted. fprintf is a shared symbol — the harness
// prints through it too — and the prefix is what tells the app's voice from ours.
int fprintf(FILE* stream, const char* fmt, ...) {
    char buf[2048];
    va_list ap;
    va_start(ap, fmt);
    int n = vsnprintf(buf, sizeof buf, fmt, ap);
    va_end(ap);
    if (!std::strncmp(buf, "[cinder-home]", 13)) {
        Lock l; ensure();
        // The line itself goes into the trace name, trimmed: a dump then shows WHICH line ran away,
        // which is the only question worth asking once the count is too high.
        std::string text(buf);
        while (!text.empty() && (text[text.size() - 1] == '\n' || text[text.size() - 1] == ' '))
            text.erase(text.size() - 1);
        if (text.size() > 96) text.resize(96);
        trace_push(intern("log"), 1);
        trace_push(intern(text.c_str()), 0);
    }
    if (n > 0) fwrite(buf, 1, (size_t)(n < (int)sizeof buf ? n : (int)sizeof buf - 1), stream);
    return n;
}

int system(const char* cmd) {
    cinder_harness_record("system", 0);
    if (cmd) { Lock l; ensure(); g_trace->back().name_id = intern((std::string("system:") + cmd).c_str()); }
    // RECORDED, AND — for the one helper whose whole job is a mount — MODELLED. cinder-msc moves
    // /contents in and out of the mount table, and the app decides what to do next by reading that
    // table back. A fake that records the call but leaves the world unchanged makes the app's own
    // check of its work always fail, which is worse than not faking it at all: the usb-msc exit
    // path would report "did NOT remount" on every run. Outside the lock above — fs_write takes it.
    // Scripted: a hand-over refused because something holds /contents. Nothing moves.
    long long busy = 0;
    if (cmd && std::strstr(cmd, "cinder-msc on") && cinder_harness_scripted("cinder-msc on", &busy) && busy)
        return (int)busy;
    if (cmd && std::strstr(cmd, "cinder-msc")) {
        if (std::strstr(cmd, " off"))     cinder_harness_fs_write("/proc/mounts", kMountsWithContents);
        else if (std::strstr(cmd, " on")) cinder_harness_fs_write("/proc/mounts", kMountsNoContents);
    }
    return 0;
}

FILE* popen(const char* cmd, const char* /*mode*/) {
    Lock l; ensure();
    trace_push(intern((std::string("popen:") + (cmd ? cmd : "?")).c_str()), 0);
    return nullptr;   // "the command is not available" — the app's own degraded path
}

int pclose(FILE*) { return -1; }

// ── A minimal DisplayService, because the panel-blank bug was INVISIBLE without one ─────────────
//
// Everything else here degrades honestly when dlopen returns null: the app takes its "service not
// available" path and the scenario still means something. The backlight is the exception, because
// the service is not an optional extra there — it is half of the operation.
//
// `set_backlight`'s own comment has recorded since 2026-08-19 that writing 0 to the sysfs node does
// NOT darken the glass (node at 0, service at 2, panel still lit). Both blank paths — the idle
// timeout and the Power button — wrote only the node. With dlopen stubbed to null the harness saw
// the node go to "0" and would have called that a pass, which is exactly the shape of the bug: the
// observable half worked and the half that mattered was missing.
//
// So: enough of a DisplayServiceClient to be CALLED and COUNTED. Two vtable slots, matching
// main.cpp's VIDX_SetLCDBacklightBrightness = 11 and VIDX_GetLCDBacklightBrightness = 12. The
// remembered level starts at 2, which is the level the real service was measured reporting.
static unsigned g_fake_bl_level = 2;

// An opt-in BtPlayerService for receiver scenarios. The default is still the honest missing-.so
// path, so existing boot scenarios keep exercising degraded startup.
static void* g_fake_rx_vtbl[32];
static void* g_fake_rx_obj[2];
static int fake_rx_zero(void*) { return 0; }
static int fake_rx_disconnect(void*) {
    cinder_harness_record("rx:RequestDisconnection", 0);
    return 0;
}
static int fake_rx_stop_wait(void*) {
    cinder_harness_record("rx:RequestStopConnectWait", 0);
    return 0;
}
static int fake_rx_stop_sound(void*) {
    cinder_harness_record("rx:StopSound", 0);
    return 0;
}
static int fake_rx_sink(void*) { return g_fake_rx_sink_status; }
static int fake_rx_codec(void*) {
    cinder_harness_record("rx:GetTrackCodec", 0);
    return 0;
}
static int fake_rx_wait(void*) {
    cinder_harness_record("rx:RequestStartConnectWait", 0);
    g_fake_rx_sink_status = g_fake_rx_wait_status;
    return 0;
}
static bool fake_rx_aac(void*, const bool* enabled) {
    cinder_harness_record("rx:SetAAC", enabled && *enabled ? 1 : 0);
    cinder_harness_record("rx:SetAAC:result", g_fake_rx_aac_result ? 1 : 0);
    return g_fake_rx_aac_result;
}
static bool fake_rx_ldac(void*, const bool* enabled) {
    cinder_harness_record("rx:SetLDAC", enabled && *enabled ? 1 : 0);
    if (g_fake_rx_ldac_fault) raise(SIGSEGV);
    cinder_harness_record("rx:SetLDAC:result", g_fake_rx_ldac_result ? 1 : 0);
    return g_fake_rx_ldac_result;
}
static void* fake_rx_create(void) {
    for (unsigned i = 0; i < sizeof g_fake_rx_vtbl / sizeof *g_fake_rx_vtbl; ++i)
        g_fake_rx_vtbl[i] = (void*)&fake_rx_zero;
    g_fake_rx_vtbl[3] = (void*)&fake_rx_sink;
    g_fake_rx_vtbl[11] = (void*)&fake_rx_wait;
    g_fake_rx_vtbl[9] = (void*)&fake_rx_disconnect;
    g_fake_rx_vtbl[12] = (void*)&fake_rx_stop_wait;
    g_fake_rx_vtbl[14] = (void*)&fake_rx_stop_sound;
    g_fake_rx_vtbl[20] = (void*)&fake_rx_aac;
    g_fake_rx_vtbl[21] = (void*)&fake_rx_ldac;
    g_fake_rx_vtbl[24] = (void*)&fake_rx_codec;
    g_fake_rx_obj[0] = g_fake_rx_vtbl;
    g_fake_rx_obj[1] = nullptr;
    return g_fake_rx_obj;
}

void cinder_harness_rx_service_enable(int enabled) { g_fake_rx_enabled = enabled != 0; }
void cinder_harness_rx_setter_results(int aac, int ldac) {
    g_fake_rx_aac_result = aac != 0;
    g_fake_rx_ldac_result = ldac != 0;
}
void cinder_harness_rx_wait_status(int status) { g_fake_rx_wait_status = status; }
void cinder_harness_rx_fault_ldac(int enabled) { g_fake_rx_ldac_fault = enabled != 0; }

static void fake_bl_set(void*, const unsigned* level) {
    Lock l; ensure();
    g_fake_bl_level = level ? *level : 0;
    trace_push(intern("display:SetLCDBacklightBrightness"), (long long)g_fake_bl_level);
}
static void fake_bl_get(void*, unsigned* out) {
    Lock l; ensure();
    if (out) *out = g_fake_bl_level;
    trace_push(intern("display:GetLCDBacklightBrightness"), (long long)g_fake_bl_level);
}

// EVERY slot gets a body, not just the two this fake models.
//
// The first version filled only 11 and 12 and left the rest null — and the very first run
// segfaulted with PC=0x00000000, because ONE DisplayServiceClient is shared by the backlight AND
// the touch-panel switch (main.cpp says so where it builds the client): `touch_set_sleep` calls
// slot 13, SetTouchPanelValidate, on the same object. A partially-filled vtable is a worse fake
// than no fake at all — it turns "this service is unavailable" into a crash in code that was
// correct. So the table is filled with a recording no-op and the modelled slots overwrite it.
static void* g_fake_display_vtbl[32];
static void* g_fake_display_obj[2];

// Accepts and ignores its arguments. The real methods here are all `void(void*, const T*)`, and a
// callee that never reads its arguments is safe to reach with any of those shapes.
static void fake_display_noop(void*, const void*) {}

// Slot 13, recorded since the idle blank began locking after five minutes: the argument is the
// only observable there is of "the touch panel was put to sleep".
static void fake_touch_valid(void*, const bool* valid) {
    int id;
    {
        Lock l; ensure();
        id = intern("display:SetTouchPanelValidate");
        trace_push(id, (long long)(valid && *valid ? 1 : 0));
    }
    cinder_harness_delay(id);
}

static void* fake_display_create(void) {
    for (unsigned i = 0; i < sizeof g_fake_display_vtbl / sizeof *g_fake_display_vtbl; ++i)
        g_fake_display_vtbl[i] = (void*)&fake_display_noop;
    g_fake_display_vtbl[11] = (void*)&fake_bl_set;   // VIDX_SetLCDBacklightBrightness
    g_fake_display_vtbl[12] = (void*)&fake_bl_get;   // VIDX_GetLCDBacklightBrightness
    g_fake_display_vtbl[13] = (void*)&fake_touch_valid;   // VIDX_SetTouchPanelValidate
    g_fake_display_obj[0] = (void*)g_fake_display_vtbl;   // the vptr main.cpp reads
    return (void*)g_fake_display_obj;
}

// Sony's sound-service settings: the DSD mode a scenario gave it, and every setting sent to it.
// It remembers: a mode that is written is the mode read back. "sss_fail_mode" / "sss_fail_se" are
// bit masks of the writes of that setting that fail, changing nothing (1 the first, 2 the second,
// -1 all of them).
static int fake_sss_set(void*, const std::string& kv) {
    Lock l; ensure();
    trace_push(intern(("sound_setting:" + kv).c_str()), 0);
    const bool mode = kv.compare(0, 8, "builtin_") == 0;
    const char* fail = mode ? "sss_fail_mode" : "sss_fail_se";
    for (auto& s : *g_state)
        if (s.first == fail) {
            const bool failed = s.second & 1;
            s.second >>= 1;
            if (failed) return -1;
        }
    const long long v = std::atoi(kv.c_str() + kv.find('=') + 1);
    const std::string key = mode ? "sound_service_dsd_mode" : "sound_service_dsd_se";
    for (auto& s : *g_state)
        if (s.first == key) { s.second = v; return 0; }
    g_state->push_back(std::make_pair(key, v));
    return 0;
}
static int fake_sss_get(void*, const std::string& key, std::string& out) {
    Lock l; ensure();
    out.clear();
    for (const auto& kv : *g_state)
        if (key == "builtin_dsd_process_mode" && kv.first == "sound_service_dsd_mode") out = std::to_string(kv.second);
    return out.empty() ? -1 : 0;
}

// A distinct non-null cookie so dlsym can tell which library it is being asked about.
static int g_display_handle_cookie = 0;

/// Current fake backlight level, for scenarios to assert on.
int cinder_harness_display_backlight(void) { return (int)g_fake_bl_level; }
void cinder_harness_display_backlight_start(int level) { g_fake_bl_level = (unsigned)level; }

// ── the play position, hand-written because its answer is in its out-parameters ──────────────
// The generated stubs return a scripted int and nothing else, which is exactly wrong here:
// `cinder_audio_position(&cur, &tot)` left both at the caller's -1, so `tot > 0` was false and the
// whole end-of-queue half of poll_now_playing — repeat-all, and the transport glyph after a queue
// runs out — could not be reached from any scenario at all.
//
// Deliberately a FIXED pair rather than a clock that advances: the states worth asserting on are
// "parked at the end" and "in the middle", and a scenario that has to wait out a track's real
// length to reach the interesting second is a scenario nobody writes.
static int g_pos_cur_ms = -1;
static int g_pos_tot_ms = -1;
static std::string g_fake_audio_uri;
static std::string g_fake_audio_queue[512];
static int g_fake_audio_queue_count = 0;
static int g_fake_audio_queue_start = 0;
static std::string g_fake_pending_uris[512];
static int g_fake_pending_count = 0;

void cinder_harness_play_position(int cur_ms, int total_ms) {
    Lock l; ensure();
    g_pos_cur_ms = cur_ms;
    g_pos_tot_ms = total_ms;
}

void cinder_harness_play_position_at(long long at_ms, int cur_ms, int total_ms) {
    cinder_harness_state_set_at(at_ms, "shell_audio_cur", cur_ms);
    cinder_harness_state_set_at(at_ms, "shell_audio_tot", total_ms);
}

extern "C" int cinder_audio_position(int* cur_ms, int* total_ms) {
    static int slot_ = -1;
    cinder_harness_record_cached(&slot_, "cinder_audio_position", 0);
    int cur, tot;
    { Lock l; ensure(); cur = g_pos_cur_ms; tot = g_pos_tot_ms; }
    cur = (int)cinder_harness_state_get("shell_audio_cur", cur);
    tot = (int)cinder_harness_state_get("shell_audio_tot", tot);
    if (cur_ms) *cur_ms = cur;
    if (total_ms) *total_ms = tot;
    return cur >= 0 ? 1 : 0;
}

int cinder_harness_audio_queue_count(void) { return g_fake_audio_queue_count; }
int cinder_harness_audio_queue_start(void) { return g_fake_audio_queue_start; }
int cinder_harness_audio_queue_uri(int index, char* out, int cap) {
    if (index < 0 || index >= g_fake_audio_queue_count || !out || cap <= 0) return -1;
    const std::string& uri = g_fake_audio_queue[index];
    if ((int)uri.size() + 1 > cap) return (int)uri.size();
    std::memcpy(out, uri.c_str(), uri.size() + 1);
    return (int)uri.size();
}
void cinder_harness_pending_play_uri_set(int index, const char* uri) {
    if (index < 0 || index >= 512) return;
    Lock l; ensure();
    g_fake_pending_uris[index] = uri ? uri : "";
    if (g_fake_pending_count <= index) g_fake_pending_count = index + 1;
}
#ifndef CINDER_HARNESS_REAL_FFI  // the real cinder-ffi answers these in a REAL_FFI build
extern "C" int cinder_pending_play_uri(int index, char* out, int cap) {
    cinder_harness_record("cinder_pending_play_uri", index);
    if (index < 0 || !out || cap <= 0) return -1;
    std::string uri;
    bool has_explicit_uri = false;
    {
        Lock l; ensure();
        if (index < g_fake_pending_count) {
            uri = g_fake_pending_uris[index];
            has_explicit_uri = true;
        }
    }
    if (has_explicit_uri) {
        if ((int)uri.size() + 1 > cap) return (int)uri.size();
        std::memcpy(out, uri.c_str(), uri.size() + 1);
        return (int)uri.size();
    }
    // Preserve the legacy scripted mock for non-Zappin callers such as book-play tests.
    // Explicit queue fixtures above take precedence when present.
    long long scripted = 0;
    if (!cinder_harness_scripted("cinder_pending_play_uri", &scripted)) return -1;
    if (scripted <= 0 || scripted >= cap) return (int)scripted;
    static const char fallback[] = "track";
    int n = (int)scripted;
    if (n > (int)sizeof(fallback) - 1) n = (int)sizeof(fallback) - 1;
    std::memcpy(out, fallback, (size_t)n);
    out[n] = '\0';
    return n;
}
#endif  // CINDER_HARNESS_REAL_FFI

// ZAPPIN's off-device scenario needs a minimal stateful PlayerService: setting a one-track
// sequence changes the URI that the real shell poll reads back. It is deliberately synchronous
// here; the separate FFI generation/URI checks cover stale callbacks.
extern "C" int cinder_audio_play_tracks(const char* const* uris, int count, int start) {
    cinder_harness_record("cinder_audio_play_tracks", count);
    long long scripted = 0;
    const bool scripted_result = cinder_harness_scripted("cinder_audio_play_tracks", &scripted) != 0;
    if (scripted_result && scripted != 0) return (int)scripted;
    if (!uris || count <= 0 || start < 0 || start >= count || !uris[start]) return -1;
#ifdef CINDER_HARNESS_REAL_FFI
    // Compare at the handoff. The v0.4 UI releases the pending queue on shutdown.
    bool same = count == cinder_pending_play_count() && start == cinder_pending_play_start();
    for (int i = 0; same && i < count; ++i) {
        char want[4096];
        const int n = cinder_pending_play_uri(i, want, sizeof want);
        same = n > 0 && n < (int)sizeof want && uris[i] && !std::strcmp(want, uris[i]);
    }
    if (same) cinder_harness_record("queue_matches_pending", count);
#endif
    Lock l; ensure();
    const bool same_uri = g_fake_audio_uri == uris[start];
    g_fake_audio_uri = uris[start];
    g_fake_audio_queue_count = count > 512 ? 512 : count;
    g_fake_audio_queue_start = start;
    for (int i = 0; i < g_fake_audio_queue_count; ++i) g_fake_audio_queue[i] = uris[i] ? uris[i] : "";
    if (!same_uri) g_pos_cur_ms = 0; // same-URI may report the old offset until async reset arrives
    return scripted_result ? (int)scripted : 0;
}

extern "C" int cinder_audio_edit_sequence(const char* const* uris, int count, int start) {
    cinder_harness_record("cinder_audio_edit_sequence", count);
    long long scripted = 0;
    if (cinder_harness_scripted("cinder_audio_edit_sequence", &scripted))
        return (int)scripted;
    if (!uris || count <= 0 || start < 0 || start >= count || !uris[start]) return -1;
    Lock l; ensure();
    g_fake_audio_uri = uris[start];
    g_fake_audio_queue_count = count > 512 ? 512 : count;
    g_fake_audio_queue_start = start;
    for (int i = 0; i < g_fake_audio_queue_count; ++i) g_fake_audio_queue[i] = uris[i] ? uris[i] : "";
    return 0;
}

// Seek is a void-like command across the Sony boundary: 0 means sent and nonzero means the
// controller refused it. Keep it scriptable so preview seek failure and the existing book failure
// contract can be exercised without changing production code.
extern "C" int cinder_audio_seek_ms(int ms) {
    cinder_harness_record("cinder_audio_seek_ms", ms);
    long long scripted = 0;
    int rc = cinder_harness_scripted("cinder_audio_seek_ms", &scripted) ? (int)scripted : 0;
    if (rc == 0) { Lock l; ensure(); g_pos_cur_ms = ms; }
    return rc;
}

#ifndef CINDER_HARNESS_REAL_FFI  // the real cinder-ffi answers these in a REAL_FFI build
extern "C" int cinder_set_now_playing_uri(const char* uri, float progress, int playing, int battery) {
    (void)uri; (void)playing; (void)battery;
    const long long ppm = progress >= 0.0f && progress <= 1.0f
        ? (long long)(progress * 1000000.0f + 0.5f) : -1000000;
    cinder_harness_record("cinder_set_now_playing_uri", ppm);
    // How long the app lets this take: it may read a slow SD card under a lock.
    const unsigned left = alarm(0);
    alarm(left);
    if (left > 0 && left <= 8) cinder_harness_record("now-playing:under-the-ipc-guard", left);
    long long scripted = 0;
    return cinder_harness_scripted("cinder_set_now_playing_uri", &scripted)
        ? (int)scripted : 0;
}

extern "C" int cinder_zappin_confirm_handoff(const char* uri, float progress, int playing) {
    (void)uri; (void)playing;
    const long long ppm = progress >= 0.0f && progress <= 1.0f
        ? (long long)(progress * 1000000.0f + 0.5f) : -1000000;
    cinder_harness_record("cinder_zappin_confirm_handoff", ppm);
    long long scripted = 0;
    return cinder_harness_scripted("cinder_zappin_confirm_handoff", &scripted)
        ? (int)scripted : 0;
}

extern "C" int cinder_zappin_set_progress(unsigned int elapsed_ms, unsigned int length_ms,
                                            unsigned int current, unsigned int total) {
    (void)current; (void)total;
    cinder_harness_record("cinder_zappin_set_progress", elapsed_ms);
    cinder_harness_record("cinder_zappin_set_progress_length", length_ms);
    long long scripted = 0;
    return cinder_harness_scripted("cinder_zappin_set_progress", &scripted)
        ? (int)scripted : 1;
}
#endif  // CINDER_HARNESS_REAL_FFI

extern "C" int cinder_audio_current_uri(char* buf, int cap) {
    cinder_harness_record("cinder_audio_current_uri", 0);
    const long long override = cinder_harness_state_get("shell_audio_uri_override", 0);
    Lock l; ensure();
    const std::string reported = override == 1 ? "/music/first.flac"
        : override == 2 ? "/music/second.flac" : g_fake_audio_uri;
    if (!buf || cap <= 0 || reported.empty()) return -1;
    const size_t n = reported.size();
    if (n + 1 > (size_t)cap) return (int)n;
    std::memcpy(buf, reported.c_str(), n + 1);
    return (int)n;
}

#ifndef CINDER_HARNESS_REAL_FFI  // the real cinder-ffi answers these in a REAL_FFI build
extern "C" int cinder_zappin_candidate(int index, char* uri, int cap, long long* object_id,
                                        long long* start_ms, long long* length_ms,
                                        long long* duration_ms, int* source) {
    cinder_harness_record("cinder_zappin_candidate", index);
    if (index < 0 || index > 2 || !uri || cap <= 0 || !object_id || !start_ms
        || !length_ms || !duration_ms || !source) return -1;
    const char* name = index == 1 ? "/music/second.flac" : "/music/first.flac";
    const size_t n = std::strlen(name);
    if (n + 1 > (size_t)cap) return -2;
    std::memcpy(uri, name, n + 1);
    *object_id = index == 1 ? 101 : 100;
    *start_ms = index == 1 ? 45000 : 62000;
    long long scripted_length = 4000;
    cinder_harness_scripted("cinder_zappin_candidate_length", &scripted_length);
    *length_ms = scripted_length;
    *duration_ms = 180000;
    *source = index == 0 ? 1 : 2;
    return (int)n;
}
#endif  // CINDER_HARNESS_REAL_FFI

#ifndef CINDER_HARNESS_REAL_FFI  // the real cinder-ffi answers these in a REAL_FFI build
// ── the soundscape setting, hand-written for the same reason: two of its answers are out-params.
// Read from the fake UI's state store, so a scenario sets it with cinder_harness_state_set(_at):
// "ambient_sound" (0 = off), "ambient_alone" and "ambient_music" (gains x1000).
extern "C" int cinder_get_ambient(int* milli_alone, int* milli_music) {
    static int slot_ = -1;
    cinder_harness_record_cached(&slot_, "cinder_get_ambient", 0);
    if (milli_alone) *milli_alone = (int)cinder_harness_state_get("ambient_alone", 0);
    if (milli_music) *milli_music = (int)cinder_harness_state_get("ambient_music", 0);
    return (int)cinder_harness_state_get("ambient_sound", 0);
}
#endif  // CINDER_HARNESS_REAL_FFI

void* dlopen(const char* path, int) {
    Lock l; ensure();
    const std::string p = path ? path : "?";
    trace_push(intern((std::string("dlopen:") + p).c_str()), 0);
    // Only this one is faked; every other Sony .so still returns null so the optional-service
    // paths keep being exercised in their degraded form, which is what they are here to prove.
    if (p == "libDisplayService.so") return (void*)&g_display_handle_cookie;
    if (p == "libNfcService.so" && g_nfc_tap_ms) return (void*)&g_nfc_tap_ms;
    if (p == "libBtPlayerService.so" && g_fake_rx_enabled) return (void*)&g_fake_rx_handle_cookie;
    // Stock's DmpFeature, only for a scenario that asks: the default keeps "anything that fails
    // reads as yes", so every other scenario still sees a player with every feature.
    // (Read g_state directly: cinder_harness_state_get takes the lock this function holds.)
    if (p == "libDmpFeature.so")
        for (const auto& kv : *g_state)
            if ((kv.first == "stock_dmp_feature" && kv.second) || kv.first == "se_jack_dsd") return (void*)&g_fake_dmp_handle_cookie;
    if (p == "libSoundServiceSettingsDmp.so")
        for (const auto& kv : *g_state)
            if (kv.first == "sound_service_dsd_mode") return (void*)&g_fake_sss_handle_cookie;
    return nullptr;   // no Sony .so on a build machine — the optional-service paths degrade
}

void* dlsym(void* h, const char* sym) {
    Lock l; ensure();
    const std::string s = sym ? sym : "?";
    trace_push(intern((std::string("dlsym:") + s).c_str()), 0);
    if (h == (void*)&g_display_handle_cookie &&
        s == "_ZN3pst8services27DisplayServiceClientFactory14CreateInstanceEv") {
        return (void*)&fake_display_create;
    }
    if (h == (void*)&g_nfc_tap_ms && s == "_ZN3pst8services23NfcServiceClientFactory14CreateInstanceEv")
        return (void*)&fake_nfc_create;
    if (h == (void*)&g_fake_rx_handle_cookie &&
        s == "_ZN3pst8services28BtPlayerServiceClientFactory14CreateInstanceEv") {
        return (void*)&fake_rx_create;
    }
    if (h == (void*)&g_fake_dmp_handle_cookie &&
        s == "_ZN3pst10dmpfeature10DmpFeature23IsFeaturedSeHpDsdNativeEv")   // the 3.5 mm jack's native DSD
        for (const auto& kv : *g_state)
            if (kv.first == "se_jack_dsd") return kv.second ? (void*)&fake_dmp_true : (void*)&fake_dmp_false;
    if (h == (void*)&g_fake_dmp_handle_cookie &&
        s == "_ZN3pst10dmpfeature10DmpFeature22IsFeaturedSourceDirectEv") {
        return (void*)&fake_dmp_false;   // stock A50 1.02 (analysis/RE_dmp_feature.md)
    }
    if (h == (void*)&g_fake_sss_handle_cookie) {
        if (s.find("SoundServiceSettings9SetParams") != std::string::npos) return (void*)&fake_sss_set;
        if (s.find("SoundServiceSettings9GetParams") != std::string::npos) return (void*)&fake_sss_get;
    }
    return nullptr;
}

char* dlerror(void) { return const_cast<char*>("harness: no dynamic loading"); }
int   dlclose(void*) { return 0; }

} // extern "C"
