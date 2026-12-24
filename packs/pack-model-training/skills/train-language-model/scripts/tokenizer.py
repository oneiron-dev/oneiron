#!/usr/bin/env python3
"""The tokenizer: a text is its bytes, or the tokens of a vocabulary learned from the training part by merging pairs.

    tokenizer.py learn PINS DATA SIZE VOCABULARY    learn a vocabulary of SIZE tokens from the files PINS names
    tokenizer.py encode [VOCABULARY]                text on standard input, token ids on standard output
    tokenizer.py decode [VOCABULARY]                token ids on standard input, text on standard output

Tokens 0 to 255 are the bytes, so every text passes and comes back byte for byte, in any language and with characters
no vocabulary has seen. Without VOCABULARY the tokens are the bytes alone. Learning merges the pair of neighbouring
tokens that the training part holds most often into one new token, again and again, until the vocabulary has SIZE
tokens or no pair comes twice. No pair reaches from one file into the next.

VOCABULARY is a JSON object: `merges`, the pairs in the order they were learned (token 256 is the first pair), and
`counts`, how often the training part holds each token (the unigram baseline of evaluate.py).
"""

import argparse
import sys
from pathlib import Path

import torch

sys.path.insert(0, str(Path(__file__).resolve().parent))  # `python3 -I` leaves the program's folder off the path
from data import read_files, read_json, write_json

BYTES = 256
BYTES_ALONE = {"merges": []}


def size_of(choice):
    """The size of the vocabulary that the setting `tokenizer` asks for."""
    if choice["method"] == "bytes":
        return BYTES
    if choice["method"] == "merges" and type(choice["size"]) is int and choice["size"] >= BYTES:
        return choice["size"]
    raise ValueError(
        '"tokenizer" must be {"method": "bytes"}, {"method": "merges", "size": 256 or more} '
        'or, for files of token ids, {"method": "ids"}'
    )


def ids_of(data):
    return torch.frombuffer(bytearray(data), dtype=torch.uint8).long() if data else torch.empty(0, dtype=torch.long)


def merge(ids, left, right, new):
    """`ids` with each pair `left right` made the one token `new`, from the front, no token used twice."""
    if not len(ids):
        return ids
    hit = (ids[:-1] == left) & (ids[1:] == right)
    if left == right:  # in a row of one token the pairs overlap: take the first, the third and so on
        place = torch.arange(len(hit))
        miss = torch.cummax(torch.where(hit, -1, place), 0).values  # the last place before here that is no pair
        hit &= (place - miss) % 2 == 1
    none = hit.new_zeros(1)
    return torch.where(torch.cat([hit, none]), new, ids)[~torch.cat([none, hit])]


def learn(texts, size):
    """The vocabulary of at most `size` tokens learned from the files' bytes, with the count of each token in them."""
    ids = torch.cat([part for text in texts for part in (ids_of(text), torch.tensor([-1]))])  # -1 ends a file
    merges = []
    while BYTES + len(merges) < size:
        left, right = ids[:-1], ids[1:]
        inside = (left >= 0) & (right >= 0)
        pairs, counts = torch.unique(left[inside] * size + right[inside], return_counts=True)
        if not len(pairs) or counts.max() < 2:
            break
        pair = pairs[counts.argmax()].item()  # of the pairs that come most often, the one of the lowest ids
        merges.append([pair // size, pair % size])
        ids = merge(ids, *merges[-1], BYTES + len(merges) - 1)
    return {"merges": merges, "counts": torch.bincount(ids[ids >= 0], minlength=BYTES + len(merges)).tolist()}


def read_vocabulary(path):
    """A vocabulary file, each of its merges checked to join two tokens that stand before it."""
    vocabulary = read_json(path, dict)
    merges = vocabulary.get("merges")
    fits = isinstance(merges, list) and all(
        isinstance(pair, list) and len(pair) == 2 and all(type(token) is int and 0 <= token < number for token in pair)
        for number, pair in enumerate(merges, BYTES)
    )
    if not fits:
        raise ValueError(f"{path}: `merges` must be a list of pairs of earlier tokens")
    return vocabulary


def encode(vocabulary, data):
    """The token ids of some bytes: the bytes themselves, then every merge in the order it was learned."""
    ids = ids_of(data)
    for number, (left, right) in enumerate(vocabulary["merges"], BYTES):
        ids = merge(ids, left, right, number)
    return ids


def pieces(vocabulary):
    """The bytes of every token, by its id."""
    table = [bytes([byte]) for byte in range(BYTES)]
    for left, right in vocabulary["merges"]:
        table.append(table[left] + table[right])
    return table


def decode(vocabulary, ids):
    """The bytes that a list of token ids stands for."""
    table = pieces(vocabulary)
    if not all(0 <= token < len(table) for token in ids):
        raise ValueError(f"a token id is not one of the vocabulary's {len(table)}")
    return b"".join(table[token] for token in ids)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    commands = parser.add_subparsers(dest="command", required=True)
    learning = commands.add_parser("learn")
    learning.add_argument("PINS", type=Path)
    learning.add_argument("DATA", type=Path)
    learning.add_argument("SIZE", type=int)
    learning.add_argument("VOCABULARY", type=Path)
    for name in ("encode", "decode"):
        commands.add_parser(name).add_argument("VOCABULARY", type=Path, nargs="?")
    args = parser.parse_args()
    try:
        if args.command == "learn":
            size = size_of({"method": "merges", "size": args.SIZE})
            vocabulary = learn([data for _, data in read_files(args.PINS, args.DATA)], size)
            write_json(args.VOCABULARY, vocabulary)
            print(f"tokens {len(vocabulary['counts'])}, merges {len(vocabulary['merges'])}")
            return
        vocabulary = read_vocabulary(args.VOCABULARY) if args.VOCABULARY else BYTES_ALONE
        if args.command == "encode":
            print(*encode(vocabulary, sys.stdin.buffer.read()).tolist())
        else:
            sys.stdout.buffer.write(decode(vocabulary, [int(word) for word in sys.stdin.buffer.read().split()]))
    except (OSError, ValueError) as error:
        sys.exit(f"tokenizer.py: {error}")


if __name__ == "__main__":
    main()
