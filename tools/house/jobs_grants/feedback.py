"""Owner verdicts, whole-store search and the Owner's reminder list: one stage of jobs and grants.

``run(op, args, port)`` judges ONE operation and returns ONE disposition. Who calls, where, with which rights and at
which time comes only from ``port.context()``: a name, an actor, an offset or a path in the body is never authority.
Documents are reached only through ``port.read(kind, ref)`` and ``port.commit(kind, ref, expected_rev, data)``; the
module opens no file, socket or process and keeps nothing between calls. Python 3, standard library only.

Who may call (the context's ``principal``, its ``route`` "interactive", the op among its ``rights``, not ``paused``):
  store-read   ResidentA, ResidentB (Mika)
                                          one whole row by ``id`` (its ``key`` or ``row_id``), or a search of the whole
                                          store, off-profile rows too: the filters intersected, then one row per
                                          cluster (its best-ranked, then newest, matching row), sorted ``newest`` or
                                          ``rate``, paged by a sealed cursor bound to the store's revision and to the
                                          caller's scope.
  vote         ResidentA, ResidentB (Mika)
                                          one of six verdict levels for store keys or for a title alone, appended to the
                                          private history in ONE commit of ``votes``; the same event replayed with the
                                          same binding changes nothing (under any pin), with another binding it
                                          conflicts.
  votes        ResidentA, ResidentB (Mika); the lead or the coordinator (the desk) on its own grant
                                          the current verdicts, newest first: a later verdict on some keys of an earlier
                                          group takes those keys and the others keep the earlier verdict.
  task-change  the lead or the coordinator
                                          ``list``, ``add``, ``edit``, ``done`` or ``drop`` an Owner reminder: ONE
                                          commit of ``tasks`` for a change, none for ``list``.
  task-read    ResidentA, ResidentB (Mika), the lead or the coordinator
                                          open reminders by due time (a date alone is due 23:59 Tokyo time), the titles
                                          of those closed in the recent window, newest closure first, and ``stale``.

Every answer is ``{"status", "reason", "outputs", "data"}``. ``outputs`` is ``{}`` unless the status is "done";
``data`` is None unless an authorized read or preview has structured output (mode "preview" judges a change in full
and writes nothing). A reason is a fixed short phrase that never repeats what the caller sent. A read that fails, is
held or is denied is never taken for an empty document.
"""

import base64
import binascii
import datetime
import hashlib
import hmac
import json
import re

MODES = ("daily", "preview", "no-sync", "one-off", "interactive")
ARGS = frozenset({"day", "mode", "cutoff_ms", "inputs", "body"})
KINDS = ("store", "votes", "tasks")  # the logical input names, the same as the port's kinds
HANDLE = frozenset({"ref", "rev"})
NOT_DONE = ("held", "refused", "conflict", "unknown")

ROUTE = "interactive"
DUET = frozenset({"ResidentA", "ResidentB", "Mika"})  # Mika is the ResidentB role
DESK = frozenset({"lead", "coordinator"})
CALLERS = {"store-read": DUET, "vote": DUET, "votes": DUET | DESK, "task-change": DESK, "task-read": DUET | DESK}

MINUTE_MS = 60_000
HOUR_MS = 60 * MINUTE_MS
DAY_MS = 24 * HOUR_MS
TOKYO_MS = 9 * HOUR_MS  # Asia/Tokyo is UTC+09:00 all year
DUE_IN_DAY_MS = 23 * HOUR_MS + 59 * MINUTE_MS  # a date alone is due at 23:59 Tokyo time
EPOCH_DAY = datetime.date(1970, 1, 1).toordinal()

LIMITS = {
    "group_max": 12,  # keys in one grouped verdict
    "session_minute": 10,  # filings of one session in a minute
    "session_hour": 30,  # filings of one session in an hour
    "relayer_hour": 30,  # filings of one relayer in an hour
    "relayer_day": 100,  # filings of one relayer in one Tokyo day
    "page_max": 200,  # rows of one store page
    "open_max": 200,  # open reminders listed
    "recent_days": 7,  # closed reminders shown for this many days
    "stale_ms": 60_000,  # task state older than this is stale
}

# ---- store-read ----
PUBLIC_ROW = ("key", "row_id", "cluster", "first_ms", "changed_ms", "open", "checked", "company_id", "rank", "new",
              "href", "fields", "readings")  # the fixed join; raw, profile weights and assignment rights stay behind
NOT_PUBLIC = frozenset({"raw", "profile_weights", "assignment_rights", "private", "secret", "weights", "factor"})
TEXT_FIELDS = ("title", "company", "text", "summary", "description")
TYPE_FIELDS = ("type", "contract", "job_type")
RATE_FIELDS = ("rate", "monthly_rate", "rate_monthly")  # an integer normalized monthly rate (JPY)
SORTS = ("newest", "rate")
UNTRUSTED = frozenset({"offset", "path"})  # never paging authority: read past, never used
CURSOR_SEAL = b"jobs_grants.feedback.cursor.1\n"
SCOPE = ("vault", "place", "room", "lead", "principal", "route", "rights", "policy_revision", "stop_revision")
SESSION = ("vault", "place", "room", "principal", "route")

# ---- vote, votes ----
LEVELS = ("yes", "high maybe", "maybe", "low maybe", "no", "undecided")  # the six Owner verdicts, exactly
VOTE_BODY = frozenset({"level", "keys", "title", "words", "note"})
BINDING = ("keys", "title", "level", "words", "note", "actor")

# ---- task-change, task-read ----
TASK_BODY = {
    "list": frozenset({"verb"}),
    "add": frozenset({"verb", "id", "title", "due", "note", "details"}),
    "edit": frozenset({"verb", "id", "title", "due", "note", "details"}),
    "done": frozenset({"verb", "id"}),
    "drop": frozenset({"verb", "id"}),
}
GUARDED = frozenset({"pay", "rate", "salary", "compensation", "wage", "monthly_rate", "rate_monthly", "private",
                     "raw", "secret", "secrets"})
DATE = re.compile(r"[0-9]{4}-[0-9]{2}-[0-9]{2}")
CLOSED = ("done", "drop")


class Stop(Exception):
    """A disposition other than done, with its fixed reason."""

    def __init__(self, status, reason):
        super().__init__(reason)
        self.status = status
        self.reason = reason


def answer(status, reason, outputs=None, data=None):
    """The one shape of every answer: nothing goes out with a disposition other than done."""
    if status != "done":
        return {"status": status, "reason": reason, "outputs": {}, "data": None}
    return {"status": "done", "reason": reason, "outputs": outputs or {}, "data": data}


def run(op, args, port):
    """Judge one operation: always a dict of status, reason, outputs and data."""
    if not isinstance(op, str) or op not in OPERATIONS:
        return answer("refused", "unknown operation")
    try:
        return OPERATIONS[op](Call(op, args, port))
    except Stop as stop:
        return answer(stop.status, stop.reason)
    except Exception:  # a port or a document that broke its promise: nothing is claimed
        return answer("held", "the stage could not judge this call")


# ---- values ----

def is_int(value):
    return isinstance(value, int) and not isinstance(value, bool)


def is_ref(value):
    return isinstance(value, str) or is_int(value)


def one_of(value, choices):
    return isinstance(value, str) and value in choices


def canonical(value):
    return json.dumps(value, sort_keys=True, separators=(",", ":"), ensure_ascii=True, allow_nan=False)


def digest(value):
    return hashlib.sha256(canonical(value).encode()).hexdigest()


def plain(value):
    """A deep copy that is JSON and nothing else."""
    return json.loads(canonical(value))


def tokyo_day(ms):
    return (ms + TOKYO_MS) // DAY_MS


def due_ms(due):
    """A date alone (YYYY-MM-DD) is due at 23:59 of that day in Tokyo (+09:00); no date is no due time."""
    if due is None:
        return None
    if not isinstance(due, str) or not DATE.fullmatch(due):
        raise Stop("refused", "a due date is a date alone")
    try:
        day = datetime.date.fromisoformat(due).toordinal() - EPOCH_DAY
    except ValueError:
        raise Stop("refused", "a due date is a date alone") from None
    return day * DAY_MS + DUE_IN_DAY_MS - TOKYO_MS


# ---- the call: context, arguments, documents ----

def allowed(op, context):
    """The principal's role, the authenticated route, the op's own grant and no pause: all of them, every call."""
    principal, rights, paused = context.get("principal"), context.get("rights"), context.get("paused", False)
    return (one_of(principal, CALLERS[op]) and context.get("route") == ROUTE
            and isinstance(rights, list) and op in rights and (paused is False or paused is None))


def parse_args(args):
    if not isinstance(args, dict) or not ARGS.issuperset(args):
        raise Stop("refused", "unknown or malformed arguments")
    mode, day, cutoff = args.get("mode"), args.get("day"), args.get("cutoff_ms")
    if (mode is not None and not one_of(mode, MODES)) or (day is not None and not isinstance(day, str)) \
            or (cutoff is not None and not is_int(cutoff)):
        raise Stop("refused", "unknown or malformed arguments")
    body = {} if args.get("body") is None else args["body"]
    if not isinstance(body, dict):
        raise Stop("refused", "unknown or malformed arguments")
    return {"mode": mode, "cutoff_ms": cutoff, "inputs": handles(args.get("inputs")), "body": body}


def handles(inputs):
    """The input handles by logical name; a name given no handle is a document not made yet."""
    if inputs is None:
        return {}
    if not isinstance(inputs, dict) or not set(KINDS).issuperset(inputs):
        raise Stop("refused", "unknown input")
    found = {}
    for name, handle in inputs.items():
        if handle is None:
            continue
        if not isinstance(handle, dict) or not HANDLE.issuperset(handle) or not is_ref(handle.get("ref")) \
                or not (handle.get("rev") is None or is_ref(handle.get("rev"))):
            raise Stop("refused", "malformed input handle")
        found[name] = {"ref": handle["ref"], "rev": handle.get("rev")}
    return found


def limits_of(context):
    given = context.get("limits")
    given = given if isinstance(given, dict) else {}
    return {name: given[name] if is_int(given.get(name)) and given[name] >= 0 else default
            for name, default in LIMITS.items()}


def read_failed(got):
    return "refused" if isinstance(got, dict) and got.get("status") == "refused" else "held"


class Call:
    """One authorized call: its context, its arguments, its clock and limits, and its port."""

    def __init__(self, op, args, port):
        context = port.context()
        if not isinstance(context, dict):
            raise Stop("held", "no context")
        if not allowed(op, context):
            raise Stop("refused", "not authorized")
        self.port, self.context, self.principal = port, context, context["principal"]
        parsed = parse_args(args)
        self.body, self.inputs = parsed["body"], parsed["inputs"]
        self.preview = parsed["mode"] == "preview"
        now = context.get("now_ms")
        self.now = now if is_int(now) else parsed["cutoff_ms"]
        if not is_int(self.now):
            raise Stop("held", "no clock")
        self.limits = limits_of(context)

    def read(self, kind, pinned=True):
        """(handle, data) of the input ``kind`` as it is now, its pin verified unless the caller verifies it
        later; (None, None) when the call names none (a document not made yet)."""
        given = self.inputs.get(kind)
        if given is None:
            return None, None
        got = self.port.read(kind, given["ref"])
        if not isinstance(got, dict) or got.get("status", "done") != "done" or got.get("data") is None:
            raise Stop(read_failed(got), "the document could not be read")
        handle = {"ref": given["ref"], "rev": got.get("rev")}
        if pinned:
            self.pin(kind, handle)
        return handle, got["data"]

    def pin(self, kind, handle):
        """A revision the call pins and the document no longer has: conflict, nothing written."""
        given = self.inputs.get(kind)
        if handle is not None and given["rev"] is not None and handle["rev"] != given["rev"]:
            raise Stop("conflict", "the document changed since the given revision")

    def commit(self, kind, handle, data):
        """ONE write of ``kind`` over the revision read; anything but done goes back with nothing advanced."""
        ref, rev = (handle["ref"], handle["rev"]) if handle else (None, None)
        try:
            got = self.port.commit(kind, ref, rev, data)
        except Exception:
            raise Stop("unknown", "the outcome of the write is not known") from None
        status = got.get("status", "done") if isinstance(got, dict) else "unknown"
        if status == "done" and is_ref(got.get("ref")) and is_ref(got.get("rev")):
            return {"ref": got["ref"], "rev": got["rev"]}
        raise Stop(status if one_of(status, NOT_DONE) else "unknown", "the write was not done")


# ---- store-read (whole-store search and read) ----

def store_rows(store):
    if not isinstance(store, dict) or not isinstance(store.get("rows"), list):
        raise Stop("held", "the store document is not readable")
    return [row for row in store["rows"] if isinstance(row, dict) and isinstance(row.get("key"), str)]


def fields_of(row):
    fields = row.get("fields")
    return fields if isinstance(fields, dict) else {}


def stamp(row, name, other):
    for each in (name, other):
        if is_int(row.get(each)):
            return row[each]
    return 0


def monthly_rate(row):
    fields = fields_of(row)
    return next((fields[name] for name in RATE_FIELDS if is_int(fields.get(name))), None)


def by_newest(row):
    return (-stamp(row, "changed_ms", "first_ms"), -stamp(row, "first_ms", "changed_ms"), row["key"])


def by_rate(row):
    rate = monthly_rate(row)
    return (rate is None, -(rate or 0)) + by_newest(row)


def by_standing(row):
    """The representative of a cluster: the best rank (unranked last), then the newest, then the key."""
    rank = row.get("rank") if is_int(row.get("rank")) else None
    return (rank is None, rank or 0) + by_newest(row)


ORDERS = {"newest": by_newest, "rate": by_rate}


def one_per_cluster(rows):
    best = {}
    for row in rows:
        cluster = row.get("cluster")
        group = ("cluster", cluster) if isinstance(cluster, str) and cluster else ("row", row["key"])
        if group not in best or by_standing(row) < by_standing(best[group]):
            best[group] = row
    return list(best.values())


def same(value, wanted):
    return isinstance(value, str) and value.casefold() == wanted.casefold()


def text_hit(row, wanted):
    """Case-insensitive: the phrase inside one public text field, or each of its words in one of them."""
    fields = fields_of(row)
    texts = [fields[name].casefold() for name in TEXT_FIELDS if isinstance(fields.get(name), str)]
    phrase, words = wanted.casefold().strip(), wanted.casefold().split()
    return any(phrase in text for text in texts) or (bool(words) and all(
        any(word in text for text in texts) for word in words))


def rate_at_least(row, minimum):
    rate = monthly_rate(row)
    return rate is not None and rate >= minimum


FILTERS = {
    "source": lambda row, wanted: same(fields_of(row).get("source"), wanted),
    "company": lambda row, wanted: row.get("company_id") == wanted or same(fields_of(row).get("company"), wanted),
    "type": lambda row, wanted: any(same(fields_of(row).get(name), wanted) for name in TYPE_FIELDS),
    "remote": lambda row, wanted: fields_of(row).get("remote") is wanted,
    "rate": rate_at_least,
    "text": text_hit,
    # A row is in a time range when it was seen in it: changed at or after the start, first seen by the end.
    "since_ms": lambda row, start: stamp(row, "changed_ms", "first_ms") >= start,
    "until_ms": lambda row, end: stamp(row, "first_ms", "changed_ms") <= end,
    "date": lambda row, day: stamp(row, "changed_ms", "first_ms") >= tokyo_day_start(day)
    and stamp(row, "first_ms", "changed_ms") < tokyo_day_start(day) + DAY_MS,
}


def tokyo_day_start(day):
    return (datetime.date.fromisoformat(day).toordinal() - EPOCH_DAY) * DAY_MS - TOKYO_MS


def is_day(value):
    if not isinstance(value, str) or not DATE.fullmatch(value):
        return False
    try:
        datetime.date.fromisoformat(value)
    except ValueError:
        return False
    return True


QUERY = {
    "id": lambda value: isinstance(value, str),
    "source": lambda value: isinstance(value, str),
    "company": lambda value: isinstance(value, str),
    "text": lambda value: isinstance(value, str),
    "type": lambda value: isinstance(value, str),
    "remote": lambda value: isinstance(value, bool),
    "rate": is_int,
    "since_ms": is_int,
    "until_ms": is_int,
    "date": is_day,
    "sort": lambda value: one_of(value, SORTS),
    "limit": lambda value: is_int(value) and value >= 1,
}


def seal(payload):
    text = canonical(payload)
    mark = hashlib.sha256(CURSOR_SEAL + text.encode()).hexdigest()[:32]
    return base64.urlsafe_b64encode(text.encode()).decode().rstrip("=") + "." + mark


def unseal(cursor):
    """The cursor this stage gave, unmodified; anything else is refused."""
    try:
        packed, mark = cursor.split(".")
        text = base64.urlsafe_b64decode(packed + "=" * (-len(packed) % 4)).decode()
        if not hmac.compare_digest(hashlib.sha256(CURSOR_SEAL + text.encode()).hexdigest()[:32], mark):
            raise ValueError("unsealed")
        payload = json.loads(text)
        if not (is_int(payload["at"]) and payload["at"] >= 0 and isinstance(payload["query"], dict)
                and isinstance(payload["scope"], str) and isinstance(payload["store"], list)):
            raise ValueError("malformed")
    except (AttributeError, KeyError, TypeError, ValueError, UnicodeError, binascii.Error):
        raise Stop("refused", "the cursor is not one this stage gave") from None
    return payload


def store_query(body):
    """The query of the body, its sort defaulted; on a later page, the query its cursor was sealed with (a field the
    body repeats must be the same)."""
    if not (set(QUERY) | {"cursor"} | UNTRUSTED).issuperset(body):
        raise Stop("refused", "unknown field in the query")
    query = {name: body[name] for name in QUERY if name in body}
    if not all(QUERY[name](value) for name, value in query.items()):
        raise Stop("refused", "malformed field in the query")
    if "cursor" not in body:
        return dict({"sort": "newest"}, **query), None
    sealed = unseal(body["cursor"])
    if any(sealed["query"].get(name) != value for name, value in query.items()):
        raise Stop("refused", "the cursor belongs to another query")
    return sealed["query"], sealed


def store_read(call):
    query, sealed = store_query(call.body)
    handle, store = call.read("store")
    if handle is None:
        raise Stop("refused", "no store input")
    scope = scope_of(call.context)
    if sealed is not None and sealed["store"] != [handle["ref"], handle["rev"]]:
        raise Stop("conflict", "the store changed since the first page")
    if sealed is not None and sealed["scope"] != scope:
        raise Stop("conflict", "the scope changed since the first page")
    found = [row for row in store_rows(store)
             if all(FILTERS[name](row, query[name]) for name in FILTERS if name in query)]
    # A lookup by id is of one whole row; a search shows each cluster once, by its best matching row.
    found = [row for row in found if query["id"] in (row["key"], row.get("row_id"))] if "id" in query \
        else one_per_cluster(found)
    found.sort(key=ORDERS[query["sort"]])
    start = sealed["at"] if sealed else 0
    end = start + min(query.get("limit", call.limits["page_max"]), call.limits["page_max"])
    following = seal({"at": end, "query": query, "scope": scope, "store": [handle["ref"], handle["rev"]]}) \
        if end < len(found) else None
    return answer("done", "store rows", data={"rows": [project(row) for row in found[start:end]],
                                              "next_cursor": following})


def scope_of(context):
    scope = {name: context.get(name) for name in SCOPE}
    scope["rights"] = sorted(right for right in context["rights"] if isinstance(right, str))
    return digest(scope)


def project(row):
    """Only the public join fields of a row: never its raw payload, profile weights or assignment rights."""
    shown = {name: plain(row[name]) for name in PUBLIC_ROW if name in row and name != "fields"}
    if "fields" in row:
        shown["fields"] = {name: plain(value) for name, value in fields_of(row).items() if name not in NOT_PUBLIC}
    return shown


# ---- vote and votes (six-way Owner verdicts) ----

def vote_body(body):
    if not VOTE_BODY.issuperset(body):
        raise Stop("refused", "unknown field in the verdict")
    if not one_of(body.get("level"), LEVELS):
        raise Stop("refused", "not one of the six verdict levels")
    if any(body.get(name) is not None and not isinstance(body[name], str) for name in ("title", "words", "note")):
        raise Stop("refused", "malformed field in the verdict")
    keys = body.get("keys")
    if keys is not None and not (isinstance(keys, list) and all(isinstance(key, str) and key for key in keys)):
        raise Stop("refused", "the keys of a verdict are store keys")
    keys = sorted(set(keys)) if keys else None  # no keys: a verdict on a title alone
    if keys is None and not body.get("title"):
        raise Stop("refused", "a verdict names store keys or a title")
    return {"keys": keys, "title": body.get("title"), "level": body["level"], "words": body.get("words"),
            "note": body.get("note")}


def vote_history(doc):
    """The private, append-only history of filings; no document yet is no filing yet."""
    if doc is None:
        return []
    history = doc.get("history") if isinstance(doc, dict) else None
    if not isinstance(history, list) or not all(
            isinstance(entry, dict) and isinstance(entry.get("event_id"), str) and is_int(entry.get("at_ms"))
            and is_int(entry.get("seq")) for entry in history):
        raise Stop("held", "the verdict document is not readable")
    return history


def current(history):
    """The current verdicts, newest first: each key goes to the latest filing that names it (a group is split);
    a title-only verdict stands apart from every keyed one, the latest for its title."""
    taken, titles, shown = set(), set(), []
    for entry in sorted(history, key=lambda entry: entry["seq"], reverse=True):
        keys = entry.get("keys") or []
        if keys:
            mine = [key for key in keys if key not in taken]
            taken.update(keys)
        elif entry.get("title") in titles:
            continue
        else:
            mine = []
            titles.add(entry.get("title"))
        if mine or not keys:
            shown.append((entry, mine))
    shown.sort(key=lambda pair: (-pair[0]["at_ms"], -pair[0]["seq"]))
    return [{"event_id": entry["event_id"], "keys": mine, "title": entry.get("title"), "level": entry.get("level"),
             "words": entry.get("words"), "note": entry.get("note"), "actor": entry.get("actor"),
             "at_ms": entry["at_ms"]} for entry, mine in shown]


def over_limit(call, history):
    """The filing counters: of this session in a minute and an hour, of this relayer in an hour and a Tokyo day."""
    session = digest([call.context.get(name) for name in SESSION])
    mine = [entry for entry in history if entry.get("actor") == call.principal]
    ours = [entry for entry in mine if entry.get("session") == session]

    def within(entries, window):
        return sum(1 for entry in entries if call.now - entry["at_ms"] < window)

    counts = {"session_minute": within(ours, MINUTE_MS), "session_hour": within(ours, HOUR_MS),
              "relayer_hour": within(mine, HOUR_MS),
              "relayer_day": sum(1 for entry in mine if tokyo_day(entry["at_ms"]) == tokyo_day(call.now))}
    return session, any(count >= call.limits[name] for name, count in counts.items())


def vote(call):
    binding = dict(vote_body(call.body), actor=call.principal)
    event_id = call.context.get("event_id")
    if not isinstance(event_id, str) or not event_id:
        raise Stop("refused", "no source event")
    handle, doc = call.read("votes", pinned=False)  # a replay is known by the history as it is now
    history = vote_history(doc)
    earlier = [entry for entry in history if entry["event_id"] == event_id]
    if earlier:
        if all({name: entry.get(name) for name in BINDING} == binding for entry in earlier):
            return answer("done", "this event was filed already", {"votes": handle})
        raise Stop("conflict", "this event was filed with another body")
    call.pin("votes", handle)
    if binding["keys"] is not None:
        if len(binding["keys"]) > call.limits["group_max"]:
            raise Stop("refused", "too many keys in one verdict")
        store_handle, store = call.read("store")
        if store_handle is None:
            raise Stop("refused", "no store input")
        if not set(binding["keys"]).issubset(row["key"] for row in store_rows(store)):
            raise Stop("refused", "a key is not in the store")
    session, over = over_limit(call, history)
    if over:
        raise Stop("held", "the filing limit is reached")
    seq = max((entry["seq"] for entry in history), default=0) + 1
    after = {"history": history + [dict(binding, event_id=event_id, at_ms=call.now, seq=seq, session=session)]}
    if call.preview:
        return answer("done", "preview of the verdict", data={"rows": current(after["history"])})
    return answer("done", "verdict filed", {"votes": call.commit("votes", handle, after)})


def votes(call):
    if call.body:
        raise Stop("refused", "the verdict list takes no fields")
    _, doc = call.read("votes")
    return answer("done", "current verdicts", data={"rows": current(vote_history(doc))})


# ---- task-change and task-read (the Owner's reminder list) ----

def task_body(body):
    if GUARDED.intersection(body):
        raise Stop("refused", "pay and private fields are not kept on a reminder")
    verb = body.get("verb")
    if not one_of(verb, TASK_BODY) or not TASK_BODY[verb].issuperset(body):
        raise Stop("refused", "unknown reminder verb or field")
    if verb != "list" and not (isinstance(body.get("id"), str) and body["id"]):
        raise Stop("refused", "a reminder is named by its id")
    if verb == "add" and not (isinstance(body.get("title"), str) and body["title"].strip()):
        raise Stop("refused", "a new reminder has a title")
    if any(body.get(name) is not None and not isinstance(body[name], str) for name in ("title", "note", "details")):
        raise Stop("refused", "malformed reminder field")
    return verb, dict(body, due_ms=due_ms(body.get("due")))


def task_state(doc):
    if doc is None:
        return {"tasks": [], "at_ms": None, "seq": 0}
    tasks = doc.get("tasks") if isinstance(doc, dict) else None
    if not isinstance(tasks, list) or not is_int(doc.get("seq")) or not all(
            isinstance(task, dict) and isinstance(task.get("id"), str) and task.get("state") in ("open",) + CLOSED
            and is_int(task.get("added_ms")) for task in tasks):
        raise Stop("held", "the reminder document is not readable")
    return doc


def open_task(state, task_id):
    task = next((task for task in state["tasks"] if task["id"] == task_id), None)
    if task is None:
        raise Stop("refused", "no reminder has this id")
    if task["state"] != "open":
        raise Stop("conflict", "the reminder is closed")
    return task


def changed(state, now, tasks):
    return {"tasks": tasks, "at_ms": now, "seq": state["seq"] + 1}


def add(state, body, now):
    if any(task["id"] == body["id"] for task in state["tasks"]):
        raise Stop("conflict", "a reminder has this id already")
    task = {"id": body["id"], "title": body["title"], "due": body.get("due"), "due_ms": body["due_ms"],
            "added_ms": now, "state": "open", "closed_ms": None, "closed_seq": None, "note": body.get("note"),
            "details": body.get("details")}
    return changed(state, now, state["tasks"] + [task])


def edit(state, body, now):
    task = open_task(state, body["id"])
    edited = dict(task, **{name: body[name] for name in ("title", "note", "details") if name in body})
    if edited.get("title") is None or not edited["title"].strip():
        raise Stop("refused", "a reminder has a title")
    if "due" in body:
        edited.update(due=body["due"], due_ms=body["due_ms"])
    return changed(state, now, [edited if each is task else each for each in state["tasks"]])


def close(state, body, now, how):
    task = open_task(state, body["id"])
    closed = dict(task, state=how, closed_ms=now, closed_seq=state["seq"] + 1)
    return changed(state, now, [closed if each is task else each for each in state["tasks"]])


CHANGES = {
    "add": add,
    "edit": edit,
    "done": lambda state, body, now: close(state, body, now, "done"),
    "drop": lambda state, body, now: close(state, body, now, "drop"),
}


def task_view(state, call):
    """Open reminders (dated by due time, undated last, then added, then id), the titles closed in the recent
    window (newest closure first, no detail) and whether the last state time is stale; never the raw state."""
    limits, tasks = call.limits, state["tasks"]
    still_open = sorted((task for task in tasks if task["state"] == "open"), key=lambda task: (
        task.get("due_ms") is None, task.get("due_ms") or 0, task["added_ms"], task["id"]))
    recent = sorted((task for task in tasks if task["state"] in CLOSED and is_int(task.get("closed_ms"))
                     and call.now - task["closed_ms"] <= limits["recent_days"] * DAY_MS),
                    key=lambda task: (-task["closed_ms"], -(task.get("closed_seq") or 0)))
    at = state.get("at_ms")
    return {
        "open": [{"id": task["id"], "title": task.get("title"), "added_ms": task["added_ms"],
                  "due_ms": task.get("due_ms")} for task in still_open[:limits["open_max"]]],
        "closed": [{"title": task.get("title"), "closed": task["state"], "closed_ms": task["closed_ms"]}
                   for task in recent],
        # Stale only when the state is older than the bound; a state time ahead of the clock is not stale.
        "stale": is_int(at) and call.now - at > limits["stale_ms"],
    }


def task_change(call):
    verb, body = task_body(call.body)
    handle, doc = call.read("tasks")
    state = task_state(doc)
    if verb == "list":
        return answer("done", "reminders", data=task_view(state, call))
    after = CHANGES[verb](state, body, call.now)
    if call.preview:
        return answer("done", "preview of the reminders", data=task_view(after, call))
    return answer("done", "reminder changed", {"tasks": call.commit("tasks", handle, after)})


def task_read(call):
    if call.body:
        raise Stop("refused", "the reminder view takes no fields")
    _, doc = call.read("tasks")
    return answer("done", "reminders", data=task_view(task_state(doc), call))


OPERATIONS = {"store-read": store_read, "vote": vote, "votes": votes, "task-change": task_change,
              "task-read": task_read}
