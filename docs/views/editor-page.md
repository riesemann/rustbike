# The route editor

Designs a **virtual route**: a name, a note, and a list of stretches — the same thing the `.toml` files in
`virtual-routes/` hold, with a picture of the shape under them.

<!-- screenshot: docs/views/screenshots/editor-page.png -->

**How to get there**

| From | Key | Does |
| --- | --- | --- |
| the virtual-route picker | `n`, or the *New route* button in its foot | an empty route to design |
| the virtual-route picker | `e` | the row the marker is on, opened for editing |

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
  one column per distance. A level route is a line near the middle, not a mountain. It is **pinned** above the
  page's foot, and the stretches scroll in the room above it: the shape stays where the eye left it while rows
  are added.
* **The total** under the picture: distance, metres climbed, how many stretches.

**Saving**

`Save` (or `s`) writes the route into `<data_dir>/virtual-routes/` and answers with a box that names the file.
For a **new** route the file is named after the distance from the ones already there: `09-evening-6-km.toml`,
`10-…`, so it sorts after the eight that come with the app. An **edited** route is written back into its own
file — no second copy, no renamed one. A draft that is not a route yet (no name, or no stretch) is refused with
the reason in the page's foot: nothing is written and the fields stay as they are.

**What it does not do (yet)**

* **No mouse design.** Stretches are numbers here, not handles on the picture. Dragging a boundary or a
  gradient on the plot is the next step, and it will write the same fields.
* **No place.** A virtual route has no map and no coordinate: the ride view draws it as a line. A route with a
  place is a GPX/TCX file, imported as before.
* **Editing a shape makes it a different route.** A ride's best time is keyed on the route's *shape*, not on its
  name, so changing a stretch of a route you have ridden leaves its old best times and ghosts on the old shape.
  The list, the history and the rides themselves are unaffected — only the comparison stops finding a
  reference.
