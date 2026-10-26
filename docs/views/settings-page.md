# Settings

`c` on the home screen — or the **Config** button. The constants of the app, without an editor: a
form, grouped by what the values are for, with the label column right-aligned so the controls line
up down the page.

<!-- screenshot: docs/views/screenshots/settings-page.png -->

**The groups** are *Rider*, *What the ride costs*, *Display*, *Gearing*, *Routes* and *MQTT
(Home Assistant)*. What each field means, and every key that is **not** on this page, is in
[Configuration](../configuration.md) — this page only says how the form behaves.

**Importing routes happens here.** The *Import routes* button in the foot of the page — or `i` —
copies every route file out of the configured import directory that the library does not have yet,
and answers with a box ("3 routes saved", or that there was nothing new). It sits on this page
rather than on the home screen because it is done once, not before every ride; the line after it
stays as the screen's status line, so it is on the home screen's foot when you go back. The files
themselves and where they come from: [Routes](../routes.md).

**What you can do**

| Key | Does |
| --- | --- |
| `s` | save what you changed |
| `i` | import routes from the import directory |
| `esc` | back to the home screen, unsaved changes left alone |
| `q` | quit the app — it asks first |

The foot is split like the home screen's: **Save (s)** on the left (what this page itself does), and
**Import routes (i)** with **Back (esc)** at the right end (the library, and the way out).

**How it saves**

* **`s` (or the Save button) writes what you changed** — one line at a time, and only the lines
  whose value you moved. Every other line, including its comment, is left exactly as it was.
* The footnote at the bottom left names the file it writes.
* Leave with `esc` and unsaved changes are *not* written; the status line says so before you do.
* A change is in effect for the **next** ride, without restarting the app. The ride view keeps
  working from the copy it started with.
* Typing in a field is typing: `s`, `i` and `q` are only commands while no field has the keyboard.

**What is deliberately not here**: the broker's username and password. The MQTT group carries
everything else (publish on/off, broker, port, base topic, interval) and says in one line that
the credentials live in `config.toml`, written by hand — a password typed into a form is a
password that ends up in a screenshot, a log line or a commit. See
[Home Assistant](../home-assistant.md).
