#pragma once
#include "renderer.h"
#include "engine.h"

#define ARRAY_FIELDS(X) \
    X(PluginRack, racks, racks) \
    X(Track, tracks, tracks) \
    X(MixLane, lanes, tracks) \
    X(Note, notes, notes) \
    X(Tempo, tempi, tempos) \
    X(Signature, meters, meters) \
    X(Point, points, points) \
    X(Gesture, gestures, gestures) \
    X(Player, voices, voices) \
    X(MixStrip, strips, tracks) \
    X(MixEffect, effects, effects) \
    X(MixWire, wires, wires) \
    X(Region, regions, regions) \
    X(Take, takes, takes) \
    X(Pick, picks, picks) \
    X(Page, pages, pages) \
    X(GridInsert, grid, tracks)

struct CadenceRenderer {
    const CadenceRenderer *predecessor;
    struct Pass *pass;
    uint8_t reusable;
    cadence_sound_Layout layout;
    cadence_sound_Session session;
    cadence_sound_MixState mix;
    float *alignment;
    float *delay;
    float *curves;
    float *pcm;
    uintptr_t reader;
    uint64_t *slots;
    float *reel;
    uint8_t *duty;
#define FIELD(type, name, n) cadence_sound_##type *name;
    ARRAY_FIELDS(FIELD)
#undef FIELD
};


void cadence_reuse_enter(CadenceRenderer *r);
int cadence_reuse_leave(CadenceRenderer *r);
size_t cadence_reuse_room(const CadenceRenderer *r);
uint64_t cadence_reuse_begin(CadenceRenderer *r, uint64_t start_frame);
void cadence_reuse_end(CadenceRenderer *r);
