use crate::studio::Studio;
use cadence_core::{Instrument, Track};
use rune::{Color, Cursor, El, Icon, TextStyle, el, icon, row, text};

pub fn c(n: u32) -> Color {
    Color::srgb(n)
}
pub fn base() -> Color {
    c(0x17171b)
}
pub fn surface() -> Color {
    c(0x202025)
}
pub fn raised() -> Color {
    c(0x2a2a31)
}
pub fn line() -> Color {
    c(0x3a393f)
}
pub fn ink() -> Color {
    c(0x211915)
}
pub fn main() -> Color {
    c(0xf5f2ec)
}
pub fn sub() -> Color {
    c(0xb8b6bd)
}
pub fn dim() -> Color {
    c(0x919098)
}
pub fn accent() -> Color {
    c(0xff996b)
}
pub fn mint() -> Color {
    c(0x76dbc0)
}
pub fn lilac() -> Color {
    c(0xbf9bfa)
}
pub fn red() -> Color {
    c(0xff747c)
}
pub fn clear() -> Color {
    Color::TRANSPARENT
}

pub fn lane(color: u8) -> Color {
    c([
        0xff996b, 0xc5a3ff, 0x61cfe5, 0xf1cb6e, 0x71d8af, 0xf68bad, 0x86adff, 0xffbe95, 0xb4d86e,
        0xdf9ce9,
    ][color as usize % 10])
}

pub fn accent_for(s: &Studio) -> Color {
    s.track().map_or_else(accent, |t| lane(t.color))
}

pub fn panel(w: f32, h: f32, color: Color) -> El {
    el().size(w.max(0.), h.max(0.)).fill(color)
}

pub fn txt(label: impl Into<String>, size: f32, weight: f32, fg: Color) -> El {
    let label = label.into();
    let label = if label.contains(['♯', '♭']) {
        label.replace('♯', "#").replace('♭', "b")
    } else {
        label
    };
    text(label)
        .font(TextStyle::new(size, weight).features("'tnum' 1"))
        .color(fg)
        .truncate()
}

pub fn label(label: impl Into<String>, size: f32, fg: Color) -> El {
    txt(label, size, 500., fg)
}

pub fn glyph(g: &'static Icon, size: f32, fg: Color) -> El {
    icon(g, size).color(fg)
}

pub fn action(key: impl Into<String>, name: &str, w: f32, h: f32) -> El {
    let tip = name.to_owned();
    row()
        .key(key.into())
        .role("button")
        .label(name)
        .help(name)
        .focusable(true)
        .on_focus_change(move |s: &mut Studio, focused, _| {
            if focused {
                s.ui.focus_tip = Some(tip.clone());
            } else if s.ui.focus_tip.as_deref() == Some(&tip) {
                s.ui.focus_tip = None;
            }
        })
        .focus_ring(1.6, 1., accent())
        .size(w, h)
        .center()
        .radius(6.)
        .cursor(Cursor::Pointer)
        .hover(main().alpha(0.11))
        .press(main().alpha(0.18))
        .press_scale(0.96)
}

pub fn tool(
    key: impl Into<String>,
    name: &str,
    g: &'static Icon,
    fg: Color,
    f: impl Fn(&mut Studio) + 'static,
) -> El {
    action(key, name, 32., 32.)
        .child(glyph(g, 17., fg))
        .on_press(f)
}

pub fn chip(
    key: impl Into<String>,
    name: &str,
    w: f32,
    bg: Color,
    fg: Color,
    f: impl Fn(&mut Studio) + 'static,
) -> El {
    action(key, name, w, 28.)
        .fill(bg)
        .child(txt(name, 12., 600., fg))
        .on_press(f)
}

pub fn titled(
    key: impl Into<String>,
    name: &str,
    g: &'static Icon,
    w: f32,
    fg: Color,
    f: impl Fn(&mut Studio) + 'static,
) -> El {
    action(key, name, w, 32.)
        .gap(7.)
        .child(glyph(g, 16., fg))
        .child(txt(name, 12.5, 600., fg))
        .on_press(f)
}

pub fn rule(x: f32, y: f32, w: f32, h: f32) -> El {
    panel(w, h, line()).absolute(x, y).inert()
}

pub fn note_count(n: usize) -> String {
    format!("{n} note{}", if n == 1 { "" } else { "s" })
}

pub fn pitch_name(n: u8) -> String {
    format!(
        "{}{}",
        [
            "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"
        ][n as usize % 12],
        i32::from(n) / 12 - 1
    )
}

pub fn kit_name(n: u8) -> &'static str {
    match n {
        36 => "Kick",
        37 => "Rim",
        38 => "Snare",
        39 => "Clap",
        41 => "Tom",
        42 => "Hat",
        46 => "Open",
        49 => "Crash",
        51 => "Ride",
        70 => "Shaker",
        75 => "Perc",
        _ => "Drum",
    }
}

pub fn voice_name(t: &Track) -> &str {
    if let Some(voice) = t.plugins.first()
        && !voice.bypass
        && voice.kind == cadence_core::PluginKind::Instrument
    {
        return &voice.name;
    }
    if let Some(graph) = &t.patch.graph {
        return &graph.name;
    }
    if t.patch.instrument == Instrument::Sampler
        && let Some(sample) = &t.patch.sample
    {
        return &sample.name;
    }
    if let Some((name, _)) = crate::studio::presets().iter().find(|(_, p)| *p == t.patch) {
        return name;
    }
    t.patch.instrument.name()
}

pub fn stamp(beat: f64) -> String {
    let q = (beat.max(0.) * 4. + 1e-7).floor() as usize;
    format!("{:02}.{}.{}", q / 16 + 1, q / 4 % 4 + 1, q % 4 + 1)
}

pub fn grid_name(grid: f64) -> String {
    let d = 4. / grid;
    if (d.round() as usize).is_multiple_of(3) && (d - d.round()).abs() < 1e-4 {
        format!("1/{} T", (d * 2. / 3.).round() as usize)
    } else {
        format!("1/{}", d.round() as usize)
    }
}
