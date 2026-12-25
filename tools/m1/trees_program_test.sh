#!/usr/bin/env bash
# tools/m1/trees_program_test.sh: THE TREE'S PROGRAM, FROM ONE PLACE, PROVED (row every-check-takes-the-trees-program-from-one-place).
# A small tree of its own in a temporary folder, tools/m1/trees_program.sh lying in it as it does in this one, and real cargo:
#   a. the target folder is set elsewhere and an OLD program lies in the tree's own: the function answers cargo's, debug and
#      release each as asked;
#   b. a named program is taken as named and told in one line, however often it is asked for: one that tells the stamp of its
#      sources and an older one that tells none. Nothing is built for it.
# Nothing of this tree is built, and nothing is written into its target folder.
set -uo pipefail
cd "$(dirname "$0")/../.."
T=$(mktemp -d /tmp/m1-trees-program.XXXXXX); trap 'rm -rf "$T"' EXIT
red() { echo "trees_program case $1 red: $2"; exit 1; }
program() { printf '#!/bin/sh\n%s\n' "$2" > "$1" && chmod +x "$1"; }   # <file> <what it does>

old=$T/tree/target/debug
mkdir -p "$T/tree/tools/m1" "$T/tree/src" "$old"
cp rust-toolchain.toml "$T/tree/" && cp tools/m1/trees_program.sh "$T/tree/tools/m1/" || red a "the fixture was not made"
printf '[package]\nname = "host-home"\nversion = "0.0.0"\nedition = "2024"\n\n[[bin]]\nname = "oneiron"\npath = "src/main.rs"\n' > "$T/tree/Cargo.toml"
printf 'version = 4\n\n[[package]]\nname = "host-home"\nversion = "0.0.0"\n' > "$T/tree/Cargo.lock"
echo 'fn main() { println!("new {}", if cfg!(debug_assertions) { "debug" } else { "release" }); }' > "$T/tree/src/main.rs"
program "$old/oneiron" 'echo old'
. "$T/tree/tools/m1/trees_program.sh"

export CARGO_TARGET_DIR=$T/elsewhere
for profile in debug release; do
  PROGRAM=
  trees_program PROGRAM oneiron "$profile" || red a "$WHY"
  case "$PROGRAM" in "$CARGO_TARGET_DIR"/*) ;; *) red a "cargo builds in $CARGO_TARGET_DIR, the function answers $PROGRAM" ;; esac
  told=$("$PROGRAM")
  [ "$told" = "new $profile" ] || red a "asked for $profile, the program answered says '$told'"
done
echo "trees_program case a green"

export CARGO_TARGET_DIR=$T/unbuilt
stamp=$(printf '%064d' 7)
program "$T/stamped" "[ \"\$1\" = built-from ] && echo $stamp"
program "$T/older" 'echo "usage: oneiron run | attach"; exit 2'
for named in "$T/stamped $stamp" "$T/older no stamp"; do
  PROGRAM=${named%% *} tells=${named#* }
  for _ in 1 2; do trees_program PROGRAM oneiron || red b "a named program is refused: $WHY"; done 2> "$T/told"
  [ "$PROGRAM" = "${named%% *}" ] || red b "${named%% *} is named, the function answers $PROGRAM"
  [ "$(cat "$T/told")" = "trees_program: PROGRAM names $PROGRAM, which tells $tells" ] || red b "$PROGRAM is told as: $(cat "$T/told")"
done
[ ! -e "$CARGO_TARGET_DIR" ] || red b "a program is named and cargo built all the same"
echo "trees_program case b green"
