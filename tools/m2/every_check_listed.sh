#!/usr/bin/env bash
# every_check_listed.sh: EVERY SCRIPT OF tools/m2 IS RUN BY SOMETHING, OR NAMED WITH ITS REASON (row
# hole-checks-one-list-and-none-unrun; q184: 57 scripts of tools/m2 were run by nothing, and a mended hole whose check nobody
# runs comes back unseen).
#   bash tools/m2/every_check_listed.sh
# A script is a file of tools/m2 ending in .sh or .py. It is PLACED when a file of these names it: the steps (tools/m2/stepN.sh,
# their runner tools/m2/move_in.sh, and every file of tools/m1 and of tools/m3, M1's and M3's checks), the suite (every .rs
# file of the tree and tools/test_change.py), the booked lists (tools/m2/booked.list, tools/m2/team4.booked.list), the
# list of the other checks (tools/m2/holes.list) and the scripts that are no check (tools/m2/holes.helpers); or a placed
# script names it (a check's client, a file it sources or runs). To name is to hold the script's file name as a whole word,
# in any line (q184's least set: a mention in a comment counts). tools/m2/README.md and other pages place nothing.
# One line a script that is not placed: "unlisted: tools/m2/<file>"; the last line "unlisted: <n>". Exit 0 when n is 0, 1
# otherwise, 2 usage. A new check goes on tools/m2/holes.list (run by bash tools/m2/booked.sh --list tools/m2/holes.list).
set -uo pipefail
[ $# -eq 0 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
exec python3 -I - "$ROOT" <<'PY'
import os, re, sys
root = sys.argv[1]
m2 = os.path.join(root, "tools", "m2")
scripts = sorted(f for f in os.listdir(m2) if f.endswith((".sh", ".py")) and os.path.isfile(os.path.join(m2, f)))
roots = [os.path.join(m2, f) for f in scripts if re.fullmatch(r"step[0-9]+\.sh", f)]
roots += [os.path.join(m2, f) for f in ("move_in.sh", "booked.list", "team4.booked.list", "holes.list", "holes.helpers")]
roots.append(os.path.join(root, "tools", "test_change.py"))
for d in ("tools/m1", "tools/m3"):
    p = os.path.join(root, d)
    if os.path.isdir(p):
        roots += [os.path.join(p, f) for f in sorted(os.listdir(p)) if os.path.isfile(os.path.join(p, f))]
for top, dirs, files in os.walk(root):
    dirs[:] = [d for d in dirs if d not in ("target", ".git", "node_modules")]
    roots += [os.path.join(top, f) for f in files if f.endswith(".rs")]
word = re.compile(r"(?<![A-Za-z0-9_.-])(" + "|".join(map(re.escape, sorted(scripts, key=len, reverse=True)))
                  + r")(?![A-Za-z0-9_])")
placed = {os.path.basename(p) for p in roots if os.path.dirname(p) == m2}
todo, seen = list(roots), set()
while todo:
    f = todo.pop()
    if f in seen:
        continue
    seen.add(f)
    try:
        text = open(f, encoding="utf-8", errors="replace").read()
    except OSError:
        continue
    for s in set(word.findall(text)) - placed:
        placed.add(s)
        todo.append(os.path.join(m2, s))
unlisted = [s for s in scripts if s not in placed]
for s in unlisted:
    print(f"unlisted: tools/m2/{s}")
print(f"unlisted: {len(unlisted)}")
sys.exit(1 if unlisted else 0)
PY
