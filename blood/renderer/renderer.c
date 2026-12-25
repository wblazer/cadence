#define _POSIX_C_SOURCE 200809L
#include "renderer.h"
#include <time.h>
#include "engine.h"
#include <math.h>
#include <pthread.h>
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

#define ARRAY_FIELDS(X) \
    X(PluginRack, racks, racks) \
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
    X(Region, regions, regions) \
    X(Take, takes, takes) \
    X(Pick, picks, picks) \
    X(Page, pages, pages) \
    X(GridInsert, grid, tracks)

struct CadenceRenderer {
    const CadenceRenderer *predecessor;
    uint64_t project, position, next, target, interval;
    cadence_sound_Layout layout;
    cadence_sound_Session session;
    cadence_sound_MixState mix;
    float *alignment;
    float *delay;
    float *curves;
    float *pcm;
    uintptr_t reader;
    uint64_t *slots;
#define FIELD(type, name, n) cadence_sound_##type *name;
    ARRAY_FIELDS(FIELD)
#undef FIELD
};

typedef struct {
    uint64_t frame;
    size_t bytes;
    cadence_sound_Session session;
    cadence_sound_MixState mix;
    uint8_t data[];
} Checkpoint;

enum { CACHE_BYTES = 192 * 1024 * 1024, CACHE_SLOTS = 64 };
static struct {
    pthread_mutex_t lock;
    uint8_t *json;
    size_t len, used, count;
    uint32_t rate;
    uint64_t project;
    Checkpoint *points[CACHE_SLOTS];
} cache = { .lock = PTHREAD_MUTEX_INITIALIZER };

static void evict(size_t i) {
    cache.used -= cache.points[i]->bytes;
    free(cache.points[i]);
    --cache.count;
    memmove(cache.points + i, cache.points + i + 1, (cache.count - i) * sizeof *cache.points);
}

static uint64_t identify(const uint8_t *json, size_t len, uint32_t rate) {
    if (len > 16 * 1024 * 1024) return 0;
    pthread_mutex_lock(&cache.lock);
    if (rate != cache.rate || len != cache.len || memcmp(json, cache.json, len)) {
        while (cache.count) evict(cache.count - 1);
        free(cache.json);
        cache.json = malloc(len);
        cache.len = cache.json ? len : 0;
        if (cache.json) memcpy(cache.json, json, len);
        cache.rate = rate;
        ++cache.project;
    }
    uint64_t project = cache.json ? cache.project : 0;
    pthread_mutex_unlock(&cache.lock);
    return project;
}

#define PASS_STATE(X) \
    X(lanes, r->layout.tracks) \
    X(voices, r->session.active) \
    X(strips, r->layout.tracks) \
    X(effects, r->layout.effects) \
    X(wires, r->layout.wires) \
    X(grid, r->layout.tracks) \
    X(delay, r->layout.delay) \
    X(slots, r->layout.regions)

static size_t state_size(const CadenceRenderer *r) {
#define SIZE(name, n) + sizeof(*r->name) * (n)
    return sizeof(Checkpoint) PASS_STATE(SIZE);
#undef SIZE
}

static void remember(CadenceRenderer *r) {
    if (!r->session.playing || (r->session.stop && r->session.tick >= r->session.stop_frame)) return;
    size_t bytes = state_size(r);
    if (bytes > CACHE_BYTES / 2) return;
    pthread_mutex_lock(&cache.lock);
    if (cache.project != r->project) {
        r->interval = 0;
        goto done;
    }
    for (size_t i = 0; i < cache.count; ++i)
        if (cache.points[i]->frame == r->position) goto done;
    while (cache.count == CACHE_SLOTS || cache.used + bytes > CACHE_BYTES) evict(0);
    Checkpoint *p = malloc(bytes);
    if (!p) goto done;
    p->frame = r->position;
    p->bytes = bytes;
    p->session = r->session;
    p->mix = r->mix;
    uint8_t *dst = p->data;
#define SAVE(name, n) memcpy(dst, r->name, sizeof(*r->name) * (n)); dst += sizeof(*r->name) * (n);
    PASS_STATE(SAVE)
#undef SAVE
    cache.points[cache.count++] = p;
    cache.used += bytes;
done:
    pthread_mutex_unlock(&cache.lock);
}

uint64_t cadence_renderer_begin_pass(CadenceRenderer *r, uint64_t start_frame) {
    cadence_renderer_play(r, 1);
    if (!r->project || r->session.isolated || r->session.tick || r->session.beat != 0) return 0;
    r->mix.capture = 1;
    pthread_mutex_lock(&cache.lock);
    if (r->project == cache.project) {
        const Checkpoint *best = NULL;
        for (size_t i = 0; i < cache.count; ++i) {
            Checkpoint *p = cache.points[i];
            if (p->frame > start_frame || (best && p->frame <= best->frame)) continue;
            if (r->session.stop && p->session.tick >= r->session.stop_frame) continue;
            best = p;
        }
        if (best) {
            cadence_sound_Session plan = r->session;
            r->session = best->session;
            r->session.stop = plan.stop;
            r->session.stop_frame = plan.stop_frame;
            r->session.frames = plan.frames;
            r->mix = best->mix;
            const uint8_t *src = best->data;
#define LOAD(name, n) memcpy(r->name, src, sizeof(*r->name) * (n)); src += sizeof(*r->name) * (n);
            PASS_STATE(LOAD)
#undef LOAD
            r->position = best->frame;
        }
        size_t slots = CACHE_BYTES / state_size(r);
        uint64_t spacing = r->session.frames / (slots > 3 ? slots - 2 : 1);
        uint64_t minimum = 10 * (uint64_t)r->session.sr;
        r->interval = spacing > minimum ? spacing : minimum;
        r->next = (r->position / r->interval + 1) * r->interval;
        r->target = start_frame;
    }
    pthread_mutex_unlock(&cache.lock);
    return r->position;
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
    float *, size_t, uint32_t, uint64_t, uint8_t, double);

void cadence_renderer_free(CadenceRenderer *r) {
    if (!r) return;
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
            missing_len == 2 && !memcmp(missing, "[]", 2) && r->session.frames > 10 * sr)
            r->project = identify(json, len, sr);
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
    cadence_audio_block(STORAGE(r), &unused, 0, cmd, id, key, value);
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
    unsigned idle = 0;
    for (;;) {
        cadence_audio_block(STORAGE(r), stereo, frames * 2, 0, 0, 0, 0);
        if (r->interval) {
            r->position += frames;
            if (r->position >= r->next || r->position == r->target) {
                if (r->position >= r->next) r->next = (r->position / r->interval + 1) * r->interval;
                remember(r);
            }
        }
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
