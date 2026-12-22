use super::*;

#[test]
fn counted_punch_is_audible_and_the_transport_holds_exactly_one_bar() {
    let mut p = Project::blank("Count");
    p.bpm = 120.;
    let rate = 48000;
    let (mut remote, mut render) = Callback::pair(Arc::new(p), rate);
    let count = Count {
        play: 1,
        frames: 96000,
        interval: 24000.,
        gain: 0.125,
    };
    remote.punch.count.write(count);
    remote.requests.write(Request {
        play_id: 1,
        playing: true,
        seek_id: 1,
        beat: 4.,
        ..Default::default()
    });
    let mut frames = vec![0_f32; 96000];
    let measure = allocation_counter::measure(|| {
        for block in frames.chunks_mut(257) {
            render.render(block, 1);
        }
    });
    assert_eq!(measure.count_total, 0);
    for beat in frames.chunks(24000) {
        assert!(beat[..2400].iter().any(|x| x.abs() > 0.08));
        assert!(beat[3200..].iter().all(|x| *x == 0.));
    }
    assert_eq!(remote.status.read().1.beat, 4.);
    assert!(remote.punch.result.read().start.is_none());
    let before = Instant::now();
    render.render(&mut [0_f32; 64], 1);
    let t = remote.punch.result.read().start.unwrap();
    assert!(t >= before && t <= Instant::now());
    assert!((remote.status.read().1.beat - 4. - 64. / 24000.).abs() < 1e-10);
}

#[test]
fn stopping_during_count_cannot_leak_clicks_into_later_play() {
    let (mut remote, mut render) = Callback::pair(Arc::new(Project::blank("Count")), 48000);
    remote.punch.count.write(Count {
        play: 1,
        frames: 96000,
        interval: 24000.,
        gain: 0.125,
    });
    remote.requests.write(Request {
        play_id: 1,
        playing: true,
        ..Default::default()
    });
    let mut frames = [0_f32; 256];
    render.render(&mut frames, 1);
    assert!(frames.iter().any(|x| x.abs() > 0.01));
    remote.requests.write(Request {
        play_id: 2,
        playing: false,
        ..Default::default()
    });
    render.render(&mut frames, 1);
    assert_eq!(frames, [0.; 256]);
    remote.requests.write(Request {
        play_id: 3,
        playing: true,
        ..Default::default()
    });
    render.render(&mut frames, 1);
    assert_eq!(frames, [0.; 256]);
}
