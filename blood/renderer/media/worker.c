#define _POSIX_C_SOURCE 200809L
#include <errno.h>
#include <pthread.h>
#include <stdatomic.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <unistd.h>

_Static_assert(ATOMIC_INT_LOCK_FREE == 2, "lock-free media mailboxes required");

extern int32_t cadence_audio_file_unchanged(int32_t fd, const uint64_t *stamp, size_t count);

typedef struct MediaFile {
    int fd;
    uint64_t stamp[4];
} MediaFile;

typedef struct {
    atomic_int state;
    MediaFile *file;
    off_t offset;
    size_t length;
    unsigned char *bytes;
} Request;

typedef struct {
    pthread_t thread;
    atomic_int quit;
    MediaFile *files;
    size_t used, capacity;
    size_t count, width;
    Request requests[];
} Reader;

static int fetch_bytes(Request *request) {
    MediaFile *f = request->file;
    if (!cadence_audio_file_unchanged(f->fd, f->stamp, 4)) return -1;
    size_t n = 0;
    while (n < request->length) {
        ssize_t used = pread(f->fd, request->bytes + n, request->length - n, request->offset + n);
        if (used < 0 && errno == EINTR) continue;
        if (used <= 0) return -1;
        n += (size_t)used;
    }
    return cadence_audio_file_unchanged(f->fd, f->stamp, 4) ? 2 : -1;
}

static void *read_thread(void *arg) {
    Reader *r = arg;
    while (!atomic_load_explicit(&r->quit, memory_order_relaxed)) {
        int active = 0;
        for (size_t i = 0; i < r->count; i++) {
            Request *req = &r->requests[i];
            if (atomic_load_explicit(&req->state, memory_order_acquire) != 1) continue;
            atomic_store_explicit(&req->state, fetch_bytes(req), memory_order_release);
            active = 1;
        }
        if (!active) nanosleep(&(struct timespec){ .tv_nsec = 500000 }, NULL);
    }
    return NULL;
}

uintptr_t cadence_audio_reader_new(size_t count, size_t width) {
    if (!count || !width || count > 4096 || width > 1048576) return 0;
    Reader *r = calloc(1, sizeof(*r) + count * sizeof(Request));
    if (!r) return 0;
    unsigned char *memory = malloc(count * width);
    if (!memory) { free(r); return 0; }
    r->width = width;
    r->count = count;
    atomic_init(&r->quit, 0);
    for (size_t i = 0; i < count; i++) {
        r->requests[i].bytes = memory + i * width;
        atomic_init(&r->requests[i].state, 0);
    }
    if (pthread_create(&r->thread, NULL, read_thread, r)) { free(memory); free(r); return 0; }
    return (uintptr_t)r;
}

void cadence_audio_reader_free(uintptr_t reader) {
    Reader *r = (Reader *)reader;
    if (!r) return;
    atomic_store_explicit(&r->quit, 1, memory_order_relaxed);
    pthread_join(r->thread, NULL);
    for (size_t i = 0; i < r->used; ++i) close(r->files[i].fd);
    free(r->files);
    free(r->requests[0].bytes);
    free(r);
}

int cadence_audio_reader_prime(uintptr_t reader) {
    Reader *r = (Reader *)reader;
    for (unsigned attempt = 0; attempt < 20000; attempt++) {
        int busy = 0;
        for (size_t i = 0; i < r->count; i++) {
            int state = atomic_load_explicit(&r->requests[i].state, memory_order_acquire);
            if (state < 0) return 0;
            if (state == 1) busy = 1;
        }
        if (!busy) return 1;
        nanosleep(&(struct timespec){ .tv_nsec = 250000 }, NULL);
    }
    return 0;
}

uintptr_t cadence_audio_reader_attach(uintptr_t reader, int32_t fd, const uint64_t *stamp, size_t count) {
    Reader *r = (Reader *)reader;
    if (!r || count != 4) return 0;
    if (r->used == r->capacity) {
        size_t n = r->capacity ? r->capacity * 2 : 8;
        if (n > SIZE_MAX / sizeof(MediaFile) || n < r->capacity) return 0;
        MediaFile *files = realloc(r->files, n * sizeof(*files));
        if (!files) return 0;
        r->files = files;
        r->capacity = n;
    }
    MediaFile *file = &r->files[r->used++];
    file->fd = fd;
    memcpy(file->stamp, stamp, sizeof(file->stamp));
    return r->used;
}

int cadence_audio_reader_match(uintptr_t first, uintptr_t second) {
    const Reader *a = (Reader *)first, *b = (Reader *)second;
    if (!a || !b) return a == b;
    if (a->used != b->used || a->width != b->width || a->count != b->count) return 0;
    for (size_t i = 0; i < a->used; ++i)
        if (memcmp(a->files[i].stamp, b->files[i].stamp, sizeof(a->files[i].stamp))) return 0;
    return 1;
}

int32_t cadence_audio_reader_request(uintptr_t reader, uint64_t slot, uintptr_t file, uint64_t offset, uint64_t length) {
    Reader *r = (Reader *)reader;
    if (!r || slot >= r->count || !file || file > r->used || !length || length > r->width) return 0;
    Request *req = &r->requests[slot];
    if (atomic_load_explicit(&req->state, memory_order_acquire) == 1) return 0;
    req->file = &r->files[file - 1];
    req->offset = offset;
    req->length = length;
    atomic_store_explicit(&req->state, 1, memory_order_release);
    return 1;
}

int32_t cadence_audio_reader_status(uintptr_t reader, uint64_t slot) {
    Reader *r = (Reader *)reader;
    if (!r || slot >= r->count) return -1;
    return atomic_load_explicit(&r->requests[slot].state, memory_order_acquire);
}

int32_t cadence_audio_reader_receive(uintptr_t reader, uint64_t slot, float *out, size_t samples) {
    Reader *r = (Reader *)reader;
    if (!r || slot >= r->count) return -1;
    Request *req = &r->requests[slot];
    int status = atomic_load_explicit(&req->state, memory_order_acquire);
    if (status == 1) return 0;
    if (status != 2 || req->length != samples * sizeof(float)) return -1;
    memcpy(out, req->bytes, req->length);
    return 1;
}
