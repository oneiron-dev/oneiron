#!/usr/bin/env python3
"""act_memory_at_rest.py: the probe, the fill, the table by holder and the size an act of tools/m3/act_memory_at_rest.sh
(row m3-an-act-is-small-in-memory). Run by that script alone, with M3_ONE (the standing vault's folder, as the write-flat
check's --stand leaves it), M3_M2 (tools/m2), M3_HERE (tools/m3) and M3_ACTS. The fill is act_is_small.sh's: the
write-flat check's own fill (tools/m3/write_flat_in_old_vault.py), imported, in act_is_small.py's mix."""
import json, os, sys

ONE = os.environ["M3_ONE"]
os.environ.setdefault("M3_OLD", ONE)
os.environ.setdefault("M3_NEW", ONE)
ACTS = int(os.environ.get("M3_ACTS", "4000"))
sys.path.insert(0, os.environ["M3_HERE"])
import write_flat_in_old_vault as wf  # noqa: E402
from write_flat_in_old_vault import Red, Side, acts, fill, note, settled, words, mb  # noqa: E402

BOUND = 70  # KB of RSS an act at rest, and KB an act of growth from the half to the whole; set before the mend
HEAD_RSS = 128.8  # KB an act at rest at 4002 acts at the head d728ecac99 (q173)
TOP = 14  # the largest holders printed a rest; the rest summed on one line


def status(side):
    return side.ask("status", {}).get("result") or {}


def fill_to(side, target):
    """act_is_small.py's mix, a slice of the write-flat check at a time, to `target` acts."""
    while acts(side) < target:
        n = min(wf.SLICE, target - acts(side))
        room = n * 8 // 20
        posts = room // 8
        notes = n - room
        held = notes // 3
        side.longest = (0.0, "none")
        fill(side, room - posts, posts, notes - held, held, acts(side))


def table(side, what):
    """The vault at rest: the bytes held by holder, the heap, the RSS. Printed, and given back."""
    waited, seq = settled(side)
    st = status(side)
    got = st.get("held_by_holder")
    if not isinstance(got, list):
        raise Red("the door's status names no held_by_holder: this program counts no bytes by holder")
    heap = st.get("heap") or {}
    rss = side.rss()
    n = acts(side)
    rows = sorted(((b, e, s, h) for h, e, b, s in got), reverse=True)
    held = sum(r[0] for r in rows)
    spare = sum(r[2] for r in rows)
    live = int(heap.get("live") or 0)
    print(f"at {what}: {n} acts, at rest after {waited:.1f} s (commit {seq}); RSS {mb(rss)} ({rss / n / 1024:.1f} KB an act), "
          f"heap live {mb(live)} ({live / n / 1024:.1f} KB an act), held by the store's structures {mb(held)} "
          f"({held / n / 1024:.1f} KB an act, of it spare capacity {mb(spare)})", flush=True)
    print(f"  {'holder':<44} {'entries':>9} {'bytes':>11} {'KB an act':>9} {'spare':>10}")
    for b, e, s, h in rows[:TOP]:
        print(f"  {h:<44} {e:>9} {b:>11} {b / n / 1024:>9.2f} {s:>10}")
    rest = rows[TOP:]
    if rest:
        print(f"  {'(' + str(len(rest)) + ' more holders)':<44} {sum(r[1] for r in rest):>9} {sum(r[0] for r in rest):>11} "
              f"{sum(r[0] for r in rest) / n / 1024:>9.2f} {sum(r[2] for r in rest):>10}")
    if live:
        print(f"  {'heap outside the store structures':<44} {'':>9} {live - held:>11} {(live - held) / n / 1024:>9.2f}")
        print(f"  {'RSS beyond the live heap':<44} {'':>9} {rss - live:>11} {(rss - live) / n / 1024:>9.2f}", flush=True)
    return n, rss


def probe_reads(side, before_turn, tag):
    """The probe as it reads: the note and the held note listed by their tags, the turn after the head before it, and the
    room's first page of two turns (two probe turns are written, so the room holds two before the fill)."""
    def notes_of(t):
        out = side.call("notes.list", {"kind": None, "tag": t, "about": None, "count": 4}).get("output")
        return json.dumps(out, sort_keys=True)
    def page_of(after, rows):
        out = side.call("talk.read.room", {"room": side.c["room"], "after": after, "rows": rows, "order": "OldestFirst", "limit": None}).get("output")
        # The room's head and whether more turns follow the page move as the room grows; the page itself does not.
        if isinstance(out, dict):
            out = {k: v for k, v in out.items() if k not in ("head", "more", "next_after")}
        return json.dumps(out, sort_keys=True)
    return {"a note": notes_of(f"{tag}-note"), "a held note by its holder": notes_of(f"{tag}-held"),
            "a turn": page_of(before_turn, 1), "a room page": page_of(None, 2)}


def main():
    side = Side("vault", ONE)
    side.s = side.session()
    side.head = side.room_head()
    tag = "memprobe"
    a = note("observation", f"memory probe note: {words(7, 3)}", f"wrote: {words(7, 17)}")
    a["tags"] = [f"{tag}-note"]
    h = note("decision", f"memory probe held note: {words(8, 3)}", f"wrote: {words(8, 17)}", held=True)
    h["tags"] = [f"{tag}-held"]
    side.call("notes.create", a)
    side.call("notes.create", h)
    side.done["notes"] += 1
    side.done["held"] += 1
    before_turn = side.head
    wf.turn(side, f"memory probe turn: the ledger page 0: {words(9, 12)}")
    wf.turn(side, f"memory probe turn: the ledger page 1: {words(10, 12)}")
    first = probe_reads(side, before_turn, tag)
    for k, v in first.items():
        if len(v) < 40:
            raise Red(f"the probe's {k} reads as nearly nothing before the fill: {v[:200]}")
    print(f"probe: a note, a held note, a turn written and read back ({', '.join(f'{k} {len(v)} bytes' for k, v in first.items())})", flush=True)
    half = ACTS // 2
    fill_to(side, half)
    n1, rss1 = table(side, f"{half} acts")
    fill_to(side, ACTS)
    n2, rss2 = table(side, f"{ACTS} acts")
    peak = side.peak()
    at_rest = rss2 / n2 / 1024
    growth = (rss2 - rss1) / max(1, n2 - n1) / 1024
    print(f"RSS an act at rest: {at_rest:.1f} KB ({mb(rss2)} over {n2} acts; the head {HEAD_RSS} KB; bound {BOUND} KB)", flush=True)
    print(f"growth an act from {n1} to {n2} acts: {growth:.1f} KB ({mb(rss1)} to {mb(rss2)}; bound {BOUND} KB)", flush=True)
    print(f"peak: {mb(peak)} ({peak / n2 / 1024:.1f} KB an act)", flush=True)
    again = probe_reads(side, before_turn, tag)
    differ = [k for k in first if first[k] != again[k]]
    if differ:
        for k in differ:
            print(f"DIFFERS: {k}: before the fill {first[k][:240]} ; at rest {again[k][:240]}")
    else:
        print(f"reads: a note, a held note by its holder, a turn and a room page read the same at rest at {n2} acts as before the fill", flush=True)
    large = []
    if at_rest > BOUND:
        large.append(f"LARGE: RSS at rest: {at_rest:.1f} KB an act (bound {BOUND} KB; the head's {HEAD_RSS} KB)")
    if growth > BOUND:
        large.append(f"LARGE: growth from {n1} to {n2}: {growth:.1f} KB an act (bound {BOUND} KB; the head's {HEAD_RSS} KB)")
    for l in large:
        print(l)
    if large or differ:
        why = [f"{len(large)} of 2 sizes over their bound (RSS {at_rest:.1f} KB an act at rest, growth {growth:.1f} KB an act)"] if large else []
        why += [f"{len(differ)} reads differ at rest ({', '.join(differ)})"] if differ else []
        print(f"act memory at rest: red, {'; '.join(why)}")
        return 1
    print(f"act memory at rest: green: an act is small in memory ({n2} acts: RSS {at_rest:.1f} KB an act at rest beside the head's "
          f"{HEAD_RSS}, growth {growth:.1f} KB an act from {n1}, peak {mb(peak)}; bound {BOUND} KB)")
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Red as e:
        print(f"act memory at rest: red, {e}")
        sys.exit(1)
