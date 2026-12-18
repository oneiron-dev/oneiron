"""One place's lane flow as it stood at one cut: a time-consistent read projection, never a table of its own.

`snapshot` joins the place's task pages and try times with its hand-ins, receipts and versioned stage, machine and
plan observations, each taken as it stood at the cut. Every time and age is in seconds; every id is a string.
"""

import json

STAGES = ("design", "dependency", "tester", "reprove", "review", "build", "landing", "hand_check", "publish")
CURRENT = ("waiting", "running", "refused", "unknown")  # a subject in one of these stands in its stage; "done" left it
HOUR = 3600
READS = 8  # a reader whose fence still moves after this many reads does not settle
MEASURES = ("memory", "disk", "jobs", "compilers", "lease", "credit")


def snapshot(place, cut, observations):
    """Return the flow of exactly `place` at `cut`, from one fetched dict or a zero-argument reader of one.

    When the task walk is incomplete (a page missing, unreadable, of another version or off the cursor chain, or a
    fence that does not settle) `coverage["tasks"]` is False and `stages` and `gate` are empty dicts: no stage, no
    count and no completion comes from part of a walk.
    """
    seen, settled = _read(place, observations)
    tasks = _walk(_entries(seen, "pages", place), place) if settled else None
    max_age = _number(seen.get("max_age"))
    flow = {
        "coverage": {"tasks": tasks is not None},
        "stages": {},
        "gate": {},
        "machines": _machines(_entries(seen, "machines", place), cut, max_age),
        "usage": _usage(_entries(seen, "plans", place), cut, max_age),
        "unpublished": _unpublished(seen, place),
    }
    if tasks is not None:
        flow["stages"], flow["gate"] = _lanes(seen, place, cut, tasks)
    return flow


def _read(place, observations):
    """(the observation, whether its fence held). A reader is asked again while its fence moves; a fetched dict is
    taken as it is."""
    for _ in range(READS if callable(observations) else 1):
        seen = observations() if callable(observations) else observations
        seen = seen if isinstance(seen, dict) else {}
        if _settled(seen, place):
            return seen, True
    return seen, False


def _settled(seen, place):
    """The read began and ended at one version, and it is of exactly `place`."""
    version = seen.get("version")
    return seen.get("place") == place and version is not None and version == seen.get("end_version")


def _entries(seen, name, place):
    """The entries of `seen[name]` at exactly `place`: a tagged entry must name it, an untagged one inherits the
    observation's own place."""
    entries = seen.get(name)
    if not isinstance(entries, (list, tuple)):
        return []
    return [entry for entry in entries if isinstance(entry, dict) and _ours(entry, place, seen.get("place"))]


def _ours(entry, place, enclosing):
    tag = entry.get("place")
    return (enclosing if tag is None else tag) == place


# ---------------------------------------------------------------------------------------------------------------
# The task walk
# ---------------------------------------------------------------------------------------------------------------


def _walk(pages, place):
    """{task: (current attempt or None, gate)} of one complete walk, or None when the walk is incomplete."""
    chain = _chain(pages)
    return None if chain is None else _tasks(chain, place)


def _chain(pages):
    """The pages in cursor order, from the first (`after` None) to the last (`more` False), each once.

    None when there is no page, a page does not read, the pages are of different versions, two different pages
    follow one cursor, a cursor leads to no page or back to an earlier one, or a page lies off the chain. A repeated
    page is the same page; the order the pages came in does not matter.
    """
    if not pages or any(page.get("version") != pages[0].get("version") for page in pages):
        return None
    following = {}
    for page in pages:
        if not _readable(page) or _content(following.setdefault(page.get("after"), page)) != _content(page):
            return None
    chain, cursor = [], None
    while cursor in following:
        page = following.pop(cursor)
        chain.append(page)
        if not page["more"]:
            return None if following else chain
        cursor = page["next"]
    return None


def _readable(page):
    """Every row of the page read, it lists its tasks, and `next` is given exactly when `more` is True."""
    more = page.get("more")
    return (
        not page.get("unreadable")
        and isinstance(page.get("tasks"), (list, tuple))
        and isinstance(more, bool)
        and (page.get("next") is not None) == more
    )


def _content(page):
    return page.get("next"), page.get("more"), page.get("tasks")


def _tasks(chain, place):
    """{task: (attempt, gate)} of the walk's rows at `place`; None when a row does not read or one task reads twice
    with different values."""
    tasks = {}
    for page in chain:
        for row in page["tasks"]:
            if not isinstance(row, dict) or row.get("task") is None:
                return None
            about = (row.get("attempt"), bool(row.get("gate")))
            if _ours(row, place, place) and tasks.setdefault(row["task"], about) != about:
                return None
    return tasks


# ---------------------------------------------------------------------------------------------------------------
# Stages and gate
# ---------------------------------------------------------------------------------------------------------------


def _lanes(seen, place, cut, tasks):
    """(stages, gate): the nine stage entries over every task of the walk, and over its gate tasks alone."""
    starts = _starts(_entries(seen, "tries", place))
    stages = _entries(seen, "stages", place)
    standing = _standing(stages, starts, cut)
    ended = _completed(stages, starts, _entries(seen, "handins", place), _entries(seen, "receipts", place), cut)
    every = {task: attempt for task, (attempt, _) in tasks.items()}
    gates = {task: attempt for task, (attempt, gate) in tasks.items() if gate}
    return _tally(every, standing, ended, cut), _tally(gates, standing, ended, cut)


def _starts(tries):
    """(task, attempt) -> when that try began (the earliest record of it)."""
    starts = {}
    for one in tries:
        at, key = _number(one.get("at")), (one.get("task"), one.get("attempt"))
        if at is not None and key[1] is not None:
            starts[key] = min(at, starts.get(key, at))
    return starts


def _since(record, starts):
    """When a stage record took hold: its `since`, else the start of its attempt's try."""
    since = _number(record.get("since"))
    return starts.get((record.get("task"), record.get("attempt"))) if since is None else since


def _standing(stages, starts, cut):
    """(task, attempt) -> (since, record): for each attempt, never for each stage, its one record of the highest
    version that took hold at or before `cut`. An attempt that moved mid-read stands in one stage only."""
    best = {}
    for record in stages:
        since, version = _since(record, starts), _number(record.get("version"))
        if since is None or version is None or since > cut:
            continue
        key, rank = (record.get("task"), record.get("attempt")), (version, since, _text(record))
        if key not in best or rank > best[key][0]:
            best[key] = (rank, since, record)
    return {key: (since, record) for key, (_, since, record) in best.items()}


def _completed(stages, starts, handins, receipts, cut):
    """{(stage, task, attempt)} completed inside (cut - HOUR, cut], each once.

    A hand-in completes "build", a receipt its stage, a "done" stage record its stage at its `since`. A duplicate,
    a replay or a reload names the same completion, which counts at its first record.
    """
    marks = [("build", one, _number(one.get("at"))) for one in handins]
    marks += [(one.get("stage"), one, _number(one.get("at"))) for one in receipts]
    marks += [(one.get("stage"), one, _since(one, starts)) for one in stages if one.get("state") == "done"]
    first = {}
    for stage, one, at in marks:
        if stage in STAGES and at is not None and at <= cut:
            key = (stage, one.get("task"), one.get("attempt"))
            first[key] = min(at, first.get(key, at))
    return {key for key, at in first.items() if at > cut - HOUR}


def _tally(tasks, standing, ended, cut):
    """The nine stage entries over `tasks` ({task: current attempt or None}). A subject is the current attempt,
    else the task."""
    entries = {stage: _entry() for stage in STAGES}
    for task, attempt in tasks.items():
        if (task, attempt) in standing:
            since, record = standing[(task, attempt)]
            _stand(entries, task if attempt is None else attempt, since, record, cut)
    for stage, task, _ in ended:
        if task in tasks:
            entries[stage]["done"] += 1
    for entry in entries.values():
        entry["subjects"].sort(key=str)
    return entries


def _entry():
    return {"waiting": 0, "running": 0, "done": 0, "oldest": None, "subjects": [], "responsible": {}}


def _stand(entries, subject, since, record, cut):
    """Counts one subject in the stage its standing record names, when it stands there now."""
    stage, state = record.get("stage"), record.get("state")
    if stage not in STAGES or state not in CURRENT:
        return
    entry = entries[stage]
    entry["subjects"].append(subject)
    if state == "running":
        entry["running"] += 1
    elif state == "waiting":
        entry["waiting"] += 1
        entry["responsible"][subject] = record.get("who")
        entry["oldest"] = cut - since if entry["oldest"] is None else max(entry["oldest"], cut - since)


# ---------------------------------------------------------------------------------------------------------------
# Machines, plans and the first-parent chain
# ---------------------------------------------------------------------------------------------------------------


def _corrected(records, name, cut):
    """(id, at) -> the record that stands for that moment, at or before `cut`: at one moment the highest version
    corrects the earlier records."""
    kept = {}
    for record in records:
        at, version = _number(record.get("at")), _number(record.get("version"))
        if record.get(name) is None or at is None or version is None or at > cut:
            continue
        key, rank = (record.get(name), at), (version, _text(record))
        if key not in kept or rank > kept[key][0]:
            kept[key] = (rank, record)
    return {key: record for key, (_, record) in kept.items()}


def _fresh(at, cut, max_age):
    return max_age is None or cut - at <= max_age


def _machines(records, cut, max_age):
    """Each machine's newest sample at or before `cut`. A measure the sample lacks, or every measure of a sample
    older than `max_age`, is None: never a made-up 0."""
    newest = {}
    for (machine, at), record in _corrected(records, "machine", cut).items():
        if machine not in newest or at > newest[machine][0]:
            newest[machine] = (at, record)
    return {machine: _measures(record if _fresh(at, cut, max_age) else {}) for machine, (at, record) in newest.items()}


def _measures(sample):
    load, cores = _number(sample.get("load")), _number(sample.get("cores"))
    measures = {"load_per_core": load / cores if load is not None and cores is not None and cores > 0 else None}
    measures.update((name, sample.get(name)) for name in MEASURES)
    return measures


def _usage(records, cut, max_age):
    """Each plan's use at its newest sample at or before `cut`, with its slope in units per hour over the samples of
    that sample's period. A plan whose newest sample is older than `max_age` is left out."""
    samples = {}
    for (plan, at), record in sorted(_corrected(records, "plan", cut).items(), key=lambda item: item[0][1]):
        samples.setdefault(plan, []).append((at, record))
    return {
        plan: {"used": kept[-1][1].get("used"), "slope": _slope(_period(kept))}
        for plan, kept in samples.items()
        if _fresh(kept[-1][0], cut, max_age)
    }


def _period(kept):
    """(at, used) of the newest samples that share the newest one's period: a reset begins a new run."""
    period = kept[-1][1].get("period")
    run = []
    for at, record in reversed(kept):
        if record.get("period") != period:
            break
        run.append((at, _number(record.get("used"))))
    return run[::-1]


def _slope(run):
    """Units per hour from the first to the last sample of one period; None from a single point (never 0)."""
    if len(run) < 2 or run[0][1] is None or run[-1][1] is None:
        return None
    (first_at, first), (last_at, last) = run[0], run[-1]
    return (last - first) * HOUR / (last_at - first_at)


def _unpublished(seen, place):
    """How many first-parent commits the tip of `first_parent` is past `published`; None when either is missing,
    `published` is not on the chain, or the chain is another place's."""
    chain, published = seen.get("first_parent"), seen.get("published")
    if seen.get("place") != place or not isinstance(chain, (list, tuple)) or published is None:
        return None
    newest_first = list(reversed(chain))
    return newest_first.index(published) if published in newest_first else None


# ---------------------------------------------------------------------------------------------------------------
# Values
# ---------------------------------------------------------------------------------------------------------------


def _number(value):
    """A number as it is; None for anything else (a bool and a NaN are no measure)."""
    if isinstance(value, bool) or not isinstance(value, (int, float)) or value != value:
        return None
    return value


def _text(record):
    """The record's canonical text: it breaks a tie of equal versions the same way whatever order records came in."""
    return json.dumps(record, sort_keys=True, default=repr)
