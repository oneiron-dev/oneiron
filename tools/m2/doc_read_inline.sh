#!/usr/bin/env bash
# doc_read_inline.sh: A LONG DOCUMENT READS BACK INLINE THROUGH THE SEAT'S SERVER (row hole-doc-read-inline; ja-ocr's lead,
# its line of 12:45: memory_read_document_at of its plan spilled to a file outside its directory when the plan grew from
# 8,251 to 9,296 characters, and the tool had no slice). Host A is the machine it runs on; host B is reached by ssh at
# M1_HOST_B (unset: a second host on this machine, and the check stays red), as in tools/m1.
#   [M1_PROGRAM=<oneiron>] [M1_HOST_B=<ssh name>] bash tools/m2/doc_read_inline.sh [--keep]
# With no M1_PROGRAM, the program of this tree is built as tools/m2/idle.sh builds it. Its OWN vault on A and on B
# (tools/m1/lib.sh), each host started with the seats' side of the door (tools/m2/seat.sh); it touches no trial vault and
# no vault of the lane. The Owner registers the kind plan at the company's place and makes a lead (an agent whose role
# member reaches that place, its own key, its machine named on A and B). Through the lead's MCP server
# (tools/m2/doc_read_inline_client.py), holding only its key folder, the seats' door and the place, with the default
# config (no reply budget set: the server's own): first the cause is measured with the budget off (plans of 8,251 and
# 9,296 characters read whole: the bytes of the reply's text, of its structured copy and of its whole line); then a
# document of 12,000 characters with multi-byte text is written on A and read whole: no answer's line is over 8000
# bytes and the parts joined are the whole; slices of 3,000 by offset joined are the whole; tail 500 is its last 500
# characters; after an edit, a slice at the older pin reads that revision. The same reads from B. One line:
# "doc_read_inline: green (...)" or "doc_read_inline: red (<the first answer not expected>)"; lines "passed: ..." come
# before it. --keep leaves both hosts' folders. Exit 0 green, 1 red, 2 usage.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
# shellcheck source=../m1/lib.sh
. "$ROOT/tools/m1/lib.sh"
# shellcheck source=seat.sh
. "$HERE/seat.sh"
while [ $# -gt 0 ]; do
  case "$1" in
    --keep) M1_KEEP=1; shift ;;
    *) sed -n '2,${/^#/!q;p}' "$0"; exit 2 ;;
  esac
done
# No input of its own: each ssh to B would read the caller's standard input.
exec < /dev/null
m1_config
M1_PROGRAM=${M1_PROGRAM:-}
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
T=$(mktemp -d /tmp/m2-doc-read-inline.XXXXXX)
trap m1_cleanup EXIT

M2_INVITE='{"kind":"Agent","label":"lead","lasts":86400000,"by_link":false,"asks_account":false}'
M2_ACCEPT='{"invitation":"@INVITATION@"}'
M2_ROLE='{"holder":{"kind":"Person","id":"@PERSON@"},"role":"member","reach":{"At":@PLACE@}}'
M2_NAME_AGENT='{"agent":"@PERSON@","machine":"@MACHINE@","moved_from":null}'
M2_KIND='{"kind":"plan","name":"Plan","extraction":"allowed","level":"vault","retention":"durable","archive_after_days":null}'
LEAD=""; KA=""; KB=""; COMPANY=""

# build: M1_PROGRAM, the program of this tree (as tools/m2/idle.sh builds it), when none is named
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

# make_lead: the Owner's acts at A's door, as step 5 makes its lead; the key folder copied to B
make_lead() {
  ask "people.invite of an agent on A" "$T/inv" oa call people.invite "$M2_INVITE" || return 1
  local inv; inv=$(unwrap < "$T/inv" > "$T/inv.json" && jget "$T/inv.json" invitation) || { WHY="people.invite on A answered no invitation: $(first "$T/inv")"; return 1; }
  LEAD=$(jget "$T/inv.json" person) || { WHY="people.invite on A answered no person: $(first "$T/inv")"; return 1; }
  ask "people.accept of the agent's invitation on A" "$T/acc" oa call people.accept "$(fill "$M2_ACCEPT" INVITATION "$inv")" || return 1
  ask "grant.give_role of member at the company's place to the lead on A" "$T/role" oa call grant.give_role "$(fill "$M2_ROLE" PERSON "$LEAD" PLACE "$COMPANY")" || return 1
  [ "$(jget "$T/role" answer)" = done ] || { WHY="grant.give_role of member at the company's place to the lead on A did not answer done: $(first "$T/role")"; return 1; }
  local m; for m in "$A_MACHINE" "$B_MACHINE"; do
    ask "machine.name_agent of the lead for machine ${m:0:12} on A" "$T/named.$m" oa call machine.name_agent "$(fill "$M2_NAME_AGENT" PERSON "$LEAD" MACHINE "$m")" || return 1
  done
  KA=$T/lead
  ask "\`key new <folder> --person <lead>\` on A" "$T/key" oa key new "$KA" --person "$LEAD" || return 1
  local enrol; enrol=$(jget "$T/key" args_raw) || { WHY="\`key new --person\` on A printed no args_raw: $(first "$T/key")"; return 1; }
  local call; call="m2-doc-read-inline-enrol-$(basename "$T")"
  oa call people.enrol_key --call "$call" --args-raw "$enrol" > "$T/a.enrol" 2> "$T/a.enrol.err" \
    || { WHY="people.enrol_key of the lead's key on A was refused: $(first "$T/a.enrol.err" "$T/a.enrol")"; return 1; }
  case "$(jget "$T/a.enrol" answer)" in
    done) ;;
    held) owners_confirm "$call" "$enrol" || return 1 ;;
    *) WHY="people.enrol_key of the lead's key on A answered neither done nor held: $(first "$T/a.enrol")"; return 1 ;;
  esac
  KB=$TB/lead
  if [ -n "$M1_HOST_B" ]; then
    scp -q -r -o BatchMode=yes "$KA" "$M1_HOST_B:$KB" 2> "$T/kb.err" || { WHY="the lead's key folder does not copy to B: $(first "$T/kb.err")"; return 1; }
  else cp -a "$KA" "$KB"; fi
}

# server_on <a|b> [budget]: the lead's MCP server as a harness starts it, holding only its key folder, the seats' door and
# the place; its reply budget the server's default (the lead's own config sets none), or the one given (0: off)
server_on() {
  local env_b=""; [ -n "${2:-}" ] && env_b="ONEIRON_REPLY_BUDGET=$2"
  if [ "$1" = a ]; then SRV=(env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$T/a.seat" ${env_b:+"$env_b"} "$M1_PROGRAM" --as "$KA" mcp --place "$COMPANY"); return; fi
  local inner; inner="cd $TB && exec env -i PATH=/usr/bin:/bin ONEIRON_DOOR=$TB/b.seat $env_b $TB/o --as $KB mcp --place $(printf '%q' "$COMPANY")"
  if [ -n "$M1_HOST_B" ]; then SRV=("${M1_SSH[@]}" "$M1_HOST_B" "$inner"); else SRV=(bash -c "$inner"); fi
}
# said <file> <key>...: a field of the client's one JSON line (a string bare, anything else as JSON)
said() { python3 -I -c '
import json, sys
d = json.load(open(sys.argv[1]))
for k in sys.argv[2:]: d = d.get(k, "") if isinstance(d, dict) else ""
print(d if isinstance(d, str) else json.dumps(d, sort_keys=True, ensure_ascii=False))' "$@" 2>/dev/null; }
# lead_on <a|b> <out name> <write|read> [--budget <n>] [client flags...]: one turn of the lead over MCP on that machine
lead_on() {
  local side=$1 out=$T/$2 do=$3 why budget=""; shift 3
  if [ "${1:-}" = --budget ]; then budget=$2; shift 2; fi
  local -a SRV; server_on "$side" "$budget"
  python3 -I "$HERE/doc_read_inline_client.py" --do "$do" --place "$COMPANY" --person "$LEAD" "$@" -- "${SRV[@]}" > "$out" 2> "$out.err"
  [ "$(said "$out" ok)" = true ] && return 0
  why=$(said "$out" why)
  WHY="over MCP on ${side^^} as the lead ($do): ${why:-the client printed no answer: $(first "$out")}${why:+$( [ -s "$out.err" ] && echo " (the server said: $(first "$out.err"))")}"; return 1
}

doc_read_inline() {
  build || return 1
  need_a && need_pack notes && need_b || return 1
  own_key_only a || return 1
  ask "\`id\` on A (the company's own place)" "$T/company" oa id || return 1
  COMPANY=$(head -1 "$T/company"); [ -n "$COMPANY" ] || { WHY="\`id\` on A drew no place for the company"; return 1; }
  ask "notes.kind.register of the kind plan at the company's place on A" "$T/kind" oa call notes.kind.register --place "$COMPANY" "$M2_KIND" || return 1
  [ "$(jget "$T/kind" answer)" = done ] || { WHY="notes.kind.register of the kind plan did not answer done: $(first "$T/kind")"; return 1; }
  make_lead || return 1
  lead_on a m write --budget 0 --measure || return 1
  local measured; measured=$(said "$T/m" said)
  passed "THE CAUSE, measured with the budget off: $measured"
  lead_on a w write || return 1
  local note pin new_pin; note=$(said "$T/w" note); pin=$(said "$T/w" pin); new_pin=$(said "$T/w" new_pin)
  passed "over MCP on A with the default config: a document of $(said "$T/w" doc) [chars, bytes] read whole in parts, each line within 8000 bytes (the widest $(said "$T/w" widest)), joined the whole; $(said "$T/w" slices) slices of 3000 joined the whole; tail 500 its last 500; a slice at the older pin read that revision"
  lead_on b r read --note "$note" --pin "$pin" --new-pin "$new_pin" || return 1
  passed "over MCP on B: the same reads, each line within 8000 bytes (the widest $(said "$T/r" widest)), whole, slices, tail and the older pin"
  if [ -z "$M1_HOST_B" ]; then
    WHY="all of it held on two hosts ON THIS MACHINE; no second machine: M1_HOST_B is not set (nor in $M1_CONF_FILE)"; return 1
  fi
  WHY="through the lead's MCP server with the default config, a document of 12,000 characters with multi-byte text read whole on A and on B came in parts, no line over 8000 bytes (the widest $(said "$T/w" widest) on A, $(said "$T/r" widest) on B), joined the whole; slices of 3,000 by offset joined the whole; tail 500 was its last 500 characters; a slice at the older pin read that revision; the cause, budget off: $measured; B is $M1_HOST_B"
}

WHY=""
if doc_read_inline; then echo "doc_read_inline: green ($WHY)"; exit 0; else echo "doc_read_inline: red (${WHY:-no answer})"; exit 1; fi
