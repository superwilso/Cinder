// What the library store holds, as one number, read off the render thread. Host-tested:
// tools/db_content_selftest.cpp.
//
// The read hashes every row, and on the render thread it froze the screen: 250-300 ms for 5,155 songs, up to
// twice every 10 s for two minutes after a rescan (the owner's log, 12-24). Most of those reads were of a
// file that had not moved since the last one, so the answer is kept until it does.
//
// Everything here is called from the render thread; only `read` runs on its own.
#pragma once
#include <atomic>
#include <csignal>
#include <pthread.h>
#include <sys/resource.h>

struct DbContent {
    unsigned long long (*read)();   // cinder_db_content_signature; 0 = cannot tell

    explicit DbContent(unsigned long long (*r)()) : read(r) {}

    // The content of the file whose signature is `sig` (db_sig.h). True: `content` is it, 0 when it could not
    // be read. False: it is being read, ask again shortly.
    //
    // `sig` comes back as the signature the answer belongs to, which is an older one when the file moved during
    // the read. Keep THAT as the last one seen, and the next check notices the newer file. Handing out the
    // older answer at all is what lets a check finish while a scan keeps writing.
    bool ask(unsigned long long& sig, unsigned long long& content) {
        if (reading_.load()) return false;
        if (asked_ && (fresh_ || (sig == sig_ && content_ != 0))) {
            fresh_ = false;
            sig = sig_;
            content = content_;
            return true;
        }
        sig_ = sig;
        asked_ = fresh_ = true;
        reading_ = true;
        pthread_attr_t at;
        pthread_attr_init(&at);
        pthread_attr_setdetachstate(&at, PTHREAD_CREATE_DETACHED);
        pthread_t th;
        if (pthread_create(&th, &at, run, this) != 0) {   // no thread: "cannot tell", as for a busy store
            content_ = 0;
            reading_ = false;
        }
        pthread_attr_destroy(&at);
        return false;
    }

private:
    std::atomic<bool> reading_{false};   // the worker owns content_ while it is set
    unsigned long long sig_ = 0, content_ = 0;
    bool asked_ = false;
    bool fresh_ = false;                 // read, and not handed out yet

    static void* run(void* p) {
        sigset_t sa; sigemptyset(&sa); sigaddset(&sa, SIGALRM);   // the render thread's watchdog
        pthread_sigmask(SIG_BLOCK, &sa, nullptr);
        setpriority(PRIO_PROCESS, 0, 10);                        // this thread only, on Linux
        auto* c = static_cast<DbContent*>(p);
        c->content_ = c->read();
        c->reading_ = false;
        return nullptr;
    }
};
