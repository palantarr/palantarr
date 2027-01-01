//! Looking after what's kept, once a pass got through: whether the
//! server's copies are still those kept ([`Offline::look`]), keeping again
//! those that changed, and the user's rules ([`super::rules`]).
//!
//! It runs beside the passes, one at a time: a pass never waits for a
//! download. What a rule keeps, a rule may let go: when it matches no
//! more (off a whole listing: one a plugin is missing from says nothing),
//! or to stay under the limit, those opened least lately first. Never one
//! kept by hand, one being played, or any while the user's changes wait to
//! go: whose they are isn't known here (the documents are never read).

use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
    time::{Duration, Instant},
};

use palantarr_api::ServerCopy;
use palantarr_sdk::sync::{Locked as _, RwLocked as _};
use palantarr_store::user_tags::UserTag;

use super::{
    ItemKey, LISTING_EVERY, Offline,
    book::Passed,
    keeping::{Stop, Terms, against},
    rules::{KeptBy, Match, Matches, Spare, making_room},
};
use crate::{
    api::AppState,
    follow::Follow,
    media::{Shared, held},
    users::Permission,
};

/// How long after a keeping nobody asked for failed before it's tried again.
const AGAIN_AFTER: Duration = Duration::from_secs(15 * 60);
/// The kept items looked at in one run, at most.
const LOOKED_AT: usize = 20;

/// When each kept item was last looked at, and when each keeping nobody
/// asked for was last tried: this run's.
#[derive(Default)]
pub(super) struct Lately {
    looked: HashMap<ItemKey, Instant>,
    tried: HashMap<ItemKey, Instant>,
}

/// What a run of the rules goes by.
struct Run {
    matches: Matches,
    /// Kept before it began: what may make room for another.
    before: HashSet<ItemKey>,
    /// The user's changes wait to go: nothing is let go.
    unsent: bool,
}

impl Offline {
    /// Looks after what's kept, off `f`'s server, unless that's under way.
    pub(crate) fn tend(self: &Arc<Self>, s: &AppState, f: &Follow) {
        let Ok(turn) = self.tending.clone().try_lock_owned() else { return };
        let (me, s, f) = (self.clone(), s.clone(), f.clone());
        tokio::spawn(async move {
            let _turn = turn;
            let _busy = me.while_passing();
            if !me.may_there(Permission::KeepOffline.name()) {
                return;
            }
            me.look(&f).await;
            me.keep_changed(&s, &f).await;
            me.have_openers(&s).await;
            let before = me.book.locked().clone();
            if let Err(error) = me.follow_rules(&s, &f).await {
                tracing::warn!(%error, "the rules for what's kept offline stopped short, to go on next time");
            }
            me.let_unneeded_go(&s).await;
            let changed = *me.book.locked() != before;
            if changed && let Err(error) = me.save_book().await {
                tracing::error!(%error, "what the rules did can't be written down");
            }
        });
    }

    /// Once what's under way in looking after what's kept is done.
    pub async fn tended(&self) {
        let _done = self.tending.lock().await;
    }

    // --- The server's copies ---

    /// Has the next pass take the listing, and ask after each kept item,
    /// however lately it did.
    pub(crate) fn look_again(&self) {
        *self.listed.locked() = None;
        self.lately.locked().looked.clear();
    }

    /// Asks the server about the items kept, those not looked at lately,
    /// and notes which it has another copy of now.
    async fn look(&self, f: &Follow) {
        let due: Vec<ItemKey> = {
            let kept = self.kept.reading();
            let mut lately = self.lately.locked();
            lately.looked.retain(|key, _| kept.contains_key(key));
            let due = |key: &&ItemKey| lately.looked.get(key).is_none_or(|at| at.elapsed() >= LISTING_EVERY);
            kept.keys().filter(due).take(LOOKED_AT).cloned().collect()
        };
        for key in due {
            self.lately.locked().looked.insert(key.clone(), Instant::now());
            let now = match self.files_to_keep(f, &key).await {
                Ok(now) => now,
                Err(error) => {
                    // Not reachable, or not this item: the rest next time.
                    tracing::warn!(?key, %error, "couldn't ask whether a kept item changed");
                    return;
                }
            };
            let Some(was) = self.kept.reading().get(&key).map(|r| (against(&r.files, &now), r.server_copy)) else {
                continue;
            };
            if was.0 == was.1 {
                continue;
            }
            if was.0 == ServerCopy::Changed {
                tracing::info!(?key, "the server has another copy of a kept item");
            }
            if let Err(error) = self.amend(&key, |r| r.server_copy = was.0).await {
                tracing::warn!(?key, %error, "whether a kept item changed couldn't be noted");
            }
        }
    }

    /// Keeps again each item the server has another copy of, but one being
    /// played: the copy here stays until the new one is whole.
    async fn keep_changed(&self, s: &AppState, f: &Follow) {
        let changed: Vec<(ItemKey, Option<KeptBy>, u64)> = {
            let kept = self.kept.reading();
            let changed = kept.iter().filter(|(_, r)| r.server_copy == ServerCopy::Changed);
            changed.map(|(key, r)| (key.clone(), r.rule.clone(), r.size())).collect()
        };
        for (key, rule, had) in changed {
            if self.in_play(&key) || self.tried_lately(&key) || !self.network_lets().await {
                continue;
            }
            // A rule's stays under the limit; one kept by hand has none.
            let room = rule.is_some().then(|| self.room().saturating_add(had));
            if let Some(begun) = self.begin(&key, rule) {
                self.trying(&key);
                let _ = self.keep_now(s, f, &begun, &Terms { room, automatic: true }).await; // told: beside the item
            }
        }
    }

    fn tried_lately(&self, key: &ItemKey) -> bool {
        self.lately.locked().tried.get(key).is_some_and(|at| at.elapsed() < AGAIN_AFTER)
    }

    fn trying(&self, key: &ItemKey) {
        self.lately.locked().tried.insert(key.clone(), Instant::now());
    }

    // --- The rules ---

    /// The rules, once: what matches none any more let go, the rest held
    /// under the limit, and what they match kept, one at a time.
    async fn follow_rules(&self, s: &AppState, f: &Follow) -> Result<(), String> {
        let rules = self.rules();
        if !rules.any() {
            return Ok(());
        }
        let tags = s.store.user_tags(&f.owner).await.map_err(|e| format!("the user's tags: {e}"))?;
        let (matches, whole) = self.matched(&tags);
        let before = self.kept.reading().keys().cloned().collect();
        let unsent = crate::follow::status(s).await?.pending > 0;
        let run = Run { matches, before, unsent };
        if whole {
            self.let_go_unmatched(&run).await?;
        }
        self.back_under_limit(&run).await?;
        for m in &run.matches.there {
            self.consider(s, f, m, &run).await?;
        }
        Ok(())
    }

    /// What the rules match of the listing, with this device's own `tags`
    /// on its items beside the server's; and whether the listing is whole.
    fn matched(&self, tags: &[UserTag]) -> (Matches, bool) {
        let listing = self.listing.reading();
        let items = held(listing.items.clone());
        let mut items: Vec<Shared<'_>> = items.iter().map(Shared::from).collect();
        crate::tags::onto(tags, &mut items);
        let asked = listing.asked.iter().cloned().collect();
        (Matches::of(&self.rules(), &items, &asked), listing.whole)
    }

    /// Lets go what a rule kept and none matches now, and forgets what was
    /// said of others that don't. A rule switched off lets nothing go.
    async fn let_go_unmatched(&self, run: &Run) -> Result<(), String> {
        let rules = self.rules();
        let unmatched: Vec<ItemKey> = {
            let kept = self.kept.reading();
            let gone = |key: &ItemKey, by: &Option<KeptBy>| {
                by.as_ref().is_some_and(|by| by.on(&rules)) && run.matches.left_out(key)
            };
            kept.iter().filter(|(key, r)| gone(key, &r.rule)).map(|(key, _)| key.clone()).collect()
        };
        for key in unmatched {
            if run.unsent || self.in_play(&key) {
                tracing::info!(?key, "a kept item no rule matches stays for now: it's open, or changes wait to go");
                continue;
            }
            self.let_go(&key, "Removed: no rule of yours matches it any more", None).await?;
        }
        self.book.locked().keep_notes(|p| !run.matches.left_out(&p.key));
        Ok(())
    }

    /// Lets go what the rules kept past the limit: it was made smaller, or
    /// more was kept by hand.
    async fn back_under_limit(&self, run: &Run) -> Result<(), String> {
        let over = self.used().saturating_sub(self.rules().limit_bytes);
        if over == 0 {
            return Ok(());
        }
        let (spare, _) = self.spare(run);
        let all = || spare.iter().map(|s| s.key.clone()).collect();
        for key in making_room(spare.clone(), over).unwrap_or_else(all) {
            self.let_go(&key, "Removed: over your limit", Some("removed to stay under your limit")).await?;
        }
        Ok(())
    }

    /// Keeps matched item `m`, if it isn't, making room for it once; or
    /// notes why not.
    async fn consider(&self, s: &AppState, f: &Follow, m: &Match, run: &Run) -> Result<(), String> {
        if !m.by.on(&self.rules()) || self.has(&m.copies) {
            return Ok(());
        }
        let noted = self.book.locked().passed(&m.copies).cloned();
        if noted.as_ref().is_some_and(|p| p.by_hand) || self.tried_lately(&m.key) {
            return Ok(());
        }
        let (mut needs, mut settled) = noted.map_or((None, false), |p| (p.needs, p.settled));
        if !self.network_lets().await {
            self.passed_over(m, "waiting for a network that isn't metered", needs, settled);
            return Ok(());
        }
        if needs.is_none() {
            match self.files_to_keep(f, &m.key).await {
                Ok(files) => needs = Some(files.iter().filter_map(|w| w.asset.size_bytes).sum()),
                Err(why) => {
                    self.trying(&m.key);
                    self.passed_over(m, &why, None, settled);
                    return Ok(());
                }
            }
        }
        let takes = needs.unwrap_or_default();
        if !self.made_room(m, takes, &mut settled, run).await? {
            let why = "no room under your limit";
            self.passed_over(m, why, needs, settled);
            return Ok(());
        }
        self.keep_matched(s, f, m, settled).await;
        Ok(())
    }

    /// Whether there's room for `m`, which takes `takes`: made, if need be
    /// and it's its first turn (`settled` after it).
    async fn made_room(&self, m: &Match, takes: u64, settled: &mut bool, run: &Run) -> Result<bool, String> {
        let short = takes.saturating_sub(self.room());
        if short == 0 {
            return Ok(true);
        }
        if *settled || takes > self.rules().limit_bytes {
            *settled = true;
            return Ok(false);
        }
        let (spare, held) = self.spare(run);
        let Some(going) = making_room(spare, short) else {
            // What's held now may make room another time.
            *settled = !held;
            return Ok(false);
        };
        for key in going {
            let what = format!("Removed: opened least lately, to make room for {}", m.title);
            self.let_go(&key, &what, Some(&format!("removed to make room for {}", m.title))).await?;
        }
        *settled = true;
        Ok(true)
    }

    /// Keeps `m` for its rule in the room there is, and notes how it went.
    async fn keep_matched(&self, s: &AppState, f: &Follow, m: &Match, settled: bool) {
        self.trying(&m.key);
        let Some(begun) = self.begin(&m.key, Some(m.by.clone())) else { return };
        let terms = Terms { room: Some(self.room()), automatic: true };
        let stopped = self.keep_now(s, f, &begun, &terms).await.err();
        let Some(stop) = stopped else {
            let mut book = self.book.locked();
            book.forget(&m.copies);
            book.did(&m.title, format!("Kept: {}", m.by.words()));
            return;
        };
        if stop == Stop::Removed {
            return;
        }
        // Said among what the rules passed over, not as a keeping of the user's.
        self.keeping.locked().remove(&m.key);
        let needs = if let Stop::Full(at_least) = stop { Some(at_least) } else { None };
        self.passed_over(m, &stop.to_string(), needs, settled || needs.is_some());
    }

    /// Notes that `m` isn't kept, and why.
    fn passed_over(&self, m: &Match, why: &str, needs: Option<u64>, settled: bool) {
        let (key, title) = (m.key.clone(), m.title.clone());
        self.book.locked().pass(Passed { key, title, why: why.into(), by_hand: false, needs, settled });
    }

    /// Whether an item is kept, or being, by any of its `copies`.
    fn has(&self, copies: &[ItemKey]) -> bool {
        let kept = self.kept.reading();
        let keeping = self.keeping.locked();
        copies.iter().any(|k| kept.contains_key(k) || keeping.get(k).is_some_and(|k| k.progress.error.is_none()))
    }

    /// What may make room: what a rule kept before this run, not being
    /// played nor kept again; and whether some is held for now that may later.
    fn spare(&self, run: &Run) -> (Vec<Spare>, bool) {
        let kept = self.kept.reading();
        let rules_own = kept.iter().filter(|(key, r)| r.rule.is_some() && run.before.contains(*key));
        let (mut spare, mut held) = (vec![], false);
        for (key, r) in rules_own {
            if run.unsent || self.in_play(key) || self.keeping.locked().contains_key(key) {
                held = true;
                continue;
            }
            spare.push(Spare { key: key.clone(), size: r.size(), opened: r.opened_at.unwrap_or(r.kept_at) });
        }
        (spare, held)
    }

    /// Removes `key`, a rule's, and says `did`; still matched, it's noted
    /// as not kept, `why`.
    async fn let_go(&self, key: &ItemKey, did: &str, why: Option<&str>) -> Result<(), String> {
        let Some((title, size)) = self.kept.reading().get(key).map(|r| (r.item.item.title.clone(), r.size())) else {
            return Ok(());
        };
        self.remove(key).await?;
        tracing::info!(?key, did, "a rule let a kept item go");
        let mut book = self.book.locked();
        book.did(&title, did.to_owned());
        if let Some(why) = why {
            let (key, why) = (key.clone(), why.to_owned());
            book.pass(Passed { key, title, why, by_hand: false, needs: Some(size), settled: true });
        }
        Ok(())
    }

    /// What's kept takes, by hand or not.
    fn used(&self) -> u64 {
        let items: u64 = self.kept.reading().values().map(super::Record::size).sum();
        items + self.openers_size()
    }

    /// What the limit leaves.
    pub(super) fn room(&self) -> u64 {
        self.rules().limit_bytes.saturating_sub(self.used())
    }
}

#[cfg(test)]
mod tests {
    use palantarr_api::KeepRules;
    use palantarr_sdk::{FromPlugin, Item, testing::TempDir};

    use super::{super::Record, *};

    #[tokio::test]
    async fn nothing_is_let_go_while_the_users_changes_wait() {
        let tmp = TempDir::new("tending-unsent");
        let copy = Offline::open(tmp.path(), 0).unwrap();
        let item = Item { id: "1".into(), media_type: "film".into(), title: "One".into(), ..Item::default() };
        let listed = FromPlugin { plugin: "vault".to_owned(), item };
        let key = ItemKey::of(&listed);
        let by = KeptBy::Tag("holiday".into());
        copy.kept.writing().insert(key.clone(), Record { rule: Some(by), ..Record::of(listed.clone()) });
        copy.listing.writing().items = vec![listed];
        let rules = KeepRules { tags: vec!["holiday".into()], ..KeepRules::default() };
        copy.set_rules(rules).await.unwrap();

        let run = |unsent| Run { matches: copy.matched(&[]).0, before: [key.clone()].into(), unsent };
        copy.let_go_unmatched(&run(true)).await.unwrap();
        assert!(copy.has(std::slice::from_ref(&key)));
        assert_eq!(copy.spare(&run(true)), (vec![], true), "nor to make room, for now");
        copy.let_go_unmatched(&run(false)).await.unwrap();
        assert!(!copy.has(std::slice::from_ref(&key)));
    }
}
