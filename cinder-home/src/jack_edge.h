/* jack_edge.h — when a headphone-jack observation should pause playback.
 *
 * Shared between main.cpp and tools/jackedge_selftest.cpp so the rule is tested where it lives.
 * It is three lines and it was still wrong the first time it was written — the original inverted
 * form paused on plug-IN, which is the exact opposite of the feature.
 *
 * The jack is read from /sys/class/switch/cxd3778gf_h2w/state, the standard Android headset switch:
 * 0 = nothing in the jack, non-zero = headphone or headset (the value distinguishes which).
 *
 * TWO JACKS (NW-ZX300, NW-WM1). The switch is shared and holds the LAST EVENT, not what is plugged:
 * 2 = the 3.5 mm plug went in, 4 = the 4.4 mm balanced plug went in, 3 = the 4.4 mm plug came OUT.
 * MEASURED on a 64 GB ZX300, 2026-12-28: 0 with nothing in, 2 with 3.5 mm, 4 with 4.4 mm. The 3 is
 * from musicOS's notes on the same driver: the pause it leads to was seen on that player, the number
 * itself was not read. So "zero means empty" misses a 4.4 mm unplug for good, and a 3.5 mm plug pulled
 * while the balanced one is in reads as empty.
 * `cinder_jack_route` settles it with the codec's own two controls, `jack status se` and
 * `jack status btl`, each of which knows its own jack. An A50 has been read at 0 and 2 with `btl` at 0
 * (docs/archive/AUDIT_2026-08-18_device_vs_sony.md), so there the route is the switch, as before.
 *
 * EDGE-TRIGGERED on plugged -> unplugged ONLY:
 *   - level-triggering would re-pause forever while the jack sits empty;
 *   - the first observation of a boot must never act, or a device powered on with an empty jack
 *     would pause something the moment it started;
 *   - and plugging IN must obviously do nothing.
 *
 * One more unplug on a two-jack player: the balanced plug out with a 3.5 mm one still in. The sound
 * moves to a pair nobody may be wearing, at the level the other pair had, so that pauses too.
 */
#ifndef CINDER_JACK_EDGE_H
#define CINDER_JACK_EDGE_H

enum { CINDER_JACK_EMPTY = 0, CINDER_JACK_SE = 1, CINDER_JACK_BTL = 2 };

/* Where the wired sound goes. `sw` is the switch, `se` and `btl` the two controls (-1 = not read).
 * The balanced jack wins while both are in, as in Sony's driver. -1 = cannot tell yet. */
static inline int cinder_jack_route(int sw, int se, int btl)
{
    if (sw < 0)   return -1;
    if (sw == 4)  return CINDER_JACK_BTL;
    if (sw == 3) {                   /* balanced out: is a 3.5 mm plug (3, 4 or 5 pin) still in? */
        if (se < 0) return -1;
        return (se >= 1 && se <= 3) ? CINDER_JACK_SE : CINDER_JACK_EMPTY;
    }
    if (btl == 1) return CINDER_JACK_BTL;   /* a 3.5 mm event while the balanced plug is in */
    return sw == 0 ? CINDER_JACK_EMPTY : CINDER_JACK_SE;
}

/* `prev` and `now` are routes. `prev` < 0 means "nothing observed yet this boot". */
static inline int cinder_jack_should_pause(int prev, int now)
{
    if (prev < 0) return 0;          /* first observation: seed only */
    if (now  < 0) return 0;          /* unreadable: never act on a guess */
    if (prev == CINDER_JACK_BTL && now == CINDER_JACK_SE) return 1;   /* the balanced plug is out */
    return (prev != 0 && now == 0);  /* the unplug edge, and nothing else */
}

#endif /* CINDER_JACK_EDGE_H */
