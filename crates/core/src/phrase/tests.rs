use super::*;

/// E4 G4 D5 A4 D5 over a bar, eight times in one clip. D5 twice, so matching by pitch and beat
/// alone would be easy to get wrong.
const BAR: [(f64, f64, u8, f32); 5] = [
    (0., 0.5, 64, 0.8),
    (0.5, 1., 67, 0.6),
    (1.5, 0.5, 74, 0.6),
    (2., 1., 69, 0.6),
    (3., 0.75, 74, 0.6),
];

fn song(bars: usize) -> Session {
    let mut p = Project::blank("Hook");
    let mut track = Track {
        id: 1,
        name: "Keys".into(),
        ..Track::default()
    };
    let mut notes = vec![];
    for bar in 0..bars {
        for (start, length, pitch, velocity) in BAR {
            notes.push(Note {
                id: 100 + notes.len() as u64,
                start: bar as f64 * 4. + start,
                length,
                pitch,
                velocity,
            });
        }
    }
    track.clips.push(Clip {
        id: 2,
        name: "Hook".into(),
        length: bars as f64 * 4.,
        notes,
        ..Clip::default()
    });
    p.length = 64.;
    p.loop_end = 64.;
    p.tracks = vec![track];
    Session::new(p).unwrap()
}

fn id(bar: u64, k: u64) -> u64 {
    100 + (bar - 1) * 5 + k
}

fn note(s: &Session, id: u64) -> Option<Note> {
    let all = s.project().tracks.iter().flat_map(|t| &t.clips);
    all.flat_map(|c| &c.notes).find(|n| n.id == id).copied()
}

fn edit(s: &mut Session, edits: Vec<Edit>) {
    let change = s.stage(&edits, &[]).unwrap();
    assert!(s.commit("Hand edit", Author::You, change.project).unwrap());
}

fn change(clip: u64, note: u64) -> Edit {
    Edit::Note {
        clip,
        note,
        start: None,
        length: None,
        pitch: None,
        velocity: None,
    }
}

fn pitch(s: &mut Session, note: u64, to: u8) {
    let mut e = change(2, note);
    if let Edit::Note { pitch, .. } = &mut e {
        *pitch = Some(to);
    }
    edit(s, vec![e]);
}

fn nudge(s: &mut Session, note: u64, to: f64, louder: f32) {
    let mut e = change(2, note);
    if let Edit::Note {
        start, velocity, ..
    } = &mut e
    {
        *start = Some(to);
        *velocity = Some(louder);
    }
    edit(s, vec![e]);
}

fn link(s: &mut Session) -> u64 {
    s.link_phrase(2, Some(0.), Some(4.), &[], None, Author::You)
        .unwrap()
}

fn carry(s: &mut Session, repeat: usize) -> Result<usize> {
    s.carry_phrase(1, repeat, None, Author::You)
}

fn texts(s: &Session, repeat: usize) -> Vec<String> {
    let view = s.phrases(None);
    let different = &view.phrases[0].repeats[repeat - 1].different;
    different.iter().map(|d| d.text.clone()).collect()
}

#[test]
fn one_pitch_take_includes_the_original_and_undo_restores_every_exception() {
    let mut s = song(8);
    let phrase = link(&mut s);
    nudge(&mut s, id(6, 2), 21.75, 0.743);
    pitch(&mut s, id(3, 4), 76);
    let hand = s.project().clone();
    let links = s.phrases(Some(phrase));
    let mut expected = (*hand).clone();
    for n in &mut expected.tracks[0].clips[0].notes {
        if (1..=8).any(|bar| n.id == id(bar, 2)) {
            n.pitch = 71;
        }
    }
    assert_eq!(
        s.pitch_phrase(phrase, id(6, 2), 71, Author::Agent).unwrap(),
        8
    );
    let b = s.phrases(Some(phrase));
    let pending = b.pending.unwrap();
    assert_eq!(pending.label, "D5 → B4 in 8 repeats");
    assert_eq!(
        pending.lines,
        [
            "03.4.1 · E5 keeps its own pitch",
            "06.2.4 · B4 keeps its own timing and dynamics",
        ]
    );
    assert!(pending.kept.is_empty());
    assert_eq!(**s.project(), expected);
    assert_eq!(b.phrases[0].shared[2].pitch, 71);
    assert_eq!(texts(&s, 6), ["B4 0.25 later", "B4 60% → 74%"]);
    assert_eq!(texts(&s, 3), ["D5 → E5"]);
    s.compare(Side::A).unwrap();
    assert_eq!(s.project(), &hand);
    assert_eq!(s.phrases(Some(phrase)).phrases, links.phrases);
    assert!(s.pitch_phrase(phrase, id(1, 2), 72, Author::Agent).is_err());
    s.keep().unwrap();
    assert_eq!(**s.project(), expected);
    assert_eq!(s.phrases(Some(phrase)).phrases, b.phrases);
    s.undo().unwrap();
    assert_eq!(s.project(), &hand);
    assert_eq!(s.phrases(Some(phrase)), links);
    s.redo().unwrap();
    assert_eq!(**s.project(), expected);
    assert_eq!(s.phrases(Some(phrase)).phrases, b.phrases);
}

#[test]
fn pitch_respects_a_local_anchor_a_collision_and_a_missing_match() {
    let mut s = song(4);
    let phrase = link(&mut s);
    pitch(&mut s, id(1, 2), 72);
    pitch(&mut s, id(2, 3), 71);
    nudge(&mut s, id(2, 2), 5.75, 0.9);
    edit(
        &mut s,
        vec![Edit::RemoveNotes {
            clip: 2,
            notes: vec![id(3, 2)],
        }],
    );
    let hand = s.project().clone();
    let links = s.phrases(Some(phrase));
    for (note, pitch) in [
        (0, 71),
        (999, 71),
        (id(3, 2), 71),
        (id(4, 2), 128),
        (id(4, 2), 74),
    ] {
        assert!(s.pitch_phrase(phrase, note, pitch, Author::Agent).is_err());
        assert_eq!(s.phrases(Some(phrase)), links);
        assert_eq!(s.project(), &hand);
    }
    assert_eq!(
        s.pitch_phrase(phrase, id(1, 2), 71, Author::Agent).unwrap(),
        1
    );
    let pending = s.phrases(None).pending.unwrap();
    assert_eq!(pending.kept.len(), 3);
    assert_eq!(pending.kept[0].text, "C5 keeps its own pitch");
    assert_eq!(pending.kept[1].text, "B4 already plays here");
    assert!(
        pending
            .lines
            .contains(&"02.2.4 · D5 keeps its own timing and dynamics".into())
    );
    assert_eq!(note(&s, id(1, 2)).unwrap().pitch, 72);
    assert_eq!(note(&s, id(2, 2)).unwrap().pitch, 74);
    assert!(note(&s, id(3, 2)).is_none());
    assert_eq!(note(&s, id(4, 2)).unwrap().pitch, 71);
    s.discard().unwrap();
    assert_eq!(s.project(), &hand);
    assert_eq!(s.phrases(Some(phrase)), links);
    pitch(&mut s, id(4, 2), 70);
    let links = s.phrases(Some(phrase));
    let err = s
        .pitch_phrase(phrase, id(1, 2), 71, Author::Agent)
        .unwrap_err();
    assert!(err.to_string().contains("No linked notes can change pitch"));
    assert_eq!(s.phrases(Some(phrase)), links);
}

#[test]
fn carry_names_a_timing_conflict_by_the_pitch_that_lands() {
    let mut s = song(2);
    link(&mut s);
    nudge(&mut s, id(1, 2), 1.625, 0.6);
    pitch(&mut s, id(1, 2), 71);
    nudge(&mut s, id(2, 2), 5.75, 0.6);
    assert_eq!(carry(&mut s, 1).unwrap(), 1);
    let pending = s.phrases(None).pending.unwrap();
    assert_eq!(pending.lines, ["02.2.4 · B4 keeps its own timing"]);
    assert_eq!(pending.kept[0].note, Some(id(2, 2)));
    let actual = note(&s, id(2, 2)).unwrap();
    assert_eq!((actual.pitch, actual.start), (71, 5.75));
}

#[test]
fn eight_bars_take_a_new_note_and_keep_one_nudge() {
    let mut s = song(8);
    assert_eq!(link(&mut s), 1);
    nudge(&mut s, id(5, 2), 17.56, 0.72);
    pitch(&mut s, id(1, 2), 71);
    let before = s.project().clone();
    assert_eq!(texts(&s, 1), ["D5 → B4"]);
    assert_eq!(texts(&s, 5), ["D5 0.06 later", "D5 60% → 72%"]);

    assert_eq!(carry(&mut s, 1).unwrap(), 7);
    let take = s.variation().unwrap();
    assert_eq!(take.edits.len(), 7);
    assert_eq!(take.entry.label, "D5 → B4 in 7 more repeats");
    let pending = s.phrases(None).pending.unwrap();
    assert!(pending.kept.is_empty());
    assert_eq!(
        pending.lines,
        ["05.2.3 · B4 keeps its own timing and dynamics"]
    );
    for bar in 1..=8 {
        assert_eq!(note(&s, id(bar, 2)).unwrap().pitch, 71);
        assert_eq!(note(&s, id(bar, 4)).unwrap().pitch, 74, "the second D5");
    }
    let nudged = note(&s, id(5, 2)).unwrap();
    assert_eq!((nudged.start, nudged.velocity), (17.56, 0.72));
    s.compare(Side::A).unwrap();
    assert_eq!(**s.project(), *before);
    assert_eq!(texts(&s, 1), ["D5 → B4"]);
    s.compare(Side::B).unwrap();
    assert!(texts(&s, 1).is_empty());

    s.keep().unwrap();
    assert!(texts(&s, 1).is_empty());
    let after = s.project().clone();
    s.undo().unwrap();
    assert_eq!(**s.project(), *before);
    assert_eq!(texts(&s, 1), ["D5 → B4"]);
    assert!(texts(&s, 2).is_empty());
    s.redo().unwrap();
    assert_eq!(**s.project(), *after);
    assert!(texts(&s, 1).is_empty() && texts(&s, 2).is_empty());
    assert_eq!(texts(&s, 5).len(), 2);

    // The second D5 is its own note, and a second carry builds on the first.
    pitch(&mut s, id(1, 4), 76);
    assert_eq!(texts(&s, 1), ["D5 → E5"]);
    carry(&mut s, 1).unwrap();
    s.keep().unwrap();
    for bar in 1..=8 {
        assert_eq!(note(&s, id(bar, 2)).unwrap().pitch, 71);
        assert_eq!(note(&s, id(bar, 4)).unwrap().pitch, 76);
    }
    assert_eq!(
        note(&s, id(5, 2)),
        Some(Note {
            pitch: 71,
            ..nudged
        })
    );
}

#[test]
fn discard_leaves_the_song_and_the_links_alone() {
    let mut s = song(4);
    link(&mut s);
    pitch(&mut s, id(1, 0), 60);
    let before = s.project().clone();
    let view = s.phrases(Some(0));
    carry(&mut s, 1).unwrap();
    s.discard().unwrap();
    assert_eq!(**s.project(), *before);
    assert_eq!(s.phrases(Some(0)), view);
}

#[test]
fn a_repeat_with_its_own_pitch_is_named_and_kept() {
    let mut s = song(4);
    link(&mut s);
    pitch(&mut s, id(3, 2), 72);
    pitch(&mut s, id(1, 2), 71);
    assert_eq!(carry(&mut s, 1).unwrap(), 2);
    let kept = s.phrases(None).pending.unwrap().kept;
    assert_eq!(kept.len(), 1);
    assert_eq!((kept[0].repeat, kept[0].field), (3, Field::Pitch));
    assert_eq!(kept[0].text, "C5 keeps its own pitch");
    s.keep().unwrap();
    assert_eq!(note(&s, id(3, 2)).unwrap().pitch, 72);
    assert_eq!(texts(&s, 3), ["B4 → C5"]);

    // Two independent edits, carried from two places, both land.
    pitch(&mut s, id(2, 0), 65);
    pitch(&mut s, id(4, 3), 70);
    carry(&mut s, 2).unwrap();
    s.keep().unwrap();
    carry(&mut s, 4).unwrap();
    s.keep().unwrap();
    for bar in 1..=4 {
        assert_eq!(note(&s, id(bar, 0)).unwrap().pitch, 65);
        assert_eq!(note(&s, id(bar, 3)).unwrap().pitch, 70);
    }
}

#[test]
fn carrying_only_some_changes_leaves_the_rest_local() {
    let mut s = song(4);
    link(&mut s);
    nudge(&mut s, id(1, 2), 1.6, 0.9);
    pitch(&mut s, id(1, 2), 71);
    let only = [Pick {
        note: id(1, 2),
        field: Field::Pitch,
    }];
    s.carry_phrase(1, 1, Some(&only), Author::You).unwrap();
    s.keep().unwrap();
    let other = note(&s, id(2, 2)).unwrap();
    assert_eq!((other.pitch, other.start, other.velocity), (71, 5.5, 0.6));
    assert_eq!(texts(&s, 1), ["B4 0.1 later", "B4 60% → 90%"]);
    let wrong = [Pick {
        note: id(1, 2),
        field: Field::Pitch,
    }];
    let e = s.carry_phrase(1, 1, Some(&wrong), Author::You).unwrap_err();
    assert!(e.to_string().contains("no such change"));
}

#[test]
fn notes_added_and_removed_carry_by_identity() {
    let mut s = song(4);
    link(&mut s);
    pitch(&mut s, id(2, 3), 68);
    let new = NoteInput {
        id: 900,
        start: 1.,
        length: 0.25,
        pitch: 60,
        velocity: 0.5,
    };
    edit(
        &mut s,
        vec![
            Edit::AddNotes {
                clip: 2,
                notes: vec![new],
            },
            Edit::RemoveNotes {
                clip: 2,
                notes: vec![id(1, 3)],
            },
        ],
    );
    assert_eq!(texts(&s, 1), ["A4 left out", "C4 added"]);
    carry(&mut s, 1).unwrap();
    let pending = s.phrases(None).pending.unwrap();
    assert_eq!(pending.kept[0].text, "G#4 was changed here, so it stays");
    s.keep().unwrap();
    assert!(note(&s, id(3, 3)).is_none() && note(&s, id(2, 3)).is_some());
    let view = s.phrases(Some(0));
    let slot = view.phrases[0].shared.iter().position(|n| n.pitch == 60);
    let ids: Vec<_> = view.phrases[0]
        .repeats
        .iter()
        .map(|r| r.notes[slot.unwrap()])
        .collect();
    assert_eq!(ids[0], 900);
    for (k, id) in ids.iter().enumerate() {
        assert_eq!(note(&s, *id).unwrap().start, k as f64 * 4. + 1.);
    }
    // The new notes are linked like the old ones.
    pitch(&mut s, ids[2], 62);
    carry(&mut s, 3).unwrap();
    s.keep().unwrap();
    assert!(ids.iter().all(|&id| note(&s, id).unwrap().pitch == 62));
}

#[test]
fn a_change_that_would_double_a_local_note_stops_there() {
    let mut s = song(4);
    link(&mut s);
    let own = NoteInput {
        id: 900,
        start: 5.5,
        length: 0.5,
        pitch: 71,
        velocity: 0.5,
    };
    edit(
        &mut s,
        vec![Edit::AddNotes {
            clip: 2,
            notes: vec![own],
        }],
    );
    pitch(&mut s, id(1, 2), 71);
    assert_eq!(carry(&mut s, 1).unwrap(), 2);
    let kept = s.phrases(None).pending.unwrap().kept;
    assert_eq!(kept[0].text, "B4 already plays here");
    assert_eq!(note(&s, id(2, 2)).unwrap().pitch, 74);
}

#[test]
fn moves_renames_and_deletes_never_repoint_a_link() {
    let mut s = song(1);
    edit(
        &mut s,
        vec![
            Edit::DuplicateClip {
                clip: 2,
                id: Some(20),
                start: Some(8.),
                track: None,
            },
            Edit::DuplicateClip {
                clip: 2,
                id: Some(30),
                start: Some(16.),
                track: None,
            },
        ],
    );
    let id = s
        .link_phrase(2, None, None, &[], Some("Riff".into()), Author::You)
        .unwrap();
    let clip = |clip, name: Option<&str>, start| Edit::Clip {
        clip,
        track: None,
        name: name.map(Into::into),
        start,
        length: None,
        muted: None,
        audio: None,
    };
    edit(&mut s, vec![clip(20, Some("Bridge"), Some(33.5))]);
    edit(&mut s, vec![Edit::RemoveClip { clip: 30 }]);
    // A later copy is independent until it is linked.
    edit(
        &mut s,
        vec![Edit::DuplicateClip {
            clip: 2,
            id: Some(40),
            start: Some(48.),
            track: None,
        }],
    );
    pitch(&mut s, 102, 71);
    let view = s.phrases(Some(id));
    let states: Vec<_> = view.phrases[0].repeats.iter().map(|r| r.state).collect();
    assert_eq!(states, [Presence::Here, Presence::Here, Presence::Gone]);
    assert_eq!(s.carry_phrase(id, 1, None, Author::You).unwrap(), 1);
    s.keep().unwrap();
    let heard = |s: &Session, clip| s.project().clip(clip).unwrap().1.notes[2].pitch;
    assert_eq!((heard(&s, 20), heard(&s, 40)), (71, 74));
    for _ in 0..4 {
        s.undo().unwrap();
    }
    let view = s.phrases(Some(id));
    assert!(
        view.phrases[0]
            .repeats
            .iter()
            .all(|r| r.state == Presence::Here)
    );
    assert_eq!(heard(&s, 30), 74);
}

#[test]
fn a_split_repeat_is_left_out_and_a_split_source_refused() {
    let mut s = song(4);
    link(&mut s);
    edit(
        &mut s,
        vec![Edit::Split {
            clip: 2,
            beat: 10.,
            id: Some(50),
        }],
    );
    let states: Vec<_> = s.phrases(None).phrases[0]
        .repeats
        .iter()
        .map(|r| r.state)
        .collect();
    use Presence::*;
    assert_eq!(states, [Here, Here, Apart, Apart]);
    assert!(carry(&mut s, 3).unwrap_err().to_string().contains("split"));
    pitch(&mut s, id(1, 0), 60);
    assert_eq!(carry(&mut s, 1).unwrap(), 1);
}

#[test]
fn linking_tells_repeated_notes_apart_and_reports_what_differs() {
    let mut s = song(8);
    nudge(&mut s, id(5, 4), 19.06, 0.72);
    pitch(&mut s, id(6, 0), 62);
    edit(
        &mut s,
        vec![Edit::RemoveNotes {
            clip: 2,
            notes: vec![id(7, 2)],
        }],
    );
    let found = s.find_phrase(2, Some(0.), Some(4.), &[]).unwrap();
    assert_eq!((found.repeats, found.different, found.linked), (8, 3, None));
    link(&mut s);
    assert_eq!(texts(&s, 5), ["D5 0.06 later", "D5 60% → 72%"]);
    assert_eq!(texts(&s, 6), ["E4 → D4"]);
    let view = s.phrases(Some(1));
    let seven = &view.phrases[0].repeats[6].notes;
    assert_eq!(seven[..], [id(7, 0), id(7, 1), 0, id(7, 3), id(7, 4)]);
    let again = s.link_phrase(2, Some(4.), Some(4.), &[], None, Author::You);
    assert!(again.unwrap_err().to_string().contains("already linked"));
}

#[test]
fn linked_copies_are_one_take_and_come_and_go_with_history() {
    let mut s = song(1);
    let n = s.copy_phrase(2, Some(0.), Some(4.), 7, None, Author::You);
    assert_eq!(n.unwrap(), 7);
    assert_eq!(s.phrases(None).phrases[0].repeats.len(), 8);
    s.discard().unwrap();
    assert!(s.phrases(None).phrases.is_empty());
    s.copy_phrase(2, Some(0.), Some(4.), 7, None, Author::You)
        .unwrap();
    s.keep().unwrap();
    let clip = s.project().clip(2).unwrap().1;
    assert_eq!((clip.length, clip.notes.len()), (32., 40));
    s.undo().unwrap();
    assert!(s.phrases(None).phrases.is_empty());
    s.redo().unwrap();
    assert_eq!(s.phrases(None).phrases[0].repeats.len(), 8);
    let blocked = s.copy_phrase(2, Some(28.), Some(4.), 1, None, Author::You);
    assert!(blocked.unwrap_err().to_string().contains("already linked"));

    // Undoing the copies and writing something else ends the link for good.
    s.undo().unwrap();
    pitch(&mut s, id(1, 0), 60);
    assert!(s.phrases(None).phrases.is_empty() && s.redoable().is_none());
}

#[test]
fn clip_copies_keep_expression_and_refuse_to_overlap() {
    let mut s = song(1);
    let point = PerformancePoint {
        beat: 1.,
        state: Expression {
            bend: 2048,
            ..Default::default()
        },
    };
    edit(
        &mut s,
        vec![Edit::Performance {
            clip: 2,
            points: vec![point],
        }],
    );
    let inside = s.copy_phrase(2, Some(0.), Some(2.), 1, None, Author::You);
    assert!(inside.is_err());
    s.copy_phrase(2, None, None, 2, None, Author::You).unwrap();
    s.keep().unwrap();
    let clips = &s.project().tracks[0].clips;
    let starts: Vec<_> = clips.iter().map(|c| c.start).collect();
    assert_eq!(starts, [0., 4., 8.]);
    assert!(
        clips
            .iter()
            .all(|c| c.performance == [point] && c.name == "Hook")
    );
    let mut s = song(1);
    edit(
        &mut s,
        vec![Edit::DuplicateClip {
            clip: 2,
            id: None,
            start: Some(10.),
            track: None,
        }],
    );
    let e = s.copy_phrase(2, None, None, 3, None, Author::You);
    assert!(e.unwrap_err().to_string().contains("in the way"));
}

#[test]
fn repeats_already_changed_by_hand_only_catch_the_link_up() {
    let mut s = song(3);
    link(&mut s);
    let undo = s.project().clone();
    let all = vec![id(1, 2), id(2, 2), id(3, 2)];
    edit(
        &mut s,
        vec![Edit::Transpose {
            clip: 2,
            notes: Some(all),
            semitones: -3,
        }],
    );
    assert_eq!(carry(&mut s, 2).unwrap(), 0);
    assert!(s.variation().is_none());
    assert!((1..=3).all(|r| texts(&s, r).is_empty()));
    s.undo().unwrap();
    assert_eq!(*s.project(), undo);
    assert!((1..=3).all(|r| texts(&s, r).is_empty()));
}

#[test]
fn another_song_ends_links_even_when_its_ids_match() {
    let mut s = song(4);
    link(&mut s);
    let other = (**song(4).project()).clone();
    s.open_document("Open", Author::You, other).unwrap();
    assert!(s.phrases(None).phrases.is_empty());
    s.undo().unwrap();
    assert!(s.phrases(None).phrases.is_empty());
    link(&mut s);
    s.redo().unwrap();
    assert!(s.phrases(None).phrases.is_empty());
}

#[test]
fn takes_and_other_owners_are_guarded() {
    let mut s = song(4);
    link(&mut s);
    let e = s.unlink_phrase(1, Author::Agent).unwrap_err();
    assert!(e.to_string().contains("musician"));
    let batch = vec![Edit::Tempo { bpm: 90. }];
    s.propose("Slower", Author::Agent, batch, &[]).unwrap();
    pitch_on_a(&mut s);
    assert!(
        s.variation().is_none(),
        "a hand edit on A replaces the take"
    );
    assert_eq!(texts(&s, 1), ["E4 → C4"]);
    s.propose("Slower", Author::Agent, vec![Edit::Tempo { bpm: 90. }], &[])
        .unwrap();
    assert!(carry(&mut s, 1).is_err());
    let e = s.link_phrase(2, Some(0.), Some(4.), &[], None, Author::Agent);
    assert!(e.is_err());
    s.discard().unwrap();

    // A carry replaced by a hand edit on A never moves the link forward.
    carry(&mut s, 1).unwrap();
    s.compare(Side::A).unwrap();
    let change = s.stage(&[Edit::Swing { amount: 0.2 }], &[]).unwrap();
    s.commit("Swing", Author::You, change.project).unwrap();
    assert_eq!(texts(&s, 1), ["E4 → C4"]);
    s.unlink_phrase(1, Author::You).unwrap();
    assert!(s.phrases(None).phrases.is_empty());
}

fn pitch_on_a(s: &mut Session) {
    s.compare(Side::A).unwrap();
    pitch(s, id(1, 0), 60);
}

#[test]
fn a_saved_song_says_nothing_about_links() {
    let mut s = song(4);
    let before = serde_json::to_string(&**s.project()).unwrap();
    link(&mut s);
    assert_eq!(serde_json::to_string(&**s.project()).unwrap(), before);
    assert!(!s.dirty());
}

#[test]
fn a_moved_second_d5_is_not_repaired_by_position() {
    let mut s = song(8);
    let before = s.revision();
    link(&mut s);
    assert!(s.revision() > before);
    nudge(&mut s, id(6, 4), 21.06, 0.72);
    pitch(&mut s, id(1, 4), 71);
    assert_eq!(carry(&mut s, 1).unwrap(), 7);
    assert_eq!(note(&s, id(6, 2)).unwrap().pitch, 74);
    let moved = note(&s, id(6, 4)).unwrap();
    assert_eq!(
        (moved.pitch, moved.start, moved.velocity),
        (71, 21.06, 0.72)
    );
    s.compare(Side::A).unwrap();
    let change = s.stage(&[Edit::Tempo { bpm: 90. }], &[]).unwrap();
    assert!(s.commit("Edit", Author::Agent, change.project).is_err());
    assert!(s.variation().is_some());
}

#[test]
fn recycled_ids_are_local_notes_and_undo_restores_the_old_pairing() {
    let mut s = song(4);
    link(&mut s);
    let gone = id(3, 2);
    edit(
        &mut s,
        vec![Edit::RemoveNotes {
            clip: 2,
            notes: vec![gone],
        }],
    );
    edit(
        &mut s,
        vec![Edit::AddNotes {
            clip: 2,
            notes: vec![NoteInput {
                id: gone,
                start: 9.5,
                length: 0.5,
                pitch: 74,
                velocity: 0.6,
            }],
        }],
    );
    pitch(&mut s, id(1, 2), 71);
    assert_eq!(carry(&mut s, 1).unwrap(), 2);
    assert_eq!(note(&s, gone).unwrap().pitch, 74);
    s.discard().unwrap();
    for _ in 0..3 {
        s.undo().unwrap();
    }
    pitch(&mut s, id(1, 2), 71);
    assert_eq!(carry(&mut s, 1).unwrap(), 3);
    assert_eq!(note(&s, gone).unwrap().pitch, 71);
}

#[test]
fn a_different_melody_on_the_same_grid_is_not_a_repeat() {
    let mut s = song(3);
    edit(
        &mut s,
        vec![Edit::Transpose {
            clip: 2,
            notes: Some((0..5).map(|i| id(2, i)).collect()),
            semitones: -12,
        }],
    );
    link(&mut s);
    let links = s.phrases(None);
    assert_eq!(links.phrases[0].repeats.len(), 2);
    assert_eq!(links.phrases[0].repeats[1].start, 8.);
}
