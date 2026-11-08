# Compact HUD

`t` in the ride view, or start with `--overlay route.gpx`. A second face of the ride: a small,
borderless, transparent window with the few numbers, meant to be laid over a video.

<!-- screenshot: docs/views/screenshots/compact-hud.png -->

**What it is**: the ride's numbers, and under them one slim strip of the route's profile. No map, no
side column — and because no map is drawn, no tiles are requested either. The ride, its recording and the
gears keep running exactly as in the full view; `+`/`-`, `d`/`D`, `space` and `e` all still work.

**The strip** is the ride view's own profile, drawn without its axes, legend and labels — at a few dozen
pixels tall a label would be the only thing left of the profile. Colours and the view are the retake of the
panel's: a route from a file is a place, so it shows elevation; a built-in session is defined by its
stretches, so it shows the gradient on the fixed −2…+10 % axis. The **white marker** is where you are, which is
the thing a HUD of numbers cannot say — and once a best ride exists on this profile a **ring** in the route's
colour stands on the same line where *that* ride was at this moment, so "how far ahead am I" is answered in
the HUD too. The ring is drawn first, so a rider who has caught the reference is never hidden by it. It takes whatever room the window has left (up to 90 px), so a HUD
dragged small shows a thin strip rather than none; a route with no elevation data in its file draws none at
all.

**The way back** is `t` again, or the *Full view* button in the HUD's corner. The full view
returns at the size it had before.

**Its size** is `[ui] overlay_width` / `overlay_height` (small on purpose, 780×210 by default — the
seven numbers on one row, and the profile strip under them). Its minimum is **414 × 210**: 414 px is
the narrowest width that still lays the seven cells out in two rows, and 210 px is those two rows plus
the strip, which is what keeps the strip readable when you drag the window small.

**A mode switch asks for a size *and* a state** — the state on its own. A window the desktop holds at the whole
work area, or at the whole screen, cannot be resized by a client request at all, so a HUD that only asked for a
smaller size would open across the whole screen: the switch leaves the **maximized** and the **fullscreen**
state for the HUD and asks for both back on the way out. Both are read from the compositor's own configure,
which is what makes giving them back possible — a fullscreen the rider made in the desktop was never asked for
by the app. And the state is asked for separately from the size, because a desktop can take the size and keep
the state: such a window is small, answers no move hand-over and drifts a little with every switch. A state
request never travels with a size request in the same batch, either: a client size request is what takes a
window *out* of a state of the desktop's, so the two undo each other — the state is the request, and the size
belongs to the switches that are in no such state.

A switch asks for its size **once**, and a mode that has arrived asks for **nothing at all** while the ride
runs: every request is a chance for the desktop to move the window, and under Wayland the app can neither read
nor set its position. The command that moves a window on this desktop is the **size**: with the HUD dragged out to about the full
view's size — a switch that changes nothing but the state and the frame — nothing walks, while the frame toggle
went on happening. An app-side fix would therefore have to keep the window's size constant: the HUD as a small
plate inside a window of the ride's own size, with the plate's size and place in the config instead of a dragged
window corner, and the mouse on the plate only when the window is not click-through (one input region covers the
whole window). That is a worse HUD — so the **forced position rule** is what holds the place. The full view also asks to be put in a fixed corner (50, 50);
Wayland ignores that, and the rule is *Position → **Force** → Yes*, not *Apply initially* — an initial rule is
defeated by the next placement, while a forced one is re-applied continuously. What the desktop holds at
another size or state is named in the footer rather than given up on in silence.
If you resize it by hand, that size is written back into the config and the full view gets your
previous size back on the way out. The numbers inside scale with `[ui] text_scale`; how
transparent the window is is a constant, not a key.

**It has to be the ride's own window, shrunk.** On Wayland a client cannot hide its window
(`winit`'s `set_visible` is an empty body), cannot un-minimize one, cannot place it and cannot raise it over
another window (`set_window_level` is an empty body too) — so a separate small HUD window would leave the full
ride window in the way, possibly on top of it. All four exist on X11; on Wayland the mode is a resize of the
one window, and a place of your own is a window rule.

**No box is answered in the HUD.** It is small, borderless and — with `overlay_passthrough` — does not take the
mouse at all, so a question asked there could neither be read nor clicked. The rule holds both ways: when a box
goes up while the mode is on (the ride finishing is the case that happens by itself — the finish asks whether
the ride is kept), the window comes back first and the box is drawn in it; and `t` does not put the ride into the
HUD while a box is standing. The HUD you come back to is the one you left: same size, same place.

**Putting it over a video** — the app does the first half, the desktop the second:

* The HUD is a borderless window, so your desktop resizes and moves it: with KWin's defaults,
  **Alt + right-drag** resizes it and **Alt + left-drag** moves it. The plate is a drag handle
  too, unless click-through is on.
* **Staying above another window is a desktop setting, not a flag.** Under Wayland the window
  level call the app makes is an empty function body — it asks and nothing happens. In KDE:
  *System Settings → Window Management → Window Rules → New*, window title *is*
  `rustbike overlay`, then *Keep above other windows* → *Force* → *Yes*.
* **A fullscreen video covers it.** KWin puts fullscreen windows in a layer above the "above"
  layer, so run the video **borderless/maximized** instead — to the eye the same thing, one
  layer lower. On a second monitor none of this is needed.

**Click-through** is deliberate and off by default: `[ui] overlay_passthrough = true` makes the
window take no mouse input at all, which is the point of laying it over a video — with the cost
that the *Full view* button cannot be clicked and the window cannot be dragged. With it on, `t`
is the only way back.
