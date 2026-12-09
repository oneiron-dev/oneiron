#!/usr/bin/env bash
# trial_census_both_counts.sh: THE TRIAL'S CENSUS HOLDS A MATCHED STEP 7 READ AS APPARATUS AND PRINTS BOTH COUNTS SIDE BY SIDE
# (row trial-census-step7-reads-both-counts; the Orchestrator's section of Wed 9 Dec 15:43, q193 RULED (a), an amendment made
# after a count was read). The check of tools/m2/trial_hole_census.py on a FIXTURE, FILES ONLY: no vault, no build, no unit,
# no host. A made program answers the Owner's three reads (vault.receipts, notes.list, talk.read.room) from the fixture's
# receipts and one note; the fixture also writes the loop's hooks.jsonl, two upgrades' run.log, a key folder with one
# upgrade-check- mark and the grades table (m2_grades, its step 7 rows). Three stretches, cut by the two upgrades:
#   stretch 1: a loop turn, an upgrade-check- mark and an ended mark of no words (a note); then SIX reads by the seat's
#     key outside its sessions (people.read, talk.read.room, notes.list, two each) 12 s to 2 s before a green step 7
#     record: VOID by the letter, APPARATUS under (a), so the stretch counts under (a) with its turn and two apparatus holes
#   stretch 2: a red step 7 record, then ONE people.read 3 s AFTER it and no record after: VOID in both
#   stretch 3: NINE pack.list_verbs, then six step 7 reads 7 s to 2 s before a green record: under (a) the six match and the
#     nine void the stretch; VOID in both
# It passes when the match rule prints N = 15 s from the widest gap 12.0 s, each stretch is as above in both counts, the
# last line holds both counts, and every stretch line and the last line name the amendment; then the same census with no
# grades still prints both counts (equal, no read matches) and its N as none.
#   bash tools/m2/trial_census_both_counts.sh
# The census's lines, then "passed: ..." and "trial census both counts: green", or "trial census both counts: red, <first
# unexpected line>"; exit 0 green, 1 red, 2 usage.
set -uo pipefail
[ $# -eq 0 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
HERE=$(cd "$(dirname "$0")" && pwd)
T=$(mktemp -d "${TMPDIR:-/tmp}/trial-census-both.XXXXXX")
trap 'rm -rf "$T"' EXIT
red() { echo "trial census both counts: red, $1"; exit 1; }

python3 -I - "$T" <<'PY' || red "the fixture was not made"
import datetime, json, os, sqlite3, sys
T = sys.argv[1]
B = datetime.datetime(2026, 12, 1, 10, 0, 0).timestamp()
SEAT, PLACE, ROOM = "01" + "5e" * 32, "01" + "91" * 32, "01" + "a0" * 32
def local(t): return datetime.datetime.fromtimestamp(t).strftime("%Y-%m-%d %H:%M:%S")
receipts, n = [], 0
def read(t, verb, actor=SEAT):
    global n
    n += 1
    receipts.append({"call": f"call-{n:04d}", "at": int(t * 1000), "actor": {"kind": "Person", "id": actor}, "verb": verb, "did": "read", "outer": None})
R1, R2, R3 = B + 1800, B + 3600 + 1800, B + 7200 + 1080 + 2
for i, verb in enumerate(["people.read", "talk.read.room", "notes.list"] * 2):   # stretch 1: step 7's six, 12 s to 2 s before R1
    read(R1 - 12 + 2 * i, verb)
read(R2 + 3, "people.read")                                                       # stretch 2: one read after a red record
for i in range(9):                                                                # stretch 3: nine pack.list_verbs ...
    read(B + 7200 + 600 + 60 * i, "pack.list_verbs")
for i, verb in enumerate(["people.read", "talk.read.room", "notes.list"] * 2):   # ... and step 7's six before R3
    read(R3 - 7 + i, verb)
nowords = f"hook-start-cbf29ce484222325-4242-{int(B + 1500) * 10**9}"                  # stretch 1: an ended mark of no words
notes = [{"note": "01" + "ee" * 32, "title": f"a start mark of this seat ended with no turn: {nowords}", "tags": ["start-mark-ended"], "written": int((B + 1600) * 1000)}]
json.dump({"receipts": receipts, "notes": notes}, open(os.path.join(T, "fixture.json"), "w"))
db = sqlite3.connect(os.path.join(T, "grades.sqlite"))
db.execute("CREATE TABLE m2_grades (seq INTEGER PRIMARY KEY AUTOINCREMENT, run INTEGER NOT NULL, at REAL NOT NULL, tree TEXT, commit_sha TEXT, step INTEGER, green INTEGER, text TEXT)")
for run, (at, green) in enumerate([(R1, 1), (R2, 0), (R3, 1)], 1):
    for step in range(1, 8):
        db.execute("INSERT INTO m2_grades (run, at, tree, commit_sha, step, green, text) VALUES (?, ?, 'rebuild', ?, ?, ?, ?)",
                   (run, at - (7 - step) * 600, f"{run}" * 10, step, green, f"step {step} {'green' if green else 'red'}: made"))
db.commit(); db.close()
with open(os.path.join(T, "hooks.jsonl"), "w") as f:
    for k, (a, b) in enumerate([(B + 600, B + 900), (B + 3600 + 2400, B + 3600 + 2700), (B + 7200 + 2400, B + 7200 + 2700)]):
        s = f"ja-ocr-turn-{datetime.datetime.fromtimestamp(a).strftime('%Y%m%d-%H%M%S')}-{'abc'[k] * 6}"
        f.write(json.dumps({"at": local(a), "hook": "start", "rc": 0, "seconds": 0.0, "stdout": "", "session": s, "turn": s[12:27], "began": local(a)}) + "\n")
        f.write(json.dumps({"at": local(b), "hook": "end", "rc": 0, "seconds": 0.0, "stdout": f"kept turn 01{'abc'[k] * 64}", "session": s, "turn": s[12:27], "began": local(a)}) + "\n")
for k, u in enumerate([B + 3600, B + 7200]):
    d = os.path.join(T, "upgrades", f"20261201-0{k}0000-check")
    os.makedirs(d)
    with open(os.path.join(d, "run.log"), "w") as f:
        f.write(f"{local(u - 30)} ja-ocr-trial before census: made (0 s); places 2\n{local(u)} ja-ocr-trial UPGRADED from 0000000000 to 1111111111: green\n{local(u + 20)} locked timing: final checks 20 s\n")
os.makedirs(os.path.join(T, "keys", "sessions-open"))
mark = "upgrade-check-1111111111-" + datetime.datetime.fromtimestamp(B + 1200, datetime.timezone.utc).strftime("%Y%m%dT%H%M%S")
open(os.path.join(T, "keys", "sessions-open", "a1b2c3d4e5f6"), "w").write(mark + "\n")
with open(os.path.join(T, "oneiron"), "w") as f:
    f.write("#!/usr/bin/env python3\n" + r'''
import json, os, sys
here = os.path.dirname(os.path.abspath(__file__))
verb, args = sys.argv[2], json.loads(sys.argv[-1])
if sys.argv[1] != "call": sys.exit(2)
if verb == "vault.receipts":
    rs = [r for r in json.load(open(os.path.join(here, "fixture.json")))["receipts"] if args["from"] <= r["at"] <= args["to"]]
    out = {"receipts": rs, "next": None}
elif verb == "notes.list":
    out = json.load(open(os.path.join(here, "fixture.json")))["notes"]
elif verb == "talk.read.room":
    out = {"turns": [], "next_after": None}
else:
    print(json.dumps({"answer": "refused", "why": "the fixture answers only the Owner's three reads"})); sys.exit(1)
print(json.dumps({"answer": "done", "output": out}))
''')
os.chmod(os.path.join(T, "oneiron"), 0o755)
print(json.dumps({"from": local(B), "to": local(B + 3 * 3600), "seat": SEAT, "place": PLACE, "room": ROOM}), file=open(os.path.join(T, "made.json"), "w"))
PY
got() { python3 -I -c 'import json, sys; print(json.load(open(sys.argv[1]))[sys.argv[2]])' "$T/made.json" "$1"; }
census() {
  python3 -I "$HERE/trial_hole_census.py" --program "$T/oneiron" --door "$T/door" --seat "$(got seat)" --place "$(got place)" \
    --room "$(got room)" --keys "$T/keys" --hooks "$T/hooks.jsonl" --upgrades "$T/upgrades" --from "$(got from)" --to "$(got to)" "$@"
}
census --grades "$T/grades.sqlite" > "$T/census.out" 2> "$T/census.err" || red "the census gave exit $?: $(head -c 300 "$T/census.err")"
cat "$T/census.out"
ee=$(printf "ee%.0s" $(seq 32))
AMEND="(a), the Orchestrator's section of Wed 9 Dec 15:43 (q193)"
WORDS="an amendment made after a count was read"
VOID1="VOID (0 acts, 6 reads by the seat's key outside its sessions, first 01 Dec 10:29:48, last 01 Dec 10:29:58: notes.list x2, people.read x2, talk.read.room x2)"
s() { grep '^stretch ' "$T/census.out" | sed -n "${1}p"; }
[ "$(grep -c '^stretch ' "$T/census.out")" = 3 ] || red "the census printed $(grep -c '^stretch ' "$T/census.out") stretches, not 3"
rule=$(grep '^match rule under (a): ' "$T/census.out")
case "$rule" in *"is APPARATUS only when a step 7 record of an M2 grade"*"stands 0 to N s after it"*"; N = 15 s: the widest gap seen over every step 7 of the trial's grades is 12.0 s (step 7 at 01 Dec 10:30:00 of rebuild 1111111111, green; 2 of 3 records with reads), rounded up to the next 5 s") ;; *) red "the match rule is not one line with N = 15 s from the widest gap 12.0 s: ${rule:0:600}" ;; esac
grep -q "^both counts: by the letter (the rule before the amendment) and under $AMEND, $WORDS; " "$T/census.out" || red "no line names the amendment and both counts"
case "$(s 1)" in "stretch 01 Dec 10:00:00 to 01 Dec 11:00:00: $VOID1; turns 1: "*"; apparatus holes 2: mark a1b2c3d4e5f6 "*"; 01${ee} (note start-mark-ended, hook-start-cbf29ce484222325-4242-"*"; by the letter: in NO total; under $AMEND: counts (0 acts, 0 reads by the seat's key outside its sessions); 6 step 7 reads matched, apparatus, 01 Dec 10:29:48 to 01 Dec 10:29:58; counted") ;; *) red "stretch 1 is not VOID by the letter and counted under (a) with its six reads matched: $(s 1 | cut -c1-900)" ;; esac
case "$(s 2)" in "stretch 01 Dec 11:00:00 to 01 Dec 12:00:00: VOID (0 acts, 1 reads by the seat's key outside its sessions, first 01 Dec 11:30:03, last 01 Dec 11:30:03: people.read x1); turns 1: "*"; by the letter: in NO total; under $AMEND: VOID (0 acts, 1 reads by the seat's key outside its sessions, first 01 Dec 11:30:03, last 01 Dec 11:30:03: people.read x1); 0 step 7 reads matched, apparatus; in NO total") ;; *) red "stretch 2 (one read after its record) is not VOID in both: $(s 2 | cut -c1-900)" ;; esac
case "$(s 3)" in "stretch 01 Dec 12:00:00 to 01 Dec 13:00:00: VOID (0 acts, 15 reads by the seat's key outside its sessions, first 01 Dec 12:10:00, last 01 Dec 12:18:00: notes.list x2, pack.list_verbs x9, people.read x2, talk.read.room x2); turns 1: "*"; by the letter: in NO total; under $AMEND: VOID (0 acts, 9 reads by the seat's key outside its sessions, first 01 Dec 12:10:00, last 01 Dec 12:18:00: pack.list_verbs x9); 6 step 7 reads matched, apparatus, 01 Dec 12:17:55 to 01 Dec 12:18:00; in NO total") ;; *) red "stretch 3 (nine pack.list_verbs, six matched reads) is not VOID in both: $(s 3 | cut -c1-900)" ;; esac
last=$(tail -1 "$T/census.out")
[ "$last" = "trial census: 3 stretches (3 VOID): 0 turns, 0 product holes, 0 apparatus holes, 0 to look at (by the letter, the rule before the amendment) | under $AMEND, $WORDS: 3 stretches (2 VOID): 1 turns, 0 product holes, 2 apparatus holes, 0 to look at (VOID stretches enter no total)" ] || red "the last line is '$last'"
# every output form holds both counts and the amendment's name: each stretch line, the last line, with grades and without
census > "$T/bare.out" 2> "$T/bare.err" || red "the census with no grades gave exit $?: $(head -c 300 "$T/bare.err")"
grep -q '^match rule under (a): .*; N: none, no step 7 record was given (--grades), so no read matches$' "$T/bare.out" || red "with no grades the match rule does not say that no read matches"
for f in "$T/census.out" "$T/bare.out"; do
  while IFS= read -r line; do
    case "$line" in "stretch "*"; by the letter: "*"; under $AMEND: "*) ;; *) red "a stretch line without both counts or the amendment's name: ${line:0:300}" ;; esac
  done < <(grep '^stretch ' "$f")
  case "$(tail -1 "$f")" in "trial census: "*" stretches ("*" (by the letter, the rule before the amendment) | under $AMEND, $WORDS: "*" stretches ("*) ;; *) red "a last line without both counts or the amendment's name: $(tail -1 "$f")" ;; esac
  [ "$(grep -c 'by the letter' "$f")" -ge "$(( $(grep -c '^stretch ' "$f") + 2 ))" ] || red "a line of $(basename "$f") gives one count only"
done
[ "$(tail -1 "$T/bare.out")" = "trial census: 3 stretches (3 VOID): 0 turns, 0 product holes, 0 apparatus holes, 0 to look at (by the letter, the rule before the amendment) | under $AMEND, $WORDS: 3 stretches (3 VOID): 0 turns, 0 product holes, 0 apparatus holes, 0 to look at (VOID stretches enter no total)" ] || red "with no grades the last line is '$(tail -1 "$T/bare.out")'"
echo "passed: six reads matched to a step 7 record are apparatus under (a) and void by the letter, a read after its record and nine pack.list_verbs void in both, N = 15 s from the widest gap 12.0 s, every stretch line and the last line give both counts and name the amendment, with grades and without"
echo "trial census both counts: green"
