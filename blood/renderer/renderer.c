#define _POSIX_C_SOURCE 200809L
#include "state.h"
#include <time.h>
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define ROOT(name) (const uint8_t *)((name) ? (name) : ""), ((name) ? strlen(name) : 0)

extern uintptr_t cadence_audio_reader_new(size_t count, size_t width);
extern void cadence_audio_reader_free(uintptr_t reader);
extern int cadence_audio_reader_prime(uintptr_t reader);
extern int cadence_audio_reader_match(uintptr_t first, uintptr_t second);

int cadence_media_load_pcm(const char *media_dir, const char *cache_dir, const uint8_t *disk_json,
                           size_t disk_len, uint32_t sr, float *stereo, size_t frames) {
    if (!stereo || !disk_json || !disk_len || disk_len > 65536 || frames > 536870906) return 0;
    return cadence_audio_disk(disk_json, disk_len, ROOT(media_dir), ROOT(cache_dir), sr, stereo, frames * 2);
}

#define SCORE(r) \
    (r)->tracks, (r)->layout.tracks, (r)->notes, (r)->layout.notes, (r)->tempi, (r)->layout.tempos, \
    (r)->meters, (r)->layout.meters, (r)->gestures, (r)->layout.gestures, \
    (r)->regions, (r)->layout.regions, (r)->takes, (r)->layout.takes, (r)->picks, (r)->layout.picks, \
    (r)->wires, (r)->layout.wires

static int same_grid(const cadence_sound_GridProgram *a, const cadence_sound_GridProgram *b) {
    return a->count == b->count && a->left == b->left && a->right == b->right &&
           a->meter == b->meter && a->gestures == b->gestures && a->fx == b->fx &&
           !memcmp(a->ops, b->ops, a->count * sizeof(*a->ops)) &&
           !memcmp(a->salts, b->salts, a->count * sizeof(*a->salts));
}

int cadence_renderer_plan_edit(const CadenceRenderer *old, CadenceRenderer *next) {
    if (!next || !old || old == next) return 0;
    next->predecessor = NULL;
    if (old->layout.samples != next->layout.samples || old->layout.alignment != next->layout.alignment ||
        old->layout.voices != next->layout.voices || old->layout.pages != next->layout.pages ||
        old->layout.racks != next->layout.racks || old->layout.effects > 512 || next->layout.effects > 512 ||
        !cadence_audio_same_score(SCORE(old), SCORE(next)) ||
        !cadence_audio_reader_match(old->reader, next->reader) ||
        memcmp(old->pcm, next->pcm, next->layout.samples * sizeof(float))) return 0;
    for (size_t i = 0; i < next->layout.tracks; ++i) {
        if (!same_grid(&old->tracks[i].program, &next->tracks[i].program) ||
            !same_grid(&old->grid[i].program, &next->grid[i].program)) return 0;
    }
    next->predecessor = old;
    return 1;
}

extern uint32_t cadence_audio_continue(
    const cadence_sound_Session *, size_t, const cadence_sound_Track *, size_t, cadence_sound_Player *, size_t,
    const cadence_sound_MixLane *, size_t, const cadence_sound_MixState *, size_t,
    const cadence_sound_MixStrip *, size_t, const cadence_sound_MixEffect *, size_t,
    const cadence_sound_GridInsert *, size_t,
    cadence_sound_Session *, size_t, const cadence_sound_Track *, size_t, const cadence_sound_Note *, size_t,
    const cadence_sound_Tempo *, size_t, cadence_sound_MixState *, size_t,
    cadence_sound_MixStrip *, size_t, cadence_sound_MixEffect *, size_t, cadence_sound_GridInsert *, size_t, uint32_t);

int cadence_renderer_apply_edit(CadenceRenderer *old, CadenceRenderer *next) {
    if (!old || !next || old == next || old->session.offline || next->session.offline) return 0;
    unsigned plan = next->predecessor == old ? (old->layout.delay == next->layout.delay ? 1 : 2) : 0;
    next->predecessor = NULL;
    unsigned mode = cadence_audio_continue(
        &old->session, 1, old->tracks, old->layout.tracks, old->voices, old->layout.voices,
        old->lanes, old->layout.tracks, &old->mix, 1, old->strips, old->layout.tracks,
        old->effects, old->layout.effects, old->grid, old->layout.tracks,
        &next->session, 1, next->tracks, next->layout.tracks, next->notes, next->layout.notes,
        next->tempi, next->layout.tempos, &next->mix, 1, next->strips, next->layout.tracks,
        next->effects, next->layout.effects, next->grid, next->layout.tracks, plan);
    if (!mode) {
        double beat = cadence_renderer_beat(old);
        cadence_renderer_seek(next, beat);
        if (cadence_renderer_playing(old) && beat < next->session.length) cadence_renderer_play(next, 1);
        return 0;
    }
#define SWAP(field) do { \
    __typeof__(next->field) tmp = next->field; next->field = old->field; old->field = tmp; \
} while (0)
    SWAP(voices);
    SWAP(lanes);
    SWAP(slots);
    SWAP(reader);
    SWAP(pages);
    SWAP(alignment);
    if (mode == 1) SWAP(delay);
#undef SWAP
    return (int)mode;
}

extern uint32_t cadence_audio_block(
    cadence_sound_Session *, size_t, const cadence_sound_Track *, size_t,
    cadence_sound_MixLane *, size_t, const cadence_sound_Note *, size_t,
    const cadence_sound_Tempo *, size_t, const cadence_sound_Signature *, size_t,
    const cadence_sound_Point *, size_t, const cadence_sound_Gesture *, size_t,
    cadence_sound_Player *, size_t, cadence_sound_MixState *, size_t,
    cadence_sound_MixStrip *, size_t, cadence_sound_MixEffect *, size_t,
    cadence_sound_MixWire *, size_t, float *, size_t, const float *, size_t, cadence_sound_GridInsert *, size_t,
    const cadence_sound_Region *, size_t, uint64_t *, size_t, const cadence_sound_Take *, size_t,
    const cadence_sound_Pick *, size_t, const float *, size_t,
    cadence_sound_Page *, size_t, cadence_sound_PluginRack *, size_t, float *, size_t,
    float *, size_t, const uint8_t *, size_t, float *, size_t, uint32_t, uint64_t, uint8_t, double);

void cadence_renderer_free(CadenceRenderer *r) {
    if (!r) return;
    cadence_reuse_end(r);
    cadence_audio_reader_free(r->reader);
    if (r->racks) cadence_audio_plugins_free(r->racks, r->layout.racks);
    free(r->alignment);
    free(r->slots);
#define RELEASE(type, name, n) free(r->name);
    ARRAY_FIELDS(RELEASE)
#undef RELEASE
    free(r->delay);
    free(r->curves);
    free(r->pcm);
    free(r);
}

#define STORAGE(r) \
    &(r)->session, 1, (r)->tracks, (r)->layout.tracks, (r)->lanes, (r)->layout.tracks, \
    (r)->notes, (r)->layout.notes, (r)->tempi, (r)->layout.tempos, (r)->meters, (r)->layout.meters, \
    (r)->points, (r)->layout.points, (r)->gestures, (r)->layout.gestures, (r)->voices, (r)->layout.voices, \
    &(r)->mix, 1, (r)->strips, (r)->layout.tracks, (r)->effects, (r)->layout.effects, \
    (r)->wires, (r)->layout.wires, (r)->delay, (r)->layout.delay, (r)->curves, (r)->layout.curves, \
    (r)->grid, (r)->layout.tracks, \
    (r)->regions, (r)->layout.regions, (r)->slots, (r)->layout.regions, \
    (r)->takes, (r)->layout.takes, (r)->picks, (r)->layout.picks, \
    (r)->pcm, (r)->layout.samples, (r)->pages, (r)->layout.pages, \
    (r)->racks, (r)->layout.racks, (r)->alignment, (r)->layout.alignment

#define REEL(r) \
    (r)->reel, (r)->reel ? (r)->layout.tracks * 2 * (r)->layout.reel : 0, \
    (r)->duty, (r)->reel ? (r)->layout.tracks : 0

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

CadenceRenderer *cadence_renderer_new_with_missing(const uint8_t *json, size_t len, const char *media_dir,
                                                   const char *cache_dir, const uint8_t *missing, size_t missing_len,
                                                   uint32_t sr, int offline, char *error, size_t cap) {
    if (error && cap) error[0] = 0;
    const char *reason = "Invalid Cadence project or sample rate";
    CadenceRenderer *r = NULL;
    if (!json || !len || len > 256u * 1024 * 1024 || sr < 8000 || sr > 192000) goto failed;
    if (!missing || !missing_len || missing_len > 2u * 1024 * 1024) goto failed;
    r = calloc(1, sizeof(*r));
    if (!r || !cadence_audio_layout(json, len, &r->layout, 1, sr, missing, missing_len, offline != 0)) goto failed;
    size_t remaining = 1024u * 1024 * 1024;
    reason = "Insufficient memory for renderer";
#define ALLOCATE(type, name, n) \
    r->name = storage(&remaining, r->layout.n, sizeof(*r->name)); \
    if (!r->name) goto failed;
    ARRAY_FIELDS(ALLOCATE)
    ALLOCATE(float, alignment, alignment)
    ALLOCATE(uint64_t, slots, regions)
    ALLOCATE(float, delay, delay)
    ALLOCATE(float, curves, curves)
    ALLOCATE(float, pcm, samples)
#undef ALLOCATE
    if (r->layout.pages) {
        if (r->layout.page_bytes > remaining / r->layout.pages) goto failed;
        remaining -= r->layout.pages * r->layout.page_bytes;
        r->reader = cadence_audio_reader_new(r->layout.pages, r->layout.page_bytes);
        if (!r->reader) goto failed;
    }
    cadence_sound_MediaSource *sources = storage(&remaining, r->layout.sources, sizeof(*sources));
    if (!sources) goto failed;
    reason = "Could not prepare project, mixer or instruments";
    uint32_t result = cadence_audio_prepare(json, len, sr, offline != 0, STORAGE(r),
                                            r->reader, sources, r->layout.sources, ROOT(media_dir), ROOT(cache_dir),
                                            missing, missing_len);
    free(sources);
    if (result == 1 && r->reader && !cadence_audio_reader_prime(r->reader)) result = 3;
    if (result == 1) {
        if (offline && !r->layout.racks && !r->layout.alignment && !r->layout.disk && !r->reader &&
            missing_len == 2 && !memcmp(missing, "[]", 2) && r->session.frames > 10 * sr && len <= 16u * 1024 * 1024)
            r->reusable = 1;
        return r;
    }
    if (result == 2) reason = "Invalid Grid patch, cable or effect path";
    if (result == 3) reason = "Missing or invalid source audio, region or take";
    if (result == 4) reason = "Active plug-in is unavailable, unapproved, changed or failed isolation";
failed:
    if (error && cap) snprintf(error, cap, "%s", reason);
    cadence_renderer_free(r);
    return NULL;
}

CadenceRenderer *cadence_renderer_new_with_cache(const uint8_t *json, size_t len, const char *media_dir,
                                                 const char *cache_dir, uint32_t sr,
                                                 int offline, char *error, size_t cap) {
    return cadence_renderer_new_with_missing(json, len, media_dir, cache_dir, (const uint8_t *)"[]", 2,
                                              sr, offline, error, cap);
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
double cadence_renderer_beat(const CadenceRenderer *r) { return r->session.audible_beat; }
int cadence_renderer_playing(const CadenceRenderer *r) { return r->session.playing || r->session.draining; }
double cadence_renderer_seconds_at(const CadenceRenderer *r, double beat) {
    return cadence_audio_seconds(r->tempi, r->layout.tempos, beat);
}
double cadence_renderer_beat_at(const CadenceRenderer *r, double seconds) {
    return cadence_audio_beat(r->tempi, r->layout.tempos, seconds);
}

static void command(CadenceRenderer *r, uint32_t cmd, uint64_t id, uint8_t key, double value) {
    float unused = 0;
    cadence_audio_block(STORAGE(r), REEL(r), &unused, 0, cmd, id, key, value);
}

uint64_t cadence_renderer_begin_pass(CadenceRenderer *r, uint64_t start_frame) {
    if (!r->reusable || r->session.isolated || r->session.playing || r->session.tick || r->session.beat != 0) {
        cadence_renderer_play(r, 1);
        return 0;
    }
    return cadence_reuse_begin(r, start_frame);
}

void cadence_renderer_seek(CadenceRenderer *r, double beat) { command(r, 1, 0, 0, beat); }
void cadence_renderer_play(CadenceRenderer *r, int playing) { command(r, playing ? 2 : 3, 0, 0, 0); }
void cadence_renderer_panic(CadenceRenderer *r) { command(r, 4, 0, 0, 0); }
void cadence_renderer_note(CadenceRenderer *r, uint64_t track, uint8_t key, float velocity) {
    command(r, 5, track, key, velocity);
}
extern void cadence_audio_expression(const cadence_sound_Track *, size_t, cadence_sound_MixLane *, size_t,
                                     cadence_sound_Player *, size_t, uint64_t, int32_t, uint8_t, uint8_t, uint8_t, uint8_t);
void cadence_renderer_expression(CadenceRenderer *r, uint64_t track, int32_t bend,
                                 uint8_t modulation, uint8_t expression, uint8_t brightness, uint8_t pressure) {
    cadence_audio_expression(r->tracks, r->layout.tracks, r->lanes, r->layout.tracks, r->voices, r->session.active,
                             track, bend, modulation, expression, brightness, pressure);
}
int cadence_renderer_media_status(const CadenceRenderer *r) {
    return r->session.stream.failed ? -1 : r->session.stream.hold ? 0 : 1;
}
int cadence_renderer_failed(const CadenceRenderer *r) { return r->session.stream.failed != 0 || r->session.plugins.failed != 0; }
int cadence_renderer_isolate(CadenceRenderer *r, uint64_t track_id) {
    return r && cadence_audio_isolate(&r->session, 1, r->tracks, r->layout.tracks, track_id);
}
uint64_t cadence_renderer_media_holds(const CadenceRenderer *r) { return r->session.stream.misses; }
static int await_media(CadenceRenderer *r, size_t done, unsigned *idle) {
    if (done) *idle = 0;
    if (++*idle > 20000) { r->session.stream.failed = 1; return 0; }
    nanosleep(&(struct timespec){ .tv_nsec = 250000 }, NULL);
    return 1;
}
int cadence_renderer_comp(CadenceRenderer *r, uint64_t clip, uint64_t offset_frames, float *stereo, size_t frames) {
    if (!r || !r->session.offline || r->session.playing || r->session.tick || !stereo || !frames ||
        frames > SIZE_MAX / (2 * sizeof(float)) || cadence_renderer_failed(r)) return 0;
    unsigned idle = 0;
    for (;;) {
        size_t done = cadence_audio_comp(&r->session, 1, r->regions, r->layout.regions, r->pcm, r->layout.samples,
                                         r->pages, r->layout.pages, r->takes, r->layout.takes, r->picks, r->layout.picks,
                                         clip, offset_frames, stereo, frames * 2);
        if (cadence_renderer_failed(r)) return 0;
        if (done == frames) return 1;
        if (cadence_renderer_media_status(r) != 0 || !await_media(r, done, &idle)) return 0;
        offset_frames += done;
        stereo += done * 2;
        frames -= done;
    }
}
void cadence_renderer_render(CadenceRenderer *r, float *stereo, size_t frames) {
    if (!frames || frames > SIZE_MAX / (2 * sizeof(float))) return;
    while (r->pass && frames) {
        size_t n = cadence_reuse_room(r);
        if (n > frames) n = frames;
        cadence_reuse_enter(r);
        if (!r->pass) break;
        cadence_audio_block(STORAGE(r), REEL(r), stereo, n * 2, 0, 0, 0, 0);
        cadence_reuse_leave(r);
        stereo += n * 2;
        frames -= n;
    }
    if (!frames) return;
    unsigned idle = 0;
    for (;;) {
        cadence_audio_block(STORAGE(r), REEL(r), stereo, frames * 2, 0, 0, 0, 0);
        if (!r->session.offline || cadence_renderer_media_status(r) != 0) return;
        size_t done = r->session.stream.rendered;
        if (!await_media(r, done, &idle)) return;
        frames -= done;
        stereo += done * 2;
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
size_t cadence_renderer_reductions(CadenceRenderer *r, float *out, size_t count) {
    if (!r || !r->session.offline || r->session.isolated) return 0;
    const size_t slots = r->layout.effects;
    for (size_t i = 0; i < slots; i++) {
        if (out && i < count) out[i] = r->mix.capture ? r->effects[i].tap_gain : -1.0f;
        r->effects[i].tap_gain = -1.0f;
    }
    if (slots) r->mix.capture = 1;
    return slots;
}
void cadence_renderer_returns(const CadenceRenderer *r, float stereo[4]) {
    memcpy(stereo, r->mix.returns, 4 * sizeof(float));
}
