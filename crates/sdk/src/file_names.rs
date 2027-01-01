//! Names safe for a file or folder on every system: the device names
//! Windows reserves, and a folder named for an id that is never one of
//! them, never ends in a dot or a space, and never shares its folder with
//! another id, where case is ignored too.

/// The most bytes a file or folder's name may take (ext4, NTFS, APFS).
pub const NAME_MAX: usize = 255;

/// Windows' device names, illegal bare and before any extension
/// (superscript digits and the console's own included).
const WINDOWS_RESERVED: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM0", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8", "COM9", "COM¹",
    "COM²", "COM³", "LPT0", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9", "LPT¹", "LPT²",
    "LPT³", "CONIN$", "CONOUT$",
];

/// Whether `name` is a device name Windows reserves (`CON`, `nul.txt`,
/// `Com1.tar.gz`, ...): its part before the first dot, in any case.
pub fn windows_reserved(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name);
    WINDOWS_RESERVED.iter().any(|r| r.eq_ignore_ascii_case(stem))
}

/// The hash's hex digits ending a name cut short.
const HASH_HEX: usize = 32;

/// A folder's name for `id`, none for an empty one: percent-encoded all
/// but lowercase letters, digits and `-_.~`, in lowercase hex, so it is
/// `id` again decoded, and two ids never share one where case is ignored.
/// A last dot is encoded (never `.`, `..` or a trailing dot), and so is
/// the first letter of a reserved device name ([`windows_reserved`]).
///
/// One longer than [`NAME_MAX`] is cut short, never inside an escape,
/// and ends `%%` and a hash of the whole id: still never another's (an
/// encoding never holds `%%`), but no longer the id decoded, so whatever
/// is kept in it records its id itself.
pub fn folder_name(id: &str) -> Option<String> {
    if id.is_empty() {
        return None;
    }
    let bytes = id.as_bytes();
    let mut out = String::with_capacity(id.len());
    for (i, &b) in bytes.iter().enumerate() {
        let kept = matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'~') || (b == b'.' && i + 1 < bytes.len());
        if kept {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02x}"));
        }
    }
    if windows_reserved(&out) {
        out.replace_range(..1, &format!("%{:02x}", bytes[0]));
    }
    if out.len() > NAME_MAX {
        out = cut_short(&out, id);
    }
    Some(out)
}

/// `encoded` cut to fit [`NAME_MAX`] with `%%` and a hash of `id` after it.
fn cut_short(encoded: &str, id: &str) -> String {
    use sha2::{Digest as _, Sha256};
    let mut keep = NAME_MAX - 2 - HASH_HEX;
    // Never inside an escape: `%` and its two digits stay together.
    if let Some(at) = encoded[keep - 2..keep].find('%') {
        keep = keep - 2 + at;
    }
    let hash: String = Sha256::digest(id.as_bytes()).iter().take(HASH_HEX / 2).map(|b| format!("{b:02x}")).collect();
    format!("{}%%{hash}", &encoded[..keep])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_device_name_is_reserved_in_any_case_and_before_any_extension() {
        for name in ["CON", "con", "Nul.txt", "COM1", "lpt9.part1.zip", "COM¹", "lpt².x", "CONIN$", "conout$"] {
            assert!(windows_reserved(name), "{name}");
        }
        for name in ["CONSOLE", "COM10", "com", "LPT", "a.con", "nul_", "file.txt"] {
            assert!(!windows_reserved(name), "{name}");
        }
    }

    #[test]
    fn a_folder_name_is_its_id_encoded_lowercase() {
        assert_eq!(folder_name("film").as_deref(), Some("film"));
        assert_eq!(folder_name("Film").as_deref(), Some("%46ilm"));
        assert_eq!(folder_name("a/b:c.d").as_deref(), Some("a%2fb%3ac.d"));
        assert_eq!(folder_name("con").as_deref(), Some("%63on"));
        assert_eq!(folder_name("nul.txt").as_deref(), Some("%6eul.txt"));
        assert_eq!(folder_name("a.").as_deref(), Some("a%2e"));
        assert_eq!(folder_name(""), None);
    }

    #[test]
    fn a_long_id_still_names_a_folder_a_system_accepts() {
        for id in ["a".repeat(300), "É".repeat(100), "%".repeat(90), format!("con.{}", "x".repeat(400))] {
            let name = folder_name(&id).unwrap();
            assert!(name.len() <= NAME_MAX, "{} bytes", name.len());
            assert!(!windows_reserved(&name) && !name.ends_with(['.', ' ']), "{name}");
            assert_eq!(folder_name(&id), Some(name), "the same id names the same folder");
        }
        let exactly = "a".repeat(NAME_MAX);
        assert_eq!(folder_name(&exactly), Some(exactly), "one that fits is its id encoded");
    }

    #[test]
    fn two_long_ids_sharing_a_prefix_get_different_folders() {
        let prefix = "Z".repeat(300);
        let (a, b) = (folder_name(&format!("{prefix}1")).unwrap(), folder_name(&format!("{prefix}2")).unwrap());
        assert_ne!(a.to_lowercase(), b.to_lowercase());
        // Nor one that fits, whatever it is: a short name is never a long one's.
        assert!(!folder_name("short").unwrap().contains("%%") && a.contains("%%"), "{a}");
    }
}
