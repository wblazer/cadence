use super::*;
use cadence_core::{Conductor, MeterPoint, TempoPoint};

const TAG: &[u8] = b"\x7dCadenceTime:1:";

#[derive(Default, PartialEq)]
struct Map {
    tempos: BTreeMap<u32, u32>,
    meters: BTreeMap<u32, (u8, u8)>,
}

fn micros(bpm: f64) -> u32 {
    (60_000_000. / bpm).round() as u32
}

impl Map {
    fn encode(p: &Project) -> Self {
        let mut map = Map::default();
        map.tempos.insert(0, micros(p.bpm));
        map.meters.insert(0, (4, 2));
        for meter in p.conductor.meters() {
            map.meters.insert(
                tick(meter.beat),
                (meter.numerator, meter.denominator.trailing_zeros() as u8),
            );
        }
        let mut last = 0;
        let mut bpm = p.bpm;
        for point in p.conductor.tempos() {
            let end = tick(point.beat);
            if point.ramp && end > last && bpm != point.bpm {
                let span = f64::from(end - last) / TPQ as f64;
                let slope = (point.bpm - bpm).abs() / span;
                let curvature = 60. * slope / bpm.min(point.bpm).powi(2);
                let step = ((0.0008 / curvature).sqrt() * TPQ as f64).floor() as u32;
                let mut cursor = last + 1;
                let first = last as f64 / TPQ as f64;
                let mut residual = p.seconds_between(first, cursor as f64 / TPQ as f64) * 1e6
                    - micros(bpm) as f64 / TPQ as f64;
                while cursor < end {
                    let next = cursor.saturating_add(step.max(1)).min(end);
                    let a = cursor as f64 / TPQ as f64;
                    let b = next as f64 / TPQ as f64;
                    let us = p.seconds_between(a, b) * 1e6 + residual;
                    let tempo = (us / (b - a)).round().clamp(200000., 2000000.) as u32;
                    residual = us - tempo as f64 * (b - a);
                    map.tempos.insert(cursor, tempo);
                    cursor = next;
                }
            }
            map.tempos.insert(end, micros(point.bpm));
            bpm = point.bpm;
            last = end;
        }
        map
    }
}

pub(super) fn native(p: &Project) -> Result<Vec<u8>> {
    let mut data = vec![];
    if !p.conductor.is_empty() {
        data.extend_from_slice(TAG);
        serde_json::to_writer(&mut data, &(p.bpm, &p.conductor))?;
    }
    Ok(data)
}

pub(super) fn track<'a>(p: &'a Project, native: &'a [u8]) -> Vec<TrackEvent<'a>> {
    let map = Map::encode(p);
    let mut events = vec![(0, MetaMessage::TrackName(p.name.as_bytes()))];
    for (at, tempo) in map.tempos {
        events.push((at, MetaMessage::Tempo(tempo.into())));
    }
    for (at, (numerator, power)) in map.meters {
        let clocks = (96u8 >> power).max(1);
        events.push((at, MetaMessage::TimeSignature(numerator, power, clocks, 8)));
    }
    if !native.is_empty() {
        events.push((0, MetaMessage::SequencerSpecific(native)));
    }
    events.push((tick(p.length), MetaMessage::EndOfTrack));
    events.sort_by_key(|e| e.0);
    let mut last = 0;
    events
        .into_iter()
        .map(|(at, event)| {
            let delta = at - last;
            last = at;
            TrackEvent {
                delta: delta.into(),
                kind: TrackEventKind::Meta(event),
            }
        })
        .collect()
}

pub(super) fn import(song: &mut Project, smf: &Smf<'_>, tpq: f64) -> Result<Option<f64>> {
    let mut map = Map::default();
    let mut native = None;
    for track in &smf.tracks {
        let mut tick = 0u32;
        for event in track {
            tick = tick
                .checked_add(event.delta.as_int())
                .context("MIDI time overflow")?;
            ensure!(
                tick as f64 / tpq <= MAX_BEATS + 0.01,
                "MIDI file exceeds song limit"
            );
            match event.kind {
                TrackEventKind::Meta(MetaMessage::Tempo(value)) => {
                    map.tempos.insert(tick, value.as_int());
                }
                TrackEventKind::Meta(MetaMessage::TimeSignature(n, power, _, _)) => {
                    map.meters.insert(tick, (n, power));
                }
                TrackEventKind::Meta(MetaMessage::SequencerSpecific(bytes))
                    if bytes.starts_with(TAG) =>
                {
                    native = Some(&bytes[TAG.len()..]);
                }
                _ => (),
            }
        }
    }
    if map.tempos.is_empty() && map.meters.is_empty() {
        return Ok(None);
    }
    let last = map
        .tempos
        .keys()
        .chain(map.meters.keys())
        .max()
        .copied()
        .unwrap_or(0);
    let end = last as f64 / tpq;
    if tpq == TPQ as f64
        && let Some(bytes) = native
        && let Ok((bpm, conductor)) = serde_json::from_slice::<(f64, Conductor)>(bytes)
        && (30. ..=300.).contains(&bpm)
    {
        let candidate = Project {
            bpm,
            conductor,
            ..Project::default()
        };
        if Map::encode(&candidate) == map {
            let end = candidate
                .conductor
                .tempos()
                .last()
                .map_or(0., |p| p.beat)
                .max(candidate.conductor.meters().last().map_or(0., |p| p.beat));
            song.bpm = bpm;
            song.conductor = candidate.conductor;
            return Ok(Some(end));
        }
    }
    let mut tempos = vec![];
    let mut meters = vec![];
    song.bpm = 120.;
    for (tick, us) in map.tempos {
        let bpm = 60_000_000. / us as f64;
        ensure!(
            (30. ..=300.).contains(&bpm),
            "MIDI tempo at tick {tick} is outside 30–300 BPM"
        );
        if tick == 0 {
            song.bpm = bpm;
        } else {
            tempos.push(TempoPoint {
                beat: tick as f64 / tpq,
                bpm,
                ramp: false,
            });
        }
    }
    for (tick, (numerator, power)) in map.meters {
        if (tick, numerator, power) != (0, 4, 2) {
            let denominator = 1u8
                .checked_shl(u32::from(power))
                .context("MIDI meter denominator exceeds 128")?;
            meters.push(MeterPoint {
                beat: tick as f64 / tpq,
                numerator,
                denominator,
            });
        }
    }
    song.conductor = Conductor::new(tempos, meters)?;
    Ok(Some(end))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn ramps_survive_native_round_trip_and_work_in_standard_readers() {
        let p = Project::blank("Borrowed time");
        let edits: Vec<cadence_core::Edit> = serde_json::from_value(json!([
            {"op":"tempo","bpm":120},
            {"op":"tempo_point","beat":8,"bpm":64,"ramp":true},
            {"op":"tempo_point","beat":12,"bpm":131.25},
            {"op":"tempo_point","beat":16,"bpm":210,"ramp":true},
            {"op":"meter","beat":0,"numerator":7,"denominator":8},
            {"op":"meter","beat":10.5,"numerator":3,"denominator":4},
            {"op":"add_notes","clip":2,"notes":[{"start":8,"length":2,"pitch":64}]}
        ]))
        .unwrap();
        let project = p.apply(&edits, p.next_id(), &[]).unwrap().project;
        let mut bytes = vec![];
        write(&project, &mut bytes).unwrap();
        let (reopened, first) = read(&p, &bytes, 0., p.next_id()).unwrap();
        assert_eq!(reopened.bpm, project.bpm);
        assert_eq!(reopened.conductor, project.conductor);
        assert_eq!(reopened.track(first).unwrap().clips[0].notes[0].start, 8.);

        let mut smf = Smf::parse(&bytes).unwrap();
        smf.tracks[0].retain(|event| {
            !matches!(
                event.kind,
                TrackEventKind::Meta(MetaMessage::SequencerSpecific(_))
            )
        });
        let mut external = p.clone();
        import(&mut external, &smf, TPQ as f64).unwrap();
        assert_eq!(external.bpm, 120.);
        assert_eq!(external.conductor.meters(), project.conductor.meters());
        assert!(external.conductor.tempos().len() > 10);
        let mut worst = 0f64;
        for tick in 0..=16 * TPQ {
            let beat = tick as f64 / TPQ as f64;
            worst = worst.max((project.seconds_at(beat) - external.seconds_at(beat)).abs());
        }
        assert!(worst < 0.00011, "MIDI ramp timing error: {worst} s");
        let mut edited = Smf::parse(&bytes).unwrap();
        edited.tracks[0][1].kind = TrackEventKind::Meta(MetaMessage::Tempo(600000.into()));
        import(&mut external, &edited, TPQ as f64).unwrap();
        assert_eq!(external.bpm, 100.);
        assert_ne!(external.conductor, project.conductor);
    }

    #[test]
    fn metadata_on_multiple_tracks_and_nonstandard_ppqn_respect_tick_order() {
        let meta = |ticks: u32, m| TrackEvent {
            delta: ticks.into(),
            kind: TrackEventKind::Meta(m),
        };
        let mut smf = Smf::new(Header::new(Format::Parallel, Timing::Metrical(480.into())));
        smf.tracks.push(vec![
            meta(720, MetaMessage::TimeSignature(5, 3, 12, 8)),
            meta(480, MetaMessage::Tempo(400000.into())),
            meta(0, MetaMessage::EndOfTrack),
        ]);
        smf.tracks.push(vec![
            meta(240, MetaMessage::Tempo(1000000.into())),
            meta(1440, MetaMessage::TimeSignature(11, 4, 6, 8)),
            meta(0, MetaMessage::EndOfTrack),
        ]);
        let mut bytes = vec![];
        smf.write_std(&mut bytes).unwrap();
        let p = Project::blank("Start");
        let (song, _) = read(&p, &bytes, 0., p.next_id()).unwrap();
        assert_eq!(song.bpm, 120.);
        assert_eq!(song.bpm_at(0.5), 60.);
        assert_eq!(song.bpm_at(2.5), 150.);
        assert_eq!(song.measure(1.5).numerator, 5);
        assert_eq!(song.measure(3.5).denominator, 16);
        assert_eq!(song.measure(3.5).index, 2);
    }
}
