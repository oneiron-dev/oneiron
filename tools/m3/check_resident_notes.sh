#!/usr/bin/env bash
# check_resident_notes.sh: A MOVED RESIDENT'S LIVE NOTES ARRIVE, EACH BY ITS ID (row resident-rehome-notes). Its OWN
# throwaway vault on this machine, one host, made and removed; no second host, no model, no network, no key printed.
# The Owner lets in the resident and a second writer, two agents with keys of their own, at the resident's own World
# (the old place) and at a named relationship in the default world (the new one). They and the Owner write notes at the
# old place, and kits/resident/rehome_notes.py carries them, called as the move calls it.
# THE CASE: two live notes of the resident with one title become two copies; kind, title, tags, writer and the whole
# current text are the same at both places; the Owner's list with no place named gives the copies, not the old World.
# THE BUILDER'S OWN: a run cut off after a write and told again makes no second copy; every reader is given at the new
# place what they are given at the old one (a private writer, a private, an explicit and an inherited limit, a retired
# kind, a tag no list gives unasked); a long, a short, an empty and a sealed note; an archived note stays archived and
# is counted apart; a note revised since is revised, and a copy that went on at the new place is left; a kind that
# stands there with public defaults opens no private note; where a reader would be given more, or a writer is missing,
# nothing is written.
#   [M1_PROGRAM=<oneiron>] bash tools/m3/check_resident_notes.sh
# With no M1_PROGRAM the program of this tree is built. One line "passed: ..." a part; the last line is "resident note
# transfer green" (exit 0) or "resident note transfer red: <the first thing not expected>" (exit 1); 2 usage.
set -uo pipefail
umask 077
[ $# -eq 0 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
red() { echo "resident note transfer red: $1"; exit 1; }
unset ONEIRON_DOOR ONEIRON_AS ONEIRON_PLACE ONEIRON_ROOM ONEIRON_SESSION ONEIRON_TABLE ONEIRON_MODEL ONEIRON_HARNESS
M1_CONFIG=/dev/null M1_KEEP=0 M1_HOST_B='' M1_MODEL_SERVER='' M1_MODEL_ID=''
ROOT=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd) && cd "$ROOT" || exit 1
if [ -z "${M1_PROGRAM:-}" ]; then
  cargo build --offline --locked -q -p host-node -p host-home >&2 || red "could not build oneiron"
  M1_PROGRAM=${CARGO_TARGET_DIR:-$ROOT/target}/debug/oneiron
fi
# shellcheck source=../m1/lib.sh
. "$ROOT/tools/m1/lib.sh"
# shellcheck source=../m2/seat.sh
. "$ROOT/tools/m2/seat.sh"
exec < /dev/null
T=$(mktemp -d /tmp/resident-notes.XXXXXX) || red "no scratch folder"
trap m1_cleanup EXIT
need_a && need_pack notes || red "$WHY"

owner() { ask "$1 as the Owner" "$T/out" oa call "$@" || red "$WHY"; }
INVITE='{"kind":"Agent","label":"NAME","lasts":86400000,"by_link":false,"asks_account":false}'
# let_in <name>: an agent the Owner lets in, with a key of its own in $T/k.<name>; its id in WHO
let_in() {
  local name=$1 call=enrol-$1 raw
  owner people.invite "${INVITE/NAME/$name}"
  WHO=$(jget "$T/out" person)
  owner people.accept "{\"invitation\":\"$(jget "$T/out" invitation)\"}"
  owner machine.name_agent "{\"agent\":\"$WHO\",\"machine\":\"$A_MACHINE\",\"moved_from\":null}"
  ask "key new for $name" "$T/key" oa key new "$T/k.$name" --person "$WHO" || red "$WHY"
  raw=$(jget "$T/key" args_raw)
  ask "people.enrol_key for $name" "$T/a.enrol" oa call people.enrol_key --call "$call" --args-raw "$raw" || red "$WHY"
  case "$(jget "$T/a.enrol" answer)" in
    done) ;;
    held) owners_confirm "$call" "$raw" > "$T/confirm" || red "$WHY" ;;
    *) red "people.enrol_key for $name: $(first "$T/a.enrol")" ;;
  esac
}
let_in resident && RESIDENT=$WHO
let_in second && SECOND=$WHO

# The old place is a World of its own; the new one the resident's relationship in the default world, whose id a row
# written with no place named tells; TAKEN is another World, where the kind memory stands with public defaults.
OLD=$PLACE
owner notes.create "$(fill "$M1_NOTE" TITLE 'The default world' TEXT 'A note the Owner had here before.')"
owner memory.read_row "$(entity_key "$(jget "$T/out" note)")"
NEW=$(python3 -I -c '
import json, sys
place = json.load(open(sys.argv[1]))["output"]["row"]["place"]
print(json.dumps({**place, "relationship": {"One": sys.argv[2]}}))' "$T/out" "$RESIDENT") || red "no default world"
TAKEN=$(oa id | head -n 1)
for who in "$RESIDENT" "$SECOND"; do
  holder="{\"kind\":\"Person\",\"id\":\"$who\"}"
  for place in "$OLD" "$NEW" "$TAKEN"; do
    owner grant.give_role "{\"holder\":$holder,\"role\":\"member\",\"reach\":{\"At\":$place}}"
  done
done

export T M1_PROGRAM OWNER RESIDENT SECOND OLD NEW TAKEN KIT=$ROOT/kits/resident
python3 -I -B - <<'PY' || { [ $? -eq 3 ] || red 'the run stopped at an answer it did not expect, above'; exit 1; }
import json
import os
import subprocess
import sys

sys.path.insert(0, os.environ["KIT"])
from rehome_notes import NotCarried, copy_notes

T, PROGRAM, OWNER, RESIDENT, SECOND = (os.environ[k] for k in ("T", "M1_PROGRAM", "OWNER", "RESIDENT", "SECOND"))
OLD, NEW, TAKEN = (json.loads(os.environ[k]) for k in ("OLD", "NEW", "TAKEN"))
KEYS = {RESIDENT: f"{T}/k.resident", SECOND: f"{T}/k.second"}
READERS = [OWNER, RESIDENT, SECOND]


def need(ok, what):
    if not ok:
        print(f"resident note transfer red: {what}")
        sys.exit(3)


class NotDone(Exception):
    """An answer that is not done, in the door's own words."""


def call(who, verb, place, args, *, once=None):
    """The adapter: one call at the door as `who`, the Owner at his side and anyone else with their own key."""
    argv = [PROGRAM, *(["--as", KEYS[who]] if who != OWNER else []), "call", verb, "--args-stdin"]
    argv += ["--place", json.dumps(place)] if place is not None else []
    argv += ["--call", once] if once else []
    env = {"PATH": "/usr/bin:/bin", "ONEIRON_DOOR": f"{T}/a.keys/door" if who == OWNER else f"{T}/a.seat"}
    run = subprocess.run(argv, input=json.dumps(args), capture_output=True, text=True, env=env, cwd=T, timeout=120)
    if run.returncode or json.loads(run.stdout)["answer"] != "done":
        raise NotDone(f"{verb}: {run.stderr or run.stdout}")
    return json.loads(run.stdout)["output"]


def write(who, title, text, kind="observation", tags=(), about=(), place=OLD, written_from=(), **overrides):
    values = {"extraction": None, "level": None, "retention": None, "archive_after_days": None, **overrides}
    args = {"kind": kind, "title": title, "text": text, "tags": list(tags), "about": list(about), "overrides": values,
            "source": "Imported", "written_from": list(written_from), "origin": None}
    return call(who, "notes.create", place, args)["note"]


def view(who, note, place, verb="notes.brief.view"):
    return call(who, verb, place, {"note": note})


def rewrite(who, note, place, text, written_from=()):
    args = {"entity": note, "at": view(who, note, place)["note"]["pin"], "replace": text, "source": "Generated",
            "written_from": list(written_from)}
    call(who, "memory.edit_document", place, args)


def key(note):
    return {"table": "memory.entity", "key": list(bytes.fromhex(note))}


def listed(who, place, kind=None, tag=None):
    return [row["note"] for row in call(who, "notes.list", place, {"kind": kind, "tag": tag})]


def register(place, kind, level, extraction="allowed"):
    call(OWNER, "notes.kind.register", place, {"kind": kind, "name": kind.title(), "extraction": extraction,
                                               "level": level, "retention": "durable", "archive_after_days": None})


def standing(place):
    """Every live note row that stands at a place, private ones too, with its version: what a run may have written."""
    ids, heads = set(), {}
    for who in READERS:
        rows = call(who, "memory.read_by_place", place, {"table": "memory.entity", "limit": 0})
        ids |= {bytes(row["key"]["key"]).hex() for row in rows if row["row"]["kind"].startswith("notes.")}
        heads.update((row["note"], row["version"]) for row in call(who, "notes.list", place, {}) if row["version"])
    return {note: heads.get(note) for note in ids}


# What stands at the old place.
for kind, level in (("memory", "writer_only"), ("aside", "explicit_only"), ("retired", "relationship")):
    register(OLD, kind, level)
ONE = "Twelve crates of quince stand in the north shed.\n"
TWO = "Nine crates of medlar stand in the south shed;\nthree of them went on Tuesday.\n"
one = write(RESIDENT, "The count", ONE, tags=["shed", "autumn"])
two = write(RESIDENT, "The count", "Twelve crates of medlar stand in the south shed.", tags=["shed", "autumn"])
rewrite(RESIDENT, two, OLD, TWO)
long = write(RESIDENT, "The long book", "“Quoted” $(not run) 'and' \\ kept: žluťoučký kůň\n" * 6000, tags=["a b", "c"])
short = write(RESIDENT, "State", "The state before it was cut down to one word.", kind="handoff")
rewrite(RESIDENT, short, OLD, "ok")
empty = write(OWNER, "Nothing yet", "", about=[one])
shut = write(RESIDENT, "Closed", "The harvest of last year is closed.")
call(RESIDENT, "notes.seal", OLD, {"note": shut})
mine = write(RESIDENT, "For me", "A private exception among open notes.", level="writer_only", extraction="disabled")
named = write(RESIDENT, "On the side", "Read when its kind is asked for.", kind="aside")
gone = write(RESIDENT, "Out of use", "Read by name, of a kind no list names.", kind="retired", level="explicit_only")
call(OWNER, "notes.kind.archive", OLD, {"kind": "retired"})
hers = write(SECOND, "The count", "What the second writer keeps to itself.", kind="memory")
open_ = write(SECOND, "Told to all", "The second writer's open note.", about=[one, two])
claim = {"kind": "memory.claim", "subject": one, "predicate": "orchard.grows", "value": "quince", "source": "Observed",
         "holds": {"from": None, "until": None}, "stake": "Ordinary", "level": 0, "written_from": [], "origin": []}
claimed = call(RESIDENT, "memory.state_claim", OLD, claim)
drawn = write(RESIDENT, "Drawn from both", "Drawn from a private note and a claim.", written_from=[key(mine), claimed])
start = write(RESIDENT, "Map of a start", "What the Engine keeps of a start.", tags=["start-map"])
kept = write(RESIDENT, "Laid by", "The plan of spring, laid by since.", tags=["spring"])
call(RESIDENT, "notes.archive", OLD, {"note": kept})
LIVE = {one, two, long, short, empty, shut, mine, named, gone, hers, open_, drawn, start}
stood = standing(OLD)
need(set(stood) == LIVE, f"the old place holds {len(stood)} live notes, not the {len(LIVE)} written")


class Cut(Exception):
    pass


def cut_after(verb, nth):
    """The adapter, cut off when the door has done the nth call of `verb`: nobody hears its answer."""
    done = []

    def told(who, name, place, args, *, once=None):
        answer = call(who, name, place, args, once=once)
        done.extend([name] if name == verb else [])
        if len(done) == nth:
            raise Cut
        return answer
    return told


for verb, nth in (("notes.kind.register", 1), ("notes.create", 2), ("memory.edit_document", 1), ("notes.seal", 1),
                  ("notes.create", len(LIVE) + 1)):
    try:
        copy_notes(cut_after(verb, nth), READERS, OLD, NEW, archived={kept: RESIDENT})
        need(False, f"the run was not cut off at {verb}")
    except Cut:
        pass
carried = copy_notes(call, READERS, OLD, NEW, archived={kept: RESIDENT})

# THE CASE.
need(set(carried) == LIVE and len(set(carried.values())) == len(LIVE), "not one copy for each live note")
need(carried[one] != carried[two], "two notes of one title became one")
for note, text in ((one, ONE), (two, TWO)):
    for at, place in ((note, OLD), (carried[note], NEW)):
        read = view(RESIDENT, at, place)
        told = [read["note"][field] for field in ("kind", "title", "tags", "writer", "status")] + [read["text"]]
        need(told == ["observation", "The count", ["shed", "autumn"], RESIDENT, "Active", text],
             f"{at} at {'the old' if place == OLD else 'the new'} place reads {json.dumps(told)[:300]}")
by_default = listed(OWNER, None)
need({carried[one], carried[two]} <= set(by_default), "the Owner's default list does not give the copies")
need(not LIVE & set(by_default), "the Owner's default list gives notes of the old World")
print("passed: two live notes of one title are two copies, the same at both places, in the Owner's default list")

# The builder's own.
need(set(standing(NEW)) == set(carried.values()), "a run that was cut off left a second copy")
need(standing(OLD) == stood, "the old place was changed")
print("passed: five runs cut off after a write, then a whole one: one copy each, and the old place is as it was")


def given(who, place, among):
    ids = listed(who, place)
    by_name = [listed(who, place, kind) for kind in ("memory", "aside", "retired")]
    by_name.append(listed(who, place, tag="start-map"))
    return [[among[note] for note in rows if note in among] for rows in (ids, *by_name)]


itself, source = {note: note for note in LIVE}, {copy: note for note, copy in carried.items()}
for who in READERS:
    need(given(who, OLD, itself) == given(who, NEW, source), f"{who} is given other notes, or in another order, there")
default = {who: set(given(who, NEW, source)[0]) for who in READERS}
asked = {named, gone, start}  # given only by their kind or their tag
need(default == {OWNER: LIVE - asked - {mine, hers}, RESIDENT: LIVE - asked - {hers},
                 SECOND: LIVE - asked - {mine, drawn}}, "the default lists are not what each reader may see")
for note in LIVE:
    writer = SECOND if note in (hers, open_) else OWNER if note == empty else RESIDENT
    old, new = view(writer, note, OLD), view(writer, carried[note], NEW)
    same = [(read["text"], read["carry"]["in_force"], read["carry"]["overrides"]["level"], read["carry"]["sealed"],
             *(read["note"][field] for field in ("kind", "title", "tags", "about", "writer", "status")))
            for read in (old, new)]
    need(same[0] == same[1], f"the copy of {old['note']['title']} is another note: {json.dumps(same)[:400]}")
need(len(view(RESIDENT, carried[long], NEW)["text"].encode()) > 300_000, "the long note is not whole")
need(view(RESIDENT, carried[short], NEW)["text"] == "ok", "the short note is not its one word")
need("carry" not in view(OWNER, carried[one], NEW), "a reader who is not the writer is told the overrides")
print("passed: private, explicit and inherited limits, long, short, empty and sealed notes arrive as they are")

laid = carried.archived[kept]
read = view(RESIDENT, laid, NEW, "notes.archived.view")
told = read["note"]["status"], read["note"]["tags"], read["text"]
need(told == ("Archived", ["spring"], "The plan of spring, laid by since."), "the archived note's copy is not it")
need(set(carried.archived) == {kept} and kept not in carried, "an archived note is counted as a live one")
need(not any(laid in listed(who, NEW) for who in READERS), "an archived note is given as a live one")
print("passed: an archived note is carried archived and counted apart")

AGAIN, ON = "Eleven crates of quince stand in the north shed.\n", "Gone on at the new place.\n"
rewrite(RESIDENT, one, OLD, AGAIN)
rewrite(RESIDENT, short, OLD, "no")
rewrite(RESIDENT, carried[two], NEW, ON)
again = copy_notes(call, READERS, OLD, NEW, archived={kept: RESIDENT})
need(again == carried and again.archived == carried.archived, "a later run gives other copies")
reads = [view(RESIDENT, carried[note], NEW)["text"] for note in (one, short, two)]
need(reads == [AGAIN, "no", ON], f"after a later run the copies read {reads}")
print("passed: a later run revises the copies of revised notes and leaves the one that went on")

register(TAKEN, "memory", "relationship")
there = copy_notes(call, READERS, OLD, TAKEN)
need([row["level"] for row in call(OWNER, "notes.kind.list", TAKEN, {}) if row["kind"] == "memory"] == ["relationship"],
     "the registration that stood there was changed")
need(all(there[hers] not in listed(who, TAKEN, "memory") for who in (OWNER, RESIDENT)), "a private note became public")
need(there[hers] in listed(SECOND, TAKEN, "memory") and not there.archived, "the private note is lost to its writer")
print("passed: a kind that stands there already with public defaults is left as it is and opens no private note")


def refuses(readers, what, old=OLD):
    before = standing(TAKEN)
    try:
        copy_notes(call, readers, old, TAKEN)
        need(False, f"{what}: carried all the same")
    except NotCarried:
        need(standing(TAKEN) == before, f"{what}: refused, and written all the same")


write(SECOND, "One more", "Another open note of the second writer.")
refuses([OWNER, RESIDENT], "a writer who does not take part")
ALONE = {**OLD, "relationship": {"One": SECOND}}
write(SECOND, "Alone", "A private note, the only one at its place.", level="writer_only", place=ALONE)
refuses([OWNER, RESIDENT], "a private note whose writer does not take part", ALONE)
rewrite(RESIDENT, long, OLD, "Now with words out of a private note.", written_from=[key(mine)])
refuses(READERS, "a note whose current words one reader is not shown")
print("passed: with a writer missing, or a reader who would be given more, nothing is written")
PY
echo "resident note transfer green"
