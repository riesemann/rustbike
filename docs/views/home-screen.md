# Home screen (the start screen)

The first screen, and the only one that is not a ride: `cargo run`.

<!-- screenshot: docs/views/screenshots/home-screen.png -->

It is the front end of a session, in the order a ride is set up in: **pick a route, pick the surface
and the view, start**.

**What is on it**

* **The mark** — the project's mark heads the **connection column on the right**, drawn there **in place of a
  printed name**: the wordmark is *in* the picture, so a label under it would say "rustbike" twice, and the
  line that used to sit under the name is gone with it. It is the **dark-background** file out of `assets/` —
  its wordmark and its radio wave are white, which is right on this screen's navy — and the printed title
  comes back only as the fallback for a picture that will not decode. It stood over the form until a Mac with
  a small monitor showed that the form needs that height more than the picture does; a gap under it keeps the
  connection from reading as its caption.
* **The ways to a route**, side by side under *Route*: **Real route** (`r`), **Virtual route** (`v`) and
  **Workout** (`w`), each of which opens a picker of its own ([route-picker.md](route-picker.md)), and
  **History** (`h`) — the ride list, where a row that is picked **becomes the route** you are about
  to ride ([history.md](history.md)). A route already ridden is a route you can pick up again, so the
  list belongs with the others. None of them rides anything by itself: each hands its route
  back here, and *Start ride* is the one place a ride begins.
  **The workouts have a list of their own** rather than a row among the sessions: a `.erg` is not a shape to
  ride for its metres but a prescription to hold for its minutes, and a rider looking for one is not looking
  for a road. Its rows carry the two numbers a workout has — how long it runs, the load it averages — where a
  route's row has a distance and a climb.
* **Route** — what was picked, as one line in **white** with **its own picture** in front of it: the same plate
  the row carries in the picker, drawn by the same job — a route brings its gradient shape, a **workout its
  prescription** (the filled shape the strip under the ride draws) — then the name, the distance and the metres
  climbed, all a gap above the buttons that change the route. A name says which route; the picture says what it
  is. Only a thing with **no** picture at all (a file that cannot be read back) falls back to the small triangle
  the line always had (the colour of the chosen surface chip, so "this is the one" is one colour on the whole
  screen). Until something is picked the line says so in the weak grey of a field label, and *Start ride* is not
  enabled.
* **The connection column on the right** — the hardware in a panel of its own, **one row per device**, and
  **350 points wide** before *Text size*: wide enough that a row carrying a name, a state and an address stays
  one line, because a wrapped row is a taller column — and a taller column is what pushes the page's own
  controls out of sight on a small screen. The mark of the app stands at its top.
  *Trainer*, *Heart-rate strap*, *Shifter* (the pucks, or your remote, by the name the kernel gives it),
  and *Fan* when one is assigned — the row says what it is doing (`WoFan2 · running at 40 %`) or, in red,
  why it cannot be reached. A fan is a row and never a step of the handshake: it cannot hold a ride up
  ([Configuration](../configuration.md#fan-a-fan-that-follows-the-watts)).
  Each carries a **mark that stays**: a hollow ring while it is still waiting, a green tick once it is in,
  and a **red cross** for a device that was in and went away — the row then keeps the device's name,
  because which one went is the first thing a rider wants to know.
  The trainer's tick means **the ride can use it**: the trainer reported in *and* the slope was accepted,
  so the last leg of the handshake is that tick rather than a row of its own (there used to be a fourth
  row, *Slope sent to the trainer*). While the trainer is talking but has not handed control over yet, the
  panel says so in one grey line — the one state that would otherwise be an empty ring with no
  explanation. The device's name is part of the row (`Trainer: KICKR CORE 4711`), so there is no
  separate summary line to read, and `READY - GO!` appears when the slope has been accepted.
  The column is the app's *state* and not part of the form a ride is set up in: it stands there from the
  first frame, saying *nothing connected yet* until it has something to report.
  **A trainer with nobody on the bike is allowed to be quiet.** A KICKR stops streaming after a couple of
  minutes standing still, and that is not a fault while this screen is up (the app tells the radio that no
  ride is being ridden): waiting after `READY - GO!` used to end the connection after a few minutes
  (`connection ended - trainer …: no data after 136 packets`). Silence counts again the moment the ride
  begins — that is when a quiet trainer *is* the fault it looks like — and a link that really goes is
  reported either way. The same holds for the first moments of a ride: a trainer this ride has not heard
  from **at all** cannot be called silent, so mounting the bike (and the pedal stroke that wakes the
  trainer) is not a race against the timeout.
  **If the connection still ends** — the link goes, the radio says so, the app is closed and reopened —
  the rows go back to waiting, the fault is written under them (`connection ended: …`), and this screen
  lets go of the session: the button reads *Connect* again, and no ride can be started on a session that
  is already over.
  **After a ride** the connection is handed back to this screen (see *The foot* above), and with it the
  remote: its row keeps its tick, because a handlebar remote is not a Bluetooth device of the session —
  without that it read *not connected* after every ride while the remote went on shifting.
  With `--no-ble` it says *simulated ride at N km/h — no Bluetooth* instead of waiting for devices that
  never come. The column keeps the same padding as every other panel of the app; while a connection is
  being set up it shows a **spinner** and *connecting …* — a rider who has just pressed the button is
  watching this column, and a screen that stands still for the four seconds a scan takes looks like a
  button that did not work.
* **The connection survives a ride.** When a finished ride is left (`b` on the end screen), the session
  and the remote's reader are handed **back** to this screen: the column still names the devices, the
  trainer stays awake, the handshake is not repeated, and the remote never lets go of its keys — the next
  route is one press away instead of a second connection. A ride that ended *because* the link went hands
  back nothing, and the column honestly says *nothing connected yet* again.
* **Connect** (`o`, and the button in the connection column on the right, under the device rows — a
  filled `Secondary` plate, because it is an action and not the way out of a screen) — the rider decides
  **when** the hardware is woken. Picking a route does *not* connect: the trainer may be paired to the
  Wahoo app and the remote to a phone, so a highlight on a row has no business taking them.
  It takes the **remote as well**: its reader holds the device exclusively, so from this moment the
  desktop stops seeing its keys (see [`[devices]`](../configuration.md#devices-the-handlebar-remote)).
  Starting that reader only with the ride meant the volume keys stayed with the system while the rider
  was getting ready — *louder* instead of a gear change. Pressed while a session is up, the same button
  reads *Disconnect* and gives both back.
  A route given on the command line (`rustbike route.gpx`) connects on its way into the ride, because
  there is no screen to press it on.
* **The foot reads in the order a rider acts**: at the left end what is about the *app* rather than about
  this ride — **Quit** and, a step apart, **Config** — and at the right end the ride itself:
  **Start ride** (the amber button, `enter`), which exists
  only once the hardware is in. The hardware has its own column (see above): *Connect* is there, under the rows it opens, with
  the verdict — so the foot no longer has to say "waiting for the trainer" twice. A rider
  who knows what they are doing is never blocked by a missing strap: the strap is not the trainer, and
  the column says which one is missing.
The page runs under the app's own style, like every other page, and the sentence under each row of chips is
set a tier smaller than the page's own lines (`HINT_PT`): it says what the choice means, it does not compete
with it.

* **Surface** — which surface the ride is ridden on: **street**, **gravel** or **mtb** (`1`/`2`/`3`; the
  foot line names those keys). It is a setting, not a filter: it decides how much resistance the surface
  costs. Each choice is a **button** — the same widget the settings page's switches are, and **exactly the
  same size**: the same writing, the same box, no air of its own — with a small **pictogram** in front of its
  name: a road, a grain scatter, a mountain profile. The **chosen** chip is the app's amber with dark writing
  on it — the chip sets that itself, so it is the same amber here as on the settings page. **On a workout all
  of this is switched off**: its trainer is sent a *power* rather than a slope, so the surface is not part of
  that ride at all, and the line under the chips says exactly that ("not sent on a workout") instead of naming
  a surface nothing would use. The keys `1`/`2`/`3` are refused as well, with the reason in the status line —
  a key that does nothing looks broken.
* **View** — what the ride will *look* like: **Map** (the route's own place), **Distance** (the ride as
  one line with its kilometres), **Arcade** (a cabinet's neon floor, [arcade-view.md](arcade-view.md)),
  **Glider** (a side-scroller flown by the watts, [glider-view.md](glider-view.md)) or **Graph** (the ride's
  own power, heart rate and cadence as lines over time, with the averaged power drawn heaviest,
  [graph-view.md](graph-view.md)).
  The map needs a place behind the route, so it is the one choice a built-in session cannot offer; a
  **workout** goes further and has *no* choice at all — a load prescribed over time has no place and no road,
  so **Graph** is the view it is drawn in, and the other four chips are disabled with that as their reason
  ("a workout is a load over time - the graph is the view it has"). Picking a workout does not overwrite the
  view the rider chose for routes: the next route comes back in it.
  The choice is written to the config when it changes, so the next ride starts with the
  view this one was watched in, and `v` in the ride changes it there (see
  [ride-view.md](ride-view.md)). The line under the chips says which view the ride will actually use and
  what it shows. Each choice carries its own pictogram, so the two rows are told apart at a glance: a
  **pin** for the map, a **ruler** for the distance, a **circuit** for the arcade, a **canopy** for the
  glider, a **rising line** for the graph.
* **Difficulty** — `+` and `-` scale the route's gradient before it is sent to the trainer. The slider is
  greyed out on a workout for the same reason the surface is: the load is the file's own, and there is no
  gradient to scale (the tooltip says so).
* **The foot**: reading left to right, **Quit** and **Config** — the way out of the app and the page it
  edits its constants on, at the left end and a step apart — and **Start ride** (the amber button,
  `enter`) at the right end, which exists only
  while the hardware is in. The page's own controls live down here, as on every other page. Each of them answers to a key
  too, and that key is in the button's *tooltip* rather than in its label: a label says what a button does.
* Under them: **only the status** — the one line that answers what the *app* did (an import that copied
  three routes, a start that was refused, a connection that ended). *What the rider did* is not repeated
  there: a picked route is written on the screen already, white with its picture in front of it, and a line
  under the buttons that repeats a line above them is noise. The keys line and the paths line are gone from
  this screen too (a keys line cannot be true any more, and where the library lives is the settings page's
  business).

**What you can do**

| Key | Does |
| --- | --- |
| `r` | the picker for your own files (real routes) |
| `v` | the picker for the built-in sessions (virtual routes) |
| `w` | the picker for the **workouts** (the `.erg` files in the same folder) |
| `1` `2` `3` | the surface (not on a workout: its trainer is asked for a power, not a slope) |
| `+` / `-` | the difficulty — one step of 0.05; the slider above shows where it stands (not on a workout) |
| `enter` | start the ride — at once, and only when the hardware is in and a route is picked |
| `h` | the history ([history.md](history.md)) — the third way to a route |
| `c` | the settings page ([settings-page.md](settings-page.md)) — the only place routes are imported |
| `esc` / `q` | quit — it asks first |

**The difficulty is a slider**, not a pair of buttons: it shows the value *and* where in its range the
rider stands, which is the question that row answers ("is this harder than the file says, and by how much" —
0.10 to 3.00, in steps of 0.05, with 1.00 being the route as written). It edits the same value the `+`/`-`
keys step, so a key press moves the handle and a drag is a value the config will be written back with, the
same way a difficulty set with `d`/`D` in the ride is. The bounds live in one place for all three surfaces
(this page, the keys, the settings page).

**The chips** wear a **light edge in the ink of their own label**, and a row keeps more air between two
chips than egui gives controls that belong together — two chips are two *decisions*, and two that touch read
as one control. The edge is drawn by the app for a reason worth knowing: egui's selectable button paints no
frame at all while it is not selected, so an unchosen chip would be bare text on the page. **Its size is the
settings page's switch**: the writing from the style's button tier (16 pt), the box from a control's height
(38 px), the padding from the style — a chip has no number of its own, so it cannot disagree with its twin on
the next page. The pictogram is drawn at the label's size, and the gap between two chips is a share of a
control's height, so none of it moves when the rider changes *Text size* while the chips stay put.

**The pictograms are drawn, not loaded** (`src/ui/icons.rs`). egui's default fonts have no glyph for a road,
a stone or a mountain — the same reason the route marker and the glider's triangle are shapes — and an SVG
would drag a vector rasterizer into the binary to draw seven small lines. A drawing also takes its size and
its colour from the chip it stands in: it is drawn at the label's size, in the same ink, and fades with a chip
that cannot be pressed.

**Where its data comes from**

The routes directory (`[paths] data_dir` + `/routes`). The list of real
routes is read from disk every time the picker opens, so a file dropped into the folder is there on
the next look. See [Routes](../routes.md).

**Why picking and starting are two steps**: a ride that begins because a row was highlighted is a
ride nobody chose. Every way to a route — both pickers and the ride list — hands its route back here,
this screen names it, and only *Start ride* begins it. That button (and `enter`) begins the ride **at
once**: the question that used to come first is gone, because what guards the start is the screen itself
— `Start ride` exists only once a route is picked *and* the hardware is in.
