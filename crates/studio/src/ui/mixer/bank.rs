use super::*;

#[derive(Default)]
pub struct Bank {
    start: Cell<usize>,
    count: Cell<usize>,
    focused: Cell<Option<(usize, u64)>>,
    delta: Cell<f32>,
}

impl Bank {
    pub fn contains(&self, i: usize) -> bool {
        (self.start.get()..self.start.get() + self.count.get()).contains(&i)
    }

    pub fn window(&self, count: usize, total: usize, focus: Option<(usize, u64)>) -> usize {
        let changed = self.focused.replace(focus) != focus;
        let resized = self.count.replace(count) != count;
        if (changed || resized)
            && let Some((i, _)) = focus
            && !self.contains(i)
        {
            self.start.set(i.saturating_sub(count / 2));
            self.delta.set(0.);
        }
        self.start
            .set(self.start.get().min(total.saturating_sub(count)));
        self.start.get()
    }

    pub fn wheel(&self, delta: f32, total: usize) {
        let delta = self.delta.get() + delta / 32.;
        let step = delta.round();
        self.delta.set(delta - step);
        self.start.set(
            self.start
                .get()
                .saturating_add_signed(step as isize)
                .min(total.saturating_sub(self.count.get())),
        );
    }

    pub fn bar(&self, w: f32, h: f32, total: usize) -> El {
        let first = self.start.get();
        let last = first + self.count.get();
        let limit = total - self.count.get();
        let label = format!("{}–{last} / {total}", first + 1);
        let width = 44. + 18. * total.to_string().len() as f32;
        let rail = w - width - 9.;
        let thumb = (rail * self.count.get() as f32 / total as f32).max(24.);
        let slide = rail - thumb;
        let x = slide * first as f32 / limit as f32;
        row()
            .key("mix-pages")
            .size(w, h)
            .center_y()
            .child(
                action("show-mix-selection", "Show selected channel", width, h)
                    .child(txt(label, 10., 600., sub()))
                    .on_press(|s: &mut Studio| {
                        let bank = &s.ui.live.bank;
                        if let Some((i, _)) = bank.focused.get() {
                            bank.start.set(i.saturating_sub(bank.count.get() / 2));
                        }
                    }),
            )
            .child(
                el().key("mix-scroll")
                    .size(rail, h)
                    .cursor(Cursor::Grab)
                    .help("Drag to move through the mixer · Scroll over channels to step")
                    .child(
                        panel(rail, 4., raised())
                            .radius(2.)
                            .absolute(0., (h - 4.) / 2.),
                    )
                    .child(
                        panel(thumb, 6., c(0x72727b))
                            .radius(3.)
                            .absolute(x, (h - 6.) / 2.),
                    )
                    .on_drag(move |s: &mut Studio, d, tx| {
                        tx.instant();
                        if d.phase == Phase::Down {
                            d.data = if (x..=x + thumb).contains(&d.x) {
                                d.x - x
                            } else {
                                thumb / 2.
                            };
                        }
                        let fraction = ((d.x - d.data) / slide).clamp(0., 1.);
                        let bank = &s.ui.live.bank;
                        bank.start.set((fraction * limit as f32).round() as usize);
                        bank.delta.set(0.);
                    }),
            )
    }
}

#[test]
fn selection_resize_scroll_and_shrink_reveal_whole_channels() {
    let bank = Bank::default();
    let focus = Some((2047, 3017));
    assert_eq!(bank.window(8, 2048, focus), 2040);
    bank.wheel(-32., 2048);
    assert_eq!(bank.window(8, 2048, focus), 2039);
    assert!(!bank.contains(2047));
    assert_eq!(bank.window(4, 2048, focus), 2044);
    assert_eq!(bank.window(4, 2048, Some((500, 3017))), 498);
    assert_eq!(bank.window(4, 4, None), 0);
}
