#!/usr/bin/env bash
# vault_outlives.sh: A VAULT OUTLIVES THE CODE THAT WROTE IT (row vault-upgrade). Host A is the machine it runs on, host B is
# reached by ssh at M1_HOST_B (tools/m1/lib.sh; from the environment or ~/.config/oneiron/m1.env).
#   [M1_PROGRAM=<oneiron of the head>] [M2_OLD_REV=<commit>] [M2_OLD_PROGRAM=<oneiron built at M2_OLD_REV>]
#   [M2_OLD_CLONE=<a git clone that holds M2_OLD_REV>] bash tools/m2/vault_outlives.sh [--keep] [--old-only]
# The OLD program is the program oneiron (hosts/home) of commit M2_OLD_REV (default b9daead012, an older commit of rebuild):
# its source is taken with `git archive` from M2_OLD_CLONE or from the clone this tree is in, and built once into
# ${XDG_CACHE_HOME:-~/.cache}/oneiron-m2/old-host/<commit> (a file STAMP there names the commit; a later run takes the
# program from there). With no M1_PROGRAM, the program of this tree is built as tools/m2/note_pin.sh builds it.
# It runs alone, in its OWN vault (it touches no trial vault): the old program makes the vault on A, installs notes and
# talk, writes notes, a room with a thread of two turns, a claim and the crypto policy at its next revision; B joins under
# the old program and writes a note too. Every one of them is read back on A and on B under the old program (kept as the
# baseline). Both hosts stop; the data folders are hashed. The head's program then opens the same folders on A and on B
# (the Owner's accept-upgrade at A's door for each pack status names as changed, as tools/m2/trial.sh upgrade does), every
# item is read again on A and on B and must give every field the old read gave, unchanged; a new note written on A under
# the head lands on B and one written on B lands on A. Nothing in the folders is edited by the check.
# Lines "passed: ..." then one line "vault outlives: green (...)" or "vault outlives: red (<the first answer not expected>)".
# --keep leaves the hosts' folders; --old-only builds the old program and stops. Exit 0 green, 1 red, 2 usage.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
# shellcheck source=../m1/lib.sh
. "$HERE/../m1/lib.sh"
OLD_ONLY=0
while [ $# -gt 0 ]; do
  case "$1" in
    --keep) M1_KEEP=1; shift ;;
    --old-only) OLD_ONLY=1; shift ;;
    *) sed -n '2,${/^#/!q;p}' "$0"; exit 2 ;;
  esac
done
exec < /dev/null
m1_config
M1_PROGRAM=${M1_PROGRAM:-}
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
M2_OLD_REV=${M2_OLD_REV:-b9daead012}
M2_OLD_PROGRAM=${M2_OLD_PROGRAM:-}
case "$M2_OLD_PROGRAM" in ""|/*) ;; *) M2_OLD_PROGRAM=$PWD/$M2_OLD_PROGRAM ;; esac
M2_OLD_CLONE=${M2_OLD_CLONE:-}
OLD_CACHE=${M2_OLD_CACHE:-${XDG_CACHE_HOME:-$HOME/.cache}/oneiron-m2/old-host}
T=$(mktemp -d /tmp/m2-vault-outlives.XXXXXX)
trap m1_cleanup EXIT
OLD_COMMIT=""; HEAD_PROGRAM=""; OLD_HOW=""

# ---- the two programs
# program_of <cargo toml>: "<package> <bin>" of the program of hosts/home
program_of() { python3 -I -c 'import sys, tomllib; t = tomllib.load(open(sys.argv[1], "rb")); p = t["package"]["name"]; b = [x.get("name", p) for x in t.get("bin", [])]; print(p, b[0] if b else p)' "$1" 2>/dev/null; }
# build_old: M2_OLD_PROGRAM and OLD_COMMIT (the full commit), from the cache or built there from a clone's archive of M2_OLD_REV
build_old() {
  if [ -n "$M2_OLD_PROGRAM" ]; then
    [ -x "$M2_OLD_PROGRAM" ] || { WHY="M2_OLD_PROGRAM names no program that runs: $M2_OLD_PROGRAM"; return 1; }
    OLD_COMMIT=$M2_OLD_REV; OLD_HOW="the program given as M2_OLD_PROGRAM"; return 0
  fi
  local clone="" c
  for c in "$M2_OLD_CLONE" "$ROOT"; do
    [ -n "$c" ] && OLD_COMMIT=$(git -C "$c" rev-parse --verify -q "$M2_OLD_REV^{commit}" 2>/dev/null) && { clone=$c; break; }
  done
  local dir
  if [ -z "$clone" ]; then   # no clone at hand: a program this check built before, whose stamp names the commit
    for dir in "$OLD_CACHE"/*/; do
      [ -x "$dir/oneiron" ] && [ -f "$dir/STAMP" ] || continue
      case "$(head -1 "$dir/STAMP")" in "$M2_OLD_REV"*) OLD_COMMIT=$(head -1 "$dir/STAMP"); M2_OLD_PROGRAM=$dir/oneiron
        OLD_HOW="built by this check from the archive of that commit (cached, its STAMP names the commit)"; return 0 ;; esac
    done
    WHY="no program of commit $M2_OLD_REV: no clone holds it (M2_OLD_CLONE ${M2_OLD_CLONE:-unset}, and this tree is not a clone) and none was built before in $OLD_CACHE"; return 1
  fi
  dir=$OLD_CACHE/$OLD_COMMIT
  if [ -x "$dir/oneiron" ] && [ "$(head -1 "$dir/STAMP" 2>/dev/null)" = "$OLD_COMMIT" ]; then
    M2_OLD_PROGRAM=$dir/oneiron; OLD_HOW="built by this check from the archive of that commit (cached)"; return 0
  fi
  mkdir -p "$dir" && rm -rf "$dir/src" && mkdir "$dir/src" || { WHY="no folder $dir for the old program"; return 1; }
  git -C "$clone" archive "$OLD_COMMIT" | tar -x -C "$dir/src" || { WHY="\`git archive $OLD_COMMIT\` of the clone did not unpack into $dir/src"; return 1; }
  local pkg="" bin=""
  read -r pkg bin < <(program_of "$dir/src/hosts/home/Cargo.toml")
  [ -n "$pkg" ] || { WHY="commit $OLD_COMMIT has no program of hosts/home to build"; return 1; }
  ( cd "$dir/src" && PATH=$HOME/.cargo/bin:$PATH && CARGO_TARGET_DIR=$dir/target cargo build -q -p "$pkg" --bin "$bin" ) > "$dir/build.log" 2>&1 \
    || { WHY="the program of commit $OLD_COMMIT does not build: $(grep -m1 -E '^error' "$dir/build.log" | cut -c1-200)"; return 1; }
  cp "$dir/target/debug/$bin" "$dir/oneiron" && echo "$OLD_COMMIT" > "$dir/STAMP" || { WHY="the build of commit $OLD_COMMIT left no program"; return 1; }
  M2_OLD_PROGRAM=$dir/oneiron; OLD_HOW="built by this check from the archive of that commit"
}
# build_head: the program of this tree, as tools/m2/note_pin.sh builds it, when M1_PROGRAM names none
build_head() {
  if [ -z "$M1_PROGRAM" ]; then
    local pkg="" bin=""
    read -r pkg bin < <(program_of "$ROOT/hosts/home/Cargo.toml")
    [ -n "$pkg" ] || { WHY="no M1_PROGRAM, and this tree has no program of hosts/home to build"; return 1; }
    ( cd "$ROOT" && PATH=$HOME/.cargo/bin:$PATH && cargo build -q -p host-node && cargo build -q -p "$pkg" ) > "$T/build.log" 2>&1 \
      || { WHY="the program of this tree does not build: $(grep -m1 -E '^error' "$T/build.log" | cut -c1-200)"; return 1; }
    M1_PROGRAM=$ROOT/target/debug/$bin
  fi
  [ -x "$M1_PROGRAM" ] || { WHY="the build left no program $M1_PROGRAM"; return 1; }
  HEAD_PROGRAM=$M1_PROGRAM
}

# ---- the items the old program writes, and their reads: NAMES[i] in words, VERBS[i], ARGS[i], PLACED[i] (yes: --place)
NAMES=(); VERBS=(); ARGS=(); PLACED=()
item() { NAMES+=("$1"); VERBS+=("$2"); ARGS+=("$3"); PLACED+=("$4"); }
# read_item <a|b> <i> <out>: the read of item i on that machine (B: the Owner's own key there)
read_item() {
  local side=$1 i=$2 out=$3 place=()
  [ "${PLACED[$i]}" = yes ] && place=(--place "$PLACE")
  if [ "$side" = a ]; then oa call "${VERBS[$i]}" "${place[@]}" "${ARGS[$i]}" > "$out" 2> "$out.err"
  else ob --as "$TB/ann" call "${VERBS[$i]}" "${place[@]}" "${ARGS[$i]}" > "$out" 2> "$out.err"; fi
}
# same <old read> <new read>: empty when the new read answers as the old did and gives every field of the old read's output
# unchanged (a field the new program adds is not a change of what was written); else the first that differs
same() { python3 -I -c '
import json, sys
def load(p):
    try: return json.load(open(p))
    except Exception: return None
a, b = load(sys.argv[1]), load(sys.argv[2])
if not isinstance(b, dict): print("no answer to read: " + open(sys.argv[2]).read()[:200] + open(sys.argv[2] + ".err").read()[:200]); sys.exit(0)
if a.get("answer") != b.get("answer"): print("the answer " + json.dumps(a.get("answer")) + " is now " + json.dumps(b.get("answer")) + ": " + json.dumps(b)[:200]); sys.exit(0)
def diff(x, y, path):
    if isinstance(x, dict):
        if not isinstance(y, dict): return path + " is no longer a map: " + json.dumps(y)[:120]
        for k, v in x.items():
            if k not in y: return path + "/" + k + " is gone"
            r = diff(v, y[k], path + "/" + k)
            if r: return r
        return None
    if isinstance(x, list):
        if not isinstance(y, list) or len(x) != len(y): return path + " held " + str(len(x)) + " entries and now holds " + (str(len(y)) if isinstance(y, list) else json.dumps(y)[:80])
        for n, (v, w) in enumerate(zip(x, y)):
            r = diff(v, w, path + "[" + str(n) + "]")
            if r: return r
        return None
    return None if x == y else path + " was " + json.dumps(x)[:100] + " and is now " + json.dumps(y)[:100]
r = diff(a.get("output"), b.get("output"), "output")
if r: print(r)' "$1" "$2" 2>&1; }
# read_all <a|b> <tag> [seconds]: every item read on that machine into $T/<tag>.<i>; each must give what the baseline gave
# (the old program's read on A), within the seconds (default 1 try)
read_all() {
  local side=$1 tag=$2 secs=${3:-1} i k d
  for i in "${!NAMES[@]}"; do
    for k in $(seq 1 "$secs"); do
      read_item "$side" "$i" "$T/$tag.$i"
      d=$(same "$T/base.$i" "$T/$tag.$i")
      [ -z "$d" ] && break
      sleep 1
    done
    [ -z "$d" ] || { WHY="${NAMES[$i]} ($tag on ${side^^}, ${VERBS[$i]}) does not read back as the old program read it on A: $d"; return 1; }
  done
}
# folder_hash <a|b>: sha256 of every file of the machine's data and keys folders, by path
folder_hash() {
  local cmd='find data keys -type f -print0 2>/dev/null | LC_ALL=C sort -z | xargs -0 sha256sum | sha256sum | cut -c1-64'
  if [ "$1" = a ]; then ( cd "$T" && mkdir -p hash && ln -sfn "$T/a.data" hash/data && ln -sfn "$T/a.keys" hash/keys && cd hash && find -L data keys -type f -print0 2>/dev/null | LC_ALL=C sort -z | xargs -0 sha256sum | sha256sum | cut -c1-64 )
  else on_b "mkdir -p $TB/hash && ln -sfn $TB/b.data $TB/hash/data && ln -sfn $TB/b.keys $TB/hash/keys && cd $TB/hash && ${cmd/find /find -L }"; fi
}
# changed_names <status file>: the packs status names as changed
changed_names() { python3 -I -c 'import json, sys; print(" ".join(c["pack"] for c in json.load(open(sys.argv[1])).get("packs_changed") or []))' "$1" 2>/dev/null; }
ACCEPTED=""
# accept_changed: the Owner's `accept-upgrade <pack>` at A's door for each pack status on A names as changed (tools/m2/trial.sh)
accept_changed() {
  local pack
  ask "\`status\` on A under the head's program" "$T/a.changed" oa status || return 1
  for pack in $(changed_names "$T/a.changed"); do
    ask "\`accept-upgrade $pack\` at A's door, the Owner's act" "$T/a.accept.$pack" oa accept-upgrade "$pack" || return 1
    [ "$(jget "$T/a.accept.$pack" answer)" = done ] || { WHY="\`accept-upgrade $pack\` at A's door did not answer done: $(first "$T/a.accept.$pack")"; return 1; }
    ACCEPTED="${ACCEPTED:+$ACCEPTED, }$pack"
  done
  [ -z "$ACCEPTED" ] && return 0
  sleep "${M1_TURN_SECS:-2}"   # as an install, the act comes into force at the host's next turn
  ask "\`status\` on A after the Owner's acts" "$T/a.changed" oa status || return 1
  [ -z "$(changed_names "$T/a.changed")" ] || { WHY="after the Owner's accept-upgrade of $ACCEPTED, status on A still names as changed: $(changed_names "$T/a.changed")"; return 1; }
  passed "the Owner's accept-upgrade at A's door took the changed declarations of: $ACCEPTED"
}

outlives() {
  [ -n "$M1_HOST_B" ] || { WHY="no second machine: M1_HOST_B is not set (nor in $M1_CONF_FILE)"; return 1; }
  build_old || return 1
  passed "the old program: commit ${OLD_COMMIT:0:12}, $OLD_HOW"
  [ "$OLD_ONLY" = 1 ] && { WHY="--old-only: the old program of commit ${OLD_COMMIT:0:12} is $M2_OLD_PROGRAM"; return 1; }
  build_head || return 1
  # ---- the vault made and written by the OLD program, on A and on B
  M1_PROGRAM=$M2_OLD_PROGRAM
  need_a && need_pack notes && need_pack talk || return 1
  local i note room turn row before next revision
  for i in 1 2 3; do
    a_note "Old orchard $i" "row $i of the old orchard: the pear by the wall number $i was grafted in the spring and kept" || return 1
    item "note $i written on A" memory.read_row "$(entity_key "$NOTE")" yes
    [ "$i" = 1 ] && note=$NOTE
  done
  ask "scope.make_room on A under the old program" "$T/rm" oa call scope.make_room --place "$PLACE" "$M1_MAKE_ROOM" || return 1
  room=$(room_made "$T/rm") || { WHY="scope.make_room on A under the old program made no room: $(first "$T/rm")"; return 1; }
  ask "talk.turn.post on A under the old program" "$T/t1" oa call talk.turn.post --place "$PLACE" "$(fill "$M1_TURN" ROOM "$room" THREAD null HEAD null TEXT "which pears are kept through the winter")" || return 1
  turn=$(unwrap < "$T/t1" > "$T/t1.json" && jget "$T/t1.json" turn) || { WHY="talk.turn.post on A under the old program answered no turn: $(first "$T/t1")"; return 1; }
  ask "talk.turn.post of a reply on A under the old program" "$T/t2" oa call talk.turn.post --place "$PLACE" "$(fill "$M1_TURN" ROOM "$room" THREAD "\"$turn\"" HEAD "\"$turn\"" TEXT "the ones by the wall, in the cold room")" || return 1
  item "the room's thread of two turns" talk.read.thread "$(fill "$M1_THREAD" ROOM "$room" TURN "$turn")" yes
  ask "memory.state_claim on A under the old program" "$T/sc" oa call memory.state_claim --place "$PLACE" "$(fill "$M1_CLAIM" NOTE "$note" VALUE "pear")" || return 1
  row=$(unwrap < "$T/sc") || { WHY="memory.state_claim on A under the old program answered no row: $(first "$T/sc")"; return 1; }
  item "the claim" memory.read_row "$row" yes
  ask "setting.read of vault.crypto_policy on A under the old program" "$T/pr" oa call setting.read "$M1_POLICY_READ" || return 1
  next=$(next_policy "$T/pr" 2> "$T/pr.rev") || { WHY="the policy read on A under the old program has no form to state again: $(first "$T/pr")"; return 1; }
  revision=$(cat "$T/pr.rev")
  ask "setting.set of vault.crypto_policy at revision $revision on A under the old program" "$T/ps" oa call setting.set "$(fill "$M1_POLICY_SET" VALUE "$next")" || return 1
  item "the crypto policy at revision $revision" setting.read "$M1_POLICY_READ" no
  need_b || return 1
  b_note "Old orchard on B" "written on the second machine under the old program: the quince is picked last" || return 1
  item "the note written on B" memory.read_row "$(entity_key "$NOTE")" yes
  found_on a quince "$NOTE" 60 || return 1
  for i in "${!NAMES[@]}"; do read_item a "$i" "$T/base.$i"
    [ "$(jget "$T/base.$i" answer)" = done ] || { WHY="${NAMES[$i]}: ${VERBS[$i]} on A under the old program did not answer done: $(first "$T/base.$i" "$T/base.$i.err")"; return 1; }
  done
  read_all a old.a || { WHY="under the old program itself, a second read differs: $WHY"; return 1; }
  read_all b old.b 60 || return 1
  passed "the old program wrote, on A and on B, ${#NAMES[@]} items (4 notes, a room's thread of two turns, a claim, the crypto policy at revision $revision); each reads the same on A and on B"
  # ---- both hosts stop; the folders are hashed and opened by the HEAD's program as the old one left them
  stop_a; stop_b
  local ha hb
  ha=$(folder_hash a); hb=$(folder_hash b)
  [ -n "$ha" ] && [ -n "$hb" ] || { WHY="the data folders after the old hosts stopped could not be hashed"; return 1; }
  M1_PROGRAM=$HEAD_PROGRAM
  scp -q -o BatchMode=yes "$M1_PROGRAM" "$M1_HOST_B:$TB/o.head" 2>"$T/b.scp.err" && on_b "mv -f $TB/o.head $TB/o" 2>>"$T/b.scp.err" \
    || { WHY="the head's program does not copy to B: $(first "$T/b.scp.err")"; return 1; }
  [ "$(folder_hash a)" = "$ha" ] && [ "$(folder_hash b)" = "$hb" ] || { WHY="a data folder changed while no host ran"; return 1; }
  start_b --peer "$A_MACHINE=$(peer_door_of_a)" || return 1
  start_a "${A_FLAGS[@]}" || return 1
  grep -q "$A_VAULT" "$T/a.status" || { WHY="\`status\` on A under the head's program does not show the vault $A_VAULT: $(first "$T/a.status")"; return 1; }
  passed "the head's program opened the folders the old hosts left (A sha256 ${ha:0:12}, B sha256 ${hb:0:12}, unchanged until the start) on A and on B"
  accept_changed || return 1
  read_all a new.a 30 || return 1
  read_all b new.b 60 || return 1
  passed "under the head's program every item reads on A and on B with every field the old program's read gave"
  # ---- a new write lands on both machines
  a_note "New orchard on A" "written on the first machine under the head: the medlar waits for the frost" || return 1
  found_on b medlar "$NOTE" 60 || return 1
  b_note "New orchard on B" "written on the second machine under the head: the walnut is shelled in november" || return 1
  found_on a walnut "$NOTE" 60 || return 1
  passed "a note written on A under the head's program is found on B, and one written on B is found on A"
  read_all a end.a && read_all b end.b || return 1
  WHY="its own vault ${A_VAULT:0:12}, made and written on A and on B ($M1_HOST_B) by the program of commit ${OLD_COMMIT:0:12} ($OLD_HOW): ${#NAMES[@]} items (4 notes, a room's thread of two turns, a claim, the crypto policy at revision $revision) read back the same under the head's program on A and on B; the folders were opened as the old hosts left them (sha256 A ${ha:0:12}, B ${hb:0:12}), nothing edited or dropped by hand; the Owner's accept-upgrade taken for: ${ACCEPTED:-no pack, none changed}; a new note on A landed on B and one on B landed on A"
}

WHY=""
if outlives; then echo "vault outlives: green ($WHY)"; exit 0
else echo "vault outlives: red (${WHY:-no answer})"; exit 1; fi
