#!/usr/bin/env python3
"""The files of a run: data named by a list of pins, cut into windows of tokens, in an order that follows from the seed.
A file is text for a tokenizer, or token ids already (`token_ids`).

    data.py FOLDER NAME...

prints the list of pins of the named files of FOLDER. A list of pins is a JSON list, one object a file:
{"name": "english.txt", "bytes": 4783, "sha256": "<64 hex digits>"}. `name` is the file's path under the data folder.
A file whose length or hash is not its pin's ends the program that reads it.
"""

import hashlib
import json
import os
import sys
import time
from pathlib import Path

import torch


def read_json(path, kind):
    """The JSON value a file holds: a `dict` or a `list`, as the caller says."""
    try:
        value = json.loads(path.read_bytes())
    except ValueError as error:
        raise ValueError(f"{path}: {error}") from None
    if not isinstance(value, kind):
        raise ValueError(f"{path}: not a JSON {'object' if kind is dict else 'list'}")
    return value


def write_whole(path, data):
    """Write a file whole: under a new name first, then renamed, so that a reader finds all of it or none of it."""
    path.parent.mkdir(parents=True, exist_ok=True)
    new = path.with_name(path.name + ".new")
    with open(new, "wb") as file:
        file.write(data)
        file.flush()
        os.fsync(file.fileno())
    os.replace(new, path)


def write_json(path, value):
    write_whole(path, (json.dumps(value, sort_keys=True) + "\n").encode())


def pin_of(name, data):
    return {"name": name, "bytes": len(data), "sha256": hashlib.sha256(data).hexdigest()}


def read_files(pins, folder):
    """The name and the bytes of every file a list of pins names, in the list's order, each held against its pin."""
    files = []
    for pin in read_json(pins, list):
        name = pin.get("name") if isinstance(pin, dict) else None
        if not isinstance(name, str) or os.path.isabs(name) or ".." in name.split("/"):
            raise ValueError(f"{pins}: every pin needs a `name` under the data folder")
        data = (folder / name).read_bytes()
        mine = pin_of(name, data)
        if (pin.get("bytes"), pin.get("sha256")) != (mine["bytes"], mine["sha256"]):
            raise ValueError(f"{folder / name}: not the bytes that its pin in {pins} names")
        files.append((name, data))
    if not files:
        raise ValueError(f"{pins}: names no file")
    return files


def token_ids(path, data, bits, size):
    """The token ids a file holds, taken as they are: whole numbers of `bits` bits, the low byte first, from the file's
    first byte to its last. No tokenizer runs. Every id is under `size`, the size of the vocabulary: the first that is
    not ends the program that reads the file, named by the file and its place in it."""
    if bits not in (16, 32) or type(size) is not int or size < 1:
        raise ValueError('token ids take "bits" 16 or 32 and a "size" of the vocabulary of 1 or more')
    width = int(bits) // 8
    if len(data) % width:
        raise ValueError(f"{path}: {len(data)} bytes are not a whole number of {bits}-bit token ids")
    if not data:
        return torch.empty(0, dtype=torch.long)
    parts = torch.frombuffer(bytearray(data), dtype=torch.uint8).long().view(-1, width)
    ids = sum(parts[:, byte] << 8 * byte for byte in range(width))
    over = torch.nonzero(ids >= size)
    if len(over):
        index = over[0].item()
        raise ValueError(
            f"{path}: the token id {ids[index].item()} at index {index} (byte {index * width}) "
            f"is not under the vocabulary's size {size}"
        )
    return ids


def windows(parts, context):
    """All files' tokens end to end, and the start of every window: `context` tokens whose next token is in the same
    file. The windows of a file lie side by side, so one pass reads each token once."""
    starts, offset = [], 0
    for ids in parts:
        starts.append(offset + torch.arange(0, max(len(ids) - context, 0), context))
        offset += len(ids)
    return torch.cat(parts), torch.cat(starts)


def order(seed, number, count):
    """The order of `count` windows in pass `number` over the data. It follows from the seed and the pass alone."""
    digest = hashlib.sha256(f"{seed} {number}".encode()).digest()
    generator = torch.Generator().manual_seed(int.from_bytes(digest[:8], "little") >> 1)
    return torch.randperm(count, generator=generator)


class Batches:
    """Batches of windows, pass after pass. `place` is [the pass, the batch in it] of the batch that comes next: it
    is all that a checkpoint keeps of the data. A pass ends with its last full batch."""

    def __init__(self, tokens, starts, context, size, seed):
        if len(starts) < size:
            raise ValueError(f"the training part holds {len(starts)} windows of {context} tokens, fewer than one batch")
        self.tokens, self.starts, self.size, self.seed = tokens, starts, size, seed
        self.span = torch.arange(context)
        self.place = [0, 0]
        self.ordered = None  # the pass, and the order of its windows

    def next(self):
        """The next batch: the tokens read, and at each place the token that follows."""
        number, batch = self.place
        if self.ordered is None or self.ordered[0] != number:
            self.ordered = (number, order(self.seed, number, len(self.starts)))
        chosen = self.starts[self.ordered[1][batch * self.size : (batch + 1) * self.size]]
        at = chosen[:, None] + self.span
        last = (batch + 2) * self.size > len(self.starts)
        self.place = [number + 1, 0] if last else [number, batch + 1]
        return self.tokens[at], self.tokens[at + 1]


def clock(device):
    """The time now, once a card has done all it was given: the one timer of the loop and of the evaluation."""
    if device.type == "cuda":
        torch.cuda.synchronize()
    return time.perf_counter()


def main():
    folder, *names = map(Path, sys.argv[1:] or sys.exit(__doc__))
    print(json.dumps([pin_of(str(name), (folder / name).read_bytes()) for name in names], indent=1))


if __name__ == "__main__":
    main()
