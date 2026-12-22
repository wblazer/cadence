use super::*;
use rune::{Env, Runtime};

fn mixer(size: (f32, f32)) -> Runtime<Studio> {
    let mut studio = Studio::startup(true);
    studio.edit(
        "Parts",
        ["Snare", "Hat", "Bass"]
            .iter()
            .map(|name| Edit::AddTrack {
                id: None,
                name: Some(name.to_string()),
                instrument: None,
                color: None,
            })
            .collect(),
    );
    studio
        .select(Some(1), None, None, Some(Panel::Mix))
        .unwrap();
    let mut rt = Runtime::new(studio, crate::ui::view, size, Env::new(true, 1.));
    rt.frame(0.);
    rt
}

fn click(rt: &mut Runtime<Studio>, key: &str) {
    let point = rt
        .find(key)
        .unwrap_or_else(|| panic!("Missing control {key}"));
    assert!(point.0 >= 0. && point.1 >= 0.);
    rt.click(key);
    rt.frame(0.03);
}

#[test]
fn master_overview_can_open_any_channel_and_inspect_its_feeds() {
    let mut rt = mixer((1080., 760.));
    rt.update(|s, _| {
        s.edit(
            "Bus",
            vec![Edit::Output {
                track: 3,
                target: Some(5),
            }],
        )
    });
    rt.frame(0.03);
    click(&mut rt, "route-strip-4");
    assert!(rt.state.ui.dialog.routing.page == Page::Channel);
    click(&mut rt, "route-pick-5");
    click(&mut rt, "route-inputs");
    assert!(rt.find("route-pick-4").is_none());
    click(&mut rt, "route-pick-3");
    assert_eq!(rt.state.selection.track, Some(3));
}

#[test]
fn compact_group_in_one_undo_and_solo_from_the_dialog() {
    let mut rt = mixer((540., 420.));
    let original = rt.state.project().clone();
    let rev = rt.state.session.revision();
    click(&mut rt, "route-strip-0");
    assert!(rt.state.ui.editing_dialog());
    click(&mut rt, "route-group");
    click(&mut rt, "route-pick-3");
    click(&mut rt, "route-pick-4");
    assert_eq!(rt.state.session.revision(), rev);
    click(&mut rt, "route-create");
    let grouped = rt.state.project().clone();
    assert_eq!(grouped.tracks.len(), 5);
    let bus = grouped.tracks[4].id;
    assert!(
        grouped.tracks[..3]
            .iter()
            .all(|t| t.routing.output == Some(bus))
    );
    assert!(grouped.tracks[3].routing.is_empty());
    assert_eq!(rt.state.selection.track, Some(bus));
    click(&mut rt, "route-S");
    assert!(rt.state.track().unwrap().solo);
    click(&mut rt, "route-undo");
    assert_eq!(rt.state.project(), &grouped);
    click(&mut rt, "route-undo");
    assert_eq!(rt.state.project(), &original);
    click(&mut rt, "route-redo");
    assert_eq!(rt.state.project(), &grouped);
}

#[test]
fn native_wet_send_drag_and_sidechain_are_shared_edits() {
    let mut rt = mixer((1080., 760.));
    click(&mut rt, "route-strip-1");
    click(&mut rt, "route-return");
    click(&mut rt, "new-return-Reverb");
    let track = rt.state.track().unwrap();
    assert_eq!(track.id, 3);
    let send = track.routing.sends[0];
    assert_eq!(send.db, -12.);
    let fx = rt.state.project().track(send.target).unwrap();
    assert_eq!(fx.inserts[0].mix, 1.);
    let before = rt.state.project().clone();
    let (x, y) = rt.find(&format!("send-volume-{}", send.target)).unwrap();
    rt.pointer_down(x, y);
    rt.pointer_move(x - 18., y + 3.);
    rt.frame(0.03);
    assert!(rt.state.preview.is_some());
    rt.pointer_up(x - 18., y + 3.);
    rt.frame(0.03);
    assert!(rt.state.track().unwrap().routing.sends[0].db < -18.);
    click(&mut rt, "route-undo");
    assert_eq!(rt.state.project(), &before);
    click(&mut rt, &format!("route-pre-{}", send.target));
    assert!(rt.state.track().unwrap().routing.sends[0].pre);
    click(&mut rt, "route-strip");
    click(&mut rt, "route-pick-5");
    click(&mut rt, "route-key");
    click(&mut rt, "route-pick-1");
    let d = rt.state.track().unwrap().routing.duck.unwrap();
    assert_eq!(d.source, 1);
    assert!(rt.find("duck-Depth").is_some());
    click(&mut rt, "remove-key");
    assert!(rt.state.track().unwrap().routing.duck.is_none());
}

#[test]
fn feedback_fails_in_place_and_pending_take_never_accepts_a_hand_rewire() {
    let mut rt = mixer((720., 480.));
    rt.update(|s, _| {
        s.edit(
            "Wire",
            vec![Edit::Output {
                track: 3,
                target: Some(1),
            }],
        )
    });
    rt.frame(0.03);
    let revision = rt.state.session.revision();
    click(&mut rt, "route-strip-0");
    click(&mut rt, "route-send");
    click(&mut rt, "route-pick-3");
    assert_eq!(rt.state.session.revision(), revision);
    assert!(rt.state.notice.as_ref().unwrap().0.contains("feedback"));
    assert!(rt.state.track().unwrap().routing.is_empty());
    rt.update(|s, _| {
        s.dismiss();
        s.session
            .propose(
                "B",
                Author::Agent,
                vec![Edit::Output {
                    track: 4,
                    target: Some(1),
                }],
                &[],
            )
            .unwrap();
        s.open_routing();
    });
    assert!(rt.state.ui.modal.is_none());
    assert!(rt.state.session.variation().is_some());
}
