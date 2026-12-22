use super::*;
use crate::{
    MediaWriter,
    render::{Plan, Renderer},
};
use cadence_core::{AudioRegion, Author, Clip, Media, Project, Session, Track};

fn signal(i: usize, take: usize) -> Frame {
    let a = (((i * (take + 1)) % 240) as f32 - 120.) / 600.;
    let b = (((i * (take + 1)) % 360) as f32 - 180.) / 900.;
    [a, b]
}

fn rss() -> usize {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| {
            s.lines()
                .find(|l| l.starts_with("VmRSS:"))?
                .split_whitespace()
                .nth(1)?
                .parse()
                .ok()
        })
        .unwrap_or_default()
}

#[test]
fn ring_overrun_stops_at_the_first_gap_and_returns_a_contiguous_take() {
    let d = tempfile::tempdir().unwrap();
    let mut writer = MediaWriter::recording(d.path(), 8000, "Interrupted").unwrap();
    let (mut recorder, mut capture) = Recorder::buffered(80000, 8000, true);
    let audio = vec![0.2; 25000];
    let stats = allocation_counter::measure(|| capture.accept(&audio, 1));
    assert_eq!((stats.count_total, stats.count_current), (0, 0));
    let status = recorder.status();
    assert!(status.failed);
    assert_eq!(status.dropped_frames, 1000);
    recorder.drain(&mut writer).unwrap();
    capture.accept(&[0.9; 512], 1);
    recorder.stop_into(&mut writer).unwrap();
    let sample = writer.finish("Prefix".into(), 0).unwrap();
    assert_eq!(sample.frame_count(), 24000);
    assert!((sample.peaks(0..24000).height() - 0.2).abs() < 0.001);
}

#[test]
#[ignore = "large synthetic soak: about 321 MiB temporary audio"]
fn long_capture_and_simultaneous_streams() {
    let dir = tempfile::tempdir().unwrap();
    let mut p = Project {
        bpm: 120.,
        length: 900.,
        loop_end: 900.,
        looping: false,
        ..Default::default()
    };
    let before = rss();
    let started = Instant::now();
    for (take, seconds) in [450, 212, 212].into_iter().enumerate() {
        let n = seconds * 48000;
        let name = format!("Test take {}", take + 1);
        let mut writer = MediaWriter::recording(dir.path(), 48000, &name).unwrap();
        let (mut recorder, mut input) = Recorder::buffered(n, 48000, true);
        assert_eq!(input.ring.slots(), 144000);
        let mut block = [[0.; 2]; 256];
        for start in (0..n).step_by(256) {
            let dst = &mut block[..(n - start).min(256)];
            for (i, frame) in dst.iter_mut().enumerate() {
                *frame = signal(start + i, take);
            }
            if start.is_multiple_of(65536) {
                let stats = allocation_counter::measure(|| input.accept(dst.as_flattened(), 2));
                assert_eq!((stats.count_total, stats.count_current), (0, 0));
            } else {
                input.accept(dst.as_flattened(), 2);
            }
            if start.is_multiple_of(8192) {
                recorder.drain(&mut writer).unwrap();
            }
        }
        let status = recorder.stop_into(&mut writer).unwrap();
        assert!(status.full && !status.failed);
        assert_eq!(status.dropped_frames, 0);
        let sample = writer.finish(name, MAX_SAMPLE_FRAMES).unwrap();
        assert_eq!(sample.frame_count(), n);
        assert!(sample.frames.is_empty());
        assert!(sample.peaks(n - 8192..n).height() > 0.19);
        let mut tail = [[0.; 2]; 256];
        sample.read_frames(n - 256, &mut tail).unwrap();
        for (i, x) in tail.iter().enumerate() {
            assert_eq!(*x, signal(n - 256 + i, take));
        }
        let source = take as u64 + 1;
        p.media.push(Media { id: source, sample });
        p.tracks.push(Track {
            clips: vec![Clip {
                name: format!("Take {take}"),
                length: seconds as f64 * 2.,
                audio: Some(AudioRegion {
                    source,
                    reverse: take == 1,
                    ..Default::default()
                }),
                ..Default::default()
            }],
            reverb: 0.,
            ..Default::default()
        });
        println!(
            "Take {}: {} frames, {} s × stereo 48 kHz · RSS {} KiB",
            take + 1,
            n,
            seconds,
            rss()
        );
    }
    p.number_objects();
    p.validate().unwrap();
    let payload = serde_json::to_vec(&p).unwrap();
    let bytes: u64 = dir
        .path()
        .read_dir()
        .unwrap()
        .map(|f| f.unwrap().metadata().unwrap().len())
        .sum();
    assert_eq!(bytes, 874 * 48000 * 8 + 3 * 44);
    assert!(payload.len() < 12000);
    let captures = rss();
    let mut session = Session::new(p.clone()).unwrap();
    for i in 0..128 {
        let mut next = (**session.project()).clone();
        next.name = format!("Revision {i}");
        session
            .commit("Rename", Author::You, Arc::new(next))
            .unwrap();
    }
    assert_eq!(session.history().count(), 128);
    for _ in 0..128 {
        session.undo().unwrap();
    }
    assert!(Arc::ptr_eq(
        &session.project().media[0].sample,
        &p.media[0].sample
    ));
    println!(
        "Capture {:.2}s accelerated: {} bytes disk, {} JSON; RSS start {} KiB → recorded {} KiB → 128 undos {} KiB",
        started.elapsed().as_secs_f64(),
        bytes,
        payload.len(),
        before,
        captures,
        rss()
    );
    let mut r = Renderer::new(Plan::new(Arc::new(p.clone()), 48000.), 48000., false);
    r.seek(406.);
    r.play();
    let mut blocks = Vec::with_capacity(768);
    let mut muted = 0;
    let start = Instant::now();
    for i in 0..768 {
        let mut peak = [0f32; 3];
        let mut elapsed = 0.;
        let stats = allocation_counter::measure(|| {
            let now = Instant::now();
            for _ in 0..256 {
                let f = r.frame();
                assert!(f.into_iter().all(f32::is_finite));
                for (t, x) in r.track_frames().enumerate() {
                    peak[t] = peak[t].max(x[0].abs());
                }
            }
            elapsed = now.elapsed().as_secs_f64() * 1e3;
        });
        assert_eq!((stats.count_total, stats.count_current), (0, 0));
        blocks.push(elapsed);
        if peak.contains(&0.) {
            muted += 1;
        }
        let deadline = start + Duration::from_secs_f64((i + 1) as f64 * 256. / 48000.);
        std::thread::sleep(deadline.saturating_duration_since(Instant::now()));
    }
    blocks.sort_by(f64::total_cmp);
    println!(
        "Live: {:.2}s 3 simultaneous after 203s seek (one reversed), {} cold blocks, late/errors {:?}, 256-frame time p50 {:.3} p99 {:.3} max {:.3} ms, RSS {} KiB",
        start.elapsed().as_secs_f64(),
        muted,
        r.media_status(),
        blocks[384],
        blocks[760],
        blocks[767],
        rss()
    );
    assert!(muted < 10);
    assert_eq!(r.media_status(), (0, 0));
    drop(r);
    let mut r = Renderer::new(Plan::new(Arc::new(p), 48000.), 48000., true);
    r.play();
    let mut energy = [0.; 3];
    let start = Instant::now();
    for _ in 0..450 * 48000 {
        r.frame();
        for (i, x) in r.track_frames().enumerate() {
            energy[i] += x[0].abs() as f64;
        }
    }
    r.check_media().unwrap();
    assert!(energy.iter().all(|e| *e > 1e5));
    println!(
        "Offline pass over all 41,952,000 input frames in {:.2}s, late/errors {:?}, RSS {} KiB",
        start.elapsed().as_secs_f64(),
        r.media_status(),
        rss()
    );
    assert!(rss().saturating_sub(before) < 96 * 1024);
}
