#include "renderer.h"
#include <string.h>

/* Renders windows in order and writes every value the studio can read from each frame:
 * output, guard input, returns, then per track post-fader L, R and duck gain. Insert
 * gain-reduction minima for the window follow the last frame. */
uint64_t reuse_windows(CadenceRenderer *r, int warm, const uint64_t *starts, size_t count, size_t frames,
                       size_t slots, float *out, size_t *replayed) {
    size_t tracks = cadence_renderer_tracks(r);
    float scratch[512];
    cadence_renderer_reductions(r, NULL, 0);
    uint64_t at = 0;
    if (warm) at = cadence_renderer_begin_pass(r, starts[0]);
    else cadence_renderer_play(r, 1);
    uint64_t resumed = at;
    *replayed = cadence_renderer_replayed(r);
    for (size_t w = 0; w < count; ++w) {
        while (at < starts[w]) {
            size_t n = starts[w] - at < 256 ? starts[w] - at : 256;
            cadence_renderer_render(r, scratch, n);
            at += n;
        }
        cadence_renderer_reductions(r, NULL, 0);
        for (size_t i = 0; i < frames; ++i, ++at, out += 7 + 3 * tracks) {
            cadence_renderer_render(r, out, 1);
            out[2] = cadence_renderer_last(r, out + 7, out + 7 + 2 * tracks, tracks);
            cadence_renderer_returns(r, out + 3);
        }
        cadence_renderer_reductions(r, out, slots);
        out += slots;
    }
    return resumed;
}
