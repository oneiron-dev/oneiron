"""Carry a resident's live notes to another place, each by its id and never by its title.

    copy_notes(call, readers, old, new) -> {note at the old place: its copy at the new one}

call(who, verb, place, args, *, once=None) tells one call as the person `who` (id text) at `place` (a Place, or None
for the default one) and returns the decoded output of a done answer. It raises on every other answer, with the door's
own words in the exception's text. `once` is a stable name for --call: a call that was held or cut off is the same
call when it is told again, and any other call, a read too, is refused the name.

readers are the ids of all who take part, the Owner among them: a list read as the Owner alone leaves out what another
writer keeps private. Every note is read and written as its own writer. Nothing at the old place is changed, so its
ids, history and pins still read there. A run that was cut off is finished by running it again.

A later run brings each copy to what its note is by then: its words, its seal, and whether it is archived. What was done
to a copy at the new place since stands: it was archived there, or taken back, or somebody wrote in it. Words that the
note itself had in an earlier run are the one exception, for a run may have written them there late.
"""

import hashlib
import itertools
import json
import re


NOTE_ROWS = ("notes.note", "notes.private_note")
# How a reader is given a note: not at all or without its text, only when its kind or tag is asked for, by default.
NOT, BY_NAME, BY_DEFAULT = range(3)
REUSED = "gate.call_id_reused"  # the door's word for a name that another act was told under
NO_ROW = {"table": "memory.entity", "key": []}


class NotCarried(Exception):
    """A note would not arrive as it is. Nothing is made up for it; a later run goes on from what stands."""


class Carried(dict):
    """The live notes: {note at the old place: its copy at the new one}.

    `archived` is the same map of the notes that were carried as archived ones, counted apart: they are not live. Each
    map goes by the note: a live note whose copy was archived at the new place is among the live ones.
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
    while True:
        before, names = _census(call, readers, old, new)
        live = _live(call, before, old)
        _check_hidden(call, before, live, old)
        laid_by = _laid_by(call, readers, live, old, new, archived or {})
        kinds = _kinds(call, readers, old, new, [*live.values(), *laid_by.values()])
        carried, words = _copies(call, new, kinds, live, laid_by)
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
            if row["kind"] in NOTE_ROWS and _to_carry(row["place"], old, new):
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


def _to_carry(place, old, new):
    """Whether a note that stands at this place is one of the old place's to carry. What stands at the new place already
    is not, where that is a part of the old one. Where the old place is a part of the new one, its notes are."""
    return _inside(place, old) and not (_inside(new, old) and _inside(place, new))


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


def _laid_by(call, readers, live, old, new, archived):
    """Each archived note as its own writer reads it, by the one read of an archived note, which is recorded.

    That read does not tell what the note was written from. A copy of such a note was born while the note was live, or
    is not born at all.
    """
    views = {}
    for note, writer in archived.items():
        if note in live:
            continue  # taken back since the inventory: it is carried as the live note it is
        views[note] = _as_writer(call, readers, writer, "notes.archived.view", old, note)
        if views[note]["carry"]["not_shown"] and _standing(call, new, writer, note) is None:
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

def _copies(call, new, kinds, live, laid_by):
    """The copies, and the words each is to read, by its note (None: the copy is left as the new place has it)."""
    carried, words = Carried(), {}

    def copy_of(note):
        # The rows a note was written from decide who reads it, so its copy names them too. One that is carried goes
        # first, and the copy names that one's copy: a note names no note of another place.
        if note not in carried:
            view = live[note]
            sources = [key if _note_of(key) not in live else _row_of(copy_of(_note_of(key)))
                       for key in view["carry"]["written_from"]]
            carried[note], words[note] = _carry(call, new, kinds, view, sources, archived=False)
        return carried[note]

    for note in live:
        copy_of(note)
    for note, view in laid_by.items():
        # Written from other rows, it has a copy that stands (`_laid_by`), and none is born that would not name them.
        sources = [NO_ROW] if view["carry"]["not_shown"] else []
        carried.archived[note], words[note] = _carry(call, new, kinds, view, sources, archived=True)
    return carried, words


def _carry(call, new, kinds, view, sources, archived):
    """The note's copy, brought to what the note is now: its id, and the words it is to read.

    It is archived where its note is (`archived`), and taken back where its note is. A copy that somebody archived at
    the new place, or took back there, since a run last had the two alike is left as they have it: its id is returned,
    and no words. The last of the runs' turns says how they were alike, archived or not. So a run that finds them alike
    the other way, for it was done by hand at both places, tells one turn more.
    """
    note, who = view["note"]["note"], view["note"]["writer"]
    known = archived and _told(call, new, who, note, view["text"])
    copy = _tell(call, new, who, note, view["text"])
    if copy is None:
        _born(call, new, kinds, view, sources)
        copy = _tell(call, new, who, note, view["text"])
    if copy is None:
        raise NotCarried(f"note {note}: its copy was born at the new place, and stands there no more")
    held = _read_live(call, new, who, copy)
    laid_by = held is None
    turns = list(_taken(call, "archive", copy, new, who))
    left_archived = bool(turns) and _was(call, who, "notes.archive", new, {"note": copy}, turns[-1])
    # It is taken back only for words or a seal that it lacks, or for the turn: an archived copy takes no act but a
    # restore, so a run that found it archived by hand tells that by archiving it once more.
    if laid_by and archived and left_archived:
        there = call(who, "notes.archived.view", new, {"note": copy})
        reads = there["text"] == view["text"] or (known and not _told(call, new, who, note, there["text"]))
        if reads and (there["carry"]["sealed"] or not view["carry"]["sealed"]):
            return copy, there["text"]
    if laid_by != archived and laid_by != left_archived:
        return copy, None
    if laid_by:
        _turn(call, "notes.restore", new, who, copy, turns)
        _tell(call, new, who, note, view["text"])  # it takes them now
        held = call(who, "notes.brief.view", new, {"note": copy})
    elif left_archived:  # and both were taken back by hand since
        _turn(call, "notes.create", new, who, copy, turns, _telling(note, ""))
    words = _settle(call, new, view, held, archived, known)
    if archived:
        _turn(call, "notes.archive", new, who, copy, turns)
    return copy, words


def _born(call, new, kinds, view, sources):
    """Have the note's own writer give birth to its copy."""
    note = view["note"]
    who, kind = note["writer"], note["kind"]
    args = {
        "kind": kind, "title": note["title"], "text": view["text"], "tags": note["tags"], "about": note["about"],
        "overrides": _overrides(view["carry"], [shown.get(kind) for shown in kinds.values()]),
        "source": "Imported", "written_from": sources, "origin": _origin(note["note"]),
    }
    name = "create", note["note"], new, who, _heads(view), args["overrides"], sources
    try:
        call(who, "notes.create", new, args, once=_once(*name))
    except Exception as why:
        if "memory.source_not_shown" in str(why):
            raise NotCarried(f"note {note['note']}: it was written from a row that the new place does not give. A copy "
                             "that was archived there is one: take it back first") from why
        if "notes.too_short" not in str(why):
            raise
        # An agent's note has a shortest length at its birth and none after it: born longer, then written as it reads.
        floor = call(who, "setting.read", new, "notes.auto.min_chars")["value"]["Int"]
        longer = f"{view['text']}\n(note {note['note']}, being carried here)".ljust(floor, ".")
        call(who, "notes.create", new, {**args, "text": longer}, once=_once(*name, floor))


def _read_live(call, new, who, copy):
    """The copy as its writer reads it, or None where it is archived."""
    try:
        return call(who, "notes.brief.view", new, {"note": copy})
    except Exception as why:
        if "notes.archived" not in str(why):
            raise
        return None


def _settle(call, new, view, held, archived, known):
    """Bring a copy that is not archived (`held`: as it reads) to the note's seal, and to the words returned.

    They are the note's, unless the copy has gone on at the new place: somebody wrote in it there after the note last
    changed (to archive a note and to take it back is no edit of it). When it was last edited does not tell that alone,
    for a run may write in it, late, what the note read before, and be cut off: words that a run ever told as the note's
    (`_told`) are no work of the new place. No read tells when an archived note was last edited: it has changed if its
    words were never told before (`known`), and what another person wrote in its copy is left there all the same.
    """
    note, there, wanted = view["note"], held["note"], view["text"]
    copy, own = there["note"], there["editor"] == note["writer"]
    if there["edited"] != there["written"] and held["text"] != wanted and not (
            own and _told(call, new, note["writer"], note["note"], held["text"])):
        if (known or not own) if archived else there["edited"] > note["edited"]:
            wanted = held["text"]
        elif not own:
            raise NotCarried(f"note {note['note']}: it changed after {there['editor']} wrote in its copy {copy}")
    if held["text"] != wanted:
        _write(call, new, view, copy, there["pin"])
    _seal(call, new, view, copy)
    return wanted


def _write(call, new, view, copy, pin):
    note, who = view["note"]["note"], view["note"]["writer"]
    args = {"entity": copy, "at": pin, "replace": view["text"], "source": "Imported", "written_from": []}
    call(who, "memory.edit_document", new, args, once=_once("words", copy, new, who, note, _heads(view), pin))


def _seal(call, new, view, copy):
    if view["carry"]["sealed"]:
        who = view["note"]["writer"]
        call(who, "notes.seal", new, {"note": copy}, once=_once("seal", copy, new, who))


# --- what the runs did ------------------------------------------------------------------------------------------------
# The Gate keeps the name of each act that was done, with a digest of what was asked. The same act told again under it
# is answered as it was and not done again; any other act is refused the name. So the numbered names of a step are a
# record that a later run can ask, whether the run before came to its end or not.

def _telling(note, text):
    """Words told as the note's: a birth that bears nothing, for it names a source that is no row. Where the note's
    copy stands, that is the answer (its origin is the note's id) and nothing is written; else the birth is refused."""
    # A note that is never extracted has no shortest length. The level is a second lock: no word is told to anyone else.
    overrides = {"extraction": "disabled", "level": "writer_only", "retention": None, "archive_after_days": None}
    return {"kind": "observation", "title": "", "text": text, "tags": [], "about": [], "overrides": overrides,
            "source": "Imported", "written_from": [NO_ROW], "origin": _origin(note)}


def _standing(call, new, who, note, text="", once=None):
    """The note's copy, archived or not, or None where none stands."""
    args = _telling(note, text)
    try:
        # The answer kept for a repeat is withheld where the copy is private, or archived: done, with no output.
        return (call(who, "notes.create", new, args, once=once) or call(who, "notes.create", new, args))["note"]
    except Exception as why:
        if "memory.source_not_shown" in str(why):
            return None
        archived = re.search(r"notes\.archived\b.*?\b([0-9a-f]{66})\b", str(why), re.DOTALL)
        if not archived:
            raise
        return archived[1]


def _tell(call, new, who, note, text):
    """Tell these words as the note's, as is done before they are written in its copy, under the first number that has
    no others. The answer is the copy, or None where none stands. An archived one is answered too, and told nothing."""
    for nth in itertools.count():
        try:
            return _standing(call, new, who, note, text, _numbered("told", note, new, who, nth))
        except Exception as why:
            if REUSED not in str(why):
                raise


def _told(call, new, who, note, text):
    """Whether a run ever told these words as the note's."""
    names = _taken(call, "told", note, new, who)
    return any(_was(call, who, "notes.create", new, _telling(note, text), once) for once in names)


def _turn(call, verb, new, who, copy, turns, args=None):
    """Archive the copy or take it back, as the next of the runs' turns of it. That it was found live is told by words
    told as the note's (`args`): a live copy takes no restore, and that telling is done and writes nothing in it."""
    turns.append(_numbered("archive", copy, new, who, len(turns)))
    call(who, verb, new, args or {"note": copy}, once=turns[-1])


def _taken(call, step, of, new, who):
    """The names of a numbered step that have been told, in order. A read takes no name, so it finds the free one."""
    for nth in itertools.count():
        once = _numbered(step, of, new, who, nth)
        try:
            call(who, "notes.kind.list", new, {}, once=once)
            return
        except Exception as why:
            if REUSED not in str(why):
                raise
        yield once


def _was(call, who, verb, new, args, once):
    """Whether the act that was told under this name, a taken one, is this act."""
    try:
        call(who, verb, new, args, once=once)
        return True
    except Exception as why:
        if REUSED not in str(why):
            raise
        return False


# --- what stands at the new place -------------------------------------------------------------------------------------

def _verify(call, new, before, names, live, laid_by, carried, words):
    """Read every copy back by its id: it is the note, for each reader who is given the note and for nobody else. (Not
    one that was archived at the new place, or taken back there: whether it is given is said there.)"""
    names = names | {(view["note"]["kind"], None) for view in laid_by.values()}
    after = {who: _given(call, who, new, names) for who in before}
    for note, view in live.items():
        if words[note] is None:
            continue
        copy, writer = carried[note], view["note"]["writer"]
        _same(view, words[note], call(writer, "notes.brief.view", new, {"note": copy}))
        private = view["carry"]["in_force"]["level"] == "writer_only"
        for who in before:
            was = NOT if private and who != writer else _how(before[who], note)
            now = _how(after[who], copy)
            if now > was or (was and not now):
                raise NotCarried(f"note {note}: {who} is given its copy {copy} otherwise than the note")
    for note, copy in carried.archived.items():
        if words[note] is None:
            continue
        view = laid_by[note]
        _same(view, words[note], call(view["note"]["writer"], "notes.archived.view", new, {"note": copy}))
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


def _origin(note):
    """What a copy is born under: the note's id, so the same note is the same copy however often it is told."""
    return list(b"rehome/" + bytes.fromhex(note))


def _numbered(step, of, new, who, nth):
    """The name of the nth telling of a step. The first has no number: it was told so before tellings were counted."""
    return _once(step, of, new, who, *([nth] if nth else []))


def _once(step, of, *what):
    """The stable name of one call: its step, the id it is about, and a digest of the places, ids and values that make
    it that call. No word of a note is in it, nor a hash of one: a note's version stands for its words, or the number of
    the telling does."""
    digest = hashlib.sha256(json.dumps(what, sort_keys=True).encode()).hexdigest()
    return f"resident-rehome-notes/{step}/{of}/{digest}"
