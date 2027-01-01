//! A public-domain comic as a real file, scanned into Comics, which names
//! it keyless from what the file holds: its own name says little
//! (`ExcitingComics010.cbr`, the Internet Archive's), the folder its pages
//! are in says which series and issue.

use palantarr_e2e_integration::{
    TestStack,
    fixtures::{EXCITING_COMICS_10, fetch},
    says,
};
use serde_json::json;

#[tokio::test]
async fn a_public_domain_comic_is_named_by_what_its_file_holds() {
    let root = std::env::temp_dir().join(format!("palantarr-comics-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let library = root.join("library");
    std::fs::create_dir_all(&library).unwrap();
    std::fs::copy(fetch(&EXCITING_COMICS_10).await, library.join("ExcitingComics010.cbr")).unwrap();

    let mut stack = TestStack::start().await;
    let path = |p: &std::path::Path| p.to_string_lossy().into_owned();
    let settings = json!({
        "libraryRoot": path(&library),
        "downloadsRoot": path(&root.join("downloads")),
        "recycleDir": path(&root.join("recycle")),
    });
    let comics = stack.mount("palantarr-comics", settings).await;
    let scan = stack.run_job(&comics, "scan").await;
    let kept = stack.call(&comics, "library", json!({})).await.unwrap();
    let _ = std::fs::remove_dir_all(&root);
    assert_eq!(scan["ok"], true, "{scan}");
    assert!(says(&scan["message"], "Scanned 1 comic file(s), 1 identified as new"), "{scan}");

    let [issue] = kept.as_array().unwrap().as_slice() else { panic!("one comic: {kept:#}") };
    assert_eq!(issue["title"], "Exciting Comics #10", "{issue:#}");
    assert_eq!(issue["fields"]["collection"], json!(["Exciting Comics"]), "{issue:#}");
    assert_eq!(issue["fields"]["number"], "10", "{issue:#}");
    assert_eq!(issue["fields"]["pages"], 64, "{issue:#}");
    assert_eq!(issue["fields"]["file_path"], "ExcitingComics010.cbr", "{issue:#}");
}
