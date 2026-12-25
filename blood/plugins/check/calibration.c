#include "../worker/clap/entry.h"
#include "../worker/clap/factory/plugin-factory.h"
#include "../worker/clap/ext/audio-ports.h"
#include "../worker/clap/ext/params.h"
#include <fcntl.h>
#include <math.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <unistd.h>

typedef struct {
    clap_plugin_t plugin;
    float gain;
    int failure;
} Fixture;

static const clap_plugin_descriptor_t info = {
    .clap_version = CLAP_VERSION_INIT,
    .id = "dev.cadence.test.calibration", .name = "Calibration",
    .vendor = "Cadence test fixture", .version = "1"
};

static uint32_t ports(const clap_plugin_t *p, bool input) { return 1; }

static bool port(const clap_plugin_t *p, uint32_t i, bool input, clap_audio_port_info_t *out) {
    if (i) return false;
    *out = (clap_audio_port_info_t){
        .flags = CLAP_AUDIO_PORT_IS_MAIN, .channel_count = 2,
        .port_type = CLAP_PORT_STEREO, .in_place_pair = CLAP_INVALID_ID
    };
    return true;
}

static uint32_t num_params(const clap_plugin_t *p) { return 2; }

static bool param(const clap_plugin_t *p, uint32_t i, clap_param_info_t *out) {
    if (i > 1) return false;
    *out = (clap_param_info_t){
        .id = i + 7, .flags = i ? CLAP_PARAM_IS_STEPPED : CLAP_PARAM_IS_AUTOMATABLE,
        .max_value = i ? 3 : 2, .default_value = i ? 0 : 1
    };
    strcpy(out->name, i ? "Test failure" : "Gain");
    return true;
}

static const void *extension(const clap_plugin_t *p, const char *id) {
    static const clap_plugin_audio_ports_t audio = { .count = ports, .get = port };
    static const clap_plugin_params_t params = { .count = num_params, .get_info = param };
    if (!strcmp(id, CLAP_EXT_AUDIO_PORTS)) return &audio;
    if (!strcmp(id, CLAP_EXT_PARAMS)) return &params;
    return NULL;
}

static clap_process_status process(const clap_plugin_t *plugin, const clap_process_t *p) {
    Fixture *f = plugin->plugin_data;
    const clap_input_events_t *events = p->in_events;
    for (uint32_t i = 0; i < events->size(events); i++) {
        const clap_event_header_t *event = events->get(events, i);
        if (event->type != CLAP_EVENT_PARAM_VALUE) continue;
        const clap_event_param_value_t *value = (const clap_event_param_value_t *)event;
        if (value->param_id == 7) f->gain = value->value;
        if (value->param_id == 8) f->failure = value->value;
    }
    if (f->failure == 1) _exit(19);
    if (f->failure == 2) sleep(30);
    if (f->failure == 3) f->gain = NAN;
    for (unsigned c = 0; c < 2; c++)
        for (uint32_t i = 0; i < p->frames_count; i++)
            p->audio_outputs->data32[c][i] = p->audio_inputs->data32[c][i] * f->gain;
    return CLAP_PROCESS_CONTINUE;
}

static bool ok(const clap_plugin_t *p) { return true; }
static void ignore(const clap_plugin_t *p) {}
static void destroy(const clap_plugin_t *p) { free(p->plugin_data); }
static bool activate(const clap_plugin_t *p, double rate, uint32_t min, uint32_t max) { return true; }

static const clap_plugin_t *create(const clap_plugin_factory_t *factory, const clap_host_t *host,
                                   const char *id) {
    if (strcmp(id, info.id)) return NULL;
    Fixture *f = calloc(1, sizeof *f);
    if (!f) return NULL;
    f->gain = 1;
    f->plugin = (clap_plugin_t){
        .desc = &info, .plugin_data = f, .init = ok, .destroy = destroy,
        .activate = activate, .deactivate = ignore, .start_processing = ok,
        .stop_processing = ignore, .reset = ignore, .process = process,
        .get_extension = extension, .on_main_thread = ignore
    };
    return &f->plugin;
}

static uint32_t count(const clap_plugin_factory_t *factory) { return 1; }

static const clap_plugin_descriptor_t *descriptor(const clap_plugin_factory_t *factory, uint32_t i) {
    return i ? NULL : &info;
}

static const void *factory(const char *id) {
    static const clap_plugin_factory_t plugins = { count, descriptor, create };
    return !strcmp(id, CLAP_PLUGIN_FACTORY_ID) ? &plugins : NULL;
}

static bool init(const char *path) {
#ifdef CADENCE_FIXTURE_PROBE
    if (!strcmp(CADENCE_FIXTURE_PROBE, "exit")) _exit(20);
    if (!strcmp(CADENCE_FIXTURE_PROBE, "hang")) sleep(30);
#endif
#ifdef CADENCE_FIXTURE_PRIVATE
    int fd = open(CADENCE_FIXTURE_PRIVATE, O_RDONLY);
    if (fd >= 0) {
        close(fd);
        return false;
    }
#endif
    int sock = socket(AF_UNIX, SOCK_STREAM, 0);
    if (sock >= 0) close(sock);
    return !getenv("CADENCE_HOME") && sock == -1;
}

static void deinit(void) {}
CLAP_EXPORT const clap_plugin_entry_t clap_entry = { CLAP_VERSION_INIT, init, deinit, factory };
