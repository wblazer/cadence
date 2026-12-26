#include "renderer.h"
#include <pthread.h>
#include <stdatomic.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

uintptr_t cadence_agent_renderer(const uint8_t *json, size_t len,
                                 const uint8_t *media, size_t mlen,
                                 const uint8_t *cache, size_t clen,
                                 uint32_t rate, uint8_t *err, size_t cap) {
    char *m = mlen ? strndup((const char *)media, mlen) : NULL;
    char *c = clen ? strndup((const char *)cache, clen) : NULL;
    CadenceRenderer *r = NULL;
    if ((!mlen || m) && (!clen || c))
        r = cadence_renderer_new_with_cache(json, len, m, c, rate, 1, (char *)err, cap);
    free(m);
    free(c);
    return (uintptr_t)r;
}

void cadence_agent_free(uintptr_t r) { cadence_renderer_free((CadenceRenderer *)r); }
size_t cadence_agent_tracks(uintptr_t r) { return cadence_renderer_tracks((CadenceRenderer *)r); }
void cadence_agent_seek(uintptr_t r, double beat) { cadence_renderer_seek((CadenceRenderer *)r, beat); }
void cadence_agent_play(uintptr_t r) { cadence_renderer_play((CadenceRenderer *)r, 1); }
uint64_t cadence_agent_begin_pass(uintptr_t r, uint64_t skip) {
    return cadence_renderer_begin_pass((CadenceRenderer *)r, skip);
}
void cadence_agent_forget(void) { cadence_renderer_forget(); }
uint64_t cadence_agent_release_at(uintptr_t r, double end) {
    return cadence_renderer_release_at((CadenceRenderer *)r, end);
}
double cadence_agent_seconds(uintptr_t r, double beat) {
    return cadence_renderer_seconds_at((CadenceRenderer *)r, beat);
}
double cadence_agent_beat(uintptr_t r, double seconds) {
    return cadence_renderer_beat_at((CadenceRenderer *)r, seconds);
}

void cadence_agent_render(uintptr_t r, float *dst, size_t samples) {
    cadence_renderer_render((CadenceRenderer *)r, dst, samples / 2);
}

int32_t cadence_agent_failed(uintptr_t r) {
    return cadence_renderer_failed((CadenceRenderer *)r);
}

float cadence_agent_last(uintptr_t r, float *tracks, size_t samples, float *duck, size_t count) {
    return cadence_renderer_last((CadenceRenderer *)r, tracks, duck, samples / 2 < count ? samples / 2 : count);
}

size_t cadence_agent_reductions(uintptr_t r, float *gains, size_t count) {
    return cadence_renderer_reductions((CadenceRenderer *)r, count ? gains : NULL, count);
}

extern int32_t cadence_agent_measure(uintptr_t, const uint8_t *, size_t, uint8_t *, size_t);

struct Worker {
    pthread_t thread;
    uintptr_t handle;
    size_t len, capacity;
    uint8_t *input, *output;
    _Atomic int32_t result;
    _Atomic int32_t cancelled;
};

static _Thread_local struct Worker *current;

static void *run(void *arg) {
    struct Worker *w = arg;
    current = w;
    int32_t n = cadence_agent_measure(w->handle, w->input, w->len, w->output, w->capacity);
    current = NULL;
    atomic_store(&w->result, n > 0 && (size_t)n <= w->capacity ? n : -1);
    return NULL;
}

uintptr_t cadence_agent_spawn(uintptr_t handle, const uint8_t *src, size_t len, uint32_t capacity) {
    struct Worker *w = calloc(1, sizeof *w);
    if (!w) return 0;
    w->handle = handle;
    w->len = len;
    w->capacity = capacity;
    w->input = malloc(len);
    w->output = malloc(capacity);
    atomic_init(&w->result, 0);
    atomic_init(&w->cancelled, 0);
    if (w->input && w->output) {
        memcpy(w->input, src, len);
        if (!pthread_create(&w->thread, NULL, run, w)) return (uintptr_t)w;
    }
    free(w->input);
    free(w->output);
    free(w);
    return 0;
}

int32_t cadence_agent_ready(uintptr_t worker) {
    struct Worker *w = (struct Worker *)worker;
    return atomic_load(&w->result);
}

void cadence_agent_cancel(uintptr_t worker) {
    atomic_store(&((struct Worker *)worker)->cancelled, 1);
}

int32_t cadence_agent_cancelled(void) {
    return current && atomic_load(&current->cancelled);
}

void cadence_agent_join(uintptr_t worker, uint8_t *dst, size_t capacity) {
    struct Worker *w = (struct Worker *)worker;
    pthread_join(w->thread, NULL);
    int32_t n = atomic_load(&w->result);
    if (n > 0 && (size_t)n <= capacity) memcpy(dst, w->output, n);
    free(w->input);
    free(w->output);
    free(w);
}
