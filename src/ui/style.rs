//! A Bootstrap-shaped style for the app's controls.
//!
//! Bootstrap is a *shape* language before it is a colour scheme: a 6 px corner radius, a 1 px hairline,
//! a filled variant next to an outlined one, flat surfaces that do not grow on hover, and a short
//! colour transition between the states. That part travels; the CSS does not. egui has no stylesheet
//! and no `$theme-colors`, so what a control looks like comes from [`egui::Style`] — four widget states
//! (`noninteractive`, `inactive`, `hovered`, `active`), each with a fill, a frame stroke, a corner
//! radius and a text stroke ([`egui::WidgetVisuals`]). A button reads them through
//! `Style::button_style` (`egui-0.36.2/src/widget_style.rs:146`).
//!
//! Two consequences worth knowing before using this:
//!
//! * **The widget visuals are global.** `visuals.widgets` is also what `TextEdit`, `DragValue`,
//!   `Checkbox`, the scroll bars and the panel separators read, so [`apply`] restyles every control,
//!   not just buttons. That is the intent ("Formulare und Buttons optisch anlehnen"), but it is why
//!   the first pass runs through [`scoped`] on one page instead of everywhere at once.
//! * **A variant is not a class.** egui carries one colour per *state*, not per *variant*, so
//!   "primary filled" next to "outline" is written per button: [`button`] narrows the style to a
//!   variant's own three tones in a scope and then draws an ordinary `ui.button`. Bootstrap's own
//!   hover/active tones are *darker* than the base, which works on white; on these dark surfaces the
//!   hover goes **lighter** instead — the one deliberate deviation, because a darker dark is invisible.
//!
//! Colours are the palette from the project note, not Bootstrap's blue.

use egui::style::{WidgetVisuals, Widgets};
use egui::{
    Color32, CornerRadius, Margin, Response, Shadow, Stroke, Style, TextStyle, Ui, Vec2, WidgetText,
};

/// `#FBBA00` — the primary surface, and the one yellow the app has: the buttons, a chosen chip, the
/// handles in the route editor, the speed in the compact HUD, the hint line of a ride. Anything that
/// means "the app's amber" takes this value rather than a copy of it.
pub const AMBER: Color32 = Color32::from_rgb(0xFB, 0xBA, 0x00);
/// `#343C54` — the dark navy: the text that sits on the amber, and the surface of a control.
pub const INK: Color32 = Color32::from_rgb(0x34, 0x3C, 0x54);
/// `#FCBC8C` — the focus ring, and anything that wants attention without meaning "wrong".
pub const PEACH: Color32 = Color32::from_rgb(0xFC, 0xBC, 0x8C);
/// `#B4B3C3` — the muted text on a dark surface.
pub const GREY: Color32 = Color32::from_rgb(0xB4, 0xB3, 0xC3);
/// `#1946D2` — the app's blue: the map's position marker, and the marker in front of the route the
/// rider has picked. The one saturated tone of the palette that is not the amber, and the only one that
/// means "this is the one" without meaning "press me".
pub const BLUE: Color32 = Color32::from_rgb(0x19, 0x46, 0xD2);
/// `#602E12` — the dark edge, for outlines that have to read as drawn rather than as filled.
pub const BROWN: Color32 = Color32::from_rgb(0x60, 0x2E, 0x12);
/// `#397234` — the reassuring one: a step that is done, a target that is met.
pub const GREEN: Color32 = Color32::from_rgb(0x39, 0x72, 0x34);
/// The surface of a text field — [`INK`] at 72 %, i.e. a step darker than the plate it sits on: a field
/// is somewhere the rider types *into*, unlike a control that sits beside the page.
pub const FIELD_BG: Color32 = Color32::from_rgb(0x25, 0x2B, 0x3C);
/// `#EB6E64` — what a fault is written in: something the rider has to notice, without looking like
/// a control they could press. One owner, so a status line and a page row cannot disagree about
/// the colour of "wrong".
pub const FAULT: Color32 = Color32::from_rgb(235, 110, 100);

/// The green of a thing that is **in**: the tick beside a connected device, and the colour the ride's
/// status line writes `riding` in. One value for one meaning, wherever it is painted.
pub const OK: Color32 = Color32::from_rgb(90, 210, 110);

/// Bootstrap 5's control radius, `--bs-border-radius: 0.375rem` — 6 px at its 16 px root, and kept
/// absolute here on purpose: a radius is the one measurement that looks wrong when it scales.
const RADIUS: u8 = 6;
/// `.btn { border: 1px solid transparent }`, and the hairline every shaded card and table carries.
/// It is what `noninteractive.bg_stroke` draws for separators and panel edges too.
const HAIRLINE: f32 = 1.0;
/// `.btn { transition: color .15s, background-color .15s, … }` — egui blends between the widget states
/// on its own clock, so this is the whole of it.
const TRANSITION_S: f32 = 0.15;

/// Bootstrap's root font size — 1 rem. egui's own body text is 13 px, which is most of why a page reads
/// small next to its own large captions; Bootstrap's whole scale starts here, controls included.
pub const ROOT_PT: f32 = 16.0;
/// How tall a control is, in multiples of the root font size: Bootstrap's `.btn` measures 38 px at its
/// 16 px root, i.e. 2.375 rem — and its `.form-control` is the same, which is the point.
pub const CONTROL_HEIGHT_EM: f32 = 2.375;
/// `.btn { padding: .375rem .75rem }` in the same multiples of the body font size.
const CONTROL_PADDING_EM: Vec2 = Vec2::new(0.75, 0.375);
/// The box of a checkbox, in multiples of the root font size — and of a radio button, which reads the same
/// pair of numbers. It sits in a cell a control tall ([`CONTROL_HEIGHT_EM`]), so the difference is the
/// padding around it.
const CHECKBOX_EM: f32 = 1.4;
/// How much of that box the tick itself takes.
const CHECKBOX_INNER_OF_BOX: f32 = 0.6;

/// Shape a style the way Bootstrap 5 shapes its controls, and read their text at `body_pt`.
///
/// The size is Bootstrap's own root (see [`ROOT_PT`]), and everything measured in `rem` follows from
/// it: the padding, the control height. The rest — the radius, the hairline, the flat hover, the
/// transition — is the value Bootstrap uses, unchanged.
pub fn apply(style: &mut Style, body_pt: f32) {
    // The text first: the sizes below are derived from it.
    for tier in [TextStyle::Body, TextStyle::Button, TextStyle::Monospace] {
        style
            .text_styles
            .insert(tier, egui::FontId::proportional(body_pt));
    }
    // Bootstrap's `.small` is 0.875 rem; the tier stays a tier instead of collapsing into the body.
    style.text_styles.insert(
        TextStyle::Small,
        egui::FontId::proportional(body_pt * 0.875),
    );

    let body = body_pt.max(1.0);
    style.spacing.button_padding = CONTROL_PADDING_EM * body;
    style.spacing.interact_size.y = CONTROL_HEIGHT_EM * body;
    // The box of a checkbox is egui's fixed 14 px out of the box, and it does not follow the rider's text
    // size: at 1.5 × the writing grew and the box stayed 14 px in a 57 px cell, i.e. a tick a rider has to
    // aim at. It is drawn from the root size like everything else here (a radio button reads the same two
    // numbers), and the air left inside the cell — a control's height — is the padding it is clicked in.
    style.spacing.icon_width = CHECKBOX_EM * body;
    style.spacing.icon_width_inner = CHECKBOX_INNER_OF_BOX * style.spacing.icon_width;
    style.animation_time = TRANSITION_S;

    let radius = CornerRadius::same(RADIUS);
    let hairline = Stroke::new(HAIRLINE, lighten(INK, 0.22));

    // The resting control: a flat navy plate with a hairline. Bootstrap's filled variants repeat the
    // fill as their border, which leaves nothing to see where the surface and the page are this close
    // in value — so the hairline carries the edge instead.
    let resting = WidgetVisuals {
        weak_bg_fill: INK,
        bg_fill: INK,
        bg_stroke: hairline,
        fg_stroke: Stroke::new(1.0, GREY),
        corner_radius: radius,
        expansion: 0.0,
    };
    // Hover: a **whisper** lighter, not a highlight — the darker dark of Bootstrap's own derivation
    // disappears, and a plate that jumps a fifth of the way to white reads as a second surface rather than as
    // the same one under the pointer.
    let hovered = WidgetVisuals {
        weak_bg_fill: lighten(INK, 0.05),
        bg_fill: lighten(INK, 0.05),
        bg_stroke: Stroke::new(HAIRLINE, lighten(INK, 0.20)),
        fg_stroke: Stroke::new(1.0, lighten(GREY, 0.35)),
        corner_radius: radius,
        expansion: 0.0,
    };
    // Pressed. The peach ring stands in for Bootstrap's focus box-shadow: egui has no `:focus-visible`,
    // so a ring can only be shown whenever the control is held (or has focus) — which is most of the
    // time a rider looks at it anyway.
    let active = WidgetVisuals {
        weak_bg_fill: darken(INK, 0.80),
        bg_fill: darken(INK, 0.80),
        bg_stroke: Stroke::new(HAIRLINE + 1.0, PEACH),
        fg_stroke: Stroke::new(1.0, Color32::WHITE),
        corner_radius: radius,
        expansion: 0.0,
    };

    let widgets = &mut style.visuals.widgets;
    widgets.noninteractive.corner_radius = radius;
    widgets.noninteractive.bg_stroke = Stroke::new(HAIRLINE, Color32::from_gray(60));
    widgets.inactive = resting;
    widgets.hovered = hovered;
    widgets.active = active;
    // An open control (a menu, a closed combo box) is a control that is in use: same as hovered.
    widgets.open = hovered;

    // A text field sits *on* its surface rather than beside it, so it is a step darker than the page —
    // the one place where Bootstrap's light theme is turned around.
    style.visuals.extreme_bg_color = FIELD_BG;
    // What is selected: the amber, in the same pair as a primary button, so "chosen" reads the same
    // in a radio row as it does on a button.
    style.visuals.selection.bg_fill = AMBER;
    style.visuals.selection.stroke = Stroke::new(1.0, INK);
    // The text cursor and the panel resize handles: the peach, since the amber is the buttons' own.
    style.visuals.text_cursor.stroke.color = PEACH;

    // The tooltip: the app's own plate laid *over* the page — a step rounder than a control (it is not one),
    // with a hairline, a soft shadow and a little of the page showing through. egui builds every tooltip from
    // these, so one place shapes all of them: the ones that carry a key and the ones that carry a sentence (a
    // row's reason, a chip that cannot be chosen).
    style.visuals.window_fill = INK.gamma_multiply(TIP_OPACITY);
    style.visuals.window_stroke = Stroke::new(HAIRLINE, lighten(INK, 0.38));
    style.visuals.menu_corner_radius = CornerRadius::same(TIP_RADIUS);
    style.visuals.popup_shadow = Shadow {
        offset: [0, 3],
        blur: 10,
        spread: 0,
        color: Color32::from_black_alpha(90),
    };
    style.spacing.menu_margin = Margin::symmetric(TIP_PAD_X, TIP_PAD_Y);
}

/// How much of the page shows through a tooltip. Nearly opaque — enough to read as a plate that *rests* over
/// the screen rather than as part of it, not so little that a line of text sits on two backgrounds.
const TIP_OPACITY: f32 = 0.92;
/// A tooltip's radius: a step rounder than the app's controls, because it is not one.
const TIP_RADIUS: u8 = 8;
/// A tooltip's own padding. The frame reads it from the style, so it is a fixed couple of pixels like every
/// other piece of air in this app ([`PAGE_PAD`], the `add_space`s) — the *text* is what follows `text_scale`.
const TIP_PAD_X: i8 = 12;
const TIP_PAD_Y: i8 = 8;

/// Run a piece of a screen under the Bootstrap style, and nothing else.
///
/// The style is narrowed to the child `Ui` (`Ui::style_mut` is copy-on-write), so a page can be
/// restyled while the rest of the app keeps egui's own look — which is how this lands one screen at a
/// time instead of everywhere at once.
pub fn scoped<R>(ui: &mut Ui, body_pt: f32, add_contents: impl FnOnce(&mut Ui) -> R) -> R {
    ui.scope(|ui| {
        apply(ui.style_mut(), body_pt);
        add_contents(ui)
    })
    .inner
}

/// Which flavour of button to draw: Bootstrap's filled primary, a filled neutral, or an outlined one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Variant {
    /// Filled with the amber, dark text on it: the one button a screen wants the rider to press.
    Primary,
    /// Filled with the surface navy: everything else that acts.
    Secondary,
    /// Transparent with a drawn edge and coloured text — for the way *out* of a screen.
    Outline,
}

impl Variant {
    /// The fill of the three states, and the text on it.
    fn tones(self) -> (Color32, Color32, Color32, Color32) {
        match self {
            Variant::Primary => (AMBER, lighten(AMBER, 0.22), darken(AMBER, 0.88), INK),
            Variant::Secondary => (INK, lighten(INK, 0.10), darken(INK, 0.80), GREY),
            Variant::Outline => (
                Color32::TRANSPARENT,
                lighten(INK, 0.10),
                darken(INK, 0.80),
                GREY,
            ),
        }
    }

    fn write(self, widgets: &mut Widgets) {
        let (base, hovered, active, text) = self.tones();
        let edge = match self {
            // The way out is the one button that is an edge and nothing else, so it keeps the grey line.
            Variant::Outline => Stroke::new(HAIRLINE, GREY),
            // A filled button is **one surface**: its edge is its own fill, so there is no second tone drawn
            // around it. The shape still reads as a button — the fill is what does that — and the hover and
            // pressed states carry the change on their own.
            _ => Stroke::new(HAIRLINE, base),
        };
        let resting = WidgetVisuals {
            weak_bg_fill: base,
            bg_fill: base,
            bg_stroke: edge,
            fg_stroke: Stroke::new(1.0, text),
            ..widgets.inactive
        };
        widgets.inactive = resting;
        widgets.hovered = WidgetVisuals {
            weak_bg_fill: hovered,
            fg_stroke: Stroke::new(
                1.0,
                if self == Variant::Outline {
                    lighten(GREY, 0.35)
                } else {
                    text
                },
            ),
            ..resting
        };
        widgets.active = WidgetVisuals {
            weak_bg_fill: active,
            bg_fill: active,
            fg_stroke: Stroke::new(
                1.0,
                if self == Variant::Outline {
                    Color32::WHITE
                } else {
                    text
                },
            ),
            ..resting
        };
        widgets.open = widgets.hovered;
    }
}

/// The air a screen keeps from its window's own edges.
pub const PAGE_PAD: f32 = 22.0;

/// The size of a page's small print, in points before the rider's own scaling: the keys a screen
/// answers to, where its files live, which file a save writes. The smallest line a page has, on
/// purpose — a rider looks for it once.
pub const FOOTNOTE_PT: f32 = 10.0;

/// The size of a page's **hint line**: the sentence under a row of controls that says what the choice means
/// ("surface gravel (crr 0.012 = +1.2 % constant)"). One tier below a list row, because it is read once and
/// then only glanced at — at a body's size it competed with the answer it explains.
pub const HINT_PT: f32 = 12.0;

/// The size of a page's own title — the heading that says which screen is up.
///
/// One number for every page of the app, so the settings page, the ride list and a picker all start
/// at the same height and a rider moving between them does not see the type jump.
pub const TITLE_PT: f32 = 30.0;

/// The app's own name on the home screen.
///
/// Larger than any heading below it: it is the one line that says where the rider has landed, and it
/// is what makes the screen read as the front end of a session rather than as one more list.
pub const HOME_TITLE_PT: f32 = 42.0;

/// The size of a **button's** label on a page, before the rider's own scaling.
///
/// One number for every control of the app outside the ride view: "the same action looks the same on
/// every screen" is what this constant is for, and a button that sizes itself is the second number
/// that starts drifting.
pub const CONTROL_PT: f32 = 18.0;

/// The size of a line of **body text** on a page: the sentence under a heading, a route's summary,
/// a value the rider is reading rather than pressing. Smaller than [`CONTROL_PT`], larger than
/// [`ROW_PT`], so a page's own prose, its controls and its list stay three distinguishable tiers.
pub const BODY_PT: f32 = 15.0;

/// One **status line**: what a screen answers to, where its files are, what it last did.
///
/// Uniform on purpose, and smaller than everything else a screen lists — it is the state of a screen rather
/// than its content, and it is the same line in the bottom corner of every page (the settings page's
/// footnote, the start screen's foot, the ride list's foot, a fault that has to stay visible).
pub fn status_line(ui: &mut Ui, text: &str, scale: f32) {
    ui.label(egui::RichText::new(text).weak().size(FOOTNOTE_PT * scale));
}

/// A tick drawn with two strokes — painted, not typed.
///
/// egui's default font set has no check mark (a typed one arrives as a box — the app's first
/// pitfall), so the tick is two lines on a small allocated box. Two callers draw it: the ride's
/// status line, where it says a device is connected, and the start screen's connection block.
pub fn tick_marker(ui: &mut Ui, size: f32, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::hover());
    let painter = ui.painter();
    let a = egui::pos2(rect.min.x + size * 0.10, rect.min.y + size * 0.52);
    let b = egui::pos2(rect.min.x + size * 0.38, rect.min.y + size * 0.80);
    let c = egui::pos2(rect.min.x + size * 0.90, rect.min.y + size * 0.16);
    let stroke = egui::Stroke::new((size * 0.16).max(1.5), color);
    painter.line_segment([a, b], stroke);
    painter.line_segment([b, c], stroke);
}

/// A cross drawn with two strokes: the status line's mark for a device that is not
/// there. Painted for the same reason as the tick below.
pub fn cross_marker(ui: &mut egui::Ui, size: f32, color: egui::Color32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::hover());
    let stroke = egui::Stroke::new((size * 0.16).max(1.5), color);
    let pad = size * 0.18;
    let painter = ui.painter();
    painter.line_segment(
        [
            egui::pos2(rect.min.x + pad, rect.min.y + pad),
            egui::pos2(rect.max.x - pad, rect.max.y - pad),
        ],
        stroke,
    );
    painter.line_segment(
        [
            egui::pos2(rect.max.x - pad, rect.min.y + pad),
            egui::pos2(rect.min.x + pad, rect.max.y - pad),
        ],
        stroke,
    );
}

/// The same line, in the colour a fault is written in: a status line a rider has to notice.
pub fn status_error(ui: &mut Ui, text: &str, scale: f32) {
    ui.label(
        egui::RichText::new(text)
            .size(FOOTNOTE_PT * scale)
            .color(FAULT),
    );
}

/// How much air a **group heading** keeps above and below itself, in points before the rider's own
/// scaling.
///
/// [`section_label`] draws it, so every heading on every page keeps the same distance from what is above
/// it and from the row it names — "generell etwas mehr Abstand zu allen Titeln verwenden (einheitlich)".
/// A page that adds its own `add_space` around a heading is the page that will end up with a second
/// number.
pub const HEADING_ABOVE_PT: f32 = 18.0;
/// The air between a heading and the first thing under it. Larger than a row gap on purpose: a heading
/// belongs to what follows it, and at a row's distance it read as part of the line above.
pub const HEADING_BELOW_PT: f32 = 10.0;

/// The air under a **page title** (the screen's own heading, [`TITLE_PT`]), before its content or the
/// rule that separates it from it.
pub const TITLE_GAP_PT: f32 = 16.0;

/// A heading that groups what comes under it, with the air that belongs to one. **White**, not the weak
/// grey it used to be: it is a screen's structure, and at the same weight as the field labels under it, it
/// read as one more label.
pub fn section_label(ui: &mut Ui, title: &str, scale: f32) {
    ui.add_space(HEADING_ABOVE_PT * scale);
    ui.label(
        egui::RichText::new(title)
            .color(Color32::WHITE)
            .size(13.0 * scale),
    );
    ui.add_space(HEADING_BELOW_PT * scale);
}

/// The text size of **one line in a list** — a route on the start screen, a ride in the history —
/// before the rider's own scaling. The smallest size the app uses on purpose: a list is long, the
/// rider is looking for a line and not reading it, and the two lists that use it have to look like the
/// same list. Both take it from here so that shrinking one cannot leave the other behind.
pub const ROW_PT: f32 = 14.0;

/// The least air a window edge may get for a screen not to look glued to it — what the padding tests
/// measure against, so that dropping [`PAGE_PAD`] to nothing fails them instead of passing them. An
/// assertion against the very constant it checks is true when that constant is zero, which is exactly
/// the case it has to catch.
#[cfg(test)]
pub const LEAST_PAD: f32 = 12.0;

/// Run a screen inside a rect inset by [`PAGE_PAD`] from the window's edges.
///
/// A rect and not a `Frame`'s inner margin: a frame takes its size from its content, and a screen with
/// a scroll area in it would then have no height left to hand to it. The inset comes from the ui's own
/// available rect, so a screen can paint its background full bleed first and pad only what it lays out.
pub fn padded<R>(ui: &mut Ui, add_contents: impl FnOnce(&mut Ui) -> R) -> R {
    let area = ui.available_rect_before_wrap().shrink(PAGE_PAD);
    ui.scope_builder(egui::UiBuilder::new().max_rect(area), add_contents)
        .inner
}

/// A button in one of the [`Variant`]s: the style is narrowed to the variant's own tones for the
/// length of the call, so the fill follows hover and press the way any egui button does.
pub fn button(ui: &mut Ui, variant: Variant, text: impl Into<WidgetText>) -> Response {
    button_enabled(ui, true, variant, text)
}

/// The same button, with the rider's right to press it. A button that is not allowed to be pressed
/// keeps the disabled look egui gives it — this style leaves `noninteractive` alone for exactly that.
///
/// The **whole shape** is applied inside the call, not only the variant's tones: a button has to look
/// the same on every screen, whether or not that screen runs under the style as a whole. That is how
/// this reaches the rest of the app without touching what those screens draw *around* their buttons.
pub fn button_enabled(
    ui: &mut Ui,
    enabled: bool,
    variant: Variant,
    text: impl Into<WidgetText>,
) -> Response {
    ui.add_enabled_ui(enabled, |ui| {
        let style = ui.style_mut();
        apply(style, ROOT_PT);
        variant.write(&mut style.visuals.widgets);
        ui.button(text)
    })
    .inner
}

/// The **light padding between a pictogram and the name** beside it, as a share of the text's own size.
///
/// egui's own gap for two atoms is `Spacing::icon_spacing` (4 pt) — the gap of a checkbox's box and its
/// label, which are two halves of one control. A button's mark is a mark and not half a word, so it
/// stands a little further off ("ein leichtes Padding zwischen Icon und Text").
const ICON_GAP_OF_TEXT: f32 = 0.45;

/// The extra air a button with a mark keeps on its **right**, in pixels: the plate ends a little after the
/// words instead of exactly at them.
///
/// It cannot go into the button's padding — egui's `button_padding` is symmetric — so it goes into the label's
/// own box: a `Button` measures its atoms, and the text is painted at the left edge of the box it was given,
/// which puts the whole of it on the right.
const ICON_RIGHT_PAD_PX: f32 = 5.0;

/// The content of a button with a mark: the mark, then the label in a box [`ICON_RIGHT_PAD_PX`] wider than the
/// words themselves. Both icon buttons of the app are built from this, so the air is the same one.
fn icon_label(
    ui: &Ui,
    icon: egui_material_icons::MaterialIcon,
    label: &str,
    size: f32,
) -> (egui::RichText, egui::Atom<'static>) {
    use egui::AtomExt as _;
    let galley = ui.painter().layout_no_wrap(
        label.to_owned(),
        egui::FontId::proportional(size),
        Color32::WHITE,
    );
    let boxed = egui::Atom::from(egui::RichText::new(label).size(size)).atom_size(egui::vec2(
        galley.size().x + ICON_RIGHT_PAD_PX,
        galley.size().y,
    ));
    (mark(icon, size), boxed)
}

/// The air between two **choices** in a row, as a share of the choice's measure. More than the
/// `item_spacing` egui gives controls that belong together: two choices are two decisions, and two that
/// touch read as one control.
const CHOICE_GAP_OF_MEASURE: f32 = 0.55;

/// The size of a **choice's label and mark**, before the rider's own scaling.
///
/// Two numbers, not one, and this is the smaller of them: the writing inside a choice is the quiet part,
/// the box is what the rider aims at. [`CHOICE_MEASURE_PT`] is the box.
pub const CHIP_PT: f32 = 15.0;

/// The **measure a choice keeps**: the size its pictogram is drawn at, and the floor of its box.
///
/// A control's size ([`CONTROL_PT`]), so a smaller label does not make a *smaller* choice — and it is
/// passed in from the call site rather than read from the style, because the home screen runs on egui's
/// own style: the button tier there is 13 pt and does not follow `text_scale`, which is exactly how the
/// first version of this control ended up at 13 pt in an 18 pt box ("die Chips sind nur ein bisschen zu
/// klein" — measured at `text_scale` 1.6: 61.6 x 18 pt, and 35 pt is what a chip was).
pub const CHOICE_MEASURE_PT: f32 = CONTROL_PT;

/// How much air a chip keeps on **each** side of its words, in pixels, on top of the button padding every
/// control has. A chip is one word with a mark; without it the plate hugs the label and the chip reads as a
/// squeezed button rather than as a choice. Fixed pixels, like the air of every other control — the *text* is
/// what follows the rider's scaling.
pub const CHIP_SIDE_PAD_PX: f32 = 5.0;

/// Register the **icon face** on a context — **before its first frame**.
///
/// epaint does not draw a hole for a family it does not know, it **panics** (`"FontFamily::Name(…) is not
/// bound to any fonts"`, `epaint-0.36.2/src/text/fonts.rs:1025`), and the families are read from the
/// definitions the pass was built with — so registering *during* a frame is too late for that frame.
/// Hence one call at each place a context is made: the window ([`crate::main`]) and a headless harness
/// ([`headless_context`], which is why every test context goes through that one function).
pub fn register_icon_face(ctx: &egui::Context) {
    egui_material_icons::initialize(ctx);
}

/// A `Context` for a headless harness: the icon face is registered, so a widget that draws a mark has a
/// family to lay it out in. A test that made its own `crate::ui::style::headless_context()` would panic the moment a
/// button with a mark is drawn.
#[cfg(test)]
pub(crate) fn headless_context() -> egui::Context {
    let ctx = egui::Context::default();
    register_icon_face(&ctx);
    ctx
}

/// A pictogram as the atom that goes into a widget: the icon face's family, the widget's **own** ink
/// (nothing here has a colour of its own, so a variant, a hover and a disabled state all arrive with the
/// widget) and the size of the writing beside it.
pub fn mark(icon: egui_material_icons::MaterialIcon, size: f32) -> egui::RichText {
    icon.rich_text().size(size)
}

/// A [`Variant`] button **with a pictogram in front of its name** — the shape every action button of the
/// app wears since 2026-11-07.
///
/// The glyph rides in the button as an **atom**, so egui lays it out, clips it and fades it with the
/// widget like the word beside it: no cell to reserve, no painter to call after the layout, and the
/// disabled look comes for free. [`ICON_GAP_OF_TEXT`] is the air between the two, set once here instead of
/// at every call site.
pub fn button_with_icon(
    ui: &mut Ui,
    variant: Variant,
    icon: egui_material_icons::MaterialIcon,
    label: &str,
    size: f32,
) -> Response {
    button_enabled_with_icon(ui, true, variant, icon, label, size)
}

/// The same button, with the rider's right to press it — see [`button_enabled`].
pub fn button_enabled_with_icon(
    ui: &mut Ui,
    enabled: bool,
    variant: Variant,
    icon: egui_material_icons::MaterialIcon,
    label: &str,
    size: f32,
) -> Response {
    ui.add_enabled_ui(enabled, |ui| {
        let style = ui.style_mut();
        apply(style, ROOT_PT);
        variant.write(&mut style.visuals.widgets);
        ui.spacing_mut().icon_spacing = ICON_GAP_OF_TEXT * size;
        ui.add(egui::Button::new(icon_label(ui, icon, label, size)))
    })
    .inner
}

/// The page's one emphasised action, with its mark: the amber button, `enabled` or not.
pub fn action_button_with_icon(
    ui: &mut Ui,
    enabled: bool,
    icon: egui_material_icons::MaterialIcon,
    label: &str,
    scale: f32,
) -> Response {
    button_enabled_with_icon(
        ui,
        enabled,
        Variant::Primary,
        icon,
        label,
        CONTROL_PT * scale,
    )
}

/// A choice in a row — the surface and the view rows of the home screen: **a normal button**, in the look
/// the settings page's switches wear ([`toggle`]), with its mark in front of the name.
///
/// It *is* that widget: `Button::new(..).selected(selected).frame(true).frame_when_inactive(true)`. The
/// frame is asked for in **both** states (a selectable button paints none while it is not chosen, so an
/// unchosen chip used to be bare words beside an amber sibling), the chosen one wears egui's `selection`
/// plate, and a choice that cannot be taken is disabled by the call site and fades with its mark.
///
/// **`scale` is handed in**, and that is the important part: a choice stands on a **page that applies no
/// style** (the home screen sizes its own text with `text_scale`), so reading the style's button tier gave
/// 13 pt that followed nothing — the row came out at 18 pt tall where a chip had been 35. The label and the
/// mark are set at [`CHIP_PT`], and the **box** keeps the measure of a control ([`CHOICE_MEASURE_PT`]):
/// `interact_size` floors the whole box, so it is set to the line this label would take at the measure, plus
/// the frame's padding.
pub fn choice(
    ui: &mut Ui,
    selected: bool,
    icon: egui_material_icons::MaterialIcon,
    label: &str,
    scale: f32,
) -> Response {
    let size = CHIP_PT * scale;
    let measure = CHOICE_MEASURE_PT * scale;
    // The box's floor: the height **this label would have at a control's size** — measured, never taken
    // from `row_height` (which under-reports the line egui actually lays out).
    let line = egui::WidgetText::from(egui::RichText::new(label).size(measure)).into_galley(
        ui,
        Some(egui::TextWrapMode::Extend),
        f32::INFINITY,
        TextStyle::Body,
    );
    ui.spacing_mut().interact_size.y = line.size().y + 2.0 * ui.spacing().button_padding.y;
    ui.scope(|ui| {
        ui.spacing_mut().icon_spacing = ICON_GAP_OF_TEXT * size;
        // A chip is wider than a button: [`CHIP_SIDE_PAD_PX`] on both sides of its words. The button padding
        // is symmetric, so *this* is the one place the extra air can simply be added to it.
        ui.spacing_mut().button_padding.x += CHIP_SIDE_PAD_PX;
        // The chosen chip is the app's **amber with dark writing on it**, and it says so itself: the home
        // screen applies no style, so egui's own blue selection would be what a rider saw there — the same
        // chip amber on the settings page and blue on the home screen.
        let visuals = ui.visuals_mut();
        visuals.selection.bg_fill = AMBER;
        visuals.selection.stroke = Stroke::new(1.0, INK);
        ui.add(
            egui::Button::new((mark(icon, size), egui::RichText::new(label).size(size)))
                .selected(selected)
                .frame(true)
                .frame_when_inactive(true),
        )
    })
    .inner
}

/// The size a control's writing has under the style the page runs.
///
/// A choice's mark is set at that size, because its label is not given one: two sizes would be two
/// answers to "how big is a control's writing".
fn button_text_pt(ui: &Ui) -> f32 {
    ui.style()
        .text_styles
        .get(&TextStyle::Button)
        .map_or(CONTROL_PT, |font| font.size)
}

/// A row of [`choice`]s: the air between two of them, and the row itself.
///
/// One function, so both choice rows of the home screen are the same row and the spacing is a decision
/// made once ([`CHOICE_GAP_OF_MEASURE`]) instead of a number per call site.
pub fn choice_row<R>(ui: &mut Ui, scale: f32, add_contents: impl FnOnce(&mut Ui) -> R) -> R {
    let gap = CHOICE_GAP_OF_MEASURE * CHOICE_MEASURE_PT * scale;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        add_contents(ui)
    })
    .inner
}

/// The way out of a page, in the same place on every page: the outlined button at the **right** end of
/// the page's foot, labelled with what it does — and the key it mirrors, in its tooltip.
///
/// A page reachable by a key is a page a mouse-only rider cannot leave, and a way back spelled
/// differently on each screen ("Back (esc)", "Back (h)", a bare "Back") is a way back the rider has
/// to look for. One function, so the label and the shape are the same everywhere.
pub fn back_button(ui: &mut Ui, key: &str, scale: f32) -> bool {
    shortcut(
        button_with_icon(
            ui,
            Variant::Outline,
            crate::ui::icons::BACK,
            "Back",
            CONTROL_PT * scale,
        ),
        key,
        scale,
    )
    .clicked()
}

/// A control that keeps **egui's own look** and gains a mark — the small controls inside a form
/// (`rescan`, `learn up`, `+ level`): they read the style's button tier and are not one of the page's
/// buttons, so restyling them here would be a second answer to what a control looks like.
///
/// The gap is the same [`ICON_GAP_OF_TEXT`] as everywhere, so a mark stands off its name by one rule.
pub fn plain_with_icon(
    ui: &mut Ui,
    icon: egui_material_icons::MaterialIcon,
    label: &str,
) -> Response {
    let size = button_text_pt(ui);
    ui.scope(|ui| {
        ui.spacing_mut().icon_spacing = ICON_GAP_OF_TEXT * size;
        ui.add(egui::Button::new(icon_label(ui, icon, label, size)))
    })
    .inner
}

/// One choice of a toggle row: a control in **both** states, and still egui's own widget — [`Ui::selectable_label`]
/// *is* this button, with the frame skipped while it is not chosen, so an unchosen toggle was bare words on the
/// page beside a chosen one that wore the amber: a pair of which only one half looked pressable. The frame is
/// asked for in both states, so the resting half is the same control one tone down — the plate and the hairline
/// out of `widgets.inactive`, the amber out of `selection`.
///
/// The label is **not** given a size: it is read at the style's own button tier
/// ([`Style::text_styles`], `body_pt` — see [`apply`]), which is what this widget read before, and a size
/// passed here would be a second answer to "how big is a control's writing". It is a step below [`CONTROL_PT`]
/// on purpose: a toggle stands beside a page's *fields*, not beside its action button.
pub fn toggle(ui: &mut Ui, selected: bool, label: &str) -> Response {
    ui.add(
        egui::Button::new(label)
            .selected(selected)
            .frame(true)
            .frame_when_inactive(true),
    )
}

/// [`toggle`] as a value: the button that sets `value` to `this`, and reads as chosen while it already is.
/// The same shape as egui's `selectable_value`, so a call site still reads as one choice of a row.
pub fn toggle_value<T: PartialEq>(ui: &mut Ui, value: &mut T, this: T, label: &str) -> Response {
    let selected = *value == this;
    let mut response = toggle(ui, selected, label);
    if response.clicked() {
        *value = this;
        response.mark_changed();
    }
    response
}

/// The radius every control of this app is rounded by (`6`), named once for the parts that are painted
/// rather than laid out.
pub const CORNER: u8 = 6;

/// How a **compact control** — one that is painted into the thing it belongs to rather than laid out as a
/// widget — wears its plate.
///
/// Four states and no `bool`s, because "there is a button here", "the pointer is on it", "it is there but
/// nothing can be pressed" and "there is no plate at all" are four different things, and a control that is
/// only a **state** (a ride Strava already has) is not a disabled button: it has no plate to be greyed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Plate {
    /// A button, resting.
    Resting,
    /// A button under the pointer.
    Hovered,
    /// A control that is there and cannot be pressed.
    Disabled,
    /// No plate at all.
    None,
}

/// Paint the plate of a compact control — the shape a [`Variant::Secondary`] button wears, because it is
/// the same kind of thing: the surface navy, a hairline edge, the app's own radius, one tone up under the
/// pointer, and one tone **down** where nothing can be pressed.
///
/// Where the control *is* stays the caller's business — the list that placed it also does the hit test — so
/// nothing here reads the pointer; the state is handed in.
pub fn control_plate(painter: &egui::Painter, rect: egui::Rect, plate: Plate) {
    let (base, ..) = Variant::Secondary.tones();
    let (fill, edge) = match plate {
        Plate::None => return,
        // One surface, like the button this is a small copy of: the edge is the fill's own colour.
        Plate::Resting => (base, base),
        Plate::Hovered => (lighten(base, 0.10), lighten(base, 0.10)),
        // `darken(…, 0.80)` is the pressed tone of the same variant: a control that cannot be pressed is
        // drawn a step under the surface it rests on, which is what "greyed out" looks like here.
        Plate::Disabled => (darken(base, 0.55), darken(base, 0.70)),
    };
    painter.rect(
        rect,
        CORNER,
        fill,
        Stroke::new(HAIRLINE, edge),
        egui::StrokeKind::Inside,
    );
}

/// Draw a **mark alone**, centred in `rect` — the whole content of a control that is only a pictogram,
/// which is what a row's own buttons are: one square, one symbol, and the meaning in its tooltip.
pub fn control_mark(
    painter: &egui::Painter,
    rect: egui::Rect,
    icon: egui_material_icons::MaterialIcon,
    size: f32,
    colour: Color32,
) {
    let glyph = painter.layout_no_wrap(
        icon.codepoint.to_string(),
        egui::FontId::new(size, icon.font_family()),
        colour,
    );
    painter.galley(
        egui::pos2(
            rect.center().x - glyph.size().x / 2.0,
            rect.center().y - glyph.size().y / 2.0,
        ),
        glyph,
        colour,
    );
}

/// The size of a **tooltip's** line, before the rider's own scaling.
///
/// One tier below a list row ([`ROW_PT`]) and the same size as a page's own small print (the `help` line
/// beside a form field, also 12 pt): a tooltip is a small fact a rider needs once — which key also works,
/// why this row cannot be picked — read while the pointer happens to be there, so it is the quiet tier of
/// the app rather than the row's own. It used to be drawn at [`ROW_PT`], i.e. as large as a list row
/// ("jetzt noch die Schriftgröße aller Tooltips kleiner").
///
/// One constant for **every** tooltip: a key's and a sentence's have to look like the same thing, and a size
/// passed per call site is a size that drifts. (The table draws its rows at the font it is handed — that is
/// [`ROW_PT`] × the rider's scale — and takes this tier out of that font, since it has no scale of its own.)
pub const TIP_PT: f32 = 12.0;

/// The shape of every tooltip in the app: one line, in the app's plate over the page.
///
/// `size` is the line's own size — the caller's scaling, applied, out of [`TIP_PT`]. One function, because a
/// tooltip that carries a *key* and one that carries a *sentence* have to look like the same thing, and
/// because `on_hover_text` would draw it in the style's root size, which is not the rider's `text_scale`.
pub fn tip(response: egui::Response, text: impl Into<String>, size: f32) -> egui::Response {
    let text = text.into();
    response.on_hover_ui(|ui| {
        ui.label(egui::RichText::new(text).size(size));
    })
}

/// The key a button *also* answers to, in its tooltip instead of in its label.
///
/// "Connect (o)" is a button named after a key: the label says what the button does, and which key does the
/// same is a second, smaller fact — one a rider needs once, on the way in, which is what a tooltip is for.
pub fn shortcut(response: egui::Response, keys: &str, scale: f32) -> egui::Response {
    tip(response, shortcut_text(keys), TIP_PT * scale)
}

/// What a key's tooltip says. One owner of the wording, so a test can pin it without a pointer.
pub fn shortcut_text(keys: &str) -> String {
    format!("Key: {keys}")
}

/// The action button of a page: the one the rider is meant to press, in the filled amber.
///
/// Same label size as [`back_button`] — the pair belongs to the page, not to the screen that happens
/// to draw it.
pub fn action_button(ui: &mut Ui, enabled: bool, text: &str, scale: f32) -> Response {
    button_enabled(
        ui,
        enabled,
        Variant::Primary,
        egui::RichText::new(text).size(CONTROL_PT * scale),
    )
}

/// Reserve the bottom strip of a page, draw it, and ask for the frame that settles it.
///
/// egui sizes a panel from the size it had **last** frame and clips its content to that: the frame in
/// which the strip grows shows it cut off, and egui asks for no repaint for it — so on an idle screen
/// the clipped frame is what the rider sees. Asking for that extra frame here is the whole fix, and it
/// is one function so that every page of the app keeps its controls and its small print the same way.
///
/// The panel is reserved *before* the page's content, which is what makes the content give way instead
/// of the strip moving off the window. `id` has to be the page's own (a panel's stored size is keyed by
/// it), and `remembered` is the height seen last frame — one field per page.
pub fn foot_panel<R>(
    ui: &mut Ui,
    id: &'static str,
    remembered: &mut f32,
    add: impl FnOnce(&mut Ui) -> R,
) -> R {
    let foot = egui::Panel::bottom(id)
        // No frame of its own: a place to put a page's controls and small print, not a strip — with the
        // default margin the content would sit 8 px in from the page's own left edge.
        //
        // What it does carry is the page's own inset **above** its first row. The panel ends at the page's
        // edge, so the room *below* its last line is already `PAGE_PAD` of page background: with six pixels
        // above the controls and twenty-two below them, the buttons read as glued to the line where the
        // content stops. Same air on both sides is what makes it the page's foot.
        .frame(egui::Frame::new().inner_margin(egui::Margin {
            left: 0,
            right: 0,
            top: PAGE_PAD as i8,
            bottom: 0,
        }))
        .show(ui, add);
    let height = foot.response.rect.height();
    if (height - *remembered).abs() > 0.5 {
        *remembered = height;
        ui.ctx().request_repaint();
    }
    foot.inner
}

/// `TextEdit`'s margin, so a text field comes out as tall as the controls beside it.
///
/// Bootstrap's `.form-control` is exactly as tall as its `.btn`; egui's own `Margin::symmetric(4, 2)`
/// leaves a field visibly shorter and thinner than the button next to it. The vertical half is
/// whatever it takes to reach the control height, the horizontal half is
/// Bootstrap's `.75rem` at the root size — the same padding the buttons get.
pub fn field_margin(ui: &Ui) -> egui::Margin {
    let text = ui.text_style_height(&TextStyle::Body);
    let style = ui.style();
    let vertical = (style.spacing.interact_size.y - text) / 2.0;
    let horizontal = style
        .text_styles
        .get(&TextStyle::Body)
        .map_or(ROOT_PT, |font| font.size)
        * CONTROL_PADDING_EM.x;
    egui::Margin::symmetric(
        horizontal.round().clamp(2.0, 32.0) as i8,
        vertical.round().clamp(2.0, 32.0) as i8,
    )
}

/// A piece of colour `t` of the way towards white.
fn lighten(color: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let mix = |c: u8| (f32::from(c) + (255.0 - f32::from(c)) * t).round() as u8;
    Color32::from_rgb(mix(color.r()), mix(color.g()), mix(color.b()))
}

/// `factor` of the colour's own value — the same multiplicative darkening Bootstrap derives its hover
/// and active tones with, kept here so a variant's three tones cannot drift apart.
fn darken(color: Color32, factor: f32) -> Color32 {
    let factor = factor.clamp(0.0, 1.0);
    let scale = |c: u8| (f32::from(c) * factor).round() as u8;
    Color32::from_rgb(scale(color.r()), scale(color.g()), scale(color.b()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::SurfaceKind;
    use egui::Rect;

    /// A frame of a `Ui`, with the painted rectangles handed back. The style is **not** applied here:
    /// a test says which of the two it wants, so a test about the style escaping cannot be fooled by
    /// the harness having applied it to everything anyway.
    fn run(add: impl FnOnce(&mut Ui)) -> Vec<egui::epaint::RectShape> {
        let mut add = Some(add);
        let ctx = crate::ui::style::headless_context();
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::pos2(0.0, 0.0),
                    egui::vec2(400.0, 200.0),
                )),
                ..Default::default()
            },
            |ui| add.take().expect("one frame")(ui),
        );
        output.textures_delta.clear();
        output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Rect(rect) => Some(rect.clone()),
                _ => None,
            })
            .collect()
    }

    /// The same, under the Bootstrap style — what a page sees.
    fn paint(add: impl FnOnce(&mut Ui)) -> Vec<egui::epaint::RectShape> {
        run(|ui| scoped(ui, ROOT_PT, add))
    }

    /// A frame under the Bootstrap style at the rider's own size.
    fn paint_at(scale: f32, add: impl FnOnce(&mut Ui)) -> Vec<egui::epaint::RectShape> {
        run(|ui| scoped(ui, ROOT_PT * scale, add))
    }

    /// A toggle nobody has chosen is a **control**, not bare words: it wears the resting plate and its
    /// hairline, one tone below the amber of the chosen half beside it.
    ///
    /// `selectable_label` paints no frame at all while it is not selected, so the unchecked half of a row was
    /// a word sitting on the page while its neighbour wore the amber — one control of the pair pressable, and
    /// the rider has to guess which. Read off the painted rectangles, because that *is* the difference.
    #[test]
    fn an_unchosen_toggle_wears_the_resting_plate() {
        let mut rects = Vec::new();
        let painted = paint(|ui| {
            rects.push(toggle(ui, false, "imperial").rect);
            rects.push(toggle(ui, true, "metric").rect);
        });
        // The style *is* applied in this harness, so the resting plate is the page's own navy.
        let plate = |index: usize| {
            painted
                .iter()
                .find(|rect| rect.rect.intersects(rects[index]) && rect.rect.size().x < 300.0)
                .map(|rect| (rect.rect, rect.fill, rect.stroke))
                .unwrap_or_else(|| panic!("the toggle {index} painted no plate"))
        };
        let (off, off_fill, off_stroke) = plate(0);
        let (on, on_fill, _) = plate(1);
        assert!(
            off_fill != Color32::TRANSPARENT,
            "the unchosen toggle has a fill: {off_fill:?} at {off:?}"
        );
        assert!(
            off_stroke.width >= HAIRLINE,
            "and an edge: {:?} at {off:?}",
            off_stroke
        );
        assert_eq!(
            on_fill, AMBER,
            "while the chosen one is still the amber at {on:?}"
        );
    }

    /// The label of a toggle is read at the **style's own** tier, a step below a control's ([`CONTROL_PT`]):
    /// a toggle stands beside a page's fields, not beside its action button.
    ///
    /// It is the size this widget read before any of this — [`Ui::selectable_label`] is the same button, and a
    /// size passed to it would be a second answer to "how big is a control's writing". The wish that put it
    /// there: „der Text der Toggles sind jetzt zu groß" (18 pt had been passed, the widget reads `body_pt`).
    #[test]
    fn the_label_of_a_toggle_is_not_a_control_label() {
        let scale = 1.0;
        let mut style_tier = 0.0;
        let mut control = 0.0;
        let mut output = crate::ui::style::headless_context().run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::pos2(0.0, 0.0),
                    egui::vec2(400.0, 200.0),
                )),
                ..Default::default()
            },
            |ui| {
                scoped(ui, ROOT_PT * scale, |ui| {
                    toggle(ui, false, "imperial");
                    let line = |ui: &Ui, size: f32| {
                        egui::WidgetText::from(egui::RichText::new("imperial").size(size))
                            .into_galley(
                                ui,
                                Some(egui::TextWrapMode::Extend),
                                f32::INFINITY,
                                TextStyle::Body,
                            )
                            .size()
                            .y
                    };
                    style_tier = line(
                        ui,
                        ui.style()
                            .text_styles
                            .get(&TextStyle::Button)
                            .map_or(0.0, |font| font.size),
                    );
                    control = line(ui, CONTROL_PT * scale);
                });
            },
        );
        output.textures_delta.clear();
        let drawn = output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) => Some(text.galley.size().y),
                _ => None,
            })
            .fold(0.0_f32, f32::max);
        assert!(
            drawn > 0.0 && (drawn - style_tier).abs() < 1.0,
            "the toggle's label is drawn {drawn} pt tall, and the style's button tier measures {style_tier}"
        );
        assert!(
            style_tier < control,
            "and that tier is the smaller one: {style_tier} against a control's {control}"
        );
    }

    /// **Every tooltip reads at one size**, and that size is a step below a list row's ([`ROW_PT`]): a
    /// tooltip is a fact read in passing — which key also works, why a row cannot be picked — not a row
    /// ("jetzt noch die Schriftgröße aller Tooltips kleiner"). It was drawn at [`ROW_PT`] before, i.e. as
    /// large as the list row it hangs from.
    ///
    /// Measured on the tooltip egui actually draws: the pointer comes to rest on a button and the clock runs
    /// past egui's own delay. A screen's own harness cannot do this (a panel and a scroll area keep the hover
    /// from registering — see the note in `ui::start`'s shortcut test), which is why this lives with the
    /// shape: the size is the style's business, not a page's.
    #[test]
    fn a_tooltip_is_read_one_tier_below_a_list_row() {
        let scale = 1.5;
        let ctx = crate::ui::style::headless_context();
        let mut button = Rect::NOTHING;
        let mut drawn: Vec<(String, f32)> = Vec::new();
        let mut pending: Vec<egui::Event> = Vec::new();
        let mut time = 0.0_f64;

        // Frames until the tooltip is up — it waits for a pointer that is **still**, so the pointer is parked
        // once (after the first frame knows where the button is) and only the clock moves after that.
        for frame in 0..10 {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::pos2(0.0, 0.0),
                        egui::vec2(400.0, 200.0),
                    )),
                    events: std::mem::take(&mut pending),
                    time: Some(time),
                    ..Default::default()
                },
                |ui| {
                    scoped(ui, ROOT_PT * scale, |ui| {
                        button = shortcut(ui.button("Connect"), "o", scale).rect;
                    });
                },
            );
            output.textures_delta.clear();
            if frame == 0 {
                pending.push(egui::Event::PointerMoved(button.center()));
            }
            time += 0.2;
            drawn = output
                .shapes
                .iter()
                .filter_map(|clipped| match &clipped.shape {
                    egui::Shape::Text(text) => Some((
                        text.galley.text().to_string(),
                        text.galley.job.sections[0].format.font_id.size,
                    )),
                    _ => None,
                })
                .collect();
            if drawn.iter().any(|(line, _)| line.starts_with("Key: ")) {
                break;
            }
        }

        let (text, size) = drawn
            .iter()
            .find(|(line, _)| line.starts_with("Key: "))
            .map(|(line, size)| (line.clone(), *size))
            .unwrap_or_else(|| panic!("the tooltip is drawn once the pointer rests: {drawn:?}"));
        assert_eq!(text, "Key: o", "the key's wording, from its one owner");
        assert!(
            (size - TIP_PT * scale).abs() < 0.01,
            "the tooltip reads at {size} px; the tooltip's own tier ([TIP_PT] {TIP_PT}) says {}",
            TIP_PT * scale
        );
        assert!(
            size < ROW_PT * scale,
            "and it is smaller than a list row: {size} px against {}",
            ROW_PT * scale
        );
    }

    /// The box of a checkbox follows the **rider's** text size, and the cell it sits in is a control tall —
    /// the difference of the two is the padding it is clicked in.
    ///
    /// Both numbers were egui's own before: `icon_width` is a fixed 14 px out of the box, so at a larger text
    /// size the writing grew and the box did not (measured: a 14 px box in a 57 px cell at 1.5 ×, i.e. a tick
    /// a rider has to aim at, with padding nobody can see).
    #[test]
    fn the_box_of_a_checkbox_follows_the_text_and_keeps_its_padding() {
        let box_at = |scale: f32| {
            let mut flag = false;
            let mut cell = Rect::NOTHING;
            let painted = paint_at(scale, |ui| {
                cell = ui.checkbox(&mut flag, "").rect;
            });
            let box_ = painted
                .iter()
                .filter(|rect| cell.contains_rect(rect.rect) && rect.rect.size() != cell.size())
                .map(|rect| rect.rect)
                .max_by(|a, b| a.size().x.total_cmp(&b.size().x))
                .expect("the checkbox box is drawn");
            (box_, cell)
        };

        let (small, cell) = box_at(1.0);
        let (large, _) = box_at(1.5);
        assert!(
            (small.size().x - CHECKBOX_EM * ROOT_PT).abs() < 1.5,
            "the box is {CHECKBOX_EM} rem: {:?}",
            small.size()
        );
        assert!(
            (large.size().x - small.size().x * 1.5).abs() < 1.5,
            "and it grows with the text: {:?} against {:?} at 1.5 ×",
            large.size(),
            small.size()
        );
        let padding = (cell.size().x - small.size().x) / 2.0;
        assert!(
            padding > 3.0,
            "the cell is a control tall, so the box stands in {padding} px of padding: cell {:?}",
            cell.size()
        );
    }

    /// `padded` insets a screen by exactly [`PAGE_PAD`], and by enough to be seen: the second
    /// assertion is the one with teeth — the first is true when the padding is nothing.
    #[test]
    fn the_window_padding_insets_a_screen() {
        let mut placed = egui::Rect::NOTHING;
        run(|ui| {
            scoped(ui, ROOT_PT, |ui| {
                placed = padded(ui, |ui| ui.label("x").rect);
            });
        });
        assert!(
            (placed.left() - PAGE_PAD).abs() < 1.0 && (placed.top() - PAGE_PAD).abs() < 1.0,
            "the content starts at {:?}, the padding is {PAGE_PAD}",
            placed.min
        );
        assert!(
            placed.left() >= LEAST_PAD && placed.top() >= LEAST_PAD,
            "the padding has to be visible: {placed:?}"
        );
    }

    /// Three frames of a page's foot, with the painted rectangles handed back.
    ///
    /// Three and not one: egui lays a panel out from the height it had **last** frame, so the first frame
    /// measures a strip that is still settling — and it is `foot_panel` that asks for the frame which settles
    /// it, so a test that ran once would compare a control against a boundary that is about to move.
    fn foot_frames(foot: &mut f32) -> Vec<egui::epaint::RectShape> {
        let ctx = crate::ui::style::headless_context();
        let mut shapes = Vec::new();
        for _ in 0..3 {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::pos2(0.0, 0.0),
                        egui::vec2(400.0, 400.0),
                    )),
                    ..Default::default()
                },
                |ui| {
                    scoped(ui, ROOT_PT, |ui| {
                        padded(ui, |ui| {
                            foot_panel(ui, "test-foot", &mut *foot, |ui| {
                                let _ = button(ui, Variant::Secondary, "x");
                            });
                        });
                    });
                },
            );
            output.textures_delta.clear();
            shapes = output
                .shapes
                .iter()
                .filter_map(|clipped| match &clipped.shape {
                    egui::Shape::Rect(rect) => Some(rect.clone()),
                    _ => None,
                })
                .collect();
        }
        shapes
    }

    /// The foot's air is **even**, and even means: the panel ends at the page's own edge, so the room below
    /// its last line is already [`PAGE_PAD`] of page background — the panel leaves the same above its
    /// controls. Six pixels above a row of buttons and twenty-two below them is the strip a rider reads as
    /// "glued to the line where the content stops", which is what it was. Measured rather than eyeballed:
    /// the numbers looked balanced in the source and were not on the screen.
    #[test]
    fn the_foot_leaves_the_page_its_own_air_above_the_controls() {
        let mut foot = 0.0;
        let shapes = foot_frames(&mut foot);
        let plate = shapes
            .iter()
            .find(|rect| rect.fill == INK)
            .map(|rect| rect.rect)
            .expect("the control's plate is drawn");
        let window = 400.0;
        let strip_bottom = window - PAGE_PAD;
        let strip_top = strip_bottom - foot;
        // Two pixels of slack: the inset is a whole number of points, but a control's plate is rounded to
        // whole pixels by the layout, so the edge can sit one pixel off. What the test has teeth against is
        // the six px that used to be there, not the odd pixel.
        assert!(
            (plate.top() - strip_top - PAGE_PAD).abs() < 2.0,
            "the controls start {PAGE_PAD} below the strip's top: plate at {}, strip \
             {strip_top}..{strip_bottom} (foot {foot})",
            plate.top(),
        );
    }

    /// `scoped` keeps the style inside it: a button drawn *after* the scope is egui's own again. That
    /// is what lets the shape land one screen at a time, so it is worth a test rather than a hope about
    /// copy-on-write.
    #[test]
    fn the_style_does_not_escape_its_scope() {
        let rects = run(|ui| {
            scoped(ui, ROOT_PT, |ui| {
                button(ui, Variant::Primary, "Save");
            });
            let _ = ui.button("outside");
        });

        assert!(
            rects.iter().any(|rect| rect.fill == AMBER),
            "the scoped button is amber: {rects:?}"
        );
        assert!(
            rects.iter().any(|rect| rect.fill == Color32::from_gray(60)),
            "the button after the scope is still egui's own grey plate: {rects:?}"
        );
    }

    /// The whole point of the pass: a primary button is an amber plate with Bootstrap's radius and a
    /// hairline, drawn by an *ordinary* `ui.button`.
    #[test]
    fn a_primary_button_is_an_amber_plate_with_the_bootstrap_radius() {
        let rects = paint(|ui| {
            button(ui, Variant::Primary, "Save");
        });
        let plate = rects
            .iter()
            .find(|rect| rect.fill == AMBER)
            .unwrap_or_else(|| panic!("no amber button among {rects:?}"));

        assert_eq!(
            plate.corner_radius,
            CornerRadius::same(RADIUS),
            "the corner radius is Bootstrap's"
        );
        assert!(
            (plate.stroke.width - HAIRLINE).abs() < 0.01,
            "one hairline around it, not {}",
            plate.stroke.width
        );
        assert_eq!(
            plate.blur_width, 0.0,
            "a flat control: Bootstrap's buttons carry no shadow"
        );
    }

    /// The chosen chip is the app's amber with **dark writing** on it wherever it stands — the home screen
    /// applies no style, and egui's own blue selection would be what a rider saw there.
    #[test]
    fn a_chosen_chip_is_amber_with_dark_writing_without_the_style() {
        let ctx = crate::ui::style::headless_context();
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::pos2(0.0, 0.0),
                    egui::vec2(400.0, 200.0),
                )),
                ..Default::default()
            },
            |ui| {
                // No `scoped`: this is the home screen's case.
                choice(ui, true, crate::ui::icons::SESSION, "Virtual route", 1.0);
            },
        );
        output.textures_delta.clear();

        let mut plate = None;
        let mut writing = Vec::new();
        for clipped in &output.shapes {
            match &clipped.shape {
                egui::Shape::Rect(rect)
                    if rect.rect.height() > 20.0 && rect.rect.width() > 80.0 =>
                {
                    plate = Some((rect.rect, rect.fill));
                }
                // The colour a text is painted in: the galley carries a placeholder, and the widget's own
                // ink arrives as the shape's fallback.
                egui::Shape::Text(text) if !text.galley.text().trim().is_empty() => {
                    writing.push(text.override_text_color.unwrap_or(text.fallback_color));
                }
                _ => {}
            }
        }
        let (_, fill) = plate.expect("the chip's plate");
        assert_eq!(fill, AMBER, "the chosen chip is the app's amber");
        assert_eq!(writing.len(), 2, "the mark and the label");
        for colour in writing {
            assert_eq!(colour, INK, "and the writing on it is dark");
        }
    }

    /// A chip keeps [`CHIP_SIDE_PAD_PX`] of extra air on **both** sides of its words — a choice stands on a
    /// page of its own and reads as one, not as a button squeezed around its label.
    #[test]
    fn a_chip_keeps_air_on_both_sides_of_its_words() {
        let ctx = crate::ui::style::headless_context();
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::pos2(0.0, 0.0),
                    egui::vec2(400.0, 200.0),
                )),
                ..Default::default()
            },
            |ui| {
                // No `scoped`: a chip stands on the home screen, which applies no style — egui's own button
                // padding is what the chip adds its air to.
                choice(ui, true, crate::ui::icons::SESSION, "Virtual route", 1.0);
            },
        );
        output.textures_delta.clear();

        let mut texts: Vec<egui::Rect> = output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) if !text.galley.text().trim().is_empty() => {
                    Some(egui::Rect::from_min_size(text.pos, text.galley.size()))
                }
                _ => None,
            })
            .collect();
        texts.sort_by(|a, b| a.min.x.partial_cmp(&b.min.x).unwrap());
        assert_eq!(texts.len(), 2, "the mark and the label: {texts:?}");

        // The plate: the widest rectangle that holds both.
        let plate = output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Rect(rect)
                    if rect.rect.width() > 80.0
                        && rect.rect.height() > 20.0
                        && rect.rect.contains(texts[0].center())
                        && rect.rect.contains(texts[1].center()) =>
                {
                    Some(rect.rect)
                }
                _ => None,
            })
            .next()
            .expect("the chip's plate");

        let padding = egui::Spacing::default().button_padding.x;
        let left = texts[0].min.x - plate.min.x;
        let right = plate.max.x - texts[1].max.x;
        for (side, gap) in [("left", left), ("right", right)] {
            assert!(
                (gap - (padding + CHIP_SIDE_PAD_PX)).abs() < 1.0,
                "the {side} keeps {gap:.1} px, expected {} + {CHIP_SIDE_PAD_PX}",
                padding
            );
        }
        assert!(
            (left - right).abs() < 1.0,
            "both sides the same: {left:.1} / {right:.1}"
        );
    }

    /// A button with a mark keeps **5 px more air on its right** than on its left: the plate ends a little
    /// after the words instead of exactly at them, which is what a rider sees as "the label is cramped".
    #[test]
    fn a_button_with_a_mark_keeps_more_air_on_its_right() {
        let ctx = crate::ui::style::headless_context();
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::pos2(0.0, 0.0),
                    egui::vec2(400.0, 200.0),
                )),
                ..Default::default()
            },
            |ui| {
                scoped(ui, ROOT_PT, |ui| {
                    button_with_icon(
                        ui,
                        Variant::Secondary,
                        crate::ui::icons::ROUTE_FILE,
                        "Real route",
                        CONTROL_PT,
                    );
                });
            },
        );
        output.textures_delta.clear();

        // The plate, and the text standing in it — the mark and the label.
        let plate = output
            .shapes
            .iter()
            .find_map(|clipped| match &clipped.shape {
                egui::Shape::Rect(rect)
                    if rect.fill == INK
                        && rect.rect.width() > 60.0
                        && rect.rect.height() > 30.0 =>
                {
                    Some(rect.rect)
                }
                _ => None,
            })
            .expect("the button's plate");
        let mut texts: Vec<egui::Rect> = output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) if !text.galley.text().trim().is_empty() => {
                    Some(egui::Rect::from_min_size(text.pos, text.galley.size()))
                }
                _ => None,
            })
            .collect();
        texts.sort_by(|a, b| a.min.x.partial_cmp(&b.min.x).unwrap());
        assert_eq!(texts.len(), 2, "the mark and the label: {texts:?}");

        let left = texts[0].min.x - plate.min.x;
        let right = plate.max.x - texts[1].max.x;
        assert!(
            (right - left - ICON_RIGHT_PAD_PX).abs() < 1.0,
            "the right keeps {right:.1} px and the left {left:.1} — {ICON_RIGHT_PAD_PX} px more on the right"
        );
        // And it did not grow the *left* side or the gap between mark and label.
        assert!(
            left > 0.0 && left < right,
            "the air is on the right: {left:.1} / {right:.1}"
        );
    }

    /// The hover of a control is a **whisper**: a step lighter than the resting plate, not a highlight — and
    /// its edge is a step lighter too, not a ring.
    #[test]
    fn the_hover_is_a_step_lighter_than_the_resting_plate() {
        let mut style = egui::Style::default();
        apply(&mut style, ROOT_PT);
        let resting = style.visuals.widgets.inactive.weak_bg_fill;
        let hovered = style.visuals.widgets.hovered.weak_bg_fill;
        assert_ne!(resting, hovered, "a hover has to be visible at all");
        let lift = i32::from(hovered.r()) - i32::from(resting.r());
        assert!(
            (1..=12).contains(&lift),
            "the hover lifts the plate by {lift} of 255 — a whisper, not a highlight"
        );
        let edge = style.visuals.widgets.hovered.bg_stroke.color;
        let edge_lift = i32::from(edge.r()) - i32::from(resting.r());
        assert!(
            (1..=60).contains(&edge_lift),
            "and its edge by {edge_lift} — a step, not a ring"
        );
    }

    /// A filled button is **one surface**: its edge is drawn in its own fill colour, so no second tone is
    /// traced around it. The outlined button is the exception — an edge is all it has — and the row's own
    /// square is a small copy of the filled one, so it wears the same rule.
    #[test]
    fn a_filled_button_wears_its_own_colour_as_its_edge() {
        for variant in [Variant::Primary, Variant::Secondary] {
            let rects = paint(|ui| {
                button(ui, variant, "Real route");
            });
            let plate = rects
                .iter()
                .find(|rect| rect.fill == variant.tones().0)
                .unwrap_or_else(|| panic!("{variant:?}: no filled plate among {rects:?}"));
            assert_eq!(
                plate.stroke.color, plate.fill,
                "{variant:?}: the edge is the fill, not a second tone"
            );
        }

        // The row's square, drawn the same way.
        let rects = paint(|ui| {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(40.0, 40.0), egui::Sense::hover());
            control_plate(ui.painter(), rect, Plate::Resting);
        });
        let square = rects
            .iter()
            .find(|rect| rect.fill == INK)
            .unwrap_or_else(|| panic!("no square among {rects:?}"));
        assert_eq!(square.stroke.color, square.fill, "the square too");

        // And the outlined one still shows its edge, which is the whole of it.
        let rects = paint(|ui| {
            button(ui, Variant::Outline, "Back");
        });
        assert!(
            rects.iter().any(|rect| rect.fill == Color32::TRANSPARENT
                && rect.stroke.color != Color32::TRANSPARENT),
            "the way out is an edge and nothing else: {rects:?}"
        );
    }

    /// An outlined button is the same shape with nothing filled in — that is what makes it the one to
    /// leave a screen with, next to the filled one that acts.
    #[test]
    fn an_outlined_button_is_not_filled_and_keeps_its_edge() {
        let rects = paint(|ui| {
            button(ui, Variant::Outline, "Back");
        });
        let plate = rects
            .iter()
            .find(|rect| rect.corner_radius == CornerRadius::same(RADIUS))
            .unwrap_or_else(|| panic!("no button among {rects:?}"));
        assert_eq!(plate.fill, Color32::TRANSPARENT, "nothing filled in");
        assert!(
            plate.stroke.width >= HAIRLINE && plate.stroke.color != Color32::TRANSPARENT,
            "the edge is what shows it is a control: {:?}",
            plate.stroke
        );
    }

    /// The three states of a variant have to be three *different* colours: a hover nobody can see is
    /// the whole point of a hover.
    #[test]
    fn every_variant_has_three_distinct_states() {
        for variant in [Variant::Primary, Variant::Secondary, Variant::Outline] {
            let (base, hovered, active, _) = variant.tones();
            assert_ne!(base, hovered, "{variant:?}: base and hovered");
            assert_ne!(hovered, active, "{variant:?}: hovered and pressed");
            assert_ne!(base, active, "{variant:?}: base and pressed");
            // And on these dark surfaces the hover goes *lighter*, unlike Bootstrap's own derivation:
            // a darker dark is invisible.
            let value = |c: Color32| u32::from(c.r()) + u32::from(c.g()) + u32::from(c.b());
            assert!(
                value(hovered) > value(base) || base == Color32::TRANSPARENT,
                "{variant:?}: the hover has to be lighter than the base"
            );
        }
    }

    /// The one colour pair that has to work: dark navy on amber — and it has to clear WCAG AA, because
    /// the amber is the button the rider is meant to hit.
    #[test]
    fn the_amber_carries_dark_text_with_room_to_spare() {
        let ratio = contrast_ratio(AMBER, INK);
        assert!(
            ratio >= 4.5,
            "navy on amber is only {ratio:.2}:1; AA wants 4.5:1"
        );
    }

    /// `apply` is what puts the shape on; the values are asserted so a drift in them is a failing test
    /// rather than a look nobody can describe.
    #[test]
    fn apply_puts_bootstraps_shape_on_the_style() {
        let mut style = Style::default();
        style
            .text_styles
            .insert(TextStyle::Body, egui::FontId::proportional(20.0));
        apply(&mut style, 20.0);

        assert_eq!(
            style.visuals.widgets.inactive.corner_radius,
            CornerRadius::same(RADIUS)
        );
        assert_eq!(
            style.visuals.widgets.hovered.corner_radius,
            CornerRadius::same(RADIUS)
        );
        for state in [
            &style.visuals.widgets.noninteractive,
            &style.visuals.widgets.inactive,
            &style.visuals.widgets.hovered,
            &style.visuals.widgets.active,
        ] {
            assert_eq!(state.expansion, 0.0, "Bootstrap's controls do not grow");
        }
        assert!(
            (style.spacing.button_padding - CONTROL_PADDING_EM * 20.0).length() < 0.01,
            "the padding follows the body font size: {:?}",
            style.spacing.button_padding
        );
        assert!(
            (style.spacing.interact_size.y - CONTROL_HEIGHT_EM * 20.0).abs() < 0.01,
            "and so does the height: {}",
            style.spacing.interact_size.y
        );
        assert!((style.animation_time - TRANSITION_S).abs() < 1e-6);
        // A text field is its own surface: darker than the plate it sits on, not the same.
        assert_eq!(style.visuals.extreme_bg_color, FIELD_BG);
        assert_ne!(
            FIELD_BG, INK,
            "a field is its own surface, not the plate beside it"
        );
    }

    /// A **choice** is the settings page's switch, not a second kind of box: the same widget with a mark in
    /// front of its name. Its **size** is its own, though — it keeps the measure of a control and follows
    /// the scale it is handed, rather than reading the style's button tier (which on a page that applies no
    /// style is 13 pt and follows nothing: that is how the row came out at 18 pt where a chip was 35).
    #[test]
    fn a_choice_keeps_the_measure_of_a_control_and_follows_the_scale() {
        let boxed_at = |scale: f32| {
            let mut boxed = egui::Rect::NOTHING;
            run(|ui| {
                boxed = choice(
                    ui,
                    false,
                    crate::ui::icons::surface(SurfaceKind::Street),
                    "street",
                    scale,
                )
                .rect;
            });
            boxed
        };
        let small = boxed_at(1.0);
        let large = boxed_at(1.6);

        // The two heights a choice is built from: the writing at `CHIP_PT`, the box around it at
        // `CHOICE_MEASURE_PT` + the frame's padding. At scale 1 that is taller than a bare switch (23 pt
        // against 18) — a choice is a chip's box, not a settings toggle's.
        assert!(
            small.height() > 18.0,
            "a choice has to be a control with air around its writing, not a bare button: {small:?}"
        );
        assert!(
            large.height() >= small.height() * 1.4,
            "and it follows `text_scale`: {} at 1.0 against {} at 1.6",
            small.height(),
            large.height()
        );
        assert!(
            large.width() >= small.width() * 1.4,
            "the box grows with its writing: {} against {}",
            small.width(),
            large.width()
        );
    }

    /// The interior plate of a **chosen** choice is the amber, and an unchosen one the navy of a control —
    /// the same two tones a switch wears, because it is the same button.
    #[test]
    fn a_chosen_choice_wears_the_amber_and_an_unchosen_one_the_navy() {
        let plate_of = |selected: bool| {
            let mut fill = Color32::TRANSPARENT;
            let mut boxed = egui::Rect::NOTHING;
            let mut output = crate::ui::style::headless_context().run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::pos2(0.0, 0.0),
                        egui::vec2(400.0, 200.0),
                    )),
                    ..Default::default()
                },
                |ui| {
                    scoped(ui, ROOT_PT, |ui| {
                        boxed = choice(
                            ui,
                            selected,
                            crate::ui::icons::surface(SurfaceKind::Street),
                            "street",
                            1.0,
                        )
                        .rect;
                    });
                },
            );
            output.textures_delta.clear();
            for clipped in &output.shapes {
                if let egui::Shape::Rect(rect) = &clipped.shape
                    && rect.rect.intersect(boxed).area() > 0.5 * boxed.area()
                {
                    fill = rect.fill;
                }
            }
            fill
        };

        assert_eq!(
            plate_of(true),
            AMBER,
            "a chosen choice is the amber plate a chosen switch wears"
        );
        assert_eq!(
            plate_of(false),
            INK,
            "and an unchosen one the navy of a control — not bare text on the page"
        );
    }

    /// The mark and the name are **two atoms with a light padding between them**: the gap is
    /// [`ICON_GAP_OF_TEXT`] of the label's size, which is more than egui's own `icon_spacing` (the gap of a
    /// checkbox's box and its label).
    #[test]
    fn the_mark_stands_a_light_padding_off_its_name() {
        let mut mark_rect = egui::Rect::NOTHING;
        let mut label_rect = egui::Rect::NOTHING;
        let mut size = 0.0;
        let mut output = crate::ui::style::headless_context().run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::pos2(0.0, 0.0),
                    egui::vec2(400.0, 200.0),
                )),
                ..Default::default()
            },
            |ui| {
                scoped(ui, ROOT_PT, |ui| {
                    size = button_text_pt(ui);
                    let _ = choice(
                        ui,
                        false,
                        crate::ui::icons::surface(SurfaceKind::Street),
                        "street",
                        1.0,
                    );
                });
            },
        );
        output.textures_delta.clear();
        for clipped in &output.shapes {
            if let egui::Shape::Text(text) = &clipped.shape {
                let boxed = egui::Rect::from_min_size(text.pos, text.galley.size());
                if text.galley.text() == crate::ui::icons::surface(SurfaceKind::Street).codepoint {
                    mark_rect = boxed;
                } else if text.galley.text() == "street" {
                    label_rect = boxed;
                }
            }
        }

        assert!(
            mark_rect.is_positive() && label_rect.is_positive(),
            "both halves have to be drawn: mark {mark_rect:?}, label {label_rect:?}"
        );
        let gap = label_rect.left() - mark_rect.right();
        assert!(
            (gap - ICON_GAP_OF_TEXT * size).abs() < 1.0,
            "the air between mark and name is {gap} pt where {} of the {size} pt writing was asked for",
            ICON_GAP_OF_TEXT * size
        );
        assert!(
            gap > egui::Spacing::default().icon_spacing,
            "and it is more than egui's own icon spacing ({}): a mark is not half a word",
            egui::Spacing::default().icon_spacing
        );
        assert!(
            (mark_rect.height() - label_rect.height()).abs() < 2.0,
            "the mark is read at the size of the name beside it: {} against {} pt",
            mark_rect.height(),
            label_rect.height()
        );
    }

    /// A row of choices keeps **more air** between two of them than egui gives controls that belong
    /// together — both rows come from [`choice_row`], so the number has one home.
    #[test]
    fn a_row_of_choices_keeps_more_air_than_egui_gives_controls() {
        let mut boxes = Vec::new();
        run(|ui| {
            scoped(ui, ROOT_PT, |ui| {
                choice_row(ui, 1.0, |ui| {
                    for kind in SurfaceKind::ALL {
                        boxes.push(
                            choice(
                                ui,
                                false,
                                crate::ui::icons::surface(kind),
                                kind.as_str(),
                                1.0,
                            )
                            .rect,
                        );
                    }
                });
            });
        });

        assert_eq!(boxes.len(), 3, "one box per choice: {boxes:?}");
        let gap = boxes[1].left() - boxes[0].right();
        assert!(
            gap > egui::Spacing::default().item_spacing.x,
            "the gap between two choices is {gap} pt, and more than egui's own item spacing ({})",
            egui::Spacing::default().item_spacing.x
        );
    }

    /// WCAG relative luminance and the contrast ratio between two colours.
    fn contrast_ratio(a: Color32, b: Color32) -> f32 {
        fn luminance(color: Color32) -> f32 {
            let channel = |c: u8| {
                let c = f32::from(c) / 255.0;
                if c <= 0.03928 {
                    c / 12.92
                } else {
                    ((c + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * channel(color.r()) + 0.7152 * channel(color.g()) + 0.0722 * channel(color.b())
        }
        let (a, b) = (luminance(a), luminance(b));
        let (lighter, darker) = if a > b { (a, b) } else { (b, a) };
        (lighter + 0.05) / (darker + 0.05)
    }
}
