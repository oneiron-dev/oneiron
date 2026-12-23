
# Gate 2 audit: verify tests/fixtures/chat.json against four independent checks per case:
#  1. Manual HF Jinja2 environment (ImmutableSandboxedEnvironment, trim/lstrip_blocks,
#     loopcontrols, transformers tojson override ensure_ascii=False/sort_keys=False,
#     raise_exception) rendered with the exact Prompt::prepare context.
#  2. transformers render_jinja_template + PreTrainedTokenizerFast.apply_chat_template.
#  3. tokenizers 0.22.2 encode(rendered, add_special_tokens=False) == ids, ids_sha256 check.
#  4. Python MiniJinja 2.12.0 mirroring the Rust mini engine (chainable undefined, pycompat,
#     custom tojson with ensure_ascii/sort_keys, custom string filter, raise_exception).
#     The Rust engine additionally sets a formatter printing Python True/False/None;
#     MiniJinja's Python finalizer cannot distinguish undefined from none (both become
#     Python None), so the audit runs MiniJinja twice (no finalizer, and a sentinel
#     finalizer for None) and reconstructs the Rust-formatter output by aligning the two
#     runs: ''->sentinel is an undefined print (dropped), 'none'->sentinel is a None print
#     ('None'), 'true/false'->'True/False'. Any other alignment is reported as an anomaly.
# Reproduce with the same venv as chat_generate.py:
#   .venv-gate2/bin/python out/neon-decode-seam-v2/oracle/chat_audit.py
import copy
import difflib
import hashlib
import json
import struct
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from chat_generate import ASSETS, find_asset, template_source, ids_sha256  # noqa: E402

EXPECTED_CASES = ["probe", "tools", "unicode", "multi_turn", "tool_loop_nested", "tools_no_system",
                  "thinking_on", "thinking_on_multi_turn", "tool_loop_parallel", "content_parts",
                  "tool_continuation", "pending_tool", "model_specific"]
EXPECTED_ORIGINAL_SHA = {
    ("qwen3", "probe"): "3d96de513229be792234957151aed0feb5f5566197e777517b6555abc4fd7bc2",
    ("qwen3", "tools"): "f4f74ad4c193c710337f63725b7c062fae59b4d24ec8e6b1412a01d38beeaeea",
    ("qwen3", "unicode"): "f70f1519f6db4645d49b53d22d9e2f2675d1cd5f9455d324a732b39bf80afde2",
    ("qwen35", "probe"): "a747c496a227c9a6781e968bec5491945872ba533bec7125715bbe20ec877200",
    ("qwen35", "tools"): "3a12f9228c0e3988a95e2129df15b9f045217c51e56bcbb33553b2ecf6289bda",
    ("qwen35", "unicode"): "1bd581d28714cd9b71549db636d94416c7479365ceebd61d4941a35f63fba479",
    ("gemma4", "probe"): "21cc385986ab5e84226d5af19e0fd31a777754f5b1f84d7c287e5acb008c2458",
    ("gemma4", "tools"): "7f2cdf8633c6f1c078bb8465ccc23fb988e94080dfa863f86804311a190599ea",
    ("gemma4", "unicode"): "ca2472b822db0ae9d4ed20e0b60d9b765e0c7fc10bbe8824feb50fe0f289c7e2",
}
SENTINEL = "\x00NONE\x00"
CASE_KEYS = {"add_vision_id", "name", "case", "enable_thinking", "chat", "bos_token", "template_sha256",
             "tokenizer_sha256", "rendered", "ids", "prompt_ids_sha256"}

def sha256_bytes(b):
    return hashlib.sha256(b).hexdigest()

# ---- HF manual Jinja2 (transformers _compile_jinja_template mirror) ----
def render_hf_manual(template, ctx):
    import jinja2
    import jinja2.ext
    import jinja2.exceptions
    from jinja2.sandbox import ImmutableSandboxedEnvironment

    def tojson(x, ensure_ascii=False, indent=None, separators=None, sort_keys=False):
        return json.dumps(x, ensure_ascii=ensure_ascii, indent=indent, separators=separators, sort_keys=sort_keys)

    def raise_exception(message):
        raise jinja2.exceptions.TemplateError(message)

    env = ImmutableSandboxedEnvironment(trim_blocks=True, lstrip_blocks=True,
                                        extensions=[jinja2.ext.loopcontrols])
    env.filters["tojson"] = tojson
    env.globals["raise_exception"] = raise_exception
    env.globals["strftime_now"] = lambda fmt: __import__("datetime").datetime.now().strftime(fmt)
    return env.from_string(template).render(**ctx)

# ---- Python MiniJinja mirror of Rust mini.rs (after Gate 2 fixes) ----
def _rust_number(v):
    if isinstance(v, float):
        r = repr(v)
        if "e" in r or "E" in r:
            mant, exp = r.replace("E", "e").split("e")
            return f"{mant}e{int(exp)}"
        return r
    return json.dumps(v)

def _write_json(j, indent, ensure_ascii, sort_keys, level, out):
    if sort_keys and isinstance(j, dict):
        j = {k: j[k] for k in sorted(j.keys())}
    if j is None:
        out.append("null")
    elif j is True:
        out.append("true")
    elif j is False:
        out.append("false")
    elif isinstance(j, (int, float)):
        out.append(_rust_number(j))
    elif isinstance(j, str):
        out.append(json.dumps(j, ensure_ascii=ensure_ascii))
    elif isinstance(j, list):
        if not j:
            out.append("[]")
            return
        out.append("[")
        if indent is None:
            for i, item in enumerate(j):
                if i > 0:
                    out.append(", ")
                _write_json(item, None, ensure_ascii, sort_keys, level + 1, out)
        else:
            unit = " " * indent
            for i, item in enumerate(j):
                out.append("\n" + unit * (level + 1))
                _write_json(item, indent, ensure_ascii, sort_keys, level + 1, out)
                if i + 1 < len(j):
                    out.append(",")
            out.append("\n" + unit * level)
        out.append("]")
    elif isinstance(j, dict):
        if not j:
            out.append("{}")
            return
        out.append("{")
        if indent is None:
            for i, (k, v) in enumerate(j.items()):
                if i > 0:
                    out.append(", ")
                out.append(json.dumps(k, ensure_ascii=ensure_ascii))
                out.append(": ")
                _write_json(v, None, ensure_ascii, sort_keys, level + 1, out)
        else:
            unit = " " * indent
            for i, (k, v) in enumerate(j.items()):
                out.append("\n" + unit * (level + 1))
                out.append(json.dumps(k, ensure_ascii=ensure_ascii))
                out.append(": ")
                _write_json(v, indent, ensure_ascii, sort_keys, level + 1, out)
                if i + 1 < len(j):
                    out.append(",")
            out.append("\n" + unit * level)
        out.append("}")
    else:
        raise TypeError(f"tojson mirror cannot serialize {type(j)}")

def _tojson_mirror(value, ensure_ascii=False, indent=None, *, sort_keys=False):
    if isinstance(indent, bool):
        indent = int(indent)
    if not isinstance(ensure_ascii, bool) or not isinstance(sort_keys, bool):
        raise Exception("tojson mirror: ensure_ascii/sort_keys must be bool")
    out = []
    _write_json(value, indent, ensure_ascii, sort_keys, 0, out)
    return "".join(out)

def _string_filter(v):
    if v is True:
        return "True"
    if v is False:
        return "False"
    if v is None:
        return "None"
    if isinstance(v, str):
        return v
    return str(v)

def _render_mj(template, ctx, finalizer=None):
    from minijinja import Environment as MJEnv
    env = MJEnv(trim_blocks=True, lstrip_blocks=True, keep_trailing_newline=False,
                undefined_behavior="chainable", pycompat=True, finalizer=finalizer)
    env.add_filter("tojson", _tojson_mirror)
    env.add_filter("string", _string_filter)
    env.add_global("raise_exception", lambda m: (_ for _ in ()).throw(Exception(m)))
    env.add_template("chat", template)
    return env.render_template("chat", **ctx)

def _sentinel_finalizer(v):
    if v is True:
        return "True"
    if v is False:
        return "False"
    if v is None:
        return SENTINEL
    return v

def reconstruct_rust_formatter_output(run_a, run_b):
    sm = difflib.SequenceMatcher(None, run_a, run_b, autojunk=False)
    out = []
    anomalies = []
    for tag, i1, i2, j1, j2 in sm.get_opcodes():
        a = run_a[i1:i2]
        b = run_b[j1:j2]
        if tag == "equal":
            out.append(a)
        elif a == "" and b == SENTINEL:
            pass  # undefined print -> Rust formatter leaves undefined empty
        elif a == "none" and b == SENTINEL:
            out.append("None")
        elif a == "true" and b == "True":
            out.append("True")
        elif a == "false" and b == "False":
            out.append("False")
        else:
            anomalies.append((tag, a, b))
            out.append(a)
    return "".join(out), anomalies

def first_diff(a, b):
    n = min(len(a), len(b))
    for i in range(n):
        if a[i] != b[i]:
            return i
    return n if len(a) != len(b) else -1

def main():
    import transformers
    import jinja2
    import tokenizers
    import minijinja
    from tokenizers import Tokenizer
    from transformers import PreTrainedTokenizerFast
    from transformers.utils.chat_template_utils import render_jinja_template

    print(f"versions: python={sys.version.split()[0]} transformers={transformers.__version__} "
          f"jinja2={jinja2.__version__} tokenizers={tokenizers.__version__} "
          f"minijinja={getattr(minijinja, '__version__', '2.12.0 (python binding, no __version__ attr)')}")
    pkg = Path(__file__).resolve().parents[1]
    fixture = pkg / "tests" / "fixtures" / "chat.json"
    cases = json.loads(fixture.read_text(encoding="utf-8"))
    failures = []
    counts = {"cases": 0, "hf_manual": 0, "hf_transformers": 0, "apply_chat_template": 0,
              "tokenizers": 0, "minijinja_reconstructed": 0, "minijinja_plain_equal": 0,
              "original_hash_preserved": 0}

    assets = {}
    for (name, repo, commit, tok_file, tmpl_file, tok_sha, tmpl_sha, bos) in ASSETS:
        short = name
        tok_path = find_asset(repo, commit, tok_file, short)
        tmpl_path = find_asset(repo, commit, tmpl_file, short)
        template = template_source(tmpl_path)
        assert sha256_bytes(tok_path.read_bytes()) == tok_sha, f"{name} tokenizer sha mismatch"
        assert sha256_bytes(template.encode("utf-8")) == tmpl_sha, f"{name} template sha mismatch"
        tokenizer = Tokenizer.from_file(str(tok_path))
        hf_tokenizer = PreTrainedTokenizerFast(tokenizer_file=str(tok_path), chat_template=template,
                                               bos_token=bos if bos else None)
        assets[name] = {"template": template, "tokenizer": tokenizer, "hf_tokenizer": hf_tokenizer, "bos": bos}
        # Assets by file name and pinned digest: their full paths would name a home directory.
        print(f"asset {name}: repo={repo}@{commit} tokenizer={tok_path.name} (sha256 {tok_sha}) "
              f"template={tmpl_path.name} (template sha256 {tmpl_sha})")

    # Schema + per-model case inventory
    per_model = {}
    for c in cases:
        per_model.setdefault(c["name"], []).append(c["case"])
        if set(c.keys()) != CASE_KEYS:
            failures.append(f"schema keys {c.get('name')}/{c.get('case')}: {sorted(c.keys())}")
        if not isinstance(c.get("enable_thinking"), bool):
            failures.append(f"enable_thinking not bool {c.get('name')}/{c.get('case')}")
    for name in ("qwen3", "qwen35", "gemma4"):
        if per_model.get(name) != EXPECTED_CASES:
            failures.append(f"case inventory {name}: {per_model.get(name)} != {EXPECTED_CASES}")
    print(f"schema/inventory: models={ {k: len(v) for k, v in per_model.items()} } total={len(cases)}")

    for case in cases:
        name, case_name = case["name"], case["case"]
        counts["cases"] += 1
        label = f"{name}/{case_name}"
        asset = assets[name]
        template = asset["template"]
        if SENTINEL in case["rendered"]:
            failures.append(f"{label}: sentinel char present in fixture (audit invariant broken)")
        # Exact Prompt::prepare context (prompt.rs): chat + enable_thinking + add_generation_prompt + bos_token
        ctx = copy.deepcopy(case["chat"])
        ctx["enable_thinking"] = case["enable_thinking"]
        ctx["add_vision_id"] = case["add_vision_id"]
        ctx["add_generation_prompt"] = True
        ctx["bos_token"] = case["bos_token"]

        def check(kind, got):
            if got == case["rendered"]:
                counts[kind] += 1
            else:
                i = first_diff(got, case["rendered"])
                failures.append(f"{label} {kind} DIFF at char {i}: got={got[max(0,i-40):i+80]!r} want={case['rendered'][max(0,i-40):i+80]!r}")

        try:
            check("hf_manual", render_hf_manual(template, copy.deepcopy(ctx)))
        except Exception as e:
            failures.append(f"{label} hf_manual ERROR {type(e).__name__}: {e}")
        try:
            rendered, _idx = render_jinja_template([copy.deepcopy(case["chat"]["messages"])],
                                                   tools=copy.deepcopy(case["chat"].get("tools")),
                                                   chat_template=template, add_generation_prompt=True,
                                                   enable_thinking=case["enable_thinking"], bos_token=case["bos_token"],
                                                   add_vision_id=case["add_vision_id"])
            check("hf_transformers", rendered[0])
        except Exception as e:
            failures.append(f"{label} hf_transformers ERROR {type(e).__name__}: {e}")
        try:
            kw = {"add_vision_id":case["add_vision_id"]}
            if case["chat"].get("tools") is not None:
                kw["tools"] = copy.deepcopy(case["chat"]["tools"])
            out = asset["hf_tokenizer"].apply_chat_template(
                copy.deepcopy(case["chat"]["messages"]), tokenize=False, add_generation_prompt=True,
                enable_thinking=case["enable_thinking"], **kw)
            check("apply_chat_template", out)
        except Exception as e:
            failures.append(f"{label} apply_chat_template ERROR {type(e).__name__}: {e}")
        try:
            ids = asset["tokenizer"].encode(case["rendered"], add_special_tokens=False).ids
            if ids == case["ids"] and ids_sha256(ids) == case["prompt_ids_sha256"]:
                counts["tokenizers"] += 1
            else:
                failures.append(f"{label} tokenizers DIFF ids_match={ids == case['ids']}")
        except Exception as e:
            failures.append(f"{label} tokenizers ERROR {type(e).__name__}: {e}")
        try:
            run_a = _render_mj(template, copy.deepcopy(ctx))
            run_b = _render_mj(template, copy.deepcopy(ctx), finalizer=_sentinel_finalizer)
            rebuilt, anomalies = reconstruct_rust_formatter_output(run_a, run_b)
            if anomalies:
                failures.append(f"{label} minijinja reconstruction anomalies: {anomalies[:3]!r}")
            check("minijinja_reconstructed", rebuilt)
            if run_a == case["rendered"]:
                counts["minijinja_plain_equal"] += 1
        except Exception as e:
            failures.append(f"{label} minijinja ERROR {type(e).__name__}: {e}")
        key = (name, case_name)
        if key in EXPECTED_ORIGINAL_SHA:
            if case["prompt_ids_sha256"] == EXPECTED_ORIGINAL_SHA[key]:
                counts["original_hash_preserved"] += 1
            else:
                failures.append(f"{label} original prompt_ids_sha256 changed")
        print(f"{label}: enable_thinking={case['enable_thinking']} chars={len(case['rendered'])} ids={len(case['ids'])}")

    # The three stock files use the default tojson options. Exercise the
    # optional arguments independently so the adapter can't silently ignore them.
    for expr in ("tojson", "tojson(true)", "tojson(ensure_ascii=true)",
                 "tojson(indent=2)", "tojson(sort_keys=true)"):
        template = "{{ tool|" + expr + " }}"
        ctx = {"tool":{"z":"é😀 <&'", "a":{"y":False, "x":[1, None, "ไทย"]}}}
        if _render_mj(template, ctx) != render_hf_manual(template, ctx):
            failures.append(f"option mismatch: {expr}")
    # Every explicit raise_exception branch in the Qwen3.5 template.
    negatives = json.loads((fixture.parent / "chat_refusals.json").read_text(encoding="utf-8"))
    for row in negatives:
        context = dict(row["chat"], enable_thinking=False, add_generation_prompt=True, bos_token="")
        for render in (render_hf_manual, _render_mj):
            try:
                render(assets['qwen35']['template'], context)
            except Exception as error:
                if row["error"] not in str(error):
                    failures.append(f"{render.__name__}: wrong template refusal {error}")
            else:
                failures.append(f"{render.__name__}: did not reject {row}")
    print(f"Qwen3.5 refusal cases: {len(negatives)}")
    print(f"counts: {counts}")
    if failures:
        print(f"AUDIT FAIL ({len(failures)} failures):")
        for f in failures:
            print("  -", f)
        return 1
    print("AUDIT PASS all checks")
    return 0

if __name__ == "__main__":
    sys.exit(main())
