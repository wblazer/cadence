#include "renderer.h"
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
double cadence_agent_seconds(uintptr_t r, double beat) {
    return cadence_renderer_seconds_at((CadenceRenderer *)r, beat);
}
double cadence_agent_beat(uintptr_t r, double seconds) {
    return cadence_renderer_beat_at((CadenceRenderer *)r, seconds);
}

void cadence_agent_render(uintptr_t r, float *dst, size_t samples) {
    cadence_renderer_render((CadenceRenderer *)r, dst, samples / 2);
}

float cadence_agent_last(uintptr_t r, float *tracks, size_t samples, float *duck, size_t count) {
    return cadence_renderer_last((CadenceRenderer *)r, tracks, duck, samples / 2 < count ? samples / 2 : count);
}
