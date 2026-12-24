#!/usr/bin/env python3
"""Judge a trained model on the held-out part: its loss case by case, and a unigram baseline's on the same cases.

    evaluate.py RESULT PINS DATA REPORT

RESULT  the OUT folder of train.py: model.safetensors, vocabulary.json, config.json
PINS    the held-out part: a JSON list of its files, each {"name", "bytes", "sha256"}
DATA    the folder that holds those files
REPORT  the file to write: a JSON object with the two losses and every case

A case is one window of a held-out file: as many tokens as the model reads at once, each scored as the next token
after those before it in the window. The windows lie side by side, so each token but a file's first is scored once.
The unigram baseline knows only how often the training part holds each token (`counts` of the vocabulary, one added
to each so that no token is impossible); it scores the same tokens. A loss is the mean over tokens, in nats.
`bits_a_byte` is the same loss over the bytes those tokens stand for: it stays comparable when the tokenizer changes.
"""

import argparse
import math
import platform
import sys
from pathlib import Path

import torch
from torch.nn import functional as F

sys.path.insert(0, str(Path(__file__).resolve().parent))  # `python3 -I` leaves the program's folder off the path
import tokenizer
from data import read_files, read_json, write_json
from model import LanguageModel, read_weights


def evaluate(args):
    config = read_json(args.RESULT / "config.json", dict)
    vocabulary = tokenizer.read_vocabulary(args.RESULT / "vocabulary.json")
    device = torch.device("cuda" if torch.cuda.is_available() else "cpu")
    model = LanguageModel(**config).to(device)
    model.load_state_dict(read_weights(args.RESULT / "model.safetensors"))
    model.eval()
    counts = torch.tensor(vocabulary["counts"], dtype=torch.float64)
    unigram = -torch.log((counts + 1) / (counts.sum() + len(counts)))
    lengths = torch.tensor([len(piece) for piece in tokenizer.pieces(vocabulary)])

    cases = []
    for name, data in read_files(args.PINS, args.DATA):
        ids = tokenizer.encode(vocabulary, data)
        for start in range(0, len(ids) - 1, config["context"]):
            window = ids[start : start + config["context"] + 1]
            with torch.no_grad():
                scores = model(window[None, :-1].to(device))[0]
            cases.append(
                {
                    "file": name,
                    "start": start,
                    "tokens": len(window) - 1,
                    "bytes": lengths[window[1:]].sum().item(),
                    "loss": F.cross_entropy(scores.double().cpu(), window[1:], reduction="sum").item(),
                    "unigram": unigram[window[1:]].sum().item(),
                }
            )
    if not cases:
        raise ValueError(f"{args.PINS}: the held-out part holds no token to score")
    tokens, size = (sum(case[name] for case in cases) for name in ("tokens", "bytes"))
    loss, baseline = (sum(case[name] for case in cases) for name in ("loss", "unigram"))
    for case in cases:  # a case's two losses are means over its tokens, as the whole part's are
        case["loss"], case["unigram"] = case["loss"] / case["tokens"], case["unigram"] / case["tokens"]
    report = {
        "library": {"torch": torch.__version__, "python": platform.python_version()},
        "device": device.type,
        "tokens": tokens,
        "bytes": size,
        "held_out_loss": loss / tokens,
        "unigram_loss": baseline / tokens,
        "held_out_bits_a_byte": loss / math.log(2) / size,
        "unigram_bits_a_byte": baseline / math.log(2) / size,
        "cases": cases,
    }
    write_json(args.REPORT, report)
    print(
        f"held-out loss {loss / tokens:.4f}, unigram baseline {baseline / tokens:.4f}, "
        f"{tokens} tokens in {len(cases)} cases, torch {torch.__version__} on {device.type}"
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    for name in ("RESULT", "PINS", "DATA", "REPORT"):
        parser.add_argument(name, type=Path)
    try:
        evaluate(parser.parse_args())
    except (OSError, ValueError, KeyError) as error:
        sys.exit(f"evaluate.py: {error}")


if __name__ == "__main__":
    main()
