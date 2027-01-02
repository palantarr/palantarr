//! What a `tracing` event says, as text.

use tracing::field::{Field, Visit};

/// An event's message and fields, as text. One with both a `message` field
/// and words of its own says both, as `words: field`.
#[derive(Default)]
pub(super) struct Said {
    pub message: String,
    pub fields: Vec<(&'static str, String)>,
}

impl Visit for Said {
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        self.record_str(field, &format!("{value:?}"));
    }

    fn record_str(&mut self, field: &Field, value: &str) {
        match field.name() {
            "message" if self.message.is_empty() => value.clone_into(&mut self.message),
            "message" => {
                self.message.push_str(": ");
                self.message.push_str(value);
            }
            name => self.fields.push((name, value.to_owned())),
        }
    }
}
