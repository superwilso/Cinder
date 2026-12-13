/* crash_streak.h — how many fatal exits in a row, and whether the latest one should latch.
 *
 * WHY. cinder-home used to latch the bad-boot counter on every fatal exit, so one crash after hours
 * of healthy running put the player on stock until someone with a PC cleared it (2026-12-11: a
 * Bluetooth Receiver crash after 4.9 h, then two restarts, then the boot guard's own limit). The
 * latch is for a crash LOOP. A crash now only counts; a second one with no ten healthy minutes
 * between them latches; a heap abort latches at once. Ten healthy minutes clear the count
 * (crash_streak_clear, called from main.cpp's housekeeping).
 *
 * The record is one ASCII digit in a file under /data (ext4, never handed to a PC). It is read and
 * written from a SIGNAL HANDLER, so everything here is open/read/write/fsync/close and nothing else.
 *
 * Returns the new count, or -1 when the file could not be written at all: the caller then latches,
 * which is the old behaviour — with nowhere to count, failing toward stock is the safe direction.
 */
#pragma once
#include <fcntl.h>
#include <unistd.h>

inline int crash_streak_record(const char* path) {
    int streak = 1;
    int fd = open(path, O_RDONLY);
    if (fd >= 0) {
        char b[8]; ssize_t r = read(fd, b, sizeof b); close(fd);
        int v = 0;
        for (ssize_t i = 0; i < r && b[i] >= '0' && b[i] <= '9'; ++i) v = v * 10 + (b[i] - '0');
        if (v > 8) v = 8;                         // a garbled file must not make the count absurd
        streak = v + 1;
    }
    if (streak > 9) streak = 9;
    fd = open(path, O_WRONLY | O_CREAT | O_TRUNC, 0644);
    if (fd < 0) return -1;
    char c = (char)('0' + streak); ssize_t w = write(fd, &c, 1);
    fsync(fd); close(fd);
    return w == 1 ? streak : -1;
}

// Latch now? `immediate` is a heap abort. A second crash in a row always latches.
inline bool crash_streak_latches(int streak, bool immediate) { return immediate || streak < 0 || streak >= 2; }
