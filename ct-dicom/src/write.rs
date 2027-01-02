//! Explicit VR Little Endian Part 10 encoding shared by SEG and phantom files.
use super::{Error, Result};
pub(super) const EXPLICIT: &str = "1.2.840.10008.1.2.1";

pub(super) fn uid() -> Result<String> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).map_err(|_| Error::Io)?;
    // UUID v4 represented under the DICOM 2.25 root.
    bytes[6] = (bytes[6] & 15) | 0x40;
    bytes[8] = (bytes[8] & 63) | 0x80;
    Ok(format!("2.25.{}", u128::from_be_bytes(bytes)))
}

pub(super) fn tag(t: u32) -> [u8; 4] {
    t.rotate_left(16).to_le_bytes()
}

/// All short VR values below are fixed strings, bounded UIDs, or validated LO.
/// Long values are bounded by the workspace voxel and slice limits.
#[derive(Default)]
pub(super) struct Writer(pub(super) Vec<u8>);
impl Writer {
    pub(super) fn header(&mut self, t: u32, vr: &str, len: usize) {
        self.0.extend(tag(t));
        self.0.extend(vr.as_bytes());
        if matches!(vr, "OB" | "OW" | "SQ") {
            self.0.extend([0; 2]);
            self.0.extend((len as u32).to_le_bytes());
        } else {
            self.0.extend((len as u16).to_le_bytes());
        }
    }
    pub(super) fn field(&mut self, t: u32, vr: &str, data: &[u8]) {
        let len = data.len().next_multiple_of(2);
        self.header(t, vr, len);
        self.0.extend(data);
        if data.len() != len {
            self.0.push(if matches!(vr, "UI" | "OB" | "OW") {
                0
            } else {
                b' '
            });
        }
    }
    pub(super) fn text(&mut self, t: u32, vr: &str, s: &str) {
        self.field(t, vr, s.as_bytes());
    }
    pub(super) fn us(&mut self, t: u32, n: u16) {
        self.field(t, "US", &n.to_le_bytes());
    }
    pub(super) fn seq(&mut self, t: u32, items: impl IntoIterator<Item = Writer>) {
        let mut bytes = Vec::new();
        for item in items {
            bytes.extend(tag(0xfffee000));
            bytes.extend((item.0.len() as u32).to_le_bytes());
            bytes.extend(item.0);
        }
        self.field(t, "SQ", &bytes);
    }
    pub(super) fn one(&mut self, t: u32, build: impl FnOnce(&mut Self)) {
        let mut item = Self::default();
        build(&mut item);
        self.seq(t, [item]);
    }
    pub(super) fn code(&mut self, t: u32, scheme: &str, value: &str, meaning: &str) {
        self.one(t, |item| {
            item.text(0x00080100, "SH", value);
            item.text(0x00080102, "SH", scheme);
            item.text(0x00080104, "LO", meaning);
        });
    }
    pub(super) fn ds(&mut self, t: u32, values: &[f64]) {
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

    pub(super) fn part10(class: &str, instance: &str) -> Self {
        let mut meta = Writer::default();
        meta.field(0x00020001, "OB", &[0, 1]);
        meta.text(0x00020002, "UI", class);
        meta.text(0x00020003, "UI", instance);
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
        out
    }
}
