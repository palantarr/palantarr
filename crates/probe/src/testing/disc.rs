//! Discs built byte by byte: streams in the clear, encrypted and cut, made
//! up of nothing, and a UDF image of them.

const BLOCK: usize = 2048;
/// Where the image's partition starts, and its files' bytes in it.
const PARTITION: usize = 300;
const DATA: usize = 64;

/// Bytes with no meaning, `seed`'s: what an encrypted stream looks like.
fn noise(seed: u64, n: usize) -> Vec<u8> {
    let mut x = seed | 1;
    let next = |_| {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        (x >> 24) as u8
    };
    (0..n).map(next).collect()
}

/// `units` units of a Blu-ray's stream in the clear: 32 packets each, every
/// one with its sync byte.
pub fn clear_units(units: usize) -> Vec<u8> {
    let packet = |n: usize| {
        let mut p = vec![n as u8; 192];
        p[4] = 0x47;
        p
    };
    (0..units * 32).flat_map(packet).collect()
}

/// `units` units of one that's encrypted: only the first 16 bytes of each
/// are as they were.
pub fn encrypted_units(units: usize) -> Vec<u8> {
    let unit = |n: usize| [clear_units(1)[..16].to_vec(), noise(n as u64 + 7, 32 * 192 - 16)].concat();
    (0..units).flat_map(unit).collect()
}

/// `blocks` blocks of a DVD's video, marked as scrambled or not.
pub fn dvd_blocks(blocks: usize, scrambled: bool) -> Vec<u8> {
    let mut block = vec![0; BLOCK];
    block[..4].copy_from_slice(&[0, 0, 1, 0xBA]);
    (block[17], block[20]) = (0xE0, if scrambled { 0x30 } else { 0 });
    block.repeat(blocks)
}

/// A block with `parts` put in it, each at its offset.
fn block(parts: &[(usize, &[u8])]) -> Vec<u8> {
    let mut out = vec![0; BLOCK];
    for (at, bytes) in parts {
        out[*at..at + bytes.len()].copy_from_slice(bytes);
    }
    out
}

fn u32s(n: usize) -> [u8; 4] {
    (n as u32).to_le_bytes()
}

/// The image being built: its folders and files' entries, and their bytes.
struct Image {
    entries: Vec<Vec<u8>>,
    data: Vec<u8>,
    /// Which partition the entries are in, and the first one's block there.
    part: u8,
    first: usize,
}

impl Image {
    /// A long address: `len` bytes at `at` of partition `part`.
    fn long(len: usize, at: usize, part: u8) -> Vec<u8> {
        [&u32s(len)[..], &u32s(at), &[part, 0], &[0; 6]].concat()
    }

    /// An entry of `kind`, `len` bytes long, where `at` says: its block.
    fn entry(&mut self, kind: u8, len: usize, at: &[u8], long: u8) -> usize {
        let len = (len as u64).to_le_bytes();
        let body = [(0, &[5, 1][..]), (27, &[kind]), (34, &[long]), (56, &len), (172, &u32s(at.len())), (176, at)];
        self.entries.push(block(&body));
        self.first + self.entries.len() - 1
    }

    /// The file `bytes`, in two pieces when it can be.
    fn file(&mut self, bytes: &[u8]) -> usize {
        let cut = if bytes.len() > BLOCK { BLOCK } else { bytes.len() };
        let mut at = vec![];
        for piece in [&bytes[..cut], &bytes[cut..]] {
            at.extend(Self::long(piece.len(), DATA + self.data.len() / BLOCK, 0));
            self.data.extend_from_slice(piece);
            // Never one after the other.
            self.data.resize(self.data.len().next_multiple_of(BLOCK) + BLOCK, 0xEE);
        }
        self.entry(5, bytes.len(), &at, 1)
    }

    /// The folder of `files`, each its path from it.
    fn folder(&mut self, files: &[(&str, &[u8])]) -> usize {
        let mut names: Vec<&str> = files.iter().map(|(path, _)| path.split('/').next().unwrap_or_default()).collect();
        names.dedup();
        // Its own parent, first.
        let mut list = self.named("", 0x0A, 0);
        for name in names {
            let within: Vec<_> =
                files.iter().filter_map(|(p, b)| Some((p.strip_prefix(name)?.strip_prefix('/')?, *b))).collect();
            let file = files.iter().find(|(path, _)| *path == name);
            let (at, kind) = match file {
                Some((_, bytes)) => (self.file(bytes), 0),
                None => (self.folder(&within), 2),
            };
            list.extend(self.named(name, kind, at));
        }
        let len = list.len();
        let mut blocks: Vec<_> = list.chunks(BLOCK).map(|c| block(&[(0, c)])).collect();
        let at = self.first + self.entries.len();
        self.entries.append(&mut blocks);
        self.entry(4, len, &[u32s(len), u32s(at)].concat(), 0)
    }

    /// A folder's line: the entry at `at`, called `name`.
    fn named(&self, name: &str, kind: u8, at: usize) -> Vec<u8> {
        let id = if name.is_empty() { vec![] } else { [&[8], name.as_bytes()].concat() };
        let head = [&[1, 1][..], &[0; 14], &[1, 0], &[kind, id.len() as u8]].concat();
        let mut line = [head, Self::long(BLOCK, at, self.part), vec![0, 0], id].concat();
        line.resize(line.len().next_multiple_of(4), 0);
        line
    }
}

/// A UDF image of `files`, those of a folder one after the other; with its
/// entries in a partition of their own, as a Blu-ray's are, or a DVD's way.
pub fn udf(files: &[(&str, &[u8])], bluray: bool) -> Vec<u8> {
    let (part, first) = if bluray { (1, 1) } else { (0, 2) };
    let mut image = Image { entries: vec![], data: vec![], part, first };
    let root = Image::long(BLOCK, image.folder(files), part);
    let set = block(&[(0, &[0, 1]), (400, &root)]);
    // The entries' own file, then the set of files and the entries.
    let held = (image.entries.len() + 1) * BLOCK;
    let own =
        block(&[(0, &[10, 1]), (27, &[250]), (56, &u32s(held)), (212, &u32s(8)), (216, &u32s(held)), (220, &[1])]);
    let mut partition = [own, set, image.entries.concat()].concat();
    assert!(partition.len() <= DATA * BLOCK, "more files than it's built for");
    partition.resize(DATA * BLOCK, 0);
    partition.extend(image.data);

    let maps =
        [&[1, 6, 1, 0, 0, 0, 2, 64, 0, 0][..], b"\0*UDF Metadata Partition", &[0; 8], &[1, 0, 0, 0], &[0; 24]].concat();
    let set_at = Image::long(BLOCK, usize::from(!bluray), part);
    let volume = [
        block(&[(0, &[5]), (188, &u32s(PARTITION))]),
        block(&[(0, &[6]), (212, &u32s(BLOCK)), (248, &set_at), (264, &u32s(70)), (268, &[2]), (440, &maps)]),
        block(&[(0, &[8])]),
    ];
    let mut out = vec![0; 256 * BLOCK];
    out.extend(block(&[(0, &[2]), (16, &u32s(volume.len() * BLOCK)), (20, &u32s(257))]));
    out.extend(volume.concat());
    out.resize(PARTITION * BLOCK, 0);
    [out, partition].concat()
}
