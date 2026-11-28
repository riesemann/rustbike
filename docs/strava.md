# Strava

A finished ride can be **uploaded to Strava** from its own row in the ride list, and it can be given a
[picture of itself](card.md) to hang on the activity. Everything here is the one-time setup, the first
upload, and the things that are easy to trip over.

**The permission the app asks for is `activity:write` and nothing else.** No read scope, no athlete name, no
list of activities — so the app cannot read anything back from Strava, and that is on purpose (it shapes what
the app can and cannot do, see *What goes up, and what does not*).

## What goes up, and what does not

**Up:** the ride file the app wrote anyway (the TCX in `rides/`), under the activity name the box shows, with
the activity marked as **ridden on a trainer** and its *type* asked for as **`VirtualRide`** (`sport_type`).
The file's own `Sport="Biking"` would otherwise become a plain outdoor ride — which would be a lie about a
session that was ridden on a trainer. The type is one value, so it cannot be `VirtualRide` *and* `GravelRide`
at once: the surface (gravel, MTB) is what the activity's **name** carries.

**And it carries what was ridden.** The paused seconds of a ride — standing at the start line, a break in the
middle — stay in the journal and are left out of the file, so a Strava average is not diluted by a minute of
0 W: the track begins where the pedals turned, and the lap's time is the time that was ridden (see the
recording section of the [README](../README.md)).

**One honest caveat about that field.** Strava documents `sport_type` on the page *How to Upload an Activity* —
"Overrides type detected from file" — while the **reference** page for the same endpoint lists the parameters
without it. The two pages of Strava's own documentation disagree, so whether the live endpoint honours it is
**not verified here**: it shows on your next upload. If a ride still arrives as a plain outdoor *Ride*, nothing
is lost — set the type on the activity's own page (activity → pencil → *Sport*), and the row's **picture**
square is what opens that page for you.

**Not up, and not configurable:** the unit, a description, and the **visibility** (your account's own default
applies; the API cannot set it).

**And a ride the app drove never goes up at all.** A headless `--simulate`, or a window ride with no hardware
at all (`--no-ble`, with `--speed` or the demo), has nothing ridden on it — the speed is a flag and the power a
constant — so uploading it would put a lie of a training session on Strava under your name. Those rides are
marked as such in their sidecar (`RideMeta::simulated`), and their row offers **no** way up: where the upload
square would be there is a **lock**, on the manual square too if that is the one switched on, and its tooltip
says why. Everything else about such a ride works (it can be picked, exported, given a picture and deleted);
only Strava is shut. A ride ridden on a trainer is never marked this way.

**Nothing comes back.** The app holds no read permission, so it cannot show your name, list your activities or
ask "is this ride already up there?". That question is answered two other ways: by the **marker in the ride's
sidecar** (written only once Strava has confirmed the file became an activity) and by Strava's own answer
`duplicate` to the upload (see *Tips*).

## One-time setup

### 1. A Strava account, and a subscription

A Strava subscription is a **prerequisite for creating an API application** — that is Strava's rule, not this
app's. Nothing else is needed: a new application starts in **single-player mode**, where only your own Strava
account can authorise it, which is exactly what a personal uploader wants.

### 2. Create the application

Go to <https://www.strava.com/settings/api> and create an app. The form asks for a name, a category, a
website, a description (and optionally a club); fill those with whatever you like — this app never shows them.
**One field matters:**

    Authorization Callback Domain:  127.0.0.1

Strava's own guide puts it as *"change Authorization Callback Domain to localhost or any domain"* while you are
building — `127.0.0.1` is that. Strava checks the **domain**; the port comes from the app, so
`[strava] redirect_port` may be anything free. The browser comes back to
`http://127.0.0.1:<redirect_port>/callback`, and the app has to be listening there at that moment.

### 3. Put the two values into the config file

On the "My API Application" page you now have a **Client ID** and a **Client Secret**. They go into your own
config file — never into a commit, a note or a screenshot:

```toml
[strava]
enabled = true          # offer the API upload in the ride list
client_id = "123456"    # from your API application
client_secret = "…"     # the other half of the pair
redirect_port = 8731    # the local port the browser comes back to
```

The file is `~/.config/rustbike/config.toml` (or whatever `--config` names), and the app writes it as a
commented template on its first start. It holds a credential, so keep it to yourself: `chmod 600
~/.config/rustbike/config.toml`. A key you leave out falls back to its default — `enabled` defaults to `true`.

### 4. Nothing else — the first upload asks for the permission

There is no separate "connect" step to do by hand. Pressing *Upload* on a ride is what asks: a browser opens on
Strava's own page, you allow the upload, and the ride you pressed goes over on its own. The **token** the app
gets then lives in `strava-token.json` in the app's data directory (`~/.local/share/rustbike` on Linux — see
[Getting started](getting-started.md)), written `0600` at creation and renewed in place while an hour is left
on the access token (Strava's access tokens last six hours). **Deleting that one file is how you
disconnect.**

## The first upload, step by step

1. **Ride and finish a ride.** Only a *finished* ride is in the list — one that is still running has a journal
   and no record yet, so it is not listed at all (`cargo run -- --history` says what is).
2. **`h`** on the home screen opens the ride list. Every row ends in three squares — **upload**, **picture**,
   **delete** — each in a column of its own with the word over it. (With `[strava] enabled = false` the
   upload square gives way to the **manual** one: the two ways to Strava are alternatives.)
3. **Press the upload square.** A box names the ride in the row's own words and says what the activity will be
   called; answer *Upload*. Nothing is handed over before that answer.
4. **The first time, allow it in the browser.** The permission asked for is **`activity:write` and nothing
   else**. The app is listening on the callback port while that page is open; allow it and the upload you
   started continues by itself. If you decline, the app says so in its foot and nothing was uploaded.
5. **Watch the foot.** One line tells the whole story: *Uploading …*, then *<ride> is on Strava (activity …)*.
   Strava processes an upload **asynchronously** — the app polls `GET /uploads/{id}` until the file has become
   an activity, and the ride is marked **only then**. A failed or interrupted upload therefore leaves the ride
   exactly as it was and can simply be pressed again.
6. **The row wears a tick** from then on, greyed out where its upload button was. That is the end of the offer:
   a second upload of the same ride is exactly what the feature is not for.

## Uploading without an API application

You do not need any of the above to have your rides on Strava. The app draws the file, Strava takes it, and
the two meet in your browser:

1. **`h`** opens the ride list, and the row ends in three squares — with `[strava] enabled = false` the first
   one is the **manual** square (a file with an arrow in it) instead of the API upload.
2. **Press it.** The ride's own file appears in your file manager **selected**, and Strava's file uploader opens
   — `strava.com/upload/select`, the address Strava's own help names.
3. **Press *Choose files*** there — Strava's wording — and pick the file that is already highlighted in the file
   manager. Strava accepts **TCX, FIT and GPX** up to **25 MB** per file, and up to **15 files at once** for an
   account without a subscription (*"How Do I Bulk Upload Activities to Strava?"* on Strava's help site).

**What the app sends for it: nothing.** No request, no token, no permission — it opens a browser and shows a
file. It is the **fallback** for a rider without an API application, so it is shown when `[strava] enabled`
is **off** — the switch offers the API upload, and with it on the row carries that square instead.

**And what it therefore cannot say:** whether the ride arrived. There is no answer to read, so you will not
see a tick. What the app *does* write down is that **it** handed the file over, and when — a note in the
ride's own sidecar (`RideMeta::handed_over`), which is not a claim about Strava. The row then greys the
**manual** square out (nothing left to hand over) and leaves the **API** square pressable.

**The API upload afterwards does not settle it either** (measured 2026-11-08): a ride handed over here and
then sent through the API was answered with an activity id and **no** *duplicate* notice — so the app cannot
tell a fresh upload from one Strava already had. It does the next best thing: the upload's question names the
hand-over and its date, so a second copy is your decision and not an accident. If the upload does go through,
the row wears the tick and the hand-over note stays as a record of what happened.

So decide **before** you press, or read the question carefully: a ride goes up **either** by hand **or**
through the API.

## Tips

* **Two ways up, and the row offers one of them.** `[strava] enabled` decides which: on, the row's first
  square goes through the API and reports back; off, the **manual** square hands your file over and reports
  nothing. They are alternatives, not two buttons at once. A ride Strava already has greys its square out —
  press it and nothing happens.
* **Nothing is uploaded twice.** A ride with the tick offers no upload. If the ride is *already* on Strava —
  you put it up from the phone app, say — Strava answers **`duplicate`** and names the activity it kept. The
  app adds that number and marks the ride; nothing was created a second time. That check is **Strava's own**
  and it does not always fire: a ride that went up *by hand through the upload page* was **not** recognised
  as a duplicate on 2026-11-08 (see the section above), and the app's handling of the answer has so far only
  been tested against recorded answers, never seen live.
* **The settings page reports the connection** (`c` → *Strava*): the switch that offers the upload, the client
  id the app is registered as, and the state of the connection in three cases — *no API application yet*,
  *not connected - the first upload opens the browser*, and a bare *connected*. The client id, the secret and
  the token are **not** on that page, deliberately:
  [the settings page](views/settings-page.md).
* **The permission is a file, not a setting.** `strava-token.json` in the data directory, `0600`, renewed in
  place (Strava rotates the refresh token on every renewal, and the app writes the new one down at once).
  Backing up the data directory backs up the connection.
* **Rate limits are per application**, and they are Strava's: by default **200 requests / 15 minutes and 2,000
  a day**. One upload costs a handful of them — the status polls are two seconds apart and stop as soon as the
  activity is ready — so this app stays far below the limit.
* **The picture needs no Strava at all.** The API takes no media, so the app draws [a ride's card](card.md) as
  a PNG and you drag it onto the activity — the row's **picture** square writes it and shows it in your file
  manager, selected. **A ride that is already on Strava gets its page opened with it**: the square also opens
  the activity's edit page in your browser, which is the page the **Media** box sits on, so the file and the
  box are on screen together. Strava's own steps for the website are on that page.
* **If the activity shows as a plain *Ride*.** The app asks for **`VirtualRide`** (and marks the activity as
  ridden on a trainer) as it uploads, but the field it asks with is only documented on Strava's *How to Upload*
  page and not in their reference — see the caveat above. It can always be changed afterwards on the activity's
  own page, which the row's **picture** square opens.
* **The unit is not part of the upload.** The file carries plain metric values, and Strava displays them in the
  unit *your Strava account* is set to — while [the card](card.md) uses `[ui] units`. The two can disagree; a
  file cannot carry a unit.

## When it does not work

**[Troubleshooting → *Nothing arrives in Strava*](troubleshooting.md#nothing-arrives-in-strava)** is the list
of six things, in the order worth checking, each one paired with what the app says if it is that.

Two setup traps that are nobody's failure list, because they are not failures:

* **The browser never comes back.** The app has to be *listening* on `[strava] redirect_port` at that moment,
  and the **Authorization Callback Domain** in your API application has to be `127.0.0.1`. A port another
  program already holds is the usual reason the answer never arrives — change `redirect_port` and try again.
* **You allowed something, but uploads still say *not connected*.** The grant has to be the upload scope;
  deleting `strava-token.json` from the data directory and pressing upload again is the way to ask for it a
  second time.

## Where this is written up in the code

The README's *Uploading a ride to Strava* is the account for whoever reads the code: the endpoint shape, the
worker, and why "already uploaded?" cannot be asked. The
[configuration page](configuration.md#strava-uploading-a-ride) has the keys, and
[the history page](views/history.md) the row's squares.
