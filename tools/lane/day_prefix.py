"""Find the publishable prefix of an authenticated first-parent train."""


def _review(decision, seen, holds, cleared):
    hold = decision["hold"]
    if hold not in holds or not decision["valid"]:
        return
    if decision["status"] == "stands":
        cleared.pop(hold, None)
        return
    if decision["status"] != "cleared" or not decision["fixes"]:
        return

    # Build a replacement separately: a bad fix must leave any clearance intact.
    held_at, held_paths = seen[hold]
    protected = held_paths.copy()
    for fix in decision["fixes"]:
        if fix not in seen or fix in holds:
            return
        fixed_at, fix_paths = seen[fix]
        if fixed_at <= held_at:
            return
        protected.update(fix_paths)
    protected.update(decision["paths"])
    cleared[hold] = protected


def prefix(train) -> str | None:
    """Return the newest tip reached with every hold cleared, or None."""
    seen = {}  # Commit id -> (position, paths), including the current tip.
    holds = set()  # A held commit never qualifies as a clean fix, even once cleared.
    cleared = {}  # Currently cleared hold -> protected paths.
    best = None

    for position, entry in enumerate(train):
        tip = entry["id"]
        hand = entry.get("hand")
        if hand not in ("clean", "hold") or tip in seen:
            break

        paths = set(entry["paths"])
        seen[tip] = (position, paths)
        for hold in list(cleared):
            if not cleared[hold].isdisjoint(paths):
                del cleared[hold]
        if hand == "hold":
            holds.add(tip)
        for decision in entry["at"]:
            _review(decision, seen, holds, cleared)

        if len(cleared) == len(holds):
            best = tip
    return best
