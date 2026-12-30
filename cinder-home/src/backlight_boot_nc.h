// backlight_boot_nc.h — the night backlight, Boot to stock, and the noise-cancelling switch.
//
// Moved out of main.cpp (2026-12-15); behaviour unchanged. Not self-contained: included once, inside main.cpp's anonymous namespace, at the point where this section used to sit, and relies on everything declared above it there.
#pragma once

// ── Backlight (night = minimal light) ───────────────────────────────────────────────────────
// The night/day theme drives the PANEL BACKLIGHT: night mode dims it to a minimal level. The node
// is auto-detected (the common Android/MTK paths) and overridable via /contents/cinder_backlight.conf
// (path, night, day raw values). If no node is writable, it's a no-op (the device keeps its own
// brightness). Levels default to a tiny fraction of max_brightness for night, ~70% for day.
// `day_pinned` = the conf gave an explicit `day=`. It exists so recompute_day_level() knows to
// leave the value alone: the file is the documented escape hatch for a device whose auto-detected
// node or max_brightness scale is wrong, and an escape that a later feature silently overwrites is
// not an escape.
struct BlCfg { int valid = 0, night = -1, day = -1, max = 255, day_pinned = 0, night_pinned = 0; char path[256] = {0}; };
BlCfg g_bl;
bool g_bl_read = false;

void bl_max_sibling(const char* path, char* out, size_t cap) {
    std::strncpy(out, path, cap - 1);
    char* slash = std::strrchr(out, '/');
    if (slash) std::snprintf(slash + 1, cap - (size_t)(slash + 1 - out), "max_brightness");
}

void load_bl_cfg() {
    g_bl_read = true;
    char cfg_path[256] = {0};
    int cfg_night = -1, cfg_day = -1;
    FILE* f = std::fopen("/contents/cinder_backlight.conf", "r");
    if (f) {
        char line[256];
        while (std::fgets(line, sizeof line, f)) {
            if (line[0] == '#' || line[0] == '\n') continue;
            char* eq = std::strchr(line, '='); if (!eq) continue; *eq = 0;
            char* k = line; char* v = eq + 1;
            char* nl = std::strpbrk(v, "\r\n"); if (nl) *nl = 0;
            if      (!std::strcmp(k, "path"))  std::strncpy(cfg_path, v, sizeof cfg_path - 1);
            else if (!std::strcmp(k, "night")) cfg_night = (int)std::strtol(v, nullptr, 10);
            else if (!std::strcmp(k, "day"))   cfg_day   = (int)std::strtol(v, nullptr, 10);
        }
        std::fclose(f);
    }
    // Resolve a writable backlight node: config path, then the common Android LED, then scan
    // /sys/class/backlight/*. (access(W_OK) so we don't pick a read-only/stub node.)
    if (cfg_path[0] && access(cfg_path, W_OK) == 0) {
        std::strncpy(g_bl.path, cfg_path, sizeof g_bl.path - 1);
    } else if (access("/sys/class/leds/lcd-backlight/brightness", W_OK) == 0) {
        std::strncpy(g_bl.path, "/sys/class/leds/lcd-backlight/brightness", sizeof g_bl.path - 1);
    } else {
        DIR* d = opendir("/sys/class/backlight");
        if (d) {
            struct dirent* e;
            while ((e = readdir(d)) != nullptr) {
                if (e->d_name[0] == '.') continue;
                char p[256];
                std::snprintf(p, sizeof p, "/sys/class/backlight/%s/brightness", e->d_name);
                if (access(p, W_OK) == 0) { std::strncpy(g_bl.path, p, sizeof g_bl.path - 1); break; }
            }
            closedir(d);
        }
    }
    if (!g_bl.path[0]) return;
    // max_brightness (for the percentage defaults)
    char mp[280]; bl_max_sibling(g_bl.path, mp, sizeof mp);
    FILE* mf = std::fopen(mp, "r");
    if (mf) { char b[16] = {0}; if (std::fread(b, 1, sizeof b - 1, mf) > 0) { int m = (int)std::strtol(b, nullptr, 10); if (m > 0) g_bl.max = m; } std::fclose(mf); }
    // Night = a tiny fraction (minimal light, floored to 1 so it's not fully off); Day ~70%.
    g_bl.night = (cfg_night >= 0) ? cfg_night : (g_bl.max * 3 / 100 > 0 ? g_bl.max * 3 / 100 : 1);
    g_bl.day   = (cfg_day   >= 0) ? cfg_day   : (g_bl.max * 70 / 100);
    g_bl.day_pinned = (cfg_day >= 0) ? 1 : 0;
    // An explicit `night=` in the conf still wins over the derived value, same as `day=`.
    g_bl.night_pinned = (cfg_night >= 0) ? 1 : 0;
    g_bl.valid = 1;
    // Say so in the log: with `day=` pinned the Settings Brightness row still cycles 1..5 and
    // persists, but it no longer moves the panel. That is the override working as intended, and
    // this line is what tells the next person reading cinderhome.log why the row looks dead.
    if (g_bl.day_pinned) clog_("backlight: day= pinned by cinder_backlight.conf — Settings Brightness will not move the panel");
}

#ifdef CINDER_APP5
// Below Sony's floor: the root helper sets the backlight's duty (night_dim.h), one step of the
// Brightness row each at night, and day's first (kDayFirst). It holds for half a second, so it runs on a thread. The UI is told how it went:
// without it the colours have to do all the darkening (`settings::night_dim`).
static const int kDayFirst = 6;
static void night_dim_write(int step) {
    static int fails = 0;
    if (fails >= 3) return;
    char verb[8], m[96];
    if (step == kDayFirst) std::strcpy(verb, "day1");
    else std::snprintf(verb, sizeof verb, "night%d", step);
    std::snprintf(m, sizeof m, "/system/vendor/cinder/bin/cinder-power %s", verb);
    const int st = std::system(m), rc = WIFEXITED(st) ? WEXITSTATUS(st) : -1;
    if (rc == 7) return;   // another level or a dark screen by now
    cinder_set_night_light(rc == 0);
    if (rc == 0) return;
    ++fails;
    std::snprintf(m, sizeof m, "backlight: %s refused (rc=%d)%s", verb, rc,
                  fails >= 3 ? " — Sony's floor for this session" : "");
    clog_(m);
}
#include "latest_write.h"
static LatestWrite g_night_dim{night_dim_write};
#endif

// Write the panel backlight: night → minimal, day → normal. No-op if no node / level unset.
void set_backlight(int night) {
    if (!g_bl_read) load_bl_cfg();
    if (!g_bl.valid) return;
    int level = night ? g_bl.night : g_bl.day;
    // BACKLIGHT OFF BEATS THE THEME. This line used to be the whole of the branch above, which
    // meant brightness level 0 only reached the panel in the DAY theme: in night theme the
    // ternary picked g_bl.night (3% of max = 7 raw) and the "off" setting looked identical to the
    // lowest normal one — exactly what it was reported as. Level 0 is a deliberate, transient
    // state; nothing may override it.
    if (cinder_get_brightness() == 0) level = 0;
    if (level < 0) return;
    // Remember the service's own level before we ever change it — that is what "back on" means.
    display_backlight_remember();
    // …and the node is NOT the whole story. Sony's DisplayService holds its own backlight level and
    // the LED node does not override it: measured 2026-08-19 with the node at 0, the service at 2
    // and the panel still lit — the reported "backlight off still powers the backlight". Only the
    // fully-off case and its restore go through the service; the graded day/night levels stay on
    // the node, whose 0..max scale we know (the service's own scale is separate and unmapped).
    //
    // NIGHT GOES DARKER THAN THE NODE CAN REACH. The point of night mode on a music player is
    // using it in the dark without lighting the room, and the node bottoms out well above that:
    // its "3 raw units" still left the panel at the service's level 2. The service's own scale is
    // small — it sat at 2 for normal use — so one step below that is the darkest readable setting
    // the hardware offers, and it is a step the sysfs node cannot express at all.
    if (level == 0) {
        display_backlight(0);                       // fully off (Hold / Power / reboot restore it)
    } else if (night) {
        display_backlight(DISPLAY_BL_NIGHT);        // darker than anything the node can ask for
    } else {
        // ALWAYS RESTORE SOMETHING. `g_disp_bl_saved` is 0 when the service level could not be read
        // before we first wrote it, and this used to mean "do nothing" — which is only harmless if
        // nothing ever lowered the service. The idle blank does exactly that, so the panel came
        // back over a service level of 0 and stayed dim until the next reboot.
        display_backlight_lit();
    }
    // THE NODE IS WRITTEN LAST, AND THAT ORDER IS THE WHOLE POINT.
    //
    // Sony's DisplayService drives this same sysfs node. Writing the node first and then calling
    // the service meant the service's own coarse level landed on top of ours: measured on device
    // with brightness at 5, `SetLCDBacklightBrightness(2)` left the node reading 2 of 255 — the
    // panel at ~1% when the user had asked for 100%. It was invisible for as long as the day path
    // skipped the service call entirely, and appeared the moment that path started restoring.
    //
    // So the service goes first and settles the coarse state (off / night / normal), and the node
    // goes second and settles the GRADED level, whose 0..max scale is the one we actually know.
    FILE* f = std::fopen(g_bl.path, "w");
    if (f) { std::fprintf(f, "%d", level); std::fclose(f); }
#ifdef CINDER_APP5
    // After the node, whose write is what the helper builds on. A level from cinder_backlight.conf is
    // somebody's own choice and stays what it says.
    if (level == 1 && !(night ? g_bl.night_pinned : g_bl.day_pinned))
        g_night_dim.ask(night ? cinder_get_brightness() : kDayFirst);
#endif
}

// Apply the UI's brightness level (1..5) by recomputing the DAY level, then re-writing the panel.
// The level is a percentage of the node's own max_brightness, so it works whatever the raw scale is.
//
// LEVEL 1 IS 15%, NOT 0. The lowest setting reachable from the UI has to stay readable: if it
// blanked the panel, the Settings screen needed to turn it back up would be invisible, and the
// brightness row is persisted — so a single tap could make the device look bricked across reboots.
// (Same reasoning as the boot-always-day rule for night dimming.) An explicit `day=` in
// /contents/cinder_backlight.conf still wins, exactly as before, so the file stays the escape hatch.
// Night theme as a percentage of the current day level. 8% of the level-1 day value (38 of 255)
// lands on 3 raw units — dim enough to read in the dark without lighting the room, and well below
// the old fixed 7.

void recompute_day_level() {
    if (!g_bl_read) load_bl_cfg();
    if (!g_bl.valid) return;
    // The conf's `day=` really does win — it did not before this check, which made the escape hatch
    // the comment above promises a no-op: load_bl_cfg parsed the value and then this function
    // overwrote it on the very next line of render_up. That matters most in the case the file
    // exists for: an auto-detected node or max_brightness that produces an unreadable panel, where
    // the UI you would use to fix it is the thing that is unreadable.
    if (g_bl.day_pinned) return;
    // A GEOMETRIC LADDER, NOT A LINEAR ONE. This was { 15, 30, 50, 70, 100 } percent of
    // max_brightness, which put the lowest step at 38 raw units of 255 — and the eye reads
    // brightness roughly logarithmically, so a linear curve spends four of its five steps in the
    // top half of the range and none of them near the bottom. The panel's floor is 1. Cinder's
    // dimmest DAY level was 38× that, and the darkest lit state it could reach at all (night theme
    // at level 1) was 3. Reported as the screen still being too bright in a dark room, which is the
    // same wall wampy hit on this hardware and wrote up in not-done.md.
    //
    // Per-mille rather than percent because percent cannot express the bottom of this range: 1% of
    // 255 is 2, and the steps that matter here are below that. Each step is ~4x the one under it,
    // so level 1 sits on the hardware floor and level 5 is unchanged at full — nobody's existing
    // setting gets brighter, and the top of the scale still means the same thing.
    //
    // WHY NOT THE PWM. There is a real dimming control below `brightness` — the MediaTek LED
    // driver's `duty`, sitting at 21 while brightness was at its floor of 1. It is not usable:
    // writing /sys/class/leds/lcd-backlight/duty took the KERNEL down on this firmware, measured
    // 2026-08-30 — "Unable to handle kernel NULL pointer dereference at virtual address 00000000"
    // in /proc/last_kmsg, attributed to the writing shell, followed by a nested panic and a reboot.
    // So the backlight range this file can safely use is exactly what `brightness` exposes, and the
    // fix is to USE it rather than to reach under it.
    // DAY OWNS THE INCREMENTS, NIGHT OWNS THE FLOOR. The ladder starts one rung ABOVE the panel's
    // minimum so that the night theme has somewhere lower to be: night is pinned to raw 1 below,
    // the dimmest lit state the hardware has, and a day curve that also bottomed out at 1 would
    // make the theme toggle do nothing at the bottom of the scale. Still geometric, still ending at
    // full — level 5 has never changed.
    static const int permille[5] = { 8, 31, 125, 500, 1000 };
    int lvl = cinder_get_brightness();          // 0..5 from cinder-ffi
    // LEVEL 0 = BACKLIGHT FULLY OFF, with the app still running and still taking input.
    //
    // Every other level is floored at 1 raw unit for the reason the comment above gives: a
    // *persisted* setting that blanks the panel would hide the Settings screen you need to undo
    // it, across reboots. Level 0 sidesteps that instead of ignoring it — it is TRANSIENT. It is
    // never written to cinder_settings.conf (cinder-ffi persists `brightness_restore`), and the
    // next input event restores the previous level (see the g_bl_zero_at handling in input_pump).
    // So the escape does not depend on being able to see anything.
    if (lvl == 0) { g_bl.day = 0; g_bl.night = 0; return; }
    if (lvl < 1 || lvl > 5) lvl = 4;
    g_bl.day = g_bl.max * permille[lvl - 1] / 1000;
    if (g_bl.day < 1) g_bl.day = 1;             // never fully dark
#ifdef CINDER_APP5
    // Day's first two steps, 2 and 7 of 255, look the same: Sony's driver adds its floor to both. The
    // first is the node's lowest and the root helper's duty for it (set_backlight).
    if (lvl == 1) g_bl.day = 1;
#endif
    // NIGHT FOLLOWS THE BRIGHTNESS ROW. It used to be a fixed 3% of max_brightness computed once
    // in load_bl_cfg(), which had two consequences: the Brightness row did nothing at all while
    // the night theme was on, and the floor (7 raw of 255) was brighter than a dark room wants.
    // Deriving it from the day level fixes both — the row works in either theme, and the darkest
    // reachable lit state is now 1 raw unit instead of 7.
    //
    // Still floored at 1 rather than 0: this one IS persisted, and a persisted setting that blanks
    // the panel would hide the Settings screen needed to undo it. Level 0 is the transient escape
    // for true darkness, and it now works in night theme too (see set_backlight).
    //
    // NIGHT IS THE FLOOR, FLAT, AT EVERY LEVEL. It used to be a percentage of the day level, which
    // made it track the brightness row — sensible while the day curve was linear and its bottom
    // step was 38 raw, useless once the curve became geometric, because 8% of the low rungs floors
    // to 1 anyway and 8% of the high ones is brighter than a dark room wants. Night is not "a bit
    // less than day": it is the dimmest lit state this panel has, which is raw 1, and it is the
    // same 1 whatever the day level happens to be. Reported directly — every level was usable and
    // all of them were still too bright.
    //
    // Below this there is only backlight OFF, which on a transmissive panel is black. See the
    // brightness field's note in nav.rs for the parked level-0 feature and what it needs.
    if (!g_bl.night_pinned)
        g_bl.night = 1;
}

// When the backlight was last taken to 0 by the brightness row. The restore is debounced against
// this: the very gesture that SELECTS level 0 also generates a touch release, and restoring on
// that would make the setting impossible to reach.
long long g_bl_zero_at = 0;

// Next input after a level-0 blank: come back. Cheap and unconditional — cinder_brightness_wake
// returns 0 immediately unless the UI is actually in the transient state.
// End a level-0 (backlight fully off) state. Called ONLY from the Hold switch and Power, which are
// the two controls a user can find without seeing the screen.
//
// Backlight-off is a real setting now rather than a transient blank: it survives touches, so the
// player can sit dark in a pocket while it plays. That makes the way back matter, so there are
// three, and they do not share a dependency: the Hold switch, the Power button, and a reboot (boot
// always applies the DAY level regardless of what is stored — see the boot path).
void brightness_wake_on_input() {
    if (g_bl_zero_at == 0) return;
    if (now_ms() - g_bl_zero_at < 400) return;   // debounce the selecting gesture's own release
    g_bl_zero_at = 0;
    if (cinder_brightness_wake()) {
        clog_("backlight: input -> restoring from BACKLIGHT OFF");
        recompute_day_level();
        set_backlight(cinder_get_night());
    }
}

// Live change from the Settings row: recompute, then write at the CURRENT theme's level.
void apply_brightness() {
    recompute_day_level();
    set_backlight(cinder_get_night());
    // Arm (or disarm) the "any input brings it back" escape.
    g_bl_zero_at = (cinder_get_brightness() == 0) ? now_ms() : 0;
    if (g_bl_zero_at) clog_("backlight: BACKLIGHT OFF — Hold switch, Power or a reboot restores it");
}

// ── Boot to stock (Settings ▸ Boot to stock, after the row's two-tap confirm) ─────────────────
// Arms the launcher's ONE-SHOT flag and then restarts into Sony's player.
//
// One-shot, not the persistent $OFF latch: this is the ONLY escape a user can reach with no USB
// cable, and every other route back to Cinder (cinderhome_clear over USB-MSC, or installing a newer
// binary) needs one. A persistent flag here would let someone leave Cinder without a cable and then
// be unable to return without one. cinderhome-launch.sh consumes the flag on the boot it fires, so
// the boot after that is Cinder again.
//
// Written to BOTH filesystems on purpose: /data is ext4 and journaled (the launcher's real home for
// state), /contents is vfat but visible over USB-MSC, so the user can see and delete the flag from
// a PC if anything goes wrong. Either one alone is enough for the launcher.
//
// The restart itself needs no root: appmgr watches the Home app and calls android_reboot when it
// dies (analysis/F_appmgr_home/RE_findings.md §2). So _exit() IS the reboot. The flag is synced
// first, so it survives regardless of how abrupt that reboot turns out to be.
// Defined below, with the rest of the power handling. Needed here because "boot to stock" is a
// RESTART — see the comment in boot_to_stock() for why it stopped being an _exit.
void power_action(bool restart);
void update_flash();

void boot_to_sony_receiver();   // with the BT receiver, below

// HAND SONY'S EQ BACK BEFORE LEAVING FOR STOCK. apply_sound_fn selects the 10-band EQ (or Tone
// Control) with SetSelectUsingEq, and the sound service KEEPS that across a restart. The stock
// player on this model draws the six-band and never calls the selector, so it came up with its
// equalizer stored and not in the path: every slider moved and nothing was heard. Reported
// 2026-10-04 (r/walkman, gnzl: "no difference in sound, whatever I do with the EQ", after Boot to
// stock). 1 = Eq6band is where the device sat before Cinder ever called the selector (measured
// 2026-08-17, see effect_abi.hpp EqType).
//
// Source Direct goes with it for the same reason: it bypasses the whole chain, Cinder's Advanced
// page can switch it on, and stock here has no row to switch it off.
//
// Nothing is lost on the way back: a new process has an empty fx_dirty cache, so the next Cinder
// boot re-sends its own selector and Source Direct with the rest of the chain.
//
// THE WRITE HAS TO BE FLUSHED, OR THE RESTART THROWS IT AWAY (issue #35). The sound service stores
// the selector as SS_EQ_USE through ConfigurationService, which keeps it in a RAM cache in front
// of NVP. Only ConfigurationService::Flush, OnSuspend, OnEarlySuspend and OnShutdown write that
// cache out (each one calls NvpCache::Flush; libConfigurationService.so, the veneer at 0x24250).
// Our restart is reboot(2), which runs none of them, so stock came up with the last value that did
// reach NVP: Cinder's ten-band, written out by some earlier flush (the Bluetooth services flush;
// Cinder's screen-off does not). Measured on device 2026-10-22: the hand-back left all 93 NVP nodes
// byte-identical, through a screen-off too, until Flush() moved node 052 byte 224 from 2 to 1. The
// same reason sony_rx_write flushes. If the flush fails, the marker stays, and the launcher's helper
// sets the selector again on the way into stock, where no restart follows it.
static bool sony_cfg_flush();
static void stock_handback_fn() {
    cinder_effects_set_tone_system(CINDER_TONE_SYS_EQ6);
    cinder_effects_set_source_direct(0);
    display_backlight_lit();
    const bool kept = sony_cfg_flush();
    clog_(kept ? "boot-to-stock: handed the EQ selector back to the six-band, Source Direct off, flushed"
               : "boot-to-stock: handed the EQ selector back, but the flush FAILED; the launcher will redo it");
    if (kept) ::unlink("/data/cinder/eq_owned");
}

void boot_to_stock() {
    bool armed = false;
    for (const char* p : { "/data/cinder/once_stock", "/contents/cinderhome_once" }) {
        FILE* f = std::fopen(p, "w");
        if (f) { std::fclose(f); armed = true; clog_(p); }
    }
    ::sync();
    if (!armed) {
        // Nothing written => a restart now would just come back to Cinder. Say so and stay put,
        // rather than rebooting the device for no reason.
        clog_("boot-to-stock: could NOT arm the flag on either filesystem — staying on Cinder");
        return;
    }
    clog_("boot-to-stock: armed; restarting into the Sony player");
    // Guarded, and AFTER the flag is on disk: if the sound service is not answering, the restart
    // still happens and still lands on stock — only the hand-back is lost.
    run_guarded("boot-to-stock: hand the EQ back", 4, stock_handback_fn);
    fm_release_capture();
    // The soundscape line is read by SoundServiceFw, which runs under Sony's player too: a stale
    // one would keep the rain going over stock's music. tmpfs is cleared by the restart, but say
    // so now rather than trust the order of what follows.
    ::unlink("/tmp/cinder_ambient");
    // WE RESTART THE DEVICE OURSELVES. This used to _exit(0) and rely on appmgr rebooting us.
    // It does not: appmgr never respawns the launcher (analysis/F_appmgr_home/RE_findings.md §3
    // is about the RESPAWN path, and the launcher's own rc=0 note recorded the assumption without
    // it ever having been tested), so the exit left the device with NO Home app — a dead screen
    // whose only way out is a held power button.
    //
    // Reported 2026-09-09: "the boot to Sony button doesn't actually start a restart". That is
    // not a cosmetic bug. The forced power-cycle it makes the user perform is an unclean shutdown,
    // and one of them landed inside a media rescan the same evening and corrupted /db/MTPDB.dat
    // (see db_snapshot_keep() for what now survives that).
    //
    // ORDER MATTERS: the flag is written and sync()'d ABOVE, before anything else runs. Keep it
    // that way — power_action() syncs again, but the flag being on disk is what makes even a
    // hand power-cycle land on stock.
    //
    // power_action() only RETURNS when the helper failed. Do NOT _exit here in that case: the
    // whole fault being fixed is a Home app that exits without a restart behind it. Staying up
    // with the flag armed means the next restart — by any route — still goes to stock.
    power_action(true);
    clog_("boot-to-stock: the restart helper did not fire — staying on Cinder. The flag IS armed, "
          "so the next restart still lands on the Sony player.");
    cinder_toast("Restart failed \u2014 reboot by hand");
}

// Power off / Restart. Goes through the setuid-root cinder-power helper (reboot(2)), NOT through
// PowerMgrServiceClient — measured 2026-07-28, Sony's Reboot() froze the player and
// SetStatus(PowerOff) only slept it, because shutdown is a two-phase barrier across every
// registered service and Cinder-as-Home-app never acknowledges its phase. See src/cinder-power.c.
//
// NOT run_guarded: on success this call never returns (the machine goes down inside it), and the
// guard's whole job is to _exit on a call that does not return — which would trip the launcher's
// bad-boot counter on the one path that is SUPPOSED to take the device away. If the helper is
// missing or lost its setuid bit, system() returns promptly and we log a real cause and stay up.
// How long an automatic caller waits before trying again after the helper came back. A power-off
// that failed because the setuid bit is gone will fail identically a second later, and both
// automatic callers sit inside the ~1 Hz housekeeping tick — so without this they fork the helper
// once a second for the life of the process. Measured off-device (cinder-home/harness,
// `autooff-idle`): 3,541 attempts and 10,623 flushed log lines in ONE virtual hour.
const long POWER_RETRY_MS = 300000;   // five minutes

void power_action(bool restart) {
    const char* verb = restart ? "restart" : "off";
    // The helper does not return when it works, so this only ever counts FAILURES. The first few
    // are worth a log line; after that the message is the same one forever and every line is an
    // fflush to /contents. A user-initiated power-off still always ATTEMPTS — it is only the
    // narration that stops.
    static int fails = 0;
    const bool speak = fails < 3;
    char m[160];
    if (speak) {
        std::snprintf(m, sizeof m, "power: %s confirmed — exec cinder-power %s", verb, verb);
        clog_(m);
    }
    // Write the resume state at its true value before the machine goes down. The 1 Hz saver is
    // rate-limited to 5 s, so without this a deliberate power-off would come back up to five
    // seconds behind where the user actually stopped.
    cinder_resume_flush();
    // Sync BEFORE the helper, not only inside it: /contents is vfat holding the settings file and
    // this log, and the helper's own remount-ro can legitimately fail with EBUSY while we still
    // hold the log open. Two syncs cost nothing next to a shutdown.
    std::fflush(nullptr);
    ::sync();
    std::snprintf(m, sizeof m, "/system/vendor/cinder/bin/cinder-power %s", verb);
    int rc = std::system(m);
    // Reached only on failure — the helper does not return when reboot(2) succeeds.
    fails++;
    if (speak) {
        std::snprintf(m, sizeof m,
                      "power: %s FAILED (cinder-power rc=%d) — helper missing or setuid bit lost; "
                      "staying up", verb, rc);
        clog_(m);
        if (fails == 3)
            clog_("power: the helper has failed three times — it is not coming back this session "
                  "(reinstall to restore the setuid bit); further failures will not be logged");
    }
}

// Settings ▸ Wi-Fi ▸ Install Cinder v…, once the worker has staged the release on /contents: the
// same helper sets Sony's update flag and restarts, and Sony's updater runs the staged .UPG exactly
// as after a PC install. Returns only on failure; the row says so and the files stay staged, so
// the PC installer or a second try picks up from there.
void update_flash() {
    clog_("update: staged -> exec cinder-power update");
    cinder_resume_flush();
    std::fflush(nullptr);
    ::sync();
    int rc = std::system("/system/vendor/cinder/bin/cinder-power update");
    rc = rc == -1 ? -1 : ((rc >> 8) & 0xff);
    char m[160];
    std::snprintf(m, sizeof m, "update: cinder-power update FAILED rc=%d — staying up", rc);
    clog_(m);
    std::snprintf(m, sizeof m, "Could not start the update (code %d)", rc);
    cinder_update_failed(m);
}

// CPU settings only root can write, through the same setuid helper (src/cinder-power.c: `sched`,
// `cap`, `uncap`; every value is hard-coded there). Measured on Walkman One 2026-09-28, docs/AUDIT_
// 2026-09-28_power_sound_w1.md P6/P7. `/contents/cinder_no_cpu_tune` turns both off, checked on
// every call — except `uncap`, so the file can never strand the clock at 1040. A helper that fails three times (missing, setuid bit lost) is not asked again this
// session, and only those three failures are logged.
bool cpu_tune(const char* verb) {
    static int fails = 0;
    if (fails >= 3) return false;
    if (std::strcmp(verb, "uncap") != 0) {
        if (adv_on("no_cpu_tune")) return false;
    }
    char cmd[96];
    std::snprintf(cmd, sizeof cmd, "/system/vendor/cinder/bin/cinder-power %s", verb);
    const int rc = std::system(cmd);
    if (rc == 0) return true;
    ++fails;
    char m[160];
    std::snprintf(m, sizeof m, "cpu: cinder-power %s FAILED (rc=%d)%s", verb, rc,
                  fails >= 3 ? " — not asking again this session" : "");
    clog_(m);
    return false;
}

// Sound > Advanced > Linear headphone amp (adv flag bit 5), called once a second. The CXD3778GF's
// linear amp instead of Sony's S-Master class-D: measured louder, cleaner and flatter into a line
// input, NOT yet into headphones (analysis/RE_headphone_amp_modes.md), hence opt-in. The setting
// survives codec standby but Sony's wired-headphone service sits on the same control next to its
// jack-insert handling, so while it is on this re-asserts it whenever the control reads S-Master.
// While it is off the control is never touched — except once on the switch-off itself, to put
// S-Master back. cinder_codec.h has the register-level detail.
// Sound ▸ Advanced ▸ DAC EQ: the codec's own five-biquad EQ (cinder-home/src/codec_eq.h,
// analysis/RE_codec_tone_table.md). The table lives in a root-only proc node, so the setuid
// cinder-voltable builds and writes it from five whole numbers. Held FLAT while Source Direct is
// on: that row promises every effect is bypassed, and this is one.
//
// Only ever runs the helper when the EFFECTIVE curve changes. SoundChanged calls this too (it is
// how a Source Direct flip reaches here, since the shell gets one action per input), so on an
// ordinary effect toggle it costs a compare. At boot nothing is known yet, but a flat curve is what
// Sony's boot script just loaded, so flat is skipped then as well.
//
// GUARD_FATAL (run_watchdog_only): system() owns a child and swaps signal dispositions, and the
// FFI read holds a Rust mutex, so a hang here must not be unwound. No Sony service is involved.
void apply_dac_eq() {
    static signed char last[5];
    static bool known = false;
    static int missing_said = 0;
    signed char b[5] = {0, 0, 0, 0, 0};
    if (cinder_get_dac_eq(b) != 5) return;
    if (cinder_get_adv_flags() & 1) std::memset(b, 0, sizeof b);   // Source Direct
    const bool flat = !b[0] && !b[1] && !b[2] && !b[3] && !b[4];
    if (known ? std::memcmp(b, last, sizeof b) == 0 : flat) {
        if (!known) { std::memcpy(last, b, sizeof b); known = true; }
        return;
    }
    static const char kHelper[] = "/system/vendor/cinder/bin/cinder-voltable";
    if (::access(kHelper, X_OK) != 0) {
        if (missing_said++ == 0)
            clog_("dac eq: cinder-voltable is not installed — the DAC EQ cannot be applied "
                  "(install with the volume-curve component)");
        return;
    }
    char cmd[160];
    std::snprintf(cmd, sizeof cmd, "%s eq %d %d %d %d %d", kHelper, b[0], b[1], b[2], b[3], b[4]);
    const int rc = std::system(cmd);
    const int code = (rc == -1) ? -1 : ((rc >> 8) & 0xff);
    const char* what;
    switch (code) {
        case 0:  what = "applied"; break;
        case 2:  what = "REJECTED: a gain outside -24..12"; break;
        case 3:  what = "REFUSED: helper is not setuid root"; break;
        case 4:  what = "no Sony tone table found to build on"; break;
        case 5:  what = "the write to the codec node failed"; break;
        default: what = "unknown result"; break;
    }
    char m[200];
    std::snprintf(m, sizeof m, "dac eq: %d %d %d %d %d (half-dB)%s -> rc=%d (%s)",
                  b[0], b[1], b[2], b[3], b[4],
                  (cinder_get_adv_flags() & 1) ? " [Source Direct: flat]" : "", code, what);
    clog_(m);
    // Remember it only once it landed, so a failed attempt is retried on the next change.
    if (code == 0) { std::memcpy(last, b, sizeof b); known = true; }
}

// ── NOISE CANCELLING (issue #27; analysis/RE_noise_cancel.md) ─────────────────────────────────
//
// Sony's NcServiceImpl does nothing but write four codec controls BY ITEM NAME: the earphone
// model (`noise cancel headphone type`, which the plug cannot report — stock asks the user), the
// NC gain, then `noise cancel mode`. The kernel's NC module then engages only on the jack, with a
// 5-pin plug, and a model other than `other`. This does the same writes from the UI's choice,
// once per change and again after every plug-in. Nothing happens without a 5-pin plug.
//
// Walkman One never loads that module (its load_sony_driver drops the insmod and the gain
// tables), so the first time NC is switched on with the earphones in, `cinder-voltable nc-load`
// loads it and its data. On stock it is already loaded and the helper returns at once.
//
// While NC is on the codec is kept out of standby and the SoC out of RAM suspend: both power the
// DNC engine down, and noise cancelling with nothing playing is a normal way to use it.
bool g_nc_on = false;
const int JACK_5PIN = 3;   // `jack status se`: none, 3pin, 4pin, 5pin, antenna

static int jack_se_cached();   // with the jack state, below
void nc_tick() {
    static int last_plug = -1;
    static char applied[48] = "";
    static bool loaded = false;
    static int load_tries = 0;
    const bool plug = jack_se_cached() == JACK_5PIN;
    if ((int)plug != last_plug) {
        struct stat st;
        cinder_set_nc_plug(plug, ::stat("/system/usr/share/audio_dac/ambient480_nw500n.bin", &st) == 0);
        if (plug || last_plug == 1)
            clog_(plug ? "nc: Sony NC earphones in (5-pin plug)" : "nc: NC earphones out");
        last_plug = plug;
        applied[0] = 0;
        if (!plug && g_nc_on) {
            cinder_codec_set_enum_item("noise cancel mode", "off");
            g_nc_on = false;
        }
    }
    if (!plug) return;
    char mode[16], model[16], want[48];
    if (!cinder_get_nc(mode, model, (int)sizeof mode)) return;
    std::snprintf(want, sizeof want, "%s %s", mode, model);
    if (std::strcmp(want, applied) == 0) return;
    const bool on = std::strcmp(mode, "off") != 0;
    if (on && !loaded && load_tries < 2) {
        ++load_tries;
        static const char kHelper[] = "/system/vendor/cinder/bin/cinder-voltable";
        static int rc = -1;
        rc = -1;
        if (::access(kHelper, X_OK) == 0)
            run_watchdog_only("nc: load the NC engine", 10, []() {
                const int r = std::system("/system/vendor/cinder/bin/cinder-voltable nc-load");
                rc = (r == -1) ? -1 : ((r >> 8) & 0xff);
            });
        loaded = rc == 0;
        char m[96];
        std::snprintf(m, sizeof m, "nc: cinder-voltable nc-load -> rc=%d%s", rc,
                      rc == 0 ? "" : " (noise cancelling cannot engage)");
        clog_(m);
    }
    // Awake first: the module programs the DNC block over I2C the moment the mode is written,
    // and a codec in standby does not answer.
    if (on) cinder_codec_set_standby(0);
    int bad = cinder_codec_set_enum_item("noise cancel headphone type", model);
    // Sony's gain 0 of its -15..+15; this player reads 0 (the weakest) when nothing set it.
    if (on) bad |= cinder_codec_set_int("user noise cancel gain", 15);
    bad |= cinder_codec_set_enum_item("noise cancel mode", mode);
    char st[24] = "?";
    cinder_codec_describe("noise cancel status", st, sizeof st);
    char m[128];
    std::snprintf(m, sizeof m, "nc: mode %s, earphones %s -> %s, status %s", mode, model,
                  bad ? "a write FAILED" : "written", st);
    clog_(m);
    g_nc_on = on && !bad;
    std::snprintf(applied, sizeof applied, "%s", bad ? "" : want);
}

// A balanced plug (NW-ZX300, 4.4 mm) has its own amplifier, S-Master BTL, on the same control. Writing
// either of the other two there takes the sound away from that jack, so while it is in, or while the
// control reads BTL, nothing is written. The choice waits for the 3.5 mm jack.
static bool jack_balanced();   // with the jack state, below
void hp_amp_tick() {
    static int last_want = 0;
    static int fails = 0;
    const int want = (cinder_get_adv_flags() >> 5) & 1;
    if ((want || last_want) && (jack_balanced() || cinder_codec_get_hp_amp() == 2)) return;
    if (!want) {
        if (last_want && cinder_codec_set_hp_amp_linear(0) == 0)
            clog_("hp amp: S-Master restored (Sony's default)");
        last_want = 0;
        return;
    }
    const int cur = cinder_codec_get_hp_amp_linear();
    if (cur == 1) {
        last_want = 1;
        return;
    }
    if (cur == 0 && cinder_codec_set_hp_amp_linear(1) == 0) {
        static int said = 0;
        if (said < 5) {
            ++said;
            clog_(last_want ? "hp amp: something set S-Master back -> linear re-asserted"
                            : "hp amp: linear amplifier on (experimental)");
        }
    } else if (fails < 3) {
        ++fails;
        clog_(cur < 0 ? "hp amp: `headphone amp` control unavailable"
                      : "hp amp: switching to the linear amp FAILED");
    }
    last_want = 1;
}

// Settings > Date & time > SET CLOCK. Hands the epoch to the setuid helper, which is the only
// thing on this device that can move either clock: settimeofday(2) and RTC_SET_TIME both want
// CAP_SYS_TIME, and cinder-home runs as uid 100 (system) with an empty capability set.
//
// The epoch is an INTEGER from the UI, already clamped by cinder-ui to the same 2001..2038 range
// the helper enforces independently — so unlike apply_volume's control name (which comes from a
// user-writable file on /contents) there is no string here to character-check. It is still printed
// with %lld into a fixed buffer and nothing else from the UI reaches the command line.
static void apply_clock() {
    long long epoch = cinder_get_clock_epoch();
    char cmd[128];
    std::snprintf(cmd, sizeof cmd,
                  "/system/vendor/cinder/bin/cinder-clock set %lld", epoch);
    int rc = std::system(cmd);
    // system() returns a wait status; the helper's own code is in the low byte of the exit status.
    int code = (rc == -1) ? -1 : ((rc >> 8) & 0xff);
    char m[192];
    const char *what;
    switch (code) {
        case 0:  what = "system clock + RTC set"; break;
        case 5:  what = "system clock set, RTC WRITE FAILED (will not survive a power cycle)"; break;
        case 2:  what = "REJECTED: epoch outside 2001..2038 or malformed"; break;
        case 3:  what = "REFUSED: helper is not setuid root"; break;
        case 4:  what = "settimeofday failed"; break;
        default: what = "unknown result"; break;
    }
    std::snprintf(m, sizeof m, "clock: set %lld -> rc=%d (%s)", epoch, code, what);
    clog_(m);
    // Push the new time straight back, so the Settings row and the status bar do not wait for the
    // next housekeeping tick to stop showing the old one.
    if (code == 0 || code == 5) cinder_set_clock_epoch((long long)::time(nullptr));
}
