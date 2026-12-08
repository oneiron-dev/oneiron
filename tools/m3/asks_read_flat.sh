#!/usr/bin/env bash
# asks_read_flat.sh: THE ASKS READ-OUT AND THE CARRIED ANSWER TAKE THE SAME TIME IN A YEAR-OLD COMPANY AS IN A NEW ONE
# (row m3-asks-read-flat-in-old-vault; the owner's line 1, usable: the carriers read the asks of every moved-in company
# and carry the Owner's answers in, at every poll; q154 (1)). Modelled on tools/m3/wake_read_flat.sh. Its OWN throwaway
# vault on A (this machine) and B (a second host on this machine; no ssh), made and removed, ONE fixture company moved
# in by tools/m3/move_company_in.sh and its carrier made by tools/m3/carrier.sh make; no lead, no loop, no job, no unit
# and no model is started, no key printed. The lead's open ask to the Owner (a turn addressed to him) and its open
# request (a note tagged request and request-fetch) are made once, before the first stage. Then, at each stage:
#   stage   the place at 0 acts and at M3_ACTS acts (default 20000: half the Owner's notes through A's door, half the
#           Owner's turns in the company's room); the lead asks ONE ask more for the stage's carry (the same words at
#           both stages), the vault rests (M3_SETTLE seconds, default 5), and with the carrier's key:
#           talk.read.place_asks is clocked (one warm-up run, then 5 runs, the median counted): the SAME open asks at
#           both stages (the first ask, the request and the stage's own ask; answers of ONE size);
#           talk.turn.carry_answer on the stage's own ask is clocked (one warm-up, then 5 runs, the median counted; each
#           a new carried turn of the same size).
# GREEN: each call's median at M3_ACTS acts within 1.5 times its median at 0 acts (BOUND 1.5), the same asks at both.
# At each stage the asks of the room read by its index equal the asks read whole (no room named), in the same order.
# With no M1_PROGRAM it builds this tree's program first (cargo).
#   [M1_PROGRAM=<oneiron>] [M3_ACTS=20000] [M3_SETTLE=5] bash tools/m3/asks_read_flat.sh [--keep]
# One line a stage and a call, then the last line: "asks read flat: green: ... place_asks <ratio> times, carry_answer
# <ratio> times ..." or "asks read flat: red, <why>"; exit 0, 1, 2 (usage).
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd); m2=$(cd "$here/../m2" && pwd)
KEEP=""
case "${1:-}" in "") ;; --keep) KEEP=--keep ;; *) sed -n '2,${/^#/!q;p}' "$0"; exit 2 ;; esac
set -- $KEEP
eval "$(sed -e '/^team_claim_dep() {/,$d' -e "s|^HERE=.*|HERE=$m2|" "$m2/team_claim_dep.sh")"
# shellcheck source=move_company_in.sh
. "$here/move_company_in.sh"
# shellcheck source=carrier.sh
. "$here/carrier.sh"
red() { echo "asks read flat: red, $1"; exit 1; }
build || red "$WHY"
need_a && need_pack notes && need_pack talk && need_b || red "$WHY"
PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
rec() { sed -n "s/^$2=//p" "$FA/lead-$1.made" | head -1; }
mkdir -p "$T/folder-co-q" && printf '# Handover\nNEXT: fold the kestrel ledger.\n' > "$T/folder-co-q/HANDOVER.md"
move_company_in co-q "$T/folder-co-q" > "$T/move.co-q" 2>&1 || red "co-q did not move in: $WHY $(first "$T/move.co-q")"
carrier_make co-q > "$T/carrier.co-q" 2>&1 || red "the carrier of co-q was not made: $WHY $(first "$T/carrier.co-q")"
P=$(rec co-q place) ROOM=$(rec co-q room) LEAD=$(rec co-q person)
asks_as() { local who=$1; shift; ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_PROGRAM="$PA" ONEIRON_DOOR="$SEAT_A" ONEIRON_AS="$FA/$who" timeout 300 bash "$here/company_asks.sh" "$@" ); }
asks_as lead-co-q ask "$P" "$ROOM" "$OWNER" "may the margin notes be published" > "$T/ask0" 2>&1 || red "the lead's ask to the Owner: $(first "$T/ask0")"
asks_as lead-co-q request "$P" fetch "fetch the kestrel ledger's scans" > "$T/req0" 2>&1 || red "the lead's request: $(first "$T/req0")"
export M3_T=$T M3_PA=$PA M3_DOOR_A=$DOOR_A M3_SEAT_A=$SEAT_A M3_P=$P M3_ROOM=$ROOM M3_HERE=$here M3_OWNER=$OWNER
export M3_CARRIER=$FA/carrier-co-q M3_LEADKEY=$FA/lead-co-q M3_SETTLE=${M3_SETTLE:-5} M3_ACTS=${M3_ACTS:-20000}
python3 -I - <<'PY'
import json, os, socket, statistics, subprocess, sys, time
T, PA, DOOR, SEAT, P, ROOM, HERE, OWNER = (os.environ[k] for k in ("M3_T", "M3_PA", "M3_DOOR_A", "M3_SEAT_A", "M3_P", "M3_ROOM", "M3_HERE", "M3_OWNER"))
CARRIER, LEADKEY, SETTLE, ACTS = os.environ["M3_CARRIER"], os.environ["M3_LEADKEY"], float(os.environ["M3_SETTLE"]), int(os.environ["M3_ACTS"])
PLACE = json.loads(P)
BOUND, RUNS = 1.5, 5
def red(why):
    print(f"asks read flat: red, {why}"); sys.exit(1)
def ask(params):
    with socket.socket(socket.AF_UNIX) as s:
        s.settimeout(900); s.connect(DOOR)
        s.sendall((json.dumps({"jsonrpc": "2.0", "id": 1, "method": "calls", "params": params}) + "\n").encode())
        return json.loads(s.makefile("rb").readline())
def calls(items):
    out = []
    for i in range(0, len(items), 50):
        got = ask({"calls": items[i:i + 50]})
        answers = (got.get("result") or {}).get("answers") or []
        if len(answers) != len(items[i:i + 50]):
            red(f"the door answered {len(answers)} of {len(items[i:i + 50])} calls: {json.dumps(got)[:300]}")
        for a in answers:
            if "error" in a:
                e = a["error"] if isinstance(a["error"], dict) else {}
                red(f"the Owner's {items[0]['verb']} was refused: {e.get('message')} ({json.dumps((e.get('data') or {}).get('word'))})")
            out.append(a["result"])
    return out
HEAD = {"at": None}
def post(text, end="Complete"):
    return {"verb": "talk.turn.post", "place": PLACE, "args": {"placing": {"room": ROOM, "thread": None, "head": HEAD["at"], "answers": None, "addressed": [],
            "once_for": None, "continues": None, "regenerates": None, "started_session": None}, "parts": [{"text": text, "quote": None}], "end": end}}
def moved(out):
    o = out.get("output") if isinstance(out.get("output"), dict) else out
    HEAD["at"] = o.get("head") or o.get("turn") or HEAD["at"]
def note(n):
    return {"verb": "notes.create", "place": PLACE, "args": {"kind": "observation", "title": f"kestrel ledger page {n}", "text": f"the margin of page {n}: " + "words " * 20,
            "tags": ["ledger", f"page-{n % 7}"], "about": [], "overrides": {"extraction": None, "level": None, "retention": None, "archive_after_days": None},
            "source": "Observed", "written_from": [], "origin": None}}
def as_key(key, verb, args):
    t0 = time.monotonic()
    p = subprocess.run([PA, "call", verb, "--place", P, json.dumps(args)], capture_output=True, text=True, timeout=600,
                       env={"PATH": "/usr/bin:/bin", "ONEIRON_DOOR": SEAT, "ONEIRON_AS": key}, cwd=T)
    secs = time.monotonic() - t0
    try:
        out = json.loads(p.stdout)
    except ValueError:
        out = {}
    if p.returncode or out.get("answer") != "done":
        red(f"{verb} with the key {os.path.basename(key)}: {(p.stdout or p.stderr).strip()[-300:]}")
    return out["output"], secs
def lead_ask(text):
    p = subprocess.run(["bash", f"{HERE}/company_asks.sh", "ask", P, ROOM, OWNER, text], capture_output=True, text=True, timeout=300, cwd=T,
                       env={"PATH": "/usr/bin:/bin", "ONEIRON_PROGRAM": PA, "ONEIRON_DOOR": SEAT, "ONEIRON_AS": LEADKEY})
    got = [l.split(": ", 1)[1].strip() for l in p.stdout.splitlines() if l.startswith("asked: ")]
    if p.returncode or not got:
        red(f"the lead's ask '{text}': {(p.stdout + p.stderr).strip()[-300:]}")
    return got[0]
def load():
    return open("/proc/loadavg").read().split()[0]
def clock(key, verb, args):
    as_key(key, verb, args)
    times, outs = [], []
    for _ in range(RUNS):
        out, secs = as_key(key, verb, args)
        times.append(secs); outs.append(out)
    return statistics.median(times), times, outs
made = {"turns": 0, "notes": 0}
def fill(acts):
    notes, turns = acts // 2, acts - acts // 2
    calls([note(n) for n in range(made["notes"], notes)]); made["notes"] = max(made["notes"], notes)
    HEAD["at"] = (calls([{"verb": "talk.read.room", "place": PLACE, "args": {"room": ROOM, "after": None, "rows": 1, "order": "NewestFirst"}}])[0].get("output") or {}).get("head")
    for n in range(made["turns"], turns):
        moved(calls([post(f"the Owner's turn {n}: the kestrel ledger, page {n}")])[0])
    made["turns"] = max(made["turns"], turns)
seen = {}
for acts in (0, ACTS):
    t0 = time.monotonic()
    fill(acts)
    own = lead_ask("may the next margin page be published")
    filled = time.monotonic() - t0
    time.sleep(SETTLE)
    med_r, times_r, outs = clock(CARRIER, "talk.read.place_asks", {"room": ROOM})
    items = [(i["kind"], i["text"] if isinstance(i["text"], str) else json.dumps(i["text"])) for i in outs[0]["items"]]
    if any([(i["kind"], i["text"] if isinstance(i["text"], str) else json.dumps(i["text"])) for i in o["items"]] != items for o in outs):
        red(f"the read-out changed between its runs at {acts} acts")
    if own not in [i["id"] for i in outs[0]["items"]] or len(items) != 3:
        red(f"at {acts} acts the read-out holds {len(items)} open asks, not the first ask, the request and the stage's own ({own[:12]}): {items}")
    size_r = len(json.dumps(outs[0]))
    # The same asks in the same order read whole (the place's every turn: no room named) as by the room's index (row
    # m3-place-asks-read-by-its-ask-index, q164 condition 2): one run, not clocked.
    whole, _ = as_key(CARRIER, "talk.read.place_asks", {"room": None})
    if whole["items"] != outs[0]["items"]:
        red(f"at {acts} acts the asks read by the index differ from the asks read whole: {json.dumps(outs[0]['items'])[:300]} against {json.dumps(whole['items'])[:300]}")
    med_c, times_c, couts = clock(CARRIER, "talk.turn.carry_answer", {"room": ROOM, "ask": own, "text": "yes, publish the page"})
    size_c = len(json.dumps(couts[0]))
    seen[acts] = (med_r, items, size_r, med_c, size_c)
    print(f"stage of {acts} acts ({made['notes']} notes, {made['turns']} turns; filled in {filled:.1f} s, rested {SETTLE:g} s, load {load()}): "
          f"talk.read.place_asks median {med_r:.3f} s (runs {' '.join(f'{t:.3f}' for t in times_r)}), {len(items)} open asks, {size_r} bytes; "
          f"talk.turn.carry_answer median {med_c:.3f} s (runs {' '.join(f'{t:.3f}' for t in times_c)}), {size_c} bytes", flush=True)
(r0, i0, s0, c0, z0), (r1, i1, s1, c1, z1) = seen[0], seen[ACTS]
if [k for k, _ in i0] != [k for k, _ in i1] or s0 != s1:
    red(f"the open asks differ between the stages: {i0} ({s0} bytes) at 0 acts, {i1} ({s1} bytes) at {ACTS}")
if z0 != z1:
    red(f"the carried answer's size differs between the stages: {z0} bytes at 0 acts, {z1} at {ACTS}")
rr, rc = r1 / r0, c1 / c0
grows = [f"{v}: {a:.3f} s at 0 acts and {b:.3f} s at {ACTS} acts ({q:.2f} times, bound {BOUND})" for v, a, b, q in
         (("talk.read.place_asks", r0, r1, rr), ("talk.turn.carry_answer", c0, c1, rc)) if q > BOUND]
if grows:
    red("GROWS: " + "; ".join(grows))
print(f"asks read flat: green: the asks read-out and the carried answer take the same time in a year-old company as in a new one "
      f"(talk.read.place_asks {r0:.3f} s at 0 acts and {r1:.3f} s at {ACTS} acts, {rr:.2f} times; talk.turn.carry_answer {c0:.3f} s and {c1:.3f} s, "
      f"{rc:.2f} times; bound {BOUND}; the same {len(i0)} open asks at both, by the index as read whole)")
PY
