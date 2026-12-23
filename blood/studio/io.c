#include <errno.h>
#include <fcntl.h>
#include <poll.h>
#include <signal.h>
#include <stdint.h>
#include <sys/stat.h>
#include <unistd.h>

static volatile sig_atomic_t quit;

static void interrupted(int sig) {
    (void)sig;
    quit = 1;
}

int32_t cadence_studio_quit(void) {
    return quit;
}

int32_t cadence_studio_connect(int32_t headless) {
    umask(0077);
    if (signal(SIGPIPE, SIG_IGN) == SIG_ERR) return -1;
    if (signal(SIGTERM, interrupted) == SIG_ERR || signal(SIGINT, interrupted) == SIG_ERR) return -1;
    if (headless) return 0;
    for (int fd = 0; fd < 2; fd++) {
        int flags = fcntl(fd, F_GETFL);
        if (flags < 0 || fcntl(fd, F_SETFL, flags | O_NONBLOCK) < 0) return -1;
    }
    return 0;
}

int32_t cadence_studio_path(uint8_t *dst, size_t size) {
    ssize_t n = readlink("/proc/self/exe", (char *)dst, size);
    return n > 0 && (size_t)n < size ? (int32_t)n : 0;
}

void cadence_studio_poll(int32_t input, int32_t output, int32_t ms) {
    struct pollfd fds[] = {{input ? 0 : -1, POLLIN, 0}, {output ? 1 : -1, POLLOUT, 0}};
    poll(fds, 2, ms);
}

static int32_t count(ssize_t n) {
    if (n > 0) return (int32_t)n;
    if (n < 0 && (errno == EAGAIN || errno == EINTR)) return 0;
    return -1;
}

int32_t cadence_studio_read(uint8_t *dst, size_t size) {
    return count(read(0, dst, size));
}

int32_t cadence_studio_write(const uint8_t *src, size_t size) {
    return count(write(1, src, size));
}
