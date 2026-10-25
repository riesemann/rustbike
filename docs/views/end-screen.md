<!-- screenshot: docs/views/screenshots/end-screen.png -->

# The end of a ride

Two ways there: the ride reaches the finish line, or `e` ends it where you are.

<!-- screenshot: docs/views/screenshots/end-screen.png -->

**First the question.** Either way, the app asks before it writes: *Save ride?* — `OK` at the
left (keep it), the way out at the right (discard it). A ride that is not kept is not written as
a finished ride; what stays behind is its raw journal, so nothing is lost silently but nothing is
finished either.

**Then the end screen** replaces the map, because nothing is moving any more and this is what a
rider wants to read:

* what was ridden: distance, moving time, average and maximum power, average and maximum heart
  rate;
* the best-time comparison, when the archive has a ride on this route — did you beat it, and by
  how much;
* two buttons: **Export** writes the ride to `[paths] export_dir`, **History** opens the table
  ([history.md](history.md));
* and the file it was written to, named in the footer.

**Onwards** — both of these work without leaving the window:

| Key | Does |
| --- | --- |
| `b` | back to the route list |
| `space` | straight into a new ride, with a fresh ride file |

The `FINISHED` banner belongs to this moment too: when a ride reaches the end of its route on
its own, it says what happened — and the finished file it went to — before the end screen takes
over.
