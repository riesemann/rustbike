# Installing

One section per platform, and only the ones that are real: **Linux is what is built today**, so it has the
whole page; Windows and macOS have no build yet, and their sections say what is missing instead of pretending.
Where a platform is not ready, build from source — [Getting started](getting-started.md) walks that, and it is
the same `cargo` for all three.

| Platform | Status | How |
| --- | --- | --- |
| **Linux, x86_64** | built for every tag | the one-line installer, the tarball, or from source |
| **Windows** | not built yet | nothing to install; the build pass (M6) comes first |
| **macOS** | not built yet | nothing to install; signing comes first |

## Linux

### What the binary needs

* **x86_64**, and **glibc 2.35 or newer** — the release is built on Ubuntu 22.04, so anything from that
  generation on (Ubuntu 22.04+, Debian 12+, a current Arch/Manjaro) is fine. There is no ARM build.
* A desktop, Wayland or X11. The window is egui/eframe on wgpu; it was ridden on KDE/Wayland.
* **BlueZ** for the trainer, the strap and the shifting — the app speaks BLE through it.
* **`xdg-desktop-portal`** for the *Import routes* dialog on the settings page. Without one the page says so
  instead of offering a dead button.
* No Rust: the installer carries a compiled binary. Rust (rustup) is only needed to build from source.

### The one-line installer

```sh
curl --proto '=https' --tlsv1.2 -LsSf \
  https://github.com/riesemann/rustbike/releases/latest/download/rustbike-installer.sh | sh
```

It picks the archive for the machine it runs on, checks it against the sha256 the script carries, unpacks it,
and puts `rustbike` in `~/.local/bin` — then offers to add that directory to your `PATH` (it writes
`~/.local/bin/env` and a line in your shell profile that runs it). Three environment variables change what it
does:

| Variable | What it does |
| --- | --- |
| `RUSTBIKE_NO_MODIFY_PATH=1` | install, but leave your shell profiles alone |
| `RUSTBIKE_INSTALL_DIR=<dir>` | put the binary somewhere else |
| `RUSTBIKE_DOWNLOAD_URL=<url>` | take the archive from somewhere else (a local `file://` directory works) |

> The repository is private until its first public release, and GitHub's download addresses answer a browser
> without a session with `404` — so today the installer is for whoever has access to the repository. The
> tarball below is the same binary and comes from the same release.

### The tarball

Every release also carries the plain archive, for anyone who would rather unpack it by hand:

```sh
tar xf rustbike-x86_64-unknown-linux-gnu.tar.xz
./rustbike-x86_64-unknown-linux-gnu/rustbike
```

The archive holds the binary plus this README, the changelog and the licence, and a `.sha256` sits next to it
(`sha256sum -c rustbike-x86_64-unknown-linux-gnu.tar.xz.sha256`).

### Uninstalling

* the binary: `rm ~/.local/bin/rustbike`
* the receipt the installer left: `~/.config/rustbike/rustbike-receipt.json`
* your data — **this is your history**, so it is a separate decision:
  `~/.config/rustbike/config.toml` and everything under `~/.local/share/rustbike/` (see
  [Getting started](getting-started.md#where-your-data-lives))

### From source

```sh
cargo build --release        # target/release/rustbike
cargo run                    # development: opens on the home screen
```

Two system packages are needed to *build* it, and only one crate is the reason: the BLE stack reaches dbus
(`btleplug` → `bluez-async` → `libdbus-sys`), whose build script asks `pkg-config` for the dbus headers.

| Distribution | Command |
| --- | --- |
| Debian, Ubuntu | `sudo apt install libdbus-1-dev pkg-config` |
| Arch, Manjaro | `sudo pacman -S dbus pkgconf` |
| Fedora | `sudo dnf install dbus-devel pkgconf-pkg-config` |

(`wayland-sys` and `x11-dl` load their libraries at runtime, so they need no headers.) The first start writes
the commented configuration file; from there, [Getting started](getting-started.md) takes over.

### What is not built

* a **`.deb`, `.rpm`, AppImage or Flatpak** — the release carries a tarball and a shell installer, because that
  is what cargo-dist produces. An AUR package is not written either; on Arch, build from source.
* an **aarch64** build — one target is built, `x86_64-unknown-linux-gnu`.

## Windows

**Not built yet**, and not for a lack of code: the app is platform-neutral (eframe/egui, `btleplug` on WinRT)
and has simply never been compiled or run on Windows. What a first build pass has to settle:

* `#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]` in `main.rs`, or every start opens a
  console window behind the app;
* the **handlebar media remote** reads `/dev/input` and is Linux-only — that feature would not exist;
* the Strava token file is written with `0600` through `#[cfg(unix)]` and wants its own answer (an ACL);
* the BLE side has been measured against BlueZ only.

When that pass happens this section gets the `.msi` the release will carry, what it installs and what to expect
from Bluetooth there. Until then there is nothing to install.

## macOS

**Not built yet**, and it is last for a reason worth writing down: an unsigned, unnotarized application is what
makes macOS answer *"the developer cannot be verified"*, so this platform needs an Apple Developer account and
a signing and notarizing step — and there is no Mac here to test on. cargo-dist would carry the same tarball
and shell installer (it makes no `.dmg`), so the download itself will be easy; the trust is the work.

Until then there is nothing to install.
