mod events;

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
    collections::HashMap,
    ffi::{CStr, CString, c_char, c_void},
    fs::File,
    os::fd::AsRawFd,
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
    _file: File,
    handle: *mut c_void,
    entry: &'static clap_plugin_entry,
    factory: &'static clap_plugin_factory,
}

impl Bundle {
    fn load(file: File) -> Result<Self> {
        let path = CString::new(format!("/proc/self/fd/{}", file.as_raw_fd()))?;
        unsafe {
            let handle = libc::dlopen(path.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL);
            if handle.is_null() {
                let err = libc::dlerror();
                let text = if err.is_null() {
                    "unknown library".into()
                } else {
                    CStr::from_ptr(err).to_string_lossy()
                };
                anyhow::bail!("Cannot load CLAP: {text}");
            }
            let entry = libc::dlsym(handle, c"clap_entry".as_ptr())
                .cast::<clap_plugin_entry>()
                .as_ref()
                .context("Missing clap_entry")?;
            ensure!(entry.clap_version.major == 1, "Expected CLAP 1.x");
            ensure!(
                entry.init.context("Missing init")?(path.as_ptr()),
                "CLAP entry refused init"
            );
            let factory =
                entry.get_factory.context("Missing factory")?(CLAP_PLUGIN_FACTORY_ID.as_ptr())
                    .cast::<clap_plugin_factory>()
                    .as_ref()
                    .context("Missing plug-in factory")?;
            Ok(Self {
                _file: file,
                handle,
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

    fn create(&self, id: &str, rate: u32) -> Result<Device> {
        let state = Box::<State>::default();
        let host = Box::new(clap_host {
            clap_version: CLAP_VERSION,
            host_data: std::ptr::from_ref(state.as_ref()).cast_mut().cast(),
            name: c"Cadence".as_ptr(),
            vendor: c"Cadence".as_ptr(),
            url: c"".as_ptr(),
            version: c"0.1".as_ptr(),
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
                changes: vec![],
                dry: vec![],
                cursor: 0,
                wet: 1.,
                steady: 0,
                events: events::List::default(),
            };
            ensure!(
                plugin.init.context("Missing CLAP init")?(plugin),
                "CLAP refused initialization"
            );
            device.configure(rate)?;
            Ok(device)
        }
    }
}

impl Drop for Bundle {
    fn drop(&mut self) {
        unsafe {
            if let Some(deinit) = self.entry.deinit {
                deinit()
            }
            libc::dlclose(self.handle);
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

struct Change {
    id: u32,
    start: f64,
    end: Option<f64>,
    stepped: bool,
    sent: Option<f64>,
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
    changes: Vec<Change>,
    dry: Vec<[f32; 2]>,
    cursor: usize,
    wet: f32,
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
                self.dry.resize(frames as usize, [0.; 2]);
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

    fn descriptor(&self) -> Result<Descriptor> {
        let desc = unsafe { self.plugin.desc.as_ref() }.context("Missing CLAP info")?;
        let descriptor = unsafe {
            Descriptor {
                clap_id: text(desc.id, 512),
                name: text(desc.name, 256).chars().take(64).collect(),
                vendor: text(desc.vendor, 256),
                version: text(desc.version, 256),
                latency_48k: self.dry.len() as u32,
                latency_44100: self.dry.len() as u32,
                kind: if self.inputs == 0 {
                    PluginKind::Instrument
                } else {
                    PluginKind::Effect
                },
                params: self.params.clone(),
            }
        };
        descriptor.validate()?;
        Ok(descriptor)
    }

    fn update(&mut self, slot: &Plugin) -> Result<()> {
        self.descriptor()?.check(slot)?;
        let values: HashMap<_, _> = slot.params.iter().map(|p| (p.id, p)).collect();
        let previous: HashMap<_, _> = self.changes.drain(..).map(|p| (p.id, p.sent)).collect();
        for p in &self.params {
            let value = values.get(&p.id);
            if value.is_none() && !previous.contains_key(&p.id) {
                continue;
            }
            self.changes.push(Change {
                id: p.id,
                stepped: p.stepped,
                start: value.map_or(p.default, |v| v.value),
                end: value.and_then(|v| v.motion),
                sent: previous.get(&p.id).copied().flatten(),
            });
        }
        self.wet = slot.wet;
        Ok(())
    }

    fn process(&mut self, block: &mut Block) -> Result<()> {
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
            self.dry.fill([0.; 2]);
            self.cursor = 0;
            for change in &mut self.changes {
                change.sent = None;
            }
        }
        self.events.fill(&mut self.changes, self.dialect, block);
        let (input_events, output_events) = self.events.ports();
        let (mut left, mut right) = ([0.; BLOCK], [0.; BLOCK]);
        for (i, &[l, r]) in block.frames.iter().enumerate() {
            left[i] = if self.inputs == 1 { (l + r) * 0.5 } else { l };
            right[i] = r;
        }
        let (mut a, mut b) = ([0f32; BLOCK], [0f32; BLOCK]);
        let mut input = [left.as_mut_ptr(), right.as_mut_ptr()];
        let mut output = [a.as_mut_ptr(), b.as_mut_ptr()];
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
        for (i, dry) in block.frames.iter_mut().enumerate() {
            let wet = [a[i], if self.outputs == 1 { a[i] } else { b[i] }];
            if !self.dry.is_empty() {
                std::mem::swap(dry, &mut self.dry[self.cursor]);
                self.cursor = (self.cursor + 1) % self.dry.len();
            }
            for (value, out) in dry.iter_mut().zip(wet) {
                ensure!(out.is_finite() && out.abs() <= 64., "Unsafe CLAP output");
                if self.inputs == 0 {
                    *value += out * self.wet;
                } else {
                    *value = *value * (1. - self.wet) + out * self.wet;
                }
            }
        }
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

#[derive(Default)]
pub(super) struct Chain {
    devices: Vec<Device>,
    bundles: HashMap<String, Bundle>,
}

impl Chain {
    pub(super) fn update(&mut self, slots: Vec<Plugin>) -> Result<()> {
        ensure!(slots.len() == self.devices.len(), "CLAP chain changed");
        for (dev, slot) in self.devices.iter_mut().zip(slots) {
            dev.update(&slot)?;
        }
        Ok(())
    }

    pub(super) fn process(&mut self, block: &mut Block) -> Result<()> {
        for dev in &mut self.devices {
            dev.process(block)?;
        }
        Ok(())
    }
}

pub(super) fn open(request: Open) -> Result<(Ready, Chain)> {
    let mut chain = Chain::default();
    let mut files = HashMap::new();
    match &request {
        Open::List(binary) | Open::Probe(binary, _) => {
            files.insert(binary.sha256.clone(), sandbox::image(binary)?);
        }
        Open::Play { devices, .. } => {
            let mut total = 0;
            for (binary, _, _) in devices {
                if !files.contains_key(&binary.sha256) {
                    let image = sandbox::image(binary)?;
                    total += image.metadata()?.len();
                    ensure!(total <= 256 << 20, "CLAP rack images exceed 256 MiB");
                    files.insert(binary.sha256.clone(), image);
                }
            }
        }
    }
    sandbox::restrict()?;
    for (hash, file) in files {
        chain.bundles.insert(hash, Bundle::load(file)?);
    }
    let response = match request {
        Open::List(binary) => {
            let bundle = &chain.bundles[&binary.sha256];
            let mut ids = vec![];
            for i in 0..bundle.count()? {
                ids.push(unsafe { text(bundle.descriptor(i)?.id, 512) });
            }
            Ready::List(ids)
        }
        Open::Probe(binary, id) => {
            let bundle = &chain.bundles[&binary.sha256];
            let mut device = bundle.create(&id, 48000)?;
            let mut desc = device.descriptor()?;
            device.process(&mut Block::default())?;
            if desc.latency_48k != 0 {
                drop(device);
                if let Ok(second) = bundle.create(&id, 44100) {
                    desc.latency_44100 = second.dry.len() as u32;
                }
            } else {
                chain.devices.push(device);
            }
            Ready::Probe(desc)
        }
        Open::Play { devices, rate } => {
            for (binary, id, slot) in devices {
                let mut device = chain.bundles[&binary.sha256].create(&id, rate)?;
                device.update(&slot)?;
                chain.devices.push(device);
            }
            Ready::Play(chain.devices.iter().map(|d| d.dry.len()).sum())
        }
    };
    Ok((response, chain))
}
