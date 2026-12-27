# SPDX-License-Identifier: Apache-2.0
"""Reference vectors of the exact-memory mix (rule page 4.5) from the Wonder company's reference code.

The weights are the lines of `UTF8TextExactCSM8Store.query_cursor_next_token_from_text` (recency_gamma ** rank
per mapped hit, summed per token, divided by Python's sum of the weights); the mix is the reference's own
`mix_logits_text_rule_numpy`. Logits come from a splitmix64 stream that `tests/exact_memory/exact_memory_reference.rs`
regenerates bit for bit: `((x >> 40) - 2**23) * 2**-k` as float32, one index masked to -inf, one raised to a peak.

NumPy on a host with AVX-512 runs its own float64 exp and log, which differ from libm in the last bit for some
inputs; run it on libm so that both sides use the same functions:

    NPY_DISABLE_CPU_FEATURES="X86_V4,AVX512_ICL,AVX512_SPR" \
        python3 make_mix_reference_vectors.py DIR_OF_csm8_runtime_modes.py > mix_reference_vectors.json
"""
import hashlib
import json
import math
import sys

import numpy as np

sys.path.insert(0, sys.argv[1])
from csm8_runtime_modes import mix_logits_text_rule_numpy  # noqa: E402

MASK64 = (1 << 64) - 1

DEFAULTS = {
    "suffix_window_bytes": 128, "min_len_bytes": 16, "len_ramp_bytes": 12.0, "lookahead_bytes": 64,
    "max_tied_hits": 16, "max_hits_examined": 256, "policy": "newest_wins", "recency_gamma": 0.35,
    "lam_max": 0.85, "entropy_gate": True, "base": 0.45, "uncert_scale": 0.55,
}


def splitmix(state):
    state = (state + 0x9E3779B97F4A7C15) & MASK64
    z = state
    z = ((z ^ (z >> 30)) * 0xBF58476D1CE4E5B9) & MASK64
    z = ((z ^ (z >> 27)) * 0x94D049BB133111EB) & MASK64
    return state, z ^ (z >> 31)


def make_logits(n, seed, k, mask, peak):
    state = seed
    out = np.empty(n, dtype=np.float32)
    for i in range(n):
        state, x = splitmix(state)
        out[i] = np.float32(((x >> 40) - (1 << 23)) * 2.0 ** -k)
    if mask is not None:
        out[mask] = -np.inf
    if peak is not None:
        out[n // 2] = np.float32(peak)
    return out


def weights_of(mapped, policy, recency_gamma):
    weights = {}
    if policy == "newest_wins":
        for rank, tok_id in enumerate(mapped):
            w = recency_gamma ** rank
            weights[tok_id] = weights.get(tok_id, 0.0) + w
    elif policy == "uniform":
        for tok_id in mapped:
            weights[tok_id] = weights.get(tok_id, 0.0) + 1.0
    tot = sum(weights.values())
    return {k: v / tot for k, v in weights.items()}


CASES = [
    ("flat_4", 4, 1, 60, None, None, [2], 16, {}),
    ("random_1000_default", 1000, 7, 19, 3, None, [5, 7, 5, 9], 20, {}),
    ("random_4099_gate_off", 4099, 11, 20, None, 9.5, [1, 2, 3, 1], 16, {"entropy_gate": False}),
    ("random_129_wide", 129, 13, 16, 3, None, [0, 128, 0], 23, {}),
    ("random_248070_default", 248070, 17, 19, 3, 14.0, [3, 100, 100, 248069, 3], 40, {}),
    ("random_248320_uniform_capped", 248320, 19, 19, None, None, [7, 7, 7, 8], 18,
     {"policy": "uniform", "lam_max": 0.99, "base": 1.0, "uncert_scale": 1.0}),
    ("random_248070_gamma_1", 248070, 23, 18, 3, 6.0, [3, 4, 5, 6, 3], 9,
     {"recency_gamma": 1.0, "len_ramp_bytes": 200.5, "min_len_bytes": 4}),
    ("random_248070_gamma_small", 248070, 29, 19, None, None, list(range(40)) + [0], 17,
     {"recency_gamma": 0.07, "lam_max": 0.5}),
]


def main():
    cases = []
    for name, n, seed, k, mask, peak, mapped, l_max, over in CASES:
        p = dict(DEFAULTS)
        p.update(over)
        logits = make_logits(n, seed, k, mask, peak)
        probs = weights_of(mapped, p["policy"], p["recency_gamma"])
        out, lam, _ = mix_logits_text_rule_numpy(
            logits, {"L_max_bytes": l_max, "probs": probs}, min_len_bytes=p["min_len_bytes"],
            len_ramp_bytes=p["len_ramp_bytes"], lam_max=p["lam_max"], entropy_gate=p["entropy_gate"],
            base=p["base"], uncert_scale=p["uncert_scale"])
        assert out.dtype == np.float32 and math.isfinite(lam)
        cases.append({
            "name": name, "n": n, "seed": seed, "k": k, "mask": mask, "peak": peak, "mapped": mapped,
            "l_max": l_max, "params": p,
            "probs": [[t, v.hex()] for t, v in probs.items()],
            "lam": lam.hex(),
            "out_sha256": hashlib.sha256(out.astype("<f4").tobytes()).hexdigest(),
            "out_head_bits": [int(x) for x in out[:8].view(np.uint32)],
        })
    doc = {
        "rule": "csm8_cursor_mix_v2_text 4.5",
        "reference": "csm8_runtime_modes.py: weights of query_cursor_next_token_from_text, mix_logits_text_rule_numpy",
        "numpy": np.__version__,
        "python": sys.version.split()[0],
        "cases": cases,
    }
    json.dump(doc, sys.stdout, indent=1)
    sys.stdout.write("\n")


if __name__ == "__main__":
    main()
