//! Which build this is: shown in the UI and compared by long-open tabs to
//! notice a redeploy.
//!
//! The runtime environment wins (the image sets it), then what the build was
//! stamped with, else `local` for a plain `cargo run`.

fn stamp(runtime: Option<String>, built: Option<&'static str>) -> String {
    runtime
        .filter(|v| !v.is_empty())
        .or_else(|| built.filter(|v| !v.is_empty()).map(str::to_owned))
        .unwrap_or_else(|| "local".into())
}

/// A release version (`1.2.3`), a rolling tag (`latest-main`), a local build
/// timestamp, or `local`.
pub fn version() -> String {
    stamp(std::env::var("PALANTARR_VERSION").ok(), option_env!("PALANTARR_VERSION"))
}

/// The commit built, or `local`.
pub fn commit() -> String {
    stamp(std::env::var("PALANTARR_COMMIT").ok(), option_env!("PALANTARR_COMMIT"))
}

#[cfg(test)]
mod tests {
    use super::stamp;

    #[test]
    fn runtime_then_build_then_local() {
        assert_eq!(stamp(Some("1.0.0".into()), Some("0.9.0")), "1.0.0");
        assert_eq!(stamp(Some(String::new()), Some("0.9.0")), "0.9.0");
        assert_eq!(stamp(None, None), "local");
    }
}
