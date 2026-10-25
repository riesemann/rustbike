# Using the app, view by view

One page per view. The screens the app puts up are:

| View | How to get there | Page |
| --- | --- | --- |
| Route list (the start screen) | `cargo run` | [route-list.md](route-list.md) |
| Ride view | pick a route, or `cargo run -- route.gpx` | [ride-view.md](ride-view.md) |
| Navigation view | `n` in the ride | [navigation-view.md](navigation-view.md) |
| Compact HUD | `t` in the ride, or `--overlay` | [compact-hud.md](compact-hud.md) |
| History | `h` on the route list, or `h` in the ride | [history.md](history.md) |
| End of a ride | the ride reaches the finish line, or `e` | [end-screen.md](end-screen.md) |
| Settings | `c` on the route list | [settings-page.md](settings-page.md) |

Every page is written so that a screenshot can be dropped in without touching the text. The
convention, when we add them:

* the files live in `docs/views/screenshots/`, named after the page (`ride-view.png`,
  `history.png`, …, one per view, 1400×900 unless the view has its own size like the HUD);
* the line in the page that carries the marker comment
  (`<!-- screenshot: docs/views/screenshots/<page>.png -->`) is replaced by the image:

  ```markdown
  ![The ride view](screenshots/ride-view.png)
  ```

Two things the whole app shares: the **status line** at the bottom left of every screen (what
that screen's keys do, where its files live, what it last did — and a fault in the colour a
fault is written in), and **boxes** that ask before something happens. Every box puts `OK` at
its **left** edge and the way out at its right, in every view.
