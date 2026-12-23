use crate::{
    MediaWriter,
    render::{Plan, Renderer},
    tests::project,
};
use cadence_core::*;
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

fn pair(rev: bool, speed: f64, keys: bool) -> (Project, Project) {
    let mut p = project();
    let mut frames = Vec::new();
    for i in 0..96023 {
        let t = i as f32 / 48000.;
        frames.push([(t * 1321.).sin() * 0.41, (t * 2301.).cos() * 0.28]);
    }
    let tmp = tempfile::tempdir().unwrap();
    let mut writer = MediaWriter::new(tmp.path(), 48000).unwrap();
    for slice in frames.chunks(257) {
        writer.write(slice).unwrap();
    }
    let sample = writer.finish("Guide".into(), 0).unwrap();
    let track = &mut p.tracks[0];
    track.patch.instrument = Instrument::Sampler;
    track.patch.sample_start = 0.0125;
    track.patch.sample_end = 0.955;
    let clip = &mut track.clips[0];
    clip.length = 2.4 / speed;
    clip.notes.clear();
    clip.audio = Some(AudioRegion {
        source: 3,
        offset: 0.125,
        speed,
        reverse: rev,
        fade_in: 0.1,
        fade_out: 0.1,
        ..Default::default()
    });
    if keys {
        track.clips.push(Clip {
            id: 4,
            name: "Keys".into(),
            length: 4.,
            notes: vec![Note {
                id: 5,
                pitch: 69,
                start: 0.,
                length: 2.,
                velocity: 0.8,
            }],
            ..Default::default()
        });
    }
    p.media.push(Media { id: 3, sample });
    p.validate().unwrap();
    let mut embedded = p.clone();
    embedded.media[0].sample = Arc::new(Sample {
        name: "Guide".into(),
        sample_rate: 48000,
        frames,
        disk: None,
    });
    (p, embedded)
}

fn render(p: Project, offline: bool) -> Renderer {
    let mut r = Renderer::new(Plan::new(Arc::new(p), 48000.), 48000., offline);
    r.play();
    r
}

#[test]
fn page_boundaries_reverse_sampler_fade_and_seek_match_embedded_pcm() {
    for (rev, speed, keys) in [
        (false, 1., true),
        (true, 1., false),
        (true, 2.125, true),
        (false, 1.208, false),
    ] {
        let (disk, embedded) = pair(rev, speed, keys);
        let mut a = render(disk, true);
        let mut b = render(embedded, true);
        for seek in [0., 0.381875] {
            a.seek(seek);
            b.seek(seek);
            for i in 0..62000 {
                let x = a.frame();
                let y = b.frame();
                assert_eq!(x, y, "at {i}, speed={speed}, reverse={rev}");
            }
        }
        a.check_media().unwrap();
        assert_eq!(a.media_status(), (0, 0));
    }
}

#[test]
fn split_uses_one_file_and_preserves_the_interpolation_window() {
    for rev in [false, true] {
        let (p, _) = pair(rev, 1.24, false);
        let split = p
            .apply(
                &[Edit::Split {
                    clip: 2,
                    beat: 0.72345,
                    id: None,
                }],
                p.next_id(),
                &[],
            )
            .unwrap();
        assert_eq!(split.project.media.len(), 1);
        assert!(Arc::ptr_eq(
            p.sample(3).unwrap(),
            split.project.sample(3).unwrap()
        ));
        let mut a = render(p, true);
        let mut b = render((*split.project).clone(), true);
        for _ in 0..62000 {
            assert_eq!(a.frame(), b.frame());
        }
    }
}

#[test]
fn realtime_seeks_do_not_wait_on_io_or_allocate_in_the_audio_thread() {
    let (p, embedded) = pair(true, 1., false);
    let mut a = render(p.clone(), false);
    let mut b = render(embedded, true);
    for seek in [0.125, 1.3825, 0.35] {
        let mut plan = Plan::new(Arc::new(p.clone()), 48000.);
        let stats = allocation_counter::measure(|| {
            a.replace(&mut plan);
            a.seek(seek);
        });
        assert_eq!((stats.count_total, stats.count_current), (0, 0));
        b.seek(seek);
        let start = Instant::now();
        let mut done = 0;
        while done < 4096 {
            let mut out = [[0.; 2]; 256];
            let before = a.beat;
            let stats = allocation_counter::measure(|| {
                for frame in &mut out {
                    *frame = a.frame();
                }
            });
            assert_eq!((stats.count_total, stats.count_current), (0, 0));
            let n = ((a.beat - before) * 24000.).round() as usize;
            assert!(n <= 256);
            for v in &out[256 - n..] {
                assert_eq!(*v, b.frame());
                done += 1;
            }
            assert!(start.elapsed() < Duration::from_secs(2));
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(a.media_status(), (0, 0));
    }
}

#[test]
fn realtime_chased_sampler_and_loop_entry_match_resident_audio() {
    for keys in [false, true] {
        let (mut disk, mut embedded) = pair(true, 1., keys);
        for p in [&mut disk, &mut embedded] {
            if keys {
                p.tracks[0].patch.sample = Some(p.media.pop().unwrap().sample);
                p.tracks[0].clips.remove(0);
            }
            p.looping = true;
            p.loop_start = 0.35;
            p.loop_end = 1.8125;
            p.validate().unwrap();
        }
        let mut a = render(disk, false);
        let mut b = render(embedded, false);
        a.seek(1.5);
        b.seek(1.5);
        let mut advanced = 0;
        let mut late = 0;
        let mut audible = false;
        while advanced < 18000 {
            let beat = a.beat;
            let frame = a.frame();
            if beat == a.beat {
                assert_eq!(frame, [0., 0.]);
                late += 1;
                assert!(late < 24000);
                if late % 128 == 0 {
                    std::thread::sleep(Duration::from_millis(1));
                }
                continue;
            }
            assert_eq!(frame, b.frame(), "Frame {advanced}, sampler={keys}");
            assert_eq!(a.beat, b.beat);
            advanced += 1;
            audible |= frame[0].abs() > 0.005;
            if advanced % 256 == 0 {
                std::thread::sleep(Duration::from_millis(2));
            }
        }
        assert!(audible);
        assert!(a.beat < 1.5);
        assert_eq!(a.media_status(), (0, 0));
    }
}

#[test]
fn mapped_disk_seek_and_loop_chase_match_resident_pcm() {
    for keys in [false, true] {
        let (mut disk, mut embedded) = pair(true, 1., keys);
        for p in [&mut disk, &mut embedded] {
            if keys {
                p.tracks[0].patch.sample = Some(p.media.pop().unwrap().sample);
                p.tracks[0].clips.remove(0);
            }
            p.conductor = Conductor::new(
                vec![TempoPoint {
                    beat: 1.25,
                    bpm: 200.,
                    ramp: true,
                }],
                vec![],
            )
            .unwrap();
            p.looping = true;
            p.loop_start = 0.95;
            p.loop_end = 1.875;
            p.validate().unwrap();
        }
        let mut a = render(disk, false);
        let mut b = render(embedded, false);
        a.seek(1.5);
        b.seek(1.5);
        let mut wraps = 0;
        let mut active = 0;
        let mut started = false;
        while wraps < 2 {
            for _ in 0..256 {
                let before = a.beat;
                let frame = a.frame();
                if a.priming() {
                    assert!(!started, "Held at beat {before}, sampler={keys}");
                    assert_eq!(frame, [0., 0.]);
                    continue;
                }
                started = true;
                assert_eq!(frame, b.frame(), "beat {before}, sampler={keys}");
                assert_eq!(a.beat, b.beat);
                active += usize::from(frame[0].abs() > 0.005);
                wraps += usize::from(a.beat < before);
            }
            a.finish_reads(Duration::from_secs(2));
        }
        assert!(active > 1000);
        assert_eq!(a.media_status(), (0, 0));
    }
}

#[test]
fn listen_master_and_stems_are_byte_identical_to_embedded() {
    let (disk, embedded) = pair(true, 1.208, true);
    let mix = |project: &Project| {
        let mut zip = tempfile::NamedTempFile::new().unwrap();
        let wav = tempfile::NamedTempFile::new().unwrap();
        let listen = crate::listen(project, 0.125, 2., true).unwrap();
        crate::export_wav(project, wav.path(), 24000).unwrap();
        let manifest = crate::export_stems(project, zip.as_file_mut(), 24000).unwrap();
        (
            listen.analysis,
            listen.wav.unwrap(),
            std::fs::read(wav.path()).unwrap(),
            manifest,
            std::fs::read(zip.path()).unwrap(),
        )
    };
    let streamed = mix(&disk);
    let resident = mix(&embedded);
    assert_eq!(streamed.0, resident.0);
    assert!(streamed.1 == resident.1);
    assert!(streamed.2 == resident.2);
    assert_eq!(streamed.3, resident.3);
    assert!(streamed.4 == resident.4);
}

#[test]
fn bounced_disk_and_embedded_crops_are_identical_across_pages() {
    let (disk, embedded) = pair(true, 1.208, true);
    let span = ExportSpan {
        start: 0.856,
        end: 1.89903,
    };
    let rate = 44100;
    let render = |p, span| {
        let mut pcm = vec![];
        crate::Bounce::new(p, rate, span, ExportTail::Exact)
            .unwrap()
            .render_mix(|pair| {
                pcm.push(pair);
                Ok(())
            })
            .unwrap();
        pcm
    };
    let full = render(&embedded, ExportSpan::song(&embedded));
    let crop = render(&disk, span);
    assert!(
        crop == full
            [disk.sample_at(span.start, rate) as usize..disk.sample_at(span.end, rate) as usize]
    );
}

#[test]
fn damaged_file_cannot_silently_export_as_a_successful_mix() {
    let (mut p, _) = pair(false, 1., false);
    let dir = tempfile::tempdir().unwrap();
    let mut writer = MediaWriter::recording(dir.path(), 48000, "Original").unwrap();
    writer.write(&vec![[0.18, -0.13]; 96023]).unwrap();
    p.media[0].sample = writer.finish("Take".into(), 0).unwrap();
    let path = dir
        .path()
        .read_dir()
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    std::fs::OpenOptions::new()
        .write(true)
        .open(&path)
        .unwrap()
        .set_len(48000)
        .unwrap();
    assert!(crate::listen(&p, 0., 1., false).is_err());
    assert!(crate::export_wav(&p, &dir.path().join("render.wav"), 48000).is_err());
    assert!(crate::export_stems(&p, &mut tempfile::tempfile().unwrap(), 48000).is_err());
}

#[test]
fn writer_refuses_bad_pcm_and_keeps_valid_checkpoint_playable_after_interruption() {
    let dir = tempfile::tempdir().unwrap();
    let mut writer = MediaWriter::recording(dir.path(), 48000, "Take 01").unwrap();
    writer.write(&vec![[0.25, -0.25]; 48000]).unwrap();
    writer.write(&vec![[0.25, -0.25]; 2000]).unwrap();
    assert!(writer.write(&[[f32::NAN, 0.]]).is_err());
    assert!(writer.finish("Invalid".into(), 0).is_err());
    let path = dir
        .path()
        .read_dir()
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let mut wav = hound::WavReader::open(path).unwrap();
    assert_eq!(wav.duration(), 48000);
    assert_eq!(wav.samples::<f32>().next().unwrap().unwrap(), 0.25);
}
