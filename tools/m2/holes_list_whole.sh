#!/usr/bin/env bash
# holes_list_whole.sh: THE HOLE LIST NAMES EVERY CHECK THAT A HOLE'S ROW LEFT (row holes-list-names-every-holes-check; q192:
# own_live_start_mark_kept.sh, the check of ja-ocr's hole of 9 Dec 08:15, stood in no list and went red on the head unseen).
# READS FILES ONLY (no vault, no build): a check script of tools/m2 (a .sh file) whose header (its first comment block)
# names a hole's row (hole-...) or a dated hole of the trial (ja-ocr's hole, a hole of <day> Dec) must be named by
# tools/m2/holes.list or tools/m2/booked.list, or stand in tools/m2/holes.unlisted with one line of reason (what the
# list's caller cannot give that check, or why it is no check).
#   bash tools/m2/holes_list_whole.sh
# One line a check that is in neither list: "not listed: tools/m2/<file> (<what its header names>)"; an entry of
# holes.unlisted without a reason or of no such file: "holes.unlisted: <line>"; the last line "holes list whole: green
# (<n> hole checks, every one listed or excused)" or "holes list whole: red (<n> not listed)". Exit 0 green, 1 red,
# 2 usage.
set -uo pipefail
[ $# -eq 0 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
HERE=$(cd "$(dirname "$0")" && pwd)
exec python3 -I - "$HERE" <<'PY'
import os, re, sys
m2 = sys.argv[1]
named = set()
for f in ("holes.list", "booked.list"):
    for line in open(os.path.join(m2, f), encoding="utf-8"):
        if not line.lstrip().startswith("#"):
            named |= set(re.findall(r"tools/m2/([\w.-]+\.sh)\b", line))
excused, bad = set(), []
for line in open(os.path.join(m2, "holes.unlisted"), encoding="utf-8"):
    if not line.strip() or line.startswith("#"):
        continue
    words = line.split(None, 1)
    if len(words) < 2 or not os.path.isfile(os.path.join(m2, words[0])):
        bad.append(f"holes.unlisted: {line.strip()} (no reason, or no such file)")
        continue
    excused.add(words[0])
HOLE = re.compile(r"\bhole-[a-z0-9][a-z0-9-]*|\bja-ocr's holes? of [^,;:)\n]{0,24}|\bholes? of \d{1,2} Dec", re.I)

def header(path):
    out = []
    for i, line in enumerate(open(path, encoding="utf-8", errors="replace")):
        if i == 0 and line.startswith("#!"):
            continue
        if not line.startswith("#"):
            break
        out.append(line)
    return "".join(out)

checks, missing = 0, []
for f in sorted(os.listdir(m2)):
    if not f.endswith(".sh") or f == "holes_list_whole.sh":
        continue
    found = HOLE.findall(header(os.path.join(m2, f)))
    if not found:
        continue
    checks += 1
    if f not in named and f not in excused:
        missing.append(f"not listed: tools/m2/{f} ({', '.join(dict.fromkeys(x.strip() for x in found))})")
for line in missing + bad:
    print(line)
if missing or bad:
    print(f"holes list whole: red ({len(missing)} not listed{f', {len(bad)} bad excuses' if bad else ''})")
    sys.exit(1)
print(f"holes list whole: green ({checks} hole checks, every one listed or excused)")
PY
