use super::*;
use crate::*;
use std::sync::Arc;

fn b(start: f64, beats: f64) -> Block {
    Block {
        start,
        beats,
        mute: vec![],
    }
}

fn held() -> Project {
    let mut p = Project::blank("Counterpoint");
    p.bpm = 127.25;
    p.looping = false;
    p.length = 16.;
    p.loop_start = 2.;
    p.loop_end = 6.5;
    let first = &mut p.tracks[0];
    first.clips[0].notes = vec![
        Note {
            id: 3,
            start: 1.123,
            length: 9.671,
            pitch: 60,
            velocity: 0.93,
        },
        Note {
            id: 4,
            start: 5.5,
            length: 1.,
            pitch: 64,
            velocity: 0.61,
        },
    ];
    first.automation = vec![Automation {
        param: Param::Tone,
        points: vec![
            Point {
                beat: 0.,
                value: 0.,
            },
            Point {
                beat: 8.,
                value: 1.,
            },
            Point {
                beat: 16.,
                value: 0.1,
            },
        ],
    }];
    p.validate().unwrap();
    p
}

fn arrange(p: &Project, order: &[Block]) -> Arc<Project> {
    let take = plan(p, p.next_id(), order).unwrap();
    let project = p.apply(&take.edits, p.next_id(), &[]).unwrap().project;
    let loaded: Project = serde_json::from_slice(&serde_json::to_vec(&project).unwrap()).unwrap();
    assert_eq!(project.as_ref(), &loaded);
    project
}

#[test]
fn four_bars_become_a_song_one_take_and_one_undo() {
    for style in ideas::IdeaStyle::ALL {
        let blank = Project::blank("Stay for breakfast");
        let intro = ideas::plan(&blank, 3, ideas::IdeaKind::Start, *style, 22, None).unwrap();
        let original = blank
            .apply(&intro.edits, 3, &library::presets())
            .unwrap()
            .project;
        let mut s = Session::new((*original).clone()).unwrap();
        let map = chart(&original, None).unwrap();
        assert_eq!(map.shape, "Song arc");
        assert_eq!(map.original, [b(0., 16.)]);
        assert_eq!(map.sections[0].layers.len(), 4);
        assert_eq!(map.suggested.len(), 7);
        let order: Vec<Block> =
            serde_json::from_value(serde_json::to_value(map).unwrap()["suggested"].take()).unwrap();
        assert!(order.iter().any(|x| x.mute.is_empty()));
        assert!(order.iter().any(|x| x.mute.len() == 3));
        let id = |name: &str| {
            original
                .tracks
                .iter()
                .find(|t| t.name.starts_with(name))
                .unwrap()
                .id
        };
        assert_eq!(order[1].mute, vec![id("Hook")]);
        assert_eq!(order[3].mute, vec![id("Changes"), id("Hook")]);
        assert_eq!(order[4].mute, vec![id("Bass"), id("Kit")]);
        assert!(!order[6].mute.contains(&id("Hook")));
        let take = plan(&original, s.next_id(), &order).unwrap();
        s.propose(&take.label, Author::You, take.edits.clone(), &[])
            .unwrap();
        let draft = s.project().clone();
        assert_eq!(draft.length, 112.);
        assert_eq!(draft.loop_end, draft.length);
        assert_eq!(draft.note_count(), 7 * original.note_count());
        assert_eq!(draft.clip_count(), 28);
        for t in &draft.tracks {
            assert_eq!(t.patch, original.track(t.id).unwrap().patch);
            for (i, c) in t.clips.iter().enumerate() {
                assert_eq!(c.start, i as f64 * 16.);
                assert_eq!(c.muted, order[i].mute.contains(&t.id));
            }
        }
        s.compare(Side::A).unwrap();
        assert_eq!(s.project(), &original);
        s.compare(Side::B).unwrap();
        s.discard().unwrap();
        assert_eq!(s.project(), &original);
        assert_eq!(s.history().count(), 0);
        s.propose(&take.label, Author::Agent, take.edits, &[])
            .unwrap();
        s.keep().unwrap();
        assert_eq!(s.project(), &draft);
        assert_eq!(s.history().count(), 1);
        s.undo().unwrap();
        assert_eq!(s.project(), &original);
        s.redo().unwrap();
        assert_eq!(s.project(), &draft);
    }
}

#[test]
fn non_integer_loop_in_a_padded_song_keeps_its_exact_downbeats() {
    let mut p = held();
    p.length = 64.;
    p.loop_start = 0.;
    p.loop_end = 7.832;
    p.looping = true;
    let c = &mut p.tracks[0].clips[0];
    c.length = p.loop_end;
    c.notes[0].length = 5.863;
    p.tracks[0].automation.clear();
    p.tracks.push(Track {
        name: "Double".into(),
        ..p.tracks[0].clone()
    });
    p.number_objects();
    let map = chart(&p, None).unwrap();
    assert_eq!(map.original[0], b(0., 7.832));
    assert_eq!(map.original.last().unwrap().end(), 64.);
    let a = arrange(&p, &map.suggested);
    assert!((a.length - 7.832 * 7.).abs() < EPS);
    assert_eq!(a.tracks[0].clips[1].start, 7.832);
}

#[test]
fn a_loop_from_zero_keeps_the_rest_after_its_last_clip() {
    let mut p = held();
    p.length = 64.;
    p.loop_start = 0.;
    p.looping = true;
    p.tracks[0].automation.clear();
    p.tracks[0].clips[0].length = 12.75;
    p.tracks.push(p.tracks[0].clone());
    p.number_objects();
    for end in [15.875, 16., 16.125] {
        p.loop_end = end;
        p.validate().unwrap();
        let map = chart(&p, None).unwrap();
        assert_eq!(map.original[0], b(0., end));
        let a = arrange(&p, &map.suggested);
        assert_eq!(a.length, end * 7.);
        assert_eq!(a.tracks[0].clips[1].start, end);
    }
}

#[test]
fn a_late_loop_uses_only_its_bars_unless_something_else_would_be_lost() {
    let mut p = held();
    p.length = 128.;
    p.looping = true;
    p.loop_start = 64.125;
    p.loop_end = 80.125;
    p.tracks[0].automation.clear();
    p.tracks[0].clips[0].start = p.loop_start;
    let map = chart(&p, None).unwrap();
    assert!(map.start_with_suggestion);
    assert!(
        map.suggested
            .iter()
            .all(|s| s.start >= p.loop_start && s.end() <= p.loop_end)
    );
    let a = arrange(&p, &map.suggested);
    assert_eq!(a.tracks[0].clips[0].start, 0.);
    assert_eq!(a.loop_start, 0.);
    p.tracks[0].clips.push(Clip {
        id: 6,
        start: 3.,
        length: 1.,
        muted: true,
        ..Default::default()
    });
    let map = chart(&p, None).unwrap();
    assert!(!map.start_with_suggestion);
    assert!(map.suggested.contains(&map.original[0]));
}

#[test]
fn swing_cannot_hide_the_last_attack_at_a_cut() {
    let mut p = held();
    p.swing = 1.;
    let c = &mut p.tracks[0].clips[0];
    c.notes.truncate(1);
    c.notes[0].start = 3.75;
    c.notes[0].length = 0.12;
    let err = plan(&p, p.next_id(), &[b(0., 3.88), b(0., 4.)]).unwrap_err();
    assert!(err.to_string().contains("Swing"));
    let a = arrange(&p, &[b(0., 4.), b(0., 4.)]);
    assert_eq!(a.note_count(), 2);
}

#[test]
fn shortening_the_song_cues_both_sides_of_the_new_ending() {
    let p = held();
    let short = plan(&p, 5, &[b(0., 7.125)]).unwrap();
    assert!(short.start < 7.125 && short.start + short.beats > 7.125);
    let output = arrange(&p, &[b(0., 7.125)]);
    assert_eq!(output.length, 7.125);
    assert_eq!(
        (output.loop_start, output.loop_end, output.looping),
        (0., 7.125, false)
    );
}

#[test]
fn songbook_reprises_and_moves_keep_the_entire_score() {
    for p in library::songs() {
        let map = chart(&p, None).unwrap();
        assert!(plan(&p, p.next_id(), &map.original).is_err());
        assert_eq!(map.shape, "Reprise");
        let longer = arrange(&p, &map.suggested);
        assert!(longer.length > p.length);
        assert!(longer.note_count() >= p.note_count());
        assert_eq!(longer.looping, p.looping);
        assert_eq!(longer.loop_start, 0.);
        assert_eq!(longer.loop_end, longer.length);
        let mut moved = chart(&p, Some(4)).unwrap().original;
        moved.rotate_left(1);
        let changed = arrange(&p, &moved);
        assert_eq!(changed.length, p.length);
        assert!(changed.note_count() >= p.note_count());
    }
}

#[test]
fn cuts_retrigger_held_notes_but_adjacent_windows_stay_tied() {
    let p = held();
    let order = [b(5.5, 1.), b(6.5, 1.213), b(0., 5.5), b(5.5, 1.)];
    let a = arrange(&p, &order);
    let clips = &a.tracks[0].clips;
    assert_eq!(clips.len(), 2);
    assert_eq!(clips[0].notes.len(), 2);
    assert_eq!(clips[0].notes[0].start, 0.);
    assert!((clips[0].notes[0].length - 2.213).abs() < EPS);
    assert_eq!(clips[0].notes[1].length, 1.);
    assert_eq!(clips[1].notes[0].start, 1.123);
    assert_eq!(clips[1].notes[1].start, 5.5);
    assert_eq!(clips[0].notes[0].velocity, 0.93);
    assert_eq!(a.clip_count(), 2);
    assert!((a.length - 8.713).abs() < EPS);
}

#[test]
fn automation_is_rebased_with_a_step_at_jumps_not_a_new_ramp() {
    let p = held();
    let order = [b(2., 5.25), b(1.753, 13.224), b(3., 4.)];
    let a = arrange(&p, &order);
    let mut dest = 0.;
    for block in &order {
        for i in 0..1000 {
            let t = block.beats * i as f64 / 1000.;
            let old = p.tracks[0].value_at(Param::Tone, block.start + t);
            let new = a.tracks[0].value_at(Param::Tone, dest + t);
            assert!((old - new).abs() < 0.000001);
        }
        dest += block.beats;
    }
    let mut once = b(0., 5.5);
    once.mute = vec![1];
    let mut with_bass = p.clone();
    with_bass.tracks.push(Track {
        name: "Bass".into(),
        ..p.tracks[0].clone()
    });
    with_bass.number_objects();
    let muted = arrange(&with_bass, &[once, b(5.5, 10.5)]);
    assert_eq!(muted.tracks[0].automation, p.tracks[0].automation);
    assert_eq!(muted.tracks[1], with_bass.tracks[1]);
    assert!(muted.tracks[0].clips[0].muted);
    assert!(!muted.tracks[0].clips[1].muted);
}

fn tape(reverse: bool) -> Project {
    let mut p = held();
    let sample = Arc::new(Sample {
        disk: None,
        name: "Tape".into(),
        sample_rate: 8000,
        frames: vec![[0.25, 0.7]; 48000],
    });
    p.media.push(Media { id: 5, sample });
    p.tracks[0].clips.push(Clip {
        id: 6,
        name: "Strings".into(),
        start: 0.333,
        length: 7.818,
        audio: Some(AudioRegion {
            source: 5,
            offset: 0.123,
            reverse,
            speed: 1.4,
            gain: 0.42,
            fade_in: 2.3,
            fade_out: 2.89,
            ..Default::default()
        }),
        ..Default::default()
    });
    p.validate().unwrap();
    p
}

#[test]
fn intro_keeps_the_call_when_the_first_audio_track_only_answers() {
    let mut p = tape(false);
    p.bpm = 100.;
    let mut keys = p.tracks[0].clone();
    keys.name = "Keys".into();
    keys.clips.truncate(1);
    keys.clips[0].notes[0].start = 0.;
    let hum = &mut p.tracks[0];
    hum.name = "Guide hum".into();
    hum.clips.remove(0);
    let c = &mut hum.clips[0];
    c.start = 0.;
    c.length = 8.;
    c.muted = true;
    c.audio.as_mut().unwrap().speed = 1.;
    hum.clips.push(Clip {
        start: 8.,
        muted: false,
        ..hum.clips[0].clone()
    });
    p.tracks.push(keys);
    p.number_objects();
    p.validate().unwrap();
    let map = chart(&p, None).unwrap();
    let hum = p.tracks[0].id;
    let keys = p.tracks[1].id;
    assert_eq!(map.original, [b(0., 16.)]);
    assert_eq!(map.sections[0].layers, [hum, keys]);
    assert_eq!(map.suggested[0].mute, [hum]);
    let song = arrange(&p, &map.suggested);
    assert_eq!(b(0., 8.).section(&song).layers, [keys]);
    let explicit = arrange(
        &p,
        &[Block {
            mute: vec![keys],
            ..b(0., 16.)
        }],
    );
    assert!(b(0., 8.).section(&explicit).layers.is_empty());
    assert_eq!(b(8., 8.).section(&explicit).layers, [hum]);
}

#[test]
fn intro_respects_rests_zero_velocity_and_automated_gain() {
    let mut p = held();
    p.tracks[0].automation.clear();
    p.tracks[0].clips[0].notes[0].start = 0.;
    let mut call = p.tracks[0].clone();
    call.clips[0].notes[0].start = 1.375;
    call.clips[0].notes[0].length = 8.;
    p.tracks.push(call);
    p.number_objects();
    p.tracks[0].clips[0].notes[0].velocity = 0.;
    let map = chart(&p, None).unwrap();
    assert_eq!(map.suggested[0].mute, [p.tracks[0].id]);
    p.tracks[0].clips[0].notes[0].velocity = 0.9;
    p.tracks[0].automation = vec![Automation {
        param: Param::Gain,
        points: vec![
            Point {
                beat: 0.,
                value: 0.,
            },
            Point {
                beat: 4.,
                value: 0.,
            },
            Point {
                beat: 8.,
                value: 1.,
            },
        ],
    }];
    let map = chart(&p, None).unwrap();
    assert_eq!(map.suggested[0].mute, [p.tracks[0].id]);
    let a = arrange(&p, &map.suggested);
    assert!(b(0., 1.375).section(&a).layers.is_empty());
    assert_eq!(b(1.375, 1.).section(&a).layers, [p.tracks[1].id]);
    p.tracks[0].automation[0].points.remove(1);
    assert_eq!(chart(&p, None).unwrap().suggested[0].mute, [p.tracks[1].id]);
}

#[test]
fn audio_regions_share_pcm_through_speed_reverse_and_overlapping_fades() {
    for reverse in [false, true] {
        let p = tape(reverse);
        let source = p.tracks[0].clips[1].audio.unwrap();
        let order = [b(2.5, 1.5), b(0., 2.5), b(6.375, 2.)];
        let a = arrange(&p, &order);
        assert_eq!(a.media.len(), 1);
        assert!(Arc::ptr_eq(&a.media[0].sample, &p.media[0].sample));
        let regions: Vec<_> = a.tracks[0]
            .clips
            .iter()
            .filter(|c| c.audio.is_some())
            .collect();
        assert_eq!(regions.len(), 3);
        let sec = 60. / p.bpm;
        let mut dest = 0.;
        for (c, b) in regions.iter().zip(order) {
            let r = c.audio.unwrap();
            let from = (c.start - dest + b.start - 0.333) * sec;
            let duration = 7.818 * sec;
            let expected = source.offset
                + if reverse {
                    duration - from - c.length * sec
                } else {
                    from
                } * source.speed;
            assert!((r.offset - expected).abs() < EPS);
            for i in 0..100 {
                let t = c.length * sec * i as f64 / 100.;
                let original = source.gain_at(from + t, duration - from - t);
                let copy = r.gain_at(t, c.length * sec - t);
                assert!((original - copy).abs() < 0.000001);
            }
            dest += b.beats;
        }
    }
}

#[test]
fn reordering_cannot_change_the_keys_sample_by_accident() {
    let mut p = tape(false);
    let mut second = p.tracks[0].clips[1].clone();
    second.id = 7;
    second.start = 8.16;
    second.audio.as_mut().unwrap().source = 8;
    p.tracks[0].clips.push(second);
    let mut second = p.media[0].clone();
    second.id = 8;
    Arc::make_mut(&mut second.sample).name = "Different tape".into();
    p.media.push(second);
    p.tracks[0].patch.layer = Some(Instrument::Sampler);
    p.validate().unwrap();
    let changed = arrange(&p, &[b(8.16, 7.84), b(0., 8.16)]);
    assert_eq!(changed.sampler(&changed.tracks[0]), p.sampler(&p.tracks[0]));
}

#[test]
fn mute_solo_rest_and_invalid_orders() {
    let mut p = held();
    assert!(chart(&Project::blank("Quiet"), None).is_err());
    p.tracks[0].solo = true;
    p.tracks.push(Track {
        muted: true,
        solo: false,
        ..p.tracks[0].clone()
    });
    p.number_objects();
    let map = chart(&p, Some(1)).unwrap();
    assert_eq!(map.sections[0].layers, [1]);
    assert!(map.sections[3].layers.is_empty());
    let a = arrange(&p, &[b(1., 6.), b(12., 4.)]);
    assert!(a.tracks[0].solo && a.tracks[1].muted);
    assert_eq!(a.tracks[1].clips.len(), 2);
    let tests = [
        vec![],
        vec![b(0., 16.)],
        vec![b(-1., 8.)],
        vec![b(12., 5.)],
        vec![b(0., f64::NAN)],
        vec![b(12., 4.)],
        vec![b(0., 4.); MAX_BLOCKS + 1],
        vec![Block {
            mute: vec![1],
            ..b(1., 5.)
        }],
        vec![Block {
            mute: vec![9],
            ..b(1., 5.)
        }],
        vec![Block {
            mute: vec![1, 1],
            ..b(1., 5.)
        }],
    ];
    for order in tests {
        assert!(plan(&p, p.next_id(), &order).is_err(), "accepted {order:?}");
    }
}

#[test]
fn refuse_unrepresentable_fragments_and_resource_overflow() {
    let mut p = held();
    assert!(plan(&p, MAX_ID, &[b(0., 16.), b(0., 16.)]).is_err());
    assert!(plan(&p, 1, &[b(0., 1.12301), b(0., 8.)]).is_err());
    p.length = MAX_BEATS;
    assert!(chart(&p, Some(1)).is_err());
    assert_eq!(chart(&p, None).unwrap().original.len(), MAX_BLOCKS);
    assert!(plan(&p, 1, &[b(0., MAX_BEATS), b(0., 8.)]).is_err());
    p.tracks[0].automation[0].points = (0..MAX_POINTS)
        .map(|i| Point {
            beat: i as f64 / 256.,
            value: 0.6,
        })
        .collect();
    assert!(plan(&p, 1, &[b(0., 16.), b(0., 16.)]).is_err());
    p.tracks[0].automation.clear();
    p.tracks[0].clips[0].notes = vec![p.tracks[0].clips[0].notes[0]; 1025];
    p.number_objects();
    assert!(plan(&p, 1, &vec![b(0., 16.); MAX_BLOCKS]).is_err());
    p.tracks[0].clips[0].notes.truncate(1);
    p.tracks[0].clips = vec![p.tracks[0].clips[0].clone(); 20];
    p.number_objects();
    assert!(plan(&p, 1, &vec![b(0., 16.); MAX_BLOCKS]).is_err());
}
