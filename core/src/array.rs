//! Arrays of numbers, as files have them: text, or bytes in either order,
//! maybe in base64, maybe compressed.

use crate::model::{Error, LoadOptions, Result, TOO_LARGE};
use crate::scan::{self, Cursor};
use miniz_oxide::inflate::decompress_to_vec_zlib_with_limit;
use std::borrow::Cow;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    I8,
    U8,
    I16,
    U16,
    I32,
    U32,
    I64,
    U64,
    F32,
    F64,
}
impl Kind {
    pub fn size(self) -> usize {
        match self {
            Kind::I8 | Kind::U8 => 1,
            Kind::I16 | Kind::U16 => 2,
            Kind::I32 | Kind::U32 | Kind::F32 => 4,
            Kind::I64 | Kind::U64 | Kind::F64 => 8,
        }
    }
}

/// `N` bytes from a place that may not exist.
fn bytes<const N: usize>(data: &[u8], at: usize, big: bool) -> [u8; N] {
    let mut b = [0; N];
    if let Some(s) = at.checked_add(N).and_then(|end| data.get(at..end)) {
        b.copy_from_slice(s);
    }
    if big {
        b.reverse();
    }
    b
}

#[derive(Debug)]
pub enum Array<'a> {
    Bytes { kind: Kind, big: bool, data: Cow<'a, [u8]> },
    Numbers(Vec<f64>),
}
impl Array<'_> {
    pub fn len(&self) -> usize {
        match self {
            Array::Bytes { kind, data, .. } => data.len() / kind.size(),
            Array::Numbers(v) => v.len(),
        }
    }
    /// NaN beyond the end.
    pub fn float(&self, i: usize) -> f64 {
        match self {
            Array::Numbers(v) => v.get(i).copied().unwrap_or(f64::NAN),
            Array::Bytes { data, big, kind } => {
                if i >= data.len() / kind.size() {
                    return f64::NAN;
                }
                let at = i * kind.size();
                match kind {
                    Kind::F32 => f64::from(f32::from_le_bytes(bytes(data, at, *big))),
                    Kind::F64 => f64::from_le_bytes(bytes(data, at, *big)),
                    _ => self.integer(i) as f64,
                }
            }
        }
    }
    /// -1 beyond the end, and for what is not an integer.
    pub fn integer(&self, i: usize) -> i64 {
        match self {
            Array::Numbers(v) => v.get(i).filter(|v| v.is_finite()).map_or(-1, |&v| v as i64),
            Array::Bytes { data, big, kind } => {
                if i >= data.len() / kind.size() {
                    return -1;
                }
                let (at, big) = (i * kind.size(), *big);
                match kind {
                    Kind::I8 => i64::from(data[at] as i8),
                    Kind::U8 => i64::from(data[at]),
                    Kind::I16 => i64::from(i16::from_le_bytes(bytes(data, at, big))),
                    Kind::U16 => i64::from(u16::from_le_bytes(bytes(data, at, big))),
                    Kind::I32 => i64::from(i32::from_le_bytes(bytes(data, at, big))),
                    Kind::U32 => i64::from(u32::from_le_bytes(bytes(data, at, big))),
                    Kind::I64 => i64::from_le_bytes(bytes(data, at, big)),
                    Kind::U64 => i64::try_from(u64::from_le_bytes(bytes(data, at, big))).unwrap_or(-1),
                    Kind::F32 | Kind::F64 => {
                        let v = self.float(i);
                        if v.is_finite() { v as i64 } else { -1 }
                    }
                }
            }
        }
    }
    /// A number that is used to find something. `u32::MAX` never is a valid one.
    pub fn index(&self, i: usize) -> u32 {
        u32::try_from(self.integer(i)).unwrap_or(u32::MAX)
    }
}

/// Reads at most `most` numbers. Stops at the first word that isn't one.
pub fn parse_text(cursor: &mut Cursor, most: usize, options: &LoadOptions) -> Result<Vec<f64>> {
    // A number and a space need two bytes.
    let mut values = Vec::with_capacity(most.min(cursor.rest().len() / 2 + 1));
    while values.len() < most {
        if values.len() & 0xF_FFFF == 0 {
            options.check()?;
        }
        let before = cursor.at;
        let Some(word) = cursor.word() else { break };
        match scan::number(word) {
            Some(v) => values.push(v),
            None => {
                cursor.at = before;
                break;
            }
        }
    }
    Ok(values)
}

/// Decodes up to the first character that isn't base64, or up to `=`, but at
/// most `limit` bytes. Also returns how much text that was.
pub fn base64(text: &[u8], limit: usize) -> (Vec<u8>, usize) {
    let mut out = Vec::with_capacity((text.len() / 4 * 3).min(limit) + 3);
    let (mut bits, mut count) = (0u32, 0);
    for (i, &c) in text.iter().enumerate() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ if scan::is_space(c) => continue,
            b'=' => {
                let end = i + text[i..].iter().take(2).take_while(|&&c| c == b'=').count();
                return (out, end);
            }
            _ => return (out, i),
        };
        bits = bits << 6 | u32::from(v);
        count += 6;
        if count >= 8 {
            count -= 8;
            out.push((bits >> count) as u8);
            // Whole groups of four, so that the next part starts in the right place.
            if out.len() >= limit && count == 0 {
                return (out, i + 1);
            }
        }
    }
    (out, text.len())
}

/// The LZ4 block format, from its public description.
pub fn lz4(data: &[u8], size: usize) -> Option<Vec<u8>> {
    let mut out: Vec<u8> = Vec::new();
    let mut at = 0;
    let length = |at: &mut usize, nibble: u8| {
        let mut n = usize::from(nibble);
        if nibble == 15 {
            loop {
                let b = *data.get(*at)?;
                *at += 1;
                n += usize::from(b);
                if b != 255 {
                    break;
                }
            }
        }
        Some(n)
    };
    loop {
        let token = *data.get(at)?;
        at += 1;
        let literals = length(&mut at, token >> 4)?;
        if out.len() + literals > size {
            return None;
        }
        out.extend_from_slice(data.get(at..at + literals)?);
        at += literals;
        if at == data.len() {
            return (out.len() == size).then_some(out);
        }
        let distance = usize::from(u16::from_le_bytes([*data.get(at)?, *data.get(at + 1)?]));
        at += 2;
        let matching = length(&mut at, token & 15)? + 4;
        if distance == 0 || distance > out.len() || out.len() + matching > size {
            return None;
        }
        let start = out.len() - distance;
        for i in 0..matching {
            out.push(out[start + i]);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Compressor {
    None,
    Zlib,
    Lz4,
}

/// How the binary arrays of a VTK XML file are stored.
#[derive(Clone, Copy, Debug)]
pub struct Encoding {
    pub big: bool,
    pub header: Kind,
    pub compressor: Compressor,
}
impl Encoding {
    fn header_number(&self, data: &[u8], i: usize) -> Option<usize> {
        let a = Array::Bytes { kind: self.header, big: self.big, data: Cow::Borrowed(data) };
        (i < a.len()).then(|| usize::try_from(a.integer(i)).ok())?
    }

    /// The bytes of one array that starts at the beginning of `data`. `most` is
    /// the number of bytes that the caller can use.
    pub fn decode<'a>(&self, data: &'a [u8], is_base64: bool, most: usize, budget: &mut usize) -> Result<Cow<'a, [u8]>> {
        self.try_decode(data, is_base64, most, budget)?.ok_or(Error::from("The file is damaged: an array is incomplete."))
    }
    fn try_decode<'a>(&self, data: &'a [u8], is_base64: bool, most: usize, budget: &mut usize) -> Result<Option<Cow<'a, [u8]>>> {
        let word = self.header.size();
        if self.compressor == Compressor::None {
            if !is_base64 {
                let Some(n) = self.header_number(data, 0) else { return Ok(None) };
                let n = n.min(most);
                return Ok(word.checked_add(n).and_then(|end| data.get(word..end)).map(Cow::Borrowed));
            }
            let (head, _) = base64(data, word);
            let Some(n) = self.header_number(&head, 0) else { return Ok(None) };
            let n = n.min(most);
            let (mut all, _) = base64(data, word.saturating_add(n));
            if all.len() < word + n {
                return Ok(None);
            }
            all.truncate(word + n);
            all.drain(..word);
            return Ok(Some(Cow::Owned(all)));
        }

        // The number of blocks, their size, the size of the last one, and all compressed sizes.
        let head = if is_base64 { Cow::Owned(base64(data, 3 * word).0) } else { Cow::Borrowed(data) };
        let (Some(blocks), Some(size), Some(last)) = (self.header_number(&head, 0), self.header_number(&head, 1), self.header_number(&head, 2)) else {
            return Ok(None);
        };
        if blocks == 0 {
            return Ok(Some(Cow::Borrowed(&[])));
        }
        let Some(head_size) = blocks.checked_add(3).and_then(|n| n.checked_mul(word)).filter(|&n| n <= data.len()) else { return Ok(None) };
        let (head, body) = if is_base64 {
            let (head, used) = base64(data, head_size);
            // Only what belongs to this array: others may follow without a gap.
            let packed = (0..blocks).try_fold(0usize, |sum, b| sum.checked_add(self.header_number(&head, 3 + b)?));
            let Some(packed) = packed else { return Ok(None) };
            (Cow::Owned(head), Cow::Owned(base64(&data[used..], packed).0))
        } else {
            (Cow::Borrowed(&data[..head_size]), Cow::Borrowed(&data[head_size..]))
        };
        let mut out = Vec::new();
        let mut at = 0usize;
        for b in 0..blocks {
            if out.len() >= most {
                break;
            }
            let Some(packed) = self.header_number(&head, 3 + b) else { return Ok(None) };
            let Some(part) = at.checked_add(packed).and_then(|end| body.get(at..end)) else { return Ok(None) };
            at += packed;
            let expected = if b + 1 == blocks && last != 0 { last } else { size };
            if expected > *budget {
                return Err(TOO_LARGE.into());
            }
            *budget -= expected;
            let block = match self.compressor {
                Compressor::Lz4 => lz4(part, expected),
                _ => decompress_to_vec_zlib_with_limit(part, expected).ok(),
            };
            let Some(block) = block else { return Ok(None) };
            out.extend_from_slice(&block);
        }
        out.truncate(most);
        Ok(Some(Cow::Owned(out)))
    }
}
