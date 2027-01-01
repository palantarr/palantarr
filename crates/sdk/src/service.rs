//! The services by name: the core's, which it asks for itself at
//! `POST /v1/capabilities/{service}` like any other, and the ones plugins
//! share, with typed payloads.

/// [`CalendarQuery`](crate::CalendarQuery) → dated events (releases, air dates).
pub const CALENDAR: &str = "calendar";
/// [`LibraryQuery`](crate::LibraryQuery) → what's in the library.
pub const LIBRARY: &str = "library";
/// [`SearchQuery`](crate::SearchQuery) → what could be added to it.
pub const SEARCH: &str = "search";
/// [`ItemRef`](crate::ItemRef) → [`RequestOutcome`](crate::RequestOutcome): add
/// something to it on a user's request.
pub const REQUEST: &str = "request";
/// `[ItemRef]` → `[ItemStatus]`: where requests stand. Asked of
/// whoever offers [`REQUEST`].
pub const REQUEST_STATUS: &str = "request.status";
/// `{}` → `[`[`FromPlugin`](crate::FromPlugin)`<`[`ItemRef`](crate::ItemRef)`>]`:
/// what the calling user asked for and wasn't declined, each by the plugin
/// that has it. Offered by who takes users' requests; a device keeps
/// offline what its user asked for by it.
pub const REQUESTED: &str = "requested";
/// [`ItemRef`](crate::ItemRef) → the item (as the library or search would
/// give it), or null if the plugin doesn't know it. The server uses it to
/// check a request against the policies.
pub const LOOKUP: &str = "lookup";
/// What a manager of titles answers: their calendar, library, search,
/// requests and lookup.
pub const TITLES: [&str; 5] = [CALENDAR, LIBRARY, SEARCH, REQUEST, LOOKUP];
/// What a source of titles to fetch answers, without a calendar: what it
/// holds, search, lookup and requests.
pub const SOURCE: [&str; 4] = [LIBRARY, SEARCH, LOOKUP, REQUEST];
/// [`PolicyQuery`](crate::PolicyQuery) → which items a user may see. Every
/// merged answer for a user passes through the policies offered for its
/// items' media types; an item any of them refuses is dropped, and a
/// policy that can't answer hides everything of the types it covers.
pub const POLICY: &str = "policy";
/// [`ArtworkResolveRequest`](crate::ArtworkResolveRequest) → artwork by
/// `external_ids`; images stream from `GET /v1/images/{ref}`.
pub const ARTWORK: &str = "artwork";
/// `GET /v1/assets/{media_type}/{id}` + `GET /v1/asset/{asset_id}`: lists
/// downloadable files & sidecars for an item and streams their bytes.
pub const ASSETS: &str = "assets";

// --- Shared by plugins ---
// The services plugins offer each other, by the payloads in this crate.

/// A release fetched by a download client.
pub const DOWNLOAD_SUBMIT: &str = "download.submit";
/// A download taken off its client.
pub const DOWNLOAD_REMOVE: &str = "download.remove";
/// A finished download filed into a library.
pub const DOWNLOAD_IMPORT: &str = "download.import";
/// An import in doubt, for someone to decide.
pub const DOWNLOAD_REVIEW: &str = "download.review";
/// Releases an indexer finds.
pub const INDEXER_SEARCH: &str = "indexer.search";
/// The parts of a title that may be asked for by themselves
/// ([`ItemRef`](crate::ItemRef) → [`RequestParts`](crate::RequestParts)),
/// offered beside [`REQUEST`] by a plugin that takes a request's `parts`:
/// one that doesn't offer it is asked for whole titles only.
pub const REQUEST_PARTS: &str = "request.parts";
/// A title taken out of a library.
pub const MEDIA_REMOVE: &str = "media.remove";
/// A library's files read in.
pub const LIBRARY_IMPORT: &str = "library.import";
/// Which titles files are.
pub const IDENTIFY: &str = "identify";
/// What a service knows files to be, by their names and hashes.
pub const IDENTIFY_HINTS: &str = "identify.hints";
/// What kind of file each one is ([`crate::FileTags`]), whatever it's of.
pub const FILE_TAGS: &str = "file.tags";
/// How far people got through titles.
pub const PROGRESS: &str = "progress";
/// Record how far a user got through a title ([`crate::ProgressUpdate`]).
pub const PROGRESS_WRITE: &str = "progress.write";
/// Titles a catalogue finds.
pub const CATALOGUE_SEARCH: &str = "catalogue.search";
/// One title from a catalogue, by its id.
pub const CATALOGUE_LOOKUP: &str = "catalogue.lookup";
/// The titles a catalogue knows by a tag (a director, a studio).
pub const CATALOGUE_TAGGED: &str = "catalogue.tagged";
/// A library handed over, title by title.
pub const CATALOGUE_EXPORT: &str = "catalogue.export";
/// Files written beside titles.
pub const SIDECAR_WRITE: &str = "sidecar.write";
/// Tiles for the dashboard.
pub const DASHBOARD_TILES: &str = "dashboard.tiles";
/// What's being fetched.
pub const QUEUE: &str = "queue";
/// What was done.
pub const HISTORY: &str = "history";
/// Lists of titles to discover, the same for whoever asks or the asking
/// user's own.
pub const DISCOVER: &str = "discover";
/// The lists drawn from what the plugin's one upstream account did ("because
/// you watched"), asked and answered as [`DISCOVER`], and always offered as
/// [`personal`](crate::OfferedCapability::personal).
pub const DISCOVER_PERSONAL: &str = "discover.personal";
/// A problem with a title, reported.
pub const PROBLEM_REPORT: &str = "problem.report";
/// What a device keeps offline, its files included: read from the server
/// ([`KeptOffline`](crate::KeptOffline), `GET /api/v1/kept` on the plugin
/// port), which no plugin offers.
pub const KEPT_FILES: &str = "kept.files";
/// Storage of users' own ([`StorageKinds`](crate::StorageKinds)): the kinds
/// a user may link, which the server then reaches at `/v1/own-storage` to
/// keep copies of what's theirs in.
pub const OWN_STORAGE: &str = "own-storage";
/// Releases judged under a quality profile.
pub const RELEASE_SCORE: &str = "release.score";
