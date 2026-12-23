#define _POSIX_C_SOURCE 200809L
#include "renderer.h"
#include <assert.h>
#include <math.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <time.h>
#include <unistd.h>

static _Thread_local int in_audio;
static _Thread_local unsigned forbidden;

#define WATCH(ret, name, args, call) \
    ret __real_##name args; \
    ret __wrap_##name args { forbidden += in_audio; return __real_##name call; }

WATCH(void *, malloc, (size_t n), (n))
WATCH(void *, realloc, (void *p, size_t n), (p,n))
WATCH(void *, calloc, (size_t n, size_t w), (n,w))
WATCH(void, free, (void *p), (p))
WATCH(int, posix_memalign, (void **p, size_t a, size_t n), (p,a,n))
WATCH(void *, mmap, (void *p, size_t n, int a, int b, int fd, off_t off), (p,n,a,b,fd,off))
WATCH(int, munmap, (void *p, size_t n), (p,n))
WATCH(int, pthread_mutex_lock, (pthread_mutex_t *p), (p))
WATCH(int, pthread_cond_wait, (pthread_cond_t *p, pthread_mutex_t *m), (p,m))
WATCH(ssize_t, read, (int fd, void *p, size_t n), (fd,p,n))
WATCH(ssize_t, write, (int fd, const void *p, size_t n), (fd,p,n))

static double clock_ms(void) {
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return ts.tv_sec * 1000.0 + ts.tv_nsec * 1e-6;
}

static int compare(const void *a, const void *b) {
    double x = *(const double *)a, y = *(const double *)b;
    return (x > y) - (x < y);
}

static void change(CadenceRenderer *r, int n, uint64_t track) {
    switch (n) {
    case 0: cadence_renderer_play(r, 1); break;
    case 384: cadence_renderer_seek(r, 3.25); break;
    case 2200: cadence_renderer_play(r, 0); break;
    case 2202: cadence_renderer_note(r, track, 60, 0.875); break;
    case 2252: cadence_renderer_note(r, track, 60, 0); break;
    case 2448: cadence_renderer_panic(r); break;
    case 2450: cadence_renderer_seek(r, 0); cadence_renderer_play(r, 1); break;
    }
}

int main(int argc, char **argv) {
    if (argc != 4) {
        fprintf(stderr, "Usage: check-live PROJECT.cadence TRACK_ID RAW_FLOAT_FILE_OR_DASH\n");
        return 1;
    }
    FILE *f = fopen(argv[1], "rb");
    assert(f && !fseek(f, 0, SEEK_END));
    long size = ftell(f);
    rewind(f);
    assert(size > 0);
    uint8_t *json = malloc(size);
    assert(json && fread(json, 1, size, f) == (size_t)size);
    fclose(f);
    char error[512];
    CadenceRenderer *r = cadence_renderer_new(json, size, NULL, 48000, 0, error, sizeof(error));
    if (!r) { fprintf(stderr, "%s\n", error); return 1; }
    int bench = !strcmp(argv[3], "-");
    CadenceRenderer *other = bench ? NULL : cadence_renderer_new(json, size, NULL, 48000, 0, error, sizeof(error));
    free(json);
    uint64_t id = strtoull(argv[2], NULL, 10);
    size_t tracks = cadence_renderer_tracks(r);
    float *levels = calloc(tracks + 1, 2 * sizeof(float));
    float *gains = calloc(tracks + 1, sizeof(float));
    assert(levels && gains);
    FILE *out = bench ? NULL : fopen(argv[3], "wb");
    assert(bench || (out && other));
    float buf[512], split[512], peak = 0, monitor[2];
    double times[2048];
    int misses = 0;
    for (int n = 0; n < (bench ? 2176 : 2688); n++) {
        in_audio = 1;
        if (!bench || !n) change(r, n, id);
        double start = clock_ms();
        cadence_renderer_render(r, buf, 256);
        double ms = clock_ms() - start;
        cadence_renderer_meters(r, monitor, levels, tracks);
        assert(isfinite(cadence_renderer_last(r, levels, gains, tracks)));
        if (!bench) {
            change(other, n, id);
            size_t cut = 1 + ((n * 31) % 255);
            cadence_renderer_render(other, split, cut);
            cadence_renderer_render(other, split + cut * 2, 256 - cut);
            assert(!memcmp(buf, split, sizeof(buf)));
            assert(cadence_renderer_beat(r) == cadence_renderer_beat(other));
            assert(cadence_renderer_playing(r) == cadence_renderer_playing(other));
        }
        in_audio = 0;
        if (n >= 128 && n < 2176) {
            times[n - 128] = ms;
            misses += ms > 256.0 / 48;
        }
        if (out) assert(fwrite(buf, sizeof(buf), 1, out) == 1);
        for (size_t i = 0; i < 512; i++) {
            assert(isfinite(buf[i]) && fabsf(buf[i]) < 0.971f);
            peak = fmaxf(peak, fabsf(buf[i]));
        }
    }
    if (out) fclose(out);
    qsort(times, 2048, sizeof(double), compare);
    printf("Blood rate=48000 block=256 peak=%.7f p50=%.6f p99=%.6f misses=%d forbidden=%u\n",
           peak, times[1024], times[2027], misses, forbidden);
    assert(!forbidden && peak > 0);
    free(gains);
    free(levels);
    cadence_renderer_free(other);
    cadence_renderer_free(r);
    return 0;
}
