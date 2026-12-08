#!/usr/bin/env python3
"""Checks for team4_day_eight_seats.sh (the eight-seat day with the table inside the vault).

The wants file is one line a row: <row id> TAB <seat> TAB <branch> TAB <head of its hand-in>.
It names the seat that must hold the row while it is handed in and the hand-in it must keep;
a landed row's branch is still the branch it landed from.

  export  <export dir> <expected.tsv> <wants.tsv> <landings done>
      every dated copy of the table has all nine rows; its landed rows are exactly the
      first n rows landed, with the commit, branch and attempt count the landing recorded;
      every row not yet landed reads handed_in under its expected seat, with its branch
      and its 40-hex head; the newest copy (table.json) holds the n landings made.
  compare <source table.json> <restored table.json> <bare remote> <wants.tsv>
      the restore keeps every meaningful projected field of every row: state, attempts,
      the seat (claimed_by, checked against the wants file), the hand-in (branch, head,
      repository) and the actual landed commit; every landed commit named is in main.
  tries  <tasks.tries answer> <first person> <second person> <next action> <newest commit>
      two tries: try 1 given back by the first person with its state's next action and newest
      commit; try 2 done by the second person. Signed ids and stamps are read, never compared
      to the copy (the projection promises their count, not their ids).
"""
import glob
import json
import os
import subprocess
import sys

FIELDS = ["kind", "state", "order", "piece", "steps", "done", "expect", "depends_on",
          "attempts", "claimed_by", "branch", "landed_commit", "repo", "head"]


def row_count():
    return int(os.environ.get("TEAM4_ROWS", "9"))


def load_json(path):
    with open(path) as f:
        doc = json.load(f)
    if isinstance(doc, dict) and "output" in doc:
        doc = doc["output"]
    return doc


def load_rows(path):
    doc = load_json(path)
    if not isinstance(doc, list):
        raise SystemExit("%s is not a rows list" % path)
    return doc


def wants_of(path):
    out = {}
    if not path:
        return out
    with open(path) as f:
        for line in f:
            if not line.strip():
                continue
            parts = line.rstrip("\n").split("\t")
            out[parts[0]] = {"seat": parts[1], "branch": parts[2], "head": parts[3] if len(parts) > 3 else "",
                             "attempts": int(parts[4]) if len(parts) > 4 and parts[4].isdigit() else None}
    return out


def rows_by_id(rows):
    return {r["id"]: r for r in rows}


def fail(message):
    print("VERIFY FAIL:", message)
    return 1


def export(dirname, expected_path, wants_path, done):
    expected = [line.rstrip("\n").split("\t") for line in open(expected_path) if line.strip()]
    order = [e[0] for e in expected]
    wants = {e[0]: e for e in expected}
    handins = wants_of(wants_path)
    files = sorted(glob.glob(os.path.join(dirname, "table-*.json")))
    fails = []
    if not files:
        return fail("export: no dated copy stands in %s" % dirname)
    if len(files) < done:
        fails.append("%d dated copies for %d landings" % (len(files), done))
    latest_path = os.path.join(dirname, "table.json")
    if not os.path.exists(latest_path):
        return fail("export: no table.json in %s" % dirname)
    want_rows = row_count()
    latest = rows_by_id(load_rows(latest_path))
    if len(latest) != want_rows:
        fails.append("table.json has %d rows, not %d" % (len(latest), want_rows))
    last_n = -1
    for f in files:
        name = os.path.basename(f)
        try:
            rows = load_rows(f)
        except SystemExit as e:
            fails.append("%s: %s" % (name, e))
            continue
        by = rows_by_id(rows)
        if len(rows) != want_rows or len(by) != want_rows:
            fails.append("%s: %d rows, %d ids, not %d" % (name, len(rows), len(by), want_rows))
            continue
        if set(by) != set(latest):
            fails.append("%s: row ids differ from table.json" % name)
            continue
        landed = [r["id"] for r in rows if r.get("state") == "landed"]
        n = len(landed)
        if n < last_n:
            fails.append("%s: %d landed after a copy with %d" % (name, n, last_n))
        last_n = max(last_n, n)
        if set(landed) != set(order[:n]):
            fails.append("%s: landed %s, not the first %d landed %s" % (name, sorted(landed), n, order[:n]))
        for rid in landed:
            r, want = by[rid], wants.get(rid)
            if want is None:
                fails.append("%s: %s reads landed but was not a landing of this day" % (name, rid))
                continue
            if r.get("landed_commit") != want[1]:
                fails.append("%s: %s commit %r, not %s" % (name, rid, r.get("landed_commit"), want[1]))
            if r.get("branch") != want[2]:
                fails.append("%s: %s branch %r, not %s" % (name, rid, r.get("branch"), want[2]))
            if r.get("attempts") != int(want[3]):
                fails.append("%s: %s attempts %r, not %s" % (name, rid, r.get("attempts"), want[3]))
            if r.get("claimed_by"):
                fails.append("%s: landed %s still names a seat %r" % (name, rid, r.get("claimed_by")))
        for rid, r in by.items():
            if rid in landed:
                continue
            want = handins.get(rid) or {}
            if r.get("state") != "handed_in":
                fails.append("%s: unlanded %s reads %r, not handed_in" % (name, rid, r.get("state")))
            if want.get("seat") and r.get("claimed_by") != want["seat"]:
                fails.append("%s: unlanded %s is held by %r, not its seat %s" % (name, rid, r.get("claimed_by"), want["seat"]))
            if not want.get("seat") and not r.get("claimed_by"):
                fails.append("%s: unlanded %s names no seat" % (name, rid))
            if want.get("branch") and r.get("branch") != want["branch"]:
                fails.append("%s: unlanded %s branch %r, not %s" % (name, rid, r.get("branch"), want["branch"]))
            if want.get("head") and r.get("head") != want["head"]:
                fails.append("%s: unlanded %s head %r, not its hand-in %s" % (name, rid, r.get("head"), want["head"]))
            if not r.get("branch") or not r.get("head"):
                fails.append("%s: unlanded %s keeps no branch/head of its hand-in" % (name, rid))
            if len(str(r.get("head") or "")) != 40:
                fails.append("%s: unlanded %s head %r is not a commit" % (name, rid, r.get("head")))
            if want.get("attempts") is not None and r.get("attempts") != want["attempts"]:
                fails.append("%s: unlanded %s attempts %r, not the table's %s" % (name, rid, r.get("attempts"), want["attempts"]))
    latest_landed = [rid for rid, r in latest.items() if r.get("state") == "landed"]
    if last_n != done:
        fails.append("the newest copy has %d landed, not the %d landings made" % (last_n, done))
    if set(latest_landed) != set(order[:done]):
        fails.append("table.json landed %s, not the first %d" % (sorted(latest_landed), done))
    if fails:
        for f in fails:
            print("EXPORT FAIL:", f)
        return 1
    print("export after landing %d: %d dated copies, each %d rows; newest landed %d with the expected commit/branch/attempts; %d handed_in under its own seat with its branch and head"
          % (done, len(files), want_rows, len(latest_landed), want_rows - len(latest_landed)))
    return 0


def compare(src, dst, remote, wants_path):
    a = rows_by_id(load_rows(src))
    b = rows_by_id(load_rows(dst))
    handins = wants_of(wants_path)
    fails = []
    if set(a) != set(b) or len(a) != row_count():
        fails.append("row ids differ or are not %d: source %s restored %s" % (row_count(), sorted(a), sorted(b)))
    for rid in sorted(set(a) & set(b)):
        for field in FIELDS:
            x, y = a[rid].get(field), b[rid].get(field)
            if x != y:
                fails.append("%s.%s: source %r, restored %r" % (rid, field, x, y))
        want = handins.get(rid) or {}
        if want.get("seat") and a[rid].get("state") == "handed_in" and a[rid].get("claimed_by") != want["seat"]:
            fails.append("%s: source seat %r, not %s" % (rid, a[rid].get("claimed_by"), want["seat"]))
        if want.get("seat") and b[rid].get("state") == "handed_in" and b[rid].get("claimed_by") != want["seat"]:
            fails.append("%s: restored seat %r, not %s" % (rid, b[rid].get("claimed_by"), want["seat"]))
        if want.get("head") and a[rid].get("state") == "handed_in" and a[rid].get("head") != want["head"]:
            fails.append("%s: source head %r, not its hand-in %s" % (rid, a[rid].get("head"), want["head"]))
        if want.get("head") and b[rid].get("state") == "handed_in" and b[rid].get("head") != want["head"]:
            fails.append("%s: restored head %r, not its hand-in head %s" % (rid, b[rid].get("head"), want["head"]))
        if want.get("attempts") is not None:
            for side, rows in (("source", a), ("restored", b)):
                if rows[rid].get("state") == "handed_in" and rows[rid].get("attempts") != want["attempts"]:
                    fails.append("%s: %s attempts %r, not the table's %s" % (rid, side, rows[rid].get("attempts"), want["attempts"]))
        if a[rid].get("state") == "landed":
            commit = a[rid].get("landed_commit") or ""
            if not commit:
                fails.append("%s: a landed row names no commit" % rid)
            else:
                z = subprocess.run(["/usr/bin/git", "--git-dir", remote, "merge-base", "--is-ancestor", commit, "main"],
                                   capture_output=True, text=True)
                if z.returncode != 0:
                    fails.append("%s: commit %s is not in the remote's main" % (rid, commit))
    if fails:
        for f in fails:
            print("RESTORE FAIL:", f)
        return 1
    landed = sum(1 for r in a.values() if r.get("state") == "landed")
    print("restore compare: %d rows, every meaningful field equal (state, attempts, seat/claimed_by, hand-in branch+head+repo, landed commit); %d landed commits all in the remote's main" % (row_count(), landed))
    return 0


def left_state(path, first, second, next_line, commit):
    doc = load_json(path)
    tries = doc.get("tries") if isinstance(doc, dict) else None
    if tries is None:
        return fail("tries: no tries in %s" % path)
    fails = []
    if len(tries) != 2:
        fails.append("%d tries, not 2" % len(tries))
    else:
        one, two = tries
        if one.get("by") != first:
            fails.append("try 1 by %r, not the first seat %s" % (one.get("by"), first))
        if (one.get("ended") or {}).get("how") != "GivenBack":
            fails.append("try 1 ends %r, not GivenBack" % ((one.get("ended") or {}).get("how"),))
        text = (one.get("ended") or {}).get("text") or ""
        if next_line not in text:
            fails.append("try 1's state does not carry the next action %r" % next_line)
        if commit not in text:
            fails.append("try 1's state does not carry the newest commit %s" % commit)
        if two.get("by") != second:
            fails.append("try 2 by %r, not the second seat %s" % (two.get("by"), second))
        if (two.get("ended") or {}).get("how") != "Done":
            fails.append("try 2 ends %r, not Done" % ((two.get("ended") or {}).get("how"),))
    if fails:
        for f in fails:
            print("TRIES FAIL:", f)
        return 1
    print("tries: 2 tries, the first ended GivenBack by the first seat with the handover state, the second Done by the second seat")
    return 0


def restored_tries(path, fa, next_line, commit, second_how):
    """The tries the restored vault actually holds, by the logical seat of each person (lead-*.made beside
    the fresh vault), and the outcome expected of each try: try 1 GivenBack by b1 with the handover state,
    try 2 by b2 (open when the file was made before its landing, Done after it). Signed ids and stamps are
    mapped, never compared."""
    doc = load_json(path)
    tries = doc.get("tries") if isinstance(doc, dict) else None
    if tries is None:
        return fail("restored tries: no tries in %s" % path)
    people = {}
    for name in os.listdir(fa):
        if not (name.startswith("lead-") and name.endswith(".made")):
            continue
        with open(os.path.join(fa, name)) as f:
            for line in f:
                if line.startswith("person="):
                    people[line.split("=", 1)[1].strip()] = name[len("lead-"):-len(".made")]
                    break
    def name_of(person):
        return people.get(person, "not-a-builder:%s" % str(person)[:8])
    seen = []
    for t in tries:
        ended = t.get("ended") or {}
        seen.append((t.get("number"), name_of(t.get("by")), ended.get("how") or "open", (ended.get("text") or "")))
    print("restored %s: tasks.tries holds %d try/tries: %s" % (path, len(seen),
          "; ".join("try %s by %s, %s" % (n, who, how) for (n, who, how, _) in seen)))
    fails = []
    if len(tries) != 2:
        fails.append("%d try/tries in the restored record, not the 2 the source table counted" % len(tries))
    else:
        (n1, who1, how1, text1), (n2, who2, how2, text2) = seen
        if who1 != "b1":
            fails.append("try 1 is by %s, not the first seat b1" % who1)
        if how1 != "GivenBack":
            fails.append("try 1 ends %s, not GivenBack" % how1)
        if next_line not in text1:
            fails.append("try 1 carries no next action (%r)" % next_line)
        if commit not in text1:
            fails.append("try 1 carries no newest commit (%s)" % commit)
        if who2 != "b2":
            fails.append("try 2 is by %s, not the second seat b2" % who2)
        if how2 != second_how:
            fails.append("try 2 ends %s, not %s" % (how2, second_how))
    if fails:
        for f in fails:
            print("RESTORED TRIES FAIL:", f)
        return 1
    print("restored tries: the two logical tries stand by their seats (b1 GivenBack with its state, b2 %s)" % second_how)
    return 0


def main(argv):
    if len(argv) < 2:
        return fail("usage: export DIR EXPECTED WANTS DONE | compare SRC DST REMOTE WANTS | tries FILE FIRST SECOND NEXT COMMIT | restored-tries FILE FA NEXT COMMIT HOW")
    mode = argv[1]
    if mode == "export" and len(argv) == 6:
        return export(argv[2], argv[3], argv[4], int(argv[5]))
    if mode == "compare" and len(argv) == 6:
        return compare(argv[2], argv[3], argv[4], argv[5])
    if mode == "tries" and len(argv) == 7:
        return left_state(argv[2], argv[3], argv[4], argv[5], argv[6])
    if mode == "restored-tries" and len(argv) == 7:
        return restored_tries(argv[2], argv[3], argv[4], argv[5], argv[6])
    return fail("usage: export DIR EXPECTED WANTS DONE | compare SRC DST REMOTE WANTS | tries FILE FIRST SECOND NEXT COMMIT | restored-tries FILE FA NEXT COMMIT HOW")


if __name__ == "__main__":
    sys.exit(main(sys.argv))
