use super::*;

#[test]
fn recorded_pitch_wheel_and_expression_reach_the_actual_mix() {
    let mut p = project();
    let dry = signal(&mut renderer(p.clone(), true), 48000);
    p.tracks[0].clips[0].performance = vec![
        PerformancePoint {
            beat: 0.,
            state: Expression {
                bend: 8191,
                ..Default::default()
            },
        },
        PerformancePoint {
            beat: 1.,
            state: Expression {
                expression: 0,
                ..Default::default()
            },
        },
    ];
    let performed = signal(&mut renderer(p.clone(), true), 48000);
    assert!((hz(&performed[4000..21600]) - 493.88).abs() < 3.);
    assert!(rms(&dry[30000..47000]) > 0.05);
    assert!(max(&performed[30000..47000]) < 1e-5);
    let mut seek = renderer(p, true);
    seek.seek(1.4);
    assert!(max(&signal(&mut seek, 3000)) < 1e-5);
}

#[test]
fn live_expression_is_scoped_to_held_pitches_and_allocates_nothing() {
    let mut p = project();
    p.tracks[0].clips.clear();
    let mut live = Renderer::new(Plan::new(Arc::new(p), SR), SR, false);
    live.note_on(1, 69, 1.);
    let muted = Expression {
        expression: 0,
        ..Default::default()
    };
    live.express(1, 1 << 68, muted);
    live.express(2, 1 << 69, muted);
    assert!(max(&signal(&mut live, 4096)) > 0.02);
    let stats = allocation_counter::measure(|| {
        live.express(1, 1 << 69, muted);
        for _ in 0..4096 {
            live.frame();
        }
    });
    assert_eq!(stats.count_total, 0);
    assert!(max(&signal(&mut live, 1024)) < 1e-5);
    live.note_off(1, 69);
    live.note_on(1, 69, 1.);
    assert!(max(&signal(&mut live, 4096)) > 0.02);
}
