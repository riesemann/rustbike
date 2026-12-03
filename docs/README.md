# Documentation

What the README is too short for, in the order a new rider meets it.

* **[Installing](installing.md)** — per platform: the one-line installer, the tarball, what the binary needs
  and how to uninstall it, and the two packages a build from source wants. All three platforms.
* **[Using the app](views/README.md)** — the app view by view, one page each: the home screen,
  the route picker, the ride, the navigation view, the compact HUD, the history, the end of a
  ride, the settings page. Screenshots to follow.
* **[Getting started](getting-started.md)** — what you need, how to build it, the first start,
  the first ride, where your data ends up, and the modes that work without a window.
* **[Routes](routes.md)** — GPX/TCX files, the routes directory and the *Import routes* button,
  what the app makes of a track (profile, climbs, the 100 m raster), and the eight built-in
  training profiles.
* **[Configuration](configuration.md)** — the configuration file: what each section is for,
  the keys a rider actually changes, and the app's two rules about that file.
* **[Strava](strava.md)** — the whole story for a rider: registering the API application, the config keys, the
  first upload step by step, the tips (nothing twice, what lands on Strava, rate limits), and what the app
  deliberately cannot do.
* **[A ride's card](card.md)** — the picture of a ride the app draws (the mark, the numbers, the route's
  profile), why Strava's API cannot take it, and how it lands on the activity.
* **[Home Assistant](home-assistant.md)** — rustbike as an MQTT device: the entity list, what
  is published and when, a ready-to-paste automation that runs a fan from the pedalled watts and the ridden
  speed, and a blueprint for a lamp that glows with them.
* **[Troubleshooting](troubleshooting.md)** — the trainer, the strap, shifting, the map, the
  HUD, and where a ride goes.
* **[Design notes](design.md)** — how the app works and why, for whoever reads the code: the ride
  model and its physics, the devices and shifting, the interface, and each view.

Everything here describes the current version. Where a page names a configuration key, the
commented template the app writes on its first start carries the same key — the
[main README](../README.md) has the front page (what the app is, its status, the key list, the
commands), and the [design notes](design.md) have the rest.
