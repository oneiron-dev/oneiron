"""Carry a resident's live notes to another place, each by its id and never by its title.

    copy_notes(call, readers, old, new) -> {note at the old place: its copy at the new one}

call(who, verb, place, args, *, once=None) tells one call as the person `who` (id text) at `place` (a Place, or None
for the default one) and returns the decoded output of a done answer. It raises on every other answer, with the door's
own words in the exception's text. `once` is a stable name for --call: a call that was held or cut off is the same
call when it is told again.

readers are the ids of all who take part, the Owner among them: a list read as the Owner alone leaves out what another
writer keeps private. Every note is read and written as its own writer. Nothing at the old place is changed, so its
ids, history and pins still read there. A run that was cut off is finished by running it again.
"""

import hashlib
import json


NOTE_ROWS = ("notes.note", "notes.private_note")
# How a reader is given a note: not at all or without its text, only when its kind or tag is asked for, by default.
NOT, BY_NAME, BY_DEFAULT = range(3)


class NotCarried(Exception):
    """A note would not arrive as it is. Nothing is made up for it; a later run goes on from what stands."""


class Carried(dict):
    """The live notes: {note at the old place: its copy at the new one}.

    `archived` is the same map of the notes that were carried as archived ones, counted apart: they are not live.
    """

    def __init__(self):
        super().__init__()
        self.archived = {}


def copy_notes(call, readers, old, new, *, archived=None):
    """Copy every live note inside `old` that a reader is given to `new`; return each note's id with its copy's.

    `archived` names the archived notes an inventory found, each with its writer: {note: writer}. No list gives them.
    """
    if old == new:
        raise ValueError("the old place and the new one are the same")
    readers = list(dict.fromkeys(readers))
    words = {}  # what each copy is to read, by its note
    while True:
        before, names = _census(call, readers, old, new)
        live = _live(call, before, old)
        _check_hidden(call, before, live, old)
        laid_by = _laid_by(call, readers, live, old, archived or {})
        kinds = _kinds(call, readers, old, new, [*live.values(), *laid_by.values()])
        carried = _copies(call, new, kinds, live, laid_by, words)
        if _census(call, readers, old, new) == (before, names):
            break  # else a note was written at the old place meanwhile: the next pass carries that too
    _verify(call, new, before, names, live, laid_by, carried, words)
    return carried


# --- what stands at the old place -------------------------------------------------------------------------------------

def _census(call, readers, old, new):
    """What each reader is given inside the old place: {reader: {note: (its row in the list, how it is given)}}; and
    what the notes there are asked for by: each a kind, or a kind and a tag."""
    names, rows = set(), {}
    for who in readers:
        names |= {(kind, None) for kind in _listed_kinds(call, who, old)}
        # A retired kind is in no list of kinds, and a note given only by name is in no default list: ask the rows.
        for seen in call(who, "memory.read_by_place", old, {"table": "memory.entity", "limit": 0}):
            row = seen["row"]
            if row["kind"] in NOTE_ROWS and not _inside(row["place"], new):
                rows[_note_of(seen["key"])] = row["stamp"]["who"], row["body"]["fields"]
    names |= {(fields["kind"], None) for _, fields in rows.values()}
    given = {who: _given(call, who, old, names) for who in readers}
    # A list leaves out the notes of some tags until one of those is asked for, and then its writer misses it too.
    left_out = {note: fields for note, (writer, fields) in rows.items() if note not in given.get(writer, ())}
    by_tag = {(fields["kind"], tag) for fields in left_out.values() for tag in fields.get("tags", "").splitlines()}
    if by_tag:
        names |= by_tag
        given = {who: _given(call, who, old, names) for who in readers}
    for note in left_out:
        if not any(note in notes for notes in given.values()):
            raise NotCarried(f"note {note}: no reader is given it. Its writer is {rows[note][0]}")
    if _inside(new, old):  # what stands at the new place already is no note to carry: a copy, or a note of its own
        there = set().union(*(_given(call, who, new, names) for who in readers))
        given = {who: {note: seen for note, seen in notes.items() if note not in there} for who, notes in given.items()}
    return given, names


def _listed_kinds(call, who, place):
    return {row["kind"]: row for row in call(who, "notes.kind.list", place, {})}


def _given(call, who, place, names):
    given = {row["note"]: (row, BY_DEFAULT) for row in call(who, "notes.list", place, {})}
    for kind, tag in names:
        for row in call(who, "notes.list", place, {"kind": kind, "tag": tag}):
            given.setdefault(row["note"], (row, BY_NAME))
    # A list also names a note whose text this reader is not shown (an edit of it came from a hidden row): no version.
    return {note: (row, NOT if row["version"] is None else how) for note, (row, how) in given.items()}


def _how(given, note):
    return given.get(note, (None, NOT))[1]


def _live(call, census, old):
    """Each live note as its own writer reads it, the oldest first, so that the copies keep the lists' order."""
    rows = {note: row for given in census.values() for note, (row, _) in given.items()}
    oldest_first = sorted(rows, key=lambda note: (rows[note]["written"], note))
    return {note: _as_writer(call, census, rows[note]["writer"], "notes.brief.view", old, note)
            for note in oldest_first}


def _laid_by(call, readers, live, old, archived):
    """Each archived note as its own writer reads it, by the one read of an archived note, which is recorded."""
    views = {}
    for note, writer in archived.items():
        if note in live:
            continue  # taken back since the inventory: it is carried as the live note it is
        views[note] = _as_writer(call, readers, writer, "notes.archived.view", old, note)
        if views[note]["carry"]["not_shown"]:
            raise NotCarried(f"archived note {note}: it was written from rows its copy could not name, and they "
                             "decide who reads it")
    return views


def _as_writer(call, readers, writer, verb, place, note):
    if writer not in readers:
        raise NotCarried(f"note {note}: its writer {writer} is not among the readers, and nobody writes in their name")
    view = call(writer, verb, place, {"note": note})
    if not view.get("carry"):
        raise NotCarried(f"note {note}: its writer's own view does not tell its overrides, and none are guessed")
    return view


def _check_hidden(call, census, live, old):
    """Stop, before anything is written, where a reader who is not given a note would be given its copy.

    A private level hides the copy as it hides the note. Else only the rows the note was written from can, for the
    copy names them too: one of them must be a row this reader is not shown.
    """
    def shown(who, key):
        if _note_of(key) in live:
            return _how(census[who], _note_of(key)) != NOT
        return call(who, "memory.read_row", old, key) is not None

    for note, view in live.items():
        if view["carry"]["in_force"]["level"] == "writer_only":
            continue
        for who, given in census.items():
            if _how(given, note) == NOT and all(shown(who, key) for key in view["carry"]["written_from"]):
                raise NotCarried(f"note {note}: {who} is not given it, and nothing would keep its copy from them")


# --- the kinds at the new place ---------------------------------------------------------------------------------------

def _kinds(call, readers, old, new, views):
    """The kinds in force at the new place as each reader is shown them: {reader: {kind: its row}}.

    A kind in use is registered in the new place's own world with what it gives at the old one (its defaults, never a
    note's own override), so that whoever joins there is shown it. Other defaults that stand there already are another
    registration's: the pack refuses to change them, and each copy says its own values instead.
    """
    listed = {}
    for who in readers:
        listed = {**_listed_kinds(call, who, old), **listed}
    in_use = {view["note"]["kind"]: view["carry"]["kind_defaults"] for view in views}
    own = {kind: gives for kind, gives in sorted(in_use.items()) if not listed.get(kind, {}).get("shipped")}
    owner = _owner(call, readers, new) if own else None
    refused = {}
    for kind, gives in own.items():
        args = {"kind": kind, "name": listed.get(kind, {}).get("name", kind), **gives}
        try:
            call(owner, "notes.kind.register", new, args, once=_once("kind", kind, new, owner, args))
        except Exception as why:
            if "notes.refused_by_rule" not in str(why):
                raise
            refused[kind] = why
    shown = {who: _listed_kinds(call, who, new) for who in readers}
    for note in (view["note"] for view in views):
        if note["kind"] not in shown[note["writer"]]:
            raise NotCarried(f"note {note['note']}: its kind {note['kind']} is not in force for its writer at the new "
                             "place") from refused.get(note["kind"])
    return shown


def _owner(call, readers, place):
    for who in readers:
        for grant, standing in call(who, "grant.show", place, None)["grants"]:
            if grant["role"] == "owner" and grant["holder"]["id"] == who and standing == "Standing":
                return who
    raise NotCarried("no reader is the Owner, who registers the kinds of the notes at the new place")


def _overrides(carry, shown):
    """The note's own overrides, and a value of its own wherever its kind would give some reader another one there."""
    own, value = dict(carry["overrides"]), carry["in_force"]
    for fields in (("extraction",), ("level",), ("retention", "archive_after_days")):
        if any(kind is None or any(kind[field] != value[field] for field in fields) for kind in shown):
            own.update((field, value[field]) for field in fields)
    return own


# --- the copies -------------------------------------------------------------------------------------------------------

def _copies(call, new, kinds, live, laid_by, words):
    carried = Carried()

    def copy_of(note):
        # The rows a note was written from decide who reads it, so its copy names them too. One that is carried goes
        # first, and the copy names that one's copy: a note names no note of another place.
        if note not in carried:
            view = live[note]
            sources = [key if _note_of(key) not in live else _row_of(copy_of(_note_of(key)))
                       for key in view["carry"]["written_from"]]
            carried[note], _ = _born(call, new, kinds, view, sources)
            words[note] = _settle(call, new, view, carried[note], words.get(note))
        return carried[note]

    for note in live:
        copy_of(note)
    for note, view in laid_by.items():
        carried.archived[note], pin = _born(call, new, kinds, view, [])
        _lay_by(call, new, view, carried.archived[note], pin)
    return carried


def _born(call, new, kinds, view, sources):
    """The copy, born once by the note's own writer: its id, and its pin where its words are still to be written.

    Its origin is the note's id, so the same note is the same copy however often it is told.
    """
    note = view["note"]
    who, kind = note["writer"], note["kind"]
    args = {
        "kind": kind, "title": note["title"], "text": view["text"], "tags": note["tags"], "about": note["about"],
        "overrides": _overrides(view["carry"], [shown.get(kind) for shown in kinds.values()]),
        "source": "Imported", "written_from": sources, "origin": list(b"rehome/" + bytes.fromhex(note["note"])),
    }
    name = "create", note["note"], new, who, _heads(view), args["overrides"], sources
    try:
        return _made(call, who, new, args, _once(*name))["note"], None
    except Exception as why:
        if "notes.too_short" not in str(why):
            raise
    # An agent's note has a shortest length at its birth and none after it: born longer, then written as it reads.
    floor = call(who, "setting.read", new, "notes.auto.min_chars")["value"]["Int"]
    longer = f"{view['text']}\n(note {note['note']}, being carried here)".ljust(floor, ".")
    made = _made(call, who, new, {**args, "text": longer}, _once(*name, floor))
    return made["note"], made["pin"]


def _made(call, who, new, args, once):
    # The answer kept for a repeat is withheld where the note names a row this place is not shown (a claim or a turn
    # of the old one): done, with no output. The same origin answers the note that stands, and writes nothing.
    return call(who, "notes.create", new, args, once=once) or call(who, "notes.create", new, args)


def _settle(call, new, view, copy, ours):
    """Bring a copy that stands to the note's current words (`ours`: what this run wrote in it last).

    A copy somebody wrote in at the new place after the note last changed has gone on there: it keeps its own words,
    and those are returned.
    """
    note = view["note"]
    held = call(note["writer"], "notes.brief.view", new, {"note": copy})
    there, wanted = held["note"], view["text"]
    if there["edited"] != there["written"] and held["text"] not in (wanted, ours):
        if there["edited"] > note["edited"]:
            wanted = held["text"]
        elif there["editor"] != note["writer"]:
            raise NotCarried(f"note {note['note']}: it changed after {there['editor']} wrote in its copy {copy}")
    if held["text"] != wanted:
        _write(call, new, view, copy, there["pin"])
    _seal(call, new, view, copy)
    return wanted


def _lay_by(call, new, view, copy, pin):
    """Archive a copy as soon as it stands. Each step is told by its name, so a later run changes nothing."""
    if pin:
        _write(call, new, view, copy, pin)
    _seal(call, new, view, copy)
    who = view["note"]["writer"]
    call(who, "notes.archive", new, {"note": copy}, once=_once("archive", copy, new, who))


def _write(call, new, view, copy, pin):
    note, who = view["note"]["note"], view["note"]["writer"]
    args = {"entity": copy, "at": pin, "replace": view["text"], "source": "Imported", "written_from": []}
    call(who, "memory.edit_document", new, args, once=_once("words", copy, new, who, note, _heads(view), pin))


def _seal(call, new, view, copy):
    if view["carry"]["sealed"]:
        who = view["note"]["writer"]
        call(who, "notes.seal", new, {"note": copy}, once=_once("seal", copy, new, who))


# --- what stands at the new place -------------------------------------------------------------------------------------

def _verify(call, new, before, names, live, laid_by, carried, words):
    """Read every copy back by its id: it is the note, for each reader who is given the note and for nobody else."""
    names = names | {(view["note"]["kind"], None) for view in laid_by.values()}
    after = {who: _given(call, who, new, names) for who in before}
    for note, view in live.items():
        copy, writer = carried[note], view["note"]["writer"]
        _same(view, words[note], call(writer, "notes.brief.view", new, {"note": copy}))
        private = view["carry"]["in_force"]["level"] == "writer_only"
        for who in before:
            was = NOT if private and who != writer else _how(before[who], note)
            now = _how(after[who], copy)
            if now > was or (was and not now):
                raise NotCarried(f"note {note}: {who} is given its copy {copy} otherwise than the note")
    for note, copy in carried.archived.items():
        view = laid_by[note]
        _same(view, view["text"], call(view["note"]["writer"], "notes.archived.view", new, {"note": copy}))
        if any(copy in given for given in after.values()):
            raise NotCarried(f"archived note {note}: its copy {copy} is given as a live one")


def _same(view, words, held):
    was, now = view["note"], held["note"]
    other = [field for field in ("kind", "title", "tags", "about", "writer") if now[field] != was[field]]
    in_force = view["carry"]["in_force"]
    other += [field for field in in_force if held["carry"]["in_force"][field] != in_force[field]]
    other += ["text"] if held["text"] != words else []
    other += ["seal"] if view["carry"]["sealed"] and not held["carry"]["sealed"] else []
    if other:
        raise NotCarried(f"note {was['note']}: its copy {now['note']} has another {', '.join(other)}")


# --- ids and names ----------------------------------------------------------------------------------------------------

def _inside(inner, outer):
    axes = ("facet", "relationship", "project")
    return inner["world"] == outer["world"] and all(outer[axis] in ("Whole", inner[axis]) for axis in axes)


def _note_of(key):
    return bytes(key["key"]).hex() if key["table"] == "memory.entity" else None


def _row_of(note):
    return {"table": "memory.entity", "key": list(bytes.fromhex(note))}


def _heads(view):
    return sorted(view["version"]["heads"]) if view["version"] else None


def _once(step, of, *what):
    """The stable name of one call: its step, the id it is about, and a digest of the places, ids and values that make
    it that call. No word of a note is in it, nor a hash of one: a note's version stands for its words."""
    digest = hashlib.sha256(json.dumps(what, sort_keys=True).encode()).hexdigest()
    return f"resident-rehome-notes/{step}/{of}/{digest}"
