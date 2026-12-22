// db_copy_selftest: a library store that could not be copied whole is never called a copy, and the
// one being restored over is never deleted (src/db_copy.h).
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

    std::string rm = std::string("rm -r ") + dir;
    if (std::system(rm.c_str()) != 0) return 2;
    std::puts(fails ? "DB COPY SELFTEST FAILED" : "db copy: ok");
    return fails;
}
