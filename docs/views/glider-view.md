# Glider view

`v` cycles the views — or *Glider* on the home screen before the ride. A side-scroller: a glider at the left, hills
behind it, and every 250 m a gate to fly through.

<!-- screenshot: docs/views/screenshots/glider-view.png -->

## The wing is the rider's power

The idea was a Flappy-Bird view where "man muss genügend watt treten, damit der Vogel auf Höhe bleibt" — and the
one thing that had to change is the genre's own mechanic: Flappy Bird is played with **discrete taps**, and a
bike has no taps, it has **continuous power**. So the glider does not flap. It climbs while the rider is over the
target and sinks while he is under it:

```
height'  =  k · (watts / target(gradient) − 1)
```

* **exactly on the target** holds the height;
* **over it** climbs;
* **under it** sinks — coast, and the glider goes down.

That makes the view a second needle on the same dial the trainer is already turning, and a *useful* one: holding
the glider in the middle of the screen is holding the effort. The glider's nose tips with its climb rate, so the
effort is readable without reading a number.

## The target follows the gradient

| Where | What is needed |
| --- | --- |
| `[profile]`-wide default | 130 W on the flat |
| per percent of gradient | +20 W (uphill), −20 W (downhill) |
| floor | 60 W — a long descent is not a free pass out of the sky |

So a climb asks for more watts, which is exactly what the trainer asks for, and the two agree rather than
contradicting each other.

**Without a power meter** the cadence flies the glider (one turn ≈ 2.2 W, so 85 rpm ≈ 190 W). It is a guess, and
the corner says so: *"watts from the cadence - no power meter"*.

## The gates

A gate every **250 m** — one every twenty to forty seconds at riding speed: often enough to be a rhythm, rare
enough that a rider can look at the road between them. Each gate leaves an opening that wanders up and down the
picture, decided by a **hash of the gate's own number** and nothing else: the same ride meets the same gates,
gate 7 is in the same place whether it is reached in five minutes or in twenty, and no state has to be carried
for it.

## What a gate costs

**The streak — never the ride.** A gate met cleanly counts, a gate missed costs the streak (`MISSED` in the
corner for two seconds), and touching the ground or the sky is a stall, not a death: the glider stands on the
ground, the streak is gone, and the ride, the trainer and the recording are untouched. A *view* may not end a
ride, and a rider in the middle of an interval must not be thrown out of it by a game.

## In the corners

| Where | What |
| --- | --- |
| header band, middle | gates met in a row, and the best streak of this ride |
| header band, right | *MISSED*, for two seconds |
| bottom left | watts ridden against watts needed (green inside ±8 %) — and, under it, what those watts are |
| bottom right | distance and speed |
| whole picture | sky, two ranks of hills, the ground strip, and the gates coming |

The **header band** is taken *out* of the play area rather than drawn over it: the numbers have room to be read,
and no gate can reach the top edge or the numbers — and the openings keep a share of sky above themselves, so
the highest one is a gate and not a sliver against the edge. The glider is one shape — a triangle, its nose tipped
by how hard it is climbing — because the wing line it had read as a second, smaller glider at riding distance.

`PAUSED` goes across the sky when the ride is paused, and the flight stops with it.

## It works on both kinds of ride

A training profile and a file both have watts and a distance, which is all this view needs — on a profile the
gates fall every 250 m of the session, on a route every 250 m of the ride.
