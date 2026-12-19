"""Jobs and grants: the Owner's daily phone digest with two watermarks (Item 45).

Run isolated, by path: python3 -I tools/house/jobs_grants/digest.py. The stage exports run(op, args, port)
and knows only what its port, the host's capability, gives it: context(), read(kind, ref), commit(kind, ref,
base_rev, data), handoff(kind, event_id, binding) and lookup(kind, event_id). No sibling or rack imports, no
files, no network, no database of its own. Run as a program, it serves one request over its standard streams
(see Port and main below).

compose  From one frozen build cutoff, one short phone envelope for the lead to present: the new or changed,
         checked, eligible, page-linked matches in (listing_cursor, cutoff] in profile rank then key order,
         and the separately filed open real-resident finds in (find_cursor, cutoff] by score, newest, then
         id; Item 45's 10 and 5 with their extra counts and 24 hour initial lookback. Nothing new in either
         part: no envelope and no stamp.
accept   Hands that very envelope on the lead's addressed route, or into the lead's custody by a coordinator,
         never as the Owner, and settles it only on a durable receipt that echoes the exact binding: confirmed
         acceptance advances the included cursors and the applicable stamp together; a proved durable quiet
         hold consumes the slot and records custody without counting as delivered; a reject advances nothing.
recover  Observes the counterparty's record of that handoff across interruption and pause. Never sends again.

The digest record (kind "digest") keeps the two independent cursors, the accepted day, the custody ref and
whether it was delivered, the handoffs not yet settled and the settled records.
"""

import datetime
import hashlib
import json
import math
import sys

OPS = ("compose", "accept", "recover")
PARTS = ("matches", "finds")
CURSORS = {"matches": "listing_cursor", "finds": "find_cursor"}
SHOWN = {"matches": "phone_matches", "finds": "phone_finds"}
LIMITS = {"phone_matches": 10, "phone_finds": 5, "initial_finds_hours": 24}
ARGS = ("day", "mode", "cutoff_ms", "inputs", "body")
MODES = {
    "compose": ("daily", "one-off", "preview", "no-sync"),
    "accept": ("daily", "one-off", "no-sync"),
    "recover": ("daily", "one-off", "no-sync"),
}
COMPOSE_INPUTS = ("pages", "matches", "finds", "digest")
HANDOFF = "digest"
RECEIPT = ("kind", "event_id", "binding", "ref", "status", "durable", "recoverable", "delivered")
MORE = {"matches": "jobs-grants/matches", "finds": "jobs-grants/finds"}
HELD_FAULTS = ("paused", "locked", "denied")
HOUR_MS = 3_600_000
SAFE = frozenset(" -&.,'()+/")
TOKEN = frozenset("_.:-")


class Refused(Exception):
    """The request, its authority or a record is not acceptable: nothing changes."""


class Conflict(Exception):
    """A pinned record or a binding changed under the stage: nothing is saved."""


class Held(Exception):
    """The port holds the call: nothing changes now."""


class Lost(Exception):
    """The port did not answer: nothing is known of the other side."""


def require(ok, why):
    if not ok:
        raise Refused(why)


def encode(value):
    return json.dumps(value, sort_keys=True, separators=(",", ":"), ensure_ascii=False,
                      allow_nan=False)


def hash_of(value):
    return hashlib.sha256(encode(value).encode("utf-8")).hexdigest()


def answer(status, reason, **handles):
    return {"status": status, "reason": reason,
            "outputs": {} if status == "refused" else handles, "data": None}


def text(value):
    return isinstance(value, str) and value != "" and value.isprintable()


def whole(value):
    return type(value) is int and 0 <= value < 2**53


def finite(value):
    return type(value) in (int, float) and math.isfinite(value)


def revision(value):
    return text(value) or whole(value)


def iso_day(value):
    try:
        return datetime.date.fromisoformat(value).isoformat() == value
    except (TypeError, ValueError):
        return False


def token(value):
    """An internal id fit for a stable anchor, as text; None otherwise."""
    if whole(value):
        value = str(value)
    if not isinstance(value, str) or not 0 < len(value) <= 128:
        return None
    return value if all(ch.isascii() and (ch.isalnum() or ch in TOKEN) for ch in value) else None


def call(method, *params):
    # A transport failure is not evidence of anything, and its detail stays private.
    try:
        return method(*params)
    except Exception as error:
        raise Lost("the port did not answer") from error


# ---- Authority: the port's context and the request. ----

def checked_context(port):
    c = call(port.context)
    require(isinstance(c, dict), "no context from the port")
    require(text(c.get("principal")) and text(c.get("lead")), "the context names no caller")
    if c.get("event_id") is not None:
        require(text(c["event_id"]), "the context names no event")
    if c.get("now_ms") is not None:
        require(whole(c["now_ms"]), "no trusted time")
    rights = c.get("rights")
    require(isinstance(rights, dict) and type(rights.get("paused")) is bool,
            "the rights are not stated")
    require(rights.get("digest") is True, "the digest right is not held")
    # Person ids are opaque. Only the enrolled lead speaks on an addressed route.
    # The port can grant another principal custody, not permission to address the Owner.
    require(c["principal"].casefold() != "owner", "never sent as the Owner")
    require(c["principal"] == c["lead"] or c.get("route") is None,
            "a coordinator may only take custody for the lead")
    residents_of(c)
    limits_of(c)
    route = c.get("route")
    if route is not None:
        require(isinstance(route, dict) and set(route) == {"kind", "from", "to"},
                "unknown or missing route fields")
        require(route["kind"] in ("addressed", "bus") and text(route["to"]),
                "invalid route")
        require(route["from"] == c["principal"], "the route is not the caller's")
    return c


def residents_of(c):
    """Who files real-resident finds: the right's list, or every resident filer when the right is plain."""
    held = c["rights"].get("residents")
    if held is None or held is False:
        return frozenset()
    if held is True:
        return True
    require(isinstance(held, list) and all(text(who) for who in held), "invalid residents right")
    return frozenset(held)


def limits_of(c):
    """Item 45's limits as the context gives them now, each defaulted on its own."""
    given = c.get("limits")
    given = {} if given is None else given
    require(isinstance(given, dict), "invalid limits")
    limits = {}
    for key, default in LIMITS.items():
        limits[key] = given.get(key, default)
        require(whole(limits[key]), "invalid limits")
    return limits


def checked_args(op, args, c):
    require(isinstance(args, dict) and set(args) <= set(ARGS), "unknown fields in the request")
    require({"day", "mode", "inputs"} <= set(args), "missing fields in the request")
    require(iso_day(args["day"]), "not a local ISO date")
    require(args["mode"] in MODES[op], "the digest does not serve this mode")
    cutoff = args.get("cutoff_ms")
    if op == "compose" or cutoff is not None:
        require(whole(cutoff), "invalid build cutoff")
    inputs = args["inputs"]
    require(isinstance(inputs, dict), "invalid inputs")
    if op == "compose":
        require("pages" in inputs and set(inputs) <= set(COMPOSE_INPUTS),
                "unknown or missing inputs")
    else:
        require(set(inputs) == {"envelope"}, "unknown or missing inputs")
    cleaned = {}
    for name, pin in inputs.items():
        if pin is None and op == "compose" and name != "pages":
            continue
        require(isinstance(pin, dict) and set(pin) == {"ref", "rev"}, "unknown or missing pin fields")
        allow_none_rev = op == "compose" and name == "digest" and pin["rev"] is None
        require(text(pin["ref"]) and (revision(pin["rev"]) or allow_none_rev), "invalid pin")
        if not allow_none_rev:
            cleaned[name] = pin
    unavailable_of(args)
    if "finds" in cleaned and not residents_of(c):
        # Without the residents right the whole source stays out, even of the port's reads.
        cleaned = {k: v for k, v in cleaned.items() if k != "finds"}
    return dict(args, inputs=cleaned)


def unavailable_of(args):
    body = args.get("body")
    body = {} if body is None else body
    require(isinstance(body, dict) and set(body) <= {"unavailable"}, "unknown body fields")
    parts = body.get("unavailable", [])
    require(isinstance(parts, list) and all(part in PARTS for part in parts),
            "invalid unavailable parts")
    return frozenset(parts)


# ---- Pinned reads and the digest record. ----

def is_record(reply):
    return (isinstance(reply, dict) and "status" not in reply and "data" in reply
            and text(reply.get("ref")) and revision(reply.get("rev")))


def status_of(reply):
    return reply.get("status") if isinstance(reply, dict) else None


def read_inputs(args, port):
    """Every pinned input, read once and checked against its pin, and the current digest record."""
    src = {}
    for logical, pin in args["inputs"].items():
        if logical == "digest":
            continue
        try:
            reply = call(port.read, logical, pin["ref"])
        except Lost:
            if logical == "envelope":
                raise
            reply = None  # that part fails alone
        moved = is_record(reply) and (reply["ref"], reply["rev"]) != (pin["ref"], pin["rev"])
        if moved or status_of(reply) == "conflict":
            raise Conflict("an input changed after it was pinned: nothing saved")
        src[logical] = reply
    src["digest"] = current_digest(port, args["inputs"].get("digest"))
    return src


def current_digest(port, pin):
    reply = call(port.read, "digest", None)
    status = status_of(reply)
    if status == "conflict":
        raise Conflict("the digest record changed: nothing saved")
    if status == "refused":
        raise Refused("the digest record was refused: nothing changes")
    if status == "held":
        reason = str(reply.get("reason", "")).lower() if isinstance(reply, dict) else ""
        if pin is not None or any(word in reason for word in HELD_FAULTS):
            raise Held("the port holds the digest record: nothing changes")
        record = {"ref": None, "rev": None, "data": None}
    elif is_record(reply):
        record = reply
    else:
        record = {"ref": None, "rev": None, "data": None}
    if pin is not None and (record["ref"], record["rev"]) != (pin["ref"], pin["rev"]):
        raise Conflict("the digest record changed after it was pinned: nothing saved")
    return record


def fresh_state():
    return {"listing_cursor": None, "find_cursor": None, "accepted_day": None,
            "custody_ref": None, "delivered": False, "accepted": None, "settled": {},
            "pending": {}, "one_offs": []}


def state_of(record):
    data = record.get("data") if isinstance(record, dict) else None
    if data is None:
        return fresh_state()
    require(isinstance(data, dict), "the digest record is not readable")
    state = {**fresh_state(), **data}
    if state["delivered"] is None:
        state["delivered"] = False
    readable = (all(state[cursor] is None or whole(state[cursor]) for cursor in CURSORS.values())
                and (state["accepted_day"] is None or iso_day(state["accepted_day"]))
                and (state["custody_ref"] is None or text(state["custody_ref"]))
                and type(state["delivered"]) is bool and isinstance(state["pending"], dict)
                and isinstance(state["settled"], dict)
                and isinstance(state["one_offs"], list) and all(map(text, state["one_offs"]))
                and (state["accepted"] is None or isinstance(state["accepted"], dict)))
    require(readable, "the digest record is not readable")
    return state


def handle_of(record):
    return {"ref": record["ref"], "rev": record["rev"]}


def confirmed(reply):
    if status_of(reply) is None and isinstance(reply, dict) and text(reply.get("ref")) \
            and revision(reply.get("rev")):
        return {"ref": reply["ref"], "rev": reply["rev"]}
    if status_of(reply) == "conflict":
        raise Conflict("a record changed under the stage: nothing saved")
    if status_of(reply) == "held":
        raise Held("the port holds the record: nothing saved")
    if status_of(reply) == "refused":
        raise Refused("the port refused the record: nothing saved")
    raise Lost("the record was not confirmed saved")


def saved(port, record, state):
    """The digest record committed on the revision it was read at; a moved record is a conflict."""
    handle = confirmed(call(port.commit, "digest", record["ref"], record["rev"], state))
    return dict(handle, data=state)


# ---- Compose: one short phone envelope for the lead to present. ----

def label(value, limit=60):
    if not isinstance(value, str):
        return ""
    kept = "".join(ch if ch.isalnum() or ch in SAFE else " " for ch in value)
    return " ".join(kept.split())[:limit].strip()


def line_of(fields, link):
    """Safe display fields and the internal anchor; nothing else of the row."""
    fields = fields if isinstance(fields, dict) else {}
    words = [word for word in (label(fields.get("title")), label(fields.get("company"))) if word]
    return ", ".join(words) + " " + link if words else link


def rows_of(record):
    data = record["data"]
    rows = data.get("rows") if isinstance(data, dict) else None
    return [row for row in rows if isinstance(row, dict)] if isinstance(rows, list) else None


def ordered(rows):
    """Selection order, one entry per anchor."""
    seen, kept = set(), []
    for _, anchor, line in sorted(rows, key=lambda row: row[0]):
        if anchor not in seen:
            seen.add(anchor)
            kept.append(line)
    return kept


def page_anchors(pages):
    """The fresh page's anchors, or None and an explicit missing or stale note."""
    data = pages["data"] if is_record(pages) else None
    if not isinstance(data, dict) or not isinstance(data.get("anchors"), dict) \
            or type(data.get("stale", False)) is not bool:
        return None, "Matches page missing: matches wait for the next page"
    if data.get("stale", False):
        generation = token(data.get("generation"))
        named = f" (previous generation {generation})" if generation else ""
        return None, f"Matches page stale{named}: matches wait for the next page"
    return data["anchors"], ""


def match_rows(a, record, state, pages):
    anchors, note = page_anchors(pages)
    rows = rows_of(record)
    if anchors is None or rows is None:
        return [], note or "Matches unavailable: they wait for the next digest"
    low, cutoff, chosen = state["listing_cursor"], a["cutoff_ms"], []
    for row in rows:
        row_id = token(row.get("row_id"))
        changed = row.get("changed_ms")
        rank, key = row.get("rank"), row.get("key")
        if (row.get("open", True) is not True or row.get("checked") != "open"
                or row.get("eligible", True) is not True):
            continue
        if row_id is None or anchors.get(row_id) != "#row-" + row_id:
            continue
        if not whole(changed) or not (low is None or changed > low) or changed > cutoff:
            continue
        if not finite(rank) or not (text(key) or whole(key)):
            continue
        order = (rank, (0, key, "") if whole(key) else (1, 0, key))
        chosen.append((order, row_id, line_of(row.get("fields"), "#row-" + row_id)))
    return ordered(chosen), ""


def find_rows(a, c, record, state):
    who, rows = residents_of(c), rows_of(record)
    if not who:
        return [], ""
    if rows is None:
        return [], "Finds unavailable: they wait for the next digest"
    cutoff, low = a["cutoff_ms"], state["find_cursor"]
    if low is None:
        low = cutoff - limits_of(c)["initial_finds_hours"] * HOUR_MS
    chosen = []
    for row in rows:
        find_id, score = token(row.get("id")), row.get("score")
        at = row.get("at_ms") if row.get("at_ms") is not None else row.get("filed_ms")
        is_open = row.get("status") == "open" if "status" in row else row.get("open") is True
        if row.get("source") != "resident" or not is_open or find_id is None:
            continue
        if not text(row.get("actor")) or (who is not True and row["actor"] not in who):
            continue
        if not whole(at) or not low < at <= cutoff or not finite(score):
            continue
        chosen.append(((-score, -at, find_id), find_id,
                       line_of(row.get("fields"), "#find-" + find_id)))
    return ordered(chosen), ""


def waiting_cursors(state):
    """The cursors of parts whose earlier handoff is not settled yet."""
    return {cursor for entry in state["pending"].values() for cursor in entry["high_waters"]}


def part_rows(part, a, c, src, state):
    """The part's entries in selection order, and a note when it fails: a failed part fails alone."""
    name = part.capitalize()
    if part in unavailable_of(a):
        return [], f"{name} unavailable: they wait for the next digest"
    if part not in src:
        return [], ""
    if CURSORS[part] in waiting_cursors(state):
        return [], f"{name} wait for an earlier digest's receipt"
    if not is_record(src[part]):
        return [], f"{name} unavailable: they wait for the next digest"
    if part == "matches":
        return match_rows(a, src[part], state, src.get("pages"))
    return find_rows(a, c, src[part], state)


def stamp_used(a, c, state):
    """The answer when the applicable stamp is used or its handoff is outstanding, else None."""
    if a["mode"] == "one-off":
        event = c.get("event_id")
        require(text(event), "a one-off requires an event id")
        if event in state["one_offs"]:
            return answer("done", "this one-off is already accepted: nothing composed")
        if event in state["pending"]:
            return answer("held", "this one-off's handoff is outstanding: recover it, never re-send")
        return None
    day = state["accepted_day"]
    if day is not None and a["day"] <= day:
        return answer("done", "the day's digest is already accepted: nothing composed")
    for entry in state["pending"].values():
        if entry["mode"] != "one-off" and entry["day"] == a["day"]:
            return answer("held", "the day's handoff is outstanding: recover it, never re-send")
    return None


def scope_of(c, waters):
    # Bind the host's place, desk and resident grant without exposing them on the phone.
    scope = {key: c.get(key) for key in ("vault", "place", "room", "lead")}
    if "find_cursor" in waters:
        residents = residents_of(c)
        require(residents, "the residents right is not held")
        scope["residents"] = True if residents is True else sorted(residents)
    return hash_of(scope)


def addressee(c):
    route = c.get("route")
    if route is not None and route["kind"] == "addressed":
        return hash_of(route["to"])
    return None


def handoff_event_id(a, c):
    if a["mode"] == "one-off":
        return c["event_id"]
    # The place scopes the Owner; different compose runs and routes share one daily slot.
    return hash_of([c.get("vault"), c.get("place"), a["day"]])


def envelope_of(a, c, state, parts, notes):
    limits = limits_of(c)
    entries, sections, pictures, since, waters = [], [], [], {}, {}
    for part, rows in parts:
        shown = rows[:limits[SHOWN[part]]]
        entries.extend(shown)
        sections.append({"part": part, "shown": len(shown), "extra": len(rows) - len(shown),
                         "more": MORE[part]})
        pictures.append({"part": part, "count": len(rows)})
        since[CURSORS[part]] = state[CURSORS[part]]
        waters[CURSORS[part]] = a["cutoff_ms"]
    return {"kind": HANDOFF, "event_id": handoff_event_id(a, c),
            "scope": scope_of(c, waters), "addressee": addressee(c),
            "day": a["day"], "mode": a["mode"], "cutoff_ms": a["cutoff_ms"],
            "since": since, "high_waters": waters, "header": "Jobs and grants " + a["day"],
            "entries": entries, "sections": sections, "notes": notes, "pictures": pictures}


def compose(a, c, src, port):
    state = state_of(src.get("digest"))
    used = stamp_used(a, c, state)
    if used is not None:
        return used
    parts, notes = [], []
    for part in PARTS:
        rows, note = part_rows(part, a, c, src, state)
        if note:
            notes.append(note)
        if rows:
            parts.append((part, rows))
    if "matches" not in src and "matches" not in unavailable_of(a) and "pages" in src:
        _, page_note = page_anchors(src.get("pages"))
        if page_note and page_note not in notes:
            notes.append(page_note)
    if not parts:
        if any(status_of(src.get(kind)) == "held" for kind in ("pages", "matches", "finds")):
            return answer("held", "an input is held: nothing composed")
        if any(CURSORS[part] in waiting_cursors(state) for part in PARTS if part in src):
            return answer("held", "a part waits for an earlier digest's receipt: nothing composed")
        return answer("done", "nothing new: no send and no stamp")
    envelope = envelope_of(a, c, state, parts, notes)
    handle = confirmed(call(port.commit, "envelope", None, None, envelope))
    return answer("done", "composed for the lead to present", envelope=handle)


# ---- Accept and recover: the handoff and its settlement. ----

def sending_route(c):
    """The lead's addressed route, or a coordinator's scoped custody for the lead; never the Owner's."""
    route, principal, lead = c.get("route"), c["principal"], c["lead"]
    if principal != lead:
        # checked_context verified a scoped grant and no outgoing route.
        return {"kind": "custody", "from": principal, "to": lead}
    require(route is not None and route["kind"] == "addressed" and route["to"] != principal,
            "the lead needs an addressed route")
    return dict(route)


def handed(a, src):
    """The pinned envelope: a digest envelope of this day and mode."""
    record = src.get("envelope")
    if status_of(record) == "held":
        raise Held("the port holds the envelope: nothing changes")
    require(is_record(record), "the envelope cannot be read")
    envelope = record["data"]
    require(isinstance(envelope, dict) and envelope.get("kind") == HANDOFF
            and text(envelope.get("event_id")), "not a digest envelope")
    waters = envelope.get("high_waters")
    require(isinstance(waters, dict) and waters and set(waters) <= set(CURSORS.values())
            and all(whole(water) for water in waters.values()), "not a digest envelope")
    require(envelope.get("day") == a["day"], "another day's envelope is not accepted")
    require(envelope.get("mode") == a["mode"], "the envelope was composed for another mode")
    cutoff = envelope.get("cutoff_ms")
    if not whole(cutoff) or any(water != cutoff for water in waters.values()):
        raise Conflict("the envelope no longer has one build cutoff")
    return envelope, handle_of(record)


def binding_of(c, envelope, pin):
    """The exact envelope, its included high waters, its day and the route it is handed on."""
    route = sending_route(c)
    if envelope.get("scope") != scope_of(c, envelope["high_waters"]):
        raise Conflict("the scope changed after composition")
    if (route["kind"] == "addressed" and envelope["addressee"] is not None
            and envelope["addressee"] != addressee(c)):
        raise Conflict("the addressee changed after composition")
    return {"day": envelope["day"], "route": route, "hash": hash_of(envelope),
            "envelope": pin, "high_waters": envelope["high_waters"]}


def same_binding(entry, mark):
    if entry.get("binding") != mark:
        raise Conflict("another binding for this event: nothing handed on")


def accepted_entry(state, event):
    found = state["settled"].get(event)
    if isinstance(found, dict):
        return found
    last = state["accepted"]
    return last if isinstance(last, dict) and last.get("event_id") == event else None


def unused(state, envelope):
    """A new handoff: its stamp unused, the cursors where the envelope started, no part waiting."""
    if envelope["mode"] == "one-off":
        require(envelope["event_id"] not in state["one_offs"], "this one-off is already accepted")
    else:
        day = state["accepted_day"]
        require(day is None or envelope["day"] > day, "the day's digest is already accepted")
        for entry in state["pending"].values():
            if entry["mode"] != "one-off" and entry["day"] == envelope["day"]:
                raise Held("the day's other handoff is outstanding: recover it, never re-send")
    since = envelope.get("since")
    since = since if isinstance(since, dict) else {}
    if any(state[cursor] != since.get(cursor) for cursor in envelope["high_waters"]):
        raise Conflict("the digest moved since this envelope was composed: compose again")
    if waiting_cursors(state) & set(envelope["high_waters"]):
        raise Held("an included part waits for an earlier receipt")


def binding_mismatch(reply, envelope, mark):
    """True when a counterparty receipt names a mismatched kind, event id or binding."""
    receipt = reply.get("receipt") if isinstance(reply, dict) else None
    if not isinstance(receipt, dict) or not set(RECEIPT) <= set(receipt):
        return False
    if receipt["kind"] != envelope["kind"] or receipt["event_id"] != envelope["event_id"]:
        return True
    try:
        return hash_of(receipt["binding"]) != mark
    except (TypeError, ValueError, RecursionError):
        return True


def proven(reply, envelope, mark):
    """The counterparty's durable receipt for exactly this handoff, or None: a changed hash, route or
    day, another event or item, or a HELD string proves nothing."""
    receipt = reply.get("receipt") if isinstance(reply, dict) else None
    if not isinstance(receipt, dict) or not set(RECEIPT) <= set(receipt):
        return None
    status, ref = receipt["status"], receipt["ref"]
    flags = (receipt["durable"], receipt["recoverable"], receipt["delivered"])
    if status not in ("done", "held") or reply.get("status") != status:
        return None
    if receipt["kind"] != envelope["kind"] or receipt["event_id"] != envelope["event_id"]:
        return None
    if not text(ref) or any(type(flag) is not bool for flag in flags):
        return None
    if reply.get("ref") is not None and reply.get("ref") != ref:
        return None
    try:
        if hash_of(receipt["binding"]) != mark:
            return None
    except (TypeError, ValueError, RecursionError):
        return None
    durable, recoverable, delivered = flags
    if status == "done" and durable and delivered:
        return {"status": "done", "ref": ref, "delivered": True}
    if status == "held" and durable and recoverable and not delivered:
        return {"status": "held", "ref": ref, "delivered": False}
    return None


def advanced(state, envelope):
    """The included cursors, moved to the envelope's high waters; never back."""
    cursors = {}
    for cursor, water in envelope["high_waters"].items():
        cursors[cursor] = water if state[cursor] is None else max(state[cursor], water)
    return cursors


def applied(state, envelope, mark, pin, proof):
    """The included cursors and the applicable stamp advance together on confirmed acceptance. A proved
    durable quiet hold consumes the slot and records custody without counting as delivered."""
    # Recovery must check the stamp too. Only this binding's own reservation may be ignored.
    pending = {k: v for k, v in state["pending"].items() if k != envelope["event_id"]}
    new = dict(state, pending=pending)
    unused(new, envelope)
    new.update(advanced(state, envelope))
    if envelope["mode"] == "one-off":
        new["one_offs"] = sorted({*state["one_offs"], envelope["event_id"]})
    else:
        new["accepted_day"] = envelope["day"]
    new["custody_ref"], new["delivered"] = proof["ref"], proof["delivered"]
    entry = {"event_id": envelope["event_id"], "binding": mark, "envelope": pin,
             "status": proof["status"], "ref": proof["ref"],
             "day": envelope["day"], "mode": envelope["mode"]}
    new["accepted"] = entry
    new["settled"] = {**state["settled"], envelope["event_id"]: entry}
    return new


def settled(status, record):
    if status == "held":
        return answer("held", "held quietly in durable custody: the slot is used, not delivered",
                      digest=handle_of(record))
    return answer("done", "delivered: the included cursors and the stamp advanced together",
                  digest=handle_of(record))


def mark_pending(port, record, state, envelope, mark, pin):
    """Records an unsettled handoff so later calls only look it up and never re-send it."""
    event = envelope["event_id"]
    if event in state["pending"]:
        return record
    unused(state, envelope)
    entry = {"day": envelope["day"], "mode": envelope["mode"], "binding": mark,
             "high_waters": envelope["high_waters"], "envelope": pin}
    new_state = dict(state, pending={**state["pending"], event: entry})
    return saved(port, record, new_state)


def settle(port, record, state, envelope, mark, pin, reply, paused=False):
    proof = proven(reply, envelope, mark)
    if paused:
        return answer("held", "paused: the counterparty's record is observed, not applied")
    if proof is not None:
        record = saved(port, record, applied(state, envelope, mark, pin, proof))
        return settled(proof["status"], record)
    status, event = status_of(reply), envelope["event_id"]
    if status in ("refused", "conflict"):
        # Nothing under this binding is in the counterparty's custody: clear any pending mark, advance nothing.
        if event in state["pending"]:
            pending = {k: v for k, v in state["pending"].items() if k != event}
            saved(port, record, dict(state, pending=pending))
        if status == "refused":
            return answer("refused", "the counterparty refused the digest: nothing advanced")
        return answer("conflict", "the counterparty holds another binding for this event")
    if binding_mismatch(reply, envelope, mark):
        return answer("conflict", "the counterparty's receipt does not match this binding")
    # Also retain an unproved handoff discovered by recovery without a prior reservation.
    mark_pending(port, record, state, envelope, mark, pin)
    if status == "held":
        return answer("held", "held without a durable receipt: nothing advanced")
    return answer("unknown", "no durable receipt for this handoff: nothing advanced, never re-sent")


def looked_up(port, record, state, envelope, mark, pin, paused=False):
    """The counterparty's record of this very handoff, read back; nothing is ever handed on again."""
    reply = call(port.lookup, envelope["kind"], envelope["event_id"])
    # The process may have stopped after handoff but before recording the lost ack.
    # Even an empty lookup cannot establish that the envelope was never sent.
    return settle(port, record, state, envelope, mark, pin, reply, paused=paused)


def released(port, record, state, envelope, mark, paused=False):
    """A quietly held item may be released: that same item, delivered, updates delivered and
    composes nothing new."""
    held = accepted_entry(state, envelope["event_id"])
    try:
        proof = proven(call(port.lookup, envelope["kind"], envelope["event_id"]), envelope, mark)
    except Lost:
        proof = None  # the hold stands; nothing is known of a release
    if paused:
        return answer("held", "paused: the counterparty's record is observed, not applied")
    if proof is None or proof["status"] != "done" or proof["ref"] != held["ref"]:
        return settled("held", record)
    updated = dict(held, status="done")
    last = state["accepted"]
    if isinstance(last, dict) and last.get("event_id") == held["event_id"]:
        last = updated
    new = dict(state, accepted=last, settled={**state["settled"], held["event_id"]: updated},
               **advanced(state, envelope))
    if state["custody_ref"] == held["ref"]:
        new["delivered"] = True
    return settled("done", saved(port, record, new))


def accept(a, c, src, port):
    envelope, pin = handed(a, src)
    binding = binding_of(c, envelope, pin)
    mark, event = hash_of(binding), envelope["event_id"]
    record, state = src["digest"], state_of(src["digest"])
    last = accepted_entry(state, event)
    if last is not None:
        same_binding(last, mark)
        if last["status"] == "held":
            return released(port, record, state, envelope, mark)
        return settled(last["status"], record)
    if event in state["pending"]:
        same_binding(state["pending"][event], mark)
        return looked_up(port, record, state, envelope, mark, pin)
    # Only the winner on the read revision crosses the port. Settle on the reserved revision.
    record = mark_pending(port, record, state, envelope, mark, pin)
    try:
        reply = call(port.handoff, envelope["kind"], event, binding)
    except Lost:
        return answer("unknown", "the handoff was not acknowledged: recover it, never re-send")
    return settle(port, record, record["data"], envelope, mark, pin, reply)


def recover(a, c, src, port):
    """Observes the counterparty's record of the handoff as it crossed, across interruption and pause."""
    envelope, pin = handed(a, src)
    record, state = src["digest"], state_of(src["digest"])
    event = envelope["event_id"]
    paused = c["rights"]["paused"]
    last = accepted_entry(state, event)
    kept = last if last is not None else state["pending"].get(event)
    mark = hash_of(binding_of(c, envelope, pin))
    if kept is not None:
        same_binding(kept, mark)
    if last is not None:
        if last["status"] == "held":
            return released(port, record, state, envelope, mark, paused=paused)
        if paused:
            return answer("held", "paused: already settled before pause")
        return settled(last["status"], record)
    return looked_up(port, record, state, envelope, mark, pin, paused=paused)


def run(op, args, port):
    try:
        require(op in OPS, "unknown operation")
        c = checked_context(port)
        a = checked_args(op, args, c)
        if c["rights"]["paused"] and op != "recover":
            return answer("held", "paused: nothing composed or handed on")
        src = read_inputs(a, port)
        if op == "compose":
            return compose(a, c, src, port)
        if op == "accept":
            return accept(a, c, src, port)
        if op == "recover":
            return recover(a, c, src, port)
        return answer("refused", "unknown operation")
    except Refused as why:
        return answer("refused", str(why))
    except Conflict as why:
        return answer("conflict", str(why))
    except Held as why:
        return answer("held", str(why))
    except Lost as why:
        return answer("unknown", str(why))
    except (KeyError, IndexError, TypeError, ValueError, AttributeError, OverflowError,
            RecursionError):
        return answer("refused", "invalid request")


# ---- The program: one request over standard streams. ----

class Port:
    """The host's capability over this process's standard streams, one JSON line each way a call."""

    def __init__(self, reader, writer):
        self.reader, self.writer = reader, writer

    def ask(self, method, *params):
        self.writer.write((encode({"port": method, "params": list(params)}) + "\n").encode())
        self.writer.flush()
        line = self.reader.readline()
        if not line:
            raise EOFError("the port closed")
        return json.loads(line)

    def context(self):
        return self.ask("context")

    def read(self, kind, ref):
        return self.ask("read", kind, ref)

    def commit(self, kind, ref, base_rev, data):
        return self.ask("commit", kind, ref, base_rev, data)

    def handoff(self, kind, event_id, binding):
        return self.ask("handoff", kind, event_id, binding)

    def lookup(self, kind, event_id):
        return self.ask("lookup", kind, event_id)


def main():
    try:
        request = json.loads(sys.stdin.buffer.readline())
        require(isinstance(request, dict) and set(request) == {"op", "args"}, "invalid request")
        result = run(request["op"], request["args"], Port(sys.stdin.buffer, sys.stdout.buffer))
    except (Refused, ValueError):
        result = answer("refused", "invalid request")
    try:
        sys.stdout.buffer.write((encode({"result": result}) + "\n").encode())
        sys.stdout.buffer.flush()
    except OSError:
        pass


if __name__ == "__main__":
    main()
