#!/usr/bin/env bash
# resident_way_back.sh: THE RESIDENT'S ONE COMMAND RUNS AS TYPED AGAINST A STANDING VAULT, AND ITS WAY BACK CARRIES OUT WHAT
# THE NEW SEAT WROTE (row m3-resident-way-back-runs-as-typed; the owner's line 4, the continuity of the house's people;
# q138 (2) and (4) of m3-resident-move-command-and-way-back).
# M3 piece: 5
# Its OWN standing vault, made as the lane's checks make one (tools/m2/trial.sh start with M2_VAULT=resident-way-back:
# its own data folder and units on A and on B; never the lane's vault, the trial vault or the house's), with the packs
# notes, talk and tasks; taken down on both machines at the end (--keep leaves it standing). Every folder is a FIXTURE
# of this check (no real seat's folder is read); no lead, seat or model is started: the new seat's harness is a stub that
# runs the printed start line and calls the door with the seat's kit. In order:
#   keeper    a first fixture resident moves in by the command line (tools/m3/move_resident_in.sh, M2_VAULT naming the
#             check's vault, --memory and --into); it writes a held note and keeps a turn (another holder);
#   as typed  the ONE command keeper's move printed is read from its output and run as that line, by bash from this
#             tree's root, with no M2_VAULT of the check's in its environment: each <...> place-holder and the --memory
#             path are swapped for the second fixture's (newcomer: an old seat's folder whose page names its memory
#             folder, a new seat's folder), and nothing else of the line changes; green when its last lines are the move's
#             green line and the one command again, and the way back's lines name tools/m3/move_resident_back.sh;
#   inside    the new seat works by the start line the move printed: three turns (two kept by hook end, one left open),
#             notes of kinds decision, result and plan with tags, and an open task, each by its own key; the Owner writes
#             a held note at newcomer's place and a turn in its room (another holder's words);
#   refused   the way back with an --out that is the old seat's folder, lies in it, holds it, or is the memory folder:
#             each refused by name (resident.out_the_old_seat), nothing written;
#   way back  the way back's command as the move's way-back line prints it, run as typed (its place-holders swapped):
#             its files hold every note (kind, tags, text) and every turn the new seat wrote and its open task, and no
#             word of another holder nor a note the move carried in; it prints the old seat's start line and where the
#             words lie; run again it writes no file;
#   old seat  the old seat's folder and its memory folder hold the same names, bytes and modes after every act as before
#             the move (held as tools/m3/resident_rehearsal.sh holds them).
# One line an act, then the last line: "resident way back: green (...)" or "resident way back: red, <why>"; with no
# second machine (M1_HOST_B, else m1.env): "resident way back: not measured (no second machine)". Exit 0, 1, 2.
#   [M1_HOST_B=<ssh name>] bash tools/m3/resident_way_back.sh [--keep]
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
M2=$ROOT/tools/m2
# shellcheck source=../m2/attach.sh
. "$M2/attach.sh"
KEEP=no
case "$#:${1:-}" in 0:) ;; 1:--keep) KEEP=yes ;; *) sed -n '2,${/^#/!q;p}' "$0"; exit 2 ;; esac
exec < /dev/null
m1_config
VAULT=resident-way-back
export M2_VAULT=$VAULT M2_VAULT_SAYS="The vault of the check resident_way_back"
export M1_COMMIT=${M1_COMMIT:-$(git -C "$ROOT" rev-parse --short=10 HEAD 2>/dev/null || echo resident-way-back)}
UNIT=oneiron-$VAULT
REL=.local/share/oneiron/$VAULT
T=$(mktemp -d /tmp/resident-way-back.XXXXXX)
WHY=""
on_side() { if [ "$1" = a ]; then bash -c "$2"; else "${M1_SSH[@]}" "$M1_HOST_B" "$2"; fi; }
down() {
  local side
  for side in a b; do
    [ "$side" = a ] || [ -n "$M1_HOST_B" ] || continue
    on_side "$side" "for u in $UNIT-path $UNIT; do systemctl --user disable --now \$u; systemctl --user stop \$u; systemctl --user reset-failed \$u; done >/dev/null 2>&1; rm -f \$HOME/.config/systemd/user/$UNIT.service \$HOME/.config/systemd/user/$UNIT-path.service; systemctl --user daemon-reload; rm -rf \$HOME/$REL \$HOME/$REL.seats \$HOME/$REL.lock" > /dev/null 2>&1
  done
}
cleanup() { [ "$KEEP" = yes ] || down; [ "$KEEP" = yes ] || rm -rf "$T"; }
trap cleanup EXIT
red() { echo "resident way back: red, $1"; exit 1; }
[ -n "$M1_HOST_B" ] || { echo "resident way back: not measured (no second machine: M1_HOST_B is not set, nor in $M1_CONF_FILE)"; exit 1; }
W=$(python3 -I -c 'import random, string; print("".join(random.choice(string.ascii_lowercase) for _ in range(9)))')
rec() { sed -n "s/^$2=//p" "$FA/lead-$1.made" | head -1; }
note_json() { python3 -I -c 'import json, sys; print(json.dumps({"kind": sys.argv[1], "title": sys.argv[2], "text": sys.argv[3], "tags": [t for t in sys.argv[4].split(",") if t], "about": [],
  "overrides": {"extraction": None, "level": "writer_only", "retention": None, "archive_after_days": None}, "source": "Observed", "written_from": [], "origin": None}))' "$@"; }
# the old seat held as resident_rehearsal.sh holds it: one line an entry of the old seat's folder and its memory folder
cat > "$T/seat_sums.py" <<'PY'
import hashlib, os, stat, sys
sys.stdout.reconfigure(errors="surrogateescape")
for i, top in enumerate(sys.argv[1:]):
    if not top or not os.path.isdir(top): continue
    def line(p, rel):
        st = os.lstat(p)
        h = ("link " + os.readlink(p)) if stat.S_ISLNK(st.st_mode) else "dir" if stat.S_ISDIR(st.st_mode) \
            else hashlib.sha256(open(p, "rb").read()).hexdigest() if stat.S_ISREG(st.st_mode) else "other"
        print(f"{i}\t{oct(stat.S_IMODE(st.st_mode))}\t{stat.S_IFMT(st.st_mode)}\t{h}\t{rel}")
    line(top, ".")
    for d, dirs, files in os.walk(top):
        dirs.sort()
        for n in sorted(dirs + files): line(os.path.join(d, n), os.path.relpath(os.path.join(d, n), top))
PY
OLD=$T/old; MEM=$T/old-memory; NEW=$T/new
held() { python3 -I "$T/seat_sums.py" "$OLD" "$MEM" > "$T/old.now" 2> "$T/old.now.err" && cmp -s "$T/old.before" "$T/old.now" \
  || red "the old seat is not unchanged $1: $(diff "$T/old.before" "$T/old.now" | grep -c '^[<>]') entries differ $(first "$T/old.now.err")"; }

# ---- the check's own standing vault, made as the lane's checks make one
home=$("${M1_SSH[@]}" "$M1_HOST_B" 'echo $HOME' 2> "$T/ssh.err") && [ -n "$home" ] || red "ssh to the second machine failed: $(first "$T/ssh.err")"
down
bash "$M2/trial.sh" start > "$T/start.out" 2>&1
grep -q '^trial vault green: made now' "$T/start.out" || red "the starter did not make the check's vault: $(grep -m1 '^trial vault' "$T/start.out" | cut -c1-300)"
trial_vault || red "$WHY"
for p in notes talk tasks; do
  ask "\`install $p\` at A's door" "$T/install.$p" oa install "$p" || red "$WHY"
  sleep "${M1_TURN_SECS:-2}"
done
echo "vault: the check's own standing vault $VAULT made on A and B (units $UNIT), the packs notes, talk and tasks installed"

# ---- keeper: a first fixture resident moves in by the command line; another holder's held note and kept turn
mkdir -p "$T/keeper-old/memory" "$T/keeper-memory"
printf '# Brief of keeper\n\nmemory folder: %s\n' "$T/keeper-memory" > "$T/keeper-old/BRIEF.md"
printf 'Handover of keeper: the %slantern ledger is balanced.\n' "$W" > "$T/keeper-old/HANDOVER.md"
printf -- '---\nname: lantern oil\ntype: project\n---\nThe %slantern oil is bought in spring.\n' "$W" > "$T/keeper-memory/project_oil.md"
( cd "$ROOT" && bash tools/m3/move_resident_in.sh --harness claude-code --memory "$T/keeper-memory" --into "$T/keeper-new" keeper "$T/keeper-old" ) > "$T/move.keeper" 2>&1 \
  || red "keeper did not move in by the command line: $(grep '^resident move-in' "$T/move.keeper" | cut -c1-300)"
KA_K=$FA/lead-keeper
as_k() { ( cd "$T/keeper-new" && env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$SEAT_A" ONEIRON_AS="$KA_K" ONEIRON_PLACE="$(rec keeper place)" ONEIRON_ROOM="$(rec keeper room)" ONEIRON_SESSION=keeper-s1 timeout 60 "$PA" "$@" ); }
as_k hook start --session keeper-s1 --query "the ${W}lantern ledger" > "$T/k.start" 2> "$T/k.start.err" || red "keeper's hook start: $(first "$T/k.start.err")"
as_k call notes.create --place "$(rec keeper place)" "$(note_json decision "keeper's held decision" "KEEPERWORD${W}: the lantern ledger closes monthly." "")" > "$T/k.note" 2> "$T/k.note.err" \
  && [ "$(jget "$T/k.note" answer)" = done ] || red "keeper's held decision: $(first "$T/k.note.err" "$T/k.note")"
printf 'asked: KEEPERWORD%s the ledger\ndone and said: keeper balanced it\n' "$W" | as_k hook end --session keeper-s1 > "$T/k.end" 2> "$T/k.end.err"
grep -q '^kept turn ' "$T/k.end" || red "keeper's hook end kept no turn: $(first "$T/k.end" "$T/k.end.err")"
echo "keeper: moved in by the command line (M2_VAULT=$VAULT), a held decision and a kept turn of its own"

# ---- as typed: the one command keeper's move printed, run as that line with the fixture's paths
mkdir -p "$OLD/memory" "$MEM"
printf '# Brief of newcomer\n\nThe seat that keeps the harbour tables.\n\nmemory folder: %s\n' "$MEM" > "$OLD/BRIEF.md"
printf 'Handover of newcomer: CARRIEDWORD%s the north quay tables are done; next the south quay.\n' "$W" > "$OLD/HANDOVER.md"
printf -- '---\nname: tides\ntype: project\n---\nCARRIEDWORD%s the tide tables come from the port office.\n' "$W" > "$MEM/project_tides.md"
printf 'a working file of the old seat\n' > "$OLD/memory/notes.txt"; chmod 640 "$OLD/memory/notes.txt"
python3 -I "$T/seat_sums.py" "$OLD" "$MEM" > "$T/old.before" || red "the old seat could not be summed"
python3 -I - "$T/move.keeper" "$T/keeper-memory" "$VAULT" "$NEW" "$OLD" "$MEM" > "$T/typed" 2> "$T/typed.err" <<'PY' || red "the printed command could not be taken as typed: $(first "$T/typed.err")"
import re, shlex, sys
out, kmem, vault, new, old, mem = sys.argv[1:]
ls = open(out, encoding="utf-8").read().rstrip("\n").split("\n")
at = [i for i, l in enumerate(ls) if l.startswith("the one command of the real move, as a hand types it (")]
if not at or at[-1] + 1 >= len(ls): sys.exit("keeper's move printed no one command")
printed = ls[at[-1] + 1]
swap = {"<the standing vault>": vault, "<claude-code|antigravity|codex|grok>": "claude-code", "<the new seat's folder, outside the old one>": new,
        "<the resident's name>": "newcomer", "<the old seat's folder>": old}
line = printed
for k, v in swap.items():
    if k not in line: sys.exit(f"the printed command holds no place-holder {k}")
    line = line.replace(k, shlex.quote(v))
qk = shlex.quote(kmem) if shlex.quote(kmem) in line else kmem
if f"--memory {qk}" not in line: sys.exit("the printed command gives not the page's memory folder by --memory")
line = line.replace(f"--memory {qk}", f"--memory {shlex.quote(mem)}")
if re.search(r"<[^<>]+>", line): sys.exit("a place-holder is left in the line")
# nothing but the place-holders and the --memory path changed: token for token
a, b = re.findall(r"(?:<[^>]*>|\S)+", printed), shlex.split(line)
if len(a) != len(b): sys.exit(f"the line typed has {len(b)} words, the printed {len(a)}")
for x, y in zip(a, b):
    if x != y and x not in swap and x not in (kmem, shlex.quote(kmem)) and not x.startswith("M2_VAULT=<"):
        sys.exit(f"a word other than a place-holder changed: {x}")
print(printed); print(line)
PY
TYPED=$(sed -n 2p "$T/typed")
( cd "$ROOT" && env -u M2_VAULT -u M2_VAULT_SAYS bash -c "$TYPED" ) > "$T/move.newcomer" 2>&1; rc=$?
[ $rc = 0 ] || red "the printed command run as typed answered exit $rc: $(grep '^resident move-in' "$T/move.newcomer" | cut -c1-300) $(tail -n 2 "$T/move.newcomer" | cut -c1-200)"
grep -q '^resident move-in green: newcomer: ' "$T/move.newcomer" || red "the printed command run as typed printed no green line: $(first "$T/move.newcomer")"
tail -n 6 "$T/move.newcomer" | head -n 1 | grep -q '^the one command of the real move, as a hand types it (' \
  || red "the command run as typed does not end with the one command and the way back"
for f in "$T/move.keeper" "$T/move.newcomer"; do
  grep -q '^- the one act back: M2_VAULT=<the standing vault> bash tools/m3/move_resident_back.sh <' "$f" || red "the move's way-back lines do not name tools/m3/move_resident_back.sh ($(basename "$f"))"
done
held "after the move run as typed"
[ -f "$NEW/.oneiron/kit.txt" ] && [ "$(cat "$NEW/.oneiron/copied-from")" = "$OLD" ] || red "the move as typed made no new seat's folder with its kit"
P=$(rec newcomer person); PLACE=$(rec newcomer place); ROOM_N=$(rec newcomer room); KA_N=$FA/lead-newcomer
grep -qxF "old_seat=$OLD" "$FA/lead-newcomer.made" && grep -qxF "memory_folder=$MEM" "$FA/lead-newcomer.made" && grep -q '^moved_at=[0-9]' "$FA/lead-newcomer.made" \
  || red "the move kept no old seat, memory folder or moment in its record"
echo "as typed: the printed command, its place-holders and --memory path swapped and nothing else, ran by bash from the tree's root with no M2_VAULT of the check's: green ($(sed -n 's/^resident move-in green: newcomer: //p' "$T/move.newcomer" | cut -c1-60)...); its way-back lines name tools/m3/move_resident_back.sh"

# ---- inside: the new seat works by the start line the move printed (a stub harness), the Owner writes beside it
START=$(sed -n '/^the resident.s start line/{n;p;q}' "$T/move.newcomer")
[[ "$START" == "cd "*"hook start --query \"\$TASK\""* ]] || red "the move as typed printed no start line: $(first "$T/move.newcomer")"
as_n() { local s=$1; shift; ( cd "$NEW" && env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$SEAT_A" ONEIRON_AS="$KA_N" ONEIRON_PLACE="$PLACE" ONEIRON_ROOM="$ROOM_N" ONEIRON_SESSION="$s" timeout 60 "$PA" "$@" ); }
declare -A NOTE_TEXT NOTE_KIND NOTE_TAGS
mynote() {  # mynote <session> <kind> <tags> <title> <text>
  as_n "$1" call notes.create --place "$PLACE" "$(note_json "$2" "$4" "$5" "$3")" > "$T/n.out" 2> "$T/n.err" && [ "$(jget "$T/n.out" answer)" = done ] || red "the new seat's $2: $(first "$T/n.err" "$T/n.out")"
  local id; id=$(unwrap < "$T/n.out" | python3 -I -c 'import json, sys; print(json.load(sys.stdin)["note"])')
  NOTE_TEXT[$id]=$5; NOTE_KIND[$id]=$2; NOTE_TAGS[$id]=$3
}
KEPT=""
for s in 1 2 3; do
  ( env -i PATH=/usr/bin:/bin HOME="$HOME" ONEIRON_SESSION="newcomer-s$s" TASK="turn $s of the ${W}harbour tables" bash -c "$START" ) > "$T/n.start.$s" 2> "$T/n.start.$s.err" \
    || red "the start line the move printed, turn $s: $(first "$T/n.start.$s.err")"
  case $s in
    1) mynote newcomer-s1 decision "harbour,south-quay" "the south quay first" "SEATWORD${W}1: the south quay tables come before the ferry timetable."
       mynote newcomer-s1 result "harbour" "the south quay tables drawn" "SEATWORD${W}2: the south quay tables are drawn up to April." ;;
    2) mynote newcomer-s2 plan "handover,harbour" "handover of the new seat" "SEATWORD${W}3: next, the ferry timetable from the first of April."
       python3 -I -c 'import json, sys; print(json.dumps({"line": "ferry-timetable", "role": "Task", "brief": {"objective": "SEATWORD" + sys.argv[1] + "4: draw the ferry timetable", "intent": "", "limits": [], "read_first": [], "done_means": ["the timetable drawn", ""], "ask_when": []},
         "parent": None, "waits_on": [], "due": None, "type_ref": None, "assignee": None, "open_to_take": False, "watch": False, "origin": None, "written_from": []}))' "$W" > "$T/task.args"
       as_n newcomer-s2 call tasks.create --place "$PLACE" "$(cat "$T/task.args")" > "$T/task.out" 2> "$T/task.err" && [ "$(jget "$T/task.out" answer)" = done ] \
         || red "the new seat's open task: $(first "$T/task.err" "$T/task.out")"
       TASK_ID=$(jget "$T/task.out" task) ;;
    3) mynote newcomer-s3 observation "" "an open turn's observation" "SEATWORD${W}5: the gull pier counted again." ;;
  esac
  if [ $s != 3 ]; then
    printf 'asked: turn %s of the harbour tables\ndone and said: SEATWORD%s turn %s done\n' "$s" "$W" "$s" | as_n "newcomer-s$s" hook end --session "newcomer-s$s" > "$T/n.end.$s" 2> "$T/n.end.$s.err"
    grep -q '^kept turn ' "$T/n.end.$s" || red "the new seat's hook end kept no turn $s: $(first "$T/n.end.$s" "$T/n.end.$s.err")"
  fi
done
# the Owner, another holder: a held note at newcomer's place and a turn in its room
oa call notes.create --place "$PLACE" "$(note_json decision "the Owner's held decision" "OWNERWORD${W}: the Owner's own word, held to him." "")" > "$T/o.note" 2> "$T/o.note.err" \
  && [ "$(jget "$T/o.note" answer)" = done ] || red "the Owner's held note: $(first "$T/o.note.err" "$T/o.note")"
oa call talk.read.room --place "$PLACE" "{\"room\":\"$ROOM_N\",\"after\":null,\"rows\":1}" > "$T/o.room" 2> "$T/o.room.err" \
  && HEAD=$(unwrap < "$T/o.room" | python3 -I -c 'import json, sys; print(json.dumps(json.load(sys.stdin)["head"]))') || red "the Owner's read of the room: $(first "$T/o.room.err" "$T/o.room")"
oa call talk.turn.post --place "$PLACE" "{\"placing\":{\"room\":\"$ROOM_N\",\"thread\":null,\"head\":$HEAD,\"answers\":null,\"addressed\":[],\"once_for\":null,\"continues\":null,\"regenerates\":null,\"started_session\":null},\"parts\":[{\"text\":\"OWNERWORD${W}: a letter of the Owner to the seat.\",\"quote\":null}],\"end\":\"Complete\"}" > "$T/o.turn" 2> "$T/o.turn.err" \
  && [ "$(jget "$T/o.turn" answer)" = done ] || red "the Owner's turn: $(first "$T/o.turn.err" "$T/o.turn")"
# what the new seat wrote, as the Owner reads it: its turns in its room
oa call talk.read.room --place "$PLACE" "{\"room\":\"$ROOM_N\",\"after\":null,\"rows\":null}" | unwrap \
  | python3 -I -c 'import json, sys; [print(t["turn"], t["end"]) for t in json.load(sys.stdin)["turns"] if t["row"]["author"] == sys.argv[1]]' "$P" > "$T/n.turns" 2> "$T/n.turns.err"
[ "$(grep -c ' Complete$' "$T/n.turns")" = 2 ] && [ "$(grep -c . "$T/n.turns")" = 3 ] || red "the room does not hold the new seat's two kept turns and one open: $(first "$T/n.turns" "$T/n.turns.err")"
held "after the new seat's turns"
echo "inside: the new seat took three turns by the printed start line (two kept, one open), wrote ${#NOTE_TEXT[@]} notes with kinds and tags and an open task; the Owner wrote a held note and a turn beside it"

# ---- refused: an --out on the old seat
BACK_LINE=$(grep -m1 '^- the one act back: ' "$T/move.newcomer" | grep -o 'M2_VAULT=<the standing vault> bash tools/m3/move_resident_back.sh <[^>]*> --out <[^>]*>')
[ -n "$BACK_LINE" ] || red "the way-back line holds no command of the way back"
back() {  # back <out>: the way back's command as the move printed it, its place-holders swapped, run as typed
  local line
  line=$(python3 -I -c '
import re, shlex, sys
line, vault, out = sys.argv[1:]
for k, v in (("<the standing vault>", vault), ("<the resident'"'"'s name>", "newcomer"), ("<a new folder, outside the old seat>", shlex.quote(out))):
    if k not in line: sys.exit(f"no place-holder {k}")
    line = line.replace(k, v)
if re.search(r"<[^<>]+>", line): sys.exit("a place-holder is left")
print(line)' "$BACK_LINE" "$VAULT" "$1") || red "the way back's line could not be typed: $BACK_LINE"
  ( cd "$ROOT" && env -u M2_VAULT -u M2_VAULT_SAYS bash -c "$line" )
}
for o in "$OLD" "$OLD/memory/out" "$T" "$MEM" "$MEM/sub"; do
  back "$o" > "$T/refused" 2>&1 && red "the way back with --out $o was not refused"
  tail -n 1 "$T/refused" | grep -q '^resident way back red: resident.out_the_old_seat: ' || red "the way back with --out on the old seat was not refused by name: $(tail -n 1 "$T/refused")"
  [ ! -e "$OLD/memory/out" ] && [ ! -e "$MEM/sub" ] || red "the refused way back made $o"
done
held "after the refused ways back"
echo "refused: the way back with --out the old seat's folder, a folder in it, one that holds it, the memory folder and one in it: each refused by name (resident.out_the_old_seat), nothing written"

# ---- way back: the printed way back run as typed, then again
OUT=$T/back
back "$OUT" > "$T/back.1" 2>&1 || red "the way back run as typed: $(tail -n 1 "$T/back.1")"
tail -n 1 "$T/back.1" | grep -q '^resident way back green: newcomer: ' || red "the way back printed no green line: $(tail -n 1 "$T/back.1")"
grep -qxF "the carried words lie in $OUT: README.md first, then notes/, turns/ and tasks/" "$T/back.1" && grep -q "^cd $(printf %q "$OLD") && " "$T/back.1" \
  || red "the way back printed no start line of the old seat or not where the words lie: $(first "$T/back.1")"
for id in "${!NOTE_TEXT[@]}"; do
  f=$OUT/notes/${NOTE_KIND[$id]}-$id.md
  [ -f "$f" ] && grep -qxF "kind: ${NOTE_KIND[$id]}" "$f" && grep -qxF "tags: $(sed 's/,/, /g' <<< "${NOTE_TAGS[$id]}")" "$f" && grep -qF -- "${NOTE_TEXT[$id]}" "$f" \
    || red "the way back's files do not hold the new seat's note ${id:0:12} (${NOTE_KIND[$id]}) with its kind, tags and text"
done
[ "$(find "$OUT/notes" -type f | wc -l)" = "${#NOTE_TEXT[@]}" ] || red "the way back's notes/ holds $(find "$OUT/notes" -type f | wc -l) files, the new seat wrote ${#NOTE_TEXT[@]} notes since the move"
while read -r t e; do [ -f "$OUT/turns/$t.txt" ] && grep -qxF "end: $e" "$OUT/turns/$t.txt" || red "the way back's files do not hold the new seat's turn ${t:0:12} ($e)"; done < "$T/n.turns"
[ "$(find "$OUT/turns" -type f | wc -l)" = 3 ] || red "the way back's turns/ holds $(find "$OUT/turns" -type f | wc -l) files, not the new seat's three"
grep -c "SEATWORD$W" "$OUT"/turns/*.txt > /dev/null || red "the kept turns' words are not in the way back's files"
[ -f "$OUT/tasks/$TASK_ID.txt" ] && grep -qF "SEATWORD${W}4" "$OUT/tasks/$TASK_ID.txt" || red "the way back's files do not hold the new seat's open task"
! grep -rqF "OWNERWORD$W" "$OUT" || red "the way back's files hold a word of the Owner's (another holder)"
! grep -rqF "KEEPERWORD$W" "$OUT" || red "the way back's files hold a word of keeper's (another holder)"
! grep -rqF "CARRIEDWORD$W" "$OUT" || red "the way back's files hold a note the move carried in, not one the new seat wrote"
sum1=$(cd "$OUT" && find . -type f -print0 | LC_ALL=C sort -z | xargs -0 sha256sum | sha256sum)
back "$OUT" > "$T/back.2" 2>&1 || red "the way back run again: $(tail -n 1 "$T/back.2")"
tail -n 1 "$T/back.2" | grep -q '; 0 files written$' && [ "$(cd "$OUT" && find . -type f -print0 | LC_ALL=C sort -z | xargs -0 sha256sum | sha256sum)" = "$sum1" ] \
  || red "the way back run again wrote again: $(tail -n 1 "$T/back.2")"
held "after the way back and its run again"
as_n newcomer-read call notes.list --place "$PLACE" "$M2_NOTES" | unwrap | python3 -I -c 'import json, sys; print(sum(1 for n in json.load(sys.stdin) if n["writer"] == sys.argv[1]))' "$P" > "$T/after.count"
[ "$(cat "$T/after.count")" -ge $(( ${#NOTE_TEXT[@]} + 3 )) ] 2> /dev/null || red "the vault does not keep newcomer's notes after the way back (it reads $(cat "$T/after.count") of its own)"
echo "way back: the printed way back ran as typed: $(sed -n 's/^resident way back green: newcomer: //p' "$T/back.1" | sed "s|$OUT|<out>|"); every note (kind, tags, text), every turn and the open task of the new seat, no word of the Owner's, keeper's or what the move carried; run again 0 files written; the vault keeps all $(cat "$T/after.count") notes of newcomer"
echo "old seat: its folder and its memory folder hold the same names, bytes and modes after the move as typed, the turns, the refusals and both ways back"
echo "resident way back: green (the one command ran as typed against the check's own standing vault; the way back carried out ${#NOTE_TEXT[@]} notes, 3 turns and 1 open task of the new seat and none of another holder; the old seat unchanged)"
