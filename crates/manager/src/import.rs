//! Taking on another manager's library (`library.import`).

use palantarr_sdk::{
    BrokerRequest,
    runtime::{self, PluginError},
    service,
};
use serde_json::Value;

use crate::{Collection, History, Judge, Title, unchanged};

/// A title a manager can take on from another's library
/// ([`Collection::import`]).
pub trait Importable: Title + PartialEq {
    /// What making a record needs besides the title (a manager's settings).
    type Context;
    /// The media type its profiles are for.
    const MEDIA_TYPE: &'static str;
    /// What its titles are called, many of them (e.g. "films").
    const WHAT: &'static str;
    /// Its id for an exported title not kept here yet, as `cx` files it.
    fn import_id(t: &palantarr_sdk::ExportedTitle, cx: &Self::Context) -> String;
    /// The record for `t` as `id`, keeping what `existing` has that `t`
    /// doesn't say. [`unchanged`] from `existing` when nothing changed.
    fn imported(t: palantarr_sdk::ExportedTitle, existing: Option<&Self>, id: String, cx: &Self::Context) -> Self;
    /// Its profile's id.
    fn profile(&self) -> &str;
    /// The quality of the file it has, if any: whether it meets the
    /// profile's cutoff is asked.
    fn on_hand(&self) -> Option<&str> {
        None
    }
    /// With `profile`, and whether what's on hand meets its cutoff.
    fn judged(self, profile: String, cutoff_met: bool) -> Self;
    /// Its parts (a series' episodes), and how many of them are on disk.
    fn parts(&self) -> (usize, usize) {
        (0, 0)
    }
}

impl<T: Importable> Collection<T> {
    /// `library.import` (or the app's `POST import`), for someone who
    /// manages plugins: as `payload` asks (none, the defaults), the titles
    /// another manager exports taken on ([`Self::import_from`]).
    pub async fn import_asked(
        &self,
        history: &History,
        payload: Option<Value>,
        cx: &T::Context,
    ) -> Result<Value, PluginError> {
        runtime::require("manage_plugins")?;
        let req: palantarr_sdk::LibraryImportRequest = match payload {
            Some(v) if !v.is_null() => serde_json::from_value(v)
                .map_err(|e| PluginError::BadRequest(format!("invalid import payload: {e}")))?,
            _ => Default::default(),
        };
        let host = runtime::host()
            .ok_or_else(|| PluginError::Upstream("not connected to a server to import through".into()))?;
        let report = self.import_from(&host, history, &req, cx).await?;
        serde_json::to_value(report).map_err(|e| PluginError::Upstream(e.to_string()))
    }

    /// Takes on the titles another manager exports (`catalogue.export`,
    /// through `host`'s broker), as [`Self::import`] does; the manager is
    /// never called itself.
    pub async fn import_from(
        &self,
        host: &runtime::Host,
        history: &History,
        req: &palantarr_sdk::LibraryImportRequest,
        cx: &T::Context,
    ) -> Result<palantarr_sdk::LibraryImportReport, PluginError> {
        let (from, export) = fetch_export(host, T::MEDIA_TYPE, req.from.as_deref(), T::WHAT).await?;
        self.import(history, req, &from, export, cx).await
    }

    /// Takes on `export`'s titles from `from` (`library.import`): each
    /// matched to one kept here by id or external ids, its profile the
    /// request's mapping, else the one the quality plugin finds by its name
    /// there ([`Judge::cutoff`]), else the request's default, else the
    /// media type's. A dry run keeps nothing.
    pub async fn import(
        &self,
        history: &History,
        req: &palantarr_sdk::LibraryImportRequest,
        from: &str,
        export: palantarr_sdk::CatalogueExport,
        cx: &T::Context,
    ) -> Result<palantarr_sdk::LibraryImportReport, PluginError> {
        use palantarr_sdk::{ImportAction, ImportedTitle, LibraryImportReport};
        let fallback = req.default_profile.as_deref().map(str::trim).filter(|s| !s.is_empty());
        let mut judge = Judge::new(T::MEDIA_TYPE);
        let kept = self.list().await?;
        let mut report = LibraryImportReport {
            dry_run: req.dry_run,
            from: from.to_owned(),
            total: export.titles.len(),
            ..Default::default()
        };
        for t in export.titles {
            if t.title.trim().is_empty() {
                report.skipped += 1;
                continue;
            }
            let id = T::import_id(&t, cx);
            let existing = kept.iter().find(|k| k.is(&id, &t.external_ids));
            let named = match t.profile.as_deref().and_then(|name| req.profile_map.get(name.trim())) {
                Some(mapped) => Some(mapped.clone()),
                None => t.profile.clone(),
            };
            let rec = T::imported(t, existing, existing.map_or(id, |e| e.key().to_owned()), cx);
            let (profile, met) = judge.cutoff_or(named.as_deref(), fallback, rec.on_hand()).await?;
            let rec = rec.judged(profile, met);
            let action = match existing {
                None => ImportAction::Created,
                Some(e) if unchanged(e, &rec) => ImportAction::Unchanged,
                Some(_) => ImportAction::Updated,
            };
            match action {
                ImportAction::Created => report.created += 1,
                ImportAction::Updated => report.updated += 1,
                ImportAction::Unchanged => report.unchanged += 1,
            }
            let (parts, parts_on_disk) = rec.parts();
            report.titles.push(ImportedTitle {
                id: rec.key().to_owned(),
                title: rec.to_item().title,
                action,
                profile: rec.profile().to_owned(),
                parts,
                parts_on_disk,
            });
            if !req.dry_run && action != ImportAction::Unchanged {
                self.put(&rec.touched()).await?;
            }
        }
        if !req.dry_run && report.created + report.updated > 0 {
            let said = format!("{} created, {} updated", report.created, report.updated);
            history.append("imported", &format!("Import from {from}"), None, Some(said)).await;
        }
        Ok(report)
    }
}

/// The library another manager exports for `media_type` (`catalogue.export`),
/// with the plugin it came from: `from`, or the one plugin exporting `what`
/// (e.g. "films").
pub async fn fetch_export(
    host: &runtime::Host,
    media_type: &str,
    from: Option<&str>,
    what: &str,
) -> Result<(String, palantarr_sdk::CatalogueExport), PluginError> {
    let payload = serde_json::to_value(palantarr_sdk::CatalogueExportRequest { media_type: Some(media_type.into()) })
        .map_err(|e| PluginError::Upstream(e.to_string()))?;
    let resp = host
        .call_capability(
            &BrokerRequest::new(service::CATALOGUE_EXPORT).plugin(from).media_type(media_type).payload(payload),
        )
        .await
        .map_err(|e| PluginError::Upstream(format!("asking for a library to import: {e}")))?;
    let mut answers = resp.answers;
    if answers.len() > 1 {
        let names: Vec<&str> = answers.iter().map(|a| a.plugin.as_str()).collect();
        return Err(PluginError::BadRequest(format!(
            "several plugins export {what} ({}): name one in `from`",
            names.join(", ")
        )));
    }
    let Some(answer) = answers.pop() else {
        return Err(match (resp.failures.is_empty(), from) {
            (false, _) => PluginError::Upstream(crate::joined(&resp.failures)),
            (true, Some(from)) => PluginError::BadRequest(format!("{from} doesn't export {what}")),
            (true, None) => PluginError::BadRequest(format!("no plugin exports {what}")),
        });
    };
    let export = serde_json::from_value(answer.payload)
        .map_err(|e| PluginError::Upstream(format!("{} answered with something else: {e}", answer.plugin)))?;
    Ok((answer.plugin, export))
}
