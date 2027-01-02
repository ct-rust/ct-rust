//! Decode native and encapsulated pixels in the original DICOM frame order.
use crate::{
    Error, Result,
    dataset::{Dataset, Syntax},
};
use jpeg_decoder::{CodingProcess, Decoder, PixelFormat};
use std::io::{self, BufRead, Read};

mod lossless;

/// Feed only Item values to the JPEG decoder. The wire offset also counts
/// the eight-byte Item headers, as required by DICOM PS3.5 A.4.
struct Fragments<'a> {
    items: &'a [&'a [u8]],
    unread: &'a [u8],
    offset: u64,
}

impl<'a> Fragments<'a> {
    fn take_item(&mut self) -> Option<&'a [u8]> {
        let item = *self.items.split_off_first()?;
        self.offset += 8 + item.len() as u64;
        Some(item)
    }
}

impl BufRead for Fragments<'_> {
    fn fill_buf(&mut self) -> io::Result<&[u8]> {
        if self.unread.is_empty() {
            self.unread = self.take_item().unwrap_or_default();
        }
        Ok(self.unread)
    }

    fn consume(&mut self, n: usize) {
        self.unread = &self.unread[n..];
    }
}

impl Read for Fragments<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if !buf.is_empty() {
            self.fill_buf()?;
        }
        self.unread.read(buf)
    }
}

enum Source<'a> {
    Native(std::slice::ChunksExact<'a, u8>),
    Encapsulated {
        syntax: Syntax,
        stream: Fragments<'a>,
        offsets: Vec<u64>,
        lengths: Vec<u64>,
    },
}

impl<'a> Source<'a> {
    fn new(d: &'a Dataset<'a>, syntax: Syntax, size: usize, count: usize) -> Result<Self> {
        let extended = d.has(0x7fe00001) || d.has(0x7fe00002);
        if matches!(syntax, Syntax::Implicit | Syntax::Explicit) {
            let raw = d.bytes(0x7fe00010, b"OW")?;
            if extended || raw.len() != size * count {
                return Err(Error::Pixels);
            }
            return Ok(Self::Native(raw.chunks_exact(size)));
        }
        let (&basic, items) = d.fragments.split_first().ok_or(Error::Pixels)?;
        if items.len() < count || ((extended || syntax == Syntax::Rle) && items.len() != count) {
            return Err(Error::Pixels);
        }
        let (offsets, lengths) = if extended {
            if !basic.is_empty() {
                return Err(Error::Pixels);
            }
            let table = |tag| -> Result<Vec<u64>> {
                let bytes = d.bytes(tag, b"OV")?;
                if bytes.len() != 8 * count {
                    return Err(Error::Pixels);
                }
                Ok(bytes
                    .as_chunks::<8>()
                    .0
                    .iter()
                    .copied()
                    .map(u64::from_le_bytes)
                    .collect())
            };
            (table(0x7fe00001)?, table(0x7fe00002)?)
        } else {
            if !basic.is_empty() && basic.len() != 4 * count {
                return Err(Error::Pixels);
            }
            let offsets = basic
                .as_chunks::<4>()
                .0
                .iter()
                .map(|word| u64::from(u32::from_le_bytes(*word)))
                .collect();
            (offsets, Vec::new())
        };
        Ok(Self::Encapsulated {
            syntax,
            stream: Fragments {
                items,
                unread: &[],
                offset: 0,
            },
            offsets,
            lengths,
        })
    }
}

pub struct Frames<'a> {
    shape: [usize; 2],
    source: Source<'a>,
    frames: std::ops::Range<usize>,
    shift: u16,
    signed: bool,
}
impl<'a> Frames<'a> {
    pub fn new(
        d: &'a Dataset<'a>,
        syntax: Syntax,
        shape: [usize; 2],
        count: usize,
    ) -> Result<Self> {
        let bits = d.number(0x00280101)?;
        let signed = d.number(0x00280103)?;
        if d.number(0x00280100)? != 16
            || !(12..=16).contains(&bits)
            || d.number(0x00280102)? != bits - 1
            || signed > 1
        {
            return Err(Error::Pixels);
        }
        let size = 2 * shape[0] * shape[1];
        Ok(Self {
            shape,
            source: Source::new(d, syntax, size, count)?,
            frames: 0..count,
            shift: 16 - bits,
            signed: signed == 1,
        })
    }
    pub fn decode_next(&mut self, slope: f64, intercept: f64) -> Result<Vec<f32>> {
        if slope == 0. {
            return Err(Error::Pixels);
        }
        let index = self.frames.next().ok_or(Error::Pixels)?;
        let decoded;
        let bytes = match &mut self.source {
            Source::Native(chunks) => chunks.next().ok_or(Error::Pixels)?,
            Source::Encapsulated {
                syntax,
                stream,
                offsets,
                lengths,
            } => {
                let start = stream.offset;
                if offsets.get(index).is_some_and(|&offset| offset != start) {
                    return Err(Error::Pixels);
                }
                decoded = match *syntax {
                    Syntax::Jpeg => jpeg(&mut *stream, self.shape)?,
                    Syntax::Rle => rle(stream.take_item().ok_or(Error::Pixels)?, self.shape)?,
                    Syntax::JpegLs | Syntax::Jpeg2000 => lossless::decode(
                        stream,
                        *syntax,
                        self.shape,
                        (16 - self.shift) as u8,
                        self.signed,
                    )?,
                    Syntax::Explicit | Syntax::Implicit => return Err(Error::Pixels),
                };
                if !matches!(stream.unread, [] | [0])
                    || stream.items.len() < self.frames.len()
                    || (self.frames.is_empty() && !stream.items.is_empty())
                {
                    return Err(Error::Pixels);
                }
                // Extended lengths exclude both the Item header and DICOM
                // padding. These frames always occupy exactly one item.
                if let Some(&len) = lengths.get(index)
                    && len != stream.offset - start - 8 - stream.unread.len() as u64
                {
                    return Err(Error::Pixels);
                }
                stream.unread = &[];
                &decoded[..]
            }
        };
        bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&pair| {
                let word = u16::from_le_bytes(pair) << self.shift;
                let stored = if self.signed {
                    f64::from((word as i16) >> self.shift)
                } else {
                    f64::from(word >> self.shift)
                };
                let v = (stored * slope + intercept) as f32;
                if v.is_finite() {
                    Ok(v)
                } else {
                    Err(Error::Pixels)
                }
            })
            .collect()
    }
}

fn jpeg(data: impl Read, [w, h]: [usize; 2]) -> Result<Vec<u8>> {
    let mut decoder = Decoder::new(data);
    decoder.set_max_decoding_buffer_size(2 * w * h);
    decoder.read_info().map_err(|_| Error::Pixels)?;
    let info = decoder.info().ok_or(Error::Pixels)?;
    if info.coding_process != CodingProcess::Lossless
        || info.pixel_format != PixelFormat::L16
        || usize::from(info.width) != w
        || usize::from(info.height) != h
    {
        return Err(Error::Pixels);
    }
    let mut pixels = decoder.decode().map_err(|_| Error::Pixels)?;
    if pixels.len() != 2 * w * h {
        return Err(Error::Pixels);
    }
    if cfg!(target_endian = "big") {
        for pair in pixels.as_chunks_mut::<2>().0 {
            pair.swap(0, 1);
        }
    }
    Ok(pixels)
}

// DICOM PS3.5 G.2-G.5. Each byte plane is PackBits encoded row by row,
// most significant first. A trailing zero may pad each segment to even length.
fn rle(data: &[u8], [w, h]: [usize; 2]) -> Result<Vec<u8>> {
    let header = data.first_chunk::<64>().ok_or(Error::Pixels)?;
    let words = header.as_chunks::<4>().0;
    let split = u32::from_le_bytes(words[2]) as usize;
    if u32::from_le_bytes(words[0]) != 2
        || u32::from_le_bytes(words[1]) != 64
        || split <= 64
        || split >= data.len()
        || split % 2 != 0
        || header[12..].iter().any(|&b| b != 0)
    {
        return Err(Error::Pixels);
    }
    let mut output = vec![0; w * h * 2];
    for (channel, mut bytes) in [(1, &data[64..split]), (0, &data[split..])] {
        for row in output.chunks_exact_mut(2 * w) {
            let mut pos = 0;
            while pos < w {
                let command = usize::from(bytes.split_off_first().copied().ok_or(Error::Pixels)?);
                if command == 128 {
                    continue;
                }
                let n = if command < 128 {
                    command + 1
                } else {
                    257 - command
                };
                if n > w - pos {
                    return Err(Error::Pixels);
                }
                let literal = bytes
                    .split_off(..if command < 128 { n } else { 1 })
                    .ok_or(Error::Pixels)?;
                for i in 0..n {
                    row[2 * (pos + i) + channel] = literal[if command < 128 { i } else { 0 }];
                }
                pos += n;
            }
        }
        if !bytes.is_empty() && bytes != [0] {
            return Err(Error::Pixels);
        }
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rle_planes_and_bad_runs() {
        let mut frame = vec![0; 64];
        frame[0] = 2;
        frame[4] = 64;
        frame[8] = 66;
        frame.extend([254, 1, 2, 8, 9, 10]);
        assert_eq!(rle(&frame, [3, 1]).unwrap(), [8, 1, 9, 1, 10, 1]);
        frame[64] = 253;
        assert_eq!(rle(&frame, [3, 1]), Err(Error::Pixels));
        frame[8] = 62;
        assert_eq!(rle(&frame, [3, 1]), Err(Error::Pixels));
        assert_eq!(rle(&frame[..40], [3, 1]), Err(Error::Pixels));
    }
}
