use super::{patches::*, *};
use EffectKind::*;

#[rustfmt::skip]
const RIFF: &[Step] = &[
    (1, 5, 28, 95), (7, 1, 40, 69), (9, 2, 29, 87), (12, 3, 28, 91),
    (16, 2, 28, 88), (19, 4, 31, 93), (25, 4, 28, 84), (30, 1, 40, 74),
    (33, 6, 29, 96), (40, 1, 41, 72), (42, 4, 36, 88),
    (48, 3, 33, 92), (54, 2, 31, 83), (57, 3, 29, 89), (62, 2, 35, 79),
];
#[rustfmt::skip]
const CROSSING: &[Step] = &[
    (0, 3, 36, 90), (5, 2, 43, 75), (7, 2, 35, 91), (10, 5, 36, 95),
    (17, 4, 33, 89), (22, 1, 45, 79), (24, 3, 33, 86), (29, 2, 31, 83),
    (32, 4, 29, 96), (38, 5, 41, 81), (45, 2, 36, 78),
    (49, 4, 28, 94), (55, 2, 40, 76), (58, 4, 31, 85),
];
#[rustfmt::skip]
const BEACON: &[Step] = &[
    (0, 3, 76, 86), (6, 2, 71, 74), (9, 2, 72, 81), (14, 2, 71, 69),
    (18, 3, 67, 85), (24, 5, 64, 91),
    (32, 3, 77, 89), (38, 2, 72, 78), (41, 2, 69, 81), (46, 2, 67, 68),
    (50, 3, 64, 84), (56, 5, 65, 86), (62, 2, 59, 77),
];

fn breaks(kit: &mut Track, hats: &mut Track, start: u8) {
    let half = (16..24).contains(&start);
    let drum = part(kit, if half { "Half speed" } else { "Break" }, start, 4);
    let top = part(hats, if half { "Loose" } else { "Shunt" }, start, 4);
    if start.is_multiple_of(8) {
        note(top, 0, 1, 49, 72);
    }
    for b in 0..4 {
        let end = start + b == 31;
        if end {
            hits(drum, b, 36, "9... .... 9... ....");
            hits(drum, b, 40, ".... 9... .... ....");
            hits(top, b, 49, ".... .... 7... ....");
        } else if half {
            if start == 20 {
                hits(drum, b, 36, "9... ..6. .... .7..");
            }
            hits(drum, b, 39, ".... .... 9... ...3");
            hits(top, b, 42, "..5. ..4. ..6. ..43");
            if b == 3 {
                hits(drum, b, 38, ".... .... .... 4678");
            }
        } else {
            let kick = match (start / 4 + b) % 4 {
                0 => "9... .... ..8. ....",
                1 => "9..6 .... ..8. ...5",
                2 => "9... ...7 ..8. ....",
                _ => "9... ..8. .7.. ..6.",
            };
            hits(drum, b, 36, kick);
            hits(
                drum,
                b,
                40,
                if b % 2 == 0 {
                    ".... 9..3 .2.. 8..."
                } else {
                    "...2 8... .3.. 9.3."
                },
            );
            if b == 3 {
                hits(drum, b, 38, ".... ..3. ...4 .456");
            }
            if start >= 24 {
                hits(drum, b, 39, ".... 5... .... 6...");
            }
            hits(
                top,
                b,
                42,
                if b % 2 == 0 {
                    "635. .4.3 6353 .4.3"
                } else {
                    "5.63 .453 6.54 .4.3"
                },
            );
            hits(
                top,
                b,
                46,
                if b % 2 == 0 {
                    ".... ..6. .... ..7."
                } else {
                    ".... .... .... ..6."
                },
            );
            if (8..16).contains(&start) {
                hits(top, b, 70, ".3.4 .3.5 .3.4 .3.5");
            }
        }
    }
}

fn chatter(noise: &mut Track, bar: u8, strokes: u8) {
    let clip = part(noise, "Ratchet", bar, 1);
    let dt = 1. / f64::from(strokes);
    for i in 0..strokes {
        clip.notes.push(Note {
            id: 0,
            start: 3. + f64::from(i) * dt,
            length: dt * 0.72,
            pitch: [64, 59, 65, 64][i as usize % 4],
            velocity: 0.49 + 0.46 * f32::from(i) / f32::from(strokes),
        });
    }
}

pub(super) fn song() -> Project {
    let mut bass = track("Pylon", 5, pylon(), 1.05, 0., [0., 0.]);
    let mut kit = track("Breaks", 8, alley_kit(), 0.79, 0., [0.06, 0.]);
    let mut hats = track("Metal", 2, tack_box(), 0.91, -0.14, [0.16, 0.06]);
    let mut horn = track("Freight", 9, ferry_horn(), 1.1, -0.39, [0.42, 0.26]);
    let mut beacon = track("Beacon", 0, pinball(), 1.35, 0.41, [0.26, 0.13]);
    let mut pad = track("Fog", 6, paper_choir(), 0.75, 0.07, [0.52, 0.17]);
    let mut noise = track("Ratchets", 3, broken_radio(), 1.04, 0., [0.19, 0.32]);
    let mut sub = track("Drop", 4, knock(), 0.96, 0., [0., 0.]);
    let mut sweep = track("Arc", 1, long_fuse(), 0.49, 0.17, [0.36, 0.]);

    bass.automation.push(curve(
        Param::Motion,
        &[
            (0., 0.2),
            (2., 0.86),
            (3.9, 0.32),
            (5., 0.99),
            (7., 0.1),
            (10., 0.79),
            (13., 0.22),
            (15.9, 0.93),
            (20., 0.05),
            (23., 0.98),
            (24., 0.42),
            (27., 0.96),
            (29., 0.33),
            (31., 0.89),
        ],
    ));
    bass.automation.push(curve(
        Param::Tone,
        &[
            (0., 0.32),
            (6., 0.39),
            (8., 0.18),
            (15., 0.53),
            (20., 0.09),
            (24., 0.39),
            (31.5, 0.48),
        ],
    ));
    kit.inserts.push(effect(Filter, 0.85, 0.12, 0.94, 0.));
    kit.inserts.push(effect(Drive, 0.19, 0.41, 0.68, 0.52));
    hats.inserts.push(effect(Filter, 0.9, 0.11, 0.94, 0.));
    horn.inserts.push(effect(Chorus, 0.29, 0.48, 0.6, 0.31));
    beacon.inserts.push(effect(Delay, 0.24, 0.53, 0.44, 0.375));
    beacon.automation.push(curve(
        Param::Pan,
        &[
            (4., 0.42),
            (7., -0.35),
            (10., 0.55),
            (24., 0.41),
            (29., -0.31),
            (31., 0.52),
        ],
    ));
    pad.automation.push(curve(
        Param::Morph,
        &[
            (0., 0.12),
            (13., 0.55),
            (16., 0.21),
            (22., 0.96),
            (29., 0.34),
        ],
    ));
    noise.inserts.push(effect(Chorus, 0.38, 0.73, 0.49, 0.69));

    for bar in (0..32).step_by(4) {
        breaks(&mut kit, &mut hats, bar);
        match bar {
            16 => (),
            20 => line(
                part(&mut bass, "Throttle", bar, 4),
                0,
                &[
                    (0, 11, 36, 82),
                    (16, 11, 33, 86),
                    (32, 8, 29, 92),
                    (44, 3, 41, 72),
                    (48, 6, 28, 89),
                    (56, 2, 40, 78),
                ],
            ),
            8 | 12 => line(part(&mut bass, "Crossing", bar, 4), 0, CROSSING),
            28 => {
                let tail = part(&mut bass, "Full stop", bar, 4);
                line(tail, 0, &RIFF[..11]);
                line(
                    tail,
                    0,
                    &[(48, 3, 33, 92), (53, 2, 29, 84), (56, 5, 28, 98)],
                );
            }
            _ => line(part(&mut bass, "Low gear", bar, 4), 0, RIFF),
        }
    }
    for bar in [0, 12, 16, 24] {
        let c = part(&mut horn, "Horn", bar, 4);
        let roots = if bar == 12 {
            [48, 45, 41, 40]
        } else {
            [40, 43, 41, 45]
        };
        for (b, key) in (0..4).zip(roots) {
            note(c, b * 16, if b % 2 == 0 { 11 } else { 6 }, key + 12, 83);
        }
    }
    for bar in [4, 24] {
        line(part(&mut beacon, "Signal", bar, 4), 0, BEACON);
    }
    line(
        part(&mut beacon, "Blink", 8, 4),
        0,
        &[
            (1, 5, 72, 94),
            (9, 2, 67, 79),
            (13, 2, 71, 86),
            (16, 4, 69, 91),
            (27, 2, 64, 83),
            (30, 2, 67, 75),
            (32, 6, 65, 88),
            (42, 2, 60, 79),
            (46, 2, 65, 76),
            (48, 8, 64, 88),
        ],
    );
    line(part(&mut beacon, "Brake", 28, 4), 0, &BEACON[..10]);
    for bar in [8, 16, 20, 28] {
        let atmosphere = part(&mut pad, "Haze", bar, 4);
        let chords = if bar == 16 || bar == 28 {
            [[55, 59, 64], [55, 59, 62], [57, 60, 64], [55, 59, 64]]
        } else {
            [[55, 59, 64], [57, 60, 64], [57, 60, 65], [55, 59, 64]]
        };
        for (b, notes) in (0..4).zip(chords) {
            chord(atmosphere, b * 16, 15, &notes, 72);
        }
    }
    line(
        part(&mut sub, "Kick tails", 16, 4),
        0,
        &[
            (0, 9, 28, 95),
            (13, 2, 40, 74),
            (16, 8, 31, 91),
            (27, 3, 35, 85),
            (32, 9, 29, 93),
            (46, 2, 41, 74),
            (48, 6, 33, 92),
            (58, 4, 28, 84),
        ],
    );
    for (bar, count) in [
        (3, 6),
        (7, 8),
        (11, 4),
        (15, 8),
        (19, 6),
        (23, 12),
        (27, 6),
        (30, 8),
    ] {
        chatter(&mut noise, bar, count);
    }
    for bar in [5, 13, 21] {
        note(part(&mut sweep, "Charge", bar, 3), 0, 46, 40, 85);
    }
    lay_back(&mut kit, 40, 0.014);
    lay_back(&mut kit, 39, 0.039);
    let mut project = songbook_entry(
        "Switchyard",
        168.,
        32,
        0.055,
        vec![bass, kit, hats, horn, beacon, pad, noise, sub, sweep],
    );
    project.master = 0.93;
    project
        .inserts
        .push(effect(Compressor, 0.58, 0.43, 0.35, 0.27));
    project
}
