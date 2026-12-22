use rune::{AppSpec, Cx, El, col, text};

fn view(_: &(), _: &mut Cx<()>) -> El {
    col().w_full().h_full().center().child(text("Cadence"))
}

fn main() {
    rune::run(AppSpec::new("Cadence", (1280., 800.), || (), view));
}
