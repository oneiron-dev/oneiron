#!/usr/bin/env bash
# move_no_silent_drop_check.sh: A MOVE LEAVES NO FILE OUT IN SILENCE, AND NONE FOR ITS SIZE UNLESS SOMEONE SET A CEILING (row
# move-drops-no-file-in-silence). A text of 1,300,000 bytes, big_research.md, and a binary file, blob.bin, stand in a
# resident's folder and in a company's, beside a file of each other kind that stays out. By default the big text goes in
# whole, byte for byte, and every file that stays out is named with its cause; with M3_MAX_FILE_BYTES=1048576 the big text
# stays out too, named with that ceiling. The names are compared as whole lists: one missing is as red as one too many.
#   bash tools/m3/move_no_silent_drop_check.sh
# LOCAL AND OFFLINE: no vault is served, no model runs, no other machine is reached. The moves run as they are typed, from a
# throwaway tree that links this one's files; only tools/m2/attach.sh is its own there: it sources the real one and stands in
# for the one function attach. The standing vault is a throwaway folder; its program is a stand-in that keeps notes and turns
# in a file and, once given a ceiling on a note, refuses one over it in the vault's own words; ssh is a stand-in that runs the
# far words here. The cases, a line each:
#   inventory   inventory.py alone: no ceiling, 0 and the file's own size leave the big text in, one byte less names it, and a
#               ceiling that is no whole number is refused;
#   resident    move_resident_in.sh: the big text a note and in the new seat's folder; run again, nothing twice; the ceiling;
#   vault       the vault's own ceiling (its Setting notes.note.max_bytes): the file is named with the vault's words, the rest
#               is carried, and it goes in at a run after the ceiling is gone; standing words over it end the move red by name;
#   company     move_company_in.sh: a big handover, project plan, open request and turn's answer go in whole; the ceiling names
#               each, and the lead's note says no handover came in and why; over the vault's own ceiling: red by name;
#   held back   move_company_in.sh again, once the ceiling is gone (row move-drops-fix-hold-defects): a HANDOVER.md it kept out goes
#               in whole though STATE.md went in for it, each in the record by its own note, and a third run adds nothing; an
#               ASK-THE-OWNER.md it kept out is never "nothing open": its asks are said to remain open until they are carried;
#   all         move_in_all.sh --copy-to: the same names and bytes in its copy, weights.bin named in its own fixture, and a copy
#               that does not say what it leaves out refused;
#   rehearsals  the copy steps of move_in_rehearsal.sh and resident_rehearsal.sh, lifted out of the two files as they stand;
#   no cap      no 1 MiB is left written in a move's or a rehearsal's file.
# The last line is "no silent drop: green: ..." or "no silent drop: red, <the first answer not expected>"; exit 0, 1, 2.
set -uo pipefail
umask 077
export LC_ALL=C
red() { echo "no silent drop: red, $1"; exit 1; }
[ $# -eq 0 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
exec < /dev/null
ROOT=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd); M3=$ROOT/tools/m3; KIT=$ROOT/kits/resident
T=$(mktemp -d /tmp/m3-no-silent-drop.XXXXXX) || red "no throwaway folder"
trap 'rm -rf "$T"' EXIT
FA=$T/home/.local/share/oneiron/standing; PROGRAM=$FA/bin/oneiron; STORE=$FA/bin/store
SIZE=1300000 MOST=1048576

# ---- the stand-ins: the vault's folder and program, ssh, and attach in a tree whose other files are this one's
mkdir -p "$FA/bin" "$T/bin" "$T/tree/tools/m2" "$T/tree/tools/m3"
ln -s "$ROOT/kits" "$T/tree/kits" && ln -s "$M3"/* "$T/tree/tools/m3/" || red "the throwaway tree could not be made"
printf 'vault=%s\nmachine_a=%s\nmachine_b=%s\nowner=%s\nhost_b=second-machine\n' "$(printf 'a%.0s' {1..64})" "$(printf 'b%.0s' {1..64})" "$(printf 'c%.0s' {1..64})" "$(printf 'd%.0s' {1..64})" > "$FA/made"
cat > "$PROGRAM" <<'PY'
#!/usr/bin/env python3
import hashlib, json, os, sys
args, key = sys.argv[1:], None
if args[0] == "--as": key, args = args[1], args[2:]
here = os.path.dirname(os.path.realpath(sys.argv[0]))
store, most = os.path.join(here, "store"), os.path.join(here, "max_bytes")
held = [json.loads(l) for l in open(store, encoding="utf-8")] if os.path.exists(store) else []
verb, rest, place, field, body = args[1], args[2:], None, None, None
while rest:
    if rest[0] == "--place": place, rest = rest[1], rest[2:]
    elif rest[0] == "--stdin": field, rest = rest[1], rest[2:]
    else: body, rest = json.loads(rest[0]), rest[1:]
if field: body[field] = sys.stdin.buffer.read().decode("utf-8")
who = open(os.path.join(key, "person")).read() if key else "the Owner"
made = hashlib.sha256(f"{verb} {len(held)}".encode()).hexdigest()
out = new = None
if verb == "notes.list": out = [{k: v for k, v in n.items() if k != "text"} for n in held if "note" in n and n["place"] == place]
elif verb == "notes.brief.view": out = {"text": next(n["text"] for n in held if n.get("note") == body["note"])}
elif verb == "talk.read.room": out = {"head": sum("turn" in t for t in held) or None, "turns": []}
elif verb == "notes.create":
    size, cap = len(body["text"].encode()), int(open(most).read()) if os.path.exists(most) else None
    if cap and size > cap: sys.exit(f"refused (notes.too_long): the note has {size} bytes; notes.note.max_bytes in force is {cap}")
    new, out = dict(body, note=made, pin=made[::-1], place=place, writer=who, status="Active"), {"note": made}
elif verb == "talk.turn.post":
    new, out = {"turn": made, "text": body["parts"][0]["text"], "place": place, "writer": who}, {"turn": made, "head": len(held) + 1}
elif verb != "notes.kind.register": sys.exit(f"the stand-in vault has no verb {verb}")
if new: print(json.dumps(new), file=open(store, "a", encoding="utf-8"))
print(json.dumps({"answer": "done", "output": out}))
PY
printf '#!/bin/sh\nwhile [ "$1" = -o ]; do shift 2; done; shift\nexec env -i HOME="$HOME" PATH=/usr/bin:/bin sh -c "$*"\n' > "$T/bin/ssh"
chmod 700 "$PROGRAM" "$T/bin/ssh"
printf '. %q\n' "$ROOT/tools/m2/attach.sh" > "$T/tree/tools/m2/attach.sh"
cat >> "$T/tree/tools/m2/attach.sh" <<'SH'
attach() {
  id() { printf '%s' "$*" | sha256sum | cut -c1-64; }
  if [ ! -f "$FA/lead-$1.made" ]; then
    mkdir "$FA/lead-$1" && id person "$1" | tr -d '\n' > "$FA/lead-$1/person" || return 1
    printf 'company=%s\nperson=%s\nplace={"world":"%s","facet":"Whole","relationship":"Whole","project":"Whole"}\nroom=%s\n' \
      "$1" "$(id person "$1")" "$(id world "$1")" "$(id room "$1")" > "$FA/lead-$1.made"
  fi
  attached "$1"
}
SH

# ---- the folders. big: numbered lines of three-byte characters, one of them across the byte the file is read on at
python3 -I - "$T/big" "$SIZE" <<'PY' || red "the big text could not be made"
import sys
path, size, edge = sys.argv[1], int(sys.argv[2]), 1 << 20
for lead in ("", ".", ".."):
    text = lead + "".join(f"{i:05d} \u6f6e\u4f4d\u306e\u8a18\u9332\u3092\u4e00\u884c\u305a\u3064\u8aad\u3080\n" for i in range(40000))
    data = text.encode()[:size].decode(errors="ignore").encode()
    data += b"." * (size - len(data))
    if data[edge] & 0xC0 == 0x80: break
else: sys.exit(1)
open(path, "wb").write(data)
PY
# unfit <folder>: a file of each kind that is no text or no file: binary from its start, a NUL after 1,300,000 bytes of
# text, no UTF-8, a symlink; and a hidden one
unfit() {
  printf 'GIF89a\0\1\2' > "$1/blob.bin"; { cat "$T/big"; printf '\0'; } > "$1/late.txt"; printf 'caf\351\n' > "$1/latin.txt"
  ln -s big_research.md "$1/link.md"; printf 'KEY=1\n' > "$1/.env"
}
SEAT=$T/seat MEM=$T/"memory of ivy" CO=$T/house/companies/foundry
mkdir -p "$SEAT/memory" "$SEAT/specs" "$SEAT/.git" "$MEM/old" "$CO/code/ledger" "$CO/turns/R-1" "$CO/turns/R-2" "$CO/bus/answers" "$T/house/companies/loom"
printf '# Ivy\nIvy keeps the harbour tables.\n\nmemory folder: %s\n' "$MEM" > "$SEAT/CHARTER.md"
cp "$T/big" "$SEAT/big_research.md"; unfit "$SEAT"
printf 'The north quay is counted.\n' | tee "$SEAT/memory/quay.md" "$SEAT/specs/quay.md" "$MEM/tides.md" "$MEM/tides.csv" "$MEM/MEMORY.md" > "$MEM/old/quay.md"
printf 'scan' > "$SEAT/memory/scan.png"
printf '# Charter\nWe cast the harbour bells.\n' | tee "$T/house/companies/loom/CHARTER.md" > "$CO/CHARTER.md"
for f in big_research.md HANDOVER.md code/ledger/PLAN.md turns/R-1/FETCH-ANSWER.md turns/R-2/JOBS.json bus/ask.md; do cp "$T/big" "$CO/$f"; done
printf '{"fetch": ["the tide tables"]}\n' > "$CO/turns/R-1/FETCH.json"; printf 'turn 1 \0 started\n' > "$CO/loop.log"; unfit "$CO"

# ---- what is read of an answer
last() { tail -n "${2:-1}" "$1" | tr '\n' ' ' | cut -c1-400; }
over() { echo "over the ceiling M3_MAX_FILE_BYTES=$MOST (${1:-$SIZE} bytes)"; }
# same <case> <list> <list>: what is expected and what came, compared whole, in any order
same() {
  local want got; want=$(sort <<< "$2"); got=$(sort <<< "$3")
  [ "$want" = "$got" ] || red "$1; expected and not there (<), there and not expected (>): $(diff <(echo "$want") <(echo "$got") | grep '^[<>]' | head -n 4 | tr '\n' ' ' | cut -c1-600)"
}
names() { grep '^not carried: ' "$1"; }
# note_is <name> <title> <file>: one note of that title is that name's, and its text is the file's, byte for byte
note_is() {
  python3 -I - "$STORE" "$FA/lead-$1/person" "$2" "$3" <<'PY'
import json, sys
store, person, title, file = sys.argv[1:]
who = open(person).read()
texts = [n["text"] for n in map(json.loads, open(store, encoding="utf-8")) if n["writer"] == who and n.get("title") == title]
sys.exit(texts != [open(file, "rb").read().decode()])
PY
}
# holds <folder> <from> <file>...: the folder holds these files and no other, each with the bytes it has in <from>
holds() {
  local at=$1 from=$2 f; shift 2
  same "the files in ${at#"$T"/}" "$(printf '%s\n' "$@")" "$(cd "$at" && find . -mindepth 1 ! -type d -printf '%P\n')"
  for f in "$@"; do cmp -s "$at/$f" "$from/$f" || red "$f in ${at#"$T"/} is not the file it was copied from"; done
}

# ---- inventory
mkdir "$T/inv"; echo "page CHARTER.md" > "$T/inv/page.working"
inventory() { env M3_MAX_FILE_BYTES="$1" python3 -I "$KIT/inventory.py" "$SEAT" "$T/inv" --working > "$T/inv/said" 2>&1; }
IN='"big_research.md", "big_research.md"'
for most in "" 0 "$SIZE" 99999999999; do
  inventory "$most" && grep -qF "$IN" "$T/inv/res.files" && ! grep -q '"big_research.md" ' "$T/inv/said" && grep -qxF 'not carried: "blob.bin" binary (NUL)' "$T/inv/said" \
    || red "inventory: with M3_MAX_FILE_BYTES='$most' the big text is left out, or blob.bin is not named: $(last "$T/inv/said" 3)"
done
inventory $((SIZE - 1)) && ! grep -qF "$IN" "$T/inv/res.files" && [ "$(cat "$T/inv/res.over")" = 2 ] \
  && grep -qxF "not carried: \"big_research.md\" over the ceiling M3_MAX_FILE_BYTES=$((SIZE - 1)) ($SIZE bytes)" "$T/inv/said" \
  || red "inventory: a ceiling one byte under the big text does not name it: $(last "$T/inv/said" 3)"
for most in 1M -1 1.5 " 5"; do
  ! inventory "$most" && grep -qF "M3_MAX_FILE_BYTES is a whole number of bytes" "$T/inv/said" || red "inventory: M3_MAX_FILE_BYTES='$most' was not refused: $(last "$T/inv/said")"
done
echo "inventory: green (no ceiling, 0 and the file's own size leave the text of $SIZE bytes in; a ceiling one byte under it names it; one that is no whole number is refused)"

# ---- resident
typed() { ( cd "$T/tree" && env -i HOME="$T/home" PATH="$T/bin:/usr/bin:/bin" M2_VAULT=standing "$@" ) 2>&1; }
# resident <name> <out> [<variable>=<value>]
resident() { typed "${@:3}" bash tools/m3/move_resident_in.sh --memory "$MEM" --into "$T/new.$1" "$1" "$SEAT" > "$T/$2"; }
carried() { sed -n 's/^carried now: \([a-z]*\) [0-9a-f]* /\1 /p' "$1"; }
STAY='not carried: ".env" private boundary
not carried: ".git" private boundary
not carried: "blob.bin" binary (NUL)
not carried: "latin.txt" non-UTF-8
not carried: "link.md" symlink
not carried: "memory/scan.png" not Markdown; working folder not named on page
not carried: "specs" working folder not named on page; 1 file
not carried: "'$MEM'/MEMORY.md" memory index
not carried: "'$MEM'/old" subfolder of a memory folder
not carried: "'$MEM'/tides.csv" not Markdown'
LATE='not carried: "late.txt" binary (NUL)'
SMALL="memory memory/quay.md
memory $MEM/tides.md"
resident ivy ivy || red "resident: it did not move in: $(last "$T/ivy" 3)"
same "resident: the names of what stays out" "$STAY"$'\n'"$LATE" "$(names "$T/ivy")"
same "resident: what is carried" "$SMALL"$'\n'"document big_research.md" "$(carried "$T/ivy")"
grep -qx 'left out for their size: 0' "$T/ivy" || red "resident: a file is counted as left out for its size: $(grep '^left out' "$T/ivy")"
note_is ivy "carried big_research.md" "$T/big" || red "resident: the vault does not hold the big text whole"
rm -r "$T/new.ivy/.oneiron"; holds "$T/new.ivy" "$SEAT" CHARTER.md big_research.md memory/quay.md
resident ivy ivy.2 && grep -qx 'carried before: 3' "$T/ivy.2" && [ -z "$(carried "$T/ivy.2")" ] || red "resident: run again, it carried something twice: $(last "$T/ivy.2" 3)"
same "resident: the names at a run again" "$(names "$T/ivy")" "$(names "$T/ivy.2")"
CEILING="not carried: \"big_research.md\" $(over)
not carried: \"late.txt\" $(over $((SIZE + 1)))"
resident reed reed M3_MAX_FILE_BYTES=$MOST || red "resident: under a ceiling it did not move in: $(last "$T/reed" 3)"
same "resident: the names under a ceiling" "$STAY"$'\n'"$CEILING" "$(names "$T/reed")"
same "resident: what is carried under a ceiling" "$SMALL" "$(carried "$T/reed")"
grep -qx 'left out for their size: 2, each named above with the ceiling it is over' "$T/reed" || red "resident: two files over the ceiling are not counted: $(grep '^left out' "$T/reed")"
rm -r "$T/new.reed/.oneiron"; holds "$T/new.reed" "$SEAT" CHARTER.md memory/quay.md
echo "resident: green (the text of $SIZE bytes one note, whole, and in the new seat's folder; every file that stays out named with its cause, at a run again too; under M3_MAX_FILE_BYTES=$MOST the big text named with it, in neither place)"

# ---- vault: the ceiling the vault's holder set
echo "$MOST" > "$FA/bin/max_bytes"
resident fern fern || red "vault: it did not move in: $(last "$T/fern" 3)"
same "vault: the names" "$STAY"$'\n'"$LATE"$'\n'"not carried: \"big_research.md\" over the vault's own ceiling on a note (the note has $SIZE bytes; notes.note.max_bytes in force is $MOST)" "$(names "$T/fern")"
same "vault: what is carried" "$SMALL" "$(carried "$T/fern")"
grep -qx 'left out for their size: 1, each named above with the ceiling it is over' "$T/fern" || red "vault: the file over the vault's ceiling is not counted: $(grep '^left out' "$T/fern")"
rm "$FA/bin/max_bytes"
resident fern fern.2 || red "vault: with the ceiling gone it did not move in: $(last "$T/fern.2" 3)"
same "vault: what is carried once the ceiling is gone" "document big_research.md" "$(carried "$T/fern.2")"
note_is fern "carried big_research.md" "$T/big" || red "vault: the vault does not hold the big text whole once its ceiling is gone"
echo 40 > "$FA/bin/max_bytes"
resident moss moss && red "vault: a resident moved in without its standing words"
last "$T/moss" | grep -qF "resident move-in red: not carried: charter: CHARTER.md, carried in at the move (over the vault's own ceiling on a note (" || red "vault: standing words over the ceiling are not named: $(last "$T/moss")"
rm "$FA/bin/max_bytes"
echo "vault: green (a file over notes.note.max_bytes named with the vault's own words and the rest carried; whole in the vault at the run after the ceiling is gone; standing words over it: red by name)"

# ---- company
# turns_are <name> <path> <file>: the turns posted for that path, their pieces joined, are the file, byte for byte
turns_are() {
  python3 -I - "$STORE" "$FA/lead-$1.made" "$2" "$3" <<'PY'
import json, sys
store, made, path, file = sys.argv[1:]
ids = [l[len("carried="):].split(" ", 1)[0] for l in open(made, encoding="utf-8") if l.startswith("carried=") and f" {path}:" in l]
said = {t["turn"]: t["text"].split("\n\n", 1)[1] for t in map(json.loads, open(store, encoding="utf-8")) if "turn" in t}
sys.exit("".join(said[i] for i in ids).encode() != open(file, "rb").read())
PY
}
company() { typed "${@:3}" bash tools/m3/move_company_in.sh "$1" "$CO" > "$T/$2"; }
company foundry foundry || red "company: it did not move in: $(last "$T/foundry" 3)"
same "company: the names" "" "$(names "$T/foundry")"
note_is foundry "handover: HANDOVER.md, carried in at the move" "$T/big" && grep -q "^the handover HANDOVER.md: carried in as the lead's first note " "$T/foundry" || red "company: the big handover is not the lead's note, whole: $(last "$T/foundry" 3)"
note_is foundry "project ledger: code/ledger/PLAN.md, carried in at the move" "$T/big" || red "company: the big plan of a project is not the lead's note, whole"
turns_are foundry turns/R-1/FETCH-ANSWER.md "$T/big" || red "company: the big answer of a turn is not in the room, whole"
{ printf 'the request file turns/R-2/JOBS.json, still open at the move:\n\n'; cat "$T/big"; } > "$T/request"
note_is foundry "request job: turns/R-2/JOBS.json, still open, carried in at the move" "$T/request" || red "company: the big request still open is not the lead's note, whole"
company bellows bellows M3_MAX_FILE_BYTES=$MOST || red "company: under a ceiling it did not move in: $(last "$T/bellows" 3)"
BIGS=$(printf "not carried: \"%s\" $(over)\n" HANDOVER.md code/ledger/PLAN.md turns/R-1/FETCH-ANSWER.md turns/R-2/JOBS.json)
same "company: the names under a ceiling" "$BIGS" "$(names "$T/bellows")"
grep -q "^the handover: none carried in (over the ceiling, named above): the lead's first note " "$T/bellows" || red "company: it does not say why no handover came in: $(grep '^the handover' "$T/bellows")"
printf 'No handover was carried in from the top of the folder.\nnot carried: "HANDOVER.md" %s\nThe move read: CHARTER.md, loop.log.\n' "$(over)" > "$T/none"
note_is bellows "no handover: none found at the move" "$T/none" || red "company: the lead's note does not say which handover stayed out and why"
company bellows bellows.2 && note_is bellows "handover: HANDOVER.md, carried in at the move" "$T/big" || red "company: with the ceiling gone the handover did not go in: $(last "$T/bellows.2" 3)"
company bellows bellows.3 M3_MAX_FILE_BYTES=$MOST && grep -q "^the handover HANDOVER.md: already carried in as the lead's note " "$T/bellows.3" || red "company: a handover carried before is held to a ceiling: $(last "$T/bellows.3" 3)"
echo "$MOST" > "$FA/bin/max_bytes"
company forge forge && red "company: a project's plan over the vault's own ceiling was let go"
last "$T/forge" | grep -qF "company move-in red: code/ledger/PLAN.md of forge was not carried in as a note: refused (notes.too_long): the note has $SIZE bytes" || red "company: a file over the vault's own ceiling is not named: $(last "$T/forge")"
rm "$FA/bin/max_bytes"
echo "company: green (a handover, a project's plan, an open request and a turn's answer of $SIZE bytes each in the vault whole; under the ceiling each named with it, and the lead's note says which handover stayed out and why)"

# ---- held back: what a ceiling kept out of a company's move is neither carried already nor missing from its folder
# held <name> <out> [<variable>=<value>]: company, for the folder of that name in $T/held
held() { local CO=$T/held/$1; company "$@"; }
# handovers <name>: each handover= line of the record, its file and the title of the note it names
handovers() {
  python3 -I - "$STORE" "$FA/lead-$1.made" <<'PY'
import json, sys
store, made = sys.argv[1:]
titles = {n["note"]: n.get("title") for n in map(json.loads, open(store, encoding="utf-8")) if "note" in n}
for line in open(made, encoding="utf-8"):
    if line.startswith("handover="):
        note, file = line[len("handover="):].rstrip("\n").split(" ", 1)
        print(f"{file} is the note {titles.get(note)}")
PY
}
stands() { cat "$STORE" "$FA/lead-$1.made" | sha256sum; }
phone() { grep "^the owner's phone: " "$1"; }
mkdir -p "$T/held/slate" "$T/held/tin/bus" "$T/held/zinc/bus/answers" "$T/held/iron"
cp "$T/big" "$T/held/slate/HANDOVER.md"; printf 'The roof is half slated.\n' > "$T/held/slate/STATE.md"
held slate slate M3_MAX_FILE_BYTES=$MOST || red "held back: under a ceiling it did not move in: $(last "$T/slate" 3)"
same "held back: the names under a ceiling" "not carried: \"HANDOVER.md\" $(over)" "$(names "$T/slate")"
note_is slate "handover: STATE.md, carried in at the move" "$T/held/slate/STATE.md" && grep -q "^the handover STATE.md: carried in as the lead's first note " "$T/slate" \
  || red "held back: STATE.md did not go in for the handover over the ceiling: $(grep '^the handover' "$T/slate")"
held slate slate.2 || red "held back: with the ceiling gone it did not move in: $(last "$T/slate.2" 3)"
note_is slate "handover: HANDOVER.md, carried in at the move" "$T/big" && grep -q "^the handover HANDOVER.md: carried in as the lead's first note " "$T/slate.2" \
  || red "held back: with the ceiling gone the vault does not hold HANDOVER.md whole: $(grep '^the handover' "$T/slate.2")"
same "held back: the names once the ceiling is gone" "" "$(names "$T/slate.2")"
same "held back: the handovers in the record" "$(printf '%s is the note handover: %s, carried in at the move\n' STATE.md STATE.md HANDOVER.md HANDOVER.md)" "$(handovers slate)"
WAS=$(stands slate) NOTE=$(sed -n 's/^handover=\([^ ]*\) HANDOVER\.md$/\1/p' "$FA/lead-slate.made")
for most in "" "$MOST"; do
  held slate slate.3 M3_MAX_FILE_BYTES="$most" && [ "$(stands slate)" = "$WAS" ] && [ -z "$(names "$T/slate.3")" ] && grep -qxF "the handover HANDOVER.md: already carried in as the lead's note $NOTE" "$T/slate.3" \
    || red "held back: a third run with M3_MAX_FILE_BYTES='$most' added something, or does not name HANDOVER.md's own note: $(last "$T/slate.3" 3)"
done
# asks <name> <its phone's line, to the first ;, while it has no ASK-THE-OWNER.md>: that line; then the big text as its asks
asks() {
  held "$1" "$1" M3_MAX_FILE_BYTES=$MOST || red "held back: with no ASK-THE-OWNER.md $1 did not move in: $(last "$T/$1" 3)"
  same "held back: the owner's phone of $1 with no ASK-THE-OWNER.md" "$2" "$(phone "$T/$1" | cut -d';' -f1)"
  cp "$T/big" "$T/held/$1/ASK-THE-OWNER.md"
  held "$1" "$1.2" M3_MAX_FILE_BYTES=$MOST || red "held back: with its asks over a ceiling $1 did not move in: $(last "$T/$1.2" 3)"
  same "held back: the names of $1 under a ceiling" "not carried: \"ASK-THE-OWNER.md\" $(over)" "$(names "$T/$1.2")"
  same "held back: the owner's phone of $1 under a ceiling" "the owner's phone: ASK-THE-OWNER.md was not carried so its asks remain open: it is over the ceiling, named above" "$(phone "$T/$1.2")"
  ! grep -q "nothing open" "$T/$1.2" && ! grep -q " ASK-THE-OWNER.md:" "$FA/lead-$1.made" || red "held back: the asks of $1 are over the ceiling, and it says that nothing is open, or that they were carried"
}
asks tin "the owner's phone: nothing open: no ASK-THE-OWNER.md, and bus/ holds nothing"
asks zinc "the owner's phone: nothing open: no ASK-THE-OWNER.md, and bus/ holds answers alone"
asks iron ""
held zinc zinc.3 && turns_are zinc ASK-THE-OWNER.md "$T/big" || red "held back: with the ceiling gone the asks are not in the room, whole: $(last "$T/zinc.3" 3)"
same "held back: the owner's phone once the asks are carried" "" "$(phone "$T/zinc.3")"
held zinc zinc.4 M3_MAX_FILE_BYTES=$MOST || red "held back: under a ceiling, its asks carried before, it did not move in: $(last "$T/zinc.4" 3)"
same "held back: the owner's phone under a ceiling, the asks carried before" "" "$(phone "$T/zinc.4")"
echo "held back: green (a HANDOVER.md of $SIZE bytes the ceiling kept out goes in whole at the run after it is gone, though STATE.md went in for it, and once; an ASK-THE-OWNER.md it kept out is named and its asks said to remain open, bus/ empty, holding answers alone or not there; nothing open is said where there is no such file)"

# ---- all: the copy of every company
COPIED="CHARTER.md loop.log turns/R-1/FETCH.json" WHOLE="big_research.md HANDOVER.md code/ledger/PLAN.md turns/R-1/FETCH-ANSWER.md turns/R-2/JOBS.json bus/ask.md"
OUTSIDE='not carried: ".env" private boundary
not carried: "blob.bin" binary (NUL)
not carried: "latin.txt" non-UTF-8
not carried: "link.md" symlink'
OVERS=$(printf "not carried: \"%s\" $(over)\n" $WHOLE; echo "not carried: \"late.txt\" $(over $((SIZE + 1)))")
bash "$M3/move_in_all.sh" --copy-to "$T/copies" "$T/house/companies" > "$T/all" 2>&1 || red "all: the companies did not copy: $(last "$T/all")"
same "all: the names" "$OUTSIDE"$'\n'"$LATE" "$(sed -n 's/^company 1: //p' "$T/all")"
[ "$(grep -c . "$T/all")" = 6 ] && grep -q '^move-in all: copied 2 companies ' "$T/all" || red "all: a line more or less than the five names and the last: $(last "$T/all" 3)"
holds "$T/copies/1" "$CO" $COPIED $WHOLE; holds "$T/copies/2" "$T/house/companies/loom" CHARTER.md
[ -d "$T/copies/1/bus/answers" ] && [ "$(cat "$T/copies/1.nested")" = 1 ] || red "all: the names of the company's folders, or the count of its projects' files, did not go in"
M3_MAX_FILE_BYTES=$MOST bash "$M3/move_in_all.sh" --copy-to "$T/copies.under" "$T/house/companies" > "$T/all.under" 2>&1 || red "all: under a ceiling the companies did not copy: $(last "$T/all.under")"
same "all: the names under a ceiling" "$OUTSIDE"$'\n'"$OVERS" "$(sed -n 's/^company 1: //p' "$T/all.under")"
holds "$T/copies.under/1" "$CO" $COPIED
bash "$M3/move_in_all.sh" --copy-to "$T/fixture" > "$T/all.fixture" 2>&1 || red "all: its fixture did not copy: $(last "$T/all.fixture")"
same "all: the names in its fixture" 'company 9: not carried: "weights.bin" binary (NUL)' "$(grep 'not carried: ' "$T/all.fixture")"
rm "$T/copies/1.left"
M1_PROGRAM=/bin/true bash "$M3/move_in_all.sh" --copied "$T/copies" > "$T/all.old" 2>&1 && red "all: a copy that does not say what it leaves out was rehearsed"
grep -q '^move-in all: red, the copy of company 1 does not say what it leaves out' "$T/all.old" || red "all: a copy that does not say what it leaves out was not refused by name: $(last "$T/all.old")"
echo "all: green (six files of $SIZE bytes in the copy, byte for byte; what stays out named by company, file and cause; weights.bin named in the fixture; under the ceiling each file over it named)"

# ---- rehearsals: each one's copy step, as its file has it
first() { head -c 300 "$@" 2> /dev/null | tr '\n\t' '  '; }
# rehearse <case> <first line> <last line> <what runs it> <folder>: the lines of the file between the two, run for the folder;
# <case>/copy is the copy it made, <case>/said what it printed
rehearse() {
  local step; step=$(sed -n "/$3/,/$4/p" "$M3/$2"); [ "$(wc -l <<< "$step")" -gt 5 ] || red "rehearsals: $2 has no copy step from /$3/ to /$4/"
  mkdir "$T/$1" && ( C=$T/$1/copy T=$T/$1 SRC=$6 here=$M3 RES_KIT=$KIT; eval "$step" && eval "$5" ) > "$T/$1/said" 2>&1 || red "rehearsals: the copy step of $2 failed: $(last "$T/$1/said")"
}
of_company() { rehearse "$1" move_in_rehearsal.sh '^mkdir -p "$C" \&\& : > "$T\/left"' '^cat "$T\/left"$' : "$CO"; }
of_resident() { rehearse "$1" resident_rehearsal.sh '^copy_in() {' '^}' 'copy_in "$SRC" "$C"' "$SEAT"; }
of_company co; same "rehearsals: the names of the company's" "$OUTSIDE"$'\n'"$LATE" "$(cat "$T/co/said")"; holds "$T/co/copy" "$CO" $COPIED $WHOLE
of_resident re
UNREAD=$(grep -E '"(blob.bin|latin.txt|link.md)"' <<< "$STAY")
same "rehearsals: the names of the resident's" "$UNREAD"$'\n'"$LATE" "$(cat "$T/re/said")"
holds "$T/re/copy" "$SEAT" .env CHARTER.md big_research.md memory/quay.md memory/scan.png
export M3_MAX_FILE_BYTES=$MOST
of_company co.under; same "rehearsals: the names of the company's under a ceiling" "$OUTSIDE"$'\n'"$OVERS" "$(cat "$T/co.under/said")"; holds "$T/co.under/copy" "$CO" $COPIED
of_resident re.under; same "rehearsals: the names of the resident's under a ceiling" "$UNREAD"$'\n'"$CEILING" "$(cat "$T/re.under/said")"
holds "$T/re.under/copy" "$SEAT" .env CHARTER.md memory/quay.md memory/scan.png
unset M3_MAX_FILE_BYTES
echo "rehearsals: green (the copy steps of both rehearsals: the same names and bytes, with a ceiling and without)"

# ---- no cap: folders_from_page of move_resident_in.sh still says "at most 1 MiB a file" of a memory folder (its own row's text)
grep -nE -e '-size |1025k|1048576|1 *<< *20' "$KIT"/*.sh "$KIT/letters.py" "$M3"/move_resident_in.sh "$M3"/move_company_in.sh "$M3"/move_in_all.sh "$M3"/move_in_rehearsal.sh "$M3"/resident_rehearsal.sh > "$T/caps" \
  && red "no cap: a size is still written into a move: $(last "$T/caps" 3)"
echo "no cap: green (no size is written into the moves' and rehearsals' files)"
echo "no silent drop: green: a resident's and a company's files of $SIZE bytes go in whole by default, every file that stays out is named with its cause, and only a ceiling someone set keeps one out for its size"
