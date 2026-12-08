#!/usr/bin/env python3
"""act_is_small.py: the fill, the journal bytes by kind and the size an act of tools/m3/act_is_small.sh (row
m3-an-act-is-small-in-the-vault). Run by that script alone, with M3_ONE (the standing vault's folder, as the write-flat
check's --stand leaves it: company.json, the door, the data folder and the vault's process), M3_M2 (tools/m2), M3_HERE
(tools/m3) and M3_ACTS. The fill is the write-flat check's own (tools/m3/write_flat_in_old_vault.py), imported."""
import os, sys

ONE = os.environ["M3_ONE"]
os.environ.setdefault("M3_OLD", ONE)
os.environ.setdefault("M3_NEW", ONE)
ACTS = int(os.environ.get("M3_ACTS", "4000"))
sys.path.insert(0, os.environ["M3_HERE"])
import write_flat_in_old_vault as wf  # noqa: E402
from write_flat_in_old_vault import Red, Side, acts, fill, note, settled, words, mb  # noqa: E402

DATA_BOUND, RSS_BOUND = 20, 70  # KB an act, set before the mend
HEAD_DATA, HEAD_RSS = 77, 277  # KB an act at the head eff6739ec (q165, q168)


def by_kind(side):
    got = (side.ask("status", {}).get("result") or {}).get("journal_by_kind")
    if not isinstance(got, list):
        raise Red("the door's status names no journal_by_kind: this program counts no journal bytes by kind")
    return {k: (n, b) for k, n, b in got}


def one_act(side, what, act):
    """One act alone at rest: what the journal took for it, by kind."""
    settled(side)
    before = by_kind(side)
    act()
    settled(side)
    after = by_kind(side)
    rows = []
    for k, (n, b) in after.items():
        n0, b0 = before.get(k, (0, 0))
        if b - b0 or n - n0:
            rows.append((b - b0, n - n0, k))
    rows.sort(reverse=True)
    total = sum(r[0] for r in rows)
    print(f"{what}: {total} bytes of journal in {sum(r[1] for r in rows)} steps: " +
          ", ".join(f"{k} {b} ({n})" for b, n, k in rows), flush=True)
    return total, rows


def files(data):
    image = journal = other = 0
    for root, _, fs in os.walk(data):
        for f in fs:
            try:
                n = os.lstat(os.path.join(root, f)).st_size
            except OSError:
                continue
            if f.startswith("oneiron.image."):
                image += n
            elif f.startswith("oneiron.journal"):
                journal += n
            else:
                other += n
    return image, journal, other


def main():
    side = Side("vault", ONE)
    side.s = side.session()
    side.head = side.room_head()
    first = None
    while acts(side) < ACTS:
        n = min(wf.SLICE, ACTS - acts(side))
        room = n * 8 // 20
        posts = room // 8
        notes = n - room
        held = notes // 3
        side.longest = (0.0, "none")
        fill(side, room - posts, posts, notes - held, held, acts(side))
        db, rss = side.data_bytes(), side.rss()
        first = first or 1
        print(f"fill to {acts(side)} acts ({side.done['turns']} turns, {side.done['posts']} posts, {side.done['notes']} notes, {side.done['held']} held notes): "
              f"data {mb(db)} ({db / acts(side) / 1024:.1f} KB an act), RSS {mb(rss)} ({rss / acts(side) / 1024:.1f} KB an act, peak {mb(side.peak())})", flush=True)
    filled = acts(side)
    waited, seq = settled(side)
    print(f"at rest after {waited:.1f} s (commit {seq} held still 5 s)", flush=True)
    # The journal bytes by kind of one act of each kind, alone and at rest.
    tag = filled + 100
    one_act(side, "one note", lambda: side.call("notes.create", note("observation", f"size note {tag}: {words(tag, 3)}", f"wrote: {words(tag, 17)}")))
    one_act(side, "one held note", lambda: side.call("notes.create", note("decision", f"size held note {tag}: {words(tag + 1, 3)}", f"wrote: {words(tag + 1, 17)}", held=True)))
    one_act(side, "one turn", lambda: wf.turn(side, f"size turn {tag}: the ledger page {tag}: {words(tag + 2, 12)}"))
    one_act(side, "one post", lambda: wf.post(side, f"size ask {tag}: may the ledger page {tag} be published, {words(tag + 3, 5)}"))
    # The size an act, at rest.
    n = acts(side)
    settled(side)
    db, rss = side.data_bytes(), side.rss()
    image, journal, other = files(side.data)
    data_kb, rss_kb = db / n / 1024, rss / n / 1024
    print(f"data an act: {data_kb:.1f} KB ({mb(db)} over {n} acts: image {mb(image)}, journal {mb(journal)}, other files {mb(other)}; "
          f"the head {HEAD_DATA} KB; bound {DATA_BOUND} KB)", flush=True)
    print(f"RSS an act at rest: {rss_kb:.1f} KB ({mb(rss)} over {n} acts, peak {mb(side.peak())}; the head {HEAD_RSS} KB; bound {RSS_BOUND} KB)", flush=True)
    large = []
    if data_kb > DATA_BOUND:
        large.append(f"LARGE: data: {data_kb:.1f} KB an act (bound {DATA_BOUND} KB; the head's {HEAD_DATA} KB)")
    if rss_kb > RSS_BOUND:
        large.append(f"LARGE: RSS: {rss_kb:.1f} KB an act (bound {RSS_BOUND} KB; the head's {HEAD_RSS} KB)")
    for l in large:
        print(l)
    if large:
        print(f"act is small: red, {len(large)} of 2 sizes over their bound at {n} acts (data {data_kb:.1f} KB, RSS {rss_kb:.1f} KB an act)")
        return 1
    print(f"act is small: green: an act is small in the vault ({n} acts: data {data_kb:.1f} KB an act beside the head's {HEAD_DATA}, "
          f"RSS {rss_kb:.1f} KB an act beside the head's {HEAD_RSS}; bounds {DATA_BOUND} and {RSS_BOUND} KB)")
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Red as e:
        print(f"act is small: red, {e}")
        sys.exit(1)
