/* hold_seek.h — the side keys, tapped or held. A tap skips, on the release; held, the seek bar's
 * preview runs back or forward and the release seeks there once. Nothing skips after a hold.
 *
 * Timing only, on times passed in, so tools/holdseek_selftest.cpp checks the SHIPPING rule. The
 * caller does the skipping and the seeking (input_pump.h). One key at a time. */
#ifndef CINDER_HOLD_SEEK_H
#define CINDER_HOLD_SEEK_H

#include "vol_ramp.h"

/* Held this long is a hold, not a tap. */
#define CINDER_HOLD_SEEK_AFTER_MS 500
/* …then the preview moves this often. */
#define CINDER_HOLD_SEEK_EVERY_MS 120
/* Dead man: a release that never came. */
#define CINDER_HOLD_SEEK_MAX_MS 60000

struct cinder_hold_key {
    int code;            /* the raw key that is down, 0 = none */
    int btn;             /* what a tap of it does */
    int dir;             /* -1 back, 1 forward */
    int fd;              /* the input node it came from */
    long long down_ms;
    long long next_ms;   /* when the preview moves next */
    int moved;           /* it has moved: a hold, whatever the release's times say */
    int dropped;         /* ended early: the release does nothing */
};

enum cinder_hold_seek_end_t {
    CINDER_HOLD_SEEK_NOT_OURS,   /* another key's release */
    CINDER_HOLD_SEEK_SKIP,       /* a tap */
    CINDER_HOLD_SEEK_SEEK,       /* a hold: seek to where the preview got */
    CINDER_HOLD_SEEK_NOTHING     /* already ended */
};

/* cinder_hold_seek_tick's answer when the dead man fires. */
#define CINDER_HOLD_SEEK_GIVE_UP (-1000)

static inline void cinder_hold_seek_press(struct cinder_hold_key* h, int code, int btn, int dir,
                                          int fd, long long now) {
    h->code = code;
    h->btn = btn;
    h->dir = dir;
    h->fd = fd;
    h->down_ms = now;
    h->next_ms = now + CINDER_HOLD_SEEK_AFTER_MS;
    h->moved = 0;
    h->dropped = 0;
}

static inline int cinder_hold_seek_live(const struct cinder_hold_key* h) {
    return h->code && !h->dropped;
}

/* Seconds to move the preview now (signed), 0 for none yet, or GIVE_UP. */
static inline int cinder_hold_seek_tick(struct cinder_hold_key* h, long long now) {
    if (!cinder_hold_seek_live(h)) return 0;
    const long long held = now - h->down_ms;
    if (held > CINDER_HOLD_SEEK_MAX_MS) {
        h->dropped = 1;
        return CINDER_HOLD_SEEK_GIVE_UP;
    }
    if (held < CINDER_HOLD_SEEK_AFTER_MS || now < h->next_ms) return 0;
    h->next_ms = now + CINDER_HOLD_SEEK_EVERY_MS;
    h->moved = 1;
    return h->dir * cinder_vol_repeat_steps((long)(held - CINDER_HOLD_SEEK_AFTER_MS));
}

/* `key_ms` is the kernel's own time from press to release: right even when the loop was stalled in
 * a Sony call and read the release late. A clock set in between makes it nonsense, and then the
 * loop's own clock stands in. */
static inline enum cinder_hold_seek_end_t cinder_hold_seek_release(struct cinder_hold_key* h,
                                                                   int code, long long key_ms,
                                                                   long long now) {
    if (!h->code || code != h->code) return CINDER_HOLD_SEEK_NOT_OURS;
    h->code = 0;
    const long long held = now - h->down_ms;
    if (h->dropped || held > CINDER_HOLD_SEEK_MAX_MS) return CINDER_HOLD_SEEK_NOTHING;
    if (key_ms < 0 || key_ms > CINDER_HOLD_SEEK_MAX_MS) key_ms = held;
    return h->moved || key_ms >= CINDER_HOLD_SEEK_AFTER_MS ? CINDER_HOLD_SEEK_SEEK
                                                           : CINDER_HOLD_SEEK_SKIP;
}

/* When the loop has to be awake again for a held key, or -1 (frame_budget.h's "no deadline"). */
static inline long long cinder_hold_seek_deadline(const struct cinder_hold_key* h) {
    return cinder_hold_seek_live(h) ? h->next_ms : -1LL;
}

#endif /* CINDER_HOLD_SEEK_H */
