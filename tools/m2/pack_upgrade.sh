#!/usr/bin/env bash
# pack_upgrade.sh: A PACK WHOSE LINKED DECLARATION HAS CHANGED WAITS FOR THE OWNER'S ONE ACT (row pack-accept-upgrade).
# Host A is the machine it runs on; it needs no second host.
#   [M1_PROGRAM=<oneiron>] [M2_OLD_PROGRAM=<oneiron as before>] bash tools/m2/pack_upgrade.sh [--keep]
# With no M1_PROGRAM, the program of this tree is built as tools/m2/note_pin.sh builds it; with no M2_OLD_PROGRAM, the example
# oneiron_before_pages of hosts/home is built beside it: the same program with the Dreamer's declaration as it stood before it
# paged a long pass (dreamer 0.4.0, tools/m2/dreamer_before_pages.declaration.hex). It runs alone, in its own vault on A by
# tools/m1/lib.sh, prints lines "passed: ..." and then one line, and stops its host. It touches no trial vault.
# The OLD program makes the vault and installs the packs, the Dreamer among them; then this tree's program opens the vault:
# status names dreamer as changed, asking dreamer.pass and memory.read, its act pack.accept_upgrade, and a Dreamer pass over 65 rows (tools/m1/stand_in_model.py answers the model calls at once) is refused naming that act.
# A lead with its own key at the seats' side (tools/m2/seat.sh) is refused the act and changes nothing; the Owner's one `accept-upgrade dreamer` clears the name, the same pass then completes in pages, and every other pack
# keeps its catalogue row. One line: "pack upgrade: green (...)" or "pack upgrade: red (<the first answer not expected>)".
# --keep leaves the host's folder. Exit 0 green, 1 red, 2 usage.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
# shellcheck source=../m1/lib.sh
. "$HERE/../m1/lib.sh"
# shellcheck source=seat.sh
. "$HERE/seat.sh"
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
M2_OLD_PROGRAM=${M2_OLD_PROGRAM:-}
case "$M2_OLD_PROGRAM" in ""|/*) ;; *) M2_OLD_PROGRAM=$PWD/$M2_OLD_PROGRAM ;; esac
T=$(mktemp -d /tmp/m2-pack-upgrade.XXXXXX)
MODEL_PID=""
trap cleanup EXIT
cleanup() {
  if [ -n "$MODEL_PID" ]; then kill "$MODEL_PID" 2>/dev/null; wait "$MODEL_PID" 2>/dev/null; MODEL_PID=""; fi
  m1_cleanup
}
M2_INVITE='{"kind":"Agent","label":"lead","lasts":86400000,"by_link":false,"asks_account":false}'
M2_ACCEPT='{"invitation":"@INVITATION@"}'
M2_ROLE='{"holder":{"kind":"Person","id":"@PERSON@"},"role":"member","reach":{"At":@PLACE@}}'
M2_NAME_AGENT='{"agent":"@PERSON@","machine":"@MACHINE@","moved_from":null}'
LEAD=""; KA=""; PAGES=""; OTHERS=0
# build: M1_PROGRAM, the program of this tree (as tools/m2/note_pin.sh builds it), and M2_OLD_PROGRAM, the example
# oneiron_before_pages of the same package, when they are not named
build() {
  [ -z "$M1_PROGRAM" ] || [ -z "$M2_OLD_PROGRAM" ] || return 0
  local pkg="" bin=""
  read -r pkg bin < <(python3 -I -c 'import sys, tomllib; t = tomllib.load(open(sys.argv[1], "rb")); p = t["package"]["name"]; b = [x.get("name", p) for x in t.get("bin", [])]; print(p, b[0] if b else p)' "$ROOT/hosts/home/Cargo.toml" 2>/dev/null)
  [ -n "$pkg" ] || { WHY="no M1_PROGRAM, and this tree has no program of hosts/home to build"; return 1; }
  ( cd "$ROOT" && PATH=$HOME/.cargo/bin:$PATH && cargo build -q -p host-node && cargo build -q -p "$pkg" --bin "$bin" --example oneiron_before_pages ) > "$T/build.log" 2>&1 || { WHY="the program of this tree does not build: $(grep -m1 -E '^error' "$T/build.log" | cut -c1-200)"; return 1; }
  [ -n "$M1_PROGRAM" ] || M1_PROGRAM=$ROOT/target/debug/$bin
  [ -n "$M2_OLD_PROGRAM" ] || M2_OLD_PROGRAM=$ROOT/target/debug/examples/oneiron_before_pages
  [ -x "$M1_PROGRAM" ] || { WHY="the build left no program $M1_PROGRAM"; return 1; }
  [ -x "$M2_OLD_PROGRAM" ] || { WHY="the build left no old program $M2_OLD_PROGRAM"; return 1; }
}
# as_a <args...>: the program, in a session that holds only the lead's key folder and the path of the seats' side
as_a() { ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$T/a.seat" timeout "${M1_CALL_SECS:-60}" "$M1_PROGRAM" --as "$KA" "$@" ); }
# listens <port>: something takes a connection on A's loopback at that port
listens() { python3 -I -c 'import socket, sys; s = socket.socket(); s.settimeout(1); sys.exit(0 if s.connect_ex(("127.0.0.1", int(sys.argv[1]))) == 0 else 1)' "$1" 2>/dev/null; }
# start_model: the check's own model server, which answers at once (tools/m1/stand_in_model.py), on A's loopback at a free port, named to the vault under the id of the model of the Dreamer's switch (its first position, as in tools/m2/model_beside.sh: a pass binds only an offer of that model; the server is no model).
# M1_MODEL_SERVER is set before the host starts, so start_a (tools/m1/lib.sh) puts it in A's network table (--reach).
start_model() {
  local port i
  port=$(python3 -I -c 'import socket; s = socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1]); s.close()') || { WHY="no free loopback port for the check's own model server (tools/m1/stand_in_model.py)"; return 1; }
  python3 -I "$HERE/../m1/stand_in_model.py" "$port" "$T/model.seen" > "$T/model.log" 2>&1 & MODEL_PID=$!
  for i in $(seq 1 40); do listens "$port" && break; kill -0 "$MODEL_PID" 2>/dev/null || break; sleep 0.5; done
  listens "$port" || { WHY="the check's own model server (tools/m1/stand_in_model.py) did not start and listen on 127.0.0.1:$port in 20 s: $(first "$T/model.log")"; return 1; }
  M1_MODEL_SERVER=127.0.0.1:$port; M1_MODEL_ID=Qwen4-35B-A3B
}
seen_count() { if [ -f "$T/model.seen" ]; then wc -l < "$T/model.seen" | tr -d ' '; else echo 0; fi; }
# changed <file> <names|one>: packs_changed of a status file: names prints each entry's pack (nothing when the list is
# empty or absent); one says the one entry is dreamer asking dreamer.pass and memory.read, its act pack.accept_upgrade
changed() { python3 -I -c '
import json, sys
d = json.load(open(sys.argv[1]))
def find(x): return x["packs_changed"] if isinstance(x, dict) and "packs_changed" in x else next((r for v in (x.values() if isinstance(x, dict) else x if isinstance(x, list) else []) if (r := find(v)) is not None), None)
xs = find(d)
def words(x): return [x] if isinstance(x, str) else sum((words(v) for v in (x if isinstance(x, list) else x.values() if isinstance(x, dict) else [])), [])
if sys.argv[2] == "names":
    print(" ".join(str(x.get("pack", "")) for x in xs if isinstance(x, dict)) if isinstance(xs, list) else ""); sys.exit(0)
e = xs[0] if isinstance(xs, list) and len(xs) == 1 and isinstance(xs[0], dict) else {}
asks = e.get("asks") if isinstance(e.get("asks"), dict) else {}
ok = e.get("pack") == "dreamer" and {"dreamer.pass", "memory.read"} <= set(words(asks.get("powers"))) and "pack.accept_upgrade" in words(e.get("act"))
sys.exit(0 if ok else 1)' "$1" "$2" 2>/dev/null; }
# others <file>: the catalogue entries of every pack other than dreamer, one canonical JSON a line, by name
others() { python3 -I -c '
import json, sys
d = json.load(open(sys.argv[1])); d = d.get("output", d) if isinstance(d, dict) else d
xs = d.get("packs", []) if isinstance(d, dict) else d
def name(x): v = x.get("name", x.get("pack", "")) if isinstance(x, dict) else ""; return v if isinstance(v, str) else json.dumps(v, sort_keys=True)
for x in sorted((x for x in xs if name(x) != "dreamer"), key=name): print(json.dumps(x, sort_keys=True, separators=(",", ":")))' "$1" 2>/dev/null; }
# differs <before> <after>: the first pack whose others line differs between the two files, empty when none
differs() { python3 -I -c '
import json, sys
def rows(p):
    out = {}
    for line in open(p): x = json.loads(line); v = x.get("name", x.get("pack", "")); out[v if isinstance(v, str) else json.dumps(v, sort_keys=True)] = line.strip()
    return out
a, b = rows(sys.argv[1]), rows(sys.argv[2])
print(next((k for k in sorted(set(a) | set(b)) if a.get(k) != b.get(k)), ""))' "$1" "$2" 2>/dev/null; }
# pack_grants <file>: the Grants held by a pack in an answer of grant.show, one canonical JSON a line (the Grant and its state)
pack_grants() { python3 -I -c '
import json, sys
d = json.load(open(sys.argv[1])); d = d.get("output", d) if isinstance(d, dict) else d
xs = d.get("grants", []) if isinstance(d, dict) else []
for x in xs:
    g = x[0] if isinstance(x, list) and x else x
    h = g.get("holder", {}) if isinstance(g, dict) else {}
    if isinstance(h, dict) and h.get("kind") == "Pack": print(json.dumps(x, sort_keys=True, separators=(",", ":")))' "$1" 2>/dev/null | sort; }
# grants_moved <before> <after>: empty when every pack Grant of before is in after unchanged and what after adds is held by ONE
# pack and gives no power beyond dreamer.pass and memory.read; else what is not so
grants_moved() { python3 -I -c '
import json, sys
a = set(open(sys.argv[1]).read().split()); b = set(open(sys.argv[2]).read().split())
gone = a - b
if gone: print("a pack Grant changed or ended: " + sorted(gone)[0][:300]); sys.exit(0)
new = [json.loads(x) for x in sorted(b - a)]
g = [x[0] if isinstance(x, list) else x for x in new]
holders = {json.dumps(x.get("holder"), sort_keys=True) for x in g}
powers = set(); [powers.update(x.get("powers") or []) for x in g]
if not new: print("no pack Grant was added")
elif len(holders) != 1: print("Grants were added to more than one pack: " + " ".join(sorted(holders)))
elif not powers <= {"dreamer.pass", "memory.read"}: print("a Grant was added with powers beyond dreamer.pass and memory.read: " + " ".join(sorted(powers)))' "$1" "$2" 2>/dev/null; }
make_lead() {
  ask "people.invite of an agent on A" "$T/inv" oa call people.invite "$M2_INVITE" || return 1
  local inv; inv=$(unwrap < "$T/inv" > "$T/inv.json" && jget "$T/inv.json" invitation) || { WHY="people.invite on A answered no invitation: $(first "$T/inv")"; return 1; }
  LEAD=$(jget "$T/inv.json" person) || { WHY="people.invite on A answered no person: $(first "$T/inv")"; return 1; }
  ask "people.accept of the agent's invitation on A" "$T/acc" oa call people.accept "$(fill "$M2_ACCEPT" INVITATION "$inv")" || return 1
  ask "grant.give_role of member at the place to the lead on A" "$T/role" oa call grant.give_role "$(fill "$M2_ROLE" PERSON "$LEAD" PLACE "$PLACE")" || return 1
  [ "$(jget "$T/role" answer)" = done ] || { WHY="grant.give_role of member at the place to the lead on A did not answer done: $(first "$T/role")"; return 1; }
  ask "machine.name_agent of the lead for A" "$T/named" oa call machine.name_agent "$(fill "$M2_NAME_AGENT" PERSON "$LEAD" MACHINE "$A_MACHINE")" || return 1
  KA=$T/lead
  ask "\`key new <folder> --person <lead>\` on A" "$T/key" oa key new "$KA" --person "$LEAD" || return 1
  local enrol; enrol=$(jget "$T/key" args_raw) || { WHY="\`key new --person\` on A printed no args_raw: $(first "$T/key")"; return 1; }
  local call; call="m2-upgrade-enrol-$(basename "$T")"
  oa call people.enrol_key --call "$call" --args-raw "$enrol" > "$T/a.enrol" 2> "$T/a.enrol.err" || { WHY="people.enrol_key of the lead's key on A was refused: $(first "$T/a.enrol.err" "$T/a.enrol")"; return 1; }
  case "$(jget "$T/a.enrol" answer)" in
    done) ;;
    held) owners_confirm "$call" "$enrol" || return 1 ;;
    *) WHY="people.enrol_key of the lead's key on A answered neither done nor held: $(first "$T/a.enrol")"; return 1 ;;
  esac
}

pack_upgrade() {
  build || return 1
  start_model || return 1
  # ---- the vault made and the packs installed by the OLD program, the Dreamer under its old declaration; then opened by this tree's
  local p head=$M1_PROGRAM
  M1_PROGRAM=$M2_OLD_PROGRAM
  need_a || return 1; for p in notes talk model wire_chat dreamer; do need_pack "$p" || return 1; done
  ask "\`status\` on A under the old program" "$T/status.old" oa status || return 1
  [ -z "$(changed "$T/status.old" names)" ] || { WHY="\`status\` on A under the old program names a pack as changed: $(first "$T/status.old")"; return 1; }
  # the same flags again: A_FLAGS holds them, the seats' side among them, so m1_start_a is told them as they stand (start_a of tools/m2/seat.sh would add the seats' side a second time)
  stop_a; M1_PROGRAM=$head; m1_start_a "${A_FLAGS[@]}" || return 1
  passed "the old program made the vault and installed dreamer under its old declaration, and this tree's program opened the vault again"
  ask "\`status\` on A after the vault was opened again" "$T/status.before" oa status || return 1
  changed "$T/status.before" one || { WHY="\`status\` on A after the vault was opened again does not name dreamer alone as changed, asking dreamer.pass and memory.read, its act pack.accept_upgrade: $(first "$T/status.before")"; return 1; }
  ask "pack.list_catalogue on A before the Owner's act" "$T/cat.before" oa call pack.list_catalogue null || return 1
  [ "$(jget "$T/cat.before" answer)" = done ] || { WHY="pack.list_catalogue on A before the Owner's act did not answer done: $(first "$T/cat.before")"; return 1; }
  others "$T/cat.before" > "$T/others.before" || { WHY="pack.list_catalogue on A before the Owner's act gave no catalogue to read: $(first "$T/cat.before")"; return 1; }
  OTHERS=$(grep -c . "$T/others.before" || true)
  [ "$OTHERS" -gt 0 ] || { WHY="pack.list_catalogue on A before the Owner's act lists no pack other than dreamer: $(first "$T/cat.before")"; return 1; }
  ask "grant.show on A before the Owner's act" "$T/grants.before" oa call grant.show null || return 1
  pack_grants "$T/grants.before" > "$T/pack_grants.before"
  [ -s "$T/pack_grants.before" ] || { WHY="grant.show on A before the Owner's act shows no Grant held by a pack: $(first "$T/grants.before")"; return 1; }
  passed "after the vault was opened again status named dreamer alone as changed, asking dreamer.pass and memory.read, its act pack.accept_upgrade"
  # ---- the model, as M1's step 5 states it (tools/m2/model_beside.sh), and the pass's 65 rows
  ask "setting.set of wire_chat.own_server on A" "$T/m0" oa call setting.set "$(fill "$M1_OWN_SERVER_SET" SERVER "$M1_MODEL_SERVER")" || return 1
  ask "model.provider.put on A" "$T/m1" oa call model.provider.put --place "$PLACE" "$(fill "$M1_PROVIDER" SERVER "$M1_MODEL_SERVER")" || return 1
  ask "model.model.put on A" "$T/m2" oa call model.model.put --place "$PLACE" "$(fill "$M1_MODEL_ROW" MODEL "$M1_MODEL_ID")" || return 1
  ask "model.offer.put on A" "$T/m3" oa call model.offer.put --place "$PLACE" "$(fill "$M1_OFFER" MODEL "$M1_MODEL_ID")" || return 1
  ask "setting.set of model.roles on A" "$T/m4" oa call setting.set "$M1_ROLES_SET" || return 1
  ask "model.here.report on A" "$T/m5" oa call model.here.report --place "$PLACE" 'null' || return 1
  local i n rows=""
  for i in $(seq 1 65); do
    n=$(printf '%02d' "$i")
    a_note "Pack upgrade row $n" "the row $n of the pack upgrade check speaks of tree number $n of the orchard and of its own pruning" || return 1
    rows="${rows:+$rows,}$(entity_key "$NOTE")"
  done
  # one pass over the 65 rows, in the form of PassAsked (packs/pack-dreamer/tests/dreamer/pass.rs): {"rows":[keys]}
  local pass; pass=$(fill "$M1_PASS" ROW "$rows")
  local before_name="m2-pack-upgrade-before-$(basename "$T")" after_name="m2-pack-upgrade-after-$(basename "$T")"
  local rc=0 ans=""
  oa call dreamer.pass --place "$PLACE" --call "$before_name" "$pass" > "$T/dp.before" 2> "$T/dp.before.err" || rc=$?
  ans=$(jget "$T/dp.before" answer)
  if [ "$rc" = 0 ] && [ "$ans" != refused ]; then WHY="dreamer.pass over 65 rows on A, before the Owner's act, was not refused (exit $rc, answer ${ans:-none}): $(first "$T/dp.before.err" "$T/dp.before")"; return 1; fi
  grep -q 'pack.accept_upgrade' "$T/dp.before" "$T/dp.before.err" && grep -q 'dreamer' "$T/dp.before" "$T/dp.before.err" || { WHY="dreamer.pass over 65 rows on A, before the Owner's act, was refused and its printed text does not name both pack.accept_upgrade and dreamer: $(first "$T/dp.before.err" "$T/dp.before")"; return 1; }
  passed "before the Owner's act dreamer.pass over 65 rows was refused naming pack.accept_upgrade and dreamer"
  # ---- the act with a key that is not the Owner's, at the seats' side
  make_lead || return 1
  if as_a accept-upgrade dreamer > "$T/accept.lead" 2> "$T/accept.lead.err"; then WHY="\`accept-upgrade dreamer\` at the seats' side on A with the lead's own key, which is not the Owner's, was not refused: $(first "$T/accept.lead.err" "$T/accept.lead")"; return 1; fi
  ask "\`status\` on A after the lead's refused act" "$T/status.lead" oa status || return 1
  case " $(changed "$T/status.lead" names) " in *" dreamer "*) ;;
    *) WHY="\`status\` on A after the lead's refused act no longer names dreamer as changed, so that act changed something: $(first "$T/status.lead")"; return 1 ;; esac
  passed "the act with a key that is not the Owner's was refused at the seats' side and changed nothing: status still names dreamer as changed"
  # ---- the Owner's one act
  ask "\`accept-upgrade dreamer\` at the Owner's side on A" "$T/accept" oa accept-upgrade dreamer || return 1
  ans=$(jget "$T/accept" answer)
  [ "$ans" != held ] || { WHY="\`accept-upgrade dreamer\` at the Owner's side on A was held, not done: $(first "$T/accept")"; return 1; }
  [ "$ans" = done ] || { WHY="\`accept-upgrade dreamer\` at the Owner's side on A did not answer done (answer ${ans:-none}): $(first "$T/accept.err" "$T/accept")"; return 1; }
  sleep "${M1_TURN_SECS:-2}"   # as an install, the act comes into force at the host's next turn
  ask "\`status\` on A after the Owner's act" "$T/status.after" oa status || return 1
  [ -z "$(changed "$T/status.after" names)" ] || { WHY="\`status\` on A after the Owner's act still names a pack as changed ($(changed "$T/status.after" names)): $(first "$T/status.after")"; return 1; }
  passed "the Owner's one \`accept-upgrade dreamer\` answered done and status names no pack as changed"
  # ---- the same pass now, told again while held, as tools/m2/model_beside.sh tells it
  local seen_before; seen_before=$(seen_count)
  ask "dreamer.pass over 65 rows on A after the Owner's act" "$T/dp.after" oa call dreamer.pass --place "$PLACE" --call "$after_name" "$pass" || return 1
  local ends=$(( $(date +%s) + 300 ))
  while [ "$(jget "$T/dp.after" answer)" = held ]; do
    if [ "$(date +%s)" -ge "$ends" ]; then WHY="dreamer.pass over 65 rows on A after the Owner's act is still held 300 s after it was told (the same call told again answers held)"; return 1; fi
    sleep 1
    ask "dreamer.pass over 65 rows on A after the Owner's act, the same call told again" "$T/dp.after" oa call dreamer.pass --place "$PLACE" --call "$after_name" "$pass" || return 1
  done
  [ "$(jget "$T/dp.after" answer)" = done ] || { WHY="dreamer.pass over 65 rows on A after the Owner's act did not answer done: $(first "$T/dp.after")"; return 1; }
  unwrap < "$T/dp.after" > "$T/dp.after.json" || { WHY="dreamer.pass over 65 rows on A answered done and no output to read: $(first "$T/dp.after")"; return 1; }
  local sources; sources=$(jget "$T/dp.after.json" sources)
  [ "$sources" = 65 ] && [ -n "$(jget "$T/dp.after.json" note)" ] || { WHY="dreamer.pass over 65 rows on A answered done and its output does not name its note counting all 65 rows (sources ${sources:-none}): $(first "$T/dp.after.json")"; return 1; }
  # PassDone names its note and its sources and no page count (pass.rs): the pages are the asks the stand-in saw
  PAGES=$(jget "$T/dp.after.json" pages)
  local asks=$(( $(seen_count) - seen_before ))
  case "$PAGES" in ''|*[!0-9]*) PAGES=$asks ;; esac
  [ "$PAGES" -gt 1 ] && [ "$asks" -ge 2 ] || { WHY="dreamer.pass over 65 rows on A answered done in $PAGES pages and the stand-in model at $M1_MODEL_SERVER saw $asks requests for it, not more than one page: $(first "$T/dp.after.json")"; return 1; }
  passed "after the Owner's act dreamer.pass over 65 rows answered done in $PAGES pages, counting all 65 rows (sources)"
  ask "pack.list_catalogue on A after the Owner's act" "$T/cat.after" oa call pack.list_catalogue null || return 1
  [ "$(jget "$T/cat.after" answer)" = done ] || { WHY="pack.list_catalogue on A after the Owner's act did not answer done: $(first "$T/cat.after")"; return 1; }
  others "$T/cat.after" > "$T/others.after" || { WHY="pack.list_catalogue on A after the Owner's act gave no catalogue to read: $(first "$T/cat.after")"; return 1; }
  if ! cmp -s "$T/others.before" "$T/others.after"; then local first_pack; first_pack=$(differs "$T/others.before" "$T/others.after")
    WHY="pack.list_catalogue on A after the Owner's act does not give what it gave before it for every pack other than dreamer; the first that differs is ${first_pack:-unnamed}"; return 1; fi
  ask "grant.show on A after the Owner's act" "$T/grants.after" oa call grant.show null || return 1
  pack_grants "$T/grants.after" > "$T/pack_grants.after"
  local moved; moved=$(grants_moved "$T/pack_grants.before" "$T/pack_grants.after")
  [ -z "$moved" ] || { WHY="grant.show on A after the Owner's act: $moved"; return 1; }
  passed "every pack other than dreamer kept its catalogue row ($OTHERS packs) and every pack Grant ($(grep -c . "$T/pack_grants.before") before the act) stands unchanged; the act added dreamer's Grant of what 0.5.0 asks beyond 0.4.0"
}

WHY=""
if pack_upgrade; then echo "pack upgrade: green (before the Owner's act the vault named dreamer as changed, asking dreamer.pass and memory.read, and the pass over 65 rows was refused naming pack.accept_upgrade; the act with a key that is not the Owner's was refused and changed nothing; after the Owner's one act the pass over 65 rows completed in $PAGES pages; $OTHERS other packs kept their catalogue rows and every pack Grant stands unchanged)"; exit 0
else echo "pack upgrade: red (${WHY:-no answer})"; exit 1; fi
