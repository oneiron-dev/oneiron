#!/usr/bin/env python3
"""Train one yes/no decision: one weight, one pass over the rows, in their order.

    train.py ROWS SETTINGS OUT [BASE]

ROWS      JSON lines, each {"x": a number, "y": 0 or 1}; other fields and blank lines are passed over
SETTINGS  a JSON object; "rate" is the size of a step (0.25 when it is not given)
OUT       the file for the trained weight: safetensors, one tensor `weight`, F32, shape [1]
BASE      a weight to start from, in OUT's form; without it the weight starts at zero

Each row does weight += rate * (y - weight * x) * x. Python's standard library is all it needs.
An input that does not read, or a weight past F32's range, ends the run with exit 1 and OUT unwritten.
"""

import argparse
import json
import struct
import sys
from pathlib import Path

DEFAULT_RATE = 0.25
HEADER = {"weight": {"dtype": "F32", "shape": [1], "data_offsets": [0, 4]}}
F32_MAX = (2 - 2**-23) * 2.0**127


def is_number(value, most=sys.float_info.max):
    """Whether a JSON value is a finite number no larger than `most` (true and false are not numbers)."""
    return type(value) in (int, float) and abs(value) <= most


def read_object(data, where):
    """The JSON object the bytes `data` hold; `where` names their source in a fault."""
    try:
        value = json.loads(data)
    except ValueError as error:
        raise ValueError(f"{where}: {error}") from None
    if not isinstance(value, dict):
        raise ValueError(f"{where}: not a JSON object")
    return value


def read_rows(path):
    """Yield each row's x and y, in file order, one line in memory at a time."""
    with open(path, "rb") as lines:
        for number, line in enumerate(lines, 1):
            if not line.strip():
                continue
            row = read_object(line, f"{path} line {number}")
            x, y = row.get("x"), row.get("y")
            if not is_number(x) or y not in (0, 1):
                raise ValueError(f'{path} line {number}: "x" must be a finite number and "y" 0 or 1')
            yield x, y


def read_rate(path):
    """The rate SETTINGS names, or the default."""
    rate = read_object(path.read_bytes(), path).get("rate", DEFAULT_RATE)
    if not is_number(rate):
        raise ValueError(f'{path}: "rate" must be a finite number')
    return rate


def read_weight(path):
    """The weight in a safetensors file that holds this one tensor and no other."""
    data = path.read_bytes()
    end = 8 + int.from_bytes(data[:8], "little")
    header = read_object(data[8:end], path)
    header.pop("__metadata__", None)
    if header != HEADER or len(data) != end + 4:
        raise ValueError(f"{path}: must hold one tensor `weight`, F32, shape [1], and nothing else")
    (weight,) = struct.unpack("<f", data[end:])
    if not is_number(weight):
        raise ValueError(f"{path}: the weight is not a finite number")
    return weight


def write_weight(path, weight):
    """Write the weight as safetensors, its header padded to 8 bytes as the format's own writer does."""
    if not is_number(weight, F32_MAX):
        raise ValueError("the weight went past F32's range: lower the rate or scale x down")
    header = json.dumps(HEADER, separators=(",", ":")).encode()
    header += b" " * (-len(header) % 8)
    path.write_bytes(len(header).to_bytes(8, "little") + header + struct.pack("<f", weight))


def train(rows, rate, weight):
    """One pass, in order: each row takes one step down the slope of (y - weight * x)**2 / 2."""
    count = 0
    for count, (x, y) in enumerate(rows, 1):
        weight += rate * (y - weight * x) * x
    return weight, count


def main():
    parser = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter
    )
    for name in ("ROWS", "SETTINGS", "OUT"):
        parser.add_argument(name, type=Path)
    parser.add_argument("BASE", type=Path, nargs="?")
    args = parser.parse_args()
    try:
        start = 0.0 if args.BASE is None else read_weight(args.BASE)
        rate = read_rate(args.SETTINGS)
        weight, count = train(read_rows(args.ROWS), rate, start)
        write_weight(args.OUT, weight)
        print(f"rows {count}, rate {rate}, weight {start} -> {read_weight(args.OUT)}")
    except (OSError, ValueError) as error:
        sys.exit(f"train.py: {error}")


if __name__ == "__main__":
    main()
