// SPDX-License-Identifier: Apache-2.0
//! The 12 keys of `params` (rule page 4.2) and their checks: B1 (no key outside the 12), M2 (lower ends and
//! relations only; no top on a knob that only costs time) and N2 (`min_len_bytes` at least the stride).
use serde_json::{Map, Value};

/// Wire code of a key outside the 12 (4.1, B1). The refusal names the key.
pub const UNKNOWN_PARAM: &str = "unknown_param";
/// Wire code of a value of the wrong JSON type or outside its range. The refusal names the key.
pub const INVALID_INPUT: &str = "invalid_input";
/// Wire code of a mode this worker cannot run for the loaded model: its detokenizer cannot give a token's
/// bytes in mid-sequence context (N3 a), so the mode is refused for that model by name.
pub const UNSUPPORTED_MODE: &str = "unsupported_mode";

/// The 12 keys in the order of the table of 4.2; [`Params::to_json`] echoes them in this order.
pub const PARAM_KEYS: [&str; 12] = [
    "suffix_window_bytes", "min_len_bytes", "len_ramp_bytes", "lookahead_bytes", "max_tied_hits",
    "max_hits_examined", "policy", "recency_gamma", "lam_max", "entropy_gate", "base", "uncert_scale",
];

/// The largest `suffix_window_bytes` this runtime takes (M2: a top of our own, from a buffer). The cursor of a
/// session holds its last bytes in memory so that a later update may widen the window to any value taken
/// here; it holds this many (and at most twice this many between two compactions). `min_len_bytes` is bound
/// by `suffix_window_bytes` and so by this top as well.
pub const MAX_SUFFIX_WINDOW_BYTES: u32 = 1 << 20;

/// The largest `lookahead_bytes`, `max_tied_hits` and `max_hits_examined` this runtime takes (M2: a top of our
/// own, from an integer's width). The seam carries byte counts and hit counts as `u32`
/// ([`crate::index::ExactText::turn_bytes`], [`crate::index::LookupStats`]); each step's memory grows with the
/// hits the index really holds, never with the value asked.
pub const MAX_COUNT: u32 = u32::MAX;

/// Why a request of the mode is refused: the wire code and a detail text that names the key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModeError {
    code: &'static str,
    key: Option<String>,
    detail: String,
}

impl ModeError {
    pub(crate) fn new(code: &'static str, key: Option<&str>, detail: String) -> Self {
        Self { code, key: key.map(str::to_owned), detail }
    }

    pub(crate) fn invalid(key: &str, detail: String) -> Self { Self::new(INVALID_INPUT, Some(key), detail) }

    pub(crate) fn unsupported(detail: String) -> Self { Self::new(UNSUPPORTED_MODE, None, detail) }

    /// The wire code: [`UNKNOWN_PARAM`], [`INVALID_INPUT`] or [`UNSUPPORTED_MODE`].
    pub fn code(&self) -> &'static str { self.code }

    /// The key the refusal names, if it names one.
    pub fn key(&self) -> Option<&str> { self.key.as_deref() }

    /// The detail text of the refusal; it names the key and the value or bound it met.
    pub fn detail(&self) -> &str { &self.detail }
}

impl std::fmt::Display for ModeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { write!(f, "{}: {}", self.code, self.detail) }
}

impl std::error::Error for ModeError {}

impl From<ModeError> for String {
    fn from(error: ModeError) -> Self { error.to_string() }
}

/// `policy` (4.2): the rank weight of 4.5 step 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Policy {
    /// `w(rank) = recency_gamma ^ rank`.
    NewestWins,
    /// `w(rank) = 1`.
    Uniform,
}

impl Policy {
    /// The wire name.
    pub fn name(self) -> &'static str {
        match self {
            Self::NewestWins => "newest_wins",
            Self::Uniform => "uniform",
        }
    }
}

/// The effective values of the 12 keys of 4.2.
#[derive(Clone, Debug, PartialEq)]
pub struct Params {
    pub suffix_window_bytes: u32,
    pub min_len_bytes: u32,
    pub len_ramp_bytes: f64,
    pub lookahead_bytes: u32,
    pub max_tied_hits: u32,
    pub max_hits_examined: u32,
    pub policy: Policy,
    pub recency_gamma: f64,
    pub lam_max: f64,
    pub entropy_gate: bool,
    pub base: f64,
    pub uncert_scale: f64,
}

impl Default for Params {
    /// The defaults of 4.2 (M2: no default changes).
    fn default() -> Self {
        Self {
            suffix_window_bytes: 128,
            min_len_bytes: 16,
            len_ramp_bytes: 12.0,
            lookahead_bytes: 64,
            max_tied_hits: 16,
            max_hits_examined: 256,
            policy: Policy::NewestWins,
            recency_gamma: 0.35,
            lam_max: 0.85,
            entropy_gate: true,
            base: 0.45,
            uncert_scale: 0.55,
        }
    }
}

impl Params {
    /// The params of a session open: `None`, JSON `null` and `{}` give the defaults; any other value must be a
    /// JSON object whose keys are among the 12.
    pub fn from_json(params: Option<&Value>) -> Result<Self, ModeError> { Self::default().updated(params) }

    /// A session-time update: the keys of `update` over these values, checked as at open. `self` is unchanged.
    pub fn updated(&self, update: Option<&Value>) -> Result<Self, ModeError> {
        let object = match update {
            None | Some(Value::Null) => return Ok(self.clone()),
            Some(Value::Object(object)) => object,
            Some(other) => {
                return Err(ModeError::invalid("params", format!("`params` must be a JSON object, not {other}")))
            }
        };
        // B1: a key outside the 12 is refused by name before any value is read (`scope_ids`, `scopes`,
        // `agreement` and `agreement_floor` among them).
        if let Some(key) = object.keys().find(|key| !PARAM_KEYS.contains(&key.as_str())) {
            return Err(ModeError::new(UNKNOWN_PARAM, Some(key), format!(
                "`{key}` is not a key of the params of {}", super::MODE)));
        }
        let mut p = self.clone();
        for (key, value) in object {
            match key.as_str() {
                "suffix_window_bytes" => p.suffix_window_bytes = integer(key, value, 16, MAX_SUFFIX_WINDOW_BYTES)?,
                "min_len_bytes" => p.min_len_bytes = integer(key, value, 4, MAX_SUFFIX_WINDOW_BYTES)?,
                "len_ramp_bytes" => p.len_ramp_bytes = float(key, value, Bound::AtLeast(1.0), None)?,
                "lookahead_bytes" => p.lookahead_bytes = integer(key, value, 8, MAX_COUNT)?,
                "max_tied_hits" => p.max_tied_hits = integer(key, value, 1, MAX_COUNT)?,
                "max_hits_examined" => p.max_hits_examined = integer(key, value, 1, MAX_COUNT)?,
                "policy" => p.policy = match value.as_str() {
                    Some("newest_wins") => Policy::NewestWins,
                    Some("uniform") => Policy::Uniform,
                    _ => return Err(ModeError::invalid(key, format!(
                        "`policy` must be \"newest_wins\" or \"uniform\", not {value}"))),
                },
                "recency_gamma" => p.recency_gamma = float(key, value, Bound::Above(0.0), Some(1.0))?,
                "lam_max" => p.lam_max = float(key, value, Bound::AtLeast(0.0), Some(0.99))?,
                "entropy_gate" => p.entropy_gate = value.as_bool().ok_or_else(|| ModeError::invalid(key, format!(
                    "`entropy_gate` must be a JSON boolean, not {value}")))?,
                "base" => p.base = float(key, value, Bound::AtLeast(0.0), Some(1.0))?,
                "uncert_scale" => p.uncert_scale = float(key, value, Bound::AtLeast(0.0), Some(1.0))?,
                _ => unreachable!("the keys were checked above"),
            }
        }
        // The two relations of 4.2. The refusal names the key of the update when only one of the pair is in it.
        if p.min_len_bytes > p.suffix_window_bytes {
            let key = if object.contains_key("suffix_window_bytes") && !object.contains_key("min_len_bytes") {
                "suffix_window_bytes"
            } else {
                "min_len_bytes"
            };
            return Err(ModeError::invalid(key, format!("`{key}`: min_len_bytes {} is above suffix_window_bytes {}",
                p.min_len_bytes, p.suffix_window_bytes)));
        }
        if p.max_hits_examined < p.max_tied_hits {
            let key = if object.contains_key("max_tied_hits") && !object.contains_key("max_hits_examined") {
                "max_tied_hits"
            } else {
                "max_hits_examined"
            };
            return Err(ModeError::invalid(key, format!("`{key}`: max_hits_examined {} is below max_tied_hits {}",
                p.max_hits_examined, p.max_tied_hits)));
        }
        Ok(p)
    }

    /// N2: `min_len_bytes` below the largest stride of the attached parts of the granted scopes is refused, at
    /// session open and at a parameter update; the refusal names the key and the stride it met.
    pub fn check_stride(&self, max_stride: u32) -> Result<(), ModeError> {
        if self.min_len_bytes < max_stride {
            return Err(ModeError::invalid("min_len_bytes", format!(
                "`min_len_bytes` {} is below the stride {max_stride} of an attached part of the granted scopes",
                self.min_len_bytes)));
        }
        Ok(())
    }

    /// The echo of the session-open reply (4.1): all 12 keys with their effective values, in the table's
    /// order; ints as JSON integers, floats as JSON floats.
    pub fn to_json(&self) -> Value {
        let mut m = Map::new();
        m.insert("suffix_window_bytes".into(), self.suffix_window_bytes.into());
        m.insert("min_len_bytes".into(), self.min_len_bytes.into());
        m.insert("len_ramp_bytes".into(), self.len_ramp_bytes.into());
        m.insert("lookahead_bytes".into(), self.lookahead_bytes.into());
        m.insert("max_tied_hits".into(), self.max_tied_hits.into());
        m.insert("max_hits_examined".into(), self.max_hits_examined.into());
        m.insert("policy".into(), self.policy.name().into());
        m.insert("recency_gamma".into(), self.recency_gamma.into());
        m.insert("lam_max".into(), self.lam_max.into());
        m.insert("entropy_gate".into(), self.entropy_gate.into());
        m.insert("base".into(), self.base.into());
        m.insert("uncert_scale".into(), self.uncert_scale.into());
        Value::Object(m)
    }
}

/// An int key takes a JSON integer only: not a bool, not a float such as `16.0`.
fn integer(key: &str, value: &Value, low: u32, top: u32) -> Result<u32, ModeError> {
    let n = match value {
        Value::Number(n) if n.is_u64() => n.as_u64().unwrap_or(u64::MAX),
        Value::Number(n) if n.is_i64() => {
            return Err(ModeError::invalid(key, format!("`{key}` {n} is below its lower end {low}")))
        }
        _ => return Err(ModeError::invalid(key, format!("`{key}` must be a JSON integer, not {value}"))),
    };
    if n < u64::from(low) {
        return Err(ModeError::invalid(key, format!("`{key}` {n} is below its lower end {low}")));
    }
    if n > u64::from(top) {
        return Err(ModeError::invalid(key, format!(
            "`{key}` {n} is above the largest value this worker takes, {top}")));
    }
    Ok(n as u32)
}

enum Bound {
    AtLeast(f64),
    Above(f64),
}

/// A float key takes a JSON integer or a JSON float, finite.
fn float(key: &str, value: &Value, low: Bound, high: Option<f64>) -> Result<f64, ModeError> {
    let x = match value {
        Value::Number(n) => n.as_f64().filter(|x| x.is_finite()),
        _ => None,
    }
    .ok_or_else(|| ModeError::invalid(key, format!("`{key}` must be a finite JSON number, not {value}")))?;
    let below = match low {
        Bound::AtLeast(l) => (x < l).then(|| format!("`{key}` {x} is below its lower end {l}")),
        Bound::Above(l) => (x <= l).then(|| format!("`{key}` {x} must be above {l}")),
    };
    if let Some(detail) = below {
        return Err(ModeError::invalid(key, detail));
    }
    if let Some(h) = high.filter(|&h| x > h) {
        return Err(ModeError::invalid(key, format!("`{key}` {x} is above its upper end {h}")));
    }
    Ok(x)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn defaults_echo_in_table_order() {
        let p = Params::from_json(Some(&json!({}))).unwrap();
        assert_eq!(p, Params::default());
        let echo = p.to_json();
        let keys: Vec<&str> = echo.as_object().unwrap().keys().map(String::as_str).collect();
        assert_eq!(keys, PARAM_KEYS);
        assert_eq!(serde_json::to_string(&echo).unwrap(), concat!(
            r#"{"suffix_window_bytes":128,"min_len_bytes":16,"len_ramp_bytes":12.0,"lookahead_bytes":64,"#,
            r#""max_tied_hits":16,"max_hits_examined":256,"policy":"newest_wins","recency_gamma":0.35,"#,
            r#""lam_max":0.85,"entropy_gate":true,"base":0.45,"uncert_scale":0.55}"#));
    }

    #[test]
    fn integer_keys_take_integers_only() {
        for bad in [json!(16.0), json!(true), json!("16"), json!(null), json!([16])] {
            let e = Params::from_json(Some(&json!({"min_len_bytes": bad}))).unwrap_err();
            assert_eq!((e.code(), e.key()), (INVALID_INPUT, Some("min_len_bytes")), "{e}");
        }
        let e = Params::from_json(Some(&json!({"lookahead_bytes": -1}))).unwrap_err();
        assert_eq!(e.key(), Some("lookahead_bytes"));
        let p = Params::from_json(Some(&json!({"len_ramp_bytes": 3}))).unwrap();
        assert_eq!(p.to_json()["len_ramp_bytes"].to_string(), "3.0");
    }
}
