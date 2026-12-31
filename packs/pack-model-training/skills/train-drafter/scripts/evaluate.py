#!/usr/bin/env python3
"""Pair a candidate with the incumbent: evaluate.py CANDIDATE INCUMBENT HELD_OUT SETTINGS REPORT."""

import argparse
from collections import defaultdict
import json
import math
from pathlib import Path
from statistics import mean, stdev
import sys

# Isolated Python (-I) does not put the recipe's scripts on the import path.
sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parent))
from train import EVALUATION_SEED, read_checkpoint, rows, settings, target


def predictions(logits, size):
    """Greedy next id for each context, ties to the lowest id."""
    return [max(range(size), key=logits[start:start + size].__getitem__)
            for start in range(0, len(logits), size)]


def score(draft, tokens, k):
    """A draft ends at k matches or the first mismatch. Resume from the verified token."""
    accepted = divergences = drafts = 0
    pos = 1
    while pos < len(tokens):
        drafts += 1
        stop = min(pos + k, len(tokens))
        while pos < stop:
            prediction = draft[tokens[pos - 1]]
            pos += 1
            if prediction != tokens[pos - 1]:
                divergences += 1
                break
            accepted += 1
    return accepted / drafts, accepted / (len(tokens) - 1), divergences


def paired(config, held_out, candidate, incumbent):
    families = defaultdict(list)
    cap = config["followed_divergences_max"]
    cases = seen = followed = 0
    for tokens, family in rows(held_out, config["vocab_size"]):
        if family is None or len(tokens) < 2:
            raise ValueError("a held-out turn needs a source_family and at least one next token")
        old, before, _ = score(incumbent, tokens, config["draft_k"])
        new, after, divergences = score(candidate, tokens, config["draft_k"])
        families[family].append((old, new, new - old, after - before))
        seen += divergences
        followed += divergences if cap is None else min(cap, divergences)
        cases += 1
    n = len(families)
    if n < 2:
        raise ValueError("need at least two held-out source families")

    # First average each family's paired observations, then give each family equal weight.
    by_family = [tuple(map(mean, zip(*turns))) for turns in families.values()]
    old, new, gains, quality = zip(*by_family)
    gain = mean(gains)
    noise = stdev(gains) / math.sqrt(n)
    quality_low = mean(quality) - 2 * stdev(quality) / math.sqrt(n)
    return {
        "seed": EVALUATION_SEED, "target": target(config), "cases": cases, "families": n,
        "incumbent_mean_accepted": mean(old), "candidate_mean_accepted": mean(new),
        "mean_accepted_gain": gain, "noise": noise, "quality_low": quality_low,
        "divergences_seen": seen, "divergences_followed": followed,
        "passed": quality_low >= -config["not_worse_margin"] and gain > 0 and gain > 2 * noise,
    }


def evaluate(args):
    config = settings(args.SETTINGS)
    candidate, meta = read_checkpoint(args.CANDIDATE, config)
    incumbent, _ = read_checkpoint(args.INCUMBENT, config)
    size = config["vocab_size"]
    report = paired(config, args.HELD_OUT, predictions(candidate, size), predictions(incumbent, size))
    # This local run has measurements, not a price quote. Keep the incumbent visible.
    report["offer"] = {
        "seat": "drafter", "place": "local_vault", "cost": None,
        "rows": {"training": int(meta["rows_trained"]), "held_out": report["cases"],
                 "source_families": report["families"]},
        "do_nothing_baseline": {"monthly_usd": None, "score": report["incumbent_mean_accepted"]},
        "can_auto_approve": False,
    }
    return report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("CANDIDATE", "INCUMBENT", "HELD_OUT", "SETTINGS", "REPORT"):
        parser.add_argument(name, type=Path)
    args = parser.parse_args()
    try:
        report = evaluate(args)
        args.REPORT.write_text(json.dumps(report, indent=2, allow_nan=False) + "\n", encoding="utf-8")
    except (OSError, ValueError, OverflowError) as error:
        sys.exit(f"evaluate.py: {error}")


if __name__ == "__main__":
    main()
