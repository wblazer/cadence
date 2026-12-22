use super::*;
use crate::storage;

pub(crate) fn editor() -> Studio {
    let mut s = Studio::startup(true);
    let mut p = Project::blank("Taking flight");
    p.bpm = 120.;
    for i in 0..3 {
        let sample = Sample {
            name: format!("Voice {i}"),
            sample_rate: 8000,
            disk: None,
            frames: vec![[0.1 * (i + 1) as f32; 2]; 32000],
        };
        p = storage::add_sample(&p, Arc::new(sample), None, 0., p.next_id())
            .unwrap()
            .0;
    }
    let id = p.tracks[1].clips[0].id;
    s.session = Session::new(p).unwrap();
    s.select(None, Some(id), None, Some(Panel::Notes)).unwrap();
    s.seek(3.);
    s.open_takes();
    assert!(s.hand_editing());
    assert!(s.input.take.is_none());
    s
}

#[test]
fn take_browser_preview_guard_repaint_undo_keep_then_print() {
    let mut s = editor();
    let p = s.session.project().clone();
    let clip = s.selection.clip.unwrap();
    let rev = s.session.revision();
    for t in &p.tracks[2..] {
        s.revise_takes(Some(CompAction::Add {
            take: t.clips[0].id,
            at: None,
            mute: true,
        }));
    }
    s.revise_takes(Some(CompAction::Pick {
        lane: 1,
        start: 1.,
        end: 3.,
    }));
    s.revise_takes(Some(CompAction::Pick {
        lane: 2,
        start: 3.,
        end: 5.,
    }));
    s.revise_takes(None);
    let e = s.input.editor.as_ref().unwrap();
    assert_eq!(e.stack().unwrap().picks.len(), 1);
    let solo = e.preview(Listen::Lane(0)).unwrap();
    assert!(solo.clip(clip).unwrap().1.takes.is_none());
    assert_eq!(s.session.revision(), rev);
    s.revise_takes(Some(CompAction::Pick {
        lane: 2,
        start: 3.,
        end: 5.,
    }));
    s.hear(Listen::Comp);
    s.keep_takes();
    assert_eq!(s.session.revision(), rev + 1);
    assert_eq!(s.status.beat, 3.);
    assert!(!s.status.playing);
    let comp = s.session.project().clone();
    assert_eq!(describe(&comp, clip, 0, 1).unwrap()["next_offset"], 1);
    assert_eq!(describe(&comp, clip, 1, 1).unwrap()["lanes"][0]["lane"], 2);
    assert!(describe(&comp, clip, 1, 257).is_err());
    assert!(comp.tracks[2..].iter().all(|t| t.clips[0].muted));
    let dir = tempfile::tempdir().unwrap();
    let (doc, id) = print(dir.path(), &comp, clip, s.session.next_id()).unwrap();
    let original = doc.clip(clip).unwrap().1;
    assert!(original.muted && original.takes.is_some());
    let result = doc.clip(id).unwrap().1;
    assert!(result.takes.is_none() && !result.muted);
    let sample = doc.sample(result.audio.unwrap().source).unwrap();
    assert!((sample.frames[48000][0] - 0.2).abs() < 0.0001);
    assert!((sample.frames[96000][0] - 0.3).abs() < 0.0001);
    s.session.undo().unwrap();
    assert_eq!(s.session.project(), &p);
}

#[test]
fn bank_unpainted_passes_and_print_the_original_without_losing_them() {
    let mut s = editor();
    let clip = s.selection.clip.unwrap();
    let take = s.session.project().tracks[2].clips[0].id;
    s.revise_takes(Some(CompAction::Add {
        take,
        at: None,
        mute: true,
    }));
    s.keep_takes();
    let p = s.session.project();
    let dir = tempfile::tempdir().unwrap();
    let (doc, id) = print(dir.path(), p, clip, s.session.next_id()).unwrap();
    let bank = doc.clip(clip).unwrap().1;
    assert!(bank.muted && bank.takes.as_ref().unwrap().lanes.len() == 1);
    let printed = doc.clip(id).unwrap().1;
    let sample = doc.sample(printed.audio.unwrap().source).unwrap();
    assert!(printed.takes.is_none() && !printed.muted);
    assert!((sample.frames[48000][0] - 0.1).abs() < 0.0001);
}

#[test]
fn cancel_keeps_song_and_no_input_is_armed_by_open_play_or_silent_start() {
    let mut s = editor();
    let p = s.session.project().clone();
    let take = p.tracks[2].clips[0].id;
    s.revise_takes(Some(CompAction::Add {
        take,
        at: None,
        mute: true,
    }));
    s.hear(Listen::Lane(1));
    assert!(s.input.take.is_none());
    s.start_punch();
    assert!(s.input.take.is_none());
    s.cancel_takes();
    assert!(s.input.editor.as_ref().unwrap().confirm);
    s.cancel_takes();
    assert!(s.input.editor.is_none());
    assert!(Arc::ptr_eq(s.session.project(), &p));
    assert!(s.session.undoable().is_none());
}
