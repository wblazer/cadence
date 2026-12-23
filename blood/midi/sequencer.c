#include <alsa/asoundlib.h>
#include <stdint.h>

typedef struct {
    snd_seq_t *seq;
    snd_midi_event_t *codec;
    snd_seq_addr_t remote;
    int local;
} Port;

static Port ports[2];
static snd_seq_t *scan;
static int client, port;

static int open_seq(snd_seq_t **seq) {
    snd_seq_t *handle = NULL;
    int rc = snd_seq_open(&handle, "default", SND_SEQ_OPEN_DUPLEX, SND_SEQ_NONBLOCK);
    if (rc < 0) return rc;
    *seq = handle;
    snd_seq_set_client_name(*seq, "Cadence");
    return 0;
}

int32_t cadence_midi_scan(void) {
    client = port = -1;
    return open_seq(&scan);
}

void cadence_midi_end(void) {
    if (scan) snd_seq_close(scan);
    scan = NULL;
}

static int label(snd_seq_client_info_t *c, snd_seq_port_info_t *p, int out, uint8_t *dst, size_t size) {
    unsigned flags = out ? SND_SEQ_PORT_CAP_WRITE | SND_SEQ_PORT_CAP_SUBS_WRITE
                         : SND_SEQ_PORT_CAP_READ | SND_SEQ_PORT_CAP_SUBS_READ;
    unsigned cap = snd_seq_port_info_get_capability(p);
    if ((cap & flags) != flags || (cap & SND_SEQ_PORT_CAP_NO_EXPORT)) return 0;
    int len = snprintf((char *)dst, size, "%s: %s", snd_seq_client_info_get_name(c),
                       snd_seq_port_info_get_name(p));
    return len > 0 && (size_t)len < size ? len : 0;
}

int32_t cadence_midi_next(int32_t out, uint8_t *dst, size_t size) {
    if (!scan || size < 3) return -EINVAL;
    snd_seq_client_info_t *c;
    snd_seq_port_info_t *p;
    snd_seq_client_info_alloca(&c);
    snd_seq_port_info_alloca(&p);
    snd_seq_client_info_set_client(c, client);
    if (client >= 0 && snd_seq_get_any_client_info(scan, client, c) < 0) client = -1;
    for (;;) {
        if (client >= 0) {
            snd_seq_port_info_set_client(p, client);
            snd_seq_port_info_set_port(p, port);
            while (snd_seq_query_next_port(scan, p) == 0) {
                port = snd_seq_port_info_get_port(p);
                int len = label(c, p, out, dst + 2, size - 2);
                if (!len) continue;
                dst[0] = client;
                dst[1] = port;
                return len + 2;
            }
        }
        int rc = snd_seq_query_next_client(scan, c);
        if (rc < 0) return rc == -ENOENT ? 0 : rc;
        client = snd_seq_client_info_get_client(c);
        port = -1;
        if (client == SND_SEQ_CLIENT_SYSTEM || client == snd_seq_client_id(scan)) client = -1;
    }
}

int32_t cadence_midi_check(int32_t out, const uint8_t *name, size_t len) {
    if ((unsigned)out > 1) return -EINVAL;
    Port *d = &ports[out];
    snd_seq_client_info_t *c;
    snd_seq_port_info_t *p;
    snd_seq_client_info_alloca(&c);
    snd_seq_port_info_alloca(&p);
    uint8_t current[512];
    if (!d->seq || snd_seq_get_any_client_info(d->seq, d->remote.client, c) < 0 ||
        snd_seq_get_any_port_info(d->seq, d->remote.client, d->remote.port, p) < 0 ||
        !len || len != (size_t)label(c, p, out, current, sizeof current) ||
        memcmp(name, current, len)) return -ENODEV;
    return 0;
}

void cadence_midi_close(int32_t out) {
    if ((unsigned)out > 1) return;
    Port *d = &ports[out];
    if (d->codec) snd_midi_event_free(d->codec);
    if (d->seq) snd_seq_close(d->seq);
    *d = (Port){0};
}

int32_t cadence_midi_open(int32_t out, uint8_t id, uint8_t index, const uint8_t *name, size_t len) {
    if ((unsigned)out > 1 || ports[out].seq) return -EINVAL;
    Port *d = &ports[out];
    int rc = open_seq(&d->seq);
    if (rc < 0) return rc;
    d->remote = (snd_seq_addr_t){.client = id, .port = index};
    rc = cadence_midi_check(out, name, len);
    if (rc < 0) goto fail;
    rc = snd_midi_event_new(16, &d->codec);
    if (rc < 0) goto fail;
    snd_midi_event_no_status(d->codec, 1);
    unsigned cap = out ? SND_SEQ_PORT_CAP_READ : SND_SEQ_PORT_CAP_WRITE;
    rc = snd_seq_create_simple_port(d->seq, out ? "Output" : "Input",
                                    cap | SND_SEQ_PORT_CAP_NO_EXPORT,
                                    SND_SEQ_PORT_TYPE_APPLICATION | SND_SEQ_PORT_TYPE_MIDI_GENERIC);
    if (rc < 0) goto fail;
    d->local = rc;
    snd_seq_port_subscribe_t *sub;
    snd_seq_port_subscribe_alloca(&sub);
    snd_seq_addr_t own = {.client = snd_seq_client_id(d->seq), .port = d->local};
    snd_seq_port_subscribe_set_sender(sub, out ? &own : &d->remote);
    snd_seq_port_subscribe_set_dest(sub, out ? &d->remote : &own);
    rc = snd_seq_subscribe_port(d->seq, sub);
    if (!rc) return 0;
fail:
    cadence_midi_close(out);
    return rc;
}

int32_t cadence_midi_read(uint8_t *dst, size_t size) {
    Port *d = &ports[0];
    if (!d->seq) return -ENODEV;
    snd_seq_event_t *ev;
    int rc = snd_seq_event_input(d->seq, &ev);
    if (rc < 0) return rc == -EAGAIN || rc == -EINTR ? 0 : rc;
    if (ev->source.client != d->remote.client || ev->source.port != d->remote.port) return 4;
    long len = snd_midi_event_decode(d->codec, dst, size, ev);
    return len > 0 && len <= 3 ? len : 4;
}

int32_t cadence_midi_send(const uint8_t *src, size_t len) {
    Port *d = &ports[1];
    if (!d->seq || len > 3) return -EINVAL;
    snd_seq_event_t ev;
    snd_seq_ev_clear(&ev);
    snd_midi_event_reset_encode(d->codec);
    if (snd_midi_event_encode(d->codec, src, len, &ev) != (long)len ||
        ev.type == SND_SEQ_EVENT_NONE) return -EINVAL;
    snd_seq_ev_set_source(&ev, d->local);
    snd_seq_ev_set_subs(&ev);
    snd_seq_ev_set_direct(&ev);
    return snd_seq_event_output_direct(d->seq, &ev);
}
