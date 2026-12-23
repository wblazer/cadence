#include "renderer.h"
#include <sys/stat.h>
#include <unistd.h>

int32_t cadence_takes_mode(int32_t fd) {
    struct stat st;
    if (fstat(fd, &st) || st.st_uid != geteuid()) return -1;
    return st.st_mode & 0777;
}

int64_t cadence_takes_write_at(int32_t fd, uint64_t offset, const uint8_t *bytes, size_t n) {
    return pwrite(fd, bytes, n, (off_t)offset);
}

int32_t cadence_takes_comp(uintptr_t handle, uint64_t clip, uint64_t offset, uint8_t *bytes, size_t n) {
    CadenceRenderer *r = (CadenceRenderer *)handle;
    if (!r || n % (2 * sizeof(float))) return 0;
    return cadence_renderer_comp(r, clip, offset, (float *)bytes, n / (2 * sizeof(float)))
        && !cadence_renderer_failed(r);
}
