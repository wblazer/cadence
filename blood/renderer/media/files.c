#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <limits.h>
#include <stdint.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

static int same(const struct stat *a, const struct stat *b) {
    return a->st_dev == b->st_dev && a->st_ino == b->st_ino &&
        a->st_size == b->st_size && a->st_ctim.tv_sec == b->st_ctim.tv_sec &&
        a->st_ctim.tv_nsec == b->st_ctim.tv_nsec;
}

static int directory(const uint8_t *path, size_t len) {
    if (!len || len >= PATH_MAX || *path != '/' || memchr(path, 0, len)) return -1;
    char copy[PATH_MAX];
    memcpy(copy, path, len);
    copy[len] = 0;
    int root = open("/", O_PATH | O_DIRECTORY | O_CLOEXEC);
    if (root < 0) return -1;
    char *state = NULL;
    for (char *p = strtok_r(copy, "/", &state); p; p = strtok_r(NULL, "/", &state)) {
        int next = strcmp(p, "..") ? openat(root, p, O_PATH | O_DIRECTORY | O_CLOEXEC | O_NOFOLLOW) : -1;
        int err = errno;
        close(root);
        if (next < 0) return err == ENOENT && strcmp(p, "..") ? -2 : -1;
        root = next;
    }
    return root;
}

int32_t cadence_audio_file_open(const uint8_t *path, size_t len, const uint8_t *id, size_t n,
                                uint64_t bytes, uint64_t *stamp, size_t count) {
    if (n != 32 || count != 4) return -1;
    char name[37];
    for (size_t i = 0; i < 32; i++) {
        if (!((id[i] >= '0' && id[i] <= '9') || (id[i] >= 'a' && id[i] <= 'f'))) return -1;
        name[i] = (char)id[i];
    }
    memcpy(name + 32, ".wav", 5);
    int dir = directory(path, len);
    if (dir < 0) return dir;
    struct stat before, opened;
    if (fstatat(dir, name, &before, AT_SYMLINK_NOFOLLOW)) {
        int missing = errno == ENOENT;
        close(dir);
        return missing ? -2 : -1;
    }
    if (!S_ISREG(before.st_mode) || before.st_nlink != 1 || (uint64_t)before.st_size != bytes) {
        close(dir);
        return -1;
    }
    int fd = openat(dir, name, O_RDONLY | O_NOFOLLOW | O_CLOEXEC | O_NONBLOCK | O_NOCTTY);
    close(dir);
    if (fd < 0) return -1;
    if (fstat(fd, &opened) || !same(&before, &opened)) {
        close(fd);
        return -1;
    }
    stamp[0] = opened.st_dev;
    stamp[1] = opened.st_ino;
    stamp[2] = opened.st_ctim.tv_sec;
    stamp[3] = opened.st_ctim.tv_nsec;
    return fd;
}

int32_t cadence_audio_file_read(int32_t fd, uint8_t *data, size_t len) {
    while (len) {
        ssize_t n = read(fd, data, len);
        if (n < 0 && errno == EINTR) continue;
        if (n <= 0) return 0;
        data += n;
        len -= n;
    }
    return 1;
}

int32_t cadence_audio_file_unchanged(int32_t fd, const uint64_t *stamp, size_t count) {
    struct stat after;
    return count == 4 && !fstat(fd, &after) && stamp[0] == (uint64_t)after.st_dev &&
        stamp[1] == (uint64_t)after.st_ino && stamp[2] == (uint64_t)after.st_ctim.tv_sec &&
        stamp[3] == (uint64_t)after.st_ctim.tv_nsec;
}

void cadence_audio_file_close(int32_t fd) { close(fd); }
