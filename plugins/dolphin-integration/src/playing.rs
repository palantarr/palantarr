//! A game being played: Dolphin in its own program (`player/`), the stream
//! it's shown on, and what the user saves in it.

use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use palantarr_sdk::{
    CheckOutcome, FromPlayer, FromPlugin, ItemRef,
    runtime::{self, Acting, FileReader, Host, PluginError, SessionPlayer},
    sync::Locked as _,
};
use palantarr_session_program::{
    Command, End, Stage, converse,
    kept::Session,
    library,
    process::{self, Folder},
};
use tokio::{
    io::AsyncWriteExt as _,
    process::Child,
    sync::{mpsc, oneshot},
};

use crate::{
    config,
    game::{self, Console},
    keeping::Keeping,
    package::{self, Package},
    pads::Pads,
    saves,
};

/// Where the image has the program that runs Dolphin.
const PLAYER: &str = "/usr/local/lib/dolphin-player/dolphin-player";

/// The largest game read through the server, into the session's own folder:
/// one larger has to be on a volume here.
const SERVED_MAX: u64 = 128 << 20;
const PART: u64 = 4 << 20;

/// How long Dolphin may take to stop.
const STOP_WITHIN: Duration = Duration::from_secs(10);
/// How long a session just closed may take to keep its saves before the
/// same game is refused.
const CLOSES_WITHIN: Duration = Duration::from_secs(12);

/// Whether a game could be played here, for the Doctor: it can be confined,
/// and Dolphin is approved.
pub async fn check() -> CheckOutcome {
    let asked = async {
        let run = |folder: &Folder| process::start(process::bare(PLAYER).arg("check").arg(folder.path()), folder);
        process::check(PLAYER, "dolphin", run).await?;
        package::stands(&library::host().map_err(|e| e.to_string())?).await
    };
    CheckOutcome::of(asked.await, |stands| stands)
}

/// What's played, for whom.
pub struct Game {
    /// The key its saves are kept by.
    pub key: String,
    pub title: String,
    console: Console,
    file: Source,
}

/// Where its file is.
enum Source {
    Here(PathBuf),
    /// Read through the server: its name, and it.
    Served(String, Box<FileReader>),
}

/// The game `item` is, on a volume here, or as `acting` may read it.
pub async fn game(
    item: &FromPlugin<ItemRef>,
    console: Console,
    media_root: &Path,
    acting: &Acting,
) -> Result<Game, PluginError> {
    let refused = PluginError::BadRequest;
    let host = library::host()?;
    let found = library::title(&host, item).await?;
    let none = || refused(format!("{} has no file Dolphin plays", found.title));
    let file = game::file_of(&found, &item.item.parts).ok_or_else(none)?.clone();
    let name = file.name.clone();
    let file = match library::find(media_root, &file).await {
        Ok(path) => Source::Here(path),
        Err(why) => {
            let served = library::served(host, acting, item, &name, |_| true).await;
            let served = served.map_err(|e| refused(format!("{why}, and it can't be read through the server: {e}")))?;
            if served.size() > SERVED_MAX {
                let most = SERVED_MAX >> 20;
                return Err(refused(format!("{why}, and a game over {most} MB can't be read through the server")));
            }
            Source::Served(name, Box::new(served))
        }
    };
    Ok(Game { key: saves::key(item), title: found.title, console, file })
}

/// Whose games are open: two of one user's would write over each other's
/// saves.
#[derive(Default)]
pub struct Open(Mutex<HashSet<(String, String)>>);

/// One of them, until its saves are kept.
pub struct Claim {
    of: Arc<Open>,
    which: (String, String),
}

impl Open {
    /// Claims `game` for the caller; one they've just closed is waited for.
    pub async fn claim(self: &Arc<Self>, game: &str) -> Result<Claim, PluginError> {
        let user = runtime::caller().map(|c| c.user).unwrap_or_default();
        let which = (user, game.to_owned());
        let closed = tokio::time::timeout(CLOSES_WITHIN, async {
            while !self.0.locked().insert(which.clone()) {
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
        });
        match closed.await {
            Ok(()) => Ok(Claim { of: self.clone(), which }),
            Err(_) => Err(PluginError::BadRequest("You're playing this game already: close it there first".into())),
        }
    }
}

impl Drop for Claim {
    fn drop(&mut self) {
        self.of.0.locked().remove(&self.which);
    }
}

/// A session: over when it's dropped, once its saves are kept.
pub struct Playing {
    stage: Arc<Stage>,
    pads: Arc<Mutex<Pads>>,
    chosen: mpsc::UnboundedSender<String>,
    acting: Acting,
    /// Dropped with it, which stops Dolphin.
    _over: oneshot::Sender<()>,
}

/// What [`Playing::new`] has still to run.
pub struct Start {
    run: Run,
    commands: mpsc::Receiver<Command>,
    over: oneshot::Receiver<()>,
    chosen: mpsc::UnboundedReceiver<String>,
    _claim: Claim,
}

struct Run {
    game: Game,
    stage: Arc<Stage>,
    pads: Arc<Mutex<Pads>>,
    acting: Acting,
    package: Arc<Package>,
}

impl Playing {
    pub fn new(game: Game, claim: Claim, package: Arc<Package>, acting: Acting) -> (Self, Start) {
        let (stage, commands) = Stage::new();
        let (ended, over) = oneshot::channel();
        let (choose, chosen) = mpsc::unbounded_channel();
        let pads = Arc::new(Mutex::new(Pads::new(game.console)));
        let run = Run { game, stage: stage.clone(), pads: pads.clone(), acting: acting.clone(), package };
        let start = Start { run, commands, over, chosen, _claim: claim };
        (Playing { stage, pads, chosen: choose, acting, _over: ended }, start)
    }
}

impl Session for Playing {
    fn acting(&self) -> &Acting {
        &self.acting
    }

    fn ended(&self) -> Option<End> {
        self.stage.ended()
    }

    fn show(&self, player: SessionPlayer) {
        let (stage, pads, chosen) = (self.stage.clone(), self.pads.clone(), self.chosen.clone());
        runtime::spawn(async move {
            let hear = |message| match message {
                FromPlayer::Choose { id } => {
                    // Over, there's nothing to choose any more.
                    let _ = chosen.send(id);
                }
                message => press(&stage, &pads, &message),
            };
            stage.show(player, hear).await;
        });
    }
}

/// Has Dolphin's pads be as `message` leaves them.
fn press(stage: &Stage, pads: &Mutex<Pads>, message: &FromPlayer) {
    for (player, lines) in pads.locked().changed(message) {
        for line in lines.lines() {
            stage.ask(format!("pad {} {line}", player + 1));
        }
    }
}

impl Start {
    /// Plays it, until it ends or its [`Playing`] is dropped.
    pub fn run(self) {
        let Start { run, commands, over, chosen, _claim } = self;
        runtime::spawn(async move {
            let _claim = _claim;
            let end = run.play(commands, over, chosen).await.unwrap_or_else(|e| End::failed(e.to_string()));
            if end.failed {
                tracing::warn!(game = run.game.key, why = end.message, "a game stopped");
            }
            run.stage.end(end).await;
        });
    }
}

impl Run {
    async fn play(
        &self,
        commands: mpsc::Receiver<Command>,
        mut over: oneshot::Receiver<()>,
        chosen: mpsc::UnboundedReceiver<String>,
    ) -> Result<End, PluginError> {
        let host = library::host()?;
        let folder = Folder::new("dolphin").map_err(|e| PluginError::Upstream(format!("no folder to play in: {e}")))?;
        let folder = Arc::new(folder);
        let user = folder.path().join("user");
        let of = (self.game.key.as_str(), self.game.title.as_str());
        let keeping = Keeping::new(&host, of, user.clone(), self.stage.clone(), self.acting.clone());
        let ready = async {
            let dolphin = self.dolphin(&host).await?;
            let game = self.file(folder.path()).await?;
            self.stage.step("Reading your saves", None).await;
            let (at, console) = (user.clone(), self.game.console);
            let wrote = runtime::blocking(move || config::write(&at, console)).await.map_err(PluginError::upstream)?;
            wrote.map_err(|e| PluginError::Upstream(format!("Dolphin's settings can't be written: {e}")))?;
            // Without them it isn't started: it would save over them.
            keeping.put_back().await?;
            Ok::<_, PluginError>((dolphin, game))
        };
        let (dolphin, game) = tokio::select! {
            ready = ready => ready?,
            _ = &mut over => return Ok(End::over("Closed")),
        };
        let mut child = self.start(&dolphin, &game, &folder)?;
        let end = self.follow(&mut child, commands, over, &keeping, chosen).await;
        drop(child);
        Ok(match keeping.finish().await {
            Ok(()) => end,
            Err(why) => End::failed(format!("What you saved last couldn't be kept: {why}")),
        })
    }

    async fn dolphin(&self, host: &Host) -> Result<PathBuf, PluginError> {
        self.stage.step("Getting Dolphin", None).await;
        let told = |done, total| self.stage.step("Getting Dolphin", Some((done, total)));
        self.acting.run(self.package.ready(host, told)).await
    }

    /// The game's file, read into `folder` when it isn't on a volume here.
    async fn file(&self, folder: &Path) -> Result<PathBuf, PluginError> {
        let (name, served) = match &self.game.file {
            Source::Here(path) => return Ok(path.clone()),
            Source::Served(name, served) => (name, served),
        };
        let failed = |e: std::io::Error| PluginError::Upstream(format!("the game can't be written: {e}"));
        let extension = Path::new(name).extension().and_then(|e| e.to_str()).unwrap_or("iso");
        let to = folder.join(format!("game.{}", extension.to_lowercase()));
        let mut file = tokio::fs::File::create(&to).await.map_err(failed)?;
        let (mut done, size) = (0, served.size());
        while done < size {
            self.stage.step("Getting the game", Some((done, size))).await;
            let part = served.read(done, PART).await?;
            if part.is_empty() {
                return Err(PluginError::Upstream("the game's file ended early".into()));
            }
            file.write_all(&part).await.map_err(failed)?;
            done += part.len() as u64;
        }
        file.flush().await.map_err(failed)?;
        Ok(to)
    }

    fn start(&self, dolphin: &Path, game: &Path, folder: &Folder) -> Result<Child, PluginError> {
        let (width, height) = self.game.console.screen();
        let own = folder.path().join("own");
        std::fs::create_dir(&own).map_err(|e| PluginError::Upstream(format!("no folder to play in: {e}")))?;
        let mut program = process::bare(PLAYER);
        program.arg(dolphin.join(package::RUNS)).arg(dolphin).arg(game).arg(folder.path().join("user")).arg(own);
        program.arg(width.to_string()).arg(height.to_string());
        process::start(&mut program, folder).map_err(|e| PluginError::Upstream(format!("Dolphin didn't start: {e}")))
    }

    /// Plays until Dolphin ends, or `over`: it's then asked to stop, which
    /// writes what the game saved.
    async fn follow(
        &self,
        child: &mut Child,
        commands: mpsc::Receiver<Command>,
        over: oneshot::Receiver<()>,
        keeping: &Keeping,
        chosen: mpsc::UnboundedReceiver<String>,
    ) -> End {
        let (Some(stdin), Some(stdout), Some(stderr)) = (child.stdin.take(), child.stdout.take(), child.stderr.take())
        else {
            return End::failed("Dolphin didn't start");
        };
        runtime::spawn(process::log(stderr));
        press(&self.stage, &self.pads, &FromPlayer::Release);
        let step = |step: &'static str| self.stage.step(step, None);
        let plays = converse(&self.stage, stdin, stdout, commands, step_of, step);
        let closing = AtomicBool::new(false);
        let stopped = async {
            // Dropped, it says so by an error.
            let _ = over.await;
            closing.store(true, Ordering::Relaxed);
            self.stage.ask("stop");
            tokio::time::sleep(STOP_WITHIN).await;
        };
        tokio::select! {
            biased; // Closed as it stops, it was closed.
            () = stopped => {
                tracing::warn!(game = self.game.key, "Dolphin didn't stop when asked: killed");
                End::over("Closed")
            }
            end = plays => match end {
                Some(end) => end,
                None if closing.load(Ordering::Relaxed) => End::over("Closed"),
                None => End::failed("Dolphin stopped: start the game again"),
            },
            () = keeping.tend(chosen) => End::over("Closed"),
        }
    }
}

/// What the program says it's doing, in words for the user.
fn step_of(line: &str) -> Option<&'static str> {
    match line {
        "starting" => Some("Starting Dolphin"),
        "loading" => Some("Starting the game"),
        _ => None,
    }
}

#[cfg(test)]
mod tests;
