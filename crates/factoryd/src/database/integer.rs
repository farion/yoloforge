//! Decode PostgreSQL integral scalars without routing unsigned values through i64.
use super::{Error, Result};
use postgres::types::{FromSql, Type};

pub(super) struct Integer(pub i128);

impl<'a> FromSql<'a> for Integer {
    fn from_sql(
        ty: &Type,
        raw: &'a [u8],
    ) -> std::result::Result<Self, Box<dyn std::error::Error + Sync + Send>> {
        let value = match *ty {
            Type::INT2 => i128::from(i16::from_sql(ty, raw)?),
            Type::INT4 => i128::from(i32::from_sql(ty, raw)?),
            Type::INT8 => i128::from(i64::from_sql(ty, raw)?),
            Type::BOOL => i128::from(bool::from_sql(ty, raw)?),
            Type::NUMERIC => numeric(raw)?,
            _ => return Err(Box::new(Error::Conversion)),
        };
        Ok(Self(value))
    }

    fn accepts(ty: &Type) -> bool {
        matches!(*ty, Type::INT2 | Type::INT4 | Type::INT8 | Type::BOOL | Type::NUMERIC)
    }
}

// NUMERIC's binary representation: digit count, base-10000 weight, sign,
// display scale, then big-endian base-10000 digits. Never round fractions,
// accept non-finite values or wrap an overflowing accumulator.
fn numeric(raw: &[u8]) -> Result<i128> {
    if raw.len() < 8 {
        return Err(Error::Conversion);
    }
    let word = |offset| u16::from_be_bytes([raw[offset], raw[offset + 1]]);
    let count = word(0) as usize;
    let weight = word(2) as i16;
    let negative = match word(4) {
        0x0000 => false,
        0x4000 => true,
        _ => return Err(Error::Conversion),
    };
    if count > i16::MAX as usize || raw.len() != 8 + count * 2 || word(6) > 0x3fff {
        return Err(Error::Conversion);
    }
    let mut value = 0i128;
    for position in 0..count {
        let digit = word(8 + position * 2);
        if digit >= 10_000 {
            return Err(Error::Conversion);
        }
        let exponent = i32::from(weight) - position as i32;
        if exponent < 0 {
            if digit != 0 {
                return Err(Error::Conversion);
            }
        } else {
            // Accumulate negatively to retain the signed minimum as well.
            value = value.checked_mul(10_000)
                .and_then(|v| v.checked_sub(i128::from(digit)))
                .ok_or(Error::Conversion)?;
        }
    }
    if value != 0 {
        let omitted = (i32::from(weight) + 1 - count as i32).max(0);
        let factor = 10_000i128.checked_pow(omitted as u32).ok_or(Error::Conversion)?;
        value = value.checked_mul(factor).ok_or(Error::Conversion)?;
    }
    if negative { Ok(value) } else { value.checked_neg().ok_or(Error::Conversion) }
}

#[cfg(test)]
#[path = "../../tests/unit/database/integer/tests.rs"]
mod tests;
