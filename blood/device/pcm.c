#define _GNU_SOURCE
#include "cadence_device.h"
#include "renderer.h"
#include <alsa/asoundlib.h>
#include <limits.h>
#include <pthread.h>
#include <stdatomic.h>
#include <stdio.h>
#include <sys/mman.h>
#include <unistd.h>

static pthread_mutex_t gate = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t boundary = PTHREAD_COND_INITIALIZER;
typedef struct { double value; uint64_t track; int32_t op; uint8_t key; } Command;
static Command queue[256];
static size_t queued, dispatched, tracks;
static int rendering, resume, playing;
static double beat;
static float *levels;
static pthread_t output, input;
static CadenceRenderer *live;
static snd_pcm_t *sink, *source;
static unsigned hz, block, channel;
static int running, recording;
static atomic_int quitting, finishing, failed, lost;
static atomic_ulong xruns, recorded;
static _Atomic float level;
static FILE *take, *dest;
static float *review;
static size_t position, length;
static char problem[512], kept[PATH_MAX], cache[PATH_MAX];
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

static int pcm(snd_pcm_t **p, const uint8_t *name, size_t n, int capture) {
    char path[1028] = "plug";
    if (!text(path+4, sizeof path-4, name, n)) return fail("Invalid ALSA device name");
    const char *port = !n ? "default" : !strncmp(path+4,"hw:",3) ? path : path+4;
    int rc = snd_pcm_open(p, port, capture ? SND_PCM_STREAM_CAPTURE : SND_PCM_STREAM_PLAYBACK,
                          SND_PCM_NONBLOCK);
    if (rc < 0) { *p = NULL; return fail(snd_strerror(rc)); }
    rc = snd_pcm_set_params(*p, SND_PCM_FORMAT_FLOAT_LE, SND_PCM_ACCESS_RW_INTERLEAVED,
                            2, hz, 1, (capture ? 1024 : 3*block)*1000000u/hz);
    if (rc < 0) {
        snd_pcm_close(*p);
        *p = NULL;
        return fail(snd_strerror(rc));
    }
    return 1;
}

uint64_t cadence_device_begin(Command *commands, size_t cap) {
    pthread_mutex_lock(&gate);
    if (quitting || !live || cap < queued+2) {
        pthread_mutex_unlock(&gate);
        return 0;
    }
    rendering = 1;
    dispatched = 0;
    if (resume) {
        commands[dispatched++] = (Command){.op = 1, .value = beat};
        commands[dispatched++] = (Command){.op = 0, .value = playing};
        resume = 0;
    }
    memcpy(commands+dispatched, queue, queued*sizeof(Command));
    dispatched += queued;
    for (size_t i = 0; i < queued; i++) {
        if (queue[i].op == 0) playing = queue[i].value != 0;
        if (queue[i].op == 1) beat = queue[i].value;
    }
    queued = 0;
    pthread_cond_broadcast(&boundary);
    pthread_mutex_unlock(&gate);
    return (uintptr_t)live;
}

uint64_t cadence_device_count(void) { return dispatched; }

void cadence_device_render(uint64_t r, float *samples, size_t n) {
    cadence_renderer_render((CadenceRenderer *)(uintptr_t)r, samples, n/2);
}

uint64_t cadence_device_preview(float *samples, size_t n) {
    pthread_mutex_lock(&gate);
    beat = cadence_renderer_beat(live);
    playing = cadence_renderer_playing(live);
    cadence_renderer_meters(live, levels, tracks ? levels+2 : NULL, tracks);
    if (n > length-position) n = length-position;
    if (n) memcpy(samples, review+position, n*sizeof(float));
    position += n;
    rendering = 0;
    pthread_cond_broadcast(&boundary);
    pthread_mutex_unlock(&gate);
    return n;
}

static int recover(snd_pcm_t *p, int rc) {
    if (rc == -EAGAIN) return snd_pcm_wait(p, 20) >= 0;
    if (rc == -EINTR) return 1;
    xruns++;
    return rc == -EPIPE && snd_pcm_prepare(p) >= 0;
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

int32_t cadence_device_submit(const float *samples, size_t n) {
    size_t offset = 0;
    while (sink && !lost && !quitting && offset < n) {
        snd_pcm_sframes_t rc = snd_pcm_writei(sink, samples+offset, (n-offset)/2);
        if (rc > 0) offset += 2*rc;
        else if (!recover(sink, rc ? (int)rc : -EAGAIN)) lost = 1;
    }
    if (!quitting && (!sink || lost || snd_pcm_type(sink) == SND_PCM_TYPE_NULL ||
                      snd_pcm_type(sink) == SND_PCM_TYPE_FILE)) pace(n/2);
    return !quitting;
}

static void *output_thread(void *arg) {
    (void)arg;
    cadence_device_output_loop(block);
    pthread_mutex_lock(&gate);
    if (!quitting) lost = 1;
    rendering = 0;
    pthread_cond_broadcast(&boundary);
    pthread_mutex_unlock(&gate);
    return NULL;
}

static void close_output(void) {
    quitting = 1;
    if (running) pthread_join(output, NULL);
    running = 0;
    if (sink) { snd_pcm_drop(sink); snd_pcm_close(sink); sink = NULL; }
}

static CadenceRenderer *prepare(const uint8_t *json, size_t n, const uint8_t *media, size_t m,
                                uint32_t rate, int offline) {
    char dir[PATH_MAX];
    if (!text(dir, sizeof dir, media, m) || (m && *dir != '/')) {
        fail("Invalid media directory");
        return NULL;
    }
    fail("Could not prepare project audio");
    return cadence_renderer_new_with_cache(json, n, m ? dir : NULL, *cache ? cache : NULL,
                                           rate, offline, problem, sizeof problem);
}

int32_t cadence_device_load(const uint8_t *json, size_t n, const uint8_t *media, size_t m,
                            uint32_t rate, uint32_t frames, const uint8_t *name, size_t count, int32_t mode) {
    CadenceRenderer *next = prepare(json, n, media, m, rate, 0);
    if (!next) return -1;
    if (mode && take) { cadence_renderer_free(next); return fail("Finish the take first"); }
    size_t count_tracks = cadence_renderer_tracks(next);
    float *buffer = calloc(count_tracks+1, 2*sizeof(float));
    if (!buffer) { cadence_renderer_free(next); return fail("Cannot allocate meters"); }
    if (mode) close_output();
    pthread_mutex_lock(&gate);
    while (rendering) pthread_cond_wait(&boundary, &gate);
    CadenceRenderer *old = live;
    float *prior = levels;
    levels = buffer;
    tracks = count_tracks;
    resume = old != NULL;
    live = next;
    pthread_mutex_unlock(&gate);
    free(prior);
    if (old) cadence_renderer_free(old);
    if (!mode) return 1;
    hz = rate;
    block = frames;
    lost = quitting = 0;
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

void cadence_device_control(int32_t op, double value, uint64_t track, uint8_t key) {
    pthread_mutex_lock(&gate);
    while (queued == 256 && running && !lost) pthread_cond_wait(&boundary, &gate);
    if (running && queued < 256) queue[queued++] = (Command){value, track, op, key};
    if (op == 2) position = length;
    pthread_mutex_unlock(&gate);
}

uint64_t cadence_device_tracks(void) { return tracks; }

void cadence_device_snapshot(double *info, size_t count, float *meters, size_t n) {
    if (count < 8 || n < 2) return;
    pthread_mutex_lock(&gate);
    if (live && n == 2+2*tracks) {
        info[0] = beat;
        info[1] = playing;
        for (size_t i = 0; i < queued; i++) {
            if (queue[i].op == 0) info[1] = queue[i].value;
            if (queue[i].op == 1) info[0] = queue[i].value;
        }
        memcpy(meters, levels, n*sizeof(float));
    }
    info[2] = xruns;
    info[3] = lost;
    info[4] = hz ? (double)recorded/hz : 0;
    info[5] = level;
    info[6] = position < length;
    info[7] = failed;
    pthread_mutex_unlock(&gate);
}

int32_t cadence_device_read(float *samples, size_t n) {
    while (!finishing) {
        snd_pcm_sframes_t rc = snd_pcm_readi(source, samples, n/2);
        if (rc > 0) {
            if (snd_pcm_type(source) == SND_PCM_TYPE_NULL || snd_pcm_type(source) == SND_PCM_TYPE_FILE) pace(rc);
            return (int32_t)rc;
        }
        if (rc == -EPIPE || !recover(source, rc ? (int)rc : -EAGAIN)) return -1;
    }
    return 0;
}

int32_t cadence_device_store(const float *samples, size_t n, float peak) {
    if (recorded+n/2 > 715827876 || fwrite(samples, sizeof(float), n, take) != n) return 0;
    recorded += n/2;
    level = peak;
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
    pthread_mutex_lock(&gate);
    if (review) munmap(review, length*sizeof(float));
    review = NULL;
    length = position = 0;
    pthread_mutex_unlock(&gate);
    if (take) fclose(take);
    take = NULL;
    recorded = failed = 0;
    level = 0;
}

int32_t cadence_device_take(int32_t op, const uint8_t *name, size_t n, uint32_t side) {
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
        pthread_mutex_lock(&gate);
        review = p;
        position = length = recorded*2;
        pthread_mutex_unlock(&gate);
    } else if (op == 2) {
        if (!review) return fail("Stop recording first");
        pthread_mutex_lock(&gate);
        position = position < length ? length : 0;
        pthread_mutex_unlock(&gate);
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
                              const uint8_t *path, size_t size, uint32_t rate, int32_t capture) {
    char target[PATH_MAX], tmp[PATH_MAX];
    if (!size || !text(target,sizeof target,path,size)) return fail("Invalid WAV destination");
    CadenceRenderer *r = NULL;
    if (capture) {
        if (!review || fseek(take,0,SEEK_SET)) return fail("No take ready to keep");
        rate = hz;
    } else {
        r = prepare(json,n,media,m,rate,1);
        if (!r) return -1;
    }
    int ok = 0;
    int len = snprintf(tmp,sizeof tmp,"%s%s",target,capture ? "/take-XXXXXX.wav" : ".XXXXXX");
    int fd = len > 0 && len < (int)sizeof tmp ? mkstemps(tmp,capture ? 4 : 0) : -1;
    if (fd >= 0) {
        dest = fdopen(fd,"wb");
        if (dest) {
            ok = cadence_device_wave((uintptr_t)r,rate,r ? cadence_renderer_frames(r) : recorded);
            if (fflush(dest) || fsync(fd)) ok = 0;
            if (fclose(dest)) ok = 0;
            dest = NULL;
        } else close(fd);
        if (ok == 1 && !capture && rename(tmp,target)) ok = 0;
        if (ok != 1) unlink(tmp);
        else if (capture) strcpy(kept,tmp);
    }
    if (r) cadence_renderer_free(r);
    return ok == 1 ? 1 : fail(ok < 0 ? "Invalid length or sample rate for RIFF WAV" : "Cannot write WAV file");
}

void cadence_device_stop(void) {
    close_output();
    discard();
    if (live) cadence_renderer_free(live);
    live = NULL;
    free(levels);
    levels = NULL;
    tracks = queued = playing = 0;
    beat = 0;
    xruns = 0;
    if (devices) snd_device_name_free_hint(devices);
    devices = NULL;
}
