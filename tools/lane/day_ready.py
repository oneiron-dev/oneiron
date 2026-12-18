"""Select ready requests for one queue without reserving slots."""

from itertools import groupby


def _first_fits(copies, free):
    for item in copies:
        for slot in item["places"]:
            if slot in free:
                yield slot
                break


def ready(rows, slots, gates, front) -> list[tuple]:
    """Return (request, slot) decisions in front, gate, then ordinary order."""
    free = set(slots)
    priority = {}
    for index, row in enumerate(front):
        priority.setdefault(row, index)
    gate_rank = len(front)
    for row in gates:
        priority.setdefault(row, gate_rank)
    ordinary = gate_rank + 1

    def rank(item):
        return priority.get(item["row"], ordinary), item["since"], item["request"]

    eligible = (item for item in rows if item["eligible"])
    assigned = {}
    for (_, _, request), copies in groupby(sorted(eligible, key=rank), key=rank):
        if not free:
            break
        if request in assigned:
            continue
        choices = list(_first_fits(copies, free))
        if choices:
            # Equally ranked copies may disagree. Pick among their first fits
            # independently of arrival order, even for mixed slot ID types.
            slot = min(choices, key=repr)
            assigned[request] = slot
            free.remove(slot)
    return list(assigned.items())
