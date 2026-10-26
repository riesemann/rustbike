# Route picker

The page `r` (real routes) or `v` (virtual routes) opens on the home screen. It takes the place of
the home screen, and it hands the route you pick straight back there — it never starts a ride.

<!-- screenshot: docs/views/screenshots/route-picker.png -->

**The two pickers** differ only in what they list:

* **Real route** (`r`) — your own GPX/TCX files from the routes directory, with a small preview of
  the route in front of the name. A file that cannot be read is listed *with the reason*, is never
  the row the picker opens on, and refuses to be picked with that reason in the status line.
* **Virtual route** (`v`) — the five built-in training sessions, each with the same kind of preview
  (`[graph | name …]`). No file, no place, just a shape.

**What you can do**

| Key / mouse | Does |
| --- | --- |
| `up` / `down` (`j` / `k`) | move through the rows |
| click | move the cursor to a row |
| `enter`, double click, the *Choose* button | take the row and go back to the home screen with it |
| `esc`, the *Back* button | back to the home screen, nothing taken |

The picker opens on a row that can actually be ridden (the first readable file, or the first
session). The heading carries the kind of route, and the status line at the bottom left carries the
keys and the two directories — including where routes are imported from, which now lives on the
[settings page](settings-page.md).

Taking a route is not starting one: the home screen names what was picked, and *Start ride* there
asks before anything begins. The ride list is the third picker in this sense — `enter` on one of its
rows hands the route back home the same way — see [history.md](history.md).
