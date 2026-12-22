use super::{patches::*, *};
use EffectKind::*;

const GB: [u8; 4] = [53, 56, 58, 61];
const AB: [u8; 4] = [54, 58, 60, 65];
const BBM: [u8; 4] = [56, 60, 61, 65];
const FM: [u8; 4] = [55, 56, 60, 63];
const EBM: [u8; 4] = [54, 58, 61, 65];
const DB: [u8; 4] = [53, 56, 60, 63];
const F7: [u8; 4] = [57, 60, 63, 66];
const ABSUS: [u8; 4] = [54, 58, 61, 63];

#[rustfmt::skip]
const CALL: &[Step] = &[
    (0, 3, 73, 95), (3, 2, 70, 80), (6, 1, 68, 71), (7, 4, 70, 93),
    (12, 1, 65, 72), (13, 1, 68, 76), (14, 2, 70, 86), (16, 5, 72, 95),
    (21, 1, 73, 68), (22, 2, 72, 75),
    (32, 3, 77, 88), (35, 2, 73, 76), (38, 1, 72, 65), (39, 4, 73, 92),
    (44, 2, 70, 82), (46, 2, 72, 85), (48, 3, 68, 91), (51, 1, 67, 74), (52, 5, 65, 83),
];
#[rustfmt::skip]
const TURN: &[Step] = &[
    (0, 3, 73, 93), (3, 2, 70, 78), (6, 1, 68, 70), (7, 4, 70, 93),
    (11, 1, 73, 67), (12, 2, 77, 87), (15, 4, 75, 92), (19, 2, 73, 83), (22, 2, 70, 72),
    (31, 1, 68, 67), (32, 3, 72, 91), (35, 2, 70, 80), (38, 1, 68, 74),
    (39, 3, 65, 88), (42, 2, 68, 86), (46, 2, 72, 79), (48, 7, 73, 95),
];
#[rustfmt::skip]
const ECHO: &[Step] = &[
    (24, 3, 65, 86), (27, 1, 63, 69), (28, 2, 60, 81), (30, 1, 58, 65),
    (56, 3, 56, 82), (59, 1, 60, 66), (60, 2, 63, 80), (62, 2, 65, 87),
];
#[rustfmt::skip]
const REPLY: &[Step] = &[
    (23, 3, 58, 86), (26, 2, 61, 72), (28, 2, 65, 83),
    (54, 2, 68, 74), (56, 3, 65, 89), (59, 1, 63, 72), (60, 3, 61, 84),
];

struct Band {
    lead: Track,
    vox: Track,
    kit: Track,
    bass: Track,
    keys: Track,
    tops: Track,
    pad: Track,
    string: Track,
    bells: Track,
    air: Track,
}

pub(super) fn song() -> Project {
    let mut lead = track("Call sign", 0, sugar_reed(), 1.07, -0.09, [0.24, 0.23]);
    lead.inserts.push(effect(Chorus, 0.18, 0.33, 0.65, 0.35));
    lead.automation.push(curve(
        Param::Delay,
        &[
            (0., 0.19),
            (6., 0.19),
            (7.5, 0.46),
            (9., 0.19),
            (20., 0.29),
            (24., 0.12),
            (30., 0.19),
            (32., 0.65),
            (40., 0.48),
            (44., 0.17),
            (51., 0.18),
            (55., 0.51),
        ],
    ));
    let mut vox = track("Vox chops", 1, apricot_vox(), 0.55, 0.15, [0.29, 0.24]);
    vox.automation.push(curve(
        Param::Tone,
        &[
            (0., 0.87),
            (7.8, 0.87),
            (8., 0.48),
            (12., 0.74),
            (16., 0.92),
            (32., 0.68),
            (39., 0.44),
            (43., 0.96),
        ],
    ));
    let mut kit = track("Kick & snap", 2, pocket_kit(), 0.68, 0., [0.05, 0.]);
    kit.inserts.push(effect(Filter, 0.9, 0.17, 0.93, 0.));
    kit.inserts.push(effect(Compressor, 0.48, 0.45, 0.12, 0.25));
    let mut bass = track("Heel bass", 3, heel_click(), 0.59, 0., [0., 0.]);
    bass.inserts.push(effect(Drive, 0.36, 0.4, 0.6, 0.81));
    let mut keys = track("Tines", 4, linen_tines(), 0.79, -0.27, [0.28, 0.11]);
    keys.inserts.push(effect(Chorus, 0.41, 0.42, 0.6, 0.31));
    let mut tops = track("Hi-hats", 5, tack_box(), 1., 0.16, [0.2, 0.04]);
    tops.inserts.push(effect(Filter, 0.81, 0.13, 0.915, 0.03));
    let mut pad = track("Horizon", 6, half_light(), 0.69, 0.08, [0.31, 0.]);
    pad.automation.push(curve(
        Param::Tone,
        &[
            (4., 0.29),
            (8., 0.5),
            (16., 0.27),
            (22., 0.61),
            (24., 0.38),
            (32., 0.49),
            (34., 0.2),
            (42., 0.63),
            (44., 0.45),
            (54., 0.51),
            (56., 0.13),
        ],
    ));
    let string = track("Wire harp", 7, silk_wire(), 0.76, 0.38, [0.28, 0.43]);
    let bells = track("Dial light", 8, glass_mallets(), 0.68, -0.32, [0.43, 0.36]);
    let mut air = track("Static", 9, sea_spray(), 0.42, 0., [0.38, 0.07]);
    air.automation.push(curve(
        Param::Tone,
        &[
            (6., 0.16),
            (8., 0.88),
            (14., 0.17),
            (16., 0.84),
            (22., 0.17),
            (23.75, 0.94),
            (30., 0.15),
            (32., 0.74),
            (42., 0.12),
            (43.75, 0.96),
            (50., 0.15),
            (52., 0.85),
        ],
    ));
    let mut band = Band {
        lead,
        vox,
        kit,
        bass,
        keys,
        tops,
        pad,
        string,
        bells,
        air,
    };
    refrain(&mut band, 0);
    sidewalk(&mut band);
    lift(&mut band, 16);
    lift(&mut band, 20);
    refrain(&mut band, 24);
    interlude(&mut band);
    lift(&mut band, 40);
    refrain(&mut band, 44);
    sign_off(&mut band);
    lay_back(&mut band.kit, 38, 0.012);
    lay_back(&mut band.kit, 39, 0.033);
    lay_back(&mut band.tops, 70, 0.026);
    let Band {
        lead,
        vox,
        kit,
        bass,
        keys,
        tops,
        pad,
        string,
        bells,
        air,
    } = band;
    let mut project = songbook_entry(
        "Apricot Radio",
        124.,
        56,
        0.23,
        vec![lead, vox, kit, bass, keys, tops, pad, string, bells, air],
    );
    project
        .inserts
        .push(effect(Compressor, 0.46, 0.33, 0.57, 0.44));
    project
}

fn swell(air: &mut Track, start: u8, steps: u8) {
    note(part(air, "Swell", start, 2), 0, steps, 48, 83);
}

fn sidewalk(band: &mut Band) {
    for bar in [8, 12] {
        let drums = part(&mut band.kit, "Two step", bar, 4);
        let top = part(&mut band.tops, "Brush", bar, 4);
        let comp = part(&mut band.keys, "Descending", bar, 4);
        let low = part(&mut band.bass, "Walk down", bar, 4);
        for (b, (root, voicing)) in (0..4).zip([(34, BBM), (32, DB), (30, GB), (29, F7)]) {
            hits(
                drums,
                b,
                36,
                if b.is_multiple_of(2) {
                    "9... ...7 ..8. ...."
                } else {
                    "9..6 .... .8.. ..6."
                },
            );
            hits(drums, b, 37, ".... 8... .... 7...");
            hits(drums, b, 38, ".... ..2. ...2 6...");
            hits(top, b, 42, ".26. .4.. ..7. .3.4");
            hits(top, b, 70, "...4 ..5. .4.4 ..5.");
            let s = b * 16;
            chord(comp, s, 7, &voicing, 74);
            chord(comp, s + 10, 4, &voicing, 69);
            line(
                low,
                s,
                &[
                    (0, 5, root, 89),
                    (6, 1, root + 12, 70),
                    (7, 2, root + 7, 81),
                    (10, 3, root, 90),
                    (14, 1, root + 12, 73),
                ],
            );
        }
        line(
            part(&mut band.vox, "Chatter", bar, 4),
            0,
            &[
                (2, 3, 61, 88),
                (5, 1, 60, 71),
                (6, 3, 58, 84),
                (10, 2, 56, 75),
                (14, 4, 60, 89),
                (20, 2, 61, 75),
                (22, 2, 63, 84),
                (34, 3, 65, 86),
                (37, 1, 63, 73),
                (38, 3, 61, 85),
                (42, 2, 58, 79),
                (46, 5, 60, 91),
                (54, 2, 57, 79),
            ],
        );
    }
    line(
        part(&mut band.string, "Cutouts", 8, 4),
        0,
        &[
            (0, 3, 65, 87),
            (12, 2, 68, 81),
            (24, 3, 65, 86),
            (27, 2, 63, 78),
            (30, 2, 60, 79),
            (32, 2, 61, 88),
            (44, 2, 65, 82),
            (56, 3, 66, 83),
            (59, 2, 63, 75),
            (62, 2, 60, 84),
        ],
    );
    line(
        part(&mut band.lead, "Answer", 12, 4),
        0,
        &[
            (10, 3, 65, 82),
            (13, 1, 68, 74),
            (14, 5, 70, 88),
            (25, 2, 68, 79),
            (28, 3, 65, 81),
            (32, 7, 61, 79),
            (47, 1, 66, 72),
            (48, 5, 65, 83),
            (56, 2, 63, 78),
            (59, 2, 60, 76),
            (62, 2, 57, 83),
        ],
    );
    swell(&mut band.air, 14, 32);
}

fn lift(band: &mut Band, bar: u8) {
    let changes = if bar == 20 {
        [(34, BBM), (29, DB), (30, GB), (29, F7)]
    } else {
        [(39, EBM), (29, FM), (30, GB), (32, ABSUS)]
    };
    let pad = part(&mut band.pad, "Up the dial", bar, 4);
    let arp = part(&mut band.string, "Three over", bar, 4);
    let bass = part(&mut band.bass, "Long steps", bar, 4);
    let kit = part(&mut band.kit, "Count in", bar, 4);
    let tops = part(&mut band.tops, "Lift", bar, 4);
    for (b, (root, voicing)) in (0..4).zip(changes) {
        let s = b * 16;
        let stop = b == 3 && bar != 16;
        chord(pad, s, if stop { 12 } else { 16 }, &voicing, 76);
        line(bass, s, &[(0, 7, root, 91), (8, 3, root + 12, 79)]);
        if !stop {
            note(bass, s + 13, 3, root + 7, 75);
        }
        for j in (0..if stop { 12 } else { 16 }).filter(|j| (s + j) % 3 == 0) {
            let i = ((s + j) / 3) as usize % 4;
            note(arp, s + j, 1, voicing[i] + 12, [89, 74, 80, 77][i]);
        }
        if bar != 40 || b > 0 {
            hits(
                kit,
                b,
                36,
                if stop {
                    "9... 8... .... ...."
                } else {
                    "9... 8... 8... 8..."
                },
            );
        }
        hits(
            kit,
            b,
            39,
            if stop {
                ".... 8... .... ...."
            } else {
                ".... 7... .... 8..."
            },
        );
        if stop {
            hits(kit, b, 38, "4.5. 6.6. 7789 ....");
            hits(tops, b, 46, "..5. ..6. .... ....");
        } else {
            hits(tops, b, 46, "..5. ..5. ..6. ..6.");
            hits(tops, b, 70, ".4.3 .4.3 .4.3 .5.4");
        }
    }
    if bar == 20 {
        line(
            part(&mut band.lead, "Redial", bar, 4),
            0,
            &[
                (0, 8, 70, 89),
                (10, 3, 73, 84),
                (14, 6, 72, 86),
                (22, 3, 68, 77),
                (26, 4, 65, 82),
                (32, 5, 68, 85),
                (38, 5, 70, 87),
                (44, 3, 73, 79),
                (48, 6, 72, 86),
                (55, 3, 69, 81),
            ],
        );
    } else {
        line(
            part(&mut band.lead, "Upstream", bar, 4),
            0,
            &[
                (0, 6, 65, 85),
                (6, 2, 63, 72),
                (10, 3, 61, 79),
                (14, 8, 63, 87),
                (23, 1, 63, 70),
                (24, 4, 65, 82),
                (30, 6, 68, 89),
                (38, 2, 65, 79),
                (42, 3, 68, 84),
                (46, 6, 70, 89),
                (54, 4, 68, 77),
            ],
        );
    }
    if bar != 16 {
        swell(&mut band.air, bar + 2, 29);
        line(
            part(&mut band.vox, "Hey", bar + 3, 1),
            0,
            &[(12, 1, 60, 80), (14, 2, 65, 91)],
        );
    }
}

fn interlude(band: &mut Band) {
    let changes = [
        (37, DB),
        (36, [54, 58, 60, 63]),
        (29, F7),
        (34, BBM),
        (30, GB),
        (32, AB),
        (34, BBM),
        (29, DB),
    ];
    for bar in [32, 36] {
        let pad = part(&mut band.pad, "Airwaves", bar, 4);
        let keys = part(&mut band.keys, "Slow glass", bar, 4);
        let chime = part(&mut band.bells, "Distant", bar, 4);
        for b in 0..4 {
            let (root, voicing) = changes[(bar + b - 32) as usize];
            let s = b * 16;
            chord(pad, s, 16, &voicing, 73);
            note(keys, s, 12, root + 12, 83);
            chord(keys, s + 3, 9, &voicing, 68);
            note(chime, s, 6, voicing[3] + 12, 78);
            note(chime, s + 10, 5, voicing[1] + 12, 71);
        }
    }
    line(
        part(&mut band.vox, "Hush", 34, 2),
        0,
        &[
            (6, 3, 57, 79),
            (10, 3, 60, 75),
            (14, 5, 63, 80),
            (22, 4, 61, 83),
            (28, 3, 58, 72),
        ],
    );
    let drum = part(&mut band.kit, "Half time", 36, 4);
    let top = part(&mut band.tops, "Ticks", 36, 4);
    let bass = part(&mut band.bass, "Undertow", 36, 4);
    for b in 0..4 {
        hits(drum, b, 36, "8... ..6. .... ..5.");
        hits(drum, b, 37, ".... .... 8... ...3");
        hits(top, b, 42, "4.3. 5..3 4.3. 6.3.");
        let (root, _) = changes[4 + b as usize];
        note(bass, b * 16, 11, root, 82);
    }
    line(
        part(&mut band.string, "Rebuild", 36, 4),
        0,
        &[
            (3, 3, 61, 87),
            (7, 2, 65, 81),
            (10, 3, 68, 90),
            (15, 1, 70, 70),
            (16, 3, 72, 89),
            (22, 3, 68, 80),
            (25, 2, 66, 74),
            (28, 3, 63, 84),
            (32, 3, 65, 83),
            (37, 2, 68, 77),
            (40, 3, 70, 83),
            (46, 2, 72, 75),
            (48, 3, 73, 91),
            (51, 2, 72, 76),
            (54, 3, 68, 88),
            (57, 2, 65, 79),
            (60, 3, 63, 84),
        ],
    );
}

fn sign_off(band: &mut Band) {
    let keys = part(&mut band.keys, "Home", 52, 4);
    let pad = part(&mut band.pad, "Last light", 52, 4);
    let bass = part(&mut band.bass, "Land", 52, 4);
    for (s, root, voicing, length) in [(0, 30, GB, 15), (16, 32, AB, 15), (32, 37, DB, 25)] {
        chord(keys, s, length, &voicing, 78);
        chord(pad, s, length, &voicing, 69);
        note(bass, s, length, root, 83);
    }
    let drums = part(&mut band.kit, "Last break", 52, 2);
    hits(drums, 0, 36, "9... ..7. .8.. ..7.");
    hits(drums, 1, 36, "9... ..7. .... ....");
    hits(drums, 0, 39, ".... 7... .... 7...");
    hits(drums, 1, 37, ".... 8... .... ....");
    note(part(&mut band.tops, "Crash", 54, 1), 0, 1, 49, 59);
    line(
        part(&mut band.vox, "Goodbye", 52, 2),
        0,
        &[
            (0, 3, 61, 88),
            (3, 2, 58, 77),
            (6, 1, 56, 69),
            (7, 4, 58, 87),
            (12, 2, 53, 75),
            (14, 2, 56, 80),
            (16, 5, 60, 87),
        ],
    );
    line(
        part(&mut band.lead, "Sign off", 53, 2),
        0,
        &[
            (7, 3, 68, 84),
            (10, 2, 70, 77),
            (14, 2, 72, 81),
            (16, 9, 73, 86),
        ],
    );
    line(
        part(&mut band.bells, "Clear", 54, 2),
        0,
        &[(0, 6, 77, 83), (6, 5, 75, 71), (10, 10, 73, 82)],
    );
}

fn refrain(band: &mut Band, start: u8) {
    let Band {
        lead,
        vox,
        kit,
        bass,
        keys,
        tops,
        pad,
        string,
        bells,
        air,
    } = band;
    let name = match start {
        0 => "Call sign",
        24 => "Both feet",
        _ => "Full color",
    };
    for (bar, name, call, answer) in [(start, name, CALL, ECHO), (start + 4, "Turn", TURN, REPLY)] {
        let c = part(lead, name, bar, 4);
        line(c, 0, call);
        if start != 0 && bar == start + 4 {
            line(c, 0, &[(56, 2, 72, 79), (59, 1, 70, 67), (60, 3, 68, 85)]);
        }
        let response = part(vox, if bar == start { "Hello" } else { "Copy" }, bar, 4);
        line(response, 0, answer);
        if start == 44 {
            line(
                response,
                0,
                &[(3, 1, 58, 64), (6, 1, 56, 63), (7, 3, 58, 72)],
            );
        }
    }

    for (offset, chords, roots) in [
        (0, [GB, AB, BBM, FM], [30, 32, 34, 29]),
        (4, [GB, EBM, AB, DB], [30, 39, 32, 37]),
    ] {
        let bar = start + offset;
        let drums = part(
            kit,
            if start == 24 {
                "Four floor"
            } else if offset == 0 {
                "Pocket"
            } else {
                "Double up"
            },
            bar,
            4,
        );
        let low = part(
            bass,
            if offset == 0 { "Skip step" } else { "Octaves" },
            bar,
            4,
        );
        let comp = part(
            keys,
            if offset == 0 {
                "Gb / Ab / Bbm / Fm"
            } else {
                "Gb / Ebm / Ab / Db"
            },
            bar,
            4,
        );
        let hat = part(tops, if offset == 0 { "Hiss" } else { "Sizzle" }, bar, 4);
        if start != 0 {
            note(hat, 0, 1, 49, 69);
        }
        for (i, (voicing, root)) in chords.iter().zip(roots).enumerate() {
            let b = i as u8;
            let breakbeat = match b {
                3 if start == 24 => "9... 8... 9..5 8.6.",
                _ if start == 24 => "9... 8... 9... 8...",
                0 => "9... ..8. .8.. ..7.",
                1 => "9... ...8 ..8. ....",
                2 => "9..6 ..8. .8.. ..7.",
                _ if start == 44 => "9... ..8. .76. ..6.",
                _ => "9... ..7. ..8. ....",
            };
            hits(drums, b, 36, breakbeat);
            hits(drums, b, 38, ".... 8... ...2 8...");
            hits(drums, b, 39, ".... 6... .... 7...");
            if b == 3 {
                hits(drums, b, 40, "...2 ...3 .... ..45");
                hits(drums, b, 45, ".... .... .... .6..");
            }
            hits(
                hat,
                b,
                42,
                if b.is_multiple_of(2) {
                    "5.84 .3.4 5.74 .35."
                } else {
                    "5.73 .4.2 5.85 .3.3"
                },
            );
            hits(
                hat,
                b,
                46,
                if b.is_multiple_of(2) {
                    ".... ..6. .... ...."
                } else {
                    ".... ..5. .... ..6."
                },
            );
            if offset == 4 || start == 44 {
                hits(hat, b, 70, ".4.5 .4.6 .4.5 .4.5");
            }
            let step = b * 16;
            if start == 24 {
                line(
                    low,
                    step,
                    &[
                        (1, 2, root, 93),
                        (3, 1, root + 7, 67),
                        (6, 2, root + 12, 81),
                        (9, 3, root, 88),
                        (13, 1, root + 7, 72),
                        (14, 2, root + 12, 80),
                    ],
                );
                for s in [2, 6, 10, 14] {
                    chord(comp, step + s, 2, voicing, if s == 6 { 77 } else { 68 });
                }
            } else if b.is_multiple_of(2) {
                line(
                    low,
                    step,
                    &[
                        (0, 3, root, 92),
                        (3, 2, root + 12, 72),
                        (6, 2, root, 84),
                        (9, 3, root, 88),
                        (12, 1, root + 12, 69),
                        (14, 2, root + 7, 82),
                    ],
                );
                chord(comp, step, 4, voicing, 78);
                chord(comp, step + 6, 2, voicing, 68);
                chord(comp, step + 11, 3, voicing, 74);
            } else {
                let next = if b == 3 { 30 } else { roots[i + 1] };
                line(
                    low,
                    step,
                    &[
                        (0, 4, root, 95),
                        (5, 1, root + 7, 68),
                        (7, 2, root + 12, 82),
                        (10, 3, root, 87),
                        (15, 1, next - 1, 67),
                    ],
                );
                chord(comp, step + 2, 5, voicing, 72);
                chord(comp, step + 9, 2, voicing, 70);
                chord(comp, step + 14, 2, voicing, 64);
            }
        }
    }

    if start != 0 {
        let wide = part(pad, "Wide", start, 4);
        for (step, triad) in [
            (0, [58, 65, 68]),
            (16, [60, 66, 70]),
            (32, [61, 65, 68]),
            (48, [60, 63, 68]),
        ] {
            chord(wide, step, 16, &triad, 63);
        }
    }
    let wide = part(pad, "Lift", start + 4, 4);
    for (step, triad) in [
        (0, [58, 65, 68]),
        (16, [58, 61, 65]),
        (32, [60, 66, 70]),
        (48, [60, 65, 68]),
    ] {
        chord(wide, step, 16, &triad, 67);
    }
    let pick = part(string, "Pickup", start + 6, 2);
    line(
        pick,
        0,
        &[
            (2, 2, 63, 75),
            (5, 2, 66, 80),
            (8, 2, 70, 89),
            (11, 2, 72, 78),
            (14, 2, 75, 75),
            (18, 2, 73, 85),
            (21, 2, 68, 78),
            (24, 2, 65, 74),
            (27, 2, 63, 77),
        ],
    );

    if start == 0 {
        line(
            part(bells, "Halo", 2, 2),
            0,
            &[
                (3, 5, 77, 61),
                (10, 3, 73, 64),
                (16, 5, 72, 66),
                (22, 5, 68, 68),
            ],
        );
    } else if start == 44 {
        let high = part(bells, "Skyline", start, 4);
        line(
            high,
            0,
            &[
                (0, 6, 77, 79),
                (7, 5, 73, 76),
                (16, 5, 75, 75),
                (24, 6, 72, 74),
                (32, 8, 80, 78),
                (40, 4, 77, 74),
                (48, 5, 75, 72),
                (52, 7, 72, 78),
            ],
        );
    }
    swell(air, start + 6, 32);
}
