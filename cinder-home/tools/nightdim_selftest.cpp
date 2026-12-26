// nightdim_selftest.cpp — night_dim.h against a pretend register: the driver's late write, a value that
// is not Sony's floor, the screen going off half way, and no debug file.
#include <cstdio>
#include "../src/night_dim.h"

static int reg, late_at, late_to, lit_until, sets, round_, has_file, takes;
static int  lit(void) { return round_ < lit_until; }
static int  get(void) { return has_file ? reg : -1; }
static void set(int d) { ++sets; if (takes) reg = d; }
static void nap(int) { if (++round_ == late_at) reg = late_to; }
static const struct nd_io io = { lit, get, set, nap };

static int fails;
static void check(bool ok, const char* what) { if (!ok) { std::printf("FAIL %s\n", what); ++fails; } }
static int run(int start, int step, int at = 0, int to = 0) {
    reg = start; late_at = at; late_to = to; sets = round_ = 0;
    return night_dim(&io, step);
}

int main() {
    (void)night_dim_verb;   // the files behind it are the player's
    has_file = takes = 1; lit_until = 1000;
    for (int s = 1; s <= 5; ++s) {
        check(run(101, s) == ND_OK && reg == kDimDuty[s - 1], "each step from Sony's floor");
        check(s == 5 || sets == 1, "written once");
        check(run(kDimDuty[0], s) == ND_OK && reg == kDimDuty[s - 1], "and from another step");
    }
    for (int s = 1; s < 5; ++s) check(kDimDuty[s] > kDimDuty[s - 1], "each step is brighter");
    check(run(103, ND_DAY1) == ND_OK && reg == 60, "day's first step, under Sony's two alike");
    check(run(60, 3) == ND_OK && reg == 20, "Night coming on over it");
    check(kDimDuty[0] >= 4, "never below what the owner saw steady");
    // The driver writes the floor after us: a wake finds the last night's value still there.
    check(run(4, 1, 5, 101) == ND_OK && reg == 4 && sets == 1, "the driver's late write is answered");
    // Day's level (148) is still in the register when we start, then the floor arrives.
    check(run(148, 2, 3, 101) == ND_OK && reg == 8, "waits for the floor");
    check(run(148, 2) == ND_REFUSED && sets == 0 && reg == 148, "never writes over another level");
    check(run(0, 2) == ND_REFUSED && sets == 0, "nor over an unlit panel");
    takes = 0;
    check(run(101, 1) == ND_REFUSED, "a write that does not take is a refusal");
    takes = 1; lit_until = 4;
    check(run(148, 1, 6, 101) == ND_NOT_LOW && sets == 0, "the screen went off or day came: stop");
    lit_until = 1000; has_file = 0;
    check(run(101, 1) == ND_REFUSED && sets == 0, "no debug file");
    check(nd_parse("regr: 0xF400A0A0 = 0x00000065\n") == 101, "the driver's answer");
    check(nd_parse("\nUSAGE\n echo [ACTION]... > dispsys") == -1, "its help text is not one");
    check(nd_parse("regr: 0xF400A0B0 = 0x00000065\n") == -1, "nor another register's");
    return fails != 0;
}
