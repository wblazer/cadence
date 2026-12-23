#define _GNU_SOURCE
#include "clap/entry.h"
#include "clap/factory/plugin-factory.h"
#include "clap/ext/audio-ports.h"
#include "clap/ext/latency.h"
#include "clap/ext/note-ports.h"
#include "clap/ext/params.h"
#include "clap/ext/thread-check.h"
#include <dlfcn.h>
#include <fcntl.h>
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef struct { uint8_t id[16]; char name[64], vendor[64], version[64]; } VClass;
typedef struct { uint32_t inputs, outputs, latency; int32_t count; } Layout;
typedef struct { uint32_t id; int32_t steps; double value; uint16_t name[128]; int32_t automation; } Control;
typedef struct { uint16_t time; uint8_t pitch; float velocity; int32_t id; } Note;
typedef struct { uint32_t id; double value; } Point;
typedef struct {
    double beat, bpm, seconds;
    const Note *notes;
    const Point *points;
    int32_t note_count, point_count, playing, reset;
} VPacket;
extern const char *cadence_vst3_load(void *, void **, int32_t *);
extern void cadence_vst3_unload(void *);
extern const VClass *cadence_vst3_class(void *, int32_t);
extern const char *cadence_vst3_create(void *, int32_t, uint32_t, int32_t, Layout *, void **);
extern void cadence_vst3_destroy(void *);
extern const Control *cadence_vst3_control(void *, int32_t);
extern const char *cadence_vst3_process(void *, const VPacket *, float **, float **);

typedef struct {
    void *lib, *vst;
    const clap_plugin_entry_t *entry;
    const clap_plugin_factory_t *factory;
    int32_t count;
} Module;

typedef union {
    clap_event_header_t header;
    clap_event_param_value_t param;
    clap_event_note_t note;
    clap_event_midi_t midi;
} Event;

typedef struct {
    const clap_plugin_t *p;
    clap_host_t host;
    const clap_plugin_params_t *params;
    bool audio, callback, restart, active, processing;
    uint32_t dialect;
    int64_t steady;
    Layout layout;
    Event *events;
    Point *points;
    uint32_t count;
    void *vst;
} Instance;

static bool audio(const clap_host_t *host) { return ((Instance *)host->host_data)->audio; }
static bool main_thread(const clap_host_t *host) { return !audio(host); }
static void restart(const clap_host_t *host) { ((Instance *)host->host_data)->restart = true; }
static void callback(const clap_host_t *host) { ((Instance *)host->host_data)->callback = true; }
static void wake(const clap_host_t *host) { (void)host; }
static const void *extension(const clap_host_t *host, const char *id) {
    (void)host;
    static const clap_host_thread_check_t check = {main_thread, audio};
    return id && !strcmp(id, CLAP_EXT_THREAD_CHECK) ? &check : NULL;
}

uint64_t cadence_plugins_load(int fd, int vst) {
    char path[64];
    snprintf(path, sizeof path, "/proc/self/fd/%d", fd);
    Module *m = calloc(1, sizeof *m);
    if (!m || !(m->lib = dlopen(path, RTLD_NOW | RTLD_LOCAL))) return 0;
    if (vst) {
        if (cadence_vst3_load(m->lib, &m->vst, &m->count)) return 0;
    } else {
        const clap_plugin_entry_t *e = dlsym(m->lib, "clap_entry");
        if (!e || e->clap_version.major != 1 || !e->init || !e->get_factory || !e->init(path)) return 0;
        m->entry = e;
        const clap_plugin_factory_t *f = e->get_factory(CLAP_PLUGIN_FACTORY_ID);
        if (!f || !f->get_plugin_count || !f->get_plugin_descriptor || !f->create_plugin) return 0;
        m->factory = f;
        m->count = f->get_plugin_count(f);
    }
    return (uintptr_t)m;
}

void cadence_plugins_unload(uint64_t handle) {
    Module *m = (Module *)handle;
    if (m->vst) cadence_vst3_unload(m->vst);
    else if (m->entry->deinit) m->entry->deinit();
    dlclose(m->lib);
    free(m);
}

int cadence_plugins_count(uint64_t handle) { return ((Module *)handle)->count; }

static int copy(uint8_t *buf, size_t cap, const char *text, size_t max) {
    size_t n = text ? strnlen(text, max) : 0;
    if (n > cap) return -1;
    if (n) memcpy(buf, text, n);
    return n;
}

int cadence_plugins_info(uint64_t handle, int index, uint64_t device, int field, uint8_t *buf, size_t cap) {
    Module *m = (Module *)handle;
    if (index < 0 || index >= m->count) return -1;
    if (m->vst) {
        const VClass *v = cadence_vst3_class(m->vst, index);
        if (!field) {
            if (cap < 33) return -1;
            for (size_t i = 0; i < 16; ++i) snprintf((char *)buf + 2*i, 3, "%02x", v->id[i]);
            return 32;
        }
        return copy(buf, cap, field == 1 ? v->name : field == 2 ? v->vendor : v->version, 64);
    }
    const clap_plugin_descriptor_t *d = device ? ((Instance *)device)->p->desc :
        m->factory->get_plugin_descriptor(m->factory, index);
    if (!d) return -1;
    return copy(buf, cap, !field ? d->id : field == 1 ? d->name : field == 2 ? d->vendor : d->version,
                field ? 256 : 512);
}

static int channels(const clap_plugin_t *p, bool input) {
    const clap_plugin_audio_ports_t *ports = p->get_extension(p, CLAP_EXT_AUDIO_PORTS);
    if (!ports || !ports->count || !ports->get) return -1;
    uint32_t count = ports->count(p, input);
    if (input && !count) return 0;
    clap_audio_port_info_t info = {0};
    if (count != 1 || !ports->get(p, 0, input, &info) || !info.channel_count) return -1;
    return info.channel_count;
}

uint64_t cadence_plugins_create(uint64_t handle, int index, uint32_t rate, int32_t *layout, size_t n) {
    Module *m = (Module *)handle;
    if (index < 0 || index >= m->count || n != 5) return 0;
    Instance *d = calloc(1, sizeof *d);
    if (!d) return 0;
    if (m->vst) {
        if (cadence_vst3_create(m->vst, index, rate, 256, &d->layout, &d->vst)) return 0;
    } else {
        const clap_plugin_descriptor_t *desc = m->factory->get_plugin_descriptor(m->factory, index);
        d->host = (clap_host_t){CLAP_VERSION, d, "Cadence", "Cadence", "", "0.2.0",
                              extension, restart, wake, callback};
        if (!desc || !desc->id) return 0;
        const clap_plugin_t *p = m->factory->create_plugin(m->factory, &d->host, desc->id);
        if (!p || !p->init || !p->get_extension || !p->activate || !p->start_processing ||
            !p->process || !p->init(p)) return 0;
        d->p = p;
        d->layout.inputs = channels(p, true);
        d->layout.outputs = channels(p, false);
        const clap_plugin_note_ports_t *np = p->get_extension(p, CLAP_EXT_NOTE_PORTS);
        clap_note_port_info_t notes = {0};
        if (np && np->count && np->get && np->count(p, true) && np->get(p, 0, true, &notes))
            d->dialect = notes.supported_dialects & CLAP_NOTE_DIALECT_CLAP ?
                CLAP_NOTE_DIALECT_CLAP : notes.supported_dialects & CLAP_NOTE_DIALECT_MIDI;
        d->params = p->get_extension(p, CLAP_EXT_PARAMS);
        if (d->params) {
            if (!d->params->count || !d->params->get_info) return 0;
            d->layout.count = d->params->count(p);
        }
        if (!p->activate(p, rate, 256, 256)) return 0;
        d->active = true;
        const clap_plugin_latency_t *latency = p->get_extension(p, CLAP_EXT_LATENCY);
        if (latency && !latency->get) return 0;
        if (latency) d->layout.latency = latency->get(p);
        d->audio = true;
        if (!(d->processing = p->start_processing(p))) return 0;
        d->audio = false;
    }
    if (d->layout.count < 0 || d->layout.count > 16384) return 0;
    if (d->vst) d->points = calloc(1 + d->layout.count, sizeof(Point));
    else d->events = calloc(256 + d->layout.count, sizeof(Event));
    if (!d->points && !d->events) return 0;
    layout[0] = d->layout.inputs;
    layout[1] = d->layout.outputs;
    layout[2] = d->layout.latency;
    layout[3] = d->layout.count;
    layout[4] = d->vst ? 1 : d->dialect;
    return (uintptr_t)d;
}

void cadence_plugins_destroy(uint64_t device) {
    Instance *d = (Instance *)device;
    if (d->vst) cadence_vst3_destroy(d->vst);
    else {
        const clap_plugin_t *p = d->p;
        d->audio = true;
        if (d->processing && p->stop_processing) p->stop_processing(p);
        d->audio = false;
        if (d->active && p->deactivate) p->deactivate(p);
        if (p->destroy) p->destroy(p);
    }
    free(d->events);
    free(d->points);
    free(d);
}

int cadence_plugins_control(uint64_t device, int index, double *info, size_t n, uint8_t *name,
                            size_t cap, uint8_t *module, size_t mcap) {
    Instance *d = (Instance *)device;
    if (n != 7 || cap < 512 || mcap < 512 || index < 0 || index >= d->layout.count) return -1;
    if (d->vst) {
        const Control *c = cadence_vst3_control(d->vst, index);
        info[0] = c->id; info[1] = 0; info[2] = c->steps; info[3] = c->value;
        info[4] = c->steps > 0; info[5] = c->automation; info[6] = 0;
        size_t len = 0;
        while (len < 128 && c->name[len]) len++;
        memcpy(name, c->name, len*2);
        return len*2;
    }
    clap_param_info_t p = {0};
    if (!d->params->get_info(d->p, index, &p)) return -1;
    if (p.flags & (CLAP_PARAM_IS_READONLY | CLAP_PARAM_IS_HIDDEN)) return -2;
    double value = p.default_value;
    if (d->params->get_value && !d->params->get_value(d->p, p.id, &value)) value = p.default_value;
    info[0] = p.id; info[1] = p.min_value; info[2] = p.max_value; info[3] = value;
    info[4] = !!(p.flags & CLAP_PARAM_IS_STEPPED);
    info[5] = !!(p.flags & CLAP_PARAM_IS_AUTOMATABLE);
    info[6] = copy(module, mcap, p.module, 512);
    return copy(name, cap, p.name, sizeof p.name);
}

static uint32_t event_count(const clap_input_events_t *list) { return ((Instance *)list->ctx)->count; }
static const clap_event_header_t *get_event(const clap_input_events_t *list, uint32_t i) {
    Instance *d = list->ctx;
    return i < d->count ? &d->events[i].header : NULL;
}
static bool ignore(const clap_output_events_t *list, const clap_event_header_t *event) {
    (void)list;
    (void)event;
    return true;
}

int cadence_plugins_process(uint64_t device, const double *time, size_t nt, const int32_t *events,
                            size_t ne, const double *changes, size_t nc, const float *in, size_t ni,
                            float *out, size_t no) {
    Instance *d = (Instance *)device;
    if (nt != 8 || ne != 1024 || ni != 512 || no != 512 || nc%2 || nc/2 > (size_t)d->layout.count ||
        !(time[6] >= 0 && time[6] <= 256)) return -1;
    int n = time[6];
    float *inputs[] = {(float *)in, (float *)in + 256}, *outputs[] = {out, out + 256};
    Note notes[256];
    for (int i = 0; i < n; ++i) {
        notes[i] = (Note){.time = events[4*i], .pitch = events[4*i+1], .id = events[4*i+3]};
        memcpy(&notes[i].velocity, events + 4*i+2, sizeof(float));
    }
    if (d->vst) {
        for (size_t i = 0; i < nc/2; ++i) d->points[i] = (Point){changes[2*i], changes[2*i+1]};
        VPacket packet = {time[0],time[1],time[2],notes,d->points,n,nc/2,time[3],time[4]};
        return cadence_vst3_process(d->vst, &packet, inputs, outputs) ? -1 : 0;
    }
    const clap_plugin_t *p = d->p;
    if (d->callback && p->on_main_thread) { d->callback = false; p->on_main_thread(p); }
    if (d->restart) return -1;
    d->audio = true;
    if (time[4]) {
        if (!p->reset) return -1;
        p->reset(p);
    }
    d->count = 0;
    for (size_t i = 0; i < nc/2; ++i) {
        d->events[d->count++].param = (clap_event_param_value_t){
            .header = {sizeof(clap_event_param_value_t),0,0,CLAP_EVENT_PARAM_VALUE,0},
            .param_id = changes[2*i], .value = changes[2*i+1],
            .note_id = -1, .port_index = -1, .channel = -1, .key = -1
        };
    }
    for (int i = 0; i < n && d->dialect; ++i) {
        Note e = notes[i];
        bool on = e.velocity > 0;
        if (d->dialect == CLAP_NOTE_DIALECT_CLAP)
            d->events[d->count++].note = (clap_event_note_t){
                .header = {sizeof(clap_event_note_t),e.time,0,on ? CLAP_EVENT_NOTE_ON : CLAP_EVENT_NOTE_OFF,0},
                .note_id = e.id, .key = e.pitch, .velocity = e.velocity
            };
        else
            d->events[d->count++].midi = (clap_event_midi_t){
                .header = {sizeof(clap_event_midi_t),e.time,0,CLAP_EVENT_MIDI,0},
                .data = {on ? 0x90 : 0x80,e.pitch,on ? fmaxf(1,roundf(e.velocity*127)) : 0}
            };
    }
    clap_input_events_t ie = {d,event_count,get_event};
    clap_output_events_t oe = {NULL,ignore};
    clap_audio_buffer_t input = {.data32 = inputs, .channel_count = d->layout.inputs};
    clap_audio_buffer_t output = {.data32 = outputs, .channel_count = d->layout.outputs};
    clap_event_transport_t t = {
        .header = {sizeof(t),0,0,CLAP_EVENT_TRANSPORT,0},
        .flags = CLAP_TRANSPORT_HAS_TEMPO | CLAP_TRANSPORT_HAS_BEATS_TIMELINE |
                 (time[3] ? CLAP_TRANSPORT_IS_PLAYING : 0),
        .song_pos_beats = llround(time[0]*CLAP_BEATTIME_FACTOR), .tempo = time[1]
    };
    clap_process_t block = {
        .steady_time = d->steady, .frames_count = 256, .transport = &t,
        .audio_inputs = d->layout.inputs ? &input : NULL, .audio_outputs = &output,
        .audio_inputs_count = !!d->layout.inputs, .audio_outputs_count = 1, .in_events = &ie, .out_events = &oe
    };
    int status = p->process(p, &block);
    d->audio = false;
    d->steady += 256;
    return status >= 1 && status <= 4 && !d->restart ? 0 : -1;
}
