#define _GNU_SOURCE
#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <limits.h>
#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <sys/file.h>
#include <sys/stat.h>
#include <unistd.h>

double cadence_tools_sin(double x) { return sin(x); }
double cadence_tools_cos(double x) { return cos(x); }
double cadence_tools_pow(double x, double y) { return pow(x, y); }
double cadence_tools_fmod(double x, double y) { return fmod(x, y); }

static int component(char *dst, const uint8_t *src, size_t n) {
    if (!n || n > NAME_MAX || memchr(src, 0, n) || memchr(src, '/', n)) return 0;
    memcpy(dst, src, n);
    dst[n] = 0;
    return strcmp(dst, ".") && strcmp(dst, "..");
}

int32_t cadence_tools_child(int32_t dir, const uint8_t *p, size_t n, int32_t create) {
    char name[NAME_MAX + 1];
    if (!component(name, p, n)) return -1;
    if (create && mkdirat(dir, name, 0700) && errno != EEXIST) return -1;
    return openat(dir, name, O_DIRECTORY | O_CLOEXEC | O_NOFOLLOW | O_RDONLY);
}

int32_t cadence_tools_lock(int32_t fd) { return flock(fd, LOCK_EX | LOCK_NB); }

uint64_t cadence_tools_list(int32_t fd) {
    int copy = openat(fd, ".", O_DIRECTORY | O_CLOEXEC | O_RDONLY);
    if (copy < 0) return 0;
    DIR *stream = fdopendir(copy);
    if (!stream) close(copy);
    return (uintptr_t)stream;
}

int32_t cadence_tools_next(uint64_t handle, uint8_t *dst, size_t cap) {
    errno = 0;
    struct dirent *item = readdir((DIR *)(uintptr_t)handle);
    if (!item) return errno ? -1 : 0;
    size_t n = strlen(item->d_name);
    if (n > cap) return -1;
    memcpy(dst, item->d_name, n);
    return (int32_t)n;
}

void cadence_tools_end(uint64_t handle) { closedir((DIR *)(uintptr_t)handle); }

int32_t cadence_tools_regular(int32_t dir, const uint8_t *p, size_t n) {
    char name[NAME_MAX + 1];
    if (!component(name, p, n)) return -1;
    int held = openat(dir, name, O_PATH | O_CLOEXEC | O_NOFOLLOW);
    if (held < 0) return -1;
    struct stat st;
    int fd = -1;
    if (!fstat(held, &st) && S_ISREG(st.st_mode) && st.st_nlink == 1) {
        char proc[64];
        snprintf(proc, sizeof proc, "/proc/self/fd/%d", held);
        fd = open(proc, O_RDONLY | O_CLOEXEC | O_NONBLOCK | O_NOCTTY);
    }
    close(held);
    return fd;
}

int32_t cadence_tools_rename(int32_t from, const uint8_t *p, size_t n, int32_t to,
                             const uint8_t *q, size_t m, int32_t swap) {
    char a[NAME_MAX + 1], b[NAME_MAX + 1];
    if (!component(a, p, n) || !component(b, q, m)) return -1;
    return renameat2(from, a, to, b, swap ? RENAME_EXCHANGE : RENAME_NOREPLACE);
}
