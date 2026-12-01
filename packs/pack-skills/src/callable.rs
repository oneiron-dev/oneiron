// PORTED FROM crates/oneiron/src/skill/call.rs @ fc850abbb26 (lines 143-152 and 225-262)
//! The callable's two pure rules: whether a value lies within a call contract, and the step a call hands its
//! runner (the arguments as one prelude line, then the stored file).

use serde_json::Value as JsonValue;

/// The arguments could not be written as JSON.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ArgumentsNotEncodable;

/// The step a call runs: its arguments as the runner's one prelude line, then its stored file. JSON writing embeds
/// the arguments safely as a JS expression; no host path or binary enters the guest.
pub fn callable_script(args: &JsonValue, source: &str) -> Result<String, ArgumentsNotEncodable> {
    let args = serde_json::to_string(args).map_err(|_| ArgumentsNotEncodable)?;
    Ok(format!("const skillArgs = {args};\n{source}"))
}

/// Whether `value` lies within the contract `shape`: a kind word (`string`, `number`, `integer`, `boolean`,
/// `object`, `array`, `null`), an object of exactly those fields, or a one-item array whose item every element
/// meets. Anything else is outside. Walks its own stack, so a contract of any depth or width is judged whole
/// (FIX 10156); the value is already parsed, so its size bounds the walk.
pub fn matches_shape(value: &JsonValue, shape: &JsonValue) -> bool {
    let mut pending = vec![(value, shape)];
    while let Some((value, shape)) = pending.pop() {
        let matched = match shape {
            JsonValue::String(kind) => match kind.as_str() {
                "string" => value.is_string(),
                "number" => value.is_number(),
                "integer" => value.is_i64() || value.is_u64(),
                "boolean" => value.is_boolean(),
                "object" => value.is_object(),
                "array" => value.is_array(),
                "null" => value.is_null(),
                _ => false,
            },
            JsonValue::Object(fields) => value.as_object().is_some_and(|actual| {
                actual.len() == fields.len()
                    && fields.iter().all(|(name, kind)| {
                        actual.get(name).is_some_and(|item| {
                            pending.push((item, kind));
                            true
                        })
                    })
            }),
            JsonValue::Array(items) if items.len() == 1 => value.as_array().is_some_and(|actual| {
                pending.extend(actual.iter().map(|item| (item, &items[0])));
                true
            }),
            _ => false,
        };
        if !matched {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// A contract deeper than any recursion limit is judged whole (FIX 10156).
    #[test]
    fn a_contract_of_any_depth_is_judged_whole() {
        let nest = |mut value: JsonValue| {
            for _ in 0..10_000 {
                value = JsonValue::Array(vec![value]);
            }
            value
        };
        let (value, shape, wrong) = (nest(json!(1)), nest(json!("integer")), nest(json!("one")));
        assert!(matches_shape(&value, &shape));
        assert!(!matches_shape(&wrong, &shape));
        // serde_json drops deep values with recursion; leak them so the test proves the walk alone.
        std::mem::forget((value, shape, wrong));
    }

    #[test]
    fn an_object_contract_needs_exactly_its_fields() {
        let shape = json!({"a": "string", "b": ["number"]});
        assert!(matches_shape(&json!({"a": "x", "b": [1, 2.5]}), &shape));
        assert!(!matches_shape(&json!({"a": "x"}), &shape));
        assert!(!matches_shape(&json!({"a": "x", "b": [], "c": 1}), &shape));
        assert!(!matches_shape(&json!({"a": "x", "b": ["1"]}), &shape));
        assert!(!matches_shape(&json!([1]), &json!(["number", "number"])));
        assert!(!matches_shape(&json!(1), &json!("float")));
        assert!(!matches_shape(&json!(1), &json!(1)));
    }

    #[test]
    fn the_script_puts_the_arguments_before_the_file() {
        let script = callable_script(&json!({"q": "a\"b</script>"}), "return skillArgs.q;").unwrap();
        assert_eq!(script, "const skillArgs = {\"q\":\"a\\\"b</script>\"};\nreturn skillArgs.q;");
    }
}
