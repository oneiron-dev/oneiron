#!/usr/bin/env bash
# invite_number_at_accept.sh: AN INVITATION STAYS GOOD WHATEVER ITS INVITER DOES BEFORE THE ACCEPT (row invite-number-at-accept;
# q57 of t02-first-attach-one-table: people.invite signed the admission with the inviter's NEXT number and appended it only at
# people.accept, so any act the inviter signed in between made the accept refused vault.sequence_reused).
#   [M1_PROGRAM=<oneiron>] bash tools/m2/invite_number_at_accept.sh [--keep]
# With no M1_PROGRAM, the program of this tree is built (as tools/m2/idle.sh builds it). Its OWN vault on this machine
# (tools/m1/lib.sh); no trial vault, no standing vault. The Owner invites an agent (X); then signs three other acts, each a
# signed act its receipt names (the accept of a second invitation, a role given to that person, the accept of a third);
# then accepts X's invitation: done, its receipt names the admission appended, and people.read shows X in. A second
# accept of X's invitation is refused people.invitation_closed, as today.
# One line: "invite_number_at_accept: green (...)" or "invite_number_at_accept: red (<the first answer not expected>)";
# lines "passed: ..." come before it. --keep leaves the host's folder. Exit 0 green, 1 red, 2 usage.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
# shellcheck source=../m1/lib.sh
. "$ROOT/tools/m1/lib.sh"
while [ $# -gt 0 ]; do
  case "$1" in
    --keep) M1_KEEP=1; shift ;;
    *) sed -n '2,${/^#/!q;p}' "$0"; exit 2 ;;
  esac
done
exec < /dev/null
m1_config
M1_HOST_B=""
M1_PROGRAM=${M1_PROGRAM:-}
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
T=$(mktemp -d /tmp/m2-invite-number.XXXXXX)
trap m1_cleanup EXIT

build() {
  [ -z "$M1_PROGRAM" ] || return 0
  local pkg="" bin=""
  read -r pkg bin < <(python3 -I -c 'import sys, tomllib; t = tomllib.load(open(sys.argv[1], "rb")); p = t["package"]["name"]; b = [x.get("name", p) for x in t.get("bin", [])]; print(p, b[0] if b else p)' "$ROOT/hosts/home/Cargo.toml" 2>/dev/null)
  [ -n "$pkg" ] || { WHY="no M1_PROGRAM, and this tree has no program of hosts/home to build"; return 1; }
  ( cd "$ROOT" && PATH=$HOME/.cargo/bin:$PATH && cargo build -q -p host-node && cargo build -q -p "$pkg" ) > "$T/build.log" 2>&1 \
    || { WHY="the program of this tree does not build: $(grep -m1 -E '^error' "$T/build.log" | cut -c1-200)"; return 1; }
  M1_PROGRAM=$ROOT/target/debug/$bin
  [ -x "$M1_PROGRAM" ] || { WHY="the build left no program target/debug/$bin"; return 1; }
}

M2_INVITE='{"kind":"Agent","label":"@LABEL@","lasts":86400000,"by_link":false,"asks_account":false}'
M2_ACCEPT='{"invitation":"@INVITATION@"}'
M2_ROLE='{"holder":{"kind":"Person","id":"@PERSON@"},"role":"member","reach":"Vault"}'

# acts <file>: the number of signed acts the receipt of a printed answer names
acts() { python3 -I -c 'import json, sys; print(len((json.load(open(sys.argv[1])).get("receipt") or {}).get("acts") or []))' "$1" 2>/dev/null || echo -1; }

# invite <label> <out>: the Owner's people.invite; INV and WHO are the invitation and the person to be
invite() {
  ask "people.invite of $1" "$2" oa call people.invite "$(fill "$M2_INVITE" LABEL "$1")" || return 1
  INV=$(jget "$2" invitation) || { WHY="people.invite of $1 answered no invitation: $(first "$2")"; return 1; }
  WHO=$(jget "$2" person) || { WHY="people.invite of $1 answered no person: $(first "$2")"; return 1; }
}
# accept <label> <invitation> <out>: the Owner's people.accept, done and its receipt naming one signed act (the admission)
accept() {
  ask "people.accept of $1's invitation" "$3" oa call people.accept "$(fill "$M2_ACCEPT" INVITATION "$2")" || return 1
  [ "$(jget "$3" answer)" = done ] || { WHY="people.accept of $1's invitation did not answer done: $(first "$3")"; return 1; }
  [ "$(acts "$3")" = 1 ] || { WHY="people.accept of $1's invitation names $(acts "$3") signed acts in its receipt, not the one admission: $(first "$3")"; return 1; }
}
# is_in <person>: people.read on A (who is in) names the person
is_in() {
  oa call people.read 'null' > "$T/people" 2> "$T/people.err" || { WHY="people.read on A was refused: $(first "$T/people.err" "$T/people")"; return 1; }
  grep -q -- "$1" "$T/people"
}

invite_number_at_accept() {
  local x xp y z n a1 a2 a3 word
  build && need_a || return 1
  invite "invitee x" "$T/inv.x" || return 1; x=$INV; xp=$WHO
  ! is_in "$xp" || { WHY="people.read names x (${xp:0:12}) as in before any accept: $(first "$T/people")"; return 1; }
  passed "the Owner invited x (${xp:0:12}); the invite's receipt names $(acts "$T/inv.x") signed acts"
  # three other acts the Owner signs before x's invitation is accepted
  invite "person y" "$T/inv.y" && y=$WHO && accept "y" "$INV" "$T/acc.y" || return 1
  a1=$(acts "$T/acc.y")
  ask "grant.give_role of member to y" "$T/role.y" oa call grant.give_role "$(fill "$M2_ROLE" PERSON "$y")" || return 1
  [ "$(jget "$T/role.y" answer)" = done ] || { WHY="grant.give_role of member to y did not answer done: $(first "$T/role.y")"; return 1; }
  a2=$(acts "$T/role.y")
  [ "$a2" -ge 1 ] 2>/dev/null || { WHY="grant.give_role of member to y names no signed act in its receipt: $(first "$T/role.y")"; return 1; }
  invite "person z" "$T/inv.z" && z=$WHO && accept "z" "$INV" "$T/acc.z" || return 1
  a3=$(acts "$T/acc.z")
  n=$((a1 + a2 + a3))
  passed "between x's invite and its accept the Owner signed $n acts in three calls (y's accept, y's role member, z's accept)"
  accept "x" "$x" "$T/acc.x" || return 1
  is_in "$xp" || { WHY="after its accept, people.read does not name x (${xp:0:12}) as in: ${WHY:-$(first "$T/people")}"; return 1; }
  passed "x's invitation, accepted after the Owner's $n acts: done, its admission appended, x is in"
  if oa call people.accept "$(fill "$M2_ACCEPT" INVITATION "$x")" > "$T/acc.x2" 2> "$T/acc.x2.err"; then
    WHY="a second accept of x's invitation was not refused: $(first "$T/acc.x2")"; return 1
  fi
  grep -q 'people.invitation_closed' "$T/acc.x2" "$T/acc.x2.err" \
    || { WHY="a second accept of x's invitation was refused, not with people.invitation_closed: $(first "$T/acc.x2.err" "$T/acc.x2")"; return 1; }
  passed "a second accept of x's invitation is refused people.invitation_closed"
  WHY="the Owner invited, signed $n other acts, the invitation was accepted and its person is in; a second accept is refused people.invitation_closed"
}

WHY=""
if invite_number_at_accept; then echo "invite_number_at_accept: green ($WHY)"; exit 0; else echo "invite_number_at_accept: red (${WHY:-no answer})"; exit 1; fi
