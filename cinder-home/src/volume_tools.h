// The volume fallbacks accept a control name from the drive. Pass arguments
// directly to the two device programs, including names containing spaces.
#pragma once
#include <cerrno>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <fcntl.h>
#include <spawn.h>
#include <sys/wait.h>
#include <unistd.h>

namespace volume_tools {

// Only cget needs stdout. Drain it before waiting, even after finding the
// value, so a child with more output than fits in the pipe can finish.
inline int run(const char* const argv[], long* reading = nullptr) {
    posix_spawn_file_actions_t actions;
    if (posix_spawn_file_actions_init(&actions)) return -1;
    int fd[2] = {-1, -1};
    int error = 0;
    if (reading) {
        error = ::pipe2(fd, O_CLOEXEC);
        if (!error) error = posix_spawn_file_actions_addclose(&actions, fd[0]);
        if (!error) error = posix_spawn_file_actions_adddup2(&actions, fd[1], STDOUT_FILENO);
    } else {
        error = posix_spawn_file_actions_addopen(&actions, STDOUT_FILENO, "/dev/null", O_WRONLY, 0);
    }
    if (!error) error = posix_spawn_file_actions_addopen(&actions, STDERR_FILENO, "/dev/null", O_WRONLY, 0);
    pid_t pid;
    if (!error) error = ::posix_spawn(&pid, argv[0], &actions, nullptr,
                                       const_cast<char* const*>(argv), environ);
    posix_spawn_file_actions_destroy(&actions);
    if (fd[1] >= 0) ::close(fd[1]);
    if (error) {
        if (fd[0] >= 0) ::close(fd[0]);
        return -1;
    }
    long value = -1;
    if (reading) {
        FILE* in = ::fdopen(fd[0], "r");
        if (in) {
            char line[256];
            while (std::fgets(line, sizeof line, in)) {
                const char* v = std::strstr(line, ": values=");
                if (!v || value != -1) continue;
                v += sizeof(": values=") - 1;
                char* end;
                errno = 0;
                const long n = std::strtol(v, &end, 10);
                if (end != v && !errno) value = n;
            }
            std::fclose(in);
        } else {
            ::close(fd[0]);
        }
    }
    int status;
    while (::waitpid(pid, &status, 0) < 0) {
        if (errno != EINTR) return -1;
    }
    if (!WIFEXITED(status)) return -1;
    if (reading && WEXITSTATUS(status) == 0) *reading = value;
    return WEXITSTATUS(status);
}

struct Tools {
    const char* amixer;
    const char* voltable;

    int mixer(int card, const char* control, int level, long* reading) const {
        char number[16], name[160], raw[16];
        std::snprintf(number, sizeof number, "%d", card);
        std::snprintf(name, sizeof name, "name=%s", control);
        std::snprintf(raw, sizeof raw, "%d", level);
        const char* args[] = {amixer, "-c", number, reading ? "cget" : "cset", name,
                              reading ? nullptr : raw, nullptr};
        return run(args, reading);
    }

    int curve(const unsigned char (&points)[7]) const {
        char values[7][4];  // each point is at most three digits
        const char* args[11] = {voltable, "curve", "stock"};
        for (int i = 0; i < 7; ++i) {
            std::snprintf(values[i], sizeof values[i], "%u", unsigned(points[i]));
            args[i + 3] = values[i];
        }
        return run(args);
    }

    int preset(const char* name) const {
        const char* args[] = {voltable, name, nullptr};
        return run(args);
    }
};

#ifdef CINDER_HOST_SYNTAX_ONLY
// The shell harness must never adjust the host's mixer.
constexpr Tools device = {"/dev/null", "/dev/null"};
#else
constexpr Tools device = {"/bin/amixer", "/system/vendor/cinder/bin/cinder-voltable"};
#endif

}  // namespace volume_tools
