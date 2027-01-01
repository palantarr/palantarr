//! The launcher: runs plugins' outside programs on the server's machine. It
//! exists only where that machine is the user's own: the desktop app's
//! embedded server makes one (`start::Given::launcher`); `palantarr-server`,
//! the image every container runs, never does. What may run, and with
//! what, is `crate::programs`'.
//!
//! A program runs with no shell, its arguments as given, a bare
//! environment ([`PASSED_ENV`]) and nothing on its input. Its own egress
//! proxy, held to public addresses, is its standard proxy environment
//! ([`PROXY_ENV`], with nothing exempt) and lives as long as it runs.
//! Every launch is
//! logged, its plugin, program, path and arguments, and so is its end.
//! What it writes is kept a line at a time, the last [`MAX_LINES`] of at
//! most [`MAX_LINE_BYTES`] each, for its plugin alone to read; a launch is
//! forgotten [`KEEP_ENDED`] after it ends.
//!
//! On Android a launcher starts apps rather than files ([`Apps`], the
//! device's own calls): a launch there is an intent, handed to its app, so
//! it has ended as it's answered, with no output; it's logged the same.

use std::{
    collections::{HashMap, VecDeque},
    process::Stdio,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use axum::http::StatusCode;
use palantarr_sdk::{
    Intent, Launch, LaunchRequest, LaunchState, OutputLine, outbound::Egress, sync::Locked as _, under_way::UnderWay,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncRead, BufReader},
    sync::Notify,
};

/// The most lines of a launch's output kept: the last ones.
pub const MAX_LINES: usize = 1000;
/// The most of one line kept: the rest is cut.
pub const MAX_LINE_BYTES: usize = 8 * 1024;
/// The most launches one plugin has running at once.
pub const MAX_RUNNING: usize = 16;
/// How long an ended launch is kept to be read.
pub const KEEP_ENDED: Duration = Duration::from_secs(10 * 60);
/// How long a stop waits for the program to end.
const STOP_WAIT: Duration = Duration::from_secs(5);
/// How long the output is still read once the program has ended (a child
/// of its own may hold it open).
const DRAIN: Duration = Duration::from_secs(2);
/// The environment a program gets, where the server has it: what finding
/// the system, a home and a temporary folder takes, and the language.
pub const PASSED_ENV: [&str; 13] = [
    "PATH",
    "SYSTEMROOT",
    "WINDIR",
    "TEMP",
    "TMP",
    "TMPDIR",
    "HOME",
    "USERPROFILE",
    "LOCALAPPDATA",
    "APPDATA",
    "LANG",
    "LC_ALL",
    "TZ",
];
/// The proxy environment a program gets, each its launch's egress proxy.
pub const PROXY_ENV: [&str; 6] = ["HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY", "http_proxy", "https_proxy", "all_proxy"];
/// The proxy exemptions a program gets, each empty: none.
const NO_PROXY_ENV: [&str; 2] = ["NO_PROXY", "no_proxy"];

/// Where a launcher starts apps, not files (Android): the device's own
/// calls, each blocking until the device answers.
pub trait Apps: Send + Sync + 'static {
    /// The SHA-256s (lower-case hex) of `package`'s signing certificates as
    /// installed, in order, `,`-joined; why not, if it isn't installed or
    /// can't be read.
    fn signer(&self, package: &str) -> Result<String, String>;
    /// Starts `intent`; why not, if it couldn't.
    fn start(&self, intent: &Intent) -> Result<(), String>;
}

/// The launches, by id, and where programs the server fetches are kept.
#[derive(Clone, Default)]
pub struct Launcher {
    runs: Arc<Mutex<HashMap<String, Arc<Run>>>>,
    /// Where programs fetched for an admin approving them are kept (see
    /// `crate::program_downloads`); none, none is fetched.
    programs: Option<std::path::PathBuf>,
    /// Where it starts apps instead of running files.
    apps: Option<Arc<dyn Apps>>,
}

/// One launch.
struct Run {
    plugin: String,
    state: Mutex<RunState>,
    /// Told to stop it.
    stop: Notify,
    /// Told when it's ended.
    ended: Notify,
}

struct RunState {
    launch: Launch,
    lines: VecDeque<OutputLine>,
    /// How many lines it's written.
    written: u64,
    ended_at: Option<Instant>,
}

impl RunState {
    fn push(&mut self, stderr: bool, text: String) {
        self.written += 1;
        self.lines.push_back(OutputLine { n: self.written, stderr, text });
        if self.lines.len() > MAX_LINES {
            self.lines.pop_front();
        }
    }

    /// As its plugin reads it: the lines after `after`.
    fn view(&self, after: u64) -> Launch {
        Launch {
            lines: self.lines.iter().filter(|l| l.n > after).cloned().collect(),
            dropped: self.written - self.lines.len() as u64,
            ..self.launch.clone()
        }
    }
}

impl Launcher {
    /// A launcher starting `apps` by intent, running no file (Android).
    pub fn starting_apps(apps: Arc<dyn Apps>) -> Self {
        Launcher { apps: Some(apps), ..Launcher::default() }
    }

    /// Whether it starts apps rather than running files.
    pub fn starts_apps(&self) -> bool {
        self.apps.is_some()
    }

    /// The SHA-256s of `package`'s signing certificates (see
    /// [`Apps::signer`]), asked off the async workers.
    pub async fn signer(&self, package: &str) -> Result<String, String> {
        let apps = self.apps.clone().ok_or("this launcher starts no apps")?;
        let package = package.to_owned();
        tokio::task::spawn_blocking(move || apps.signer(&package))
            .await
            .unwrap_or_else(|e| Err(format!("wasn't asked: {e}")))
    }

    /// Starts `intent`, `req`'s, for `plugin`: its launch, ended as it's
    /// handed to its app, or why not with its status.
    pub async fn start_app(
        &self,
        plugin: &str,
        req: &LaunchRequest,
        intent: Intent,
    ) -> Result<Launch, (StatusCode, String)> {
        let apps = self.apps.clone().ok_or((StatusCode::NOT_IMPLEMENTED, "this launcher starts no apps".into()))?;
        let package = intent.package.clone();
        let asked = intent.clone();
        let started = tokio::task::spawn_blocking(move || apps.start(&asked))
            .await
            .unwrap_or_else(|e| Err(format!("wasn't asked: {e}")));
        if let Err(e) = started {
            tracing::warn!(%plugin, program = %req.program, %package, error = %e, "app not started");
            return Err((StatusCode::BAD_GATEWAY, format!("{} ({package}) didn't start: {e}", req.program)));
        }
        let id = crate::grants::token();
        tracing::info!(%plugin, program = %req.program, template = %req.template, %package, action = %intent.action,
            activity = ?intent.activity, data = ?intent.data, mime = ?intent.mime, extras = ?intent.extras,
            launch = %id, "app started");
        let launch = Launch {
            id: id.clone(),
            program: req.program.clone(),
            template: req.template.clone(),
            state: LaunchState::Exited,
            ..Default::default()
        };
        let state =
            RunState { launch: launch.clone(), lines: VecDeque::new(), written: 0, ended_at: Some(Instant::now()) };
        let run =
            Run { plugin: plugin.to_owned(), state: Mutex::new(state), stop: Notify::new(), ended: Notify::new() };
        self.forget_ended();
        self.runs.locked().insert(id, Arc::new(run));
        Ok(launch)
    }

    /// Keeps programs it fetches in `dir` (the server's data folder's),
    /// by plugin and program.
    pub fn keeping_programs_in(self, dir: impl Into<std::path::PathBuf>) -> Self {
        Launcher { programs: Some(dir.into()), ..self }
    }

    /// Where it keeps programs it fetches, if anywhere.
    pub fn programs_dir(&self) -> Option<&std::path::Path> {
        self.programs.as_deref()
    }

    /// Runs `req`'s program, found at `path`, with `args`, for `plugin`,
    /// its requests through `egress` until it ends: its launch, or why not
    /// with its status.
    pub fn start(
        &self,
        plugin: &str,
        req: &LaunchRequest,
        path: &str,
        args: &[String],
        egress: Egress,
    ) -> Result<Launch, (StatusCode, String)> {
        let running = self.forget_ended().into_iter().filter(|r| r.plugin == plugin).count();
        if running >= MAX_RUNNING {
            return Err((
                StatusCode::TOO_MANY_REQUESTS,
                format!("{plugin} has {MAX_RUNNING} programs running already"),
            ));
        }
        let mut child = command(path, args, egress.url()).spawn().map_err(|e| {
            tracing::warn!(%plugin, program = %req.program, %path, error = %e, "program not launched");
            (StatusCode::BAD_GATEWAY, format!("{} at {path} didn't start: {e}", req.program))
        })?;
        let id = crate::grants::token();
        tracing::info!(%plugin, program = %req.program, template = %req.template, %path, argv = ?args, launch = %id, "program launched");
        let launch = Launch {
            id: id.clone(),
            program: req.program.clone(),
            template: req.template.clone(),
            ..Default::default()
        };
        let run = Arc::new(Run {
            plugin: plugin.to_owned(),
            state: Mutex::new(RunState { launch: launch.clone(), lines: VecDeque::new(), written: 0, ended_at: None }),
            stop: Notify::new(),
            ended: Notify::new(),
        });
        let out = child.stdout.take().map(|o| tokio::spawn(read_lines(o, false, run.clone())));
        let err = child.stderr.take().map(|e| tokio::spawn(read_lines(e, true, run.clone())));
        tokio::spawn(wait(child, run.clone(), [out, err], egress));
        self.runs.locked().insert(id, run);
        Ok(launch)
    }

    /// Launch `id` of `plugin`'s, with its lines after `after`; none if
    /// there's no such launch of its.
    pub fn status(&self, plugin: &str, id: &str, after: u64) -> Option<Launch> {
        self.forget_ended();
        let run = self.runs.locked().get(id).filter(|r| r.plugin == plugin).cloned()?;
        let view = run.state.locked().view(after);
        Some(view)
    }

    /// Stops launch `id` of `plugin`'s, waiting a while for it to end: how
    /// it is then; none if there's no such launch of its.
    pub async fn stop(&self, plugin: &str, id: &str) -> Option<Launch> {
        let run = self.runs.locked().get(id).filter(|r| r.plugin == plugin).cloned()?;
        let ended = run.ended.notified();
        if run.state.locked().launch.running() {
            tracing::info!(%plugin, launch = %id, "program stopped");
            run.stop.notify_one();
            // told: how it is then says it still runs.
            let _ = tokio::time::timeout(STOP_WAIT, ended).await;
        }
        let view = run.state.locked().view(u64::MAX);
        Some(view)
    }

    /// Forgets launches ended [`KEEP_ENDED`] ago: those still running.
    fn forget_ended(&self) -> Vec<Arc<Run>> {
        let mut runs = self.runs.locked();
        runs.retain(|_, r| r.state.locked().ended_at.is_none_or(|at| at.elapsed() < KEEP_ENDED));
        runs.values().filter(|r| r.state.locked().ended_at.is_none()).cloned().collect()
    }
}

/// `path` with `args`, as a launch runs it, through `proxy`.
fn command(path: &str, args: &[String], proxy: &str) -> tokio::process::Command {
    let mut cmd = tokio::process::Command::new(path);
    cmd.args(args)
        .env_clear()
        .envs(PASSED_ENV.iter().filter_map(|k| Some((k, std::env::var_os(k)?))))
        .envs(PROXY_ENV.map(|k| (k, proxy)))
        .envs(NO_PROXY_ENV.map(|k| (k, "")))
        .current_dir(std::env::temp_dir())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    // No console window of its own.
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000);
    cmd
}

/// Waits for `child` to end, or kills it when told to stop; then reads
/// the rest of its output (`readers`), stops its `egress` and says how it
/// ended.
async fn wait(
    mut child: tokio::process::Child,
    run: Arc<Run>,
    readers: [Option<tokio::task::JoinHandle<()>>; 2],
    egress: Egress,
) {
    let under_way = UnderWay::new(|why| ended(&run, LaunchState::Failed, None, Some(why)));
    let (state, exit_code, error) = tokio::select! {
        waited = child.wait() => match waited {
            Ok(status) => (LaunchState::Exited, status.code(), None),
            Err(e) => (LaunchState::Failed, None, Some(format!("couldn't wait on it: {e}"))),
        },
        () = run.stop.notified() => match child.kill().await {
            Ok(()) => (LaunchState::Stopped, None, None),
            Err(e) => (LaunchState::Failed, None, Some(format!("couldn't stop it: {e}"))),
        },
    };
    for reader in readers.into_iter().flatten() {
        if tokio::time::timeout(DRAIN, reader).await.is_err() {
            let id = run.state.locked().launch.id.clone();
            tracing::warn!(plugin = %run.plugin, launch = %id, "the last of a program's output may be missing: another it started still writes to it");
        }
    }
    drop(egress);
    ended(&run, state, exit_code, error);
    under_way.over();
}

/// Says that `run` ended, and how.
fn ended(run: &Run, state: LaunchState, exit_code: Option<i32>, error: Option<String>) {
    let mut s = run.state.locked();
    let l = &mut s.launch;
    (l.state, l.exit_code, l.error) = (state, exit_code, error);
    match &l.error {
        Some(error) => {
            tracing::warn!(plugin = %run.plugin, program = %l.program, launch = %l.id, %error, "program failed")
        }
        None => {
            tracing::info!(plugin = %run.plugin, program = %l.program, launch = %l.id, state = ?l.state, exit_code = ?l.exit_code, "program ended")
        }
    }
    s.ended_at = Some(Instant::now());
    drop(s);
    run.ended.notify_waiters();
}

/// Keeps what `from` writes in `run`, a line at a time.
async fn read_lines(from: impl AsyncRead + Unpin, stderr: bool, run: Arc<Run>) {
    let mut from = BufReader::new(from);
    let mut line = Vec::new();
    loop {
        let (used, ended_line) = match from.fill_buf().await {
            Ok([]) => break,
            Ok(buf) => match buf.iter().position(|b| *b == b'\n') {
                Some(i) => (kept(&mut line, &buf[..i]) + 1, true),
                None => (kept(&mut line, buf), false),
            },
            Err(e) => {
                tracing::warn!(plugin = %run.plugin, error = %e, "a program's output can't be read");
                break;
            }
        };
        from.consume(used);
        if ended_line {
            run.state.locked().push(stderr, text(&line));
            line.clear();
        }
    }
    if !line.is_empty() {
        run.state.locked().push(stderr, text(&line));
    }
}

/// Adds what of `bytes` fits in a line to `line`: how many it read.
fn kept(line: &mut Vec<u8>, bytes: &[u8]) -> usize {
    let room = MAX_LINE_BYTES.saturating_sub(line.len());
    line.extend_from_slice(&bytes[..bytes.len().min(room)]);
    bytes.len()
}

/// A line as text, without a `\r` ending it.
fn text(line: &[u8]) -> String {
    String::from_utf8_lossy(line.strip_suffix(b"\r").unwrap_or(line)).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run() -> Arc<Run> {
        Arc::new(Run {
            plugin: "p".into(),
            state: Mutex::new(RunState {
                launch: Launch::default(),
                lines: VecDeque::new(),
                written: 0,
                ended_at: None,
            }),
            stop: Notify::new(),
            ended: Notify::new(),
        })
    }

    #[tokio::test]
    async fn output_is_kept_a_line_at_a_time_the_last_lines_and_each_cut_short() {
        let run = run();
        let long = "x".repeat(MAX_LINE_BYTES + 10);
        let mut written = format!("one\r\ntwo\n{long}\n").into_bytes();
        written.extend(b"\xffbad\n");
        for n in 0..MAX_LINES {
            written.extend(format!("line {n}\n").as_bytes());
        }
        written.extend(b"unended");
        read_lines(&written[..], true, run.clone()).await;
        let (all, last) = {
            let state = run.state.locked();
            (state.view(0), state.view(state.written - 1))
        };
        assert_eq!(all.lines.len(), MAX_LINES);
        assert_eq!(all.dropped, 5, "one, two, the long one, the bad one and line 0 are gone");
        assert_eq!(all.lines[0].text, "line 1");
        assert_eq!(all.lines.last().unwrap().text, "unended");
        assert!(all.lines.iter().all(|l| l.stderr));
        assert_eq!(last.lines.len(), 1);

        let short = self::run();
        read_lines(&format!("one\r\n{long}\n\u{fffd}").into_bytes()[..], false, short.clone()).await;
        let lines = short.state.locked().view(0).lines;
        assert_eq!(lines.iter().map(|l| l.text.len()).collect::<Vec<_>>(), [3, MAX_LINE_BYTES, 3]);
    }
}
