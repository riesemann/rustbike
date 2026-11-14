# Installing

One section per platform. **Linux is the one that has been ridden**, **macOS and Windows have been started and
not yet ridden** — their sections say what to expect and what is still missing, instead of pretending. Where a platform is not ready, build from source — [Getting
started](getting-started.md) walks that, and it is the same `cargo` for all three.

| Platform | Status | How |
| --- | --- | --- |
| **Linux, x86_64** | built and ridden | the one-line installer, the tarball, or from source |
| **Windows, x86_64** | started since 0.11.1, not ridden yet | the `.msi`, the `.zip`, or the PowerShell installer |
| **macOS, arm64 + Intel** | started since 0.11.0, not ridden yet, unsigned | the archive for the machine, or the shell installer |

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

**Built for every tag since 0.11.0, and started since 0.11.1.** There are three ways in, and the first is what
most people want:

* **`rustbike-x86_64-pc-windows-msvc.msi`** — double-click it. It installs `rustbike.exe` to
  `C:\Program Files\rustbike\bin`, adds that folder to the **system** `PATH`, and puts *rustbike* and
  *Uninstall rustbike* in the Start menu. It is a normal Windows installer: it appears in *Apps & features*, and
  a newer version upgrades it instead of sitting beside it. It follows that `rustbike` typed in a terminal works
  only in a terminal **started after** the install — a window that was open during it keeps the old `PATH`.
* **Removing it again:** *Uninstall rustbike* in the Start menu, or *Settings → Apps → Installed apps →
  rustbike → Uninstall*. Both call the same `msiexec /x`, which takes the binary **and** the `PATH` entry back
  out (the installer added it as a non-permanent entry). Deleting `C:\Program Files\rustbike` by hand is the one
  thing not to do: the registration and the `PATH` entry stay behind, and the next installer believes the app is
  still there. **What an uninstall leaves alone is your riding:** routes, rides and virtual routes live in
  `%USERPROFILE%\.local\share\rustbike`, the configuration in `%APPDATA%\rustbike\config\config.toml`, and both
  stay where they are — they are yours, not the installer's.
* **`rustbike-x86_64-pc-windows-msvc.zip`** — unpack it anywhere and run `rustbike.exe`. Nothing is
  installed, nothing is registered; the folder *is* the app.
* **the PowerShell installer** — `rustbike-installer.ps1` fetches the archive for the machine and puts
  `rustbike.exe` in `%USERPROFILE%\.local\bin` (the same script logic as the shell one, with
  `RUSTBIKE_INSTALL_DIR` and `RUSTBIKE_NO_MODIFY_PATH` to steer it).

What it needs: **Windows 10 or 11 on x64**, and Bluetooth for the trainer, the strap and the shifting.

What to expect on a first run, and what is still open:

* **No console window** — that is deliberate (`windows_subsystem`), so there is no log to read. Everything
  the app has to say is in the window itself: the foot line of a screen and the boxes it opens.
* **The data folder is a Linux path:** rides, routes and virtual routes go to
  `%USERPROFILE%\.local\share\rustbike`, while the configuration lands in `%APPDATA%\rustbike\config\config.toml`.
  Native Windows places are a thing to do.
* **The handlebar media remote does not exist here.** It is read out of `/dev/input`, which is Linux's, and
  the app says so instead of pretending to look for it.
* **The first run was done on 2026-11-14** (the 0.11.1 installer): the window opens, and the app finds the
  trainer, the heart-rate strap, the fan and the Zwift Click. Riding it on Windows has not been done yet, and the
  run turned up a Bluetooth wart that is still being looked at.

## macOS

**Built for every tag since 0.11.0, for both kinds of Mac; it has been started, and nobody has ridden it yet.**
The archives carry the minimum the linker recorded: **macOS 10.12** for the Intel build and **macOS 11.0** for Apple Silicon.

* `rustbike-aarch64-apple-darwin.tar.xz` — Apple Silicon (M1 and later)
* `rustbike-x86_64-apple-darwin.tar.xz` — Intel

Unpack, then run `./rustbike` — and expect macOS to refuse the first time, because the build is **not signed
and not notarized**: *"rustbike cannot be opened because the developer cannot be verified."* Two ways past it,
both of them a one-off:

* right-click the binary → **Open** → **Open** again in the dialog, or
* `xattr -d com.apple.quarantine rustbike`

The shell installer works here too (`rustbike-installer.sh`, the same one Linux gets — it picks the archive
for the machine) and installs to `~/.local/bin`. A `.dmg` is not built; the release carries tarballs.

Signing and notarizing would need an Apple Developer account and a certificate in CI — that is a decision, not
a code change, and until it is made every Mac user has to do the right-click dance once.

What is still open, exactly as on Windows: the data folder is `~/.local/share/rustbike` (a Linux path) and the
handlebar remote does not exist. What the first Mac run did show is in *Known limitations* of the newest release:
with no Click in range the app's own hunt for a shifter tears the trainer's session down for its first three
attempts, and a rider either waits that out or names a shifter in `[devices] shifter_name`.
