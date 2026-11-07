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

/// One column: its heading, whether its values are read **right-aligned**, and whether it is the one that
/// takes what the other columns leave (and is cut when the window is narrow).
#[derive(Debug, Clone, Copy)]
pub struct Column {
    pub heading: &'static str,
    /// `true` for numbers: they are compared down the column, so each ends on its right edge.
    pub right: bool,
    /// The column that takes the remaining width and gives way first — a name, not a number.
    pub flexible: bool,
}

/// A column of words: when, where, what it is.
pub const fn text(heading: &'static str) -> Column {
    Column {
        heading,
        right: false,
        flexible: false,
    }
}

/// A column of numbers, right-aligned so that a column can be read down its lengths.
pub const fn number(heading: &'static str) -> Column {
    Column {
        heading,
        right: true,
        flexible: false,
    }
}

/// The column that takes what the other columns leave — the one that is cut when it does not fit. One per
/// table: a second flexible column would be a second owner for the same leftover width.
pub const fn name(heading: &'static str) -> Column {
    Column {
        heading,
        right: false,
        flexible: true,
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

    /// The route's gradients over its distance, one per column of the picture — empty where there is no shape
    /// to draw.
    fn picture(&self, row: usize) -> &[f64];

    /// The one cell that carries a colour of its own (a ride's standing against the best), and that colour.
    fn coloured_cell(&self, _row: usize) -> Option<(usize, Color32)> {
        None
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
    /// The row whose **own control** was clicked ([`RowControls`]) — not the row.
    ///
    /// A click on the control is not a click on the row, and the two must not both be reported: a row that
    /// is also picked opens what the row is for, and the button that was pressed would have done something
    /// else entirely.
    pub control: Option<usize>,
}

/// A control a list puts at the **right end of a row** — the one thing a row is for that a page-level
/// button cannot name: uploading *this* ride.
///
/// The table owns the geometry, so it also owns where such a control sits: it asks how wide one is
/// ([`RowControls::width`]) before it measures the columns, holds that much back from the flexible one, and
/// then hands the same rect to [`RowControls::paint`] for every row. The list draws it and the table does
/// the hit test ([`Outcome::control`]), because the geometry is the table's business and the look is not.
///
/// Drawing rather than an egui widget on purpose: the row is already one allocated rect with a click sense,
/// and a widget placed inside it would advance the layout a second time — the rows would grow taller than
/// the row height the table reserved for them.
pub trait RowControls {
    /// How much room the control needs, at this text scale — measured with the `ui`, because a width is
    /// the width of what is actually drawn. Zero means "no control", and then nothing is reserved and
    /// nothing is drawn.
    fn width(&self, ui: &Ui, scale: f32) -> f32;

    /// Draw the control of one row. `hovered` is the pointer resting on it.
    fn paint(&self, painter: &egui::Painter, rect: Rect, row: usize, hovered: bool, scale: f32);
}

/// A list whose rows carry no control of their own.
pub struct NoControls;

impl RowControls for NoControls {
    fn width(&self, _ui: &Ui, _scale: f32) -> f32 {
        0.0
    }

    fn paint(
        &self,
        _painter: &egui::Painter,
        _rect: Rect,
        _row: usize,
        _hovered: bool,
        _scale: f32,
    ) {
    }
}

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
/// list is read and not picked). `widths` is the caller's measurement cache.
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

    // The columns: what the numbers need, measured once per set of rows, and what is left for the flexible
    // one. The scroll bar floats over the content in egui, so the room it needs is held back here rather
    // than taken off the rows — the heading row and the rows have to add up to the same thing.
    if widths.0.len() != columns.len() {
        widths.0 = column_widths(ui, columns, rows, font);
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
    // The row's own control, if the list has one: measured before the columns are, so that the flexible
    // column gives way to it exactly as it gives way to the picture.
    let scale = font.size / crate::ui::style::ROW_PT;
    let control_width = controls.width(ui, scale);
    let draw_picture =
        cells_width - fixed - picture_width - control_width >= MIN_NAME_CHARS * character;
    let mut column_widths = widths.0.clone();
    if let Some(index) = columns.iter().position(|column| column.flexible) {
        column_widths[index] =
            (cells_width - fixed - if draw_picture { picture_width } else { 0.0 } - control_width)
                .max(0.0);
    }
    // Where a row's own control stands: the right end of the plate, inside the padding the cells keep —
    // and **only as far as it can be seen**. The last row of a long list is regularly cut off by the
    // scrolling area, and a control drawn for the whole of that row would paint past the window's edge,
    // which is a rectangle nobody can click hanging over whatever is below.
    let clip = ui.clip_rect();
    let control_rect = |rect: Rect| {
        Rect::from_min_max(
            egui::pos2(rect.right() - ROW_PAD_X - control_width, rect.top()),
            egui::pos2(rect.right() - ROW_PAD_X, rect.bottom()),
        )
        .intersect(clip)
    };

    // The heading row, once per frame and **outside** the scroll area: inside it, it scrolls away.
    let (head_rect, _) =
        ui.allocate_exact_size(egui::vec2(table, row_height), egui::Sense::hover());
    draw_line(
        ui.painter(),
        head_rect,
        columns,
        None,
        &[],
        &column_widths,
        draw_picture,
        font,
        head_colour,
        None,
        head_colour,
        steep_max_pct,
    );

    // The rows. The width fills the drawing area (a table has to) and the height shrinks to what there is, so
    // a long list scrolls and a short one leaves the rest of the page to what is left to say.
    egui::ScrollArea::vertical()
        .auto_shrink([false, true])
        .show_rows(ui, row_height, rows.len(), |ui, range| {
            ui.spacing_mut().item_spacing.y = ROW_SPACE;
            for index in range {
                let (rect, response) =
                    ui.allocate_exact_size(egui::vec2(table, row_height), egui::Sense::click());
                let picked = selected == Some(index);
                let visuals = ui.style().interact_selectable(&response, picked);
                let painter = ui.painter();
                if response.hovered() || picked {
                    painter.rect(
                        rect,
                        visuals.corner_radius,
                        visuals.weak_bg_fill,
                        visuals.bg_stroke,
                        egui::StrokeKind::Inside,
                    );
                }
                draw_line(
                    painter,
                    rect,
                    columns,
                    Some(rows.cells(index)),
                    rows.picture(index),
                    &column_widths,
                    draw_picture,
                    font,
                    rows.row_colour(index).unwrap_or(text_colour),
                    rows.coloured_cell(index),
                    text_colour,
                    steep_max_pct,
                );
                // The pointer over the row's own control belongs to the control, not to the row.
                let at_control = control_rect(rect);
                let on_control = control_width > 0.0
                    && !at_control.is_negative()
                    && ui
                        .ctx()
                        .pointer_interact_pos()
                        .is_some_and(|pos| at_control.contains(pos));
                if control_width > 0.0 && !at_control.is_negative() {
                    controls.paint(ui.painter(), at_control, index, on_control, scale);
                }
                if response.clicked() {
                    if on_control {
                        outcome.control = Some(index);
                    } else {
                        outcome.clicked = Some(index);
                    }
                }
                if response.double_clicked() && !on_control {
                    outcome.double_clicked = Some(index);
                }
                if let Some(hint) = rows.hint(index) {
                    // A row's reason for being unreadable, in the app's own tooltip shape — and in the
                    // **tooltip tier** ([`crate::ui::style::TIP_PT`]), not the row's own size: every tooltip
                    // in the app reads at that one size. The table has no scale of its own, and it does not
                    // need one: the rows are drawn at the font it was handed, which *is* [`crate::ui::style::ROW_PT`]
                    // × the rider's scale, so the tooltip's tier is that much of it.
                    let size = font.size * (crate::ui::style::TIP_PT / crate::ui::style::ROW_PT);
                    crate::ui::style::tip(response, hint, size);
                }
            }
        });
    outcome
}

/// How wide each fixed column has to be: the widest thing in it — its heading or any row's value — plus the
/// air that separates it from the next one.
///
/// Measured rather than guessed from a character count, because "2026-10-25 14:03" is sixteen narrow
/// characters and "1:23:45" is seven wide ones, and a table whose columns line up is the whole point of it.
/// egui keeps the laid-out text of a string around, so measuring the same value twice is a lookup.
fn column_widths(ui: &Ui, columns: &[Column], rows: &impl Rows, font: &FontId) -> Vec<f32> {
    let width_of = |text: &str| {
        ui.painter()
            .layout_no_wrap(text.to_owned(), font.clone(), Color32::PLACEHOLDER)
            .size()
            .x
    };
    columns
        .iter()
        .enumerate()
        .map(|(index, column)| {
            if column.flexible {
                return 0.0;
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
#[allow(clippy::too_many_arguments)]
fn draw_line(
    painter: &egui::Painter,
    rect: Rect,
    columns: &[Column],
    cells: Option<&[String]>,
    picture: &[f64],
    widths: &[f32],
    draw_picture: bool,
    font: &FontId,
    colour: Color32,
    coloured_cell: Option<(usize, Color32)>,
    head_colour: Color32,
    steep_max_pct: f64,
) {
    let mut x = rect.left() + ROW_PAD_X;
    if draw_picture {
        // The column is reserved whether or not this row has a picture, so that the heading row and the rows
        // are laid out to the same widths — a table whose heading sits 73 px to the left of its values is
        // worse than no heading at all.
        if !picture.is_empty() {
            let plate =
                Rect::from_min_size(egui::pos2(x, rect.center().y - PREVIEW.y / 2.0), PREVIEW);
            crate::ui::profile::preview(painter, plate, picture, steep_max_pct);
        }
        x += PREVIEW.x + PICTURE_GAP;
    }
    for (index, column) in columns.iter().enumerate() {
        let width = widths[index];
        let (text, colour) = match cells {
            None => (column.heading.to_string(), head_colour),
            Some(cells) => {
                let colour = match coloured_cell {
                    Some((cell, colour)) if cell == index => colour,
                    _ => colour,
                };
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
}
