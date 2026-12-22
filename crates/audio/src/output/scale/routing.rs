use super::*;
use cadence_core::{Ducker, MixSend};

#[test]
#[ignore = "release timing and callback allocation study"]
fn routing_pressure() {
    for (rows, voices) in [(64, 24), (512, 64), (4096, 1)] {
        let mut p = arrangement(rows, voices);
        let bus = p.next_id();
        for id in bus..bus + 3 {
            let fx = if id == bus + 2 {
                EffectKind::Reverb
            } else {
                EffectKind::Compressor
            };
            p.tracks.push(Track {
                id,
                gain: 1.,
                reverb: 0.,
                inserts: vec![Effect::new(fx)],
                ..Track::default()
            });
        }
        let key = p.tracks[rows - 1].id;
        for (i, t) in p.tracks[..rows].iter_mut().enumerate() {
            t.routing.output = Some(bus);
            t.routing.sends.push(MixSend {
                target: bus + 2,
                db: -18.,
                pre: i % 2 == 1,
            });
        }
        p.tracks[rows].routing.output = Some(bus + 1);
        p.tracks[rows].routing.duck = Some(Ducker {
            source: key,
            ..Default::default()
        });
        p.validate().unwrap();
        let project = Arc::new(p);
        let mut pair = None;
        let memory = allocation_counter::measure(|| {
            pair = Some(Callback::pair(project.clone(), SILENT_RATE));
        });
        let (mut ui, mut cb) = pair.unwrap();
        start(&mut ui);
        let mut times = [0.; 320];
        let mut swaps = [0.; 10];
        let mut output = [0f32; 512];
        for (i, time) in times.iter_mut().enumerate() {
            if i % 32 == 0 {
                let mut p = (*project).clone();
                p.tracks[rows - 1].routing.sends[0].db = -14. - i as f32 / 32.;
                p.tracks[rows - 1].routing.output = Some(bus + (i / 32 % 2) as u64);
                p.tracks.rotate_left(i % rows);
                p.validate().unwrap();
                ui.update(Plan::new(Arc::new(p), SILENT_RATE as f32));
            }
            let stats = allocation_counter::measure(|| {
                let start = Instant::now();
                cb.render(&mut output, 2);
                *time = start.elapsed().as_secs_f64() * 1e3;
            });
            assert_eq!((stats.count_total, stats.count_current), (0, 0));
            assert!(output.iter().all(|v| v.is_finite()));
            if i % 32 == 0 {
                swaps[i / 32] = *time;
            }
        }
        times.sort_by(f64::total_cmp);
        swaps.sort_by(f64::total_cmp);
        println!(
            "{rows} inputs / {voices} voices / {} wires: renderer+queues {} KiB, 48k×256 p50 {:.3} ms, p99 {:.3}, max {:.3}, swap max {:.3}, late {}/320",
            rows * 2 + 2,
            memory.bytes_current / 1024,
            times[160],
            times[316],
            times[319],
            swaps[9],
            times.iter().filter(|&&v| v > 256. / 48.).count()
        );
    }
}
