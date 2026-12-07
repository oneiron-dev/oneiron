#!/usr/bin/env bash
# ADJACENT CROSSED CASE FOR TEAM3-04 (row t3-04-import-repairs-moved-row): a row already handed in
# in the vault is re-imported after the authoritative table renamed its branch (git branch -m); the
# branch still points at the same commit and the same try stands. tools/m2/lane.sh:424-431 skips a
# moved row whose head the door already holds, so a fix that compares only the head keeps the vault's
# hand-in under the PRIOR branch. The later correct import must repair all the hand-in's fields
# (branch and repository), not only its head.
# One scratch vault, one seat, one scratch SQLite board, one real local git repository (no publish,
# no remote): the hand-in is program.hand_in of branch row/old-name at commit H; then the branch is
# renamed row/new-name at the same H and the table's row names the new branch. Ordinary calls only.
#   M1_PROGRAM=<oneiron> bash tools/m2/team3x_import_repairs_branch_rename.sh
# Green when the export after the second import names branch row/new-name, head H, repo <local>.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
[ $# -eq 0 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
exec < /dev/null
M1_PROGRAM=${M1_PROGRAM:-}
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
. "$HERE/lane.sh"; eval "$(sed '/^turn_sessions() {/,$d' "$HERE/turn_sessions.sh")"
build() {
  [ -z "$M1_PROGRAM" ] || return 0
  local pkg="" bin=""
  read -r pkg bin < <(python3 -I -c 'import sys, tomllib; t = tomllib.load(open(sys.argv[1], "rb")); p = t["package"]["name"]; b = [x.get("name", p) for x in t.get("bin", [])]; print(p, b[0] if b else p)' "$ROOT/hosts/home/Cargo.toml" 2>/dev/null)
  [ -n "$pkg" ] || { WHY="no M1_PROGRAM, and this tree has no program of hosts/home to build"; return 1; }
  ( cd "$ROOT" && PATH=$HOME/.cargo/bin:$PATH && cargo build -q -p host-node && cargo build -q -p "$pkg" ) > "$T/build.log" 2>&1 \
    || { WHY="the program of this tree does not build: $(grep -m1 -E '^error' "$T/build.log" | cut -c1-200)"; return 1; }
  M1_PROGRAM=$ROOT/target/debug/$bin
  [ -x "$M1_PROGRAM" ] || { WHY="the build left no program target/debug/$bin"; return 1; }
}
build || { echo "team3x_import_repairs_branch_rename: red: $WHY"; exit 1; }
need_a && need_pack talk && need_pack tasks && need_pack program && make_person > /dev/null || { echo "the scratch vault: $WHY"; exit 2; }
FA=$T; PA=$M1_PROGRAM; SEAT_A=$T/a.seat; TABLE=$(oa id); ln -s "$T/lead" "$FA/lead-seat"
printf 'person=%s\nplace=%s\nroom=%s\n' "$LEAD" "$PLACE" "$ROOM" > "$FA/lead-seat.made"
BOARD=$T/board.db; REPO=$T/repo; OLD=row/old-name; NEW=row/new-name
python3 -I - "$BOARD" <<'PY' || { echo 'the scratch board was not made'; exit 2; }
import sqlite3, sys
c = sqlite3.connect(sys.argv[1])
c.execute("create table rows (position integer, id text primary key, kind text, state text, piece text, done_cmd text, done_expect text, steps text, "
          "depends_on text, claimed_by text, landed_commit text, question text, about text, default_meanwhile text, answer text, attempts integer, branch text)")
c.execute("insert into rows values (1,'hand-2','build','handed-in','the piece of hand-2','true','','7','','seat','','','','','',1,'row/old-name')")
c.commit()
PY
mkdir -p "$REPO"; git init -q -b rebuild "$REPO" && git -C "$REPO" config user.name fixture && git -C "$REPO" config user.email fixture@example.invalid && git -C "$REPO" config commit.gpgsign false \
  && echo base > "$REPO/base.txt" && git -C "$REPO" add base.txt && git -C "$REPO" commit -qm base \
  && git -C "$REPO" checkout -qb "$OLD" && echo work > "$REPO/work.txt" && git -C "$REPO" add work.txt && git -C "$REPO" commit -qm work \
  || { echo 'the local repository was not made'; exit 2; }
H=$(git -C "$REPO" rev-parse HEAD) || exit 2
# the producer's hand-in shape: the row's branch head and repository, as engine_rows.py's vault_import adds them
add_head() { python3 -I - "$1" "$2" "$H" "$REPO" <<'PY' || return 1
import json, sys
rows = json.load(open(sys.argv[1]))
for r in rows:
    if r["id"] == "hand-2" and (r.get("state") or "").replace("-", "_") == "handed_in" and r.get("branch"):
        r["head"], r["repo"] = sys.argv[3], sys.argv[4]
json.dump(rows, open(sys.argv[2], "w"))
PY
}
bash "$HERE/lane.sh" rows "$BOARD" > "$T/rows.1" && add_head "$T/rows.1" "$T/first" && lane_import seat "$T/first" && lane_export "$T/before" \
  || { echo "the first import or export: $WHY"; exit 2; }
# The table renames the branch at the same commit; the vault still stands handed in under the old name.
python3 -I - "$BOARD" "$NEW" <<'PY' || exit 2
import sqlite3, sys
c = sqlite3.connect(sys.argv[1]); c.execute("update rows set branch=? where id='hand-2'", (sys.argv[2],)); c.commit()
PY
git -C "$REPO" branch -m "$OLD" "$NEW" || exit 2
bash "$HERE/lane.sh" rows "$BOARD" > "$T/rows.2" && add_head "$T/rows.2" "$T/second" && lane_import seat "$T/second" && lane_export "$T/after" \
  || { echo "the repair import or export: $WHY"; exit 2; }
python3 -I - "$T" "$H" "$REPO" "$OLD" "$NEW" <<'PY'
import json, pathlib, sys
p = pathlib.Path(sys.argv[1]); head, repo, old, new = sys.argv[2:6]
def row(name):
    rows = json.load(open(p / name / "table.json"))
    r = next((x for x in rows if x["id"] == "hand-2"), None)
    assert r is not None, "the export %s lost the row" % name
    return r
b, a = row("before"), row("after")
print("OBSERVED before rename: state=%r branch=%r head=%r repo=%r" % (b["state"], b["branch"], b["head"], b.get("repo")))
print("OBSERVED after re-import: state=%r branch=%r head=%r repo=%r" % (a["state"], a["branch"], a["head"], a.get("repo")))
fails = []
if (b["state"], b["branch"], b["head"]) != ("handed_in", old, head):
    fails.append("setup: the first import did not stand handed in on %s at %s: %r/%r/%r" % (old, head[:12], b["state"], b["branch"], b["head"]))
if a["state"] != "handed_in": fails.append("the row no longer reads handed in: %r" % (a["state"],))
if a["head"] != head: fails.append("the head changed: %r" % (a["head"],))
if a["branch"] != new:
    fails.append("the later correct import skipped the hand-in because its head stands (tools/m2/lane.sh:424-431): branch=%r, the table names %r" % (a["branch"], new))
if (a.get("repo") or "") != repo:
    fails.append("the repository was not kept: %r" % (a.get("repo"),))
if fails:
    print("FAIL: " + "; ".join(fails)); sys.exit(1)
print("the import repaired the hand-in's branch and repository at the same head %s" % head[:12])
PY
rc=$?
if [ "$rc" = 0 ]; then echo "team3x_import_repairs_branch_rename: green (the import repaired the hand-in's branch and repository at the same head $H)"; exit 0; fi
echo "team3x_import_repairs_branch_rename: red: see the FAIL line above"; exit 1
