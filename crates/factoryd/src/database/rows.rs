use super::{driver::wait, Error, Result};
use futures_util::{Stream, TryStreamExt};
use std::pin::Pin;
use tokio_postgres::types::{FromSql, Type};

pub struct RowStream<'a, T = Row> {
    pub(super) rows: Pin<Box<dyn Stream<Item = Result<T>> + Send + 'a>>,
    pub(super) finished: bool,
    pub(super) timed: bool,
}
impl<T> RowStream<'_, T> {
    pub fn next(&mut self) -> Result<Option<T>> {
        if self.finished {
            return Ok(None);
        }
        let started = std::time::Instant::now();
        let result = wait(self.rows.try_next());
        if self.timed {
            crate::read_diagnostics::sql_stream_wait(started.elapsed());
        }
        if !matches!(result, Ok(Some(_))) {
            self.finished = true;
        }
        result
    }
}
pub struct Rows {
    pub(super) rows: std::vec::IntoIter<Row>,
    current: Option<Row>,
}
impl Rows {
    pub(super) fn new(rows: Vec<Row>) -> Self {
        Self {
            rows: rows.into_iter(),
            current: None,
        }
    }
    pub fn next(&mut self) -> Result<Option<&Row>> {
        self.current = self.rows.next();
        Ok(self.current.as_ref())
    }
}
pub struct Row(pub(super) tokio_postgres::Row);
pub trait ColumnIndex:
    tokio_postgres::row::RowIndex + std::fmt::Debug + std::fmt::Display + Copy
{
}
impl<T: tokio_postgres::row::RowIndex + std::fmt::Debug + std::fmt::Display + Copy> ColumnIndex
    for T
{
}
impl Row {
    pub fn get<I: ColumnIndex, T: FromColumn>(&self, index: I) -> Result<T> {
        T::read(&self.0, index)
    }
}
pub trait FromColumn: Sized {
    fn read<I: ColumnIndex>(row: &tokio_postgres::Row, index: I) -> Result<Self>;
}
// Legacy relations mix integer widths and booleans. Native FromSql performs
// their decoding; these checked conversions preserve the Store's public types.
pub(super) struct Integer(pub i128);
impl<'a> FromSql<'a> for Integer {
    fn from_sql(
        ty: &Type,
        raw: &'a [u8],
    ) -> std::result::Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        let value = match *ty {
            Type::INT2 => i128::from(i16::from_sql(ty, raw)?),
            Type::INT4 => i128::from(i32::from_sql(ty, raw)?),
            Type::INT8 => i128::from(i64::from_sql(ty, raw)?),
            Type::BOOL => i128::from(bool::from_sql(ty, raw)?),
            Type::NUMERIC => {
                let decimal = pg_bigdecimal::PgNumeric::from_sql(ty, raw)?
                    .n
                    .ok_or(Error::Conversion)?;
                let integral = decimal.with_scale(0);
                if integral != decimal {
                    return Err(Box::new(Error::Conversion));
                }
                integral.as_bigint_and_exponent().0.try_into()?
            }
            _ => return Err(Box::new(Error::Conversion)),
        };
        Ok(Self(value))
    }
    fn accepts(ty: &Type) -> bool {
        matches!(
            *ty,
            Type::INT2 | Type::INT4 | Type::INT8 | Type::BOOL | Type::NUMERIC
        )
    }
}
macro_rules! native {
    ($($t:ty),*) => { $(impl FromColumn for $t {
        fn read<I: ColumnIndex>(row: &tokio_postgres::Row, index: I) -> Result<Self> {
            Ok(row.try_get(index)?)
        }
    }
    impl FromColumn for Option<$t> {
        fn read<I: ColumnIndex>(row: &tokio_postgres::Row, index: I) -> Result<Self> {
            Ok(row.try_get(index)?)
        }
    })* };
}
native!(String, Vec<u8>, Vec<String>);
macro_rules! integers {
    ($($t:ty),*) => { $(impl FromColumn for $t {
        fn read<I: ColumnIndex>(row: &tokio_postgres::Row, index: I) -> Result<Self> {
            row.try_get::<_, Integer>(index)?.0.try_into().map_err(|_| Error::Conversion)
        }
    }
    impl FromColumn for Option<$t> {
        fn read<I: ColumnIndex>(row: &tokio_postgres::Row, index: I) -> Result<Self> {
            row.try_get::<_, Option<Integer>>(index)?.map(|value|
                value.0.try_into().map_err(|_| Error::Conversion)).transpose()
        }
    })* };
}
integers!(i32, i64, u8, u16, u32, u64, usize);
impl FromColumn for bool {
    fn read<I: ColumnIndex>(row: &tokio_postgres::Row, index: I) -> Result<Self> {
        Ok(row.try_get::<_, Integer>(index)?.0 != 0)
    }
}
impl FromColumn for Option<bool> {
    fn read<I: ColumnIndex>(row: &tokio_postgres::Row, index: I) -> Result<Self> {
        Ok(row
            .try_get::<_, Option<Integer>>(index)?
            .map(|value| value.0 != 0))
    }
}
impl FromColumn for f64 {
    fn read<I: ColumnIndex>(row: &tokio_postgres::Row, index: I) -> Result<Self> {
        if let Ok(value) = row.try_get::<_, f64>(index) {
            return Ok(value);
        }
        Ok(i64::read(row, index)? as f64)
    }
}
impl FromColumn for Option<f64> {
    fn read<I: ColumnIndex>(row: &tokio_postgres::Row, index: I) -> Result<Self> {
        if let Ok(value) = row.try_get::<_, Option<f64>>(index) {
            return Ok(value);
        }
        Ok(Option::<i64>::read(row, index)?.map(|value| value as f64))
    }
}
pub trait OptionalExtension<T> {
    fn optional(self) -> Result<Option<T>>;
}
impl<T> OptionalExtension<T> for Result<T> {
    fn optional(self) -> Result<Option<T>> {
        match self {
            Ok(value) => Ok(Some(value)),
            Err(Error::MissingRow) => Ok(None),
            Err(error) => Err(error),
        }
    }
}

#[cfg(test)]
#[path = "../../tests/unit/database/numeric_tests.rs"]
mod numeric_tests;
#[cfg(test)]
#[path = "../../tests/unit/database/row_stream_tests.rs"]
mod stream_tests;
