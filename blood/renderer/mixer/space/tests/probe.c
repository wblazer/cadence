#include "renderer.h"
#include <assert.h>
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

int main(int argc, char **argv) {
    assert(argc == 6);
    size_t length = strtoul(argv[1], NULL, 10);
    unsigned rate = strtoul(argv[2], NULL, 10);
    size_t frames = strtoul(argv[3], NULL, 10);
    int offline = atoi(argv[4]);
    int reset = atoi(argv[5]);
    assert(length && length <= (1 << 26) && frames && frames <= (1 << 24));
    uint8_t *json = malloc(length);
    assert(json && fread(json, 1, length, stdin) == length);
    char error[512];
    CadenceRenderer *r = cadence_renderer_new(json, length, NULL, rate, offline, error, sizeof error);
    free(json);
    if (!r) {
        fprintf(stderr, "%s\n", error);
        return 1;
    }
    assert(cadence_renderer_tracks(r) == 1);
    float *taps = malloc(frames * 2 * sizeof(float));
    assert(taps);
    for (int pass = 0; pass <= reset; pass++) {
        if (pass) cadence_renderer_seek(r, 0);
        cadence_renderer_play(r, 1);
        for (size_t i = 0; i < frames; i++) {
            float out[2], sample[2];
            cadence_renderer_render(r, out, 1);
            cadence_renderer_last(r, sample, NULL, 1);
            assert(isfinite(sample[0]) && isfinite(sample[1]));
            if (pass) assert(!memcmp(sample, taps + i * 2, sizeof sample));
            memcpy(taps + i * 2, sample, sizeof sample);
        }
        assert(!cadence_renderer_failed(r));
    }
    assert(fwrite(taps, 2 * sizeof(float), frames, stdout) == frames);
    free(taps);
    cadence_renderer_free(r);
    return 0;
}
