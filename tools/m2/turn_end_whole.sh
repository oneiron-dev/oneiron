#!/usr/bin/env bash
# turn_end_whole.sh: A KEPT TURN HOLDS THE WHOLE END OF A LONG TASK (row turn-end-whole; M2-02 of the batch read of M2: a
# turn marked Complete dropped the end of a long task even when hook end was given the original, because the start kept
# the ask cut at 2000 characters and the end matched that cut text and left the rest out). Host A is the machine it runs
# on; host B is reached by ssh at M1_HOST_B (unset: a second host on this machine, and the check stays red), as in tools/m1.
#   [M1_PROGRAM=<oneiron>] [M1_HOST_B=<ssh name>] bash tools/m2/turn_end_whole.sh [--keep]
# With no M1_PROGRAM, the program of this tree is built as tools/m2/idle.sh builds it. Its OWN vault on A and on B
# (tools/m1/lib.sh), each host started with the seats' side of the door (tools/m2/seat.sh); it touches no trial vault and
# no vault of the lane. The Owner makes a seat at a place of its own (an agent, the role member there, its own key, its
# machine named on A and B) and a room there with the seat in it. For each size, 2 kB, 70 kB and 400 kB, as the seat with
# its key folder and the seats' door alone on A: (loop) `hook start` handed a task on its standard input, then `hook end`
# handed the company loop's text `asked: <task>\ndone and said: <result>` of that size; (plain) `hook end` alone handed a
# text of that size. Each task, result and text has a marker of its own in its last line. Read back as the seat through
# its MCP server on A and on B (tools/m2/turn_end_whole_client.py), page by page inside the reply budget (each part of
# every reply within it, read on with reply_more): each turn is Complete and is, byte for byte, what hook end was handed
# (sha256), each marker once. One line: "turn_end_whole: green (...)" or "turn_end_whole: red (<the first answer not
# expected>)"; lines "passed: ..." come before it. --keep leaves both hosts' folders. Exit 0 green, 1 red, 2 usage.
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
T=$(mktemp -d /tmp/m2-turn-end-whole.XXXXXX)
trap m1_cleanup EXIT

M2_INVITE='{"kind":"Agent","label":"lead","lasts":86400000,"by_link":false,"asks_account":false}'
M2_ACCEPT='{"invitation":"@INVITATION@"}'
M2_ROLE='{"holder":{"kind":"Person","id":"@PERSON@"},"role":"member","reach":{"At":@PLACE@}}'
M2_NAME_AGENT='{"agent":"@PERSON@","machine":"@MACHINE@","moved_from":null}'
M2_ADD='{"room":"@ROOM@","who":"@PERSON@","history":"Full","role":null}'
# the seat's MCP server's reply budget, as the kit of tools/m2/attach.sh sets it
BUDGET=${M2_REPLY_BUDGET:-12000}
SIZES="2000 70000 400000"
LEAD=""; KA=""; KB=""; COMPANY=""; ROOM=""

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

# make_lead: the Owner's acts at A's door: the seat at the company's place, its machines named, its key enrolled and
# copied to B; a room at the place with the seat in it
make_lead() {
  ask "people.invite of an agent on A" "$T/inv" oa call people.invite "$M2_INVITE" || return 1
  local inv; inv=$(unwrap < "$T/inv" > "$T/inv.json" && jget "$T/inv.json" invitation) || { WHY="people.invite on A answered no invitation: $(first "$T/inv")"; return 1; }
  LEAD=$(jget "$T/inv.json" person) || { WHY="people.invite on A answered no person: $(first "$T/inv")"; return 1; }
  ask "people.accept of the agent's invitation on A" "$T/acc" oa call people.accept "$(fill "$M2_ACCEPT" INVITATION "$inv")" || return 1
  ask "grant.give_role of member at the company's place to the seat on A" "$T/role" oa call grant.give_role "$(fill "$M2_ROLE" PERSON "$LEAD" PLACE "$COMPANY")" || return 1
  [ "$(jget "$T/role" answer)" = done ] || { WHY="grant.give_role of member to the seat on A did not answer done: $(first "$T/role")"; return 1; }
  local m; for m in "$A_MACHINE" "$B_MACHINE"; do
    ask "machine.name_agent of the seat for machine ${m:0:12} on A" "$T/named.$m" oa call machine.name_agent "$(fill "$M2_NAME_AGENT" PERSON "$LEAD" MACHINE "$m")" || return 1
  done
  KA=$T/lead
  ask "\`key new <folder> --person <seat>\` on A" "$T/key" oa key new "$KA" --person "$LEAD" || return 1
  local enrol; enrol=$(jget "$T/key" args_raw) || { WHY="\`key new --person\` on A printed no args_raw: $(first "$T/key")"; return 1; }
  local call; call="m2-turn-end-whole-enrol-$(basename "$T")"
  oa call people.enrol_key --call "$call" --args-raw "$enrol" > "$T/a.enrol" 2> "$T/a.enrol.err" \
    || { WHY="people.enrol_key of the seat's key on A was refused: $(first "$T/a.enrol.err" "$T/a.enrol")"; return 1; }
  case "$(jget "$T/a.enrol" answer)" in
    done) ;;
    held) owners_confirm "$call" "$enrol" || return 1 ;;
    *) WHY="people.enrol_key of the seat's key on A answered neither done nor held: $(first "$T/a.enrol")"; return 1 ;;
  esac
  KB=$TB/lead
  if [ -n "$M1_HOST_B" ]; then
    scp -q -r -o BatchMode=yes "$KA" "$M1_HOST_B:$KB" 2> "$T/kb.err" || { WHY="the seat's key folder does not copy to B: $(first "$T/kb.err")"; return 1; }
  else cp -a "$KA" "$KB"; fi
  ask "scope.make_room at the company's place" "$T/rm" oa call scope.make_room --place "$COMPANY" "$M1_MAKE_ROOM" || return 1
  ROOM=$(room_made "$T/rm") || { WHY="scope.make_room did not answer done with a room: $(first "$T/rm")"; return 1; }
  ask "scope.add_to_room of the seat" "$T/add" oa call scope.add_to_room --place "$COMPANY" "$(fill "$M2_ADD" ROOM "$ROOM" PERSON "$LEAD")" || return 1
  [ "$(jget "$T/add" answer)" = done ] || { WHY="scope.add_to_room of the seat did not answer done: $(first "$T/add")"; return 1; }
  passed "the seat ${LEAD:0:12} at its own place: let in, the role member there, its machines named, its key enrolled and on B, in the room ${ROOM:0:12}"
}

# as_lead <args...>: the program, in a session that holds only the seat's key folder and the path of the seats' side
as_lead() { ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$T/a.seat" timeout "${M1_CALL_SECS:-120}" "$M1_PROGRAM" --as "$KA" "$@" ); }
# hook_end <name> <input file>: `hook end` as the seat handed the file; KEPT, the turn it says it kept
KEPT=""
hook_end() {
  as_lead hook end --place "$COMPANY" --room "$ROOM" < "$2" > "$T/$1.end" 2> "$T/$1.end.err"
  [ ! -s "$T/$1.end.err" ] || { WHY="hook end of $1 said: $(first "$T/$1.end.err")"; return 1; }
  KEPT=$(sed -n 's/^kept turn \([^ ]*\) in room .*/\1/p' "$T/$1.end" | head -1)
  [ -n "$KEPT" ] || { WHY="hook end of $1 printed no 'kept turn <id> in room': $(first "$T/$1.end")"; return 1; }
}

# texts <size>: the files of one size: task, result, the loop's input of exactly <size> bytes, and a plain text of it;
# lines with Japanese in them, the last line of each with its own marker
texts() {
  python3 -I - "$T" "$1" <<'PY'
import json, os, sys
d, size = sys.argv[1], int(sys.argv[2])
def text(n, marker):
    last = f"final requirement {marker}: preserve all page numbers"
    out, i, b = [], 0, 0
    while b < n:
        out.append(f"page {i}: 領収書の行を読み、each line kept with its confidence {'x' * (i % 7)}\n")
        b += len(out[-1].encode()); i += 1
    body = "".join(out).encode()[: max(0, n - len(last.encode()) - 1)]
    while True:
        try: body = body.decode(); break
        except UnicodeDecodeError: body = body[:-1]
    body = body + "y" * (n - len(last.encode()) - 1 - len(body.encode()))
    t = body + "\n" + last
    assert len(t.encode()) == n and not t[:1].isspace(), (n, len(t.encode()))
    return t
pre = f"m{size}-{os.path.basename(d)[-6:]}"
task_n = size // 2
task = text(task_n, f"TASK-{pre}")
result = text(size - task_n - len("asked: ") - len("\ndone and said: "), f"SAID-{pre}")
loop = "asked: " + task + "\ndone and said: " + result
plain = text(size, f"PLAIN-{pre}")
assert len(loop.encode()) == size
for name, t in (("task", task), ("result", result), ("loop", loop), ("plain", plain)):
    open(f"{d}/{size}.{name}", "w", encoding="utf-8").write(t)
print(json.dumps({"markers": [f"TASK-{pre}", f"SAID-{pre}", f"PLAIN-{pre}"]}))
PY
}

# server_on <a|b>: the seat's MCP server as a harness starts it, holding only its key folder, the seats' door and the place
server_on() {
  if [ "$1" = a ]; then SRV=(env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$T/a.seat" ONEIRON_REPLY_BUDGET="$BUDGET" "$M1_PROGRAM" --as "$KA" mcp --place "$COMPANY"); return; fi
  local inner; inner="cd $TB && exec env -i PATH=/usr/bin:/bin ONEIRON_DOOR=$TB/b.seat ONEIRON_REPLY_BUDGET=$BUDGET $TB/o --as $KB mcp --place $(printf '%q' "$COMPANY")"
  if [ -n "$M1_HOST_B" ]; then SRV=("${M1_SSH[@]}" "$M1_HOST_B" "$inner"); else SRV=(bash -c "$inner"); fi
}
said() { python3 -I -c 'import json, sys; d = json.load(open(sys.argv[1])); print(d.get(sys.argv[2], ""))' "$1" "$2" 2>/dev/null; }
# read_on <a|b>: the seat reads the room back over MCP on that machine
read_on() {
  local side=$1 out=$T/read.$1 why
  local -a SRV; server_on "$side"
  python3 -I "$HERE/turn_end_whole_client.py" --side "$side" --place "$COMPANY" --person "$LEAD" --room "$ROOM" --expect "$T/expect.json" --budget "$BUDGET" -- "${SRV[@]}" > "$out" 2> "$out.err"
  [ "$(said "$out" ok)" = True ] && return 0
  why=$(said "$out" why)
  WHY="read back over MCP on ${side^^} as the seat: ${why:-the client printed no answer: $(first "$out")}${why:+$( [ -s "$out.err" ] && echo " (the server said: $(first "$out.err"))")}"; return 1
}

turn_end_whole() {
  build || return 1
  need_a && need_pack notes && need_pack talk && need_b || return 1
  own_key_only a || return 1
  ask "\`id\` on A (the company's own place)" "$T/company" oa id || return 1
  COMPANY=$(head -1 "$T/company"); [ -n "$COMPANY" ] || { WHY="\`id\` on A drew no place for the company"; return 1; }
  make_lead || return 1
  local size markers entries=()
  for size in $SIZES; do
    markers=$(texts "$size") || { WHY="the texts of $size bytes were not made"; return 1; }
    # loop: the start handed the task on its standard input, the end the company loop's text
    as_lead hook start --place "$COMPANY" --room "$ROOM" < "$T/$size.task" > "$T/$size.start" 2> "$T/$size.start.err"
    [ ! -s "$T/$size.start.err" ] || { WHY="hook start of the task of $size bytes said: $(first "$T/$size.start.err")"; return 1; }
    hook_end "loop-$size" "$T/$size.loop" || return 1
    entries+=("$(python3 -I -c 'import json, sys; d, s, k, m = sys.argv[1:5]; print(json.dumps({"name": "loop " + s, "kind": "loop", "kept": k, "given": f"{d}/{s}.loop", "task": f"{d}/{s}.task", "result": f"{d}/{s}.result", "markers": json.loads(m)["markers"][:2]}))' "$T" "$size" "$KEPT" "$markers")")
    # plain: the end alone, handed the text
    hook_end "plain-$size" "$T/$size.plain" || return 1
    entries+=("$(python3 -I -c 'import json, sys; d, s, k, m = sys.argv[1:5]; print(json.dumps({"name": "plain " + s, "kind": "plain", "kept": k, "given": f"{d}/{s}.plain", "markers": json.loads(m)["markers"][2:]}))' "$T" "$size" "$KEPT" "$markers")")
  done
  printf '%s\n' "${entries[@]}" | python3 -I -c 'import json, sys; print(json.dumps([json.loads(l) for l in sys.stdin if l.strip()]))' > "$T/expect.json"
  passed "as the seat at the seats' door on A: for 2 kB, 70 kB and 400 kB a turn started with the task and ended with the loop's text, and a turn ended alone with a plain text; hook end said 'kept turn' for each"
  read_on a || return 1
  passed "over MCP on A as the seat: $(said "$T/read.a" line)"
  read_on b || return 1
  passed "over MCP on B as the seat: $(said "$T/read.b" line)"
  if [ -z "$M1_HOST_B" ]; then
    WHY="all of it held on two hosts ON THIS MACHINE; no second machine: M1_HOST_B is not set (nor in $M1_CONF_FILE)"; return 1
  fi
  WHY="turns of 2 kB, 70 kB and 400 kB, each with a marker in its last line, kept by hook end as the seat (a start then the loop's text, and the end alone), read back as the seat through its MCP server on A and on B ($M1_HOST_B) page by page within the reply budget of $BUDGET bytes: each turn Complete and byte for byte what hook end was handed (sha256), each marker once"
}

WHY=""
if turn_end_whole; then echo "turn_end_whole: green ($WHY)"; exit 0; else echo "turn_end_whole: red (${WHY:-no answer})"; exit 1; fi
