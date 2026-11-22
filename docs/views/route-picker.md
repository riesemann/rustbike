# Route picker

The page `r` (real routes), `v` (virtual routes) or `w` (workouts) opens on the home screen. It takes the
place of the home screen, and it hands the route you pick straight back there — it never starts a ride.

<!-- screenshot: docs/views/screenshots/route-picker.png -->

All three pickers run under the app's own style, like every other page — the list, its scroll bar and its
separators wear the same navy as the settings page's controls.

All three are **tables**, drawn the way the ride list is drawn ([history.md](history.md)): a picture
of the route in the first column, its name in the one column that gives way — cut with an ellipsis
when the window is narrow — and the numbers right-aligned beside it under a heading row that stays put
while the list scrolls. One drawing lives in `ui::table` and serves all of them, so a column cannot
line up in one place and not in another.

**The route the marker stands on is drawn big above the foot** — the same picture as the row's thumbnail, at
page width, on the app's fixed axis, with a fine line at every whole kilometre: the shape of what is about to be
ridden, with the route's name, its distance and its climb under it. It follows the marker, so walking the list with `↑`/`↓` walks the shapes. A
route that cannot be read has no shape and an empty list has nothing to draw, so neither draws anything. The
editor draws the same picture from the same samples, so a route looks the same in both places.

**The two pickers** differ only in what they list:

* **Real route** (`r`) — your own GPX/TCX files from the routes directory, one row each: the picture,
  the name, the distance, the ascent and how many climbs the file has. A file that carries the clock of
  the ride it was recorded on also shows **when** that ride started and **how long** it took; a route
  drawn by hand carries no timestamps, so those two columns are not drawn at all rather than filled with
  dashes — a column that says nothing only takes room away from the name. A file that cannot be read is
  a row in the fault colour saying *unreadable*, with the reason on hover; it is never the row the
  picker opens on, and it refuses to be picked with that reason in the status line.
* **Virtual route** (`v`) — the sessions in `<data_dir>/virtual-routes/`, one `.toml` file each (eight come
  with the app), with the same picture, the distance and the ascent. No track and no place, just a shape —
  and the session's own sentence on hover, where a table has no column for it. A file that cannot be read
  is a row too: *unreadable* in its numbers column, the reason in the fault colour and on hover, and picking
  it says the same instead of doing nothing. This list can also make, change and drop its routes: `n` (or the
  *New route* button in the foot) opens the [route editor](editor-page.md) on an empty route, and every row
  carries **two squares** at its right end — a pencil (`e`) that opens *that* row in the editor, and a bin
  (`d`) that asks before the file goes. The file *is* the route, so the question names it and the answer is a
  box; a square is not a row, so pressing one never also picks the route. A deleted route is gone — nothing is
  seeded again — and a file that came with the app can be put back from the settings.
* **Workout** (`w`) — the `.erg` files in the same folder, in a list of their own: **six of the app's own** come
  with it, and yours join them. A workout is a load
  prescribed over time rather than a gradient over a distance, so its row has no distance: its two numbers are
  **how long it runs** and **the load it averages**, under headings of their own (*time*, *load*). Its picture
  is the **prescription itself** — the same filled shape, in the same blue wash under the same amber edge, that
  the strip under the ride draws ([workout views](ride-view.md)): a step is a step, a ramp is a ramp, on the
  workout's own watt axis. One thing cannot look like two things on two screens, so the row, the picture above
  the foot and the ride are that one drawing. The bin is there — the file is the rider's own, and dropping it
  is dropping it — but not the pencil: the editor draws routes, and `n`/`e` are not offered on this page at all
  rather than offered and refused.

**Every row that has a picture is drawn at the same width** — a route's gradients, a workout's prescription —
because it is one table: the column is the table's, and which drawing goes in it is the list's own answer (the
table is handed the shape and draws it). A file that cannot be read has neither: its row is in the fault colour
and the reason is on the hover.

**Both tables run the full width** of the drawing area, as the ride list does. A measured width for the
sessions' three columns was tried — on the theory that three numbers stretched across a wide window sit a
hand's width from the names they belong to — and the narrow table is what looked wrong: it is the *same*
drawing on all three lists, and a table that stops at a measured width on one page and fills the window on
the next reads as a different table rather than as the same one held narrower.

**What you can do**

| Key / mouse | Does |
| --- | --- |
| `up` / `down` (`j` / `k`) | move through the rows |
| click | move the cursor to a row |
| `enter`, double click, the *Choose* button | take the row and go back to the home screen with it |
| `esc`, the *Back* button | back to the home screen, nothing taken |

The picker opens on a row that can actually be ridden (the first readable file, or the first
session), and the cursor's row is the one the plate marks. The **heading is the kind of route and nothing
else** — neither list carries a sentence beside it. Why a built-in session's map cannot be drawn is said by the
map chip, on the screen where a rider tries it and it matters; a list of the rider's own files never had such a
question to answer. The foot carries the page's status and nothing else: the keys are the table above and the
two buttons below it, and where the routes live — and where they are imported from — is the
[settings page](settings-page.md)'s business.

Taking a route is not starting one: the home screen names what was picked, and *Start ride* there
asks before anything begins. The ride list is the third picker in this sense — `enter` on one of its
rows hands the route back home the same way — see [history.md](history.md).
