"""Listings research on pinned, filtered documents and the host's keyed bus."""

import hashlib
import json
from collections.abc import Mapping
from copy import deepcopy
from urllib.parse import urlsplit


QUEUES = {"finds": "examples", "pages": "pages", "companies": "companies"}
BUCKETS = {"find": "finds", "field": "field_filings", "company": "company_filings"}
PINS = {
    "assign": ("snapshot", "readings", "assignments"),
    "snapshot-read": ("snapshot",),
    "file": ("snapshot", "filings"),
    "mine": ("filings",),
    "readings": ("filings", "readings", "finds"),
}


def key(*parts):
    value = json.dumps(parts, sort_keys=True, separators=(",", ":"), allow_nan=False)
    return hashlib.sha256(value.encode()).hexdigest()


def result(status="done", reason="ok", outputs=None, data=None):
    return dict(status=status, reason=reason, outputs=outputs or {}, data=data)


def refused():
    return result("refused", "not-authorized-or-invalid")


def require(ok):
    if not ok:
        raise ValueError


def text(value):
    require(isinstance(value, str) and value.strip())
    return value


def url(value):
    parsed = urlsplit(text(value))
    require(parsed.scheme in ("http", "https") and parsed.hostname)
    require(parsed.username is None and parsed.password is None)
    require(parsed.port != 0 and "\\" not in value)
    require(value.isprintable() and not any(c.isspace() for c in value))


def authorize(op, args, ctx):
    require(isinstance(args, dict) and isinstance(ctx, Mapping))
    rights, route = ctx["rights"], ctx["route"]
    require(isinstance(rights, Mapping) and isinstance(route, Mapping))
    require(route.keys() == {"kind", "from", "to"})
    actor, channel = text(ctx["principal"]), route["kind"]
    require(rights.get(op) is True and rights["paused"] is False)
    require(channel in ("bus", "status", "addressed") and rights.get(channel) is True)
    require(route["from"] == actor == route["to"])
    require(args.keys() == {"day", "mode", "cutoff_ms", "inputs", "body"})
    text(args["day"])
    require(type(args["cutoff_ms"]) is int and isinstance(args["inputs"], dict))
    require(isinstance(args["body"], dict))
    require(args["mode"] in (("daily", "preview") if op == "assign" else ("interactive",)))
    if op == "assign":
        require(args["body"].keys() <= {"handover"})
    elif op == "readings":
        require(not args["body"])
        return
    else:
        require(op == "file" or not args["body"])

    # Check membership before looking up even a single document.
    roster = rights["assistants"]
    require(isinstance(roster, list) and roster)
    require(len(set(map(text, roster))) == len(roster))
    require(op == "assign" or actor in roster)


def limit(ctx, name):
    cap = ctx["limits"][name]
    require(type(cap) is int and cap >= 0)
    return cap


class Conflict(Exception):
    """A supplied revision is no longer current."""


class Held(Exception):
    """A required document or bus proof is unavailable."""


def checked(reply):
    if not isinstance(reply, dict):
        raise Held
    if reply.get("status") == "conflict":
        raise Conflict
    if reply.get("status", "done") != "done":
        raise Held
    return reply


def read(port, pins, kind):
    if kind not in pins:
        require(kind != "snapshot")
        return {"rows": []}
    pin = pins[kind]
    require(isinstance(pin, dict) and pin.keys() == {"ref", "rev"})
    ref, rev = text(pin["ref"]), text(pin["rev"])
    doc = checked(port.read(kind, ref))
    if "ref" not in doc or "rev" not in doc or "data" not in doc:
        raise Held
    if doc["ref"] != ref or doc["rev"] != rev:
        raise Conflict
    if not isinstance(doc["data"], dict) or not isinstance(doc["data"].get("rows"), list):
        raise Held
    rows = doc["data"]["rows"]
    if kind == "filings":
        require(len({text(row["id"]) for row in rows}) == len(rows))
    json.dumps(doc["data"], allow_nan=False)
    return deepcopy(doc["data"])


def publish(port, pins, kind, data):
    pin = pins.get(kind, {})
    reply = checked(port.commit(kind, pin.get("ref"), pin.get("rev"), data))
    ref, rev = reply.get("ref"), reply.get("rev")
    if not isinstance(ref, str) or not ref.strip() or not isinstance(rev, str) or not rev.strip():
        raise Held
    return {"ref": ref, "rev": rev}


def ranked(rows, column):
    require(len({text(row[column]) for row in rows}) == len(rows))
    require(all(type(row["rank"]) is int for row in rows))
    return sorted(rows, key=lambda row: (row["rank"], row[column]))


def visible(snapshot):
    require(all(type(r["hidden"]) is bool for r in snapshot["rows"]))
    return ranked([r for r in snapshot["rows"] if r["hidden"] is False], "key")


def snapshot_rows(snapshot):
    columns = ("key", "rank", "row_id", "open", "new", "hidden", "href", "company_id",
               "fields", "missing", "not_found", "readings")
    return [{k: row[k] for k in columns} for row in visible(snapshot)]


def companies(snapshot):
    # A company has its own rank and evidence page, not those of its first listing.
    require(all(type(r["hidden"]) is bool for r in snapshot["rows"]))
    hidden = {r["company_id"] for r in snapshot["rows"] if r["hidden"] is True}
    hidden.difference_update(r["company_id"] for r in snapshot["rows"] if r["hidden"] is False)
    rows = [
        r for r in snapshot["companies"]
        if isinstance(r.get("href"), str) and r["href"].strip()
        and isinstance(r.get("company_id"), str) and r["company_id"].strip()
        and r["company_id"] not in hidden
        and r["company_id"].strip().casefold() != "independent"
    ]
    # Multiple listings can contribute the same company. Rank the company
    # once by its best appearance and use that page for evidence too.
    best = {}
    for company in rows:
        name = company["company_id"]
        if name not in best or company["rank"] < best[name]["rank"]:
            best[name] = company
    return ranked(best.values(), "company_id")


def queues(snapshot, readings):
    rows = [r for r in visible(snapshot) if r["open"] is True]
    filed = {(r["kind"], r["key"]) for r in readings}
    # A company opinion attached to a listing closes the company job,
    # not the page job. A page can also carry an explicit negative reading.
    for row in rows:
        if row["not_found"]:
            filed.add(("field", row["key"]))
        for reading in row["readings"]:
            if isinstance(reading, dict) and reading.get("kind") == "company":
                filed.add(("company", reading.get("key", row["company_id"])))
            else:
                filed.add(("field", row["key"]))
    return {
        "finds": [r["key"] for r in rows],
        "pages": [
            r["key"] for r in rows
            if isinstance(r["href"], str) and r["href"].strip()
            and ("field", r["key"]) not in filed
        ],
        "companies": [
            r["company_id"] for r in companies(snapshot)
            if ("company", r["company_id"]) not in filed
        ],
    }


def lookup(port, event_id):
    proof = port.lookup("assign", event_id)
    if not isinstance(proof, dict):
        raise Held
    if proof.get("status") == "unknown":
        return None
    if proof.get("status") == "conflict":
        raise Conflict
    if proof.get("status") == "held":
        raise Held
    if proof.get("state") not in ("waiting", "completed", "cancelled"):
        raise Held
    if not proof.get("receipt") or not proof.get("ref"):
        raise Held
    if proof.get("kind") != "assign" or proof.get("event_id") != event_id:
        raise Held
    if not isinstance(proof.get("binding"), dict) or not isinstance(proof.get("sender"), str):
        raise Held
    return proof


def predecessors(port, previous, day, actor):
    # The journal locates a task. Only the consumer can attest to its owner,
    # binding and current state. Never take over an old sender's identity.
    sent, waiting = {}, {}
    handover = []
    legacy = set()
    for event in previous.get("handover", []):
        proof = lookup(port, text(event))
        if not proof or proof["state"] == "waiting":
            handover.append(event)
    for row in previous["rows"] + previous.get("pending_cancellations", []):
        event = text(row["event_id"])
        require(row["kind"] in QUEUES)
        slot = row["kind"], text(row["assistant"])
        proof = lookup(port, event)
        if row["sender"] != actor or (proof and proof["sender"] != actor):
            if not proof or proof["state"] == "waiting":
                handover.append(event)
                # The consumer already identifies a keyed assignment. An
                # outstanding legacy id without that binding needs an explicit
                # handover before the journal can be renewed.
                if not proof or not {"snapshot", "items"} <= proof["binding"].keys():
                    legacy.add(event)
            continue
        require(row["day"] <= day)
        if not proof:
            # No consumer entry means no accepted task. Recompute any missing
            # slot from the current pins; an unchanged deal has the same key.
            continue
        if row["day"] < day and proof["state"] != "waiting":
            continue
        binding = proof["binding"]
        require(all(binding[k] == row[k] for k in ("day", "assistant", "kind")))
        require(slot not in sent and slot not in waiting)
        if row["day"] == day:
            sent[slot] = row, binding
        elif proof["state"] == "waiting":
            waiting[slot] = row
    return sent, waiting, list(dict.fromkeys(handover)), legacy


def deal(kind, items, roster, cap, sent):
    if kind == "finds":
        # Deal examples by the same rank and roster order. Even with fewer
        # examples than seats, each search brief needs an example.
        for i, who in enumerate(roster):
            batch = (items[i::len(roster)] or items[:1])[:cap]
            if batch and (kind, who) not in sent:
                yield who, batch
        return
    missing = [who for who in roster if (kind, who) not in sent]
    # On repair, even a new reading that shrank the queue must not move
    # another assistant's accepted work into a missing seat.
    taken = {item for (k, _), (_, job) in sent.items() if k == kind for item in job["items"]}
    remaining = [item for item in items if item not in taken]
    for i, who in enumerate(missing):
        batch = remaining[i::len(missing)][:cap]
        if batch:
            yield who, batch


def handoff(port, kind, event, binding):
    reply = port.handoff(kind, event, binding)
    if not isinstance(reply, dict):
        raise Held
    if reply.get("status") == "done" and reply.get("receipt") and reply.get("ref"):
        return True
    if (
        reply.get("status") == "held"
        and "receipt" in reply
        and reply["receipt"] is None
        and "ref" in reply
        and reply["ref"] is None
    ):
        return False
    raise Held


def cancel_waiting(port, prior):
    cancel = {"target": prior["event_id"]}
    return handoff(port, "cancel", key("cancel", cancel), cancel)


def plan_deal(port, ctx, args, work, sent):
    day, actor = args["day"], ctx["principal"]
    roster = ctx["rights"]["assistants"]
    planned = {}
    for kind, bucket in QUEUES.items():
        for who, batch in deal(kind, work[kind], roster, limit(ctx, bucket), sent):
            binding = dict(day=day, assistant=who, kind=kind, items=batch,
                           snapshot=args["inputs"]["snapshot"])
            if kind == "finds":
                binding.update(outside_index=True, summary=True)
            # Acceptance can outlive a failed journal commit. Check every key
            # before the first effect, including when computing a dry deal.
            event = key("assign", actor, binding)
            proof = lookup(port, event)
            if proof and (proof["sender"] != actor or proof["binding"] != binding):
                raise Held
            row = dict(day=day, sender=actor, assistant=who, kind=kind, event_id=event)
            planned[kind, who] = row, None if proof else binding
    return planned


def deliver(port, rows, planned, waiting):
    # Visit each slot once, including waiting tasks with no replacement.
    # A proved non-acceptance leaves just that slot to repair on re-entry.
    pending = []
    for slot in dict.fromkeys((*planned, *waiting)):
        if slot in waiting and not cancel_waiting(port, waiting[slot]):
            pending.append(waiting[slot])
            continue
        if slot in planned:
            row, binding = planned[slot]
            if binding is None or handoff(port, "assign", row["event_id"], binding):
                rows[slot] = row
    return pending


def journal(roster, rows, outstanding):
    ordered = [rows[k, a] for k in QUEUES for a in roster if (k, a) in rows]
    # Retain an outstanding task even if its assistant has left the roster.
    ordered.extend(row for (_, a), row in rows.items() if a not in roster)
    data = {"rows": ordered}
    if outstanding:
        data["handover"] = outstanding
    return data


def assign(args, ctx, port, docs):
    actor, day, pins = ctx["principal"], args["day"], args["inputs"]
    roster = ctx["rights"]["assistants"]
    previous = docs["assignments"]
    sent, waiting, outstanding, legacy = predecessors(port, previous, day, actor)
    if args["mode"] == "daily":
        require(not waiting or ctx["rights"].get("coordinator") is True)
        require("handover" in args["body"] or legacy <= set(previous.get("handover", [])))
    if "handover" in args["body"]:
        supplied = args["body"]["handover"]
        require(isinstance(supplied, list) and sorted(map(text, supplied)) == sorted(outstanding))
    work = queues(docs["snapshot"], docs["readings"]["rows"])
    planned = plan_deal(port, ctx, args, work, sent)
    rows = {slot: row for slot, (row, _) in sent.items()}
    if args["mode"] == "preview":
        rows.update({slot: row for slot, (row, _) in planned.items()})
        summary = journal(roster, rows, outstanding)
        summary["day"] = day
        summary["dispatches"] = [
            dict(event_id=row["event_id"], binding=binding)
            for row, binding in planned.values() if binding is not None
        ]
        summary["cancellations"] = [
            dict(kind=k, assistant=a, target=row["event_id"])
            for (k, a), row in waiting.items()
        ]
        return result(data=summary)
    pending = deliver(port, rows, planned, waiting)
    data = journal(roster, rows, outstanding)
    if pending:
        data["pending_cancellations"] = pending
    pin = pins.get("assignments")
    if not pin or data != previous:
        pin = publish(port, pins, "assignments", data)
    # A proved non-acceptance leaves a usable journal, but the deal isn't done.
    outputs = {"assignments": pin}
    if pending or not planned.keys() <= rows.keys():
        return result("held", "incomplete", outputs=outputs)
    return result(outputs=outputs)


def validate(body, snapshot, actor):
    json.dumps(body, allow_nan=False)
    kind = body["kind"]
    if kind == "find":
        require(body.keys() == {"kind", "source", "score", "fields"})
        url(body["source"])
        require(type(body["score"]) is int and isinstance(body["fields"], dict))
        require(isinstance(body["fields"]["title"], str))
    elif kind == "field":
        require(body.keys() == {"kind", "key", "field", "value", "evidence_ref"})
        row = next(r for r in visible(snapshot) if r["key"] == body["key"])
        require(row["open"] is True)
        field = text(body["field"])
        if body["value"] == "not_found":
            require(field == "remote" or field in row["missing"])
            require(body["evidence_ref"] is None)
        else:
            require(field == "remote" and type(body["value"]) is bool)
            require(body["evidence_ref"] == text(row["href"]))
    elif kind == "company":
        require(body.keys() == {"kind", "company_id", "value", "author", "quote", "evidence_ref"})
        company = next(c for c in companies(snapshot) if c["company_id"] == body["company_id"])
        require(body["author"] == actor and body["evidence_ref"] == text(company["href"]))
        text(body["quote"])
        require(body["value"] in ("yes", "no"))
    else:
        raise ValueError


def file_one(args, ctx, port, docs):
    actor, day, body = ctx["principal"], args["day"], args["body"]
    require(type(ctx["now_ms"]) is int)
    validate(body, docs["snapshot"], actor)
    pins, log = args["inputs"], docs["filings"]["rows"]
    filing_id = key(actor, text(ctx["event_id"]))
    # A redelivery is not another charge, even after a limit change or a
    # change of channel. A different filing cannot reuse that identity.
    for entry in log:
        if entry["id"] == filing_id:
            if entry["day"] != day or key(entry["body"]) != key(body):
                return result("conflict", "event-already-bound")
            return result(outputs={"filings": pins["filings"]})
    used = sum(
        r["actor"] == actor and r["day"] == day and r["body"]["kind"] == body["kind"]
        for r in log
    )
    require(used < limit(ctx, BUCKETS[body["kind"]]))
    entry = dict(id=filing_id, actor=actor, at_ms=ctx["now_ms"], day=day, body=body)
    pin = publish(port, pins, "filings", {"rows": log + [entry]})
    return result(outputs={"filings": pin})


def project(entry):
    # Never export the private accounting record. Both projections and mine
    # use the very same attributed filing, with no inferred price or verification.
    row = {k: entry[k] for k in ("id", "actor", "at_ms")}
    row.update(entry["body"])
    if row["kind"] == "find":
        del row["kind"]
        row["status"] = "unverified"
    elif row["kind"] == "company":
        row["key"] = row.pop("company_id")
    return row


def readings(port, pins, docs):
    # Keep the committed prefix, not a last-writer-wins map by listing or
    # company. The two pins can advance separately on a retry.
    additions = {"readings": [], "finds": []}
    seen = {kind: {r["id"] for r in docs[kind]["rows"]} for kind in additions}
    for entry in docs["filings"]["rows"]:
        kind = "finds" if entry["body"]["kind"] == "find" else "readings"
        if entry["id"] not in seen[kind]:
            additions[kind].append(project(entry))
            seen[kind].add(entry["id"])
    outputs = {}
    for kind, rows in additions.items():
        if kind in pins and not rows:
            outputs[kind] = pins[kind]
        else:
            outputs[kind] = publish(port, pins, kind, {"rows": docs[kind]["rows"] + rows})
    return result(outputs=outputs)


def run(op, args, port):
    try:
        require(isinstance(op, str) and op in PINS)
        ctx = port.context()
        authorize(op, args, ctx)
        # Wire values may also be passed in process. A caller changing its
        # next request must not change a stored pin, filing or bus binding.
        args = deepcopy(args)
        # Check every pin of the operation before its first effect.
        docs = {kind: read(port, args["inputs"], kind) for kind in PINS[op]}
        if op == "assign":
            return assign(args, ctx, port, docs)
        if op == "mine":
            own = [
                project(r) for r in reversed(docs["filings"]["rows"])
                if r["actor"] == ctx["principal"] and r["body"]["kind"] == "find"
            ]
            own.sort(key=lambda row: row["at_ms"], reverse=True)
            return result(data={"rows": own})
        if op == "readings":
            return readings(port, args["inputs"], docs)
        if op == "snapshot-read":
            return result(data={"rows": snapshot_rows(docs["snapshot"])})
        if op == "file":
            return file_one(args, ctx, port, docs)
    except Conflict:
        return result("conflict", "stale")
    except Held:
        return result("held", "unavailable")
    except (ValueError, KeyError, TypeError, AttributeError, StopIteration, OverflowError):
        return refused()
    except Exception:
        # A port that broke its promise: the caller still gets one reply and
        # nothing is claimed as done.
        return result("held", "unavailable")
