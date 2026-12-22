use super::*;
use crate::ui::arrange::waveform;
use std::f32::consts::TAU;

pub(super) fn wave(kind: Wave, w: f32, h: f32, color: Color) -> Shape {
    let points = (0..=120)
        .map(|i| {
            let x = i as f32 / 120.;
            let phase = (x * 2.).fract();
            let value = match kind {
                Wave::Sine => (phase * TAU).sin(),
                Wave::Triangle => 1. - 4. * (phase - 0.5).abs(),
                Wave::Saw => 2. * phase - 1.,
                Wave::Pulse => {
                    if phase < 0.5 {
                        1.
                    } else {
                        -1.
                    }
                }
                Wave::Noise => ((i as f32 * 832.124).sin() * 217.2).fract(),
            };
            [x * w, (0.5 - 0.37 * value) * h]
        })
        .collect::<Vec<_>>();
    Shape::new().stroke(points, 1.5, color)
}

fn section(w: f32, h: f32) -> El {
    panel(w, h, c(0x24242a)).radius(8.).clip_rounded(8.)
}

fn sampler(t: &Track, sample: &Sample, w: f32, h: f32) -> El {
    let p = &t.patch;
    let left = p.sample_start * w;
    let right = p.sample_end * w;
    let color = lane(t.color);
    let id = t.id;
    let trimmed =
        sample.frames.len() as f32 / sample.sample_rate as f32 * (p.sample_end - p.sample_start);
    panel(w, h, base())
        .key("sample-window")
        .radius(5.)
        .clip_rounded(5.)
        .child(
            canvas(waveform(sample, w, h - 13., color, 0., 1.))
                .size(w, h - 13.)
                .absolute(0., 13.),
        )
        .child(panel(left, h, base().alpha(0.78)).absolute(0., 0.))
        .child(panel(w - right, h, base().alpha(0.78)).absolute(right, 0.))
        .child(panel(2., h, color).absolute(left, 0.))
        .child(panel(2., h, color).absolute((right - 2.).max(0.), 0.))
        .child(panel(8., 9., color).radius(1.).absolute(left, 0.))
        .child(
            panel(8., 9., color)
                .radius(1.)
                .absolute((right - 8.).max(0.), 0.),
        )
        .child(
            txt(
                format!("C4  ·  {trimmed:.2} s  ·  {}", sample.name),
                10.5,
                560.,
                sub(),
            )
            .max_w(w - 24.)
            .absolute(13., 3.),
        )
        .cursor(Cursor::ResizeEw)
        .help("Trim the sound played by the keys, not the audio clip · Hold the middle to audition")
        .on_drag(move |s: &mut Studio, d, tx| {
            tx.instant();
            if d.phase == Phase::Down {
                let (dl, dr) = ((d.x - left).abs(), (d.x - right).abs());
                d.data = if dl.min(dr) > 13. {
                    0.
                } else if dl <= dr {
                    -1.
                } else {
                    1.
                };
                if d.data == 0. {
                    s.key_down(60, 0.9);
                }
            }
            if d.phase == Phase::Up {
                if d.data == 0. {
                    s.key_up(60);
                } else {
                    s.end_trial("Trim sample", d);
                }
                return;
            }
            if d.data != 0. && d.phase == Phase::Move {
                let ctrl = Control::Patch(
                    id,
                    if d.data < 0. {
                        Field::SampleStart
                    } else {
                        Field::SampleEnd
                    },
                );
                if let Some(change) = ctrl.edit(s.session.project(), (d.x / d.w).clamp(0., 1.)) {
                    s.trial(&[change]);
                }
            }
        })
}

fn timbre_pad(t: &Track, beat: f64, w: f32, h: f32) -> El {
    let p = &t.patch;
    let color = lane(t.color);
    let id = t.id;
    let morph_auto = t.curve(Param::Morph).is_some();
    let tone_auto = t.curve(Param::Tone).is_some();
    let x = t.value_at(Param::Morph, beat) * w;
    let y = (1. - t.value_at(Param::Tone, beat)) * h;
    let pad = panel(w, h, base().mix(color, 0.02))
        .key("timbre-pad")
        .radius(6.)
        .clip_rounded(6.)
        .child(
            canvas(dock::contours(p, color, w, h))
                .size(w, h)
                .absolute(0., 0.),
        )
        .child(panel(1., h, main().alpha(0.1)).absolute(x, 0.))
        .child(panel(w, 1., main().alpha(0.1)).absolute(0., y))
        .child(
            panel(9., 9., color)
                .border(1.5, main())
                .radius(5.)
                .absolute(x - 4.5, y - 4.5),
        )
        .cursor(Cursor::Pointer);
    if morph_auto && tone_auto {
        return Control::Track(id, Param::Morph).automation_link(
            pad.child(txt("Auto · Morph & Tone", 11., 600., lilac()).absolute(8., 5.)),
        );
    }
    pad.help(if morph_auto {
        "Drag up and down for tone · Morph follows automation"
    } else if tone_auto {
        "Drag left and right for morph · Tone follows automation"
    } else {
        "Drag left to right for morph · Up and down for tone"
    })
    .on_drag(move |s: &mut Studio, d, tx| {
        tx.instant();
        if d.phase == Phase::Up {
            s.end_trial("Shape timbre", d);
            return;
        }
        let morph = (d.x / d.w).clamp(0., 1.);
        let tone = (1. - d.y / d.h).clamp(0., 1.);
        s.trial(&[Edit::Patch {
            track: id,
            patch: PatchUpdate {
                morph: (!morph_auto).then_some(morph),
                tone: (!tone_auto).then_some(tone),
                ..Default::default()
            },
        }]);
        let value = |v: f32, auto: bool| {
            if auto {
                "Auto".into()
            } else {
                format!("{:.0}%", v * 100.)
            }
        };
        s.ui.value_tip = Some(format!(
            "Morph  {}   ·   Tone  {}",
            value(morph, morph_auto),
            value(tone, tone_auto)
        ));
    })
}

fn oscillators(t: &Track, w: f32, h: f32) -> El {
    let mut row = row().gap(8.).size(w, h);
    let width = (w - 8.) / 2.;
    for (key, wave_type, pick) in [
        ("A", t.patch.wave_a, Pick::WaveA),
        ("B", t.patch.wave_b, Pick::WaveB),
    ] {
        let color = if key == "A" { lane(t.color) } else { lilac() };
        let osc = action(format!("osc-{key}"), pick.title(), width, h)
            .fill(base())
            .child(txt(key, 11., 650., color).absolute(8., 6.))
            .child(label(wave_type.name(), 11.5, sub()).absolute(26., 6.))
            .child(glyph(&CHEVRON, 12., sub()).absolute(width - 21., 6.))
            .child(
                canvas(wave(wave_type, width - 18., h - 29., color))
                    .size(width - 18., h - 29.)
                    .absolute(9., 22.),
            )
            .on_press(move |s: &mut Studio| s.open(Modal::Pick(pick)));
        row = row.child(osc);
    }
    row
}

fn source(s: &Studio, t: &Track, w: f32, h: f32) -> El {
    let color = lane(t.color);
    let p = &t.patch;
    let id = t.id;
    let usable = w - 22.;
    let title = p
        .graph
        .as_ref()
        .map(|g| g.name.as_str())
        .unwrap_or_else(|| p.instrument.name());
    let header = row()
        .w(usable)
        .h(28.)
        .center_y()
        .gap(8.)
        .child(txt("Source", 12.5, 650., main()))
        .child(el().grow(1.))
        .child(selector(
            "source-kind",
            title,
            (usable - 103.).min(160.),
            Pick::Primary,
            color,
        ))
        .child(
            tool("play-voice", "Audition this sound", &PLAY, color, |s| {
                let pitch = if s
                    .track()
                    .is_some_and(|t| t.patch.instrument == Instrument::Kit)
                {
                    36
                } else {
                    s.ui.center_pitch.clamp(0, 127) as u8
                };
                s.audition(pitch);
            })
            .w(26.)
            .h(27.),
        );
    let pad_h = (h - 130.).max(44.);
    let synth = p.graph.is_none() && p.instrument == Instrument::Synth;
    let sample = s
        .project()
        .sampler(t)
        .filter(|_| p.graph.is_none() && p.instrument == Instrument::Sampler);
    let pad = if let Some(sample) = sample {
        sampler(t, sample, usable, pad_h)
    } else if synth {
        oscillators(t, usable, pad_h)
    } else {
        timbre_pad(t, s.song_beat(), usable, pad_h)
    };
    let mut dials = vec![];
    if sample.is_some() {
        dials.extend([
            Control::Patch(id, Field::SampleStart),
            Control::Patch(id, Field::SampleEnd),
        ]);
    } else if synth {
        dials.extend([
            Control::Patch(id, Field::Detune),
            Control::Patch(id, Field::Interval),
            Control::Patch(id, Field::Fm),
        ]);
    } else if p.graph.is_none() && p.instrument != Instrument::Kit {
        dials.push(Control::Patch(id, Field::Fm));
    }
    if !synth {
        dials.push(Control::Patch(id, Field::Lfo));
    }
    dials.push(Control::Track(
        id,
        if sample.is_some() {
            Param::Reverb
        } else {
            Param::Morph
        },
    ));
    let controls = dial_row(s, usable, &dials, "source", 37.);
    section(w, h)
        .key("source-group")
        .child(header.absolute(11., 8.))
        .child(pad.absolute(11., 43.))
        .child(controls.absolute(11., h - 78.))
}

fn envelope(s: &Studio, t: &Track, w: f32, h: f32) -> El {
    let track = t.id;
    let color = lane(t.color);
    let u = w - 22.;
    let v = (h - 130.).max(44.);
    let controls = [Field::Attack, Field::Decay, Field::Sustain, Field::Release]
        .map(|k| Control::Patch(track, k));
    let [a, d, sus, r] = controls.map(|ctrl| ctrl.position(ctrl.read(s.project())));
    let ww = u - 20.;
    let hh = v - 18.;
    let x0 = 10.;
    let x1 = x0 + ww * (0.045 + 0.21 * a);
    let x2 = x1 + ww * (0.045 + 0.21 * d);
    let x3 = u - 10. - ww * (0.045 + 0.22 * r);
    let y = 9. + hh * (1. - sus);
    let points = [[x0, v - 9.], [x1, 9.], [x2, y], [x3, y], [u - 10., v - 9.]];
    let mut shape = Shape::new();
    for pair in points.windows(2) {
        let [xa, ya] = pair[0];
        let [xb, yb] = pair[1];
        for i in 0..((xb - xa) * 0.5).ceil() as usize {
            let x = xa + i as f32 * 2.;
            let value = ya + (yb - ya) * (x - xa) / (xb - xa);
            shape = shape.rect([x, value, 2., v - 7. - value], color.alpha(0.11));
        }
    }
    shape = shape.stroke(points.to_vec(), 1.7, color);
    let mut chart = panel(u, v, base())
        .radius(6.)
        .key("envelope")
        .clip_rounded(6.)
        .child(canvas(shape).size(u, v).absolute(0., 0.));
    for (i, &[x, y]) in points.iter().enumerate().take(4).skip(1) {
        let handle = el()
            .key(format!("env-point-{i}"))
            .size(18., 18.)
            .radius(9.)
            .help(match i {
                1 => "Attack",
                2 => "Decay and sustain",
                _ => "Release and sustain",
            })
            .cursor(Cursor::Pointer)
            .hover(color.alpha(0.23))
            .center()
            .child(panel(8., 8., color).border(1., main()).radius(4.))
            .on_drag(move |s: &mut Studio, d, tx| {
                tx.instant();
                if d.phase == Phase::Up {
                    s.end_trial("Shape envelope", d);
                    return;
                }
                if d.phase != Phase::Move {
                    return;
                }
                let ctrl = controls[if i == 3 { 3 } else { i - 1 }];
                let f = ctrl.position(ctrl.read(s.session.project()));
                let pos = if i == 3 {
                    f - d.dx / (0.22 * ww)
                } else {
                    f + d.dx / (0.21 * ww)
                };
                let mut edits: Vec<_> = ctrl
                    .edit(s.session.project(), ctrl.value(pos))
                    .into_iter()
                    .collect();
                if i > 1
                    && let Some(orig) = s.session.project().track(track)
                {
                    let sustain = (orig.patch.sustain - d.dy / hh).clamp(0., 1.);
                    edits.push(Edit::Patch {
                        track,
                        patch: PatchUpdate {
                            sustain: Some(sustain),
                            ..Default::default()
                        },
                    });
                }
                s.trial(&edits);
            });
        chart = chart.child(handle.absolute(x - 9., y - 9.));
    }
    let strip = dial_row(s, u, &controls, "envelope", 37.);
    section(w, h)
        .key("amp-group")
        .child(txt("Amplitude", 12.5, 650., main()).absolute(12., 14.))
        .child(label("ADSR", 11., sub()).absolute(w - 48., 15.))
        .child(chart.absolute(11., 43.))
        .child(strip.absolute(11., h - 78.))
}

fn tone(s: &Studio, t: &Track, w: f32, h: f32) -> El {
    let color = lane(t.color);
    let u = w - 22.;
    let id = t.id;
    let name = t.patch.layer.map_or("Off", Instrument::name);
    let mut card = section(w, h)
        .key("layer-group")
        .child(txt("Layer", 12.5, 650., main()).absolute(12., 14.))
        .child(
            selector("layer-kind", name, (u - 72.).min(157.), Pick::Layer, color)
                .absolute((w - 11. - (u - 72.).min(157.)).round(), 8.),
        );
    if t.patch.layer.is_some() {
        let size = (u - 7.) / 2.;
        card = card
            .child(
                value_bar(
                    s,
                    "layer-mix",
                    Control::Patch(id, Field::Blend),
                    color,
                    size,
                )
                .absolute(11., 46.),
            )
            .child(
                value_bar(
                    s,
                    "layer-pitch",
                    Control::Patch(id, Field::LayerPitch),
                    color,
                    size,
                )
                .absolute(18. + size, 46.),
            );
    } else {
        card = card.child(
            action("add-layer", "Add layer", u, 30.)
                .fill(base().alpha(0.6))
                .gap(7.)
                .child(glyph(&PLUS, 14., sub()))
                .child(txt("Blend a second voice", 12., 540., sub()))
                .on_press(|s: &mut Studio| s.open(Modal::Pick(Pick::Layer)))
                .absolute(11., 46.),
        );
    }
    let row = [Param::Tone, Param::Resonance, Param::Width, Param::Motion]
        .map(|param| Control::Track(id, param));
    card.child(rule(11., (h - 106.).max(81.), u, 1.))
        .child(txt("Color", 12.5, 650., main()).absolute(12., h - 100.))
        .child(dial_row(s, u, &row, "tone", 37.).absolute(11., h - 78.))
}

pub(super) fn view(s: &Studio, w: f32, h: f32) -> El {
    let Some(t) = s.track() else {
        return el();
    };
    let count = if w >= 888. {
        3
    } else if w >= 580. {
        2
    } else {
        1
    };
    let width = (w - 5. - (count - 1) as f32 * 10.) / count as f32;
    let height = h.clamp(187., 310.);
    let mut body = col()
        .key("voice-rack")
        .size(w, h)
        .scroll(ScrollSpec::default())
        .gap(10.);
    let mut line = row().w(w - 5.).gap(10.);
    for (i, build) in [source, envelope, tone].into_iter().enumerate() {
        if i > 0 && i % count == 0 {
            body = body.child(line);
            line = row().w(w - 5.).gap(10.);
        }
        let width = if i == 2 && count == 2 { w - 5. } else { width };
        line = line.child(build(s, t, width, height));
    }
    body.child(line)
}
