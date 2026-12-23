//! Safe binding to the Grid kernel in `blood/sound`. Empty unless the `link` feature is on.
#![cfg(feature = "link")]

use std::sync::atomic::{AtomicU64, Ordering};

pub const MAX_OPS: usize = 32;
pub const BUS: usize = MAX_OPS + 1;
pub const MAX_FRAMES: usize = 4096;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Op {
    pub kind: u8,
    pub mode: u8,
    pub a: u8,
    pub b: u8,
    pub c: u8,
    pub length: u8,
    pub hits: u8,
    pub rotate: u8,
    pub rate: f64,
    pub p: [f32; 8],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Cell {
    pub phase: f64,
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub rng: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Gate {
    pub high: bool,
    pub rising: bool,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Frame {
    pub song: f64,
    pub note: f64,
    pub bar: f64,
    pub step: f32,
    pub velocity: f32,
    pub key: f32,
    pub random: f32,
    pub input: [f32; 2],
    pub morph: f32,
    pub motion: f32,
    pub tone: f32,
    pub resonance: f32,
    pub width: f32,
    pub bend: i16,
    pub wheel: u8,
    pub pressure: u8,
    pub brightness: u8,
    pub expression: u8,
    pub gate: u8,
}

const _: () = {
    assert!(size_of::<Op>() == 48 && align_of::<Op>() == 8);
    assert!(size_of::<Cell>() == 24 && align_of::<Cell>() == 8);
    assert!(size_of::<Gate>() == 2 && align_of::<Gate>() == 1);
    assert!(size_of::<Frame>() == 80 && align_of::<Frame>() == 8);
};

type Run = unsafe extern "C" fn(
    ops: *const Op,
    ops_len: usize,
    cells: *mut Cell,
    cells_len: usize,
    gates: *mut Gate,
    gates_len: usize,
    frames: *const Frame,
    frames_len: usize,
    buses: *mut f32,
    buses_len: usize,
) -> u32;

mod sys {
    use super::*;

    unsafe extern "C" {
        pub fn cadence_grid_check_v1(ops: *const Op, n: usize) -> u32;
        pub fn cadence_grid_run_v1(
            ops: *const Op,
            ops_len: usize,
            cells: *mut Cell,
            cells_len: usize,
            gates: *mut Gate,
            gates_len: usize,
            frames: *const Frame,
            frames_len: usize,
            buses: *mut f32,
            buses_len: usize,
        ) -> u32;
        pub fn cadence_grid_tick_v1(
            ops: *const Op,
            ops_len: usize,
            cells: *mut Cell,
            cells_len: usize,
            gates: *mut Gate,
            gates_len: usize,
            frames: *const Frame,
            frames_len: usize,
            buses: *mut f32,
            buses_len: usize,
        ) -> u32;
    }
}

static REFUSED: AtomicU64 = AtomicU64::new(0);

/// Blocks the kernel refused since launch. Anything but zero is a defect.
pub fn refused() -> u64 {
    REFUSED.load(Ordering::Relaxed)
}

pub fn supported() -> bool {
    is_x86_feature_detected!("avx2")
        && is_x86_feature_detected!("fma")
        && is_x86_feature_detected!("f16c")
        && is_x86_feature_detected!("bmi1")
        && is_x86_feature_detected!("bmi2")
        && is_x86_feature_detected!("lzcnt")
        && is_x86_feature_detected!("movbe")
}

/// Instructions the kernel has already accepted.
#[derive(Clone, Debug, PartialEq)]
pub struct Kernel(Box<[Op]>);

impl Kernel {
    /// None when this CPU lacks the x86-64-v3 features Blood targets, or the kernel refuses `ops`.
    pub fn new(ops: Box<[Op]>) -> Option<Self> {
        if !supported() {
            return None;
        }
        // SAFETY: an immutable slice, only read during the call.
        let accepted = unsafe { sys::cadence_grid_check_v1(ops.as_ptr(), ops.len()) };
        (accepted == 1).then_some(Self(ops))
    }

    /// Advances one frame through the bare entry: no thread-local state and no trap boundary, so
    /// the renderer can call it for every voice and sample.
    pub fn tick(
        &self,
        cells: &mut [Cell; MAX_OPS],
        gates: &mut [Gate; MAX_OPS],
        frame: &Frame,
        bus: &mut [f32; BUS],
    ) -> bool {
        self.call(
            sys::cadence_grid_tick_v1,
            cells,
            gates,
            std::slice::from_ref(frame),
            bus,
        )
    }

    /// Advances up to `MAX_FRAMES` frames and writes one cable bus per frame.
    pub fn run(
        &self,
        cells: &mut [Cell; MAX_OPS],
        gates: &mut [Gate; MAX_OPS],
        frames: &[Frame],
        buses: &mut [[f32; BUS]],
    ) -> bool {
        self.call(
            sys::cadence_grid_run_v1,
            cells,
            gates,
            frames,
            buses.as_flattened_mut(),
        )
    }

    /// Returns false, and counts it, if the kernel refused the block.
    fn call(
        &self,
        entry: Run,
        cells: &mut [Cell; MAX_OPS],
        gates: &mut [Gate; MAX_OPS],
        frames: &[Frame],
        buses: &mut [f32],
    ) -> bool {
        // SAFETY: both entries share this signature. Every pointer comes from a live Rust
        // reference with its own length, the mutable ones are exclusive, layouts are asserted
        // above, and the kernel keeps none of them. `new` had the kernel check every index.
        let ran = unsafe {
            entry(
                self.0.as_ptr(),
                self.0.len(),
                cells.as_mut_ptr(),
                self.0.len(),
                gates.as_mut_ptr(),
                self.0.len(),
                frames.as_ptr(),
                frames.len(),
                buses.as_mut_ptr(),
                buses.len(),
            )
        } == 1;
        if !ran {
            REFUSED.fetch_add(1, Ordering::Relaxed);
        }
        ran
    }
}
