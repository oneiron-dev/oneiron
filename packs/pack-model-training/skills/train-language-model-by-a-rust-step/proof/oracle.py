#!/usr/bin/env python3
"""The oracle of the whole step, for the proof (b): row 3's model, its library's AdamW and row 3's schedule, taking
the steps this recipe's program takes, from the same start and on the same batches.

    oracle.py start ROW3 PINS DATA SETTINGS START
    oracle.py steps ROW3 PINS DATA SETTINGS START

ROW3      row 3's recipe folder (`train-language-model`). Its programs are imported from ROW3/scripts as they stand:
          this file changes none of them and copies none of them.
PINS      the training part: row 3's list of pins
DATA      the folder that holds those files
SETTINGS  the proof's settings file. Its dropout is 0: the two stacks' random streams differ, so a mask of one is
          not a mask of the other.
START     a folder. `start` writes it; `steps` reads it.

`start` writes the two things both stacks then take:
- START/model.safetensors: the weights row 3's model gives itself from the settings' seed, in row 3's form, written
  by row 3's `weights` (`scripts/model.py`). Row 3's own checkpoints are `torch.save` bytes, which this recipe does
  not read; this is the same model at step 0, in the form both read.
- START/batches.u32: the window starts of the batches of every step and of one batch more, in the order row 3's
  `Batches` (`scripts/data.py`) hands them out: `batch` numbers a step, each 32 bits, the low byte first. A window
  start is the index of the window's first token in all files' tokens laid end to end, as row 3's `windows` counts.

`steps` loads START/model.safetensors into row 3's model, takes the settings' steps on the batches of
START/batches.u32 with the optimizer and the schedule of row 3's `train.py`, and prints

    oracle loss after <N> steps <loss>

the loss of the one batch more, with nothing updated: the number this recipe's program prints as
`loss after <N> steps <loss>` when it is given `--start START --batches START/batches.u32 --loss-after`.

Nothing here is timed. A fault ends it with exit 1 and one line.
"""

import argparse
import sys
from pathlib import Path


def tokens_of(row3, settings, args):
    """All files' tokens end to end and the start of every window, as row 3's `train.py` makes them."""
    choice = settings["tokenizer"]
    files = row3.read_files(args.PINS, args.DATA)
    if choice["method"] == "ids":
        parts = [row3.token_ids(args.DATA / name, data, choice["bits"], choice["size"]) for name, data in files]
        size = choice["size"]
    else:
        vocabulary = row3.tokenizer.learn([data for _, data in files], row3.tokenizer.size_of(choice))
        parts = [row3.tokenizer.encode(vocabulary, data) for _, data in files]
        size = len(vocabulary["counts"])
    return size, *row3.windows(parts, settings["model"]["context"])


def run(args):
    sys.path.insert(0, str((args.ROW3 / "scripts").resolve()))  # row 3's programs, as they stand
    import torch
    from torch.nn import functional as F

    import train as row3  # row 3's train.py: it runs nothing when it is imported

    settings = row3.read_settings(args.SETTINGS)
    sizes, steps, batch = settings["model"], settings["steps"], settings["batch"]
    if sizes["dropout"] != 0:
        raise ValueError(f"{args.SETTINGS}: the oracle's settings must set the model's dropout to 0")
    if settings["half_precision"]:
        raise ValueError(f"{args.SETTINGS}: the oracle computes in full precision")
    torch.use_deterministic_algorithms(bool(settings["deterministic"]))
    if settings["threads"]:
        torch.set_num_threads(settings["threads"])
    torch.manual_seed(settings["seed"])
    size, tokens, starts = tokens_of(row3, settings, args)
    config = {"vocabulary": size, **sizes}

    if args.form == "start":
        model = row3.LanguageModel(**config)
        batches = row3.Batches(tokens, starts, sizes["context"], batch, settings["seed"])
        chosen = []
        for _ in range(steps + 1):
            _, index = batches.place
            batches.next()
            chosen.append(batches.starts[batches.ordered[1][index * batch : (index + 1) * batch]])
        args.START.mkdir(parents=True, exist_ok=True)
        row3.write_whole(args.START / "model.safetensors", row3.weights(model))
        data = b"".join(int(start).to_bytes(4, "little") for start in torch.cat(chosen).tolist())
        row3.write_whole(args.START / "batches.u32", data)
        print(f"oracle start: {args.START}/model.safetensors, and {steps + 1} batches of {batch} window starts")
        return

    from model import read_weights

    device = torch.device("cuda" if torch.cuda.is_available() else "cpu")
    data = (args.START / "batches.u32").read_bytes()
    chosen = torch.tensor([int.from_bytes(data[at : at + 4], "little") for at in range(0, len(data), 4)])
    if len(chosen) < (steps + 1) * batch:
        raise ValueError(f"{args.START}/batches.u32: fewer than the {steps + 1} batches of {batch} the steps read")
    model = row3.LanguageModel(**config)
    model.load_state_dict(read_weights(args.START / "model.safetensors"))
    model = model.to(device)
    optimizer = row3.optimizer_of(model, settings["optimizer"])
    span = torch.arange(sizes["context"])

    def loss_of(step):
        at = chosen[step * batch : (step + 1) * batch][:, None] + span
        read, following = tokens[at].to(device), tokens[at + 1].to(device)
        return F.cross_entropy(model(read).flatten(0, 1), following.flatten())

    model.train()
    for step in range(steps):
        for group in optimizer.param_groups:
            group["lr"] = settings["optimizer"]["lr"] * row3.share_of_rate(settings["schedule"], step, steps)
        loss = loss_of(step)
        optimizer.zero_grad(set_to_none=True)
        loss.backward()
        optimizer.step()
    with torch.no_grad():
        after = loss_of(steps).item()
    print(f"oracle loss after {steps} steps {after:.6f}, torch {torch.__version__} on {device.type}")


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("form", choices=("start", "steps"))
    for name in ("ROW3", "PINS", "DATA", "SETTINGS", "START"):
        parser.add_argument(name, type=Path)
    try:
        run(parser.parse_args())
    except (OSError, ValueError, KeyError) as error:
        sys.exit(f"oracle.py: {error}")


if __name__ == "__main__":
    main()
