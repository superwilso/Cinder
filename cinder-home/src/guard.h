// guard.h: run a call that may hang or crash. main.cpp has the state (the jump buffer, who owns it)
// and the signal handler that jumps back; tools/guard_selftest.cpp tests this file with its own.
#pragma once

static void ipc_died(const char* what);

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

#include "slow_call.h"
static int run_guarded_ex(const char* what, unsigned timeout, void (*fn)(), GuardKind kind) {
    const SlowCall timed(what);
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

    // INSIDE ANOTHER GUARD: put that one back when this call is done. Without it the rest of the
    // outer call ran unguarded, so a hang there cost a boot instead of a skipped subsystem.
    const bool nested = g_in_guard && pthread_equal(pthread_self(), (pthread_t)g_guard_owner);
    sigjmp_buf outer;
    if (nested) std::memcpy(&outer, (const void*)&g_guard_jb, sizeof outer);
    const auto leave = [&]() {
        if (nested) std::memcpy((void*)&g_guard_jb, &outer, sizeof outer);
        g_in_guard = nested ? 1 : 0;
    };

    // ── GUARD_FATAL: watchdog, no unwind ──────────────────────────────────────────────────────
    // No sigsetjmp and no g_in_guard, deliberately. If this call hangs, fault_handler finds
    // g_in_guard == 0, takes its un-guarded-hang path, names the call from g_unguarded_what,
    // latches the bad-boot counter and _exit(42)s into the escape ladder. Attempting to unwind
    // here is what would leave a Rust mutex locked with no owner or a forked child unreaped.
    if (kind == GUARD_FATAL) {
        g_in_guard = 0;           // nor may a guard around this one unwind it
        g_unguarded_what = what;
        alarm(timeout);
        fn();
        alarm(0);
        g_unguarded_what = nullptr;
        leave();
        if (prev) alarm(prev);
        return 0;
    }

    g_guard_owner = pthread_self();  // only THIS thread may siglongjmp back to the buffer below
    g_in_guard = 1;
    if (sigsetjmp(g_guard_jb, 1) == 0) {
        alarm(timeout);
        fn();
        alarm(0);
        leave();
        if (prev) alarm(prev);    // resume the outer watchdog
        return 0;
    }
    // returned here via siglongjmp from fault_handler — always name the recovered call (the
    // fault dump itself can't know the label)
    leave();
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
