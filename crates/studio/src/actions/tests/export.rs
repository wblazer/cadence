use super::*;

fn request(s: &mut Studio, mut args: Value) -> Result<Outcome> {
    args["op"] = "export".into();
    s.run_command(serde_json::from_value(args)?, Author::Agent)
}

#[test]
fn active_side_and_selection_are_resolved_before_worker_dispatch() {
    let mut s = with_phrase();
    let clip = s.selection.clip.unwrap();
    let mut p = (**s.session.project()).clone();
    p.length = 32.;
    p.loop_start = 3.625;
    p.loop_end = 12.;
    p.looping = false;
    s.session = Session::new(p).unwrap();
    s.select_clips(&[2, clip], None).unwrap();
    let Outcome::Ready(preview) =
        request(&mut s, json!({"range":"selection","preview":true})).unwrap()
    else {
        panic!()
    };
    let b = &preview["bounce"];
    assert_eq!(b["selection_clips"], 2);
    assert_eq!(b["start"], 0.);
    assert_eq!(b["tail_frames"], 0);
    s.session
        .propose("Long", Author::You, vec![Edit::Length { beats: 80. }], &[])
        .unwrap();
    let Outcome::Later(Job::Export { plan, .. }) = request(&mut s, json!({"if_side":"b"})).unwrap()
    else {
        panic!()
    };
    s.session.compare(Side::A).unwrap();
    assert_eq!(plan.span.end, 80.);
    assert_eq!(plan.variation, Some((Side::B, "Long".into())));
    assert_eq!(plan.tail, ExportTail::Release);
    assert!(request(&mut s, json!({"if_side":"b"})).is_err());
    let Outcome::Ready(preview) = request(&mut s, json!({"range":"loop","preview":true})).unwrap()
    else {
        panic!()
    };
    let b = &preview["bounce"];
    assert_eq!(b["side"], "a");
    assert_eq!(b["source_beats"], 32.);
    assert_eq!(b["start"], 3.625);
    assert_eq!(b["end"], 12.);
    assert_eq!(b["tail"], "exact");
}

#[test]
fn invalid_ranges_do_not_fall_back_to_whole_song() {
    let mut s = with_phrase();
    for bad in [
        json!({"range":"song","start":4}),
        json!({"range":"loop","end":4}),
        json!({"range":"custom","start":1}),
        json!({"range":"custom","start":4,"end":4}),
        json!({"range":"custom","start":1,"end":99}),
        json!({"format":"midi","tail":"release"}),
        json!({"range":"custom","start":0,"end":0.00001,"format":"midi"}),
        json!({"range":"custom","start":0,"end":0.000001}),
        json!({"preview":true,"overwrite":true}),
    ] {
        assert!(request(&mut s, bad).is_err());
    }
    s.ui.modal = Some(crate::ui::Modal::Export);
    assert!(request(&mut s, json!({"range":"loop"})).is_err());
}
