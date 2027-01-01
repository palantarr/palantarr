//! What a program shows, on the stream it's shown on: the newest, when a
//! user opens it again.

use std::sync::{Arc, Mutex};

use palantarr_sdk::{
    ChoiceGroup, FrameKind, FromPlayer, ToPlayer,
    runtime::{SessionOut, SessionPlayer},
    sync::Locked as _,
};
use tokio::{
    io::{AsyncRead, AsyncWrite, AsyncWriteExt as _},
    sync::{mpsc, oneshot},
};

use crate::wire::{self, End, Said};

/// How many commands wait for a program.
const COMMANDS_WAITING: usize = 1024;

/// What a program is sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    Line(String),
    /// Bytes it asked for: `data <count>`, then they.
    Data(Vec<u8>),
}

/// A session's stage: how its program stands, and who's watching.
pub struct Stage {
    commands: mpsc::Sender<Command>,
    now: Mutex<Now>,
}

#[derive(Default)]
struct Now {
    /// What it's doing, until there's a picture.
    progress: Option<ToPlayer>,
    choices: Vec<ChoiceGroup>,
    ended: Option<End>,
    /// The newest stream.
    shown_on: Option<Screen>,
}

/// A stream that said what it can show. Pictures and sound made for the one
/// before are still coming: its own begin with their codec.
struct Screen {
    to: mpsc::Sender<SessionOut>,
    pictures: bool,
    sound: bool,
    /// Dropped with it.
    _shown: oneshot::Sender<()>,
}

impl Stage {
    /// A stage, and the commands asked for on it, for [`converse`].
    pub fn new() -> (Arc<Self>, mpsc::Receiver<Command>) {
        let (commands, asked) = mpsc::channel(COMMANDS_WAITING);
        (Arc::new(Stage { commands, now: Mutex::default() }), asked)
    }

    /// Has the program do `command`.
    pub fn ask(&self, command: impl Into<String>) {
        if self.commands.try_send(Command::Line(command.into())).is_err() {
            tracing::debug!("a program takes no more commands");
        }
    }

    /// Gives the program what it asked for.
    pub async fn give(&self, data: Vec<u8>) {
        // Gone, it needs nothing more.
        let _ = self.commands.send(Command::Data(data)).await;
    }

    /// How it ended, once it has.
    pub fn ended(&self) -> Option<End> {
        self.now.locked().ended.clone()
    }

    /// Whether it's shown on a stream.
    pub fn watched(&self) -> bool {
        self.now.locked().shown_on.is_some()
    }

    /// What it's doing before there's a picture, `count` of how much done.
    pub async fn step(&self, step: &str, count: Option<(u64, u64)>) {
        let (done, total) = count.unzip();
        let progress = ToPlayer::Progress { step: step.to_owned(), done, total };
        self.now.locked().progress = Some(progress.clone());
        self.say(progress).await;
    }

    /// What may be chosen from now on.
    pub async fn choices(&self, groups: Vec<ChoiceGroup>) {
        self.now.locked().choices.clone_from(&groups);
        self.say(ToPlayer::Choices { groups }).await;
    }

    /// What's offered now.
    pub fn offered(&self) -> Vec<ChoiceGroup> {
        self.now.locked().choices.clone()
    }

    /// Says `message` to the stream it's shown on, if there is one.
    pub async fn say(&self, message: ToPlayer) {
        let to = self.now.locked().shown_on.as_ref().map(|s| s.to.clone());
        if let Some(to) = to {
            self.send(&to, SessionOut::Say(message)).await;
        }
    }

    /// Passes a program's picture, sound or codec on, if it's for the stream
    /// it's shown on.
    async fn pass_on(&self, out: SessionOut) {
        let to = {
            let mut now = self.now.locked();
            if matches!(out, SessionOut::Say(ToPlayer::Picture { .. })) {
                now.progress = None;
            }
            let Some(screen) = now.shown_on.as_mut() else { return };
            if !screen.takes(&out) {
                return;
            }
            screen.to.clone()
        };
        self.send(&to, out).await;
    }

    async fn send(&self, to: &mpsc::Sender<SessionOut>, out: SessionOut) {
        if to.send(out).await.is_err() {
            let mut now = self.now.locked();
            if now.shown_on.as_ref().is_some_and(|s| s.to.same_channel(to)) {
                now.shown_on = None;
            }
        }
    }

    /// It's over: said to who's watching, and to who opens it later.
    pub async fn end(&self, end: End) {
        let screen = {
            let mut now = self.now.locked();
            now.ended = Some(end.clone());
            now.shown_on.take()
        };
        if let Some(screen) = screen {
            let _ = screen.to.send(SessionOut::Say(over(end))).await;
        }
    }

    /// Shows it on `player`'s stream, in place of the one before, and has
    /// `hear` take what the user does there, until it closes.
    pub async fn show(&self, mut player: SessionPlayer, mut hear: impl FnMut(FromPlayer) + Send) {
        let progress = self.now.locked().progress.clone();
        if let Some(progress) = progress {
            let _ = player.to_player.try_send(SessionOut::Say(progress));
        }
        let Some((pictures, sounds)) = hello(&mut player).await else { return };
        let (shown, gone) = oneshot::channel();
        let (ended, progress, groups) = {
            let mut now = self.now.locked();
            if now.ended.is_none() {
                let to = player.to_player.clone();
                now.shown_on = Some(Screen { to, pictures: false, sound: false, _shown: shown });
            }
            // What it's doing may have changed while the hello came.
            (now.ended.clone(), now.progress.clone(), now.choices.clone())
        };
        if let Some(end) = ended {
            player.say(over(end)).await;
            return;
        }
        if let Some(progress) = progress {
            player.say(progress).await;
        }
        if !groups.is_empty() {
            player.say(ToPlayer::Choices { groups }).await;
        }
        self.ask(codec(&pictures, &["h264", "jpeg"]).unwrap_or("jpeg"));
        self.ask(codec(&sounds, &["opus", "pcm"]).unwrap_or("silent"));
        let mut gone = std::pin::pin!(gone);
        loop {
            tokio::select! {
                message = player.from_player.recv() => match message {
                    Some(FromPlayer::Refresh) => self.ask("fresh"),
                    Some(FromPlayer::Shown { time }) => self.ask(format!("shown {time}")),
                    Some(message) => hear(message),
                    None => break,
                },
                // Another stream took its place, or it ended.
                _ = &mut gone => return,
            }
        }
        hear(FromPlayer::Release);
    }
}

/// Gives a program `commands` and shows what it says, until it ends or stops:
/// `own` reads the words that are the plugin's, and `on` answers them.
pub async fn converse<Own, F: Future<Output = ()>>(
    stage: &Stage,
    to: impl AsyncWrite + Unpin,
    mut from: impl AsyncRead + Unpin,
    commands: mpsc::Receiver<Command>,
    own: impl Fn(&str) -> Option<Own>,
    on: impl Fn(Own) -> F,
) -> Option<End> {
    let hear = async {
        loop {
            match wire::next(&mut from, &own).await? {
                Said::Ended(end) => return Some(end),
                Said::Own(own) => on(own).await,
                Said::Codec(codec) => stage.pass_on(SessionOut::Say(codec)).await,
                Said::Frame(frame) => stage.pass_on(SessionOut::Frame(frame)).await,
            }
        }
    };
    let tell = async {
        write(to, commands).await;
        std::future::pending().await
    };
    tokio::select! {
        end = hear => end,
        end = tell => end,
    }
}

async fn write(mut to: impl AsyncWrite + Unpin, mut commands: mpsc::Receiver<Command>) {
    while let Some(command) = commands.recv().await {
        let (line, data) = match command {
            Command::Line(line) => (line, vec![]),
            Command::Data(data) => (format!("data {}", data.len()), data),
        };
        if to.write_all(format!("{line}\n").as_bytes()).await.is_err() || to.write_all(&data).await.is_err() {
            return;
        }
    }
}

impl Screen {
    /// Whether `out` is for this stream.
    fn takes(&mut self, out: &SessionOut) -> bool {
        match out {
            SessionOut::Say(ToPlayer::Picture { .. }) => self.pictures = true,
            SessionOut::Say(ToPlayer::Sound { .. }) => self.sound = true,
            SessionOut::Frame(f) if f.kind == FrameKind::Picture => return self.pictures,
            SessionOut::Frame(_) => return self.sound,
            SessionOut::Say(_) => {}
        }
        true
    }
}

fn over(end: End) -> ToPlayer {
    ToPlayer::Ended { message: Some(end.message), failed: end.failed, retry: end.retry }
}

/// The first of `ours` among `theirs`.
fn codec<'a>(theirs: &[String], ours: &[&'a str]) -> Option<&'a str> {
    ours.iter().copied().find(|c| theirs.iter().any(|t| t == c))
}

/// The pictures and sounds the player says it takes; none if it left.
async fn hello(player: &mut SessionPlayer) -> Option<(Vec<String>, Vec<String>)> {
    loop {
        if let FromPlayer::Hello { pictures, sounds, .. } = player.from_player.recv().await? {
            return Some((pictures, sounds));
        }
    }
}

#[cfg(test)]
mod tests;
