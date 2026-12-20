// When the log names the time of day (src/wall_clock_log.h).
#include "../src/wall_clock_log.h"
#include <cassert>

int main() {
    WallClockLog c;
    assert(c.due(1000000, 5));          // the first
    assert(!c.due(1000001, 6));
    assert(!c.due(1000599, 604));       // under ten minutes
    assert(c.due(1000600, 605));        // ten minutes
    assert(!c.due(1000602, 606));       // a second of rounding is not a sleep
    assert(c.due(1004000, 607));        // it slept: the log's seconds stood still
    assert(!c.due(1004001, 608));
    assert(c.due(1000400, 609));        // the time was set back
    assert(wall_clock_line(1000000, 5) && !wall_clock_line(1000001, 6));
    std::puts("wall_clock_log: ok");
}
