use crate::review::{Draft, words::*};
use crate::{AudioRegion, Clip, Project};

fn source(project: &Project, id: u64) -> String {
    project
        .sample(id)
        .map_or_else(|| format!("source {id}"), |s| format!("“{}”", s.name))
}

pub(super) fn compare(draft: &mut Draft, old: &Clip, new: &Clip) -> Vec<String> {
    let mut out = vec![];
    match (old.audio, new.audio) {
        (Some(a), Some(b)) => region(draft, new, a, b, &mut out),
        (None, Some(b)) => out.push(format!("now plays {}", source(draft.b, b.source))),
        (Some(a), None) => out.push(format!("no longer plays {}", source(draft.a, a.source))),
        (None, None) => {}
    }
    if old.takes != new.takes {
        let count = |c: &Clip| {
            c.takes
                .as_ref()
                .map_or((0, 0), |t| (t.lanes.len(), t.picks.len()))
        };
        let ((lanes, picks), (now_lanes, now_picks)) = (count(old), count(new));
        out.push(format!(
            "takes changed, {lanes} → {now_lanes} lanes and {picks} → {now_picks} phrase picks"
        ));
        draft.omitted.push(format!(
            "Take lanes, picks and blend of “{}” (clip {})",
            new.name, new.id
        ));
    }
    out
}

fn region(draft: &mut Draft, clip: &Clip, a: AudioRegion, b: AudioRegion, out: &mut Vec<String>) {
    let AudioRegion {
        source: from,
        print_end,
        original,
        offset,
        speed,
        gain,
        reverse,
        fade_in,
        fade_out,
        fade_in_range,
        fade_out_range,
    } = a;
    if from != b.source {
        out.push(format!(
            "recording {} → {}",
            source(draft.a, from),
            source(draft.b, b.source)
        ));
    }
    if offset != b.offset {
        out.push(format!("recording starts at {}", time(offset, b.offset)));
    }
    if speed != b.speed {
        out.push(format!(
            "speed {}",
            pair(speed, b.speed, 2, |v, p| { format!("{}×", plain(v, p)) })
        ));
    }
    if gain != b.gain {
        out.push(format!(
            "clip gain {}",
            pair(exact(gain), exact(b.gain), 1, level)
        ));
    }
    if reverse != b.reverse {
        out.push(
            if b.reverse {
                "reversed"
            } else {
                "plays forward"
            }
            .into(),
        );
    }
    for (name, x, y, before, after) in [
        (
            "fade in",
            fade_in,
            b.fade_in,
            fade_in_range,
            b.fade_in_range,
        ),
        (
            "fade out",
            fade_out,
            b.fade_out,
            fade_out_range,
            b.fade_out_range,
        ),
    ] {
        if x != y {
            out.push(format!("{name} {}", time(x, y)));
        }
        if before != after {
            out.push(format!(
                "{name} levels {}–{} → {}–{}",
                percent(before[0], 1),
                percent(before[1], 1),
                percent(after[0], 1),
                percent(after[1], 1)
            ));
        }
    }
    if original != b.original || print_end != b.print_end {
        out.push("stretch or print origin changed".into());
        draft.omitted.push(format!(
            "Stretch and print origin of “{}” (clip {})",
            clip.name, clip.id
        ));
    }
}
