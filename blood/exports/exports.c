#define _GNU_SOURCE
#include "renderer.h"
#include <errno.h>
#include <fcntl.h>
#include <limits.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/random.h>
#include <sys/resource.h>
#include <sys/stat.h>
#include <sys/statvfs.h>
#include <unistd.h>

typedef struct SNDFILE_tag SNDFILE;
typedef struct {
    int64_t frames;
    int samplerate, channels, format, sections, seekable;
} SF_INFO;
extern SNDFILE *sf_open_fd(int, int, SF_INFO *, int);
extern int sf_command(SNDFILE *, int, void *, int);
extern int64_t sf_writef_int(SNDFILE *, const int *, int64_t);
extern int64_t sf_readf_int(SNDFILE *, int *, int64_t);
extern int sf_error(SNDFILE *);
extern int sf_close(SNDFILE *);

typedef struct {
    int dir, fd;
    char name[NAME_MAX + 1], tmp[48];
} Output;

static int text(char *dest, size_t limit, const uint8_t *s, size_t n) {
    if (n >= limit || (n && memchr(s, 0, n))) return 0;
    if (n) memcpy(dest, s, n);
    dest[n] = 0;
    return 1;
}

static int destination(Output *out, int replace) {
    struct stat st;
    if (fstatat(out->dir, out->name, &st, AT_SYMLINK_NOFOLLOW)) return errno == ENOENT ? 0 : -1;
    if (!S_ISREG(st.st_mode)) return -1;
    return replace ? 0 : -2;
}

int64_t cadence_exports_create(const uint8_t *path, size_t len, int replace) {
    char copy[PATH_MAX];
    uint64_t salt;
    if (!text(copy, sizeof copy, path, len) || copy[0] != '/' ||
        getrandom(&salt, sizeof salt, 0) != sizeof salt) return -1;
    char *base = strrchr(copy, '/') + 1;
    if (!*base || strlen(base) > NAME_MAX) return -1;
    Output *out = calloc(1, sizeof *out);
    if (!out) return -1;
    int error = -1;
    strcpy(out->name, base);
    *base = 0;
    int flags = O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC | O_PATH;
    out->dir = open("/", flags);
    char *dirs = copy, *part;
    while ((part = strsep(&dirs, "/"))) {
        if (!*part || !strcmp(part, ".")) continue;
        if (!strcmp(part, "..")) goto fail;
        int next = openat(out->dir, part, flags);
        if (next < 0) goto fail;
        close(out->dir);
        out->dir = next;
    }
    error = destination(out, replace);
    if (error) goto fail;
    snprintf(out->tmp, sizeof out->tmp, ".cadence-%016llx", (unsigned long long)salt);
    out->fd = openat(out->dir, out->tmp, O_CREAT | O_EXCL | O_CLOEXEC | O_RDWR, 0600);
    if (out->fd >= 0) return (intptr_t)out;
    error = -1;
fail:
    close(out->dir);
    free(out);
    return error;
}

int cadence_exports_write(uint64_t handle, uint64_t offset, const uint8_t *data, size_t n) {
    Output *out = (Output *)(uintptr_t)handle;
    while (n) {
        ssize_t wrote = pwrite(out->fd, data, n, offset);
        if (wrote < 0 && errno == EINTR) continue;
        if (wrote <= 0) return 0;
        offset += wrote;
        data += wrote;
        n -= wrote;
    }
    return 1;
}

int64_t cadence_exports_available(uint64_t handle) {
    Output *out = (Output *)(uintptr_t)handle;
    struct statvfs stats;
    if (fstatvfs(out->fd, &stats)) return -1;
    return stats.f_bavail > INT64_MAX / (stats.f_frsize ?: 1) ? INT64_MAX :
           (int64_t)(stats.f_bavail * stats.f_frsize);
}

int64_t cadence_exports_header(uint64_t handle, uint8_t *bytes, size_t n) {
    Output *out = (Output *)(uintptr_t)handle;
    struct stat st;
    if (fstat(out->fd, &st) || pread(out->fd, bytes, n, 0) != (ssize_t)n) return -1;
    return st.st_size;
}

int64_t cadence_exports_limit(void) {
    struct rlimit limit;
    if (getrlimit(RLIMIT_FSIZE, &limit) || limit.rlim_cur > INT64_MAX) return -1;
    return limit.rlim_cur;
}

int64_t cadence_exports_finish(uint64_t handle, int commit, int replace) {
    Output *out = (Output *)(uintptr_t)handle;
    struct stat st, tmp;
    int ok = commit && !fsync(out->fd) && !fstat(out->fd, &st) && st.st_size > 0 &&
             !fstatat(out->dir, out->tmp, &tmp, AT_SYMLINK_NOFOLLOW) &&
             tmp.st_ino == st.st_ino && tmp.st_dev == st.st_dev;
    if (close(out->fd)) ok = 0;
    int error = ok ? destination(out, replace) : -1;
    if (!error && renameat2(out->dir, out->tmp, out->dir, out->name, replace ? 0 : RENAME_NOREPLACE))
        error = errno == EEXIST ? -2 : -1;
    if (error) unlinkat(out->dir, out->tmp, 0);
    close(out->dir);
    free(out);
    return error ? error : st.st_size;
}

uint64_t cadence_exports_renderer(const uint8_t *project, size_t n, const uint8_t *media, size_t m,
                                  const uint8_t *cache, size_t c, uint32_t rate) {
    char folder[PATH_MAX], library[PATH_MAX], error[512];
    if (!text(folder, sizeof folder, media, m) || !text(library, sizeof library, cache, c)) return 0;
    return (uintptr_t)cadence_renderer_new_with_cache(project, n, m ? folder : NULL, c ? library : NULL,
                                                      rate, 1, error, sizeof error);
}

void cadence_exports_free(uint64_t r) { cadence_renderer_free((CadenceRenderer *)(uintptr_t)r); }
uint64_t cadence_exports_play(uint64_t r, uint64_t skip) {
    return cadence_renderer_begin_pass((CadenceRenderer *)(uintptr_t)r, skip);
}
uint64_t cadence_exports_release(uint64_t r, double end) {
    return cadence_renderer_release_at((CadenceRenderer *)(uintptr_t)r, end);
}
int cadence_exports_failed(uint64_t r) { return cadence_renderer_failed((CadenceRenderer *)(uintptr_t)r); }
int cadence_exports_render(uint64_t r, float *samples, size_t n) {
    cadence_renderer_render((CadenceRenderer *)(uintptr_t)r, samples, n / 2);
    return !cadence_exports_failed(r);
}

int cadence_exports_taps(uint64_t r, float *channels, size_t n, float *wet, size_t m) {
    CadenceRenderer *renderer = (CadenceRenderer *)(uintptr_t)r;
    if (n != cadence_renderer_tracks(renderer) * 2 || m != 4) return 0;
    cadence_renderer_last(renderer, channels, NULL, n / 2);
    cadence_renderer_returns(renderer, wet);
    return 1;
}

uint64_t cadence_exports_flac(uint64_t handle, int rate, int writing) {
    Output *out = (Output *)(uintptr_t)handle;
    SF_INFO info = { .samplerate = rate, .channels = 2, .format = 0x170003 };
    if (lseek(out->fd, 0, SEEK_SET)) return 0;
    SNDFILE *file = sf_open_fd(out->fd, writing ? 0x20 : 0x10, &info, 0);
    if (file && (info.channels != 2 || info.samplerate != rate || info.format != 0x170003)) {
        sf_close(file);
        return 0;
    }
    return (uintptr_t)file;
}

uint64_t cadence_exports_mp3(uint64_t handle, int rate, int writing, uint64_t frames) {
    enum { LAYER_III = 0x230082, SET_COMPRESSION_LEVEL = 0x1301,
           GET_BITRATE_MODE = 0x1304, SET_BITRATE_MODE = 0x1305, CBR = 0 };
    Output *out = (Output *)(uintptr_t)handle;
    SF_INFO info = { .samplerate = rate, .channels = 2, .format = LAYER_III };
    if (lseek(out->fd, 0, SEEK_SET)) return 0;
    SNDFILE *file = sf_open_fd(out->fd, writing ? 0x20 : 0x10, &info, 0);
    if (!file) return 0;
    int ok = info.channels == 2 && info.samplerate == rate && info.format == LAYER_III;
    if (writing) {
        int mode = CBR;
        double compression = 0.0;
        ok = ok && sf_command(file, SET_BITRATE_MODE, &mode, sizeof mode) == CBR &&
             sf_command(file, SET_COMPRESSION_LEVEL, &compression, sizeof compression) == 1;
    } else {
        ok = ok && info.frames == (int64_t)frames && sf_command(file, GET_BITRATE_MODE, NULL, 0) == CBR;
    }
    if (!ok || sf_error(file)) {
        sf_close(file);
        return 0;
    }
    return (uintptr_t)file;
}

int cadence_exports_encode(uint64_t handle, const int *data, size_t n) {
    SNDFILE *file = (SNDFILE *)(uintptr_t)handle;
    return sf_writef_int(file, data, n / 2) == (int64_t)(n / 2) && !sf_error(file);
}
int cadence_exports_decode(uint64_t handle, int *data, size_t n) {
    SNDFILE *file = (SNDFILE *)(uintptr_t)handle;
    return sf_readf_int(file, data, n / 2) == (int64_t)(n / 2) && !sf_error(file);
}
int cadence_exports_close(uint64_t handle) { return sf_close((SNDFILE *)(uintptr_t)handle); }
