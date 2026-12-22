mod events;
mod rack;
mod vst3;
pub(super) use rack::open;
use rack::{Change, Image, Instance, Processor};

use super::*;
use cadence_core::PluginKind;
use clap_sys::{
    audio_buffer::*,
    entry::*,
    ext::{audio_ports::*, latency::*, note_ports::*, params::*, thread_check::*},
    factory::plugin_factory::*,
    host::*,
    plugin::*,
    process::*,
    version::*,
};
use std::{
    cell::Cell,
    ffi::{CStr, CString, c_char, c_void},
    ptr::{null, null_mut},
};

#[derive(Default)]
struct State {
    audio: Cell<bool>,
    callback: Cell<bool>,
    restart: Cell<bool>,
}

unsafe fn state<'a>(host: *const clap_host) -> &'a State {
    unsafe { &*(*host).host_data.cast::<State>() }
}

unsafe extern "C" fn is_audio(host: *const clap_host) -> bool {
    unsafe { state(host).audio.get() }
}
unsafe extern "C" fn is_main(host: *const clap_host) -> bool {
    unsafe { !is_audio(host) }
}
unsafe extern "C" fn restart(host: *const clap_host) {
    unsafe { state(host).restart.set(true) }
}
unsafe extern "C" fn callback(host: *const clap_host) {
    unsafe { state(host).callback.set(true) }
}
unsafe extern "C" fn wake(_: *const clap_host) {}

unsafe extern "C" fn host_extension(_: *const clap_host, name: *const c_char) -> *const c_void {
    static CHECK: clap_host_thread_check = clap_host_thread_check {
        is_main_thread: Some(is_main),
        is_audio_thread: Some(is_audio),
    };
    if !name.is_null() && unsafe { CStr::from_ptr(name) } == CLAP_EXT_THREAD_CHECK {
        std::ptr::from_ref(&CHECK).cast()
    } else {
        null()
    }
}

struct Bundle {
    _image: Image,
    entry: &'static clap_plugin_entry,
    factory: &'static clap_plugin_factory,
}

impl Bundle {
    fn load(image: Image) -> Result<Self> {
        unsafe {
            let entry = libc::dlsym(image.handle, c"clap_entry".as_ptr())
                .cast::<clap_plugin_entry>()
                .as_ref()
                .context("Missing clap_entry")?;
            ensure!(entry.clap_version.major == 1, "Expected CLAP 1.x");
            ensure!(
                entry.init.context("Missing init")?(image.path.as_ptr()),
                "CLAP entry refused init"
            );
            let factory =
                entry.get_factory.context("Missing factory")?(CLAP_PLUGIN_FACTORY_ID.as_ptr())
                    .cast::<clap_plugin_factory>()
                    .as_ref()
                    .context("Missing plug-in factory")?;
            Ok(Self {
                _image: image,
                entry,
                factory,
            })
        }
    }

    fn count(&self) -> Result<u32> {
        let n = unsafe {
            self.factory
                .get_plugin_count
                .context("Missing descriptor count")?(self.factory)
        };
        ensure!(n <= 1024, "Too many CLAP descriptors");
        Ok(n)
    }

    fn descriptor(&self, index: u32) -> Result<&clap_plugin_descriptor> {
        unsafe {
            let ptr = self
                .factory
                .get_plugin_descriptor
                .context("Missing descriptor")?(self.factory, index);
            ptr.as_ref().context("Invalid CLAP descriptor")
        }
    }

    fn create(&self, id: &str, rate: u32) -> Result<Instance> {
        let state = Box::<State>::default();
        let host = Box::new(clap_host {
            clap_version: CLAP_VERSION,
            host_data: std::ptr::from_ref(state.as_ref()).cast_mut().cast(),
            name: c"Cadence".as_ptr(),
            vendor: c"Cadence".as_ptr(),
            url: c"".as_ptr(),
            version: concat!(env!("CARGO_PKG_VERSION"), "\0").as_ptr().cast(),
            get_extension: Some(host_extension),
            request_restart: Some(restart),
            request_process: Some(wake),
            request_callback: Some(callback),
        });
        let id = CString::new(id)?;
        unsafe {
            let plugin = self
                .factory
                .create_plugin
                .context("Missing create_plugin")?(
                self.factory, host.as_ref(), id.as_ptr()
            )
            .as_ref()
            .context("CLAP refused creation")?;
            let mut device = Device {
                _host: host,
                state,
                plugin,
                inputs: 0,
                outputs: 0,
                dialect: 0,
                active: false,
                processing: false,
                params: vec![],
                latency: 0,
                steady: 0,
                events: events::List::default(),
            };
            ensure!(
                plugin.init.context("Missing CLAP init")?(plugin),
                "CLAP refused initialization"
            );
            device.configure(rate)?;
            Instance::new(device.descriptor()?, device.inputs, device.outputs, device)
        }
    }
}

impl Drop for Bundle {
    fn drop(&mut self) {
        unsafe {
            if let Some(deinit) = self.entry.deinit {
                deinit()
            }
        }
    }
}

unsafe fn text(ptr: *const c_char, len: usize) -> String {
    if ptr.is_null() {
        return String::new();
    }
    unsafe {
        let n = libc::strnlen(ptr, len);
        String::from_utf8_lossy(std::slice::from_raw_parts(ptr.cast(), n))
            .trim()
            .chars()
            .filter(|c| !c.is_control())
            .collect()
    }
}

struct Device {
    _host: Box<clap_host>,
    state: Box<State>,
    plugin: &'static clap_plugin,
    inputs: u32,
    outputs: u32,
    dialect: u32,
    active: bool,
    processing: bool,
    params: Vec<Parameter>,
    latency: u32,
    steady: i64,
    events: events::List,
}

impl Device {
    unsafe fn extension<T>(&self, name: &CStr) -> Option<&T> {
        unsafe {
            self.plugin.get_extension?(self.plugin, name.as_ptr())
                .cast::<T>()
                .as_ref()
        }
    }

    fn channels(&self, input: bool) -> Result<u32> {
        unsafe {
            let ports = self
                .extension::<clap_plugin_audio_ports>(CLAP_EXT_AUDIO_PORTS)
                .context("No CLAP audio ports")?;
            let count = ports.count.context("Missing audio ports count")?(self.plugin, input);
            if input && count == 0 {
                return Ok(0);
            }
            ensure!(count == 1, "Select a single-bus mono or stereo CLAP");
            let mut info = std::mem::zeroed();
            ensure!(
                ports.get.context("Missing audio port info")?(self.plugin, 0, input, &mut info),
                "Invalid CLAP port"
            );
            ensure!(
                matches!(info.channel_count, 1 | 2),
                "Expected mono or stereo"
            );
            Ok(info.channel_count)
        }
    }

    fn configure(&mut self, rate: u32) -> Result<()> {
        self.inputs = self.channels(true)?;
        self.outputs = self.channels(false)?;
        let p = self.plugin;
        unsafe {
            if let Some(port) = self.extension::<clap_plugin_note_ports>(CLAP_EXT_NOTE_PORTS)
                && port.count.context("Missing note ports")?(p, true) > 0
            {
                let mut info = std::mem::zeroed();
                if port.get.context("Missing note port info")?(p, 0, true, &mut info) {
                    let dialects = info.supported_dialects;
                    self.dialect = if dialects & CLAP_NOTE_DIALECT_CLAP != 0 {
                        CLAP_NOTE_DIALECT_CLAP
                    } else {
                        dialects & CLAP_NOTE_DIALECT_MIDI
                    };
                }
            }
            ensure!(
                self.inputs != 0 || self.dialect != 0,
                "Instrument has no CLAP or MIDI note input"
            );
            if let Some(params) = self.extension::<clap_plugin_params>(CLAP_EXT_PARAMS) {
                let count = params.count.context("Missing parameter count")?(p);
                ensure!(count <= 16384, "Too many CLAP parameters");
                let mut list = Vec::new();
                for index in 0..count {
                    let mut info = std::mem::zeroed();
                    ensure!(
                        params.get_info.context("Missing parameter info")?(p, index, &mut info),
                        "Bad CLAP parameter"
                    );
                    if info.flags & (CLAP_PARAM_IS_READONLY | CLAP_PARAM_IS_HIDDEN) != 0
                        || info.min_value == info.max_value
                    {
                        continue;
                    }
                    let mut initial = info.default_value;
                    if let Some(get) = params.get_value
                        && !get(p, info.id, &mut initial)
                    {
                        initial = info.default_value;
                    }
                    list.push(Parameter {
                        id: info.id,
                        name: text(info.name.as_ptr(), info.name.len()),
                        module: text(info.module.as_ptr(), 512),
                        min: info.min_value,
                        max: info.max_value,
                        default: initial,
                        stepped: info.flags & CLAP_PARAM_IS_STEPPED != 0,
                        automatable: info.flags & CLAP_PARAM_IS_AUTOMATABLE != 0,
                    });
                }
                self.params = list;
            }
            ensure!(
                p.activate.context("Missing activate")?(p, rate as f64, BLOCK as u32, BLOCK as u32),
                "CLAP refused this audio rate"
            );
            self.active = true;
            if let Some(latency) = self.extension::<clap_plugin_latency>(CLAP_EXT_LATENCY) {
                let frames = latency.get.context("Missing latency")?(p);
                ensure!(frames <= 192000, "Excessive CLAP latency");
                self.latency = frames;
            }
            self.state.audio.set(true);
            ensure!(
                p.start_processing.context("Missing start_processing")?(p),
                "CLAP refused audio processing"
            );
            self.processing = true;
            self.state.audio.set(false);
        }
        Ok(())
    }

    fn descriptor(&mut self) -> Result<Descriptor> {
        let desc = unsafe { self.plugin.desc.as_ref() }.context("Missing CLAP info")?;
        let descriptor = unsafe {
            Descriptor {
                class_id: text(desc.id, 512),
                name: text(desc.name, 256).chars().take(64).collect(),
                vendor: text(desc.vendor, 256),
                version: text(desc.version, 256),
                latency_48k: self.latency,
                latency_44100: self.latency,
                kind: if self.inputs == 0 {
                    PluginKind::Instrument
                } else {
                    PluginKind::Effect
                },
                params: std::mem::take(&mut self.params),
            }
        };
        Ok(descriptor)
    }
}

impl Processor for Device {
    fn render(
        &mut self,
        block: &Block,
        changes: &mut [Change],
        input: &mut [*mut f32; 2],
        output: &mut [*mut f32; 2],
    ) -> Result<()> {
        let p = self.plugin;
        if self.state.callback.replace(false)
            && let Some(run) = p.on_main_thread
        {
            unsafe { run(p) };
        }
        ensure!(
            !self.state.restart.get(),
            "Plug-in requested a live port or latency change"
        );
        self.state.audio.set(true);
        if block.reset {
            unsafe { p.reset.context("Missing CLAP reset")?(p) };
        }
        self.events.fill(changes, self.dialect, block);
        let (input_events, output_events) = self.events.ports();
        let buffer = |data32, channel_count| clap_audio_buffer {
            data32,
            data64: null_mut(),
            channel_count,
            latency: 0,
            constant_mask: 0,
        };
        let ins = buffer(input.as_mut_ptr(), self.inputs);
        let mut outs = buffer(output.as_mut_ptr(), self.outputs);
        let transport = events::transport(block);
        let processing = clap_process {
            steady_time: self.steady,
            frames_count: BLOCK as u32,
            transport: &transport,
            audio_inputs: if self.inputs == 0 { null() } else { &ins },
            audio_outputs: &mut outs,
            audio_inputs_count: u32::from(self.inputs != 0),
            audio_outputs_count: 1,
            in_events: &input_events,
            out_events: &output_events,
        };
        let status = unsafe { p.process.context("Missing CLAP process")?(p, &processing) };
        self.state.audio.set(false);
        ensure!((1..=4).contains(&status), "CLAP processing failed");
        self.steady += BLOCK as i64;
        Ok(())
    }
}

impl Drop for Device {
    fn drop(&mut self) {
        unsafe {
            self.state.audio.set(true);
            if self.processing
                && let Some(stop) = self.plugin.stop_processing
            {
                stop(self.plugin)
            }
            self.state.audio.set(false);
            if self.active
                && let Some(deactivate) = self.plugin.deactivate
            {
                deactivate(self.plugin)
            }
            if let Some(destroy) = self.plugin.destroy {
                destroy(self.plugin)
            }
        }
    }
}
