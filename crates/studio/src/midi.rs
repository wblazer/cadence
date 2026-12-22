use anyhow::{Context, Result, bail, ensure};
use cadence_core::{
    Clip, ExportSpan, Instrument, MAX_BEATS, MAX_CLIPS, MAX_NOTES, Note, Patch, Project, Track,
};
use midly::{Format, Header, MetaMessage, MidiMessage, Smf, Timing, TrackEvent, TrackEventKind};
use std::collections::{BTreeMap, HashMap, VecDeque};

mod conductor;
mod expression;
#[cfg(test)]
mod range_tests;
pub(crate) use expression::{changes, performance};

const TPQ: u32 = 960;

fn program(i: Instrument) -> u8 {
    match i {
        Instrument::Keys => 4,
        Instrument::Bass => 33,
        Instrument::Sub => 38,
        Instrument::Pluck => 25,
        Instrument::Pad => 89,
        Instrument::Lead => 80,
        Instrument::Bell => 10,
        Instrument::Synth => 81,
        Instrument::Kit | Instrument::Sampler => 0,
    }
}

fn sound(p: u8, channel: u8) -> Instrument {
    if channel == 9 {
        return Instrument::Kit;
    }
    match p {
        8..=15 => Instrument::Bell,
        24..=31 | 104..=111 => Instrument::Pluck,
        32..=37 => Instrument::Bass,
        38..=39 => Instrument::Sub,
        40..=55 | 88..=103 => Instrument::Pad,
        56..=80 => Instrument::Lead,
        81..=87 => Instrument::Synth,
        _ => Instrument::Keys,
    }
}

pub(crate) fn tick(beat: f64) -> u32 {
    (beat * TPQ as f64).round() as u32
}

fn export_notes(track: &Track) -> impl Iterator<Item = (f64, &Note)> {
    track.clips.iter().filter(|c| !c.muted).flat_map(|c| {
        c.notes
            .iter()
            .filter(|n| n.velocity > 0.)
            .map(move |n| (c.start + n.start, n))
    })
}

#[cfg(test)]
pub fn has_export_notes(project: &Project) -> bool {
    has_notes_in(project, ExportSpan::song(project))
}

pub fn has_notes_in(project: &Project, span: ExportSpan) -> bool {
    project
        .audible_parts()
        .any(|t| export_notes(t).any(|(beat, n)| beat < span.end && beat + n.length > span.start))
}

#[cfg(test)]
pub fn write(project: &Project, out: impl std::io::Write) -> Result<()> {
    write_span(project, ExportSpan::song(project), out)
}

pub fn write_span(project: &Project, span: ExportSpan, out: impl std::io::Write) -> Result<()> {
    project.validate()?;
    let cropped = span != ExportSpan::song(project);
    let window = cropped.then(|| span.clock(project)).transpose()?;
    let clock = window.as_ref().unwrap_or(project);
    let length = tick(clock.length);
    ensure!(length > 0, "Select at least one MIDI tick (1/960 beat).");
    let mut smf = Smf::new(Header::new(
        Format::Parallel,
        Timing::Metrical((TPQ as u16).into()),
    ));
    let native = conductor::native(clock)?;
    smf.tracks.push(conductor::track(clock, &native));
    let mut melodic = 0u8;
    for t in project.audible_parts() {
        ensure!(
            smf.tracks.len() < u16::MAX as usize,
            "MIDI files can contain at most 65535 tracks including tempo. Solo fewer tracks."
        );
        let channel = if t.patch.instrument == Instrument::Kit {
            9
        } else {
            let ch = melodic;
            melodic = (melodic + 1) % 15;
            ch + u8::from(ch >= 9)
        };
        let mut out_track = vec![
            TrackEvent {
                delta: 0.into(),
                kind: TrackEventKind::Meta(MetaMessage::TrackName(t.name.as_bytes())),
            },
            TrackEvent {
                delta: 0.into(),
                kind: TrackEventKind::Midi {
                    channel: channel.into(),
                    message: MidiMessage::ProgramChange {
                        program: program(t.patch.instrument).into(),
                    },
                },
            },
        ];
        let mut events = Vec::new();
        for (beat, n) in export_notes(t) {
            let off = beat + n.length;
            if cropped && (beat >= span.end || off <= span.start) {
                continue;
            }
            let mut start = tick((beat - span.start).max(0.));
            let mut end = tick(off - span.start);
            if cropped {
                start = start.min(length - 1);
                end = end.min(length);
            }
            let end = end.max(start + 1);
            let velocity = (n.velocity * 127.).round().clamp(1., 127.) as u8;
            events.push((
                start,
                2,
                n.pitch,
                velocity,
                MidiMessage::NoteOn {
                    key: n.pitch.into(),
                    vel: velocity.into(),
                },
            ));
            events.push((
                end,
                0,
                n.pitch,
                0,
                MidiMessage::NoteOff {
                    key: n.pitch.into(),
                    vel: 0.into(),
                },
            ));
        }
        let mut previous = Default::default();
        let mut change = |at, state| {
            changes(previous, state, |message| {
                events.push((at, 1, 0, 0, message))
            });
            previous = state;
        };
        let points = performance(t);
        if cropped {
            let i = points.partition_point(|(beat, _)| *beat <= span.start);
            if i > 0 {
                change(0, points[i - 1].1);
            }
            for &(beat, state) in points[i..].iter().take_while(|(beat, _)| *beat < span.end) {
                change(tick(beat - span.start).min(length - 1), state);
            }
            change(length, Default::default());
        } else {
            for (beat, state) in points {
                change(tick(beat), state);
            }
        }
        events.sort_by_key(|(at, order, pitch, velocity, _)| (*at, *order, *pitch, *velocity));
        let mut last = 0;
        for (at, _, _, _, message) in events {
            out_track.push(TrackEvent {
                delta: (at - last).into(),
                kind: TrackEventKind::Midi {
                    channel: channel.into(),
                    message,
                },
            });
            last = at;
        }
        out_track.push(TrackEvent {
            delta: length.saturating_sub(last).into(),
            kind: TrackEventKind::Meta(MetaMessage::EndOfTrack),
        });
        smf.tracks.push(out_track);
    }
    smf.write_std(out)?;
    Ok(())
}

#[derive(Default)]
struct Part {
    program: u8,
    held: HashMap<u8, VecDeque<(u64, u8)>>,
    notes: Vec<Note>,
    performance: Vec<cadence_core::PerformancePoint>,
    pedal: bool,
    sustained: Vec<usize>,
}

impl Part {
    fn release(&mut self, key: u8, tick: u64, tpq: f64) {
        if let Some((start, vel)) = self.held.entry(key).or_default().pop_front() {
            if self.pedal {
                self.sustained.push(self.notes.len());
            }
            self.notes.push(Note {
                id: 0,
                start: start as f64 / tpq,
                length: (tick - start).max(1) as f64 / tpq,
                pitch: key,
                velocity: vel as f32 / 127.,
            });
        }
    }
}

pub fn read(project: &Project, bytes: &[u8], beat: f64, mut id: u64) -> Result<(Project, u64)> {
    ensure!(bytes.len() <= 16 * 1024 * 1024, "MIDI file exceeds 16 MiB");
    let smf = Smf::parse(bytes).context("Invalid MIDI file")?;
    ensure!(
        smf.header.format != Format::Sequential,
        "Use MIDI type 0 or 1"
    );
    let Timing::Metrical(tpq) = smf.header.timing else {
        bail!("SMPTE timecode is not supported")
    };
    let tpq = f64::from(tpq.as_int());
    ensure!(tpq > 0., "MIDI file has no tick resolution");
    let mut song = project.clone();
    let mut first = None;
    let mut note_count = project.note_count();
    let mut clip_count = project.clip_count();
    let fresh = note_count == 0 && project.media.is_empty();
    let mut last = beat;
    if fresh
        && beat == 0.
        && project.conductor.is_empty()
        && let Some(end) = conductor::import(&mut song, &smf, tpq)?
    {
        last = last.max(end);
        song.extend_to(last);
        first = song.tracks.first().map(|t| t.id);
    }
    for track in smf.tracks {
        let mut tick = 0u64;
        let mut title = String::new();
        let mut parts: BTreeMap<u8, Part> = BTreeMap::new();
        for event in track {
            tick += u64::from(event.delta.as_int());
            ensure!(
                tick as f64 / tpq + beat <= MAX_BEATS + 0.01,
                "MIDI file exceeds song limit"
            );
            match event.kind {
                TrackEventKind::Meta(MetaMessage::TrackName(name)) => {
                    title = String::from_utf8_lossy(name)
                        .trim()
                        .chars()
                        .filter(|c| !c.is_control())
                        .take(52)
                        .collect();
                }
                TrackEventKind::Midi { channel, message } => {
                    let part = parts.entry(channel.as_int()).or_default();
                    match message {
                        MidiMessage::NoteOn { key, vel } if vel.as_int() > 0 => {
                            note_count += 1;
                            ensure!(note_count <= MAX_NOTES, "MIDI file contains too many notes");
                            part.held
                                .entry(key.as_int())
                                .or_default()
                                .push_back((tick, vel.as_int()));
                        }
                        MidiMessage::NoteOff { key, .. } | MidiMessage::NoteOn { key, .. } => {
                            part.release(key.as_int(), tick, tpq)
                        }
                        MidiMessage::ProgramChange { program } => part.program = program.as_int(),
                        _ => part.control(message, tick, tpq),
                    }
                }
                _ => (),
            }
        }
        for (ch, mut part) in parts {
            part.lift(tick, tpq);
            for key in part.held.keys().copied().collect::<Vec<_>>() {
                while !part.held[&key].is_empty() {
                    part.release(key, tick, tpq);
                }
            }
            if part.notes.is_empty() {
                continue;
            }
            clip_count += 1;
            ensure!(
                clip_count <= MAX_CLIPS,
                "MIDI parts would exceed {MAX_CLIPS} clips. Import fewer parts."
            );
            part.notes
                .sort_by(|a, b| a.start.total_cmp(&b.start).then(a.pitch.cmp(&b.pitch)));
            let instrument = sound(part.program, ch);
            let name = if title.is_empty() {
                format!("{} MIDI", instrument.name())
            } else {
                title.clone()
            };
            let track_id = id;
            if first.is_none_or(|id| project.track(id).is_some()) {
                first = Some(track_id);
            }
            id += 2;
            let mut end = 0f64;
            for n in &mut part.notes {
                n.id = id;
                id += 1;
                n.length = n.length.max(cadence_core::MIN_BEAT);
                end = end.max(n.start + n.length);
            }
            let length = song.bar_start(song.bars_until(beat + end)).min(MAX_BEATS) - beat;
            song.tracks.push(Track {
                id: track_id,
                name: name.clone(),
                color: (song.tracks.len() % cadence_core::COLOR_COUNT as usize) as u8,
                patch: Patch {
                    instrument,
                    ..Default::default()
                },
                clips: vec![Clip {
                    id: track_id + 1,
                    name,
                    start: beat,
                    length,
                    muted: false,
                    audio: None,
                    performance: part
                        .performance
                        .into_iter()
                        .filter(|p| p.beat < length)
                        .collect(),
                    takes: None,
                    notes: part.notes,
                }],
                ..Default::default()
            });
            last = last.max(beat + length);
            song.extend_to(last);
        }
    }
    if fresh && project.loop_start == 0. && project.loop_end == 16. && last > 16. {
        song.loop_end = last;
    }
    song.validate()?;
    Ok((song, first.context("MIDI file has no playable notes")?))
}

#[test]
fn soloed_buses_export_sources_not_sidechain_keys() {
    let mut p = Project::blank("Routed MIDI");
    p.tracks[0].clips[0].notes.push(Note {
        id: 3,
        pitch: 63,
        velocity: 1.,
        start: 1.,
        length: 1.,
    });
    p.tracks[0].routing.output = Some(4);
    p.tracks.push(Track {
        id: 4,
        solo: true,
        ..Default::default()
    });
    p.tracks.push(Track {
        id: 5,
        clips: vec![Clip {
            id: 6,
            notes: vec![Note {
                id: 7,
                pitch: 41,
                velocity: 1.,
                start: 1.,
                length: 1.,
            }],
            ..p.tracks[0].clips[0].clone()
        }],
        ..Default::default()
    });
    p.tracks[1].routing.duck = Some(cadence_core::Ducker {
        source: 5,
        ..Default::default()
    });
    assert!(has_export_notes(&p));
    let mut bytes = Vec::new();
    write(&p, &mut bytes).unwrap();
    let notes: Vec<_> = Smf::parse(&bytes)
        .unwrap()
        .tracks
        .into_iter()
        .flatten()
        .filter_map(|event| match event.kind {
            TrackEventKind::Midi {
                message: MidiMessage::NoteOn { key, .. },
                ..
            } => Some(key.as_int()),
            _ => None,
        })
        .collect();
    assert_eq!(notes, [63]);
}

#[test]
fn hundreds_of_melodic_parts_round_trip_in_order_without_channel_overflow() {
    let mut p = Project::blank("Sections");
    p.tracks[0].clips[0].notes.push(Note {
        id: 0,
        start: 0.25,
        length: 1.,
        pitch: 60,
        velocity: 1.,
    });
    p.tracks = vec![p.tracks[0].clone(); 513];
    for (i, t) in p.tracks.iter_mut().enumerate() {
        t.name = format!("Soloist {}", i + 1);
        t.clips[0].notes[0].pitch = 48 + (i % 36) as u8;
    }
    p.number_objects();
    let mut midi = Vec::new();
    write(&p, &mut midi).unwrap();
    let (q, first) = read(&Project::default(), &midi, 0., 1).unwrap();
    assert_eq!(first, 1);
    assert_eq!(q.tracks.len(), 513);
    for (i, (a, b)) in p.tracks.iter().zip(&q.tracks).enumerate() {
        assert_eq!(b.name, a.name);
        assert_eq!(b.color, (i % 10) as u8);
        assert_ne!(b.patch.instrument, Instrument::Kit);
        assert_eq!(b.clips[0].notes, a.clips[0].notes);
    }
}

#[test]
fn export_hint_matches_the_note_events_written_to_midi() {
    fn check(project: &Project, expect_notes: bool) {
        let mut bytes = Vec::new();
        write(project, &mut bytes).unwrap();
        let file = Smf::parse(&bytes).unwrap();
        let has_note_on = file.tracks.iter().flatten().any(|e| {
            matches!(
                e.kind,
                TrackEventKind::Midi { message: MidiMessage::NoteOn { vel, .. }, .. } if vel > 0
            )
        });
        assert_eq!(has_note_on, expect_notes);
        assert_eq!(has_export_notes(project), has_note_on);
    }
    let mut p = Project::blank("MIDI check");
    check(&p, false);
    p.tracks[0].clips[0].notes.push(Note {
        id: 3,
        start: 0.25,
        length: 1.,
        pitch: 60,
        velocity: 0.,
    });
    check(&p, false);
    p.tracks[0].clips[0].notes[0].velocity = 1.;
    check(&p, true);
    p.tracks[0].clips[0].muted = true;
    check(&p, false);
    p.tracks[0].clips[0].muted = false;
    p.tracks.push(Track {
        id: 4,
        solo: true,
        ..Default::default()
    });
    check(&p, false);
    p.tracks[0].solo = true;
    check(&p, true);
    p.tracks[0].muted = true;
    check(&p, false);
}
