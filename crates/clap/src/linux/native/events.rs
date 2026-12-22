use super::*;
use clap_sys::{events::*, fixedpoint::*};

enum Event {
    Note(clap_event_note),
    Midi(clap_event_midi),
    Param(clap_event_param_value),
}

#[derive(Default)]
pub(super) struct List(Vec<Event>);

unsafe extern "C" fn size(list: *const clap_input_events) -> u32 {
    unsafe { (&*(*list).ctx.cast::<List>()).0.len() as u32 }
}

unsafe extern "C" fn get(list: *const clap_input_events, index: u32) -> *const clap_event_header {
    let events = unsafe { &*(*list).ctx.cast::<List>() };
    match events.0.get(index as usize) {
        Some(Event::Param(e)) => &e.header,
        Some(Event::Note(e)) => &e.header,
        Some(Event::Midi(e)) => &e.header,
        None => null(),
    }
}

unsafe extern "C" fn ignore(_: *const clap_output_events, _: *const clap_event_header) -> bool {
    true
}

fn header<T>(time: u16, type_: u16) -> clap_event_header {
    clap_event_header {
        size: size_of::<T>() as u32,
        time: time as u32,
        space_id: CLAP_CORE_EVENT_SPACE_ID,
        type_,
        flags: 0,
    }
}

impl List {
    pub(super) fn ports(&mut self) -> (clap_input_events, clap_output_events) {
        (
            clap_input_events {
                ctx: std::ptr::from_mut(self).cast(),
                size: Some(size),
                get: Some(get),
            },
            clap_output_events {
                ctx: null_mut(),
                try_push: Some(ignore),
            },
        )
    }

    pub(super) fn fill(&mut self, changes: &mut [Change], dialect: u32, block: &Block) {
        self.0.clear();
        for change in changes {
            let mut value = change.start;
            if let Some(end) = change.end {
                value += (end - value) * block.motion as f64;
            }
            if change.stepped {
                value = value.round();
            }
            if change.sent == Some(value) {
                continue;
            }
            change.sent = Some(value);
            self.0.push(Event::Param(clap_event_param_value {
                header: header::<clap_event_param_value>(0, CLAP_EVENT_PARAM_VALUE),
                param_id: change.id,
                cookie: null_mut(),
                note_id: -1,
                port_index: -1,
                channel: -1,
                key: -1,
                value,
            }));
        }
        for n in &block.notes[..block.count] {
            let on = n.velocity > 0.;
            if dialect == CLAP_NOTE_DIALECT_CLAP {
                self.0.push(Event::Note(clap_event_note {
                    header: header::<clap_event_note>(
                        n.time,
                        if on {
                            CLAP_EVENT_NOTE_ON
                        } else {
                            CLAP_EVENT_NOTE_OFF
                        },
                    ),
                    note_id: n.id,
                    port_index: 0,
                    channel: 0,
                    key: n.pitch as i16,
                    velocity: n.velocity as f64,
                }));
            } else if dialect == CLAP_NOTE_DIALECT_MIDI {
                self.0.push(Event::Midi(clap_event_midi {
                    header: header::<clap_event_midi>(n.time, CLAP_EVENT_MIDI),
                    port_index: 0,
                    data: [
                        if on { 0x90 } else { 0x80 },
                        n.pitch,
                        if on {
                            (n.velocity * 127.).round().max(1.) as u8
                        } else {
                            0
                        },
                    ],
                }));
            }
        }
    }
}

pub(super) fn transport(block: &Block) -> clap_event_transport {
    clap_event_transport {
        header: header::<clap_event_transport>(0, CLAP_EVENT_TRANSPORT),
        flags: CLAP_TRANSPORT_HAS_TEMPO
            | CLAP_TRANSPORT_HAS_BEATS_TIMELINE
            | if block.playing {
                CLAP_TRANSPORT_IS_PLAYING
            } else {
                0
            },
        song_pos_beats: (block.beat * CLAP_BEATTIME_FACTOR as f64).round() as i64,
        tempo: block.bpm,
        ..unsafe { std::mem::zeroed() }
    }
}
