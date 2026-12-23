use super::*;
use std::sync::Arc;

pub(super) fn track(draft: &mut Draft, a: &Track, b: &Track) {
    let Track {
        id,
        print_source,
        print_latency,
        name,
        color,
        patch: _,
        sample_source,
        gain,
        pan: _,
        muted,
        solo,
        routing: _,
        reverb: _,
        delay: _,
        inserts,
        plugins: _,
        automation: _,
        clips: _,
    } = a;
    let at = Some(*id);
    if name != &b.name {
        draft.set(Domain::Tracks, at, format!("renamed from “{name}”"));
    }
    if *color != b.color {
        draft.set(Domain::Tracks, at, format!("color {} → {}", color, b.color));
    }
    if *print_source != b.print_source || *print_latency != b.print_latency {
        let show = |id: Option<u64>| id.map_or("none".into(), |n| n.to_string());
        draft.set(
            Domain::Tracks,
            at,
            format!(
                "print source track {} → {}, latency {} → {}",
                show(*print_source),
                show(b.print_source),
                print_latency.map_or("none".into(), number),
                b.print_latency.map_or("none".into(), number)
            ),
        );
    }
    if *muted != b.muted {
        draft.set(Domain::Mix, at, if b.muted { "muted" } else { "unmuted" });
    }
    if *solo != b.solo {
        draft.set(Domain::Mix, at, switch("solo", b.solo));
    }
    for (param, x, y) in [
        (Param::Gain, *gain, b.gain),
        (Param::Pan, a.pan, b.pan),
        (Param::Reverb, a.reverb, b.reverb),
        (Param::Delay, a.delay, b.delay),
    ] {
        if x != y {
            let text = format!("{} {}", label(param), change(param, x, y));
            draft.set(Domain::Mix, at, text);
        }
    }
    routing(draft, a, b);
    patch(draft, *id, &a.patch, &b.patch);
    if *sample_source != b.sample_source || b.plays_samples() && a.key_source() != b.key_source() {
        let show = |p: &Project, t: &Track| {
            t.key_source()
                .and_then(|id| p.sample(id))
                .map_or("none".into(), |s| format!("“{}”", s.name))
        };
        let text = format!(
            "keyboard sample {} → {}",
            show(draft.a, a),
            show(draft.b, b)
        );
        draft.set(Domain::Sound, at, text);
    }
    chain(draft, at, "", inserts, &b.inserts);
    plugins(draft, a, b);
    automation(draft, a, b);
}

fn label(param: Param) -> &'static str {
    match param {
        Param::Gain => "level",
        Param::Pan => "pan",
        Param::Reverb => "reverb send",
        Param::Delay => "delay send",
        Param::Tone => "tone",
        Param::Resonance => "resonance",
        Param::Morph => "morph",
        Param::Motion => "motion",
        Param::Width => "width",
    }
}

fn change(param: Param, x: f32, y: f32) -> String {
    pair(exact(x), exact(y), 0, |v, places| value(param, v, places))
}

fn routing(draft: &mut Draft, a: &Track, b: &Track) {
    let Routing {
        output,
        sends,
        duck,
    } = &a.routing;
    let (old, new) = (draft.a, draft.b);
    let name = |p: &Project, id: u64| {
        p.track(id)
            .map_or_else(|| format!("track {id}"), |t| t.name.clone())
    };
    let at = Some(a.id);
    if *output != b.routing.output {
        let show = |p, id: Option<u64>| id.map_or("Master".into(), |id| name(p, id));
        draft.set(
            Domain::Mix,
            at,
            format!(
                "output {} → {}",
                show(old, *output),
                show(new, b.routing.output)
            ),
        );
    }
    let tap = |s: &MixSend| if s.pre { ", pre-fader" } else { "" };
    let send = |p, s: &MixSend| {
        format!(
            "to {} at {} dB{}",
            name(p, s.target),
            number(exact(s.db)),
            tap(s)
        )
    };
    let found = keyed(sends, &b.routing.sends, |s| s.target);
    let texts = found.texts(
        |s| {
            let side = if b.routing.sends.contains(s) {
                new
            } else {
                old
            };
            send(side, s)
        },
        |x, y| {
            let to = name(new, y.target);
            let mut parts = vec![];
            if x.db != y.db {
                parts.push(units(exact(x.db), exact(y.db), "dB"));
            }
            if x.pre != y.pre {
                parts.push(
                    if y.pre {
                        "now pre-fader"
                    } else {
                        "now post-fader"
                    }
                    .into(),
                );
            }
            format!("to {to} {}", parts.join(", "))
        },
    );
    itemize(
        draft,
        Domain::Mix,
        at,
        "send",
        *sends != b.routing.sends,
        texts,
    );
    match (duck, &b.routing.duck) {
        (Some(x), Some(y)) if x != y => {
            let mut texts = vec![];
            if x.source != y.source {
                texts.push(format!(
                    "ducking key {} → {}",
                    name(old, x.source),
                    name(new, y.source)
                ));
            }
            let (Ok(mut x), Ok(mut y)) = (serde_json::to_value(x), serde_json::to_value(y)) else {
                return;
            };
            x["source"] = Value::Null;
            y["source"] = Value::Null;
            leaves("ducking", &x, &y, &mut texts);
            for text in texts {
                draft.set(Domain::Mix, at, text);
            }
        }
        (None, Some(d)) => draft.set(
            Domain::Mix,
            at,
            format!(
                "ducking added from {}, {} dB deep, threshold {} dB, ratio {}, attack {} ms, release {} ms{}",
                name(new, d.source),
                number(exact(d.depth_db)),
                number(exact(d.threshold_db)),
                number(exact(d.ratio)),
                number(exact(d.attack_ms)),
                number(exact(d.release_ms)),
                if d.pre { ", pre-fader" } else { "" }
            ),
        ),
        (Some(d), None) => draft.set(
            Domain::Mix,
            at,
            format!("ducking from {} removed", name(old, d.source)),
        ),
        _ => {}
    }
}

fn patch(draft: &mut Draft, id: u64, a: &Patch, b: &Patch) {
    let Patch {
        instrument,
        graph,
        fx_graph,
        fx_wet,
        layer,
        layer_mix,
        layer_semitones,
        wave_a,
        wave_b,
        detune,
        interval,
        morph,
        fm,
        tone,
        resonance,
        motion,
        width,
        attack,
        decay,
        sustain,
        release,
        lfo_rate,
        mods,
        sample_start,
        sample_end,
        sample,
    } = a;
    let at = Some(id);
    let layered = |v: Option<Instrument>| v.map_or("none", Instrument::name);
    for (what, x, y) in [
        ("instrument", instrument.name(), b.instrument.name()),
        ("layer", layered(*layer), layered(b.layer)),
        ("wave A", wave_a.name(), b.wave_a.name()),
        ("wave B", wave_b.name(), b.wave_b.name()),
    ] {
        if x != y {
            draft.set(Domain::Sound, at, format!("{what} {x} → {y}"));
        }
    }
    for (what, x, y) in [
        ("layer blend", layer_mix, &b.layer_mix),
        ("morph", morph, &b.morph),
        ("FM", fm, &b.fm),
        ("tone", tone, &b.tone),
        ("resonance", resonance, &b.resonance),
        ("motion", motion, &b.motion),
        ("width", width, &b.width),
        ("sustain", sustain, &b.sustain),
        ("sample start", sample_start, &b.sample_start),
        ("sample end", sample_end, &b.sample_end),
    ] {
        if x != y {
            let text = format!("{what} {}", pair(exact(*x), exact(*y), 0, percent));
            draft.set(Domain::Sound, at, text);
        }
    }
    for (what, x, y) in [
        ("attack", attack, &b.attack),
        ("decay", decay, &b.decay),
        ("release", release, &b.release),
    ] {
        if x != y {
            draft.set(
                Domain::Sound,
                at,
                format!("{what} {}", time(exact(*x), exact(*y))),
            );
        }
    }
    for (what, x, y, unit) in [
        (
            "layer pitch",
            f64::from(*layer_semitones),
            f64::from(b.layer_semitones),
            "semitones",
        ),
        (
            "oscillator interval",
            f64::from(*interval),
            f64::from(b.interval),
            "semitones",
        ),
        ("detune", exact(*detune), exact(b.detune), "cents"),
        ("LFO rate", exact(*lfo_rate), exact(b.lfo_rate), "Hz"),
    ] {
        if x != y {
            draft.set(Domain::Sound, at, format!("{what} {}", units(x, y, unit)));
        }
    }
    let route = |m: &Modulation| {
        format!(
            "{} to {} {}",
            m.source.name(),
            m.target.name(),
            percent(exact(m.amount), 1)
        )
    };
    if *mods != b.mods {
        let show = |list: &[Modulation]| match list {
            [] => "none".into(),
            _ => list.iter().map(route).collect::<Vec<_>>().join(" + "),
        };
        draft.set(
            Domain::Sound,
            at,
            format!("modulation {} → {}", show(mods), show(&b.mods)),
        );
    }
    if *sample != b.sample {
        let show = |s: &Option<Arc<Sample>>| {
            s.as_ref()
                .map_or("none".into(), |s| format!("“{}”", s.name))
        };
        draft.set(
            Domain::Sound,
            at,
            format!("built-in sample {} → {}", show(sample), show(&b.sample)),
        );
    }
    grid(draft, id, Domain::Sound, "instrument Grid", graph, &b.graph);
    grid(
        draft,
        id,
        Domain::Effects,
        "effect Grid",
        fx_graph,
        &b.fx_graph,
    );
    if *fx_wet != b.fx_wet {
        let text = format!(
            "effect Grid wet {}",
            pair(exact(*fx_wet), exact(b.fx_wet), 0, percent)
        );
        draft.set(Domain::Effects, at, text);
    }
}

type Circuit = Option<Arc<cadence_grid::Graph>>;

fn grid(draft: &mut Draft, id: u64, domain: Domain, what: &str, a: &Circuit, b: &Circuit) {
    if a == b {
        return;
    }
    let at = Some(id);
    let show = |g: &cadence_grid::Graph| format!("“{}” ({})", g.name, count(g.nodes.len(), "node"));
    let hidden = format!(
        "Node settings of the {what} on “{}” (track {id})",
        draft.name(id)
    );
    let (Some(x), Some(y)) = (a, b) else {
        let text = match (a, b) {
            (None, Some(g)) => format!("{what} {} added", show(g)),
            (Some(g), None) => format!("{what} {} removed", show(g)),
            _ => return,
        };
        draft.set(domain, at, text);
        draft.omitted.push(hidden);
        return;
    };
    let cadence_grid::Graph {
        name,
        nodes,
        left,
        right,
    } = &**x;
    let found = keyed(nodes, &y.nodes, |n| n.id);
    let mut texts = vec![];
    if name != &y.name {
        texts.push(format!("renamed from “{name}” to “{}”", y.name));
    }
    if (*left, *right) != (y.left, y.right) {
        let show = |l, r: Option<u16>| r.map_or(format!("{l}"), |r| format!("{l}/{r}"));
        texts.push(format!(
            "output node {} → {}",
            show(*left, *right),
            show(y.left, y.right)
        ));
    }
    let kind = |v: &Value| v["kind"].as_str().unwrap_or("unknown").to_owned();
    for (from, to) in &found.changed {
        let (Ok(from), Ok(unit)) = (
            serde_json::to_value(from.unit),
            serde_json::to_value(to.unit),
        ) else {
            continue;
        };
        if kind(&from) == kind(&unit) {
            leaves(
                &format!("node {} {}", to.id, kind(&unit)),
                &from,
                &unit,
                &mut texts,
            );
        } else {
            texts.push(format!("node {} {} → {}", to.id, kind(&from), kind(&unit)));
        }
    }
    let swapped = found
        .changed
        .iter()
        .any(|(x, y)| std::mem::discriminant(&x.unit) != std::mem::discriminant(&y.unit));
    if swapped || !found.added.is_empty() || !found.removed.is_empty() || texts.len() > LIST {
        draft.set(
            domain,
            at,
            format!(
                "{what} {} → {}, {} changed, {} added, {} removed",
                show(x),
                show(y),
                count(found.changed.len(), "node"),
                found.added.len(),
                found.removed.len()
            ),
        );
        draft.omitted.push(hidden);
    } else {
        itemize(draft, domain, at, what, true, texts);
    }
}

fn knobs(e: &Effect) -> [(&'static str, f32); 4] {
    let Effect {
        kind: _,
        bypass: _,
        mix,
        amount,
        tone,
        time,
    } = e;
    [
        ("mix", *mix),
        ("amount", *amount),
        ("tone", *tone),
        ("time", *time),
    ]
}

pub(super) fn chain(
    draft: &mut Draft,
    track: Option<u64>,
    owner: &str,
    a: &[Effect],
    b: &[Effect],
) {
    if a == b {
        return;
    }
    if a.iter().map(|e| e.kind).eq(b.iter().map(|e| e.kind)) {
        for (slot, (x, y)) in a.iter().zip(b).enumerate() {
            let name = format!("{owner}effect {} {}", slot + 1, x.kind.name());
            if x.bypass != y.bypass {
                let text = format!("{name} {}", if y.bypass { "bypassed" } else { "enabled" });
                draft.set(Domain::Effects, track, text);
            }
            for ((knob, x), (_, y)) in knobs(x).into_iter().zip(knobs(y)) {
                if x != y {
                    let text = format!("{name} {knob} {}", pair(exact(x), exact(y), 0, percent));
                    draft.set(Domain::Effects, track, text);
                }
            }
        }
        return;
    }
    let names = |list: &[Effect]| match list {
        [] => "none".into(),
        _ => list
            .iter()
            .map(|e| e.kind.name())
            .collect::<Vec<_>>()
            .join(" + "),
    };
    draft.set(
        Domain::Effects,
        track,
        format!("{owner}effects {} → {}", names(a), names(b)),
    );
    let full = |e: &Effect| {
        let knobs: Vec<_> = knobs(e)
            .into_iter()
            .map(|(name, v)| format!("{name} {}", percent(exact(v), 1)))
            .collect();
        format!(
            "{} ({}{})",
            e.kind.name(),
            knobs.join(", "),
            if e.bypass { ", bypassed" } else { "" }
        )
    };
    let mut kept = b.to_vec();
    let mut gone = vec![];
    for e in a {
        if let Some(i) = kept.iter().position(|k| k == e) {
            kept.remove(i);
        } else {
            gone.push(e);
        }
    }
    for (list, verb) in [
        (gone, "removed"),
        (kept.iter().collect::<Vec<_>>(), "added"),
    ] {
        for e in list {
            draft.set(
                Domain::Effects,
                track,
                format!("{owner}effect {} {verb}", full(e)),
            );
        }
    }
}

fn plugins(draft: &mut Draft, a: &Track, b: &Track) {
    if a.plugins == b.plugins {
        return;
    }
    let at = Some(a.id);
    let domain = |p: &Plugin| match p.kind {
        PluginKind::Instrument => Domain::Sound,
        PluginKind::Effect => Domain::Effects,
    };
    let rack = |t: &Track| -> Vec<_> { t.plugins.iter().map(|p| (p.id.clone(), p.kind)).collect() };
    let hidden = format!("Plug-in parameter values on “{}” (track {})", b.name, b.id);
    if rack(a) != rack(b) {
        let names = |t: &Track| match t.plugins.as_slice() {
            [] => "none".into(),
            list => list
                .iter()
                .map(|p| p.name.as_str())
                .collect::<Vec<_>>()
                .join(" + "),
        };
        for p in a.plugins.iter().chain(&b.plugins) {
            draft.changed.insert(domain(p));
        }
        let kind = a.plugins.iter().chain(&b.plugins).next().map(domain);
        let text = if names(a) == names(b) {
            format!("plug-ins {} swapped for others of the same name", names(b))
        } else {
            format!("plug-ins {} → {}", names(a), names(b))
        };
        draft.set(kind.unwrap_or(Domain::Effects), at, text);
        draft.omitted.push(hidden);
        return;
    }
    for (x, y) in a.plugins.iter().zip(&b.plugins) {
        let Plugin {
            id: _,
            kind: _,
            name,
            bypass,
            wet,
            params,
        } = x;
        if name != &y.name {
            draft.set(
                domain(y),
                at,
                format!("plug-in renamed from “{name}” to “{}”", y.name),
            );
        }
        if *bypass != y.bypass {
            let text = format!(
                "plug-in “{}” {}",
                y.name,
                if y.bypass { "bypassed" } else { "enabled" }
            );
            draft.set(domain(y), at, text);
        }
        if *wet != y.wet {
            let text = format!(
                "plug-in “{}” mix {}",
                y.name,
                pair(exact(*wet), exact(y.wet), 0, percent)
            );
            draft.set(domain(y), at, text);
        }
        if params != &y.params {
            let found = keyed(params, &y.params, |p| p.id);
            let n = found.added.len() + found.removed.len() + found.changed.len();
            let text = format!("plug-in “{}”: {}", y.name, count(n, "parameter change"));
            draft.set(domain(y), at, text);
            draft.omitted.push(hidden.clone());
        }
    }
}

fn automation(draft: &mut Draft, a: &Track, b: &Track) {
    let before = draft.settings.len();
    for &param in Param::ALL {
        let lane = |t: &Track| -> Vec<Point> {
            t.automation
                .iter()
                .filter(|l| l.param == param)
                .flat_map(|l| l.points.clone())
                .collect()
        };
        let (x, y) = (lane(a), lane(b));
        let found = keyed(&x, &y, |p| p.beat.to_bits());
        let show = |p: &Point| {
            format!(
                "{} at song beat {}",
                value(param, exact(p.value), 1),
                number(p.beat)
            )
        };
        let mut texts = found.texts(show, |x, y| {
            format!(
                "{} at song beat {}",
                change(param, x.value, y.value),
                number(y.beat)
            )
        });
        if texts.len() > LIST {
            let beats: Vec<_> = found
                .added
                .iter()
                .chain(&found.removed)
                .copied()
                .chain(found.changed.iter().map(|(_, y)| *y))
                .map(|p| p.beat)
                .collect();
            let first = beats.iter().copied().fold(f64::INFINITY, f64::min);
            let last = beats.iter().copied().fold(0., f64::max);
            draft.set(
                Domain::Automation,
                Some(b.id),
                format!(
                    "{} automation {} → {} points, {} differ between song beats {} and {}",
                    label(param),
                    x.len(),
                    y.len(),
                    texts.len(),
                    number(first),
                    number(last)
                ),
            );
            draft.omitted.push(format!(
                "Single {} automation points on “{}” (track {})",
                label(param),
                b.name,
                b.id
            ));
            texts.clear();
        }
        for text in texts {
            draft.set(
                Domain::Automation,
                Some(b.id),
                format!("{} automation {text}", label(param)),
            );
        }
    }
    if a.automation != b.automation && draft.settings.len() == before {
        draft.set(
            Domain::Automation,
            Some(b.id),
            "automation: same curves, stored in a new order",
        );
    }
}
