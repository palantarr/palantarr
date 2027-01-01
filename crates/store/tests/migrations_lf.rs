//! Migrations are embedded byte for byte and checksummed (sqlx): a file
//! whose line endings change, as a Windows checkout can change them, no
//! longer matches what a database recorded, and the server won't start.
//! So every migration is LF, here and in `.gitattributes`.

#[test]
fn every_migration_is_lf() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("migrations");
    let mut checked = 0;
    for entry in std::fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|e| e == "sql") {
            let bytes = std::fs::read(&path).unwrap();
            assert!(!bytes.contains(&b'\r'), "{} has CR line endings: it must be LF", path.display());
            checked += 1;
        }
    }
    assert!(checked > 0, "no migrations found in {}", dir.display());
}
