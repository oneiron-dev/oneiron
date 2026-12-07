#!/usr/bin/env bash
# git_bridge.sh: A SEAT GETS A WORKTREE THROUGH THE GIT BRIDGE AND ITS COMMIT REACHES THE BRANCH (row m3-git-bridge-core-needs,
# M3 piece 3). Host A is the machine it runs on, in its OWN vault (tools/m1/lib.sh, the seats' side as tools/m2/seat.sh); it
# touches no trial vault, no vault of the lane and no unit.
#   [M1_PROGRAM=<oneiron>] bash tools/m3/git_bridge.sh [--keep]
# With no M1_PROGRAM, the program of this tree is built as tools/m2/seat_sandbox.sh builds it. The Owner installs program
# (its port runs git on the machine) and git (the bridge, 0.2.0), and lets in two agent seats with the role member and
# their own keys: wren, given git.worktree and git.worktree.read by name, and moss, given nothing more. The check makes a
# small git repository (one commit on main). The cases, one line each:
#   worktree_made: wren's git.worktree of the repository (a new branch of its own, a folder, base main) at the seats'
#     side is kept making; git.worktree.read then reads made, at main's commit, and git lists the folder as a worktree
#     of the repository on that branch;
#   commit_on_branch: wren's session (`oneiron confine`, as a seat's session runs) commits one file in the worktree;
#     the repository's branch is at that commit, the file is in it, and main did not move;
#   refused_without_grant: moss's git.worktree is refused by name (the Gate's word), no folder is made and nothing is
#     kept under it.
#   vault_ref: the branch's commit in the vault's own ref rows (git.refs names the branch at the commit). It needs the
#     second core need, a push that carries its git objects into the vault (G3); not built, so it prints UNRUN.
# Each case prints "<case>: green (...)", "<case>: red (...)" or "<case>: UNRUN (...)"; the last line is "git bridge: green"
# or "git bridge: green, N UNRUN: <names>", or "git bridge: red (<the first case not passed>)". Exit 0 green, 1 red, 2 usage.
# M3 piece: 3
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
# shellcheck source=../m1/lib.sh
. "$ROOT/tools/m1/lib.sh"
# shellcheck source=../m2/seat.sh
. "$ROOT/tools/m2/seat.sh"
while [ $# -gt 0 ]; do
  case "$1" in
    --keep) M1_KEEP=1; shift ;;
    *) sed -n '2,${/^#/!q;p}' "$0"; exit 2 ;;
  esac
done
exec < /dev/null
m1_config
M1_HOST_B=""  # one machine: the repository, the worktree and the seats are on A
M1_PROGRAM=${M1_PROGRAM:-}
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
T=$(mktemp -d /tmp/m3-git-bridge.XXXXXX)
TB=""
trap m1_cleanup EXIT
passed() { M1_ENROL="${M1_ENROL:+$M1_ENROL; }$1"; }
M2_INVITE='{"kind":"Agent","label":"@NAME@","lasts":86400000,"by_link":false,"asks_account":false}'
M2_ACCEPT='{"invitation":"@INVITATION@"}'
M2_ROLE='{"holder":{"kind":"Person","id":"@PERSON@"},"role":"member","reach":"Vault"}'
M2_GIVE='{"holder":{"kind":"Person","id":"@PERSON@"},"role":"member","powers":@POWERS@,"reach":"Vault","kind":"Ordinary","line_maxima":{},"widens":null}'
M2_NAME_AGENT='{"agent":"@PERSON@","machine":"@MACHINE@","moved_from":null}'
STAMP=$(date +%s)
REPO=$T/repo; BRANCH="seat/wren-$STAMP"; WT=$T/wt-wren; WT_MOSS=$T/wt-moss
WREN=""; MOSS=""; MAIN=""; COMMIT=""; WHY=""

# build: M1_PROGRAM, the program of this tree, when none is named
build() {
  [ -z "$M1_PROGRAM" ] || return 0
  local pkg="" bin=""
  read -r pkg bin < <(python3 -I -c 'import sys, tomllib; t = tomllib.load(open(sys.argv[1], "rb")); p = t["package"]["name"]; b = [x.get("name", p) for x in t.get("bin", [])]; print(p, b[0] if b else p)' "$ROOT/hosts/home/Cargo.toml" 2>/dev/null)
  [ -n "$pkg" ] || { WHY="no M1_PROGRAM, and this tree has no program of hosts/home to build"; return 1; }
  ( cd "$ROOT" && PATH=$HOME/.cargo/bin:$PATH && cargo build -q -p host-node && cargo build -q -p "$pkg" ) > "$T/build.log" 2>&1 \
    || { WHY="the program of this tree does not build: $(grep -m1 -E '^error' "$T/build.log" | cut -c1-200)"; return 1; }
  M1_PROGRAM=${CARGO_TARGET_DIR:-$ROOT/target}/debug/$bin
  [ -x "$M1_PROGRAM" ] || { WHY="the build left no program $M1_PROGRAM"; return 1; }
}

# as <key folder> <args...>: the program at the seats' side of A's door, proved by that seat's own key
as() { local k=$1; shift; ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$T/a.seat" timeout "${M1_CALL_SECS:-60}" "$M1_PROGRAM" --as "$k" "$@" ); }
actor() { python3 -I -c '
import json, sys
a = json.load(open(sys.argv[1]))["receipt"]["actor"]
if a.get("kind") != "Person": sys.exit(1)
print(a["id"])' "$1" 2>/dev/null; }
# field <file> <python expression over d, the call's output>
field() { python3 -I -c '
import json, sys
d = json.load(open(sys.argv[1])); d = d["output"] if isinstance(d, dict) and "output" in d else d
r = eval(sys.argv[2], {"d": d})
print(r if isinstance(r, str) else json.dumps(r))' "$1" "$2" 2>/dev/null; }

# make_seat <name> <variable>: the Owner's acts at A's door: the agent invited and let in, the role member, A named for
# it, its key made in $T/<name> and enrolled; the seat's person id is put in <variable>
make_seat() {
  local name=$1 var=$2 inv person k=$T/$1 enrol call i
  ask "people.invite of the agent $name on A" "$T/$name.inv" oa call people.invite "$(fill "$M2_INVITE" NAME "$name")" || return 1
  inv=$(unwrap < "$T/$name.inv" > "$T/$name.inv.json" && jget "$T/$name.inv.json" invitation) || { WHY="people.invite of $name on A answered no invitation: $(first "$T/$name.inv")"; return 1; }
  person=$(jget "$T/$name.inv.json" person) || { WHY="people.invite of $name on A answered no person: $(first "$T/$name.inv")"; return 1; }
  ask "people.accept of $name's invitation on A" "$T/$name.acc" oa call people.accept "$(fill "$M2_ACCEPT" INVITATION "$inv")" || return 1
  ask "grant.give_role of member to $name on A" "$T/$name.role" oa call grant.give_role "$(fill "$M2_ROLE" PERSON "$person")" || return 1
  [ "$(jget "$T/$name.role" answer)" = done ] || { WHY="grant.give_role of member to $name on A did not answer done: $(first "$T/$name.role")"; return 1; }
  ask "machine.name_agent of $name on A" "$T/$name.named" oa call machine.name_agent "$(fill "$M2_NAME_AGENT" PERSON "$person" MACHINE "$A_MACHINE")" || return 1
  ask "\`key new <folder> --person <$name>\` on A" "$T/$name.key" oa key new "$k" --person "$person" || return 1
  enrol=$(jget "$T/$name.key" args_raw) || { WHY="\`key new --person\` for $name on A printed no args_raw: $(first "$T/$name.key")"; return 1; }
  call="m3-git-bridge-enrol-$name-$(basename "$T")"
  oa call people.enrol_key --call "$call" --args-raw "$enrol" > "$T/a.enrol" 2> "$T/a.enrol.err" || { WHY="people.enrol_key of $name's key on A was refused: $(first "$T/a.enrol.err" "$T/a.enrol")"; return 1; }
  case "$(jget "$T/a.enrol" answer)" in
    done) ;;
    held) owners_confirm "$call" "$enrol" || return 1 ;;
    *) WHY="people.enrol_key of $name's key on A answered neither done nor held: $(first "$T/a.enrol")"; return 1 ;;
  esac
  for i in $(seq 1 60); do as "$k" call people.read null > "$T/$name.speaks" 2> "$T/$name.speaks.err" && break; sleep 0.5; done
  [ "$(actor "$T/$name.speaks")" = "$person" ] || { WHY="people.read at the seats' side with $name's key was not answered as $name: $(first "$T/$name.speaks.err" "$T/$name.speaks")"; return 1; }
  printf -v "$var" '%s' "$person"
}

# give_worktree: the Owner gives wren the powers of git.worktree and git.worktree.read by name, in a Grant of the role
# member (so its work goes as a member's reversible work does, with no ask); pack.list_verbs says which power each verb
# asks; moss is given nothing more
give_worktree() {
  ask "pack.list_verbs on A" "$T/verbs" oa call pack.list_verbs null || return 1
  local powers
  powers=$(python3 -I -c '
import json, sys
d = json.load(open(sys.argv[1])); verbs = d["output"] if isinstance(d, dict) and "output" in d else d
by = {v["name"]: v["power"] for v in verbs if isinstance(v, dict) and "name" in v and "power" in v}
want = ["git.worktree", "git.worktree.read"]
missing = [n for n in want if n not in by]
if missing: print("the whole list does not name " + ", ".join(missing), file=sys.stderr); sys.exit(1)
print(json.dumps(sorted({by[n] for n in want}), separators=(",", ":")))' "$T/verbs" 2> "$T/verbs.err") \
    || { WHY="pack.list_verbs on A does not give git.worktree and git.worktree.read: $(first "$T/verbs.err" "$T/verbs")"; return 1; }
  ask "grant.give of $powers to wren on A" "$T/give" oa call grant.give "$(fill "$M2_GIVE" PERSON "$WREN" POWERS "$powers")" || return 1
  [ "$(jget "$T/give" answer)" = done ] || { WHY="grant.give of $powers to wren on A did not answer done: $(first "$T/give")"; return 1; }
}

# make_repo: the check's small git repository, one commit on main
make_repo() {
  (
    set -e
    git init -q -b main "$REPO"; cd "$REPO"
    git config user.name owner; git config user.email owner@example.invalid; git config commit.gpgsign false
    echo "the check's small repository" > README; git add README; git commit -q -m "the first commit"
  ) > "$T/repo.log" 2>&1 || { WHY="the check's small git repository was not made: $(first "$T/repo.log")"; return 1; }
  MAIN=$(git -C "$REPO" rev-parse main)
}

worktree_args() { python3 -I -c 'import json, sys; print(json.dumps({"repository": sys.argv[1], "branch": sys.argv[2], "worktree": sys.argv[3], "base": "main"}))' "$REPO" "$1" "$2"; }

set_up() { build && need_a && need_pack program && need_pack git && make_seat wren WREN && make_seat moss MOSS && give_worktree && make_repo; }

worktree_made() {
  as "$T/wren" call git.worktree "$(worktree_args "$BRANCH" "$WT")" > "$T/wt" 2> "$T/wt.err" \
    || { WHY="wren's git.worktree was refused: $(first "$T/wt.err" "$T/wt")"; return 1; }
  [ "$(field "$T/wt" 'd["state"]')" = Making ] || { WHY="wren's git.worktree did not answer Making: $(first "$T/wt")"; return 1; }
  local i st=""
  for i in $(seq 1 90); do
    as "$T/wren" call git.worktree.read "\"$WT\"" > "$T/wt.read" 2> "$T/wt.read.err"
    st=$(field "$T/wt.read" 'd["state"]'); [ -n "$st" ] && [ "$st" != Making ] && break; sleep 1
  done
  [ "$st" = Made ] || { WHY="git.worktree.read of wren's folder does not read Made in 90 s (last ${st:-none}): $(first "$T/wt.read.err" "$T/wt.read")"; return 1; }
  [ "$(field "$T/wt.read" 'd["who"]')" = "$WREN" ] || { WHY="git.worktree.read does not name wren as who asked: $(first "$T/wt.read")"; return 1; }
  [ "$(field "$T/wt.read" 'd["commit"]')" = "$MAIN" ] || { WHY="the worktree's commit is not main's $MAIN: $(first "$T/wt.read")"; return 1; }
  git -C "$REPO" worktree list --porcelain > "$T/wt.list" 2>&1
  grep -qxF "worktree $WT" "$T/wt.list" && grep -qxF "branch refs/heads/$BRANCH" "$T/wt.list" \
    || { WHY="git does not list $WT as a worktree of the repository on $BRANCH: $(first "$T/wt.list")"; return 1; }
  WHY="wren (person ${WREN:0:12}) asked git.worktree at the seats' side; it read Made at main's commit ${MAIN:0:12}, and git lists the folder as a worktree of the repository on $BRANCH"
}

commit_on_branch() {
  [ -d "$WT" ] || { WHY="no worktree to commit in (worktree_made did not pass)"; return 1; }
  ( cd "$WT" && timeout 120 "$M1_PROGRAM" confine --hide "$T/a.data" --hide "$T/a.keys" --keep "$T/a.seat" -- \
      sh -c 'echo "made by the seat wren" > seat.txt && git add seat.txt && git -c commit.gpgsign=false -c user.name=wren -c user.email=wren@example.invalid commit -q -m "the seat commits one file" && git rev-parse HEAD' ) \
    > "$T/commit" 2> "$T/commit.err" || { WHY="wren's session did not commit in its worktree: $(first "$T/commit.err" "$T/commit")"; return 1; }
  COMMIT=$(tail -1 "$T/commit")
  local on; on=$(git -C "$REPO" rev-parse "refs/heads/$BRANCH" 2>&1)
  [ -n "$COMMIT" ] && [ "$on" = "$COMMIT" ] || { WHY="the repository's $BRANCH is at ${on:0:40}, not at the seat's commit ${COMMIT:-none}"; return 1; }
  [ "$(git -C "$REPO" show "$BRANCH:seat.txt" 2>&1)" = "made by the seat wren" ] || { WHY="the file the seat committed is not in $BRANCH's tree"; return 1; }
  [ "$(git -C "$REPO" rev-parse main)" = "$MAIN" ] || { WHY="main moved"; return 1; }
  WHY="wren's session (confined) committed seat.txt in its worktree; the repository's $BRANCH is at ${COMMIT:0:12} with the file, main stayed at ${MAIN:0:12}"
}

refused_without_grant() {
  if as "$T/moss" call git.worktree "$(worktree_args "seat/moss-$STAMP" "$WT_MOSS")" > "$T/moss.wt" 2> "$T/moss.wt.err"; then
    WHY="moss, without git.worktree, was answered: $(first "$T/moss.wt")"; return 1
  fi
  local word; word=$(grep -oE '\b[a-z_]+\.[a-z_]+\b' "$T/moss.wt.err" | grep -vE '^git\.(worktree|worktree\.read)$' | head -1)
  [ -n "$word" ] || { WHY="moss's git.worktree was refused with no word: $(first "$T/moss.wt.err")"; return 1; }
  grep -q 'git.worktree' "$T/moss.wt.err" || grep -qE 'missing_power|not_granted|no_power' "$T/moss.wt.err" \
    || { WHY="moss's refusal ($word) names neither the verb nor a missing power: $(first "$T/moss.wt.err")"; return 1; }
  sleep "${M1_TURN_SECS:-2}"
  [ ! -e "$WT_MOSS" ] || { WHY="a folder $WT_MOSS was made for moss"; return 1; }
  git -C "$REPO" show-ref --verify -q "refs/heads/seat/moss-$STAMP" && { WHY="a branch seat/moss-$STAMP was made for moss"; return 1; }
  oa call git.worktree.read "\"$WT_MOSS\"" > "$T/moss.read" 2> "$T/moss.read.err"
  grep -q 'git.no_such_worktree' "$T/moss.read.err" || { WHY="the Owner's git.worktree.read of moss's folder did not answer git.no_such_worktree: $(first "$T/moss.read.err" "$T/moss.read")"; return 1; }
  WHY="moss (person ${MOSS:0:12}, member, not given git.worktree) was refused $word; no folder, no branch and nothing kept"
}

CASES=(worktree_made commit_on_branch refused_without_grant)
UNRUN=(vault_ref)
UNRUN_WHY="the branch's commit in the vault's own ref rows (git.refs) needs a push that carries its git objects into the vault (G3, the second core need), not built"
if ! set_up; then
  echo "git bridge: red (the set-up: ${WHY:-no answer})"; exit 1
fi
red=""
for c in "${CASES[@]}"; do
  WHY=""
  if "$c"; then echo "$c: green ($WHY)"; else echo "$c: red (${WHY:-no answer})"; red=${red:-"$c: ${WHY:-no answer}"}; fi
done
for c in "${UNRUN[@]}"; do echo "$c: UNRUN ($UNRUN_WHY)"; done
[ -z "$red" ] || { echo "git bridge: red ($red)"; exit 1; }
if [ ${#UNRUN[@]} -eq 0 ]; then echo "git bridge: green"; else echo "git bridge: green, ${#UNRUN[@]} UNRUN: ${UNRUN[*]}"; fi
exit 0
