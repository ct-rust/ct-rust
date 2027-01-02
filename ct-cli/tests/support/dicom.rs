//! Standalone encoder for synthetic DICOM test vectors.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Syntax {
    Explicit,
    Implicit,
    Rle,
    Jpeg,
    JpegLs(u8, bool),
    Jpeg2000(u8, bool),
}
use Syntax::*;

pub const CLASSIC: &str = "1.2.840.10008.5.1.4.1.1.2";
pub const ENHANCED: &str = "1.2.840.10008.5.1.4.1.1.2.1";

// 5 x 3 unsigned ramp 0..14 encoded with libjpeg-turbo lossless predictor 1.
const RAMP: &str = concat!(
    "ffd8ffe000104a46494600010100000100010000ffc3000b100003000501011100",
    "ffc400160001010100000000000000000000000000010310ffda0008010100010000cab555aaafffd9"
);

fn header(tag: u32, n: u32) -> Vec<u8> {
    [tag.rotate_left(16).to_le_bytes(), n.to_le_bytes()].concat()
}
pub fn item(b: &[u8]) -> Vec<u8> {
    let mut v = header(0xfffee000, b.len() as u32);
    v.extend(b);
    v
}
impl Syntax {
    fn field(self, tag: u32, vr: &str, bytes: impl AsRef<[u8]>) -> Vec<u8> {
        let bytes = bytes.as_ref();
        let len = bytes.len().next_multiple_of(2) as u32;
        let mut v = tag.rotate_left(16).to_le_bytes().to_vec();
        if self == Implicit && tag >> 16 != 2 {
            v.extend(len.to_le_bytes());
        } else {
            v.extend(vr.as_bytes());
            if matches!(vr, "SQ" | "OB" | "OW" | "OV") {
                v.extend([0, 0]);
                v.extend(len.to_le_bytes());
            } else {
                v.extend((len as u16).to_le_bytes());
            }
        }
        v.extend(bytes);
        if v.len() % 2 != 0 {
            v.push(if vr == "UI" { 0 } else { b' ' });
        }
        v
    }
    fn seq(self, tag: u32, items: impl IntoIterator<Item = Vec<u8>>) -> Vec<u8> {
        // Exercise both indefinite sequences/items and defined lengths.
        if self == Explicit {
            let mut v = self.field(tag, "SQ", []);
            v[8..].fill(255);
            for bytes in items {
                v.extend(header(0xfffee000, u32::MAX));
                v.extend(bytes);
                v.extend(header(0xfffee00d, 0));
            }
            v.extend(header(0xfffee0dd, 0));
            v
        } else {
            self.field(
                tag,
                "SQ",
                items.into_iter().flat_map(|b| item(&b)).collect::<Vec<_>>(),
            )
        }
    }
}
fn rle(pixels: &[u16], width: usize) -> Vec<u8> {
    let plane = |shift: u32| {
        let mut bytes = Vec::new();
        for row in pixels.chunks_exact(width) {
            let values: Vec<_> = row.iter().map(|n| (n >> shift) as u8).collect();
            if values.iter().all(|&v| v == values[0]) {
                bytes.extend([(257 - width) as u8, values[0]]);
            } else {
                bytes.push((width - 1) as u8);
                bytes.extend(values);
            }
        }
        if bytes.len() % 2 != 0 {
            bytes.push(0);
        }
        bytes
    };
    let high = plane(8);
    let mut bytes = vec![0; 64];
    bytes[0] = 2;
    bytes[4] = 64;
    bytes[8..12].copy_from_slice(&(64 + high.len() as u32).to_le_bytes());
    bytes.extend(high);
    bytes.extend(plane(0));
    bytes
}

pub enum Input {
    Classic(u16),
    Enhanced,
    Oblique(u16),
}

pub fn fixture(s: Syntax, input: Input, size: [u16; 2]) -> Vec<u8> {
    encoded(s, input, size, Table::Basic, false)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Table {
    Basic,
    Empty,
    Extended,
}

/// Use varying fragment sizes and a padded odd-length codestream. The first
/// split falls between fake EOI and SOI bytes inside a JPEG comment. The last
/// split separates the two bytes of the real EOI marker.
fn jpeg_frame(split: bool, z: u16) -> Vec<u8> {
    let mut data: Vec<_> = (0..RAMP.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&RAMP[i..i + 2], 16).unwrap())
        .collect();
    if split || z == 1 {
        data.splice(2..2, [0xff, 0xfe, 0, 7, 0xff, 0xd9, 0xff, 0xd8, 42]);
    }
    data
}

/// Repeated values, both sides of the sign bit, extrema and a ramp wrapping
/// at the stored precision. Distinct planes expose frame ordering mistakes.
pub fn sample(i: u32, z: u16, bits: u8) -> u16 {
    let sign = 1 << (bits - 1);
    let mask = u16::MAX >> (16 - bits);
    match i % 19 {
        0..=2 => 0,
        3 => sign - 1,
        4 => sign,
        5 => mask,
        _ => (i as u16).wrapping_add(z * 2000) & mask,
    }
}

// Use different implementations from the decoders in ct-dicom. Comments
// include false end markers to exercise fragment handling with no offsets.
fn lossless_frame(syntax: Syntax, pixels: &[u16], w: u32, h: u32, extra_markers: bool) -> Vec<u8> {
    match syntax {
        JpegLs(bits, _) => {
            let mut options = jpegls::EncodeOptions::default();
            options.precision = Some(bits);
            if extra_markers {
                options.restart_interval_rows = 2;
            }
            let mut data = Vec::new();
            jpegls::encode_image(pixels, w, h, 1, &options, &mut data).unwrap();
            if extra_markers {
                data.splice(2..2, [0xff, 0xe1, 0, 7, 0xff, 0xd9, 0xff, 0xd8, 42]);
            }
            data
        }
        Jpeg2000(bits, signed) => {
            let bytes: Vec<_> = pixels.iter().flat_map(|v| v.to_le_bytes()).collect();
            let options = j2k_native::EncodeOptions {
                reversible: true,
                use_mct: false,
                use_ht_block_coding: false,
                write_sop: extra_markers,
                write_eph: extra_markers,
                tile_size: (w == 32).then_some((16, 16)),
                num_decomposition_levels: if w < 10 { 1 } else { 2 },
                ..Default::default()
            };
            let mut data = j2k_native::encode(&bytes, w, h, 1, bits, signed, &options).unwrap();
            if extra_markers {
                let after_siz = 4 + usize::from(u16::from_be_bytes([data[4], data[5]]));
                data.splice(
                    after_siz..after_siz,
                    [0xff, 0x64, 0, 9, 0, 1, 0xff, 0xd9, 0xff, 0x4f, 42],
                );
            }
            data
        }
        _ => unreachable!(),
    }
}

pub fn encoded(s: Syntax, input: Input, [w, h]: [u16; 2], table: Table, split: bool) -> Vec<u8> {
    let enhanced = matches!(input, Input::Enhanced);
    let oblique = matches!(input, Input::Oblique(_));
    let k = match input {
        Input::Classic(k) | Input::Oblique(k) => k,
        Input::Enhanced => 0,
    };
    let order = if enhanced { vec![2, 0, 1] } else { vec![k] };
    let uid = format!("2.25.{}", 8000 + k);
    let sop = if enhanced { ENHANCED } else { CLASSIC };
    let ts = match s {
        Explicit => "1.2.840.10008.1.2.1",
        Implicit => "1.2.840.10008.1.2",
        Rle => "1.2.840.10008.1.2.5",
        Jpeg => "1.2.840.10008.1.2.4.70",
        JpegLs(..) => "1.2.840.10008.1.2.4.80",
        Jpeg2000(..) => "1.2.840.10008.1.2.4.90",
    };
    let meta = [
        s.field(0x20001, "OB", [0, 1]),
        s.field(0x20002, "UI", sop),
        s.field(0x20003, "UI", &uid),
        s.field(0x20010, "UI", ts),
        s.field(0x20012, "UI", "2.25.123456"),
    ]
    .concat();
    let mut out = vec![0; 128];
    out.extend(b"DICM");
    out.extend(s.field(0x20000, "UL", (meta.len() as u32).to_le_bytes()));
    out.extend(meta);
    for (t, vr, value) in [
        (0x80008, "CS", r"ORIGINAL\PRIMARY\AXIAL"),
        (0x80016, "UI", sop),
        (0x80018, "UI", &uid),
        (0x80060, "CS", "CT"),
        (0x100010, "PN", "NEVER^COPY"),
        (0x100020, "LO", "TEST-ID"),
    ] {
        out.extend(s.field(t, vr, value));
    }
    let thickness = s.field(0x180050, "DS", "2");
    if !enhanced {
        out.extend(&thickness);
    }
    out.extend(s.field(0x20000d, "UI", "2.25.40"));
    out.extend(s.field(0x20000e, "UI", "2.25.41"));
    out.extend(s.field(0x200013, "IS", (k + 1).to_string()));
    let position = |z: u16| {
        s.field(
            0x200032,
            "DS",
            if oblique {
                format!(r"{}\{}\30", 10 + 2 * z, 20. - 1.5 * f64::from(z))
            } else {
                format!(r"10\20\{}", z * 2)
            },
        )
    };
    let orient = s.field(
        0x200037,
        "DS",
        if oblique {
            r"0.6\0.8\0\0\0\1"
        } else {
            r"1\0\0\0\1\0"
        },
    );
    if !enhanced {
        out.extend(position(k));
        out.extend(&orient);
    }
    out.extend(s.field(0x200052, "UI", "2.25.42"));
    let us = |tag, n: u16| s.field(tag, "US", n.to_le_bytes());
    out.extend(us(0x280002, 1));
    out.extend(s.field(0x280004, "CS", "MONOCHROME2"));
    if enhanced {
        out.extend(s.field(0x280008, "IS", "3"));
    }
    out.extend(us(0x280010, h));
    out.extend(us(0x280011, w));
    let spacing = s.field(0x280030, "DS", if oblique { r"2\0.5" } else { r"1.5\0.5" });
    if !enhanced {
        out.extend(&spacing);
    }
    let (bits, signed) = match s {
        JpegLs(bits, signed) | Jpeg2000(bits, signed) => (bits, signed),
        _ => (16, false),
    };
    let stored = u16::from(bits);
    for (i, n) in [16, stored, stored - 1, u16::from(signed)]
        .into_iter()
        .enumerate()
    {
        out.extend(us(0x280100 + i as u32, n));
    }
    let transform = |z: u16| {
        [
            s.field(
                0x281052,
                "DS",
                if oblique {
                    -1024
                } else {
                    i32::from(z) * 10 - 100
                }
                .to_string(),
            ),
            s.field(
                0x281053,
                "DS",
                if oblique {
                    "0.5".to_owned()
                } else {
                    (z + 1).to_string()
                },
            ),
            s.field(0x281054, "LO", "HU"),
        ]
        .concat()
    };
    if enhanced {
        out.extend(
            s.seq(
                0x52009229,
                [[
                    s.seq(0x209116, [orient]),
                    s.seq(0x289110, [[thickness, spacing].concat()]),
                ]
                .concat()],
            ),
        );
        out.extend(s.seq(
            0x52009230,
            order.iter().map(|&z| {
                [
                    s.seq(0x209113, [position(z)]),
                    s.seq(0x289145, [transform(z)]),
                ]
                .concat()
            }),
        ));
    } else {
        out.extend(transform(0));
    }
    let mut payload = vec![];
    let mut offsets = vec![];
    let mut extended_offsets = vec![];
    let mut lengths = vec![];
    for z in order {
        let pixels: Vec<_> = (0..u32::from(w) * u32::from(h))
            .map(|i| match s {
                JpegLs(..) | Jpeg2000(..) => sample(i, z, bits),
                _ if oblique => (z * w * h + i as u16) * 1000,
                _ => z * 2000 + i as u16,
            })
            .collect();
        let mut frame = match s {
            Jpeg => jpeg_frame(split, z),
            JpegLs(..) | Jpeg2000(..) => {
                lossless_frame(s, &pixels, w.into(), h.into(), split || z == 1)
            }
            Rle => rle(&pixels, w.into()),
            _ => {
                payload.extend(pixels.iter().flat_map(|v| v.to_le_bytes()));
                continue;
            }
        };
        if table == Table::Basic {
            offsets.extend((payload.len() as u32).to_le_bytes());
        }
        if table == Table::Extended {
            extended_offsets.extend((payload.len() as u64).to_le_bytes());
            lengths.extend((frame.len() as u64).to_le_bytes());
        }
        if frame.len() % 2 == 1 {
            frame.push(0);
        }
        if split && matches!(s, JpegLs(..) | Jpeg2000(..)) {
            for part in frame.chunks(2) {
                payload.extend(item(part));
            }
        } else if split {
            let tail = frame.len() - 2;
            let mid = 20 + 2 * usize::from(z);
            payload.extend(item(&frame[..8]));
            payload.extend(item(&frame[8..mid]));
            if z == 2 {
                payload.extend(item(&frame[mid..40]));
                payload.extend(item(&frame[40..tail]));
            } else {
                payload.extend(item(&frame[mid..tail]));
            }
            payload.extend(item(&frame[tail..]));
        } else {
            payload.extend(item(&frame));
        }
    }
    if !matches!(s, Explicit | Implicit) {
        if table == Table::Extended {
            out.extend(s.field(0x7fe00001, "OV", extended_offsets));
            out.extend(s.field(0x7fe00002, "OV", lengths));
        }
        let mut v = s.field(0x7fe00010, "OB", []);
        v[8..].fill(255);
        out.extend(v);
        out.extend(item(&offsets));
        out.extend(payload);
        out.extend(header(0xfffee0dd, 0));
    } else {
        out.extend(s.field(0x7fe00010, "OW", payload));
    }
    out
}
