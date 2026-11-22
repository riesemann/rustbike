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

**A workout ride says so — and it says so with its picture, not with a colour.** A ride on an `.erg` file was
not a road, so what marks it is the shape in its picture: the prescription it was ridden to, where a route ride
has its gradients. The **name** was written in the app's amber for a while and that was taken back out: the
picked row *is* the amber plate, so an amber name on it was yellow on yellow. For the one case a picture cannot
cover — a ride whose prescription is not in its files, because it was recorded before the app kept one — the row
says what it was in its own tip on the hover.

**A workout ride's picture is its own prescription.** A route's picture is its gradients — from the session's
definition, or read back out of the ride's own TCX. A workout has no gradients, so the same picture the strip
under the ride draws stands in its row: the prescribed load as a filled shape, blue wash under the amber edge.
The marks come out of the ride's **own sidecar** (`RideMeta::prescription`, written when the ride started),
because the `.erg` in the routes folder may have been edited or deleted by the time the archive is opened — and
a file edited afterwards would put today's prescription on a ride ridden to another one. A ride recorded before
the app kept the marks wears the flag and has no picture: it says so in its tip, and there is nothing else to
show.

**Picking a row is picking what the ride was.** A ride that was a workout becomes that workout **again** — the
prescription out of the ride's own files, so the home screen shows the prescription picture and the ride is a
workout ride, exactly as if the `.erg` had been picked — and every other ride its recorded track. Only a workout
whose files kept no prescription falls back to the track, and the foot of the home screen says why.

**What you can do**

| Key / mouse | Does |
| --- | --- |
| `up` / `down` | move through the rows |
| click | pick a row |
| double click, `enter` | take that route over to the home screen — a ride that was a **workout** is taken over as that workout again |
| the *Choose* button | the same, for the row the cursor is on |
| the row's own **upload** square | upload that ride to Strava — it asks first (a ride the app drove wears a **lock** instead, and does nothing) |
| the row's own **manual** square | show that ride's file in the file manager and open Strava's upload page |
| the row's own **picture** square | draw that ride's card, show it in the file manager — and open the activity on Strava where the ride already has one |
| the row's own **delete** square | delete that ride — it asks first |
| `esc` | back where you came from |

**A picked row is a route, not a ride.** It hands the route over to the home screen, which names it —
`Start ride` there is what begins it — at once, and only while the hardware is in. So the ride list is the third
way to a route, beside the two pickers, and picking a route and starting one are the same two steps
wherever the route came from. A row picks the same route, not the same day: the ride starts from the
beginning.

**Every row ends in three squares** — an **upload**, a **picture** and a **delete** (with `[strava] enabled = false`
the upload gives way to the **manual** hand-off, the two being alternatives),
each in a column of its
own, with the heading above it saying which is which. Each is one pictogram and nothing else: a word beside
it made the row's own button heavier than the row it belongs to, so what it does is in its **tooltip**.
**None of them has a keyboard shortcut**: the things that act on a single row are pressed on that row.

**A ride can be uploaded to Strava from here**, on the row the cursor is on, with the row's own upload
square. It is asked before it is done, and the box names the ride in the row's own words and says what the
activity will be called. Once Strava has it, that square wears a **tick** and is greyed out — that is the end
of the offer, because a second upload of the same ride is exactly what the button is not for — and while a
ride is on its way the square is greyed too.

**A ride the app drove never goes up at all.** One from a headless `--simulate`, or from a window ride with no
hardware (`--no-ble`, `--speed`), has nothing ridden on it, so it is marked as such in its own sidecar
(`RideMeta::simulated`) and its square wears a **lock** — the cloud, or the manual file, greyed out and not
pressable, with the reason in its tooltip. The lock is not the upload's grey: a greyed cloud beside a tick
means *done*, and this means *never*. Everything else about such a ride works here — it can be picked,
exported, given a picture and deleted; only Strava is shut.

Uploading is the only thing this app asks Strava for permission to do, and it asks for it **once**: the
first upload with no token behind it puts up a box offering to connect, a browser opens on Strava's own
page, and what comes back is a token that stays on this machine (`<data_dir>/strava-token.json`, readable
by you alone). The upload itself is a request in the background — the list can be closed and a ride started
while it runs — and the row is marked as uploaded only when Strava has confirmed the file became an
activity, so an upload that fails leaves the ride exactly as it was and can simply be done again. See
[Configuration](../configuration.md#strava-uploading-a-ride) for the two values you have to enter yourself.

**A ride can also go to Strava without the API**, with the **manual** square beside the upload: the ride's own
TCX — exactly the file the API would have sent — appears in the file manager **selected**, and Strava's own
file uploader opens (`strava.com/upload/select`). You then press *Choose files* there and pick the file that
is already highlighted. **This is the way for somebody with no API application at all**, so it is the fallback
and is shown when `[strava] enabled` is **off**; with the API upload on, the row carries that square instead.
Like the picture it **asks nothing** — no request is made — and like
the picture it is greyed out once Strava has the ride. It does write one note into the ride's own sidecar
(`RideMeta::handed_over`): *that the app showed the file and opened the page*, never that the ride arrived.
The manual square then greys out; the API square stays pressable, because the app cannot know whether the
rider finished in the browser. **What it cannot do is tell you whether the ride arrived**: there is no answer
to read, so the row wears no tick. And the API upload afterwards is no answer either — measured 2026-11-08, it
was answered with an activity id and no *duplicate*, so whether Strava made a second copy is invisible from
here. Its question therefore names the hand-over and its date first. See [Strava](../strava.md) for the steps.

**The picture of a ride is drawn from the row too**, with the square between the two: it writes the card
(see [A ride's card](../card.md)) into the export folder and shows it in the file manager, **selected**, so the
next gesture is a drag onto the activity on Strava — which is the only way a picture gets there, because the
API takes no media. **Where the ride is already on Strava, the page comes with it**: the activity's own edit
page opens in the browser, so the selected file and the **Media** box it belongs in are on screen at the same
moment. That happens only for a ride Strava answered an upload with — a ride it has not seen has no page of its
own, and the square stays what it was. Unlike its two neighbours it **asks nothing**: nothing is changed,
nothing is uploaded (a browser is a window, not a request), and the card is written from the ride's own files.
And unlike the upload it needs no Strava and no account at all — it is offered before an upload as much as
after one.

**A ride can be deleted here**, on the row the cursor is on, with the row's own delete square.
It is asked before it is done: the box names the ride in the row's own words
(`2026-10-24 10:49 · Falkenstein - 14.7 km`) and says what goes, and *Keep* or `escape` leaves every file
where it is. Answering *Delete* removes **the whole ride** — its `.tcx`, its `.meta.json` and the `.jsonl`
it was written through — because one ride is three files and a rider who deletes a ride means the ride. The
sidecar goes last (it *is* the index this list is read from), so a deletion that fails half-way leaves a
ride that is still listed; the list is then read again, and the marker stays where you were, so "that one
too" is not a hunt through the list every time. This exists on the page you open from the home screen
only — see the last paragraph.

**Opened from the home screen** it can take a route (that is what its *Choose* button is for), upload one,
hand one over by hand and delete one, and the picked route survives `esc`/`h`: leaving the list just means "not yet". **Opened
during a ride it is read-only**: `enter` cannot mean "ride this one instead" while a ride is running, so
there the table is simply there to be read — `e` ends the current ride first. Its rows carry **neither
square** there: `d` is the resistance while riding, a question would pull the window back out of the compact
HUD, and the archive is not the ride's to change.
