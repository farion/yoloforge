//! The relational writers use heterogeneous, runtime-described columns.
//! Only the choice of a native binding is project-specific. PostgreSQL's
//! libraries encode all scalars, arrays, NUMERIC, bytea and NULL.
use super::{Error, Result};
use tokio_postgres::types::{IsNull, Kind, ToSql, Type};

#[derive(Debug, Clone)]
pub enum Value {
    Null,
    Text(String),
    Integer(i128),
    Float(f64),
    Boolean(bool),
    Binary(bytes::Bytes),
    Array(std::sync::Arc<Vec<Value>>),
    BinaryArray(std::sync::Arc<Vec<Option<Vec<u8>>>>),
}

pub fn bytea_array<'a>(values: impl IntoIterator<Item = Option<&'a [u8]>>) -> Value {
    Value::BinaryArray(std::sync::Arc::new(
        values
            .into_iter()
            .map(|value| value.map(<[u8]>::to_vec))
            .collect(),
    ))
}

pub trait ToValue {
    fn to_value(&self) -> Value;
}
impl<T: ToValue + ?Sized> ToValue for &T {
    fn to_value(&self) -> Value {
        (*self).to_value()
    }
}
impl<T: ToValue> ToValue for Option<T> {
    fn to_value(&self) -> Value {
        self.as_ref().map(ToValue::to_value).unwrap_or(Value::Null)
    }
}
impl ToValue for str {
    fn to_value(&self) -> Value {
        Value::Text(self.into())
    }
}
impl ToValue for String {
    fn to_value(&self) -> Value {
        self.as_str().to_value()
    }
}
impl ToValue for bool {
    fn to_value(&self) -> Value {
        Value::Boolean(*self)
    }
}
impl ToValue for [u8] {
    fn to_value(&self) -> Value {
        Value::Binary(bytes::Bytes::copy_from_slice(self))
    }
}
impl ToValue for Vec<u8> {
    fn to_value(&self) -> Value {
        self.as_slice().to_value()
    }
}
impl ToValue for bytes::Bytes {
    fn to_value(&self) -> Value {
        Value::Binary(self.clone())
    }
}
impl ToValue for Vec<String> {
    fn to_value(&self) -> Value {
        Value::Array(std::sync::Arc::new(
            self.iter().map(ToValue::to_value).collect(),
        ))
    }
}
impl ToValue for Vec<Option<String>> {
    fn to_value(&self) -> Value {
        Value::Array(std::sync::Arc::new(
            self.iter().map(ToValue::to_value).collect(),
        ))
    }
}
macro_rules! integers {
    ($($t:ty),*) => { $(impl ToValue for $t {
        fn to_value(&self) -> Value { Value::Integer(*self as i128) }
    })* };
}
integers!(i8, i16, i32, i64, u8, u16, u32, u64, usize, isize);
impl ToValue for f32 {
    // Preserve the previous decimal spelling when SQL infers NUMERIC/FLOAT8,
    // rather than expanding f32's binary approximation through f64 first.
    fn to_value(&self) -> Value {
        Value::Text(self.to_string())
    }
}
impl ToValue for f64 {
    fn to_value(&self) -> Value {
        Value::Float(*self)
    }
}

type EncodeError = Box<dyn std::error::Error + Sync + Send>;

impl Value {
    fn integer(&self) -> Result<i128> {
        match self {
            Self::Integer(value) => Ok(*value),
            Self::Text(value) => value.trim().parse().map_err(|_| Error::Conversion),
            Self::Float(value) => value.to_string().parse().map_err(|_| Error::Conversion),
            Self::Boolean(value) => Ok(i128::from(*value)),
            _ => Err(Error::Conversion),
        }
    }
}
impl ToSql for Value {
    fn to_sql(
        &self,
        ty: &Type,
        out: &mut bytes::BytesMut,
    ) -> std::result::Result<IsNull, EncodeError> {
        if matches!(self, Self::Null) {
            return Ok(IsNull::Yes);
        }
        if let Kind::Domain(inner) = ty.kind() {
            return self.to_sql(inner, out);
        }
        match self {
            Self::Binary(value) => return value.as_ref().to_sql_checked(ty, out),
            Self::BinaryArray(values) => return values.as_ref().to_sql_checked(ty, out),
            Self::Array(values) => return values.as_ref().to_sql_checked(ty, out),
            _ => {}
        }
        match *ty {
            Type::INT2 => i16::try_from(self.integer()?)?.to_sql_checked(ty, out),
            Type::INT4 => i32::try_from(self.integer()?)?.to_sql_checked(ty, out),
            Type::INT8 => i64::try_from(self.integer()?)?.to_sql_checked(ty, out),
            Type::NUMERIC => {
                let decimal = match self {
                    Self::Text(value) => value.trim().parse::<pg_bigdecimal::BigDecimal>()?,
                    Self::Float(value) if value.is_finite() => value.to_string().parse()?,
                    _ => pg_bigdecimal::BigDecimal::new(
                        pg_bigdecimal::BigInt::from(self.integer()?),
                        0,
                    ),
                };
                // PgNumeric expects a nonnegative decimal scale. Expanding a
                // positive exponent is exact, unlike narrowing via Decimal/f64.
                let (_, scale) = decimal.as_bigint_and_exponent();
                pg_bigdecimal::PgNumeric::new(Some(decimal.with_scale(scale.max(0))))
                    .to_sql_checked(ty, out)
            }
            Type::BOOL => {
                let boolean = match self {
                    Self::Boolean(value) => *value,
                    Self::Integer(1) => true,
                    Self::Integer(0) => false,
                    Self::Text(value) => match value.trim().to_ascii_lowercase().as_str() {
                        "true" | "t" | "1" | "yes" | "y" | "on" => true,
                        "false" | "f" | "0" | "no" | "n" | "off" => false,
                        _ => return Err(Box::new(Error::Conversion)),
                    },
                    _ => return Err(Box::new(Error::Conversion)),
                };
                boolean.to_sql_checked(ty, out)
            }
            Type::FLOAT4 | Type::FLOAT8 => {
                let value = match self {
                    Self::Float(value) => *value,
                    Self::Text(value) => value.trim().parse()?,
                    _ => return Err(Box::new(Error::Conversion)),
                };
                if *ty == Type::FLOAT4 {
                    (value as f32).to_sql_checked(ty, out)
                } else {
                    value.to_sql_checked(ty, out)
                }
            }
            _ => match self {
                Self::Text(value) => value.to_sql_checked(ty, out),
                Self::Integer(value) => value.to_string().to_sql_checked(ty, out),
                Self::Float(value) => value.to_string().to_sql_checked(ty, out),
                Self::Boolean(value) => (if *value { "1" } else { "0" }).to_sql_checked(ty, out),
                _ => Err(Box::new(Error::Conversion)),
            },
        }
    }
    fn accepts(_: &Type) -> bool {
        true
    }
    tokio_postgres::types::to_sql_checked!();
}

#[macro_export]
macro_rules! pg_params {
    ($($value:expr),* $(,)?) => {
        vec![$($crate::database::ToValue::to_value(&$value)),*]
    };
}
pub use crate::pg_params as params;

pub trait Params {
    fn values(self) -> Vec<Value>;
}
impl Params for Vec<Value> {
    fn values(self) -> Vec<Value> {
        self
    }
}
impl Params for [(); 0] {
    fn values(self) -> Vec<Value> {
        Vec::new()
    }
}
macro_rules! arrays {
    ($($n:expr),*) => { $(impl<T: ToValue> Params for [T; $n] {
        fn values(self) -> Vec<Value> { self.iter().map(ToValue::to_value).collect() }
    })* };
}
arrays!(1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16);

#[cfg(test)]
#[path = "../../tests/unit/database/array_parameter_tests.rs"]
mod tests;
