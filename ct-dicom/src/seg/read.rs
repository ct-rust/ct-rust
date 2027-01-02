//! Restore a native binary SEG on its referenced CT grid.
use super::SEG;
use crate::{
    CLASSIC, ENHANCED, Error, Result, SeriesSelector, Source, close,
    dataset::{Dataset, Syntax},
    read_file,
};
use ct_core::Volume;
use std::{
    collections::{HashMap, HashSet},
    path::Path,
};

/// Read one single-segment Explicit VR Little Endian binary SEG against its
/// original CT file or series directory. Match by SOP instance and original
/// frame number, then verify physical coordinates. Omitted planes are zero.
/// The returned volume has the geometry of the CT and contains no UIDs.
pub fn read_seg(source: impl AsRef<Path>, segmentation: impl AsRef<Path>) -> Result<Volume> {
    SeriesSelector::Strict.read_seg(source, segmentation)
}

/// Restore one binary segment by DICOM Segment Number on the source CT grid.
pub fn read_segment(
    source: impl AsRef<Path>,
    segmentation: impl AsRef<Path>,
    number: u16,
) -> Result<Volume> {
    crate::SeriesReader::default().read_segment(source, segmentation, number)
}

/// Binary SEG counts in the encoded frames. Excludes labels and identifiers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SegmentInfo {
    pub number: u16,
    pub frames: usize,
    pub foreground_voxels: usize,
}

/// List the segments in numeric order without loading the source CT.
/// Only import verifies the CT references and spatial correspondence.
pub fn list_segments(segmentation: impl AsRef<Path>) -> Result<Vec<SegmentInfo>> {
    let bytes = read_file(segmentation.as_ref())?;
    let seg = BinarySeg::parse(&bytes)?;
    let mut counts: Vec<_> = (1..=seg.count)
        .map(|number| SegmentInfo {
            number,
            frames: 0,
            foreground_voxels: 0,
        })
        .collect();
    for (i, &number) in seg.numbers.iter().enumerate() {
        let info = &mut counts[usize::from(number - 1)];
        info.frames += 1;
        info.foreground_voxels += count_bits(seg.pixels, i * seg.plane, (i + 1) * seg.plane);
    }
    Ok(counts)
}

// Count entire bytes between the two partial boundaries. Frames may share
// a byte with their neighbours, and the final field may include padding.
fn count_bits(data: &[u8], start: usize, end: usize) -> usize {
    let left = start.next_multiple_of(8).min(end);
    let right = (end / 8 * 8).max(left);
    let edges = (start..left)
        .chain(right..end)
        .filter(|i| data[i / 8] & (1 << (i % 8)) != 0)
        .count();
    edges
        + data[left / 8..right / 8]
            .iter()
            .map(|b| b.count_ones() as usize)
            .sum::<usize>()
}

impl SeriesSelector<'_> {
    /// Restore one binary segment against the selected CT series.
    pub fn read_seg(
        self,
        source: impl AsRef<Path>,
        segmentation: impl AsRef<Path>,
    ) -> Result<Volume> {
        self.reader(false).read_seg(source, segmentation)
    }
}

impl crate::SeriesReader<'_> {
    /// Restore a single-segment file with this reader's CT selection.
    pub fn read_seg(
        self,
        source: impl AsRef<Path>,
        segmentation: impl AsRef<Path>,
    ) -> Result<Volume> {
        self.restore(source.as_ref(), segmentation.as_ref(), None)
    }

    /// Restore the requested Segment Number with this reader's CT selection.
    pub fn read_segment(
        self,
        source: impl AsRef<Path>,
        segmentation: impl AsRef<Path>,
        number: u16,
    ) -> Result<Volume> {
        self.restore(source.as_ref(), segmentation.as_ref(), Some(number))
    }

    fn restore(self, source: &Path, segmentation: &Path, number: Option<u16>) -> Result<Volume> {
        let bytes = read_file(segmentation)?;
        let seg = BinarySeg::parse(&bytes)?;
        let selected = match number {
            Some(n) if (1..=seg.count).contains(&n) => n,
            Some(_) => return Err(Error::SegmentNotFound),
            None if seg.count == 1 => 1,
            None => return Err(Error::SegmentRequired),
        };
        decode(self.load(source)?, seg, selected)
    }
}

struct BinarySeg<'a> {
    data: Dataset<'a>,
    count: u16,
    numbers: Vec<u16>,
    plane: usize,
    pixels: &'a [u8],
}

impl<'a> BinarySeg<'a> {
    fn parse(bytes: &'a [u8]) -> Result<Self> {
        let (seg, syntax) = Dataset::parse(bytes)?;
        if syntax != Syntax::Explicit
        || seg.uid(0x00020002)? != SEG
        || seg.uid(0x00080016)? != SEG
        || seg.uid(0x00020003)? != seg.uid(0x00080018)?
        || seg.text(0x00080060, b"CS")? != "SEG"
        || seg.text(0x00620001, b"CS")? != "BINARY"
        || seg.text(0x00280004, b"CS")? != "MONOCHROME2"
        || seg.has(0x00209161) // Concatenation
        || seg.has(0x7fe00001) || seg.has(0x7fe00002)
        {
            return Err(Error::Unsupported);
        }
        for (tag, expected) in [
            (0x00280002, 1),
            (0x00280100, 1),
            (0x00280101, 1),
            (0x00280102, 0),
            (0x00280103, 0),
        ] {
            if seg.number(tag)? != expected {
                return Err(Error::Unsupported);
            }
        }
        let segments = seg.items(0x00620002)?;
        let count = u16::try_from(segments.len()).map_err(|_| Error::Size)?;
        let mut declared = HashSet::new();
        for segment in segments {
            let n = segment.number(0x00620004)?;
            if !(1..=count).contains(&n) || !declared.insert(n) {
                return Err(Error::Malformed);
            }
        }
        let [w, h, n] = crate::dimensions(&seg, true)?;
        let frames = seg.items(0x52009230)?;
        if w == 0 || h == 0 || n == 0 || frames.len() != n {
            return Err(Error::Malformed);
        }
        let plane = w * h;
        let bits = plane.checked_mul(n).ok_or(Error::Size)?;
        let pixels = seg.bytes(0x7fe00010, b"OB")?;
        if pixels.len() != bits.div_ceil(16) * 2 {
            return Err(Error::Pixels);
        }
        let mut numbers = Vec::with_capacity(n);
        for frame in frames {
            let number = frame.one(0x0062000a)?.number(0x0062000b)?;
            if !declared.contains(&number) {
                return Err(Error::Malformed);
            }
            numbers.push(number);
        }
        Ok(Self {
            data: seg,
            count,
            numbers,
            plane,
            pixels,
        })
    }
}

fn matches_grid<const N: usize>(values: [f64; N], expected: [f64; N]) -> bool {
    values.into_iter().zip(expected).all(|(a, b)| close(a, b))
}

fn decode(source: Source, binary: BinarySeg<'_>, segment: u16) -> Result<Volume> {
    let BinarySeg {
        data: seg,
        numbers,
        plane,
        pixels,
        ..
    } = binary;
    let Source {
        volume: mut mask,
        slices,
    } = source;
    let first = &slices[0];
    let [w, h, _] = mask.shape();
    let [study, series, reference] = &first.series;
    let refs = seg.one(0x00081115)?;
    if seg.uid(0x0020000d)? != study
        || seg.uid(0x00200052)? != reference
        || refs.uid(0x0020000e)? != series
    {
        return Err(Error::SegReference);
    }
    let class = if first.frame.is_some() {
        ENHANCED
    } else {
        CLASSIC
    };
    let instances: HashSet<_> = slices.iter().map(|s| s.instance.as_str()).collect();
    let mut listed = HashSet::new();
    for item in refs.items(0x0008114a)? {
        let uid = item.uid(0x00081155)?;
        if item.uid(0x00081150)? != class || !instances.contains(uid) || !listed.insert(uid) {
            return Err(Error::SegReference);
        }
    }
    let shared = seg.one(0x52009229)?;
    let measures = shared.one(0x00289110)?;
    let orientation = shared.one(0x00209116)?.decimals::<6>(0x00200037)?;
    let [x, y, z] = first.x;
    let [a, b, c] = first.y;
    let [thickness] = measures.decimals(0x00180050)?;
    if usize::from(seg.number(0x00280010)?) != h
        || usize::from(seg.number(0x00280011)?) != w
        || !matches_grid(orientation, [x, y, z, a, b, c])
        || !matches_grid(
            measures.decimals(0x00280030)?,
            [first.spacing[1], first.spacing[0]],
        )
        || thickness <= 0.
        || slices
            .iter()
            .any(|s| s.thickness.is_none_or(|t| !close(t, thickness)))
    {
        return Err(Error::Geometry);
    }
    // A shared and per-frame value for the same functional group is ambiguous.
    if [0x00089124, 0x00209113, 0x0062000a]
        .iter()
        .any(|&tag| shared.has(tag))
    {
        return Err(Error::Unsupported);
    }
    let frames = seg.items(0x52009230)?;
    // Reuse the CT allocation. Each segment may claim a source plane once.
    mask.voxels_mut().fill(0.);
    let destinations: HashMap<_, _> = slices
        .iter()
        .enumerate()
        .map(|(z, s)| ((s.instance.as_str(), s.frame), z))
        .collect();
    let mut seen = HashSet::new();
    for (i, (frame, id)) in frames.iter().zip(numbers).enumerate() {
        if frame.has(0x00209116) || frame.has(0x00289110) {
            return Err(Error::Unsupported);
        }
        let image = frame.one(0x00089124)?.one(0x00082112)?;
        let uid = image.uid(0x00081155)?;
        if !listed.contains(uid)
            || image.uid(0x00081150)? != class
            || image.text(0x0028135a, b"CS")? != "YES"
        {
            return Err(Error::SegReference);
        }
        let number = if image.has(0x00081160) {
            Some(
                image
                    .text(0x00081160, b"IS")?
                    .parse::<usize>()
                    .map_err(|_| Error::SegReference)?,
            )
        } else {
            None
        };
        let &z = destinations
            .get(&(uid, number))
            .ok_or(Error::SegReference)?;
        if !seen.insert((id, z)) {
            return Err(Error::SegReference);
        }
        let position = frame.one(0x00209113)?.decimals(0x00200032)?;
        if !matches_grid(position, slices[z].position) {
            return Err(Error::Geometry);
        }
        if id != segment {
            continue;
        }
        // Native 1-bit frames share a continuous bit stream, even at odd widths.
        let output = &mut mask.voxels_mut()[z * plane..(z + 1) * plane];
        for (j, voxel) in output.iter_mut().enumerate() {
            let bit = i * plane + j;
            *voxel = f32::from((pixels[bit / 8] >> (bit % 8)) & 1);
        }
    }
    if !mask.voxels().contains(&1.) {
        return Err(Error::Mask);
    }
    Ok(mask)
}
