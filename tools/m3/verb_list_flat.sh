#!/usr/bin/env bash
# verb_list_flat.sh: THE LIST OF VERBS JUDGES ITS POWERS ONCE FOR THE LIST IN A VAULT OF ANY AGE (row m3-verb-list-flat-in-old-vault;
# the owner's line 1, usable; q107 of m3-year-old-vault-answers-in-time found pack.list_verbs at 29 ms inside the Gate's body
# step at 2000 acts, a few ms at 0, and a lead's turn asks it four times: its MCP server lists the tools by it at the start
# and again before each call of a tool by its short name). Its OWN throwaway vault on A (this machine) and B (a second host
# on this machine, the one replica; no ssh), made and removed: no unit, no lane or trial folder, no lead started, no model,
# no key printed.
#   move    one fixture company (v1) moves in by the one command (tools/m3/move_company_in.sh), its kit written into its
#           folder;
#   fill    the vault is filled in stages (M3_STAGES, default 0,2000,6000 acts): notes at the company's place, written by
#           the Owner's side of A's door by the door's own batch (`calls`, 50 acts a request), each act a commit the host
#           hands over to B as any other;
#   rest    after each fill, the vault is let come to rest: A's commit number held still for 5 s (the work a burst of
#           writes leaves owed is done; a vault filled over a year has none owed), at most 600 s, the wait printed;
#   clock   at each stage the lead asks pack.list_verbs through its kit's MCP server (the call the server makes for
#           tools/list and before a tool called by its short name), five runs, every time printed with the host's 1-minute
#           load, the median counted; beside it, for the reader only, the kit's tools/list (the same call and the tools
#           made of it). Every stage's list must name the same verbs as the first (no answer changes).
#   count   the test beside the mend, by its name (core-gate-read's judge::tests::verb_list_reads_its_powers_once_for_the_list):
#           one list reads the chain of parents, the role table in force and the pause's value once each, however many
#           verbs, where the one-by-one judgement reads them once a verb, and gives every verb, to every caller and role
#           at every place, the verdict the one-by-one judgement gives.
#   growth  the whole call's median at the largest stage over its median at the smallest, PRINTED as a number and not
#           judged here: its bound of 1.5 is the row m3-gate-read-path-flat-in-old-vault's, whose check times this call.
# GREEN: the test by count passes and every stage's list is the first stage's.
# With no M1_PROGRAM it builds this tree's program first (cargo); the test by count always runs by cargo in this tree.
#   [M1_PROGRAM=<oneiron>] [M3_STAGES=0,2000,6000] bash tools/m3/verb_list_flat.sh [--keep]
# One line a stage's fill, one a call at each stage, the test's line, then the last line: "verb list flat: green: the verb
# list reads its powers once for the list at every age ..." or "verb list flat: red, <why>"; exit 0, 1, 2 (usage).
# M3 piece: 5
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd); m2=$(cd "$here/../m2" && pwd)
KEEP=""
while [ $# -gt 0 ]; do
  case "$1" in
    --keep) KEEP=--keep; shift ;;
    *) sed -n '2,${/^#/!q;p}' "$0"; exit 2 ;;
  esac
done
set -- $KEEP
eval "$(sed -e '/^team_claim_dep() {/,$d' -e "s|^HERE=.*|HERE=$m2|" "$m2/team_claim_dep.sh")"
# shellcheck source=move_company_in.sh
. "$here/move_company_in.sh"
red() { echo "verb list flat: red, $1"; exit 1; }
build || red "$WHY"
COUNT_TEST=judge::tests::verb_list_reads_its_powers_once_for_the_list
( cd "$ROOT" && PATH=$HOME/.cargo/bin:$PATH && cargo test -p core-gate-read --lib "$COUNT_TEST" -- --exact ) > "$T/count.log" 2>&1
COUNT_RC=$?
grep -q "^test $COUNT_TEST \.\.\. ok\$" "$T/count.log" && grep -q '^test result: ok\. 1 passed' "$T/count.log" && [ "$COUNT_RC" = 0 ] \
  || red "the test by count ($COUNT_TEST) did not pass: $(grep -m1 -E '^error|panicked|FAILED' "$T/count.log" | cut -c1-300)"
echo "count: green (core-gate-read's $COUNT_TEST: one list reads the chain, the role table in force and the pause once each, and gives every verb the one-by-one verdict)"
need_a && need_pack notes && need_pack talk && need_b || red "$WHY"
PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
c=v1; F=$T/folder-$c
mkdir -p "$F" || red "no folder for $c"
printf '# Handover of %s\nNEXT: count the verbs the vault lists.\n' "$c" > "$F/HANDOVER.md"
move_company_in "$c" "$F" > "$T/move.$c" 2>&1 || red "$c did not move in: $WHY $(first "$T/move.$c")"
echo "move $c: green (room ${ROOM:0:12}, lead ${LEAD:0:12})"
export M3_T=$T M3_DOOR_A=$DOOR_A M3_M2=$m2 M3_STAGES=${M3_STAGES:-0,2000,6000}
export M3_FOLDER=$F M3_PLACE=$COMPANY M3_PERSON=$LEAD
python3 -I - 2> "$T/clock.err" <<'PY'; rc=$?
import json, os, shlex, socket, statistics, sys, time

T, DOOR_A, M2, F, PLACE, PERSON = (os.environ[k] for k in ("M3_T", "M3_DOOR_A", "M3_M2", "M3_FOLDER", "M3_PLACE", "M3_PERSON"))
STAGES = [int(x) for x in os.environ["M3_STAGES"].split(",")]
RUNS = 5
sys.path.insert(0, M2)
import mcp_client  # noqa: E402
from mcp_client import Red, Session, whole  # noqa: E402

mcp_client.NEEDED = ["notes_create"]
flat = lambda s: " ".join(str(s).split())
VOCAB = [a + b for a in ("lat", "mor", "sen", "vik", "dal", "rop", "tum", "gal") for b in ("ar", "en", "ix", "od", "ul", "ey", "is", "on", "at", "um")]
words = lambda i, n=12: " ".join(VOCAB[(i * 7919 + k * 104729) % len(VOCAB)] for k in range(n))


def ask(method, params):
    with socket.socket(socket.AF_UNIX) as s:
        s.settimeout(900)
        s.connect(DOOR_A)
        s.sendall((json.dumps({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}) + "\n").encode())
        return json.loads(s.makefile("rb").readline())


def calls(items):
    got = ask("calls", {"calls": items})
    answers = (got.get("result") or {}).get("answers") or []
    if len(answers) != len(items):
        raise Red(f"the door answered {len(answers)} of {len(items)} calls: {flat(json.dumps(got))[:300]}")
    for a in answers:
        if "error" in a:
            e = a["error"] if isinstance(a["error"], dict) else {}
            raise Red(f"the Owner's notes.create was refused: {e.get('message')} ({json.dumps((e.get('data') or {}).get('word'))})")


def note(i):
    return {"verb": "notes.create", "place": json.loads(PLACE), "args": {
        "kind": "observation" if i % 2 else "decision", "title": f"v1 note {i}: {words(i, 3)}", "text": f"v1 wrote: {words(i)}", "tags": [], "about": [],
        "overrides": {"extraction": None, "level": None, "retention": None, "archive_after_days": None},
        "source": "UserStated", "written_from": [], "origin": None}}


def settled(most=600, still=5.0):
    """The vault at rest after a fill: A's commit number held still for `still` seconds (the work the fill left owed, done);
    at most `most` seconds. Gives the seconds waited and the commit."""
    t0, last, since = time.monotonic(), None, time.monotonic()
    while True:
        seq = (ask("status", {}).get("result") or {}).get("commit")
        now = time.monotonic()
        if seq != last:
            last, since = seq, now
        elif now - since >= still or now - t0 >= most:
            return now - t0, seq
        time.sleep(0.5)


def kit_session():
    lines = open(f"{F}/.oneiron/kit.txt").read().splitlines()
    cfg = json.loads(lines[next(i for i, l in enumerate(lines) if l.startswith("MCP config (Claude Code")) + 1])["mcpServers"]["oneiron"]
    s = Session(["env", "-i", "PATH=/usr/bin:/bin", "ONEIRON_REPLY_VIEW=whole"] + [f"{k}={v}" for k, v in cfg.get("env", {}).items()] + [cfg["command"]] + cfg["args"], 60)
    mcp_client.opened(s, "A")
    return s


def list_verbs(s):
    t0 = time.monotonic()
    r = s.call("pack.list_verbs", None, None)
    secs = time.monotonic() - t0
    if r.get("isError"):
        raise Red(f"the kit's pack.list_verbs came back as an error: {flat(r['content'][0]['text'])[:300]}")
    out = whole(s, r, "pack.list_verbs")
    if out.get("answer") != "done" or ((out.get("receipt") or {}).get("actor") or {}).get("id") != PERSON:
        raise Red(f"the kit's pack.list_verbs answered {out.get('answer')} as {json.dumps((out.get('receipt') or {}).get('actor'))}, not done as the lead")
    verbs = out.get("output")
    if not isinstance(verbs, list) or not verbs:
        raise Red(f"the kit's pack.list_verbs named no verbs: {flat(json.dumps(out))[:200]}")
    return secs, sorted((v.get("name"), bool(v.get("granted"))) for v in verbs)


def tools_list(s):
    t0 = time.monotonic()
    a = s.send("tools/list")
    secs = time.monotonic() - t0
    if "error" in a:
        raise Red(f"the kit's tools/list was refused: {flat(a['error'].get('message', ''))[:300]}")
    return secs


def main():
    done, medians, first = 0, {}, None
    for n in STAGES:
        t0 = time.monotonic()
        items = [note(i) for i in range(done, n)]
        for x in range(0, len(items), 50):
            calls(items[x:x + 50])
        done = max(done, n)
        print(f"fill to {n}: {done} notes at v1's place in {time.monotonic() - t0:.1f} s, by the Owner's door in batches of 50", flush=True)
        waited, seq = settled()
        print(f"stage {n}: the vault at rest after {waited:.1f} s (A's commit {seq} held still 5 s)", flush=True)
        s = kit_session()
        try:
            lv, tl, loads = [], [], []
            for _ in range(RUNS):
                secs, listed = list_verbs(s)
                lv.append(secs)
                loads.append(os.getloadavg()[0])
                if first is None:
                    first = listed
                elif listed != first:
                    raise Red(f"at {n} acts the list names {len(listed)} verbs ({sum(g for _, g in listed)} granted), not the {len(first)} ({sum(g for _, g in first)} granted) of the first stage")
                tl.append(tools_list(s))
        finally:
            s.close()
        medians[n] = statistics.median(lv)
        print(f"stage {n}: pack.list_verbs through the kit: median {medians[n] * 1000:.1f} ms of " + ", ".join(f"{x * 1000:.1f}" for x in lv)
              + f" ms ({len(first)} verbs, {sum(g for _, g in first)} granted); 1-minute load " + ", ".join(f"{x:.1f}" for x in loads), flush=True)
        print(f"stage {n}: the kit's tools/list (for the reader): median {statistics.median(tl) * 1000:.1f} ms of " + ", ".join(f"{x * 1000:.1f}" for x in tl) + " ms", flush=True)
    small, large = STAGES[0], STAGES[-1]
    a, b = medians[small], medians[large]
    growth = f"{b / a:.2f} times ({a * 1000:.1f} ms at {small} acts, {b * 1000:.1f} ms at {large} acts)"
    print(f"growth: the whole call through the kit grows {growth}; not judged here", flush=True)
    print(f"verb list flat: green: the verb list reads its powers once for the list at every age (the test by count passed; the same "
          f"{len(first)} verbs, {sum(g for _, g in first)} granted, at " + ", ".join(str(x) for x in STAGES) + f" acts); the whole call's growth, "
          f"{growth}, is the row m3-gate-read-path-flat-in-old-vault's")
    return 0


try:
    sys.exit(main())
except Red as e:
    print(f"verb list flat: red, {e}")
    sys.exit(1)
PY
if [ "$rc" != 0 ] && [ -s "$T/clock.err" ]; then echo "(its standard error: $(tail -n 3 "$T/clock.err" | tr '\n' ' ' | cut -c1-400))" >&2; fi
exit "$rc"
