#define _GNU_SOURCE
#include "cadence_device.h"
#include "renderer.h"
#include <alsa/asoundlib.h>
#include <fcntl.h>
#include <limits.h>
#include <math.h>
#include <pthread.h>
#include <stdatomic.h>
#include <stdio.h>
#include <sys/mman.h>
#include <sys/stat.h>
#include <unistd.h>

typedef struct {
    double value;
    uint64_t track;
    int32_t op, bend;
    uint8_t key, modulation, expression, brightness, pressure;
} Command;
typedef struct { double beat; int playing; unsigned consumed; int media; } Cursor;
typedef struct { float left, right; } InputPeaks;
typedef struct {
    CadenceRenderer *renderer;
    size_t tracks;
    uint64_t song;
    unsigned front, back;
    atomic_uint middle;
    Cursor cursor[3];
    float meters[];
} Stream;

static Command queue[256];
static uint64_t command_song[256];
static atomic_uint head, tail;
static atomic_uint listen_mode;
enum { MATCH_FRAMES = 240000, MATCH_FADE = 4 };
static float match_a[MATCH_FRAMES*2], match_b[MATCH_FRAMES*2];
static atomic_uint match_side, match_reading;
static unsigned match_frame;
_Static_assert(ATOMIC_INT_LOCK_FREE == 2, "lock-free monitor required");
static size_t dispatched;
static Stream *live, *retired, *active;
static _Atomic(Stream *) pending, adopted;
_Static_assert(ATOMIC_POINTER_LOCK_FREE == 2, "lock-free renderer exchange required");
static pthread_t output, input;
static snd_pcm_t *sink, *source;
static unsigned hz, block, channel;
static int running, recording;
static atomic_int quitting, finishing, failed, lost, exited;
static atomic_ulong xruns, recorded;
static _Atomic(InputPeaks) levels_in;
static uint64_t play_serial, requested_play, pending_play;
static atomic_uint_fast64_t marked_play;
static atomic_int_fast64_t capture_start, playback_start;
static FILE *take, *dest;
static _Atomic(float *) review;
static atomic_int reading;
static atomic_size_t position;
static size_t length;
static char problem[512], kept[PATH_MAX], cache[PATH_MAX];
static uint8_t *missing;
static size_t missing_len;
static void **devices;

static int fail(const char *reason) {
    snprintf(problem, sizeof problem, "%s", reason);
    return -1;
}

static int text(char *dst, size_t cap, const uint8_t *src, size_t n) {
    if (n >= cap || (n && memchr(src, 0, n))) return 0;
    if (n) memcpy(dst, src, n);
    dst[n] = 0;
    return 1;
}

static int copy_text(uint8_t *dst, size_t cap, const char *src) {
    size_t n = strlen(src);
    if (n > cap) return 0;
    memcpy(dst, src, n);
    return (int)n;
}

int32_t cadence_device_text(int32_t which, uint8_t *dst, size_t cap) {
    return copy_text(dst, cap, which ? kept : problem);
}

int32_t cadence_device_cache(const uint8_t *src, size_t n) {
    if (!text(cache, sizeof cache, src, n) || (n && cache[0] != '/')) {
        cache[0] = 0;
        return fail("Invalid media cache directory");
    }
    return 1;
}

int32_t cadence_device_scan(void) {
    if (devices) snd_device_name_free_hint(devices);
    devices = NULL;
    if (snd_device_name_hint(-1, "pcm", &devices) < 0) return fail("Cannot scan ALSA devices");
    int n = 0;
    while (devices && devices[n]) n++;
    return n;
}

int32_t cadence_device_port(int32_t index, int32_t capture, uint8_t *dst, size_t cap) {
    char *name = snd_device_name_get_hint(devices[index], "NAME");
    char *io = snd_device_name_get_hint(devices[index], "IOID");
    int n = 0;
    if (name && strcmp(name,"null") && (!io || !strcmp(io, capture ? "Input" : "Output")))
        n = copy_text(dst, cap, name);
    free(name);
    free(io);
    return n;
}

static int configure(snd_pcm_t *p, unsigned frames) {
    return snd_pcm_set_params(p, SND_PCM_FORMAT_FLOAT_LE, SND_PCM_ACCESS_RW_INTERLEAVED,
                              2, hz, 1, frames*1000000u/hz);
}

static int pcm(snd_pcm_t **p, const uint8_t *name, size_t n, int capture) {
    char path[1028] = "plug";
    if (!text(path+4, sizeof path-4, name, n)) return fail("Invalid ALSA device name");
    const char *port = !n ? "default" : !strncmp(path+4,"hw:",3) ? path : path+4;
    int rc = snd_pcm_open(p, port, capture ? SND_PCM_STREAM_CAPTURE : SND_PCM_STREAM_PLAYBACK,
                          SND_PCM_NONBLOCK);
    if (rc < 0) { *p = NULL; return fail(snd_strerror(rc)); }
    rc = configure(*p, capture ? 1024 : 3*block);
    if (rc < 0) {
        snd_pcm_close(*p);
        *p = NULL;
        return fail(snd_strerror(rc));
    }
    return 1;
}

uint64_t cadence_device_begin(Command *commands, size_t cap) {
    if (quitting || cap < 258) return 0;
    unsigned i = tail, end = head;
    Stream *s = atomic_exchange(&pending, NULL);
    if (s) {
        if (active && active->song == s->song)
            cadence_renderer_apply_edit(active->renderer, s->renderer);
        active = s;
        adopted = s;
    }
    if (!active) return 0;
    dispatched = 0;
    for (; i != end; ++i) {
        if (command_song[i % 256] > active->song) break;
        if (command_song[i % 256] != active->song) continue;
        Command cmd = queue[i % 256];
        if (cmd.op == 0) pending_play = cmd.track;
        commands[dispatched++] = cmd;
    }
    tail = i;
    return (uintptr_t)active->renderer;
}

uint64_t cadence_device_count(void) { return dispatched; }

void cadence_device_monitor(uint32_t mode) { listen_mode = mode <= 3 ? mode : 0; }
uint32_t cadence_device_listen_mode(void) { return listen_mode; }
uint64_t cadence_device_song(void) { return active->song; }

uint32_t cadence_device_match_status(void) {
    return lost || exited ? 0 : match_side & 3u;
}

void cadence_device_match_stop(void) {
    unsigned side = match_side;
    if (side) atomic_compare_exchange_strong(&match_side, &side, MATCH_FADE);
}

int32_t cadence_device_match_switch(uint32_t side) {
    unsigned old = cadence_device_match_status();
    return old && (side == 1 || side == 2) && atomic_compare_exchange_strong(&match_side, &old, side);
}

uint32_t cadence_device_match_read(float *a, size_t n, float *b, size_t m) {
    if (!match_side || n != m || n > 1024) return 0;
    match_reading = 1;
    unsigned side = match_side;
    if (!side || lost || cadence_renderer_playing(active->renderer) || (side == MATCH_FADE && !match_frame)) {
        if (side) match_side = 0;
        match_reading = 0;
        return 0;
    }
    unsigned start = match_frame;
    size_t count = 2*(MATCH_FRAMES-start);
    if (count > n) count = n;
    memcpy(a, match_a+2*start, count*sizeof(float));
    memcpy(b, match_b+2*start, count*sizeof(float));
    memset(a+count, 0, (n-count)*sizeof(float));
    memset(b+count, 0, (n-count)*sizeof(float));
    match_frame += count/2;
    if (match_frame == MATCH_FRAMES || side == MATCH_FADE) match_side = 0;
    match_reading = 0;
    return (start << 3) | side;
}

int32_t cadence_device_render(uint64_t r, float *samples, size_t n) {
    CadenceRenderer *renderer = (CadenceRenderer *)(uintptr_t)r;
    cadence_renderer_render(renderer, samples, n/2);
    return cadence_renderer_failed(renderer) ? -1 : cadence_renderer_media_status(renderer);
}

uint64_t cadence_device_preview(float *samples, size_t n) {
    Stream *s = active;
    Cursor last = {cadence_renderer_beat(s->renderer), cadence_renderer_playing(s->renderer), tail,
                   cadence_renderer_failed(s->renderer) ? -1 : cadence_renderer_media_status(s->renderer)};
    s->cursor[s->back] = last;
    if (last.media == 0) xruns++;
    float *levels = s->meters + s->back*(2+2*s->tracks);
    cadence_renderer_meters(s->renderer, levels, s->tracks ? levels+2 : NULL, s->tracks);
    s->back = atomic_exchange(&s->middle, s->back | 4u) & 3u;
    reading = 1;
    float *data = review;
    size_t at = position;
    if (!data || at >= length) n = 0;
    else {
        if (n > length-at) n = length-at;
        memcpy(samples, data+at, n*sizeof(float));
        atomic_compare_exchange_strong(&position, &at, at+n);
    }
    reading = 0;
    return n;
}

static int recover(snd_pcm_t *p, int rc) {
    static _Thread_local int resized;
    if (rc == -EAGAIN) rc = snd_pcm_wait(p, 20);
    if (rc >= 0 || rc == -EINTR || rc == -EAGAIN) return 1;
    if (rc != -EPIPE || snd_pcm_stream(p) != SND_PCM_STREAM_PLAYBACK) return 0;
    xruns++;
    snd_pcm_sframes_t delay;
    snd_pcm_uframes_t buffer, period;
    const unsigned limit = 3*512;
    int short_buffer = !resized && 3*block < limit && snd_pcm_type(p) == SND_PCM_TYPE_IOPLUG &&
        snd_pcm_delay(p, &delay) == 0 && delay > 0 &&
        snd_pcm_get_params(p, &buffer, &period) == 0 && buffer < limit && (snd_pcm_uframes_t)delay > buffer;
    if (snd_pcm_prepare(p) < 0) return 0;
    if (!short_buffer) return 1;
    resized = 1;
    if (snd_pcm_drop(p) < 0 || snd_pcm_hw_free(p) < 0) return 0;
    rc = configure(p, limit);
    if (rc == -EINVAL) rc = configure(p, 3*block);
    return rc >= 0;
}

static _Thread_local struct timespec deadline;
static void pace(size_t frames) {
    struct timespec now;
    clock_gettime(CLOCK_MONOTONIC, &now);
    if (!deadline.tv_sec || (now.tv_sec-deadline.tv_sec)*1000000000L + now.tv_nsec-deadline.tv_nsec > 50000000)
        deadline = now;
    deadline.tv_nsec += frames*1000000000UL/hz;
    deadline.tv_sec += deadline.tv_nsec/1000000000L;
    deadline.tv_nsec %= 1000000000L;
    clock_nanosleep(CLOCK_MONOTONIC, TIMER_ABSTIME, &deadline, NULL);
}

static int64_t first_frame(snd_pcm_t *pcm, snd_pcm_sframes_t frames, int capture) {
    snd_pcm_sframes_t shift = 0;
    if (snd_pcm_type(pcm) != SND_PCM_TYPE_NULL && snd_pcm_type(pcm) != SND_PCM_TYPE_FILE) {
        snd_pcm_sframes_t delay;
        if (snd_pcm_delay(pcm, &delay) < 0 || delay < 0 || delay > 2*(snd_pcm_sframes_t)hz) return 0;
        shift = capture ? -(delay + frames) : (delay > frames ? delay - frames : 0);
    }
    struct timespec now;
    if (clock_gettime(CLOCK_MONOTONIC, &now)) return 0;
    return now.tv_sec*1000000000L + now.tv_nsec + shift*1000000000L/hz;
}

int32_t cadence_device_submit(const float *samples, size_t n) {
    size_t offset = 0;
    while (sink && !lost && !quitting && offset < n) {
        snd_pcm_sframes_t rc = snd_pcm_writei(sink, samples+offset, (n-offset)/2);
        if (rc > 0) {
            if (pending_play) {
                playback_start = first_frame(sink,rc,0);
                marked_play = pending_play;
                pending_play = 0;
            }
            offset += 2*rc;
        }
        else if (!recover(sink, rc ? (int)rc : -EAGAIN)) lost = 1;
    }
    if (!quitting && (!sink || lost || snd_pcm_type(sink) == SND_PCM_TYPE_NULL ||
                      snd_pcm_type(sink) == SND_PCM_TYPE_FILE)) pace(n/2);
    return !quitting;
}

static void *output_thread(void *arg) {
    (void)arg;
    cadence_device_output_loop(block, hz);
    if (!quitting) lost = 1;
    reading = 0;
    exited = 1;
    return NULL;
}

static void close_output(void) {
    match_side = 0;
    quitting = 1;
    if (running) pthread_join(output, NULL);
    running = 0;
    pending_play = 0;
    if (sink) { snd_pcm_drop(sink); snd_pcm_close(sink); sink = NULL; }
}

void cadence_device_missing(const uint8_t *json, size_t n) {
    free(missing);
    missing = json && n && n <= 2u * 1024 * 1024 ? malloc(n) : NULL;
    if (missing) memcpy(missing, json, n);
    missing_len = missing ? n : SIZE_MAX;
}

static CadenceRenderer *prepare(const uint8_t *json, size_t n, const uint8_t *media, size_t m,
                                uint32_t rate, int offline) {
    char dir[PATH_MAX];
    if (!text(dir, sizeof dir, media, m) || (m && *dir != '/')) {
        fail("Invalid media directory");
        return NULL;
    }
    fail("Could not prepare project audio");
    if (!offline && missing_len) {
        return cadence_renderer_new_with_missing(json, n, m ? dir : NULL, *cache ? cache : NULL,
                                                  missing, missing_len, rate, 0, problem, sizeof problem);
    }
    return cadence_renderer_new_with_cache(json, n, m ? dir : NULL, *cache ? cache : NULL,
                                           rate, offline, problem, sizeof problem);
}

static void free_stream(Stream *s) {
    if (!s) return;
    cadence_renderer_free(s->renderer);
    free(s);
}

static void reap_stream(void) {
    if (retired && adopted == live) {
        free_stream(retired);
        retired = NULL;
    }
}

static Cursor read_cursor(Stream *s) {
    if (s->middle & 4u) s->front = atomic_exchange(&s->middle, s->front) & 3u;
    return s->cursor[s->front];
}

static int decode_match(float *out, const uint8_t *pcm, double trim) {
    double scale = pow(10.0, trim/20.0)/8388608.0;
    int nonzero = 0;
    for (unsigned i = 0; i < MATCH_FRAMES*2; ++i, pcm += 3) {
        int sample = pcm[0] + 256*pcm[1] + 65536*(int8_t)pcm[2];
        out[i] = sample*scale;
        nonzero |= sample;
    }
    return nonzero != 0;
}

int32_t cadence_device_match_play(const uint8_t *a, size_t n, const uint8_t *b, size_t m,
                                  double a_trim, double b_trim, uint32_t side) {
    if (!a || !b || n != MATCH_FRAMES*6 || m != n || (side != 1 && side != 2) ||
        !isfinite(a_trim) || !isfinite(b_trim) || a_trim > 0 || b_trim > 0 || (a_trim && b_trim) ||
        hz != 48000 || !running || !sink || lost || exited || take || review ||
        !live || adopted != live || cadence_device_match_status()) return 0;
    Cursor c = read_cursor(live);
    if (c.playing || c.consumed != head) return 0;
    match_side = 0;
    while (match_reading) usleep(50);
    if (!decode_match(match_a,a,a_trim) || !decode_match(match_b,b,b_trim) || lost || exited) return 0;
    match_frame = 0;
    match_side = side;
    return 1;
}

static void publish_stream(Stream *s, int replace, int reconnect) {
    match_side = 0;
    s->song = live ? live->song + replace : 1;
    if (live && !replace) s->cursor[0] = read_cursor(live);
    else s->cursor[0].consumed = head;
    Stream *unused = atomic_exchange(&pending, NULL);
    if (unused) {
        live = retired;
        retired = NULL;
    } else {
        while (adopted != live) usleep(50);
        reap_stream();
    }
    if (!reconnect && live && live->song == s->song)
        cadence_renderer_plan_edit(live->renderer, s->renderer);
    retired = live;
    live = s;
    if (replace || reconnect) cadence_device_monitor(0);
    pending = s;
    free_stream(unused);
}

int32_t cadence_device_load(const uint8_t *json, size_t n, const uint8_t *media, size_t m,
                            uint32_t rate, uint32_t frames, const uint8_t *name, size_t count, int32_t mode) {
    reap_stream();
    CadenceRenderer *next = prepare(json, n, media, m, rate, 0);
    free(missing);
    missing = NULL;
    missing_len = 0;
    if (!next) return -1;
    if (mode > 0 && take) { cadence_renderer_free(next); return fail("Finish the take first"); }
    size_t count_tracks = cadence_renderer_tracks(next);
    Stream *s = calloc(1, sizeof(*s) + 6*(count_tracks+1)*sizeof(float));
    if (!s) { cadence_renderer_free(next); return fail("Cannot allocate meters"); }
    s->renderer = next;
    s->tracks = count_tracks;
    s->middle = 1;
    s->back = 2;
    if (mode > 0) close_output();
    publish_stream(s, mode < 0, mode > 0);
    if (mode <= 0) return 1;
    hz = rate;
    block = frames;
    lost = quitting = exited = 0;
    int rc = mode == 1 && pcm(&sink, name, count, 0) < 0 ? 0 : 1;
    if (pthread_create(&output, NULL, output_thread, NULL)) {
        close_output();
        fail("Cannot create audio worker");
        lost = 1;
        return 0;
    }
    running = 1;
    return rc;
}

static void enqueue(Command cmd) {
    match_side = 0;
    if (!running) return;
    unsigned slot = head;
    while (slot-tail == 256 && !exited) usleep(50);
    if (exited) return;
    queue[slot % 256] = cmd;
    command_song[slot % 256] = live->song;
    head = slot+1;
    if (cmd.op == 2) position = length;
}

void cadence_device_control(int32_t op, double value, uint64_t track, uint8_t key) {
    if (op == 0) {
        track = 0;
        if (recording && value != 0) {
            requested_play = ++play_serial;
            track = requested_play;
        }
    }
    enqueue((Command){.value = value, .track = track, .op = op, .key = key});
}

void cadence_device_expression(uint64_t track, int32_t bend, uint8_t modulation, uint8_t expression,
                               uint8_t brightness, uint8_t pressure) {
    enqueue((Command){.track = track, .op = 4, .bend = bend, .modulation = modulation,
                      .expression = expression, .brightness = brightness, .pressure = pressure});
}

uint64_t cadence_device_tracks(void) { return live ? live->tracks : 0; }

void cadence_device_snapshot(double *info, size_t count, float *meters, size_t n) {
    if (count < 8 || n < 2) return;
    reap_stream();
    Stream *s = live;
    if (s && n == 2+2*s->tracks) {
        Cursor c = read_cursor(s);
        info[0] = c.beat;
        info[1] = c.playing;
        if (count >= 9) info[8] = c.media;
        unsigned end = head;
        for (unsigned i = end-c.consumed > 256 ? end-256 : c.consumed; i != end; ++i) {
            if (command_song[i % 256] != s->song) continue;
            Command cmd = queue[i % 256];
            if (cmd.op == 0) info[1] = cmd.value;
            if (cmd.op == 1) info[0] = cmd.value;
        }
        memcpy(meters, s->meters+s->front*n, n*sizeof(float));
    }
    info[2] = xruns;
    info[3] = lost;
    info[4] = hz ? (double)recorded/hz : 0;
    InputPeaks peaks = levels_in;
    info[5] = peaks.left > peaks.right ? peaks.left : peaks.right;
    info[6] = position < length;
    info[7] = failed;
    if (count >= 11) {
        info[9] = peaks.left;
        info[10] = peaks.right;
    }
    if (count >= 13) {
        int64_t in = capture_start;
        int64_t out = requested_play && marked_play == requested_play ? playback_start : 0;
        info[11] = in && out ? (out-in)/1e9 : 0;
        info[12] = in && out;
    }
}

int32_t cadence_device_read(float *samples, size_t n) {
    while (!finishing) {
        snd_pcm_sframes_t rc = snd_pcm_readi(source, samples, n/2);
        if (rc > 0) {
            if (!recorded) capture_start = first_frame(source,rc,1);
            if (snd_pcm_type(source) == SND_PCM_TYPE_NULL || snd_pcm_type(source) == SND_PCM_TYPE_FILE) pace(rc);
            return (int32_t)rc;
        }
        if (!recover(source, rc ? (int)rc : -EAGAIN)) return -1;
    }
    return 0;
}

int32_t cadence_device_store(const float *samples, size_t n, float left, float right) {
    if (recorded+n/2 > 715827876 || fwrite(samples, sizeof(float), n, take) != n) return 0;
    recorded += n/2;
    levels_in = (InputPeaks){left,right};
    return 1;
}

static void *input_thread(void *arg) {
    (void)arg;
    if (cadence_device_input_loop(channel) < 0 || !finishing) failed = 1;
    return NULL;
}

static void finish(void) {
    finishing = 1;
    if (recording) pthread_join(input, NULL);
    recording = 0;
    if (source) { snd_pcm_drop(source); snd_pcm_close(source); source = NULL; }
}

static void discard(void) {
    finish();
    float *data = atomic_exchange(&review, NULL);
    if (data) {
        while (reading) usleep(50);
        munmap(data, length*sizeof(float));
    }
    length = position = 0;
    if (take) fclose(take);
    take = NULL;
    recorded = failed = 0;
    levels_in = (InputPeaks){0};
    capture_start = 0;
    requested_play = 0;
}

int32_t cadence_device_capture_fd(void) {
    if (!recording || !take) return -1;
    int fd = fileno_unlocked(take);
    if (fd < 0) return -1;
    char path[64];
    snprintf(path, sizeof path, "/proc/self/fd/%d", fd);
    return open(path, O_RDONLY | O_CLOEXEC);
}

int32_t cadence_device_take(int32_t op, const uint8_t *name, size_t n, uint32_t side) {
    match_side = 0;
    if (op == 0) {
        if (!running || take) return fail("Audio is not ready for a new take");
        if (pcm(&source, name, n, 1) < 0) return -1;
        take = tmpfile();
        finishing = 0;
        channel = side;
        if (!take || pthread_create(&input, NULL, input_thread, NULL)) {
            discard();
            return fail("Cannot open recording buffer");
        }
        recording = 1;
    } else if (op == 1) {
        if (!recording) return fail("Not recording");
        finish();
        if (!recorded || fflush(take)) { discard(); return fail("No readable samples recorded"); }
        size_t size = recorded*2*sizeof(float);
        void *p = mmap(NULL, size, PROT_READ, MAP_PRIVATE, fileno(take), 0);
        if (p == MAP_FAILED) { discard(); return fail("Cannot map recorded audio"); }
        position = length = recorded*2;
        review = p;
    } else if (op == 2) {
        if (!review) return fail("Stop recording first");
        position = position < length ? length : 0;
    } else discard();
    return 1;
}

int32_t cadence_device_copy(float *samples, size_t n) {
    return fread(samples, sizeof(float), n, take) == n;
}

int32_t cadence_device_write(const uint8_t *bytes, size_t n) {
    return fwrite(bytes, 1, n, dest) == n;
}

int32_t cadence_device_export(const uint8_t *json, size_t n, const uint8_t *media, size_t m,
                              const uint8_t *path, size_t size, uint32_t rate, int32_t capture,
                              uint64_t skip, uint64_t frames, double release_at, int32_t overwrite) {
    char target[PATH_MAX], tmp[PATH_MAX];
    if (!size || !text(target,sizeof target,path,size)) return fail("Invalid WAV destination");
    struct stat existing;
    if (!capture && !overwrite && !lstat(target,&existing))
        return fail("Destination already exists; confirm overwrite first");
    CadenceRenderer *r = NULL;
    if (capture) {
        if (!review || fseek(take,0,SEEK_SET)) return fail("No take ready to keep");
        rate = hz;
    } else {
        r = prepare(json,n,media,m,rate,1);
        if (!r) return -1;
        if (release_at > 0 && cadence_renderer_release_at(r,release_at) != skip+frames) {
            cadence_renderer_free(r);
            return fail("Renderer and bounce release lengths disagree");
        }
    }
    if (!frames) frames = r ? cadence_renderer_frames(r) : recorded;
    int ok = 0;
    int len = snprintf(tmp,sizeof tmp,"%s%s",target,capture ? "/take-XXXXXX.wav" : ".XXXXXX");
    int fd = len > 0 && len < (int)sizeof tmp ? mkstemps(tmp,capture ? 4 : 0) : -1;
    if (fd >= 0) {
        dest = fdopen(fd,"wb");
        if (dest) {
            ok = cadence_device_wave((uintptr_t)r,rate,frames,skip);
            if (r && cadence_renderer_failed(r)) ok = -3;
            if (fflush(dest) || fsync(fd)) ok = 0;
            if (fclose(dest)) ok = 0;
            dest = NULL;
        } else close(fd);
        if (ok == 1 && !capture && renameat2(AT_FDCWD,tmp,AT_FDCWD,target,overwrite ? 0 : RENAME_NOREPLACE))
            ok = errno == EEXIST ? -2 : 0;
        if (ok != 1) unlink(tmp);
        else if (capture) strcpy(kept,tmp);
    }
    if (r) cadence_renderer_free(r);
    if (ok == -2) return fail("Destination already exists; confirm overwrite first");
    if (ok == -3) return fail("Renderer failed while reading media or processing audio");
    return ok == 1 ? 1 : fail(ok < 0 ? "Invalid length or sample rate for RIFF WAV" : "Cannot write WAV file");
}

void cadence_device_stop(void) {
    free(missing);
    missing = NULL;
    missing_len = 0;
    close_output();
    discard();
    pending = adopted = NULL;
    free_stream(retired);
    free_stream(live);
    active = retired = live = NULL;
    head = tail = 0;
    xruns = 0;
    if (devices) snd_device_name_free_hint(devices);
    devices = NULL;
}
