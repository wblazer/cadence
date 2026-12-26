#ifndef CADENCE_RENDERER_H
#define CADENCE_RENDERER_H
#include <stddef.h>
#include <stdint.h>

typedef struct CadenceRenderer CadenceRenderer;

int cadence_media_load_pcm(const char *media_dir, const char *cache_dir,
                           const uint8_t *disk_json, size_t disk_len, uint32_t sr,
                           float *stereo, size_t frames);

CadenceRenderer *cadence_renderer_new(const uint8_t *json, size_t len, const char *media_dir,
                                      uint32_t sample_rate, int offline, char *error, size_t cap);
CadenceRenderer *cadence_renderer_new_with_cache(const uint8_t *json, size_t len, const char *media_dir,
                                                 const char *cache_dir, uint32_t sample_rate,
                                                 int offline, char *error, size_t cap);
CadenceRenderer *cadence_renderer_new_with_missing(const uint8_t *json, size_t len, const char *media_dir,
                                                   const char *cache_dir, const uint8_t *missing, size_t missing_len,
                                                   uint32_t sample_rate, int offline, char *error, size_t cap);
void cadence_renderer_free(CadenceRenderer *r);
int cadence_renderer_plan_edit(const CadenceRenderer *old, CadenceRenderer *next);
int cadence_renderer_apply_edit(CadenceRenderer *old, CadenceRenderer *next);
uint64_t cadence_renderer_frames(const CadenceRenderer *r);
uint64_t cadence_renderer_release_at(CadenceRenderer *r, double end_beat);
size_t cadence_renderer_tracks(const CadenceRenderer *r);
void cadence_renderer_seek(CadenceRenderer *r, double beat);
void cadence_renderer_play(CadenceRenderer *r, int playing);
uint64_t cadence_renderer_begin_pass(CadenceRenderer *r, uint64_t start_frame);
size_t cadence_renderer_replayed(const CadenceRenderer *r);
void cadence_renderer_forget(void);
void cadence_renderer_reuse_limit(size_t bytes);
void cadence_renderer_panic(CadenceRenderer *r);
void cadence_renderer_note(CadenceRenderer *r, uint64_t track, uint8_t key, float velocity);
void cadence_renderer_expression(CadenceRenderer *r, uint64_t track, int32_t bend,
                                 uint8_t modulation, uint8_t expression, uint8_t brightness, uint8_t pressure);
void cadence_renderer_render(CadenceRenderer *r, float *stereo, size_t frames);
int cadence_renderer_media_status(const CadenceRenderer *r);
int cadence_renderer_failed(const CadenceRenderer *r);
int cadence_renderer_isolate(CadenceRenderer *r, uint64_t track_id);
int cadence_renderer_comp(CadenceRenderer *r, uint64_t clip, uint64_t offset_frames, float *stereo, size_t frames);
uint64_t cadence_renderer_media_holds(const CadenceRenderer *r);
double cadence_renderer_beat(const CadenceRenderer *r);
int cadence_renderer_playing(const CadenceRenderer *r);
void cadence_renderer_meters(const CadenceRenderer *r, float master[2], float *tracks, size_t count);
double cadence_renderer_seconds_at(const CadenceRenderer *r, double beat);
double cadence_renderer_beat_at(const CadenceRenderer *r, double seconds);
float cadence_renderer_last(const CadenceRenderer *r, float *tracks, float *duck, size_t count);
size_t cadence_renderer_reductions(CadenceRenderer *r, float *out, size_t count);
void cadence_renderer_returns(const CadenceRenderer *r, float stereo[4]);
#endif
