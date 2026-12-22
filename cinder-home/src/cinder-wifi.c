/* cinder-wifi — setuid-root helper: Wi-Fi on, off, status, scan, join, forget.
 *
 * WHY IT EXISTS. The player's Wi-Fi needs four kernel modules loaded, a WMT power write, and
 * wpa_supplicant/udhcpc running as root (wifi/README.md). cinder-home runs as uid 100 (system), so
 * like cinder-clock and cinder-power this is the one narrow door: static, setuid root, fixed paths,
 * a verb and nothing else from the caller. The Wi-Fi password arrives on stdin, never in argv,
 * where any process could read it from /proc.
 *
 *   cinder-wifi on        load (once per boot), power, join the saved network, DHCP     -> 0 / 1
 *                         (none saved: the radio comes up for a scan and joins nothing)
 *   cinder-wifi off       leave the network and power the radio down                   -> 0
 *   cinder-wifi status    key=value lines: state, ssid (hex), ip, signal, mac          -> 0
 *   cinder-wifi scan      one line a network: <signal dBm>\t<security>\t<ssid hex>       -> 0 / 1
 *                         (/contents/cinder_wifi.txt, if there, is imported first and deleted)
 *   cinder-wifi join      stdin: SSID line, then password line (empty = open network)  -> 0 / 2
 *                         saves the network beside the others; does not connect (run `on` after)
 *   cinder-wifi wps       join by the router's WPS button (waits up to 2 min); saves it  -> 0 / 1
 *   cinder-wifi forget    delete the network the player is on (none: every saved one)  -> 0
 *   cinder-wifi timesync  set the system clock and the RTC from the internet (NTP)     -> 0 / 1
 *   cinder-wifi nqptp-start   AirPlay 2's timing (nqptp) on UDP 319/320, which needs root to
 *                         bind; it then runs as the caller (CINDER_RUN_AS)               -> 0 / 1
 *   cinder-wifi nqptp-stop    stop it (also done by `off`)                               -> 0
 *   cinder-wifi awake     radio out of power save, while the player serves the network  -> 0 / 1
 *   cinder-wifi doze      power save back on (the default)                              -> 0 / 1
 *
 * Exit codes: 0 done, 1 the operation failed (last line of output says why), 2 bad input,
 * 3 not running as root (the setuid bit is missing), 4 Wi-Fi is not installed.
 *
 * SSIDs leave and enter as HEX: an SSID is up to 32 arbitrary bytes, and hex is the one form that
 * survives a shell, a log line and wpa_supplicant's config parser unchanged.
 */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#include <ctype.h>
#include <linux/rtc.h>
#include <sys/ioctl.h>
#include <time.h>
#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/time.h>
#include <signal.h>
#include <sys/wait.h>
#include <unistd.h>

#include "tz_offset.h"
#include "wifi_conf.h"

#ifndef DIR_
#define DIR_ "/system/vendor/cinder/wifi"   /* a test build may say otherwise; the release never does */
#endif
#define DATA "/data/cinder/wifi"
#define CONF DATA "/wpa.conf"
#define RUN "/tmp/cinder-wifi"
#define OFFSET DATA "/utc_offset"
#define NQPTP DIR_ "/nqptp"
#define NQPTP_PID RUN "/nqptp.pid"

static char* const ENV[] = { "PATH=/sbin:/system/sbin:/system/bin:/system/xbin:/bin", "HOME=/", NULL };

/* Run argv with a clean environment; stdout/stderr pass through. Returns the exit status. */
static int run(char* const argv[])
{
    pid_t p = fork();
    if (p < 0) return -1;
    if (p == 0) {
        execve(argv[0], argv, ENV);
        _exit(127);
    }
    int st;
    while (waitpid(p, &st, 0) < 0)
        if (errno != EINTR) return -1;
    return WIFEXITED(st) ? WEXITSTATUS(st) : -1;
}

/* Run argv and capture its stdout (at most cap-1 bytes) into buf. */
static int capture(char* const argv[], char* buf, size_t cap)
{
    int fd[2];
    if (pipe(fd) < 0) return -1;
    pid_t p = fork();
    if (p < 0) return -1;
    if (p == 0) {
        dup2(fd[1], 1);
        close(fd[0]);
        close(fd[1]);
        execve(argv[0], argv, ENV);
        _exit(127);
    }
    close(fd[1]);
    size_t n = 0;
    ssize_t r;
    while (n + 1 < cap && (r = read(fd[0], buf + n, cap - 1 - n)) > 0) n += (size_t)r;
    buf[n] = 0;
    close(fd[0]);
    int st;
    while (waitpid(p, &st, 0) < 0)
        if (errno != EINTR) return -1;
    return WIFEXITED(st) ? WEXITSTATUS(st) : -1;
}

/* The value of `key=` on its own line in s, copied into out. */
static int field(const char* s, const char* key, char* out, size_t cap)
{
    size_t k = strlen(key);
    for (const char* l = s; l && *l; l = strchr(l, '\n') ? strchr(l, '\n') + 1 : NULL) {
        if (strncmp(l, key, k) == 0 && l[k] == '=') {
            const char* v = l + k + 1;
            size_t n = strcspn(v, "\n");
            if (n >= cap) n = cap - 1;
            memcpy(out, v, n);
            out[n] = 0;
            return 1;
        }
    }
    out[0] = 0;
    return 0;
}

static void hex(const unsigned char* b, size_t n, char* out)
{
    static const char d[] = "0123456789abcdef";
    for (size_t i = 0; i < n; i++) { out[2 * i] = d[b[i] >> 4]; out[2 * i + 1] = d[b[i] & 15]; }
    out[2 * n] = 0;
}

/* wpa_cli prints SSIDs with \xNN escapes for anything unprintable; undo that into bytes. */
static size_t unescape(const char* s, unsigned char* out, size_t cap)
{
    size_t n = 0;
    while (*s && n < cap) {
        if (s[0] == '\\' && s[1] == 'x' && isxdigit((unsigned char)s[2]) && isxdigit((unsigned char)s[3])) {
            char h[3] = { s[2], s[3], 0 };
            out[n++] = (unsigned char)strtoul(h, NULL, 16);
            s += 4;
        } else if (s[0] == '\\' && (s[1] == '\\' || s[1] == '"')) {
            out[n++] = (unsigned char)s[1];
            s += 2;
        } else {
            out[n++] = (unsigned char)*s++;
        }
    }
    return n;
}

static int wpa_cli2(const char* cmd, const char* arg1, const char* arg2, char* buf, size_t cap)
{
    char* const a[] = { DIR_ "/wpa_cli", "-p", RUN "/ctrl", "-i", "wlan0", (char*)cmd, (char*)arg1, (char*)arg2, NULL };
    return capture(a, buf, cap);
}

static int wpa_cli(const char* cmd, char* buf, size_t cap)
{
    return wpa_cli2(cmd, NULL, NULL, buf, cap);
}

/* The saved list names a network (`on` with none saved writes a list without one). */
static int has_network(void)
{
    char buf[512];
    FILE* f = fopen(CONF, "r");
    if (!f) return 0;
    size_t n = fread(buf, 1, sizeof buf - 1, f);
    fclose(f);
    buf[n] = 0;
    return strstr(buf, "network=") != NULL;
}

static int do_status(void)
{
    static char st[4096], link[2048];
    int up = access("/sys/class/net/wlan0", F_OK) == 0;
    if (!up) { puts("state=off"); return 0; }
    wpa_cli("status", st, sizeof st);
    char v[256], ssid[80];
    field(st, "wpa_state", v, sizeof v);
    /* No network saved yet (#55): the radio is just on, whatever wpa_supplicant is doing. */
    const char* state = strcmp(v, "COMPLETED") == 0 ? "connected" : v[0] && has_network() ? "connecting" : "on";
    printf("state=%s\n", state);
    if (field(st, "ssid", v, sizeof v)) {
        unsigned char raw[32];
        size_t n = unescape(v, raw, sizeof raw);
        hex(raw, n, ssid);
        printf("ssid=%s\n", ssid);
    }
    if (field(st, "ip_address", v, sizeof v)) printf("ip=%s\n", v);
    if (field(st, "freq", v, sizeof v)) printf("freq=%s\n", v);
    char* const iw[] = { DIR_ "/iw", "dev", "wlan0", "link", NULL };
    if (capture(iw, link, sizeof link) == 0) {
        const char* s = strstr(link, "signal: ");
        if (s) printf("signal=%d\n", atoi(s + 8));
    }
    FILE* o = fopen(OFFSET, "r");
    if (o && fgets(v, sizeof v, o)) printf("utc_offset=%s", v);
    if (o) fclose(o);
    FILE* m = fopen("/sys/class/net/wlan0/address", "r");
    if (m && fgets(v, sizeof v, m)) printf("mac=%s", v);
    if (m) fclose(m);
    return 0;
}

static int do_scan(void)
{
    static char out[16384];
    if (access("/sys/class/net/wlan0", F_OK) != 0) { puts("wifi is off"); return 1; }
    wpa_cli("scan", out, sizeof out);
    sleep(4);
    if (wpa_cli("scan_results", out, sizeof out) != 0) { puts("no scan results"); return 1; }
    /* bssid \t freq \t signal \t flags \t ssid — skip the header line. */
    char* save = NULL;
    for (char* l = strtok_r(out, "\n", &save); l; l = strtok_r(NULL, "\n", &save)) {
        char* f[5] = { 0 };
        int k = 0;
        for (char* p = l; k < 5; k++) {
            f[k] = p;
            char* t = k < 4 ? strchr(p, '\t') : NULL;
            if (!t) break;
            *t = 0;
            p = t + 1;
        }
        if (k < 4 || !f[4] || !strchr(f[0], ':')) continue;
        unsigned char raw[32];
        char h[65];
        size_t n = unescape(f[4], raw, sizeof raw);
        if (n == 0 || raw[0] == 0) continue;             /* hidden network */
        /* Not a network: the driver's complaint that it has no calibration file (wifi/README.md). */
        if (n >= 13 && memcmp(raw, "NVRAM WARNING", 13) == 0) continue;
        hex(raw, n, h);
        const char* sec = strstr(f[3], "SAE") && !strstr(f[3], "PSK") ? "wpa3"
                        : strstr(f[3], "WPA") ? "wpa2" : strstr(f[3], "WEP") ? "wep" : "open";
        printf("%d\t%s\t%s\n", atoi(f[2]), sec, h);
    }
    return 0;
}

/* Read one line (without the newline) from stdin. */
static int line(char* buf, size_t cap)
{
    if (!fgets(buf, (int)cap, stdin)) { buf[0] = 0; return 0; }
    buf[strcspn(buf, "\r\n")] = 0;
    return 1;
}

/* Save one network into the list, replacing one of the same name; the others stay. 0 saved, 2 a
 * field is not usable (the reason printed), 1 the list could not be written. */
static int save_network(const char* ssid, const char* user, const char* pass, const char* domain)
{
    static char conf[16384], kept[16384], block[1024];
    size_t sn = strlen(ssid);
    if (sn == 0 || sn > 32) { puts("the network name must be 1 to 32 bytes"); return 2; }
    char h[65];
    hex((const unsigned char*)ssid, sn, h);
    const char* why;
    int bn = wifi_block(block, sizeof block, h, user, pass, domain, &why);
    if (bn < 0) { puts(why); return 2; }
    size_t cn = 0;
    FILE* in = fopen(CONF, "r");
    if (in) { cn = fread(conf, 1, sizeof conf - 1, in); fclose(in); }
    conf[cn] = 0;
    if (!strstr(conf, "ctrl_interface=")) strcpy(conf, "ctrl_interface=" RUN "/ctrl\nupdate_config=0\n");
    size_t kn = wifi_conf_drop(conf, h, kept, sizeof kept);
    mkdir(DATA, 0700);
    const char* tmp = CONF ".tmp";
    int fd = open(tmp, O_WRONLY | O_CREAT | O_TRUNC, 0600);
    if (fd < 0) { puts("cannot write the saved network"); return 1; }
    int ok = write(fd, kept, kn) == (ssize_t)kn && write(fd, block, (size_t)bn) == bn && fsync(fd) == 0;
    close(fd);
    memset(block, 0, sizeof block);
    memset(conf, 0, sizeof conf);
    memset(kept, 0, sizeof kept);
    if (!ok || rename(tmp, CONF) != 0) { unlink(tmp); puts("cannot save the network"); return 1; }
    return 0;
}

static int do_join(void)
{
    char ssid[256], pass[256];
    if (!line(ssid, sizeof ssid)) return 2;
    line(pass, sizeof pass);
    int rc = save_network(ssid, "", pass, "");
    memset(pass, 0, sizeof pass);
    if (rc) return rc;
    /* A running supplicant reads the new network now; a stopped one at the next `on`. */
    char out[256];
    wpa_cli("reconfigure", out, sizeof out);
    puts("saved");
    return 0;
}

/* WPS push button: the router's button is pressed (before or after; the router waits 2 min).
 * wpa_supplicant fetches the network and its password from the router, joins, and, with
 * update_config on, writes the network into the saved list itself (beside the others, which it
 * keeps). `on` then gets the address. 0 joined and saved, 1 not. */
static int do_wps(void)
{
    static char st[4096];
    char v[64];
    if (access("/sys/class/net/wlan0", F_OK) != 0) { puts("wifi is off"); return 1; }
    wpa_cli2("set", "update_config", "1", st, sizeof st);
    if (wpa_cli("wps_pbc", st, sizeof st) != 0 || !strstr(st, "OK")) {
        puts("WPS is not available");
        return 1;
    }
    int joined = 0;
    sleep(3);   /* let it leave a network it was on, so that one's COMPLETED is not taken for this */
    for (int i = 0; i < 125 && !joined; i++) {
        wpa_cli("status", st, sizeof st);
        joined = field(st, "wpa_state", v, sizeof v) && strcmp(v, "COMPLETED") == 0
              && !(field(st, "key_mgmt", v, sizeof v) && strstr(v, "WPS"));
        if (!joined) sleep(1);
    }
    if (!joined) {
        wpa_cli("wps_cancel", st, sizeof st);
        wpa_cli2("set", "update_config", "0", st, sizeof st);
        puts("no WPS answer from the router in 2 minutes");
        return 1;
    }
    int saved = wpa_cli("save_config", st, sizeof st) == 0 && strstr(st, "OK");
    wpa_cli2("set", "update_config", "0", st, sizeof st);
    chmod(CONF, 0600);   /* wpa_supplicant writes it 0644; it holds passwords */
    if (!saved) { puts("joined, but the network could not be saved"); return 1; }
    puts("joined by WPS");
    return 0;
}

/* Networks typed on a computer into /contents/cinder_wifi.txt (wifi_conf.h has the format) go
 * into the list, and the file is deleted: the drive is readable by any computer it is plugged
 * into, and the passwords are kept in /data from here on. */
#define IMPORT "/contents/cinder_wifi.txt"
static void import_file(void)
{
    static char text[16384];
    FILE* f = fopen(IMPORT, "r");
    if (!f) return;
    size_t n = fread(text, 1, sizeof text - 1, f);
    fclose(f);
    text[n] = 0;
    int saved = 0, bad = 0;
    for (char* l = strtok(text, "\n"); l; l = strtok(NULL, "\n")) {
        char *ssid, *user, *pass, *domain;
        if (!wifi_import_line(l, &ssid, &user, &pass, &domain)) continue;
        if (save_network(ssid, user, pass, domain) == 0) saved++;
        else bad++;
    }
    memset(text, 0, sizeof text);
    /* Kept when anything in it was not taken: deleting it lost those passwords. */
    int all = !bad && n < sizeof text - 1;
    if (all) unlink(IMPORT);
    if (saved) { char out[256]; wpa_cli("reconfigure", out, sizeof out); }
    printf("cinder_wifi.txt: %d network(s) saved, %s\n", saved,
           all ? "file deleted" : bad ? "some lines not usable, file kept" : "too long, file kept");
}

/* Forget the network the player is on; with none, every saved one. */
static int do_forget(void)
{
    static char st[4096], conf[16384], kept[16384];
    char v[256], h[65];
    wpa_cli("status", st, sizeof st);
    FILE* in = fopen(CONF, "r");
    if (!in || !field(st, "ssid", v, sizeof v)) {
        if (in) fclose(in);
        unlink(CONF);
        puts("forgotten");
        return 0;
    }
    size_t cn = fread(conf, 1, sizeof conf - 1, in);
    fclose(in);
    conf[cn] = 0;
    unsigned char raw[32];
    hex(raw, unescape(v, raw, sizeof raw), h);
    size_t kn = wifi_conf_drop(conf, h, kept, sizeof kept);
    const char* tmp = CONF ".tmp";
    int fd = open(tmp, O_WRONLY | O_CREAT | O_TRUNC, 0600);
    int ok = fd >= 0 && write(fd, kept, kn) == (ssize_t)kn && fsync(fd) == 0;
    if (fd >= 0) close(fd);
    memset(conf, 0, sizeof conf);
    memset(kept, 0, sizeof kept);
    if (!ok || rename(tmp, CONF) != 0) { unlink(tmp); unlink(CONF); }
    puts("forgotten");
    return 0;
}

/* The player's clock keeps LOCAL time: Cinder has no time zone, so the epoch it holds is the wall
 * time the user set, read as if it were UTC (the RTC holds the same). A time server gives UTC.
 * Keep the zone: the offset is the clock's distance from UTC rounded to 15 minutes (every zone on
 * Earth is a multiple of that), so drift is corrected and the zone is not. A summer-time change is
 * then one manual clock set, and every sync after it keeps the new offset. The last good offset
 * is saved for a clock too far gone to measure one (a flat RTC back at 2000). */
static int do_timesync(void)
{
    if (access("/sys/class/net/wlan0", F_OK) != 0) { puts("wifi is off"); return 1; }
    time_t before = time(NULL);
    char* const a[] = { "/system/bin/sh", "-c", "busybox ntpd -n -q -p pool.ntp.org", NULL };
    if (run(a) != 0) { puts("no answer from the time server"); return 1; }
    time_t utc = time(NULL);
    if (utc < 978307200L || utc > 2145916800L) { puts("the time server gave a date out of range"); return 1; }
    long saved = 0;
    int have = 0;
    FILE* f = fopen(OFFSET, "r");
    if (f) { have = fscanf(f, "%ld", &saved) == 1; fclose(f); }
    long off = tz_offset((long)(before - utc), saved, have);
    struct timeval tv;
    gettimeofday(&tv, NULL);
    tv.tv_sec += off;
    if (settimeofday(&tv, NULL) != 0) { puts("could not set the clock"); return 1; }
    f = fopen(OFFSET ".tmp", "w");
    if (f) { fprintf(f, "%ld\n", off); fclose(f); rename(OFFSET ".tmp", OFFSET); }
    time_t local = tv.tv_sec;
    struct tm u;
    struct rtc_time rt;
    int fd = open("/dev/rtc0", O_WRONLY);
    int ok = 0;
    if (fd >= 0 && gmtime_r(&local, &u)) {
        memset(&rt, 0, sizeof rt);
        rt.tm_sec = u.tm_sec; rt.tm_min = u.tm_min; rt.tm_hour = u.tm_hour;
        rt.tm_mday = u.tm_mday; rt.tm_mon = u.tm_mon; rt.tm_year = u.tm_year;
        rt.tm_wday = u.tm_wday; rt.tm_yday = u.tm_yday;
        ok = ioctl(fd, RTC_SET_TIME, &rt) == 0;
    }
    if (fd >= 0) close(fd);
    printf("clock set, UTC%c%02ld:%02ld%s\n", off < 0 ? '-' : '+', labs(off) / 3600, labs(off) % 3600 / 60,
           ok ? "" : " (the RTC refused it)");
    return 0;
}

/* The pid in NQPTP_PID if it is a live nqptp (a reused pid is someone else's), else 0. */
static pid_t nqptp_pid(void)
{
    FILE* f = fopen(NQPTP_PID, "r");
    long p = 0;
    if (!f) return 0;
    if (fscanf(f, "%ld", &p) != 1) p = 0;
    fclose(f);
    if (p <= 1) return 0;
    char link[64], exe[256];
    snprintf(link, sizeof link, "/proc/%ld/exe", p);
    ssize_t n = readlink(link, exe, sizeof exe - 1);
    if (n <= 0) return 0;
    exe[n] = 0;
    return strcmp(exe, NQPTP) == 0 ? (pid_t)p : 0;
}

static int do_nqptp_start(uid_t uid, gid_t gid)
{
    if (access(NQPTP, X_OK) != 0) { puts("nqptp is not installed"); return 1; }
    if (nqptp_pid()) { puts("running"); return 0; }
    mkdir(RUN, 0755);
    pid_t p = fork();
    if (p < 0) { puts("could not start nqptp"); return 1; }
    if (p == 0) {
        setsid();
        int nul = open("/dev/null", O_RDWR);
        if (nul >= 0) { dup2(nul, 0); dup2(nul, 1); dup2(nul, 2); }
        for (int i = 3; i < 256; i++) close(i);
        char as[48];
        snprintf(as, sizeof as, "CINDER_RUN_AS=%u:%u", (unsigned)uid, (unsigned)gid);
        /* Run by root itself (a test over adb): stay root, there is nobody to become. */
        char* const env[] = { ENV[0], ENV[1], uid ? as : NULL, NULL };
        char* const a[] = { NQPTP, NULL };
        execve(a[0], a, env);
        _exit(127);
    }
    FILE* f = fopen(NQPTP_PID, "w");
    if (f) { fprintf(f, "%ld\n", (long)p); fclose(f); }
    /* Ready when its shared memory is there (shairport-sync looks for it at start). */
    for (int i = 0; i < 30 && access("/dev/shm/nqptp", F_OK) != 0; i++) {
        if (waitpid(p, NULL, WNOHANG) == p) { unlink(NQPTP_PID); puts("nqptp stopped at start"); return 1; }
        usleep(50000);
    }
    puts(access("/dev/shm/nqptp", F_OK) == 0 ? "started" : "started, no shared memory yet");
    return 0;
}

static int do_nqptp_stop(void)
{
    pid_t p = nqptp_pid();
    if (p) {
        kill(p, SIGTERM);
        for (int i = 0; i < 20 && kill(p, 0) == 0; i++) usleep(50000);
        if (kill(p, 0) == 0) kill(p, SIGKILL);
    }
    unlink(NQPTP_PID);
    puts("stopped");
    return 0;
}

int main(int argc, char** argv)
{
    /* Who asked (cinder-home, uid 100), before becoming root: nqptp goes back to being them. */
    const uid_t caller_uid = getuid();
    const gid_t caller_gid = getgid();
    if (argc != 2) { fputs("usage: cinder-wifi on|off|status|scan|join|wps|forget|timesync|nqptp-start|nqptp-stop|awake|doze\n", stderr); return 2; }
    if (setuid(0) != 0 || setgid(0) != 0) { puts("not root: the setuid bit is missing"); return 3; }
    /* cinder-home's umask is 077; files the scripts make for everyone (/tmp/resolv.conf) must not
     * inherit it. Private files (the saved network) are created with explicit modes regardless. */
    umask(022);
    const char* v = argv[1];
    if (access(DIR_ "/wlan_mt.ko", R_OK) != 0) { puts("Wi-Fi is not installed"); return 4; }
    if (strcmp(v, "on") == 0) {
        import_file();
        /* No network saved yet (a new player): the radio still has to come up, or Select network
         * has nothing to scan with and the switch falls back to off (#55). wpa_supplicant with
         * an empty list scans and joins nothing; `join` replaces this file. */
        if (access(CONF, R_OK) != 0) {
            mkdir(DATA, 0700);
            int fd = open(CONF, O_WRONLY | O_CREAT | O_EXCL, 0600);
            if (fd < 0) { puts("could not prepare the network list"); return 1; }
            static const char empty[] = "ctrl_interface=" RUN "/ctrl\nupdate_config=0\n";
            ssize_t w = write(fd, empty, sizeof empty - 1);
            close(fd);
            if (w != (ssize_t)(sizeof empty - 1)) { unlink(CONF); puts("could not prepare the network list"); return 1; }
        }
        char* const a[] = { "/system/bin/sh", DIR_ "/wifi-up.sh", DIR_, CONF, RUN, NULL };
        return run(a) == 0 ? 0 : 1;
    }
    if (strcmp(v, "off") == 0) {
        do_nqptp_stop();
        char* const a[] = { "/system/bin/sh", DIR_ "/wifi-down.sh", DIR_, RUN, NULL };
        run(a);
        return 0;
    }
    if (strcmp(v, "nqptp-start") == 0) return do_nqptp_start(caller_uid, caller_gid);
    if (strcmp(v, "nqptp-stop") == 0) return do_nqptp_stop();
    if (strcmp(v, "status") == 0) return do_status();
    if (strcmp(v, "scan") == 0) return do_scan();
    if (strcmp(v, "join") == 0) return do_join();
    if (strcmp(v, "wps") == 0) return do_wps();
    if (strcmp(v, "forget") == 0) return do_forget();
    if (strcmp(v, "timesync") == 0) return do_timesync();
    /* Asleep, the radio wakes for the access point's beacons only: a phone or computer connecting
     * to the player waited 4-20 s, or gave up (measured 11-05, 192.168.0.x, -65 dBm). Awake it
     * answers in 0.02-0.12 s. The shell asks for awake only while a server is on. */
    if (strcmp(v, "awake") == 0 || strcmp(v, "doze") == 0) {
        char* const a[] = { DIR_ "/iw", "dev", "wlan0", "set", "power_save", v[0] == 'a' ? "off" : "on", NULL };
        return run(a) == 0 ? 0 : 1;
    }
    fputs("usage: cinder-wifi on|off|status|scan|join|wps|forget|timesync|nqptp-start|nqptp-stop|awake|doze\n", stderr);
    return 2;
}
