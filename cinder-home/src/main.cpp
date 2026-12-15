// cinder-home — make Cinder a *valid* easel "Home" app so app-manager launches it
// instead of the stock Qt UI, completing the Foreground handshake so the device does
// NOT reboot (see analysis/F_appmgr_home/RE_findings.md for the protocol).
//
// Strategy: don't subclass a fragile vtable — use the non-Qt easel::CuiAppModule and
// hand it std::function callbacks. The module + run() perform the appmgr connect and
// the lifecycle ACKs; our job is to start painting the framebuffer at foreground and
// tick the renderer on the pump.
//
// STATUS (2026-06-24): builds + LOADS + enters the easel lifecycle on the real device
// (first run reached "start ToInitialize"). MUST be built with **libc++ 3.9.0 headers**
// to match the device's libcxx-3.9.0 std::function/string layout — clang-18's libc++18
// std::function is a different size (24B vs newer), so the CuiAppModule ctor (which reads
// std::function internals at fixed offsets) corrupts its sub-objects and hangs in
// OnInitialize. See build.sh + README. This file is instrumented (clog) to trace the
// lifecycle in /contents/cinderhome.log.
#include "easel_abi.hpp"
#include <memory>
#include <cstdio>
#include <cstdint>
#include <cstdlib>
#include <csignal>
#include <cstring>
#include <ucontext.h>
#include <unistd.h>
#include <poll.h>
#include <sys/wait.h>
#include <execinfo.h>
#include <fcntl.h>
#include <sys/prctl.h>
#include <sys/syscall.h>
#include <dirent.h>
#include <ctime>
#include <time.h>   // clock_gettime/CLOCK_MONOTONIC (drag velocity timing)
#include <utime.h>  // utime: the DB snapshot carries the live store's mtime
#include <setjmp.h>
#include <pthread.h>
#include <sys/stat.h>      // stat() — the dev request-file consumer (take_req)
#include <sys/resource.h>  // setpriority() — the library build must not outrank the render thread
#include <sys/statvfs.h>
#include <sys/ioctl.h>
#include <sys/mount.h>   // umount/umount2 (we unmount /contents ourselves before the MSC handoff)
#include <cerrno>
#include <atomic>            // g_db_content: written by the library worker, read by housekeeping
#include <string>            // std::string — Sony's pst::base::string IS libc++ std::string
#include <algorithm>         // std::sort (dev crash reports), std::max
#include <vector>            // ditto for pst::base::vector (GetConnectInformation's MAC out-param)
#include <sys/socket.h>      // the USB-DAC -> LDAC bridge writes PCM to an abstract AF_UNIX socket
#include <sys/un.h>
#include <dlfcn.h>           // libasound is dlopen'd, NOT linked — see the LDAC bridge block
#include <malloc.h>           // mallinfo, for the memory line

// The render core: the Rust Cinder UI, built as a glibc C-ABI staticlib
// (player/cinder-ffi -> libcinder_ffi.a). C ABI, so the renderer stays in Rust while
// this shell stays C++/libc++. See player/cinder-ffi/include/cinder.h.
#include "crash_streak.h"
#include "cinder.h"
#include "cinder_effects.h"
#include "eq_range.h"   // cinder_eq_clamp_gain — the trim below must obey the DSP's own range rule
#include "cinder_tuner.h"
#include "vol_ramp.h"
#include "frame_budget.h"
#include "bt_edge.h"
#include "bt_poll.h"   // how often to ask the radio anything (host-tested)
#include "bt_switch.h" // radio-vs-switch reconcile (host-tested)
#include "bt_vol_watch.h" // volume steps the sink never answers (host-tested)
#include "db_sig.h"   // has the library database moved? (host-tested)
#include "jack_edge.h"
#include "usb_resume_gate.h" // when to run cinder-msc usb-resume (host-tested, #52)
#include "fmrec.h"    // FM recording: the WAV writer both radio readers share (host-tested)
#include "zappin_policy.h"
#include "batt_slew.h" // how far the voltage-derived gauge may move per reading (host-tested)
#include "soundscape.h" // procedural soundscapes (host-tested by tools/soundscape_selftest.cpp)
#include "cinder_analyzer.h"
#include "cinder_power.h"
#include "cinder_storage.h"
#include "cinder_codec.h"
#include "discover.h"
#include "preload_glue.h"
#include "airplay_meta.h"   // the AirPlay sender's song, from shairport-sync's metadata pipe (host-tested)
// The playback-control shim over Sony's PlayerService (cinder-audio/player_shim.cpp).
#include "cinder_audio.h"
#include "player_worker.h"

// ipc_dead_restart_tick ends the process through this. Outside the namespace so the off-device
// harness can record the call instead of dying.
void (*g_ipc_restart_exit)(int) = _exit;
static const int IPC_RESTART_RC = 43;            // the launcher's `43)` in install_cinderhome.sh
// Set while ipc_dead_restart_tick lets Sony's player go on its way out: whatever that call does,
// fault_handler ends the process as the restart it already was, not as a crash.
static volatile sig_atomic_t g_ipc_leaving = 0;

namespace {

// Lifecycle tracer -> /contents/cinderhome.log (the launcher redirects stdout/stderr there).
// Flushed every line so a hang/crash still leaves the last reached step on disk.
// Every log line carries seconds since the app started. Cheap (one clock_gettime), and it is the
// difference between "tap-to-pair feels slow" and "the tag read took 1.9 s and the link 2.4 s" —
// the log had no timestamps at all, so every latency question needed a probe run to answer.
// CLOCK_MONOTONIC deliberately: cinder-clock may step the wall clock underneath us at any time.
void clog_(const char* m) {
    static double t0 = 0;
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    const double now = (double)ts.tv_sec + ts.tv_nsec / 1e9;
    if (t0 == 0) t0 = now;
    std::fprintf(stderr, "[cinder-home] %8.3f %s\n", now - t0, m);
    std::fflush(stderr);
}

// ONE FILE FOR THE SWITCHES. Each of these was an empty file of its own on /contents
// (cinder_no_suspend, cinder_ram_suspend, ...), found only by reading this source. They are now
// also lines in /contents/cinder_advanced.conf — `ram_suspend` or `ram_suspend=on`, `#` comments —
// and deploy/cinder_advanced.conf.example lists them all. The old files still work, so nothing a
// player already has stops meaning what it meant.
//
// Read every time, never cached: several callers poll on purpose so that removing the switch
// takes effect at once, and /contents is unreadable for a stretch of boot, which a cache would
// latch as "off". fopen, not access, as file_exists below: one way of asking.
bool adv_on(const char* key) {
    char path[96];
    std::snprintf(path, sizeof path, "/contents/cinder_%s", key);
    if (FILE* f = std::fopen(path, "r")) { std::fclose(f); return true; }
    FILE* f = std::fopen("/contents/cinder_advanced.conf", "r");
    if (!f) return false;
    const size_t n = std::strlen(key);
    char line[128];
    bool on = false;
    while (std::fgets(line, sizeof line, f)) {
        const char* p = line;
        while (*p == ' ' || *p == '\t') p++;
        if (std::strncmp(p, key, n) != 0) continue;
        p += n;
        while (*p == ' ' || *p == '\t') p++;
        if (*p == '\0' || *p == '\r' || *p == '\n') { on = true; continue; }   // bare key
        if (*p != '=') continue;                                               // a longer key
        p++;
        while (*p == ' ' || *p == '\t') p++;
        on = !std::strncmp(p, "on", 2) || !std::strncmp(p, "1", 1) || !std::strncmp(p, "yes", 3);
    }
    std::fclose(f);
    return on;
}

// The value files folded in the same way: `suspend_s=5`, `cpufloor_khz=1040000`, `mediastore_db=…`
// in cinder_advanced.conf. The last `key=value` line wins; true if there was one. The old files
// (cinder_suspend_s, cinder_cpufloor.conf, cinder_mediastore.conf) still win where they exist.
bool adv_value(const char* key, char* out, size_t out_n) {
    FILE* f = std::fopen("/contents/cinder_advanced.conf", "r");
    if (!f) return false;
    const size_t n = std::strlen(key);
    char line[320];
    bool got = false;
    while (std::fgets(line, sizeof line, f)) {
        const char* p = line;
        while (*p == ' ' || *p == '\t') p++;
        if (std::strncmp(p, key, n) != 0) continue;
        p += n;
        while (*p == ' ' || *p == '\t') p++;
        if (*p != '=') continue;
        p++;
        while (*p == ' ' || *p == '\t') p++;
        size_t len = std::strcspn(p, "#\r\n");
        while (len && (p[len - 1] == ' ' || p[len - 1] == '\t')) len--;
        if (len == 0) continue;   // `key=` alone leaves the default in place
        if (len >= out_n) len = out_n - 1;
        std::memcpy(out, p, len);
        out[len] = 0;
        got = true;
    }
    std::fclose(f);
    return got;
}

// ---- crash + hang diagnostics ----------------------------------------------------------
// The first device runs hang inside the device's CuiAppModule::OnInitialize, which we can't
// instrument from source. This handler captures the EXACT location: on a fatal signal OR a
// watchdog SIGALRM (single-threaded, so SIGALRM interrupts the hung instruction), it logs the
// PC/LR + the executable mappings, so the PC maps to a .so+offset -> the decompiled function.
void dump_maps() {
    FILE* m = std::fopen("/proc/self/maps", "r");
    if (!m) return;
    char line[512];
    std::fprintf(stderr, "--- /proc/self/maps (exec regions) ---\n");
    while (std::fgets(line, sizeof line, m))
        if (std::strstr(line, "r-xp")) std::fprintf(stderr, "%s", line);
    std::fclose(m);
    std::fflush(stderr);
}
// WHO FAULTED, AND WHAT WAS ON ITS STACK (2026-12-12). The Receiver crash of 12-11 was a SIGBUS in
// libc++'s shared_ptr release with a three-frame backtrace that ended at the signal trampoline:
// libc++ has no unwind tables here, so backtrace() cannot walk out of it, and nothing said whether
// the thread was ours or one of Sony's. This adds the thread's name and the top of its stack. Any
// word in the stack that falls inside an executable region of the maps dump below is a return
// address; resolved against the map, those are the frames the unwinder could not walk.
// async-signal-safe: prctl, write, read on a pipe. The stack is copied THROUGH a pipe, because
// write(2) from an unreadable address returns EFAULT where a plain load would fault a second time.
int g_stack_pipe[2] = {-1, -1};
void stack_pipe_init() {
    if (pipe(g_stack_pipe) != 0) { g_stack_pipe[0] = g_stack_pipe[1] = -1; return; }
    for (int i = 0; i < 2; i++) fcntl(g_stack_pipe[i], F_SETFL, fcntl(g_stack_pipe[i], F_GETFL) | O_NONBLOCK);
}
static char* hex_put(char* o, unsigned long v) {
    static const char d[] = "0123456789abcdef";
    for (int sh = 28; sh >= 0; sh -= 4) *o++ = d[(v >> sh) & 15];
    return o;
}
void dump_fault_thread_and_stack(void* uc_) {
    char buf[96] = "[cinder-home] fault thread: ";
    size_t n = std::strlen(buf);
    char name[17] = {0};
    prctl(PR_GET_NAME, (unsigned long)name, 0, 0, 0);
    for (size_t i = 0; name[i] && n < sizeof buf - 24; i++) buf[n++] = name[i];
    const char t[] = " tid=0x";
    for (size_t i = 0; i < sizeof t - 1; i++) buf[n++] = t[i];
    n = (size_t)(hex_put(buf + n, (unsigned long)syscall(SYS_gettid)) - buf);
    buf[n++] = '\n';
    ssize_t w0 = write(2, buf, n); (void)w0;
#if defined(__arm__)
    if (g_stack_pipe[0] < 0) return;
    ucontext_t* uc = static_cast<ucontext_t*>(uc_);
    unsigned w[64];
    ssize_t got = write(g_stack_pipe[1], (const void*)uc->uc_mcontext.arm_sp, sizeof w);
    if (got <= 0) return;
    got = read(g_stack_pipe[0], w, (size_t)got);
    if (got <= 0) return;
    char out[8 + 64 * 9 + 2]; size_t o = 0;
    const char hdr[] = "stack: ";
    for (size_t i = 0; i < sizeof hdr - 1; i++) out[o++] = hdr[i];
    for (ssize_t i = 0; i < got / 4; i++) { o = (size_t)(hex_put(out + o, w[i]) - out); out[o++] = ' '; }
    out[o++] = '\n';
    ssize_t w1 = write(2, out, o); (void)w1;
#else
    (void)uc_;
#endif
}

void log_fault(int sig, void* uc_, siginfo_t* si, const char* tag) {
    unsigned long pc = 0, lr = 0;
#if defined(__arm__)
    ucontext_t* uc = static_cast<ucontext_t*>(uc_);
    pc = uc->uc_mcontext.arm_pc; lr = uc->uc_mcontext.arm_lr;
#else
    (void)uc_;   // only the ARM mcontext has a PC/LR to read; host builds still take the param
#endif
    std::fprintf(stderr, "[cinder-home] *** %s : sig=%d PC=0x%08lx LR=0x%08lx addr=%p ***\n",
                 tag, sig, pc, lr, si ? si->si_addr : (void*)0);
    dump_fault_thread_and_stack(uc_);
    void* bt[24];
    int n = backtrace(bt, 24);
    std::fprintf(stderr, "--- backtrace (%d frames) ---\n", n);
    backtrace_symbols_fd(bt, n, 2 /*stderr*/);
    std::fflush(stderr);
    dump_maps();
    // FORCE IT TO FLASH. The log is on vfat, and fflush only reaches the page cache. A fault is
    // exactly the moment the user is about to hold the power button, and a held-power shutdown
    // discards unsynced pages: on 2026-09-10 the guard recovered a hung seek and put its banner on
    // the glass, the UI then froze, and after the forced restart the log ended at "touch: seek" —
    // the fault record, the recovery and everything after it were gone. fsync is on the POSIX
    // async-signal-safe list.
    fsync(2);
}

// ── crash/hang GUARD ────────────────────────────────────────────────────────────────────
// A crash (SIGSEGV/BUS/…) OR a watchdog timeout (SIGALRM) that happens INSIDE a guarded call
// (run_guarded) is RECOVERED via siglongjmp — the subsystem is skipped and the UI keeps
// running. Outside a guard it's FATAL (_exit → appmgr reboots → the launcher's bad-boot counter
// accumulates → auto-revert to stock). This is what makes a blocking/buggy Sony service unable
// to brick the device: worst case is "UI runs without audio/library", never a hung boot screen.
sigjmp_buf g_guard_jb;
volatile sig_atomic_t g_in_guard = 0;
// The guard's sigsetjmp is thread-specific: siglongjmp is only valid on the thread that set it
// up. Sony libraries (PlayerService/effect/analyzer) run IPC threads of their own, and a fault on
// one of THOSE while the pump thread is inside run_guarded must NOT siglongjmp with the pump's
// jump buffer (cross-thread longjmp = stack corruption / crash-loop). So we record the guard owner
// and only recover when the faulting thread IS the owner; any other thread's fault is fatal (the
// bad-boot counter then reverts — far safer than corrupting the stack).
volatile pthread_t g_guard_owner = 0;
// The thread that owns the WATCHDOG — the render driver, the only one that arms alarm() and the
// only one whose stack means anything when it fires.
//
// WHY THIS EXISTS (2026-09-01, three device reboots): `alarm()` is PROCESS-directed. The kernel
// delivers SIGALRM to any thread that has it unblocked, not to the thread that armed it. The render
// thread unblocks SIGALRM on itself and then runs deferred_up() — which starts the Framework pump,
// connects PlayerService and brings up the presenter — so every thread SONY and cinder-ffi create
// from in there INHERITS an unblocked SIGALRM. There are eight of them, and they spend their lives
// parked in a condition variable.
//
// So when a guarded call timed out, the signal usually landed on one of those instead of on the
// owner: `g_in_guard` was 1, `pthread_self()` was not the owner, and the handler fell through to
// "un-guarded hang" — latch the bad-boot counter and _exit(42). A recoverable 6 s timeout on
// NextTrack became a dead Home app and a boot to stock. It is probabilistic, which is exactly why
// it read as "spamming skip sometimes crashes it": more presses, more timeouts, more dice rolls.
// The backtrace said so every time — pthread_cond_wait <- std::__1::condition_variable::wait, a
// stack with nothing of ours in it at all.
volatile pthread_t g_watchdog_owner = 0;
// The label of a call running under run_watchdog_only() — work that CANNOT be abandoned by a
// siglongjmp (see the three-guard note above run_guarded_ex). A hang there is deliberately fatal,
// so this is the only record of which call it was; fault_handler prints it with write(2).
volatile const char* g_unguarded_what = nullptr;

// Latch the bad-boot counter to MAXBAD so the NEXT boot reverts to stock, then never runs us again
// until a newer binary is installed (the launcher self-heals on that).
//
// WHY THIS EXISTS (2026-07-26, learned the hard way): the counter is cleared once we've painted a
// frame and survived ~8 s. A crash AFTER that point therefore leaves a *cleared* counter — so the
// next boot starts from zero, crashes again, clears again… The counter can never accumulate and
// rung 1 of the escape ladder is silently dead. That is exactly what happened with the per-frame
// canvas OOM: it aborted seconds after "healthy: bad-boot counter cleared", and the device
// logo-looped with no automatic way out (only the cable-at-boot escape saved it).
//
// Absence of health is not evidence of a crash. So the crash records itself.
// async-signal-safe only: open/write/close/fsync are all on the POSIX AS-safe list.
void latch_bad_boot_counter() {
    int fd = open("/data/cinder/bootcount", O_WRONLY | O_CREAT | O_TRUNC, 0644);
    if (fd < 0) return;                       // no /data → nothing we can do from a signal handler
    ssize_t w = write(fd, "4", 1); (void)w;   // MAXBAD in deploy/install_cinderhome.sh
    fsync(fd);                                // must survive the reboot we're about to take
    close(fd);
}

// THE CRASH STREAK (2026-12-12): see crash_streak.h. latch_bad_boot_counter() above used to run on
// EVERY fatal exit, so one crash after hours of healthy running put the player on stock for good.
// Now a crash is counted (/data/cinder/crash_streak); the first leaves the bad-boot counter alone —
// it reads 0, the boot having proven itself — so the reboot after the crash runs Cinder, and with
// it whatever Sony state the crash poisoned. A second inside ten healthy minutes latches. A heap
// abort latches at once. clear_crash_streak_maybe() below ends the streak.
static const char* const CRASH_STREAK = "/data/cinder/crash_streak";
void record_crash(bool latch_now) {
    if (crash_streak_latches(crash_streak_record(CRASH_STREAK), latch_now)) latch_bad_boot_counter();
}

void fault_handler(int sig, siginfo_t* si, void* uc_) {
    if (g_ipc_leaving) {
        static const char m[] = "[cinder-home] guard: Sony's player did not let go in time\n";
        ssize_t w = write(2, m, sizeof m - 1); (void)w;
        fsync(2);
        _exit(IPC_RESTART_RC);
    }
    // SIGABRT is NEVER recoverable — not even inside a guard. glibc raises it when it detects
    // heap corruption *inside malloc with the arena lock held*; a siglongjmp "recovery" leaves
    // that lock held forever, so the next allocation anywhere (including this handler's own
    // fprintf/backtrace) deadlocks silently and even the watchdog can't fire (observed on device
    // 2026-07-02: recovered EQ-apply abort → wedged in the next guarded call, log went dark).
    // So: async-signal-safe write() only (stderr is the log file), then die → reboot → counter.
    if (sig == SIGABRT) {
        static const char m[] = "[cinder-home] *** FATAL SIGABRT (heap corruption / library abort)"
                                " — no recovery possible, latching bad-boot + exiting ***\n";
        ssize_t w = write(2, m, sizeof m - 1); (void)w;
        fsync(2);                   // the only record of this abort — see log_fault
        record_crash(true);         // a corrupt heap is latched at once, not counted
        _exit(42);
    }
    // A WATCHDOG THAT WENT TO THE WRONG THREAD IS NOT A FAULT — it is a misdelivery, and the only
    // correct response is to hand it to the thread that armed it. pthread_kill is on the POSIX
    // async-signal-safe list. The owner then runs everything below on its own stack, where
    // g_in_guard and g_guard_owner mean what they say: a guarded call recovers via siglongjmp, and
    // a genuine un-guarded hang is reported with the stack of the thread that is actually stuck.
    // Only SIGALRM is forwarded. SEGV/BUS/ILL/FPE are thread-specific — the faulting thread IS the
    // evidence, and moving one somewhere else would report a healthy stack for a real crash.
    if (sig == SIGALRM && g_watchdog_owner
        && !pthread_equal(pthread_self(), (pthread_t)g_watchdog_owner)) {
        pthread_kill((pthread_t)g_watchdog_owner, SIGALRM);
        return;
    }
    // The player's thread stays where it faulted; the frame loop ends Sony calls (worker::stuck).
    if (worker::parked()) {
        log_fault(sig, uc_, si, "PLAYER THREAD FAULTED — parked, UI continues");
        for (;;) pause();
    }
    if (g_in_guard && pthread_equal(pthread_self(), (pthread_t)g_guard_owner)) {
        log_fault(sig, uc_, si, "GUARDED CALL FAULTED — skipping that subsystem, UI continues");
        g_in_guard = 0;
        alarm(0);
        siglongjmp(g_guard_jb, 1);   // unwind back to run_guarded (same thread that set it up)
    }
    // NAME THE CALL, when we know it. run_watchdog_only() is used for work whose abandonment
    // would leak something that outlives the call — a held Rust mutex, a forked child, altered
    // signal dispositions — so a hang there is deliberately fatal rather than recovered. That
    // makes this line the only record of WHICH call overran. write(2) because we may be here with
    // the heap lock held; the fprintf in log_fault below is the pre-existing risk, not a new one.
    if (sig == SIGALRM && g_unguarded_what) {
        static const char pre[] = "[cinder-home] *** WATCHDOG: un-abandonable call overran: ";
        ssize_t w1 = write(2, pre, sizeof pre - 1); (void)w1;
        const char* lbl = (const char*)g_unguarded_what;
        size_t ln = 0; while (ln < 200 && lbl[ln]) ++ln;
        ssize_t w2 = write(2, lbl, ln); (void)w2;
        ssize_t w3 = write(2, " ***\n", 5); (void)w3;
    }
    log_fault(sig, uc_, si,
              sig == SIGALRM ? "WATCHDOG (un-guarded hang)" : "FATAL SIGNAL");
    // If we already declared ourselves healthy the bad-boot counter reads 0, so only the crash can
    // record itself — as a streak, so that one crash is survived and a loop is not (see above).
    record_crash(false);
    _exit(42);  // die fast -> appmgr reboots; a second crash inside ten minutes reverts to stock
}

void install_diagnostics() {
    struct sigaction sa; std::memset(&sa, 0, sizeof sa);
    sa.sa_sigaction = fault_handler; sa.sa_flags = SA_SIGINFO | SA_NODEFER;
    sigemptyset(&sa.sa_mask);
    for (int s : {SIGSEGV, SIGBUS, SIGABRT, SIGILL, SIGFPE, SIGALRM}) sigaction(s, &sa, nullptr);
    // SIGPIPE MUST NOT BE ABLE TO KILL THE HOME APP. Its default disposition is termination, and it
    // fires on any write to a socket or pipe whose peer has gone — an entirely routine event for the
    // LDAC transmitter socket and for every popen'd helper. Measured 2026-08-11: the first session
    // that actually carried audio to the transmitter ended with rc=141 (128 + SIGPIPE) the moment
    // the service closed its end, and because appmgr does not respawn the launcher, the device was
    // left with NO Home app. Individual sites still use MSG_NOSIGNAL where they can; this is the
    // backstop, and it is the correct disposition for any long-lived process that writes to fds it
    // does not own.
    signal(SIGPIPE, SIG_IGN);
    // Pre-warm backtrace(): its first call mallocs (libgcc unwinder init). Doing it here means a
    // later in-handler backtrace after a *hang* (SIGALRM) doesn't allocate at a moment the heap
    // lock might be held by the interrupted thread.
    void* warm[4]; backtrace(warm, 4);
    stack_pipe_init();
    alarm(20);  // construction watchdog: if we never paint, _exit before appmgr's own timeout
}

// Run `fn` under the crash+hang guard with a `timeout`-second watchdog. Returns 0 on success,
// -1 if it crashed or hung (in which case it was skipped and the process is still alive).
// Saves/restores any OUTER alarm so it composes when called inside the per-frame watchdog
// (e.g. carry_out -> EQ apply, which runs inside input_pump's alarm()).
//
// Logging: each label is traced the FIRST time only (the boot sequence stays readable in
// cinderhome.log), plus every RECOVERY. Per-tick calls ("pump: poll now-playing" ran once a
// second) no longer flood the log. Labels are string literals → identity compare is enough.
// ── AFTER A RECOVERY, THE CLIENT IS NOT SAFE TO CALL AGAIN ───────────────────────────────────
//
// siglongjmp out of a Sony IPC does not undo the IPC. It abandons the call wherever it was — very
// often part-way through building the std::string / std::vector the client marshals arguments
// through — and leaves that object half-constructed inside a library that has no idea anything
// happened. The next call in reuses it.
//
// MEASURED 2026-09-01, and it is the whole of the "spamming skip still crashes it" report once the
// stray-SIGALRM misdelivery above was fixed. The log reads exactly like the mechanism:
//     33.709  GUARD RECOVERED: carry_out: play/pause      <- timed out, unwound
//     33.710  bt-vol / bt-enh / EQ / sound / BT status     <- Sony calls, straight after
//     33.933  *** FATAL SIGNAL : sig=7 PC=0xb6a6de22 addr=0x9 ***
// SIGBUS on a near-null address, and the PC resolves into /lib/libc++.so.1.0 — a container
// dereferencing its own broken innards, not our code at all. The file already knew this shape:
// see the SIGABRT note in fault_handler, "recovered EQ-apply abort -> wedged in the next guarded
// call" (2026-07-02). The lesson was written down for aborts and never applied to timeouts.
//
// So a recovery POISONS Sony IPC for a cool-down. Every guarded call is refused for that window —
// one chokepoint, so it covers transport, Bluetooth, EQ, the lot, without auditing each site. What
// the user loses is a couple of seconds of a service that had just stopped answering anyway; what
// they keep is the Home app. The window is deliberately longer than the round trip it protects
// (~400 ms measured, 700 ms for a bracketed seek) so the in-flight call has drained before anything
// new is marshalled through the same client.
// PERMANENT, not a cool-down. The first attempt gave it five seconds, on the idea that letting the
// in-flight call drain would be enough. It is not, and the device said so plainly:
//     115.806  GUARD RECOVERED: carry_out: play/pause — poisoned for 5000ms
//     120.818  guard: cool-down over — Sony IPC is live again
//     120.852  bt-reconnect: RequestConnection ...          <- first calls back in
//              *** FATAL SIGNAL : sig=11 PC=0xb6af3e3c addr=0x8 ***   (PC in libc++.so.1.0)
// A half-built std::string does not repair itself by being left alone. Time was never the variable:
// the object is broken, and the only safe number of further calls through it is zero.
//
// So a recovery ends Sony IPC for the life of the process. What survives is the UI — the panel, the
// buttons, the library, the screen-off timer, the power menu — and what is lost is audio and
// Bluetooth until the app is restarted. That is a bad outcome. It is a much better one than the
// alternative this replaces, which was a SIGSEGV, `_exit(42)`, the bad-boot counter latching to
// MAXBAD, and the user's next boot landing on stock with the escape ladder spent.
static bool g_ipc_dead = false;
long long now_ms();                  // defined with the touch state, far below
volatile int g_ipc_poisoned = 0;     // transport_tick drops its backlog on this

// ── THREE GUARDS, BECAUSE THERE ARE THREE KINDS OF CALL ──────────────────────────────────────
//
// Everything above is written about Sony IPC, and all of it is right about Sony IPC. But the same
// `run_guarded` had been reached for whenever a call might be slow, and four of its call sites are
// not Sony IPC at all: two `system()` shell-outs, a `statvfs`, and `cinder_db_open`. Wrapping those
// in the IPC guard was wrong in both directions at once:
//
//   * OUTWARDS — a slow mount set `g_ipc_dead`, so a filesystem operation cost the user audio and
//     Bluetooth for the rest of the boot. Nothing about a `system()` overrunning says anything
//     about the state of a Sony client.
//   * INWARDS — once `g_ipc_dead` was set by anything at all, `run_guarded` refused *everything*,
//     including the `/contents` reclaim. So one recovered transport timeout meant a cable plugged
//     in later left the library missing, the art grey and the scrobbler writing to an unlinked
//     inode, with no way back but a reboot. The user-visible shape of that is "I plugged it into
//     my PC and all my music vanished", reached from a timeout the guard had HANDLED.
//
// And a third problem underneath both: **a siglongjmp does not run destructors.** That is survivable
// for a Sony client because we then refuse to touch it again. It is not survivable for
// `cinder_db_open`, which holds `cell().lock().unwrap()` — a std::sync::Mutex — across the SQLite
// open, the library build, the playlist store and the likes import. Unwinding past that MutexGuard
// leaves the mutex locked with no owner, for the life of the process; the next frame calls into
// cinder-ffi, blocks forever, and the frame watchdog eventually kills us anyway — two watchdog
// cycles later, with `g_ipc_dead` set as a red herring and the wrong thread's stack in the log.
//
// So the question a call site must answer is not "might this be slow" but:
//
//   **if this call is abandoned mid-flight, what does it leave behind?**
//
//   GUARD_IPC    A half-built container inside a closed Sony client. Recoverable exactly once, by
//                never calling in again — that is `g_ipc_dead`, and it is what the note above
//                describes. `run_guarded()`, the default, 125 call sites.
//   GUARD_LOCAL  Nothing. A pure read that owns no lock, no child and no global state, so it can be
//                dropped where it stands and the process carries on unharmed. `run_guarded_local()`.
//   GUARD_FATAL  Something that outlives the call and cannot be repaired — a held Rust mutex, an
//                unreaped forked child, the SIGINT/SIGQUIT dispositions `system()` swaps out and
//                restores on return. There is no safe unwind, so we do not attempt one:
//                `run_watchdog_only()` arms the watchdog and lets a genuine hang fall through
//                fault_handler's un-guarded path — log, latch the bad-boot counter, `_exit(42)`,
//                escape ladder. That is a worse outcome than a skipped subsystem and a better one
//                than a silent freeze, and it is the outcome the ladder was built to absorb.
//
// The rule this is an instance of is one the project already writes down about the escape ladder —
// *an escape must depend on less than what it rescues* — applied one level down:
// **a guard must not be able to break more than the call it is guarding.**
//
// NOTE ON THE RETRY PATHS. Making the DB open fatal-on-hang does not cost the graceful degradation
// at its call site, because that path is fed by the RETURN CODE, not by the timeout: a missing
// /contents makes `cinder_db_open` return non-zero promptly and the caller backs off and retries,
// exactly as before. The watchdog is only reached by a genuine hang, which the retry loop could
// never have helped with anyway.
enum GuardKind {
    GUARD_IPC = 0,   // Sony IPC — a recovery ends Sony IPC for the boot
    GUARD_LOCAL,     // owns nothing that outlives the call — recover and carry on
    GUARD_FATAL,     // owns something a longjmp would leak — never unwound
};

static int run_guarded_ex(const char* what, unsigned timeout, void (*fn)(), GuardKind kind);

// The three names the call sites use. `run_guarded` keeps its meaning and its 125 callers.
int run_guarded(const char* what, unsigned timeout, void (*fn)()) {
    return run_guarded_ex(what, timeout, fn, GUARD_IPC);
}
// Local work that can be abandoned where it stands.
static int run_guarded_local(const char* what, unsigned timeout, void (*fn)()) {
    return run_guarded_ex(what, timeout, fn, GUARD_LOCAL);
}
// Local work that CANNOT. Returns fn()'s completion only; a hang does not return at all.
static int run_watchdog_only(const char* what, unsigned timeout, void (*fn)()) {
    return run_guarded_ex(what, timeout, fn, GUARD_FATAL);
}

static void ipc_died(const char* what) {
    // A call was abandoned mid-flight, so something of the client's is half-built. There is no
    // repair and no waiting it out — see g_ipc_dead. Everything Sony is off from here.
    g_ipc_dead = true;
    g_ipc_poisoned = 1;
    // SAY IT ON THE GLASS. Everything below this point writes to a log file the user cannot read
    // from the device, and the condition it describes — no playback, no Bluetooth volume, no idle
    // screen-off, until a restart — is otherwise indistinguishable from "the player just stopped
    // obeying me". Reported 2026-09-02 as exactly that, and it cost an evening.
    //
    // Safe HERE specifically because the setter takes no lock: we have just returned via
    // siglongjmp from a faulted Sony call, so anything that blocked on a mutex could be waiting on
    // one the abandoned call still holds. See cinder_set_ipc_dead's contract in cinder.h.
    cinder_set_ipc_dead(1);
    // 320, not 192: the format string alone is 209 bytes, so a 192-byte buffer truncated every
    // one of these mid-sentence — and this is the single most important line the fault path
    // prints. -Wformat-truncation catches it; keep the buffer ahead of the text.
    char m[320];
    std::snprintf(m, sizeof m,
                  "GUARD RECOVERED: %s — Sony IPC is now DEAD for this boot. The client was left "
                  "mid-call and calling back into it is what faults (SIGSEGV/SIGBUS in libc++). "
                  "UI continues; audio and Bluetooth need a restart.", what);
    clog_(m);
    fsync(2);   // the most important line this path prints — see log_fault
}

static int run_guarded_ex(const char* what, unsigned timeout, void (*fn)(), GuardKind kind) {
    // ONLY Sony IPC is refused after a Sony IPC death. A local mount or a statvfs has nothing to do
    // with the state of a Sony client, and refusing them here is what left /contents unmountable.
    if (kind == GUARD_IPC && g_ipc_dead) {
        // Throttled at the PRINT, not the caller: this is reached from the frame loop, so an
        // unthrottled line here is a flash write per frame for the rest of the boot.
        static long long last_said = 0;
        const long long n = now_ms();
        if (n - last_said > 10000) {
            last_said = n;
            char m[176];
            std::snprintf(m, sizeof m,
                          "guard: Sony IPC is DEAD for this boot after an unwound call — skipping "
                          "'%s' (and everything else). UI stays up; restart to get audio back.",
                          what);
            clog_(m);
        }
        return -1;
    }
    static const char* seen[64];
    static int nseen = 0;
    bool first = true;
    for (int i = 0; i < nseen; ++i)
        if (seen[i] == what) { first = false; break; }
    if (first) {
        if (nseen < (int)(sizeof seen / sizeof *seen)) seen[nseen++] = what;
        clog_(what);
    }
    unsigned prev = alarm(0);     // pause + capture the outer watchdog's remaining time

    // ── GUARD_FATAL: watchdog, no unwind ──────────────────────────────────────────────────────
    // No sigsetjmp and no g_in_guard, deliberately. If this call hangs, fault_handler finds
    // g_in_guard == 0, takes its un-guarded-hang path, names the call from g_unguarded_what,
    // latches the bad-boot counter and _exit(42)s into the escape ladder. Attempting to unwind
    // here is what would leave a Rust mutex locked with no owner or a forked child unreaped.
    if (kind == GUARD_FATAL) {
        g_unguarded_what = what;
        alarm(timeout);
        fn();
        alarm(0);
        g_unguarded_what = nullptr;
        if (prev) alarm(prev);
        return 0;
    }

    g_guard_owner = pthread_self();  // only THIS thread may siglongjmp back to the buffer below
    g_in_guard = 1;
    if (sigsetjmp(g_guard_jb, 1) == 0) {
        alarm(timeout);
        fn();
        alarm(0);
        g_in_guard = 0;
        if (prev) alarm(prev);    // resume the outer watchdog
        return 0;
    }
    // returned here via siglongjmp from fault_handler — always name the recovered call (the
    // fault dump itself can't know the label)
    g_in_guard = 0;
    alarm(0);
    if (prev) alarm(prev);

    // ── GUARD_LOCAL: recovered, and that is the end of it ─────────────────────────────────────
    // The call owned nothing that outlives it, so there is nothing to poison and nothing to
    // refuse afterwards. Say what was dropped and carry on.
    if (kind == GUARD_LOCAL) {
        char lm[256];
        std::snprintf(lm, sizeof lm,
                      "GUARD RECOVERED (local): %s — abandoned; it owns no state that outlives the "
                      "call, so Sony IPC is untouched and this is retried on its normal schedule.",
                      what);
        clog_(lm);
        return -1;
    }

    ipc_died(what);
    return -1;
}

bool g_bt_on_restored = false;      // did the settings file actually carry a bt_on? (default is ON)
bool g_bt_restore_pending = false;  // deferred_up asked for the radio; the frame loop does it
bool g_settings_loaded = false; // did cinder_settings_load find a saved file? (→ re-apply EQ/sound)
bool g_volume_restored = false; // did it restore a persisted volume level? (→ push to hw, not seed)
void set_backlight(int night); // night=minimal/day=normal; boot forces day, toggle matches theme
void recompute_day_level();   // map the UI's 0..5 brightness onto the node's day level (no write)
void brightness_wake_on_input(); // end a level-0 backlight blank — Hold switch or Power only
// Sony's DisplayService owns the real backlight level; defined with the touch-panel switch, which
// shares its client. set_backlight (above them) needs all three.
static bool display_backlight(unsigned level);
static void display_backlight_remember();
extern unsigned g_disp_bl_saved;

// DisplayService backlight level for the night theme. The service reported 2 as its normal level,
// and 0 is fully off — so 1 is the only step between "normal" and "dark", and it is the one the
// sysfs node cannot reach. Kept as a named constant rather than a literal because the service's
// full scale is not known: if a later unit turns out to have more headroom, this is the one place
// that changes.
static const unsigned DISPLAY_BL_NIGHT = 1u;

/// …and the DAY level, for when the service's own pre-Cinder level could not be read.
///
/// The day path used to restore `g_disp_bl_saved` and NOTHING ELSE — so when the read that fills it
/// never succeeded, the restore was skipped entirely. The idle blank still set the service to 0 on
/// the way down, and nothing ever put it back: the panel came back on the node's level alone, which
/// is dimmer, and stayed that way for the rest of the session. Reported as "the screen is not at
/// max brightness" and "it gets dimmer after a screen off and on again"; the log showed a single
/// `SetLCDBacklightBrightness(0)` for a whole session and no restore after it.
///
/// 2 is the level the service was measured sitting at for normal use (see DISPLAY_BL_NIGHT). It is
/// a fallback, not a preference: a successful read still wins, because the point is to put back
/// what was there rather than to impose a number.
static const unsigned DISPLAY_BL_DAY = 2u;
extern bool g_screen_on;      // panel lit? (defined with the screen state, below)
extern long long g_last_input_ms;  // idle-screen-off clock; seeded by render_up, defined with the input state
long long now_ms();           // CLOCK_MONOTONIC ms (defined with the touch state, below)
bool g_render_ready = false;   // framebuffer/renderer open? (pump must not tick before this)
easel::CuiAppModule* g_cui = nullptr;   // the UI module — used to drive the pump (OnPumpTrigger)
easel::ApplicationBase* g_app = nullptr; // the app — for StopBootAnimation() (stop the boot-anim overlay)
volatile bool g_pump_ticker_run = false; // is the pump-driver ticker thread active?
pthread_t g_pump_ticker = 0;   // the ticker thread handle (joined at finalize)
bool g_deferred_done = false;  // slow/blocking init (DB + PlayerService) finished?
// Has Sony's framework reached onForeground? The renderer comes up earlier, at onPostInitialize
// (0.75-2.6 s sooner), but every Sony service call waits for this: deferred_up does not run, and
// the boot is not marked good, until the framework is up.
volatile bool g_foreground = false;
pthread_mutex_t g_render_up_mu = PTHREAD_MUTEX_INITIALIZER;   // render_up runs from two threads
// Bring-up finished, OR it has been retrying long enough that it is stalled rather than in
// progress. The frame loop treats the two the same: stop deferring the rest of the loop. See the
// long note at the deferred-init block in render_driver for what happened when it did not.
bool g_bringup_settled = false;
// How long bring-up may keep the rest of the frame loop waiting. A healthy boot clears deferred_up
// in about a second, so this is an order of magnitude of headroom before anything changes; past it,
// the DB or PlayerService is not coming back on its own and the device still has to sleep its
// panel, answer its buttons and run its power-off timer.
const long DEFERRED_GRACE_MS = 10000;
bool g_db_ready = false;       // library DB opened successfully this boot
bool g_audio_ready = false;    // PlayerService connection succeeded this boot
bool g_audio_pump_started = false;
bool g_resume_ready = false;   // resume/scrobble state restored after the DB became available
long long g_deferred_retry_ms = 0;  // pace retries after a transient service/storage failure
int g_deferred_rc = -1;        // result slot for non-capturing guarded init callbacks
// OPT-IN async library build (see the note in deferred_up). `g_lib_pending` is the LAST thing the
// worker writes, after g_deferred_rc, so a reader that sees it clear sees a valid rc.
volatile bool g_lib_pending = false;
bool g_lib_thread_started = false;
long long g_lib_started_ms = 0;
bool g_lib_tried = false;   // the first background build has reported: a retry no longer holds the loop
long long g_healthy_since = 0;      // when deferred init completed, CLOCK_MONOTONIC ms (see now_ms)
bool g_counter_reset = false;  // have we cleared the launcher bad-boot counter this boot?
// When the FIRST frame hit the panel (the bad-boot health signal), in CLOCK_MONOTONIC ms.
// MONOTONIC, NOT time(): the health check is "still alive 8 s later", and a wall-clock difference
// is not a duration. The clock can step backwards under us — cinder-clock setting the date, or the
// 32-bit time_t wrap in January 2038 sending it to 1901 — and then `now - first_paint` never
// reaches 8, the bad-boot counter is never cleared, and two such boots latch the device into stock.
long long g_first_paint_at = 0;
int g_screenshot_sync = 0;     // countdown: sync /contents a few ticks after a screenshot is taken

// ── watchdog summary ────────────────────────────────────────────────────────────────────
// SIGALRM (alarm) + fault_handler give two layers: (1) `run_guarded` wraps the blocking Sony-IPC
// calls (DB load, PlayerService connect, now-playing poll) and RECOVERS via siglongjmp (skip that
// subsystem, keep the UI alive); (2) a per-frame `alarm(8)` around render/input + the construction
// `alarm(20)` are FATAL on timeout (_exit → appmgr reboots → the launcher's bad-boot counter
// accumulates → auto-revert to stock). Together: a blocking/buggy Sony service can't hang the boot
// (the 2026-06-26 wbrt incident), and a hang/crash in our own code reverts instead of soft-bricking.

// ── render driver (Option-B pivot, 2026-07-01) ──────────────────────────────────────────────
// The non-Qt CuiAppModule's OnForeground blocks in Sony's event/JobQueue framework: its second
// sub-module vtable call ([this+0x60]->+0x18) waits on the CuiAppModule condition_variable for a
// flag that Sony's pst::core::JobQueue / event-muxer would drive — infrastructure that libeaselqt
// runs for the *Qt* app but which we don't (CuiAppModule has NO other user on the device, so it's
// unproven standalone). Driving OnPumpTrigger did NOT help (different wait). But render_up already
// opened the framebuffer, so we DRIVE OUR OWN render loop here instead of relying on easel's pump.
// This paints the panel from a thread we control, independent of the (blocked) easel main thread.
// SAFETY: the launcher's per-boot bad-boot counter (cleared only when we mark healthy) still
// auto-reverts to stock after 2 boots even if we disarm the in-process watchdog below.
void start_pump_ticker();   // full worker defined just before main(), after the frame helpers

// ── boot animation / display handover (2026-07-02, disasm of xbin/icx_bootanimation) ──────
// The REAL mechanism, superseding all earlier "kill timing" theories: mtkfb does NOT scan the
// framebuffer continuously — pixels only reach the panel when a process issues
// FBIOPUT_VSCREENINFO with activate|=FB_ACTIVATE_FORCE (the anim's per-frame flip, disasm
// @0x1fae). The anim has NO signal handlers (no signal/sigaction imports) — SIGTERM kills it
// dead at any moment, and whatever frame was pushed last stays latched on the glass until
// somebody else flips. Historically the anim was the ONLY flipper, so every kill timing was a
// coin flip on whose pixels were on-glass ("hit and miss" frozen boot image), and our UI only
// ever appeared when ITS flips happened to push OUR memory. Since cinder-ffi's blit now ends
// with the same trigger ioctl, our first painted frame after its death always takes the panel —
// kill at first paint, no timing sensitivity. Forced repaints (cinder_force_dirty) still cover
// external scribbles into the fb pages themselves.

// FAST foreground bring-up: open the framebuffer ONLY, so we can paint immediately and the
// appmgr Foreground handshake completes promptly. No DB, no IPC here (those can be slow/block).
bool gadget_in_dac_mode();   // defined with the USB-DAC block below
static void llusbdac_publish();   // ditto
static int bt_status();      // defined with the Bluetooth block below
static bool bt_radio_up(int st);
static void apply_pump_interval();  // defined with poll_now_playing — audio-pump rate for the current state
void refresh_bt_route();     // ditto — points the volume rocker at whichever output is live
static void bt_reconnect_rearm();  // ditto — "the user wants a link"; clears the auto-reconnect latch
extern long long g_bt_toggle_at;  // defined with refresh_bt_route — when the user last worked the switch
// The radio's own reconnect machinery — arm the service-side retry thread, and make the player
// connectable so a headphone's power-on page is accepted. Defined next to bt_reconnect_tick.
static void bt_service_retry(bool on, bool force);
static void bt_connect_wait(bool on);
// BT Receiver mode is running (the Walkman as an A2DP sink). Declared this early because the
// headphone reconnect ladder must stand aside while it is: paging headphones from a radio that is
// being a speaker for a phone is two roles fighting over one link. See apply_receiver.
static bool g_rx_active = false;
extern bool g_bt_radio_seen_up;  // ditto — last GetBtStatus said the radio was up (poll back-off)
void apply_bt_codec();       // ditto — pushes the codec choice to the radio (not just the conf file)
// Soundscapes. Declared this early because the transport (set_transport, play_pending_sequence),
// the LDAC/FM bridges and the receiver all have to make the soundscape's own player let go of the
// output before they take it; the block itself sits just above carry_out.
void ambient_yield_for_music();
// What the soundscape should be, published for the threads that play it (written by ambient_tick
// on the render thread, read once per buffer by the players and the LDAC pump).
static volatile sig_atomic_t g_amb_want_sound = 0;   // soundscape.h SS_*, 0 = off
static volatile sig_atomic_t g_amb_milli_alone = 0;  // gain x1000 with nothing else playing
static volatile sig_atomic_t g_amb_milli_music = 0;  // gain x1000 over music or a bridged stream
static void bt_apply_enhanced_mode(const char* why); // ditto — Sony's "Use Enhanced Mode" (absolute volume)
static void refresh_bt_connected();  // ditto — names the linked device for the Bluetooth screen
static void bt_link_gone_by_switch(); // ditto — the user switched the radio off: the link is gone now

// ASK WHO IS CONNECTED, NOW. The peer read below is throttled to 30 s while a device is named and the
// listener is up, on the theory that the listener reports every change — but the listener's event
// only re-ran THIS function, and the throttle then skipped the very read the event was about.
// Measured 2026-09-16: Disconnect tapped at 230.8 s, the radio's disconnect notice at 231.5 s, and the
// screen still said connected until a second tap at 238.7 s; a real drop at 251.2 s reached the
// route at 281.2 s, exactly one steady interval later. An event sets this; the next route read
// honours it.
static bool g_bt_peer_read_now = false;
// …and after the user hangs up, keep asking every half second until the peer is gone (or 10 s pass):
// RequestDisconnection returns before the link is down, so the read it triggers still names the
// device, and a disconnect notice is not guaranteed to follow.
static long long g_bt_peer_fast_until = 0;
#define BT_PEER_FAST_EVERY_MS 500
#define BT_PEER_FAST_FOR_MS   10000
void refresh_bt_paired();    // ditto — reads the radio's pairing table for the Devices screen
void apply_bt_scan();        // ditto — starts/stops discovery (SetSearchMode + the listener)
static bool bt_listener_register();  // ditto — the BtCommonService notification listener
bool bt_listener_is_on();            // ditto — did AddListener actually take?
void apply_bt_prompt_reply(bool accept); // ditto — answers a numeric-comparison / SSP prompt
void apply_bt_pair_device(); // ditto — pairs with a device the scan turned up

void render_up_locked();
void render_up() {
    pthread_mutex_lock(&g_render_up_mu);
    render_up_locked();
    pthread_mutex_unlock(&g_render_up_mu);
}

void render_up_locked() {
    if (g_render_ready) return;
    clog_("render_up: cinder_render_init");
    if (cinder_render_init() != 0) { clog_("render_up: render init FAILED"); return; }
    clog_("render_up: renderer open");
    g_render_ready = true;
    // Restore persisted UI preferences (theme/visualiser/EQ/sound) so the first paint reflects them.
    // Pure file read (no Sony service) — safe on the boot path; a missing file just leaves defaults.
    // If a file was loaded, deferred_up re-applies the saved EQ/sound to the DSP once audio is up.
    int sl = cinder_settings_load("/contents/cinder_settings.conf");
    g_settings_loaded = (sl & 1) != 0;
    mono_flag_apply();   // tmpfs: SoundServiceFw's mono library reads it from its first buffer
    long_ring_flag_apply();
    g_volume_restored = (sl & 2) != 0;
    g_bt_on_restored  = (sl & 4) != 0;
    // Reconcile the USB-DAC toggle with the gadget's ACTUAL mode. The toggle is our intent; the
    // property is the fact, and they diverge whenever USB mode is changed outside Cinder. Without
    // this, Settings can report MASS STORAGE while the hardware sits in `uac`, and the only way out
    // is to toggle all the way through DAC and back — measured 2026-07-29, and it stranded the
    // device with no USB. Pure property read, no Sony service, safe on the boot path.
    cinder_set_usb_dac(gadget_in_dac_mode() ? 1 : 0);
    llusbdac_publish();
    clog_("render_up: settings loaded");
    // Boot ALWAYS at DAY backlight, even if night theme is persisted — the night dim is NOT resumed
    // across boots. Otherwise a daytime boot into persisted night could come up at ~3% backlight and
    // you couldn't see the screen to turn it back up. The night dim is a deliberate per-session action
    // (toggle Theme→night). Pure sysfs write (no Sony service); no-op if no backlight node found.
    // Persisted brightness applies at boot; the theme does NOT (always day — see above). Level 1
    // is 15% of max, so even the dimmest persisted setting comes up readable.
    recompute_day_level();
    set_backlight(0);
    // Start the idle clock NOW. It defaults to 0, which reads as "last input was at time zero", so
    // a persisted screen-off timeout would otherwise blank the panel on the first housekeeping tick,
    // before the user has touched anything.
    g_last_input_ms = now_ms();
    clog_("render_up: DONE (renderer ready)");
    // SIGALRM is already blocked on main (cbPostI) and on this thread, which inherited it; the
    // render_driver worker started below unblocks it on itself and owns it from here.
    // Nothing drives the easel pump for a non-Qt CuiAppModule, so run our own render+input loop.
    start_pump_ticker();
}

// Is the optional real-spectrum visualiser enabled? Reads /contents/cinder_viz.conf for
// `analyzer=0`. Absent/unset => ON. Kept deliberately dumb (substring match) so a malformed file
// can't do anything but disable it.
//
// CACHED. This is polled by viz_analyzer_tick() at 1 Hz for the entire runtime of the device, and
// it used to open + read + close a file on /contents EVERY call: ~86k opens a day, on the fragile
// vfat partition, to re-answer a question whose answer can only change if the user rewrites the
// file — which needs USB-MSC, which means leaving the app. The cache is dropped when a mass-storage
// session ends (viz_conf_invalidate, called from the MSC exit path), which is the only moment the
// file can have changed under us without a reboot.
bool g_viz_conf_known = false;
bool g_viz_conf_on = true;
void viz_conf_invalidate() { g_viz_conf_known = false; }

bool viz_analyzer_enabled() {
    if (g_viz_conf_known) return g_viz_conf_on;
    // DEFAULT ON now. It used to default off because a Sony-service connect on the BOOT PATH is a
    // real risk — but it is no longer started at boot, only on demand once Now Playing is up and
    // playing, by which point the app has painted and cleared the bad-boot counter. And with the
    // synthetic fallback gone the visualiser simply cannot appear without it, so defaulting off
    // would mean shipping a feature that never works. `analyzer=0` in the file turns it off.
    bool on = true;
    FILE* f = std::fopen("/contents/cinder_viz.conf", "r");
    if (f) {
        char buf[256] = {0};
        size_t got = std::fread(buf, 1, sizeof buf - 1, f);
        std::fclose(f);
        if (got > 0) on = std::strstr(buf, "analyzer=0") == nullptr;
    }
    g_viz_conf_on = on;
    g_viz_conf_known = true;
    clog_(on ? "viz: analyzer enabled (cinder_viz.conf)" : "viz: analyzer disabled (cinder_viz.conf)");
    return on;
}

void report_storage();  // defined below (with the other sysfs readers); called from deferred_up
void fx_cache_drop();    // defined below: forget what the sound service was last told
void apply_eq_fn();      // defined below (carry_out helpers); re-applied from deferred_up on restore
void fm_release_capture(); // defined below; hands hw:0,1 back before any DELIBERATE exit
static void apply_profile_if_switched(const char* why);   // R5: defined after apply_sound_fn
void apply_sound_fn();   // ditto (apply_backlight is forward-declared earlier, before render_up)
void apply_dac_eq();     // defined below, beside hp_amp_tick: the codec's own EQ via cinder-voltable
void write_bt_pref();    // defined below (carry_out helpers); published once at boot from deferred_up
namespace fbsync { void start(); }  // defined below (before socsusp); the fb early-suspend handshake
extern bool g_np_poll_now;  // defined with the pump state: force the next now-playing poll (see below)
extern bool g_house_due;    // defined with the pump state: run the ~1 Hz housekeeping on the next frame
void sync_volume_from_hw(); // defined below (volume backend); seeds the UI level from the mixer
void bt_resync_volume(const char* why); // ditto — re-asserts the UI level if the mixer drifted
void volume_forget_last_write();  // defined below: drop the write-dedupe (see bt_resync_volume)
void volume_limit_forget_cap();   // defined below: re-ask Sony for the AVLS threshold
void apply_volume();        // defined below (volume backend); writes the UI level to the mixer

// Start/stop Sony's spectrum analyzer to match what the screen is actually showing.
//
// The visualiser only draws when REAL spectrum data is arriving (cinder-ffi hides it otherwise), so
// the analyzer is the thing that makes it exist at all — and running it when nothing displays it is
// pure waste: an FFT plus an IPC callback stream, for pixels nobody sees.
//
// Conditions, all required: the panel is ON, the user hasn't disabled the visualiser, Now Playing
// is the current screen, and audio is actually playing. Anything else stops the stream. Guarded,
// because Start/Stop are Sony-service calls; failure just means no visualiser.
//
// The emit rate and the detector window are now the user's (Settings ▸ Visualiser), so this also
// watches them and restarts the stream when either changes. A restart, rather than a live poke:
// SetUpdateRate is only read when the monitor thread starts, and the window has to be handed over
// in SAMPLES, which means the two are set together or not at all.
// Start arguments for the guarded lambda below. File scope because run_guarded's callback is a
// bare function pointer; written immediately before the call that reads them, on the pump thread.
float    g_an_rate_hz = 20.0f;
unsigned g_an_window  = 0;

void viz_analyzer_tick() {
    bool want = g_screen_on && viz_analyzer_enabled() && cinder_viz_wants_analyzer();
    bool running = cinder_analyzer_is_running() != 0;

    // The window arrives in MILLISECONDS because only this side knows a sample rate. 44100 is the
    // rate this player is overwhelmingly fed; being one step out on a 48k track costs a few
    // percent of an averaging window, which is not something an eye can see on a bar display.
    static const unsigned kAssumedRate = 44100;
    const int   rate_hz   = cinder_viz_analyzer_rate_hz();
    const int   window_ms = cinder_viz_analyzer_window_ms();
    const unsigned window_samples =
        window_ms > 0 ? static_cast<unsigned>(window_ms) * kAssumedRate / 1000u : 0u;
    static int      s_rate = 0;
    static unsigned s_window = 0;
    const bool params_changed = running && (rate_hz != s_rate || window_samples != s_window);

    if (want == running && !params_changed) return;
    if (params_changed) {
        // Stop first; the start below re-applies both. Two guarded calls rather than one, because
        // a hang in Stop() must not be attributed to Start().
        run_guarded("viz: analyzer restart (settings)", 6, []() { cinder_analyzer_stop(); });
        running = false;
    }
    if (want) {
        // run_guarded takes a plain function pointer (it siglongjmps out of the call, so a capturing
        // closure has nothing safe to unwind), hence the two statics rather than a capture.
        g_an_rate_hz = static_cast<float>(rate_hz);
        g_an_window  = window_samples;
        run_guarded("viz: analyzer start", 10, []() {
            cinder_analyzer_start(CINDER_ANALYZER_SPECTRUM, g_an_rate_hz, g_an_window);
        });
        s_rate = rate_hz;
        s_window = window_samples;
    } else if (running) {
        run_guarded("viz: analyzer stop", 6, []() { cinder_analyzer_stop(); });
    }
}

// Re-apply the EQ when the Bluetooth fine-volume trim moves.
//
// The trim changes on a volume press, and a press must not wait on the DSP: a 10-band EQ write
// measured 8 ms typical but 374 ms at worst, which is a stutter if it happens inline with the
// rocker. So the UI moves the trim, this notices, and the write happens on the housekeeping tick —
// coalesced, latest value wins, so holding the rocker down costs one write per interval rather than
// one per repeat.
// Re-apply the volume when the user flips the volume limit.
//
// Without this the switch would appear to do nothing until the next volume press: the clamp lives
// in apply_volume(), and nothing calls apply_volume() just because a setting changed. Turning the
// limit ON above the cap should bring the level down immediately — that is the entire point of a
// limiter — and turning it OFF should give the headroom straight back.
//
// The dedupe has to go with it, for the same reason bt_resync_volume drops it: the UI level has
// not changed, only what we are allowed to do with it, so `level == g_vol_written` would be true
// and the write would be skipped.
void volume_limit_tick() {
    static int s_last = -1;
    const int on = cinder_get_volume_limit();
    if (on == s_last) return;
    const bool first = (s_last == -1);
    s_last = on;
    // SEED, NEVER ACT, on the first read of the boot — the same rule jack_watch_tick follows.
    // Without this the tick treats "I have not looked before" as "the user just flipped it" and
    // logs `volume: limit toggled` on every boot, having re-applied a volume nobody changed. The
    // boot path already applies the level with the clamp in it, so there is nothing to do here.
    if (first) return;
    volume_limit_forget_cap();        // re-ask Sony: the output device may have changed since
    volume_forget_last_write();
    run_guarded("volume: limit toggled", 6, apply_volume);
}

void bt_trim_tick() {
    static int  s_last = 0;
    static long long s_at   = 0;
    const int trim = cinder_get_bt_trim_half_db();
    if (trim == s_last) return;
    const long long now = now_ms();
    if (now < s_at) return;             // one write per BT_TRIM_APPLY_MS, however fast the presses
    s_last = trim;
    s_at   = now + 120;
    // NOT fx_cache_drop(). That was here on the reasoning that "the curve on the DSP is no longer
    // what the cache claims" — but the cache records what was SENT, and `apply_eq_fn` folds the
    // trim into `bands` before its dirty-check, so the cache is already telling the truth. What
    // dropping it actually did was force the cold path, and the cold path calls
    // `cinder_effects_set_eq`, which re-asserts `SetEq10Band(true)` — the 10-band's own on-switch —
    // before writing any band. Re-asserting an effect's enable mid-stream re-instantiates its
    // filter, and that is audible: reported 2026-09-07 as "a bit of a stutter when volume is
    // changed with fine volume turned on", once per press. It also cleared the SOUND-flag cache
    // (`g_fx_have`), so the next `apply_sound_fn` re-asserted all 40 effect slots as well.
    //
    // The warm path writes only the bands whose value moved, with no enable toggle — which for a
    // uniform trim is ten SetEq10BandValue calls and no chain rebuild.
    run_guarded("bt-vol: fine trim", 6, []() { apply_eq_fn(); });
}

// The helpers inside Sony's services keep their own logs in /tmp, which a restart clears and which
// need adb to read: so a report never had them. The AAC encoder's start, stop and link lines (#44)
// and every line of the mono shim's (#43: which libasound the jack's writes went to, and the first
// that failed — it writes at most 200 a boot) are copied in here as they appear, a stat a second and
// a read only when the file grew.
static void log_mirror(const char* path, long long& off, const char* prefix, const char* const* keep) {
    struct stat st;
    if (::stat(path, &st) != 0) return;
    if (st.st_size < off) off = 0;                // a new boot's or a rotated file
    if (st.st_size == off) return;
    FILE* f = std::fopen(path, "r");
    if (!f) return;
    if (std::fseek(f, (long)off, SEEK_SET) == 0) {
        char line[320];
        while (std::fgets(line, sizeof line, f)) {
            bool want = !keep;
            for (const char* const* k = keep; k && *k && !want; ++k) want = std::strstr(line, *k);
            if (!want) continue;
            if (char* nl = std::strchr(line, '\n')) *nl = 0;
            char m[352];
            std::snprintf(m, sizeof m, "%s%s", prefix, line);
            clog_(m);
        }
    }
    off = std::ftell(f);
    std::fclose(f);
}

// ── memory line (docs/PLAN_hardware_first.md, Phase 5) ──────────────────────────────────────
// Once every 30 min, and on demand (`touch /tmp/cinder_mem.report` on a dev build): the process's
// resident memory, malloc's view, and what the UI's caches and model hold. One line.
void mem_log(const char* why) {
    long rss = -1;
    if (FILE* f = std::fopen("/proc/self/status", "r")) {
        char l[128];
        while (std::fgets(l, sizeof l, f)) {
            std::sscanf(l, "VmRSS: %ld", &rss);
        }
        std::fclose(f);
    }
    // mallinfo() is deprecated on newer glibc (CI's) for mallinfo2(), which the player's 2.23 lacks.
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
    const struct mallinfo mi = mallinfo();
#pragma clang diagnostic pop
    char ui[400] = "";
    cinder_mem_report(ui, sizeof ui);
    char m[640];
    std::snprintf(m, sizeof m, "mem (%s): rss=%ldKB heap=%dKB in_use=%dKB mmapped=%dKB %s", why,
                  rss, mi.arena / 1024, mi.uordblks / 1024, mi.hblkhd / 1024, ui);
    clog_(m);
}

void mem_log_tick() {
    static long long next = 0;
    const long long now = now_ms();
    if (now < next) return;
    if (next) mem_log("30 min");
    next = now + 30LL * 60 * 1000;
}

void helper_log_mirror_tick() {
    static long long aac_off = 0, mono_off = 0;
    static const char* const kAac[] = {"encoder st", "link is", "behind ", nullptr};
    log_mirror("/tmp/cinder_aac.log", aac_off, "aac: ", kAac);
    log_mirror("/tmp/cinder_mono.log", mono_off, "mono-shim: ", nullptr);
    static long long btw_off = 0;   // the AVRCP watcher in Sony's Bluetooth service (cinder-btwatch.c)
    log_mirror("/tmp/cinder_btwatch.log", btw_off, "btwatch: ", nullptr);
}

// Stop the analyzer stream (guarded — Stop() is a Sony-service call). No-op if it was never
// started, so it's safe to call unconditionally from the lifecycle hooks.
void stop_analyzer() {
    if (cinder_analyzer_is_running())
        run_guarded("analyzer stop", 6, []() { cinder_analyzer_stop(); });
}

// A log line that belongs to a RETRY LOOP, paced so it cannot become the log.
//
// Five separate defects found on 2026-08-24 were the same mistake — a message on a timer, about a
// condition that cannot change on its own, written to /contents/cinderhome.log and fflushed. On the
// device that file is on the vfat partition holding the user's music, so a line per second is
// 86,400 flash writes a day saying one thing. (Measured with cinder-home/harness: a boot where the
// library DB never opens wrote 3,571 copies of "DB unavailable" an hour.)
//
// The rule: say it immediately, then after a minute, then roughly tripling to hourly. Prompt enough
// to diagnose from the log, bounded enough that a device stuck for a day costs a couple of dozen
// lines. Each call site owns a RetryLog; a successful stage simply stops calling.
struct RetryLog { long long next_ms; long gap_ms; };

void retry_log(RetryLog& st, const char* msg) {
    const long long now = now_ms();
    if (st.next_ms != 0 && now < st.next_ms) return;
    clog_(msg);
    st.gap_ms = (st.gap_ms == 0) ? 60000
              : (st.gap_ms < 3600000 ? st.gap_ms * 3 : 3600000);
    if (st.gap_ms > 3600000) st.gap_ms = 3600000;
    st.next_ms = now + st.gap_ms;
}

// DEFERRED bring-up: the slow/blocking parts (library DB load + scrobbler + PlayerService
// connect). Run from the pump AFTER the first frame is painted, each under the hang watchdog
// ── THE LIBRARY STORE'S SAFETY NET ──────────────────────────────────────────────────────────
//
// /db/MTPDB.dat is written by SONY's MediaStoreService, not by us, and it is not written
// atomically: a scan keeps rewriting it for minutes after Scan() returns 0. Any unclean shutdown
// inside that window leaves an interrupted commit — the header says N pages while interior b-tree
// cells still point past the end of the file. SQLite opens that quite happily and then answers
// every track query with "database disk image is malformed", so it presents as an EMPTY LIBRARY.
//
// Measured on the reference device 2026-09-09: 2,520 tracks one boot, 0 the next, `albums` and
// `artists` reading back perfectly. 17 dangling pages.
//
// We cannot make Sony's writes atomic and we cannot lock a file against the process that owns it.
// What we CAN do is keep a copy of the last store that was known to work, and put it back when the
// live one stops answering. That turns "my music is gone until someone restores a backup by hand"
// into a boot that quietly comes up with the library it had yesterday.
static const char* DB_LIVE     = "/db/MTPDB.dat";
static const char* DB_GOOD     = "/db/MTPDB.cinder-good";
static const char* DB_GOOD_TMP = "/db/MTPDB.cinder-good.tmp";

// Byte copy + fsync. Returns false on any short write, so a full /db can never be mistaken for a
// good snapshot — the whole value of the copy is that it is complete.
static bool db_copy(const char* src, const char* dst, bool in_place) {
    FILE* in = std::fopen(src, "rb");
    if (!in) return false;
    // IN PLACE for a restore. Sony's services may still hold the live store open; rewriting the
    // same inode is what makes them see the restored bytes instead of quietly keeping the broken
    // ones until something reopens the path.
    FILE* out = std::fopen(dst, in_place ? "r+b" : "wb");
    if (!out && in_place) out = std::fopen(dst, "wb");
    if (!out) { std::fclose(in); return false; }
    char buf[64 * 1024];
    bool ok = true;
    size_t n;
    while ((n = std::fread(buf, 1, sizeof buf, in)) > 0) {
        if (std::fwrite(buf, 1, n, out) != n) { ok = false; break; }
    }
    if (ok && std::ferror(in)) ok = false;
    std::fflush(out);
    if (ok) {
        const long len = std::ftell(out);
        if (in_place && len >= 0) ok = (::ftruncate(fileno(out), len) == 0);
        if (ok) ok = (::fsync(fileno(out)) == 0);
    }
    std::fclose(out);
    std::fclose(in);
    if (!ok) ::unlink(dst);
    return ok;
}

static bool db_mtime(const char* p, time_t* out, off_t* size) {
    struct stat st{};
    if (::stat(p, &st) != 0) return false;
    if (out) *out = st.st_mtime;
    if (size) *size = st.st_size;
    return true;
}

// Keep a copy of a store that has just proved it works. Only when it actually changed, because
// this is eMMC and the common case is a boot where nothing about the library moved at all.
static void db_snapshot_keep() {
    time_t live_t = 0, good_t = 0; off_t live_sz = 0, good_sz = 0;
    if (!db_mtime(DB_LIVE, &live_t, &live_sz) || live_sz <= 0) return;
    // EQUAL, not `>=`. The snapshot is stamped with the live store's own mtime below, so "same
    // mtime, same size" means "the same store". `>=` compared a copy time against a write time, and
    // a clock that steps backwards (a date set by hand, the 2038 wrap) makes a new store look OLDER
    // than a stale snapshot — which then never refreshes.
    if (db_mtime(DB_GOOD, &good_t, &good_sz) && good_t == live_t && good_sz == live_sz) return;
    if (!db_copy(DB_LIVE, DB_GOOD_TMP, false)) {
        clog_("db-guard: could not write the snapshot (is /db full?) — no copy kept this boot");
        return;
    }
    // Rename LAST, so the visible snapshot is never a half-written one.
    if (::rename(DB_GOOD_TMP, DB_GOOD) != 0) { ::unlink(DB_GOOD_TMP); return; }
    { struct utimbuf ut; ut.actime = live_t; ut.modtime = live_t; ::utime(DB_GOOD, &ut); }
    ::sync();
    char m[128];
    std::snprintf(m, sizeof m, "db-guard: snapshot kept (%ld KB)", (long)(live_sz / 1024));
    clog_(m);
}

// Put the last known-good store back. ONCE per boot: if the snapshot itself cannot produce a
// library, retrying it forever would just be a slower way of showing nothing.
static bool g_db_restored = false;
static bool db_snapshot_restore() {
    if (g_db_restored) {
        clog_("db-guard: already restored once this boot — not trying again");
        return false;
    }
    off_t sz = 0;
    if (!db_mtime(DB_GOOD, nullptr, &sz) || sz <= 0) {
        clog_("db-guard: the library store is damaged and there is NO snapshot to restore — "
              "Settings \u25b8 Database will rebuild it (leave it alone until it settles)");
        return false;
    }
    g_db_restored = true;
    if (!db_copy(DB_GOOD, DB_LIVE, true)) {
        clog_("db-guard: restore FAILED — the damaged store is still in place");
        return false;
    }
    // A journal left over from the interrupted write would be replayed over what we just put
    // back, which would undo the restore or re-damage it. The snapshot is a complete, consistent
    // database on its own; anything beside it belongs to the write that died.
    for (const char* j : { "/db/MTPDB.dat-wal", "/db/MTPDB.dat-shm", "/db/MTPDB.dat-journal" })
        ::unlink(j);
    ::sync();
    clog_("db-guard: the library store was damaged — restored the last known-good snapshot");
    return true;
}

// CONTENT fingerprint of the store the library was last built from (cinder_db_content_signature),
// 0 = unknown. The housekeeping watcher compares against it before rebuilding: Sony's scanner
// rewrites /db/MTPDB.dat's indexes on every Scan(), even one that finds nothing, so the file moving
// is not the library changing. Measured 2026-09-28: 13 scans in a row left every row byte-identical
// and differed from the pre-scan file in 21 bytes, all in the header and `sqlite_master`.
// Atomic: the library worker writes it (db_open_guarded) and housekeeping reads it, and a 64-bit
// value can tear on 32-bit ARM.
static std::atomic<unsigned long long> g_db_content{0};

// Every library open goes through here, so the safety net covers the boot path, the post-MSC
// reload and the rescan campaign alike.
int db_open_guarded(const char* path) {
    // Fingerprint BEFORE the build, so a write landing mid-build leaves a mismatch the watcher
    // catches, never a match over a stale library. Not on the boot open: it would add to the time
    // before the library appears, and the watcher treats "unknown" as "rebuild", which is the old
    // behaviour, once.
    static bool first = true;
    const unsigned long long content = first ? 0 : cinder_db_content_signature(path);
    first = false;
    cinder_set_own_index(adv_on("own_index") ? 1 : 0);   // the Library from Cinder's own index (Phase 2)
    int rc = cinder_db_open(path);
    bool restored = false;
    if (rc == -3 && db_snapshot_restore()) {
        restored = true;
        rc = cinder_db_open(path);
        if (rc == 0) {
            cinder_toast("Library restored from backup");
            clog_("db-guard: the restored snapshot opened cleanly");
        }
    }
    if (rc == 0) db_snapshot_keep();
    g_db_content = (rc == 0 && !restored) ? content : 0;
    return rc;
}

// Build the library off the render thread. OPT-IN — see the note at the DB stage for why it is
// not the default. SIGALRM is blocked because that signal belongs to the render worker, and the
// thread is niced because this device runs on ONE core.
void* lib_open_thread(void*) {
    sigset_t sa; sigemptyset(&sa); sigaddset(&sa, SIGALRM);
    pthread_sigmask(SIG_BLOCK, &sa, nullptr);
    setpriority(PRIO_PROCESS, 0, 10);
    const long long t0 = now_ms();
    const int rc = db_open_guarded(DB_LIVE);
    if (rc == 0) {
        char m[112];
        std::snprintf(m, sizeof m, "deferred_up: library build finished in %lld ms", now_ms() - t0);
        clog_(m);   // deferred_up's db_ok starts the index scan, as after an inline build
    }
    g_deferred_rc = rc;
    g_lib_pending = false;   // LAST: publishes the rc above
    return nullptr;
}

// ── A library reload at RUNTIME, off the render thread (#57) ───────────────────────────────────
// After a USB session, a reclaim or a scan that changed the store, the library is rebuilt. Inline,
// that froze the screen for the whole build: 7 s on a 28,000-track card, again for every scan
// round that moved the store, so a big library looked hung for minutes after "eject". The boot
// open stays synchronous (see deferred_up for the two bad boots); these all run once bring-up is
// done, when cpufloor holds 1040 MHz with the screen on and the second core comes up under load.
// cinder_db_open builds without cinder-ffi's lock and swaps under it, which is what makes this safe.
#ifdef CINDER_DEV
// DEV: where a slow housekeeping tick spent its time. HK_MARK() closes a segment; the slowest one
// is named by the source line it ends on, in the `stall: housekeeping` line.
static long long g_hk_mark = 0, g_hk_worst = 0;
static int g_hk_worst_line = 0;
#define HK_MARK() do { const long long t_ = now_ms(); if (t_ - g_hk_mark > g_hk_worst) { \
    g_hk_worst = t_ - g_hk_mark; g_hk_worst_line = __LINE__; } g_hk_mark = t_; } while (0)
#else
#define HK_MARK() do {} while (0)
#endif
// ── The codec's wake, off the render thread ─────────────────────────────────────────────────────
// Out of standby is the driver's resume_core: ~0.7 s of I2C writes and settle delays under its
// global mutex (cxd3778gf_put_standby). Every screen wake on the jack, and the first second of
// every Play from idle, paid it here as a frozen screen (11-22, `stall: housekeeping 746 ms`).
static volatile bool g_codec_waking = false;
static void* codec_wake_thread(void*) {
    const long long t0 = now_ms();
    cinder_codec_set_standby(0);
    char m[64];
    std::snprintf(m, sizeof m, "codec: awake from standby in %lld ms", now_ms() - t0);
    clog_(m);
    g_codec_waking = false;
    return nullptr;
}
static void codec_wake_async() {
    if (g_codec_waking) return;
    g_codec_waking = true;
    pthread_attr_t at;
    pthread_attr_init(&at);
    pthread_attr_setdetachstate(&at, PTHREAD_CREATE_DETACHED);
    pthread_t th;
    if (pthread_create(&th, &at, codec_wake_thread, nullptr) != 0) {
        cinder_codec_set_standby(0);
        g_codec_waking = false;
    }
    pthread_attr_destroy(&at);
}

static volatile bool g_reload_busy = false;
static volatile bool g_reload_again = false;   // asked again mid-build: the store moved again

static void* library_reload_thread(void*) {
    sigset_t sa; sigemptyset(&sa); sigaddset(&sa, SIGALRM);
    pthread_sigmask(SIG_BLOCK, &sa, nullptr);
    setpriority(PRIO_PROCESS, 0, 10);
    do {
        g_reload_again = false;
        const long long t0 = now_ms();
        const int rc = db_open_guarded(DB_LIVE);
        char m[96];
        std::snprintf(m, sizeof m, "library: reloaded in the background in %lld ms (rc=%d)", now_ms() - t0, rc);
        clog_(m);
    } while (g_reload_again);
    g_reload_busy = false;
    return nullptr;
}

static void library_reload_async() {
    if (g_reload_busy) { g_reload_again = true; return; }
    g_reload_busy = true;
    pthread_attr_t at;
    pthread_attr_init(&at);
    pthread_attr_setdetachstate(&at, PTHREAD_CREATE_DETACHED);
    pthread_t th;
    const bool spawned = pthread_create(&th, &at, library_reload_thread, nullptr) == 0;
    pthread_attr_destroy(&at);
    if (!spawned) {
        clog_("library: reload thread would not start — reloading inline");
        db_open_guarded(DB_LIVE);
        g_reload_busy = false;
    }
}

#include "scrobbler.h"   // scrobbling: one scrobbler per play

// ───────────────────────── input + playback glue ──────────────────────────────────────
// The pump reads /dev/input/event* each frame, maps raw evdev key CODES to logical Cinder
// buttons, feeds them to the navigator (cinder_input), and carries out the returned action via
// the audio shim. The NW-A50's buttons are GPIO keys (not a standard keyboard), so the raw
// codes are device-specific and need on-device `getevent` calibration. We ship sensible
// defaults and allow override from a plain-text file /contents/cinder_keymap.conf
// ("rawcode logicalbutton" per line) — editable over USB-MSC, no rebuild needed.

// Minimal evdev event (kernel uapi, ABI-stable). On the 32-bit MT8590 kernel `time` is two
// 32-bit longs → this struct is 16 bytes. We only read type/code/value.
struct ev_event { long tv_sec; long tv_usec; uint16_t type; uint16_t code; int32_t value; };
static const uint16_t EV_SYN_ = 0x00; // SYN_REPORT (code 0) delimits an input frame
static const uint16_t EV_KEY_ = 0x01;
static const uint16_t EV_SW_  = 0x05; // switches (Hold/lock reports here on some configs)
static const uint16_t EV_ABS_ = 0x03;
static const uint16_t ABS_X_  = 0x00;
static const uint16_t ABS_Y_  = 0x01;
static const uint16_t ABS_MT_POSITION_X_ = 0x35;
static const uint16_t ABS_MT_POSITION_Y_ = 0x36;
static const uint16_t BTN_TOUCH_ = 0x14a;

static int  g_keymap[768];
static int  g_evfds[16];
static int  g_evn = 0;
static bool g_input_started = false;
static char g_sidekey_path[64] = "";   // icx_key's node: the side keys (play, FF, REW, volume, Hold)

// THE KEY THAT WOKE THE PLAYER. A side key wakes it from suspend-to-RAM, but Sony's key driver
// reads the key's ADC ~0.6 s into the wake, before the ADC is back ("get_md_adc_val(ADIN1)
// failed" in dmesg), so the press that woke it was lost: Play had to be pressed twice (11-19).
// Which key it was is gone for good: the kernel's own ADC reading at the wake (icx_key_spm_stat)
// reads 4095 on both channels with Play held, so the ladder has no voltage while asleep. What
// survives is the line that woke it: wm_key's "any key" EINT 6, bit 6 of eint_sta's first word
// (Power is EINT 150, word 4). The player only sleeps paused, and Play is the key that wakes a
// paused player, so the lost press is replayed as Play, written into icx_key's own node so it
// takes the ordinary path (Hold included). A Next or volume press that wakes it starts playback
// too: the cost of not knowing.
static bool      g_keywake_pending = false;
static long long g_keywake_due_ms = 0;
static const int kKeyWakeEint = 6;   // wm_key.ko's eint_num_key_wake

// Touchscreen navigation (the NW-A55 has no d-pad). A contact is bracketed by BTN_TOUCH down/up;
// ABS_X/Y (or the MT variants) give its position. A mostly-VERTICAL move past a small slop
// becomes a LIVE DRAG: every position update streams pixel deltas into cinder_touch_drag so the
// list tracks the finger, and the release velocity feeds cinder_touch_fling for momentum —
// stock-smooth scrolling instead of the old one-jump-per-gesture row scroll. Everything else is
// classified at release in UI coordinates:
//   • left-edge → rightward swipe   = Back
//   • little movement               = TAP  → cinder_tap(x,y)
//   • horizontal swipe              = cinder_swipe (onboarding/NP skip/queue)
// The panel's reported ranges (from EVIOCGABS at open) map raw → UI (480×800), so this works
// regardless of whether the panel reports pixels or a raw range.
static int  g_touch_min_x = 0,  g_touch_max_x = 480;
static int  g_touch_min_y = 0,  g_touch_max_y = 800;
static bool g_touch_down   = false;
static int  g_touch_start_x = -1, g_touch_start_y = -1;
static int  g_touch_cur_x   = -1, g_touch_cur_y   = -1;
// Live-drag state: active flag, last dispatched UI y, smoothed velocity (px/s, UI scroll sign:
// positive = show later rows), and the time of the last movement (staleness check at release —
// hold-still-then-lift must not fling).
static bool  g_drag_active = false;
static int   g_drag_last_uy = 0;
static float g_drag_vel = 0.0f;
static long long  g_drag_last_ms = 0;
// Drag-to-seek on the Now Playing progress rail. Decided at finger-DOWN (cinder_scrub_hit) and,
// once set, this contact belongs entirely to the scrub: no tap, no list drag, no swipe. That
// exclusivity matters — the rail band overlaps the horizontal-swipe area that skips tracks, so a
// scrub gesture would otherwise also fire a Next/Prev on release.
static bool  g_scrub_active = false;
static bool  g_scrub_tested = false;   // has this contact been offered to cinder_scrub_hit yet?
// Live ROW SWIPE (swipe-to-queue). Like the scrub, this is decided once and then owns the contact:
// a row that is following the finger must not also start scrolling the list under it. Set only if
// cinder_swipe_track reports that a TRACK row actually took the gesture — on an artist row, or the
// empty space below a list, the contact stays a normal drag.
static bool  g_hswipe_active = false;
// Bottom-edge swipe-up → Shelf. `tested` is the once-per-contact latch (the band is consulted only
// at the moment the contact becomes vertical, so a gesture that starts above the band can never
// arm it later); `active` means this contact belongs to the gesture and must not scroll. Clearing
// `active` on fire while leaving `tested` set is what makes the rest of the drag inert.
static bool  g_shelfswipe_active = false;
static bool  g_shelfswipe_tested = false;
// Top-edge pull DOWN = the quick-settings panel. Only claimed when the UI says the panel is switched
// on (Settings, default OFF), so with it off these stay false and nothing about a contact changes.
static bool  g_quickpull_active = false;
static bool  g_quickpull_tested = false;
// Up Next queue reorder. Vertical counterpart of g_hswipe_active: once a contact lands on a queue
// row's grab handle it owns that contact for the rest of its life, so the list must not also
// scroll under it.
static bool  g_reorder_active = false;
// Long-press to lift a queue row from ANYWHERE on it, not only from the grab handle.
//
// The handle exists because a vertical drag on Up Next is ambiguous — reorder the row under the
// thumb, or scroll the list? Start-point ownership settles that instantly, at the price of making
// reordering reachable from one narrow column. A HOLD settles it just as well and from any point:
// a finger that has not moved for the interval is not scrolling. Both live side by side; the
// handle is still immediate, and this is the way in from everywhere else.
//
// Decided on ELAPSED TIME, so like the Power menu it needs a tick — a stationary finger generates
// no further events, and there is nothing to hang an event-driven test on.
static const long REORDER_HOLD_MS   = 350;   // long enough not to fire on a tap, short enough to feel deliberate
static const int  REORDER_HOLD_SLOP = 10;    // px of wander still counted as "held still"
static long long  g_touch_down_ms = 0;
static bool  g_reorder_hold_tested = false;
// A long press queued the song under it (`hold_play_next`): the lift that ends it is not a tap.
static bool  g_hold_queued = false;
// Scrollbar drag: the bar at the right edge owns the contact, like the reorder handle does.
static bool  g_sbar_active = false;
// 64-bit: `long` is 32 bits here, and milliseconds since boot pass 2^31 after 24.8 days awake —
// every "retry at" / "until" compared against it would then stick (goal 10's audit, 10-23).
long long now_ms() {
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (long long)ts.tv_sec * 1000 + ts.tv_nsec / 1000000;
}
// The actual touchscreen fd. Other input nodes report ABS_X/ABS_Y too (e.g. `m_batch_input`, a
// sensor-batch device — ABS=13f), so we MUST only treat ABS/BTN_TOUCH from THIS fd as touch, or
// the sensor stream overwrites the real finger coordinates and every tap lands at garbage.
static int  g_touch_fd = -1;
static bool g_touch_is_mt = false;    // g_touch_fd is a real MT node (first MT node wins, keeps it)
static bool g_touch_saw_pos = false;  // did the current SYN frame carry a position? (type-A lift)
static char g_touch_path[64] = {0};   // /dev/input/eventN of the touch node (for the holder scan)

// EVIOCGABS(abs) ioctl number = _IOR('E', 0x40+abs, struct input_absinfo). input_absinfo is 6×int32
// (24 bytes) on this 32-bit ABI. Defined by hand to avoid pulling linux/input.h into the 2.23 build.
struct cinder_absinfo { int32_t value, minimum, maximum, fuzz, flat, resolution; };
static unsigned eviocgabs(unsigned abs) {
    return (2u << 30) | (24u << 16) | ((unsigned)'E' << 8) | (0x40u + abs);
}
// EVIOCGNAME(64) = _IOC(READ, 'E', 0x06, 64) — the device's human name (diagnostics).
static const unsigned EVIOCGNAME_64 = (2u << 30) | (64u << 16) | ((unsigned)'E' << 8) | 0x06;
// EVIOCGRAB = _IOW('E', 0x90, int). grab(1) fails EBUSY if ANOTHER process holds the grab — and a
// foreign grab is the one condition that silently diverts ALL events away from our fd. We probe
// every node (grab+release) to log that condition, and HOLD the grab on the touchscreen (we are
// the Home app — the exclusive touch consumer — and holding locks out late grabbers).
static const unsigned EVIOCGRAB_ = (1u << 30) | (4u << 16) | ((unsigned)'E' << 8) | 0x90;
// EVIOCGKEY(len) = _IOR('E', 0x18, len) — the CURRENT pressed/closed state of every key code, as a
// bitmap. This is the only way to learn a switch's state without waiting for it to move.
//
// EVIOCGKEY and not EVIOCGSW, which is what a Hold switch would normally want: on this unit the
// Hold switch is reported as an ordinary KEY. `getevent -p /dev/input/event4` lists icx_key's
// capabilities as `KEY (0001): 001c 0023 …` — 0x23 = 35, our hold code — and /proc/bus/input/devices
// gives icx_key `EV=3` (SYN|KEY). NO node on this device advertises EV_SW at all, so the switch
// bitmap would be empty on every one of them.
static unsigned eviocgkey(unsigned len) {
    return (2u << 30) | (len << 16) | ((unsigned)'E' << 8) | 0x18;
}
// Map a raw touch coordinate to the UI's 0..480 / 0..800 space.
static int touch_ui_x(int rx) {
    int span = g_touch_max_x - g_touch_min_x; if (span <= 0) span = 1;
    long v = (long)(rx - g_touch_min_x) * 480 / span;
    return v < 0 ? 0 : (v > 479 ? 479 : (int)v);
}
static int touch_ui_y(int ry) {
    int span = g_touch_max_y - g_touch_min_y; if (span <= 0) span = 1;
    long v = (long)(ry - g_touch_min_y) * 800 / span;
    return v < 0 ? 0 : (v > 799 ? 799 : (int)v);
}
static long long g_transport_at = 0;              // when we last set g_playing ourselves (now_ms)
static const long TRANSPORT_GRACE_MS = 3000; // > the ~1 s onPlayTimeUpdated period + its 2.5 s
                                             // movement tolerance, so the lag can't fight a press
// ZAPPIN owns a single URI at a time. The FFI keeps the current queue snapshot and candidate
// metadata; this shell state only tracks the async hand-over and playback-time budget.
struct ZappinShellState {
    bool active = false;
    bool waiting_uri = false;
    bool started = false;
    bool owns_sequence = false;
    unsigned long long generation = 0;
    int index = -1;
    int count = 0;
    long long object_id = 0;
    long long start_ms = 0;
    long long length_ms = 0;
    long long elapsed_ms = 0;
    int source = 0;
    long long last_tick_ms = 0;
    long long waiting_since_ms = 0;
    int seek_rc = -1;
    char uri[512] = {};
};
static ZappinShellState g_zappin;
static bool g_zappin_transport_restore_succeeded = false;
// An ordinary-play FFI handoff is valid only after PlayerService accepted a real sequence and
// its live position/URI agrees with that sequence. This closes the same-URI hole where no URI
// change event was emitted, without manufacturing a zero-progress notification.
struct ZappinHandoff {
    bool pending = false;
    bool restore = false;
    int target_ms = 0;
    long long armed_ms = 0;
    char uri[512] = {};
};
static ZappinHandoff g_zappin_handoff;
static bool g_zappin_internal_mutation_had_state = false;
static char g_last_play_started_uri[512] = {};
// Set the transport intent AND start the grace window. Always use this rather than assigning
// g_playing directly, or the service's lagging view will immediately overwrite the new state.
// ── CPU clock floor while playing ───────────────────────────────────────────────────────────
//
// Walkman One's paid "sound signature" is two things (analysis/RE_walkmanone_extract.md): which
// ALSA device the stream opens, and a CPU clock floor held during playback. cinder-signature.sh
// already does the first. This is the second, and it needs no patch and no helper at all —
// `scaling_min_freq` ships **0666** on this device, so uid 100 can write it directly.
//
// DEFAULT OFF, and deliberately: holding the CPU off its lowest step costs battery on a player
// whose whole job is to run for a long time on one charge. Opt in with /contents/cinder_cpufloor.conf
// containing a kHz value from `scaling_available_frequencies`:
//
//     khz=1040000            # or 598000 / 747500 / 1196000 / 1300000
//     khz=off                # explicit off (the default if the file is absent)
//
// Whether it is audible is not something this file claims. It is what the paid patch does; the
// measurement is the user's to make, and turning it off is one line.
const char* const CPUFLOOR_PATH = "/sys/devices/system/cpu/cpu0/cpufreq/scaling_min_freq";
static int  g_cpufloor_khz = 0;      // 0 = feature off
static int  g_cpufloor_orig = -1;    // the hardware's lowest step (cpuinfo_min_freq)
static bool g_cpufloor_read = false;
static bool g_cpufloor_playing = false;
static int  g_cpufloor_written = -1;

// SCREEN ON = 1040 MHz FLOOR, always (2026-11-03, "scrolls feel laggy"). The governor (MediaTek
// hotplug) idles at 598 MHz and re-samples every 30 ms, so the first frames of every drag were
// drawn at half speed. Measured on the owner's player, album grid, Big view: scroll frames drew in
// 9-11 ms with 21-31 ms spikes at the normal floor, and 6.9 ms with an 8.7 ms worst at 1040.
// It costs nothing per unit of work: 598, 747.5 and 1040 MHz all run at 1150 mV
// (/proc/cpufreq/cpufreq_ptpod_freq_volt), so the same frame takes the same energy, done sooner.
// Screen off goes back to the hardware's lowest step, so pocket playback is unchanged.
// Known gap: closing a native DSD stream, Sony's audio library writes 598000 here itself, so the
// floor stays down until the next screen change.
static const int SCREEN_FLOOR_KHZ = 1040000;

static int read_int_file(const char* path) {
    FILE* f = std::fopen(path, "r");
    if (!f) return -1;
    int v = -1;
    if (std::fscanf(f, "%d", &v) != 1) v = -1;
    std::fclose(f);
    return v;
}

static void load_cpufloor_cfg() {
    g_cpufloor_read = true;
    if (FILE* f = std::fopen("/contents/cinder_cpufloor.conf", "r")) {
        char line[128];
        while (std::fgets(line, sizeof line, f)) {
            if (line[0] == '#') continue;
            int v = 0;
            if (std::sscanf(line, " khz = %d", &v) == 1 && v > 0) g_cpufloor_khz = v;
        }
        std::fclose(f);
    } else {
        char v[32];
        if (adv_value("cpufloor_khz", v, sizeof v) && std::atoi(v) > 0) g_cpufloor_khz = std::atoi(v);
    }
    // The hardware's lowest step, not the node's current value: after a crash with the floor up,
    // the node still says 1040 and would be "restored" to that forever.
    g_cpufloor_orig = read_int_file("/sys/devices/system/cpu/cpu0/cpufreq/cpuinfo_min_freq");
    if (g_cpufloor_khz) {
        char m[144];
        std::snprintf(m, sizeof m, "cpufloor: %d kHz while playing (governor default %d)",
                      g_cpufloor_khz, g_cpufloor_orig);
        clog_(m);
    }
}

// The floor is the highest of: the hardware's lowest step, 1040 MHz while the screen is on, and the
// opt-in playing floor while playing. Called on every screen change and transport change; writes
// only when the answer changes. Best-effort: the node is 0666 on this device, but a write failure
// here must never be more than a log line.
// PLAY FROM A DARK SCREEN, FASTER (11-22). The screen-off floor is the bottom step (598 MHz), and
// a press there measured 1.41 s to a running stream with the codec in standby, 0.49 s with it
// awake. So a Play intent lifts the floor for kPlayBoostMs and starts the codec's wake at once
// instead of on the next housekeeping tick. The housekeeping block drops the boost when it expires.
static long long g_play_boost_until = 0;
static const long long kPlayBoostMs = 3000;
static void cpu_floor_update() {
    if (!g_cpufloor_read) load_cpufloor_cfg();
    if (g_cpufloor_orig < 0) return;
    int want = g_cpufloor_orig;
    if (g_screen_on && SCREEN_FLOOR_KHZ > want) want = SCREEN_FLOOR_KHZ;
    if (g_cpufloor_playing && g_cpufloor_khz > want) want = g_cpufloor_khz;
    if (now_ms() < g_play_boost_until && SCREEN_FLOOR_KHZ > want) want = SCREEN_FLOOR_KHZ;
    if (want == g_cpufloor_written) return;
    // Recorded BEFORE the write, so a node that will not open is reported once per change of
    // answer, not on every call (CI caught ~1 line a second on a runner whose cpufreq is 0644).
    g_cpufloor_written = want;
    FILE* f = std::fopen(CPUFLOOR_PATH, "w");
    if (!f) { clog_("cpufloor: cannot open scaling_min_freq (not 0666?)"); return; }
    std::fprintf(f, "%d", want);
    std::fclose(f);
    // Read it back: cpufreq silently clamps to a value the table actually has, so what we asked
    // for and what is in force are not the same question.
    char m[128];
    std::snprintf(m, sizeof m, "cpufloor: screen %s, %s -> asked %d, in force %d",
                  g_screen_on ? "on" : "off", g_cpufloor_playing ? "playing" : "stopped", want,
                  read_int_file(CPUFLOOR_PATH));
    clog_(m);
}

static void apply_cpu_floor(bool playing) {
    g_cpufloor_playing = playing;
    cpu_floor_update();
}

// Did the USER ask for the silence? `g_playing` cannot answer that: the now-playing poll
// overwrites it with the service's own view a few seconds after every press, so by the time
// repeat-all is evaluated a deliberate pause and a queue that has run out look identical. This is
// only ever written by an explicit transport decision, so it stays true across the poll.
static bool g_user_paused = false;

static void set_transport(bool playing) {
    // Music is about to take the output: the soundscape's own player gives it back first, or
    // Sony's sound service would find the jack PCM (or the transmitter's socket) taken.
    if (playing) ambient_yield_for_music();
    hago_note_transport(playing);
    g_playing = playing;
    g_user_paused = !playing;
    g_transport_at = now_ms();
    if (playing) {
        g_play_boost_until = now_ms() + kPlayBoostMs;
        if (cinder_get_bt_route() == 0) codec_wake_async();   // the jack: the codec is in the path
    }
    apply_cpu_floor(playing);
}

static int keymap_size() { return (int)(sizeof g_keymap / sizeof *g_keymap); }

// Default map: the NW-A50's REAL side-button codes (wampy glfw.patch, confirmed against the
// icx_key driver): the transport keys report as plain keyboard codes, NOT media codes —
// play=28 (KEY_ENTER), FF/next=106 (KEY_RIGHT), REW/prev=105 (KEY_LEFT), vol−=114, vol+=115,
// power=116 (on event0), hold switch=35. They map to GLOBAL transport buttons (the device has
// no d-pad, so nothing else wants these codes). Standard media codes stay mapped too for the
// qemu/sim path. Override any of it via /contents/cinder_keymap.conf.
static void keymap_defaults() {
    for (int i = 0; i < keymap_size(); ++i) g_keymap[i] = -1;
    auto set = [](int code, int btn) { if (code >= 0 && code < keymap_size()) g_keymap[code] = btn; };
    set(28,  CINDER_BTN_PLAY);                                  // side play/pause (KEY_ENTER)
    set(106, CINDER_BTN_NEXT);   set(105, CINDER_BTN_PREV);     // side FF / REW
    set(115, CINDER_BTN_VOLUP);  set(114, CINDER_BTN_VOLDOWN);  // volume rocker
    set(116, CINDER_BTN_POWER);                                 // power (event0)
    set(35,  CINDER_BTN_HOLD);                                  // hold/lock switch
    set(164, CINDER_BTN_PLAY);   set(200, CINDER_BTN_PLAY);     // PLAYPAUSE / PLAYCD (sim/qemu)
    // AVRCP's discrete PAUSE and STOP. Headphones that track the player's state send PLAY when
    // they think it is paused and PAUSE when they think it is playing, and until 2026-10-05 only
    // the first was mapped: six PAUSE presses in a row did nothing in the owner's log, and the
    // seventh thing they did was switch the headphones off. Mapped to the same button, and made
    // one-way where the key is read (they pause, they never start).
    set(201, CINDER_BTN_PLAY);   set(166, CINDER_BTN_PLAY);     // PAUSECD / STOPCD
    set(163, CINDER_BTN_NEXT);   set(165, CINDER_BTN_PREV);     // NEXTSONG / PREVIOUSSONG
    set(158, CINDER_BTN_BACK);   set(1,   CINDER_BTN_BACK);     // BACK / ESC (sim/qemu)
}

static void keymap_load_overrides() {
    // Parse with strtol (NOT sscanf): clang+modern-glibc redirect scanf to __isoc23_* symbols
    // that don't exist on the device's glibc 2.23.
    FILE* f = std::fopen("/contents/cinder_keymap.conf", "r");
    if (!f) return;
    char line[128];
    while (std::fgets(line, sizeof line, f)) {
        if (line[0] == '#' || line[0] == '\n') continue;
        char* end = nullptr;
        long code = std::strtol(line, &end, 10);
        if (end == line) continue;
        long btn = std::strtol(end, nullptr, 10);
        if (code >= 0 && code < keymap_size() && btn >= 0 && btn <= CINDER_BTN_PREV)
            g_keymap[code] = (int)btn;
    }
    std::fclose(f);
    clog_("input: applied /contents/cinder_keymap.conf overrides");
}

void touch_set_sleep(int slp);   // defined with screen_toggle below (himax sleep-node driver)

// Adopt the Hold switch's ACTUAL position instead of waiting for it to move. Defined further down,
// with the lock/screen state it writes (g_held).
static void sync_hold_from_hw();

static void input_open() {
    keymap_defaults();
    keymap_load_overrides();
    // WAKE the himax touch controller FIRST — nothing else does in our boot (the stock Qt app is
    // what normally writes the driver's sleep node), and asleep it produces zero events while the
    // event node still opens and answers ioctls. See touch_set_sleep() for the full story.
    touch_set_sleep(0);
    g_evn = 0;
    DIR* d = opendir("/dev/input");
    if (!d) { clog_("input: /dev/input missing"); return; }
    struct dirent* de;
    while ((de = readdir(d)) && g_evn < (int)(sizeof g_evfds / sizeof *g_evfds)) {
        if (std::strncmp(de->d_name, "event", 5) != 0) continue;
        char path[64];
        std::snprintf(path, sizeof path, "/dev/input/%s", de->d_name);
        int fd = open(path, O_RDONLY | O_NONBLOCK);
        if (fd >= 0) {
            g_evfds[g_evn++] = fd;
            // Identify the ACTUAL touchscreen and learn its x/y ranges (raw → UI mapping). The real
            // panel exposes ABS_MT_POSITION (himax); other nodes carry ABS_X/Y but aren't touch
            // (m_batch_input sensor). The FIRST MT node wins (a later virtual/uinput MT clone must
            // not displace the real panel); only fall back to a plain ABS_X/Y node if NO MT
            // touchscreen exists — and gate touch reads to g_touch_fd either way.
            struct cinder_absinfo ai, aiy;
            if (!g_touch_is_mt
                    && ioctl(fd, eviocgabs(ABS_MT_POSITION_X_), &ai) == 0 && ai.maximum > ai.minimum) {
                g_touch_fd = fd; g_touch_is_mt = true;
                std::snprintf(g_touch_path, sizeof g_touch_path, "%s", path);
                g_touch_min_x = ai.minimum; g_touch_max_x = ai.maximum;
                if (ioctl(fd, eviocgabs(ABS_MT_POSITION_Y_), &aiy) == 0 && aiy.maximum > aiy.minimum) {
                    g_touch_min_y = aiy.minimum; g_touch_max_y = aiy.maximum;
                }
            } else if (g_touch_fd < 0
                       && ioctl(fd, eviocgabs(ABS_X_), &ai) == 0 && ai.maximum > ai.minimum
                       && ioctl(fd, eviocgabs(ABS_Y_), &aiy) == 0 && aiy.maximum > aiy.minimum) {
                g_touch_fd = fd;   // tentative single-touch panel (no MT node seen yet)
                std::snprintf(g_touch_path, sizeof g_touch_path, "%s", path);
                g_touch_min_x = ai.minimum;  g_touch_max_x = ai.maximum;
                g_touch_min_y = aiy.minimum; g_touch_max_y = aiy.maximum;
            }
        }
    }
    closedir(d);
    char msg[160];
    std::snprintf(msg, sizeof msg, "input: opened %d node(s), touch=%s x[%d..%d] y[%d..%d]",
                  g_evn, g_touch_path[0] ? g_touch_path : "NONE",
                  g_touch_min_x, g_touch_max_x, g_touch_min_y, g_touch_max_y);
    clog_(msg);

    // ── DIAGNOSTIC PASS (zero events seen on device 2026-07-02): name every node + probe for a
    // foreign EVIOCGRAB. A grab by ANOTHER process is the one condition that silently diverts all
    // events away from our fds — exactly the observed symptom (8 nodes open, nothing ever read).
    for (int i = 0; i < g_evn; ++i) {
        char name[64] = {0};
        if (ioctl(g_evfds[i], EVIOCGNAME_64, name) < 0) std::snprintf(name, sizeof name, "?");
        // The touchscreen only. Probing the other seven (grab, then release) cost 120 ms each, the
        // release waiting on the kernel's RCU grace period: 0.84 s of a dead screen per boot (11-10).
        if (g_evfds[i] != g_touch_fd) {
            if (!std::strcmp(name, "icx_key")) {
                char fdp[32];
                std::snprintf(fdp, sizeof fdp, "/proc/self/fd/%d", g_evfds[i]);
                const ssize_t n = readlink(fdp, g_sidekey_path, sizeof g_sidekey_path - 1);
                g_sidekey_path[n > 0 ? n : 0] = 0;
            }
            std::snprintf(msg, sizeof msg, "input: node %d '%s'", i, name);
            clog_(msg);
            continue;
        }
        int grab = ioctl(g_evfds[i], EVIOCGRAB_, (void*)1);
        int gerr = (grab < 0) ? errno : 0;
        // HOLD the grab on the touchscreen: we are the Home app (the exclusive touch consumer),
        // and holding it locks out any late-grabbing daemon from stealing the stream.
        std::snprintf(msg, sizeof msg, "input: node %d '%s'%s grab=%s%s", i, name,
                      (g_evfds[i] == g_touch_fd) ? " [TOUCH]" : "",
                      grab == 0 ? "ok" : (gerr == 16 /*EBUSY*/ ? "EBUSY(foreign grab!)" : "err"),
                      (grab == 0 && g_evfds[i] == g_touch_fd) ? " (held)" : "");
        clog_(msg);
    }
#ifdef CINDER_DEV
    // DEV: name every process that also has the touch node open (the grab holder is among them).
    if (g_touch_path[0]) {
        DIR* pd = opendir("/proc");
        struct dirent* pe;
        while (pd && (pe = readdir(pd))) {
            if (pe->d_name[0] < '0' || pe->d_name[0] > '9') continue;
            char fdd[64];
            std::snprintf(fdd, sizeof fdd, "/proc/%s/fd", pe->d_name);
            DIR* fdir = opendir(fdd);
            struct dirent* fe;
            while (fdir && (fe = readdir(fdir))) {
                char lp[96], tgt[96];
                std::snprintf(lp, sizeof lp, "%s/%s", fdd, fe->d_name);
                ssize_t l = readlink(lp, tgt, sizeof tgt - 1);
                if (l <= 0) continue;
                tgt[l] = 0;
                if (std::strcmp(tgt, g_touch_path) != 0) continue;
                char comm[48] = {0}, cp[64];
                std::snprintf(cp, sizeof cp, "/proc/%s/comm", pe->d_name);
                FILE* cf = std::fopen(cp, "r");
                if (cf) { if (std::fgets(comm, sizeof comm, cf)) comm[std::strcspn(comm, "\n")] = 0; std::fclose(cf); }
                std::snprintf(msg, sizeof msg, "input: %s also open in pid %s (%s)",
                              g_touch_path, pe->d_name, comm[0] ? comm : "?");
                clog_(msg);
                break;   // one hit per process is enough
            }
            if (fdir) closedir(fdir);
        }
        if (pd) closedir(pd);
    }
#endif
    sync_hold_from_hw();
}

#include "sound_chain.h"   // sound-chain cache, per-output profiles, the volume backend

#include "backlight_boot_nc.h"   // backlight, boot to stock, noise cancelling

#include "wifi_settings.h"   // Settings > Wi-Fi

#include "power_idle.h"   // screen-off timer, panel dark, suspend to RAM, USB after a suspend

// Persist the device-wide BT transmit codec preference to /contents/cinder_bt.conf, so every BT
// path uses the same choice: normal playback AND the USB-DAC→LDAC bridge (ldac-run.sh) read it. The
// LIVE apply via BtTransmitterService (SetLdac/SetAptxHD/SetSbc + SetLdacSoundQuality) is device-
// gated (the BT client shim, same boundary as ldac-bridge); this config write is the always-safe
// half (pure file IO, no Sony service). Names mirror the cinder.h codec/quality indices.
void write_bt_pref() {
    // 6 (plain SBC beside SBC XQ) is SBC to every reader of this file.
    static const char* codecs[] = { "ldac", "aptxhd", "aptx", "sbc", "aac", "best", "sbc" };
    static const char* quals[]  = { "auto", "990", "660", "330" };
    int ci = cinder_get_bt_codec();        if (ci < 0 || ci > 6) ci = 0;
    int qi = cinder_get_bt_ldac_quality(); if (qi < 0 || qi > 3) qi = 0;
    FILE* f = std::fopen("/contents/cinder_bt.conf", "w");
    if (f) {
        std::fprintf(f, "codec=%s\nldac_quality=%s\n", codecs[ci], quals[qi]);
        std::fclose(f);
    }
}

// USB-DAC → LDAC (the headline feature): engage USB-DAC input and route it to 3.5mm + BT/LDAC at
// once, WITHOUT tearing down Bluetooth (we simply never call IBtTransmitterService::Request-
// Disconnection, which is what stock does). Engaging = switch the USB gadget to UAC; the bridge is
// ldac_start(). run_guarded + best-effort so it can't wedge the UI. The codec/quality the bridge
// uses comes from /contents/cinder_bt.conf (write_bt_pref).
// Engage / release USB-DAC mode (the Walkman as a USB sound card for a PC).
//
// THROUGH THE SETUID HELPER, NOT setprop DIRECTLY. This used to run `setprop sys.sony.config uac`
// from here — and cinder-home is uid `system`, whose setprop the property service REFUSES. The
// shell still returns 0, so the property silently stayed "adb", init's `on
// property:sys.sony.config=uac` block never ran, the gadget was never reconfigured, and no PC ever
// saw a sound card — while this function logged "usb-dac: engaged". Exactly the failure that made
// USB-MSC look like a race for weeks (see cinder-msc.c's header), in exactly the same place.
//
// cinder-msc now owns the verb, reads sys.usb.state back, and says which way it went.
#include "bt_radio.h"   // the radio switch, and the connect that follows it
#include "bt_volume.h"   // the headphones' volume: listener, absolute or steps, the walk when an output switches
#include "bt_link.h"   // the link: codec, who is connected, paired devices, the reconnect ladder, scan results
#include "bt_nfc.h"   // NFC tap-to-pair: the reader, and when it looks for a tag
#include "bt_connect.h"   // asking for a device (a Devices row or an NFC tap), forgetting one, and the output route

#include "usb_dac.h"   // USB gadget owners, FuncMode, USB-DAC

#include "usb_dac_ldac.h"   // USB-DAC to LDAC bridge

#include "fm_bt_receiver.h"   // FM to Bluetooth, BT receiver

// ── USB mass storage (hand /contents to the PC) ──────────────────────────────────────────────
// Stock init's `sys.sony.config=msc` runs `unmount_msc1` (= umount /contents) BEFORE pointing the
// gadget LUN at the partition — and umount fails EBUSY if anything holds an fd there. OUR
// stdout/stderr ARE /contents/cinderhome.log (the launcher's redirect), so entering MSC without
// moving them silently breaks mass storage (this was the "mass storage bugs it" failure). So:
// move fds 1+2 to /dev/null first (mirrors cinder-device's redirect_fds), flip the mode, and on
// exit flip back to `adb` (the stock boot default — its init block runs `mount_msc1` to remount),
// wait for the remount, then point the log back at /contents/cinderhome.log.
// ── The rescan CAMPAIGN state ───────────────────────────────────────────────────────────────────
// Declared HERE, ahead of exit_usb_msc(), because both arms of the campaign are above the code
// that runs it: the USB-MSC exit path (new music has just landed) and Settings ▸ Database. The
// full rationale — why one Scan() is not a scan of the library — is on media_rescan() below.
// SIZED FOR A WHOLE LIBRARY, measured 2026-10-09 on a freshly synced 4,585-track card: one Scan()
// indexed ~170 tracks, so the old budget of 12 rounds stopped at 2,008 and it took nine presses of
// Settings ▸ Database to finish. 60 rounds is ~10,000 tracks; a library with nothing new still ends
// after the confirming scans below, so the larger budget costs nothing there.
static const int  RESCAN_MAX_ROUNDS = 60;
static const int  RESCAN_MAX_CHECKS = 180;  // 30 minutes of watching, whatever the store does
static const long RESCAN_ROUND_MS   = 10000;
// A quiet store is not a finished scan: the same run went quiet at 3,963 and at 4,133 with files
// still unindexed, and the next Scan() found them. So quiet earns another Scan(), and only this
// many in a row that find nothing end the campaign.
static const int  RESCAN_CONFIRM_SCANS = 2;
static int  g_rescan_rounds_left = 0;   // follow-up scans still in budget
static int  g_rescan_checks_left = 0;   // checks still in budget (a busy store must not pin it open)
static long long g_rescan_next_ms     = 0;   // earliest time for the next round
static unsigned long long g_rescan_sig  = 0;  // CONTENT signature when the last round was issued
static unsigned long long g_rescan_stat = 0;  // file signature at the last check
static int  g_rescan_quiet       = 0;   // consecutive checks that saw no change
static int  g_rescan_confirms    = 0;   // consecutive scans issued on a quiet store that found nothing
static void media_rescan();             // defined with the MediaStore block, far below
static void media_scan_cancel();        // ditto

// Arm the campaign right after a Scan() has been requested. Both signatures are taken now, before
// the scanner has had time to write, so the scan's own first write reads as "busy", not "settled".
static void rescan_campaign_arm() {
    g_rescan_rounds_left = RESCAN_MAX_ROUNDS;
    g_rescan_checks_left = RESCAN_MAX_CHECKS;
    g_rescan_next_ms     = now_ms() + RESCAN_ROUND_MS;
    g_rescan_sig         = cinder_db_content_signature(DB_LIVE);
    g_rescan_stat        = cinder_db_signature("/db/MTPDB.dat", "/db/MTPDB.dat-wal", "/db/MTPDB.dat-journal");
    g_rescan_quiet       = 0;
    g_rescan_confirms    = 0;
}

static bool g_msc_active = false;   // between enter and exit (gates /contents writers + watcher)

// ── A DEAD SONY IPC: RESTART CINDER, THEN THE PLAYER (2026-12-13) ────────────────────────────
// A recovered Sony call leaves the client libraries unusable for the life of the PROCESS (see
// g_ipc_dead): no audio and no Bluetooth, and any later stray call can fault. A new process has new
// clients. So a few seconds after the death — long enough for the banner to be seen and the log to
// land — exit 43, which the launcher's supervisor respawns without counting it as a crash (an older
// launcher hands 43 to appmgr, which reboots: also a cure). ONCE per boot, marked in /tmp.
//
// A second death in the same boot means Sony's own service is the thing that is wedged, so the
// whole player restarts, as Sony's hang checker does. Bounded so that it can never loop onto stock:
// not before the bad-boot counter is cleared, and not in the first ten minutes of a boot. Until
// then the banner asks the owner, who is quicker.
//
// SONY'S PLAYER IS LET GO FIRST. Its session lives in hagodaemon and outlives us, and it holds the
// one Music track there is: left behind, the old song plays on with nothing to stop it and the new
// Cinder gets "Cannot create multiple tracks that have same type" for every Play (seen on the player
// 12-13). The close is a Sony call after a dead one, so it has 3 s and may fault; fault_handler then
// ends the process all the same. The mark says how it went, "held" or "free", and a Cinder that
// starts on "held" takes it as the second death: only the player's restart frees that track.
//
// Never while the drive is handed to a PC or an update is being written.
static const char* const IPC_RESTARTED = "/tmp/cinder_ipc_restarted";
static const long long IPC_REBOOT_MIN_UP_MS = 600000;   // CLOCK_MONOTONIC: since the player started
static bool ipc_mark(const char* how) {
    FILE* f = std::fopen(IPC_RESTARTED, "w");
    if (!f) return false;
    std::fputs(how, f);
    std::fclose(f);
    return true;
}
void ipc_dead_restart_tick() {
#ifdef CINDER_DEV
    // Test hook: a real dead IPC needs a Sony call to hang. `touch /tmp/cinder_fake_ipc_dead`.
    if (!g_ipc_dead && ::unlink("/tmp/cinder_fake_ipc_dead") == 0) {
        clog_("guard: /tmp/cinder_fake_ipc_dead — treating Sony IPC as dead (dev test)");
        g_ipc_dead = true;
        cinder_set_ipc_dead(1);
    }
#endif
    static long long due_at = 0, retry_at = 0;
    static int again = -1;                       // has Cinder already restarted this boot?
    static int said = 1;                         // the banner, as the guard left it
    if (again < 0) {
        FILE* f = std::fopen(IPC_RESTARTED, "r");   // fopen, not access: the harness fakes it
        again = f != nullptr;
        char how[8] = "";
        if (f) { if (!std::fgets(how, sizeof how, f)) how[0] = 0; std::fclose(f); }
        if (!g_ipc_dead && std::strcmp(how, "held") == 0) {
            clog_("guard: the last Cinder could not let Sony's player go — no sound until the player restarts");
            g_ipc_dead = true;
            cinder_set_ipc_dead(1);
        }
    }
    if (!g_ipc_dead) return;
    static bool told = false;
    if (!told) {
        told = true;
        if (again)
            clog_("guard: Cinder has already restarted once this boot for a dead Sony IPC — the "
                  "player restarts next, once it has been up ten minutes");
    }
    const auto say = [](int state) {
        if (said != state) cinder_set_ipc_dead(said = state);
    };
    const long long now = now_ms();
    if (g_msc_active || g_wifi_updating || now < retry_at ||
        (again && (!g_counter_reset || now < IPC_REBOOT_MIN_UP_MS))) {
        due_at = 0;
        say(2);
        return;
    }
    say(1);
    if (due_at == 0) { due_at = now; return; }
    if (now - due_at < 4000) return;
    if (!again) {
        again = 1;
        if (!ipc_mark("held")) return;           // cannot bound it: the player's restart is bounded
        clog_("guard: restarting Cinder to get Sony's clients back (once per boot)");
        cinder_resume_flush();                   // come back where the music was, paused
        std::fflush(nullptr);
        g_ipc_leaving = 1;
        alarm(3);
        cinder_audio_shutdown();
        alarm(0);
        ipc_mark("free");
        clog_("guard: Sony's player let go");
        fsync(2);
        g_ipc_restart_exit(IPC_RESTART_RC);
        g_ipc_leaving = 0;                       // only the harness comes back
        return;
    }
    if (!retry_at) clog_("guard: Sony IPC died again after Cinder's restart — restarting the player");
    power_action(true);                          // returns only when it failed
    retry_at = now_ms() + POWER_RETRY_MS;
}


// What this player actually runs, in /contents/cinder_running.txt, for the installer: its
// "installed" line used to come from a stamp it wrote itself before the update ran, so an update
// that never applied looked done. Once a boot, from the 1 Hz tick until /contents takes the write
// (it is unreadable for the first 10-12 s of a boot, and handed to the PC in USB storage).
static void write_running_version() {
    static bool done = false;
    if (done || g_msc_active) return;
    FILE* f = std::fopen("/contents/cinder_running.txt.tmp", "w");
    if (!f) return;
#ifdef CINDER_DEV
    const char* ch = "dev";
#else
    const char* ch = "stable";
#endif
    std::fprintf(f, "version=%s\nchannel=%s\n", cinder_version(), ch);
    const bool ok = std::fflush(f) == 0;
    std::fclose(f);
    done = ok && std::rename("/contents/cinder_running.txt.tmp", "/contents/cinder_running.txt") == 0;
}

#ifdef CINDER_DEV
// Dev diagnostics: the library DB copied to /contents and the read-only device discovery dump. Once
// a boot, at the first dark screen, so they never stand between start-up and the touchscreen.
static void dev_diagnostics() {
    static bool done = false;
    if (done || g_screen_on || g_msc_active) return;
    done = true;
    // DEV CHANNEL: copy the real library DB out to user-visible storage (once per boot, only if
    // missing or the size changed — ~a few MB). Pull it via USB-MSC/flash.sh to close the
    // album-art schema question offline (images.value TEXT-path vs inline BLOB vs bmpfile).
    // Copy the library DB out to /contents so it's reachable over USB-MSC for offline schema work.
    // HARDENED 2026-07-25: the previous version silently no-op'd (the copy never landed on device).
    // Now it forces a sane PATH (the easel-launched context has a minimal one — `arecord`/`stat`
    // resolved inconsistently) and LOGS the outcome (OK+size / FAILED+error / SRC-missing) to
    // cinderhome.log, so one log pull tells us exactly what happened. Once adb is up (dev),
    // `adb pull /db/MTPDB.dat` is the primary route and this is just a fallback.
    // WATCHDOG ONLY: system() forks, and it swaps out SIGINT/SIGQUIT for the duration and restores
    // them on return. Unwinding past it leaves an unreaped child and this process' signal handling
    // altered for good — neither of which a "recovered" app should be carrying.
    run_watchdog_only("dev: copy MTPDB.dat to /contents (dev)", 15, []() {
        std::system(
            "export PATH=/system/bin:/system/xbin:/xbin:/bin:/sbin:/usr/bin:$PATH; "
            "SRC=/db/MTPDB.dat; DST=/contents/MTPDB_copy.dat; "
            "if [ -f \"$SRC\" ]; then "
            "  if cp \"$SRC\" \"$DST.tmp\" 2>/tmp/cpdberr && mv \"$DST.tmp\" \"$DST\" 2>>/tmp/cpdberr; then "
            "    echo \"[cinder-home] db-copy: OK $(wc -c < $DST) bytes\"; "
            "  else echo \"[cinder-home] db-copy: FAILED: $(cat /tmp/cpdberr 2>/dev/null)\"; fi; "
            "else echo \"[cinder-home] db-copy: SRC $SRC not found\"; fi; "
            "sync");
    });
    // DEV CHANNEL: auto-capture the read-only device discovery (volume/ALSA/sysfs/usb + PlayStatus)
    // so the data needed to wire the device-gated features lands in /contents/cinder_discovery.txt
    // just by flashing dev — no separate probe run. with_input=0: the pump owns the input nodes, so
    // raw key codes are logged by input_pump instead (press buttons → cinderhome.log). Guarded.
    clog_("dev: capturing device discovery (read-only)");
    run_guarded("dev: discovery dump", 20,
                []() { cinder_run_discovery("/contents/cinder_discovery.txt", 1, 0); });
}
#endif

#ifdef CINDER_DEV
// Dev channel, 1 Hz. On stock firmware Sony's UsbMgrServiceFw rewrites the gadget to bare
// mass_storage (054c:0ca0) and stops adbd on a cable event: a cable in at boot, a plug-in, a
// resume. Walkman One hid that for months, because its own init starts adbd every boot. Measured
// 2026-10-25, the first boots on stock: adb there after an install, gone after a reboot with the
// cable in. USB storage mode keeps adb itself (init's `msc` block), so it is left alone, and
// USB-DAC's gadget is `audio_func,adb`.
//
// AND A GADGET THE PC NEVER CONFIGURED. Since usb_adb_enable_dev, Sony's manager rebuilds the
// gadget WITH adb, so "has adb" stopped meaning "reachable": 2026-10-26 it unbound and re-added
// both functions 6 ms apart (21.4 s into a boot), the PC never saw the disconnect, and the player
// stayed off the bus until a replug (dev_compose_adb's comment has the same failure from 10-11).
// So with the cable in, a mass_storage,adb gadget not CONFIGURED for 5 s gets the slow compose.
static void dev_adb_keepalive() {
    static long long next_try = 0, unconfigured_since = 0;
    if (g_msc_active || now_ms() < next_try) return;
    auto read_line = [](const char* path, char* out, size_t n) {
        out[0] = 0;
        if (FILE* fp = std::fopen(path, "r")) {
            if (!std::fgets(out, (int)n, fp)) out[0] = 0;
            std::fclose(fp);
        }
    };
    char f[96], st[32], online[8];
    read_line("/sys/class/android_usb/android0/functions", f, sizeof f);
    if (!f[0]) return;
    const bool has_adb = std::strstr(f, "adb") != nullptr;
    if (has_adb) {
        read_line("/sys/class/android_usb/android0/state", st, sizeof st);
        read_line("/sys/class/power_supply/usb/online", online, sizeof online);
        const bool lost = std::strstr(f, "mass_storage") && online[0] == '1' &&
                          std::strncmp(st, "CONFIGURED", 10) != 0;
        if (!lost) { unconfigured_since = 0; return; }
        if (!unconfigured_since) unconfigured_since = now_ms();
        if (now_ms() - unconfigured_since < 5000) return;
    }
    unconfigured_since = 0;
    next_try = now_ms() + 30000;
    clog_(has_adb ? "adb: cable in but the PC has not configured the gadget for 5 s — composing it "
                    "again, slowly enough to be seen (dev)"
                  : "adb: the gadget lost adb (a cable event on stock) — composing it again (dev)");
    run_watchdog_only("adb: keepalive (dev)", 10, dev_compose_adb);
}
#endif

#include "bt_debug_log.h"   // Bluetooth debug log

#include "contents_taken.h"   // /contents taken without us
// ── the library store's fingerprint ─────────────────────────────────────────────────────────────
//
// The rule itself is in src/db_sig.h, host-tested by tools/dbsig_selftest.cpp — it is the thing
// that decides whether music the user just copied onto the device is ever seen, and st_mtime alone
// was not enough to decide it (see that header for why).
static unsigned long long g_db_sig = 0;

static unsigned long long db_signature() {
    return cinder_db_signature("/db/MTPDB.dat", "/db/MTPDB.dat-wal", "/db/MTPDB.dat-journal");
}

void exit_usb_msc() {
    // Mirror of the entry: releasing the LUN and remounting /contents are both root-only, and the
    // helper does them in the one order that is safe — media released BEFORE the remount, so the
    // host and the kernel never hold the same vfat at once. It also falls back to mounting
    // /contents itself, because init's mount_msc1 is `oneshot` and will not re-run within a boot.
    int rc = std::system("/system/vendor/cinder/bin/cinder-msc off");
    if (rc != 0) {
        char m[128];
        std::snprintf(m, sizeof m, "usb-msc: cinder-msc off rc=%d", rc);
        clog_(m);
    }
    redirect_fds("/contents/cinderhome.log", O_WRONLY | O_CREAT | O_APPEND);
    g_msc_active = false;
    // splice the away-session log back in (cat writes to fd 1 = cinderhome.log again)
    std::system("cat /tmp/cinder_msc.log 2>/dev/null; rm -f /tmp/cinder_msc.log 2>/dev/null");
    // The PC may have rewritten anything under /contents while it held the volume, so any config
    // we cache from there is now suspect. Only cinder_viz.conf is cached; drop it.
    viz_conf_invalidate();
    // The player was released on the way in (see the ClosePlayer there); re-init so the next play
    // has a controller to talk to. Same shape as the FM handover's exit, and unconditional: it must
    // happen whether or not /contents came back, or a failed remount would also cost audio.
    cinder_audio_init("cinder");
    cinder_resume_rearm();   // the service lost the sequence with the player; ▶ hands it back
    if (contents_mounted()) {
        clog_("usb-msc: exited (/contents remounted; log restored)");
        library_reload_async();
        if (adv_on("own_index")) cinder_index_scan();   // new music from the PC (Phase 2)
        // Re-seed the watcher: this reload has already happened, and leaving the pre-MSC
        // signature in place would make the next poll do the whole ~3,500-track rebuild again.
        g_db_sig = db_signature();
        // ── ASK FOR A SCAN. This is the moment new music actually arrives. ──────────────────
        //
        // The DB reload above re-reads /db/MTPDB.dat, and that is NOT the same thing: MTPDB.dat is
        // written by Sony's MediaStoreService, so re-reading it after a transfer just re-reads a
        // store that has never heard of the album the user copied. Nothing in Cinder asked for a
        // scan except Settings ▸ Database, which meant "copy music over USB, then go and find a
        // settings row" — and if you did not know the row existed, the music simply never appeared.
        //
        // The campaign rather than one Scan(), for the reason recorded over RESCAN_MAX_ROUNDS: a
        // single scan stops well short of the tree. It is bounded and self-terminating, so on the
        // ordinary case where nothing was added it costs two quiet checks and stops.
        //
        // Deliberately NOT on the reclaim path (reclaim_contents): that undoes an unmount we did
        // not perform, with no transfer implied, and scanning the whole tree because a mount
        // flickered is not the same event at all.
        //
        // …BUT NEVER WITH THE CARD MISSING. The scanner rebuilds the store from what it can see,
        // and with /contents_ext unmounted it sees none of the card, so a scan now would record
        // every album on it as deleted. That is exactly the state an exFAT card was left in by the
        // vfat-only remount cinder-msc used to do, and a remount can still fail for reasons of its
        // own. The automatic scan waits for the card; Settings ▸ Database still scans on request.
        if (sd_card_present() && !sd_card_mounted()) {
            clog_("usb-msc: the SD card did NOT come back — skipping the automatic re-scan, which "
                  "would drop every album on it. Restart the player to remount the card, then run "
                  "Settings ▸ Database.");
        } else if (upg_stamp() != 0 && upg_stamp() != g_msc_upg) {
            // …NOR JUST BEFORE AN UPDATE. Sony's updater restarts the player seconds after the PC
            // lets go, and a scan cut off by a restart leaves an empty library (MTPDB). Music
            // copied in the same session waits for the next one, or for Settings ▸ Database.
            clog_("usb-msc: an update package was copied — skipping the automatic re-scan, which "
                  "the update's restart would cut off. Settings ▸ Database scans when wanted.");
        } else {
            clog_("usb-msc: the PC had the volume — asking MediaStore to re-scan for new music");
            run_guarded("usb-msc: rescan after transfer", 20, media_rescan);
            rescan_campaign_arm();
        }
        report_storage();   // the card's line in Settings ▸ Storage follows whatever just happened
    } else {
        clog_("usb-msc: exited but /contents did NOT remount within 5 s");
    }
}

// Take /contents back after somebody else took it. See the note on g_contents_gone for who does
// that and why nothing else notices. Deliberately NOT exit_usb_msc(): there is no session of ours
// to exit, no away-log to splice, and no gadget mode of ours to restore — the whole job is to undo
// an unmount we did not perform.
static void reclaim_contents() {
    int rc = std::system("/system/vendor/cinder/bin/cinder-msc off");
    // Re-point the log FIRST, whatever the helper said. Our fds have been writing into an inode
    // with no directory entry for as long as the mount has been gone: the bytes went somewhere, but
    // nothing can read them back, so every line explaining this outage was lost while it mattered
    // most. If the mount did come back, this is the moment the log becomes readable again.
    redirect_fds("/contents/cinderhome.log", O_WRONLY | O_CREAT | O_APPEND);
    char m[192];
    if (contents_mounted()) {
        g_contents_wait = CONTENTS_WAIT_MIN;
        std::snprintf(m, sizeof m,
                      "usb-msc: /contents was unmounted by something other than us — reclaimed it "
                      "(cinder-msc off rc=%d). Library and album art are back.", rc);
        clog_(m);
        // The PC may have rewritten anything under there, and the library was read from it.
        viz_conf_invalidate();
        library_reload_async();
        // cinder_db_open IS the full rebuild; re-seed the watcher so its next poll does not do
        // the whole ~3,500-track pass again for a reload that has already happened.
        g_db_sig = db_signature();
        // AND RE-OPEN THE SCROBBLER, for the same reason the log is re-pointed above. deferred_up
        // opens /contents/.scrobbler.log about eight seconds into a boot, which on a cabled boot is
        // BEFORE this reclaim runs — so it opened a file on the volume that was already detached,
        // and every play logged since went to an inode with no directory entry. Silent, and only
        // visible as a scrobble file that never grows. Measured 2026-09-01.
        // Through the same rule as the boot-time open, or a reclaim would quietly bring back the
        // duplicate writer that deferred_up stood down.
        scrobble_open_ours("usb-msc reclaim");
    } else {
        if (g_contents_wait < CONTENTS_WAIT_MAX) g_contents_wait *= 2;
        if (g_contents_wait > CONTENTS_WAIT_MAX) g_contents_wait = CONTENTS_WAIT_MAX;
        std::snprintf(m, sizeof m,
                      "usb-msc: /contents is unmounted and the reclaim did not take "
                      "(cinder-msc off rc=%d) — retrying in %ds", rc, g_contents_wait);
        clog_(m);
    }
}

#include "play_sequence.h"   // handing Up Next to PlayerService: a pick, an edit, a resume

static void zappin_arm_shell_handoff(const char* uri, bool restore, int target_ms) {
    if (!uri || !uri[0]) return;
    g_zappin_handoff.pending = true;
    g_zappin_handoff.restore = restore;
    g_zappin_handoff.target_ms = target_ms > 0 ? target_ms : 0;
    g_zappin_handoff.armed_ms = now_ms();
    std::strncpy(g_zappin_handoff.uri, uri, sizeof g_zappin_handoff.uri - 1);
    g_zappin_handoff.uri[sizeof g_zappin_handoff.uri - 1] = 0;
    g_np_poll_now = true;
}

static void zappin_arm_last_play_handoff(bool restore, int target_ms) {
    zappin_arm_shell_handoff(g_last_play_started_uri, restore, target_ms);
}

// Hand the pre-preview queue and bookmark back to PlayerService: the one way out of a preview
// sample the service still holds (Play after End, a transport press, a seek-bar drag). True when
// the restored queue is playing. On failure the shell keeps owning the sample, so the next Play
// tries again rather than playing the paused sample as if it were the user's music.
static bool zappin_restore_origin(const char* label) {
    // The origin supersedes any boot/FM/USB resume still armed: left in place, a later
    // Pause→Play would take it and replay that older snapshot.
    cinder_resume_cancel();
    g_zappin.active = false;
    g_zappin.waiting_uri = false;
    g_zappin.started = false;
    if (!cinder_zappin_prepare_normal_queue()) {
        cinder_toast_key("No playable music queue");
        return false;
    }
    const int resume_ms = cinder_play_position_ms();
    // A source change may already have released the hold (and put the bookmark back): then there
    // is nothing to confirm, and a confirmation poll would only spin until its timeout.
    const bool held = cinder_zappin_hold_active() != 0;
    if (!play_pending_sequence(label, PendingSequenceMode::RestoreAfterPreview)) {
        cinder_toast_key("No playable music queue");
        return false;
    }
    g_zappin.owns_sequence = false;
    if (held) zappin_arm_last_play_handoff(true, resume_ms);
    return true;
}

static bool zappin_start_candidate(int index) {
    if (!g_zappin.active || index < 0 || index >= g_zappin.count) return false;
    long long duration_ms = -1;
    int n = cinder_zappin_candidate(index, g_zappin.uri, sizeof g_zappin.uri,
                                    &g_zappin.object_id, &g_zappin.start_ms,
                                    &g_zappin.length_ms, &duration_ms, &g_zappin.source);
    if (n <= 0 || n >= (int)sizeof g_zappin.uri || !g_zappin.uri[0]) return false;
    // Unknown duration still receives the selected preview budget, measured by elapsed playing
    // time. A known remaining tail can shorten the clip; it can never lengthen it.
    if (g_zappin.length_ms < 0) g_zappin.length_ms = cinder_zappin_preview_ms();
    g_zappin.index = index;
    g_zappin.elapsed_ms = 0;
    g_zappin.started = false;
    g_zappin.waiting_uri = true;
    g_zappin.last_tick_ms = now_ms();
    g_zappin.waiting_since_ms = g_zappin.last_tick_ms;
    cinder_zappin_waiting();
    const char* uris[] = {g_zappin.uri};
    int rc = cinder_audio_play_tracks(uris, 1, 0);
    if (rc != 0) {
        std::fprintf(stderr, "[cinder] ZAPPIN: play candidate %d failed rc=%d\n", index, rc);
        g_zappin.waiting_uri = false;
        return false;
    }
    set_transport(true);
    g_np_poll_now = true;
    g_house_due = true;
    return true;
}

static void zappin_advance(bool forward, bool automatic = false) {
    if (!g_zappin.active) return;
    int next = cinder_zappin_advance(forward ? 1 : 0);
    if (next < 0) {
        if (automatic) {
            cinder_zappin_end();
            g_zappin.active = false;
            g_zappin.waiting_uri = false;
            g_zappin.started = false;
            set_transport(false);
            run_guarded("ZAPPIN: pause after the final sample", 8, []() { cinder_audio_pause(); });
            clog_("ZAPPIN: finite pass ended");
        }
        return;
    }
    int attempts = 0;
    while (next >= 0 && attempts < g_zappin.count) {
        ++attempts;
        if (zappin_start_candidate(next)) return;
        // This candidate failed synchronously; consume it once and keep scanning the finite pass.
        next = cinder_zappin_advance(1);
    }
    cinder_zappin_end();
    g_zappin.active = false;
    g_zappin.waiting_uri = false;
    g_zappin.started = false;
    set_transport(false);
    run_guarded("ZAPPIN: stop after unplayable candidates", 8, []() { cinder_audio_pause(); });
    cinder_toast_key("No playable music queue");
    clog_("ZAPPIN: stopped after unplayable candidates");
}

static void zappin_start() {
    // A new preview attempt must not inherit a stale ordinary-play polling request.
    g_zappin_handoff = ZappinHandoff{};
    g_zappin = ZappinShellState{};
    g_zappin.active = true;
    g_zappin.owns_sequence = true;
    g_zappin.generation = cinder_zappin_generation();
    g_zappin.count = cinder_zappin_candidate_count();
    int first = cinder_zappin_current_index();
    if (g_zappin.count <= 0 || first < 0) {
        cinder_zappin_abandon();
        g_zappin.active = false;
        g_zappin.owns_sequence = false;
        cinder_toast_key("No playable music queue");
        return;
    }
    // From here PlayerService holds samples and the way back is zappin_restore_origin(), which
    // restores the pre-preview queue itself. A boot/FM/USB resume still armed would otherwise be
    // taken by a later Pause→Play once the preview has handed back, replaying a stale snapshot.
    cinder_resume_cancel();
    if (!zappin_start_candidate(first)) zappin_advance(true, true);
}

static void zappin_cancel_for_action(int act) {
    switch (act) {
        case CINDER_ACT_NEXT: case CINDER_ACT_PREV:
        case CINDER_ACT_NEXT_ALBUM: case CINDER_ACT_PREV_ALBUM:
        case CINDER_ACT_REPEAT_CHANGED:
        case CINDER_ACT_ENTER_USB_MSC: case CINDER_ACT_EXIT_USB_MSC:
        case CINDER_ACT_USBDAC_LDAC: case CINDER_ACT_FM_POWER: case CINDER_ACT_RX_CHANGED:
        case CINDER_ACT_BOOT_TO_SONY_RX: case CINDER_ACT_BOOT_TO_STOCK:
        case CINDER_ACT_RESTART: case CINDER_ACT_POWER_OFF:
            // Releases the FFI hold at once and puts the pre-preview track and bookmark back, so
            // the resume re-armed on the way out of FM/USB (or flushed at power-off) is the user's.
            // owns_sequence is KEPT: if PlayerService still holds a sample, the next Play must
            // restore the queue rather than play the sample (zappin_restore_origin).
            cinder_zappin_abandon();
            g_zappin.active = false;
            g_zappin.waiting_uri = false;
            g_zappin.started = false;
            break;
        case CINDER_ACT_QUEUE_CHANGED:
            // Emitted by the FFI only for a shuffle/queue mutation that cancelled a RUNNING pass.
            // After End there is nothing to cancel: the paused sample stays owned and the next
            // Play restores. owns_sequence is cleared below only once the new queue has started.
            if (!g_zappin.active) break;
            g_zappin_internal_mutation_had_state = cinder_zappin_abandon_internal_mutation() != 0;
            g_zappin.active = false;
            g_zappin.waiting_uri = false;
            g_zappin.started = false;
            break;
        default: break;
    }
}

static void zappin_clear_stale_handoff_for_action(int act) {
    switch (act) {
        case CINDER_ACT_NEXT: case CINDER_ACT_PREV:
        case CINDER_ACT_NEXT_ALBUM: case CINDER_ACT_PREV_ALBUM:
        case CINDER_ACT_PLAY_INDEX: case CINDER_ACT_QUEUE_CHANGED:
        case CINDER_ACT_ENTER_USB_MSC: case CINDER_ACT_EXIT_USB_MSC:
        case CINDER_ACT_USBDAC_LDAC: case CINDER_ACT_FM_POWER: case CINDER_ACT_RX_CHANGED:
        case CINDER_ACT_BOOT_TO_SONY_RX: case CINDER_ACT_BOOT_TO_STOCK:
        case CINDER_ACT_RESTART: case CINDER_ACT_POWER_OFF:
            // These actions establish a different transport/source intent. Never let a later
            // Play retry an older queue after one of them. The FFI hold remains protective until
            // a new ordinary-play handoff is explicitly confirmed.
            if (g_zappin_handoff.pending)
                g_zappin_handoff = ZappinHandoff{};
            break;
        default: break;
    }
}


#include "fm_radio.h"   // FM radio and its long jobs

// Carry out a navigator action via the audio/effect shims. Volume goes to the configured
// backend (built-in CXD3778GF defaults, overridable by conf); play-by-index hands PlayerService
// a NodeTrackSequence built from the pending-play list the UI resolved.
// ── Library rescan: ask Sony's MediaStore to re-read the music tree ─────────────────────────
//
// This is the gap that made new music invisible. `/db/MTPDB.dat` is written by MediaStoreService;
// the stock Qt app is what used to ask it to rescan after a sync, and replacing that app meant
// nothing ever asked again. Measured 2026-08-30 before this existed: 7 albums / 68 tracks on the
// device and absent from the database, and 84 rows pointing at files that had been deleted.
//
// NO VTABLE SLOTS ARE GUESSED. libMediaStoreServiceClient.so exports all of this concretely, so the
// symbols below are bound by their exact mangled names (`nm -D`) rather than by re-declaring Sony's
// classes — a hand-written class has to reproduce the object LAYOUT as well as the name, and
// getting a member offset wrong writes through a live service while every symbol still resolves.
//
// WHY SetConfig FIRST. Scan() passes an EMPTY root string of its own, so where it scans comes
// entirely from the service's configuration — and in our process that configuration starts empty.
// Without it Scan returns 20 and does nothing; with it Scan returns 0 and the store is rewritten.
// Verified end to end on device: a planted album appeared (3424 -> 3425 audio rows) and its
// deletion was picked up on the next scan (3425 -> 3424).
//
// The values are the device's real content layout — /data/mnt/{internal,external,external1,limited}
// are the symlinks prepare_contentroot.sh makes, and MUSIC/LEARNING are the category directories
// the database's own parent-0 rows use. Overridable, because a different model could differ and an
// assumption baked into a binary is not one anybody can fix in the field.
class IMediaStoreService;   // opaque: `P18IMediaStoreService` in the mangling is a GLOBAL-scope class
extern "C" {
void* ms_get_instance()
    asm("_ZN3pst8services10mediastore17MediaStoreService11GetInstanceEv");
void  ms_set_config3(void* self, const void* a, const void* b, const void* c, const void* dirs)
    asm("_ZN3pst8services10mediastore17MediaStoreService9SetConfigERKNSt3__112basic_stringIcNS3_11char_traitsIcEENS3_9allocatorIcEEEESB_SB_RKNS3_6vectorIS9_NS7_IS9_EEEE");
void* ms_scanner_ctor(void* self, void* store)
    asm("_ZN3pst8services12mediascanner12MediaScannerC1EP18IMediaStoreService");
int   ms_scanner_scan(void* self, void* listener, int lang)
    asm("_ZN3pst8services12mediascanner12MediaScanner4ScanEPNS1_21IMediaScannerListenerENS_12mediascanner10language_tE");
void  ms_scanner_cancel(void* self)
    asm("_ZN3pst8services12mediascanner12MediaScanner6CancelEv");
}

// Defaults, overridable by /contents/cinder_mediastore.conf (db=, root=, extra=, dirs=).
static char g_ms_db[128]    = "/db/MTPDB.dat";
static char g_ms_root[128]  = "/data/mnt/";
static char g_ms_extra[128] = "";
static char g_ms_dirs[256]  = "MUSIC,LEARNING";
static bool g_ms_read = false;

static void load_mediastore_cfg() {
    g_ms_read = true;
    FILE* f = std::fopen("/contents/cinder_mediastore.conf", "r");
    if (!f) {
        bool any = adv_value("mediastore_db", g_ms_db, sizeof g_ms_db);
        any |= adv_value("mediastore_root", g_ms_root, sizeof g_ms_root);
        any |= adv_value("mediastore_extra", g_ms_extra, sizeof g_ms_extra);
        any |= adv_value("mediastore_dirs", g_ms_dirs, sizeof g_ms_dirs);
        if (any) clog_("mediastore: applied mediastore_* from cinder_advanced.conf");
        return;
    }
    char line[320];
    while (std::fgets(line, sizeof line, f)) {
        if (line[0] == '#' || line[0] == '\n') continue;
        char* eq = std::strchr(line, '='); if (!eq) continue; *eq = 0;
        char* k = line; char* v = eq + 1;
        char* nl = std::strpbrk(v, "\r\n"); if (nl) *nl = 0;
        if      (!std::strcmp(k, "db"))    std::strncpy(g_ms_db,    v, sizeof g_ms_db - 1);
        else if (!std::strcmp(k, "root"))  std::strncpy(g_ms_root,  v, sizeof g_ms_root - 1);
        else if (!std::strcmp(k, "extra")) std::strncpy(g_ms_extra, v, sizeof g_ms_extra - 1);
        else if (!std::strcmp(k, "dirs"))  std::strncpy(g_ms_dirs,  v, sizeof g_ms_dirs - 1);
    }
    std::fclose(f);
    clog_("mediastore: applied /contents/cinder_mediastore.conf");
}

// ── The rescan CAMPAIGN ─────────────────────────────────────────────────────────────────────────
//
// ONE Scan() IS NOT A SCAN OF THE LIBRARY. Measured on device 2026-09-01 (cinderhome.log.1):
//
//     boot                        2560 tracks, 256 albums
//     Settings ▸ Database  rc=0   2569 tracks, 258 albums     (+9,   +2)
//     Settings ▸ Database  rc=0   2727 tracks, 268 albums     (+158, +10)
//
// Two presses, two accepted scans, and the store grew by a different amount each time. It stopped
// at 2727 because nobody pressed a third time — and 696 tracks in 70 whole SD-card album folders
// were still missing from the DB, which is the "some albums not being detected" report. The folders
// are missing ALL-OR-NOTHING (70 fully absent, 0 partial), which is what an interrupted walk looks
// like rather than a tag or codec problem: the tracks it did index are indexed correctly.
//
// So the fix is not a different call, it is not giving up after one: keep asking until the store
// stops changing. `db_signature()` is already the project's answer to "did the store change" — the
// housekeeping watcher uses it to decide when to reload — so the campaign is driven by the same
// signal rather than by a new count nobody else needs.
//
// BOUNDED, on purpose. A scan is IO on the whole music tree, and an unbounded retry against a
// store that never settles is a device that never sleeps. Twelve rounds at 10 s is about two
// minutes of effort for a user-initiated action, and the budget is the thing standing between
// "keeps trying" and "spins forever".
//
// DEVICE-UNVERIFIED as to WHY one Scan() stops early — whether Sony's scanner is deliberately
// incremental, budgeted, or cut short is not established, and the NULL listener means it cannot
// tell us. What is device-verified is the table above: repeating the call keeps finding tracks.
// The campaign's state and budget live UP with the MSC block, because exit_usb_msc() arms the
// campaign too and sits ~500 lines above here. See "The rescan CAMPAIGN state" there.

// Non-capturing so it converts to run_guarded's plain function pointer.
static void media_rescan() {
    if (!g_ms_read) load_mediastore_cfg();
    void* svc = ms_get_instance();
    if (!svc) { clog_("rescan: MediaStoreService unavailable"); return; }
    // MediaScanner's ctor wants the INNER binder proxy, not the singleton. Read off the singleton at
    // +4, which is where Sony's own Scan() fetches the object it makes the call through — taken
    // from the disassembly rather than assumed, and checked for NULL because a service still coming
    // up would otherwise be dereferenced.
    void* proxy = *reinterpret_cast<void**>(reinterpret_cast<char*>(svc) + 4);
    if (!proxy) { clog_("rescan: MediaStore proxy not up yet — try again in a moment"); return; }

    std::string a(g_ms_db), b(g_ms_root), c(g_ms_extra);
    std::vector<std::string> dirs;
    for (const char* p = g_ms_dirs; *p; ) {
        const char* comma = std::strchr(p, ',');
        if (comma) { dirs.push_back(std::string(p, (size_t)(comma - p))); p = comma + 1; }
        else { dirs.push_back(std::string(p)); break; }
    }
    ms_set_config3(svc, &a, &b, &c, &dirs);

    // 64 bytes for a 16-byte object (vptr, store, listener, listener — read from the ctor), zeroed
    // first so a firmware whose MediaScanner carries more state writes into slack rather than off
    // the end.
    unsigned long long scanner[8];
    std::memset(scanner, 0, sizeof scanner);
    ms_scanner_ctor(scanner, proxy);
    // NULL listener, deliberately: Sony's OnProgress/OnFinished both `cbz` it before use, so this is
    // an explicitly handled case, and the library reload is driven by the db_signature watcher in
    // the housekeeping block rather than by a callback. That keeps the scan's completion path the
    // same one a scan started by anything else already takes.
    const int rc = ms_scanner_scan(scanner, nullptr, 0);
    char m[96];
    std::snprintf(m, sizeof m, "rescan: MediaScanner::Scan rc=%d (0 = accepted; 20 = not configured)", rc);
    clog_(m);
}

// Stop whatever scan MediaStoreService is running. Sony's Cancel() sends an empty request (no scan
// id: disassembled 11-10), so it reaches a scan this object did not start. NEEDED BEFORE USB
// STORAGE: a scan accepted a moment earlier keeps running after /contents and the card are handed
// to the PC, sees no files, and records every track as deleted. Measured 11-10: Scan() at 996.5 s,
// USB storage at 997.2 s, library 4,769 tracks -> 0 on exit.
static void media_scan_cancel() {
    void* svc = ms_get_instance();
    void* proxy = svc ? *reinterpret_cast<void**>(reinterpret_cast<char*>(svc) + 4) : nullptr;
    if (!proxy) return;
    unsigned long long scanner[8];
    std::memset(scanner, 0, sizeof scanner);
    ms_scanner_ctor(scanner, proxy);
    ms_scanner_cancel(scanner);
    // Let a scan that was mid-write finish its current write before the volumes go: wait for the
    // store's file to stop moving, at most 3 s.
    unsigned long long prev = 0;
    for (int i = 0; i < 6; ++i) {
        const unsigned long long sig =
            cinder_db_signature("/db/MTPDB.dat", "/db/MTPDB.dat-wal", "/db/MTPDB.dat-journal");
        if (i && sig == prev) break;
        prev = sig;
        usleep(500000);
    }
    clog_("usb-msc: asked MediaStore to cancel any scan in progress");
}

// ── Soundscapes ──────────────────────────────────────────────────────────────────────────────────
// Menu ▸ Soundscapes (docs/SPEC_soundscapes.md). The sound is made as it plays by soundscape.h —
// noise and short random events, nothing recorded, nothing looped — and reaches the ears three ways:
//
//   * OVER LIBRARY MUSIC: libcinder_mono.so, inside Sony's SoundServiceFw, mixes it into the jack
//     and the Bluetooth stream. This file only tells it what to play: /tmp/cinder_ambient,
//     "<sound> <gain x1000>", rewritten when anything changes. The gain is the "with music" level
//     while music plays and the "on its own" level otherwise.
//   * OVER CINDER'S OWN STREAMS: the LDAC pump mixes it into USB-DAC -> LDAC and FM -> Bluetooth.
//   * ON ITS OWN: with nothing playing, the soundscape player below opens the output itself — the
//     jack PCM, or the transmitter's socket when headphones are linked (the FM -> Bluetooth path,
//     with generated audio instead of the radio).
//
// THE ONE RULE: the soundscape player never holds the output when music wants it. Everything that
// starts music calls ambient_yield_for_music() first, which stops the player and WAITS (300 ms at
// most) until it has let go; ambient_tick() then keeps it stopped while music plays. A player that
// held hw:0,4 when SoundServiceFw opened it would make the music fail to start.
static volatile sig_atomic_t g_amb_run = 0, g_amb_alive = 0;        // the jack player
static volatile sig_atomic_t g_amb_bt_run = 0, g_amb_bt_alive = 0;  // the Bluetooth player
static volatile sig_atomic_t g_amb_bt_streamed = 0;                 // …got past the handshake
static volatile sig_atomic_t g_amb_route = 0;   // what a running player reports (route codes, cinder.h)
static bool g_amb_bt_source_held = false;       // SetCurrentSource(true) is ours to take back

// ── WHAT IS AUDIBLE, ASKED IN ONE PLACE ─────────────────────────────────────────────────────────
// Five things can be making sound, and every "is this player idle?" decision has to count all of
// them: the codec's standby, stage 1 and stage 2, auto power-off, Bluetooth auto off. Until
// 2026-10-04 each site carried its own copy of the test, and the copies knew about library music,
// the Bluetooth receiver and a soundscape — NOT the FM radio and NOT USB-DAC. So with the screen off
// a radio station or a PC's audio was "silence": the codec was sent to standby under it after 30 s
// and the player could switch itself off mid-programme.
//
//   library   g_playing is intent; the service has to agree (see the codec-standby note)
//   receiver  a phone or PC playing through the jack
//   radio     the tuner is powered — an analogue path, no stream of ours is open
//   usb-dac   the host has opened a stream since DAC mode was entered
//   ambient   a soundscape on its own, jack or Bluetooth
// Internet radio is playing (its thread is out). Declared here for audible_now; the player is
// with the soundscape block.
static volatile sig_atomic_t g_radio_alive = 0;
// The AirPlay receiver has the output open (its block is beside the radio's).
static volatile sig_atomic_t g_ap_out_open = 0;
struct Audible {
    bool library, receiver, radio, usb_dac, ambient, net;
    bool any() const { return library || receiver || radio || usb_dac || ambient || net; }
    // Sources that must hold the SoC out of stage 1. Library music and a soundscape have run under
    // it (jack and Bluetooth, 2026-09-28 and 10-04). The radio is an analogue path through the codec
    // and USB-DAC has the gadget streaming, and neither has been through the early-suspend chain.
    // Internet radio also needs the Wi-Fi link awake, which early suspend has never been run with.
    // The Bluetooth receiver was let through from the day it shipped and it should not have been
    // (#64): off the cable, with the screen dark, an iPhone's stream stuck, looped and then hung the
    // close (2026-12-11, `early suspend` 6 s before the owner woke it to get out). Sony's receive
    // path has never been shown to survive stage 1, so it is on this list until it is.
    bool unproven_in_stage1() const { return receiver || radio || usb_dac || net; }
};
static Audible audible_now() {
    Audible a;
    a.library  = g_playing && cinder_audio_is_playing() != 0;
    a.receiver = g_rx_active;
    a.radio    = g_fm_on;
    a.usb_dac  = g_uac_playing;
    a.ambient  = g_amb_alive || g_amb_bt_alive;
    a.net      = g_radio_alive || g_ap_out_open;
    return a;
}
static long long g_amb_hold_until = 0;               // a yield keeps the player off this long
static long long g_amb_bt_retry_at = 0;              // a failed Bluetooth start waits before the next
static int g_amb_written_sound = -1, g_amb_written_milli = -1, g_amb_route_sent = -1;

static uint32_t amb_seed() {
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (uint32_t)ts.tv_nsec ^ ((uint32_t)ts.tv_sec << 10) ^ ((uint32_t)getpid() << 22);
}

// The line for the shim. Written to a temporary name and renamed, so the shim can never read half
// of it; skipped when nothing changed, so the 1 Hz tick costs a compare.
static void amb_write_control(int sound, int milli) {
    if (sound == g_amb_written_sound && milli == g_amb_written_milli) return;
    char line[32];
    const int n = std::snprintf(line, sizeof line, "%d %d\n", sound, milli);
    const int fd = ::open("/tmp/cinder_ambient.tmp", O_WRONLY | O_CREAT | O_TRUNC | O_CLOEXEC, 0644);
    if (fd < 0) return;
    const bool ok = n > 0 && ::write(fd, line, (size_t)n) == (ssize_t)n;
    ::close(fd);
    if (!ok || ::rename("/tmp/cinder_ambient.tmp", "/tmp/cinder_ambient") != 0) return;
    g_amb_written_sound = sound;
    g_amb_written_milli = milli;
    char m[96];
    std::snprintf(m, sizeof m, "soundscape: %d at %d/1000 for the sound service", sound, milli);
    clog_(m);
}

// Is music playing, by our intent first (a press is honoured at once) and then by the service?
static bool amb_music_on() {
    return g_playing && (now_ms() - g_transport_at < TRANSPORT_GRACE_MS || cinder_audio_is_playing() != 0);
}

// Render the soundscape into `buf` (S16 stereo) at the current "on its own" level, or fade it out
// when `stopping`. Returns false once it has faded to nothing.
static bool amb_fill(ss_state* st, short* buf, unsigned frames, unsigned rate) {
    ss_set(st, (int)g_amb_want_sound, (float)g_amb_milli_alone / 1000.0f);
    if (!ss_active(st)) return false;
    std::memset(buf, 0, (size_t)frames * 4);
    ss_mix(st, (uint8_t*)buf, frames, SS_FMT_S16_LE, 2, rate);
    return true;
}

// ON ITS OWN, through the headphone jack. hw:0,4 is the stock path and hw:0,0 the hi-res one Walkman
// One's signatures use; either reaches the headphones, and nothing else is playing. -EBUSY means
// Sony's sound service still holds the PCM after a pause: wait and try again, never fight for it.
static void* amb_jack_thread(void*) {
    g_amb_alive = 1;
    ss_state st;
    ss_init(&st, amb_seed());
    static short buf[480 * 2];
    bool said_busy = false;
    while (g_amb_run) {
        snd_pcm_t* pcm = nullptr;
        const char* dev = nullptr;
        int rc = -ENODEV;
        for (const char* d : { "hw:0,4", "hw:0,0" }) {
            rc = g_alsa.open(&pcm, d, /*PLAYBACK*/0, 0);
            if (rc >= 0) { dev = d; break; }
            if (rc == -EBUSY) break;
        }
        if (rc < 0) {
            g_amb_route = rc == -EBUSY ? 6 : 7;
            if (!said_busy) {
                char m[160];
                std::snprintf(m, sizeof m, "soundscape: cannot open the jack (%s)%s", alsa_err(rc),
                              rc == -EBUSY ? " — the sound service still holds it; waiting" : "");
                clog_(m);
                said_busy = true;
            }
            for (int i = 0; i < 20 && g_amb_run; i++) usleep(100000);
            continue;
        }
        unsigned rate = 44100;
        rc = g_alsa.set_params(pcm, /*S16_LE*/2, /*RW_INTERLEAVED*/3, 2, rate, 1, 100000);
        if (rc < 0) { rate = 48000; rc = g_alsa.set_params(pcm, 2, 3, 2, rate, 1, 100000); }
        if (rc < 0) {
            char m[96];
            std::snprintf(m, sizeof m, "soundscape: %s refused S16 stereo at 44.1/48 kHz (%s)", dev, alsa_err(rc));
            clog_(m);
            g_alsa.close(pcm);
            g_amb_route = 7;
            for (int i = 0; i < 50 && g_amb_run; i++) usleep(100000);
            continue;
        }
        {
            char m[96];
            std::snprintf(m, sizeof m, "soundscape: playing on its own through %s at %u Hz", dev, rate);
            clog_(m);
        }
        said_busy = false;
        g_amb_route = 2;
        const unsigned chunk = rate / 100;   // 10 ms: a stop is heard within a buffer or two
        bool faded = false;
        while (g_amb_run) {
            if (!amb_fill(&st, buf, chunk, rate)) { faded = true; break; }
            const long w = g_alsa.writei(pcm, buf, chunk);
            if (w == -EPIPE || w == -ESTRPIPE || w == -EINTR) { g_alsa.prepare(pcm); continue; }
            if (w < 0) {
                char m[96];
                std::snprintf(m, sizeof m, "soundscape: jack write failed (%s) — reopening", alsa_err((int)w));
                clog_(m);
                break;
            }
        }
        if (g_alsa.drop) g_alsa.drop(pcm);   // a yield is immediate: what is queued is discarded
        g_alsa.close(pcm);
        if (faded) break;                    // switched off and faded out: finished
    }
    clog_("soundscape: the jack is free");
    g_amb_route = 0;
    g_amb_run = 0;
    g_amb_alive = 0;
    return nullptr;
}

// ON ITS OWN, over Bluetooth: the FM -> Bluetooth bridge with generated audio for the radio. It is
// a bridge in every sense the others check — it sets g_ldac_alive, so USB-DAC and FM wait for it to
// yield, and they make it yield.
static void* amb_bt_thread(void*) {
    g_ldac_alive = 1;
    g_amb_bt_alive = 1;
    g_amb_bt_streamed = 0;
    ss_state st;
    ss_init(&st, amb_seed() ^ 0x5BD1E995u);
    const unsigned rate = 44100;
    const int fd = ldac_connect_socket(rate, 2);
    if (fd < 0) {
        clog_("soundscape: no transmitter socket — staying silent over Bluetooth for now");
        g_amb_route = 7;
    } else {
        clog_("soundscape: playing on its own over Bluetooth");
        g_amb_route = 3;
        g_amb_bt_streamed = 1;
        static short buf[512 * 2];
        while (g_ldac_run && g_amb_bt_run) {
            if (!amb_fill(&st, buf, 512, rate)) break;
            size_t want = sizeof buf;
            const unsigned char* p = (const unsigned char*)buf;
            bool broken = false;
            while (want && !broken) {
                // send(MSG_NOSIGNAL): see ldac_pump for the SIGPIPE that once killed the Home app.
                const ssize_t w = send(fd, p, want, MSG_NOSIGNAL);
                if (w < 0) {
                    if (errno == EINTR) continue;
                    clog_("soundscape: the transmitter closed the socket");
                    broken = true;
                    break;
                }
                p += w;
                want -= (size_t)w;
            }
            if (broken) break;
        }
        ::close(fd);
    }
    g_amb_bt_alive = 0;
    g_amb_bt_run = 0;
    g_ldac_run = 0;
    g_ldac_alive = 0;
    return nullptr;
}

static void amb_spawn(void* (*fn)(void*)) {
    pthread_attr_t at;
    pthread_attr_init(&at);
    pthread_attr_setdetachstate(&at, PTHREAD_CREATE_DETACHED);
    pthread_attr_setstacksize(&at, 128 * 1024);   // an ss_state is 6 KB; nothing deep below it
    pthread_t th;
    if (pthread_create(&th, &at, fn, nullptr) != 0) {
        clog_("soundscape: pthread_create FAILED");
        if (fn == amb_jack_thread) g_amb_run = 0;
        else { g_amb_bt_run = 0; g_ldac_run = 0; }
    }
    pthread_attr_destroy(&at);
}

// A Sony call from here may already be under a guard — ambient_yield_for_music runs inside
// play_pending_sequence's — and the guard's jump buffer does not nest. Under one, call straight
// through (that guard covers it); otherwise take our own.
static void amb_guarded(const char* what, void (*fn)()) {
    if (g_in_guard) fn();
    else run_guarded(what, 6, fn);
}

// SetCurrentSource on the framework thread, as ldac_start does.
static bool g_amb_source_want = false;
static void amb_bt_source(bool on) {
    g_amb_source_want = on;
    amb_guarded("soundscape: SetCurrentSource", []() {
        enum { VIDX_SetCurrentSource = 12 };
        void* x = bt_xmit();
        if (!x) return;
        bool v = g_amb_source_want;
        typedef int (*fnb)(void*, const bool*);
        ((fnb)bt_slot(x, VIDX_SetCurrentSource))(x, &v);
    });
    g_amb_bt_source_held = on;
}

static void amb_bt_start() {
    if (g_ldac_alive) return;                       // a USB-DAC or FM bridge owns the socket
    amb_guarded("soundscape: codec", apply_bt_codec);
    amb_bt_source(true);
    g_ldac_run = 1;
    g_amb_bt_run = 1;
    amb_spawn(amb_bt_thread);
}

static void radio_yield(const char* why);
static void airplay_yield();
void ambient_yield_for_music() {
    radio_yield("Stopped: other audio started");
    airplay_yield();
    const bool had = g_amb_alive || g_amb_bt_alive;
    if (g_amb_alive) g_amb_run = 0;
    if (g_amb_bt_alive) { g_amb_bt_run = 0; g_ldac_run = 0; }
    for (int i = 0; i < 60 && (g_amb_alive || g_amb_bt_alive); i++) usleep(5000);
    if (g_amb_bt_source_held && !g_amb_bt_alive) amb_bt_source(false);
    // Hold off long enough for the music to be seen playing; if it never starts, the player
    // comes back after this.
    g_amb_hold_until = now_ms() + 4000;
    if (had) clog_(g_amb_alive || g_amb_bt_alive ? "soundscape: yield TIMED OUT — the player still holds the output"
                                                 : "soundscape: the output is free for the music");
}

// Decide, on the render thread: what the shim is told, whether the soundscape player should run and
// where, and what the page's strip says. Called once a second from housekeeping and on every
// Soundscapes change.
// Can the shell play to the jack at all? Asked ONCE: alsa_load() logs every failed dlopen, and this
// tick runs every second — a player without libasound would write two log lines a second to flash.
static bool amb_can_play_jack() {
    static int ok = -1;
    if (ok < 0) ok = alsa_load() && g_alsa.writei ? 1 : 0;
    return ok == 1;
}


#include "net_radio.h"   // internet radio, HLS

#include "decoders.h"   // decoders and the radio/DLNA/AirPlay output


// ── Transport presses are QUEUED, not carried out where they are decoded ─────────────────────
//
// REPORTED: the player goes unresponsive after skipping several tracks in quick succession — and
// keeps skipping on its own for seconds after the last press.
//
// The cause is not in any one call, it is in WHERE the call was made. `carry_out` runs on the
// render thread, and every transport action inside it is a synchronous Sony IPC: the client
// proxies are asynchronous underneath and the reply is delivered by the Framework pump on another
// thread (cinder-audio/src/player_shim.cpp), so a skip costs a real round trip, not an event. That
// call used to be made from INSIDE input_pump's evdev drain loop — the `for (;;)` that keeps
// reading a node while each read comes back full. So:
//
//   * the drain blocked for the whole round trip, once per press;
//   * the panel kept streaming position frames the entire time, because a finger is still on the
//     glass, so the next read came back full again and the loop went round again;
//   * and the loop therefore did not end when the events did — it ended when the user did.
//
// Everything below input_pump in the frame loop is starved for that whole window: the paint, the
// now-playing poll, the sleep timer, the idle screen-off, the auto power-off, the jack watch, the
// USB-host debounce. Measured off-device (cinder-home/harness, `rapid-skip-touch`, modelling the
// round trip at 400 ms): forty taps in four seconds left the app still issuing skips THIRTEEN
// SECONDS after the last one, with housekeeping having run once in fifteen seconds instead of
// fifteen times. That is the report, exactly.
//
// The rocker already had this right and had it for the same reason: a volume press does not call
// carry_out where it is decoded, it sets `g_vol_btn` and lets `vol_repeat_tick()` apply it once per
// frame, after the drain. Transport now works the same way, with one addition — the pending steps
// are NET. Pressing ▷▷ five times and ◁ twice is three steps forward, which is what the buttons
// say, and it costs three round trips rather than seven.
//
// The cap is the other half. Without it a burst is still honoured in full, one step per frame, and
// the music carries on moving long after the thumb stopped — the part of the report that reads as
// the device having a mind of its own. Eight steps is about 3 s of catching up at the measured
// round-trip cost, which is the edge of what still feels like a response; past that the presses are
// dropped deliberately rather than banked. It is above anything a user does while WATCHING the
// screen, and only a burst aimed at a UI that had stopped answering can reach it.
static int g_skip_pending = 0;    // net track steps owed: + forward, − back
static int g_group_pending = 0;   // same, for album/group steps
// FIVE, not eight. Asked for directly after a device freeze, and it is the right number for a
// reason the original note missed: the cap is not just about how long the player keeps moving
// after the thumb stops, it is about how much UNINTERRUPTIBLE work one burst can commit the render
// thread to. Each step is a Sony round trip the frame loop cannot abandon once started, so the cap
// times the round trip is the worst case the UI can owe — 8 x ~400 ms is over three seconds, and
// five is two. Below anything a person does deliberately while watching the screen.
static const int TRANSPORT_PENDING_MAX = 5;

static void queue_transport(int* slot, int step) {
    *slot += step;
    if (*slot > TRANSPORT_PENDING_MAX) *slot = TRANSPORT_PENDING_MAX;
    if (*slot < -TRANSPORT_PENDING_MAX) *slot = -TRANSPORT_PENDING_MAX;
}

// Every action decoded inside the drain goes through here. Transport steps are banked; everything
// else keeps its immediate path, because nothing else is a control a thumb can fire twenty times a
// second — a settings toggle or a modal answer costs one round trip per deliberate gesture, and
// deferring those would only add a frame of latency to them.
static void carry_out_input(int act) {
    if (g_zappin.owns_sequence && (act == CINDER_ACT_NEXT || act == CINDER_ACT_PREV
        || act == CINDER_ACT_NEXT_ALBUM || act == CINDER_ACT_PREV_ALBUM)) {
        carry_out(act); // do not bank steps against the one-URI preview sequence
        return;
    }
    switch (act) {
        // THE BANKED STEPS BELONG TO THE SEQUENCE THAT WAS PLAYING WHEN THEY WERE PRESSED. Picking
        // a track, or committing a queue edit, replaces that sequence outright — so anything still
        // owed is owed against something that no longer exists. Left standing, the backlog fires
        // straight after the new sequence starts and skips off the track the user just chose: they
        // tapped a song and the player walked away from it. Reachable in the ~3 s a full backlog
        // takes to drain, which is long enough to mash the skip button and then pick something.
        case CINDER_ACT_PLAY_INDEX:
        case CINDER_ACT_QUEUE_CHANGED:
            g_skip_pending = 0; g_group_pending = 0;
            carry_out(act); return;
        case CINDER_ACT_NEXT:       queue_transport(&g_skip_pending,  1); return;
        case CINDER_ACT_PREV:       queue_transport(&g_skip_pending, -1); return;
        case CINDER_ACT_NEXT_ALBUM: queue_transport(&g_group_pending,  1); return;
        case CINDER_ACT_PREV_ALBUM: queue_transport(&g_group_pending, -1); return;
        default: carry_out(act);
    }
}

// One step per frame, after the drain — so the loop paints, polls and reads input BETWEEN steps
// instead of after all of them. Track steps go first: an album step is the coarser gesture and can
// wait a frame, and interleaving the two would be incoherent.
// A SKIP STARTS A TRACK, and until now nothing told the screen so. `play_pending_sequence` — the
// path a tap in the Library takes — ends by setting g_np_poll_now and g_house_due, with the note
// "so a freshly-started track reaches the screen in one frame rather than up to a second later".
// NextTrack/PrevTrack start a track just as much, and set neither: the new title, artist and cover
// only appeared when the ~1 Hz housekeeping happened to come round AND the listener had moved,
// which is most of "loading the next song once skipped takes much longer".
//
// Only once the backlog is EMPTY. Forcing a housekeeping pass per step would spend an extra round
// trip apiece on tracks the user is skipping straight past and never sees — the whole point of the
// queue is that only the last one matters.
static void transport_settled() {
    if (g_skip_pending != 0 || g_group_pending != 0) return;
    g_np_poll_now = true;
    g_house_due = true;
}

static void transport_tick() {
    // A backlog aimed at a client that has just been unwound is the worst thing to replay into it:
    // it is several more calls, immediately, through the object the recovery broke. Drop it. The
    // presses are gone either way — the alternative is not "they work later", it is a crash.
    if (g_ipc_poisoned) { g_skip_pending = 0; g_group_pending = 0; return; }
    if (g_skip_pending == 0 && g_group_pending == 0) return;
    if (worker::busy()) return;   // the last step is still running: the rest stays banked, and nets out
    // A SKIP IS A TRANSPORT PRESS, and the pump has to be told. `apply_pump_interval` decides how
    // fast the Framework pump spins, and with the panel dark it drops to 250 ms unless a transport
    // press landed recently — which it judges by `g_transport_at`, a stamp only `set_transport`
    // writes, and neither skip path calls it. So every skip made with the screen off waited up to a
    // quarter of a second for its own reply, in the state (pocket, side button) where skipping is
    // most of what the buttons are for. Stamped here and applied immediately, ahead of the call
    // that needs it, rather than at the next 1 Hz housekeeping tick.
    //
    // ONLY WHEN THE PANEL IS DARK. Lit, apply_pump_interval already returns 20 ms whatever the
    // stamp says, so writing it buys nothing there — and it is not free: poll_now_playing holds
    // g_playing at OUR intent for TRANSPORT_GRACE_MS after the stamp, so stamping once a frame
    // through a burst suppressed the service's own view of whether it is still playing for the
    // whole burst and three seconds past it. A queue that ended mid-burst then kept the transport
    // glyph lying about it. Dark is the only state where the stamp changes the pump's rate, so it
    // is the only state that pays for it.
    if (!g_screen_on) {
        g_transport_at = now_ms();
        apply_pump_interval();
    }
    // NO EXTRA PAINT HERE, and this is load-bearing. Painting the step before blocking for it
    // sounds free — the navigator has already moved, so the frame is one the user could have had
    // 400 ms earlier — and it CRASHED THE DEVICE. cinder_render_tick() returns when a frame is
    // SUBMITTED, not presented: the present runs on its own thread, and a submit with the queue
    // full waits on a condition variable. The frame loop already calls it once per iteration, so
    // adding a second call inside input_pump means two submits per frame — and through a skip
    // burst, where each step also spends ~400 ms in a Sony round trip, the presenter falls behind
    // and the second submit is the one that waits. Measured on device 2026-09-01: a long run of
    // skips wedged the render thread in std::condition_variable::wait, the per-frame alarm(8)
    // fired UNGUARDED, and the app took the _exit(42) path — bad-boot counter latched, next boot
    // to stock. The backtrace named it exactly:
    //     pthread_cond_wait <- std::__1::condition_variable::wait
    // The frame loop's own paint, one line after input_pump returns, is the whole budget there is.
    if (g_skip_pending != 0) {
        const int step = g_skip_pending > 0 ? 1 : -1;
        g_skip_pending -= step;
        carry_out(step > 0 ? CINDER_ACT_NEXT : CINDER_ACT_PREV);
        transport_settled();
        return;
    }
    const int step = g_group_pending > 0 ? 1 : -1;
    g_group_pending -= step;
    carry_out(step > 0 ? CINDER_ACT_NEXT_ALBUM : CINDER_ACT_PREV_ALBUM);
    transport_settled();
}

// ── the drag-to-seek half of the same defect ─────────────────────────────────────────────────
//
// `scrub_carry` and the release seek are Sony round trips too — the seek is ~700 ms, and MEASURED
// 2026-07-28 that is almost entirely two ChangePlayState calls (pause 190-254 ms, play 440-503 ms;
// the SeekTime between them is 7-35 ms). Both were called from touch handling, which runs INSIDE
// input_pump's evdev drain — exactly where the skip used to be, and wrong for exactly the same
// reason: a finger on the glass keeps the node full for as long as the app is blocked, so the
// drain's short-read exit is never reached.
//
// The bound added to the drain loop caps how long that can go on, but it does not stop the frame
// loop being stopped for the round trip itself. So these are banked the same way the transport
// steps are and applied by `scrub_tick()` after the drain. There is nothing to make net or cap:
// a drag produces one live value and one final one, and the throttle below already coalesces the
// live ones. Deferring to the end of the frame is itself the coalescing — a frame with eight
// motion events now costs ONE apply instead of eight.
static bool g_scrub_apply_pending = false;  // a slider/rail value is waiting to be applied
// g_seek_pending_ms (the release seek target) is declared above carry_out, which banks one too.
static int  g_seek_do_ms = 0;               // arg for the guarded call (run_guarded takes no captures)

static void seek_do_fn();
#include "dev_channel.h"   // dev command channel

#include "battery_vitals.h"   // battery detail, vital signs

#include "alarm_stop.h"   // alarm, stop after this song

// ── the render+input worker (Option-B) ──────────────────────────────────────────────────────
// Runs everything the (blocked) easel pump would have: paint, stop the boot-anim overlay, the
// deferred DB/PlayerService/adb init, touch + button input, and periodic housekeeping — at ~60fps
// on its own thread. Mirrors the (now-dead) `pump` lambda body; SIGALRM is delivered to THIS thread.
void* render_driver(void*) {
    // This thread owns the watchdog now — UNBLOCK SIGALRM (render_up blocked it on the stuck main
    // thread). The per-frame alarm(8) and run_guarded (in deferred_up / carry_out) fire here.
    sigset_t s; sigemptyset(&s); sigaddset(&s, SIGALRM);
    pthread_sigmask(SIG_UNBLOCK, &s, nullptr);
    // Claim the watchdog before anything is armed. Every SIGALRM in this process is meant for this
    // thread; see g_watchdog_owner for what happened when they were allowed to land elsewhere.
    g_watchdog_owner = pthread_self();
    long n = 0;
    bool first_painted = false, boot_anim_stopped = false;
    while (g_pump_ticker_run) {
        if (!g_render_ready) { usleep(16000); continue; }

        // FORCED REPAINTS: the renderer is dirty-flag gated, so once our first blit lands it would
        // never paint again until state changes — and anything an external process scribbled on the
        // framebuffer after that blit (the boot animation's last video frame survives its kill)
        // would sit on screen forever. Repaint every frame for the first ~10 s, then 1×/s for life.
        // Forced repaint, as insurance against an EXTERNAL process scribbling into the framebuffer
        // pages (the boot animation's last video frame survives its kill, and the dirty-flag
        // renderer would otherwise never paint over it).
        //
        // Dense during the first ~10 s, which is the only window where anything else is actually
        // writing to fb0 — then RARE. It used to stay at 1 Hz forever, which meant a full UI raster
        // plus a 4.6 MB blit every single second on a completely static screen, for the life of the
        // process. Nothing writes to fb0 after boot, so that was expensive insurance against an
        // event that can no longer happen; 5 s keeps the safety net at a twentieth of the cost.
        // (While the panel is dark the paint is skipped entirely, so this costs nothing there.)
        // The 4.6 MB figure above was the ALL-PAGES blit. /contents/cinder_fb_allpages was found
        // still present on the device 2026-09-04 — a leftover from an 2026-08-18 ghost-UI test
        // whose actual cause (mtkfb handing back the previous session's pixels) was root-caused and
        // fixed on 2026-08-26 with a clear of the mapping at init. Removed; the blit is ~1.5 MB.
        static long long last_forced_ms = 0;
        if (n < 600) {
            cinder_force_dirty();
            last_forced_ms = now_ms();
        } else if (now_ms() - last_forced_ms >= 5000) {
            cinder_force_dirty();
            last_forced_ms = now_ms();
        }

        long long frame_start = now_ms();
#ifdef CINDER_DEV
        // DEV: a render-loop pass that kept the screen from updating for > 50 ms, screen on. The
        // measuring stick for the scroll work and for anything moved off this thread (#57).
        // Read with `tools/devctl.sh stalls`.
        {
            static long long prev = 0;
            static bool prev_on = false;
            if (prev && prev_on && g_screen_on && frame_start - prev > 50) {
                char m[64];
                std::snprintf(m, sizeof m, "stall: loop pass %lld ms", frame_start - prev);
                clog_(m);
            }
            prev = frame_start;
            prev_on = g_screen_on;
        }
#endif

        // ── INPUT IS READ BEFORE THE PAINT ────────────────────────────────────────────────────
        // It used to run *after* cinder_render_tick(), and that cost a whole frame on every single
        // interaction: a tap read at the END of frame N could only reach the glass in frame N+1,
        // and a drag always painted the finger's PREVIOUS position. On device a scrolling frame
        // measures ~31 ms (cinder-probe --bench), so that was ~31 ms of pure, avoidable lag on
        // everything you touch — the "clunky" feel in Settings, which has no album art to blame.
        // Reading first means the frame we are about to paint already reflects the finger.
        //
        // Gated to preserve the OLD ordering exactly: the deferred-init block below `continue`s
        // before the input call ever ran, so input has never been pumped before Sony's services are
        // up and must not start now (carry_out would drive uninitialised audio).
        //
        // …unless bring-up has STALLED rather than being in progress, in which case waiting for it
        // means waiting forever, and a device that ignores its own power button is worse than a
        // carry_out whose audio calls return -1. See the deferred-init block for the whole story.
        if (g_bringup_settled) {
            static long long input_opened_ms = 0;
            if (!g_input_started) { input_open(); g_input_started = true; input_opened_ms = now_ms(); }
            alarm(8); input_pump(); alarm(0);  // touch + buttons -> navigator -> actions -> carry_out
            volume_flush();                    // trailing write of a coalesced volume ramp
            if (!g_post_up_done
                && now_ms() - std::max(input_opened_ms, g_last_input_ms) >= 1500) post_up();
        }

        // ── EVERYTHING BELOW HERE MAKES SONY IPC CALLS ────────────────────────────────────────
        // and it waits for bring-up to have ACTUALLY FINISHED, not merely for the loop to be
        // allowed to run. Those are two different questions and conflating them cost a boot:
        // letting the loop fall through early for the background library build meant
        // `loop: BT route poll` issued an IPC at ~3 s, before hagodaemon was ready. The call hung,
        // the 4 s guard unwound out of it, and an unwound Sony client is DEAD for the rest of the
        // boot — sig=14 in the log, then audio and Bluetooth gone until a restart (reported from
        // the device 2026-09-04).
        //
        // Painting and reading input that early is safe and is the whole point of the early
        // fall-through. Calling into Sony services that early is not. The old gate got the right
        // answer for the wrong reason: it happened to hold BOTH back together.
        if (g_deferred_done) {

            // Headphones can connect or drop without Cinder doing anything — the user powers them
            // on, or walks out of range, and the sink the volume rocker should be driving changes
            // underneath us. Poll it slowly so the rocker follows. It has to be ahead of the press
            // rather than resolved during it: the UI moves its level when the button goes down, so
            // a route learned only at carry_out time would always be one press stale.
            // 3 s is chosen against the cost — this is a synchronous IPC round trip on the render
            // thread, and it is guarded like every other one.
            //
            // …and back off hard when the RADIO IS OFF. Nothing can connect while it is down, and
            // every path that powers it up (CINDER_ACT_BT_TOGGLE, deferred_up) refreshes the route
            // itself — so a 3 s IPC round trip there was buying nothing at all, forever, for the
            // majority of users who leave Bluetooth off. `g_bt_radio_seen_up` is the last answer this
            // poll got, so the first poll after a power-up snaps straight back to 3 s.
            //
            // …and the RADIO NOW TELLS US, so the poll is a safety net rather than the mechanism.
            // OnNotifyBtStatus / OnNotifyAclStateChanged / OnNotifyDisconnectEnd fire on the
            // framework looper the moment the link moves and set g_bt_state_dirty; this reads the
            // route on the very next frame instead of up to 3 s (or 15 s from a radio that last
            // read down) later. That latency is the whole of why stock felt faster to connect —
            // the link itself is the MTK stack's either way.
            static long long last_route_ms = 0;
            // Interval from src/bt_poll.h, host-tested. A CONNECTED link with the listener up
            // relaxes from 3 s to 30 s, because the listener — registered at boot only since
            // 2026-08-23 — is what actually reports a change; the timer is the backstop its own
            // comment above always claimed it was. Everything else keeps the old rate, and a link
            // with NO listener never relaxes at all: there the timer is the only thing that can
            // notice headphones dropping, and pause-on-disconnect rides on it.
            //
            // …and RADIO UP WITH NOBODY THERE relaxes too (2026-10-04, the owner: "bt doesn't need
            // to keep checking for ever"). Quiet = the panel is dark, nobody tapped a device, and
            // the reconnect ladder is not counting down to a page: it never started (nothing
            // paired, or the link is up) or it has given up. A headphone that powers on still
            // connects — connect-wait is armed — and the listener reports it on the next frame.
            const bool bt_quiet = !g_screen_on && !g_bt_user_pending
                               && (g_bt_reconnect_at == 0 || g_bt_reconnect_tries > BT_RECONNECT_MAX_TRIES);
            const long route_every = cinder_bt_route_poll_quiet_ms(
                bt_listener_is_on() ? 1 : 0, g_bt_radio_seen_up ? 1 : 0, g_bt_have_name ? 1 : 0,
                bt_quiet ? 1 : 0);
            const bool fast = now_ms() < g_bt_peer_fast_until
                           && now_ms() - last_route_ms >= BT_PEER_FAST_EVERY_MS;
            if (g_bt_state_dirty || fast || now_ms() - last_route_ms >= route_every) {
                const bool by_event = g_bt_state_dirty != 0;
                g_bt_state_dirty = 0;
                if (by_event) g_bt_peer_read_now = true;   // the event IS about the peer — ask
                last_route_ms = now_ms();
                run_guarded("loop: BT route poll", 4, refresh_bt_route);
                // A connect edge also wants the device NAME, which refresh_bt_route only re-asks for
                // on its own next tick. Logged once per event so a slow link is visible in the log
                // rather than being guessed at.
                if (by_event) clog_("bt: link state changed (listener) — route re-read this frame");
            }
            // Scan results. The listener runs on the framework looper and only appends to a guarded
            // list; THIS is where they reach the UI, on the thread that owns it.
            if (g_bt_found_dirty) {
                run_guarded("loop: BT found list", 4, flush_bt_found);
            }
            // The sink told us its real level (its own buttons, or an echo of ours). Adopting it
            // is the whole fix for the UI and the headphones disagreeing.
            if (g_bt_vol_notify >= 0 && bt_vol_drain_notify()) cinder_force_dirty();
            // …and if a connect asked for the level Bluetooth was last left at, take the next step
            // toward it. Per-frame rather than in the 1 Hz block: the walk is a step every 180 ms
            // and reads the sink's answer between them, so a once-a-second tick would stretch a
            // five-step restore over five seconds of audible drift. Costs one integer test a frame
            // while idle, which is every frame but the second or two after a connect.
            // PREDICATE OUTSIDE THE GUARD. `bt_vol_walk_tick` returns immediately unless a walk
            // is in flight, and its comment correctly says that costs one integer test a frame.
            // The GUARD around it does not: run_guarded_ex captures the outer alarm, scans the
            // 64-entry first-call table, sigsetjmp's with savemask=1 (an rt_sigprocmask), arms
            // a new alarm, and unwinds all of that afterwards — roughly 4-5 syscalls, 60 times
            // a second with the panel lit, to reach a test that returns (audit B8).
            //
            // The guard still wraps every call that actually walks, which is where it matters:
            // a step issues Sony IPC and that is what can hang.
            if (g_bt_up_by) run_guarded("loop: BT radio up", 8, bt_up_tick);
            if (g_bt_vol_walk_target >= 0) run_guarded("loop: BT volume walk", 6, bt_vol_walk_tick);
            if (g_bt_volw.pending_at) run_guarded("loop: BT volume watch", 6, bt_volw_tick);
            // The USB host started or changed its stream. Start() can only succeed once a format
            // exists, so this — not the moment the user flipped the switch — is when the DAC's
            // render path actually opens.
            if (g_uac_format_notify) run_guarded("loop: USB-DAC format", 8, uac_drain_format);
            // …and the backstop, for a host that was already streaming when DAC mode was entered
            // (no change, so no notify) or a listener that failed to register. Returns immediately
            // once a real format has been opened, or when not in DAC mode — and is throttled inside
            // (200 ms bridging, 1 s otherwise) for the frames where neither of those is true.
            if (cinder_get_usb_dac()) run_guarded("loop: USB-DAC status", 8, uac_poll_status);
            if (cinder_get_usb_dac()) llusbdac_stats_tick();   // a /proc read, no Sony IPC
            // What A2DP actually agreed on. Called every frame but THROTTLED INSIDE (2 s, or at once
            // on a connect / codec write) — it is a synchronous IPC round trip, not a scalar read,
            // and the earlier "self-limiting" claim here confused suppressing the log with
            // suppressing the call.
            if (cinder_get_bt_route()) run_guarded("loop: BT sound status", 6, bt_poll_sound_status);
            // A dropped link never came back on its own. Guarded like every other pst call, and
            // cheap in the common cases: connected, or radio off, is two boolean tests.
            //
            // PACED AT 1 Hz, which is what `bt_reconnect_tick`'s own header always claimed and
            // this call site never delivered: it sits in the per-frame half of the loop, so with
            // the screen on it ran ~60x a second. The backoff ladder is wall-clock so it behaved
            // correctly, but every pass re-ran the "is anything paired / is the radio up" tests
            // and, on the first pass after a drop, two IPC calls — on the render thread. Once a
            // second is as fast as a reconnect ladder measured in seconds can use.
            static long long last_bt_reconnect_ms = 0;
            if (now_ms() - last_bt_reconnect_ms >= 1000) {
                last_bt_reconnect_ms = now_ms();
                run_guarded("loop: BT reconnect", 8, bt_reconnect_tick);
                run_guarded("loop: BT AVRCP check", 6, bt_avrcp_check_tick);
                rx_tick();   // guards its own steps (apply_receiver runs system() too)

            }
            // THE OUTPUT ROUTE CAN CHANGE WITHOUT THE TOGGLE. Headphones get switched off, run flat,
            // or walk out of range mid-session. `apply_usb_dac` only runs when the user flips the
            // switch, so before this the session was stuck on whichever route it started with: turn
            // the headphones off during USB-DAC and the bridge kept the capture with nowhere to send
            // it while the jack stayed silent, until the mode was toggled off and on.
            if (g_uac_route >= 0 && cinder_get_usb_dac()) {
                const int now = cinder_get_bt_route() ? 1 : 0;
                if (now != g_uac_route) {
                    g_uac_route = now;
                    if (now == 1) {
                        clog_("usb-dac: headphones connected mid-session — moving to the LDAC bridge");
                        run_guarded("loop: DAC route -> LDAC", 8, []() {
                            uac_render(false);      // let go of the capture before the bridge wants it
                            g_uac_playing = false;
                            ldac_start();
                        });
                    } else {
                        clog_("usb-dac: headphones gone — falling back to the 3.5 mm jack");
                        run_guarded("loop: DAC route -> jack", 8, []() { ldac_stop(); });
                        // ldac_stop() only asks; the thread closes the PCM on its own schedule, and
                        // opening the capture before it lets go is the -EBUSY case. So defer.
                        g_uac_want_jack = true;
                    }
                }
            }
            // The bridge has let go of the capture, so Sony's renderer can have it.
            if (g_uac_want_jack && !g_ldac_alive) {
                g_uac_want_jack = false;
                run_guarded("loop: DAC jack handover", 8, []() {
                    g_uac_playing = false;
                    if (!uac_render(true))
                        clog_("usb-dac: jack handover — Start() failed, waiting for the next format "
                              "notify");
                });
            }
            nfc_tick();
            // Something was tapped. The callback ran on the framework looper and only copied the
            // address out; the Pairing call happens here, on the thread that owns the clients.
            if (g_nfc_tapped) {
                g_nfc_tapped = 0;
                run_guarded("loop: NFC tap", 8, nfc_service_tap);
            }
            // A pairing prompt arrived on the looper; show it from the thread that owns the UI.
            if (g_bt_prompt_dirty) {
                run_guarded("loop: BT pairing prompt", 4, flush_bt_prompt);
            }
            // A pairing finished (OnNotifyPairingComplete). Re-read the paired list — the new device
            // belongs in it now — and end the scan, since what you came to do is done.
            if (g_bt_pairing_done) {
                g_bt_pairing_done = 0;
                run_guarded("loop: BT pairing complete", 8, []() {
                    char pm[128];
                    std::snprintf(pm, sizeof pm,
                                  "bt-scan: pairing complete (result byte=%d) — scan off, waiting "
                                  "for the link key to appear", (int)g_bt_pairing_result);
                    clog_(pm);
                    cinder_set_bt_scanning(0);
                    apply_bt_scan();
                    refresh_bt_paired();
                    // The callback runs ahead of the pairing table, so schedule re-reads instead of
                    // trusting that one. Stops early the moment the new address shows up.
                    g_bt_paired_recheck_left = 20;
                    g_bt_paired_recheck_at   = now_ms() + 300;
                    // …but TRY THE CONNECT NOW ANYWAY, if a tap asked for one. The recheck exists
                    // because `OnNotifyPairingComplete` fires before the link key is visible, so
                    // the connect that follows a tap-to-pair has been waiting out up to 300 ms of
                    // polling before it is even attempted. That wait is a guess about the radio's
                    // internals, and the radio can now be ASKED instead: RequestConnection answers
                    // 1 for accepted and 0 for refused (see bt_service_retry). If it takes, the
                    // link starts a beat after the pairing instead of a beat after the poll that
                    // notices the pairing. If it refuses, nothing is lost — the recheck below is
                    // unchanged and still does the connect the moment the key appears.
                    if (!g_nfc_connect_after_pair.empty()) {
                        const std::vector<unsigned char> want = g_nfc_connect_after_pair;
                        if (bt_request_connection(want, "nfc: paired, trying at once") == 1)
                            g_nfc_connect_after_pair.clear();   // took; don't dial it twice
                    }
                });
            }
            // The radio's own search duration has expired, so put the UI switch back. Nothing else
            // did this: leaving the Devices screen mid-scan left it reading SCANNING forever, and
            // an inquiry the app thinks is running is one it will keep stopping before connects.
            // +2 s of slack so this never races the radio's own stop.
            if (g_bt_scan_started_at &&
                now_ms() - g_bt_scan_started_at >= (BT_SCAN_DURATION_S + 2) * 1000L) {
                g_bt_scan_started_at = 0;
                if (cinder_get_bt_scanning()) {
                    cinder_set_bt_scanning(0);
                    cinder_force_dirty();
                    clog_("bt-scan: the radio's search window has expired — switch back to off");
                }
            }
            // Waiting for a just-paired device to appear in GetPairedDeviceInfo. ~700 ms apart, up to
            // 8 tries (~5.5 s), then give up quietly — the list is also re-read whenever the screen is
            // opened, so a slow radio costs a stale row and not a wrong one.
            // The recheck lives inside the ~1 Hz housekeeping block, so a 300 ms interval only
            // means anything if the block itself runs more often — hence the g_house_due below,
            // which is cleared every pass and re-set here for as long as a recheck is outstanding.
            if (g_bt_paired_recheck_left > 0) g_house_due = true;
            if (g_bt_paired_recheck_left > 0 && now_ms() >= g_bt_paired_recheck_at) {
                g_bt_paired_recheck_at = now_ms() + 300;
                g_bt_paired_recheck_left--;
                run_guarded("loop: BT paired recheck", 6, []() {
                    refresh_bt_paired();
                    bool there = false;
                    for (size_t i = 0; i < g_bt_paired.size(); i++)
                        if (g_bt_paired[i] == g_bt_pairing_addr) { there = true; break; }
                    if (there) {
                        g_bt_paired_recheck_left = 0;
                        g_bt_pairing_addr.clear();
                        // It is paired now, so it must stop offering "TAP TO PAIR" in the FOUND list.
                        flush_bt_found();
                        // GROUND TRUTH, beside the result byte that claimed it. This pairing really
                        // worked — the device is in GetPairedDeviceInfo — so whatever the byte says
                        // here is what SUCCESS looks like. The failing case logs the same pair in
                        // the give-up branch below; one of each settles the polarity, and then
                        // OnNotifyPairingComplete can gate on it instead of recording it.
                        char sm[128];
                        std::snprintf(sm, sizeof sm, "bt-scan: the new device is in the paired list "
                                      "— SUCCESS came with result byte=%d", (int)g_bt_pairing_result);
                        clog_(sm);
                        // A tap-to-pair asked for a link, not just a bond. NOW is the first moment
                        // RequestConnection can work: before the link key is visible the radio has
                        // nothing to connect with. Cleared either way so it fires exactly once.
                        if (!g_nfc_connect_after_pair.empty()) {
                            std::vector<unsigned char> want;
                            want.swap(g_nfc_connect_after_pair);
                            bt_request_connection(want, "nfc: paired, now connecting");
                        }
                    } else if (g_bt_paired_recheck_left == 0) {
                        g_nfc_connect_after_pair.clear();
                        // …and the address itself, or it outlives the attempt it belonged to. A
                        // stale one sits there until the next pairing overwrites it, and the very
                        // next recheck — started by an UNRELATED pairing — can match it and report
                        // the wrong device as "in the paired list". OnNotifyPairingComplete fires
                        // for a FAILED pairing too (its arguments are not decoded), so this branch
                        // is reached in ordinary use, not just in theory.
                        g_bt_pairing_addr.clear();
                        char fm[224];
                        // RECEIVER MODE IS THE EXCEPTION. The peer there is a phone or PC pairing
                        // TO us, and this list did not gain it even for pairings that then streamed
                        // (2026-09-30: a Windows PC and an iPhone, both result byte 1, both played
                        // AAC). So "not in the list" is no evidence of failure in that mode; the
                        // sink status on the Receiver page is.
                        if (g_rx_active)
                            std::snprintf(fm, sizeof fm,
                                          "bt-scan: receiver-mode pairing, result byte=%d — the "
                                          "paired list does not show sink peers, so it proves "
                                          "nothing either way; the rx: sink status does.",
                                          (int)g_bt_pairing_result);
                        else
                            std::snprintf(fm, sizeof fm,
                                          "bt-scan: paired list never showed the new device — the "
                                          "pairing did NOT complete, and that came with result "
                                          "byte=%d. Leaving the list alone rather than inventing a row.",
                                          (int)g_bt_pairing_result);
                        clog_(fm);
                    }
                });
            }
        }

        // Panel dark => skip the PAINT ONLY. Nobody can see the frame, and with the visualiser
        // running while playing this is a full repaint + full-screen blit every 16 ms — the cost the
        // screen-off timer exists to avoid, so blanking the backlight alone left the win on the
        // table. The forced-dirty calls above still run, so the flag is set when we resume, and
        // both wake paths force a repaint as well.
        //
        // MUST NOT `continue` here. input_pump() is BELOW this point, and so is the housekeeping
        // block: skipping the rest of the iteration would stop reading input while the panel is
        // dark, and then NOTHING could wake it — not a touch, and not the Power button either,
        // since that arrives through input_pump too. A reboot would be the only way out.
        if (g_screen_on) {
            // PER-FRAME WATCHDOG around OUR paint: a real render hang -> _exit -> launcher
            // counter -> stock.
            alarm(8);
            cinder_render_tick();
            alarm(0);
        }
        // "First frame painted" gates on cinder_frames_presented(), NOT on tick returning: the
        // present runs on its own thread now, so tick returns once the frame is SUBMITTED. The
        // health signal (and StopBootAnimation) must mean pixels actually went to the glass —
        // counting submission would re-open the frozen-panel-marked-healthy hole. Costs at most
        // one extra 16 ms loop iteration after boot.
        if (!first_painted && cinder_frames_presented() > 0) {
            first_painted = true;
            // Starts the bad-boot "proven good" clock. `| 1` keeps it off the 0 that means "not yet".
            g_first_paint_at = now_ms() | 1;
            clog_("render_driver: first frame painted (our own loop)");
            // Detached: deferred_up() blocks THIS thread, so the counter reset needs its own timer.
            { pthread_t t; if (pthread_create(&t, nullptr, healthy_timer, nullptr) == 0) pthread_detach(t); }
            // Kill the boot animation at first paint. Timing does NOT matter (all the earlier
            // "coin flip" theories were wrong): disasm shows icx_bootanimation installs NO signal
            // handlers at all — SIGTERM just drops it dead at any point. The frozen-boot-image
            // failure was never about its cleanup; mtkfb only pushes pixels to the panel on a
            // FBIOPUT_VSCREENINFO(FB_ACTIVATE_FORCE) trigger, and the anim was the only process
            // issuing them. Our renderer now flips after every blit (cinder-ffi Framebuffer::blit),
            // so the instant the anim dies OUR next frame owns the glass — deterministically.
            if (g_app && !boot_anim_stopped) {
                g_app->StopBootAnimation();
                boot_anim_stopped = true;
                clog_("render_driver: StopBootAnimation() (first paint; our flips own the glass now)");
            }
        }

        // Paint continuously for the first ~0.5s BEFORE the slow deferred init runs (which blocks
        // this thread for several seconds). Re-issue StopBootAnimation afterward as insurance
        // against a race with init (re)starting bootanimation.
        //
        // ── THIS BLOCK IS NOT ONLY REACHED DURING A HEALTHY BOOT ────────────────────────────────
        // It was written as if it were: deferred_up() completes in about a second, so re-killing
        // the boot animation every frame and `continue`ing past the rest of the loop cost nothing.
        // But deferred_up returns WITHOUT completing whenever the library DB will not open or
        // PlayerService is not up, and both are ordinary failures — a rebuilt MTPDB.dat, a
        // hagodaemon that is slow or wedged. When that happens, `g_deferred_done` never becomes
        // true and this block is the whole frame loop, for the life of the process.
        //
        // Measured off-device (cinder-home/harness, `no-db` and `no-audio`): three minutes in, the
        // app was still issuing StopBootAnimation() — a framework call, each one logged and
        // fflush'ed to /contents — 62 times a second, and had not run a single housekeeping tick
        // or read one input event. Everything below the `continue` was frozen: the idle screen-off,
        // the auto power-off, the sleep timer, the battery gauge, the USB-host debounce, AND
        // input_pump. So a device that could not open its library sat with the panel LIT, ignoring
        // its own buttons, writing to flash sixty times a second, until the battery was flat. That
        // is the exact failure the auto power-off was added to fix, reached from the other side.
        //
        // Bring-up therefore gets a GRACE WINDOW, not the whole session. Inside it, nothing changes
        // — a healthy boot clears deferred_up in about a second, an order of magnitude inside the
        // window, so the boot path this protects behaves exactly as before. Outside it, bring-up is
        // stalled rather than in progress: deferred_up keeps retrying at its own 1 Hz from up here,
        // and the rest of the loop runs so the device stays a device.
        //
        // Falling through re-enables input_pump too, and that is deliberate rather than incidental:
        // screen_auto_off() below can only be undone by an input event, so running housekeeping
        // WITHOUT input would blank the panel and leave nothing able to wake it — strictly worse
        // than the burn it fixes. The original gate's reason ("carry_out would drive uninitialised
        // audio") still holds in the sense that those calls do nothing: the shims null-check their
        // client (`change_state` returns -1 with no g_ctrl) and the library screens read an empty
        // DB, which is the state cinder-ui's host tests cover most heavily. DEVICE-UNVERIFIED —
        // this arm is reasoned from the call sites, not observed on hardware.
        static long long deferred_stalled_since = 0;
        static long long last_anim_kill_ms = 0;
        if (!g_deferred_done) {
            if (n < 30) { ++n; usleep(16000); continue; }   // warm-up paints first
            const long long bring_now = now_ms();
            if (deferred_stalled_since == 0) deferred_stalled_since = bring_now;
            // Before deferred_up: the pass that finishes bring-up goes round once more, so touch opens
            // ahead of the first housekeeping (~430 ms of it), not after (measured 11-30).
            const bool was_settled = g_bringup_settled;
            // A RESPAWNED cinder-home is never foregrounded. appmgr activates and foregrounds the
            // child IT started (the launcher), once; a process the supervisor starts after a crash
            // or a soft restart gets onInitialize and onPostInitialize and nothing more. Without
            // this it came up as a screen with no library, no resume and no audio — seen on the
            // player 2026-12-13, and true of every crash respawn before it. The launcher says which
            // runs are respawns; an older launcher says nothing and nothing changes.
            static const bool respawned = std::getenv("CINDER_RESPAWN") != nullptr;
            if (respawned && !g_foreground) {
                static long long waiting_since = 0;
                if (waiting_since == 0) waiting_since = bring_now;
                else if (bring_now - waiting_since >= 1500) {
                    clog_("respawn: appmgr foregrounds only the first run — bringing up without it");
                    g_foreground = true;
                }
            }
            if (g_foreground) deferred_up();
            // Re-kill the boot animation: dense while a respawn is actually plausible, then rare,
            // then NOT AT ALL. The animation is dead within the first seconds and the only thing
            // that could bring it back is init respawning it, which the healthy path's straggler
            // sweep already covers by ~30 s. Past a minute this is a framework call and a log line
            // every five seconds for the life of the process — 4,585 of them in a six-hour run
            // where bring-up never completed (cinder-home/harness, `adverse`).
            // COUNT THE CALLS. Do not use a clock here. This was `n < 300` — 300 iterations of
            // this block — and rewriting it against now_ms() broke it twice on 2026-09-04: first
            // as `bring_now < 3000`, which is absolute CLOCK_MONOTONIC and therefore meant "within
            // 3 s of system BOOT" when the first frame is not painted until 2-3 s of uptime; then
            // as a window measured from the block's first execution, which still produced only
            // about five calls in a boot (measured: 2.558, 3.214, then nothing until 8.077 — the
            // whole background-library window missing). Both times the boot animation survived on
            // top of the Cinder UI and the user saw it.
            //
            // A counter cannot drift, cannot depend on when this block first ran, and cannot
            // depend on the loop's cadence — which the async library build changed underneath it.
            // 300 unconditional calls is exactly what `n < 300` delivered, and it is what was
            // known to work. The log cost that originally motivated all this is handled where it
            // belongs: StopBootAnimation() throttles its own print, so this costs calls, not lines.
            static int anim_kills = 0;
            // While the library builds on its own thread the loop shares a core with it, and a kill
            // costs ~70 ms there: one a second (11-30; four a second was a quarter of the core).
            if (g_app && bring_now < 60000
                && (!g_lib_pending || bring_now - last_anim_kill_ms >= 1000)
                && (anim_kills < 300 || bring_now - last_anim_kill_ms >= 5000)) {
                g_app->StopBootAnimation();
                last_anim_kill_ms = bring_now;
                ++anim_kills;
            }
            // A BACKGROUND library build keeps the frames coming (painted above) and nothing else:
            // falling through here opened input and let post_up() call Sony services that were not
            // up yet (see deferred_up). Up to the 45 s the inline build's watchdog allows; the
            // stall clock starts when it ends, so a long build does not spend the grace window.
            if (g_lib_pending && !g_lib_tried && bring_now - g_lib_started_ms < 45000) deferred_stalled_since = bring_now;
            // About four frames a second then (the busy ring is all that moves): a frame is ~30 ms
            // of the core the build needs. In short sleeps, so its end is noticed at once.
            for (int i = 0; i < 14 && g_lib_pending && !g_lib_tried; ++i) usleep(16000);
            if (!was_settled && bring_now - deferred_stalled_since < DEFERRED_GRACE_MS) { ++n; usleep(16000); continue; }
            if (!g_bringup_settled) {
                g_bringup_settled = true;
                // Two very different reasons to be here, and saying the wrong one is worse than
                // saying nothing: the library case is a healthy boot reaching this arm in under a
                // second BY DESIGN, and reporting it as "has not completed in 10s" would make
                // every normal boot look stalled in the log.
                clog_("render_driver: bring-up has not completed in 10s — running the full loop "
                      "anyway (screen-off, auto power-off and input are down here)");
            }
        }
        // Straggler sweep: if the anim somehow survived (or respawned), re-kill at ~15 s and
        // ~30 s after render start. killall on a dead process is a harmless no-op.
        if (n == 900 || n == 1800) {
            if (g_app) g_app->StopBootAnimation();
        }

        // Restore the Bluetooth radio the user left on — ONCE, after bring-up.
        //
        // bt_set_rf is deliberately the whole job: one SetRfOnOff, no status polling, no connect,
        // no listener churn. apply_bt_toggle would do all of that and it is what hung the render
        // thread when this ran at boot. The radio coming up is enough — the 3 s route poll notices
        // it, and bt_reconnect_tick's ladder does the connecting on its own schedule, off this
        // thread's critical path. Setting the switch first so the UI agrees with the hardware.
        if (g_bt_restore_pending && g_deferred_done) {
            g_bt_restore_pending = false;
            clog_("bt: radio was ON when the player was last used — restoring it");
            cinder_set_bt_on(1);
            // BUY THE SETTLE WINDOW, exactly as apply_bt_toggle does. Powering the radio up is
            // asynchronous; without this the route poll's reconcile can read "still off" three
            // times and slam the switch back to OFF — and its OFF branch does not merely wait, it
            // closes the connect-wait, so a boot restore could end with Bluetooth and NFC both
            // disabled for the session. This was the one radio-power path with no guard.
            g_bt_toggle_at = now_ms();
            run_guarded("bt: restore radio at boot", 8, []() { bt_set_rf(true); });
            // …and look again at the 3 s rate, not the 15 s one for a radio last read down: the
            // first poll that sees it up is what sends the codec preference (refresh_bt_route), and
            // headphones that connect themselves take about 7 s from here.
            g_bt_radio_seen_up = true;
        }

        // FM scan/seek advance one channel per FRAME, not per housekeeping tick: they are the only
        // work here that used to block the render thread outright, and slicing them is the whole
        // point. Costs nothing when idle (a single int test).
        fm_job_tick();
        player_worker_tick();
        // Sleep ▸ End of song: per frame, because the pause has to land inside the last ~150 ms.
        stop_after_tick();

        // (input_pump + volume_flush now run at the TOP of the loop, before the paint — see there)
        // ~1x/sec housekeeping, paced by the WALL CLOCK rather than an iteration count. It used to
        // be `n % 60`, which silently assumed the loop always runs at 60 Hz — no longer true now
        // that a dark panel drops it to 10 Hz, where `n % 60` would mean once every SIX seconds and
        // would have delayed the sleep timer and the USB-host debounce by that much.
        static long long last_house_ms = 0;
        long long house_now = now_ms();
        // Back from RAM? One sysfs read, only in the few seconds after the wakelock went (see
        // g_ram_rc); the resume branch itself lives in the housekeeping block.
        if (socsusp::g_ram_released && house_now - socsusp::g_ram_at_ms < socsusp::kResumeWatchMs
            && socsusp::read_node_long(socsusp::kResumeCount) != socsusp::g_ram_rc)
            g_house_due = true;
        if (g_house_due || house_now - last_house_ms >= 1000) {
            g_house_due = false;
            last_house_ms = house_now;
            [[maybe_unused]] const long long hk_t0 = now_ms();
            if (g_play_boost_until && house_now >= g_play_boost_until) {
                g_play_boost_until = 0;
                cpu_floor_update();
            }
#ifdef CINDER_DEV
            g_hk_mark = hk_t0; g_hk_worst = 0; g_hk_worst_line = 0;
#endif
            cinder_clock_tick();
            // A library that first opened after post_up (bring-up stalled past its grace) left its
            // covers waiting; one mutex and a None otherwise.
            HK_MARK();
            if (g_post_up_done) cinder_art_cache_start();
            HK_MARK();
            write_running_version();
            // Night schedule: at Starts and Ends the UI flips Night and hands back the same
            // action the switch does, so the backlight follows it.
            HK_MARK();
            if (int na = cinder_night_tick()) carry_out_input(na);
            HK_MARK();
            sd_watch_tick(house_now);   // self-paced to 5 s; see its note
            HK_MARK();
            dsd_native_tick(house_now);  // self-paced to 2 s; sends only while the switch is or was on
            HK_MARK();
            mono_shim_poll();           // one access() on tmpfs; logs and repaints only on a change
            HK_MARK();
            ambient_tick();             // a compare unless the play state or a setting moved
            HK_MARK();
            hci_log_tick();             // one stat() while the Bluetooth debug log runs; else nothing
            HK_MARK();
            wifi_tick(house_now);
            HK_MARK();
            radio_tick();
            HK_MARK();
            airplay_tick(house_now);
            live_report();              // Now Playing follows radio, AirPlay, FM, the receiver, the DAC
            // Music sent from the phone remote: rescan once uploads have stopped for 20 s, the same
            // campaign a USB storage session ends with. Never during one (it rescans itself).
            {
                static long long last_upload = 0;
                static int pending = 0;
                int n = cinder_remote_take_uploaded();
                if (n > 0) { pending += n; last_upload = house_now; }
                if (pending > 0 && !g_msc_active && house_now - last_upload >= 20000) {
                    char m[96];
                    std::snprintf(m, sizeof m, "remote: %d upload(s) — rescanning the library", pending);
                    clog_(m);
                    pending = 0;
                    media_rescan();
                    rescan_campaign_arm();
                }
            }       // one access() at boot; then results, and a poll while on
            HK_MARK();
            run_guarded("pump: poll now-playing", 8, poll_now_playing);
            // Track info > ALBUM SOUND: a new album may have brought its preset (or put the
            // sound from before back). The FFI raised profile_apply during the poll; applied here,
            // outside its guard, since guards do not nest. One call that returns 0 otherwise.
            HK_MARK();
            apply_profile_if_switched("album sound");
            HK_MARK();
            run_guarded("pump: headphone unplug", 4, jack_watch_tick);
            // FM signal meter. Register reads only — no Sony service call, no ALSA — so it is far
            // cheaper than the poll above it and safe on the same tick.
            HK_MARK();
            run_guarded("pump: FM signal", 4, fm_signal_fn);
            fm_rec_tick();
            // Scrobble writes /contents — skip while it's handed to the PC (stale mountpoint).
            HK_MARK();
            if (!g_msc_active) cinder_scrobble_tick(g_playing ? 1 : 0);
            // g_playing changes on its own (a track ends, the sleep timer pauses), and the screen
            // transitions are not the only way into "dark + idle" — so re-evaluate here too.
            HK_MARK();
            apply_pump_interval();
            // Put the DAC to sleep once the device has been genuinely idle for a while.
            //
            // MEASURED 2026-09-03: with the screen off, Bluetooth off, nothing in the headphone
            // jack and no PCM substream open anywhere, the CXD3778GF was still fully awake —
            // blocks on, three clock-enable registers non-zero, oscillator running, charge pump up
            // and the S-Master single-ended path selected. That is the headphone amplifier powered
            // to drive an empty jack, for as long as the device is switched on.
            //
            // Sony's driver implements standby properly: writing the control drops the chip so far
            // that regmon cannot read it over I2C at all. The audio path CLEARS standby by itself
            // when a PCM is opened, which is what makes this safe — the worst case is the wake
            // latency of the next track, which the driver already pays on the first play after
            // boot. What nothing does is put it back, and the kernel early-suspend hook the driver
            // also registers never fires because nothing on this system drives that chain.
            //
            // The 30 s grace matters: pausing between tracks must not power the amp down and back
            // up. (Bluetooth playback, where the codec is not in the path, sleeps it after 3 s —
            // see `codec_idle` below; the first cut left it awake there.)
            //
            // Not guarded: it is two ioctls on a character device, no Sony IPC and no service that
            // can hang. It also latches, so a device sitting idle costs one ioctl, not one a second.
            {
                static int  idle_secs = 0;
                static bool we_slept  = false;
                // `!g_playing` ALONE IS NEVER TRUE ON A FRESH BOOT and this test used it, so both
                // this standby and the SoC suspend below were dead code on every boot where nothing
                // had been played. g_playing is INTENT, it is initialised `true`, and the only place
                // that adopts the service's view sits behind `if (have_pos)` — with nothing ever
                // played there is no position, so it stays true for the life of the process. That is
                // already written down at apply_pump_interval() and worked around there and in the
                // auto-power-off guard; this site was simply missed. Measured 2026-09-04: screen off
                // since t=33, every PCM `closed`, and at t=304 neither the 30 s standby nor the 60 s
                // suspend had fired.
                //
                // Fix is the idiom the auto-power-off guard already uses — require the SERVICE to
                // agree, not just our intent. That guard switches the whole device off on this test,
                // so it is more than good enough to gate a codec standby. It is also the safe
                // direction: cinder_audio_is_playing() is derived from the position having moved
                // recently, so it only reads 0 once playback has genuinely stopped, and a one-tick
                // flicker costs a single increment that the next tick resets.
                HK_MARK();
                alarm_tick();   // before anything decides the player is idle: an alarm wake must not sleep again
                HK_MARK();
                const Audible src = audible_now();   // every source, one definition (see Audible)
                HK_MARK();
                hago_tick(src.library);   // the wrapper's trial: five of these in a row is the proof
#ifdef CINDER_DEV
                HK_MARK();
                dev_adb_keepalive();
                HK_MARK();
                dev_diagnostics();
#endif
                HK_MARK();
                const bool audible = src.any();
                const bool idle = !g_screen_on && !audible;

                // ── BLUETOOTH OFF WHEN IDLE (opt-in: Bluetooth ▸ Sound quality ▸ Turn off when idle) ──
                // The radio costs power for as long as it is up: the WCN power domain with no peer,
                // and about 13% of a core for a link that is up and carrying nothing (measured
                // 2026-08-11). Nothing ever switched it off but the user, so a player left with
                // Bluetooth on paid that until the battery was flat. With the switch on: ten
                // minutes of a dark screen with the radio carrying nothing — silence, or music on
                // the jack with no link — and the radio goes off, through the very path a tap on the switch
                // takes, so the UI, the reconnect ladder and the route all hear about it.
                //   * Never in USB-DAC mode: the bridge to LDAC is audio this test cannot see.
                //   * Never while a connect the user asked for is still pending.
                //   * IT COMES BACK WHEN THE PLAYER IS USED (owner, 2026-10-24): the screen on or any
                //     button after an idle-off switches the radio on again, and the reconnect
                //     ladder brings the headphones back 10–15 s later. So it sleeps rather than
                //     turning off, which is what makes it fit to be on by default.
                HK_MARK();
                {
                    static int bt_idle_secs = 0;
                    static long long bt_slept_at = 0;   // the idle-off fired; 0 = the user's state
                    if (bt_slept_at && cinder_get_bt_on() != 0) {
                        bt_slept_at = 0;                // switched on some other way meanwhile
                    } else if (bt_slept_at && (g_screen_on || g_last_input_ms > bt_slept_at)) {
                        bt_slept_at = 0;
                        clog_("bt: the player is in use again -> radio on (Turn off when idle)");
                        cinder_set_bt_on(1);
                        run_guarded("bt: idle wake", 8, apply_bt_toggle);
                    }
                    // Music on the jack with no link counts too (cinder_bt_radio_unused, bt_edge.h).
                    const bool bt_unused = cinder_bt_radio_unused(audible, g_bt_link_last,
                                                                  src.receiver || g_amb_bt_alive);
                    const bool bt_idle = !g_screen_on && bt_unused
                                         && cinder_get_bt_idle_off() != 0 && cinder_get_bt_on() != 0
                                         && !g_bt_user_pending && !gadget_in_dac_mode() && !g_msc_active;
                    if (!bt_idle) {
                        bt_idle_secs = 0;
                    } else if (++bt_idle_secs >= kBtIdleOffS) {
                        bt_idle_secs = 0;
                        clog_(audible ? "bt: 10 min dark, music on the jack, no link -> radio off (Turn off when idle)"
                                      : "bt: idle 10 min with the screen off -> radio off (Turn off when idle)");
                        cinder_set_bt_on(0);
                        run_guarded("bt: idle off", 8, apply_bt_toggle);
                        bt_slept_at = now_ms();
                    }
                }

                // ── WI-FI SLEEPS WHEN IDLE ───────────────────────────────────────────────────
                // The radio is a power domain and four PMIC rails for as long as it is up, and a
                // saved network out of range keeps it scanning. Nothing turned it off but the
                // user, so a player put in a pocket with Wi-Fi on paid for it until the battery
                // was flat (#55's thread, 0.4.0). Two minutes of a dark screen with nothing on
                // the network and it goes off, every Wi-Fi rail down; the screen or a button
                // brings it back, ~10 s to rejoin. Two, not Bluetooth's ten: a glance at the
                // clock does not cost a rejoin, and rejoining costs no one their headphones. Never while it is in use with the screen off: internet radio or AirPlay
                // playing, a speaker fed from the player, AirPlay waiting to be found, or an update
                // downloading. A server switched on (Share the drive, Play to this player, the
                // phone remote) holds it for ten minutes of dark screen AND ten minutes since its
                // last connection, not forever: switched on and left unused, it kept the player
                // awake, Wi-Fi and SoC both, until the battery was flat (11-17).
                HK_MARK();
                {
                    static int wifi_idle_secs = 0;
                    if (g_wifi_slept_at && (g_screen_on || g_last_input_ms > g_wifi_slept_at)) {
                        g_wifi_slept_at = 0;
                        clog_("wifi: the player is in use again -> Wi-Fi on");
                        wifi_start(CINDER_ACT_WIFI_ON);
                    }
                    const bool wifi_idle = !g_screen_on && g_wifi_on && !src.net && !g_wifi_slept_at
                                           && !g_wifi_updating && cinder_wifi_airplay() == 0;
                    const bool serving = cinder_wifi_serving() != 0;
                    if (!wifi_idle) {
                        wifi_idle_secs = 0;
                    } else if (++wifi_idle_secs >= (serving ? kWifiServeIdleS : kWifiIdleOffS)
                               && (!serving || cinder_wifi_quiet_s() >= kWifiServeIdleS)) {
                        wifi_idle_secs = 0;
                        clog_(serving ? "wifi: servers unused 10 min with the screen off -> Wi-Fi off until the player is used"
                                      : "wifi: idle 2 min with the screen off -> Wi-Fi off until the player is used");
                        wifi_start(CINDER_ACT_WIFI_OFF);
                        g_wifi_slept_at = now_ms();
                    }
                }

                // ── LET STAGE 1 FIRE WHILE MUSIC PLAYS DOWN THE JACK ─────────────────────────
                // `!audible` is more conservative than this project's own evidence requires.
                // RE_early_suspend.md §"Audio is unaffected — tested, because it was the
                // requirement" ran the whole early-suspend chain during playback and measured:
                //
                //   playing, before suspend:  pcm4p/sub0 state: RUNNING   codecID=0x2B
                //   playing, DURING suspend:  pcm4p/sub0 state: RUNNING   codecID=0x2B
                //   after resume:             pcm4p/sub0 state: RUNNING
                //
                // Sony's driver is playback-aware and leaves an active stream alone, and handler 1
                // of 16 IS the codec (`cxd3778gf_i2c_early_suspend`) — it runs and the chip still
                // answers on I2C afterwards. So the audio path survives the chain.
                //
                // WHY THIS IS WORTH ANYTHING: deep idle on this SoC is gated behind early suspend
                // (`dpidle_handler` -> `mt_cpufreq_earlysuspend_status_get`, reported as `by_vtg`).
                // With the screen off and nothing playing, this device reads by_vtg=54871 and every
                // other block counter at ZERO — the early-suspend flag is the only thing standing
                // between it and deep idle. Screen-off-while-listening is one of the two ways this
                // player is actually used, and today it is the one state that never deep-idles.
                //
                // JACK ONLY, NEVER BLUETOOTH. Handler 0 of the chain is `wmt_dev_early_suspend`
                // (the WCN combo chip), and on A2DP the CPU is feeding a stream the sink is
                // buffering ~200 ms of. Those two facts together are a separate experiment with a
                // separate failure mode, and this flag does not open it.
                //
                // SUSPEND-TO-RAM IS NOT AT RISK. A wakelock blocks autosleep, not early suspend,
                // and an open PCM stream means the audio driver holds one — which is why Wampy has
                // to take an explicit `wampy_fm_lock` for FM (an analogue passthrough that opens no
                // stream) and needs nothing for file playback. So the platform's own lock is the
                // interlock: stage 1 runs, stage 2 cannot complete while audio is open.
                //
                // MEASURED 2026-09-06, OFF-CABLE, AND THE ANSWER IS NO. Two runs, same boot, same
                // 60 s threshold, ~3 minutes each:
                //
                //   Run A  screen off, NOTHING playing   dpidle_cnt 0 -> 22,184
                //   Run B  screen off, playing the jack  dpidle_cnt 0 -> 0      (by_clk blocking)
                //
                // So the SoC does NOT reach deep idle while a stream is open, no matter what the
                // early-suspend flag says: `by_vtg` opens exactly as designed and a CLOCK condition
                // takes over as the blocker. The audio path holds a clock up for the whole track,
                // and no amount of early suspend changes that. The premise this flag was built on —
                // "usually it is just the DAC that needs to be powered" — is not true of this SoC.
                //
                // WHAT IT DID PROVE: early suspend during playback is SAFE off-cable. 205 s of it
                // while playing down the jack, and the music never stopped — confirming
                // RE_early_suspend.md's on-cable finding on battery too.
                //
                // THE QUESTION IT WAS KEPT FOR IS ANSWERED, AND IT IS NOW THE DEFAULT (2026-09-28,
                // Walkman One 3.02, on the cable, 60 s of each, same track):
                //
                //                          interrupts/s   ctxt/s   display kthreads   CPU clock
                //   screen off, awake        383            549      135 wakeups/s      82% 598, 17% 1300 MHz
                //   screen off, stage 1       90            318        0                100% 1040 MHz
                //
                // The panel being dark was never the display being off: with only the backlight
                // down, the MTK display pipeline kept scanning out at 60 Hz (`mtk_disp` IRQs 184
                // and 188, `rdma0_update_kt`, `disp_config_upd`) for the whole of every screen-off
                // listen. Stage 1 powers the LCM and that pipeline down, and `mt_emifreq` drops the
                // DRAM clock. The CPU pin looks like a cost and is not one: /proc/cpufreq/
                // cpufreq_ptpod_freq_volt puts 598, 747.5 and 1040 MHz all at 1150 mV and 1300 at
                // 1300 mV, so a fixed 1040 costs no more per cycle than 598 and saves the ~28% (V²)
                // the governor was paying on its bursts to 1300. Audio: PCM RUNNING throughout,
                // hw_ptr advanced 44,118 frames/s against 44,100, no xrun in logcat.
                //
                // Still JACK ONLY (the WCN reason above stands until an A2DP run is done), and
                // opt-OUT with /contents/cinder_no_suspend_playing, checked every tick.
                HK_MARK();
                const bool suspend_while_playing =
                    !adv_on("no_suspend_playing");
                const bool on_jack_now = cinder_get_bt_route() == 0;
                // ── THE A2DP RUN, AS AN OPT-IN (2026-10-04) ──────────────────────────────────
                // Screen-off Bluetooth listening is the state this player spends hours in, and it
                // is the one state stage 1 never reaches: the display pipeline scans out behind a
                // dark panel for all of it (383 interrupts/s against 90 in stage 1, the table
                // below). What has kept it out is handler 0 of the chain, `wmt_dev_early_suspend`,
                // and nobody has run it with a link up. /contents/cinder_suspend_bt lets the owner
                // run exactly that, with headphones on: stage 1 during Bluetooth playback.
                //   * Off unless the file exists; checked every tick, so deleting it stops it.
                //   * ONE STRIKE. If the link goes away while stage 1 is held under Bluetooth, this
                //     stops for the rest of the boot and says so — a link that drops for any other
                //     reason costs the experiment one boot, which is the cheap way to be wrong.
                //   * *Never run with a link up; DEVICE_CHECKLIST 31.2 is that run.*
                static bool bt_struck = false, bt_held = false;
                // DEFAULT SINCE 2026-10-04, the same evening: the run was done on Walkman One with LDAC
                // headphones — stage 1 entered and left four times over about four minutes of
                // playback, the link stayed up, the owner heard nothing wrong, and interrupts fell
                // 1285/s -> 931/s with the display domain off. One player and one pair of
                // headphones, so the one-strike stop stays and /contents/cinder_no_suspend_bt turns
                // it off. (/contents/cinder_suspend_bt, the old opt-in, is no longer read.)
                const bool bt_flag = !adv_on("no_suspend_bt");
                if (!socsusp::g_early) {
                    bt_held = false;
                } else if (audible && !on_jack_now) {
                    bt_held = true;
                } else if (bt_held && on_jack_now && !bt_struck) {
                    // HEADPHONES THAT PAUSE AND THEN LEAVE ARE GOING BACK IN THEIR CASE. The owner's
                    // log, 2026-11-09: PAUSE (AVRCP 201) at 2132.937, link gone 0.27 s later, strike —
                    // and then five more drops over the next four minutes with stage 1 already off,
                    // so stage 1 was not the cause, and screen-off Bluetooth went without it for the
                    // next 70 minutes of listening. A link lost to stage 1 drops mid-music; nobody
                    // pressed pause first. 20 s, because the drop is SEEN late when the listener
                    // misses it: the route poll in stage 1 took 16 s in the harness (2.9 s here).
                    bt_held = false;
                    if (now_ms() - g_peer_pause_ms < 20000) {
                        clog_("suspend: the headphones paused, then the link went — their doing, "
                              "not stage 1's; stage 1 on Bluetooth stays on");
                    } else {
                        bt_struck = true;
                        clog_("suspend: the Bluetooth link went away during stage 1 — no more stage 1 "
                              "on Bluetooth this boot (/contents/cinder_no_suspend_bt keeps it off for good)");
                    }
                }
                const bool bt_ok = bt_flag && !bt_struck;
                static int said_bt = -1;
                if ((int)bt_flag != said_bt) {
                    said_bt = bt_flag;
                    clog_(bt_flag ? "suspend: stage 1 also while playing over Bluetooth (default; one "
                                    "dropped link stops it for the boot)"
                                  : "suspend: stage 1 NOT on Bluetooth (/contents/cinder_no_suspend_bt)");
                }
                // A server on Wi-Fi (Share the drive, the phone remote, Play to this player,
                // AirPlay) holds the SoC awake: Sony's wlan driver stops SENDING after its
                // early-suspend hook (wlan_early_suspend) and does not start again on late resume —
                // 11-17, the screen went dark under a Wi-Fi sync and the player answered nothing
                // until Wi-Fi was switched off and on, while uploads in flight broke.
                const bool wifi_serving =
                    g_wifi_on && (cinder_wifi_serving() != 0 || cinder_wifi_airplay() != 0);
                static int said_serving = -1;
                if ((int)wifi_serving != said_serving) {
                    said_serving = wifi_serving;
                    clog_(wifi_serving ? "suspend: held off while Wi-Fi serves (the driver stops sending in early suspend)"
                                       : "suspend: Wi-Fi is not serving, stage 1 allowed again");
                }
                const bool soc_idle = !wifi_serving &&
                    (suspend_while_playing
                        ? (!g_screen_on && !src.unproven_in_stage1() && (!audible || on_jack_now || bt_ok))
                        : idle);
                // Say so when it changes, because this changes when the SoC suspends and the log is
                // the only place that would ever explain a behaviour difference between two units.
                static int said_swp = -1;
                if ((int)suspend_while_playing != said_swp) {
                    said_swp = suspend_while_playing;
                    clog_(suspend_while_playing
                          ? "suspend: stage 1 also while playing on the jack (default)"
                          : "suspend: stage 1 NOT while playing (/contents/cinder_no_suspend_playing)");
                }

                // THE CODEC IS ONLY IN THE PATH FOR THE 3.5 mm JACK. On a Bluetooth link the audio
                // leaves over A2DP and the CXD3778GF is driving nothing whatsoever — so "playing"
                // is not a reason to keep the headphone amplifier powered. The first cut of this
                // standby deliberately kept the codec awake on BT anyway ("being conservative in
                // the first cut is worth more than the extra saving"); that caution has now been
                // paid for and the case is worth taking, because screen-off BT playback for hours
                // is one of the two ways this device is actually used.
                //
                // `cinder_get_bt_route()` is `g_bt_have_name`, i.e. a peer that is linked AND whose
                // name we have read back — not merely a radio that claims to be up. That
                // distinction matters here: GetBtStatus alone has reported a connection with no
                // peer on this device before.
                //
                // Safe on a mid-track disconnect: the fallback to the jack opens the local PCM, and
                // Sony's driver clears standby on PCM open by itself — the same property that makes
                // the whole standby safe in the first place.
                //
                // NOTE this deliberately does NOT feed soc_suspend_tick below. Early suspend during
                // BT playback would put the SoC's idle path in a different state while the CPU is
                // still feeding an A2DP stream, and that is a separate experiment with a separate
                // failure mode. The codec is in the path or it is not; the SoC keeps its old rule.
                // The radio and the receiver come IN through the codec, and USB-DAC to the jack goes
                // out through it, so for those the Bluetooth route is no reason to power it down:
                // only library music and a soundscape leave the codec out of the path on Bluetooth.
                // (USB-DAC -> LDAC does too, but a PCM open wakes the codec and a standby written
                // under a stream is the fault this fixes, so it errs toward leaving it on.)
                HK_MARK();
                const bool on_bt = cinder_get_bt_route() != 0;
                // Internet radio, DLNA and AirPlay (`net`) play on the jack through it too: left out,
                // a dark screen put the DAC and amp to standby 30 s into an AirPlay song (11-23).
                const bool codec_in_path = src.radio || src.receiver || src.usb_dac
                                           || ((src.library || src.ambient || src.net) && !on_bt);
                // ON BLUETOOTH THE SCREEN HAS NOTHING TO DO WITH IT (2026-10-05). This used to
                // wait for a dark screen whatever the route, and every time the screen lit the
                // codec was woken again: in the owner's log of a walk with headphones on, the
                // DAC and the headphone amplifier were put to standby nine times in twenty
                // minutes and were awake for most of the first eleven, driving an empty jack.
                // When the codec is not in the path it is not in the path with the screen on.
                // Nor with the jack EMPTY (11-22): the screen lighting was waking the DAC and amp to
                // drive nothing, a 0.7 s driver wake each time. A plug-in or a Play wakes it.
                const bool codec_idle = !codec_in_path && (!g_screen_on || on_bt || g_jack_last == 0);
                // 3 s ON BLUETOOTH, NOT 30. The 30 s is for the jack, where a pause between tracks
                // must not switch the amp off and on; on Bluetooth the codec is not in the path. And
                // it has to land before stage 1 (5 s): the driver ignores the standby control during
                // early suspend, so a codec awake when stage 1 began stayed awake until the screen
                // next lit — the whole of a 3-minute LDAC run, measured 11-10 (a link repair had
                // woken it 16 s before stage 1).
                HK_MARK();
                static bool said_refused = false;
                if (codec_idle) {
                    if (idle_secs < 100000) ++idle_secs;
                    if (!we_slept && idle_secs >= (on_bt ? 3 : 30) && !g_nc_on && !g_codec_waking) {
                        if (cinder_codec_set_standby(1) == 0) {
                            we_slept = true;
                            said_refused = false;
                            clog_(on_bt
                                  ? "codec: on Bluetooth 3 s -> DAC/amp to standby (not in the path)"
                                  : "codec: idle 30 s -> DAC/amp to standby (a PCM open wakes it)");
                        } else if (!said_refused) {
                            said_refused = true;
                            clog_("codec: the driver refused standby -> trying again each second");
                        }
                    }
                } else {
                    idle_secs = 0;
                    // Only if WE put it there. The driver wakes the codec on PCM open, so this is
                    // belt-and-braces for the paths that do not open the local PCM at all — and it
                    // costs one ioctl on the transition out of idle, not per tick.
                    if (we_slept) {
                        we_slept = false;
                        codec_wake_async();
                    }
                }
                // The SoC suspend uses the STRICTER `idle`, not `codec_idle`: BT playback lets the
                // codec sleep but must not let the whole SoC go down under a live A2DP stream.
                // Ordered after the codec so the DAC is already in standby by the time the SoC
                // does go down — the codec fix stands on its own and must not depend on this one
                // being enabled.
                // Stage 2's own, stricter test — Sony's interlocks (see soc_suspend_tick).
                // …and 10 s since the last key: stage 1's dwell ignores presses, so a pause 3 s
                // before the dwell ran out went straight to RAM (11-19, the hang above).
                HK_MARK();
                const bool ram_idle = idle && now_ms() - g_last_input_ms >= 10000 && !wifi_serving && !g_nc_on && cinder_get_bt_route() == 0 && !g_bt_user_pending
                    && !g_rx_active && !g_msc_active && !g_wifi_updating
                    && socsusp::read_node_long("/sys/class/power_supply/usb/online") == 0
                    && socsusp::read_node_long("/sys/class/power_supply/dc/online") <= 0;
                HK_MARK();
                soc_suspend_tick(soc_idle, ram_idle);   // `idle` unless the opt-in flag is set; see above
                HK_MARK();
                usb_after_resume_tick();
                // CPU: kernel-default scheduler slices once per boot, and 1040 MHz max while the
                // screen is dark — the clock stage 1 pins anyway, applied from the first dark second
                // instead of the 60th. Bluetooth too since 11-22: the 11-10 codec runs measured LDAC
                // at 24% of a core with the clock already at 1040 (AAC 29%), so 1300 buys nothing
                // but its 28% more energy per cycle (1300 mV against 1150). Uncapped within a tick
                // of the screen lighting. See cpu_tune.
                HK_MARK();
                static bool sched_done = false;
                if (!sched_done) {
                    sched_done = true;
                    if (cpu_tune("sched"))
                        clog_("cpu: scheduler slices back to kernel defaults (6 / 0.75 / 1 ms)");
                }
                static int capped = 0;
                const int want_cap = !g_screen_on ? 1 : 0;
                if (want_cap != capped) {
                    capped = want_cap;
                    if (cpu_tune(want_cap ? "cap" : "uncap")) {
                        static int said = 0;
                        if (said < 3) {
                            ++said;
                            clog_(want_cap ? "cpu: screen dark -> max 1040 MHz"
                                           : "cpu: screen lit -> max clock restored");
                        }
                    }
                }
                HK_MARK();
                hp_amp_tick();
                HK_MARK();
                nc_tick();
            }
            HK_MARK();
            if (cinder_sleep_should_pause()) {
                clog_("sleep timer expired -> pausing");
                set_transport(false);
                run_guarded("pump: sleep-timer pause", 6, []() { cinder_audio_pause(); });
                // The radio is sound too. The timer used to stop the album and leave a station
                // playing all night; switch it off the way its own button does.
                if (g_fm_on) {
                    clog_("sleep timer expired -> radio off");
                    run_guarded("pump: sleep-timer FM off", 8, fm_off_now);
                }
                ambient_tick();   // the timer switched the soundscape off too: let it fade now
            }
            // Idle screen-off. Only ever blanks the panel; playback and every background job keep
            // running (the app renders regardless — same as the Power-button blank). Never fires
            // while already dark, and never while the USB-MSC modal is up: that screen is the only
            // indication the volume is handed to the PC, so blanking it would be actively confusing.
            // Nor while a confirmation dialog is up: blanking a "Power off?" prompt out from under
            // the finger about to answer it would leave the device dark with a live modal on it.
            {
                int idle_s = cinder_get_screen_off_s();
                if (idle_s > 0 && g_screen_on && !g_msc_active && !cinder_modal_open() &&
                    now_ms() - g_last_input_ms >= (long)idle_s * 1000) {
                    screen_auto_off();
                }
                // ── AN IDLE BLANK BECOMES A POWER BLANK AFTER FIVE MINUTES (2026-10-04, owner) ──
                // The idle blank leaves the touch controller scanning so a touch can wake it. That
                // is right for a player on a desk and wrong for one in a pocket: anything brushing
                // the glass lights the panel, leaves stage 1 and restarts the whole countdown, for
                // as long as it keeps happening. So a blank nobody has woken in five minutes is
                // treated exactly as if Power had been pressed: the controller sleeps, the buttons
                // stop waking the panel, and only Power brings it back. One IPC, once per blank.
                // The escape is the same as the Power blank's — a key event, which depends on less
                // than the touch panel it rescues, and touch_set_sleep(0) runs on every wake.
                static long long auto_off_at = 0;
                if (!g_screen_auto_off) {
                    auto_off_at = 0;
                } else if (!auto_off_at) {
                    auto_off_at = now_ms();
                } else if (now_ms() - auto_off_at >= kIdleLockMs) {
                    g_screen_auto_off = false;
                    auto_off_at = 0;
                    touch_set_sleep(1);
                    clog_("screen: dark for 5 min after the idle timeout -> locked (touch asleep; "
                          "Power wakes it)");
                }
            }
            // AUTO POWER-OFF. Sony has this (sid_4118) and Cinder did not, so a paused device with
            // the screen dark ran until the battery was flat — the largest battery item in the
            // 2026-08-16 audit. Off by default; the row has to be set before this can ever fire.
            //
            // Four guards, and each one is a way this could otherwise switch the device off in
            // somebody's hand:
            //   * NOT WHILE PLAYING. Idle means idle. Music playing with the screen off for an hour
            //     is the normal way this device is used, and cutting it off would be a bug, not a
            //     saving. `g_playing` is only our intent, so the SERVICE has to agree too.
            //   * not during a USB-MSC session — the PC is mid-transfer and owns /contents.
            //   * not over a modal — a "Power off?" prompt answering itself is absurd.
            //   * not while charging, for the same reason the low-battery guard checks it: a device
            //     on a cable is parked on a desk, and shutting it down there just means it is off
            //     when you come back to it.
            {
                const int off_min = cinder_get_auto_off_min();
                const bool audible = audible_now().any();   // radio and USB-DAC included
                // A fifth guard, against ourselves: power_action only RETURNS when the helper
                // failed, and this block runs at ~1 Hz — so a device whose setuid bit is gone used
                // to fork the helper and write three log lines every second, for ever. Once the
                // idle threshold is met it stays met, so nothing else here would ever stop it.
                static long long next_try_ms = 0;
                static int  attempts = 0;
                // Pulling the cable is someone handling the player, so the countdown starts there.
                // Without this the idle time piled up on the charger counted, and a player parked
                // for an hour switched off the moment it was unplugged (owner, 2026-11-16).
                static bool was_charging = false;
                static long long unplugged_ms = 0;
                const bool charging = battery_charging();
                if (was_charging && !charging) unplugged_ms = now_ms();
                was_charging = charging;
                // And from the last moment anything was audible: idle means N minutes with NOTHING
                // playing. Counting from the last touch alone switched the player off mid-song
                // (2026-11-24, 36 min of screen-off jack playback): in ultra deep idle the position
                // callbacks arrive late, `audible` read false for one tick, and the touch was
                // already 30 min old. A pause after a long listen powered off at once the same way.
                static long long audible_ms = 0;
                if (audible) audible_ms = now_ms();
                const long long idle_from = std::max({g_last_input_ms, unplugged_ms, audible_ms});
                if (off_min > 0 && !audible && !g_msc_active && !g_wifi_updating && !cinder_modal_open() &&
                    !charging && now_ms() >= next_try_ms &&
                    now_ms() - idle_from >= (long)off_min * 60000L) {
                    // Only the first few attempts are worth announcing, for the same reason
                    // power_action stops narrating its failures: after the third, the machine is
                    // staying up and every line is an fflush to /contents. It keeps TRYING — the
                    // helper could in principle come back — it just stops saying so.
                    if (attempts < 3) {
                        char m[128];
                        std::snprintf(m, sizeof m,
                                      "power: %d min idle and nothing playing — auto power off",
                                      off_min);
                        clog_(m);
                    }
                    attempts++;
                    power_action(false);
                    next_try_ms = now_ms() + POWER_RETRY_MS;   // reached only if it did not work
                }
            }
            // USB mass-storage is fully automatic — no menu dive:
            //  • NOT in MSC + a PC data-host appears (debounced ~2 s so enumeration flicker doesn't
            //    bounce us in) → raise the modal and hand /contents to the PC. This MUST use
            //    usb_data_host() (gadget state == CONFIGURED), not usb_connected(): the latter also
            //    reads the power-supply nodes, which a dumb wall charger sets, and entering MSC on a
            //    charger unmounts the user's library mid-charge.
            //  • IN MSC + the cable is pulled, for MSC_UNPLUG_TICKS consecutive samples → inject
            //    Back so the modal pops AND the navigator emits ExitUsbMsc (single exit path:
            //    remount /contents + restore the USB mode + log). Debounced for the same reason
            //    entry is: this probe is sampled at ~1 Hz while the gadget is moving bulk data, and
            //    one bad sample used to end a file copy.
            // Somebody else's unmount, noticed and undone. Ahead of the auto-MSC chain below so a
            // volume that is missing gets answered before anything is decided about the cable.
            HK_MARK();
            if (!g_msc_active) {
                if (contents_mounted()) {
                    g_contents_gone = 0;
                    g_contents_wait = CONTENTS_WAIT_MIN;
                } else if (++g_contents_gone >= g_contents_wait) {
                    g_contents_gone = 0;
                    // WATCHDOG ONLY, 60 s: reclaim_contents runs system("cinder-msc off") and then
                    // a full cinder_db_open, so it carries both un-abandonable hazards at once. It
                    // is also the site that made the old coupling user-visible — it used to be
                    // REFUSED outright once g_ipc_dead was set by anything at all, which is how one
                    // recovered transport timeout turned a later cable into "all my music vanished".
                    run_watchdog_only("usb-msc: reclaim /contents", 60, reclaim_contents);
                }
            }
            HK_MARK();
            if (g_msc_active) {
                g_usb_hi = 0;
                const bool lun0 = msc_lun_backed("/sys/class/android_usb/android0/f_mass_storage/lun/file");
                const bool all_ejected = g_msc_was_backed && !lun0 &&
                    !msc_lun_backed("/sys/class/android_usb/android0/f_mass_storage/lun1/file");
                if (lun0) g_msc_was_backed = true;
                g_msc_ejected = all_ejected ? g_msc_ejected + 1 : 0;
                if (usb_connected() && g_msc_ejected >= MSC_UNPLUG_TICKS) {
                    g_msc_ejected = 0;
                    clog_("usb-msc: the computer ejected the drive — ending the session "
                          "(auto-MSC is off until unplug)");
                    // Not g_msc_watch_exit: this IS "left with the cable in", so the latch below
                    // keeps auto-MSC from handing the drive straight back to the computer.
                    int act = cinder_input(CINDER_BTN_BACK);
                    if (act != CINDER_ACT_NONE) carry_out(act);
                } else if (usb_connected()) {
                    g_msc_seen_usb = true;
                    g_msc_gone = 0;
                    // A host tool (flash.sh's unmount, Windows "safely remove") EJECTS the medium
                    // mid-session — SCSI START STOP UNIT clears lun/file, so the NEXT host op sees a
                    // reader with no medium (the "worked once, then 0B" symptom across back-to-back
                    // flash.sh calls). /contents is still unmounted here, so re-insert it: ensure_msc_lun
                    // is a no-op while the LUN stays backed and re-binds the instant it goes empty.
                    // Not while EVERY drive is ejected: that is the computer finishing (above).
                    if (!all_ejected) ensure_msc_lun();
                }
                else if (g_msc_seen_usb && ++g_msc_gone >= MSC_UNPLUG_TICKS) {
                    g_msc_gone = 0;
                    // Say so, and say it was US. The old line claimed the user had left by hand,
                    // which was the only account of a torn-down transfer anyone ever got.
                    clog_("usb-msc: cable gone for 3 ticks — ending the session");
                    g_msc_watch_exit = true;
                    int act = cinder_input(CINDER_BTN_BACK);
                    if (act != CINDER_ACT_NONE) carry_out(act);
                    g_msc_watch_exit = false;
                }
            } else if (usb_data_host() && !dev_skip_auto_msc() && !cinder_get_usb_dac()
                       && !g_msc_user_off && !g_reload_busy && !g_ipc_dead) {
                // Not with Sony's IPC dead: the guard refuses the hand-over, so the screen came up
                // once a second over a drive the PC never got. The restart brings this back.
                // USB-DAC EXCLUDES auto-MSC, and that is why plain DAC mode never worked.
                // `sys.sony.config=uac` reconfigures the gadget to `audio_func,adb`, which
                // enumerates — so `usb_data_host()` goes true within ~2 s and this branch handed
                // /contents to the PC instead, flipping the property to `msc` and then back to
                // `adb` on exit. Measured 2026-07-29: dac-on reported `sys.usb.state=audio_func,adb`
                // and twelve seconds later the device was on `adb` with `functions=mass_storage,adb`.
                // The user asked for a sound card; offering a disk drive instead is not a fallback.
                if (++g_usb_hi >= 2) {
                    // v0.5 "When a cable is in": 1 = ask once per plug-in, 2 = charge only. v0.4
                    // answers 0, which is the branch below exactly as it was.
                    const int cable_mode = cinder_usb_cable_mode();
                    if (cable_mode != 0) {
                        if (cable_mode == 1 && !g_usb_asked) {
                            g_usb_asked = true;
                            clog_("usb-msc: PC host detected — asking (When a cable is in = Ask)");
                            cinder_ask_usb_storage();
                        }
                    } else {
                    clog_("usb-msc: PC host detected — auto-entering mass storage");
                    cinder_show_usb_storage();            // UI reflects the handoff (same modal as the tap)
                    cinder_render_tick();                 // PAINT the modal now — enter_usb_msc blocks ~8 s
                    carry_out(CINDER_ACT_ENTER_USB_MSC);  // flip gadget + hand /contents to the PC
                    }
                }
            } else {
                g_usb_hi = 0;
                if (!usb_data_host()) g_usb_asked = false;   // unplugged: the next plug-in asks again
                // Cable actually out, for long enough that it is not a re-enumeration: the
                // refusal has served its purpose, so the next connection behaves normally again.
                if (g_msc_user_off) {
                    if (usb_connected()) {
                        g_msc_off_gone = 0;
                    } else if (++g_msc_off_gone >= MSC_OFF_RELEASE_TICKS) {
                        g_msc_user_off = false;
                        g_msc_off_gone = 0;
                        clog_("usb-msc: cable out — auto-MSC re-armed");
                    }
                }
            }
            // QUEUE FLUSH — the pending user-queue edit, applied at a track boundary. cinder-ffi
            // only raises this when the track has just changed, which is the one moment
            // SetTrackSequence is free: the position is already ~0, so the reset it causes is
            // invisible. Applying it any other time restarts the music (measured on device).
            HK_MARK();
            if (cinder_take_queue_flush()) {
                run_guarded("queue: flush at track boundary", 10, []() {
                    play_pending_sequence("queue", PendingSequenceMode::RestoreIfSame);
                });
            }
            HK_MARK();
            viz_analyzer_tick();              // analyzer runs only while its output is visible
            HK_MARK();
            bt_trim_tick();                   // Bluetooth fine volume, applied off the press path
            HK_MARK();
            cinder_audio_engine_poll();       // the engine handing a non-FLAC song to PlayerService
            HK_MARK();
            if (!g_msc_active && cinder_index_take_changed()) {
                clog_("housekeeping: Cinder's index changed -> reloading library and playlists");
                library_reload_async();
            }
            HK_MARK();
            mem_log_tick();                   // one memory line per 30 min (Phase 5)
            HK_MARK();
            helper_log_mirror_tick();            // the AAC encoder's and the mono shim's lines, into this log (#43, #44)
            HK_MARK();
            volume_limit_tick();              // the safe-listening cap, applied when it is flipped
            HK_MARK();
            mark_healthy_maybe();             // clear the bad-boot counter once proven good
            ipc_dead_restart_tick();          // a dead Sony IPC restarts Cinder, then the player
            // Screenshot-on-demand: drop /tmp/cinder_screenshot.req and the next frame is written
            // to /tmp/cinder_screen.png. A polled flag file (no new IPC
            // primitive — the safety model here is best-effort polled file I/O).
            //   /tmp, NOT /contents: /tmp is tmpfs, so it survives USB-MSC (which unmounts
            //   /contents and hands it to the PC), needs no sync (/contents is vfat — unsynced
            //   writes are lost), and costs no eMMC wear for a throwaway debug artifact.
            //   Also accept the /contents trigger, for setting it over USB-MSC with no adb.
#ifdef CINDER_DEV
            // DEV PROBE: `touch /tmp/cinder_reissue.req` re-hands PlayerService the current
            // sequence WHILE IT PLAYS, changing nothing else. It answers whether an Apple-style
            // "Play Next" can alter the queue without interrupting the track — PlayerService has no
            // insert, so a fresh SetTrackSequence is the only way to change a queue, and if that is
            // not transparent the feature has to defer inserts to a track boundary instead.
            //
            // It has to run HERE, inside the app, rather than from cinder-probe: SoundService
            // allows exactly one track of a type, cinder-home holds it, and a probe run alongside
            // therefore never gets audio to interrupt. The position either side is logged so the
            // answer is in the log rather than in someone's judgement of what they heard.
            HK_MARK();
            if (::access("/tmp/cinder_reissue.req", F_OK) == 0) {
                ::unlink("/tmp/cinder_reissue.req");
                int c0 = -1, t0 = -1;
                cinder_audio_position(&c0, &t0);
                int playing0 = cinder_audio_is_playing();
                run_guarded("reissue probe", 8, []() { cinder_audio_reissue_sequence(1); });
                usleep(1500000);
                int c1 = -1, t1 = -1;
                cinder_audio_position(&c1, &t1);
                std::fprintf(stderr,
                    "[cinder-home] reissue: before pos=%d playing=%d | after 1.5s pos=%d playing=%d"
                    " => %s\n",
                    c0, playing0, c1, cinder_audio_is_playing(),
                    (c1 > c0) ? "CONTINUED (transparent — Play Next is buildable)"
                              : "INTERRUPTED (inserts must wait for a track boundary)");
                std::fflush(stderr);
            }
            // DEV PROBE: `echo "<origin> <ms>" > /tmp/cinder_seek.req` seeks the PLAYING track and
            // logs where it actually landed. Drag-to-seek moves the bar but the audio does not
            // follow (reported 2026-07-28), and there is exactly one unverified value in that path:
            // media_origin_t. The enum is a guess — playerservice_abi.hpp says "Begin = 0,
            // Current = 1 ... calibrate exact values on device" — and SeekTime is void, so a
            // rejected request looks identical to an accepted one from the caller's side.
            //
            // Same reasoning as the reissue probe for why it lives in the app: SoundService allows
            // one track per type and cinder-home holds it, so a seek from cinder-probe would have
            // nothing playing to seek within. Sweeping origin 0 then 1 against a known target and
            // reading the resulting position off the log settles it in two runs.
            char seekreq[64];
            if (take_req("/tmp/cinder_seek.req", seekreq, sizeof seekreq)) {
                int origin = 0, mode = 0; long target = 60000;
                std::sscanf(seekreq, "%d %ld %d", &origin, &target, &mode);
                int c0 = -1, t0 = -1;
                cinder_audio_position(&c0, &t0);
                // run_guarded takes a plain function pointer (it must survive a longjmp out of a
                // signal handler), so the probe's inputs travel in statics rather than a capture.
                // Single-threaded here — this block runs on the render thread only.
                //
                // MODE is the real question now. Origin 0..11, milliseconds, seconds and an offset
                // of ZERO were all rejected with the same "Bad parameter. ignored" from
                // MediaEnginePlayer.cc:221 — and a seek to the start of the track cannot be a bad
                // parameter, so the parameters were never it. The stock app wraps every seek in a
                // state machine (dmpapp::AudioPlayerImplStateSeek carries a PlayState alongside the
                // origin and offset), which says the engine wants to be in a particular state
                // first. These are the two ways to put it there, both already in the shim:
                //   0 = seek outright (the original, known-rejected path — the control)
                //   1 = Suspend -> seek -> Resume   (engine-level pause: OMX Executing -> Pause)
                //   2 = Pause   -> seek -> Play     (transport-level, via ChangePlayState)
                //   3 = cinder_audio_seek_ms        (the SHIPPING path, so what gets tested is
                //                                    what runs — no 200 ms settle around the
                //                                    state change, because drag-to-seek releases
                //                                    on the render thread and cannot block there)
                // ANSWER (2026-07-28): mode 2 lands, modes 0 and 1 do not. Mode 3 exists to prove
                // the production path lands too, without the probe's artificial settles.
                static int s_origin, s_ms, s_rc, s_mode;
                s_origin = origin; s_ms = (int)target; s_rc = -99; s_mode = mode;
                run_guarded("seek probe", 8, []() {
                    if (s_mode == 3) { s_rc = cinder_audio_seek_ms(s_ms); return; }
                    if (s_mode == 1) cinder_audio_suspend();
                    else if (s_mode == 2) cinder_audio_pause();
                    if (s_mode) usleep(200000);      // let the state transition land before seeking
                    s_rc = cinder_audio_seek_ms_origin(s_origin, s_ms);
                    if (s_mode) usleep(200000);
                    if (s_mode == 1) cinder_audio_resume();
                    else if (s_mode == 2) cinder_audio_play();
                });
                int rc = s_rc;
                usleep(1200000);
                int c1 = -1, t1 = -1;
                cinder_audio_position(&c1, &t1);
                // "Landed" is generous by 3 s: the position is polled about once a second and the
                // track keeps advancing after the seek, so an exact match would fail on a correct
                // seek. What it must NOT look like is "carried on from where it was".
                long drift = (long)c1 - target;
                if (drift < 0) drift = -drift;
                std::fprintf(stderr,
                    "[cinder-home] seek probe: origin=%d target=%ld mode=%d rc=%d | before pos=%d"
                    " dur=%d | after 1.2s pos=%d dur=%d => %s\n",
                    origin, target, mode, rc, c0, t0, c1, t1,
                    (t1 != t0)    ? "TRACK CHANGED mid-probe — rerun, this result means nothing"
                    : (drift <= 3000) ? "LANDED (this mode/origin works)"
                                      : "MISSED (still refused)");
                std::fflush(stderr);
            }

            // DEV PROBE: `echo go > /tmp/cinder_msc.req` runs the SAME path as Settings ▸ USB mass
            // storage. The manual row is the one the user actually uses and it has never produced a
            // log anyone could read: the whole session logs to tmpfs (/contents is away) and is
            // spliced back on exit, so a failure that also breaks the exit erases its own evidence.
            // Driving it from adb means the attempt can be made, watched and dissected without
            // anyone having to be holding the device.
            if (take_req("/tmp/cinder_msc.req", nullptr, 0)) {
                clog_("usb-msc: entering ON REQUEST (/tmp/cinder_msc.req) — same path as the Settings row");
                cinder_show_usb_storage();
                cinder_render_tick();                 // paint the modal; enter_usb_msc blocks ~8 s
                carry_out(CINDER_ACT_ENTER_USB_MSC);
            }
            // tools/devset.sh edits the settings file over adb, then touches this flag: the file is
            // read again exactly as at boot and the sound and EQ re-applied — no screens to click
            // through. Keyed on the flag's mtime: /tmp is sticky and adb's root owns the file, so
            // uid 100 cannot delete it.
            {
                static const time_t started = ::time(nullptr);   // a flag older than us is stale
                auto touched = [](const char* flag, time_t& seen) {
                    struct stat st{};
                    if (::stat(flag, &st) != 0 || st.st_mtime == seen) return false;
                    const bool stale = seen == 0 && st.st_mtime < started;
                    seen = st.st_mtime;
                    return !stale;
                };
                static time_t settings_seen = 0, release_seen = 0, mem_seen = 0;
                if (touched("/tmp/cinder_mem.report", mem_seen)) mem_log("asked");
                dev_command_tick();
                static time_t index_seen = 0;
                if (touched("/tmp/cinder_index.scan", index_seen)) cinder_index_scan();   // Phase 2, logs only
                if (touched("/tmp/cinder_settings.reload", settings_seen)) {
                    cinder_settings_load("/contents/cinder_settings.conf");
                    fx_cache_drop();
                    run_guarded("dev: re-apply EQ", 6, apply_eq_fn);
                    run_guarded("dev: re-apply sound", 6, apply_sound_fn);
                    clog_("dev: settings re-read from the file (tools/devset.sh)");
                }
                // `cinder-probe --sstrack` needs the sound service's one music track free: a paused
                // PlayerService keeps it (see fm_power_fn). Play brings it back as after FM.
                if (touched("/tmp/cinder_player.release", release_seen)) {
                    if (g_playing) set_transport(false);
                    cinder_audio_release_sequence();
                    cinder_audio_close_player();
                    clog_("dev: player closed, its sound-service track released");
                }
            }
#endif
            HK_MARK();
            if (::access("/tmp/cinder_screenshot.req", F_OK) == 0) {
                ::unlink("/tmp/cinder_screenshot.req");
                cinder_request_screenshot("/tmp/cinder_screen.png");
            } else if (!g_msc_active && ::access("/contents/cinder_screenshot.req", F_OK) == 0) {
                ::unlink("/contents/cinder_screenshot.req");
                cinder_request_screenshot("/contents/cinder_screen.png");
                g_screenshot_sync = 3;        // vfat: sync a few ticks later, once the PNG is written
            }
            if (g_screenshot_sync > 0 && --g_screenshot_sync == 0) ::sync();
#ifdef CINDER_DEV
            // DEV: push the /contents page cache to eMMC every ~2 s so device-written files
            // (cinderhome.log, cinder_discovery.txt, MTPDB_copy.dat, cinder_settings.conf) are
            // readable over USB-MSC without a reboot. The host reads the raw block device, which
            // lags the device's live rw mount until a sync — hence the earlier 0-byte/short reads.
            if (n % 120 == 0) ::sync();
            // DEV: the 1 Hz block runs on this thread, so a slow tick is a dropped frame mid-fling.
            if (g_screen_on && now_ms() - hk_t0 > 3) {
                HK_MARK();
                char m[96];
                std::snprintf(m, sizeof m, "stall: housekeeping %lld ms (worst %lld ms, ending at main.cpp:%d)",
                              now_ms() - hk_t0, g_hk_worst, g_hk_worst_line);
                clog_(m);
            }
#endif
        }
        // Battery gauge: every ~10 s, wall-clock paced for the same reason as the housekeeping block
        // above (an iteration count means something different at 60 Hz and at 10 Hz). Reading it is
        // two small sysfs reads, so 10 s is already conservative.
        static long long last_batt_ms = 0;
        if (house_now - last_batt_ms >= BATT_POLL_MS) {
            // The gap, not the interval: after a screen-off suspend this is minutes or hours, and
            // it is what lets the level catch up with a charge that happened while nothing polled.
            const long batt_gap_ms = (long)(last_batt_ms > 0 ? house_now - last_batt_ms : BATT_POLL_MS);
            last_batt_ms = house_now;
            const int pct = battery_sample(batt_gap_ms);
            // A wide gap between the raw reading and the reported level is the load sag above. Log
            // it WITH the voltage, once per crossing rather than per poll: it is the measurement a
            // device session needs to calibrate how far this cell actually sags, and it costs one
            // line an hour in normal use.
            static bool diverged = false;
            const int gap = g_batt_raw > pct ? g_batt_raw - pct : pct - g_batt_raw;
            if (gap >= 5 && !diverged) {
                diverged = true;
                char vb[32];
                const int uv = read_sysfs_int("/sys/class/power_supply/battery/voltage_now");
                std::snprintf(vb, sizeof vb, "%d", uv);
                // Say which way it went and whether a charger is attached, because those two
                // together name the cause: up with a cable is the charger's own voltage, down
                // without one is load sag, and anything else is worth a second look.
                char m[200];
                std::snprintf(m, sizeof m,
                              "battery: sysfs says %d%%, reporting %d%% (voltage_now %s uV, "
                              "charger %s) — %s on a voltage-derived gauge",
                              g_batt_raw, pct, uv == BATT_UNKNOWN ? "?" : vb,
                              battery_charging() ? "in" : "out",
                              g_batt_raw > pct ? "a jump" : "load sag");
                clog_(m);
            } else if (gap < 2) {
                diverged = false;
            }
            cinder_set_battery(pct);
            // Warn low, shut down before the hardware browns out mid-write. Not guarded: it is pure
            // sysfs reads plus, at the very end, the same power path the Settings row uses.
            battery_guard(pct);
            // The Settings ▸ Device readout. Sysfs only on this path — cheap, and it means the
            // screen already has real values on its first frame instead of dashes that fill in a
            // moment later. The charger helper is a fork and is left to the block below.
            push_battery_detail(pct, false);
            push_device_temps();
        }
        // Device screen open: refresh faster, and include the readings that cost something. Gated
        // on the screen for the
        // same reason the spectrum analyzer is — this forks a helper, and doing that every few
        // seconds for a screen nobody has open is runtime spent on nothing. Off-screen this branch
        // costs one function call that returns 0.
        static long long last_battdetail_ms = 0;
        if (cinder_device_wants_detail() && house_now - last_battdetail_ms >= 2000) {
            last_battdetail_ms = house_now;
            // The REPORTED level, not a fresh raw read: the Device screen and the status bar must
            // not be able to say two different numbers, which is exactly the class of defect this
            // project keeps finding (two screens, one feature, opposite claims). The raw reading is
            // still visible there as the voltage it came from.
            push_battery_detail(battery_level(), true);
            push_device_temps();
            push_device_cpu();
            push_device_storage();
            push_device_system();
        }
        // LIBRARY / PLAYLIST RESCAN. `exit_usb_msc` already reloads the DB the moment the PC hands
        // /contents back, which is how a sync normally lands — this is the belt-and-braces path for
        // anything that changes /db/MTPDB.dat without going through USB-MSC (an adb push into the
        // DB during dev, or a scan Sony's own service re-runs on its own schedule).
        //
        // PACED AT 10 s, ON THE SAME CLOCK AS THE BATTERY GAUGE — not checked every pump tick. The
        // first version stat()'d the DB on every tick (up to 50/s with the screen on) from inside
        // this same render/pump thread, which is the thread that also drives the Bluetooth route
        // poll and reconnect logic a few lines above. `cinder_db_open` is a full rebuild — every
        // album/artist/playlist query plus the art-cache restart, the ~3,500-track cost logged at
        // boot as "library loaded" — and running it inline on that thread, however rarely it
        // actually fired, meant a real sync landing while paired could stall BT housekeeping
        // mid-session. Reported 2026-08-20 as "BT seems worse" after this was added. A 10 s-paced
        // check costs one stat() every 10 s instead of one every ~20 ms, and only ever blocks the
        // thread on a genuine change — not on the polling itself.
        //
        // WHAT "CHANGED" MEANS. The first version compared st_mtime alone, and mtime is the one
        // stamp a SQLite writer can leave untouched across a commit: with a write-ahead log the
        // pages land in `MTPDB.dat-wal` and the main file is only rewritten at a checkpoint, and
        // vfat's mtime has 2-second granularity besides. A scan that finished inside one such
        // window was invisible, and the library kept showing what it showed at boot. So the
        // signature is the whole observable state of the store — mtime, size and inode of the DB
        // and of both journal shapes — and any difference in any of them is a change.
        //
        // ⚠ THIS ONLY NOTICES A SCAN; IT DOES NOT CAUSE ONE. `/db/MTPDB.dat` is written by Sony's
        // MediaStoreService; this block watches the file and reloads when it changes. Asking for a
        // scan is a separate thing and is now wired — Settings ▸ Database (CINDER_ACT_LIBRARY_RESCAN
        // → media_rescan), plus the campaign below that keeps asking until the store settles,
        // because one Scan() only ever gets part of the way. New music copied over USB-MSC is still
        // unknown until somebody asks; nothing here triggers a scan on its own.
        static long long last_db_check_ms = 0;
        if (house_now - last_db_check_ms >= 10000 && !g_msc_active) {
            last_db_check_ms = house_now;
            const unsigned long long sig = db_signature();
            if (sig != 0 && g_db_sig != 0 && sig != g_db_sig) {
                // The file moved. Did the library? A scan that found nothing still rewrites the
                // indexes, and rebuilding for it cost ~850 ms plus a 4.6 MB snapshot to eMMC every
                // time (see g_db_content). Unknown (0) on either side means rebuild, as before.
                const unsigned long long content = cinder_db_content_signature(DB_LIVE);
                if (content != 0 && content == g_db_content) {
                    static int same = 0;
                    if (++same <= 3 || same % 100 == 0) {
                        char m[128];
                        std::snprintf(m, sizeof m,
                                      "housekeeping: the store was rewritten but no row changed — "
                                      "library kept (%d so far)", same);
                        clog_(m);
                    }
                } else {
                    clog_("housekeeping: the library database changed -> reloading library and playlists");
                    // The baseline is what this reload is about to read. Set it NOW: the worker sets
                    // it only when its build ends, and a check before then saw "unknown" and rebuilt
                    // again (the harness's library-touched flake, 11-30). A failed open resets it.
                    g_db_content = content;
                    library_reload_async();
                }
            }
            if (sig != 0) g_db_sig = sig;
        }

        // ── Drive the rescan campaign ───────────────────────────────────────────────────────
        // Runs only after the user asked for a rescan, and only until the store settles. Each
        // round is issued from HERE rather than from a thread of its own for the same reason the
        // FM job and the BT ladder are: this block already runs at a known rate on a thread that
        // owns the watchdog, and a scan is not urgent enough to be worth a second one.
        if (g_rescan_rounds_left > 0 && !g_msc_active && house_now >= g_rescan_next_ms) {
            // THREE answers, not two. The old test compared the FILE's signature, and Sony's
            // scanner rewrites the file on every Scan() whether or not it found anything — so our
            // own scan made the store look like it was still growing, which issued another scan,
            // which moved the file again. Measured 2026-09-28 after a USB session that added no
            // music: all 12 rounds, 13 library rebuilds, ~60 MB of snapshot writes, 3,355 tracks
            // every time. Now:
            //   content moved              -> the last scan found something: ask for another;
            //   content still, file moved  -> a scan is still writing: wait, it is not settled;
            //   neither moved              -> quiet; two quiet checks in a row earn one more Scan(),
            //                                 and RESCAN_CONFIRM_SCANS of those finding nothing ends it.
            // A store we cannot read (0) counts as busy, never as quiet.
            const unsigned long long content = cinder_db_content_signature(DB_LIVE);
            const unsigned long long stat    = db_signature();
            g_rescan_next_ms = house_now + RESCAN_ROUND_MS;
            if (content != 0 && content != g_rescan_sig) {
                g_rescan_quiet = 0;
                g_rescan_confirms = 0;
                g_rescan_sig   = content;
                --g_rescan_rounds_left;
                char rm[128];
                std::snprintf(rm, sizeof rm,
                              "rescan: the store is still growing — round %d of %d",
                              RESCAN_MAX_ROUNDS - g_rescan_rounds_left, RESCAN_MAX_ROUNDS);
                clog_(rm);
                run_guarded("pump: library rescan round", 20, media_rescan);
                if (g_rescan_rounds_left == 0) {
                    clog_("rescan: campaign budget spent — press Settings ▸ Database again if "
                          "albums are still missing (a library this large needs more than one go)");
                }
            } else if (content == 0 || stat != g_rescan_stat) {
                g_rescan_quiet = 0;          // a scan is still writing (or the store is busy)
            } else if (++g_rescan_quiet >= 2) {
                g_rescan_quiet = 0;
                if (g_rescan_confirms >= RESCAN_CONFIRM_SCANS) {
                    g_rescan_rounds_left = 0;
                    clog_("rescan: the library store has stopped changing — campaign finished");
                } else {
                    ++g_rescan_confirms;
                    --g_rescan_rounds_left;
                    clog_("rescan: the store went quiet — scanning once more to be sure");
                    run_guarded("pump: library rescan round", 20, media_rescan);
                }
            }
            g_rescan_stat = stat;
            if (g_rescan_rounds_left > 0 && --g_rescan_checks_left <= 0) {
                g_rescan_rounds_left = 0;
                clog_("rescan: the store never settled in 30 minutes — campaign stopped; "
                      "Settings ▸ Database scans again on request");
            }
            // Cinder's own index reads the files itself but takes their ids from the store, so it goes
            // last. Without this the new songs waited for the next start (2026-12-13).
            if (g_rescan_rounds_left == 0 && adv_on("own_index")) cinder_index_scan();
        }
        ++n;
        // FRAME PACING: sleep only the REMAINDER of the 16 ms budget, not a flat 16 ms on top of
        // however long the frame took. The old comment here assumed "the blit+flip is ~2 ms"; on
        // device it is ~15.6 ms, and a scrolling frame costs ~31 ms all in (cinder-probe --bench,
        // 2026-07-26). Adding a full 16 ms to that turned a 32 fps ceiling into ~21 fps — the
        // scrolling choppiness was half render cost and half this sleep.
        //   An idle frame still costs ~nothing (the dirty flag skips the work) and sleeps the full
        // budget, so this does not spin the CPU when nothing is moving. A frame that overruns
        // yields 1 ms rather than 0, so the input/housekeeping threads always get scheduled.
        // ── Frame pacing, and the single biggest battery lever in the app ────────────────────
        // Awake: ~60 Hz, for touch tracking (a drag has to follow the finger).
        // Panel DARK: 10 Hz. Nothing is being drawn, so the only thing this rate buys is input
        // latency, and the only input that matters while dark is the one that wakes the device —
        // where 100 ms is imperceptible. It is worth a lot: input_pump() does a non-blocking read()
        // on EVERY input node EVERY iteration (8 nodes here), so 60 Hz is ~480 syscalls/second plus
        // 60 thread wakeups, sustained. Dark is also the LONGEST-lived state on a music player —
        // screen off, in a pocket, playing for hours — so this is where the cost actually adds up.
        // 60 -> 10 Hz cuts it to ~80 syscalls/second.
        //
        // …and the sleep is a poll() ON THE INPUT NODES, not a usleep. That decouples the two
        // things the budget used to conflate — how often we wake, and how fast we answer a touch.
        // With poll(), an event returns immediately at ANY budget, so the dark budget can be a
        // full second without costing wake latency: the finger that wakes the device now lands in
        // the very next iteration instead of up to 100 ms later. Measured on device 2026-08-11,
        // dark + idle: the render thread was doing 10.2 context switches/s (one per 100 ms tick)
        // and this takes it to ~1/s, with better touch response, not worse.
        //   Housekeeping is what sets the floor: it runs at 1 Hz and owns the sleep timer, the
        // scrobbler and the USB-host debounce, so 1000 ms is the longest we may ever sleep. The
        // awake budget stays 16 ms — a drag has to follow the finger, and there poll() only helps.
        long left;
        if (g_screen_on) {
            left = (long)(16 - (now_ms() - frame_start));
        } else {
            // Sleep to the NEXT housekeeping deadline, not a flat second — a flat 1000 ms would
            // drift past the 1 Hz check and silently halve the housekeeping rate (the sleep timer
            // and the scrobbler both ride on it).
            left = (long)(last_house_ms + 1000 - now_ms());
            if (left > 1000) left = 1000;
            // …BUT NEVER SLEEP PAST OUTSTANDING VOLUME WORK. Reported as "3.5 mm volume is not
            // responsive with the screen off", and it is this line rather than anything in the
            // volume path itself: a ramp step and a trailing flush are DEADLINES, not events, and
            // poll() only returns early for events. The rule and the whole write-up live in
            // src/frame_budget.h so tools/framebudget_selftest.cpp checks the SAME code — the same
            // arrangement as vol_ramp.h and bt_poll.h.
            left = cinder_clamp_budget(
                left,
                cinder_vol_deadline(g_vol_btn, g_vol_down_ms, g_vol_last_ms,
                                    g_vol_pending, g_vol_write_ms,
                                    VOL_REPEAT_DELAY_MS, VOL_REPEAT_EVERY_MS, VOL_WRITE_EVERY_MS),
                now_ms());
            // …NOR PAST THE KEY-WAKE REPLAY. Same class as the volume deadline: the press that
            // woke the player was dropped, so no event will cut this poll short, and the replay
            // landed on the next 1 s housekeeping tick — Play 1.04 s after the resume, not 0.15 s
            // (owner log, 11-21).
            if (g_keywake_pending && g_keywake_due_ms - now_ms() < left)
                left = (long)(g_keywake_due_ms - now_ms());
            // And 100 ms passes while a RAM suspend may be under way, so the resume is seen at
            // once (the poll's timeout freezes with the kernel and runs on after it).
            if (socsusp::g_ram_released && now_ms() - socsusp::g_ram_at_ms < socsusp::kResumeWatchMs
                && left > 100) left = 100;
        }
        if (left < 1) left = 1;
        if (g_evn > 0 && g_bringup_settled) {
            struct pollfd pfd[16];
            for (int i = 0; i < g_evn; ++i) { pfd[i].fd = g_evfds[i]; pfd[i].events = POLLIN; pfd[i].revents = 0; }
            poll(pfd, g_evn, (int)left);   // returns early on ANY input; EINTR is fine, we just loop
        } else {
            usleep(left * 1000);           // pre-init, or no input nodes at all: nothing to wait on
        }
    }
    return nullptr;
}
void start_pump_ticker() {
    if (g_pump_ticker_run) return;   // start exactly once
    g_pump_ticker_run = true;
    if (pthread_create(&g_pump_ticker, nullptr, render_driver, nullptr) != 0) {
        g_pump_ticker_run = false;
        clog_("render_up: WARN render-driver thread failed to start (UI will not paint)");
    } else {
        clog_("render_up: render driver started (~60fps, our own loop)");
    }
}

} // namespace

// The log and the advanced switches for the files split out of this one (preload_glue.cpp).
void cinder_home_log(const char* m) { clog_(m); }
bool cinder_home_adv_on(const char* key) { return adv_on(key); }

// `cinder-home --stock-eq`: THE HAND-BACK FOR THE ROUTES THAT NEVER RUN boot_to_stock(). The cable
// escape, a bad-boot revert and a crash hand-over all reach Sony's player from the launcher, which
// is a shell script and cannot call the sound service; stock then came up with its six-band stored
// and not in the path (DEVICE_CHECKLIST 27.5). The launcher starts this once, in the background,
// just before it execs Sony's app, and spends its marker FIRST — so whatever this does, it does it
// on one boot only and can never stand between the user and stock twice.
//
// No easel, no appmgr registration, no renderer: a bare Framework and the pump, as cinder-probe
// has always run next to a live Home app. alarm() keeps its DEFAULT action here (this returns
// before install_diagnostics), so a call that hangs ends the process rather than holding a binder.
//
// `--stock-eq 2` puts the ten-band back and leaves Source Direct alone: for trying the helper from
// adb next to a running Cinder without leaving its EQ out of the path until the next boot.
static int stock_eq_main(int sel) {
    ::alarm(10);
    if (cinder_audio_framework_start() != 0) { clog_("stock-eq: the Framework did not start"); return 2; }
    if (cinder_audio_pump_start(20) != 0) { clog_("stock-eq: no pump"); return 3; }
    for (int i = 0; i < 100 && cinder_audio_pump_ticks() == 0; ++i) ::usleep(10000);
    const int before = cinder_effects_get_select_using_eq();
    if (before == -1) { clog_("stock-eq: no effects client — is the sound service up?"); ::_exit(4); }
    cinder_effects_set_tone_system(sel);
    if (sel == CINDER_TONE_SYS_EQ6) cinder_effects_set_source_direct(0);
    const int after = cinder_effects_get_select_using_eq();
    char m[128];
    std::snprintf(m, sizeof m, "stock-eq: EQ selector %d -> %d (1 = Sony's six-band)%s",
                  before, after, sel == CINDER_TONE_SYS_EQ6 ? ", Source Direct off" : "");
    clog_(m);
    std::fflush(nullptr);
    // _exit, not return: nothing here is worth running Sony's static destructors for.
    ::_exit(after == sel ? 0 : 5);
}

int main(int argc, char** argv) {
    if (argc >= 2 && !std::strcmp(argv[1], "--stock-eq"))
        return stock_eq_main(argc >= 3 && !std::strcmp(argv[2], "2") ? 2 : CINDER_TONE_SYS_EQ6);
    clog_("main: start");
    log_firmware();   // the PC installer picks the update package from this line (issue #62)
    install_diagnostics();   // crash/hang handler -> logs the exact PC of the stall

    // SELF-HEAL THE GADGET, BEFORE ANYTHING ELSE WANTS IT. A USB-mode switch that died mid-sequence
    // leaves /sys/class/android_usb/android0/enable at 0, and then nothing — not adb, not mass
    // storage, not USB-DAC — is on the host's bus until someone writes it back. A no-op when the
    // gadget is healthy, which is every normal boot.
    (void)std::system("/system/vendor/cinder/bin/cinder-msc usb-rescue");

    CinderApp app;

    // The CuiAppModule callbacks (named per the RE'd ctor). They map to lifecycle phases;
    // each is traced. onForeground brings up the renderer; the pump ticks it.
    auto cbInit    = []() { clog_("cb:onInitialize"); };
    // EARLY FIRST FRAME. Sony's framework takes 0.75 s (2.6 s on a slow boot) between
    // onPostInitialize and onForeground, and the renderer needs nothing from it — so it comes up
    // here, on its own thread, while main goes back to the framework. Sony service calls still wait
    // for onForeground (g_foreground). Block SIGALRM on main first: it parks in easel's
    // OnForeground, and a guard alarm landing on it would fail the g_guard_owner check and _exit
    // us; the render thread inherits the mask and the render_driver worker unblocks it on itself.
    auto cbPostI   = []() {
        clog_("cb:onPostInitialize");
        sigset_t sa; sigemptyset(&sa); sigaddset(&sa, SIGALRM);
        pthread_sigmask(SIG_BLOCK, &sa, nullptr);
        pthread_t t;
        if (pthread_create(&t, nullptr, [](void*) -> void* { render_up(); return nullptr; }, nullptr) == 0)
            pthread_detach(t);
    };
    auto cbActivate= []() { clog_("cb:onActivate"); };
    // render_up again: a no-op when the early one worked, the retry when it did not.
    auto cbForeg   = []() { clog_("cb:onForeground"); g_foreground = true; render_up(); };
    auto cbFinal   = []() {
        clog_("cb:onFinalize");
        // Stop the pump ticker BEFORE the module is destroyed so it can't poke a freed object.
        g_pump_ticker_run = false;
        if (g_pump_ticker) { pthread_join(g_pump_ticker, nullptr); g_pump_ticker = 0; }
        cinder_render_shutdown();
    };
    auto pump      = []() -> bool {
        // INERT BY DESIGN. The frame loop (render tick, deferred_up, input, housekeeping) lives
        // on our own worker thread (render_driver, started by render_up) because easel's pump
        // never runs for us: the main thread parks forever inside OnForeground's module CV wait
        // (Sony's JobQueue only ticks under libeaselqt — see STATUS.md). If a future fw ever DID
        // fire this callback it would run on the MAIN thread concurrently with the worker —
        // racing g_deferred_done/g_input_started/touch state and arming alarm() on a thread with
        // SIGALRM blocked. So this must stay a stub: log once, keep-pumping, do nothing.
        static bool logged = false;
        if (!logged) { logged = true; clog_("cb:pump fired (unexpected — worker owns the frame loop; staying inert)"); }
        return true;
    };
    auto cb7       = []() { clog_("cb:cb7"); };

    clog_("main: constructing CuiAppModule");
    auto* cui = new easel::CuiAppModule(app, argc, argv,
            cbInit, cbPostI, cbActivate, cbForeg, cbFinal,
            pump, cb7);
    g_cui = cui;   // keep a raw handle so the ticker can drive OnPumpTrigger (see pump_ticker)
    g_app = &app;  // for StopBootAnimation() — kill the boot-anim overlay once we paint
    auto module = std::unique_ptr<easel::ModuleBaseInterface>(cui);

    clog_("main: calling app.run()");
    app.run(argc, argv, "HgrmMediaPlayerApp", std::move(module));
    clog_("main: app.run() returned");
    return 0;
}
