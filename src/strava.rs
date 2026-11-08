//! Handing a finished ride to Strava: the authorization, the upload and the token that outlives both.
//!
//! Three things happen here, and each is deliberately small:
//!
//! 1. **Authorization** — the browser is sent to Strava's own page with `scope=activity:write` and comes
//!    back to a **local** listener ([`Listener`]) with a code that is exchanged for a token. The app asks
//!    for the write scope and **nothing else**: no read scope, no athlete name, no list of activities. A
//!    consequence worth stating, because it shapes the code: the app can never ask Strava what it already
//!    has — the only place that is answered is the upload itself, whose answer names a `duplicate`
//!    ([`Status::Duplicate`]), and the rest is the local marker in the ride's sidecar
//!    ([`crate::record::StravaUpload`]).
//! 2. **The upload** — Strava takes the file as `multipart/form-data` and answers with an **id**, not an
//!    activity: the file is merely queued. Whether it becomes an activity is a second question, asked by
//!    polling (`GET /uploads/{id}`) until Strava names an activity or an error ([`Status`]). Recording a
//!    success without that second step would be the app claiming something it never heard.
//! 3. **The token** — an access token lasts six hours and every refresh returns a **new** refresh token,
//!    after which the old one stops working. So the token is renewed *before* it expires and whatever came
//!    back is written down at once ([`save_tokens`]).
//!
//! The work runs in its own thread with a channel ([`Uploader`]), like the fan and the MQTT publisher, and
//! for the same reason: an HTTP request must not be made inside a frame. What a job and its answers are is
//! [`Job`] and [`Word`]; everything below them is a plain function over strings and bytes, which is what
//! makes the flow testable without an account.
//!
//! Nothing here is a secret store: the client secret comes from the config, and the token from a file the
//! rider owns. Neither is logged, and neither is ever put in a ride's sidecar.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use serde::{Deserialize, Serialize};

use crate::config::Config;

/// Where the browser is sent to ask the rider for permission.
pub const AUTHORIZE_URL: &str = "https://www.strava.com/oauth/authorize";
/// Where an authorization code — and later a refresh token — is exchanged for an access token.
///
/// Strava's guide names this URL in its own words ("The application must now call the POST
/// https://www.strava.com/oauth/token"); its example further down uses `/api/v3/oauth/token`, which is the
/// same handler.
pub const TOKEN_URL: &str = "https://www.strava.com/oauth/token";
/// Where a finished file is handed over.
pub const UPLOAD_URL: &str = "https://www.strava.com/api/v3/uploads";
/// Strava's own file uploader, for the rider to use **by hand** — the way that needs no API application, no
/// subscription and no permission from anybody.
///
/// It is the address Strava's own help names ("You can upload files directly to Strava via our file
/// uploader, found here: http://www.strava.com/upload/select"), and their instructions for it are to press
/// **Choose files** and browse to the folder the file is in — which is why the app shows that file in the
/// file manager rather than trying to fill the form itself: a browser's file box cannot be filled from
/// outside, and a path pasted into it is not a file.
pub const UPLOAD_PAGE: &str = "https://www.strava.com/upload/select";
/// The one scope this app asks for.
///
/// `activity:write` is what the API reference gives as "access to create manual activities and uploads".
/// The read scopes are deliberately absent: the app displays nothing it would have to read back, and a
/// permission nobody uses is a permission that should not be asked for.
pub const SCOPE: &str = "activity:write";
/// The format the ride is handed over in — the file the recorder already writes.
pub const DATA_TYPE: &str = "tcx";

/// How long a straight HTTP request may take.
const HTTP_TIMEOUT: Duration = Duration::from_secs(60);
/// How long the upload request itself may take — a ride's TCX is a megabyte or two.
const UPLOAD_TIMEOUT: Duration = Duration::from_secs(300);
/// What Strava is told this ride is called from **outside** the app.
///
/// The ride's own file name, prefixed: a ride is `ride-1792851050.tcx` because that is the second it
/// started, so the id is stable, unique per ride and readable — which is what makes it worth sending at
/// all (Strava shows it as the activity's external id, and it is the one thing that could tell two
/// uploads of the same ride apart without reading anything back).
pub fn external_id_of(tcx: &Path) -> String {
    let stem = tcx
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("ride");
    format!("rustbike-{stem}")
}

/// Strava's own rule: an access token with an hour or less left is renewed rather than used. Its guide
/// says a refresh returns the existing token while more than 3600 s are left, and a new one otherwise.
const REFRESH_WHEN_LEFT_S: i64 = 3600;
/// How often the upload's processing status is asked for, and how long that may go on.
///
/// Strava's guide recommends one second or more and says the mean processing time is under two seconds.
const POLL_EVERY: Duration = Duration::from_secs(2);
const POLL_UNTIL: Duration = Duration::from_secs(120);
/// How long the browser may take to come back from Strava's page.
const AUTHORIZE_WAIT: Duration = Duration::from_secs(300);

/// Where the browser is sent back to. The **domain** of this URL is what the registered application names
/// as its authorization callback domain (`127.0.0.1`), which is why the port may change but the host may
/// not.
/// What Strava is told about **how** the ride was ridden: on a trainer, always.
///
/// A constant and not a setting, because it is not a decision a rider makes about one ride — the app is for
/// rides on a trainer, and an activity that was ridden on one says so. (This is the *trainer flag*; the
/// activity's **type** is [`SPORT_TYPE`], a field of its own.)
pub const TRAINER: &str = "true";

/// The activity type the app asks Strava for: `VirtualRide`, because every ride it records is ridden on a
/// trainer — and Strava's type for one is exactly that.
///
/// Sent as the upload's `sport_type`, which overrides what Strava would otherwise read out of the file. The
/// file's own `Sport="Biking"` would become a plain outdoor `Ride`, which would be a lie about a trainer
/// session. The field is one value, so a ride cannot be both `VirtualRide` and `GravelRide`: the surface
/// (gravel, MTB) stays in the name, which is where Strava shows it beside the type.
///
/// **The field is documented on one of Strava's two pages and not the other** — `How to Upload an Activity`
/// lists `sport_type` (case sensitive, "Overrides type detected from file"), while the *reference* for the
/// same endpoint lists only `file`, `name`, `description`, `trainer`, `commute`, `tags`, `data_type` and
/// `external_id`. So the live endpoint is not known here to honour it; an upload is where that shows. Sending
/// it is the harmless side of the bet: if Strava ignores it, the activity is the plain `Ride` it would have
/// been anyway, and its type can be set on the activity's own page.
pub const SPORT_TYPE: &str = "VirtualRide";

pub fn redirect_uri(port: u16) -> String {
    format!("http://127.0.0.1:{port}/callback")
}

/// The path the token is kept in: beside the rides, in the app's own data directory.
///
/// Not in the config file, and that is the point: the config is a file a rider edits and may copy around,
/// while this one is written by the app and holds a credential.
pub fn token_path(data_dir: &Path) -> PathBuf {
    data_dir.join("strava-token.json")
}

/// What the browser said when Strava sent it back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Callback {
    /// The rider agreed: here is the code to exchange.
    Code(String),
    /// The rider said no on Strava's page.
    Denied(String),
    /// Not the answer: another request to the same port (a favicon, a second tab), which is not a reason to
    /// stop waiting.
    Other,
}

/// Read the browser's own request line and say what it came for.
///
/// Kept as a plain function over the raw request for the reason the whole module is written this way: the
/// strings here are what a test can hand it, and what a real browser sends on the day is not reproducible.
pub fn parse_callback(request: &str) -> Callback {
    let Some(target) = request.split_whitespace().nth(1) else {
        return Callback::Other;
    };
    let Some((_, query)) = target.split_once('?') else {
        return Callback::Other;
    };
    let mut code = None;
    let mut error = None;
    for pair in query.split('&') {
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        match key {
            "code" => code = Some(percent_decode(value)),
            "error" => error = Some(percent_decode(value)),
            _ => {}
        }
    }
    match (code, error) {
        (Some(code), _) if !code.is_empty() => Callback::Code(code),
        (_, Some(error)) if !error.is_empty() => Callback::Denied(error),
        _ => Callback::Other,
    }
}

/// `activity%3Awrite` → `activity:write`. A code or a scope arrives URL-encoded, and a `:` is one of the
/// characters a browser encodes.
fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(high), Some(low)) = (hex(bytes[i + 1]), hex(bytes[i + 2]))
        {
            out.push(high * 16 + low);
            i += 3;
            continue;
        }
        out.push(if bytes[i] == b'+' { b' ' } else { bytes[i] });
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

/// The local listener Strava's redirect lands on.
///
/// **Bound before the browser is opened**, and that ordering is the whole reason this is a type rather than
/// a function: a redirect that arrives before the socket is listening is a connection refused in the
/// rider's browser, and the code in that request is then lost — the code is short-lived and single-use, so
/// the only way out would be a second trip through Strava's page.
#[derive(Debug)]
pub struct Listener {
    listener: TcpListener,
    deadline: Instant,
    /// Kept so the timeout can say how long it waited without being worked out from the deadline.
    wait: Duration,
}

impl Listener {
    pub fn bind(port: u16, wait: Duration) -> Result<Self> {
        let listener = TcpListener::bind(("127.0.0.1", port)).with_context(|| {
            format!("cannot listen on 127.0.0.1:{port} - is another program using that port?")
        })?;
        listener
            .set_nonblocking(true)
            .context("cannot put the callback listener in non-blocking mode")?;
        Ok(Self {
            listener,
            deadline: Instant::now() + wait,
            wait,
        })
    }

    /// Wait for the browser, and say what it came for.
    ///
    /// Anything that is not the answer (a favicon request, a probe from something else on the machine) is
    /// answered politely and the waiting continues: a stray request must not cost the round trip.
    pub fn wait(&self) -> Result<Callback> {
        while Instant::now() < self.deadline {
            match self.listener.accept() {
                Ok((stream, _)) => match self.answer(stream) {
                    Callback::Other => continue,
                    answer => return Ok(answer),
                },
                Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(50));
                }
                Err(err) => return Err(err).context("cannot accept the callback connection"),
            }
        }
        bail!(
            "Strava did not redirect the browser back within {} s",
            self.wait.as_secs()
        )
    }

    fn answer(&self, mut stream: TcpStream) -> Callback {
        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
        let mut buffer = [0u8; 4096];
        let read = stream.read(&mut buffer).unwrap_or(0);
        let request = String::from_utf8_lossy(&buffer[..read]).into_owned();
        let answer = parse_callback(&request);
        let page = match &answer {
            Callback::Other => NOT_OURS,
            Callback::Code(_) => PAGE_OK,
            // Whatever Strava called it, the answer is the same page: nothing happened.
            Callback::Denied(_) => PAGE_DENIED,
        };
        let _ = stream.write_all(page.as_bytes());
        let _ = stream.flush();
        answer
    }
}

/// What the browser is told once it lands. It is the only part of this app that is ever seen in a browser,
/// so it says what happened and that the tab can be closed.
const PAGE_OK: &str = "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nConnection: close\r\n\r\n<!doctype html><html><head><meta charset=\"utf-8\"><title>rustbike</title></head><body style=\"font-family:sans-serif;background:#12161c;color:#e8ecf2;padding:3rem\"><h2>rustbike is connected to Strava</h2><p>You can close this tab and go back to the app.</p></body></html>";
const PAGE_DENIED: &str = "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nConnection: close\r\n\r\n<!doctype html><html><head><meta charset=\"utf-8\"><title>rustbike</title></head><body style=\"font-family:sans-serif;background:#12161c;color:#e8ecf2;padding:3rem\"><h2>Not connected</h2><p>The permission was not given. Nothing was changed &mdash; you can close this tab.</p></body></html>";
const NOT_OURS: &str = "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";

/// What Strava handed back for a token: the pair, and when the access token stops working.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Tokens {
    pub access_token: String,
    /// Rotates on every refresh — the newest one has to be written down, or the next exchange fails.
    pub refresh_token: String,
    /// Seconds since the epoch, as Strava reports it.
    pub expires_at: i64,
    /// The scopes Strava says it granted, space-delimited. It may differ from what was asked for: the rider
    /// can untick a box on the consent page.
    #[serde(default)]
    pub scope: String,
}

impl Tokens {
    /// Whether the token should be renewed rather than used.
    pub fn needs_refresh(&self, now_unix: i64) -> bool {
        self.expires_at - now_unix <= REFRESH_WHEN_LEFT_S
    }

    /// Whether this token can create an upload.
    ///
    /// An empty scope means "not said" (Strava always sends it, but a file written by an older build may
    /// not carry it) and is not held against the token; a scope that is there and does not include
    /// `activity:write` is the case worth catching, because it is what an unticked consent page looks like.
    pub fn can_upload(&self) -> bool {
        self.scope.trim().is_empty()
            || self
                .scope
                .split_whitespace()
                .any(|granted| granted == SCOPE)
    }
}

/// Read the token file, or `None` where there is none (or where it cannot be understood — a damaged token
/// file is a reason to authorize again, not a fault to show).
pub fn load_tokens(path: &Path) -> Option<Tokens> {
    let text = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

/// Write the token file, and make it readable by its owner alone.
///
/// The permission is set on the open file rather than afterwards, because a file that is briefly
/// world-readable has been world-readable: [`std::os::unix::fs::OpenOptionsExt::mode`] applies at creation.
pub fn save_tokens(path: &Path, tokens: &Tokens) -> Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).with_context(|| format!("cannot create {}", dir.display()))?;
    }
    let text = serde_json::to_string_pretty(tokens).context("cannot write the token")?;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options
        .open(path)
        .with_context(|| format!("cannot write {}", path.display()))?;
    file.write_all(text.as_bytes())
        .with_context(|| format!("cannot write {}", path.display()))?;
    Ok(())
}

/// The browser's address for asking the rider for permission.
pub fn authorize_url(client_id: &str, port: u16) -> String {
    format!(
        "{AUTHORIZE_URL}?client_id={}&redirect_uri={}&response_type=code&approval_prompt=auto&scope={}",
        encode(client_id),
        encode(&redirect_uri(port)),
        encode(SCOPE),
    )
}

/// The browser's address for an activity that is already on Strava — the page whose **pencil** holds the
/// Media box a ride's card is dragged into.
///
/// A web address and not an API call, because a picture cannot be uploaded: the upload endpoint takes the
/// ride's file and nothing else (see [`crate::card`]), so the last gesture is the rider's — and all the app
/// can do about it is put him on the page where it happens. The address asks for no token and no scope: the
/// browser is already signed in as him, which is the one session this app never touches.
pub fn activity_url(activity_id: u64) -> String {
    format!("https://www.strava.com/activities/{activity_id}/edit")
}

/// Percent-encode a query value. The characters that matter here are `:` in the scope and the `/` of the
/// redirect URI; everything else is left alone so that the URL stays readable.
fn encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// What Strava's answer to a poll says about the upload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    /// Queued: the file is being processed, and there is nothing to show yet.
    Processing,
    /// It is on Strava as an activity.
    Ready(u64),
    /// Strava already has this ride. The id is the activity that was there before, where Strava names it.
    Duplicate(Option<u64>),
    /// It will not become an activity, and this is why.
    Failed(String),
}

/// Read one answer to `GET /uploads/{id}`.
///
/// Decided by the **fields** rather than by the sentence in `status`: the wording is Strava's to change
/// ("Your activity is ready." is prose, not an enum), while an `activity_id` that is set and an `error`
/// that is not are the two things the endpoint actually promises.
pub fn parse_status(json: &str) -> Result<Status> {
    #[derive(Deserialize)]
    struct Answer {
        #[serde(default)]
        activity_id: Option<u64>,
        #[serde(default)]
        error: Option<String>,
        #[serde(default)]
        status: Option<String>,
    }
    let answer: Answer = serde_json::from_str(json)
        .with_context(|| format!("Strava's answer is not JSON: {}", one_line(json)))?;
    let error = answer
        .error
        .map(|error| error.trim().to_string())
        .filter(|error| !error.is_empty());
    if let Some(error) = error {
        if error.to_ascii_lowercase().contains("duplicate") {
            return Ok(Status::Duplicate(
                duplicate_of(&error).or(answer.activity_id),
            ));
        }
        return Ok(Status::Failed(error));
    }
    if let Some(activity_id) = answer.activity_id {
        return Ok(Status::Ready(activity_id));
    }
    // An error sentence without either field: Strava's processing gave up, and saying "still processing"
    // forever would leave the app waiting for something that is not coming.
    if let Some(status) = answer.status
        && status.to_ascii_lowercase().contains("error")
    {
        return Ok(Status::Failed(status));
    }
    Ok(Status::Processing)
}

/// The activity id inside Strava's duplicate sentence ("duplicate of 123456"), where it names one.
fn duplicate_of(error: &str) -> Option<u64> {
    // The **last** run of digits, so "duplicate of 12345" gives 12345: taken by running the split
    // backwards rather than by iterating all of it, which clippy is right to point out.
    let tail = error
        .split(|c: char| !c.is_ascii_digit())
        .rfind(|part| !part.is_empty())?;
    tail.parse().ok()
}

/// The upload Strava accepted: its own id, which the status is then asked for.
pub fn parse_upload_id(json: &str) -> Result<u64> {
    #[derive(Deserialize)]
    struct Answer {
        #[serde(default)]
        id: Option<u64>,
        #[serde(default)]
        id_str: Option<String>,
        #[serde(default)]
        error: Option<String>,
    }
    let answer: Answer = serde_json::from_str(json)
        .with_context(|| format!("Strava's answer is not JSON: {}", one_line(json)))?;
    if let Some(id) = answer.id {
        return Ok(id);
    }
    if let Some(id) = answer.id_str.and_then(|id| id.parse().ok()) {
        return Ok(id);
    }
    Err(anyhow!(
        "Strava did not accept the upload: {}",
        answer
            .error
            .filter(|error| !error.trim().is_empty())
            .unwrap_or_else(|| one_line(json))
    ))
}

/// The first line of an answer, for an error message that has to fit in a status line.
fn one_line(text: &str) -> String {
    let line = text
        .lines()
        .find(|line| !line.trim().is_empty())
        .unwrap_or("");
    let mut line = line.trim().to_string();
    if line.len() > 200 {
        line.truncate(200);
        line.push('…');
    }
    line
}

/// The body of a multipart upload, as bytes.
///
/// Built here rather than by a library, and with the **boundary chosen by the caller**, so that the whole
/// body is a value a test can compare byte for byte. (`ureq::multipart::Form` picks a random boundary,
/// which is right for the wire and useless for a fixture.)
pub fn multipart(boundary: &str, fields: &[(&str, &str)], file: (&str, &str, &[u8])) -> Vec<u8> {
    let (field, filename, bytes) = file;
    let mut body = Vec::new();
    for (name, value) in fields {
        body.extend_from_slice(
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n"
            )
            .as_bytes(),
        );
    }
    body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"{field}\"; filename=\"{filename}\"\r\nContent-Type: application/octet-stream\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(bytes);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    body
}

/// What the app needs to know about its Strava connection, taken from the config once per job.
///
/// A snapshot and not a reference: the job travels to another thread, and the settings page may have
/// changed the config by the time the worker gets there. What it carries is the current intent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Client {
    pub client_id: String,
    pub client_secret: String,
    pub token_path: PathBuf,
    /// The port the local listener binds, and therefore the port in the redirect URI.
    pub port: u16,
}

impl Client {
    pub fn from_config(config: &Config) -> Self {
        Self {
            client_id: config.strava.client_id.trim().to_string(),
            client_secret: config.strava.client_secret.trim().to_string(),
            token_path: token_path(&config.data_dir()),
            port: config.strava.redirect_port,
        }
    }

    /// Whether the two values the rider has to enter himself are there.
    pub fn configured(&self) -> bool {
        !self.client_id.is_empty() && !self.client_secret.is_empty()
    }
}

/// Why an upload did not happen, split by what the rider can do about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Problem {
    /// There is no usable token: the way on is the browser, not a retry.
    NoToken(String),
    /// Everything else, in words meant to be read.
    Failed(String),
}

impl Problem {
    fn failed(error: anyhow::Error) -> Self {
        Self::Failed(format!("{error:#}"))
    }
}

/// How the connection stands, as a page can show it — **never the token itself**, only its state.
///
/// Three states, and only two of them are anything to do: "the app is not registered" and "registered but
/// never authorized" are two different next steps, while a connection that carries a token says just that.
/// How long that token has left is deliberately **not** in it: a rider does nothing with the number (the
/// app renews the token by itself while an hour is still left) and a line that counts a time down is read
/// as a deadline for something.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Connection {
    /// No client id and secret in the config: nothing can be asked for yet.
    Unconfigured,
    /// Registered, but nothing has been authorized: the next upload offers the browser.
    Never,
    /// There is a token: uploading works, and it goes on working by itself.
    Connected,
}

/// The state of the connection, read from the config's path and the token file.
pub fn connection(client: &Client) -> Connection {
    if !client.configured() {
        return Connection::Unconfigured;
    }
    match load_tokens(&client.token_path) {
        Some(_) => Connection::Connected,
        None => Connection::Never,
    }
}

impl Connection {
    /// The line a screen shows for it.
    ///
    /// It names the **state**: a description built from [`Connection::describe`] carries no part of the
    /// token, and the test pins that (`the_connection_line_never_carries_the_token`) — a status line is
    /// read by whoever walks past the screen, and a credential that reaches a screen has been shown.
    pub fn describe(&self) -> String {
        match *self {
            Connection::Unconfigured => {
                "no API application yet - put client_id and client_secret into [strava]".to_string()
            }
            Connection::Never => "not connected - the first upload opens the browser".to_string(),
            Connection::Connected => "connected".to_string(),
        }
    }
}

/// One thing to do, self-contained: which ride, and the connection it is to be done over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Job {
    /// Ask the rider for permission in the browser, and keep the token that comes back.
    Authorize { client: Client },
    /// Hand one ride's file over.
    Upload {
        client: Client,
        /// The ride's sidecar — what is marked once Strava has it
        /// ([`crate::history::mark_uploaded`]).
        sidecar: PathBuf,
        /// The ride's own file, exactly the one the recorder wrote.
        tcx: PathBuf,
        /// What the activity is to be called.
        name: String,
        /// What Strava should know as this ride's name from outside the app.
        external_id: String,
    },
}

/// What the worker says about the job it was given.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Word {
    /// What is happening, in words — a status line, not a result.
    Saying(String),
    /// The browser came back and there is a token now.
    Authorized,
    /// The ride is on Strava. `duplicate` means it was already there and Strava said so.
    Uploaded {
        activity_id: Option<u64>,
        duplicate: bool,
    },
    /// It did not work. `needs_authorize` is the one failure a rider fixes in a browser.
    Failed {
        reason: String,
        needs_authorize: bool,
    },
}

/// The worker: one thread, one job at a time, no reactor.
pub struct Uploader {
    jobs: Sender<Job>,
    words: Receiver<Word>,
}

impl Uploader {
    /// Start the thread. It lives as long as the app does and returns to waiting between jobs.
    pub fn start() -> Self {
        let (jobs_tx, jobs) = mpsc::channel::<Job>();
        let (words_tx, words) = mpsc::channel::<Word>();
        std::thread::Builder::new()
            .name("strava".to_string())
            .spawn(move || {
                while let Ok(job) = jobs.recv() {
                    run(job, &mut |word| {
                        let _ = words_tx.send(word);
                    });
                }
            })
            .expect("cannot start the Strava thread");
        Self {
            jobs: jobs_tx,
            words,
        }
    }

    /// Hand it something to do. `false` means the worker is gone.
    pub fn ask(&self, job: Job) -> bool {
        self.jobs.send(job).is_ok()
    }

    /// Everything it has said since the last time this was called.
    pub fn poll(&mut self) -> Vec<Word> {
        self.words.try_iter().collect()
    }
}

/// Do one job. A plain function over a `say` sink, so the whole flow can be driven by a test.
pub fn run(job: Job, say: &mut dyn FnMut(Word)) {
    match job {
        Job::Authorize { client } => authorize(&client, say),
        Job::Upload {
            client,
            tcx,
            name,
            external_id,
            ..
        } => upload_ride(&client, &tcx, &name, &external_id, say),
    }
}

/// Send the browser to Strava and keep what comes back.
fn authorize(client: &Client, say: &mut dyn FnMut(Word)) {
    let outcome = (|| -> std::result::Result<(), Problem> {
        if !client.configured() {
            return Err(Problem::Failed(
                "no client id and client secret in [strava] - create the API application on Strava's site \
                 first"
                    .to_string(),
            ));
        }
        // Bound **before** the browser is opened: the redirect must find somebody listening.
        let listener = Listener::bind(client.port, AUTHORIZE_WAIT).map_err(Problem::failed)?;
        let url = authorize_url(&client.client_id, client.port);
        say(Word::Saying(
            "waiting for the browser - allow rustbike on Strava's page".to_string(),
        ));
        if let Err(err) = crate::desktop::open_url(&url) {
            return Err(Problem::Failed(format!(
                "{err:#} - open this address in a browser yourself: {url}"
            )));
        }
        match listener.wait().map_err(Problem::failed)? {
            Callback::Code(code) => {
                say(Word::Saying("exchanging the code for a token".to_string()));
                let tokens = exchange_code(client, &code).map_err(Problem::failed)?;
                save_tokens(&client.token_path, &tokens).map_err(Problem::failed)?;
                Ok(())
            }
            Callback::Denied(_) => Err(Problem::Failed(
                "the permission was not given on Strava's page".to_string(),
            )),
            Callback::Other => Err(Problem::Failed(
                "Strava did not redirect the browser back".to_string(),
            )),
        }
    })();

    match outcome {
        Ok(()) => say(Word::Authorized),
        Err(problem) => say(word_of(problem)),
    }
}

/// One ride: a token, the file, and then the wait for it to become an activity.
fn upload_ride(
    client: &Client,
    tcx: &Path,
    name: &str,
    external_id: &str,
    say: &mut dyn FnMut(Word),
) {
    let outcome = (|| -> std::result::Result<(Option<u64>, bool), Problem> {
        if !client.configured() {
            return Err(Problem::Failed(
                "no client id and client secret in [strava]".to_string(),
            ));
        }
        let access_token = access_token(client, say).map_err(Problem::NoToken)?;
        let bytes = std::fs::read(tcx)
            .map_err(|err| Problem::Failed(format!("cannot read {}: {err}", tcx.display())))?;
        say(Word::Saying(format!(
            "uploading {name} ({} KiB)",
            bytes.len() / 1024
        )));
        let id = upload_file(&access_token, &bytes, name, external_id).map_err(Problem::failed)?;
        say(Word::Saying("Strava is processing the ride".to_string()));
        let status = wait_for_status(client, &access_token, id, POLL_EVERY, POLL_UNTIL)
            .map_err(Problem::failed)?;
        match status {
            Status::Ready(activity_id) => Ok((Some(activity_id), false)),
            Status::Duplicate(activity_id) => Ok((activity_id, true)),
            Status::Failed(reason) => Err(Problem::Failed(format!(
                "Strava did not accept the ride: {reason}"
            ))),
            Status::Processing => Err(Problem::Failed(
                "Strava is still processing the ride - try the upload again in a minute"
                    .to_string(),
            )),
        }
    })();

    match outcome {
        Ok((activity_id, duplicate)) => say(Word::Uploaded {
            activity_id,
            duplicate,
        }),
        Err(problem) => say(word_of(problem)),
    }
}

fn word_of(problem: Problem) -> Word {
    match problem {
        Problem::NoToken(reason) => Word::Failed {
            reason,
            needs_authorize: true,
        },
        Problem::Failed(reason) => Word::Failed {
            reason,
            needs_authorize: false,
        },
    }
}

/// A usable access token: the stored one, renewed first if it is about to run out.
fn access_token(client: &Client, say: &mut dyn FnMut(Word)) -> std::result::Result<String, String> {
    let Some(tokens) = load_tokens(&client.token_path) else {
        return Err("rustbike is not connected to Strava yet".to_string());
    };
    let now = now_unix();
    let tokens = if tokens.needs_refresh(now) {
        say(Word::Saying("renewing the Strava token".to_string()));
        let renewed = refresh_tokens(client, &tokens.refresh_token)
            .map_err(|err| format!("cannot renew the Strava token: {err:#}"))?;
        // Written down at once: Strava rotates the refresh token, and the old one stops working.
        save_tokens(&client.token_path, &renewed)
            .map_err(|err| format!("cannot write the token: {err:#}"))?;
        renewed
    } else {
        tokens
    };
    if !tokens.can_upload() {
        return Err(format!(
            "the Strava permission does not include {SCOPE} - connect again and allow the upload"
        ));
    }
    Ok(tokens.access_token)
}

/// Seconds since the epoch, as Strava counts them.
pub fn now_unix() -> i64 {
    time::OffsetDateTime::now_utc().unix_timestamp()
}

/// Exchange an authorization code for the token pair.
pub fn exchange_code(client: &Client, code: &str) -> Result<Tokens> {
    token_request(
        TOKEN_URL,
        &[
            ("client_id", client.client_id.as_str()),
            ("client_secret", client.client_secret.as_str()),
            ("code", code),
            ("grant_type", "authorization_code"),
        ],
    )
}

/// Trade the refresh token for a fresh pair.
pub fn refresh_tokens(client: &Client, refresh_token: &str) -> Result<Tokens> {
    token_request(
        TOKEN_URL,
        &[
            ("client_id", client.client_id.as_str()),
            ("client_secret", client.client_secret.as_str()),
            ("refresh_token", refresh_token),
            ("grant_type", "refresh_token"),
        ],
    )
}

/// The token request itself, with the URL as an argument so a test can point it at a mock.
fn token_request(url: &str, fields: &[(&str, &str)]) -> Result<Tokens> {
    let (status, body) = post_form(url, fields)?;
    if !(200..300).contains(&status) {
        bail!(
            "Strava answered {status} to the token request: {}",
            one_line(&body)
        );
    }
    #[derive(Deserialize)]
    struct Answer {
        #[serde(default)]
        access_token: Option<String>,
        #[serde(default)]
        refresh_token: Option<String>,
        #[serde(default)]
        expires_at: Option<i64>,
        #[serde(default)]
        scope: Option<String>,
    }
    let answer: Answer = serde_json::from_str(&body)
        .with_context(|| format!("the token answer is not JSON: {}", one_line(&body)))?;
    let (Some(access_token), Some(refresh_token), Some(expires_at)) =
        (answer.access_token, answer.refresh_token, answer.expires_at)
    else {
        // A refresh that comes back without a refresh token would silently end the connection: what is in
        // hand must keep being complete.
        bail!(
            "Strava's token answer is incomplete - every exchange has to bring an access token, a refresh \
             token and an expiry: {}",
            one_line(&body)
        );
    };
    Ok(Tokens {
        access_token,
        refresh_token,
        expires_at,
        scope: answer.scope.unwrap_or_default(),
    })
}

/// Hand the file over, and answer with the id Strava gave the upload.
pub fn upload_file(access_token: &str, bytes: &[u8], name: &str, external_id: &str) -> Result<u64> {
    upload_at(UPLOAD_URL, access_token, bytes, name, external_id)
}

/// The upload, with the URL as an argument so a test can point it at a mock.
pub fn upload_at(
    url: &str,
    access_token: &str,
    bytes: &[u8],
    name: &str,
    external_id: &str,
) -> Result<u64> {
    // A boundary that is valid and, on this app's side, fixed: it only has to not occur in a TCX.
    let boundary = "----rustbike-boundary-2f38a1c4";
    let body = multipart(
        boundary,
        &[
            ("data_type", DATA_TYPE),
            ("name", name),
            ("external_id", external_id),
            ("trainer", TRAINER),
            ("sport_type", SPORT_TYPE),
        ],
        ("file", "ride.tcx", bytes),
    );
    let agent = agent(UPLOAD_TIMEOUT);
    let mut response = agent
        .post(url)
        .header("Authorization", &format!("Bearer {access_token}"))
        .content_type(&format!("multipart/form-data; boundary={boundary}"))
        .send(&body)
        .map_err(|err| anyhow!("cannot reach Strava: {err}"))?;
    let status = response.status().as_u16();
    let text = response
        .body_mut()
        .read_to_string()
        .unwrap_or_else(|_| String::new());
    if !(200..300).contains(&status) {
        bail!(
            "Strava answered {status} to the upload: {}",
            one_line(&text)
        );
    }
    parse_upload_id(&text)
}

/// Ask until Strava has made an activity of the upload (or said it will not).
pub fn wait_for_status(
    client: &Client,
    access_token: &str,
    upload_id: u64,
    every: Duration,
    until: Duration,
) -> Result<Status> {
    wait_for_status_at(UPLOAD_URL, client, access_token, upload_id, every, until)
}

/// The polling loop, with the URL as an argument so a test can point it at a mock.
pub fn wait_for_status_at(
    url: &str,
    _client: &Client,
    access_token: &str,
    upload_id: u64,
    every: Duration,
    until: Duration,
) -> Result<Status> {
    let deadline = Instant::now() + until;
    loop {
        let last = status_at(url, access_token, upload_id)?;
        if last != Status::Processing {
            return Ok(last);
        }
        if Instant::now() >= deadline {
            return Ok(last);
        }
        std::thread::sleep(every);
    }
}

/// One look at an upload's status.
pub fn status_at(url: &str, access_token: &str, upload_id: u64) -> Result<Status> {
    status_request(url, access_token, upload_id)
}

fn status_request(url: &str, access_token: &str, upload_id: u64) -> Result<Status> {
    let agent = agent(HTTP_TIMEOUT);
    let target = format!("{url}/{upload_id}");
    let mut response = agent
        .get(&target)
        .header("Authorization", &format!("Bearer {access_token}"))
        .call()
        .map_err(|err| anyhow!("cannot ask Strava about the upload: {err}"))?;
    let status = response.status().as_u16();
    let text = response
        .body_mut()
        .read_to_string()
        .unwrap_or_else(|_| String::new());
    if !(200..300).contains(&status) {
        bail!(
            "Strava answered {status} to the status request: {}",
            one_line(&text)
        );
    }
    parse_status(&text)
}

fn post_form(url: &str, fields: &[(&str, &str)]) -> Result<(u16, String)> {
    let agent = agent(HTTP_TIMEOUT);
    let mut response = agent
        .post(url)
        .send_form(fields.iter().copied())
        .map_err(|err| anyhow!("cannot reach Strava: {err}"))?;
    let status = response.status().as_u16();
    let text = response
        .body_mut()
        .read_to_string()
        .unwrap_or_else(|_| String::new());
    Ok((status, text))
}

/// The HTTP agent: a timeout, and **no** turning of 4xx/5xx into an error — Strava's fault bodies say what
/// went wrong (an expired token, a duplicate, a refused scope) and are the one thing worth reading.
fn agent(timeout: Duration) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(timeout))
        .http_status_as_error(false)
        .build()
        .new_agent()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::BufRead;

    fn client() -> Client {
        Client {
            client_id: "123456".to_string(),
            client_secret: "not-a-secret-in-a-test".to_string(),
            token_path: std::env::temp_dir().join("rustbike-strava-token.json"),
            port: 8731,
        }
    }

    fn tokens() -> Tokens {
        Tokens {
            access_token: "access".to_string(),
            refresh_token: "refresh".to_string(),
            expires_at: 1_800_000_000,
            scope: SCOPE.to_string(),
        }
    }

    /// A server on a port of its own, answering a list of canned replies and keeping every request it was
    /// handed. No dependency: this is a `TcpListener`, a thread, and the replies written out by the test.
    struct Mock {
        url: String,
        seen: Receiver<String>,
    }

    impl Mock {
        fn start(replies: Vec<String>) -> Self {
            let listener = TcpListener::bind(("127.0.0.1", 0)).expect("bind");
            let port = listener.local_addr().expect("addr").port();
            let (seen_tx, seen) = mpsc::channel();
            std::thread::spawn(move || {
                for reply in replies {
                    let Ok((mut stream, _)) = listener.accept() else {
                        return;
                    };
                    let request = read_request(&mut stream);
                    let _ = seen_tx.send(request);
                    let _ = stream.write_all(reply.as_bytes());
                    let _ = stream.flush();
                }
            });
            Self {
                url: format!("http://127.0.0.1:{port}"),
                seen,
            }
        }

        /// What it was asked, in order.
        fn requests(&self) -> Vec<String> {
            self.seen.try_iter().collect()
        }
    }

    /// Read one whole request: the head, and as much body as its `Content-Length` promises.
    fn read_request(stream: &mut TcpStream) -> String {
        let mut reader = std::io::BufReader::new(stream.try_clone().expect("clone"));
        let mut head = String::new();
        loop {
            let mut line = String::new();
            if reader.read_line(&mut line).unwrap_or(0) == 0 {
                break;
            }
            let end = line == "\r\n" || line == "\n";
            head.push_str(&line);
            if end {
                break;
            }
        }
        let length: usize = head
            .lines()
            .find_map(|line| {
                let (name, value) = line.split_once(':')?;
                name.eq_ignore_ascii_case("content-length")
                    .then(|| value.trim().parse().ok())?
            })
            .unwrap_or(0);
        let mut body = vec![0u8; length];
        if length > 0 {
            let _ = reader.read_exact(&mut body);
        }
        head + &String::from_utf8_lossy(&body)
    }

    fn canned(status: &str, body: &str) -> String {
        format!(
            "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    }

    /// The redirect the browser lands on carries the code — and the way out when the rider says no is a
    /// different field of the same request, not a different request.
    #[test]
    fn the_callback_carries_the_code_or_the_refusal() {
        let allowed = "GET /callback?state=&code=abc123def&scope=activity%3Awrite HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n";
        assert_eq!(
            parse_callback(allowed),
            Callback::Code("abc123def".to_string())
        );
        let denied = "GET /callback?error=access_denied HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n";
        assert_eq!(
            parse_callback(denied),
            Callback::Denied("access_denied".to_string())
        );
        // The scope arrives percent-encoded, and a decoded one has to survive unchanged.
        assert_eq!(percent_decode("activity%3Awrite"), SCOPE);
        assert_eq!(percent_decode("plain"), "plain");
        assert_eq!(
            percent_decode("100%"),
            "100%",
            "a broken escape is not eaten"
        );
    }

    /// Anything else on that port is not the answer, and must not be mistaken for one: a favicon request
    /// has no query at all, and a query without a code or an error is somebody else's GET.
    #[test]
    fn a_request_that_is_not_the_answer_is_not_a_code() {
        assert_eq!(
            parse_callback("GET /favicon.ico HTTP/1.1\r\n\r\n"),
            Callback::Other
        );
        assert_eq!(
            parse_callback("GET /callback HTTP/1.1\r\n\r\n"),
            Callback::Other
        );
        assert_eq!(
            parse_callback("GET /callback?state=xyz HTTP/1.1\r\n\r\n"),
            Callback::Other
        );
        assert_eq!(parse_callback(""), Callback::Other);
        // And an empty code is not a code.
        assert_eq!(
            parse_callback("GET /callback?code= HTTP/1.1\r\n\r\n"),
            Callback::Other
        );
    }

    /// The listener really is listening before the browser is opened, so the redirect cannot arrive at a
    /// closed port — and a stray request before the real answer costs nothing.
    #[test]
    fn the_listener_takes_a_stray_request_and_then_the_answer() {
        let listener = Listener::bind(0, Duration::from_secs(5)).expect("bind");
        let port = listener.listener.local_addr().unwrap().port();
        let stray = std::net::TcpStream::connect(("127.0.0.1", port)).expect("connect");
        drop(stray);
        let mut client = std::net::TcpStream::connect(("127.0.0.1", port)).expect("connect");
        client
            .write_all(b"GET /callback?code=the-code HTTP/1.1\r\n\r\n")
            .expect("write");
        assert_eq!(
            listener.wait().expect("the answer"),
            Callback::Code("the-code".to_string())
        );
    }

    /// The authorization URL asks for the write scope and **only** that: a read scope here would be a
    /// permission the app would have to read something with, and it never reads.
    #[test]
    fn the_authorize_url_asks_for_the_upload_scope_alone() {
        let url = authorize_url("123456", 8731);
        assert!(url.starts_with(AUTHORIZE_URL), "{url}");
        assert!(url.contains("scope=activity%3Awrite"), "{url}");
        assert!(!url.contains("activity%3Aread"), "{url}");
        assert!(!url.contains("read_all"), "{url}");
        assert!(!url.contains("profile"), "{url}");
        assert!(url.contains("response_type=code"), "{url}");
        assert!(
            url.contains("redirect_uri=http%3A%2F%2F127.0.0.1%3A8731%2Fcallback"),
            "the redirect has to be the registered domain: {url}"
        );
        assert_ne!(
            authorize_url("123456", 8731),
            authorize_url("123456", 8732),
            "the port is part of the redirect uri"
        );
    }

    /// The page a ride's picture is hung on is the activity's own edit page, addressed by the id Strava
    /// answered the upload with — the address the rider would otherwise have to find by hand.
    #[test]
    fn an_activity_is_addressed_by_the_id_strava_gave_it() {
        assert_eq!(
            activity_url(20899851076),
            "https://www.strava.com/activities/20899851076/edit"
        );
        assert_eq!(
            activity_url(1),
            "https://www.strava.com/activities/1/edit",
            "and a one-digit id is addressed the same way"
        );
    }

    /// The body Strava is handed, byte for byte — fields first, the file last, CRLF line ends and the
    /// closing boundary with its two dashes.
    #[test]
    fn the_multipart_body_is_exactly_these_bytes() {
        let body = multipart(
            "BOUND",
            &[
                ("data_type", "tcx"),
                ("trainer", TRAINER),
                ("sport_type", SPORT_TYPE),
            ],
            ("file", "ride.tcx", b"<TCX/>"),
        );
        let expected: Vec<u8> = [
            "--BOUND\r\nContent-Disposition: form-data; name=\"data_type\"\r\n\r\ntcx\r\n",
            "--BOUND\r\nContent-Disposition: form-data; name=\"trainer\"\r\n\r\ntrue\r\n",
            "--BOUND\r\nContent-Disposition: form-data; name=\"sport_type\"\r\n\r\nVirtualRide\r\n",
            "--BOUND\r\nContent-Disposition: form-data; name=\"file\"; filename=\"ride.tcx\"\r\nContent-Type: application/octet-stream\r\n\r\n",
            "<TCX/>",
            "\r\n--BOUND--\r\n",
        ]
        .concat()
        .into_bytes();
        assert_eq!(body, expected);
        assert_eq!(
            String::from_utf8_lossy(&body).matches("--BOUND").count(),
            5,
            "three fields and the file, and the closing boundary after them"
        );
        assert!(
            body.ends_with(b"\r\n--BOUND--\r\n"),
            "a multipart body ends with the closing boundary"
        );
    }

    /// The status is read off the **fields**: an activity id means ready, an error means a failure, and
    /// nothing but a sentence means it is still going.
    #[test]
    fn the_status_follows_the_fields_and_not_the_sentence() {
        assert_eq!(
            parse_status(r#"{"id":1,"activity_id":null,"error":null,"status":"Your activity is still being processed."}"#).unwrap(),
            Status::Processing
        );
        assert_eq!(
            parse_status(
                r#"{"id":1,"activity_id":91827364,"error":null,"status":"Your activity is ready."}"#
            )
            .unwrap(),
            Status::Ready(91827364)
        );
        // A duplicate: the sentence names the activity that was already there.
        assert_eq!(
            parse_status(r#"{"id":1,"activity_id":null,"error":"duplicate of 42","status":"Your activity is ready."}"#).unwrap(),
            Status::Duplicate(Some(42))
        );
        // And where the id is in the field rather than in the sentence, that one is taken.
        assert_eq!(
            parse_status(r#"{"activity_id":42,"error":"duplicate"}"#).unwrap(),
            Status::Duplicate(Some(42))
        );
        assert_eq!(
            parse_status(r#"{"activity_id":null,"error":"duplicate"}"#).unwrap(),
            Status::Duplicate(None)
        );
        assert_eq!(
            parse_status(r#"{"activity_id":null,"error":"There was an error processing your activity.","status":null}"#).unwrap(),
            Status::Failed("There was an error processing your activity.".to_string())
        );
        // An error sentence with no error field still ends the wait, and an unknown answer does not.
        assert_eq!(
            parse_status(r#"{"activity_id":null,"error":null,"status":"There was an error processing your activity."}"#).unwrap(),
            Status::Failed("There was an error processing your activity.".to_string())
        );
        assert_eq!(
            parse_status("{}").unwrap(),
            Status::Processing,
            "an answer with nothing in it is not a result"
        );
        assert!(parse_status("not json").is_err());
    }

    /// The id of the upload itself, and a refusal said in words.
    #[test]
    fn the_upload_answer_carries_its_id_or_the_reason() {
        assert_eq!(parse_upload_id(r#"{"id":987654}"#).unwrap(), 987654);
        assert_eq!(parse_upload_id(r#"{"id_str":"987654"}"#).unwrap(), 987654);
        let refused = parse_upload_id(r#"{"error":"invalid token"}"#).unwrap_err();
        assert!(
            format!("{refused:#}").contains("invalid token"),
            "{refused:#}"
        );
    }

    /// A token is renewed before it runs out — Strava's own hour, not at the last second.
    #[test]
    fn a_token_is_renewed_while_there_is_still_an_hour_left() {
        let mut token = tokens();
        token.expires_at = 1_000_000;
        assert!(!token.needs_refresh(1_000_000 - 3601));
        assert!(token.needs_refresh(1_000_000 - 3600));
        assert!(token.needs_refresh(1_000_000));
        assert!(token.needs_refresh(1_000_000 + 10));
    }

    /// A token that was granted without the write scope is the one thing that would fail later and
    /// confusingly: it is caught before anything is uploaded.
    #[test]
    fn a_token_without_the_write_scope_is_not_usable_for_an_upload() {
        let mut token = tokens();
        assert!(token.can_upload());
        token.scope = "read".to_string();
        assert!(!token.can_upload());
        token.scope = "activity:read".to_string();
        assert!(!token.can_upload());
        token.scope = "activity:read activity:write".to_string();
        assert!(
            token.can_upload(),
            "a mixed answer that includes it is fine"
        );
        token.scope = String::new();
        assert!(
            token.can_upload(),
            "a token file that does not say is not refused"
        );
    }

    /// The token file is the rider's alone, and what comes back out of it is what went in.
    #[test]
    fn the_token_file_belongs_to_its_owner() {
        let dir = std::env::temp_dir().join("rustbike-strava-token-test");
        let _ = std::fs::remove_dir_all(&dir);
        let path = token_path(&dir);
        assert!(load_tokens(&path).is_none(), "nothing there yet");

        let mut written = tokens();
        written.refresh_token = "rotated-once".to_string();
        save_tokens(&path, &written).expect("write");
        assert_eq!(load_tokens(&path).expect("read it back"), written);

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).expect("stat").permissions().mode();
            assert_eq!(mode & 0o777, 0o600, "the token is for its owner alone");
        }

        // A damaged file is "no token", not a fault: the way on is the browser, not an error message.
        std::fs::write(&path, "{ truncated").expect("damage it");
        assert!(load_tokens(&path).is_none());
    }

    /// The three states of the connection, read from what is really on disk — every line names the
    /// **state**, none carries a token, and none of them counts anything down.
    #[test]
    fn the_connection_line_never_carries_the_token() {
        let dir = std::env::temp_dir().join("rustbike-strava-connection");
        let _ = std::fs::remove_dir_all(&dir);
        let mut client = client();
        client.token_path = token_path(&dir);

        // Not registered.
        let mut unregistered = client.clone();
        unregistered.client_id = String::new();
        assert_eq!(connection(&unregistered), Connection::Unconfigured);
        let line = connection(&unregistered).describe();
        assert!(line.contains("[strava]"), "{line}");

        // Registered, nothing authorized.
        assert_eq!(connection(&client), Connection::Never);
        let line = connection(&client).describe();
        assert!(line.contains("first upload opens the browser"), "{line}");

        // A token: uploading works, and that is all the line says. Whether it is old or fresh makes **no**
        // difference to the line — only [`Tokens::needs_refresh`] cares about the hour, and that is the
        // upload's business.
        for expires_at in [1_800_000_000 + 21_600, 1_800_000_000 - 60] {
            let mut written = tokens();
            written.expires_at = expires_at;
            save_tokens(&client.token_path, &written).expect("write the token");
            assert_eq!(connection(&client), Connection::Connected);
            let line = connection(&client).describe();
            assert_eq!(line, "connected", "the state, not a number: {line}");
            for secret in [&written.access_token, &written.refresh_token] {
                assert!(
                    !line.contains(secret.as_str()),
                    "a credential reached the line: {line}"
                );
            }
        }
    }

    /// The exchange and the renewal against a mock server: the right grant type, the right fields, and the
    /// rotation of the refresh token read out of the answer.
    #[test]
    fn the_token_request_says_which_grant_it_is_and_keeps_the_new_refresh_token() {
        let mock = Mock::start(vec![canned(
            "200 OK",
            r#"{"token_type":"Bearer","expires_at":1800000000,"expires_in":21600,"refresh_token":"fresh","access_token":"bearer-1","scope":"activity:write"}"#,
        )]);
        let answer = token_request(
            &mock.url,
            &[
                ("client_id", "123456"),
                ("client_secret", "not-a-secret-in-a-test"),
                ("refresh_token", "stale"),
                ("grant_type", "refresh_token"),
            ],
        )
        .expect("the mock answers");
        assert_eq!(answer.access_token, "bearer-1");
        assert_eq!(answer.refresh_token, "fresh", "the new one is the one kept");
        assert_eq!(answer.expires_at, 1_800_000_000);
        assert_eq!(answer.scope, SCOPE);

        let requests = mock.requests();
        let request = &requests[0];
        assert!(request.starts_with("POST /"), "{request}");
        assert!(request.contains("grant_type=refresh_token"), "{request}");
        assert!(request.contains("refresh_token=stale"), "{request}");
        assert!(request.contains("client_id=123456"), "{request}");
        assert!(
            request
                .to_ascii_lowercase()
                .contains("content-type: application/x-www-form-urlencoded"),
            "{request}"
        );
    }

    /// An answer without a refresh token is refused rather than stored: the connection would end silently
    /// at the next renewal.
    #[test]
    fn a_token_answer_that_would_end_the_connection_is_refused() {
        let mock = Mock::start(vec![canned(
            "200 OK",
            r#"{"access_token":"a","expires_at":1}"#,
        )]);
        let error = token_request(&mock.url, &[("grant_type", "refresh_token")]).unwrap_err();
        let said = format!("{error:#}");
        assert!(said.contains("incomplete"), "{said}");
        assert!(said.contains("refresh"), "and it says which part: {said}");
    }

    /// A refused grant is reported with Strava's own words, and a 401 is not mistaken for a success.
    #[test]
    fn a_refused_token_request_keeps_the_reason() {
        let mock = Mock::start(vec![canned(
            "400 Bad Request",
            r#"{"message":"Bad Request","errors":[]}"#,
        )]);
        let error = token_request(&mock.url, &[("grant_type", "authorization_code")]).unwrap_err();
        let said = format!("{error:#}");
        assert!(said.contains("400"), "{said}");
        assert!(said.contains("Bad Request"), "{said}");
    }

    /// The whole way through against a mock: the upload is handed over as multipart with a bearer token,
    /// and the wait ends when Strava names the activity — the first "still processing" is not a result.
    #[test]
    fn an_upload_walks_from_queued_to_an_activity() {
        let mock = Mock::start(vec![
            canned(
                "201 Created",
                r#"{"id":7,"activity_id":null,"error":null,"status":"Your activity is ready."}"#,
            ),
            canned(
                "200 OK",
                r#"{"id":7,"activity_id":null,"error":null,"status":"Your activity is still being processed."}"#,
            ),
            canned(
                "200 OK",
                r#"{"id":7,"activity_id":555,"error":null,"status":"Your activity is ready."}"#,
            ),
        ]);
        let id = upload_at(
            &format!("{}/uploads", mock.url),
            "bearer-1",
            b"<TCX>a ride</TCX>",
            "Vils_Testfahrt",
            "rustbike-1792851050",
        )
        .expect("the mock accepts it");
        assert_eq!(id, 7);

        let status = wait_for_status_at(
            &format!("{}/uploads", mock.url),
            &client(),
            "bearer-1",
            7,
            Duration::from_millis(1),
            Duration::from_secs(5),
        )
        .expect("the mock answers");
        assert_eq!(status, Status::Ready(555));

        let requests = mock.requests();
        assert_eq!(requests.len(), 3, "one upload and two polls: {requests:?}");
        assert!(requests[0].starts_with("POST /uploads"), "{}", requests[0]);
        assert!(
            requests[0]
                .to_ascii_lowercase()
                .contains("authorization: bearer bearer-1"),
            "{}",
            requests[0]
        );
        assert!(
            requests[0]
                .to_ascii_lowercase()
                .contains("content-type: multipart/form-data; boundary="),
            "{}",
            requests[0]
        );
        assert!(
            requests[0].contains("name=\"data_type\"\r\n\r\ntcx"),
            "{}",
            requests[0]
        );
        assert!(
            requests[0].contains("name=\"trainer\"\r\n\r\ntrue"),
            "{}",
            requests[0]
        );
        assert!(
            requests[0].contains("name=\"sport_type\"\r\n\r\nVirtualRide"),
            "the activity type is asked for, because a trainer session is a VirtualRide: {}",
            requests[0]
        );
        assert!(
            requests[0].contains("name=\"file\"; filename=\"ride.tcx\""),
            "{}",
            requests[0]
        );
        assert!(requests[0].contains("<TCX>a ride</TCX>"), "{}", requests[0]);
        assert!(requests[1].starts_with("GET /uploads/7"), "{}", requests[1]);
        assert!(requests[2].starts_with("GET /uploads/7"), "{}", requests[2]);
    }

    /// A duplicate is a result, not a failure: the ride is on Strava, and the app says so.
    #[test]
    fn a_duplicate_ends_the_wait_as_a_result() {
        let mock = Mock::start(vec![
            canned("201 Created", r#"{"id":9}"#),
            canned(
                "200 OK",
                r#"{"id":9,"activity_id":null,"error":"duplicate of 4242","status":"Your activity is ready."}"#,
            ),
        ]);
        let id = upload_at(&format!("{}/uploads", mock.url), "t", b"x", "n", "e").unwrap();
        let status = wait_for_status_at(
            &format!("{}/uploads", mock.url),
            &client(),
            "t",
            id,
            Duration::from_millis(1),
            Duration::from_secs(5),
        )
        .unwrap();
        assert_eq!(status, Status::Duplicate(Some(4242)));
    }

    /// A status request that is refused says so instead of waiting out the deadline.
    #[test]
    fn a_refused_status_request_is_a_failure_and_not_a_wait() {
        let mock = Mock::start(vec![canned(
            "401 Unauthorized",
            r#"{"message":"Authorization Error"}"#,
        )]);
        let error = wait_for_status_at(
            &format!("{}/uploads", mock.url),
            &client(),
            "stale",
            7,
            Duration::from_millis(1),
            Duration::from_secs(5),
        )
        .unwrap_err();
        let said = format!("{error:#}");
        assert!(said.contains("401"), "{said}");
        assert!(said.contains("Authorization Error"), "{said}");
    }

    /// Without a token the upload does not even start, and the answer says which one to press: this is what
    /// the box in the app is built on.
    #[test]
    fn an_upload_without_a_token_asks_for_the_browser_and_nothing_else() {
        let mut said = Vec::new();
        run(
            Job::Upload {
                client: client(),
                sidecar: PathBuf::from("/nonexistent/ride-1.meta.json"),
                tcx: PathBuf::from("/nonexistent/ride-1.tcx"),
                name: "Vils_Testfahrt".to_string(),
                external_id: "rustbike-1".to_string(),
            },
            &mut |word| said.push(word),
        );
        assert_eq!(
            said,
            vec![Word::Failed {
                reason: "rustbike is not connected to Strava yet".to_string(),
                needs_authorize: true,
            }]
        );
    }

    /// A config without the two values the rider has to enter is refused in words that say where, rather
    /// than by opening a browser at a URL Strava will reject.
    #[test]
    fn a_client_without_its_id_and_secret_is_refused_before_the_browser() {
        let mut said = Vec::new();
        let mut unconfigured = client();
        unconfigured.client_id = String::new();
        run(
            Job::Authorize {
                client: unconfigured.clone(),
            },
            &mut |word| said.push(word),
        );
        assert!(!unconfigured.configured());
        match &said[..] {
            [Word::Failed { reason, .. }] => assert!(reason.contains("[strava]"), "{reason}"),
            other => panic!("expected one refusal, got {other:?}"),
        }
    }

    /// The port is what the listener binds and what the redirect names, and two jobs never share it: a
    /// second listener on a taken port is refused with the port in the message, not with a panic.
    #[test]
    fn a_taken_port_is_refused_in_words_that_name_it() {
        let taken = Listener::bind(0, Duration::from_secs(1)).expect("bind");
        let port = taken.listener.local_addr().unwrap().port();
        let error = Listener::bind(port, Duration::from_secs(1)).expect_err("the port is taken");
        assert!(
            format!("{error:#}").contains(&port.to_string()),
            "{error:#}"
        );
    }

    /// The worker answers its job and stays alive for the next one.
    #[test]
    fn the_worker_takes_one_job_and_answers_it() {
        let uploader = Uploader::start();
        let mut unconfigured = client();
        unconfigured.client_id = String::new();
        assert!(uploader.ask(Job::Authorize {
            client: unconfigured,
        }));
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut words = Vec::new();
        let mut uploader = uploader;
        while words.is_empty() && Instant::now() < deadline {
            words.extend(uploader.poll());
            std::thread::sleep(Duration::from_millis(10));
        }
        match &words[..] {
            [
                Word::Failed {
                    needs_authorize, ..
                },
            ] => assert!(!needs_authorize),
            other => panic!("expected the refusal, got {other:?}"),
        }
    }
}
