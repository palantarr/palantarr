//! One entry of a zip, read as it's unpacked: from any place in it, however
//! large, holding little more than a deflated one's window.

use std::io::{self, Read, Seek, SeekFrom};

use miniz_oxide::inflate::{
    TINFLStatus,
    core::{
        BlockBoundaryState, DecompressorOxide, decompress,
        inflate_flags::{TINFL_FLAG_HAS_MORE_INPUT, TINFL_FLAG_STOP_ON_BLOCK_BOUNDARY},
    },
};

use crate::{
    archive::{Central, zip_entry},
    read_up_to,
};

/// How far back a deflated stream refers.
const WINDOW: usize = 32 << 10;
/// How much of what's packed is read at a time.
const INPUT: u64 = 64 << 10;
/// How far apart marks are at least: each is a copy of the window.
const MARK_EVERY: u64 = 256 << 10;

/// A place in a deflated entry it can be unpacked on from, without what's
/// before it: where one of its blocks ends.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mark {
    /// Where it is, unpacked and packed.
    at: u64,
    packed: u64,
    /// The bits of the next block already read, and how many.
    bits: u8,
    held: u8,
    /// What came before, as the unpacking keeps it: `at` is at its place
    /// modulo its length.
    window: Vec<u8>,
}

impl Mark {
    /// It, to be kept.
    pub fn to_bytes(&self) -> Vec<u8> {
        [&self.at.to_le_bytes()[..], &self.packed.to_le_bytes(), &[self.bits, self.held], &self.window].concat()
    }

    /// The one [`Self::to_bytes`] gave; none for anything else.
    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        let (at, rest) = bytes.split_first_chunk()?;
        let (packed, rest) = rest.split_first_chunk()?;
        let (&[bits, held], window) = rest.split_first_chunk()?;
        let (at, packed) = (u64::from_le_bytes(*at), u64::from_le_bytes(*packed));
        (held < 8 && window.len() == WINDOW).then(|| Mark { at, packed, bits, held, window: window.to_vec() })
    }
}

/// An entry of a zip, stored or deflated, being read.
pub struct Inside<R> {
    r: R,
    /// Where its packed bytes start, and how many they are.
    body: u64,
    packed: u64,
    size: u64,
    at: u64,
    /// None: it's stored.
    inflating: Option<Box<Inflating>>,
}

struct Inflating {
    state: DecompressorOxide,
    window: Vec<u8>,
    /// What's unpacked, and how much of it is read: the rest is in `window`.
    out: u64,
    unread: usize,
    input: Vec<u8>,
    used: usize,
    /// How much of the packed bytes is read.
    read: u64,
    mark: Option<Mark>,
}

impl<R: Read + Seek> Inside<R> {
    /// The entry `name` of the zip `r` (`len` bytes long), from its start;
    /// none when it's no zip, has no such entry, or has it encrypted or
    /// packed in another way.
    pub fn open(mut r: R, len: u64, name: &str) -> io::Result<Option<Self>> {
        let Some(entry) = zip_entry(&mut r, len, name)? else { return Ok(None) };
        Self::of(r, &entry)
    }

    pub(crate) fn of(mut r: R, e: &Central) -> io::Result<Option<Self>> {
        if e.encrypted || !matches!(e.method, 0 | 8) {
            return Ok(None);
        }
        let Some(body) = e.body(&mut r)? else { return Ok(None) };
        r.seek(SeekFrom::Start(body))?;
        let inflating = (e.method == 8).then(|| Box::new(Inflating::new()));
        Ok(Some(Inside { r, body, packed: e.compressed, size: e.size, at: 0, inflating }))
    }

    /// How long it is, unpacked.
    pub fn size(&self) -> u64 {
        self.size
    }

    /// Whether what's before a place in it has to be unpacked to reach it,
    /// but for a [`Mark`].
    pub fn is_packed(&self) -> bool {
        self.inflating.is_some()
    }

    /// Goes on to `at`, from `mark` when it's of a place before that.
    pub fn go_to(&mut self, at: u64, mark: Option<Mark>) -> io::Result<()> {
        let Some(inflating) = &mut self.inflating else {
            self.r.seek(SeekFrom::Start(self.body.saturating_add(at)))?;
            self.at = at;
            return Ok(());
        };
        if let Some(mark) = mark.filter(|m| m.at <= at && m.packed <= self.packed) {
            self.r.seek(SeekFrom::Start(self.body + mark.packed))?;
            self.at = mark.at;
            **inflating = Inflating::from(mark);
        }
        let before = at.saturating_sub(self.at);
        if io::copy(&mut self.by_ref().take(before), &mut io::sink())? < before {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        Ok(())
    }

    /// The last place passed that it can be unpacked on from.
    pub fn mark(self) -> Option<Mark> {
        self.inflating?.mark
    }
}

impl<R: Read + Seek> Read for Inside<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let most = usize::try_from(self.size - self.at.min(self.size)).map_or(buf.len(), |left| buf.len().min(left));
        if most == 0 {
            return Ok(0);
        }
        let got = match &mut self.inflating {
            Some(inflating) => inflating.read(&mut self.r, self.packed, &mut buf[..most])?,
            None => self.r.read(&mut buf[..most])?,
        };
        if got == 0 {
            return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "it ends before the size its zip gives it"));
        }
        self.at += got as u64;
        Ok(got)
    }
}

impl Inflating {
    fn new() -> Self {
        Inflating {
            state: DecompressorOxide::new(),
            window: vec![0; WINDOW],
            out: 0,
            unread: 0,
            input: Vec::new(),
            used: 0,
            read: 0,
            mark: None,
        }
    }

    /// What's unpacked next, into `buf`; nothing at the stream's end.
    fn read(&mut self, r: &mut impl Read, packed: u64, buf: &mut [u8]) -> io::Result<usize> {
        while self.unread == 0 {
            if !self.unpack(r, packed)? {
                return Ok(0);
            }
        }
        let from = place(self.out - self.unread as u64);
        let ready = &self.window[from..from + self.unread];
        let n = ready.len().min(buf.len());
        buf[..n].copy_from_slice(&ready[..n]);
        self.unread -= n;
        Ok(n)
    }

    /// Unpacks up to the window's end or a block's; false: there's no more.
    fn unpack(&mut self, r: &mut impl Read, packed: u64) -> io::Result<bool> {
        if self.used == self.input.len() {
            self.input.resize(INPUT.min(packed - self.read) as usize, 0);
            let got = read_up_to(r, &mut self.input)?;
            self.input.truncate(got);
            (self.used, self.read) = (0, self.read + got as u64);
        }
        let more = if self.read < packed && !self.input.is_empty() { TINFL_FLAG_HAS_MORE_INPUT } else { 0 };
        let flags = more | TINFL_FLAG_STOP_ON_BLOCK_BOUNDARY;
        let from = place(self.out);
        let (status, used, made) = decompress(&mut self.state, &self.input[self.used..], &mut self.window, from, flags);
        self.used += used;
        self.out += made as u64;
        self.unread = made;
        match status {
            TINFLStatus::Done => Ok(made > 0),
            TINFLStatus::BlockBoundary => {
                self.note();
                Ok(true)
            }
            TINFLStatus::HasMoreOutput | TINFLStatus::NeedsMoreInput => Ok(true),
            _ => Err(io::Error::new(io::ErrorKind::InvalidData, "it's damaged")),
        }
    }

    /// Marks the block's end it's at, well past the last one marked.
    fn note(&mut self) {
        if self.out < self.mark.as_ref().map_or(0, |m| m.at) + MARK_EVERY {
            return;
        }
        if let Some(state) = self.state.block_boundary_state() {
            self.mark = Some(Mark {
                at: self.out,
                packed: self.read - (self.input.len() - self.used) as u64,
                bits: state.bit_buf,
                held: state.num_bits,
                window: self.window.clone(),
            });
        }
    }
}

impl From<Mark> for Inflating {
    fn from(mark: Mark) -> Self {
        let state = BlockBoundaryState { num_bits: mark.held, bit_buf: mark.bits, ..Default::default() };
        Inflating {
            state: DecompressorOxide::from_block_boundary_state(&state),
            window: mark.window.clone(),
            out: mark.at,
            read: mark.packed,
            mark: Some(mark),
            ..Inflating::new()
        }
    }
}

/// Where in the window what's unpacked at `at` is.
fn place(at: u64) -> usize {
    (at % WINDOW as u64) as usize
}
