//! A manager's store: its records, by collection and key.

use chrono::Utc;
use palantarr_sdk::{
    DocFilter, DocQuery,
    runtime::{self, Expect, PluginError},
    store_query::QUERY_LIMIT_MAX,
};
use serde::{Serialize, de::DeserializeOwned};

/// A record a manager keeps: the collection it's kept in, and its key.
pub trait Keyed: Serialize + DeserializeOwned + Clone + Send + Sync + 'static {
    const COLLECTION: &'static str;
    /// The field of its record its key is kept in.
    const KEY_FIELD: &'static str = "id";
    fn key(&self) -> &str;
    /// When it was last changed, where it keeps that: set as it's written,
    /// and not part of what it says.
    fn stamp_mut(&mut self) -> Option<&mut String> {
        None
    }
    /// Stamped as changed now.
    fn touched(mut self) -> Self {
        if let Some(at) = self.stamp_mut() {
            *at = Utc::now().to_rfc3339();
        }
        self
    }
}

/// A manager's records of one kind, kept in the store of the server it's
/// registered with and nowhere else: unregistered, or with a store that
/// fails, it's an error, never an empty list.
pub struct Collection<T>(std::marker::PhantomData<fn() -> T>);

impl<T> Default for Collection<T> {
    fn default() -> Self {
        Collection(std::marker::PhantomData)
    }
}

impl<T> Clone for Collection<T> {
    fn clone(&self) -> Self {
        Self::default()
    }
}

impl<T: Keyed> Collection<T> {
    pub async fn list(&self) -> Result<Vec<T>, PluginError> {
        let read = served()?.store().list_all::<T>(T::COLLECTION, "", Some(200)).await?;
        Ok(read.into_iter().map(|d| d.value).collect())
    }

    /// Hands each to `take`, in key order, holding no more than a page of
    /// them.
    pub async fn each(&self, mut take: impl FnMut(T)) -> Result<(), PluginError> {
        let mut after = None;
        loop {
            let read = served()?.store().list::<T>(T::COLLECTION, after.as_deref(), Some(QUERY_LIMIT_MAX)).await?;
            read.items.into_iter().for_each(|d| take(d.value));
            match read.next {
                Some(next) => after = Some(next),
                None => return Ok(()),
            }
        }
    }

    /// Those `q` asks for, every one of them (its limit is how many are
    /// read at a time).
    pub async fn query(&self, q: &DocQuery) -> Result<Vec<T>, PluginError> {
        let read = served()?.store().query_all::<T>(T::COLLECTION, q).await?;
        Ok(read.into_iter().map(|d| d.value).collect())
    }

    /// The first `q` asks for, if any.
    pub async fn first(&self, q: DocQuery) -> Result<Option<T>, PluginError> {
        let page = served()?.store().query::<T>(T::COLLECTION, &q.limit(1)).await?;
        Ok(page.items.into_iter().next().map(|d| d.value))
    }

    /// How many `q` asks for.
    pub async fn count(&self, q: &DocQuery) -> Result<u64, PluginError> {
        Ok(served()?.store().count(T::COLLECTION, q).await?)
    }

    pub async fn get(&self, key: &str) -> Result<Option<T>, PluginError> {
        Ok(served()?.store().get::<T>(T::COLLECTION, key).await?.map(|d| d.value))
    }

    pub async fn put(&self, rec: &T) -> Result<(), PluginError> {
        served()?
            .store()
            .put(T::COLLECTION, rec.key(), rec, Expect::Any)
            .await?
            .map_err(|c| PluginError::Upstream(format!("store put failed: {}", c.error)))?;
        Ok(())
    }

    /// The record `key`, held for one writer at a time in this process
    /// until the [`Held`] is dropped: read it after this, change it, write
    /// it, and no other writer holding it changes it in between (events
    /// handled side by side, a search beside an import).
    pub async fn held(&self, key: &str) -> Result<Held, PluginError> {
        Ok(Held::take(format!("{}\0{}\0{key}", served()?.server(), T::COLLECTION)).await)
    }

    /// Whether there was one to delete.
    pub async fn delete(&self, key: &str) -> Result<bool, PluginError> {
        let deleted = served()?.store().delete(T::COLLECTION, key, Expect::Any).await?;
        deleted.map_err(|c| PluginError::Upstream(format!("store delete failed: {}", c.error)))
    }
}

impl<T: Keyed + PartialEq> Collection<T> {
    /// Keeps `rec` among `kept` (what the store has: as read, and as written
    /// since), writing it, stamped, only when it says something the one
    /// kept doesn't: a scan that finds nothing changed writes nothing.
    /// Whether it was written.
    pub async fn keep(&self, kept: &mut Vec<T>, rec: T) -> Result<bool, PluginError> {
        let at = kept.iter().position(|k| k.key() == rec.key());
        if at.is_some_and(|i| unchanged(&kept[i], &rec)) {
            return Ok(false);
        }
        let rec = rec.touched();
        self.put(&rec).await?;
        match at {
            Some(i) => kept[i] = rec,
            None => kept.push(rec),
        }
        Ok(true)
    }
}

/// A record held by [`Collection::held`].
pub struct Held(#[expect(dead_code, reason = "held until dropped")] futures::lock::OwnedMutexGuard<()>);

type Holds = std::collections::HashMap<String, std::sync::Weak<futures::lock::Mutex<()>>>;
static HOLDS: std::sync::LazyLock<std::sync::Mutex<Holds>> = std::sync::LazyLock::new(Default::default);

impl Held {
    async fn take(at: String) -> Self {
        let lock = {
            let mut holds = HOLDS.lock().unwrap_or_else(|e| e.into_inner());
            holds.retain(|_, held| held.strong_count() > 0);
            match holds.get(&at).and_then(std::sync::Weak::upgrade) {
                Some(lock) => lock,
                None => {
                    let lock = std::sync::Arc::new(futures::lock::Mutex::new(()));
                    holds.insert(at, std::sync::Arc::downgrade(&lock));
                    lock
                }
            }
        };
        Held(lock.lock_owned().await)
    }
}

/// Whether `a` and `b` say the same but for their stamps.
pub fn unchanged<T: Keyed + PartialEq>(a: &T, b: &T) -> bool {
    let unstamped = |r: &T| {
        let mut r = r.clone();
        if let Some(at) = r.stamp_mut() {
            at.clear();
        }
        r
    };
    unstamped(a) == unstamped(b)
}

/// The server the plugin is registered with.
pub fn served() -> Result<runtime::Host, PluginError> {
    runtime::host().ok_or_else(|| PluginError::Upstream("not registered with a server".into()))
}

/// Those whose `field`, a day (`YYYY-MM-DD`), is in `query`'s days.
pub fn dated(field: &str, query: &palantarr_sdk::CalendarQuery) -> DocQuery {
    use palantarr_sdk::FilterOp;
    DocQuery::default().and(DocFilter::new(field, FilterOp::Gte, query.start.to_string())).and(DocFilter::new(
        field,
        FilterOp::Lte,
        query.end.to_string(),
    ))
}
