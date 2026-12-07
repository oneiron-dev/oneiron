#!/usr/bin/env bash
# second_reading.sh: A SECOND READING OF A HANDED-IN ROW IS DISPATCHED TO ANOTHER ROUTE AND COMES BACK AS FINDING ROWS
# (row m3-second-reading-dispatched, M3 piece 7). Its OWN scratch vault on this machine (no second host, no unit, no lane
# or trial folder, no key printed) and its OWN reader: tools/m3/stand_in_reader.py, started here on the loopback at an
# OS-chosen port, speaking the model wire of our own server (no key, no paid call, no outside network). It never takes the
# lock of the M1 model server and never reads m1.env. The Owner names that server (wire_chat.own_server), two models and
# two offers on it, and two routes in model.roles: m3.builder and m3.reader. A row is handed in (program.hand_in) with
# the builder's route m3.builder. Then, one line a case:
#   none     a second reading asked with no route while program.reading.route is empty: refused program.no_second_route;
#   same     a second reading asked on m3.builder, the builder's own route: refused program.same_route, and the reader
#            was sent nothing;
#   read     program.reading.route set to m3.reader, a second reading asked with no route: held, the same call told again
#            until done; the reader was sent ONE request, for the reader's model; the answer and program.reading show the
#            findings it left (2), each a finding row of the hand-in's work id that names the route m3.reader and the
#            reader (the model that served), and the verdict.
# With no M1_PROGRAM it builds this tree's program first (cargo).
#   [M1_PROGRAM=<oneiron>] bash tools/m3/second_reading.sh [--keep]
# The last line: "second reading: green (...)" or "second reading: red, <first unexpected answer>"; exit 0, 1, 2 (an
# argument other than --keep: this usage).
# M3 piece: 7
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
# shellcheck source=../m1/lib.sh
. "$HERE/../m1/lib.sh"
while [ $# -gt 0 ]; do
  case "$1" in
    --keep) M1_KEEP=1; shift ;;
    *) sed -n '2,${/^#/!q;p}' "$0"; exit 2 ;;
  esac
done
exec < /dev/null
M1_PROGRAM=${M1_PROGRAM:-}
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
M1_HOST_B=""
T=$(mktemp -d /tmp/m3-second-reading.XXXXXX)
READER_PID=""
cleanup() {
  if [ -n "$READER_PID" ]; then kill "$READER_PID" 2>/dev/null; wait "$READER_PID" 2>/dev/null; READER_PID=""; fi
  m1_cleanup
}
trap cleanup EXIT
red() { echo "second reading: red, $1"; exit 1; }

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
build || red "$WHY"

# THE READER: the check's own stand-in, on the loopback
python3 -I "$HERE/stand_in_reader.py" "$T/reader.record" > "$T/reader.log" 2>&1 & READER_PID=$!
port=""
for _ in $(seq 1 50); do port=$(sed -n 's/^port //p' "$T/reader.record" 2>/dev/null | head -1); [ -n "$port" ] && break; sleep .1; done
[ -n "$port" ] || red "the stand-in reader did not listen: $(first "$T/reader.log")"
M1_MODEL_SERVER=127.0.0.1:$port
sent() { grep -c '^request ' "$T/reader.record" 2>/dev/null; }

need_a && need_pack model && need_pack wire_chat && need_pack program || red "$WHY"

# THE TWO ROUTES: one server of our own, two models and two offers on it, a route (a role of model.roles) each
own='{"key":"wire_chat.own_server","place":"Vault","value":{"Text":"@SERVER@"}}'
route_set='{"key":"model.roles","place":"Vault","value":{"Map":{"m3.builder":{"List":[{"Text":"offer-m3-builder"}]},"m3.reader":{"List":[{"Text":"offer-m3-reader"}]}}}}'
ask "setting.set of wire_chat.own_server" "$T/s0" oa call setting.set "$(fill "$own" SERVER "$M1_MODEL_SERVER")" || red "$WHY"
ask "model.provider.put" "$T/s1" oa call model.provider.put --place "$PLACE" "$(fill "$M1_PROVIDER" SERVER "$M1_MODEL_SERVER")" || red "$WHY"
for m in builder reader; do
  ask "model.model.put of m3-$m-model" "$T/s2$m" oa call model.model.put --place "$PLACE" "$(fill "$M1_MODEL_ROW" MODEL "m3-$m-model")" || red "$WHY"
  offer=$(fill "$M1_OFFER" MODEL "m3-$m-model"); offer=${offer//offer-own-server/offer-m3-$m}
  ask "model.offer.put of offer-m3-$m" "$T/s3$m" oa call model.offer.put --place "$PLACE" "$offer" || red "$WHY"
done
ask "setting.set of model.roles" "$T/s4" oa call setting.set "$route_set" || red "$WHY"
ask "model.here.report" "$T/s5" oa call model.here.report --place "$PLACE" 'null' || red "$WHY"

# THE HAND-IN, on the builder's route
work="m3-read-$(basename "$T" | tr -dc 'a-zA-Z0-9')"
handin='{"work":"@WORK@","repo":"@REPO@","branch":"row/m3-read","head":"0123456789abcdef0123456789abcdef01234567","route":"m3.builder"}'
ask "program.hand_in" "$T/h" oa call program.hand_in --place "$PLACE" "$(fill "$handin" WORK "$work" REPO "$T/repo")" || red "$WHY"
[ "$(jget "$T/h" answer)" = done ] || red "program.hand_in did not answer done: $(first "$T/h")"
ask_reading() {  # ask_reading <out> <route JSON or null> [--call <name>]: program.second_reading, its exit in $rc
  local out=$1 route=$2; shift 2
  oa call program.second_reading --place "$PLACE" "$@" "{\"work\":\"$work\",\"branch\":\"row/m3-read\",\"piece\":\"M3 piece 7, the second reading\",\"route\":$route}" > "$out" 2> "$out.err"; rc=$?
}

# none: no route asked and none set
ask_reading "$T/r.none" null
grep -q 'program.no_second_route' "$T/r.none" "$T/r.none.err" || red "a reading with no route and no program.reading.route was not refused program.no_second_route (exit $rc): $(first "$T/r.none.err" "$T/r.none")"
# same: on the builder's own route
ask_reading "$T/r.same" '"m3.builder"'
grep -q 'program.same_route' "$T/r.same" "$T/r.same.err" || red "a reading on the builder's own route m3.builder was not refused program.same_route (exit $rc): $(first "$T/r.same.err" "$T/r.same")"
[ "$(sent)" = 0 ] || red "the reader was sent $(sent) requests before any reading was dispatched: $(first "$T/reader.record")"

# read: the second route set, a reading asked with no route, held and told again until done
ask "setting.set of program.reading.route" "$T/s6" oa call setting.set '{"key":"program.reading.route","place":"Vault","value":{"Text":"m3.reader"}}' || red "$WHY"
[ "$(jget "$T/s6" answer)" = done ] || red "setting.set of program.reading.route did not answer done: $(first "$T/s6")"
call="m3-reading-$(basename "$T")"
ends=$(( $(date +%s) + ${M3_READING_SECS:-120} ))
ask_reading "$T/r.read" null --call "$call"
while [ "$rc" = 0 ] && grep -q '"answer":"held"' "$T/r.read"; do
  [ "$(date +%s)" -lt "$ends" ] || red "the second reading is still held ${M3_READING_SECS:-120} s after it was asked: $(first "$T/r.read")"
  sleep 1
  ask_reading "$T/r.read" null --call "$call"
done
[ "$rc" = 0 ] && [ "$(jget "$T/r.read" answer)" = done ] || red "the second reading on m3.reader did not answer done (exit $rc): $(first "$T/r.read.err" "$T/r.read")"
[ "$(sent)" = 1 ] && grep -q '^request m3-reader-model /v1/chat/completions$' "$T/reader.record" \
  || red "the reader was not sent ONE request for m3-reader-model: $(first "$T/reader.record")"
ask "program.reading" "$T/seen" oa call program.reading --place "$PLACE" "\"$work\"" || red "$WHY"
for f in "$T/r.read" "$T/seen"; do unwrap < "$f" > "$f.json" || cp "$f" "$f.json"; done
verdict=$(python3 -I - "$T/r.read.json" "$T/seen.json" "$work" <<'PY'
import json, sys
done, seen, work = json.load(open(sys.argv[1])), json.load(open(sys.argv[2])), sys.argv[3]
def fail(why):
    print("RED " + why); sys.exit(0)
for name, d in (("the reading's answer", done), ("program.reading", seen)):
    r = d.get("reading") or {}
    if d.get("work") != work: fail(f"{name} is not of the work {work}: {json.dumps(d)[:200]}")
    if d.get("builder_route") != "m3.builder": fail(f"{name} does not keep the builder's route m3.builder: {d.get('builder_route')}")
    if d.get("findings") != 2 or r.get("findings") != 2: fail(f"{name} does not show the 2 findings the reading left: {d.get('findings')}")
    if r.get("route") != "m3.reader" or not str(r.get("reader", "")).endswith("m3-reader-model"): fail(f"{name}'s reading does not name the route m3.reader and the reader: {json.dumps(r)[:200]}")
    if not str(r.get("verdict") or "").startswith("hold"): fail(f"{name} keeps no verdict: {r.get('verdict')}")
    rows = d.get("rows") or []
    if len(rows) != 2: fail(f"{name} holds {len(rows)} finding rows, not 2")
    for i, row in enumerate(rows, 1):
        if row.get("work") != work or row.get("number") != i or row.get("route") != "m3.reader" or row.get("reader") != r.get("reader") or not row.get("text"):
            fail(f"{name}'s finding row {i} is not the work's, numbered, naming the route m3.reader and the reader: {json.dumps(row)[:200]}")
print(f"OK {seen['reading']['reader']} | {seen['rows'][0]['text']}")
PY
)
case "$verdict" in OK*) ;; *) red "${verdict#RED }";; esac
reader=${verdict#OK }; reader=${reader%% |*}
echo "second reading: green (a reading dispatched on the second route m3.reader came back as 2 finding rows of the hand-in's work id, each naming the route m3.reader and the reader $reader, with its verdict, and the hand-in's reading shows 2 findings; the reader was sent one request; a reading asked on the builder's own route m3.builder was refused by name program.same_route, and with no second route set program.no_second_route)"
