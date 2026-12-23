"""Helper orders: a lead's two doors, one signed request for each lane and id, one slot, one ticket.

`python3 -I tools/house/kit/orders.py OP` reads ONE frame on stdin, {vault, place, room, lead, phase,
source, revision, settings, input} with OP its phase, and prints ONE reply {state, refs, reason}:

  request  the lead's direct command: input {"order": ORDER}
  after    the lead's boxed list, whole and in the order of its file: input {"orders": [ORDER, ...]}
  read     what became of the lead's orders: input {} or {"lane", "id"}; `before` answers the same
  tick     with the issuer's key, one pass over the lanes of the pool; with a lead's key,
           `job authorize` for each of its orders that holds a slot

`request` and `read` exit 0 accepted, 75 waiting or not known, 2 refused. The phases a host step drives
exit 0 with their reply. The first ref of `request`, `after` and `read` is {"basis": [{count, helper,
model, cost}]}. These doors only file requests, so it is shown before anything can start. Every other
ref is one order: {lane, id, status, reason, why, request, ticket, order, result}.

ORDER is {lane, id, helper, need, type, difficulty, row, brief, inputs} and, null or left out,
{deadline, effort, role, route, roots}. `helper` is astra (a worker) or fable (a reviewer), `row` the task
the lead has given out, `inputs` names under the lane's input folder, `deadline` the minutes the
work may run (`helpers.default_min` when none is named), `route` one offer by name, `roots` where the
result may be written. A lane goes by its own name or an alias of the profile. A request is never
amended: the same words under a filed id are that request, other words are refused.

The lead's kit runs the lead's phases and the issuer's seat runs the pass. Neither has the other's key,
and the door's receipt says which seat this is. Every record is a Note at the lane's place, written once
by one of the two (the issuer edits its `standing` alone), so a restart finds all of it again:

  request   the order as the lead wrote it, the task as given out and each input at its hash
  pack      a reviewer's one file: writing it puts its words through the vault's own secret scan
  list      the ids of the newest list, in the order of the file
  release   the issuer's: a slot for one try, how long the order waited, whether the start is borrowed
  plan      the frozen words of `job authorize`, kept before it is called
  job       the `request job` handle. The house clock alone redeems it, with the carrier's key.
  outcome   what became of the slot. One that came back returns the order to its wait.
  standing  the issuer's: why each order waits

ONEIRON_PROGRAM (an absolute path, never searched for), ONEIRON_DOOR, ONEIRON_AS and
ONEIRON_KIT_PROFILE are all this reads of its environment. The profile holds no key and no path to one:

  {issuer, state, lanes: {NAME: LANE}, workers: {astra, fable: WORKER}, credits: [{offer, until}]}
  LANE    {aliases, place, room, lead, carrier, grant, machine, inputs, roots,
           astra: {parallel, day} or null, fable: {day} or null}
  WORKER  {roles, entry, pin, threads, memory_mib, disk_mib, tasks, grace_ms}

`state` is the issuer's own folder, for its lock. `credits` are the offers a review may use and the
moment (ms) each one ends. A review goes to the able one that ends first, and to nothing else.
"""

import contextlib
import fcntl
import hashlib
import json
import os
import re
import stat
import subprocess
import sys
import time
from array import array
from pathlib import Path

LAUNCH = ("ONEIRON_PROGRAM", "ONEIRON_DOOR", "ONEIRON_AS", "ONEIRON_KIT_PROFILE")
POOL = Path(__file__).resolve().with_name("pool.py")
PHASES = ("before", "after", "tick", "request", "read")
FRAME = {"vault", "place", "room", "lead", "phase", "source", "revision", "settings", "input"}
NEEDED = {"lane", "id", "helper", "need", "type", "difficulty", "row", "brief", "inputs"}
OPTIONAL = {"deadline": None, "effort": None, "role": None, "route": None, "roots": []}
HELPERS = ("astra", "fable")
# Every name the group `helpers` of the lead's map may hold (packs/pack-talk/src/lead_defaults.rs). A budget the map
# does not name is no limit, and a wait it does not name holds nothing back.
SETTINGS = {"intake_min", "request_id_chars", "default_min", "pool_slots", "ageing_min", "fable_kib",
            "fable_settle_min"}
PRODUCTS = {"result": "Result", "review": "Review", "ideas": "Ideas"}
DIFFICULTIES = ("easy", "medium", "hard", "hardest")
EFFORTS = (None, "light", "medium", "high", "xhigh", "max")
IDENTIFIER = re.compile(r"01[0-9a-f]{64}")
NAME = re.compile(r"[A-Za-z0-9][A-Za-z0-9._-]*")
ENDS = ("finished", "failed", "cancelled", "refused", "returned")
REFS = ("ticket", "order", "result", "verdict")
# What was filed is no longer so. No later policy mends that, and the work needs a new id.
FOR_GOOD = ("amended", "order", "inputs_changed", "row_changed")
HOLDS_A_SECRET = "secret.content_holds_a_secret"
NO_TICKET = "gpu.invalid_binding"
NO_OFFER = "model.no_offer"
# The ends of a try that prove nothing of it ran: the scope never took its key, or its launch was refused.
NEVER_RAN = ("gpu.never_started", "gpu.start_window_passed", "gpu.invalid_binding")
MINUTE_MS = 60_000
DAY_MS = 86_400_000
WEEK = 7 * 24 * 60  # minutes: the longest one job may be asked to run
CALL_SECONDS = 120

# What each safe code says to a person.
WHY = {
    "accepted": "It holds a slot, and the lead's kit is getting its ticket.",
    "amended": "The request was changed after it was filed. Order the work again under a new id.",
    "authorised": "Its ticket is authorised. The house clock places the job.",
    "broke_off": "This step broke off. The vault's Notes say how far it came.",
    "cancelled": "The job was cancelled.",
    "changed": "This id already names another order. Order changed work under a new id.",
    "day_spent": "The day's starts for this helper are used up.",
    "denied": "The vault refused the ticket. The grant, the room or the task no longer stands.",
    "door_silent": "The vault gave no answer. Nothing is sent again before it is asked what stands.",
    "effort": "The effort is light, medium, high, xhigh or max, or left out.",
    "failed": "The job ran and failed.",
    "finished": "The job is done and its result is in the vault.",
    "frame": "The frame is not one this door reads.",
    "held": "The vault waits for an answer before it goes on.",
    "id": "The id is too long or holds more than letters, digits, dots, dashes and underscores.",
    "inputs": "An input is not a plain file under the lane's input folder.",
    "inputs_settling": "An input is still being written. It is taken once it stands still.",
    "inputs_changed": "An input changed after the order was filed. Order the work again under a new id.",
    "lane_not_approved": "This lane may not use this helper.",
    "lane_unknown": "This lead has no lane of that name.",
    "listed": "The list is filed.",
    "launch": "The launch gives no absolute program, door, key folder or profile.",
    "no_credit": "No approved credit is left. The pack stays as it is and the order waits.",
    "no_offer": "No offer the plan pays for can take it now.",
    "no_order": "No order of that id is filed.",
    "not_placed": "The ticket was not redeemed in time and is withdrawn. The order waits again.",
    "not_started": "The job was given up before anything of it ran. The order waits again.",
    "not_the_lead": "This key is not the lead of this place and room.",
    "order": "The order lacks a field, or holds one that does not read.",
    "pack": "A review takes one text file and may write nowhere.",
    "pack_settling": "The pack changed a moment ago. It is taken once it stands still.",
    "pack_too_big": "The pack is over the house's size for one review.",
    "pass_running": "Another pass of the pool is running.",
    "policy_changed": "The house's values changed after this step began.",
    "pool": "The ranker gave no answer, so no slot is given.",
    "pool_full": "Every helper slot is in use.",
    "profile": "The profile does not read.",
    "queued": "It is filed and waits for its slot.",
    "role": "This helper has no such role.",
    "roots": "A write root is not one this lane was approved for.",
    "route": "A review goes to an approved credit alone.",
    "row": "The task is not one this lead has given out.",
    "row_changed": "The task changed after the order was filed. Order the work again under a new id.",
    "running": "The job is placed.",
    "secret_shaped": "The words hold something shaped like a secret. No order was filed.",
    "settings": "The house's helper values do not read.",
    "switched_off": "Helper orders are switched off for this place.",
    "told": "This is how each order stands.",
    "twice_in_list": "The list names this id twice, with different words.",
    "unanswered": "The vault has not answered for its ticket. It may wait for the Owner's yes.",
    "vault": "The door serves another vault.",
    "vault_refused": "The vault refused this step. The key lacks a power here, or a rule forbids it.",
    "withdrawn": "The newest list no longer asks for it, so it is not started.",
}
# What a status is to the caller. Every other status is a refusal.
STATES = {"waiting": "waiting", "accepted": "done", "authorised": "done", "running": "done",
          "finished": "done", "unknown": "unknown"}


class Stop(Exception):
    """Nothing more is done here, and the reply says why by a safe code."""

    def __init__(self, reason, state="refused"):
        super().__init__(reason)
        self.reason = reason
        self.state = state


class Refusal(Exception):
    """The vault refused one call, by this word."""

    reason = "vault_refused"
    state = "refused"


def require(condition, reason):
    if not condition:
        raise Stop(reason)


def encode(value):
    return json.dumps(value, allow_nan=False, ensure_ascii=False, sort_keys=True,
                      separators=(",", ":"))


def decode(data):
    def once(pairs):
        fields = dict(pairs)
        if len(fields) != len(pairs):
            raise ValueError("a field is given twice")
        return fields

    return json.loads(data, object_pairs_hook=once)


def key_of(*fields):
    """The key of one effect: each field after its own length, so no two lists of fields share one."""
    digest = hashlib.sha256()
    for field in fields:
        data = encode(field).encode()
        digest.update(len(data).to_bytes(8, "big"))
        digest.update(data)
    return digest.hexdigest()


def is_count(value, least=0):
    return type(value) is int and value >= least


def is_text(value):
    return isinstance(value, str) and value.strip() != ""


def is_id(value):
    return isinstance(value, str) and IDENTIFIER.fullmatch(value) is not None


def is_plain(name):
    """A relative name that stays under its folder, as the job's own scope reads one."""
    return (isinstance(name, str) and name.isprintable() and "\\" not in name
            and all(part not in ("", ".", "..") for part in name.split("/")))


# BLAKE3, the hash the vault and the job's scope pin a file by. Python has none, and the program
# offers none, so it is here. `ones` holds a 1 for each block that is hashed side by side: a word of
# every block sits in one integer, 64 bits apart, which leaves each sum room for its carry.

START = (0x6A09E667, 0xBB67AE85, 0x3C6EF372, 0xA54FF53A, 0x510E527F, 0x9B05688C, 0x1F83D9AB, 0x5BE0CD19)
ORDER = (2, 6, 3, 10, 7, 0, 4, 13, 1, 11, 12, 5, 9, 14, 15, 8)
MIXES = ((0, 4, 8, 12), (1, 5, 9, 13), (2, 6, 10, 14), (3, 7, 11, 15),
         (0, 5, 10, 15), (1, 6, 11, 12), (2, 7, 8, 13), (3, 4, 9, 14))
FIRST, LAST, PARENT, ROOT = 1, 2, 4, 8


def compress(chain, block, counter, length, flags, ones):
    mask = ones * 0xFFFFFFFF
    v = [*chain, *(word * ones for word in START[:4]), counter, 0, length * ones, flags * ones]
    for _ in range(7):
        for i, (a, b, c, d) in enumerate(MIXES):
            for word, right, left in ((block[2 * i], 16, 12), (block[2 * i + 1], 8, 7)):
                v[a] = (v[a] + v[b] + word) & mask
                turned = v[d] ^ v[a]
                v[d] = (turned >> right | turned << 32 - right) & mask
                v[c] = (v[c] + v[d]) & mask
                turned = v[b] ^ v[c]
                v[b] = (turned >> left | turned << 32 - left) & mask
        block = [block[i] for i in ORDER]
    return [v[i] ^ v[i + 8] for i in range(8)]


def abreast(words):
    return int.from_bytes(array("Q", words).tobytes(), "little")


def apart(value, count):
    return array("Q", value.to_bytes(8 * count, "little"))


def chunks(data, first, count, root=0):
    """The chain words of `count` chunks of equal length, the first of them chunk number `first`."""
    ones = abreast([1] * count)
    size = len(data) // count
    chain = [word * ones for word in START]
    blocks = max(1, -(-size // 64))
    words = array("I", data.ljust(blocks * 64, b"\0") if count == 1 else data)
    each = blocks * 16
    for n in range(blocks):
        block = [abreast(words[16 * n + i::each]) for i in range(16)]
        flags = (FIRST if n == 0 else 0) | (LAST | root if n == blocks - 1 else 0)
        chain = compress(chain, block, abreast(range(first, first + count)),
                         min(64, size - 64 * n), flags, ones)
    return [apart(word, count) for word in chain]


def blake3(data):
    whole = max(0, (len(data) - 1) // 1024)
    tail = chunks(data[whole * 1024:], whole, 1, 0 if whole else ROOT)
    level = tail
    if whole:
        level = [a + b for a, b in zip(chunks(data[:whole * 1024], 0, whole), tail)]
    while (count := len(level[0])) > 1:
        pairs = count // 2
        ones = abreast([1] * pairs)
        block = [abreast(word[side:2 * pairs:2]) for side in (0, 1) for word in level]
        joined = compress([word * ones for word in START], block, 0, 64,
                          PARENT | (ROOT if count == 2 else 0), ones)
        level = [apart(word, pairs) + old[2 * pairs:] for word, old in zip(joined, level)]
    return b"".join(word[0].to_bytes(4, "little") for word in level).hex()


# The two forms of the vault that its JSON does not show: a workload's `spec`, and the end of
# `tasks.get`, which tells how the task was given out.

def number(n):
    out = bytearray()
    while n > 127:
        out.append(n & 127 | 128)
        n >>= 7
    return bytes([*out, n])


def counted(data):
    return number(len(data)) + data


class Packed:
    def __init__(self, data):
        self.data = data
        self.at = 0

    def take(self, size):
        require(self.at + size <= len(self.data), "row")
        self.at += size
        return self.data[self.at - size:self.at]

    def number(self):
        value = shift = 0
        while (byte := self.take(1)[0]) > 127:
            value |= (byte & 127) << shift
            shift += 7
        return value | byte << shift

    def run(self):
        return self.take(self.number())

    def id(self):
        return self.run().hex()

    def axis(self):
        return {"One": self.id()} if self.number() else "Whole"


def given_out(raw):
    """The task as the lead gave it out, from the answer of `tasks.get` asked for it. None: it is not."""
    size = int.from_bytes(raw[-4:], "little")
    view = Packed(raw[len(raw) - 4 - size:-4])
    if not view.number():
        return None
    seen = {
        "task": view.id(),
        "place": {"world": view.id(), "facet": view.axis(), "relationship": view.axis(),
                  "project": view.axis()},
        "given": view.id(), "by": view.id(), "to": view.id(),
        "attempt": view.id() if view.number() else None,
        "revision": view.number(),
        "digest": list(view.take(32)),
    }
    seen["versions"] = [[{"table": view.run().decode(), "key": list(view.run())}, view.id()]
                        for _ in range(view.number())]
    require(view.at == len(view.data), "row")
    return seen


class Vault:
    """The linked program under this seat's key. It is given the door and nothing else of the launch."""

    def __init__(self, program, door, folder, name):
        self.program = program
        self.door = door
        self.folder = folder
        self.name = name
        self.actor = None
        self.read = {}
        code, out = self.run("status")
        require(code == 0 and decode(out)["vault"] == name, "vault")

    def run(self, *args, text=""):
        try:
            done = subprocess.run([self.program, *args], input=text.encode(), stdout=subprocess.PIPE,
                                  stderr=subprocess.DEVNULL, env={"ONEIRON_DOOR": self.door},
                                  timeout=CALL_SECONDS)
        except (OSError, subprocess.SubprocessError) as error:
            raise Stop("door_silent", "unknown") from error
        return done.returncode, done.stdout

    def call(self, place, verb, args=None, name=None, raw=None):
        """One call's answer. A name makes it one act, however often it is asked."""
        how = ["--args-stdin"] if raw is None else ["--args-raw", raw]
        named = [] if name is None else ["--call", name]
        code, out = self.run("--as", self.folder, "call", verb, "--place", encode(place), *how, *named,
                             text=encode(args) if raw is None else "")
        try:
            reply = decode(out)
            if code != 0:
                raise Refusal(reply["data"]["word"])
            if reply["answer"] == "held":
                raise Stop("held", "waiting")
            receipt = reply["receipt"]
            actor = receipt["actor"]
            told = (reply["answer"] == "done" and receipt["verb"] == verb and receipt["place"] == place
                    and actor["kind"] == "Person" and receipt["for_whom"] == actor)
        except (ValueError, KeyError, TypeError) as error:
            raise Stop("door_silent", "unknown") from error
        self.actor = self.actor or actor["id"]
        if not told or actor["id"] != self.actor:
            raise Stop("door_silent", "unknown")
        return reply

    def setting(self, place, key):
        seen = self.call(place, "setting.read", key)["output"]
        require(seen["key"] == key and seen["standing"] in ("Settled", "Empty")
                and seen["source"] in ("Default", {"Row": "Vault"}), "settings")
        return seen["value"]["Map"]


def marked(note, start):
    """What a Note's tag of this start says after it, or None."""
    return next((tag[len(start):] for tag in note["tags"] if tag.startswith(start)), None)


class Order:
    """One request and the slots it was given, the oldest first, each with what became of it."""

    def __init__(self, lane, note, tries):
        self.lane = lane
        self.note = note
        self.id = marked(note, "orders-id-")
        self.helper = marked(note, "orders-helper-")
        self.tries = tries
        # Only an edit stamps a Note again, and a filed request is never edited.
        self.amended = note["edited"] != note["written"]

    @property
    def body(self):
        return self.lane.text(self.note)

    @property
    def release(self):
        """The slot it holds now, or None."""
        return self.tries[-1][0] if self.tries and self.tries[-1][1] is None else None

    @property
    def end(self):
        """How it ended for good, or None. A slot that came back is no end."""
        outcome = self.tries[-1][1] if self.tries else None
        end = outcome and marked(outcome, "orders-end-")
        return None if end == "returned" else end

    def rank(self):
        """Its turn in the lane: a review by its pack's age and name, the rest by the list and then by age."""
        if self.helper == "fable":
            return self.body["pack"]["changed"], self.body["pack"]["name"]
        listed = self.lane.listed()
        return (0, listed.index(self.id)) if self.id in listed else (1, self.note["written"])


class Lane:
    """One lane as the vault has it now: its switch, the house's values and the Notes of its orders."""

    def __init__(self, vault, profile, slug):
        self.vault = vault
        self.profile = profile
        self.slug = slug
        self.config = profile["lanes"][slug]
        self.place = self.config["place"]
        self.lead = self.config["lead"]
        self.issuer = profile["issuer"]
        self.look()

    def look(self):
        """Read it all again: nothing here is older than the call that led to it."""
        self.shown = {}
        self.said = None
        entry = self.vault.setting(self.place, "talk.lead.places").get(self.place["world"], {})
        entry = entry.get("Map", {})
        self.enrolled = (entry.get("room") == {"Text": self.config["room"]}
                         and entry.get("lead") == {"Text": self.lead})
        self.on = self.enrolled and entry.get("orders") == {"Bool": True}
        house = self.vault.setting(self.place, "talk.lead.defaults").get("helpers", {"Map": {}})["Map"]
        local = entry.get("helpers", {}).get("Map", {}) if self.enrolled else {}
        self.house, self.values = ({key: field["Int"] for key, field in fields.items()}
                                   for fields in (house, {**house, **local}))
        # The pool is one for all lanes: no place may set its size for itself.
        require("pool_slots" not in local and set(local) <= SETTINGS | set(house)
                and all(is_count(value) for value in self.values.values()), "settings")
        self.notes = {}
        for note in self.call("notes.list", {"kind": "observation", "tag": f"orders-lane-{self.slug}",
                                             "about": None, "count": None}):
            form = marked(note, "orders-form-")
            writer = self.issuer if form in ("release", "standing") else self.lead
            # A tag proves nothing. A Note counts only as the words of the one seat that may write it.
            if note["writer"] == writer == note["editor"] and note["status"] == "Active":
                self.notes.setdefault(form, []).append(note)
        self.ends = {tuple(note["about"]): note for note in self.of("outcome")
                     if marked(note, "orders-end-") in ENDS}
        self.orders = {}
        for note in self.of("request"):
            slots = [slot for slot in self.of("release") if slot["about"] == [note["note"]]]
            order = Order(self, note, [(slot, self.became(slot)) for slot in slots])
            if order.id and order.helper in HELPERS:
                self.orders.setdefault(order.id, order)

    def of(self, form):
        """Its Notes of one form, the oldest first."""
        return sorted(self.notes.get(form, ()), key=lambda note: (note["written"], note["note"]))

    def became(self, slot):
        """The outcome of a slot, or None while it is held."""
        return self.ends.get((*slot["about"], slot["note"]))

    def call(self, verb, args=None, name=None):
        return self.vault.call(self.place, verb, args, name)["output"]

    def act(self, verb, args, *source):
        """A call that writes. It is one act by its name, so asking again while the vault holds it for an answer
        opens no second question, and asking after a lost answer writes nothing twice."""
        return self.call(verb, args, f"orders/{verb}/{key_of(*source, args)}")

    def words(self, note):
        """A Note's words at the pin it was listed with. One that cannot be read there has none."""
        key = note["note"], note["pin"]
        if key not in self.vault.read:
            try:
                seen = self.call("notes.brief.view", {"note": note["note"]})
            except Refusal:
                return ""
            if any(seen["note"][field] != note[field] for field in ("note", "pin", "writer", "editor")):
                return ""
            self.vault.read[key] = seen["text"]
        return self.vault.read[key]

    def text(self, note):
        """The fields a Note's words give. Words that are no such object give none."""
        try:
            fields = decode(self.words(note))
        except ValueError:
            return {}
        return fields if isinstance(fields, dict) else {}

    def write(self, form, key, title, text, about=(), marks=()):
        """One Note at one origin. Whoever asks again is told the Note that stands, and nothing is written."""
        text = text if isinstance(text, str) else encode(text)
        args = {
            "kind": "observation", "title": title, "text": text, "about": list(about),
            "tags": [f"orders-lane-{self.slug}", f"orders-form-{form}", *marks],
            "overrides": {"extraction": "disabled", "level": None, "retention": "durable",
                          "archive_after_days": None},
            "source": "Generated", "written_from": [], "origin": list(f"orders/{form}/{key}".encode()),
        }
        try:
            return self.act("notes.create", args, key)["note"]
        except Refusal as word:
            require(str(word) != HOLDS_A_SECRET, "secret_shaped")
            raise

    def effect(self, operation, actor, source, revision, destination):
        """The key of one effect: where, what, by whom, from which words and to whom."""
        return key_of(self.vault.name, self.place, operation, actor, source, revision, destination)

    def allowed(self, raw):
        """An ORDER with all its fields, where the house allows each of them now. It is asked at the filing,
        before the slot and before the ticket, so what was taken back in between counts."""
        require(isinstance(raw, dict), "order")
        given = {field: value for field, value in raw.items() if value is not None}
        require(NEEDED <= set(given) and set(raw) <= NEEDED | set(OPTIONAL), "order")
        order = {**OPTIONAL, **given, "lane": self.slug}
        require(all(is_text(order[field]) for field in ("helper", "need", "type", "difficulty", "brief"))
                and order["helper"] in HELPERS and order["type"] in PRODUCTS
                and order["difficulty"] in DIFFICULTIES and order["need"].strip() != order["brief"].strip()
                and (order["deadline"] is None or is_count(order["deadline"], 1) and order["deadline"] <= WEEK),
                "order")
        longest = self.values.get("request_id_chars")
        require(isinstance(order["id"], str) and NAME.fullmatch(order["id"])
                and (longest is None or len(order["id"]) <= longest), "id")
        worker = self.profile["workers"][order["helper"]]
        require(self.config.get(order["helper"]), "lane_not_approved")
        require(is_id(order["row"]), "row")
        require(order["effort"] in EFFORTS, "effort")
        require(order["role"] in (None, *worker["roles"]), "role")
        names = order["inputs"]
        require(isinstance(names, list) and names and all(is_plain(name) for name in names)
                and len({*names, worker["entry"]}) == len(names) + 1, "inputs")
        require(isinstance(order["roots"], list) and all(
            is_plain(root) and any(f"{root}/".startswith(f"{approved}/") for approved in self.config["roots"])
            for root in order["roots"]), "roots")
        if order["helper"] == "fable":
            require(order["type"] == "review" and len(names) == 1 and not order["roots"], "pack")
            require(order["route"] in (None, *(credit["offer"] for credit in self.profile["credits"])), "route")
        require(order["route"] is None or is_text(order["route"]), "route")
        return order

    def stands(self, order):
        """Stop unless a filed request is still what its lead filed and what the house allows."""
        require(not order.amended, "amended")
        body = order.body
        try:
            asked = body["order"]
            require(self.allowed(asked) == asked and (asked["id"], asked["helper"]) == (order.id, order.helper)
                    and is_count(body["minutes"], 1), "order")
            require(body["role"] in self.profile["workers"][order.helper]["roles"], "role")
            if order.helper == "fable":
                pack = body["pack"]
                require(is_count(pack["changed"]) and [pack["name"]] == asked["inputs"], "order")
                note = next(note for note in self.of("pack") if note["note"] == pack["note"])
                # The words the vault's scan let through must be the very ones the order pins.
                require([[pack["name"], blake3(self.words(note).encode())]] == body["inputs"], "order")
        except (KeyError, TypeError, StopIteration) as error:
            raise Stop("order") from error

    def listed(self):
        """The ids the newest list asks for, in the order of its file."""
        lists = self.of("list")
        ids = self.text(lists[-1]).get("ids") if lists else None
        return ids if isinstance(ids, list) else []

    def dropped(self, order):
        return order.body.get("door") == "after" and order.id not in self.listed()

    def offers(self, body):
        """What the plan pays for, for this role and difficulty: {offer: model}, in the house's order."""
        role = f"{body['role']}.{body['order']['difficulty']}"
        if role not in self.shown:
            try:
                able = self.call("model.offers", {"bind": {"Role": role}, "kind": "Generate"})["able"]
            except Refusal as word:
                if str(word) != NO_OFFER:
                    raise
                able = []
            self.shown[role] = {offer["offer"]: offer["model"] for offer in able if offer["paid"] == "Plan"}
        return self.shown[role]

    def offer(self, body, now):
        """The offer a start would use now, or None. It is never one that costs cash."""
        able = self.offers(body)
        route = body["order"]["route"]
        if body["order"]["helper"] == "fable":
            credits = sorted(self.profile["credits"], key=lambda credit: credit["until"])
            names = [credit["offer"] for credit in credits if credit["until"] > now]
        else:
            names = able
        return next((name for name in names if name in able and route in (None, name)), None)

    def short(self, order, now):
        """Why nothing can pay for this order now, or None."""
        if self.offer(order.body, now):
            return None
        return "no_credit" if order.helper == "fable" else "no_offer"

    def given(self, task):
        """The task as this lead has it given out now."""
        try:
            reply = self.vault.call(self.place, "tasks.get", raw=number(33).hex() + task + "01")
        except Refusal:
            raise Stop("row") from None
        seen = given_out(bytes.fromhex(reply["output_raw"]))
        require(seen and seen["by"] == self.lead and seen["task"] == task, "row")
        return seen

    def file(self, name, most=None):
        """An input's bytes and the moment (ms) they last changed. No link is followed on the way to it."""
        folder = os.open(self.config["inputs"], os.O_RDONLY | os.O_DIRECTORY | os.O_CLOEXEC)
        try:
            *folders, last = name.split("/")
            for part in folders:
                inner = os.open(part, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW | os.O_CLOEXEC,
                                dir_fd=folder)
                os.close(folder)
                folder = inner
            handle = os.open(last, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK | os.O_CLOEXEC, dir_fd=folder)
            with open(handle, "rb") as opened:
                before = os.fstat(handle)
                require(stat.S_ISREG(before.st_mode), "inputs")
                require(most is None or before.st_size <= most, "pack_too_big")
                data = opened.read()
                after = os.fstat(handle)
        except OSError as error:
            raise Stop("inputs") from error
        finally:
            os.close(folder)
        moved = before.st_mtime_ns != after.st_mtime_ns or before.st_size != after.st_size
        if moved or len(data) != after.st_size:
            raise Stop("inputs_settling", "waiting")
        return data, after.st_mtime_ns // 1_000_000

    def counts(self, helper, now):
        """The slots this lane holds, its starts of the last day, and the reviews that count against its day. A
        slot is held until its outcome stands, whatever became of the request it was given to."""
        held = starts = done = 0
        for slot in self.of("release"):
            if marked(slot, "orders-helper-") == helper:
                outcome = self.became(slot)
                end = outcome and marked(outcome, "orders-end-")
                held += outcome is None
                if slot["written"] > now - DAY_MS:
                    starts += end != "returned"
                    done += end == "finished" and self.matches(slot, outcome)
        return held, starts, held + done

    def matches(self, slot, outcome):
        """Whether a finished review answers the very words its slot was given to."""
        told = self.text(outcome)
        return (told.get("pin") == self.text(slot).get("pin") and is_id(told.get("order"))
                and is_id(told.get("result")))

    def waits(self, order, now):
        """Why this order can take no slot now, or None."""
        if self.dropped(order):
            return "withdrawn"
        if not self.on:
            return "switched_off"
        try:
            self.stands(order)
        except Stop as stop:
            return stop.reason
        outcome = order.tries[-1][1] if order.tries else None
        if outcome and now - outcome["written"] < self.values.get("intake_min", 0) * MINUTE_MS:
            return self.why(outcome)
        return self.short(order, now)

    def why(self, outcome):
        """The safe code an outcome gives."""
        reason = self.text(outcome).get("reason")
        return reason if isinstance(reason, str) and reason in WHY else "queued"

    def give_slot(self, order, borrowed, share, slots, now):
        """The issuer's release: kept before the lead's kit may act on it, so it counts from here on."""
        body = {"id": order.id, "helper": order.helper, "pin": order.note["pin"], "borrowed": borrowed,
                "waited_s": (now - order.note["written"]) // 1000, "lane": share, "slots": slots}
        key = self.effect("release", self.issuer, order.note["note"], [order.note["pin"], len(order.tries)],
                          self.lead)
        self.write("release", key, f"Helper slot for {self.slug}/{order.id}", body, [order.note["note"]],
                   [f"orders-helper-{order.helper}"])
        return body

    def reasons(self):
        """Why each order waits, as the issuer last said it: the newest words of the one Note it edits."""
        if self.said is None:
            self.said = {}
            for note in self.of("standing")[-1:]:
                seen = self.call("notes.brief.view", {"note": note["note"]})
                if seen["note"]["editor"] == self.issuer:
                    self.said = decode(seen["text"])["waits"]
        return self.said

    def stand(self, reasons):
        """Say why each order waits, in the issuer's one Note of the lane, written only when that changes."""
        text = encode({"lane": self.slug, "says": "why each order of this lane waits", "waits": reasons})
        notes = self.of("standing")
        if notes and self.words(notes[-1]) != text:
            self.act("notes.edit", {"note": notes[-1]["note"], "text": text}, notes[-1]["pin"])
        elif reasons and not notes:
            key = self.effect("standing", self.issuer, self.slug, "", self.lead)
            self.write("standing", key, f"Helper orders of {self.slug} that wait", text)

    # From here on the lead's own steps, with the lead's key.

    def ticket(self, order):
        """The ticket of the slot it holds: the same one however often it is worked out."""
        slot = order.release
        return "01" + self.effect("job-authorize", self.lead, slot["note"], slot["pin"], self.config["carrier"])

    def told(self, ticket):
        """What the vault holds under a ticket: {authorised_at, order}, or None when it holds none."""
        try:
            return self.call("gpu.order.for_ticket", ticket)
        except Refusal as word:
            if str(word) != NO_TICKET:
                raise
            return None

    def keep(self, form, order, title, text, receiver, marks=()):
        """The lead's one Note of this form about the slot an order holds."""
        slot = order.release
        key = self.effect(form, self.lead, slot["note"], slot["pin"], receiver)
        return self.write(form, key, title, text, [order.note["note"], slot["note"]], marks)

    def stood(self, note):
        """What a Note of the lead says: its end, if it is an outcome, and its fields. Another run of this step
        may have kept its own words at the same origin first, and then those are the ones that count."""
        seen = self.call("notes.brief.view", {"note": note})
        return marked(seen["note"], "orders-end-"), decode(seen["text"])

    def job(self, order):
        """Where its slot stands, as the job's own rows tell it: (status, reason, refs)."""
        ticket = self.ticket(order)
        seen = self.told(ticket)
        if seen is None:
            return "accepted", "accepted", {}
        refs = {"ticket": ticket}
        if seen["order"] is None:
            return "authorised", "authorised", refs
        refs["order"] = seen["order"]
        got = self.call("gpu.result.read", {"order": seen["order"]})
        if got["result"]:
            refs |= {"result": got["result"]["handle"], "verdict": got["result"]["verdict"]}
        state = got["order"]["state"]["state"]
        state = state if isinstance(state, str) else next(iter(state))
        ran = not all(attempt["phase"] == "Ended" and attempt["end"]["cause"] in NEVER_RAN
                      and attempt["end"]["exit"] is None and attempt["end"]["occupied_ms"] == 0
                      for _, attempt in got["order"]["attempts"])
        if state == "Done" and got["result"]:
            return "finished", "finished", refs
        if state == "Cancelled":
            return "cancelled", "cancelled", refs
        if state == "GivenUp":
            return ("failed", "failed", refs) if ran else ("returned", "not_started", refs)
        return "running", "running", refs

    def advance(self, order, now):
        """The lead's step for an order that holds a slot. Each part of it may be taken again after a crash:
        its Notes stand at one origin, its ticket has one id, and what stands is asked for first."""
        status, reason, refs = self.job(order)
        about = [order.note["note"], order.release["note"]]
        plan = next((note for note in self.of("plan") if note["about"] == about), None)
        if status in ("accepted", "authorised"):
            # The house clock has not placed it, so it can still be called back. The clock tries a handle once:
            # one it met before the ticket stood, or could not place then, runs out here and is asked for anew.
            if plan and now >= self.text(plan)["until"]:
                status, reason = "returned", "not_placed"
            elif not self.on:
                status, reason = "returned", "switched_off"
            elif self.dropped(order):
                status, reason = "returned", "withdrawn"
        if status == "accepted":
            status, reason = self.checked(order, now)
        if status == "accepted":
            plan = self.text(plan) if plan else self.plan(order, now)
            status, reason, refs = self.authorise(order, plan, self.handle(order))
        if status in ("accepted", "authorised", "running", "unknown"):
            return status, reason, refs
        if reason == "not_started":
            reason = self.short(order, now) or reason
        if status in ("returned", "refused") and "order" not in refs:
            # The vault takes no ticket, and places none, whose handle is archived. So this try starts nothing
            # from here on, whatever answer was lost, and no other run of this step can still get its ticket:
            # the handle has one origin, and it is used up. A job placed before this goes on as it was.
            self.act("notes.archive", {"note": self.handle(order)})
            if (self.told(self.ticket(order)) or {}).get("order"):
                return self.job(order)
        body = {"reason": reason, "pin": self.text(order.release)["pin"],
                **{field: refs.get(field) for field in REFS}}
        note = self.keep("outcome", order, f"Helper order {self.slug}/{order.id}: {status}", body,
                         self.issuer, [f"orders-end-{status}"])
        status, told = self.stood(note)
        return status, told["reason"], {field: told[field] for field in REFS}

    def checked(self, order, now):
        """All that must still hold right before a ticket is asked for, read again."""
        body = order.body
        try:
            self.stands(order)
            if any(blake3(self.file(name)[0]) != pin for name, pin in body["inputs"]):
                return "refused", "inputs_changed"
            seen = self.given(body["order"]["row"])
        except Stop as stop:
            if stop.state != "refused":
                raise
            reason = {"inputs": "inputs_changed", "row": "row_changed"}.get(stop.reason, stop.reason)
            return "refused" if reason in FOR_GOOD else "returned", reason
        if any(seen[field] != body["row"][field] for field in body["row"]):
            return "refused", "row_changed"
        short = self.short(order, now)
        return ("returned", short) if short else ("accepted", "accepted")

    def plan(self, order, now):
        """The words of `job authorize`, frozen before the first call: a later call says the very same."""
        body = order.body
        asked = body["order"]
        worker = self.profile["workers"][order.helper]
        inputs = [(name, bytes.fromhex(pin)) for name, pin in body["inputs"]]
        spec = (counted(worker["entry"].encode()) + counted(bytes.fromhex(worker["pin"])) + number(len(inputs))
                + b"".join(counted(name.encode()) + counted(pin) for name, pin in inputs)
                + number(worker["tasks"]) + number(worker["grace_ms"]))
        workload = self.act("gpu.workload.pin", {
            "spec": list(spec), "scope_form": "linux-scope.form.unit", "network": "none", "require": [],
            "args": [worker["entry"], *(part for pair in body["inputs"] for part in pair)],
            "request": {"threads": worker["threads"], "memory_mib": worker["memory_mib"],
                        "disk_mib": worker["disk_mib"], "devices": [], "tools": [], "whole_machine": False},
            "outputs": [asked["type"].upper(), "VERDICT", "COMPLETE"], "retry_safe": False,
            "resumable": False}, order.release["note"])["workload"]
        runs = body["minutes"] * MINUTE_MS
        until = now + max(1, self.values.get("ageing_min", 0)) * MINUTE_MS
        seen = self.given(asked["row"])
        prompt = asked["brief"]
        if asked["roots"]:
            prompt += "\n\nThe result may be written only under: " + ", ".join(asked["roots"])
        plan = {"until": until, "dispatch": {
            "ticket": self.ticket(order),
            "target": {"place": self.place, "lead": self.lead, "carrier": self.config["carrier"],
                       "room": self.config["room"], "task": seen["task"], "dispatch": seen["given"],
                       "attempt": seen["attempt"], "grant": self.config["grant"]},
            "assignment": seen, "role": body["role"], "need": asked["need"], "prompt": prompt,
            "difficulty": asked["difficulty"].capitalize(), "effort": asked["effort"],
            # A review names its credit, so nothing else can be picked for it. A worker's is the house's pick.
            "offer": self.offer(body, now) if order.helper == "fable" else asked["route"],
            "product": PRODUCTS[asked["type"]], "entry": worker["entry"],
            "inputs": [[name, list(pin)] for name, pin in inputs],
            "order": {"workload": workload, "request": None, "cutoff_ms": runs,
                      "limits": {"machines": [self.config["machine"]], "devices": [], "caps": []},
                      "wishes": {"machine": None, "warm": [], "role": ""}, "class": "Normal",
                      "wait": {"Until": until}, "retry_on": [], "rent_from": None, "after": None},
            "deadline": until + runs, "unit": "second"}}
        note = self.keep("plan", order, f"Helper ticket for {self.slug}/{order.id}", plan,
                         self.config["carrier"])
        return self.stood(note)[1]

    def handle(self, order):
        """The `request job` Note the ticket is bound to, in the one form the vault takes."""
        ticket = f"ticket:{self.ticket(order)}"
        return self.keep("job", order, f"request job: {ticket}", ticket, self.config["carrier"],
                         ["request", "request-job"])

    def authorise(self, order, plan, handle):
        """`job authorize`, by the lead alone. A lost answer is looked up, and no other words are ever sent."""
        words = plan["dispatch"]
        ticket = words["ticket"]
        words = {**words, "target": {**words["target"], "request": handle},
                 "order": {**words["order"], "output_to": handle}}
        try:
            code, out = self.vault.run("--as", self.vault.folder, "job", "authorize", "--place",
                                       encode(self.place), "--args-stdin", text=encode(words))
            said = decode(out) if code in (0, 1) else None
        except (Stop, ValueError):
            code, said = None, None
        if code == 0 and said["ticket"] == ticket and said["target"]["request"] == handle:
            return "authorised", "authorised", {"ticket": ticket}
        if code == 1 and said == "Ineligible":
            return "returned", "no_credit" if order.helper == "fable" else "no_offer", {}
        if code == 1 and said in ("Invalid", "Denied"):
            return "refused", "denied", {}
        if self.told(ticket):
            return "authorised", "authorised", {"ticket": ticket}
        return "unknown", "unanswered", {}


class Desk:
    """One run: the frame, the profile, this seat's way into the vault and the lanes it has read."""

    def __init__(self, op, env, data):
        launch = [env.get(name, "") for name in LAUNCH]
        require(all(os.path.isabs(path) for path in launch), "launch")
        try:
            self.frame = decode(data)
            # Words that cannot be written back whole, such as half a character, are no words to file.
            encode(self.frame).encode()
            require(set(self.frame) == FRAME and self.frame["phase"] == op, "frame")
            require(all(is_text(self.frame[field]) for field in ("vault", "room", "lead", "source", "revision"))
                    and isinstance(self.frame["settings"], dict) and isinstance(self.frame["input"], dict),
                    "frame")
        except (ValueError, TypeError, RecursionError) as error:
            raise Stop("frame") from error
        try:
            self.profile = decode(Path(launch[3]).read_bytes())
            lanes = self.profile["lanes"]
            self.names = {slug: slug for slug in lanes}
            for slug, lane in lanes.items():
                require(NAME.fullmatch(slug) and lane["lead"] != self.profile["issuer"], "profile")
                for alias in lane["aliases"]:
                    require(self.names.setdefault(alias, slug) == slug, "profile")
            require(set(self.profile["workers"]) == set(HELPERS) and os.path.isabs(self.profile["state"])
                    and all(is_text(credit["offer"]) and is_count(credit["until"])
                            for credit in self.profile["credits"]), "profile")
            here = "place", "room", "lead"
            self.own = [slug for slug, lane in lanes.items()
                        if all(lane[field] == self.frame[field] for field in here)]
        except (OSError, ValueError, KeyError, TypeError, AttributeError) as error:
            raise Stop("profile") from error
        require(self.own, "not_the_lead")
        self.vault = Vault(*launch[:3], self.frame["vault"])
        self.now = time.time_ns() // 1_000_000
        self.lanes = {}
        first = self.lane(self.own[0])
        require(first.enrolled, "not_the_lead")
        # The host step read these values before it called. If the house changed them since, it calls again.
        if self.frame["settings"].get("helpers") != first.values:
            raise Stop("policy_changed", "waiting")

    def lane(self, slug):
        if slug not in self.lanes:
            self.lanes[slug] = Lane(self.vault, self.profile, slug)
        return self.lanes[slug]

    def named(self, name):
        """The lane of this lead that goes by this name or alias."""
        slug = self.names.get(name) if isinstance(name, str) else None
        require(slug in self.own, "lane_unknown")
        return self.lane(slug)

    def lead_only(self):
        require(self.vault.actor == self.frame["lead"], "not_the_lead")


def role_of(desk, order):
    return order["role"] or desk.profile["workers"][order["helper"]]["roles"][0]


def filed(desk, lane, order, door):
    """The order's one request: the one that stands, or a new one with all it rests on pinned."""
    if order["id"] not in lane.orders:
        body = {"door": door, "source": desk.frame["source"], "revision": desk.frame["revision"],
                "order": order, "role": role_of(desk, order), "pack": None,
                "minutes": order["deadline"] or lane.values.get("default_min", 0)}
        require(body["minutes"] > 0, "settings")
        row = lane.given(order["row"])
        body["row"] = {field: row[field] for field in ("given", "revision", "digest")}
        kib = lane.values.get("fable_kib") if order["helper"] == "fable" else None
        most = None if kib is None else kib * 1024
        files = [(name, *lane.file(name, most)) for name in order["inputs"]]
        body["inputs"] = [[name, blake3(data)] for name, data, _ in files]
        title = f"Helper order {lane.slug}/{order['id']}"
        if order["helper"] == "fable":
            body["pack"] = scan(desk, lane, order, *files[0], title)
        key = lane.effect("request", lane.lead, [lane.slug, order["id"]], "", lane.config["room"])
        lane.write("request", key, title, body,
                   marks=[f"orders-id-{order['id']}", f"orders-helper-{order['helper']}"])
        lane.look()
        require(order["id"] in lane.orders, "amended")
    standing = lane.orders[order["id"]]
    require(not standing.amended, "amended")
    require(standing.body.get("order") == order, "changed")


def scan(desk, lane, order, name, data, changed, title):
    """A review's one file: at rest, within the house's size, and past the vault's own secret scan. The scan
    judges the very bytes the order pins, at their write as a Note, and what it refuses is kept nowhere."""
    if desk.now - changed < lane.values.get("fable_settle_min", 0) * MINUTE_MS:
        raise Stop("pack_settling", "waiting")
    try:
        text = data.decode()
    except UnicodeDecodeError:
        raise Stop("pack") from None
    require(is_text(text), "pack")
    key = lane.effect("pack", lane.lead, [lane.slug, order["id"], name], changed, lane.config["room"])
    return {"name": name, "changed": changed, "note": lane.write("pack", key, f"{title}: its pack", text)}


def basis(desk, orders):
    """What these orders come to: how many, on which model and who pays for it."""
    counts = {}
    for lane, order in orders:
        body = {"order": order, "role": role_of(desk, order)}
        offer = lane.offer(body, desk.now)
        paid = None if offer is None else "credit" if order["helper"] == "fable" else "plan"
        line = order["helper"], offer and lane.offers(body)[offer], paid
        counts[line] = counts.get(line, 0) + 1
    return {"basis": [{"count": count, "helper": helper, "model": model, "cost": cost}
                      for (helper, model, cost), count in counts.items()]}


def ref(lane, name, status, reason, request=None, **refs):
    return {"lane": lane, "id": name, "status": status, "reason": reason, "why": WHY[reason],
            "request": request, "ticket": None, "order": None, "result": None, **refs}


def order_ref(order, status, reason, refs=None):
    return ref(order.lane.slug, order.id, status, reason, order.note["note"], **(refs or {}))


def idle(order, reason):
    """The line of an order that holds no slot and has not ended."""
    status = "withdrawn" if reason == "withdrawn" else "refused" if reason in FOR_GOOD else "waiting"
    return order_ref(order, status, reason)


def state_of(line):
    return STATES.get(line["status"], "refused")


def became(order, now):
    """What became of an order, by the vault's own rows and by the Notes of its two seats."""
    lane = order.lane
    outcome = order.tries[-1][1] if order.tries else None
    if order.end:
        told = lane.text(outcome)
        refs = {field: told.get(field) for field in REFS}
        return order_ref(order, order.end, lane.why(outcome), refs)
    if order.release:
        status, reason, refs = lane.job(order)
        if status == "returned":
            return order_ref(order, "waiting", reason, refs)
        slot = lane.text(order.release)
        return order_ref(order, status, reason,
                         {**refs, "waited_s": slot["waited_s"], "borrowed": slot["borrowed"]})
    if order.amended or lane.dropped(order):
        return idle(order, "amended" if order.amended else "withdrawn")
    if not lane.on:
        return idle(order, "switched_off")
    return idle(order, lane.reasons().get(order.id) or (lane.why(outcome) if outcome else "queued"))


def ask(desk, door, raws):
    """Both doors: every order read and what they come to, then each one filed or found again. It gives the
    basis and, in the order of the list, each order with None or with the line that says why it is not filed."""
    desk.lead_only()
    asked, given = {}, {}
    for turn, raw in enumerate(raws):
        try:
            require(isinstance(raw, dict), "order")
            lane = desk.named(raw.get("lane"))
            order = lane.allowed(raw)
            asked[lane, order["id"]] = None
            given.setdefault((lane, order["id"]), []).append(order)
        except Stop as stop:
            name = raw.get("id") if isinstance(raw, dict) else None
            asked[turn, None] = ref(None, name if isinstance(name, str) else None, "refused", stop.reason)
    shown = basis(desk, [(lane, orders[0]) for (lane, name), orders in given.items()
                         if name not in lane.orders or not lane.orders[name].end])
    for (lane, name), orders in given.items():
        try:
            require(all(order == orders[0] for order in orders), "twice_in_list")
            filed(desk, lane, orders[0], door)
        except (Stop, Refusal) as stop:
            asked[lane, name] = ref(lane.slug, name, stop.state, stop.reason)
    return shown, asked


def lines_of(desk, asked):
    return [line or became(lane.orders[name], desk.now) for (lane, name), line in asked.items()]


def request(desk):
    require(set(desk.frame["input"]) == {"order"}, "frame")
    shown, asked = ask(desk, "request", [desk.frame["input"]["order"]])
    line, = lines_of(desk, asked)
    return state_of(line), [shown, line], line["reason"]


def after(desk):
    raws = desk.frame["input"].get("orders")
    require(set(desk.frame["input"]) == {"orders"} and isinstance(raws, list), "frame")
    shown, asked = ask(desk, "after", raws)
    for slug in desk.own:
        lane = desk.lane(slug)
        ids = [name for (at, name), line in asked.items() if at is lane and line is None]
        if ids != lane.listed():
            before = [note["note"] for note in lane.of("list")][-1:]
            key = lane.effect("list", lane.lead, before, ids, lane.issuer)
            lane.write("list", key, f"Helper orders of {slug}, in order", {"ids": ids, "after": before})
            lane.look()
    lines = lines_of(desk, asked)
    # An order that ended stays in the file until the lead takes it out, and is no fault of this list.
    states = ["done" if line["status"] in ENDS and line["request"] else state_of(line) for line in lines]
    state = next((state for state in ("refused", "unknown", "waiting") if state in states), "done")
    reason = next((line["reason"] for line, each in zip(lines, states) if each == state != "done"), "listed")
    return state, [shown, *lines], reason


def read(desk):
    desk.lead_only()
    asked = desk.frame["input"]
    if asked:
        require(set(asked) == {"lane", "id"}, "frame")
        lane = desk.named(asked["lane"])
        require(isinstance(asked["id"], str) and asked["id"] in lane.orders, "no_order")
        chosen = [lane.orders[asked["id"]]]
    else:
        # Every order that is not over, and those that ended within the day.
        chosen = [order for slug in desk.own for order in desk.lane(slug).orders.values()
                  if not order.end or order.tries[-1][1]["written"] > desk.now - DAY_MS]
    lines = [became(order, desk.now) for order in chosen]
    shown = basis(desk, [(order.lane, order.body["order"]) for order, line in zip(chosen, lines)
                         if not order.end and state_of(line) != "refused"])
    if asked:
        return state_of(lines[0]), [shown, *lines], lines[0]["reason"]
    return "done", [shown, *lines], "told"


def tick(desk):
    if desk.vault.actor == desk.profile["issuer"]:
        return serve(desk)
    desk.lead_only()
    lines = []
    for slug in desk.own:
        for order in list(desk.lane(slug).orders.values()):
            if order.release:
                try:
                    status, reason, refs = order.lane.advance(order, desk.now)
                except (Stop, Refusal) as stop:
                    # Its slot stays held, and the next step asks the vault how far this one came.
                    status, reason, refs = "unknown", stop.reason, {}
                lines.append(order_ref(order, "waiting" if status == "returned" else status, reason, refs))
    unknown = [line["reason"] for line in lines if line["status"] == "unknown"]
    return ("unknown", lines, unknown[0]) if unknown else ("done", lines, "told")


@contextlib.contextmanager
def alone(folder):
    """One pass of the pool at a time: a slot is given on a count that no other pass can change."""
    try:
        lock = os.open(os.path.join(folder, "issuer.lock"),
                       os.O_RDWR | os.O_CREAT | os.O_NOFOLLOW | os.O_CLOEXEC, 0o600)
    except OSError as error:
        raise Stop("profile") from error
    try:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        yield
    except BlockingIOError:
        raise Stop("pass_running", "waiting") from None
    finally:
        os.close(lock)


def pool_of(desk, helper):
    """The ranker's view of every lane this helper is approved for, and the order each would start next. A
    lane that is switched off starts nothing, and its slots and its starts still count."""
    heads, view = {}, {}
    for slug, lane in desk.lanes.items():
        share = lane.config.get(helper)
        if not share:
            continue
        ready = [order for order in lane.orders.values() if order.helper == helper
                 and not order.end and not order.release and lane.waits(order, desk.now) is None]
        head = heads[slug] = min(ready, key=Order.rank, default=None)
        since = None
        if head:
            since = (head.body["pack"]["changed"] if helper == "fable" else head.note["written"]) // 1000
        held, starts, used = lane.counts(helper, desk.now)
        view[slug] = {"ready": head is not None, "since": since, "running": held, "starts": starts,
                      "used": used, "parallel": share.get("parallel"), "day": share["day"]}
    return heads, view


def ranked(helper, view, house):
    """The word of the shipped ranker, run as its own program: {lane, borrowed}, or None."""
    snapshot = {"kind": helper, "lanes": view, "slots": house.get("pool_slots"),
                "aging_s": house.get("ageing_min", 0) * 60}
    try:
        done = subprocess.run([sys.executable, "-I", str(POOL)], input=encode(snapshot).encode(), check=True,
                              stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, env={}, timeout=CALL_SECONDS)
        pick = decode(done.stdout)
        if pick is not None and not (view[pick["lane"]]["ready"] and type(pick["borrowed"]) is bool):
            raise ValueError
    except (OSError, subprocess.SubprocessError, ValueError, KeyError, TypeError) as error:
        raise Stop("pool", "waiting") from error
    return pick


def serve(desk):
    """The issuer's pass: slots go out one by one while the ranker names a lane, then each lane is told why the
    rest of its orders wait."""
    lines, left = [], {}
    with alone(desk.profile["state"]):
        # What another pass wrote before this one had the lock counts here.
        desk.lanes.clear()
        for slug in desk.profile["lanes"]:
            desk.lane(slug)
        for helper in HELPERS:
            heads, view = pool_of(desk, helper)
            house = desk.lane(desk.own[0]).house
            while pick := ranked(helper, view, house):
                lane, chosen = desk.lanes[pick["lane"]], heads[pick["lane"]].id
                # The switch, the house's values and the lane's Notes are read again before each slot.
                lane.look()
                heads, view = pool_of(desk, helper)
                head = heads[lane.slug]
                if lane.house == house and head and head.id == chosen:
                    body = lane.give_slot(head, pick["borrowed"], view[lane.slug],
                                          house.get("pool_slots"), desk.now)
                    lines.append(order_ref(head, "accepted", "accepted",
                                           {"waited_s": body["waited_s"], "borrowed": body["borrowed"]}))
                    lane.look()
                    heads, view = pool_of(desk, helper)
                house = lane.house
            slots = house.get("pool_slots")
            full = slots is not None and sum(share["running"] for share in view.values()) >= slots
            left[helper] = "pool_full" if helper == "astra" and full else "day_spent"
        for lane in desk.lanes.values():
            reasons = {order.id: lane.waits(order, desk.now) or left[order.helper]
                       for order in lane.orders.values() if not order.end and not order.release}
            lane.stand(reasons)
            lines += [idle(lane.orders[name], reason) for name, reason in reasons.items()]
    return "done", lines, "told"


def main():
    op = sys.argv[1] if len(sys.argv) == 2 else None
    state, refs, reason = "refused", [], "frame"
    try:
        if op in PHASES:
            desk = Desk(op, os.environ, sys.stdin.buffer.read())
            state, refs, reason = {"before": read, "after": after, "tick": tick, "request": request,
                                   "read": read}[op](desk)
    except (Stop, Refusal) as stop:
        state, reason = stop.state, stop.reason
    except Exception:
        # A step that broke off proves nothing. The next one asks the vault how far this one came.
        state, reason = "unknown", "broke_off"
    print(encode({"state": state, "refs": refs, "reason": reason}))
    if op in ("before", "after", "tick"):
        return 0
    return {"done": 0, "refused": 2}.get(state, 75)


if __name__ == "__main__":
    sys.exit(main())
