#include <memory>
#include "vendor/signalsmith-stretch.h"

namespace {
using Engine = signalsmith::stretch::SignalsmithStretch<float>;

template <class T> struct Stereo {
    T (*frames)[2];
    struct Channel {
        T (*frames)[2];
        int channel;
        T &operator[](int i) const { return frames[i][channel]; }
    };
    Channel operator[](int c) const { return {frames, c}; }
};
}

extern "C" Engine *cadence_stretch_new(int rate, float pitch, bool drums,
                                        int *ahead, int *delay) noexcept {
    try {
        auto engine = std::make_unique<Engine>(0x434144);
        engine->configure(2, rate * (drums ? 36 : 120) / 1000,
                          rate * (drums ? 5 : 14) / 1000);
        engine->setTransposeSemitones(pitch);
        *ahead = engine->inputLatency();
        *delay = engine->outputLatency();
        return engine.release();
    } catch (...) {
        return nullptr;
    }
}

extern "C" bool cadence_stretch_process(Engine *engine, const float (*src)[2],
                                        int n, float (*dst)[2], int m) noexcept {
    try {
        engine->process(Stereo<const float>{src}, n, Stereo<float>{dst}, m);
        return true;
    } catch (...) {
        return false;
    }
}

extern "C" void cadence_stretch_delete(Engine *engine) noexcept {
    delete engine;
}
