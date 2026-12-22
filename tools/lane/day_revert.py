"""Prepare a mechanical inverse for the ordinary hand-in queue (python3 -I -B)."""

from difflib import SequenceMatcher
from functools import cache
import importlib.util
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


def _edits(source, target):
    matcher = SequenceMatcher(None, source, target, autojunk=False)
    return [(i, j, target[a:b]) for op, i, j, a, b in matcher.get_opcodes() if op != "equal"]


def _stripped(lines):
    return [line.rstrip("\r\n") for line in lines]


def _touching_conflict(prev, curr):
    if prev[0] == prev[1] or curr[0] == curr[1]:
        return True
    left, right = _stripped(prev[2]), _stripped(curr[2])
    return bool(left and right and not set(left).isdisjoint(right))


def _seam_conflict(source, cursor, prev, curr):
    if prev is None or prev[3] == curr[3]:
        return False
    if curr[0] == cursor:
        return _touching_conflict(prev, curr)
    left, right = _stripped(prev[2]), _stripped(curr[2])
    mid = _stripped(source[cursor:curr[0]])
    if prev[0] == prev[1] and left + mid == mid + left:
        return True
    if curr[0] == curr[1] and right + mid == mid + right:
        return True
    if not left or not right:
        return False
    return any(
        left[-k:] == right[:k] and left[-k:] + mid == mid + left[-k:]
        for k in range(1, min(len(left), len(right)) + 1)
    )


def _combine(path, source, target, current, *, undo):
    # Both sets of edits are in source coordinates. Adjacent lines can
    # change independently; overlapping ranges or two insertions at the
    # same gap have no unique resolution. Never search for a nearby match.
    edits = [(*e, True) for e in _edits(source, target)]
    edits += [(*e, False) for e in _edits(source, current)]
    result = []
    cursor = 0
    previous = None
    for edit in sorted(edits):
        start, end, lines, _ = edit
        if start < cursor or (previous is not None and previous[:2] == (start, end)):
            raise ValueError(f"overlapping edits: {path}")
        # On undo, reject zero-width insertions touching an adjacent edit and
        # adjacent replacements whose restored lines already appear at the seam.
        if undo and _seam_conflict(source, cursor, previous, edit):
            raise ValueError(f"already restored lines: {path}")
        result.extend(source[cursor:start])
        result.extend(lines)
        cursor = end
        previous = edit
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
