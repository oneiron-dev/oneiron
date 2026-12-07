#!/usr/bin/env bash
# doc_replace.sh: A SEAT REPLACES A DOCUMENT WHOLE IN ONE CALL AND READS ITS LENGTH IN EVERY REPLY (row hole-doc-replace;
# ja-ocr's lead, its line of 10:05: a plan rewritten with a `remove` it had to count kept about 860 characters of the old
# revision, in silence, and no read said the length). Host A is the machine it runs on; host B is reached by ssh at
# M1_HOST_B (unset: a second host on this machine, and the check stays red), as in tools/m1.
#   [M1_PROGRAM=<oneiron>] [M1_HOST_B=<ssh name>] bash tools/m2/doc_replace.sh [--keep]
# With no M1_PROGRAM, the program of this tree is built as tools/m2/idle.sh builds it. Its OWN vault on A and on B
# (tools/m1/lib.sh), each host started with the seats' side of the door (tools/m2/seat.sh); it touches no trial vault and
# no vault of the lane. The Owner registers the kind plan at the company's place and makes a lead as step 5 makes one (an
# agent whose role member reaches that place, its own key, its machine named on A and B). Then, through the lead's MCP
# server (tools/m2/doc_replace_client.py), holding only its key folder, the seats' door and the place: on A, tools/list
# shows memory_edit_document's replace form with its fields; a plan of 1100 characters is written, replaced whole by a
# text of 260 at the pin read and by one of 2400 at the pin that answered; then the old forms (an append, a splice in the
# middle, the whole text removed and inserted) give what they gave; after each edit the read at the pin it answered is
# the text byte for byte, and chars and bytes in the edit's and the read's replies are the text's own. On B every pin of
# A reads its text, and two more replaces (shorter, then longer) are made there and read; A reads B's pins. One line:
# "doc_replace: green (...)" or "doc_replace: red (<the first answer not expected>)"; lines "passed: ..." come before it.
# --keep leaves both hosts' folders. Exit 0 green, 1 red, 2 usage.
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
T=$(mktemp -d /tmp/m2-doc-replace.XXXXXX)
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
  local call; call="m2-doc-replace-enrol-$(basename "$T")"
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

# server_on <a|b>: the lead's MCP server as a harness starts it, holding only its key folder, the seats' door and the place
server_on() {
  if [ "$1" = a ]; then SRV=(env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$T/a.seat" "$M1_PROGRAM" --as "$KA" mcp --place "$COMPANY"); return; fi
  local inner; inner="cd $TB && exec env -i PATH=/usr/bin:/bin ONEIRON_DOOR=$TB/b.seat $TB/o --as $KB mcp --place $(printf '%q' "$COMPANY")"
  if [ -n "$M1_HOST_B" ]; then SRV=("${M1_SSH[@]}" "$M1_HOST_B" "$inner"); else SRV=(bash -c "$inner"); fi
}
# said <file> <key>...: a field of the client's one JSON line (a string bare, anything else as JSON)
said() { python3 -I -c '
import json, sys
d = json.load(open(sys.argv[1]))
for k in sys.argv[2:]: d = d.get(k, "") if isinstance(d, dict) else ""
print(d if isinstance(d, str) else json.dumps(d, sort_keys=True, ensure_ascii=False))' "$@" 2>/dev/null; }
# lead_on <a|b> <out name> <write|swap|read> [client flags...]: one turn of the lead over MCP on that machine
lead_on() {
  local side=$1 out=$T/$2 do=$3 why; shift 3
  local -a SRV; server_on "$side"
  python3 -I "$HERE/doc_replace_client.py" --do "$do" --place "$COMPANY" --person "$LEAD" "$@" -- "${SRV[@]}" > "$out" 2> "$out.err"
  [ "$(said "$out" ok)" = true ] && return 0
  why=$(said "$out" why)
  WHY="over MCP on ${side^^} as the lead ($do): ${why:-the client printed no answer: $(first "$out")}${why:+$( [ -s "$out.err" ] && echo " (the server said: $(first "$out.err"))")}"; return 1
}

doc_replace() {
  build || return 1
  need_a && need_pack notes && need_b || return 1
  own_key_only a || return 1
  ask "\`id\` on A (the company's own place)" "$T/company" oa id || return 1
  COMPANY=$(head -1 "$T/company"); [ -n "$COMPANY" ] || { WHY="\`id\` on A drew no place for the company"; return 1; }
  ask "notes.kind.register of the kind plan at the company's place on A" "$T/kind" oa call notes.kind.register --place "$COMPANY" "$M2_KIND" || return 1
  [ "$(jget "$T/kind" answer)" = done ] || { WHY="notes.kind.register of the kind plan did not answer done: $(first "$T/kind")"; return 1; }
  make_lead || return 1
  lead_on a w write || return 1
  local note pins lens; note=$(said "$T/w" note); pins=$(said "$T/w" pins); lens=$(said "$T/w" lengths)
  passed "over MCP on A the lead wrote the plan ${note:0:12} and replaced it whole, shorter and then longer, each read at its pin byte for byte with chars and bytes said in the edit's and the read's replies; the old forms gave what they gave (lengths [chars, bytes]: $lens)"
  lead_on b s swap --note "$note" --pins "$pins" || return 1
  local bpins; bpins=$(said "$T/s" pins)
  passed "over MCP on B every pin of A read its text, and B replaced the plan whole, shorter and then longer, each read at its pin"
  lead_on a r read --note "$note" --pins "$bpins" || return 1
  passed "over MCP on A both pins of B read their texts"
  if [ -z "$M1_HOST_B" ]; then
    WHY="all of it held on two hosts ON THIS MACHINE; no second machine: M1_HOST_B is not set (nor in $M1_CONF_FILE)"; return 1
  fi
  WHY="through the lead's MCP server the plan ${note:0:12} of 1100 characters was replaced whole by 260 and by 2400 on A, and by 180 and by 1900 on B; each read at the pin its edit answered was the new text byte for byte on A and on B, chars and bytes in each edit's and read's reply were the text's own, and the old forms (append, middle splice, the whole text removed and inserted) gave what they gave; B is $M1_HOST_B"
}

WHY=""
if doc_replace; then echo "doc_replace: green ($WHY)"; exit 0; else echo "doc_replace: red (${WHY:-no answer})"; exit 1; fi
