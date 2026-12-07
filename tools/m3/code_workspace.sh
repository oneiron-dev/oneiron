#!/usr/bin/env bash
# code_workspace.sh: A FOLDER IS A ROW THAT CODE-WORKSPACE FILLS AND SAVES (row m3-code-workspace-fill-and-save; M3 piece 1).
# M3 piece: 1
#   [M1_PROGRAM=<oneiron of this tree>] bash tools/m3/code_workspace.sh [--keep]
# With no M1_PROGRAM, the program of this tree is built (host-node, then hosts/home). Its OWN vault and host on this
# machine (tools/m1/lib.sh; the seats' side of the door, tools/m2/seat.sh); no trial vault, no standing vault, no model,
# no B. The Owner installs `code` and `workspace`; three seats get keys of their own: A and B the role member (whose preset holds the
# folder's verbs), C none. The script makes a small folder of three files. In order, one line a case:
# 1. A fills a workspace from the folder (workspace.folder.fill, the files read from A's disk): done, three files laid;
# 2. A changes one file on its disk and saves (workspace.folder.save): done, the save names that one path Changed;
# 3. B, a second seat with the grant, reads the changed file from the row (workspace.folder.read): the changed text;
# 4. B's save of A's area is refused workspace.held_by_another (only the seat that filled an area saves it);
# 5. C, a seat without the grant, is refused by name (the Gate's word for a missing power), and is shown no text.
# The last line: "code workspace: green (filled from a folder, saved, read back by a second seat; refused without the
# grant)" or "code workspace: red (<the first answer not expected>)". --keep leaves the vault's folder. Exit 0 green,
# 1 red, 2 usage.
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
M1_HOST_B=""
M1_PROGRAM=${M1_PROGRAM:-}
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
T=$(mktemp -d /tmp/m3-code-workspace.XXXXXX)
trap m1_cleanup EXIT

M3_INVITE='{"kind":"Agent","label":"@LABEL@","lasts":86400000,"by_link":false,"asks_account":false}'
M3_ACCEPT='{"invitation":"@INVITATION@"}'
M3_ROLE='{"holder":{"kind":"Person","id":"@PERSON@"},"role":"member","reach":"Vault"}'
M3_NAME_AGENT='{"agent":"@PERSON@","machine":"@MACHINE@","moved_from":null}'
CHANGED_TEXT='pub fn answer() -> u32 { 42 } // changed by seat A'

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

# as_seat <key folder> <args...>: the program as that seat, holding only its key folder and the seats' path
as_seat() { local k=$1; shift; ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$T/a.seat" ONEIRON_AS="$k" timeout "${M1_CALL_SECS:-60}" "$M1_PROGRAM" --as "$k" "$@" ); }

# make_seat <label> <member|none>: a person of its own with a key of its own enrolled; KEY is its key folder
KEY=""
make_seat() {
  local label=$1 role=$2 inv seat enrol call
  ask "people.invite of $label" "$T/$label.inv" oa call people.invite "$(fill "$M3_INVITE" LABEL "$label")" || return 1
  inv=$(jget "$T/$label.inv" invitation) || { WHY="people.invite of $label answered no invitation: $(first "$T/$label.inv")"; return 1; }
  seat=$(jget "$T/$label.inv" person) || { WHY="people.invite of $label answered no person: $(first "$T/$label.inv")"; return 1; }
  ask "people.accept of $label" "$T/$label.acc" oa call people.accept "$(fill "$M3_ACCEPT" INVITATION "$inv")" || return 1
  [ "$(jget "$T/$label.acc" answer)" = done ] || { WHY="people.accept of $label did not answer done: $(first "$T/$label.acc")"; return 1; }
  if [ "$role" = member ]; then
    ask "grant.give_role of member to $label" "$T/$label.role" oa call grant.give_role "$(fill "$M3_ROLE" PERSON "$seat")" || return 1
    [ "$(jget "$T/$label.role" answer)" = done ] || { WHY="grant.give_role to $label did not answer done: $(first "$T/$label.role")"; return 1; }
  fi
  ask "machine.name_agent of $label" "$T/$label.named" oa call machine.name_agent "$(fill "$M3_NAME_AGENT" PERSON "$seat" MACHINE "$A_MACHINE")" || return 1
  [ "$(jget "$T/$label.named" answer)" = done ] || { WHY="machine.name_agent of $label did not answer done: $(first "$T/$label.named")"; return 1; }
  KEY=$T/key-$label
  ask "\`key new <folder> --person <$label>\`" "$T/$label.key" oa key new "$KEY" --person "$seat" || return 1
  enrol=$(jget "$T/$label.key" args_raw) || { WHY="\`key new --person\` for $label printed no args_raw: $(first "$T/$label.key")"; return 1; }
  call="m3-code-workspace-enrol-$label-$(basename "$T")"
  oa call people.enrol_key --call "$call" --args-raw "$enrol" > "$T/a.enrol" 2> "$T/a.enrol.err" \
    || { WHY="people.enrol_key of $label's key was refused: $(first "$T/a.enrol.err" "$T/a.enrol")"; return 1; }
  case "$(jget "$T/a.enrol" answer)" in
    done) ;;
    held) owners_confirm "$call" "$enrol" > /dev/null || return 1 ;;
    *) WHY="people.enrol_key of $label answered neither done nor held: $(first "$T/a.enrol")"; return 1 ;;
  esac
}

# folder_args <folder> [area]: the folder's files as the verb's JSON, read from the disk
folder_args() { python3 -I -c '
import json, os, sys
root = sys.argv[1]; files = []
for d, _, names in os.walk(root):
    for n in names:
        p = os.path.join(d, n)
        files.append({"path": os.path.relpath(p, root).replace(os.sep, "/"), "text": open(p, encoding="utf-8").read()})
out = {"files": sorted(files, key=lambda f: f["path"])}
if len(sys.argv) > 2: out = {"area": sys.argv[2], **out}
print(json.dumps(out))' "$@"; }

# done_out <file> <python expression over o, the output>: the call answered done and the expression holds
done_out() { python3 -I -c '
import json, sys
d = json.load(open(sys.argv[1]))
if d.get("answer") != "done": sys.exit(1)
o = d.get("output")
sys.exit(0 if eval(sys.argv[2]) else 1)' "$@" 2>/dev/null; }

check() {
  build || return 1
  need_a || return 1
  # `workspace` names verbs of `code` (linked beside it); the Owner installs `code` first when the install asks for it
  need_pack workspace || { need_pack code && need_pack workspace; } || return 1
  make_seat seat-a member || return 1; local ka=$KEY
  make_seat seat-b member || return 1; local kb=$KEY
  make_seat seat-c none || return 1; local kc=$KEY
  local f=$T/folder area
  mkdir -p "$f/src" "$f/notes"
  printf '# a small folder\nthree files, made by the check\n' > "$f/README.md"
  printf 'pub fn answer() -> u32 { 41 }\n' > "$f/src/lib.rs"
  printf 'plan: change src/lib.rs and save\n' > "$f/notes/plan.txt"
  # 1. A fills a workspace from the folder
  as_seat "$ka" call workspace.folder.fill --place "$PLACE" "$(folder_args "$f")" > "$T/fill" 2> "$T/fill.err" \
    || { WHY="workspace.folder.fill as seat A was refused: $(first "$T/fill.err" "$T/fill")$(missing_of "$T/fill.err" "$T/fill")"; return 1; }
  done_out "$T/fill" 'o["laid"]["files"] == 3' || { WHY="workspace.folder.fill did not answer done with three files laid: $(first "$T/fill")"; return 1; }
  area=$(jget "$T/fill" area) || { WHY="workspace.folder.fill named no area: $(first "$T/fill")"; return 1; }
  echo "case 1: seat A filled a workspace from a folder of three files: area ${area:0:12}, $(jget "$T/fill" bytes) bytes laid in its row"
  # 2. A changes one file on its disk and saves
  printf '%s\n' "$CHANGED_TEXT" > "$f/src/lib.rs"
  as_seat "$ka" call workspace.folder.save --place "$PLACE" "$(folder_args "$f" "$area")" > "$T/save" 2> "$T/save.err" \
    || { WHY="workspace.folder.save as seat A was refused: $(first "$T/save.err" "$T/save")"; return 1; }
  done_out "$T/save" 'o["changed"] == [{"path": "src/lib.rs", "change": "Changed"}] and o["saves"] == 1' \
    || { WHY="workspace.folder.save did not answer done naming src/lib.rs alone as Changed: $(first "$T/save")"; return 1; }
  echo "case 2: seat A changed src/lib.rs on its disk and saved: the save names that one path Changed"
  # 3. B, a second seat with the grant, reads the changed file from the row
  as_seat "$kb" call workspace.folder.read --place "$PLACE" "{\"area\":\"$area\",\"path\":\"src/lib.rs\"}" > "$T/read" 2> "$T/read.err" \
    || { WHY="workspace.folder.read as seat B was refused: $(first "$T/read.err" "$T/read")"; return 1; }
  done_out "$T/read" 'o["file"]["text"] == sys.argv[3] + "\n" and o["changed_since_fill"] is True' "$CHANGED_TEXT" \
    || { WHY="seat B's workspace.folder.read did not give the changed text of src/lib.rs: $(first "$T/read")"; return 1; }
  echo "case 3: seat B, a second seat with the grant, read the changed src/lib.rs from the row"
  # 4. B does not save A's area
  as_seat "$kb" call workspace.folder.save --place "$PLACE" "$(folder_args "$f" "$area")" > "$T/bsave" 2> "$T/bsave.err"
  grep -q 'workspace.held_by_another' "$T/bsave" "$T/bsave.err" \
    || { WHY="seat B's save of seat A's area was not refused workspace.held_by_another: $(first "$T/bsave.err" "$T/bsave")"; return 1; }
  echo "case 4: seat B's save of seat A's area is refused workspace.held_by_another"
  # 5. C, without the grant, is refused by name and shown nothing of the file
  as_seat "$kc" call workspace.folder.read --place "$PLACE" "{\"area\":\"$area\",\"path\":\"src/lib.rs\"}" > "$T/cread" 2> "$T/cread.err"
  local word
  word=$(grep -ohE '\b(grant|gate)\.[a-z_]+' "$T/cread" "$T/cread.err" | head -1)
  [ -n "$word" ] && ! done_out "$T/cread" 'True' \
    || { WHY="seat C, without the grant, was not refused by a word of the Gate or the Grant: $(first "$T/cread.err" "$T/cread")"; return 1; }
  ! grep -q 'changed by seat A' "$T/cread" "$T/cread.err" || { WHY="seat C's refusal carries the file's text"; return 1; }
  echo "case 5: seat C, a seat without the grant, is refused $word and shown nothing of the file"
}

if check; then echo "code workspace: green (filled from a folder, saved, read back by a second seat; refused without the grant)"; exit 0
else echo "code workspace: red (${WHY:-no answer})"; exit 1; fi
