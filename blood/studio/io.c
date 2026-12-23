#include <errno.h>
#include <fcntl.h>
#include <poll.h>
#include <signal.h>
#include <stdint.h>
#include <unistd.h>

int32_t cadence_studio_connect(void) {
    if (signal(SIGPIPE, SIG_IGN) == SIG_ERR) return -1;
    for (int fd = 0; fd < 2; fd++) {
        int flags = fcntl(fd, F_GETFL);
        if (flags < 0 || fcntl(fd, F_SETFL, flags | O_NONBLOCK) < 0) return -1;
    }
    return 0;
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
