#pragma once
#include <stdint.h>

typedef struct {
    double timing[8];
    float audio[512];
    int32_t events[1024];
} PluginsPacket;

typedef struct {
    double serial;
    float audio[512];
} PluginsReturn;
