use super::super::{Plan, Renderer, launcher::LaunchMove};
use crate::MediaWriter;
use cadence_core::*;
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

const SR: f32 = 48000.;

fn bank(rows: usize, seconds: f64) -> Project {
    let mut p = crate::tests::project();
    let mut t = p.tracks.pop().unwrap();
    p.length = (seconds * 2.).max(0.25);
    p.loop_end = p.length;
    let frames = (seconds * SR as f64).round() as usize;
    p.media.push(Media {
        id: 3,
        sample: Arc::new(Sample {
            name: "Pulse".into(),
            sample_rate: SR as u32,
            frames: vec![[0.25, -0.125]; frames],
            disk: None,
        }),
    });
    t.clips[0].notes.clear();
    t.clips[0].length = 2. * seconds;
    t.clips[0].audio = Some(AudioRegion {
        source: 3,
        ..Default::default()
    });
    t.gain = 1. / rows as f32;
    for i in 0..rows {
        t.id = 10 + 2 * i as u64;
        t.clips[0].id = t.id + 1;
        p.tracks.push(t.clone());
    }
    p.validate().unwrap();
    p
}

fn no_heap(f: impl FnOnce()) {
    let stats = allocation_counter::measure(f);
    assert_eq!((stats.count_total, stats.count_current), (0, 0));
}

#[test]
fn a_hundred_and_twenty_eight_stems_reach_the_bus_and_the_complete_master() {
    let mut p = bank(128, 0.125);
    for t in &mut p.tracks {
        t.routing.output = Some(5);
    }
    p.tracks.push(Track {
        id: 5,
        gain: 1.,
        reverb: 0.,
        ..Track::default()
    });
    let mut single = bank(1, 0.125);
    single.tracks[0].routing.output = Some(5);
    single.tracks.push(p.tracks.last().unwrap().clone());
    let wav = |song: &Project| {
        let f = tempfile::NamedTempFile::new().unwrap();
        crate::export_wav(song, f.path(), 48000).unwrap();
        std::fs::read(f.path()).unwrap()
    };
    let mix = wav(&p);
    assert!(mix[100..].iter().any(|&x| x != 0));
    assert!(mix == wav(&single));
    p.tracks[127].clips[0].muted = true;
    assert!(mix != wav(&p));
}

#[test]
fn touching_splits_seek_and_hot_growth_use_prepared_active_storage() {
    let mut p = bank(128, 0.25);
    for (i, t) in p.tracks.iter_mut().enumerate() {
        let first = &mut t.clips[0];
        first.length = 0.25001;
        let mut next = first.clone();
        next.id = 1001 + i as u64;
        next.start = first.length;
        next.length = 0.5 - next.start;
        next.audio.as_mut().unwrap().offset = first.length * 0.5;
        t.clips.push(next);
    }
    p.validate().unwrap();
    let mut growing = Plan::new(Arc::new(p), SR);
    let mut r = Renderer::new(Plan::new(Arc::new(bank(1, 0.25)), SR), SR, false);
    no_heap(|| {
        r.play();
        r.frame();
        r.replace(&mut growing);
        r.seek(0.245);
        for _ in 0..500 {
            r.frame();
            assert_eq!(r.track_frame(127), [0.25 / 128., -0.125 / 128.]);
        }
        r.replace(&mut growing);
    });
}

#[test]
fn many_short_starts_share_a_small_active_pool_and_keep_the_frozen_source() {
    let mut p = bank(1, 0.125);
    let dir = tempfile::tempdir().unwrap();
    let mut writer = MediaWriter::new(dir.path(), 48000).unwrap();
    writer.write(&vec![[-0.3, 0.2]; 6000]).unwrap();
    p.media.push(Media {
        id: 8,
        sample: writer.finish("Prior".into(), 0).unwrap(),
    });
    let t = &mut p.tracks[0];
    let mut c = t.clips.pop().unwrap();
    c.audio.as_mut().unwrap().original = Some(StretchSource {
        source: 8,
        print_end: None,
        speed: 1.,
        reverse: false,
        offset: 0.,
        seconds: 0.125,
        gain: 1.,
        fade_in: 0.,
        fade_out: 0.,
        fade_in_range: [0., 1.],
        fade_out_range: [0., 1.],
        linear_pitch: None,
    });
    for i in 0..512 {
        c.id = 20 + i;
        c.start = i as f64 * 0.25;
        t.clips.push(c.clone());
    }
    p.length = 128.;
    p.validate().unwrap();
    assert_eq!(p.stream_demand().pages, 0);
    let plan = Plan::new(Arc::new(p), SR);
    assert_eq!(plan.regions.active.capacity(), 1);
    let mut r = Renderer::new(plan, SR, false);
    no_heap(|| {
        r.play();
        r.seek(113.249);
        for _ in 0..512 {
            r.frame();
            assert_eq!(r.track_frame(0), [0.25, -0.125]);
        }
    });
    assert_eq!(r.media_status(), (0, 0));
}

#[test]
fn the_first_chord_just_after_loop_entry_is_prepared_before_wrap() {
    let mut p = bank(128, 0.125);
    p.looping = true;
    p.loop_start = 1.;
    p.loop_end = 3.;
    p.length = 4.;
    let dir = tempfile::tempdir().unwrap();
    let mut writer = MediaWriter::new(dir.path(), 48000).unwrap();
    writer.write(&p.media[0].sample.frames).unwrap();
    p.media[0].sample = writer.finish("Attack".into(), 0).unwrap();
    for t in &mut p.tracks {
        t.clips[0].start = 1.006;
    }
    p.validate().unwrap();
    let plan = Plan::new(Arc::new(p), SR);
    assert_eq!(plan.regions.loop_entry.len(), 128);
    let mut r = Renderer::new(plan, SR, false);
    r.seek(2.94);
    r.play();
    for _ in 0..100 {
        let mut ready = false;
        no_heap(|| ready = r.reader.pump());
        if ready {
            break;
        }
        std::thread::sleep(Duration::from_millis(3));
    }
    no_heap(|| {
        for _ in 0..2048 {
            r.frame();
        }
    });
    assert_eq!(r.media_status(), (0, 0));
    assert!(r.beat > 1.006 && r.beat < 1.1);
    assert_eq!(r.track_frame(127), [0.25 / 128., -0.125 / 128.]);
}

fn rss() -> String {
    std::fs::read_to_string("/proc/self/status")
        .unwrap_or_default()
        .lines()
        .find_map(|l| l.strip_prefix("VmRSS:").map(str::trim))
        .unwrap_or("unavailable")
        .into()
}

fn measure(label: &str, p: Project, deck: bool, blocks: usize, paced: bool) {
    let p = Arc::new(p);
    let rows = p.tracks.len();
    let mut r = Renderer::new(Plan::new(Arc::new(bank(1, 1.)), SR), SR, false);
    let started = Instant::now();
    let mut plan = Plan::new(
        if deck {
            Plan::launcher_backing(&p)
        } else {
            p.clone()
        },
        SR,
    );
    let mut ctl = deck.then(|| plan.enable_launcher(&p, SR));
    let prepare = started.elapsed();
    if let Some(c) = &mut ctl {
        let scene: Vec<_> = p
            .tracks
            .iter()
            .map(|t| LaunchMove::Fire {
                clip: t.clips[0].id,
                once: false,
            })
            .collect();
        c.queue(&scene, LaunchGrid::Now).unwrap();
    }
    let mut elapsed = Vec::with_capacity(blocks);
    let mut cold = 0;
    let mut swaps = 0;
    let mut wraps = 0;
    let mut previous = 0.;
    let start = Instant::now();
    for i in 0..blocks {
        let mut replacement =
            (!deck && (i == blocks / 3 || i == blocks * 2 / 3)).then(|| Plan::new(p.clone(), SR));
        let before = Instant::now();
        let mut output = [[0.; 2]; 256];
        no_heap(|| {
            if i == 0 {
                r.replace(&mut plan);
                if !deck {
                    r.play();
                    r.seek(p.loop_start + 0.125);
                }
            }
            if let Some(next) = replacement.as_mut() {
                r.replace(next);
                swaps += 1;
            }
            r.launch_block(256);
            for frame in &mut output {
                *frame = r.frame();
            }
        });
        elapsed.push(before.elapsed().as_secs_f64() * 1000.);
        assert!(output.iter().flatten().all(|x| x.is_finite()));
        if r.beat == previous || r.prime_frames != 0 {
            cold += 1;
        } else {
            wraps += usize::from(r.beat < previous);
            for j in 0..rows {
                assert!(
                    r.track_frame(j)[0] > 0.,
                    "{label} block {i} track {j} beat {} {:?}",
                    r.beat,
                    r.media_status()
                );
            }
        }
        previous = r.beat;
        if paced {
            std::thread::sleep(
                Duration::from_secs_f64(256. / 48000.).saturating_sub(before.elapsed()),
            );
        }
    }
    if let Some(c) = &mut ctl {
        for _ in 0..rows {
            assert!(c.receipt().unwrap().decline.is_none());
        }
    }
    assert!(cold < blocks / 2);
    if p.looping && !deck {
        assert!(wraps > 0);
    }
    let pages = p.stream_demand().pages;
    elapsed.sort_by(f64::total_cmp);
    println!(
        "{label} rows={rows} deck={deck} blocks={blocks} setup={prepare:?} wall={:?} cold={cold} swaps={swaps} wraps={wraps} timeline_pages={pages} media={:?} rss={} p50={:.3} p99={:.3} max={:.3} ms missed={}",
        start.elapsed(),
        r.media_status(),
        rss(),
        elapsed[blocks / 2],
        elapsed[blocks * 99 / 100],
        elapsed[blocks - 1],
        elapsed.iter().filter(|&&t| t > 256. / 48.).count()
    );
    assert_eq!(r.media_status(), (0, 0));
}

#[test]
#[ignore = "release study, in-memory output and temporary multitrack tape"]
fn audio_concurrency_study() {
    for rows in [96, 128, 256, 512, 1024] {
        measure("resident", bank(rows, 2.), false, 240, false);
    }
    measure("resident", bank(256, 2.), true, 240, false);
    mixed_files();
    let dir = tempfile::tempdir().unwrap();
    let mut writer = MediaWriter::new(dir.path(), 48000).unwrap();
    let rows = 320;
    let stride = STREAM_PAGE * 8;
    let mut p = bank(rows, 1.25);
    for (i, t) in p.tracks.iter_mut().enumerate() {
        let value = (i + 1) as f32 / 2048.;
        writer.write(&vec![[value, -value]; stride]).unwrap();
        let a = t.clips[0].audio.as_mut().unwrap();
        a.offset = (i * stride) as f64 / 48000.;
        a.reverse = i % 2 == 1;
    }
    p.media[0].sample = writer.finish("Reel".into(), MAX_SAMPLE_FRAMES).unwrap();
    p.looping = true;
    p.loop_start = 0.23;
    p.loop_end = 2.18;
    p.validate().unwrap();
    println!(
        "Reel: {} seconds, {} bytes",
        p.media[0].sample.seconds(),
        p.media[0].sample.disk.as_ref().unwrap().bytes()
    );
    measure("file offsets", p.clone(), false, 470, true);
    measure("file offsets", p.clone(), true, 320, true);
    let mut r = Renderer::new(Plan::new(Arc::new(p), SR), SR, true);
    r.play();
    let start = Instant::now();
    for _ in 0..59000 {
        r.frame();
    }
    r.check_media().unwrap();
    for i in 0..rows {
        let value = (i + 1) as f32 / 2048. * (1. / rows as f32);
        assert_eq!(r.track_frame(i), [value, -value]);
    }
    println!(
        "Offline 320 x 59000: {:?}, media {:?}, rss {}",
        start.elapsed(),
        r.media_status(),
        rss()
    );
}

fn mixed_files() {
    let dir = tempfile::tempdir().unwrap();
    let mut p = bank(120, 1.);
    p.media.clear();
    p.length = 62.;
    p.looping = true;
    p.loop_start = 58.2;
    p.loop_end = 60.1;
    let mut bytes = 0;
    for (i, t) in p.tracks.iter_mut().enumerate() {
        let rate = [8000, 11025, 12000][i % 3];
        let mut writer = MediaWriter::new(dir.path(), rate).unwrap();
        let value = (i + 1) as f32 / 512.;
        writer
            .write(&vec![[value, -value]; rate as usize * 31])
            .unwrap();
        let sample = writer
            .finish(format!("Pass {i}"), MAX_SAMPLE_FRAMES)
            .unwrap();
        bytes += sample.disk.as_ref().unwrap().bytes();
        let id = 10000 + i as u64;
        p.media.push(Media { id, sample });
        t.clips[0].length = p.length;
        let a = t.clips[0].audio.as_mut().unwrap();
        a.source = id;
        a.reverse = i % 2 == 1;
    }
    p.validate().unwrap();
    println!("120 distinct 31s files, 8/11.025/12 kHz, {bytes} bytes");
    measure("mixed files", p.clone(), false, 370, true);
    measure("mixed files", p, true, 250, true);
}
