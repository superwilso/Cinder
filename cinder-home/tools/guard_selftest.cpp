// guard_selftest.cpp — host self-test of cinder-home's crash+hang GUARD.
//
// Runs src/guard.h with a handler like main.cpp's: a SIGSEGV or SIGALRM inside a guarded call is
// caught via siglongjmp, the call is skipped, and the process keeps running. Built+run on the host
// by build.sh and by CI's "C++ self-tests" step as a fast regression check (the logic is portable).
//
// ── WHY THIS FILE GREW (2026-09-01) ─────────────────────────────────────────────────────────────
// Tests 1–4 cover the recovery mechanism and always did. What nothing covered was the DECISION that
// sits in front of it: *which* calls may be unwound, and what a recovery is allowed to cost.
//
// The single guard used to answer that question one way for every caller, and four of its call
// sites were not Sony IPC. That was wrong in both directions at once, and both directions had a
// user-visible shape:
//
//   OUTWARDS  a slow mount or statvfs set `g_ipc_dead`, so a filesystem operation cost the user
//             audio and Bluetooth for the rest of the boot.
//   INWARDS   once `g_ipc_dead` was set by anything at all, the guard refused EVERYTHING — including
//             the /contents reclaim. One recovered transport timeout meant a cable plugged in
//             later left the library missing and the art grey until a reboot: "I plugged it into
//             my PC and all my music vanished", reached from a timeout the guard had HANDLED.
//
// Neither could be caught by the harness — its clock is virtual and `alarm()` is wall-clock, so no
// scenario can make a real guard recovery happen. It is pure logic, so it is tested here instead.
// Tests 5–9 fail on the code as it stood before that split.
#include <cstdio>
#include <csignal>
#include <cstring>
#include <cstdlib>
#include <unistd.h>
#include <setjmp.h>
#include <pthread.h>
#include <ctime>
#include <sys/wait.h>
#include <initializer_list>

// The state main.cpp owns, and what guard.h calls back.
static sigjmp_buf g_guard_jb;
static volatile sig_atomic_t g_in_guard = 0;
static volatile pthread_t g_guard_owner = 0;
static volatile const char* g_unguarded_what = nullptr;
static bool g_ipc_dead = false;
static long long now_ms() { return (long long)time(nullptr) * 1000; }
static void clog_(const char* m) { std::printf("  log: %s\n", m); }
#include "../src/guard.h"
static void ipc_died(const char*) { g_ipc_dead = true; }

static void h(int sig, siginfo_t*, void*) {
    if (g_in_guard) { g_in_guard = 0; alarm(0); siglongjmp(g_guard_jb, 1); }
    // Un-guarded: in main.cpp this names the call, latches the bad-boot counter and _exit(42)s
    // into the escape ladder. Test 10 forks a child to observe exactly that.
    if (sig == SIGALRM && g_unguarded_what)
        std::fprintf(stderr, "  (un-abandonable call overran: %s)\n", (const char*)g_unguarded_what);
    _exit(42);
}

static void ok_fn()    { volatile int x = 0; for (int i=0;i<1000;i++) x+=i; }
static void crash_fn() { volatile int* p = (int*)0x12; *p = 7; }      // SIGSEGV at 0x12 (the device addr!)
static void hang_fn()  { for(;;) pause(); }                            // blocks forever -> SIGALRM

static int fails = 0;
static void check(int cond, const char* what) {
    std::printf("  %-4s %s\n", cond ? "ok" : "FAIL", what);
    if (!cond) fails = 1;
}

static void install_handlers() {
    struct sigaction sa; std::memset(&sa,0,sizeof sa);
    sa.sa_sigaction = h; sa.sa_flags = SA_SIGINFO | SA_NODEFER; sigemptyset(&sa.sa_mask);
    for (int s : {SIGSEGV,SIGBUS,SIGABRT,SIGILL,SIGFPE,SIGALRM}) sigaction(s,&sa,nullptr);
}

int main() {
    install_handlers();

    std::printf("test 1: normal call -> expect 0\n");
    int a = run_guarded("ok", 5, ok_fn);   check(a==0, "a normal guarded call returns 0");
    std::printf("test 2: crashing call -> expect -1, process survives\n");
    int b = run_guarded("crash", 5, crash_fn); check(b==-1, "a SIGSEGV inside the guard is recovered");
    check(g_ipc_dead, "…and that recovery ended Sony IPC for the boot");

    std::printf("test 3: hanging call -> expect -1 after ~2s watchdog\n");
    // Reset first, or test 2's recovery refuses this one before it runs and it passes for the
    // wrong reason — which is exactly what the first version of this file did.
    g_ipc_dead = false;
    int c = run_guarded("hang", 2, hang_fn);   check(c==-1, "a hang inside the guard is recovered");

    std::printf("test 4: guard state is intact after a crash+hang\n");
    check(run_guarded_local("state-intact", 5, ok_fn)==0, "the jump buffer still works afterwards");
    check(g_ipc_dead, "a recovered GUARD_IPC call ends Sony IPC for the boot");

    std::printf("test 5: with IPC dead, a further Sony IPC call is refused\n");
    int e = run_guarded("ipc-after-death", 5, ok_fn);
    check(e==-1, "GUARD_IPC is refused once the client is known-broken");

    // ── the INWARDS bug: one recovered transport timeout used to cost the user their library ────
    std::printf("test 6: with IPC dead, LOCAL work still runs (statvfs, and friends)\n");
    int f = run_guarded_local("statvfs", 5, ok_fn);
    check(f==0, "GUARD_LOCAL is NOT gated on the state of a Sony client");

    std::printf("test 7: with IPC dead, the /contents reclaim still runs\n");
    int g = run_watchdog_only("reclaim /contents", 5, ok_fn);
    check(g==0, "GUARD_FATAL is NOT gated either — this is the 'all my music vanished' bug");

    // ── the OUTWARDS bug: a slow mount used to take audio down with it ──────────────────────────
    std::printf("test 8: a recovered LOCAL call does not kill Sony IPC\n");
    g_ipc_dead = false;                                   // pretend a fresh boot
    int i = run_guarded_local("slow-local", 2, hang_fn);
    check(i==-1, "a hung GUARD_LOCAL call is still recovered");
    check(!g_ipc_dead, "…and costs the user nothing: Sony IPC is untouched");
    check(run_guarded("ipc-still-live", 5, ok_fn)==0, "so Sony IPC still answers afterwards");

    // ── GUARD_FATAL never unwinds ───────────────────────────────────────────────────────────────
    // Its whole point is that abandoning the call would leak something that outlives it (a held
    // std::sync::Mutex inside cinder_db_open; an unreaped child from system()). So a hang must NOT
    // come back as -1 — it must fall through to the un-guarded path and _exit(42) into the escape
    // ladder. Forked, because observing that means observing a process death.
    std::printf("test 9: a hung GUARD_FATAL call is fatal, not recovered\n");
    pid_t pid = fork();
    if (pid == 0) {
        install_handlers();
        run_watchdog_only("db-open", 1, hang_fn);   // must not return
        _exit(7);                                   // if it did, that is the failure
    }
    int st = 0; waitpid(pid, &st, 0);
    check(WIFEXITED(st) && WEXITSTATUS(st)==42,
          "it reached the un-guarded path and exited 42 (the ladder), not 7");

    // ── a guard inside a guard ──────────────────────────────────────────────────────────────────
    // Leaving USB storage starts a rescan under a guard of its own. The inner one used to end the
    // outer one's protection, so a hang after it was fatal instead of recovered.
    std::printf("test 10: a hang after a guard inside a guard is still recovered\n");
    auto dies = [](void (*what)()) {
        std::fflush(stdout);
        const pid_t p = fork();
        if (p == 0) { install_handlers(); g_ipc_dead = false; what(); std::fflush(stdout); _exit(7); }
        int s = 0; waitpid(p, &s, 0);
        return WIFEXITED(s) ? WEXITSTATUS(s) : -1;
    };
    check(dies([]() {
        const int rc = run_guarded("outer", 2, []() { run_guarded("inner", 1, ok_fn); hang_fn(); });
        if (rc != -1 || !g_ipc_dead) _exit(8);
    }) == 7, "the outer guard recovers it, and Sony IPC is off");
    check(dies([]() {
        if (run_guarded("outer", 1, []() { run_guarded("inner", 3, []() { sleep(2); }); }) != 0) _exit(8);
    }) == 7, "an inner call may take its own time, longer than the outer had left");
    std::printf("test 11: an un-abandonable call inside a guard is not abandoned\n");
    check(dies([]() {
        run_guarded("outer", 9, []() { run_watchdog_only("remount", 1, hang_fn); });
    }) == 42, "a hung remount is fatal, never jumped out of");
    check(dies([]() {
        const int rc = run_guarded("outer", 2, []() { run_watchdog_only("remount", 5, ok_fn); hang_fn(); });
        if (rc != -1) _exit(8);
    }) == 7, "and the outer guard is back after it");

    std::printf(fails ? "GUARD SELFTEST FAILED\n"
                      : "SURVIVED ALL — recovery works, and each kind costs only what it should\n");
    return fails;
}
