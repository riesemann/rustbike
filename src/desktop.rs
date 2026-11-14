//! The desktop's own tools: the file manager, and the browser.
//!
//! Two things the app **asks the session for** instead of doing itself — which file manager the rider has, and
//! which browser. The app guesses nothing and ships neither: it hands over a path or an address and lets the
//! desktop decide.
//!
//! The candidates are built as values ([`open_commands`], [`reveal_commands`]) and then tried in order, so
//! **what would be run** is something a test can hold. Running them is the edge no test touches: it would open
//! a window on whoever runs the suite.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{Context, Result, bail};

/// One thing to run: a program and its arguments.
///
/// A value rather than a [`Command`], because a `Command` cannot be compared — and "which file manager would
/// this desktop be asked for, and with what" is exactly the half of this module that is worth a test.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Launch {
    pub program: String,
    pub args: Vec<String>,
}

impl Launch {
    fn new(program: &str, args: Vec<String>) -> Self {
        Self {
            program: program.to_string(),
            args,
        }
    }

    fn command(&self) -> Command {
        let mut command = Command::new(&self.program);
        command.args(&self.args);
        command
    }
}

/// Hand an address to the desktop's own opener.
pub fn open_url(url: &str) -> Result<()> {
    run(&open_commands(url))
}

/// Show a file in the file manager — **selected**, where the file manager can do that, so the next gesture is
/// a drag out of the window that just opened.
pub fn reveal(path: &Path) -> Result<()> {
    run(&reveal_commands(path))
}

/// The commands that would open `url`, best first.
pub fn open_commands(url: &str) -> Vec<Launch> {
    let url = url.to_string();
    #[cfg(target_os = "linux")]
    {
        vec![Launch::new("xdg-open", vec![url])]
    }
    #[cfg(target_os = "macos")]
    {
        vec![Launch::new("open", vec![url])]
    }
    #[cfg(target_os = "windows")]
    {
        vec![Launch::new(
            "cmd",
            vec!["/C".into(), "start".into(), "".into(), url],
        )]
    }
}

/// The commands that would reveal `path`, best first: the file managers that can *select* a file, and the
/// desktop's own opener as the last way out — it opens the folder, which is one click from the file.
///
/// Named per file manager rather than probed for: a missing one fails to spawn and the next candidate is
/// tried, so a desktop that has none of them still gets its folder opened by `xdg-open`.
pub fn reveal_commands(path: &Path) -> Vec<Launch> {
    let file = path.to_string_lossy().into_owned();
    #[cfg(target_os = "linux")]
    {
        let parent = folder_of(path).to_string_lossy().into_owned();
        vec![
            Launch::new("dolphin", vec!["--select".into(), file.clone()]),
            Launch::new("nautilus", vec!["--select".into(), file.clone()]),
            Launch::new("xdg-open", vec![parent]),
        ]
    }
    #[cfg(target_os = "macos")]
    {
        vec![Launch::new("open", vec!["-R".into(), file])]
    }
    #[cfg(target_os = "windows")]
    {
        vec![Launch::new("explorer", vec![format!("/select,{file}")])]
    }
}

/// Try the candidates in order and stop at the first that starts. The window belongs to the program that was
/// started: nothing here waits for it, and nothing talks to it.
fn run(candidates: &[Launch]) -> Result<()> {
    // **Nothing is started under a test.** A test that reaches this edge — and one that presses a row's
    // picture square does — would open a file manager or a browser window on whoever runs the suite, which
    // is exactly what a test must not do to the machine it runs on. What is worth testing here is the
    // *decision* (which program, with which arguments), and that is a value a test holds directly
    // (`open_commands`, `reveal_commands`); the launch itself stays the one untested edge, the way the
    // browser that OAuth opens always was.
    if cfg!(test) {
        return Ok(());
    }
    let mut failure: Option<std::io::Error> = None;
    for candidate in candidates {
        match candidate
            .command()
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            Ok(_) => return Ok(()),
            Err(err) => failure = Some(err),
        }
    }
    let Some(err) = failure else {
        bail!("nothing to run");
    };
    match candidates.first() {
        Some(first) => Err(err).with_context(|| format!("cannot run {}", first.program)),
        None => Err(err).context("cannot start a program"),
    }
}

/// The folder a path lives in, as a path — the fallback a reveal needs when the file manager will not take a
/// file directly.
pub fn folder_of(path: &Path) -> PathBuf {
    match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.to_path_buf(),
        _ => PathBuf::from("."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The address goes to the desktop's own opener, and nothing is guessed about which browser that is.
    #[test]
    fn an_address_goes_to_the_desktops_opener() {
        let commands = open_commands("https://www.strava.com/activities/1/edit");
        let first = commands.first().expect("a way to open it");
        #[cfg(target_os = "linux")]
        assert_eq!(first.program, "xdg-open");
        assert_eq!(
            first.args,
            vec!["https://www.strava.com/activities/1/edit".to_string()],
            "the address, unchanged"
        );
    }

    /// A file is shown **selected** where the file manager can do that, and the last way out opens the folder
    /// — so the picture is one gesture from being dragged onto Strava.
    #[test]
    fn a_file_is_revealed_selected_with_the_folder_as_the_way_out() {
        let path = Path::new("/home/rider/.local/share/rustbike/exports/ride-7.png");
        let commands = reveal_commands(path);
        let names: Vec<&str> = commands.iter().map(|c| c.program.as_str()).collect();
        assert_eq!(
            names,
            ["dolphin", "nautilus", "xdg-open"],
            "the file managers that can select, then the session's own opener"
        );
        assert_eq!(
            commands[0].args,
            ["--select", path.to_str().expect("a path")]
        );
        assert_eq!(
            commands[1].args,
            ["--select", path.to_str().expect("a path")]
        );
        assert_eq!(
            commands[2].args,
            ["/home/rider/.local/share/rustbike/exports"],
            "and the last one opens the folder the file is in"
        );
        assert_eq!(
            folder_of(path),
            Path::new("/home/rider/.local/share/rustbike/exports")
        );
        assert_eq!(
            folder_of(Path::new("ride-7.png")),
            Path::new("."),
            "a bare name has no folder of its own"
        );
    }
}
