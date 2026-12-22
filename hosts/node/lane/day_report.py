"""The Engine's watch entries, and its report of each civil slot, from one scoped cut
(row lane-watch-the-flow-and-report).

  entries(target, policy)      the house's entries for the Owner's Setting `talk.watch.rules`, at one exact target
  tick(cut, state)             what the entries in force say of one more cut: the next state, its rows, new reports
  wake(rules, ids, read, call) those rows handed to talk's watch, which makes the lead's wake due
  civil_slot(entry, at)        the slot a report entry owes at a moment
  digest(cut, slot)            one slot's report: the board, the held text, the machine map, the source revisions
  plan_samples(...)            a plan's use over the last hour, out of its scoped ledger (`line.spend`)

This file judges and draws, and does nothing else. It keeps no clock or timer, opens no door, asks no model, renews
no hold and touches no machine. The lane's tick hands in what it read, and keeps the state and the rows it gets back
in one commit.

A CUT is one scoped read, times in seconds:
  id, at, place   the cut's id, its moment, and the exact place it was read at
  observations    what `day_flow.snapshot` joins, and `requests` read under the same fence: [{request, at, answered}],
                  with `answered` None while it is not. Memory and disk are free GiB, credit is in US dollars, and a
                  machine's `lease` is {term, expires, renewed}, `renewed` True once a renewal is confirmed
  entries         the entries in force, as the Owner's Setting holds them
  places          the Owner's roles: {machine: {role, serves, slots}}, the stages it serves and how many jobs it takes
  fleet           the fleet card's data, as tools/house/kit/pages.py makes its section `fleet`
  versions        the version of each other source, by name
  alarms          for `digest`: what the state of this cut's tick has `raised`

What was not measured is unknown: never 0, never health and never idleness.
"""

from datetime import datetime, timedelta
import hashlib
import importlib.util
import json
import operator
from pathlib import Path
import re
import struct
import textwrap
import zlib
from zoneinfo import ZoneInfo


def _sibling(name):
    """The lane's module `name` by its fixed path: beside this file on an installed host, else in the source tree."""
    here = Path(__file__).resolve()
    path = here.with_name(f"{name}.py")
    if not path.is_file():
        path = here.parents[3] / "tools" / "lane" / path.name
    spec = importlib.util.spec_from_file_location(name, path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


day_flow = _sibling("day_flow")
day_watch = _sibling("day_watch")

MINUTE, HOUR, DAY = 60, 3600, 86400
STAGES = dict(zip(day_flow.STAGES, ("design", "blocked", "tester", "reproof", "start review", "builder", "landing",
                                    "hand check", "publish")))
HELD = ("waiting", "refused")  # someone has to answer before it goes on
TARGET = (*day_watch.TARGET, "reader")


# ---------------------------------------------------------------------------------------------------------------
# The entries
# ---------------------------------------------------------------------------------------------------------------


def _house(projection, *when, hold_s=0, cooldown_s=30 * MINUTE, **args):
    return {"projection": projection, "args": args, "when": {"all": [list(part) for part in when]},
            "hold_s": hold_s, "cooldown_s": cooldown_s, "sample_s": MINUTE}


# The house's initial values, every one the Owner's to change. `when` is all or any of [field, compare, value] over a
# projection's typed values, `hold_s` how long it must match without a gap, `cooldown_s` how soon it may say so again.
HOUSE = {
    "queue-stalled": _house("queue", ("waiting", ">", 0), ("running", "==", 0), ("spare", ">", 0),
                            hold_s=10 * MINUTE),
    "design-idle": _house("queue", ("running", "==", 0), ("ready", "<", 10), stage="design", ready="tester"),
    "response-owed": _house("wait", ("age_s", ">", 20 * MINUTE), who=["Nyx"]),
    "request-unanswered": _house("request", ("age_s", ">", 20 * MINUTE)),
    "stage-stale": _house("stage", ("age_s", ">", 2 * HOUR)),
    "gate-stale": _house("stage", ("age_s", ">", 45 * MINUTE), gate=True),
    "claim-stale": _house("claim", ("age_s", ">", 2 * HOUR)),
    "load-uneven": _house("machine", ("load_pct", ">", 85), ("peer_pct", "<", 30), hold_s=5 * MINUTE),
    "coordinator-compiles": _house("machine", ("compilers", ">", 0), role="coordinator"),
    "merge-host-compiles": _house("machine", ("compilers", ">", 0), ("landing", "==", 0), role="merge"),
    "coordinator-loaded": _house("machine", ("load", ">", 14), hold_s=5 * MINUTE, role="coordinator"),
    "disk-low": _house("machine", ("disk_gib", "<", 40)),
    "hold-unrenewed": _house("lease", ("left_s", "<=", 45 * MINUTE), ("renewed", "==", 0)),
    "wallet-low": _house("wallet", ("usd", "<", 5), pool="Agent37"),
    "usage-high": _house("plan", ("used_pct", ">=", 75), plan="Daytona", limit=100),
    "plan-runs-out": _house("plan", ("slope", ">", 0), ("left_s", "<=", 3 * HOUR), plan="Astra", limit=100),
    "refs-behind": _house("head", ("gap", ">", 5), hold_s=30 * MINUTE),
    # A report comes once a slot, and a slot is no alarm's cooldown: it has none. Its text stays under `limit`.
    "report": _house("slot", ("due", "==", 1), cooldown_s=None, interval_s=HOUR, offset_s=10 * MINUTE,
                     zone="Asia/Tokyo", limit=900),
}


def entries(target, policy=None):
    """The house's entries at exactly `target` (`TARGET`'s keys), each a whole rule of `talk.watch.rules`.

    `policy` is the Owner's: a `revision`, and under `rules`, by an entry's name, the fields to change (`when`,
    `hold_s`, `cooldown_s`, `sample_s`, single `args`, another `room`, `lead` or `reader`), or `enabled` False, which
    leaves the entry out.

    talk is handed each alarm as one counted note, so it is asked for a count of 1, at once and once an episode. The
    hold and the cooldown are judged in `tick`: talk knows no cooldown, and would count a gap in the samples as held.
    """
    policy = policy or {}
    changes = policy.get("rules", {})
    if unknown := sorted(set(changes) - set(HOUSE)):
        raise ValueError(f"the house has no entry {', '.join(unknown)}")
    made = []
    for name, house in HOUSE.items():
        change = dict(changes.get(name, {}))
        if not change.pop("enabled", True):
            continue
        entry = {**{key: target[key] for key in TARGET}, **house, **change,
                 "args": {**house["args"], **change.get("args", {})}}
        odd = sorted(set(entry) - set(TARGET) - set(house))
        if fault := f"has no {', '.join(odd)}" if odd else _fault(entry):
            raise ValueError(f"the entry {name} {fault}")
        if entry["cooldown_s"] is None:  # a Setting holds no null
            del entry["cooldown_s"]
        made.append({"rule": f"engine.{name}", "read": day_watch.READ, "revision": policy.get("revision", 1),
                     "threshold": 1, "duration_ms": 0, "slot_ms": 0, **entry})
    return made


def _fault(entry):
    """What is wrong with an entry, told when it is made and not at a tick, where it would stop the others; or None."""
    args = entry["args"]
    if not _reads(entry["when"], PROJECTIONS[entry["projection"]][1]):
        return f"has no predicate that reads: {entry['when']}"
    if entry["projection"] == "slot":
        if not (MINUTE <= args["interval_s"] <= DAY and 0 <= args["offset_s"] < DAY):
            return "has slots that come more than once a minute or not once a day"
        if args["limit"] < SHORTEST:
            return f"leaves less than {SHORTEST} characters for its text"
    return None


COMPARE = {"<": operator.lt, "<=": operator.le, "==": operator.eq, ">=": operator.ge, ">": operator.gt}


def _reads(when, fields):
    """Whether a predicate is all or any of parts, down to single comparisons of `fields` with whole numbers."""
    if isinstance(when, dict):
        return len(when) == 1 and all(how in ("all", "any") and parts and all(_reads(part, fields) for part in parts)
                                      for how, parts in when.items())
    return len(when) == 3 and when[0] in fields and when[1] in COMPARE and type(when[2]) is int


def _holds(when, values):
    """Whether typed values match a predicate: True, False, or None where what was read cannot tell."""
    if isinstance(when, dict):
        (how, parts), = when.items()
        return _settled([_holds(part, values) for part in parts], how == "any")
    field, compare, limit = when
    value = values[field]
    if isinstance(value, list):  # one value for each of several, such as a machine's peers: any one of them will do
        return _settled([_holds(when, {field: one}) for one in value], True)
    return None if value is None else COMPARE[compare](value, limit)


def _settled(said, by):
    """What several answers come to when one answer `by` settles it: `by`, else unknown if any is, else the other."""
    return by if by in said else None if None in said else not by


# ---------------------------------------------------------------------------------------------------------------
# One cut, joined once: the entries and the report both read this, so they cannot disagree
# ---------------------------------------------------------------------------------------------------------------


class _Look:
    """What one cut shows. `whole` is False when its task walk is not complete: then no task is known at all."""

    def __init__(self, cut):
        self.at, place = cut["at"], cut["place"]
        seen, _ = day_flow._read(place, cut["observations"])
        self.flow = day_flow.snapshot(place, self.at, seen)
        self.whole = self.flow["coverage"]["tasks"]
        self.items, self.claims = _items(seen, place, self.at) if self.whole else ([], [])
        read = self.whole and seen.get("requests") is not None  # under the same fence as the tasks
        self.requests = _unanswered(day_flow._entries(seen, "requests", place), self.at) if read else None
        self.machines = _machines(cut, seen, self.flow)
        self.sources = _clean({
            "cut": cut["id"], "observations": seen.get("version"), "fleet": _fleet(cut).get("freshness_ms"),
            "entries": {one["rule"]: one["revision"] for one in cut["entries"]}, **cut.get("versions", {})})

    def standing(self, stage):
        """How many wait and run in `stage`; both None when the walk is not complete."""
        entry = self.flow["stages"].get(stage, {})
        return entry.get("waiting"), entry.get("running")

    def spare(self, stage):
        """The free job slots of the machines that serve `stage`; a busy one, or one that serves others, adds none.
        None when none is known to be free and some was not measured."""
        free = [_free(one) for one in self.machines.values() if stage in one["serves"]]
        known = sum(one for one in free if one is not None)
        return known if known or None not in free else None


def _items(seen, place, at):
    """The place's current tasks as they stand at `at`: each in its stage, and each open claim."""
    tasks = day_flow._walk(day_flow._entries(seen, "pages", place), place)
    tries, records = day_flow._entries(seen, "tries", place), day_flow._entries(seen, "stages", place)
    starts = day_flow._starts(tries)
    standing, entered = day_flow._standing(records, starts, at), _entered(records, starts, at)
    ended = {(one.get("task"), one.get("attempt")) for one in tries if _by(one.get("ended"), at)}
    items, claims = [], []
    for task, (attempt, gate) in tasks.items():
        key = (task, attempt)
        since, record = standing.get(key, (None, {}))
        if record.get("stage") in STAGES and record.get("state") in day_flow.CURRENT:
            items.append({"subject": task if attempt is None else attempt, "stage": record["stage"], "gate": gate,
                          "state": record["state"], "who": record.get("who"), "since": since,
                          "entered": entered[key][1]})
        if key in starts and starts[key] <= at and key not in ended:
            claims.append({"subject": attempt, "since": starts[key]})
    return items, claims


def _by(moment, at):
    """Whether something happened at a known `moment`, no later than `at`."""
    moment = day_flow._number(moment)
    return moment is not None and moment <= at


def _unanswered(requests, at):
    """{request: since when it waits} of every request made by `at` and not answered by then."""
    return {one["request"]: one["at"] for one in requests
            if one.get("request") and _by(one.get("at"), at) and not _by(one.get("answered"), at)}


def _entered(records, starts, at):
    """(task, attempt) -> (stage, since when it is in that stage without a break): a wait that turned into a run is
    still in the same stage; one that was done there and came back is there anew."""
    known = [(day_flow._number(one.get("version")), day_flow._since(one, starts), day_flow._text(one), one)
             for one in records]
    entered = {}
    for _, since, _, one in sorted((one for one in known if one[0] is not None and _by(one[1], at)),
                                   key=lambda one: one[:3]):
        key, stage = (one.get("task"), one.get("attempt")), one.get("stage")
        stage = stage if one.get("state") in day_flow.CURRENT else None
        if entered.get(key, (None, 0))[0] != stage:
            entered[key] = (stage, since)
    return entered


def _fleet(cut):
    """The fleet card's section, empty when the cut has none."""
    return cut.get("fleet") or {}


def _machines(cut, seen, flow):
    """Every machine and pool that the fleet card, the Owner's roles or a sample names: its label, its role and its
    measures, each None where it was not measured."""
    card = {}
    for one in _fleet(cut).get("entries", []):
        if one.get("machine"):
            card[one["machine"]] = {**one, **card.get(one["machine"], {})}
    places = cut.get("places") or {}
    # The whole load of a sample is its load per core, were it of one core.
    whole = [{**one, "cores": 1} for one in day_flow._entries(seen, "machines", cut["place"])]
    loads = day_flow.snapshot(cut["place"], cut["at"], {**seen, "pages": [], "machines": whole})["machines"]
    machines = {}
    for machine in [*card, *sorted({*places, *flow["machines"]} - set(card))]:
        shown, given = card.get(machine, {}), places.get(machine, {})
        measured = flow["machines"].get(machine, {})
        per_core, jobs, compilers = (measured.get(name) for name in ("load_per_core", "jobs", "compilers"))
        machines[machine] = {
            "kind": shown.get("kind", "machine"), "machine": machine,
            "label": shown.get("name") or shown.get("offer") or machine,
            "role": given.get("role"), "serves": given.get("serves", []), "slots": given.get("slots"),
            "load_pct": None if per_core is None else round(per_core * 100, 6),
            "load": loads.get(machine, {}).get("load_per_core"),
            "memory_gib": measured.get("memory"), "disk_gib": measured.get("disk"),
            "jobs": jobs if jobs is None or isinstance(jobs, dict) else {"jobs": jobs},
            "compilers": len(compilers) if isinstance(compilers, (list, tuple)) else compilers,
            "lease": _lease(measured.get("lease"), cut["at"]), "credit_usd": measured.get("credit"),
        }
    return machines


def _lease(lease, at):
    """A hold: its term, how long it still lasts at `at` (less than 0 once it ran out), and whether a renewal is
    confirmed. None without a term and an end: it cannot be told when it runs out."""
    if not isinstance(lease, dict) or not lease.get("term") or day_flow._number(lease.get("expires")) is None:
        return None
    return {"term": lease["term"], "left_s": lease["expires"] - at, "renewed": lease.get("renewed") is True}


def _busy(machine):
    """How many jobs a machine runs, of every kind."""
    return None if machine["jobs"] is None else sum(machine["jobs"].values())


def _free(machine):
    slots, busy = machine["slots"], _busy(machine)
    return None if slots is None or busy is None else max(0, slots - busy)


# ---------------------------------------------------------------------------------------------------------------
# The projections an entry may name
# ---------------------------------------------------------------------------------------------------------------

# Each gives (what it could not read, {subject: (label, typed values)}). A subject that is no longer named is gone,
# unless it begins with one of the prefixes that could not be read: `ALL` is every subject.
ALL = ("",)


def _queues(look, args):
    ready = look.standing(args["ready"])[0] if "ready" in args else None
    found = {}
    for stage in [args["stage"]] if "stage" in args else STAGES:
        waiting, running = look.standing(stage)
        found[stage] = STAGES[stage], {"waiting": waiting, "running": running, "spare": look.spare(stage),
                                       "ready": ready}
    return (), found


def _waits(look, args):
    """What is held or queued for `who`, aged from the start of that wait."""
    held = [one for one in look.items if one["who"] in args["who"] and one["state"] in HELD]
    return () if look.whole else ALL, {one["subject"]: (f"{one['subject']} for {one['who']}",
                                                        {"age_s": look.at - one["since"]}) for one in held}


def _requests(look, args):
    return ALL if look.requests is None else (), {request: (request, {"age_s": look.at - since})
                                                  for request, since in (look.requests or {}).items()}


def _stages(look, args):
    items = [one for one in look.items if one["gate"] or not args.get("gate")]
    return () if look.whole else ALL, {one["subject"]: (f"{one['subject']} in {STAGES[one['stage']]}",
                                                        {"age_s": look.at - one["entered"]}) for one in items}


def _claims(look, args):
    """Each open claim, aged from its holder's take: another holder's take is another claim."""
    return () if look.whole else ALL, {one["subject"]: (one["subject"], {"age_s": look.at - one["since"]})
                                       for one in look.claims}


def _boxes(look, args):
    """Each machine, or those of `role` alone, beside its peers: the others that serve a stage it serves. A host the
    Owner keeps for landings serves no other stage, so it is never a builder's peer."""
    landing, found = look.standing("landing")[1], {}
    for name, one in look.machines.items():
        if args.get("role") in (None, one["role"]):
            peers = [peer["load_pct"] for other, peer in look.machines.items()
                     if other != name and set(peer["serves"]) & set(one["serves"])]
            found[name] = one["label"], {"load_pct": one["load_pct"], "load": one["load"], "peer_pct": peers,
                                         "compilers": one["compilers"], "landing": landing,
                                         "memory_gib": one["memory_gib"], "disk_gib": one["disk_gib"]}
    return (), found


def _leases(look, args):
    """Each hold on a machine, one a term. Only a confirmed renewal counts, and a hold that ran out stays run out."""
    unread, found = [], {}
    for name, one in look.machines.items():
        if one["lease"] is None:
            unread.append(f"{name}/")
        else:
            term, left, renewed = one["lease"].values()
            found[f"{name}/{term}"] = f"{one['label']} {term}", {"left_s": left, "renewed": int(renewed)}
    return tuple(unread), found


def _wallets(look, args):
    pool = look.machines.get(args["pool"], {"label": args["pool"], "credit_usd": None})
    return (), {args["pool"]: (pool["label"], {"usd": pool["credit_usd"]})}


def _plans(look, args):
    return (), {args["plan"]: (args["plan"], _plan(look.flow["usage"].get(args["plan"], {}), args["limit"]))}


def _plan(usage, limit):
    """A plan's use of its limit, and how long the rest lasts at its slope: with no trend, or a falling one, no end."""
    used, slope = usage.get("used"), usage.get("slope")
    return {"used_pct": used * 100 / limit if limit and used is not None else None, "slope": slope,
            "left_s": (limit - used) * HOUR / slope if limit and slope is not None and slope > 0 else None}


def _heads(look, args):
    return (), {"refs": ("refs", {"gap": look.flow["unpublished"]})}


def _slots(look, args):
    """The slot of the cut and no other: one that passed unseen is not caught up."""
    slot = _slot(args, look.at)
    return (), {slot: (slot, {"due": 1})}


PROJECTIONS = {
    "queue": (_queues, ("waiting", "running", "spare", "ready")),
    "wait": (_waits, ("age_s",)),
    "request": (_requests, ("age_s",)),
    "stage": (_stages, ("age_s",)),
    "claim": (_claims, ("age_s",)),
    "machine": (_boxes, ("load_pct", "load", "peer_pct", "compilers", "landing", "memory_gib", "disk_gib")),
    "lease": (_leases, ("left_s", "renewed")),
    "wallet": (_wallets, ("usd",)),
    "plan": (_plans, ("used_pct", "slope", "left_s")),
    "head": (_heads, ("gap",)),
    "slot": (_slots, ("due",)),
}


# ---------------------------------------------------------------------------------------------------------------
# One more cut
# ---------------------------------------------------------------------------------------------------------------


def tick(cut, state=None):
    """What the entries in force say of `cut`: {state, rows, reports}. `state` is what the tick before gave, or None.

    `rows` are counted notes to write at the entry's place, each by its `origin`: 1 for an alarm or a report that
    stands, 0 once it does not. The same cut again, or an older one, judges nothing and gives the standing rows again.

    An alarm is raised once its entry has matched for `hold_s` and its last one is `cooldown_s` old, for each entry and
    subject alone. A value that does not match ends the match and the alarm; the cooldown outlasts both. An unknown
    value, or a sample that was missed, begins the hold again and ends no alarm. An entry that is no longer in force,
    of its revision, loses its alarms.
    """
    at, state = cut["at"], state or {"place": cut["place"], "marks": [], "raised": []}
    if state["place"] != cut["place"]:
        raise ValueError("the state is another place's")
    if at <= state.get("at", at - 1):
        return {"state": state, "rows": [mark["row"] for mark in state["marks"] if mark["row"]], "reports": []}
    look, before = _Look(cut), {}
    for mark in state["marks"]:
        before.setdefault((mark["rule"], mark["revision"]), {})[mark["subject"]] = mark
    marks, ended, reports = [], [], []
    raised = [one for one in state["raised"] if one["at"] > at - HOUR]
    ours = [one for one in cut["entries"] if "projection" in one]  # the Setting may hold other rules beside these
    for entry in sorted(ours, key=lambda one: one["projection"] == "slot"):  # a report tells the alarms of its own cut
        known = before.pop((entry["rule"], entry["revision"]), {})
        unread, found = PROJECTIONS[entry["projection"]][0](look, entry["args"])
        for subject in {**known, **found}:
            label, values = found.get(subject, (subject, None))
            if values is None:
                said = None if subject.startswith(unread) else False
            else:
                said = _holds(entry["when"], values)
            mark, raises = _judged(entry, known.get(subject), said, at, ended)
            if raises:
                mark["row"] = _row(cut["place"], entry, subject, label, values, at)
                if entry["projection"] == "slot":
                    reports.append(digest({**cut, "alarms": raised}, civil_slot(entry, at)))
                    mark["row"].update(text=reports[-1]["held_text"], map=reports[-1]["handles"]["machine_map"])
                else:
                    raised.append({"rule": entry["rule"], "subject": subject, "label": _safe(label), "at": at})
            if mark["row"] or mark["since"] is not None or _cooling(entry, mark, at):
                marks.append({**mark, "rule": entry["rule"], "revision": entry["revision"], "subject": subject})
    ended += [mark["row"] for known in before.values() for mark in known.values() if mark["row"]]
    state = {"place": cut["place"], "cut": cut["id"], "at": at, "sources": look.sources, "marks": marks,
             "raised": raised}
    rows = [{**row, "count": 0} for row in ended] + [mark["row"] for mark in marks if mark["row"]]
    return {"state": state, "rows": rows, "reports": reports}


def _judged(entry, mark, said, at, ended):
    """One subject's mark after this sample, and whether the entry raises it now. A row that ends goes to `ended`."""
    mark = dict(mark or {"since": None, "seen": at, "raised": None, "row": None})
    missed, mark["seen"] = at - mark["seen"] >= 2 * entry["sample_s"], at
    if not said:
        mark["since"] = None
    elif mark["since"] is None or missed:
        mark["since"] = at
    raises = bool(said) and at - mark["since"] >= entry["hold_s"] and not _cooling(entry, mark, at)
    if mark["row"] and (raises or said is False):
        ended.append(mark["row"])
        mark["row"] = None
    if raises:
        mark["raised"] = at
    return mark, raises


def _cooling(entry, mark, at):
    """Whether it is too soon to raise the subject again. With no cooldown it is raised once while it matches."""
    if mark["raised"] is None:
        return False
    return at - mark["raised"] < entry["cooldown_s"] if "cooldown_s" in entry else mark["since"] is not None


def _row(place, entry, subject, label, values, at):
    """The counted note of one alarm or report. Its origin names it: the same one is the same note."""
    key = [place, entry["rule"], entry["revision"], subject] + ([at] if "cooldown_s" in entry else [])
    said = ", ".join(f"{name} {_say(value)}" for name, value in values.items() if name in _fields(entry["when"]))
    return {"rule": entry["rule"], "origin": _handle("row", key), "title": f"{entry['rule']}: {_safe(label)}",
            "text": said, "count": 1}


def _fields(when):
    """The fields a predicate compares."""
    if isinstance(when, dict):
        return {field for parts in when.values() for part in parts for field in _fields(part)}
    return {when[0]}


def wake(rules, ids, read, call):
    """Samples each rule's own notes for talk's watch, through `day_watch.refresh`: the list of its answers.

    `ids` is {rule's name: the ids its rows were written under}; `read(name, target)` and `call(verb, args)` are the
    reader's own, as `refresh` takes them. A rule with no row is not read.
    """
    answers = []
    for rule in rules:
        mine = ids.get(rule["rule"], ())
        if mine:
            answers += day_watch.refresh(
                rule, lambda name, target: [row for row in read(name, target) if row["id"] in mine], call)
    return answers


# ---------------------------------------------------------------------------------------------------------------
# The slot and its report
# ---------------------------------------------------------------------------------------------------------------


def civil_slot(entry, at):
    """The slot a report entry owes at `at`: its name, whom it is for, and how long its text may be."""
    args = entry["args"]
    return {"slot": _slot(args, at), "to": entry["lead"], "limit": args["limit"], "zone": args["zone"]}


def _slot(args, at):
    """The last slot to begin by `at`, named by its start: one every `interval_s`, from `offset_s` past midnight on, by
    the wall clock of `zone`. In an hour that clock repeats a slot begins once."""
    zone = ZoneInfo(args["zone"])
    today = datetime.fromtimestamp(at, zone).replace(hour=0, minute=0, second=0, microsecond=0, tzinfo=None)
    starts = [(day + timedelta(seconds=past)).replace(tzinfo=zone).timestamp()
              for day in (today - timedelta(days=1), today)
              for past in range(args["offset_s"], DAY, args["interval_s"])]
    begun = max(start for start in starts if start <= at)
    return datetime.fromtimestamp(begun, zone).isoformat(timespec="minutes")


def digest(cut, slot):
    """The report of `cut` for one `civil_slot`, the same each time: its `board`, the `held_text` that the lead `to`
    passes on, the `machine_map` (a PNG), a handle of each by its content, and the `source_revisions`. The text and
    the map are written from the board alone, and nothing in any of them is a path or an address."""
    look = _Look(cut)
    board = _board(cut, look, slot)
    handles = {"board": _handle("board", board)}
    text = _text(board, handles["board"], slot["limit"])
    picture = _map(board)
    handles.update(held_text=_handle("text", text), machine_map=_handle("map", picture["png"]))
    return {"slot": slot["slot"], "to": slot["to"], "board": board, "held_text": text, "machine_map": picture,
            "handles": handles, "source_revisions": look.sources}


def _board(cut, look, slot):
    """Everything the report says, in one value: the fleet card's machines with their measures, and the flow."""
    zone = ZoneInfo(slot["zone"])
    machines = list(look.machines.values())
    boxes = [one for one in machines if not _purse(one)]
    limits = {one["args"]["plan"]: one["args"]["limit"] for one in cut["entries"] if one.get("projection") == "plan"}
    usage = {**dict.fromkeys(limits, {}), **look.flow["usage"]}
    fleet = {name: _fleet(cut).get(name) for name in ("label", "freshness_ms")}
    alarms = cut.get("alarms")
    return _clean({
        "slot": slot["slot"], "clock": datetime.fromisoformat(slot["slot"]).astimezone(zone).strftime("%H:%M %Z"),
        "cut": cut["id"], "at": look.at, "place": cut["place"], "whole": look.whole,
        "stages": _lane(look, "stages"), "gate": _lane(look, "gate"), "narrowest": _narrowest(look),
        "waiting_on": _waiting_on(look),
        "fleet": {**fleet, "entries": machines},
        "totals": {"machines": len(boxes), "jobs": _total(map(_busy, boxes)),
                   **{name: _total(one[name] for one in boxes)
                      for name in ("slots", "compilers", "memory_gib", "disk_gib")}},
        "holds": sorted(({"label": one["label"], **one["lease"]} for one in machines if one["lease"]),
                        key=lambda one: (one["left_s"], one["label"], one["term"])),
        "plans": {plan: {"used": use.get("used"), "limit": limits.get(plan), **_plan(use, limits.get(plan))}
                  for plan, use in usage.items()},
        "unpublished": look.flow["unpublished"],
        "alarms": alarms and [{**one, "clock": datetime.fromtimestamp(one["at"], zone).strftime("%H:%M")}
                              for one in alarms],
    })


def _lane(look, name):
    """The `stages` of the place, or its `gate` slice: what stands in each, every state apart, and its oldest wait."""
    lane = {}
    for stage, entry in look.flow[name].items():
        here = [one for one in look.items if one["stage"] == stage and (one["gate"] or name == "stages")]
        waits = sorted((one["since"], one["subject"]) for one in here if one["state"] == "waiting")
        lane[stage] = {"label": STAGES[stage], "done": entry["done"], "oldest_s": entry["oldest"],
                       "oldest": waits[0][1] if waits else None,
                       **{state: sum(one["state"] == state for one in here) for state in day_flow.CURRENT}}
    return lane


def _narrowest(look):
    """The stage with the oldest wait that a free machine could take, else with the oldest wait at all; of two alike
    the earlier stage. None when nothing waits."""
    waits = [(stage, entry["oldest"]) for stage, entry in look.flow["stages"].items() if entry["waiting"]]
    if not waits:
        return None
    stage, oldest = max([one for one in waits if look.spare(one[0])] or waits, key=lambda one: one[1])
    return {"stage": stage, "label": STAGES[stage], "oldest_s": oldest, "spare": look.spare(stage)}


def _waiting_on(look):
    """Whose answer is next, the longest wait first: of every task that is held, and of every request without one."""
    owed = {}
    for one in look.items:
        if one["state"] in HELD:
            owed.setdefault(one["who"] or "no one named", []).append(look.at - one["since"])
    if look.requests:
        owed.setdefault("unanswered requests", []).extend(look.at - since for since in look.requests.values())
    return sorted(({"who": who, "count": len(ages), "oldest_s": max(ages)} for who, ages in owed.items()),
                  key=lambda one: (-one["oldest_s"], one["who"]))


def _purse(machine):
    """A pool of which nothing but its credit is known: no box to count."""
    return machine["credit_usd"] is not None and all(
        machine[name] is None for name in ("role", "slots", "load_pct", "memory_gib", "disk_gib", "jobs", "compilers"))


def _total(values):
    """The sum of what was measured, None when nothing was, and how many were not."""
    values = list(values)
    known = [value for value in values if value is not None]
    return {"sum": sum(known) if known else None, "unknown": len(values) - len(known)}


# ---------------------------------------------------------------------------------------------------------------
# Words
# ---------------------------------------------------------------------------------------------------------------

PRIVATE = re.compile(r"\S*(?://|\\|(?<!\w)~?/|/\S*/)\S*")  # an address, a path of another system, a path
LONG_ID = re.compile(r"\b([0-9a-f]{12})[0-9a-f]{20,}\b")


def _clean(value):
    """The same value with every path and address in its texts struck out."""
    if isinstance(value, dict):
        return {_clean(key): _clean(one) for key, one in value.items()}
    if isinstance(value, (list, tuple)):
        return [_clean(one) for one in value]
    return PRIVATE.sub("[private]", value) if isinstance(value, str) else value


def _safe(text):
    """A label to show, on one line: clean, and a long id by its first digits."""
    return LONG_ID.sub(r"\1", " ".join(_clean(str(text)).split()))


def _handle(kind, value):
    """A name for `value` by its content alone: it says nothing of it, and only its own place can look it up."""
    data = value if isinstance(value, bytes) else json.dumps(value, sort_keys=True).encode()
    return f"{kind}:{hashlib.sha256(data).hexdigest()[:24]}"


def _say(value, unit=""):
    """A measure in words; of several the lowest."""
    if isinstance(value, list):
        value = min((one for one in value if one is not None), default=None)
    if value is None:
        return "unknown"
    return (f"{value:.2f}".rstrip("0").rstrip(".") if isinstance(value, float) else str(value)) + unit


def _age(seconds):
    if seconds is None:
        return "unknown"
    minutes = int(seconds // MINUTE)
    return f"{minutes // 60}h{minutes % 60:02d}m" if minutes >= 60 else f"{minutes}m"


def _sum(total, unit=""):
    more = f" (+{total['unknown']} unknown)" if total["unknown"] and total["sum"] is not None else ""
    return _say(total["sum"], unit) + more


def _left(hold):
    """A hold in words: when it ends, or that it has, and whether a renewal is confirmed."""
    left = f"ends in {_age(hold['left_s'])}" if hold["left_s"] > 0 else f"ended {_age(-hold['left_s'])} ago"
    return f"{_safe(hold['term'])} {left}, {'renewed' if hold['renewed'] else 'not renewed'}"


# ---------------------------------------------------------------------------------------------------------------
# The held text
# ---------------------------------------------------------------------------------------------------------------

# Where detail gives way to its count when the text is too long, in this order.
YIELDS = ("Machines", "Alarms", "Gate", "Waiting on", "Plans", "Holds")
SHORTEST = 200  # characters that always hold the count of the holds and the board's handle


def _text(board, handle, limit):
    """The held text, shorter than `limit` characters. When it leaves anything out it names the board, which has it
    all, by its handle; how many holds there are it never leaves out."""
    full, counted = _lines(board)
    choices = [{**full, **{topic: counted[topic] for topic in YIELDS[:given]}} for given in range(len(YIELDS) + 1)]
    for lines in (*choices, {"Holds": counted["Holds"]}, {"Holds": len(board["holds"])}):
        text = "\n".join([f"Lane report {board['clock']}, cut {_safe(board['cut'])[:40]}",
                          *(f"{topic}: {line}" for topic, line in lines.items()),
                          *([] if lines is choices[0] else [f"More: {handle}"])])
        if len(text) < limit:
            return text
    raise ValueError(f"no report fits under {limit} characters")


def _lines(board):
    """({topic: its line in full}, {topic of `YIELDS`: its line as counts})."""
    stages, gate, narrowest = board["stages"], board["gate"], board["narrowest"]
    totals, holds, alarms = board["totals"], board["holds"], board["alarms"]
    unknown = "unknown, the task walk is not complete"
    full = {"Last hour": unknown, "Gate": unknown, "Narrowest": unknown, "Waiting on": unknown}
    counted = {"Gate": unknown, "Waiting on": unknown}
    if board["whole"]:
        full["Last hour"] = f"{stages['landing']['done']} landed, {stages['publish']['done']} published"
        full["Gate"] = "; ".join(f"{one['label']} {_states(one)}" for one in gate.values() if _states(one)) or "empty"
        counted["Gate"] = _states({state: sum(one[state] for one in gate.values()) for state in day_flow.CURRENT}
                                  ) or "empty"
        full["Narrowest"] = "no waiting" if narrowest is None else (
            f"{narrowest['label']}, oldest {_age(narrowest['oldest_s'])}, {_say(narrowest['spare'])} free")
        owed = board["waiting_on"]
        full["Waiting on"] = "; ".join(f"{_safe(one['who'])} {one['count']}, oldest {_age(one['oldest_s'])}"
                                       for one in owed) or "no one"
        counted["Waiting on"] = "no one" if not owed else (
            f"{sum(one['count'] for one in owed)} answers, oldest {_age(owed[0]['oldest_s'])}")
    counted["Machines"] = (f"{totals['machines']}, jobs {_sum(totals['jobs'])} of {_sum(totals['slots'])}, "
                           f"compilers {_sum(totals['compilers'])}, memory {_sum(totals['memory_gib'], ' GiB')}, "
                           f"disk {_sum(totals['disk_gib'], ' GiB')}")
    full["Machines"] = "\n- ".join([counted["Machines"], *(
        f"{_safe(one['label'])}: {'; '.join(_measures(one)[1:])}" for one in board["fleet"]["entries"])])
    full["Holds"] = "; ".join(f"{_safe(one['label'])} {_left(one)}" for one in holds) or "none"
    counted["Holds"] = "none"
    if holds:
        bare = [one for one in holds if not one["renewed"]]
        first = (bare or holds)[0]
        counted["Holds"] = f"{len(holds)}, {len(bare)} not renewed, first {_safe(first['label'])} {_left(first)}"
    full["Plans"] = "; ".join(f"{_safe(plan)} {_use(use)}" for plan, use in board["plans"].items()) or "none"
    counted["Plans"] = f"{len(board['plans'])}"
    full["Unpublished"] = _say(board["unpublished"])
    rules = [one["rule"].removeprefix("engine.") for one in alarms or []]
    full["Alarms"] = counted["Alarms"] = "unknown" if alarms is None else "none"
    if alarms:
        full["Alarms"] = "; ".join(f"{one['clock']} {rule} {_safe(one['label'])}" for rule, one in zip(rules, alarms))
        counts = ", ".join(f"{rule} {rules.count(rule)}" for rule in dict.fromkeys(rules))
        counted["Alarms"] = f"{len(rules)} ({counts})"
    return full, counted


def _states(entry):
    """What stands in a stage, each state that anything is in: refused and unknown are not waiting."""
    return " ".join(f"{entry[state]} {state}" for state in day_flow.CURRENT if entry[state])


def _use(plan):
    limit = f" of {_say(plan['limit'])}" if plan["limit"] else ""
    trend = "no trend" if plan["slope"] is None else f"{_say(plan['slope'])}/h"
    return f"{_say(plan['used'])}{limit}, {trend}" + (f", {_age(plan['left_s'])} left" if plan["left_s"] else "")


def _measures(machine):
    """One machine in words, for the text and for the map: its label, then its role and its measures."""
    if _purse(machine):
        return [machine["label"], f"credit {_say(machine['credit_usd'])} USD"]
    kinds = ", ".join(f"{kind} {count}" for kind, count in (machine["jobs"] or {}).items())
    said = [machine["label"], f"role {machine['role'] or 'unknown'}",
            f"load {_say(machine['load_pct'], '% of its cores')}",
            f"memory {_say(machine['memory_gib'], ' GiB')}, disk {_say(machine['disk_gib'], ' GiB')}",
            f"jobs {_say(_busy(machine))} of {_say(machine['slots'])}" + (f": {kinds}" if kinds else ""),
            f"compilers {_say(machine['compilers'])}"]
    return said + ([f"credit {_say(machine['credit_usd'])} USD"] if machine["credit_usd"] is not None else [])


# ---------------------------------------------------------------------------------------------------------------
# The machine map
# ---------------------------------------------------------------------------------------------------------------

# Five columns a character from space to tilde, two hex digits a column, its lowest bit the top row of eight.
GLYPHS = bytes.fromhex(
    "000000000000005f00000007000700147f147f14242a7f2a12231308646236495620500008070300001c2241000041221c00"
    "2a1c7f1c2a08083e080800807030000808080808000060600020100804023e5149453e00427f400072494949462141494d33"
    "1814127f1027454545393c4a49493141211109073649494936464949291e0000140000004034000000081422411414141414"
    "00412214080201590906" "3e415d594e7c1211127c7f494949363e414141227f4141413e7f494949417f090909013e41415173"
    "7f0808087f00417f41002040413f017f081422417f404040407f021c027f7f0408107f3e4141413e7f090909063e4151215e"
    "7f09192946264949493203017f01033f4040403f1f2040201f3f4038403f631408146303047804036159494d43007f414141"
    "020408102000414141" "7f0402010204404040404000030708002054547840" "7f284444383844444428384444287f3854545418"
    "00087e090218a4a49c787f0804047800447d40002040403d007f1028440000417f40007c047804787c08040478384444" "4438"
    "fc18242418182424" "18fc7c0804040848545454240404" "3f44243c4040207c1c2040201c3c4030403c44281028444c9090907c"
    "4464544c440008364100000077000000413608000201020402")
UNDRAWN = bytes.fromhex("7f4141417f")  # a character with no glyph shows as a box

SCALE = 2  # pixels a dot
CELL = (6 * SCALE, 9 * SCALE)  # one character with the gap around it
TILE = 34  # characters a tile, two tiles a row
PALETTE = bytes.fromhex("10151c" "ffffff" "1d4a63" "4d4d4d" "8a1f1f")
GROUND, INK, MEASURED, UNMEASURED, ALARMED = range(5)


def _map(board):
    """The board's machines drawn as tiles under their totals: {media_type, width, height, png}. Every character
    stands on one grid of `CELL`s, white. A tile is red when an alarm of the hour names its machine, grey when its
    load was not measured."""
    wide = 2 * TILE + 3
    _, counted = _lines(board)
    said = (f"Machines {board['clock']}, cut {_safe(board['cut'])}", f"Total {counted['Machines']}")
    header = [line for text in said for line in textwrap.wrap(text, wide - 2)]
    alarmed = [one["subject"] for one in board["alarms"] or []]
    tiles = []
    for one in board["fleet"]["entries"]:
        said = _measures(one) + ([f"hold {_left(one['lease'])}"] if one["lease"] else [])
        named = any(subject == one["machine"] or subject.startswith(f"{one['machine']}/") for subject in alarmed)
        paper = ALARMED if named else UNMEASURED if one["load_pct"] is None and not _purse(one) else MEASURED
        tiles.append((paper, [line for text in said for line in textwrap.wrap(_safe(text), TILE - 2)]))
    drawn, row = [(None, 1, 1, header)], len(header) + 2
    for pair in (tiles[first:first + 2] for first in range(0, len(tiles), 2)):
        tall = max(len(lines) for _, lines in pair)
        drawn += [(paper, 2 + side * (TILE + 1), row, lines + [""] * (tall - len(lines)))
                  for side, (paper, lines) in enumerate(pair)]
        row += tall + 1
    canvas = [bytearray([GROUND]) * (wide * CELL[0]) for _ in range(row * CELL[1])]
    for paper, column, top, lines in drawn:
        if paper is not None:
            for y in range(top * CELL[1] - CELL[1] // 3, (top + len(lines)) * CELL[1] + CELL[1] // 3 - SCALE):
                left = (column - 1) * CELL[0]
                canvas[y][left:left + TILE * CELL[0]] = bytes([paper]) * (TILE * CELL[0])
        for down, line in enumerate(lines):
            _write(canvas, column, top + down, line)
    return {"media_type": "image/png", "width": len(canvas[0]), "height": len(canvas), "png": _png(canvas)}


def _write(canvas, column, row, text):
    """Draws `text` in ink from the cell at `column` and `row` on."""
    for place, character in enumerate(text, column):
        first = (ord(character) - 32) * 5
        glyph = GLYPHS[first:first + 5] if " " <= character <= "~" else UNDRAWN
        for x in range(5 * SCALE):
            for y in range(8 * SCALE):
                if glyph[x // SCALE] >> y // SCALE & 1:
                    canvas[row * CELL[1] + y][place * CELL[0] + x] = INK


def _png(canvas):
    """The canvas as a PNG of one palette index a pixel."""
    def chunk(kind, body):
        return struct.pack(">I", len(body)) + kind + body + struct.pack(">I", zlib.crc32(kind + body))
    header = struct.pack(">IIBBBBB", len(canvas[0]), len(canvas), 8, 3, 0, 0, 0)
    pixels = b"".join(b"\0" + line for line in canvas)
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header) + chunk(b"PLTE", PALETTE)
            + chunk(b"IDAT", zlib.compress(pixels, 9)) + chunk(b"IEND", b""))


# ---------------------------------------------------------------------------------------------------------------
# A plan's use, out of the scoped ledger
# ---------------------------------------------------------------------------------------------------------------


def plan_samples(plan, period, pages, at):
    """`plans` samples for `day_flow`, out of one whole `line.spend` read of `period` ({from, to}, in ms, as it was
    asked for): what the plan's line was charged by an hour before `at`, or by the period's start when that is later,
    and by `at`. `pages` are the read's answers in order, each with the cursor it was asked `after`. [] when they are
    not the whole read, or `at` lies outside the period: a part of a ledger is no measure."""
    asked, given = [page["after"] for page in pages], [page["next"] for page in pages]
    start, end = period["from"] / 1000, period["to"] / 1000
    if not pages or [None, *given] != [*asked, None] or None in given[:-1] or not start <= at < end:
        return []
    charges = [(one["at"] / 1000, one["charged"]) for page in pages for one in page["entries"]]
    return [{"plan": plan, "period": f"{period['from']}-{period['to']}", "version": len(charges), "at": moment,
             "used": sum(charged for when, charged in charges if when <= moment)}
            for moment in sorted({max(start, at - HOUR), at})]
