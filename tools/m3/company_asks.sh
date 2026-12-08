#!/usr/bin/env bash
# company_asks.sh: A COMPANY'S ASKS TO THE OWNER AND ITS TURN'S REQUESTS, READ OUT BY ONE COMMAND AND ANSWERED BY ONE (row
# m3-asks-and-requests-read-out; q74 (4) and (5)): the vault HOLDS them, a carrier outside it READS them and brings the
# answers in; nothing here reaches a phone, starts a job, fetches or publishes. Everything is the talk pack's turns in the
# company's room and the notes pack's notes at its place, through the door of ONEIRON_DOOR with the program of
# ONEIRON_PROGRAM (else M1_PROGRAM), the key the door or ONEIRON_AS gives:
#   ask <place> <room> <owner> <text>      the lead (its own key): a turn in its room addressed to the Owner (talk.turn.post);
#                                           the move-in carries ASK-THE-OWNER.md in the same way
#   request <place> <kind> <text>          the lead: a request of a kind (fetch, job, queue-order, publish, picture) at its
#                                           place: a note of kind observation tagged request and request-<kind>
#   read <place> <room>                    READ ONLY (the carrier, with its own key of tools/m3/carrier.sh, or the Owner
#                                           with his): the room's open asks (turns addressed to the Owner that no answer
#                                           names) and the place's open requests (talk.read.place_asks), oldest first, one line each:
#                                           "<id><TAB><kind><TAB><at, ms><TAB><its first line>"; the kind of an ask is ask.
#                                           Nothing open: no line
#   answer <place> <room> <id> <text>      the carrier (the Owner's key): the answer as ONE turn of his in the lead's room,
#                                           addressed to who asked, its first line "answer to <ask|request> <id> (<kind>):
#                                           <what it answers>"; an ask's answer names the ask's message (talk's answers), so
#                                           the ask is open no more; a request is open no more once such a turn names it.
#                                           Refused by name: "refused: asks.unknown_id: ..." (no ask or request of that id at
#                                           the place) and "refused: asks.answered_already: ..." (it was answered).
#                                           With ONEIRON_AS (a carrier's key of tools/m3/carrier.sh): its own verb
#                                           talk.turn.carry_answer, the answer CARRIED, "carried, not signed by the Owner"
#                                           (q84); a second answer is a new carried turn; no ask of that id: talk.not_an_ask
# Exit 0, 1 (refused, or a call refused), 2 usage.
set -uo pipefail
[ $# -ge 2 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
exec python3 -I - "$@" <<'PY'
import json, os, subprocess, sys
KINDS = ("fetch", "job", "queue-order", "publish", "picture")
verb, place, rest = sys.argv[1], sys.argv[2], sys.argv[3:]
program = os.environ.get("ONEIRON_PROGRAM") or os.environ.get("M1_PROGRAM")
need = {"ask": 3, "request": 2, "read": 1, "answer": 3}
if not program or verb not in need or len(rest) != need[verb] or (verb == "request" and rest[0] not in KINDS):
    print("usage: company_asks.sh ask <place> <room> <owner> <text> | request <place> <" + "|".join(KINDS) + "> <text> | read <place> <room> | answer <place> <room> <id> <text>", file=sys.stderr); sys.exit(2)
def call(name, args, ok=True):
    p = subprocess.run([program, "call", name, "--place", place, json.dumps(args, ensure_ascii=False)], capture_output=True, text=True, timeout=120)
    try:
        out = json.loads(p.stdout)
    except ValueError:
        out = {}
    if p.returncode or out.get("answer") != "done":
        if not ok: return None
        print(f"company asks: {name} refused: {(p.stdout or p.stderr).strip()[:300]}", file=sys.stderr); sys.exit(1)
    return out
def one_line(s, n=200):
    s = " ".join((s or "").split())
    return s if len(s) <= n else s[:n - 1] + "…"
def head_of(room):
    return call("talk.read.room", {"room": room, "after": None, "rows": 1, "order": "NewestFirst", "limit": 0})["output"].get("head")
def post(room, text, to, answers=None):
    args = {"placing": {"room": room, "thread": None, "head": head_of(room), "answers": answers, "addressed": [{"Person": to}],
            "once_for": None, "continues": None, "regenerates": None, "started_session": None},
            "parts": [{"text": text, "quote": None}], "end": "Complete"}
    return call("talk.turn.post", args)["output"]
if verb == "ask":
    room, owner, text = rest
    print("asked:", post(room, text, owner).get("turn")); sys.exit(0)
if verb == "request":
    kind, text = rest
    args = {"kind": "observation", "title": f"request {kind}: {one_line(text, 120)}", "text": text, "tags": ["request", f"request-{kind}"], "about": [],
            "overrides": {"extraction": None, "level": None, "retention": None, "archive_after_days": None}, "source": "Observed", "written_from": [], "origin": None}
    print("requested:", call("notes.create", args)["output"]["note"]); sys.exit(0)
room = rest[0]
if verb == "read":
    # the carrier's own verb (row m3-carrier-reads-are-verbs-of-their-own): every open ask and open request at this ONE
    # place, read inside the vault; a row the reader is not shown (a held ask) is in no line
    for i in call("talk.read.place_asks", {"room": room})["output"]["items"]:
        print(f"{i['id']}\t{i['kind']}\t{i['at']}\t{one_line(i['text'])}")
    sys.exit(0)
if verb == "answer" and os.environ.get("ONEIRON_AS"):
    # a carrier's key (row m3-carried-answer-on-one-ask; q84): the Owner's answer CARRIED by its own verb, a turn of the
    # carrier's marked Carried, shown as carried, not signed by the Owner; it confers no standing
    id_, text = rest[1], rest[2]
    out = call("talk.turn.carry_answer", {"room": room, "ask": id_, "text": text})["output"]
    print(f"answered: carried {id_} by turn {out.get('turn')} (carried, not signed by the Owner)"); sys.exit(0)
room = rest[0]
# the room's turns as headers, oldest first, page by page: who said what first (an answer's first line names its id)
answered, turns_here, after = {}, set(), None
while True:
    page = call("talk.read.room", {"room": room, "after": after, "rows": 200, "order": "OldestFirst", "limit": 400})["output"]
    for t in page.get("turn_headers") or page.get("turns") or []:
        turns_here.add(t["turn"])
        first = ((t.get("messages") or [{}])[0].get("text") or "").split("\n", 1)[0]
        for what in ("ask", "request"):
            mark = f"answer to {what} "
            if first.startswith(mark):
                answered.setdefault(first[len(mark):].split(" ", 1)[0], (t["turn"], t.get("seat")))
    after = page.get("next_after")
    if not after: break
reads = call("talk.read.asks", None)
me = reads["receipt"]["actor"]["id"]
items = []   # (at, id, kind, first line, asker, the message an answer names)
for a in reads["output"]["asks"]:
    if a["room"] != room: continue
    items.append((a["at"], a["turn"], "ask", one_line(a["text"]), a["asker"], (a["messages"] or [None])[0]))
requests = {}
for n in call("notes.list", {"kind": None, "tag": "request", "about": None, "count": None})["output"]:
    kinds = [t[len("request-"):] for t in n["tags"] if t.startswith("request-") and t[len("request-"):] in KINDS]
    if "request" not in n["tags"] or not kinds: continue
    requests[n["note"]] = n
    by = answered.get(n["note"])
    if by and by[1] != n["writer"]: continue
    items.append((n["written"], n["note"], kinds[0], one_line(n["title"].split(": ", 1)[-1]), n["writer"], None))
items.sort(key=lambda i: (i[0], i[1]))
if verb == "read":
    for at, id_, kind, line, _, _ in items:
        print(f"{id_}\t{kind}\t{at}\t{line}")
    sys.exit(0)
id_, text = rest[1], rest[2]
item = next((i for i in items if i[1] == id_), None)
if item is None:
    if id_ in answered or id_ in requests or id_ in turns_here:
        print(f"company asks: refused: asks.answered_already: {id_} is answered" + (f" (turn {answered[id_][0]})" if id_ in answered else "") + "; it is open no more"); sys.exit(1)
    print(f"company asks: refused: asks.unknown_id: {id_} is no open ask or request at this place"); sys.exit(1)
at, id_, kind, line, asker, message = item
what = "ask" if kind == "ask" else "request"
turn = post(room, f"answer to {what} {id_} ({kind}): {line}\n\n{text}", asker, message).get("turn")
print(f"answered: {what} {id_} ({kind}) by turn {turn}")
PY
