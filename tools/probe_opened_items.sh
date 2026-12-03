#!/usr/bin/env bash
# tools/probe_opened_items.sh: the probe of a shipped build (rule (j) of lint_boundaries.py, from the compiler's side).
#
# Builds core-gate as a shipped build links it (`cargo build -p host-node`: no member that opens the Gate's steps to
# its tests is in that build), then compiles tools/probe_opened_items.rs against that core-gate: each of its lines
# names one item or field core-gate opens to core-gate-tests alone, and the compiler must refuse every line. A line it
# takes is an opened step or field that a host, a proof or a pack reaches in a shipped build.
#
# Arguments: [workspace]   the workspace root (default: the folder above this tools folder)
# Exit codes: 0 every line refused; 1 a line compiled, or the build failed; 2 the probe could not run
set -u
ws="${1:-$(cd "$(dirname "$0")/.." && pwd)}"
cd "$ws" || exit 2
probe="$ws/tools/probe_opened_items.rs"
rlib=$(cargo build --locked -p host-node --message-format=json 2>/dev/null | python3 -I -c '
import json, sys
for line in sys.stdin:
    try:
        m = json.loads(line)
    except ValueError:
        continue
    if m.get("reason") == "compiler-artifact" and m.get("target", {}).get("name") == "core_gate":
        print(next(f for f in m["filenames"] if f.endswith(".rlib")))
')
if [ -z "$rlib" ]; then
    echo "the shipped build gave no rlib of core_gate (cargo build -p host-node failed, or names it otherwise)"
    exit 1
fi
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
rustc --edition 2024 --crate-type lib --crate-name probe_opened_items -o "$out/libprobe.rlib" \
    --extern core_gate="$rlib" -L dependency="$(dirname "$rlib")" "$probe" > "$out/rustc.txt" 2>&1
grep -E '^error\[E0(603|616|624)\]' -A3 "$out/rustc.txt" | grep -E '^ *--> ' | sed -E 's/.*probe_opened_items.rs:([0-9]+):.*/\1/' | sort -un > "$out/refused"
total=$(grep -cE '^fn (i|f)[0-9]+' "$probe")
refused=$(wc -l < "$out/refused")
echo "refused probe lines: $refused of $total"
if [ "$refused" -ne "$total" ]; then
    grep -nE '^fn (i|f)[0-9]+' "$probe" | while IFS=: read -r number text; do
        grep -qx "$number" "$out/refused" || echo "  taken by the compiler: line $number: $text"
    done
    exit 1
fi
