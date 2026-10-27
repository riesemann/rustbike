# Home screen (the start screen)

The first screen, and the only one that is not a ride: `cargo run`.

<!-- screenshot: docs/views/screenshots/home-screen.png -->

It is the front end of a session, in the order a ride is set up in: **pick a route, pick the surface
and the view, start**.

**What is on it**

* **The three ways to a route**, side by side under *Route*: **Real route** (`r`) and **Virtual
  route** (`v`), each of which opens a picker of its own ([route-picker.md](route-picker.md)), and
  **History** (`h`) — the ride list, where a row that is picked **becomes the route** you are about
  to ride ([history.md](history.md)). A route already ridden is a route you can pick up again, so the
  list belongs with the other two. None of the three rides anything by itself: each hands its route
  back here, and *Start ride* is the one place a ride begins.
* **Route** — what was picked, as one line in **white** with a small blue triangle in front of it
  (name, distance, metres climbed). The triangle wears the same blue as the chosen surface chip, so
  "this is the one" is one colour on the whole screen. Until something is picked it says so in the weak grey of a field label,
  and *Start ride* is not enabled.
* **Surface** — which surface the ride is ridden on: **street**, **gravel** or **mtb** (`1`/`2`/`3`; the
  foot line names those keys). It is a setting, not a filter: it decides how much resistance the surface
  costs. Each chip carries a small **pictogram** in front of its name — a road, a scatter of stones, a
  mountain profile — drawn rather than loaded (see below).
* **View** — what the ride will *look* like: **Map** (the route's own place), **Distance** (the ride as
  one line with its kilometres), **Arcade** (a cabinet's neon floor, [arcade-view.md](arcade-view.md)) or
  **Glider** (a side-scroller flown by the watts, [glider-view.md](glider-view.md)).
  The map needs a place behind the route, so it is the one choice a built-in session cannot offer — the
  chip is there, disabled, with the reason under it, and a session rides on *Distance* until a route from
  a file is picked. The choice is written to the config when it changes, so the next ride starts with the
  view this one was watched in, and `v` in the ride changes it there (see
  [ride-view.md](ride-view.md)). The line under the chips says which view the ride will actually use and
  what it shows. Each chip carries its own pictogram, so the two rows are told apart at a glance: a **filled
  pin** for the map, a **bar with its kilometres and the finish flag** for the distance, the **floor running
  out to its vanishing point with the sun on the horizon** for the arcade, and the **glider's own triangle**
  for the glider.
* **Difficulty** — `+` and `-` scale the route's gradient before it is sent to the trainer.
* **The foot**: **Start ride** (the amber button, `enter`) on the left — it begins the ride once a
  route is picked — and what is about the *app* rather than about this ride at the right end:
  **Config (c)** and **Quit (esc)**. The page's own controls live down here, as on every other page.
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
| `h` | the history ([history.md](history.md)) — the third way to a route |
| `c` | the settings page ([settings-page.md](settings-page.md)) — the only place routes are imported |
| `esc` / `q` | quit — it asks first |

**The chips** wear a **light edge in the ink of their own label**, and a row keeps more air between two
chips than egui gives controls that belong together — two chips are two *decisions*, and two that touch read
as one control. The edge is drawn by the app for a reason worth knowing: egui's selectable button paints no
frame at all while it is not selected, so an unchosen chip would be bare text on the page. The **label** is
written a size smaller than the box it sits in, while the box itself keeps the measure of a control: the box
is what the rider aims at, the writing is what reads.

**The pictograms are drawn, not loaded** (`src/ui/icons.rs`). egui's default fonts have no glyph for a road,
a stone or a mountain — the same reason the route marker and the glider's triangle are shapes — and an SVG
would drag a vector rasterizer into the binary to draw seven small lines. A drawing also takes its size and
its colour from the chip it stands in, so it stays sharp at every `text_scale`, is drawn in the same ink as
the chip's own label, and fades with a chip that cannot be pressed.

**Where its data comes from**

The routes directory (`[paths] data_dir` + `/routes`) and the import directory. The list of real
routes is read from disk every time the picker opens, so a file dropped into the folder is there on
the next look. See [Routes](../routes.md).

**Why picking and starting are two steps**: a ride that begins because a row was highlighted is a
ride nobody chose. Every way to a route — both pickers and the ride list — hands its route back here,
this screen names it, and only *Start ride* begins it (and asks first).
