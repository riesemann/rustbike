<!-- screenshot: docs/views/screenshots/navigation-view.png -->

# Navigation view

`n` in the ride view. The same ride, but the map is turned to the course: **forward is up**.

<!-- screenshot: docs/views/screenshots/navigation-view.png -->

The map rotates around the rider, the view is **tilted** towards the horizon, and the position
marker sits high in the frame so that the road ahead fills the picture rather than the road
behind. That is what makes it readable while riding: you look at where you are going.

* **`f` leaves it** and fits the whole route into the map instead (flat again).
* **[nav] enabled = true** starts the app in this view, so a ride does not have to be switched
  into it.
* **`[nav] zoom`** is the navigation view's own zoom — it is clamped to **`[tiles] max_zoom`**,
  because the default tile source answers above its limit with an empty tile and no error: the
  map would simply be blank, without a message.
* **`[nav] tilt`** is the lean (0 is a flat view from above), **`[nav] anchor`** is how far from
  the top the rider sits, and **`[nav] heading_window_m`** is how much road the heading is
  averaged over — shorter reacts faster, longer is calmer.

The gradient colours of the route, the position arrow and the elevation strip underneath work
exactly as in the flat ride view — the arrow follows the course, not the north of the map.
