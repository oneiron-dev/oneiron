#!/usr/bin/env python3
"""Train a small language model from nothing, or go on with a run that was stopped.

    train.py PINS DATA SETTINGS CHECKPOINTS OUT

PINS         the training part: a JSON list of its files, each {"name", "bytes", "sha256"} (data.py prints one)
DATA         the folder that holds those files
SETTINGS     a JSON object; what it does not name takes its value from DEFAULTS below
CHECKPOINTS  the folder of the run's checkpoints; when it holds a whole one, the run goes on from the last
OUT          the folder for the result: model.safetensors, vocabulary.json, config.json and report.json

The held-out part is never named here: evaluate.py reads it, after the run.
A file that does not read or is not what its pin names, a token id that is not under the vocabulary's size, or a
setting that does not fit, ends the run with exit 1.
"""

import argparse
import hashlib
import io
import math
import os
import platform
import sys
from pathlib import Path

import torch
from torch.nn import functional as F

sys.path.insert(0, str(Path(__file__).resolve().parent))  # `python3 -I` leaves the program's folder off the path
import tokenizer
from data import Batches, clock, pin_of, read_files, read_json, token_ids, windows, write_json, write_whole
from model import LanguageModel, weights

DEFAULTS = {
    "seed": 0,
    "threads": 0,  # 0: as many as the library takes by itself
    "deterministic": True,  # the library's switch for the same bytes from the same run
    "half_precision": False,  # on a card alone; the CPU always computes in full precision
    # "bytes"; or "merges", with the size of the vocabulary to learn; or "ids": the files are token ids of so many
    # bits already, each under the size of the vocabulary, and no tokenizer runs
    "tokenizer": {"method": "bytes", "size": 512, "bits": 16},
    "model": {"context": 256, "layers": 4, "heads": 4, "width": 256, "dropout": 0.0},
    "batch": 32,
    "steps": 1000,
    "optimizer": {"name": "AdamW", "lr": 0.001},  # a class of torch.optim, and its arguments
    "schedule": {"name": "cosine", "warmup": 100, "floor": 0.1},  # constant, linear or cosine
    "checkpoints": {"every": 100, "keep": 2},
    "predicts_next_token": True,  # false: a model of another kind; evaluate.py does not hold it to its causality case
}
SCHEDULES = {
    "constant": lambda done, floor: 1.0,
    "linear": lambda done, floor: floor + (1 - floor) * (1 - done),
    "cosine": lambda done, floor: floor + (1 - floor) * (1 + math.cos(math.pi * done)) / 2,
}
DIGEST = 32


def read_settings(path):
    """The settings: the defaults, with what SETTINGS names laid over them. A name that is not known is refused."""
    given, settings = read_json(path, dict), {}
    for name, default in DEFAULTS.items():
        value = given.pop(name, default)
        if isinstance(default, dict):
            unknown = () if name == "optimizer" else sorted(set(value) - set(default))
            if unknown:
                raise ValueError(f'{path}: "{name}" has no setting {", ".join(unknown)}')
            value = {**default, **value}
        settings[name] = value
    if given:
        raise ValueError(f"{path}: there is no setting {', '.join(sorted(given))}")
    if not all(type(count) is int and count > 0 for count in (settings["steps"], settings["checkpoints"]["every"])):
        raise ValueError(f'{path}: "steps" and the checkpoints\' "every" must be whole numbers above 0')
    if settings["schedule"]["name"] not in SCHEDULES:
        raise ValueError(f'{path}: the schedule must be one of {", ".join(SCHEDULES)}')
    if type(settings["predicts_next_token"]) is not bool:
        raise ValueError(f'{path}: "predicts_next_token" must be true or false')
    return settings


def optimizer_of(model, choice):
    """The optimizer the settings name: a class of torch.optim, given every other setting as its argument."""
    arguments = dict(choice)
    kind = getattr(torch.optim, arguments.pop("name"), None)
    if not (isinstance(kind, type) and issubclass(kind, torch.optim.Optimizer)):
        raise ValueError(f'the optimizer "{choice["name"]}" is no optimizer of torch.optim')
    try:
        return kind(model.parameters(), **arguments)
    except TypeError as error:
        raise ValueError(f"the optimizer's settings: {error}") from None


def share_of_rate(schedule, step, steps):
    """The share of the optimizer's rate one step takes: a climb over the warmup, then the schedule's own shape."""
    warmup = schedule["warmup"]
    if step < warmup:
        return (step + 1) / warmup
    return SCHEDULES[schedule["name"]]((step - warmup) / max(steps - warmup, 1), schedule["floor"])


def saved(value):
    """What torch.save makes of a value, as bytes."""
    file = io.BytesIO()
    torch.save(value, file)
    return file.getvalue()


def loaded(data):
    return torch.load(io.BytesIO(data), map_location="cpu", weights_only=True)


def write_checkpoint(folder, step, state, keep):
    """One checkpoint, written whole: what torch.save makes of `state`, then the SHA-256 of those bytes."""
    data = saved(state)
    write_whole(folder / f"step-{step:08d}.checkpoint", data + hashlib.sha256(data).digest())
    for old in sorted(folder.glob("step-*.checkpoint"))[:-keep]:
        old.unlink()


def last_whole_checkpoint(folder):
    """The newest checkpoint whose bytes are whole, and the names of the newer ones passed over. A file under a new
    name that was never renamed is no checkpoint."""
    passed = []
    for path in sorted(folder.glob("step-*.checkpoint"), reverse=True):
        data = path.read_bytes()
        if len(data) > DIGEST and hashlib.sha256(data[:-DIGEST]).digest() == data[-DIGEST:]:
            return loaded(data[:-DIGEST]), passed
        passed.append(path.name)
    return None, passed


def train(args):
    settings = read_settings(args.SETTINGS)
    run = hashlib.sha256(args.SETTINGS.read_bytes() + args.PINS.read_bytes()).hexdigest()
    seed, steps, sizes = settings["seed"], settings["steps"], settings["model"]
    if settings["deterministic"]:
        os.environ.setdefault("CUBLAS_WORKSPACE_CONFIG", ":4096:8")  # a card's matrix library asks for it
        torch.use_deterministic_algorithms(True)
    if settings["threads"]:
        torch.set_num_threads(settings["threads"])
    device = torch.device("cuda" if torch.cuda.is_available() else "cpu")  # a card when the unit is given one
    half = bool(settings["half_precision"]) and device.type == "cuda"
    torch.manual_seed(seed)

    files = read_files(args.PINS, args.DATA)
    state, passed = last_whole_checkpoint(args.CHECKPOINTS)
    if state and state["run"] != run:
        raise ValueError(f"{args.CHECKPOINTS}: holds checkpoints of other settings or other pins")
    choice = settings["tokenizer"]
    if choice["method"] == "ids":  # token ids already: no tokenizer runs, and the vocabulary is the count of each id
        parts = [token_ids(args.DATA / name, data, choice["bits"], choice["size"]) for name, data in files]
        counts = torch.bincount(torch.cat(parts), minlength=choice["size"])
        vocabulary = {"bits": choice["bits"], "counts": counts.tolist()}
    else:
        if state:
            vocabulary = state["vocabulary"]
        else:
            vocabulary = tokenizer.learn([data for _, data in files], tokenizer.size_of(choice))
        parts = [tokenizer.encode(vocabulary, data) for _, data in files]
    config = {"vocabulary": len(vocabulary["counts"]), **sizes}
    tokens, starts = windows(parts, sizes["context"])
    batches = Batches(tokens, starts, sizes["context"], settings["batch"], seed)
    model = LanguageModel(**config).to(device)
    optimizer = optimizer_of(model, settings["optimizer"])
    scaler = torch.amp.GradScaler(device.type, enabled=half)
    library = {"model": model, "optimizer": optimizer, "scaler": scaler}
    first, loss = 0, None
    if state:
        first, loss, batches.place = state["step"], state["loss"], state["place"]
        for name, part in library.items():
            part.load_state_dict(loaded(state[name]))
        torch.set_rng_state(loaded(state["random"]))
        if device.type == "cuda":
            torch.cuda.set_rng_state_all(loaded(state["random_card"]))

    model.train()
    started = clock(device)
    for step in range(first, steps):
        for group in optimizer.param_groups:
            group["lr"] = settings["optimizer"]["lr"] * share_of_rate(settings["schedule"], step, steps)
        read, following = (part.to(device) for part in batches.next())
        with torch.autocast(device.type, dtype=torch.float16, enabled=half):
            loss = F.cross_entropy(model(read).flatten(0, 1), following.flatten())
        optimizer.zero_grad(set_to_none=True)
        scaler.scale(loss).backward()
        scaler.step(optimizer)
        scaler.update()
        if (step + 1) % settings["checkpoints"]["every"] == 0 or step + 1 == steps:
            loss = loss.item()
            # Each state of the library is saved by itself, so that its bytes do not hang on what stands beside
            # it: a run that went on then writes the checkpoints of the run that was never stopped.
            state = {
                "run": run,
                "step": step + 1,
                "loss": loss,
                "place": batches.place,
                "vocabulary": vocabulary,
                **{name: saved(part.state_dict()) for name, part in library.items()},
                "random": saved(torch.get_rng_state()),
                "random_card": saved(torch.cuda.get_rng_state_all() if device.type == "cuda" else []),
            }
            write_checkpoint(args.CHECKPOINTS, step + 1, state, settings["checkpoints"]["keep"])
    seconds = clock(device) - started

    result = {"model.safetensors": weights(model)}
    write_whole(args.OUT / "model.safetensors", result["model.safetensors"])
    kind = {"predicts_next_token": settings["predicts_next_token"]}  # what evaluate.py reads beside the model's sizes
    for name, value in (("vocabulary.json", vocabulary), ("config.json", {**config, **kind})):
        write_json(args.OUT / name, value)
        result[name] = (args.OUT / name).read_bytes()
    seen = (steps - first) * settings["batch"] * sizes["context"]
    report = {
        "library": {"torch": torch.__version__, "python": platform.python_version()},
        "device": device.type,
        "half_precision": half,
        "threads": torch.get_num_threads(),
        "settings": settings,
        "parameters": sum(tensor.numel() for tensor in model.parameters()),
        "from_step": first,
        "passed_over": passed,
        "training_loss": loss,
        # The loop's own timer: from before its first step to after its last, the checkpoints' writing in it.
        "timer": {"seconds": seconds, "steps": steps - first, "tokens": seen, "tokens_a_second": seen / seconds},
        "files": [pin_of(name, data) for name, data in result.items()],
    }
    write_json(args.OUT / "report.json", report)
    print(
        f"steps {first} to {steps}, {seconds:.2f} s, {seen / seconds:.0f} tokens a second, "
        f"training loss {loss:.4f}, torch {torch.__version__} on {device.type}"
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    for name in ("PINS", "DATA", "SETTINGS", "CHECKPOINTS", "OUT"):
        parser.add_argument(name, type=Path)
    try:
        train(parser.parse_args())
    except (OSError, ValueError) as error:
        sys.exit(f"train.py: {error}")


if __name__ == "__main__":
    main()
