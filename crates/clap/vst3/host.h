#pragma once

#include "pluginterfaces/base/ibstream.h"
#include "pluginterfaces/vst/ivstaudioprocessor.h"
#include "pluginterfaces/vst/ivsteditcontroller.h"
#include "pluginterfaces/vst/ivstevents.h"
#include "pluginterfaces/vst/ivsthostapplication.h"
#include "pluginterfaces/vst/ivstparameterchanges.h"
#include <algorithm>
#include <cmath>
#include <cstring>
#include <vector>

namespace cadence {
namespace {
using namespace Steinberg;
using namespace Steinberg::Vst;

template <class T>
IPtr<T> query(FUnknown* source, const TUID iid) {
    void* object = nullptr;
    if (source->queryInterface(iid, &object) != kResultOk)
        return {};
    return owned(static_cast<T*>(object));
}

template <class T, const char* Id>
struct Borrowed : T {
    tresult queryInterface(const TUID iid, void** out) override {
        if (!out)
            return kInvalidArgument;
        *out = nullptr;
        if (std::memcmp(iid, Id, sizeof(TUID)) && std::memcmp(iid, FUnknown_iid, sizeof(TUID)))
            return kNoInterface;
        *out = static_cast<T*>(this);
        addRef();
        return kResultOk;
    }
    uint32 addRef() override { return 1; }
    uint32 release() override { return 1; }
};

struct Application final : Borrowed<IHostApplication, IHostApplication_iid> {
    tresult getName(String128 name) override {
        static constexpr char16_t text[] = u"Cadence";
        std::memcpy(name, text, sizeof(text));
        return kResultOk;
    }
    tresult createInstance(TUID, TUID, void** out) override {
        if (out)
            *out = nullptr;
        return kNoInterface;
    }
};

struct Handler final : Borrowed<IComponentHandler, IComponentHandler_iid> {
    bool restart = false;
    tresult beginEdit(ParamID) override { return kNotImplemented; }
    tresult performEdit(ParamID, ParamValue) override { return kNotImplemented; }
    tresult endEdit(ParamID) override { return kNotImplemented; }
    tresult restartComponent(int32 flags) override {
        if (flags & (kReloadComponent | kIoChanged | kLatencyChanged | kParamValuesChanged |
                     kParamTitlesChanged | kRoutingInfoChanged | kParamIDMappingChanged))
            restart = true;
        return kNotImplemented;
    }
};

struct InitialState final : Borrowed<IBStream, IBStream_iid> {
    static constexpr int64 limit = 8 << 20;
    std::vector<char> bytes;
    int64 cursor = 0;
    bool overflow = false;
    tresult read(void* to, int32 n, int32* done) override {
        if (n < 0 || (!to && n))
            return kInvalidArgument;
        const auto size = std::clamp<int64>(static_cast<int64>(bytes.size()) - cursor, 0, n);
        if (size)
            std::memcpy(to, bytes.data() + cursor, size);
        cursor += size;
        if (done)
            *done = static_cast<int32>(size);
        return size == n ? kResultOk : kResultFalse;
    }
    tresult write(void* from, int32 n, int32* done) override {
        if (done)
            *done = 0;
        if (n < 0 || (!from && n))
            return kInvalidArgument;
        if (n > limit - cursor) {
            overflow = true;
            return kOutOfMemory;
        }
        if (cursor + n > static_cast<int64>(bytes.size()))
            bytes.resize(cursor + n);
        if (n)
            std::memcpy(bytes.data() + cursor, from, n);
        cursor += n;
        if (done)
            *done = n;
        return kResultOk;
    }
    tresult seek(int64 offset, int32 mode, int64* pos) override {
        int64 base = 0;
        switch (mode) {
        case kIBSeekSet: break;
        case kIBSeekCur: base = cursor; break;
        case kIBSeekEnd: base = static_cast<int64>(bytes.size()); break;
        default: return kInvalidArgument;
        }
        if (offset < -base || offset > limit - base)
            return kInvalidArgument;
        cursor = base + offset;
        if (pos)
            *pos = cursor;
        return kResultOk;
    }
    tresult tell(int64* pos) override {
        if (!pos)
            return kInvalidArgument;
        *pos = cursor;
        return kResultOk;
    }
};

struct Note {
    uint16 time;
    uint8 pitch;
    float velocity;
    int32 id;
};

struct Point {
    ParamID id;
    double value;
};

struct Packet {
    double beat, bpm, seconds;
    const Note* notes;
    const Point* points;
    int32 noteCount, pointCount, playing, reset;
};

struct Events final : Borrowed<IEventList, IEventList_iid> {
    const Packet* packet = nullptr;
    double beatsPerFrame = 0;
    int32 getEventCount() override { return packet->noteCount; }
    tresult getEvent(int32 i, Event& event) override {
        if (i < 0 || i >= getEventCount())
            return kInvalidArgument;
        const auto& note = packet->notes[i];
        event = {};
        event.sampleOffset = note.time;
        event.ppqPosition = packet->beat + beatsPerFrame * note.time;
        if (note.velocity > 0) {
            event.type = Event::kNoteOnEvent;
            event.noteOn.pitch = note.pitch;
            event.noteOn.noteId = note.id;
            event.noteOn.velocity = std::min(note.velocity, 1.f);
        } else {
            event.type = Event::kNoteOffEvent;
            event.noteOff.pitch = note.pitch;
            event.noteOff.noteId = note.id;
        }
        return kResultOk;
    }
    tresult addEvent(Event&) override { return kNotImplemented; }
};

struct Queue final : Borrowed<IParamValueQueue, IParamValueQueue_iid> {
    Point point{};
    ParamID getParameterId() override { return point.id; }
    int32 getPointCount() override { return 1; }
    tresult getPoint(int32 i, int32& offset, ParamValue& value) override {
        if (i != 0)
            return kInvalidArgument;
        offset = 0;
        value = point.value;
        return kResultOk;
    }
    tresult addPoint(int32, ParamValue, int32&) override { return kNotImplemented; }
};

struct Changes final : Borrowed<IParameterChanges, IParameterChanges_iid> {
    std::vector<Queue> queues;
    int32 count = 0;
    int32 getParameterCount() override { return count; }
    IParamValueQueue* getParameterData(int32 i) override {
        return i >= 0 && i < count ? &queues[i] : nullptr;
    }
    IParamValueQueue* addParameterData(const ParamID&, int32&) override { return nullptr; }
};
}
}
