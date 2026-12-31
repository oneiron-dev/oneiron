#!/usr/bin/env python3
"""Train a per-vault bigram drafter: train.py ROWS SETTINGS OUT [BASE]."""

import argparse
from array import array
import json
import math
from pathlib import Path
import sys

EVALUATION_SEED = 0x0D2AF7E2


def unique_object(pairs):
    obj = dict(pairs)
    if len(obj) != len(pairs):
        raise ValueError("duplicate JSON field")
    return obj


def invalid_number(value):
    raise ValueError(f"not a JSON number: {value}")


def read_object(data):
    obj = json.loads(data, object_pairs_hook=unique_object, parse_constant=invalid_number)
    if not isinstance(obj, dict):
        raise ValueError("expected a JSON object")
    return obj


def settings(path):
    config = {
        "runtime": "exl3", "seed": EVALUATION_SEED, "smoothing": 1.0, "learning_rate": 1.0,
        "draft_k": 4, "followed_divergences_max": None, "not_worse_margin": 0.0,
    }
    config.update(read_object(path.read_bytes()))
    for key in ("target_model", "target_tokenizer"):
        if not isinstance(config.get(key), str) or not config[key].strip():
            raise ValueError(f"missing or invalid {key}")
    if config["runtime"] != "exl3":
        raise ValueError("runtime must be exl3")
    for key in ("vocab_size", "draft_k", "seed"):
        value = config.get(key)
        if type(value) is not int or value < (0 if key == "seed" else 1):
            raise ValueError(f"invalid {key}")
    cap = config["followed_divergences_max"]
    if cap is not None and (type(cap) is not int or cap < 0):
        raise ValueError("invalid followed_divergences_max")
    for key in ("smoothing", "learning_rate", "not_worse_margin"):
        value = config[key]
        if type(value) not in (int, float) or not math.isfinite(value) or value < 0:
            raise ValueError(f"invalid {key}")
        if value == 0 and key != "not_worse_margin":
            raise ValueError(f"{key} must be positive")
    return config


def rows(path, size):
    """A transition never crosses a line. Evaluation also requires a source family."""
    with path.open("rb") as lines:
        for number, line in enumerate(lines, 1):
            if not line.strip():
                continue
            row = read_object(line)
            tokens = row.get("tokens")
            if not isinstance(tokens, list) or not tokens or any(
                type(t) is not int or not 0 <= t < size for t in tokens
            ):
                raise ValueError(f"{path}:{number}: expected token ids in [0, {size})")
            family = row.get("source_family")
            if "source_family" in row and (not isinstance(family, str) or not family.strip()):
                raise ValueError(f"{path}:{number}: invalid source_family")
            yield tokens, family


def target(config):
    return {key: config[key] for key in ("target_model", "target_tokenizer", "runtime", "vocab_size")}


def tensor(size):
    return {"draft_logits": {"dtype": "F32", "shape": [size, size],
                             "data_offsets": [0, 4 * size * size]}}


def read_checkpoint(path, config):
    """Accept one complete finite F32 table pinned to the requested target."""
    data = path.read_bytes()
    end = 8 + int.from_bytes(data[:8], "little")
    size = config["vocab_size"]
    if end % 8 or end + 4 * size * size != len(data) or data[8:9] != b"{":
        raise ValueError(f"{path}: invalid safetensors length or header")
    header = read_object(data[8:end].decode("utf-8"))
    meta = header.pop("__metadata__", None)
    if header != tensor(size) or not isinstance(meta, dict):
        raise ValueError(f"{path}: expected one pinned F32 draft_logits tensor")
    if not all(isinstance(v, str) for v in meta.values()):
        raise ValueError(f"{path}: invalid safetensors metadata")
    if any(meta.get(key) != str(value) for key, value in target(config).items()):
        raise ValueError(f"{path}: target model, tokenizer, runtime or vocabulary mismatch")
    if not all(meta.get(key, "").isdecimal() for key in ("seed", "rows_trained")):
        raise ValueError(f"{path}: invalid training metadata")
    logits = array("f")
    logits.frombytes(data[end:])
    if sys.byteorder != "little":
        logits.byteswap()
    if not all(map(math.isfinite, logits)):
        raise ValueError(f"{path}: non-finite logit")
    return logits, meta


def write_checkpoint(path, config, logits, count):
    meta = {key: str(value) for key, value in target(config).items()}
    meta.update(seed=str(config["seed"]), rows_trained=str(count))
    header = tensor(config["vocab_size"])
    header["__metadata__"] = meta
    text = json.dumps(header, separators=(",", ":")).encode()
    text += b" " * (-len(text) % 8)
    if sys.byteorder != "little":
        logits.byteswap()
    path.write_bytes(len(text).to_bytes(8, "little") + text + logits.tobytes())


def train(config, path, base):
    """Each logit is log(smoothed transition count); a BASE already includes the prior."""
    size = config["vocab_size"]
    if base is None:
        logits = array("f", [math.log(config["smoothing"])]) * (size * size)
        count = 0
    else:
        logits, meta = read_checkpoint(base, config)
        if meta["seed"] != str(config["seed"]):
            raise ValueError("BASE has another training seed")
        count = int(meta["rows_trained"])
    for tokens, _ in rows(path, size):
        for left, right in zip(tokens, tokens[1:]):
            i = left * size + right
            logits[i] = math.log(math.exp(logits[i]) + config["learning_rate"])
            if not math.isfinite(logits[i]):
                raise ValueError("transition weight overflow")
        count += 1
    return logits, count


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("ROWS", "SETTINGS", "OUT"):
        parser.add_argument(name, type=Path)
    parser.add_argument("BASE", type=Path, nargs="?")
    args = parser.parse_args()
    try:
        config = settings(args.SETTINGS)
        logits, count = train(config, args.ROWS, args.BASE)
        write_checkpoint(args.OUT, config, logits, count)
    except (OSError, ValueError, OverflowError) as error:
        sys.exit(f"train.py: {error}")


if __name__ == "__main__":
    main()
