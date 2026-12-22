use cadence_core::*;
use serde_json::{Value, json};

fn apply(p: &Project, edits: Value) -> anyhow::Result<Change> {
    let edits: Vec<Edit> = serde_json::from_value(edits)?;
    p.apply(&edits, p.next_id(), &[])
}

fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-9, "{a} vs {b}");
}

#[test]
fn steps_and_bidirectional_ramps_invert_at_and_around_boundaries() {
    let p = apply(
        &Project::default(),
        json!([
            {"op":"tempo","bpm":120},
            {"op":"tempo_point","beat":4,"bpm":60,"ramp":true},
            {"op":"tempo_point","beat":6,"bpm":180},
            {"op":"tempo_point","beat":7.75,"bpm":300,"ramp":true},
            {"op":"tempo_point","beat":10,"bpm":300.0,"ramp":true},
            {"op":"tempo_point","beat":12,"bpm":299.99999999999,"ramp":true}
        ]),
    )
    .unwrap()
    .project;
    close(p.seconds_at(4.), 4. * 2f64.ln());
    close(p.seconds_between(4., 6.), 2.);
    close(p.seconds_between(6., 7.75), 0.875 * (300f64 / 180.).ln());
    close(p.bpm_at(2.), 90.);
    close(p.bpm_at(5.999999), 60.);
    close(p.bpm_at(6.), 180.);
    close(p.bpm_at(6.875), 240.);
    for b in [-0.25, 0., 4., 6., 7.75, 10., 12., 64.] {
        assert_eq!(p.beat_at(p.seconds_at(b)), b);
        for beat in [b - 1e-6, b, b + 1e-6] {
            close(p.beat_at(p.seconds_at(beat)), beat);
            close(p.beat_after(5., p.seconds_between(5., beat)), beat);
            if beat >= 0. {
                for sr in [8000, 44100, 48000, 96000, 192000] {
                    let sample = p.sample_at(beat, sr);
                    let back = p.beat_at_sample(sample, sr);
                    assert!(p.seconds_between(beat, back).abs() * sr as f64 <= 0.500001);
                    assert_eq!(p.sample_at(back, sr), sample);
                }
            }
        }
    }
}

#[test]
fn automatic_form_handles_many_short_bars() {
    let mut p = library::songs().remove(0);
    p.length = MAX_BEATS;
    p.conductor = Conductor::new(
        vec![],
        vec![MeterPoint {
            beat: 0.,
            numerator: 1,
            denominator: 128,
        }],
    )
    .unwrap();
    let chart = form::chart(&p, None).unwrap();
    assert_eq!(chart.bars, 8192);
    assert!(chart.original.len() <= form::MAX_BLOCKS);
    assert_eq!(
        chart.original.iter().map(|b| b.beats).sum::<f64>(),
        p.length
    );
}

#[test]
fn meter_starts_a_measure_even_after_a_pickup() {
    let p = apply(
        &Project::default(),
        json!([
            {"op":"meter","beat":1,"numerator":7,"denominator":8},
            {"op":"meter","beat":8,"numerator":3,"denominator":4},
            {"op":"meter","beat":14,"numerator":5,"denominator":16}
        ]),
    )
    .unwrap()
    .project;
    for (index, start) in [0., 1., 4.5, 8., 11., 14., 15.25].into_iter().enumerate() {
        assert_eq!(p.bar_start(index), start);
        assert_eq!(p.measure(start).index, index);
        assert_eq!(p.bars_until(start), index);
        assert_eq!(p.bars_until(start + 1e-6), index + 1);
        assert_eq!(p.measure(start).end, p.bar_start(index + 1));
    }
    assert_eq!(p.stamp(7.625), "03.7.2");
    assert_eq!(p.stamp(8.), "04.1.1");
    assert_eq!(p.measure(2.23).click_at_or_after(2.23), 2.5);
}

#[test]
fn legacy_format_atomic_edits_cache_round_trip_and_undo() {
    let original = Project::default();
    let legacy = serde_json::to_string(&original).unwrap();
    assert!(!legacy.contains("conductor"));
    assert_eq!(serde_json::from_str::<Project>(&legacy).unwrap(), original);
    let mut s = Session::new(original.clone()).unwrap();
    let p = apply(
        &original,
        json!([
            {"op":"meter","beat":0,"numerator":6,"denominator":8},
            {"op":"tempo_point","beat":7.625,"bpm":108,"ramp":true},
            {"op":"tempo_point","beat":4,"bpm":90},
            {"op":"tempo_point","from":4,"beat":5,"bpm":77.25},
            {"op":"meter","from":0,"beat":6,"numerator":5,"denominator":4}
        ]),
    )
    .unwrap()
    .project;
    assert_eq!(p.bpm_at(5.), 77.25);
    assert_eq!(p.measure(6.).index, 2);
    let reopened: Project = serde_json::from_str(&serde_json::to_string(&p).unwrap()).unwrap();
    assert_eq!(&reopened, p.as_ref());
    s.commit("Ritardando", Author::Agent, p.clone()).unwrap();
    s.undo().unwrap();
    assert_eq!(s.project().as_ref(), &original);
    s.redo().unwrap();
    assert_eq!(s.project(), &p);
    for op in [
        json!({"op":"tempo_point","from":5,"beat":7.625,"bpm":82}),
        json!({"op":"tempo_point","beat":0,"bpm":95}),
        json!({"op":"tempo_point","beat":65,"bpm":95}),
        json!({"op":"meter","beat":2,"numerator":3,"denominator":7}),
        json!({"op":"meter","beat":2,"numerator":0,"denominator":4}),
        json!({"op":"remove_meter","beat":0}),
        json!({"op":"length","beats":7}),
    ] {
        assert!(apply(&p, json!([op])).is_err());
    }
    let reset = apply(
        &p,
        json!([
            {"op":"remove_tempo","beat":5},{"op":"remove_tempo","beat":7.625},
            {"op":"remove_meter","beat":6}
        ]),
    )
    .unwrap()
    .project;
    assert_eq!(serde_json::to_string(&reset).unwrap(), legacy);
}

#[test]
fn form_cuts_keep_clock_durations_even_where_a_ramp_jumps_to_a_new_section() {
    let p = apply(&Project::blank("Cuts"),json!([
        {"op":"time_map","bpm":108,"map":{
            "tempos":[{"beat":12,"bpm":156,"ramp":true},{"beat":16,"bpm":89}],
            "meters":[{"beat":0,"numerator":3,"denominator":4},{"beat":12,"numerator":5,"denominator":8}]
        }},
        {"op":"add_notes","clip":2,"notes":[{"pitch":60,"start":1,"length":10}]}
    ])).unwrap().project;
    let chart = form::chart(&p, Some(1)).unwrap();
    assert_eq!(chart.original[0].beats, 3.);
    assert_eq!(chart.original[4].beats, 2.5);
    let order: Vec<_> = [2, 0, 4, 1]
        .into_iter()
        .map(|i| chart.original[i].clone())
        .collect();
    let idea = form::plan(&p, p.next_id(), &order).unwrap();
    let q = p.apply(&idea.edits, p.next_id(), &[]).unwrap().project;
    let mut at = 0.;
    for block in order {
        close(q.bpm_at(at), p.bpm_at(block.start));
        close(
            q.duration(at, block.beats),
            p.duration(block.start, block.beats),
        );
        assert_eq!(q.measure(at).numerator, p.measure(block.start).numerator);
        at += block.beats;
    }
    let saved = serde_json::to_string(&q).unwrap();
    let reopened: Project = serde_json::from_str(&saved).unwrap();
    reopened.validate().unwrap();
    close(reopened.seconds_at(at), q.seconds_at(at));
}
