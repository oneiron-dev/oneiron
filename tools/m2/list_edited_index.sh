#!/usr/bin/env bash
# list_edited_index.sh: A NOTE LIST IN THE EDITED ORDER TAKES THE SAME TIME IN A VAULT OF 3,000 NOTES AS IN ONE OF 30, AND A
# VAULT MADE BEFORE THE ORDER ANSWERS THE SAME PAGES AFTER ITS UPGRADE (row hole-list-edited-index, part 2 of hole-list-index).
#   [M1_PROGRAM=<oneiron>] [M2_OLD_PROGRAM=<oneiron before the order>] [M2_LIST_SMALL=30] [M2_LIST_LARGE=3000]
#   [M2_LIST_RUNS=5] bash tools/m2/list_edited_index.sh [--keep]
# With no M1_PROGRAM, the program of this tree is built as tools/m2/list_index.sh builds it; with no M2_OLD_PROGRAM, the
# example oneiron_before_order of hosts/home beside it (the same program with Memory's order by time switched off: a list
# reads every note, as before the order). Its OWN vault on this machine (tools/m1/lib.sh), its host started with the seats'
# side of the door (tools/m2/seat.sh); it touches no trial vault. The OLD program makes the vault: the Owner makes a person
# with a key of its own and a room, registers the kinds plan, decision and result, writes SMALL notes of the kinds plan,
# decision, result and observation in turn, and then edits in place (memory.edit_document) the oldest decision. As the
# person, at the seats' door: notes.list count 16 order edited with no kind and with the kind decision (the edited note is
# item 1 of each), and count 16 with no order (by first version, q47). This tree's program then opens the vault (the
# upgrade) and the three lists must give the same pages (note, kind, written, edited, pin of every item) at once. Then
# each of the two edited lists is timed RUNS times (the median) as tools/m2/list_index.sh times a list; the Owner writes
# notes up to LARGE and edits the oldest result; the edited lists with no kind and with the kind result give it as item
# 1, 16 notes newest version first, and the edited lists with no kind and of the kind decision are timed again. One line: "list_edited_index: green (...)" when each time
# with LARGE notes is under twice its time with SMALL and under 1.5 s; else "list_edited_index: red (<what was not
# met>)"; lines "passed: ..." come before it. Its host is stopped. --keep leaves the vault's folder. Exit 0 green, 1 red,
# 2 usage.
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
exec < /dev/null
m1_config
M1_HOST_B=""   # one machine: the check is of the list and the host that answers it
M1_PROGRAM=${M1_PROGRAM:-}
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
M2_OLD_PROGRAM=${M2_OLD_PROGRAM:-}
case "$M2_OLD_PROGRAM" in ""|/*) ;; *) M2_OLD_PROGRAM=$PWD/$M2_OLD_PROGRAM ;; esac
SMALL=${M2_LIST_SMALL:-30}
LARGE=${M2_LIST_LARGE:-3000}
RUNS=${M2_LIST_RUNS:-5}
T=$(mktemp -d /tmp/m2-list-edited-index.XXXXXX)
cleanup() { m1_cleanup; }
trap cleanup EXIT

# build: M1_PROGRAM, the program of this tree, and M2_OLD_PROGRAM, the example oneiron_before_order, when they are not named
build() {
  [ -z "$M1_PROGRAM" ] || [ -z "$M2_OLD_PROGRAM" ] || return 0
  local pkg="" bin=""
  read -r pkg bin < <(python3 -I -c 'import sys, tomllib; t = tomllib.load(open(sys.argv[1], "rb")); p = t["package"]["name"]; b = [x.get("name", p) for x in t.get("bin", [])]; print(p, b[0] if b else p)' "$ROOT/hosts/home/Cargo.toml" 2>/dev/null)
  [ -n "$pkg" ] || { WHY="no M1_PROGRAM, and this tree has no program of hosts/home to build"; return 1; }
  ( cd "$ROOT" && PATH=$HOME/.cargo/bin:$PATH && cargo build -q -p host-node && cargo build -q -p "$pkg" --bin "$bin" --example oneiron_before_order ) > "$T/build.log" 2>&1 \
    || { WHY="the program of this tree does not build: $(grep -m1 -E '^error' "$T/build.log" | cut -c1-200)"; return 1; }
  [ -n "$M1_PROGRAM" ] || M1_PROGRAM=$ROOT/target/debug/$bin
  [ -n "$M2_OLD_PROGRAM" ] || M2_OLD_PROGRAM=$ROOT/target/debug/examples/oneiron_before_order
  [ -x "$M1_PROGRAM" ] || { WHY="the build left no program $M1_PROGRAM"; return 1; }
  [ -x "$M2_OLD_PROGRAM" ] || { WHY="the build left no old program $M2_OLD_PROGRAM"; return 1; }
}

# ---- the person, made by the Owner (as tools/m2/step4.sh makes it, on one machine)
M2_INVITE='{"kind":"Agent","label":"wren","lasts":86400000,"by_link":false,"asks_account":false}'
M2_ACCEPT='{"invitation":"@INVITATION@"}'
M2_ROLE='{"holder":{"kind":"Person","id":"@PERSON@"},"role":"member","reach":"Vault"}'
M2_NAME_AGENT='{"agent":"@PERSON@","machine":"@MACHINE@","moved_from":null}'
M2_ADD='{"room":"@ROOM@","who":"@PERSON@","history":"Full","role":null}'
M2_KIND='{"kind":"@KIND@","name":"@NAME@","extraction":"allowed","level":"vault","retention":"durable","archive_after_days":null}'
BUILDER=""; KA=""; ROOM=""
make_person() {
  ask "people.invite of an agent" "$T/inv" oa call people.invite "$M2_INVITE" || return 1
  local inv; inv=$(unwrap < "$T/inv" > "$T/inv.json" && jget "$T/inv.json" invitation) || { WHY="people.invite answered no invitation: $(first "$T/inv")"; return 1; }
  BUILDER=$(jget "$T/inv.json" person) || { WHY="people.invite answered no person: $(first "$T/inv")"; return 1; }
  ask "people.accept of the agent's invitation" "$T/acc" oa call people.accept "$(fill "$M2_ACCEPT" INVITATION "$inv")" || return 1
  ask "grant.give_role of member to the person" "$T/role" oa call grant.give_role "$(fill "$M2_ROLE" PERSON "$BUILDER")" || return 1
  [ "$(jget "$T/role" answer)" = done ] || { WHY="grant.give_role of member to the person did not answer done: $(first "$T/role")"; return 1; }
  ask "machine.name_agent of the person for this machine" "$T/named" oa call machine.name_agent "$(fill "$M2_NAME_AGENT" PERSON "$BUILDER" MACHINE "$A_MACHINE")" || return 1
  [ "$(jget "$T/named" answer)" = done ] || { WHY="machine.name_agent of the person did not answer done: $(first "$T/named")"; return 1; }
  KA=$T/person
  ask "\`key new <folder> --person <person>\`" "$T/key" oa key new "$KA" --person "$BUILDER" || return 1
  local enrol; enrol=$(jget "$T/key" args_raw) || { WHY="\`key new --person\` printed no args_raw: $(first "$T/key")"; return 1; }
  local call; call="m2-list-edited-index-enrol-$(basename "$T")"
  oa call people.enrol_key --call "$call" --args-raw "$enrol" > "$T/a.enrol" 2> "$T/a.enrol.err" \
    || { WHY="people.enrol_key of the person's key was refused: $(first "$T/a.enrol.err" "$T/a.enrol")"; return 1; }
  case "$(jget "$T/a.enrol" answer)" in
    done) ;;
    held) owners_confirm "$call" "$enrol" || return 1 ;;
    *) WHY="people.enrol_key of the person's key answered neither done nor held: $(first "$T/a.enrol")"; return 1 ;;
  esac
  ask "scope.make_room" "$T/rm" oa call scope.make_room --place "$PLACE" "$M1_MAKE_ROOM" || return 1
  ROOM=$(room_made "$T/rm") || { WHY="scope.make_room did not answer done with a room: $(first "$T/rm")"; return 1; }
  ask "scope.add_to_room of the person" "$T/add" oa call scope.add_to_room --place "$PLACE" "$(fill "$M2_ADD" ROOM "$ROOM" PERSON "$BUILDER")" || return 1
  [ "$(jget "$T/add" answer)" = done ] || { WHY="scope.add_to_room of the person did not answer done: $(first "$T/add")"; return 1; }
}

QUERY=""
# write_notes <from> <to>: the Owner writes the notes numbered from..to-1 at his side of the door (one connection, a call a
# line), of the kinds plan, decision, result and observation in turn; the query's words on standard output
write_notes() {
  python3 -I -c '
import json, random, socket, sys
lo, n, door, place, note = int(sys.argv[1]), int(sys.argv[2]), sys.argv[3], json.loads(sys.argv[4]), sys.argv[5]
kinds = ["plan", "decision", "result", "observation"]
r = random.Random(20261207)
syll = ["ba", "ke", "mi", "to", "ru", "sa", "ne", "ho", "li", "du", "fa", "ge", "pi", "zo", "wu", "ja", "ve", "qi", "xo", "yu"]
vocab = sorted({"".join(r.choice(syll) for _ in range(4)) for _ in range(900)})[:600]
query = [vocab[i] for i in (7, 107, 207, 307, 407, 507)]
if n > lo:
    s = socket.socket(socket.AF_UNIX); s.connect(door); f = s.makefile("rw")
    for i in range(lo, n):
        w = [r.choice(vocab) for _ in range(17)]
        args = json.loads(note.replace("@TITLE@", " ".join(w[:3]) + " %d" % i).replace("@TEXT@", " ".join(w[3:])))
        args["kind"] = kinds[i % 4]
        f.write(json.dumps({"jsonrpc": "2.0", "id": i, "method": "call", "params": {"verb": "notes.create", "place": place, "args": args}}) + "\n"); f.flush()
        a = json.loads(f.readline())
        if a.get("result", {}).get("answer") != "done":
            e = a.get("error", {}); print("note %d: %s %s" % (i, e.get("message", ""), json.dumps(e.get("data", a))[-400:]), file=sys.stderr); sys.exit(1)
print(" ".join(query))' "$1" "$2" "$T/a.keys/door" "$PLACE" "$M1_NOTE"
}

# list_at <out> <kind|null> <count|null> <order|null>: one notes.list of the person at the seats' door
list_at() {
  local kind=$2; [ "$kind" = null ] || kind="\"$kind\""
  local order=$4; [ "$order" = null ] || order="\"$order\""
  ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$T/a.seat" timeout "${M1_CALL_SECS:-120}" "$M1_PROGRAM" --as "$KA" call notes.list --place "$PLACE" "{\"kind\":$kind,\"tag\":null,\"about\":null,\"count\":$3,\"order\":$order}" ) > "$1" 2> "$1.err"
}
# items <file>: the items of a list answer, one JSON array
ITEMS='
import json, sys
def items(path):
    a = json.load(open(path))
    out = a.get("output", a) if isinstance(a, dict) else a
    if isinstance(out, dict): out = out.get("output", [])
    return out
'
# page <file>: what a page says of each item, one line of JSON
page() { python3 -I -c "$ITEMS"'
print(json.dumps([[n.get(k) for k in ("note", "kind", "written", "edited", "pin")] for n in items(sys.argv[1])]))' "$1" 2>/dev/null; }
# oldest <file> <kind>: "<note> <pin>" of the note of that kind written first, in a whole list
oldest() { python3 -I -c "$ITEMS"'
of = [n for n in items(sys.argv[1]) if n.get("kind") == sys.argv[2]]
if of:
    n = min(of, key=lambda n: n.get("written", 0)); print(json.dumps(n["note"]), n.get("pin") or "")' "$1" "$2" 2>/dev/null; }
# heads <file> <note> [<n>]: "ok" when the list gives n notes (16), the newest version first, the note first and edited after it was written
heads() { python3 -I -c "$ITEMS"'
raw = open(sys.argv[1]).read()
try: n = items(sys.argv[1])
except Exception: print("no list: " + raw[:200]); sys.exit(0)
note = json.loads(sys.argv[2])
want = int(sys.argv[3])
if len(n) != want: print("%d notes, not %d: %s" % (len(n), want, raw[:200])); sys.exit(0)
times = [x.get("edited", 0) for x in n]
if times != sorted(times, reverse=True): print("not the newest version first: %s" % times); sys.exit(0)
if n[0].get("note") != note: print("item 1 is %s (%s), not the note edited last %s" % (n[0].get("note"), n[0].get("kind"), json.dumps(note))); sys.exit(0)
if not n[0].get("edited", 0) > n[0].get("written", 0): print("item 1 does not say it was edited after it was written: %s" % json.dumps(n[0])[:200]); sys.exit(0)
print("ok")' "$1" "$2" "${3:-16}" 2>&1; }

EDITED=""
# edit_oldest <kind> <name>: the Owner edits in place the note of that kind written first; EDITED is its id as JSON
edit_oldest() {
  ask "notes.list of every note ($2)" "$T/$2.all" oa call notes.list --place "$PLACE" '{"kind":null,"tag":null,"about":null,"count":null,"order":null}' || return 1
  local note pin; read -r note pin < <(oldest "$T/$2.all" "$1")
  [ -n "$note" ] && [ -n "$pin" ] || { WHY="notes.list of every note ($2) gives no $1 with a pin: $(first "$T/$2.all")"; return 1; }
  local args; args=$(python3 -I -c 'import json, sys; print(json.dumps({"entity": json.loads(sys.argv[1]), "replace": sys.argv[3], "at": sys.argv[2], "source": "Observed", "written_from": []}))' "$note" "$pin" "the $1 written first, edited in place ($2)")
  ask "memory.edit_document of the $1 written first ($2)" "$T/$2.edit" oa call memory.edit_document --place "$PLACE" "$args" || return 1
  grep -q '"pin"' "$T/$2.edit" || { WHY="memory.edit_document of the $1 written first ($2) answered no pin: $(first "$T/$2.edit")"; return 1; }
  EDITED=$note
}

# median <ms...>
median() { printf '%s\n' "$@" | sort -n | sed -n "$(( ($# + 1) / 2 ))p"; }
# measure <name> <kind>: MS, the median wall time of RUNS lists count 16 order edited (kind null: every kind)
MS=""
measure() {
  local name=$1 kind=$2 i t0 t1; local times=()
  for i in $(seq 1 "$RUNS"); do
    t0=$(date +%s%N); list_at "$T/$name.$i" "$kind" 16 edited; t1=$(date +%s%N)
    [ -s "$T/$name.$i" ] || { WHY="notes.list ($name) answered nothing: $(first "$T/$name.$i.err")"; return 1; }
    times+=( $(( (t1 - t0) / 1000000 )) )
  done
  MS=$(median "${times[@]}")
}
ms() { printf '%d.%03d s' $(( $1 / 1000 )) $(( $1 % 1000 )); }

# LISTS: the three lists compared across the upgrade: "<name> <kind> <count> <order>"
LISTS=("edited null 16 edited" "edited-decision decision 16 edited" "written null 16 null")
# pages <side>: the three lists of the person, each as a page in $T/<side>.<name>.page
pages() {
  local l name kind count order
  for l in "${LISTS[@]}"; do
    read -r name kind count order <<< "$l"
    list_at "$T/$1.$name" "$kind" "$count" "$order"
    [ -s "$T/$1.$name" ] || { WHY="notes.list $name ($1) answered nothing: $(first "$T/$1.$name.err")"; return 1; }
    page "$T/$1.$name" > "$T/$1.$name.page" && [ -s "$T/$1.$name.page" ] || { WHY="notes.list $name ($1) gave no list: $(first "$T/$1.$name")"; return 1; }
  done
}

list_edited_index() {
  build || return 1
  local head=$M1_PROGRAM
  # ---- the vault made, its notes written and one edited by the OLD program, before the order
  M1_PROGRAM=$M2_OLD_PROGRAM
  need_a && need_pack notes && need_pack talk || return 1
  make_person || return 1
  local k; for k in plan decision result; do
    ask "notes.kind.register of the kind $k" "$T/kind.$k" oa call notes.kind.register --place "$PLACE" "$(fill "$M2_KIND" KIND "$k" NAME "${k^}")" || return 1
    [ "$(jget "$T/kind.$k" answer)" = done ] || { WHY="notes.kind.register of the kind $k did not answer done: $(first "$T/kind.$k")"; return 1; }
  done
  QUERY=$(write_notes 0 "$SMALL" 2> "$T/notes.err") && [ -n "$QUERY" ] || { WHY="the Owner's $SMALL notes were not written by the old program: $(first "$T/notes.err")"; return 1; }
  edit_oldest decision small || return 1
  local said
  pages old || return 1
  said=$(heads "$T/old.edited" "$EDITED"); [ "$said" = ok ] || { WHY="under the old program, notes.list count 16 order edited: $said"; return 1; }
  local decisions=$(( (SMALL + 2) / 4 )); [ "$decisions" -le 16 ] || decisions=16
  said=$(heads "$T/old.edited-decision" "$EDITED" "$decisions"); [ "$said" = ok ] || { WHY="under the old program, notes.list count 16 order edited kind decision: $said"; return 1; }
  passed "the old program made the vault, wrote $SMALL notes and edited the oldest decision, which its edited lists give first"
  # ---- the upgrade: this tree's program opens the vault (the same flags again, the seats' side among them)
  stop_a; M1_PROGRAM=$head; m1_start_a "${A_FLAGS[@]}" || return 1
  pages new || return 1
  local l name
  for l in "${LISTS[@]}"; do
    read -r name _ <<< "$l"
    cmp -s "$T/old.$name.page" "$T/new.$name.page" || { WHY="after the upgrade notes.list $name gives another page: $(head -c 300 "$T/new.$name.page") where the old program gave $(head -c 300 "$T/old.$name.page")"; return 1; }
  done
  passed "this tree's program opened the vault and its three lists (edited, edited of the kind decision, by first version) give the same pages at once"
  # ---- the cost of one page at SMALL and at LARGE notes
  local load0; load0=$(cut -d' ' -f1 /proc/loadavg)
  measure small.all null || return 1; local sa=$MS
  measure small.kind decision || return 1; local sk=$MS
  local w0 w1; w0=$(date +%s)
  write_notes "$SMALL" "$LARGE" > /dev/null 2> "$T/notes.err" || { WHY="the Owner's notes up to $LARGE were not written: $(first "$T/notes.err")"; return 1; }
  w1=$(date +%s)
  edit_oldest result large || return 1
  list_at "$T/large.edited" null 16 edited
  said=$(heads "$T/large.edited" "$EDITED"); [ "$said" = ok ] || { WHY="at $LARGE notes, notes.list count 16 order edited: $said"; return 1; }
  list_at "$T/large.edited-result" result 16 edited
  said=$(heads "$T/large.edited-result" "$EDITED"); [ "$said" = ok ] || { WHY="at $LARGE notes, notes.list count 16 order edited kind result: $said"; return 1; }
  passed "at $LARGE notes the oldest result, edited last, is item 1 of the edited lists with no kind and with the kind result"
  measure large.all null || return 1; local la=$MS
  measure large.kind decision || return 1; local lk=$MS
  local load1 cpus; load1=$(cut -d' ' -f1 /proc/loadavg); cpus=$(nproc)
  local numbers="notes.list count 16 order edited $(ms "$sa") at $SMALL notes and $(ms "$la") at $LARGE, of the kind decision $(ms "$sk") and $(ms "$lk") (medians of $RUNS; the notes took $(( w1 - w0 )) s to write); load $load0 before and $load1 after on $cpus processors"
  local reds=""
  [ "$la" -lt $(( 2 * sa )) ] && [ "$la" -lt 1500 ] || reds="the edited list at $LARGE notes is not under twice its time at $SMALL and under 1.5 s"
  [ "$lk" -lt $(( 2 * sk )) ] && [ "$lk" -lt 1500 ] || reds="${reds:+$reds; }the edited list of one kind at $LARGE notes is not under twice its time at $SMALL and under 1.5 s"
  if [ -n "$reds" ]; then WHY="$reds: $numbers"; return 1; fi
  WHY="the vault made before the order answers the same pages after its upgrade, the note edited last lists first, and each time at $LARGE notes is under twice its time at $SMALL and under 1.5 s: $numbers"
}

WHY=""
if list_edited_index; then echo "list_edited_index: green ($WHY)"; exit 0; else echo "list_edited_index: red (${WHY:-no answer})"; exit 1; fi
