use anyhow::{Context, Result, ensure};
use std::{ffi::c_void, ptr::NonNull};

type Frame = [f32; 2];

unsafe extern "C" {
    fn cadence_stretch_new(
        rate: i32,
        pitch: f32,
        drums: bool,
        ahead: &mut i32,
        delay: &mut i32,
    ) -> *mut c_void;
    fn cadence_stretch_process(
        processor: *mut c_void,
        src: *const Frame,
        n: i32,
        dst: *mut Frame,
        m: i32,
    ) -> bool;
    fn cadence_stretch_delete(processor: *mut c_void);
}

pub struct Spectra {
    handle: NonNull<c_void>,
    pub ahead: usize,
    pub delay: usize,
}

impl Spectra {
    pub fn new(rate: u32, semitones: f32, drums: bool) -> Result<Self> {
        ensure!((8000..=192000).contains(&rate), "Unsupported sample rate");
        ensure!(
            (-24.0..=24.0).contains(&semitones),
            "Pitch must be within two octaves"
        );
        let (mut ahead, mut delay) = (0, 0);
        let raw =
            unsafe { cadence_stretch_new(rate as i32, semitones, drums, &mut ahead, &mut delay) };
        Ok(Self {
            handle: NonNull::new(raw).context("Could not start the stretch processor")?,
            ahead: ahead as usize,
            delay: delay as usize,
        })
    }

    pub fn process(&mut self, input: &[Frame], output: &mut [Frame]) -> Result<()> {
        ensure!(
            input.len() <= 65536 && output.len() <= 65536,
            "Stretch block too large"
        );
        ensure!(
            input.iter().flatten().all(|v| v.abs() <= 4.),
            "Invalid stretch input"
        );
        let ok = unsafe {
            cadence_stretch_process(
                self.handle.as_ptr(),
                input.as_ptr(),
                input.len() as i32,
                output.as_mut_ptr(),
                output.len() as i32,
            )
        };
        ensure!(
            ok && output.iter().flatten().all(|v| v.is_finite()),
            "Stretch processing failed"
        );
        Ok(())
    }
}

impl Drop for Spectra {
    fn drop(&mut self) {
        unsafe { cadence_stretch_delete(self.handle.as_ptr()) }
    }
}
