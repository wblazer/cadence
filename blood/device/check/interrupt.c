#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <unistd.h>

static _Thread_local int waiting, fail_prepare;

long snd_pcm_writei(void *pcm, const void *data, unsigned long frames) {
    static long (*next)(void *, const void *, unsigned long);
    if (!next) next = dlsym(RTLD_NEXT, "snd_pcm_writei");
    if (!unlink("underrun")) return -EPIPE;
    if (!unlink("wait-underrun")) waiting = -EPIPE;
    if (!unlink("interrupt")) waiting = -EINTR;
    if (!unlink("disconnect")) waiting = -ENODEV;
    if (!unlink("prepare-failure")) {
        waiting = -EPIPE;
        fail_prepare = 1;
    }
    if (waiting) return -EAGAIN;
    return next(pcm, data, frames);
}

int snd_pcm_wait(void *pcm, int timeout) {
    static int (*next)(void *, int);
    if (!next) next = dlsym(RTLD_NEXT, "snd_pcm_wait");
    int error = waiting;
    waiting = 0;
    return error ? error : next(pcm, timeout);
}

int snd_pcm_prepare(void *pcm) {
    static int (*next)(void *);
    if (!next) next = dlsym(RTLD_NEXT, "snd_pcm_prepare");
    if (fail_prepare) {
        fail_prepare = 0;
        return -EIO;
    }
    return next(pcm);
}
