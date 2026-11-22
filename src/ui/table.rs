//! One table for the lists of this app: the ride archive and the two route pickers.
//!
//! egui has no table, so a table is drawn by hand — and drawn **once**, here, rather than three times with
//! three ideas of a row: the columns are declared in one `const`, each column is as wide as the widest value
//! in it (measured, not guessed from a character count), the numbers are right-aligned so a column can be
//! read down its length, the one column that may be cut ends in an ellipsis, the heading row sits outside
//! the scroll area, and a row is **one** clickable thing with the plate every other list in the app draws —
//! under the pointer, and under the picked row.
//!
//! What a *list* decides is its columns and what each row carries; what the *table* decides is the geometry,
//! the plate and the hit test. The ride list is the reference this was taken from ("diese ist die gute
//! Referenz"), and it is still drawn by this code.

use egui::{Color32, FontId, Rect, Ui};

use crate::ui::profile::PREVIEW;

/// One column: its heading, whether its values are read **right-aligned**, whether it is the one that takes
/// what the other columns leave (and is cut when the window is narrow), and whether it holds a **control of
/// the row** rather than a value.
#[derive(Debug, Clone, Copy)]
pub struct Column {
    pub heading: &'static str,
    /// `true` for numbers: they are compared down the column, so each ends on its right edge.
    pub right: bool,
    /// The column that takes the remaining width and gives way first — a name, not a number.
    pub flexible: bool,
    /// `true` for a column that is a **control** ([`RowControls`]): its width is the control's own (or its
    /// heading's, whichever is wider) and the cell is drawn by the list rather than from a value.
    pub action: bool,
}

/// A column of words: when, where, what it is.
pub const fn text(heading: &'static str) -> Column {
    Column {
        heading,
        right: false,
        flexible: false,
        action: false,
    }
}

/// A column of numbers, right-aligned so that a column can be read down its lengths.
pub const fn number(heading: &'static str) -> Column {
    Column {
        heading,
        right: true,
        flexible: false,
        action: false,
    }
}

/// The column that takes what the other columns leave — the one that is cut when it does not fit. One per
/// table: a second flexible column would be a second owner for the same leftover width.
pub const fn name(heading: &'static str) -> Column {
    Column {
        heading,
        right: false,
        flexible: true,
        action: false,
    }
}

/// A column that holds one of the row's **own controls** ([`RowControls`]) — the heading says what that
/// control does, and both heading and control stand **centred** in it, because it is one square with one
/// symbol rather than a value read down a column.
pub const fn action(heading: &'static str) -> Column {
    Column {
        heading,
        right: false,
        flexible: false,
        action: true,
    }
}

/// What one table's rows are: the cells in column order, the picture of the route, and the colours a table
/// can put on a row.
///
/// A trait and not a `Vec` built per frame: the ride list formats its cells **once**, when the archive is
/// read, and a table that demanded owned rows would make it clone nine strings per ride per frame.
pub trait Rows {
    fn len(&self) -> usize;

    fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The cells of one row, in the order of the table's columns.
    fn cells(&self, row: usize) -> &[String];

    /// What this row is **pictured** by — the shape of a route, or the load a workout prescribes.
    ///
    /// Two answers and not one series of numbers, because the two things a list can hold are not the same
    /// picture: a route is a gradient over a distance, a workout is a load over time. The table asks and
    /// draws whatever it is handed; which one it is, is the list's business.
    fn thumb(&self, row: usize) -> Thumb<'_>;

    /// The cells that carry a colour of their own, with their colours: a ride's standing against the best of
    /// its route, and the one thing that says *what kind of ride* a row was.
    ///
    /// A list and not a single cell, because a row can honestly have two: a **workout** ride is marked by its
    /// name, and its standing is still a standing.
    fn coloured_cells(&self, _row: usize) -> Vec<(usize, Color32)> {
        Vec::new()
    }

    /// A colour for the whole row (a file that cannot be read), where it has one.
    fn row_colour(&self, _row: usize) -> Option<Color32> {
        None
    }

    /// What to say about a row when the pointer rests on it — the note a table has no column for.
    fn hint(&self, _row: usize) -> Option<&str> {
        None
    }
}

/// What the pointer did to the table this frame.
#[derive(Debug, Default)]
pub struct Outcome {
    /// The row a click landed on.
    pub clicked: Option<usize>,
    /// The row a double click landed on — what `enter` means.
    pub double_clicked: Option<usize>,
    /// The control a click landed on, as `(row, which of its controls)` — not the row.
    ///
    /// A click on a control is not a click on the row, and the two must not both be reported: a row that is
    /// also picked opens what the row is for, and the button that was pressed would have done something
    /// else entirely.
    pub control: Option<(usize, usize)>,
}

/// What a row of a table is pictured by — the two drawings a list of this app can ask for.
///
/// It lives here, in the table's own vocabulary, so that the table does not have to know what a route or a
/// workout is: it draws the shape it is handed, and the list that holds the rows decides which one that is.
pub enum Thumb<'a> {
    /// A route's gradients, one per column of the picture — empty where there is no shape to draw.
    Grades(&'a [f64]),
    /// A workout's own prescription, straight from the file ([`crate::ui::workout::thumb`]).
    Workout(&'a crate::erg::ErgWorkout),
}

impl Thumb<'_> {
    /// Whether there is anything to draw at all. A row without a picture still gets its column reserved, so
    /// that a list's rows and its heading row stand at the same widths.
    pub fn is_empty(&self) -> bool {
        match self {
            Thumb::Grades(grades) => grades.is_empty(),
            Thumb::Workout(workout) => workout.duration_s() <= 0.0,
        }
    }

    /// The picture itself, at the plate it is given.
    ///
    /// Public because the table is not the only place a row's own picture stands: the home screen draws the
    /// same picture in front of the name of what it has picked, and it asks this rather than drawing a second
    /// version of either shape (a route's gradients, a workout's prescription).
    pub fn draw(&self, painter: &egui::Painter, plate: egui::Rect, steep_max_pct: f64) {
        match self {
            Thumb::Grades(grades) => {
                crate::ui::profile::preview(painter, plate, grades, steep_max_pct);
            }
            Thumb::Workout(workout) => crate::ui::workout::thumb(painter, plate, workout),
        }
    }
}

/// The controls a list puts at the **right end of its rows** — the things a row is for that a page-level
/// button cannot name: uploading *this* ride, deleting *this* ride.
///
/// **One per [`Column::action`] column**, in the same order, so a list declares its actions once in its
/// columns and once here and the table has the two halves it needs: the headings come from the columns, the
/// squares from this.
///
/// The table owns the geometry, so it also owns where a control sits: it asks how wide one is
/// ([`RowControls::width`]) before it measures the columns, hands the same cell to [`RowControls::paint`]
/// for every row, and does the hit test ([`Outcome::control`]). The list draws; the table measures, places
/// and hears.
///
/// Drawing rather than an egui widget on purpose: the row is already one allocated rect with a click sense,
/// and a widget placed inside it would advance the layout a second time — the rows would grow taller than
/// the row height the table reserved for them.
pub trait RowControls {
    /// How many controls every row carries.
    fn count(&self) -> usize;

    /// How much room one needs — the side of its square, measured with the `ui`, because a width is the
    /// width of what is drawn.
    fn width(&self, ui: &Ui, scale: f32, control: usize) -> f32;

    /// Whether this one is a **button** in this row.
    ///
    /// A control that only states something — a ride Strava already has — is drawn and is not pressable: no
    /// hover, no tooltip that offers an action, and nothing to click.
    fn enabled(&self, row: usize, control: usize) -> bool;

    /// What the pointer resting on it is told, in one line: **what happens**, not which key does it.
    fn tip(&self, row: usize, control: usize) -> Option<String>;

    /// Draw it, centred in the cell it was given. `hovered` is the pointer resting on a control that can be
    /// pressed.
    fn paint(
        &self,
        painter: &egui::Painter,
        rect: Rect,
        row: usize,
        control: usize,
        hovered: bool,
        scale: f32,
    );
}

/// A list whose rows carry no controls of their own.
pub struct NoControls;

impl RowControls for NoControls {
    fn count(&self) -> usize {
        0
    }

    fn width(&self, _ui: &Ui, _scale: f32, _control: usize) -> f32 {
        0.0
    }

    fn enabled(&self, _row: usize, _control: usize) -> bool {
        false
    }

    fn tip(&self, _row: usize, _control: usize) -> Option<String> {
        None
    }

    fn paint(
        &self,
        _painter: &egui::Painter,
        _rect: Rect,
        _row: usize,
        _control: usize,
        _hovered: bool,
        _scale: f32,
    ) {
    }
}

/// The side of a row's square control, as a share of the row's own text size — one square, one symbol, the
/// same size in every list (the ride archive and the route picker both draw theirs with it).
pub const CONTROL_SIDE_OF_TEXT: f32 = 1.75;

/// The air above and below a row's content, inside its left and right edges, and between two columns.
///
/// The horizontal padding is twice what the ride list started with ("mehr horizontales padding in die felder
/// (doppelt)"): a value that touches the plate's edge reads as clipped, and two numbers in neighbouring
/// columns need air between them before they can be told apart.
const ROW_PAD_Y: f32 = 3.0;
pub const ROW_PAD_X: f32 = 10.0;
pub const SCROLLBAR_ROOM: f32 = 12.0;
const COLUMN_GAP: f32 = 20.0;
/// The air between the picture and the name — narrower than a column gap, because the picture belongs to the
/// name it stands in front of.
const PICTURE_GAP: f32 = 14.0;
const ROW_SPACE: f32 = 5.0;
/// How much of the flexible column has to be left before the picture is worth keeping — in characters of the
/// row's own text, because that is what is being traded away.
const MIN_NAME_CHARS: f32 = 10.0;

/// The widths of a table's fixed columns, measured from its rows once and kept.
///
/// A list that re-reads its rows clears this; a list that is redrawn every frame does not measure again.
#[derive(Debug, Default)]
pub struct Widths(Vec<f32>);

impl Widths {
    /// Forget the measurement — the rows changed.
    pub fn clear(&mut self) {
        self.0.clear();
    }
}

/// Draw a table: the heading row, then the rows in a scroll area, and report what the pointer did.
///
/// `selected` is the row the picked plate marks — `None` where nothing is picked (inside a ride, where the
/// list is read and not picked). `widths` is the caller's measurement cache, `controls` the row's own
/// controls ([`RowControls`]), one per [`Column::action`] column.
///
/// `max_width` is how wide the table may get: a list of nine columns wants the whole drawing area (the ride
/// list passes `f32::INFINITY`), while one of three columns does not — stretched across a wide window its
/// numbers would sit a hand's width away from the names they belong to.
#[allow(clippy::too_many_arguments)]
pub fn show(
    ui: &mut Ui,
    columns: &[Column],
    rows: &impl Rows,
    selected: Option<usize>,
    font: &FontId,
    text_colour: Color32,
    head_colour: Color32,
    steep_max_pct: f64,
    max_width: f32,
    widths: &mut Widths,
    controls: &impl RowControls,
) -> Outcome {
    let mut outcome = Outcome::default();
    // The row: as tall as the picture or the text, whichever is taller, with air around it.
    let text_height = ui
        .painter()
        .layout_no_wrap("0".to_owned(), font.clone(), Color32::PLACEHOLDER)
        .size()
        .y;
    let row_height = PREVIEW.y.max(text_height) + 2.0 * ROW_PAD_Y;

    // The row's own controls: which columns they stand in, and how wide each of them comes out. Both are
    // worked out **before** the columns are measured, because a control's column is as wide as the control
    // — or as its heading, whichever is wider.
    let scale = font.size / crate::ui::style::ROW_PT;
    let action_columns: Vec<usize> = columns
        .iter()
        .enumerate()
        .filter(|(_, column)| column.action)
        .map(|(index, _)| index)
        .collect();
    let control_sides: Vec<f32> = (0..action_columns.len())
        .map(|control| controls.width(ui, scale, control))
        .collect();

    // The columns: what the numbers need, measured once per set of rows, and what is left for the flexible
    // one. The scroll bar floats over the content in egui, so the room it needs is held back here rather
    // than taken off the rows — the heading row and the rows have to add up to the same thing.
    if widths.0.len() != columns.len() {
        widths.0 = column_widths(ui, columns, rows, font, &control_sides);
    }
    let table = (ui.available_width() - SCROLLBAR_ROOM).min(max_width);
    // The strip the cells may use: the plate's width minus the air it keeps inside its own edges.
    let cells_width = table - 2.0 * ROW_PAD_X;
    let fixed: f32 = widths.0.iter().sum();
    let character = ui
        .painter()
        .layout_no_wrap("0123456789".to_owned(), font.clone(), Color32::PLACEHOLDER)
        .size()
        .x
        / 10.0;
    let picture_width = PREVIEW.x + PICTURE_GAP;
    let draw_picture = cells_width - fixed - picture_width >= MIN_NAME_CHARS * character;
    let mut column_widths = widths.0.clone();
    if let Some(index) = columns.iter().position(|column| column.flexible) {
        column_widths[index] =
            (cells_width - fixed - if draw_picture { picture_width } else { 0.0 }).max(0.0);
    }

    // The heading row, once per frame and **outside** the scroll area: inside it, it scrolls away.
    let (head_rect, _) =
        ui.allocate_exact_size(egui::vec2(table, row_height), egui::Sense::hover());
    draw_line(
        ui.painter(),
        head_rect,
        columns,
        None,
        Thumb::Grades(&[]),
        &column_widths,
        draw_picture,
        font,
        head_colour,
        Vec::new(),
        head_colour,
        steep_max_pct,
    );

    let clip = ui.clip_rect();
    let pointer = ui.ctx().pointer_interact_pos();
    // One tier below a row's own size, as every tooltip in the app reads.
    let tip_size = font.size * (crate::ui::style::TIP_PT / crate::ui::style::ROW_PT);

    // The rows. The width fills the drawing area (a table has to) and the height shrinks to what there is, so
    // a long list scrolls and a short one leaves the rest of the page to what is left to say.
    egui::ScrollArea::vertical()
        .auto_shrink([false, true])
        .show_rows(ui, row_height, rows.len(), |ui, range| {
            ui.spacing_mut().item_spacing.y = ROW_SPACE;
            // The picked row is the app's **amber with dark writing on it**, and the table says so itself: a
            // page that applies no style (a picker) would otherwise show egui's own blue selection, and the
            // same row would be amber on one screen and blue on the next.
            let selection = &mut ui.visuals_mut().selection;
            selection.bg_fill = crate::ui::style::AMBER;
            selection.stroke = egui::Stroke::new(1.0, crate::ui::style::INK);
            for index in range {
                let (rect, response) =
                    ui.allocate_exact_size(egui::vec2(table, row_height), egui::Sense::click());
                let picked = selected == Some(index);
                let visuals = ui.style().interact_selectable(&response, picked);
                let painter = ui.painter();
                if response.hovered() || picked {
                    // One surface, like every filled control in the app: the plate's edge is drawn in its own
                    // fill colour, so a hovered or picked row is a plate and not a plate with a line around it.
                    painter.rect(
                        rect,
                        visuals.corner_radius,
                        visuals.weak_bg_fill,
                        egui::Stroke::new(visuals.bg_stroke.width, visuals.weak_bg_fill),
                        egui::StrokeKind::Inside,
                    );
                }
                let cells = draw_line(
                    painter,
                    rect,
                    columns,
                    Some(rows.cells(index)),
                    rows.thumb(index),
                    &column_widths,
                    draw_picture,
                    font,
                    // A picked row's writing is the dark ink of the amber plate; a row that has a colour of
                    // its own (a file that cannot be read) keeps it, because that colour is the message.
                    rows.row_colour(index).unwrap_or(if picked {
                        visuals.fg_stroke.color
                    } else {
                        text_colour
                    }),
                    rows.coloured_cells(index),
                    text_colour,
                    steep_max_pct,
                );
                // Where this row's controls ended up, for the fallback below: a click the *row* heard is
                // turned into a click on a control when the pointer stood on one.
                let mut here: Vec<(usize, egui::Rect)> = Vec::with_capacity(action_columns.len());
                // The row's own controls, in the cells their columns reserved — clipped to what can be
                // seen, because the last row of a long list is regularly cut off by the scrolling area and
                // a control drawn for the whole of that row would paint past the window's edge.
                for (control, column) in action_columns.iter().enumerate() {
                    let cell = cells[*column].intersect(clip);
                    let side = control_sides
                        .get(control)
                        .copied()
                        .unwrap_or(0.0)
                        .min(cell.width())
                        .min(cell.height());
                    if cell.is_negative() || side <= 0.0 {
                        continue;
                    }
                    let at = egui::Rect::from_center_size(cell.center(), egui::vec2(side, side));
                    let may_press = controls.enabled(index, control);
                    let held = ui.interact(
                        at,
                        ui.id().with(("row-control", index, control)),
                        if may_press {
                            egui::Sense::click()
                        } else {
                            egui::Sense::hover()
                        },
                    );
                    controls.paint(
                        ui.painter(),
                        at,
                        index,
                        control,
                        may_press && held.hovered(),
                        scale,
                    );
                    if held.clicked() {
                        outcome.control = Some((index, control));
                    }
                    here.push((control, at));
                    // Last, because it takes the response with it.
                    if let Some(tip) = controls.tip(index, control) {
                        crate::ui::style::tip(held, tip, tip_size);
                    }
                }
                if response.clicked() {
                    // A click the *row* heard while the pointer stood on one of its controls belongs to the
                    // control: egui hands a click to one widget, and which of the two gets it must not
                    // depend on the order two rects were allocated in.
                    match here
                        .iter()
                        .rev()
                        .find(|(_, rect)| pointer.is_some_and(|pos| rect.contains(pos)))
                    {
                        Some((control, _)) => outcome.control = Some((index, *control)),
                        None => outcome.clicked = Some(index),
                    }
                }
                if response.double_clicked() {
                    outcome.double_clicked = Some(index);
                }
                if let Some(hint) = rows.hint(index) {
                    // A row's reason for being unreadable, in the app's own tooltip shape — and in the
                    // **tooltip tier** ([`crate::ui::style::TIP_PT`]), not the row's own size: every tooltip
                    // in the app reads at that one size. The table has no scale of its own, and it does not
                    // need one: the rows are drawn at the font it was handed, which *is* [`crate::ui::style::ROW_PT`]
                    // × the rider's scale, so the tooltip's tier is that much of it.
                    crate::ui::style::tip(response, hint, tip_size);
                }
            }
        });
    outcome
}

/// How wide each column has to be: the widest thing in it — its heading or any row's value — plus the air
/// that separates it from the next one. An action column is as wide as its control, or as its heading where
/// that is wider, because one square with one symbol must not be cut off by the word above it.
///
/// Measured rather than guessed from a character count, because "2026-10-25 14:03" is sixteen narrow
/// characters and "1:23:45" is seven wide ones, and a table whose columns line up is the whole point of it.
/// egui keeps the laid-out text of a string around, so measuring the same value twice is a lookup.
fn column_widths(
    ui: &Ui,
    columns: &[Column],
    rows: &impl Rows,
    font: &FontId,
    control_sides: &[f32],
) -> Vec<f32> {
    let width_of = |text: &str| {
        ui.painter()
            .layout_no_wrap(text.to_owned(), font.clone(), Color32::PLACEHOLDER)
            .size()
            .x
    };
    let mut control = 0;
    columns
        .iter()
        .enumerate()
        .map(|(index, column)| {
            if column.flexible {
                return 0.0;
            }
            if column.action {
                let side = control_sides.get(control).copied().unwrap_or(0.0);
                control += 1;
                return width_of(column.heading).max(side) + COLUMN_GAP;
            }
            let widest = (0..rows.len())
                .map(|row| width_of(&rows.cells(row)[index]))
                .fold(width_of(column.heading), f32::max);
            widest + COLUMN_GAP
        })
        .collect()
}

/// One line of the table: the picture in its column, then the cells, each in its own column and each aligned
/// the way its column says. `cells` is `None` for the heading row, which prints the columns' own headings.
///
/// Returns where every column ended up, in the order of `columns` — the row's own controls stand in the
/// action columns, and the table is the thing that knows where those are.
#[allow(clippy::too_many_arguments)]
fn draw_line(
    painter: &egui::Painter,
    rect: Rect,
    columns: &[Column],
    cells: Option<&[String]>,
    thumb: Thumb<'_>,
    widths: &[f32],
    draw_picture: bool,
    font: &FontId,
    colour: Color32,
    coloured_cells: Vec<(usize, Color32)>,
    head_colour: Color32,
    steep_max_pct: f64,
) -> Vec<Rect> {
    let mut placed = Vec::with_capacity(columns.len());
    let mut x = rect.left() + ROW_PAD_X;
    if draw_picture {
        // The column is reserved whether or not this row has a picture, so that the heading row and the rows
        // are laid out to the same widths — a table whose heading sits 73 px to the left of its values is
        // worse than no heading at all.
        if !thumb.is_empty() {
            let plate =
                Rect::from_min_size(egui::pos2(x, rect.center().y - PREVIEW.y / 2.0), PREVIEW);
            thumb.draw(painter, plate, steep_max_pct);
        }
        x += PREVIEW.x + PICTURE_GAP;
    }
    for (index, column) in columns.iter().enumerate() {
        let width = widths[index];
        let cell = Rect::from_min_size(egui::pos2(x, rect.top()), egui::vec2(width, rect.height()));
        placed.push(cell);
        // An action column holds no value: it is a square the list draws into, and the heading row only
        // says what that square does — **centred** over it, because a word left-aligned above a centred
        // square reads as belonging to the column before it.
        if column.action {
            if cells.is_none() {
                let galley =
                    painter.layout_no_wrap(column.heading.to_string(), font.clone(), head_colour);
                let size = galley.size();
                painter.galley(
                    egui::pos2(x + (width - size.x) / 2.0, rect.center().y - size.y / 2.0),
                    galley,
                    head_colour,
                );
            }
            x += width;
            continue;
        }
        let (text, colour) = match cells {
            None => (column.heading.to_string(), head_colour),
            Some(cells) => {
                let colour = coloured_cells
                    .iter()
                    .find(|(cell, _)| *cell == index)
                    .map(|(_, colour)| *colour)
                    .unwrap_or(colour);
                (cells[index].clone(), colour)
            }
        };
        let galley = if column.flexible {
            // The one cell that may be cut: a name longer than its column ends in an ellipsis instead of
            // pushing the numbers out of the window. `truncate_at_width` and not `LayoutJob::simple(…, width)`:
            // the simple form *wraps* onto a second line (measured: a 46-character name at 120 px width came
            // back as four rows), which would make that one row taller than its neighbours instead of cutting
            // the name.
            painter.layout_job(egui::text::LayoutJob {
                wrap: egui::text::TextWrapping::truncate_at_width(width),
                ..egui::text::LayoutJob::simple(text, font.clone(), colour, width)
            })
        } else {
            painter.layout_no_wrap(text, font.clone(), colour)
        };
        let y = rect.center().y - galley.size().y / 2.0;
        let pos = if column.right {
            egui::pos2(x + width - galley.size().x, y)
        } else {
            egui::pos2(x, y)
        };
        painter.galley(pos, galley, colour);
        x += width;
    }
    placed
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two rows of one column each — enough for a table, and nothing to read.
    struct TwoRows(Vec<Vec<String>>);

    impl Rows for TwoRows {
        fn len(&self) -> usize {
            self.0.len()
        }

        fn cells(&self, row: usize) -> &[String] {
            &self.0[row]
        }

        fn thumb(&self, _row: usize) -> Thumb<'_> {
            Thumb::Grades(&[])
        }
    }

    /// A picked (or hovered) row is **one surface**: the plate's edge is drawn in its own fill colour, so no
    /// second tone is traced around the row — the same rule every filled control of the app follows.
    #[test]
    fn a_picked_row_is_one_surface() {
        let rows = TwoRows(vec![
            vec!["Flat 20 km".to_string()],
            vec!["Rolling 40 km".to_string()],
        ]);
        let columns = [name("route")];
        let mut widths = Widths::default();
        let ctx = crate::ui::style::headless_context();
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::pos2(0.0, 0.0),
                    egui::vec2(600.0, 400.0),
                )),
                ..Default::default()
            },
            |ui| {
                crate::ui::style::scoped(ui, crate::ui::style::ROOT_PT, |ui| {
                    show(
                        ui,
                        &columns,
                        &rows,
                        Some(0),
                        &FontId::proportional(crate::ui::style::ROW_PT),
                        Color32::WHITE,
                        Color32::GRAY,
                        10.0,
                        f32::INFINITY,
                        &mut widths,
                        &NoControls,
                    );
                });
            },
        );
        output.textures_delta.clear();

        // The picked row's plate: wide, one row tall, and carrying the hairline the style gives a control.
        let plates: Vec<&egui::epaint::RectShape> = output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Rect(plate)
                    if plate.rect.width() > 200.0
                        && (15.0..60.0).contains(&plate.rect.height())
                        && plate.stroke.width > 0.0 =>
                {
                    Some(plate)
                }
                _ => None,
            })
            .collect();
        assert!(!plates.is_empty(), "the picked row is plated");
        for plate in plates {
            assert_eq!(
                plate.stroke.color, plate.fill,
                "the row's edge is its own fill, not a second tone"
            );
            assert_eq!(
                plate.fill,
                crate::ui::style::AMBER,
                "the picked row is the app's amber, on every page"
            );
        }

        // And its writing is the dark ink of that plate, not the page's light text.
        let writing: Vec<egui::Color32> = output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) if text.galley.text().contains("Flat 20 km") => {
                    Some(text.override_text_color.unwrap_or(text.fallback_color))
                }
                _ => None,
            })
            .collect();
        assert_eq!(writing.len(), 1, "the picked row's name: {writing:?}");
        assert_eq!(
            writing[0],
            crate::ui::style::INK,
            "dark writing on the amber plate"
        );
    }
}
