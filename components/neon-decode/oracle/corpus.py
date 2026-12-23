# Gate 1 pinned corpus + seeded edge generator: Python mirror.
#
# This file is the Python half of Gate 1 (tests/corpus_gate.rs is the Rust
# half). Both halves read the SAME fixture (tests/fixtures/corpus.json) and
# implement spec_generator_v1 below, so strings(name, tokenizer_json) yields
# exactly the strings the Rust lean-vs-hf gate feeds to both encoders, in
# exactly the same order and count, for a given tokenizer.json dict.
#
# spec_generator_v1 (must match tests/corpus_gate.rs byte-for-byte in logic):
#   * Added tokens: entries of tokenizer_json["added_tokens"] sorted by
#     (id, content), de-duplicated by content keeping first occurrence.
#     If that list is empty, atoms["fallback_added"] from the fixture is used.
#   * PRNG: SplitMix64. State starts at the per-name seed in the fixture
#     (hex string). next_u64: state += 0x9E3779B97F4A7C15; z = state;
#     z = (z ^ (z >> 30)) * 0xBF58476D1CE4E5B9;
#     z = (z ^ (z >> 27)) * 0x94D049BB133111EB; return z ^ (z >> 31),
#     all arithmetic modulo 2**64. pick(n) = next_u64() % n.
#   * Output order: pinned strings first (fixture "pinned_order", then list
#     order inside each category), then generated strings for i = 0 .. N-1
#     where N = fixture generator.generated_per_tokenizer (1600).
#   * Category of generated string i is i % 10. Each category draws ALL of
#     its atoms from the PRNG in the fixed order written below and draws
#     its mode last; assembling the result makes no further PRNG draws.
#     Categories 4 and 5 pick their added token by round-robin
#     (i // 10) % len(added) (and the next token cyclically), with no draw,
#     so every added token is exercised many times.
#   * Category 6 atom pool order is: words, whitespace, punctuation,
#     contractions, combining, digits, scripts, contexts.prefix,
#     contexts.suffix, effective added tokens.
#
# Stock verification (tokenizers 0.22.2) lives in verify()/main() at the
# bottom and imports tokenizers lazily, so importing this module and
# calling strings() needs no third-party packages.

import hashlib
import json
from pathlib import Path

_MASK64 = (1 << 64) - 1
_FIXTURE = None


def fixture_path():
    return Path(__file__).resolve().parent.parent / "tests" / "fixtures" / "corpus.json"


def load_fixture():
    global _FIXTURE
    if _FIXTURE is None:
        with open(fixture_path(), "r", encoding="utf-8") as f:
            _FIXTURE = json.load(f)
    return _FIXTURE


def seed_for(name, fixture=None):
    fixture = fixture if fixture is not None else load_fixture()
    seeds = fixture["generator"]["seeds"]
    if name not in seeds:
        raise ValueError(f"unknown tokenizer name {name!r}; expected one of {sorted(seeds)}")
    return int(seeds[name], 16)


def added_contents(tokenizer_json_dict):
    if tokenizer_json_dict is None:
        return []
    tokens = tokenizer_json_dict.get("added_tokens") or []
    entries = []
    for tok in tokens:
        entries.append((int(tok["id"]), str(tok["content"])))
    entries.sort(key=lambda e: (e[0], e[1]))
    out = []
    seen = set()
    for _tid, content in entries:
        if content not in seen:
            seen.add(content)
            out.append(content)
    return out


class SplitMix64:
    def __init__(self, seed):
        self.state = seed & _MASK64

    def next_u64(self):
        self.state = (self.state + 0x9E3779B97F4A7C15) & _MASK64
        z = self.state
        z = ((z ^ (z >> 30)) * 0xBF58476D1CE4E5B9) & _MASK64
        z = ((z ^ (z >> 27)) * 0x94D049BB133111EB) & _MASK64
        return (z ^ (z >> 31)) & _MASK64

    def pick_index(self, n):
        if n <= 0:
            raise ValueError("pick_index needs n > 0")
        return self.next_u64() % n


def generated_strings(name, added, fixture=None):
    fixture = fixture if fixture is not None else load_fixture()
    atoms = fixture["atoms"]
    contexts = fixture["contexts"]
    words = atoms["words"]
    whitespace = atoms["whitespace"]
    punctuation = atoms["punctuation"]
    contractions = atoms["contractions"]
    combining = atoms["combining"]
    digits = atoms["digits"]
    scripts = atoms["scripts"]
    prefix_ctx = contexts["prefix"]
    suffix_ctx = contexts["suffix"]
    effective = list(added) if added else list(atoms["fallback_added"])
    pool = words + whitespace + punctuation + contractions + combining + digits + scripts + prefix_ctx + suffix_ctx + effective
    rng = SplitMix64(seed_for(name, fixture))

    def pick(pool_list):
        return pool_list[rng.pick_index(len(pool_list))]

    target = int(fixture["generator"]["generated_per_tokenizer"])
    for i in range(target):
        cat = i % 10
        rnd = i // 10
        if cat == 0:
            ws1 = pick(whitespace)
            w1 = pick(words)
            ws2 = pick(whitespace)
            w2 = pick(words)
            ws3 = pick(whitespace)
            s = ws1 + w1 + ws2 + w2 + ws3
        elif cat == 1:
            d1 = pick(digits)
            d2 = pick(digits)
            w1 = pick(words)
            p1 = pick(punctuation)
            ws1 = pick(whitespace)
            mode = rng.pick_index(4)
            if mode == 0:
                s = d1 + ws1 + w1 + p1
            elif mode == 1:
                s = w1 + ws1 + d1 + d2 + p1
            elif mode == 2:
                s = d1 + p1 + ws1 + w1
            else:
                s = w1 + d1 + ws1 + d2
        elif cat == 2:
            base = pick(words)
            c1 = pick(contractions)
            c2 = pick(contractions)
            w2 = pick(words)
            ws1 = pick(whitespace)
            mode = rng.pick_index(4)
            if mode == 0:
                s = base + c1
            elif mode == 1:
                s = base + c1 + ws1 + w2 + c2
            elif mode == 2:
                s = c1 + w2
            else:
                s = w2 + c1 + c2
        elif cat == 3:
            m1 = pick(combining)
            m2 = pick(combining)
            s1 = pick(scripts)
            w1 = pick(words)
            ws1 = pick(whitespace)
            mode = rng.pick_index(4)
            if mode == 0:
                s = m1 + ws1 + m2
            elif mode == 1:
                s = s1 + m1 + w1
            elif mode == 2:
                s = m1 + m2 + ws1 + s1
            else:
                s = w1 + m1 + ws1 + m2 + s1
        elif cat == 4:
            tok = effective[rnd % len(effective)]
            tok2 = effective[(rnd + 1) % len(effective)]
            pre = pick(prefix_ctx)
            suf = pick(suffix_ctx)
            pre2 = pick(prefix_ctx)
            suf2 = pick(suffix_ctx)
            mode = rng.pick_index(5)
            if mode == 0:
                s = pre + tok + suf
            elif mode == 1:
                s = pre + tok + tok2 + suf
            elif mode == 2:
                s = pre2 + tok + suf2
            elif mode == 3:
                s = tok + suf
            else:
                s = pre + tok
        elif cat == 5:
            tok = effective[rnd % len(effective)]
            tok2 = effective[(rnd + 1) % len(effective)]
            chars = list(tok)
            k = 1 + rng.pick_index(len(chars))
            pre = pick(prefix_ctx)
            suf = pick(suffix_ctx)
            mode = rng.pick_index(4)
            piece_prefix = "".join(chars[:k])
            piece_suffix = "".join(chars[k:])
            if mode == 0:
                s = pre + piece_prefix + suf
            elif mode == 1:
                s = pre + piece_prefix + tok + suf
            elif mode == 2:
                s = pre + piece_suffix + suf
            else:
                s = piece_prefix + tok2 + suf
        elif cat == 6:
            n = 2 + rng.pick_index(5)
            parts = []
            for _ in range(n):
                parts.append(pick(pool))
            s = "".join(parts)
        elif cat == 7:
            ws1 = pick(whitespace)
            p1 = pick(punctuation)
            w1 = pick(words)
            ws2 = pick(whitespace)
            p2 = pick(punctuation)
            mode = rng.pick_index(4)
            if mode == 0:
                s = w1 + ws1
            elif mode == 1:
                s = ws1 + p1 + ws2 + w1 + p2 + ws2
            elif mode == 2:
                s = p1 + ws1 + p2
            else:
                s = ws1 + ws2 + w1 + ws1 + p1
        elif cat == 8:
            s1 = pick(scripts)
            s2 = pick(scripts)
            m1 = pick(combining)
            m2 = pick(combining)
            w1 = pick(words)
            ws1 = pick(whitespace)
            mode = rng.pick_index(4)
            if mode == 0:
                s = s1 + ws1 + s2 + m1
            elif mode == 1:
                s = m1 + s1 + ws1 + m2
            elif mode == 2:
                s = w1 + s1 + m1 + ws1 + s2
            else:
                s = s2 + m2 + s1
        else:
            w1 = pick(words)
            d1 = pick(digits)
            p1 = pick(punctuation)
            c1 = pick(contractions)
            ws1 = pick(whitespace)
            m1 = pick(combining)
            mode = rng.pick_index(4)
            if mode == 0:
                s = w1 + p1 + d1 + ws1 + c1
            elif mode == 1:
                s = p1 + w1 + ws1 + d1 + p1 + m1
            elif mode == 2:
                s = d1 + c1 + w1 + p1
            else:
                s = w1 + ws1 + p1 + d1 + ws1 + w1 + c1
        yield s


def pinned_strings(fixture=None):
    fixture = fixture if fixture is not None else load_fixture()
    for category in fixture["pinned_order"]:
        for s in fixture["pinned"][category]:
            yield s


def strings(name, tokenizer_json_dict):
    # Yields pinned strings then generated strings. name is lower-case,
    # e.g. "qwen3", "qwen35", "gemma4". tokenizer_json_dict is the parsed
    # tokenizer.json dict (only its added_tokens entries are read).
    fixture = load_fixture()
    yield from pinned_strings(fixture)
    added = added_contents(tokenizer_json_dict)
    yield from generated_strings(name, added, fixture)
    for token in added:
        for ctx in fixture["contexts"]["around_each"]:
            yield ctx + token + ctx


def counts(name, tokenizer_json_dict):
    fixture = load_fixture()
    pinned = sum(len(fixture["pinned"][c]) for c in fixture["pinned_order"])
    generated = int(fixture["generator"]["generated_per_tokenizer"])
    # Consume the generator once so a bad name/seed fails here.
    n_generated = sum(1 for _ in generated_strings(name, added_contents(tokenizer_json_dict), fixture))
    assert n_generated == generated
    matrix = len(added_contents(tokenizer_json_dict)) * len(fixture["contexts"]["around_each"])
    return {"pinned": pinned, "generated": n_generated, "matrix": matrix,
            "total": pinned + n_generated + matrix}


def strings_sha256(name, tokenizer_json_dict):
    h = hashlib.sha256()
    for s in strings(name, tokenizer_json_dict):
        h.update(s.encode("utf-8"))
        h.update(b"\x00")
    return h.hexdigest()


def verify(name, tokenizer_path):
    # Stock tokenizers (0.22.2) verification: sha256 pin check, then encode
    # every string() with add_special_tokens=False and tally ids.
    import tokenizers

    fixture = load_fixture()
    expected = fixture["tokenizers"][name]["tokenizer_sha256"]
    raw = Path(tokenizer_path).read_bytes()
    actual = hashlib.sha256(raw).hexdigest()
    if actual != expected:
        raise AssertionError(f"{name}: tokenizer sha256 {actual} != pinned {expected} ({Path(tokenizer_path).name})")
    tok = tokenizers.Tokenizer.from_file(str(tokenizer_path))
    c = counts(name, json.loads(raw.decode("utf-8")))
    total_tokens = 0
    ids_hash = hashlib.sha256()
    for s in strings(name, json.loads(raw.decode("utf-8"))):
        ids = tok.encode(s, add_special_tokens=False).ids
        total_tokens += len(ids)
        for tid in ids:
            ids_hash.update(int(tid).to_bytes(4, "little"))
    return {
        "name": name,
        "tokenizer_sha256": actual,
        "pinned": c["pinned"],
        "generated": c["generated"],
        "matrix": c["matrix"],
        "total_strings": c["total"],
        "total_tokens": total_tokens,
        "strings_sha256": strings_sha256(name, json.loads(raw.decode("utf-8"))),
        "ids_sha256_le": ids_hash.hexdigest(),
        "tokenizers_version": tokenizers.__version__,
    }


def main(argv=None):
    import argparse
    import os
    import sys

    parser = argparse.ArgumentParser(description="Gate 1 stock tokenizers verification for oracle/corpus.py")
    for name in ("qwen3", "qwen35", "gemma4"):
        parser.add_argument(f"--{name}", default=None, help=f"path to {name} tokenizer.json (default: env NEON_{name.upper()}_TOKENIZER)")
    args = parser.parse_args(argv)
    results = []
    for name in ("qwen3", "qwen35", "gemma4"):
        path = getattr(args, name) or os.environ.get(f"NEON_{name.upper()}_TOKENIZER")
        if not path:
            print(f"missing tokenizer path for {name}: pass --{name} or set NEON_{name.upper()}_TOKENIZER", file=sys.stderr)
            return 2
        results.append(verify(name, path))
    for r in results:
        print(json.dumps(r, sort_keys=True))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
