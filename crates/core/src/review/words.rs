use crate::*;

pub fn exact(v: f32) -> f64 {
    v.to_string().parse().unwrap_or(v.into())
}

pub fn plain(v: f64, places: usize) -> String {
    let text = format!("{v:.places$}");
    let text = if text.contains('.') {
        text.trim_end_matches('0').trim_end_matches('.')
    } else {
        &text
    };
    if text == "-0" { "0" } else { text }.into()
}

pub fn number(v: f64) -> String {
    plain(v, 4)
}

pub fn pair(a: f64, b: f64, places: usize, show: impl Fn(f64, usize) -> String) -> String {
    for places in places..=12 {
        let (x, y) = (show(a, places), show(b, places));
        if x != y {
            return format!("{x} → {y}");
        }
    }
    format!("{a:e} → {b:e}")
}

pub fn units(a: f64, b: f64, unit: &str) -> String {
    format!("{} {unit}", pair(a, b, 4, plain))
}

pub fn percent(v: f64, places: usize) -> String {
    format!("{}%", plain(v * 100., places))
}

pub fn level(v: f64, places: usize) -> String {
    if v <= 0. {
        "-∞ dB".into()
    } else {
        format!("{:+.1$} dB", 20. * v.log10(), places.max(1))
    }
}

pub fn pan(v: f64, places: usize) -> String {
    match plain(v.abs() * 100., places) {
        zero if zero == "0" => "center".into(),
        side => format!("{}{side}", if v < 0. { "L" } else { "R" }),
    }
}

pub fn time(a: f64, b: f64) -> String {
    if a.max(b) < 1. {
        format!("{} ms", pair(a * 1000., b * 1000., 1, plain))
    } else {
        units(a, b, "s")
    }
}

pub fn value(param: Param, v: f64, places: usize) -> String {
    match param {
        Param::Gain => level(v, places),
        Param::Pan => pan(v, places),
        _ => percent(v, places),
    }
}

pub fn count(n: usize, noun: &str) -> String {
    format!("{n} {noun}{}", if n == 1 { "" } else { "s" })
}

pub fn list(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [head @ .., last] => format!("{} and {last}", head.join(", ")),
    }
}

pub fn few(items: &[String], limit: usize, joint: &str) -> String {
    let mut text = items[..items.len().min(limit)].join(joint);
    if items.len() > limit {
        text.push_str(&format!("{joint}{} more", items.len() - limit));
    }
    text
}

pub fn capital(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |c| {
        c.to_uppercase().chain(chars).collect::<String>()
    })
}

pub fn interval(semitones: i32) -> String {
    let way = if semitones < 0 { "down" } else { "up" };
    match semitones.unsigned_abs() {
        12 => format!("{way} an octave"),
        n if n % 12 == 0 => format!("{way} {} octaves", n / 12),
        n => format!("{way} {}", count(n as usize, "semitone")),
    }
}

pub fn pitch(track: &Track, n: u8) -> String {
    if track.patch.instrument == Instrument::Kit {
        let drum = match n {
            36 => "Kick",
            37 => "Rim",
            38 => "Snare",
            39 => "Clap",
            41 => "Tom",
            42 => "Closed hat",
            46 => "Open hat",
            49 => "Crash",
            51 => "Ride",
            70 => "Shaker",
            75 => "Perc",
            _ => return format!("Drum {n}"),
        };
        return drum.into();
    }
    let names = [
        "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
    ];
    format!("{}{}", names[usize::from(n % 12)], i32::from(n / 12) - 1)
}
