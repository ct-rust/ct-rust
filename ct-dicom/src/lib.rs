//! Import one regular volume from classic or Enhanced CT DICOM files.
//! Read and write binary masks with references to the original DICOM frames.
//! With the `fake` feature, generate a synthetic classic CT series and DICOMDIR.
//! See the crate README for the exact subset and rejection rules.
mod dataset;
mod media;
#[cfg(feature = "fake")]
mod phantom;
#[cfg(feature = "fake")]
pub use phantom::write_phantom;
mod pixels;
mod seg;
mod series;
mod write;
use ct_core::{Geometry, Volume, voxel_count};
use dataset::{Dataset, Syntax};
pub use seg::{SegmentInfo, list_segments, read_seg, read_segment, write_seg, write_segments};
pub use series::{SeriesInfo, SeriesReader, SeriesSelector, list_series, list_series_recursive};
use std::{collections::HashSet, fmt, fs, io::Read, path::Path};

pub type Result<T> = std::result::Result<T, Error>;

/// Errors deliberately omit filenames, identifiers and attribute values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Io,
    Empty,
    Malformed,
    Missing,
    Unsupported,
    Size,
    Series,
    SeriesNotFound,
    AmbiguousSeries,
    Directory,
    DirectoryInput,
    SegReference,
    SegmentRequired,
    SegmentNotFound,
    Geometry,
    Pixels,
    Mask,
    Algorithm,
    Exists,
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Io => "cannot read or write DICOM file",
            Self::Mask => "expected a nonempty binary mask on the exact source CT grid",
            Self::Algorithm => "provide manual or a printable ASCII algorithm name of 1 to 64 bytes without backslashes",
            Self::Exists => "output already exists",
            Self::Empty => "no DICOM slices found",
            Self::Malformed => "invalid or truncated DICOM file",
            Self::Missing => "required DICOM attribute missing or empty",
            Self::Unsupported => "unsupported DICOM encoding or image type",
            Self::SegReference => "SEG references do not match the supplied CT series or repeat a source frame",
            Self::SegmentRequired => "multiple binary segments, use --segment-number N to choose one",
            Self::SegmentNotFound => "no such segment number in this SEG",
            Self::Size => "DICOM file or series outside supported size limits",
            Self::Series => "mixed series, inconsistent frame of reference or duplicate instance",
            Self::SeriesNotFound => "no matching CT series or member instance in the source",
            Self::AmbiguousSeries => "multiple CT series share that series number, select a member file instead",
            Self::Directory => "invalid DICOMDIR records, file IDs or CT references",
            Self::DirectoryInput => "supply DICOMDIR directly or choose a directory containing only DICOM instances",
            Self::Geometry => "inconsistent, duplicate or irregular DICOM slice geometry",
            Self::Pixels => "invalid DICOM pixel encoding or rescale parameters",
        })
    }
}
impl std::error::Error for Error {}
impl From<std::io::Error> for Error {
    fn from(_: std::io::Error) -> Self {
        Self::Io
    }
}

type Point = [f64; 3];
fn dot(a: Point, b: Point) -> f64 {
    a.into_iter().zip(b).map(|(x, y)| x * y).sum()
}
fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-5
}

struct Slice {
    series: [String; 3],
    instance: String,
    frame: Option<usize>,
    lossy: bool,
    synthetic: bool,
    shape: [usize; 2],
    position: Point,
    x: Point,
    y: Point,
    spacing: [f64; 2],
    thickness: Option<f64>,
    pixels: Vec<f32>,
}

const CLASSIC: &str = "1.2.840.10008.5.1.4.1.1.2";
const ENHANCED: &str = "1.2.840.10008.5.1.4.1.1.2.1";

/// A functional group belongs to either the shared item or a frame, never both.
fn group<'a, 'b>(
    shared: &'b Dataset<'a>,
    frame: &'b Dataset<'a>,
    tag: u32,
) -> Result<&'b Dataset<'a>> {
    match (shared.has(tag), frame.has(tag)) {
        (true, false) => shared.one(tag),
        (false, true) => frame.one(tag),
        (true, true) => Err(Error::Malformed),
        _ => Err(Error::Missing),
    }
}

fn dimensions(d: &Dataset<'_>, enhanced: bool) -> Result<[usize; 3]> {
    let [w, h] = [d.number(0x00280011)?, d.number(0x00280010)?].map(usize::from);
    let count = if enhanced || d.has(0x00280008) {
        d.text(0x00280008, b"IS")?
            .parse::<usize>()
            .map_err(|_| Error::Malformed)?
    } else {
        1
    };
    if !enhanced && (count != 1 || d.has(0x52009229) || d.has(0x52009230)) {
        return Err(Error::Unsupported);
    }
    Ok([w, h, count])
}

fn decode(d: Dataset<'_>, syntax: Syntax, remaining: usize) -> Result<Vec<Slice>> {
    let class = d.uid(0x00080016)?;
    let enhanced = class == ENHANCED;
    if !matches!(class, CLASSIC | ENHANCED)
        || d.uid(0x00020002)? != class
        || d.text(0x00080060, b"CS")? != "CT"
        || d.number(0x00280002)? != 1
        || d.text(0x00280004, b"CS")? != "MONOCHROME2"
        || (d.has(0x00102210) && d.text(0x00102210, b"CS")? != "BIPED")
        || (d.has(0x00189361) && d.text(0x00189361, b"CS")? != "NO")
        || d.has(0x00280120)
        || d.has(0x00280121)
        || d.has(0x00283000)
        || d.has(0x00209161)
    {
        return Err(Error::Unsupported);
    }
    let image_type = d.text(0x00080008, b"CS")?;
    let kind = image_type.split('\\').nth(2).ok_or(Error::Missing)?.trim();
    if kind.is_empty() || kind == "LOCALIZER" {
        return Err(Error::Unsupported);
    }
    let instance = d.uid(0x00080018)?;
    if d.uid(0x00020003)? != instance {
        return Err(Error::Series);
    }
    let series = [d.uid(0x0020000D)?, d.uid(0x0020000E)?, d.uid(0x00200052)?].map(str::to_owned);
    let [w, h, count] = dimensions(&d, enhanced)?;
    let n = voxel_count([w, h, count]).map_err(|_| Error::Size)?;
    if n > remaining {
        return Err(Error::Size);
    }
    let mut frames = pixels::Frames::new(&d, syntax, [w, h], count)?;
    let (shared, per_frame) = if enhanced {
        let items = d.items(0x52009230)?;
        if items.len() != count {
            return Err(Error::Malformed);
        }
        (d.one(0x52009229)?, items)
    } else {
        (&d, std::slice::from_ref(&d))
    };
    let synthetic = match d.text(0x0008001c, b"CS") {
        Ok(value) => value == "YES",
        Err(Error::Missing) => false,
        Err(err) => return Err(err),
    };
    let mut slices = Vec::with_capacity(count);
    for (index, frame) in per_frame.iter().enumerate() {
        let (orient, origin, measures, transform) = if enhanced {
            if shared.has(0x00189329) || frame.has(0x00189329) {
                let ty = group(shared, frame, 0x00189329)?.text(0x00089007, b"CS")?;
                if ty
                    .split('\\')
                    .nth(2)
                    .is_none_or(|v| v.trim() == "LOCALIZER")
                {
                    return Err(Error::Unsupported);
                }
            }
            (
                group(shared, frame, 0x00209116)?,
                group(shared, frame, 0x00209113)?,
                group(shared, frame, 0x00289110)?,
                group(shared, frame, 0x00289145)?,
            )
        } else {
            (&d, &d, &d, &d)
        };
        let hu = if enhanced || transform.has(0x00281054) {
            transform.text(0x00281054, b"LO")? == "HU"
        } else {
            image_type.split('\\').next() == Some("ORIGINAL")
        };
        if !hu {
            return Err(Error::Unsupported);
        }
        let [a, b, c, d1, e, f] = orient.decimals(0x00200037)?;
        let (x, y) = ([a, b, c], [d1, e, f]);
        let [row, col] = measures.decimals(0x00280030)?;
        if !close(dot(x, x), 1.)
            || !close(dot(y, y), 1.)
            || !close(dot(x, y), 0.)
            || row <= 0.
            || col <= 0.
        {
            return Err(Error::Geometry);
        }
        let position = origin.decimals(0x00200032)?;
        let thickness =
            if measures.has(0x00180050) && !measures.bytes(0x00180050, b"DS")?.is_empty() {
                Some(measures.decimals::<1>(0x00180050)?[0])
            } else {
                None
            };
        let [slope] = transform.decimals(0x00281053)?;
        let [intercept] = transform.decimals(0x00281052)?;
        let pixels = frames.decode_next(slope, intercept)?;
        slices.push(Slice {
            series: series.clone(),
            instance: instance.to_owned(),
            frame: enhanced.then_some(index + 1),
            synthetic,
            lossy: (d.has(0x00282110) && d.text(0x00282110, b"CS")? != "00")
                || d.has(0x00282112)
                || d.has(0x00282114),
            shape: [w, h],
            position,
            x,
            y,
            spacing: [col, row],
            thickness,
            pixels,
        });
    }
    Ok(slices)
}

struct Source {
    volume: Volume,
    slices: Vec<Slice>,
}

fn stack(mut slices: Vec<Slice>) -> Result<Source> {
    let first = slices.first().ok_or(Error::Empty)?;
    let [w, h] = first.shape;
    let shape = [w, h, slices.len()];
    let count = voxel_count(shape).map_err(|_| Error::Size)?;
    let [a, b, c] = first.x;
    let [d, e, f] = first.y;
    let normal = [b * f - c * e, c * d - a * f, a * e - b * d];
    // Normalize rounded direction cosines before projecting long stacks.
    let norm = dot(normal, normal).sqrt();
    let normal = normal.map(|v| v / norm);
    let mut seen = HashSet::new();
    for s in &slices {
        if s.series != first.series
            || s.frame.is_some() != first.frame.is_some()
            || !seen.insert((&s.instance, s.frame))
        {
            return Err(Error::Series);
        }
        if s.shape != first.shape
            || s.spacing != first.spacing
            || !(0..3).all(|i| close(s.x[i], first.x[i]) && close(s.y[i], first.y[i]))
        {
            return Err(Error::Geometry);
        }
    }
    slices.sort_by(|a, b| dot(a.position, normal).total_cmp(&dot(b.position, normal)));
    let base = &slices[0];
    let origin = base.position;
    let dz = if slices.len() == 1 {
        base.thickness.ok_or(Error::Geometry)?
    } else {
        (dot(slices[slices.len() - 1].position, normal) - dot(origin, normal))
            / (slices.len() - 1) as f64
    };
    if !dz.is_finite() || dz <= 0. {
        return Err(Error::Geometry);
    }
    // Keep the complete displacement in the sform, including linear gantry shear.
    let step: Point = if slices.len() == 1 {
        normal.map(|v| v * dz)
    } else {
        let last = slices[slices.len() - 1].position;
        std::array::from_fn(|i| (last[i] - origin[i]) / (slices.len() - 1) as f64)
    };
    let tolerance = 0.01_f64.min(dz * 0.01);
    for (k, s) in slices.iter().enumerate() {
        for i in 0..3 {
            let expected = origin[i] + step[i] * k as f64;
            if !expected.is_finite() || (expected - s.position[i]).abs() > tolerance {
                return Err(Error::Geometry);
            }
        }
    }
    let [dx, dy] = base.spacing;
    let spacing = [dx as f32, dy as f32, dot(step, step).sqrt() as f32];
    let mut affine = [[0.; 4]; 3];
    // DICOM LPS to NIfTI RAS. Keep voxel memory order unchanged.
    for (i, sign) in [-1., -1., 1.].into_iter().enumerate() {
        affine[i] = [base.x[i] * dx, base.y[i] * dy, step[i], origin[i]].map(|v| (sign * v) as f32);
    }
    if spacing.iter().any(|s| !s.is_finite() || *s <= 0.)
        || !affine.iter().flatten().all(|v| v.is_finite())
    {
        return Err(Error::Geometry);
    }
    let mut values = Vec::with_capacity(count);
    for s in &mut slices {
        values.extend(std::mem::take(&mut s.pixels));
    }
    let mut volume = Volume::new(shape, values).map_err(|_| Error::Size)?;
    volume.geometry = Geometry {
        spacing,
        affine,
        sform_code: 1,
        ..Geometry::default()
    };
    Ok(Source { volume, slices })
}

/// Read one CT file, a DICOMDIR index, or one series directory.
/// Filenames and instance numbers never determine ordering.
pub fn read(path: impl AsRef<Path>) -> Result<Volume> {
    SeriesSelector::Strict.read(path)
}

fn read_file(path: &Path) -> Result<Vec<u8>> {
    const MAX_BYTES: u64 = 320 * 1024 * 1024;
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(Error::Size);
    }
    Ok(bytes)
}
