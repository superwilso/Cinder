// player_worker.h: one thread for the Sony player calls the screen must not wait for. A skip takes
// about 1 s and a pick over a playing song 0.8 s (measured 2026-12-14), all inside Sony's player.
//
// In the build with CINDER_ASYNC_PLAYER: every dev build, and a stable build that asked for it
// (cinder-home/build.sh). Without it via() runs the call where it stands.
//
// ONE CALL AT A TIME, as before. The shell asks for a hand-over around the calls it can do without
// the answer of (defer()); any other call waits for the thread to finish and then runs on its
// caller. So Sony's client never sees two calls at once, and no reader sees a half-made change.
//
// THE THREAD IS NEVER UNWOUND. run_guarded leaves a hung or faulted call with siglongjmp, and the
// client is not safe to call after that. Here the thread stays where it is: parked() holds it in
// the fault handler, stuck() tells the shell about either, and every later call answers -1.
#pragma once

#ifndef CINDER_ASYNC_PLAYER

namespace worker {
enum Kind { kCall, kStart, kPrev, kState, kSeek };
template <class F> int via(Kind, F f) { return f(); }
template <class F> int direct(F f) { return f(); }
template <class F> void after_start(F f) { f(); }
enum Failure { kNone = 0, kStartFailed = 1, kPrevFailed = 2 };
inline void defer(bool) {}
inline bool busy() { return false; }
inline int take_failure() { return kNone; }
inline bool stuck() { return false; }
inline bool parked() { return false; }
}

#else

#include <atomic>
#include <condition_variable>
#include <deque>
#include <functional>
#include <mutex>
#include <pthread.h>
#include <signal.h>
#include <time.h>
#include <unistd.h>

namespace worker {

// What is handed over, as far as the queue cares: a new start drops everything still waiting, and a
// state or a seek replaces the one just before it.
enum Kind { kCall, kStart, kPrev, kState, kSeek };
// A call that failed after the caller had gone on: take_failure().
enum Failure { kNone = 0, kStartFailed = 1, kPrevFailed = 2 };

struct Job { Kind kind; std::function<int()> run; };

struct State {
    std::mutex mu;
    std::condition_variable cv;
    std::deque<Job> jobs;
    std::atomic<int> left{0};            // waiting and running
    std::atomic<long long> since{0};     // when the running call began, 0 = none
    std::atomic<int> failure{kNone};
    std::atomic<bool> up{false}, dead{false};
    bool start_ok = true;                // the thread's own: did the last start work?
    bool defer = false, off = false;     // the shell's thread's own
    pthread_t th{};
};
inline State& st() { static State* s = new State; return *s; }   // never destroyed: the thread outlives exit

inline long long now() {
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (long long)ts.tv_sec * 1000 + ts.tv_nsec / 1000000;
}
inline bool here() { return st().up.load() && pthread_equal(pthread_self(), st().th); }
// Not while given up on: nothing will finish, so nothing may wait for it.
inline bool busy() { return st().left.load() != 0 && !st().dead.load(); }

inline void* run(void*) {
    State& s = st();
    // SIGALRM is the shell's watchdog, for the shell's own thread (see pump_main).
    sigset_t sa; sigemptyset(&sa); sigaddset(&sa, SIGALRM);
    pthread_sigmask(SIG_BLOCK, &sa, nullptr);
    for (;;) {
        Job j;
        {
            std::unique_lock<std::mutex> l(s.mu);
            s.cv.wait(l, [&] { return !s.jobs.empty(); });
            j = std::move(s.jobs.front());
            s.jobs.pop_front();
            s.th = pthread_self();
            s.up.store(true);
        }
        s.since.store(now());
        const int rc = j.run();
        while (s.dead.load()) pause();   // given up on while it ran: what it left is not to be trusted
        s.since.store(0);
        if (j.kind == kStart) s.start_ok = rc == 0;
        if (rc != 0 && j.kind == kStart) s.failure.store(kStartFailed);
        if (rc != 0 && j.kind == kPrev) s.failure.store(kPrevFailed);
        s.left.fetch_sub(1);
    }
    return nullptr;
}

// Hand the calls from here on over, or stop doing so. The shell's thread only.
// /contents/cinder_no_player_thread turns it off from the next start: the way out with no reinstall.
inline void defer(bool on) {
    static const bool off = ::access("/contents/cinder_no_player_thread", F_OK) == 0;
    st().defer = on && !off && !st().off;
}

inline void push(Kind k, std::function<int()> f) {
    State& s = st();
    static bool started = false;
    if (!started) {
        started = true;
        pthread_t t;
        if (pthread_create(&t, nullptr, run, nullptr) != 0) { s.off = true; s.defer = false; f(); return; }
        pthread_detach(t);
    }
    {
        std::lock_guard<std::mutex> l(s.mu);
        const size_t had = s.jobs.size();
        if (k == kStart) {
            s.jobs.clear();
            s.failure.store(kNone);
        } else if ((k == kState || k == kSeek) && !s.jobs.empty() && s.jobs.back().kind == k) {
            s.jobs.pop_back();
        }
        s.left.fetch_add(1 + (int)s.jobs.size() - (int)had);
        s.jobs.push_back(Job{k, std::move(f)});
    }
    s.cv.notify_one();
}

// Wait until the thread has nothing left. False when it did not get there in 5 s, less than the
// shortest guard around a player call. Waits WITHOUT a lock: a guard may unwind out of here.
inline bool settle() {
    State& s = st();
    const long long t0 = now();
    while (busy()) {
        if (s.dead.load() || now() - t0 > 5000) return false;
        struct timespec ts = {0, 2000000L};
        nanosleep(&ts, nullptr);
    }
    return !s.dead.load();
}

// Run `f` on this thread once the worker is done, for a call whose answer is needed. -1 when the
// player can no longer be called.
template <class F> int direct(F f) {
    if (here()) return f();
    return settle() ? f() : -1;
}

// Hand `f` over (0 at once) while the shell defers; else direct().
template <class F> int via(Kind k, F f) {
    if (!st().defer || here()) return direct(f);
    if (st().dead.load()) return -1;
    push(k, f);
    return 0;
}

// `f` once the start handed over before it has worked; at once when none was.
template <class F> void after_start(F f) {
    State& s = st();
    if (!s.defer) { f(); return; }
    push(kCall, [f] { if (st().start_ok) f(); return 0; });
}

// What failed since the last look, once: kNone, or the Failure.
inline int take_failure() { return st().failure.exchange(kNone); }

// A call has been running for longer than any guard allows, or the thread faulted. Once true, true
// for good.
inline bool stuck(long long limit_ms = 12000) {
    State& s = st();
    const long long t = s.since.load();
    if (t != 0 && now() - t > limit_ms) s.dead.store(true);
    return s.dead.load();
}

// From the fault handler: is the faulting thread this one? It must then be parked there for good.
inline bool parked() {
    if (!here()) return false;
    st().dead.store(true);
    return true;
}

}  // namespace worker
#endif
