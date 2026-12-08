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
the end). line(result) is the one line a check prints of it. paired_steps(names, old, new, pairs, warm): calls made
in order (each on what the one before gave), paired call by call; one such result a name. Starts nothing, needs nothing but the standard library."""
import os, statistics, time


def paired_pass(name, old, new, pairs=100, warm=3, prep_old=None, prep_new=None):
    # prep_old and prep_new (row m3-piece-5-clocks-are-paired): callables of (i) made on that side just before its call,
    # OUTSIDE the clock (what the call needs first, as a hook start before its hook end); none: nothing before.
    prep = {id(old): prep_old, id(new): prep_new}

    def clocked(f, i):
        if prep.get(id(f)):
            prep[id(f)](i)
        t0 = time.monotonic()
        n = f(i)
        return time.monotonic() - t0, n

    for i in range(warm):
        f, g = (old, new) if i % 2 == 0 else (new, old)
        clocked(f, -1 - i), clocked(g, -1 - i)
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


def paired_steps(names, old, new, pairs=60, warm=2, prep_old=None, prep_new=None):
    """Calls that are made in order, each on what the one before gave (a verb's writes), paired call by call (row
    m3-piece-5-clocks-are-paired): `old` and `new` are callables of (i, name) that make the named call once in run i (the
    i-th time through `names`, in their order) and return its answer's size in bytes. In run i each call is made on both
    sides back to back, old then new when i is even, new then old when i is odd, the clock around each: each call's two
    times are a pair as in paired_pass, and both sides' state goes on alike. `warm` runs first, not counted. It returns a
    list, one result a name in the order of `names`, each the dict paired_pass returns (line(r) prints it). prep_old and
    prep_new (row m3-hook-start-flat-clock-is-paired): callables of (i, name) made on that side just before its call,
    OUTSIDE the clock, as paired_pass's; none: nothing before."""
    prep = {id(old): prep_old, id(new): prep_new}

    def made(f, i, k):
        if prep.get(id(f)):
            prep[id(f)](i, k)
        return f(i, k)

    for i in range(warm):
        for k in names:
            f, g = (old, new) if i % 2 == 0 else (new, old)
            made(f, -1 - i, k), made(g, -1 - i, k)

    def clocked(f, i, k):
        if prep.get(id(f)):
            prep[id(f)](i, k)
        t0 = time.monotonic()
        n = f(i, k)
        return time.monotonic() - t0, n

    load0 = os.getloadavg()[0]
    to, tn = {k: [] for k in names}, {k: [] for k in names}
    so, sn = {k: set() for k in names}, {k: set() for k in names}
    for i in range(pairs):
        for k in names:
            if i % 2 == 0:
                a, x = clocked(old, i, k)
                b, y = clocked(new, i, k)
            else:
                b, y = clocked(new, i, k)
                a, x = clocked(old, i, k)
            to[k].append(a), tn[k].append(b), so[k].add(x), sn[k].add(y)
    load1 = os.getloadavg()[0]
    return [{"name": k, "pairs": pairs, "old": to[k], "new": tn[k], "old_median": statistics.median(to[k]), "new_median": statistics.median(tn[k]),
             "ratio": statistics.median(a / b if b > 0 else float("inf") for a, b in zip(to[k], tn[k])),
             "sizes_old": so[k], "sizes_new": sn[k], "load": (load0, load1)} for k in names]

def line(r):
    sz = lambda s: "/".join(str(x) for x in sorted(s))
    return (f"{r['name']}: old {r['old_median']:.4f} s, new {r['new_median']:.4f} s, paired ratio {r['ratio']:.2f} "
            f"({r['pairs']} pairs; answers {sz(r['sizes_old'])} and {sz(r['sizes_new'])} bytes; host's 1-minute load {r['load'][0]:.1f} to {r['load'][1]:.1f})")
