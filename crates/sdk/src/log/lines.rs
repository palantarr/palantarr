//! What a Wasm plugin and its crates say through `tracing`, as the records
//! the host reads.

use std::fmt::Display;

use super::line;

/// What's said through `tracing` where nothing else takes it: each event at
/// info or above as [`line`] writes it, an error as a warning. In Wasm, a
/// plugin's own `tracing` calls and its crates' ([`tracing_lines`]).
struct Lines<W>(W);

impl<W: Fn(String) + Send + Sync + 'static> tracing::Subscriber for Lines<W> {
    fn enabled(&self, about: &tracing::Metadata<'_>) -> bool {
        about.is_event() && *about.level() <= tracing::Level::INFO
    }

    fn max_level_hint(&self) -> Option<tracing::level_filters::LevelFilter> {
        Some(tracing::level_filters::LevelFilter::INFO)
    }

    fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        tracing::span::Id::from_u64(1)
    }

    fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}
    fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}
    fn enter(&self, _: &tracing::span::Id) {}
    fn exit(&self, _: &tracing::span::Id) {}

    fn event(&self, event: &tracing::Event<'_>) {
        let mut said = Said::default();
        event.record(&mut said);
        let level = if *event.metadata().level() == tracing::Level::INFO { "info" } else { "warn" };
        let fields: Vec<(&str, &dyn Display)> = said.fields.iter().map(|(n, v)| (*n, v as &dyn Display)).collect();
        (self.0)(line(level, &said.message, &fields));
    }
}

/// An event's message and fields, as text.
#[derive(Default)]
struct Said {
    message: String,
    fields: Vec<(&'static str, String)>,
}

impl tracing::field::Visit for Said {
    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
        self.record_str(field, &format!("{value:?}"));
    }

    fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
        match field.name() {
            "message" => value.clone_into(&mut self.message),
            name => self.fields.push((name, value.to_owned())),
        }
    }
}

/// Has what a Wasm plugin says through `tracing` written as its other
/// records are ([`Lines`], on stderr).
#[cfg(not(feature = "plugin"))]
pub(crate) fn tracing_lines() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    // One set already is the plugin's own.
    ONCE.call_once(|| drop(tracing::subscriber::set_global_default(Lines(|l| eprintln!("{l}")))));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::log::{REDACTED, Record};

    #[test]
    fn in_wasm_what_is_said_through_tracing_is_lines_the_host_reads() {
        let said = std::sync::Arc::new(std::sync::Mutex::new(vec![]));
        let to = said.clone();
        tracing::subscriber::with_default(Lines(move |l| to.lock().unwrap().push(l)), || {
            let (file, e) = ("a.cbz", "the disk is full");
            tracing::warn!(%file, error = %e, tries = 3, api_key = "hunter2", "not kept: {file}");
            tracing::info_span!("scan").in_scope(|| tracing::info!("scanned"));
            tracing::error!(why = ?Some(1), "gone");
            tracing::debug!("not said");
        });
        let read: Vec<Record> = said.lock().unwrap().iter().map(|l| Record::read(l).expect("a record")).collect();
        let fields = |r: &Record| r.fields.iter().map(|(n, v)| format!("{n}={v}")).collect::<Vec<_>>().join(" ");
        let read: Vec<_> = read.iter().map(|r| (r.level.as_str(), r.message.as_str(), fields(r))).collect();
        assert_eq!(
            read,
            [
                ("warn", "not kept: a.cbz", format!("api_key={REDACTED} error=the disk is full file=a.cbz tries=3")),
                ("info", "scanned", String::new()),
                ("warn", "gone", "why=Some(1)".to_owned()),
            ]
        );
    }
}
