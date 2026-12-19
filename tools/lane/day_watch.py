"""One watch rule's stored read, sampled for talk's watch (row lane-stored-read-makes-wake-due).

`refresh` reads the rule's typed saved read at the rule's exact target and hands each row the
rule's own reader read there to `talk.watch.sample`, as an attested, revisioned sample: the rule's
name and revision, the read's cut, the row's id as the subject, its count, and the version it was
read at. It makes nothing due itself and keeps no clock: talk checks every sample again (the
reader, the place, the note's live version, the cut) and decides in vault time whether the rule's
threshold has held long enough.
"""

READ = "notes.note.count"  # the one typed saved read a rule may name
TARGET = ("world", "facet", "project", "relationship", "room", "lead")
SAMPLE = "talk.watch.sample"


def refresh(rule, read, call):
    """Sample `rule`'s read once: the list of `call`'s answers, one a row sampled, in read order.

    `read(name, target)` gives the rows of the saved read `name` at `target`; `call(verb, args)`
    calls a verb as the rule's reader. A row of another target, of another reader, with no version
    or with a count that is no int (True is no count) is skipped: it is no sample of this rule.
    """
    if rule["read"] != READ:
        raise ValueError(f"a watch rule reads {READ}, not {rule['read']!r}")
    target = {k: rule[k] for k in TARGET}
    answers = []
    for row in read(rule["read"], target):
        if not _sampled(row, target, rule["reader"]):
            continue
        args = {
            "rule": rule["rule"],
            "revision": rule["revision"],
            "cut": row["cut"],
            "subject": row["id"],
            "values": {"count": row["count"]},
            "versions": [row["version"]],
        }
        answers.append(call(SAMPLE, args))
    return answers


def _sampled(row, target, reader):
    """Whether `row` is a sample of the rule: at its target, by its reader, versioned, counted."""
    return (
        isinstance(row, dict)
        and row.get("target") == target
        and row.get("reader") == reader
        and row.get("version") is not None
        and type(row.get("count")) is int
    )
