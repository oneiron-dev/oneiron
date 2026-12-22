"""Prepare a mechanical inverse for the ordinary hand-in queue (python3 -I -B)."""

from bisect import bisect_left
from collections import Counter, namedtuple
from functools import cache
import importlib.util
from itertools import takewhile
from pathlib import Path
import re
import subprocess
import tempfile


# The hand-in must not supply the policy, including during intent discovery.
_spec = importlib.util.spec_from_file_location("day_stamp", Path(__file__).with_name("day_stamp.py"))
day_stamp = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(day_stamp)


def _parent(scratch, base, landed):
    for oid in (base, landed):
        if not isinstance(oid, str) or not re.fullmatch("[0-9a-f]{40}", oid):
            raise ValueError("expected a full commit id")
        if scratch.git("cat-file", "-t", oid).strip() != "commit":
            raise ValueError("not a commit")
    if landed not in scratch.git("rev-list", "--first-parent", base).splitlines():
        raise ValueError("not on the first-parent landing line")
    family = scratch.git("rev-list", "--parents", "-1", landed).split()
    if len(family) != 2:
        raise ValueError("landing must have one parent")
    return family[1]


def _inventory(scratch, revision):
    files = {}
    for entry in scratch.git("ls-tree", "-r", "-z", revision).split("\0")[:-1]:
        meta, path = entry.split("\t", 1)
        mode, _, oid = meta.split()
        files[path] = mode, oid
    return files


def _pins(files, blob):
    # Identify copies by the *own* pin they checked at this revision, not by
    # the caller's directory or by a string that happens to look like a pin.
    pins = {}
    for path, (_, oid) in files.items():
        match = re.fullmatch(r"packs/(pack-[a-z0-9-]+)/src/tests\.rs", path)
        if match:
            for _, pin in day_stamp._HOLDS.findall(blob(oid)):
                pins[pin] = match[1]
    return pins


def _slots(path, text, pins):
    source = re.fullmatch(r"packs/(pack-[a-z0-9-]+)/src/(.+)", path)
    if source:
        name = source[1]
        for version in day_stamp._VERSION.finditer(text):
            if any(pack == name and line.split()[0] == ".".join(version.groups())
                   for line, pack in pins.items()):
                yield (name, "version"), version.span()
        if source[2] == "tests.rs":
            for own in day_stamp._HOLDS.finditer(text):
                yield (name, "own"), own.span(2)
    if "/tests/" in path:
        for pin, span in day_stamp._active_copies(text):
            if pin in pins:
                yield (pins[pin], "copy"), span


def _normalize(scratch, files, paths, blob):
    pins = [_pins(f, blob) for f in files]
    for path in paths:
        texts = [blob(f[path][1]) if path in f else "" for f in files]
        slots = [dict(_slots(path, text, lines)) for text, lines in zip(texts, pins)]
        before, after, today = slots
        common = after.keys() & today.keys()
        if path in files[0]:
            common &= before.keys()
            sides = (0, 1)
        else:
            # Undoing an added caller still removes the whole file. Match
            # only its repinned copies so the stamp judges that removal.
            common = {key for key in common if key[1] == "copy"}
            sides = (1,)
        for i in sides:
            text = texts[i]
            for key in sorted(common, key=slots[i].get, reverse=True):
                current = texts[2][slice(*today[key])]
                text = day_stamp._replace(text, slots[i][key], current)
            if text != texts[i]:
                files[i][path] = files[i][path][0], _store(scratch, text)


def _store(scratch, text):
    return scratch.git("hash-object", "-w", "--stdin", data=text.encode()).strip()


# One side's change between two anchors, in source lines. A hunk whose edge
# lines repeat can slide: start:end is the lowest place for it, as in Git, and
# an edit above has to end by top. reach goes out to lines that occur once.
_Edit = namedtuple("_Edit", "start end lines top reach")


def _table(source, other):
    # The longest common subsequence, bit-parallel: a row for every prefix of
    # source, with a clear bit at each line of other that lengthens the match.
    columns = {}
    for column, line in enumerate(other):
        columns[line] = columns.get(line, 0) | 1 << column
    rows = [(1 << len(other)) - 1]
    for line in source:
        row = rows[-1]
        found = row & columns.get(line, 0)
        rows.append((row + found | row - found) & rows[0])
    return rows


def _distance(left, right):
    matched = len(right) - _table(left, right)[-1].bit_count()
    return len(left) + len(right) - 2 * matched


def _alignment(source, other):
    # One longest alignment as line pairs, and always the same extreme one:
    # walking back, it gives up a line of other before a line of source.
    rows = _table(source, other)
    pairs = set()
    column = len(other)
    for index in reversed(range(len(source))):
        while column and rows[index + 1] >> column - 1 & 1:
            column -= 1
        if column and source[index] == other[column - 1]:
            column -= 1
            pairs.add((index, column))
    return pairs


def _anchors(source, other):
    # Reversing both sides gives the opposite extreme. Every longest alignment
    # lies between the two, so a pair in both is a pair in all of them.
    ends = len(source) - 1, len(other) - 1
    reverse = _alignment(source[::-1], other[::-1])
    return sorted(_alignment(source, other) & {(ends[0] - i, ends[1] - j) for i, j in reverse})


def _trim(old, new):
    # The lines both begin with, then the lines the rest of both end with.
    def common(left, right):
        return sum(1 for _ in takewhile(lambda pair: pair[0] == pair[1], zip(left, right)))

    head = common(old, new)
    return head, common(old[head:][::-1], new[head:][::-1])


def _place(old, new):
    # How many lines one hunk leaves alone before and after it in its lowest
    # place, and before it in its highest.
    head, tail = _trim(old, new)
    _, top = _trim(old[::-1], new[::-1])
    if len(old) + len(new) - 2 * (head + tail) > _distance(old, new):
        return 0, 0, 0  # It takes several hunks, with no one way to place them.
    lines, over = new[head:len(new) - tail], old[top:head]
    if over and head + tail == len(old) and lines + over == over + lines:
        top -= 1  # The insertion repeats what it slides over: nothing holds it.
    return head, tail, top


def _edits(source, target):
    anchors = _anchors(source, target)
    count = Counter(source) + Counter(target)
    marks = [-1, *(i for i, _ in anchors if count[source[i]] == 2), len(source)]
    edits = []
    i = j = 0
    for stop, to in [*anchors, (len(source), len(target))]:
        old, new = source[i:stop], target[j:to]
        if old != new:
            head, tail, top = _place(old, new)
            lines = new[head:len(new) - tail]
            mark = bisect_left(marks, stop)
            reach = marks[mark - 1] + 1, marks[mark]
            edits.append(_Edit(i + head, stop - tail, lines, i + top, reach))
        i, j = stop + 1, to + 1
    return edits


def _stripped(lines):
    return {line.rstrip("\r\n") for line in lines}


def _restored(edit, later):
    # Both bring in a line, and no line that occurs once stands between them: a
    # repeated one cannot tell on which side of it the restored text belongs.
    near = edit.reach[0] <= later.reach[1] and later.reach[0] <= edit.reach[1]
    return near and not _stripped(edit.lines).isdisjoint(_stripped(later.lines))


def _entangled(edit, later):
    # Either may lie within the other, or an insertion lost a line that held it.
    if edit.end > later.top and later.end > edit.top:
        return True
    beside = edit.end == later.start or later.end == edit.start
    return beside and (edit.start == edit.end or later.start == later.end)


def _refuse_ambiguous(path, source, current, ours, theirs):
    for edit in ours:
        if any(_restored(edit, later) for later in theirs):
            raise ValueError(f"already restored lines: {path}")
        if any(_entangled(edit, later) for later in theirs):
            raise ValueError(f"overlapping edits: {path}")
    # The round trip passes on a duplicate, so ask once more without alignments:
    # an edit that does not lead away from today's text is in it already.
    away = _distance(source, current)
    for edit in ours:
        undone = source[:edit.start] + edit.lines + source[edit.end:]
        if _distance(undone, current) <= away:
            raise ValueError(f"already restored lines: {path}")


def _combine(path, source, target, current, *, undo):
    # Both sets of edits are in source coordinates. Adjacent lines can
    # change independently; overlapping ranges or two insertions at the
    # same gap have no unique resolution. Never search for a nearby match.
    ours, theirs = _edits(source, target), _edits(source, current)
    if undo:
        _refuse_ambiguous(path, source, current, ours, theirs)
    result = []
    cursor = 0
    previous = None
    for start, end, lines, *_ in sorted(ours + theirs):
        if start < cursor or previous == (start, end):
            raise ValueError(f"overlapping edits: {path}")
        result.extend(source[cursor:start])
        result.extend(lines)
        cursor = end
        previous = start, end
    result.extend(source[cursor:])
    return result


def _apply(scratch, blob, path, source, target, current, *, undo):
    if current == source:
        return target
    if not (source and target and current):
        raise ValueError(f"file changed or already undone: {path}")
    mode = target[0]
    if source[0] != current[0]:
        if mode != source[0] or {source[0], current[0]} != {"100644", "100755"}:
            raise ValueError(f"mode conflict: {path}")
        mode = current[0]
        if source[1] == current[1]:
            return mode, target[1]
    texts = [blob(entry[1]) for entry in (source, target, current)]
    if any("\0" in text for text in texts):
        raise ValueError(f"overlapping binary edit: {path}")
    merged = _combine(path, *(text.splitlines(keepends=True) for text in texts), undo=undo)
    return mode, _store(scratch, "".join(merged))


def _tree(scratch, start, end, onto, blob, *, undo):
    updates = []
    for path in sorted(start.keys() | end.keys()):
        if start.get(path) == end.get(path):
            continue
        entry = _apply(scratch, blob, path, start.get(path), end.get(path), onto.get(path),
                       undo=undo)
        if entry == onto.get(path):
            raise ValueError(f"empty inverse: {path}")
        mode, oid = entry or ("0", "0" * 40)
        updates.append(f"{mode} {oid}\t{path}\0")
    scratch.git("update-index", "-z", "--index-info", data="".join(updates).encode())
    return scratch.git("write-tree").strip()


def _inverse(scratch, base, landed):
    parent = _parent(scratch, base, landed)
    before, after, head = [_inventory(scratch, rev) for rev in (parent, landed, base)]
    blob = cache(scratch.blob)
    paths = [p for p in after.keys() & head.keys()
             if before.get(p) != after[p] and p.endswith(".rs")]
    if paths:
        _normalize(scratch, (before, after, head), paths, blob)
    # Apply the normalized X -> P to the head, then independently apply
    # P -> X to that result. Compare the complete tree, including modes.
    scratch.git("read-tree", base)
    tree = _tree(scratch, after, before, head, blob, undo=True)
    original = scratch.git("rev-parse", base + "^{tree}").strip()
    if tree == original:
        raise ValueError("empty inverse")
    if _tree(scratch, before, after, _inventory(scratch, tree), blob, undo=False) != original:
        raise ValueError("inverse does not round trip to the current tree")

    return _commit(scratch, tree, base, landed)


def _commit(scratch, tree, base, landed):
    date = "@" + scratch.git("show", "-s", "--format=%ct", base).strip() + " +0000"
    for role in ("AUTHOR", "COMMITTER"):
        scratch.env.update({f"GIT_{role}_NAME": "Mechanical revert",
                            f"GIT_{role}_EMAIL": "revert@example.invalid",
                            f"GIT_{role}_DATE": date})
    message = f"Reverse landing {landed}\n\nThis reverts commit {landed}.\n"
    return scratch.git("commit-tree", tree, "-p", base, data=message.encode()).strip()


def _kinds(scratch, base, hand, paths):
    scratch.checkout(base)
    names = day_stamp._affected(scratch.root, set(paths))
    packs = {name: day_stamp._Pack(scratch, name) for name in names}
    if not packs:
        return {}
    day_stamp._install_probe(scratch.root, packs)
    before = day_stamp._measure(scratch.root, packs, "base")
    scratch.checkout(hand)
    after = day_stamp._measure(scratch.root, packs, "merge")
    kinds = {name: day_stamp._delta(before[name], after[name]) for name in names}
    return {name: kind for name, kind in kinds.items() if kind != "none"}


def revert(base, landed, submit):
    """The queue supplies the shared head and scoped landing. A changed
    head needs a fresh call; an unknown submit outcome is never retried.
    """
    try:
        with tempfile.TemporaryDirectory() as folder:
            scratch = day_stamp._Scratch(Path(folder))
            hand = _inverse(scratch, base, landed)
            # Do not try to build a probe against a removed pack. The
            # policy checks protected edits before judging any intents.
            try:
                _, paths, *_ = scratch.contribution(hand)
            except ValueError:
                refusal = day_stamp.prepare(base, [hand], [{}])
                if refusal.get("conflict"):
                    return refusal
                raise
            with day_stamp._one_at_a_time():
                kinds = _kinds(scratch, base, hand, paths)
        stamp = day_stamp.prepare(base, [hand], [kinds])
    except (ValueError, TypeError, OSError, subprocess.CalledProcessError) as error:
        return {"conflict": True, "reason": str(error) or "cannot prepare inverse"}
    if stamp.get("conflict"):
        return stamp
    return submit(base, hand, kinds, stamp)
