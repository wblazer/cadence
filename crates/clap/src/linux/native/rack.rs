use super::*;
use std::{collections::HashMap, fs::File, os::fd::AsRawFd};

pub(super) struct Image {
    _file: File,
    pub(super) handle: *mut c_void,
    pub(super) path: CString,
}

impl Image {
    fn load(file: File) -> Result<Self> {
        let path = CString::new(format!("/proc/self/fd/{}", file.as_raw_fd()))?;
        let handle = unsafe { libc::dlopen(path.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL) };
        if handle.is_null() {
            let err = unsafe { libc::dlerror() };
            anyhow::bail!("Cannot load plug-in: {}", unsafe { text(err, 192) });
        }
        Ok(Self {
            _file: file,
            handle,
            path,
        })
    }
}

impl Drop for Image {
    fn drop(&mut self) {
        unsafe { libc::dlclose(self.handle) };
    }
}

enum Module {
    Clap(Bundle),
    Vst3(vst3::Module),
}

impl Module {
    fn list(&self) -> Result<Vec<String>> {
        match self {
            Self::Clap(bundle) => (0..bundle.count()?)
                .map(|i| Ok(unsafe { text(bundle.descriptor(i)?.id, 512) }))
                .collect(),
            Self::Vst3(module) => module.list(),
        }
    }

    fn create(&self, id: &str, rate: u32) -> Result<Instance> {
        match self {
            Self::Clap(bundle) => bundle.create(id, rate),
            Self::Vst3(module) => module.create(id, rate),
        }
    }
}

pub(super) struct Change {
    pub(super) id: u32,
    start: f64,
    end: Option<f64>,
    stepped: bool,
    pub(super) max: f64,
    sent: Option<f64>,
}

impl Change {
    pub(super) fn next(&mut self, motion: f32) -> Option<f64> {
        let mut value = self.start;
        if let Some(end) = self.end {
            value += (end - value) * motion as f64;
        }
        if self.stepped {
            value = value.round();
        }
        if self.sent == Some(value) {
            return None;
        }
        self.sent = Some(value);
        Some(value)
    }
}

pub(super) trait Processor {
    fn render(
        &mut self,
        block: &Block,
        changes: &mut [Change],
        input: &mut [*mut f32; 2],
        output: &mut [*mut f32; 2],
    ) -> Result<()>;
}

pub(super) struct Instance {
    processor: Box<dyn Processor>,
    descriptor: Descriptor,
    inputs: u32,
    outputs: u32,
    changes: Vec<Change>,
    dry: Vec<[f32; 2]>,
    cursor: usize,
    wet: f32,
}

impl Instance {
    pub(super) fn new(
        descriptor: Descriptor,
        inputs: u32,
        outputs: u32,
        processor: impl Processor + 'static,
    ) -> Result<Self> {
        descriptor.validate()?;
        ensure!(
            inputs <= 2 && matches!(outputs, 1 | 2),
            "Expected mono or stereo"
        );
        Ok(Self {
            processor: Box::new(processor),
            dry: vec![[0.; 2]; descriptor.latency_48k as usize],
            descriptor,
            inputs,
            outputs,
            changes: vec![],
            cursor: 0,
            wet: 1.,
        })
    }

    fn update(&mut self, slot: &Plugin) -> Result<()> {
        self.descriptor.check(slot)?;
        let values: HashMap<_, _> = slot.params.iter().map(|p| (p.id, p)).collect();
        let previous: HashMap<_, _> = self.changes.drain(..).map(|p| (p.id, p.sent)).collect();
        for p in &self.descriptor.params {
            let value = values.get(&p.id);
            if value.is_none() && !previous.contains_key(&p.id) {
                continue;
            }
            self.changes.push(Change {
                id: p.id,
                stepped: p.stepped,
                max: p.max,
                start: value.map_or(p.default, |v| v.value),
                end: value.and_then(|v| v.motion),
                sent: previous.get(&p.id).copied().flatten(),
            });
        }
        self.wet = slot.wet;
        Ok(())
    }

    fn process(&mut self, block: &mut Block) -> Result<()> {
        if block.reset {
            self.dry.fill([0.; 2]);
            self.cursor = 0;
            for change in &mut self.changes {
                change.sent = None;
            }
        }
        let (mut left, mut right) = ([0.; BLOCK], [0.; BLOCK]);
        for (i, &[l, r]) in block.frames.iter().enumerate() {
            left[i] = if self.inputs == 1 { (l + r) * 0.5 } else { l };
            right[i] = r;
        }
        let (mut a, mut b) = ([0f32; BLOCK], [0f32; BLOCK]);
        self.processor.render(
            block,
            &mut self.changes,
            &mut [left.as_mut_ptr(), right.as_mut_ptr()],
            &mut [a.as_mut_ptr(), b.as_mut_ptr()],
        )?;
        for (i, dry) in block.frames.iter_mut().enumerate() {
            let wet = [a[i], if self.outputs == 1 { a[i] } else { b[i] }];
            if !self.dry.is_empty() {
                std::mem::swap(dry, &mut self.dry[self.cursor]);
                self.cursor = (self.cursor + 1) % self.dry.len();
            }
            for (value, out) in dry.iter_mut().zip(wet) {
                ensure!(out.is_finite() && out.abs() <= 64., "Unsafe plug-in output");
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

#[derive(Default)]
pub(in crate::linux) struct Chain {
    devices: Vec<Instance>,
    modules: HashMap<String, Module>,
}

impl Chain {
    pub(in crate::linux) fn update(&mut self, slots: Vec<Plugin>) -> Result<()> {
        ensure!(slots.len() == self.devices.len(), "Plug-in chain changed");
        for (dev, slot) in self.devices.iter_mut().zip(slots) {
            dev.update(&slot)?;
        }
        Ok(())
    }

    pub(in crate::linux) fn process(&mut self, block: &mut Block) -> Result<()> {
        for dev in &mut self.devices {
            dev.process(block)?;
        }
        Ok(())
    }
}

pub(in crate::linux) fn open(request: Open) -> Result<(Ready, Chain)> {
    let mut chain = Chain::default();
    let mut files = HashMap::new();
    let mut total = 0;
    let mut stage = |binary: &Candidate| -> Result<()> {
        if !files.contains_key(&binary.sha256) {
            let image = sandbox::image(binary)?;
            total += image.metadata()?.len();
            ensure!(total <= 256 << 20, "Plug-in rack images exceed 256 MiB");
            files.insert(binary.sha256.clone(), (binary.format(), image));
        }
        Ok(())
    };
    match &request {
        Open::List(binary) | Open::Probe(binary, _) => stage(binary)?,
        Open::Play { devices, .. } => {
            for (binary, _, _) in devices {
                stage(binary)?;
            }
        }
    }
    let sealed_only = files.values().any(|(format, _)| *format == Format::Vst3);
    sandbox::restrict(sealed_only)?;
    for (hash, (format, file)) in files {
        let image = Image::load(file)?;
        let module = match format {
            Format::Clap => Module::Clap(Bundle::load(image)?),
            Format::Vst3 => Module::Vst3(vst3::Module::load(image)?),
        };
        chain.modules.insert(hash, module);
    }
    let response = match request {
        Open::List(binary) => Ready::List(chain.modules[&binary.sha256].list()?),
        Open::Probe(binary, id) => {
            let module = &chain.modules[&binary.sha256];
            let mut device = module.create(&id, 48000)?;
            device.process(&mut Block::default())?;
            let mut desc = device.descriptor.clone();
            if desc.latency_48k != 0 {
                drop(device);
                if let Ok(second) = module.create(&id, 44100) {
                    desc.latency_44100 = second.dry.len() as u32;
                }
            } else {
                chain.devices.push(device);
            }
            Ready::Probe(desc)
        }
        Open::Play { devices, rate } => {
            for (binary, id, slot) in devices {
                let mut device = chain.modules[&binary.sha256].create(&id, rate)?;
                ensure!(id == device.descriptor.class_id, "Plug-in class changed");
                device.update(&slot)?;
                chain.devices.push(device);
            }
            Ready::Play(chain.devices.iter().map(|d| d.dry.len()).sum())
        }
    };
    Ok((response, chain))
}
