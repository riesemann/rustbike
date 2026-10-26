# Arcade view

`a` — in a ride. It takes the map's place and gives it back: a floor of neon lines running out of a sunset
on the horizon, the way an 80s cabinet drew speed. Nothing about the ride changes while it is up — the same
route, the same gradient on the trainer, the same recording. `a` again brings the map back.

<!-- screenshot: docs/views/screenshots/arcade-view.png -->

```
                       sun on the horizon
    ________________________|________________________   <- horizon
                            /\
                           /  \
        _ / 5 \ _         /    \        <- a sign every 5 km, growing as it comes
                         /      \
   _____________________/________\_____________________
   ^ floor lines: the nearer, the thicker and brighter
```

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
glued to the sky, and at two pixels it still touched the horizon's own glow. That point is not placed by hand: it is the distance whose projection lands exactly there
(`ground_h * NEAR_M / 2`), so the edges keep their slope and stay on the same projection as the floor and the
signs. The floor's lanes hang from the same point.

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
