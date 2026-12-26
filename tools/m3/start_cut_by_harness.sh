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
#   many parts  (row m3-cut-start-every-part-has-a-read) the lead holds 64 carried memory notes, 40 open tasks given to it
#             by name at a table (its own place; a start shows 16) and 6 answers to its asks beside the charter of
#             60,000; its session's first start, cut at 2,000 characters as Claude Code shows it: the map stands whole
#             inside them; the check runs EVERY call they name exactly as printed (`<verb> [--place <json>] <args>`;
#             when the head was shortened, `start_map {}` first and then every call of the whole map it prints) through
#             the kit, and their answers together hold every line of the uncut start's parts of the vault's (charter,
#             note, memory, turns, plan, tasks, answers), compared by text: each id, each quoted word, each text line.
#             THE OWNER'S WORDS STAND FIRST (row m3-opening-puts-owner-words-first): each of the 6 answers is his word to the
#             lead as well, so its line stands twice, and the block of his words comes before all but the start's own map;
#             the check is shown to fail on this start with one such line missing, one too many, and his words not first.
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
as_lead() { local c=$1; shift; ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_REPLY_VIEW=whole ONEIRON_DOOR="$SEAT_A" ONEIRON_AS="$FA/lead-$c" ONEIRON_PLACE="$(rec "$c" place)" ONEIRON_ROOM="$(rec "$c" room)" timeout 60 "$PA" "$@" ); }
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

def head_of(text, where, limit=1000):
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
    if end is None or end > limit: red(f"{where}: the head does not end within the first {limit:,} characters (at {end})")
    if len(parts) != count or [p[0] for p in parts] != list(range(1, count + 1)): red(f"{where}: the head names {count} parts and lists {len(parts)}")
    if sum(p[1] for p in parts) != head: red(f"{where}: the parts' lengths add up to {sum(p[1] for p in parts)}, not the whole's {head}")
    return head, parts, end

MAP_CALL = "start_map {}"
DOOR_READ = "memory.read_document_at "
OWN = "lines the start writes itself"
PARTIAL = "what the vault could not read"

def strings_of(v, out):
    if isinstance(v, str): out.append(v)
    elif isinstance(v, dict):
        for k, x in v.items(): out.append(str(k)); strings_of(x, out)
    elif isinstance(v, list):
        for x in v: strings_of(x, out)
    elif v is not None: out.append(json.dumps(v))
    return out

def run_call(s, call, where):
    """A call as the head prints it, run exactly so through the kit: `<verb> [--place <json>] <args>`."""
    verb, _, rest = call.partition(" ")
    dec, place = json.JSONDecoder(), None
    if rest.startswith("--place "):
        place, at = dec.raw_decode(rest, len("--place "))
        rest = rest[at:].lstrip(" ")
    args, at = dec.raw_decode(rest)
    if rest[at:].strip(): red(f"{where}: the call {call[:120]!r} has more after its arguments")
    r = s.call(verb.replace(".", "_"), args, place)
    if r.get("isError"): red(f"{where}: the call {call[:160]!r} came back as an error: {r['content'][0]['text'][:200]}")
    if verb == "start_map": return r["content"][0]["text"]
    out = whole(s, r, where)
    if out.get("answer") == "done" and call == MAP_CALL_AT[0]: return (out.get("output") or {}).get("text") or ""
    if out.get("answer") != "done": red(f"{where}: the call {call[:120]!r} answered {out.get('answer')}: {json.dumps(out)[:200]}")
    return out

MAP_CALL_AT = [None]

def many(keyed=True):
    """MANY PARTS (row m3-cut-start-every-part-has-a-read): the start as Claude Code shows it, its first 2,000 characters:
    the map whole inside them; every call they name run as printed (the whole map's, then each part's), and their answers
    together hold every line of the uncut start's parts, compared by text. Row m3-short-start-map-read-at-the-door: the
    head is shortened, and the ONE call its first line names reads the whole map at the vault's door (no kit's tool);
    `keyed` False: the same through a kit with no key folder (the door's own holder), the lead's key folder away."""
    where = "many parts, cut to 2000" + ("" if keyed else ", no key folder")
    total = len(start)
    if total <= 10000: red(f"{where}: the start is {total} characters, not a long one")
    kept = start[:2000]
    whole_len, kparts, head_end = head_of(kept, where, 2000)
    if whole_len != total: red(f"{where}: the kept part says {whole_len} characters, the start is {total}")
    first = next(l for l in kept.split("\n") if l.startswith(HEAD))
    map_call = first.partition(AGAIN)[2] or None
    if not map_call: red(f"{where}: the head is not shortened (it ends at character {head_end}), so the many parts did not pass 2,000 characters: {first[:200]!r}")
    if not map_call.startswith(DOOR_READ): red(f"{where}: the shortened head names {map_call[:120]!r}, not ONE read at the vault's door")
    MAP_CALL_AT[0] = map_call
    as_key = ["--as", key] if keyed else []
    s = Session(["env", "-i", "PATH=/usr/bin:/bin", f"ONEIRON_DOOR={door}", f"ONEIRON_PLACE={place}", program, *as_key, "mcp", "--reply-view", "whole"], 120)
    try:
        r = s.send("initialize", {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "stub-harness", "version": "1"}})
        s.send("notifications/initialized", notify=True)
        parts, calls_run = kparts, 0
        if map_call:
            if any(p[3] for p in kparts): red(f"{where}: a shortened head names a part's call beside the map's")
            mapped = run_call(s, map_call, where); calls_run += 1
            mlen, parts, _ = head_of(mapped, f"{where}, the whole map", len(mapped))
            if mlen != total or [(p[0], p[1]) for p in parts] != [(p[0], p[1]) for p in kparts]:
                red(f"{where}: the whole map's parts are not the kept head's: {[(p[0], p[1]) for p in parts][:6]} against {[(p[0], p[1]) for p in kparts][:6]}")
            for p, k in zip(parts, kparts):
                if not p[2].startswith(k[2].rstrip(".")): red(f"{where}: the kept head's part {k[0]} {k[2]!r} is not the map's {p[2]!r}")
            if not keyed:
                print(f"{where}: green (the lead's key folder away, a kit with no key folder ran the ONE call the shortened head names, {map_call[:40]}...: the whole map at the vault's door, its {len(parts)} parts in order with their lengths and the call of each the same as the kept head's)")
                return
        answers = []
        for n, length, what, call in parts:
            if call:
                answers.append(run_call(s, call, f"{where}: part {n}")); calls_run += 1
        held = "\n".join(strings_of(answers, []))
        dumped = json.dumps(answers, ensure_ascii=False)
        # every line of a part of the vault's, compared by text: its ids, its quoted words and its text lines
        at, lines_held, named = 0, 0, []
        for n, length, what, call in parts:
            block = start[at:at + length]; at += length
            if what in ("this head", "the end mark") or what.startswith(OWN) or what.startswith(PARTIAL): continue
            if not call: red(f"{where}: part {n} ({what}) of the vault's has no call")
            named.append(what.split(",")[0][:40])
            for line in block.split("\n")[:-1]:
                bits = re.findall(r"\b[0-9a-f]{30,}\b", line) + re.findall(r'"([^"]+)"', line)
                if line.startswith("  | "): bits.append(line[4:])
                for b in bits:
                    if b not in held and b not in dumped:
                        red(f"{where}: part {n} ({what[:60]}): the line {line[:160]!r} holds {b[:80]!r}, which no answer of the calls holds")
                lines_held += 1
        if at != total: red(f"{where}: the parts tile {at} characters, not {total}")
        partial = next((p[1] - 1 for p in kparts if p[2].startswith(PARTIAL)), 0)
        print(f"{where}: green (the start of {total} characters in {len(kparts)} parts{f', after a partial line of {partial} characters' if partial else ''}; the map whole inside the first 2,000, its head ending at character {head_end}, shortened, the whole map read at the vault's door by {map_call[:40]}...; {calls_run} calls run as printed through the kit{'' if keyed else ' with no key folder'}; their answers hold every one of the {lines_held} lines of the vault's parts: {'; '.join(named)})")
    finally:
        s.close()

def charter_part(parts, where):
    named = [p for p in parts if p[2].startswith(f"the charter, note {note}")]
    if len(named) != 1: red(f"{where}: the head names the charter {len(named)} times, not once")
    if not (named[0][3] or "").startswith("memory.read_document_at "): red(f"{where}: the charter's part names no read: {named[0]}")
    return named[0]

if cuts == [0]:
    many(key != "-")
    sys.exit(0)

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
        if not piece.startswith(f"Your own note (yours to change; not a rule), note {note}") or "\n".join(block) != charter[:64000]:
            red(f"uncut: part {n}, the charter, is not the charter whole at character {at}: {piece[:120]!r}")
    if not piece.endswith("\n"): red(f"uncut: part {n} ({what[:60]}) does not end at a line's end")
    lengths.append(f"{what.split(' (')[0].split(',')[0][:40]} {length}")
    at += length
charter_part(parts, "uncut")
print(f"uncut ({len(charter)}): green (the head ends at character {head_end}; {total} characters in {len(parts)} parts: {'; '.join(lengths)}; the end mark last)")

# the kit: the lead's MCP server as its harness starts it
s = Session(["env", "-i", "PATH=/usr/bin:/bin", f"ONEIRON_DOOR={door}", f"ONEIRON_PLACE={place}", program, "--as", key, "mcp", "--reply-view", "whole"], 120)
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
        if sum(1 for o in got.values() if isinstance(o, dict) and charter in (o.get("text") or "")) != 1: red(f"{where}: the charter came more than once")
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
# MANY PARTS (row m3-cut-start-every-part-has-a-read): 40 open tasks, 64 carried memory notes and 6 answers to the lead's asks beside
# the charter of 60,000, at a session's first start; cut at 2,000 characters as Claude Code shows it
P=$(rec $CO place); ROOM=$(rec $CO room)
oa call notes.kind.register --place "$P" '{"kind":"memory","name":"Memory","extraction":"allowed","level":"writer_only","retention":"durable","archive_after_days":null}' > "$T/kind" 2> "$T/kind.err" \
  || grep -q -F already "$T/kind" "$T/kind.err" || red "the kind memory at the lead's place: $(first "$T/kind.err" "$T/kind")"
memory_args() { python3 -I -c 'import json, sys; print(json.dumps({"kind": "memory", "title": sys.argv[1], "text": sys.argv[2], "tags": [], "about": [],
  "overrides": {"extraction": None, "level": None, "retention": None, "archive_after_days": None}, "source": "Observed", "written_from": [], "origin": None}))' "$@"; }
for i in $(seq -w 1 64); do
  as_lead "$CO" call notes.create --place "$P" "$(memory_args "carried memory/lesson-$i.md" "lesson $i: the kestrel ledger folds on line $i")" > "$T/m.$i" 2> "$T/m.$i.err" \
    && [ "$(jget "$T/m.$i" answer)" = done ] || red "the lead's memory note $i: $(first "$T/m.$i.err" "$T/m.$i")"
done
asks() { ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_PROGRAM="$PA" ONEIRON_DOOR="$DOOR_A" timeout 300 bash "$here/company_asks.sh" "$@" ); }
lead_asks() { ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_PROGRAM="$PA" ONEIRON_DOOR="$SEAT_A" ONEIRON_AS="$LEAD" timeout 300 bash "$here/company_asks.sh" "$@" ); }
for i in 1 2 3 4 5 6; do
  lead_asks ask "$P" "$ROOM" "$OWNER" "which scale rules column $i of page 12" > "$T/ask.$i" 2>&1 || red "the lead's ask $i: $(first "$T/ask.$i")"
  A=$(sed -n 's/^asked: //p' "$T/ask.$i"); [ -n "$A" ] || red "the lead's ask $i named no turn: $(first "$T/ask.$i")"
  asks answer "$P" "$ROOM" "$A" "the old scale rules column $i; read it so" > "$T/ans.$i" 2>&1 || red "the answer to ask $i: $(first "$T/ans.$i")"
done
# 40 open tasks given to the lead by name, at its own place as the table
LP=$(rec $CO person)
need_pack tasks || red "$WHY"
for i in $(seq -w 1 40); do
  oa call tasks.create --place "$P" "$(python3 -I -c '
import json, sys
print(json.dumps({"line": sys.argv[1], "role": "Task", "brief": {"objective": "the piece of " + sys.argv[1], "intent": "the lead folds it", "limits": [], "read_first": [], "done_means": ["true", ""], "ask_when": []},
  "parent": None, "waits_on": [], "due": None, "type_ref": None, "assignee": sys.argv[2], "open_to_take": False, "watch": False, "origin": None, "written_from": []}))' "fold the ledger of row $i" "$LP")" > "$T/t.$i" 2> "$T/t.$i.err" \
    && [ "$(jget "$T/t.$i" answer)" = done ] || red "the Owner's task $i given to the lead: $(first "$T/t.$i.err" "$T/t.$i")"
done
# row m3-short-start-map-read-at-the-door: a
# task with one earlier try (the lead takes it and gives it back with its state: tasks.tries), the first of the page of
# 16 the start shows; and ONE refused read: the start asks the notes' search for more notes than its count can say
# (--count past 32 bits), which the vault refuses, so the start opens with its partial line
as_lead "$CO" call tasks.list --place "$P" "{\"asked\":\"$LP\",\"origin\":null,\"role\":null,\"live_only\":false,\"count\":16,\"after\":null}" > "$T/given" 2> "$T/given.err" \
  && [ "$(jget "$T/given" answer)" = done ] || red "the lead's tasks.list of the tasks given to it: $(first "$T/given.err" "$T/given")"
TK=$(unwrap < "$T/given" | python3 -I -c '
import json, sys
seen = json.load(sys.stdin)["tasks"][0]
print((seen[-1] if isinstance(seen, list) else seen)["task"])') || red "the lead's tasks.list names no task: $(first "$T/given")"
for i in 01; do
  as_lead "$CO" call tasks.take --place "$P" "{\"task\":\"$TK\"}" > "$T/take.$i" 2> "$T/take.$i.err" && [ "$(jget "$T/take.$i" answer)" = done ] \
    || red "the lead's take of task $i: $(first "$T/take.$i.err" "$T/take.$i")"
  AT=$(jget "$T/take.$i" attempt)
  args=$(python3 -I -c 'import json, sys; print(json.dumps({"task": sys.argv[1], "text": "done: the first half of row " + sys.argv[3] + "\nrunning: nothing\nnext: fold the second half of row " + sys.argv[3], "attempt": sys.argv[2]}))' "$TK" "$AT" "$i")
  as_lead "$CO" call tasks.give_back --place "$P" "$args" > "$T/back.$i" 2> "$T/back.$i.err" && [ "$(jget "$T/back.$i" answer)" = done ] \
    || red "the lead's give-back of task $i with its state: $(first "$T/back.$i.err" "$T/back.$i")"
done
as_lead "$CO" hook start --query "the turn under many parts" --session cut-many-parts --table "$P" --count 4294967296 > "$T/start.many" 2> "$T/start.many.err" || red "the many parts' hook start: $(first "$T/start.many.err")"
! grep -q 'oneiron hook:' "$T/start.many.err" || red "the many parts' hook start said: $(first "$T/start.many.err")"
# THE OWNER'S WORDS STAND FIRST (row m3-opening-puts-owner-words-first, landed at 2525e7139d): each of the 6 answers is also the
# Owner's word to the lead, so the start shows its line twice: among his words, which come before all but the start's own map (the
# line of what was not read, and the head), and again among the answers to the lead's asks.
WORDS="Owner's words since your last turn:"; ANSWER='  | the old scale rules column'
# words_first <start>: the lines of the Owner's words when their block is the first thing the start shows; else nothing
words_first() { awk -v words="$WORDS" '!on && /^(partial: |the start in parts: |start part )/ { next } !on { if ($0 != words) exit; on = 1; next } !/^(- turn |  [|] )/ { exit } 1' "$1"; }
# many_fault <start>: what the many parts' start does not show as it must, a line each; nothing when it is right
many_fault() {
  local tasks answers first
  tasks=$(grep -c -F ' given to you by name at the table, ' "$1"); answers=$(grep -c -F "$ANSWER" "$1"); first=$(words_first "$1" | grep -c -F "$ANSWER")
  [ "$tasks" = 16 ] || echo "$tasks task lines, not 16 of the 40 tasks (as many as a start shows)"
  grep -q -F "a memory carried for you" "$1" || echo "not the 64 memory notes"
  [ "$answers" = 12 ] || echo "$answers answer lines, not 12"  # 12 and no longer 6 (m3-opening-puts-owner-words-first): the 6 answers among the Owner's words, and the same 6 among the answers
  { [ "$first" = 6 ] && [ "$(grep -c -x -F "$WORDS" "$1")" = 1 ]; } || echo "the Owner's words do not stand first, once, with the 6 answers: $first there"
}
fault=$(many_fault "$T/start.many")
[ -z "$fault" ] || red "the many parts' start is not as it must be: $(tr '\n' ';' <<< "$fault") $(head -c 600 "$T/start.many" | tr '\n' ' ')"
# the same check on this start made wrong, each copy red by its one fault: an answer line missing, one too many, his words moved last
awk -v line="$ANSWER" 'index($0, line) == 1 && ++n == 12 { next } 1' "$T/start.many" > "$T/start.missing"
awk -v line="$ANSWER" 'index($0, line) == 1 && ++n == 12 { print } 1' "$T/start.many" > "$T/start.extra"
awk -v words="$WORDS" '$0 == words { on = 1; moved = $0 "\n"; next } on && /^(- turn |  [|] )/ { moved = moved $0 "\n"; next } { on = 0; print } END { printf "%s", moved }' "$T/start.many" > "$T/start.moved"
[ "$(many_fault "$T/start.missing")" = "11 answer lines, not 12" ] && [ "$(many_fault "$T/start.extra")" = "13 answer lines, not 12" ] \
  && [ "$(many_fault "$T/start.moved")" = "the Owner's words do not stand first, once, with the 6 answers: 0 there" ] \
  || red "the check of the many parts' start does not fail as it must on one with an answer line missing ($(many_fault "$T/start.missing" | tr '\n' ';')), one too many ($(many_fault "$T/start.extra" | tr '\n' ';')) or the Owner's words last ($(many_fault "$T/start.moved" | tr '\n' ';'))"
echo "many parts, the Owner's words first: green (his words, the 6 answers, stand before all but the start's own map, and their lines again among the answers: 12; the check fails on 11, on 13 and on his words not first)"
grep -q -F 'done: the first half of row ' "$T/start.many" && grep -q -F 'not read: the notes the words find' "$T/start.many" \
  || red "the many parts' start does not show the state an earlier try left and the refused read: $(head -c 600 "$T/start.many" | tr '\n' ' ')"
python3 -I "$T/cut_reader.py" "$m2" "$T/start.many" "$T/charter.60000" "$C" "$PA" "$LEAD" "$SEAT_A" "$P" 0 > "$T/cut.many" 2> "$T/cut.many.err"
rc=$?
sed -e '/^RED /d' "$T/cut.many"
[ "$rc" = 0 ] || red "$(sed -n 's/^RED //p' "$T/cut.many" | head -1)$(first "$T/cut.many.err" | cut -c1-300)"
# the same with the key folder's map removed (row m3-short-start-map-read-at-the-door): the start left its map in the
# vault, so the lead reads it at the door by the one call the head names, and each part whole, with no copy in its folder
[ -f "$LEAD/start-map" ] || red "the many parts' start left no copy of its map in the key folder (the quick way)"
rm -f "$LEAD/start-map"
python3 -I "$T/cut_reader.py" "$m2" "$T/start.many" "$T/charter.60000" "$C" "$PA" "$LEAD" "$SEAT_A" "$P" 0 > "$T/cut.nomap" 2> "$T/cut.nomap.err"
rc=$?
sed -e '/^RED /d' -e 's/^many parts, cut to 2000: /many parts, cut to 2000, the key folder holding no map: /' "$T/cut.nomap"
[ "$rc" = 0 ] || red "with the key folder's map removed: $(sed -n 's/^RED //p' "$T/cut.nomap" | head -1)$(first "$T/cut.nomap.err" | cut -c1-300)"
# and with no key folder at all: the lead's key folder away, the same call through a kit with none (the door's own holder)
mv "$LEAD" "$LEAD.away" || red "the lead's key folder could not be moved away"
python3 -I "$T/cut_reader.py" "$m2" "$T/start.many" "$T/charter.60000" "$C" "$PA" - "$DOOR_A" "$P" 0 > "$T/cut.nokey" 2> "$T/cut.nokey.err"
rc=$?
mv "$LEAD.away" "$LEAD"
sed -e '/^RED /d' "$T/cut.nokey"
[ "$rc" = 0 ] || red "$(sed -n 's/^RED //p' "$T/cut.nokey" | head -1)$(first "$T/cut.nokey.err" | cut -c1-300)"
echo "start cut by a harness: green: a start with a charter of 13,300 and of 60,000 characters names, within its first 1,000 characters, its whole length and its parts with the call for each; cut to 2,000, 10,000 and 30,000 characters the kept part tells the lead it was cut, the length and the calls, and the charter's call through the kit gives the charter whole, in order, once; uncut, the end mark is its last line; with 40 open tasks, 64 memory notes and 6 answers beside, the Owner's words stand first, the map stands whole inside the first 2,000 characters and every call it names, run as printed, gives every line of the vault's parts; with a task's earlier try and a refused read more, the head is shortened inside 2,000 characters and names ONE read at the vault's door that gives the whole map, with the key folder and without it"
