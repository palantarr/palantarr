//! The file a title is: its plugin names it, and it's found in one of the
//! libraries on a volume here, or read through the server.

use std::{
    path::{Component, Path, PathBuf},
    time::Duration,
};

use palantarr_sdk::{
    BrokerRequest, CheckOutcome, FromPlugin, Item, ItemFile, ItemRef, MediaAsset,
    answering::{self, within},
    runtime::{self, Acting, FileReader, Host, PluginError},
    service,
};
use serde_json::json;

/// How long a library may take to answer, as one on another machine may
/// never.
const ANSWERED_IN: Duration = Duration::from_secs(10);

/// The server, which a plugin run by itself doesn't have.
pub fn host() -> Result<Host, PluginError> {
    runtime::host().ok_or_else(|| PluginError::Upstream("no server to ask".into()))
}

/// What `item`'s plugin says of it now.
pub async fn title(host: &Host, item: &FromPlugin<ItemRef>) -> Result<Item, PluginError> {
    let asked = BrokerRequest::new(service::LOOKUP)
        .plugin(&item.plugin)
        .media_type(&item.item.media_type)
        .payload(json!(item.item));
    let answered = host.call_capability(&asked).await?;
    if let Some(why) = answered.failures.first() {
        return Err(PluginError::upstream(why));
    }
    let found = answered.answers.into_iter().find_map(|a| serde_json::from_value::<Option<Item>>(a.payload).ok()?);
    found.ok_or_else(|| PluginError::BadRequest(format!("{} doesn't have this title any more", item.plugin)))
}

/// The files of `item`'s that hold one of `parts`, or all of them for none.
pub fn files_of<'a>(item: &'a Item, parts: &'a [String]) -> impl Iterator<Item = &'a ItemFile> {
    item.files.iter().filter(move |f| parts.is_empty() || f.parts.iter().any(|p| parts.contains(p)))
}

/// `file` under `media_root`. Its name is its path in its library, which is
/// a folder of the media root or the root itself; of several there, the one
/// of its size. A library that doesn't answer holds up no other.
pub async fn find(media_root: &Path, file: &ItemFile) -> Result<PathBuf, PluginError> {
    let name = Path::new(&file.name);
    if !name.components().all(|c| matches!(c, Component::Normal(_))) {
        return Err(refused(format!("{} isn't a path in a library", file.name)));
    }
    let at = media_root.to_owned();
    let listed = within(media_root, ANSWERED_IN, move || libraries(&at)).await.map_err(PluginError::upstream)?;
    let (root, folders) = listed.map_err(|e| PluginError::Upstream(format!("{}: {e}", media_root.display())))?;
    let looks: Vec<_> = std::iter::once(root.clone())
        .chain(folders)
        .map(|library| {
            let (root, name) = (root.clone(), name.to_owned());
            tokio::spawn(async move {
                let at = library.clone();
                within(&library, ANSWERED_IN, move || in_library(&root, &at, &name)).await
            })
        })
        .collect();
    let (mut found, mut silent) = (vec![], None);
    for look in looks {
        match look.await.map_err(PluginError::upstream)? {
            Ok(there) => found.extend(there),
            Err(s) => silent = Some(s),
        }
    }
    let its_size = found.iter().position(|(_, size)| Some(*size) == file.size_bytes);
    if found.is_empty() {
        let missing = || refused(format!("{} isn't in {}", file.name, media_root.display()));
        return Err(silent.map_or_else(missing, PluginError::upstream));
    }
    Ok(found.swap_remove(its_size.unwrap_or(0)).0)
}

/// `media_root`, which may be a library itself, and the folders in it.
fn libraries(media_root: &Path) -> std::io::Result<(PathBuf, Vec<PathBuf>)> {
    let root = media_root.canonicalize()?;
    let folders = std::fs::read_dir(&root)?.flatten().map(|e| e.path()).collect();
    Ok((root, folders))
}

/// The file `name` in `library`, and its size; not one outside `root`.
fn in_library(root: &Path, library: &Path, name: &Path) -> Option<(PathBuf, u64)> {
    let file = library.join(name).canonicalize().ok()?;
    // told: one that can't be read here is had through the server.
    let is = std::fs::metadata(&file).ok()?;
    (file.starts_with(root) && is.is_file()).then_some((file, is.len()))
}

/// `item`'s file `name` through the server, as `acting` may read it: the one
/// of that name among those of its assets that are `wanted`.
pub async fn served(
    host: Host,
    acting: &Acting,
    item: &FromPlugin<ItemRef>,
    name: &str,
    wanted: impl Fn(&MediaAsset) -> bool,
) -> Result<FileReader, PluginError> {
    let files = acting.run(host.item_files(None, item)).await?;
    let leaf = |name: &str| Path::new(name).file_name().map(ToOwned::to_owned);
    let found = files.into_iter().filter(|a| wanted(a)).find(|a| leaf(&a.filename) == leaf(name));
    let found = found.ok_or_else(|| PluginError::BadRequest("its plugin doesn't give out that file".into()))?;
    FileReader::open(host, acting.clone(), item.clone(), found).await
}

/// Whether `media_root` can be read, for the Doctor.
pub async fn check(media_root: PathBuf) -> CheckOutcome {
    let at = media_root.clone();
    let shown = palantarr_sdk::host_path(&at);
    let look = move || {
        CheckOutcome::of(std::fs::read_dir(&at).map_err(|e| format!("{shown} can't be read: {e}")), |_| {
            format!("{shown} is readable")
        })
    };
    answering::checked(&media_root, look).await
}

fn refused(why: impl Into<String>) -> PluginError {
    PluginError::BadRequest(why.into())
}

#[cfg(test)]
mod tests {
    use palantarr_sdk::{
        AssetRole, BrokerAnswer, BrokerResponse, Failure, Why,
        testing::{FakeServer, TempDir},
    };

    use super::*;
    use crate::testing::{put, title_of};

    #[tokio::test]
    async fn a_file_is_found_in_its_library() {
        let tmp = TempDir::new("session-library");
        put(tmp.path(), "one/Alpha/Alpha.iso", b"alpha");
        put(tmp.path(), "other/Alpha/Alpha.iso", b"another");
        let find =
            async |name: &str, size| find(tmp.path(), &ItemFile::new(name, size)).await.map_err(|e| e.to_string());
        let real = |p: &str| tmp.path().canonicalize().unwrap().join(p).canonicalize().unwrap();
        assert_eq!(find("Alpha/Alpha.iso", Some(5)).await, Ok(real("one/Alpha/Alpha.iso")));
        assert_eq!(find("Alpha/Alpha.iso", Some(7)).await, Ok(real("other/Alpha/Alpha.iso")));
        assert!(find("Gamma.iso", None).await.unwrap_err().contains("isn't in"));
        for out in ["../one/Alpha/Alpha.iso", "/etc/passwd", ""] {
            assert!(find(out, None).await.is_err(), "{out}");
        }
    }

    /// A share whose machine went away: what looks in it stays there.
    #[tokio::test]
    async fn a_library_that_hangs_holds_up_no_other() {
        let tmp = TempDir::new("session-hung");
        put(tmp.path(), "films/Alpha.iso", b"alpha");
        put(tmp.path(), "share/Beta.iso", b"beta");
        let share = tmp.path().canonicalize().unwrap().join("share");
        let _hung = palantarr_sdk::testing::Hung::at(&share).await;
        let find = async |name: &str| find(tmp.path(), &ItemFile::new(name, None)).await;
        assert!(find("Alpha.iso").await.unwrap().ends_with("films/Alpha.iso"));
        assert!(find("Beta.iso").await.unwrap_err().to_string().contains("isn't answering"));
    }

    #[tokio::test]
    async fn a_title_is_what_its_plugin_says_of_it_now() {
        let server = FakeServer::start().await;
        let asked = title_of(&server, &["Alpha.iso"]);
        let title = async || title(&server.host(), &asked).await.map(|i| i.title).map_err(|e| e.to_string());
        assert_eq!(title().await, Ok("Alpha".into()));
        let answers = |payload: serde_json::Value| {
            server.answer_broker(move |asked| {
                assert_eq!((asked.capability.as_str(), &asked.payload["item_id"]), (service::LOOKUP, &json!("t1")));
                let answer = BrokerAnswer { plugin: "shelf".into(), payload: payload.clone() };
                Ok(BrokerResponse { answers: vec![answer], ..Default::default() })
            });
        };
        for gone in [json!(null), json!("nonsense")] {
            answers(gone);
            assert!(title().await.unwrap_err().contains("shelf doesn't have this title any more"));
        }
        server.answer_broker(|_| {
            let failure =
                Failure { plugin: "shelf".into(), error: "it timed out".into(), stale: false, why: Why::default() };
            Ok(BrokerResponse { failures: vec![failure], ..Default::default() })
        });
        assert!(title().await.unwrap_err().contains("it timed out"));
        server.answer_broker(|_| Err("the server is starting".into()));
        assert!(title().await.unwrap_err().contains("the server is starting"));
    }

    #[tokio::test]
    async fn a_file_on_no_volume_is_read_through_the_server() {
        let server = FakeServer::start().await;
        let asked = title_of(&server, &["Alpha.iso"]);
        let asset = |id: &str, name: &str, kind: &str| MediaAsset::new(id, AssetRole::Primary, name, kind);
        let files = vec![asset("1", "Alpha.iso", "text/plain"), asset("2", "Alpha.iso", "application/x-tape")];
        server.hold_files(asked.clone(), files, &[b"notes", b"a tape"]);
        let served = async |name: &str| {
            let wanted = |a: &MediaAsset| a.content_type == "application/x-tape";
            served(server.host(), &server.acting_for("ada"), &asked, name, wanted).await
        };
        let file = served("Alpha/Alpha.iso").await.unwrap();
        assert_eq!((file.size(), file.read(2, 4).await.unwrap()), (6, b"tape".to_vec()));
        let why = async |name: &str| served(name).await.err().unwrap().to_string();
        assert!(why("Beta.iso").await.contains("doesn't give out that file"));
        server.refuse_kept(Some(service::ASSETS));
        assert!(why("Alpha.iso").await.contains("not approved"));
    }

    #[tokio::test]
    async fn a_media_folder_that_cant_be_read_fails_its_check() {
        let tmp = TempDir::new("session-check");
        assert!(check(tmp.path().to_owned()).await.ok);
        let gone = check(tmp.path().join("gone")).await;
        assert!(!gone.ok && gone.message.contains("can't be read"), "{}", gone.message);
        let named = find(&tmp.path().join("gone"), &ItemFile::new("Alpha.iso", None)).await;
        assert!(matches!(named, Err(PluginError::Upstream(_))), "the folder's fault, not the file's: {named:?}");
        assert!(host().is_err(), "no server when run by itself");
    }
}
