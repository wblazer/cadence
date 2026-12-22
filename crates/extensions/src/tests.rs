use super::*;
use cadence_core::{Automation, Edit, Note, Param, Point, Project};

const TEMPLATE: &str = include_str!("../examples/afterglow.cadenza");

fn phrase() -> Project {
    let mut project = Project::blank("Test");
    project.tracks[0].clips[0].notes = vec![
        Note {
            id: 3,
            start: 1.,
            length: 0.4,
            pitch: 65,
            velocity: 0.6,
        },
        Note {
            id: 4,
            start: 2.,
            length: 0.5,
            pitch: 67,
            velocity: 0.7,
        },
        Note {
            id: 5,
            start: 3.,
            length: 0.6,
            pitch: 69,
            velocity: 0.8,
        },
    ];
    project
}

fn script(body: &str) -> Result<Script> {
    Script::parse(format!(
        "{}\n{body}",
        TEMPLATE.split_once("for i").unwrap().0
    ))
}

#[test]
fn syntax_and_headers_fail_before_running_any_branch() {
    for bad in [
        "if 0 { fetch(); }",
        "let a = random(0);",
        "for x in 1 { x = 2; }",
        "if 1 { let b = 2; } drop(b);",
        "let b = 1; let b = 2;",
        "let seed = 1;",
        "let a = time(;",
        "while 1 {}",
        "for i in 6 {",
        "let p = 10",
        "let a = read(pan);",
        "let x = system(1);",
        "drop(1,1);",
    ] {
        let error = script(bad).err().unwrap();
        assert!(error.to_string().contains("Line"), "{bad}: {error:?}");
    }
    for bad in [
        TEMPLATE.replace("@api 1", "@api 2"),
        TEMPLATE.replace("@api 1", "@api 1\n@api 1"),
        TEMPLATE.replace("@version 1.0.0", "@version *"),
        TEMPLATE.replace("@id jam.afterglow", "@id ../tool"),
        TEMPLATE.replace("@target notes", "@target shell"),
        TEMPLATE.replace("shift -12", "shift nan"),
        TEMPLATE.replace("1 7 |", "0 7 |"),
        TEMPLATE.replace("1 7 |", "1 7.5 |"),
        TEMPLATE.replace("1 7 |", "1 17 |"),
        TEMPLATE.replace("knob shift", "knob count"),
        TEMPLATE.replace("@api 1", "@api 1\n@run_on_load true"),
        " ".repeat(MAX_BYTES + 1),
    ] {
        assert!(Script::parse(bad).is_err());
    }
}

#[test]
fn immutable_input_selected_only_and_numeric_semantics() {
    let project = phrase();
    let plan = script(
        "
        let total = 0;
        for i in count {
            total = total + pitch(i);
            if i == 0 && (1 || pitch(99)) { drop(i); }
            else { set(i,time(i),beats(i),pitch(i)-2,velocity(i)); }
        }
        if count == selected && total == 134 && !(0 && pitch(-1)) {
            add(0, .5, pitch(0) - 2 * 3 + pick(-1 % 2, 0, 1), .4);
        }",
    )
    .unwrap()
    .plan(&project, 2, &[5, 3], &Params::new(), 0)
    .unwrap();
    let change = project.apply(&plan.edits, 6, &[]).unwrap();
    let notes = &change.project.clip(2).unwrap().1.notes;
    assert_eq!(
        notes.iter().map(|n| (n.id, n.pitch)).collect::<Vec<_>>(),
        [(6, 60), (4, 67), (5, 67)]
    );
    assert_eq!(notes[1], project.tracks[0].clips[0].notes[1]);
    assert_eq!(
        (
            plan.summary.changed,
            plan.summary.added,
            plan.summary.removed
        ),
        (1, 1, 1)
    );
    for selection in [&[3, 3][..], &[8][..]] {
        assert!(
            script("drop(0);")
                .unwrap()
                .plan(&project, 2, selection, &Params::new(), 0)
                .is_err()
        );
    }
}

#[test]
fn invalid_math_and_bad_outputs_abort_whole_program() {
    let original = phrase();
    for bad in [
        "mix(gain,1/0);",
        "drop(-1);",
        "drop(1.5);",
        "set(count,0,1,60,1);",
        "mix(pan,sqrt(-1));",
        "drop(pick(1,0));",
        "mix(99,0);",
        "point(gain,1,3);",
        "add(0,1,59.5,1);",
        "add(0,tick/2,60,1);",
        "add(length,1,60,1);",
        "add(1,1,60,-1);",
        "mix(pan,clamp(1,3,0));",
        "point(pan,0,1); point(pan,0,-1);",
        "for i in 1.5 {}",
        "for i in 70000 {}",
        "for i in 4200 {point(tone,i/500,0.5);}",
    ] {
        let code = script(&format!("drop(0); {bad}")).unwrap();
        assert!(
            code.plan(&original, 2, &[], &Params::new(), 0).is_err(),
            "{bad}"
        );
    }
    assert_eq!(original, phrase());
}

#[test]
fn endless_work_and_parser_depth_are_bounded() {
    for bomb in ["!".repeat(50000), "(".repeat(50000), "max(".repeat(12000)] {
        assert!(script(&format!("let a = {bomb}0;")).is_err());
    }
    assert!(script(&"if 1 {".repeat(8000)).is_err());
    let slow = script("for i in 65536 {for j in 65536 {}}").unwrap();
    let err = slow.plan(&phrase(), 2, &[], &Params::new(), 0).unwrap_err();
    assert!(format!("{err:#}").contains("budget"));
}

#[test]
fn automation_preserves_exterior_and_mix_is_track_scoped() {
    let mut p = phrase();
    let t = &mut p.tracks[0];
    t.clips[0].start = 3.;
    t.clips[0].length = 5.;
    t.automation.push(Automation {
        param: Param::Pan,
        points: vec![
            Point {
                beat: 0.,
                value: -1.,
            },
            Point {
                beat: 6.,
                value: 0.,
            },
            Point {
                beat: 12.,
                value: 1.,
            },
        ],
    });
    let tool =
        script("point(pan,length,-0.75);point(pan,0,0.75);mix(gain,0.8);mix(tone,0.4);").unwrap();
    let plan = tool.plan(&p, 2, &[], &Params::new(), 0).unwrap();
    let b = p.apply(&plan.edits, p.next_id(), &[]).unwrap().project;
    let a = &p.tracks[0];
    let t = &b.tracks[0];
    assert_eq!(t.gain, 0.8);
    assert_eq!(t.patch.tone, 0.4);
    assert_eq!(t.value_at(Param::Pan, 3.), 0.75);
    assert_eq!(t.value_at(Param::Pan, 8.), -0.75);
    for beat in [0., 1., 2.9, 8.2, 10., 12.] {
        assert!((t.value_at(Param::Pan, beat) - a.value_at(Param::Pan, beat)).abs() < 1e-6);
    }
    assert_eq!(t.clips, a.clips);
}

#[test]
fn parameters_are_strict_and_seeds_repeat() {
    let code = script("add(0,1,60+shift,random());").unwrap();
    let roll = |value, seed| {
        code.plan(
            &phrase(),
            2,
            &[],
            &Params::from([("shift".into(), value)]),
            seed,
        )
    };
    for bad in [-13., 0.4, 13., f64::NAN] {
        assert!(roll(bad, 1).is_err());
    }
    assert!(
        code.plan(&phrase(), 2, &[], &Params::from([("typo".into(), 1.)]), 1)
            .is_err()
    );
    let note = |seed| {
        let plan = roll(-12., seed).unwrap();
        let Edit::AddNotes { notes, .. } = &plan.edits[0] else {
            panic!()
        };
        notes[0]
    };
    assert_eq!(note(1).pitch, 48);
    assert_eq!(note(1), note(1));
    assert_ne!(note(1), note(2));
}

#[cfg(unix)]
#[test]
fn discovery_never_follows_links_or_hijacks_a_builtin() {
    use std::{fs, os::unix::fs::symlink};
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("extensions");
    fs::create_dir(&dir).unwrap();
    let outside = root.path().join("outside");
    fs::write(&outside, TEMPLATE).unwrap();
    symlink(&outside, dir.join("link.cadenza")).unwrap();
    fs::hard_link(&outside, dir.join("alias.cadenza")).unwrap();
    symlink(&dir, root.path().join("alias")).unwrap();
    assert_eq!(Catalog::refresh(&root.path().join("alias")).issues.len(), 1);
    fs::write(dir.join("huge.cadenza"), vec![42; MAX_BYTES + 1]).unwrap();
    fs::write(
        dir.join("reserved.cadenza"),
        TEMPLATE.replace("jam.afterglow", "cadence.orbit"),
    )
    .unwrap();
    fs::write(dir.join("bad.cadenza"), [0xff]).unwrap();
    fs::write(dir.join("not.cadence"), TEMPLATE).unwrap();
    fs::write(dir.join(".hidden.cadenza"), TEMPLATE).unwrap();
    fs::write(dir.join("one.cadenza"), TEMPLATE).unwrap();
    fs::write(dir.join("two.cadenza"), TEMPLATE).unwrap();
    let loaded = Catalog::refresh(&dir);
    assert_eq!(loaded.issues.len(), 7, "{:?}", loaded.issues);
    assert!(loaded.get("jam.afterglow").is_err());
    assert!(loaded.get("cadence.orbit").unwrap().file.is_none());
    fs::remove_file(dir.join("one.cadenza")).unwrap();
    let loaded = Catalog::refresh(&dir);
    assert_eq!(
        loaded.get("jam.afterglow").unwrap().file.as_deref(),
        Some("two.cadenza")
    );
    assert!(loaded.get("../outside").is_err());
}

#[test]
fn writes_and_seed_are_derived_even_for_unreached_branches() {
    let code =
        script("if 0 { mix(gain, random()); point(pan, 0, 1); drop(0); } add(0,1,60,.8);").unwrap();
    assert_eq!(
        code.writes,
        [
            Write::TrackMix,
            Write::ClipAutomation,
            Write::RemoveNotes,
            Write::AddNotes
        ]
    );
    assert!(code.uses_seed);
    assert!(!Script::parse(TEMPLATE.into()).unwrap().uses_seed);
}

#[test]
fn bundled_scripts_make_valid_auditions() {
    let project = cadence_core::library::songs().remove(0);
    let clip = &project.tracks[0].clips[0];
    for entry in Catalog::default().entries {
        let plan = entry
            .script
            .plan(&project, clip.id, &[], &Params::new(), 0)
            .unwrap();
        let change = project.apply(&plan.edits, project.next_id(), &[]).unwrap();
        assert_ne!(*change.project, project);
    }
}
