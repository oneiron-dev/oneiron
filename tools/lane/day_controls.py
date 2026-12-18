"""Route a filing using its provenance and control result."""


def next_step(source, carries, moved, stack_diff, files_hit, result) -> str:
    """Decide the next step without running a control or changing the filing."""
    if source is None:
        return "tester"
    if not isinstance(source, str) or source not in ("designer", "tester", "reproved"):
        return "hold"

    if result is None:
        if source == "designer" or not carries or moved or stack_diff:
            return "reprove"
        return "review"

    if not isinstance(result, str):
        return "hold"
    if result == "pass":
        return "review"
    if result == "fail":
        # A failure on a parent changed only outside FILES needs a recut.
        return "hold" if stack_diff and not files_hit else "tester"
    return "hold"
