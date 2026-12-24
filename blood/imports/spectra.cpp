#include <cstdint>
#include <memory>
#include "signalsmith-stretch.h"

using Processor = signalsmith::stretch::SignalsmithStretch<float>;

template<class T> struct StereoBuffer {
    T *data;
    struct Channel {
        T *start;
        T &operator[](int i) const { return start[2 * i]; }
    };
    Channel operator[](int c) const { return {data + c}; }
};

extern "C" uint64_t cadence_imports_processor(uint32_t seed, int32_t window, int32_t hop,
                                              float pitch, int32_t *latency, size_t len) noexcept {
    if (len < 2) return 0;
    try {
        auto processor = std::make_unique<Processor>(seed);
        processor->configure(2, window, hop);
        processor->setTransposeSemitones(pitch);
        latency[0] = processor->inputLatency();
        latency[1] = processor->outputLatency();
        return reinterpret_cast<uintptr_t>(processor.release());
    } catch (...) {
        return 0;
    }
}

extern "C" int32_t cadence_imports_process(uint64_t handle, const float *src, size_t n,
                                           float *dst, size_t m) noexcept {
    try {
        auto *p = reinterpret_cast<Processor *>(handle);
        p->process(StereoBuffer<const float>{src}, n / 2, StereoBuffer<float>{dst}, m / 2);
        return 1;
    } catch (...) {
        return 0;
    }
}

extern "C" void cadence_imports_release(uint64_t handle) noexcept {
    delete reinterpret_cast<Processor *>(handle);
}

extern "C" int32_t cadence_imports_tune(uint64_t handle, float semitones, float fundamental) noexcept {
    try {
        auto *p = reinterpret_cast<Processor *>(handle);
        p->setTransposeSemitones(semitones);
        p->setFormantBase(fundamental);
        p->setFormantFactor(1, true);
        return 1;
    } catch (...) {
        return 0;
    }
}
