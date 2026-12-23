//! Minimal MiniJinja-backed chat-template rendering.
//!
//! Thin adapter over MiniJinja 2.12 for the pinned Transformers templates:
//!
//! * `Environment::new()` builtins (filters, tests, globals),
//!   macros, adjacent loop items (`loop.previtem`/`nextitem`),
//!   serde deserialization and order-preserving values;
//! * chainable undefined behaviour, so lookups on missing
//!   optional message fields yield undefined instead of errors
//!   (matching upstream chat-template rendering);
//! * `trim_blocks` and `lstrip_blocks` enabled and a single
//!   trailing newline stripped, matching the Jinja configuration
//!   used for chat templates upstream;
//! * the Python-compatibility unknown-method callback from
//!   `minijinja-contrib` (`pycompat`), which supplies the Python
//!   string/dict methods chat templates call (`startswith`,
//!   `endswith`, `split`, `strip`/`lstrip`/`rstrip`, `get`,
//!   `items`, `keys`, `values`, ...);
//! * a custom `tojson` filter producing Python `json.dumps`
//!   spacing (`, ` and `: ` separators, insertion order
//!   preserved, no HTML escaping) instead of upstream
//!   MiniJinja's compact serde_json output with `\u003c`-style
//!   HTML escapes, honouring Transformers' `ensure_ascii`
//!   (default `false`) and `sort_keys` arguments, so both
//!   engines emit identical tool JSON;
//! * a custom `string` filter and output formatter printing
//!   booleans and none the Python way (`True`/`False`/`None`),
//!   matching Jinja2 (`|string` tool arguments in Qwen3.5 and
//!   direct `{{ argument }}` prints in Gemma-4);
//! * a `raise_exception(message)` global that turns the
//!   template's error paths (for example Qwen3.5's
//!   "No messages provided.") into render errors.
//!
//! Everything else is upstream MiniJinja behaviour for the
//! enabled feature set: no template inheritance or includes
//! (`multi_template` is off), no `{% break %}`/`{% continue %}`
//! (`loop_controls` is off), no loader, no custom syntax and no
//! autoescaping (the template is registered without an `.html`
//! name).  Unsupported constructs fail loudly with the upstream
//! parse/render error text wrapped by [`render`].

use minijinja::value::{Kwargs, ValueKind};
use minijinja::{
    escape_formatter, Environment, Error, ErrorKind, UndefinedBehavior, Value as MiniValue,
};
use serde_json::Value as Json;

/// Serializes a MiniJinja value to JSON with Python `json.dumps`
/// spacing and insertion-order preservation, without the HTML
/// escaping upstream MiniJinja's `tojson` filter applies.
///
/// Transformers takes `ensure_ascii` before `indent`. We support those
/// options and `sort_keys=`; reject unsupported keywords rather than
/// quietly changing the wire representation of a tool call.
fn tojson_python(
    value: &MiniValue,
    ensure_ascii: Option<bool>,
    indent: Option<MiniValue>,
    args: Kwargs,
) -> Result<MiniValue, Error> {
    let ensure_ascii = match ensure_ascii {
        Some(b) => b,
        None => args.get::<Option<bool>>("ensure_ascii")?.unwrap_or(false),
    };
    let indent = match indent {
        Some(v) => Some(v),
        None => args.get::<Option<MiniValue>>("indent")?,
    };
    let indent = match indent {
        None => None,
        Some(val) => Some(match bool::try_from(val.clone()) {
            Ok(b) => usize::from(u8::from(b)),
            Err(_) => usize::try_from(val).map_err(|_| Error::new(
                ErrorKind::InvalidOperation, "tojson indent must be a non-negative integer"))?,
        }),
    };
    let sort_keys: Option<bool> = args.get("sort_keys")?;
    args.assert_all_used()?;
    let mut json_value: Json = serde_json::to_value(value).map_err(|err| {
        Error::new(ErrorKind::InvalidOperation, "cannot serialize value to JSON")
            .with_source(err)
    })?;
    if sort_keys.unwrap_or(false) {
        sort_json_keys(&mut json_value);
    }
    let mut rendered = String::new();
    write_json_python(&json_value, indent, ensure_ascii, 0, &mut rendered);
    Ok(MiniValue::from_safe_string(rendered))
}

fn sort_json_keys(j: &mut Json) {
    match j {
        Json::Object(map) => {
            map.sort_keys();
            for val in map.values_mut() {
                sort_json_keys(val);
            }
        }
        Json::Array(items) => {
            for item in items {
                sort_json_keys(item);
            }
        }
        _ => {}
    }
}

fn write_json_string_python(s: &str, ensure_ascii: bool, out: &mut String) {
    if !ensure_ascii {
        out.push_str(&serde_json::to_string(s).unwrap_or_else(|_| "\"\"".to_string()));
        return;
    }
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0c}' => out.push_str("\\f"),
            c if (' '..='~').contains(&c) => out.push(c),
            c => {
                let mut buf = [0u16; 2];
                for unit in c.encode_utf16(&mut buf) {
                    out.push_str(&format!("\\u{unit:04x}"));
                }
            }
        }
    }
    out.push('"');
}

/// The `string` filter with Python `str()` spelling for booleans
/// and none (`True`/`False`/`None`); strings pass through and
/// every other value uses MiniJinja's display, as upstream.
fn string_python(value: &MiniValue) -> MiniValue {
    if let Ok(b) = bool::try_from(value.clone()) {
        return MiniValue::from(if b { "True" } else { "False" });
    }
    if value.is_none() {
        return MiniValue::from("None");
    }
    if value.kind() == ValueKind::String {
        value.clone()
    } else {
        value.to_string().into()
    }
}

fn raise_exception(message: String) -> Result<String, Error> {
    Err(Error::new(ErrorKind::InvalidOperation, message))
}

fn write_json_python(
    j: &Json,
    indent: Option<usize>,
    ensure_ascii: bool,
    level: usize,
    out: &mut String,
) {
    match j {
        Json::Null => out.push_str("null"),
        Json::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Json::Number(n) => out.push_str(&n.to_string()),
        Json::String(s) => write_json_string_python(s, ensure_ascii, out),
        Json::Array(items) => {
            if items.is_empty() {
                out.push_str("[]");
                return;
            }
            out.push('[');
            match indent {
                None => {
                    for (i, item) in items.iter().enumerate() {
                        if i > 0 {
                            out.push_str(", ");
                        }
                        write_json_python(item, None, ensure_ascii, level + 1, out);
                    }
                }
                Some(w) => {
                    let unit = " ".repeat(w);
                    for (i, item) in items.iter().enumerate() {
                        out.push('\n');
                        out.push_str(&unit.repeat(level + 1));
                        write_json_python(item, indent, ensure_ascii, level + 1, out);
                        if i + 1 < items.len() {
                            out.push(',');
                        }
                    }
                    out.push('\n');
                    out.push_str(&unit.repeat(level));
                }
            }
            out.push(']');
        }
        Json::Object(map) => {
            if map.is_empty() {
                out.push_str("{}");
                return;
            }
            out.push('{');
            match indent {
                None => {
                    for (i, (k, val)) in map.iter().enumerate() {
                        if i > 0 {
                            out.push_str(", ");
                        }
                        write_json_string_python(k, ensure_ascii, out);
                        out.push_str(": ");
                        write_json_python(val, None, ensure_ascii, level + 1, out);
                    }
                }
                Some(w) => {
                    let unit = " ".repeat(w);
                    let len = map.len();
                    for (i, (k, val)) in map.iter().enumerate() {
                        out.push('\n');
                        out.push_str(&unit.repeat(level + 1));
                        write_json_string_python(k, ensure_ascii, out);
                        out.push_str(": ");
                        write_json_python(val, indent, ensure_ascii, level + 1, out);
                        if i + 1 < len {
                            out.push(',');
                        }
                    }
                    out.push('\n');
                    out.push_str(&unit.repeat(level));
                }
            }
            out.push('}');
        }
    }
}

fn normalize_chat(chat: &Json) -> crate::Result<Json> {
    match chat {
        Json::Object(map) => {
            let mut out = map.clone();
            out.entry("enable_thinking".to_string())
                .or_insert(Json::Bool(false));
            out.entry("add_generation_prompt".to_string())
                .or_insert(Json::Bool(true));
            Ok(Json::Object(out))
        }
        _ => Err("chat must be a JSON object with a `messages` field".to_string()),
    }
}

/// llama.cpp's OpenAI chat adapter rebuilds the function envelope in this
/// order before rendering. Parameter schemas and call arguments retain wire
/// order. Do not change HF/Stage 1 rendering, where even the envelope is raw.
#[cfg(feature = "qwen35")]
pub(crate) fn render_gguf(source: &str, chat: &Json) -> crate::Result<String> {
    let mut input = chat.clone();
    if let Some(tools) = input.get_mut("tools").and_then(Json::as_array_mut) {
        for item in tools {
            if item["type"] != "function" || !item["function"].is_object() {
                return Err("expected function tool".into());
            }
            let mut function = serde_json::Map::new();
            for key in ["name", "description", "parameters"] {
                if let Some(value) = item["function"].get(key) {
                    function.insert(key.into(), value.clone());
                }
            }
            *item = serde_json::json!({"type":"function", "function":function});
        }
    }
    render(source, &input)
}

/// Render a chat template with MiniJinja against a chat object.
///
/// `chat` is a JSON object carrying at least `messages`, and
/// optionally `tools`, `bos_token`, and any other variables the
/// template references.  Missing `enable_thinking` defaults to
/// `false`; missing `add_generation_prompt` defaults to `true`,
/// matching the generation path. Parse and render
/// failures are returned as `Err` with the upstream MiniJinja
/// error text.
pub fn render(source: &str, chat: &Json) -> crate::Result<String> {
    let normalized = normalize_chat(chat)?;
    let mut env = Environment::new();
    env.set_trim_blocks(true);
    env.set_lstrip_blocks(true);
    env.set_keep_trailing_newline(false);
    env.set_undefined_behavior(UndefinedBehavior::Chainable);
    env.set_unknown_method_callback(minijinja_contrib::pycompat::unknown_method_callback);
    env.add_filter("tojson", tojson_python);
    env.add_filter("string", string_python);
    env.set_formatter(|out, state, value| {
        if let Ok(b) = bool::try_from(value.clone()) {
            let printed = MiniValue::from(if b { "True" } else { "False" });
            return escape_formatter(out, state, &printed);
        }
        if value.is_none() {
            let printed = MiniValue::from("None");
            return escape_formatter(out, state, &printed);
        }
        escape_formatter(out, state, value)
    });
    env.add_function("raise_exception", raise_exception);
    env.add_template("chat", source)
        .map_err(|err| format!("mini template parse error: {err}"))?;
    let template = env
        .get_template("chat")
        .map_err(|err| format!("mini template lookup error: {err}"))?;
    template
        .render(&normalized)
        .map_err(|err| format!("mini template render error: {err}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn render_ok(source: &str, chat: Json) -> String {
        render(source, &chat).unwrap()
    }

    #[test]
    fn generation_prompt_defaults_enable_thinking_false() {
        let source = r##"{%- if add_generation_prompt -%}{{- '<|im_start|>assistant\n' -}}{%- if enable_thinking is defined and enable_thinking is false -%}{{- '<think>\n\n</think>\n\n' -}}{%- endif -%}{%- endif -%}"##;
        assert_eq!(
            render_ok(source, serde_json::json!({"messages": []})),
            "<|im_start|>assistant\n<think>\n\n</think>\n\n"
        );
        assert_eq!(
            render_ok(
                source,
                serde_json::json!({"messages": [], "enable_thinking": true})
            ),
            "<|im_start|>assistant\n"
        );
    }

    #[test]
    fn tojson_override_uses_python_spaces_without_html_escaping() {
        assert_eq!(
            render_ok(
                "{{- tool|tojson }}",
                serde_json::json!({"messages": [], "tool": {"name": "weather", "note": "<fast> & 'quoted'"}})
            ),
            "{\"name\": \"weather\", \"note\": \"<fast> & 'quoted'\"}"
        );
        assert_eq!(
            render_ok(
                "{{- tool|tojson(indent=2) }}",
                serde_json::json!({"messages": [], "tool": {"a": 1, "b": [2, 3]}})
            ),
            "{\n  \"a\": 1,\n  \"b\": [\n    2,\n    3\n  ]\n}"
        );
    }

    #[test]
    fn python_compat_methods_and_adjacent_loop_items() {
        let source = r##"{%- for m in messages[::-1] -%}{{ loop.index0 }}:{{ m.role }}:{{ loop.previtem.role|default('-') }}:{{ loop.nextitem.role|default('-') }}:{{ m.content.startswith('<tool') }}:{{ m.content.split('</think>')[-1].lstrip('\n') }};{%- endfor -%}"##;
        let chat = serde_json::json!({"messages": [
            {"role": "user", "content": "hello"},
            {"role": "assistant", "content": "<think>\nreason\n</think>\n\nanswer"},
            {"role": "tool", "content": "<tool_response>sunny</tool_response>"}
        ]});
        assert_eq!(
            render_ok(source, chat),
            "0:tool:-:assistant:True:<tool_response>sunny</tool_response>;1:assistant:tool:user:False:answer;2:user:assistant:-:False:hello;"
        );
    }

    #[test]
    fn macros_namespaces_and_dictsort() {
        let source = r##"{%- set c = namespace(value=0) -%}{%- macro inc() -%}{%- set c.value = c.value + 1 -%}{{ c.value }}{%- endmacro -%}{%- macro fmt(v) -%}{%- for k, x in v|dictsort -%}{% if not loop.first %},{% endif %}{{ k }}:{{ x }}{%- endfor -%}{%- endmacro -%}{{ inc() }}{{ inc() }}:{{ fmt(data) }}"##;
        let chat = serde_json::json!({"messages": [], "data": {"b": 2, "a": 1}});
        assert_eq!(render_ok(source, chat), "12:a:1,b:2");
    }

    #[test]
    fn tojson_ensure_ascii_and_sort_keys_match_transformers() {
        assert_eq!(render_ok("{{ tool|tojson(true) }}", serde_json::json!({"tool":"é"})),
                   r#""\u00e9""#);
        assert_eq!(
            render_ok(
                "{{- tool|tojson(ensure_ascii=true) }}",
                serde_json::json!({"messages": [], "tool": {"note": "é😀 <&"}})
            ),
            "{\"note\": \"\\u00e9\\ud83d\\ude00 <&\"}"
        );
        assert_eq!(
            render_ok(
                "{{- tool|tojson(sort_keys=true) }}",
                serde_json::json!({"messages": [], "tool": {"b": 1, "a": {"d": 4, "c": 3}}})
            ),
            "{\"a\": {\"c\": 3, \"d\": 4}, \"b\": 1}"
        );
    }

    #[test]
    fn string_filter_and_printing_use_python_bool_and_none() {
        assert_eq!(
            render_ok(
                "{{ flag|string }}:{{ note|string }}:{{ flag }}:{{ note }}:{{ missing }}",
                serde_json::json!({"messages": [], "flag": true, "note": null})
            ),
            "True:None:True:None:"
        );
    }

    #[test]
    fn raise_exception_becomes_render_error() {
        let err = render(
            "{{ raise_exception('boom') }}",
            &serde_json::json!({"messages": []}),
        )
        .unwrap_err();
        assert!(err.contains("boom"), "unexpected error: {err}");
    }

    #[test]
    fn trim_blocks_end_to_end() {
        assert_eq!(
            render_ok(
                "a\n  {% if true %}\nb\n  {% endif %}\nc",
                serde_json::json!({"messages": []})
            ),
            "a\nb\nc"
        );
    }
}
