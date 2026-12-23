#define _POSIX_C_SOURCE 200809L
#include "renderer.h"
#include <assert.h>
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

static double clock_ms(void) {
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return ts.tv_sec * 1000.0 + ts.tv_nsec * 1e-6;
}

static int compare(const void *a, const void *b) {
    double x = *(const double *)a;
    double y = *(const double *)b;
    return (x > y) - (x < y);
}

int main(int argc, char **argv) {
    if (argc != 4 && argc != 5) {
        fprintf(stderr, "Usage: check PROJECT.cadence RATE RAW_FLOAT_FILE_OR_DASH [END_BEAT]\n");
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
    uint32_t sr = atoi(argv[2]);
    char error[512];
    int offline = strcmp(argv[3], "-") != 0;
    CadenceRenderer *r = cadence_renderer_new(json, size, NULL, sr, offline, error, sizeof(error));
    free(json);
    if (!r) {
        fprintf(stderr, "%s\n", error);
        return 1;
    }
    if (argc == 5) {
        double end = strtod(argv[4], NULL);
        assert(cadence_renderer_release_at(r, end));
    }
    uint64_t frames = cadence_renderer_frames(r);
    assert(frames && !cadence_renderer_playing(r));
    for (int i = 0; i <= 32; i++) {
        double beat = i * 0.5;
        assert(fabs(cadence_renderer_beat_at(r, cadence_renderer_seconds_at(r, beat)) - beat) < 1e-7);
    }
    FILE *out = offline ? fopen(argv[3], "wb") : NULL;
    assert(!offline || out);
    float buffer[512], peak = 0;
    double times[2048];
    size_t n = 0;
    cadence_renderer_play(r, 1);
    for (uint64_t i = 0; i < frames; i += 256) {
        size_t len = frames - i < 256 ? frames - i : 256;
        double start = clock_ms();
        cadence_renderer_render(r, buffer, len);
        double elapsed = clock_ms() - start;
        if (i >= 256 * 128 && n < 2048) times[n++] = elapsed;
        for (size_t j = 0; j < len * 2; j++) {
            assert(isfinite(buffer[j]) && fabsf(buffer[j]) < 0.971f);
            peak = fmaxf(peak, fabsf(buffer[j]));
        }
        if (out) assert(fwrite(buffer, sizeof(float) * 2, len, out) == len);
        if (!offline && n == 2048) break;
    }
    if (out) fclose(out);
    if (offline) assert(!cadence_renderer_playing(r));
    qsort(times, n, sizeof(double), compare);
    printf("rate=%u frames=%llu tracks=%zu peak=%.7f beat=%.7f p50=%.4f p99=%.4f n=%zu\n",
           sr, (unsigned long long)frames, cadence_renderer_tracks(r), peak, cadence_renderer_beat(r),
           n ? times[n/2] : 0, n ? times[n*99/100] : 0, n);
    cadence_renderer_free(r);
    return 0;
}
