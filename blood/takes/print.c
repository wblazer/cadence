#include "renderer.h"

int32_t cadence_takes_comp(uintptr_t handle, uint64_t clip, uint64_t offset, uint8_t *bytes, size_t n) {
    CadenceRenderer *r = (CadenceRenderer *)handle;
    if (!r || n % (2 * sizeof(float))) return 0;
    return cadence_renderer_comp(r, clip, offset, (float *)bytes, n / (2 * sizeof(float)))
        && !cadence_renderer_failed(r);
}
