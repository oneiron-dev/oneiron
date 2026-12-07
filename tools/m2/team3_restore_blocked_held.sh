#!/usr/bin/env bash
# team3_restore_blocked_held.sh: A BLOCKED ROW KEEPS ITS BLOCKER THROUGH AN EXPORT AND A RESTORE MADE BEFORE ITS
# CLAIMER IS ATTACHED (third team read, 7 Dec 2026; t2-02's blocked row crossed with t2-04's held claimer).
#   [M1_PROGRAM=<oneiron>] bash tools/m2/team3_restore_blocked_held.sh
# Three of its OWN scratch vaults on this machine (tools/m1/lib.sh; no ssh, no unit, no lane or trial folder, no push):
#   source: a table of two rows imported with the seat attached; the claimed row is taken by the seat and reports
#           tasks.wait on the other row (part), so it reads Blocked with blocked_on [part]. Exported.
#   held:   the source export imported with NO seat attached: the claimer is outside, so the row is held. Exported
#           again, as the copy a restore makes before the seat is reattached. Does that copy still name the blocker?
#   after:  the same seat attached, the held copy imported again. Does the row come back Blocked on part, or does it
#           read Taken with no blocker, so the builder no longer knows what it waits on?
# Green when the held copy keeps blocked_on and the reattached row reads Blocked on the same row. The three states
# are printed as OBSERVED lines first, so the first failure does not hide the others.
# With no M1_PROGRAM the program of this tree is built. One line: "team3_restore_blocked_held: green (...)" or
# "team3_restore_blocked_held: red: <the checks that did not hold>". Exit 0 green, 1 red, 2 usage.
# UNRUN here: root runs the single booking; this file was written and syntax-checked only.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
[ $# -eq 0 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
exec < /dev/null
M1_PROGRAM=${M1_PROGRAM:-}
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
base=$(mktemp -d /tmp/m2-team3-blocked-held.XXXXXX)
trap 'rm -rf "$base"' EXIT
WHY=""; SAID=""

build() {
  [ -z "$M1_PROGRAM" ] || return 0
  local pkg="" bin=""
  read -r pkg bin < <(python3 -I -c 'import sys, tomllib; t = tomllib.load(open(sys.argv[1], "rb")); p = t["package"]["name"]; b = [x.get("name", p) for x in t.get("bin", [])]; print(p, b[0] if b else p)' "$ROOT/hosts/home/Cargo.toml" 2>/dev/null)
  [ -n "$pkg" ] || { WHY="no M1_PROGRAM, and this tree has no program of hosts/home to build"; return 1; }
  ( cd "$ROOT" && PATH=$HOME/.cargo/bin:$PATH && cargo build -q -p host-node && cargo build -q -p "$pkg" ) > "$base/build.log" 2>&1 \
    || { WHY="the program of this tree does not build: $(grep -m1 -E '^error' "$base/build.log" | cut -c1-200)"; return 1; }
  M1_PROGRAM=$ROOT/target/debug/$bin
  [ -x "$M1_PROGRAM" ] || { WHY="the build left no program target/debug/$bin"; return 1; }
}

# phase <rows.json|-> <name> <seat yes|no>: one vault of its own. seat yes: the fixture person and its record;
# seat no: only an importer record, so the exported claimer (seat) has no record here and the row is held.
# The source table is made and the claimed row is blocked on part; every phase exports and reads the row's state
# and blocked_on at its own door.
phase() (
  local input=$1 name=$2 seat=$3; set --
  . "$HERE/lane.sh"; eval "$(sed '/^turn_sessions() {/,$d' "$HERE/turn_sessions.sh")"
  need_a && need_pack talk && need_pack tasks && need_pack program || { echo 'vault setup failed'; exit 2; }
  FA=$T; PA=$M1_PROGRAM; SEAT_A=$T/a.seat; TABLE=$(oa id); export GIT_CONFIG_NOSYSTEM=1
  if [ "$seat" = yes ]; then
    make_person > /dev/null || { echo 'the fixture person failed'; exit 2; }
    ln -s "$T/lead" "$FA/lead-seat"; printf 'person=%s\nplace=%s\nroom=%s\n' "$LEAD" "$PLACE" "$ROOM" > "$FA/lead-seat.made"
    lane_import seat "$input" || { echo "import as seat: $WHY"; exit 2; }
  else
    PLACE=$TABLE
    printf 'person=fixture-importer\nplace=%s\nroom=fixture-room\n' "$PLACE" > "$FA/lead-importer.made"
    lane_import importer "$input" || { echo "import as importer: $WHY"; exit 2; }
  fi
  local bt pt
  bt=$(awk '$1=="row" && $2=="blocked"{print $3;exit}' "$FA/imported")
  pt=$(awk '$1=="row" && $2=="part"{print $3;exit}' "$FA/imported")
  [ -n "$bt" ] && [ -n "$pt" ] || { echo "the import recorded no blocked/part task: $(cat "$FA/imported")"; exit 2; }
  if [ "$name" = source ]; then
    oa call tasks.get --place "$TABLE" "{\"task\":\"$bt\"}" > "$T/before" || { echo 'the source row was not read'; exit 2; }
    [ "$(jget "$T/before" state)" = Taken ] || { echo "the source row is $(jget "$T/before" state), not Taken by seat"; exit 2; }
    lead_a call tasks.wait --place "$TABLE" "{\"task\":\"$bt\",\"on\":[\"$pt\"]}" > "$T/wait" 2> "$T/wait.err" \
      || { echo "tasks.wait: $(first "$T/wait.err" "$T/wait")"; exit 2; }
    [ "$(jget "$T/wait" answer)" = done ] || { echo "tasks.wait answered not done: $(first "$T/wait")"; exit 2; }
  fi
  lane_export "$base/$name" || { echo "export $name: $WHY"; exit 2; }
  oa call tasks.get --place "$TABLE" "{\"task\":\"$bt\"}" > "$base/$name/get" || { echo "read $name: $(first "$base/$name/get")"; exit 2; }
  jget "$base/$name/get" state > "$base/$name/state" || : > "$base/$name/state"
  python3 -I - "$base/$name/get" "$base/$name/blocked" <<'PY'
import json, sys
d = json.load(open(sys.argv[1])); d = d.get("output", d)
json.dump(d.get("blocked_on") or [], open(sys.argv[2], "w"))
PY
)

check() {
  build || return 1
  printf '%s\n' '[{"id":"blocked","state":"claimed","claimed_by":"seat","piece":"a row waiting on part","done":"true","expect":""},
 {"id":"part","state":"open","piece":"the part it waits on","done":"true","expect":""}]' > "$base/input"
  phase "$base/input" source yes || return 1
  phase "$base/source/table.json" held no || return 1
  phase "$base/held/table.json" after yes || return 1
  python3 -IB - "$base" <<'PY'
import json, pathlib, sys
p = pathlib.Path(sys.argv[1])
def row(name):
    rows = json.load(open(p / name / "table.json")); return next(r for r in rows if r["id"] == "blocked")
def state(name):
    f = p / name / "state"; return f.read_text().strip() if f.exists() else ""
def blocked(name):
    f = p / name / "blocked"; return json.load(open(f)) if f.exists() else None
s, h, a = row("source"), row("held"), row("after")
print("OBSERVED source export: state=%r blocked_on=%r task=%r" % (s["state"], s.get("blocked_on"), state("source")))
print("OBSERVED held export:   state=%r blocked_on=%r task=%r" % (h["state"], h.get("blocked_on"), state("held")))
print("OBSERVED after attach:  state=%r blocked_on=%r task=%r" % (a["state"], a.get("blocked_on"), state("after")))
if s["state"] != "claimed" or s.get("blocked_on") != ["part"] or state("source") != "Blocked":
    print("SETUP: the source row did not read claimed/Blocked on part: %r %r %r" % (s["state"], s.get("blocked_on"), state("source")))
    sys.exit(2)
fails = []
if h.get("blocked_on") != ["part"]:
    fails.append("the held copy lost the blocker: blocked_on=%r (source ['part'])" % (h.get("blocked_on"),))
if state("after") != "Blocked" or a.get("blocked_on") != ["part"]:
    fails.append("after the claimer attached and the held copy was imported the row is task=%r blocked_on=%r, not Blocked on part" % (state("after"), a.get("blocked_on")))
if not fails:
    print("the blocker survived the restore before the claimer and the reattached row reads Blocked on part")
    sys.exit(0)
print("FAIL: " + "; ".join(fails))
sys.exit(1)
PY
  rc=$?
  if [ "$rc" = 0 ]; then SAID="the held copy kept blocked_on ['part'] and the reattached row reads Blocked on part"; return 0; fi
  if [ "$rc" = 2 ]; then WHY="the fixture did not reach a blocked source row"; return 1; fi
  WHY="the restore before the claimer dropped the blocker: see the FAIL line above"; return 1
}

check
rc=$?
if [ "$rc" = 0 ]; then echo "team3_restore_blocked_held: green ($SAID)"; exit 0; fi
echo "team3_restore_blocked_held: red: ${WHY:-no answer}"; exit 1
