//! These start the real Blood engine: build `cadence-notation`, then
//! `CADENCE_NOTATION=/abs/cadence-notation cargo test -p cadence score:: -- --ignored`.
use super::*;
use cadence_core::{Edit, NoteInput, Side, library};
use std::fs;
use tempfile::TempDir;

const SONG: &str = r#"# Written by hand
song "Afternoon" 16 108
meter 0 4/4
tempo 8 120 ramp

pattern hook C4+E4+G4:2 . A4

track 1 "Piano" "Felt Piano" gain=0.8   # warm
# the answer lives here
clip 2 "Answer" 0 16
  play 0 hook x4
  line 0 C2:4 G2:4 A2:4 F2:4
  change 11 A4 B4    # just the third answer

end
"#;

fn tick(link: &mut Link, session: &mut Session, busy: bool) -> Option<String> {
    std::thread::sleep(std::time::Duration::from_millis(8));
    link.poll(session, busy)
}

struct Desk {
    _dir: TempDir,
    path: PathBuf,
    link: Link,
    session: Session,
}

impl Desk {
    fn new(text: &str) -> Self {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("Afternoon.score");
        fs::write(&path, text).unwrap();
        let (link, song) = Link::open(&path).unwrap();
        let mut session = Session::new(notation::blank()).unwrap();
        session.open_document("Open", Author::You, song).unwrap();
        Self {
            _dir: dir,
            path,
            link,
            session,
        }
    }

    fn poll(&mut self) -> Vec<String> {
        (0..6)
            .filter_map(|_| tick(&mut self.link, &mut self.session, false))
            .collect()
    }

    fn text(&self) -> String {
        fs::read_to_string(&self.path).unwrap()
    }

    fn save(&self, text: &str) {
        fs::write(&self.path, text).unwrap();
    }

    fn swap(&self, from: &str, to: &str) {
        let text = self.text();
        assert!(text.contains(from), "{text}");
        self.save(&text.replacen(from, to, 1));
    }

    fn edit(&mut self, edit: Edit) {
        let song = self
            .session
            .stage(&[edit], &library::presets())
            .unwrap()
            .project;
        assert!(self.session.commit("Hand edit", Author::You, song).unwrap());
    }

    fn note(&self, beat: f64, pitch: u8) -> cadence_core::Note {
        let c = &self.session.project().tracks[0].clips[0];
        *c.notes
            .iter()
            .find(|n| n.start == beat && n.pitch == pitch)
            .unwrap_or_else(|| panic!("no {pitch} at {beat}: {:?}", c.notes))
    }

    fn shift(&mut self, note: u64, pitch: Option<u8>, velocity: Option<f32>) {
        self.edit(Edit::Note {
            clip: 2,
            note,
            start: None,
            length: None,
            pitch,
            velocity,
        });
    }

    /// Text, reopened from disk, is exactly the song that's open.
    fn agrees(&self) {
        let (_, song) = Link::open(&self.path).unwrap();
        assert!(
            notation::same(&song, self.session.original()),
            "{}",
            self.text()
        );
    }
}

#[test]
#[ignore = "needs CADENCE_NOTATION"]
fn a_sketch_is_private_until_keep_and_undo_returns_the_linked_music() {
    let mut d = Desk::new(SONG);
    let a = d.session.original().clone();
    for cells in ["", "C4:0", "C4\nend", "C4~3", "play 0 hook", "C4:9"] {
        assert!(sketch(&a, d.session.next_id(), 8., cells, 1).is_err());
    }
    for keep in [false, true] {
        let idea = sketch(&a, d.session.next_id(), 8., "E4:1/2 G4:1/2 D5 B4 G4", 2).unwrap();
        d.session
            .propose(&idea.label, Author::Agent, idea.edits, &library::presets())
            .unwrap();
        d.poll();
        assert_eq!(d.text(), SONG);
        if keep {
            d.session.keep().unwrap();
            d.poll();
            assert!(d.text().contains("Sketch"));
            d.agrees();
            d.session.undo().unwrap();
        } else {
            d.session.discard().unwrap();
        }
        d.poll();
        assert_eq!(d.text(), SONG);
        assert_eq!(d.session.original(), &a);
    }
}

#[test]
#[ignore = "needs CADENCE_NOTATION"]
fn a_text_file_is_a_whole_song() {
    let mut d = Desk::new(SONG);
    let song = d.session.project();
    assert_eq!(
        (song.name.as_str(), song.note_count(), song.length),
        ("Afternoon", 20, 16.)
    );
    assert_eq!(
        song.tracks[0].patch,
        library::presets()
            .into_iter()
            .find(|p| p.0 == "Felt Piano")
            .unwrap()
            .1
    );
    assert!(!studio_file::path(&d.path).exists());
    let stamp = Stamp::read(&d.path);
    for _ in 0..10 {
        assert_eq!(d.poll(), [""; 0]);
    }
    assert_eq!(Stamp::read(&d.path), stamp);
    assert_eq!(d.text(), SONG);
}

#[test]
#[ignore = "needs CADENCE_NOTATION"]
fn the_example_does_what_its_comments_say() {
    let mut d = Desk::new(include_str!("Example.score"));
    assert!(!studio_file::path(&d.path).exists());
    assert_eq!(d.link.status(), "Live with Afternoon.score");
    let of = |d: &Desk, pitch: u8| {
        let notes = &d.session.project().tracks[0].clips[0].notes;
        (
            notes.len(),
            notes.iter().filter(|n| n.pitch == pitch).count(),
        )
    };
    assert_eq!((of(&d, 71), of(&d, 74)), ((40, 8), (40, 7)));
    d.swap("D5 B4 G4", "D5 A4 G4");
    d.poll();
    assert_eq!(of(&d, 69), (40, 8));
    d.swap("change 21 D5 E5", "change 21 D5 C5");
    d.poll();
    d.note(21., 72);
    d.swap("  change", "  # change");
    d.poll();
    assert_eq!(of(&d, 74), (40, 8));
    let before = d.text();
    d.shift(d.note(9., 74).id, None, Some(1.));
    d.poll();
    assert!(d.text().contains("change 9 D5 D5!1"));
    d.session.undo().unwrap();
    d.poll();
    assert_eq!(d.text(), before);
    d.agrees();
}

#[test]
#[ignore = "needs CADENCE_NOTATION"]
fn a_file_edit_is_one_undoable_change_that_keeps_note_identity() {
    let mut d = Desk::new(SONG);
    let (kept, answer) = (d.note(4., 60).id, d.note(7., 69).id);
    d.swap(
        "change 11 A4 B4    # just the third answer",
        "change 7 A4 C5   # second\n  change 11 A4 B4    # just the third answer",
    );
    assert_eq!(d.poll(), ["Afternoon.score updated the song"]);
    assert_eq!(d.note(4., 60).id, kept);
    assert_eq!(d.note(7., 72).id, answer);
    let edited = d.text();
    assert!(!d.session.dirty());
    assert_eq!(d.session.undoable().unwrap().label, "Live score");
    d.session.undo().unwrap();
    d.poll();
    assert_eq!(d.text(), SONG);
    d.session.redo().unwrap();
    d.poll();
    assert_eq!(d.text(), edited);
    assert_eq!(d.poll(), [""; 0]);
}

#[test]
#[ignore = "needs CADENCE_NOTATION"]
fn a_hand_edit_writes_one_line_and_keeps_the_rest() {
    let mut d = Desk::new(SONG);
    d.shift(d.note(3., 69).id, Some(67), None);
    assert_eq!(d.poll(), ["Saved to Afternoon.score"]);
    let once = SONG.replace("third answer\n", "third answer\n  change 3 A4 G4\n");
    assert_eq!(d.text(), once);
    d.shift(d.note(3., 67).id, Some(65), Some(0.5));
    d.poll();
    assert_eq!(d.text(), once.replace("A4 G4", "A4 F4!0.5"));
    d.edit(Edit::Track {
        track: 1,
        name: None,
        color: None,
        muted: Some(true),
        solo: None,
        gain: Some(0.65),
        pan: None,
        reverb: None,
        delay: None,
    });
    d.poll();
    assert!(
        d.text()
            .contains("gain=0.65 mute   # warm\n# the answer lives here")
    );
    d.agrees();
}

#[test]
#[ignore = "needs CADENCE_NOTATION"]
fn both_sides_can_change_one_clip() {
    let mut d = Desk::new(SONG);
    d.shift(d.note(3., 69).id, None, Some(0.4));
    d.swap("G2:4", "E2:4");
    d.swap("song \"Afternoon\" 16 108", "song \"Afternoon\" 16 96");
    let notes = d.poll();
    assert_eq!(
        notes,
        [
            "Afternoon.score updated the song",
            "Saved to Afternoon.score"
        ]
    );
    assert_eq!(d.note(4., 40).velocity, 0.8);
    assert_eq!(d.note(3., 69).velocity, 0.4);
    assert_eq!(d.session.project().bpm, 96.);
    assert!(
        d.text().contains("change 3 A4 A4!0.4")
            && d.text().contains("E2:4")
            && d.text().contains("# warm")
    );
    d.agrees();
}

#[test]
#[ignore = "needs CADENCE_NOTATION"]
fn a_real_conflict_waits_and_heals() {
    for way in 0..3 {
        let mut d = Desk::new(SONG);
        d.shift(d.note(11., 71).id, Some(74), None);
        d.swap("A4 B4", "A4 C5");
        d.swap("108", "99");
        let theirs = d.text();
        let notes = d.poll();
        assert!(
            notes.len() == 1
                && notes[0].contains("B4 at beat 11 in “Answer” has two new values for pitch: D5 in Cadence, C5 in the file (3.4.1 in the song)"),
            "{notes:?}"
        );
        assert!(d.link.trouble() && d.link.conflict());
        assert_eq!(d.text(), theirs);
        assert_eq!(d.session.project().bpm, 108.);
        assert_eq!(d.note(11., 74).pitch, 74);
        match way {
            0 => {
                d.session.undo().unwrap();
                d.poll();
                assert_eq!(d.note(11., 72).pitch, 72);
                assert_eq!(d.text(), theirs);
            }
            1 => {
                d.link.resolve(&mut d.session, Prefer::File).unwrap();
                assert_eq!(d.note(11., 72).pitch, 72);
                assert_eq!(d.text(), theirs);
                d.session.undo().unwrap();
                assert_eq!(d.note(11., 74).pitch, 74);
                d.session.redo().unwrap();
            }
            _ => {
                d.link.resolve(&mut d.session, Prefer::Cadence).unwrap();
                assert_eq!(d.note(11., 74).pitch, 74);
                assert_eq!(d.text(), theirs.replace("A4 C5", "A4 D5"));
                assert_eq!(
                    fs::read_to_string(d.path.with_file_name("Afternoon (file 1).score")).unwrap(),
                    theirs
                );
            }
        }
        assert_eq!(d.session.project().bpm, 99., "way {way}");
        d.poll();
        assert!(!d.link.trouble());
        d.agrees();
    }
}

#[test]
#[ignore = "needs CADENCE_NOTATION"]
fn half_saves_and_mistakes_keep_the_last_good_song() {
    let mut d = Desk::new(SONG);
    let good = d.session.project().clone();
    for (text, why) in [
        (&SONG[..SONG.len() - 40], "line 13: change BEAT OLD NEW"),
        (&SONG[..SONG.len() - 5], "finish with end"),
        ("", "finish with end"),
        (
            &SONG.replace("A4 B4", "D4 B4"),
            "line 13: no D4 at 11: there is A4",
        ),
        (
            &SONG.replace("Felt Piano", "Felt Pino"),
            "line 8: no sound “Felt Pino”. Try “Felt Piano”",
        ),
        (&SONG.replace("gain=0.8", "gain=9"), "must be"),
        (
            &SONG.replace("\"Felt Piano\"", "studio"),
            "no studio sound is saved",
        ),
    ] {
        d.save(text);
        let notes = d.poll();
        if text.contains("studio") {
            // Already in the song, so asking to keep it is fine.
            assert!(!d.link.trouble());
            continue;
        }
        assert!(
            notes.len() == 1 && notes[0].contains(why),
            "{why}: {notes:?}"
        );
        assert!(d.link.trouble() && !d.link.conflict());
        assert!(Arc::ptr_eq(&good, d.session.project()));
        d.save(SONG);
        d.poll();
        assert!(!d.link.trouble());
    }
    d.save(&SONG[..60]);
    d.poll();
    d.shift(d.note(3., 69).id, Some(67), None);
    d.poll();
    assert_eq!(d.text(), SONG[..60], "never writes over text it can't read");
    d.save(SONG);
    d.poll();
    assert!(d.text().contains("change 3 A4 G4"));
}

#[test]
#[ignore = "needs CADENCE_NOTATION"]
fn a_played_nudge_survives_rewriting_the_phrase() {
    let mut d = Desk::new(SONG);
    let nudged = d.note(11., 71).id;
    d.edit(Edit::Note {
        clip: 2,
        note: nudged,
        start: Some(11.08),
        length: None,
        pitch: None,
        velocity: Some(0.95),
    });
    d.poll();
    assert!(d.text().contains("change 11 A4 B4!0.95 at 11.08    # just"));
    let good = d.session.project().clone();
    // The phrase's last note changes everywhere, so the exception names a note that's gone.
    d.swap(":2 . A4", ":2 . F4");
    let notes = d.poll();
    assert!(notes[0].contains("line 13: no A4 at 11: there is F4"));
    assert!(Arc::ptr_eq(&good, d.session.project()));
    d.swap("change 11 A4", "change 11 F4");
    d.poll();
    assert!(!d.link.trouble());
    for beat in [3., 7., 15.] {
        d.note(beat, 65);
    }
    let kept = d.note(11.08, 71);
    assert_eq!((kept.id, kept.velocity), (nudged, 0.95));
    // A note added before it in the phrase leaves it alone.
    d.swap(":2 . F4", ":2 E4 F4");
    d.poll();
    d.note(10., 64);
    assert_eq!(d.note(11.08, 71), kept);
    d.agrees();
}

#[test]
#[ignore = "needs CADENCE_NOTATION"]
fn saving_an_older_copy_keeps_newer_hand_edits() {
    let mut d = Desk::new(SONG);
    let old = d.text();
    d.shift(d.note(3., 69).id, None, Some(0.4));
    d.poll();
    d.shift(d.note(7., 69).id, Some(67), None);
    d.poll();
    let both = d.text();
    let agent = old.replace("    # just", "    # changed\n  change 15 A4 D5 # just");
    d.save(&agent);
    let notes = d.poll();
    assert!(
        notes.last().unwrap().contains("Your edits since then"),
        "{notes:?}"
    );
    assert_eq!(d.note(3., 69).velocity, 0.4);
    d.note(7., 67);
    d.note(15., 74);
    assert!(d.text().contains("# changed") && d.text().contains("change 15 A4 D5"));
    assert!(!d.link.trouble() && !d.session.dirty());
    d.agrees();
    // The same old copy again, with one more change, still can't drop them.
    d.save(&agent.replace("108", "109"));
    d.poll();
    assert_eq!(d.session.project().bpm, 109.);
    assert_eq!(d.note(3., 69).velocity, 0.4);
    d.note(7., 67);
    d.agrees();
    // Taken out of the current text, they go.
    let line = "  change 7 A4 G4\n";
    assert!(d.text().contains(line));
    d.swap(line, "");
    d.poll();
    d.note(7., 69);
    assert_eq!(d.note(3., 69).velocity, 0.4);
    d.agrees();

    // Going back to exactly the older text is a choice, not an accident.
    let mut d = Desk::new(SONG);
    d.shift(d.note(3., 69).id, None, Some(0.4));
    d.poll();
    d.save(SONG);
    d.poll();
    assert_eq!((d.note(3., 69).velocity, d.text().as_str()), (0.8, SONG));
    // So is changing one edit while keeping another.
    d.save(&both);
    d.poll();
    d.shift(d.note(0., 64).id, None, Some(0.3));
    d.shift(d.note(4., 64).id, None, Some(0.3));
    d.poll();
    d.swap("change 0 E4 E4!0.3", "change 0 E4 G4!0.3");
    d.poll();
    d.note(0., 67);
    assert_eq!(d.note(4., 64).velocity, 0.3);
    d.agrees();
}

#[test]
#[ignore = "needs CADENCE_NOTATION"]
fn an_older_copy_that_rewrites_the_same_note_asks() {
    for prefer in [Prefer::Cadence, Prefer::File] {
        let mut d = Desk::new(SONG);
        d.shift(d.note(3., 69).id, None, Some(0.4));
        d.poll();
        d.save(&SONG.replace("    # just", "\n  change 3 A4 A4!0.6 # just"));
        let notes = d.poll();
        assert!(
            notes[0].contains("A4 at beat 3 in “Answer” has two new values for velocity: 0.4 in Cadence, 0.6 in the file (1.4.1 in the song)"),
            "{notes:?}"
        );
        assert!(d.link.conflict());
        assert_eq!(d.note(3., 69).velocity, 0.4);
        d.link.resolve(&mut d.session, prefer).unwrap();
        d.poll();
        let want = if prefer == Prefer::Cadence { 0.4 } else { 0.6 };
        assert_eq!(d.note(3., 69).velocity, want);
        assert!(!d.link.trouble());
        d.agrees();
    }
}

#[test]
#[ignore = "needs CADENCE_NOTATION"]
fn matching_the_song_first_shows_a_rewrite_is_meant() {
    let mut d = Desk::new(SONG);
    d.shift(d.note(3., 69).id, None, Some(0.4));
    d.poll();
    let current = d.text();
    d.swap("change 3 A4 A4!0.4", "change 3 A4 A4!0.6");
    d.poll();
    assert!(d.link.conflict());
    d.save(&current);
    d.poll();
    assert!(!d.link.trouble());
    d.swap("change 3 A4 A4!0.4", "change 3 A4 A4!0.6");
    d.poll();
    assert!(!d.link.trouble(), "{}", d.link.status());
    assert_eq!(d.note(3., 69).velocity, 0.6);
    // A newer hand edit starts over.
    d.shift(d.note(3., 69).id, None, Some(0.3));
    d.poll();
    d.swap("change 3 A4 A4!0.3", "change 3 A4 A4!0.7");
    d.poll();
    assert!(d.link.conflict());
    assert_eq!(d.note(3., 69).velocity, 0.3);
}

#[test]
#[ignore = "needs CADENCE_NOTATION"]
fn a_file_can_revise_its_own_pitch_without_losing_a_hand_velocity() {
    let mut d = Desk::new(SONG);
    d.swap("A4 B4", "A4 C5");
    d.poll();
    let old = d.text();
    d.shift(d.note(11., 72).id, None, Some(0.4));
    d.poll();
    d.save(&old.replace("A4 C5", "A4 D5"));
    d.poll();
    assert!(!d.link.trouble(), "{}", d.link.status());
    assert_eq!(d.note(11., 74).velocity, 0.4);
    d.agrees();
}

#[test]
#[ignore = "needs CADENCE_NOTATION"]
fn an_edit_that_shows_the_newest_hand_edit_is_taken_at_its_word() {
    let mut d = Desk::new(SONG);
    d.edit(Edit::Note {
        clip: 2,
        note: d.note(3., 69).id,
        start: Some(3.05),
        length: None,
        pitch: None,
        velocity: Some(0.4),
    });
    d.poll();
    d.swap("change 3 A4 A4!0.4 at 3.05", "change 3 A4 A4!0.6 at 3.05");
    d.poll();
    assert!(!d.link.trouble());
    assert_eq!(d.note(3.05, 69).velocity, 0.6);
}

#[test]
#[ignore = "needs CADENCE_NOTATION"]
fn going_back_past_several_hand_edits_asks() {
    for prefer in [Prefer::Cadence, Prefer::File] {
        let mut d = Desk::new(SONG);
        for beat in [3., 7., 15.] {
            d.shift(d.note(beat, 69).id, None, Some(0.4));
            d.poll();
        }
        let mine = d.text();
        d.save(SONG);
        let notes = d.poll();
        assert!(
            notes[0].contains("went back to an older version, without your last 3 edits"),
            "{notes:?}"
        );
        assert!(d.link.conflict());
        assert_eq!(d.note(7., 69).velocity, 0.4);
        d.link.resolve(&mut d.session, prefer).unwrap();
        d.poll();
        let want = if prefer == Prefer::Cadence {
            &mine
        } else {
            SONG
        };
        assert_eq!(d.text(), want);
        d.agrees();
    }
}

#[test]
#[ignore = "needs CADENCE_NOTATION"]
fn resolving_a_conflict_sets_the_reopen_point_without_losing_undo_or_later_edits() {
    for prefer in [Prefer::File, Prefer::Cadence] {
        let mut d = Desk::new(SONG);
        let memory = Some(d._dir.path().join("memory"));
        d.link.memory = memory.clone();
        d.edit(Edit::Tempo { bpm: 103. });
        d.poll();
        let mine = d.text();
        let theirs = mine.replace(" 103\n", " 104\n");
        d.save(&theirs);
        d.poll();
        assert!(d.link.conflict());
        d.link.resolve(&mut d.session, prefer).unwrap();
        let (link, song) = Link::open_with(&d.path, memory.clone()).unwrap();
        let expected = if prefer == Prefer::File { 104. } else { 103. };
        assert_eq!(song.bpm, expected);
        assert!(!link.trouble());
        if prefer == Prefer::File {
            assert_eq!(d.text(), theirs);
            let mut file = Session::new(song).unwrap();
            let mut reopened = link;
            d.swap(" 104\n", " 105\n");
            for _ in 0..6 {
                tick(&mut reopened, &mut file, false);
            }
            assert!(!reopened.trouble(), "{}", reopened.status());
            assert_eq!(file.original().bpm, 105.);
            d.save(&theirs);
            d.session.undo().unwrap();
            d.poll();
            assert_eq!(d.text(), mine);
            d.session.redo().unwrap();
            d.poll();
            assert_eq!(d.text(), theirs);
        } else {
            let kept = d.path.with_file_name("Afternoon (file 1).score");
            assert_eq!(fs::read_to_string(kept).unwrap(), theirs);
            assert_eq!(d.text(), mine);
        }
        let (link, song) = Link::open_with(&d.path, memory).unwrap();
        d.link = link;
        d.session = Session::new(song).unwrap();
        d.swap("gain=0.8", "gain=0.6");
        d.poll();
        assert!(!d.link.trouble(), "{}", d.link.status());
        assert_eq!(d.session.original().tracks[0].gain, 0.6);
        assert_eq!(d.session.original().bpm, expected);
    }
}

#[test]
#[ignore = "needs CADENCE_NOTATION"]
fn an_older_copy_saved_while_closed_is_noticed_on_opening() {
    let dir = TempDir::new().unwrap();
    let (path, home) = (dir.path().join("Afternoon.score"), dir.path().join("home"));
    let reopen = || {
        let (link, song) = Link::open_with(&path, Some(home.clone())).unwrap();
        let mut session = Session::new(notation::blank()).unwrap();
        session.open_document("Open", Author::You, song).unwrap();
        (link, session)
    };
    let settle = |link: &mut Link, session: &mut Session| {
        for _ in 0..12 {
            tick(link, session, false);
        }
    };
    let nudge = |link: &mut Link, session: &mut Session| {
        let id = session.project().tracks[0].clips[0].notes[4].id;
        let edit = Edit::Note {
            clip: 2,
            note: id,
            start: None,
            length: None,
            pitch: None,
            velocity: Some(0.4),
        };
        let change = session.stage(&[edit], &[]).unwrap();
        session
            .commit("Nudge", Author::You, change.project)
            .unwrap();
        settle(link, session);
    };
    let soft = |session: &Session| {
        session.project().tracks[0].clips[0]
            .notes
            .iter()
            .any(|n| n.velocity == 0.4)
    };
    let start = || {
        let _ = fs::remove_dir_all(&home);
        fs::write(&path, SONG).unwrap();
        let (mut link, mut session) = reopen();
        settle(&mut link, &mut session);
        nudge(&mut link, &mut session);
        assert!(soft(&session));
    };

    // Something new in an older copy: both are kept.
    start();
    let nudged = fs::read_to_string(&path).unwrap();
    let (mut link, mut session) = reopen();
    fs::write(&path, SONG.replace("108", "99")).unwrap();
    settle(&mut link, &mut session);
    assert!(soft(&session) && session.project().bpm == 99.);

    start();
    fs::write(&path, SONG.replace("108", "99")).unwrap();
    for _ in 0..2 {
        let (mut link, mut session) = reopen();
        link.catch_up(&mut session).unwrap();
        assert!(soft(&session) && session.project().bpm == 99.);
    }
    let (mut link, mut session) = reopen();
    settle(&mut link, &mut session);
    assert!(!link.trouble(), "{}", link.status());
    assert!(soft(&session) && session.project().bpm == 99.);
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        nudged.replace("108", "99")
    );

    // The same note: someone has to choose, and until then the nudge plays.
    start();
    fs::write(
        &path,
        SONG.replace("    # just", "\n  change 3 A4 A4!0.6 # just"),
    )
    .unwrap();
    let (mut link, mut session) = reopen();
    settle(&mut link, &mut session);
    assert!(link.conflict() && soft(&session), "{}", link.status());

    // An edit of the newest text opens as it is, with no memory of trouble.
    start();
    fs::write(&path, nudged.replace("108", "99")).unwrap();
    let (link, session) = reopen();
    assert_eq!(link.status(), "Live with Afternoon.score");
    assert!(soft(&session) && session.project().bpm == 99.);

    // Another song under the same name is just another song.
    start();
    fs::write(&path, SONG.replace("Afternoon", "Morning")).unwrap();
    let (link, session) = reopen();
    assert_eq!(link.status(), "Live with Afternoon.score");
    assert!(!soft(&session));
}

#[test]
#[ignore = "needs CADENCE_NOTATION"]
fn a_change_never_slides_to_another_note_unseen() {
    let song = SONG
        .replace(":2 . A4", " A4 A4 F4")
        .replace("change 11 A4 B4", "change 6 A4 A4!0.95");
    let mut d = Desk::new(&song);
    let home = d.path.with_file_name("memory");
    d.link.memory = Some(home.clone());
    d.poll();
    d.swap("play 0 hook x4", "play 1 hook x3");
    let (mut link, old) = Link::open_with(&d.path, Some(home)).unwrap();
    let mut session = Session::new(old).unwrap();
    assert!(link.catch_up(&mut session).is_err() && link.conflict);

    for prefer in [Prefer::Cadence, Prefer::File] {
        let mut d = Desk::new(&song);
        let accent = |d: &Desk| {
            let notes = &d.session.project().tracks[0].clips[0].notes;
            notes.iter().find(|n| n.velocity == 0.95).unwrap().start
        };
        let beat = accent(&d);
        d.swap("play 0 hook x4", "play 1 hook x3");
        let notes = d.poll();
        assert!(
            notes[0].contains("line 13: change 6 A4 may now alter a different A4. The one it was written for may be at 7"),
            "{notes:?}"
        );
        assert!(d.link.conflict() && accent(&d) == beat);
        if prefer == Prefer::Cadence {
            d.swap("change 6 A4", "change 7 A4");
            d.poll();
            assert_eq!(accent(&d), 7.);
        } else {
            d.link.resolve(&mut d.session, prefer).unwrap();
            assert_eq!(accent(&d), 6.);
        }
        assert!(!d.link.trouble());
        d.agrees();
    }
}

#[test]
#[ignore = "needs CADENCE_NOTATION"]
fn a_pattern_nothing_plays_is_named() {
    let mut d = Desk::new(SONG);
    let notes = d.session.project().tracks[0].clips[0].notes.clone();
    d.edit(Edit::Humanize {
        clip: 2,
        notes: Some(notes.iter().map(|n| n.id).collect()),
        timing: 0.03,
        velocity: 0.1,
        seed: Some(7),
    });
    let said = d.poll();
    let why = "nothing plays pattern 'hook', so editing it changes no music";
    assert!(said[0].contains(why), "{said:?}\n{}", d.text());
    d.swap("G4:2 . A4", "G4:2 . B4");
    let said = d.poll();
    assert!(
        said[0].contains("same music") && said[0].contains(why),
        "{said:?}"
    );
}

/// A song with wheel moves, which text can't say, on a stock sound.
fn wheels(dir: &Path) -> PathBuf {
    let path = dir.join("Tide.score");
    fs::write(&path, SONG).unwrap();
    let (_, mut song) = Link::open(&path).unwrap();
    fs::remove_file(&path).unwrap();
    song.tracks[0].clips[0].performance = (0..9)
        .map(|n| cadence_core::PerformancePoint {
            beat: f64::from(n),
            state: cadence_core::Expression {
                bend: 100 * n as i16,
                ..Default::default()
            },
        })
        .collect();
    let mut link = Link::export(&path, &Arc::new(song)).unwrap();
    assert!(link.mark.is_some());
    link.keep_memory();
    path
}

#[test]
#[ignore = "needs CADENCE_NOTATION"]
fn a_score_never_opens_without_the_studio_file_it_names() {
    let dir = TempDir::new().unwrap();
    let path = wheels(dir.path());
    let studio = studio_file::path(&path);
    let text = fs::read_to_string(&path).unwrap();
    let (line, _) = text
        .lines()
        .enumerate()
        .find(|(_, l)| l.starts_with("studio "))
        .unwrap();
    let why = |path: &Path| format!("{:#}", Link::open(path).map(|_| ()).unwrap_err());
    let points = |path: &Path| {
        Link::open(path).unwrap().1.tracks[0].clips[0]
            .performance
            .len()
    };
    assert_eq!(points(&path), 9);

    let away = dir.path().join("away");
    fs::rename(&studio, &away).unwrap();
    let said = why(&path);
    assert!(
        said.contains(&format!("line {}: Tide.score.cadence is missing", line + 1)),
        "{said}"
    );
    // Another song in its place, one that has all the same IDs.
    let mut other = storage::load(&away).unwrap();
    other.name = "Another".into();
    storage::save(&other, &studio, false).unwrap();
    assert!(why(&path).contains("isn't the studio file this score was saved with"));
    // Taking the line out is how someone says it's fine, and it's never quiet.
    let bare: String = text
        .lines()
        .filter(|l| !l.starts_with("studio "))
        .map(|l| format!("{l}\n"))
        .collect();
    fs::write(&path, &bare).unwrap();
    let (link, _) = Link::open(&path).unwrap();
    assert!(
        link.status().contains("which this score doesn't name"),
        "{}",
        link.status()
    );
    fs::remove_file(&studio).unwrap();
    assert_eq!(points(&path), 0);
    // Opened, changed and saved in Cadence as a session of its own, it still belongs.
    fs::write(&path, &text).unwrap();
    let mut edited = storage::load(&away).unwrap();
    edited.tracks[0].clips[0].performance.pop();
    storage::save(&edited, &studio, false).unwrap();
    assert_eq!(points(&path), 8);
    // The pair can be renamed or copied together.
    let copy = dir.path().join("Copy.score");
    fs::copy(&path, &copy).unwrap();
    fs::copy(&studio, studio_file::path(&copy)).unwrap();
    assert_eq!(points(&copy), 8);
}

#[test]
#[ignore = "needs CADENCE_NOTATION"]
fn losing_the_studio_file_while_open_costs_nothing() {
    let dir = TempDir::new().unwrap();
    let path = wheels(dir.path());
    let studio = studio_file::path(&path);
    let (link, song) = Link::open(&path).unwrap();
    let mut session = Session::new(notation::blank()).unwrap();
    session.open_document("Open", Author::You, song).unwrap();
    let mut d = Desk {
        _dir: dir,
        path,
        link,
        session,
    };
    let bends = |d: &Desk| d.session.project().tracks[0].clips[0].performance.len();
    d.poll();

    let good = storage::load(&studio).unwrap();
    fs::remove_file(&studio).unwrap();
    d.poll();
    d.poll();
    assert!(
        d.link.status().contains("so Cadence saved it again"),
        "{}",
        d.link.status()
    );
    assert_eq!(storage::load(&studio).unwrap(), good);
    assert_eq!(bends(&d), 9);

    let mut other = good.clone();
    other.name = "Another".into();
    other.tracks[0].clips[0].performance.clear();
    storage::save(&other, &studio, true).unwrap();
    let said = d.poll();
    assert!(said[0].contains("isn't the studio file"), "{said:?}");
    assert!(d.link.conflict() && bends(&d) == 9);
    d.link.resolve(&mut d.session, Prefer::Cadence).unwrap();
    d.poll();
    assert!(!d.link.trouble(), "{}", d.link.status());
    assert_eq!(bends(&d), 9);
    assert_eq!(storage::load(&studio).unwrap(), good);
    let kept = d.path.with_file_name("Tide (other studio 1).cadence");
    assert_eq!(storage::load(&kept).unwrap().name, "Another");

    // Rewriting the file without its studio line puts the line back.
    let text = d.text();
    let line = text.lines().find(|l| l.starts_with("studio ")).unwrap();
    d.save(&text.replace(&format!("{line}\n"), ""));
    d.poll();
    assert_eq!(d.text(), text);
    assert_eq!(bends(&d), 9);
}

#[test]
#[ignore = "needs CADENCE_NOTATION"]
fn a_new_id_never_drops_what_text_cant_say() {
    let dir = TempDir::new().unwrap();
    let path = wheels(dir.path());
    let text = fs::read_to_string(&path).unwrap();
    fs::write(&path, text.replace("clip 2 ", "clip 77 ")).unwrap();
    let said = format!("{:#}", Link::open(&path).map(|_| ()).unwrap_err());
    assert!(
        said.contains(
            "clip 2 “Answer” became 77, which would lose its 9 expression points. Give it back ID 2"
        ),
        "{said}"
    );
    let args = [
        "build".into(),
        path.to_str().unwrap().into(),
        dir.path().join("Out.cadence").to_str().unwrap().into(),
    ];
    assert!(run(&args).is_err() && !Path::new(&args[2]).exists());
    fs::write(
        &path,
        text.replace("clip 2 \"Answer\"", "clip 77 \"Reply\""),
    )
    .unwrap();
    let (link, _) = Link::open(&path).unwrap();
    assert!(
        link.status()
            .contains("leaves out clip 2 “Answer” and its 9 expression points"),
        "{}",
        link.status()
    );

    fs::write(&path, &text).unwrap();
    let (link, song) = Link::open(&path).unwrap();
    let mut session = Session::new(notation::blank()).unwrap();
    session.open_document("Open", Author::You, song).unwrap();
    let mut d = Desk {
        _dir: dir,
        path,
        link,
        session,
    };
    d.poll();
    d.swap("clip 2 ", "clip 77 ");
    assert!(d.poll()[0].contains("became 77"));
    assert!(d.link.conflict());
    assert_eq!(d.session.project().tracks[0].clips[0].id, 2);
    d.link.resolve(&mut d.session, Prefer::Cadence).unwrap();
    d.poll();
    assert_eq!(d.session.project().tracks[0].clips[0].performance.len(), 9);
    assert!(d.text().contains("clip 2 "));
    d.agrees();
}

/// Writes into the file itself, the way `echo >` and some editors do, the instant Cadence's own
/// save lands on it.
#[test]
#[ignore = "needs CADENCE_NOTATION"]
fn a_save_right_on_top_of_cadences_own_is_never_missed() {
    let rounds = std::env::var("CADENCE_RACES")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(60);
    let mut missed = 0;
    for round in 0..rounds {
        let mut d = Desk::new(SONG);
        let (path, before) = (d.path.clone(), d.text());
        d.shift(d.note(3., 69).id, None, Some(0.4));
        let writer = std::thread::spawn(move || {
            loop {
                let now = fs::read_to_string(&path).unwrap_or_default();
                if now != before && now.trim_end().ends_with("end") {
                    let theirs = now.replace(" 108", " 109");
                    fs::write(&path, &theirs).unwrap();
                    return;
                }
                std::hint::spin_loop();
            }
        });
        for _ in 0..40 {
            tick(&mut d.link, &mut d.session, false);
            if writer.is_finished() {
                break;
            }
        }
        writer.join().unwrap();
        d.poll();
        d.poll();
        if d.session.project().bpm != 109. && !d.link.trouble() {
            missed += 1;
            println!("round {round}: missed, {}", d.link.status());
        }
    }
    assert_eq!(missed, 0, "of {rounds}");
}

#[test]
#[ignore = "needs CADENCE_NOTATION and CADENCE_SESSIONS"]
fn a_new_tempo_in_the_file_keeps_recordings_whole() {
    let mut tried = 0;
    for (name, song) in songs() {
        let recordings = |p: &Project| -> Vec<(u64, f64)> {
            p.tracks
                .iter()
                .flat_map(|t| &t.clips)
                .filter(|c| c.audio.is_some())
                .map(|c| (c.id, p.seconds_between(c.start, c.start + c.length)))
                .collect()
        };
        let before = recordings(&song);
        if before.is_empty() {
            continue;
        }
        tried += 1;
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("Song.score");
        let mut session = Session::new(song).unwrap();
        let mut link = Link::export(&path, session.original()).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        let line = text.lines().find(|l| l.starts_with("song ")).unwrap();
        let head = line.rsplit_once(' ').unwrap().0;
        for bpm in [71, 133] {
            let now = fs::read_to_string(&path).unwrap();
            let line = now.lines().find(|l| l.starts_with("song ")).unwrap();
            fs::write(&path, now.replace(line, &format!("{head} {bpm}"))).unwrap();
            for _ in 0..10 {
                tick(&mut link, &mut session, false);
            }
            assert!(!link.trouble(), "{name}: {}", link.status());
            assert_eq!(session.project().bpm, bpm as f64);
            for (a, b) in before.iter().zip(recordings(session.project())) {
                assert!(a.0 == b.0 && (a.1 - b.1).abs() < 1e-3, "{name} {a:?} {b:?}");
            }
            let (_, back) = Link::open(&path).unwrap();
            assert!(notation::same(&back, session.original()), "{name} at {bpm}");
        }
        while session.undoable().is_some() {
            session.undo().unwrap();
        }
        for _ in 0..10 {
            tick(&mut link, &mut session, false);
        }
        assert_eq!(fs::read_to_string(&path).unwrap(), text, "{name}");
    }
    assert!(tried > 0 || std::env::var_os("CADENCE_SESSIONS").is_none());
}

#[test]
#[ignore = "needs CADENCE_NOTATION"]
fn sessions_become_scores_and_back_without_a_studio() {
    let dir = TempDir::new().unwrap();
    let at = |name: &str| dir.path().join(name).to_str().unwrap().to_owned();
    let song = library::opening_song();
    storage::save(&song, Path::new(&at("Song.cadence")), false).unwrap();
    let go = |args: [&str; 3]| run(&args.map(str::to_owned));
    let (from, score, back) = (at("Song.cadence"), at("Song.score"), at("Back.cadence"));
    go(["export", &from, &score]).unwrap();
    go(["build", &score, &back]).unwrap();
    run(&["check".into(), score.clone()]).unwrap();
    assert!(notation::same(
        &storage::load(Path::new(&back)).unwrap(),
        &song
    ));
    assert!(go(["export", &from, &score]).is_err());
    assert!(go(["build", &score, &from]).is_err());
}

#[test]
#[ignore = "needs CADENCE_NOTATION"]
fn takes_and_recording_hold_the_file() {
    let mut d = Desk::new(SONG);
    let note = d.note(3., 69).id;
    d.session
        .propose(
            "Idea",
            Author::Agent,
            vec![Edit::Note {
                clip: 2,
                note,
                start: None,
                length: None,
                pitch: Some(60),
                velocity: None,
            }],
            &[],
        )
        .unwrap();
    d.swap("108", "90");
    assert_eq!(
        d.poll(),
        ["Afternoon.score changed · waiting for keep or discard"]
    );
    d.session.compare(Side::B).unwrap();
    assert_eq!(d.poll(), [""; 0]);
    d.session.keep().unwrap();
    let notes: Vec<_> = (0..6)
        .filter_map(|_| tick(&mut d.link, &mut d.session, true))
        .collect();
    assert_eq!(notes, ["Afternoon.score changed · waiting for the take"]);
    d.poll();
    assert_eq!((d.session.project().bpm, d.note(3., 60).id), (90., note));
    assert!(d.text().contains("16 90") && d.text().contains("change 3 A4 C4"));
}

#[test]
#[ignore = "needs CADENCE_NOTATION"]
fn comments_and_rewording_are_not_edits() {
    let mut d = Desk::new(SONG);
    let song = d.session.project().clone();
    d.swap(
        "  play 0 hook x4",
        "  # twice, then twice more\n  play 0 hook x2\n  play 8 hook x2",
    );
    assert_eq!(d.poll(), ["Afternoon.score changed; same music"]);
    assert!(Arc::ptr_eq(&song, d.session.project()));
    d.shift(d.note(3., 69).id, Some(67), None);
    d.poll();
    assert!(
        d.text()
            .contains("# twice, then twice more\n  play 0 hook x2\n  play 8 hook x2")
    );
    d.agrees();
}

#[test]
#[ignore = "needs CADENCE_NOTATION"]
fn new_ids_in_the_file_dont_collide_with_new_notes() {
    let mut d = Desk::new(SONG);
    let note = NoteInput {
        id: 0,
        start: 1.,
        length: 1.,
        pitch: 50,
        velocity: 0.6,
    };
    let next = d.session.next_id();
    d.edit(Edit::AddNotes {
        clip: 2,
        notes: vec![note],
    });
    assert_eq!(d.note(1., 50).id, next);
    d.swap(
        "\nend",
        &format!("clip {next} \"Coda\" 12 4\n  line 0 C5\n\nend"),
    );
    d.poll();
    let song = d.session.project();
    assert_eq!(song.tracks[0].clips[1].id, next);
    assert_ne!(d.note(1., 50).id, next);
    assert!(d.text().contains("line 1 D3!0.6"));
    d.agrees();
}

#[test]
#[ignore = "needs CADENCE_NOTATION"]
fn custom_sounds_live_in_the_studio_file() {
    let mut d = Desk::new(SONG);
    let patch = |json: &str| serde_json::from_str::<cadence_core::PatchUpdate>(json).unwrap();
    d.edit(Edit::Patch {
        track: 1,
        patch: patch(r#"{"tone":0.3}"#),
    });
    d.poll();
    assert!(
        d.text()
            .contains("\"Felt Piano\" gain=0.8 tone=0.3   # warm")
            && !studio_file::path(&d.path).exists()
    );
    d.edit(Edit::Patch {
        track: 1,
        patch: patch(r#"{"wave_a":"sine","interval":7}"#),
    });
    d.poll();
    assert!(
        d.text().contains("\"Piano\" studio gain=0.8   # warm"),
        "{}",
        d.text()
    );
    assert!(studio_file::path(&d.path).exists());
    d.agrees();
    let with = d.text();
    let sound = d.session.project().tracks[0].patch.clone();
    let cut = with.find("track 1").unwrap();
    d.save(&format!(
        "{}track 9 \"Bass\" \"Cellar Sub\"\nend\n",
        &with[..cut]
    ));
    d.poll();
    assert_eq!(d.session.project().tracks.len(), 1);
    d.save(&with);
    d.poll();
    assert_eq!(
        d.session.project().tracks[0].patch,
        sound,
        "putting the track back brings its sound back"
    );
}

#[test]
#[ignore = "needs CADENCE_NOTATION"]
fn another_song_never_lands_in_this_file() {
    let mut d = Desk::new(SONG);
    d.poll();
    d.session
        .open_document("Open", Author::You, library::opening_song())
        .unwrap();
    assert_eq!(
        d.poll(),
        ["Afternoon.score is no longer linked: another song is open"]
    );
    assert!(d.link.detached());
    assert_eq!(d.text(), SONG);
    let mut d = Desk::new(SONG);
    d.poll();
    d.session.undo().unwrap();
    d.poll();
    assert!(d.link.detached());
    assert_eq!(d.text(), SONG);
}

#[test]
#[ignore = "needs CADENCE_NOTATION"]
fn a_missing_file_is_reported_and_never_recreated() {
    let mut d = Desk::new(SONG);
    fs::remove_file(&d.path).unwrap();
    assert_eq!(d.poll(), [""; 0]);
    let notes = d.poll();
    assert!(notes[0].contains("is gone"), "{notes:?}");
    d.shift(d.note(3., 69).id, Some(67), None);
    d.poll();
    assert!(!d.path.exists());
    d.save(SONG);
    d.poll();
    assert!(d.text().contains("change 3 A4 G4"));
}

#[test]
fn a_competing_save_is_never_overwritten() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("a.score");
    fs::write(&path, "theirs").unwrap();
    assert!(matches!(
        disk::replace(&path, "old", "ours").unwrap(),
        Swap::Competing
    ));
    assert_eq!(fs::read_to_string(&path).unwrap(), "theirs");
    let mut writer = fs::OpenOptions::new().write(true).open(&path).unwrap();
    let Swap::Done(stamp, mut displaced) = disk::replace(&path, "theirs", "ours").unwrap() else {
        panic!()
    };
    assert_eq!(Some(stamp), Stamp::read(&path));
    assert_eq!(displaced.late(), None);
    use std::io::Write;
    writer.write_all(b"a late save\nend\n").unwrap();
    assert_eq!(displaced.late().as_deref(), Some("a late save\nend\n"));
    assert_eq!(fs::read_to_string(&path).unwrap(), "ours");
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
}

#[test]
fn links_and_odd_paths_are_refused() {
    let dir = TempDir::new().unwrap();
    let real = dir.path().join("real.score");
    fs::write(&real, SONG).unwrap();
    let link = dir.path().join("link.score");
    std::os::unix::fs::symlink(&real, &link).unwrap();
    for path in [
        link.as_path(),
        Path::new("rel.score"),
        &dir.path().join("x.cadence"),
        &dir.path().join("../x.score"),
        dir.path(),
    ] {
        assert!(Link::open(path).is_err(), "{}", path.display());
    }
    let song = Arc::new(library::opening_song());
    let before = fs::read(&real).unwrap();
    assert!(format!("{:#}", Link::export(&real, &song).err().unwrap()).contains("already exists"));
    assert_eq!(fs::read(&real).unwrap(), before);
}

fn songs() -> Vec<(String, Project)> {
    let mut out = vec![("Opening".to_string(), library::opening_song())];
    if let Some(dir) = std::env::var_os("CADENCE_SESSIONS") {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_some_and(|e| e == "cadence") {
                out.push((short(&path), storage::load(&path).unwrap()));
            }
        }
        assert!(out.len() > 1);
    }
    out
}

#[test]
#[ignore = "needs CADENCE_NOTATION"]
fn real_songs_survive_export_and_reopening_exactly() {
    for (name, song) in songs() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("Song.score");
        let song = Arc::new(song);
        let start = std::time::Instant::now();
        Link::export(&path, &song).unwrap();
        let exported = start.elapsed();
        let start = std::time::Instant::now();
        let (_, back) = Link::open(&path).unwrap();
        println!(
            "{name}: export {exported:?}, open {:?}, {} bytes",
            start.elapsed(),
            fs::metadata(&path).unwrap().len()
        );
        assert!(notation::same(&back, &song), "{name}");
        // With the studio file beside it, even note IDs and the inaudible digits come back.
        if studio_file::path(&path).exists() {
            for (a, b) in back.tracks.iter().zip(&song.tracks) {
                for (a, b) in a.clips.iter().zip(&b.clips) {
                    for (a, b) in a.notes.iter().zip(&b.notes) {
                        assert_eq!(a, b, "{name}");
                    }
                }
            }
            assert!(back == *song, "{name}");
        }
    }
}

struct Dice(u64);

impl Dice {
    fn roll(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n.max(1) as u64) as usize
    }
}

fn gesture(song: &Project, dice: &mut Dice) -> Option<Edit> {
    let t = &song.tracks[dice.roll(song.tracks.len())];
    let c = t.clips.get(dice.roll(t.clips.len()))?;
    let note = c.notes.get(dice.roll(c.notes.len()));
    let grid = dice.roll(16) as f64 / 4.;
    Some(match dice.roll(15) {
        0 => Edit::Note {
            clip: c.id,
            note: note?.id,
            start: None,
            length: None,
            pitch: Some((note?.pitch + 2).min(127)),
            velocity: None,
        },
        1 => Edit::Note {
            clip: c.id,
            note: note?.id,
            start: Some(grid.min(c.length - note?.length).max(0.)),
            length: None,
            pitch: None,
            velocity: None,
        },
        2 => Edit::Note {
            clip: c.id,
            note: note?.id,
            start: None,
            length: Some(note?.length / 2. + 0.01),
            pitch: None,
            velocity: Some(0.33),
        },
        3 => Edit::RemoveNotes {
            clip: c.id,
            notes: c
                .notes
                .iter()
                .skip(dice.roll(4))
                .step_by(3)
                .map(|n| n.id)
                .collect(),
        },
        4 if c.audio.is_none() => Edit::AddNotes {
            clip: c.id,
            notes: (0..3)
                .map(|i| NoteInput {
                    id: 0,
                    start: (grid + f64::from(i) * 0.37).min(c.length - 0.1).max(0.),
                    length: 0.1,
                    pitch: 60 + i as u8,
                    velocity: 0.7,
                })
                .collect(),
        },
        5 if c.audio.is_none() => Edit::Transpose {
            clip: c.id,
            notes: None,
            semitones: 1,
        },
        6 => Edit::DuplicateClip {
            clip: c.id,
            id: None,
            start: None,
            track: None,
        },
        7 => Edit::Clip {
            clip: c.id,
            track: None,
            name: None,
            start: Some(c.start + 1.),
            length: None,
            muted: None,
            audio: None,
        },
        8 => Edit::Clip {
            clip: c.id,
            track: None,
            name: Some("Renamed “twice” #2".into()),
            start: None,
            length: Some((c.length / 2.).max(1.)),
            muted: Some(true),
            audio: None,
        },
        9 => Edit::DuplicateTrack {
            track: t.id,
            id: None,
        },
        10 => Edit::MoveTrack {
            track: t.id,
            index: dice.roll(song.tracks.len()),
        },
        11 => Edit::Track {
            track: t.id,
            name: None,
            color: None,
            muted: None,
            solo: Some(!t.solo),
            gain: Some(0.123),
            pan: Some(-0.4),
            reverb: None,
            delay: None,
        },
        12 if c.audio.is_none() => Edit::Humanize {
            clip: c.id,
            notes: None,
            timing: 0.03,
            velocity: 0.1,
            seed: Some(dice.0),
        },
        13 => Edit::Split {
            clip: c.id,
            beat: c.start + c.length / 2.,
            id: None,
        },
        _ => Edit::RemoveClip { clip: c.id },
    })
}

#[test]
#[ignore = "needs CADENCE_NOTATION"]
fn hundreds_of_random_edits_always_reach_the_file() {
    let rounds = std::env::var("CADENCE_ROUNDS")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(40);
    for (name, song) in songs() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("Song.score");
        let mut session = Session::new(song).unwrap();
        let mut link = Link::export(&path, session.original()).unwrap();
        let mut dice = Dice(0x9e37_79b9_7f4a_7c15 ^ name.len() as u64);
        let (mut made, mut worst) = (0, std::time::Duration::ZERO);
        for round in 0..rounds {
            let Some(edit) = gesture(session.project(), &mut dice) else {
                continue;
            };
            let Ok(change) = session.stage(std::slice::from_ref(&edit), &[]) else {
                continue;
            };
            if !session
                .commit("Gesture", Author::You, change.project)
                .unwrap()
            {
                continue;
            }
            if dice.roll(9) == 0 {
                session.undo().unwrap();
            }
            made += 1;
            for _ in 0..6 {
                let start = std::time::Instant::now();
                tick(&mut link, &mut session, false);
                worst = worst.max(start.elapsed());
            }
            assert!(
                !link.trouble(),
                "{name} round {round} {edit:?}: {}",
                link.status()
            );
            assert!(!session.dirty(), "{name} round {round}: {}", link.status());
            if round % 8 == 0 {
                let (_, back) = Link::open(&path).unwrap();
                assert!(
                    notation::same(&back, session.original()),
                    "{name} round {round} {edit:?}"
                );
            }
        }
        let text = fs::read_to_string(&path).unwrap();
        println!(
            "{name}: {made} edits, slowest poll {worst:?}, {} lines",
            text.lines().count()
        );
    }
}
