//! Requests: adding a book (or importing it, on Chaptarr) and searching for
//! it, and what has become of those asked for.

use palantarr_arr_client::prelude::*;

use crate::{
    Config, Readarr,
    format::{Flavour, Format},
};

#[async_trait]
impl Requests for Readarr {
    async fn request(&self, c: &Config, r: ItemRef) -> Result<RequestOutcome, PluginError> {
        let (format, book_id, author_id) = parse_ref(&r, c.held)?;
        let name = c.flavour.name();
        // Already there in this format: say where it stands.
        let (have, _) = self.books(c, Some(format)).await?;
        if let Some(b) = have.iter().find(|b| b.foreign_book_id == book_id && b.format_in(c.held) == Some(format)) {
            let message =
                Some(if b.available() { format!("Already in {name}") } else { format!("Already wanted in {name}") });
            return Ok(RequestOutcome { status: b.status(), message });
        }
        let scope = [("mediaType", format.upstream().to_owned())];
        let profiles: Vec<Named> = self.client(c).get_json("qualityprofile", &scope).await?;
        let metadata: Vec<Named> = self.client(c).get_json("metadataprofile", &scope).await?;
        let folders: Vec<Named> = self.client(c).get_json("rootfolder", &scope).await?;
        let profile = pick(name, &profiles, c.get(&format.setting("QualityProfile")), "quality profile")?;
        let metadata = pick(name, &metadata, c.get("metadataProfile"), "metadata profile")?;
        let folder = pick(name, &folders, c.get(&format.setting("RootFolder")), "root folder")?;
        match c.flavour {
            Flavour::Readarr => {
                // The work as Readarr's metadata source has it, editions and all.
                let found: Vec<Value> =
                    self.client(c).get_json("book/lookup", &[("term", format!("work:{book_id}"))]).await?;
                let found = found
                    .into_iter()
                    .find(|b| {
                        b["foreignBookId"].as_str() == Some(book_id.as_str())
                            && b["author"]["foreignAuthorId"].as_str() == Some(author_id.as_str())
                    })
                    .ok_or_else(|| PluginError::Upstream(format!("Readarr's lookup doesn't find work {book_id}")))?;
                self.client(c).post_empty("book", &add_body(found, profile, metadata, folder)?).await?;
            }
            Flavour::Chaptarr => {
                let body = import_body(format, &book_id, &author_id, profile, metadata, folder);
                self.client(c).post_empty("book/import", &body).await?;
            }
        }
        palantarr_sdk::log::info!(book = book_id, format = format.upstream(); "added to {name}");
        Ok(RequestOutcome { status: RequestStatus::Approved, message: Some(format!("Added to {name}; searching")) })
    }

    async fn request_status(&self, c: &Config, items: Vec<ItemRef>) -> Result<Vec<ItemStatus>, PluginError> {
        let (books, _) = self.books(c, None).await?;
        Ok(items
            .into_iter()
            .filter_map(|item| {
                let (format, book_id, _) = parse_ref(&item, c.held).ok()?;
                let b = books.iter().find(|b| b.foreign_book_id == book_id && b.format_in(c.held) == Some(format))?;
                Some(ItemStatus { status: b.status(), item, ..Default::default() })
            })
            .collect())
    }
}

/// A request's format and ids, `(format, foreignBookId, foreignAuthorId)`,
/// for a format this instance holds.
pub(crate) fn parse_ref(r: &ItemRef, held: &[Format]) -> Result<(Format, String, String), PluginError> {
    let format = Format::from_media_type(&r.media_type).filter(|f| held.contains(f)).ok_or_else(|| {
        let has: Vec<&str> = held.iter().map(|f| f.media_type()).collect();
        PluginError::BadRequest(format!("this instance has {}, not {}", has.join(" and "), r.media_type))
    })?;
    match r.item_id.split_once('|') {
        Some((book, author)) if !book.is_empty() && !author.is_empty() => {
            Ok((format, book.to_owned(), author.to_owned()))
        }
        _ => Err(PluginError::BadRequest(format!("{} is not a book id", r.item_id))),
    }
}

/// What Readarr's add takes: the work as its lookup found it, monitored and
/// searched for, with exactly one edition monitored (the one the lookup
/// chose, else its first), under the author's profiles and folder. The
/// author is added unmonitored, so only this book is wanted.
pub(crate) fn add_body(
    mut found: Value,
    profile: &Named,
    metadata: &Named,
    folder: &Named,
) -> Result<Value, PluginError> {
    let editions = found["editions"].as_array_mut().filter(|e| !e.is_empty()).ok_or_else(|| {
        PluginError::Upstream("Readarr's lookup gave the book no editions: its metadata source may be down".into())
    })?;
    let chosen = editions.iter().position(|e| e["monitored"] == true).unwrap_or(0);
    for (i, e) in editions.iter_mut().enumerate() {
        e["monitored"] = json!(i == chosen);
    }
    found["id"] = json!(0);
    found["monitored"] = json!(true);
    found["addOptions"] = json!({ "addType": "manual", "searchForNewBook": true });
    let author =
        found["author"].as_object_mut().ok_or_else(|| PluginError::Upstream("the lookup gave no author".into()))?;
    author.insert("qualityProfileId".into(), json!(profile.id));
    author.insert("metadataProfileId".into(), json!(metadata.id));
    author.insert("rootFolderPath".into(), json!(folder.path));
    author.insert("monitored".into(), json!(false));
    author.insert("addOptions".into(), json!({ "monitor": "none", "searchForMissingBooks": false }));
    Ok(found)
}

/// What Chaptarr's import takes: the book in `format` only. `monitor: none`
/// leaves the author's others alone (Chaptarr wants a string, not a flag,
/// in `monitorExisting`, so it's left out).
fn import_body(
    format: Format,
    book_id: &str,
    author_id: &str,
    profile: &Named,
    metadata: &Named,
    folder: &Named,
) -> Value {
    let ebook = format == Format::Ebook;
    json!({
        "foreignBookId": book_id,
        "foreignAuthorId": author_id,
        "mediaType": format.upstream(),
        "rootFolder": folder.path,
        "qualityProfileId": profile.id,
        "metadataProfileId": metadata.id,
        "authorMonitoring": {
            "monitor": "none",
            "monitorFuture": false,
            "ebookMonitored": ebook,
            "audiobookMonitored": !ebook,
            "searchForMissing": true,
        },
    })
}
