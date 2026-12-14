//! Bounded protobuf primitives. All length-delimited fields borrow the current block.
use super::{Result, invalid};

fn take<'a>(data: &mut &'a [u8], n: usize) -> Result<&'a [u8]> {
    let (v, rest) = data.split_at_checked(n).ok_or_else(invalid)?;
    *data = rest;
    Ok(v)
}

fn varint(data: &mut &[u8]) -> Result<u64> {
    let mut value = 0;
    for shift in (0..64).step_by(7) {
        let (&b, rest) = data.split_first().ok_or_else(invalid)?;
        *data = rest;
        if shift == 63 && b > 1 {
            return Err(invalid());
        }
        value |= u64::from(b & 127) << shift;
        if b < 128 {
            return Ok(value);
        }
    }
    Err(invalid())
}

pub fn signed(n: u64) -> i64 {
    ((n >> 1) as i64) ^ -((n & 1) as i64)
}

pub enum Field<'a> {
    Number(u64),
    Bytes(&'a [u8]),
    Fixed,
}
impl<'a> Field<'a> {
    pub fn bytes(self) -> Result<&'a [u8]> {
        match self {
            Self::Bytes(b) => Ok(b),
            _ => Err(invalid()),
        }
    }
    pub fn number(self) -> Result<u64> {
        match self {
            Self::Number(v) => Ok(v),
            _ => Err(invalid()),
        }
    }
}

pub struct Fields<'a>(pub &'a [u8]);
impl<'a> Fields<'a> {
    pub fn next(&mut self) -> Result<Option<(u64, Field<'a>)>> {
        if self.0.is_empty() {
            return Ok(None);
        }
        let key = varint(&mut self.0)?;
        if !(8..1 << 32).contains(&key) {
            return Err(invalid());
        }
        let field = match key & 7 {
            0 => Field::Number(varint(&mut self.0)?),
            2 => {
                let n = usize::try_from(varint(&mut self.0)?).map_err(|_| invalid())?;
                Field::Bytes(take(&mut self.0, n)?)
            }
            width @ (1 | 5) => {
                take(&mut self.0, if width == 1 { 8 } else { 4 })?;
                Field::Fixed
            }
            _ => return Err(invalid()),
        };
        Ok(Some((key >> 3, field)))
    }
}

/// Accept split packed fields and unpacked repeated integers.
#[derive(Default)]
pub struct Numbers(Vec<u64>);
impl Numbers {
    pub fn add(&mut self, field: Field) -> Result<()> {
        match field {
            Field::Number(n) => self.push(n),
            Field::Bytes(mut data) => {
                while !data.is_empty() {
                    self.push(varint(&mut data)?)?;
                }
                Ok(())
            }
            _ => Err(invalid()),
        }
    }
    fn push(&mut self, n: u64) -> Result<()> {
        if self.0.len() >= 4_000_000 {
            return Err(invalid());
        }
        self.0.push(n);
        Ok(())
    }
    pub fn iter(&self) -> impl Iterator<Item = u64> + '_ {
        self.0.iter().copied()
    }
}
