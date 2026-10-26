# Route picker

The page `r` (real routes) or `v` (virtual routes) opens on the home screen. It takes the place of
the home screen, and it hands the route you pick straight back there — it never starts a ride.

<!-- screenshot: docs/views/screenshots/route-picker.png -->

Both pickers are **tables**, drawn the way the ride list is drawn ([history.md](history.md)): a picture
of the route in the first column, its name in the one column that gives way — cut with an ellipsis
when the window is narrow — and the numbers right-aligned beside it under a heading row that stays put
while the list scrolls. One drawing lives in `ui::table` and serves all three lists, so a column cannot
line up in one place and not in another.

**The two pickers** differ only in what they list:

* **Real route** (`r`) — your own GPX/TCX files from the routes directory, one row each: the picture,
  the name, the distance, the ascent and how many climbs the file has. A file that carries the clock of
  the ride it was recorded on also shows **when** that ride started and **how long** it took; a route
  drawn by hand carries no timestamps, so those two columns are not drawn at all rather than filled with
  dashes — a column that says nothing only takes room away from the name. A file that cannot be read is
  a row in the fault colour saying *unreadable*, with the reason on hover; it is never the row the
  picker opens on, and it refuses to be picked with that reason in the status line.
* **Virtual route** (`v`) — the five built-in training sessions, with the same picture, the distance and
  the ascent. No file, no place, just a shape — and the session's own sentence on hover, where a table
  has no column for it.

The **width** follows what the columns are worth: the real-route table runs the full width of the
drawing area, as the ride list does, because its six columns and the name that is the point of the list
earn it; the sessions' three columns stop at a measured width, because stretched across a wide window
their numbers would sit a hand's width away from the names they belong to.

**What you can do**

| Key / mouse | Does |
| --- | --- |
| `up` / `down` (`j` / `k`) | move through the rows |
| click | move the cursor to a row |
| `enter`, double click, the *Choose* button | take the row and go back to the home screen with it |
| `esc`, the *Back* button | back to the home screen, nothing taken |

The picker opens on a row that can actually be ridden (the first readable file, or the first
session), and the cursor's row is the one the plate marks. The heading carries the kind of route, and
the status line at the bottom left carries the keys and the two directories — including where routes
are imported from, which now lives on the [settings page](settings-page.md).

Taking a route is not starting one: the home screen names what was picked, and *Start ride* there
asks before anything begins. The ride list is the third picker in this sense — `enter` on one of its
rows hands the route back home the same way — see [history.md](history.md).
