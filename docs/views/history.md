<!-- screenshot: docs/views/screenshots/history.png -->

# History

`h` — on the route list or in the middle of a ride. One table of every ride the app has written,
newest first.

<!-- screenshot: docs/views/screenshots/history.png -->

**The table** uses the full width of the drawing area: a preview of the route's profile, the
name, the date, the distance, the moving time, the heart rate and the power. The heading row
stays put while the rows scroll, and the numbers are right-aligned so that a column can be read
down its lengths.

**Where the rows come from**: the rides directory, each row read from the ride's own files —
there is no second index anywhere that could disagree with what is on disk. The preview comes
from the built-in profile when the ride was one, otherwise from the ride's own recorded track
(read once, then kept).

**What you can do**

| Key / mouse | Does |
| --- | --- |
| `up` / `down` | move through the rows |
| click | pick a row |
| double click, `enter` | ride it again |
| the *Ride it again* button | the same, for the picked row |
| `esc` | back where you came from |

"Ride it again" asks on this page — *start now?* — and then starts the ride on the ride view.
A row picks the same route, not the same day: the ride starts from the beginning.

**Opened from the route list it can start a ride**, with the same box as the list itself
(*start now?*). **Opened during a ride it is read-only**: `enter` cannot mean "ride this one
instead" while a ride is running, so there the table is simply there to be read — `e` ends the
current ride first.
