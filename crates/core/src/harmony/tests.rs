use super::*;
use crate::{Author, Instrument, Note, Session, Side, Track, library};

fn melody(notes: &[u8]) -> Project {
    let mut p = Project::blank("Little song");
    let step = 16. / notes.len() as f64;
    p.tracks[0].clips[0].notes = notes
        .iter()
        .enumerate()
        .map(|(i, &pitch)| Note {
            id: i as u64 + 3,
            pitch,
            start: i as f64 * step,
            length: step * 0.8,
            velocity: 0.8,
        })
        .collect();
    p
}

#[test]
fn blank_is_a_starting_point_not_a_prediction() {
    let p = Project::blank("Untitled");
    let bank = palette(&p, Some(2), None).unwrap();
    assert_eq!(bank.basis, Basis::Blank);
    assert_eq!(bank.suggested_key, None);
    assert_eq!(bank.key, "C");
    assert_eq!(bank.suggested, [1, 6, 4, 5]);
    assert_eq!(
        bank.chords.each_ref().map(|c| c.name.as_str()),
        ["C", "Dm", "Em", "F", "G", "Am", "Bdim"]
    );
    let p = Project {
        tracks: vec![],
        ..p
    };
    let take = plan(&p, 1, None, Some("Am"), &[1, 6, 3, 7], Feel::Hold).unwrap();
    let project = p
        .apply(&take.edits, 1, &library::presets())
        .unwrap()
        .project;
    assert_eq!(project.tracks[0].clips[0].name, "Am F C G");
    assert_eq!(project.note_count(), 12);
}

#[test]
fn spells_keys_including_the_crossings_on_white_keys() {
    let names = |name: &str| palette(&Project::default(), None, Some(name)).unwrap();
    assert_eq!(names("F#").chords[6].notes, ["E#", "G#", "B"]);
    assert_eq!(names("G♭").chords[3].notes, ["Cb", "Eb", "Gb"]);
    assert_eq!(names("c# minor").chords[0].notes, ["C#", "E", "G#"]);
    assert_eq!(names("Bb").chords[0].notes, ["Bb", "D", "F"]);
    assert_eq!(names("A♯m").chords[1].notes, ["B#", "D#", "F#"]);
    assert_eq!(names("C♭ major").chords[0].pitches, [59, 63, 66]);
    assert_eq!(names("D#").key, "Eb");
    for root in 0..12 {
        for minor in [true, false] {
            let bank = names(&key_name(root, minor));
            assert_eq!((bank.root, bank.minor), (root, minor));
            for chord in &bank.chords {
                for (name, pitch) in chord.notes.iter().zip(chord.pitches) {
                    assert_eq!(analysis::Key::parse(name).unwrap().root, pitch % 12);
                }
            }
        }
    }
}

#[test]
fn suggests_by_sustained_pitch_and_ignores_drum_mappings() {
    let mut p = melody(&[69, 72, 76, 69]);
    let guess = palette(&p, Some(2), None).unwrap();
    assert_eq!(guess.key, "Am");
    assert_eq!(guess.basis, Basis::Clip);
    let transposed = palette(&p, Some(2), Some("Bb")).unwrap();
    assert_eq!(transposed.key, "Bb");
    assert_eq!(transposed.suggested_key.as_deref(), Some("Am"));
    for (i, d) in guess.suggested.into_iter().enumerate() {
        let target = p.tracks[0].clips[0].notes[i].pitch % 12;
        assert!(
            guess.chords[d as usize - 1]
                .pitches
                .iter()
                .any(|p| p % 12 == target)
        );
    }
    p.tracks[0].patch.instrument = Instrument::Kit;
    assert_eq!(palette(&p, Some(2), None).unwrap().basis, Basis::Blank);
    p.tracks.push(melody(&[62, 66, 69, 62]).tracks.remove(0));
    p.number_objects();
    let from_band = palette(&p, Some(2), None).unwrap();
    assert_eq!(from_band.basis, Basis::Song);
    assert_eq!(from_band.key, "D");
    p.tracks[1].muted = true;
    assert_eq!(palette(&p, Some(2), None).unwrap().basis, Basis::Blank);
}

#[test]
fn every_transition_is_an_inversion_in_one_hand() {
    for root in 0..12 {
        for minor in [false, true] {
            let bank = palette(&Project::default(), None, Some(&key_name(root, minor))).unwrap();
            for a in 1..=7 {
                for b in 1..=7 {
                    let voices = bank.voicings(&[a, b]).unwrap();
                    for (&d, hand) in [a, b].iter().zip(&voices) {
                        assert!(hand[0] >= 48 && hand[2] <= 70);
                        assert!(hand[0] < hand[1] && hand[1] < hand[2] && hand[2] - hand[0] <= 9);
                        let pitches = bank.chords[d as usize - 1].pitches.map(|p| p % 12);
                        assert!(hand.iter().all(|p| pitches.contains(&(p % 12))));
                    }
                    for (x, y) in voices[0].into_iter().zip(voices[1]) {
                        assert!(x.abs_diff(y) <= 3);
                    }
                }
            }
        }
    }
}

#[test]
fn short_calls_offer_one_playable_chord_per_beat() {
    let mut p = Project::blank("Pickup");
    for (length, slots) in [(0.25, 1), (1., 1), (2.5, 2), (4., 4)] {
        p.tracks[0].clips[0].length = length;
        let bank = palette(&p, Some(2), None).unwrap();
        assert_eq!(bank.suggested.len(), slots);
        let [hold, pulse, ripple] = bank
            .feels
            .map(|feel| bank.notes(&bank.suggested, feel).unwrap());
        assert_ne!(hold, pulse);
        assert_ne!(hold, ripple);
        assert_ne!(pulse, ripple);
    }
}

#[test]
fn performances_fit_the_part_even_at_full_swing() {
    let mut p = Project::blank("Swing");
    p.swing = 1.;
    let presets = library::presets();
    for length in [0.25, 0.5, 0.75, 1., 1.25, 2.25, 3.125, 4., 7.35, 16., 32.] {
        let clip = &mut p.tracks[0].clips[0];
        clip.start = 0.25;
        clip.length = length;
        let bank = palette(&p, Some(2), Some("Gb")).unwrap();
        for count in 1..=8 {
            let degrees = &[1, 5, 6, 4, 3, 2, 4, 7][..count];
            for feel in bank.feels {
                let idea = plan(&p, 50, Some(2), Some("Gb"), degrees, feel);
                if count as f64 * 0.25 > length {
                    assert!(idea.is_err());
                    continue;
                }
                let idea = idea.unwrap();
                let project = p.apply(&idea.edits, 50, &presets).unwrap().project;
                let c = &project.track(50).unwrap().clips[0];
                assert_eq!((c.start, c.length), (0.25, length));
                let expected = bank.notes(degrees, feel).unwrap();
                assert_eq!(expected.len(), c.notes.len());
                for (n, target) in c.notes.iter().zip(expected) {
                    assert_eq!(
                        (n.pitch, n.velocity, n.start, n.length),
                        (target.pitch, target.velocity, target.start, target.length)
                    );
                    assert!(n.start + 0.15 < c.length);
                    assert!(n.length > 0. && (0.3..0.9).contains(&n.velocity));
                }
            }
        }
    }
}

#[test]
fn take_preserves_source_and_history_in_every_factory_song() {
    let presets = library::presets();
    for mut project in library::songs() {
        let id = project.tracks[0].clips[0].id;
        project.tracks[0].solo = true;
        let mut session = Session::new(project).unwrap();
        let before = session.original().clone();
        let rev = session.revision();
        let bank = palette(&before, Some(id), None).unwrap();
        let proposal = plan(
            &before,
            session.next_id(),
            Some(id),
            None,
            &bank.suggested,
            Feel::Ripple,
        )
        .unwrap();
        assert_eq!(rev, session.revision());
        let preview = session.stage(&proposal.edits, &presets).unwrap();
        assert_eq!(before, *session.project());
        assert!(!session.dirty() && session.variation().is_none());
        session
            .propose(&proposal.label, Author::Agent, proposal.edits, &presets)
            .unwrap();
        let b = session.project().clone();
        assert_eq!(b, preview.project);
        assert_eq!(&b.tracks[..before.tracks.len()], &before.tracks);
        assert!(b.tracks.last().unwrap().solo);
        session.compare(Side::A).unwrap();
        assert_eq!(session.project(), &before);
        session.keep().unwrap();
        let saved: Project =
            serde_json::from_slice(&serde_json::to_vec(session.project()).unwrap()).unwrap();
        assert_eq!(&saved, b.as_ref());
        session.undo().unwrap();
        assert_eq!(session.project(), &before);
        session.redo().unwrap();
        assert_eq!(session.project(), &b);
    }
}

#[test]
fn refuses_invalid_requests_without_overwriting_custom_parts() {
    let mut p = Project::blank("Custom");
    for key in ["", "H", "B#b", "A#maj7", "F diminished", "🌏"] {
        assert!(palette(&p, None, Some(key)).is_err());
    }
    for bad in [&[][..], &[0], &[8], &[255], &[1; 9]] {
        assert!(plan(&p, 3, Some(2), None, bad, Feel::Hold).is_err());
    }
    assert!(palette(&p, Some(100), None).is_err());
    assert!(plan(&p, MAX_ID, None, None, &[1], Feel::Hold).is_err());
    p.tracks.resize(384, Track::default());
    p.number_objects();
    let idea = plan(&p, 1, None, None, &[1], Feel::Hold).unwrap();
    assert_eq!(
        p.apply(&idea.edits, p.next_id(), &library::presets())
            .unwrap()
            .project
            .tracks
            .len(),
        385
    );
    let clip = p.tracks[0].clips[0].clone();
    p.tracks[0].clips.resize(MAX_CLIPS, clip);
    p.number_objects();
    assert!(plan(&p, 1, None, None, &[1], Feel::Hold).is_err());
}

#[test]
fn the_longest_accidental_label_can_be_kept() {
    let mut s = Session::new(Project::blank("Study")).unwrap();
    let take = plan(
        s.project(),
        s.next_id(),
        None,
        Some("D"),
        &[7; 8],
        Feel::Ripple,
    )
    .unwrap();
    s.propose(&take.label, Author::You, take.edits, &library::presets())
        .unwrap();
    s.keep().unwrap();
    assert_eq!(s.project().tracks[1].clips[0].name, ["C#dim"; 8].join(" "));
}
