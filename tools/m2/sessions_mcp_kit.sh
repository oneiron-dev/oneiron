#!/usr/bin/env bash
# sessions_mcp_kit.sh: TWO HARNESS SESSIONS UNDER ONE SEAT KEY, BOTH WRITING THROUGH THE KIT'S ACTUAL MCP CONFIG, EACH
# END BOOKS ITS OWN NOTE (batch read of the team, third read; TEAM-06 through the kit, not a hand-set session).
#   [M1_PROGRAM=<oneiron>] bash tools/m2/sessions_mcp_kit.sh [--keep]
# attach.sh renders the harness's MCP config with ONEIRON_DOOR, ONEIRON_PLACE and ONEIRON_REPLY_BUDGET only; it has no
# ONEIRON_SESSION, and a harness starts its MCP server from that config in a clean environment. This check takes the
# config line attach.sh actually prints, starts the server twice from it (alpha and beta, one session each), and writes
# one note through each. Both sessions also bracket their turn with the hooks (hook start/end carry the harness's
# session id, so each turn is bound to alpha or beta). Expected: alpha's Complete turn names alpha's note alone, beta's
# names beta's alone (docs/ops/attach.md: `wrote:` names the notes the person wrote since that start, never another
# session's). Observed when the server has no session: neither write is noted, so the first end books both notes.
# Its own scratch vault and host on this machine (tools/m1/lib.sh; tools/m2/seat.sh); no trial, lane or standing vault,
# no model, no B. --keep leaves the vault's folder. Exit 0 green, 1 red, 2 usage.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
# shellcheck source=../m1/lib.sh
. "$ROOT/tools/m1/lib.sh"
# shellcheck source=seat.sh
. "$HERE/seat.sh"
# shellcheck source=attach.sh
. "$HERE/attach.sh"
while [ $# -gt 0 ]; do
  case "$1" in
    --keep) M1_KEEP=1; shift ;;
    *) sed -n '2,${/^#/!q;p}' "$0"; exit 2 ;;
  esac
done
exec < /dev/null
m1_config
M1_HOST_B=""
M1_PROGRAM=${M1_PROGRAM:-}
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
T=$(mktemp -d /tmp/m2-sessions-mcp-kit.XXXXXX)
trap m1_cleanup EXIT

M2_INVITE='{"kind":"Agent","label":"lead","lasts":86400000,"by_link":false,"asks_account":false}'
M2_ACCEPT='{"invitation":"@INVITATION@"}'
M2_ROLE='{"holder":{"kind":"Person","id":"@PERSON@"},"role":"member","reach":"Vault"}'
M2_NAME_AGENT='{"agent":"@PERSON@","machine":"@MACHINE@","moved_from":null}'
M2_ADD='{"room":"@ROOM@","who":"@PERSON@","history":"Full","role":null}'
SEAT=""; KA=""; KB=""; ROOM=""; CFG=""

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

as_sess() { local s=$1; shift; ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$T/a.seat" ONEIRON_AS="$KA" ONEIRON_PLACE="$PLACE" ONEIRON_ROOM="$ROOM" ONEIRON_SESSION="$s" timeout "${M1_CALL_SECS:-60}" "$M1_PROGRAM" --as "$KA" "$@" ); }

make_seat() {
  ask "people.invite of an agent" "$T/inv" oa call people.invite "$M2_INVITE" || return 1
  local inv; inv=$(jget "$T/inv" invitation) || { WHY="people.invite answered no invitation: $(first "$T/inv")"; return 1; }
  SEAT=$(jget "$T/inv" person) || { WHY="people.invite answered no person: $(first "$T/inv")"; return 1; }
  ask "people.accept of the agent's invitation" "$T/acc" oa call people.accept "$(fill "$M2_ACCEPT" INVITATION "$inv")" || return 1
  [ "$(jget "$T/acc" answer)" = done ] || { WHY="people.accept did not answer done: $(first "$T/acc")"; return 1; }
  ask "grant.give_role of member to the person" "$T/role" oa call grant.give_role "$(fill "$M2_ROLE" PERSON "$SEAT")" || return 1
  [ "$(jget "$T/role" answer)" = done ] || { WHY="grant.give_role did not answer done: $(first "$T/role")"; return 1; }
  ask "machine.name_agent of the person for this machine" "$T/named" oa call machine.name_agent "$(fill "$M2_NAME_AGENT" PERSON "$SEAT" MACHINE "$A_MACHINE")" || return 1
  [ "$(jget "$T/named" answer)" = done ] || { WHY="machine.name_agent did not answer done: $(first "$T/named")"; return 1; }
  KA=$T/lead
  ask "\`key new <folder> --person <person>\`" "$T/key" oa key new "$KA" --person "$SEAT" || return 1
  KB=$T/lead-copy
  cp -a "$KA" "$KB" || { WHY="the key folder's copy was not made"; return 1; }
  local enrol; enrol=$(jget "$T/key" args_raw) || { WHY="\`key new --person\` printed no args_raw: $(first "$T/key")"; return 1; }
  local call; call="m2-sessions-mcp-kit-enrol-$(basename "$T")"
  oa call people.enrol_key --call "$call" --args-raw "$enrol" > "$T/a.enrol" 2> "$T/a.enrol.err" \
    || { WHY="people.enrol_key of the person's key was refused: $(first "$T/a.enrol.err" "$T/a.enrol")"; return 1; }
  case "$(jget "$T/a.enrol" answer)" in
    done) ;;
    held) owners_confirm "$call" "$enrol" || return 1 ;;
    *) WHY="people.enrol_key answered neither done nor held: $(first "$T/a.enrol")"; return 1 ;;
  esac
  ask "scope.make_room at the vault's place" "$T/rm" oa call scope.make_room --place "$PLACE" "$M1_MAKE_ROOM" || return 1
  ROOM=$(room_made "$T/rm") || { WHY="scope.make_room did not answer done with a room: $(first "$T/rm")"; return 1; }
  ask "scope.add_to_room of the person" "$T/add" oa call scope.add_to_room --place "$PLACE" "$(fill "$M2_ADD" ROOM "$ROOM" PERSON "$SEAT")" || return 1
  [ "$(jget "$T/add" answer)" = done ] || { WHY="scope.add_to_room did not answer done: $(first "$T/add")"; return 1; }
  passed "the seat ${SEAT:0:12}: a key folder and its copy, a room at the vault's place ${PLACE:0:12}"
}

# the config attach.sh actually prints: the same function, the same variables, no vault read
generated_config() {
  PA=$M1_PROGRAM; KA=$KA; KB=$KB; SEAT_A=$T/a.seat; COMPANY=$PLACE; ROOM=$ROOM; LEAD=$SEAT; OWNER=owner
  A_VAULT=scratch; DOOR_A=$T/a.keys/door; HARNESS=claude-code; M1_HOST_B="this machine"
  kit probe > "$T/kit" 2> "$T/kit.err" || { WHY="the kit did not print: $(first "$T/kit.err")"; return 1; }
  CFG=$(awk 'f{print;exit} /^MCP config \(Claude Code/{f=1}' "$T/kit")
  [ -n "$CFG" ] || { WHY="the kit printed no MCP config line: $(first "$T/kit")"; return 1; }
  python3 -I -c 'import json,sys; c=json.loads(sys.argv[1])["mcpServers"]["oneiron"]; print(json.dumps(c["env"],sort_keys=True))' "$CFG" > "$T/kit.env" \
    || { WHY="the kit's MCP config is no JSON: $(printf %s "$CFG" | head -c 300)"; return 1; }
  grep -q 'ONEIRON_SESSION' "$T/kit.env" \
    || passed "the kit's generated MCP config has no ONEIRON_SESSION (the server learns no harness session): $(cat "$T/kit.env")"
}

mcp_note() { # <alpha|beta> <title> <text> <out>
  python3 -I "$HERE/sessions_mcp_kit.py" --config "$CFG" --person "$SEAT" --title "$2" --text "$3" --out "$4" > "$T/$1.mcp" 2> "$T/$1.mcp.err" \
    || { WHY="the MCP notes.create through the kit's config as $1 was not done: $(first "$T/$1.mcp.err" "$T/$1.mcp")"; return 1; }
  jget "$4" note
}

hook_start() { as_sess "$1" hook start --query "$2" --place "$PLACE" --room "$ROOM" > "$T/$1.start" 2> "$T/$1.start.err"; [ ! -s "$T/$1.start.err" ] || { WHY="hook start of $1 said: $(first "$T/$1.start.err")"; return 1; }; }
hook_end() {
  printf 'asked: %s\ndone and said: %s\n' "$2" "$3" | as_sess "$1" hook end --place "$PLACE" --room "$ROOM" > "$T/$1.end" 2> "$T/$1.end.err"
  [ ! -s "$T/$1.end.err" ] || { WHY="hook end of $1 said: $(first "$T/$1.end.err")"; return 1; }
  KEPT=$(sed -n 's/^kept turn \([^ ]*\) in room .*/\1/p' "$T/$1.end" | head -1)
  [ -n "$KEPT" ] || { WHY="hook end of $1 printed no 'kept turn <id> in room': $(first "$T/$1.end")"; return 1; }
}

wrote_of() { python3 -I -c '
import json, re, sys
d = json.load(open(sys.argv[1]))
if d.get("answer") != "done": sys.exit(2)
for t in (d.get("output") or {}).get("turns", []):
    if t.get("turn") != sys.argv[2]: continue
    text = "".join((m.get("text") or "") for m in t.get("messages") or [])
    m = re.search(r"(?:^|\n)wrote: (.*)$", text)
    if not m: print(""); sys.exit(0)
    print(" ".join(w.split(" ")[-1] for w in m.group(1).split(", ")))
    sys.exit(0)
sys.exit(3)' "$@" 2>/dev/null; }

check() {
  build || return 1
  need_a && need_pack notes && need_pack talk || return 1
  make_seat || return 1
  generated_config || return 1
  local ask_a="read page 3 of the receipt scan" ask_b="compare the totals of page 4"
  hook_start alpha "$ask_a" || return 1
  local na; na=$(mcp_note alpha "Alpha's page" "alpha wrote this through the kit's MCP server" "$T/na") || return 1
  hook_start beta "$ask_b" || return 1
  local nb; nb=$(mcp_note beta "Beta's page" "beta wrote this through the kit's MCP server" "$T/nb") || return 1
  hook_end beta "$ask_b" "beta compared the totals" || return 1; local kept_b=$KEPT
  hook_end alpha "$ask_a" "alpha read page 3" || return 1; local kept_a=$KEPT
  oa call talk.read.room --place "$PLACE" "{\"room\":\"$ROOM\",\"after\":null,\"rows\":null}" > "$T/room" 2> "$T/room.err" \
    || { WHY="the room was refused: $(first "$T/room.err" "$T/room")"; return 1; }
  local wa wb; wa=$(wrote_of "$T/room" "$kept_a") || return 1; wb=$(wrote_of "$T/room" "$kept_b") || return 1
  passed "alpha's turn ${kept_a:0:12}: wrote '${wa:-none}' (its note ${na:0:12}); beta's turn ${kept_b:0:12}: wrote '${wb:-none}' (its note ${nb:0:12})"
  [ "$wa" = "$na" ] || { WHY="alpha's turn names 'wrote: ${wa:-none}', not its own note ${na:0:12} alone: the earlier session's end books both sessions' MCP notes when the kit's config carries no session (beta's ${nb:0:12} is in alpha's line)"; return 1; }
  [ "$wb" = "$nb" ] || { WHY="beta's turn names 'wrote: ${wb:-none}', not its own note ${nb:0:12} alone: neither MCP write is noted under its session"; return 1; }
  WHY="two sessions under one seat key wrote through the kit's generated MCP config; each Complete turn names its own note alone"
}

WHY=""
if check; then echo "sessions_mcp_kit: green ($WHY)"; exit 0; else echo "sessions_mcp_kit: red (${WHY:-no answer})"; exit 1; fi
