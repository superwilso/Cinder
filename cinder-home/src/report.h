// report.h — the report folders on the drive: Settings ▸ About ▸ Save a bug report (every build),
// and the dev channel's automatic one after a crash (scrobbler.h). Host-tested by
// tools/report_selftest.cpp.
#pragma once

#include "cinder.h"

#include <algorithm>
#include <atomic>
#include <cerrno>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <ctime>
#include <dirent.h>
#include <pthread.h>
#include <string>
#include <sys/stat.h>
#include <sys/statvfs.h>
#include <unistd.h>
#include <vector>

void clog_(const char* m);

static const char* const REPORT_ROOT = "/contents/cinder_reports";
// Room a report needs, with some over: two logs and the kernel's words are a few MB.
static const unsigned long long REPORT_ROOM = 16ull << 20;

// `cinder_report_clean`; nullptr copies as it is (the dev channel's own crash reports).
typedef int (*ReportClean)(const char* src, const char* dst, int kernel_lines);
struct ReportFile { const char* src; const char* name; bool kernel_lines; };

// Every name a report can hold: an old report loses these and nothing else.
static const char* const REPORT_NAMES[] = {
    "cinderhome.log", "cinderhome.log.1", "cinderhome-data.log", "cinderhome-data.log.1",
    "last_kmsg.txt", "reboot-reason.txt", "dmesg.txt", "info.txt",
};

// Something there to copy? /proc files have no size, and may refuse the read, not the open.
static bool report_readable(const char* src) {
    FILE* f = std::fopen(src, "r");
    if (!f) return false;
    const bool ok = std::fgetc(f) != EOF;
    std::fclose(f);
    return ok;
}

static bool report_copy(const char* src, const std::string& dst, bool kernel_lines_only) {
    FILE* in = std::fopen(src, "r");
    if (!in) return false;
    FILE* out = std::fopen(dst.c_str(), "w");
    if (!out) { std::fclose(in); return false; }
    char line[1024];
    bool ok = true;
    while (std::fgets(line, sizeof line, in)) {
        // last_kmsg is the kernel's RAM log behind a header and unwritten filler bytes: keep the
        // timestamped lines ("[   54.830123] ...") and drop the rest.
        if (kernel_lines_only && !(line[0] == '[' && (line[1] == ' ' || (line[1] >= '0' && line[1] <= '9'))))
            continue;
        ok = std::fputs(line, out) >= 0 && ok;
    }
    std::fclose(in);
    return std::fclose(out) == 0 && ok;
}

// A report's folder name: YYYYMMDD-HHMMSS-why.
static bool report_is_one(const char* n) {
    if (std::strlen(n) < 17) return false;
    for (int i = 0; i < 16; i++) {
        const bool dash = i == 8 || i == 15;
        if (dash ? n[i] != '-' : !(n[i] >= '0' && n[i] <= '9')) return false;
    }
    return true;
}

// Newest ten: the names start with the time, so they sort oldest first. Anything else here (a
// computer can write to this drive) is left alone.
static void report_prune(const std::string& root) {
    std::vector<std::string> all;
    if (DIR* dir = opendir(root.c_str())) {
        while (dirent* e = readdir(dir))
            if (report_is_one(e->d_name)) all.push_back(e->d_name);
        closedir(dir);
    }
    std::sort(all.begin(), all.end());
    for (size_t i = 0; i + 10 < all.size(); i++) {
        const std::string old = root + "/" + all[i];
        for (const char* name : REPORT_NAMES) ::unlink((old + "/" + name).c_str());
        ::rmdir(old.c_str());   // fails, and keeps it, when something of the listener's is in there
    }
}

static bool report_full(const std::string& root, unsigned long long need) {
    struct statvfs v;
    return statvfs(root.c_str(), &v) == 0 &&
           static_cast<unsigned long long>(v.f_bavail) * v.f_frsize < need;
}

// Write <root>/<time>-<why>/ from `files` and `info`. A source that is not there is left out and
// says nothing; one that cannot be cleaned or written is left out and the report has failed.
// Returns a CINDER_REPORT_*, and the folder in `dir`.
static int report_write(const std::string& root, const char* why, const std::vector<ReportFile>& files,
                        const std::string& info, ReportClean clean, unsigned long long room,
                        std::string& dir) {
    if (mkdir(root.c_str(), 0777) != 0 && errno != EEXIST)
        return errno == ENOSPC ? CINDER_REPORT_NO_SPACE : CINDER_REPORT_CANNOT_WRITE;
    if (report_full(root, room)) return CINDER_REPORT_NO_SPACE;
    char stamp[32];
    const time_t t = std::time(nullptr);
    struct tm tm;
    std::strftime(stamp, sizeof stamp, "%Y%m%d-%H%M%S", localtime_r(&t, &tm));
    const std::string base = root + "/" + stamp + "-" + why;
    dir = base;
    int made = mkdir(dir.c_str(), 0777);
    for (int i = 2; made != 0 && errno == EEXIST && i < 10; i++) {   // two in one second
        dir = base + "-" + std::to_string(i);
        made = mkdir(dir.c_str(), 0777);
    }
    if (made != 0) return errno == ENOSPC ? CINDER_REPORT_NO_SPACE : CINDER_REPORT_CANNOT_WRITE;
    bool failed = false;
    for (const ReportFile& f : files) {
        if (!report_readable(f.src)) continue;
        const std::string dst = dir + "/" + f.name;
        const bool ok = clean ? clean(f.src, dst.c_str(), f.kernel_lines) != 0
                              : report_copy(f.src, dst, f.kernel_lines);
        failed = failed || !ok;
    }
    if (!info.empty()) {
        FILE* o = std::fopen((dir + "/info.txt").c_str(), "w");
        bool ok = o && std::fputs(info.c_str(), o) >= 0;
        if (o) ok = std::fclose(o) == 0 && ok;
        failed = failed || !ok;
    }
    report_prune(root);
    if (!failed) return CINDER_REPORT_SAVED;
    return report_full(root, 1 << 20) ? CINDER_REPORT_NO_SPACE : CINDER_REPORT_CANNOT_WRITE;
}

// `logs`, plus the kernel's words and the restart reason. Those two go by way of /tmp: dmesg is a
// command, and nothing reaches the drive before it has been cleaned.
static int report_gather(const char* why, std::vector<ReportFile> logs, const std::string& info,
                         ReportClean clean, unsigned long long room, std::string& dir) {
    const std::string dmesg = std::string("/tmp/cinder_dmesg-") + why;
    const std::string reboot = std::string("/tmp/cinder_reboot-") + why;
    // As uid system dmesg may be refused: then it is empty, and left out. /proc/cmdline is root's;
    // the same boot reason is a property.
    (void)!std::system(("dmesg > " + dmesg + " 2>/dev/null; { cat /proc/aed/reboot-reason; "
                        "echo \"bootreason=$(getprop ro.boot.bootreason)\"; } > " + reboot + " 2>/dev/null").c_str());
    logs.push_back({"/proc/last_kmsg", "last_kmsg.txt", true});
    logs.push_back({reboot.c_str(), "reboot-reason.txt", false});
    logs.push_back({dmesg.c_str(), "dmesg.txt", false});
    const int rc = report_write(REPORT_ROOT, why, logs, info, clean, room, dir);
    sync();   // here, not in report_write: the self-test must not flush the host's every disk
    ::unlink(dmesg.c_str());
    ::unlink(reboot.c_str());
    return rc;
}

// Cinder's version, the firmware under it, and the installer's options that are on.
static std::string report_info(const char* conf) {
    struct stat st;
    const char* version = cinder_version();   // the harness's stub answers null
    std::string s = std::string("Cinder ") + (version ? version : "?") + "\nBase firmware: " +
                    (::stat("/system/etc/.mod", &st) == 0 && S_ISDIR(st.st_mode) ? "Walkman One" : "Sony stock") +
                    "\nOptions on:\n";
    if (FILE* f = std::fopen(conf, "r")) {
        char line[128];
        while (std::fgets(line, sizeof line, f)) {
            if (std::strncmp(line, "CINDER_", 7) != 0) continue;
            line[std::strcspn(line, "\r\n")] = 0;
            const char* v = std::strchr(line, '=');
            if (v && std::strcmp(v, "=0") != 0) s += std::string(line) + "\n";
        }
        std::fclose(f);
    }
    return s;
}

static std::atomic<bool> g_report_busy(false);

static void* report_thread(void*) {
    std::string dir;
    // The launcher logs to /data/cinder when it could not write the drive.
    const int rc = report_gather("report",
        {{"/contents/cinderhome.log", "cinderhome.log", false},
         {"/contents/cinderhome.log.1", "cinderhome.log.1", false},
         {"/data/cinder/cinderhome.log", "cinderhome-data.log", false},
         {"/data/cinder/cinderhome.log.1", "cinderhome-data.log.1", false}},
        report_info("/contents/cinder_components.conf"), cinder_report_clean, REPORT_ROOM, dir);
    char m[200];
    std::snprintf(m, sizeof m, "report: %s -> %d", dir.c_str(), rc);
    clog_(m);
    cinder_report_done(rc);
    g_report_busy = false;
    return nullptr;
}

// Settings ▸ About ▸ Save a bug report. Never on the screen's thread, never two at once, and not
// while USB storage has the drive.
// ponytail: a USB storage session started in the second or so a report takes finds /contents busy;
// hold the request until the report is done if that is ever seen.
static void report_start(bool drive_in_use) {
    if (g_report_busy.exchange(true)) return;
    if (drive_in_use) {
        cinder_report_done(CINDER_REPORT_DRIVE_IN_USE);
        g_report_busy = false;
        return;
    }
    cinder_report_done(CINDER_REPORT_SAVING);
    pthread_attr_t at;
    pthread_attr_init(&at);
    pthread_attr_setdetachstate(&at, PTHREAD_CREATE_DETACHED);
    pthread_t th;
    if (pthread_create(&th, &at, report_thread, nullptr) != 0) {
        clog_("report: pthread_create FAILED");
        cinder_report_done(CINDER_REPORT_CANNOT_WRITE);
        g_report_busy = false;
    }
    pthread_attr_destroy(&at);
}
