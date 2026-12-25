#!/usr/bin/env bash
# talk_version.sh: TALK'S VERSION ROSE WITH ITS DECLARATION (row talk-version-0-4), on ONE machine:
#   [M1_PROGRAM=<oneiron>] bash tools/m2/talk_version.sh [--keep]
# A standing vault takes a changed declaration only by the Owner's accept-upgrade, which is refused pack.version_not_newer
# while the linked version is not newer than the one in force (talk 0.3.0 in the trial vault). With no M1_PROGRAM, the
# program of this tree is built as tools/m2/room_read_flat.sh builds it. Its own fresh vault of this tree on A (tools/m1/lib.sh;
# no vault of an old tree is built): the door's `linked`, the declarations that `accept-upgrade` hands the Gate, must give talk
# a version newer than 0.3.0 whose declaration holds the kind talk.room.index. One line: "talk_version: green (...)" or
# "talk_version: red (...)". --keep leaves the folders. Exit 0 green, 1 red, 2 usage.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=../m1/lib.sh
. "$HERE/../m1/lib.sh"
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
T=$(mktemp -d /tmp/m2-talk-version.XXXXXX)
trap m1_cleanup EXIT

build() {
  trees_program M1_PROGRAM oneiron
}

talk_version() {
  build || return 1
  need_a || return 1
  python3 -I -c '
import json, socket, sys
s = socket.socket(socket.AF_UNIX); s.connect(sys.argv[1]); f = s.makefile("rw")
f.write(json.dumps({"jsonrpc": "2.0", "id": 1, "method": "linked", "params": {}}) + "\n"); f.flush()
a = json.loads(f.readline())
def out(ok, why, line=""):
    print(json.dumps({"ok": ok, "why": why, "line": line})); sys.exit(0)
if "result" not in a:
    out(False, "the door answered linked with %s" % json.dumps(a)[:300])
talk = [p for p in a["result"].get("packs", []) if p.get("name") == "talk"]
if len(talk) != 1:
    out(False, "the door names %d linked packs talk: %s" % (len(talk), json.dumps(a["result"])[:300]))
v = talk[0].get("version", "")
try:
    n = tuple(int(x) for x in v.split("."))
except ValueError:
    out(False, "talk is linked at version %r, which does not read as three numbers" % v)
raw = bytes.fromhex(talk[0].get("declaration_raw", ""))
has = b"talk.room.index" in raw
bad = []
if not n > (0, 3, 0):
    bad.append("talk is linked at %s, not newer than 0.3.0 (the trial vault holds 0.3.0 in force: its accept is refused pack.version_not_newer)" % v)
if not has:
    bad.append("the linked declaration of talk %s (%d bytes) holds no kind talk.room.index" % (v, len(raw)))
out(not bad, "; ".join(bad), "talk %s linked, newer than 0.3.0; its declaration (%d bytes) holds talk.room.index" % (v, len(raw)))
' "$T/a.keys/door" > "$T/linked" 2> "$T/linked.err"
  local ok; ok=$(python3 -I -c 'import json, sys; print(json.load(open(sys.argv[1]))["ok"])' "$T/linked" 2>/dev/null)
  if [ "$ok" != True ]; then
    WHY=$(python3 -I -c 'import json, sys; print(json.load(open(sys.argv[1]))["why"])' "$T/linked" 2>/dev/null)
    WHY=${WHY:-"the door did not answer linked: $(first "$T/linked.err" "$T/linked")"}; return 1
  fi
  LINE=$(python3 -I -c 'import json, sys; print(json.load(open(sys.argv[1]))["line"])' "$T/linked")
  passed "$LINE"
}

WHY=""; LINE=""
if talk_version; then echo "talk_version: green ($LINE)"; exit 0
else echo "talk_version: red (${WHY:-no answer})"; exit 1; fi
