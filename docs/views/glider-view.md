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
enough that a rider can look at the road between them.

**The road before the first gate has speed lines.** A rider who has just started has nothing to aim at — the
gates are a kilometre out, the numbers are in the corner — so the opening stretch shows a few pale **streaks**
that scroll past at the ride's own speed (they stand in the road like the gates do, so a metre is a pixel and a
streak that passed passed because he rode it), longer and brighter the faster he goes.

They belong to that stretch and **end with it**: the last streak stands some way short of the first gate, so the
layer has an end in the road rather than a switch in the code. The first gate coming in from the right is what
starts their exit — streak after streak scrolling off the left rim until none is left — instead of the whole
opening stretch disappearing on the frame the gate appears.

**And they are a corridor into the first gate.** The lines form a band centred on that gate's opening: wide where
the stretch begins and narrowing to *exactly the opening's height* by the time the gate is reached, with the
individual lines scattered inside it. So there is something to aim **between** — a rider who keeps the lines
around him is keeping the aim, and he can see how much he still has to climb by how much the band is still
leaning. The scatter is kept where it is harmless: at the start, where a kilometre is still room to correct.
The lines are also **paler than the gates** they lead to (and palest at a crawl), because a hint that wins over
the thing it points at is not a hint. The **first** gate stands five spacings out (**1 250 m**),
because a picture is about a kilometre of road wide: at 250 m it would hang in the *middle* of the picture the
moment a ride began, and the view would open with three or four gates already there, a game that is already
running. So a ride starts with an **empty** picture and every gate arrives the way the others do — from the right
rim, fading in. The figure is a constant and not a share of the width, because the layout is what the ride is
measured against: a gate is judged when the distance passes it, and gates that moved with the window would be a
gift to one rider and a loss to the next. Each gate leaves an opening that wanders up and down the
picture, decided by a **hash of the gate's own number** and nothing else: the same ride meets the same gates,
gate 7 is in the same place whether it is reached in five minutes or in twenty, and no state has to be carried
for it.

**A gate says what it was, and stays until it is gone.** Its edge is the cabinet's cyan while it is still to
come, **green** once the rider has flown through it and **red** if he missed it — the verdict is in the colour,
so the last gate is read without reading a number, and the body of a passed gate is tinted with it. And it does
not vanish at the moment it is passed: it is drawn **behind** the glider, as long as any of it is on the picture,
and **fades out on its way to the left rim** — full at the glider's column, nothing once its last pixel has left
by the edge. Blinking out right where the answer was earned threw away the only feedback this view has. The
verdicts of the gates still in view are kept for it (a dozen of them: how many that is depends on the window's
width, since a pixel is a metre).

**And it comes in the same way.** A gate is drawn from the moment its leading edge crosses the **right** rim, and
comes up to full strength over a short stretch of road (40 px of it, against the several hundred a gate takes to
leave) — arriving is news, leaving is old news. It used to be dropped until more than half of it was already
inside the picture, so a gate appeared as a hard edge about half its own width in. The rule at both ends is one:
**a gate is drawn exactly while some of it is inside the picture**, and its strength is what fades.

Which gates a frame draws therefore comes from **the picture's own rims** — the road it covers, one gate either
side — and not from a count of gates. A count is a distance: with four gates ahead drawn by number, a gate joined
the drawing only when the rider was close enough for the counter, and on a window wider than that distance (about
1 000 m here) it joined it standing well inside the picture, its fade long over — so it appeared at full
strength, half-way up the screen. The count had been chosen for a narrow window; the rims are right for all of
them.

## What a gate costs

**The streak — never the ride.** A gate met cleanly counts (and its gate turns green behind you), a gate missed
costs the streak (its gate turns red), and touching the ground or the sky is a stall, not a death: the glider
stands on the ground, the streak is gone, and the ride, the trainer and the recording are untouched. A *view* may
not end a ride, and a rider in the middle of an interval must not be thrown out of it by a game.

**The corner says which of the two it was**, for two seconds: *MISSED* for a gate flown past outside its opening,
*STALLED* for the ground or the ceiling. It used to say *MISSED* for both, which told a rider who had not pedalled
yet that he had missed a gate a kilometre out — one that was not even in the picture.

## In the corners

| Where | What |
| --- | --- |
| header band, middle | gates met in a row, and the best streak of this ride |
| header band, right | *MISSED* (a gate) or *STALLED* (the ground or the sky), for two seconds |
| bottom left | watts ridden against watts needed (green inside ±8 %) — and, under it, what those watts are |
| bottom right | distance and speed |
| whole picture | sky, two ranks of hills, the ground strip, and the gates — the ones coming in cyan, the ones just passed in green (met) or red (missed), fading away behind |

The **header band** is taken *out* of the play area rather than drawn over it: the numbers have room to be read,
and no gate can reach the top edge or the numbers — and the openings keep a share of sky above themselves, so
the highest one is a gate and not a sliver against the edge. The glider is one shape — a triangle, its nose tipped
by how hard it is climbing — because the wing line it had read as a second, smaller glider at riding distance.

`PAUSED` goes across the sky when the ride is paused, and the flight stops with it.

## It works on both kinds of ride

A training profile and a file both have watts and a distance, which is all this view needs — on a profile the
gates fall every 250 m of the session, on a route every 250 m of the ride.
