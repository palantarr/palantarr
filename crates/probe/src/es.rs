//! A video's picture size from its elementary stream's sequence header,
//! where its container doesn't say it (a transport stream): H.264's and
//! HEVC's sequence parameter set, MPEG-1's and MPEG-2's sequence header.

/// The picture size the elementary stream `es` (a video's PES payloads, in
/// order) declares, as `codec` ([`crate::ts`]'s name) codes it; none when
/// its header isn't among them or doesn't parse.
pub(crate) fn picture_size(codec: &str, es: &[u8]) -> Option<(u32, u32)> {
    match codec {
        "h264" => units(es).filter(|u| u.first().is_some_and(|b| b & 0x9F == 7)).find_map(avc),
        "hevc" => units(es).filter(|u| u.first().is_some_and(|b| b & 0xFE == 33 << 1)).find_map(hevc),
        "mpeg1video" | "mpeg2video" => {
            let at = es.windows(4).position(|w| w == [0, 0, 1, 0xB3])? + 4;
            let b = es.get(at..at + 3)?;
            let width = u32::from(b[0]) << 4 | u32::from(b[1]) >> 4;
            let height = u32::from(b[1] & 0x0F) << 8 | u32::from(b[2]);
            (width > 0 && height > 0).then_some((width, height))
        }
        _ => None,
    }
}

/// Each unit after a start code (`00 00 01`) in `es`, to the next.
fn units(es: &[u8]) -> impl Iterator<Item = &[u8]> {
    let starts: Vec<usize> = es.windows(3).enumerate().filter(|(_, w)| *w == [0, 0, 1]).map(|(n, _)| n + 3).collect();
    let ends: Vec<usize> = starts.iter().skip(1).map(|s| s - 3).chain(std::iter::once(es.len())).collect();
    starts.into_iter().zip(ends).map(move |(s, e)| &es[s..e.max(s)])
}

/// H.264 profiles whose sequence parameter set carries chroma and scaling.
const AVC_HIGH: [u32; 13] = [100, 110, 122, 244, 44, 83, 86, 118, 128, 138, 139, 134, 135];

/// An H.264 sequence parameter set's picture size, its cropping taken off.
fn avc(nal: &[u8]) -> Option<(u32, u32)> {
    let mut r = Bits::new(nal.get(1..)?);
    let profile = r.bits(8)?;
    r.skip(16)?; // constraints and level
    r.ue()?; // its id
    let chroma = if AVC_HIGH.contains(&profile) { avc_chroma(&mut r)? } else { 1 };
    r.ue()?; // log2 of the frame number's maximum
    avc_picture_order(&mut r)?;
    r.ue()?; // reference frames
    r.skip(1)?;
    let (mbs_wide, map_units_high) = (u64::from(r.ue()?) + 1, u64::from(r.ue()?) + 1);
    // Interlaced, a map unit is a field pair's: cropped in pairs too.
    let fields = 2 - u64::from(r.bit()?);
    r.skip(fields as usize)?; // adaptive frame/field when interlaced, then direct 8x8
    let (unit_x, unit_y) = crop_unit(chroma);
    cropped(&mut r, (mbs_wide * 16, fields * map_units_high * 16), (unit_x, unit_y * fields))
}

/// A high profile's chroma format, read past its bit depths and scaling
/// matrix.
fn avc_chroma(r: &mut Bits) -> Option<u32> {
    let (format, chroma) = chroma_format(r)?;
    r.ue()?; // luma bit depth
    r.ue()?; // chroma bit depth
    r.skip(1)?;
    if r.bit()? == 1 {
        for list in 0..if format == 3 { 12 } else { 8 } {
            if r.bit()? == 1 {
                scaling_list(r, if list < 6 { 16 } else { 64 })?;
            }
        }
    }
    Some(chroma)
}

/// Past a scaling list of `size` entries.
fn scaling_list(r: &mut Bits, size: usize) -> Option<()> {
    let (mut last, mut next) = (8i64, 8i64);
    for _ in 0..size {
        if next != 0 {
            next = (last + i64::from(r.se()?) + 256) % 256;
        }
        if next != 0 {
            last = next;
        }
    }
    Some(())
}

/// Past how picture order is counted.
fn avc_picture_order(r: &mut Bits) -> Option<()> {
    match r.ue()? {
        0 => {
            r.ue()?;
        }
        1 => {
            r.skip(1)?;
            r.se()?;
            r.se()?;
            for _ in 0..r.ue()?.min(255) {
                r.se()?;
            }
        }
        _ => {}
    }
    Some(())
}

/// An HEVC sequence parameter set's picture size, its conformance window
/// taken off.
fn hevc(nal: &[u8]) -> Option<(u32, u32)> {
    let mut r = Bits::new(nal.get(2..)?);
    r.skip(4)?; // its video parameter set
    let sub_layers = r.bits(3)? as usize;
    r.skip(1)?;
    hevc_profile_tier_level(&mut r, sub_layers)?;
    r.ue()?; // its id
    let (_, chroma) = chroma_format(&mut r)?;
    let size = (u64::from(r.ue()?), u64::from(r.ue()?));
    cropped(&mut r, size, crop_unit(chroma))
}

/// Past the profile, tier and level: the general ones, then each of
/// `sub_layers`' present.
fn hevc_profile_tier_level(r: &mut Bits, sub_layers: usize) -> Option<()> {
    r.skip(88 + 8)?;
    let mut present = Vec::with_capacity(sub_layers);
    for _ in 0..sub_layers {
        present.push((r.bit()?, r.bit()?));
    }
    if sub_layers > 0 {
        r.skip(2 * (8 - sub_layers))?;
    }
    for (profile, level) in present {
        r.skip(88 * profile as usize + 8 * level as usize)?;
    }
    Some(())
}

/// The chroma format as coded, and as cropped: colour planes coded apart
/// are cropped as monochrome (0).
fn chroma_format(r: &mut Bits) -> Option<(u32, u32)> {
    let format = r.ue()?;
    let apart = format == 3 && r.bit()? == 1;
    Some((format, if apart { 0 } else { format }))
}

/// What a crop offset counts, across and down, for `chroma`: chroma
/// samples.
fn crop_unit(chroma: u32) -> (u64, u64) {
    match chroma {
        1 => (2, 2),
        2 => (2, 1),
        _ => (1, 1),
    }
}

/// `size` (width, height) less the cropping flagged next, its offsets
/// (left, right, top, bottom) counted in `unit`s.
fn cropped(r: &mut Bits, (width, height): (u64, u64), (unit_x, unit_y): (u64, u64)) -> Option<(u32, u32)> {
    let [left, right, top, bottom] =
        if r.bit()? == 1 { [r.ue()?, r.ue()?, r.ue()?, r.ue()?].map(u64::from) } else { [0; 4] };
    let width = u32::try_from(width.checked_sub(unit_x * (left + right))?).ok()?;
    let height = u32::try_from(height.checked_sub(unit_y * (top + bottom))?).ok()?;
    (width > 0 && height > 0).then_some((width, height))
}

/// A NAL unit's payload, read by bits, its emulation prevention bytes
/// (`00 00 03`) taken out.
struct Bits {
    bytes: Vec<u8>,
    at: usize,
}

impl Bits {
    fn new(nal: &[u8]) -> Self {
        let mut bytes = Vec::with_capacity(nal.len());
        let mut zeros = 0;
        for &b in nal {
            if zeros >= 2 && b == 3 {
                zeros = 0;
                continue;
            }
            zeros = if b == 0 { zeros + 1 } else { 0 };
            bytes.push(b);
        }
        Bits { bytes, at: 0 }
    }

    fn bit(&mut self) -> Option<u32> {
        let byte = self.bytes.get(self.at / 8)?;
        let bit = (byte >> (7 - self.at % 8)) & 1;
        self.at += 1;
        Some(u32::from(bit))
    }

    fn bits(&mut self, n: u32) -> Option<u32> {
        (0..n).try_fold(0u32, |v, _| Some(v << 1 | self.bit()?))
    }

    fn skip(&mut self, n: usize) -> Option<()> {
        self.at = self.at.checked_add(n).filter(|at| *at <= self.bytes.len() * 8)?;
        Some(())
    }

    /// An unsigned Exp-Golomb code.
    fn ue(&mut self) -> Option<u32> {
        let mut zeros = 0;
        while self.bit()? == 0 {
            zeros += 1;
            if zeros > 31 {
                return None;
            }
        }
        ((1u64 << zeros) - 1 + u64::from(self.bits(zeros)?)).try_into().ok()
    }

    /// A signed Exp-Golomb code.
    fn se(&mut self) -> Option<i32> {
        let k = i64::from(self.ue()?);
        i32::try_from(if k % 2 == 1 { (k + 1) / 2 } else { -(k / 2) }).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A NAL unit written bit by bit, as an encoder codes it.
    #[derive(Default)]
    struct Nal {
        bits: Vec<u8>,
    }

    impl Nal {
        fn u(mut self, n: u32, v: u64) -> Self {
            self.bits.extend((0..n).rev().map(|i| (v.checked_shr(i).unwrap_or(0) & 1) as u8));
            self
        }

        fn ue(self, v: u64) -> Self {
            let len = 64 - (v + 1).leading_zeros();
            self.u(len - 1, 0).u(len, v + 1)
        }

        fn se(self, v: i64) -> Self {
            self.ue(if v > 0 { 2 * v.unsigned_abs() - 1 } else { 2 * v.unsigned_abs() })
        }

        /// Its bytes after `header`: a stop bit, padded, and emulation
        /// prevention bytes put in.
        fn bytes(self, header: &[u8]) -> Vec<u8> {
            let mut bits = self.u(1, 1).bits;
            bits.resize(bits.len().div_ceil(8) * 8, 0);
            let mut out = header.to_vec();
            let mut zeros = 0;
            for byte in bits.chunks(8).map(|b| b.iter().fold(0u8, |v, bit| v << 1 | bit)) {
                if zeros >= 2 && byte <= 3 {
                    out.push(3);
                    zeros = 0;
                }
                zeros = if byte == 0 { zeros + 1 } else { 0 };
                out.push(byte);
            }
            out
        }
    }

    /// An H.264 sequence parameter set's start: `profile`, its id.
    fn avc_start(profile: u64) -> Nal {
        Nal::default().u(8, profile).u(16, 0x0028).ue(0)
    }

    /// An H.264 sequence parameter set's end, from its frame number's
    /// maximum: `mbs` wide and `map_units` high, progressive or not,
    /// cropped by `crop`.
    fn avc_end(n: Nal, poc: Nal, (mbs, map_units): (u64, u64), progressive: bool, crop: Option<[u64; 4]>) -> Vec<u8> {
        let mut n = n.ue(0);
        n.bits.extend(poc.bits);
        let n = n.ue(4).u(1, 0).ue(mbs - 1).ue(map_units - 1).u(1, u64::from(progressive));
        let n = if progressive { n } else { n.u(1, 0) }.u(1, 1);
        cropping_bits(n, crop).bytes(&[0x67])
    }

    fn cropping_bits(n: Nal, crop: Option<[u64; 4]>) -> Nal {
        match crop {
            Some(c) => c.into_iter().fold(n.u(1, 1), Nal::ue),
            None => n.u(1, 0),
        }
    }

    #[test]
    fn a_baseline_sps_is_its_macroblocks_less_its_cropping() {
        let poc = Nal::default().ue(0).ue(2);
        let sps = avc_end(avc_start(66), poc, (120, 68), true, Some([0, 0, 0, 4]));
        assert_eq!(avc(&sps), Some((1920, 1080)));
    }

    #[test]
    fn an_interlaced_high_sps_crops_in_field_pairs_past_its_scaling_lists() {
        // Lists 0 and 6 sent: one in full, one ended by its first delta.
        let n = avc_start(100).ue(1).ue(0).ue(0).u(1, 0).u(1, 1).u(1, 1);
        let n = (0..16).fold(n, |n, _| n.se(1)).u(5, 0).u(1, 1).se(-8).u(1, 0);
        let poc = Nal::default().ue(1).u(1, 0).se(-1).se(3).ue(2).se(1).se(-2);
        let sps = avc_end(n, poc, (120, 34), false, Some([0, 0, 0, 2]));
        assert_eq!(avc(&sps), Some((1920, 1080)));
    }

    #[test]
    fn a_444_sps_with_planes_apart_reads_all_twelve_scaling_lists() {
        // Coded 4:4:4 (twelve lists, the last sent), cropped as monochrome.
        let n = avc_start(244).ue(3).u(1, 1).ue(0).ue(0).u(1, 0).u(1, 1).u(11, 0).u(1, 1).se(-8);
        let sps = avc_end(n, Nal::default().ue(2), (40, 30), true, Some([0, 8, 0, 0]));
        assert_eq!(avc(&sps), Some((632, 480)));
    }

    #[test]
    fn a_422_sps_crops_in_chroma_samples_across_only() {
        let n = avc_start(122).ue(2).ue(0).ue(0).u(1, 0).u(1, 0);
        let sps = avc_end(n, Nal::default().ue(2), (40, 30), true, Some([1, 1, 1, 1]));
        assert_eq!(avc(&sps), Some((636, 478)));
    }

    #[test]
    fn an_sps_cut_short_or_cropped_away_is_no_size() {
        let sps = avc_end(avc_start(66), Nal::default().ue(2), (40, 30), true, None);
        assert_eq!(avc(&sps), Some((640, 480)));
        assert_eq!(avc(&sps[..sps.len() - 2]), None);
        assert_eq!(avc(&[0x67]), None);
        let sps = avc_end(avc_start(66), Nal::default().ue(2), (40, 30), true, Some([160, 160, 0, 0]));
        assert_eq!(avc(&sps), None);
    }

    /// An HEVC sequence parameter set: `sub_layers` with what each
    /// carries, `chroma`, `size`, cropped by `crop`.
    fn hevc_sps(sub_layers: &[(u64, u64)], chroma: Nal, (w, h): (u64, u64), crop: Option<[u64; 4]>) -> Vec<u8> {
        let n = Nal::default().u(4, 0).u(3, sub_layers.len() as u64).u(1, 1).u(48, 0x0160_0000_0000).u(48, 0x5A);
        let mut n = sub_layers.iter().fold(n, |n, (p, l)| n.u(1, *p).u(1, *l));
        if !sub_layers.is_empty() {
            n = n.u(2 * (8 - sub_layers.len() as u32), 0);
        }
        let mut n = sub_layers.iter().fold(n, |n, (p, l)| n.u(88 * *p as u32, 0).u(8 * *l as u32, 0)).ue(0);
        n.bits.extend(chroma.bits);
        cropping_bits(n.ue(w).ue(h), crop).bytes(&[0x42, 0x01])
    }

    #[test]
    fn an_hevc_sps_is_its_size_less_its_conformance_window() {
        let sps = hevc_sps(&[], Nal::default().ue(1), (1920, 1088), Some([0, 0, 0, 4]));
        assert_eq!(hevc(&sps), Some((1920, 1080)));
        let sps = hevc_sps(&[(1, 0), (0, 1)], Nal::default().ue(2), (1280, 720), Some([1, 1, 2, 0]));
        assert_eq!(hevc(&sps), Some((1276, 718)));
        let sps = hevc_sps(&[(1, 1)], Nal::default().ue(3).u(1, 1), (640, 480), Some([3, 0, 0, 0]));
        assert_eq!(hevc(&sps), Some((637, 480)));
        assert_eq!(hevc(&sps[..20]), None);
    }

    #[test]
    fn a_picture_size_is_found_among_a_streams_units() {
        let unit = |b: &[u8]| [&[0, 0, 1][..], b].concat();
        let sps = avc_end(avc_start(66), Nal::default().ue(2), (40, 30), true, None);
        let h264 = [unit(&[0x09, 0xF0]), unit(&sps), unit(&[0x65, 0x88])].concat();
        assert_eq!(picture_size("h264", &h264), Some((640, 480)));
        let sps = hevc_sps(&[], Nal::default().ue(1), (1920, 1080), None);
        let hevc = [unit(&[0x40, 0x01, 0x0C]), unit(&sps)].concat();
        assert_eq!(picture_size("hevc", &hevc), Some((1920, 1080)));
        let mpeg2 = [&[0xFF, 0, 0, 1, 0xB3][..], &[0x2D, 0x02, 0x40, 0x33]].concat();
        assert_eq!(picture_size("mpeg2video", &mpeg2), Some((720, 576)));
        assert_eq!(picture_size("mpeg1video", &[0, 0, 1, 0xB3, 0, 0, 0]), None);
        assert_eq!(picture_size("vc1", &h264), None);
    }
}
