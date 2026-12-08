#!/usr/bin/env bash
# long_document_edit_in_time.sh: AN EDIT OF A LONG LIVING DOCUMENT RETURNS IN SECONDS (row
# hole-long-document-edit-returns-in-time; ja-ocr's hole of 9 Dec 06:48: an append of 1,910 characters at offset 33,748 of
# a living plan, revision 29, took 2 m 24 s to return, and applied cleanly).
# Its OWN vault on this machine (tools/m1/lib.sh), started with the seats' side of the door (tools/m2/seat.sh) and with
# the loop's own clock (ONEIRON_TURN_TRACE); it touches no trial vault and no vault of the lane. The Owner registers the
# kind plan at the company's place and makes a lead as step 5 makes one (an agent whose role member reaches that place,
# its own key, its machine named). Then, through the lead's MCP server (tools/m2/long_document_edit_in_time_client.py),
# holding only its key folder, the seats' door and the place, the door the lead uses:
#   the short plan, three of them: 2,000 characters written, then 1,900 appended at its end (revision 2);
#   the long plan: written and appended to in 29 revisions up to 34,000 characters, then the same 1,900 appended at its
#   end (revision 30); each edit made at the pin the one before answered.
# Every edit prints its seconds from the outside, the rows the store read for it (the Owner's door, `rows_read`, around
# it) and, from the host's trace, the ms its call line took in the loop (body) and waited before it.
# GREEN: the append to the 34,000-character plan at revision 30 returns within 5 s and within 3 times the same append to
# the 2,000-character plan at revision 2 (the median of the three), and each document reads back at its last pin as
# written. Before the mend of this row it took 8.5 times (0.255 s and 0.030 s, a debug build): every edit folded the
# whole document several times, a tree entry for each character, and scanned its rows again for each read.
#   [M1_PROGRAM=<oneiron>] bash tools/m2/long_document_edit_in_time.sh [--keep]
# With no M1_PROGRAM, the program of this tree is built as tools/m2/idle.sh builds it. One line:
# "long_document_edit: green (...)" or "long_document_edit: red (<why>)"; the lines of each edit come before it.
# --keep leaves the folder. Exit 0 green, 1 red, 2 usage.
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
# one machine: this check's vault is A alone
M1_HOST_B=""
M1_PROGRAM=${M1_PROGRAM:-}
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
export ONEIRON_TURN_TRACE=1
T=$(mktemp -d /tmp/m2-long-doc-edit.XXXXXX)
trap m1_cleanup EXIT

M2_INVITE='{"kind":"Agent","label":"lead","lasts":86400000,"by_link":false,"asks_account":false}'
M2_ACCEPT='{"invitation":"@INVITATION@"}'
M2_ROLE='{"holder":{"kind":"Person","id":"@PERSON@"},"role":"member","reach":{"At":@PLACE@}}'
M2_NAME_AGENT='{"agent":"@PERSON@","machine":"@MACHINE@","moved_from":null}'
M2_KIND='{"kind":"plan","name":"Plan","extraction":"allowed","level":"vault","retention":"durable","archive_after_days":null}'
LEAD=""; KA=""; COMPANY=""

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

# make_lead: the Owner's acts at A's door, as step 5 makes its lead
make_lead() {
  ask "people.invite of an agent on A" "$T/inv" oa call people.invite "$M2_INVITE" || return 1
  local inv; inv=$(unwrap < "$T/inv" > "$T/inv.json" && jget "$T/inv.json" invitation) || { WHY="people.invite on A answered no invitation: $(first "$T/inv")"; return 1; }
  LEAD=$(jget "$T/inv.json" person) || { WHY="people.invite on A answered no person: $(first "$T/inv")"; return 1; }
  ask "people.accept of the agent's invitation on A" "$T/acc" oa call people.accept "$(fill "$M2_ACCEPT" INVITATION "$inv")" || return 1
  ask "grant.give_role of member at the company's place to the lead on A" "$T/role" oa call grant.give_role "$(fill "$M2_ROLE" PERSON "$LEAD" PLACE "$COMPANY")" || return 1
  [ "$(jget "$T/role" answer)" = done ] || { WHY="grant.give_role of member at the company's place to the lead on A did not answer done: $(first "$T/role")"; return 1; }
  ask "machine.name_agent of the lead for machine ${A_MACHINE:0:12} on A" "$T/named" oa call machine.name_agent "$(fill "$M2_NAME_AGENT" PERSON "$LEAD" MACHINE "$A_MACHINE")" || return 1
  KA=$T/lead
  ask "\`key new <folder> --person <lead>\` on A" "$T/key" oa key new "$KA" --person "$LEAD" || return 1
  local enrol; enrol=$(jget "$T/key" args_raw) || { WHY="\`key new --person\` on A printed no args_raw: $(first "$T/key")"; return 1; }
  local call; call="m2-long-doc-edit-enrol-$(basename "$T")"
  oa call people.enrol_key --call "$call" --args-raw "$enrol" > "$T/a.enrol" 2> "$T/a.enrol.err" \
    || { WHY="people.enrol_key of the lead's key on A was refused: $(first "$T/a.enrol.err" "$T/a.enrol")"; return 1; }
  case "$(jget "$T/a.enrol" answer)" in
    done) ;;
    held) owners_confirm "$call" "$enrol" || return 1 ;;
    *) WHY="people.enrol_key of the lead's key on A answered neither done nor held: $(first "$T/a.enrol")"; return 1 ;;
  esac
}

# count: each edit's line, the host's trace joined; the bound judged. Prints the lines, then "ok <why>" or "red <why>".
count() {
  python3 -I - "$T/edits" "$T/a.run.log" <<'PY'
import json, re, sys
d = json.load(open(sys.argv[1]))
lines = []
for l in open(sys.argv[2], errors="replace"):
    m = re.match(r"host\.line: (\d+) (\d+) (\d+) (\S+) (\S+)", l)
    if m and m.group(5) == "memory.edit_document":
        lines.append((int(m.group(1)), int(m.group(2)), int(m.group(3))))
edits = d.get("edits") or []
for e in edits:
    inside = [x for x in lines if e["start_ms"] <= x[0] <= e["end_ms"]]
    body = "%d ms" % sum(x[1] for x in inside) if inside else "not traced"
    waited = "%d ms" % sum(x[2] for x in inside) if inside else "-"
    rows = "?" if e["rows_read"] is None else e["rows_read"]
    print("edit: the %s plan, revision %d, %d -> %d characters (+%d): %.3f s; rows read %s; body %s, waited %s in the loop" % (
        e["doc"], e["revision"], e["chars_before"], e["chars_after"], e["inserted"], e["secs"], rows, body, waited))
if not d.get("ok"):
    print("red over MCP as the lead: %s" % d.get("why")); sys.exit(0)
short = [e for e in edits if e["doc"] == "short" and e["revision"] == 2]
long_ = [e for e in edits if e["doc"] == "long" and e["revision"] == 30]
if not short or not long_:
    print("red the client did not make both appends"); sys.exit(0)
s, l = sorted(short, key=lambda e: e["secs"])[len(short) // 2], long_[0]
said = "the append of %d characters to the %d-character plan at revision 30 returned in %.3f s; to the %d-character plan at revision 2 in %.3f s, the median of %d (%.1f times)" % (
    l["inserted"], l["chars_before"], l["secs"], s["chars_before"], s["secs"], len(short), l["secs"] / max(s["secs"], 0.001))
if l["secs"] > 5:
    print("red %s: over 5 s" % said)
elif l["secs"] > 3 * s["secs"]:
    print("red %s: over 3 times" % said)
else:
    print("ok %s" % said)
PY
}

long_document_edit() {
  build || return 1
  need_a && need_pack notes || return 1
  own_key_only a || return 1
  ask "\`id\` on A (the company's own place)" "$T/company" oa id || return 1
  COMPANY=$(head -1 "$T/company"); [ -n "$COMPANY" ] || { WHY="\`id\` on A drew no place for the company"; return 1; }
  ask "notes.kind.register of the kind plan at the company's place on A" "$T/kind" oa call notes.kind.register --place "$COMPANY" "$M2_KIND" || return 1
  [ "$(jget "$T/kind" answer)" = done ] || { WHY="notes.kind.register of the kind plan did not answer done: $(first "$T/kind")"; return 1; }
  make_lead || return 1
  python3 -I "$HERE/long_document_edit_in_time_client.py" --place "$COMPANY" --person "$LEAD" --door "$T/a.keys/door" -- \
    env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$T/a.seat" "$M1_PROGRAM" --as "$KA" mcp --place "$COMPANY" > "$T/edits" 2> "$T/edits.err"
  [ -s "$T/edits" ] || { WHY="the lead's MCP client printed no answer: $(first "$T/edits.err")"; return 1; }
  count > "$T/count" 2> "$T/count.err" || true
  grep '^edit: ' "$T/count"
  local last; last=$(tail -n 1 "$T/count")
  case "$last" in
    "ok "*) WHY="${last#ok }; the load average $(cut -d' ' -f1-3 /proc/loadavg)"; return 0 ;;
    "red "*) WHY="${last#red }; the load average $(cut -d' ' -f1-3 /proc/loadavg)"; return 1 ;;
    *) WHY="the count printed no verdict: $(first "$T/count.err" "$T/count")"; return 1 ;;
  esac
}

WHY=""
if long_document_edit; then echo "long_document_edit: green ($WHY)"; exit 0; else echo "long_document_edit: red (${WHY:-no answer})"; exit 1; fi
