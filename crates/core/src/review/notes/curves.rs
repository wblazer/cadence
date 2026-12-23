use crate::review::words::*;
use crate::{Clip, Expression};

const NAMES: [&str; 5] = [
    "pitch bend",
    "mod wheel",
    "expression",
    "brightness",
    "pressure",
];

fn read(state: Expression) -> [f64; 5] {
    let Expression {
        bend,
        modulation,
        expression,
        brightness,
        pressure,
    } = state;
    [
        f64::from(bend) / 4096.,
        modulation.into(),
        expression.into(),
        brightness.into(),
        pressure.into(),
    ]
}

#[derive(Clone, Copy)]
struct Span {
    from: f64,
    to: f64,
    a: [f64; 2],
    b: [f64; 2],
}

pub(super) fn compare(old: &Clip, new: &Clip) -> Vec<String> {
    let (a, b) = (&old.performance, &new.performance);
    if a == b {
        return vec![];
    }
    let end = old.length.min(new.length);
    let mut beats: Vec<_> = std::iter::once(0.)
        .chain(a.iter().chain(b).map(|p| p.beat))
        .filter(|&beat| beat < end)
        .collect();
    beats.sort_by(f64::total_cmp);
    beats.dedup();
    let mut spans = [None::<Span>; 5];
    let (mut i, mut j) = (0, 0);
    let mut state = [Expression::default(); 2];
    for (k, &beat) in beats.iter().enumerate() {
        while a.get(i).is_some_and(|p| p.beat <= beat) {
            state[0] = a[i].state;
            i += 1;
        }
        while b.get(j).is_some_and(|p| p.beat <= beat) {
            state[1] = b[j].state;
            j += 1;
        }
        let next = beats.get(k + 1).copied().unwrap_or(end);
        for ((x, y), span) in read(state[0])
            .into_iter()
            .zip(read(state[1]))
            .zip(&mut spans)
        {
            if x == y {
                continue;
            }
            let span = span.get_or_insert(Span {
                from: beat,
                to: next,
                a: [x, x],
                b: [y, y],
            });
            span.to = next;
            span.a = [span.a[0].min(x), span.a[1].max(x)];
            span.b = [span.b[0].min(y), span.b[1].max(y)];
        }
    }
    let range = |[lo, hi]: [f64; 2]| {
        if lo == hi {
            number(lo)
        } else {
            format!("{} to {}", number(lo), number(hi))
        }
    };
    let mut out: Vec<_> = NAMES
        .iter()
        .zip(spans)
        .filter_map(|(name, span)| {
            let span = span?;
            let unit = if *name == "pitch bend" {
                " semitones"
            } else {
                ""
            };
            let (x, y) = (range(span.a), range(span.b));
            let values = if x == y {
                format!("reshaped, {x}{unit} in both")
            } else {
                format!("{x} → {y}{unit}")
            };
            Some(format!(
                "{name} between clip beats {} and {}: {values}",
                number(span.from),
                number(span.to)
            ))
        })
        .collect();
    let cut = a.iter().filter(|p| p.beat >= end).count();
    if cut > 0 && new.length < old.length {
        out.push(format!(
            "{} past the new clip end removed",
            count(cut, "wheel and touch point")
        ));
    }
    if out.is_empty() {
        out.push(format!(
            "{} → {} wheel and touch points, same movement up to clip beat {}",
            a.len(),
            b.len(),
            number(end)
        ));
    }
    out
}
