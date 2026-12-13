#!/usr/bin/env bash
# trial.sh: THE TRIAL VAULT of ja-ocr, the first company that moves in (row m2-trial-vault; M2 step 7, its first half): one vault
# that stands on two of our machines and is upgraded in place. It is NOT the house's vault: the owner makes that with his own
# key, nothing of his goes into this one, and whether it is adopted or left behind is his word. Host A is the machine this runs
# on; host B is reached by ssh at M1_HOST_B (the environment, else m1.env, as tools/m1 reads it).
#   [M1_HOST_B=<ssh name>] [M1_COMMIT=<commit>] bash tools/m2/trial.sh start|upgrade|status|path-unit
# Each verb prints one line, "trial vault green: ..." or "trial vault red: <the first answer that was not the expected one>".
#   start    makes the vault if it is not there: new and empty, its Owner's key made by `make` on A, B joined and synced as M1's
#            two machines are (tools/m1/lib.sh), the Owner's own key on B enrolled. Its hosts are user units named
#            oneiron-ja-ocr-trial on A and on B, and the path between the two doors (OpenSSH's forward) is the unit
#            oneiron-ja-ocr-trial-path on A; all three are enabled, so they come back after a reboot. A second start changes
#            nothing (a unit that is not running is started).
#   upgrade  builds the program of the tree it is run from as M1's grader builds it (run it after merging rebuild): ONE
#            artefact, taken where cargo puts it and copied once; it is put beside the copy on B and on A and its sha256 read
#            on each machine before any unit restarts (a mismatch stops the upgrade there, by name: "digest mismatch on B"),
#            then put in place on B and then on A, restarts one unit at a time (stopped through its door), waits for each unit it
#            restarted on one budget of 120 s that the restart begins (row upgrade-door-wait-follows-the-host: serves, below),
#            writes the commit beside each copy, and is green only when both machines answer on the new program and hold every
#            note and turn they held before. It writes the three unit files as this tree states them. Only this verb restarts the
#            units. Then, for each
#            linked pack whose declaration differs from the one in force (`status`, packs_changed), it runs the Owner's one act
#            that takes it (`accept-upgrade <pack>` at A's door, as the vault's Owner) and prints one line per pack, "trial
#            vault accepted: <pack> <in force> -> <linked>; added: <what the new declaration asks beyond the old>".
#            RESUMED BY RUNNING IT AGAIN (row upgrade-resume): it first reads what each machine's unit runs and does only
#            what is left, in the same order (B, then A); A on the old program and B on the new (a run cut after B's
#            restart) is a state it knows: B's reads may be refused under a declaration not yet in force, so what B held
#            is read as A gives it, and the Owner's act is taken once A runs the new program too. B's own status must then
#            name no pack as changed: the act on A reaches B by its copy (M2_B_CATCHUP_SECS, 60), else the same act of the
#            Owner is taken at B's door. GREEN ONLY when both machines answer at their doors with no pack changed, their
#            units' processes run the new program and the record beside each copy names its commit. M2_PROGRAM names a
#            program built already (then nothing is built); M2_CUT_AFTER=b kills the run right after B's restart (a check's
#            own vault: tools/m2/upgrade_resume.sh).
#            WHOLE OR NOT (row hole-upgrade-whole-or-not): when the vault's Owner cannot take a changed declaration of the
#            new program (pack.version_not_newer: a declaration changed under an unraised version), the program this
#            upgrade replaced (kept as bin/oneiron.old) is put in place again on B and A and their units restarted on it,
#            an act taken in the run is taken back, and the line is "trial vault red: refused <the refusal's name>: ...",
#            exit 1, with every pack answering as before; the new program keeps the vault's place only with its
#            declarations accepted.
#   path-unit  prints the unit file of the path as start and upgrade write it, and touches nothing (no ssh, no lock;
#            B's folder is shown as <home on B>/... when it is not read). The path notices a silent forward in 10 s
#            (OpenSSH's keepalive, 5 s twice) and is back 2 s after it ended (row hole-call-is-told-the-path-is-down).
#   status  says what runs and stops nothing: green when A and B answer on the program of one commit, put there by an
#            upgrade, and the marker note written before that upgrade is read on both.
# ONE AT A TIME (row m2-trial-upgrade-lock): start and upgrade hold one lock on A for their whole run, the file ja-ocr-trial.lock
# beside the vault's folder (flock). A second start or upgrade waits for the first to end and then runs; it says on the standard
# error that it waits. Two rows that land in the same minutes each run their upgrade, one after the other.
# The commit is M1_COMMIT (the starter's word, for a tree copied without its history: the commit of rebuild it is), else the
# git tree this script is in; a tree with changes is "<commit>+changes", and status is red on it.
# ON EACH MACHINE, the folder ~/.local/share/oneiron/ja-ocr-trial (mode 700; never in the repo, a log or a hand-in):
#   bin/oneiron  the COPY of the program the unit runs (never a file of a worktree)
#   bin/commit   four lines: the commit of that copy, its sha256, the time it was put (seconds), and the verb that put it
#   data keys    the vault and its keys; the Owner's side of the door is keys/door (ONEIRON_DOOR)
#   A: kit/recovery-kit  THE VAULT'S ONE-TIME RECOVERY KIT (row kit-kept), written by `make --recovery-kit` at 0600 in the
#                folder kit at 0700, beside the keys and never anywhere else (not in the repo, a log, a journal or the
#                terminal). `start` prints one line that says where it is: the operator moves it off this host. A start
#                that cannot keep the kit there makes no vault. `oneiron --kit <file> call ...` is the way back in with it.
#   BESIDE the folder, the socket ja-ocr-trial.seats: the seats' side of the door (the unit's `run --seats`), where a call
#                is proved by the caller's own key or not carried. It is the only socket an attached company is handed
#                (tools/m2/attach.sh); the Owner opens it to the lead's OS user as he would any file.
#   A: made      the record of `start`: vault, machine_a, machine_b, owner, host_b
#   A: places    one place (the JSON `--place` takes) a line; A: rooms, one "<room id> <place>" a line. Who makes a place or a
#                room in the trial vault adds its line: upgrade reads the notes of each place and the turns of each room
#                before and after, on both machines.
#   A: marker    the marker note, four lines: its place, its id as notes.create answered it, a word of its text, the time
#                (seconds). Who writes the marker note writes this file and adds the place to places.
#   A: b.door    the forward of B's door; B: a.door, the forward of A's
#   B: ann       the Owner's own key on B (the name tools/m1/lib.sh reads it by): `--as` it, the Owner speaks at B's door
# Exit 0 green, 1 red, 2 usage.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
# shellcheck source=../m1/lib.sh
. "$ROOT/tools/m1/lib.sh"
case "$#:${1:-}" in 1:start|1:upgrade|1:status|1:path-unit) VERB=$1 ;; *) sed -n '2,${/^#/!q;p}' "$0"; exit 2 ;; esac
# No input of its own: each ssh to B would read the caller's standard input.
exec < /dev/null
m1_config
# M2_VAULT names another standing vault made the same way (tools/m2/lane.sh: the lane's own, `lane`); unset, the trial vault
M2_VAULT=${M2_VAULT:-ja-ocr-trial}
M2_VAULT_SAYS=${M2_VAULT_SAYS:-The trial vault of ja-ocr}
UNIT=oneiron-$M2_VAULT
REL=.local/share/oneiron/$M2_VAULT
DA=$HOME/$REL
# one start or upgrade at a time on A: the lock is held on fd 9 until this script ends (no child of it outlives it)
if [ "$VERB" = start ] || [ "$VERB" = upgrade ]; then
  mkdir -p "$(dirname "$DA")" && exec 9>> "$DA.lock" \
    || { echo "trial vault red: the lock file $DA.lock cannot be opened"; exit 1; }
  if ! flock -n 9; then
    echo "trial.sh $VERB: another start or upgrade of the trial vault runs on this machine (the lock $DA.lock); this one waits for it to end" >&2
    flock 9 || { echo "trial vault red: the lock $DA.lock was not taken"; exit 1; }
    echo "trial.sh $VERB: the other one ended at $(date '+%T'); this one runs now" >&2
  fi
fi
DB=""; COMMIT=""; NEW=""; NEW_SHA=""; CHANGED=""
T=$(mktemp -d /tmp/m2-trial.XXXXXX)
trap 'rm -rf "$T"' EXIT
M2_LIST='{"kind":null,"tag":null,"about":null,"count":null}'

# the door's clients of tools/m1/lib.sh, at the trial vault's two doors (lib.sh reads the Owner's key on B as $TB/ann)
oa() { ( cd "$T" && ONEIRON_DOOR=$DA/keys/door timeout "${M1_CALL_SECS:-60}" "$DA/bin/oneiron" "$@" ); }
ob() { local q; q=$(printf '%q ' "$@"); on_b "cd $DB && ONEIRON_DOOR=$DB/keys/door timeout ${M1_CALL_SECS:-60} $DB/bin/oneiron $q"; }
# on <a|b> <shell text>; sc <a|b> <systemctl --user words...>
on() { if [ "$1" = a ]; then bash -c "$2"; else on_b "$2"; fi; }
sc() { local side=$1; shift; on "$side" "systemctl --user $*"; }
rec() { sed -n "s/^$2=//p" "$1" 2>/dev/null | head -1; }

# b_there: B is a second machine that answers ssh; DB is the trial vault's folder there
b_there() {
  [ -n "$M1_HOST_B" ] || { WHY="no second machine: M1_HOST_B is not set (nor in $M1_CONF_FILE)"; return 1; }
  local home; home=$("${M1_SSH[@]}" "$M1_HOST_B" 'echo $HOME' 2> "$T/b.ssh.err") && [ -n "$home" ] || { WHY="ssh to M1_HOST_B failed: $(first "$T/b.ssh.err")"; return 1; }
  DB=$home/$REL; TB=$DB
}
# stands: the trial vault was made from this machine: its record is read, and B is the machine it was made with
stands() {
  [ -f "$DA/made" ] || { WHY="no trial vault stands on this machine (no record \`made\` in its folder): \`start\` makes it"; return 1; }
  A_VAULT=$(rec "$DA/made" vault); A_MACHINE=$(rec "$DA/made" machine_a); B_MACHINE=$(rec "$DA/made" machine_b); OWNER=$(rec "$DA/made" owner)
  local host; host=$(rec "$DA/made" host_b)
  [ -z "$M1_HOST_B" ] || [ "$M1_HOST_B" = "$host" ] || { WHY="the trial vault's second machine is $host, and M1_HOST_B names $M1_HOST_B"; return 1; }
  M1_HOST_B=$host; b_there
}

# ---- the units
unit_text() {  # unit_text <folder> <the other machine, or nothing> <its door in the folder>
  local d=$1 peer=""
  [ -z "$2" ] || peer=" --peer $2=$d/$3"
  cat <<EOF
[Unit]
Description=$M2_VAULT_SAYS: its host on this machine (tools/m2/trial.sh; restarted by its upgrade alone)

[Service]
ExecStart=$d/bin/oneiron run $d/data $d/keys --seats $d.seats$peer
ExecStop=/bin/sh -c 'ONEIRON_DOOR=$d/keys/door $d/bin/oneiron stop; while kill -0 \$MAINPID 2>/dev/null; do sleep 0.2; done'
TimeoutStopSec=60
Restart=always
RestartSec=5

[Install]
WantedBy=default.target
EOF
}
path_text() {
  local ssh rm; ssh=$(command -v ssh); rm=$(command -v rm)
  cat <<EOF
[Unit]
Description=$M2_VAULT_SAYS: the path between its two doors, each forwarded to the other machine by OpenSSH (tools/m2/trial.sh)

[Service]
ExecStartPre=-$rm -f $DA/b.door
ExecStartPre=-$ssh -o BatchMode=yes -o ConnectTimeout=10 $M1_HOST_B rm -f $DB/a.door
ExecStart=$ssh -N -o BatchMode=yes -o ConnectTimeout=10 -o ExitOnForwardFailure=yes -o StreamLocalBindUnlink=yes -o ServerAliveInterval=5 -o ServerAliveCountMax=2 -L $DA/b.door:$DB/keys/door -R $DB/a.door:$DA/keys/door $M1_HOST_B
Restart=always
RestartSec=2

[Install]
WantedBy=default.target
EOF
}
# put_unit <a|b> <unit> <text>: the unit's file is that text, written and loaded when it was another
put_unit() {
  local side=$1 file=.config/systemd/user/$2.service f=$T/$1.$2.service
  printf '%s\n' "$3" > "$f"
  on "$side" "cat \$HOME/$file 2>/dev/null" | cmp -s - "$f" && return 0
  on "$side" "mkdir -p \$HOME/.config/systemd/user && cat > \$HOME/$file && systemctl --user daemon-reload" < "$f" 2> "$T/unit.err" \
    || { WHY="the unit file of $2 on ${side^^} was not written and loaded: $(first "$T/unit.err")"; return 1; }
  CHANGED="$CHANGED the unit file of $2 on ${side^^} written;"
}
units() {  # the three unit files as this tree states them
  put_unit a "$UNIT" "$(unit_text "$DA" "$B_MACHINE" b.door)" && put_unit b "$UNIT" "$(unit_text "$DB" "$A_MACHINE" a.door)" \
    && put_unit a "$UNIT-path" "$(path_text)"
}
# up <a|b> <unit>: enabled and running; a unit that is both is left as it is
up() {
  [ "$(sc "$1" is-enabled "$2" 2>/dev/null)" = enabled ] && [ "$(sc "$1" is-active "$2" 2>/dev/null)" = active ] && return 0
  sc "$1" enable --now "$2" > "$T/up" 2>&1 || { WHY="\`systemctl --user enable --now $2\` on ${1^^} failed: $(first "$T/up")"; return 1; }
  CHANGED="$CHANGED $2 on ${1^^} enabled and started;"
}
# door <a|b>: that machine's door answers status within 30 s (the answer is in $T/<side>.status), for the vault when it is known
door() {
  local i
  for i in $(seq 1 60); do
    if [ "$1" = a ]; then oa status > "$T/a.status" 2> "$T/a.status.err"; else ob status > "$T/b.status" 2> "$T/b.status.err"; fi && break
    [ "$i" -lt 60 ] || { WHY="the door on ${1^^} does not answer status in 30 s (unit $UNIT there: $(sc "$1" is-active "$UNIT" 2>&1)): $(first "$T/$1.status.err" "$T/$1.status")"; return 1; }
    sleep 0.5
  done
  [ -z "$A_VAULT" ] || [ "$1" = b ] || grep -q "$A_VAULT" "$T/a.status" || { WHY="\`status\` on A does not show the vault ${A_VAULT:0:12}: $(first "$T/a.status")"; return 1; }
}
# seat <a|b>: the seats' side of that machine's door, the socket beside the vault's folder, answers status
seat() {
  on "$1" "ONEIRON_DOOR=\$HOME/$REL.seats timeout 20 \$HOME/$REL/bin/oneiron status" > "$T/$1.seat" 2> "$T/$1.seat.err" && return 0
  WHY="the seats' side of the door on ${1^^} (the socket $REL.seats, the unit's \`run --seats\`) does not answer status: $(first "$T/$1.seat.err" "$T/$1.seat")"; return 1
}
# runs <a|b>: the sha256 of the program the unit's main process runs
runs() { on "$1" "p=\$(systemctl --user show -p MainPID --value $UNIT) && [ \"\$p\" -gt 0 ] && sha256sum /proc/\$p/exe | cut -c1-64" 2>/dev/null; }

# ---- the program
# commit_of_tree: COMMIT, the commit this tree is
commit_of_tree() {
  COMMIT=${M1_COMMIT:-}
  if [ -z "$COMMIT" ] && COMMIT=$(git -C "$ROOT" rev-parse --short=10 HEAD 2>/dev/null); then
    [ -z "$(git -C "$ROOT" status --porcelain --untracked-files=no 2>/dev/null)" ] || COMMIT="$COMMIT+changes"
  fi
  [ -n "$COMMIT" ] || { WHY="no commit is named for this tree: it has no history here, and M1_COMMIT is not set"; return 1; }
}
# build: NEW, ONE artefact (row upgrade-one-binary; M2-10): the program of this tree built as M1's grader builds it (host-node,
# then the program of hosts/home), taken from the path cargo itself names for it (a CARGO_TARGET_DIR or a configured target
# folder is cargo's to read: never a guess of <tree>/target, where an older program may lie) and copied at once into this
# run's own folder, so a later build in the same target folder cannot change what is deployed. NEW_SHA is its sha256. COMMIT
# is the commit of the tree it was built from, read before the build and again after it: a tree that moved meanwhile is no
# one commit, and nothing is deployed. M2_PROGRAM names a program built already (a check's own vault: tools/m2/upgrade_resume.sh
# starts its vault on an older program); then nothing is built and it is that artefact.
build() {
  local pkg="" bin="" exe="" td was=$COMMIT
  if [ -n "${M2_PROGRAM:-}" ]; then
    NEW=$M2_PROGRAM
    [ -x "$NEW" ] || { WHY="M2_PROGRAM names no program: $NEW"; return 1; }
    NEW_SHA=$(sha256sum "$NEW" | cut -c1-64); return 0
  fi
  read -r pkg bin < <(python3 -I -c 'import sys, tomllib; t = tomllib.load(open(sys.argv[1], "rb")); p = t["package"]["name"]; b = [x.get("name", p) for x in t.get("bin", [])]; print(p, b[0] if b else p)' "$ROOT/hosts/home/Cargo.toml" 2>/dev/null)
  [ -n "$pkg" ] || { WHY="this tree has no program of hosts/home to build"; return 1; }
  ( cd "$ROOT" && PATH=$HOME/.cargo/bin:$PATH && cargo build -q -p host-node && cargo build -q -p "$pkg" --bin "$bin" --message-format=json-render-diagnostics ) > "$T/build.json" 2> "$T/build.log" \
    || { WHY="the program of this tree does not build: $(grep -m1 -E '^error' "$T/build.log" | cut -c1-200)"; return 1; }
  exe=$(python3 -I -c '
import json, sys
for line in sys.stdin:
    try: m = json.loads(line)
    except ValueError: continue
    t = m.get("target") or {}
    if m.get("reason") == "compiler-artifact" and t.get("name") == sys.argv[1] and "bin" in (t.get("kind") or []) and m.get("executable"):
        print(m["executable"])' "$bin" < "$T/build.json" 2>/dev/null | tail -1)
  if [ -z "$exe" ]; then   # a cargo that names no artefact: its target folder as the environment sets it
    td=${CARGO_TARGET_DIR:-${CARGO_BUILD_TARGET_DIR:-target}}; case "$td" in /*) ;; *) td=$ROOT/$td ;; esac
    exe=$td/debug/$bin
  fi
  [ -x "$exe" ] || { WHY="the build left no program at $exe, where cargo puts it"; return 1; }
  NEW=$T/$bin.built
  cp "$exe" "$NEW" 2> "$T/built.err" && NEW_SHA=$(sha256sum "$NEW" | cut -c1-64) && [ ${#NEW_SHA} = 64 ] \
    || { WHY="the program built at $exe was not copied for this run: $(first "$T/built.err")"; return 1; }
  commit_of_tree || return 1
  [ -z "$was" ] || [ "$COMMIT" = "$was" ] \
    || { WHY="the tree moved during the build: it was commit $was when the build began and is $COMMIT after it, so the program is of no one commit; nothing was deployed"; return 1; }
}
# put <a|b> [place]: the built program is written beside that machine's copy (bin/oneiron.new) and its sha256 is read ON that
# machine; a copy that is not the built program stops the run by name. An upgrade puts it on both machines before any unit
# restarts, then places each (place). With the word place, the checked copy is put in place there at once: what make_vault
# calls for a new vault, where no unit runs yet, so every step that touches a host before its kit is kept is one of
# b_there, commit_of_tree, build and put (tools/review/test_m2_kit_evidence.py stands in for those four).
put() {
  if [ "$1" = a ]; then mkdir -p "$DA/bin" && chmod 700 "$DA" && cp "$NEW" "$DA/bin/oneiron.new" 2> "$T/put.err"
  else on_b "mkdir -p $DB/bin && chmod 700 $DB" 2> "$T/put.err" && scp -q -o BatchMode=yes "$NEW" "$M1_HOST_B:$DB/bin/oneiron.new" 2> "$T/put.err"; fi \
    || { WHY="the program does not get to its place on ${1^^}: $(first "$T/put.err")"; return 1; }
  digest "$1" oneiron.new || return 1
  [ "${2:-}" != place ] || place "$1"
}
# digest <a|b> <file of bin>: that file, its sha256 read on that machine, is the built program (NEW_SHA)
digest() {
  local sha; sha=$(on "$1" "sha256sum \$HOME/$REL/bin/$2 | cut -c1-64" 2> "$T/digest.err")
  [ -n "$sha" ] && [ "$sha" = "$NEW_SHA" ] \
    || { WHY="digest mismatch on ${1^^}: ~/$REL/bin/$2 there has sha256 ${sha:-none}, and the program built from commit $COMMIT has sha256 $NEW_SHA ($(first "$T/digest.err")); the upgrade stops before that machine's unit restarts"; return 1; }
}
# place <a|b>: the checked copy is moved over that machine's program (a running host keeps the file it was started from until
# its restart) and its sha256 read there again. The program it replaces, when it is another, is KEPT beside it as
# bin/oneiron.old with its record as bin/commit.old (row hole-upgrade-whole-or-not): what roll_back puts in place again
place() {
  on "$1" "cd \$HOME/$REL/bin && { [ ! -e oneiron ] || [ \"\$(sha256sum oneiron | cut -c1-64)\" = $NEW_SHA ] || { ln -f oneiron oneiron.old && if [ -e commit ]; then cp -p commit commit.old; else rm -f commit.old; fi; }; } && mv oneiron.new oneiron" 2> "$T/put.err" \
    || { WHY="the program does not get to its place on ${1^^}: $(first "$T/put.err")"; return 1; }
  digest "$1" oneiron
}
# runs_new <a|b> <verb>: both sides of that machine's door answer and its unit's process runs the new program; the commit is written beside the copy
runs_new() { door "$1" && new_written "$1" "$2"; }
# new_written <a|b> <verb>: (that machine's door answered status) the seats' side answers too and its unit's process runs the
# new program; the commit is written beside the copy
new_written() {
  seat "$1" || return 1
  local sha; sha=$(runs "$1")
  [ "$sha" = "$NEW_SHA" ] || { WHY="the unit on ${1^^} runs a program of sha256 ${sha:0:12}, not the new one (${NEW_SHA:0:12}, commit $COMMIT)"; return 1; }
  printf '%s\n%s\n%s\n%s\n' "$COMMIT" "$NEW_SHA" "$(date +%s)" "$2" | on "$1" "cat > \$HOME/$REL/bin/commit" \
    || { WHY="the commit was not written beside the copy on ${1^^}"; return 1; }
}

# ---- what a machine holds
call_on() { local side=$1; shift; if [ "$side" = a ]; then oa call "$@"; else ob --as "$DB/ann" call "$@"; fi; }
# holds <a|b> <out>: every note of the places and every turn of the rooms listed beside the vault, as that machine's door
# gives them to the Owner now, WITH WHAT THEY SAY (row upgrade-readback-text, M2-33 of the batch read of M2): "note <id>"
# and, for each field of it the list gives, "note <id> <field> <digest>" (its kind, title, tags, about, and its text as
# its version and pin: the plan as a document with pins), and "note <id> edited <moment>"; "turn <id>" and, for each of
# its messages, "turn <id> message <message> <digest of its text>". Sorted. A digest is the first 16 hex of the sha256 of
# the value's JSON: a text never goes into the file, nor into a line that names a loss.
# holds_soon <side> <out>: holds, asked again for up to a minute (an act of the Owner on A reaches B by its copy)
holds_soon() {
  local i; for i in $(seq 1 30); do holds "$1" "$2" && return 0; sleep 2; done; return 1
}
# THE READBACK IN A FEW REQUESTS (row m3-readback-and-census-in-a-minute): the same reads, and the same lines, asked
# through the door's `calls` by tools/m2/door_reads.py: every place's notes.list in one request, every room's next page of
# talk.read.room in one request a round; on B the script goes by ONE ssh and proves each round's calls with the Owner's
# key there in one `prove`. One `oneiron call` a read waited a turn of the host's loop each (3.5 to 6.5 s on the lane's
# vault, two on B: its challenge and the call): 38m49s for the lane's four readbacks at 05:52. holds reads by holds_calls;
# where that fails (a door that does not take `calls`), and with M2_READBACK=one, it reads one call at a time as before:
# the unmended path, which tools/m3/readback_in_a_minute.sh compares holds_calls with, byte for byte.
holds() {
  if [ "${M2_READBACK:-calls}" != one ] && declare -F holds_calls > /dev/null; then
    holds_calls "$@" && return 0
    echo "trial.sh: the readback of ${1^^} through the door's calls failed ($WHY); it is read one call at a time" >&2; WHY=""
  fi
  local side=$1 out=$2 place room after
  : > "$out.all"
  while IFS= read -r place; do
    [ -n "$place" ] || continue
    call_on "$side" notes.list --place "$place" "$M2_LIST" < /dev/null > "$T/h" 2> "$T/h.err" \
      && unwrap < "$T/h" | python3 -I -c '
import hashlib, json, sys
def digest(value): return hashlib.sha256(json.dumps(value, sort_keys=True, ensure_ascii=False).encode()).hexdigest()[:16]
for n in json.load(sys.stdin):
    print("note", n["note"])
    for field in ("kind", "title", "tags", "about", "version", "pin"):
        if field in n:
            value = n[field]
            if field == "version" and isinstance(value, dict) and isinstance(value.get("heads"), list):
                value = dict(value, heads=sorted(value["heads"], key=json.dumps))
            print("note", n["note"], field, digest(value))
    if "edited" in n: print("note", n["note"], "edited", json.dumps(n["edited"]))' >> "$out.all" 2>> "$T/h.err" \
      || { WHY="notes.list on ${side^^} does not give the notes of the place $place: $(first "$T/h.err" "$T/h")"; return 1; }
  done < <(cat "$DA/places" 2>/dev/null)
  while read -r room place; do
    [ -n "$room" ] || continue
    after=null
    while [ -n "$after" ]; do
      call_on "$side" talk.read.room --place "$place" "{\"room\":\"$room\",\"after\":$after,\"rows\":null}" < /dev/null > "$T/h" 2> "$T/h.err" \
        && after=$(unwrap < "$T/h" | python3 -I -c '
import hashlib, json, sys
def digest(value): return hashlib.sha256(json.dumps(value, sort_keys=True, ensure_ascii=False).encode()).hexdigest()[:16]
page = json.load(sys.stdin)
for t in page["turns"]:
    print("turn", t["turn"], file=sys.stderr)
    for i, m in enumerate(t.get("messages") or []):
        print("turn", t["turn"], "message", m.get("message", i), digest(m.get("text")), file=sys.stderr)
print(json.dumps(page["next_after"]) if page["next_after"] else "")' 2>> "$out.all") \
        || { WHY="talk.read.room on ${side^^} does not give the turns of the room ${room:0:12}: $(first "$T/h.err" "$T/h")"; return 1; }
    done
  done < <(cat "$DA/rooms" 2>/dev/null)
  sort -u "$out.all" > "$out"
}
holds_calls() {
  local side=$1 out=$2 spec
  spec=$(python3 -I -c '
import base64, json, sys
places = [l.rstrip("\n") for l in open(sys.argv[1])] if sys.argv[1] else []
rooms = [l.rstrip("\n").split(" ", 1) for l in open(sys.argv[2])] if sys.argv[2] else []
spec = {"places": [p for p in places if p], "rooms": [[r[0], r[1] if len(r) > 1 else ""] for r in rooms if r and r[0]]}
print(base64.b64encode(json.dumps(spec).encode()).decode())' "$([ -f "$DA/places" ] && echo "$DA/places")" "$([ -f "$DA/rooms" ] && echo "$DA/rooms")") \
    || { WHY="the places and rooms beside the vault on A do not read"; return 1; }
  if [ "$side" = a ]; then
    ( cd "$T" && ONEIRON_DOOR=$DA/keys/door python3 -I "$HERE/door_reads.py" "$DA/keys/door" "$spec" ) > "$out.all" 2> "$T/h.err"
  else
    on_b "cd $DB && ONEIRON_DOOR=$DB/keys/door M2_READBACK_BATCH=${M2_READBACK_BATCH:-64} python3 -I - $DB/keys/door $spec $DB/bin/oneiron $DB/ann" < "$HERE/door_reads.py" > "$out.all" 2> "$T/h.err"
  fi || { WHY="the readback on ${side^^} (tools/m2/door_reads.py) did not read everything: $(first "$T/h.err")"; return 1; }
  sort -u "$out.all" > "$out"
}
count() { echo "$(grep -c '^note [^ ]*$' "$1") notes and $(grep -c '^turn [^ ]*$' "$1") turns, their texts read: $(grep -cE '^note [^ ]+ (title|version) ' "$1") titles and versions, $(grep -c '^turn [^ ]* message ' "$1") messages"; }
# lost_in <before> <after>: what <before> holds that <after> does not, a line each: a note or a turn gone, or a title, a
# version or a message's text that differs under the same id. A note whose text was edited since (its `edited` moment
# in <after> is later than in <before>) holds its new version: that is no loss.
lost_in() {
  comm -23 "$1" "$2" | python3 -I -c '
import json, sys
def edited(path):
    found = {}
    for line in open(path):
        w = line.split(" ")
        if len(w) == 4 and w[0] == "note" and w[2] == "edited":
            try: found[w[1]] = json.loads(w[3])
            except ValueError: pass
    return found
was, now = edited(sys.argv[1]), edited(sys.argv[2])
later = lambda n: isinstance(was.get(n), (int, float)) and isinstance(now.get(n), (int, float)) and now[n] > was[n]
for line in sys.stdin:
    w = line.split(" ")
    if len(w) > 2 and w[0] == "note" and later(w[1]): continue
    sys.stdout.write(line)' "$1" "$2"
}

# ---- start
make_vault() {
  b_there && commit_of_tree && build && put b place && put a place || return 1
  # the new vault's recovery kit goes to KIT, in the folder kit beside its keys at 0700, where no file is yet; else no vault
  local kd=$DA/kit; KIT=$kd/recovery-kit
  mkdir -p "$kd" 2> "$T/kit.err" && chmod 700 "$kd" 2>> "$T/kit.err" && [ "$(stat -c %a "$kd" 2>> "$T/kit.err")" = 700 ] \
    || { WHY="the recovery kit cannot be kept: its folder $kd is not made at mode 0700 ($(first "$T/kit.err")); no vault was made"; return 1; }
  [ ! -e "$KIT" ] || { WHY="the recovery kit cannot be kept: $KIT is there already (a kit of an earlier vault: move it off this host first); no vault was made"; return 1; }
  ask "\`oneiron make <data> <keys> --first-person $M2_VAULT --recovery-kit <kit>\` on A" "$T/a.make" oa make "$DA/data" "$DA/keys" --first-person "$M2_VAULT" --recovery-kit "$KIT" || return 1
  [ -f "$KIT" ] && [ "$(stat -c %a "$KIT" 2>/dev/null)" = 600 ] \
    || { WHY="the recovery kit was not kept at $KIT (mode 0600): make on A said $(first "$T/a.make.err" "$T/a.make")"; return 1; }
  echo "$M2_VAULT_SAYS: its one-time recovery kit is kept at A:$KIT (mode 0600, folder 0700); move it off this host now, to a place of the operator's own" >&2
  A_VAULT=$(sed -n 's/^made vault \([^ ,]*\).*/\1/p' "$T/a.make" | head -1)
  A_MACHINE=$(sed -n 's/.* on machine \([^ ,]*\).*/\1/p' "$T/a.make" | head -1)
  [ -n "$A_VAULT" ] && [ -n "$A_MACHINE" ] || { WHY="make on A printed no 'made vault <id> on machine <id>': $(first "$T/a.make")"; return 1; }
  put_unit a "$UNIT" "$(unit_text "$DA" "" "")" && up a "$UNIT" && runs_new a start || return 1
  OWNER=$(jget "$T/a.status" owner first_person person) || { WHY="\`status\` on A names no Owner: $(first "$T/a.status")"; return 1; }
  # B joins as M1's second machine does (tools/m1/lib.sh, _need_b), its host and the path as units from the first
  ask "machine.show_link on A" "$T/a.offer" oa call machine.show_link "$(fill "$M1_SHOW_LINK" OWNER "$OWNER")" || return 1
  ask "\`make <data> <keys> --joining\` on B" "$T/b.make" ob make "$DB/data" "$DB/keys" --joining || return 1
  put_unit a "$UNIT-path" "$(path_text)" && up a "$UNIT-path" || return 1
  put_unit b "$UNIT" "$(unit_text "$DB" "$A_MACHINE" a.door)" && up b "$UNIT" && runs_new b start || return 1
  unwrap < "$T/a.offer" > "$T/a.offer.json" || cp "$T/a.offer" "$T/a.offer.json"
  ob pair answer < "$T/a.offer.json" > "$T/b.answer" 2> "$T/b.answer.err" \
    || { WHY="\`pair answer\` on B gave: $(first "$T/b.answer.err" "$T/b.answer")"; return 1; }
  b_machine || return 1
  ask "machine.redeem on A" "$T/a.redeem" oa call machine.redeem "$(unwrap < "$T/b.answer" || cat "$T/b.answer")" || return 1
  grep -q "$B_MACHINE" "$T/a.redeem" || { WHY="machine.redeem on A did not answer B's machine ${B_MACHINE:0:12}: $(first "$T/a.redeem")"; return 1; }
  # A's unit names B from now on: this one restart is the making's own
  put_unit a "$UNIT" "$(unit_text "$DA" "$B_MACHINE" b.door)" || return 1
  sc a restart "$UNIT" > "$T/restart" 2>&1 || { WHY="\`systemctl --user restart $UNIT\` on A failed: $(first "$T/restart")"; return 1; }
  door a || return 1
  ask "machine.set_residence on A" "$T/a.res" oa call machine.set_residence "$(fill "$M1_RESIDENCE" MACHINE "$B_MACHINE")" || return 1
  local i ok=no
  for i in $(seq 1 60); do
    ob status > "$T/b.status" 2> "$T/b.status.err" && grep -q "$A_VAULT" "$T/b.status" && grep -Eq '"?joined"?: *true' "$T/b.status" && { ok=yes; break; }
    sleep 1
  done
  [ "$ok" = yes ] || { WHY="\`status\` on B does not show the vault ${A_VAULT:0:12} joined in 60 s: $(first "$T/b.status")"; return 1; }
  # the Owner's own key on B, enrolled from A (his one confirm when the enrolment is held), as in M1
  ask "\`key new <folder> --person <owner>\` on B" "$T/b.key" ob key new "$DB/ann" --person "$OWNER" || return 1
  local enrol call=trial-owner-key-on-b
  enrol=$(jget "$T/b.key" args_raw) || { WHY="\`key new --person\` on B printed no args_raw for people.enrol_key: $(first "$T/b.key")"; return 1; }
  oa call people.enrol_key --call "$call" --args-raw "$enrol" > "$T/a.enrol" 2> "$T/a.enrol.err" \
    || { WHY="people.enrol_key on A was refused: $(first "$T/a.enrol.err" "$T/a.enrol")"; return 1; }
  case "$(jget "$T/a.enrol" answer)" in
    done) ;;
    held) owners_confirm "$call" "$enrol" >&2 || return 1 ;;
    *) WHY="people.enrol_key on A answered neither done nor held: $(first "$T/a.enrol")"; return 1 ;;
  esac
  enrol_reaches_b >&2 || return 1
  printf 'vault=%s\nmachine_a=%s\nmachine_b=%s\nowner=%s\nhost_b=%s\nmade_at=%s\n' "$A_VAULT" "$A_MACHINE" "$B_MACHINE" "$OWNER" "$M1_HOST_B" "$(date '+%F %T')" > "$DA/made"
}
start() {
  if [ ! -f "$DA/made" ]; then
    [ -z "$(ls -A "$DA/data" 2>/dev/null)" ] || { WHY="a half-made trial vault lies in its folder on A (data, and no record \`made\`): an earlier start ended red; move the folder away on both machines, then start"; return 1; }
    make_vault || return 1
    WHY="made now, new and empty: vault ${A_VAULT:0:12} on A (machine ${A_MACHINE:0:12}) and on B ($M1_HOST_B, machine ${B_MACHINE:0:12}, joined, the Owner's own key enrolled there); the units $UNIT on A and on B and $UNIT-path on A are enabled and run the copy of the program of commit $COMMIT"
    return 0
  fi
  stands || return 1
  up a "$UNIT-path" && up b "$UNIT" && up a "$UNIT" && door b && door a || return 1
  WHY="it stands already, vault ${A_VAULT:0:12} on A and on B ($M1_HOST_B), both doors answer;${CHANGED:- nothing changed}"
}

# accept_changed: the Owner's `accept-upgrade <pack>` on A for each pack that status names as changed, one line printed per pack
accept_changed() {
  local pack line
  ask "\`status\` on A after the upgrade" "$T/a.changed" oa status || return 1
  while IFS=$'\t' read -r pack line; do
    [ -n "$pack" ] || continue
    ask "\`accept-upgrade $pack\` at A's door, the Owner's act" "$T/a.accept.$pack" oa accept-upgrade "$pack" \
      || { REFUSED=$(jget "$T/a.accept.$pack" word); REFUSED=${REFUSED:-"no word (the act on $pack failed)"}; return 1; }
    [ "$(jget "$T/a.accept.$pack" answer)" = done ] || { REFUSED="the Owner's act of $pack did not answer done"; WHY="\`accept-upgrade $pack\` at A's door did not answer done: $(first "$T/a.accept.$pack")"; return 1; }
    echo "trial vault accepted: $line"
    ACCEPTED="${ACCEPTED:+$ACCEPTED, }$pack"
  done < <(python3 -I -c '
import json, sys
d = json.load(open(sys.argv[1]))
for c in d.get("packs_changed") or []:
    asks = c.get("asks") or {}
    added = "; ".join(k + " " + ", ".join(v if isinstance(v, str) else json.dumps(v) for v in vs) for k, vs in sorted(asks.items()) if vs)
    print(c["pack"] + "\t" + c["pack"] + " " + c["in_force"] + " -> " + c["linked"] + "; added: " + (added or "nothing"))' "$T/a.changed" 2>/dev/null)
  [ -z "$ACCEPTED" ] && return 0
  sleep "${M1_TURN_SECS:-2}"   # as an install, the act comes into force at the host's next turn
  ask "\`status\` on A after the Owner's acts" "$T/a.changed" oa status || return 1
  [ "$(python3 -I -c 'import json, sys; print(len(json.load(open(sys.argv[1])).get("packs_changed") or []))' "$T/a.changed" 2>/dev/null)" = 0 ] \
    || { WHY="after the Owner's accept-upgrade of $ACCEPTED, status on A still names a pack as changed: $(first "$T/a.changed")"; return 1; }
}
ACCEPTED=""; REFUSED=""
# changed_in <status file>: the packs that status names as changed, one word each, nothing when none
changed_in() { python3 -I -c 'import json, sys; print(" ".join(c["pack"] for c in json.load(open(sys.argv[1])).get("packs_changed") or []))' "$1" 2>/dev/null; }
# b_takes: B's own status, through B's door, names no pack as changed: the Owner's act on A reaches B by its copy, asked for
# M2_B_CATCHUP_SECS (60); a pack B still names after that (its copy did not bring the act) is taken by the same act of the
# Owner at B's door (his own key there), and then B's status must name none
b_takes() {
  local i pack ends=$(( $(date +%s) + ${M2_B_CATCHUP_SECS:-60} ))
  while :; do
    ask "\`status\` at B's door after the Owner's acts" "$T/b.changed" ob status || return 1
    [ -n "$(changed_in "$T/b.changed")" ] || return 0
    [ "$(date +%s)" -lt "$ends" ] || break
    sleep 2
  done
  for pack in $(changed_in "$T/b.changed"); do
    ask "\`accept-upgrade $pack\` at B's door, the Owner's act (B still named it changed ${M2_B_CATCHUP_SECS:-60} s after A's)" "$T/b.accept.$pack" ob --as "$DB/ann" accept-upgrade "$pack" \
      || { REFUSED=$(jget "$T/b.accept.$pack" word); REFUSED=${REFUSED:-"no word (the act on $pack at the door on B failed)"}; return 1; }
    echo "trial vault accepted on B: $pack (B's copy had not brought the act taken on A)"
    ACCEPTED_B="${ACCEPTED_B:+$ACCEPTED_B, }$pack"
  done
  for i in $(seq 1 15); do
    sleep "${M1_TURN_SECS:-2}"
    ask "\`status\` at B's door after the Owner's act there" "$T/b.changed" ob status || return 1
    [ -n "$(changed_in "$T/b.changed")" ] || return 0
  done
  WHY="B's own status still names $(changed_in "$T/b.changed") as changed after the Owner's act on A and at B's door: $(first "$T/b.changed")"; return 1
}
ACCEPTED_B=""
# on_new <a|b>: that machine answers through its door on the new program with the changed packs' declarations in force: its
# status names no pack as changed, the process of its unit runs the new program, and the record beside its copy names COMMIT
on_new() {
  local side=$1 sha c
  door "$side" || return 1
  [ -z "$(changed_in "$T/$side.status")" ] \
    || { WHY="${side^^}'s own status, at its door, still names $(changed_in "$T/$side.status") as changed: the linked declaration is not in force there"; return 1; }
  sha=$(runs "$side")
  [ "$sha" = "$NEW_SHA" ] || { WHY="the unit on ${side^^} runs a program of sha256 ${sha:0:12}, not the new one (${NEW_SHA:0:12}, commit $COMMIT)"; return 1; }
  c=$(on "$side" "head -1 \$HOME/$REL/bin/commit" 2>/dev/null)
  [ "$c" = "$COMMIT" ] || { WHY="the record beside the copy on ${side^^} names commit ${c:-none}, not $COMMIT"; return 1; }
}
# stands_at <a|b>: "new" when that machine's unit runs the new program, else "old"
stands_at() { [ "$(runs "$1")" = "$NEW_SHA" ] && echo new || echo old; }

# roll_back: THE UPGRADE IS WHOLE OR NOT (row hole-upgrade-whole-or-not; ja-ocr's hole of 15:45 on 7 Dec: the upgrade of
# 14:24 left the new program in the vault's place under the old declaration, and talk did not run there). The vault's
# Owner could not take a changed declaration of the new program (REFUSED: the refusal's name), so the new program does
# not keep the vault's place: on B and then on A the program this upgrade replaced (bin/oneiron.old, kept by place, with
# its record bin/commit.old) is put in place again and the unit restarted on it; a pack whose declaration the Owner took
# in this run is taken back by the same act, now of the old program (the Gate takes an older declaration back); then
# each machine answers at both sides of its door on the old program with no pack named changed, and holds what it held
# before ($T/<side>.before, when it was read). The upgrade still ends red, its line naming the refusal first.
roll_back() {
  local why=$WHY side old took
  local -A was
  for side in b a; do
    old=$(on "$side" "sha256sum \$HOME/$REL/bin/oneiron.old 2>/dev/null | cut -c1-64" 2>/dev/null)
    [ ${#old} = 64 ] || { WHY="refused $REFUSED: $why; and no program this upgrade replaced is kept beside the copy on ${side^^} (bin/oneiron.old), so the new program stays in the vault's place there"; return 1; }
    was[$side]=$old
    [ "$(runs "$side")" != "$old" ] || continue
    on "$side" "cd \$HOME/$REL/bin && cp -p oneiron.old oneiron.back && mv oneiron.back oneiron && { [ ! -e commit.old ] || cp -p commit.old commit; }" 2> "$T/back.err" \
      || { WHY="refused $REFUSED: $why; and the old program was not put back in place on ${side^^}: $(first "$T/back.err")"; return 1; }
    sc "$side" restart "$UNIT" > "$T/restart" 2>&1 || { WHY="refused $REFUSED: $why; and \`systemctl --user restart $UNIT\` on ${side^^} on the old program failed: $(first "$T/restart")"; return 1; }
  done
  for side in b a; do
    door "$side" && seat "$side" || { WHY="refused $REFUSED: $why; and after the old program was put back: $WHY"; return 1; }
    [ "$(runs "$side")" = "${was[$side]}" ] || { WHY="refused $REFUSED: $why; and after the roll back the unit on ${side^^} does not run the old program (sha256 ${was[$side]:0:12})"; return 1; }
  done
  # the Owner's act taken in this run is taken back: the old program links the declarations that were in force before
  ACCEPTED=""; ACCEPTED_B=""
  accept_changed > "$T/back.accepted" && b_takes >> "$T/back.accepted" || { WHY="refused $REFUSED: $why; and on the old program again the Owner's act did not take its declarations back: $WHY"; return 1; }
  took=$ACCEPTED
  for side in a b; do
    ask "\`status\` on ${side^^} after the roll back" "$T/$side.status" call_status "$side" || { WHY="refused $REFUSED: $why; and $WHY"; return 1; }
    [ -z "$(changed_in "$T/$side.status")" ] || { WHY="refused $REFUSED: $why; and after the roll back ${side^^} still names $(changed_in "$T/$side.status") as changed"; return 1; }
  done
  if [ -s "$T/a.before" ]; then
    holds a "$T/a.back" && holds_soon b "$T/b.back" || { WHY="refused $REFUSED: $why; and after the roll back: $WHY"; return 1; }
    for side in a b; do
      local lost; lost=$(lost_in "$T/$side.before" "$T/$side.back")
      [ -z "$lost" ] || { WHY="refused $REFUSED: $why; and after the roll back ${side^^} no longer holds $(wc -l <<< "$lost") of what it held before; the first: $(head -1 <<< "$lost")"; return 1; }
    done
    BACK_HOLDS="A $(count "$T/a.back"), B $(count "$T/b.back"), as before"
  fi
  WHY="refused $REFUSED: the vault's Owner could not take a changed declaration of the program of commit $COMMIT (sha256 ${NEW_SHA:0:12}): $why. The upgrade is not taken: the program it replaced runs again on B ($M1_HOST_B, sha256 ${was[b]:0:12}) and on A (sha256 ${was[a]:0:12}), both sides of each door answer, no pack is named changed at either door${took:+; for $took the act was taken back}${BACK_HOLDS:+; they hold what they held before: $BACK_HOLDS}"
  return 1
}
BACK_HOLDS=""
call_status() { if [ "$1" = a ]; then oa status; else ob status; fi; }

# ---- upgrade
# THE WAIT FOR A UNIT THE UPGRADE RESTARTED FOLLOWS THE HOST (row upgrade-door-wait-follows-the-host): a healthy program
# opened for calls 37 s after its restart, and door's 30 s had refused it already. A unit this run restarts is waited for on
# ONE budget of 120 s of this machine's elapsed clock, begun as its restart is issued: the restart, every remote call, every
# status call and every gap are in it, and a call that blocks is cut where the budget ends (within). It is taken as soon as
# a FRESH status call to its door, made after the restart returned, answers within the budget: never on an answer from
# before the restart, an active unit or a journal line, and nothing but status is asked on that way. Else it is refused at
# 120 s by side, unit, elapsed time, the unit's is-active and the last journal message of its invocation (unserved). door
# stays the wait of every other door (before the restarts, a side not restarted, the final checks, roll_back, start,
# status). Its check: tools/m2/upgrade_door_wait_follows_host.sh.
# elapsed_ms: this machine's monotonic clock in milliseconds (no wall time, no other machine's clock)
elapsed_ms() { python3 -I -c 'import time; print(time.monotonic_ns() // 1000000)'; }
# secs_of <ms>: those milliseconds as seconds, as sleep and timeout take them (12.345)
secs_of() { printf '%d.%03d' "$(($1 / 1000))" "$(($1 % 1000))"; }
# withheld: the text, any run of 32 or more key-like characters (a key, a token, a digest) withheld
withheld() { sed -E 's/[A-Za-z0-9+_=-]{32,}/<withheld>/g'; }
# within <ms> <command...>: the command (a function too) in a process group of its own, killed with all it started once
# <ms> have passed (its exit is then 143); the lock's fd 9 is not handed to it
within() {
  local ms=$1 pid dog rc; shift
  set -m; "$@" 9>&- & pid=$!
  { sleep "$(secs_of "$ms")"; kill -TERM -- "-$pid"; } 9>&- > /dev/null 2>&1 & dog=$!; set +m
  wait "$pid"; rc=$?
  kill -TERM -- "-$dog" 2> /dev/null; wait "$dog" 2> /dev/null
  return "$rc"
}
# restarted <a|b>: that machine's unit is restarted on the program put in place, and its door answers a fresh status (serves);
# the budget begins as the restart is issued, and the restart command (its ssh too) is waited for within it (row
# upgrade-restart-within-door-budget): one that has not returned at 120 s is cut there (within; restart_failed). M2_CUT_AFTER=b
# (a check's own vault, tools/m2/upgrade_resume.sh): the run is killed right after B's restart, before any wait
restarted() {
  local t0; t0=$(elapsed_ms) && [ -n "$t0" ] || { WHY="the elapsed clock of this machine does not read (python3); no unit was restarted"; return 1; }
  within 120000 sc "$1" restart "$UNIT" > "$T/restart" 2>&1 || { restart_failed "$1" "$?" "$t0"; return 1; }
  [ "${M2_CUT_AFTER:-}" != "$1" ] || { rm -rf "$T"; kill -KILL $$; }
  serves "$1" "$t0"
}
# restart_failed <a|b> <its exit> <elapsed_ms when it was issued>: WHY of a restart command that did not return success. Cut
# where the budget ended (exit 143, 120 s gone): the wait's own refusal (unserved) with no status call, and the restart not
# taken as cancelled. Any other failure: the command's own error, at once
restart_failed() {
  local ms
  [ "$2" = 143 ] && ms=$(( $(elapsed_ms) - $3 )) && [ "$ms" -ge 120000 ] \
    || { WHY="\`systemctl --user restart $UNIT\` on ${1^^} failed: $(first "$T/restart")"; return 0; }
  : > "$T/$1.status.err"   # no status call followed the restart: no answer from before it is named as the last
  unserved "$1" "$ms" 0
  WHY="$WHY; the restart command had not returned when the budget ended: it is no longer waited for, and this run did not cancel it (the unit may still restart, and the invocation read may be the one before it)"
}
# serves <a|b> <elapsed_ms when the restart was issued>: the wait. A round is one fresh status call to that side's door (the
# answer in $T/<side>.status, as door leaves it), cut where the budget ends and its own timeout no longer than what is left,
# then a gap of half a second, as door's, no longer than what is left. The first answer within the budget ends the wait,
# then door's check of the vault; the time taken is said on the standard error. No answer within it: unserved
serves() {
  local side=$1 t0=$2 ms call gap n=0 ok=no
  ms=$(( $(elapsed_ms) - t0 ))
  while [ "$ms" -lt 120000 ]; do
    call=$(( 120000 - ms )); n=$((n + 1))
    [ "$call" -lt $(( ${M1_CALL_SECS:-60} * 1000 )) ] || call=$(( ${M1_CALL_SECS:-60} * 1000 ))
    M1_CALL_SECS=$(secs_of "$call") within "$call" call_status "$side" > "$T/$side.status" 2> "$T/$side.status.err" && ok=yes
    ms=$(( $(elapsed_ms) - t0 ))
    [ "$ok" = no ] || break
    gap=$(( 120000 - ms )); [ "$gap" -le 500 ] || gap=500
    [ "$gap" -le 0 ] || sleep "$(secs_of "$gap")"
    ms=$(( $(elapsed_ms) - t0 ))
  done
  [ "$ok" = yes ] && [ "$ms" -le 120000 ] || { unserved "$side" "$ms" "$n"; return 1; }
  [ -z "$A_VAULT" ] || [ "$side" = b ] || grep -q "$A_VAULT" "$T/a.status" || { WHY="\`status\` on A does not show the vault ${A_VAULT:0:12}: $(first "$T/a.status")"; return 1; }
  echo "trial.sh upgrade: ${side^^} answers status at its door $((ms / 1000)).$((ms % 1000 / 100)) s after its restart was issued (fresh status call $n after the restart)" >&2
}
# unserved <a|b> <elapsed ms> <status calls>: WHY of a restarted side whose door answered no status within 120 s, read after
# the wait in ONE remote call cut at 5 s (no readiness is asked there): the unit's is-active, its invocation now (the one the
# restart began: the restart stops the old process before it starts the new one) and that invocation's last journal
# message, at most 200 characters and withheld; or that none was available
unserved() {
  local side=$1 ms=$2 state inv msg said last
  within 5000 on "$side" "systemctl --user is-active $UNIT; i=\$(systemctl --user show -p InvocationID --value $UNIT); echo \"invocation \$i\"; case \"\$i\" in ''|*[!0-9a-f]*) ;; *) journalctl --user _SYSTEMD_INVOCATION_ID=\$i -o cat -n 1 --no-pager -q ;; esac" > "$T/$side.unserved" 2> /dev/null
  state=$(sed -n '1{s/[^a-z-]//g;p;}' "$T/$side.unserved")
  inv=$(sed -n '2s/^invocation \([0-9a-f]\{32\}\)$/\1/p' "$T/$side.unserved")
  msg=$(sed 1,2d "$T/$side.unserved" | withheld | tr '\t\r' '  ' | paste -sd ' ' - | head -c 200)
  if [ -z "$inv" ]; then said="no message of this invocation was available (no invocation of the unit was read)"
  elif [ -z "$msg" ]; then said="no message of this invocation ${inv:0:12} was available"
  else said="the last message of this invocation ${inv:0:12}: $msg"; fi
  last=$(first "$T/$side.status.err" | withheld | head -c 160 | sed 's/ *$//')
  WHY="the unit $UNIT on ${side^^} does not answer status at its door within 120 s of its restart: refused $((ms / 1000)).$((ms % 1000 / 100)) s after the restart was issued, after $3 fresh status calls (the last: ${last:-cut where the budget ended}); its is-active: ${state:-not read within 5 s}; $said"
}
upgrade() {
  stands && commit_of_tree && build || return 1
  # ONE program on both machines: put beside each copy and its digest checked there before any unit (the path's too) restarts
  put b && put a || return 1
  door a && door b || return 1
  # A pack an earlier upgrade left changed (it stopped before the Owner's act) is taken first: until that act its verbs
  # do not run, the reads of what the vault holds included. Refused while A runs the NEW program already, the new program
  # cannot have the vault: roll_back. Refused while A runs another (the state the unmended upgrade of 14:24 on 7 Dec left:
  # a program whose declaration was never taken), what runs is no working vault to keep: the new program is put in place
  # as usual, and the Owner's act of ITS declarations decides; what was not readable before is not compared after.
  local pre=""
  if ! accept_changed; then
    [ "$(stands_at a)" = old ] || { roll_back; return 1; }
    pre="before this upgrade the vault's Owner could not take the declarations of the program that ran (refused $REFUSED: $WHY)"
    echo "trial.sh upgrade: $pre; the new program is put in place and the Owner's act of its declarations decides" >&2
    REFUSED=""; WHY=""; ACCEPTED=""
    door a && door b || return 1
  fi
  local side ca cb n was lost path_was=$CHANGED sa sb unit_was b_before=b
  ca=$(jget "$T/a.status" commit); cb=$(jget "$T/b.status" commit)
  # WHERE EACH MACHINE STANDS: the program its unit runs, the new one or another. A run cut after B's restart left B on the
  # new program and A on the old: a state it knows. Then B's program may link a declaration the vault does not hold in
  # force yet, and B refuses that pack's reads until A runs the new program too and the Owner's act is taken; what B held
  # before is then read as A gives it (one vault on both).
  sa=$(stands_at a); sb=$(stands_at b)
  echo "trial.sh upgrade: A runs the $sa program, B the $sb one (the new: sha256 ${NEW_SHA:0:12}, commit $COMMIT); B then A, what is left is done" >&2
  [ -z "$(changed_in "$T/b.status")" ] || b_before=a
  if ! holds a "$T/a.before"; then
    [ -n "$pre" ] || return 1
    : > "$T/a.before"; pre="$pre; what A held before was not readable ($WHY), so it is not compared"; WHY=""
  fi
  if [ ! -s "$T/a.before" ]; then : > "$T/b.before"
  elif [ "$b_before" = b ]; then holds_soon b "$T/b.before" || return 1; else cp "$T/a.before" "$T/b.before"; fi
  put_unit a "$UNIT-path" "$(path_text)" || return 1
  [ "$CHANGED" = "$path_was" ] || sc a restart "$UNIT-path" > "$T/restart" 2>&1 || { WHY="\`systemctl --user restart $UNIT-path\` on A failed: $(first "$T/restart")"; return 1; }
  for side in b a; do
    unit_was=$CHANGED
    if [ "$side" = b ]; then put_unit b "$UNIT" "$(unit_text "$DB" "$A_MACHINE" a.door)" || return 1
    else put_unit a "$UNIT" "$(unit_text "$DA" "$B_MACHINE" b.door)" || return 1; fi
    if [ "$(stands_at "$side")" = new ] && [ "$CHANGED" = "$unit_was" ]; then
      echo "trial.sh upgrade: ${side^^} runs the new program already (an earlier run put it there); not restarted" >&2
      runs_new "$side" upgrade || return 1
    else
      # the restart, the cut and the wait on the restart's own budget (restarted, above); then what runs_new checks after door
      place "$side" && restarted "$side" && new_written "$side" upgrade || return 1
    fi
  done
  # the Owner's act for a changed pack before the read back: its verbs run only after it; B must name none either. WHOLE
  # OR NOT: when the Owner cannot take a changed declaration, the program this upgrade replaced runs again (roll_back)
  accept_changed && b_takes || { roll_back; return 1; }
  holds a "$T/a.after" && holds_soon b "$T/b.after" || return 1
  # GREEN ONLY WHEN BOTH answer at their doors on the new program with the changed declarations in force (B first)
  on_new b && on_new a || return 1
  for side in a b; do
    lost=$(lost_in "$T/$side.before" "$T/$side.after") || { WHY="what ${side^^} holds before and after the upgrade was not compared"; return 1; }
    [ -z "$lost" ] || { WHY="after the upgrade ${side^^} no longer holds $(wc -l <<< "$lost") of what it held before (a note or a turn, or a title, a version or a message's text under the same id); the first: $(head -1 <<< "$lost")"; return 1; }
    n=$(jget "$T/$side.status" commit); [ "$side" = a ] && was=$ca || was=$cb
    [ "$n" -ge "$was" ] 2>/dev/null || { WHY="after the upgrade ${side^^} is at commit $n, behind the commit $was it was at before"; return 1; }
  done
  WHY="upgraded to the program of commit $COMMIT (sha256 ${NEW_SHA:0:12}): the copy put and the unit restarted on B ($M1_HOST_B), then on A; both answer on it and hold what they held before, A $(count "$T/a.after") (commit $ca before, $(jget "$T/a.status" commit) now), B $(count "$T/b.after") (commit $cb before, $(jget "$T/b.status" commit) now); the Owner's accept-upgrade taken for: ${ACCEPTED:-no pack, none changed}${ACCEPTED_B:+ (and at the door on B for $ACCEPTED_B)}; found A on the $sa program and B on the $sb one; both name no pack as changed at their doors${pre:+; $pre}"
}

# ---- status
status() {
  stands || return 1
  local side what="" word marked note
  local -A unit commit sha put by run
  for side in a b; do
    unit[$side]=$(sc "$side" is-active "$UNIT" 2>&1)
    { read -r "commit[$side]"; read -r "sha[$side]"; read -r "put[$side]"; read -r "by[$side]"; } < <(on "$side" "cat \$HOME/$REL/bin/commit" 2>/dev/null)
    run[$side]=$(runs "$side")
  done
  what="units: $UNIT on A ${unit[a]}, on B ${unit[b]}, $UNIT-path on A $(sc a is-active "$UNIT-path" 2>&1); the vault's data: $(on a "du -sh \$HOME/$REL/data | cut -f1" 2>/dev/null) on A, $(on b "du -sh \$HOME/$REL/data | cut -f1" 2>/dev/null) on B"
  for side in a b; do
    M1_CALL_SECS=20; door "$side" && seat "$side" || { WHY="$WHY [$what]"; return 1; }
    [ -n "${run[$side]}" ] && [ "${run[$side]}" = "${sha[$side]:-}" ] \
      || { WHY="the unit on ${side^^} runs a program of sha256 ${run[$side]:0:12}, and the record beside its copy names ${sha[$side]:0:12} (commit ${commit[$side]:-none}) [$what]"; return 1; }
  done
  grep -q "$A_VAULT" "$T/b.status" && grep -Eq '"?joined"?: *true' "$T/b.status" || { WHY="\`status\` on B does not show the vault ${A_VAULT:0:12} joined: $(first "$T/b.status") [$what]"; return 1; }
  [ "${commit[a]}" = "${commit[b]}" ] && [ "${sha[a]}" = "${sha[b]}" ] \
    || { WHY="A answers on the program of commit ${commit[a]} (sha256 ${sha[a]:0:12}) and B on that of commit ${commit[b]} (sha256 ${sha[b]:0:12}): not one program [$what]"; return 1; }
  [[ "${commit[a]}" =~ ^[0-9a-f]{7,40}$ ]] || { WHY="the program in place is of no one commit: its record says ${commit[a]} [$what]"; return 1; }
  [ "${by[a]}" = upgrade ] && [ "${by[b]}" = upgrade ] || { WHY="no upgrade has put the program in place yet (A's was put by ${by[a]}, B's by ${by[b]}) [$what]"; return 1; }
  { read -r PLACE; read -r note; read -r word; read -r marked; } < <(cat "$DA/marker" 2>/dev/null)
  [ -n "${marked:-}" ] || { WHY="no marker note is recorded beside the vault (the file marker) [$what]"; return 1; }
  [ "$marked" -lt "${put[a]}" ] && [ "$marked" -lt "${put[b]}" ] || { WHY="the marker note was written at $(date -d "@$marked" '+%F %T'), after the last upgrade ($(date -d "@${put[b]}" '+%T') on B, $(date -d "@${put[a]}" '+%T') on A) [$what]"; return 1; }
  found_on a "$word" "$note" 20 || { WHY="$WHY [$what]"; return 1; }
  found_on b "$word" "$note" 60 || { WHY="$WHY [$what]"; return 1; }
  WHY="A and B answer on the program of one commit of rebuild (${commit[a]}, sha256 ${sha[a]:0:12}), and the marker note written before the last upgrade is read on both (vault ${A_VAULT:0:12}; A at commit $(jget "$T/a.status" commit), B ($M1_HOST_B) at commit $(jget "$T/b.status" commit), joined; the marker note ${note:1:12} was written at $(date -d "@$marked" '+%F %T'), the upgrade put the program on B at $(date -d "@${put[b]}" '+%T') and on A at $(date -d "@${put[a]}" '+%T'); $what)"
}

# path-unit: the path's unit text as this tree writes it, read without touching anything
if [ "$VERB" = path-unit ]; then
  DB=${DB:-<home on B>/$REL}; M1_HOST_B=${M1_HOST_B:-<B>}
  path_text; exit 0
fi
WHY=""
if "$VERB"; then echo "trial vault green: $WHY"; exit 0; else echo "trial vault red: ${WHY:-no answer}"; exit 1; fi
