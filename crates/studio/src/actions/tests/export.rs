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

#[test]
fn stem_preview_budget_and_failed_replacement_use_the_same_snapshot() {
    let mut s = with_phrase();
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path();
    let mut args = json!({"format":"stems","range":"custom","start":3.5,"end":4.0,
        "sample_rate":8000,"name":"Guide","preview":true});
    let Outcome::Ready(info) = request(&mut s, args.clone()).unwrap() else {
        panic!()
    };
    let plan = &info["bounce"];
    let budget = plan["zip_upper_bytes"].as_u64().unwrap();
    assert_eq!(plan["fits_zip"], true);
    assert_eq!(plan["fits_zip32"], true);
    assert_eq!(plan["zip_budget_required"], false);
    assert!(plan["render_seconds_at_1x"].as_f64() > plan["duration_seconds"].as_f64());
    args["max_zip_bytes"] = budget.into();
    assert!(request(&mut s, args.clone()).is_err());
    assert!(request(&mut s, json!({"format":"wav","max_zip_bytes":42})).is_err());
    args["preview"] = false.into();
    let Outcome::Later(job) = request(&mut s, args.clone()).unwrap() else {
        panic!()
    };
    let mut recovery = storage::Recovery::default();
    let Done::Exported(path, data) =
        storage::run(root, &mut recovery, job, s.session.project()).unwrap()
    else {
        panic!()
    };
    assert_eq!(data["zip64"], false);
    assert!(data["bytes"].as_u64().unwrap() <= budget);
    let before = std::fs::read(&path).unwrap();
    args["max_zip_bytes"] = (budget - 1).into();
    args["overwrite"] = true.into();
    let Outcome::Later(job) = request(&mut s, args).unwrap() else {
        panic!()
    };
    let result = storage::run(root, &mut recovery, job, s.session.project());
    assert!(result.err().unwrap().to_string().contains("max_zip_bytes"));
    assert!(std::fs::read(&path).unwrap() == before);
    assert_eq!(root.join("exports").read_dir().unwrap().count(), 1);
}
