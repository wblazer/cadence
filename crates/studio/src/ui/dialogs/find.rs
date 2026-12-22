use super::*;
use rune::Key;

#[cfg(test)]
mod tests;

#[derive(Clone, Copy)]
enum Target {
    Open(Modal),
    Panel(Panel),
    Performance(Controller),
    Run(fn(&mut Studio)),
    Roll(fn(&mut Studio)),
    FocusNotes,
    FrameClip,
}

#[derive(Clone, Copy)]
enum Hit {
    Command(&'static Action),
    Track(u64),
    Clip(u64),
    Beat(f64),
}

struct Action {
    name: &'static str,
    shortcut: &'static str,
    keywords: &'static str,
    icon: &'static Icon,
    target: Target,
}

impl Action {
    fn label(&self, s: &Studio) -> &'static str {
        if matches!(self.target, Target::Open(Modal::Print)) {
            print::title(s)
        } else {
            self.name
        }
    }
}

const fn item(
    name: &'static str,
    shortcut: &'static str,
    keywords: &'static str,
    icon: &'static Icon,
    target: Target,
) -> Action {
    Action {
        name,
        shortcut,
        keywords,
        icon,
        target,
    }
}

const ACTIONS: &[Action] = &[
    item(
        "Add a track",
        "",
        "new instrument",
        &PLUS,
        Target::Open(Modal::AddTrack),
    ),
    item(
        "Choose a sound",
        "",
        "preset instrument library",
        &SOUND,
        Target::Open(Modal::Presets),
    ),
    item(
        "Browse samples · Import audio or MIDI",
        "",
        "open wav flac mp3 aiff ogg vorbis sample sampler file browser stems",
        &OPEN,
        Target::Open(Modal::Import),
    ),
    item(
        "Play & record",
        "Ctrl I",
        "audio input microphone midi keyboard capture",
        &MIC,
        Target::Open(Modal::Input),
    ),
    item(
        "Audio setup · Devices, channels & latency",
        "",
        "preferences settings buffer sound card microphone speakers headphones interface output input sample rate",
        &SOUND,
        Target::Open(Modal::AudioSetup),
    ),
    item(
        "Clip launcher",
        "",
        "perform scenes jam loop pads capture arrangement live",
        &GRID,
        Target::Run(Studio::open_launcher),
    ),
    item(
        "Punch & comp takes",
        "",
        "record loop passes audio crossfade performance",
        &MIC,
        Target::Run(Studio::open_takes),
    ),
    item(
        "Pan, scroll & zoom",
        "Middle-drag",
        "time tracks timeline navigation help arrangement move wheel mouse trackpad pinch",
        &HELP,
        Target::Open(Modal::Help),
    ),
    item(
        "Mixer",
        "",
        "master volume gain pan levels sends",
        &MIX,
        Target::Panel(Panel::Mix),
    ),
    item(
        "Route tracks · Bus, send or sidechain",
        "",
        "mixer routing group parallel return duck key compressor",
        &MIX,
        Target::Run(Studio::open_routing),
    ),
    item(
        "Print track to audio",
        "",
        "print track audio render in place freeze flatten bounce instrument grid plugins rack return to source unfreeze",
        &SOUND,
        Target::Open(Modal::Print),
    ),
    item(
        "Track effects",
        "",
        "insert fx reverb delay",
        &TUNE,
        Target::Run(|s| s.show_effects(s.selection.track)),
    ),
    item(
        "Plug-ins · CLAP & VST3",
        "",
        "external native instrument rack effects plugin plugins print audio vst",
        &TUNE,
        Target::Run(|s| {
            s.show_panel(Panel::Sound);
            s.ui.fx_master = false;
            s.ui.sound_page = crate::ui::SoundPage::Plugins;
        }),
    ),
    item(
        "Extensions · Cadenza",
        "",
        "script tools refresh custom notes midi",
        &EXTENSIONS,
        Target::Run(Studio::open_extensions),
    ),
    item(
        "Add a Cadenza tool",
        "",
        "extensions workshop drop paste copy clone script template",
        &EXTENSIONS,
        Target::Run(Studio::add_extension),
    ),
    item(
        "Tempo & meter",
        "",
        "bpm conductor changes ramp curve time signature map",
        &CLOCK,
        Target::Run(Studio::open_conductor),
    ),
    item(
        "Song settings",
        "",
        "tempo bpm swing length master click metronome",
        &TUNE,
        Target::Open(Modal::SongSettings),
    ),
    item(
        "Go to bar",
        "",
        "position jump pulse subdivision playhead seek",
        &HEAD,
        Target::Run(Studio::open_position),
    ),
    item(
        "Fit song / Back",
        "0",
        "arrangement timeline restore zoom pan scroll",
        &FIT,
        Target::Run(Studio::toggle_fit),
    ),
    item(
        "Zoom in on the song",
        "+",
        "arrangement timeline pan scroll",
        &PLUS,
        Target::Run(|s| s.zoom(0.5, 0.5)),
    ),
    item(
        "Zoom out of the song",
        "−",
        "arrangement timeline",
        &MINUS,
        Target::Run(|s| s.zoom(2., 0.5)),
    ),
    item(
        "Follow playhead",
        "\\",
        "return scroll",
        &HEAD,
        Target::Run(Studio::toggle_follow),
    ),
    item(
        "Show selected clip",
        "",
        "focus zoom selection",
        &FIT,
        Target::FrameClip,
    ),
    item(
        "Track settings",
        "",
        "rename color order move remove delete",
        &MIX,
        Target::Open(Modal::Track),
    ),
    item(
        "Clip tools",
        "",
        "transpose split reverse notes",
        &NOTES,
        Target::Open(Modal::Clip),
    ),
    item(
        "Arrange clips",
        "",
        "clip actions group cut loop split isolate repeat remove",
        &FORM,
        Target::Run(Studio::clip_actions),
    ),
    item(
        "Select all clips",
        "",
        "arrange timeline group",
        &NOTES,
        Target::Run(Studio::select_all_clips),
    ),
    item(
        "Select clips in loop",
        "",
        "range group",
        &REPEAT,
        Target::Run(Studio::select_loop_clips),
    ),
    item(
        "Toggle clip snap",
        "",
        "timing free grid",
        &ROLL,
        Target::Run(Studio::toggle_clip_snap),
    ),
    item(
        "Snap to grid",
        "",
        "quantize division timing",
        &ROLL,
        Target::Open(Modal::Snap),
    ),
    item(
        "Clip editor",
        "",
        "piano roll drum steps notes waveform audio",
        &NOTES,
        Target::Panel(Panel::Notes),
    ),
    item(
        "Piano roll guides",
        "",
        "notes ghost reference fold scale chords",
        &KEYS,
        Target::Roll(Studio::roll_guides),
    ),
    item(
        "Fit piano roll / restore zoom",
        "",
        "notes pitch time",
        &FIT,
        Target::Roll(Studio::fit_roll),
    ),
    item(
        "Fit selected notes",
        "",
        "piano roll zoom focus selection",
        &FIT,
        Target::FocusNotes,
    ),
    item(
        "Sound editor",
        "",
        "voice instrument synth modulation",
        &SOUND,
        Target::Panel(Panel::Sound),
    ),
    item(
        "Master effects",
        "",
        "fx insert mastering",
        &TUNE,
        Target::Run(|s| s.show_effects(None)),
    ),
    item(
        "Automation",
        "",
        "envelope curve lane track draw point line erase motion",
        &MOTION,
        Target::Panel(Panel::Automation),
    ),
    item(
        "Pitch bend · MIDI",
        "",
        "controller lane draw wheel curve performance",
        &MOTION,
        Target::Performance(Controller::Bend),
    ),
    item(
        "Modulation · CC1",
        "",
        "midi controller lane draw wheel curve performance",
        &MOTION,
        Target::Performance(Controller::Modulation),
    ),
    item(
        "Expression · CC11",
        "",
        "midi controller lane draw curve performance",
        &MOTION,
        Target::Performance(Controller::Expression),
    ),
    item(
        "Brightness · CC74",
        "",
        "midi controller lane draw curve performance timbre",
        &MOTION,
        Target::Performance(Controller::Brightness),
    ),
    item(
        "Channel pressure · MIDI",
        "",
        "controller lane draw curve performance aftertouch",
        &MOTION,
        Target::Performance(Controller::Pressure),
    ),
    item(
        "Instrument Grid",
        "Ctrl G",
        "modular patch synth",
        &GRID,
        Target::Run(|s| s.enter_grid(false)),
    ),
    item(
        "Effect Grid",
        "Ctrl Shift G",
        "modular patch fx",
        &GRID,
        Target::Run(|s| s.enter_grid(true)),
    ),
    item(
        "Chords",
        "Ctrl K",
        "harmony progression",
        &KEYS,
        Target::Open(Modal::Chords),
    ),
    item(
        "Form",
        "Ctrl F",
        "arrange sections repeat",
        &FORM,
        Target::Open(Modal::Form),
    ),
    item(
        "Ideas",
        "",
        "variation take",
        &MAGIC,
        Target::Open(Modal::Ideas),
    ),
    item(
        "Stretch & pitch",
        "",
        "fit loop audio bars beats tempo transpose semitones warp pins",
        &FIT,
        Target::Open(Modal::Stretch),
    ),
    item(
        "Melody",
        "Ctrl M",
        "pitch audio to midi notes",
        &NOTES,
        Target::Open(Modal::Melody),
    ),
    item(
        "MIDI input & output",
        "",
        "learn expression controller device keyboard ports routing channel thru panic",
        &KEYS,
        Target::Open(Modal::Midi),
    ),
    item(
        "Agent",
        "Ctrl Shift A",
        "connection mcp opencode",
        &AGENT,
        Target::Open(Modal::Agent),
    ),
    item(
        "History",
        "",
        "undo redo compare versions",
        &HISTORY,
        Target::Panel(Panel::History),
    ),
    item(
        "Open songbook",
        "Ctrl O",
        "files recovery projects apricot radio porch swing switchyard moth atlas six forty-six kite string",
        &OPEN,
        Target::Open(Modal::Songbook),
    ),
    item(
        "New blank song",
        "Ctrl N",
        "project",
        &PLUS,
        Target::Run(Studio::new_blank),
    ),
    item(
        "Save song as",
        "Ctrl Shift S",
        "copy file project",
        &SAVE,
        Target::Open(Modal::Save),
    ),
    item(
        "Save sound",
        "",
        "preset patch",
        &SAVE,
        Target::Open(Modal::SavePatch),
    ),
    item(
        "Export",
        "Ctrl E",
        "render bounce range loop selection custom clip exact tails wav flac stems midi",
        &EXPORT,
        Target::Open(Modal::Export),
    ),
    item(
        "Stop stuck notes",
        "",
        "panic all notes off silence",
        &STOP,
        Target::Run(|s| s.act(Command::Panic)),
    ),
    item(
        "Help & shortcuts",
        "?",
        "keyboard commands",
        &HELP,
        Target::Open(Modal::Help),
    ),
];

impl Studio {
    pub(in crate::ui) fn open_position(&mut self) {
        self.open(Modal::Find);
        if self.ui.modal != Some(Modal::Find) {
            return;
        }
        let text = self.timeline().stamp(self.song_beat());
        let len = text.len();
        self.ui.dialog.input = TextEdit::new(text);
        self.ui.dialog.input.set_selection(0, len);
        self.ui.dialog.position_only = true;
    }
}

fn position(p: &Project, query: &str) -> Option<f64> {
    let mut parts = query.strip_prefix("bar ").unwrap_or(query).split('.');
    let bar = parts.next()?.parse::<usize>().ok()?.checked_sub(1)?;
    if bar >= p.bars_until(p.length) {
        return None;
    }
    let pulse = parts
        .next()
        .unwrap_or("1")
        .parse::<u8>()
        .ok()?
        .checked_sub(1)?;
    let step = parts
        .next()
        .unwrap_or("1")
        .parse::<u8>()
        .ok()?
        .checked_sub(1)?;
    if step >= 4 || parts.next().is_some() {
        return None;
    }
    let measure = p.measure(p.bar_start(bar));
    let beat = measure.start + (f64::from(pulse) + f64::from(step) / 4.) * measure.pulse();
    (beat < measure.end.min(p.length)).then_some(beat)
}

fn matches(s: &Studio) -> Vec<Hit> {
    let query = s.ui.dialog.input.text.trim().to_lowercase();
    let mut hits = Vec::new();
    let p = s.project();
    if !query.is_empty()
        && let Some(beat) = position(s.timeline(), &query)
    {
        hits.push(Hit::Beat(beat));
    }
    if s.ui.dialog.position_only {
        return hits;
    }
    let terms: Vec<_> = query.split_whitespace().collect();
    match terms.as_slice() {
        ["track", number] if number.bytes().all(|c| c.is_ascii_digit()) => {
            return number
                .parse::<usize>()
                .ok()
                .and_then(|n| n.checked_sub(1))
                .and_then(|i| p.tracks.get(i))
                .map(|t| Hit::Track(t.id))
                .into_iter()
                .collect();
        }
        [kind @ ("track" | "clip"), number] if number.starts_with('#') => {
            if let Ok(id) = number[1..].parse() {
                if *kind == "track" && p.track(id).is_some() {
                    hits.push(Hit::Track(id));
                } else if *kind == "clip" && p.clip(id).is_some() {
                    hits.push(Hit::Clip(id));
                }
            }
            return hits;
        }
        _ => {}
    }
    let mut related = Vec::new();
    let midi = s.clip().is_some_and(|c| c.audio.is_none());
    let roll = s.selection.panel == Panel::Notes && !s.using_steps() && midi;
    for item in ACTIONS {
        if (matches!(item.target, Target::Roll(_)) && !roll)
            || (matches!(item.target, Target::Performance(_)) && !midi)
            || (matches!(item.target, Target::FocusNotes)
                && (!roll || s.selection.notes.is_empty()))
        {
            continue;
        }
        if matches!(item.target, Target::Open(Modal::Melody | Modal::Stretch)) && !s.audio_clip() {
            continue;
        }
        if matches!(item.target, Target::FrameClip | Target::Open(Modal::Clip))
            && s.selection.clip.is_none()
        {
            continue;
        }
        let label = item.label(s).to_lowercase();
        if terms.iter().all(|q| label.contains(q)) {
            hits.push(Hit::Command(item));
        } else if terms.iter().all(|q| {
            label.contains(q)
                || if *q == "pan" {
                    item.keywords.split_whitespace().any(|word| word == "pan")
                } else {
                    item.keywords.contains(q)
                }
        }) {
            related.push(Hit::Command(item));
        }
    }
    if !terms.is_empty() {
        for t in &p.tracks {
            let track = t.name.to_lowercase();
            if terms.iter().all(|q| *q == "track" || track.contains(q)) {
                hits.push(Hit::Track(t.id));
            }
            for clip in &t.clips {
                let name = clip.name.to_lowercase();
                if terms
                    .iter()
                    .all(|q| *q == "clip" || name.contains(q) || track.contains(q))
                {
                    hits.push(Hit::Clip(clip.id));
                }
            }
        }
    }
    hits.extend(related);
    hits
}

fn activate(s: &mut Studio, target: Hit) {
    s.dismiss();
    match target {
        Hit::Command(action) => match action.target {
            Target::Open(m) => s.open(m),
            Target::Panel(p) => s.show_panel(p),
            Target::Performance(cc) => s.show_performance(cc),
            Target::Run(f) | Target::Roll(f) => f(s),
            Target::FocusNotes => s.focus_notes(),
            Target::FrameClip => {
                if let Some(id) = s.selection.clip {
                    activate(s, Hit::Clip(id));
                }
            }
        },
        Hit::Track(id) => {
            if s.select(Some(id), None, None, Some(Panel::Notes)).is_ok() {
                s.ui.focus_clip(s.session.project(), &s.selection);
            }
        }
        Hit::Clip(id) => {
            if s.select(None, Some(id), Some(Vec::new()), Some(Panel::Notes))
                .is_ok()
            {
                s.ui.focus_clip(s.session.project(), &s.selection);
                if let Some(clip) = s.clip() {
                    let (start, span) = (clip.start, clip.length);
                    let length = s.timeline().length;
                    s.ui.beats = (span * 1.25).clamp(0.25, length);
                    s.ui.start = (start - span * 0.125).clamp(0., length - s.ui.beats);
                    s.ui.follow = false;
                    s.ui.clip_focus = true;
                }
            }
        }
        Hit::Beat(beat) => {
            s.act(Command::Seek { beat });
            if s.selection.panel == Panel::Grid {
                s.show_panel(Panel::Notes);
            }
            s.follow_playhead();
        }
    }
}

#[derive(Default, Clone, Copy)]
pub(super) struct Selection {
    revision: u64,
    index: usize,
    first: usize,
    wheel: f32,
}

fn selection(s: &Studio) -> Selection {
    let d = &s.ui.dialog;
    let revision = d.input.content_revision();
    if d.search.revision == revision {
        d.search
    } else {
        Selection {
            revision,
            ..Default::default()
        }
    }
}

fn move_by(s: &mut Studio, delta: isize, len: usize, rows: usize) {
    let mut pick = selection(s);
    pick.index = pick
        .index
        .saturating_add_signed(delta)
        .min(len.saturating_sub(1));
    pick.first = pick
        .first
        .clamp((pick.index + 1).saturating_sub(rows), pick.index);
    s.ui.dialog.search = pick;
}

pub(super) fn view(s: &Studio, w: f32, h: f32) -> El {
    let results = matches(s);
    let len = results.len();
    let rows = ((h - 235.) / 40.).floor().clamp(3., 10.) as usize;
    let pick = selection(s);
    let selected = pick.index.min(len.saturating_sub(1));
    let first = pick.first.clamp(
        (selected + 1).saturating_sub(rows),
        len.saturating_sub(rows),
    );
    let position_only = s.ui.dialog.position_only;
    let prompt = if position_only {
        "Bar.pulse.subdivision"
    } else {
        "Command, track, clip or bar.pulse…"
    };
    let input = text_input(&s.ui.dialog.input, TextStyle::new(15., 520.))
        .key("find-input")
        .label(prompt)
        .placeholder(prompt, dim())
        .single_line()
        .autofocus()
        .color(main())
        .fill(base())
        .radius(7.)
        .focus_ring(1.5, 0., accent())
        .padding(11.)
        .size(w, 41.)
        .on_edit(|s: &mut Studio| &mut s.ui.dialog.input)
        .on_key_preview(move |s: &mut Studio, k, _| {
            let delta = match k.key {
                Key::Down => 1,
                Key::Up => -1,
                Key::PageDown => rows as isize,
                Key::PageUp => -(rows as isize),
                _ => return false,
            };
            move_by(s, delta, len, rows);
            true
        })
        .on_submit(|s: &mut Studio, _| {
            if let Some(&result) = matches(s).get(selection(s).index) {
                activate(s, result);
            }
        });
    let mut list = col().w(w).gap(2.).on_wheel(move |s: &mut Studio, e, tx| {
        tx.instant();
        let mut pick = selection(s);
        pick.wheel -= e.ticks.unwrap_or(e.dy / 40.);
        let steps = pick.wheel.trunc() as isize;
        pick.wheel -= steps as f32;
        if steps != 0 && len > 0 {
            pick.first = first
                .saturating_add_signed(steps)
                .min(len.saturating_sub(rows));
            pick.index = selected.saturating_add_signed(steps).min(len - 1);
        }
        s.ui.dialog.search = pick;
        true
    });
    for (i, &result) in results.iter().enumerate().skip(first).take(rows) {
        let p = s.project();
        let (name, detail, icon, color) = match result {
            Hit::Track(id) => {
                let Some((i, t)) = p.tracks.iter().enumerate().find(|(_, t)| t.id == id) else {
                    continue;
                };
                (
                    t.name.clone(),
                    format!("Track {} · #{id}", i + 1),
                    &MIX,
                    lane(t.color),
                )
            }
            Hit::Clip(id) => {
                let Some((t, clip)) = p.clip(id) else {
                    continue;
                };
                (
                    clip.name.clone(),
                    format!("{} · #{id} · {}", p.stamp(clip.start), t.name),
                    &NOTES,
                    lane(t.color),
                )
            }
            Hit::Beat(beat) => (
                format!("Go to {}", s.timeline().stamp(beat)),
                "Playhead".to_owned(),
                &HEAD,
                accent(),
            ),
            Hit::Command(action) => (
                action.label(s).to_owned(),
                action.shortcut.to_owned(),
                action.icon,
                sub(),
            ),
        };
        let active = i == selected;
        let fg = if active { main() } else { sub() };
        list = list.child(
            action(format!("find-{i}"), &format!("{name}  {detail}"), w, 38.)
                .fill(if active {
                    accent().alpha(0.13)
                } else {
                    clear()
                })
                .px(11.)
                .gap(10.)
                .child(glyph(icon, 16., if active { accent() } else { color }))
                .child(txt(name, 13.5, 600., fg).max_w(w * 0.56))
                .child(el().grow(1.))
                .child(label(detail, 11.5, sub()).max_w(w * 0.28))
                .on_press(move |s: &mut Studio| activate(s, result)),
        );
    }
    if position_only {
        let bars = s.timeline().bars_until(s.timeline().length);
        let tip = format!("Bars 1–{bars} · Type a bar or bar.pulse.subdivision, e.g. 1.2.3");
        return body(w).child(input).child(list).child(info(&tip, w));
    }
    if len == 0 {
        return body(w).child(input).child(info(
            "No matches. Try “Mixer”, “track 2”, an ID like “clip #25” or a bar like 3.2.",
            w,
        ));
    }
    let guide = line_of(w)
        .child(label(
            "↑ ↓  Browse    ·    Enter  Open    ·    Esc  Close",
            11.5,
            sub(),
        ))
        .child(el().grow(1.))
        .child(label(format!("{} / {len}", selected + 1), 11.5, dim()));
    body(w).child(input).child(list).child(guide)
}
