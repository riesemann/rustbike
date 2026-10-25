# Route list (the start screen)

The first screen, and the only one that is not a ride: `cargo run`.

<!-- screenshot: docs/views/screenshots/route-list.png -->

**What is on it**

* **Training profiles** — the five built-in routes that need no file, each with a small
  preview of its profile next to its name.
* **Routes** — your own files from the routes directory, same shape: a preview, then the name.
  A file that cannot be read is listed with its reason and refuses to start.
* **Surface** — which surface the ride is ridden on (`1` street, `2` gravel, `3` mtb). It is a
  setting, not a filter: it decides how much resistance the surface costs.
* **Difficulty** — `+` and `-` scale the route's gradient before it is sent to the trainer.
* The status line at the bottom left, and the group headings above the two lists.

**What you can do**

| Key | Does |
| --- | --- |
| `up` / `down` | move through the list |
| `enter` | start the selected entry |
| double click | the same — a row is one target, not a line of text |
| `1` `2` `3` | the surface |
| `+` / `-` | the difficulty |
| `i` | import routes from the import directory |
| `c` | the settings page ([settings-page.md](settings-page.md)) |
| `h` | the history ([history.md](history.md)) |
| `esc` | quit — it asks first |

**Where its data comes from**

The routes directory (`[paths] data_dir` + `/routes`) and the import directory. The list is read
from disk every time the screen comes up, so a file dropped into the folder is there on the next
look. See [Routes](../routes.md).
