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

## Training sessions (virtual routes)

Eight routes that come with the app: a list of stretches instead of a track, so there is no place and no
GPX. They are **files like your own** — one `.toml` each, in the folder below — and they are listed under
*Virtual routes* on the home screen, next to your own route files:

| Profile | What it is |
| --- | --- |
| Flat 20 km | 20 km at 1 % — a warm-up or an hour of steady work |
| Rolling 40 km | 40 km, repeating 3 km at 0.5 % and 1 km at 2.5 % |
| One Climb 15 km | 15 km at 1 % with one short rise at 3 % between km 10 and km 11.5 — 180 m |
| Climb 10 km | 1 km flat, 8 km at 5 %, 1 km down the other side |
| Intervals 3 x 2 km | 5 km in, three times 2 km at 5 % with 2 km of recovery, 4 km out |
| Two Climbs 20 km | 5 km at 1 %, 3 km at 4 %, 4 km at 1 %, 4 km at 3 %, 4 km at 1 % — 370 m, the steeper climb first |
| Two Climbs 10 km | 3 km at 1 %, 1 km at 5 %, 2 km at 1 %, 2 km at 6 %, 2 km at 1 % — 240 m in two pieces |
| Ramp 10 km | 3 km flat, 3 km at 10 %, 4 km flat — 300 m of climbing in one piece |

A profile has no place on a map, so the ride view shows the route as a **line** instead: where
you are, where the kilometres fall, where the finish is, and where a reference ride was at the
same moment — a ring in the route's colour over the line, the same mark the elevation profile stands on
its own strip. Everything else — recording, best time, history — behaves exactly as with a file.

## The virtual-routes folder

Everything in this section is a **folder of files**, beside the library of GPX routes:

    <data_dir>/virtual-routes/          (~/.local/share/rustbike/virtual-routes/)

One `.toml` file per route, one stretch per piece of road — or an `.erg` file for a **workout**, which the
same folder takes and lists separately ([Workouts](#workouts-erg-files) below). The folder **is** the list — there
is no index and no route written into the binary as a definition — so a file you drop in is a route the next
time the list is opened, and a file you delete is gone:

```toml
# A virtual route: stretches of gradient and no place on a map.
# km is kilometres, pct is percent of gradient.
name = "Evening 12 km"
note = "a short one after work"
stretches = [{ km = 3.0, pct = 1.0 }, { km = 1.0, pct = 3.0 }, { km = 8.0, pct = 1.0 }]
```

`name` is what the list, the history and the ride's own file call it — leave it out and the **file name**
names the route (`09-evening-12-km.toml` → `evening 12 km`). `note` is the one line a row can say about
itself and is optional. A route needs at least one stretch, a stretch longer than nothing, and a gradient
between −10 % and +15 %; anything else is refused. A file that cannot be read, or that asks for one of those,
is **a row that says why** in red instead of numbers — picking it tells you the same thing instead of doing
nothing, and the other routes are unaffected.

**The order of the list is the order of the file names.** The sessions that ship with the app carry a number
in front (`01-flat-20-km.toml` … `08-ramp-10-km.toml`) because the list runs from the easiest session to the
hardest and a directory has no order of its own; a route of your own can have one too, and sorts where its
number says.

**The eight shipped routes — and the six shipped workouts — are written into the folder on the first start
only** (they are compiled into the binary from `assets/virtual-routes/` and `assets/workouts/`). That is what
makes deleting one stay deleted: the folder's absence is what says "first start", so an empty folder stays
empty. The settings' *Restore the shipped files* is the way back for a single one.

**Designing one is a page of its own**: `n` in the virtual-route picker (or *New route* in its foot) opens the
[route editor](views/editor-page.md) — a name, a note, and a list of stretches in kilometres and percent, with
the app's own picture of the shape under them — a picture that can be dragged: a stretch up and down for its
gradient, a line sideways for where it ends. It writes a file into this folder (`09-…`, `10-…`, named after
the route), and `e` on a row opens that file for changing. The file is still the only thing the app reads: the
page is a comfortable way to write it, and a `.toml` written by hand is a route the page will open as well.

A route in this folder is a route like any other: it gets a best time, a ghost and its own entry in the
history from its first ride, and the ride view draws it as a **line** instead of a map, because it has no
place behind it.

## Workouts (`.erg` files)

The same folder also takes **workouts** — and it comes with **six of the app's own**, seeded on the first
start beside the eight routes. An `.erg` is what a training platform hands over when the workout *is* the
watts: RacerMate's CompuTrainer wrote the format, TrainerRoad, GoldenCheetah and PerfPRO read it, and a workout
built in icTrainer in absolute watts is exported as one. Drop a file into `<data_dir>/virtual-routes/` and it is
a row of its **own list** — `w` on the home screen, or the *Workout* button beside *Real route* and *Virtual
route* — with the two numbers a workout has: how long it runs and the load it averages, under headings of their
own. The bin is on the row (the file is yours to drop); there is no pencil, because the editor draws routes and
a workout is not one.

**What comes with it** — all six in percent of the FTP in the rider's own settings, easiest first, so the same
file is the same workout for a rider whose threshold is not the one they were written on:

| File | Session |
| --- | --- |
| `09-easy-spin-20-min.erg` | 20 minutes from 45 % to 70 % and back — the day the legs are heavy |
| `10-sweet-spot-2-x-15.erg` | 2 x 15 min at 88 %, five minutes between them |
| `11-tempo-60-min.erg` | 40 min unbroken at 80 % |
| `12-threshold-3-x-10.erg` | 3 x 10 min at 100 %, four minutes between them |
| `13-over-unders-3-x-9.erg` | 3 x 9 min stepping between 105 % and 90 %, one minute at a time |
| `14-vo2-max-5-x-3.erg` | 5 x 3 min at 115 %, three minutes between them |

They are files like any other of yours: edit them, delete them, replace them. A deleted one comes back from
the settings (*Restore the shipped files*) — and nothing that is **there** is ever overwritten by that button,
because a file you edited is yours.

```text
[COURSE HEADER]
DESCRIPTION = 5 MINUTE TEST
MINUTES  WATTS
[END COURSE HEADER]
[COURSE DATA]
0.0  300
1.0  300
1.0  400
5.0  400
[END COURSE DATA]
```

**Two rules hold the whole format.** The time marks are **minutes in decimal** (`1.5` is one minute thirty),
and two marks on the *same* minute are a **step**: the load jumps at that instant — 300 W up to the minute,
400 W from it on, which is why `1.0` appears twice above. Between two marks with *different* minutes the load
**ramps** linearly: `0.0 300 / 5.0 400` is five minutes of ramp, not five minutes at 300 W.

**Watts or percent.** A file built on your FTP writes `MINUTES PERCENT` instead (the `.mrc` flavour), so its
numbers can only become watts with a threshold: the file's own header (`FTP = 220`) or `[rider] ftp_w` from
your config. A percent file with no FTP anywhere is **refused with the reason** rather than guessed at —
reading `85` as 85 watts instead of 85 % would make the workout four times harder than it was written. Extra
columns, tabs, `;` comments, Windows line endings and a `[COURSE TEXT]` block are all tolerated.

**Riding one is not riding a road.** The trainer is sent a **power target** instead of a slope, so there is no
gradient and nothing to shift: hold the load and the trainer holds you to it. The ride ends on the workout's
own clock rather than at a distance, the speed is still computed from your power through the same physics, and
the ride is recorded, gets a best time, a ghost and a history entry like any other — a 20-minute sweet-spot
workout and a 20-minute route are both rides.

Everything that only means something on a road is switched off while a workout is picked, and said plainly
rather than hidden: the **surface** and the **difficulty** are greyed out (its trainer is asked for a power, not
a slope, and there is no gradient to scale), and the **view** is the [graph](views/graph-view.md) — a load over
time has no place for a map and no road for the arcade, so that is the one view it is drawn in. The
[ride view](views/ride-view.md) puts the target in the telemetry row where a route has its gradient, draws the
prescription as its bottom strip in a **blue** wash (so the white ridden line reads on it), and the side column
says what the session is asking for now and what it changes to next. The route editor does not open a workout —
it draws routes, and a `.erg` is not one. In the picker a workout row is pictured by that same prescription
(filled, blue wash, amber edge) rather than by a gradient shape, and the picture above the foot — the one that
shows what the marker is standing on — is the same drawing at page width, with the workout's own line under
it. A **ride** on a workout is pictured the same way in the [ride list](views/history.md): the prescription
travels in the ride's own sidecar, written when the ride started, so a row still shows what that ride was ridden
to after the `.erg` has been edited or deleted. Rides recorded before the app kept the marks are still marked as
workouts and simply have no picture.

## Where routes come from, honestly

There is no download in the app. Routes are yours: exported from a ride you did outside,
planned in a tool that writes GPX or TCX, or written as a virtual route (and edited as a `.toml`). The app never
sends a route anywhere and never fetches one.
