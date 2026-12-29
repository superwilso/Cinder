// db_copy.h: the copy behind the library store's safety net (main.cpp, "db-guard").
#pragma once
#include <cstdio>
#include <sys/stat.h>
#include <unistd.h>
#include <utime.h>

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

enum class DbKeep { Same, Kept, NotWritten, Damaged, Empty };

// Make `good` a copy of the store at `live`, through `tmp`. `songs` reads a store: how many songs it holds,
// -1 when it cannot be read whole (cinder_db_songs).
//
// THE COPY IS WHAT IS ASKED, not the live store: Sony may have been writing while it was read. And a store
// with NO songs never takes the place of the good one: a rebuild cut off half-way (or a card left out) can
// leave a whole, empty store, and the good one is only ever put back over a DAMAGED store, so keeping it
// changes nothing for a listener who did remove all their music.
static DbKeep db_keep(const char* live, const char* good, const char* tmp, long long (*songs)(const char*)) {
    struct stat now{}, had{};
    if (::stat(live, &now) != 0 || now.st_size <= 0) return DbKeep::Same;
    const bool have = ::stat(good, &had) == 0;
    // EQUAL, not `>=`. The copy is stamped with the live store's own mtime below, so "same mtime, same
    // size" means "the same store". `>=` compared a copy time against a write time, and a clock that steps
    // backwards (a date set by hand, the 2038 wrap) makes a new store look OLDER than a stale copy, which
    // then never refreshes.
    if (have && had.st_mtime == now.st_mtime && had.st_size == now.st_size) return DbKeep::Same;
    if (!db_copy(live, tmp, false)) return DbKeep::NotWritten;
    const long long n = songs(tmp);
    if (n < 0 || (n == 0 && have)) {
        ::unlink(tmp);
        return n < 0 ? DbKeep::Damaged : DbKeep::Empty;
    }
    // Rename LAST, so the visible copy is never a half-written one.
    if (::rename(tmp, good) != 0) {
        ::unlink(tmp);
        return DbKeep::NotWritten;
    }
    struct utimbuf ut;
    ut.actime = now.st_mtime;
    ut.modtime = now.st_mtime;
    ::utime(good, &ut);
    ::sync();
    return DbKeep::Kept;
}
