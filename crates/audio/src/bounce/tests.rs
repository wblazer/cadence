use super::*;
use crate::tests::project;
use cadence_core::{Conductor, MeterPoint, TempoPoint};

fn pcm(bounce: Bounce<'_>) -> Vec<[i32; 2]> {
    let mut out = vec![];
    bounce
        .render_mix(|pair| {
            out.push(pair);
            Ok(())
        })
        .unwrap();
    out
}

#[test]
fn exact_window_is_the_same_full_mix_even_when_only_earlier_echoes_remain() {
    let mut p = project();
    p.tracks[0].delay = 0.85;
    p.tracks[0].reverb = 0.7;
    p.tracks[0].clips[0].notes[0].length = 0.3;
    p.conductor = Conductor::new(
        vec![TempoPoint {
            beat: 3.75,
            bpm: 93.,
            ramp: true,
        }],
        vec![MeterPoint {
            beat: 1.5,
            numerator: 5,
            denominator: 8,
        }],
    )
    .unwrap();
    for rate in [8000, 44100, 48000, 96000] {
        let full = pcm(Bounce::song(&p, rate).unwrap());
        let span = ExportSpan {
            start: 0.7035,
            end: 2.9926,
        };
        let cut = Bounce::new(&p, rate, span, ExportTail::Exact).unwrap();
        let slice = pcm(cut);
        let bounds = |at| (p.seconds_at(at) * rate as f64).round() as usize;
        assert_eq!(slice.len() as u64, cut.frames());
        assert_eq!(cut.tail_frames(), 0);
        assert!(slice.iter().any(|pair| pair[0].abs() > 100));
        assert!(slice == full[bounds(span.start)..bounds(span.end)]);
    }
}

#[test]
fn release_rings_without_later_attacks_and_exact_does_not_fade() {
    let mut p = project();
    let span = ExportSpan {
        start: 0.923,
        end: 1.25,
    };
    p.tracks[0].delay = 0.75;
    p.tracks[0].patch.release = 1.;
    let rate = 8000;
    let cut = |p: &Project, tail| pcm(Bounce::new(p, rate, span, tail).unwrap());
    let expected = cut(&p, ExportTail::Release);
    let exact = cut(&p, ExportTail::Exact);
    let first = p.tracks[0].clips[0].notes[0];
    for (i, at) in [span.end, span.end + 0.51].into_iter().enumerate() {
        p.tracks[0].clips[0].notes.push(cadence_core::Note {
            id: 20 + i as u64,
            pitch: 87,
            start: at,
            ..first
        });
    }
    p.validate().unwrap();
    let with_tail = cut(&p, ExportTail::Release);
    assert!(expected == with_tail);
    assert!(exact == with_tail[..exact.len()]);
    assert_eq!(with_tail.len() - exact.len(), 4 * rate as usize);
    assert!(
        with_tail[exact.len() + 1500..]
            .iter()
            .any(|x| x[0].abs() > 1000)
    );
    assert_eq!(with_tail.last(), Some(&[0, 0]));
    assert!(exact.last().unwrap()[0].abs() > 10);
}

#[test]
fn release_excludes_a_region_starting_on_the_half_sample_boundary() {
    use cadence_core::{AudioRegion, Media, Sample};
    let mut p = project();
    let rate = 8192;
    let end = 1. + 1. / rate as f64;
    p.media.push(Media {
        id: 4,
        sample: Arc::new(Sample {
            name: "Next bar".into(),
            sample_rate: rate,
            frames: vec![[0.6; 2]; rate as usize],
            disk: None,
        }),
    });
    let clip = &mut p.tracks[0].clips[0];
    clip.notes.clear();
    clip.start = end;
    clip.length = 1.;
    clip.audio = Some(AudioRegion {
        source: 4,
        ..Default::default()
    });
    p.validate().unwrap();
    let bounce = Bounce::new(
        &p,
        rate,
        ExportSpan { start: 0.5, end },
        ExportTail::Release,
    )
    .unwrap();
    assert_eq!(bounce.end_frame(), 4097);
    assert!(pcm(bounce).iter().all(|pair| *pair == [0, 0]));
}

#[test]
fn reject_empty_window_before_writing() {
    let p = project();
    for (start, end) in [
        (0., 0.),
        (1., 0.5),
        (-1., 2.),
        (2., 5.),
        (f64::NAN, 2.),
        (1., 1.000000001),
    ] {
        assert!(Bounce::new(&p, 48000, ExportSpan { start, end }, ExportTail::Exact).is_err());
    }
    assert_eq!(
        Bounce::new(
            &p,
            48000,
            ExportSpan {
                start: 1.,
                end: 1. + 1. / 24000.
            },
            ExportTail::Exact
        )
        .unwrap()
        .frames(),
        1
    );
}
