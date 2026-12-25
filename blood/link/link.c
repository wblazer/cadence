#define _GNU_SOURCE
#include "link.h"
#include <errno.h>
#include <limits.h>
#include <signal.h>
#include <spawn.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

enum { MAX_COMMAND = 256 * 1024, MAX_FRAME = 4 * 1024 * 1024 };

static int channel = -1;
static pid_t engine = -1;
static uint8_t tx[MAX_COMMAND * 2 + 2], rx[MAX_FRAME + 1];
static size_t queued, begin, checked, end;

static void disconnect(void) {
    if (channel >= 0) close(channel);
    channel = -1;
    queued = begin = checked = end = 0;
}

static int flush(void) {
    if (channel < 0) return 0;
    if (!queued) return 1;
    ssize_t n = send(channel, tx, queued, MSG_DONTWAIT | MSG_NOSIGNAL);
    if (n > 0) {
        queued -= (size_t)n;
        if (queued) memmove(tx, tx + n, queued);
        return 1;
    }
    if (n < 0 && (errno == EINTR || errno == EAGAIN)) return 1;
    disconnect();
    return 0;
}

int32_t cadence_link_open(void) {
    if (channel >= 0) return 1;
    if (engine > 0) cadence_link_close();

    char path[PATH_MAX];
    char *program = getenv("CADENCE_ENGINE");
    if (!program || !*program) {
        ssize_t n = readlink("/proc/self/exe", path, sizeof path);
        if (n < 1 || n >= (ssize_t)sizeof path) return 0;
        path[n] = 0;
        char *name = strrchr(path, '/');
        if (!name || (size_t)(name + 1 - path) > sizeof path - sizeof "cadence-studio") return 0;
        memcpy(name + 1, "cadence-studio", sizeof "cadence-studio");
        program = path;
    }
    if (program[0] != '/') return 0;

    int pair[2];
    if (socketpair(AF_UNIX, SOCK_STREAM | SOCK_CLOEXEC, 0, pair) < 0) return 0;
    posix_spawn_file_actions_t actions;
    int err = posix_spawn_file_actions_init(&actions);
    if (!err) {
        err = posix_spawn_file_actions_adddup2(&actions, pair[1], STDIN_FILENO);
        if (!err) err = posix_spawn_file_actions_adddup2(&actions, pair[1], STDOUT_FILENO);
        if (!err) err = posix_spawn_file_actions_addclosefrom_np(&actions, 3);
        if (!err) {
            char *args[] = {program, "--blood", NULL};
            pid_t child;
            err = posix_spawn(&child, program, &actions, NULL, args, environ);
            if (!err) engine = child;
        }
        posix_spawn_file_actions_destroy(&actions);
    }
    close(pair[1]);
    if (err) {
        close(pair[0]);
        return 0;
    }
    channel = pair[0];
    return 1;
}

int32_t cadence_link_send(const uint8_t *src, size_t len) {
    if (!src || len < 2 || len > MAX_COMMAND || memchr(src, '\n', len) ||
        memchr(src, 0, len) || !flush() || len + 1 > sizeof tx - queued) return 0;
    memcpy(tx + queued, src, len);
    queued += len;
    tx[queued++] = '\n';
    return flush();
}

int32_t cadence_link_poll(uint8_t *dst, size_t cap) {
    if (!flush()) return -1;
    for (;;) {
        const uint8_t *lf = memchr(rx + checked, '\n', end - checked);
        if (lf) {
            size_t len = (size_t)(lf - (rx + begin));
            if (len < 2) break;
            if (!dst || cap < len) return -(int32_t)len;
            memcpy(dst, rx + begin, len);
            begin += len + 1;
            if (begin == end) begin = end = 0;
            checked = begin;
            return (int32_t)len;
        }
        if (begin) {
            end -= begin;
            memmove(rx, rx + begin, end);
            begin = 0;
        }
        checked = end;
        if (end == sizeof rx) break;
        ssize_t n = recv(channel, rx + end, sizeof rx - end, MSG_DONTWAIT);
        if (n < 0 && (errno == EAGAIN || errno == EINTR)) return 0;
        if (n <= 0) break;
        end += (size_t)n;
    }
    disconnect();
    return -1;
}

void cadence_link_close(void) {
    if (engine > 0) {
        int closed = 0;
        for (int i = 0; i < 200; ++i) {
            if (channel >= 0) {
                if (!closed && flush() && !queued) {
                    shutdown(channel, SHUT_WR);
                    closed = 1;
                }
                if (channel >= 0) (void)recv(channel, rx, sizeof rx, MSG_DONTWAIT);
            }
            pid_t result = waitpid(engine, NULL, WNOHANG);
            if (result == engine || (result < 0 && errno == ECHILD)) {
                engine = -1;
                break;
            }
            nanosleep(&(struct timespec){.tv_nsec = 10000000}, NULL);
        }
        if (engine > 0) {
            kill(engine, SIGKILL);
            while (waitpid(engine, NULL, 0) < 0 && errno == EINTR) {}
            engine = -1;
        }
    }
    disconnect();
}
