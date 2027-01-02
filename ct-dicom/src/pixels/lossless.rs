//! JPEG-LS Lossless and JPEG 2000 Lossless (DICOM PS3.5 A.4.3–4).
use super::{Error, Fragments, Result, Syntax};
use std::{
    borrow::Cow,
    io::{BufRead, Read},
};

// Both decoders need a contiguous codestream and their own working buffers.
const MAX_FRAME_BYTES: u64 = 64 * 1024 * 1024;
const MAX_FRAME_SAMPLES: usize = 16 * 1024 * 1024;

pub(super) fn decode(
    stream: &mut Fragments<'_>,
    syntax: Syntax,
    [w, h]: [usize; 2],
    precision: u8,
    signed: bool,
) -> Result<Vec<u8>> {
    if w * h > MAX_FRAME_SAMPLES {
        return Err(Error::Size);
    }
    // Locate the boundary independently of the offset tables. The enclosing
    // Frames reader checks the wire offset and the unpadded length.
    let items = stream.items;
    scan(&mut stream.by_ref().take(MAX_FRAME_BYTES), syntax)?;
    if !matches!(stream.unread, [] | [0]) {
        return Err(Error::Pixels);
    }
    let data = match &items[..items.len() - stream.items.len()] {
        [single] => Cow::Borrowed(*single),
        parts => Cow::Owned(parts.concat()),
    };
    let frame = &data[..data.len() - stream.unread.len()];
    let dimensions = (w as u32, h as u32);
    match syntax {
        Syntax::JpegLs => {
            let options = j2k_jpegls::DecodeOptions::default().with_max_output_bytes(2 * w * h);
            let decoder =
                j2k_jpegls::Decoder::with_options(frame, options).map_err(|_| Error::Pixels)?;
            let info = decoder.info();
            if info.dimensions != dimensions
                || info.components != 1
                || info.scans.len() != 1
                || info.bit_depth != precision
                || info.near != 0
            {
                return Err(Error::Pixels);
            }
            // JPEG-LS stores bit patterns. Frames applies DICOM signedness.
            let mut bytes = vec![0; 2 * w * h];
            decoder
                .decode_into(&mut bytes, 2 * w)
                .map_err(|_| Error::Pixels)?;
            Ok(bytes)
        }
        Syntax::Jpeg2000 => {
            let header = jpeg2k::read_header(frame).map_err(|_| Error::Pixels)?;
            let [component] = header.components.as_slice() else {
                return Err(Error::Pixels);
            };
            if (header.width, header.height) != dimensions
                || header.high_throughput
                || header.capabilities & 0xc000 != 0
                || component.precision != precision
                || component.signed != signed
                || (component.x_rsiz, component.y_rsiz) != (1, 1)
            {
                return Err(Error::Pixels);
            }
            let mut options = jpeg2k::DecodeOptions::default();
            options.require_reversible = true;
            options.require_independent_components = true;
            options.legacy = jpeg2k::LegacyPolicy::StandardOnly;
            options.max_samples = Some(w * h);
            options.expected_layout = Some((w as u32, h as u32, 1));
            let (words, _, _) = jpeg2k::decode_with_options(frame, w as u32, h as u32, options)
                .map_err(|_| Error::Pixels)?;
            if words.len() != w * h {
                return Err(Error::Pixels);
            }
            Ok(words
                .into_iter()
                .map(u16::to_le_bytes)
                .collect::<Vec<_>>()
                .into_flattened())
        }
        _ => Err(Error::Unsupported),
    }
}

fn read<const N: usize>(input: &mut impl Read) -> Result<[u8; N]> {
    let mut bytes = [0; N];
    input.read_exact(&mut bytes).map_err(|_| Error::Pixels)?;
    Ok(bytes)
}

// An empty Basic Offset Table provides no frame boundaries. Skip complete
// marker segments (including arbitrary APP/COM bytes) before looking for an
// end marker in entropy-coded data. Every marker can straddle two Items.
fn scan(input: &mut impl BufRead, syntax: Syntax) -> Result<()> {
    let ls = syntax == Syntax::JpegLs;
    if read::<2>(input)? != [0xff, if ls { 0xd8 } else { 0x4f }] {
        return Err(Error::Pixels);
    }
    let mut entropy = false;
    let mut segment = Vec::new();
    loop {
        if entropy {
            input.skip_until(0xff).map_err(|_| Error::Pixels)?;
        } else if read::<1>(input)? != [0xff] {
            return Err(Error::Pixels);
        }
        let mut code = read::<1>(input)?[0];
        while code == 0xff {
            code = read::<1>(input)?[0];
        }
        match (ls, code) {
            (_, 0xd9) if entropy => return Ok(()), // EOI or EOC
            (true, 0..=0x7f | 0xd0..=0xd7) if entropy => continue, // stuffing or restart
            (false, 0..=0x8f | 0x92) if entropy => continue, // packet data or EPH
            (false, 0x93) if !entropy => {
                // SOD
                entropy = true;
                continue;
            }
            (true, 0xf7 | 0xf8 | 0xdd | 0xda | 0xe0..=0xef | 0xfe) if !entropy => {}
            (false, 0x90) => entropy = false, // SOT starts another tile part
            (false, 0x91) if entropy => {}    // SOP
            (false, 0x51..=0x53 | 0x55 | 0x57 | 0x58 | 0x5c..=0x61 | 0x63 | 0x64) if !entropy => {}
            _ => return Err(Error::Pixels),
        }
        let len = usize::from(u16::from_be_bytes(read(input)?));
        segment.resize(len.checked_sub(2).ok_or(Error::Pixels)?, 0);
        input.read_exact(&mut segment).map_err(|_| Error::Pixels)?;
        if ls {
            entropy = code == 0xda; // SOS
        } else if matches!(code, 0x5c | 0x5d) {
            // Check QCD and QCC separately from the reversible wavelet.
            // QCC has a one-byte component index for monochrome images.
            let style = segment
                .get(usize::from(code == 0x5d))
                .ok_or(Error::Pixels)?;
            if style & 0x1f != 0 {
                return Err(Error::Pixels);
            }
        }
    }
}
