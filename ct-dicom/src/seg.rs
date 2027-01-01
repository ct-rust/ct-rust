//! Single-segment, one-bit, source-referenced DICOM Segmentation Storage.
use super::{CLASSIC, ENHANCED, Error, Result, Slice, Source, load};
use ct_core::Volume;
use std::{collections::BTreeSet, io::Write, path::Path};
use time::OffsetDateTime;

const SEG: &str = "1.2.840.10008.5.1.4.1.1.66.4";
const EXPLICIT: &str = "1.2.840.10008.1.2.1";

fn uid() -> Result<String> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).map_err(|_| Error::Io)?;
    // UUID v4 represented under the DICOM 2.25 root.
    bytes[6] = (bytes[6] & 15) | 0x40;
    bytes[8] = (bytes[8] & 63) | 0x80;
    Ok(format!("2.25.{}", u128::from_be_bytes(bytes)))
}

fn tag(t: u32) -> [u8; 4] {
    t.rotate_left(16).to_le_bytes()
}

/// All short VR values below are fixed strings, bounded UIDs, or validated LO.
/// Long values are bounded by the workspace voxel and slice limits.
#[derive(Default)]
struct Writer(Vec<u8>);
impl Writer {
    fn field(&mut self, t: u32, vr: &str, data: &[u8]) {
        self.0.extend(tag(t));
        self.0.extend(vr.as_bytes());
        let len = data.len().next_multiple_of(2);
        if matches!(vr, "OB" | "SQ") {
            self.0.extend([0; 2]);
            self.0.extend((len as u32).to_le_bytes());
        } else {
            self.0.extend((len as u16).to_le_bytes());
        }
        self.0.extend(data);
        if data.len() != len {
            self.0
                .push(if matches!(vr, "UI" | "OB") { 0 } else { b' ' });
        }
    }
    fn text(&mut self, t: u32, vr: &str, s: &str) {
        self.field(t, vr, s.as_bytes());
    }
    fn us(&mut self, t: u32, n: u16) {
        self.field(t, "US", &n.to_le_bytes());
    }
    fn seq(&mut self, t: u32, items: impl IntoIterator<Item = Writer>) {
        let mut bytes = Vec::new();
        for item in items {
            bytes.extend(tag(0xfffee000));
            bytes.extend((item.0.len() as u32).to_le_bytes());
            bytes.extend(item.0);
        }
        self.field(t, "SQ", &bytes);
    }
    fn one(&mut self, t: u32, build: impl FnOnce(&mut Self)) {
        let mut item = Self::default();
        build(&mut item);
        self.seq(t, [item]);
    }
    fn code(&mut self, t: u32, scheme: &str, value: &str, meaning: &str) {
        self.one(t, |item| {
            item.text(0x00080100, "SH", value);
            item.text(0x00080102, "SH", scheme);
            item.text(0x00080104, "LO", meaning);
        });
    }
    fn ds(&mut self, t: u32, values: &[f64]) {
        let fields: Vec<_> = values
            .iter()
            .map(|v| {
                let plain = v.to_string();
                if plain.len() <= 16 {
                    plain
                } else {
                    format!("{v:.9e}")
                }
            })
            .collect();
        self.text(t, "DS", &fields.join("\\"));
    }
}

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
fn frame(s: &Slice, index: usize) -> Writer {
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
        let values = [1u32, index as u32 + 1].map(u32::to_le_bytes);
        content.field(0x00209157, "UL", values.as_flattened());
    });
    f.one(0x00209113, |p| p.ds(0x00200032, &s.position));
    f.one(0x0062000a, |id| id.us(0x0062000b, 1));
    f
}

fn encode(source: &Source, mask: &Volume, algorithm: &str) -> Result<Vec<u8>> {
    if mask.shape() != source.volume.shape()
        || mask.geometry != source.volume.geometry
        || !mask.voxels().contains(&1.)
    {
        return Err(Error::Mask);
    }
    if source.slices.iter().any(|s| s.lossy) {
        return Err(Error::Unsupported);
    }
    // Native binary frames share a bitstream. Only the entire field is padded.
    let mut bits = vec![0u8; mask.voxels().len().div_ceil(8)];
    for (i, &value) in mask.voxels().iter().enumerate() {
        if value == 1. {
            bits[i / 8] |= 1 << (i % 8);
        } else if value != 0. {
            return Err(Error::Mask);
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
    let mut meta = Writer::default();
    meta.field(0x00020001, "OB", &[0, 1]);
    meta.text(0x00020002, "UI", SEG);
    meta.text(0x00020003, "UI", &instance);
    meta.text(0x00020010, "UI", EXPLICIT);
    meta.text(
        0x00020012,
        "UI",
        "2.25.232279087616301214553675138090434949883",
    );
    let mut out = Writer(vec![0; 128]);
    out.0.extend(b"DICM");
    out.field(0x00020000, "UL", &(meta.0.len() as u32).to_le_bytes());
    out.0.extend(meta.0);
    let now = OffsetDateTime::now_utc();
    out.text(0x00080008, "CS", "DERIVED\\PRIMARY");
    out.text(0x00080016, "UI", SEG);
    out.text(0x00080018, "UI", &instance);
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
    let [w, h, n] = mask.shape();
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
    out.one(0x00620002, |item| {
        item.code(0x00620003, "99CTRUST", "REGION", "Region of interest");
        item.us(0x00620004, 1);
        item.text(0x00620005, "LO", "Binary mask");
        if algorithm == "manual" {
            item.text(0x00620008, "CS", "MANUAL");
        } else {
            item.text(0x00620008, "CS", "AUTOMATIC");
            item.text(0x00620009, "LO", algorithm);
        }
        item.code(0x0062000f, "99CTRUST", "MASK", "Binary mask");
    });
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
        source.slices.iter().enumerate().map(|(i, s)| frame(s, i)),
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
    let source = load(source.as_ref())?;
    let data = encode(&source, mask, algorithm)?;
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
        let bytes = encode(&source, &mask, "threshold").unwrap();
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
            assert_eq!(encode(&source, &mask, "manual"), Err(Error::Geometry));
        }
    }
}
