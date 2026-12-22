use super::*;
use crate::takes::tests::editor;

#[test]
fn tile_comp_mark_audition_paint_move_seam_then_keep_in_one_edit() {
    let mut rt = rune::Runtime::new(
        editor(),
        crate::ui::view,
        (716., 510.),
        rune::Env::new(true, 1.),
    );
    rt.frame(0.);
    let p = rt.state.session.project().clone();
    let lead = rt.state.selection.clip.unwrap();
    let revision = rt.state.session.revision();
    for t in &p.tracks[2..] {
        rt.click("takes-clip");
        rt.frame(0.02);
        rt.click(&format!("take-add-{}", t.clips[0].id));
        rt.frame(0.02);
    }
    assert_eq!(rt.state.input.editor.as_ref().unwrap().count(), 2);
    assert!(rt.state.input.take.is_none());
    let drag = |rt: &mut rune::Runtime<Studio>, key: &str, a: f32, b: f32| {
        let (x, y) = rt.find(key).unwrap();
        let w = rt.state.ui.live.audition_width.get();
        let pos = |beat: f32| x + (beat / 8. - 0.5) * w;
        rt.pointer_down(pos(a), y);
        rt.pointer_move(pos(b), y);
        rt.frame(0.02);
        rt.pointer_up(pos(b), y);
        rt.frame(0.02);
    };
    drag(&mut rt, "punch-ruler", 2., 6.);
    assert_eq!(rt.state.input.editor.as_ref().unwrap().range, [2., 6.]);
    rt.click("listen-Lane(1)");
    rt.frame(0.02);
    assert_eq!(
        rt.state.input.editor.as_ref().unwrap().listening,
        Some(Listen::Lane(1))
    );
    drag(&mut rt, "take-wave-Some(1)", 2., 4.);
    drag(&mut rt, "take-wave-Some(2)", 6., 4.);
    drag(&mut rt, "take-wave-None", 4., 5.);
    let e = rt.state.input.editor.as_ref().unwrap();
    assert_eq!(e.stack().unwrap().picks.len(), 2);
    assert_eq!(e.stack().unwrap().picks[0].to, 2.5);
    assert_eq!(e.listening, Some(Listen::Comp));
    assert_eq!(rt.state.session.revision(), revision);
    rt.click("takes-keep");
    rt.frame(0.02);
    assert!(rt.state.ui.modal.is_none());
    assert_eq!(rt.state.session.revision(), revision + 1);
    assert_eq!(
        rt.state
            .session
            .project()
            .clip(lead)
            .unwrap()
            .1
            .takes
            .as_ref()
            .unwrap()
            .picks
            .len(),
        2
    );
    rt.state.act(Command::Undo);
    assert_eq!(rt.state.session.project(), &p);
}
