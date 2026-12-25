# tools/m1/trees_program.sh: THE PROGRAM OF THIS TREE, FROM ONE PLACE. Sourced, never run; tools/m1/lib.sh sources it, and a
# Python tool asks tools/m1/trees_program.py, which asks this.
#
#   trees_program <VARIABLE> <program> [debug|release] [<tree>]
#
# leaves in the caller's VARIABLE (in capitals: a small name could be one of the function's own) the whole path of that program:
# oneiron, host-node, or an example of hosts/home by its name; debug when nothing is said; of the tree this file lies in when
# no other is named.
# - VARIABLE names a program already: the caller's choice, taken as named and never refused. One line on the standard error
#   says, once a run, which it is and the stamp it tells of its sources (`<program> built-from`; an older program tells none).
# - VARIABLE is empty or unset: cargo builds the program, every time, for cargo alone judges what is fresh. Its path is
#   cargo's own word (`executable` in the JSON it prints): only cargo knows the folder it built in (CARGO_TARGET_DIR, a config).
# Where the program does not build, WHY says it and the function returns 1, as every check of lib.sh does.
TREES_PROGRAM_TREE=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)
# |<path>| of each program this run has built or told of: told once, and a built one is not called named. Exported, so that it
# holds for the checks that a check starts.
export TREES_PROGRAM_KNOWN=${TREES_PROGRAM_KNOWN:-}
trees_program() {
  local at=${!1:-} profile=${3:-debug} tree=${4:-$TREES_PROGRAM_TREE} of said
  local -a what
  if [ -n "$at" ]; then
    case "$at" in /*) ;; *) at=$PWD/$at ;; esac
    printf -v "$1" '%s' "$at"
    case "$TREES_PROGRAM_KNOWN" in *"|$at|"*) return 0 ;; esac
    of=$("$at" built-from < /dev/null 2> /dev/null) && [[ $of =~ ^[0-9a-f]{64}$ ]] || of="no stamp"
    echo "trees_program: $1 names $at, which tells $of" >&2
  else
    case "$2" in
      oneiron) what=(-p host-home --bin oneiron) ;;
      host-node) what=(-p host-node --bin host-node) ;;
      *) what=(-p host-home --example "$2") ;;
    esac
    [ "$profile" != debug ] || profile=dev   # cargo's name for it
    said=$(cd "$tree" && PATH=$HOME/.cargo/bin:$PATH \
        && cargo build -q --locked --profile "$profile" "${what[@]}" --message-format=json-render-diagnostics < /dev/null 2>&1) \
      || { WHY="the program $2 of $tree does not build: $( { grep -m1 -E '^error' <<< "$said" || tail -n 1 <<< "$said"; } | cut -c1-200)"; return 1; }
    at=$(python3 -I -c '
import json, sys
for line in sys.stdin:
    said = json.loads(line) if line.startswith("{") and "compiler-artifact" in line else {}
    if said.get("executable") and said["target"]["name"] == sys.argv[1]:
        print(said["executable"])' "$2" <<< "$said")
    [ -n "$at" ] || { WHY="cargo built $2 of $tree and named no program for it"; return 1; }
    printf -v "$1" '%s' "$at"
  fi
  TREES_PROGRAM_KNOWN+="|$at|"
}
