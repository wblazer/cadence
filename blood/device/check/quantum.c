#include "../pcm.c"
#include <assert.h>

static snd_pcm_sframes_t downstream;
static int configs, prepares, reject, capture, prepare_error;

snd_pcm_stream_t snd_pcm_stream(snd_pcm_t *p) {
    return capture ? SND_PCM_STREAM_CAPTURE : SND_PCM_STREAM_PLAYBACK;
}
snd_pcm_type_t snd_pcm_type(snd_pcm_t *p) { return SND_PCM_TYPE_IOPLUG; }
int snd_pcm_wait(snd_pcm_t *p, int timeout) { return -EPIPE; }
int snd_pcm_prepare(snd_pcm_t *p) { prepares++; return prepare_error; }
int snd_pcm_delay(snd_pcm_t *p, snd_pcm_sframes_t *delay) { *delay = downstream; return 0; }
int snd_pcm_get_params(snd_pcm_t *p, snd_pcm_uframes_t *buffer, snd_pcm_uframes_t *period) {
    *buffer = 3*block;
    *period = *buffer/4;
    return 0;
}
int snd_pcm_drop(snd_pcm_t *p) { return 0; }
int snd_pcm_hw_free(snd_pcm_t *p) { return 0; }
int snd_pcm_set_params(snd_pcm_t *p, snd_pcm_format_t format, snd_pcm_access_t access,
                       unsigned channels, unsigned rate, int resample, unsigned latency) {
    assert(format == SND_PCM_FORMAT_FLOAT_LE && access == SND_PCM_ACCESS_RW_INTERLEAVED);
    assert(channels == 2 && rate == 48000 && resample);
    assert(latency == (configs ? 16000 : 32000));
    return configs++ ? 0 : reject;
}

int main(int argc, char **argv) {
    if (argc > 1) reject = -atoi(argv[1]);
    hz = 48000;
    block = 256;
    downstream = 1024;
    capture = 1;
    assert(!recover(NULL, -EPIPE) && !prepares && !xruns);
    capture = 0;
    assert(!recover(NULL, -ENODEV) && !prepares && !xruns);
    prepare_error = -EIO;
    assert(!recover(NULL, -EPIPE) && !configs && xruns == 1);
    prepare_error = 0;
    block = 512;
    assert(recover(NULL, -EPIPE) && !configs);
    block = 256;
    downstream = 256;
    assert(recover(NULL, -EPIPE) && !configs);
    downstream = 1024;
    assert(recover(NULL, -EAGAIN) == (!reject || reject == -EINVAL));
    assert(configs == (reject == -EINVAL ? 2 : 1) && block == 256 && xruns == 4);
    if (!reject || reject == -EINVAL) {
        assert(recover(NULL, -EPIPE) && xruns == 5);
        assert(configs == (reject == -EINVAL ? 2 : 1));
    }
    puts("Playback buffer recovery passed");
}
