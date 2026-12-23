use super::*;
use serde_json::{Value, json};
use std::collections::HashMap;

fn edits(v: Value) -> Vec<Edit> {
    serde_json::from_value(v).unwrap()
}

fn change(a: &Project, v: Value) -> Project {
    let change = a
        .apply(&edits(v), a.next_id(), &library::presets())
        .unwrap();
    Project::clone(&change.project)
}

fn review(a: &Project, b: &Project) -> Review {
    Review::new(a, b, ReviewPage::default()).unwrap()
}

fn phrase() -> Project {
    let mut p = Project::blank("Returning");
    let clip = &mut p.tracks[0].clips[0];
    clip.start = 8.;
    clip.name = "As played".into();
    for (i, pitch) in [64, 67, 71, 76, 74, 71].into_iter().enumerate() {
        clip.notes.push(Note {
            id: 50 + i as u64,
            start: i as f64,
            length: 0.75,
            pitch,
            velocity: 0.8,
        });
    }
    clip.performance = (0..200)
        .map(|i| PerformancePoint {
            beat: f64::from(i) / 40.,
            state: Expression {
                bend: (i * 20) as i16,
                ..Default::default()
            },
        })
        .collect();
    p
}

fn rebuild(a: &Project, b: &Project) {
    let review = review(a, b);
    let mut ids: Vec<_> = b
        .tracks
        .iter()
        .flat_map(|t| &t.clips)
        .map(|c| c.id)
        .collect();
    ids.extend(a.tracks.iter().flat_map(|t| &t.clips).map(|c| c.id));
    for id in ids {
        if a.clip(id).map(|(_, c)| &c.notes) == b.clip(id).map(|(_, c)| &c.notes) {
            continue;
        }
        let mut offset = 0;
        let mut notes: HashMap<u64, NoteValue> = a.clip(id).map_or_else(HashMap::new, |(_, c)| {
            c.notes.iter().map(|n| (n.id, n.into())).collect()
        });
        let (copy, tally) = loop {
            let page = ReviewPage {
                clip: Some(id),
                offset: Some(offset),
                limit: Some(7),
            };
            let page = Review::new(a, b, page).unwrap();
            let clip = &page.clips[0];
            for row in &clip.rows {
                match row.change {
                    Edited::Edited => {
                        let n = notes.get_mut(&row.note).unwrap();
                        if let Some([was, now]) = row.pitch {
                            assert_eq!(std::mem::replace(&mut n.pitch, now), was);
                        }
                        for (value, pair) in [
                            (&mut n.start, row.start),
                            (&mut n.length, row.length),
                            (&mut n.velocity, row.velocity),
                        ] {
                            if let Some([was, now]) = pair {
                                assert_eq!(std::mem::replace(value, now), was);
                            }
                        }
                    }
                    Edited::Added | Edited::Moved => {
                        notes.insert(row.note, row.now.unwrap());
                    }
                    Edited::Removed => {
                        assert_eq!(notes.remove(&row.note), row.was);
                    }
                    Edited::Unchanged => unreachable!(),
                }
            }
            let Some(next) = clip.next_offset else {
                break (clip.copy_of, clip.notes);
            };
            assert!(next > offset);
            offset = next;
        };
        let t = tally;
        assert_eq!(
            t.before,
            t.edited + t.removed + t.moved_out + t.renumbered + t.untouched
        );
        assert_eq!(
            t.after,
            t.edited + t.added + t.moved_in + t.renumbered + t.untouched
        );
        if t.moved_in + t.moved_out + t.renumbered > 0 {
            continue;
        }
        let source = copy.and_then(|id| a.clip(id)).map(|(_, c)| c);
        let want = b.clip(id).map(|(_, c)| c);
        let sorted = |mut list: Vec<NoteValue>| {
            list.sort_by(|a, b| {
                (a.start, a.pitch, a.length, a.velocity)
                    .partial_cmp(&(b.start, b.pitch, b.length, b.velocity))
                    .unwrap()
            });
            list
        };
        let made = source.map_or_else(
            || notes.values().copied().collect(),
            |c| c.notes.iter().map(NoteValue::from).collect(),
        );
        let want = want.map_or_else(Vec::new, |c| c.notes.iter().map(NoteValue::from).collect());
        assert_eq!(sorted(made), sorted(want), "clip {id}");
    }
    let differs = domains(a, b);
    for domain in Domain::ALL {
        assert_eq!(
            review.changed.contains(&domain),
            differs.contains(&domain),
            "{domain:?} {review:#?}"
        );
        assert_ne!(
            review.changed.contains(&domain),
            review.unchanged.contains(&domain)
        );
    }
    assert_eq!(review.complete, review.omitted.is_empty());
    assert!(review.lines.len() <= LINES);
    assert!(json!(review).to_string().len() < 40_000);
}

fn domains(a: &Project, b: &Project) -> BTreeSet<Domain> {
    use Domain::*;
    let mut out = BTreeSet::new();
    let strip = |p: &Project| {
        let mut p = p.clone();
        p.media.clear();
        p.tracks.iter_mut().for_each(|t| t.patch.sample = None);
        json!(p)
    };
    let (x, y) = (strip(a), strip(b));
    let field = |key: &str| match key {
        "bpm" | "conductor" | "swing" => Tempo,
        "version" | "name" | "length" | "loop_start" | "loop_end" | "looping" | "metronome" => Song,
        "master" => Mix,
        "midi" => Midi,
        "inserts" => Effects,
        _ => panic!("New project field {key}"),
    };
    let keys = |x: &Value, y: &Value| -> BTreeSet<String> {
        let list = |v: &Value| v.as_object().unwrap().keys().cloned().collect::<Vec<_>>();
        list(x).into_iter().chain(list(y)).collect()
    };
    for key in keys(&x, &y) {
        if key != "tracks" && x[&key] != y[&key] {
            out.insert(field(&key));
        }
    }
    if a.media != b.media {
        out.insert(Audio);
    }
    let by_id = |v: &Value| -> BTreeMap<u64, Value> {
        v.as_array()
            .unwrap()
            .iter()
            .map(|v| (v["id"].as_u64().unwrap(), v.clone()))
            .collect()
    };
    let (ta, tb) = (by_id(&x["tracks"]), by_id(&y["tracks"]));
    let order = |p: &Project, other: &BTreeMap<u64, Value>| -> Vec<u64> {
        p.tracks
            .iter()
            .map(|t| t.id)
            .filter(|id| other.contains_key(id))
            .collect()
    };
    if order(a, &tb) != order(b, &ta) {
        out.insert(Tracks);
    }
    for (id, t) in ta.iter().chain(&tb) {
        let (Some(x), Some(y)) = (ta.get(id), tb.get(id)) else {
            out.extend([Tracks, Sound, Mix]);
            if t["inserts"] != json!([]) || t.get("plugins").is_some() {
                out.insert(Effects);
            }
            if t["patch"].get("fx_graph").is_some() {
                out.insert(Effects);
            }
            if t["automation"] != json!([]) {
                out.insert(Automation);
            }
            continue;
        };
        for key in keys(x, y) {
            if x[&key] == y[&key] {
                continue;
            }
            match key.as_str() {
                "clips" => {}
                "name" | "color" | "print_source" | "print_latency" => {
                    out.insert(Tracks);
                }
                "gain" | "pan" | "muted" | "solo" | "routing" | "reverb" | "delay" => {
                    out.insert(Mix);
                }
                "sample_source" => {
                    out.insert(Sound);
                }
                "inserts" => {
                    out.insert(Effects);
                }
                "plugins" => {
                    out.insert(Effects);
                    if x[&key].to_string().contains("\"instrument\"")
                        || y[&key].to_string().contains("\"instrument\"")
                    {
                        out.insert(Sound);
                    }
                }
                "automation" => {
                    out.insert(Automation);
                }
                "patch" => {
                    for key in keys(&x["patch"], &y["patch"]) {
                        if x["patch"][&key] != y["patch"][&key] {
                            out.insert(if key.starts_with("fx_") {
                                Effects
                            } else {
                                Sound
                            });
                        }
                    }
                }
                other => panic!("New track field {other}"),
            }
        }
    }
    let clips = |v: &BTreeMap<u64, Value>| -> BTreeMap<u64, (u64, Value)> {
        v.iter()
            .flat_map(|(t, v)| by_id(&v["clips"]).into_iter().map(|(id, c)| (id, (*t, c))))
            .collect()
    };
    let (ca, cb) = (clips(&ta), clips(&tb));
    for (id, (_, c)) in ca.iter().chain(&cb) {
        let (Some((ta, x)), Some((tb, y))) = (ca.get(id), cb.get(id)) else {
            out.insert(Clips);
            if c["notes"] != json!([]) {
                out.insert(Notes);
            }
            if c.get("performance").is_some() {
                out.insert(Expression);
            }
            if c.get("audio").is_some() {
                out.insert(Audio);
            }
            continue;
        };
        if ta != tb {
            out.insert(Clips);
        }
        for key in keys(x, y) {
            if x[&key] == y[&key] {
                continue;
            }
            out.insert(match key.as_str() {
                "name" | "start" | "length" | "muted" => Clips,
                "notes" => Notes,
                "performance" => Expression,
                "audio" | "takes" => Audio,
                other => panic!("New clip field {other}"),
            });
        }
    }
    out
}

#[test]
fn lowering_a_few_notes_reads_as_music_and_keeps_the_wheel() {
    let a = phrase();
    let b = change(
        &a,
        json!([{"op":"transpose","clip":2,"notes":[52,53,54,55],"semitones":-12}]),
    );
    let r = review(&a, &b);
    assert_eq!(r.title, "4 of 6 notes down an octave");
    assert_eq!(
        r.lines,
        [
            "Keys · “As played”: 4 of 6 notes down an octave, same start, length and velocity",
            "03.3.1 B4 → B3 · 03.4.1 E5 → E4 · 04.1.1 D5 → D4 · 04.2.1 B4 → B3",
            "Everything else is identical, including 200 wheel and touch points in this clip",
        ]
    );
    assert!(r.complete && r.omitted.is_empty());
    assert_eq!(r.changed, [Domain::Notes]);
    let clip = &r.clips[0];
    assert!(!clip.expression.changed);
    assert_eq!((clip.expression.before, clip.expression.after), (200, 200));
    assert_eq!(
        json!(clip.rows[0]),
        json!({"note":52,"change":"edited","at":"03.3.1","beat":2.0,"song_beat":10.0,"text":"B4 → B3","pitch":[71,59]})
    );
    rebuild(&a, &b);
}

#[test]
fn halving_lengths_pairs_exact_values_and_never_rounds_a_change_away() {
    let a = phrase();
    let b = change(
        &a,
        json!([
            {"op":"note","clip":2,"note":54,"length":0.375},
            {"op":"note","clip":2,"note":55,"length":0.375}
        ]),
    );
    let r = review(&a, &b);
    assert_eq!(r.title, "2 of 6 notes half as long");
    assert_eq!(r.clips[0].rows[1].length, Some([0.75, 0.375]));
    assert_eq!(r.clips[0].rows[1].text, "B4, length 0.75 → 0.375 beats");
    let c = change(
        &a,
        json!([{"op":"note","clip":2,"note":50,"start":0.00001,"velocity":0.8001}]),
    );
    let text = &review(&a, &c).clips[0].rows[0].text;
    assert_eq!(text, "E4, start 0 → 0.00001 beats, velocity 80% → 80.01%");
    rebuild(&a, &b);
    rebuild(&a, &c);
}

#[test]
fn the_heard_side_and_reading_do_not_change_the_answer_or_the_session() {
    let mut s = Session::new(phrase()).unwrap();
    assert!(s.review(ReviewPage::default()).unwrap().is_none());
    let batch = edits(json!([{"op":"transpose","clip":2,"semitones":2}]));
    s.propose("Untrue label", Author::Agent, batch, &[])
        .unwrap();
    let revision = s.revision();
    let read = |s: &Session| json!(s.review(ReviewPage::default()).unwrap());
    let b = read(&s);
    s.compare(Side::A).unwrap();
    assert_eq!(read(&s), b);
    assert_eq!(s.revision(), revision);
    assert_eq!(b["title"], "6 notes up 2 semitones");
    s.keep().unwrap();
    assert!(read(&s).is_null());
    s.undo().unwrap();
    assert_eq!(**s.project(), phrase());
    assert!(read(&s).is_null());
}

#[test]
fn replaced_split_and_copied_notes_are_not_reported_as_lost() {
    let a = phrase();
    let rows: Vec<_> = a.tracks[0].clips[0]
        .notes
        .iter()
        .map(|n| json!({"start":n.start,"length":n.length,"pitch":n.pitch,"velocity":n.velocity}))
        .collect();
    let b = change(&a, json!([{"op":"replace_notes","clip":2,"notes":rows}]));
    let r = review(&a, &b);
    assert_eq!(r.title, "6 notes rewritten unchanged with new IDs");
    assert_eq!((r.notes.renumbered, r.notes.removed), (6, 0));
    assert_eq!(r.clips[0].rows_total, 0);

    let b = change(&a, json!([{"op":"split","clip":2,"beat":11,"id":90}]));
    let r = review(&a, &b);
    assert_eq!((r.notes.moved_in, r.notes.moved_out), (3, 3));
    assert_eq!((r.notes.added, r.notes.removed), (0, 0));
    rebuild(&a, &b);

    let b = change(
        &a,
        json!([{"op":"duplicate_clip","clip":2,"id":90,"start":24}]),
    );
    let r = review(&a, &b);
    assert_eq!(r.clips[0].copy_of, Some(2));
    assert!(r.lines[0].contains("an exact copy of “As played” (clip 2)"));
    assert!(r.complete, "{:?}", r.omitted);
    rebuild(&a, &b);
}

#[test]
fn wheel_edits_name_the_controller_and_admit_points_are_not_listed() {
    let a = phrase();
    let b = change(
        &a,
        json!([{"op":"performance_range","clip":2,"controller":"modulation","start":1,"end":2,
            "points":[{"beat":1,"value":90}]}]),
    );
    let r = review(&a, &b);
    assert_eq!(r.changed, [Domain::Expression]);
    assert!(
        r.lines[0].contains("mod wheel between clip beats 1 and 2: 0 → 90"),
        "{:?}",
        r.lines
    );
    assert!(!r.lines[0].contains("pitch bend"));
    assert!(!r.complete);
    assert!(r.omitted[0].contains("clip 2"));
    let b = change(&a, json!([{"op":"clip","clip":2,"length":4}]));
    let r = review(&a, &b);
    assert_eq!(
        r.changed,
        [Domain::Notes, Domain::Expression, Domain::Clips]
    );
    assert!(r.lines[0].contains("40 wheel and touch points past the new clip end removed"));
    rebuild(&a, &b);
}

#[test]
fn side_effects_an_author_did_not_ask_for_are_listed() {
    let a = phrase();
    let b = change(
        &a,
        json!([{"op":"add_clip","track":1,"start":62,"length":8,"notes":[{"start":0,"length":1,"pitch":60}]}]),
    );
    let r = review(&a, &b);
    assert!(r.changed.contains(&Domain::Song));
    assert!(r.lines[0].starts_with("Song length 64 → "), "{:?}", r.lines);
    let b = change(
        &a,
        json!([
            {"op":"tempo","bpm":96},
            {"op":"track","track":1,"gain":0.5,"pan":-0.2,"muted":true},
            {"op":"patch","track":1,"patch":{"tone":0.2,"attack":0.05}},
            {"op":"automate","track":1,"param":"tone","points":[{"beat":0,"value":0.2},{"beat":8,"value":0.6}]},
            {"op":"inserts","track":1,"effects":[{"kind":"delay"}]}
        ]),
    );
    let r = review(&a, &b);
    assert_eq!(r.lines[0], "Opening tempo 112 → 96 BPM");
    assert_eq!(
        r.settings[1].changes[..5],
        [
            "muted",
            "level -3.1 dB → -6.0 dB",
            "pan center → L20",
            "tone 65% → 20%",
            "attack 4 → 50 ms"
        ]
    );
    assert!(r.unchanged.contains(&Domain::Notes));
    assert!(r.complete);
    rebuild(&a, &b);
}

#[test]
fn large_changes_stay_small_share_rows_and_page_to_the_end() {
    let songs = library::songs();
    let a = songs.iter().max_by_key(|p| p.note_count()).unwrap();
    let mut batch = vec![];
    for t in &a.tracks {
        for c in t
            .clips
            .iter()
            .filter(|c| c.audio.is_none() && !c.notes.is_empty())
        {
            batch.push(json!({"op":"velocity","clip":c.id,"velocity":0.31}));
        }
        batch.push(
            json!({"op":"track","track":t.id,"gain":0.33,"pan":0.11,"reverb":0.21,"delay":0.3}),
        );
    }
    batch.truncate(MAX_EDITS);
    let b = change(a, json!(batch));
    let r = review(a, &b);
    let bytes = json!(r).to_string().len();
    assert!(bytes < 32_000, "{bytes}");
    assert!(!r.complete && r.lines_omitted > 0);
    assert!(r.clips.iter().all(|c| !c.rows.is_empty()));
    assert!(json!(r.clone().brief()).to_string().len() < 6000);
    let mut seen = 0;
    let mut offset = Some(0);
    while let Some(at) = offset {
        let page = ReviewPage {
            offset: Some(at),
            ..Default::default()
        };
        let page = Review::new(a, &b, page).unwrap();
        seen += page.clips.len();
        offset = page.next_offset;
        assert_eq!(page.clips_total, r.clips_total);
    }
    assert_eq!(seen, r.clips_total);
    rebuild(a, &b);
}

#[test]
fn unknown_clips_and_limits_are_refused_but_untouched_clips_answer() {
    let a = songs_with_two_clips();
    let clips: Vec<_> = a
        .tracks
        .iter()
        .flat_map(|t| &t.clips)
        .map(|c| c.id)
        .collect();
    let b = change(&a, json!([{"op":"clip","clip":clips[0],"muted":true}]));
    let page = |clip, limit| {
        Review::new(
            &a,
            &b,
            ReviewPage {
                clip,
                limit,
                offset: None,
            },
        )
    };
    let same = page(Some(clips[1]), None).unwrap();
    assert_eq!(same.clips[0].change, Edited::Unchanged);
    assert_eq!(same.clips[0].notes.before, same.clips[0].notes.untouched);
    assert!(page(Some(1 << 50), None).is_err());
    assert!(page(None, Some(0)).is_err());
    assert!(page(None, Some(257)).is_err());
}

fn songs_with_two_clips() -> Project {
    library::songs()
        .into_iter()
        .find(|p| p.clip_count() > 1)
        .unwrap()
}

#[test]
fn every_kind_of_edit_lands_in_the_right_part_of_the_song() {
    let mut seed = 7u64;
    let mut roll = move |n: usize| {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (seed >> 33) as usize % n.max(1)
    };
    let mut used = BTreeSet::new();
    for song in library::songs() {
        for _ in 0..12 {
            let mut b = song.clone();
            for _ in 0..1 + roll(4) {
                let t = &b.tracks[roll(b.tracks.len())];
                let track = t.id;
                let other = b.tracks[roll(b.tracks.len())].id;
                let clip = (!t.clips.is_empty()).then(|| &t.clips[roll(t.clips.len())]);
                let song_edits = [
                    json!({"op":"tempo","bpm":60 + roll(90)}),
                    json!({"op":"tempo_point","beat":4 + roll(20),"bpm":80 + roll(50),"ramp":roll(2) == 0}),
                    json!({"op":"meter","beat":4 * roll(6),"numerator":3,"denominator":4}),
                    json!({"op":"rename","name":"Other"}),
                    json!({"op":"loop","start":1,"end":5,"enabled":roll(2) == 0}),
                    json!({"op":"swing","amount":0.37}),
                    json!({"op":"metronome","enabled":!b.metronome}),
                    json!({"op":"master","gain":0.5}),
                    json!({"op":"length","beats":b.length + 4.}),
                    json!({"op":"inserts","effects":[{"kind":"tape"}]}),
                    json!({"op":"add_track","name":"New","instrument":"pad"}),
                    json!({"op":"remove_track","track":track}),
                    json!({"op":"duplicate_track","track":track}),
                    json!({"op":"move_track","track":track,"index":roll(b.tracks.len())}),
                    json!({"op":"add_bus","tracks":[track],"name":"Glue"}),
                    json!({"op":"add_bus","tracks":[track],"return_fx":"reverb"}),
                    json!({"op":"output","track":track,"target":other}),
                    json!({"op":"send","track":track,"target":other,"db":-7.5,"pre":true}),
                    json!({"op":"duck","track":track,"sidechain":{"source":other}}),
                    json!({"op":"track","track":track,"name":"Q","color":roll(10),"solo":true,"pan":0.3}),
                    json!({"op":"patch","track":track,"patch":{"instrument":"bass","morph":0.9,"clear_graph":true}}),
                    json!({"op":"patch","track":track,"patch":{"clear_fx_graph":true,"mods":[{"source":"lfo","target":"tone","amount":0.2}]}}),
                    json!({"op":"preset","track":track,"name":library::presets()[roll(library::presets().len())].0}),
                    json!({"op":"inserts","track":track,"effects":[{"kind":"delay","mix":0.2},{"kind":"drive"}]}),
                    json!({"op":"automate","track":track,"param":"gain","points":[{"beat":0,"value":0.1},{"beat":roll(9) + 1,"value":0.8}]}),
                    json!({"op":"midi_route","channel":3,"track":track}),
                    json!({"op":"midi_learn","channel":1,"cc":roll(60),"track":track,"param":"tone"}),
                    json!({"op":"add_clip","track":track,"start":0,"length":2,"notes":[{"start":0,"length":1,"pitch":60}]}),
                ];
                let edit = match clip {
                    Some(c) if roll(3) > 0 => {
                        let id = c.id;
                        let mut list = vec![
                            json!({"op":"remove_clip","clip":id}),
                            json!({"op":"duplicate_clip","clip":id}),
                            json!({"op":"clip","clip":id,"start":c.start + 1.,"muted":true}),
                            json!({"op":"clip","clip":id,"track":other,"name":"Moved"}),
                            json!({"op":"clip","clip":id,"length":c.length / 2.}),
                            json!({"op":"split","clip":id,"beat":c.start + c.length / 2.}),
                            json!({"op":"clip","clip":id,"audio":{"gain":0.4,"reverse":true}}),
                        ];
                        if c.audio.is_none() {
                            list.extend([
                                json!({"op":"transpose","clip":id,"semitones":-1}),
                                json!({"op":"quantize","clip":id,"grid":0.5}),
                                json!({"op":"humanize","clip":id,"timing":0.02,"velocity":0.1}),
                                json!({"op":"reverse","clip":id}),
                                json!({"op":"velocity","clip":id,"velocity":0.5}),
                                json!({"op":"add_notes","clip":id,"notes":[{"start":0,"length":0.1,"pitch":61}]}),
                                json!({"op":"replace_notes","clip":id,"notes":[{"start":0,"length":0.1,"pitch":61}]}),
                                json!({"op":"performance","clip":id,"points":[{"beat":0,"state":{"bend":900}}]}),
                                json!({"op":"performance_range","clip":id,"controller":"pressure","start":0,"end":0.5,"points":[{"beat":0,"value":80}]}),
                            ]);
                            if let Some(n) = c.notes.get(roll(c.notes.len())) {
                                list.push(json!({"op":"note","clip":id,"note":n.id,"length":n.length / 2.}));
                                list.push(json!({"op":"remove_notes","clip":id,"notes":[n.id]}));
                            }
                        }
                        list.swap_remove(roll(list.len()))
                    }
                    _ => song_edits[roll(song_edits.len())].clone(),
                };
                if let Ok(done) = b.apply(&edits(json!([edit])), b.next_id(), &library::presets()) {
                    used.insert(edit["op"].as_str().unwrap().to_owned());
                    b = Project::clone(&done.project);
                }
            }
            rebuild(&song, &b);
            rebuild(&b, &song);
        }
    }
    assert!(used.len() > 32, "{used:?}");
}

fn walk(value: &Value, path: String, kind: String, out: &mut BTreeMap<String, String>) {
    match value {
        Value::Object(map) => {
            let unit = map.get("kind").and_then(Value::as_str).unwrap_or("");
            for (key, v) in map {
                walk(
                    v,
                    format!("{path}/{key}"),
                    format!("{kind}{unit}/{key}"),
                    out,
                );
            }
        }
        Value::Array(list) => {
            for (i, v) in list.iter().enumerate() {
                walk(v, format!("{path}/{i}"), format!("{kind}/*"), out);
            }
        }
        _ => {
            out.entry(kind).or_insert(path);
        }
    }
}

#[test]
fn every_single_stored_value_is_noticed_on_its_own() {
    let mut a = library::kite_string();
    for t in &mut a.tracks {
        t.clips.truncate(1);
        t.clips.iter_mut().for_each(|c| c.notes.truncate(3));
    }
    let (first, second) = (a.tracks[0].id, a.tracks[1].id);
    a = change(
        &a,
        json!([
            {"op":"tempo_point","beat":16,"bpm":120},
            {"op":"meter","beat":16,"numerator":3,"denominator":4},
            {"op":"midi_route","channel":3,"track":first},
            {"op":"midi_learn","channel":1,"cc":20,"track":first,"param":"tone"},
            {"op":"send","track":first,"target":second,"db":-7.5},
            {"op":"duck","track":second,"sidechain":{"source":a.tracks[2].id}},
            {"op":"patch","track":first,"patch":{"layer":"keys","mods":[{"source":"lfo","target":"tone","amount":0.2}]}},
            {"op":"plugin_rack","track":first,"plugins":[{"id":"a".repeat(64),"kind":"effect","name":"Echo","params":[{"id":4,"value":0.5}]}]}
        ]),
    );
    let sample = |name: &str| {
        std::sync::Arc::new(Sample {
            name: name.into(),
            sample_rate: 48_000,
            frames: vec![[0.; 2]; 8],
            disk: None,
        })
    };
    a.media = ["Take", "Dry"]
        .into_iter()
        .zip(9000..)
        .map(|(name, id)| Media {
            id,
            sample: sample(name),
        })
        .collect();
    let region = AudioRegion {
        source: 9000,
        print_end: Some(4),
        original: Some(StretchSource {
            source: 9001,
            print_end: Some(3),
            offset: 0.,
            seconds: 1.,
            speed: 1.,
            reverse: false,
            gain: 1.,
            fade_in: 0.1,
            fade_out: 0.1,
            fade_in_range: [0.1, 0.9],
            fade_out_range: [0.1, 0.9],
            linear_pitch: Some(1.),
        }),
        fade_in: 0.2,
        fade_out: 0.2,
        fade_in_range: [0.1, 0.9],
        fade_out_range: [0.1, 0.9],
        ..Default::default()
    };
    let lane = TakeLane {
        name: "Second".into(),
        origin: 0.,
        scale: 1.,
        seconds: 1.,
        audio: region,
    };
    let pick = TakePick {
        lane: 1,
        from: 0.,
        to: 1.,
    };
    a.tracks[0].print_source = Some(second);
    a.tracks[0].print_latency = Some(0.01);
    a.tracks[0].sample_source = Some(9000);
    a.tracks[0].patch.fx_graph = Some(cadence_grid::effect_presets().remove(0).1.into());
    a.tracks[0].clips.push(Clip {
        id: 9002,
        name: "Vocal".into(),
        audio: Some(region),
        takes: Some(std::sync::Arc::new(TakeStack {
            lanes: vec![lane],
            picks: vec![pick],
            blend: 0.01,
        })),
        ..Default::default()
    });
    let whole = json!(a);
    let mut leaves = BTreeMap::new();
    walk(&whole, String::new(), String::new(), &mut leaves);
    let mut tried = 0;
    for (kind, path) in &leaves {
        if kind.ends_with("/id") && !kind.contains("plugins") {
            continue;
        }
        let old = whole.pointer(path).unwrap();
        let options = match old {
            Value::Bool(on) => vec![json!(!on)],
            Value::Number(n) if n.is_u64() || n.is_i64() => {
                let n = n.as_i64().unwrap();
                vec![json!(n + 1), json!(n - 1), json!(n * 2)]
            }
            Value::Number(n) => vec![json!(n.as_f64().unwrap() + 0.01)],
            Value::String(s) => vec![
                json!(format!("{s}x")),
                json!("bass"),
                json!("pulse"),
                json!("delay"),
                json!("pan"),
                json!("velocity"),
                json!("instrument"),
                json!("pressure"),
                json!("highpass"),
                json!("bar"),
                json!("slide"),
                json!("right"),
            ],
            _ => vec![json!(1)],
        };
        let Some(b) = options.into_iter().filter(|v| v != old).find_map(|new| {
            let mut doc = whole.clone();
            *doc.pointer_mut(path).unwrap() = new;
            serde_json::from_value::<Project>(doc).ok()
        }) else {
            continue;
        };
        if a == b {
            continue;
        }
        tried += 1;
        let review = review(&a, &b);
        assert!(!review.changed.is_empty(), "{kind} went unnoticed");
        assert_eq!(
            review.changed,
            domains(&a, &b).into_iter().collect::<Vec<_>>(),
            "{kind}"
        );
        let detail = review.settings_total
            + review
                .clips
                .iter()
                .map(|c| c.changes.len() + c.rows_total)
                .sum::<usize>();
        assert!(detail > 0, "{kind} has no detail");
        assert!(review.lines.len() > 1, "{kind} has no line");
        let same = review
            .settings
            .iter()
            .flat_map(|s| &s.changes)
            .chain(&review.lines)
            .find(|text| {
                text.split_once(" → ").is_some_and(|(x, y)| {
                    let x = x.rsplit(' ').next();
                    x == Some(y) || x.is_some() && x == y.split(' ').next() && !y.contains('→')
                })
            });
        assert_eq!(same, None, "{kind}");
    }
    assert!(tried > 150, "{tried}");
}
