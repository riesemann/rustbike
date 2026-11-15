# The route editor

Designs a **virtual route**: a name, a note, and a list of stretches — the same thing the `.toml` files in
`virtual-routes/` hold, with a picture of the shape under them.

<!-- screenshot: docs/views/screenshots/editor-page.png -->

**How to get there**

| From | Key | Does |
| --- | --- | --- |
| the virtual-route picker | `n`, or the *New route* button in its foot | an empty route to design |
| the virtual-route picker | `e`, or the pencil at the right end of a row | that row, opened for editing |
| the editor | `s` | save |
| the editor | `ctrl+z` | take back the last change the page made |
| the editor | `esc` | back to the picker, without writing |

A built-in session is a file like any other, so `e` opens it the same way. A file that cannot be read has no
stretches to show — picking `e` on it says what is wrong with it instead of opening an empty page.

**What is on it**

* **Name** — what the route list, the history and the ride's own file will call it. Required: a route without a
  name is not saved.
* **Note** — one line about the session, shown in the list as the row's hover. Optional.

  The two stand **side by side**, a control tall each: two lines of text do not need two rows, and the room
  they save is room the stretches get.
* **Stretches** — one row per piece of road: a distance in kilometres and a gradient in percent. The fields
  step in 0.05 km and 0.1 %, they cannot go outside the bounds a route may have (0.05…200 km, −10…+15 %), and
  a row can be **removed** with the bin at its end — except the last one, because a route with no stretches is
  not a route. `+ add a stretch` appends one at 2 km / 1 %.
* **The picture** — the same gradient picture the route list draws: the app's colours, the app's **fixed axis**,
  one column per distance. A level route is a line near the middle, not a mountain. A fine line stands at **every
  whole kilometre**, so a stretch's length can be read off the picture it is drawn in. It is **pinned** above the
  page's foot, and the stretches scroll in the room above it: the shape stays where the eye left it while rows
  are added.
* **The total** under the picture: distance, metres climbed, how many stretches.
* **Numbers.** Every row wears its number, and the handle that ends that stretch in the picture wears the same
  one, so a long route can be read from the list to the shape without counting boundaries.

**Designing with the mouse**

The picture is not decoration — it is the second way to write the same fields:

* **A stretch, up and down.** Press anywhere inside a stretch and drag vertically: its gradient follows the
  pointer on the fixed axis, in **half a percent** steps (what a route file can hold). The row's number moves
  with it, and an amber line shows the height it is on.
* **A line, left and right.** Press within a hand's width of a boundary and drag sideways: the line moves in
  **100 m** steps, one side losing what the other gains — the route stays as long as it was, and neither side
  can be squeezed below 0.05 km. Horizontally it takes hold of the *line*, never of a gradient.
* The cursor says which of the two is under the pointer (`↔` on a line, `↕` in a stretch). A boundary is drawn
  as a **handle**: an amber line that ends in a round knob at the top of the picture — the app's colour for
  "this is a control", so it cannot be mistaken for one of the kilometre grid lines. Beside the knob stands the
  number of the stretch that ends there, the same number the row wears in the list, so a long route can be read
  from one to the other without counting boundaries. The last stretch has no handle: its end is the plate's edge.
* **`ctrl+z`** takes back the last change — one step per change, and a drag is one change however many frames
  it lasted. The page keeps the last 50. What a text field did is the field's own undo, while the caret is in
  it.

**Saving**

`Save` (or `s`) writes the route into `<data_dir>/virtual-routes/` and answers with a box that names the file.
For a **new** route the file is named after the distance from the ones already there: `09-evening-6-km.toml`,
`10-…`, so it sorts after the eight that come with the app. An **edited** route is written back into its own
file — no second copy, no renamed one. A draft that is not a route yet (no name, or no stretch) is refused with
the reason in the page's foot: nothing is written and the fields stay as they are.

**What it does not do (yet)**

* **No handles.** A drag takes hold of a whole stretch or of a whole line — no grips to add, split or merge a
  stretch in the picture. Splitting one at a point is the next step; today it is `+ add a stretch` and then
  drag the line to where it belongs.
* **No place.** A virtual route has no map and no coordinate: the ride view draws it as a line. A route with a
  place is a GPX/TCX file, imported as before.
* **Editing a shape makes it a different route.** A ride's best time is keyed on the route's *shape*, not on its
  name, so changing a stretch of a route you have ridden leaves its old best times and ghosts on the old shape.
  The list, the history and the rides themselves are unaffected — only the comparison stops finding a
  reference.
