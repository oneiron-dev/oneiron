#!/usr/bin/env bash
# charter_each_turn.sh: A COMPANY'S STANDING ORDER IS SHOWN WHOLE AT EACH TURN'S START (row m3-charter-shown-each-turn;
# q74 (1)). Its OWN scratch vault on A (this machine) and B (a second host on this machine; no ssh), made and removed
# here: no unit, no lane or trial folder, no real company's folder, no lead started, no model, no key printed. Then:
#   plain     co1, a company whose folder holds no charter, moves in by the one command (tools/m3/move_company_in.sh)
#             and its lead writes a plan: its hook start shows what it showed before, the recall's head and the plan's
#             line alone, no charter;
#   first     a fixture company whose folder holds CHARTER.md moves in by the same command (the charter carried in as
#             the lead's note tagged charter): the lead's first hook start shows the charter whole, line by line;
#   newer     the lead writes a newer note tagged charter: the next hook start shows the newer whole and not the older;
#   apart     co1's next hook start still shows no charter.
# With no M1_PROGRAM it builds this tree's program first (cargo).
#   [M1_PROGRAM=<oneiron>] bash tools/m3/charter_each_turn.sh [--keep]
# One line a case, then the last line: "charter each turn: green: ..." or "charter each turn: red, <first unexpected
# answer>"; exit 0, 1, 2 (usage).
# M3 piece: 5
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd); m2=$(cd "$here/../m2" && pwd)
case "${1:-}" in ""|--keep) ;; *) sed -n '2,${/^#/!q;p}' "$0"; exit 2 ;; esac
[ $# -le 1 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
eval "$(sed -e '/^team_claim_dep() {/,$d' -e "s|^HERE=.*|HERE=$m2|" "$m2/team_claim_dep.sh")"
# shellcheck source=move_company_in.sh
. "$here/move_company_in.sh"
red() { echo "charter each turn: red, $1"; exit 1; }
build || red "$WHY"
need_a && need_pack notes && need_pack talk && need_b || red "$WHY"
PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
CO=co-chartered; F=$T/folder-$CO
rec() { sed -n "s/^$2=//p" "$FA/lead-$1.made" | head -1; }
move() { mkdir -p "$2"; move_company_in "$1" "$2" > "$T/move.$1" 2>&1 || red "$1 did not move in: $WHY $(first "$T/move.$1")"; }
as_lead() { local c=$1; shift; ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$SEAT_A" ONEIRON_AS="$FA/lead-$c" ONEIRON_PLACE="$(rec "$c" place)" ONEIRON_ROOM="$(rec "$c" room)" timeout 60 "$PA" "$@" ); }
note_args() { python3 -I -c 'import json, sys; print(json.dumps({"kind": "plan", "title": sys.argv[1], "text": sys.argv[2], "tags": sys.argv[3:], "about": [],
  "overrides": {"extraction": None, "level": None, "retention": None, "archive_after_days": None}, "source": "Observed", "written_from": [], "origin": None}))' "$@"; }
# start <company> <out> [<words>]: the lead's hook start (no words: no turn is opened)
start() { as_lead "$1" hook start ${3:+--query "$3"} > "$2" 2> "$2.err" || red "$1's hook start: $(first "$2.err")"; ! grep -q 'oneiron hook:' "$2.err" || red "$1's hook start said: $(first "$2.err")"; }
# shows <out> <note> <text file>: the start shows the charter note's line and its text whole, line by line, in order
shows() { python3 -I - "$@" <<'PY'
import sys
out, note, path = open(sys.argv[1], encoding="utf-8").read().splitlines(), sys.argv[2], sys.argv[3]
text = open(path, encoding="utf-8").read().splitlines()
heads = [i for i, l in enumerate(out) if l.startswith("- the charter at this place, note ")]
if len(heads) != 1: print(f"{len(heads)} charter lines, not one"); sys.exit(1)
i = heads[0]
if note not in out[i]: print(f"the charter shown is not the note {note[:12]}: {out[i][:160]}"); sys.exit(1)
if out[i + 1:i + 1 + len(text)] != ["  | " + l for l in text]: print("the charter's text is not shown whole, line by line"); sys.exit(1)
PY
}

# plain: a place with no charter note shows what it showed before
move co1 "$T/folder-co1"
as_lead co1 call notes.create --place "$(rec co1 place)" "$(note_args "co1's plan" "fold the tsubame ledger")" > "$T/co1.plan" 2> "$T/co1.plan.err" \
  && [ "$(jget "$T/co1.plan" answer)" = done ] || red "co1's plan: $(first "$T/co1.plan.err" "$T/co1.plan")"
P1=$(unwrap < "$T/co1.plan" | python3 -I -c 'import json, sys; print(json.load(sys.stdin)["note"])')
start co1 "$T/co1.start"
[ "$(wc -l < "$T/co1.start")" = 2 ] && grep -q '^the vault recalls for .* (1 lines):$' "$T/co1.start" && sed -n 2p "$T/co1.start" | grep -q "^- note $P1: .*your newest plan" \
  || red "co1's hook start does not show the recall's head and its plan alone: $(first "$T/co1.start")"
echo "plain: green (a place with no charter: the recall's head and the plan's line, as before; no charter line)"

# first: the charter carried in at the move, shown whole at the first start
mkdir -p "$F"
printf '# Charter of the fixture company\nWe read old ledgers and publish what we measure.\n\n- Each turn: one ledger, folded and measured.\n- Never publish a margin note unmeasured.\n' > "$F/CHARTER.md"
printf '# Handover\nNEXT: fold the kestrel ledger, page 14.\n' > "$F/HANDOVER.md"
move "$CO" "$F"
C1=$(sed -n 's/^carried=\([^ ]*\) CHARTER.md$/\1/p' "$FA/lead-$CO.made" | head -1)
[ -n "$C1" ] || red "the move did not carry CHARTER.md in as a note: $(first "$FA/lead-$CO.made")"
start "$CO" "$T/first" "the first turn: fold the kestrel ledger"
shows "$T/first" "$C1" "$F/CHARTER.md" > "$T/first.check" || red "the first start: $(first "$T/first.check") $(first "$T/first")"
echo "first: green (the first start shows the charter ${C1:0:12} whole, $(grep -c . "$F/CHARTER.md") lines of CHARTER.md)"

# newer: a newer charter note shows in the older's stead
printf '# Charter of the fixture company, rewritten\nWe read old ledgers, publish what we measure, and ask before we publish.\n- Each turn: one ledger.\n' > "$T/charter2"
as_lead "$CO" call notes.create --place "$(rec $CO place)" "$(note_args "charter, rewritten" "$(cat "$T/charter2")" charter)" > "$T/c2" 2> "$T/c2.err" \
  && [ "$(jget "$T/c2" answer)" = done ] || red "the lead's newer charter: $(first "$T/c2.err" "$T/c2")"
C2=$(unwrap < "$T/c2" | python3 -I -c 'import json, sys; print(json.load(sys.stdin)["note"])')
printf '%s' "$(cat "$T/charter2")" > "$T/charter2.shown"
start "$CO" "$T/second" "the second turn: the plover ledger"
shows "$T/second" "$C2" "$T/charter2.shown" > "$T/second.check" || red "the next start: $(first "$T/second.check") $(first "$T/second")"
! grep -q -e "^- the charter at this place, note $C1" -e "Never publish a margin note unmeasured" "$T/second" || red "the next start still shows the older charter ${C1:0:12}: $(grep -m1 -e "$C1" -e "Never publish" "$T/second" | cut -c1-200)"
echo "newer: green (the next start shows the newer charter ${C2:0:12} whole and not the older)"

# apart: co1 still shows no charter
start co1 "$T/co1.again"
cmp -s "$T/co1.start" "$T/co1.again" || red "co1's start changed: $(diff "$T/co1.start" "$T/co1.again" | head -3 | tr '\n' ' ')"
echo "apart: green (co1's start reads byte for byte as before)"
echo "charter each turn: green: the charter is shown whole at each turn's start (the carried charter ${C1:0:12} at the first, the newer ${C2:0:12} in its stead at the next); a place with none shows what it showed before"
