// The report folders: what goes in, what is never copied raw, the newest ten, a full drive.
#include "../src/report.h"

#include <cassert>

static int g_done = -1;
static std::string g_log;
void clog_(const char* m) { g_log += m; g_log += '\n'; }
extern "C" {
const char* cinder_version(void) { return "9.9-test"; }
void cinder_report_done(int r) { g_done = r; }
int cinder_report_clean(const char*, const char*, int) { return 0; }
}

// Stands in for Rust: writes a mark instead of the source, or refuses a source named "bad".
static int fake_clean(const char* src, const char* dst, int kernel_lines) {
    if (std::strstr(src, "bad")) return 0;
    FILE* f = std::fopen(dst, "w");
    if (!f) return 0;
    std::fputs(kernel_lines ? "cleaned kernel\n" : "cleaned\n", f);
    std::fclose(f);
    return 1;
}

static void put(const std::string& p, const char* s) {
    FILE* f = std::fopen(p.c_str(), "w");
    assert(f);
    std::fputs(s, f);
    std::fclose(f);
}

static std::string get(const std::string& p) {
    std::string s;
    if (FILE* f = std::fopen(p.c_str(), "r")) {
        for (int c; (c = std::fgetc(f)) != EOF;) s += static_cast<char>(c);
        std::fclose(f);
    }
    return s;
}

static bool there(const std::string& p) { return access(p.c_str(), F_OK) == 0; }

int main() {
    char tmp[] = "/tmp/cinder_report_XXXXXX";
    assert(mkdtemp(tmp));
    const std::string t = tmp, root = t + "/reports";
    const std::string log = t + "/log", kmsg = t + "/kmsg", bad = t + "/bad", empty = t + "/empty";
    put(log, "secret line\n");
    put(kmsg, "header\n[  1.0] kept\n");
    put(bad, "secret\n");
    put(empty, "");

    // Every file goes through the cleaner, which is told which one is the kernel's; a missing and an
    // empty source are skipped without a fuss.
    std::string d;
    std::vector<ReportFile> files = {{log.c_str(), "cinderhome.log", false},
                                     {kmsg.c_str(), "last_kmsg.txt", true},
                                     {empty.c_str(), "dmesg.txt", false},
                                     {"/no/such", "cinderhome.log.1", false}};
    assert(report_write(root, "restart", files, "", fake_clean, 0, d) == CINDER_REPORT_SAVED);
    assert(get(d + "/cinderhome.log") == "cleaned\n");
    assert(get(d + "/last_kmsg.txt") == "cleaned kernel\n");
    assert(!there(d + "/dmesg.txt") && !there(d + "/cinderhome.log.1") && !there(d + "/info.txt"));

    // With the cleaner only its words arrive; a file it refuses is left out, never copied raw.
    files = {{log.c_str(), "cinderhome.log", false}, {bad.c_str(), "dmesg.txt", false}};
    assert(report_write(root, "report", files, "info\n", fake_clean, 0, d) == CINDER_REPORT_CANNOT_WRITE);
    assert(get(d + "/cinderhome.log") == "cleaned\n" && get(d + "/info.txt") == "info\n");
    assert(!there(d + "/dmesg.txt"));

    // Newest ten. A folder that is not a report, a loose file and a file added to an old report stay.
    assert(mkdir((root + "/2024 photos").c_str(), 0777) == 0);
    put(root + "/2024 photos/me.jpg", "x");
    put(root + "/notes.txt", "x");
    const std::string mine = root + "/20000101-000000-report", old = root + "/20000101-000001-report";
    for (const std::string& o : {mine, old}) {
        assert(mkdir(o.c_str(), 0777) == 0);
        put(o + "/cinderhome.log", "x");
    }
    put(mine + "/mine.txt", "x");
    files = {{log.c_str(), "cinderhome.log", false}};
    for (int i = 0; i < 11; i++) {
        char n[64];
        std::snprintf(n, sizeof n, "%s/20010101-0000%02d-report", root.c_str(), i);
        assert(mkdir(n, 0777) == 0);
    }
    assert(report_write(root, "report", files, "", fake_clean, 0, d) == CINDER_REPORT_SAVED);
    int reports = 0;
    DIR* dir = opendir(root.c_str());
    while (dirent* e = readdir(dir)) reports += report_is_one(e->d_name);
    closedir(dir);
    assert(reports == 11);   // ten, and the old one that holds a file of the listener's
    assert(there(mine + "/mine.txt") && !there(mine + "/cinderhome.log") && !there(old));
    assert(there(root + "/2024 photos/me.jpg") && there(root + "/notes.txt") && there(d));

    // A full drive is said, and nothing is made; so is a folder that cannot be.
    assert(report_write(root, "full", files, "", fake_clean, ~0ull, d) == CINDER_REPORT_NO_SPACE);
    assert(report_write(log + "/x", "report", files, "", fake_clean, 0, d) == CINDER_REPORT_CANNOT_WRITE);

    // The options that are on, and nothing else of the file.
    put(t + "/conf", "# note\nCINDER_FM=1\nCINDER_SEARCH=0\nCINDER_CHAIN=clearbass\nOTHER=1\n");
    const std::string info = report_info((t + "/conf").c_str());
    assert(info.find("Cinder 9.9-test\n") == 0 && info.find("CINDER_FM=1\nCINDER_CHAIN=clearbass\n") != std::string::npos);
    assert(info.find("SEARCH") == std::string::npos && info.find("OTHER") == std::string::npos);

    // USB storage has the drive: said, and nothing starts. A second press while one runs: nothing.
    report_start(true);
    assert(g_done == CINDER_REPORT_DRIVE_IN_USE && !g_report_busy);
    g_done = -1;
    g_report_busy = true;
    report_start(false);
    assert(g_done == -1);

    (void)!std::system(("rm -rf '" + t + "'").c_str());
    std::puts("report_selftest: ok");
    return 0;
}
