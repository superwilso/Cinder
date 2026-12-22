/* cinder-msc — setuid-root helper for the USB mass-storage handoff.
 *
 * WHY THIS EXISTS. USB-MSC has never worked from Cinder, and every earlier fix aimed at the wrong
 * layer (trigger ordering, the gadget enable-cycle, a remount on exit). MEASURED on device
 * 2026-07-28, the real cause is that BOTH privileged steps are root-only and cinder-home runs as
 * uid `system` with an empty capability set:
 *
 *   1. BINDING THE LUN. Writing "/emmc@contents" to f_mass_storage/lun/file makes the KERNEL open
 *      the backing block device using the CALLER's credentials. /dev/block/mmcblk0p29 is
 *      `brw------- root root`, so that open is EACCES, the sysfs write fails, and the node stays
 *      empty — the host enumerates a reader with NO MEDIUM. The sysfs node itself is 0666
 *      system:system, so the write LOOKS permitted and `echo` returns 0 either way. That is why
 *      this presented as a race for weeks: it never was one.
 *        As root: write, read back "/dev/block/mmcblk0p29", host sees the 55.9 GB volume. First try.
 *
 *   2. SWITCHING THE GADGET. `setprop sys.sony.config msc` is refused by the property service for
 *      uid system — the property simply stays "adb", so init's `on property:sys.sony.config=msc`
 *      block never ran AT ALL. Cinder's log line "init never reported sys.usb.state=mass_storage,
 *      adb" was reporting exactly this and was read as a timeout.
 *
 * So the whole sequence moves in here, where it runs in one root context. Same shape as
 * cinder-umount / cinder-gpunode / cinder-power: static musl, chmod 4755 root, and exactly two
 * hard-coded verbs with nothing caller-supplied.
 *
 * ORDER MATTERS AND IS NOT ARBITRARY. /contents must be unmounted BEFORE the gadget binds it, or
 * the host and the kernel have the same vfat mounted twice and the volume corrupts. On the way
 * back, the LUN must be released BEFORE /contents is remounted, for the same reason.
 */
#include "clean_env.h"
#include <sys/mount.h>
#include <sys/stat.h>
#include <stdio.h>
#include <string.h>
#include <unistd.h>
#include <stdlib.h>
#include <errno.h>
#include <fcntl.h>
#include <dirent.h>
#include <time.h>
#include <sys/syscall.h>

#define LUN0 "/sys/class/android_usb/android0/f_mass_storage/lun/file"
#define LUN1 "/sys/class/android_usb/android0/f_mass_storage/lun1/file"
#define INTERNAL "/emmc@contents"           /* -> /dev/block/mmcblk0p29 */
#define SDCARD   "/dev/block/mmcblk1p1"

/* Every child command carries its own environment INLINE rather than relying on ours.
 *
 * Being setuid is why: exec of a setuid binary sets AT_SECURE and the loader strips
 * LD_LIBRARY_PATH, so children inherit an environment with no library path at all. `setprop` and
 * `getprop` are toolbox applets that link /system/lib/libcutils.so, and on this hybrid device
 * /system/lib is NOT on the loader's default search path — so they die with
 *     setprop: error while loading shared libraries: libcutils.so: cannot open shared object file
 * and the gadget switch silently never happens. MEASURED 2026-07-28, twice: first as "MSC behaves
 * differently from inside the app than from an adb shell" (the shell is not setuid and keeps its
 * environment), then again after a setenv() in main failed to reach the child.
 *
 * Setting it in the command string is what actually works, because the SHELL applies it to the
 * child regardless of what our own environ contains. Absolute paths for the same reason: PATH is
 * no more trustworthy here than LD_LIBRARY_PATH. */
#define ENVP "LD_LIBRARY_PATH=/system/lib:/vendor/lib "
#define SETPROP ENVP "/system/bin/setprop "
#define GETPROP ENVP "/system/bin/getprop "

static int write_node(const char *path, const char *val)
{
    FILE *f = fopen(path, "w");
    if (!f) return -1;
    fputs(val, f);
    /* fclose reports the deferred write error — the whole point here, since a failed sysfs write
     * is exactly the silent failure this helper exists to make visible. */
    return fclose(f) == 0 ? 0 : -1;
}

static int node_is_bound(const char *path)
{
    char buf[192] = {0};
    FILE *f = fopen(path, "r");
    if (!f) return 0;
    if (!fgets(buf, sizeof buf, f)) buf[0] = 0;
    fclose(f);
    for (char *p = buf; *p; ++p)
        if (*p != ' ' && *p != '\t' && *p != '\n') return 1;
    return 0;
}

static int is_mounted(const char *mp)
{
    char line[512];
    FILE *f = fopen("/proc/mounts", "r");
    if (!f) return 0;
    int hit = 0;
    size_t n = strlen(mp);
    while (fgets(line, sizeof line, f)) {
        const char *sp = strchr(line, ' ');
        if (!sp) continue;
        if (strncmp(sp + 1, mp, n) == 0 && sp[1 + n] == ' ') { hit = 1; break; }
    }
    fclose(f);
    return hit;
}

/* ── exFAT cards ────────────────────────────────────────────────────────────────────────────────
 * Any card over 32 GB is exFAT (SDXC), and the Walkman formats a big card that way itself. Sony
 * mounts one through FUSE — StorageMgr runs /system/bin/mount.exfat, which starts an `exfatfuse`
 * daemon — and this helper used to know only vfat: after a mass-storage session it tried a vfat
 * mount twelve times, failed every time, and the card stayed unmounted for the rest of the boot.
 * Reported 2026-09-13 with a 1 TB card the player had formatted.
 *
 * Told apart by the boot sector rather than by a mount attempt: exFAT writes the OEM name
 * "EXFAT   " at offset 3, and no FAT variant does. */
static int is_exfat(const char *dev)
{
    unsigned char bs[11];
    int fd = open(dev, O_RDONLY);
    if (fd < 0) return 0;
    ssize_t got = pread(fd, bs, sizeof bs, 0);
    close(fd);
    return got == (ssize_t)sizeof bs && memcmp(bs + 3, "EXFAT   ", 8) == 0;
}

/* Is an exfatfuse daemon still serving `dev`? umount(2) returning is not the end of a FUSE
 * filesystem: the daemon then flushes whatever it buffered (Sony mounts with batch_sync) and exits
 * on its own schedule. Pointing the gadget at the card before it has gone would give the PC and the
 * daemon the same exFAT to write at once — the two-writer corruption this file exists to prevent. */
static int exfatfuse_alive(const char *dev)
{
    DIR *pd = opendir("/proc");
    if (!pd) return 0;
    struct dirent *pe;
    int alive = 0;
    while (!alive && (pe = readdir(pd))) {
        if (pe->d_name[0] < '1' || pe->d_name[0] > '9') continue;
        char path[288], args[512];   /* d_name can be 255 bytes as far as the compiler knows */
        snprintf(path, sizeof path, "/proc/%s/cmdline", pe->d_name);
        FILE *f = fopen(path, "r");
        if (!f) continue;
        size_t n = fread(args, 1, sizeof args - 1, f);
        fclose(f);
        args[n] = 0;
        /* argv is NUL-separated: look for the daemon's name and the device among the arguments. */
        int is_fuse = 0, has_dev = 0;
        for (size_t i = 0; i < n; i += strlen(args + i) + 1) {
            if (strstr(args + i, "exfatfuse")) is_fuse = 1;
            if (strcmp(args + i, dev) == 0) has_dev = 1;
        }
        alive = is_fuse && has_dev;
    }
    closedir(pd);
    return alive;
}

/* Remount an exFAT card the way StorageMgr does: Sony's own mount script, with the option string
 * StorageMgr hands it. Both recovered from libStorageMgrServiceFw.so and checked on device
 * 2026-09-13 against an image made with Sony's mkexfatfs: the mount came up as
 * `fuse.exfatfuse rw,nosuid,nodev,relatime,allow_other` with every entry 0777, so cinder-home
 * (uid system) can read and write it. The library also holds a vfat option string; exfatfuse
 * refuses that one ("utf8: option not supported"), which is how the two were told apart.
 *
 * The script waits on /proc/mounts itself (up to 30 s, from /etc/exfatfuse.conf) and exits 0 only
 * once the mount exists. PATH and LD_LIBRARY_PATH are inline and are StorageMgr's own values, for
 * the AT_SECURE reason ENVP documents: the script calls busybox, grep, sed and awk by name. One
 * retry, and only after a FAST failure — the gadget can still hold the card for a moment after the
 * LUN is cleared, but a slow failure is the script's own timeout and repeating it only doubles it. */
static void remount_exfat_sd(void)
{
    for (int attempt = 0; attempt < 2 && !is_mounted("/contents_ext"); ++attempt) {
        if (attempt) usleep(1000000);
        /* MONOTONIC: this is a duration, and the wall clock can step (a date set by hand, the
         * 2038 wrap). */
        struct timespec ts0, ts1;
        clock_gettime(CLOCK_MONOTONIC, &ts0);
        int rc = system("LD_LIBRARY_PATH=/system/lib:/system/usr/local/lib:/usr/lib:/usr/local/lib "
                        "PATH=/bin:/usr/bin:/sbin:/xbin:/system/bin:/system/usr/bin:/system/sbin "
                        "/system/bin/mount.exfat " SDCARD " /contents_ext "
                        "-o batch_sync,waitonfat,noatime,iocharset=UTF-8");
        if (is_mounted("/contents_ext")) {
            fprintf(stderr, "cinder-msc: exFAT SD card remounted at /contents_ext\n");
            return;
        }
        clock_gettime(CLOCK_MONOTONIC, &ts1);
        long took = (long)(ts1.tv_sec - ts0.tv_sec);
        fprintf(stderr, "cinder-msc: exFAT SD card did not remount (mount.exfat rc=%d, %lds)\n",
                rc, took);
        if (took > 5) return;
    }
}

/* A REAL unmount, never a lazy one.
 *
 * This used to fall back to umount2(MNT_DETACH), which was actively dangerous here. MNT_DETACH
 * succeeds even when a process still holds an fd: the mount point disappears, but the filesystem
 * stays live until that fd closes. The very next thing msc_on does is point the gadget LUN at the
 * same block device — so the PC would get write access to a vfat the device still has mounted
 * internally, with two independent writers and no coordination. That is the corruption this file's
 * header warns about, reintroduced by the escape hatch meant to avoid a failure.
 *
 * So: plain umount(2) only, retried while holders drop. If it will not come clean, say so and let
 * the caller abort with everything still mounted — a mass-storage handoff that does not happen is a
 * far better outcome than one that eats the user's library. */
static int unmount_hard_for(const char *mp, int tries)
{
    for (int i = 0; i < tries; ++i) {
        if (!is_mounted(mp)) return 0;
        if (umount(mp) == 0) return 0;
        usleep(250000);
    }
    if (is_mounted(mp)) {
        fprintf(stderr, "cinder-msc: %s will not unmount cleanly (errno=%d) — refusing the lazy "
                        "unmount; something still holds it\n", mp, errno);
        return -1;
    }
    return 0;
}

static int unmount_hard(const char *mp) { return unmount_hard_for(mp, 12); }

static void wait_prop(const char *prop, const char *want, int tenths)
{
    char cmd[160], buf[96];
    snprintf(cmd, sizeof cmd, GETPROP "%s", prop);
    for (int i = 0; i < tenths; ++i) {
        FILE *p = popen(cmd, "r");
        if (p) {
            buf[0] = 0;
            if (fgets(buf, sizeof buf, p)) buf[strcspn(buf, "\r\n")] = 0;
            pclose(p);
            if (strcmp(buf, want) == 0) return;
        }
        usleep(100000);
    }
}

static int msc_on(void)
{
    int rc = 0;

    /* 1) Free the volumes FIRST. Handing a still-mounted vfat to the host corrupts it. */
    if (unmount_hard("/contents") != 0) {
        fprintf(stderr, "cinder-msc: /contents will not unmount — aborting, nothing changed\n");
        return 1;                         /* leave the gadget alone; the UI stays usable */
    }
    /* The SD is NOT unmounted here. Reported 2026-08-16 as "in msc mode the sd card is not
     * readable", and the log said why: `/contents_ext will not unmount cleanly (errno=16)`.
     *
     * The asymmetry is the point. cinder-home releases the playing sequence before calling us, but
     * PlayerService closes the media file on ITS own schedule — so when the track being played
     * lives on the card, /contents_ext is still held for a moment after /contents is already free.
     * Three seconds of retries here, BEFORE the gadget switch, was not enough, and failing at this
     * point meant the card was skipped for the whole session.
     *
     * So the card is dealt with AFTER the internal handoff instead: the gadget switch and the LUN0
     * bind take a second of their own, which is time the holder gets for free, and a card that is
     * still busy after that costs the user nothing that has not already succeeded. */

    /* 2) Switch the gadget through init, so adbd, idProduct and the function list end up exactly
     *    as stock expects. As root the property is accepted and the block actually runs. */
    if (system(SETPROP "sys.sony.config msc") != 0)
        fprintf(stderr, "cinder-msc: setprop returned non-zero\n");
    /* init's block ends with `setprop sys.usb.state $sys.usb.config`, so that is the completion
     * signal. It also does enable 0 -> functions -> enable 1, which CLEARS lun/file — which is why
     * the LUN is bound after this wait and never before it. */
    wait_prop("sys.usb.state", "mass_storage,adb", 60);

    /* 3) Bind the media. The LUN is removable, so this is a media-INSERT: the host sees the disk
     *    appear with no re-enumeration. Verify the readback — a failed write is silent. */
    for (int i = 0; i < 8 && !node_is_bound(LUN0); ++i) {
        write_node(LUN0, INTERNAL);
        if (node_is_bound(LUN0)) break;
        usleep(250000);
    }
    if (!node_is_bound(LUN0)) {
        fprintf(stderr, "cinder-msc: LUN0 would not bind %s — host will see no medium\n", INTERNAL);
        rc = 1;
    }
    /* SD card, best effort: a missing or busy card must not fail the internal handoff — but it
     * must also not fail SILENTLY, which is what the old one-line attempt did. Say what happened
     * either way, so "the card is not readable" is answerable from the log. */
    struct stat st;
    if (stat(SDCARD, &st) != 0) {
        fprintf(stderr, "cinder-msc: no SD card (%s absent) — one drive offered\n", SDCARD);
        return rc;
    }
    /* Eight seconds. The holder is a Sony service closing a file it was told to release, not a
     * deadlock, so it resolves in well under that — and the whole budget is only spent in the case
     * that would otherwise have lost the card entirely. */
    if (unmount_hard_for("/contents_ext", 32) != 0) {
        fprintf(stderr, "cinder-msc: SD card still busy after 8 s — offering the internal drive "
                        "only. Stop playback from the card and re-enter mass storage.\n");
        return rc;
    }
    if (is_exfat(SDCARD)) {
        /* Ten seconds for exfatfuse to flush and exit; see exfatfuse_alive for why the gadget
         * must not be pointed at the card while it is still there. */
        for (int i = 0; i < 40 && exfatfuse_alive(SDCARD); ++i) usleep(250000);
        if (exfatfuse_alive(SDCARD)) {
            fprintf(stderr, "cinder-msc: SD card is exFAT and its exfatfuse daemon is still running "
                            "10 s after the unmount — offering the internal drive only, rather than "
                            "hand the PC a card that is still being written\n");
            return rc;
        }
    }
    for (int i = 0; i < 8 && !node_is_bound(LUN1); ++i) {
        write_node(LUN1, SDCARD);
        if (node_is_bound(LUN1)) break;
        usleep(250000);
    }
    if (node_is_bound(LUN1))
        fprintf(stderr, "cinder-msc: SD card offered on LUN1 (%s)\n", SDCARD);
    else
        fprintf(stderr, "cinder-msc: LUN1 would not bind %s — host will see an empty second "
                        "drive\n", SDCARD);
    return rc;
}

static int msc_off(void)
{
    /* Release the media BEFORE remounting, or the host and the kernel hold the same vfat at once. */
    write_node(LUN0, "\n");
    write_node(LUN1, "\n");

    /* Back to the stock adb composition. init's adb block ends with `start mount_msc1`, which is
     * what remounts /contents — but mount_msc1 is `oneshot`, so if it has already run this boot
     * init will NOT run it again and the mount silently never happens. Hence the explicit retry. */
    system(SETPROP "sys.sony.config adb");
    for (int i = 0; i < 50 && !is_mounted("/contents"); ++i) usleep(100000);

    if (!is_mounted("/contents")) {
        system(SETPROP "ctl.start mount_msc1");
        for (int i = 0; i < 50 && !is_mounted("/contents"); ++i) usleep(100000);
    }
    /* Last resort: mount it ourselves. We are root; there is no reason to leave the user's library
     * missing because an init service would not re-run.
     *
     * THE OPTIONS ARE NOT OPTIONAL. vfat defaults to fmask/dmask 0022-or-0077, i.e. root-only —
     * and cinder-home is uid `system`, so a "successful" default mount hands back a library it
     * cannot read. That failure looks exactly like an empty library rather than a mount problem.
     * These are stock's own options, copied from /proc/mounts on a healthy boot; MS_NOEXEC and
     * MS_NOATIME match too (and /data and /contents being noexec is load-bearing elsewhere). */
    static const char kVfat[] = "fmask=0000,dmask=0000,allow_utime=0022,codepage=437,"
                                "iocharset=iso8859-1,shortname=mixed,utf8,errors=remount-ro";
    char opts[256];
    /* Never while the PC still has it: a drive the host has locked keeps its LUN, and two writers
     * on one vfat is the corruption the order above exists to prevent. The app tries again. */
    for (int i = 0; i < 20 && (node_is_bound(LUN0) || node_is_bound(LUN1)); ++i) {
        write_node(LUN0, "\n");
        write_node(LUN1, "\n");
        usleep(100000);
    }
    if (!is_mounted("/contents") && node_is_bound(LUN0)) {
        fprintf(stderr, "cinder-msc: the PC still holds the drive - not mounting it here\n");
        return 1;
    }
    if (!is_mounted("/contents")) {
        snprintf(opts, sizeof opts, "%s,discard", kVfat);   /* internal is mounted with discard */
        if (mount(INTERNAL, "/contents", "vfat", MS_NOEXEC | MS_NOATIME, opts) != 0)
            fprintf(stderr, "cinder-msc: mount /contents failed errno=%d\n", errno);
    }
    /* The SD is worth retrying rather than reporting once: the gadget can still be holding the
     * block device for a moment after the LUN is cleared, and a missing SD library looks to the
     * user like their music vanished. Nothing mounts /contents_ext except a Sony service at boot,
     * so if we give up here it stays gone for the rest of the boot. */
    if (node_is_bound(LUN1)) {
        fprintf(stderr, "cinder-msc: the PC still holds the SD card - not mounting it here\n");
    } else if (!is_mounted("/contents_ext") && access(SDCARD, F_OK) == 0 && is_exfat(SDCARD)) {
        remount_exfat_sd();   /* a vfat mount of an exFAT card can only fail — see is_exfat */
    } else {
        for (int i = 0; i < 12 && !is_mounted("/contents_ext"); ++i) {
            if (mount(SDCARD, "/contents_ext", "vfat", MS_NOEXEC | MS_NOATIME, kVfat) == 0) break;
            if (i == 11) fprintf(stderr, "cinder-msc: mount /contents_ext failed errno=%d\n", errno);
            usleep(250000);
        }
    }

    if (!is_mounted("/contents")) {
        fprintf(stderr, "cinder-msc: /contents did NOT come back\n");
        return 1;
    }
    return 0;
}

/* USB-DAC (UAC gadget): the Walkman becomes a USB sound card for the PC.
 *
 * Same root-only property as the MSC handoff above, and it failed the same silent way: cinder-home
 * is uid `system`, so its `setprop sys.sony.config uac` was REFUSED by the property service and the
 * property just stayed "adb" — while the app logged "usb-dac: engaged". init's
 * `on property:sys.sony.config=uac` block therefore never ran, so the gadget was never
 * reconfigured and no PC ever saw a sound card.
 *
 * Much simpler than `msc_on` and deliberately so: UAC only ADDS `audio_func` to the composition
 * (init.usbcfg.rc:46 — `audio_func,adb`, idProduct 0B8C). Nothing is handed to the host, so
 * /contents stays mounted, the library keeps working, and there is nothing to corrupt. That also
 * means the exit path is just the stock composition again.
 *
 * The property is READ BACK rather than assumed. A refused setprop returns 0 from the shell, which
 * is exactly how this went unnoticed for so long. */
static int dac_set(const char *mode, const char *want_state)
{
    char buf[96];
    snprintf(buf, sizeof buf, SETPROP "sys.sony.config %s", mode);
    if (system(buf) != 0)
        fprintf(stderr, "cinder-msc: setprop %s returned non-zero\n", mode);
    /* init's block ends with `setprop sys.usb.state $sys.usb.config`, so that is the completion
     * signal — the same one msc_on waits on. */
    wait_prop("sys.usb.state", want_state, 60);

    snprintf(buf, sizeof buf, GETPROP "sys.usb.state");
    FILE *p = popen(buf, "r");
    buf[0] = 0;
    if (p) {
        if (fgets(buf, sizeof buf, p)) buf[strcspn(buf, "\r\n")] = 0;
        pclose(p);
    }
    if (strcmp(buf, want_state) != 0) {
        fprintf(stderr, "cinder-msc: dac %s FAILED — sys.usb.state is '%s', wanted '%s'\n",
                mode, buf, want_state);
        return 1;
    }
    fprintf(stderr, "cinder-msc: dac %s OK — sys.usb.state=%s\n", mode, buf);
    return 0;
}

static int dac_on(void)  { return dac_set("uac", "audio_func,adb"); }
static int dac_off(void) { return dac_set("adb", "adb"); }

/* usb-rescue: put the gadget back on the bus after a half-finished switch.
 *
 * MEASURED 2026-08-11, and the reason this exists. Every writer of this gadget — init's blocks,
 * UsbMgrServiceFw::UpdateUsbFunction, UsbDeviceConnectionMonitor::SetDeviceType* — does the same
 * sequence: `enable 0` -> ids -> functions -> `enable 1`. If the writer dies, blocks, or is killed
 * between the first and last step, the device is left with enable=0: no adb, no mass storage, no
 * UAC, and NOTHING on the host's bus. Windows stops listing the Walkman entirely, which reads like
 * a dead device and is really a disabled gadget. Only a power-cycle got it back.
 *
 * That is a boot-escape-ladder violation one layer down: the thing that re-enables the gadget must
 * not be the same service whose wedging disabled it. So this path depends on strictly less — a
 * property write, and failing that a direct sysfs write, with no pst service in the loop at all.
 *
 * init's `adb` block is tried FIRST because it also restores functions and the ids; writing
 * `enable 1` by hand only turns the radio back on with whatever half-written composition is there. */
#define ENABLE_NODE "/sys/class/android_usb/android0/enable"

static int usb_rescue(void)
{
    char buf[32] = {0};
    FILE *f = fopen(ENABLE_NODE, "r");
    if (f) {
        if (fgets(buf, sizeof buf, f)) buf[strcspn(buf, "\r\n")] = 0;
        fclose(f);
    }
    if (strcmp(buf, "1") == 0) {
        fprintf(stderr, "cinder-msc: usb-rescue: gadget already enabled — nothing to do\n");
        return 0;
    }
    fprintf(stderr, "cinder-msc: usb-rescue: enable='%s' — the gadget is OFF THE BUS. "
                    "Re-driving init's adb block.\n", buf);
    if (system(SETPROP "sys.sony.config adb") != 0)
        fprintf(stderr, "cinder-msc: usb-rescue: setprop returned non-zero\n");
    wait_prop("sys.usb.state", "adb", 60);

    buf[0] = 0;
    f = fopen(ENABLE_NODE, "r");
    if (f) {
        if (fgets(buf, sizeof buf, f)) buf[strcspn(buf, "\r\n")] = 0;
        fclose(f);
    }
    if (strcmp(buf, "1") == 0) {
        fprintf(stderr, "cinder-msc: usb-rescue: back on the bus via init\n");
        return 0;
    }
    fprintf(stderr, "cinder-msc: usb-rescue: init did not take (enable='%s') — writing the node\n", buf);
    if (write_node(ENABLE_NODE, "1") != 0) {
        fprintf(stderr, "cinder-msc: usb-rescue: write %s failed — a power-cycle is the only way back\n",
                ENABLE_NODE);
        return 1;
    }
    fprintf(stderr, "cinder-msc: usb-rescue: wrote enable=1 directly\n");
    return 0;
}

/* usb-resume: bring the USB port back after a suspend to RAM.
 *
 * MEASURED 2026-09-04 and again 2026-10-04 (the owner, Walkman One): the player suspends and wakes
 * correctly, and afterwards a cable plugged in is not seen by the PC — the musb controller comes
 * back from resume as an idle HOST (`a_idle`) instead of a peripheral. A restart fixed it; so did
 * nothing else that was tried by hand, because with USB down there is no adb to try anything with.
 *
 * So this runs ON the player and writes down what it sees. Graded, and it stops at the first step
 * that works, so the log says which one that was:
 *   0. nothing, if the gadget already reports a host (CONNECTED / CONFIGURED);
 *   1. musb's own role attribute, set to `peripheral`;
 *   2. MediaTek's role override cleared (`0` to mt_usb/mode);
 *   3. the gadget's `enable` 0 then 1 (what every mode switch does — the owner's mass-storage
 *      toggle on 2026-10-04 did this and it was NOT enough, so it is not first);
 *   4. usb_rescue(), init's adb block.
 * Every node is read back and printed: this helper's output IS the experiment. */
#define USB_STATE_NODE "/sys/class/android_usb/android0/state"

static void read_line(const char *path, char *buf, size_t cap)
{
    buf[0] = 0;
    FILE *f = fopen(path, "r");
    if (!f) { snprintf(buf, cap, "(unreadable)"); return; }
    if (fgets(buf, (int)cap, f)) buf[strcspn(buf, "\r\n")] = 0;
    fclose(f);
}

static int usb_has_host(void)
{
    char st[32];
    read_line(USB_STATE_NODE, st, sizeof st);
    return strcmp(st, "CONNECTED") == 0 || strcmp(st, "CONFIGURED") == 0;
}

static int wait_host(int tenths)
{
    for (int i = 0; i < tenths; i++) {
        if (usb_has_host()) return 1;
        usleep(100000);
    }
    return usb_has_host();
}

/* One recovery step: write `val` to `node`, wait up to four seconds for a host, and say what
 * happened. Returns 1 if a host is there afterwards. */
static int usb_resume_step(const char *what, const char *node, const char *val)
{
    char st[32];
    int w = write_node(node, val);
    int ok = wait_host(40);
    read_line(USB_STATE_NODE, st, sizeof st);
    fprintf(stderr, "cinder-msc: usb-resume: %s ('%s' > %s, write %d): state=%s%s\n",
            what, val, node, w, st, ok ? " — BACK" : "");
    return ok;
}

/* The nodes, read on the player 2026-10-04 (there is no `cmode` on this kernel):
 *   MUSB_MODE  musb's own role attribute; reads b_peripheral when healthy; takes host/peripheral/otg
 *   MTUSB_MODE MediaTek's override (mt_usb_store_mode): 0 undoes a forced role, 2 forces host */
#define MUSB_MODE  "/sys/devices/platform/mt_usb/musb-hdrc.0/mode"
#define MTUSB_MODE "/sys/devices/platform/mt_usb/mode"
#define RESUME_DMESG "/contents/cinder_usb_resume_dmesg.txt"

static int usb_resume(void)
{
    char st[32], v[64];
    read_line(USB_STATE_NODE, st, sizeof st);
    read_line("/sys/class/power_supply/usb/online", v, sizeof v);
    fprintf(stderr, "cinder-msc: usb-resume: gadget state=%s, usb online=%s\n", st, v);
    read_line(MUSB_MODE, v, sizeof v);
    fprintf(stderr, "cinder-msc: usb-resume: musb role = %s\n", v);
    if (usb_has_host()) {
        fprintf(stderr, "cinder-msc: usb-resume: a host is there already — nothing to do\n");
        return 0;
    }
    /* The kernel's account of the resume and the plug, kept where a PC can read it: the ring
     * buffer does not survive the restart this fault has always ended in. */
    (void)system("/system/bin/dmesg | /xbin/busybox tail -n 200 > " RESUME_DMESG " 2>/dev/null");

    /* Step 0 is what Sony's own UsbMgrServiceFw does on the resume uevent (SetOtgDevice, read
     * 2026-10-10): `0` (drop any role), then `1`, which in mt_usb_store_mode runs
     * musb_id_pin_sw_work(0) + mt_usb20_sw_connect(1) — the controller stopped and started as a
     * device. Nobody tells that service the mode under Cinder, so it never does it for us. */
    write_node(MTUSB_MODE, "0");
    usleep(1000);
    int ok = usb_resume_step("step 0, Sony's SetOtgDevice", MTUSB_MODE, "1")
          || usb_resume_step("step 1, musb role", MUSB_MODE, "peripheral")
          || usb_resume_step("step 2, MediaTek override cleared", MTUSB_MODE, "0");
    if (!ok) {
        write_node(ENABLE_NODE, "0");
        usleep(500000);
        ok = usb_resume_step("step 3, gadget re-enabled", ENABLE_NODE, "1");
    }
    if (!ok) {
        usb_rescue();
        ok = wait_host(40);
        read_line(USB_STATE_NODE, st, sizeof st);
        fprintf(stderr, "cinder-msc: usb-resume: step 4, init's adb block: state=%s%s\n",
                st, ok ? " — BACK" : " — STILL DOWN (a restart is the way back)");
    }
    read_line(MUSB_MODE, v, sizeof v);
    fprintf(stderr, "cinder-msc: usb-resume: musb role now = %s\n", v);
    (void)system("/system/bin/dmesg | /xbin/busybox tail -n 80 >> " RESUME_DMESG " 2>/dev/null");
    return ok ? 0 : 1;
}

/* The low-latency USB DAC: load llusbdac (cinder-llusbdac, GPLv2, the `llusbdac` component). A fixed
 * path on /system, put there only after its SHA-256 matched the release; nothing caller-supplied.
 * Already loaded = a no-op; `llusbdac-off` (below) unloads it when DAC mode ends. */
#define LLUSBDAC_KO "/system/vendor/cinder/lib/modules/llusbdac.ko"
static int llusbdac_load(void)
{
    char line[256];
    FILE *m = fopen("/proc/modules", "r");
    while (m && fgets(line, sizeof line, m))
        if (strncmp(line, "llusbdac ", 9) == 0) { fclose(m); return 0; }
    if (m) fclose(m);
    int fd = open(LLUSBDAC_KO, O_RDONLY | O_CLOEXEC);
    if (fd < 0) { fprintf(stderr, "cinder-msc: llusbdac: %s not installed\n", LLUSBDAC_KO); return 1; }
    /* gui=0 (cinder-llusbdac's patch): no overlay drawn over Cinder; the USB-DAC screen shows the
     * module's numbers from /proc/llusbdac instead. A module without the option ignores it with a
     * warning in dmesg and still loads. */
    long r = syscall(SYS_finit_module, fd, "gui=0", 0);
    int e = errno;
    close(fd);
    fprintf(stderr, "cinder-msc: llusbdac: finit_module rc=%ld errno=%d\n", r, r ? e : 0);
    return r == 0 ? 0 : 1;
}

/* Unload llusbdac, which puts Sony's own USB audio function back in the gadget table (its
 * module_exit restores slot 8). Upstream says "reboot to unload" because its overlay patches the
 * display engine's code; with gui=0 that patch never happens. Measured 2026-10-26 on the owner's
 * player: load, unload, load, unload, no reboot, and `init audio_func success` after each unload.
 * O_NONBLOCK: refused (EBUSY/EWOULDBLOCK) rather than waiting if anything still holds it. */
static int llusbdac_unload(void)
{
    long r = syscall(SYS_delete_module, "llusbdac", O_NONBLOCK);
    int e = errno;
    fprintf(stderr, "cinder-msc: llusbdac-off: delete_module rc=%ld errno=%d\n", r, r ? e : 0);
    return r == 0 || e == ENOENT ? 0 : 1;   /* ENOENT: not loaded, which is the goal */
}

int main(int argc, char **argv)
{
    if (argc != 2) return 2;
    if (geteuid() != 0) {
        fprintf(stderr, "cinder-msc: not root (setuid bit lost?) — refusing\n");
        return 3;
    }
    /* MAKE THE REAL UID ROOT TOO, BEFORE SPAWNING ANYTHING.
     *
     * cinder-home is uid `system` and this binary is setuid root, so we run with ruid=1000,
     * euid=0. The kernel sets AT_SECURE on any exec where those differ — and that propagates to
     * EVERY descendant, so the loader strips LD_LIBRARY_PATH from the shell we spawn and from
     * `setprop` under it. That is why the toolbox applets kept dying with
     *     libcutils.so: cannot open shared object file
     * even after the path was set in our own environment AND inlined into the command string:
     * the loader was discarding it at exec, not failing to receive it. The identical command from
     * an adb shell worked throughout, because that shell is not setuid.
     *
     * setuid(0) with euid already 0 sets real, effective and saved uid to root, AT_SECURE is not
     * set for our children, and the environment survives. Everything this helper does already
     * requires root, so there is nothing being widened here. */
    if (setuid(0) != 0)
        fprintf(stderr, "cinder-msc: setuid(0) failed errno=%d — children may lose their env\n", errno);
    clean_env();   /* the caller's LD_PRELOAD must not reach the root shell: clean_env.h */
    if (strcmp(argv[1], "on")  == 0) return msc_on();
    if (strcmp(argv[1], "off") == 0) return msc_off();
    /* The USB-DAC gadget. Same helper because it is the same root-only property switch, and a
     * fourth setuid binary to write one property would be worse. */
    if (strcmp(argv[1], "dac-on")  == 0) return dac_on();
    if (strcmp(argv[1], "dac-off") == 0) return dac_off();
    if (strcmp(argv[1], "usb-rescue") == 0) return usb_rescue();
    if (strcmp(argv[1], "usb-resume") == 0) return usb_resume();
    if (strcmp(argv[1], "llusbdac") == 0) return llusbdac_load();
    if (strcmp(argv[1], "llusbdac-off") == 0) return llusbdac_unload();
    return 2;
}
