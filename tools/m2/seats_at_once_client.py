"""seats_at_once_client.py: the eight seats of tools/m2/seats_at_once.sh, each in a thread of its own, started together.
Each seat holds only its key folder and the seats' side of the door on A, and speaks as tools/m2/attach.sh wires a lead:
the two hook lines (`hook start --query`, `hook end`, with ONEIRON_DOOR, ONEIRON_AS, ONEIRON_PLACE and ONEIRON_ROOM) and
its MCP server (`--as <key> mcp`, ONEIRON_DOOR and ONEIRON_PLACE), kept open for the three rounds. In a round each seat:
hook start; claims one row of the round's eight (tasks_take over MCP, the rows tried in the table's order, so the eight
race for each row; a take that loses must be a refusal naming the holder); two notes (notes_create); one edited
(memory_edit_document); the newest turn of its room (talk_read_room, NewestFirst, one row: its own open turn); hook end.
In the first round each seat also tries once to read the next seat's room, named at the place where that room is
(the seat's Grant reaches its own place and the table's, no other seat's), which must be refused. A barrier holds every
seat at a round's start, so the eight start each round together.
  python3 -I seats_at_once_client.py <plan.json>
plan: {"program", "door", "place" (the table's), "tmp", "seats": [{"person", "key", "room", "place" (its own)}], "rounds": [[task ids] per round], "secs"}
One JSON line on standard output: {"ok": true, "seats": [...]} with what each seat did, or {"ok": false, "why": <the first
answer that was not the expected one>}. Exit 0 or 1."""
import json
import os
import re
import subprocess
import sys
import threading
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from mcp_client import Red, Session, opened, whole  # noqa: E402
import mcp_client  # noqa: E402

mcp_client.NEEDED = ["tasks_take", "notes_create", "memory_edit_document", "talk_read_room"]
OPENED = "turn started with the vault's recall"
NOTE = {"kind": "observation", "tags": [], "about": [], "overrides": {"extraction": None, "level": None, "retention": None,
        "archive_after_days": None}, "source": "Observed", "written_from": [], "origin": None}


def main():
    plan = json.load(open(sys.argv[1]))
    program, door, place_text, secs = plan["program"], plan["door"], plan["place"], plan.get("secs", 120)
    place = json.loads(place_text)
    seats, rounds = plan["seats"], plan["rounds"]
    n = len(seats)
    barrier = threading.Barrier(n)
    results = [None] * n
    failed = []
    lock = threading.Lock()

    def env_of(seat, hook):
        e = {"PATH": "/usr/bin:/bin", "ONEIRON_DOOR": door, "ONEIRON_PLACE": seat["place"]}
        if hook:
            e.update({"ONEIRON_AS": seat["key"], "ONEIRON_ROOM": seat["room"]})
        return e

    def hook(seat, word, args, stdin=""):
        t0 = time.monotonic()
        p = subprocess.run([program, "hook", word] + args, input=stdin, capture_output=True, text=True, timeout=secs,
                           env=env_of(seat, True), cwd=plan["tmp"])
        took = time.monotonic() - t0
        said = [line for line in p.stderr.splitlines() if line.startswith("oneiron hook:")]
        if p.returncode != 0 or said:
            raise Red(f"hook {word} gave exit {p.returncode}: {' '.join((said[0] if said else p.stderr + p.stdout).split())[:300]}")
        return p.stdout, took

    def seat_run(i):
        seat, me = seats[i], seats[i]["person"]
        own = json.loads(seat["place"])
        other = seats[(i + 1) % n]
        did = {"seat": i + 1, "person": me, "rounds": []}
        s = None
        try:
            s = Session(["env", "-i"] + [f"{k}={v}" for k, v in env_of(seat, False).items()] + [program, "--as", seat["key"], "mcp", "--reply-view", "whole"], secs)
            opened(s, f"seat {i + 1}'s MCP server")
            for r, rows in enumerate(rounds, 1):
                barrier.wait(timeout=secs * 4)
                if failed:
                    return
                at = f"seat {i + 1} in round {r}"
                words = f"round {r} of seat {i + 1}: which row is mine and what did I write"
                recall, start = hook(seat, "start", ["--query", words])
                held, lost = None, []
                for row in rows:
                    a = s.call("tasks_take", {"task": row}, place)
                    if not a.get("isError"):
                        out = whole(s, a, f"{at}: tasks_take of the row {row[:12]}")
                        actor = ((out.get("receipt") or {}).get("actor") or {}).get("id")
                        if out.get("answer") != "done" or actor != me or (out.get("output") or {}).get("state") != "Taken":
                            raise Red(f"{at}: tasks_take of the row {row[:12]} answered neither a refusal nor done and Taken as the seat: {json.dumps(out)[:300]}")
                        held = row
                        break
                    text = a["content"][0]["text"]
                    m = re.search(r"taken by ([0-9a-f]+) at [0-9]+ \(try ([0-9]+)\)", text)
                    if "tasks.not_holder" not in text or not m:
                        raise Red(f"{at}: tasks_take of the row {row[:12]} that lost was not a clean refusal naming the holder: {' '.join(text.split())[:300]}")
                    if m.group(1) == me:
                        raise Red(f"{at}: tasks_take of the row {row[:12]} was refused as taken by the seat itself: {text[:300]}")
                    lost.append([row, m.group(1), int(m.group(2))])
                if held is None:
                    raise Red(f"{at}: no row of the round's {len(rows)} was taken by the seat; each refused: {json.dumps(lost)[:300]}")
                notes = []
                for k in (1, 2):
                    text = f"seat {i + 1} wrote this in round {r} (note {k}) while holding row {held}"
                    made = s.done("notes_create", dict(NOTE, title=f"Seat {i + 1}, round {r}, note {k}", text=text), own, me)
                    notes.append({"note": made["note"], "text": text})
                edited = f"seat {i + 1} edited this in round {r}: the row it held is {held}"
                s.done("memory_edit_document", {"entity": notes[0]["note"], "offset": 0, "remove": len(notes[0]["text"]),
                                                "insert": edited, "source": "Observed", "written_from": []}, own, me)
                notes[0]["text"] = edited
                page = s.done("talk_read_room", {"room": seat["room"], "after": None, "rows": 1, "order": "NewestFirst"}, own, me)
                turns = page.get("turns") or []
                if len(turns) != 1 or turns[0]["row"]["author"] != me or turns[0]["end"] != "Incomplete" \
                        or not (turns[0]["messages"][0].get("text") or "").startswith(OPENED):
                    plain = s.call("talk_read_room", {"room": seat["room"], "after": None, "rows": None, "order": None}, own)
                    raise Red(f"{at}: the newest turn of its room is not the turn its hook start opened, as the seat: {json.dumps(page)[:300]} (read in the room's order: {' '.join(plain['content'][0]['text'].split())[:400]}; its hook start printed {len(recall.splitlines())} lines)")
                opened_turn = turns[0]["turn"]
                if r == 1:
                    a = s.call("talk_read_room", {"room": other["room"], "after": None, "rows": None, "order": None}, json.loads(other["place"]))
                    if not a.get("isError"):
                        raise Red(f"{at}: its try to read seat {(i + 1) % n + 1}'s room {other['room'][:12]} was answered: {a['content'][0]['text'][:300]}")
                    did["refused_other_room"] = " ".join(a["content"][0]["text"].split())[:160]
                kept, end = hook(seat, "end", [], f"asked: {words}\ndone and said: held row {held}, wrote two notes, edited one\n")
                if not kept.startswith("kept turn "):
                    raise Red(f"{at}: hook end kept no turn: {kept[:300]}")
                turn = kept.split()[2]
                if turn != opened_turn:
                    raise Red(f"{at}: hook end kept the turn {turn}, not the turn {opened_turn} its hook start opened")
                did["rounds"].append({"round": r, "held": held, "lost": lost, "notes": notes, "turn": turn,
                                      "start": round(start, 2), "end": round(end, 2)})
            results[i] = did
        except Exception as e:  # noqa: BLE001 - the first unexpected answer is the line
            why = str(e) if isinstance(e, Red) else f"seat {i + 1}: {type(e).__name__}: {e}"
            with lock:
                failed.append(why)
            barrier.abort()
        finally:
            if s:
                s.close()

    threads = [threading.Thread(target=seat_run, args=(i,)) for i in range(n)]
    for t in threads:
        t.start()
    for t in threads:
        t.join()
    real = [f for f in failed if "BrokenBarrierError" not in f]
    if failed:
        print(json.dumps({"ok": False, "why": (real or failed)[0]}))
        return 1
    print(json.dumps({"ok": True, "seats": results}))
    return 0


if __name__ == "__main__":
    sys.exit(main())
