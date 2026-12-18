"""Route a row's proof using evidence already checked by the caller."""


def next_step(source, carries, moved, stack_diff, files_hit, result) -> str:
    """Choose the next step without issuing a proof or running a control."""
    if source in (None, "none", ""):
        return "tester"
    if source not in ("designer", "tester", "reproved"):
        return "hold"

    if result == "pass":
        return "review"
    if result == "fail":
        # A changed parent outside FILES needs a recut, not a rerun.
        return "hold" if stack_diff and not files_hit else "tester"
    if result not in (None, "absent"):
        return "hold"

    if source == "designer" or not carries or moved or stack_diff:
        return "reprove"
    return "review"
