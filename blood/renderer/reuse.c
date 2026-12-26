/* Exact reuse between offline passes.
 *
 * The studio keeps one basis: the prepared data of the last song an excerpt was rendered from.
 * A new pass compares its own prepared data with the basis, strip by strip, and finds the first
 * tick at which each strip and the master could sound different. State and audio saved before
 * that tick is still what a cold pass would compute. Everything later is dropped.
 *
 * Saved per strip: its pre-fader output in REEL-tick blocks, and at some ticks (marks) the state
 * needed to carry on playing it. Saved per mark for the mix: faders, returns, master and clock.
 * A pass starts from the latest usable mark. Strips whose sound is known from there on are
 * replayed from the reel, and all of them are playing again before the first frame asked for.
 *
 * Whatever cannot be shown to match is rendered from zero. Voices share one pool, so replay is
 * only sound while no pass could run out of voices; `tally` proves that block by block. */
#define _GNU_SOURCE
#include "state.h"
#include <malloc.h>
#include <pthread.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

typedef cadence_sound_Track Track;
typedef cadence_sound_Note Note;
typedef cadence_sound_Region Region;
typedef cadence_sound_MixEffect Effect;
typedef cadence_sound_MixStrip Strip;
typedef cadence_sound_Player Player;
typedef cadence_sound_Session Session;

enum { REEL = 4096, MARKS = 64, UNKNOWN = 0xffff };
enum { LIVE, REPLAY, IDLE };
enum { NONE, SILENT, MONO, STEREO };
static const uint64_t NEVER = UINT64_MAX;
static const uint64_t MARGIN = 256;
static const size_t STATE_LIMIT = 192u * 1024 * 1024;

typedef struct {
    uint8_t kind;
    uint16_t voices;
    float *data;
} Block;

typedef struct {
    size_t bytes, voices, regions, floats;
    uint64_t serial;
    Strip strip;
    cadence_sound_GridInsert grid;
    uint8_t data[];
} Part;

typedef struct {
    size_t bytes;
    Session session;
    cadence_sound_MixState mix;
    uint8_t data[];
} Core;

typedef struct {
    uint64_t tick, used;
    int regular;
    Core *core;
    Part **parts;
} Mark;

typedef struct {
    uint64_t id;
    Block *blocks;
    size_t count;
} Strand;

static struct {
    pthread_mutex_t lock;
    unsigned users;
    int stale;
    uint32_t rate;
    uint64_t clock;
    CadenceRenderer *basis;
    Strand *strands;
    size_t tracks;
    Mark marks[MARKS];
    size_t count, state, audio, limit;
} cache = { .lock = PTHREAD_MUTEX_INITIALIZER };

struct Pass {
    Session session;
    cadence_sound_MixState mix;
    cadence_sound_MixLane *lanes;
    Strip *strips;
    Effect *effects;
    cadence_sound_GridInsert *grid;
    uint64_t *resume;
    uint64_t *needed;
    uint16_t *tally;
    uint64_t position, interval, goal, cursor, crowded;
    size_t replayed, away;
    int entered, audio;
};

static void *copy(const void *src, size_t n) {
    void *p = malloc(n ? n : 1);
    if (p && n) memcpy(p, src, n);
    return p;
}

static size_t max(size_t a, size_t b) { return a > b ? a : b; }
static uint64_t min(uint64_t a, uint64_t b) { return a < b ? a : b; }

/* Budget */

static size_t audio_limit(void) {
    if (!cache.limit) {
        size_t ram = (size_t)max(sysconf(_SC_PHYS_PAGES), 0) * (size_t)max(sysconf(_SC_PAGESIZE), 0);
        cache.limit = min(max(ram / 8, STATE_LIMIT), (size_t)2 << 30);
    }
    return cache.limit;
}

static void drop_block(Block *b) {
    if (b->data) cache.audio -= (b->kind == MONO ? 1 : 2) * REEL * sizeof(float);
    free(b->data);
    *b = (Block){ .voices = UNKNOWN };
}

static void drop_part(Mark *m, size_t i) {
    if (!m->parts[i]) return;
    cache.state -= m->parts[i]->bytes;
    free(m->parts[i]);
    m->parts[i] = NULL;
}

static void drop_core(Mark *m) {
    if (!m->core) return;
    cache.state -= m->core->bytes;
    free(m->core);
    m->core = NULL;
}

static void drop_mark(size_t k) {
    Mark *m = cache.marks + k;
    drop_core(m);
    for (size_t i = 0; i < cache.tracks; ++i) drop_part(m, i);
    free(m->parts);
    memmove(m, m + 1, (--cache.count - k) * sizeof *m);
}

static void drop_strand(Strand *s) {
    for (size_t k = 0; k < s->count; ++k) drop_block(s->blocks + k);
    free(s->blocks);
}

#define BASIS(X) X(tracks, tracks) X(notes, notes) X(tempi, tempos) X(meters, meters) X(points, points) \
    X(gestures, gestures) X(strips, tracks) X(effects, effects) X(wires, wires) X(regions, regions) \
    X(takes, takes) X(picks, picks) X(grid, tracks) X(curves, curves) X(pcm, samples)

static void free_basis(CadenceRenderer *b) {
    if (!b) return;
#define FREE(name, n) free(b->name);
    BASIS(FREE)
#undef FREE
    free(b);
}

static CadenceRenderer *save_basis(const CadenceRenderer *r) {
    CadenceRenderer *b = calloc(1, sizeof *b);
    if (!b) return NULL;
    b->layout = r->layout;
    b->session = r->session;
    b->mix = r->mix;
    int ok = 1;
#define COPY(name, n) b->name = copy(r->name, r->layout.n * sizeof *r->name); ok &= b->name != NULL;
    BASIS(COPY)
#undef COPY
    if (ok) return b;
    free_basis(b);
    return NULL;
}

static void clear(void) {
    while (cache.count) drop_mark(cache.count - 1);
    for (size_t i = 0; i < cache.tracks; ++i) drop_strand(cache.strands + i);
    free(cache.strands);
    free_basis(cache.basis);
    cache.strands = NULL;
    cache.basis = NULL;
    cache.tracks = 0;
    cache.stale = 0;
    malloc_trim(0);
}

void cadence_renderer_forget(void) {
    pthread_mutex_lock(&cache.lock);
    if (cache.users) cache.stale = 1;
    else clear();
    pthread_mutex_unlock(&cache.lock);
}

void cadence_renderer_reuse_limit(size_t bytes) {
    pthread_mutex_lock(&cache.lock);
    cache.limit = bytes;
    pthread_mutex_unlock(&cache.lock);
}

/* Comparison. Every function returns the first tick that can differ, or NEVER. */

typedef struct {
    const CadenceRenderer *a, *b;
    size_t *before;
} Pair;

static int same(const void *a, const void *b, size_t n) { return !memcmp(a, b, n); }
#define SAME(x, y) same(&(x), &(y), sizeof(x))

static uint64_t at_seconds(const CadenceRenderer *r, double seconds) {
    double tick = seconds * r->session.sr;
    return tick > MARGIN ? (uint64_t)tick - MARGIN : 0;
}

static uint64_t at_beat(const Pair *p, double beat) {
    return min(at_seconds(p->a, cadence_renderer_seconds_at(p->a, beat)),
               at_seconds(p->b, cadence_renderer_seconds_at(p->b, beat)));
}

static uint64_t point_diff(const Pair *p, const cadence_sound_Curve *x, const cadence_sound_Curve *y) {
    if (!x->count || !y->count) return x->count == y->count && SAME(x->base, y->base) ? NEVER : 0;
    const cadence_sound_Point *a = p->a->points + x->first, *b = p->b->points + y->first;
    size_t n = min(x->count, y->count), k = 0;
    while (k < n && SAME(a[k].beat, b[k].beat) && SAME(a[k].value, b[k].value)) ++k;
    if (k == n && x->count == y->count) return NEVER;
    return k ? at_beat(p, a[k - 1].beat) : 0;
}

static double curve_beat(const float *curve) {
    uint32_t words[2];
    double beat;
    memcpy(words, curve, sizeof words);
    uint64_t bits = (uint64_t)words[1] << 32 | words[0];
    memcpy(&beat, &bits, sizeof beat);
    return beat;
}

static uint64_t curve_diff(const Pair *p, const cadence_sound_MixCurve *x, const cadence_sound_MixCurve *y) {
    if (!x->count || !y->count) return x->count == y->count ? NEVER : 0;
    const float *a = p->a->curves + x->base, *b = p->b->curves + y->base;
    size_t n = min(x->count, y->count), k = 0;
    while (k < n && same(a + 3 * k, b + 3 * k, 3 * sizeof *a)) ++k;
    if (k == n && x->count == y->count) return NEVER;
    return k ? at_beat(p, curve_beat(a + 3 * (k - 1))) : 0;
}

static void shift(Effect *e, uint64_t from, uint64_t to) {
    for (size_t i = 0; i < 12; ++i) e->lines[i].base += to - from;
    for (size_t i = 0; i < 8; ++i)
        if (e->fx.scatter[i].size) e->fx.scatter[i].base += to - from;
}

static uint64_t base_of(const CadenceRenderer *r, size_t effect) {
    return effect < r->layout.effects ? r->effects[effect].lines[0].base : 0;
}

static uint64_t rack_diff(const Pair *p, size_t ab, size_t ae, size_t bb, size_t be) {
    if (ae - ab != be - bb) return 0;
    uint64_t first = NEVER;
    for (size_t i = 0; i < ae - ab && first; ++i) {
        const Effect *x = p->a->effects + ab + i, *y = p->b->effects + bb + i;
        first = min(first, min(curve_diff(p, &x->curve, &y->curve), curve_diff(p, &x->motion, &y->motion)));
        Effect u = *x, v = *y;
        shift(&u, base_of(p->a, ab), 0);
        shift(&v, base_of(p->b, bb), 0);
        u.curve = v.curve = u.motion = v.motion = (cadence_sound_MixCurve){0};
        if (!SAME(u, v)) return 0;
    }
    return first;
}

static int same_audio(const Pair *p, const cadence_sound_MediaSource *x, const cadence_sound_MediaSource *y) {
    if (!x->frames && !y->frames) return 1;
    if (x->frames != y->frames || !SAME(x->rate, y->rate) || x->missing || y->missing || x->file || y->file) return 0;
    if ((x->start + x->frames) * 2 > p->a->layout.samples || (y->start + y->frames) * 2 > p->b->layout.samples) return 0;
    return same(p->a->pcm + x->start * 2, p->b->pcm + y->start * 2, x->frames * 2 * sizeof(float));
}

static uint64_t voice_diff(const Pair *p, const Track *x, const Track *y) {
    uint64_t first = NEVER;
    for (size_t k = 2; k <= 6; ++k) first = min(first, point_diff(p, x->curves + k, y->curves + k));
    if (!same_audio(p, &x->sample, &y->sample)) return 0;
    Track u = *x, v = *y;
    memset(u.curves, 0, sizeof u.curves);
    memset(v.curves, 0, sizeof v.curves);
    u.trim = v.trim = 0;
    u.sample.start = v.sample.start = u.sample.id = v.sample.id = 0;
    return SAME(u, v) ? first : 0;
}

static uint64_t fader_diff(const Pair *p, const Track *x, const Track *y, const Strip *s, const Strip *t) {
    if (!SAME(x->trim, y->trim) || s->main != t->main || s->shared != t->shared || s->heard != t->heard) return 0;
    static const uint8_t lanes[] = { 0, 1, 7, 8 };
    uint64_t first = NEVER;
    for (size_t k = 0; k < 4; ++k) first = min(first, point_diff(p, x->curves + lanes[k], y->curves + lanes[k]));
    return first;
}

static uint64_t strip_diff(const Pair *p, size_t i, size_t j) {
    const Strip *x = p->a->strips + i, *y = p->b->strips + j;
    if (x->local != y->local || x->enabled != y->enabled || !SAME(x->threshold, y->threshold) ||
        !SAME(x->exponent, y->exponent) || !SAME(x->floor, y->floor) || !SAME(x->attack, y->attack) ||
        !SAME(x->release, y->release)) return 0;
    const cadence_sound_GridInsert *g = p->a->grid + i, *h = p->b->grid + j;
    if (!SAME(g->program, h->program) || !SAME(g->target, h->target)) return 0;
    return min(voice_diff(p, p->a->tracks + i, p->b->tracks + j), rack_diff(p, x->begin, x->end, y->begin, y->end));
}

static int same_gestures(const Pair *p, const Note *x, const Note *y) {
    if (x->gestures != y->gestures) return 0;
    for (size_t k = 0; k < x->gestures; ++k) {
        const cadence_sound_Gesture *a = p->a->gestures + x->first + k, *b = p->b->gestures + y->first + k;
        if (!SAME(a->beat, b->beat) || a->bend != b->bend || a->wheel != b->wheel || a->expression != b->expression ||
            a->brightness != b->brightness || a->pressure != b->pressure) return 0;
    }
    return 1;
}

static int same_note(const Note *x, const Note *y) {
    return x->id == y->id && SAME(x->start, y->start) && SAME(x->off, y->off) && SAME(x->clip, y->clip) &&
           x->key == y->key && SAME(x->velocity, y->velocity) && x->seed == y->seed;
}

static void note_diff(const Pair *p, uint64_t *first) {
    const CadenceRenderer *a = p->a, *b = p->b;
    size_t n = a->session.events, m = b->session.events, tracks = b->layout.tracks;
    size_t *seen = calloc(tracks, sizeof *seen), *next = malloc((n + 1) * sizeof *next);
    size_t *head = malloc(tracks * sizeof *head), *last = malloc(tracks * sizeof *last);
    if (!seen || !next || !head || !last) {
        for (size_t j = 0; j < tracks; ++j) first[j] = 0;
        goto done;
    }
    for (size_t j = 0; j < tracks; ++j) head[j] = last[j] = n;
    for (size_t k = 0; k < n; ++k) {
        next[k] = n;
        for (size_t j = 0; j < tracks; ++j) if (p->before[j] == a->notes[k].track) {
            if (last[j] == n) head[j] = k; else next[last[j]] = k;
            last[j] = k;
            break;
        }
    }
    for (size_t k = 0; k < m; ++k) {
        size_t j = b->notes[k].track, i = head[j];
        if (seen[j]) continue;
        if (i == n) {
            first[j] = min(first[j], at_beat(p, b->notes[k].start));
            seen[j] = 1;
        } else if (!same_note(a->notes + i, b->notes + k) || !same_gestures(p, a->notes + i, b->notes + k)) {
            double start = a->notes[i].start < b->notes[k].start ? a->notes[i].start : b->notes[k].start;
            first[j] = min(first[j], at_beat(p, start));
            seen[j] = 1;
        } else head[j] = next[i];
    }
    for (size_t j = 0; j < tracks; ++j)
        if (!seen[j] && head[j] != n) first[j] = min(first[j], at_beat(p, a->notes[head[j]].start));
done:
    free(seen);
    free(next);
    free(head);
    free(last);
}

static int same_window(const Pair *p, const cadence_sound_Window *x, const cadence_sound_Window *y) {
    cadence_sound_Window u = *x, v = *y;
    u.source = v.source = (cadence_sound_MediaSource){0};
    return SAME(u, v) && same_audio(p, &x->source, &y->source);
}

static size_t next_region(const CadenceRenderer *r, size_t track, size_t k) {
    while (k < r->layout.regions && r->regions[k].track != track) ++k;
    return k;
}

static size_t ordinal(const CadenceRenderer *r, size_t region) {
    size_t n = 0;
    for (size_t k = 0; k < region; ++k) n += r->regions[k].track == r->regions[region].track;
    return n;
}

static int same_region(const Pair *p, const Region *x, const Region *y, size_t i, size_t j) {
    if (x->id != y->id || !SAME(x->duration, y->duration) || x->clip_lo != y->clip_lo || x->clip_hi != y->clip_hi ||
        x->muted != y->muted || !SAME(x->start, y->start) || !SAME(x->end, y->end) || !SAME(x->origin, y->origin) ||
        !SAME(x->seconds, y->seconds) || x->picks != y->picks || !SAME(x->blend, y->blend) || x->tail != y->tail ||
        !x->joined != !y->joined || !same_window(p, &x->audio, &y->audio)) return 0;
    if (x->joined && ordinal(p->a, x->joined) - ordinal(p->a, i) != ordinal(p->b, y->joined) - ordinal(p->b, j)) return 0;
    for (size_t k = 0; k < x->picks; ++k) {
        const cadence_sound_Pick *a = p->a->picks + x->first + k, *b = p->b->picks + y->first + k;
        const cadence_sound_Take *s = p->a->takes + a->take, *t = p->b->takes + b->take;
        if (!SAME(a->start, b->start) || !SAME(a->end, b->end) || !SAME(s->origin, t->origin) || !SAME(s->scale, t->scale) ||
            !SAME(s->seconds, t->seconds) || !SAME(s->low, t->low) || !SAME(s->high, t->high) ||
            !same_window(p, &s->audio, &t->audio)) return 0;
    }
    return 1;
}

static uint64_t region_diff(const Pair *p, size_t i, size_t j) {
    size_t x = next_region(p->a, i, 0), y = next_region(p->b, j, 0);
    for (;; x = next_region(p->a, i, x + 1), y = next_region(p->b, j, y + 1)) {
        int more = x < p->a->layout.regions, extra = y < p->b->layout.regions;
        if (!more && !extra) return NEVER;
        if (more && extra && same_region(p, p->a->regions + x, p->b->regions + y, x, y)) continue;
        double start = more && extra && p->a->regions[x].start < p->b->regions[y].start ? p->a->regions[x].start :
                       extra ? p->b->regions[y].start : p->a->regions[x].start;
        return p->b->layout.tempos == 1 ? at_beat(p, start) : at_seconds(p->b, start);
    }
}

static uint64_t time_diff(const Pair *p) {
    const CadenceRenderer *a = p->a, *b = p->b;
    if ((a->layout.tempos == 1) != (b->layout.tempos == 1) || (a->layout.wires == 0) != (b->layout.wires == 0) ||
        !SAME(a->session.sr, b->session.sr)) return 0;
    uint64_t first = NEVER;
    size_t n = min(a->layout.tempos, b->layout.tempos), k = 0;
    while (k < n && SAME(a->tempi[k], b->tempi[k])) ++k;
    if (k < n || a->layout.tempos != b->layout.tempos) {
        if (k == 0) return 0;
        double at = k == a->layout.tempos ? b->tempi[k].beat : k == b->layout.tempos ? a->tempi[k].beat :
                    a->tempi[k].beat < b->tempi[k].beat ? a->tempi[k].beat : b->tempi[k].beat;
        first = at_beat(p, at);
    }
    n = min(a->layout.meters, b->layout.meters);
    k = 0;
    while (k < n && SAME(a->meters[k], b->meters[k])) ++k;
    if (k < n || a->layout.meters != b->layout.meters) {
        if (k == 0) return 0;
        double at = k == a->layout.meters ? b->meters[k].beat : k == b->layout.meters ? a->meters[k].beat :
                    a->meters[k].beat < b->meters[k].beat ? a->meters[k].beat : b->meters[k].beat;
        at -= a->meters[k - 1].width;
        first = min(first, at > 0 ? at_beat(p, at) : 0);
    }
    if (!SAME(a->session.length, b->session.length))
        first = min(first, at_beat(p, a->session.length < b->session.length ? a->session.length : b->session.length));
    return first;
}

/* The feeds of strip `to`, in the order the mixer adds them. */
static size_t feeds(const CadenceRenderer *r, size_t to, size_t rank, uint64_t *link) {
    for (; rank < r->layout.tracks; ++rank, *link = 0) {
        size_t i = r->strips[rank].order;
        for (uint64_t w = *link ? r->wires[*link - 1].next : r->strips[i].head; w; w = r->wires[w - 1].next)
            if (r->wires[w - 1].to == to) {
                *link = w;
                return rank;
            }
    }
    return rank;
}

static uint64_t feed_diff(const Pair *p, size_t i, size_t j, const uint64_t *pre, const uint64_t *post) {
    const CadenceRenderer *a = p->a, *b = p->b;
    uint64_t first = NEVER, x = 0, y = 0;
    size_t s = 0, t = 0;
    for (;;) {
        s = feeds(a, i, s, &x);
        t = feeds(b, j, t, &y);
        if (s == a->layout.tracks || t == b->layout.tracks) return s == a->layout.tracks && t == b->layout.tracks ? first : 0;
        const cadence_sound_MixWire *u = a->wires + x - 1, *v = b->wires + y - 1;
        size_t from = b->strips[t].order;
        if (a->strips[a->strips[s].order].id != b->strips[from].id || u->pre != v->pre || u->key != v->key ||
            u->active != v->active || !SAME(u->gain, v->gain)) return 0;
        first = min(first, v->pre ? pre[from] : post[from]);
    }
}

static size_t strip_floats(const CadenceRenderer *r, size_t i) {
    size_t n = 0;
    for (size_t j = r->strips[i].begin; j < r->strips[i].end; ++j)
        for (size_t k = 0; k < 12; ++k) n += r->effects[j].lines[k].size;
    return n;
}

typedef struct { size_t head, tail, at; } Memory;

static Memory core_memory(const CadenceRenderer *r) {
    Memory m = { .at = r->layout.delay };
    for (size_t k = 0; k < 12; ++k) m.head += r->mix.echo.lines[k].size + r->mix.space.lines[k].size;
    m.at = m.head;
    for (size_t i = 0; i < r->layout.tracks; ++i) m.at += strip_floats(r, i);
    m.tail = r->layout.delay - m.at;
    return m;
}

static uint64_t core_diff(const Pair *p, const uint64_t *post) {
    const CadenceRenderer *a = p->a, *b = p->b;
    size_t n = a->layout.tracks;
    if (n != b->layout.tracks || !SAME(a->session.master, b->session.master) || a->mix.latency != b->mix.latency ||
        a->mix.safety.extra != b->mix.safety.extra || a->mix.safety.span != b->mix.safety.span) return 0;
    if (!SAME(a->mix.echo, b->mix.echo) || !SAME(a->mix.space, b->mix.space)) return 0;
    Memory x = core_memory(a), y = core_memory(b);
    if (x.head != y.head || x.tail != y.tail) return 0;
    for (size_t i = 0; i < n; ++i)
        if (a->strips[i].id != b->strips[i].id || a->strips[i].order != b->strips[i].order) return 0;
    uint64_t first = rack_diff(p, a->mix.master_begin, a->layout.effects, b->mix.master_begin, b->layout.effects);
    for (size_t i = 0; i < n; ++i) first = min(first, post[i]);
    return first;
}

/* Fills the first differing tick per strip of `r`, then the mix in [tracks]. */
static int compare(const CadenceRenderer *old, const CadenceRenderer *r, uint64_t *first, size_t *before) {
    size_t n = r->layout.tracks;
    uint64_t *post = malloc((n + 1) * sizeof *post);
    if (!post) return 0;
    Pair p = { old, r, before };
    uint64_t all = time_diff(&p);
    for (size_t j = 0; j < n; ++j) {
        before[j] = SIZE_MAX;
        first[j] = 0;
        for (size_t i = 0; i < old->layout.tracks; ++i)
            if (old->strips[i].id == r->strips[j].id) before[j] = i;
        if (before[j] != SIZE_MAX && all) first[j] = min(all, min(strip_diff(&p, before[j], j), region_diff(&p, before[j], j)));
    }
    if (all) note_diff(&p, first);
    for (size_t k = 0; k < n; ++k) {
        size_t j = r->strips[k].order, i = before[j];
        if (i == SIZE_MAX) { post[j] = 0; continue; }
        first[j] = min(first[j], feed_diff(&p, i, j, first, post));
        post[j] = min(first[j], fader_diff(&p, old->tracks + i, r->tracks + j, old->strips + i, r->strips + j));
    }
    first[n] = all ? core_diff(&p, post) : 0;
    free(post);
    return 1;
}

static size_t blocks_of(const CadenceRenderer *r) {
    double end = cadence_renderer_seconds_at(r, r->session.length) * r->session.sr;
    return (size_t)(end + r->mix.latency) / REEL + 2;
}

/* Makes `r` the basis, keeping only what it shares with the previous one. */
static int adopt(const CadenceRenderer *r) {
    size_t n = r->layout.tracks;
    uint32_t rate = (uint32_t)r->session.sr;
    if (cache.basis && cache.rate != rate) clear();
    uint64_t *first = calloc(n + 1, sizeof *first);
    size_t *before = malloc((n + 1) * sizeof *before);
    CadenceRenderer *basis = save_basis(r);
    Strand *strands = calloc(n + 1, sizeof *strands);
    Part **parts[MARKS] = {0};
    int ok = first && before && basis && strands;
    for (size_t k = 0; ok && k < cache.count; ++k) ok = (parts[k] = calloc(n + 1, sizeof **parts)) != NULL;
    for (size_t j = 0; ok && j < n; ++j) {
        before[j] = SIZE_MAX;
        strands[j].id = r->strips[j].id;
        strands[j].count = blocks_of(r);
        ok = (strands[j].blocks = malloc(strands[j].count * sizeof(Block))) != NULL;
        for (size_t k = 0; ok && k < strands[j].count; ++k) strands[j].blocks[k] = (Block){ .voices = UNKNOWN };
    }
    if (ok && cache.basis) ok = compare(cache.basis, r, first, before);
    if (!ok) {
        for (size_t j = 0; strands && j < n; ++j) free(strands[j].blocks);
        for (size_t k = 0; k < MARKS; ++k) free(parts[k]);
        free(first);
        free(before);
        free(strands);
        free_basis(basis);
        return 0;
    }
    for (size_t j = 0; j < n; ++j) {
        if (before[j] == SIZE_MAX) continue;
        Strand *old = cache.strands + before[j];
        for (size_t k = 0; k < old->count && k < strands[j].count && (k + 1) * (uint64_t)REEL <= first[j]; ++k) {
            strands[j].blocks[k] = old->blocks[k];
            old->blocks[k] = (Block){ .voices = UNKNOWN };
        }
    }
    for (size_t k = cache.count; k-- > 0;) {
        Mark *m = cache.marks + k;
        int kept = 0;
        for (size_t j = 0; j < n; ++j) {
            if (before[j] == SIZE_MAX || m->tick > first[j]) continue;
            parts[k][j] = m->parts[before[j]];
            m->parts[before[j]] = NULL;
            kept |= parts[k][j] != NULL;
        }
        for (size_t i = 0; i < cache.tracks; ++i) drop_part(m, i);
        free(m->parts);
        m->parts = parts[k];
        if (m->tick > first[n]) drop_core(m);
        if (!kept && !m->core) {
            free(m->parts);
            memmove(m, m + 1, (--cache.count - k) * sizeof *m);
        }
    }
    for (size_t i = 0; i < cache.tracks; ++i) drop_strand(cache.strands + i);
    free(cache.strands);
    free_basis(cache.basis);
    cache.strands = strands;
    cache.tracks = n;
    cache.basis = basis;
    cache.rate = rate;
    free(first);
    free(before);
    return 1;
}

static int matches(const CadenceRenderer *r) {
    if (!cache.basis || cache.rate != (uint32_t)r->session.sr || cache.basis->layout.tracks != r->layout.tracks) return 0;
    size_t n = r->layout.tracks;
    uint64_t *first = malloc((n + 1) * sizeof *first);
    size_t *before = malloc((n + 1) * sizeof *before);
    int ok = first && before && compare(cache.basis, r, first, before);
    for (size_t j = 0; ok && j <= n; ++j) ok = first[j] == NEVER;
    free(first);
    free(before);
    return ok;
}

/* State */

static uint8_t *put(uint8_t *dst, const void *src, size_t n) {
    memcpy(dst, src, n);
    return dst + n;
}

static const uint8_t *take(void *dst, const uint8_t *src, size_t n) {
    memcpy(dst, src, n);
    return src + n;
}

static Part *save_part(const CadenceRenderer *r, size_t i) {
    const Strip *s = r->strips + i;
    size_t voices = 0, regions = 0, floats = strip_floats(r, i), rack = s->end - s->begin;
    for (size_t k = 0; k < r->session.active; ++k) voices += r->voices[k].hit.track == i;
    for (size_t k = 0; k < r->session.ringing; ++k) regions += r->regions[r->slots[k]].track == i;
    size_t bytes = sizeof(Part) + rack * sizeof(Effect) + voices * sizeof(Player) + regions * sizeof(uint64_t) + floats * sizeof(float);
    Part *p = malloc(bytes);
    if (!p) return NULL;
    *p = (Part){ .bytes = bytes, .voices = voices, .regions = regions, .floats = floats, .serial = r->session.serial,
                 .strip = *s, .grid = r->grid[i] };
    uint8_t *dst = p->data;
    uint64_t base = base_of(r, s->begin);
    for (size_t k = s->begin; k < s->end; ++k) {
        Effect e = r->effects[k];
        shift(&e, base, 0);
        dst = put(dst, &e, sizeof e);
    }
    for (size_t k = 0; k < r->session.active; ++k)
        if (r->voices[k].hit.track == i) {
            Player v = r->voices[k];
            if (v.a.head.length) v.a.head.lo -= r->tracks[i].sample.start;
            if (v.b.head.length) v.b.head.lo -= r->tracks[i].sample.start;
            dst = put(dst, &v, sizeof v);
        }
    for (size_t k = 0; k < r->session.ringing; ++k)
        if (r->regions[r->slots[k]].track == i) {
            uint64_t n = ordinal(r, r->slots[k]);
            dst = put(dst, &n, sizeof n);
        }
    if (floats) put(dst, r->delay + base, floats * sizeof(float));
    return p;
}

static int find_gestures(const CadenceRenderer *r, Note *hit) {
    size_t lo = 0, hi = r->session.events;
    while (lo < hi) {
        size_t mid = (lo + hi) / 2;
        if (r->notes[mid].start < hit->start) lo = mid + 1; else hi = mid;
    }
    for (; lo < r->session.events && r->notes[lo].start == hit->start; ++lo)
        if (r->notes[lo].track == hit->track && same_note(r->notes + lo, hit) && r->notes[lo].gestures == hit->gestures) {
            *hit = r->notes[lo];
            return 1;
        }
    return 0;
}

static int before_voice(const Player *a, const Player *b) {
    if (a->born != b->born) return a->born < b->born;
    return a->born_id < b->born_id;
}

static int load_part(CadenceRenderer *r, size_t i, const Part *p) {
    Strip *s = r->strips + i;
    size_t rack = s->end - s->begin;
    uint64_t base = base_of(r, s->begin);
    if (p->floats != strip_floats(r, i) || r->session.active + p->voices > r->layout.voices ||
        r->session.active + p->voices > r->session.capacity || r->session.ringing + p->regions > r->layout.regions) return 0;
    const uint8_t *src = p->data;
    for (size_t k = 0; k < rack; ++k) {
        Effect e, *to = r->effects + s->begin + k;
        src = take(&e, src, sizeof e);
        shift(&e, 0, base);
        e.curve.base = to->curve.base;
        e.curve.count = to->curve.count;
        e.motion.base = to->motion.base;
        e.motion.count = to->motion.count;
        if (e.curve.cursor >= e.curve.count) e.curve.cursor = 0;
        if (e.motion.cursor >= e.motion.count) e.motion.cursor = 0;
        e.tap_gain = to->tap_gain;
        *to = e;
    }
    for (size_t k = 0; k < p->voices; ++k) {
        Player v;
        src = take(&v, src, sizeof v);
        v.hit.track = i;
        if (!find_gestures(r, &v.hit)) return 0;
        if (v.a.head.length) v.a.head.lo += r->tracks[i].sample.start;
        if (v.b.head.length) v.b.head.lo += r->tracks[i].sample.start;
        size_t at = r->session.active++;
        for (; at && before_voice(&v, r->voices + at - 1); --at) r->voices[at] = r->voices[at - 1];
        r->voices[at] = v;
    }
    for (size_t k = 0; k < p->regions; ++k) {
        uint64_t n;
        src = take(&n, src, sizeof n);
        size_t region = next_region(r, i, 0);
        while (n-- && region < r->layout.regions) region = next_region(r, i, region + 1);
        if (region >= r->layout.regions) return 0;
        size_t at = r->session.ringing++;
        for (; at && r->slots[at - 1] > region; --at) r->slots[at] = r->slots[at - 1];
        r->slots[at] = region;
    }
    if (p->floats) take(r->delay + base, src, p->floats * sizeof(float));
    if (r->session.serial < p->serial) r->session.serial = p->serial;
    s->envelope = p->strip.envelope;
    s->duck_gain = p->strip.duck_gain;
    s->key = p->strip.key;
    memcpy(s->sidechain, p->strip.sidechain, sizeof s->sidechain);
    cadence_sound_GridProgram program = r->grid[i].program;
    r->grid[i] = p->grid;
    r->grid[i].program = program;
    return 1;
}

static size_t core_bytes(const CadenceRenderer *r, Memory m) {
    return sizeof(Core) + r->layout.tracks * (sizeof *r->lanes + sizeof *r->strips) +
           (r->layout.effects - r->mix.master_begin) * sizeof(Effect) + (m.head + m.tail) * sizeof(float);
}

static Core *save_core(const CadenceRenderer *r) {
    Memory m = core_memory(r);
    size_t bytes = core_bytes(r, m), n = r->layout.tracks;
    Core *c = malloc(bytes);
    if (!c) return NULL;
    c->bytes = bytes;
    c->session = r->session;
    c->mix = r->mix;
    uint8_t *dst = put(put(c->data, r->lanes, n * sizeof *r->lanes), r->strips, n * sizeof *r->strips);
    for (size_t k = r->mix.master_begin; k < r->layout.effects; ++k) {
        Effect e = r->effects[k];
        shift(&e, base_of(r, r->mix.master_begin), 0);
        dst = put(dst, &e, sizeof e);
    }
    put(put(dst, r->delay, m.head * sizeof(float)), r->delay + m.at, m.tail * sizeof(float));
    return c;
}

static void load_core(CadenceRenderer *r, const Core *c) {
    Memory m = core_memory(r);
    Session *s = &r->session;
    const Session *t = &c->session;
#define KEEP(X) X(playing) X(draining) X(serial) X(snap) X(quiet) X(cursor) X(next_region) X(tail_frame) \
    X(tail_position) X(tick) X(beat) X(audible_beat) X(fx_beat) X(seconds) X(error) X(step) X(tempo) X(after_loop) \
    X(live_seed) X(click_at) X(click_freq) X(click_age) X(fade)
#define SET(name) s->name = t->name;
    KEEP(SET)
#undef SET
    memcpy(s->last, t->last, sizeof s->last);
    memcpy(s->edge, t->edge, sizeof s->edge);
    memcpy(s->meter, t->meter, sizeof s->meter);
    cadence_sound_MixState fresh = r->mix;
    r->mix = c->mix;
    r->mix.master_begin = fresh.master_begin;
    r->mix.tail = fresh.tail;
    r->mix.capture = fresh.capture;
    r->mix.safety.base = fresh.safety.base;
    r->mix.meter_base = fresh.meter_base;
    size_t n = r->layout.tracks;
    const uint8_t *src = take(r->lanes, c->data, n * sizeof *r->lanes);
    for (size_t i = 0; i < n; ++i) {
        Strip from;
        src = take(&from, src, sizeof from);
        memcpy(r->strips[i].level, from.level, sizeof from.level);
        r->strips[i].delay = from.delay;
        r->strips[i].reverb = from.reverb;
    }
    for (size_t k = r->mix.master_begin; k < r->layout.effects; ++k) {
        Effect e, *to = r->effects + k;
        src = take(&e, src, sizeof e);
        shift(&e, 0, base_of(r, r->mix.master_begin));
        e.curve.base = to->curve.base;
        e.curve.count = to->curve.count;
        e.motion.base = to->motion.base;
        e.motion.count = to->motion.count;
        if (e.curve.cursor >= e.curve.count) e.curve.cursor = 0;
        if (e.motion.cursor >= e.motion.count) e.motion.cursor = 0;
        e.tap_gain = to->tap_gain;
        *to = e;
    }
    take(r->delay + m.at, take(r->delay, src, m.head * sizeof(float)), m.tail * sizeof(float));
}

/* Marks */

static Mark *mark_at(uint64_t tick) {
    for (size_t k = 0; k < cache.count; ++k) if (cache.marks[k].tick == tick) return cache.marks + k;
    return NULL;
}

static int make_room(size_t bytes, uint64_t tick) {
    while (cache.state + bytes > STATE_LIMIT || (cache.count == MARKS && !mark_at(tick))) {
        size_t old = cache.count;
        for (size_t k = 0; k < cache.count; ++k)
            if (!cache.marks[k].regular && cache.marks[k].tick != tick &&
                (old == cache.count || cache.marks[k].used < cache.marks[old].used)) old = k;
        if (old == cache.count || cache.users > 1) return 0;
        drop_mark(old);
    }
    return 1;
}

static void remember(CadenceRenderer *r, uint64_t tick, int regular) {
    struct Pass *p = r->pass;
    Core *core = save_core(r);
    if (!core || !make_room(core->bytes, tick)) { free(core); return; }
    Mark *m = mark_at(tick);
    if (!m) {
        Part **parts = calloc(cache.tracks + 1, sizeof *parts);
        if (!parts) { free(core); return; }
        m = cache.marks + cache.count++;
        *m = (Mark){ .tick = tick, .parts = parts };
    }
    m->regular |= regular;
    m->used = ++cache.clock;
    if (m->core) free(core);
    else {
        m->core = core;
        cache.state += core->bytes;
    }
    for (size_t i = 0; i < cache.tracks; ++i) {
        if (m->parts[i] || p->resume[i] > tick || r->duty[i] != LIVE) continue;
        Part *part = save_part(r, i);
        if (!part || !make_room(part->bytes, tick)) { free(part); return; }
        m = mark_at(tick);
        m->parts[i] = part;
        cache.state += part->bytes;
    }
}

/* Planning */

static int feeds_mix(const CadenceRenderer *r, size_t i) {
    const Strip *s = r->strips + i;
    const Track *t = r->tracks + i;
    return s->main || (s->shared && (t->curves[7].count || t->curves[8].count || t->curves[7].base != 0 || t->curves[8].base != 0));
}

static uint64_t crowded_at(const CadenceRenderer *r, uint64_t end) {
    for (uint64_t k = 0; k < end; ++k) {
        uint64_t total = 0;
        for (size_t i = 0; i < cache.tracks; ++i) {
            uint16_t n = k < cache.strands[i].count ? cache.strands[i].blocks[k].voices : UNKNOWN;
            if (n != UNKNOWN) total += n;
        }
        if (total > r->session.capacity) return k * REEL;
    }
    return NEVER;
}

static int covered(size_t i, uint64_t from, uint64_t to, uint64_t needed) {
    const Strand *s = cache.strands + i;
    for (uint64_t k = from / REEL; k < to / REEL; ++k)
        if (k >= s->count || s->blocks[k].voices == UNKNOWN || (k * REEL >= needed && s->blocks[k].kind == NONE)) return 0;
    return 1;
}

static int plan_from(const CadenceRenderer *r, struct Pass *p, uint64_t from, const Mark *base, uint64_t limit) {
    size_t n = r->layout.tracks;
    for (size_t rank = n; rank-- > 0;) {
        size_t i = r->strips[rank].order;
        uint64_t needed = feeds_mix(r, i) ? from : NEVER, best = from;
        for (uint64_t w = r->strips[i].head; w; w = r->wires[w - 1].next)
            if (r->wires[w - 1].active) needed = min(needed, p->resume[r->wires[w - 1].to]);
        if (base && !base->parts[i]) best = NEVER;
        for (size_t k = 0; k < cache.count; ++k) {
            const Mark *m = cache.marks + k;
            if (m->tick <= from || m->tick > limit || !m->parts[i] || (best != NEVER && m->tick <= best)) continue;
            if (covered(i, from, m->tick, needed)) best = m->tick;
        }
        if (best == NEVER) return 0;
        p->resume[i] = best;
        p->needed[i] = needed;
    }
    return 1;
}

static Mark *plan(const CadenceRenderer *r, struct Pass *p) {
    uint64_t crowd = crowded_at(r, p->goal / REEL), limit = min(p->goal, crowd);
    Mark *best = NULL;
    uint64_t below = NEVER;
    for (;;) {
        best = NULL;
        for (size_t k = 0; k < cache.count; ++k) {
            Mark *m = cache.marks + k;
            if (m->core && m->tick <= p->goal && m->tick < below && (!best || m->tick > best->tick)) best = m;
        }
        if (!best) break;
        below = best->tick;
        if (r->session.stop > 0 && best->tick >= r->session.stop_frame) continue;
        if (best->core->session.capacity != r->session.capacity && best->tick > crowd) continue;
        if (plan_from(r, p, best->tick, best, max(limit, best->tick))) return best;
    }
    plan_from(r, p, 0, NULL, limit);
    return NULL;
}

/* Passes */

static void free_pass(CadenceRenderer *r) {
    struct Pass *p = r->pass;
    r->pass = NULL;
    free(p->lanes);
    free(p->strips);
    free(p->effects);
    free(p->grid);
    free(p->resume);
    free(p->needed);
    free(p->tally);
    free(p);
    free(r->reel);
    free(r->duty);
    r->reel = NULL;
    r->duty = NULL;
}

static void leave_cache(void) {
    if (!--cache.users && cache.stale) clear();
}

void cadence_reuse_end(CadenceRenderer *r) {
    if (!r->pass) return;
    pthread_mutex_lock(&cache.lock);
    leave_cache();
    pthread_mutex_unlock(&cache.lock);
    free_pass(r);
}

static void start_live(CadenceRenderer *r) {
    cadence_renderer_play(r, 1);
    r->mix.capture = 1;
}

/* Gives up on reuse: plays from zero to the frame this pass had reached. Lock held. */
static void restart(CadenceRenderer *r) {
    struct Pass *p = r->pass;
    size_t n = r->layout.tracks;
    uint64_t left = p->position;
    r->session = p->session;
    r->mix = p->mix;
    memcpy(r->lanes, p->lanes, n * sizeof *r->lanes);
    memcpy(r->strips, p->strips, n * sizeof *r->strips);
    memcpy(r->effects, p->effects, r->layout.effects * sizeof *r->effects);
    memcpy(r->grid, p->grid, n * sizeof *r->grid);
    leave_cache();
    pthread_mutex_unlock(&cache.lock);
    free_pass(r);
    start_live(r);
    float scratch[512];
    while (left) {
        size_t step = min(left, 256);
        cadence_renderer_render(r, scratch, step);
        left -= step;
    }
}

size_t cadence_reuse_room(const CadenceRenderer *r) {
    return REEL - r->session.tick % REEL - r->mix.preroll;
}

void cadence_reuse_enter(CadenceRenderer *r) {
    struct Pass *p = r->pass;
    if (p->entered) return;
    uint64_t tick = r->session.tick;
    size_t n = r->layout.tracks;
    pthread_mutex_lock(&cache.lock);
    p->away = 0;
    Mark *m = mark_at(tick);
    for (size_t i = 0; i < n; ++i) {
        if (p->resume[i] > tick) {
            const Block *b = cache.strands[i].blocks + tick / REEL;
            float *dst = r->reel + i * 2 * REEL;
            ++p->away;
            r->duty[i] = tick >= p->needed[i] ? REPLAY : IDLE;
            if (r->duty[i] == IDLE) continue;
            if (b->kind == NONE) goto lost;
            if (b->kind == SILENT) memset(dst, 0, 2 * REEL * sizeof(float));
            if (b->kind == STEREO) memcpy(dst, b->data, 2 * REEL * sizeof(float));
            if (b->kind == MONO) for (size_t k = 0; k < REEL; ++k) dst[2 * k] = dst[2 * k + 1] = b->data[k];
        } else if (r->duty[i] != LIVE) {
            r->duty[i] = LIVE;
            if (!m || !m->parts[i] || !load_part(r, i, m->parts[i])) goto lost;
        }
    }
    memset(p->tally, 0, n * sizeof *p->tally);
    for (size_t k = 0; k < r->session.active; ++k) ++p->tally[r->voices[k].hit.track];
    p->cursor = r->session.cursor;
    p->crowded = r->session.crowded;
    p->entered = 1;
    pthread_mutex_unlock(&cache.lock);
    return;
lost:
    restart(r);
}

static void keep_audio(Block *b, const float *src) {
    uint32_t bits[2], any = 0, side = 0;
    for (size_t k = 0; k < REEL; ++k) {
        memcpy(bits, src + 2 * k, sizeof bits);
        any |= bits[0] | bits[1];
        side |= bits[0] ^ bits[1];
    }
    if (!any) { b->kind = SILENT; return; }
    size_t bytes = (side ? 2 : 1) * REEL * sizeof(float);
    if (cache.audio + bytes > audio_limit() || !(b->data = malloc(bytes))) return;
    if (side) memcpy(b->data, src, bytes);
    else for (size_t k = 0; k < REEL; ++k) b->data[k] = src[2 * k];
    b->kind = side ? STEREO : MONO;
    cache.audio += bytes;
}

int cadence_reuse_leave(CadenceRenderer *r) {
    struct Pass *p = r->pass;
    uint64_t tick = r->session.tick;
    p->position = tick - r->mix.latency;
    if (tick % REEL) {
        if (r->session.playing) return 1;
        cadence_reuse_end(r);
        return 0;
    }
    p->entered = 0;
    size_t n = r->layout.tracks, block = tick / REEL - 1, total = 0;
    pthread_mutex_lock(&cache.lock);
    for (uint64_t k = p->cursor; k < r->session.cursor; ++k) {
        size_t i = r->notes[k].track;
        if (r->duty[i] == LIVE && r->tracks[i].active) ++p->tally[i];
    }
    for (size_t i = 0; i < n; ++i)
        total += r->duty[i] == LIVE ? p->tally[i] : cache.strands[i].blocks[block].voices;
    int crowded = r->session.crowded != p->crowded;
    if (p->away && (crowded || total > r->session.capacity)) {
        restart(r);
        return 0;
    }
    if (crowded || !r->session.playing || (r->session.stop > 0 && tick >= r->session.stop_frame) || block >= blocks_of(r)) {
        leave_cache();
        pthread_mutex_unlock(&cache.lock);
        free_pass(r);
        return 0;
    }
    for (size_t i = 0; i < n; ++i) {
        Block *b = cache.strands[i].blocks + block;
        if (r->duty[i] != LIVE) continue;
        b->voices = p->tally[i];
        if (b->kind == NONE && p->audio) keep_audio(b, r->reel + i * 2 * REEL);
    }
    int regular = p->interval && tick % p->interval == 0;
    if (regular || tick == p->goal) remember(r, tick, regular);
    pthread_mutex_unlock(&cache.lock);
    return 1;
}

static size_t state_size(const CadenceRenderer *r) {
    size_t bytes = core_bytes(r, core_memory(r)) + r->mix.master_begin * sizeof(Effect) + 48 * sizeof(Player);
    for (size_t i = 0; i < r->layout.tracks; ++i) bytes += sizeof(Part) + strip_floats(r, i) * sizeof(float);
    return bytes;
}

uint64_t cadence_reuse_begin(CadenceRenderer *r, uint64_t start) {
    size_t n = r->layout.tracks, state = state_size(r);
    struct Pass *p = state <= STATE_LIMIT / 4 ? calloc(1, sizeof *p) : NULL;
    if (!p) { start_live(r); return 0; }
    r->pass = p;
    p->session = r->session;
    p->mix = r->mix;
    p->lanes = copy(r->lanes, n * sizeof *r->lanes);
    p->strips = copy(r->strips, n * sizeof *r->strips);
    p->effects = copy(r->effects, r->layout.effects * sizeof *r->effects);
    p->grid = copy(r->grid, n * sizeof *r->grid);
    p->resume = calloc(n + 1, sizeof *p->resume);
    p->needed = calloc(n + 1, sizeof *p->needed);
    p->tally = calloc(n + 1, sizeof *p->tally);
    r->reel = calloc(n + 1, 2 * REEL * sizeof(float));
    r->duty = calloc(n + 1, 1);
    p->goal = start / REEL * REEL;
    p->audio = start > 0;
    size_t slots = min(STATE_LIMIT / state, MARKS) * 3 / 4;
    size_t spacing = max(r->session.frames / slots, 10 * (size_t)r->session.sr);
    p->interval = (spacing + REEL - 1) / REEL * REEL;
    int ready = p->lanes && p->strips && p->effects && p->grid && p->resume && p->needed && p->tally && r->reel && r->duty;
    pthread_mutex_lock(&cache.lock);
    if (!ready || cache.stale || (cache.users ? !matches(r) : !adopt(r))) {
        pthread_mutex_unlock(&cache.lock);
        free_pass(r);
        start_live(r);
        return 0;
    }
    ++cache.users;
    for (size_t k = 0; k < cache.count; ++k) cache.marks[k].regular = cache.marks[k].tick % p->interval == 0;
    Mark *from = p->goal ? plan(r, p) : NULL;
    start_live(r);
    if (from) {
        load_core(r, from->core);
        p->position = from->tick - r->mix.latency;
    }
    uint64_t tick = r->session.tick;
    for (size_t i = 0; i < n; ++i) {
        p->replayed += p->resume[i] > tick;
        Mark *m = mark_at(p->resume[i]);
        if (m) m->used = ++cache.clock;
        r->duty[i] = from || p->resume[i] > tick ? IDLE : LIVE;
    }
    pthread_mutex_unlock(&cache.lock);
    uint64_t at = p->position;
    if (from && start - at <= 2 * REEL) {
        float scratch[512];
        for (uint64_t step; at < start; at += step) {
            step = min(start - at, 256);
            cadence_renderer_render(r, scratch, step);
        }
    }
    return at;
}

size_t cadence_renderer_replayed(const CadenceRenderer *r) { return r->pass ? r->pass->replayed : 0; }
