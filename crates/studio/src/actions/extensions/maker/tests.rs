use super::*;
use crate::{
    storage,
    studio::{Completion, Services, Work},
};
use cadence_core::Command;
use cadence_extensions::{TEMPLATE, Write};
use std::{fs, sync::mpsc};

fn isolated() -> (Studio, mpsc::Receiver<Work>) {
    let mut s = Studio::new();
    let (submit, jobs) = mpsc::sync_channel(5);
    s.open_extensions();
    s.services = Some(Services {
        server: None,
        submit,
        complete: mpsc::channel().1,
        wake: Arc::new(|| ()),
    });
    (s, jobs)
}

fn work(root: &Path, jobs: &mpsc::Receiver<Work>) -> Completion {
    let w = jobs.try_recv().unwrap();
    let done = storage::run(root, &mut Default::default(), w.job, &w.snapshot);
    Completion {
        done,
        snapshot: w.snapshot,
        author: w.author,
        revision: w.revision,
        call: w.call,
    }
}

#[test]
fn source_checks_are_private_and_never_run_or_install_without_approval() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let (mut s, jobs) = isolated();
    let before = s.session.revision();
    let dropped = dir.join("new.cadenza");
    fs::write(&dropped, TEMPLATE).unwrap();
    s.begin_review("File".into(), Source::Drop(dropped.clone()));
    let late = work(dir, &jobs);
    s.dismiss();
    s.open_extensions();
    s.finish(late);
    assert!(s.extensions.draft.is_none());
    assert!(!dir.join("extensions").exists());
    s.check_draft();
    s.save_draft();
    assert!(jobs.try_recv().is_err());
    s.begin_review("File".into(), Source::Drop(dropped.clone()));
    s.finish(work(dir, &jobs));
    let state = &s.extensions;
    let script = state
        .draft
        .as_ref()
        .unwrap()
        .validation()
        .unwrap()
        .as_ref()
        .unwrap();
    assert_eq!(script.writes, [Write::AddNotes]);
    assert!(state.catalog.get("jam.afterglow").is_err());
    assert!(
        s.run_command(
            Command::Extension {
                id: "jam.afterglow".into()
            },
            Author::Agent
        )
        .is_err()
    );
    s.extensions
        .draft
        .as_mut()
        .unwrap()
        .input
        .insert("// different\n");
    s.save_draft();
    assert!(jobs.try_recv().is_err());
    s.check_draft();
    s.finish(work(dir, &jobs));
    fs::write(&dropped, "changed after the check").unwrap();
    s.save_draft();
    s.finish(work(dir, &jobs));
    assert!(s.extensions.draft.is_none());
    assert_eq!(s.extensions.selected, "jam.afterglow");
    assert_eq!(
        fs::read_to_string(dir.join("extensions/jam.afterglow.cadenza")).unwrap(),
        format!("// different\n{TEMPLATE}")
    );
    assert_eq!(s.session.revision(), before);
    assert!(s.session.variation().is_none());
    assert!(!s.status.playing);
}

#[test]
fn duplicate_is_a_no_op_and_updates_require_a_second_decision() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let (mut s, jobs) = isolated();
    let before = s.session.revision();
    for _ in 0..2 {
        s.begin_review("Paste".into(), Source::Text(TEMPLATE.into()));
        s.finish(work(dir, &jobs));
        s.save_draft();
        if s.extensions.busy {
            s.finish(work(dir, &jobs));
        }
        assert!(
            !s.extensions
                .catalog
                .get("jam.afterglow")
                .unwrap()
                .has_previous
        );
    }
    let newer = TEMPLATE.replace("1 7 |", "1 3 |");
    s.begin_review("New".into(), Source::Text(newer.clone()));
    s.finish(work(dir, &jobs));
    s.save_draft();
    assert!(s.extensions.draft.as_ref().unwrap().confirming);
    assert!(jobs.try_recv().is_err());
    s.save_draft();
    s.finish(work(dir, &jobs));
    let installed = s.extensions.catalog.get("jam.afterglow").unwrap();
    assert_eq!(installed.script.source, newer);
    assert!(installed.has_previous);
    s.begin_review("Previous".into(), Source::Previous(installed.clone()));
    s.finish(work(dir, &jobs));
    assert_eq!(s.extensions.draft.as_ref().unwrap().input.text, TEMPLATE);
    assert_eq!(s.session.revision(), before);
    assert!(s.session.variation().is_none());
}

#[test]
fn every_factory_tool_can_be_cloned_with_its_current_settings() {
    let catalog = Catalog::default();
    for entry in &catalog.entries {
        let script = &entry.script;
        let params = script
            .manifest
            .controls
            .iter()
            .map(|c| (c.key.clone(), c.max))
            .collect();
        let copy = Script::parse(fork(script, &catalog, &params)).unwrap();
        assert!(copy.manifest.id.starts_with("local."));
        assert_eq!(copy.writes, script.writes);
        for c in &copy.manifest.controls {
            assert_eq!(c.default, c.max);
        }
        let again = Script::parse(fork(&copy, &catalog, &params)).unwrap();
        assert_ne!(copy.manifest.id, again.manifest.id);
    }
}

#[test]
fn invalid_paste_shows_the_line_and_cannot_install() {
    let temp = tempfile::tempdir().unwrap();
    let (mut s, jobs) = isolated();
    for (needle, replacement, line) in [
        ("jam.afterglow", "../bad", 2),
        ("time(i)", "bad(i)", 10),
        ("@name", "@unknown", 4),
        ("@api", "//\u{202e}@api", 1),
    ] {
        s.begin_review(
            "Paste".into(),
            Source::Text(TEMPLATE.replace(needle, replacement)),
        );
        s.finish(work(temp.path(), &jobs));
        let err = s
            .extensions
            .draft
            .as_ref()
            .unwrap()
            .validation()
            .unwrap()
            .as_ref()
            .err()
            .unwrap();
        assert!(err.starts_with(&format!("Line {line}:")), "{err}");
        s.save_draft();
        assert!(jobs.try_recv().is_err());
    }
    assert!(!temp.path().join("extensions").exists());
}
