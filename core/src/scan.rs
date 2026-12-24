//! Text helpers. Numbers never depend on the user's locale.

pub fn is_space(b: u8) -> bool {
    b.is_ascii_whitespace() || b == 0x0b
}

pub fn words(line: &[u8]) -> impl Iterator<Item = &[u8]> + Clone {
    line.split(|&b| is_space(b)).filter(|w| !w.is_empty())
}

/// Also takes the exponents that Fortran programs write: 1.5D+03.
pub fn number(word: &[u8]) -> Option<f64> {
    let text = std::str::from_utf8(word).ok()?;
    match text.parse() {
        Ok(v) => Some(v),
        Err(_) if word.len() < 64 => text.replace(['d', 'D'], "e").parse().ok(),
        Err(_) => None,
    }
}

pub fn integer(word: &[u8]) -> Option<i64> {
    std::str::from_utf8(word).ok()?.parse().ok()
}

pub fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// A name to show: no control characters, and not endless.
pub fn label(bytes: &[u8]) -> String {
    let s: String = String::from_utf8_lossy(bytes).chars().map(|c| if c.is_control() { ' ' } else { c }).take(80).collect();
    s.trim().to_owned()
}

pub fn find(data: &[u8], needle: &[u8]) -> Option<usize> {
    let first = *needle.first()?;
    let mut from = 0;
    while let Some(i) = data.get(from..)?.iter().position(|&b| b == first) {
        if data[from + i..].starts_with(needle) {
            return Some(from + i);
        }
        from += i + 1;
    }
    None
}

/// Walks through a file that has text and binary parts.
pub struct Cursor<'a> {
    pub data: &'a [u8],
    pub at: usize,
}
impl<'a> Cursor<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Cursor { data, at: 0 }
    }
    pub fn rest(&self) -> &'a [u8] {
        self.data.get(self.at..).unwrap_or_default()
    }
    /// The next line, without its end. `None` at the end of the file.
    pub fn line(&mut self) -> Option<&'a [u8]> {
        let rest = self.rest();
        if rest.is_empty() {
            return None;
        }
        let n = rest.iter().position(|&b| b == b'\n').unwrap_or(rest.len());
        self.at += n + 1;
        Some(rest[..n].strip_suffix(b"\r").unwrap_or(&rest[..n]))
    }
    /// The next line that is not blank.
    pub fn full_line(&mut self) -> Option<&'a [u8]> {
        loop {
            let line = self.line()?.trim_ascii();
            if !line.is_empty() {
                return Some(line);
            }
        }
    }
    pub fn word(&mut self) -> Option<&'a [u8]> {
        let rest = self.rest();
        let start = rest.iter().position(|&b| !is_space(b))?;
        let n = rest[start..].iter().position(|&b| is_space(b)).unwrap_or(rest.len() - start);
        self.at += start + n;
        Some(&rest[start..start + n])
    }
    pub fn take(&mut self, bytes: usize) -> Option<&'a [u8]> {
        let part = self.rest().get(..bytes)?;
        self.at += bytes;
        Some(part)
    }
}
