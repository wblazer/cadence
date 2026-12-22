use cadence_core::Instrument;
use rune::Icon;

macro_rules! stroke {
    ($($id:ident: $path:literal),+ $(,)?) => {
        $(pub static $id: Icon = Icon {
            name: concat!("cadence-",stringify!($id)), view: 24.,
            body: concat!(r#"<path fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" d=""#,$path,r#""/>"#),
        };)+
    };
}

macro_rules! solid {
    ($($id:ident: $path:literal),+ $(,)?) => {
        $(pub static $id: Icon = Icon {
            name: concat!("cadence-",stringify!($id)), view: 24.,
            body: concat!(r#"<path fill="currentColor" d=""#,$path,r#""/>"#),
        };)+
    };
}

solid! {
    BRAND:"M1 14.4 5.4 5a2.25 2.25 0 0 1 4.2 1.7l-4.5 9.6A2.25 2.25 0 0 1 1 14.4ZM7.2 17.3 13.6 3.6a2.25 2.25 0 0 1 4.1 1.9L11.3 19.2a2.25 2.25 0 1 1-4.1-1.9ZM14.7 17.5 19 8.3a2.25 2.25 0 0 1 4.1 1.9l-4.3 9.2a2.25 2.25 0 0 1-4.1-1.9Z",
    PLAY:"M6.8 3.8a1.45 1.45 0 0 1 2.1-1.2l12.2 8.1c1 .62 1 2 0 2.6L8.9 21.4a1.45 1.45 0 0 1-2.1-1.2Z",
    PAUSE:"M5 4h5v16H5Zm9 0h5v16h-5Z",
    STOP:"M5 3h14q2 0 2 2v14q0 2-2 2H5q-2 0-2-2V5q0-2 2-2Z",
    DOT:"M21 12a9 9 0 1 1-18 0 9 9 0 0 1 18 0Z",
    HOME:"M3 4h3v16H3Zm17 0L8 12l12 8Z",
    DOWN:"m5 8 7 7 7-7z",
    HEAD:"M2 2h20v10l-10 9-10-9Z",
}

stroke! {
    SEARCH:"M17 10a7 7 0 1 1-14 0 7 7 0 0 1 14 0Zm-2 5 6 6",
    FORM:"M3 4h5v16H3ZM11 4h5v10h-5ZM19 4h2v16h-2ZM11 17h5v3h-5Z",
    UNDO:"M9 5 3 11l6 6M3 11h11q7 0 7 7v1",
    REDO:"m15 5 6 6-6 6M21 11H10q-7 0-7 7v1",
    REPEAT:"M3 11V9q0-3 3-3h15l-3-3m3 3-3 3M21 13v2q0 3-3 3H3l3 3m-3-3 3-3",
    CLOCK:"M5 20 9 4h6l4 16ZM12 15l8-12M8 15h8",
    SAVE:"M4 3h13l4 4v14H3V3ZM8 3v6h8V3M7 21v-8h10v8",
    EXPORT:"M12 3v12m-5-5 5 5 5-5M4 15v5h16v-5",
    OPEN:"M3 19V5h7l2 3h9v3M3 19l3-8h16l-3 8Z",
    PLUS:"M5 12h14M12 5v14",
    MINUS:"M5 12h14",
    NEXT:"m9 5 7 7-7 7",
    BACK:"m15 5-7 7 7 7",
    UP:"m5 15 7-7 7 7",
    CHEVRON:"m5 9 7 7 7-7",
    CLOSE:"M5 5l14 14M19 5 5 19",
    CHECK:"m4 12 5 5 11-11",
    MORE:"M4 12h.1M12 12h.1M20 12h.1",
    HELP:"M22 12a10 10 0 1 1-20 0 10 10 0 0 1 20 0ZM9 9a3 3 0 1 1 4.5 2.6Q12 12.5 12 14m0 3h.01",
    DUP:"M8 8h13v13H8ZM16 5V3H3v13h2",
    CUT:"m3 5 17 14M3 19 20 5M8 5a3 3 0 1 1-6 0 3 3 0 0 1 6 0Zm0 14a3 3 0 1 1-6 0 3 3 0 0 1 6 0Z",
    TRASH:"M3 6h18M9 6V3h6v3M6 6l1 15h10l1-15M10 10v7m4-7v7",
    PENCIL:"m4 15 12-12 5 5L9 20l-6 1Zm9-9 5 5",
    NOTES:"M3 6h6v3H3ZM10 13h5v3h-5ZM16 8h5v3h-5ZM4 18h3",
    SOUND:"M2 12h2m3-5v10M12 3v18m5-14v10m3-5h2",
    MIX:"M5 3v6m0 5v7M12 3v10m0 5v3M19 3v3m0 5v10M3 9h4v5H3Zm7 4h4v5h-4ZM17 6h4v5h-4Z",
    MOTION:"M2 18h4v4H2ZM10 5h4v4h-4ZM18 13h4v4h-4ZM5 18l6-9m3 0 5 5",
    HISTORY:"M3 11a9 9 0 1 1 2 7M3 5v6h6m3-4v5l3 2",
    AGENT:"M8 4 2 12l6 8m8-16 6 8-6 8M14 5l-4 14",
    EXTENSIONS:"M4 6h5a3 3 0 1 1 6 0h4v5a3 3 0 1 1 0 6v4h-5a3 3 0 1 0-6 0H4v-5a3 3 0 1 0 0-6Z",
    MAGIC:"M10 3Q10 12 2 12q8 0 8 9 0-9 8-9-8 0-8-9Zm9-1v6m-3-3h6m-3 11v5m-2.5-2.5h5",
    GRID:"M3 3h6v6H3Zm12 12h6v6h-6ZM9 6h7q2 0 2 2v7m-3 3H8q-2 0-2-2V9",
    FIT:"M3 4v16M21 4v16M7 12h10m-7-3-3 3 3 3m4-6 3 3-3 3",
    TUNE:"M3 7h6m4 0h8M3 17h10m4 0h4M13 7a2 2 0 1 1-4 0 2 2 0 0 1 4 0Zm4 10a2 2 0 1 1-4 0 2 2 0 0 1 4 0Z",
    MUTE:"M3 9h4l5-4v14l-5-4H3Zm13 0 6 6m-6 0 6-6",
    VOLUME:"M3 9h4l5-4v14l-5-4H3Zm13-1q4 4 0 8m3-11q6 7 0 14",
    KEYS:"M3 5h18v14H3ZM9 5v14m6-14v14M8 5v8h2V5m4 0v8h2V5",
    KIT:"M3 10q9-6 18 0v8q-9 5-18 0ZM3 10q9 5 18 0m-13 3v6m8-6v6M5 3l7 5m0 1 8-7",
    BASS:"M2 15q5-16 10-4t10-1M2 20q5-16 10-4t10-1",
    PLUCK:"M3 19 8 4l4 15 4-11 5 11",
    PAD:"M2 10q4-6 10 0t10 0M2 15q4-6 10 0t10 0M2 20q4-6 10 0t10 0",
    LEAD:"M2 14h3l3-9 4 14 3-11 3 6h4",
    BELL:"M4 17q3-2 3-8a5 5 0 0 1 10 0q0 6 3 8ZM10 20q2 2 4 0M12 2v2",
    SYNTH:"M2 16h4V6h7v10h5V6h4",
    MIC:"M9 5a3 3 0 1 1 6 0v6a3 3 0 0 1-6 0ZM5 10v1a7 7 0 0 0 14 0v-1m-7 8v4m-4 0h8",
    ARP:"M3 16h4v4H3Zm7-6h4v4h-4Zm7-6h4v4h-4Z",
    ROLL:"M3 3h18v18H3ZM3 9h18M3 15h18M9 3v18m6-18v18",
    SCAN:"M3 12h18M12 3v18M3 6V3h3M18 3h3v3m0 12v3h-3M6 21H3v-3",
    ARROW:"M3 12h18m-7-7 7 7-7 7",
}

pub fn instrument(i: Instrument) -> &'static Icon {
    match i {
        Instrument::Keys => &KEYS,
        Instrument::Kit => &KIT,
        Instrument::Sub | Instrument::Bass => &BASS,
        Instrument::Pluck => &PLUCK,
        Instrument::Pad => &PAD,
        Instrument::Lead => &LEAD,
        Instrument::Bell => &BELL,
        Instrument::Synth => &SYNTH,
        Instrument::Sampler => &SOUND,
    }
}
