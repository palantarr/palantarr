//! A STORE-mode `.zip` written as it streams.

/// Over this, a size, offset or count needs Zip64 (it's the 32-bit marker).
const ZIP32_MAX: u64 = 0xFFFF_FFFF;

struct CentralEntry {
    name: Vec<u8>,
    crc32: u32,
    size: u64,
    local_offset: u64,
}

fn push_u16(buf: &mut Vec<u8>, v: u16) {
    buf.extend_from_slice(&v.to_le_bytes());
}

fn push_u32(buf: &mut Vec<u8>, v: u32) {
    buf.extend_from_slice(&v.to_le_bytes());
}

fn push_u64(buf: &mut Vec<u8>, v: u64) {
    buf.extend_from_slice(&v.to_le_bytes());
}

/// A STORE-mode `.zip` written front to back, as it streams: each entry's
/// sizes follow it in a data descriptor. Archives under 4 GiB are plain
/// ZIP; past that, sizes and offsets go in Zip64 fields and records (as
/// Go's `archive/zip` writes them), so any size reads back whole.
#[derive(Default)]
pub struct ZipStream {
    offset: u64,
    entries: Vec<CentralEntry>,
    open: Option<(Vec<u8>, u64)>,
}

impl ZipStream {
    /// Starts an entry: its local header.
    pub fn begin(&mut self, name: Vec<u8>) -> Vec<u8> {
        let mut h = Vec::with_capacity(30 + name.len());
        push_u32(&mut h, 0x0403_4b50); // Local file header signature
        push_u16(&mut h, 20); // Version needed to extract (2.0)
        push_u16(&mut h, 0x0808); // Bit 3 (data descriptor) | Bit 11 (UTF-8)
        push_u16(&mut h, 0); // Compression method: 0 (STORE)
        push_u16(&mut h, 0); // Mod time
        push_u16(&mut h, 0); // Mod date
        push_u32(&mut h, 0); // CRC-32 (in data descriptor)
        push_u32(&mut h, 0); // Compressed size (in data descriptor)
        push_u32(&mut h, 0); // Uncompressed size (in data descriptor)
        push_u16(&mut h, name.len() as u16);
        push_u16(&mut h, 0); // Extra field length
        h.extend_from_slice(&name);
        self.open = Some((name, self.offset));
        self.offset += h.len() as u64;
        h
    }

    /// Counts an entry's bytes as they're sent.
    pub fn wrote(&mut self, n: usize) {
        self.offset += n as u64;
    }

    /// Ends the entry begun last: its data descriptor.
    pub fn end(&mut self, crc32: u32, size: u64) -> Vec<u8> {
        let (name, local_offset) = self.open.take().expect("an entry was begun");
        let mut d = Vec::with_capacity(24);
        push_u32(&mut d, 0x0807_4b50); // Data descriptor signature
        push_u32(&mut d, crc32);
        if size >= ZIP32_MAX {
            push_u64(&mut d, size);
            push_u64(&mut d, size);
        } else {
            push_u32(&mut d, size as u32);
            push_u32(&mut d, size as u32);
        }
        self.offset += d.len() as u64;
        self.entries.push(CentralEntry { name, crc32, size, local_offset });
        d
    }

    /// The central directory and end records.
    pub fn finish(self) -> Vec<u8> {
        let mut out = Vec::new();
        let cd_offset = self.offset;
        for e in &self.entries {
            let big_size = e.size >= ZIP32_MAX;
            let big_offset = e.local_offset >= ZIP32_MAX;
            let mut extra = Vec::new();
            if big_size || big_offset {
                let mut fields = Vec::new();
                if big_size {
                    push_u64(&mut fields, e.size); // Uncompressed
                    push_u64(&mut fields, e.size); // Compressed
                }
                if big_offset {
                    push_u64(&mut fields, e.local_offset);
                }
                push_u16(&mut extra, 0x0001); // Zip64 extended information
                push_u16(&mut extra, fields.len() as u16);
                extra.extend_from_slice(&fields);
            }
            let version = if extra.is_empty() { 20 } else { 45 };
            let size32 = if big_size { ZIP32_MAX as u32 } else { e.size as u32 };
            push_u32(&mut out, 0x0201_4b50); // Central directory file header signature
            push_u16(&mut out, version); // Version made by
            push_u16(&mut out, version); // Version needed
            push_u16(&mut out, 0x0808); // Bit 3 (data descriptor) | Bit 11 (UTF-8)
            push_u16(&mut out, 0); // Compression method: STORE
            push_u16(&mut out, 0); // Mod time
            push_u16(&mut out, 0); // Mod date
            push_u32(&mut out, e.crc32);
            push_u32(&mut out, size32);
            push_u32(&mut out, size32);
            push_u16(&mut out, e.name.len() as u16);
            push_u16(&mut out, extra.len() as u16);
            push_u16(&mut out, 0); // Comment length
            push_u16(&mut out, 0); // Disk number start
            push_u16(&mut out, 0); // Internal attributes
            push_u32(&mut out, 0); // External attributes
            push_u32(&mut out, if big_offset { ZIP32_MAX as u32 } else { e.local_offset as u32 });
            out.extend_from_slice(&e.name);
            out.extend_from_slice(&extra);
        }
        let cd_size = out.len() as u64;
        let count = self.entries.len() as u64;
        if count >= 0xFFFF || cd_size >= ZIP32_MAX || cd_offset >= ZIP32_MAX {
            let zip64_eocd = cd_offset + cd_size;
            push_u32(&mut out, 0x0606_4b50); // Zip64 end of central directory record
            push_u64(&mut out, 44); // Size of the rest of this record
            push_u16(&mut out, 45); // Version made by
            push_u16(&mut out, 45); // Version needed
            push_u32(&mut out, 0); // This disk
            push_u32(&mut out, 0); // Disk where the central directory starts
            push_u64(&mut out, count);
            push_u64(&mut out, count);
            push_u64(&mut out, cd_size);
            push_u64(&mut out, cd_offset);
            push_u32(&mut out, 0x0706_4b50); // Zip64 end of central directory locator
            push_u32(&mut out, 0); // Disk with the Zip64 record
            push_u64(&mut out, zip64_eocd);
            push_u32(&mut out, 1); // Total disks
        }
        push_u32(&mut out, 0x0605_4b50); // End of central directory signature
        push_u16(&mut out, 0); // Number of this disk
        push_u16(&mut out, 0); // Disk where central directory starts
        push_u16(&mut out, count.min(0xFFFF) as u16);
        push_u16(&mut out, count.min(0xFFFF) as u16);
        push_u32(&mut out, cd_size.min(ZIP32_MAX) as u32);
        push_u32(&mut out, cd_offset.min(ZIP32_MAX) as u32);
        push_u16(&mut out, 0); // ZIP comment length
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn u16_at(b: &[u8], at: usize) -> u16 {
        u16::from_le_bytes(b[at..at + 2].try_into().unwrap())
    }
    fn u32_at(b: &[u8], at: usize) -> u32 {
        u32::from_le_bytes(b[at..at + 4].try_into().unwrap())
    }
    fn u64_at(b: &[u8], at: usize) -> u64 {
        u64::from_le_bytes(b[at..at + 8].try_into().unwrap())
    }

    #[test]
    fn a_bundle_past_4_gib_says_its_sizes_and_offsets_in_zip64() {
        const GIB: u64 = 1 << 30;
        let mut zip = ZipStream::default();
        // A 5 GiB file, then a small one that starts past 4 GiB.
        let first = zip.begin(b"film.mkv".to_vec());
        zip.wrote((5 * GIB) as usize);
        let desc = zip.end(0x1234_5678, 5 * GIB);
        assert_eq!(desc.len(), 24, "a Zip64 data descriptor has 8-byte sizes");
        assert_eq!(u64_at(&desc, 8), 5 * GIB);
        let second_at = first.len() as u64 + 5 * GIB + desc.len() as u64;
        zip.begin(b"notes.txt".to_vec());
        zip.wrote(3);
        let small = zip.end(0x0bad_cafe, 3);
        assert_eq!(small.len(), 16, "a small file's descriptor stays 32-bit");
        let cd_offset = second_at + 30 + 9 + 3 + 16;

        let tail = zip.finish();
        // The central directory: each entry's Zip64 extra holds what didn't fit.
        assert_eq!(u32_at(&tail, 0), 0x0201_4b50);
        assert_eq!(u32_at(&tail, 20), 0xFFFF_FFFF);
        let extra = 46 + 8;
        assert_eq!((u16_at(&tail, extra), u16_at(&tail, extra + 2)), (0x0001, 16));
        assert_eq!(u64_at(&tail, extra + 4), 5 * GIB);
        let second = extra + 4 + 16;
        assert_eq!(u32_at(&tail, second), 0x0201_4b50);
        assert_eq!(u32_at(&tail, second + 24), 3);
        assert_eq!(u32_at(&tail, second + 42), 0xFFFF_FFFF);
        let extra2 = second + 46 + 9;
        assert_eq!((u16_at(&tail, extra2), u16_at(&tail, extra2 + 2)), (0x0001, 8));
        assert_eq!(u64_at(&tail, extra2 + 4), second_at);
        let cd_size = (extra2 + 12) as u64;
        // Then the Zip64 end record, its locator, and the classic end record.
        let rec = cd_size as usize;
        assert_eq!(u32_at(&tail, rec), 0x0606_4b50);
        assert_eq!(u64_at(&tail, rec + 32), 2);
        assert_eq!(u64_at(&tail, rec + 40), cd_size);
        assert_eq!(u64_at(&tail, rec + 48), cd_offset);
        let loc = rec + 56;
        assert_eq!(u32_at(&tail, loc), 0x0706_4b50);
        assert_eq!(u64_at(&tail, loc + 8), cd_offset + cd_size);
        let eocd = loc + 20;
        assert_eq!(u32_at(&tail, eocd), 0x0605_4b50);
        assert_eq!(u32_at(&tail, eocd + 16), 0xFFFF_FFFF);
        assert_eq!(tail.len(), eocd + 22);
    }

    #[test]
    fn a_small_bundle_is_plain_zip() {
        let mut zip = ZipStream::default();
        zip.begin(b"a.txt".to_vec());
        zip.wrote(1);
        zip.end(1, 1);
        let tail = zip.finish();
        assert_eq!(u16_at(&tail, 6), 20, "no Zip64 needed");
        assert_eq!(u32_at(&tail, tail.len() - 22), 0x0605_4b50);
        assert_eq!(tail.len(), 46 + 5 + 22);
    }
}
