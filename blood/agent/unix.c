#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <poll.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <sys/file.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/un.h>
#include <time.h>
#include <unistd.h>

static int lock_fd = -1, listener = -1, parent = -1;
static ino_t bound_inode;
static char leaf[sizeof(((struct sockaddr_un *)0)->sun_path)];

uint32_t cadence_agent_uid(void) { return geteuid(); }

uint64_t cadence_agent_now(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return (uint64_t)t.tv_sec * 1000 + t.tv_nsec / 1000000;
}

static int address(const uint8_t *data, size_t size, int create,
                   struct sockaddr_un *addr, char *name) {
    char path[sizeof(addr->sun_path)];
    if (!size || data[0] != '/' || size >= sizeof path || memchr(data, 0, size)) return -1;
    memcpy(path, data, size);
    path[size] = 0;
    char *slash = strrchr(path, '/');
    if (slash == path || !slash[1]) return -1;
    strcpy(name, slash + 1);
    *slash = 0;
    while (slash > path && slash[-1] == '/') *--slash = 0;
    if (create && mkdir(path, 0700) && errno != EEXIST) return -2;
    int dir = open(path, O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC | O_PATH);
    if (dir < 0) return -2;
    struct stat st;
    if (fstat(dir, &st) || st.st_uid != geteuid() || (st.st_mode & 077)) {
        close(dir);
        return -2;
    }
    addr->sun_family = AF_UNIX;
    int n = snprintf(addr->sun_path, sizeof addr->sun_path, "/proc/self/fd/%d/%s", dir, name);
    if (n < 0 || (size_t)n >= sizeof addr->sun_path) {
        close(dir);
        return -1;
    }
    return dir;
}

static int owned_socket(int dir, const char *name, ino_t *ino) {
    struct stat st;
    if (fstatat(dir, name, &st, AT_SYMLINK_NOFOLLOW)) return errno == ENOENT ? 0 : -1;
    if (st.st_uid != geteuid() || !S_ISSOCK(st.st_mode)) return -1;
    *ino = st.st_ino;
    return 1;
}

static int local_peer(int fd) {
    struct ucred c;
    socklen_t len = sizeof c;
    return !getsockopt(fd, SOL_SOCKET, SO_PEERCRED, &c, &len) && c.uid == geteuid();
}

static int dial(struct sockaddr_un *addr) {
    int fd = socket(AF_UNIX, SOCK_CLOEXEC | SOCK_NONBLOCK | SOCK_STREAM, 0);
    if (fd < 0) return -1;
    if (connect(fd, (struct sockaddr *)addr, sizeof *addr)) {
        int stale = errno == ECONNREFUSED;
        close(fd);
        return stale ? -2 : -1;
    }
    if (!local_peer(fd)) {
        close(fd);
        return -1;
    }
    return fd;
}

int32_t cadence_agent_connect(const uint8_t *data, size_t size) {
    struct sockaddr_un addr = {0};
    char name[sizeof addr.sun_path];
    int dir = address(data, size, 0, &addr, name);
    if (dir < 0) return dir;
    ino_t ino;
    int fd = owned_socket(dir, name, &ino) == 1 ? dial(&addr) : -1;
    close(dir);
    return fd;
}

void cadence_agent_stop(void) {
    ino_t ino;
    if (listener >= 0) close(listener);
    if (parent >= 0) {
        if (bound_inode && owned_socket(parent, leaf, &ino) == 1 && ino == bound_inode)
            unlinkat(parent, leaf, 0);
        close(parent);
    }
    if (lock_fd >= 0) close(lock_fd);
    bound_inode = 0;
    listener = parent = lock_fd = -1;
}

int32_t cadence_agent_listen(const uint8_t *data, size_t size) {
    if (listener >= 0) return -3;
    struct sockaddr_un addr = {0};
    parent = address(data, size, 1, &addr, leaf);
    if (parent < 0) return parent;
    char lock_name[sizeof leaf + 5];
    snprintf(lock_name, sizeof lock_name, "%s.lock", leaf);
    lock_fd = openat(parent, lock_name, O_WRONLY | O_CLOEXEC | O_CREAT | O_NONBLOCK | O_NOFOLLOW, 0600);
    struct stat st;
    int err = -3;
    if (lock_fd < 0 || fstat(lock_fd, &st) || !S_ISREG(st.st_mode) ||
        st.st_uid != geteuid() || flock(lock_fd, LOCK_EX | LOCK_NB)) goto fail;
    ino_t ino, check;
    int status = owned_socket(parent, leaf, &ino);
    if (status < 0) goto fail;
    if (status) {
        int old = dial(&addr);
        if (old >= 0) close(old);
        if (old != -2 || owned_socket(parent, leaf, &check) != 1 || check != ino ||
            unlinkat(parent, leaf, 0)) goto fail;
    }
    err = -4;
    listener = socket(AF_UNIX, SOCK_STREAM | SOCK_CLOEXEC | SOCK_NONBLOCK, 0);
    if (listener < 0 || bind(listener, (struct sockaddr *)&addr, sizeof addr) ||
        owned_socket(parent, leaf, &bound_inode) != 1 ||
        fchmodat(parent, leaf, 0600, 0) || listen(listener, 16)) goto fail;
    return 0;
fail:
    cadence_agent_stop();
    return err;
}

int32_t cadence_agent_accept(void) {
    int fd = accept4(listener, NULL, NULL, SOCK_CLOEXEC | SOCK_NONBLOCK);
    if (fd >= 0 && !local_peer(fd)) {
        close(fd);
        return -1;
    }
    return fd;
}

int32_t cadence_agent_connected(int32_t fd) {
    char byte;
    return recv(fd, &byte, 1, MSG_DONTWAIT | MSG_PEEK) < 0 && errno == EAGAIN;
}

void cadence_agent_close(int32_t fd) { close(fd); }

int32_t cadence_agent_wait(int32_t fd, int32_t output, int32_t ms) {
    struct pollfd p = {fd, output ? POLLOUT : POLLIN, 0};
    return poll(&p, 1, ms);
}

static int32_t count(ssize_t n) {
    if (n > 0) return n;
    return n < 0 && (errno == EAGAIN || errno == EINTR) ? 0 : -1;
}

int32_t cadence_agent_read(int32_t fd, uint8_t *dst, size_t cap) {
    return count(read(fd, dst, cap));
}

int32_t cadence_agent_send(int32_t fd, const uint8_t *data, size_t size) {
    return count(send(fd, data, size, MSG_NOSIGNAL));
}

int32_t cadence_agent_write(int32_t fd, const uint8_t *data, size_t size) {
    while (size) {
        ssize_t n = write(fd, data, size);
        if (n < 0 && errno == EINTR) continue;
        if (n <= 0) return -1;
        data += n;
        size -= n;
    }
    return 0;
}

int32_t cadence_agent_tty(void) { return isatty(STDOUT_FILENO); }
