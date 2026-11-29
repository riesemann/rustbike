# A ride's card

Every ride in the archive can have a **picture of itself**: the mark, the ride's numbers and the route's own
profile, drawn by the app as a PNG. It is written beside the ride's export, and you hang it on the activity on
Strava **by hand**.

**The quick way:** the **picture square** in the ride's row (`h` for the ride list) writes the card and shows
it in your file manager, **selected** — so the next gesture is a drag onto the activity. It needs no Strava and
no account, and it asks nothing: nothing is changed and nothing leaves the machine. **Where the ride is already
on Strava** the same square also opens the activity's own edit page in your browser, so the file and the
**Media** box it goes into are in front of you at once; a ride Strava has not seen has no page to open, and
only the file manager appears. (Uploading a ride at all — the API application, the permission, the first
upload — is [Strava](strava.md).)

    cargo run -- --card ride-1794074007

That prints the path it wrote. The ride may be named by its stem or by any of its three files
(`….meta.json`, `….tcx`, `….jsonl`); the picture always lands in the export directory
(`[paths] export_dir`, else `<data_dir>/exports`) under the ride's own name.

## Why it is drawn here and not uploaded

**Strava's API cannot take a picture.** `POST /api/v3/uploads` carries the activity file and nothing else, and
[media is not in the public API at all](https://developers.strava.com/docs/reference/) — the developer
community's own answer is *"Uploading media is not available to vanilla developers"*, and an image linked from
the activity's description is not rendered either (*"The activity description is plain text"*, that same
thread). The programs that do attach pictures through Strava's API — Zwift, Rouvy — use the **partner** API,
which an application registered on the public page does not get.

So the app draws the picture and you drag it onto the activity in Strava's web interface: one file, one
gesture, and nothing the app has to be trusted with. The upload itself never mentions it, and no request is
made to Strava for it — the card is written from the ride's own files, offline.

## What is on it

* the **mark** (`assets/logo-on-dark.png`, the same artwork as the home screen), top left;
* the route's name and the ride's start, top right — a long name is set smaller until it fits, rather than
  running into the mark;
* six numbers, in the units the config asks for: distance, time, climbed, average power, maximum power,
  average heart rate. A ride without a strap has no average there, and the cell says so with a dash rather
  than a zero;
* the **route's profile**, the width of the card: one column per 180th of the ridden distance, as high as the
  elevation the ride's samples carried, coloured by the gradient with the same ramp the ride list's strip uses
  (green flat → yellow → red at the steepness where `[profile] steep_max_pct` says "steep"), with the ride's
  lowest ground as the floor and the distance axis under it. The caption beside it names the ground the route
  covered.

On a **workout** ride there is no road behind the ride, so the plot draws the session's **prescription**
instead: the load over time, the same **amber edge over the blue wash** a workout already wears in the ride
list's row and in its preview — the card and the list cannot show two different workouts. Under it stands the
workout's own clock instead of a distance, and the caption beside "workout" is the peak the session asks for.
A workout recorded *before* the sidecar kept its marks has no prescription in it, and keeps the honest fallback
below.

A ride whose samples carry no elevation at all gets the ride list's **strip** instead — the gradients around
their own level line — because that is the honest picture of what is known, and a flat line would claim a flat
route.

## Where the numbers come from

From the ride's own files, nothing is recomputed: the numbers from the sidecar, the profile from the journal
the ride was recorded through. The units are `[ui] units`'s, so the picture and the screens say the same thing
about the same ride — and a card is written **only** from a finished ride, the way the list is.

## Getting it onto the activity

Strava's own steps for the website — from their support article *"How do I Add Videos and Photos to my
Activity?"*: open the activity, pick the **pencil** (Edit Activity), and in the **Media** box at the bottom
either choose the file or **drag it in** — then *Save* in the top right. There is no way to fill that box from
outside the browser, so the drag (or the file dialog) is the last gesture whatever the app does, and what the
app does is make the file easy to grab.

## When it is written

* whenever you ask for it: the **picture square in the ride's row**, or `--card <ride>`, which needs no window
  at all — that is also how you look the picture over **before** anything is uploaded;
* after an upload that Strava accepted (or answered as `duplicate`), the card is drawn and the line in the
  foot names the file. That is best effort: an upload that worked is not undone by a card that did not — the
  line then says *the picture could not be drawn* and the reason goes to the terminal the app was started
  from.

The card is a picture of a ride, not of a person: no name, no weight, nothing that is not already in the file
the upload sends.
