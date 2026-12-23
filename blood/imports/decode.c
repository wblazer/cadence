#include <stddef.h>
#include <stdint.h>
#include <unistd.h>

typedef struct SNDFILE_tag SNDFILE;
typedef struct {
    int64_t frames;
    int samplerate, channels, format, sections, seekable;
} SF_INFO;
extern SNDFILE *sf_open_fd(int, int, SF_INFO *, int);
extern int64_t sf_readf_float(SNDFILE *, float *, int64_t);
extern int sf_error(SNDFILE *);
extern int sf_close(SNDFILE *);

uint64_t cadence_imports_decoder(int fd, int64_t *info, size_t len) {
    if (len < 5) return 0;
    SF_INFO spec = {0};
    SNDFILE *file = sf_open_fd(fd, 0x10, &spec, 0);
    if (!file) return 0;
    info[0] = spec.frames;
    info[1] = spec.samplerate;
    info[2] = spec.channels;
    info[3] = spec.format;
    info[4] = spec.sections;
    return (uintptr_t)file;
}

int64_t cadence_imports_decode(uint64_t handle, uint8_t *data, size_t bytes, uint64_t frames) {
    if (frames > bytes / (2 * sizeof(float))) return -1;
    SNDFILE *file = (SNDFILE *)(uintptr_t)handle;
    int64_t got = sf_readf_float(file, (float *)data, frames);
    return sf_error(file) ? -1 : got;
}

void cadence_imports_close(uint64_t handle) {
    sf_close((SNDFILE *)(uintptr_t)handle);
}

int64_t cadence_imports_pread(int fd, uint64_t at, uint8_t *data, size_t bytes) {
    return pread(fd, data, bytes, at);
}
