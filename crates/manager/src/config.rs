//! A manager's settings, as resolved when they're read: what every one
//! has ([`Folders`], its rename template), and what only it has.

use std::path::{Path, PathBuf};

use palantarr_file_ops::{TemplateContext, check_template};
use palantarr_sdk::{CalendarEntry, Item, Resolved, Setting, SettingKind, runtime, variant};

use crate::{Folders, Placing, Shelves, remote};

/// What the rename template setting is called.
const RENAME: &str = "Rename template";

/// What a manager's settings are called and default to: its folder under
/// `/media`, its rename template, and the settings only it has.
pub trait Configured {
    /// Its folder's name under `/media`'s (e.g. "movies").
    const FOLDER: &'static str;
    /// What one of its files is (e.g. "movie"), as its settings say.
    const FILE: &'static str;
    /// Where it places a file it imports, unless its settings say.
    const RENAME_TEMPLATE: &'static str;
    /// The placeholders its rename template takes: what it fills in for
    /// each file it places ([`Config::placing`]).
    const PLACEHOLDERS: &'static [&'static str];
    /// The settings only it has.
    type Own: Own;
}

/// The settings only one manager has.
pub trait Own: Clone + std::fmt::Debug + Send + Sync {
    /// As `settings` have them.
    fn read(settings: &Resolved) -> Self;
    /// Its settings, with every manager's (its folders, seed goal and
    /// variant, and its rename `template`), in the order it declares them.
    fn settings(every: Vec<Setting>, template: Setting) -> Vec<Setting> {
        [every, vec![template]].concat()
    }
}

impl Own for () {
    fn read(_: &Resolved) {}
}

/// A manager's settings: its [`Folders`], where its imports go, its
/// variant, and its own.
pub struct Config<M: Configured> {
    pub library_root: String,
    pub downloads_root: String,
    pub recycle_dir: String,
    /// Where its download clients' folders are, as it sees them.
    pub remote_paths: remote::RemotePaths,
    pub rename_template: String,
    /// The variant every title it holds is ([`variant`]); none, they're
    /// untagged and a request's variant is the manager's own to read.
    pub variant: Option<String>,
    /// What only it has.
    pub own: M::Own,
}

impl<M: Configured> Config<M> {
    /// As `settings` have them.
    pub fn read(settings: &Resolved) -> Self {
        let Folders { library_root, downloads_root, recycle_dir, remote_paths } = Folders::read(settings, M::FOLDER);
        let rename_template = settings.text("renameTemplate").unwrap_or(M::RENAME_TEMPLATE).to_owned();
        Self {
            library_root,
            downloads_root,
            recycle_dir,
            remote_paths,
            rename_template,
            variant: variant::read(settings),
            own: M::Own::read(settings),
        }
    }

    /// As they are now.
    pub fn now() -> Self {
        Self::read(&runtime::settings())
    }

    /// The settings it declares: its folders, its seed goal, its variant,
    /// its rename template and its own.
    pub fn settings() -> Vec<Setting> {
        let template = Setting::new("renameTemplate", RENAME, SettingKind::Text)
            .default_value(M::RENAME_TEMPLATE)
            .describe(format!(
                "Relative path template for imported files, of {}; :02 after a number's name pads it to two digits",
                M::PLACEHOLDERS.iter().map(|name| format!("{{{name}}}")).collect::<Vec<_>>().join(", ")
            ));
        M::Own::settings(
            [
                Folders::settings(M::FOLDER, M::FILE).to_vec(),
                crate::seed::settings().to_vec(),
                vec![variant::setting("manager", "titles", "title")],
            ]
            .concat(),
            template,
        )
    }

    /// Its folders, which name no title.
    pub fn roots(&self) -> Vec<PathBuf> {
        crate::path::roots(&self.library_root, &self.downloads_root)
    }

    /// Where its titles' files are kept, and go when removed or replaced.
    pub fn shelves(&self) -> Shelves<'_> {
        Shelves { library_root: &self.library_root, recycle_dir: &self.recycle_dir }
    }

    /// `from` to be placed in its library where its template says, as `ctx`
    /// fills it in.
    /// Its placeholders are those declared.
    pub fn placing<'a>(&'a self, ctx: &'a TemplateContext, from: &'a Path) -> Placing<'a> {
        debug_assert!(
            ctx.names().eq(M::PLACEHOLDERS.iter().copied().collect::<std::collections::BTreeSet<_>>()),
            "PLACEHOLDERS isn't what's filled in: {ctx:?}"
        );
        Placing { shelves: self.shelves(), template: &self.rename_template, ctx, from }
    }

    /// Its [`PluginCheck::settings`](palantarr_sdk::PluginCheck::settings):
    /// failed while its rename template can name no file, an unknown
    /// placeholder in it say. Nothing is imported until it's put right.
    pub fn known(&self) -> palantarr_sdk::CheckOutcome {
        let wrong = check_template(&self.rename_template, M::PLACEHOLDERS).err();
        palantarr_sdk::CheckOutcome::known(&wrong.map(|e| format!("{RENAME}: {e}")).into_iter().collect::<Vec<_>>())
    }

    /// `item` as its variant has it ([`variant::tagged`]), with `asset_types`
    /// its record's, else inferred from its files' names: no file is opened.
    pub fn tagged(&self, mut item: Item) -> Item {
        crate::assets::populate_asset_types(&mut item);
        variant::tagged(self.variant.as_deref(), item)
    }

    /// `entry` as its variant has it ([`variant::dated`]).
    pub fn dated(&self, entry: CalendarEntry) -> CalendarEntry {
        variant::dated(self.variant.as_deref(), entry)
    }

    /// Its `storage` check ([`crate::check_storage`]): failed when a folder
    /// of its doesn't answer.
    pub async fn check(&self) -> palantarr_sdk::CheckOutcome {
        let (library, downloads, remote) =
            (self.library_root.clone(), self.downloads_root.clone(), self.remote_paths.clone());
        let looked = move || crate::check_storage(&library, &downloads, &remote);
        palantarr_sdk::answering::checked(Path::new(&self.library_root), looked).await
    }
}

impl<M: Configured> Default for Config<M> {
    /// As nothing set says.
    fn default() -> Self {
        Self::read(&Resolved::default())
    }
}

impl<M: Configured> Clone for Config<M> {
    fn clone(&self) -> Self {
        Self {
            library_root: self.library_root.clone(),
            downloads_root: self.downloads_root.clone(),
            recycle_dir: self.recycle_dir.clone(),
            remote_paths: self.remote_paths.clone(),
            rename_template: self.rename_template.clone(),
            variant: self.variant.clone(),
            own: self.own.clone(),
        }
    }
}

impl<M: Configured> std::fmt::Debug for Config<M> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Config")
            .field("library_root", &self.library_root)
            .field("downloads_root", &self.downloads_root)
            .field("recycle_dir", &self.recycle_dir)
            .field("remote_paths", &self.remote_paths)
            .field("rename_template", &self.rename_template)
            .field("variant", &self.variant)
            .field("own", &self.own)
            .finish()
    }
}
