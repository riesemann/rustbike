# Routes, and the training profiles

## Files

A route is a **GPX** or **TCX** file with elevation data — the app needs the altitude to know
what the road does. Files live in the routes directory (`~/.local/share/rustbike/routes` by
default) and are read from there every time the route picker opens: dropping a file into
that folder is all it takes.

The *Import routes* button on the settings page (or `i` there) opens the **desktop's own file dialog** and
copies every readable route out of the folder you pick (by file name, never overwriting one that is already
there, and never walking into subdirectories). There is nothing to configure for it: your routes stay where
you keep them, and the app keeps its own copy in the library.

A file that cannot be read is listed **with its reason** and refuses to start — the app would
rather say "this one is broken" than ride a route it only half understood. Common reasons:
no elevation data at all, an empty track, or a GPX whose points are all at the same latitude
(a fixture, not a road).

A file you pass on the command line is ridden straight away:
`cargo run -- ~/Dokumente/GPX-Data/alps.gpx`.

## What the app makes of it

For each route the app builds, once:

* a **smoothed elevation profile** (the raw GPX altitude is noisy — `smoothing_m` in
  `[profile]`), from which the gradient is derived over a window (`gradient_window_m`). The smoothing is a
  **median first, then a moving average**: an average cannot kill a single outlier, it spreads it over the
  window — and at the *first* point of a file there is nothing in front of it to average against, which is how
  an export that starts 114 m too high became a −45 % cliff and a 55 km/h start. The median over the same
  window drops a lone spike wherever it sits,
* a **climb list** (a climb starts above `climb_threshold_pct`, needs `climb_min_gain_m` of
  gain, and ends after `climb_end_gap_m` of easier road),
* a **100 m distance raster** (`bin_size_m`), which is what the progress bar and the
  best-time comparison use.

If the file carries **timestamps** — a TCX course, a recorded ride, a GPX exported from one — the
route also knows **when** it started and **how long** the file says it took (first trackpoint to
last). Both are shown in the route picker. A route drawn by hand in a planner has no timestamps, and
then neither is invented: the ride's pace comes from `cruise_speed_kmh` instead. The duration is
only read when **every** point has a time, the same rule the ride simulation applies.

The values above are configuration, not code: if a route is described in a way that does not
match what it looks like, those are the numbers to change. The steepest gradient the colour
ramp shows at full strength is `steep_max_pct`.

## Built-in training profiles

Six routes that need no file, generated from stretches of gradient. They are listed under
*Virtual routes* on the home screen, next to your own files:

| Profile | What it is |
| --- | --- |
| Flat 20 km | 20 km at 1 % — a warm-up or an hour of steady work |
| Rolling 40 km | 40 km, repeating 3 km at 0.5 % and 1 km at 2.5 % |
| Climb 10 km | 1 km flat, 8 km at 5 %, 1 km down the other side |
| Intervals 3 x 2 km | 5 km in, three times 2 km at 5 % with 2 km of recovery, 4 km out |
| Two Climbs 10 km | 3 km at 1 %, 1 km at 5 %, 2 km at 1 %, 2 km at 6 %, 2 km at 1 % — 240 m in two pieces |
| Ramp 10 km | 3 km flat, 3 km at 10 %, 4 km flat — 300 m of climbing in one piece |

A profile has no place on a map, so the ride view shows the route as a **line** instead: where
you are, where the kilometres fall, where the finish is, and where a reference ride was at the
same moment — a ring in the route's colour over the line, the same mark the elevation profile stands on
its own strip. Everything else — recording, best time, history — behaves exactly as with a file.

## Where routes come from, honestly

There is no download in the app. Routes are yours: exported from a ride you did outside,
planned in a tool that writes GPX or TCX, or one of the built-in profiles. The app never
sends a route anywhere and never fetches one.
