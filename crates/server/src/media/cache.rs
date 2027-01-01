//! The server's cache of plugin libraries and request statuses.

use std::{
    collections::HashMap,
    hash::Hash,
    sync::{
        Arc, Mutex, RwLock, Weak,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use futures::{FutureExt as _, future::BoxFuture};
use palantarr_sdk::{
    ItemRef, ItemStatus, LibraryQuery, MediaAsset, Progress, ProgressQuery, service,
    sync::{Locked as _, RwLocked as _},
};

use super::{
    Deadline, Failure, Providers,
    breaker::{Asking, Breaker},
    calls::{Who, call, capability_request, traced},
    fan_out,
    held::{HeldItem, HeldLibrary, Pool, Room},
    merge::{Groups, linked},
    reading::Reading,
};
use crate::{
    accounts::{Accounts, Withheld},
    api::AppState,
    auth::User,
    body::CallFailed,
    broker::Types,
    clock::Clock,
    registry::Plugin,
};

/// How long a plugin's library and request statuses are cached on the server.
pub const CACHE_TTL: Duration = Duration::from_secs(30);

/// How long a user's leave to download an item's files, and their list,
/// are kept: a player's next range asks neither again.
pub const DOWNLOADABLE_FOR: Duration = Duration::from_secs(30);

/// How long past its lifetime a library is still shown: while it refreshes,
/// or, marked stale, while its plugin fails.
pub const STALE_FOR: Duration = Duration::from_secs(3600);

/// What the libraries kept may take together, unless the deployment says
/// (`PALANTARR_LIBRARY_CACHE_MB`): about 90,000 titles.
pub const LIBRARIES_MAX: usize = 96 << 20;

/// A plugin's library from the cache: the items, and why its plugin failed
/// to refresh them if it did (the items are then its last good answer).
pub struct Library {
    pub items: Arc<HeldLibrary>,
    pub stale: Option<CallFailed>,
}

/// Libraries as a merged view is of them: each plugin's, by its id.
pub type Libraries = Vec<(String, Arc<HeldLibrary>)>;

/// The cache for plugin libraries and request statuses, keyed by plugin and
/// user; a library its plugin says is `everyones`, by plugin alone.
///
/// Plugin items are cached before policy filtering so per-user policies
/// still run live on every request, and without the fields that are another
/// user's (`accounts`). Whoever a title was answered to, the same title is
/// kept once ([`Pool`]), and so is the same library: what differs between
/// two users is what their plugin answered them, never assumed. What's kept
/// has a bound ([`Room`]): past it, the libraries used least lately go, to
/// be read again when they're asked for, and one there's no room for beside
/// those in use isn't shown, saying so. A library past its lifetime is served
/// while it refreshes behind (asking the plugin whether it changed), and
/// while its plugin fails, marked stale; for [`STALE_FOR`], then dropped.
/// Entries are invalidated when a request is submitted to the plugin, its
/// settings change, a job of its is run by hand, its own UI has it change
/// something, it is stopped/forgotten, or its URL or version changes.
/// A library with nothing kept is asked through `breaker`: a plugin failing
/// to answer isn't waited on again.
#[derive(Clone)]
pub struct MediaCache {
    ttl: Duration,
    clock: Clock,
    breaker: Breaker,
    room: Arc<Room>,
    /// Each plugin's titles.
    pools: Arc<Mutex<HashMap<String, Arc<Mutex<Pool>>>>>,
    /// How often each plugin has changed: what it was asked before it last
    /// did isn't kept once answered.
    changes: Arc<Mutex<HashMap<String, u64>>>,
    libraries: Arc<RwLock<HashMap<LibraryKey, LibraryEntry>>>,
    library_locks: Locks<LibraryKey>,
    /// Counts the uses of the libraries kept, to tell the one used least
    /// lately.
    uses: Arc<AtomicU64>,
    /// Which copies are one item, of the libraries last asked for.
    linked: Arc<Mutex<Option<Linked>>>,
    visible_locks: Locks<VisibleKey>,
    statuses: Arc<RwLock<HashMap<StatusKey, StatusEntry>>>,
    visible: Arc<Mutex<HashMap<VisibleKey, VisibleEntry>>>,
    downloadable: Arc<Mutex<HashMap<DownloadableKey, DownloadableEntry>>>,
    /// What each plugin says its account took up, by plugin and user.
    taken_up: Arc<Mutex<HashMap<TakenUpKey, TakenUpEntry>>>,
    taken_up_locks: Locks<TakenUpKey>,
}

impl MediaCache {
    pub fn new(ttl: Duration, clock: Clock, breaker: Breaker) -> Self {
        MediaCache {
            ttl,
            clock,
            breaker,
            room: Arc::new(Room::new(LIBRARIES_MAX)),
            pools: Default::default(),
            changes: Default::default(),
            libraries: Default::default(),
            library_locks: Default::default(),
            uses: Default::default(),
            linked: Default::default(),
            visible_locks: Default::default(),
            statuses: Default::default(),
            visible: Default::default(),
            downloadable: Default::default(),
            taken_up: Default::default(),
            taken_up_locks: Default::default(),
        }
    }

    /// The same, what the libraries take kept to `bytes`.
    pub fn within(self, bytes: usize) -> Self {
        MediaCache { room: Arc::new(Room::new(bytes)), ..self }
    }

    /// The same, answers kept for `ttl`.
    pub fn lasting(self, ttl: Duration) -> Self {
        MediaCache { ttl, ..self }
    }

    /// About how many bytes the libraries kept, or in use, take.
    pub fn bytes(&self) -> usize {
        self.room.held()
    }

    /// How long `p`'s answers to `service` are kept: as it declared, or
    /// the server's lifetime. None, with caching off.
    fn lifetime(&self, p: &Plugin, service: &str) -> Duration {
        if self.ttl.is_zero() {
            return Duration::ZERO;
        }
        let declared = p.manifest.offers.iter().find(|o| o.capability == service).and_then(|o| o.cache_secs);
        declared.map_or(self.ttl, |s| Duration::from_secs(s.into()))
    }

    /// `p`'s full library for `who`. Fresh from the cache; past its
    /// lifetime, as it was while it refreshes behind; with nothing kept,
    /// fetched now, by `deadline` (concurrent misses for the same plugin
    /// and user waiting on one fetch), unless it's failing to answer.
    /// Errors are never cached. Shared, not copied: callers borrow the
    /// items they look at, and copy only what they return. Its items are
    /// without `withheld`.
    pub fn library(
        &self,
        who: Who<'_>,
        p: &Plugin,
        withheld: Withheld,
        deadline: Deadline,
    ) -> BoxFuture<'static, Result<Library, CallFailed>> {
        let everyones = p.manifest.offers.iter().any(|o| o.capability == service::LIBRARY && o.everyones);
        let key =
            LibraryKey { plugin: p.manifest.id.clone(), user: (!everyones).then(|| who.user.id.clone()), withheld };
        let asking = Asking::new(p, service::LIBRARY);
        let ask = Ask {
            url: p.url.clone(),
            version: p.manifest.version.clone(),
            ttl: self.lifetime(p, service::LIBRARY),
            req: capability_request(who, p, service::LIBRARY, &LibraryQuery::default()),
        };
        self.clone().read(key, ask, asking, deadline).boxed()
    }

    /// [`MediaCache::library`], of `key`.
    async fn read(self, key: LibraryKey, ask: Ask, asking: Asking, deadline: Deadline) -> Result<Library, CallFailed> {
        if ask.ttl.is_zero() {
            let fetching = self.clone();
            return self.breaker.ask(asking, deadline, async move { fetching.unkept(key, ask).await }).await;
        }
        match self.held(&key, &ask) {
            Some((library, true)) => return Ok(library),
            Some((library, false)) => {
                self.refresh_behind(key, ask);
                return Ok(library);
            }
            None => {}
        }
        let _guard = self.library_locks.of(&key).lock_owned().await;
        if let Some((library, _)) = self.held(&key, &ask) {
            return Ok(library);
        }
        let fetching = self.clone();
        self.breaker.ask(asking, deadline, async move { fetching.refresh(key, ask).await }).await
    }

    /// The library, asked for each time: with caching off, none is kept.
    async fn unkept(&self, key: LibraryKey, ask: Ask) -> Result<Library, CallFailed> {
        match self.fetch(&key, ask.req).await? {
            Fetched::Changed(items, _) => Ok(Library { items, stale: None }),
            Fetched::Unchanged => Err(unmodified()),
        }
    }

    /// What's kept for `key` and still shown, and whether it's fresh.
    fn held(&self, key: &LibraryKey, ask: &Ask) -> Option<(Library, bool)> {
        let guard = self.libraries.reading();
        let e = guard.get(key).filter(|e| e.answers(ask) && !e.gone(&self.clock))?;
        e.used.store(self.uses.fetch_add(1, Ordering::Relaxed), Ordering::Relaxed);
        let fresh = self.clock.since(e.fetched_at) < e.ttl;
        let stale = if fresh { None } else { e.failed.clone() };
        Some((Library { items: e.items.clone(), stale }, fresh))
    }

    /// Refreshes `key` in the background, unless that's already happening.
    fn refresh_behind(&self, key: LibraryKey, ask: Ask) {
        let Ok(guard) = self.library_locks.of(&key).try_lock_owned() else {
            return;
        };
        let cache = self.clone();
        tokio::spawn(async move {
            let _guard = guard;
            // told: by the refresh itself: logged, and kept with what's served.
            let _ = cache.refresh(key, ask).await;
        });
    }

    /// Asks the plugin, saying what's kept: an unchanged library is kept on,
    /// a failure logged and noted against what's kept.
    async fn refresh(&self, key: LibraryKey, ask: Ask) -> Result<Library, CallFailed> {
        let changes = self.changes(&key.plugin);
        let kept = self.libraries.reading().get(&key).and_then(|e| e.etag.clone());
        let fetched = match (&kept, ask.req.try_clone()) {
            (Some(tag), Some(whole)) => {
                match self.fetch(&key, ask.req.header(reqwest::header::IF_NONE_MATCH, tag)).await {
                    // What it's unchanged from went meanwhile, to make room.
                    Ok(Fetched::Unchanged) if !self.libraries.reading().contains_key(&key) => {
                        self.fetch(&key, whole).await
                    }
                    fetched => fetched,
                }
            }
            _ => self.fetch(&key, ask.req).await,
        };
        match fetched {
            Ok(Fetched::Unchanged) => {
                let mut guard = self.libraries.writing();
                let Some(e) = guard.get_mut(&key).filter(|_| kept.is_some()) else { return Err(unmodified()) };
                e.fetched_at = self.clock.now();
                e.ttl = ask.ttl;
                e.failed = None;
                Ok(Library { items: e.items.clone(), stale: None })
            }
            Ok(Fetched::Changed(items, etag)) => {
                let entry = LibraryEntry {
                    url: ask.url,
                    version: ask.version,
                    items: items.clone(),
                    etag,
                    fetched_at: self.clock.now(),
                    ttl: ask.ttl,
                    failed: None,
                    used: self.uses.fetch_add(1, Ordering::Relaxed).into(),
                };
                self.store_library(key, entry, changes);
                Ok(Library { items, stale: None })
            }
            Err(e) => {
                tracing::warn!(plugin = %key.plugin, error = %e, "library refresh failed");
                if let Some(entry) = self.libraries.writing().get_mut(&key) {
                    entry.failed = Some(e.clone());
                }
                Err(e)
            }
        }
    }

    /// How often `plugin` has changed.
    fn changes(&self, plugin: &str) -> u64 {
        self.changes.locked().get(plugin).copied().unwrap_or_default()
    }

    /// Keeps `entry`, unless its plugin changed since it was asked (after
    /// `changes`), and drops any gone: there's one per plugin and user, and
    /// a user may not come back.
    fn store_library(&self, key: LibraryKey, entry: LibraryEntry, changes: u64) {
        let mut guard = self.libraries.writing();
        guard.retain(|_, e| !e.gone(&self.clock));
        let plugin = key.plugin.clone();
        // What it takes the place of is let go once the lock is.
        let was = if self.changes(&plugin) == changes { guard.insert(key, entry) } else { None };
        drop(guard);
        self.library_locks.sweep();
        drop(was);
        self.pool(&plugin).locked().sweep();
    }

    fn pool(&self, plugin: &str) -> Arc<Mutex<Pool>> {
        self.pools.locked().entry(plugin.to_owned()).or_default().clone()
    }

    /// The library `req` asks its plugin for, for `key`: the very one kept,
    /// if another user was answered the same.
    async fn fetch(&self, key: &LibraryKey, req: reqwest::RequestBuilder) -> Result<Fetched, CallFailed> {
        traced(key.plugin.clone(), service::LIBRARY.to_owned(), None, async {
            let r = req.send().await.map_err(CallFailed::unreached)?;
            if r.status() == reqwest::StatusCode::NOT_MODIFIED {
                return Ok(Fetched::Unchanged);
            }
            let etag = r.headers().get(reqwest::header::ETAG).and_then(|v| v.to_str().ok()).map(str::to_owned);
            let mut reading = Reading::new(self.pool(&key.plugin), self.room.clone(), key.withheld.clone());
            let mut full = false;
            let read = crate::body::plugin_answer_pieces(r, crate::body::PLUGIN_LIBRARY_MAX, |piece| {
                reading.take(piece)?;
                full = self.room.over() && !self.make_room();
                if full { Err(String::new()) } else { Ok(()) }
            });
            let read = read.await;
            if full {
                return Err(self.no_room(&key.plugin));
            }
            read?;
            let titles = reading.ended().map_err(|e| format!("unexpected answer: {e}"))?;
            Ok(Fetched::Changed(self.once(&key.plugin, titles), etag))
        })
        .await
    }

    /// `titles` as `plugin`'s library: the one kept, where it's the same.
    fn once(&self, plugin: &str, titles: Vec<Arc<HeldItem>>) -> Arc<HeldLibrary> {
        let library = HeldLibrary::new(titles);
        let guard = self.libraries.reading();
        let kept = guard.iter().filter(|(k, _)| k.plugin == plugin).map(|(_, e)| &e.items);
        match kept.into_iter().find(|kept| kept.same(&library)) {
            Some(kept) => kept.clone(),
            None => Arc::new(library),
        }
    }

    /// Lets go the libraries used least lately that no request is using,
    /// until what's held is within its bound; whether it is.
    fn make_room(&self) -> bool {
        let mut guard = self.libraries.writing();
        while self.room.over() {
            let sharing = |of: &Arc<HeldLibrary>| guard.values().filter(|e| Arc::ptr_eq(&e.items, of)).count();
            let idle = guard.iter().filter(|(_, e)| Arc::strong_count(&e.items) == sharing(&e.items));
            let last = |e: &LibraryEntry| {
                let shared = guard.values().filter(|o| Arc::ptr_eq(&o.items, &e.items));
                shared.map(|o| o.used.load(Ordering::Relaxed)).max()
            };
            let Some((key, e)) = idle.min_by_key(|(_, e)| last(e)) else { return false };
            tracing::info!(plugin = %key.plugin, titles = e.items.len(), limit = self.room.limit(), "a library let go to make room: it's read again when it's asked for");
            let (plugin, going) = (key.plugin.clone(), e.items.clone());
            guard.retain(|_, e| !Arc::ptr_eq(&e.items, &going));
            drop(going);
            self.pool(&plugin).locked().sweep();
        }
        true
    }

    /// Why `plugin`'s library isn't shown: it takes more than there's room
    /// for beside those in use.
    fn no_room(&self, plugin: &str) -> CallFailed {
        let mib = self.room.limit() >> 20;
        tracing::error!(%plugin, limit_mib = mib, "a library doesn't fit in what the server keeps of them: raise PALANTARR_LIBRARY_CACHE_MB, and the server's memory with it");
        format!("its library doesn't fit in the {mib} MiB the server keeps of them: an admin can raise it").into()
    }

    /// Returns request statuses for `items` on `p` as `who` sees them, serving
    /// fresh entries from cache and fetching only stale or unseen items.
    pub async fn request_status(
        &self,
        who: Who<'_>,
        p: &Plugin,
        items: &[ItemRef],
    ) -> Result<Vec<ItemStatus>, CallFailed> {
        if items.is_empty() {
            return Ok(vec![]);
        }
        let ttl = self.lifetime(p, service::REQUEST_STATUS);
        if ttl.is_zero() {
            return call::<Vec<ItemStatus>, _>(who, p, service::REQUEST_STATUS, &items).await;
        }
        let mut out = vec![];
        let mut missing = vec![];
        {
            let guard = self.statuses.reading();
            for item in items {
                let key = (
                    p.manifest.id.clone(),
                    who.user.id.clone(),
                    item.media_type.clone(),
                    item.item_id.clone(),
                    item.variant.clone(),
                    item.parts.clone(),
                );
                match guard.get(&key) {
                    Some(e)
                        if e.url == p.url
                            && e.version == p.manifest.version
                            && self.clock.since(e.fetched_at) < e.ttl =>
                    {
                        out.extend(e.status.clone());
                    }
                    _ => missing.push(item.clone()),
                }
            }
        }
        if !missing.is_empty() {
            let changes = self.changes(&p.manifest.id);
            let fetched = call::<Vec<ItemStatus>, _>(who, p, service::REQUEST_STATUS, &missing).await?;
            let now = self.clock.now();
            let mut guard = self.statuses.writing();
            guard.retain(|_, e| self.clock.since(e.fetched_at) < e.ttl);
            let kept = if self.changes(&p.manifest.id) == changes { missing.as_slice() } else { &[] };
            for item in kept {
                let status = fetched.iter().find(|s| s.item == *item).cloned();
                guard.insert(
                    (
                        p.manifest.id.clone(),
                        who.user.id.clone(),
                        item.media_type.clone(),
                        item.item_id.clone(),
                        item.variant.clone(),
                        item.parts.clone(),
                    ),
                    StatusEntry {
                        url: p.url.clone(),
                        version: p.manifest.version.clone(),
                        status,
                        fetched_at: now,
                        ttl,
                    },
                );
            }
            out.extend(fetched);
        }
        Ok(out)
    }

    /// Every title `p` says its account, `who`'s, took up
    /// ([`ProgressQuery::taken_up`]), of whatever media type: Home's shelves
    /// and a shelf's pages ask at once and one after another, and it may
    /// read its whole upstream to say it, so it's asked once in its lifetime.
    /// A failure is never kept.
    pub fn taken_up(
        &self,
        who: Who<'_>,
        p: &Plugin,
        deadline: Deadline,
    ) -> impl Future<Output = Result<Arc<Progress>, CallFailed>> + use<'_> {
        let key = (p.manifest.id.clone(), who.user.id.clone());
        let (url, version) = (p.url.clone(), p.manifest.version.clone());
        let ttl = self.lifetime(p, service::PROGRESS);
        let query = ProgressQuery::taken_up();
        let ask = self.breaker.call::<Progress, _>(who, p, service::PROGRESS, &query, deadline);
        async move {
            let _guard = self.taken_up_locks.of(&key).lock_owned().await;
            let kept = |e: &TakenUpEntry| e.url == url && e.version == version && !e.gone(&self.clock);
            if let Some(e) = self.taken_up.locked().get(&key).filter(|e| kept(e)) {
                return Ok(e.said.clone());
            }
            let changes = self.changes(&key.0);
            let said = Arc::new(ask.await?.only(&query));
            let mut guard = self.taken_up.locked();
            guard.retain(|_, e| !e.gone(&self.clock));
            if self.changes(&key.0) == changes && !ttl.is_zero() {
                guard.insert(key, TakenUpEntry { url, version, said: said.clone(), fetched_at: self.clock.now(), ttl });
            }
            drop(guard);
            self.taken_up_locks.sweep();
            Ok(said)
        }
    }

    /// Held while the policies are asked what `user` may see: pages asked for
    /// at once ask them once. None by `deadline`: whoever holds it stalled.
    pub async fn deciding(&self, user: &User, deadline: Deadline) -> Option<tokio::sync::OwnedMutexGuard<()>> {
        self.visible_locks.sweep();
        let turn = self.visible_locks.of(&visible_key(user)).lock_owned();
        match deadline.within(async { Ok(turn.await) }).await {
            Ok(turn) => Some(turn),
            Err(e) => {
                tracing::warn!(error = ?e, "another page of the user's still waits on the policies: this one asks them itself");
                None
            }
        }
    }

    /// Which copies in `libraries` are one item, whoever sees them: worked
    /// out once while they're the last asked about.
    pub fn linked(&self, libraries: &[(String, Arc<HeldLibrary>)]) -> Arc<Groups> {
        let mut last = self.linked.locked();
        if let Some((_, groups)) = last.as_ref().filter(|(of, _)| of.is(libraries)) {
            return groups.clone();
        }
        let groups = Arc::new(linked(libraries));
        *last = Some((Of::the(libraries), groups.clone()));
        groups
    }

    /// What `user` may see of `libraries` as `policies` last decided, as
    /// groups of the copies that are one item: kept while
    /// the libraries are the very ones decided on, the policies the same
    /// (and unchanged), and none of their lifetimes has passed.
    pub fn visible(
        &self,
        user: &User,
        libraries: &[(String, Arc<HeldLibrary>)],
        policies: &[Arc<Plugin>],
    ) -> Option<Arc<Groups>> {
        let guard = self.visible.locked();
        let e = guard.get(&visible_key(user))?;
        let fresh = self.clock.since(e.decided_at) < e.ttl;
        (e.of.is(libraries) && fresh && e.policies == decided_by(policies)).then(|| e.kept.clone())
    }

    /// Keeps what `policies` decided `user` may see of `libraries` (see
    /// [`MediaCache::visible`]), for the shortest of the policies' lifetimes.
    pub fn keep_visible(
        &self,
        user: &User,
        libraries: &[(String, Arc<HeldLibrary>)],
        policies: &[Arc<Plugin>],
        kept: Arc<Groups>,
    ) {
        let ttl = policies.iter().map(|p| self.lifetime(p, service::POLICY)).min().unwrap_or(self.ttl);
        if ttl.is_zero() {
            return;
        }
        let entry = VisibleEntry {
            of: Of::the(libraries),
            policies: decided_by(policies),
            kept,
            decided_at: self.clock.now(),
            ttl,
        };
        let mut guard = self.visible.locked();
        guard.retain(|_, e| self.clock.since(e.decided_at) < e.ttl);
        guard.insert(visible_key(user), entry);
    }

    /// `p`'s files of `item` that `user` was let download, as `policies`
    /// decided: kept for [`DOWNLOADABLE_FOR`], while `p` and the policies
    /// are the same and unchanged.
    pub fn downloadable(
        &self,
        user: &User,
        p: &Plugin,
        item: &ItemRef,
        policies: &[Arc<Plugin>],
    ) -> Option<Vec<MediaAsset>> {
        let guard = self.downloadable.locked();
        let e = guard.get(&downloadable_key(user, p, item))?;
        let fresh = self.clock.since(e.decided_at) < DOWNLOADABLE_FOR;
        let same = e.url == p.url && e.version == p.manifest.version && e.policies == decided_by(policies);
        (fresh && same).then(|| e.assets.clone())
    }

    /// Keeps that `user` may download `assets` of `p`'s `item` (see
    /// [`MediaCache::downloadable`]); not with caching off.
    pub fn keep_downloadable(
        &self,
        user: &User,
        p: &Plugin,
        item: &ItemRef,
        policies: &[Arc<Plugin>],
        assets: Vec<MediaAsset>,
    ) {
        if self.ttl.is_zero() {
            return;
        }
        let entry = DownloadableEntry {
            url: p.url.clone(),
            version: p.manifest.version.clone(),
            policies: decided_by(policies),
            assets,
            decided_at: self.clock.now(),
        };
        let mut guard = self.downloadable.locked();
        guard.retain(|_, e| self.clock.since(e.decided_at) < DOWNLOADABLE_FOR);
        guard.insert(downloadable_key(user, p, item), entry);
    }

    /// Forgets what `plugin`, a policy, decided: it changed what it decides by.
    pub fn forget_decisions(&self, plugin: &str) {
        let decided = |policies: &[(String, String, String)]| policies.iter().any(|(id, ..)| id == plugin);
        self.visible.locked().retain(|_, e| !decided(&e.policies));
        self.downloadable.locked().retain(|_, e| !decided(&e.policies));
    }

    /// Drops every cached entry for `plugin`, for every user, and keeps no
    /// library or status it's answering now.
    pub fn invalidate(&self, plugin: &str) {
        // Before they're dropped: one kept after is of the plugin as it is now.
        *self.changes.locked().entry(plugin.to_owned()).or_default() += 1;
        self.libraries.writing().retain(|k, _| k.plugin != plugin);
        self.pools.locked().remove(plugin);
        self.statuses.writing().retain(|k, _| k.0 != plugin);
        self.downloadable.locked().retain(|k, _| k.1 != plugin);
        self.taken_up.locked().retain(|k, _| k.0 != plugin);
        self.forget_decisions(plugin);
    }
}

/// A lock for each key, made as it's asked for.
struct Locks<K>(Arc<Mutex<HashMap<K, Arc<tokio::sync::Mutex<()>>>>>);

impl<K: Clone + Eq + Hash> Locks<K> {
    fn of(&self, key: &K) -> Arc<tokio::sync::Mutex<()>> {
        self.0.locked().entry(key.clone()).or_default().clone()
    }

    /// Forgets the locks nobody holds or waits on: the next to ask makes
    /// another.
    fn sweep(&self) {
        self.0.locked().retain(|_, l| Arc::strong_count(l) > 1);
    }
}

impl<K> Clone for Locks<K> {
    fn clone(&self) -> Self {
        Locks(self.0.clone())
    }
}

impl<K> Default for Locks<K> {
    fn default() -> Self {
        Locks(Default::default())
    }
}

/// What was linked, and how.
type Linked = (Of, Arc<Groups>);

/// Which libraries something was worked out over: the very ones, though
/// they may have gone since.
struct Of(Vec<(String, Weak<HeldLibrary>)>);

impl Of {
    fn the(libraries: &[(String, Arc<HeldLibrary>)]) -> Self {
        Of(libraries.iter().map(|(plugin, l)| (plugin.clone(), Arc::downgrade(l))).collect())
    }

    fn is(&self, libraries: &[(String, Arc<HeldLibrary>)]) -> bool {
        self.0.len() == libraries.len()
            && self.0.iter().zip(libraries).all(|((p, a), (q, b))| p == q && std::ptr::eq(a.as_ptr(), Arc::as_ptr(b)))
    }
}

/// Each policy as it decided: id, URL and version.
fn decided_by(policies: &[Arc<Plugin>]) -> Vec<(String, String, String)> {
    let mut by =
        policies.iter().map(|p| (p.manifest.id.clone(), p.url.clone(), p.manifest.version.clone())).collect::<Vec<_>>();
    by.sort();
    by
}

/// Every library in `plugins` for `who`, and who failed: a plugin shown
/// from its last good library is in both, its failure marked stale.
pub async fn libraries(
    s: &AppState,
    who: Who<'_>,
    plugins: &Providers,
    deadline: Deadline,
) -> (Libraries, Vec<Failure>) {
    let accounts = Accounts::read(s, who.user).await;
    let library = |p: &Plugin| s.media_cache.library(who, p, accounts.withheld(&p.manifest), deadline);
    let (answers, mut failures) = fan_out(plugins, deadline, library).await;
    let mut out = Vec::with_capacity(answers.len());
    for (plugin, library) in answers {
        if let Some(error) = library.stale {
            failures.push(Failure { stale: true, ..error.of(plugin.clone()) });
        }
        out.push((plugin, library.items));
    }
    (out, failures)
}

struct LibraryEntry {
    url: String,
    version: String,
    items: Arc<HeldLibrary>,
    /// The plugin's tag for it, to ask whether it changed.
    etag: Option<String>,
    fetched_at: Instant,
    /// How long it's fresh: the plugin's own, or the server's.
    ttl: Duration,
    /// Why refreshing it failed, while it keeps failing.
    failed: Option<CallFailed>,
    /// When it was last asked for, among [`MediaCache::uses`].
    used: AtomicU64,
}

impl LibraryEntry {
    /// Whether it's of the plugin as it is.
    fn answers(&self, ask: &Ask) -> bool {
        self.url == ask.url && self.version == ask.version
    }

    /// Past its lifetime and the time it's shown after.
    fn gone(&self, clock: &Clock) -> bool {
        clock.since(self.fetched_at) >= self.ttl + STALE_FOR
    }
}

struct VisibleEntry {
    /// The libraries decided on.
    of: Of,
    policies: Vec<(String, String, String)>,
    kept: Arc<Groups>,
    decided_at: Instant,
    ttl: Duration,
}

/// A user and their group (what the policies are told of them), and the
/// media types they're shown.
type VisibleKey = (String, String, Types);

fn visible_key(user: &User) -> VisibleKey {
    (user.id.clone(), user.group.clone(), user.types.clone())
}

struct DownloadableEntry {
    url: String,
    version: String,
    policies: Vec<(String, String, String)>,
    assets: Vec<MediaAsset>,
    decided_at: Instant,
}

/// The user ([`VisibleKey`]), then the plugin, media type and item id.
type DownloadableKey = (VisibleKey, String, String, String);

fn downloadable_key(user: &User, p: &Plugin, item: &ItemRef) -> DownloadableKey {
    (visible_key(user), p.manifest.id.clone(), item.media_type.clone(), item.item_id.clone())
}

struct StatusEntry {
    url: String,
    version: String,
    status: Option<ItemStatus>,
    fetched_at: Instant,
    ttl: Duration,
}

/// Plugin, then user.
type TakenUpKey = (String, String);

struct TakenUpEntry {
    url: String,
    version: String,
    said: Arc<Progress>,
    fetched_at: Instant,
    ttl: Duration,
}

impl TakenUpEntry {
    fn gone(&self, clock: &Clock) -> bool {
        clock.since(self.fetched_at) >= self.ttl
    }
}

/// A plugin, and who it answered: it's told who's asking, and may answer
/// each user differently.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct LibraryKey {
    plugin: String,
    /// None: everyone, as the plugin says.
    user: Option<String>,
    /// What its items were kept without.
    withheld: Withheld,
}

/// Plugin, user, then the item: media type, id, variant, parts.
type StatusKey = (String, String, String, String, Option<String>, Vec<String>);

/// A library as a plugin answered it: unchanged from what the caller kept,
/// or the items and their tag.
enum Fetched {
    Unchanged,
    Changed(Arc<HeldLibrary>, Option<String>),
}

/// What asking a plugin for its library needs, built while the caller is
/// at hand.
struct Ask {
    url: String,
    version: String,
    ttl: Duration,
    req: reqwest::RequestBuilder,
}

/// Why an answer of "not modified" to one who kept nothing is none.
fn unmodified() -> CallFailed {
    String::from("answered not modified, to nothing").into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(fetched_at: Instant) -> LibraryEntry {
        LibraryEntry {
            url: "u".into(),
            version: "0".into(),
            items: Arc::default(),
            etag: None,
            fetched_at,
            ttl: Duration::from_secs(30),
            failed: None,
            used: 0.into(),
        }
    }

    #[test]
    fn storing_a_library_drops_the_ones_gone() {
        let cache = MediaCache::new(Duration::from_secs(30), Clock::default(), Breaker::default());
        let long_ago = cache.clock.now();
        cache.clock.advance(Duration::from_secs(30) + STALE_FOR);
        let of = |user: &str| LibraryKey { plugin: "p".into(), user: Some(user.into()), withheld: Withheld::default() };
        cache.store_library(of("ada"), entry(long_ago), 0);
        cache.store_library(of("bob"), entry(cache.clock.now()), 0);
        let keys: Vec<LibraryKey> = cache.libraries.reading().keys().cloned().collect();
        assert_eq!(keys, [of("bob")]);
    }
}
