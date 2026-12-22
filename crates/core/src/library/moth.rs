use super::{patches::*, *};

type Harmony = (u8, [u8; 4]);
const F: Harmony = (41, [53, 57, 60, 64]);
const C: Harmony = (36, [52, 55, 59, 62]);
const AM: Harmony = (33, [52, 55, 60, 64]);
const EM: Harmony = (40, [55, 59, 62, 64]);
const G: Harmony = (31, [50, 55, 57, 59]);
const DM: Harmony = (38, [53, 57, 60, 64]);

#[rustfmt::skip]
const WINGS: &[Step] = &[
    (0, 4, 76, 84), (4, 2, 74, 72), (6, 5, 72, 79),
    (12, 3, 71, 81), (16, 4, 67, 76), (22, 2, 64, 68),
    (24, 3, 72, 82), (28, 2, 71, 74), (30, 5, 69, 78),
    (36, 4, 67, 77), (40, 2, 62, 67), (42, 5, 64, 76),
];
#[rustfmt::skip]
const FALL: &[Step] = &[
    (0, 6, 77, 83), (8, 2, 76, 71), (10, 2, 74, 75),
    (12, 4, 72, 83), (16, 6, 69, 74), (22, 2, 72, 72),
    (24, 4, 71, 81), (28, 2, 67, 75), (30, 4, 64, 77),
    (36, 7, 62, 77), (44, 4, 67, 73),
];

pub(super) fn song() -> Project {
    let mut box_lid = track("Music box", 3, music_box(), 1.2, -0.14, [0.52, 0.19]);
    let mut keys = track("Felt", 1, felt_piano(), 0.67, 0.22, [0.44, 0.11]);
    let mut bow = track("Cello", 5, bowed_linen(), 1.11, -0.32, [0.39, 0.08]);
    let mut choir = track("Vowels", 2, paper_choir(), 0.66, 0.04, [0.51, 0.09]);
    let mut moth = track("Clock moth", 8, clock_moth(), 0.62, 0.17, [0.44, 0.17]);
    let mut sub = track("Pedal", 6, cellar_sub(), 0.41, 0., [0., 0.]);
    let mut wind = track("Shoreline", 4, sea_spray(), 0.32, 0., [0.47, 0.]);

    box_lid
        .inserts
        .push(effect(EffectKind::Reverb, 0.29, 0.68, 0.49, 0.86));
    choir.automation.push(curve(
        Param::Morph,
        &[
            (3., 0.15),
            (6., 0.74),
            (8., 0.51),
            (11., 0.16),
            (16., 0.87),
            (19., 0.19),
            (21., 0.07),
        ],
    ));
    moth.automation.push(curve(
        Param::Tone,
        &[(6., 0.1), (8., 0.4), (12., 0.18), (17., 0.56)],
    ));
    wind.automation.push(curve(
        Param::Tone,
        &[
            (0., 0.04),
            (1., 0.42),
            (3., 0.11),
            (9., 0.08),
            (11., 0.53),
            (14., 0.24),
            (17., 0.66),
            (20., 0.14),
        ],
    ));
    for (bar, name, changes) in [
        (0, "Wings", [F, C, AM, EM]),
        (3, "Fold", [DM, F, C, G]),
        (6, "Ascent", [F, G, AM, EM]),
        (9, "Lantern", [DM, F, AM, G]),
        (12, "Higher", [F, C, AM, EM]),
        (15, "Scatter", [DM, F, C, G]),
        (18, "Rest", [F, G, C, C]),
    ] {
        let piano = part(&mut keys, name, bar, 3);
        let mut hum = (bar != 0 && bar != 9).then(|| part(&mut choir, "Ah to oh", bar, 3));
        let mut pulse = matches!(bar, 6 | 12 | 15).then(|| part(&mut moth, "6/8", bar, 3));
        let mut floor = matches!(bar, 3 | 6 | 12 | 15).then(|| part(&mut sub, "Anchor", bar, 3));
        for (b, (root, v)) in (0..4).zip(changes) {
            let s = b * 12;
            let final_chord = bar == 18 && b >= 2;
            if final_chord && b == 3 {
                continue;
            }
            let vel = match bar {
                9 => 64,
                15 => 87,
                18 => 71,
                _ => 78,
            };
            if final_chord {
                note(piano, s, 21, root, 76);
                chord(piano, s + 2, 19, &v, 72);
            } else {
                line(
                    piano,
                    s,
                    &[
                        (0, 10, root + 12, vel),
                        (2, 6, v[1], vel - 9),
                        (4, 4, v[2], vel - 13),
                        (6, 5, v[3], vel - 2),
                        (8, 4, v[2], vel - 8),
                        (10, 2, v[1], vel - 15),
                    ],
                );
            }
            if let Some(c) = &mut hum {
                let triad = [v[0], v[2], v[3]];
                chord(c, s, if final_chord { 19 } else { 12 }, &triad, vel - 4);
            }
            if let Some(c) = &mut pulse {
                note(c, s, 12, root + 12, vel + 4);
            }
            if let Some(c) = &mut floor {
                note(c, s, 11, root, vel - 6);
            }
        }
    }
    for bar in [0, 12] {
        line(part(&mut box_lid, "Wings", bar, 3), 0, WINGS);
    }
    for bar in [3, 15] {
        line(part(&mut box_lid, "Fall", bar, 3), 0, FALL);
    }
    line(
        part(&mut box_lid, "Pinpricks", 9, 3),
        0,
        &[
            (0, 5, 69, 69),
            (10, 2, 72, 61),
            (18, 7, 76, 73),
            (34, 4, 72, 65),
            (42, 6, 71, 72),
        ],
    );
    line(
        part(&mut box_lid, "Landing", 18, 3),
        0,
        &[
            (0, 6, 69, 74),
            (8, 4, 72, 67),
            (12, 3, 71, 73),
            (16, 2, 69, 63),
            (18, 6, 67, 74),
            (24, 10, 64, 77),
            (32, 8, 60, 62),
        ],
    );
    for bar in [3, 15] {
        line(
            part(&mut bow, "Counterline", bar, 3),
            0,
            &[
                (0, 10, 50, 83),
                (10, 2, 52, 70),
                (12, 9, 53, 82),
                (22, 2, 57, 75),
                (24, 10, 55, 83),
                (36, 6, 50, 77),
                (42, 6, 47, 72),
            ],
        );
    }
    line(
        part(&mut bow, "Climb", 6, 3),
        0,
        &[
            (0, 6, 53, 82),
            (6, 4, 57, 78),
            (10, 2, 60, 72),
            (12, 9, 59, 85),
            (22, 2, 62, 72),
            (24, 7, 60, 86),
            (32, 4, 57, 78),
            (36, 11, 55, 82),
        ],
    );
    for bar in [0, 9, 15] {
        note(part(&mut wind, "Tide", bar, 3), 0, 40, 38, 74);
    }
    let mut project = songbook_entry(
        "Moth Atlas",
        80.,
        21,
        0.,
        vec![box_lid, keys, bow, choir, moth, sub, wind],
    );
    project.loop_end = 24.;
    project.master = 1.12;
    project
}
