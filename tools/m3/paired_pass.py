#!/usr/bin/env python3
"""paired_pass.py: THE PAIRED PASS of a timing check (row m3-old-vault-call-beside-a-new-one). One call is made in two
vaults, pair after pair in one pass, so the host's load falls on both sides of each pair alike: a stage after a stage
measures the load as much as the vault, a pair does not. A timing check takes it by
    sys.path.insert(0, "<tree>/tools/m3"); from paired_pass import paired_pass, line
paired_pass(name, old, new, pairs=100, warm=3): `old` and `new` are callables of (i) that make the call once, the i-th
time, and return its answer's size in bytes; the clock is taken around each. Pair i runs old then new when i is even,
new then old when i is odd (neither side always goes first). `warm` pairs run first and are not counted. It returns a
dict: name, pairs, old and new (each call's seconds), old_median, new_median, ratio (the median of the paired ratios
old_i / new_i), sizes_old and sizes_new (the sets of answer sizes), load (the host's 1-minute load at the start and at
the end). line(result) is the one line a check prints of it. Starts nothing, needs nothing but the standard library."""
import os, statistics, time


def paired_pass(name, old, new, pairs=100, warm=3):
    def clocked(f, i):
        t0 = time.monotonic()
        n = f(i)
        return time.monotonic() - t0, n

    for i in range(warm):
        f, g = (old, new) if i % 2 == 0 else (new, old)
        f(-1 - i), g(-1 - i)
    load0 = os.getloadavg()[0]
    to, tn, so, sn = [], [], set(), set()
    for i in range(pairs):
        if i % 2 == 0:
            a, x = clocked(old, i)
            b, y = clocked(new, i)
        else:
            b, y = clocked(new, i)
            a, x = clocked(old, i)
        to.append(a), tn.append(b), so.add(x), sn.add(y)
    load1 = os.getloadavg()[0]
    return {"name": name, "pairs": pairs, "old": to, "new": tn, "old_median": statistics.median(to), "new_median": statistics.median(tn),
            "ratio": statistics.median(a / b if b > 0 else float("inf") for a, b in zip(to, tn)),
            "sizes_old": so, "sizes_new": sn, "load": (load0, load1)}


def line(r):
    sz = lambda s: "/".join(str(x) for x in sorted(s))
    return (f"{r['name']}: old {r['old_median']:.4f} s, new {r['new_median']:.4f} s, paired ratio {r['ratio']:.2f} "
            f"({r['pairs']} pairs; answers {sz(r['sizes_old'])} and {sz(r['sizes_new'])} bytes; host's 1-minute load {r['load'][0]:.1f} to {r['load'][1]:.1f})")
