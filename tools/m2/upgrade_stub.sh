#!/usr/bin/env bash
# upgrade_stub.sh: THE UPGRADE'S OWN ORDER, WITH THE DOOR STOOD IN FOR (batch read of M2, head 3dc0725e7f).
#
# tools/m2/trial.sh upgrade is run whole on a stand-in world: a fake `oneiron` (one door of one vault, whose catalogue
# pins and whose linked declarations are two files), and fake ssh, scp, systemctl, sha256sum and cargo on PATH.
# Nothing is built, no unit is started, no real vault is touched. The stand-in keeps the seam that matters: a machine
# names a pack as changed (packs_changed) when the declaration ITS OWN program links differs from the pin its copy of
# the vault holds, and the Owner's `accept-upgrade` moves the pin in the vault state of the machine it is told at.
#
#   bash tools/m2/upgrade_stub.sh [<path of trial.sh>]
#
# Three cases, a line each:
#   build      a build under CARGO_TARGET_DIR (as the lane's graders set it): trial.sh looks in <tree>/target anyway
#              (trial.sh:183-186), so it puts a STALE program left there and calls it the commit it just built.
#   b-side     a full upgrade whose Owner's act reached A only: the upgrade prints green, B's own status still names
#              the pack as changed and its verbs are refused (trial.sh:340 and 353-380 never ask B).
#   partial    a run that put the new program on B and stopped before A: every rerun is red at `holds` on B (60 s),
#              because `accept_changed` asks A alone (trial.sh:298-320) and only B's program sees the change.
# Prints "upgrade stub: green (...)" when trial.sh behaves as its header says, "upgrade stub: red (...)" otherwise, each
# case's own line first. Exit 0 green, 1 red, 2 usage.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
TRIAL=${1:-$ROOT/tools/m2/trial.sh}
TREE_ROOT=${M2_TREE:-$ROOT}   # where tools/m1/lib.sh and trees_program.sh are read (the tree the test sits in)
[ -f "$TRIAL" ] || { echo "upgrade stub: red (no trial.sh at $TRIAL)"; exit 1; }
W=$(mktemp -d /tmp/m2-stub.XXXXXX)
trap 'rm -rf "$W"' EXIT
BIN=$W/bin; mkdir -p "$BIN"
REL=.local/share/oneiron/ja-ocr-trial
A_VAULT=00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff
A_MACHINE=aa00112233445566778899aabbccddeeff00112233445566778899aabbccddee
B_MACHINE=bb00112233445566778899aabbccddeeff00112233445566778899aabbccddee
OWNER=cc00112233445566778899aabbccddeeff00112233445566778899aabbccddee
STUB=$W/stub.py; WHY=""
say() { echo "passed: $1"; }
rec() { sed -n "s/^$2=//p" "$1" 2>/dev/null | head -1; }

# ---- the stand-in program: LINKED is rewritten into the copy, as a real build carries its declarations
cat > "$STUB" <<'PY'
#!/usr/bin/env python3
import json, os, sys
LINKED = {"notes": 2, "talk": 3, "dreamer": 4}
def vault():
    d = os.environ.get("ONEIRON_DOOR", "")
    return d.rsplit("/keys/", 1)[0] if "/keys/" in d else ""
def pins():
    p = {}
    try:
        for line in open(vault() + "/data/pins"):
            if "=" in line:
                k, v = line.strip().split("=", 1); p[k] = int(v)
    except OSError:
        pass
    return p
def changed():
    p = pins()
    return [{ "pack": k, "in_force": str(p.get(k, 0)), "linked": str(v), "asks": {}, "act": "pack.accept_upgrade" }
            for k, v in sorted(LINKED.items()) if p.get(k, 0) != v]
def refuse(word, text):
    print(json.dumps({"error": {"code": -32000, "message": text, "data": {"word": word}}}))
    print(text, file=sys.stderr)
    sys.exit(1)
args = sys.argv[1:]
if args[:1] == ["--as"]:
    args = args[2:]
cmd, rest = (args[0], args[1:]) if args else ("", [])
if cmd == "status":
    print(json.dumps({"vault": "VAULTID", "machine": "MACHINEID", "commit": 10, "joined": True, "rooted": True,
                      "packs_changed": changed(), "first_person": {"person": "OWNERID"}}))
elif cmd == "run":
    import time; time.sleep(3600)
elif cmd in ("stop",): sys.exit(0)
elif cmd == "id": print(json.dumps("Vault"))
elif cmd == "install": print(json.dumps({"answer": "done"}))
elif cmd == "accept-upgrade":
    pack = rest[0]; p = pins(); linked = LINKED[pack]
    if linked <= p.get(pack, 0):
        refuse("pack.version_not_newer", "the pack %s %s is not newer than the version in force, %s" % (pack, linked, p.get(pack, 0)))
    p[pack] = linked
    body = "".join("%s=%d\n" % (k, v) for k, v in sorted(p.items()))
    own = vault() + "/data/pins"
    da, db = os.environ.get("STUB_DATA_A", ""), os.environ.get("STUB_DATA_B", "")
    me = "a" if own == da + "/pins" else "b"
    other = (db if me == "a" else da) + "/pins"
    lag = os.environ.get("STUB_LAG", "").strip()
    targets = [own] if lag == ("b" if me == "a" else "a") else [own, other]
    for target in targets:
        open(target, "w").write(body)
    print(json.dumps({"answer": "done"}))
elif cmd == "call":
    verb = rest[0]
    p = pins(); pack = verb.split(".")[0]
    if p.get(pack, 0) != LINKED.get(pack, 0):
        refuse("pack.not_available_here",
               "the pack %s is in force in this vault under another declaration than the one this program links (%s %s), so %s does not run here: the Owner's pack.accept_upgrade of %s takes the linked declaration" % (pack, pack, LINKED.get(pack), verb, pack))
    if verb == "notes.list": print(json.dumps({"output": [{"note": "01"}, {"note": "02"}]}))
    elif verb == "talk.read.room": print(json.dumps({"output": {"turns": [{"turn": "t1"}], "next_after": None}}))
    else: print(json.dumps({"answer": "done", "output": {}}))
else: sys.exit(2)
PY
# program <path> <linked json>: the stand-in program that carries these declarations
program() {
  local path=$1 linked=$2
  mkdir -p "$(dirname "$path")"
  sed -e "s|^LINKED = .*|LINKED = $linked|" -e "s|VAULTID|$A_VAULT|" -e "s|MACHINEID|$A_MACHINE|" -e "s|OWNERID|$OWNER|" "$STUB" > "$path"
  chmod +x "$path"
}
OLD='{"notes": 2, "talk": 3, "dreamer": 4}'
NEW_DREAMER='{"notes": 2, "talk": 3, "dreamer": 5}'
NEW_NOTES='{"notes": 3, "talk": 3, "dreamer": 4}'

# ---- the stand-in world's commands
cat > "$BIN/ssh" <<'SH'
#!/bin/sh
while [ $# -gt 0 ]; do case "$1" in -o) shift 2 ;; -*) shift ;; *) break ;; esac; done
shift
HOME="$STUB_HB" sh -c "$*"
SH
cat > "$BIN/scp" <<'SH'
#!/bin/sh
while [ $# -gt 0 ]; do case "$1" in -o) shift 2 ;; -*) shift ;; *) break ;; esac; done
src=$1; dest=$2
case "$dest" in *:*) dest=${dest#*:} ;; esac
cp "$src" "$dest"
SH
cat > "$BIN/systemctl" <<'SH'
#!/bin/sh
[ "${1:-}" = "--user" ] && shift
verb=$1; shift
unit=""
for a in "$@"; do case "$a" in -p|--value|-*) ;; *) unit=$a ;; esac; done
case "$verb" in
  is-active) echo active ;;
  is-enabled) echo enabled ;;
  daemon-reload) exit 0 ;;
  restart|enable|start)
    d="$HOME/.local/share/oneiron/${unit#oneiron-}"; d=${d%-path}
    [ -f "$d/bin/oneiron" ] && /usr/bin/sha256sum "$d/bin/oneiron" | cut -c1-64 > "$HOME/.shown-sha"
    exit 0 ;;
  show) [ -f "$HOME/.shown-sha" ] || exit 1; echo 12345 ;;
  *) exit 0 ;;
esac
SH
cat > "$BIN/sha256sum" <<'SH'
#!/bin/sh
case "$1" in /proc/*/exe) cat "$HOME/.shown-sha" 2>/dev/null ;; *) /usr/bin/sha256sum "$@" ;; esac
SH
cat > "$BIN/cargo" <<'SH'
#!/bin/sh
pkg=""; ex=""
while [ $# -gt 0 ]; do case "$1" in -p) pkg=$2; shift 2 ;; --bin) shift 2 ;; --example) ex=$2; shift 2 ;; *) shift ;; esac; done
target=${CARGO_TARGET_DIR:-$PWD/target}/debug
mkdir -p "$target/examples"
case "$pkg" in
  host-node) printf '#!/bin/sh\nexit 0\n' > "$target/host-node" ;;
  host-home)
    "$STUB_PROGRAM" "$target/oneiron" "$STUB_LINKED"
    printf '{"reason":"compiler-artifact","target":{"kind":["bin"],"name":"oneiron"},"executable":"%s"}\n' "$target/oneiron"
    [ -n "$ex" ] && "$STUB_PROGRAM" "$target/examples/$ex" "$STUB_LINKED_OLD" ;;
esac
chmod +x "$target"/* "$target"/examples/* 2>/dev/null
exit 0
SH
# the program writer the fake cargo calls (the function above, as its own script)
{
  printf '#!/bin/sh\npath=$1; linked=$2\nmkdir -p "$(dirname "$path")"\n'
  printf 'sed -e "s|^LINKED = .*|LINKED = $linked|" -e "s|VAULTID|%s|" -e "s|MACHINEID|%s|" -e "s|OWNERID|%s|" "%s" > "$path"\nchmod +x "$path"\n' "$A_VAULT" "$A_MACHINE" "$OWNER" "$STUB"
} > "$BIN/program"
chmod +x "$BIN"/*
export PATH=$BIN:$PATH STUB_PROGRAM=$BIN/program STUB_LINKED=$NEW_DREAMER STUB_LINKED_OLD=$OLD

# ---- a fresh copy of the tree and of the two homes
world() {  # world <name> <A linked> <B linked> <pins>
  local name=$1 al=$2 bl=$3 pins=$4
  WA=$W/$name/a; WB=$W/$name/b; TREE=$W/$name/tree
  rm -rf "$W/$name"; mkdir -p "$WA/.local/share/oneiron" "$WB/.local/share/oneiron" "$TREE/tools/m1" "$TREE/tools/m2"
  cp "$TRIAL" "$TREE/tools/m2/trial.sh"
  cp "$TREE_ROOT/tools/m1/lib.sh" "$TREE_ROOT/tools/m1/trees_program.sh" "$TREE/tools/m1/"
  VA=$WA/$REL; VB=$WB/$REL
  mkdir -p "$VA/data" "$VA/keys" "$VA/bin" "$VB/data" "$VB/keys" "$VB/bin"
  printf 'vault=%s\nmachine_a=%s\nmachine_b=%s\nowner=%s\nhost_b=stub-b\nmade_at=2026-12-07 05:00:00\n' "$A_VAULT" "$A_MACHINE" "$B_MACHINE" "$OWNER" > "$VA/made"
  program "$VA/bin/oneiron" "$al"
  program "$VB/bin/oneiron" "$bl"
  export STUB_DATA_A=$VA/data STUB_DATA_B=$VB/data
  printf '%s\n' "$pins" > "$VA/data/pins"
  printf '%s\n' "$pins" > "$VB/data/pins"
  printf '"Vault"\n' > "$VA/places"
  printf 'room1 "Vault"\n' > "$VA/rooms"
  printf '"Vault"\n01\nplum\n1790000000\n' > "$VA/marker"
  printf 'oldcommit\n%s\n1790000000\nupgrade\n' "$(/usr/bin/sha256sum "$VA/bin/oneiron" | cut -c1-64)" > "$VA/bin/commit"
  printf 'oldcommit\n%s\n1790000000\nupgrade\n' "$(/usr/bin/sha256sum "$VB/bin/oneiron" | cut -c1-64)" > "$VB/bin/commit"
}
UPGRADE_RC=0
run_upgrade() {  # run_upgrade <A home> <B home>: trial.sh upgrade, its output in $W/out, its exit in $UPGRADE_RC
  ( cd "$TREE" && HOME=$1 STUB_HB=$2 M1_HOST_B=stub-b M1_COMMIT=3dc0725e7f M1_CALL_SECS=20 \
      timeout 200 bash tools/m2/trial.sh upgrade ) > "$W/out" 2> "$W/out.err"
  UPGRADE_RC=$?
}
# stub_says <A home> <B home> <verb> <pack>: the stand-in program's refusal of a pack's verb, or "taken"
stub_says() {  # stub_says <A home> <verb>: the stand-in program's answer for that verb
  local home=$1 verb=$2 v
  v=$(ONEIRON_DOOR=$home/$REL/keys/door $home/$REL/bin/oneiron call "$verb" --place '"Vault"' '{}' 2>/dev/null) && { echo "taken"; return 0; }
  case "$v" in *not_available_here*) echo "refused";; *) echo "other: $v";; esac
}
case_build() {
  world build "$OLD" "$OLD" 'notes=2
talk=3
dreamer=4'
  local left=$TREE/target/debug
  mkdir -p "$left"
  # a program left there by an earlier build: it runs, it just is not this tree's
  program "$left/oneiron" "$OLD"
  printf '# STALE PROGRAM LEFT BY AN EARLIER BUILD\n' >> "$left/oneiron"
  export CARGO_TARGET_DIR=$W/elsewhere STUB_LINKED=$NEW_DREAMER
  run_upgrade "$WA" "$WB"
  unset CARGO_TARGET_DIR
  if grep -q 'STALE PROGRAM' "$VA/bin/oneiron" 2>/dev/null && grep -q '^trial vault green' "$W/out"; then
    WHY="build: the build wrote this tree's program under CARGO_TARGET_DIR=$W/elsewhere (it links dreamer 0.5.0), and trial.sh put the STALE program left in <tree>/target (it links 0.4.0) on both machines and printed '$(head -1 "$W/out" | cut -c1-200)'"
    return 1
  fi
  say "build: a build under CARGO_TARGET_DIR is not silently replaced by <tree>/target (line: $(head -1 "$W/out" | cut -c1-140))"
}
case_b_side() {
  world bside "$OLD" "$OLD" 'notes=2
talk=3
dreamer=4'
  export STUB_LINKED=$NEW_DREAMER STUB_LAG=b
  run_upgrade "$WA" "$WB"
  unset STUB_LAG
  grep -q '^trial vault green' "$W/out" || { WHY="b-side: the upgrade did not go green: $(tail -1 "$W/out" | cut -c1-300) (stderr: $(head -1 "$W/out.err" | cut -c1-200))"; return 1; }
  local b_state; b_state=$(ONEIRON_DOOR=$VB/keys/door $VB/bin/oneiron status 2>/dev/null | python3 -I -c 'import json,sys; d=json.load(sys.stdin); print(" ".join(c["pack"] for c in d.get("packs_changed") or []))')
  local dreamer; dreamer=$(stub_says "$WB" dreamer.pass)
  if [ -n "$b_state" ] || [ "$dreamer" = refused ]; then
    WHY="b-side: the upgrade printed green and B still names '$b_state' as changed, its dreamer.pass $dreamer: the Owner's act went to A and B's own status (trial.sh:298-320, 340, 353-380) is never asked"
    return 1
  fi
  say "b-side: after the upgrade no machine names a pack as changed"
}
case_partial() {
  world partial "$OLD" "$NEW_NOTES" 'notes=2
talk=3
dreamer=4'
  export STUB_LINKED=$NEW_NOTES
  run_upgrade "$WA" "$WB"
  # A repaired upgrade takes the changed declaration and serves the vault; the same run must be green and both
  # machines must hold the linked declaration and answer notes.list.
  if grep -q '^trial vault green' "$W/out"; then
    local pa pb sa sb
    pa=$(rec "$VA/data/pins" notes); pb=$(rec "$VB/data/pins" notes)
    sa=$(stub_says "$WA" notes.list); sb=$(stub_says "$WB" notes.list)
    if [ "$pa" = 3 ] && [ "$pb" = 3 ] && [ "$sa" = taken ] && [ "$sb" = taken ]; then
      say "partial: a rerun after B was restarted on the new notes declaration took it and served the vault on both machines (A pins $pa, B pins $pb)"
      return 0
    fi
    WHY="partial: the rerun printed green, and A's declaration is $pa and B's $pb, A's notes.list $sa and B's $sb: the changed pack is not in force on both machines"
    return 1
  fi
  if grep -q 'notes.list on B' "$W/out"; then
    WHY="partial: A still runs the old program and B the new one (a run stopped after B's restart); the rerun ended '$(head -1 "$W/out" | cut -c1-300)' -- the changed notes declaration is named by B's status alone, and accept_changed asks A's program, which links the pin already in force, so no accept is taken and the reads of what the vault holds are refused on B"
    return 1
  fi
  WHY="partial: the rerun ended neither green nor at the changed pack's reads on B: '$(tail -1 "$W/out" | cut -c1-300)' (stderr: $(head -1 "$W/out.err" | cut -c1-200))"
  return 1
}

ok=0
for c in case_build case_b_side case_partial; do
  if $c; then ok=$((ok + 1)); else echo "failed: $WHY"; fi
done
if [ "$ok" = 3 ]; then echo "upgrade stub: green (build, b-side and partial behave as tools/m2/trial.sh's header says)"; exit 0
else echo "upgrade stub: red ($ok of 3 cases behave as the header says; the first failure: ${WHY:-none printed})"; exit 1; fi
