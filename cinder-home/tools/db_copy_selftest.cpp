// db_copy_selftest: a library store that could not be copied whole is never called a copy, and the
// one being restored over is never deleted; an empty store never replaces a good one (src/db_copy.h).
#include "../src/db_copy.h"
#include <csignal>
#include <cstdlib>
#include <cstring>
#include <string>
#include <sys/resource.h>
#include <sys/stat.h>

static int fails = 0;
static void check(bool ok, const char* what) {
    std::printf("%s  %s\n", ok ? "ok  " : "FAIL", what);
    if (!ok) fails++;
}
static void put(const std::string& p, size_t n, char c) {
    FILE* f = std::fopen(p.c_str(), "wb");
    std::string s(n, c);
    std::fwrite(s.data(), 1, n, f);
    std::fclose(f);
}
static long size(const std::string& p) {
    struct stat st;
    return ::stat(p.c_str(), &st) == 0 ? (long)st.st_size : -1;
}
// The drive is full after `n` bytes: writes past it fail, as with ENOSPC.
static void full_at(rlim_t n) {
    struct rlimit r;
    getrlimit(RLIMIT_FSIZE, &r);
    r.rlim_cur = n;
    setrlimit(RLIMIT_FSIZE, &r);
}

int main() {
    signal(SIGXFSZ, SIG_IGN);
    char dir[] = "/tmp/db_copy_XXXXXX";
    if (!mkdtemp(dir)) return 2;
    const std::string src = std::string(dir) + "/src", dst = std::string(dir) + "/dst";
    const size_t block = 64 * 1024;
    // The last 100 bytes sit in stdio's buffer: only the flush can find out they do not fit.
    put(src, block + 100, 'a');

    check(db_copy(src.c_str(), dst.c_str(), false) && size(dst) == (long)block + 100, "a whole copy");
    full_at(block);
    check(!db_copy(src.c_str(), dst.c_str(), false), "a copy cut short at the flush is a failure");
    check(size(dst) == -1, "...and leaves no file behind");
    full_at(RLIM_INFINITY);

    put(dst, 10, 'z');
    full_at(block);
    check(!db_copy(src.c_str(), dst.c_str(), true), "a restore that does not fit is a failure");
    check(size(dst) > 0, "...and does not delete the live store");
    full_at(RLIM_INFINITY);
    put(dst, 3 * block, 'z');
    check(db_copy(src.c_str(), dst.c_str(), true) && size(dst) == (long)block + 100,
          "a restore over a longer store cuts it to size");

    // Which copy is kept. The store here is its own text: the first byte says how many songs ('x' = damaged).
    const std::string good = std::string(dir) + "/good", tmp = std::string(dir) + "/tmp";
    long long (*songs)(const char*) = [](const char* p) -> long long {
        FILE* f = std::fopen(p, "rb");
        const int c = f ? std::fgetc(f) : EOF;
        if (f) std::fclose(f);
        return c >= '0' && c <= '9' ? c - '0' : -1;
    };
    auto keep = [&](size_t n, char c) {
        put(src, n, c);
        return db_keep(src.c_str(), good.c_str(), tmp.c_str(), songs);
    };
    check(keep(10, '0') == DbKeep::Kept, "with nothing kept yet, even an empty store is");
    check(keep(20, '9') == DbKeep::Kept && size(good) == 20, "a store with songs takes its place");
    check(db_keep(src.c_str(), good.c_str(), tmp.c_str(), songs) == DbKeep::Same, "...and is not copied twice");
    check(keep(30, '0') == DbKeep::Empty && size(good) == 20, "an empty store does not replace one with songs");
    check(keep(40, 'x') == DbKeep::Damaged && size(good) == 20, "nor a copy that does not read whole");
    check(size(tmp) == -1, "...and neither leaves a file behind");
    check(keep(50, '1') == DbKeep::Kept && size(good) == 50, "fewer songs is still a library");

    std::string rm = std::string("rm -r ") + dir;
    if (std::system(rm.c_str()) != 0) return 2;
    std::puts(fails ? "DB COPY SELFTEST FAILED" : "db copy: ok");
    return fails;
}
