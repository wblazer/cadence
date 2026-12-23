#define _GNU_SOURCE
#include <fcntl.h>
#include <errno.h>
#include <inttypes.h>
#include <limits.h>
#include <stdio.h>
#include <string.h>
#include <sys/file.h>
#include <sys/random.h>
#include <sys/stat.h>
#include <unistd.h>

static int name(char *buf, const uint8_t *p, size_t n) {
    if (!n || n >= PATH_MAX || memchr(p, 0, n)) return 0;
    memcpy(buf, p, n);
    buf[n] = 0;
    return 1;
}

int32_t cadence_storage_dir(const uint8_t *p, size_t n, int32_t create) {
    char buf[PATH_MAX];
    if (!name(buf, p, n) || buf[0] != '/') return -1;
    int flags = O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC;
    char *rest, *part = strtok_r(buf, "/", &rest);
    int dir = open("/", flags | (part ? O_PATH : O_RDONLY));
    while (part && dir >= 0) {
        if (!strcmp(part, "..")) {
            close(dir);
            return -1;
        }
        char *next = strtok_r(NULL, "/", &rest);
        if (!next && create) mkdirat(dir, part, 0700);
        int child = openat(dir, part, flags | (next ? O_PATH : O_RDONLY));
        close(dir);
        dir = child;
        part = next;
    }
    return dir;
}

int32_t cadence_storage_open(int32_t dir, const uint8_t *p, size_t n, int32_t flags) {
    char buf[PATH_MAX];
    if (!name(buf, p, n) || strchr(buf, '/')) return -1;
    int mode = flags == 1 ? O_CREAT | O_EXCL | O_RDWR : flags == 2 ? O_CREAT | O_RDWR : O_RDONLY;
    int fd = openat(dir, buf, mode | O_CLOEXEC | O_NOFOLLOW | O_NONBLOCK, 0600);
    if (fd < 0) return -1;
    struct stat st;
    if (fstat(fd, &st) || !S_ISREG(st.st_mode) || (flags != 3 && st.st_nlink != 1) ||
        (flags == 2 && flock(fd, LOCK_EX | LOCK_NB))) {
        close(fd);
        return -1;
    }
    return fd;
}

int64_t cadence_storage_size(int32_t fd) {
    struct stat st;
    return fstat(fd, &st) ? -1 : st.st_size;
}

int64_t cadence_storage_modified(int32_t fd) {
    struct stat st;
    if (fstat(fd, &st) || st.st_mtim.tv_sec < 0) return 0;
    return st.st_mtim.tv_sec * 1000 + st.st_mtim.tv_nsec / 1000000;
}

int32_t cadence_storage_stat(int32_t fd, int32_t ctime, uint8_t *out, size_t cap) {
    struct stat st;
    if (fstat(fd, &st)) return -1;
    return snprintf((char *)out, cap, "%ju:%ju:%jd:%jd:%ld:%jd:%ld",
        (uintmax_t)st.st_dev, (uintmax_t)st.st_ino, (intmax_t)st.st_size,
        (intmax_t)st.st_mtim.tv_sec, st.st_mtim.tv_nsec,
        ctime ? (intmax_t)st.st_ctim.tv_sec : 0, ctime ? st.st_ctim.tv_nsec : 0L);
}

int64_t cadence_storage_read(int32_t fd, uint8_t *dst, size_t n) {
    return read(fd, dst, n);
}

int64_t cadence_storage_write(int32_t fd, const uint8_t *src, size_t n) {
    return write(fd, src, n);
}

int32_t cadence_storage_rename(int32_t dir, const uint8_t *a, size_t n, const uint8_t *b, size_t m, int32_t exchange) {
    char from[PATH_MAX], to[PATH_MAX];
    if (!name(from, a, n) || !name(to, b, m) || strchr(from, '/') || strchr(to, '/')) return -1;
    return renameat2(dir, from, dir, to, exchange ? RENAME_EXCHANGE : RENAME_NOREPLACE);
}

int32_t cadence_storage_unlink(int32_t dir, const uint8_t *p, size_t n) {
    char buf[PATH_MAX];
    if (!name(buf, p, n) || strchr(buf, '/')) return -1;
    return unlinkat(dir, buf, 0);
}

int32_t cadence_storage_exists(int32_t dir, const uint8_t *p, size_t n) {
    char buf[PATH_MAX];
    struct stat st;
    if (!name(buf, p, n) || strchr(buf, '/')) return -1;
    if (!fstatat(dir, buf, &st, AT_SYMLINK_NOFOLLOW)) return 1;
    return errno == ENOENT ? 0 : -1;
}

uint64_t cadence_storage_random(void) {
    uint64_t v;
    return getrandom(&v, sizeof v, 0) == sizeof v ? v : 0;
}

int32_t cadence_storage_sync(int32_t fd) { return fsync(fd); }
void cadence_storage_close(int32_t fd) { close(fd); }
