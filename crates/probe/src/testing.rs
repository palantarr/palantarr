//! Files built byte by byte, for tests: this crate's and its users' (zips,
//! stored RAR5s, an MP4 with its own title, a Matroska file's headers, a disc's image).

mod disc;

pub use disc::{clear_units, dvd_blocks, encrypted_units, udf};

/// One of the real files kept for tests (`tests/files`), wherever this crate is.
pub fn real(name: &str) -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/files").join(name)
}

/// `len` bytes that hardly pack, the same each time.
pub fn noise(len: usize) -> Vec<u8> {
    let mut x = 0x2545_F491_u32;
    let words = std::iter::repeat_with(|| {
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        x.to_le_bytes()
    });
    words.flatten().take(len).collect()
}

/// An archive's entry: its name, its bytes, and whether they're deflated (a zip's).
pub struct In<'a>(pub &'a str, pub &'a [u8], pub bool);

/// IEEE CRC-32.
pub fn crc32(bytes: &[u8]) -> u32 {
    crc32fast::hash(bytes)
}

/// A RAR5 variable-length integer.
fn vint(mut v: u64) -> Vec<u8> {
    let mut out = Vec::new();
    loop {
        let low = (v & 0x7F) as u8;
        v >>= 7;
        if v == 0 {
            out.push(low);
            return out;
        }
        out.push(low | 0x80);
    }
}

/// A RAR5 header of `kind` with its own `fields`, and `data` after it.
fn rar5_block(kind: u64, fields: &[u8], data: &[u8]) -> Vec<u8> {
    let flags = if data.is_empty() { 0 } else { 0x02 };
    let mut header = [vint(kind), vint(flags)].concat();
    if !data.is_empty() {
        header.extend(vint(data.len() as u64));
    }
    header.extend_from_slice(fields);
    let size = vint(header.len() as u64);
    let crc = crc32(&[&size[..], &header].concat());
    [&crc.to_le_bytes()[..], &size, &header, data].concat()
}

/// A RAR5 of `entries`, stored (the third field is ignored).
pub fn rar5(entries: &[In]) -> Vec<u8> {
    let mut out = b"Rar!\x1a\x07\x01\x00".to_vec();
    out.extend(rar5_block(1, &vint(0), &[]));
    for In(name, bytes, _) in entries {
        let fields = [
            vint(0x04), // its CRC follows
            vint(bytes.len() as u64),
            vint(0x20),
            crc32(bytes).to_le_bytes().to_vec(),
            vint(0), // stored
            vint(1),
            vint(name.len() as u64),
            name.as_bytes().to_vec(),
        ]
        .concat();
        out.extend(rar5_block(2, &fields, bytes));
    }
    out.extend(rar5_block(5, &vint(0), &[]));
    out
}

/// A zip of `entries`, in their order.
pub fn zip(entries: &[In]) -> Vec<u8> {
    let (mut out, mut central) = (Vec::new(), Vec::new());
    for In(name, bytes, deflated) in entries {
        let body = if *deflated { miniz_oxide::deflate::compress_to_vec(bytes, 6) } else { bytes.to_vec() };
        let method: u16 = if *deflated { 8 } else { 0 };
        let offset = out.len() as u32;
        let common = [
            &20u16.to_le_bytes()[..],
            &0u16.to_le_bytes(),
            &method.to_le_bytes(),
            &[0u8; 4],
            &crc32(bytes).to_le_bytes(),
            &(body.len() as u32).to_le_bytes(),
            &(bytes.len() as u32).to_le_bytes(),
            &(name.len() as u16).to_le_bytes(),
            &0u16.to_le_bytes(),
        ]
        .concat();
        out.extend([&b"PK\x03\x04"[..], &common, name.as_bytes(), &body].concat());
        central.extend(
            [&b"PK\x01\x02"[..], &20u16.to_le_bytes(), &common, &[0u8; 10], &offset.to_le_bytes(), name.as_bytes()]
                .concat(),
        );
    }
    let at = out.len() as u32;
    let count = (entries.len() as u16).to_le_bytes();
    let end = [
        &b"PK\x05\x06"[..],
        &[0u8; 4],
        &count,
        &count,
        &(central.len() as u32).to_le_bytes(),
        &at.to_le_bytes(),
        &0u16.to_le_bytes(),
    ]
    .concat();
    [out, central, end].concat()
}

/// An MP4 box.
pub fn mp4_box(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
    [((body.len() + 8) as u32).to_be_bytes().as_slice(), kind, body].concat()
}

/// An MP4 whose own title is `title`.
pub fn mp4_titled(title: &str) -> Vec<u8> {
    let bx = mp4_box;
    let data = [&[0u8, 0, 0, 1, 0, 0, 0, 0][..], title.as_bytes()].concat();
    let ilst = bx(b"ilst", &bx(b"\xa9nam", &bx(b"data", &data)));
    let meta = bx(b"meta", &[&[0u8; 4][..], &bx(b"hdlr", &[0u8; 24]), &ilst].concat());
    let moov = bx(b"moov", &[bx(b"mvhd", &[0u8; 100]), bx(b"udta", &meta)].concat());
    [bx(b"ftyp", b"isom\0\0\0\0"), moov].concat()
}

/// An EBML element: its id's bytes, a size, then `body`.
fn el(id: &[u8], body: &[u8]) -> Vec<u8> {
    let mut out = id.to_vec();
    // An 8-byte size: 0x01 then seven bytes.
    out.push(0x01);
    out.extend_from_slice(&(body.len() as u64).to_be_bytes()[1..]);
    out.extend_from_slice(body);
    out
}

/// A Matroska file's headers, `duration_ms` long, of `tracks`
/// ([`mkv_track`]), and a cluster: first, when `cluster_first`.
pub fn mkv(duration_ms: f64, tracks: &[Vec<u8>], cluster_first: bool) -> Vec<u8> {
    let header = el(&[0x1A, 0x45, 0xDF, 0xA3], &el(&[0x42, 0x82], b"matroska"));
    let info = el(
        &[0x15, 0x49, 0xA9, 0x66],
        &[el(&[0x2A, 0xD7, 0xB1], &1_000_000u32.to_be_bytes()), el(&[0x44, 0x89], &duration_ms.to_be_bytes())].concat(),
    );
    let tracks = el(&[0x16, 0x54, 0xAE, 0x6B], &tracks.concat());
    let cluster = el(&[0x1F, 0x43, 0xB6, 0x75], &[0u8; 16]);
    let body = if cluster_first { [cluster, info, tracks].concat() } else { [info, tracks, cluster].concat() };
    [header, el(&[0x18, 0x53, 0x80, 0x67], &body)].concat()
}

/// A Matroska track of `kind` (1 video, 2 audio, 17 subtitle), in `codec`
/// and `language`, of `size` (width, height).
pub fn mkv_track(kind: u8, codec: &str, language: Option<&str>, size: Option<(u16, u16)>) -> Vec<u8> {
    let mut body = [el(&[0x83], &[kind]), el(&[0x86], codec.as_bytes())].concat();
    if let Some(l) = language {
        body.extend(el(&[0x22, 0xB5, 0x9C], l.as_bytes()));
    }
    if let Some((w, h)) = size {
        body.extend(el(&[0xE0], &[el(&[0xB0], &w.to_be_bytes()), el(&[0xBA], &h.to_be_bytes())].concat()));
    }
    el(&[0xAE], &body)
}
