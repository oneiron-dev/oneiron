"""One room's provider measurements, written by its meter and read as the viewer."""

import json
import os
import subprocess
import sys


def require(condition):
    if not condition:
        raise ValueError


def encode(value):
    return json.dumps(value, sort_keys=True, allow_nan=False, separators=(",", ":"))


def permit(frame):
    request = f"go {frame['source']}\n".encode()
    try:
        with os.fdopen(int(os.environ["ONEIRON_CONTROL_FD"]), "r+b", buffering=0) as pipe:
            require(pipe.write(request) == len(request))
            line = pipe.readline()
    except OSError:
        raise ValueError from None
    require(line.endswith(b"\n") and line != b"stop\n")
    require(encode(json.loads(line.decode())) == encode(frame["revision"]))


class Seat:
    def __init__(self, frame):
        self.place = frame["place"]
        self.meter = frame["input"]["meter"]
        self.actor = None
        program = os.environ["ONEIRON_PROGRAM"]
        require(os.path.isabs(program))
        self.command = [program, "--as", os.environ["ONEIRON_AS"], "call"]
        require(self.call("vault.read")["vault"] == frame["vault"])

    def call(self, verb, args=None):
        result = subprocess.run(
            [*self.command, verb, "--place", encode(self.place), "--args-stdin"],
            input=encode(args).encode(), capture_output=True,
            env={"ONEIRON_DOOR": os.environ["ONEIRON_DOOR"]},
        )
        if not result.stdout:
            raise OSError
        reply = json.loads(result.stdout)
        require(result.returncode == 0 and reply["answer"] == "done")
        receipt = reply["receipt"]
        actor = receipt["actor"]
        require(receipt["place"] == self.place and actor["kind"] == "Person")
        require(self.actor is None or self.actor == actor["id"])
        self.actor = actor["id"]
        return reply["output"]

    def members(self, room):
        # A call's place can include narrower places. Require this exact room.
        rooms = self.call("scope.read_rooms")
        # An entry may also carry the room's kind, title and status.
        require(any(r["room"] == room and r["place"] == self.place and r["in_now"] is True
                    for r in rooms))
        roster = self.call("scope.read_roster", {
            "of": room, "within": {"from": None, "until": None}, "labels": False,
        })
        return {member["who"] for member in roster["members"] if member["in_now"]}

    def observation(self, note_id, pin):
        view = self.call("notes.brief.view", {"note": note_id})
        note = view["note"]
        require(note["kind"] == "observation" and note["note"] == note_id)
        require(note["writer"] == note["editor"] == self.meter)
        require(pin is not None and encode(note["pin"]) == encode(pin))
        row = self.call("memory.read_row", note["key"])["row"]
        require(row["place"] == self.place)
        return note["key"], json.loads(view["text"])

    def source(self, frame):
        key, body = self.observation(frame["source"], frame["revision"])
        require(body["meter"] == self.meter and body["lead"] == frame["lead"])
        return key

    def record(self, source_key, scope, readings):
        # One signed snapshot, not one release per account. Never store the input frame.
        created = self.call("notes.create", {
            "kind": "observation", "title": "Provider usage",
            "tags": [tag(scope)], "about": [scope["source"]],
            "text": encode({**scope, "readings": readings}),
            "overrides": {"extraction": "disabled"},
            "source": "Generated", "written_from": [source_key], "origin": None,
        })
        return [created["note"]]

    def latest(self, scope):
        notes = self.call("notes.list", {
            "kind": "observation", "tag": tag(scope), "about": scope["source"], "count": None,
        })
        # Notes lists newest first. A copied tag is not proof of authorship.
        newest = next((n for n in notes if n["writer"] == self.meter), None)
        require(newest is not None)
        _, body = self.observation(newest["note"], newest["pin"])
        require(all(body[key] == value for key, value in scope.items()))
        return body["readings"]


def tag(scope):
    return "usage:" + scope["source"] + ":" + encode(scope["revision"])


def number(value):
    require(type(value) in (int, float))
    return value


def used(period):
    if period is None or period.get("percent") is None:
        return None
    pct = number(period["percent"])
    require(0 <= pct <= 100 and period["kind"] in ("left", "used"))
    return 100 - pct if period["kind"] == "left" else pct


def public(reading):
    # Allow only public scalar facts, on both sides of Notes. No diagnostic objects,
    # identities from provider seats, or conversions from lease time.
    facts = {key: reading.get(key) for key in (
        "holder", "provider", "alias", "as_of_ms", "reset_ms", "lapse_ms",
        "credits", "units", "share", "estimate", "unmetered",
    )}
    for key in ("provider", "alias"):
        require(isinstance(facts[key], str) and facts[key].strip() and facts[key].isprintable())
    for key in ("as_of_ms", "reset_ms", "lapse_ms"):
        require(facts[key] is None or type(facts[key]) is int)
    for key in ("credits", "units", "share"):
        value = facts[key]
        require(value is None or type(value) in (int, float) or isinstance(value, str) and value.isprintable())
    for key in ("estimate", "unmetered"):
        require(type(facts[key]) is bool)
    return facts


def measurement(reading):
    return {**public(reading), "window_used_pct": used(reading.get("window")),
            "week_used_pct": used(reading.get("week"))}


def availability(row, max_age):
    if row["unmetered"]:
        return "unmetered"
    if row["age_s"] is not None and row["age_s"] > max_age:
        return "stale"
    if row["age_s"] is None or row["window_used_pct"] is row["week_used_pct"] is None:
        return "unavailable"
    return "estimate" if row["estimate"] else "available"


def account(reading, now, desk):
    row = public(reading)
    del row["holder"]
    date = row["as_of_ms"]
    row["age_s"] = None if date is None else (now - date) / 1000
    for key in ("window_used_pct", "week_used_pct"):
        pct = reading[key]
        require(pct is None or 0 <= number(pct) <= 100)
        row[key] = pct
    state = availability(row, desk["meter_age_s"])
    high = any(p is not None and p >= desk["meter_alert_used_pct"]
               for p in (row["window_used_pct"], row["week_used_pct"]))
    lapsed = row["lapse_ms"] is not None and row["lapse_ms"] <= now
    due = state in ("stale", "unavailable") or lapsed or (high and not row["unmetered"])
    return dict(row, availability=state, action_due=due)


def phone(row):
    def pct(value):
        return "unknown" if value is None else f"{value}% USED"

    parts = [f"{row['provider']} {row['alias']}", f"window {pct(row['window_used_pct'])}",
             f"week {pct(row['week_used_pct'])}", row["availability"],
             "action due" if row["action_due"] else "no action"]
    for key in ("age_s", "reset_ms", "lapse_ms", "credits", "units", "share"):
        if row[key] is not None:
            parts.append(f"{key} {row[key]}")
    return " | ".join(parts)


def report(readings, now, desk, members):
    rows = [account(r, now, desk) for r in readings if r["holder"] in members]
    rows.sort(key=lambda r: (not r["action_due"], r["provider"], r["alias"],
                             r["window_used_pct"] is None, r["window_used_pct"]))
    return {"phone": "\n".join(map(phone, rows)), "json": {"accounts": rows, "count": len(rows)}}


def run(op, frame):
    require({"refresh": "tick", "read": "read"}[op] == frame["phase"])
    data, desk = frame["input"], frame["settings"]["desk"]
    now = number(data["now_ms"])
    require(number(desk["meter_age_s"]) >= 0)
    require(0 <= number(desk["meter_alert_used_pct"]) <= 100)
    seat = Seat(frame)
    seat.source(frame)
    require(op == "read" or seat.actor == seat.meter)
    scope = {key: frame[key] for key in ("source", "revision", "room", "lead")}
    # Recheck after waiting: a grant, roster or pin may have changed at the fence.
    permit(frame)
    members = seat.members(frame["room"])
    require({seat.meter, frame["lead"]} <= members)
    source_key = seat.source(frame)
    if op == "refresh":
        readings = [measurement(r) for r in data["readings"] if r["holder"] in members]
        return seat.record(source_key, scope, readings)
    return [report(seat.latest(scope), now, desk, members)]


def main():
    try:
        refs = run(sys.argv[1], json.load(sys.stdin))
        print(encode(dict(state="done", refs=refs, reason="ok")))
    except (ValueError, TypeError, KeyError, AttributeError, IndexError, OverflowError):
        print(encode(dict(state="refused", refs=[], reason="not-authorized-or-invalid")))
    except OSError:
        print(encode(dict(state="unknown", refs=[], reason="door-unavailable")))
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
