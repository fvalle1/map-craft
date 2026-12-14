//! A bounds-checked reader over a byte slice. Every read returns `None` instead of
//! panicking when the input is too short.

#[derive(Clone)]
pub(crate) struct Reader<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    pub fn new(buf: &'a [u8]) -> Self {
        Self { buf, pos: 0 }
    }
    pub fn at(buf: &'a [u8], pos: usize) -> Self {
        Self { buf, pos }
    }
    pub fn pos(&self) -> usize {
        self.pos
    }
    pub fn remaining(&self) -> usize {
        self.buf.len().saturating_sub(self.pos)
    }
    pub fn is_empty(&self) -> bool {
        self.remaining() == 0
    }
    pub fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let end = self.pos.checked_add(n)?;
        let out = self.buf.get(self.pos..end)?;
        self.pos = end;
        Some(out)
    }
    pub fn skip(&mut self, n: usize) -> Option<()> {
        self.take(n).map(|_| ())
    }
    pub fn u8(&mut self) -> Option<u8> {
        self.take(1).and_then(|b| b.first().copied())
    }
    pub fn u32(&mut self) -> Option<u32> {
        let b: [u8; 4] = self.take(4)?.try_into().ok()?;
        Some(u32::from_le_bytes(b))
    }
    pub fn i32(&mut self) -> Option<i32> {
        let b: [u8; 4] = self.take(4)?.try_into().ok()?;
        Some(i32::from_le_bytes(b))
    }
    pub fn f64(&mut self) -> Option<f64> {
        let b: [u8; 8] = self.take(8)?.try_into().ok()?;
        Some(f64::from_le_bytes(b))
    }
    /// A NUL-terminated string of at most `max` bytes (without the NUL).
    /// Invalid UTF-8 is replaced rather than rejected: names are still worth showing.
    pub fn cstr(&mut self, max: usize) -> Option<String> {
        let rest = self.buf.get(self.pos..)?;
        let len = rest
            .iter()
            .take(max.saturating_add(1))
            .position(|&b| b == 0)?;
        let raw = self.take(len)?;
        self.skip(1)?;
        Some(String::from_utf8_lossy(raw).into_owned())
    }
    /// Like [`Reader::cstr`], but only accepts printable UTF-8 text of 1..=max bytes.
    pub fn strict_cstr(&mut self, max: usize) -> Option<String> {
        let rest = self.buf.get(self.pos..)?;
        let len = rest
            .iter()
            .take(max.saturating_add(1))
            .position(|&b| b == 0)?;
        let raw = rest.get(..len)?;
        if len == 0 || raw.iter().any(|&b| b < 0x20 || b == 0x7f) {
            return None;
        }
        let text = std::str::from_utf8(raw).ok()?.to_owned();
        self.skip(len + 1)?;
        Some(text)
    }
}
