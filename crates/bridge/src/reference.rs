use anyhow::Result;
use cadence_core::{Effect, EffectKind};
use serde_json::{Value, json};

pub fn effects() -> Result<Value> {
    use EffectKind::*;
    let mut processors = Vec::new();
    for &kind in EffectKind::ALL {
        let effect = Effect::new(kind);
        let defaults: Value = serde_json::from_slice(&serde_json::to_vec(&effect)?)?;
        let controls = match kind {
            Drive => ["saturation", "low-pass", "symmetry (0.5 centered)"],
            Filter => ["resonance", "cutoff", "low / band / high-pass"],
            Chorus => ["depth", "delay center", "rate"],
            Delay => ["feedback", "damping cutoff", "rhythmic division"],
            Reverb => ["diffusion + wet level", "damping cutoff", "decay"],
            Compressor => ["compression + makeup", "attack", "release"],
            BellEq => [
                "gain −15..+15 dB",
                "frequency 30×2^(9t) Hz",
                "Q 0.25×2^(5u)",
            ],
            LowCut => ["Q 0.5×2^(2a)", "cutoff 20×2^(7t) Hz", "slope 12→24 dB/oct"],
            Tape => ["drive 0..18 dB", "roll-off 4000×2^(2t) Hz", "wow 0..3 ms"],
            Pump => [
                "duck 0..24 dB",
                "recovery gradual→fast",
                "cycle ¼,½,1,2,4 beats",
            ],
            AutoPan => ["depth", "sine→soft square", "cycle ¼,½,1,2,4,8,16 beats"],
            Phaser => [
                "feedback 0..80%",
                "center 100×2^(5t) Hz",
                "rate 0.05×2^(6u) Hz",
            ],
        };
        processors.push(json!({"defaults":defaults,"controls":controls}));
    }
    Ok(json!({
        "description":"Use inserts to replace a chain (up to six). Pass just kind to use defaults, or override individual fields. Knobs 0–1; mix 0=dry, 1=wet. Controls are amount (a), tone (t), time (u) in that order. Pump is beat-locked, not a sidechain. Try 0.5 mix for phaser notches.",
        "processors":processors
    }))
}

pub fn edit(op: &str) -> (&'static str, Value) {
    let (description, mut example) = match op {
        "tempo" => (
            "Set the initial quarter-note tempo, 30–300 BPM. Later points stay in place.",
            json!({"bpm":108}),
        ),
        "tempo_point" => (
            "Insert or replace a tempo after beat 0 (quarter notes, 30–300 BPM). ramp=true arrives via linear BPM from the preceding point; false steps here. Supply from to move an existing point. Notes stay beat-locked; audio keeps source duration.",
            json!({"beat":16,"bpm":140,"ramp":true}),
        ),
        "remove_tempo" => ("Remove a tempo change after beat 0.", json!({"beat":16})),
        "meter" => (
            "Start a new measure at beat, even partway through a bar. Default 4/4. Numerator 1–255, denominator a power of two (1–128). Supply from to move a change. All timeline units remain quarter notes.",
            json!({"beat":8,"numerator":7,"denominator":8}),
        ),
        "remove_meter" => (
            "Remove this meter change. Before the first change, 4/4 applies.",
            json!({"beat":8}),
        ),
        "time_map" => (
            "Replace the whole map in one edit. Set opening bpm, ordered unique tempos after 0, and ordered unique meters at or after 0. Beats are quarter notes. ramp=true arrives by linear BPM from the previous tempo. Empty arrays reset to constant tempo and 4/4.",
            json!({"bpm":96,"map":{"tempos":[{"beat":12,"bpm":132,"ramp":true}],"meters":[{"beat":0,"numerator":3,"denominator":4}]}}),
        ),
        "rename" => (
            "Rename the project, 1–64 printable characters.",
            json!({"name":"Late Checkout"}),
        ),
        "length" => (
            "Set song length in beats, 0.25–16384. Clips and loop must fit.",
            json!({"beats":128}),
        ),
        "loop" => (
            "Set the loop in project beats [start,end). At least 1/16 beat long.",
            json!({"start":8,"end":24,"enabled":true}),
        ),
        "swing" => (
            "Delay odd sixteenths by up to 0.15 beats; amount 0–1.",
            json!({"amount":0.32}),
        ),
        "metronome" => ("Set the studio click.", json!({"enabled":true})),
        "master" => ("Set linear output gain, 0–2.", json!({"gain":0.85})),
        "add_track" => (
            "Create a track. Omit id to allocate; for same-batch references use a free ID from status.next_id or tracks.next_id.",
            json!({"id":81,"instrument":"pluck","name":"Answer","color":3}),
        ),
        "remove_track" => (
            "Remove this channel and its clips. Members inherit its output. Sends and keys to the removed channel disconnect.",
            json!({"track":81}),
        ),
        "add_bus" => (
            "Group track IDs through a new unity strip. A common output is preserved; otherwise the group goes to Master. For parallel FX instead, set return_fx (insert kind) to create a 100% wet return plus −12 dB post sends. Optional id for later edits in this batch.",
            json!({"id":81,"tracks":[1,7],"name":"Drums"}),
        ),
        "output" => (
            "Replace a strip's main output with a track ID. Set target:null for Master. Receives enter before Grid and inserts. No feedback through outputs, sends or sidechain.",
            json!({"track":1,"target":81}),
        ),
        "send" => (
            "Add or update a parallel feed by source and destination track IDs. db ranges −90 to +12; db:null removes it. Post-fader by default, pre:true taps after FX and ducking before volume/pan. Mute cuts either. Use a fully wet return.",
            json!({"track":1,"target":81,"db":-12,"pre":false}),
        ),
        "duck" => (
            "Replace the track's stereo sidechain compressor, or sidechain:null to remove. Key from source track after FX, pre-fader by default. threshold_db −72..0, ratio 1..40, depth_db 0..48, attack_ms 0.1..200, release_ms 5..3000. Example shows defaults.",
            json!({"track":7,"sidechain":{"source":1,"pre":true,"threshold_db":-30,"ratio":6,"depth_db":9,"attack_ms":3,"release_ms":160}}),
        ),
        "duplicate_track" => (
            "Copy a track; id sets the new track ID.",
            json!({"track":1,"id":81}),
        ),
        "move_track" => (
            "Reorder a track by ID; index is zero-based.",
            json!({"track":81,"index":1}),
        ),
        "track" => (
            "Partial mixer edit. Linear gain 0–2, pan -1–1, sends 0–1, color 0–9.",
            json!({"track":1,"gain":0.72,"pan":-0.15,"delay":0.22}),
        ),
        "patch" => (
            "Change supplied fields only. Macros/sustain 0–1; attack 0–10 s; decay/release 0–12 s; detune ±100 cents; intervals ±24 semitones. clear_layer removes a layer. LFO 0.01–30 Hz. mods replaces up to 8 routes, amount -1–1. For graph (instrument) and fx_graph (stereo effect, fx_wet 0–1) see describe graph. Sampler: sample_source selects an audio.source ID from this track, replacing any embedded patch sample. Trim 0 ≤ sample_start < sample_end ≤ 1.",
            json!({"track":1,"patch":{"instrument":"synth","wave_a":"triangle","wave_b":"saw","fm":0.16,"tone":0.43,"lfo_rate":0.28,"mods":[{"source":"lfo","target":"morph","amount":0.31}]}}),
        ),
        "preset" => (
            "Apply a named sound. Use an exact preset name from library.",
            json!({"track":1,"name":"<preset name>"}),
        ),
        "plugin_rack" => (
            "Replace one track's ordered plug-in rack. Copy id, name and kind from cadence_plugins; pass id there for parameter ranges. Instrument first (optional), then effects. CLAP native values or .vst3 0–1 / integer steps, optional motion endpoint follows the Motion automation lane. wet 0–1, bypass true to skip, [] clears. Only the musician can approve binaries in Sound → Plug-ins.",
            json!({"track":1,"plugins":[{"id":"0123456789abcdef".repeat(4),"kind":"effect","name":"Example","params":[{"id":7,"value":0.25,"motion":0.8}],"wet":0.75}]}),
        ),
        "inserts" => (
            "Replace the ordered effects chain, up to 6. Omit track for master. Knobs 0–1; [] clears the chain. See describe effects for each kind's defaults and controls.",
            json!({"track":1,"effects":[{"kind":"chorus","mix":0.2},{"kind":"delay","mix":0.13,"time":0.36}]}),
        ),
        "automate" => (
            "Replace a curve. Use strictly increasing project beats. Linear gain 0–2; pan -1–1; others 0–1. [] removes the curve.",
            json!({"track":1,"param":"tone","points":[{"beat":0,"value":0.28},{"beat":16,"value":0.78}]}),
        ),
        "midi_route" => (
            "Replace keyboard routing. Channel 1–16, omit for Omni. Omit track and clip to follow selection. Pin a track to monitor, plus a MIDI clip on it to record there with R regardless of selection. Never opens a device.",
            json!({"track":1,"clip":2,"channel":3}),
        ),
        "midi_learn" => (
            "Map a controller on channel 1–16 to a track parameter with soft pickup. CC 0–119 except sustain (64). One source per target. Omit both track and param to forget this source. Automation takes priority; no device is opened.",
            json!({"channel":1,"cc":21,"track":1,"param":"tone"}),
        ),
        "performance" => (
            "Replace clip expression with strictly increasing clip-relative beat snapshots. Each state defaults to bend 0 (−8192…8191, ±2 semitones), modulation 0 (CC1), expression 127 (CC11), brightness 64 (CC74), channel pressure 0. All except bend 0–127. [] clears.",
            json!({"clip":2,"points":[{"beat":0,"state":{"bend":4096}},{"beat":1,"state":{}}]}),
        ),
        "performance_range" => (
            "Change one controller in [start,end) without replacing the others. Clip-relative beats. Begin at start; strictly increasing steps, not interpolated. Integer bend −8192…8191 (4096 per semitone); modulation CC1, expression CC11, brightness CC74 or pressure 0–127. [] restores that controller's default in the range. Finish any pending A/B comparison first.",
            json!({"clip":2,"controller":"bend","start":1,"end":2,"points":[{"beat":1,"value":4096},{"beat":1.5,"value":2048}]}),
        ),
        "add_clip" => (
            "Start in project beats; note starts are relative to this clip. Omit IDs to allocate. MIDI C4=60. Velocity 0–1.",
            json!({"track":1,"name":"Reply","start":16,"length":4,"notes":[{"pitch":67,"start":0.5,"length":0.7,"velocity":0.64}]}),
        ),
        "comp" => (
            "Propose only: edit an audio clip’s take lanes. Read takes for the aligned comp map. add attaches an existing audio clip by ID (optional at beat overrides its timeline start, mute=true silences only that source clip). Pick by absolute project beats; lane 0 restores the lead. nudge shifts a lane later by signed milliseconds, blend sets 1–250 ms crossfades. No input access.",
            json!({"clip":2,"action":{"kind":"pick","lane":1,"start":8,"end":12}}),
        ),
        "arrange" => (
            "One gesture on distinct clip IDs. Move or duplicate by signed beats/rows (positive is later/down), paste a copy at beat with its top lane on track, resize by beats, mute, delete, split at beat or isolate [start,end). Split skips non-crossing clips. Track automation stays in place. New IDs follow input order.",
            json!({"clips":[2,5],"action":{"kind":"duplicate","beats":8,"rows":1}}),
        ),
        "launch_take" => (
            "Replace the arrangement with clip-ID performances from beat zero; runs use absolute start/end beats. Repeats MIDI by beats and audio by seconds until interrupted; once=true plays a single pass. Include as the only edit in a proposal.",
            json!({"runs":[{"clip":2,"start":0,"end":8}],"end":8}),
        ),
        "remove_clip" => ("Remove one clip and its notes.", json!({"clip":2})),
        "duplicate_clip" => (
            "Copy a clip to a project beat and optionally another track. id sets the copy's ID.",
            json!({"clip":2,"id":81,"start":16}),
        ),
        "clip" => (
            "Move, resize, mute, or rename by ID. start and length use project beats. On audio clips, use audio:{offset,speed,gain,reverse,fade_in,fade_out}. offset is the lower source bound in seconds even when reversed; fades are playback seconds. Splits preserve partial ramps via fade_in_range and fade_out_range [edge,inner] levels in 0–1. Changing a fade resets its range to [0,1] unless supplied. Speed 0.25–4 changes pitch and duration; gain 0–2. To reuse a source on an empty clip set audio.source to a project media ID. See cadence_clip for duration and sample rate.",
            json!({"clip":2,"start":8,"name":"Refrain"}),
        ),
        "split" => (
            "Divide at a project beat inside this clip; id sets the right clip's ID.",
            json!({"clip":2,"beat":8,"id":81}),
        ),
        "add_notes" => (
            "Add notes inside a clip. MIDI 0–127, C4=60. Starts and lengths in clip beats, velocity 0–1.",
            json!({"clip":2,"notes":[{"pitch":67,"start":0.75,"length":0.2,"velocity":0.4}]}),
        ),
        "replace_notes" => (
            "Replace all notes with this clip-relative phrase. [] clears the clip.",
            json!({"clip":2,"notes":[{"pitch":60,"start":0,"length":1},{"pitch":64,"start":1.5,"length":0.4}]}),
        ),
        "remove_notes" => (
            "Remove only the listed note IDs in this clip.",
            json!({"clip":2,"notes":[3,5]}),
        ),
        "note" => (
            "Change one note by ID, keeping omitted fields. start is clip-relative.",
            json!({"clip":2,"note":3,"length":0.45,"velocity":0.7}),
        ),
        "transpose" => (
            "Shift pitches by signed semitones. Omit notes to target the whole clip.",
            json!({"clip":2,"notes":[3,5],"semitones":7}),
        ),
        "quantize" => (
            "Snap timing toward a beat grid (0.25 = sixteenths), strength 0–1. Omit notes for all.",
            json!({"clip":2,"grid":0.25,"strength":0.66}),
        ),
        "humanize" => (
            "Vary timing in beats and velocity; use a seed to reproduce. Omit notes for all.",
            json!({"clip":2,"timing":0.018,"velocity":0.055,"seed":73}),
        ),
        "reverse" => (
            "Reverse phrase timing. Omit notes for all.",
            json!({"clip":2}),
        ),
        "velocity" => (
            "Set velocity 0–1. Omit notes for all.",
            json!({"clip":2,"notes":[3,4],"velocity":0.72}),
        ),
        _ => ("Use this operation inside edits.", json!({})),
    };
    example["op"] = json!(op);
    (description, example)
}

pub fn spark() -> Value {
    json!({"op":"patch","track":1,"patch":{"graph":{
        "name":"Spark","left":2,
        "nodes":[
            {"id":1,"unit":{"kind":"osc","wave":"sine","ratio":2}},
            {"id":2,"unit":{"kind":"osc","wave":"sine","phase":1,"index":0.18}}
        ]
    }}})
}

pub fn groove() -> Value {
    json!({"op":"patch","track":1,"patch":{"sustain":0.8,"graph":{
        "name":"Five in the air","left":7,"nodes":[
            {"id":1,"unit":{"kind":"phase","sync":"bar","cycles":2}},
            {"id":2,"unit":{"kind":"lane","phase":1,"values":[0,12,7,0,14,7,12,19]}},
            {"id":3,"unit":{"kind":"control","source":"wheel"}},
            {"id":4,"unit":{"kind":"pulse","phase":1,"steps":8,"hits":5,"fill":3}},
            {"id":5,"unit":{"kind":"envelope","gate":4,"sustain":0.32,"release":0.08}},
            {"id":6,"unit":{"kind":"osc","wave":"triangle","pitch":2}},
            {"id":7,"unit":{"kind":"multiply","a":5,"b":6}}
        ]
    }}})
}

pub fn recipes() -> Value {
    json!({
        "how":"Pass one recipe to propose with if_revision from status. Replace all IDs and beat ranges with real ones. New IDs 81 and 82 must be unused. A proposal switches to B; let the human decide.",
        "drums":"MIDI kick 36, rim 37, snare 38, clap 39, tom 41, closed/open hats 42/46, crash 49, ride 51, shaker 70, perc 75",
        "recipes":[
            {"label":"Night drive","edits":[
                {"op":"inserts","track":1,"effects":[{"kind":"low_cut"},{"kind":"tape","amount":0.23},{"kind":"auto_pan","mix":0.4}]}
            ]},
            {"label":"Spark","edits":[spark()]},
            {"label":"Behind the beat","edits":[
                {"op":"quantize","clip":2,"grid":0.25,"strength":0.62},
                {"op":"humanize","clip":2,"timing":0.023,"velocity":0.06,"seed":41}
            ]},
            {"label":"Orbital glass","edits":[
                {"op":"patch","track":1,"patch":{
                    "layer":"bell","layer_mix":0.2,"layer_semitones":12,"lfo_rate":0.16,
                    "mods":[{"source":"lfo","target":"pan","amount":0.24},{"source":"velocity","target":"tone","amount":0.38}]
                }},
                {"op":"track","track":1,"reverb":0.21,"delay":0.12}
            ]},
            {"label":"Mirror answer","edits":[
                {"op":"duplicate_clip","clip":2,"id":81,"start":16},
                {"op":"reverse","clip":81},
                {"op":"transpose","clip":81,"semitones":-12},
                {"op":"velocity","clip":81,"velocity":0.52}
            ]},
            {"label":"Four-beat lift","edits":[
                {"op":"add_track","id":81,"instrument":"pluck","name":"Lantern"},
                {"op":"add_clip","track":81,"id":82,"name":"Afterglow","start":0,"length":4,"notes":[
                    {"pitch":62,"start":0.5,"length":0.2,"velocity":0.64},
                    {"pitch":69,"start":1.25,"length":0.15,"velocity":0.51},
                    {"pitch":72,"start":2,"length":0.7,"velocity":0.7},
                    {"pitch":76,"start":3.5,"length":0.2,"velocity":0.41}
                ]},
                {"op":"automate","track":81,"param":"tone","points":[{"beat":0,"value":0.25},{"beat":4,"value":0.81}]}
            ]}
        ]
    })
}
