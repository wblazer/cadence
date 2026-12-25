#include "host.h"
#include <dlfcn.h>
#include <memory>
#include <string_view>

namespace cadence {
namespace {

struct Class {
    TUID id;
    char name[64], vendor[64], version[64];
};

struct Layout {
    uint32 inputs, outputs, latency;
    int32 parameters;
};

struct Control {
    ParamID id;
    int32 steps;
    double value;
    String128 name;
    int32 automation;
};

struct Failure { const char* message; };

void require(bool ok, const char* message) {
    if (!ok)
        throw Failure{message};
}

template <class F>
const char* checked(F body) noexcept {
    try {
        body();
        return nullptr;
    } catch (Failure failure) {
        return failure.message;
    } catch (...) {
        return "Exception in .vst3 module";
    }
}

struct Module {
    Application host;
    IPtr<IPluginFactory> factory;
    bool (*exit)() = nullptr;
    std::vector<Class> classes;

    ~Module() {
        factory.reset();
        if (exit)
            exit();
    }

    void load(void* library) {
        auto enter = reinterpret_cast<bool (*)(void*)>(dlsym(library, "ModuleEntry"));
        auto leave = reinterpret_cast<bool (*)()>(dlsym(library, "ModuleExit"));
        auto get = reinterpret_cast<IPluginFactory* (*)()>(dlsym(library, "GetPluginFactory"));
        require(enter && leave && get, "Missing .vst3 module entry points");
        require(enter(library), "ModuleEntry refused initialization");
        exit = leave;
        factory = owned(get());
        require(factory, "Missing .vst3 factory");
        if (auto f = query<IPluginFactory3>(factory, IPluginFactory3_iid))
            f->setHostContext(&host);
        auto f2 = query<IPluginFactory2>(factory, IPluginFactory2_iid);
        PFactoryInfo factoryInfo{};
        factory->getFactoryInfo(&factoryInfo);
        const int32 count = factory->countClasses();
        require(count > 0 && count <= 2048, "Invalid .vst3 factory class count");
        for (int32 i = 0; i < count; ++i) {
            PClassInfo info{};
            require(factory->getClassInfo(i, &info) == kResultOk, "Invalid .vst3 class");
            if (std::strncmp(info.category, kVstAudioEffectClass, sizeof(info.category)))
                continue;
            Class result{};
            std::memcpy(result.id, info.cid, sizeof(result.id));
            std::memcpy(result.name, info.name, sizeof(result.name));
            std::memcpy(result.vendor, factoryInfo.vendor, sizeof(result.vendor));
            PClassInfo2 detail{};
            if (f2 && f2->getClassInfo2(i, &detail) == kResultOk) {
                require(!std::memcmp(info.cid, detail.cid, sizeof(TUID)), "Inconsistent class ID");
                const std::string_view tags(detail.subCategories, sizeof(detail.subCategories));
                if (tags.find(PlugType::kOnlyARA) != tags.npos ||
                    tags.find(PlugType::kOnlyOfflineProcess) != tags.npos ||
                    tags.find(PlugType::kOnlyRealTime) != tags.npos ||
                    tags.find(PlugType::kNoOfflineProcess) != tags.npos)
                    continue;
                if (detail.vendor[0])
                    std::memcpy(result.vendor, detail.vendor, sizeof(result.vendor));
                std::memcpy(result.version, detail.version, sizeof(result.version));
            }
            classes.push_back(result);
        }
    }

    template <class T>
    IPtr<T> create(const TUID id, const TUID iid) {
        void* object = nullptr;
        require(factory->createInstance(id, iid, &object) == kResultOk && object,
                "Could not create .vst3 component or controller");
        return owned(static_cast<T*>(object));
    }
};

struct Device {
    Handler handler;
    Changes changes;
    IPtr<IComponent> component;
    IPtr<IAudioProcessor> processor;
    IPtr<IEditController> controller;
    IPtr<IConnectionPoint> fromProcessor, fromController;
    bool initialized = false, separate = false, active = false, processing = false;
    bool eventInput = false;
    Layout layout{};
    double rate = 0;
    int32 frames = 0;
    std::vector<Control> controls;

    ~Device() {
        if (processing)
            processor->setProcessing(false);
        if (active)
            component->setActive(false);
        if (fromProcessor && fromController) {
            fromProcessor->disconnect(fromController);
            fromController->disconnect(fromProcessor);
        }
        if (controller && initialized)
            controller->setComponentHandler(nullptr);
        if (separate)
            controller->terminate();
        if (initialized)
            component->terminate();
    }

    void connect(Module& module, const TUID id) {
        component = module.create<IComponent>(id, IComponent_iid);
        TUID controllerId{};
        const auto hasController = component->getControllerClassId(controllerId) == kResultOk;
        require(component->initialize(&module.host) == kResultOk, "Component refused initialization");
        initialized = true;
        processor = query<IAudioProcessor>(component, IAudioProcessor_iid);
        require(processor && processor->canProcessSampleSize(kSample32) == kResultTrue,
                "Expected a 32-bit float audio processor");
        controller = query<IEditController>(component, IEditController_iid);
        if (!controller && hasController) {
            controller = module.create<IEditController>(controllerId, IEditController_iid);
            require(controller->initialize(&module.host) == kResultOk,
                    "Controller refused initialization");
            separate = true;
        }
        require(controller, "Missing .vst3 parameter controller");
        controller->setComponentHandler(&handler);
        if (separate) {
            fromProcessor = query<IConnectionPoint>(component, IConnectionPoint_iid);
            fromController = query<IConnectionPoint>(controller, IConnectionPoint_iid);
            if (fromProcessor && fromController) {
                require(fromProcessor->connect(fromController) == kResultOk &&
                        fromController->connect(fromProcessor) == kResultOk,
                        "Could not connect .vst3 controller");
            }
        }
    }

    void restoreDefaultsAtRate() {
        InitialState state;
        const auto status = component->getState(&state);
        require(!state.overflow, "Initial .vst3 state exceeds 8 MiB");
        if (status != kResultOk || state.bytes.empty())
            return;
        state.cursor = 0;
        const auto restored = component->setState(&state);
        require(restored == kResultOk || restored == kNotImplemented,
                "Could not restore .vst3 defaults at this rate");
        if (separate) {
            state.cursor = 0;
            const auto synced = controller->setComponentState(&state);
            require(synced == kResultOk || synced == kNotImplemented,
                    "Could not synchronize .vst3 control defaults");
        }
    }

    uint32 channels(BusDirection direction) {
        BusInfo info{};
        SpeakerArrangement speakers{};
        require(component->getBusInfo(kAudio, direction, 0, info) == kResultOk &&
                info.busType == kMain && !(info.flags & BusInfo::kIsControlVoltage) &&
                processor->getBusArrangement(direction, 0, speakers) == kResultOk &&
                ((info.channelCount == 1 && speakers == SpeakerArr::kMono) ||
                 (info.channelCount == 2 && speakers == SpeakerArr::kStereo)),
                "Expected a mono or stereo main bus");
        return info.channelCount;
    }

    void activate(MediaType type, BusDirection direction) {
        require(component->activateBus(type, direction, 0, true) == kResultOk,
                "Could not activate .vst3 bus");
    }

    void start() {
        const auto result = processor->setProcessing(true);
        require(result == kResultOk || result == kNotImplemented, "Could not start .vst3 processing");
        processing = true;
    }

    void configure(uint32 sampleRate, int32 block) {
        rate = sampleRate;
        frames = block;
        ProcessSetup setup{kRealtime, kSample32, frames, rate};
        require(processor->setupProcessing(setup) == kResultOk, "Processor refused this rate");
        restoreDefaultsAtRate();
        handler.restart = false;
        const int32 inputs = component->getBusCount(kAudio, kInput);
        const int32 events = component->getBusCount(kEvent, kInput);
        require((inputs == 0 || inputs == 1) && component->getBusCount(kAudio, kOutput) == 1 &&
                (events == 0 || events == 1) && component->getBusCount(kEvent, kOutput) == 0,
                "Choose a single-bus instrument or effect without event output");
        require(inputs || events, "Instrument has no note input");
        eventInput = events == 1;
        layout.inputs = inputs ? channels(kInput) : 0;
        layout.outputs = channels(kOutput);
        if (inputs)
            activate(kAudio, kInput);
        activate(kAudio, kOutput);
        if (eventInput)
            activate(kEvent, kInput);
        require(component->setActive(true) == kResultOk, "Component refused activation");
        active = true;
        layout.latency = processor->getLatencySamples();
        const int32 n = controller->getParameterCount();
        require(n >= 0 && n <= 16384, "Invalid .vst3 parameter count");
        for (int32 i = 0; i < n; ++i) {
            ParameterInfo p{};
            require(controller->getParameterInfo(i, p) == kResultOk && p.stepCount >= 0,
                    "Invalid .vst3 parameter");
            if (p.flags & (ParameterInfo::kIsReadOnly | ParameterInfo::kIsHidden |
                           ParameterInfo::kIsProgramChange | ParameterInfo::kIsBypass))
                continue;
            Control control{};
            control.id = p.id;
            control.steps = p.stepCount;
            control.value = controller->getParamNormalized(p.id);
            control.automation = (p.flags & ParameterInfo::kCanAutomate) != 0;
            std::memcpy(control.name, p.title, sizeof(control.name));
            controls.push_back(control);
        }
        layout.parameters = static_cast<int32>(controls.size());
        changes.queues.resize(controls.size());
        start();
    }

    void render(const Packet& packet, float** in, float** out) {
        if (packet.reset) {
            const auto result = processor->setProcessing(false);
            require(result == kResultOk || result == kNotImplemented, "Could not reset processor");
            processing = false;
            start();
        }
        require(packet.pointCount >= 0 && packet.pointCount <= layout.parameters,
                "Invalid parameter queue");
        changes.count = packet.pointCount;
        for (int32 i = 0; i < packet.pointCount; ++i) {
            const auto& p = packet.points[i];
            changes.queues[i].point = p;
            controller->setParamNormalized(p.id, p.value);
        }
        require(!handler.restart, "Processor requested a live layout or latency change");
        Events events;
        events.packet = &packet;
        events.beatsPerFrame = packet.bpm / (60 * rate);
        ProcessContext context{};
        context.sampleRate = rate;
        context.projectTimeSamples = std::llround(packet.seconds * rate);
        context.projectTimeMusic = packet.beat;
        context.tempo = packet.bpm;
        context.state = ProcessContext::kProjectTimeMusicValid | ProcessContext::kTempoValid;
        if (packet.playing)
            context.state |= ProcessContext::kPlaying;
        AudioBusBuffers input, output;
        input.numChannels = layout.inputs;
        input.channelBuffers32 = in;
        output.numChannels = layout.outputs;
        output.channelBuffers32 = out;
        ProcessData data;
        data.processMode = kRealtime;
        data.numSamples = frames;
        data.numInputs = layout.inputs ? 1 : 0;
        data.inputs = layout.inputs ? &input : nullptr;
        data.numOutputs = 1;
        data.outputs = &output;
        data.inputParameterChanges = &changes;
        data.inputEvents = eventInput ? &events : nullptr;
        data.processContext = &context;
        require(processor->process(data) == kResultOk, "Processor refused .vst3 audio");
        require(!handler.restart && processor->getLatencySamples() == layout.latency,
                "Processor changed latency or requested a restart");
    }
};

}

extern "C" const char* cadence_vst3_load(void* library, Module** result, int32* count) noexcept {
    return checked([&] {
        auto module = std::make_unique<Module>();
        module->load(library);
        *count = static_cast<int32>(module->classes.size());
        *result = module.release();
    });
}

extern "C" void cadence_vst3_unload(Module* module) noexcept { delete module; }

extern "C" const Class* cadence_vst3_class(Module* module, int32 index) noexcept {
    return &module->classes[index];
}

extern "C" const char* cadence_vst3_create(Module* module, int32 index, uint32 rate,
                                          int32 frames, Layout* layout, Device** result) noexcept {
    return checked([&] {
        auto device = std::make_unique<Device>();
        device->connect(*module, module->classes.at(index).id);
        device->configure(rate, frames);
        *layout = device->layout;
        *result = device.release();
    });
}

extern "C" void cadence_vst3_destroy(Device* device) noexcept { delete device; }

extern "C" const Control* cadence_vst3_control(Device* device, int32 index) noexcept {
    return &device->controls[index];
}

extern "C" const char* cadence_vst3_process(Device* device, const Packet* packet,
                                           float** in, float** out) noexcept {
    return checked([&] { device->render(*packet, in, out); });
}
}
