//! Native pixels or one encapsulated fragment per frame.
use crate::{
    Error, Result,
    dataset::{Dataset, Syntax},
};
use jpeg_decoder::{CodingProcess, Decoder, PixelFormat};

pub struct Frames<'a> {
    syntax: Syntax,
    shape: [usize; 2],
    data: Vec<&'a [u8]>,
    shift: u16,
    signed: bool,
}
impl<'a> Frames<'a> {
    pub fn new(d: &Dataset<'a>, syntax: Syntax, shape: [usize; 2], count: usize) -> Result<Self> {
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
        let data = match syntax {
            Syntax::Implicit | Syntax::Explicit => {
                let raw = d.bytes(0x7fe00010, b"OW")?;
                if raw.len() != size * count {
                    return Err(Error::Pixels);
                }
                raw.chunks_exact(size).collect()
            }
            Syntax::Jpeg | Syntax::Rle => {
                let (table, frames) = d.fragments.split_first().ok_or(Error::Pixels)?;
                if frames.len() != count
                    || (!table.is_empty() && table.len() != 4 * count)
                    || d.has(0x7fe00001)
                {
                    return Err(Error::Unsupported);
                }
                let mut offset = 0;
                for (word, frame) in table.as_chunks::<4>().0.iter().zip(frames) {
                    if u32::from_le_bytes(*word) as usize != offset {
                        return Err(Error::Pixels);
                    }
                    offset += 8 + frame.len();
                }
                frames.to_vec()
            }
        };
        Ok(Self {
            syntax,
            shape,
            data,
            shift: 16 - bits,
            signed: signed == 1,
        })
    }
    pub fn decode(&self, index: usize, slope: f64, intercept: f64) -> Result<Vec<f32>> {
        if slope == 0. {
            return Err(Error::Pixels);
        }
        let raw = self.data[index];
        let decoded;
        let bytes = match self.syntax {
            Syntax::Rle => {
                decoded = rle(raw, self.shape)?;
                &decoded[..]
            }
            Syntax::Jpeg => {
                decoded = jpeg(raw, self.shape)?;
                &decoded[..]
            }
            _ => raw,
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

fn jpeg(data: &[u8], [w, h]: [usize; 2]) -> Result<Vec<u8>> {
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
