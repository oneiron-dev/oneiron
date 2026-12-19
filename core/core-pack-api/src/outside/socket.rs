//! The socket terms a named endpoint can offer, independently of its HTTP transport.

use super::named::words;
use core_base::register::Refusal;
use core_decls::setting::Value;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Rotation must precede expiry and at least one request must be allowed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "Fields")]
pub struct SocketTerms {
    pub rotate_ms: u32,
    pub lifetime_ms: u32,
    pub max_active: u32,
    pub stream_lanes: bool,
}

/// Both a setting and a serialized offer pass through the same range checks.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Fields {
    rotate_ms: u32,
    lifetime_ms: u32,
    max_active: u32,
    stream_lanes: bool,
}

impl TryFrom<Fields> for SocketTerms {
    type Error = Refusal;

    fn try_from(fields: Fields) -> Result<Self, Refusal> {
        let Fields {
            rotate_ms,
            lifetime_ms,
            max_active,
            stream_lanes,
        } = fields;
        if rotate_ms == 0 || rotate_ms >= lifetime_ms || max_active == 0 {
            return Err(Refusal::new(
                words::SHAPE,
                "socket terms require a positive rotation before expiry and a positive active limit",
            ));
        }
        Ok(Self {
            rotate_ms,
            lifetime_ms,
            max_active,
            stream_lanes,
        })
    }
}

impl SocketTerms {
    /// Read exactly the four fields, without coercing other setting values.
    pub fn parse(value: &Value) -> Result<Self, Refusal> {
        let malformed = || {
            Refusal::new(
                words::SHAPE,
                "a socket offer needs three integers and a stream flag",
            )
        };
        let map = value
            .as_map()
            .filter(|m| m.len() == 4)
            .ok_or_else(malformed)?;
        let number = |key: &str| {
            map.get(key)
                .and_then(Value::as_int)
                .and_then(|n| u32::try_from(n).ok())
                .ok_or_else(malformed)
        };
        Fields {
            rotate_ms: number("rotate_ms")?,
            lifetime_ms: number("lifetime_ms")?,
            max_active: number("max_active")?,
            stream_lanes: map
                .get("stream_lanes")
                .and_then(Value::as_bool)
                .ok_or_else(malformed)?,
        }
        .try_into()
    }

    /// The canonical map used both for storage and for the endpoint digest.
    pub fn value(&self) -> Value {
        Value::Map(BTreeMap::from([
            ("rotate_ms".into(), Value::Int(self.rotate_ms.into())),
            ("lifetime_ms".into(), Value::Int(self.lifetime_ms.into())),
            ("max_active".into(), Value::Int(self.max_active.into())),
            ("stream_lanes".into(), Value::Bool(self.stream_lanes)),
        ]))
    }
}
