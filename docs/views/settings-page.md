# Settings

`c` on the home screen — or the **Config** button. The constants of the app, without an editor: a
**menu of its groups on the left**, and the one that is picked as a form on the right, with the label column
right-aligned so the controls line up down the page.

<!-- screenshot: docs/views/screenshots/settings-page.png -->

**The groups** are *Rider*, *What the ride costs*, *Display*, *Gearing*, *Bluetooth devices*,
*Handlebar remote*, *Fan*, *Strava*, *Routes* and *MQTT (Home Assistant)* — all ten in the menu, whichever one
is on show. A click picks one, and so do `↑` and `↓` (while no field has the keyboard: typing is typing). The
page used to be all ten under each other, which is a page you scroll through to find the one thing you came
for; one at a time fits the window beside the menu, and the scroll bar — which runs along the window's own
right edge — is then not between you and any of them.

**The form stays one column, however wide the window is** — the menu is what the extra width is for, and the
options are not split over two columns ("Menü | Config", not "Menü | Config Config"). It scrolls on its own when
a group is taller than the window (a scan that found twenty devices). The group's name is the heading **over the
options** rather than at the page's left edge: the labels read down a column of their own, and a heading beside
them would belong to nothing. What each field means, and every key that is
**not** on this page, is in [Configuration](../configuration.md) — this page only says how the form
behaves.

**Bluetooth devices** is the one group that is not a form: *scan* starts a bounded scan (as long as
`[ble] scan_timeout_secs`, four seconds by default) and lists what the radio sees — name, address and
signal strength, one line per device. Under each device stand the purposes it can actually serve, read from what
it advertises — *trainer* for FTMS, *strap* for the Heart Rate service, *pucks* for Zwift's controller
record, *fan* for a SwitchBot fan whose advertisement this app can drive — and a device that serves nothing
this app has (a headset, a phone, the handlebar remote) says
*no purpose this app can use* rather than offering one that could never work. The nearest device is
listed first (the radio reports them in whatever order it hears them, and the thing on your handlebar is
the one with the strongest signal), and a device **the scan did not see** — an assignment whose device is
asleep — sits at the bottom, because that is a row you check rather than one you assign from. Pressing a purpose
assigns the device to it; pressing the one it already has takes the purpose away again. One device serves one purpose, and an assignment is stored as the
device's **address**, so the app reaches it without searching for it — on macOS, where CoreBluetooth has
no addresses to hand out at all (every peripheral reports the same zeroes), it is the device's own identity
instead, so a line written on a Mac matches that Mac's device and not another.

Three habits make that safe to use: nothing on this page scans by itself (a device switched on while
the page is open shows up on the next press), nothing scans while a ride is running (the ride owns the
radio then), and a device that is switched off **stays on the list** — its row says *not in range*
instead of disappearing, because "is the trainer still properly assigned?" is the question this page
gets opened to answer. An assignment is written by `s` like every other field, and it replaces the name
search in `[trainer]`/`[heartrate]` for that role: **an assigned device that is not in the scan leaves
the role empty** — the app waits (and says so in the log) rather than connecting a different device
than the one you named.

Two things the list will not show:

* a device that only advertises after it is touched (a Click shell sleeps until a paddle is pressed)
  may need a higher `scan_timeout_secs`, or a second press of *scan*;
* the kernel's own input devices — a handlebar remote — are **not** here: they are not Bluetooth
  peripherals, they are a keyboard as far as the system is concerned. They live in *Handlebar remote*,
  one group further down.

**Fan** is the fan that follows the pedalled watts — the watt curve of the Home Assistant automation,
editable here: `Follow the watts`, the damping (`Damping`, seconds a level has to hold), `When idle` (whether
the app switches the fan off before a ride, after one, and while nobody pedals), and one row per **level**:
the watts that reach it and the speed it asks for, with `+ level` for one more above the last and `−` to drop
one. The highest level the watts have reached is the one the fan runs at; below the first level it is off. A
rider who is riding harder than his curve allows does not have to open the config file — he adds a level, or
lifts a level's speed. Which fan it is about is the `fan` assignment above; with no fan assigned, the group
has nothing to act on.

**Strava** is the group for the upload, and it is almost entirely a **report** rather than a form: the one
thing it decides is `Upload` (the offer of the upload square in the ride list), while `Application` names the client id the app is registered as — or says
there is none yet — and `Connection` says how the connection stands, in three states: *no API application
yet - put client_id and client_secret into [strava]*, *not connected - the first upload opens the browser*,
and plain *connected*. The third is deliberately bare: how long the stored token has left is nothing a rider
acts on (the app renews it by itself while an hour is still left), and a line that counts a time down reads
as a deadline for something. The two values that **are not** on this page are the client id and the client secret: they
are entered by hand into `[strava]` in the config file, and the secret is never shown anywhere — a value that
reaches a screen has been shown. The token itself is not config at all: it is a file beside your rides
(`<data_dir>/strava-token.json`, readable by you alone), and the page reads its **state** when it opens.
See [Configuration](../configuration.md#strava-uploading-a-ride).

**Importing routes happens here**, in the *Routes* group of the form — the *Import routes* button beside
how many routes the library holds, or `i`. It opens the **desktop's own file dialog** and copies every
route file out of the folder you pick that the library does not have yet, then answers with a box
("3 routes saved", or that there was nothing new); the line after it stays as the screen's status line, so
it is on the home screen's foot when you go back. There is no import directory in the config for it: the
folder is what the dialog is for. On a desktop with **no file dialog** (no `xdg-desktop-portal`), the line
where the button stands says so instead of leading to a button that could only do nothing. The files
themselves and where they come from: [Routes](../routes.md).

**Restoring the shipped files** is the button beside it in the same group. The eight virtual routes and the six
workouts that
come with the app are written into `virtual-routes/` once, on the first start — so one that was deleted stays
deleted, which is the point of a folder that is the list. If one is missed, this puts back the ones that are
**missing** and answers with how many; a file that is there is never touched, so a shipped route you edited
keeps your changes. It is not an update and not a reset: it is the way back for a file.

**The two kinds of control on this page.** A field takes a value you type; a **choice** (`no`/`yes`,
`off`/`on`, the units, a device's purpose) is a button, and it is a control in *both* its states — the
unchosen half of a row keeps the resting plate rather than standing there as bare words
beside a sibling that wears the amber (its label is the style's own button tier — a toggle stands beside the
form's fields, not beside the page's action button). A **checkbox** (the two under *Fan*) is a box drawn from the root
font size, so it grows with the display's *Text size*, inside a cell a control tall: the difference between
the two is the padding you click, and both are larger than they look. The choices *inside* the shifter's
dropdown are menu items and keep a menu's look.

**What you can do**

| Key | Does |
| --- | --- |
| `↑` `↓` | the group before / after the one on show — the same as a click in the menu |
| `s` | save what you changed |
| `i` | import routes — opens the desktop's file dialog to pick the folder |
| `esc` | back to the home screen, unsaved changes left alone |
| `q` | quit the app — it asks first |

`↑`/`↓` are read only while no field has the keyboard, like `s` and the letters; `esc` is not gated (it leaves
the page with or without a field in focus).

The foot is split like the home screen's: **Back** on the left (the way out) and **Save** at
the right end (what this page itself does) — both with their key in the tooltip (see
[`home-screen.md`](home-screen.md)). **Import
routes** is a button of the *Routes* group, beside the count of the library
("der `Import Routes` Button muss in die Config (zu Routes) wandern").

The form is the one screen of the app that scrolls, and it keeps the page's own inset from the scroll bar:
the form's columns are laid out in the room the menu leaves (the control column gives way before the window
does), so a group that is taller than the window still ends where the foot does, and a hint that is longer
than its column wraps inside it.

**How it saves**

* **`s` (or the Save button) writes what you changed** — one line at a time, and only the lines
  whose value you moved. Every other line, including its comment, is left exactly as it was.
* **The answer is a box over the page**: the keys that were written, and the file they went into —
  `Settings saved` / `saved mqtt.enabled` / `/home/…/config.toml`, read away with `OK`. A save with nothing
  to write answers too (*Nothing to save*), and one that failed says so there (*Settings not saved*), with the
  reason. The path lives in that box and nowhere else on the page.
* What the page's **foot** keeps is its own *state*, not its answers: the reminder that something is still
  unsaved (*unsaved changes - s writes them, esc leaves them alone*), and what a key capture heard.
* The unsaved reminder **always says what is true now**: it appears the moment the draft moves and is gone
  the moment the file is what the page says. A **fault** stays until an action replaces it — the rider does
  not undo an error by typing.
* Leave with `esc` and unsaved changes are *not* written; the reminder says so before you do.
* A change is in effect for the **next** ride, without restarting the app. The ride view keeps
  working from the copy it started with.
* Typing in a field is typing: `s`, `i` and `q` are only commands while no field has the keyboard.

**What is deliberately not here**: the broker's username and password, and Strava's client id, secret and
token — the same reason twice: a credential typed into a form ends up in a screenshot, a log line or a
commit. The Strava group reports the **state** of the connection instead. The MQTT group carries
everything else (publish on/off, broker, port, base topic, interval) and says in one line that
the credentials live in `config.toml`, written by hand — a password typed into a form is a
password that ends up in a screenshot, a log line or a commit. See
[Home Assistant](../home-assistant.md).
