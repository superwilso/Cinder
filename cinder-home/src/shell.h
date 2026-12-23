// shell.h — what a part compiled on its own borrows from the shell. Declarations only: the
// definitions are in main.cpp (run_guarded in guard.h, which main.cpp includes).
#pragma once

#include "cinder.h"   // cinder_get_bt_on

void clog_(const char* m);      // a line in the log
long long now_ms();             // CLOCK_MONOTONIC ms
// A Sony call that may hang or crash (guard.h). -1 once Sony IPC is dead.
int run_guarded(const char* what, unsigned timeout, void (*fn)());
extern bool g_screen_on;        // panel lit?
extern bool g_house_due;        // run the ~1 Hz housekeeping on the next frame
