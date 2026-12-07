"""team_restart_check.py: the Owner's read of each seat's own room after one phase of team_restart.sh.
  python3 -I team_restart_check.py <seats.jsonl> <phase:start|end> <tmp>
Each line of seats.jsonl: {"person","room","place","ask","said"}. The rooms are read by the shell into
<tmp>/room<N>. The turn the seat's start opened is in <tmp>/start<N>.json (the client's seat line) and the turn its
end kept in <tmp>/end<N>.json. One JSON line: {"ok":true,"seats":N,"turns":N} or {"ok":false,"why":...}; exit 0/1.
"""
import json
import pathlib
import sys

OPENED = "turn started with the vault's recall"


def flat(text):
    return " ".join((text or "").split())


def main():
    seats_path, phase, tmp = sys.argv[1], sys.argv[2], pathlib.Path(sys.argv[3])
    seats = [json.loads(line) for line in open(seats_path) if line.strip()]
    says = []
    for n, seat in enumerate(seats, 1):
        p = tmp / ("room%d" % n)
        try:
            d = json.load(open(p))
        except Exception as e:  # noqa: BLE001
            print(json.dumps({"ok": False, "why": "seat %d's room does not read as JSON: %s" % (n, e)}))
            return 1
        if d.get("answer") != "done":
            print(json.dumps({"ok": False, "why": "seat %d's room read did not answer done: %s" % (n, json.dumps(d)[:300])}))
            return 1
        turns = [t for t in d["output"]["turns"] if t["row"]["author"] == seat["person"]]
        text = lambda t: flat(" ".join(m.get("text") or "" for m in t["messages"]))
        show = lambda t: json.dumps({"turn": t["turn"][:12], "end": t["end"], "row.end": t["row"]["end"],
                                     "text": text(t)[:240]}, ensure_ascii=False)
        if len(turns) != 1:
            print(json.dumps({"ok": False, "why": "seat %d's room holds %d turns of the seat, not one: %s" % (
                n, len(turns), "; ".join(show(t) for t in turns)[:900])}))
            return 1
        t = turns[0]
        if not text(t).startswith(OPENED):
            print(json.dumps({"ok": False, "why": "seat %d's turn is not one a hook start opened: %s" % (n, show(t))}))
            return 1
        if text(t).count(flat(seat["ask"])) != 1:
            print(json.dumps({"ok": False, "why": "seat %d's ask stands in its turn %d times, not once: %s" % (
                n, text(t).count(flat(seat["ask"])), show(t))}))
            return 1
        if phase == "start":
            if t["end"] != "Incomplete" or t["row"]["end"] != "Incomplete":
                print(json.dumps({"ok": False, "why": "seat %d's open turn does not read Incomplete (end %s, row end %s): %s" % (
                    n, t["end"], t["row"]["end"], show(t))}))
                return 1
            (tmp / ("opened%d" % n)).write_text(t["turn"] + "\n")
            says.append(t["turn"])
            continue
        kept = json.load(open(tmp / ("end%d.json" % n)))["turn"]
        if t["turn"] != kept:
            print(json.dumps({"ok": False, "why": "seat %d's end kept the turn %s, not the turn %s its start opened: %s" % (
                n, kept[:12], t["turn"][:12], show(t))}))
            return 1
        if t["end"] != "Complete" or t["row"]["end"] != "Complete":
            print(json.dumps({"ok": False, "why": "seat %d's turn does not read Complete after its end (end %s, row end %s): %s" % (
                n, t["end"], t["row"]["end"], show(t))}))
            return 1
        if text(t).count(flat(seat["said"])) != 1:
            print(json.dumps({"ok": False, "why": "seat %d's said stands in its turn %d times, not once: %s" % (
                n, text(t).count(flat(seat["said"])), show(t))}))
            return 1
        for other in seats:
            if other is not seat and flat(other["said"]) in text(t):
                print(json.dumps({"ok": False, "why": "seat %d's turn holds another seat's words: %s" % (n, show(t))}))
                return 1
        says.append(t["turn"])
    if len(set(says)) != len(says):
        print(json.dumps({"ok": False, "why": "two seats' rooms hold the same turn id: %s" % says}))
        return 1
    print(json.dumps({"ok": True, "seats": len(seats), "turns": len(says)}))
    return 0


if __name__ == "__main__":
    sys.exit(main())
