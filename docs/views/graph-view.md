# Graph view

`v` cycles the views — or *Graph* on the home screen before the ride. The ride's own numbers as lines over
time: the raw **power**, **heart rate** and **cadence**, with the **averaged power** drawn heaviest over them
and the span the raw watts stayed inside as a band behind it. On a **workout** ride the load the session asks
for is drawn over all of it as a dashed amber line.

<!-- screenshot: docs/views/screenshots/graph-view.png -->

## Four lines and a band

The three raw measurements are drawn **alike** — thin lines. The one heavy line is the **average of the
power** (over a **15-second** window), drawn last so nothing crosses over it; behind it lies a band in a
step-lighter background tone, which is the **span** the raw watts stayed inside over that same window.

| Line | Colour | Drawn as | Scaled to |
| --- | --- | --- | --- |
| Raw power | the app's amber | thin, like the other two | its own range, floor 100 W |
| **Averaged power** | the app's amber | **heavy (3 px), on top** | the same window as the raw power |
| Heart rate | the fault red | thin | its own range, floor 40 bpm |
| Cadence | a pale blue of its own | thin | its own range, floor 20 rpm |
| The band | a step lighter than the page | a wash **behind everything**, under the grid too | the raw watts' window |

Nothing is filled from the bottom: the band is a background rather than a block, so the two curves it
brackets stay readable inside it. The reading order is the *trend* first — the heavy average — and the raw
wiggle second, with the band saying how far the ride was swinging inside that average.

The window is **centred** on each sample rather than trailing it, because the picture is drawn from the whole
ride at once: a trailing window would drag the average a full window behind the surge a rider is watching
happen. At the two ends of the ride the window is cut short by the data that exists, and that is what keeps
the average following the live edge instead of lagging there.

## Every line is a soft curve

A polyline through one-second samples is a saw, so each line is rounded **through its own points** before it is
painted: a *monotone* cubic (Fritsch–Carlson), cut into short pieces. It goes **through** every value that was
ridden — the curve is a drawing of the data and not a fitted line beside it — and its slope is limited at every
point, so it can never swing above a peak or below a trough: what is drawn is only what was pedalled. The band's
two edges are rounded the same way — and **together**, through the same pieces, so the wash and the line that
stands in it cannot disagree about where a moment is (or come out at different lengths, which is a crash and was
one).

## On a workout, the prescription joins the picture

Riding an `.erg` workout, the load the session asks for is drawn as well — the **same amber the power is**,
but **dashed**, and on the **power's own scale**. The colour says *watts*; the dash says *asked for, not
ridden*; and one scale for both is the whole point, because "did I hold it" is read by comparing the two
lines, which two scales would make impossible. The target is measured against the ride's window together with
the ridden watts, so a block that was never reached is still on the picture instead of clipped off its top.

It comes from the workout's own **segments**, not from a once-a-second sampling of it: a **step** in the file
is drawn as the vertical step it is, and a ramp as its slope. The legend gains an entry of its own —
**Target 250 W** — with the value the session asks for at the end of the ride, and its mark is two dashes
rather than a line, because two amber lines that differ only in style would be a coin toss for whoever is
looking at them.

## The lines do not share a y axis

They cannot: watts, beats and turns are three different quantities, and one axis for all three would be a lie
about every one of them.

Each measurement is drawn to the window *it* has actually read — centred on that range, and no narrower than
its floor (100 W, 40 bpm, 20 rpm). So what a rider sees is each measurement's **own** movement, and the floor
is what keeps a steady line steady: without it, a constant 180 W would be drawn as its own sensor noise
stretched to the full height of the plot. The raw power, its average and the band all share the raw power's
window, so the three cannot drift apart.

The legend across the top is where the numbers live: each measurement's name and the value it is at **now**.
The small line in front of a name is that measurement's colour, so the legend and the plot are the same
things.

## A gap, never a line along zero

A value the ride never measured — no power meter on the trainer, no heart-rate belt — is a **dash** in the
legend and **no line** on the plot (and no band). A line drawn along zero would say something false about the
ride; a gap says *not measured*, which is the truth.

## Where the points come from

The samples are the **recorder's own** — the one owner of the ride's history, written at one hertz from the
moment the ride starts — so the picture grows with the ride and is the very data the TCX will carry. The time
axis is the ride's moving time (`[ui] view = "graph"` keeps the choice, like the other views).

## It works on both kinds of ride

A training profile and a route from a file both produce watts, a pulse and a cadence, which is all this view
needs: it draws no place and no road, so it is offered on either and skips nothing.

And a **workout** is drawn *only* here. A load prescribed over time has no place behind it for the map and no
road under it for the arcade, the glider or the distance line — so the graph is the one view a workout has, on
the home screen and in the ride alike. The other chips are shown and disabled with that as their reason rather
than hidden, and `v`/`a` in the ride say the same thing in the status line instead of doing nothing.

## In the corners

| Where | What |
| --- | --- |
| top, left to right | **Power 210 W**, **Heart 148 bpm**, **Cadence 92 rpm** — each with its line's colour — and, on a workout, **Target 250 W** with two dashes |
| under the plot | the ride's own clock, at round spans (15 s up to an hour) |
| the plot | a light rail every quarter of the height; the band, then the three thin raw lines, then the dashed prescription (on a workout), then the heavy average of the power over them all |

## It does not grow a wall

The view is handed whatever the middle of the window has left. A tall monitor gives it more than a thousand
pixels of height against about as much width, and a plot stretched into that is a slab read *up* instead of
along — which is what it looked like on a 1440 px screen. So the picture stops at **620 px** of height and the
pane's spare height is left as **air above and below it**: a taller window gives the same graph, not a taller
one. The **width is not capped** — the x axis is time, and more of it is more ride.
