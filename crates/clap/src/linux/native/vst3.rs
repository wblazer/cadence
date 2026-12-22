use super::*;
use std::fmt::Write;

#[repr(C)]
struct Class {
    id: [u8; 16],
    name: [c_char; 64],
    vendor: [c_char; 64],
    version: [c_char; 64],
}

impl Class {
    fn id(&self) -> String {
        self.id
            .iter()
            .fold(String::with_capacity(32), |mut s, byte| {
                write!(s, "{byte:02x}").unwrap();
                s
            })
    }
}

#[repr(C)]
#[derive(Default)]
struct Layout {
    inputs: u32,
    outputs: u32,
    latency: u32,
    parameters: i32,
}

#[repr(C)]
struct Control {
    id: u32,
    steps: i32,
    value: f64,
    name: [u16; 128],
    automation: i32,
}

impl Control {
    fn parameter(&self) -> Result<Parameter> {
        ensure!((0.0..=1.0).contains(&self.value), "Invalid .vst3 default");
        let len = self.name.iter().position(|&c| c == 0).unwrap_or(128);
        let name = String::from_utf16_lossy(&self.name[..len])
            .trim()
            .chars()
            .filter(|c| !c.is_control())
            .collect();
        let stepped = self.steps > 0;
        let max = f64::from(self.steps.max(1));
        Ok(Parameter {
            id: self.id,
            name,
            module: String::new(),
            min: 0.,
            max,
            stepped,
            default: if stepped {
                (self.value * max).round()
            } else {
                self.value
            },
            automatable: self.automation != 0,
        })
    }
}

#[repr(C)]
struct Point {
    id: u32,
    value: f64,
}

#[repr(C)]
struct Packet {
    beat: f64,
    bpm: f64,
    seconds: f64,
    notes: *const Note,
    points: *const Point,
    note_count: i32,
    point_count: i32,
    playing: i32,
    reset: i32,
}

unsafe extern "C" {
    fn cadence_vst3_load(
        handle: *mut c_void,
        module: *mut *mut c_void,
        count: *mut i32,
    ) -> *const c_char;
    fn cadence_vst3_unload(module: *mut c_void);
    fn cadence_vst3_class(module: *mut c_void, index: i32) -> *const Class;
    fn cadence_vst3_create(
        module: *mut c_void,
        index: i32,
        rate: u32,
        frames: i32,
        layout: *mut Layout,
        device: *mut *mut c_void,
    ) -> *const c_char;
    fn cadence_vst3_destroy(device: *mut c_void);
    fn cadence_vst3_control(device: *mut c_void, index: i32) -> *const Control;
    fn cadence_vst3_process(
        device: *mut c_void,
        packet: *const Packet,
        input: *mut *mut f32,
        output: *mut *mut f32,
    ) -> *const c_char;
}

unsafe fn check_error(error: *const c_char) -> Result<()> {
    ensure!(error.is_null(), "{}", unsafe { text(error, 192) });
    Ok(())
}

pub(super) struct Module {
    _image: Image,
    raw: *mut c_void,
    count: i32,
}

impl Module {
    pub(super) fn load(image: Image) -> Result<Self> {
        let mut raw = null_mut();
        let mut count = 0;
        unsafe { check_error(cadence_vst3_load(image.handle, &mut raw, &mut count))? };
        let module = Self {
            _image: image,
            raw,
            count,
        };
        ensure!((1..=1024).contains(&count), "Expected 1–1024 audio classes");
        Ok(module)
    }

    fn classes(&self) -> impl Iterator<Item = (i32, &Class)> {
        (0..self.count).map(|i| (i, unsafe { &*cadence_vst3_class(self.raw, i) }))
    }

    pub(super) fn list(&self) -> Result<Vec<String>> {
        let mut seen = std::collections::HashSet::new();
        self.classes()
            .map(|(_, class)| {
                ensure!(seen.insert(class.id), "Repeated .vst3 class ID");
                Ok(class.id())
            })
            .collect()
    }

    pub(super) fn create(&self, id: &str, rate: u32) -> Result<Instance> {
        let (index, class) = self
            .classes()
            .find(|(_, class)| class.id() == id)
            .context("Missing .vst3 audio class")?;
        let mut layout = Layout::default();
        let mut raw = null_mut();
        unsafe {
            check_error(cadence_vst3_create(
                self.raw,
                index,
                rate,
                BLOCK as i32,
                &mut layout,
                &mut raw,
            ))?;
        }
        let device = Device {
            raw,
            points: Vec::with_capacity(layout.parameters as usize),
        };
        let params = (0..layout.parameters)
            .map(|i| unsafe { (*cadence_vst3_control(raw, i)).parameter() })
            .collect::<Result<Vec<_>>>()?;
        let descriptor = Descriptor {
            class_id: class.id(),
            name: unsafe { text(class.name.as_ptr(), 64) },
            vendor: unsafe { text(class.vendor.as_ptr(), 64) },
            version: unsafe { text(class.version.as_ptr(), 64) },
            kind: if layout.inputs == 0 {
                PluginKind::Instrument
            } else {
                PluginKind::Effect
            },
            latency_48k: layout.latency,
            latency_44100: layout.latency,
            params,
        };
        Instance::new(descriptor, layout.inputs, layout.outputs, device)
    }
}

impl Drop for Module {
    fn drop(&mut self) {
        unsafe { cadence_vst3_unload(self.raw) };
    }
}

struct Device {
    raw: *mut c_void,
    points: Vec<Point>,
}

impl Processor for Device {
    fn render(
        &mut self,
        block: &Block,
        changes: &mut [Change],
        input: &mut [*mut f32; 2],
        output: &mut [*mut f32; 2],
    ) -> Result<()> {
        self.points.clear();
        for change in changes {
            if let Some(value) = change.next(block.motion) {
                self.points.push(Point {
                    id: change.id,
                    value: (value / change.max).clamp(0., 1.),
                });
            }
        }
        let packet = Packet {
            beat: block.beat,
            bpm: block.bpm,
            seconds: block.seconds,
            notes: block.notes.as_ptr(),
            points: self.points.as_ptr(),
            note_count: block.count as i32,
            point_count: self.points.len() as i32,
            playing: block.playing.into(),
            reset: block.reset.into(),
        };
        unsafe {
            check_error(cadence_vst3_process(
                self.raw,
                &packet,
                input.as_mut_ptr(),
                output.as_mut_ptr(),
            ))
        }
    }
}

impl Drop for Device {
    fn drop(&mut self) {
        unsafe { cadence_vst3_destroy(self.raw) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn controller_step_ranges_round_trip_without_changing_continuous_defaults() {
        let mut control = Control {
            id: 8,
            steps: 7,
            value: 3. / 7.,
            name: [0; 128],
            automation: 1,
        };
        control.name[..4].copy_from_slice(&[0x03a9, 0x20, 0xd834, 0xdd1e]);
        let p = control.parameter().unwrap();
        assert_eq!(p.name, "Ω 𝄞");
        assert_eq!((p.min, p.default, p.max), (0., 3., 7.));
        assert!(p.stepped && p.automatable);
        control.steps = 0;
        let p = control.parameter().unwrap();
        assert!(!p.stepped);
        assert_eq!((p.min, p.default, p.max), (0., 3. / 7., 1.));
        control.value = f64::NAN;
        assert!(control.parameter().is_err());
    }
}
