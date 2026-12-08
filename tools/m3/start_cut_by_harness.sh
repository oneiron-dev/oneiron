#!/usr/bin/env bash
# start_cut_by_harness.sh: A START THAT A HARNESS CUT STILL GIVES THE LEAD ITS CHARTER WHOLE (row
# m3-start-cut-by-a-harness-still-whole; q109). A harness may show a hook start only in part: Claude Code shows a start
# longer than 10,000 characters as a preview of its first 2,000 (HOOK-START-LENGTH.md of the lane). Its OWN scratch vault
# on A (this machine) and B (a second host on this machine; no ssh), made and removed here: no unit, no lane or trial
# folder, no real company's folder, no harness, no lead and no model started, no key printed. A fixture company moves in
# by the one command (tools/m3/move_company_in.sh); its lead writes a charter of 13,300 characters, then one of 60,000,
# and after each the lead's hook start is read whole, then through a STUB of a harness that keeps only its first 2,000,
# 10,000 and 30,000 characters:
#   uncut     the whole start shows, within its first 1,000 characters, the head: its whole length and its parts in
#             order, each with its length (the parts tile the start, the head and the end mark among them) and, for the
#             charter, the ONE call that reads it again; the charter whole at its place in the parts; the end mark as
#             its last line, repeating the length;
#   cut       from the kept part alone (2 charters x 3 cuts): the head is there, the end mark is not (the start was cut),
#             the whole's length, and the calls of the parts it lacks; those calls made through the lead's kit (its MCP
#             server, a long reply joined by reply_more as a harness reads it) give the charter whole, in order, once.
#             A cut no shorter than the start keeps it whole: its end mark is there and nothing lacks.
# With no M1_PROGRAM it builds this tree's program first (cargo). The lengths by part of each start are printed.
#   [M1_PROGRAM=<oneiron>] bash tools/m3/start_cut_by_harness.sh [--keep]
# One line a case, then the last line: "start cut by a harness: green: ..." or "start cut by a harness: red, <first
# unexpected answer>"; exit 0, 1, 2 (usage).
# M3 piece: 5
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd); m2=$(cd "$here/../m2" && pwd)
case "${1:-}" in ""|--keep) ;; *) sed -n '2,${/^#/!q;p}' "$0"; exit 2 ;; esac
[ $# -le 1 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
eval "$(sed -e '/^team_claim_dep() {/,$d' -e "s|^HERE=.*|HERE=$m2|" "$m2/team_claim_dep.sh")"
# shellcheck source=move_company_in.sh
. "$here/move_company_in.sh"
red() { echo "start cut by a harness: red, $1"; exit 1; }
build || red "$WHY"
need_a && need_pack notes && need_pack talk && need_b || red "$WHY"
PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
CO=co-cut; F=$T/folder-$CO
rec() { sed -n "s/^$2=//p" "$FA/lead-$1.made" | head -1; }
move() { mkdir -p "$2"; move_company_in "$1" "$2" > "$T/move.$1" 2>&1 || red "$1 did not move in: $WHY $(first "$T/move.$1")"; }
as_lead() { local c=$1; shift; ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$SEAT_A" ONEIRON_AS="$FA/lead-$c" ONEIRON_PLACE="$(rec "$c" place)" ONEIRON_ROOM="$(rec "$c" room)" timeout 60 "$PA" "$@" ); }
note_args() { python3 -I -c 'import json, sys; print(json.dumps({"kind": "plan", "title": sys.argv[1], "text": sys.argv[2], "tags": sys.argv[3:], "about": [],
  "overrides": {"extraction": None, "level": None, "retention": None, "archive_after_days": None}, "source": "Observed", "written_from": [], "origin": None}))' "$@"; }
start() { as_lead "$1" hook start ${3:+--query "$3"} > "$2" 2> "$2.err" || red "$1's hook start: $(first "$2.err")"; ! grep -q 'oneiron hook:' "$2.err" || red "$1's hook start said: $(first "$2.err")"; }
# charter_text <characters> <name>: a charter of exactly that many characters, a numbered clause a line, no newline last
charter_text() { python3 -I - "$@" <<'PY'
import sys
size, name = int(sys.argv[1]), sys.argv[2]
lines, n = [f"# The {name} charter of the fixture company"], 0
while sum(len(l) + 1 for l in lines) <= size:
    n += 1
    lines.append(f"- clause {n:05d} of the {name} charter: fold one ledger, measure it, publish only what was measured.")
text = "\n".join(lines)[:size]
text = text[:-1] + "." if text.endswith("\n") else text
sys.stdout.write(text)
PY
}

# the lead's reader: the start as the stub of a harness keeps it, and the calls its head names made through the kit
cat > "$T/cut_reader.py" <<'PY'
import json, re, sys
sys.path.insert(0, sys.argv[1])
from mcp_client import Red, Session, whole
start_file, charter_file, note, program, key, door, place = sys.argv[2:9]
cuts = [int(k) for k in sys.argv[9].split(",")]
start = open(start_file, encoding="utf-8").read()
charter = open(charter_file, encoding="utf-8").read()
HEAD, PART, END, AGAIN = "the start in parts: ", "start part ", "the end of the start: ", "; read it again: "

def red(why):
    print(f"RED {why}"); sys.exit(1)

def head_of(text, where):
    """The head as the lead reads it from `text`: (whole length, [(part, length, what, call or None)], where the head ends)."""
    lines, at, head, parts, end = text.split("\n"), 0, None, [], None
    for line in lines:
        if line.startswith(HEAD) and head is None:
            m = re.match(r"^the start in parts: (\d+) characters in all, (\d+) parts in order", line)
            if not m: red(f"{where}: the head's line does not name the whole's length and its parts: {line[:200]!r}")
            head, count = int(m.group(1)), int(m.group(2))
        elif head is not None and line.startswith(PART):
            m = re.match(r"^start part (\d+), (\d+) characters: (.*)$", line)
            if not m: red(f"{where}: a part's line does not say its length: {line[:200]!r}")
            what, _, call = m.group(3).partition(AGAIN)
            parts.append((int(m.group(1)), int(m.group(2)), what, call or None))
        elif head is not None:
            end = at
            break
        at += len(line) + 1
    if head is None: red(f"{where}: no head in the first {len(text)} characters: {text[:200]!r}")
    if end is None or end > 1000: red(f"{where}: the head does not end within the first 1,000 characters (at {end})")
    if len(parts) != count or [p[0] for p in parts] != list(range(1, count + 1)): red(f"{where}: the head names {count} parts and lists {len(parts)}")
    if sum(p[1] for p in parts) != head: red(f"{where}: the parts' lengths add up to {sum(p[1] for p in parts)}, not the whole's {head}")
    return head, parts, end

def charter_part(parts, where):
    named = [p for p in parts if p[2].startswith(f"the charter, note {note}")]
    if len(named) != 1: red(f"{where}: the head names the charter {len(named)} times, not once")
    if not (named[0][3] or "").startswith("memory.read_document_at "): red(f"{where}: the charter's part names no read: {named[0]}")
    return named[0]

# uncut: the head, every part where the head puts it, the charter whole in its part, the end mark last
total, parts, head_end = head_of(start, "uncut")
if total != len(start): red(f"uncut: the head says {total} characters, the start is {len(start)}")
if not start.endswith(f"{END}{total} characters in all\n"): red(f"uncut: the last line is not the end mark with {total}: {start[-120:]!r}")
at, lengths = 0, []
for n, length, what, call in parts:
    piece = start[at:at + length]
    if what == "this head" and not piece.startswith(HEAD): red(f"uncut: part {n}, the head, is not at character {at}")
    if what == "the end mark" and piece != f"{END}{total} characters in all\n": red(f"uncut: part {n}, the end mark, is not at character {at}")
    if what.startswith("the charter, note "):
        block = [l[4:] for l in piece.split("\n")[1:] if l.startswith("  | ")]
        if not piece.startswith(f"- the charter at this place, note {note}") or "\n".join(block) != charter[:64000]:
            red(f"uncut: part {n}, the charter, is not the charter whole at character {at}: {piece[:120]!r}")
    if not piece.endswith("\n"): red(f"uncut: part {n} ({what[:60]}) does not end at a line's end")
    lengths.append(f"{what.split(' (')[0].split(',')[0][:40]} {length}")
    at += length
charter_part(parts, "uncut")
print(f"uncut ({len(charter)}): green (the head ends at character {head_end}; {total} characters in {len(parts)} parts: {'; '.join(lengths)}; the end mark last)")

# the kit: the lead's MCP server as its harness starts it
s = Session(["env", "-i", "PATH=/usr/bin:/bin", f"ONEIRON_DOOR={door}", f"ONEIRON_PLACE={place}", program, "--as", key, "mcp"], 120)
try:
    r = s.send("initialize", {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "stub-harness", "version": "1"}})
    if "tools" not in ((r.get("result") or {}).get("capabilities") or {}): red(f"the kit's initialize: {json.dumps(r)[:200]}")
    s.send("notifications/initialized", notify=True)
    for k in cuts:
        kept = start[:k]
        where = f"cut to {k} ({len(charter)})"
        whole_len, kparts, _ = head_of(kept, where)
        if whole_len != total: red(f"{where}: the kept part says {whole_len} characters, the start is {total}")
        if kept.endswith(f"{END}{whole_len} characters in all\n"):
            if k < total: red(f"{where}: the kept part ends with the end mark, yet the start was cut")
            print(f"{where}: green (the stub kept all {total} characters: the end mark is there, nothing lacks)")
            continue
        # the parts it lacks: those that end past what it kept
        at, lacks = 0, []
        for n, length, what, call in kparts:
            if at + length > len(kept): lacks.append((n, what, call))
            at += length
        calls = [(n, what, call) for n, what, call in lacks if call]
        cp = charter_part(kparts, where)
        if cp[0] not in [n for n, _, _ in lacks]: red(f"{where}: the kept part does not lack the charter, yet the start was cut before it ended")
        got = {}
        for n, what, call in calls:
            verb, _, args = call.partition(" ")
            r = s.call(verb.replace(".", "_"), json.loads(args), None)
            if r.get("isError"): red(f"{where}: the call of part {n} came back as an error: {r['content'][0]['text'][:200]}")
            out = whole(s, r, f"{where}: part {n}")
            if out.get("answer") != "done": red(f"{where}: the call of part {n} answered {out.get('answer')}: {json.dumps(out)[:200]}")
            got[n] = out["output"]
        text = got[cp[0]].get("text")
        if text != charter:
            red(f"{where}: the charter's call gives {len(text or '')} characters, not the charter's {len(charter)} whole and in order")
        if sum(1 for o in got.values() if charter in (o.get("text") or "")) != 1: red(f"{where}: the charter came more than once")
        print(f"{where}: green (the kept part says {total} characters and no end mark: cut; it lacks parts {', '.join(str(n) for n, _, _ in lacks)}; {len(calls)} call(s) through the kit: the charter's gives its {len(charter)} characters whole, in order, once)")
finally:
    s.close()
PY

move "$CO" "$F"
LEAD=$FA/lead-$CO
for size in 13300 60000; do
  charter_text "$size" "cut$size" > "$T/charter.$size"
  [ "$(python3 -I -c 'import sys; print(len(open(sys.argv[1], encoding="utf-8").read()))' "$T/charter.$size")" = "$size" ] || red "the charter's fixture is not $size characters"
  as_lead "$CO" call notes.create --place "$(rec $CO place)" "$(note_args "charter of $size" "$(cat "$T/charter.$size")" charter)" > "$T/c.$size" 2> "$T/c.$size.err" \
    && [ "$(jget "$T/c.$size" answer)" = done ] || red "the lead's charter of $size: $(first "$T/c.$size.err" "$T/c.$size")"
  C=$(unwrap < "$T/c.$size" | python3 -I -c 'import json, sys; print(json.load(sys.stdin)["note"])')
  start "$CO" "$T/start.$size" "the turn under the charter of $size characters"
  python3 -I "$T/cut_reader.py" "$m2" "$T/start.$size" "$T/charter.$size" "$C" "$PA" "$LEAD" "$SEAT_A" "$(rec $CO place)" 2000,10000,30000 > "$T/cut.$size" 2> "$T/cut.$size.err"
  rc=$?
  sed -e '/^RED /d' "$T/cut.$size"
  [ "$rc" = 0 ] || red "$(sed -n 's/^RED //p' "$T/cut.$size" | head -1)$(first "$T/cut.$size.err" | cut -c1-300)"
done
echo "start cut by a harness: green: a start with a charter of 13,300 and of 60,000 characters names, within its first 1,000 characters, its whole length and its parts with the call for each; cut to 2,000, 10,000 and 30,000 characters the kept part tells the lead it was cut, the length and the calls, and the charter's call through the kit gives the charter whole, in order, once; uncut, the end mark is its last line"
