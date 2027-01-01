//! Telling other plugins what a plugin did, the same way in every runtime.

use crate::events::{MEDIA_REMOVED, MediaRemoved, Payload};
use crate::{EmitEvent, MediaRemoveRequest, TitleRemoved, host::HostError, runtime};

/// Emits an event about one of `media_type`'s titles, if there's a host to
/// hear it. The work it tells of is done either way: a failure is logged.
pub async fn emit<P: Payload>(kind: &str, media_type: &str, item_id: &str, payload: &P) {
    emit_logged(&EmitEvent::of(kind, media_type, item_id, payload)).await;
}

/// Emits `event`, if there's a host to hear it; a failure is logged.
pub async fn emit_logged(event: &EmitEvent) {
    let Some(host) = runtime::host() else { return };
    unemitted(event, host.emit_event(event).await);
}

/// Logs `event` as not emitted, if `outcome` failed.
fn unemitted<T>(event: &EmitEvent, outcome: Result<T, HostError>) {
    let Err(e) = outcome else { return };
    let (kind, media_type, item_id) =
        (event.kind.as_str(), event.media_type.as_deref().unwrap_or(""), event.item_id.as_deref().unwrap_or(""));
    crate::log::warn!(kind = kind, media_type = media_type, item_id = item_id, error = e; "event not emitted");
}

/// The answer to `req` once `service` has removed `item_id`, which it called
/// `found`; `media.removed` is emitted beside it.
pub async fn removed(
    req: &MediaRemoveRequest,
    media_type: &str,
    item_id: &str,
    found: &str,
    service: &str,
) -> TitleRemoved {
    let title = req.title.clone().unwrap_or_else(|| found.to_owned());
    let event =
        MediaRemoved { title: title.clone(), part: None, delete_files: req.delete_files, reason: req.reason.clone() };
    emit(MEDIA_REMOVED, media_type, item_id, &event).await;
    TitleRemoved {
        item_id: item_id.to_owned(),
        title,
        deleted_files: req.delete_files,
        message: Some(format!("Removed {found} from {service}")),
        ..Default::default()
    }
}

#[cfg(all(test, feature = "plugin"))]
mod tests {
    use super::*;

    #[test]
    fn an_event_not_emitted_is_logged_and_one_emitted_is_not() {
        let event = EmitEvent {
            kind: "download.completed".into(),
            media_type: Some("a-type".into()),
            item_id: Some("t1".into()),
            ..EmitEvent::default()
        };
        let logs = crate::testing::Logs::capture();
        unemitted(&event, Ok::<(), HostError>(()));
        unemitted::<()>(&event, Err(HostError::NoCaller));
        let logged = logs.text();
        assert_eq!(logged.matches("event not emitted").count(), 1, "{logged}");
        assert!(logged.contains("download.completed") && logged.contains("t1"), "{logged}");
    }
}
