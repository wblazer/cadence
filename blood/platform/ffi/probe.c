#include <stdint.h>
#include <string.h>

static int pending;

int32_t probe_open(void) {
    pending = 0;
    return 1;
}

int32_t probe_send(const uint8_t *src, size_t len) {
    static const char request[] = "{\"action\":\"ping\"}";
    pending = len == sizeof(request) - 1 && !memcmp(src, request, len);
    return pending;
}

int32_t probe_poll(uint8_t *dst, size_t cap) {
    if (!pending) return 0;
    if (cap < 4) return -4;
    memcpy(dst, "2048", 4);
    pending = 0;
    return 4;
}

void probe_close(void) {
    pending = 0;
}
