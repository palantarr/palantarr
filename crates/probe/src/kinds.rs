//! What a file is by its first bytes, not its name: the extensions its
//! content may carry, the likeliest first.

/// How much of a file [`kinds`] reads: a transport stream's first three
/// packets.
pub const HEAD: usize = 600;

const MATROSKA: &[&str] = &["mkv", "mka", "mks", "mk3d", "webm"];
const WEBM: &[&str] = &["webm", "mkv", "mka"];
const MP4: &[&str] = &["mp4", "m4v", "mov", "3gp", "m4a", "m4b"];
const MP4_AUDIO: &[&str] = &["m4a", "m4b", "mp4"];
const ZIP: &[&str] = &["zip", "cbz"];
const RAR: &[&str] = &["rar", "cbr"];
const SEVEN_Z: &[&str] = &["7z", "cb7"];
const OGG: &[&str] = &["ogg", "oga", "ogv", "opus", "spx"];
const M2TS: &[&str] = &["m2ts", "mts"];
const MPEG_PS: &[&str] = &["mpg", "mpeg", "vob"];
const ASF: &[&str] = &["wmv", "asf", "wma"];
const REAL: &[&str] = &["rm", "rmvb"];

/// ASF's header object's GUID.
const ASF_HEADER: [u8; 16] =
    [0x30, 0x26, 0xB2, 0x75, 0x8E, 0x66, 0xCF, 0x11, 0xA6, 0xD9, 0x00, 0xAA, 0x00, 0x62, 0xCE, 0x6C];

/// The extensions a file starting `head` (its first [`HEAD`] bytes) may
/// carry, the likeliest first; none when they say nothing this knows.
pub fn kinds(head: &[u8]) -> &'static [&'static str] {
    let at = |from: usize, magic: &[u8]| head.get(from..from + magic.len()) == Some(magic);
    if at(0, &[0x1A, 0x45, 0xDF, 0xA3]) {
        // Its EBML header's DocType says which.
        return if head.windows(4).any(|w| w == b"webm") { WEBM } else { MATROSKA };
    }
    if head.len() >= 8 && crate::MP4_TOP.contains(&&head[4..8]) {
        let audio = at(4, b"ftyp") && [&b"M4A "[..], b"M4B ", b"M4P "].iter().any(|b| at(8, b));
        return if audio { MP4_AUDIO } else { MP4 };
    }
    if let Some(format) = crate::archive::format(head) {
        return match format {
            crate::archive::Format::Zip if at(30, b"mimetypeapplication/epub+zip") => &["epub"],
            crate::archive::Format::Zip => ZIP,
            crate::archive::Format::Rar4 | crate::archive::Format::Rar5 => RAR,
            crate::archive::Format::SevenZ => SEVEN_Z,
        };
    }
    match crate::ts::packet_size(head) {
        Some(crate::ts::PACKET) => return &["ts"],
        Some(_) => return M2TS,
        None => {}
    }
    if at(0, b"RIFF") && at(8, b"AVI ") {
        &["avi"]
    } else if at(0, b"RIFF") && at(8, b"WAVE") {
        &["wav"]
    } else if at(0, b"fLaC") {
        &["flac"]
    } else if at(0, b"OggS") {
        OGG
    } else if at(0, b"ID3") {
        &["mp3"]
    } else if at(0, b"%PDF-") {
        &["pdf"]
    } else if at(0, &[0, 0, 1, 0xBA]) {
        MPEG_PS
    } else if at(0, &ASF_HEADER) {
        ASF
    } else if at(0, b"FLV\x01") {
        &["flv"]
    } else if at(0, b".RMF") {
        REAL
    } else {
        &[]
    }
}
