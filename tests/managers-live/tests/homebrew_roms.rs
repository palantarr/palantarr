//! Real Game Boy ROMs, zipped as their author released them, matched by
//! Games to No-Intro's entries by the CRC each zip keeps for the ROM inside.
//! Two releases of one game share a file name: only their bytes tell them
//! apart. No key is needed.

use palantarr_e2e_integration::{
    TestStack,
    fixtures::{SHOCK_LOBSTER_1, SHOCK_LOBSTER_1_3, fetch},
    says,
};
use serde_json::json;

/// No-Intro's Game Boy entries for them (its DAT of 2026-11-14), as Logiqx XML.
const NO_INTRO: &str = r#"<?xml version="1.0"?>
<datafile>
  <header><name>Nintendo - Game Boy</name></header>
  <game name="Shock Lobster (World)">
    <rom name="Shock Lobster (World) (Aftermarket) (Unl).gb" size="32768" crc="7A0622E6" md5="3B1D442A7B54CC4FAF27F6F67D96C892" sha1="10C1816724CD6E332D2A5AEED4E546E7BD764EBF"/>
  </game>
  <game name="Shock Lobster (World) (v1.3)">
    <rom name="Shock Lobster (World) (v1.3) (Aftermarket) (Unl).gb" size="32768" crc="8F244E86" md5="214F8AC98A8C9D78359D71C47CF46DF5" sha1="7B8C8A9EC4758C6880598B9D508BC5805293DD87"/>
  </game>
</datafile>
"#;

#[tokio::test]
async fn real_roms_in_their_zips_are_the_dat_s_games() {
    let root = std::env::temp_dir().join(format!("palantarr-roms-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let (library, dats) = (root.join("library"), root.join("dats"));
    for (folder, fixture) in [("1", &SHOCK_LOBSTER_1), ("2", &SHOCK_LOBSTER_1_3)] {
        let dir = library.join("gb").join(folder);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::copy(fetch(fixture).await, dir.join("Shock.Lobster.zip")).unwrap();
    }
    std::fs::create_dir_all(&dats).unwrap();
    std::fs::write(dats.join("Nintendo - Game Boy.dat"), NO_INTRO).unwrap();

    let mut stack = TestStack::start().await;
    let path = |p: &std::path::Path| p.to_string_lossy().into_owned();
    let games = stack
        .mount(
            "palantarr-games",
            json!({
                "platforms": [{ "id": "gb", "name": "Game Boy", "folder": "gb", "extensions": ".gb,.zip" }],
                "libraryRoot": path(&library),
                "downloadsRoot": path(&root.join("downloads")),
                "recycleDir": path(&root.join("recycle")),
                "datDir": path(&dats),
            }),
        )
        .await;
    let scan = stack.run_job(&games, "scan").await;
    assert_eq!(scan["ok"], true, "{scan}");
    assert!(says(&scan["message"], "Scanned 2 file(s), 2 DAT match(es)"), "{scan}");

    let kept = stack.call(&games, "library", json!({})).await.unwrap();
    let mut held: Vec<(String, String)> = kept
        .as_array()
        .unwrap()
        .iter()
        .map(|i| {
            (i["title"].as_str().unwrap().to_owned(), i["fields"]["file_path"].as_str().unwrap_or_default().to_owned())
        })
        .collect();
    held.sort();
    let _ = std::fs::remove_dir_all(&root);
    // Each zip is the release its bytes are, whatever its name.
    assert_eq!(
        held,
        [
            ("Shock Lobster (World)".to_owned(), "gb/1/Shock.Lobster.zip".to_owned()),
            ("Shock Lobster (World) (v1.3)".to_owned(), "gb/2/Shock.Lobster.zip".to_owned()),
        ],
        "{kept:#}"
    );
}
