/* Foreign-thread and allocation check for the Grid kernel, against the generated header.
   cc -O2 -I DIR blood/sound/abi_test.c DIR/libcadence_sound.a -lm -lpthread -o abi_test && ./abi_test */
#include "cadence_sound.h"
#include <pthread.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

extern void *__libc_malloc(size_t);
extern void *__libc_calloc(size_t, size_t);
extern void *__libc_realloc(void *, size_t);
extern uint32_t cadence_grid_tick_v1(const cadence_sound_Op *, size_t, cadence_sound_Cell *, size_t,
                                     cadence_sound_Gate *, size_t, const cadence_sound_Frame *, size_t,
                                     float *, size_t);

static atomic_ulong heap;
void *malloc(size_t n) { heap++; return __libc_malloc(n); }
void *calloc(size_t n, size_t m) { heap++; return __libc_calloc(n, m); }
void *realloc(void *p, size_t n) { heap++; return __libc_realloc(p, n); }

enum { N = 6, FRAMES = 200000, THREADS = 8 };
static const cadence_sound_Op ops[N] = {
    {.kind = 7, .mode = 1},                                          /* gate */
    {.kind = 8, .a = 1, .p = {0.01f, 0.999f, 0.5f, 0.999f}},         /* envelope */
    {.kind = 5, .mode = 1},                                          /* pink noise */
    {.kind = 4, .mode = 2, .b = 3, .p = {1.f, 0.1f, 0.5f}},          /* saw, noise to phase */
    {.kind = 18, .a = 4, .b = 2, .p = {0.02f, 0.4f, 3.f}},           /* swept filter */
    {.kind = 16, .a = 5, .b = 2},                                    /* amplifier */
};

static void *voice(void *result) {
    cadence_sound_Cell cells[32] = {{0}};
    cadence_sound_Gate gates[32] = {{0}};
    float bus[33] = {0};
    uint32_t hash = 2166136261u, ok = 1;
    cells[2].rng = 1234;
    for (int i = 0; i < FRAMES; i++) {
        cadence_sound_Frame f = {.step = 220.f / 48000.f, .gate = i % 9600 < 6000};
        ok &= (i & 1 ? cadence_grid_run_v1 : cadence_grid_tick_v1)(ops, N, cells, 32, gates, 32, &f, 1, bus, 33);
        uint32_t bits;
        memcpy(&bits, &bus[N], 4);
        hash = (hash ^ bits) * 16777619u;
    }
    *(uint32_t *)result = ok ? hash : 0;
    return 0;
}

int main(void) {
    pthread_t threads[THREADS];
    uint32_t hash[THREADS + 1];
    cadence_sound_Op bad = {.kind = 15, .a = 1};
    if (!cadence_grid_check_v1(ops, N) || cadence_grid_check_v1(&bad, 1) || cadence_grid_check_v1(0, 0)) return 1;
    unsigned long before = heap;
    voice(&hash[THREADS]);
    if (heap != before) return printf("kernel allocated %lu times\n", heap - before), 2;
    for (int i = 0; i < THREADS; i++) pthread_create(&threads[i], 0, voice, &hash[i]);
    for (int i = 0; i < THREADS; i++) pthread_join(threads[i], 0);
    for (int i = 0; i < THREADS; i++)
        if (!hash[i] || hash[i] != hash[THREADS]) return printf("thread %d differs\n", i), 3;
    printf("ok: %d frames, no heap calls; %d foreign threads agree (%08x)\n", FRAMES, THREADS, hash[0]);
    return 0;
}
