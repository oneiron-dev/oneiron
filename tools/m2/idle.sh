#!/usr/bin/env bash
# idle.sh: A JOINED PAIR THAT NOBODY WRITES TO COMMITS NOTHING (row m2-idle-pair; q20, the first hole the trial vault
# showed: with no writer, each machine of a joined pair committed 7 times a second and its journal grew 3 MB a minute).
# Host A is the machine it runs on; host B is reached by ssh at M1_HOST_B (the environment, else m1.env, as tools/m1 reads
# it; unset: a second host on this machine, and the check stays red).
#   [M1_PROGRAM=<oneiron>] [M1_HOST_B=<ssh name>] [M2_IDLE_SECS=60] bash tools/m2/idle.sh [--keep]
# With no M1_PROGRAM, the program of this tree is built as M1's grader builds it (host-node, then the program of
# hosts/home). Its own vault on A and on B (tools/m1/lib.sh): made on A, B joined; a note written on A is read on B; the
# pair is let come to rest (in step: both commit numbers unchanged over 5 s, at most 60 s); then 60 s with no writer, the
# commit number (`status`) and the bytes of the journal (data/oneiron.journal) of each machine read at the start and at
# the end; then a note written on B is read on A (the pair still carries). One line, "idle pair green: ..." or
# "idle pair red: <the first answer not expected>", the machine and its numbers named; lines "passed: ..." (the Owner's
# confirms) come before it. Its hosts are stopped. --keep leaves both hosts' folders. Exit 0 green, 1 red, 2 usage.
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
# No input of its own: each ssh to B would read the caller's standard input.
exec < /dev/null
m1_config
M1_PROGRAM=${M1_PROGRAM:-}
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
SECS=${M2_IDLE_SECS:-60}
T=$(mktemp -d /tmp/m2-idle.XXXXXX)
trap m1_cleanup EXIT

# build: M1_PROGRAM, the program of this tree (as tools/m2/trial.sh builds it), when none is named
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
# reading <a|b>: "<commit> <journal bytes>" of that machine now
reading() {
  local c j
  if [ "$1" = a ]; then oa status > "$T/a.idle" 2>&1; c=$(jget "$T/a.idle" commit); j=$(stat -c %s "$T/a.data/oneiron.journal" 2>/dev/null)
  else ob status > "$T/b.idle" 2>&1; c=$(jget "$T/b.idle" commit); j=$(on_b "stat -c %s $TB/b.data/oneiron.journal" 2>/dev/null); fi
  [[ "$c" =~ ^[0-9]+$ && "$j" =~ ^[0-9]+$ ]] || { WHY="\`status\` or the journal's size on ${1^^} could not be read: $(first "$T/$1.idle")"; return 1; }
  echo "$c $j"
}
# in_step: both machines' commit numbers unchanged over 5 s, within 60 s
in_step() {
  local a0 b0 a1 b1 i
  a0=$(reading a) && b0=$(reading b) || return 1
  for i in $(seq 1 12); do
    sleep 5
    a1=$(reading a) && b1=$(reading b) || return 1
    [ "${a1% *}" = "${a0% *}" ] && [ "${b1% *}" = "${b0% *}" ] && return 0
    a0=$a1; b0=$b1
  done
  WHY="the pair does not come to rest after a note: in 60 s, no 5 s without a commit (last: A at commit ${a1% *}, B at commit ${b1% *})"; return 1
}

idle() {
  build || return 1
  need_a && need_pack notes && need_b || return 1
  a_note "Before the quiet" "a hornbeam note written on the first machine before the quiet minute" || return 1
  local na=$NOTE
  found_on b hornbeam "$na" 90 || return 1
  in_step || return 1
  local a0 b0 a1 b1
  a0=$(reading a) && b0=$(reading b) || return 1
  sleep "$SECS"
  a1=$(reading a) && b1=$(reading b) || return 1
  local dac=$(( ${a1% *} - ${a0% *} )) daj=$(( ${a1#* } - ${a0#* } )) dbc=$(( ${b1% *} - ${b0% *} )) dbj=$(( ${b1#* } - ${b0#* } ))
  local reds=""
  [ "$dac" = 0 ] && [ "$daj" = 0 ] || reds="A +$dac commits +$daj bytes in $SECS s (commit ${a0% *} to ${a1% *}, journal ${a0#* } to ${a1#* } bytes)"
  [ "$dbc" = 0 ] && [ "$dbj" = 0 ] || reds="${reds:+$reds; }B +$dbc commits +$dbj bytes in $SECS s (commit ${b0% *} to ${b1% *}, journal ${b0#* } to ${b1#* } bytes)"
  [ -z "$reds" ] || { WHY="$reds"; return 1; }
  b_note "After the quiet" "a sycamore note written on the second machine after the quiet minute" || return 1
  local nb=$NOTE
  found_on a sycamore "$nb" 90 || return 1
  if [ -z "$M1_HOST_B" ]; then
    WHY="the pair rested on two hosts ON THIS MACHINE; no second machine: M1_HOST_B is not set (nor in $M1_CONF_FILE)"; return 1
  fi
  WHY="A and B joined and in step, each +0 commits and +0 journal bytes in $SECS s with no writer, and a note written on B after it is read on A (A at commit ${a1% *} and ${a1#* } journal bytes, B at commit ${b1% *} and ${b1#* } journal bytes; B is $M1_HOST_B; note ${na:1:12} written on A and read on B before, ${nb:1:12} written on B and read on A after)"
}

WHY=""
if idle; then echo "idle pair green: $WHY"; exit 0; else echo "idle pair red: ${WHY:-no answer}"; exit 1; fi
