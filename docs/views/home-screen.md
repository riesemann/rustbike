# Home screen (the start screen)

The first screen, and the only one that is not a ride: `cargo run`.

<!-- screenshot: docs/views/screenshots/home-screen.png -->

It is the front end of a session, in the order a ride is set up in: **pick a route, pick the
surface, start**.

**What is on it**

* **Real route** and **Virtual route** — the two ways into a route, side by side. Each opens a
  picker of its own ([route-picker.md](route-picker.md)); neither rides anything by itself.
* **Route** — what was picked, as one line (name, distance, metres climbed). Until something is
  picked it says so, and *Start ride* is not enabled.
* **Surface** — which surface the ride is ridden on (`1` street, `2` gravel, `3` mtb). It is a
  setting, not a filter: it decides how much resistance the surface costs.
* **Difficulty** — `+` and `-` scale the route's gradient before it is sent to the trainer.
* **Start ride** (the amber button, `enter`) — begins the ride once a route is picked.
* The status line at the bottom left (the keys, what the screen last said, and where the two
  route directories are).

**What you can do**

| Key | Does |
| --- | --- |
| `r` | the picker for your own files (real routes) |
| `v` | the picker for the built-in sessions (virtual routes) |
| `1` `2` `3` | the surface |
| `+` / `-` | the difficulty |
| `enter` | start the ride — it asks first (*start now?*) |
| `c` | the settings page ([settings-page.md](settings-page.md)) — the only place routes are imported |
| `h` | the history ([history.md](history.md)) |
| `esc` / `q` | quit — it asks first |

**Where its data comes from**

The routes directory (`[paths] data_dir` + `/routes`) and the import directory. The list of real
routes is read from disk every time the picker opens, so a file dropped into the folder is there on
the next look. See [Routes](../routes.md).

**Why picking and starting are two steps**: a ride that begins because a row was highlighted is a
ride nobody chose. The picker hands the route back here, this screen names it, and only *Start ride*
begins it — the same question a ride repeated from the history asks.
