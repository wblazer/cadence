use super::style::*;
use cadence_core::Project;
use rune::El;

pub(super) struct Tick {
    pub beat: f64,
    pub bar: usize,
    pub pulse: usize,
}

pub(super) fn bar_label_width(index: usize) -> f32 {
    8. * (index + 1).ilog10() as f32 + 15.
}

pub(super) fn ticks(
    p: &Project,
    start: f64,
    span: f64,
    min_gap: f64,
) -> impl Iterator<Item = Tick> + '_ {
    let mut bar = p.measure(start);
    let mut pulse = 0;
    let mut cutoff = start;
    std::iter::from_fn(move || {
        while bar.start < start + span {
            let beat = bar.start + pulse as f64 * bar.pulse();
            if beat >= bar.end || (pulse > 0 && bar.pulse() < min_gap) {
                let target = bar.end.max(cutoff);
                bar = p.measure(target);
                pulse = 0;
                continue;
            }
            pulse += 1;
            if beat < cutoff || beat >= start + span {
                continue;
            }
            cutoff = beat + min_gap;
            return Some(Tick {
                beat,
                bar: bar.index,
                pulse: pulse - 1,
            });
        }
        None
    })
}

pub(super) fn flags(mut view: El, p: &Project, start: f64, span: f64, w: f32, h: f32) -> El {
    if p.conductor.is_empty() {
        return view;
    }
    let tempos = p.conductor.tempos();
    let meters = p.conductor.meters();
    let mut i = tempos.partition_point(|pt| pt.beat < start);
    let mut j = meters.partition_point(|pt| pt.beat < start);
    let mut right = -1.;
    let mut last_mark = -4.;
    let y = if h < 39. { 5. } else { 8. };
    loop {
        let t = tempos.get(i).map_or(f64::INFINITY, |v| v.beat);
        let m = meters.get(j).map_or(f64::INFINITY, |v| v.beat);
        let at = t.min(m);
        if at >= start + span {
            break;
        }
        let tempo = (t == at).then(|| tempos[i]);
        let meter = (m == at).then(|| meters[j]);
        i += usize::from(tempo.is_some());
        j += usize::from(meter.is_some());
        let x = ((at - start) as f32 * w / span as f32).round();
        if x < last_mark + 2. {
            continue;
        }
        let color = if meter.is_some() { lilac() } else { mint() };
        view = view.child(panel(2., 9., color).absolute(x, y + 2.).inert());
        last_mark = x;
        if x <= right || x > w - 22. {
            continue;
        }
        let mut label = String::new();
        if let Some(v) = tempo {
            if v.ramp {
                let from = if i > 1 { tempos[i - 2].bpm } else { p.bpm };
                label.push(if v.bpm < from { '↘' } else { '↗' });
            }
            label.push_str(&format!("{:.0}", v.bpm));
        }
        if let Some(v) = meter {
            if tempo.is_some() {
                label.push_str(" · ");
            }
            label.push_str(&format!("{}/{}", v.numerator, v.denominator));
        }
        right = x + 9. + label.chars().count() as f32 * 6.;
        view = view.child(txt(label, 10., 630., color).absolute(x + 4., y).inert());
    }
    view
}

#[test]
fn ruler_places_real_pulses_and_skips_hidden_measures_at_overview_zoom() {
    use cadence_core::{Conductor, MeterPoint};
    let p = Project {
        conductor: Conductor::new(
            vec![],
            vec![
                MeterPoint {
                    beat: 1.5,
                    numerator: 7,
                    denominator: 8,
                },
                MeterPoint {
                    beat: 5.,
                    numerator: 1,
                    denominator: 128,
                },
            ],
        )
        .unwrap(),
        ..Project::default()
    };
    let visible: Vec<_> = ticks(&p, 0.75, 4.26, 0.01)
        .map(|v| (v.beat, v.bar, v.pulse))
        .collect();
    assert_eq!(visible[0], (1., 0, 1));
    assert_eq!(visible[1], (1.5, 1, 0));
    assert_eq!(visible[7], (4.5, 1, 6));
    assert_eq!(visible[8], (5., 2, 0));
    let overview: Vec<_> = ticks(&p, 0., 10000., 1000.).collect();
    assert_eq!(overview.len(), 10);
    assert_eq!(overview[1].beat, 1000.);
}
