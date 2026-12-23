#include "../pcm.c"
#include <assert.h>

int main(int argc, char **argv) {
    assert(argc == 2 && getenv("ALSA_CONFIG_PATH"));
    FILE *f = fopen(argv[1],"rb");
    assert(f && !fseek(f,0,SEEK_END));
    long n = ftell(f);
    assert(n > 0);
    rewind(f);
    uint8_t *json = malloc(n);
    assert(json && fread(json,1,n,f) == (size_t)n);
    fclose(f);
    assert(cadence_device_load(json,n,NULL,0,48000,256,(const uint8_t *)"monitor",7,1) == 1);
    cadence_device_control(0,1,0,0);
    usleep(150000);
    size_t count = cadence_device_tracks();
    float *meters = calloc(2+2*count,sizeof(float));
    double info[8] = {0};
    assert(meters);
    cadence_device_snapshot(info,8,meters,2+2*count);
    assert(info[0] > 0 && info[1] && !info[3]);
    assert(cadence_device_load(json,n,NULL,0,48000,256,NULL,0,0) == 1);
    usleep(100000);
    assert(cadence_device_load(json,n,NULL,0,48000,256,NULL,0,1) == 1);
    assert(cadence_device_take(0,NULL,0,0) == 1);
    usleep(120000);
    assert(cadence_device_take(1,NULL,0,0) == 1);
    assert(cadence_device_take(2,NULL,0,0) == 1);
    usleep(30000);
    assert(cadence_device_export(NULL,0,NULL,0,(const uint8_t *)".",1,0,1,0,0,0,0) == 1);
    assert(cadence_device_take(3,NULL,0,0) == 1);
    assert(cadence_device_export(json,n,NULL,0,(const uint8_t *)"mix.wav",7,48000,0,0,0,0,0) == 1);
    assert(cadence_device_export(json,n,NULL,0,(const uint8_t *)"mix.wav",7,48000,0,0,64,0,0) < 0);
    assert(cadence_device_export(json,n,NULL,0,(const uint8_t *)"cut.wav",7,48000,0,97,557,0,1) == 1);
    cadence_device_stop();
    free(meters);
    free(json);
    return 0;
}
