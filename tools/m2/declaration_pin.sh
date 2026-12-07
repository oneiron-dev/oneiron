#!/usr/bin/env bash
# declaration_pin.sh: EVERY PACK'S DECLARATION IS PINNED WITH ITS VERSION (row pack-declaration-pin, q56), on ONE machine:
#   bash tools/m2/declaration_pin.sh
# Each pack under packs/ holds ONE line in its test `declaration_pin` (src/tests.rs, through packs/declaration_pin.rs):
# its VERSION and the digest of its declaration as the Gate compares it at pack.accept_upgrade (the content hash of the
# Declaration's canonical bytes). A declaration changed under its old version fails it and says: raise VERSION, then
# pin again. This runs every pack's declaration_pin and pack-talk's declaration_pin_one_kind_more (a declaration with
# one kind more under the same version has another digest, and the pin refuses it). The build selects what
# tools/test_change.py selects for every pack (the members that unify features), so nothing is built in another variant.
# One line: "declaration_pin: green (...)" or "declaration_pin: red (...)". Exit 0 green, 1 red, 2 usage.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
[ $# = 0 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
exec < /dev/null
export PATH=$HOME/.cargo/bin:$PATH
T=$(mktemp -d /tmp/m2-declaration-pin.XXXXXX)
trap 'rm -rf "$T"' EXIT
red() { echo "declaration_pin: red ($1)"; exit 1; }
cd "$ROOT" || red "no tree at $ROOT"
# The packs (layer = "pack") and the build's selection for them, as tools/test_change.py makes it.
python3 -I - "$ROOT" > "$T/sel" 2> "$T/sel.err" <<'PY' || red "no selection: $(head -c 200 "$T/sel.err" | tr '\n' ' ')"
import json, subprocess, sys
sys.path.insert(0, sys.argv[1] + "/tools")
import test_change as t
md = json.loads(subprocess.run(["cargo", "metadata", "--format-version", "1", "--no-deps"], cwd=sys.argv[1], capture_output=True, text=True, check=True).stdout)
layers = t.graph_of(md)[0]
packs = sorted(n for n, layer in layers.items() if layer == "pack" and n.startswith("pack-"))
print(" ".join(packs))
print(" ".join(t.build_selection(packs, md)))
PY
read -r -a PACKS < <(sed -n 1p "$T/sel")
read -r -a SEL < <(sed -n 2p "$T/sel")
[ "${#PACKS[@]}" -gt 0 ] || red "no pack found under packs/"
ARGS=(); for n in "${SEL[@]}"; do ARGS+=(-p "$n"); done
cargo test --locked --no-fail-fast --lib "${ARGS[@]}" -- tests::declaration_pin > "$T/test.log" 2>&1
RC=$?
grep -q '^error\(\[E[0-9]*\]\)\?:' "$T/test.log" && ! grep -q 'Running unittests' "$T/test.log" && red "the tests do not build: $(grep -m1 -E '^error' "$T/test.log" | cut -c1-200)"
# For each test program: the crate it is (from cargo's Running line) and its declaration_pin's result.
python3 -I - "$T/test.log" "${PACKS[@]}" > "$T/verdict" <<'PY'
import re, sys
log, packs = open(sys.argv[1], errors="replace").read().splitlines(), sys.argv[2:]
crate, ok, bad, why, kind_ok = None, set(), {}, {}, False
for i, line in enumerate(log):
    m = re.search(r"Running unittests src/lib\.rs \(.*?deps/([a-z0-9_]+)-[0-9a-f]+\)", line)
    if m:
        crate = m.group(1).replace("_", "-")
    m = re.match(r"test tests::(declaration_pin(?:_one_kind_more)?) \.\.\. (ok|FAILED)", line)
    if m and crate:
        if m.group(1) == "declaration_pin":
            (ok.add(crate) if m.group(2) == "ok" else bad.setdefault(crate, ""))
        elif crate == "pack-talk" and m.group(2) == "ok":
            kind_ok = True
    m = re.match(r"---- tests::declaration_pin stdout ----", line)
    if m and crate:
        text = " ".join(l.strip() for l in log[i + 1:i + 5] if l.strip() and not l.startswith("note:"))
        why[crate] = text[:300]
missing = [p for p in packs if p not in ok and p not in bad]
if not bad and not missing and kind_ok and len(ok) == len(packs):
    print(f"green ({len(packs)} packs pinned, each with its VERSION and the digest the Gate compares; one kind more under the same version is another digest and is refused)")
else:
    parts = []
    if bad:
        first = sorted(bad)[0]
        parts.append(f"{len(bad)} pack(s) not as pinned: {', '.join(sorted(bad))}; {first}: {why.get(first, 'see its test')}")
    if missing:
        parts.append(f"{len(missing)} pack(s) ran no declaration_pin: {', '.join(missing[:8])}")
    if not kind_ok:
        parts.append("pack-talk's declaration_pin_one_kind_more did not pass")
    print("red (" + "; ".join(parts) + ")")
PY
V=$(cat "$T/verdict")
case "$V" in
  green*) [ "$RC" = 0 ] || V="red (cargo test exit $RC: $(grep -m1 -E '^error' "$T/test.log" | cut -c1-200))" ;;
  "") V="red (no verdict: $(tail -c 200 "$T/test.log" | tr '\n' ' '))" ;;
esac
echo "declaration_pin: $V"
case "$V" in green*) exit 0 ;; *) exit 1 ;; esac
