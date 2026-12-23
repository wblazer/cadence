#include <inttypes.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include "ui_host_abi.h"

static QuadInst quads[65536];

int main(int argc, char **argv) {
    setvbuf(stdout, NULL, _IOLBF, 0);
    const char *title = argc > 1 ? argv[1] : "check";
    uint64_t host = blood_ui_open(640, 400, (const uint8_t *)title, strlen(title), 0);
    if (!host) return 1;
    quads[65535] = (QuadInst){ .rect = { 16, 16, 128, 96 }, .clip = { 0, 0, 640, 400 }, .fill = { 1, 0, 0, 1 } };
    int left = 3;
    time_t end = time(NULL) + 60;
    while (time(NULL) < end) {
        HostEvent events[64];
        uint64_t n = blood_ui_poll(host, 10, events, 64);
        for (uint64_t i = 0; i < n; i++) {
            HostEvent e = events[i];
            if (e.kind != 1 && e.kind != 2) printf("%" PRIu32 " %#" PRIx32 " %" PRId32 " %" PRId32 "\n", e.kind, e.mods, e.a, e.b);
            if (e.kind == 10) return 0;
            if (e.kind == 3) blood_ui_set_cursor(host, (uint32_t)(e.a / 16 / 128 > 4 ? 4 : e.a / 16 / 128));
        }
        if (left && blood_ui_present_frame(host, quads, 65536, NULL, 0, NULL, 0, NULL, 0, NULL, 0, NULL, 0, NULL, 0, NULL, 0, 2, 0)) left--;
    }
    return 2;
}
