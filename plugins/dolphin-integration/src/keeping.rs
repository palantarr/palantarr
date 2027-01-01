//! Keeping what a user saves while they play: the game's own saves as they
//! change and once more at the end, and the states they ask for, offered as
//! choices in the player's menu.

use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, SystemTime},
};

use palantarr_sdk::{
    Choice, ChoiceGroup,
    runtime::{self, Acting, Host, PluginError, PluginStore},
    sync::Locked as _,
};
use palantarr_session_program::Stage;
use tokio::sync::mpsc;

use crate::{
    config,
    saves::{self, SAVES, STATES},
};

/// The states a game may have.
pub const SLOTS: u8 = 4;

/// How often a game's saves are looked at.
const LOOK_EVERY: Duration = Duration::from_secs(5);
/// How long a state may take to be written.
const STATE_WITHIN: Duration = Duration::from_secs(20);
/// How often the last saves are tried, and how long after the first try;
/// twice as long after each.
const TRIES: u32 = 5;
const AGAIN_AFTER: Duration = Duration::from_secs(1);

/// The choice that keeps the saves again.
const RETRY: &str = "retry";

/// A session's keeping.
pub struct Keeping {
    store: PluginStore,
    acting: Acting,
    key: String,
    title: String,
    /// Dolphin's folder.
    at: PathBuf,
    stage: Arc<Stage>,
    now: Mutex<Now>,
}

#[derive(Default)]
struct Now {
    /// The saves kept, as they were.
    kept: Option<Vec<u8>>,
    /// The slots that hold a state.
    held: Vec<u8>,
    /// What's being done, or why the last couldn't be.
    said: Option<String>,
    /// Why the saves aren't kept.
    failed: Option<String>,
}

impl Keeping {
    /// Of `game`: its key and its title.
    pub fn new(host: &Host, game: (&str, &str), at: PathBuf, stage: Arc<Stage>, acting: Acting) -> Self {
        let (key, title) = (game.0.to_owned(), game.1.to_owned());
        Keeping { store: host.user_store(), acting, key, title, at, stage, now: Mutex::default() }
    }

    /// Puts what they saved before in Dolphin's folder, and offers the
    /// states there are.
    pub async fn put_back(&self) -> Result<(), PluginError> {
        if let Some(zip) = self.acting.run(saves::read(&self.store, SAVES, &self.key)).await? {
            let at = self.at.clone();
            let put = runtime::blocking(move || {
                saves::unpacked(zip, &at)?;
                saves::packed(&at)
            });
            let put = put.await.map_err(PluginError::upstream)?;
            let put = put.map_err(|e| PluginError::Upstream(format!("your saves can't be put back: {e}")))?;
            self.now.locked().kept = put;
        }
        for slot in 1..=SLOTS {
            if self.acting.run(saves::holds(&self.store, &saves::slot_key(&self.key, slot))).await? {
                self.now.locked().held.push(slot);
            }
        }
        self.offer().await;
        Ok(())
    }

    /// Keeps the saves as they change, and does what's `chosen`, for as long
    /// as it's awaited.
    pub async fn tend(&self, mut chosen: mpsc::UnboundedReceiver<String>) {
        let mut looks = tokio::time::interval(LOOK_EVERY);
        let mut before = self.seen().await;
        let mut open = true;
        loop {
            tokio::select! {
                _ = looks.tick() => {
                    // Two looks alike: the game isn't writing.
                    let now = self.seen().await;
                    if now == before && self.now.locked().failed.is_none() {
                        self.keep_saves().await;
                    }
                    before = now;
                }
                id = chosen.recv(), if open => match id {
                    Some(id) => self.choose(&id).await,
                    None => open = false,
                },
            }
        }
    }

    /// Keeps what was saved last, once Dolphin has stopped.
    pub async fn finish(&self) -> Result<(), String> {
        let mut after = AGAIN_AFTER;
        for _ in 1..TRIES {
            if self.try_saves().await.is_ok() {
                return Ok(());
            }
            tokio::time::sleep(after).await;
            after *= 2;
        }
        self.try_saves().await.map_err(|e| e.to_string())
    }

    // --- The game's saves ---

    /// The save files as they stand: which, how large and when written.
    async fn seen(&self) -> Vec<(String, u64, Option<SystemTime>)> {
        let at = self.at.clone();
        runtime::blocking(move || saves::seen(&at)).await.unwrap_or_default()
    }

    async fn keep_saves(&self) {
        let failed = self.try_saves().await.err().map(|e| e.to_string());
        let changed = std::mem::replace(&mut self.now.locked().failed, failed.clone()) != failed;
        if changed {
            self.offer().await;
        }
    }

    /// Keeps them, if they aren't those kept already.
    async fn try_saves(&self) -> Result<(), PluginError> {
        let tried = async {
            let at = self.at.clone();
            let zip = runtime::blocking(move || saves::packed(&at)).await.map_err(PluginError::upstream)?;
            let zip = zip.map_err(|e| PluginError::Upstream(format!("the saves can't be read: {e}")))?;
            let Some(zip) = zip.filter(|z| self.now.locked().kept.as_ref() != Some(z)) else { return Ok(()) };
            let named = (Some(self.title.as_str()), None);
            self.acting.run(saves::keep(&self.store, SAVES, &self.key, named, &zip)).await?;
            self.now.locked().kept = Some(zip);
            Ok(())
        };
        tried.await.inspect_err(|e: &PluginError| tracing::warn!(game = self.key, error = %e, "saves weren't kept"))
    }

    // --- States ---

    async fn choose(&self, id: &str) {
        if id == RETRY {
            return self.keep_saves().await;
        }
        let Some((what, slot)) = id.split_once(':').and_then(|(w, s)| Some((w, s.parse::<u8>().ok()?))) else { return };
        if !(1..=SLOTS).contains(&slot) {
            return;
        }
        let done = match what {
            "save" => {
                self.say(Some(format!("Saving slot {slot}…"))).await;
                self.save(slot).await
            }
            "load" => {
                self.say(Some(format!("Loading slot {slot}…"))).await;
                self.load(slot).await
            }
            _ => return,
        };
        if let Err(e) = &done {
            tracing::warn!(game = self.key, what, slot, error = %e, "a state wasn't done");
        }
        self.say(done.err().map(|e| format!("Slot {slot}: {e}"))).await;
    }

    async fn save(&self, slot: u8) -> Result<(), PluginError> {
        let states = self.at.join(config::STATES);
        let had = state_in(&states, slot);
        self.stage.ask(format!("save {slot}"));
        let unread = |e: std::io::Error| PluginError::Upstream(format!("the state can't be read: {e}"));
        // Dolphin writes one beside, then gives it its name.
        let wrote = tokio::time::timeout(STATE_WITHIN, async {
            loop {
                tokio::time::sleep(Duration::from_millis(200)).await;
                match state_in(&states, slot) {
                    Some(now) if had.as_ref() != Some(&now) => return now.0,
                    _ => {}
                }
            }
        });
        let name = wrote.await.map_err(|_| PluginError::Upstream("Dolphin didn't save it".into()))?;
        let bytes = tokio::fs::read(states.join(&name)).await.map_err(unread)?;
        let named = (Some(self.title.as_str()), Some(name.as_str()));
        self.acting.run(saves::keep(&self.store, STATES, &saves::slot_key(&self.key, slot), named, &bytes)).await?;
        let mut now = self.now.locked();
        if !now.held.contains(&slot) {
            now.held.push(slot);
            now.held.sort_unstable();
        }
        Ok(())
    }

    async fn load(&self, slot: u8) -> Result<(), PluginError> {
        let states = self.at.join(config::STATES);
        if state_in(&states, slot).is_none() {
            let state = self.acting.run(saves::state(&self.store, &saves::slot_key(&self.key, slot))).await?;
            let (name, bytes) = state.ok_or_else(|| PluginError::BadRequest("there's no state there".into()))?;
            if saves::slot_of(&name) != Some(slot) {
                return Err(PluginError::BadRequest("the state is another slot's".into()));
            }
            let written = tokio::fs::write(states.join(name), bytes).await;
            written.map_err(|e| PluginError::Upstream(format!("the state can't be written: {e}")))?;
        }
        self.stage.ask(format!("load {slot}"));
        Ok(())
    }

    // --- What's offered ---

    async fn say(&self, said: Option<String>) {
        self.now.locked().said = said;
        self.offer().await;
    }

    async fn offer(&self) {
        let groups = groups(&self.now.locked());
        self.stage.choices(groups).await;
    }
}

/// The state in `slot`: its name, and when it was written.
fn state_in(states: &Path, slot: u8) -> Option<(String, Option<SystemTime>)> {
    let entries = std::fs::read_dir(states)
        .inspect_err(|e| tracing::warn!(error = %e, "the folder of saved states can't be read"))
        .ok()?;
    entries.flatten().find_map(|e| {
        let name = e.file_name().into_string().ok()?;
        // told: by the save, which never sees one without a time change.
        (saves::slot_of(&name) == Some(slot)).then(|| (name, e.metadata().and_then(|m| m.modified()).ok()))
    })
}

/// The menu: what's wrong first.
fn groups(now: &Now) -> Vec<ChoiceGroup> {
    let actions = |(id, does): (&str, &str), slots: &mut dyn Iterator<Item = u8>| {
        slots.map(|s| Choice::new(format!("{id}:{s}"), format!("{does} slot {s}"))).collect()
    };
    let group = |label: String, actions| ChoiceGroup { label, actions, ..Default::default() };
    let mut out = vec![];
    if let Some(why) = &now.failed {
        out.push(group(format!("Your saves aren't kept: {why}"), vec![Choice::new(RETRY, "Retry")]));
    }
    let label = now.said.clone().unwrap_or_else(|| "This moment".into());
    out.push(group(label, actions(("save", "Save"), &mut (1..=SLOTS))));
    if !now.held.is_empty() {
        out.push(group("A moment saved".into(), actions(("load", "Load"), &mut now.held.iter().copied())));
    }
    out
}

#[cfg(test)]
mod tests {
    use palantarr_sdk::{
        choice_problems,
        testing::{FakeServer, TempDir},
    };

    use super::*;

    const CARD: &str = "GC/USA/Card A/01-GAME-save.gci";

    fn keeping(server: &FakeServer, at: &Path) -> (Keeping, mpsc::Receiver<palantarr_session_program::Command>) {
        std::fs::create_dir_all(at.join(config::STATES)).unwrap();
        let (stage, commands) = Stage::new();
        let of = ("games:g", "G");
        (Keeping::new(&server.host(), of, at.to_owned(), stage, server.acting_for("ann")), commands)
    }

    fn saved(at: &Path, bytes: &[u8]) {
        std::fs::create_dir_all(at.join(CARD).parent().unwrap()).unwrap();
        std::fs::write(at.join(CARD), bytes).unwrap();
    }

    #[tokio::test]
    async fn what_a_game_saved_is_there_the_next_time() {
        let (server, tmp) = (FakeServer::start().await, TempDir::new("dolphin-keeping"));
        let (first, second) = (tmp.path().join("first"), tmp.path().join("second"));
        let (played, _commands) = keeping(&server, &first);
        played.put_back().await.unwrap();
        played.finish().await.unwrap();
        saved(&first, b"one");
        played.finish().await.unwrap();
        let (again, _commands) = keeping(&server, &second);
        again.put_back().await.unwrap();
        assert_eq!(std::fs::read(second.join(CARD)).unwrap(), b"one");
    }

    #[tokio::test]
    async fn a_state_is_kept_as_its_written_and_loaded_in_another_session() {
        let (server, tmp) = (FakeServer::start().await, TempDir::new("dolphin-states"));
        let (first, second) = (tmp.path().join("first"), tmp.path().join("second"));
        let (played, mut commands) = keeping(&server, &first);
        let wrote = first.join(config::STATES).join("GAME01.s02");
        let dolphin = async {
            let asked = commands.recv().await;
            std::fs::write(&wrote, b"state").unwrap();
            asked
        };
        let ((), asked) = tokio::join!(played.choose("save:2"), dolphin);
        assert_eq!(asked, Some(palantarr_session_program::Command::Line("save 2".into())));
        assert_eq!(played.now.locked().held, [2]);
        assert_eq!(played.now.locked().said, None);

        let (again, mut commands) = keeping(&server, &second);
        again.put_back().await.unwrap();
        again.choose("load:2").await;
        assert_eq!(commands.recv().await, Some(palantarr_session_program::Command::Line("load 2".into())));
        assert_eq!(std::fs::read(second.join(config::STATES).join("GAME01.s02")).unwrap(), b"state");
        again.choose("load:3").await;
        assert!(again.now.locked().said.as_ref().unwrap().contains("no state there"));
        again.choose("load:9").await;
        again.choose("else").await;
        assert!(commands.try_recv().is_err());
    }

    #[test]
    fn a_state_is_loaded_only_where_one_is_and_a_failure_is_said_with_a_retry() {
        let none = groups(&Now::default());
        assert_eq!(none.len(), 1);
        assert_eq!(none[0].actions.len(), usize::from(SLOTS));
        let now = Now { held: vec![2], failed: Some("no room".into()), ..Default::default() };
        let some = groups(&now);
        assert!(some[0].label.contains("no room") && some[0].actions[0].id == RETRY);
        assert_eq!(some[2].actions, [Choice::new("load:2", "Load slot 2")]);
        for groups in [none, some] {
            assert_eq!(choice_problems(&groups), None);
        }
    }
}
