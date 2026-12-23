#!/usr/bin/env bash
# lane_attach.sh: EACH BUILDER ATTACHED TO A STANDING VAULT HAS A PLACE AND A ROOM OF ITS OWN AND READS BACK ITS OWN KEPT
# TURN (row lane-builder-attach; batch read of M2, findings M2-06 and M2-07).
#   [M1_PROGRAM=<oneiron>] [M1_HOST_B=<ssh name>] bash tools/m2/lane_attach.sh [--keep]
# With no M1_PROGRAM, the program of this tree is built as tools/m2/seats_at_once.sh builds it. Its OWN vault on A and on
# B (tools/m1/lib.sh, the seats' side of the door on each, tools/m2/seat.sh); not the lane's vault, no trial vault.
# Eight builders are attached one after another by the lane's own attach (lane_builder of tools/m2/lane.sh: the packs
# tasks and program, a place of its own and its room there, the kinds plan, decision and result at that place, the role
# member there and at the table's place), then all eight again: the second round changes nothing (the records beside
# the vault and the Owner's people.read are the same). The Owner opens three rows at the table's place. Each builder
# then does one turn with the lines its kit printed alone: hook line 1, an MCP session from its MCP config that writes
# a plan and a result, hook line 2. Then, for each builder, as itself at the seats' side on A and on B: its own kept turn
# is read back Complete, naming its plan and its result, which it lists as its own (tools/m2/attach.sh turn_kept, the
# count of step 7); it reads the table's three rows; it is refused the next builder's room.
# One line: "lane_attach: green (...)" or "lane_attach: red: <the first answer not expected>"; lines "passed: ..." come
# before it. Its hosts are stopped; --keep leaves the folders. Exit 0 green, 1 red, 2 usage.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
# shellcheck source=../m1/lib.sh
. "$ROOT/tools/m1/lib.sh"
# shellcheck source=seat.sh
. "$HERE/seat.sh"
# shellcheck source=lane.sh
. "$HERE/lane.sh"
while [ $# -gt 0 ]; do
  case "$1" in
    --keep) M1_KEEP=1; shift ;;
    *) sed -n '2,${/^#/!q;p}' "$0"; exit 2 ;;
  esac
done
exec < /dev/null
m1_config
M1_PROGRAM=${M1_PROGRAM:-}
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
T=$(mktemp -d /tmp/m2-lane-attach.XXXXXX)
trap m1_cleanup EXIT
BUILDERS=8; ROWS=3
M2_TASKS='{"asked":null,"origin":null,"role":null,"live_only":true,"count":0,"after":null,"ready_only":false}'
WHY=""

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

# the vault: A made and B joined, as tools/m2/rehearse.sh does; the names attach.sh speaks with point at it
vault() {
  build && need_a && need_b || return 1
  PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
}

# held_now: what a second round of attaching must leave as it was: the records beside the vault and the people
held_now() {
  ( cd "$FA" && cat table places rooms lead-*.made attach-*.txt 2>/dev/null ) | sha256sum | cut -c1-16
  oa call people.read null 2> /dev/null | unwrap | sha256sum | cut -c1-16
}

attach_all() {
  local n round before after places
  for round in 1 2; do
    [ "$round" = 1 ] || before=$(held_now)
    for n in $(seq 1 "$BUILDERS"); do
      lane_builder "builder-$n" 2> "$T/attach.$n.err" || { WHY="attaching builder-$n (round $round): $WHY"; return 1; }
    done
    if [ "$round" = 1 ]; then
      places=$(for n in $(seq 1 "$BUILDERS"); do sed -n 's/^place=//p' "$FA/lead-builder-$n.made"; done | sort -u | wc -l)
      [ "$places" = "$BUILDERS" ] || { WHY="the $BUILDERS builders were given $places places, not one each"; return 1; }
      for n in $(seq 1 "$BUILDERS"); do
        grep -qxF "table=$TABLE" "$FA/lead-builder-$n.made" && ! grep -qxF "place=$TABLE" "$FA/lead-builder-$n.made" \
          || { WHY="builder-$n's record does not name the table's place apart from its own: $(tr '\n' ' ' < "$FA/lead-builder-$n.made")"; return 1; }
      done
      [ "$(awk '{print $1}' "$FA/rooms" | sort -u | wc -l)" = "$BUILDERS" ] || { WHY="the rooms beside the vault are not one a builder: $(wc -l < "$FA/rooms")"; return 1; }
      echo "passed: $BUILDERS builders attached one after another, each at a place of its own with its room there, each a member at the table's place too"
    fi
  done
  after=$(held_now)
  [ "$before" = "$after" ] || { WHY="attaching the $BUILDERS builders a second time changed what the vault holds (records and people: $(echo $before) then $(echo $after))"; return 1; }
  echo "passed: attaching the $BUILDERS builders a second time made nothing and changed nothing"
}

open_rows() {
  local k out
  for k in $(seq 1 "$ROWS"); do
    out=$T/open.$k
    oa call tasks.create --place "$TABLE" "$(python3 -I -c '
import json, sys
print(json.dumps({"line": sys.argv[1], "role": "Task", "brief": {"objective": "a row of the lane", "intent": "the builders move", "limits": [], "read_first": [], "done_means": ["true", ""], "ask_when": []},
  "parent": None, "waits_on": [], "due": None, "type_ref": None, "assignee": None, "open_to_take": True, "watch": False, "origin": None, "written_from": []}))' "lane-row-$k")" > "$out" 2> "$out.err" \
      || { WHY="tasks.create of the table's row $k was refused: $(first "$out.err" "$out")"; return 1; }
  done
}

# turn <n>: builder n's turn with its kit's lines alone; $T/turn.<n> holds {"ok", "plan", "result", "kept"}
turn() {
  local n=$1 kit=$FA/attach-builder-$1.txt
  mkdir -p "$T/turn$n"
  python3 -I - "$HERE" "$kit" "$n" "$T/turn$n" > "$T/turn.$n" 2> "$T/turn.$n.err" <<'PY'
import json, shlex, subprocess, sys
here, kit, n, cwd = sys.argv[1:]
sys.path.insert(0, here)
import mcp_client
from mcp_client import Red, Session
mcp_client.NEEDED = ["notes_create", "talk_read_room"]
lines = open(kit).read().splitlines()
after = lambda words: lines[next(i for i, l in enumerate(lines) if l.startswith(words)) + 1]
four = dict(w.split("=", 1) for w in shlex.split(next(l for l in lines if l.startswith("export ONEIRON_DOOR="))[len("export "):]))
env = {"PATH": "/usr/bin:/bin", **four}
config = json.loads(after("MCP config (Claude Code"))["mcpServers"]["oneiron"]
program = config["command"]
task = f"builder {n} takes the lane's row and plans it"
def hook(args, stdin=""):
    p = subprocess.run([program, "hook", *args], cwd=cwd, env=env, input=stdin, capture_output=True, text=True, timeout=60)
    if p.returncode or "oneiron hook:" in p.stderr:
        raise Red(f"hook {args[0]} of builder {n} gave exit {p.returncode}: {p.stderr[:200]}")
    return p.stdout
note = lambda kind, title, text: {"kind": kind, "title": title, "text": text, "tags": [], "about": [],
    "overrides": {"extraction": None, "level": None, "retention": None, "archive_after_days": None}, "source": "Observed", "written_from": [], "origin": None}
try:
    hook(["start", "--query", task])
    s = Session(["env", "-i", "PATH=/usr/bin:/bin", "ONEIRON_REPLY_VIEW=whole"] + [f"{k}={v}" for k, v in config.get("env", {}).items()] + [program] + config["args"], 60)
    try:
        mcp_client.opened(s, "A")
        plan = s.done("notes_create", note("plan", f"The plan of builder {n}", f"builder {n} reads the row, builds the piece, runs its done command"), None, None)["note"]
        result = s.done("notes_create", note("result", f"The result of builder {n}", f"builder {n} measured its done command green on the first run"), None, None)["note"]
    finally:
        s.close()
    end = hook(["end"], f"asked: {task}\ndone and said: planned and measured\n")
    kept = next((l.split()[2] for l in end.splitlines() if l.startswith("kept turn ")), None)
    if not kept:
        raise Red(f"hook end of builder {n} kept no turn: {end[:200]}")
    print(json.dumps({"ok": True, "plan": plan, "result": result, "kept": kept}))
except Red as e:
    print(json.dumps({"ok": False, "why": str(e)}))
except Exception as e:
    print(json.dumps({"ok": False, "why": f"{type(e).__name__}: {e}"}))
PY
  [ "$(jget "$T/turn.$n" ok)" = true ] && return 0
  WHY="builder-$n's turn: $(jget "$T/turn.$n" why || first "$T/turn.$n" "$T/turn.$n.err")"; return 1
}

# reads <n>: as builder n, on A and on B: its kept turn and notes (turn_kept), the table's rows, and the next builder's room refused
REFUSED=""
reads() {
  local n=$1 next=$(( $1 % BUILDERS + 1 )) s other_place other_room out
  other_place=$(sed -n 's/^place=//p' "$FA/lead-builder-$next.made"); other_room=$(sed -n 's/^room=//p' "$FA/lead-builder-$next.made")
  attached "builder-$n" || return 1
  turn_kept || { WHY="builder-$n: $WHY"; return 1; }
  [ "$TURN" = "$(jget "$T/turn.$n" kept)" ] || { WHY="builder-$n kept the turn $(jget "$T/turn.$n" kept | cut -c1-12), and reads back as its newest real turn '${TURN:0:12}'"; return 1; }
  case "$WROTE" in *"plan $(jget "$T/turn.$n" plan)"*) ;; *) WHY="builder-$n's kept turn does not name its plan as its own: $WROTE"; return 1 ;; esac
  case "$WROTE" in *"result $(jget "$T/turn.$n" result)"*) ;; *) WHY="builder-$n's kept turn does not name its result as its own: $WROTE"; return 1 ;; esac
  for s in a b; do
    out=$T/$s.tasks.$n
    "lead_$s" call tasks.list --place "$TABLE" "$M2_TASKS" > "$out" 2> "$out.err" || { WHY="tasks.list at the table's place on ${s^^} as builder-$n was refused: $(first "$out.err" "$out")"; return 1; }
    [ "$(actor "$out")" = "$LEAD" ] && [ "$(unwrap < "$out" | python3 -I -c 'import json, sys; print(len(json.load(sys.stdin)["tasks"]))')" = "$ROWS" ] \
      || { WHY="tasks.list at the table's place on ${s^^} as builder-$n does not give the table's $ROWS rows as builder-$n: $(first "$out")"; return 1; }
    out=$T/$s.other.$n
    if "lead_$s" call talk.read.room --place "$other_place" "{\"room\":\"$other_room\",\"after\":null,\"rows\":null}" > "$out" 2> "$out.err"; then
      WHY="builder-$n read builder-$next's room on ${s^^}: $(first "$out")"; return 1
    fi
    REFUSED=$(grep -o -m1 -E '[a-z_]+\.[a-z_.]+' "$out.err" "$out" 2>/dev/null | head -1 | sed 's/^[^:]*://')
  done
}

check() {
  local n
  vault && attach_all && open_rows || return 1
  for n in $(seq 1 "$BUILDERS"); do turn "$n" || return 1; done
  echo "passed: $BUILDERS turns, each through the builder's hooks and its MCP server as its kit printed them (a plan, a result, hook end)"
  for n in $(seq 1 "$BUILDERS"); do reads "$n" || return 1; done
  [ -n "$M1_HOST_B" ] || { WHY="all of it held on two hosts ON THIS MACHINE; no second machine: M1_HOST_B is not set (nor in $M1_CONF_FILE)"; return 1; }
  WHY="$BUILDERS builders attached one after another, each at a place of its own with its room there and a member at the table's place; attached again, nothing changed; each did a turn through its hooks and its MCP server (a plan, a result, hook end) and read back its own kept turn naming them, and its notes, as itself on A and on B ($M1_HOST_B); each read the table's $ROWS rows on A and on B and was refused the next builder's room ($REFUSED)"
}

if check; then echo "lane_attach: green ($WHY)"; exit 0; else echo "lane_attach: red: ${WHY:-no answer}"; exit 1; fi
