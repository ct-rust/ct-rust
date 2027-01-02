//! Bounded little-endian DICOM parser. Unknown defined-length fields are
//! skipped without guessing their contents. Sequence items have local scopes.
use super::{Error, Result};
use std::collections::BTreeMap;

const PIXELS: u32 = 0x7fe00010;
const ITEM: u32 = 0xfffee000;
const ITEM_END: u32 = 0xfffee00d;
const SEQ_END: u32 = 0xfffee0dd;
const UNDEFINED: u32 = u32::MAX;

#[derive(Clone, Copy, PartialEq)]
pub enum Syntax {
    Explicit,
    Implicit,
    Rle,
    Jpeg,
    JpegLs,
    Jpeg2000,
}

struct Element<'a> {
    vr: [u8; 2],
    value: &'a [u8],
    items: Option<Vec<Dataset<'a>>>,
}
#[derive(Default)]
pub(crate) struct Dataset<'a> {
    /// Byte position of an enclosing item tag, for DICOMDIR record links.
    pub item_offset: usize,
    elements: BTreeMap<u32, Element<'a>>,
    pub fragments: Vec<&'a [u8]>,
}

fn take<const N: usize>(src: &mut &[u8]) -> Result<[u8; N]> {
    let (head, rest) = src.split_first_chunk::<N>().ok_or(Error::Malformed)?;
    *src = rest;
    Ok(*head)
}
fn tag(bytes: &mut &[u8]) -> Result<u32> {
    let [a, b, c, d] = take(bytes)?;
    Ok(u32::from_le_bytes([c, d, a, b]))
}
fn length(bytes: &mut &[u8]) -> Result<u32> {
    Ok(u32::from_le_bytes(take(bytes)?))
}
fn block<'a>(bytes: &mut &'a [u8], len: u32) -> Result<&'a [u8]> {
    if len % 2 != 0 {
        return Err(Error::Malformed);
    }
    bytes.split_off(..len as usize).ok_or(Error::Malformed)
}

fn header(bytes: &mut &[u8], implicit: bool) -> Result<([u8; 2], u32)> {
    if implicit {
        return Ok(([0; 2], length(bytes)?));
    }
    let vr = take(bytes)?;
    let len = match &vr {
        b"AE" | b"AS" | b"AT" | b"CS" | b"DA" | b"DS" | b"DT" | b"FL" | b"FD" | b"IS" | b"LO"
        | b"LT" | b"PN" | b"SH" | b"SL" | b"SS" | b"ST" | b"TM" | b"UI" | b"UL" | b"US" => {
            u16::from_le_bytes(take(bytes)?) as u32
        }
        b"OB" | b"OD" | b"OF" | b"OL" | b"OV" | b"OW" | b"SQ" | b"SV" | b"UC" | b"UN" | b"UR"
        | b"UT" | b"UV" => {
            if take::<2>(bytes)? != [0; 2] {
                return Err(Error::Malformed);
            }
            length(bytes)?
        }
        _ => return Err(Error::Unsupported),
    };
    Ok((vr, len))
}

struct Parser {
    file_start: usize,
    syntax: Syntax,
    remaining: usize,
}
impl Parser {
    fn charge(&mut self) -> Result<()> {
        self.remaining = self.remaining.checked_sub(1).ok_or(Error::Size)?;
        Ok(())
    }
    fn sequence<'a>(
        &mut self,
        bytes: &mut &'a [u8],
        depth: u8,
        undefined: bool,
    ) -> Result<Vec<Dataset<'a>>> {
        let mut items = Vec::new();
        while undefined || !bytes.is_empty() {
            // Defined-length sequences may borrow only part of the file.
            // Both addresses point into the same original input buffer.
            let item_offset = bytes.as_ptr().addr() - self.file_start;
            let key = tag(bytes)?;
            let len = length(bytes)?;
            if key == SEQ_END && undefined && len == 0 {
                break;
            }
            if key != ITEM || items.len() >= 32767 {
                return Err(Error::Malformed);
            }
            self.charge()?;
            let mut item = if len == UNDEFINED {
                self.fields(bytes, depth, true)?
            } else {
                self.fields(&mut block(bytes, len)?, depth, false)?
            };
            item.item_offset = item_offset;
            items.push(item);
        }
        Ok(items)
    }
    fn fields<'a>(
        &mut self,
        bytes: &mut &'a [u8],
        depth: u8,
        undefined: bool,
    ) -> Result<Dataset<'a>> {
        if depth > 16 {
            return Err(Error::Size);
        }
        let mut data = Dataset::default();
        while undefined || !bytes.is_empty() {
            let key = tag(bytes)?;
            if key == ITEM_END && undefined && length(bytes)? == 0 {
                break;
            }
            if key >= 0xfffe0000
                || data
                    .elements
                    .last_key_value()
                    .is_some_and(|(&k, _)| key <= k)
            {
                return Err(Error::Malformed);
            }
            self.charge()?;
            let implicit = self.syntax == Syntax::Implicit && key >= 0x00030000;
            let (vr, len) = header(bytes, implicit)?;
            let mut e = Element {
                vr,
                value: &[],
                items: None,
            };
            let is_sequence = vr == *b"SQ"
                || (implicit
                    && (len == UNDEFINED
                        || matches!(
                            key,
                            0x52009229
                                | 0x52009230
                                | 0x00289110
                                | 0x00289145
                                | 0x00209113
                                | 0x00209116
                                | 0x00189329
                                | 0x00209111
                        )));
            if key == PIXELS && len == UNDEFINED {
                if depth != 0
                    || vr != *b"OB"
                    || matches!(self.syntax, Syntax::Explicit | Syntax::Implicit)
                {
                    return Err(Error::Unsupported);
                }
                loop {
                    let item = tag(bytes)?;
                    let n = length(bytes)?;
                    if item == SEQ_END && n == 0 {
                        break;
                    }
                    if item != ITEM || (!data.fragments.is_empty() && n < 2) {
                        return Err(Error::Malformed);
                    }
                    // A JPEG frame may occupy many items. Bound the aggregate
                    // count with the file's parser budget, not the frame limit.
                    self.charge()?;
                    data.fragments.push(block(bytes, n)?);
                }
            } else if is_sequence {
                e.items = Some(if len == UNDEFINED {
                    self.sequence(bytes, depth + 1, true)?
                } else {
                    self.sequence(&mut block(bytes, len)?, depth + 1, false)?
                });
            } else {
                e.value = block(bytes, len)?;
            }
            if depth == 0 && key == 0x00020010 {
                self.syntax = match e.value.strip_suffix(&[0]).unwrap_or(e.value) {
                    b"1.2.840.10008.1.2" => Syntax::Implicit,
                    b"1.2.840.10008.1.2.1" => Syntax::Explicit,
                    b"1.2.840.10008.1.2.5" => Syntax::Rle,
                    b"1.2.840.10008.1.2.4.70" | b"1.2.840.10008.1.2.4.57" => Syntax::Jpeg,
                    b"1.2.840.10008.1.2.4.80" => Syntax::JpegLs,
                    b"1.2.840.10008.1.2.4.90" => Syntax::Jpeg2000,
                    _ => return Err(Error::Unsupported),
                };
            }
            data.elements.insert(key, e);
        }
        Ok(data)
    }
}

impl<'a> Dataset<'a> {
    pub fn parse(file: &'a [u8]) -> Result<(Self, Syntax)> {
        if file.get(128..132) != Some(b"DICM") {
            return Err(Error::Malformed);
        }
        let mut parser = Parser {
            file_start: file.as_ptr().addr(),
            syntax: Syntax::Explicit,
            remaining: 500_000,
        };
        let data = parser.fields(&mut &file[132..], 0, false)?;
        data.bytes(0x00020010, b"UI")?;
        Ok((data, parser.syntax))
    }
    pub fn items(&self, tag: u32) -> Result<&[Self]> {
        self.elements
            .get(&tag)
            .ok_or(Error::Missing)?
            .items
            .as_deref()
            .ok_or(Error::Malformed)
    }
    pub fn one(&self, tag: u32) -> Result<&Self> {
        match self.items(tag)? {
            [item] => Ok(item),
            _ => Err(Error::Malformed),
        }
    }
    pub fn has(&self, tag: u32) -> bool {
        self.elements.contains_key(&tag)
    }

    pub fn bytes(&self, tag: u32, vr: &[u8; 2]) -> Result<&'a [u8]> {
        let element = self.elements.get(&tag).ok_or(Error::Missing)?;
        if element.vr != [0; 2] && &element.vr != vr {
            return Err(Error::Malformed);
        }
        Ok(element.value)
    }

    pub fn text(&self, tag: u32, vr: &[u8; 2]) -> Result<&'a str> {
        let raw = self.bytes(tag, vr)?;
        let raw = if vr == b"UI" {
            raw.strip_suffix(&[0]).unwrap_or(raw)
        } else {
            raw
        };
        let text = std::str::from_utf8(raw)
            .map_err(|_| Error::Malformed)?
            .trim_matches(' ');
        if text.is_empty() {
            return Err(Error::Missing);
        }
        Ok(text)
    }

    pub fn uid(&self, tag: u32) -> Result<&'a str> {
        let uid = self.text(tag, b"UI")?;
        if uid.len() > 64
            || uid
                .split('.')
                .any(|s| s.is_empty() || !s.bytes().all(|c| c.is_ascii_digit()))
        {
            return Err(Error::Malformed);
        }
        Ok(uid)
    }

    pub fn number(&self, tag: u32) -> Result<u16> {
        let bytes = self
            .bytes(tag, b"US")?
            .try_into()
            .map_err(|_| Error::Malformed)?;
        Ok(u16::from_le_bytes(bytes))
    }

    pub fn decimals<const N: usize>(&self, tag: u32) -> Result<[f64; N]> {
        let mut parts = self.text(tag, b"DS")?.split('\\');
        let mut values = [0.; N];
        for v in &mut values {
            *v = parts
                .next()
                .ok_or(Error::Malformed)?
                .trim()
                .parse::<f64>()
                .ok()
                .filter(|x| x.is_finite())
                .ok_or(Error::Malformed)?;
        }
        if parts.next().is_some() {
            return Err(Error::Malformed);
        }
        Ok(values)
    }
}
