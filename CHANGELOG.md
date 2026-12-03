# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.16.0] - 2026-12-03

### Changed

- **The log counts the slope's acknowledgements instead of printing every one.** The slope is re-sent whenever
  the road's gradient moves by 0.05 %, so the trainer answers about once a second, and a 1:48 ride's log carried
  4614 lines of `control point 0x11 → success` — enough to bury the ride's own lines. The first three answers are
  printed in full, then the log says once that it is going quiet, and after that every hundredth answer is printed
  as a running count (`control point 0x11 → success (100 accepted)`), which is the number that matters. A refusal
  is never swallowed: it is printed once as an error every time, and it re-opens the loud window, so the answers
  after it are shown in full rather than hidden by the quiet that preceded it.
- **The graph view's picture stops growing with the window.** On a tall screen the plot was stretched into a slab
  of more than a thousand pixels and read up it instead of along it. It now stops at 620 px and is centred in what
  is left, so a taller window gives the rider the same graph with air above and below it; a pane under the cap is
  handed on untouched. The width is deliberately not capped — the x axis is time, and more of it is more ride.
- **The README is a front page now.** The project's own account of how the app works and why — the ride model and
  its physics, the devices and shifting, the interface, and each view — moved out of the README into
  [`docs/design.md`](docs/design.md). The README keeps what a visitor needs first: what the app does, how to
  install it, how to run it, the keys, and where the manual is.

### Fixed

- **A paused minute no longer drags a ride's numbers down.** Standing at the start line writes a zero every
  second — power, cadence, a resting heart rate — and those zeros were counted, so a ride ridden at 151.7 W came
  out as "avg 143 W" (and an older one's 151 W as 136 W). The pause is now left out of the averages, the maxima
  and the count, and out of the TCX: the lap's time is the ride's own clock rather than the file's wall clock, and
  the calorie integral steps on that same clock, so a break is not charged at the watts the rider happened to be
  pushing before it.
- **A workout ride's card draws the prescription, not a road.** The card drew a "route profile" out of the ride's
  samples, which for a workout is a flat line over a caption promising a ground the ride never had. It now draws
  the load over time, filled in the workout's blue wash with the amber edge along the top, and the prescription's
  clock under the plot where a route's distance axis stands. A workout recorded before the sidecar kept its marks
  keeps the drawing it had.
- **`--recompute` works an archived ride out again from its journal.** The journal is the ride and the TCX and
  the sidecar are derived from it, so a change in how they are derived can be applied to the rides already on
  disk: what is a measurement is worked out again, what was a decision (the route id and its name, the
  difficulty, the workout prescription, the Strava marker) is kept, and a file that already says what the samples
  say is not written at all.
- **"trainer ready - the ride can start" is said once per connection**, not again under the finished ride's
  summary.
- **The journals of rides nobody saved are swept up.** A discarded ride leaves its journal behind on purpose,
  but such a journal belongs to no listed ride, is offered nowhere, and cannot become one again; the app now
  removes them once at start-up when they are older than `[record] keep_orphan_journals_days` (30 days by
  default, `0` keeps them) and says how many went.

### Known limitations

- **Ridden on Linux, Windows and macOS.** All three are built in CI and have been ridden; the caveats below are
  the ones that remain.
- **A Bluetooth wart seen on the Windows run:** the heart-rate strap and the fan occasionally needed several
  attempts at *Connect* — across program starts, too — before they came in. Nothing was captured about it (the
  Windows build has no console window, so there is no log), so it is a report and not a diagnosis.
- **A Mac with no Click in range has the trainer's session torn down for the first half-minute.** With no shifter
  named in the config the app hunts for pucks, and every hunt is a rescan, i.e. a disconnect: the first three
  attempts, ten seconds apart, end the session with the log line *session ended by the app (stop or rescan)*
  before it settles down. Naming any shifter in `[devices] shifter_name` turns the hunt off; a key of its own is
  the honest fix that is still to come.
- **Linux is the reference platform:** x86_64 and glibc 2.35 or newer; there is no ARM build, and no `.deb`,
  `.rpm`, AppImage or Flatpak — the release carries a tarball and a shell installer. The macOS
  build is **unsigned and unnotarized** (first launch: right-click → *Open*, or
  `xattr -d com.apple.quarantine`; an Apple Developer account and a certificate in CI would remove that step, and
  that is a decision rather than a code change).
- **The data folder is a Linux path on every platform:** rides, routes and virtual routes live in
  `~/.local/share/rustbike` — on Windows that is `%USERPROFILE%\.local\share\rustbike`. Native places per
  platform are still to do. (The configuration file already goes where each platform expects it.)
- **Windows has no console window**, deliberately — so the log has nowhere to go, and everything the app has to
  say is in the window itself: a screen's foot line and the boxes it opens.
- **The handlebar media remote is Linux's** — it is read out of `/dev/input`. On another platform the app says so
  instead of searching for a device it could never find.
- **A gear here is the app's own notion of effort, not a ratio.** This trainer, in its virtual-shifting mode,
  ignores the ratios an app sends, so a shift is a step of the trainer's *resistance*
  (`[shifting] gear_resistance_pct`, 0.4 % of gradient a gear by default) — the count the shifting hint asks for is
  computed from that same constant, and it is the app's count, not the trainer's.
- **Only the right Click shell is used by default.** The left one's paddles are only reliable for about a day after
  Zwift has unlocked it, so it is treated as a bonus; `[shifting] pucks` can ask for both.
- **The grade is capped by the trainer**: +16 % / −10 %, which is what `[difficulty] scale` exists for. A route
  steeper than that is ridden flattened at the top of the range.
- **Map tiles are raster, from OpenStreetMap and OpenTopoMap, with a disk cache.** PMTiles — one regional file,
  offline, no key — is not built; OSM's tile policy forbids the bulk download that offline use would need.
- **Measured against one device and one firmware:** KICKR CORE 2 fw 3.0.23, Zwift Click v2 fw 1.1.0, H6M chest
  strap fw V5.0.18, on Linux/KDE Wayland. Other trainers that speak FTMS should work; they have not been tried.
  All three platforms have now been ridden.
- **Strava is written to, never read from.** The upload asks for `activity:write` and nothing else, so the app
  cannot know what is already on the account — it goes by the upload's own answer and by what it noted locally.
- **Not built, and deliberately:** a workout **editor** (the app rides an `.erg` and does not write one), a FIT
  encoder, the KICKR CLIMB, the Wikipedia points of interest, the emoji panel, and a second language (the app,
  its code and this file are English).

## [0.15.0] - 2026-11-22

### Added

- **A workout is a ride of its own: the `.erg` files a training platform hands over.** An `.erg` is a
  prescription over time — a list of time marks, where two marks on the *same* minute are a **step** and two
  marks with different minutes **ramp** between them. Dropped into `<data_dir>/virtual-routes/` it is a ride:
  the trainer is sent a **power target instead of a slope**, so there is nothing to shift and no gradient to
  read, and the ride ends on the workout's own clock. The telemetry row's gradient cell becomes the
  **target**, the strip along the bottom is the **prescription** (a blue wash with its own top edge in the
  app's amber, so the white line of what was actually held reads on it), and the side column says what the
  session is asking for now, how much of it is left and what it changes to next. The trainer is let **out** of
  that mode when the ride ends, so the next route starts on the slope model rather than on the last load a
  workout asked for. A file written in **percent of FTP** (the `.mrc` flavour) is read with `[rider] ftp_w`
  — and a percent file with no threshold anywhere is refused **with that reason** instead of being read as
  watts, which would make the workout four times harder than it was written. The route editor refuses a
  workout in a sentence of its own rather than opening an empty page over it.
- **Workouts are a list of their own** — `w` on the home screen, or the *Workout* button beside the other
  two. It is the same folder as the virtual sessions, read as its own list: a row carries **how long the
  workout runs** and **the load it averages**, under headings of their own where a route's row has a distance
  and a climb, and it ends in the bin (the file is the rider's own) but not the pencil, because the editor
  draws routes and a workout is not one.
- **Six workouts come with the app**, written into that folder on the first start beside the eight routes and
  all in **percent of FTP**, so they are the same sessions for a rider whose threshold is not the one they
  were written on: *EASY SPIN 20 MIN* (20 minutes from 45 % to 70 % and back), *SWEET SPOT 2 X 15* (2 × 15 min
  at 88 %), *TEMPO 60 MIN* (40 min unbroken at 80 %), *THRESHOLD 3 X 10* (at 100 %, four minutes between),
  *OVER-UNDERS 3 X 9* (stepping between 105 % and 90 %, a minute at a time) and *VO2 MAX 5 X 3* (5 × 3 min at
  115 %). They are files like your own — edit them, delete them, replace them — and a deleted one comes back
  from the settings' *Restore the shipped files*, which writes only what is missing and never touches a file
  that is there.
- **A fifth view: the graph.** The ride's own **power**, **heart rate** and **cadence** over time as lines —
  power heavier, with a **min–max band** around it so a spiky stretch reads as a range rather than as noise —
  on one axis, with the window following the ride. On a workout the **prescription is drawn over the watts as
  a dashed amber line**, read out of the file's own segments, so a step comes out vertical and a ramp
  diagonal; it is scaled with the watts, because the question a rider asks of it is whether he held it. The
  band's two edges are smoothed **as a pair**, which is what keeps a jerky ride from making the picture index
  past the end of its own curve.
- **A workout's picture is its prescription.** Wherever a route shows its shape — the row in a list, the
  picture above the picker's foot, and the line on the home screen that says what is about to be ridden — a
  workout shows the same filled shape, blue wash under the amber edge, that the strip under the ride draws.
  One drawing, in all five places it stands — the workouts' list, the archive, the picture above the picker's
  foot, the home screen's line and the ride itself — so a step is a step in the list, on the page and on the
  ride.
- **A workout ride remembers what it was ridden to.** The ride's own sidecar keeps the prescription it was
  ridden against, written when the ride started — so the ride list draws that ride with the same picture, and
  picking the row again rides **that workout** again out of the app's own files: the `.erg` may have been
  edited or deleted since, and the recorded track of a workout is not a road. A ride recorded before this
  release carries the flag and no prescription: it says so in its row's tip and falls back to its track, with
  the reason in the foot rather than a flat road ridden in silence.

### Changed

- **The fan automation follows the speed as well as the watts.** Its six speed bands are the flat-road
  equivalent of the six watt bands (12 … 36 km/h for 10 … 250 W at the documented coefficients), and the fan
  takes the **higher** of the two levels: one curve on level ground, parting company exactly where the road
  tilts — a climb is watts without speed, a descent (or a light gear spun fast) is speed without watts. The
  branch that switches the fan off therefore asks **both** inputs to be at the bottom, which is what keeps the
  air moving for a rider rolling downhill at no watts, and each sensor has its own *unavailable* trigger. The
  fan is named once at the top of the automation instead of in three service calls, and the example is
  spelled the way Home Assistant stores it today. The app's own SwitchBot fan is unchanged: it follows the
  watts only.

### Fixed

- **A route that comes back down its own street no longer hides the part already ridden.** The way out and the
  way home are the same pixels, and whichever colour is painted last owns the street — which was the "still to
  come" grey, so the part the rider had actually ridden disappeared under it. The whole track is drawn first
  and the ridden part over it, 25 % transparent: the route shows through under the ridden colour, and a rider
  on his way home sees himself riding *over* his own line. The rule lives in the painter, so the arcade's
  corner map reads the same way.

### Known limitations

- **Ridden on Linux, started on macOS and Windows, and never ridden on either.** The Windows build's first run
  opens the window and finds the trainer, the strap, the fan and the Zwift Click; riding it there, and the
  Bluetooth wart that run turned up, are still open.
- **That wart is the one thing the Windows run left unexplained:** the heart-rate strap and the fan occasionally
  needed several attempts at *Connect* — across program starts, too — before they came in. Nothing was captured
  about it (the Windows build has no console window, so there is no log), so it is a report and not a diagnosis.
- **A Mac with no Click in range has the trainer's session torn down for the first half-minute.** With no shifter
  named in the config the app hunts for pucks, and every hunt is a rescan, i.e. a disconnect: the first three
  attempts, ten seconds apart, end the session with the log line *session ended by the app (stop or rescan)*
  before it settles down. Naming any shifter in `[devices] shifter_name` turns the hunt off; a key of its own is
  the honest fix that is still to come.
- **Linux is the platform that has been ridden.** It wants x86_64 and glibc 2.35 or newer; there is no ARM build,
  and no `.deb`, `.rpm`, AppImage or Flatpak — the release carries a tarball and a shell installer. The macOS
  build is **unsigned and unnotarized** (first launch: right-click → *Open*, or
  `xattr -d com.apple.quarantine`; an Apple Developer account and a certificate in CI would remove that step, and
  that is a decision rather than a code change).
- **The data folder is a Linux path on every platform:** rides, routes and virtual routes live in
  `~/.local/share/rustbike` — on Windows that is `%USERPROFILE%\.local\share\rustbike`. Native places per
  platform are still to do. (The configuration file already goes where each platform expects it.)
- **Windows has no console window**, deliberately — so the log has nowhere to go, and everything the app has to
  say is in the window itself: a screen's foot line and the boxes it opens.
- **The handlebar media remote is Linux's** — it is read out of `/dev/input`. On another platform the app says so
  instead of searching for a device it could never find.
- **A gear here is the app's own notion of effort, not a ratio.** This trainer, in its virtual-shifting mode,
  ignores the ratios an app sends, so a shift is a step of the trainer's *resistance*
  (`[shifting] gear_resistance_pct`, 0.4 % of gradient a gear by default) — the count the shifting hint asks for is
  computed from that same constant, and it is the app's count, not the trainer's.
- **Only the right Click shell is used by default.** The left one's paddles are only reliable for about a day after
  Zwift has unlocked it, so it is treated as a bonus; `[shifting] pucks` can ask for both.
- **The grade is capped by the trainer**: +16 % / −10 %, which is what `[difficulty] scale` exists for. A route
  steeper than that is ridden flattened at the top of the range.
- **Map tiles are raster, from OpenStreetMap and OpenTopoMap, with a disk cache.** PMTiles — one regional file,
  offline, no key — is not built; OSM's tile policy forbids the bulk download that offline use would need.
- **Measured against one device and one firmware:** KICKR CORE 2 fw 3.0.23, Zwift Click v2 fw 1.1.0, H6M chest
  strap fw V5.0.18, on Linux/KDE Wayland. Other trainers that speak FTMS should work; they have not been tried.
  On macOS the radio has done a scan and a connect and nothing more; on Windows it has done that once, on the
  0.12.0 installer.
- **Strava is written to, never read from.** The upload asks for `activity:write` and nothing else, so the app
  cannot know what is already on the account — it goes by the upload's own answer and by what it noted locally.
- **Not built, and deliberately:** a workout **editor** (the app rides an `.erg` and does not write one), a FIT
  encoder, the KICKR CLIMB, the Wikipedia points of interest, the emoji panel, and a second language (the app,
  its code and this file are English).

## [0.14.0] - 2026-11-18

### Added

- **The settings page is a menu of its groups.** Ten groups under each other is a page a rider scrolls
  through to find the one thing he came for, and the scroll bar he scrolls with is painted over the scroll
  area's own right edge — which is where the form then ran into it. The groups now stand as items in a
  column on the left — *Rider*, *What the ride costs*, *Display*, *Gearing*, *Bluetooth devices*,
  *Handlebar remote*, *Fan*, *Strava*, *Routes*, *MQTT (Home Assistant)* — and the one that is picked is
  the form beside them: a click picks a group, `↑`/`↓` walk them while no field has the keyboard, and each
  item keeps its own air, so two of them are not read as one control. The group's name is the heading
  **over the options** — the labels read down a column of their own, so a heading beside them would belong
  to nothing — and the form stays **one** column however wide the window is: the menu is what the extra
  width is for, and the same options twice beside each other is not a layout ("Menü | Config", not
  "Menü | Config Config").
- **The editor asks before it drops a changed draft.** `esc` sits a hand's width from the button beside it,
  and the editor is the one page of the app where a keystroke throws work away: leaving it now asks first
  when the page holds something the file does not — *Discard changes?* with the route's name under it, the
  button that acts at the left edge and the way out at the right. A page that was only looked at leaves
  without a question, and `ctrl+z` back to the file's own numbers leaves nothing to lose, because
  "changed" is a comparison against the draft the page was opened on rather than a flag set by every edit.

### Changed

- **The way out of a page is the left end of its foot.** It stood at the right end on every page; what a
  page itself does now stands where the hand lands after reading it. The home screen reads *Quit* and then
  *Config* (with their own air between them, so the way out is not read as part of the settings page beside
  it) and the ride at the right; the settings page *Back* then *Save*; both pickers and the ride list
  *Back* then *Choose*; the route editor *Back* then *Save*.
- **The end screen's row is the same three in the same two ends.** *Back to the start page* stands at the
  left and *Export ride* beside *History* at the right, and the export button lost its parenthetical: it
  was *Export ride (TCX + sidecar)*, and it is *Export ride* with the download mark in front of it, like
  every other action button of the app.

### Fixed

- **The settings form no longer runs into the scroll bar.** The page's scroll area is as wide as the
  window, so its bar is painted over the window's own right edge and the form's widest rows and its longest
  hints were drawn under it ("damit Optionen nicht direkt an der Scrollbar kleben"). The form is laid out
  in a room that has the page's own inset taken off the right, and a hint that is longer than its column
  wraps inside it instead of reaching a bar.

### Known limitations

- **Ridden on Linux, started on macOS and Windows, and never ridden on either.** The Windows build's first run
  opens the window and finds the trainer, the strap, the fan and the Zwift Click; riding it there, and the
  Bluetooth wart that run turned up, are still open.
- **That wart is the one thing the Windows run left unexplained:** the heart-rate strap and the fan occasionally
  needed several attempts at *Connect* — across program starts, too — before they came in. Nothing was captured
  about it (the Windows build has no console window, so there is no log), so it is a report and not a diagnosis.
- **A Mac with no Click in range has the trainer's session torn down for the first half-minute.** With no shifter
  named in the config the app hunts for pucks, and every hunt is a rescan, i.e. a disconnect: the first three
  attempts, ten seconds apart, end the session with the log line *session ended by the app (stop or rescan)*
  before it settles down. Naming any shifter in `[devices] shifter_name` turns the hunt off; a key of its own is
  the honest fix that is still to come.
- **Linux is the platform that has been ridden.** It wants x86_64 and glibc 2.35 or newer; there is no ARM build,
  and no `.deb`, `.rpm`, AppImage or Flatpak — the release carries a tarball and a shell installer. The macOS
  build is **unsigned and unnotarized** (first launch: right-click → *Open*, or
  `xattr -d com.apple.quarantine`; an Apple Developer account and a certificate in CI would remove that step, and
  that is a decision rather than a code change).
- **The data folder is a Linux path on every platform:** rides, routes and virtual routes live in
  `~/.local/share/rustbike` — on Windows that is `%USERPROFILE%\.local\share\rustbike`. Native places per
  platform are still to do. (The configuration file already goes where each platform expects it.)
- **Windows has no console window**, deliberately — so the log has nowhere to go, and everything the app has to
  say is in the window itself: a screen's foot line and the boxes it opens.
- **The handlebar media remote is Linux's** — it is read out of `/dev/input`. On another platform the app says so
  instead of searching for a device it could never find.
- **A gear here is the app's own notion of effort, not a ratio.** This trainer, in its virtual-shifting mode,
  ignores the ratios an app sends, so a shift is a step of the trainer's *resistance*
  (`[shifting] gear_resistance_pct`, 0.4 % of gradient a gear by default) — the count the shifting hint asks for is
  computed from that same constant, and it is the app's count, not the trainer's.
- **Only the right Click shell is used by default.** The left one's paddles are only reliable for about a day after
  Zwift has unlocked it, so it is treated as a bonus; `[shifting] pucks` can ask for both.
- **The grade is capped by the trainer**: +16 % / −10 %, which is what `[difficulty] scale` exists for. A route
  steeper than that is ridden flattened at the top of the range.
- **Map tiles are raster, from OpenStreetMap and OpenTopoMap, with a disk cache.** PMTiles — one regional file,
  offline, no key — is not built; OSM's tile policy forbids the bulk download that offline use would need.
- **Measured against one device and one firmware:** KICKR CORE 2 fw 3.0.23, Zwift Click v2 fw 1.1.0, H6M chest
  strap fw V5.0.18, on Linux/KDE Wayland. Other trainers that speak FTMS should work; they have not been tried.
  On macOS the radio has done a scan and a connect and nothing more; on Windows it has done that once, on the
  0.12.0 installer.
- **Strava is written to, never read from.** The upload asks for `activity:write` and nothing else, so the app
  cannot know what is already on the account — it goes by the upload's own answer and by what it noted locally.
- **Not built, and deliberately:** ERG workouts and a workout editor, a FIT encoder, the KICKR CLIMB, the Wikipedia
  points of interest, the emoji panel, and a second language (the app, its code and this file are English).

## [0.13.0] - 2026-11-15

### Added

- **The stretch editor counts its stretches.** Every row in the list is numbered, and the same number sits on
  the handle that ends that stretch in the picture, so a route of twenty stretches can be read from the list to
  the shape without counting boundaries. The last stretch wears no handle — its end is the plate's own edge.

### Changed

- **The arcade's triangles are gates.** A slot that carries a triangle now stands on **both** sides of the road
  at the same distance, with the left-hand one mirrored about the vertical axis, so the two halves appear and
  pass together and the rider rides between them. Before, a triangle stood on one side only and the two sides
  leaned the same way, which read as two unrelated shapes. The diamond, the circle and the cross keep their one
  side.
- **The arcade's sun sinks on a climb and rises on a descent.** It used to sit at a fixed height against the
  horizon, so a climb tilted the whole sky with it and nothing ever set. It now moves on the same eased value
  the horizon moves on: at a climb the horizon cuts it down to a sliver, on a descent the whole disc stands
  clear of the line. Small numbers, large effect — the tone of the picture follows the hill.
- **The *Distance* view draws a real route's own shape.** It was a bar with the kilometres on it — right for a
  built-in session, whose generated track is a straight line with no place behind it, and wrong for a route
  that came from a file: a straight line through a bend says nothing about where the ride goes. A route ride
  now gets the picture the arcade keeps in its corner, filling the view and standing **on the page itself** —
  no plate, no edge, heavier lines and a bigger dot than the corner's — the whole track, north-up, the part
  behind the rider in the rider's blue and the part ahead in the line's grey, with the reference ride's ring
  where it was at this moment; the two numbers keep their row underneath. The shape and its painting moved out
  of the arcade into `src/ui/minimap.rs`, so the corner picture and the full one are one implementation with
  two palettes.
- **The gear closes the telemetry row.** It stood at its left end; it now stands at the right end, after the
  gradient — it is the one value the rider changes while riding, and the row is read left to right. The values are
  the same, in the order time, distance, speed, power, cadence, heart rate, gradient, gear.
- **A chip is exactly the size of a switch on the settings page.** The surface and view rows were drawn with
  numbers of their own — 15 pt × *Text size* of writing in an 18 pt × *Text size* box, with 5 px of extra air
  on each side — while the settings page's switches are the style's 16 pt in a 38 px box. The chip now takes
  its writing, its box and its padding from that style, so the two pages cannot disagree about how big a
  control is; its pictogram is drawn at the label's size, and the air between two chips is a share of a
  control's height, so none of it moves with *Text size*. The difficulty slider under them is now the settings
  page's slider: one control tall, the value in a padded field beside the rail, and only the rail wider than
  there (220 px, because 58 steps need steps). It had been shrunk to the height of its own writing.
- **The mark heads the connection column, and that column is wider.** The wordmark stood over the form and
  took the tallest row the form had to give; on a Mac with a small monitor that height was worth more to the
  form, so the mark now heads the hardware column on the right, with a gap above the connection. The column is
  50 points wider than it was (350 before *Text size*): a row carrying a name, a state and an address wrapped
  in 300 points, and a wrapped row is a taller column — which is what pushes a page's own controls out of
  sight on a screen that has no room to spare.
- **The app's yellow is `#FBBA00`, and it is one value.** The amber was `#FBCF15` in `style::AMBER`, but five
  places carried their own copy of it — the hint line of a ride, the `SIMULATION` and `FINISHED` banners, the
  speed in the compact HUD, the emphasised number beside it, and the best-ride gold in the history — and every
  copy had drifted a few steps off. They all point at `style::AMBER` now, so the buttons, a chosen chip, the
  handles of the route editor and the HUD's speed are the same yellow. Hover and pressed are still derived from
  it (`#FCC938`, `#DDA400`), and the dark writing on it keeps a contrast of 6.3:1.

### Fixed

- **The arcade's sunset bars no longer stick out of the sun.** They were bands of the sun's full diameter, so on
  the disc's lower half they reached past its curve and hung in the sky as black blocks — invisible while the
  sun was half set, and the first thing the eye found once a descent lifted the whole disc clear of the
  horizon. Each bar is now a slice of the disc, following its curve on both sides, and drawn in the sun's own
  colour in shadow instead of the sky's near-black: a band on the sun, not a hole punched through it.
- **A window bigger than the screen is made to fit it.** The full view asks for 1920×1080, and eframe clamps
  that to the monitor's own size — which still leaves the bottom edge of the window, and with it the foot of
  every page, under the title bar and the dock. On a Mac with a small monitor that is how the buttons in the
  foot became invisible. The window now gives up what the desktop takes (48 × 96 points) once, on the first
  frame that knows the monitor, and never goes below the app's own minimum of 1280 × 720 — a size the rider
  has made himself is never touched again.
- **A stretch's two number fields keep their width.** egui sizes a drag value to the text it holds, so the
  length was one width at `9.5 km` and another at `10.5 km` — and everything beside it moved under the hand that
  was dragging it. Both fields now stand in a slot as wide as the widest value they can hold (`200.00 km`,
  `-10.0 %`), measured from the font, so the slot follows `text_scale` like every other size on the page.
- **The window is dark on a Mac, whatever the desktop is set to.** The app's own palette is dark, but the
  *page* behind it is painted from `ui.visuals().panel_fill`, and egui takes that from the system theme — so a
  Mac in light appearance put the dark navy controls on a white page. The theme is now pinned to dark before the
  first frame, which also removes the light flash at startup.
- **A Windows connect no longer reports a fault that is not one.** Every characteristic that notifies was
  subscribed to, including GATT's own *Service Changed* — and Windows keeps that subscription for itself and
  answers `Access Denied` (`HRESULT(0x80070005)`), which the connection screen showed as an error on a device
  that had in fact connected. The notice is not the device's data and the app never acts on it, so it is left to
  the operating system now.

### Known limitations

- **Ridden on Linux, started on macOS and Windows, and never ridden on either.** The Windows build's first run
  opens the window and finds the trainer, the strap, the fan and the Zwift Click; riding it there, and the
  Bluetooth wart that run turned up, are still open.
- **That wart is the one thing the Windows run left unexplained:** the heart-rate strap and the fan occasionally
  needed several attempts at *Connect* — across program starts, too — before they came in. Nothing was captured
  about it (the Windows build has no console window, so there is no log), so it is a report and not a diagnosis.
- **A Mac with no Click in range has the trainer's session torn down for the first half-minute.** With no shifter
  named in the config the app hunts for pucks, and every hunt is a rescan, i.e. a disconnect: the first three
  attempts, ten seconds apart, end the session with the log line *session ended by the app (stop or rescan)*
  before it settles down. Naming any shifter in `[devices] shifter_name` turns the hunt off; a key of its own is
  the honest fix that is still to come.
- **Linux is the platform that has been ridden.** It wants x86_64 and glibc 2.35 or newer; there is no ARM build,
  and no `.deb`, `.rpm`, AppImage or Flatpak — the release carries a tarball and a shell installer. The macOS
  build is **unsigned and unnotarized** (first launch: right-click → *Open*, or
  `xattr -d com.apple.quarantine`; an Apple Developer account and a certificate in CI would remove that step, and
  that is a decision rather than a code change).
- **The data folder is a Linux path on every platform:** rides, routes and virtual routes live in
  `~/.local/share/rustbike` — on Windows that is `%USERPROFILE%\.local\share\rustbike`. Native places per
  platform are still to do. (The configuration file already goes where each platform expects it.)
- **Windows has no console window**, deliberately — so the log has nowhere to go, and everything the app has to
  say is in the window itself: a screen's foot line and the boxes it opens.
- **The handlebar media remote is Linux's** — it is read out of `/dev/input`. On another platform the app says so
  instead of searching for a device it could never find.
- **A gear here is the app's own notion of effort, not a ratio.** This trainer, in its virtual-shifting mode,
  ignores the ratios an app sends, so a shift is a step of the trainer's *resistance*
  (`[shifting] gear_resistance_pct`, 0.4 % of gradient a gear by default) — the count the shifting hint asks for is
  computed from that same constant, and it is the app's count, not the trainer's.
- **Only the right Click shell is used by default.** The left one's paddles are only reliable for about a day after
  Zwift has unlocked it, so it is treated as a bonus; `[shifting] pucks` can ask for both.
- **The grade is capped by the trainer**: +16 % / −10 %, which is what `[difficulty] scale` exists for. A route
  steeper than that is ridden flattened at the top of the range.
- **Map tiles are raster, from OpenStreetMap and OpenTopoMap, with a disk cache.** PMTiles — one regional file,
  offline, no key — is not built; OSM's tile policy forbids the bulk download that offline use would need.
- **Measured against one device and one firmware:** KICKR CORE 2 fw 3.0.23, Zwift Click v2 fw 1.1.0, H6M chest
  strap fw V5.0.18, on Linux/KDE Wayland. Other trainers that speak FTMS should work; they have not been tried.
  On macOS the radio has done a scan and a connect and nothing more; on Windows it has done that once, on the
  0.12.0 installer.
- **Strava is written to, never read from.** The upload asks for `activity:write` and nothing else, so the app
  cannot know what is already on the account — it goes by the upload's own answer and by what it noted locally.
- **Not built, and deliberately:** ERG workouts and a workout editor, a FIT encoder, the KICKR CLIMB, the Wikipedia
  points of interest, the emoji panel, and a second language (the app, its code and this file are English).

## [0.12.0] - 2026-11-14

### Added

- **Windows gets a Start menu entry, and a way back out.** The `.msi` put the binary in
  `C:\Program Files\rustbike\bin` and that folder on `PATH`, and then stopped: nothing to click in the Start
  menu, which reads as "the installer did nothing", and no visible way to remove it. The Start menu now holds
  *rustbike* and *Uninstall rustbike*. The second one calls the same `msiexec /x` the *Apps & features* panel
  does, so the removal still goes through the Windows Installer's own bookkeeping — including the `PATH` entry,
  which the installer took back on uninstall all along.

### Changed

- **The Windows section of the installation guide says where the binary actually lands, and how to leave again.**
  It promised `C:\Program Files\rustbike` while the exe sits one level deeper in `bin\`, it never said how to
  start the app from an installer that creates no shortcut, and it said nothing about removing it. All three are
  written down now, including the one thing not to do (deleting the folder by hand leaves the registration and
  the `PATH` entry behind).

### Known limitations

- **Ridden on Linux, started on macOS and Windows, and never ridden on either.** The Windows build's first run
  (2026-11-14, the 0.11.1 installer) opens the window and finds the trainer, the strap, the fan and the Zwift
  Click — which retires the 0.11.0/0.11.1 note that nobody had run it. Riding it there, and the Bluetooth wart
  that run turned up, are still open.

## [0.11.1] - 2026-11-14

### Fixed

- **On a Mac the Bluetooth list came apart, and the device a rider wanted was gone before he pressed its
  purpose.** CoreBluetooth hands out no address at all — btleplug answers `00:00:00:00:00:00` for **every**
  peripheral — and the app keyed the settings list, the assignment it writes and every later lookup on that
  address: each device the radio reported *replaced* the row before it, the list never held two devices at
  once, and an assignment stored an address no device can have. The app now takes the peripheral's own
  identity where the platform has no address (on macOS a CoreBluetooth UUID, stable for that Mac and that
  device) and carries it through the list, the config line and the lookups; the fan's own search for the
  address it was assigned goes through the same rule. An all-zero address left in a config by the version
  that had the bug reads as *nothing assigned*, so the name search takes over instead of waiting for a
  device that cannot exist. **A line written on a Mac is therefore not portable** — it names a device as
  that Mac spells it, and means nothing on Linux or Windows.

### Known limitations

- **Linux is the platform that has been ridden.** It wants x86_64 and glibc 2.35 or newer; there is no ARM
  build, and no `.deb`, `.rpm`, AppImage or Flatpak — the release carries a tarball and a shell installer.
- **macOS has been started, and this release is what the first Mac run asked for.** The archive unpacks,
  the app opens and the radio finds the trainer — after the quarantine dance the build needs because it is
  **unsigned and unnotarized** (right-click → *Open*, or `xattr -d com.apple.quarantine`; an Apple Developer
  account and a certificate in CI would remove that step, and that is a decision rather than a code change).
  Riding it is still ahead: the trainer handshake, the slope, the shifting and a recorded ride have not been
  done on a Mac by anyone.
- **A Mac with no Click in range has the trainer's session torn down for the first half-minute.** With no
  shifter named in the config the app hunts for pucks, and every hunt is a rescan, i.e. a disconnect: the first
  three attempts, ten seconds apart, end the session with the log line *session ended by the app (stop or
  rescan)* before it settles down. On Linux a rider has a Click or the handlebar remote, so the hunt is over at
  once; on a Mac neither exists. Naming any shifter in `[devices] shifter_name` turns the hunt off (on a Mac the
  value itself is not read — the input layer is Linux's — but the app stops looking for pucks), and a key of its
  own is the honest fix that is still to come.
- **Windows has not been started.** The build exists for every tag since 0.11.0 and nobody has run it; the
  first launch is the test, and until it is done, "built" is all it is.
- **The data folder is a Linux path on every platform:** rides, routes and virtual routes live in
  `~/.local/share/rustbike` — on Windows that is `%USERPROFILE%\.local\share\rustbike`. Native places per
  platform are still to do. (The configuration file already goes where each platform expects it.)
- **Windows has no console window**, deliberately — so the log has nowhere to go, and everything the app has to
  say is in the window itself: a screen's foot line and the boxes it opens.
- **The handlebar media remote is Linux's** — it is read out of `/dev/input`. On another platform the app says
  so instead of searching for a device it could never find.
- **A gear here is the app's own notion of effort, not a ratio.** This trainer, in its virtual-shifting mode,
  ignores the ratios an app sends, so a shift is a step of the trainer's *resistance*
  (`[shifting] gear_resistance_pct`, 0.4 % of gradient a gear by default) — the count the shifting hint asks for
  is computed from that same constant, and it is the app's count, not the trainer's.
- **Only the right Click shell is used by default.** The left one's paddles are only reliable for about a day
  after Zwift has unlocked it, so it is treated as a bonus; `[shifting] pucks` can ask for both.
- **The grade is capped by the trainer:** +16 % / −10 %, which is what `[difficulty] scale` exists for. A route
  steeper than that is ridden flattened at the top of the range.
- **Map tiles are raster, from OpenStreetMap and OpenTopoMap, with a disk cache.** PMTiles — one regional file,
  offline, no key — is not built; OSM's tile policy forbids the bulk download that offline use would need.
- **Measured against one device and one firmware:** KICKR CORE 2 fw 3.0.23, Zwift Click v2 fw 1.1.0, H6M chest
  strap fw V5.0.18, on Linux/KDE Wayland. Other trainers that speak FTMS should work; they have not been tried.
  On macOS the radio has done a scan and a connect and nothing more, and **Windows' Bluetooth side is entirely
  untried**.
- **Strava is written to, never read from.** The upload asks for `activity:write` and nothing else, so the app
  cannot know what is already on the account — it goes by the upload's own answer and by what it noted locally.
  Whether Strava's live upload endpoint honours the `sport_type` the app sends shows on the next upload; if it
  does not, the activity's type is set on its own page, which the ride list's picture square opens.
- **Not built, and deliberately:** ERG workouts and a workout editor, a FIT encoder, the KICKR CLIMB, the
  Wikipedia points of interest, the emoji panel, and a second language (the app, its code and this file are
  English).

## [0.11.0] - 2026-11-14

### Added

- **Windows and macOS are built, and the release carries their installers.** Every tag now builds four targets
  instead of one: Linux x86_64 (as before), **Windows x86_64** — a `.msi` that installs to
  `C:\Program Files\rustbike` and puts that folder on `PATH`, a `.zip` for anyone who would rather not install
  anything, and a PowerShell installer — and **macOS for both kinds of Mac**, an `aarch64` and an `x86_64`
  `.tar.xz` rather than one universal binary (cargo-dist 0.34 refuses the `universal2` triple), with the same
  shell installer Linux gets, which picks the archive for the machine. The app needed almost nothing for it: one
  line for the console window, and the handlebar remote — which reads `/dev/input` — is Linux-only on purpose
  now instead of by accident. **Neither build has been run by anyone:** this release is what makes that test
  possible.

- **A manual page for installing the app, per platform: [docs/installing.md](docs/installing.md).** Linux gets
  the whole page, because it is what is built: what the binary needs (x86_64, glibc 2.35, a desktop, BlueZ, a
  portal for the import dialog), the one-line installer and the three environment variables that change what it
  does, the tarball for anyone who would rather unpack it by hand, how to uninstall it — and the difference
  between removing the binary and removing the folder that is your history — plus the two system packages a
  build from source wants, with the crate that is the reason for each. Windows and macOS have a section each
  that says what is missing rather than pretending: the console-window line, the handlebar remote that is
  Linux-only, the ACL the token file will need, and macOS's signing and notarizing. The README and
  [the manual's index](docs/README.md) point at it, and *Getting started* now says where the prebuilt route is.

### Known limitations

- **Linux is the platform that has been ridden.** It wants x86_64 and glibc 2.35 or newer; there is no ARM
  build, and no `.deb`, `.rpm`, AppImage or Flatpak — the release carries a tarball and a shell installer.
- **The Windows and macOS builds have not been started.** Nobody has run either of them; that is the next test,
  and until it is done, "built" is all they are. On macOS the build is also **unsigned and unnotarized**, so a
  first launch needs a right-click → *Open* (or `xattr -d com.apple.quarantine`); an Apple Developer account and
  a certificate in CI would remove that step, and that is a decision rather than a code change.
- **The data folder is a Linux path on every platform:** rides, routes and virtual routes live in
  `~/.local/share/rustbike` — on Windows that is `%USERPROFILE%\.local\share\rustbike`. Native places per
  platform are still to do. (The configuration file already goes where each platform expects it.)
- **Windows has no console window**, deliberately — so the log has nowhere to go, and everything the app has to
  say is in the window itself: a screen's foot line and the boxes it opens.
- **The handlebar media remote is Linux's** — it is read out of `/dev/input`. On another platform the app says
  so instead of searching for a device it could never find.
- **A gear here is the app's own notion of effort, not a ratio.** This trainer, in its virtual-shifting mode,
  ignores the ratios an app sends, so a shift is a step of the trainer's *resistance*
  (`[shifting] gear_resistance_pct`, 0.4 % of gradient a gear by default) — the count the shifting hint asks for
  is computed from that same constant, and it is the app's count, not the trainer's.
- **Only the right Click shell is used by default.** The left one's paddles are only reliable for about a day
  after Zwift has unlocked it, so it is treated as a bonus; `[shifting] pucks` can ask for both.
- **The grade is capped by the trainer:** +16 % / −10 %, which is what `[difficulty] scale` exists for. A route
  steeper than that is ridden flattened at the top of the range.
- **Map tiles are raster, from OpenStreetMap and OpenTopoMap, with a disk cache.** PMTiles — one regional file,
  offline, no key — is not built; OSM's tile policy forbids the bulk download that offline use would need.
- **Measured against one device and one firmware:** KICKR CORE 2 fw 3.0.23, Zwift Click v2 fw 1.1.0, H6M chest
  strap fw V5.0.18, on Linux/KDE Wayland. Other trainers that speak FTMS should work; they have not been tried,
  and the Bluetooth side of Windows and macOS is entirely untried.
- **Strava is written to, never read from.** The upload asks for `activity:write` and nothing else, so the app
  cannot know what is already on the account — it goes by the upload's own answer and by what it noted locally.
  Whether Strava's live upload endpoint honours the `sport_type` the app sends shows on the next upload; if it
  does not, the activity's type is set on its own page, which the ride list's picture square opens.
- **Not built, and deliberately:** ERG workouts and a workout editor, a FIT encoder, the KICKR CLIMB, the
  Wikipedia points of interest, the emoji panel, and a second language (the app, its code and this file are
  English).

## [0.10.2] - 2026-11-14

### Security

- **`rustls` is 0.23.46, and the four advisories against 0.23.45 are what moved it.** The one that matters is a
  medium: `rustls`'s `Debug` formatting of a session printed the TLS master secrets and the resumption PSKs, so
  anything that logged a session — a panic message, a trace — could have carried the keys of a live connection.
  The other three are low: ECH rejection could expose buffered application data to the authenticated outer server
  before the `ech_required` alert; an unauthenticated `ServerHello` could poison the per-name key-exchange record
  so that later ClientHellos carried only a classical X25519 share; and Brotli certificate decompression could
  allocate up to 1 GiB from an attacker's certificate before authentication. All four are fixed in 0.23.46.

### Changed

- **The TLS stack behind the Strava upload was refreshed to the patched release** — `rustls` 0.23.45 → 0.23.46,
  the only package that moved. It arrives through `ureq`, the HTTP client the upload uses; the manifest does not
  name `rustls` and does not change. Dependabot reported all four of the advisories above within a minute of the
  alerts being switched on for this repository.

## [0.10.1] - 2026-11-14

### Changed

- **The list of what this app does *not* do lives in each release's own section now, and the README points at
  it.** The pointer in the README had been leading to the list written for **0.1.0** — the oldest section in this
  file — where *"the window does not record yet"* had sat as fact for nine releases after the recorder was wired
  into the ride view. Such a list describes the release it was written in and cannot be kept current where it
  stands, so every release carries its own from here, and the README links the newest one (the first
  *Known limitations* in this file is always the current one).

### Known limitations

- **Linux on x86_64, glibc 2.35 or newer.** Windows and macOS share the code and have never been built or run
  there — the handlebar remote reads `/dev/input`, which is Linux's, and the runner that builds the release is
  Ubuntu 22.04. There is no ARM build, and no `.deb`, `.rpm`, AppImage or Flatpak: the release carries a tarball
  and a shell installer, and the installer puts the binary in `~/.local/bin`.
- **A gear here is the app's own notion of effort, not a ratio.** This trainer, in its virtual-shifting mode,
  ignores the ratios an app sends, so a shift is a step of the trainer's *resistance*
  (`[shifting] gear_resistance_pct`, 0.4 % of gradient a gear by default) — the count the shifting hint asks for
  is computed from that same constant, and it is the app's count, not the trainer's.
- **Only the right Click shell is used by default.** The left one's paddles are only reliable for about a day
  after Zwift has unlocked it, so it is treated as a bonus; `[shifting] pucks` can ask for both.
- **The grade is capped by the trainer:** +16 % / −10 %, which is what `[difficulty] scale` exists for. A route
  steeper than that is ridden flattened at the top of the range.
- **Map tiles are raster, from OpenStreetMap and OpenTopoMap, with a disk cache.** PMTiles — one regional file,
  offline, no key — is not built; OSM's tile policy forbids the bulk download that offline use would need.
- **Measured against one device and one firmware:** KICKR CORE 2 fw 3.0.23, Zwift Click v2 fw 1.1.0, H6M chest
  strap fw V5.0.18, on Linux/KDE Wayland. Other trainers that speak FTMS should work; they have not been tried.
- **Strava is written to, never read from.** The upload asks for `activity:write` and nothing else, so the app
  cannot know what is already on the account — it goes by the upload's own answer and by what it noted locally.
  Whether Strava's live upload endpoint honours the `sport_type` the app sends shows on the next upload; if it
  does not, the activity's type is set on its own page, which the ride list's picture square opens.
- **Not built, and deliberately:** ERG workouts and a workout editor, a FIT encoder, the KICKR CLIMB, the
  Wikipedia points of interest, the emoji panel, and a second language (the app, its code and this file are
  English).

## [0.10.0] - 2026-11-14

### Added

- **The glider view's opening stretch has speed lines.** Until the first gate is anywhere near (it stands
  1 250 m out), the picture showed a rider nothing but scenery and three numbers — so a few pale **streaks** now
  scroll past at the ride's own speed. They are laid out like the gates (one every 130 m of road, placed by a hash
  of their own number), which is what makes them move at exactly the pace of the ride: a metre is a pixel, so a
  streak that passed passed because the rider rode it. They are longer and brighter the faster he goes — the one
  speed cue a picture of a moving world cannot give on its own. They **belong to the road before the first gate**
  and end with it: the last streak stands short of the gate, so the layer runs out of the picture streak by streak
  rather than being switched off on the frame the gate appears. They are also a **corridor into that gate**: a
  band centred on its opening — wide where the stretch begins, narrowing to exactly the opening's height by the
  time the gate is reached, with the individual lines scattered inside it — so there is something to aim *between*
  and the stretch teaches the aim it ends on, with the scatter kept where there is still room to correct it. The
  lines are paler than the gates they lead to, and palest at a crawl, because a hint must not win over the thing
  it points at.

- **The manual says what Home Assistant's *"no longer has a state class"* message means.** The entities that can
  be empty (heart rate, the delta against the best ride, the batteries, the signal strengths) stopped carrying a
  `state_class` in 0.5.0, for the reason the same page gives — an entity that can be empty would answer its honest
  `unknown` with *unavailable*. Home Assistant had already written long-term statistics for them and now reports
  the change; [the page](docs/home-assistant.md#traps) names the message, says plainly that nothing is broken and
  nothing has to be published again, and where to clear it (**Developer tools → Statistics**).

- **A route editor: design a virtual route instead of writing its file.** `n` in the virtual-route picker — or
  the *New route* button in its foot — opens a page with a name, an optional note and a list of stretches
  (distance in kilometres, gradient in percent), with the app's own picture of the gradient under them on the
  fixed axis, and the total (distance, metres climbed, how many stretches) below it. `Save` (or `s`) writes the
  file into `<data_dir>/virtual-routes/` and answers with a box that names it: a new route is numbered after
  the ones already there (`09-evening-6-km.toml` …) so the list keeps its order, and an edit is written back
  into **its own** file. `e` on a row opens that row — a built-in session too, because it is a file like any
  other. What cannot be saved is refused in the foot with a sentence and nothing is written: a route needs a
  name and at least one stretch, and the last stretch cannot be deleted. What a ride's best time hangs on is
  the shape, so changing a stretch of a route that has been ridden leaves its old best times on the old shape —
  the page's manual says so. The name and the note stand side by side and are a control tall, the picture is
  pinned above the foot while the stretches scroll under it, and *New route* in the picker's foot is the same
  size as *Choose* beside it.

- **The route can be designed in its own picture.** A drag inside a stretch raises or lowers its gradient on the
  fixed axis in half-percent steps; a drag on a boundary moves the line in 100 m steps, one side giving way to
  the other so the route stays as long as it was and neither side falls below 0.05 km. The cursor says which
  one is under the pointer, boundary lines are drawn so they can be found, and an amber line follows a dragged
  stretch. `ctrl+z` takes the last change back — one step per change, a drag counting as one, the last fifty
  kept.

- **A stretch boundary in the editor is a handle, not a hairline.** The line is drawn in the app's amber and
  ends in a round knob at the top of the picture, so it reads as something to take hold of — and cannot be
  confused with the kilometre grid lines, which are grey and have no knob.

- **The page-wide pictures carry a fine line at every whole kilometre** — the editor's shape and the picker's
  strip, drawn from one function (`profile::kilometre_lines`), so a stretch's length can be read off the picture
  it is drawn in. No line at the very end (the plate's own edge is there) and none on a route shorter than a
  kilometre.

- **The home screen shows the picked route as its own shape.** In front of the white route line stands the same
  small profile picture the route's row carries in the picker, instead of the blue triangle — a name says which
  route, the picture says what it is — and the line now stands a gap above the buttons that change the route.
  A file with no shape to draw keeps the triangle.

- **The picker draws the selected route's shape, page-wide, above its foot.** The row's thumbnail is a hint;
  the picture is the answer: the same columns, colours and fixed axis as everywhere else in the app, with the
  route's name, distance and climb under it. It follows the marker (`↑`/`↓` walks the shapes), it is the same
  picture the editor draws — both are sampled at 240 columns from one read of the file — and a route that does
  not parse, or a list with nothing in it, draws none.

- **Every virtual route's row carries a pencil and a bin.** The two squares at the right end of the row work
  the way the ride list's do — *edit* (`e`) opens **that** row in the editor, *delete* (`d`) **asks first**
  ("Delete \"Evening 6 km\"? The file … will be gone."), then removes the file, re-reads the folder and answers
  in a box. A square is not a row: pressing one never also picks the route. Nothing else is touched — a ride
  carries its own route name, and a route's best time and ghost hang on its shape, so they come back if the
  same shape is designed again.

- **The settings can put the shipped routes back.** The eight virtual routes are written once, so one that was
  deleted stays deleted; *Restore the shipped routes* in the *Routes* group writes back the ones that are
  **missing** and says how many — a file that is there is never overwritten.

- **A short session with a single bump in it, `One Climb 15 km`.** 10 km at 1 %, 1.5 km at 3 %, 3.5 km at 1 %
  — 180 m in all, and the rise sits where a rider who is not out to suffer wants it: in the last third, short
  enough to be got up in one go and followed by 3.5 km to roll out on. It is the gentlest thing on the list
  that still has a climb in it, and it slots in after `Rolling 40 km`, whose ten small rises are more work
  than this one.

- **A longer, gentler sibling of `Two Climbs 10 km`, the `Two Climbs 20 km` session.** 5 km at 1 %, 3 km at 4 %, 4 km at 1 %, 4 km at 3 %,
  4 km at 1 % — 20 km and 370 m, and the steeper of the two climbs comes **first**. That is the one thing
  the 10 km session does the other way round (5 % and then 6 %), where it asks the most of the legs that
  have the least left; and no stretch here is steeper than 4 %, so it is the gentler of the pair and stays
  a ride that does not need shifting for its own sake. It sits beside `Two Climbs 10 km` in the list, and
  like every profile it is a route of its own — the id comes from its elevation profile — so it carries a
  best time and a ghost from its first ride on.

- **Your own virtual routes: a folder of files, one per route — and the sessions that come with the app are
  files in it too.** A session is a name and a list of stretches, and until now the only ones that could
  exist were the ones in the code (`PROFILES` was a `const` of `&'static` strings, with `name: &'static str`
  and `stretches: &'static [Stretch]`), so a route the rider designed had nowhere to live. Now
  `<data_dir>/virtual-routes/` **is** the list, exactly like `<data_dir>/routes/` is the library: one `.toml`
  per route, `name`, an optional `note`, and `stretches` in `km`/`pct` — read every time the list is opened,
  so a file dropped in is a row without a restart, a file deleted is gone, and a file that cannot be read (or
  that asks for a gradient outside −10…15 %) is a **row that says why** in red and cannot be picked. The
  eight routes that ship with the app are the same kind of thing: they live in `assets/virtual-routes/`,
  are compiled into the binary and written into the folder **on the first start only** — the folder's
  absence is what says "first start", which is what makes deleting one stay deleted instead of coming back.
  The order of the list is the order of the file names, the one order a directory does not have, so the
  shipped files carry a number in front (`01-flat-20-km.toml` … `08-ramp-10-km.toml`) — the list runs easiest
  first. What used to borrow a `'static` profile (the route picker, the history's route lookup, the ride
  view's own list) now takes the session **by value** from that one folder, so there is no second definition
  of a route anywhere. One test pins the **route id** of all eight, which is what a ride's best time hangs
  on: a typo in one of those files would otherwise orphan every best time on that session, in silence.

- **A gate in the glider view says whether it was met.** Its edge — and, tinted, its body — is the cabinet's cyan
  while the gate is still coming, **green** for one flown through and **red** for one missed, so the last gate is
  read without reading a number. The verdict is kept for the gates that are still on the picture
  (`Flight::verdict`, kept for the dozen gates a wide window can show), which is what lets a passed gate keep
  saying it while it fades.

- **A ride the app drove cannot go to Strava, and says so with a lock.** `--simulate` (headless) and a window
  ride with no hardware at all (`--no-ble`, `--speed` as much as the 180 W demo) have nothing *ridden* on them —
  the speed is a flag, the power a constant — so an activity made of one would be a training session that never
  happened, told under the rider's own name. Such a ride is marked as the app's own in its own sidecar
  (`RideMeta::simulated`: set from `live()` where the recording is opened, and from `--simulate` on the headless
  path — a `--replay` of recorded inputs is **not** marked, those numbers were ridden), and the ride list offers
  no way up for it: where the upload square would be there is a **padlock** (`ui::icons::LOCKED`) — on the manual
  square as well where that is the one switched on — greyed, not pressable, with the reason in its tooltip.
  A padlock rather than a greyed cloud, because the row already uses grey for *done* (the tick beside an uploaded
  ride), and "not now" and "never" are different answers. Everything else about the ride still works: it can be
  picked, exported, given a picture and deleted. A ride ridden on a trainer carries no mark and is unaffected —
  and neither is a sidecar written before the field existed, where `serde(default)` means "ridden", the honest
  default for the rides that do predate it.

- **The reference ride is on the elevation profile now, not only on the map and the distance bar.** The
  profile strip stands a **ring** in the route's own colour on its own line where the best ride on this
  route was at this moment — so "how do I stand against that ride" is readable with the map out of view, in
  the ride view's panel and in the compact HUD alike. It is the same mark, from the same figure, the map's
  ghost and the distance bar's marker are drawn from, and the ring is drawn *under* the playhead so a rider
  who has caught the reference is never hidden by it. The shape now lives in one place (`ui::ghost::ring`),
  which the map and the distance bar draw through as well. (The view-by-view pages claimed such a marker on
  the profile all along — the code did not draw one; it does now.)

- **A ride can go up to Strava without the API application.** With `[strava] enabled = false` — the API
  upload's switch — the ride list's rows offer a **manual** square in its place, which shows the ride's own
  TCX in the file manager, selected, and opens Strava's own file
  uploader (`strava.com/upload/select`), so a rider with no API application (and no subscription) still gets his
  rides up by pressing *Choose files* there. The app sends nothing for it and therefore cannot report back: no
  tick appears. It does write one local note into the ride's own sidecar — *that the app showed the file and
  opened the page*, never that the ride arrived — so the row greys the manual square out afterwards while the
  API square stays pressable. An API upload on the same ride is no answer either, measured on 2026-11-08: it
  came back with an activity id and no `duplicate`, so whether Strava made a second copy is not visible from
  the app — its question therefore names the hand-over and its date first. The square is the **fallback** and
  is shown when `[strava] enabled` is **off**, the *API* upload's switch; with the API upload on, the row
  carries that square instead.

- **A ride's picture now comes with the page it belongs on.** The ride list's **picture** square still draws the
  card and shows the file in the file manager, selected — and where the ride is already on Strava it opens that
  activity's edit page in the browser as well, so the file and the **Media** box it goes into are on screen at
  the same moment. A ride Strava has not seen has no page of its own, and only the file manager opens.

- **The Linux release is built in CI and comes as a tarball and a one-line installer.** A tag push now builds on
  GitHub's runners instead of on the author's machine, and the release carries
  `rustbike-x86_64-unknown-linux-gnu.tar.xz` (the binary plus README, CHANGELOG and LICENSE) and a
  `rustbike-installer.sh`: the script fetches the tarball for the machine it runs on, checks it against the
  sha256 embedded in itself, and puts the binary in `~/.local/bin`. Built on Ubuntu 22.04, so it wants glibc
  2.35 or newer; Windows and macOS are not built yet.

### Changed

- **The home screen runs under the app's own style too, and its hint lines are a tier smaller.** It was the last
  page on egui's defaults — the difficulty slider and the fields beside it now wear the app's navy and radius
  like every other control. The sentence under a row of chips ("surface gravel (crr 0.012 = +1.2 % constant)")
  is set at a new `HINT_PT` (12 pt) instead of the body's size: it explains a choice, it does not compete with
  it. The page is a little taller for it, so a window shorter than about 1000 px scrolls to the view row.

- **A picker runs under the app's own style.** It was the one page that did not: its list, its scroll bar and
  its separators wore egui's defaults while the same controls on the settings page wore the app's navy — the
  page looked foreign next to the others. It is wrapped in the style now, like every other page.

- **The picked row of a list is the amber plate with dark writing on it, and the hover is a whisper.** The
  table sets the selection colours itself, so the picked row is the same amber in the ride list and in both
  pickers (a picker applies no style, and egui's own blue selection was what it showed); its writing takes the
  dark ink of that plate, while a row with a colour of its own — a file that cannot be read — keeps it. The
  hover of a control is now a step lighter than the resting plate instead of a fifth of the way to white, and
  its edge a step lighter too.

- **A hovered or picked row of a list is one surface too.** The plate's edge is drawn in its own fill colour
  instead of the lighter hairline the style gives a hovered control, so a row under the pointer is a plate and
  not a plate with a line around it — the same rule the buttons follow.

- **The chosen chip is the app's amber with dark writing on it, on every page.** It used to take its plate from
  the page's style, and the home screen applies none — so the same chip was amber on the settings page and
  egui's blue on the home screen. The chip now sets the colour itself, and the small triangle that stands in for
  a missing route picture wears the same amber.

- **A chip keeps 5 px more air on each side of its words.** The surface and view chips of the home screen stand
  a little wider around their labels, on top of the button padding every control has — a chip is one word with a
  mark, and without the air it read as a button squeezed around its text.

- **A button with a mark keeps 5 px more air on its right.** The plate ends a little after the words instead of
  exactly at them, so a label no longer looks crammed against the edge. egui's button padding is symmetric, so
  the room goes into the label's own box (the whole of it lands on the right); both icon buttons of the app are
  built from that one helper.

- **A filled button is one surface.** The hairline that used to be traced around every filled button (and
  around the small square a list row carries) is now drawn in the button's own colour, so the shape reads as a
  single plate; the outlined button — the way out of a screen — keeps its grey edge, because an edge is all it
  is.

- **The difficulty on the home screen is a slider.** It was two keys (`+`/`-`, 0.05 a press) and one small line
  of prose that said the number — so the value could be changed without anywhere showing which value it was,
  and it was the only choice on that screen without a control of its own. The row now carries the same slider
  the settings page has (0.10 to 3.00, stepped by 0.05, "1.25 x"), the keys move the very same value, and the
  bounds and the step live in **one place** (`config::DIFFICULTY_RANGE`/`DIFFICULTY_STEP`) — the keys used to
  reach 0.1…3.0 while the settings page's slider stopped at 0.5…2.0, so a ride set up high came back lower
  the next time that page was opened.

### Fixed

- **The shifting hint counted gears this ride does not send.** It said "about 2 gears easier" for a road that
  steepens by 1.5 % per step — a constant of its own (`SHIFT_PCT_PER_GEAR`) — while one gear is *sent* as 0.4 %
  of gradient (`[shifting] gear_resistance_pct`). So it asked for two taps where the trainer needed six, and a
  rider who turned two could not tell that anything had happened; the honest reading of that is "the gears do
  nothing", which is not what the app does. The count now comes from the config, in the gears the ride actually
  sends (2.5 % of change at 0.4 % per gear is six of them, at a gear worth 1 % three), and a ride with the
  gears switched off shows the size of the change instead of inventing a number.

- **A ground stall is no longer announced as a missed gate.** The glider view's corner wrote *MISSED* for both of
  the two things that cost the streak: a gate flown past outside its opening, and the glider flown into the ground
  (or the sky). So a rider who had not pedalled yet — the glider sinks when nobody pedals — was told he had missed
  a gate that was a kilometre away and not in the picture at all. The notice now carries its reason
  (`glider::Notice`: *MISSED* / *STALLED*), and *MISSED* can only appear once a gate has actually been missed.

- **The glider view no longer drops a gate the instant it is flown through.** A gate was drawn only while it was
  still *ahead* of the rider, so it vanished right at the glider's column — exactly where its answer was earned,
  and that answer is the only feedback the view has. Passed gates are now drawn too, behind the glider for as long
  as any part of them is on the picture, and they **fade out towards the picture's own left rim**: full at the
  glider, gone once the gate's last pixel has left by the edge, so a gate leaves instead of blinking out. A gate
  **arriving** was dropped until more than half of it was already inside the picture, so it appeared as a hard edge
  about half its own width in; it is now drawn from the moment its leading edge crosses the right rim and comes up
  to full strength over 40 px of road — a much shorter fade than the way out, because arriving is news. The rule at
  both ends is one: a gate is drawn exactly while some of it is inside the picture, and its **strength** is what
  fades. Which gates a frame draws follows from **the picture's rims** — the road it covers, one gate either side —
  and not from a count of gates: a count is a distance, and with four gates ahead drawn by number a gate joined the
  drawing only once the rider was within that distance of it, which on a window wider than 1 000 m was well inside
  the picture — so it arrived at full strength, half-way up the screen, instead of at the rim.
  The verdicts the drawn gates need are kept for a dozen of them (`VERDICTS_KEPT`, a handful of numbers), since how
  many stand in view depends on the window's width.

- **A glider ride starts on an empty picture.** The first gate stood one spacing out (250 m) in a picture about a
  kilometre of road wide, so three or four gates were already hanging in the middle of it the moment a ride began
  — a game that was already running. The first gate is now **1 250 m** out (`GATE_FIRST_M`), so every gate arrives
  the way the others do: from the right rim, fading in. The layout is a constant rather than a share of the
  window's width, because the flight judges a gate by the *distance* passing it — gates that moved when the window
  did would be judged twice or not at all. The inverse of the layout (`gate_index`) moved next to it for the same
  reason `travelled / 250` was right only by accident.

- **`--speed` is now the speed the ride is actually driven at.** `--no-ble --speed 60` announced "driving the
  route at 60 km/h" and then ran at the demo's fixed 180 W: the synthetic inputs carried a speed *and* a
  power, and the engine computes its speed from the power whenever there is any, so the flag meant nothing.
  The inputs now name a power only in the plain `--no-ble` demo (where no speed was asked for); with
  `--speed` the ride is driven at that speed exactly and no power is invented for it — the choice
  `record::simulate_frames` already makes for `--simulate`, and what makes the documented comparison real
  (plant a 60 km/h reference with `--simulate`, then ride at `--no-ble --speed 50` or `70` and watch the
  ring). Worth knowing: with `--speed` the power readouts are empty, because nothing simulates watts.
  The fallback inputs also existed **twice** — one copy for the frame that drives the ride, one for the
  HUD/MQTT — so a ride could be driven by one number and drawn from another; there is one owner now.

- **An uploaded ride is now a *VirtualRide* on Strava, not an outdoor ride.** The upload asks for the activity
  type explicitly (`strava::SPORT_TYPE`, sent as the `sport_type` field) instead of leaving it to the TCX,
  whose `Sport="Biking"` became a plain outdoor *Ride* — a wrong label on a session that was ridden on a
  trainer. The type is one value, so it is `VirtualRide` and not `GravelRide`/`MountainBikeRide`: the surface
  (gravel, MTB) is what the activity's name carries. The code comment and the documentation that claimed the
  upload endpoint had no field for the activity type are corrected — with the caveat that Strava's own two
  pages disagree about the field: *How to Upload an Activity* documents `sport_type`, the endpoint's reference
  lists it nowhere. Whether the live endpoint honours it is therefore not verified here and shows on the next
  upload; if it does not, the activity's type is set on its own page, which the row's picture square opens.

## [0.9.1] - 2026-11-07

### Added

- **The manual has a [Strava page](docs/strava.md) for a rider rather than for whoever reads the code**: the
  one-time setup step by step (a subscription is Strava's own prerequisite for an API application, the
  application's one field that matters is the callback domain `127.0.0.1`, the two values go into `[strava]` in
  a file of your own and nowhere else), the first upload with what the browser asks and what the foot says, and
  the tips that are easy to miss — nothing is uploaded twice (Strava's own `duplicate` answer included), what
  lands on Strava and what cannot, that the connection is a `0600` file whose deletion is how you disconnect,
  and where the rate limits are. The pages that carried pieces of it
  ([configuration](docs/configuration.md#strava-uploading-a-ride),
  [troubleshooting](docs/troubleshooting.md#nothing-arrives-in-strava), [the card](docs/card.md)) now point at
  it instead of repeating it.

## [0.9.0] - 2026-11-07

### Added

- **A ride can be uploaded to Strava, from the row it is listed on.** The ride list on the start screen
  (`h`) ends every row in three squares — an **upload**, a **picture** and a **delete**, each in a column of
  its own, each a single pictogram with the meaning in its tooltip and the word in the heading above it.
  None has a keyboard shortcut: the things that act on a single row are pressed on that row. The upload asks
  first — the box names the ride in the row's own words and says what the activity will be called — and a
  ride Strava already has wears a **tick**, greyed out, where its button was, so nothing is ever handed over
  twice. The upload always marks the activity as **ridden on a trainer** (`strava::TRAINER`): the app is for
  rides on a trainer and they say so, and the activity *type* cannot be set from an upload at all — the
  endpoint has no field for it and Strava reads the type out of the file, where a TCX saying
  `Sport="Biking"` becomes a ride. The permission is asked for once, in the browser, with
  **`scope=activity:write` and nothing else** — no read scope, no athlete name, no
  list of activities — and the token lands in `<data_dir>/strava-token.json` (`0600`), never in the config
  and never in a ride's file. The upload runs in a worker of its own, so it survives closing the list and
  starting a ride; the archive is marked only once Strava has answered that the file became an activity
  (the upload endpoint only queues it — `GET /uploads/{id}` is what says so), which is what makes a failed
  or interrupted upload repeatable. Configured in `[strava]`: `enabled`, `client_id`, `client_secret`,
  `redirect_port` — and the settings page's *Strava* group carries the switch
  beside a **report** of the connection (*no API application yet*, *not connected*, and a bare *connected* —
  the state, not a countdown), while the client id, the secret and the token stay out of the page
  entirely.

- **A finished ride can be given a picture of itself — a card.** The mark, six numbers (distance, time,
  climbed, average and maximum power, average heart rate) and the route's own profile, drawn by the app as a
  **PNG** in the export folder under the ride's own name, and set in the face and the colour ramp the app
  already carries (the ride list's strip: 180 columns of ridden distance, its gradients' ramp, its level line).
  It is drawn *after an upload that Strava accepted* — the line in the foot then names the file — and any time
  with `cargo run -- --card <ride>`, which needs no window and is how the picture is looked over **before**
  anything is uploaded. **Why a file and not an upload:** Strava's API takes no media — `POST /uploads`
  carries the activity file and nothing else, and pictures are behind the partner API — so the app draws the
  card and the rider hangs it on the activity by hand. The renderer is a pure function over a ride's own
  values (sidecar for the numbers, journal for the profile), testable without a window: a test renders a card
  and holds its pixels, and the layout is checked against the face it is set in. **The row draws it too**: a
  third square, between the upload and the delete, writes the card and shows it in the file manager —
  *selected*, so the next gesture is a drag onto the activity's Media box on Strava. It is the one per-row
  control that needs no Strava (the card comes from the ride's own files) and the only one that asks nothing
  (nothing is changed, nothing leaves the machine); under a test run no window is opened by it, so the suite
  can drive it.

### Changed

- **The ride list's *Delete* moved out of the foot and into the row it deletes.** `d` and the *Delete*
  button beside *Choose* are gone; the row carries its own square, so an action that only ever applies to
  one ride stands on that ride. The foot keeps what belongs to the **page** — taking a route, and the way
  out — and `d` on this page no longer means anything (it is still the resistance inside a ride).

## [0.8.0] - 2026-11-07

### Added

- **The heart rate is a big number in the compact HUD.** It used to be the only entry on a small line
  under the numbers, at a third of their size — a value nobody reads from the saddle. It is one of
  **seven** cells now (speed, watts, cadence, heart rate, time, distance, gear), with a dash when no
  strap is reporting, and the small line is gone with the value it carried. Two consequences, both
  measured rather than guessed: the default window is **780 × 210** instead of 660 × 180, so all seven
  still sit on one row, and the mode's minimum is **414 × 210** — 414 px is the narrowest width that
  lays seven cells out in two rows, 210 px is those two rows plus the progress strip. The row's fit now
  counts the gaps between the cells: it used to promise a cell `available / n` while the cell kept
  `(available - gaps) / n`, 8 px short, which was invisible at six cells and an overlap at seven. A
  window that is already wider than the minimum keeps its own size; a HUD dragged narrower than 414 px
  opens one row wider (`MIN_W`), which is the one size this change takes away.

- **A ride can be deleted out of the archive.** The ride list on the start screen (`h`) offers it on the row
  the marker is on: `d`, or a *Delete* button beside *Choose*. It asks first — the box names the ride in the
  row's own words (`2026-10-24 10:49 · Falkenstein - 14.7 km`), and *Keep* or `escape` leaves every file
  where it is — and answering *Delete* takes **the whole ride**: its TCX, its record and the journal it was
  written through. One ride is three files, and a rider who deletes a ride means the ride: the sidecar *is*
  the index the list is built from, so a leftover one is a row that comes back on the next look, and a
  leftover journal is a file nobody can see again. The sidecar is therefore deleted **last**, so a deletion
  that fails half-way leaves a ride that is still listed rather than a row whose ride file is gone. The list
  is then read again, and the marker stays where the rider was — "that one too" should not be a hunt through
  the list every time. The list inside the **ride view** does not offer it: there `d` tunes the resistance,
  `enter` would end the ride, and a box would take the window back out of the compact HUD mid-ride, so that
  list stays a look-up.

- **Importing routes asks the desktop, not the config.** The *Import routes* button moved out of the
  page's foot into the **Routes group of the form**, where the line about importing used to stand, and it
  now opens the **system's own file dialog** (through the XDG desktop portal, the first new dependency in
  this project — pure Rust, no GTK) instead of copying out of a directory named in `config.toml`. So the
  rider picks the folder his routes are in, and `[paths] import_dir` has nothing left to say and is gone
  (a line left over in an older file is ignored). The dialog's own memory of the last directory is what
  remembers it — nothing of the app's to go stale. Beside the button the group says **how many routes the
  library holds**. A desktop without such a portal has no dialog to offer, which is why that is asked
  *before* the button leads anywhere: the line then says `this desktop has no file dialog to import with`
  rather than a button that does nothing. Verified non-visually: the dialog itself cannot be pressed from
  a test, so the tests drive the copy behind it, the group's button (which asks — `SettingsAction::Import`)
  and the count; the choice of the folder is the rider's to check.

- **The home screen's head is the mark, not its printed name.** The artwork stands at the top where the screen
  used to write "rustbike" in 42 pt, and the line that sat under it (`pick a route, the surface and the view,
  start the ride`) is gone with it — the sections below say the same thing in the order a ride is set up in, so
  the head is the mark and nothing else. The wordmark is *in* the picture, so a label under it would say the
  name twice. It is decoded from a PNG compiled into the binary (egui has no SVG renderer, and one picture that
  never changes is not worth a dependency) and uploaded once per screen; the printed title survives as the
  fallback for a picture that will not decode, because a headless home screen is worse than a plain one.

- **A logo, and a credits section that names what this app was built on.** The artwork — a bike on a trainer,
  under a radio wave, with the wordmark — was designed by **Gemini** and reworked by **Nico Todesko**, and
  ships as **two** files, one for each background: the white in the wordmark and in the wave would disappear
  on a light page, so the README picks between them with the reader's own colour scheme. The credits are the
  other half of the same thought: they name the projects this app is assembled on — pySwitchbot (the SwitchBot
  frames the fan speaks, copied as a protocol), BikeControl (why a trainer ignores the gear ratios an app
  sends) and the FTMS references behind the slope.

### Changed

- **Every button carries a mark, and the seven drawn pictograms are gone.** The app now brings Material
  Symbols as a **font** (`egui_material_icons`, the project's second new dependency) and lays its glyphs out
  as an atom beside each button's name: *Start ride*, *Connect*/*Disconnect*, *Config*, *Quit*, *History*,
  *Real route* / *Virtual route*, *Choose*, *Delete*, *Back*, *Save*, *Import*, *Export* and the HUD's
  *Full view* all carry one, with a **light padding** between mark and name (egui's own gap is the gap of a
  checkbox and its label; a button's mark stands a little further off). The box of a dialog keeps its two
  words bare on purpose: *Keep* and *Delete* are a sentence's two answers, and a tick beside one of them
  would say which answer is "good".
  The honest cost, measured: **+1.5 MB in the binary** (the filled face is 1.54 MB for the marks the app
  draws), and the set has **no glyph for stones, a glider or an arcade floor** — those three are the
  nearest glyph, not a drawing of the thing. What that buys: the whole app in one icon language, and 3672
  glyphs where seven drawings were.
  One trap paid for on the way: epaint does not draw a hole for a font family it does not know, it
  **panics** — and the family has to be registered **before a context's first frame**, so a widget cannot
  do it lazily while it draws. The face is installed in `main` for the window and by
  `style::headless_context()` for every test harness (all 90 of them go through that one function now).

- **The two choice rows are normal buttons now**, the same widget as the settings page's switches
  (`Button::new(..).selected(..)`, framed in both states, the chosen one on the amber) instead of
  hand-built chips — so "pick one of these" looks the same on the home screen as in the config, and the
  app has one kind of selectable control instead of two. The seven hand-painted shapes (a road band, a
  scatter of stones, a mountain profile, a pin, a distance bar, an arcade floor, a glider's triangle) are
  replaced by glyphs of the same set. Their **size is their own** and follows `text_scale` — the writing at
  `CHIP_PT`, the box at a control's measure plus the frame's padding — because the first version read the
  style's *button tier*, and the home screen applies no style: the row came out at 13 pt in an 18 pt box
  whatever the rider's scaling was (measured: 61.6 × 18 pt where a chip had been 35).

- **The Connect button lives in the connection column.** It used to be the first thing in the foot, beside
  *Start ride*, with the verdict (*ready*, or *waiting for the trainer*) trailing it — a switch for the
  hardware in the strip that is about the page. It stands on the right now, in the column of the devices it
  wakes, **under the rows it opens**, with the verdict above it. The foot keeps what belongs to the page:
  *Start ride*, *Config*, *Quit* and the line about the last answer. The note under the rows lost its
  pointer with the move (*nothing connected yet - press Connect* → *nothing connected yet* — the button is
  right below it), and the coarse *waiting for the trainer* is gone with the foot's copy: the column's own
  line (*waiting for the trainer to accept the slope*) says the same thing more precisely. `o`, the tooltip
  and *Disconnect* are unchanged; a measured test pins the place (the label is right of the window's
  middle and below the column's heading), so it cannot drift back into the foot.

- **Saving the settings answers in a box, and the page's foot stops naming the file.** *Save* (and `s`)
  wrote the file and left a line under the buttons — `…/config.toml  -  only what you change is written,
  in place`, and `saved ui.text_scale` beside it — where the one thing a rider was looking for (the path
  of the file that was written) sat as small print, and the sentence about the writer was a claim about
  the app's own text rather than about the save. Both are gone: the file it wrote and the keys that went
  into it come back as a **box over the page**, read away with **OK**, which is where a path belongs — it
  is an answer to a keystroke, not a state of the page. The page's foot keeps what it is for: the reminder
  that something is unsaved, and what a key capture took. A save with nothing to write answers too
  (*Nothing to save*) instead of leaving the keystroke unanswered, and `s` and the foot's button are now
  the one call, so neither can say something the other does not.

- **The speed is computed from the rider's power.** The trainer's reported speed is **slope-blind**: metres
  per crank turn stayed at ~7.1 whatever the gradient (measured on the rider's own journals, 2026-10-31), so
  a ride showing it showed the same number climbing as on the flat — the reported "unrealistic speed" was
  that number, and uphill it was off by four times. The speed is integrated instead:
  `m·dv/dt = P·η/v − m·g·sin α − ½·ρ·CdA·v²`, from what the rider actually pushes, with the mass and the
  drag area from `[rider]` (new key `cda_m2`, 0.40 hoods / 0.32 drops; `ρ` and `η` are fixed). It is the
  ridden speed that moves the ride along the route, that fills the session's moving time, that the HUD, the
  views and MQTT show, and that the journal and the TCX carry; the trainer's own number is written beside it
  as `trainer_speed_kmh`, because it is the evidence for why none of this is read from the device. **No
  rolling resistance of its own** — the surface is already in the gradient the trainer is sent, and charging
  it twice made the same ride 2–9 km/h slower than the rider rides it. A descent is capped by a second new
  key (`max_descent_kmh`, 55 km/h): a rider brakes, and the model would otherwise run to its terminal speed.
  Without power — the `--no-ble` demo, a ride with only a strap — nothing can be computed, so the reported
  speed is used there and there alone. **Verified non-visually** against the rider's own recording of a real
  route (14.7 km, +411/−523 m): replayed through the engine at his own watts, the ride lands at flat ~28 km/h,
  8–12 % at 5–6 km/h and 40–55 km/h downhill, against his outdoor ride on the same file at 27, 6–7 and 41–48.

- **A spike at a route's first point is dropped before the elevation is smoothed.** The smoothing is a moving
  average, and an average cannot kill a single outlier — it spreads it over its window. At the *first* sample
  of a file there is nothing in front of it to average against, so a route export that begins 114 m too high
  (his own Falkenstein file does) became a **−45 % gradient** at the start: the app ramped the sent gradient
  towards it and the physics, told a 19 % descent, ran the bike to its 55 km/h cap on flat ground for the first
  half minute — measured on his recorded ride (61,6 min for the route, of which the first kilometre took 1,9
  against 4,0 outdoors). A **median over the same window** now runs in front of the average, so a lone spike is
  dropped wherever it sits; the ascent/descent figures of that route go from +396/−411 m to +398/−394 m and no
  sample of a replayed ride exceeds ±25 % any more (was six). **One consequence to know about:** the route id
  is a hash of the profile, so a route whose profile changes gets a **new** id — the best-time comparison
  against rides recorded before starts over for those routes. That is what the id is for (a comparison against
  a different profile would be meaningless), but it is one reset, not a silent one.

- **A button's key is in its tooltip, not in its label.** Every label that carried one now says only what the
  button *does* — "Connect (o)" was a button named after a key — and the key it also answers to is a second,
  smaller fact, one a rider needs once on the way in, which is what a tooltip is for. The buttons that answer
  to a key all carry one (`shortcut`), and so do the two things on a page that need a sentence: a surface chip
  whose view cannot draw it, and a list row that could not be read. **All** of them are drawn through one
  helper, because a tooltip that carries a key and one that carries a sentence have to look like the same
  thing — the key's own line reads `Key: o`: the page's own navy at 92 % over the page, a hairline, an 8 px corner (a step rounder than a control,
  because it is not one), a soft shadow, a little more air than a button has — and it wears the rider's own
  text size, which `on_hover_text` would not have. **The size is one constant for every tooltip**
  (`style::TIP_PT`, 12 pt — a step below a list row's `ROW_PT`, and the same tier as a form field's help
  line): a key or a reason is a fact read in passing, not a row, so it is not drawn at the size of the list
  row it hangs from, which is what `ROW_PT` made it ("jetzt noch die Schriftgröße aller Tooltips kleiner").
  The keys themselves have not moved: every one of them still
  works.

- **A choice on the settings page is a control, and a checkbox's box follows the text.** Two halves of one
  thing the page was doing to itself. A toggle (`no`/`yes`, `off`/`on`, the units, a device's purpose) was
  egui's `selectable_label`, which paints *no* frame at all while it is not chosen — so the unchosen half of a
  row was bare words beside a chosen one wearing the amber, and only one of the two looked pressable. Every
  one of them is now drawn through `style::toggle` (a selectable *button* that asks for its frame in both
  states), so the resting half keeps the plate and the hairline out of `widgets.inactive` — the same control
  one tone down — and the chosen one the amber, unchanged. The label keeps the size it had: the style's own
  button tier, a step below `CONTROL_PT`, because a toggle stands beside a page's fields rather than beside
  its action button. The two checkboxes under **Fan** were worse off:
  egui's box is a fixed 14 px out of the box, so at 1.5 × the text size the writing grew and the box did not,
  a 14 px tick sitting in a 57 px cell with padding nobody could see. The box is now drawn from the root size
  (`CHECKBOX_EM`, 1.4 rem) and scales with the rider's text like every other measurement on a page, while the
  cell around it stays a control tall: the difference is the padding that gets clicked. The `selectable_value`
  items *inside* the shifter's dropdown are left alone — a menu is a list of items, not a row of controls.

- **The foot of a page leaves the page's own air above its controls.** The panel ends at the page's edge, so
  the room below its last line was already 22 px of page background — while the controls began 6 px below the
  line where the content stops, which is a foot a rider reads as "the buttons are glued to the top". Both sides
  now carry the page's padding, and it is the page's own number (`PAGE_PAD`): one rule in the shared
  `foot_panel`, so the home screen, a picker, the ride list and the settings page have it by construction. The
  ride list keeps its six pixels only while a fault line stands above the controls.

- **The pages say less about themselves.** Neither picker carries a sentence beside its heading any more: the
  rider's own files never needed one (*a GPX or TCX file of your own — a place that exists* told him what the list
  already shows), and the sessions' (*a built-in session — a generated line with no place behind it*) answered a
  question the **map chip** answers where it matters — on the screen where a rider tries to draw that map. Two
  pages also lost their foot's hint lines: the picker its keys line and its two paths
  (`library: …   import: …`), the ride list its keys line and the one naming the rides directory. All of it was
  either what the list already shows or where the app keeps its files — the settings page's business — and a keys
  line would have to be kept true every time a button appears or disappears („kann Raus - ist nicht immer wahr
  und jetzt unnötig"). A **fault** in a foot stays where it was: that is the page's own state, not a hint.

- **Both picker tables run the full width of the drawing area**, as the ride list does. The sessions' three
  columns used to stop at a measured width, on the theory that three numbers stretched across a wide window sit a
  hand's width from the names they belong to; against the two other lists that read as a *different* table rather
  than as the same one held narrower.

- **The *Back* button sits at the right end of the foot on every page.** On the pickers and the ride list it stood
  beside the page's own action; the settings page already had it over there. "The way out" should be one place on
  every screen rather than a place per screen, which is what the shared helper has been saying all along.

- **The ride list's count and total is a caption for the table.** It stood in body size beside the *History*
  heading, where it read as part of the heading and took the width the table's own right-aligned numbers are read
  against. It is small print at the **right** end now, a few pixels above the line the table stands on.

- **The README says where to calibrate the rolling resistance — and stops quoting the trainer's number as the
  app's own.** The surface's cost is a *constant* surcharge, so a route with real climbs hides it (2 % against
  8 % is a tenth of the load) while a route without any is decided by it: on a flat 17.8 km test route at 118 W
  of the rider's own power, `gravel` at 0.020 gives 18.0 km/h, the 0.012 default 21.8 and asphalt's 0.005 25.5 —
  against the 22.9 km/h he rode that route at outdoors. Calibrate on the flattest route, not the hardest. And the
  speed section had credited the app with a flat ~28 km/h, which is the slope-blind number the *trainer* reports
  (it travels beside every sample as `trainer_speed_kmh`); it now carries the measured climbs — 8 % at 7.3 km/h
  against his 7.2, 12 % at 5.9 against 6.0 on the same GPX. The Home Assistant reference still called the
  published speed the trainer's, which it has not been since the speed came from the power.

### Fixed

- **A reader is stopped when the screen lets go of it — and its exclusive grab with it.** Letting a
  reader go only dropped its *receiver*, and the loop ends on that only when the next key arrives — the
  **file** lives on the reader's thread, so the node stayed open, and with `shifter_grab` it stayed
  **grabbed**. *Disconnect* → *Connect* was then refused with "held by another process" — the process
  being the app itself — and the shifter row stayed grey until a restart (*"wird der Shifter nach
  disconnect nicht grün angezeigt/verbunden"*). The reader now waits with a 100 ms `poll` and a stop
  flag instead of a blocking read, and dropping it waits for the thread: the node, its grab and its
  thread end in the moment of the disconnect. The settings page's key capture, which opens the node
  exclusively for the same reason, is stopped the same way.
- **"disconnected" does not stay under the foot any more.** The foot's line is a *state* and speaks
  now; the word a *Disconnect* wrote was still standing there through the next connection
  (*"unter dem Start ride - button bleibt noch 'disconnected' stehen"*). A connection that starts
  clears it.

- **A handlebar remote whose device is re-created is found again — and it says so when it is not.** The
  reader resolved `/dev/input/eventN` **once** per app start, and `follow()` returned **silently** on a
  read error. A Bluetooth keyboard that drops and reconnects comes back as a *new* node: the old handle
  failed, the reader ended, and the app went on showing the remote as connected while every paddle press
  disappeared — the report was *"nach einem manuellen disconnect wird die Schaltung nicht neu verbunden;
  ich starte dann die app neu und der shifter wird sofort grün angezeigt"*. The reader notices the end of
  its channel now, says so (`remote: … went away (the device was re-created?) - looking for it again`), and
  looks the device up again — at most every two seconds, with the same search (and the same classifier)
  that started it; when it is back it says that too. The start screen repeats the search for a configured
  remote every five seconds while it is not there (a radio that is still coming back is usually there a
  moment later), and a lost reader no longer wears a tick on the shifter row: a green row over keys that do
  nothing was the misleading half of this.

- **A pinned strap that is not advertising names the strap that is.** The line read *the strap assigned in
  the config (…) is not in the scan - riding without one*, which is true and unhelpful: with a second
  strap on the chest the app is not failing to *detect* it, it is waiting for the one the config names
  (measured: a Polar went unfound while `[devices.roles] strap` still held the older H6M's address). The
  line now adds which strap **is** advertising (name and address) and where the pin is cleared
  (`[devices.roles] strap`). The rule itself is unchanged — an assigned address still replaces the name
  search, because connecting a *different* trainer than the one the rider named is the fault that rule
  exists to prevent.

- **A strap's lost contact is said once, not once a packet.** With the strap off the chest it repeats
  "no contact" at about a packet a second, and the session answered every one of them with its own line —
  25 identical lines in 17 seconds at the end of a ride, which is a wall where one sentence belonged. The
  contact is a **state** now: one line when the strap loses the skin, one when it finds it again.

- **The ride list announced itself in the foot, and the line stayed there.** Opening it wrote *history: 93
  ride(s) in /home/tobias/.local/share/rustbike/rides* into the screen's status line — a path, which is the
  settings page's business, and a count the table's own caption already carries. Worse, it was still standing
  there after a detour through the settings page, because the foot keeps a page's last answer and the settings
  page answers in the same place (its import's *3 routes saved* belongs there). The list now says nothing about
  itself: the rides are the answer, the caption above them counts them, and the line goes to the terminal. A
  directory that cannot be read is still said on the screen, and now in the colour a fault is written in.


## [0.7.1] - 2026-10-31

### Changed

- **Home Assistant hears from the app, not from a ride.** The MQTT publisher used to start with a ride and
  end with it, so the device card was unavailable between two rides and its discovery message (the version
  Home Assistant prints) only ever refreshed while riding. It now runs for as long as the app does: the ride
  supplies its numbers, and between rides the app publishes `idle`. A rider who switched MQTT on wants to see
  rustbike there, not a device that exists for the length of a ride — the discovery, and with it the version,
  is republished the moment the app starts.

## [0.7.0] - 2026-10-31

### Added

- **The fan has a row in the connection list.** It was driven but nowhere to be seen: the connection column
  on the home screen carries a `Fan` row beside the trainer, the strap and the shifter — the name it goes by,
  whether it is running and at what speed, and, when it cannot be reached, the reason in red. It is a row and
  never a step: a fan is not part of the handshake and cannot hold a ride up. Its worker moved from the ride
  view into the app's root for this, because a fan has to be visible (and switchable) *before* a ride and
  after one — one owner, the way the session has one.

- **The fan's levels are editable on the settings page.** A new *Fan* group: follow the watts, the damping in
  seconds, whether it is switched off when idle, and one row per level (`watts → percent`, `+ level`, `−`).
  Written as a TOML array through the config's own writer (`Setting::Toml`) — exactly because a curve written
  as a *string* is a curve the next start would refuse, the same way it once refused a quoted boolean.

- **The Bluetooth device list is ordered by what is nearest.** The radio reports devices in whatever order
  it happens to hear them, so a rider looking for the thing on his handlebar had to read a dozen rows to
  find it. Nearest first (strongest signal), then what the scan saw without a reading, and last the
  assignments the scan did **not** see — those are rows to check, not ones to assign from.

- **A fan that follows the watts.** A SwitchBot fan can be assigned on the settings page (purpose *fan*) and
  is then driven by the app itself over its own Bluetooth link — no hub, no account, no cloud, and no Home
  Assistant. The six bands and the rules are the ones the Home Assistant automation in
  [docs/home-assistant.md](docs/home-assistant.md) uses (10/50/100/150/200/250 W → 15/25/40/60/80/100 %, a
  band has to hold five seconds, only a change is sent, a pause keeps the airflow) and live in `[fan]`.
  One owner at a time ([Configuration](docs/configuration.md#fan-a-fan-that-follows-the-watts)).

  Measured on a real SwitchBot fan before any of it was written: its advertisement was read off the air
  (`0xFD3D` service record `7E 40 41` naming the model, manufacturer record `0x0969` carrying the state),
  its frames were taken from `pySwitchbot` (the library Home Assistant itself uses) instead of guessed, and
  the round trip was then carried out against the fan: asked for 55 % it said 55 %, asked for 30 % it said
  30 %. Its state is read by *asking* the fan, not from the broadcast — a cached advertisement in BlueZ can
  be minutes old, and two probes here proved it by reporting the speed the fan had before the command.

## [0.6.0] - 2026-10-31

### Added

- **A handlebar media remote as a shifter.** A cheap Bluetooth remote of the kind sold for phones is a
  *keyboard* to the desktop, and this app reads the same keys out of the kernel (`/proc/bus/input/devices`,
  `/dev/input/event*`): `[devices] shifter_name` matches a substring of the kernel's device name (not a
  Bluetooth address, and not the event node, which moves with every reconnect), `shifter_up_key` /
  `shifter_down_key` are the two codes (out of the box volume up / volume down), and `shifter_grab` holds the
  device **exclusively** (`EVIOCGRAB`) so the desktop does not turn the volume up while you shift. The
  settings page's *Handlebar remote* group lists what the kernel offers, learns the two codes from the
  buttons themselves and says whether the device is readable — and if it is not, it says which of the three
  reasons applies (no such device, no permission, held by another process). The reading needs permission: a
  udev rule grants it to this one device instead of opening every keyboard of the machine
  ([Configuration](docs/configuration.md#devices-the-handlebar-remote)). **Naming a remote also turns the
  app's own hunt for a missing shell off** — that hunt (three scans, ten seconds apart, only while nobody
  pedals) is what catches a Click v2 that sleeps until a paddle is tapped, and every one of those scans tears
  the running session down; with a remote in your hand the shifter is not missing. The two work side by side
  (both arrive at the same gear step), and **empty `shifter_name`** is how a rider goes back to the pucks
  alone.
- **Bluetooth devices: scan, assign, done.** A new *Bluetooth devices* group on the settings page starts a
  bounded scan and lists what the radio sees — name, address, signal strength. Under each device stand the
  purposes it can actually serve, read from what it advertises (*trainer* for FTMS, *strap* for the Heart
  Rate service, *pucks* for Zwift's controller record); a device that serves none of them says so rather than
  offering a purpose that could never work. An assignment is stored as the device's **address** in
  `[devices.roles]` and **replaces** the name search for that role: if the assigned device is not in the
  scan, the role stays empty and the log says which address is being waited for, instead of connecting a
  different device than the one that was named. A device that is switched off keeps its row (*not in range*),
  and nothing scans by itself — a press, one window, done.
- **A gear is resistance, not a ratio.** The trainer ignores the gear ratios the app sends (measured: the
  same metres per crank turn at every gear, with pucks and with a remote alike), so a gear is now sent as a
  **constant grade** beside the surface term — `[shifting] gear_resistance_pct`, 0.4 % per step by default,
  `0` switches it off. The start gear of a ride is the neutral point, which makes the numbers on the screen
  mean something at the trainer. [What a gear is here](README.md#what-a-gear-is-here-effort-not-speed).
- **Connect: the rider decides when the hardware is woken.** The connection lives on the home screen, in a
  column of its own on the right, and the session is opened by a button (`o`) rather than by picking a
  route. Picking a route deliberately does **not** connect: the trainer may be paired to the Wahoo app and
  the remote to a phone. The column shows one row per device with a mark that **stays** — a hollow ring while
  it waits, a green tick once it is in, a red cross for a device that was in and went away (the row keeps the
  name, so a rider sees which one) — and the trainer's tick means the ride can *use* it, handshake included.
  While a connection is being set up the column shows a spinner, because four seconds of a still screen look
  like a button that did not work. The same reader that shifts is opened here and handed to the ride, so the
  remote's grab never lapses between the two.
- **The connection outlives the ride.** A ride that ends hands the session and the remote back to the home
  screen: the next route starts on the same links, without a second handshake, with the trainer still awake
  and the remote still holding its keys. A ride that ended *because* the link went hands back nothing, and the
  column honestly goes back to *nothing connected yet*.
- **`cargo run --example scan_devices`** — the settings page's own scan, headless: what the radio sees, with
  each device's address, signal strength and advertised services.

### Changed

- **The ride view says nothing about the hardware except when it matters.** The status line used to name the
  trainer, the strap and the shifter; that is the home screen's column now. What is left in the line is a
  **fault** — a role that was connected in *this* ride and went away (red cross) — or a rescan. A role that
  never arrived is not named at all, so a rider without a strap does not read `strap x` for an hour.
- **The ride's state is the side column's headline.** `riding`, `paused` and `finished` stand at the top of
  the right-hand column, in their own colour and cut off by a line, instead of being the first word of the
  status line.
- **The foot of a page says what is true now.** The settings page's answer (what was saved, what a key
  capture heard) sits in the foot **under the buttons that produced it**, and a success notice is displaced by
  the unsaved reminder the moment the draft moves again — while a fault stays until an action replaces it.
  The saved line names the keys it wrote, not the file. On the home screen the foot carries **only** the
  status: the keys line and the paths line are gone from it, because a keys line cannot be true any more (it
  named a Start button that exists only while the hardware is in) and where the library lives is the settings
  page's business. Picking a route no longer writes a line either — the route is on the screen already.
- **The foot reads in the order a rider acts**: `Connect`, then the verdict (*ready* / *waiting for the
  trainer*), then **Start ride** — which is drawn only while the hardware is really in, and refusing (`enter`)
  says why in the log.

### Fixed

- **A trainer with nobody on the bike is allowed to be quiet.** A KICKR stops streaming after a couple of
  minutes standing still, and the app used to end the connection for it — while the rider was still choosing
  a route, or standing on the start screen after `READY - GO!`. Silence is only a fault **while a ride is
  being ridden**, and only for a device that ride has heard from at all (so mounting the bike is not a race
  against the timeout). A link that really goes is still reported either way.
- **A session that ends by itself is let go of.** The trainer goes to sleep, the link goes: the home screen
  used to keep the dead session in its column (ticks, names, *Disconnect* on the button) and hand it to the
  next ride, which then had no resistance at all. Now the rows go back to waiting, the reason is written under
  them, the button reads *Connect* again, and a start is refused while the hardware is not in.
- **The remote's row keeps its tick after a ride.** A handlebar remote is not a Bluetooth device of the
  session, so it is not part of what the session reports — the row read *not connected* after every ride
  while the remote went on shifting.

### Known limitations

What this version does **not** deliver, as of 0.6.0:

- **A gear is a gradient, not a gear.** This trainer ignores the gear ratios an app sends over Zwift's
  shifting channel — measured: the same metres per crank turn at every gear, with the pucks and with a
  remote alike — so a gear is simulated as a constant extra grade (`[shifting] gear_resistance_pct`).
  Everything the app says about a gear is therefore an agreement with the rider, not a message from the
  device.
- **Naming a handlebar remote turns the app's own hunt for a missing shell off.** The hunt (three scans,
  ten seconds apart, only while nobody pedals) is what catches a Click v2 that sleeps until a paddle is
  tapped, and each of its scans tears the running session down; with a remote configured the shifter is not
  missing. Pucks and remote work side by side — empty `[devices] shifter_name` to ride on the pucks alone.
- **The Click v2 shell drops its link every few minutes.** Measured over one ride of 35 minutes: seven drops,
  21–114 seconds each before the shell was back. Two causes, neither of them in this app: a shell that Zwift
  never unlocked disconnects itself by design (its LED keeps flashing "ready to pair"), and BlueZ answers
  `In Progress` for a while before it lets the link be re-established. Connecting the shell once in the Zwift
  app unlocks it for about a day.
- **Only the right Click shell is used.** The left one delivers its paddle events only for about a day after
  Zwift "unlocked" it, so it is treated as a bonus.
- **Grade is capped by the trainer:** +16 % / −10 %, which is what `[difficulty] scale` exists for.
- **Map tiles come from raster tile servers** (OpenStreetMap/OpenTopoMap) with a disk cache. PMTiles — one
  regional file, offline, no key — is the planned route; OSM's tile policy forbids bulk download.
- **Measured against one device and one firmware:** KICKR CORE 2 fw 3.0.23, Zwift Click v2 fw 1.1.0, H6M
  chest strap fw V5.0.18, and one media remote (JieLi AC700N dual-mode), on Linux/KDE Wayland.
- **Linux only for now.** Windows and macOS share the code but have not been built or tested; mobile is out
  of scope for v1.

## [0.5.1] - 2026-10-29

### Fixed

- **A ride that ends in the compact HUD gives the window back.** The finish asks whether the ride is kept, and
  that box cannot be answered in the HUD: it is small, borderless, and with `overlay_passthrough` it does not
  take the mouse at all — the question sat in a window the rider could not read or click. The same rule now
  holds in the other direction too: the HUD is not entered while a box is up (`t` says so and stays in the full
  view). The switch is one frame: the frame that raises the box leaves the HUD and draws nothing of it, and the
  box appears in the window that is on its way back — sized, decorated and taking the mouse again.

## [0.5.0] - 2026-10-29

### Added

- **The compact HUD shows where you are on the route.** Under the numbers it now carries the same profile
  the ride view draws along its bottom — the route in the same gradient colours, slimmed to a few dozen
  pixels and without its axes, legend and labels, with the white marker where the rider is. It takes
  whatever room the window has (up to 90 px), which is why the overlay mode's minimum window grew to 150 px
  tall and the default size to 660 × 180: a window that could not hold the strip would leave the progress
  line missing with no reason why. A route whose file has no elevation data draws no strip at all. The
  picture itself is drawn from one place for both surfaces now — the panel and the strip share the panel's
  geometry, so the two cannot come to disagree about where a metre of route is.
- **A sixth built-in session: `Two Climbs 10 km`.** 3 km at 1 %, 1 km at 5 %, 2 km at 1 %, 2 km at 6 %,
  2 km at 1 % — 240 m over 10 km, the two climbs two kilometres apart instead of one long wall. It sits
  with the hill sessions, ahead of `Ramp 10 km`; a profile is a route to the rest of the app, so a ride on
  it records, carries a best time and a ghost like every other one, and nothing else changed.
- **A Home Assistant blueprint: "Dynamo".** A lamp that glows with the pedalled watts — brightness following
  the power sensor, off when the ride is idle or over, unchanged while it is paused. It takes the two
  sensors, the lamp and three numbers as inputs
  (`blueprints/automation/rustbike/dynamo.yaml`), and [the documentation](docs/home-assistant.md) shows the
  same text with three ways to get it into an installation. A test keeps the two copies identical, because an
  example that disagrees with the file is worse than no example.
- **The glider view** (`v` in a ride, or *Glider* on the home screen): a side-scroller whose wing is the rider's
  power. Over the target the glider climbs, under it sinks, exactly on it holds (`height' = k * (watts /
  target(gradient) - 1)`) — the one change that makes a Flappy-Bird idea work on a trainer, which has no taps
  but continuous watts. The target is 130 W on the flat, plus or minus 20 W per percent of gradient, floor
  60 W, so a climb asks for more exactly as the trainer does; without a power meter the cadence flies it
  (~2.2 W per turn) and the corner says that it had to guess. A gate every 250 m, its opening placed by a hash
  of the gate's own number, so the same ride meets the same gates. A missed gate costs the **streak**, never
  the ride: the ground is a stall, not a death, and nothing in a view may end, pause or change a ride. The
  status has a **header band of its own**, taken out of the play area, so neither the numbers nor the gates can
  run off the top edge; the openings keep a share of sky above them, so the highest one is a gate rather than a
  sliver; and the glider is a plain triangle, its nose tipped by the climb rate.
- **The view is chosen before the ride.** The home screen has a *View* row beside the route and the
  surface — **Map**, **Distance** (the ride as one line with its kilometres), **Arcade** and **Glider** — and the choice
  is kept in `[ui] view`, so the next ride opens in the view this one was watched in. `v` in the ride cycles
  the views and `a` goes straight to the arcade one. **The map needs a place behind the route**, so a ride on
  a built-in session cannot use it: the chip is shown and disabled with the reason under it, and that ride
  falls back to *Distance* — one rule (`View::for_ride`), applied on the home screen and in the ride alike.
- **The arcade view (`a` in a ride).** A floor of neon lines running out of a sunset on the horizon, in the
  map's place: an 80s cabinet's way of showing speed, painted rather than textured. **The road follows the
  route** — its course ahead is measured off the track, four metres at a time, so a bend in the route is a
  bend in the picture, with the road, its edges, the grid's lanes, the signs and the roadside shapes all drawn
  through the same cross-sections; a route that runs straight ahead gives the plain wedge it always did, and
  where the track has a break there is nothing to measure, so the road keeps the direction it had. "Straight
  ahead" is the direction the rider is travelling, measured over the navigation view's own window, so the
  picture is the turn rather than a picture of a compass. **And the sun travels**: it stands at the azimuth the
  ride began on and carries across the sky as the route turns — the *other* way from the road, because a camera
  that turns right swings the world left (`sun_offset_deg`, the sign that was wrong once). The arc it crosses is
  a wide one (300° from edge to edge), so a bend drifts it a tenth of the picture rather than sweeping it a
  quarter; off the screen takes the better part of a half-circle, and once the rider has come round far enough
  it re-enters from the other side, because the turn is measured the short way round. **A corner map sits top
  left**: the whole route north-up with a dot where the rider is, and the line split at that dot — the part
  ridden in the sign's amber, the part ahead dim, meeting exactly under the rider. The split is by distance
  along the route and not by the nearest point, because an out-and-back ride passes the same place twice. It is
  drawn only where there is a shape to show, so a built-in session (whose line has no place behind it) gets none
  — the same rule that disables its *Map* chip. The lines are bolted to
  the ground every 2.5 m and **the distance ridden is what moves them**, so the floor rushes when the rider
  pushes and freezes when the pedals stop — no animation of its own, and a picture that cannot disagree with
  the trainer. Every five kilometres a sign with that kilometre on it (`_ / 5 \ _`) stands on the road,
  grows as it comes and passes under the rider; the corners carry the distance, the gradient, the speed and
  the countdown to the next sign. Its two edges meet **ten pixels below the horizon** (on the line itself the
  road reads as a triangle glued to the sky, and at two it still touched the horizon's glow), and abstract
  **neon shapes drive past beside it** — a triangle, a diamond, a circle and a cross on slots bolted to the
  distance, chosen by a hash of the slot, so the same stretch holds the same shapes on every ride, and the **horizon walks with the gradient** — a tenth of the picture either
  way, eased over a few seconds rather than snapping with the route; the readouts stand clear of the road
  instead of on it, and the first sign is the fifth kilometre, because the start of a ride is not a mark
  anybody met. It is a view, not a mode: the ride, the trainer and the recording are untouched.

### Fixed

- **The HUD's plate hands the window to the desktop on the *press*, not on a drag.** An interactive move
  carries the serial of the input event that triggered it, and the desktop takes that event to be the button
  press — a request that waited until the pointer had moved arrived with a motion's serial and was dropped,
  so the HUD could no longer be moved by mouse. A press with no movement at all now hands it over in the same
  frame, which is what the protocol asks for.
- **The HUD's window, and the states a desktop holds a window in.** A maximized or fullscreen window cannot
  be resized by asking — the desktop holds it in that state, and a client size request does not move it — so
  `t` used to open the HUD across the whole work area, and a fullscreen window was gone for good. The switch
  now leaves **both** of those states for the HUD and asks for both back on the way out; it asks for a state
  **on its own**, never in the same batch as a size, because a size request is exactly what takes a window
  *out* of such a state; and it counts a mode as arrived only when the size and both states are right. It also
  asks for **nothing that is already true**: the switch frame carried its size twice and the retry loop kept
  re-sending size and constraint on frames where they matched — every redundant request is a chance for the
  desktop to re-decide where the window goes. A desktop that holds the window somewhere else is named in the
  footer, with the size and the state it kept, instead of being given up on in silence.

### Changed

- **A mode switch no longer tries to hold a place.** The full view asks to come back to a fixed corner
  (`50, 50`), which an X11 session honours; under Wayland a client can neither set nor read its own position,
  so the request is a no-op there and a **window rule** is what keeps the HUD where it was put. Measured while
  chasing exactly that drift: it is a window's **size** that lets a desktop move it on a switch, not the frame
  it wears — with the HUD dragged out to the full view's size, nothing walks. An app-side fix would have to
  keep the window's size constant (the HUD as a plate inside a window of the ride's size, its size and place in
  the config instead of a dragged window corner), which costs the mouse on the plate wherever the window is
  click-through — so the rule is the answer, and the README says which one.
- **The surface and view chips carry a pictogram, an edge, and more air between them.** One drawing per
  option: a road, a scatter of stones and a mountain profile for the three surfaces, and a pin, a distance
  bar with its kilometres and a finish flag, the arcade floor running out to its vanishing point with the sun
  on the horizon, and the glider's own triangle for the four views. They are **painted** (`src/ui/icons.rs`),
  not loaded: egui's default fonts have no glyph for any of them, an SVG would put a vector rasterizer
  (`resvg` and its seven crates) into the binary to draw seven small lines, and a drawing takes its size and
  its colour from the chip it stands in — sharp at every `text_scale`, drawn in the same ink as the chip's
  own label (the selection tone when the chip is chosen, the resting tone otherwise), and faded along with a
  chip that cannot be pressed. The chip itself stays egui's own selectable button: the icon is a **custom
  cell inside it** (`style::chip`), so the padding, the radius, the hover and the plate remain one
  implementation rather than two. Every chip also wears a **light edge** — drawn by the app, because a
  selectable button paints no frame at all while it is not selected, and an unchosen chip was bare text on
  the page — and a row keeps **more air** between two chips than egui gives controls that belong together
  (`style::chip_row`). The surface chips are named **without their key** now: the foot line already carries
  `1/2/3 surface`, and a digit on every chip was a second place to read the same thing. The **label is drawn a
  size smaller than the box it sits in** (`CHIP_PT`: a chip is a choice the rider picks out of a row, not a
  button) while the chip keeps the **measure of a control** — the height of the same label at `CONTROL_PT`,
  laid out rather than guessed, so smaller writing cannot make a smaller chip. The map's pin is **filled**
  rather than outlined: at chip size an outline of that shape is a smudge where a solid silhouette is a pin.
- **A route file that carries a clock shows its day and its duration.** Most GPX exports are drawn, not
  ridden, and carry no timestamps; the ones that do — a TCX course, a recorded ride — hold the day the
  ride started and the time it took, and the real-route picker now draws both as columns (`when`,
  `time`) beside the distance and the ascent. The duration is the file's own: bounded by its first and
  last trackpoint, and read only when **every** sample carries a time (the same verdict the ride
  simulation uses, `ElevationProfile::timed`), so it is never stitched together from some of them. The
  two columns appear only where the files fill them: a library of drawn routes looks exactly as it did.
- **The two route pickers are tables like the ride list.** A picture in the first column, the name in
  the one column that gives way (cut with an ellipsis when the window is narrow), the distances, climbs
  and ascents right-aligned beside it, and a heading row that stays put while the list scrolls — the same
  drawing as the ride list, not a second one. `ui::table` now owns that drawing for all three lists
  (columns, measured widths, the picked plate, the hit test), so the ride list and the pickers cannot
  drift apart. A file that cannot be read is a row in the fault colour with the reason on hover; a
  session's own note is the row's tooltip, because a table has no column for a sentence. The fields keep
  twice the horizontal air they had — a value that touches the plate's edge reads as clipped, and two
  neighbouring numbers need a gap before they can be told apart — and the row holds an inset of its own
  at both ends. The **real-route table runs the full width**, like the ride list's, because its six
  columns and the name that is the point of the list earn it; the sessions' three columns stop at a
  measured width, because stretched across a wide window they would put their numbers a hand's width
  away from the names they belong to.
- **The start screen is a home screen with a picker per kind of route.** It opens on one page that
  offers the two ways into a route — **Real route** (`r`, the rider's own GPX/TCX files) and
  **Virtual route** (`v`, the built-in sessions) — and each opens a **picker** of its own: one list,
  `up`/`down` (or `j`/`k`) read it, `enter` — or a double click, or the *Choose* button — takes the row
  the cursor is on and hands it back to the home screen, and `esc` goes back with nothing taken. The
  home screen names what was picked, and its one amber button (*Start ride*) waits until something is:
  a ride that begins because a row was highlighted is a ride nobody chose. So the route is picked on
  the picker, the surface and the difficulty are set on the home screen, and starting asks (*start
  now?*) — the same question repeating a ride from the history asks. The picker of the real routes
  opens on the first file that can actually be ridden, and a file that cannot be read refuses with its
  reason in the status line. The **three** ways to a route stand together on the home screen — the two
  pickers and the **ride list** (`h`), because a route already ridden is a route that can be picked up
  again — while the **foot** carries the ride itself (*Start ride*) beside *Config* and *Quit*. A row
  picked in the **ride list** is a route like any other: it hands that route over to the home screen, which
  names it, and the ride begins there on *Start ride* (which asks). Nothing is started from the list any
  more, so picking a route and starting one are the same two steps on every way to a route.
- **Importing moved to the settings page** (*Import routes*, or `i` there). It is something done to
  the library once rather than a step of every ride; the answer is still a box, and the line stays as
  the screen's status line, so it is on the home screen's foot when the rider goes back.
- **The picked route is the one line in white, with a small blue triangle in front of it**, instead of one
  more grey field label: it is the answer the whole screen is for. The triangle is painted, not typed —
  egui's default font set has no arrow — sits a shade below the line's centre, and wears the same blue the
  chosen surface chip is filled with. In the foot, the ride stays on the left and what is about the *app* rather than about this ride
  (*Config*, *Quit*) sits at the right end; the settings page's foot is split the same way (*Save* left;
  *Import routes* and *Back* right).
- **Headings keep more air, from one place.** A group heading now draws its own breathing room above and
  below itself (`style::HEADING_ABOVE_PT` / `HEADING_BELOW_PT`), and a page title its own gap
  (`TITLE_GAP_PT`) — so "Route", "Surface" and the form's groups are the same distance from what they name
  on every page, instead of each call site guessing.
- **Every page of the start screen — home, picker, settings, ride list — is laid out the same way.**
  One window padding, one set of text tiers (`TITLE_PT` heading, `CONTROL_PT` button, `BODY_PT` prose,
  `ROW_PT` list row, `FOOTNOTE_PT` small print), and a page's action beside its `Back (esc)` button
  (`ui::style::back_button`) in the **same bottom strip**, which the page above scrolls under rather
  than pushing off the window. The strip goes through one helper (`ui::style::foot_panel`) that also
  asks for the frame that settles it, so a page never stays on screen with its own foot cut off. The
  settings page's *Save* moved out of its header into that strip, next to the new *Import routes*.

## [0.4.0] - 2026-10-24

### Added

- **A settings page on the start screen.** `c` — or the **Config** button — opens it: the rider
  (weight, bike, birth date, maximum heart rate), what the ride costs (the three rolling resistances,
  the difficulty), the display (units, text size, the compact HUD's size and mouse-through), the
  gearing the trainer is told about (start gear, its implied wheel, the rider's own metres per crank
  turn) and where routes are imported from. It edits a draft and writes **only what changed**, in
  place and through the same writer a feel-tuned resistance uses, so the file keeps its comments and a
  page nobody touched writes nothing at all; Escape leaves the changes alone.
- **The profile strip shows a virtual ride's gradient, not its elevation.** A route that came from a
  file is a place, so its strip keeps the elevation shape, scaled to that route's own range; a generated
  profile is a list of stretches, so its strip draws the **gradient** on a **fixed** axis (−2 % … +10 %)
  with the flat line marked. `Flat 20 km` (20 km at 1 %) therefore runs level instead of filling the strip
  like a mountain — the old view stretched whatever range the route had, so 1 % looked as steep as 10 % —
  and the same gradient is the same height in every session, which makes two profiles comparable at a
  glance.
- **A training profile is ridden without a map.** Its track is a straight line with no place behind
  it, so the ride view draws the session as a line instead: the kilometres as ticks under it, an
  arrow standing **over** the line with its tip pointing down at the rider's position, the finish as a
  heavier tick, the kilometre captions under the line with a gap and a size to read off the bike, and
  on a row of its own below them the two numbers a rider reads at a glance: `x km / y km` beginning at
  the line's start, the distance left to ride ending at its end, no words. Nothing is written on or
  above the line — that space belongs to the marker — and the
  reference ride's position as a ring in the route's colour, hanging over the line the way the arrow
  does, which is the ghost a route ride gets as a ring on the map. Two rides on the same profile are two rides on the same route (the id comes
  from the elevation profile), so a built-in session carries a best time and a ghost from its first
  ride on. No map also means no tile requests for a profile ride.
- **The ride can be ended by hand.** `e` stops the ride where it is and takes the finish line's own
  path — the ride is written out, the summary is computed, the end screen comes up — instead of a
  second way of leaving a ride that behaves differently. A session that is over early (an interval
  block done, an hour up) is a ride like any other; only the best-time comparison stays honest about
  it, since a shorter ride is not a faster one.
- **The HUD carries the cadence as a big number**, next to the watts, because that is where a rider
  looks when the effort is the thing being set: six cells across the middle now (speed, watts,
  cadence, time, distance, gear), with the heart rate — and nothing else — small underneath. The
  default window is 620 x 124, wide enough for the six in one row; resized narrower, they wrap as
  before.

- **Training profiles on the start screen.** Four built-in sessions above the rider's own files —
  `Flat 20 km`, `Rolling 40 km`, `Climb 10 km` and `Intervals 3 x 2 km` — each a list of stretches
  (this far, at this gradient) from which the ride's track is generated: a straight line with the
  elevation the stretches climb to. They are the rides for **not shifting**, which is what makes
  them the thing to ride in the compact HUD, and they are routes in every way the rest of the app
  cares about: a name for the history and the TCX file, a distance, a gradient at every point,
  climbs to announce. What they have no location: the map draws a line through fields that mean
  nothing, and the elevation profile is the real part. One selection runs through the profiles and
  the files, `enter` rides whichever row is chosen, and an empty library now opens on a profile
  instead of on nothing.

### Changed

- **The compact HUD no longer shows a gradient.** The number the app has is the grade it *sent the
  trainer* — the route's gradient after the surface's constant offset (gravel is +3.2 %) — so on a flat
  route in gravel the HUD read `grade +3.5 %`, which is exactly what it is not. The full view's `Grade`
  cell in the telemetry row keeps it, where there is room to know what the number is, and the log prints
  it as before; the HUD's small line now carries only the heart rate, when a strap reports one.

### Fixed

- **The window kept the compact HUD's size when it was the rider who had resized the HUD.** The app
  read the window size from `ViewportInfo::inner_rect`, which is what the *compositor* reports and which
  eframe leaves empty on Wayland — so it never learned the rider's size at all and asked for an invented
  1920x1080 on the way out of the HUD. It now reads the area egui is drawing into (and invents nothing:
  with no size known it asks for none). On top of that, one resize request was never enough — a
  compositor can drop or clamp it, and the counter that was meant to watch for that was only counted
  down while the HUD was up. The app now repeats the request for a few frames after a switch, in both
  modes, and only ever while the window is *smaller* than what the mode wants: the shrinking request
  that enters the HUD is never re-asserted, so a rider who resizes the HUD by hand is not fought with.
  Asking is still only a *hint*, though: KWin holds a size request back for a window the rider has just
  resized by hand and applies it the next time *he* touches the window ("das Fenster bleibt klein, bis
  ich an der Fenstergröße ein paar Pixel ziehe, dann springt es auf die ca. 1590x688"), so the app asks
  for the rider's size as a **minimum** as well — a constraint the compositor has to enforce, because a
  window below its own minimum is invalid — and lets go of it as soon as the window is that size.
- **A round trip through the compact HUD left the profile strip as an empty sliver, then too small.**
  Switching back gives the window its old size, but the first full-view frame is still laid out in the
  HUD's 124 px tall window — and egui remembers the size it laid out, so the panel came back with the
  15 px it had in that squeezed frame. The resizable panels now have a floor, and that floor is the
  **configured** size (220 px for the profile strip, 340 px for the side column): a squeeze can only
  clamp back up to what the config asks for, so the strip returns at its height instead of a sliver or
  a token 60 px. The rider can still drag a panel bigger.

## [0.3.0] - 2026-10-24

### Added

- **A compact HUD, for laying over a video.** `t` in the ride view — or the HUD's own
  **Full view** button — switches the window between the full view and a small, borderless,
  transparent HUD; `--overlay` opens a ride that way directly. Five numbers carry it, across
  the middle and in large type — **speed, watts, time, distance, gear** — with cadence, heart
  rate and the gradient small underneath; the gear's metres per crank turn ride along in its
  label. The plate fills the window edge to edge with its white edge drawn **inside**, so no
  part of the window is left empty and nothing leans out of it. The HUD's window is the rider's
  to size: resize it and the five re-arrange themselves (as many side by side as fit, the rest
  on the next row, never clipped), the size is written back into `[ui] overlay_width` /
  `overlay_height` when the full view returns, and the full view comes back at the size it had
  before the HUD took the window over (560 x 124 out of the box, from `[ui] overlay_width` /
  `overlay_height`). The map, the profile and the side column are not drawn and no tiles are fetched,
  while the ride, its recording and the gears run on. A value the ride does not
  report stays *absent* instead of becoming zero (no strap, no heart-rate entry); the big
  five keep their place with a dash instead. Mouse-through is an opt-in
  (`--overlay-passthrough`), and the window title is its own (`rustbike overlay`) because
  keeping a window above others on Wayland is a **window rule of the desktop** — `winit`'s
  window-level call is an empty function body there — and a rule is matched by the title.
  The README spells out what the rider has to set up, including why a fullscreen video
  hides the HUD (KWin puts fullscreen in a layer above "above": run the video borderless).
  With no title bar the plate itself is the drag handle (a press on any of the numbers drags
  too), and it hands the move to the compositor **once per press**: repeating it on every
  frame of the same drag re-grabs the pointer and leaves the window glued to the cursor.

## [0.2.0] - 2026-10-24

### Added

- **A start screen.** Run the window with no route and it opens on the rider's library
  of route files instead of on nothing: `up`/`down` to choose, `enter` to ride,
  `i` to import, `1`/`2`/`3` for the surface, `+`/`-` for the difficulty, `esc` to quit.
  Each row is parsed (so it reads `17.8 km, +75 m, 2 climbs`), a file that cannot be read
  is listed with the reason and refuses to ride, and no route file on the command line is
  needed any more — `rustbike route.gpx` still goes straight into the ride. The window's
  two faces live in one `Root` app: no route, no ride view, and the radio is not touched
  until a route has been picked. From the end screen, `b` (or its button) goes back to
  the list for the next route.
- **A route library and import.** `<data_dir>/routes` is the library; `i` copies every
  route file out of `[paths] import_dir` (`~/Dokumente/GPX-Data` by default) that is not
  in it yet. Nothing is overwritten (the rider's own copy wins), nothing outside the
  import directory's top level is walked, and files that are not GPX/TCX are ignored.
- **[surface]: what the ride costs.** `street` / `gravel` / `mtb` pick a rolling
  resistance (0.005 / 0.012 / 0.020 by default), charged as a constant extra gradient
  (`crr = 0.012` → `+1.2 %`) — a surface is a force that does not care about the
  gradient, and on a nearly flat route the old difficulty multiplier could not make a
  ride cost what the rider's real one does. `[surface] mode = "crr"` sends it in FTMS's
  Crr field instead (never both). `--surface` and `--difficulty` override one run.
- **A gear line that says what the gear is worth against the rider's own bike.** A
  trainer's reported speed follows **cadence × gear ratio** rather than the resistance it
  applies (measured on a real ride: speed against cadence +0.86, against power -0.08, and a
  flat 7.11 m per crank turn), so the number that decides whether the ride matches the road
  is **ground per pedal stroke**: `[shifting] wheel_m` (the trainer's implied wheel, 2.72 m,
  derived from that measurement) times the gear ratio, logged at the start of every ride and
  on every shift — beside `bike_m`, the rider's own figure (5.5 m for a gravel bike, measured
  from an outdoor file the same way, as `speed / cadence`). The comparison is the point: a
  bare number cannot be acted on, and "4 km/h too fast" turned out to be 1.15 m per turn at
  his cadence. `default_gear` is 11 (6.0 m per turn) instead of the previous 8.
  **The gear is the speed and `d`/`D` is the effort** — two dials, each with its own job, and
  a ride that feels too easy is a job for the resistance rather than for a harder gear, which
  is how the speed stops matching the bike. `wheel_m` and `bike_m` are hints only; `0` in
  either switches the hint off.
- **The resistance can be tuned while riding, and what felt right sticks.** `d` takes
  0.1 % of constant rolling resistance off, `D` puts it on; the change reaches the trainer
  within a second, and when the ride ends the value is written back into the config as that
  surface's crr — in place, comments and all, and only if something actually changed. The
  start screen saves the same way for a difficulty or surface picked there. Faith in a
  closed-firmware trainer model is not a calibration method; the rider's legs are. On the test
  route the rider's own settling point was `gravel` at 0.032 (+3.2 %) — the defaults stay as
  they are, because the value is the rider's to find.
- **The config file is written on first start**, as the commented template that always
  claimed to be — until now nothing ever created it, so there was no file to edit.
- **The best ride's position on the map.** While a ride runs on a route with an
  archived best, the map draws where that ride was at this moment — a ring in the
  **route's own colour** (red by default, following `[map] route_color`), under your
  own blue arrow, so "am I faster than last time?" is a glance instead of
  a number: the ring ahead of you is a ride that is ahead of you. The comparison is
  over moving time on both sides, so a pause freezes the ring with you; inside a
  100 m bin the ring is interpolated (`RouteReference::distance_at`, the inverse of
  the time lookup the delta uses) so it slides rather than steps, and past the
  reference's own finish it waits at the finish instead of vanishing. It is a ring
  and not a second arrow because the arrow means *you* — the one mark that follows
  your legs. A route with no complete archived ride has no ring (the side panel
  already says so). The route's own marker and the tile colours are untouched; the
  ghost is drawn under the arrow, so your position is never hidden.
- **The ride view records the ride.** A crash-safe journal is appended and
  flushed at 1 Hz while the ride runs, and when the ride ends the TCX plus its
  sidecar (route id and the 100 m distance-bin splits — TCX has no field for
  either) are written to `<data_dir>/rides/`. The finish banner names the file it
  went to, and the log keeps the paths.
- **What the ride came to**, on the finish banner and in the sidecar: average and
  maximum power, average and maximum heart rate, and the metres climbed. Averages
  are over the values the ride actually reported, so a ride without a chest strap
  gets a shorter line instead of "avg 0 bpm".
- **An end screen** when the route is done: the ride's numbers as the telemetry
  bar's tile grid (time, distance, climbed, samples, average/maximum power,
  average/maximum heart rate), and a button that copies the ride (TCX + sidecar)
  into the export directory — `[paths] export_dir`, default `<data_dir>/exports`.
  The ride itself stays in the history.
- `[paths] export_dir` in the configuration (empty means `<data_dir>/exports`).
- **A best-time comparison.** Every ride is measured against the fastest
  complete ride on the same route, over distance rather than time (the 100 m bins
  in the sidecar), so a pause does not push the rider back; inside a bin the
  reference is interpolated so the number runs instead of stepping every 100 m.
  The end screen says how the ride ended ("new best - 0:07 faster" / "+0:14 vs
  your best"), the ride view shows the best time with its date and the live gap,
  and the history list marks the best ride and gives every other complete ride its
  gap — a ride that stopped early gets nothing, because a shorter ride is not a
  faster one. The reference is one ride, not a composite that nobody rode, and a
  ride that just became the best takes over immediately.
- **A history list.** `h` in the window (and `--history` in the shell) shows every
  archived ride, newest first, with date and local time, route, distance, duration
  and the summary numbers. The sidecars in `rides/` **are** the index, so there is
  no second database to keep in sync; a ride that is still being written is not
  listed yet, and a sidecar that cannot be read is named instead of dropped.

### Changed

- **The trainer's simulation frame carries what the config says.** `[trainer.sim]`
  `cf_wind` and `crr` were printed in the template and never sent — the `0x11` frame had
  hard-coded `0.004`/`0.51`. Both reach the trainer now, with the crr replaced by the
  ride's surface.
- **`[physics]` is gone** (`cda`, `crr`): nothing read it, and the rolling resistance it
  described lives in `[surface]` now, where it is actually used.
- **The status line shows the ride's state and the BLE connection state.** It opens
  with the state, and **every state has its own colour** so it reads at a glance:
  `idle` gray, `riding` green, `paused` amber, `finished` a calm cyan (the palette's
  own blue belongs to the map's position marker). Then each of the three roles
  (trainer, strap, shifter) with the device it is talking to and a **green tick**, or a
  **red cross** while it is missing — a dropped puck is visible in the window instead
  of only in the terminal log. The marks are painted, not typed: egui's default font
  set has neither a check mark nor a cross. Nothing else is on the line: the gear is in
  the telemetry tiles, the climbs are what the AHEAD column is for, the tile count is
  the map's own business (it changes with every pan, and a tile that fails to load
  shows on the map — `r` retries it), and the detail (firmware, battery, packet counts,
  rescan counters) stays in the log. `scanning` stays too — that one is feedback about
  the ride's own hardware.
- **The elevation strip's playhead is white.** The line marking where the ride is
  was the map arrow's blue; on the strip it lands on a field of colour — every column
  is the gradient — and at a glance from the saddle it disappeared in it. White is the
  one tone the strip's green-to-red ramp never produces, and it is the same signal the
  shifting hint's excerpt draws at the wheels, so "where I am" reads the same in both
  views. (The map's own marker keeps its blue: it sits on a map, not on a colour ramp.)
- **The shifting hint dropped its numbers line.** "-0.6 % now, -0.5 % over the next
  100-300 m" sat under the verdict in the right-hand column: two gradients for the
  rider to compare against the arrow they were already looking at. The stretch it
  was talking about is *drawn* — the excerpt below it shades exactly those 100-300 m —
  so the numbers repeated the picture, in percentages instead of a shape.
- **The elevation strip's caption moved to the middle.** "climbed … · descended … ·
  steepest …" sat at the bottom left, right under the strip's own minimum-elevation
  label (two labels one above the other in the corner); as a caption for the whole
  strip it is now centred, where it belongs to the profile rather than to the axis.
- The end screen dropped its footer (the directory the ride lives in and the key
  that starts the next one); the paths and the keys are in the README.
- **The FINISHED banner is the headline only.** Its detail lines (distance and
  time, "saved as …", the summary) repeated what the end screen shows one moment
  later; the file name stays in the terminal log. A ride that could not be written
  still says so on the banner, in red — that is the one part with no other home.
- **The debug commentary stays out of the window.** The ride log — the journal
  and TCX paths, the screen-awake notes, the BLE conversation — goes to the
  terminal only, where it can be piped and searched; the window keeps the ride's
  numbers. A fault is the exception and still shows on screen. The status line
  dropped its "no Bluetooth: simulated drive at ..." tail (the SIMULATION line
  below it already says it) and its "nav view" note, and the elevation excerpt no
  longer prints its own internals (`- 500-500 m - vertical x7`) under itself.
- `time` gained its `local-offset` feature, so the history shows the rider's local
  time rather than UTC (falling back to UTC if the system will not say).
- Closing the window in the middle of a ride writes out what was ridden instead
  of leaving only the journal behind: a ride that is stopped early is still a
  ride, and only a journal is a file nobody reads back.
- `units::format_duration` is the one place a duration is formatted (the
  headless path had its own copy).

### Fixed

- **A second ride on the same route works.** `space` after a ride had ended
  resumed the engine standing on the last metre of the route, so the new ride was
  finished on its very first tick: the map flashed up and was gone again. The
  ride is restarted now — position, both clocks, the ramped grade and both send
  timers go back to zero — and a test pins that the ride is not over on its first
  tick.

## [0.1.0] - 2026-10-24

First version: the ride path of the prototype (M1–M3 of the plan). A GPX route is
ridden on a KICKR CORE 2 — the slope of the route goes to the trainer in real
time, the gears come from a Zwift Click v2 — with map, elevation profile and
telemetry in one window.

### Added

- Route import: GPX and TCX into one route model (multiple `<trkseg>`/`<trk>`
  kept apart, trackpoints without a position tolerated), then a smoothed
  elevation profile, the gradient over a distance window instead of
  point-to-point, a 100 m distance-bin raster and a climb/summit list.
- Unit layer: SI everywhere internally, conversion only at the display boundary
  (`[ui] units = metric | imperial`), so no domain value is ever stored imperial.
- BLE worker with the roles trainer, strap and controller: FTMS Indoor Bike Data
  (`0x2AD2`), Cycling Power (`0x2A63`) and Heart Rate Measurement (`0x2A37`)
  decoding, plus the FTMS control-point write path — `0x00` request control,
  `0x07` start/resume, `0x08` stop/pause and **`0x11` Set Indoor Bike Simulation
  Parameters**, which is the slope.
- Virtual shifting from a Zwift Click v2 (RideOn handshake, gear frames; a press
  is an edge, so one tap is one gear), chosen with
  `[shifting] pucks = "right" | "left" | "both"`; `+` shifts up, `B` shifts down,
  and the keyboard works as well.
- Ride engine: position is the integral of the trainer's speed, the slope is
  looked up by distance, ramped (max 0.5 % per second) and scaled by
  `[difficulty] scale`; autopause below 3 km/h and 0 W. Deterministic over
  `tick(dt, inputs)`, so a recorded ride replays byte-identically.
- Recorder (headless): a crash-safe JSONL journal written during the ride, then a
  TCX plus a sidecar JSON carrying `route_id` and the 100 m bin splits (TCX has
  no field for them). `--replay` feeds recorded input frames back through the
  engine.
- Ride view (egui/eframe): XYZ raster tiles with a disk cache, route overlay,
  position marker, a navigation view (course up, tilted), the elevation profile
  with a playhead, the telemetry bar, an "AHEAD" column with the next climb, and
  a shifting hint that shows an excerpt of the real profile around the wheels.
- Start-up checklist that ticks the trainer, strap and pucks off as they come in,
  a "READY - GO!" banner once the handshake is through, and a "FINISHED" banner
  with distance and time when the route ends (the log keeps the same line).
- Screen-awake guard: the desktop's idle timer is held off while a ride runs and
  released when it ends (`[ui] keep_awake = false` switches it off).
- Configuration in `~/.config/rustbike/config.toml` (rider, physics, difficulty,
  trainer, shifting, heart rate, record, map, nav, tiles, ui, ble, paths), with a
  commented template written on first run.
- Command line: `--check`, `--probe` (`--grade`, `--gear`, `--seconds`, `--raw`,
  `--record`), `--simulate`, `--replay`, `--no-ble --speed`, `--scan`, `--pucks`,
  `--difficulty`, `--out`, `--units`, `--config`.

### Known limitations

- **The Click v2 shell drops its link every few minutes.** Measured over one ride
  of 35 minutes: seven drops, 21–114 seconds each before the shell was back.
  Two causes, neither of them in this app: a shell that Zwift never unlocked
  disconnects itself by design (its LED keeps flashing "ready to pair"), and
  BlueZ answers `In Progress` for a while before it lets the link be
  re-established. Connecting the shell once in the Zwift app unlocks it for about
  a day.
- **The first minute of a ride can be flat.** The FTMS handshake of the trainer is
  only sent once the whole device group is connected, so a sleeping shell (whose
  connect can take a minute) delays the slope. Seen in the measurements: trainer
  connected at 00:20, slope accepted at 01:13.
- **Only the right Click shell is used.** The left one delivers its paddle events
  only for about a day after Zwift "unlocked" it, so it is treated as a bonus.
- **The window does not record yet.** Rides are written only by the headless
  paths (`--simulate`, or `--probe --record` and then `--replay`); the recorder is
  not wired into the ride view.
- **Grade is capped by the trainer:** +16 % / −10 %, which is what
  `[difficulty] scale` exists for.
- **Map tiles come from raster tile servers** (OpenStreetMap/OpenTopoMap) with a
  disk cache. PMTiles — one regional file, offline, no key — is the planned route;
  OSM's tile policy forbids bulk download.
- **Measured against one device and one firmware:** KICKR CORE 2 fw 3.0.23,
  Zwift Click v2 fw 1.1.0, H6M chest strap fw V5.0.18, on Linux/KDE Wayland.
- **Linux only for now.** Windows and macOS share the code but have not been built
  or tested; mobile is out of scope for v1.
