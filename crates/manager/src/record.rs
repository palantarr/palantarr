//! A [`Graded`](crate::Graded) title's record, as every manager of one
//! keeps it ([`graded_record!`]), and what every title's record is
//! ([`requestable_record!`]).

/// Implements [`Keyed`](crate::Keyed) and
/// [`Requestable`](crate::Requestable) for a record kept in `collection`
/// from the fields every title's has: `id`, `about`
/// ([`Described`](crate::Described)), `asked_as`, `monitored` and
/// `updated_at`.
#[macro_export]
macro_rules! requestable_record {
    ($record:ty as $collection:literal) => {
        impl $crate::Keyed for $record {
            const COLLECTION: &'static str = $collection;
            fn key(&self) -> &str {
                &self.id
            }
            fn stamp_mut(&mut self) -> Option<&mut String> {
                Some(&mut self.updated_at)
            }
        }

        impl $crate::Requestable for $record {
            fn about(&self) -> &$crate::Described {
                &self.about
            }
            fn about_mut(&mut self) -> &mut $crate::Described {
                &mut self.about
            }
            fn asked_as(&self) -> &[String] {
                &self.asked_as
            }
            fn asked_as_mut(&mut self) -> &mut Vec<String> {
                &mut self.asked_as
            }
            fn monitored(&self) -> bool {
                self.monitored
            }
            fn monitor(&mut self, on: bool) {
                self.monitored = on;
            }
        }
    };
}

/// Implements what a [`Graded`](crate::Graded) title's record is to a
/// manager ([`Keyed`](crate::Keyed), [`Fetched`](crate::Fetched),
/// [`Title`](crate::Title), [`Requestable`](crate::Requestable),
/// [`Graded`](crate::Graded)) from the fields every one has: `id`,
/// `about` ([`Described`](crate::Described)), `asked_as`, `status`,
/// `monitored`, `quality_profile`, `quality`, `file_path`, `size_bytes`,
/// `missing` ([`Missing`](crate::Missing)), `grabs`
/// ([`Grabs`](crate::Grabs)) and `updated_at`; and `is_owned`.
/// What's its own: the collection it's kept in, its media type, the
/// fields a search matches it by (`words`), its library `item`
/// (`fn(&Record) -> Item`), which of those without ids a catalogue's title
/// is (`by_name`, where a name isn't enough: `fn(&[Record], &Item) ->
/// Option<String>`), why it `refuses` a release
/// (`fn(&Record, &Release) -> Option<String>`; none, it's this title's),
/// the files it has `beside` its own, where it has any
/// (`fn(&Record) -> Vec<String>`) and how one is `respelled`
/// (`fn(&mut Record, from: &str, to: &str)`),
/// and how another manager's titles are taken on
/// ([`Importable`](crate::Importable)): what they're called, the manager
/// (whose folder its downloads' category is), its id for one (`fn(&ExportedTitle) -> String`) and its record
/// (`fn(&ExportedTitle, Option<&Record>, String, &Config) -> Record`).
#[macro_export]
macro_rules! graded_record {
    ($record:ty {
        collection: $collection:literal,
        media_type: $media_type:expr,
        words: [$($word:literal),* $(,)?],
        item: $item:path,
        $(by_name: $by_name:path,)?
        refuses: $refuses:path,
        $(beside: $beside:path, respelled by $respell:path,)?
        imports: $what:literal as $manager:ty, by $import_id:path, from $imported:path $(,)?
    }) => {
        $crate::requestable_record!($record as $collection);

        impl $crate::Fetched for $record {
            const MEDIA_TYPE: &'static str = $media_type;
            const CATEGORY: &'static str = <$manager as $crate::Configured>::FOLDER;
            fn name(&self) -> &str {
                &self.about.title
            }
            fn grabs(&self) -> &$crate::Grabs {
                &self.grabs
            }
            fn grabs_mut(&mut self) -> &mut $crate::Grabs {
                &mut self.grabs
            }
            fn stopped(&mut self) {
                self.status = $crate::Graded::stands(self, true).into();
                self.updated_at = $crate::__private::Utc::now().to_rfc3339();
            }
            fn fetching(&mut self) {
                self.status = "downloading".into();
                self.missing = None;
                self.updated_at = $crate::__private::Utc::now().to_rfc3339();
            }
        }

        impl $crate::Title for $record {
            const WORDS: &'static [&'static str] = &[$($word),*];
            fn to_item(&self) -> $crate::__private::Item {
                $item(self)
            }
            fn external_ids(&self) -> &std::collections::BTreeMap<String, String> {
                &self.about.external_ids
            }
            fn in_library(&self) -> bool {
                self.is_owned()
            }
            $(fn by_name(kept: &[Self], item: &$crate::__private::Item) -> Option<String> {
                $by_name(kept, item)
            })?
        }

        impl $crate::Shelved for $record {
            fn files(&self) -> Vec<&str> {
                self.file_path.as_deref().into_iter().collect()
            }
            $(fn held(&self) -> Vec<String> {
                self.file_path.iter().cloned().chain($beside(self)).collect()
            })?
            fn respelled(&mut self, from: &str, to: &str) {
                if self.file_path.as_deref() == Some(from) {
                    self.file_path = Some(to.to_owned());
                }
                $($respell(self, from, to);)?
            }
            fn came_as(&self, name: &str) -> bool {
                self.grabs.came_as.as_deref() == Some(name)
            }
            fn coming(&self) -> bool {
                $crate::COMING.contains(&self.status.as_str())
            }
            fn file_gone(&mut self, path: &str) -> Vec<String> {
                self.missing = Some($crate::Missing { path: path.to_owned(), size_bytes: self.size_bytes });
                let had = self.is_owned();
                $crate::Graded::unfiled(self);
                if had {
                    self.status = $crate::MISSING.into();
                }
                vec![self.about.title.clone()]
            }
            fn missing(&self) -> Option<&$crate::Missing> {
                self.missing.as_ref()
            }
            fn file_back(&mut self) {
                let Some($crate::Missing { path, size_bytes }) = self.missing.take() else { return };
                $crate::Graded::filed(self, path, size_bytes);
                if self.status != "downloading" {
                    self.status = $crate::standing(true, false).into();
                }
            }
        }

        impl $crate::Graded for $record {
            fn profile(&self) -> Option<&str> {
                Some(self.quality_profile.as_str()).filter(|p| !p.trim().is_empty())
            }
            fn on_hand(&self) -> Option<&str> {
                self.file_path.as_ref().and(self.quality.as_deref())
            }
            fn file(&self) -> Option<&str> {
                self.file_path.as_deref()
            }
            $(fn beside(&self) -> Vec<String> {
                $beside(self)
            })?
            fn filed(&mut self, path: String, size_bytes: Option<u64>) {
                self.file_path = Some(path);
                self.size_bytes = size_bytes.or(self.size_bytes);
                self.missing = None;
                self.updated_at = $crate::__private::Utc::now().to_rfc3339();
            }
            fn unfiled(&mut self) {
                (self.file_path, self.size_bytes, self.about.art) = (None, None, None);
                if self.is_owned() {
                    self.status = $crate::standing(false, false).into();
                }
                self.updated_at = $crate::__private::Utc::now().to_rfc3339();
            }
            fn want(&mut self) {
                self.missing = None;
                if self.status == $crate::MISSING {
                    self.status = $crate::standing(false, false).into();
                }
            }
            fn status(&self) -> &str {
                &self.status
            }
            fn graded(&mut self, profile: String, status: &str) {
                if self.file_path.is_some() {
                    self.missing = None;
                }
                self.quality_profile = profile;
                self.status = status.into();
            }
            fn looks(&self, candidates: &[$crate::__private::Release]) -> Vec<$crate::releases::Look> {
                candidates.iter().map(|c| $crate::releases::Look::of(c, $refuses(self, c))).collect()
            }
        }

        impl $crate::Importable for $record {
            type Context = $crate::Config<$manager>;
            const MEDIA_TYPE: &'static str = $media_type;
            const WHAT: &'static str = $what;
            fn import_id(t: &$crate::__private::ExportedTitle, cfg: &$crate::Config<$manager>) -> String {
                $import_id(t, cfg)
            }
            fn imported(
                t: $crate::__private::ExportedTitle,
                existing: Option<&Self>,
                id: String,
                cfg: &$crate::Config<$manager>,
            ) -> Self {
                $imported(&t, existing, id, cfg)
            }
            fn profile(&self) -> &str {
                &self.quality_profile
            }
            fn on_hand(&self) -> Option<&str> {
                $crate::Graded::on_hand(self)
            }
            fn judged(self, quality_profile: String, cutoff_met: bool) -> Self {
                $crate::Graded::judged_by(self, quality_profile, cutoff_met)
            }
        }

        impl $record {
            /// Whether its file is here ([`OWNED`]($crate::OWNED)).
            pub fn is_owned(&self) -> bool {
                $crate::OWNED.contains(&self.status.as_str())
            }

            /// Another manager's title `t` as record `id`: what it says of
            /// itself and its file (of `quality`, if it has one), over
            /// what `existing` has; its standing left to be judged.
            pub fn exported(
                t: &$crate::__private::ExportedTitle,
                existing: Option<&Self>,
                id: String,
                quality: Option<String>,
            ) -> Self {
                let kept = existing.cloned().unwrap_or_default();
                let file = t.file.as_ref();
                Self {
                    id,
                    about: $crate::Described::exported(t, existing.map(|e| &e.about)),
                    status: String::new(),
                    monitored: t.monitored,
                    quality: quality.or(kept.quality.clone()),
                    file_path: file.map(|f| f.path.clone()).or(kept.file_path.clone()),
                    size_bytes: file.and_then(|f| f.size_bytes).or(kept.size_bytes),
                    ..kept
                }
            }
        }
    };
}
