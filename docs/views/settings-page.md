<!-- screenshot: docs/views/screenshots/settings-page.png -->

# Settings

`c` on the route list. The constants of the app, without an editor: a form, grouped by what the
values are for, with the label column right-aligned so the controls line up down the page.

<!-- screenshot: docs/views/screenshots/settings-page.png -->

**The groups** are *Rider*, *What the ride costs*, *Display*, *Gearing*, *Routes* and *MQTT
(Home Assistant)*. What each field means, and every key that is **not** on this page, is in
[Configuration](../configuration.md) — this page only says how the form behaves.

**How it saves**

* **`s` (or the Save button) writes what you changed** — one line at a time, and only the lines
  whose value you moved. Every other line, including its comment, is left exactly as it was.
* The footnote at the bottom left names the file it writes.
* Leave with `esc` and unsaved changes are *not* written; the status line says so before you do.
* A change is in effect for the **next** ride, without restarting the app. The ride view keeps
  working from the copy it started with.

**What is deliberately not here**: the broker's username and password. The MQTT group carries
everything else (publish on/off, broker, port, base topic, interval) and says in one line that
the credentials live in `config.toml`, written by hand — a password typed into a form is a
password that ends up in a screenshot, a log line or a commit. See
[Home Assistant](../home-assistant.md).
