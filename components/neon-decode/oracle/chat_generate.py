
# Gate 2 golden generator: HF transformers/jinja2 rendering + tokenizers 0.22.2 encoding.
# Reads the six local NEON_* paths used by measure.sh,
# verifies template_sha256/tokenizer_sha256, writes tests/fixtures/chat.json.
# Reproduce: uv venv .venv-gate2 --python 3.11 && uv pip install --only-binary=:all: --python .venv-gate2/bin/python "transformers==5.5.0" "jinja2==3.1.6" "tokenizers==0.22.2" "minijinja==2.12.0"
# then: .venv-gate2/bin/python out/neon-decode-seam-v2/oracle/chat_generate.py
import copy
import hashlib
import json
import os
import struct
from pathlib import Path

# Pinned assets: (name, repo, commit, tokenizer_file, template_file, tokenizer_sha256, template_sha256, bos_token)
ASSETS = [
    ("qwen3", "Qwen/Qwen3-0.6B", "c1899de289a04d12100db370d81485cdf75e47ca", "tokenizer.json", "tokenizer_config.json",
     "aeb13307a71acd8fe81861d94ad54ab689df773318809eed3cbe794b4492dae4",
     "a55ee1b1660128b7098723e0abcd92caa0788061051c62d51cbe87d9cf1974d8", ""),
    ("qwen35", "Qwen/Qwen3.5-0.8B", "2fc06364715b967f1860aea9cf38778875588b17", "tokenizer.json", "chat_template.jinja",
     "5f9e4d4901a92b997e463c1f46055088b6cca5ca61a6522d1b9f64c4bb81cb42",
     "273d8e0e683b885071fb17e08d71e5f2a5ddfb5309756181681de4f5a1822d80", ""),
    ("gemma4", "mlx-community/gemma-4-26B-A4B-it-qat-4bit", "0e3cbab38ce568cf6e23543010d08d03b731910c", "tokenizer.json", "chat_template.jinja",
     "cc8d3a0ce36466ccc1278bf987df5f71db1719b9ca6b4118264f45cb627bfe0f",
     "94899c0f917d93f6fe81c95744d1e8ddab2d21d39228d2e4aec1fb2a25bff413", "<bos>"),
]

def find_asset(repo, commit, filename, short):
    # Same six local inputs as measure.sh. The caller verifies their hashes.
    field = "TOKENIZER" if filename == "tokenizer.json" else "TEMPLATE"
    return Path(os.environ[f"NEON_{short.upper()}_{field}"])

def sha256_bytes(b):
    return hashlib.sha256(b).hexdigest()

def template_source(path):
    # Mirror src/prompt.rs::source()
    s = path.read_text(encoding="utf-8")
    t = s.lstrip()
    if t.startswith('{"') or t.startswith("{\n"):
        return json.loads(s)["chat_template"]
    return s

def ids_sha256(ids):
    return hashlib.sha256(b"".join(struct.pack("<I", i) for i in ids)).hexdigest()

# ---- tool schemas ----
ORIGINAL_TOOLS = [{"function": {"description": "Current temperature", "name": "weather",
    "parameters": {"properties": {"city": {"description": "City", "type": "string"}}, "required": ["city"], "type": "object"}}, "type": "function"}]

SEARCH_TOOL = {
    "type": "function",
    "function": {
        "name": "weather_search",
        "description": "Search weather <live> & 'current' \"conditions\" สำหรับ 東京",
        "parameters": {
            "type": "object",
            "properties": {
                "query": {"type": "string", "description": "City <name> & รหัส"},
                "meta": {"type": "object", "description": "Where & when <meta>",
                         "properties": {"city": {"type": "string", "description": "City 日本語"},
                                        "note": {"type": "string", "description": "Note ไทย <n>"}},
                         "required": ["city"]},
                "tags": {"type": "array", "description": "Labels ไทย & <tags>", "items": {"type": "string"}},
                "unit": {"type": "string", "description": "Unit <u> & 単位", "enum": ["celsius<°>", "fahrenheit & ไทย"]},
                "alerts": {"type": "array", "description": "Alerts <a>",
                           "items": {"type": "object",
                                     "properties": {"level": {"type": "string", "description": "Level"},
                                                  "msg": {"type": "string", "description": "Message ไทย"}},
                                     "required": ["level"]}},
                "note_opt": {"type": "string", "nullable": True, "description": "Optional ไทย note"},
            },
            "required": ["query", "meta"],
        },
    },
}

LOOKUP_TOOL = {
    "type": "function",
    "function": {
        "name": "lookup",
        "description": "Lookup <city> & ไทย weather",
        "parameters": {"type": "object",
                       "properties": {"city": {"type": "string", "description": "City <name>"}},
                       "required": ["city"]},
    },
}

UNICODE_TEXT = "\u0e01\u0e34 de\u0301j\u00e0 \u96ea \u0667"

NESTED_ARGS = {
    "query": "Tokyo 東京 & a < b & 'c' \"quoted\" \nsecond line ไทย 🍜",
    "meta": {"city": "Tokyo 東京", "note": "Thai ไทย > cafe & <bar> 'x'"},
    "tags": ["<hot>", "กรุงเทพฯ & 'humid'", "emoji 😀"],
    "unit": "celsius<°>",
    "limit": 3,
    "flag": True,
    "note": None,
    "temp_c": 36.5,
}

def original_cases():
    # Exact chats of the 3 original cases per model (enable_thinking=false as in the original params()).
    return [
        ("probe", False, {"messages": [{"content": "Reply with one word.", "role": "user"}]}),
        ("tools", False, {"messages": [{"content": "Use local tools.", "role": "system"},
                                       {"content": "Temperature in Paris?", "role": "user"}],
                          "tools": copy.deepcopy(ORIGINAL_TOOLS)}),
        ("unicode", False, {"messages": [{"content": UNICODE_TEXT, "role": "user"}]}),
    ]

def multi_turn_chat():
    return {"messages": [
        {"role": "system", "content": "You are concise. <ignore> & 'quotes' 日本語"},
        {"role": "user", "content": "Plan <Tokyo> & Kyoto ไทย?"},
        {"role": "assistant", "content": "<think>\nFirst plan: trains & <weather> 日本語\n</think>\n\n<|channel>thought\nsecret <draft>\n<channel|>Draft <answer>: trains first, then ホテル & ไทย food."},
        {"role": "user", "content": "Now check กรุงเทพฯ food & 日本語 weather."},
        {"role": "assistant", "reasoning_content": "Second <search> & ไทย", "content": "Checking กรุงเทพฯ restaurants & 東京 hotels 🍜."},
        {"role": "user", "content": "Summarize <both> & add 'final' ไทย note."},
    ]}

def tool_loop_nested_chat():
    return {
        "messages": [
            {"role": "system", "content": "Use tools <carefully> & cite sources. 日本語で。"},
            {"role": "user", "content": "Weather in 東京 & กรุงเทพฯ <today>? 'please'"},
            {"role": "assistant", "content": "", "reasoning_content": "Need <live> data & ไทย forecast.",
             "tool_calls": [{"id": "call_1", "type": "function",
                             "function": {"name": "weather_search", "arguments": copy.deepcopy(NESTED_ARGS)}}]},
            {"role": "tool", "name": "weather_search", "tool_call_id": "call_1",
             "content": "Result <sunny> & 36.5°C กรุงเทพฯ 'hot' 🍜 \"ok\"\nsecond line ไทย"},
            {"role": "user", "content": "Summarize <result> & add ไทย note."},
        ],
        "tools": [copy.deepcopy(SEARCH_TOOL)],
    }

def tools_no_system_chat(model):
    if model == "qwen3":
        assistant = {"role": "assistant", "content": "Looking up <now> & ไทย.",
                     "tool_calls": [{"name": "lookup", "arguments": "{\"city\": \"Paris <FR> & ไทย\"}"}]}
        toolmsg = {"role": "tool", "content": "Paris <FR>: 21.5°C & <sunny> กรุงเทพฯ 'ok'"}
        messages = [{"role": "user", "content": "Lookup <Paris> & ไทย weather?"},
                    assistant, toolmsg]
    elif model == "qwen35":
        assistant = {"role": "assistant", "content": "Looking up <now> & ไทย.",
                     "tool_calls": [{"name": "lookup", "arguments": {"city": "Paris <FR> & ไทย"}}]}
        toolmsg = {"role": "tool", "name": "lookup", "tool_call_id": "call_lookup",
                   "content": "Paris <FR>: 21.5°C & <sunny> กรุงเทพฯ 'ok'"}
        messages = [{"role": "user", "content": "Lookup <Paris> & ไทย weather?"},
                    assistant, toolmsg]
    else:  # Gemma: function-wrapped, raw string arguments and OpenAI role:tool
        assistant = {"role": "assistant", "content": "Looking up <now> & ไทย.",
                     "tool_calls": [{"id": "call_lookup", "type": "function",
                                     "function": {"name": "lookup", "arguments": '{"city": "Paris <FR> & ไทย"}'}}]}
        toolmsg = {"role": "tool", "tool_call_id": "call_lookup",
                   "content": "Paris <FR>: 21.5°C & <sunny> กรุงเทพฯ 'ok'"}
        messages = [{"role": "user", "content": "Lookup <Paris> & ไทย weather?"}, assistant, toolmsg]
    return {"messages": messages, "tools": [copy.deepcopy(LOOKUP_TOOL)]}

def thinking_on_chat():
    return {"messages": [{"role": "user", "content": "Think <hard> & ไทย reasoning? 日本語"}]}

def thinking_on_multi_turn_chat():
    return {"messages": [
        {"role": "system", "content": "You are <careful> & ไทย."},
        {"role": "user", "content": "Draft <plan> & 日本語?"},
        {"role": "assistant", "reasoning_content": "Draft <plan> & กรุงเทพ", "content": "Draft <answer> ไทย."},
        {"role": "user", "content": "Final <answer> & 'one line'?"},
    ]}

def tool_loop_parallel_chat(model):
    tools = [copy.deepcopy(SEARCH_TOOL), copy.deepcopy(LOOKUP_TOOL)]
    if model == "qwen3":
        calls = [
            {"id": "call_a", "type": "function",
             "function": {"name": "weather_search", "arguments": {"query": "Tokyo <JP> & ไทย", "meta": {"city": "Tokyo 東京", "note": "<hot> & humid"}}}},
            {"name": "lookup", "arguments": "{\"city\": \"Paris <FR>\"}"},
        ]
        toolmsgs = [{"role": "tool", "content": "Tokyo <sunny> & 36.5°C ไทย"},
                    {"role": "tool", "content": "Paris <rain> & กรุงเทพฯ"}]
    elif model == "qwen35":
        calls = [
            {"id": "call_a", "type": "function",
             "function": {"name": "weather_search", "arguments": {"query": "Tokyo <JP> & ไทย", "meta": {"city": "Tokyo 東京", "note": "<hot> & humid"}}}},
            {"id": "call_b", "type": "function",
             "function": {"name": "lookup", "arguments": {"city": "Paris <FR> & ไทย"}}},
        ]
        toolmsgs = [{"role": "tool", "name": "weather_search", "tool_call_id": "call_a", "content": "Tokyo <sunny> & 36.5°C ไทย"},
                    {"role": "tool", "name": "lookup", "tool_call_id": "call_b", "content": "Paris <rain> & กรุงเทพฯ"}]
    else:  # gemma4: dict-arg call + string-arg call; tool results as mapping and as text-parts sequence
        calls = [
            {"id": "call_a", "type": "function",
             "function": {"name": "weather_search", "arguments": {"query": "Tokyo <JP> & ไทย", "meta": {"city": "Tokyo 東京", "note": "<hot> & humid"}}}},
            {"id": "call_b", "type": "function",
             "function": {"name": "lookup", "arguments": "{\"city\": \"Paris <FR> & ไทย\"}"}},
        ]
        # NOTE: a dict tool content would crash HF Jinja2 here ('dict is sequence' iterates keys);
        # the mapping-response branch is walked via legacy tool_responses in model_specific instead.
        toolmsgs = [
            {"role": "tool", "name": "weather_search", "tool_call_id": "call_a",
             "content": "Tokyo <sunny> & 36.5°C ไทย"},
            {"role": "tool", "name": "lookup", "tool_call_id": "call_b",
             "content": [{"type": "text", "text": "Paris <rain> & "}, {"type": "text", "text": "กรุงเทพฯ 🍜"}]},
        ]
    return {"messages": [
        {"role": "user", "content": "Compare <Tokyo> & Paris ไทย weather?"},
        {"role": "assistant", "content": "", "reasoning_content": "Parallel <checks> & 日本語", "tool_calls": calls},
    ] + toolmsgs, "tools": tools}

def content_parts_chat(model):
    if model == "qwen3":
        # Non-string content branch: content is discarded ('') by the Qwen3 template.
        return {"messages": [
            {"role": "system", "content": "You are <helper> & ไทย."},
            {"role": "user", "content": [{"type": "text", "text": "Describe <image> & ไทย"}]},
            {"role": "assistant", "content": [{"type": "text", "text": "An <image> & 日本語"}]},
            {"role": "user", "content": "Now <final> & final ไทย?"},
        ]}
    if model == "qwen35":
        return {"messages": [
            {"role": "system", "content": [{"type": "text", "text": " You are vision <helper> & ไทย. "}]},
            {"role": "user", "content": [{"type": "text", "text": "Describe <image> & ไทย "},
                                          {"type": "image_url", "image_url": {"url": "https://example/<x>.png"}},
                                          {"type": "video", "video": "https://example/<v>.mp4"},
                                          {"type": "text", "text": " in <detail> & 日本語"}]},
            {"role": "assistant", "content": "I see <media> & ไทย detail."},
            {"role": "user", "content": "Now <final> & final ไทย?"},
        ]}
    # Gemma: system sequence, image/audio/video, channel strip, consecutive assistant.
    return {"messages": [
        {"role": "system", "content": [{"text": "You are <helper> "}, {"text": "& ไทย."}]},
        {"role": "user", "content": [{"type": "text", "text": "Describe <pic> & ไทย 🖼"},
                                      {"type": "image"}, {"type": "audio"}, {"type": "video"}]},
        {"role": "assistant", "content": [{"type": "text", "text": "<|channel>thought\nsecret <x>\n<channel|>Model <answer> & 日本語"}]},
        {"role": "assistant", "content": "Follow-up <model> & กรุงเทพฯ note."},
        {"role": "user", "content": "Now <final> & final ไทย?"},
    ]}

def continuation(model):
    chat = tools_no_system_chat(model)
    call = chat['messages'][1]
    call['content'] = None if model == 'qwen35' else ''
    call['reasoning' if model == 'gemma4' else 'reasoning_content'] = 'Use the forecast.'
    chat['messages'].append({'role': 'assistant', 'content': '<think>\nCompare\n</think>\n\nParis: 21.5°C.'})
    return chat


def pending(model):
    # Ending on an unanswered call opens a response block in Gemma.
    fn = {'name': 'status'}
    if model != 'qwen35':
        fn['arguments'] = {}
    return {'messages': [
        {'role': 'user', 'content': 'Check the job.'},
        {'role': 'assistant', 'content': '', 'tool_calls': [{'function': fn}]},
    ], 'tools': [{'type': 'function', 'function': {'name': 'status', 'description': 'Read status'}}]}


def specific(model):
    if model == 'gemma4':
        # Native response blocks, developer role, response declaration, legacy
        # flattened object schema and mixed array item types.
        chat = tools_no_system_chat(model)
        chat['messages'].insert(0, {'role':'developer', 'content':'Answer briefly.'})
        del chat['messages'][-1]
        chat['messages'][-1]['tool_responses'] = [{'name':'lookup', 'response': {
            'details': {'city':'Paris <FR>', 'tags':['晴', 'ไทย']}, 'temp_c':21.5}}]
        fn = chat['tools'][0]['function']
        fn['response'] = {'description':'Temperature', 'type':'object'}
        fn['parameters']['properties'].update({
            'data': {'type':'object', 'id':{'type':'string'}},
            'samples': {'type':'array', 'items':{'type':['string','number'], 'maxItems':3}},
        })
        return chat
    if model == 'qwen35':
        return {'messages': [
            {'role':'user', 'content':[{'type':'image'}, {'type':'image'}, {'type':'video'},
                                       {'type':'text', 'text':'Describe these.'}]},
            {'role':'assistant', 'content':'<think>\nInspect\n</think>\n\nDone.'},
            {'role':'user', 'content':'<tool_response>metadata</tool_response>'},
        ]}
    return {'messages': [
        {'role':'user', 'content':'Look it up.'},
        {'role':'system', 'content':'Interleaved system instruction.'},
        {'role':'assistant', 'content':'<think>\nFind data\n</think>\n\nReady.'},
        {'role':'user', 'content':'<tool_response>metadata</tool_response>'},
    ]}


def build_cases(model):
    cases = list(original_cases())
    cases.append(("multi_turn", False, multi_turn_chat()))
    cases.append(("tool_loop_nested", False, tool_loop_nested_chat()))
    cases.append(("tools_no_system", False, tools_no_system_chat(model)))
    cases.append(("thinking_on", True, thinking_on_chat()))
    cases.append(("thinking_on_multi_turn", True, thinking_on_multi_turn_chat()))
    cases.append(("tool_loop_parallel", False, tool_loop_parallel_chat(model)))
    cases.append(("content_parts", False, content_parts_chat(model)))
    cases.append(("tool_continuation", True, continuation(model)))
    cases.append(("pending_tool", False, pending(model)))
    cases.append(("model_specific", False, specific(model)))
    return cases

def render_hf_transformers(template, chat, enable_thinking, bos_token, add_vision_id):
    from transformers.utils.chat_template_utils import render_jinja_template
    rendered, _indices = render_jinja_template(
        [copy.deepcopy(chat["messages"])],
        tools=copy.deepcopy(chat.get("tools")),
        chat_template=template,
        add_generation_prompt=True,
        enable_thinking=enable_thinking,
        bos_token=bos_token, add_vision_id=add_vision_id,
    )
    return rendered[0]

def main():
    from tokenizers import Tokenizer
    pkg = Path(__file__).resolve().parents[1]
    out_path = Path(os.environ.get("CHAT_OUTPUT", pkg / "tests" / "fixtures" / "chat.json"))
    rows = []
    for (name, repo, commit, tok_file, tmpl_file, tok_sha, tmpl_sha, bos) in ASSETS:
        short = name
        tok_path = find_asset(repo, commit, tok_file, short)
        tmpl_path = find_asset(repo, commit, tmpl_file, short)
        got_tok_sha = sha256_bytes(tok_path.read_bytes())
        template = template_source(tmpl_path)
        got_tmpl_sha = sha256_bytes(template.encode("utf-8"))
        assert got_tok_sha == tok_sha, f"{name} tokenizer sha {got_tok_sha} != {tok_sha} ({tok_path.name})"
        assert got_tmpl_sha == tmpl_sha, f"{name} template sha {got_tmpl_sha} != {tmpl_sha} ({tmpl_path.name})"
        tokenizer = Tokenizer.from_file(str(tok_path))
        for (case_name, enable_thinking, chat) in build_cases(name):
            vision = name == "qwen35" and case_name == "model_specific"
            rendered = render_hf_transformers(template, chat, enable_thinking, bos, vision)
            ids = tokenizer.encode(rendered, add_special_tokens=False).ids
            rows.append({
                "name": name,
                "case": case_name,
                "enable_thinking": enable_thinking,
                "add_vision_id": vision,
                "chat": chat,
                "bos_token": bos,
                "template_sha256": got_tmpl_sha,
                "tokenizer_sha256": got_tok_sha,
                "rendered": rendered,
                "ids": ids,
                "prompt_ids_sha256": ids_sha256(ids),
            })
            print(f"{name} {case_name} enable_thinking={enable_thinking} rendered_chars={len(rendered)} ids={len(ids)}")
    out_path.write_text(json.dumps(rows, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    # Relative to the package when inside it, else the file name: never a home directory.
    try:
        shown = out_path.resolve().relative_to(pkg)
    except ValueError:
        shown = out_path.name
    print(f"wrote {shown} cases={len(rows)} bytes={out_path.stat().st_size}")
    per = {}
    for r in rows:
        per[r["name"]] = per.get(r["name"], 0) + 1
    print("per_model", per)

if __name__ == "__main__":
    main()
