// Re-exec the test as a stand-in for both programs. The child sees the
// arguments as the device would, without opening a real mixer or a table.
#include "../src/volume_tools.h"
#include <cassert>
#include <csignal>

static int helper(int argc, char** argv) {
    if (argc == 2) {
        if (!std::strcmp(argv[1], "wm1a")) return 4;  // table missing
        if (!std::strcmp(argv[1], "signal")) std::raise(SIGTERM);
        return 1;
    }
    if (argc == 10) {
        const char* expected[] = {"curve", "stock", "0", "7", "12", "28", "51", "90", "120"};
        for (int i = 1; i < argc; ++i) if (std::strcmp(argv[i], expected[i - 1])) return 2;
        return 0;
    }
    if (argc < 5 || std::strcmp(argv[1], "-c") || std::strcmp(argv[2], "3")) return 2;
    if (argc == 5 && !std::strcmp(argv[3], "cget")) {
        if (!std::strcmp(argv[4], "name=absent")) {
            std::puts("  : values=20");
            return 1;
        }
        if (!std::strcmp(argv[4], "name=unreadable")) {
            std::puts("  : values=unknown");
            return 0;
        }
        if (std::strcmp(argv[4], "name=PCM (Front) / Volume")) return 2;
        std::puts("  : values=61,61");
        // More than a pipeful after the reading. The parent has to drain it.
        for (int i = 0; i < 8192; ++i) std::puts("  extra mixer output");
        return 0;
    }
    return argc == 6 && !std::strcmp(argv[3], "cset") &&
           !std::strcmp(argv[4], "name=PCM (Front) / Volume") && !std::strcmp(argv[5], "83") ? 0 : 2;
}

int main(int argc, char** argv) {
    if (argc > 1) return helper(argc, argv);
    const volume_tools::Tools tools{argv[0], argv[0]};
    const char* name = "PCM (Front) / Volume";
    long value = -1;
    assert(tools.mixer(3, name, 0, &value) == 0 && value == 61);
    assert(tools.mixer(3, name, 83, nullptr) == 0);
    assert(tools.mixer(3, "unreadable", 0, &value) == 0 && value == -1);
    assert(tools.mixer(3, "absent", 0, &value) == 1 && value == -1);
    const unsigned char points[] = {0, 7, 12, 28, 51, 90, 120};
    assert(tools.curve(points) == 0);
    assert(tools.preset("wm1a") == 4);
    assert(tools.preset("signal") == -1);
    const volume_tools::Tools missing{"/dev/null", "/dev/null"};
    assert(missing.mixer(3, name, 0, &value) != 0);
    assert(missing.preset("stock") != 0);
    assert(::waitpid(-1, nullptr, WNOHANG) == -1 && errno == ECHILD);
}
