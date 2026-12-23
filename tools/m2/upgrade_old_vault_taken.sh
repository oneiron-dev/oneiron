#!/usr/bin/env bash
# upgrade_old_vault_taken.sh: A VAULT THAT STANDS ON THE PROGRAM OF c8b55750dc (talk 0.3.0 in force) TAKES THIS TREE'S
# PROGRAM, talk's raised declaration with it, in ONE act of its Owner, and its attached company works on under it (row
# m2-step7-vault-takes-talk-0-4; the trial vault of ja-ocr ran c8b55750dc's program until the upgrade from the head took
# talk 0.4.0, and from 15:45 to then ja-ocr's hook start and end failed with talk.read.room refused gate.not_available_here).
# Host A is the machine it runs on, B is M1_HOST_B (the environment, else m1.env). Its OWN vault, made and upgraded by
# tools/m2/trial.sh (M2_VAULT=upgrade-old-vault-taken: the units oneiron-upgrade-old-vault-taken on A and B and its -path on
# A; never the trial vault of ja-ocr or the lane's):
#   1. the vault is started on the OLD program (`trial.sh start`), and a company is attached by tools/m2/attach.sh itself
#      (notes and talk installed, the company's place, its lead with a key of its own, its room); the lines the kit printed
#      are what the lead's harness is run with from then on, nothing else;
#   2. BEFORE: the Owner writes the company's plan; one turn of the lead with those lines: hook line 1 (exit 0, nothing on
#      its standard error, the plan recalled), an MCP
#      session from the printed config (tools/list holds talk's verbs; talk_read_room answers; a result written), hook
#      line 2 (the turn kept); step 7's own read (turn_kept of attach.sh) finds that turn on A and reads it on B;
#   3. THE UPGRADE AS THE LANDING RUNS IT: `M1_COMMIT=<this tree's> trial.sh upgrade` from this tree (it builds the program
#      as M1's grader does, unless M1_PROGRAM names it): green, exit 0, and the Owner's accept-upgrade taken ONCE, for talk
#      alone: the one line "trial vault accepted: talk 0.3.0 -> <the version this tree links>";
#   4. AFTER: both units run the new program, neither door names a pack changed; the lead's turn again with the same
#      printed lines: hook line 1 exit 0, nothing on its standard error, the plan recalled; the MCP session lists talk's verbs (every talk
#      tool it listed before) and talk_read_room gives the turn kept before the upgrade, a result written, hook line 2
#      keeps the turn; step 7's read finds the new turn on A and reads it on B, and talk.read.room with the lead's key on A
#      and on B gives both turns;
#   5. its own units are stopped and its folders removed (unless M1_KEEP=1) at the end, green or red.
# THE OLD PROGRAM: M2_OLD_PROGRAM (a build of M2_OLD_COMMIT, default c8b55750dc), else it is built from that commit of the
# git repository of this tree (or M2_REPO) in target/upgrade-old/<commit> (`git archive`, then the same two cargo builds).
# One line: "upgrade_old_vault_taken: green (...)" or "upgrade_old_vault_taken: red (<the first answer not expected>)";
# lines "passed: ..." may come before it. Exit 0 green, 1 red, 2 usage.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
# shellcheck source=attach.sh
. "$HERE/attach.sh"
[ $# = 0 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
exec < /dev/null
m1_config
export M2_VAULT=upgrade-old-vault-taken M2_VAULT_SAYS="The upgrade-old-vault-taken check's own vault"
UNIT=oneiron-$M2_VAULT
REL=.local/share/oneiron/$M2_VAULT
DA=$HOME/$REL
DB=""
NAME=oldvault
OLD_COMMIT=${M2_OLD_COMMIT:-c8b55750dc}
OLD=${M2_OLD_PROGRAM:-}
case "$OLD" in ""|/*) ;; *) OLD=$PWD/$OLD ;; esac
NEW=${M1_PROGRAM:-}
case "$NEW" in ""|/*) ;; *) NEW=$PWD/$NEW ;; esac
T=$(mktemp -d /tmp/m2-old-vault-taken.XXXXXX)
WHY=""; SAID=()
TASK="read the walnut receipts of the order"
PLAN=""
M2_PLAN='{"kind":"plan","title":"The plan of the order","text":"read the walnut receipts first, then the ledgers","tags":[],"about":[],"overrides":{"extraction":null,"level":null,"retention":null,"archive_after_days":null},"source":"UserStated","written_from":[],"origin":null}'
on() { if [ "$1" = a ]; then bash -c "$2"; else on_b "$2"; fi; }
runs() { on "$1" "p=\$(systemctl --user show -p MainPID --value $UNIT) && [ \"\$p\" -gt 0 ] && sha256sum /proc/\$p/exe | cut -c1-64" 2>/dev/null; }
sha() { sha256sum "$1" | cut -c1-64; }

# units_gone: the check's own units stopped and disabled on both machines, their files and (unless M1_KEEP=1) its folders gone
units_gone() {
  local side cmd
  for side in a b; do
    [ "$side" = a ] || [ -n "$DB" ] || continue
    cmd="for u in $UNIT-path.service $UNIT.service; do systemctl --user stop \$u; systemctl --user disable \$u; systemctl --user reset-failed \$u; done >/dev/null 2>&1; rm -f \$HOME/.config/systemd/user/$UNIT.service \$HOME/.config/systemd/user/$UNIT-path.service; systemctl --user daemon-reload"
    [ "${M1_KEEP:-0}" = 1 ] || cmd="$cmd; rm -rf \$HOME/$REL \$HOME/$REL.seats \$HOME/$REL.lock"
    on "$side" "$cmd" > /dev/null 2>&1
  done
}
trap 'units_gone; rm -rf "$T"' EXIT

# old_program: OLD, the program of OLD_COMMIT, copied into this run's folder (built from git when not named)
old_program() {
  if [ -z "$OLD" ]; then
    local repo=${M2_REPO:-$ROOT} dir=$ROOT/target/upgrade-old/$OLD_COMMIT
    git -C "$repo" cat-file -e "$OLD_COMMIT^{commit}" 2> /dev/null \
      || { WHY="no program of $OLD_COMMIT: name it in M2_OLD_PROGRAM, or run from a git repository that holds that commit (M2_REPO)"; return 1; }
    if [ ! -f "$dir/.unpacked" ]; then
      rm -rf "$dir/src" && mkdir -p "$dir/src" && git -C "$repo" archive "$OLD_COMMIT" | tar -x -C "$dir/src" && touch "$dir/.unpacked" \
        || { WHY="the tree of $OLD_COMMIT was not unpacked into $dir"; return 1; }
    fi
    ( cd "$dir/src" && PATH=$HOME/.cargo/bin:$PATH && export CARGO_TARGET_DIR=$dir/target && cargo build -q -p host-node && cargo build -q -p host-home --bin oneiron ) > "$T/old.build" 2>&1 \
      || { WHY="the program of $OLD_COMMIT does not build: $(grep -m1 -E '^error' "$T/old.build" | cut -c1-200)"; return 1; }
    OLD=$dir/target/debug/oneiron
  fi
  [ -x "$OLD" ] || { WHY="no old program $OLD"; return 1; }
  cp "$OLD" "$T/old" || { WHY="the old program was not copied for this run"; return 1; }
  OLD=$T/old
}
# trial <out> <verb> <env words...>: trial.sh for this check's own vault; its exit in RC
RC=0
trial() { local out=$1 verb=$2; shift 2; ( env "$@" timeout 1800 bash "$HERE/trial.sh" "$verb" ) > "$out" 2> "$out.err"; RC=$?; }
last_of() { grep -E '^trial vault (green|red)' "$1" | tail -1 | cut -c1-400; }

# the kit's lines, as tools/m2/rehearse.sh reads them: line_after <words> (the line after the one that begins so), line_with
line_after() { grep -A1 -F -- "$1" "$T/kit" | sed -n 2p; }
line_with() { grep -F -- "$1" "$T/kit" | grep -v -F -- "ssh -o BatchMode" | head -1; }
# plain <text>: bash with nothing in its environment, as a harness that was given only the kit's lines
plain() { ( cd "$T/turn" && env -i PATH=/usr/bin:/bin ONEIRON_REPLY_VIEW=whole bash -c "$1" ); }

# session <when> <out> [<turn kept before>]: an MCP session of the lead, its server started from the printed config:
# tools/list holds talk's verbs (their names in <out>.talk), talk_read_room gives the room's turns (and that turn), a result
# is written by notes_create
session() {
  python3 -I - "$HERE" "$1" "$(line_after 'MCP config (Claude Code')" "$LEAD" "$ROOM" "${3:-}" > "$T/$2" 2> "$T/$2.err" <<'PY'
import json, sys
here, when, config, lead, room, before = sys.argv[1:]
sys.path.insert(0, here)
import mcp_client
from mcp_client import Red, Session
mcp_client.NEEDED = ["notes_list", "notes_create", "talk_read_room", "talk_turn_post", "talk_read_thread"]
c = json.loads(config)["mcpServers"]["oneiron"]
s = Session(["env", "-i", "PATH=/usr/bin:/bin", "ONEIRON_REPLY_VIEW=whole"] + [f"{k}={v}" for k, v in c.get("env", {}).items()] + [c["command"]] + c["args"], 60)
try:
    got = mcp_client.opened(s, "A")
    listed = s.send("tools/list")["result"]["tools"]
    got["talk"] = sorted(t["name"] for t in listed if t["name"].startswith("talk_"))
    done = lambda tool, args: s.done(tool, args, None, lead)   # no place named: the config's own
    turns, after = [], None
    while True:
        page = done("talk_read_room", {"room": room, "after": after, "rows": None})
        turns += [t["turn"] for t in page["turns"]]
        after = page.get("next_after")
        if not after:
            break
    if before and before not in turns:
        raise Red(f"talk_read_room gives {len(turns)} turn(s) of the room and not the turn {before[:12]} kept before the upgrade")
    got["turns"] = len(turns)
    got["result"] = done("notes_create", {"kind": "result", "title": f"Result: the walnut receipts ({when})", "text": f"measured {when} the upgrade: 40 receipts read",
                                          "tags": [], "about": [], "overrides": {"extraction": None, "level": None, "retention": None, "archive_after_days": None},
                                          "source": "Observed", "written_from": [], "origin": None})["note"]
    print(json.dumps({"ok": True, **got}))
except Red as e:
    print(json.dumps({"ok": False, "why": str(e)}))
except Exception as e:
    print(json.dumps({"ok": False, "why": f"{type(e).__name__}: {e}"}))
finally:
    s.close()
PY
  [ "$(jget "$T/$2" ok)" = true ] && { python3 -I -c 'import json, sys; print("\n".join(json.load(open(sys.argv[1]))["talk"]))' "$T/$2" > "$T/$2.talk"; return 0; }
  WHY="the lead's MCP session ($1 the upgrade), started from the printed MCP config: $(jget "$T/$2" why || first "$T/$2" "$T/$2.err") $( [ -s "$T/$2.err" ] && echo "(the server said: $(first "$T/$2.err"))")"; return 1
}

# lead_turn <before|after> [<turn kept before>]: one turn of the lead with the kit's printed lines alone; KEPT is the turn
# hook line 2 kept, RESULT_NOTE the result the MCP session wrote; step 7's own read finds that turn on A and reads it on B
KEPT=""; RESULT_NOTE=""
lead_turn() {
  local when=$1 four h1 h2
  rm -rf "$T/turn"; mkdir -p "$T/turn"
  four=$(line_with 'export ONEIRON_DOOR='); h1=$(line_with ' hook start --query '); h2=$(line_with ' hook end')
  [ -n "$four" ] && [ -n "$h1" ] && [ -n "$h2" ] || { WHY="the kit did not print the hooks' variables and the two hook lines: $(first "$T/kit")"; return 1; }
  plain "$four; TASK=$(printf '%q' "$TASK ($when)"); $h1" 2> "$T/h1.$when.err"
  local rc=$?
  [ "$rc" = 0 ] || { WHY="$when the upgrade, hook line 1 as printed gave exit $rc: $(first "$T/h1.$when.err")"; return 1; }
  ! grep -q . "$T/h1.$when.err" || { WHY="$when the upgrade, hook line 1 as printed said on its standard error: $(first "$T/h1.$when.err")"; return 1; }
  grep -q -F -- "$PLAN" "$T/turn/recall.txt" || { WHY="$when the upgrade, hook line 1 as printed did not recall the company's plan ${PLAN:0:12}: $(first "$T/turn/recall.txt")"; return 1; }
  session "$when" "s.$when" "${2:-}" || return 1
  RESULT_NOTE=$(jget "$T/s.$when" result)
  plain "$four; TASK=$(printf '%q' "$TASK ($when)"); RESULT=$(printf '%q' "the receipts are read ($when the upgrade)"); $h2" > "$T/h2.$when" 2> "$T/h2.$when.err"
  rc=$?
  [ "$rc" = 0 ] || { WHY="$when the upgrade, hook line 2 as printed gave exit $rc: $(first "$T/h2.$when.err" "$T/h2.$when")"; return 1; }
  ! grep -q . "$T/h2.$when.err" || { WHY="$when the upgrade, hook line 2 as printed said on its standard error: $(first "$T/h2.$when.err")"; return 1; }
  KEPT=$(sed -n 's/^kept turn \([0-9a-f]*\) in room .*/\1/p' "$T/h2.$when")
  [ -n "$KEPT" ] || { WHY="$when the upgrade, hook line 2 as printed kept no turn: $(first "$T/h2.$when")"; return 1; }
  turn_kept || { WHY="$when the upgrade, step 7's read: $WHY"; return 1; }
  [ "$TURN" = "$KEPT" ] && [ "$WROTE" = "result $RESULT_NOTE" ] \
    || { WHY="$when the upgrade, step 7's read does not find the turn ${KEPT:0:12} naming the result ${RESULT_NOTE:0:12}: it finds '${TURN:0:12}' naming '$WROTE'"; return 1; }
}
# both_turns <turn> <turn>: talk.read.room with the lead's key on A and on B gives both turns
both_turns() {
  local side t
  for side in a b; do
    room_of "$side" "$T/$side.room.all" || return 1
    for t in "$@"; do
      python3 -I -c 'import json, sys; sys.exit(0 if any(t["turn"] == sys.argv[2] for t in json.load(open(sys.argv[1]))) else 1)' "$T/$side.room.all" "$t" \
        || { WHY="talk.read.room on ${side^^} with the lead's key does not give the turn ${t:0:12}"; return 1; }
    done
  done
}
# no_change <what>: neither door names a pack changed (`status` at the Owner's side, each machine)
no_change() {
  local side st
  for side in a b; do
    if [ "$side" = a ]; then oa status; else ob status; fi > "$T/$side.st" 2> "$T/$side.st.err" || { WHY="$1: status at ${side^^}'s door: $(first "$T/$side.st.err")"; return 1; }
    st=$(python3 -I -c 'import json,sys; print(" ".join(c["pack"] + " " + c["in_force"] + " -> " + c["linked"] for c in json.load(open(sys.argv[1])).get("packs_changed") or []))' "$T/$side.st" 2>&1)
    [ -z "$st" ] || { WHY="$1: ${side^^}'s door names a pack changed: $st"; return 1; }
  done
}

check() {
  [ -n "$M1_HOST_B" ] || { WHY="no second machine: M1_HOST_B is not set (nor in $M1_CONF_FILE)"; return 1; }
  local home; home=$("${M1_SSH[@]}" "$M1_HOST_B" 'echo $HOME' 2> "$T/ssh.err") && [ -n "$home" ] || { WHY="ssh to $M1_HOST_B failed: $(first "$T/ssh.err")"; return 1; }
  DB=$home/$REL
  units_gone   # what an earlier run of this check left
  old_program || return 1
  local oldsha newc; oldsha=$(sha "$OLD")
  newc=${M1_COMMIT:-$(git -C "$ROOT" rev-parse --short=10 HEAD 2>/dev/null || echo this-tree)}
  # ---- 1. the vault on the old program, a company attached by the kit itself
  trial "$T/start" start M2_PROGRAM="$OLD" M1_COMMIT="$OLD_COMMIT"
  grep -q '^trial vault green' "$T/start" || { WHY="trial.sh start of the check's own vault on the program of $OLD_COMMIT: $(last_of "$T/start") $(first "$T/start.err")"; return 1; }
  [ "$(runs a)" = "$oldsha" ] && [ "$(runs b)" = "$oldsha" ] || { WHY="after the start the units do not both run the program of $OLD_COMMIT"; return 1; }
  ( M1_HOST_B=$M1_HOST_B timeout 900 bash "$HERE/attach.sh" "$NAME" ) > "$T/attach" 2> "$T/attach.err"
  grep -q '^attach green' "$T/attach" || { WHY="tools/m2/attach.sh $NAME on the program of $OLD_COMMIT: $(grep -E '^attach (green|red)' "$T/attach" | cut -c1-300) $(first "$T/attach.err")"; return 1; }
  trial_vault && attached "$NAME" || return 1
  cp "$FA/attach-$NAME.txt" "$T/kit" || { WHY="the kit's lines were not kept beside the vault"; return 1; }
  ! grep -q -F -- "$DOOR_A" "$T/kit" || { WHY="the lines the kit hands the company name the Owner's side of the door"; return 1; }
  no_change "on the program of $OLD_COMMIT" || return 1
  ask "notes.create of the company's plan by the Owner on A" "$T/plan" oa call notes.create --place "$COMPANY" "$M2_PLAN" || return 1
  PLAN=$(unwrap < "$T/plan" > "$T/plan.json" && jget "$T/plan.json" note) && [ -n "$PLAN" ] || { WHY="notes.create of the plan answered no note: $(first "$T/plan")"; return 1; }
  passed "the check's own vault stands on A and B ($M1_HOST_B) on the program of $OLD_COMMIT (sha256 ${oldsha:0:12}), no pack changed; the company $NAME attached by tools/m2/attach.sh (lead ${LEAD:0:12}, room ${ROOM:0:12})"
  # ---- 2. before: a turn of the lead with the printed lines
  lead_turn before || return 1
  local before=$KEPT; cp "$T/s.before.talk" "$T/talk.before"
  passed "before the upgrade: hook line 1 recalled, the lead's MCP session listed $(wc -l < "$T/talk.before") talk tools and read the room, wrote the result ${RESULT_NOTE:0:12}, hook line 2 kept the turn ${before:0:12}; step 7's read found it on A and read it on B"
  # ---- 3. the upgrade as the landing runs it
  sleep 1
  if [ -n "$NEW" ]; then trial "$T/up" upgrade M2_PROGRAM="$NEW" M1_COMMIT="$newc"; else trial "$T/up" upgrade M1_COMMIT="$newc"; fi
  [ "$RC" = 0 ] && grep -q '^trial vault green' "$T/up" || { WHY="trial.sh upgrade to this tree (commit $newc) did not end green (exit $RC): $(last_of "$T/up") $(first "$T/up.err")"; return 1; }
  local acc n linked newsha; acc=$(grep '^trial vault accepted: ' "$T/up"); n=$(grep -c '^trial vault accepted: ' "$T/up")
  [ "$n" = 1 ] && [[ "$acc" == "trial vault accepted: talk 0.3.0 -> "* ]] \
    || { WHY="the upgrade did not take the Owner's accept-upgrade once, for talk 0.3.0: it says $n time(s): $(echo "$acc" | tr '\n' ';' | cut -c1-300)"; return 1; }
  linked=${acc#trial vault accepted: talk 0.3.0 -> }; linked=${linked%%;*}
  [ -n "$linked" ] && [ "$linked" != 0.3.0 ] || { WHY="the accept names no new version of talk: $acc"; return 1; }
  grep '^trial vault green' "$T/up" | grep -q "the Owner's accept-upgrade taken for: talk;" \
    || { WHY="the upgrade's green line does not name the Owner's accept-upgrade taken for talk alone: $(last_of "$T/up")"; return 1; }
  passed "trial.sh upgrade from this tree (commit $newc), as the landing runs it: green, the Owner's accept-upgrade taken ONCE, \"${acc#trial vault }\""
  # ---- 4. after: the new program on both, no pack changed, the lead's turn again with the same printed lines
  newsha=$(runs a); [ -n "$newsha" ] && [ "$newsha" != "$oldsha" ] && [ "$(runs b)" = "$newsha" ] \
    || { WHY="after the upgrade the units do not both run one new program (A ${newsha:0:12}, B $(runs b | cut -c1-12))"; return 1; }
  no_change "after the upgrade" || return 1
  lead_turn after "$before" || return 1
  local after=$KEPT missing
  missing=$(comm -23 "$T/talk.before" "$T/s.after.talk" | tr '\n' ' ')
  [ -z "$missing" ] || { WHY="after the upgrade the lead's MCP tools no longer list $missing"; return 1; }
  both_turns "$before" "$after" || { WHY="after the upgrade: $WHY"; return 1; }
  passed "after the upgrade (both units on sha256 ${newsha:0:12}, no pack changed at either door): hook line 1 answered with nothing on its standard error, the lead's MCP session listed $(wc -l < "$T/s.after.talk") talk tools (all $(wc -l < "$T/talk.before") of before) and talk_read_room gave the turn ${before:0:12} kept before, wrote the result ${RESULT_NOTE:0:12}, hook line 2 kept the turn ${after:0:12}; step 7's read found it on A and read it on B; talk.read.room with the lead's key gives both turns on A and on B"
  SAID=("$OLD_COMMIT" "${oldsha:0:12}" "$newc" "${newsha:0:12}" "$linked" "$(wc -l < "$T/s.after.talk")")
}

ends() {
  units_gone
  local side s
  for side in a b; do
    [ "$side" = a ] || [ -n "$DB" ] || continue
    s=$(on "$side" "systemctl --user is-active $UNIT.service $UNIT-path.service" 2>/dev/null | tr '\n' ' ')
    case "$s" in *" active"*|active*) WHY="${WHY:+$WHY; }the check's own units on ${side^^} are not stopped: $s"; return 1 ;; esac
  done
}
if check; then ok=1; else ok=0; fi
ends || ok=0
if [ "$ok" = 1 ]; then echo "upgrade_old_vault_taken: green (in its own vault on A and B ($M1_HOST_B): started on the program of ${SAID[0]} (sha256 ${SAID[1]}, talk 0.3.0 in force) with a company attached by tools/m2/attach.sh, whose lead kept a turn with the kit's printed lines; trial.sh upgrade from this tree (commit ${SAID[2]}, sha256 ${SAID[3]}) as the landing runs it was taken in ONE act of the Owner, talk 0.3.0 -> ${SAID[4]}; then the lead's hook start and hook end answered with the same lines, its MCP tools list ${SAID[5]} talk verbs again, and talk.read.room with its key gives the room's turns of before and after on A and on B; its own units stopped)"; exit 0
else echo "upgrade_old_vault_taken: red (${WHY:-no answer})"; exit 1; fi
