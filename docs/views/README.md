# Using the app, view by view

One page per view. The screens the app puts up are:

| View | How to get there | Page |
| --- | --- | --- |
| Home screen (the start screen) | `cargo run` | [home-screen.md](home-screen.md) |
| Route picker (`r`, `v`, `w`) | `r`, `v` or `w` on the home screen | [route-picker.md](route-picker.md) |
| Route editor | `n` (new) or `e` (edit) in the virtual-route picker | [editor-page.md](editor-page.md) |
| Ride view | pick a route, or `cargo run -- route.gpx` | [ride-view.md](ride-view.md) |
| Navigation view | `n` in the ride | [navigation-view.md](navigation-view.md) |
| Compact HUD | `t` in the ride, or `--overlay` | [compact-hud.md](compact-hud.md) |
| Arcade view | `a` in the ride, or *Arcade* on the home screen | [arcade-view.md](arcade-view.md) |
| Glider view | `v` in the ride, or *Glider* on the home screen | [glider-view.md](glider-view.md) |
| Graph view | `v` in the ride, or *Graph* on the home screen | [graph-view.md](graph-view.md) |
| History | `h` on the home screen, or `h` in the ride | [history.md](history.md) |
| End of a ride | the ride reaches the finish line, or `e` | [end-screen.md](end-screen.md) |
| Settings | `c` on the home screen | [settings-page.md](settings-page.md) |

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

**Every list in the app is a table**, and there is one table: `src/ui/table.rs` draws the ride list and both
route pickers — declared columns, widths measured from the values rather than guessed, the numbers
right-aligned so a column can be read down its length, the name as the one column that gives way (cut with
an ellipsis), a heading row outside the scroll area, and a row that is one clickable thing with the plate
every other list draws. A list decides *what* a row carries, never how a table looks.

Three more things the pages of the start screen share, so that they read as one app rather than four:
the same window padding and the same text tiers (a page's heading, a button, a page's own prose, a
list row, the small print); a page's **action and its `Back` button in the same bottom strip**,
with the page above scrolling instead of pushing them off the window; and the rule that a pick is a
pick — nothing begins because a row was highlighted.
