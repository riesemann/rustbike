# History

`h` — on the home screen or in the middle of a ride. One table of every ride the app has written,
newest first.

<!-- screenshot: docs/views/screenshots/history.png -->

**The table** uses the full width of the drawing area: a preview of the route's profile, the
name, the date, the distance, the moving time, the heart rate and the power. The heading row
stays put while the rows scroll, and the numbers are right-aligned so that a column can be read
down its lengths.

Above it, and hanging a few pixels above the line the table stands on, a line in the foot's own size
counts them at the **right** end: *3 rides — 84.2 km in total*. It is a caption for the table, not a second
heading — beside the title it took the width the numbers below are read against.

This is the reference the two route pickers are drawn by: the drawing itself lives in
`src/ui/table.rs` and all three lists use it, so a column cannot line up here and not there. What a
list decides is its own columns and what each row carries — see [route-picker.md](route-picker.md).

**Where the rows come from**: the rides directory, each row read from the ride's own files —
there is no second index anywhere that could disagree with what is on disk. The preview comes
from the built-in profile when the ride was one, otherwise from the ride's own recorded track
(read once, then kept).

**What you can do**

| Key / mouse | Does |
| --- | --- |
| `up` / `down` | move through the rows |
| click | pick a row |
| double click, `enter` | take that route |
| the *Choose* button | the same, for the row the cursor is on |
| `esc` | back where you came from |

**A picked row is a route, not a ride.** It hands the route over to the home screen, which names it —
`Start ride` there is what begins it — at once, and only while the hardware is in. So the ride list is the third
way to a route, beside the two pickers, and picking a route and starting one are the same two steps
wherever the route came from. A row picks the same route, not the same day: the ride starts from the
beginning.

**Opened from the home screen** it can take a route (that is what its *Choose* button is for) and the
picked route survives `esc`/`h`: leaving the list just means "not yet". **Opened during a ride it is
read-only**: `enter` cannot mean "ride this one instead" while a ride is running, so there the table
is simply there to be read — `e` ends the current ride first.
