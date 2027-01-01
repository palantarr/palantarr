//! A disc playing: its player program, and the stream it's shown on.

use std::sync::{Arc, Mutex};

use palantarr_sdk::{
    FromPlayer, ToPlayer,
    runtime::{self, Acting, FileReader, SessionPlayer},
    sync::Locked as _,
};
use palantarr_session_program::{Command, End, Stage, converse, kept::Session, process};
use tokio::{
    io::{AsyncRead, AsyncWrite},
    sync::{mpsc, oneshot},
};

use crate::{
    choices,
    disc::Disc,
    input::Held,
    place::At,
    player,
    wire::{self, READING, Word},
};

/// The most of a disc the player may ask for at once.
const READ_MAX: u64 = 4 << 20;

/// A session: over when it's dropped, its player with it.
pub struct Playing {
    stage: Arc<Stage>,
    /// Whom it's for, and so whom its disc is read for.
    pub acting: Acting,
    /// Until it plays: the commands' other end, and its own.
    waiting: Mutex<Option<(mpsc::Receiver<Command>, oneshot::Receiver<()>)>>,
    /// Dropped with it, which stops the player.
    _over: oneshot::Sender<()>,
}

impl Default for Playing {
    fn default() -> Self {
        let (stage, asked) = Stage::new();
        let (over, is_over) = oneshot::channel();
        Playing { stage, acting: Acting::now(), waiting: Mutex::new(Some((asked, is_over))), _over: over }
    }
}

impl Playing {
    /// Plays `disc` from `place` ([`crate::place::from`]), or its start,
    /// until it ends or this is dropped.
    pub fn play(&self, disc: Disc, place: Option<[String; 4]>) {
        let Some((commands, over)) = self.waiting.locked().take() else { return };
        let stage = self.stage.clone();
        runtime::spawn(async move {
            let end = tokio::select! {
                end = run(&stage, disc, place, commands) => end,
                _ = over => End::over("Closed"),
            };
            stage.end(end).await;
        });
    }
}

impl Session for Playing {
    fn ended(&self) -> Option<End> {
        self.stage.ended()
    }

    fn acting(&self) -> &Acting {
        &self.acting
    }

    fn show(&self, player: SessionPlayer) {
        let stage = self.stage.clone();
        runtime::spawn(async move {
            let mut held = Held::default();
            let hear = |message| match message {
                // What's not offered is nothing.
                FromPlayer::Choose { id } => {
                    choices::command(&stage.offered(), &id).into_iter().for_each(|c| stage.ask(c));
                }
                message => held.commands(&message).into_iter().for_each(|c| stage.ask(c)),
            };
            stage.show(player, hear).await;
        });
    }
}

/// The part of `disc` the player asked for; why not, in words for the user.
async fn part(disc: Option<&FileReader>, from: u64, count: u64) -> Result<Vec<u8>, String> {
    let disc = disc.filter(|d| count <= READ_MAX && from < d.size()).ok_or("The player asked for what isn't there")?;
    disc.read(from, count).await.map_err(|e| format!("The disc couldn't be read any more: {e}"))
}

async fn run(stage: &Stage, disc: Disc, place: Option<[String; 4]>, commands: mpsc::Receiver<Command>) -> End {
    stage.step(READING, None).await;
    let part = match disc.unplayable().await {
        Ok(part) => part,
        Err(why) => return End::refused(why),
    };
    let not_started = |e| End::failed(format!("The player didn't start: {e}"));
    // Removed after the player, which is dropped first.
    let folder = match player::folder() {
        Ok(folder) => folder,
        Err(e) => return not_started(e),
    };
    let mut child = match player::run(&disc.argument(), place.as_ref(), &folder) {
        Ok(child) => child,
        Err(e) => return not_started(e),
    };
    let (Some(stdin), Some(stdout), Some(stderr)) = (child.stdin.take(), child.stdout.take(), child.stderr.take())
    else {
        return End::failed("The player didn't start");
    };
    runtime::spawn(process::log(stderr));
    let end = follow(stage, stdin, stdout, commands, disc.served(), part.as_deref()).await;
    if end.failed {
        tracing::warn!(disc = %disc.argument().display(), why = end.message, "a disc wasn't played");
    }
    end
}

/// Gives the player `commands`, and what it asks for of a disc that's
/// `served`, and shows what it says, until it ends. What of the disc can't
/// be played, `part_not`, is said as it starts, and as it ends.
async fn follow(
    stage: &Stage,
    to: impl AsyncWrite + Unpin,
    from: impl AsyncRead + Unpin,
    commands: mpsc::Receiver<Command>,
    served: Option<&FileReader>,
    part_not: Option<&str>,
) -> End {
    // It asks for one at a time, and waits for it.
    let (asks, mut asked) = mpsc::channel(1);
    let place = Mutex::new(None);
    let plays = converse(stage, to, from, commands, wire::word, |word| heard(stage, &place, &asks, part_not, word));
    let fed = async {
        while let Some((from, count)) = asked.recv().await {
            match part(served, from, count).await {
                Ok(data) => stage.give(data).await,
                Err(why) => return End::failed(why),
            }
        }
        std::future::pending::<End>().await
    };
    let end = tokio::select! {
        end = plays => end.unwrap_or_else(|| End::failed("The player stopped: open the disc again")),
        end = fed => end,
    };
    End { message: with(&end.message, part_not), ..end }
}

/// `said`, and what of the disc can't be played.
fn with(said: &str, part_not: Option<&str>) -> String {
    part_not.map_or_else(|| said.to_owned(), |part| format!("{said}. {part}"))
}

/// Does what the player's `word` asks: `place` is the one last said.
async fn heard(
    stage: &Stage,
    place: &Mutex<Option<At>>,
    asks: &mpsc::Sender<(u64, u64)>,
    part_not: Option<&str>,
    word: Word,
) {
    match word {
        Word::Step(step) => stage.step(&with(step, part_not), None).await,
        Word::Choices(groups) => stage.choices(groups).await,
        Word::At(at) => {
            if stage.watched() && at.moved_from(*place.locked()) {
                *place.locked() = Some(at);
                stage.say(ToPlayer::Place { place: at.place() }).await;
            }
        }
        // Refused only once this has ended.
        Word::Read { from, count } => _ = asks.send((from, count)).await,
    }
}

#[cfg(test)]
mod tests;
