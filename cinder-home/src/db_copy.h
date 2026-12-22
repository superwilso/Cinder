// db_copy.h: the copy behind the library store's safety net (main.cpp, "db-guard").
#pragma once
#include <cstdio>
#include <unistd.h>

// Byte copy + fsync. Returns false on any short write, so a full /db can never be mistaken for a
// good snapshot — the whole value of the copy is that it is complete.
static bool db_copy(const char* src, const char* dst, bool in_place) {
    FILE* in = std::fopen(src, "rb");
    if (!in) return false;
    // IN PLACE for a restore. Sony's services may still hold the live store open; rewriting the
    // same inode is what makes them see the restored bytes instead of quietly keeping the broken
    // ones until something reopens the path.
    FILE* out = std::fopen(dst, in_place ? "r+b" : "wb");
    if (!out && in_place) out = std::fopen(dst, "wb");
    if (!out) { std::fclose(in); return false; }
    char buf[64 * 1024];
    bool ok = true;
    size_t n;
    while ((n = std::fread(buf, 1, sizeof buf, in)) > 0) {
        if (std::fwrite(buf, 1, n, out) != n) { ok = false; break; }
    }
    if (ok && std::ferror(in)) ok = false;
    if (std::fflush(out) != 0) ok = false;   // the last few KB are only written here
    if (ok) {
        const long len = std::ftell(out);
        if (in_place && len >= 0) ok = (::ftruncate(fileno(out), len) == 0);
        if (ok) ok = (::fsync(fileno(out)) == 0);
    }
    std::fclose(out);
    std::fclose(in);
    if (!ok && !in_place) ::unlink(dst);   // in place, dst is the live store: damaged beats gone
    return ok;
}
