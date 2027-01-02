# Contract reference

Part of the [documentation](../../README.md). Every type in the plugin
contract, generated from `crates/sdk` (`tests/reference.rs`): what the
endpoints in [the contract](contract.md) send and receive, as JSON. A
field that isn't required may be left out.

Don't edit this page: change the types, then run
`PALANTARR_UPDATE_REFERENCE=1 cargo test -p palantarr-sdk --features schema --test reference`.

[AndroidApp](#androidapp) · [AppRequest](#apprequest) · [ArgPart](#argpart) · [ArgTemplate](#argtemplate) · [ArrivedFile](#arrivedfile) · [Artwork](#artwork) · [ArtworkLookup](#artworklookup) · [ArtworkMatch](#artworkmatch) · [ArtworkResolveRequest](#artworkresolverequest) · [ArtworkRole](#artworkrole) · [AssetParts](#assetparts) · [AssetRole](#assetrole) · [AssetsResponse](#assetsresponse) · [BringDoc](#bringdoc) · [BringForward](#bringforward) · [BringRecords](#bringrecords) · [BrokerAnswer](#brokeranswer) · [BrokerRequest](#brokerrequest) · [BrokerResponse](#brokerresponse) · [BroughtDoc](#broughtdoc) · [BrowseValue](#browsevalue) · [BrowseValues](#browsevalues) · [CalendarEntry](#calendarentry) · [CalendarEntryFromPlugin](#calendarentryfromplugin) · [CalendarQuery](#calendarquery) · [Candidate](#candidate) · [CarriedIndex](#carriedindex) · [CatalogueExport](#catalogueexport) · [CatalogueExportRequest](#catalogueexportrequest) · [CatalogueLookup](#cataloguelookup) · [CatalogueLookupRequest](#cataloguelookuprequest) · [CatalogueResults](#catalogueresults) · [CatalogueSearchRequest](#cataloguesearchrequest) · [CatalogueTaggedRequest](#cataloguetaggedrequest) · [CatalogueTitle](#cataloguetitle) · [CellFrom](#cellfrom) · [CheckOutcome](#checkoutcome) · [Choice](#choice) · [ChoiceGroup](#choicegroup) · [ContentRating](#contentrating) · [DashboardTile](#dashboardtile) · [DashboardTiles](#dashboardtiles) · [DashboardTilesRequest](#dashboardtilesrequest) · [Dataset](#dataset) · [DatasetRows](#datasetrows) · [DiscoverItem](#discoveritem) · [DiscoverList](#discoverlist) · [DiscoverRequest](#discoverrequest) · [Discovered](#discovered) · [DispatchMode](#dispatchmode) · [Doc](#doc) · [DocFilter](#docfilter) · [DocPage](#docpage) · [DocQuery](#docquery) · [DocSection](#docsection) · [DocSort](#docsort) · [DoctorCheck](#doctorcheck) · [DoctorLine](#doctorline) · [DoctorReport](#doctorreport) · [Download](#download) · [DownloadImported](#downloadimported) · [DownloadQueue](#downloadqueue) · [DownloadRemoveRequest](#downloadremoverequest) · [DownloadReview](#downloadreview) · [DownloadSubmitRequest](#downloadsubmitrequest) · [EmitEvent](#emitevent) · [ErrorBody](#errorbody) · [Evidence](#evidence) · [ExpectedSigner](#expectedsigner) · [ExportedFile](#exportedfile) · [ExportedPart](#exportedpart) · [ExportedTitle](#exportedtitle) · [Failure](#failure) · [FailureKind](#failurekind) · [Field](#field) · [FieldKind](#fieldkind) · [FieldOption](#fieldoption) · [FileRelease](#filerelease) · [FileSet](#fileset) · [FileTag](#filetag) · [FileTags](#filetags) · [FileTagsRequest](#filetagsrequest) · [Fill](#fill) · [FillContent](#fillcontent) · [FillContext](#fillcontext) · [FillData](#filldata) · [FillKind](#fillkind) · [FilterOp](#filterop) · [Fit](#fit) · [FollowAvailable](#followavailable) · [FollowTitled](#followtitled) · [FromPlayer](#fromplayer) · [FrontendViewRef](#frontendviewref) · [FrontendWidgetRef](#frontendwidgetref) · [GroupEntry](#groupentry) · [HistoryEntry](#historyentry) · [HistoryPage](#historypage) · [HistoryRequest](#historyrequest) · [HostInstallRequest](#hostinstallrequest) · [HostMode](#hostmode) · [HostStatus](#hoststatus) · [HostedPlugin](#hostedplugin) · [Identified](#identified) · [IdentifiedItem](#identifieditem) · [IdentifyCase](#identifycase) · [IdentifyClaim](#identifyclaim) · [IdentifyHint](#identifyhint) · [IdentifyHints](#identifyhints) · [IdentifyItem](#identifyitem) · [IdentifyRequest](#identifyrequest) · [ImageSize](#imagesize) · [ImportAction](#importaction) · [ImportedTitle](#importedtitle) · [IndexerSearchRequest](#indexersearchrequest) · [IndexerSearchResponse](#indexersearchresponse) · [InstallKind](#installkind) · [InstallSource](#installsource) · [IntentExtra](#intentextra) · [IntentTemplate](#intenttemplate) · [Item](#item) · [ItemFile](#itemfile) · [ItemFromPlugin](#itemfromplugin) · [ItemPart](#itempart) · [ItemRef](#itemref) · [ItemSource](#itemsource) · [ItemStatus](#itemstatus) · [JobOutcome](#joboutcome) · [KeepRules](#keeprules) · [Kept](#kept) · [KeptOffline](#keptoffline) · [Launch](#launch) · [LaunchRequest](#launchrequest) · [LaunchState](#launchstate) · [LibraryCount](#librarycount) · [LibraryFacets](#libraryfacets) · [LibraryImportReport](#libraryimportreport) · [LibraryImportRequest](#libraryimportrequest) · [LibraryPage](#librarypage) · [LibraryQuery](#libraryquery) · [LibraryRow](#libraryrow) · [LibrarySummary](#librarysummary) · [ListItem](#listitem) · [ListedItem](#listeditem) · [LivePlugin](#liveplugin) · [LlmAnswer](#llmanswer) · [LlmRequest](#llmrequest) · [Logged](#logged) · [ManagedBy](#managedby) · [Manifest](#manifest) · [Me](#me) · [MediaAsset](#mediaasset) · [MediaAvailable](#mediaavailable) · [MediaRemoveRequest](#mediaremoverequest) · [MediaRemoved](#mediaremoved) · [MediaType](#mediatype) · [MediaTypeView](#mediatypeview) · [MergeRequest](#mergerequest) · [Merged](#merged) · [MergedCalendar](#mergedcalendar) · [MergedSearch](#mergedsearch) · [NamesUsers](#namesusers) · [NeededCapability](#neededcapability) · [NeededFile](#neededfile) · [OfferedCapability](#offeredcapability) · [OfflineItem](#offlineitem) · [OnConflict](#onconflict) · [OnDevices](#ondevices) · [OutputLine](#outputline) · [OwnCopyFailed](#owncopyfailed) · [ParamKind](#paramkind) · [ParamOption](#paramoption) · [PartsFit](#partsfit) · [PlainFile](#plainfile) · [PluginCheck](#plugincheck) · [PluginEvent](#pluginevent) · [PluginReport](#pluginreport) · [PluginTrustView](#plugintrustview) · [PluginUiMode](#pluginuimode) · [PolicyAnswer](#policyanswer) · [PolicyItem](#policyitem) · [PolicyQuery](#policyquery) · [PolicyUser](#policyuser) · [PremadeFrontend](#premadefrontend) · [ProblemHandled](#problemhandled) · [ProblemReportRequest](#problemreportrequest) · [ProblemUpdated](#problemupdated) · [Program](#program) · [ProgramSource](#programsource) · [Progress](#progress) · [ProgressItem](#progressitem) · [ProgressQuery](#progressquery) · [ProgressUpdate](#progressupdate) · [QueryPage](#querypage) · [QueueRequest](#queuerequest) · [RecordBrought](#recordbrought) · [RecordsBrought](#recordsbrought) · [Registered](#registered) · [Registration](#registration) · [RegistrationRefused](#registrationrefused) · [Release](#release) · [ReleaseScore](#releasescore) · [ReleaseScoreRequest](#releasescorerequest) · [ReleaseScores](#releasescores) · [ReleaseToScore](#releasetoscore) · [RemovalUpdated](#removalupdated) · [RequestFor](#requestfor) · [RequestOutcome](#requestoutcome) · [RequestParts](#requestparts) · [RequestStatus](#requeststatus) · [RequestUpdated](#requestupdated) · [ReviewHeld](#reviewheld) · [ScheduledJob](#scheduledjob) · [SearchQuery](#searchquery) · [SearchResult](#searchresult) · [SearchResultFromPlugin](#searchresultfromplugin) · [Section](#section) · [SeedGoal](#seedgoal) · [SessionInputs](#sessioninputs) · [SessionPlace](#sessionplace) · [SessionRequest](#sessionrequest) · [SessionSize](#sessionsize) · [SessionStart](#sessionstart) · [SessionState](#sessionstate) · [SetFile](#setfile) · [SetFileState](#setfilestate) · [Setting](#setting) · [SettingKind](#settingkind) · [SettingSource](#settingsource) · [SidebarGroup](#sidebargroup) · [SidecarFile](#sidecarfile) · [SidecarWriteRequest](#sidecarwriterequest) · [SidecarsWritten](#sidecarswritten) · [Slot](#slot) · [SlotKind](#slotkind) · [StatItem](#statitem) · [StorageClosed](#storageclosed) · [StorageKind](#storagekind) · [StorageKinds](#storagekinds) · [StorageLink](#storagelink) · [StorageOpened](#storageopened) · [StoreBound](#storebound) · [StoreConflict](#storeconflict) · [StoreIndex](#storeindex) · [StoreUsers](#storeusers) · [StoredDoc](#storeddoc) · [StoredFile](#storedfile) · [StoredFiles](#storedfiles) · [StoredSettings](#storedsettings) · [SuggestedPrompt](#suggestedprompt) · [SyncedCopy](#syncedcopy) · [TableColumn](#tablecolumn) · [TableRows](#tablerows) · [TaggedFile](#taggedfile) · [TileStat](#tilestat) · [TitleAlias](#titlealias) · [TitleRemoved](#titleremoved) · [ToPlayer](#toplayer) · [Tone](#tone) · [Ui](#ui) · [UntaggedFile](#untaggedfile) · [Upstream](#upstream) · [Use](#use) · [UserCollection](#usercollection) · [UserData](#userdata) · [UserDocOf](#userdocof) · [UserEntry](#userentry) · [UserFile](#userfile) · [UserFileState](#userfilestate) · [UserItem](#useritem) · [UserList](#userlist) · [UserRecord](#userrecord) · [UserTable](#usertable) · [Variant](#variant) · [View](#view) · [ViewedFile](#viewedfile) · [ViewedItem](#vieweditem) · [Viewer](#viewer) · [ViewerFit](#viewerfit) · [ViewerInput](#viewerinput) · [ViewerNeeds](#viewerneeds) · [ViewerOpen](#vieweropen) · [ViewerOpenResponse](#vieweropenresponse) · [ViewerVerb](#viewerverb) · [WidgetParam](#widgetparam) · [WidgetSize](#widgetsize) · [Written](#written)

## AndroidApp

A [`Program`](#program) on Android: an app, started by intent. An admin approves it
as installed, pinning its package and its signing certificate.

| Field | Type | Required | Description |
|---|---|---|---|
| `intents` | list of [IntentTemplate](#intenttemplate) | required | How the plugin starts it, each an intent: a launch names one by its id, as it names an [`ArgTemplate`](#argtemplate) elsewhere. |
| `package` | string | required | Its package name, e.g. `org.example.player`. |

## AppRequest

A call from a plugin's own UI to its own backend, passed on by the server
as `GET` or `POST /v1/app/{path}`, for the user (see `runtime::caller`).

| Field | Type | Required | Description |
|---|---|---|---|
| `body` | any |  | A `POST`'s JSON body. |
| `method` | string | required | `GET` or `POST`. |
| `path` | string | required | The path after `/v1/app/`. |
| `query` | map of string |  |  |

## ArgPart

One argument of an [`ArgTemplate`](#argtemplate).

| Value | Description |
|---|---|
| { `part`: `"literal"`, `value`: string } | Passed as it is: an option, or its fixed value. |
| { `name`: string, `part`: `"slot"`, `prefix`: string, `takes`: [SlotKind](#slotkind) } | A value the plugin gives at launch, by `name`, checked against what it `takes`, after `prefix` (e.g. `--output=`) if one. |
| { `part`: `"program"`, `prefix`: string, `program`: string } | Another of the plugin's programs' approved path, after `prefix`: the server fills it in. |
| { `part`: `"proxy"`, `prefix`: string } | The launch's proxy (`http://127.0.0.1:<port>`), after `prefix` (e.g. `--proxy=`): the server fills it in, for a program that takes its proxy as an argument as well as from the environment. |
| { `part`: `"unknown"` } | A part from a newer contract: a template with one isn't launched. |

## ArgTemplate

One way a plugin runs a [`Program`](#program): its arguments, in order.

| Field | Type | Required | Description |
|---|---|---|---|
| `args` | list of [ArgPart](#argpart) | required |  |
| `id` | string | required | Unique within the program: what a launch names. |

## ArrivedFile

A file that arrived with a title: an episode, a track, a volume.

| Field | Type | Required | Description |
|---|---|---|---|
| `kind` | string (or null) |  | What it is (`episode`, `track`, ...), when it has a title. |
| `path` | string | required | Relative to the media root. |
| `title` | string (or null) |  | Its own title, when it has one. |

## Artwork

A title's image: its role (`poster`, `backdrop`, ...) and where to
fetch it.

| Field | Type | Required | Description |
|---|---|---|---|
| `role` | string | required |  |
| `url` | string | required |  |

## ArtworkLookup

One item an artwork plugin is asked to resolve: by its `external_ids`,
or, naming the `item`, from its files.

| Field | Type | Required | Description |
|---|---|---|---|
| `asset_types` | list of string |  | What the `item`'s files open as (`Item::asset_types`), for a source to tell whether it can take art from them: the plugin holding it is waiting on the answer, and can't be asked. None, not said. |
| `external_ids` | map of string |  |  |
| `item` | [ItemFromPlugin](#itemfromplugin) (or null) |  | The title it is, as the plugin holding it lists it, where its files may be looked at for art of their own. Named by a plugin keeping art beside its media, never by a page. |
| `media_type` | string | required |  |
| `roles` | list of [ArtworkRole](#artworkrole) |  |  |

## ArtworkMatch

Resolved artwork references for one item, keyed by [`ArtworkRole`](#artworkrole).
Values are plugin-relative references served at `GET /v1/images/{ref}`
(or full URLs / `plugin-image:` refs).

| Field | Type | Required | Description |
|---|---|---|---|
| `error` | string (or null) |  | This item's lookup failed: reported, not taken for no art, so it's asked again; the batch's other items stand. |
| `from_file` | boolean |  | Its art is taken from the title's own file (the lookup's `item`), not made for it: any other source's goes before it, whatever their order. |
| `roles` | object |  |  |

## ArtworkResolveRequest

`POST /v1/artwork/resolve`: batched artwork lookup for one or more items.

| Field | Type | Required | Description |
|---|---|---|---|
| `items` | list of [ArtworkLookup](#artworklookup) | required |  |

## ArtworkRole

Semantic artwork role for `service::ARTWORK` resolution.

| Value | Description |
|---|---|
| `"cover"` |  |
| `"backdrop"` |  |
| `"logo"` |  |
| `"thumbnail"` |  |
| `"unknown"` |  |

## AssetParts

Every part of an asset converted as it plays: the answer to `GET
/v1/asset/{id}/parts.json`, for one that's `keepable`. Each is asked for
once, in this order, at `<under>/<name>`; whoever kept them answers a
player with them by `name` alone, so what names one names it that way.

| Field | Type | Required | Description |
|---|---|---|---|
| `parts` | list of string | required | The parts' names, the one a player opens first among them. |
| `under` | string | required | What this conversion is known by, of the plugin's choosing. |

## AssetRole

Role of a downloadable file belonging to an item.

| Value | Description |
|---|---|
| `"primary"` | Primary media file (movie, episode, audiobook track, comic/book archive). |
| `"subtitle"` | External subtitle track (`.srt`, `.ass`, `.vtt`, etc.). |
| `"artwork"` | Cover, poster, or backdrop artwork image. |
| `"metadata"` | Sidecar metadata file (`.nfo`, `.json`, `.opf`, etc.). |
| `"other"` | Any other auxiliary file. |

## AssetsResponse

Answer to `GET /v1/assets/{media_type}/{item_id}`: all downloadable files for an item.

| Field | Type | Required | Description |
|---|---|---|---|
| `assets` | list of [MediaAsset](#mediaasset) |  |  |

## BringDoc

`POST /v1/user-data/bring-doc`: a document an archive holds, for the
caller; `from` the item it was of there, and `to` that item here (none:
it's of no item). Answered with [`BroughtDoc`](#broughtdoc); the server writes it.

| Field | Type | Required | Description |
|---|---|---|---|
| `collection` | string | required |  |
| `from` | [UserItem](#useritem) (or null) |  |  |
| `key` | string | required |  |
| `to` | [UserItem](#useritem) (or null) |  |  |
| `value` | any | required |  |

## BringForward

What the server asks a plugin whose store holds data of an earlier
`Manifest::data_version` (`POST /v1/data/bring-forward`).

| Field | Type | Required | Description |
|---|---|---|---|
| `from` | integer (uint32) | required | The oldest version some of it may be of: 0, from before it was numbered. |

## BringRecords

`POST /v1/user-data/bring`: records an archive holds, for the caller.

| Field | Type | Required | Description |
|---|---|---|---|
| `records` | list of [UserRecord](#userrecord) | required |  |

## BrokerAnswer

One offering plugin's answer to a brokered capability call.

| Field | Type | Required | Description |
|---|---|---|---|
| `payload` | any | required |  |
| `plugin` | string | required |  |

## BrokerRequest

`POST /api/v1/broker/call` (plugin port): ask the core to broker a capability call.

| Field | Type | Required | Description |
|---|---|---|---|
| `capability` | string | required |  |
| `media_type` | string (or null) |  |  |
| `payload` | any |  | Opaque JSON payload forwarded untouched to matching plugins. |
| `plugin` | string (or null) |  | The plugin to ask, of those offering it; any of them if none. |
| `tag` | string (or null) |  |  |

## BrokerResponse

Answer to `POST /api/v1/broker/call`: answers from offering plugins alongside failures.

| Field | Type | Required | Description |
|---|---|---|---|
| `answers` | list of [BrokerAnswer](#brokeranswer) |  |  |
| `failures` | list of [Failure](#failure) |  |  |

## BroughtDoc

The document as it's kept for its item here.

| Field | Type | Required | Description |
|---|---|---|---|
| `key` | string | required |  |
| `value` | any | required |  |

## BrowseValue

One value of the field a library is browsed by.

| Field | Type | Required | Description |
|---|---|---|---|
| `total` | integer (uint) | required | The items with it, wanted ones too: as many as the library filtered by it shows. |
| `value` | string | required |  |

## BrowseValues

The values of the field a library is browsed by, as far as they're
listed: those on the most items, the most first.

| Field | Type | Required | Description |
|---|---|---|---|
| `field` | string | required | The field's id. |
| `more` | integer (uint) | required | How many values it has besides those listed. |
| `values` | list of [BrowseValue](#browsevalue) | required |  |

## CalendarEntry

One dated event, in terms any media type can fill in.

| Field | Type | Required | Description |
|---|---|---|---|
| `all_day` | boolean |  |  |
| `at` | string (date-time) | required | When. Midnight UTC, with `all_day`, for events that have only a date. |
| `available` | boolean |  | Whether it's already in the library. |
| `content_rating` | [ContentRating](#contentrating) (or null) |  | Who it suits, for the policies. None: unrated. |
| `external_ids` | map of string |  | Provider-qualified cross-plugin identifiers (e.g. `filmref`, `showref`). |
| `id` | string | required | Unique within the plugin, stable across calls. |
| `image` | string (or null) |  | A poster or cover, as a URL a browser can load or a `plugin-image:` ref. |
| `label` | string | required | What happens on the date, e.g. `In cinemas`, `Digital release`. |
| `link` | string (or null) |  | Where to see it in the upstream app, if there is one. |
| `media_type` | string | required | One of the plugin's [`MediaType`](#mediatype) ids. |
| `subtitle` | string (or null) |  | e.g. `S02E05 · The Episode`, or a year. |
| `title` | string | required | e.g. the film's title, or the series' for an episode. |

## CalendarEntryFromPlugin

One plugin's answer within a merged one, tagged with the plugin.

| Field | Type | Required | Description |
|---|---|---|---|
| `all_day` | boolean |  |  |
| `at` | string (date-time) | required | When. Midnight UTC, with `all_day`, for events that have only a date. |
| `available` | boolean |  | Whether it's already in the library. |
| `content_rating` | [ContentRating](#contentrating) (or null) |  | Who it suits, for the policies. None: unrated. |
| `external_ids` | map of string |  | Provider-qualified cross-plugin identifiers (e.g. `filmref`, `showref`). |
| `id` | string | required | Unique within the plugin, stable across calls. |
| `image` | string (or null) |  | A poster or cover, as a URL a browser can load or a `plugin-image:` ref. |
| `label` | string | required | What happens on the date, e.g. `In cinemas`, `Digital release`. |
| `link` | string (or null) |  | Where to see it in the upstream app, if there is one. |
| `media_type` | string | required | One of the plugin's [`MediaType`](#mediatype) ids. |
| `plugin` | string | required |  |
| `subtitle` | string (or null) |  | e.g. `S02E05 · The Episode`, or a year. |
| `title` | string | required | e.g. the film's title, or the series' for an episode. |

## CalendarQuery

The date range a calendar is asked for, both ends included.

| Field | Type | Required | Description |
|---|---|---|---|
| `end` | string (date) | required |  |
| `start` | string (date) | required |  |

## Candidate

One thing an item may be.

| Field | Type | Required | Description |
|---|---|---|---|
| `confidence` | integer (uint8) | required | 0 to 100: how sure, from its evidence. |
| `evidence` | list of [Evidence](#evidence) |  |  |
| `external_ids` | map of string |  | By scheme; none for a title known only from its name. |
| `media_type` | string | required |  |
| `parts` | list of string |  | The title's parts it is, by `ItemPart` id (an episode's `s1e2`, a season pack's `s1`); none, the whole title. |
| `title` | string | required |  |
| `year` | integer (int32) (or null) |  |  |

## CarriedIndex

`GET /api/v1/host/index` (plugin port): the registry index the server's
build carries, a release's naming the release's own plugins. For a plugin
that lists registries and, hosted as a component, has no files.

| Field | Type | Required | Description |
|---|---|---|---|
| `index` | string | required | The index, as its YAML text. |
| `version` | string | required | The server's build: a release's version (`1.2.0`), or another's name. |

## CatalogueExport

The answer to `catalogue.export`.

| Field | Type | Required | Description |
|---|---|---|---|
| `titles` | list of [ExportedTitle](#exportedtitle) |  |  |

## CatalogueExportRequest

`catalogue.export`: everything a manager keeps of a media type, for
another to import (moving from one manager to another).

| Field | Type | Required | Description |
|---|---|---|---|
| `media_type` | string (or null) |  | The media type wanted; the provider's own if none. |

## CatalogueLookup

The answer to `catalogue.lookup`: none if it doesn't know the title.

| Field | Type | Required | Description |
|---|---|---|---|
| `item` | [CatalogueTitle](#cataloguetitle) (or null) |  |  |

## CatalogueLookupRequest

`catalogue.lookup`: one title, by the catalogue's id or another's.

| Field | Type | Required | Description |
|---|---|---|---|
| `external_ids` | map of string |  | Other catalogues' ids, for one that can match by them. |
| `id` | string (or null) |  | The catalogue's own id. |
| `media_type` | string (or null) |  |  |

## CatalogueResults

The answer to `catalogue.search`.

| Field | Type | Required | Description |
|---|---|---|---|
| `items` | list of [CatalogueTitle](#cataloguetitle) |  |  |

## CatalogueSearchRequest

`catalogue.search`: titles a catalogue knows by name.

| Field | Type | Required | Description |
|---|---|---|---|
| `limit` | integer (uint) (or null) |  |  |
| `media_type` | string (or null) |  | Only this media type; any if none. |
| `query` | string | required |  |

## CatalogueTaggedRequest

`catalogue.tagged`: the titles a catalogue knows carrying a tag, a
prefix (a `tags` field's id, such as `director` or `studio`) and its
value, as its items carry them. Answered with [`CatalogueResults`](#catalogueresults).

| Field | Type | Required | Description |
|---|---|---|---|
| `limit` | integer (uint) (or null) |  |  |
| `media_type` | string (or null) |  | Only this media type; any if none. |
| `prefix` | string | required |  |
| `since` | string (date) (or null) |  | Only titles out on or after this date, or not dated yet; all if none. |
| `value` | string | required |  |

## CatalogueTitle

A title as a catalogue describes it.

| Field | Type | Required | Description |
|---|---|---|---|
| `aliases` | list of [TitleAlias](#titlealias) |  | Its other names (alternate, localised, as released), an `Item`'s `aliases`. |
| `backdrop` | string (or null) |  |  |
| `content_rating` | [ContentRating](#contentrating) (or null) |  | The youngest age it suits, where the catalogue says: what the policies go by while no one holds it. |
| `external_ids` | map of string |  |  |
| `fields` | object |  | Anything else it says, by name, as an `Item`'s fields. |
| `genres` | list of string |  | An `Item`'s `genre` field. |
| `id` | string | required |  |
| `image` | string (or null) |  |  |
| `link` | string (or null) |  |  |
| `logo` | string (or null) |  |  |
| `media_type` | string | required |  |
| `overview` | string (or null) |  |  |
| `parts` | list of [ItemPart](#itempart) |  | Its parts, each one's `label` its own title: its place is its `number`, and whoever shows it or names its file puts the two together. |
| `rating` | number (double) (or null) |  | Out of 10. |
| `release_date` | string (or null) |  | First released (a date). |
| `runtime` | integer (uint32) (or null) |  | In minutes. |
| `status` | string (or null) |  |  |
| `subtitle` | string (or null) |  |  |
| `title` | string | required |  |
| `year` | integer (int32) (or null) |  |  |

## CellFrom

What's in a column: empty, for a title that has none.

| Value | Description |
|---|---|
| { `kind`: `"title"` } |  |
| { `kind`: `"id"`, `length`: integer (uint32) (or null), `scheme`: string } | Its id of a scheme (`Item::external_ids`). |
| { `field`: string, `kind`: `"field"` } | A field of its (`Item::fields`), a list's values with a comma between. |
| { `kind`: `"finished_at"`, `slashes`: boolean } | The day it was finished: `2026-03-01`. |
| { `finished`: string, `kind`: `"state"`, `started`: string } | One word for a title finished, another for one only started. |
| { `kind`: `"tags"` } | The user's tags on it, a comma between. |
| { `kind`: `"unknown"` } | One a newer SDK names: left empty. |

## CheckOutcome

A declared check's answer, from `GET /v1/checks/{id}`.

| Field | Type | Required | Description |
|---|---|---|---|
| `message` | string | required |  |
| `ok` | boolean | required |  |

## Choice

One thing to choose (`FromPlayer::Choose`).

| Field | Type | Required | Description |
|---|---|---|---|
| `id` | string | required | The plugin's own, the only one of its id in all the groups. |
| `label` | string | required |  |

## ChoiceGroup

Choices that belong together, under `label` in the player's menu: which
one of `options` is in force, and what can be done at once (`actions`).
What they're for is in their labels alone.

| Field | Type | Required | Description |
|---|---|---|---|
| `actions` | list of [Choice](#choice) |  |  |
| `current` | string (or null) |  | The option in force, by its id. |
| `label` | string | required |  |
| `options` | list of [Choice](#choice) |  |  |

## ContentRating

Who an item suits, whatever its media type: what the policies are told,
and what the app shows. The server passes it on unread.

| Field | Type | Required | Description |
|---|---|---|---|
| `label` | string (or null) |  | The rating to show, as its source gives it (e.g. a board's code). |
| `min_age` | integer (uint32) (or null) |  | The youngest age it suits, in whole years: the plugin's mapping of its source's rating, documented by the plugin. None: not mapped. |

## DashboardTile

A service on the dashboard.

| Field | Type | Required | Description |
|---|---|---|---|
| `allowed_groups` | list of string |  | Only these groups see it; everyone if none. |
| `description` | string (or null) |  |  |
| `group` | string | required |  |
| `icon` | string (or null) |  |  |
| `id` | string | required |  |
| `name` | string | required |  |
| `order` | integer (int32) (or null) |  | Its place in its group (lower first). |
| `source` | string |  | Where it came from; the providing plugin if blank. |
| `stats` | list of [TileStat](#tilestat) |  |  |
| `status` | string (or null) |  | `up`, `degraded`, `down` or `unknown`. |
| `status_text` | string (or null) |  |  |
| `url` | string (or null) |  |  |

## DashboardTiles

The answer to `dashboard.tiles`.

| Field | Type | Required | Description |
|---|---|---|---|
| `tiles` | list of [DashboardTile](#dashboardtile) |  |  |

## DashboardTilesRequest

`dashboard.tiles`: the services a provider knows, as dashboard tiles.

| Field | Type | Required | Description |
|---|---|---|---|
| `groups` | list of string |  | The viewer's groups; the dashboard filters by `allowed_groups` itself. |

## Dataset

A structured tabular dataset (metrics, inventory, status rows) a plugin
exposes at `GET /v1/datasets/{id}` for Reports and self-service queries.

| Field | Type | Required | Description |
|---|---|---|---|
| `description` | string (or null) |  |  |
| `fields` | list of [Field](#field) |  | Columns/metrics present on each row returned by `GET /v1/datasets/{id}`. |
| `id` | string | required | Unique within the plugin: lower-case letters, digits and hyphens. |
| `label` | string | required | Human label shown in the Reports source picker (e.g. "Nodes"). |
| `needs` | string (or null) |  | Optional permission required to query this dataset. |

## DatasetRows

Rows returned by `GET /v1/datasets/{id}`.

| Field | Type | Required | Description |
|---|---|---|---|
| `rows` | list of object |  |  |

## DiscoverItem

A title in a `discover` list.

| Field | Type | Required | Description |
|---|---|---|---|
| `content_rating` | [ContentRating](#contentrating) (or null) |  | The youngest age it suits, where its plugin says: what the policies go by. |
| `external_ids` | map of string |  | What it's known as elsewhere: titles sharing one merge. |
| `id` | string | required |  |
| `image` | string (or null) |  |  |
| `in_library` | boolean |  |  |
| `link` | string (or null) |  |  |
| `media_type` | string | required |  |
| `overview` | string (or null) |  |  |
| `subtitle` | string (or null) |  |  |
| `title` | string | required |  |
| `year` | integer (int32) (or null) |  |  |

## DiscoverList

One of `discover`'s lists.

| Field | Type | Required | Description |
|---|---|---|---|
| `id` | string | required | One of `DISCOVER_LISTS`: lists of the same id merge. |
| `items` | list of [DiscoverItem](#discoveritem) |  |  |
| `label` | string | required |  |

## DiscoverRequest

`discover`: lists of titles to find something new in.

| Field | Type | Required | Description |
|---|---|---|---|
| `limit` | integer (uint) (or null) |  | At most this many in a list; the provider's default if none. |
| `list` | string (or null) |  | Only this list (one of `DISCOVER_LISTS`); all a provider has if none. |
| `media_type` | string (or null) |  | Only this media type's; all if none. |

## Discovered

The answer to `discover`.

| Field | Type | Required | Description |
|---|---|---|---|
| `failures` | list of string |  | What it answers without: a list its upstream didn't give, as its error, shown beside the lists it did. |
| `lists` | list of [DiscoverList](#discoverlist) |  |  |

## DispatchMode

How the broker dispatches a capability call across matching offering plugins.

| Value | Description |
|---|---|
| `"merge"` | Fan out in parallel to every matching plugin and return all answers and failures. |
| `"one"` | Try matching plugins in priority order (falling back on failure) and stop on the first answer. |
| `"all"` | Broadcast in parallel to every matching plugin and collect every outcome and failure. |

## Doc

A documentation page a plugin contributes to the app's docs viewer,
served under its `/v1/docs/`.

| Field | Type | Required | Description |
|---|---|---|---|
| `blurb` | string (or null) |  | A short line describing the page, shown in the docs index. |
| `id` | string | required | Unique within the plugin: lower-case letters, digits and hyphens. |
| `label` | string | required | Shown in the docs viewer under Plugins (typically the plugin's name, or a page title when a plugin ships more than one page). |
| `needs` | string (or null) |  | A permission the user must have to see it, as for `View::needs`. |
| `path` | string | required | The markdown file, as a relative `.md` path under `/v1/docs/` (e.g. `README.md` or `operating.md`), with no `..`. |
| `section` | [DocSection](#docsection) |  | Which section of the docs viewer this page belongs in (`operating` for friendly end-user guides; `administering` for setup and settings). |

## DocFilter

One condition on a document's `field`.

| Field | Type | Required | Description |
|---|---|---|---|
| `field` | string | required |  |
| `op` | [FilterOp](#filterop) | required |  |
| `value` | any |  |  |

## DocPage

A page of a collection, in key order. `next`: pass it as `after` for the
next page; absent on the last.

| Field | Type | Required | Description |
|---|---|---|---|
| `items` | list of [StoredDoc](#storeddoc) | required |  |
| `next` | string (or null) |  |  |

## DocQuery

A query on a collection (`POST /api/v1/store/{scope}/{collection}`):
the documents every `all` filter holds for and, if `any` has filters, at
least one of those; sorted by `sort`, then key; `offset` skipped, at most
`limit` read (0: only counted); each with only `fields` (every field
when empty).

| Field | Type | Required | Description |
|---|---|---|---|
| `all` | list of [DocFilter](#docfilter) |  |  |
| `any` | list of [DocFilter](#docfilter) |  |  |
| `fields` | list of string |  |  |
| `limit` | integer (uint32) (or null) |  |  |
| `offset` | integer (uint32) |  |  |
| `sort` | list of [DocSort](#docsort) |  |  |

## DocSection

Which section of the in-app Documentation viewer a plugin doc appears in.

| Value | Description |
|---|---|
| `"operating"` | Friendly end-user guide, listed under **Operating → Plugins**. |
| `"administering"` | Operator/admin setup and settings guide, listed under **Administering → Plugins**. A section from a newer contract is listed here too. |

## DocSort

Sorting by a field: numbers before text, text ignoring ASCII case,
missing first (last when `desc`).

| Field | Type | Required | Description |
|---|---|---|---|
| `desc` | boolean |  |  |
| `field` | string | required |  |

## DoctorCheck

One of the Doctor's checks.

| Field | Type | Required | Description |
|---|---|---|---|
| `id` | string | required |  |
| `label` | string | required |  |
| `message` | string |  |  |
| `ok` | boolean | required |  |
| `severity` | string |  | `warning` or `critical`. |

## DoctorLine

One line of `GET /api/v1/doctor` (plugin port), which answers NDJSON:
each check as it finishes, then how they stand together.

[DoctorCheck](#doctorcheck) or object

## DoctorReport

The Doctor's report: its lines (see [`DoctorLine`](#doctorline)) collected.

| Field | Type | Required | Description |
|---|---|---|---|
| `checked_at` | string |  | When the checks last ran (RFC 3339). |
| `checks` | list of [DoctorCheck](#doctorcheck) |  |  |
| `health` | string |  | `green`, `amber` or `red`. |

## Download

A download, as its client tells it: an item of `queue`'s
and `queue`'s answers, and the payload of the `download.completed`,
`download.failed` and `download.stalled` events.

| Field | Type | Required | Description |
|---|---|---|---|
| `category` | string (or null) |  |  |
| `client` | string (or null) |  | The client that has it, when another reports it (a manager's queue): its plugin's id, where `client_id` is given too. |
| `client_id` | string (or null) |  | That client's own `id` for it: with `client`, the two are one download. |
| `error` | string (or null) |  |  |
| `eta_secs` | integer (uint64) (or null) |  |  |
| `external_ids` | map of string |  | Ids it has wherever it's listed, scheme to value, compared as they are (`Download::shared_ids`): two listing the same are one download. |
| `id` | string | required | The client's id for it. |
| `identified` | [Candidate](#candidate) (or null) |  | What it is, when the plugin handing it to `download.import` knows (a person's pick of `identify`'s candidates): the importer files it as this rather than by its name. |
| `item_id` | string (or null) |  |  |
| `media_type` | string (or null) |  | What it's for, as `download.submit` said, when the client can keep it. |
| `note` | string (or null) |  | What to know of one that finished: what was left out of it, or isn't as asked, and what to do about it. Its failing is `error`'s to say. |
| `path` | string (or null) |  | Where its files are, as the client sees the shared storage. |
| `progress` | number (double) |  | Done, from 0 to 100. |
| `protocol` | string (or null) |  | One of `protocol`'s tags, or the client's own. |
| `remaining_bytes` | integer (uint64) (or null) |  |  |
| `removable` | boolean |  | `download.remove` can take it off its client. |
| `seeding` | boolean |  | Seeded, or to be: removing it would cut its seeding short. A client that seeds says so until it's done seeding (its seed goal met); one saying nothing doesn't seed, and its download can go once it's imported. |
| `size_bytes` | integer (uint64) (or null) |  |  |
| `source_away` | boolean |  | It failed because its source didn't answer, or was failing for now: nothing is known against the release, which may be fetched later. |
| `status` | string | required | `queued`, `downloading`, `importing` (being unpacked or checked), `paused`, `stalled`, `completed` or `failed`. |
| `title` | string | required |  |

## DownloadImported

The answer to `download.import`: the title a finished download (a
[`Download`](#download), its `item_id` left out, being the caller's) was filed
under, by the importer's id.

| Field | Type | Required | Description |
|---|---|---|---|
| `item_id` | string | required |  |
| `title` | string | required |  |

## DownloadQueue

The answer to `queue`: the downloads.

| Field | Type | Required | Description |
|---|---|---|---|
| `items` | list of [Download](#download) |  |  |

## DownloadRemoveRequest

`download.remove`: take a download off its client.

| Field | Type | Required | Description |
|---|---|---|---|
| `delete_files` | boolean |  | Its files too; kept if not asked. |
| `id` | string | required | The client's id for it (`Download::id`). |

## DownloadReview

`download.review`: a finished download's file its importer doubts (the
title it was fetched for isn't what the file reads as surely enough),
handed to a person to confirm or pick what it is. Their pick goes back
to `importer` as a `download.import`, `identified` as the pick.

| Field | Type | Required | Description |
|---|---|---|---|
| `asks` | string | required | Why a person is asked. |
| `candidates` | list of [Candidate](#candidate) |  | What it may be, best first: the title it was fetched for among them. |
| `importer` | string | required | The plugin that imports it, by id. |
| `path` | string | required | The file, as the importer reads it. |
| `size_bytes` | integer (uint64) (or null) |  |  |
| `withdrawn` | boolean |  | The importer takes back what it asked about the file: it waits no longer, unless a person has acted on it. |

## DownloadSubmitRequest

`download.submit`: hand a release to a download client.

| Field | Type | Required | Description |
|---|---|---|---|
| `category` | string (or null) |  | The client's category (or label) for it. |
| `filename` | string (or null) |  | The file to save it as, for clients that fetch one file. |
| `item_id` | string (or null) |  | The caller's id for what it's downloading. |
| `media_type` | string (or null) |  |  |
| `name` | string (or null) |  | The download's name in the client. |
| `paused` | boolean |  | Added paused, not started. |
| `priority` | integer (int32) (or null) |  |  |
| `quality` | string (or null) |  | The release's quality, as the caller judged it. |
| `save_path` | string (or null) |  |  |
| `seed_goal` | [SeedGoal](#seedgoal) (or null) |  | What it's seeded to, for a client that seeds; others ignore it. |
| `tags` | list of string |  |  |
| `url` | string |  | What to fetch: an `http(s)://` URL or a `magnet:` link. |

## EmitEvent

`POST /api/v1/events` (plugin port): a change event emitted by a plugin.

| Field | Type | Required | Description |
|---|---|---|---|
| `item_id` | string (or null) |  |  |
| `kind` | string | required | Event kind. Those plugins share are named in the SDK's `events`, each with its payload (`media.available` carries a `MediaAvailable`); any other is a plugin's own. |
| `media_type` | string (or null) |  |  |
| `payload` | any |  | Opaque event metadata passed through unread to subscribers (never to browsers). |
| `users` | list of string |  | The users (ids) it concerns: only they hear it live. Empty, every user who may see its item. |

## ErrorBody

The body of an error response, from the server or a plugin.

| Field | Type | Required | Description |
|---|---|---|---|
| `error` | string | required |  |
| `kind` | [FailureKind](#failurekind) |  | Why, in words any view can say: `error` is detail, maybe an upstream's, and never shown for it. |
| `permission` | string (or null) |  | The permission refused, when an admin's approval would allow it: an acting permission (`acts-with.<permission>`) or a capability. |
| `retry_after` | string (date-time) (or null) |  | `limited`: when it may be asked again, if it said. |

## Evidence

One signal behind a [`Candidate`](#candidate): what it said, and whether it agreed.
One that disagrees ("grabbed as a film, probes as an episode") is
reported, not dropped.

| Field | Type | Required | Description |
|---|---|---|---|
| `agrees` | boolean | required |  |
| `detail` | string |  |  |
| `signal` | string | required | Such as `name`, `media_type`, `nfo` or `duration`. |

## ExpectedSigner

Expected keyless cosign OIDC signer for an OCI plugin artifact.

| Field | Type | Required | Description |
|---|---|---|---|
| `identity` | string | required | Expected certificate SAN URI or glob pattern. |
| `issuer` | string | required | Expected OIDC issuer URL (e.g. `https://token.actions.githubusercontent.com`). |
| `source_ref` | string (or null) |  | The ref it must be built from (`1.3.6.1.4.1.57264.1.14`, e.g. `refs/heads/main`), a pattern as `identity` is. |
| `source_repository` | string (or null) |  | The repository the signed artifact must be built from: the certificate's source repository URI (Fulcio's `1.3.6.1.4.1.57264.1.12`), exactly. The identity names the workflow that signed, which another repository can call: this names whose build it was. |

## ExportedFile

A file a title or part is kept as.

| Field | Type | Required | Description |
|---|---|---|---|
| `edition` | string (or null) |  |  |
| `path` | string | required | Its path, relative to its title's `folder` where it has one. |
| `quality` | string (or null) |  | The quality's name, such as `Bluray-1080p`. |
| `resolution` | string (or null) |  | Such as `1080p`. |
| `size_bytes` | integer (uint64) (or null) |  |  |

## ExportedPart

A part of an exported title: a season, an episode, a disc.

| Field | Type | Required | Description |
|---|---|---|---|
| `file` | [ExportedFile](#exportedfile) (or null) |  |  |
| `kind` | string (or null) |  | What it is (`season`, `episode`), as an `ItemPart` says. |
| `monitored` | boolean |  |  |
| `number` | integer (uint32) (or null) |  |  |
| `parts` | list of [ExportedPart](#exportedpart) |  |  |
| `released` | string (or null) |  | When it first came out (RFC 3339 or a date). |
| `title` | string (or null) |  |  |

## ExportedTitle

One title a manager keeps, as another can take it on.

| Field | Type | Required | Description |
|---|---|---|---|
| `external_ids` | map of string |  | Cross-plugin identifiers, as on an `Item`. |
| `fields` | object |  | Anything else it says, by name, as an `Item`'s fields. |
| `file` | [ExportedFile](#exportedfile) (or null) |  | Its file, where it is one file. |
| `folder` | string (or null) |  | The folder it's kept in, as the manager names it. |
| `genres` | list of string |  |  |
| `image` | string (or null) |  | A poster a browser can load. |
| `monitored` | boolean |  | Whether it's being watched for releases. |
| `overview` | string (or null) |  |  |
| `parts` | list of [ExportedPart](#exportedpart) |  | Its parts, such as seasons and their episodes, each with its own. |
| `profile` | string (or null) |  | The name of the quality profile it was kept under. |
| `rating` | number (double) (or null) |  | Out of 10. |
| `released` | string (or null) |  | When it came out where it can be had (a date). |
| `status` | string (or null) |  | Where it stands, such as `continuing` or `ended` for what's still coming out. |
| `tags` | list of string |  |  |
| `title` | string | required |  |
| `year` | integer (int32) (or null) |  |  |

## Failure

A plugin that didn't answer a merged call: shown beside what the others
returned.

| Field | Type | Required | Description |
|---|---|---|---|
| `error` | string | required |  |
| `kind` | [FailureKind](#failurekind) |  | Why, in words any view can say: `error` is detail, maybe an upstream's, and never shown for it. |
| `plugin` | string | required |  |
| `retry_after` | string (date-time) (or null) |  | `limited`: when it may be asked again, if it said. |
| `stale` | boolean |  | Shown in its place: the plugin's last good answer. |

## FailureKind

Why a plugin failed a call.

| Value | Description |
|---|---|
| `"not_set_up"` | Missing settings it requires: never asked until an admin sets it up. |
| `"timed_out"` | It, or what it asked, ran out of time. |
| `"refused"` | What it talks to refused its credentials: an admin sets working ones. |
| `"limited"` | What it talks to is limiting its requests: ask again after `retry_after`, if it said. |
| `"unanswered"` | It didn't answer, or answered wrong: why is in its `error`. A kind from a newer contract is this one. |

## Field

One piece of an item's metadata, e.g. a genre or a rating. Fields with
the same id are the same field, whichever plugin or media type they come
from: `year` on films and on books sorts together. A field several
plugins fill is declared with its constructor (`Field::year()`), so
they agree on its kind and values.

A field of kind `FieldKind::Tags` is a tag: its id the prefix, each
value a tag (`genre:horror`), and the library is filtered by them
across media types. Ids are singular (`genre`, `author`).

| Field | Type | Required | Description |
|---|---|---|---|
| `filter` | boolean |  | Whether the UI offers to filter, sort and group by it. |
| `group` | boolean |  |  |
| `id` | string | required | The key in `Item::fields`, e.g. `year`, `genre`, `author`. |
| `kind` | [FieldKind](#fieldkind) | required |  |
| `label` | string | required | As shown in the UI, e.g. `Year`. |
| `options` | list of [FieldOption](#fieldoption) |  | Optional known values with display labels and icons (e.g. platforms). |
| `personal` | boolean |  | Its value comes from what the plugin's one upstream account did (how often it played a title), so it's one user's: the server drops the field, and its values, for everyone but the user whose account an admin said that is. |
| `sort` | boolean |  |  |

## FieldKind

What a [`Field`](#field)'s values are, and so how the UI treats them.

| Value | Description |
|---|---|
| `"text"` | A string. |
| `"number"` | A JSON number. |
| `"date"` | A `YYYY-MM-DD` string. |
| `"enum"` | A string from a small set (a status, a format). |
| `"tags"` | An array of strings (genres, tags). |
| `"rating"` | A number from 0 to 10. |
| `"bytes"` | A JSON number of bytes: a size, shown in its largest whole unit. |
| `"unknown"` | A kind from a newer contract: shown as text. |

## FieldOption

One declared choice for a filterable [`Field`](#field) (e.g. a platform, status, or
genre), optionally carrying a display label and a `data:image/` icon URL.

| Field | Type | Required | Description |
|---|---|---|---|
| `icon` | string (or null) |  | Optional icon as a `data:image/` URL (usually a small inline SVG). |
| `label` | string (or null) |  | Optional human-readable label (defaults to `value` in the UI). |
| `value` | string | required | Raw field value matched against `Item::fields`, e.g. `nes`, `snes`, `pc`. |

## FileRelease

The release an [`ItemFile`](#itemfile) came from: its name, and what else is known.

| Field | Type | Required | Description |
|---|---|---|---|
| `external_ids` | map of string |  | The ids its indexer named it by. |
| `grabbed_at` | string (or null) |  | When it was handed to a download client (RFC 3339). |
| `imported_at` | string (or null) |  | When its file was imported (RFC 3339). |
| `indexer` | string (or null) |  | The indexer it was found on. |
| `name` | string | required | Its name, as published. |
| `quality` | string (or null) |  | Its quality, as its name was read (`WEB-DL 1080p`). |

## FileSet

Files the server fetches, checks and keeps for the plugin, once an
admin approves them together.

| Field | Type | Required | Description |
|---|---|---|---|
| `files` | list of [SetFile](#setfile) | required |  |
| `name` | string | required | The plugin's own name for it, e.g. `cores`: lower-case letters, digits and hyphens. Approved as `fetches.<name>`. |
| `purpose` | string | required | What it's for, as the admin approving it reads it. |

## FileTag

One tag a file may have: a prefix and a value (`format:epub`), as an
item's tags are, opaque to all but those who go by it.

| Field | Type | Required | Description |
|---|---|---|---|
| `confidence` | integer (uint8) | required | 0 to 100: from 90 (`file_tag::READ`), its own bytes say so. |
| `tag` | string | required |  |
| `why` | string |  | What said so, for a person to read. |

## FileTags

The answer to `file.tags`: one for each file asked about.

| Field | Type | Required | Description |
|---|---|---|---|
| `files` | list of [TaggedFile](#taggedfile) | required |  |

## FileTagsRequest

`file.tags`: what kind of file each of these is. Many files per call.

| Field | Type | Required | Description |
|---|---|---|---|
| `files` | list of [UntaggedFile](#untaggedfile) | required |  |

## Fill

Something a plugin puts in a slot.

| Field | Type | Required | Description |
|---|---|---|---|
| `content` | [FillContent](#fillcontent) | required |  |
| `id` | string | required | Unique within the plugin. |
| `label` | string | required | Its title where the slot shows one. |
| `media_types` | list of string |  | For an `item.*` slot only: the media types of the items it's shown for, or `"*"` (`ANY_MEDIA_TYPE`) for every one. None: its plugin's own; a plugin of none names them. The server lists it with these resolved. |
| `needs` | string (or null) |  | A permission the user must have to see it, as for `View::needs`. |
| `order` | integer (int32) |  | Where in the slot: lower comes first; ties go by label. |
| `parameters` | list of [WidgetParam](#widgetparam) |  | Per-instance parameters for `home.widget` fills. |
| `size` | [WidgetSize](#widgetsize) (or null) |  | Preferred grid dimensions for `home.widget` fills. |
| `slot` | string | required | The slot it goes in: one of `SHELL_SLOTS`, or a plugin's. |
| `uses_time_range` | boolean |  | Whether the widget responds to the dashboard's shared time range. |

## FillContent

What a fill is.

| Value | Description |
|---|---|
| { `kind`: `"stat"` } | A number or short text the shell draws, from the plugin's `GET /v1/fills/{id}` (`FillData::Stat`). |
| { `kind`: `"list"` } | A list the shell draws, from the same (`FillData::List`). |
| { `kind`: `"stats"` } | Stats the shell draws, one tile each, as many as the plugin has now (`FillData::Stats`). |
| { `kind`: `"component"`, `ui`: [Ui](#ui) } | A web component, for anything the shell can't draw. |
| { `kind`: `"stylesheet"`, `stylesheet`: string } | A CSS stylesheet, loaded by `<link rel="stylesheet">` (never inlined, preserving CSP): a file served under `/v1/ui/{stylesheet}`, or one made for the signed-in user, `app/<path>`, the plugin's app route `GET /v1/app/<path>` answering `{ "css": "…" }` (empty: none). |
| { `kind`: `"unknown"` } | A kind from a newer contract: not shown. |

## FillContext

Where an `item.*` or `home.widget` fill is shown: the item it's shown for,
plus any shared dashboard context (`time_range`) and per-instance widget
parameters (`param.<id>` query keys).

| Field | Type | Required | Description |
|---|---|---|---|
| `image` | string (or null) |  | A URL a browser can load. |
| `in_library` | boolean (or null) |  | It's in a library already. |
| `item_id` | string (or null) |  |  |
| `media_type` | string (or null) |  |  |
| `params` | map of string |  | Per-instance widget parameter values (`param.<id>` query keys). |
| `plugin` | string (or null) |  |  |
| `time_range` | string (or null) |  | Shared dashboard time range (e.g. `7d`, `14d`, `30d`, `90d`), if set. |
| `title` | string (or null) |  |  |

## FillData

What a declarative fill shows, from `GET /v1/fills/{id}`. A fill in an
`item.*` slot is asked with `?plugin=&media_type=&item_id=`, naming the
item it's shown for.

| Value | Description |
|---|---|
| { `caption`: string (or null), `kind`: `"stat"`, `link`: string (or null), `tone`: [Tone](#tone) (or null), `value`: string } |  |
| { `items`: list of [ListItem](#listitem), `kind`: `"list"` } |  |
| { `items`: list of [StatItem](#statitem), `kind`: `"stats"` } |  |
| { `kind`: `"unknown"` } | A kind from a newer contract: the shell shows nothing for it. |

## FillKind

The kinds of fill.

| Value | Description |
|---|---|
| `"stat"` |  |
| `"list"` |  |
| `"stats"` |  |
| `"component"` |  |
| `"stylesheet"` |  |
| `"unknown"` |  |

## FilterOp

How a [`DocFilter`](#docfilter) compares its field with its value.

| Value | Description |
|---|---|
| `"lt"`, `"lte"`, `"gt"`, `"gte"` |  |
| `"eq"` | Equal (`null`: missing or null). |
| `"ne"` | Not equal (a missing field is not equal to any value). |
| `"in"` | Equal to one of `value`, an array. |
| `"has"` | An element equal to `value`: of an array, a value of an object, or the field itself. |
| `"contains"` | A text element containing `value`, ignoring ASCII case: the field itself, or of an array or object. |

## Fit

The same for every plugin, so that theirs can be compared.

| Value | Description |
|---|---|
| `"well"` | Every one tried opened, with nothing known to be missing. |
| `"partly"` | Some did, or something is missing. |
| `"untried"` | Not known: it should. Also a word from a newer SDK. |

## FollowAvailable

`follow.available`: an item users follow is available.

| Field | Type | Required | Description |
|---|---|---|---|
| `followers` | list of string | required | The users (ids) who follow it. |
| `plugin` | string | required |  |
| `title` | string | required |  |

## FollowTitled

`follow.titled`: a catalogue has a title new to a tag (`prefix:value`)
its `owner` follows, to be told of.

| Field | Type | Required | Description |
|---|---|---|---|
| `owner` | string | required | The follower (a user id). |
| `plugin` | string | required | The catalogue that knows it. |
| `prefix` | string | required |  |
| `release_date` | string (or null) |  | When it's out (a date), if known. |
| `title` | string | required |  |
| `value` | string | required |  |

## FromPlayer

A text message from the player.

| Value | Description |
|---|---|
| { `pictures`: list of string, `size`: [SessionSize](#sessionsize), `sounds`: list of string, `type`: `"hello"` } | The first: what it can show, best first. A picture is `h264`, `h265`, `vp8`, `vp9`, `av1`, `webp`, `jpeg` or `png`; sound is `opus` or `pcm`. A browser has the video codecs and `opus` only on a secure (https or localhost) page. |
| { `size`: [SessionSize](#sessionsize), `type`: `"size"` } | The screen's size now. |
| { `time`: integer (uint64), `type`: `"shown"` } | The newest picture shown, by its frame's time: what isn't shown yet is on its way, so a plugin with several unshown holds the next back. |
| { `type`: `"refresh"` } | Send a picture that stands alone: the player lost its place. |
| { `code`: string, `down`: boolean, `key`: string, `type`: `"key"` } | A key pressed or let go: `code` is the key by its place (`KeyboardEvent.code`, `KeyW`), `key` what it types in the user's layout (`KeyboardEvent.key`, `z`). Repeats aren't sent. |
| { `buttons`: integer (uint32), `type`: `"pointer"`, `x`: number (double), `y`: number (double) } | The pointer, as a part of the picture (0 to 1 across and down), and the buttons held (`PointerEvent.buttons`: 1 left, 2 right, 4 middle). |
| { `type`: `"wheel"`, `x`: number (double), `y`: number (double) } | The wheel turned, in pixels. |
| { `axes`: list of number (double), `buttons`: list of number (double), `index`: integer (uint8), `type`: `"pad"` } | A gamepad's state, sent as it changes, in the browser's standard layout: each button 0 to 1, each axis -1 to 1. |
| { `index`: integer (uint8), `type`: `"pad_gone"` } | The gamepad is unplugged. |
| { `type`: `"release"` } | Everything held is let go: the player lost the focus. |
| { `id`: string, `type`: `"choose"` } | One of the choices offered (`ToPlayer::Choices`) was chosen, by its id. One no longer offered is ignored. |
| { `text`: string, `type`: `"text"` } | Text the user typed that no key says (an input method's, a touch keyboard's), only while the session takes it (`ToPlayer::Takes`). At most `SESSION_TEXT_MAX_BYTES`. |
| { `text`: string, `type`: `"paste"` } | Text the user pasted, by their own action, only while the session takes it. At most `SESSION_TEXT_MAX_BYTES`. |
| { `type`: `"copy"` } | The user asks for a copy of what's selected: `ToPlayer::Copied` answers it. |
| { `type`: `"unknown"` } | From a newer player: ignored. |

## FrontendViewRef

Reference to one plugin view included in a custom frontend.

| Field | Type | Required | Description |
|---|---|---|---|
| `plugin` | string | required |  |
| `view` | string | required |  |

## FrontendWidgetRef

Reference to one widget placed on a custom frontend's grid.

| Field | Type | Required | Description |
|---|---|---|---|
| `h` | integer (uint8) | required |  |
| `params` | object |  |  |
| `plugin` | string | required |  |
| `w` | integer (uint8) | required |  |
| `widget` | string | required |  |
| `x` | integer (uint8) |  |  |
| `y` | integer (uint8) |  |  |

## GroupEntry

A group users can be in.

| Field | Type | Required | Description |
|---|---|---|---|
| `id` | string | required |  |
| `label` | string | required |  |

## HistoryEntry

One thing that happened to a title.

| Field | Type | Required | Description |
|---|---|---|---|
| `at` | string (date-time) | required |  |
| `details` | string (or null) |  |  |
| `disagrees` | list of [Evidence](#evidence) |  | Of an import: each thing its file disagreed with, as identifying it against the title it was imported as found (reported, not refused). |
| `event_type` | string | required | `grabbed`, `imported`, `failed` or `deleted`. |
| `id` | string | required |  |
| `media_type` | string (or null) |  |  |
| `quality` | string (or null) |  |  |
| `title` | string | required |  |

## HistoryPage

The answer to `history`.

| Field | Type | Required | Description |
|---|---|---|---|
| `items` | list of [HistoryEntry](#historyentry) |  |  |

## HistoryRequest

`history`: what happened to a manager's titles, newest first.

| Field | Type | Required | Description |
|---|---|---|---|
| `event_type` | string (or null) |  | Only this kind: `grabbed`, `imported`, `failed` or `deleted`. |
| `limit` | integer (uint) (or null) |  | At most this many (50 if none, 200 at most). |
| `media_type` | string (or null) |  | Only this media type's; all if none. |
| `offset` | integer (uint) (or null) |  | After skipping this many. |

## HostInstallRequest

`POST /api/v1/host/install`: fetch, verify and load a `.wasm` plugin in
process (or deploy its container image when `HostMode::Kubernetes` is on).
`Self::wasm` or `Self::image`, the rest filled in over it.

| Field | Type | Required | Description |
|---|---|---|---|
| `approve` | list of string |  | Permissions the admin approved as it was installed: acting ones (`acts-with.<permission>`) and capabilities it needs. What it asks for beyond these waits for an admin's approval. |
| `id` | string | required |  |
| `image` | string (or null) |  | Container image reference (`ghcr.io/...:tag`, Kubernetes installer mode). |
| `listed` | boolean |  | Taken from a registry's index (`index::install_request`): fetched from the public internet only, never from a file or this machine. |
| `require_signature` | boolean (or null) |  | Whether to require a verified signature (`None` follows server policy). |
| `sha256` | string (or null) |  | Optional expected `sha256:<hex>` digest for `wasm`. |
| `signer` | [ExpectedSigner](#expectedsigner) (or null) |  | Optional expected cosign OIDC signer from the registry index. |
| `version` | string (or null) |  |  |
| `wasm` | string |  | OCI reference (`ghcr.io/...`), `https://` URL, or `file://` path (in-process Wasm mode). |

## HostMode

Whether the server can install and manage plugins directly.

| Value | Description |
|---|---|
| `"disabled"` |  |
| `"wasm"` |  |
| `"kubernetes"` |  |
| `"unknown"` |  |

## HostStatus

`GET /api/v1/host`: whether the in-process plugin host is active, and what
it is currently running.

| Field | Type | Required | Description |
|---|---|---|---|
| `enabled` | boolean | required |  |
| `mode` | [HostMode](#hostmode) | required |  |
| `plugins` | list of [HostedPlugin](#hostedplugin) |  |  |
| `plugins_dir` | string (or null) |  |  |
| `provided_pods` | list of string |  | With `kubernetes`: the plugins the deployment gives a pod of their own (folders, shared memory, limits), by id. Any other's is the plain one. |

## HostedPlugin

One WebAssembly plugin currently hosted in-process.

| Field | Type | Required | Description |
|---|---|---|---|
| `id` | string | required |  |
| `managed_by` | [ManagedBy](#managedby) | required |  |
| `sha256` | string | required | `sha256:<hex>` digest of the loaded `.wasm` binary. |
| `source` | string | required | OCI reference, URL, or file path the `.wasm` component came from. |
| `version` | string | required |  |

## Identified

The answer to `identify`: one per item asked about.

| Field | Type | Required | Description |
|---|---|---|---|
| `items` | list of [IdentifiedItem](#identifieditem) | required |  |

## IdentifiedItem

What one item may be, best first; none if it isn't the identifier's.

| Field | Type | Required | Description |
|---|---|---|---|
| `candidates` | list of [Candidate](#candidate) |  |  |
| `key` | string | required |  |

## IdentifyCase

A case in an identifier's corpus: these facts, this claim. A case with
no claim says the item isn't the identifier's.

| Field | Type | Required | Description |
|---|---|---|---|
| `case` | string | required |  |
| `claim` | [IdentifyClaim](#identifyclaim) (or null) |  |  |
| `facts` | [IdentifyItem](#identifyitem) | required |  |

## IdentifyClaim

What a case's best candidate must say. Its ids must be among the
candidate's, which may know more.

| Field | Type | Required | Description |
|---|---|---|---|
| `external_ids` | map of string |  |  |
| `media_type` | string | required |  |
| `min_confidence` | integer (uint8) |  |  |
| `parts` | list of string |  |  |
| `title` | string | required |  |
| `year` | integer (int32) (or null) |  |  |

## IdentifyHint

What a service knows of one item.

| Field | Type | Required | Description |
|---|---|---|---|
| `detail` | string |  | What said so, such as the release it's listed as. |
| `external_ids` | map of string |  | By scheme. |
| `key` | string | required | The item's, as asked. |

## IdentifyHints

The answer to `identify.hints`: what an outside service (a release
database by name, say) knows of the items asked, an [`IdentifyRequest`](#identifyrequest).
A manager weighs each hint into its candidates; an item the service
doesn't know has none.

| Field | Type | Required | Description |
|---|---|---|---|
| `items` | list of [IdentifyHint](#identifyhint) | required |  |

## IdentifyItem

One thing to identify, with what's known of it. Only its name is needed;
everything else is evidence.

| Field | Type | Required | Description |
|---|---|---|---|
| `external_ids` | map of string |  | Catalogue ids already known (an indexer's attributes, a sidecar), by scheme. |
| `hashes` | map of string |  | The file's hashes, by `file_hash` algorithm. |
| `key` | string | required | The caller's, to match the answer to. |
| `media_type` | string (or null) |  | The media type its history says (the request behind its grab, a category, a library folder): strong evidence, not absolute. |
| `name` | string | required | A file or release name. |
| `path` | string (or null) |  | Where it is, if it's a file the identifier can read. |
| `size_bytes` | integer (uint64) (or null) |  |  |

## IdentifyRequest

`identify`: what these files or releases are. Pure: it names, it doesn't
place (that's an import). Many items per call.

| Field | Type | Required | Description |
|---|---|---|---|
| `items` | list of [IdentifyItem](#identifyitem) | required |  |

## ImageSize

Requested image size hint on `GET /v1/images/{ref}?size=...`.

| Value | Description |
|---|---|
| `"thumb"`, `"full"` |  |
| `"card"` | A size from a newer contract is this one. |

## ImportAction

What an import did with a title.

| Value | Description |
|---|---|
| `"created"` |  |
| `"updated"` |  |
| `"unchanged"` |  |

## ImportedTitle

One title in a [`LibraryImportReport`](#libraryimportreport).

| Field | Type | Required | Description |
|---|---|---|---|
| `action` | [ImportAction](#importaction) | required |  |
| `id` | string | required | Its id with the importer. |
| `parts` | integer (uint) |  | Its parts (a series' episodes), and of those, how many are on disk. |
| `parts_on_disk` | integer (uint) |  |  |
| `profile` | string | required | The importer's profile it was given. |
| `title` | string | required |  |

## IndexerSearchRequest

`indexer.search`: find releases.

| Field | Type | Required | Description |
|---|---|---|---|
| `categories` | list of integer (int64) |  | The indexers' category numbers. |
| `external_ids` | map of string |  | IDs in other catalogues, by catalogue. |
| `limit` | integer (uint) (or null) |  |  |
| `media_type` | string (or null) |  |  |
| `offset` | integer (uint) (or null) |  |  |
| `protocol` | string (or null) |  | Only releases over this protocol (one of `protocol`'s tags). |
| `query` | string |  | Free text, such as a title and year. Empty, with no `external_ids`, it asks for the indexers' latest releases (their feed): see `IndexerSearchRequest::is_feed`. |

## IndexerSearchResponse

The answer to `indexer.search`.

| Field | Type | Required | Description |
|---|---|---|---|
| `results` | list of [Release](#release) |  |  |

## InstallKind

How a plugin is deployed.

| Value | Description |
|---|---|
| `"helm"` | Deployed via the `palantarr-plugin` Helm chart (imperatively or via GitOps). |
| `"compose"` | Deployed as a Docker Compose service. |
| `"wasm"` | Loaded in-process by `palantarr-server-wasm` as a WebAssembly component. |
| `"kubernetes"` | Deployed in Kubernetes by the opt-in in-cluster installer. |
| `"unknown"` | A deployment kind from a newer contract. |

## InstallSource

How a plugin was deployed, as reported when registering: used to tailor
update and uninstall instructions.

| Field | Type | Required | Description |
|---|---|---|---|
| `kind` | [InstallKind](#installkind) | required | How the plugin is run. |
| `name` | string (or null) |  | Helm release name (for `helm`), Compose service name (for `compose`), or how a `.wasm` plugin is managed (`ui`, `declarative`, `disk`, `followed`). |
| `namespace` | string (or null) |  | Kubernetes namespace (for `helm`). |

## IntentExtra

A string extra of an [`IntentTemplate`](#intenttemplate): its key is declared, its value
a literal or a slot.

| Field | Type | Required | Description |
|---|---|---|---|
| `key` | string | required |  |
| `value` | [ArgPart](#argpart) | required |  |

## IntentTemplate

One way a plugin starts an [`AndroidApp`](#androidapp): an explicit intent to its
package. Its action, activity, MIME type and extras' keys are the
plugin's declaration; a launch's values fill only its slots, in the data
URI and the extras' values, checked as an [`ArgTemplate`](#argtemplate)'s are.

| Field | Type | Required | Description |
|---|---|---|---|
| `action` | string (or null) |  | e.g. `android.intent.action.VIEW`; none: `MAIN_ACTION`. |
| `activity` | string (or null) |  | The activity's whole class name; none: the package's activity for the action and data, as the system finds it. |
| `data` | [ArgPart](#argpart) (or null) |  | Its data URI: a literal, or a slot after its scheme (`prefix`, e.g. `package:`). |
| `extras` | list of [IntentExtra](#intentextra) |  | Its string extras. |
| `id` | string | required | Unique within the app: what a launch names. |
| `mime` | string (or null) |  | The data's MIME type, e.g. `video/*`. |

## Item

A film, a book, a series: one thing, in terms any media type can fill in.

| Field | Type | Required | Description |
|---|---|---|---|
| `added_at` | string (date-time) (or null) |  | When it came into the library, or the newest of its files did, where the plugin knows: see `Item::arrived`. |
| `aliases` | list of [TitleAlias](#titlealias) |  | Alternate and localised titles, searched alongside `title`. |
| `artwork` | object |  | Resolved artwork URLs by semantic role (`cover`, `backdrop`, `logo`, `thumbnail`). |
| `asset_types` | list of string |  | Content types of this item's primary/playable assets (opaque strings such as `application/epub+zip` or `video/mp4`), used to match contributed `crate::Viewer`s without per-row applicability calls. |
| `available` | boolean |  | Whether the media itself is on hand, not just wanted. |
| `available_variants` | list of string |  | Which of `variants` are on hand. |
| `content_rating` | [ContentRating](#contentrating) (or null) |  | Who it suits, for the policies. None: unrated. |
| `external_ids` | map of string |  | Provider-qualified cross-plugin identifiers (`{"filmref": "4031", "titleref": "t0040310"}`). A scheme is opaque here: each is named by the catalogue plugin that owns it, and the core only compares equal pairs. |
| `fields` | object |  | Values for the media type's [`Field`](#field)s, by field id. A field may be missing; a value of the wrong kind is ignored. |
| `files` | list of [ItemFile](#itemfile) |  | The files it's in. |
| `id` | string | required | Unique within the plugin and media type, stable across calls, and the same in the library, search and requests: what an [`ItemRef`](#itemref) names. |
| `image` | string (or null) |  | A poster or cover, as a URL a browser can load or a `plugin-image:` ref. |
| `link` | string (or null) |  | Where to see it in the upstream app, if there is one. |
| `media_type` | string | required | One of the plugin's [`MediaType`](#mediatype) ids. |
| `overview` | string (or null) |  | A sentence or a paragraph about it. |
| `parts` | list of [ItemPart](#itempart) |  | Hierarchical sub-items (seasons/episodes, volumes/issues). |
| `sources` | list of [ItemSource](#itemsource) |  | Populated by the server when multiple plugins offer this same item (matched via `external_ids`). |
| `subtitle` | string (or null) |  | e.g. a year, an author, a volume. |
| `title` | string | required |  |
| `variants` | list of string |  | Named variant ids present or selectable on this item (e.g. `["hd", "4k"]`). |

## ItemFile

A file an [`Item`](#item) is in: the media itself, or what comes with it.

| Field | Type | Required | Description |
|---|---|---|---|
| `kind` | string (or null) |  | What it is beside the media itself, in the plugin's words: a `pack`, an `addon`, an `update`, an `extra`; or one of `file_kind`'s. |
| `name` | string | required | Its name, or its path within the library. |
| `parts` | list of string |  | The parts it holds, by `ItemPart::id`: a pack holds several. |
| `release` | [FileRelease](#filerelease) (or null) |  | The release it came from, when that's known. |
| `size_bytes` | integer (uint64) (or null) |  |  |
| `variant` | string (or null) |  | The variant it is, one of the item's `variants`. |

## ItemFromPlugin

One plugin's answer within a merged one, tagged with the plugin.

| Field | Type | Required | Description |
|---|---|---|---|
| `item_id` | string | required |  |
| `media_type` | string | required |  |
| `parts` | list of string |  | Optional specific part ids requested (empty = whole item), e.g. `["s1", "s2"]` or `["future"]`. |
| `plugin` | string | required |  |
| `variant` | string (or null) |  | Optional named variant requested (e.g. `4k`, `ebook`, `audiobook`). |

## ItemPart

A hierarchical part of an [`Item`](#item) (e.g. season → episode, volume → issue).

| Field | Type | Required | Description |
|---|---|---|---|
| `absolute` | integer (uint32) (or null) |  | Its number counted through the whole item, across its parents, where its source numbers it so (an episode's absolute number). |
| `available` | boolean |  | Whether this part is already on hand. |
| `id` | string | required | Stable id within the item, e.g. `s1`, `s1e3`, `vol-2`. |
| `image` | string (or null) |  | Its own picture (a season's poster, an episode's still): a `plugin-image:` ref, as an item's image is. |
| `kind` | string (or null) |  | Optional plugin-defined kind (`season`, `episode`, `volume`, `issue`). |
| `label` | string | required | Display label, e.g. `Season 1`, `Volume 2`. |
| `number` | integer (uint32) (or null) |  | Optional ordering number (season number, volume number, etc.). |
| `parts` | list of [ItemPart](#itempart) |  | Nested child parts (e.g. episodes inside a season). |
| `position` | number (double) (or null) |  | Its place among its siblings where `number` can't say it: an issue 1.5, a special between episodes. See `ItemPart::numbered`. |
| `released` | string (or null) |  | Optional release/air date (`YYYY-MM-DD`). |

## ItemRef

One item, by the plugin's own id for it, with optional variant and part selection.

| Field | Type | Required | Description |
|---|---|---|---|
| `item_id` | string | required |  |
| `media_type` | string | required |  |
| `parts` | list of string |  | Optional specific part ids requested (empty = whole item), e.g. `["s1", "s2"]` or `["future"]`. |
| `variant` | string (or null) |  | Optional named variant requested (e.g. `4k`, `ebook`, `audiobook`). |

## ItemSource

Another plugin that also offers the same [`Item`](#item) (matched by `external_ids`).

| Field | Type | Required | Description |
|---|---|---|---|
| `asset_types` | list of string |  | This copy's `Item::asset_types`: which viewers can open it. |
| `available` | boolean |  |  |
| `item_id` | string | required |  |
| `link` | string (or null) |  |  |
| `plugin` | string | required |  |

## ItemStatus

One item's request status, answering `POST /v1/requests/status`.

| Field | Type | Required | Description |
|---|---|---|---|
| `announces` | boolean |  | Its plugin says itself when its files arrive (`media.available`): no one else says it for it. |
| `item_id` | string | required |  |
| `media_type` | string | required |  |
| `message` | string (or null) |  | Optional status detail (e.g. failure reason or active download summary). |
| `parts` | list of string |  | Optional specific part ids requested (empty = whole item), e.g. `["s1", "s2"]` or `["future"]`. |
| `progress` | number (float) (or null) |  | Download/import completion percentage (`0.0..=100.0`) when `Downloading`. |
| `status` | [RequestStatus](#requeststatus) | required |  |
| `variant` | string (or null) |  | Optional named variant requested (e.g. `4k`, `ebook`, `audiobook`). |

## JobOutcome

Result returned by a plugin from `POST /v1/jobs/{id}`.

| Field | Type | Required | Description |
|---|---|---|---|
| `details` | list of string |  | All the message counts, a line each (every file a scan passed over, and why): the server keeps the last run's. |
| `message` | string | required | What it came to, in a line or two: counts, and a few examples. |
| `ok` | boolean | required |  |

## KeepRules

What a device keeps offline without being asked (`PUT
/api/v1/kept/rules`), each off until the user turns it on. What a rule
kept, a rule may remove; what's kept by hand, none does.

| Field | Type | Required | Description |
|---|---|---|---|
| `converted` | boolean |  | What the server can convert as it plays is kept converted, in place of the file, however it came to be kept: for a device that can't play every file. |
| `leave_out` | list of string |  | The kinds of a title's files (`MediaAsset::kind`, in any case) that aren't kept, however it came to be kept: by default, its other copies. A title of nothing else is kept whole. |
| `limit_bytes` | integer (uint64) |  | The most everything kept may take for a rule to keep more; past it, what a rule kept goes, the least lately opened first. |
| `requested` | boolean |  | What the user asked for, as it arrives. |
| `tags` | list of string |  | What has one of these tags, in any case. |
| `unmetered_only` | boolean |  | Nothing is fetched by itself over a network known to be metered. |

## Kept

Where a per-user collection's documents are kept.

| Value | Description |
|---|---|
| `"follows_user"` | Wherever the user is: a device's server copies them to and from the server it follows. |
| `"device_only"` | On the device they were written on, never sent anywhere (its emulator's paths, a window's size). |
| `"unknown"` | One a newer SDK names: kept on the device. |

## KeptOffline

What a device's server keeps offline (`GET /api/v1/kept`, plugin
port): for a plugin whose need of
`service::KEPT_FILES` is approved, acting
for a user who may download media, here and on the server followed.

| Field | Type | Required | Description |
|---|---|---|---|
| `items` | list of [OfflineItem](#offlineitem) | required | Every item kept, by title. |
| `keeping` | boolean | required | Whether this server keeps anything: it follows one, with a data folder. If not, `items` being empty says nothing of what was kept. |

## Launch

A launched program, as `GET /api/v1/launches/{id}` answers it.

| Field | Type | Required | Description |
|---|---|---|---|
| `dropped` | integer (uint64) |  | How many earlier lines the server no longer keeps. |
| `error` | string (or null) |  | Why it failed, when it did. |
| `exit_code` | integer (int32) (or null) |  | Its exit code, once it exited with one. |
| `id` | string | required |  |
| `lines` | list of [OutputLine](#outputline) |  | What it wrote, line by line, after the `after` asked for; the server keeps the last lines only. |
| `program` | string | required |  |
| `state` | [LaunchState](#launchstate) | required |  |
| `template` | string | required |  |

## LaunchRequest

`POST /api/v1/launches` (plugin port): run one of the plugin's approved
programs as one of its templates.

| Field | Type | Required | Description |
|---|---|---|---|
| `program` | string | required | A `Program::name` of its own. |
| `template` | string | required | An `ArgTemplate::id` of that program's. |
| `values` | map of string |  | A value for each of the template's slots, by name. |

## LaunchState

Where a [`Launch`](#launch) is.

| Value | Description |
|---|---|
| `"running"` |  |
| `"exited"` | It ended by itself: see `Launch::exit_code`. |
| `"stopped"` | Stopped by `POST /api/v1/launches/{id}/stop`. |
| `"failed"` | It couldn't be run, or waited on: see `Launch::error`. |
| `"unknown"` | A state from a newer contract. |

## LibraryCount

How big one media type's library is.

| Field | Type | Required | Description |
|---|---|---|---|
| `available` | integer (uint) | required | Of those, the ones on hand (not just wanted). |
| `browse` | [BrowseValues](#browsevalues) (or null) |  | Its field browsed by (`MediaType::browse_by`) and the field's values; none when it names none, or its items have fewer than two. |
| `media_type` | string | required |  |
| `total` | integer (uint) | required | Items in the library. |

## LibraryFacets

Counts of matching items per media type, plugin, and filterable field.

| Field | Type | Required | Description |
|---|---|---|---|
| `fields` | map of map of integer (uint) | required | Each filterable field's values (enum, tags, and text with few), with how many items have each. |
| `media_types` | map of integer (uint) | required |  |
| `plugins` | map of integer (uint) | required |  |

## LibraryImportReport

The answer to `library.import`: what it did, or (dry) would do.

| Field | Type | Required | Description |
|---|---|---|---|
| `created` | integer (uint) | required |  |
| `dry_run` | boolean | required |  |
| `from` | string | required | The plugin it came from. |
| `skipped` | integer (uint) | required | Titles with no title, left out. |
| `titles` | list of [ImportedTitle](#importedtitle) | required |  |
| `total` | integer (uint) | required |  |
| `unchanged` | integer (uint) | required |  |
| `updated` | integer (uint) | required |  |

## LibraryImportRequest

`library.import`: take on the library another manager exports
(`catalogue.export`) for the importer's media type.

| Field | Type | Required | Description |
|---|---|---|---|
| `default_profile` | string (or null) |  | The profile for a title whose own matches none; the importer's default if none. |
| `dry_run` | boolean |  | Works out what would change without changing it. |
| `from` | string (or null) |  | The plugin to import from; needed only when several export the media type. |
| `profile_map` | map of string |  | The other manager's profile names to the importer's profile ids; a name not here maps to the profile it names or its resolution suggests. |

## LibraryPage

A filtered, sorted, grouped page of the merged library (`GET
/api/v1/library/page`).

| Field | Type | Required | Description |
|---|---|---|---|
| `available_here` | boolean |  | `available` means playable from this device (kept here, or in its own library), not held by a server: the page of a device's server keeping a copy of the server it follows, as last seen there. |
| `facets` | [LibraryFacets](#libraryfacets) | required |  |
| `failures` | list of [Failure](#failure) | required |  |
| `fields` | list of [Field](#field) | required | The fields of the media types in the page. |
| `limit` | integer (uint) | required |  |
| `offset` | integer (uint) | required |  |
| `rows` | list of [LibraryRow](#libraryrow) | required |  |
| `total` | integer (uint) | required | Rows in all pages. |

## LibraryQuery

Which part of the library: one media type, or (without) all of the
plugin's.

| Field | Type | Required | Description |
|---|---|---|---|
| `media_type` | string (or null) |  |  |

## LibraryRow

One row of a paged library response (`GET /api/media/v1/library/page`).

| Field | Type | Required | Description |
|---|---|---|---|
| `added_at` | string (date-time) (or null) |  | When it came into the library, or the newest of its files did, where the plugin knows: see `Item::arrived`. |
| `aliases` | list of [TitleAlias](#titlealias) |  | Alternate and localised titles, searched alongside `title`. |
| `artwork` | object |  | Resolved artwork URLs by semantic role (`cover`, `backdrop`, `logo`, `thumbnail`). |
| `asset_types` | list of string |  | Content types of this item's primary/playable assets (opaque strings such as `application/epub+zip` or `video/mp4`), used to match contributed `crate::Viewer`s without per-row applicability calls. |
| `available` | boolean |  | Whether the media itself is on hand, not just wanted. |
| `available_variants` | list of string |  | Which of `variants` are on hand. |
| `content_rating` | [ContentRating](#contentrating) (or null) |  | Who it suits, for the policies. None: unrated. |
| `external_ids` | map of string |  | Provider-qualified cross-plugin identifiers (`{"filmref": "4031", "titleref": "t0040310"}`). A scheme is opaque here: each is named by the catalogue plugin that owns it, and the core only compares equal pairs. |
| `fields` | object |  | Values for the media type's [`Field`](#field)s, by field id. A field may be missing; a value of the wrong kind is ignored. |
| `files` | list of [ItemFile](#itemfile) |  | The files it's in. |
| `group` | string (or null) |  |  |
| `id` | string | required | Unique within the plugin and media type, stable across calls, and the same in the library, search and requests: what an [`ItemRef`](#itemref) names. |
| `image` | string (or null) |  | A poster or cover, as a URL a browser can load or a `plugin-image:` ref. |
| `link` | string (or null) |  | Where to see it in the upstream app, if there is one. |
| `media_type` | string | required | One of the plugin's [`MediaType`](#mediatype) ids. |
| `overview` | string (or null) |  | A sentence or a paragraph about it. |
| `parts` | list of [ItemPart](#itempart) |  | Hierarchical sub-items (seasons/episodes, volumes/issues). |
| `plugin` | string | required |  |
| `progress` | [ProgressItem](#progressitem) (or null) |  | Where the user got to in it, on a shelf of what they started or finished. |
| `sources` | list of [ItemSource](#itemsource) |  | Populated by the server when multiple plugins offer this same item (matched via `external_ids`). |
| `subtitle` | string (or null) |  | e.g. a year, an author, a volume. |
| `title` | string | required |  |
| `variants` | list of string |  | Named variant ids present or selectable on this item (e.g. `["hd", "4k"]`). |

## LibrarySummary

Counts per media type (`GET /api/v1/library/summary`).

| Field | Type | Required | Description |
|---|---|---|---|
| `counts` | list of [LibraryCount](#librarycount) | required | One per media type a library-capable plugin offers, by id; a type with nothing in it yet counts zero. |
| `failures` | list of [Failure](#failure) | required | Plugins that didn't answer: their types' counts are short by theirs. |

## ListItem

One line of a list fill.

| Field | Type | Required | Description |
|---|---|---|---|
| `at` | string (date-time) (or null) |  | When it happens, if it's dated: the shell shows it in the viewer's own terms ("Tomorrow", "Fri 28 Nov"). |
| `image` | string (or null) |  | A URL a browser can load. |
| `item` | [ListedItem](#listeditem) (or null) |  | The title it's about, if it's one of the plugin's: the line is shown only to who the policies let see that. A line naming a title the plugin has without it is shown to everyone. |
| `link` | string (or null) |  | An app route, or a URL opened outside the app. |
| `subtitle` | string (or null) |  |  |
| `title` | string | required |  |

## ListedItem

The title a [`ListItem`](#listitem) is about, as the policies are asked of it.

| Field | Type | Required | Description |
|---|---|---|---|
| `content_rating` | [ContentRating](#contentrating) (or null) |  |  |
| `fields` | object |  |  |
| `id` | string | required |  |
| `media_type` | string | required |  |

## LivePlugin

A live plugin, as `GET /api/v1/plugins` lists it.

| Field | Type | Required | Description |
|---|---|---|---|
| `acts_with` | list of string |  | Permissions beyond a user's everyday ones (browsing, requests, their own settings, downloads, keeping offline) this plugin uses on the plugin API when it acts for a user who has them, by name (`manage_plugins`, `manage_users`, `approve_requests`, `run_fixes`). Each needs an admin's approval; without it the plugin acts with the everyday ones. |
| `allowed_hosts` | list of string |  | Extra outbound hostnames (e.g. `api.example.com`) an in-process `.wasm` plugin may contact beyond its configured URL settings and the server. |
| `api_version` | string | required | The contract version it speaks: `API_VERSION`. |
| `artwork_from_files` | boolean |  | It takes art from a title's own files, for a lookup naming its `item`. Pages ask by `external_ids` alone, so with this and no `artwork_schemes` they never ask it. |
| `artwork_roles` | list of [ArtworkRole](#artworkrole) |  | Artwork roles this plugin can resolve via `service::ARTWORK`. |
| `artwork_schemes` | list of string |  | External-id schemes this plugin resolves artwork for (e.g. `filmref`, `showref`). |
| `checks` | list of [PluginCheck](#plugincheck) |  | Checks of its own for the Doctor, answered at `GET /v1/checks/{id}`. |
| `connect` | list of string |  | The origins its screens reach from the browser (`https://host[:port]`, e.g. where a model's weights are). A framed screen gets no network but these, and only when the plugin is signed; an in-app screen is the app's own and isn't held to them. Shown to admins on the plugins page. |
| `data_version` | integer (uint32) |  | The version of what it keeps in the server's store: raised when a version of the plugin before this one couldn't read it. The server refuses an older version of the plugin once this one has written, and asks this one to bring what's there forward (`POST /v1/data/bring-forward`). |
| `datasets` | list of [Dataset](#dataset) |  | Structured tabular datasets (metrics, inventory, status rows) exposed at `GET /v1/datasets/{id}` for Reports and self-service queries. |
| `docs` | list of [Doc](#doc) |  | Documentation pages, served under `GET /v1/docs/{path}`. |
| `file_sets` | list of [FileSet](#fileset) |  | Files it needs and doesn't ship, which any server fetches, checks and keeps for it, once an admin approves each set. |
| `fills` | list of [Fill](#fill) |  | What it puts in slots: the shell's (`SHELL_SLOTS`) or other plugins'. |
| `frontends` | list of [PremadeFrontend](#premadefrontend) |  | Premade custom frontend (portal) templates this plugin supplies for one-click admin setup. |
| `id` | string | required | Unique among the plugins on one server, e.g. `demo-books`. |
| `install` | [InstallSource](#installsource) (or null) |  | How this plugin was deployed, if known. |
| `jobs` | list of [ScheduledJob](#scheduledjob) |  | Scheduled background jobs the core runs once across the cluster (`POST /v1/jobs/{id}`). |
| `last_seen_secs` | integer (uint64) |  | Seconds since it last registered (its heartbeat). |
| `media_types` | list of [MediaType](#mediatype) | required | The kinds of media it handles. |
| `media_volume` | boolean |  | It works on files on the shared media volume (`/media`), read and written: deployments mount it there. |
| `name` | string | required | Shown in the UI, e.g. `Demo books`. |
| `names_users` | list of [NamesUsers](#namesusers) |  | The collections of its own that name users: each given to them by `take`, or why it isn't theirs. |
| `needs` | list of [NeededCapability](#neededcapability) |  | Generic inter-plugin capabilities this plugin asks the broker to call (`POST /api/v1/broker/call`). |
| `off` | string (or null) |  | Why it's off, and where an admin turns it on: absent when it's on. One off adds nothing to the app. |
| `offers` | list of [OfferedCapability](#offeredcapability) |  | The services it offers: the core's (`service`) and other plugins' (`POST /v1/capabilities/{capability}`). |
| `on_devices` | [OnDevices](#ondevices) |  | Whether a device keeping a copy of its server runs this plugin itself, and who puts it there. The server hands it the plugin's WebAssembly module (`GET /v1/module`; one it hosts, the module it runs). For one that needs no more than the plugin API: on a device nothing else is approved, and the hosts it names stay shut. |
| `programs` | list of [Program](#program) |  | Programs outside palantarr it runs, once an admin approves each, through the launcher of a server on the user's own machine (`POST /api/v1/launches`). |
| `prompts` | list of [SuggestedPrompt](#suggestedprompt) |  | Starter prompts for an assistant plugin (one offering `llm`) to suggest, e.g. a book plugin's "Suggest me a novel like …". Unused when no such plugin is installed. |
| `replaces` | list of string |  | The plugins, by id, whose stored data it can take over: it reads their collections as its own, its `data_version` goes on from theirs, and it answers `POST /v1/data/bring-forward`. An admin says when, with the other stopped. |
| `reports` | list of [PluginReport](#pluginreport) |  | Canned report templates contributed by this plugin, shown in Reports. |
| `requires` | list of string |  | What of the contract it can't do without, by name (`crate::features`): a server that lacks one refuses it, rather than drop what it doesn't know. The SDK names what's declared here that has a name; a plugin adds what only its code relies on. |
| `settings` | list of [Setting](#setting) |  | What it needs set to work: see `settings`. |
| `sidebar_groups` | list of [SidebarGroup](#sidebargroup) |  | Named sidebar groups this plugin declares for organizing views. |
| `slots` | list of [Slot](#slot) |  | Slots it offers in its own screens, for other plugins to fill. |
| `store_bounds` | list of [StoreBound](#storebound) |  | The collections of its storage it can fill again, and how much each may take: past it, what was used longest ago is let go. |
| `store_indexes` | list of [StoreIndex](#storeindex) |  | Indexes on its storage, for the fields its queries filter on. |
| `subscriptions` | list of string |  | Event kinds this plugin subscribes to (`POST /v1/events`), supporting exact names, prefix wildcards (`media.*`), or `*`. |
| `trust` | [PluginTrustView](#plugintrustview) (or null) |  | Whether it's signed, and by a signer the deployment trusts: what the server tells someone who may manage plugins. |
| `upstream` | [Upstream](#upstream) (or null) |  | Where the outside tool it talks to usually runs, when that isn't the public internet: a deployment that limits its way out (the chart's network policies) has to be given that address. |
| `user_collections` | list of [UserCollection](#usercollection) |  | How its per-user collections travel between a device's server and the server it follows: each follows the user, keeping both copies on a conflict, unless declared here. |
| `user_data` | boolean |  | It adds to what a user takes away with them, and takes it back (`POST /v1/user-data/take`, `/bring-doc` and `/bring`). |
| `uses` | list of [Use](#use) |  | What it's for, as the Plugins page says it and filters by; what it offers implies more (see `Manifest::uses`). |
| `version` | string | required | The plugin's own version. |
| `view_groups` | map of string |  | Optional mapping from this plugin's `view.id` to a sidebar group id (unqualified `"<group_id>"` for a group declared by this plugin, or `"<plugin>:<group_id>"` for a `shareable` group declared by another plugin). |
| `viewers` | list of [Viewer](#viewer) |  | Media viewers contributed by this plugin, matched against item asset content types. |
| `views` | list of [View](#view) |  | Places it adds to the app: a sidebar entry each, and the UI behind it. |

## LlmAnswer

The answer to `llm`.

| Field | Type | Required | Description |
|---|---|---|---|
| `connection` | string |  | Which of the assistant's connections answered. |
| `json` | any |  | The JSON object in `text`, when one was asked for. |
| `model` | string |  |  |
| `text` | string |  |  |
| `tokens` | integer (uint64) (or null) |  | Tokens used, as the model's provider reported them. |

## LlmRequest

`llm`: a question for a language model, routed by its `task`.

| Field | Type | Required | Description |
|---|---|---|---|
| `json` | boolean |  | Answer with a JSON object (in `LlmAnswer::json`). |
| `max_tokens` | integer (uint32) (or null) |  |  |
| `prompt` | string | required |  |
| `system` | string (or null) |  | The instructions, apart from the prompt. |
| `task` | string | required | What it's for (`identify`, `digest`, `report`): the assistant's connections serve tasks by this name. |

## Logged

A record and when it was logged.

| Field | Type | Required | Description |
|---|---|---|---|
| `at` | string (date-time) | required |  |
| `fields` | map of string | required | Each field by its `Display`, a sensitive one `REDACTED`. |
| `level` | string | required | `debug`, `info`, `warn` or `error`. |
| `message` | string | required |  |

## ManagedBy

How an in-process `.wasm` plugin is managed.

| Value | Description |
|---|---|
| `"unknown"` |  |
| `"ui"` | Installed through the Plugins page (stored under `/data/plugins/`). |
| `"declarative"` | Reconciled on startup from `PALANTARR_PLUGINS` (locked in the UI). |
| `"disk"` | Pre-mounted on disk under `PALANTARR_PLUGINS_DIR` (read-only). |
| `"followed"` | Taken from the server a device follows (`Manifest::on_devices`), and kept as it is there. |

## Manifest

What a plugin is and what it can do.

| Field | Type | Required | Description |
|---|---|---|---|
| `acts_with` | list of string |  | Permissions beyond a user's everyday ones (browsing, requests, their own settings, downloads, keeping offline) this plugin uses on the plugin API when it acts for a user who has them, by name (`manage_plugins`, `manage_users`, `approve_requests`, `run_fixes`). Each needs an admin's approval; without it the plugin acts with the everyday ones. |
| `allowed_hosts` | list of string |  | Extra outbound hostnames (e.g. `api.example.com`) an in-process `.wasm` plugin may contact beyond its configured URL settings and the server. |
| `api_version` | string | required | The contract version it speaks: `API_VERSION`. |
| `artwork_from_files` | boolean |  | It takes art from a title's own files, for a lookup naming its `item`. Pages ask by `external_ids` alone, so with this and no `artwork_schemes` they never ask it. |
| `artwork_roles` | list of [ArtworkRole](#artworkrole) |  | Artwork roles this plugin can resolve via `service::ARTWORK`. |
| `artwork_schemes` | list of string |  | External-id schemes this plugin resolves artwork for (e.g. `filmref`, `showref`). |
| `checks` | list of [PluginCheck](#plugincheck) |  | Checks of its own for the Doctor, answered at `GET /v1/checks/{id}`. |
| `connect` | list of string |  | The origins its screens reach from the browser (`https://host[:port]`, e.g. where a model's weights are). A framed screen gets no network but these, and only when the plugin is signed; an in-app screen is the app's own and isn't held to them. Shown to admins on the plugins page. |
| `data_version` | integer (uint32) |  | The version of what it keeps in the server's store: raised when a version of the plugin before this one couldn't read it. The server refuses an older version of the plugin once this one has written, and asks this one to bring what's there forward (`POST /v1/data/bring-forward`). |
| `datasets` | list of [Dataset](#dataset) |  | Structured tabular datasets (metrics, inventory, status rows) exposed at `GET /v1/datasets/{id}` for Reports and self-service queries. |
| `docs` | list of [Doc](#doc) |  | Documentation pages, served under `GET /v1/docs/{path}`. |
| `file_sets` | list of [FileSet](#fileset) |  | Files it needs and doesn't ship, which any server fetches, checks and keeps for it, once an admin approves each set. |
| `fills` | list of [Fill](#fill) |  | What it puts in slots: the shell's (`SHELL_SLOTS`) or other plugins'. |
| `frontends` | list of [PremadeFrontend](#premadefrontend) |  | Premade custom frontend (portal) templates this plugin supplies for one-click admin setup. |
| `id` | string | required | Unique among the plugins on one server, e.g. `demo-books`. |
| `jobs` | list of [ScheduledJob](#scheduledjob) |  | Scheduled background jobs the core runs once across the cluster (`POST /v1/jobs/{id}`). |
| `media_types` | list of [MediaType](#mediatype) | required | The kinds of media it handles. |
| `media_volume` | boolean |  | It works on files on the shared media volume (`/media`), read and written: deployments mount it there. |
| `name` | string | required | Shown in the UI, e.g. `Demo books`. |
| `names_users` | list of [NamesUsers](#namesusers) |  | The collections of its own that name users: each given to them by `take`, or why it isn't theirs. |
| `needs` | list of [NeededCapability](#neededcapability) |  | Generic inter-plugin capabilities this plugin asks the broker to call (`POST /api/v1/broker/call`). |
| `offers` | list of [OfferedCapability](#offeredcapability) |  | The services it offers: the core's (`service`) and other plugins' (`POST /v1/capabilities/{capability}`). |
| `on_devices` | [OnDevices](#ondevices) |  | Whether a device keeping a copy of its server runs this plugin itself, and who puts it there. The server hands it the plugin's WebAssembly module (`GET /v1/module`; one it hosts, the module it runs). For one that needs no more than the plugin API: on a device nothing else is approved, and the hosts it names stay shut. |
| `programs` | list of [Program](#program) |  | Programs outside palantarr it runs, once an admin approves each, through the launcher of a server on the user's own machine (`POST /api/v1/launches`). |
| `prompts` | list of [SuggestedPrompt](#suggestedprompt) |  | Starter prompts for an assistant plugin (one offering `llm`) to suggest, e.g. a book plugin's "Suggest me a novel like …". Unused when no such plugin is installed. |
| `replaces` | list of string |  | The plugins, by id, whose stored data it can take over: it reads their collections as its own, its `data_version` goes on from theirs, and it answers `POST /v1/data/bring-forward`. An admin says when, with the other stopped. |
| `reports` | list of [PluginReport](#pluginreport) |  | Canned report templates contributed by this plugin, shown in Reports. |
| `requires` | list of string |  | What of the contract it can't do without, by name (`crate::features`): a server that lacks one refuses it, rather than drop what it doesn't know. The SDK names what's declared here that has a name; a plugin adds what only its code relies on. |
| `settings` | list of [Setting](#setting) |  | What it needs set to work: see `settings`. |
| `sidebar_groups` | list of [SidebarGroup](#sidebargroup) |  | Named sidebar groups this plugin declares for organizing views. |
| `slots` | list of [Slot](#slot) |  | Slots it offers in its own screens, for other plugins to fill. |
| `store_bounds` | list of [StoreBound](#storebound) |  | The collections of its storage it can fill again, and how much each may take: past it, what was used longest ago is let go. |
| `store_indexes` | list of [StoreIndex](#storeindex) |  | Indexes on its storage, for the fields its queries filter on. |
| `subscriptions` | list of string |  | Event kinds this plugin subscribes to (`POST /v1/events`), supporting exact names, prefix wildcards (`media.*`), or `*`. |
| `upstream` | [Upstream](#upstream) (or null) |  | Where the outside tool it talks to usually runs, when that isn't the public internet: a deployment that limits its way out (the chart's network policies) has to be given that address. |
| `user_collections` | list of [UserCollection](#usercollection) |  | How its per-user collections travel between a device's server and the server it follows: each follows the user, keeping both copies on a conflict, unless declared here. |
| `user_data` | boolean |  | It adds to what a user takes away with them, and takes it back (`POST /v1/user-data/take`, `/bring-doc` and `/bring`). |
| `uses` | list of [Use](#use) |  | What it's for, as the Plugins page says it and filters by; what it offers implies more (see `Manifest::uses`). |
| `version` | string | required | The plugin's own version. |
| `view_groups` | map of string |  | Optional mapping from this plugin's `view.id` to a sidebar group id (unqualified `"<group_id>"` for a group declared by this plugin, or `"<plugin>:<group_id>"` for a `shareable` group declared by another plugin). |
| `viewers` | list of [Viewer](#viewer) |  | Media viewers contributed by this plugin, matched against item asset content types. |
| `views` | list of [View](#view) |  | Places it adds to the app: a sidebar entry each, and the UI behind it. |

## Me

Who a plugin is acting for, as `GET /api/v1/me` (plugin port) says.

| Field | Type | Required | Description |
|---|---|---|---|
| `group` | string |  | Their group now. |
| `id` | string | required |  |
| `name` | string |  |  |
| `permissions` | list of string |  |  |

## MediaAsset

One downloadable file or sidecar asset belonging to a media item.

| Field | Type | Required | Description |
|---|---|---|---|
| `content_type` | string | required |  |
| `converts` | string (or null) |  | The id of the asset, listed beside it, that this is converted from as it plays, for who can't play that one: only to play, never downloaded, and kept only if it's `keepable`. It's asked for in parts, each `GET /v1/asset/{id}/{part}`: an `application/vnd.apple.mpegurl` one is a playlist at `index.m3u8`, naming the others relative to itself. |
| `filename` | string | required | Suggested download filename (sanitized by the server before serving or zipping). |
| `id` | string | required | Opaque plugin-scoped asset identifier passed back to `GET /v1/asset/{id}`. |
| `inside` | string (or null) |  | The id of the asset these bytes are also inside, listed beside it (an archive's entries and pages). Setting it promises that all the media in that asset is listed too, each part answered by its own id: who keeps the parts needn't keep the asset. With any of it unlisted (too big to unpack, or of a format the lister doesn't know), no part sets this, and the asset is kept as well. What comes with media and isn't any (a readme, art, sidecar metadata) may go unlisted: only the asset itself has every byte. |
| `keepable` | boolean |  | One that `converts` can be kept by a device, whole, for playing with the server out of reach: its part `AssetParts::NAME` lists the others. |
| `kind` | string (or null) |  | What its file is beside the media itself, as `ItemFile::kind` says; none, the media. |
| `language` | string (or null) |  |  |
| `part_id` | string (or null) |  |  |
| `role` | [AssetRole](#assetrole) | required |  |
| `size_bytes` | integer (uint64) (or null) |  |  |
| `version` | string (or null) |  | Which bytes these are: another when they change, compared only for being the same. A hash already held, or `file_version`; none when that isn't known, and nobody takes them for unchanged. |

## MediaAvailable

`media.available`: an item's files are in the library. Its paths are
relative to the media root, the folder each manager's library is a
folder of (`/media/library`): a manager's own folder comes first.

| Field | Type | Required | Description |
|---|---|---|---|
| `artwork` | list of [Artwork](#artwork) |  | Its images, to keep beside it. |
| `dir` | string (or null) |  | The item's folder, relative to the media root. |
| `external_ids` | map of string |  | IDs in other catalogues, by catalogue. |
| `files` | list of [ArrivedFile](#arrivedfile) |  | The files that arrived, relative to the media root. |
| `genres` | list of string |  |  |
| `overview` | string (or null) |  |  |
| `quality` | string (or null) |  | A quality label, e.g. a resolution. |
| `rating` | number (double) (or null) |  |  |
| `size_bytes` | integer (uint64) (or null) |  |  |
| `title` | string | required |  |
| `year` | integer (int32) (or null) |  |  |

## MediaRemoveRequest

`media.remove`: take a title, or a part of it, out of the library.

| Field | Type | Required | Description |
|---|---|---|---|
| `approved_by` | string (or null) |  |  |
| `delete_files` | boolean |  | Its files too (recycled, where the provider keeps a bin); kept if not asked. |
| `external_ids` | map of string |  |  |
| `id` | string (or null) |  | The removal request it carries out (not the title: that's `item_id`), who asked for it and who approved it. |
| `item_id` | string | required | The title's id, as its provider gave it. |
| `media_type` | string | required |  |
| `part` | string (or null) |  | Only this part of it (a season, ...), for a provider with parts. |
| `plugin` | string (or null) |  | Only this plugin is to act on it. |
| `reason` | string (or null) |  |  |
| `requester` | string (or null) |  |  |
| `title` | string (or null) |  |  |

## MediaRemoved

`media.removed`: a title, or a part of it, left the library.

| Field | Type | Required | Description |
|---|---|---|---|
| `delete_files` | boolean |  | Whether its files were deleted (recycled), or only forgotten. |
| `part` | string (or null) |  | The part removed: absent, all of it. |
| `reason` | string (or null) |  | Why, as the removal said. |
| `title` | string | required |  |

## MediaType

A kind of media, e.g. films. Two plugins may offer the same id (an
integration with another app and a native films plugin); the UI groups them together, and
takes the icon and each field from the first plugin (by id) that has one, a field's
options from all of them. Where they declare a field differently is a
`FieldConflict` (`field_conflicts`).

| Field | Type | Required | Description |
|---|---|---|---|
| `browse_by` | string (or null) |  | The id of the one of its `fields` a library of it is browsed by (`genre`): one it offers to filter and group by, of a short, settled set of values, not one that grows with the library (`author`). The sidebar lists the field's values under the library, each opening it filtered to that value; each user can turn it off. It's the one most of the type's plugins name, of as many the first's (by id). None: it isn't split; a plugin offering a library names one. |
| `fields` | list of [Field](#field) |  | What this type's [`Item`](#item)s carry in `Item::fields`, so the UI can show, filter, sort and group by them knowing nothing of the type. |
| `icon` | string (or null) |  | An icon the browser can show without reaching the plugin: a `data:` URL, usually a small SVG. The UI has a generic one for types without. |
| `id` | string | required | e.g. `movie`, `series`, `book`, `comic`. |
| `name` | string | required | Plural, as shown in the UI, e.g. `Movies`. |
| `tables` | list of [UserTable](#usertable) |  | Tables of a user's own titles of this type, as another program imports them: in what they take away of theirs. |
| `variants` | list of [Variant](#variant) |  | Named variants selectable on requests or carried on items (e.g. `4k`, `ebook`). |

## MediaTypeView

A media type as the live plugins offer it, merged (`GET /api/v1/media-types`).

| Field | Type | Required | Description |
|---|---|---|---|
| `browse_by` | string (or null) |  | The id of the one of its `fields` a library of it is browsed by (`genre`): one it offers to filter and group by, of a short, settled set of values, not one that grows with the library (`author`). The sidebar lists the field's values under the library, each opening it filtered to that value; each user can turn it off. It's the one most of the type's plugins name, of as many the first's (by id). None: it isn't split; a plugin offering a library names one. |
| `fields` | list of [Field](#field) |  | What this type's [`Item`](#item)s carry in `Item::fields`, so the UI can show, filter, sort and group by them knowing nothing of the type. |
| `icon` | string (or null) |  | An icon the browser can show without reaching the plugin: a `data:` URL, usually a small SVG. The UI has a generic one for types without. |
| `id` | string | required | e.g. `movie`, `series`, `book`, `comic`. |
| `name` | string | required | Plural, as shown in the UI, e.g. `Movies`. |
| `plugins` | list of string | required | The ids of the plugins offering it. |
| `services` | list of string | required | The services those plugins offer for it, merged. |
| `tables` | list of [UserTable](#usertable) |  | Tables of a user's own titles of this type, as another program imports them: in what they take away of theirs. |
| `variants` | list of [Variant](#variant) |  | Named variants selectable on requests or carried on items (e.g. `4k`, `ebook`). |

## MergeRequest

What `POST /v1/collections/{collection}/merge` is sent: a document of
the user's that the device and the server both changed, in a collection
declaring `OnConflict::AskPlugin`.

| Field | Type | Required | Description |
|---|---|---|---|
| `device` | [SyncedCopy](#syncedcopy) | required | The device's copy. |
| `key` | string | required |  |
| `server` | [SyncedCopy](#syncedcopy) | required | The server's copy. |

## Merged

The answer to a merge: the document to keep on both sides; absent,
it's deleted.

| Field | Type | Required | Description |
|---|---|---|---|
| `body` | string (or null) |  |  |

## MergedCalendar

Every calendar-capable plugin's entries in a range, in date order.

| Field | Type | Required | Description |
|---|---|---|---|
| `end` | string (date) | required |  |
| `entries` | list of [CalendarEntryFromPlugin](#calendarentryfromplugin) | required |  |
| `failures` | list of [Failure](#failure) | required |  |
| `start` | string (date) | required |  |

## MergedSearch

Every search-capable plugin's results, each plugin's in its own order.

| Field | Type | Required | Description |
|---|---|---|---|
| `failures` | list of [Failure](#failure) | required |  |
| `results` | list of [SearchResultFromPlugin](#searchresultfromplugin) | required |  |

## NamesUsers

A collection of the plugin's own that names users.

| Field | Type | Required | Description |
|---|---|---|---|
| `collection` | string | required |  |
| `label` | string |  | What's given of it, as its user calls it (`What you asked for`): they may leave it out. Unsaid, its name in words. |
| `not_theirs` | string (or null) |  | Why what it says of a user isn't given to them (an admin's rule for them, say), as they're told; absent: `take` gives it. |

## NeededCapability

A generic capability this plugin asks the core broker to call on its behalf.

| Field | Type | Required | Description |
|---|---|---|---|
| `capability` | string | required | Capability identifier matching an offering plugin's `OfferedCapability::capability`. |
| `media_types` | list of string |  | Optional media-type scope (empty means any media type). |
| `mode` | [DispatchMode](#dispatchmode) |  | How the plugin calls it: one answer, or every provider's. |
| `reason` | string (or null) |  | Short explanation shown to admins when reviewing inter-plugin grants. |
| `required` | boolean |  | The plugin can't do its job without it: the Doctor warns while no live plugin offers it. |

## NeededFile

A file of one of the plugin's own sets.

| Field | Type | Required | Description |
|---|---|---|---|
| `path` | string | required | The file's `path` in it. |
| `set` | string | required | The set's `name`. |

## OfferedCapability

A generic capability this plugin implements at `POST /v1/capabilities/{capability}`.
Payloads pass through the core unread; shapes are agreed by the offering
and consuming plugins (or shared helper crates).

| Field | Type | Required | Description |
|---|---|---|---|
| `cache_secs` | integer (uint32) (or null) |  | How long, in seconds, the server may keep an answer, for a service it keeps answers to (the library, request statuses, a policy's verdicts): longer for one that changes rarely. Unset, the server's own lifetime. |
| `capability` | string | required | Capability identifier, e.g. `indexer.search`, `download.submit`, `metadata.enrich`. |
| `everyones` | boolean |  | Its answers are the same whoever asks: the server may ask once, for one user, and answer the others from it. Unset, what one user was answered is never another's. |
| `media_types` | list of string |  | Media types this offer applies to: empty, the plugin's own (any, for a plugin of none). |
| `personal` | boolean |  | Its answers come from what the plugin's one upstream account did, so they're one user's: the server asks it only for the user whose account an admin said that is, and never for a plugin asking as itself. |
| `priority` | integer (int32) |  | Dispatch priority: lower numbers are tried first; ties break by plugin id. |
| `tags` | list of string |  | Optional routing tags (e.g. a protocol from `protocol`, or `subtitle`). |

## OfflineItem

One item kept offline, as a plugin reads it.

| Field | Type | Required | Description |
|---|---|---|---|
| `fields` | object |  | Its values for its media type's fields, by field id. |
| `files` | list of [MediaAsset](#mediaasset) | required | Its files, each with its `size_bytes` as kept. |
| `item_id` | string | required |  |
| `kept_at` | string (date-time) | required | When this copy of it was kept: another once it's kept again. |
| `media_type` | string | required |  |
| `plugin` | string | required | The plugin that has it on the server followed. |
| `ready` | boolean | required | Whether its files can be read now. One that's kept and can't be (a file is gone, its plugin runs on this device itself) is still kept. |
| `title` | string | required |  |

## OnConflict

How a document changed on both the device and the server is settled.

| Value | Description |
|---|---|
| `"keep_both"` | The server's copy keeps the key; the device's is kept beside it, on both sides, at `<key>#conflict-<YYYYMMDDTHHMMSS.mmmZ>` (its write time, `conflict_key`), for the plugin to find and the user to pick. |
| `"newest_wins"` | The copy written last wins; the other is dropped. |
| `"ask_plugin"` | The plugin is given both copies (`POST /v1/collections/{collection}/merge`) and answers with the one to keep. |
| `"unknown"` | One a newer SDK names: kept both. |

## OnDevices

How a plugin is used on a device that keeps a copy of its server
(`Manifest::on_devices`).

| Value | Description |
|---|---|
| `"no"` | Only on the server. |
| `"always"` | Each device takes it by itself, and each later version, so its screens work with the server out of reach. |
| `"on_request"` | Offered: the device's user installs it, and each later version. For one that's given something of the device's, its folders say. |
| `"on_request_for_shared_folders"` | The same, for files other programs keep on the device: one whose system hides those from the app isn't offered it. |
| `"unknown"` | One a newer SDK names: no device takes it. |

## OutputLine

One line a launched program wrote.

| Field | Type | Required | Description |
|---|---|---|---|
| `n` | integer (uint64) | required | Its number, from 1: ask `?after=` the last one read for the rest. |
| `stderr` | boolean |  | Whether it went to standard error, not standard output. |
| `text` | string | required | The line, without its ending; cut short past the server's limit. |

## OwnCopyFailed

`own-copy.failed`: copies of what's a user's to their own storage have
failed for a while. Said once, until one is made.

| Field | Type | Required | Description |
|---|---|---|---|
| `owner` | string | required | Whose (a user id). |
| `since` | string (date-time) | required | When the first of them failed. Why is said to them alone, in the app. |
| `storage` | string | required | The kind of storage, as it's called. |

## ParamKind

What kind of value a [`WidgetParam`](#widgetparam) accepts.

| Value | Description |
|---|---|
| `"text"`, `"number"`, `"bool"`, `"select"` |  |
| `"unknown"` | A kind from a newer contract: edited as text. |

## ParamOption

One choice of those a setting or a widget parameter has.

| Field | Type | Required | Description |
|---|---|---|---|
| `group` | string (or null) |  | The heading it's listed under, with the others of its group. |
| `label` | string | required |  |
| `value` | string | required |  |

## PartsFit

What a release of parts brings.

| Field | Type | Required | Description |
|---|---|---|---|
| `covered` | integer (uint32) | required | The wanted parts it has. |
| `wanted` | integer (uint32) | required | How many are wanted. |
| `whole` | boolean |  | Whether it's the whole (a season pack). |

## PlainFile

Bytes a document keeps that are a file by themselves.

| Field | Type | Required | Description |
|---|---|---|---|
| `field` | string (or null) |  | The document's top-level field holding it in base64; absent: it's the file the document names (its `file`). |
| `name` | string | required | What it's called, for the program that reads it. |

## PluginCheck

A check a plugin declares for the Doctor: something only it can test,
such as whether the service it fronts answers. A failing one is always a
warning.

| Field | Type | Required | Description |
|---|---|---|---|
| `id` | string | required | Unique within the plugin: lower-case letters, digits and hyphens. |
| `label` | string | required |  |

## PluginEvent

A stamped event published on the server's event stream (delivered to
subscribed plugins at `POST /v1/events` and browsers over SSE `GET /api/v1/events`).

| Field | Type | Required | Description |
|---|---|---|---|
| `at` | string (date-time) | required |  |
| `id` | string | required |  |
| `item_id` | string (or null) |  |  |
| `kind` | string | required |  |
| `media_type` | string (or null) |  |  |
| `payload` | any |  |  |
| `plugin` | string | required |  |
| `users` | list of string |  |  |

## PluginReport

A canned report template contributed by a plugin, shown in the Reports UI.

| Field | Type | Required | Description |
|---|---|---|---|
| `description` | string (or null) |  |  |
| `id` | string | required | Unique within the plugin: lower-case letters, digits and hyphens. |
| `name` | string | required | Report display name. |
| `needs` | string (or null) |  | Optional permission required to see this report. |
| `personal` | boolean |  | It's of what the plugin's one upstream account did (its dataset's `personal` fields): shown only to the user whose account an admin said that is. |
| `spec` | any | required | Declarative report definition (`render`, `series`, optional `media_type` or `time_range`) executed by the Reports plugin over library, calendar, or plugin datasets. |

## PluginTrustView

Signature verification and UI isolation state for one plugin.

| Field | Type | Required | Description |
|---|---|---|---|
| `digest` | string (or null) |  |  |
| `effective_in_app` | boolean | required |  |
| `identity` | string (or null) |  |  |
| `issuer` | string (or null) |  |  |
| `signed` | boolean | required |  |
| `trusted_signer` | boolean |  | Signed by a signer the deployment trusts: only then does a signature earn the in-app default (and the origins it declares). |
| `ui_mode` | [PluginUiMode](#pluginuimode) | required |  |

## PluginUiMode

Admin UI isolation preference for a plugin's screens.

| Value | Description |
|---|---|
| `"default"` | In-app when signed, framed when unsigned. |
| `"in_app"` | Always run screens in-app (same-origin web component). |
| `"framed"` | Always run screens in a sandboxed iframe. |

## PolicyAnswer

A policy's answer: one verdict per item asked about, in order.

| Field | Type | Required | Description |
|---|---|---|---|
| `allowed` | list of boolean | required |  |

## PolicyItem

One item a policy is asked about: who has it, what it is, its rating, and
its plugin-declared fields (for field-based content limits).

| Field | Type | Required | Description |
|---|---|---|---|
| `content_rating` | [ContentRating](#contentrating) (or null) |  |  |
| `fields` | object |  | Plugin-declared item fields (`genre`, `tag`, `streaming_service`, etc.), forwarded so policy plugins can enforce general content limits. |
| `item_id` | string | required |  |
| `media_type` | string | required |  |
| `plugin` | string | required |  |

## PolicyQuery

`POST /v1/policy`: may this user see these items?

| Field | Type | Required | Description |
|---|---|---|---|
| `items` | list of [PolicyItem](#policyitem) | required |  |
| `user` | [PolicyUser](#policyuser) | required |  |

## PolicyUser

Who a policy is asked about.

| Field | Type | Required | Description |
|---|---|---|---|
| `group` | string | required | Their group now. |
| `id` | string | required |  |

## PremadeFrontend

A premade custom frontend (portal) template declared in `Manifest::frontends`.

| Field | Type | Required | Description |
|---|---|---|---|
| `allow_search` | boolean |  |  |
| `default_slug` | string | required | Suggested URL slug (`/f/<default_slug>`). |
| `description` | string (or null) |  |  |
| `hide_sidebar` | boolean |  |  |
| `id` | string | required | Unique within the plugin: lower-case letters, digits and hyphens. |
| `keep` | [KeepRules](#keeprules) (or null) |  | What a device that keeps a copy starts by keeping offline for its user, until they choose otherwise. |
| `large` | boolean |  | Large type and controls that never wait for a hover: for a screen across the room, driven by a remote or a pad. |
| `media_types` | list of string |  | The media types it shows: everything the server answers in it is of these alone. None: all. |
| `name` | string | required |  |
| `views` | list of [FrontendViewRef](#frontendviewref) |  |  |
| `widgets` | list of [FrontendWidgetRef](#frontendwidgetref) |  |  |

## ProblemHandled

What a plugin did about a [`ProblemReportRequest`](#problemreportrequest).

| Field | Type | Required | Description |
|---|---|---|---|
| `action` | string (or null) |  | What it did, e.g. `search_triggered`. |
| `handled` | boolean | required | It acted on it; if not, `message` says why. |
| `message` | string | required |  |

## ProblemReportRequest

`problem.report`: something is wrong with a title (or a part of it),
for whoever manages it to act on.

| Field | Type | Required | Description |
|---|---|---|---|
| `id` | string (or null) |  | The report's own id, and who made it. |
| `item_id` | string | required |  |
| `kind` | string (or null) |  | What's wrong, in the reporter's words or a kind the app offers. |
| `media_type` | string | required |  |
| `message` | string | required |  |
| `part` | string (or null) |  | The part it's about (a season, ...), if not all of it. |
| `plugin` | string (or null) |  | Only this plugin is to act on it. |
| `reporter` | string (or null) |  |  |
| `title` | string (or null) |  |  |

## ProblemUpdated

`problem.reported` and `problem.updated`: a user's report of a problem
with an item, and what became of it.

| Field | Type | Required | Description |
|---|---|---|---|
| `forwarded_to` | list of string |  | The plugins it was passed to. |
| `id` | string | required |  |
| `kind` | string | required | What's wrong, e.g. `audio`. |
| `owner` | string | required | Who reported it (a user id). |
| `plugin` | string | required |  |
| `resolution` | string (or null) |  |  |
| `status` | string | required | `open`, `resolved`, ... |
| `title` | string | required |  |

## Program

A program outside palantarr a plugin needs (see `Manifest::programs`).

| Field | Type | Required | Description |
|---|---|---|---|
| `android` | [AndroidApp](#androidapp) (or null) |  | On Android, the app it is: a launcher there starts it by intent, never runs a file. None: it isn't launched on Android. |
| `get` | list of [ProgramSource](#programsource) |  | Where it's got, by platform. |
| `name` | string | required | The plugin's own name for it, e.g. `fetcher`: lower-case letters, digits and hyphens. Approved as `runs.<name>`. |
| `purpose` | string | required | What it's for, as the admin approving it reads it. |
| `runs` | list of [ArgTemplate](#argtemplate) |  | How the plugin runs it, each an argument list. None: only its other programs run it, given its path (`ArgPart::Program`). |

## ProgramSource

Where a [`Program`](#program) is got for one platform: the program's own file, or
an archive holding it (`ProgramSource::member`). Where an admin
approves the program without a path, a launcher's server may fetch it,
check it and keep it.

| Field | Type | Required | Description |
|---|---|---|---|
| `arch` | string | required | `x86_64` or `aarch64`. |
| `member` | string (or null) |  | Where the file is an archive of the program (a `.zip`, `.tar.xz` or `.tar.gz`, as its URL names it): the program's path inside it, `/`-separated, e.g. `tool-1.2/bin/tool`. Only that is unpacked and kept; `sha256` and `size` are the archive's. None: the file is the program. |
| `os` | string | required | `windows`, `linux` or `macos`. |
| `sha256` | string | required | Its SHA-256, lower-case hex. |
| `size` | integer (uint64) (or null) |  | Its size in bytes, as the admin approving it is shown: a fetch of any other size is refused. |
| `url` | string | required | An `https` URL of the file. |

## Progress

The answer to `progress`: how far people got with titles, watched,
read or listened to.

| Field | Type | Required | Description |
|---|---|---|---|
| `items` | list of [ProgressItem](#progressitem) |  |  |

## ProgressItem

A title, how far it got and when.

| Field | Type | Required | Description |
|---|---|---|---|
| `count` | integer (uint64) |  | Times taken up. |
| `cursor` | string (or null) |  | Opaque viewer-defined position token (e.g. page number, CFI, seconds). |
| `external_ids` | map of string |  |  |
| `finished` | boolean |  | Got to the end. |
| `item_id` | string | required |  |
| `last_at` | string (date-time) (or null) |  | Last taken up. |
| `media_type` | string | required |  |
| `position` | number (double) (or null) |  | How far, from 0 to 1, into one started and not finished. |
| `size_bytes` | integer (uint64) (or null) |  |  |
| `title` | string | required |  |

## ProgressQuery

`progress`: the titles to answer about, of a media type; everything a
provider has if none.

| Field | Type | Required | Description |
|---|---|---|---|
| `items` | list of string (or null) |  | Only these titles, by `item_id`; all if none. |
| `media_type` | string (or null) |  | Only this media type's; all if none. |
| `taken_up` | boolean |  | Only titles taken up: finished, partway through, or ever begun. A provider reads only those, where what it asks can tell them apart. |

## ProgressUpdate

Payload for `progress.write`: record a user's playback or reading position.

| Field | Type | Required | Description |
|---|---|---|---|
| `cursor` | string (or null) |  | Opaque viewer-defined position token (e.g. page number, CFI, seconds). |
| `external_ids` | map of string |  |  |
| `finished` | boolean |  | Got to the end. |
| `item_id` | string |  | The server says which item it is, to a plugin, from the address the place was saved at: a viewer needn't. |
| `media_type` | string |  |  |
| `position` | number (double) (or null) |  | Fraction in `0.0..=1.0`, when known. |
| `reached_at` | string (date-time) (or null) |  | When they got there: before now for a place reached offline and sent on. Now, if none; the server always says it to a plugin. |

## QueryPage

A query's answer: the documents read, and how many match in all.

| Field | Type | Required | Description |
|---|---|---|---|
| `items` | list of [StoredDoc](#storeddoc) | required |  |
| `total` | integer (uint64) | required |  |

## QueueRequest

`queue`: what's being fetched, from managers and download clients
alike.

| Field | Type | Required | Description |
|---|---|---|---|
| `media_type` | string (or null) |  | Only this media type's; all if none. |

## RecordBrought

What became of one.

| Value | Description |
|---|---|
| { `outcome`: `"added"` } | It's kept. |
| { `outcome`: `"there"` } | There's one here already, which stands. |
| { `outcome`: `"refused"`, `why`: string } | It isn't taken, and why. |

## RecordsBrought

The answer to `bring`: an outcome a record, in their order.

| Field | Type | Required | Description |
|---|---|---|---|
| `records` | list of [RecordBrought](#recordbrought) |  |  |

## Registered

The server's answer to a [`Registration`](#registration): the plugin's key, which it
shows (as a bearer token) to use the server's plugin API. The same key
comes back on every heartbeat while the plugin registers from the same
URL; a restarted server issues a new one.

| Field | Type | Required | Description |
|---|---|---|---|
| `features` | list of string |  | What of the contract the server has, by name (`crate::features`): a plugin that can do without one does. |
| `key` | string | required |  |
| `settings_version` | integer (uint64) |  | The version of what's stored for its settings: when it changes, the plugin fetches them (`GET /api/v1/settings/plugin`). |

## Registration

Sent by a plugin to the server: where to reach it.

| Field | Type | Required | Description |
|---|---|---|---|
| `install` | [InstallSource](#installsource) (or null) |  | How the plugin was deployed, if known (set from the environment by the Helm chart and `compose.yaml`). |
| `key` | string (or null) |  | The key it was given, when it registers again: a live plugin's id is registered again only with its key. |
| `logged` | list of [Logged](#logged) |  | What it logged as a warning or an error since it last registered, oldest first, for the app's Log page: no secrets, and the most recent 50 at most. |
| `settings` | map of [SettingSource](#settingsource) |  | Where each of its settings comes from now, by id: so the app can show what the plugin's own environment sets, and what's missing. |
| `url` | string | required | The plugin's base URL as the server can reach it, e.g. `http://palantarr-plugin-demo-books.media.svc:8080`. |

## RegistrationRefused

The server's answer (`422`) to a [`Registration`](#registration) of a plugin that can't
do without something it lacks (`crate::Manifest::requires`).

| Field | Type | Required | Description |
|---|---|---|---|
| `error` | string | required |  |
| `features` | list of string | required | What the server has, as `Registered::features`: a plugin that can do without leaves it out of its manifest, and registers again. |
| `lacks` | list of string | required | What it requires that the server lacks. |

## Release

One release an indexer found.

| Field | Type | Required | Description |
|---|---|---|---|
| `categories` | list of integer (int64) |  |  |
| `download_url` | string (or null) |  | Where the release's file (`.torrent`, `.nzb`) is fetched from. |
| `external_ids` | map of string |  |  |
| `grabs` | integer (int64) (or null) |  |  |
| `guid` | string |  | The indexer's own id for it. |
| `indexer` | string |  | The indexer's name. |
| `indexer_id` | integer (int64) |  |  |
| `info_url` | string (or null) |  | The indexer's page for it. |
| `leechers` | integer (int64) (or null) |  |  |
| `magnet_url` | string (or null) |  |  |
| `protocol` | string |  | One of `protocol`'s tags, as the indexer has it; see `Release::protocol_tag`. |
| `publish_date` | string (or null) |  | RFC 3339. |
| `seed_goal` | [SeedGoal](#seedgoal) (or null) |  | What the indexer asks a torrent of it be seeded to, when it says. |
| `seeders` | integer (int64) (or null) |  |  |
| `size_bytes` | integer (int64) |  |  |
| `title` | string | required | The release's name, as published. |
| `video_height` | integer (int64) (or null) |  | Its picture's height in pixels, when the indexer knows it beyond the name (a file's own metadata); the name's resolution wins. |

## ReleaseScore

A release as a profile judges it.

| Field | Type | Required | Description |
|---|---|---|---|
| `accepted` | boolean | required | Whether it may be taken; the highest score taken first. |
| `quality` | string |  | Its quality as a name says it (`WEB-DL 1080p`). |
| `reasons` | list of string |  | What made the score, or why it was refused. |
| `score` | integer (int32) |  |  |

## ReleaseScoreRequest

`release.score`: releases judged under a quality profile.

| Field | Type | Required | Description |
|---|---|---|---|
| `fallback` | string (or null) |  | The profile when `profile` names none here (another manager's default, say); none, the media type's default. |
| `have` | string (or null) |  | The quality on hand, as a name says it (`WEB-DL 1080p`): only a better release is accepted, and the answer says whether it meets the cutoff. |
| `have_release` | string (or null) |  | The name of the release on hand, when it's known: what the profile makes of it beyond its quality (custom formats) is read from it. |
| `media_type` | string | required | What they're releases of: whose profiles judge them. |
| `profile` | string (or null) |  | The profile's id or name (another manager's, the nearest); none, the media type's default. |
| `releases` | list of [ReleaseToScore](#releasetoscore) | required |  |

## ReleaseScores

The answer to `release.score`.

| Field | Type | Required | Description |
|---|---|---|---|
| `cutoff_met` | boolean |  | Whether what's on hand (`have`) meets its cutoff: a quality not known (none, or a name that says none) does, so it isn't fetched again on its own. |
| `profile` | string | required | The profile they were judged by. |
| `scores` | list of [ReleaseScore](#releasescore) | required | One per release asked, in its order. |

## ReleaseToScore

One release to judge.

| Field | Type | Required | Description |
|---|---|---|---|
| `file_quality` | string (or null) |  | For a file here already, with nothing left to fetch: its quality as read of it (`WEB-DL 1080p`, or `Unknown`), over what its name says. |
| `parts` | [PartsFit](#partsfit) (or null) |  | For a title of parts (a season's episodes): what this release brings. |
| `release` | [Release](#release) | required |  |

## RemovalUpdated

`removal.updated`: a user's request to remove an item, made or decided.

| Field | Type | Required | Description |
|---|---|---|---|
| `decided_by` | string (or null) |  |  |
| `forwarded_to` | list of string |  |  |
| `id` | string | required |  |
| `message` | string (or null) |  |  |
| `owner` | string | required | Who asked (a user id). |
| `plugin` | string | required |  |
| `status` | string | required | `waiting`, `removed`, `declined`, ... |
| `title` | string | required |  |

## RequestFor

What a plugin asks of the plugin taking an item's requests, through the
server (`POST /api/v1/plugins/{plugin}/requests`, `.../allowed`): the
item, for the user whose grant it shows, or, on its own account (no
grant), for the user it names.

| Field | Type | Required | Description |
|---|---|---|---|
| `for_user` | string (or null) |  | On its own account (a job's), the user (their id) it's for: one it keeps something for (any, acting with `manage_users`), who may request, by their policies. Needs `request` approved for the item's media type. Not with a grant. |
| `item_id` | string | required |  |
| `media_type` | string | required |  |
| `parts` | list of string |  | Optional specific part ids requested (empty = whole item), e.g. `["s1", "s2"]` or `["future"]`. |
| `variant` | string (or null) |  | Optional named variant requested (e.g. `4k`, `ebook`, `audiobook`). |

## RequestOutcome

What a request came to.

| Field | Type | Required | Description |
|---|---|---|---|
| `message` | string (or null) |  |  |
| `status` | [RequestStatus](#requeststatus) | required |  |

## RequestParts

`request.parts`: a title's parts, as they may be asked for by their ids
(`ItemRef`'s `parts`). None: it's asked for whole.

| Field | Type | Required | Description |
|---|---|---|---|
| `parts` | list of [ItemPart](#itempart) |  |  |

## RequestStatus

Where a requested item stands, as the plugin sees it.

| Value | Description |
|---|---|
| `"requested"` | Asked for; nothing done yet (or no longer: removed upstream). |
| `"approved"` | Taken on: added upstream and on its way. |
| `"downloading"` | Actively downloading (optionally with `ItemStatus::progress` 0..=100). |
| `"partially_available"` | Some requested parts are on hand while others are still missing. |
| `"declined"` | Refused upstream: the outcome's message says why. |
| `"failed"` | Failed during acquisition or import. |
| `"available"` | On hand. |
| `"unknown"` | A status from a newer contract. |

## RequestUpdated

`request.updated`: a user's request was made, or moved on.

| Field | Type | Required | Description |
|---|---|---|---|
| `key` | string | required |  |
| `message` | string (or null) |  |  |
| `owner` | string | required | Whose request it is (a user id). |
| `plugin` | string | required | The item's plugin. |
| `previous_status` | string (or null) |  | What it was: absent for a new request. |
| `requested_by` | string (or null) |  | Who asked on their behalf, if someone did. |
| `status` | string | required | `waiting`, `requested`, `approved`, `downloading`, `partially_available`, `declined`, `failed` or `available`. |
| `title` | string | required |  |
| `variant` | string (or null) |  |  |

## ReviewHeld

The answer to `download.review`: whether the file waits for a person.

| Field | Type | Required | Description |
|---|---|---|---|
| `held` | boolean | required |  |

## ScheduledJob

A background job a plugin declares in its manifest (`POST /v1/jobs/{id}`).

| Field | Type | Required | Description |
|---|---|---|---|
| `cron` | string (or null) |  | 5-field UTC cron expression (or `@hourly`/`@daily`/`@weekly`/`@monthly`). Mutually exclusive with `interval_secs`. |
| `description` | string (or null) |  |  |
| `id` | string | required | Unique within the plugin: lower-case letters, digits and hyphens. |
| `interval_secs` | integer (uint64) (or null) |  | Run every N seconds (minimum 10). Mutually exclusive with `cron`. |
| `label` | string | required |  |
| `timeout_secs` | integer (uint64) (or null) |  | Maximum execution time in seconds (default 60, max 3600). |

## SearchQuery

What to search for.

| Field | Type | Required | Description |
|---|---|---|---|
| `media_type` | string (or null) |  |  |
| `q` | string | required | What the user typed. |

## SearchResult

Something search found, that could be requested.

| Field | Type | Required | Description |
|---|---|---|---|
| `added_at` | string (date-time) (or null) |  | When it came into the library, or the newest of its files did, where the plugin knows: see `Item::arrived`. |
| `aliases` | list of [TitleAlias](#titlealias) |  | Alternate and localised titles, searched alongside `title`. |
| `artwork` | object |  | Resolved artwork URLs by semantic role (`cover`, `backdrop`, `logo`, `thumbnail`). |
| `asset_types` | list of string |  | Content types of this item's primary/playable assets (opaque strings such as `application/epub+zip` or `video/mp4`), used to match contributed `crate::Viewer`s without per-row applicability calls. |
| `available` | boolean |  | Whether the media itself is on hand, not just wanted. |
| `available_variants` | list of string |  | Which of `variants` are on hand. |
| `content_rating` | [ContentRating](#contentrating) (or null) |  | Who it suits, for the policies. None: unrated. |
| `external_ids` | map of string |  | Provider-qualified cross-plugin identifiers (`{"filmref": "4031", "titleref": "t0040310"}`). A scheme is opaque here: each is named by the catalogue plugin that owns it, and the core only compares equal pairs. |
| `fields` | object |  | Values for the media type's [`Field`](#field)s, by field id. A field may be missing; a value of the wrong kind is ignored. |
| `files` | list of [ItemFile](#itemfile) |  | The files it's in. |
| `id` | string | required | Unique within the plugin and media type, stable across calls, and the same in the library, search and requests: what an [`ItemRef`](#itemref) names. |
| `image` | string (or null) |  | A poster or cover, as a URL a browser can load or a `plugin-image:` ref. |
| `in_library` | boolean |  | Already in the library (so there's nothing to request). |
| `link` | string (or null) |  | Where to see it in the upstream app, if there is one. |
| `media_type` | string | required | One of the plugin's [`MediaType`](#mediatype) ids. |
| `overview` | string (or null) |  | A sentence or a paragraph about it. |
| `parts` | list of [ItemPart](#itempart) |  | Hierarchical sub-items (seasons/episodes, volumes/issues). |
| `sources` | list of [ItemSource](#itemsource) |  | Populated by the server when multiple plugins offer this same item (matched via `external_ids`). |
| `subtitle` | string (or null) |  | e.g. a year, an author, a volume. |
| `title` | string | required |  |
| `variants` | list of string |  | Named variant ids present or selectable on this item (e.g. `["hd", "4k"]`). |

## SearchResultFromPlugin

One plugin's answer within a merged one, tagged with the plugin.

| Field | Type | Required | Description |
|---|---|---|---|
| `added_at` | string (date-time) (or null) |  | When it came into the library, or the newest of its files did, where the plugin knows: see `Item::arrived`. |
| `aliases` | list of [TitleAlias](#titlealias) |  | Alternate and localised titles, searched alongside `title`. |
| `artwork` | object |  | Resolved artwork URLs by semantic role (`cover`, `backdrop`, `logo`, `thumbnail`). |
| `asset_types` | list of string |  | Content types of this item's primary/playable assets (opaque strings such as `application/epub+zip` or `video/mp4`), used to match contributed `crate::Viewer`s without per-row applicability calls. |
| `available` | boolean |  | Whether the media itself is on hand, not just wanted. |
| `available_variants` | list of string |  | Which of `variants` are on hand. |
| `content_rating` | [ContentRating](#contentrating) (or null) |  | Who it suits, for the policies. None: unrated. |
| `external_ids` | map of string |  | Provider-qualified cross-plugin identifiers (`{"filmref": "4031", "titleref": "t0040310"}`). A scheme is opaque here: each is named by the catalogue plugin that owns it, and the core only compares equal pairs. |
| `fields` | object |  | Values for the media type's [`Field`](#field)s, by field id. A field may be missing; a value of the wrong kind is ignored. |
| `files` | list of [ItemFile](#itemfile) |  | The files it's in. |
| `id` | string | required | Unique within the plugin and media type, stable across calls, and the same in the library, search and requests: what an [`ItemRef`](#itemref) names. |
| `image` | string (or null) |  | A poster or cover, as a URL a browser can load or a `plugin-image:` ref. |
| `in_library` | boolean |  | Already in the library (so there's nothing to request). |
| `link` | string (or null) |  | Where to see it in the upstream app, if there is one. |
| `media_type` | string | required | One of the plugin's [`MediaType`](#mediatype) ids. |
| `overview` | string (or null) |  | A sentence or a paragraph about it. |
| `parts` | list of [ItemPart](#itempart) |  | Hierarchical sub-items (seasons/episodes, volumes/issues). |
| `plugin` | string | required |  |
| `sources` | list of [ItemSource](#itemsource) |  | Populated by the server when multiple plugins offer this same item (matched via `external_ids`). |
| `subtitle` | string (or null) |  | e.g. a year, an author, a volume. |
| `title` | string | required |  |
| `variants` | list of string |  | Named variant ids present or selectable on this item (e.g. `["hd", "4k"]`). |

## Section

The parts of the sidebar a view can go in.

| Value | Description |
|---|---|
| `"main"` | With Home, Library and Calendar: what people use. |
| `"activity"` | Operational and activity views, grouped in a collapsible "Activity" section between `main` and `admin`. |
| `"admin"` | With Plugins: running palantarr. |
| `"unknown"` | A section from a newer contract: shown in `main`. |

## SeedGoal

How long a torrent is seeded before its client may stop it: a share
ratio, a time spent seeding, or both (whichever its client reaches
first). A part not given is the client's own.

| Field | Type | Required | Description |
|---|---|---|---|
| `minutes` | integer (uint64) (or null) |  | Minutes spent seeding. |
| `ratio` | number (double) (or null) |  | Uploaded over downloaded, e.g. `1.0`. |

## SessionInputs

The input a session takes: the rest the player doesn't send.

| Field | Type | Required | Description |
|---|---|---|---|
| `keys` | boolean |  |  |
| `pads` | integer (uint8) |  | How many gamepads. |
| `pointer` | boolean |  |  |

## SessionPlace

Where a user got to in an item, kept as a component viewer's place is
(`crate::ProgressUpdate`).

| Field | Type | Required | Description |
|---|---|---|---|
| `cursor` | string (or null) |  | The place in the viewer's own words, up to 1024 bytes. Another viewer of the item may have kept the last one: one that can't be read leaves `position`. |
| `finished` | boolean |  | They got to the end. |
| `position` | number (double) (or null) |  | How far through, 0 to 1, when it's known: what the app shows. |

## SessionRequest

`POST /v1/sessions`: a user opens `item` in `viewer`. The call is for
that user, with the grant to act for them; each `alive` brings a new one.

| Field | Type | Required | Description |
|---|---|---|---|
| `ends_after_secs` | integer (uint64) | required | How long it lasts without being kept alive. |
| `item` | [ItemFromPlugin](#itemfromplugin) | required | The item, and the plugin it's from, which may be another. |
| `place` | [SessionPlace](#sessionplace) (or null) |  | Where the user last got to in the item: none if nowhere, or if it couldn't be read (nothing is kept over it then). |
| `size` | [SessionSize](#sessionsize) (or null) |  | The screen's size, in its own pixels. |
| `viewer` | string | required | The viewer, one of the plugin's. |

## SessionSize

A picture's or screen's size, in pixels.

| Field | Type | Required | Description |
|---|---|---|---|
| `height` | integer (uint32) | required |  |
| `width` | integer (uint32) | required |  |

## SessionStart

What `POST /v1/sessions` answers.

| Value | Description |
|---|---|
| { `id`: string, `inputs`: [SessionInputs](#sessioninputs), `state`: `"started"` } | It's starting, as `id`: the plugin's own, which no one could guess. |
| { `message`: string, `state`: `"full"` } | It runs as many as it can: `message` says so to the user. |
| { `state`: `"unknown"` } | From a newer SDK: not started. |

## SessionState

What `POST /v1/sessions/{id}/alive` answers.

| Value | Description |
|---|---|
| { `state`: `"running"` } |  |
| { `message`: string (or null), `state`: `"ended"` } | It's over: `message` says why, when it's worth saying. |
| { `state`: `"unknown"` } | From a newer SDK: running. |

## SetFile

One of a set's files, pinned.

| Field | Type | Required | Description |
|---|---|---|---|
| `path` | string | required | What the plugin asks for it by: a plain `/`-separated path of its own choosing, whatever its address. |
| `sha256` | string | required | Its SHA-256, lower-case hex. |
| `size` | integer (uint64) | required | Its size in bytes, as the admin approving it is shown: a fetch of any other size is refused. |
| `url` | string | required | An `https` URL of it. |

## SetFileState

How much of a set's file is there.

| Field | Type | Required | Description |
|---|---|---|---|
| `failed` | string (or null) |  | Why the last try failed, until it's asked for again. |
| `fetching` | boolean |  | Whether it's being fetched now. |
| `got` | integer (uint64) | required | How many bytes have been fetched. |
| `held` | boolean | required | Whether all of it is, checked: it can be read. |
| `size` | integer (uint64) | required | How many there are. |

## Setting

A setting a plugin declares.

| Field | Type | Required | Description |
|---|---|---|---|
| `default` | any |  | The value when nothing else sets it. Never for a secret. |
| `description` | string (or null) |  |  |
| `example` | string (or null) |  | A value to show where it's asked for: the form's placeholder, the deployment files' examples. Never for a secret. |
| `fields` | list of [Setting](#setting) |  | Sub-fields for a `SettingKind::List` setting (each list item is a JSON object whose keys match these sub-fields). |
| `id` | string | required | e.g. `apiKey`, `api_key` or `api-key`: letters, digits, `_` and `-`, starting with a letter. |
| `kind` | [SettingKind](#settingkind) | required |  |
| `label` | string | required |  |
| `multiline` | boolean |  | Its text may be of several lines (a key file's), which a form's one-line field would lose. |
| `options` | list of [ParamOption](#paramoption) |  | The only values a text setting may have, each with the label it's picked by; none, any text. |
| `required` | boolean |  | The plugin can't work without it. |
| `required_group` | string (or null) |  | Required with the other settings of this group: the plugin can't work until any one of them has a value. |
| `several` | boolean |  | Any number of the `options` at once: text, with commas between. |
| `testable` | boolean |  | Whether the plugin implements `POST /v1/settings/test/{id}` so the UI can offer a per-entry Test action. |

## SettingKind

What a setting holds.

| Value | Description |
|---|---|
| `"text"`, `"number"`, `"bool"` |  |
| `"url"` | An `http` or `https` URL. |
| `"secret"` | Text that's never shown back: an API key, a password. |
| `"list"` | A list of structured entries described by `Setting::fields`. |
| `"directory"` | An absolute directory on the machine the plugin runs on, which it reads and writes. A hosted Wasm plugin is given the one an admin set (not its default), opened by `local_path`; so is one in a list's entry, which has no default. |
| `"media_type"` | A media type, by its id: picked by name from those there are. |
| `"unknown"` | A kind from a newer contract: held as text. |

## SettingSource

Where a setting's value came from.

| Value | Description |
|---|---|
| `"env"` | The plugin's environment: it wins, and can't be changed in the app. |
| `"stored"` | What an admin stored in palantarr. |
| `"default"` | The declared default. |
| `"missing"` | Nothing sets it. |
| `"invalid"` | Something set it, but not to a value of its kind. |
| `"unknown"` | A source from a newer contract. |

## SidebarGroup

A named, optionally collapsible sidebar group declared by a plugin.

| Field | Type | Required | Description |
|---|---|---|---|
| `collapsible` | boolean |  | Whether users can collapse/expand this group (default `true`). |
| `icon` | string (or null) |  | Optional `data:` image URL icon. |
| `id` | string | required | Unique within the plugin: lower-case letters, digits and hyphens. |
| `label` | string | required | Display label in the sidebar. |
| `order` | integer (int32) |  | Ordering within `section`: lower comes first; ties break by label. |
| `section` | [Section](#section) |  | Which part of the sidebar this group appears in. |
| `shareable` | boolean |  | Whether other plugins may attach their views to this group via `"<plugin>:<id>"` in `Manifest::view_groups` (default `false`). |
| `views` | list of string |  | Optional list of this plugin's own `View::id`s placed in this group. |

## SidecarFile

A file `sidecar.write` wrote.

| Field | Type | Required | Description |
|---|---|---|---|
| `bytes` | integer (uint) | required |  |
| `filename` | string | required |  |
| `path` | string | required |  |

## SidecarWriteRequest

`sidecar.write`: the files beside a title, in its folder: its details
(written when it has a title) and its artwork.

| Field | Type | Required | Description |
|---|---|---|---|
| `artwork` | list of [Artwork](#artwork) |  |  |
| `dir` | string | required | The title's folder, under the shared media root. |
| `external_ids` | map of string |  |  |
| `filename` | string (or null) |  | The details file's name; the kind's usual one if none. |
| `genres` | list of string |  |  |
| `kind` | string (or null) |  | What it is (`movie`, `tvshow`, `book`, ...). |
| `overview` | string (or null) |  |  |
| `overwrite` | boolean (or null) |  | Replace files already there; the writer's setting if none. |
| `rating` | number (double) (or null) |  |  |
| `title` | string |  |  |
| `year` | integer (int32) (or null) |  |  |

## SidecarsWritten

The answer to `sidecar.write`: each file written.

| Field | Type | Required | Description |
|---|---|---|---|
| `files` | list of [SidecarFile](#sidecarfile) | required |  |

## Slot

A slot a plugin offers in its own screens.

| Field | Type | Required | Description |
|---|---|---|---|
| `accepts` | list of [FillKind](#fillkind) | required | The kinds of fill it takes. |
| `id` | string | required | `<plugin id>.<name>`, e.g. `library.item-badge`. |
| `label` | string | required |  |

## SlotKind

What a slot takes. Whatever the kind, a value is never empty, never
starts with `-` and holds no NUL or line break (`refused_value`).

| Value | Description |
|---|---|
| { `type`: `"id"` } | ASCII letters, digits, `.`, `_`, `:` and `-`, at most `ID_MAX`. |
| { `type`: `"path"`, `under`: string } | An absolute path, with no `.` or `..` part, under the directory the plugin's `SettingKind::Directory` setting `under` holds as an admin set it (not its default). The server checks where it leads. |
| { `type`: `"choice"`, `values`: list of string } | One of `values`, as declared: a core, a format. |
| { `type`: `"url"` } | An `http` or `https` URL, with no whitespace, whose host isn't `localhost` or an address of this machine or a private network (`outbound::check_public_url`); where a name leads is the launch's proxy's to judge. |
| { `type`: `"unknown"` } | A kind from a newer contract: never filled. |

## StatItem

One tile of a `stats` fill.

| Field | Type | Required | Description |
|---|---|---|---|
| `caption` | string (or null) |  |  |
| `icon` | string (or null) |  | A `data:` image URL, like a media type's. |
| `label` | string | required |  |
| `link` | string (or null) |  | An app route to open. |
| `tone` | [Tone](#tone) (or null) |  |  |
| `value` | string | required |  |

## StorageClosed

`DELETE /v1/own-storage/{id}`: what of the link is another now.

| Field | Type | Required | Description |
|---|---|---|---|
| `changed` | map of string |  | Fields whose value changed while it was open, by id, for the next time (a sign-in some storage renews): kept as they were given, sealed. |

## StorageKind

A kind of storage, and what links one.

| Field | Type | Required | Description |
|---|---|---|---|
| `description` | string (or null) |  | What a user should know before they link one: where to get what the fields ask for. |
| `fields` | list of [Setting](#setting) | required | What they fill in. A `secret` is never shown again. |
| `id` | string | required |  |
| `label` | string | required |  |

## StorageKinds

The answer to `own-storage`: what a user may link.

| Field | Type | Required | Description |
|---|---|---|---|
| `kinds` | list of [StorageKind](#storagekind) | required |  |
| `not_ready` | string (or null) |  | Why none can be used yet, as a user is told, and who can change it. |

## StorageLink

`POST /v1/own-storage`: a storage as its user linked it.

| Field | Type | Required | Description |
|---|---|---|---|
| `kind` | string | required | One of the plugin's [`StorageKind`](#storagekind)s. |
| `values` | object | required | Its fields, by id; one left empty isn't here. |

## StorageOpened

| Field | Type | Required | Description |
|---|---|---|---|
| `id` | string | required |  |

## StoreBound

How much a plugin keeps of its own in one collection: past it, what was
used longest ago is let go. For what it can make or fetch again (an
upstream's answers), never for anything only it has. What it keeps for a
user is never let go so.

| Field | Type | Required | Description |
|---|---|---|---|
| `collection` | string | required |  |
| `most_mb` | integer (uint32) | required | The most its documents take together, in MiB. |

## StoreConflict

The answer to a write that expected another version (HTTP 409).

| Field | Type | Required | Description |
|---|---|---|---|
| `current` | integer (int64) (or null) |  | The version there now; absent: no document. |
| `error` | string | required |  |

## StoreIndex

An index a plugin asks for on one of its collections, over `fields`, so
queries filtering on them needn't read the collection.

| Field | Type | Required | Description |
|---|---|---|---|
| `collection` | string | required |  |
| `fields` | list of string | required |  |

## StoreUsers

The users a plugin keeps something for in a collection
(`GET /api/v1/store/users?collection=`), by id, in order.

| Field | Type | Required | Description |
|---|---|---|---|
| `users` | list of string | required |  |

## StoredDoc

A document a plugin keeps.

| Field | Type | Required | Description |
|---|---|---|---|
| `key` | string | required |  |
| `updated_at` | string (date-time) | required |  |
| `value` | any | required |  |
| `version` | integer (int64) | required | 1 when new, one more on each write. |

## StoredFile

| Field | Type | Required | Description |
|---|---|---|---|
| `modified` | string (date-time) (or null) |  |  |
| `path` | string | required |  |
| `size` | integer (uint64) | required |  |

## StoredFiles

What's in a storage, to the depth asked for: files alone.

| Field | Type | Required | Description |
|---|---|---|---|
| `files` | list of [StoredFile](#storedfile) | required |  |

## StoredSettings

What the server hands a plugin from its stored settings (on the plugin
port, `GET /api/v1/settings/plugin`): secrets decrypted, for the plugin
alone.

| Field | Type | Required | Description |
|---|---|---|---|
| `values` | object | required |  |
| `version` | integer (uint64) | required |  |

## SuggestedPrompt

A starter prompt a plugin suggests to an assistant (see
`Manifest::prompts`).

| Field | Type | Required | Description |
|---|---|---|---|
| `id` | string | required | Unique within the plugin. |
| `label` | string | required | The short text shown, e.g. "A novel like …". |
| `media_type` | string (or null) |  | The media type it's about, if one. |
| `needs` | string (or null) |  | A permission the user must have to be offered it. |
| `prompt` | string | required | The text put in the prompt box, for the user to finish. |

## SyncedCopy

One copy of a document in a merge: its stored text, or none where it
was deleted, and when it was written.

| Field | Type | Required | Description |
|---|---|---|---|
| `body` | string (or null) |  | The document as stored (the JSON the plugin wrote); absent: deleted. |
| `written_at` | string (date-time) | required |  |

## TableColumn

A column, by the heading the other program reads.

| Field | Type | Required | Description |
|---|---|---|---|
| `from` | [CellFrom](#cellfrom) | required |  |
| `heading` | string | required |  |

## TableRows

Which titles a table has.

| Value | Description |
|---|---|
| `"started"` | Those started, finished or not. |
| `"finished"` | Those finished: for a program that takes each row for one. |
| `"unknown"` | One a newer SDK names: the table isn't written. |

## TaggedFile

What one file may be, the surest first.

| Field | Type | Required | Description |
|---|---|---|---|
| `key` | string | required |  |
| `tags` | list of [FileTag](#filetag) |  |  |
| `unread` | string (or null) |  | Why its bytes weren't read, if they weren't: its tags are by its name and folder alone, and it's worth asking about again. |

## TileStat

A figure on a tile.

| Field | Type | Required | Description |
|---|---|---|---|
| `label` | string | required |  |
| `value` | string | required |  |

## TitleAlias

An alternate or localised title on an [`Item`](#item).

| Field | Type | Required | Description |
|---|---|---|---|
| `lang` | string (or null) |  | Optional BCP-47 language tag (e.g. `ja`, `fr`, `en-GB`). |
| `title` | string | required |  |

## TitleRemoved

What a plugin took out for a [`MediaRemoveRequest`](#mediaremoverequest).

| Field | Type | Required | Description |
|---|---|---|---|
| `deleted_files` | boolean |  | Its files went too. |
| `item_id` | string | required |  |
| `message` | string (or null) |  |  |
| `part` | string (or null) |  |  |
| `recycled` | list of string |  | Where they went, if the provider recycled them. |
| `title` | string | required |  |

## ToPlayer

A text message to the player.

| Value | Description |
|---|---|
| { `done`: integer (uint64) (or null), `step`: string, `total`: integer (uint64) (or null), `type`: `"progress"` } | What it's doing before there's a picture, `done` of `total` if it can be counted (bytes). |
| { `codec`: string, `size`: [SessionSize](#sessionsize), `type`: `"picture"` } | What the pictures after this are: `codec` is `png`, `jpeg`, `webp`, or a video codec in full (`vp09.00.31.08`, `avc1.42E01F` as Annex B). The first after it stands alone. |
| { `channels`: integer (uint8), `codec`: string, `rate`: integer (uint32), `type`: `"sound"` } | What the sound after this is: `opus`, or `pcm` (16-bit little-endian samples, the channels interleaved). |
| { `place`: [SessionPlace](#sessionplace), `type`: `"place"` } | Where the user got to, as it changes: a few times a second at most. The player keeps it for them, the newest every so often and the last as the session ends. |
| { `groups`: list of [ChoiceGroup](#choicegroup), `type`: `"choices"` } | What the user may choose, drawn as a menu: all of it, sent again whenever it changes; none takes the menu away. A chosen option isn't marked until it's sent as `current`. |
| { `copy`: boolean, `paste`: boolean, `text`: boolean, `type`: `"takes"` } | What the session takes of text and the clipboard from now on: none of it until this says so. It may be sent again as it changes (a field to type in has the focus). |
| { `text`: string, `type`: `"copied"` } | The answer to `FromPlayer::Copy`, empty for nothing selected. Unasked, the player ignores it. At most `SESSION_TEXT_MAX_BYTES`. |
| { `failed`: boolean, `message`: string (or null), `retry`: boolean, `type`: `"ended"` } | It's over; `failed`, not as it should be. The stream closes after. |
| { `type`: `"unknown"` } | From a newer SDK: ignored. |

## Tone

How a stat reads.

| Value | Description |
|---|---|
| `"ok"` |  |
| `"warn"` |  |
| `"err"` |  |
| `"unknown"` |  |

## Ui

A view's or fill's UI: a web component the plugin serves.

| Field | Type | Required | Description |
|---|---|---|---|
| `element` | string | required | The custom element the module defines, e.g. `palantarr-calendar`: lower case, starting with a letter, with a hyphen. |
| `module` | string | required | The ES module that defines the element, as a path under the plugin's `/v1/ui/`, e.g. `calendar.js`. Relative, with no `..`. |

## UntaggedFile

One file to tag. Only its name is needed; the rest is evidence.

| Field | Type | Required | Description |
|---|---|---|---|
| `key` | string | required | The caller's, to match the answer to. |
| `known` | list of string |  | Tags its caller goes by from where it keeps the file (a folder set aside for them): evidence, under what the file itself says. |
| `name` | string | required |  |
| `path` | string (or null) |  | Where it is, if it's somewhere the answering plugin may read. |

## Upstream

Where a plugin's outside tool usually runs (`Manifest::upstream`).

| Value | Description |
|---|---|
| `"local"` | On the local network or in the cluster: self-hosted. |
| `"unknown"` | One a newer SDK names. |

## Use

What a plugin is for.

| Value | Description |
|---|---|
| `"manager"`, `"downloader"`, `"indexer"`, `"media_server"`, `"source"`, `"metadata"`, `"requests"`, `"notifications"`, `"access"`, `"views"`, `"tools"` |  |
| `"unknown"` | One a newer SDK names. |

## UserCollection

One of a plugin's per-user collections, as it travels between a device
and the server it follows. A collection not declared follows the user
and keeps both copies on a conflict.

| Field | Type | Required | Description |
|---|---|---|---|
| `collection` | string | required |  |
| `files` | boolean |  | Whether its documents name files kept for the user, each by its `file` (a `UserFile`): the bytes go with the document. |
| `kept` | [Kept](#kept) |  |  |
| `label` | string |  | What it holds, as its user calls it (`Saves`): they may leave it out of what they take away. Unsaid, its name in words. |
| `on_conflict` | [OnConflict](#onconflict) |  |  |
| `secret` | list of string |  | The top-level fields of its documents that are a secret (an address with a key in it): never in the archive a user downloads. |

## UserData

The answer to `POST /v1/user-data/take`: nothing, there's nothing of
theirs but the documents as they are.

| Field | Type | Required | Description |
|---|---|---|---|
| `docs` | list of [UserDocOf](#userdocof) |  |  |
| `records` | list of [UserRecord](#userrecord) |  |  |

## UserDocOf

What a per-user document is.

| Field | Type | Required | Description |
|---|---|---|---|
| `collection` | string | required |  |
| `item` | [UserItem](#useritem) (or null) |  |  |
| `key` | string | required |  |
| `plain` | [PlainFile](#plainfile) (or null) |  |  |
| `title` | string (or null) |  |  |

## UserEntry

Someone palantarr has seen, as a plugin with `manage_users` acting for
an admin sees them.

| Field | Type | Required | Description |
|---|---|---|---|
| `group` | string | required |  |
| `id` | string | required |  |
| `name` | string | required |  |

## UserFile

A user's file, as a document names it: its bytes' SHA-256, in lowercase
hex, and how many there are.

| Field | Type | Required | Description |
|---|---|---|---|
| `sha256` | string | required |  |
| `size` | integer (uint64) | required |  |

## UserFileState

How much of a user's file is there.

| Field | Type | Required | Description |
|---|---|---|---|
| `got` | integer (uint64) | required | How many bytes are: where the next part begins. |
| `held` | boolean | required | Whether all of it is, and is what its digest says. |

## UserItem

An item something of a user's is of: the plugin that has it, and its
media type (empty: not kept with it) and id there.

| Field | Type | Required | Description |
|---|---|---|---|
| `item_id` | string | required |  |
| `media_type` | string |  |  |
| `plugin` | string | required |  |

## UserList

`GET /api/v1/users` (plugin port): everyone, and the groups there are.

| Field | Type | Required | Description |
|---|---|---|---|
| `groups` | list of [GroupEntry](#groupentry) | required |  |
| `users` | list of [UserEntry](#userentry) | required |  |

## UserRecord

Something the plugin's own store holds of a user.

| Field | Type | Required | Description |
|---|---|---|---|
| `collection` | string | required | The collection of its own it's in. |
| `item` | [UserItem](#useritem) (or null) |  | The item it's of; brought back, as it's named there. |
| `key` | string | required | What tells it from the user's others there: no user's id in it. |
| `title` | string (or null) |  |  |
| `value` | any | required | What's kept, without another user's name or id. |

## UserTable

A table of the titles of a media type its user started or finished, a
row each. Of several plugins' of the same `file`, the first's (by id).

| Field | Type | Required | Description |
|---|---|---|---|
| `columns` | list of [TableColumn](#tablecolumn) | required |  |
| `file` | string | required | What it's called, without its ending: `Movies (watch log)`. |
| `rows` | [TableRows](#tablerows) |  |  |

## Variant

A named variant a [`MediaType`](#mediatype) supports (e.g. `4k`, `hd`, `ebook`, `audiobook`).

| Field | Type | Required | Description |
|---|---|---|---|
| `id` | string | required |  |
| `label` | string | required |  |

## View

A place a plugin adds to the app: a sidebar entry, and the UI it opens.

| Field | Type | Required | Description |
|---|---|---|---|
| `by_media_type` | boolean |  | It takes a media type: the sidebar lists under it each media type whose services include one it `reads` (every type, if it names none), each opening it with `type=<id>` in its route. Under a type its plugin has browsed by a field (`browse_by`), its values open it with `filter.<field>=<value>` too, or `group=<field>`. |
| `icon` | string (or null) |  | Like a media type's: a `data:` image URL. The app has a generic one. |
| `id` | string | required | Unique within the plugin; with the plugin's id, the view's address. |
| `label` | string | required | The sidebar entry's text. |
| `needs` | string (or null) |  | A permission the user must have to see it (e.g. `request`): see `USER_PERMISSIONS_HEADER`. |
| `order` | integer (int32) |  | Where in its section: lower comes first; ties go by label. |
| `plugins_page` | boolean |  | It's the app's Plugins page: the sidebar's Plugins entry opens it. With no live view declaring it, the app shows its own plugin table. Opened with a `capability` in its route's parameters, it shows what offers that. |
| `reads` | list of string |  | The server's merged endpoints its screen reads (`library`, `calendar`, `datasets`): a frontend showing it may reach them. |
| `search_results` | boolean |  | It shows search results for `q` (and `type`) in its route: the app's search box opens it for "View all results". |
| `section` | [Section](#section) |  | Which part of the sidebar it goes in. |
| `ui` | [Ui](#ui) | required |  |
| `unlisted` | boolean |  | No sidebar entry: it's reached by its route, or from elsewhere in the app. |

## ViewedFile

One of the item's files, as its asset says.

| Field | Type | Required | Description |
|---|---|---|---|
| `content_type` | string |  |  |
| `filename` | string | required |  |

## ViewedItem

An item a viewer would open: its types, and its files.

| Field | Type | Required | Description |
|---|---|---|---|
| `files` | list of [ViewedFile](#viewedfile) |  |  |
| `types` | list of string |  | The item's asset types, as a viewer's `accepts` names them. |

## Viewer

A media viewer contributed by a plugin, matched against `Item::asset_types`
as opaque content-type strings (exact match or `type/*` wildcard).

| Field | Type | Required | Description |
|---|---|---|---|
| `accepts` | list of string |  | Opaque content types this viewer handles (e.g. `application/epub+zip`, `video/*`). |
| `check` | string (or null) |  | One of the plugin's declared [`PluginCheck`](#plugincheck)s whose answer says whether this viewer can open items now: failing, it's skipped for the user's next, its message shown as what's missing. None: always. |
| `fits` | map of [ViewerFit](#viewerfit) |  | How well it opens what it `accepts`, by the entry there: viewers the user hasn't put in order are tried the best first. One with no entry is untried; none is ever hidden for it. |
| `id` | string | required | Unique within the plugin. |
| `input` | [ViewerInput](#viewerinput) |  | Whose the keys and gamepad are while it's open full. |
| `label` | string | required | Display name when picking among multiple matching viewers. |
| `needs` | string (or null) |  | Optional permission required to use this viewer. |
| `open` | [ViewerOpen](#vieweropen) | required | How it opens. |
| `threads` | boolean |  | Its component shares memory between workers. An admin approves it first (`threads.<viewer>`): shared memory is also a precise clock. It's always framed, and passed over where the browser can't give its frame a process of its own. |
| `verb` | [ViewerVerb](#viewerverb) | required | Verb for the item's single primary button (`read`, `play`, `launch`). |

## ViewerFit

How well a viewer opens a type.

| Field | Type | Required | Description |
|---|---|---|---|
| `is` | [Fit](#fit) |  |  |
| `why` | string |  | What the user should know, in a few words, shown where they choose: for `partly`, what's missing. |

## ViewerInput

Whose the keys and gamepad are while a [`Viewer`](#viewer) is open full.

| Value | Description |
|---|---|
| `"shared"` | The app's too: they move around it, and Esc closes the viewer. |
| `"captured"` | The viewer's alone (a game): the app's navigation stands aside, and the viewer is closed by holding Esc, or a pad's Select and Start together. |
| `"unknown"` | From a newer SDK: shared. |

## ViewerNeeds

What a viewer needs to open an item.

| Field | Type | Required | Description |
|---|---|---|---|
| `files` | list of [NeededFile](#neededfile) |  | Files of the plugin's own sets. One it doesn't declare isn't fetched. |

## ViewerOpen

How a [`Viewer`](#viewer) opens an item: an in-app/framed web component, an
external URL answered by `GET /v1/open/{viewer}?item=…`, or a session
the plugin runs.

| Value | Description |
|---|---|
| { `element`: string, `kind`: `"component"`, `module`: string } | A web component served from `GET /v1/ui/{module}`. |
| { `kind`: `"link"` } | A URL resolved on demand by `GET /v1/open/{viewer}?item=…`. |
| { `kind`: `"session"` } | A session: a program the plugin runs, shown in the app's own player, which sends its input back (see `crate::SessionRequest`). |
| { `kind`: `"unknown"` } | A way of opening from a newer SDK: offered by no server that reads it. |

## ViewerOpenResponse

Answer to `GET /v1/open/{viewer}?item=…` for a `ViewerOpen::Link` viewer.

| Field | Type | Required | Description |
|---|---|---|---|
| `url` | string | required | `http:` or `https:` URL to open for the user. |

## ViewerVerb

The action verb shown on an item's primary viewer button.

| Value | Description |
|---|---|
| `"read"`, `"play"`, `"launch"` |  |
| `"unknown"` | A verb from a newer SDK. |

## WidgetParam

A configurable parameter for a `home.widget` fill, so one widget can be
placed several times with different settings.

| Field | Type | Required | Description |
|---|---|---|---|
| `default` | any |  |  |
| `description` | string (or null) |  |  |
| `id` | string | required | Parameter key (sent as `param.<id>` on fill queries and in `host.params`). |
| `kind` | [ParamKind](#paramkind) | required |  |
| `label` | string | required |  |
| `options` | list of [ParamOption](#paramoption) |  |  |
| `options_from` | string (or null) |  | Where its choices come from, when the plugin learns them as it runs: a path in its own app (`GET`), answering `[ParamOption]`. |
| `required` | boolean |  | The widget shows nothing until it's set: it isn't placed on a Home made for someone automatically. |

## WidgetSize

Preferred grid dimensions for a `home.widget` fill, on a 12-column grid.

| Field | Type | Required | Description |
|---|---|---|---|
| `h` | integer (uint8) | required | Default height in grid rows (`>= 1`). |
| `max_h` | integer (uint8) (or null) |  |  |
| `max_w` | integer (uint8) (or null) |  |  |
| `min_h` | integer (uint8) (or null) |  |  |
| `min_w` | integer (uint8) (or null) |  |  |
| `w` | integer (uint8) | required | Default width in columns (`1..=12`). |

## Written

The answer to a write.

| Field | Type | Required | Description |
|---|---|---|---|
| `key` | string | required |  |
| `version` | integer (int64) | required |  |
