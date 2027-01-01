//! The events plugins have finished handling: one is answered before it's
//! handled, so an answer says nothing of the work. The runtime's span about
//! each (`plugin.event_handle`) closes when it is, and is heard here.

use std::{
    collections::HashMap,
    sync::{Mutex, OnceLock},
};

use tracing_subscriber::{Layer, layer::SubscriberExt, registry::LookupSpan};

/// How many plugins have handled an event, by the name of their threads and
/// its id: two servers' ids can be the same.
static HANDLED: Mutex<Option<HashMap<(String, String), usize>>> = Mutex::new(None);

struct Handled;

/// An event's id, as its span carries it.
struct EventId(String);

impl tracing::field::Visit for EventId {
    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
        if field.name() == "event_id" {
            self.0 = format!("{value:?}");
        }
    }
}

impl<S: tracing::Subscriber + for<'a> LookupSpan<'a>> Layer<S> for Handled {
    fn enabled(&self, about: &tracing::Metadata<'_>, _: tracing_subscriber::layer::Context<'_, S>) -> bool {
        about.name() == "plugin.event_handle"
    }

    fn on_new_span(
        &self,
        about: &tracing::span::Attributes<'_>,
        id: &tracing::Id,
        cx: tracing_subscriber::layer::Context<'_, S>,
    ) {
        let mut event = EventId(String::new());
        about.record(&mut event);
        if let Some(span) = cx.span(id) {
            span.extensions_mut().insert(event);
        }
    }

    fn on_close(&self, id: tracing::Id, cx: tracing_subscriber::layer::Context<'_, S>) {
        if let Some(span) = cx.span(&id)
            && let Some(event) = span.extensions().get::<EventId>()
        {
            let thread = std::thread::current().name().unwrap_or_default().to_owned();
            let mut handled = HANDLED.lock().unwrap();
            *handled.get_or_insert_default().entry((thread, event.0.clone())).or_default() += 1;
        }
    }
}

/// Hears events finish being handled, from here on.
pub fn hear() {
    static HEARD: OnceLock<()> = OnceLock::new();
    HEARD.get_or_init(|| {
        tracing::subscriber::set_global_default(tracing_subscriber::registry().with(Handled)).unwrap();
    });
}

/// Whether event `id` has been handled on `threads`, said once.
pub fn taken(threads: &str, id: &str) -> bool {
    let event = (threads.to_owned(), id.to_owned());
    HANDLED.lock().unwrap().as_mut().is_some_and(|seen| seen.remove(&event).is_some())
}

/// How many plugins have handled event `id`, of one server's.
pub fn times(id: &str) -> usize {
    HANDLED.lock().unwrap().iter().flatten().filter(|((_, event), _)| event == id).map(|(_, times)| times).sum()
}
