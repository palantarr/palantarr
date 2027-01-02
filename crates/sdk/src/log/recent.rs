//! The last of what was logged, kept in memory: what the server shows who
//! tends it, and what a plugin has still to tell the server
//! ([`crate::Registration::logged`]). Nothing is written down: a restart
//! begins it again.

use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
};

use chrono::{DateTime, Utc};
use serde::Serialize;
use tokio::sync::watch;
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::{Layer, layer::Context};

use super::{Logged, REDACTED, Record, is_sensitive_field, one_line, said::Said, without_secrets};
use crate::sync::Locked as _;

/// The most characters kept of a message or a field's value.
const TEXT_MAX: usize = 1000;
/// The most fields kept of one record.
const FIELDS_MAX: usize = 20;
/// The most records a plugin tells the server at once.
pub const TOLD_MAX: usize = 50;

/// How much is kept: whichever is reached first.
#[derive(Clone, Copy, Debug)]
pub struct Bounds {
    pub entries: usize,
    pub bytes: usize,
}

/// One thing logged, as it's kept.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Entry {
    /// Its place in what was logged, from 1.
    pub id: u64,
    #[serde(flatten)]
    pub logged: Logged,
    /// The plugin it's about.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin: Option<String>,
    /// Worth reading first: a warning, or what [`Keeps`] says is news.
    pub news: bool,
}

/// Whether what's logged at a level, by a target, is kept: as news, or not
/// news; `None`, not kept.
pub type Keeps = fn(&Level, &str) -> Option<bool>;

/// The last of what was logged, news apart from the rest, so a flood of
/// one never pushes out the other: each within half the bounds.
pub struct Recent {
    keeps: Keeps,
    each: Bounds,
    began: DateTime<Utc>,
    kept: Mutex<Kept>,
    last: watch::Sender<u64>,
}

#[derive(Default)]
struct Kept {
    last: u64,
    news: Queue,
    rest: Queue,
}

#[derive(Default)]
struct Queue {
    entries: VecDeque<Entry>,
    bytes: usize,
}

impl Queue {
    fn push(&mut self, entry: Entry, within: Bounds) {
        self.bytes += weight(&entry);
        self.entries.push_back(entry);
        while self.entries.len() > within.entries || self.bytes > within.bytes {
            let Some(gone) = self.entries.pop_front() else { break };
            self.bytes -= weight(&gone);
        }
    }
}

/// What an entry takes, about.
fn weight(e: &Entry) -> usize {
    let r = &e.logged.record;
    let fields: usize = r.fields.iter().map(|(n, v)| n.len() + v.len()).sum();
    size_of::<Entry>() + r.level.len() + r.message.len() + e.plugin.as_ref().map_or(0, String::len) + fields
}

impl Recent {
    pub fn new(bounds: Bounds, keeps: Keeps) -> Self {
        Recent {
            keeps,
            each: Bounds { entries: bounds.entries / 2, bytes: bounds.bytes / 2 },
            began: Utc::now(),
            kept: Mutex::default(),
            last: watch::Sender::new(0),
        }
    }

    /// A plugin's: its warnings and errors, until the server has them.
    pub fn to_tell() -> Self {
        Self::new(Bounds { entries: 2 * TOLD_MAX, bytes: 128 << 10 }, |level, _| {
            (*level <= Level::WARN).then_some(true)
        })
    }

    /// When it began: nothing before is known.
    pub fn began(&self) -> DateTime<Utc> {
        self.began
    }

    /// The id of the last entry, as it changes.
    pub fn last(&self) -> watch::Receiver<u64> {
        self.last.subscribe()
    }

    /// The entries after `id`, oldest first.
    pub fn after(&self, id: u64) -> Vec<Entry> {
        let kept = self.kept.locked();
        let mut found: Vec<Entry> =
            kept.news.entries.iter().chain(&kept.rest.entries).filter(|e| e.id > id).cloned().collect();
        found.sort_unstable_by_key(|e| e.id);
        found
    }

    /// Lets go of the entries up to `id`.
    pub fn forget_to(&self, id: u64) {
        let Kept { news, rest, .. } = &mut *self.kept.locked();
        for queue in [news, rest] {
            queue.entries.retain(|e| e.id > id);
            queue.bytes = queue.entries.iter().map(weight).sum();
        }
    }

    /// Keeps what `plugin` says it logged: its warnings and errors alone,
    /// as news, none later than now.
    pub fn told(&self, plugin: &str, logged: Vec<Logged>) {
        let now = Utc::now();
        for Logged { at, record } in logged.into_iter().take(TOLD_MAX) {
            if matches!(record.level.as_str(), "warn" | "error") {
                self.keep(at.min(now), record, Some(plugin.to_owned()), true);
            }
        }
    }

    /// Keeps one: each text on one line and cut to length, its secrets
    /// taken out.
    fn keep(&self, at: DateTime<Utc>, record: Record, plugin: Option<String>, news: bool) {
        let text = |t: &str| one_line(&without_secrets(t), TEXT_MAX);
        let fields = record.fields.iter().take(FIELDS_MAX).map(|(name, value)| {
            let value = if is_sensitive_field(name) { REDACTED.to_owned() } else { text(value) };
            (one_line(name, TEXT_MAX), value)
        });
        let record = Record { message: text(&record.message), fields: fields.collect(), level: record.level };
        let id = {
            let mut kept = self.kept.locked();
            kept.last += 1;
            let entry = Entry { id: kept.last, logged: Logged { at, record }, plugin, news };
            let queue = if news { &mut kept.news } else { &mut kept.rest };
            queue.push(entry, self.each);
            kept.last
        };
        // Two at once may come here in either order.
        self.last.send_if_modified(|last| {
            let later = id > *last;
            *last = id.max(*last);
            later
        });
    }
}

/// Keeps each event logged in a [`Recent`].
pub struct Keeping(pub Arc<Recent>);

impl<S: Subscriber> Layer<S> for Keeping {
    fn on_event(&self, event: &Event<'_>, _: Context<'_, S>) {
        let about = event.metadata();
        let Some(news) = (self.0.keeps)(about.level(), about.target()) else { return };
        let mut said = Said::default();
        event.record(&mut said);
        let mut fields: std::collections::BTreeMap<String, String> =
            said.fields.into_iter().map(|(name, value)| (name.to_owned(), value)).collect();
        let plugin = fields.remove("plugin").map(|p| one_line(&p, TEXT_MAX)).filter(|p| !p.is_empty());
        // A hosted plugin's is logged quoted: its words alone.
        let message =
            said.message.strip_prefix('"').and_then(|m| m.strip_suffix('"')).unwrap_or(&said.message).to_owned();
        let record = Record { level: about.level().as_str().to_ascii_lowercase(), message, fields };
        self.0.keep(Utc::now(), record, plugin, news);
    }
}

#[cfg(test)]
mod tests {
    use tracing_subscriber::layer::SubscriberExt as _;

    use super::*;

    fn all(entries: usize, bytes: usize) -> Arc<Recent> {
        let keeps: Keeps = |level, target| (*level <= Level::INFO).then_some(*level <= Level::WARN || target == "news");
        Arc::new(Recent::new(Bounds { entries, bytes }, keeps))
    }

    fn logging<T>(recent: &Arc<Recent>, log: impl FnOnce() -> T) -> T {
        tracing::subscriber::with_default(tracing_subscriber::registry().with(Keeping(recent.clone())), log)
    }

    fn messages(recent: &Recent) -> Vec<String> {
        recent.after(0).into_iter().map(|e| e.logged.record.message).collect()
    }

    #[test]
    fn what_is_logged_is_kept_in_order_with_its_plugin_and_no_secret() {
        let recent = all(100, 1 << 20);
        logging(&recent, || {
            tracing::warn!(plugin = %"books", error = %"GET http://x/?api_key=hunter2 answered 500", "not read");
            tracing::info!(token = "hunter2", count = 3, "counted\nforged");
            tracing::info!(target: "news", message = %"3 files", "job done");
            tracing::debug!("not kept");
        });
        let kept = recent.after(0);
        assert_eq!(kept.iter().map(|e| e.id).collect::<Vec<_>>(), [1, 2, 3]);
        assert_eq!(kept.iter().map(|e| e.news).collect::<Vec<_>>(), [true, false, true]);
        assert_eq!(kept[0].plugin.as_deref(), Some("books"));
        assert_eq!(kept[0].logged.record.level, "warn");
        assert_eq!(kept[0].logged.record.fields["error"], "GET http://x/?api_key=[REDACTED] answered 500");
        assert_eq!(kept[1].logged.record.message, "counted\\nforged");
        assert_eq!(kept[1].logged.record.fields["token"], REDACTED);
        assert_eq!(kept[1].logged.record.fields["count"], "3");
        assert_eq!(kept[2].logged.record.message, "job done: 3 files");
        assert!(!serde_json::to_string(&kept).unwrap().contains("hunter2"));
        assert_eq!(recent.after(2).len(), 1, "only those after");
    }

    #[test]
    fn it_keeps_to_its_bounds_and_a_flood_pushes_out_no_news() {
        let recent = all(20, 1 << 20);
        logging(&recent, || {
            tracing::warn!("the one that matters");
            (0..1000).for_each(|i| tracing::info!("chatter {i}"));
        });
        let kept = messages(&recent);
        assert_eq!((kept.len(), kept[0].as_str(), kept[10].as_str()), (11, "the one that matters", "chatter 999"));

        let small = all(1000, 8 << 10);
        logging(&small, || (0..1000).for_each(|i| tracing::info!(text = "x".repeat(5000), "{i}")));
        let kept = small.after(0);
        let bytes: usize = kept.iter().map(weight).sum();
        assert!(!kept.is_empty() && bytes <= 4 << 10, "{} of them, {bytes} bytes", kept.len());
        assert_eq!(kept.last().unwrap().logged.record.fields["text"].len(), TEXT_MAX);
    }

    #[test]
    fn what_a_plugin_tells_is_its_warnings_and_errors_cleaned() {
        let recent = all(1000, 1 << 20);
        let said = |level: &str, message: &str| Logged {
            at: Utc::now() + chrono::Duration::days(1),
            record: Record {
                level: level.into(),
                message: message.into(),
                fields: [("apiKey".to_owned(), "hunter2".to_owned())].into(),
            },
        };
        recent.told("books", vec![said("warn", "a\nb"), said("info", "no"), said("loud", "no"), said("error", "c")]);
        let kept = recent.after(0);
        assert_eq!(messages(&recent), ["a\\nb", "c"]);
        assert!(kept.iter().all(|e| e.plugin.as_deref() == Some("books") && e.news && e.logged.at <= Utc::now()));
        assert!(!serde_json::to_string(&kept).unwrap().contains("hunter2"));
        recent.told("books", vec![said("warn", "again"); 500]);
        assert_eq!(recent.after(2).len(), TOLD_MAX);
    }

    #[tokio::test]
    async fn who_follows_it_hears_of_more_and_what_was_told_is_let_go() {
        let recent = Arc::new(Recent::to_tell());
        let mut last = recent.last();
        logging(&recent, || {
            tracing::info!("not a plugin's to tell");
            tracing::error!("one");
            tracing::warn!("two");
        });
        last.changed().await.unwrap();
        assert_eq!(*last.borrow_and_update(), 2);
        recent.forget_to(1);
        assert_eq!(messages(&recent), ["two"]);
    }
}
