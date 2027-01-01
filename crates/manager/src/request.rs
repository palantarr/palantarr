//! Requests: a title asked for, opened, and where it stands.

use palantarr_sdk::{CatalogueTitle, DocFilter, DocQuery, runtime::PluginError};
use serde::Deserialize;
use serde_json::Value;

use crate::{Collection, Described, History, Title, catalogue_lookup};

/// A title a request can ask for, by its own id or another's (a
/// catalogue's), which it keeps; monitored or not.
pub trait Requestable: Title {
    /// What it is.
    fn about(&self) -> &Described;
    fn about_mut(&mut self) -> &mut Described;
    /// The ids requests asked for it by, besides its own.
    fn asked_as(&self) -> &[String];
    fn asked_as_mut(&mut self) -> &mut Vec<String>;
    /// The field of its record those are kept in.
    const ASKED_AS_FIELD: &'static str = "asked_as";
    /// Whether its manager looks out for it: searches for it while it's
    /// wanted, or below its profile's cutoff.
    fn monitored(&self) -> bool;
    /// Has its manager look out for it (`on`) or not.
    fn monitor(&mut self, on: bool);

    /// Whether `id` names it: its own, or one a request asked for it by.
    fn answers_to(&self, id: &str) -> bool {
        self.key() == id || self.asked_as().iter().any(|a| a == id)
    }
}

/// A request for a title, opened ([`Collection::open_request`]).
#[derive(Clone, Debug)]
pub struct Opened<T> {
    /// The id it asked by.
    pub asked: String,
    /// The title kept for it: by that id, or by the catalogue's ids for it.
    pub kept: Option<T>,
    /// What the catalogue says of it.
    pub looked_up: Option<CatalogueTitle>,
    /// Why the catalogue couldn't be asked, if it couldn't.
    pub lookup_failed: Option<String>,
    /// What it is: the catalogue's word over what was kept.
    pub about: Described,
    /// Its id, once coined ([`Collection::coin`]).
    id: String,
}

impl<T: Requestable> Opened<T> {
    /// Its id: the kept title's, else the one coined ([`Collection::coin`]).
    pub fn id(&self) -> String {
        self.kept.as_ref().map_or_else(|| self.id.clone(), |k| k.key().to_owned())
    }

    /// The ids it's asked for by: the kept title's, and the one asked
    /// unless it's its own.
    pub fn asked_as(&self) -> Vec<String> {
        let mut asked_as = self.kept.as_ref().map(|k| k.asked_as().to_vec()).unwrap_or_default();
        if self.asked != self.id() && !asked_as.contains(&self.asked) {
            asked_as.push(self.asked.clone());
        }
        asked_as
    }

    /// Records in `history` why the catalogue couldn't be asked about it, if
    /// it couldn't.
    async fn say_why_unlooked(&self, history: &History) {
        if let Some(why) = &self.lookup_failed {
            history.lookup_failed(&self.about.title, &self.asked, why).await;
        }
    }
}

/// What opening a request comes to.
#[derive(Clone, Debug)]
pub enum Opening<T> {
    /// It's kept whole already: the answer.
    Done(palantarr_sdk::RequestOutcome),
    /// It's to be fetched.
    Open(Box<Opened<T>>),
}

impl<T: Requestable> Collection<T> {
    /// The title `id` names: its own id, or one a request asked for it by.
    pub async fn named(&self, id: &str) -> Result<Option<T>, PluginError> {
        self.first(DocQuery::default().or(DocFilter::eq(T::KEY_FIELD, id)).or(DocFilter::has(T::ASKED_AS_FIELD, id)))
            .await
    }

    /// Opens a request for one of `media_type`'s titles: the title it
    /// names, else the one the catalogue's ids for it name, else the one
    /// kept without ids that its title names ([`Self::unnamed_as`]: the
    /// catalogue's, or with none from the catalogue the name it's asked
    /// by), with what the catalogue says of it. One kept and `whole` is
    /// done (and answers to the asked id from then on).
    pub async fn open_request(
        &self,
        media_type: &str,
        item: &palantarr_sdk::ItemRef,
        whole: impl Fn(&T) -> bool,
    ) -> Result<Opening<T>, PluginError> {
        self.open_request_as(media_type, item, whole, |kept, t| T::by_name(kept, &t.clone().into())).await
    }

    /// [`Self::open_request`] for a manager telling titles apart by more
    /// than their names (a platform, an edition): which of the titles kept
    /// without ids, if any, the catalogue's is, `pick` says, by its key.
    pub async fn open_request_as(
        &self,
        media_type: &str,
        item: &palantarr_sdk::ItemRef,
        whole: impl Fn(&T) -> bool,
        pick: impl Fn(&[T], &CatalogueTitle) -> Option<String>,
    ) -> Result<Opening<T>, PluginError> {
        if item.media_type != media_type {
            return Err(PluginError::BadRequest(format!("unsupported media_type {:?}", item.media_type)));
        }
        let asked = item.item_id.as_str();
        let named = self.named(asked).await?;
        if let Some(k) = named.as_ref().filter(|k| whole(k)) {
            return Ok(Opening::Done(already(k)));
        }
        let looked_up = catalogue_lookup(media_type, asked).await;
        let (lookup_failed, looked_up) = (looked_up.as_ref().err().cloned(), looked_up.ok().flatten());
        let kept = match (named, &looked_up) {
            (Some(k), _) => Some(k),
            (None, Some(t)) => match self.agreeing(&t.external_ids).await? {
                Some(k) => Some(k),
                None => self.unnamed_as(t, pick).await?,
            },
            // Nothing the catalogue says: the title is what it's asked by.
            (None, None) => {
                self.unnamed_as(&CatalogueTitle { title: asked.to_owned(), ..Default::default() }, pick).await?
            }
        };
        if let Some(k) = kept.clone().filter(|k| whole(k)) {
            return self.have_already(k, asked).await;
        }
        let about = Described::merged(asked, looked_up.as_ref(), kept.as_ref().map(|k| k.about().clone()));
        let (asked, id) = (asked.to_owned(), String::new());
        Ok(Opening::Open(Box::new(Opened { asked, kept, looked_up, lookup_failed, about, id })))
    }

    /// A request's `opening`, why the catalogue couldn't be asked said in
    /// `history`, and with the id a title not kept yet is `coined` from what
    /// it is. One kept by that id is it, though its name alone didn't tell
    /// (it's several's): done when `whole`, as [`Self::open_request`] has
    /// it, and never kept over.
    pub async fn coin(
        &self,
        history: &History,
        opening: Opening<T>,
        whole: impl Fn(&T) -> bool,
        coined: impl FnOnce(&mut Opened<T>) -> String,
    ) -> Result<Opening<T>, PluginError> {
        let Opening::Open(mut opened) = opening else { return Ok(opening) };
        opened.say_why_unlooked(history).await;
        opened.id = coined(&mut opened);
        if opened.kept.is_none()
            && let Some(k) = self.get(&opened.id).await?
        {
            if whole(&k) {
                return self.have_already(k, &opened.asked).await;
            }
            let ids = std::mem::take(&mut opened.about.external_ids);
            opened.about = Described::merged(&opened.asked, opened.looked_up.as_ref(), Some(k.about().clone()));
            opened.about.external_ids.extend(ids);
            opened.kept = Some(k);
        }
        Ok(Opening::Open(opened))
    }

    /// The answer to a request for `kept`, whole, which answers to `asked`
    /// from then on.
    async fn have_already(&self, mut kept: T, asked: &str) -> Result<Opening<T>, PluginError> {
        if !kept.answers_to(asked) {
            kept.asked_as_mut().push(asked.to_owned());
            self.put(&kept).await?;
        }
        Ok(Opening::Done(already(&kept)))
    }

    /// Has the title `payload`'s `id` names ([`Self::named`]) monitored, as
    /// its `monitored` says, or not; then `settle`s it (its standing, as
    /// that makes it) and keeps it. The title, as kept; one not kept, or a
    /// payload not saying which or whether, is refused.
    pub async fn monitor_asked(
        &self,
        payload: Option<Value>,
        settle: impl AsyncFnOnce(&mut T) -> Result<(), PluginError>,
    ) -> Result<T, PluginError> {
        #[derive(Deserialize)]
        struct Asked {
            id: String,
            monitored: bool,
        }
        let asked: Asked = serde_json::from_value(payload.unwrap_or_default())
            .map_err(|e| PluginError::BadRequest(format!("invalid monitor payload: {e}")))?;
        let Some(mut title) = self.named(asked.id.trim()).await? else {
            return Err(PluginError::BadRequest(format!("no title {:?}", asked.id)));
        };
        title.monitor(asked.monitored);
        settle(&mut title).await?;
        self.put(&title).await?;
        Ok(title)
    }

    /// `request.status`'s answer for `items` ([`request_statuses`]), each
    /// by the title it names, its record's `status`. A manager says what
    /// arrives itself ([`announce_arrived`](crate::announce_arrived)).
    pub async fn statuses(
        &self,
        items: Vec<palantarr_sdk::ItemRef>,
        status: impl Fn(&T) -> &str,
        done: &[&str],
    ) -> Result<Vec<palantarr_sdk::ItemStatus>, PluginError> {
        let kept = self.list().await?;
        let stand = request_statuses(items, |i| kept.iter().find(|k| k.answers_to(&i.item_id)).map(&status), done);
        Ok(stand.into_iter().map(|s| palantarr_sdk::ItemStatus { announces: true, ..s }).collect())
    }

    /// The title kept whose ids agree with `ids`.
    async fn agreeing(&self, ids: &std::collections::BTreeMap<String, String>) -> Result<Option<T>, PluginError> {
        let by = ids
            .iter()
            .map(|(scheme, id)| (format!("{}.{scheme}", T::EXTERNAL_IDS_FIELD), id))
            .filter(|(field, _)| palantarr_sdk::store_query::json_path(field).is_some())
            .fold(DocQuery::default(), |q, (field, id)| q.or(DocFilter::eq(&field, id.as_str())));
        if by.any.is_empty() {
            return Ok(None);
        }
        Ok(self
            .query(&by)
            .await?
            .into_iter()
            .find(|k| palantarr_titles::ids::agree(k.external_ids(), ids) == Some(true)))
    }

    /// The title kept without ids that `pick` takes for the catalogue's
    /// `t`, given `t`'s ids and year.
    async fn unnamed_as(
        &self,
        t: &CatalogueTitle,
        pick: impl Fn(&[T], &CatalogueTitle) -> Option<String>,
    ) -> Result<Option<T>, PluginError> {
        let kept = self.unnamed().await?;
        let Some(key) = pick(&kept, t) else { return Ok(None) };
        let Some(mut one) = kept.into_iter().find(|k| k.key() == key) else { return Ok(None) };
        let about = one.about_mut();
        about.external_ids.extend(t.external_ids.clone());
        about.year = about.year.or(t.year);
        Ok(Some(one))
    }
}

/// `request.status`'s answer for `items`: each as `held` reads it (the
/// status of the record kept for it), one of `done` available and one
/// downloading downloading; one not held is only requested.
pub fn request_statuses<'a>(
    items: Vec<palantarr_sdk::ItemRef>,
    held: impl Fn(&palantarr_sdk::ItemRef) -> Option<&'a str>,
    done: &[&str],
) -> Vec<palantarr_sdk::ItemStatus> {
    use palantarr_sdk::RequestStatus;
    items
        .into_iter()
        .map(|item| {
            let status = match held(&item) {
                Some(s) if done.contains(&s) => RequestStatus::Available,
                Some("downloading") => RequestStatus::Downloading,
                Some(_) => RequestStatus::Approved,
                None => RequestStatus::Requested,
            };
            let gone = held(&item) == Some(crate::MISSING);
            let message = gone.then(|| "Its file is gone from the library: ask for it again to fetch it.".to_owned());
            palantarr_sdk::ItemStatus { item, status, message, ..Default::default() }
        })
        .collect()
}

/// The quality profile a request asks for (its variant), else the one
/// `kept`; empty for the media type's default.
pub fn profile_asked(item: &palantarr_sdk::ItemRef, kept: Option<&str>) -> String {
    item.variant.as_deref().map(str::trim).filter(|v| !v.is_empty()).or(kept).unwrap_or_default().to_owned()
}

/// The answer to a request for `kept`, already whole.
fn already<T: Requestable>(kept: &T) -> palantarr_sdk::RequestOutcome {
    palantarr_sdk::RequestOutcome {
        status: palantarr_sdk::RequestStatus::Available,
        message: Some(format!("{} is already in the library.", kept.about().title)),
    }
}
