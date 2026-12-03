// COPIED FROM crates/oneiron/src/connector_key/http_operation.rs @ fc850abbb26
//! Where one call of an HTTP API tool goes: the method, the path under the installed endpoint, and which
//! arguments fill the path, the query and the body.
//!
//! A tool translated from an API document carries one of these in its row, beside its schemas, so the Owner's
//! yes covers where each tool sends, as it covers what it takes. The document is read at register and refresh
//! only; a call never reads it, and never sends anywhere but the endpoint the host installed. Header arguments are
//! not listed here: they ride the input schema's `x-mcp-header` declarations, so the header data class applies to
//! them unchanged.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// The request methods a translated operation may use.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum HttpMethod {
    Get,
    Head,
    Post,
    Put,
    Patch,
    Delete,
}

impl HttpMethod {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Get => "GET",
            Self::Head => "HEAD",
            Self::Post => "POST",
            Self::Put => "PUT",
            Self::Patch => "PATCH",
            Self::Delete => "DELETE",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HttpOperation {
    pub method: HttpMethod,
    /// The path under the installed endpoint, with one `{name}` per path argument. Each argument fills its place
    /// as one percent-encoded segment, so no value can change the path around it. A `{+name}` place (Discovery's
    /// reserved expansion) takes a value with `/` in it, each part one segment, and only a value its
    /// [`reserved_patterns`](Self::reserved_patterns) entry matches whole.
    pub path: String,
    /// The arguments sent as query parameters, in the document's order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub query: Vec<String>,
    /// The header the call's repeat-safe key fills (`Idempotency-Key`), when the operation declares one: a
    /// recovery sends the same key again, so the server makes the effect at most once.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub idempotency_header: Option<String>,
    /// The `body` argument is the JSON request body.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub json_body: bool,
    /// The pattern each `{+name}` place's value must match whole, by the place's argument name: the document's
    /// own `pattern` for that parameter (`^notes/[^/]+/comments/[^/]+$`). A reserved value holds `/`, so without
    /// it a tool admitted for one kind of resource would reach every resource under the endpoint's path (fix
    /// #7981 P1-1). A value it does not match is refused before the URL is built, and a place with no pattern
    /// that compiles is no tool. It is in the admitted row, so a changed pattern is a changed declaration.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub reserved_patterns: BTreeMap<String, String>,
}

impl HttpOperation {
    /// Whether `value` may fill the `{+name}` place `name`: its admitted pattern matches the whole value. A place
    /// with no admitted pattern takes nothing. `pattern_bytes` is `ParseBounds::pattern_bytes`.
    pub fn check_reserved_value(&self, name: &str, value: &str, pattern_bytes: usize) -> Result<(), String> {
        let pattern = self
            .reserved_patterns
            .get(name)
            .ok_or_else(|| format!("the admitted operation has no pattern for {{+{name}}}"))?;
        if compile_reserved_pattern(pattern, pattern_bytes)?.is_match(value) {
            Ok(())
        } else {
            Err(format!("path argument {name} is {value:?}, which its pattern {pattern:?} does not match"))
        }
    }
}

/// `pattern` as a reserved place's value is matched: anchored at both ends, so it matches the whole value or
/// nothing. An error when it does not compile within `pattern_bytes` of compiled size. The pattern compiles by
/// itself first, so it is one whole expression and cannot close the anchoring group (`a)|(.*`).
pub fn compile_reserved_pattern(pattern: &str, pattern_bytes: usize) -> Result<regex::Regex, String> {
    let compile = |expression: &str| {
        regex::RegexBuilder::new(expression)
            .size_limit(pattern_bytes)
            .build()
            .map_err(|_| format!("its pattern {pattern:?} does not compile"))
    };
    compile(pattern)?;
    compile(&format!("^(?:{pattern})$"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bounds::ParseBounds;

    fn operation(pattern: &str) -> HttpOperation {
        HttpOperation {
            method: HttpMethod::Delete,
            path: "/v1/{+name}".to_owned(),
            query: Vec::new(),
            idempotency_header: None,
            json_body: false,
            reserved_patterns: BTreeMap::from([("name".to_owned(), pattern.to_owned())]),
        }
    }

    /// Fix #7981 P1-1: a reserved value is matched whole, and a pattern cannot close the anchoring group.
    #[test]
    fn a_reserved_value_matches_its_pattern_whole_or_is_refused() {
        let bytes = ParseBounds::default().pattern_bytes;
        let op = operation("notes/[^/]+/comments/[^/]+");
        assert!(op.check_reserved_value("name", "notes/a/comments/b", bytes).is_ok());
        assert!(op.check_reserved_value("name", "notes/a/comments/b/../../other", bytes).is_err());
        assert!(op.check_reserved_value("other", "notes/a/comments/b", bytes).is_err());
        assert!(compile_reserved_pattern("a)|(.*", bytes).is_err());
        assert!(compile_reserved_pattern("a{1000}{1000}", 1024).is_err());
    }

    #[test]
    fn the_admitted_row_reads_back_and_refuses_an_unknown_field() {
        let op = operation("x");
        let text = serde_json::to_string(&op).unwrap();
        assert_eq!(serde_json::from_str::<HttpOperation>(&text).unwrap(), op);
        assert!(serde_json::from_str::<HttpOperation>(r#"{"method":"GET","path":"/","extra":1}"#).is_err());
    }
}
