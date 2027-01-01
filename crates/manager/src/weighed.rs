//! Evidence weighed into an identify candidate, and what names a title.

use crate::path;

/// Evidence for an `identify` candidate, weighed into its confidence: what
/// agrees adds, what disagrees takes away.
#[derive(Clone, Debug, Default)]
pub struct Weighed {
    score: i32,
    pub evidence: Vec<palantarr_sdk::Evidence>,
    /// The signal its year came by, when not its name.
    year_from: Option<&'static str>,
}

impl Weighed {
    pub fn signal(&mut self, signal: &str, detail: impl Into<String>, weight: i32) {
        self.score += weight;
        self.evidence.push(palantarr_sdk::Evidence {
            signal: signal.into(),
            detail: detail.into(),
            agrees: weight >= 0,
        });
    }

    /// Its extension `ext` is one files of any media have
    /// ([`SHARED_EXTENSIONS`](palantarr_titles::platform::SHARED_EXTENSIONS)),
    /// and nothing says what's in it.
    pub fn holds_anything(&mut self, ext: &str) {
        self.signal("extension", format!(".{ext}: it may hold anything"), -15);
    }

    /// Starts weighing `item` for the manager of `media_type`, `reads`
    /// whether its name reads as that type's (`unlike` says how it doesn't).
    /// None when it isn't the manager's: another type's, or of no type and
    /// not reading as its own.
    pub fn start(item: &palantarr_sdk::IdentifyItem, media_type: &str, reads: bool, unlike: &str) -> Option<Self> {
        let mut w = Weighed::default();
        match (item.media_type.as_deref(), reads) {
            (Some(t), _) if t != media_type => return None,
            (None, false) => return None,
            (Some(_), false) => w.signal("name", unlike, -60),
            (Some(_), true) => w.signal("media_type", format!("its history says {media_type}"), 10),
            (None, true) => {}
        }
        Some(w)
    }

    /// Weighs what names an item: its name's reading `named`, when that
    /// [`path::speaks`]; otherwise the nearest folder `above` it whose name
    /// `reads` as a title, by its nearness. Either way, the nearest other
    /// folder naming the same title agrees, and gives the year and ids it
    /// lacks. None when nothing names it.
    pub fn named(
        &mut self,
        named: Named,
        above: &[path::Above],
        reads: impl Fn(&str) -> Option<Named>,
    ) -> Option<Named> {
        let (mut named, from) = path::titled(named, above, &reads)?;
        match from {
            None => self.signal("name", "a title", 40),
            Some(a) => {
                let said = format!("{} names it, {}", a.name, path::whereabouts(a));
                self.signal("path", said, path::nearness(40, a.up));
                if named.year.is_some() {
                    self.year_from = Some("path");
                }
            }
        }
        // Those past the one naming it (`above` is nearest first).
        let past = from.and_then(|a| above.iter().position(|b| std::ptr::eq(a, b))).map_or(0, |n| n + 1);
        self.agreed(&mut named, &above[past..], &reads);
        Some(named)
    }

    /// Weighs what a file's own metadata (`what`: its ComicInfo, its tags)
    /// names it, `embedded`: the file's `name` reading the same title
    /// agrees (giving the year and ids it lacks), one reading another
    /// disagrees; the nearest folder `above` naming it too agrees.
    pub fn embedded(
        &mut self,
        what: &str,
        mut embedded: Named,
        name: Named,
        above: &[path::Above],
        reads: impl Fn(&str) -> Option<Named>,
    ) -> Named {
        self.signal("embedded", format!("its {what} names {}", embedded.title), 50);
        if embedded.year.is_some() {
            self.year_from = Some("embedded");
        }
        if path::speaks(&name) {
            if palantarr_titles::same_title(&name.title, &embedded.title) {
                self.signal("name", "its name agrees", 15);
                embedded.year = embedded.year.or(name.year);
                for (scheme, id) in name.external_ids {
                    embedded.external_ids.entry(scheme).or_insert(id);
                }
            } else {
                self.signal("name", format!("its name says {}", name.title), -15);
            }
        }
        self.agreed(&mut embedded, above, &reads);
        embedded
    }

    /// The nearest of `above` naming the same title as `named` agrees, and
    /// gives the year and ids it lacks.
    fn agreed(&mut self, named: &mut Named, above: &[path::Above], reads: &impl Fn(&str) -> Option<Named>) {
        let agrees = above.iter().find_map(|a| {
            reads(&a.name).filter(|n| palantarr_titles::same_title(&n.title, &named.title)).map(|n| (a, n))
        });
        let Some((a, n)) = agrees else { return };
        let said = format!("{} agrees, {}", a.name, path::whereabouts(a));
        self.signal("path", said, path::nearness(15, a.up));
        if named.year.is_none() && n.year.is_some() {
            named.year = n.year;
            self.year_from = Some("path");
        }
        for (scheme, id) in n.external_ids {
            named.external_ids.entry(scheme).or_insert(id);
        }
    }

    /// Weighs one more signal into a candidate already made.
    pub fn adjust(c: &mut palantarr_sdk::Candidate, signal: &str, detail: impl Into<String>, weight: i32) {
        c.confidence = (i32::from(c.confidence) + weight).clamp(0, 100) as u8;
        c.evidence.push(palantarr_sdk::Evidence { signal: signal.into(), detail: detail.into(), agrees: weight >= 0 });
    }

    /// 0 to 100.
    pub fn confidence(&self) -> u8 {
        self.score.clamp(0, 100) as u8
    }

    /// The candidate `named` is, with ids the caller already knew, those
    /// its `sidecar` names (when it names this title) and, when `in_library` finds the title kept, the
    /// library's title, year and ids.
    pub fn candidate(
        mut self,
        item: &palantarr_sdk::IdentifyItem,
        media_type: &str,
        mut named: Named,
        parts: Vec<String>,
        sidecar: palantarr_titles::ids::Nfo,
        in_library: impl FnOnce(&Named) -> Option<Named>,
    ) -> palantarr_sdk::Candidate {
        if named.year.is_some() {
            self.signal(self.year_from.unwrap_or("name"), "a year", 15);
        }
        for (scheme, id) in &item.external_ids {
            named.external_ids.entry(scheme.clone()).or_insert_with(|| id.clone());
        }
        if !named.external_ids.is_empty() {
            self.signal("ids", "a catalogue id", 25);
        }
        let clash = sidecar.ids.iter().find_map(|(scheme, id)| {
            named.external_ids.get(scheme).filter(|n| *n != id).map(|n| format!("its .nfo says {scheme} {id}, not {n}"))
        });
        // Its ids are lent only where something holds them to this file:
        // the title the .nfo names, or ids the file already has.
        let titled = sidecar.titles.iter().any(|t| palantarr_titles::same_title(t, &named.title));
        let agreed = palantarr_titles::ids::agree(&sidecar.ids, &named.external_ids) == Some(true);
        match (clash, sidecar.titles.first()) {
            _ if sidecar.ids.is_empty() => {}
            (Some(clash), _) => self.signal("nfo", clash, -30),
            (None, Some(other)) if !titled => self.signal("nfo", format!("its .nfo names {other}"), -30),
            (None, _) if titled || agreed => {
                self.signal("nfo", "its .nfo names its ids", 20);
                for (scheme, id) in sidecar.ids {
                    named.external_ids.entry(scheme).or_insert(id);
                }
            }
            (None, _) => {}
        }
        if let Some(kept) = in_library(&named) {
            self.signal("library", format!("{} is in the library", kept.title), 20);
            named.title = kept.title;
            named.year = kept.year.or(named.year);
            for (scheme, id) in kept.external_ids {
                named.external_ids.entry(scheme).or_insert(id);
            }
        }
        palantarr_sdk::Candidate {
            media_type: media_type.into(),
            title: named.title,
            year: named.year,
            external_ids: named.external_ids,
            parts,
            confidence: self.confidence(),
            evidence: self.evidence,
        }
    }
}

/// A title as a name or the library gives it.
#[derive(Clone, Debug, Default)]
pub struct Named {
    pub title: String,
    pub year: Option<i32>,
    pub external_ids: std::collections::BTreeMap<String, String>,
}

impl Named {
    /// Whether `title` of `year` is it: the same title, and the same year
    /// where both say one.
    pub fn is(&self, title: &str, year: Option<i32>) -> bool {
        palantarr_titles::same_title(&self.title, title) && (self.year.is_none() || year.is_none() || self.year == year)
    }
}

/// What the first of `sidecars` that exists names (its first 64 KB), read
/// where it's called ([`waiting_here`](crate::files::waiting_here)).
pub fn sidecar(sidecars: impl IntoIterator<Item = std::path::PathBuf>) -> palantarr_titles::ids::Nfo {
    crate::files::waiting_here(|| first_nfo(sidecars))
}

fn first_nfo(sidecars: impl IntoIterator<Item = std::path::PathBuf>) -> palantarr_titles::ids::Nfo {
    use std::io::Read;
    for path in sidecars {
        let Ok(file) = std::fs::File::open(&path) else { continue };
        let mut bytes = Vec::new();
        if file.take(64 * 1024).read_to_end(&mut bytes).is_ok() {
            return palantarr_titles::ids::from_nfo(&String::from_utf8_lossy(&bytes));
        }
    }
    Default::default()
}
