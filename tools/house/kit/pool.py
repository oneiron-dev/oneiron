"""Choose the next helper lane from one committed JST snapshot."""

import json
import sys


def ready_heads(lanes):
    for slug, lane in lanes.items():
        if lane["ready"] and lane["since"] is not None:
            yield slug, lane


def astra(lanes, slots, aging_s):
    # Slots the house does not name are no limit.
    if slots is not None and sum(lane["running"] for lane in lanes.values()) >= slots:
        return

    # Inactive lanes still contribute both their allowance and their starts.
    remaining = sum(
        lane["day"] - lane["starts"] for lane in lanes.values() if lane["day"] is not None
    )
    for slug, lane in ready_heads(lanes):
        starts = lane["starts"]
        over_day = lane["day"] is not None and starts >= lane["day"]
        if over_day and remaining <= 0:
            continue

        running, parallel = lane["running"], lane["parallel"]
        borrowed = over_day or running >= parallel
        since = lane["since"] if borrowed else lane["since"] - aging_s
        load = running / max(1, parallel)
        yield (since, load, starts), slug, borrowed


def fable(lanes):
    numbered = {slug: lane for slug, lane in lanes.items() if (lane["day"] or 0) > 0}
    if sum(lane["day"] - lane["used"] for lane in numbered.values()) <= 0:
        return

    for slug, lane in ready_heads(numbered):
        borrowed = lane["used"] >= lane["day"]
        yield (borrowed, lane["used"], lane["since"]), slug, borrowed


def choose(snapshot):
    lanes = snapshot["lanes"]
    if snapshot["kind"] == "astra":
        candidates = astra(lanes, snapshot["slots"], snapshot["aging_s"])
    else:
        candidates = fable(lanes)

    # Slug breaks ties in the pool's priority key.
    winner = min(candidates, default=None)
    if winner is None:
        return None
    _, slug, borrowed = winner
    return {"lane": slug, "borrowed": borrowed}


if __name__ == "__main__":
    print(json.dumps(choose(json.load(sys.stdin))))
