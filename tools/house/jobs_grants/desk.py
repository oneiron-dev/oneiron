"""Private jobs/grants desk stage.

One record per stable case, owner-only preparation pack pin per case,
private applications view (/pages/job-applications/), grant follow-up,
and owner-only live-pinned reads.

Nothing here contacts anyone, fills forms, applies, signs, sends, or
publishes. Standard library only; no sibling imports; port is never
deserialized.
"""

import json
import re

PAGE = "/pages/job-applications/"

LEAD_OPS = ("track", "prepare", "table", "handoff")
OPS = LEAD_OPS + ("open",)
STATUSES = ("done", "held", "refused", "conflict", "unknown")

ARG_KEYS = frozenset({"day", "mode", "cutoff_ms", "inputs", "body"})
MODES = frozenset({"daily", "preview", "no-sync", "one-off", "interactive"})
CASE_KINDS = frozenset({"job", "grant", "contract"})
STAGES = ("ready", "need", "wait", "blocked")
STAGE_RANK = {stage: idx for idx, stage in enumerate(STAGES)}
ALLOWED_MIMES = frozenset({"application/pdf", "text/plain", "text/markdown"})

ID_RE = re.compile(r"[A-Za-z0-9][A-Za-z0-9_.:-]{0,127}", re.ASCII)

CASE_REQUIRED = frozenset({"id", "kind", "title", "stage", "deadline_ms", "timezone"})
CASE_OPT_BOOLS = frozenset({"rolling", "equity"})
CASE_OPT_STRS = frozenset({"notes", "source", "terms", "next", "ruling"})
CASE_OPT_LISTS = frozenset({"waits", "evidence"})
CASE_ALLOWED = (
    CASE_REQUIRED
    | CASE_OPT_BOOLS
    | CASE_OPT_STRS
    | CASE_OPT_LISTS
    | frozenset({"sent_event"})
)

VIEW_KEYS = frozenset({"path", "cases", "jobs", "grants", "wanted"})
ROW_KEYS = frozenset(
    {
        "id",
        "kind",
        "title",
        "stage",
        "deadline_ms",
        "timezone",
        "rolling",
        "equity",
        "recommended",
        "actionable",
        "sent",
        "file",
        "votes",
    }
)
ROW_FILE_KEYS = frozenset({"ref", "rev", "name", "mime", "size"})
ROW_VOTE_KEYS = frozenset({"event_id", "level"})
WANTED_KEYS = frozenset({"event_id", "title"})


class _Stop(Exception):
    def __init__(self, status, reason):
        super().__init__(reason)
        self.status = status
        self.reason = reason


def _reply(status, reason, outputs=None, data=None):
    if status not in STATUSES:
        return {"status": "unknown", "reason": "invalid status", "outputs": {}, "data": None}
    if status != "done":
        return {"status": status, "reason": reason, "outputs": {}, "data": None}
    out = _plain(outputs) if outputs else {}
    payload = _plain(data) if data is not None else None
    return {"status": "done", "reason": reason, "outputs": out, "data": payload}


def _plain(value):
    return json.loads(json.dumps(value, allow_nan=False))


def _nonempty_str(value):
    return type(value) is str and bool(value.strip()) and "\x00" not in value


def _valid_id(value):
    return type(value) is str and ID_RE.fullmatch(value) is not None


def _is_pin(value):
    return (
        isinstance(value, dict)
        and set(value.keys()) == {"ref", "rev"}
        and _nonempty_str(value["ref"])
        and _nonempty_str(value["rev"])
    )


def _valid_filename(name):
    if not _nonempty_str(name):
        return False
    if name.startswith(".") or name.startswith("~"):
        return False
    if "/" in name or "\\" in name or ":" in name or ".." in name:
        return False
    return not any(ord(ch) < 32 or 0x7F <= ord(ch) <= 0x9F for ch in name)


def _authorize(op, ctx):
    if not isinstance(ctx, dict):
        raise _Stop("held", "invalid context")
    rights = ctx.get("rights")
    route = ctx.get("route")
    principal = ctx.get("principal")
    lead = ctx.get("lead")
    if not isinstance(rights, dict) or type(rights.get("paused")) is not bool:
        raise _Stop("refused", "not authorized")
    if not isinstance(route, dict) or set(route.keys()) != {"kind", "from", "to"}:
        raise _Stop("refused", "not authorized")
    if not _nonempty_str(principal) or not _nonempty_str(lead):
        raise _Stop("refused", "not authorized")

    if op in LEAD_OPS:
        ok = (
            rights.get("desk." + op) is True
            and principal == lead
            and route["from"] == principal
            and route["kind"] in ("bus", "addressed")
        )
    else:
        ok = (
            rights.get("desk.open") is True
            and principal != lead
            and route["kind"] == "addressed"
            and route["from"] == principal
            and route["to"] == principal
        )
    if not ok:
        raise _Stop("refused", "not authorized")
    if rights["paused"] is True:
        raise _Stop("held", "paused")

    now_ms = ctx.get("now_ms")
    if type(now_ms) is not int:
        raise _Stop("refused", "invalid context")
    max_bytes = _parse_file_limit(ctx.get("limits"))
    event_id = ctx.get("event_id")
    return {"now_ms": now_ms, "max_bytes": max_bytes, "event_id": event_id}


def _parse_file_limit(limits):
    if limits is None:
        return None
    if not isinstance(limits, dict):
        raise _Stop("refused", "invalid context")
    if "file_max_bytes" not in limits or limits["file_max_bytes"] is None:
        return None
    cap = limits["file_max_bytes"]
    if type(cap) is not int or cap < 0:
        raise _Stop("refused", "invalid context")
    return cap


def _parse_args(args):
    if not isinstance(args, dict) or not set(args.keys()) <= ARG_KEYS:
        raise _Stop("refused", "invalid arguments")
    mode = args.get("mode")
    if type(mode) is not str or mode not in MODES:
        raise _Stop("refused", "invalid mode")
    if "day" in args and args["day"] is not None and not _nonempty_str(args["day"]):
        raise _Stop("refused", "invalid arguments")
    if "cutoff_ms" in args and args["cutoff_ms"] is not None and type(args["cutoff_ms"]) is not int:
        raise _Stop("refused", "invalid arguments")

    inputs = _parse_inputs(args)
    body = _parse_body(args)
    return mode, inputs, body


def _parse_inputs(args):
    if "inputs" not in args:
        return {}
    raw = args["inputs"]
    if not isinstance(raw, dict):
        raise _Stop("refused", "invalid inputs")
    parsed = {}
    for name, pin in raw.items():
        if not _nonempty_str(name) or not _is_pin(pin):
            raise _Stop("refused", "invalid input pin")
        parsed[name] = {"ref": pin["ref"], "rev": pin["rev"]}
    return parsed


def _parse_body(args):
    if "body" not in args:
        return {}
    raw = args["body"]
    if not isinstance(raw, dict):
        raise _Stop("refused", "invalid body")
    try:
        return _plain(raw)
    except (TypeError, ValueError, RecursionError):
        raise _Stop("refused", "invalid body") from None


def _read_raw(port, kind, ref):
    reply = port.read(kind, ref)
    if not isinstance(reply, dict):
        raise _Stop("held", "record unavailable")
    st = reply.get("status", "done")
    if st == "conflict":
        raise _Stop("conflict", "read conflict")
    if st == "refused":
        raise _Stop("refused", "read refused")
    if st != "done":
        raise _Stop("held", "record unavailable")
    if reply.get("ref") != ref or not _nonempty_str(reply.get("rev")):
        raise _Stop("held", "record unavailable")
    if "data" not in reply or reply["data"] is None:
        raise _Stop("held", "record unavailable")
    try:
        data = _plain(reply["data"])
    except (TypeError, ValueError, RecursionError):
        raise _Stop("held", "record unreadable") from None
    return reply["rev"], data


def _read_pin(port, inputs, kind, required=True):
    if kind not in inputs:
        if required:
            raise _Stop("refused", "missing required input")
        return None, None
    pin = inputs[kind]
    live_rev, data = _read_raw(port, kind, pin["ref"])
    if live_rev != pin["rev"]:
        raise _Stop("conflict", "stale input pin")
    return pin, data


def _commit(port, kind, ref, expected_rev, data):
    if kind not in ("cases", "applications"):
        raise _Stop("refused", "disallowed record kind")
    payload = _plain(data)
    try:
        reply = port.commit(kind, ref, expected_rev, payload)
    except Exception:
        raise _Stop("unknown", "commit uncertain") from None
    if not isinstance(reply, dict):
        raise _Stop("unknown", "commit uncertain")
    st = reply.get("status", "done")
    if st == "conflict":
        raise _Stop("conflict", "commit conflict")
    if st == "refused":
        raise _Stop("refused", "commit refused")
    if st == "held":
        raise _Stop("held", "commit held")
    if st != "done":
        raise _Stop("unknown", "commit uncertain")
    new_ref, new_rev = reply.get("ref"), reply.get("rev")
    if not (_nonempty_str(new_ref) and _nonempty_str(new_rev)):
        raise _Stop("unknown", "commit uncertain")
    return {"ref": new_ref, "rev": new_rev}


def _verify_sent(port, sent_event):
    reply = port.lookup("sent", sent_event)
    if not isinstance(reply, dict) or reply.get("status") != "done":
        raise _Stop("refused", "unverified sent event")
    if "kind" in reply and reply["kind"] != "sent":
        raise _Stop("refused", "unverified sent event")
    if "event_id" in reply and reply["event_id"] != sent_event:
        raise _Stop("refused", "unverified sent event")


def _is_valid_file(fdata, case_id, max_bytes, require_text=False):
    if not isinstance(fdata, dict):
        return False
    if not _valid_filename(fdata.get("name")):
        return False
    if type(fdata.get("mime")) is not str or fdata["mime"] not in ALLOWED_MIMES:
        return False
    size = fdata.get("size")
    if type(size) is not int or size <= 0:
        return False
    if max_bytes is not None and size > max_bytes:
        return False
    if fdata.get("inspected") is not True or fdata.get("status") != "active":
        return False
    if fdata.get("case") != case_id:
        return False
    if "metadata" in fdata and (type(fdata["metadata"]) is not dict or len(fdata["metadata"]) > 0):
        return False
    if "attachments" in fdata and (
        type(fdata["attachments"]) is not list or len(fdata["attachments"]) > 0
    ):
        return False
    if "alias_of" in fdata and fdata["alias_of"] is not None:
        return False
    if require_text:
        return type(fdata.get("text")) is str
    if "text" in fdata and type(fdata["text"]) is not str:
        return False
    return True


def _load_cases(data):
    if data is None:
        return {}
    if not isinstance(data, dict) or not isinstance(data.get("cases"), dict):
        raise _Stop("held", "invalid cases record")
    loaded = {}
    for cid, rec in data["cases"].items():
        if not _valid_stored_case(cid, rec):
            raise _Stop("held", "invalid cases record")
        loaded[cid] = dict(rec)
    return loaded


def _valid_stored_case(cid, rec):
    if not _valid_id(cid) or not isinstance(rec, dict) or rec.get("id") != cid:
        return False
    if rec.get("kind") not in CASE_KINDS or not _nonempty_str(rec.get("title")):
        return False
    if rec.get("stage") not in STAGE_RANK or not _nonempty_str(rec.get("timezone")):
        return False
    dl = rec.get("deadline_ms")
    if dl is not None and type(dl) is not int:
        return False
    if type(rec.get("rolling")) is not bool or type(rec.get("equity")) is not bool:
        return False
    if type(rec.get("sent")) is not bool:
        return False
    fpin = rec.get("file")
    return fpin is None or _is_pin(fpin)


def _parse_case_entry(entry):
    if not isinstance(entry, dict):
        raise _Stop("refused", "invalid case entry")
    keys = set(entry.keys())
    if not CASE_REQUIRED <= keys or not keys <= CASE_ALLOWED:
        raise _Stop("refused", "invalid case keys")
    if not _valid_id(entry["id"]):
        raise _Stop("refused", "invalid case id")
    if type(entry["kind"]) is not str or entry["kind"] not in CASE_KINDS:
        raise _Stop("refused", "invalid case kind")
    if not _nonempty_str(entry["title"]):
        raise _Stop("refused", "invalid case title")
    if type(entry["stage"]) is not str or entry["stage"] not in STAGE_RANK:
        raise _Stop("refused", "invalid case stage")
    dl = entry["deadline_ms"]
    if dl is not None and type(dl) is not int:
        raise _Stop("refused", "invalid case deadline")
    if not _nonempty_str(entry["timezone"]):
        raise _Stop("refused", "invalid case timezone")

    rec = {
        "id": entry["id"],
        "kind": entry["kind"],
        "title": entry["title"],
        "stage": entry["stage"],
        "deadline_ms": dl,
        "timezone": entry["timezone"],
        "rolling": _opt_bool(entry, "rolling"),
        "equity": _opt_bool(entry, "equity"),
    }
    for name in CASE_OPT_STRS:
        if name in entry:
            if type(entry[name]) is not str:
                raise _Stop("refused", "invalid case field")
            rec[name] = entry[name]
    for name in CASE_OPT_LISTS:
        if name in entry:
            val = entry[name]
            if type(val) is not list or not all(type(x) is str for x in val):
                raise _Stop("refused", "invalid case field")
            rec[name] = list(val)
    sent_event = None
    if "sent_event" in entry:
        if not _valid_id(entry["sent_event"]):
            raise _Stop("refused", "invalid sent event")
        sent_event = entry["sent_event"]
    return rec, sent_event


def _opt_bool(entry, name):
    if name not in entry:
        return False
    val = entry[name]
    if type(val) is not bool:
        raise _Stop("refused", "invalid case field")
    return val


def _compute_obligation(cases_map, now_ms):
    best = None
    for rec in cases_map.values():
        dl = rec["deadline_ms"]
        if rec["stage"] == "blocked" or rec["equity"] is True or type(dl) is not int:
            continue
        if dl < now_ms:
            continue
        candidate = (dl, rec["id"])
        if best is None or candidate < best:
            best = candidate
    if best is None:
        return None
    return {"due_ms": best[0], "ref": best[1]}


def _op_track(mode, inputs, body, meta, port):
    if set(body.keys()) != {"cases"}:
        raise _Stop("refused", "invalid track body")
    entries = body["cases"]
    if type(entries) is not list or len(entries) == 0:
        raise _Stop("refused", "invalid track body")

    parsed = []
    seen = set()
    for entry in entries:
        rec, sent_event = _parse_case_entry(entry)
        cid = rec["id"]
        if cid in seen:
            raise _Stop("refused", "duplicate case id")
        seen.add(cid)
        parsed.append((rec, sent_event))

    cases_pin, existing_data = _read_pin(port, inputs, "cases", required=False)
    cases_map = _load_cases(existing_data)

    for _, sent_event in parsed:
        if sent_event is not None:
            _verify_sent(port, sent_event)

    for rec, sent_event in parsed:
        cid = rec["id"]
        prev = cases_map.get(cid)
        rec["file"] = prev["file"] if prev is not None else None
        rec["sent"] = (prev["sent"] if prev is not None else False) or (sent_event is not None)
        if sent_event is not None:
            rec["sent_event"] = sent_event
        elif prev is not None and "sent_event" in prev:
            rec["sent_event"] = prev["sent_event"]
        cases_map[cid] = rec

    obligation = _compute_obligation(cases_map, meta["now_ms"])
    if mode == "preview":
        pdata = {"cases": sorted(cases_map.keys())}
        if obligation is not None:
            pdata["obligation"] = obligation
        return _reply("done", "preview tracked", outputs={}, data=pdata)

    ref = cases_pin["ref"] if cases_pin is not None else None
    expected_rev = cases_pin["rev"] if cases_pin is not None else None
    new_handle = _commit(port, "cases", ref, expected_rev, {"cases": cases_map})
    outputs = {"cases": new_handle}
    if obligation is not None:
        outputs["obligation"] = obligation
    return _reply("done", "cases tracked", outputs=outputs, data=None)


def _op_prepare(mode, inputs, body, meta, port):
    if set(body.keys()) != {"case", "file"}:
        raise _Stop("refused", "invalid prepare body")
    case_id = body["case"]
    file_pin = body["file"]
    if not _valid_id(case_id) or not _is_pin(file_pin):
        raise _Stop("refused", "invalid prepare body")

    cases_pin, cases_data = _read_pin(port, inputs, "cases", required=True)
    cases_map = _load_cases(cases_data)
    if case_id not in cases_map or cases_map[case_id]["stage"] == "blocked":
        raise _Stop("refused", "case cannot be prepared")

    live_rev, fdata = _read_raw(port, "file", file_pin["ref"])
    if live_rev != file_pin["rev"]:
        raise _Stop("conflict", "stale file pin")
    if not _is_valid_file(fdata, case_id, meta["max_bytes"], require_text=False):
        raise _Stop("refused", "file not allowed")

    pin_copy = {"ref": file_pin["ref"], "rev": file_pin["rev"]}
    cases_map[case_id]["file"] = pin_copy
    if mode == "preview":
        return _reply(
            "done",
            "preview prepared",
            outputs={},
            data={"case": case_id, "file": pin_copy},
        )

    new_handle = _commit(
        port, "cases", cases_pin["ref"], cases_pin["rev"], {"cases": cases_map}
    )
    return _reply("done", "case prepared", outputs={"cases": new_handle}, data=None)


def _load_votes(data):
    if data is None:
        return []
    if not isinstance(data, dict) or type(data.get("rows")) is not list:
        raise _Stop("held", "invalid votes record")
    rows = []
    for item in data["rows"]:
        if not isinstance(item, dict):
            raise _Stop("held", "invalid votes record")
        ev = item.get("event_id")
        level = item.get("level")
        if not _nonempty_str(ev) or not _nonempty_str(level):
            raise _Stop("held", "invalid votes record")
        keys = item.get("keys")
        if keys is None:
            keys = []
        elif type(keys) is not list or not all(type(k) is str for k in keys):
            raise _Stop("held", "invalid votes record")
        title = item.get("title")
        if title is not None and type(title) is not str:
            raise _Stop("held", "invalid votes record")
        rows.append({"event_id": ev, "keys": keys, "title": title, "level": level})
    return rows


def _read_table_file(port, pin, case_id, max_bytes):
    reply = port.read("file", pin["ref"])
    if not isinstance(reply, dict) or reply.get("status", "done") != "done":
        return None
    if reply.get("ref") != pin["ref"] or reply.get("rev") != pin["rev"]:
        return None
    if "data" not in reply or reply["data"] is None:
        return None
    try:
        fdata = _plain(reply["data"])
    except (TypeError, ValueError, RecursionError):
        return None
    if not _is_valid_file(fdata, case_id, max_bytes, require_text=False):
        return None
    return {
        "ref": pin["ref"],
        "rev": pin["rev"],
        "name": fdata["name"],
        "mime": fdata["mime"],
        "size": fdata["size"],
    }


def _row_sort_key(row):
    dl = row["deadline_ms"]
    return (
        STAGE_RANK[row["stage"]],
        1 if dl is None else 0,
        0 if dl is None else dl,
        row["id"],
    )


def _op_table(mode, inputs, body, meta, port):
    if body:
        raise _Stop("refused", "invalid table body")
    cases_pin, cases_data = _read_pin(port, inputs, "cases", required=True)
    _, votes_data = _read_pin(port, inputs, "votes", required=False)
    apps_pin, _ = _read_pin(port, inputs, "applications", required=False)

    cases_map = _load_cases(cases_data)
    vote_rows = _load_votes(votes_data)

    joined = {cid: [] for cid in cases_map}
    wanted = []
    wanted_seen = set()
    for vote in vote_rows:
        matched = False
        for key in dict.fromkeys(vote["keys"]):
            if key in joined:
                joined[key].append({"event_id": vote["event_id"], "level": vote["level"]})
                matched = True
        if not matched and vote["level"] == "yes" and vote["event_id"] not in wanted_seen:
            wanted_seen.add(vote["event_id"])
            wanted.append({"event_id": vote["event_id"], "title": vote["title"]})

    jobs = []
    grants = []
    for cid, rec in cases_map.items():
        row_file = None
        if rec["stage"] != "blocked" and rec["file"] is not None:
            row_file = _read_table_file(port, rec["file"], cid, meta["max_bytes"])
        case_votes = joined[cid]
        actionable = rec["stage"] != "blocked" and rec["equity"] is False
        recommended = actionable and any(v["level"] == "yes" for v in case_votes)
        row = {
            "id": cid,
            "kind": rec["kind"],
            "title": rec["title"],
            "stage": rec["stage"],
            "deadline_ms": rec["deadline_ms"],
            "timezone": rec["timezone"],
            "rolling": rec["rolling"],
            "equity": rec["equity"],
            "recommended": recommended,
            "actionable": actionable,
            "sent": rec["sent"],
            "file": row_file,
            "votes": case_votes,
        }
        if rec["kind"] == "grant":
            grants.append(row)
        else:
            jobs.append(row)

    jobs.sort(key=_row_sort_key)
    grants.sort(key=_row_sort_key)

    view = {
        "path": PAGE,
        "cases": {"ref": cases_pin["ref"], "rev": cases_pin["rev"]},
        "jobs": jobs,
        "grants": grants,
        "wanted": wanted,
    }
    if mode == "preview":
        return _reply("done", "preview applications", outputs={}, data=view)

    app_ref = apps_pin["ref"] if apps_pin is not None else None
    app_rev = apps_pin["rev"] if apps_pin is not None else None
    app_handle = _commit(port, "applications", app_ref, app_rev, view)
    return _reply("done", "applications committed", outputs={"applications": app_handle}, data=None)


def _valid_view_row(row):
    if not isinstance(row, dict) or set(row.keys()) != ROW_KEYS:
        return False
    if not _valid_id(row["id"]) or row["stage"] not in STAGE_RANK:
        return False
    rfile = row["file"]
    if rfile is not None and (
        not isinstance(rfile, dict) or set(rfile.keys()) != ROW_FILE_KEYS
    ):
        return False
    votes = row["votes"]
    if type(votes) is not list:
        return False
    return all(isinstance(v, dict) and set(v.keys()) == ROW_VOTE_KEYS for v in votes)


def _validate_view(view, cases_pin):
    if not isinstance(view, dict) or set(view.keys()) != VIEW_KEYS:
        raise _Stop("refused", "invalid page")
    if view.get("path") != PAGE:
        raise _Stop("refused", "invalid page")
    if view.get("cases") != cases_pin:
        raise _Stop("conflict", "stale page")
    if (
        type(view["jobs"]) is not list
        or type(view["grants"]) is not list
        or type(view["wanted"]) is not list
    ):
        raise _Stop("refused", "invalid page")
    if not all(_valid_view_row(row) for row in view["jobs"] + view["grants"]):
        raise _Stop("refused", "invalid page")
    if not all(isinstance(w, dict) and set(w.keys()) == WANTED_KEYS for w in view["wanted"]):
        raise _Stop("refused", "invalid page")


def _op_open(mode, inputs, body, meta, port):
    _ = mode
    keys = set(body.keys())
    if body.get("path") != PAGE:
        raise _Stop("refused", "invalid open path")
    if keys == {"path"}:
        copy_req = None
    elif keys == {"path", "case", "file"}:
        if not _valid_id(body["case"]) or not _is_pin(body["file"]):
            raise _Stop("refused", "invalid open body")
        copy_req = (body["case"], body["file"])
    else:
        raise _Stop("refused", "invalid open body")

    cases_pin, cases_data = _read_pin(port, inputs, "cases", required=True)
    _, apps_data = _read_pin(port, inputs, "applications", required=True)
    cases_map = _load_cases(cases_data)
    _validate_view(apps_data, cases_pin)

    if copy_req is None:
        return _reply("done", "page opened", outputs={}, data=apps_data)

    case_id, req_file = copy_req
    matches = [row for row in apps_data["jobs"] + apps_data["grants"] if row["id"] == case_id]
    if len(matches) != 1:
        raise _Stop("refused", "case not available")
    row = matches[0]
    row_file = row["file"]
    if (
        row["stage"] == "blocked"
        or not isinstance(row_file, dict)
        or row_file.get("ref") != req_file["ref"]
        or row_file.get("rev") != req_file["rev"]
    ):
        raise _Stop("refused", "file not available")

    rec = cases_map.get(case_id)
    if rec is None or rec["stage"] == "blocked" or rec["file"] != req_file:
        raise _Stop("refused", "file not current")

    live_rev, fdata = _read_raw(port, "file", req_file["ref"])
    if live_rev != req_file["rev"]:
        raise _Stop("refused", "stale file revision")
    if not _is_valid_file(fdata, case_id, meta["max_bytes"], require_text=True):
        raise _Stop("refused", "file not allowed")

    return _reply(
        "done",
        "file opened",
        outputs={},
        data={
            "case": case_id,
            "ref": req_file["ref"],
            "rev": req_file["rev"],
            "name": fdata["name"],
            "mime": fdata["mime"],
            "size": fdata["size"],
            "text": fdata["text"],
        },
    )


def _op_handoff(mode, inputs, body, meta, port):
    if set(body.keys()) != {"case", "action"}:
        raise _Stop("refused", "invalid handoff body")
    case_id = body["case"]
    if not _valid_id(case_id) or body["action"] != "ask_owner":
        raise _Stop("refused", "invalid handoff body")
    event_id = meta["event_id"]
    if not _nonempty_str(event_id):
        raise _Stop("refused", "missing event id")

    cases_pin, cases_data = _read_pin(port, inputs, "cases", required=True)
    cases_map = _load_cases(cases_data)
    if case_id not in cases_map or cases_map[case_id]["stage"] == "blocked":
        raise _Stop("refused", "case cannot be handed off")

    binding = {
        "action": "ask_owner",
        "case": case_id,
        "cases": {"ref": cases_pin["ref"], "rev": cases_pin["rev"]},
    }
    if mode == "preview":
        return _reply("done", "preview handoff", outputs={}, data=binding)

    try:
        reply = port.handoff("owner", event_id, binding)
    except Exception:
        return _reply("unknown", "handoff uncertain")
    if not isinstance(reply, dict):
        return _reply("unknown", "handoff uncertain")
    st = reply.get("status")
    if st == "done":
        h = {}
        if _nonempty_str(reply.get("ref")):
            h["ref"] = reply["ref"]
        if _nonempty_str(reply.get("receipt")):
            h["receipt"] = reply["receipt"]
        outputs = {"handoff": h} if h else {}
        return _reply("done", "handoff recorded", outputs=outputs, data=None)
    if st in ("held", "refused", "conflict", "unknown"):
        return _reply(st, "handoff not completed")
    return _reply("unknown", "handoff uncertain")


_HANDLERS = {
    "track": _op_track,
    "prepare": _op_prepare,
    "table": _op_table,
    "open": _op_open,
    "handoff": _op_handoff,
}


def run(op, args, port):
    """Judge one desk operation and return {'status', 'reason', 'outputs', 'data'}."""
    if type(op) is not str or op not in _HANDLERS:
        return _reply("refused", "unknown operation")
    try:
        ctx = port.context()
        meta = _authorize(op, ctx)
        mode, inputs, body = _parse_args(args)
        return _HANDLERS[op](mode, inputs, body, meta, port)
    except _Stop as stop:
        return _reply(stop.status, stop.reason)
    except Exception:
        return _reply("held", "stage error")
