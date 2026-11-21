# Arcade view

`a` — in a ride. It takes the map's place and gives it back: a floor of neon lines running out of a sunset
on the horizon, the way an 80s cabinet drew speed. Nothing about the ride changes while it is up — the same
route, the same gradient on the trainer, the same recording. `a` again brings the map back.

<!-- screenshot: docs/views/screenshots/arcade-view.png -->

```
    +---------+
    |    /\   |          <- the corner map: the whole route, and a dot where you are
    |   /  .  |
    +---------+
                       sun on the horizon
    ________________________|________________________   <- horizon
                            /\
                           /  \
        _ / 5 \ _         /    \        <- a sign every 5 km, growing as it comes
                         /      \
   _____________________/________\_____________________
   ^ floor lines: the nearer, the thicker and brighter

      ...and with a bend in the route, the whole picture follows it:

    _______________________|_________________________
                            \
                             \____
                                  \____            <- the road, its edges and its lanes
                                       \____          bend together; the sun has
                                            \____     travelled off towards the edge
   ______________________________________________\___
```

## The road follows your route

The road is not a straight wedge: it takes the course of the track you picked. Every four metres ahead the
view is told **how far the road lies to the side**, in metres, measured from the route's own coordinates —
so a bend in the route is a bend in the picture, and a route that runs straight ahead gives exactly the
wedge it always did.

Two things follow from that, and both are deliberate:

* **The camera is you.** "Straight ahead" means the direction *you* are travelling, measured over the same
  window the navigation view uses for its arrow. So the picture is the turn rather than a picture of a
  compass, and once you are round the bend and pointing along it, the road ahead is straight ahead again.
* **Everything on the floor bends with it** — the road's fill, its two bright edges, the lanes of the
  grid, the signs and the roadside shapes are all drawn through the same cross-sections, so nothing can
  disagree with the road it stands on. Only the floor *lines* stay level across the picture, however the
  road bends: they are the floor, and the rush of them is what reads as speed.

The road still ends exactly ten pixels below the horizon; on a bend that far end simply stands to the side,
which is what a corner looks like from the saddle. Where the track has a break in it (a route recorded in
two pieces, or the last metres past the end of the route) there is nothing left to measure, so the road
keeps the direction it had instead of leaping to whatever the next piece of the track is doing.

## The sun travels across the sky

The sun stands at the azimuth the ride **began** on, so it starts straight ahead — and then it is a place,
not a decoration of the middle.

Two things about how it moves:

* **The other way from the road.** A camera that turns right swings the *world* left, so a right-hand bend puts
  the road on the right of the picture and the sun on the left. (The road is drawn at `bearing − heading`, the
  sun at `azimuth − heading`; getting those two the same way round is the mistake to look for.)
* **It drifts, it does not sweep.** The arc it crosses is deliberately wide — 300° from one edge of the picture
  to the other — so a 30° bend moves it a tenth of the way across, not a quarter. Off the screen takes a turn
  of the better part of a half-circle, and when you have come round far enough it **re-enters from the other
  side**: the turn is measured the short way round, so passing the far side of the sky flips which edge it is
  off, instead of sliding back across the middle. That fold happens at 180°, always while the sun is off the
  picture — which is why the arc stops short of a half-circle either way.

Nothing is smoothed here on purpose — the sun moves with the metres, so a fast bend carries it quickly and a
gentle one lets it drift.

**And it rises and sets with the gradient.** The one thing about the sun that is not a place in the sky: a
climb pulls it down behind the horizon until only a sliver of it is left over the line, and a descent lifts it
clear of it, with air under the disc. It moves on the **same eased value the horizon walks with** (3 s time
constant), so the two can never disagree — on a climb the picture loses sky, and losing sky means the sun going
down in it. Below the line the sun is drawn as it is and the ground is painted over it: it is cut by the road's
own horizon, not by a clip of its own.

**The sunset's bars are bands on the sun, not holes through it.** They are drawn in the sun's own colour in
shadow, and every one of them is cut to the disc's **own curve** — a band of the full diameter stuck out of the
circle on its lower half, which was invisible while the sun was half set and became black blocks in the sky the
moment a descent lifted the whole disc clear of the line.

## The corner map

Top left, an arcade cabinet's little map of the level: **the whole ride's route** with a dot where you are on
it, and nothing else.

* The whole route, **north-up** — the same ride looks the same every time it is ridden, and what the corner map
  is read for is the shape of the ride and how much of it is left, not which way the handlebars point. The dot
  only moves as you do.
* **What is behind and what is ahead**, in the line itself: the part already ridden is drawn in the sign's amber,
  the rest dim, and the two meet under the dot. That is also what fills the plate where the route leaves
  a corner of its own box empty — the shape says where you are going, the colour says how far you have come. The
  split is measured by **distance along the route**, not by the nearest track point: an out-and-back ride passes
  the same place twice, and there the nearest point is the wrong one. **The amber is laid over the whole track
  and is 25 % transparent** ([the ride view](ride-view.md) has the full picture): on a route that comes back
  down its own street the way home is the same line, and with the route showing through the rider reads that he
  is riding *over* his own track instead of one of the two colours owning the street.
* The plate keeps the **route's own proportions**: a long straight ride is a long thin plate, not a squashed
  square. It is drawn before the scanlines, so the bars of the screen run across it — it belongs to the picture
  and not to the glass in front of it.
* It is drawn where there is a **shape** to draw. A built-in session's generated line runs across fields that
  mean nothing, so that ride gets no corner map — the same rule that disables its *Map* chip.

## The floor runs on metres, not on a clock

The lines are **bolted to the ground every 2.5 m**: what the view draws is where those lines are, given how
far the ride has come. That one decision is the whole effect and the reason it is honest:

* pedalling harder makes the floor rush, because the metres go by faster;
* standing still freezes it — an animation of its own would keep scrolling while the rider stopped, which
  is a lie a rider notices within a second;
* pausing leaves the picture where it is, with `PAUSED` across the sky.

**The horizon walks with the gradient**: a climb lifts it (more road, less sky), a descent drops it, at most
a tenth of the picture either way. It is eased over a few seconds rather than following the gradient
instantly — a route's gradient wobbles, and a camera that snapped with it would make a rider seasick. Since
the whole picture is built from the horizon's own place, the floor, the road and the signs all move with it
and stay in agreement.

The road's two edges meet **ten pixels below** the horizon — on the line itself the road reads as a triangle
glued to the sky, and at two pixels it still touched the horizon's own glow. That point is not placed by hand:
it is the distance whose projection lands exactly there (`ground_h * NEAR_M / ROAD_VANISHING_DROP`, ten
pixels), so the edges keep their slope and stay on the same projection as the floor and the signs. On a road
that runs straight ahead the floor's lanes run into that same point; on a bend the edges *and* the lanes are
drawn through the cross-sections the road itself is drawn from, so the grid bends with it.

The perspective is one projection used for everything — the road's edges, the lines, the signs: a point
`z` metres ahead stands `near / z` of the way from the horizon down to the near edge of the ground, where
`near` (3 m) is the distance that bottom edge stands for. Because there is one projection, the road, the
floor and the signs can never disagree about where the ground is.

## Shapes at the roadside

Abstract neon wireframes drive past beside the road: a triangle, a diamond, a circle and a cross, in the
road's own cyan and two colours that are only ever used beside it. They are laid out like the floor lines —
a slot bolted to the road every 25 m — and a cheap hash of the slot decides whether it carries a shape, which
outline and which side. So the road is not a picket fence, the same stretch of road holds the same shapes on
every ride, and moving a metre moves all of them: that is what makes them drive past rather than float. They
are drawn from the road's own far end inwards (a shape past it would stand above the road, in the sky), and
thinned by distance, so a far one is a hint of light rather than a wire frame.

**A triangle is a gate.** That one slot carries the same outline on **both** sides of the road at the same
distance, and the left-hand one is drawn **mirrored** about the vertical axis, so its base reaches towards the
road like the right-hand one's does. Two halves appear together, pass together, and the rider rides between
them — where one triangle alone used to lean whichever way its side happened to fall.

## The sign every five kilometres

Every five kilometres a **sign with that kilometre on it** stands on the road, in the shape the request drew
— `_ / 5 \ _`: a dark plate with the number on it, a stroke leaning away on each side, and a tick under
each stroke.

It is a **gantry**: twelve metres wide and seven high, which is what makes it visible while it is still far
away. A three-metre plaque was a sub-pixel dot at that distance, and a rider never saw it — the honest fix
was a bigger sign, not a bigger cheat. Nine hundred metres out it is about nine pixels of amber plate at the
horizon; it grows as it comes, is readable in the last hundred metres, and passes out of the frame under the
rider's feet. For the first two hundred metres after a mark its number is also **announced across the sky**,
because by the time the eye finds the plate it is already under the wheels. The first mark is the **fifth**
kilometre: a ride starts *on* zero, and "0 km" announced at the start would be a mark nobody met.

The number on the sign is the **mark being reached** — `5`, `10`, `15` — not the distance ridden, and the
next sign is the next whole multiple of five kilometres ahead: the moment one is reached, it is the next
one that is counted. The middle of the bottom edge says how far away it is, so the number is never a
surprise when it arrives.

## What it says in the corners

| Where | What |
| --- | --- |
| bottom left | the distance ridden, and the gradient being ridden |
| bottom middle | how far to the next sign, in km with one decimal |
| bottom right | the speed |
| whole picture | fine dark bars (scanlines), so a screenshot of it reads as a screen |

The three readouts share one line, and that line sits a good way **above the bottom edge**: on the road's
own tarmac the numbers read as part of the picture, and a rider cannot tell them from the lines running
under them.

The telemetry bar and the profile strip are untouched: the arcade view replaces the *map* and nothing else,
so the ride's own numbers are where they always are.

## Choosing it

`a` in a ride, `v` to cycle the views, or on the home screen before the ride — the *View* row there is where
it is normally decided ([home-screen.md](home-screen.md)). The choice is kept in `[ui] view`, so the next
ride opens in the view this one was watched in.

**The map needs a place behind the route**, so a ride on a built-in session cannot use it: the chip is shown
and disabled, and the ride falls back to *Distance*. That rule lives in one place
(`View::for_ride`), so the home screen and the ride cannot disagree about it.

## It works on both kinds of ride

A training profile has no place behind it and a file does, but both have a distance — which is all this view
needs. On a profile it is the natural companion to the distance bar it replaces; on a route it is the other
way of watching the same ride go by.

The one visible difference: a profile's generated line runs **dead straight**, so there is no bend to draw
and no turn for the sun to travel — that is the route, not a limitation of the view.
