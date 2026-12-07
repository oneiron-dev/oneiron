# Verbatim rows_for_vault from the stage-1 producer at the read. For replay with a historical producer only.
def rows_for_vault(c):
    """The whole table as tools/m2/lane.sh rows prints it (its build and question rows in order), each with an ORDER that moves only
    for the rows that wait: the open, claimed and handed-in build rows are 1, 2, 3 ... in the table's order, every other row 255, so
    an import revises the priority of the rows that wait and never all of them when a row is put first."""
    cols = ("id", "kind", "state", "piece", "done", "expect", "steps", "depends_on", "claimed_by", "landed_commit", "question",
            "about", "default", "answer")
    rows = [dict(zip(cols, tuple(r))) for r in c.execute(
        "SELECT id, kind, state, piece, done_cmd, done_expect, steps, depends_on, claimed_by, landed_commit, question, about, "
        "default_meanwhile, answer FROM rows WHERE kind IN ('build', 'question') ORDER BY position")]
    ids, n = {r["id"] for r in rows}, 0
    for r in rows:
        r["waits_outside"] = [d for d in (r["depends_on"] or "").split(",") if d and d not in ids]
        if r["kind"] == "build" and r["state"] in ("open", "claimed", "handed-in"):
            n += 1
            r["order"] = min(n, 254)
        else:
            r["order"] = 255
    return rows
