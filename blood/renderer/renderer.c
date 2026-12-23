#include "renderer.h"
#include "engine.h"
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define ARRAY_FIELDS(X) \
    X(Track, tracks, tracks) \
    X(MixLane, lanes, tracks) \
    X(Note, notes, notes) \
    X(Tempo, tempi, tempos) \
    X(Signature, meters, meters) \
    X(Point, points, points) \
    X(Gesture, gestures, gestures) \
    X(Player, voices, voices) \
    X(MixStrip, strips, tracks) \
    X(MixEffect, effects, effects) \
    X(MixWire, wires, wires) \
    X(GridInsert, grid, tracks)

struct CadenceRenderer {
    cadence_sound_Layout layout;
    cadence_sound_Session session;
    cadence_sound_MixState mix;
    float *delay;
#define FIELD(type, name, n) cadence_sound_##type *name;
    ARRAY_FIELDS(FIELD)
#undef FIELD
};

extern uint32_t cadence_audio_block(
    cadence_sound_Session *, size_t, const cadence_sound_Track *, size_t,
    cadence_sound_MixLane *, size_t, const cadence_sound_Note *, size_t,
    const cadence_sound_Tempo *, size_t, const cadence_sound_Signature *, size_t,
    const cadence_sound_Point *, size_t, const cadence_sound_Gesture *, size_t,
    cadence_sound_Player *, size_t, cadence_sound_MixState *, size_t,
    cadence_sound_MixStrip *, size_t, cadence_sound_MixEffect *, size_t,
    cadence_sound_MixWire *, size_t, float *, size_t, cadence_sound_GridInsert *, size_t,
    float *, size_t, uint32_t, uint64_t, uint8_t, double);

void cadence_renderer_free(CadenceRenderer *r) {
    if (!r) return;
#define RELEASE(type, name, n) free(r->name);
    ARRAY_FIELDS(RELEASE)
#undef RELEASE
    free(r->delay);
    free(r);
}

#define STORAGE(r) \
    &(r)->session, 1, (r)->tracks, (r)->layout.tracks, (r)->lanes, (r)->layout.tracks, \
    (r)->notes, (r)->layout.notes, (r)->tempi, (r)->layout.tempos, (r)->meters, (r)->layout.meters, \
    (r)->points, (r)->layout.points, (r)->gestures, (r)->layout.gestures, (r)->voices, (r)->layout.voices, \
    &(r)->mix, 1, (r)->strips, (r)->layout.tracks, (r)->effects, (r)->layout.effects, \
    (r)->wires, (r)->layout.wires, (r)->delay, (r)->layout.delay, (r)->grid, (r)->layout.tracks

static void *storage(size_t *budget, size_t n, size_t width) {
    if (!n) n = 1;
    if (n > *budget / width) return NULL;
    *budget -= n * width;
    void *p = calloc(n, width);
    if (p) {
        volatile uint8_t *buf = p;
        for (size_t off = 0; off < n * width; off += 4096) buf[off] = 0;
    }
    return p;
}

CadenceRenderer *cadence_renderer_new_with_cache(const uint8_t *json, size_t len, const char *media_dir,
                                                 const char *cache_dir, uint32_t sr,
                                                 int offline, char *error, size_t cap) {
    (void)media_dir;
    (void)cache_dir;
    if (error && cap) error[0] = 0;
    const char *reason = "Invalid Cadence project or sample rate";
    CadenceRenderer *r = NULL;
    if (!json || !len || len > 256u * 1024 * 1024 || sr < 8000 || sr > 192000) goto failed;
    r = calloc(1, sizeof(*r));
    if (!r || !cadence_audio_layout(json, len, &r->layout, 1, sr)) goto failed;
    if (r->layout.regions) {
        reason = "Audio regions unavailable";
        goto failed;
    }
    size_t remaining = 1024u * 1024 * 1024;
    reason = "Insufficient memory for renderer";
#define ALLOCATE(type, name, n) \
    r->name = storage(&remaining, r->layout.n, sizeof(*r->name)); \
    if (!r->name) goto failed;
    ARRAY_FIELDS(ALLOCATE)
    ALLOCATE(float, delay, delay)
#undef ALLOCATE
    reason = "Could not prepare project, mixer or instruments";
    uint32_t result = cadence_audio_prepare(json, len, sr, offline != 0, STORAGE(r));
    if (result == 1) return r;
    if (result == 2) reason = "This renderer does not yet support Grid programs";
    if (result == 3) reason = "Source audio unavailable";
    if (result == 4) reason = "Live plug-in processing is unavailable";
failed:
    if (error && cap) snprintf(error, cap, "%s", reason);
    cadence_renderer_free(r);
    return NULL;
}

CadenceRenderer *cadence_renderer_new(const uint8_t *json, size_t len, const char *dir,
                                      uint32_t sr, int offline, char *error, size_t cap) {
    return cadence_renderer_new_with_cache(json, len, dir, NULL, sr, offline, error, cap);
}

uint64_t cadence_renderer_frames(const CadenceRenderer *r) { return r->session.frames; }
uint64_t cadence_renderer_release_at(CadenceRenderer *r, double end_beat) {
    return cadence_audio_release(&r->session, 1, r->tempi, r->layout.tempos, end_beat);
}
size_t cadence_renderer_tracks(const CadenceRenderer *r) { return r->layout.tracks; }
double cadence_renderer_beat(const CadenceRenderer *r) { return r->session.beat; }
int cadence_renderer_playing(const CadenceRenderer *r) { return r->session.playing; }
double cadence_renderer_seconds_at(const CadenceRenderer *r, double beat) {
    return cadence_audio_seconds(r->tempi, r->layout.tempos, beat);
}
double cadence_renderer_beat_at(const CadenceRenderer *r, double seconds) {
    return cadence_audio_beat(r->tempi, r->layout.tempos, seconds);
}

static void command(CadenceRenderer *r, uint32_t cmd, uint64_t id, uint8_t key, double value) {
    float unused = 0;
    cadence_audio_block(STORAGE(r), &unused, 0, cmd, id, key, value);
}

void cadence_renderer_seek(CadenceRenderer *r, double beat) { command(r, 1, 0, 0, beat); }
void cadence_renderer_play(CadenceRenderer *r, int playing) { command(r, playing ? 2 : 3, 0, 0, 0); }
void cadence_renderer_panic(CadenceRenderer *r) { command(r, 4, 0, 0, 0); }
void cadence_renderer_note(CadenceRenderer *r, uint64_t track, uint8_t key, float velocity) {
    command(r, 5, track, key, velocity);
}
void cadence_renderer_render(CadenceRenderer *r, float *stereo, size_t frames) {
    if (frames && frames <= SIZE_MAX / (2 * sizeof(float))) {
        cadence_audio_block(STORAGE(r), stereo, frames * 2, 0, 0, 0, 0);
    }
}
void cadence_renderer_meters(const CadenceRenderer *r, float master[2], float *tracks, size_t count) {
    if (master) memcpy(master, r->session.meter, 2 * sizeof(float));
    for (size_t i = 0; tracks && i < count && i < r->layout.tracks; i++)
        memcpy(tracks + i * 2, r->lanes[i].meter, 2 * sizeof(float));
}
float cadence_renderer_last(const CadenceRenderer *r, float *tracks, float *duck, size_t count) {
    for (size_t i = 0; i < count && i < r->layout.tracks; i++) {
        if (tracks) memcpy(tracks + i * 2, r->lanes[i].last, 2 * sizeof(float));
        if (duck) duck[i] = r->strips[i].duck_gain;
    }
    return r->mix.guard_input;
}
