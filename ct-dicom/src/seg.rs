//! One-bit, source-referenced DICOM Segmentation Storage.
mod read;
use super::write::{Writer, tag, uid};
use super::{CLASSIC, ENHANCED, Error, Result, SeriesSelector, Slice, Source};
use ct_core::Volume;
pub use read::{SegmentInfo, list_segments, read_seg, read_segment};
use std::{collections::BTreeSet, io::Write, path::Path};
use time::OffsetDateTime;

const SEG: &str = "1.2.840.10008.5.1.4.1.1.66.4";
fn reference(s: &Slice) -> Writer {
    let mut r = Writer::default();
    r.text(
        0x00081150,
        "UI",
        if s.frame.is_some() { ENHANCED } else { CLASSIC },
    );
    r.text(0x00081155, "UI", &s.instance);
    r
}
fn frame(s: &Slice, index: usize, segment: u16) -> Writer {
    let mut f = Writer::default();
    f.one(0x00089124, |derivation| {
        let mut image = reference(s);
        if let Some(n) = s.frame {
            image.text(0x00081160, "IS", &n.to_string());
        }
        image.text(0x0028135a, "CS", "YES");
        image.code(
            0x0040a170,
            "DCM",
            "121322",
            "Source Image for Image Processing Operation",
        );
        derivation.seq(0x00082112, [image]);
        derivation.code(0x00089215, "DCM", "113076", "Segmentation");
    });
    f.one(0x00209111, |content| {
        let values = [u32::from(segment), index as u32 + 1].map(u32::to_le_bytes);
        content.field(0x00209157, "UL", values.as_flattened());
    });
    f.one(0x00209113, |p| p.ds(0x00200032, &s.position));
    f.one(0x0062000a, |id| id.us(0x0062000b, segment));
    f
}

fn encode(source: &Source, masks: &[Volume], algorithm: &str) -> Result<Vec<u8>> {
    if masks.is_empty() {
        return Err(Error::Mask);
    }
    let [w, h, depth] = source.volume.shape();
    let n = depth
        .checked_mul(masks.len())
        .filter(|&n| n <= 32767)
        .ok_or(Error::Size)?;
    let total = ct_core::voxel_count([w, h, n]).map_err(|_| Error::Size)?;
    let count = masks.len() as u16;
    if source.slices.iter().any(|s| s.lossy) {
        return Err(Error::Unsupported);
    }
    // Segment boundaries, like frame boundaries, may split a byte.
    let mut bits = vec![0u8; total.div_ceil(8)];
    for (k, mask) in masks.iter().enumerate() {
        if mask.shape() != source.volume.shape()
            || mask.geometry != source.volume.geometry
            || !mask.voxels().contains(&1.)
        {
            return Err(Error::Mask);
        }
        let start = k * mask.voxels().len();
        for (i, &value) in mask.voxels().iter().enumerate() {
            if value == 1. {
                let bit = start + i;
                bits[bit / 8] |= 1 << (bit % 8);
            } else if value != 0. {
                return Err(Error::Mask);
            }
        }
    }
    let algorithm = algorithm.trim();
    if algorithm.is_empty()
        || algorithm.len() > 64
        || !algorithm
            .bytes()
            .all(|c| (32..=126).contains(&c) && c != b'\\')
    {
        return Err(Error::Algorithm);
    }
    let first = &source.slices[0];
    // Pixel Measures is shared, so never substitute slice spacing for
    // thickness or propagate a single value to frames with different values.
    let thickness = first.thickness.filter(|v| *v > 0.).ok_or(Error::Geometry)?;
    if source.slices.iter().any(|s| s.thickness != Some(thickness)) {
        return Err(Error::Geometry);
    }
    let [study, series, reference_frame] = &first.series;
    let instance = uid()?;
    let mut out = Writer::part10(SEG, &instance);
    let now = OffsetDateTime::now_utc();
    out.text(0x00080008, "CS", "DERIVED\\PRIMARY");
    out.text(0x00080016, "UI", SEG);
    out.text(0x00080018, "UI", &instance);
    if source.slices.iter().any(|s| s.synthetic) {
        out.text(0x0008001c, "CS", "YES");
    }
    out.text(0x00080020, "DA", "");
    out.text(
        0x00080023,
        "DA",
        &format!("{:04}{:02}{:02}", now.year(), now.month() as u8, now.day()),
    );
    out.text(0x00080030, "TM", "");
    out.text(
        0x00080033,
        "TM",
        &format!("{:02}{:02}{:02}", now.hour(), now.minute(), now.second()),
    );
    out.text(0x00080050, "SH", "");
    out.text(0x00080060, "CS", "SEG");
    out.text(0x00080070, "LO", "CT Rust");
    out.text(0x00080090, "PN", "");
    out.text(0x00080201, "SH", "+0000");
    out.text(0x00081090, "LO", "ct-dicom");
    out.one(0x00081115, |item| {
        let mut seen = BTreeSet::new();
        item.seq(
            0x0008114a,
            source
                .slices
                .iter()
                .filter(|s| seen.insert(&s.instance))
                .map(reference),
        );
        item.text(0x0020000e, "UI", series);
    });
    for (t, vr) in [
        (0x00100010, "PN"),
        (0x00100020, "LO"),
        (0x00100030, "DA"),
        (0x00100040, "CS"),
    ] {
        out.text(t, vr, "");
    }
    out.text(0x00181000, "LO", "CT-RUST");
    out.text(0x00181020, "LO", env!("CARGO_PKG_VERSION"));
    out.text(0x0020000d, "UI", study);
    out.text(0x0020000e, "UI", &uid()?);
    out.text(0x00200010, "SH", "");
    out.text(0x00200011, "IS", "900");
    out.text(0x00200013, "IS", "1");
    out.text(0x00200052, "UI", reference_frame);
    out.text(0x00201040, "LO", "");
    let dimension = uid()?;
    out.one(0x00209221, |item| item.text(0x00209164, "UI", &dimension));
    out.seq(
        0x00209222,
        [(0x0062000b, 0x0062000a), (0x00200032, 0x00209113)].map(|(pointer, group)| {
            let mut item = Writer::default();
            item.text(0x00209164, "UI", &dimension);
            item.field(0x00209165, "AT", &tag(pointer));
            item.field(0x00209167, "AT", &tag(group));
            item
        }),
    );
    out.us(0x00280002, 1);
    out.text(0x00280004, "CS", "MONOCHROME2");
    out.text(0x00280008, "IS", &n.to_string());
    out.us(0x00280010, h as u16);
    out.us(0x00280011, w as u16);
    for (t, value) in [
        (0x00280100, 1),
        (0x00280101, 1),
        (0x00280102, 0),
        (0x00280103, 0),
    ] {
        out.us(t, value);
    }
    out.text(0x00282110, "CS", "00");
    out.text(0x00620001, "CS", "BINARY");
    out.seq(
        0x00620002,
        (1..=count).map(|number| {
            let mut item = Writer::default();
            item.code(0x00620003, "99CTRUST", "REGION", "Region of interest");
            item.us(0x00620004, number);
            if count == 1 {
                item.text(0x00620005, "LO", "Binary mask");
            } else {
                item.text(0x00620005, "LO", &format!("Binary mask {number}"));
            }
            if algorithm == "manual" {
                item.text(0x00620008, "CS", "MANUAL");
            } else {
                item.text(0x00620008, "CS", "AUTOMATIC");
                item.text(0x00620009, "LO", algorithm);
            }
            item.code(0x0062000f, "99CTRUST", "MASK", "Binary mask");
            item
        }),
    );
    out.text(0x00700080, "CS", "MASK");
    out.text(0x00700081, "LO", "");
    out.text(0x00700084, "PN", "");
    out.one(0x52009229, |shared| {
        shared.one(0x00209116, |item| {
            item.ds(0x00200037, &[first.x, first.y].concat())
        });
        shared.one(0x00289110, |item| {
            item.ds(0x00180050, &[thickness]);
            item.ds(0x00280030, &[first.spacing[1], first.spacing[0]]);
        });
    });
    out.seq(
        0x52009230,
        (1..=count).flat_map(|number| {
            source
                .slices
                .iter()
                .enumerate()
                .map(move |(i, s)| frame(s, i, number))
        }),
    );
    out.field(0x7fe00010, "OB", &bits);
    Ok(out.0)
}

/// Export a binary mask in the original source grid. Supply "manual" for
/// manual segmentation or the generating algorithm name for automatic masks.
/// Output contains source references and is not anonymous. Verify provenance.
pub fn write_seg(
    source: impl AsRef<Path>,
    mask: &Volume,
    output: impl AsRef<Path>,
    algorithm: &str,
) -> Result<()> {
    SeriesSelector::Strict.write_seg(source, mask, output, algorithm)
}

/// Export nonempty binary masks on one CT grid. Input order sets Segment
/// Numbers starting at one. Masks may overlap and share the algorithm name.
/// Output retains linkable source identifiers. Verify provenance first.
pub fn write_segments(
    source: impl AsRef<Path>,
    masks: &[Volume],
    output: impl AsRef<Path>,
    algorithm: &str,
) -> Result<()> {
    crate::SeriesReader::default().write_segments(source, masks, output, algorithm)
}

impl SeriesSelector<'_> {
    /// Export a binary mask referencing only the selected CT series.
    /// As with [write_seg], verify provenance before exporting.
    pub fn write_seg(
        self,
        source: impl AsRef<Path>,
        mask: &Volume,
        output: impl AsRef<Path>,
        algorithm: &str,
    ) -> Result<()> {
        self.reader(false)
            .write_seg(source, mask, output, algorithm)
    }
}

impl crate::SeriesReader<'_> {
    /// Export a mask using this reader's series and traversal settings.
    pub fn write_seg(
        self,
        source: impl AsRef<Path>,
        mask: &Volume,
        output: impl AsRef<Path>,
        algorithm: &str,
    ) -> Result<()> {
        self.write_segments(source, std::slice::from_ref(mask), output, algorithm)
    }

    /// Export multiple masks with this reader's CT selection. See [write_segments].
    pub fn write_segments(
        self,
        source: impl AsRef<Path>,
        masks: &[Volume],
        output: impl AsRef<Path>,
        algorithm: &str,
    ) -> Result<()> {
        let source = self.load(source.as_ref())?;
        let data = encode(&source, masks, algorithm)?;
        // Check the same nested metadata budget enforced on import before
        // publishing a potentially large set of frame references.
        crate::Dataset::parse(&data)?;
        let path = output.as_ref();
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let mut temp = tempfile::NamedTempFile::new_in(parent)?;
        temp.write_all(&data)?;
        temp.flush()?;
        temp.persist_noclobber(path).map_err(|e| {
            if e.error.kind() == std::io::ErrorKind::AlreadyExists {
                Error::Exists
            } else {
                Error::Io
            }
        })?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dataset::Dataset;

    #[test]
    fn sorted_frames_reference_original_numbers_and_pack_across_boundaries() {
        let slices = [2, 3, 1]
            .into_iter()
            .enumerate()
            .map(|(i, n)| Slice {
                series: ["2.25.1", "2.25.2", "2.25.3"].map(str::to_string),
                instance: "2.25.4".into(),
                frame: Some(n),
                lossy: false,
                synthetic: false,
                shape: [3, 1],
                position: [0., 0., i as f64],
                x: [1., 0., 0.],
                y: [0., 1., 0.],
                spacing: [1., 1.],
                thickness: Some(1.),
                pixels: vec![0.; 3],
            })
            .collect();
        let mut source = crate::stack(slices).unwrap();
        let mut mask = source.volume.clone();
        mask.voxels_mut()
            .copy_from_slice(&[1., 0., 1., 0., 1., 0., 1., 0., 1.]);
        let bytes = encode(&source, std::slice::from_ref(&mask), "threshold").unwrap();
        let (d, _) = Dataset::parse(&bytes).unwrap();
        assert_eq!(d.uid(0x00080016).unwrap(), SEG);
        assert_eq!(d.bytes(0x7fe00010, b"OB").unwrap(), [0x55, 1]);
        assert_eq!(
            d.one(0x00081115).unwrap().items(0x0008114a).unwrap().len(),
            1
        );
        let frames = d.items(0x52009230).unwrap();
        assert_eq!(frames.len(), 3);
        for (frame, n) in frames.iter().zip(["2", "3", "1"]) {
            let image = frame.one(0x00089124).unwrap().one(0x00082112).unwrap();
            assert_eq!(image.uid(0x00081155).unwrap(), "2.25.4");
            assert_eq!(image.text(0x00081160, b"IS").unwrap(), n);
        }
        for thickness in [None, Some(0.), Some(2.)] {
            source.slices[1].thickness = thickness;
            assert_eq!(
                encode(&source, std::slice::from_ref(&mask), "manual"),
                Err(Error::Geometry)
            );
        }
    }
}
