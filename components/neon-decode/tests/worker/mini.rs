// SPDX-License-Identifier: Apache-2.0
//! Python-compatible whitespace, values and template behavior used by the worker.
use neon_decode::mini::render;
use serde_json::json;

#[test]
fn generation_defaults_and_python_values() {
    let prompt = r"{%- if add_generation_prompt -%}{{- '<|im_start|>assistant\n' -}}
        {%- if enable_thinking is defined and enable_thinking is false -%}
        {{- '<think>\n\n</think>\n\n' -}}{%- endif -%}{%- endif -%}";
    let values = "{{ flag|string }}:{{ note|string }}:{{ flag }}:{{ note }}:{{ missing }}";
    for (source, chat, want) in [
        (prompt, json!({"messages":[]}), "<|im_start|>assistant\n<think>\n\n</think>\n\n"),
        (prompt, json!({"messages":[], "enable_thinking":true}), "<|im_start|>assistant\n"),
        (values, json!({"messages":[], "flag":true, "note":null}), "True:None:True:None:"),
        ("a\n  {% if true %}\nb\n  {% endif %}\nc", json!({"messages":[]}), "a\nb\nc"),
    ] {
        assert_eq!(render(source, &chat).unwrap(), want, "{source} {chat}");
    }
    let err = render("{{ raise_exception('boom') }}", &json!({"messages":[]})).unwrap_err();
    assert!(err.contains("boom"), "{err}");
}

#[test]
fn python_json_spacing_escaping_and_sorting() {
    let weather = json!({"name":"weather","note":"<fast> & 'quoted'"});
    for (filter, tool, want) in [
        ("", weather, r#"{"name": "weather", "note": "<fast> & 'quoted'"}"#),
        ("(indent=2)", json!({"a":1,"b":[2,3]}), "{\n  \"a\": 1,\n  \"b\": [\n    2,\n    3\n  ]\n}"),
        ("(ensure_ascii=true)", json!({"note":"é😀 <&"}), r#"{"note": "\u00e9\ud83d\ude00 <&"}"#),
        ("(sort_keys=true)", json!({"b":1,"a":{"d":4,"c":3}}), r#"{"a": {"c": 3, "d": 4}, "b": 1}"#),
    ] {
        let source = ["{{- tool|tojson", filter, " }}"].concat();
        assert_eq!(render(&source, &json!({"messages":[],"tool":tool})).unwrap(), want, "{filter}");
    }
    assert_eq!(render("{{ tool|tojson(true) }}", &json!({"tool":"é"})).unwrap(), r#""\u00e9""#);
}

#[test]
fn adjacent_loop_items_macros_and_namespaces() {
    let source = r"{%- for m in messages[::-1] -%}{{ loop.index0 }}:{{ m.role }}:{{ loop.previtem.role|default('-') }}:
        {{- loop.nextitem.role|default('-') }}:{{ m.content.startswith('<tool') }}:
        {{- m.content.split('</think>')[-1].lstrip('\n') }};{%- endfor -%}";
    let chat = json!({"messages":[
        {"role":"user","content":"hello"},
        {"role":"assistant","content":"<think>\nreason\n</think>\n\nanswer"},
        {"role":"tool","content":"<tool_response>sunny</tool_response>"}
    ]});
    assert_eq!(
        render(source, &chat).unwrap(),
        "0:tool:-:assistant:True:<tool_response>sunny</tool_response>;\
        1:assistant:tool:user:False:answer;2:user:assistant:-:False:hello;"
    );
    let macros = r"{%- set c = namespace(value=0) -%}{%- macro inc() -%}
        {%- set c.value = c.value + 1 -%}{{ c.value }}{%- endmacro -%}
        {%- macro fmt(v) -%}{%- for k, x in v|dictsort -%}{% if not loop.first %},{% endif %}{{ k }}:{{ x }}
        {%- endfor -%}{%- endmacro -%}{{ inc() }}{{ inc() }}:{{ fmt(data) }}";
    assert_eq!(render(macros, &json!({"messages":[],"data":{"b":2,"a":1}})).unwrap(), "12:a:1,b:2");
}
