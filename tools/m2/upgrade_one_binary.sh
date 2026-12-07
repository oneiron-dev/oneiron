#!/usr/bin/env bash
# upgrade_one_binary.sh: AN UPGRADE DEPLOYS THE VERY PROGRAM IT BUILT AND RECORDS THAT PROGRAM'S COMMIT (row upgrade-one-binary;
# M2-10 of the batch read of M2). Its OWN standing vault, made by the starter as the trial vault and the lane's vault are made
# (tools/m2/trial.sh with M2_VAULT=upgrade-one-binary-check: units oneiron-upgrade-one-binary-check on A and on B, its -path
# unit on A, the folders ~/.local/share/oneiron/upgrade-one-binary-check); it touches neither the lane's vault nor ja-ocr's.
#   [M1_HOST_B=<ssh name>] [M1_COMMIT=<commit>] bash tools/m2/upgrade_one_binary.sh [--keep]
# It checks, in order:
#   1. the booked check of M2-10, tools/m2/upgrade_stub.sh (copied unchanged), passes its build case: a build under
#      CARGO_TARGET_DIR deploys that build, not an older program left in <tree>/target (its two other cases are M2-09 and
#      M2-11, the row upgrade-resume's);
#   2. the starter makes the vault;
#   3. an upgrade whose copy on B is not the built program (an scp that adds one byte on the way) ends red at "digest mismatch
#      on B", and no unit restarted: each of the three units has the main process it had before, and each machine's program
#      and the record of its commit are the ones from before;
#   4. an upgrade ends green, and on A and on B the program in place, the program the unit's process runs and the sha256 of
#      the record beside it are all the artefact cargo names for this tree's build; the record's commit is this tree's.
# Then its vault is taken down on both machines (units stopped, disabled and their files removed; its folders removed): it
# held nothing but this check's. --keep leaves it standing.
# One line: "upgrade_one_binary: green (...)" or "upgrade_one_binary: red (<the first answer not expected>)".
# Exit 0 green, 1 red, 2 usage.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
# shellcheck source=../m1/lib.sh
. "$ROOT/tools/m1/lib.sh"
KEEP=no
case "$#:${1:-}" in 0:) ;; 1:--keep) KEEP=yes ;; *) sed -n '2,${/^#/!q;p}' "$0"; exit 2 ;; esac
exec < /dev/null
m1_config
export M2_VAULT=upgrade-one-binary-check M2_VAULT_SAYS="The vault of the check upgrade_one_binary"
# the commit the upgrade records beside the program (a tree copied without its history names none of its own)
export M1_COMMIT=${M1_COMMIT:-$(git -C "$ROOT" rev-parse --short=10 HEAD 2>/dev/null || echo upgrade-one-binary-check)}
UNIT=oneiron-$M2_VAULT
REL=.local/share/oneiron/$M2_VAULT
T=$(mktemp -d /tmp/upgrade-one-binary.XXXXXX)
WHY=""
on_side() { if [ "$1" = a ]; then bash -c "$2"; else "${M1_SSH[@]}" "$M1_HOST_B" "$2"; fi; }
# down: this check's vault taken down on A and on B (its units and its folders; nothing else)
down() {
  local side
  for side in a b; do
    [ "$side" = a ] || [ -n "$M1_HOST_B" ] || continue
    on_side "$side" "for u in $UNIT-path $UNIT; do systemctl --user disable --now \$u; systemctl --user stop \$u; done >/dev/null 2>&1; rm -f \$HOME/.config/systemd/user/$UNIT.service \$HOME/.config/systemd/user/$UNIT-path.service; systemctl --user daemon-reload; rm -rf \$HOME/$REL \$HOME/$REL.seats \$HOME/$REL.lock" > /dev/null 2>&1
  done
}
cleanup() { [ "$KEEP" = yes ] || down; rm -rf "$T"; }
trap cleanup EXIT
# state <a|b>: what a restart or a new program would change on that machine: the main process of its units, the sha256 of
# its program and the record of its commit (one line)
state() {
  local units=$UNIT; [ "$1" = b ] || units="$UNIT $UNIT-path"
  on_side "$1" "for u in $units; do printf '%s=%s/%s ' \$u \$(systemctl --user show -p MainPID --value \$u) \$(systemctl --user show -p ExecMainStartTimestampMonotonic --value \$u); done; printf 'program=%s commit=%s' \$(sha256sum \$HOME/$REL/bin/oneiron | cut -c1-64) \"\$(tr '\n' ' ' < \$HOME/$REL/bin/commit)\"" 2>/dev/null
}
# runs <a|b>: sha256 of the program in place, of the program the unit's process runs, and the record beside it (4 lines)
runs() {
  on_side "$1" "sha256sum \$HOME/$REL/bin/oneiron | cut -c1-64; p=\$(systemctl --user show -p MainPID --value $UNIT); sha256sum /proc/\$p/exe | cut -c1-64; sed -n '1p;2p;4p' \$HOME/$REL/bin/commit | tr '\n' ' '; echo" 2>/dev/null
}

check() {
  [ -n "$M1_HOST_B" ] || { WHY="no second machine: M1_HOST_B is not set (nor in $M1_CONF_FILE); the starter needs it"; return 1; }
  # 1. the booked check of M2-10: its build case
  env -u CARGO_TARGET_DIR bash "$HERE/upgrade_stub.sh" > "$T/stub.out" 2>&1
  grep -q '^passed: build:' "$T/stub.out" \
    || { WHY="the booked check upgrade_stub.sh fails its build case: $(grep -m1 '^failed: build' "$T/stub.out" | cut -c1-300)$(tail -1 "$T/stub.out" | cut -c1-200)"; return 1; }
  # 2. a vault left by an earlier run of this check goes first: the starter makes a new one
  down
  bash "$HERE/trial.sh" start > "$T/start.out" 2>&1
  grep -q '^trial vault green: made now' "$T/start.out" || { WHY="the starter did not make the vault: $(grep -m1 '^trial vault' "$T/start.out" | cut -c1-300)"; return 1; }
  # 3. a copy on B that is not the built program stops the upgrade by name, before any unit restarts
  local real_scp; real_scp=$(command -v scp) || { WHY="no scp on this machine"; return 1; }
  mkdir -p "$T/bad"
  cat > "$T/bad/scp" <<SH
#!/usr/bin/env bash
# the file sent (the last word but one) is sent with one byte more
a=("\$@"); n=\${#a[@]}
cp "\${a[n-2]}" "$T/bad/sent" && printf x >> "$T/bad/sent" && a[n-2]=$T/bad/sent
exec "$real_scp" "\${a[@]}"
SH
  chmod +x "$T/bad/scp"
  local sa sb
  sa=$(state a); sb=$(state b)
  [[ "$sa" == *program=????????* ]] && [[ "$sb" == *program=????????* ]] || { WHY="the vault's program and units do not read on A ($sa) or B ($sb)"; return 1; }
  PATH=$T/bad:$PATH bash "$HERE/trial.sh" upgrade > "$T/bad.out" 2>&1
  grep -q '^trial vault red: digest mismatch on B' "$T/bad.out" \
    || { WHY="an upgrade whose copy on B is not the built program did not stop at its digest: $(grep -m1 '^trial vault' "$T/bad.out" | cut -c1-300)"; return 1; }
  [ "$(state a)" = "$sa" ] || { WHY="the stopped upgrade changed A: before '$sa', after '$(state a)'"; return 1; }
  [ "$(state b)" = "$sb" ] || { WHY="the stopped upgrade changed B: before '$sb', after '$(state b)'"; return 1; }
  # 4. an upgrade deploys the artefact cargo names for this tree and records this tree's commit
  bash "$HERE/trial.sh" upgrade > "$T/up.out" 2>&1
  grep -q '^trial vault green' "$T/up.out" || { WHY="the upgrade did not go green: $(grep -m1 '^trial vault' "$T/up.out" | cut -c1-300)"; return 1; }
  local exe art side r
  exe=$( (cd "$ROOT" && PATH=$HOME/.cargo/bin:$PATH cargo build -q -p host-home --bin oneiron --message-format=json 2>/dev/null) \
    | python3 -I -c '
import json, sys
for line in sys.stdin:
    m = json.loads(line)
    if m.get("reason") == "compiler-artifact" and m.get("executable") and m["target"]["name"] == "oneiron": print(m["executable"])' | tail -1)
  [ -n "$exe" ] && art=$(sha256sum "$exe" | cut -c1-64) || { WHY="cargo names no program oneiron for this tree"; return 1; }
  for side in a b; do
    r=$(runs "$side" | xargs echo)
    [ "$r" = "$art $art $M1_COMMIT $art upgrade" ] \
      || { WHY="on ${side^^} the program in place, the one its unit runs and the record beside it read '$r', not the artefact $art built from commit $M1_COMMIT (put by upgrade)"; return 1; }
  done
  WHY="the booked build case of M2-10 passes (a build under CARGO_TARGET_DIR deploys that build); on its own vault on A and B ($M1_HOST_B), an upgrade whose copy on B was one byte off stopped at 'digest mismatch on B' with no unit restarted and no program or record changed; the next upgrade put the artefact cargo names for this tree (sha256 ${art:0:12}) in place on both, their units run it, and the record beside each names it and commit $M1_COMMIT"
}

if check; then echo "upgrade_one_binary: green ($WHY)"; exit 0; else echo "upgrade_one_binary: red (${WHY:-no answer})"; exit 1; fi
