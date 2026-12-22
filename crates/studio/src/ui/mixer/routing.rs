use super::*;
use rune::{Key, KeyEvent, LiveText, TextEdit, TextStyle, text_input};
use std::collections::HashSet;

mod levels;
mod picker;
#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Page {
    #[default]
    Home,
    Channel,
    Output,
    Group,
    Send,
    Return,
    Key,
    Dynamics,
    Inputs,
}

pub struct State {
    page: Page,
    offset: usize,
    search: TextEdit,
    name: TextEdit,
    members: HashSet<u64>,
    reduction: Live<f32>,
    readout: LiveText,
    index: Cell<Option<usize>>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            page: Page::Home,
            offset: 0,
            search: TextEdit::new(""),
            name: TextEdit::new(""),
            members: HashSet::new(),
            reduction: Live::new(0.),
            readout: LiveText::new("0.0 dB"),
            index: Cell::new(None),
        }
    }
}

impl Studio {
    pub(crate) fn open_routing(&mut self) {
        if self.session.variation().is_some() {
            self.error("Keep or discard the take before changing routing.");
            return;
        }
        if self.recording.is_some() || self.hand_editing() {
            self.error("Finish recording or editing before changing routing.");
            return;
        }
        let Some(id) = self
            .selection
            .track
            .or_else(|| self.project().tracks.first().map(|t| t.id))
        else {
            self.error("Add a track before setting up routing.");
            return;
        };
        self.open(Modal::Routing);
        if self.ui.modal == Some(Modal::Routing) {
            self.route_focus(id);
        }
    }

    fn route_focus(&mut self, id: u64) {
        if self.select(Some(id), None, None, Some(Panel::Mix)).is_ok() {
            self.route_page(Page::Home);
        }
    }

    fn route_page(&mut self, page: Page) {
        self.notice = None;
        let state = &mut self.ui.dialog.routing;
        state.page = page;
        state.offset = 0;
        state.search = TextEdit::new("");
        state.members.clear();
        if page == Page::Group {
            state.members.extend(self.selection.track);
            state.name = TextEdit::new("");
        }
    }

    fn route_edit(&mut self, name: &str, edit: Edit, page: Page) {
        self.notice = None;
        self.edit(name, vec![edit]);
        if !matches!(self.notice, Some((_, _, true))) {
            self.route_page(page);
        }
    }

    fn route_history(&mut self, command: Command) {
        self.route_page(Page::Home);
        self.act(command);
        if self.track().is_none() {
            self.dismiss();
        }
    }
}

pub fn key(s: &mut Studio, k: &KeyEvent) -> bool {
    if !matches!(
        s.ui.dialog.routing.page,
        Page::Home | Page::Dynamics | Page::Return
    ) {
        return false;
    }
    match &k.key {
        Key::Text(t) if t == " " => s.toggle_play(),
        Key::Command('z') if !k.mods.shift => s.route_history(Command::Undo),
        Key::Command('y' | 'z') => s.route_history(Command::Redo),
        _ => return false,
    }
    true
}

pub fn update(s: &Studio) {
    let state = &s.ui.dialog.routing;
    let Some(i) = state.index.get() else { return };
    let Some(d) = s.project().tracks.get(i).and_then(|t| t.routing.duck) else {
        return;
    };
    let db = s.engine.as_ref().map_or(0., |e| e.duck_reduction_db(i));
    state
        .reduction
        .set((db / d.depth_db.max(0.1)).clamp(0., 1.));
    state.readout.set(format!("{db:.1} dB"));
}

pub(super) fn badge(s: &Studio, track: Option<&Track>, i: usize, w: f32, bus: bool) -> El {
    let id = track.map(|t| t.id);
    let routed = bus || track.is_some_and(|t| !t.routing.is_empty());
    let fg = if routed { mint() } else { sub() };
    let mut button = action(
        format!("route-strip-{i}"),
        "Routing · Group, send or sidechain",
        w,
        20.,
    )
    .gap(4.)
    .fill(if routed {
        mint().alpha(0.1)
    } else {
        base().alpha(0.55)
    })
    .child(glyph(&MOTION, 13., fg))
    .on_press(move |s: &mut Studio| {
        s.open_routing();
        if s.ui.modal == Some(Modal::Routing) {
            match id {
                Some(id) => s.route_focus(id),
                None => s.route_page(Page::Channel),
            }
        }
    });
    if w > 40. {
        let title = match track {
            Some(t) if t.routing.output.is_some() => {
                format!("→ {}", destination(s, t.routing.output).0)
            }
            Some(_) if bus => "Bus".into(),
            Some(t) if !t.routing.sends.is_empty() => format!("Sends  {}", t.routing.sends.len()),
            Some(t) if t.routing.duck.is_some() => "Duck".into(),
            Some(_) => "Route".into(),
            None => "Routes".into(),
        };
        button = button.child(txt(title, 10.5, 610., fg).max_w(w - 23.));
    }
    button
}

fn page_button(key: &str, title: &str, page: Page, w: f32, color: Color) -> El {
    chip(
        format!("route-{key}"),
        title,
        w,
        color.alpha(0.1),
        color,
        move |s| s.route_page(page),
    )
}

fn destination(s: &Studio, id: Option<u64>) -> (&str, Color) {
    id.and_then(|id| s.project().track(id))
        .map_or(("Master", mint()), |t| (&t.name, lane(t.color)))
}

fn header(s: &Studio, t: &Track, w: f32, index: usize) -> El {
    let id = t.id;
    let color = lane(t.color);
    let level = Control::Track(id, Param::Gain);
    let auto = level.automated(s.project());
    let gain = el()
        .key("routing-gain")
        .size(71., 30.)
        .center()
        .radius(5.)
        .fill(base())
        .child(txt(
            if auto {
                "Auto".into()
            } else {
                level.format(t.gain)
            },
            12.,
            600.,
            if auto { lilac() } else { main() },
        ));
    let title = format!("{}   {}", index + 1, t.name);
    let mut h = row()
        .w(w)
        .center_y()
        .gap(6.)
        .child(
            action("route-strip", "Switch channel", w - 327., 32.)
                .gap(6.)
                .fill(color.alpha(0.12))
                .child(txt(title, 13., 660., color).max_w(w - 356.))
                .child(glyph(&CHEVRON, 12., color))
                .on_press(|s: &mut Studio| s.route_page(Page::Channel)),
        )
        .child(live::stereo(s, Some(index), 27., 3., color))
        .child(if auto {
            gain
        } else {
            scrub(gain, level, t.gain)
        });
    for (title, solo, on, fg) in [
        ("M", false, t.muted, red()),
        ("S", true, t.solo, c(0xffd47c)),
    ] {
        h = h.child(
            chip(
                format!("route-{title}"),
                title,
                28.,
                if on { fg } else { raised() },
                if on { ink() } else { sub() },
                move |s| s.toggle_channel(id, solo),
            )
            .help(if solo {
                "Solo this channel"
            } else {
                "Mute this channel"
            }),
        );
    }
    let fx = format!("FX  {}", t.inserts.len());
    h.child(
        chip("route-inserts", &fx, 48., raised(), color, move |s| {
            s.dismiss();
            s.show_effects(Some(id));
        })
        .help("Open the insert chain"),
    )
    .child(tool(
        "route-play",
        "Play / pause",
        if s.status.playing { &PAUSE } else { &PLAY },
        mint(),
        Studio::toggle_play,
    ))
    .child(tool(
        "route-undo",
        "Undo",
        &UNDO,
        if s.session.undoable().is_some() {
            main()
        } else {
            dim()
        },
        |s| s.route_history(Command::Undo),
    ))
    .child(tool(
        "route-redo",
        "Redo",
        &REDO,
        if s.session.redoable().is_some() {
            main()
        } else {
            dim()
        },
        |s| s.route_history(Command::Redo),
    ))
}

fn back(title: &str, w: f32) -> El {
    row()
        .w(w)
        .gap(6.)
        .center_y()
        .child(
            tool("routing-back", "Back to routing", &BACK, main(), |s| {
                s.route_page(Page::Home)
            })
            .fill(raised()),
        )
        .child(txt(title, 13., 650., main()).max_w(w - 40.))
}

fn home(s: &Studio, t: &Track, w: f32, height: f32) -> El {
    let id = t.id;
    let (name, color) = destination(s, t.routing.output);
    let inputs = picker::incoming(s.project(), id).count();
    let output = row()
        .w(w)
        .gap(7.)
        .center_y()
        .child(txt("Output", 12., 600., sub()).w(54.))
        .child(
            action("route-output", "Choose main output", w - 284., 30.)
                .fill(base())
                .gap(7.)
                .child(txt(name, 12.5, 625., color).max_w(w - 318.))
                .child(glyph(&CHEVRON, 13., sub()))
                .on_press(|s: &mut Studio| s.route_page(Page::Output)),
        )
        .child(page_button(
            "inputs",
            &format!("Links  {inputs}"),
            Page::Inputs,
            90.,
            sub(),
        ))
        .child(page_button(
            "group",
            "+ Group bus",
            Page::Group,
            112.,
            mint(),
        ));
    let page_size = ((height - 214.) / 38.).floor().clamp(1., 6.) as usize;
    let sends = &t.routing.sends;
    let (start, pages) = picker::pages(&s.ui.dialog.routing, sends.len(), page_size);
    let mut list = col().w(w).gap(6.).child(
        row()
            .w(w)
            .gap(7.)
            .center_y()
            .child(txt("Parallel sends", 12., 650., sub()))
            .child(el().grow(1.))
            .child(pages)
            .child(page_button("send", "+ Send", Page::Send, 78., mint()))
            .child(page_button(
                "return",
                "+ FX return",
                Page::Return,
                106.,
                mint(),
            )),
    );
    if sends.is_empty() {
        list = list.child(
            txt(
                "Send a copy to another channel, or add a wet FX return.",
                12.,
                480.,
                dim(),
            )
            .w(w)
            .wrap(),
        );
    }
    for send in sends.iter().skip(start).take(page_size) {
        list = list.child(levels::send(s, id, *send, w));
    }
    let key = if let Some(d) = t.routing.duck {
        levels::summary(s, id, d, w)
    } else {
        row()
            .w(w)
            .center_y()
            .gap(7.)
            .child(txt("Sidechain", 12., 650., sub()))
            .child(el().grow(1.))
            .child(page_button("key", "Duck from…", Page::Key, 119., lilac()))
    };
    col()
        .w(w)
        .gap(11.)
        .child(output)
        .child(panel(w, 1., line()))
        .child(list)
        .child(panel(w, 1., line()))
        .child(key)
}

pub fn view(s: &Studio, w: f32, height: f32) -> El {
    let Some((i, t)) = s
        .project()
        .tracks
        .iter()
        .enumerate()
        .find(|(_, t)| Some(t.id) == s.selection.track)
    else {
        return txt("Select a channel in the mixer.", 13., 500., sub());
    };
    let state = &s.ui.dialog.routing;
    state.index.set(Some(i));
    update(s);
    let content = match state.page {
        Page::Home => home(s, t, w, height),
        Page::Dynamics => t.routing.duck.map_or_else(
            || home(s, t, w, height),
            |d| levels::dynamics(s, t.id, d, w),
        ),
        Page::Return => picker::returns(t, w),
        _ => picker::view(s, t, w, height),
    };
    col().w(w).gap(13.).child(header(s, t, w, i)).child(content)
}
