use super::{patches::*, *};

type Voicing = (u8, [u8; 4]);
const D6: Voicing = (38, [54, 57, 59, 64]);
const D9: Voicing = (38, [54, 57, 61, 64]);
const G9: Voicing = (31, [54, 57, 59, 62]);
const A13: Voicing = (33, [55, 59, 61, 66]);
const VERSE: [Voicing; 8] = [
    D6,
    (34, [52, 54, 58, 62]),
    (35, [54, 57, 61, 62]),
    (33, [54, 57, 59, 62]),
    G9,
    (33, [55, 59, 62, 66]),
    D9,
    (40, [56, 59, 62, 66]),
];
const BRIDGE: [Voicing; 8] = [
    G9,
    (31, [52, 57, 58, 62]),
    (30, [52, 56, 57, 61]),
    (35, [51, 55, 57, 61]),
    (40, [55, 59, 62, 66]),
    A13,
    (30, [52, 57, 60, 64]),
    (40, [55, 59, 62, 66]),
];

#[rustfmt::skip]
const WHISTLE: &[Step] = &[
    (0, 5, 66, 88), (6, 2, 69, 79), (9, 3, 71, 92), (12, 2, 73, 72), (14, 2, 71, 78),
    (16, 6, 70, 87), (23, 1, 66, 68), (24, 4, 64, 73),
    (30, 2, 66, 76), (32, 5, 74, 89), (38, 2, 73, 74), (41, 5, 71, 84),
    (46, 2, 66, 71), (48, 8, 69, 79),
];
#[rustfmt::skip]
const WINDOW: &[Step] = &[
    (0, 3, 74, 83), (3, 2, 78, 79), (6, 3, 76, 82), (10, 4, 71, 76),
    (17, 3, 64, 82), (20, 2, 66, 71), (23, 2, 69, 75), (26, 4, 71, 84),
    (32, 5, 73, 87), (38, 2, 69, 78), (42, 5, 66, 84),
    (52, 3, 68, 70), (55, 2, 71, 72), (58, 5, 69, 78),
];
#[rustfmt::skip]
const SOLO: &[Step] = &[
    (0, 3, 71, 92), (4, 2, 69, 78), (6, 4, 66, 86), (11, 2, 62, 73), (14, 2, 69, 84),
    (16, 3, 70, 92), (19, 1, 69, 72), (20, 3, 67, 86), (24, 2, 64, 79), (28, 3, 62, 83),
    (32, 4, 61, 88), (36, 2, 64, 74), (39, 2, 66, 82), (42, 2, 68, 79), (44, 4, 69, 86),
    (48, 2, 71, 91), (51, 2, 69, 75), (54, 2, 67, 84), (57, 2, 63, 82), (60, 3, 59, 77),
];

pub(super) fn song() -> Project {
    let mut flute = track("Bamboo", 4, bamboo_flute(), 0.73, -0.09, [0.38, 0.12]);
    let mut guitar = track("Nylon", 0, nylon_study(), 0.76, 0.33, [0.27, 0.08]);
    let mut keys = track("Felt piano", 3, felt_piano(), 0.6, -0.29, [0.31, 0.]);
    let mut bass = track("Flatwound", 2, flatwound(), 0.81, 0., [0.03, 0.]);
    let mut kit = track("Brush kit", 7, velvet_kit(), 0.54, 0., [0.16, 0.]);
    let mut cymbals = track("Ride", 1, tack_box(), 0.69, 0.21, [0.31, 0.]);
    let mut strings = track("Violas", 6, bowed_linen(), 0.72, -0.19, [0.37, 0.]);
    flute
        .inserts
        .push(effect(EffectKind::Reverb, 0.19, 0.56, 0.61, 0.56));
    guitar.automation.push(curve(
        Param::Tone,
        &[
            (0., 0.14),
            (7., 0.16),
            (8., 0.42),
            (13., 0.39),
            (16., 0.16),
            (23., 0.29),
        ],
    ));
    kit.inserts
        .push(effect(EffectKind::Filter, 0.89, 0.12, 0.85, 0.));
    cymbals
        .inserts
        .push(effect(EffectKind::Filter, 0.78, 0.18, 0.89, 0.));
    bass.inserts
        .push(effect(EffectKind::Drive, 0.21, 0.27, 0.29, 0.61));

    line(part(&mut flute, "Whistle", 0, 4), 0, WHISTLE);
    line(part(&mut flute, "Window", 4, 4), 0, WINDOW);
    line(
        part(&mut flute, "Breath", 12, 4),
        0,
        &[
            (6, 6, 67, 74),
            (13, 3, 71, 82),
            (16, 5, 73, 85),
            (22, 3, 71, 73),
            (28, 3, 69, 77),
            (33, 6, 72, 85),
            (40, 3, 71, 78),
            (44, 2, 69, 75),
            (48, 6, 67, 81),
            (57, 4, 64, 73),
        ],
    );
    line(part(&mut flute, "Reprise", 16, 4), 0, WHISTLE);
    let home = part(&mut flute, "Come home", 20, 4);
    line(home, 0, &WINDOW[..8]);
    line(
        home,
        0,
        &[
            (32, 3, 73, 81),
            (35, 2, 71, 73),
            (38, 5, 69, 85),
            (44, 2, 66, 74),
            (48, 10, 62, 83),
        ],
    );

    for start in (0..24).step_by(4) {
        let bridge = (8..16).contains(&start);
        let ending = start == 20;
        let changes = if bridge { BRIDGE } else { VERSE };
        let piano = part(
            &mut keys,
            match start {
                8 => "Borrowed iv",
                12 => "Two five",
                20 => "D6/9",
                _ => "Backbeat",
            },
            start,
            4,
        );
        let low = part(&mut bass, if bridge { "Walk" } else { "Lean" }, start, 4);
        let pick = part(
            &mut guitar,
            if start == 8 { "Solo" } else { "Thumb" },
            start,
            4,
        );
        let pickup = if start == 8 { 2 } else { 0 };
        let drum = part(
            &mut kit,
            if bridge { "Cross stick" } else { "Soft shoe" },
            start + pickup,
            4 - pickup,
        );
        let ride = part(
            &mut cymbals,
            if bridge { "Shaker" } else { "Skip" },
            start + pickup,
            4 - pickup,
        );
        if start == 8 {
            line(pick, 0, SOLO);
        }
        for b in 0..4 {
            let bar = start + b;
            let s = b * 16;
            let i = (bar % 8) as usize;
            let (root, v) = if bar == 23 { D6 } else { changes[i] };
            let next = match bar {
                7 => G9.0,
                15 => D6.0,
                _ => changes[(i + 1) % 8].0,
            };
            if bar == 23 {
                chord(piano, s, 15, &v, 80);
                note(low, s, 14, root, 85);
                line(pick, s, &[(1, 9, 57, 73), (3, 9, 66, 85), (5, 9, 71, 74)]);
                continue;
            }
            if bar == 7 || bar == 15 {
                chord(piano, s, 6, &v, 73);
                chord(piano, s + 8, 7, &A13.1, 79);
                line(
                    low,
                    s,
                    &[(0, 6, 40, 85), (8, 5, 33, 89), (14, 2, next - 1, 71)],
                );
            } else {
                chord(piano, s + b % 2 * 2, 6, &v, 75);
                if start != 8 {
                    chord(piano, s + 9, 4, &v, if bridge { 68 } else { 61 });
                }
                let approach = if next > root { next - 1 } else { next + 1 };
                let fifth = match bar {
                    1 | 17 => 37,
                    14 => 36,
                    _ => root + 7,
                };
                line(
                    low,
                    s,
                    &[
                        (0, if bridge { 5 } else { 7 }, root, 92),
                        (8, 4, fifth, 78),
                        (14, 2, approach, 71),
                    ],
                );
                if bridge {
                    note(low, s + 5, 2, root + 12, 64);
                }
            }
            if start != 8 {
                let end = if bar == 7 || bar == 15 { A13.1 } else { v };
                line(
                    pick,
                    s,
                    &[
                        (0, 4, root + 12, 82),
                        (3, 4, v[1], 72),
                        (6, 4, v[3], 82),
                        (9, 4, end[2], 68),
                        (12, 4, end[1], 76),
                    ],
                );
            }
            if b < pickup {
                continue;
            }
            let last = ending && b == 2;
            let b = b - pickup;
            hits(
                drum,
                b,
                35,
                if last {
                    "7... .... .... ...."
                } else {
                    "7... ...4 ..5. ...."
                },
            );
            hits(
                drum,
                b,
                37,
                if last {
                    ".... 6... .... ...."
                } else {
                    ".... 6... ...2 7..."
                },
            );
            if !last {
                if bridge {
                    hits(ride, b, 70, ".3.4 .5.3 .3.4 .5.3");
                } else {
                    hits(ride, b, 51, "5... 6..3 5... 6..4");
                    hits(ride, b, 44, ".... 4... .... 5...");
                }
            }
        }
    }
    for (start, intervals) in [
        (8, [[59, 66], [58, 64], [57, 61], [57, 63]]),
        (12, [[55, 62], [55, 61], [57, 60], [55, 59]]),
        (20, [[59, 62], [59, 62], [57, 61], [57, 64]]),
    ] {
        let pad = part(&mut strings, "Inner voices", start, 4);
        for (b, pair) in (0..4).zip(intervals) {
            chord(pad, b * 16, 16, &pair, 69);
        }
    }
    lay_back(&mut kit, 37, 0.033);
    lay_back(&mut cymbals, 70, 0.017);
    for clip in &mut keys.clips {
        for n in &mut clip.notes {
            n.start += 0.044;
        }
    }
    let mut project = songbook_entry(
        "Porch Swing",
        88.,
        24,
        0.45,
        vec![flute, guitar, keys, bass, kit, cymbals, strings],
    );
    project.master = 0.91;
    project
        .inserts
        .push(effect(EffectKind::Compressor, 0.42, 0.33, 0.6, 0.56));
    project
}
