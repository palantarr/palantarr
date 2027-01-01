//! Certifications as media servers and managers send them, and the youngest
//! age each suits (`certifications.json`).

use serde_json::Value;

#[test]
fn each_certification_reads_as_its_age() {
    let cases: Vec<Value> = serde_json::from_str(include_str!("certifications.json")).unwrap();
    for c in cases {
        let code = c["code"].as_str().unwrap();
        let want = c["expect"].as_u64().map(|a| a as u32);
        assert_eq!(palantarr_ratings::min_age(code), want, "{code:?} ({})", c["board"]);
    }
}
