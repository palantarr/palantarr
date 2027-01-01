//! Files that run when opened are never placed: a server followed isn't
//! trusted to put a program where one is looked for. By what a file is
//! called, and by how it begins, whatever it's called.

/// Extensions a system runs, or that say what to run.
const EXTENSIONS: &[&str] = &[
    "apk",
    "app",
    "appimage",
    "appref-ms",
    "application",
    "bash",
    "bat",
    "chm",
    "cmd",
    "com",
    "command",
    "cpl",
    "csh",
    "deb",
    "desktop",
    "dll",
    "dmg",
    "dylib",
    "exe",
    "fish",
    "gadget",
    "hta",
    "inf",
    "jar",
    "js",
    "jse",
    "ksh",
    "lnk",
    "msc",
    "msi",
    "msix",
    "msp",
    "pif",
    "pkg",
    "ps1",
    "psm1",
    "py",
    "pyw",
    "rb",
    "reg",
    "rpm",
    "run",
    "scf",
    "scr",
    "service",
    "sh",
    "so",
    "sys",
    "url",
    "vb",
    "vbe",
    "vbs",
    "webloc",
    "wsf",
    "wsh",
    "xpi",
    "zsh",
];

/// How a program begins: Windows', Linux's, macOS' (32 and 64 bits, either
/// way round, and one for several), and a script.
const BEGINNINGS: &[&[u8]] = &[
    b"MZ",
    b"\x7fELF",
    b"\xfe\xed\xfa\xce",
    b"\xfe\xed\xfa\xcf",
    b"\xce\xfa\xed\xfe",
    b"\xcf\xfa\xed\xfe",
    b"\xca\xfe\xba\xbe",
    b"#!",
];

/// Whether `name` is a program's.
pub fn named(name: &str) -> bool {
    let name = name.trim_end_matches(['.', ' ']);
    name.rsplit_once('.').is_some_and(|(_, e)| EXTENSIONS.iter().any(|x| x.eq_ignore_ascii_case(e)))
}

/// Whether a file beginning with `head` is a program.
pub fn begins(head: &[u8]) -> bool {
    BEGINNINGS.iter().any(|b| head.starts_with(b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_is_known_by_its_name_or_its_beginning() {
        for name in ["setup.exe", "A Film.MKV.Scr", "run.sh", "x.lnk", "tool.exe. ", ".bat"] {
            assert!(named(name), "{name}");
        }
        for name in ["film.mkv", "book.epub", "exe", "disc.iso", "exe.cbz", "a"] {
            assert!(!named(name), "{name}");
        }
        for head in [&b"MZ\x90\0"[..], b"\x7fELF\x02", b"\xcf\xfa\xed\xfe\x07", b"#!/bin/sh\n"] {
            assert!(begins(head), "{head:?}");
        }
        for head in [&b"PK\x03\x04"[..], b"\x1aE\xdf\xa3", b"%PDF-1.7", b"M", b""] {
            assert!(!begins(head), "{head:?}");
        }
    }
}
