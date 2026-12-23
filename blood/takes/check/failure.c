#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <unistd.h>

long snd_pcm_readi(void *pcm, void *buf, unsigned long frames) {
    static long (*next)(void *, void *, unsigned long);
    static long count;
    if (!next) next = dlsym(RTLD_NEXT, "snd_pcm_readi");
    if (!count && !access("late", F_OK)) usleep(120000);
    if (count >= 16384 && !access("interrupted", F_OK)) return -EPIPE;
    if (count >= 16384 && !access("stall", F_OK)) {
        usleep(10000);
        return -EAGAIN;
    }
    long n = next(pcm, buf, frames);
    if (n > 0) count += n;
    return n;
}

ssize_t pwrite(int fd, const void *bytes, size_t n, off_t offset) {
    static ssize_t (*next)(int, const void *, size_t, off_t);
    if (!next) next = dlsym(RTLD_NEXT, "pwrite");
    if (offset > 44 && !access("full", F_OK)) {
        errno = ENOSPC;
        return -1;
    }
    return next(fd, bytes, n, offset);
}
