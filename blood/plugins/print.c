#include "renderer.h"
#include <limits.h>
#include <stdint.h>
#include <string.h>

static int path(char *out, const uint8_t *raw, size_t n) {
    if (n >= PATH_MAX || memchr(raw,0,n)) return 0;
    if (n) memcpy(out,raw,n);
    out[n] = 0;
    return 1;
}

uint64_t cadence_plugins_renderer(const uint8_t *json, size_t len, const uint8_t *media, size_t m,
                                  const uint8_t *cache, size_t c, uint32_t rate, uint8_t *error, size_t cap) {
    char dir[PATH_MAX], root[PATH_MAX];
    if (!path(dir,media,m) || !path(root,cache,c)) return 0;
    return (uintptr_t)cadence_renderer_new_with_cache(json,len,dir,root,rate,1,(char *)error,cap);
}
int cadence_plugins_isolate(uint64_t h, uint64_t id) {
    return cadence_renderer_isolate((CadenceRenderer *)h,id);
}
void cadence_plugins_play(uint64_t h) { cadence_renderer_play((CadenceRenderer *)h,1); }
void cadence_plugins_free(uint64_t h) { cadence_renderer_free((CadenceRenderer *)h); }
int cadence_plugins_render(uint64_t h, uint8_t *pcm, size_t n) {
    float block[8192];
    if (n % 8 || n > sizeof block) return -1;
    cadence_renderer_render((CadenceRenderer *)h,block,n/8);
    if (cadence_renderer_failed((CadenceRenderer *)h)) return -1;
    memcpy(pcm,block,n);
    return 0;
}
