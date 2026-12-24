#include "../pcm.c"
#include <assert.h>
#include <math.h>

static uint8_t *project;
static size_t bytes;
static unsigned tick;
static float previous[2];
static float extra[] = {0.125f,-0.25f};

static int load(int mode) {
    return cadence_device_load(project,bytes,NULL,0,hz,32,NULL,0,mode);
}

int32_t __wrap_cadence_device_render(uint64_t handle, float *samples, size_t n) {
    assert(handle && n == 64);
    for (size_t i = 0; i < n; i += 2) {
        samples[i] = tick >= 512 ? 0 : 0.625f;
        samples[i+1] = tick >= 512 ? 0 : -0.125f;
    }
    if (tick == 511) samples[n-1] = 0.625f;
    return 1;
}

int32_t __wrap_cadence_device_submit(const float *samples, size_t n) {
    assert(n == 64);
    if (tick == 576) return 0;
    for (size_t i = 0; i < n; i += 2) {
        float l = samples[i], r = samples[i+1];
        if (tick == 160 && i == 0) {
            assert(l == 0.375f && r == 0);
            review = NULL;
            l = r = 0.25f;
        }
        if (tick && tick < 511) {
            assert(fabsf(l-previous[0]) < 0.005f);
            assert(fabsf(r-previous[1]) < 0.005f);
        }
        previous[0] = l;
        previous[1] = r;
        if (tick < 64 || tick == 447) assert(l == 0.625f && r == -0.125f);
        if (tick == 127 || tick == 191) assert(l == 0.25f && r == l);
        if (tick == 255) assert(l == 0.375f && r == l);
        if (tick == 319) assert(fabsf(l) < 0.01f && r == l);
        if (tick == 511 && i == n-2) assert(l > 0.01f && r == l);
        if (tick >= 512) assert(l == 0 && r == 0);
    }
    ++tick;
    if (tick == 64) cadence_device_monitor(1);
    if (tick == 128) {
        assert(load(0) == 1 && cadence_device_listen_mode() == 1);
        assert(cadence_device_load((const uint8_t *)"!",1,NULL,0,hz,32,NULL,0,-1) < 0);
        assert(cadence_device_listen_mode() == 1);
    }
    if (tick == 160) {
        position = 0;
        length = 2;
        review = extra;
    }
    if (tick == 192) cadence_device_monitor(2);
    if (tick == 256 || tick == 448) cadence_device_monitor(3);
    if (tick >= 320 && tick < 384) cadence_device_monitor(tick % 4);
    if (tick == 384) cadence_device_monitor(0);
    if (tick == 512) {
        assert(load(-1) == 1 && cadence_device_listen_mode() == 0);
        cadence_device_monitor(3);
    }
    return tick < 576;
}

int main(int argc, char **argv) {
    assert(argc == 2);
    FILE *f = fopen(argv[1],"rb");
    assert(f && !fseek(f,0,SEEK_END));
    bytes = ftell(f);
    rewind(f);
    project = malloc(bytes);
    assert(project && fread(project,1,bytes,f) == bytes);
    fclose(f);
    unsigned rates[] = {44100,48000,96000,192000};
    for (unsigned i = 0; i < 4; ++i) {
        hz = rates[i];
        quitting = tick = 0;
        assert(load(-1) == 1);
        assert(cadence_device_output_loop(32,hz) == 0 && tick == 576);
        assert(head == tail && load(2) == 1 && cadence_device_listen_mode() == 0);
        cadence_device_stop();
        printf("%u Hz monitor OK\n",hz);
    }
    free(project);
}
