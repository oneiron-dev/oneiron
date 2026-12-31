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
A result trained on token ids reads the held-out files as token ids too; their text is not known, so the report then
holds no bytes and no bits a byte.

The causality case runs once, on the first case that has a later token: the model reads the case again with every
token after one place changed, at three places. A model that predicts the next token gives the same scores up to that
place. One that does not is handed back NO loss: REPORT then holds `causality` alone, with `holds` false and `why`,
and the program ends with exit 1. A result whose config.json says `"predicts_next_token": false` is not held to the
case, and REPORT says that it did not run.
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
from data import clock, read_files, read_json, token_ids, write_json
from model import LanguageModel, read_weights

CARD_TOLERANCE = 0.001  # said before any run on a card: the most one score may move there. On the CPU none may move.
NOT_THAT_KIND = "the settings say that the model does not predict the next token: the causality case did not run"


def raw(scores):
    return scores.cpu().numpy().tobytes()


def causality(model, read, scores, size, device):
    """The causality case, on the tokens `read` of one case and the `scores` the model gave them. A model that predicts
    the next token scores a place from the tokens up to it: when every token after a place changes, the scores up to
    that place stay. It is tried at the first place, the middle one and the last but one. On the CPU the scores must
    be the same bytes; on a card each stays within CARD_TOLERANCE."""
    length, exact = read.shape[1], device.type != "cuda"
    places = sorted({0, (length - 1) // 2, length - 2})
    case = {"holds": True, "places": places, "tolerance": 0.0 if exact else CARD_TOLERANCE}
    started = clock(device)
    for place in places:
        changed = read.clone()
        changed[0, place + 1 :] = (changed[0, place + 1 :] + 1) % size  # every later token becomes another one
        with torch.no_grad():
            before, after = scores[: place + 1], model(changed)[0, : place + 1]
        apart = (after - before).abs().max().item()
        moved = raw(before) != raw(after) if exact else not apart <= CARD_TOLERANCE
        if moved:
            case["holds"] = False
            case["why"] = (
                f"the scores up to place {place} moved by up to {apart:.3g} when only the tokens after it changed: "
                "the model reads a later token"
            )
            break
    case["seconds"] = clock(device) - started
    return case


def evaluate(args):
    config = read_json(args.RESULT / "config.json", dict)
    next_token = config.pop("predicts_next_token", True)  # a result of before that setting is of that kind
    vocabulary = read_json(args.RESULT / "vocabulary.json", dict)
    bits = vocabulary.get("bits")  # of a result trained on token ids: the held-out files are token ids as well
    if bits is None:
        vocabulary = tokenizer.read_vocabulary(args.RESULT / "vocabulary.json")
    device = torch.device("cuda" if torch.cuda.is_available() else "cpu")
    model = LanguageModel(**config).to(device)
    model.load_state_dict(read_weights(args.RESULT / "model.safetensors"))
    model.eval()
    counts = torch.tensor(vocabulary["counts"], dtype=torch.float64)
    unigram = -torch.log((counts + 1) / (counts.sum() + len(counts)))
    lengths = torch.tensor([len(piece) for piece in tokenizer.pieces(vocabulary)]) if bits is None else None
    told = {"library": {"torch": torch.__version__, "python": platform.python_version()}, "device": device.type}

    windows = []
    for name, data in read_files(args.PINS, args.DATA):
        if bits is None:
            ids = tokenizer.encode(vocabulary, data)
        else:
            ids = token_ids(args.DATA / name, data, bits, len(counts))
        for start in range(0, len(ids) - 1, config["context"]):
            windows.append((name, start, ids[start : start + config["context"] + 1]))
    if not windows:
        raise ValueError(f"{args.PINS}: the held-out part holds no token to score")
    cases, checked = [], None if next_token else {"holds": None, "why": NOT_THAT_KIND}
    started = clock(device)
    for name, start, window in windows:
        read, following = window[None, :-1].to(device), window[1:]
        with torch.no_grad():
            scores = model(read)[0]
        if checked is None and len(following) > 1:  # once: this case's scores are at hand, and it has a later token
            checked = {"file": name, "start": start, **causality(model, read, scores, config["vocabulary"], device)}
            if not checked["holds"]:
                write_json(args.REPORT, {**told, "causality": checked})
                raise ValueError(f"{args.RESULT}: {checked['why']}; no loss is handed back")
        case = {
            "file": name,
            "start": start,
            "tokens": len(following),
            "loss": F.cross_entropy(scores.double().cpu(), following, reduction="sum").item(),
            "unigram": unigram[following].sum().item(),
        }
        if lengths is not None:
            case["bytes"] = lengths[following].sum().item()
        cases.append(case)
    if checked is None:
        raise ValueError(f"{args.PINS}: no held-out case has a later token to hold the causality case on")
    # The evaluation's own timer: the scoring of every case. The causality case's seconds are counted apart.
    seconds = clock(device) - started - checked.get("seconds", 0.0)
    tokens = sum(case["tokens"] for case in cases)
    loss, baseline = (sum(case[name] for case in cases) for name in ("loss", "unigram"))
    for case in cases:  # a case's two losses are means over its tokens, as the whole part's are
        case["loss"], case["unigram"] = case["loss"] / case["tokens"], case["unigram"] / case["tokens"]
    report = {
        **told,
        "tokens": tokens,
        "held_out_loss": loss / tokens,
        "unigram_loss": baseline / tokens,
        "causality": checked,
        "timer": {"seconds": seconds, "cases": len(cases), "tokens": tokens, "tokens_a_second": tokens / seconds},
        "cases": cases,
    }
    if lengths is not None:
        size = sum(case["bytes"] for case in cases)
        report["bytes"] = size
        report["held_out_bits_a_byte"] = loss / math.log(2) / size
        report["unigram_bits_a_byte"] = baseline / math.log(2) / size
    write_json(args.REPORT, report)
    print(
        f"held-out loss {loss / tokens:.4f}, unigram baseline {baseline / tokens:.4f}, "
        f"{tokens} tokens in {len(cases)} cases, torch {torch.__version__} on {device.type}"
        + ("" if next_token else ", the causality case did not run")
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
