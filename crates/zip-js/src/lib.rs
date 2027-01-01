//! The one ZIP reader palantarr plugins' browser UIs share (`zip.js`): the
//! End of Central Directory, the central directory, local headers, inflating
//! with `DecompressionStream`, an archive in memory or read by HTTP Range.
//! Dependency-free JS, so a plugin serves it as it is: [`ZIP_JS`] as an ES
//! module, or [`classic`] inside a classic script such as a worker.

/// `zip.js` as written: an ES module.
pub const ZIP_JS: &str = include_str!("../zip.js");

/// `zip.js` as a classic script: each `export ` that starts a line dropped,
/// its declarations left as the script's globals.
#[must_use]
pub fn classic() -> String {
    ZIP_JS.lines().map(|line| line.strip_prefix("export ").unwrap_or(line)).fold(String::new(), |mut out, line| {
        out.push_str(line);
        out.push('\n');
        out
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_module_imports_nothing_and_exports_at_line_starts() {
        assert!(!ZIP_JS.lines().any(|l| l.trim_start().starts_with("import ")), "dependency-free");
        assert!(!ZIP_JS.contains("export {"), "a classic script can't drop an export list");
        for name in ["parseEocd", "parseCentralDirectory", "localDataStart", "inflateEntry", "openZip", "openRemoteZip"]
        {
            assert!(
                ZIP_JS.lines().any(|l| l.starts_with("export ") && l.contains(&format!(" {name}("))),
                "{name} is exported"
            );
        }
    }

    #[test]
    fn the_classic_script_keeps_every_declaration_and_no_export() {
        let script = classic();
        assert!(!script.lines().any(|l| l.trim_start().starts_with("export")));
        assert!(script.contains("\nfunction parseEocd(buf) {"));
        assert!(script.contains("\nasync function inflateEntry(payload, entry) {"));
        assert_eq!(script.lines().count(), ZIP_JS.lines().count());
    }
}
