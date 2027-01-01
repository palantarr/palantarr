//! A manager's titles: what each is, and how search and lookups see them.

use palantarr_sdk::{CatalogueTitle, DocFilter, DocQuery, Item, events::MediaAvailable, runtime::PluginError};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{Collection, Keyed, arrived, catalogue_item, catalogue_lookup, catalogue_search};

/// At most this many of a title's other names are kept: the catalogue's
/// first, each once ([`Described::merged`]).
pub const ALIASES_KEPT: usize = 20;
/// At most this many of a title's other names are searched by, after its
/// title, while nothing found is taken ([`Described::other_names`]): an
/// indexer is asked a few more times, not once per name.
pub const OTHER_NAMES_SEARCHED: usize = 3;

/// A title a manager keeps, as search and item lookups see it.
pub trait Title: Keyed + Sized {
    fn to_item(&self) -> Item;
    fn external_ids(&self) -> &std::collections::BTreeMap<String, String>;
    /// Whether search says it's in the library.
    fn in_library(&self) -> bool;
    /// The fields of its record a search matches it by: its title, and
    /// anything else a search might name it by (its genres, its network),
    /// text or lists of text.
    const WORDS: &'static [&'static str];
    /// The field of its record its external ids are kept in: left out when
    /// it has none.
    const EXTERNAL_IDS_FIELD: &'static str = "external_ids";

    /// Whether this is the catalogue's title `id` (with `external_ids`).
    fn is(&self, id: &str, external_ids: &std::collections::BTreeMap<String, String>) -> bool {
        self.key() == id || external_ids.iter().any(|(k, v)| self.external_ids().get(k).is_some_and(|mine| mine == v))
    }

    /// Which of `kept`, each without ids, the catalogue's `item` is, by its
    /// key: the one its name and year say, and none of several.
    fn by_name(kept: &[Self], item: &Item) -> Option<String> {
        let is = |k: &&Self| {
            let ours = k.to_item();
            crate::Named { year: ours.year(), title: ours.title, ..Default::default() }.is(&item.title, item.year())
        };
        let mut named = kept.iter().filter(is).map(|k| k.key().to_owned());
        named.next().filter(|_| named.next().is_none())
    }
}

impl<T: Title> Collection<T> {
    /// A manager of `media_type`'s answer to `query`: the catalogue's
    /// titles, each in the library if one kept here is (by its ids, else
    /// as a request for it finds it: [`Title::by_name`]); with none, those
    /// kept here that a word of the query's matches.
    pub async fn search(
        &self,
        media_type: &str,
        query: &palantarr_sdk::SearchQuery,
    ) -> Result<Vec<palantarr_sdk::SearchResult>, PluginError> {
        use palantarr_sdk::SearchResult;
        let q = query.q.trim();
        if !query.wants_media(media_type) || q.is_empty() {
            return Ok(vec![]);
        }
        let found = catalogue_search(media_type, q, 25).await?;
        if !found.is_empty() {
            let kept = self.query(&Self::any_of(&found)).await?;
            let is = |t: &&T, item: &Item| t.is(&item.id, &item.external_ids);
            let unnamed = match found.iter().all(|i| kept.iter().any(|t| is(&t, i))) {
                true => vec![],
                false => self.unnamed().await?,
            };
            return Ok(found
                .into_iter()
                .map(|mut item| {
                    let mut ours: Vec<&T> = kept.iter().filter(|t| is(t, &item)).collect();
                    if ours.is_empty() {
                        let by_name = T::by_name(&unnamed, &item);
                        ours.extend(unnamed.iter().find(|t| by_name.as_deref() == Some(t.key())));
                    }
                    // As it's rated here, where it's kept: a file may say
                    // what the catalogue doesn't.
                    let rated = ours.iter().find_map(|t| t.to_item().content_rating);
                    item.content_rating = rated.or(item.content_rating);
                    SearchResult { item, in_library: ours.iter().any(|t| t.in_library()) }
                })
                .collect());
        }
        let words = T::WORDS.iter().fold(DocQuery::default(), |w, f| w.or(DocFilter::contains(f, q)));
        Ok(self
            .query(&words)
            .await?
            .iter()
            .map(|t| SearchResult { item: t.to_item(), in_library: t.in_library() })
            .collect())
    }

    /// Those kept without ids.
    pub(crate) async fn unnamed(&self) -> Result<Vec<T>, PluginError> {
        self.query(&DocQuery::default().or(DocFilter::eq(T::EXTERNAL_IDS_FIELD, Value::Null))).await
    }

    /// Those kept that may be one of `items`: by id, or by an external id
    /// of the same scheme.
    fn any_of(items: &[Item]) -> DocQuery {
        let mut schemes: std::collections::BTreeMap<&str, Vec<&str>> = Default::default();
        for (scheme, id) in items.iter().flat_map(|i| &i.external_ids) {
            schemes.entry(scheme).or_default().push(id);
        }
        let ids = DocFilter::one_of(T::KEY_FIELD, items.iter().map(|i| i.id.as_str()));
        schemes
            .into_iter()
            .map(|(scheme, ids)| (format!("{}.{scheme}", T::EXTERNAL_IDS_FIELD), ids))
            .filter(|(field, _)| palantarr_sdk::store_query::json_path(field).is_some())
            .fold(DocQuery::default().or(ids), |q, (field, ids)| q.or(DocFilter::one_of(&field, ids)))
    }

    /// A manager of `media_type`'s library, as `query` asks: everything
    /// kept, by title.
    pub async fn library(
        &self,
        media_type: &str,
        query: palantarr_sdk::LibraryQuery,
    ) -> Result<Vec<Item>, PluginError> {
        if !query.wants_media(media_type) {
            return Ok(vec![]);
        }
        // Sorted here: the store sorts all it has again for each page.
        let mut items = vec![];
        self.each(|t| items.push(t.to_item())).await?;
        items.sort_by_cached_key(|i| i.title.to_lowercase());
        Ok(items)
    }

    /// A manager of `media_type`'s answer for the `asked` type's title `id`:
    /// the one kept here, else the catalogue's.
    pub async fn item(&self, asked: &str, media_type: &str, id: &str) -> Result<Option<Item>, PluginError> {
        if asked != media_type {
            return Ok(None);
        }
        if let Some(kept) = self.get(id).await? {
            return Ok(Some(kept.to_item()));
        }
        let looked_up = catalogue_lookup(media_type, id).await.map_err(PluginError::Upstream)?;
        Ok(looked_up.and_then(|t| catalogue_item(t, media_type)))
    }
}

/// What a title is, as a manager keeps it: flattened into its record.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Described {
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub year: Option<i32>,
    /// `YYYY-MM-DD`, for the calendar.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub release_date: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overview: Option<String>,
    /// Its cover, beside its files: relative to the library, an image or
    /// a file holding its own ([`art`](crate::art)); none, the catalogue's
    /// is the core's to find.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub art: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub genres: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rating: Option<f64>,
    /// The youngest age it suits, as its catalogue says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_rating: Option<palantarr_sdk::ContentRating>,
    /// By scheme (`tmdb`, `imdb`, …), to tell one title from another.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub external_ids: std::collections::BTreeMap<String, String>,
    /// Its other names, as its catalogue gives them: a release may go by one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub aliases: Vec<palantarr_sdk::TitleAlias>,
    /// Its catalogue's tags, by prefix (`director`, `cast`): those of the
    /// catalogue's fields that are lists of names, kept so the library
    /// shows them without asking it again.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub catalogue_tags: std::collections::BTreeMap<String, Vec<String>>,
    /// Whether the catalogue answered a lookup of it (a request's, or a
    /// scan's by its ids: [`Self::detailed`]): a scan doesn't look it up
    /// again.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub looked_up: bool,
}

impl Described {
    /// Every name it goes by: its title, then its aliases.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        std::iter::once(self.title.as_str()).chain(self.aliases.iter().map(|a| a.title.as_str()))
    }

    /// The other names it's searched by: the first
    /// [`OTHER_NAMES_SEARCHED`] of its aliases that are other names: none
    /// blank, or its title or an earlier alias already.
    pub fn other_names(&self) -> Vec<&str> {
        distinct(&self.title, &self.aliases).take(OTHER_NAMES_SEARCHED).map(|a| a.title.as_str()).collect()
    }

    /// It as an item of `media_type` keyed `id`: its title, overview,
    /// cover (its [`art`](Self::art), streamed), link and ids, and its
    /// catalogue's tags, year, genres and rating as fields.
    pub fn item(&self, id: &str, media_type: &str) -> Item {
        let mut fields: std::collections::BTreeMap<String, Value> =
            self.catalogue_tags.iter().map(|(prefix, names)| (prefix.clone(), json!(names))).collect();
        if let Some(y) = self.year {
            fields.insert("year".into(), json!(y));
        }
        if !self.genres.is_empty() {
            fields.insert("genre".into(), json!(self.genres));
        }
        if let Some(r) = self.rating {
            fields.insert("rating".into(), json!(r));
        }
        Item {
            id: id.into(),
            media_type: media_type.into(),
            title: self.title.clone(),
            overview: self.overview.clone(),
            image: self.image(),
            link: self.link.clone(),
            external_ids: self.external_ids.clone(),
            aliases: self.aliases.clone(),
            content_rating: self.content_rating.clone(),
            fields,
            ..Default::default()
        }
    }

    /// Its cover's image reference, when it has art beside it.
    pub fn image(&self) -> Option<String> {
        self.art.as_deref().map(crate::art::reference)
    }

    /// The candidate it is, of `media_type`: what a file imported for it
    /// is asked to read as ([`weigh_import`](crate::weigh_import)).
    pub fn candidate(&self, media_type: &str) -> palantarr_sdk::Candidate {
        palantarr_sdk::Candidate {
            media_type: media_type.into(),
            title: self.title.clone(),
            year: self.year,
            external_ids: self.external_ids.clone(),
            ..Default::default()
        }
    }

    /// What the file found to be it says (`c`, its candidate, held to the
    /// catalogue): its ids, besides those it has, and its year where it
    /// has none.
    pub fn took(&mut self, c: &palantarr_sdk::Candidate) {
        for (scheme, id) in &c.external_ids {
            self.external_ids.entry(scheme.clone()).or_insert_with(|| id.clone());
        }
        self.year = self.year.or(c.year);
    }

    /// What names it: its title, year and ids, as a file found to be it
    /// is named ([`Named`](crate::Named)).
    pub fn named(&self) -> crate::Named {
        crate::Named { title: self.title.clone(), year: self.year, external_ids: self.external_ids.clone() }
    }

    /// `media.available` for it, arrived as `file` (relative to the
    /// library) of `quality` and `size_bytes`: what it is, besides.
    pub fn available(&self, file: &str, quality: Option<String>, size_bytes: Option<u64>) -> MediaAvailable {
        MediaAvailable {
            year: self.year,
            overview: self.overview.clone(),
            genres: self.genres.clone(),
            rating: self.rating,
            external_ids: self.external_ids.clone(),
            quality,
            size_bytes,
            ..arrived(&self.title, file)
        }
    }

    /// Announces it arrived as `file` in the library at `library_root`
    /// ([`available`](Self::available)): `media.available` for
    /// `media_type`'s title `id` ([`announce_arrived`](crate::announce_arrived)).
    pub async fn announce(
        &self,
        library_root: &str,
        media_type: &str,
        id: &str,
        file: &str,
        quality: Option<String>,
        size_bytes: Option<u64>,
    ) {
        crate::announce_arrived(library_root, media_type, id, self.available(file, quality, size_bytes)).await;
    }

    /// What another manager's exported title `t` says it is
    /// ([`Importable`](crate::Importable)), over what was `kept`: what `t` doesn't say is
    /// kept, and its ids are both's.
    pub fn exported(t: &palantarr_sdk::ExportedTitle, kept: Option<&Described>) -> Self {
        let kept = kept.cloned().unwrap_or_default();
        let mut external_ids = kept.external_ids;
        external_ids.extend(t.external_ids.clone());
        Described {
            title: t.title.clone(),
            year: t.year.or(kept.year),
            release_date: t.released.clone().or(kept.release_date),
            overview: t.overview.clone().or(kept.overview),
            art: kept.art,
            link: kept.link,
            genres: if t.genres.is_empty() { kept.genres } else { t.genres.clone() },
            rating: t.rating.or(kept.rating),
            content_rating: kept.content_rating,
            external_ids,
            aliases: kept.aliases,
            catalogue_tags: kept.catalogue_tags,
            looked_up: kept.looked_up,
        }
    }

    /// What the catalogue says of title `id` now (`looked_up`), over what
    /// was `kept`: its ids from both; with neither, its id for a title.
    pub fn merged(id: &str, looked_up: Option<&CatalogueTitle>, kept: Option<Described>) -> Self {
        let kept = kept.unwrap_or_default();
        let Some(t) = looked_up else {
            return Described { title: if kept.title.is_empty() { id.into() } else { kept.title.clone() }, ..kept };
        };
        let mut external_ids = kept.external_ids;
        external_ids.extend(t.external_ids.clone());
        let mut catalogue_tags = kept.catalogue_tags;
        catalogue_tags.extend(tags_of(&t.fields));
        Described {
            title: t.title.clone(),
            year: t.year.or(kept.year),
            release_date: t.release_date.clone().or(kept.release_date),
            overview: t.overview.clone().or(kept.overview),
            art: kept.art,
            link: t.link.clone().or(kept.link),
            genres: if t.genres.is_empty() { kept.genres } else { t.genres.clone() },
            rating: t.rating.or(kept.rating),
            content_rating: t.content_rating.clone().or(kept.content_rating),
            external_ids,
            aliases: match t.aliases.is_empty() {
                true => kept.aliases,
                false => distinct(&t.title, &t.aliases).take(ALIASES_KEPT).cloned().collect(),
            },
            catalogue_tags,
            looked_up: true,
        }
    }

    /// Whether a scan looks it up ([`Self::detailed`]): it has the
    /// catalogue's ids, and no lookup was answered.
    pub fn wants_details(&self) -> bool {
        !self.external_ids.is_empty() && !self.looked_up
    }

    /// What the catalogue's lookup of it (`looked_up`; none, it answered
    /// without it) adds, kept as a request's is: its tags, prefix by prefix
    /// the catalogue's ([`Self::merged`]); its other ids; and what it
    /// lacks (an overview, a date, a link, genres, ratings, other names).
    /// Its title and year stay its own. Marked [`Self::looked_up`].
    pub fn detailed(&mut self, looked_up: Option<&CatalogueTitle>) {
        self.looked_up = true;
        let Some(t) = looked_up else { return };
        self.catalogue_tags.extend(tags_of(&t.fields));
        for (scheme, id) in &t.external_ids {
            self.external_ids.entry(scheme.clone()).or_insert_with(|| id.clone());
        }
        self.overview = self.overview.take().or_else(|| t.overview.clone());
        self.release_date = self.release_date.take().or_else(|| t.release_date.clone());
        self.link = self.link.take().or_else(|| t.link.clone());
        self.rating = self.rating.or(t.rating);
        self.content_rating = self.content_rating.take().or_else(|| t.content_rating.clone());
        if self.genres.is_empty() {
            self.genres.clone_from(&t.genres);
        }
        if self.aliases.is_empty() {
            self.aliases = distinct(&self.title, &t.aliases).take(ALIASES_KEPT).cloned().collect();
        }
    }
}

/// `item` with its file at `path` (of `size`, from the release `from`
/// where that's known): in its files, and as fields.
pub fn with_file(item: &mut Item, path: Option<&str>, size: Option<u64>, from: Option<&palantarr_sdk::FileRelease>) {
    if let Some(p) = path {
        item.fields.insert("file_path".into(), json!(p));
        item.files.push(palantarr_sdk::ItemFile { release: from.cloned(), ..palantarr_sdk::ItemFile::new(p, size) });
    }
    if let Some(s) = size {
        item.fields.insert("size_bytes".into(), json!(s));
    }
}

/// A title's id, the same whichever way it comes in (a scan, a download,
/// a request, an import), so it's kept once: by the first of `by`'s
/// schemes it has an id in, after that scheme's prefix (`tmdb-949`); else
/// its title's slug (`fallback` for none), with its year where known.
pub fn title_id(
    ids: &std::collections::BTreeMap<String, String>,
    by: &[(&str, &str)],
    title: &str,
    year: Option<i32>,
    fallback: &str,
) -> String {
    by.iter().find_map(|(scheme, prefix)| ids.get(*scheme).map(|v| format!("{prefix}{v}"))).unwrap_or_else(|| {
        let slug = slug(title, 40, fallback);
        year.map_or(slug.clone(), |y| format!("{slug}-{y}"))
    })
}

/// `raw` as an id: lowercase letters, digits and dashes, at most `max`
/// long; `fallback` if nothing's left.
pub fn slug(raw: &str, max: usize, fallback: &str) -> String {
    let s: String =
        raw.to_ascii_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).take(max).collect();
    let trimmed = s.trim_matches('-');
    if trimmed.is_empty() { fallback.into() } else { trimmed.to_owned() }
}

/// The tags in a catalogue's `fields`: each that's a list of names, none
/// empty.
fn tags_of(fields: &std::collections::BTreeMap<String, Value>) -> impl Iterator<Item = (String, Vec<String>)> + '_ {
    fields.iter().filter_map(|(prefix, value)| {
        let names: Vec<String> =
            value.as_array()?.iter().map(|v| v.as_str().map(str::to_owned)).collect::<Option<_>>()?;
        (!names.is_empty()).then(|| (prefix.clone(), names))
    })
}

/// Those of `aliases` that are other names than `title`: none blank, or
/// `title` or an earlier alias already ([`same_title`](palantarr_titles::same_title)).
fn distinct<'a>(
    title: &'a str,
    aliases: &'a [palantarr_sdk::TitleAlias],
) -> impl Iterator<Item = &'a palantarr_sdk::TitleAlias> {
    aliases.iter().enumerate().filter_map(move |(i, alias)| {
        let named = |n: &str| palantarr_titles::same_title(n, &alias.title);
        let blank = palantarr_titles::key(&alias.title).is_empty();
        let again = named(title) || aliases[..i].iter().any(|a| named(&a.title));
        (!blank && !again).then_some(alias)
    })
}
