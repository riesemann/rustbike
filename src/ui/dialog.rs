//! A box over the screen: one **question**, or one piece of **news**, and how to answer it.
//!
//! Two kinds, because two things get asked of a rider. A question is a decision that can be answered
//! wrongly — leaving the app, ending a ride — so it always has a way out that is not the affirmative one.
//! A notice is news worth reading once: the route was saved, the ride was written out. Both are the same
//! box, because both are the same interruption, and neither is a status line: a status line is what a
//! screen says about itself, and this is a screen asking *you* something.
//!
//! The box is an [`egui::Modal`]: it dims what is behind it and takes the mouse, so nothing behind it can
//! be clicked by accident. The **keys** are the caller's business, and for a reason: egui's modal layer
//! blocks the mouse but not `input.key_pressed`, so a screen that read the keyboard behind the box would
//! act on the same `escape` — which would both dismiss the box and quit the app. [`Dialog::keys`] therefore
//! takes `enter` and `escape` out of the frame's input, and it is called **before** the screen behind is
//! drawn.

use egui::{Align2, Color32, Key, Modifiers, RichText};

use crate::ui::style::{self, GREY, INK, ROOT_PT};

/// What the rider did with the box.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DialogAction {
    /// Still up.
    None,
    /// The affirmative: `enter`, the first button, or a click on it.
    Yes,
    /// The way out: `escape`, the second button, or a click beside the box. Only a question has one.
    No,
}

/// Which of the two kinds of box this is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// A decision that can be answered wrongly.
    Question,
    /// News worth reading once.
    Notice,
}

/// One box: a title, a line under it, and the buttons that leave it.
pub struct Dialog {
    kind: Kind,
    title: String,
    message: String,
    /// What the buttons say: the affirmative one, and the way out (empty for a notice).
    yes: String,
    no: String,
    /// How big the box came out last time it was drawn.
    ///
    /// egui lays an `Area` out from the size it had **last frame**, so the frame in which a box appears
    /// draws it empty — and a screen with nothing else to do has no reason to draw the frame that would
    /// fill it in. The box asks for that frame itself.
    size: egui::Vec2,
}

impl Dialog {
    /// Ask something. `yes` is what the button that **acts** says, `no` the way out that never acts.
    pub fn question(
        title: impl Into<String>,
        message: impl Into<String>,
        yes: impl Into<String>,
        no: impl Into<String>,
    ) -> Self {
        Self {
            kind: Kind::Question,
            title: title.into(),
            message: message.into(),
            yes: yes.into(),
            no: no.into(),
            size: egui::Vec2::ZERO,
        }
    }

    /// Say something. One button, and `enter`, `escape` or a click beside it all leave it — news has no
    /// wrong answer.
    pub fn notice(title: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            kind: Kind::Notice,
            title: title.into(),
            message: message.into(),
            yes: "OK".to_string(),
            no: String::new(),
            size: egui::Vec2::ZERO,
        }
    }

    /// What the box says, for a screen that has to be sure the words are the ones it meant (and for a test
    /// that would otherwise have to read pixels).
    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn message(&self) -> &str {
        &self.message
    }

    /// The keys the box answers to, **taken out of this frame's input**.
    ///
    /// Call it before the screen behind the box is drawn: `consume_key` removes the event, so that screen
    /// cannot also act on it. For a notice both keys mean "read it"; for a question `escape` is the way out.
    pub fn keys(&self, ctx: &egui::Context) -> DialogAction {
        let mut action = DialogAction::None;
        ctx.input_mut(|input| {
            if input.consume_key(Modifiers::NONE, Key::Enter) {
                action = DialogAction::Yes;
            }
            if input.consume_key(Modifiers::NONE, Key::Escape) {
                action = match self.kind {
                    Kind::Notice => DialogAction::Yes,
                    Kind::Question => DialogAction::No,
                };
            }
        });
        action
    }

    /// Draw it in the middle of the window, over whatever is behind it. Returns what the mouse said, which
    /// the caller has to combine with what [`Dialog::keys`] said before this frame's screen was drawn.
    ///
    /// The box is painted in the app's own form: the navy plate, a hairline instead of a shadow, the same
    /// six-pixel radius and the same two buttons as every page — a box over the app that did not look like
    /// the app would read as something that came from somewhere else.
    pub fn show(&mut self, ctx: &egui::Context, scale: f32) -> DialogAction {
        let mut action = DialogAction::None;
        let frame = egui::Frame::new()
            .fill(INK)
            .stroke(egui::Stroke::new(1.0, Color32::from_gray(70)))
            .corner_radius(6)
            .inner_margin(egui::Margin::same(18));
        let modal = egui::Modal::new(egui::Id::new("rustbike-dialog"))
            .frame(frame)
            .area(
                egui::Modal::default_area(egui::Id::new("rustbike-dialog"))
                    .anchor(Align2::CENTER_CENTER, egui::Vec2::ZERO),
            )
            .backdrop_color(Color32::from_black_alpha(160));
        let shown = modal.show(ctx, |ui| {
            style::scoped(ui, ROOT_PT, |ui| {
                ui.set_min_width(340.0 * scale);
                // A message the rider has to read is wrapped rather than allowed to make the box as wide as
                // the window — a file path or a session's note can be long.
                ui.set_max_width(520.0 * scale);
                ui.label(
                    RichText::new(&self.title)
                        .color(Color32::WHITE)
                        .size(22.0 * scale)
                        .strong(),
                );
                if !self.message.is_empty() {
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new(&self.message)
                            .color(GREY)
                            .size(ROOT_PT * scale),
                    );
                }
                ui.add_space(16.0);
                // `OK` — the button that answers — at the **left** edge, the other one at the right: the two
                // answers are as far apart as the box is wide, so neither is a mis-click on the other, and
                // the one the rider is looking for is where it always is. A notice has only that one button.
                ui.horizontal(|ui| {
                    if style::button(
                        ui,
                        style::Variant::Primary,
                        RichText::new(&self.yes).size(18.0 * scale),
                    )
                    .clicked()
                    {
                        action = DialogAction::Yes;
                    }
                    if !self.no.is_empty() {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if style::button(
                                ui,
                                style::Variant::Outline,
                                RichText::new(&self.no).size(18.0 * scale),
                            )
                            .clicked()
                            {
                                action = DialogAction::No;
                            }
                        });
                    }
                });
            });
        });
        let size = shown.response.rect.size();
        if (size - self.size).length() > 0.5 {
            // One more frame, so that what is on screen is the filled-in box and not an empty plate.
            self.size = size;
            ctx.request_repaint();
        }
        // A click beside the box, or a click on the backdrop: the way out that costs nothing. `should_close`
        // also consumes `escape`, which the caller has already taken — a question therefore cannot be
        // answered twice by one key.
        if action == DialogAction::None && shown.should_close() {
            action = match self.kind {
                Kind::Notice => DialogAction::Yes,
                Kind::Question => DialogAction::No,
            };
        }
        action
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(key: Key) -> egui::Event {
        egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::default(),
        }
    }

    /// Run one frame with the box up, the way a screen does it: the keys first, then the box itself.
    fn frame(
        ctx: &egui::Context,
        dialog: &mut Dialog,
        events: Vec<egui::Event>,
    ) -> (DialogAction, Vec<egui::epaint::ClippedShape>) {
        let mut input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1400.0, 900.0),
            )),
            events,
            ..Default::default()
        };
        input.time = None;
        let mut from_keys = DialogAction::None;
        let mut from_box = DialogAction::None;
        let mut output = ctx.run_ui(input, |ui| {
            from_keys = dialog.keys(ui.ctx());
            from_box = dialog.show(ui.ctx(), 1.6);
        });
        output.textures_delta.clear();
        let action = if from_keys != DialogAction::None {
            from_keys
        } else {
            from_box
        };
        (action, output.shapes)
    }

    fn texts(shapes: &[egui::epaint::ClippedShape]) -> Vec<String> {
        shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) => Some(text.galley.text().to_string()),
                _ => None,
            })
            .collect()
    }

    /// A question is answered by its two buttons, by `enter` and by `escape` — never only by the one that
    /// acts.
    #[test]
    fn a_question_is_asked_and_can_be_answered_both_ways() {
        let ctx = crate::ui::style::headless_context();
        let mut dialog = Dialog::question(
            "Quit rustbike?",
            "The ride in progress is not written out.",
            "Quit",
            "Stay",
        );

        // Two passes: an `Area` is laid out from its size last frame, so the box is empty in the frame it
        // appears in and asks for the one that fills it — which is asserted, because that request is the
        // difference between a box and an empty dark screen.
        let (action, _) = frame(&ctx, &mut dialog, vec![]);
        assert_eq!(action, DialogAction::None);
        assert!(
            ctx.has_requested_repaint(),
            "the box asks for the frame that fills it in"
        );
        let (action, shapes) = frame(&ctx, &mut dialog, vec![]);
        assert_eq!(action, DialogAction::None);
        let drawn = texts(&shapes);
        for text in ["Quit rustbike?", "Quit", "Stay"] {
            assert!(drawn.iter().any(|line| line == text), "{text:?} is drawn");
        }
        assert!(
            drawn
                .iter()
                .any(|line| line.starts_with("The ride in progress")),
            "and what the question is about"
        );

        let (action, _) = frame(&ctx, &mut dialog, vec![key(Key::Enter)]);
        assert_eq!(action, DialogAction::Yes, "enter is the button that acts");
        let (action, _) = frame(&ctx, &mut dialog, vec![key(Key::Escape)]);
        assert_eq!(action, DialogAction::No, "escape is the way out");
    }

    /// The two buttons of a question are as far apart as the box is wide: **OK** at the left edge and the
    /// other one at the right — "in dialogbox \"ok\" immer links, den anderen button dann rechts". Far
    /// enough apart that neither can be a mis-click on the other, and OK always where the rider looks for
    /// it, whichever question it is.
    #[test]
    fn the_buttons_sit_at_the_left_and_right_edges() {
        let ctx = crate::ui::style::headless_context();
        let mut dialog = Dialog::question("Quit rustbike?", "Nothing is running.", "Quit", "Stay");
        let _ = frame(&ctx, &mut dialog, vec![]);
        let (_, shapes) = frame(&ctx, &mut dialog, vec![]);

        let plates: Vec<egui::Rect> = shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Rect(rect) if rect.corner_radius == egui::CornerRadius::same(6) => {
                    Some(rect.rect)
                }
                _ => None,
            })
            .collect();
        let plate = plates
            .iter()
            .max_by(|a, b| a.width().total_cmp(&b.width()))
            .copied()
            .expect("the box's own plate is drawn");
        let mut buttons: Vec<egui::Rect> = plates
            .iter()
            .filter(|rect| rect.width() < 300.0)
            .copied()
            .collect();
        assert_eq!(buttons.len(), 2, "two buttons: {plates:?}");
        buttons.sort_by(|a, b| a.left().total_cmp(&b.left()));

        // Which button is which: the label that is drawn inside a button says so, and OK is the one that has
        // to be at the left, whatever the question is.
        let label_in = |labels: &[String], rect: egui::Rect| -> bool {
            shapes.iter().any(|clipped| match &clipped.shape {
                egui::Shape::Text(text) => {
                    labels.iter().any(|label| text.galley.text() == label)
                        && rect.contains(text.pos + text.galley.size() / 2.0)
                }
                _ => false,
            })
        };
        assert!(
            label_in(&["Quit".to_string()], buttons[0]),
            "OK is not the left button: {buttons:?}"
        );
        assert!(
            label_in(&["Stay".to_string()], buttons[1]),
            "the other button is not the right one: {buttons:?}"
        );

        let margin = 18.0;
        assert!(
            (buttons[0].left() - (plate.left() + margin)).abs() < 1.5,
            "OK is not at the left edge: {:?} in {:?}",
            buttons[0],
            plate
        );
        assert!(
            (buttons[1].right() - (plate.right() - margin)).abs() < 1.5,
            "the other button is not at the right edge: {:?} in {:?}",
            buttons[1],
            plate
        );
        assert!(
            buttons[1].left() - buttons[0].right() > 100.0,
            "and they are far apart: {:?} and {:?}",
            buttons[0],
            buttons[1]
        );
    }

    /// A notice has one answer — `OK`, at the left where it always is — and both keys, the button and a
    /// click beside it mean it.
    #[test]
    fn a_notice_has_one_way_out() {
        let ctx = crate::ui::style::headless_context();
        let mut dialog = Dialog::notice("Route saved", "3 routes in the library now");

        let (action, _) = frame(&ctx, &mut dialog, vec![]);
        assert_eq!(action, DialogAction::None);
        let (action, shapes) = frame(&ctx, &mut dialog, vec![]);
        assert_eq!(action, DialogAction::None);
        let drawn = texts(&shapes);
        assert!(drawn.iter().any(|line| line == "Route saved"));
        assert!(drawn.iter().any(|line| line == "OK"));
        assert!(
            !drawn.iter().any(|line| line == "Cancel"),
            "a notice has no second button: {drawn:?}"
        );

        let (action, _) = frame(&ctx, &mut dialog, vec![key(Key::Escape)]);
        assert_eq!(action, DialogAction::Yes, "escape reads a notice too");
        let (action, _) = frame(&ctx, &mut dialog, vec![key(Key::Enter)]);
        assert_eq!(action, DialogAction::Yes);
    }

    /// The keys are taken **out of the frame's input**, which is what lets the screen behind the box be
    /// drawn without it acting on the same key — the reason `keys` exists at all. Asserted from the other
    /// side: after the box has read them, the frame's input no longer has them.
    #[test]
    fn the_box_takes_its_keys_out_of_the_frame() {
        let ctx = crate::ui::style::headless_context();
        let dialog = Dialog::question("Quit rustbike?", "", "Quit", "Stay");
        let mut input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1400.0, 900.0),
            )),
            events: vec![key(Key::Enter), key(Key::Escape)],
            ..Default::default()
        };
        input.time = None;
        let mut left_behind = 0usize;
        let mut output = ctx.run_ui(input, |ui| {
            let answered = dialog.keys(ui.ctx());
            assert_ne!(answered, DialogAction::None);
            left_behind = ui.ctx().input(|input| {
                input
                    .events
                    .iter()
                    .filter(|event| {
                        matches!(
                            event,
                            egui::Event::Key {
                                key: Key::Enter | Key::Escape,
                                ..
                            }
                        )
                    })
                    .count()
            });
        });
        output.textures_delta.clear();
        assert_eq!(
            left_behind, 0,
            "the screen behind would have seen the box's keys"
        );
    }
}
