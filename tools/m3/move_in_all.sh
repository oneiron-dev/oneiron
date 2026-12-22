#!/usr/bin/env bash
# move_in_all.sh: EVERY COMPANY'S MOVE-IN, REHEARSED IN ONE RUN, WITH A TALLY OF WHAT EACH LACKS (row
# m3-every-company-rehearsed; the owner's line 1, move the rest in, and PAGE 06:05: what the rest lack is not known until each
# is walked through). It calls the landed rehearsal, tools/m3/move_in_rehearsal.sh, as it stands, once a company, one at a
# time; each rehearsal makes its own throwaway vault and removes it. Given a companies folder (each subfolder that holds a
# company's files, a turns/ or code/ folder, or that the house loop names, is a company; --skip <name> leaves one out, any
# case), for each company in the order of its name:
#   copy      what the move reads, read only, into scratch under the company's ordinal: the files at its top and the
#             handover-kind files (HANDOVER.md, STATE.md, PLAN.md) of its subfolders two deep (copied at their paths), the
#             answers kept in turns/<turn>/*-ANSWER.md|json, the request files of turns/<turn>/ (FETCH, JOBS, QUEUE-ORDER,
#             PUBLISH, PICTURES .json), and the names of its top subfolders; no data, models or runs (data/, models/, runs/,
#             results*/, turns/, checkpoints/ and hidden folders are not entered otherwise). Each of these files goes in whole
#             whatever its size; each that does not is named with its cause (NO FILE LEFT OUT IN SILENCE, below);
#   harness   which loop starts its lead today and with which harness, read only: a loop or turn script in its folder, else
#             the house loop's turn script for it (tools/companies/ beside the companies folder: run_company_loop.py's table,
#             else run_<name>_turn.sh); the commands those scripts run are read, never run;
#   rehearse  the rehearsal on the copy (M1_PROGRAM built once from this tree when not given).
# One line a company: "company <n>: green, 0 CARRIER", "company <n>: CARRIER only, <c> CARRIER" or "company <n>: <k> LACKS,
# <c> CARRIER" (and the holes file's LACKS line when it has one, with the count of its files not carried); a CARRIER line (row
# m3-rehearsal-uses-the-landed-pieces) is no lack: the vault holds it and a command reads it out, the carrier outside not
# pointed at it yet, tallied apart from the LACKS lines. The holes file's LACKS line (HOLES-ONEIRON.md) is ruled to stay
# until stage 2 (q74 (6)) and is counted apart: a company whose only LACKS line it is, is green or CARRIER only. Its LACKS
# lines are the rehearsal's, one when the rehearsal stopped after its copy (its first words), one a harness the kit has no
# hook and MCP pair for (the kit's: claude-code, antigravity, codex, grok, sol), one when no loop or turn script names a
# harness and the rehearsal's case harness (--no-harness) is not green, and one for subfolders holding their own handover
# when its case projects is not green. Then the TALLY: each distinct LACKS line with the number of companies it hits, the
# most hit first, and the CARRIER lines apart. The last line: "move-in all: every rehearsal ran: <n> companies, <g> green,
# <c> CARRIER only, <l> with LACKS; none has a LACKS line other than the holes file's ..." (or how many have one) (exit 0),
# or "move-in all: red, ..." when a rehearsal did not reach its company's copy, nothing was rehearsed, or a fixture's
# company prints a LACKS line other than the holes file's or does not show its shape covered (exit 1); 2 usage. No line
# names a company, its path or a word of its files but the LACKS lines, which name kinds of files, and the names below; the
# scratch copies go at the end (--keep keeps them).
# NO FILE LEFT OUT IN SILENCE (row move-drops-no-file-in-silence): before a company's line, and when its copy is made by
# --copy-to, a line for each file its copy leaves out: company <n>: not carried: "<its path in the company's folder>" <cause>.
# The causes: binary (NUL) or non-UTF-8 (of the top's files the move does not read; it reads its own whatever their bytes),
# symlink, not a regular file, private boundary (a hidden name), or over the ceiling, where M3_MAX_FILE_BYTES=<bytes> sets one
# (unset or 0: none, no file stays out for its size).
# With no folder it makes TWELVE fixture companies in scratch (row m3-every-company-rehearsed-with-no-lack), one for each
# LACKS line of the real run of 08:48 (q77 (1) to (10)) in the shape of the fixture of the row that mended it: the loop's
# wake (LOOP-STATE.json), the owner's phone (ASK-THE-OWNER.md, with a holes file), the pause file, a turn's request files
# open and answered, the charter, a loop that starts sol, nested project folders, a loop that names no harness, no
# handover, and the answers kept in turns/ alone; and two for the lines the run of 11:02 gave unearned (q94 (2), (3), row
# m3-rehearsal-gives-no-unearned-line): a bus folder holding answers alone with no ASK-THE-OWNER.md (nothing open: no
# LACKS of the owner's phone), and LOOP-STATE.json with no pause file (no pause CARRIER line); beside a folder that is no
# company and the house loop's table and turn scripts. Each fixture company's line names what it stands for; it is red when
# it prints a LACKS line other than the holes file's, when the line that shows its shape covered (a CARRIER line, a case
# green, the harness read) is missing, when it prints the line its folder did not earn, or when a file is left out and not
# named (weights.bin in the ninth, the one file of the twelve that no move can carry).
# --copy-to <dir> only copies (and reads the harness) into <dir>, for a machine that cannot see the companies folder;
# --copied <dir> rehearses the copies such a run made. No company's folder is written, no lead started, no live company
# switched.
#   [M1_PROGRAM=<oneiron>] [M3_MAX_FILE_BYTES=<bytes>] bash tools/m3/move_in_all.sh [--keep] [--skip <name>]... [--copy-to <dir>] [<companies folder>]
#   [M1_PROGRAM=<oneiron>] bash tools/m3/move_in_all.sh [--keep] --copied <dir>
# M3 piece: 5
set -uo pipefail
here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd); ROOT=$(cd "$here/../.." && pwd)
usage() { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
SRC="" KEEP="" COPY_TO="" COPIED="" SKIP=()
while [ $# -gt 0 ]; do
  case "$1" in
    --keep) KEEP=1; shift ;;
    --skip) [ $# -ge 2 ] || usage; SKIP+=("$2"); shift 2 ;;
    --copy-to) [ $# -ge 2 ] || usage; COPY_TO=$2; shift 2 ;;
    --copied) [ $# -ge 2 ] || usage; COPIED=$2; shift 2 ;;
    -*) usage ;;
    *) [ -z "$SRC" ] || usage; SRC=$1; shift ;;
  esac
done
[ -z "$COPIED" ] || { [ -z "$SRC" ] && [ -z "$COPY_TO" ] && [ ${#SKIP[@]} = 0 ]; } || usage
exec < /dev/null
red() { echo "move-in all: red, $1"; exit 1; }
S=$(mktemp -d /tmp/m3-move-in-all.XXXXXX) || red "no scratch folder"
cleanup() { if [ -n "$KEEP" ]; then echo "kept: $S" >&2; else rm -rf "$S"; fi; }
trap cleanup EXIT

# fixture: one company for each of the ten LACKS lines of the real run of 08:48 (q77 (1) to (10)), each in the shape of
# the fixture of the row that mended it, beside a folder that is no company and the house loop that names some of them.
# <fixture>/shapes: one line a company, "<name>|<what it stands for>|<out or harness>|<the line that shows it covered>|<a line
# it must not print, a line it did not earn (q94), or empty>"
fixture() {
  local f=$S/fixture c t
  c=$f/companies; t=$f/tools/companies
  mkdir -p "$c/STYLE" "$t" || return 1
  : > "$f/shapes"
  shape() { echo "$1|$2|$3|$4|${5:-}" >> "$f/shapes"; mkdir -p "$c/$1"; }
  # (1) alder: the loop's wake, LOOP-STATE.json (row m3-wake-and-pause-held-in-the-vault)
  shape alder "the loop's wake (LOOP-STATE.json)" out '^CARRIER: LOOP-STATE.json: '
  printf '# State\nNEXT: when the osprey probe job ends, read its numbers.\n' > "$c/alder/STATE.md"
  python3 -I -c 'import json, time; print(json.dumps({"last_turn": "20261208-0600", "waiting_for": "the end of the osprey probe job", "card_ids": ["OS-007-probe"],
    "until": time.strftime("%Y-%m-%d %H:%M:%S", time.localtime(time.time() + 5400)), "since": time.time(), "updated": time.strftime("%Y-%m-%d %H:%M:%S")}))' > "$c/alder/LOOP-STATE.json"
  # (2) birch: the owner's phone, ASK-THE-OWNER.md (row m3-asks-and-requests-read-out); its holes file stays (q74 (6))
  shape birch "the owner's phone (ASK-THE-OWNER.md)" out "^CARRIER: the owner's phone "
  printf '# Handover\nNEXT: fold the kestrel ledger, page 14.\n' > "$c/birch/HANDOVER.md"
  printf '# Asks to the owner\n- may we publish the kestrel margin notes\n- may we keep the second scale\n' > "$c/birch/ASK-THE-OWNER.md"
  printf '# Holes we met in the vault\n- 2026-12-08 08:00 the recall misses a two-letter word\n' > "$c/birch/HOLES-ONEIRON.md"
  # (3) cedar: the pause file, standing, with an older one lifted (row m3-wake-and-pause-held-in-the-vault)
  shape cedar "the pause file (*-LEAD-PAUSED)" out '^CARRIER: the pause file '
  printf '# State\nNEXT: read the third scroll.\n' > "$c/cedar/STATE.md"
  : > "$c/cedar/CEDAR-LEAD-PAUSED"; : > "$c/cedar/CEDAR-LEAD-PAUSED.lifted-20261207-1543"
  # (4) dogwood: a turn's request files carried out, open and answered (row m3-asks-and-requests-read-out)
  shape dogwood "the request files of a turn carried out (FETCH, JOBS, QUEUE-ORDER, PUBLISH, PICTURES)" out '^CARRIER: the request files of a turn '
  mkdir -p "$c/dogwood/turns/20261208-0607" "$c/dogwood/turns/.20261208-0607-FETCH-1"
  printf '# State\nNEXT: fold the heron scroll.\n' > "$c/dogwood/STATE.md"
  printf '{"fetch": [{"url": "the heron scans", "why": "page 3"}]}\n' > "$c/dogwood/turns/20261208-0607/FETCH.json"
  printf '[2026-12-08 06:20] FETCHED the heron scans\n' > "$c/dogwood/turns/20261208-0607/FETCH-ANSWER.md"
  printf '{"jobs": [{"id": "HE-003-fold", "what": "fold the heron scroll"}]}\n' > "$c/dogwood/turns/20261208-0607/JOBS.json"
  printf '{"order": ["HE-003-fold"]}\n' > "$c/dogwood/turns/20261208-0607/QUEUE-ORDER.json"
  printf '{"publish": [{"what": "the heron index"}]}\n' > "$c/dogwood/turns/20261208-0607/PUBLISH.json"
  printf '{"pictures": [{"what": "the heron cover"}]}\n' > "$c/dogwood/turns/20261208-0607/PICTURES.json"
  printf '# Turn context\nREQUEST-ANSWERS: one fetch answered.\n' > "$c/dogwood/TURN-CONTEXT.md"
  printf '# Answers to the requests of the last turn\nFETCH: the heron scans.\n' > "$c/dogwood/REQUEST-ANSWERS.md"
  # (5) elm: the charter shown each turn (row m3-charter-shown-each-turn)
  shape elm "the charter shown each turn (CHARTER.md)" out '^charter: green '
  printf '# Charter of elm\nWe read old maps.\nEvery turn: measure before you publish.\n' > "$c/elm/CHARTER.md"
  printf '# Handover\nNEXT: the second map sheet.\n' > "$c/elm/HANDOVER.md"
  # (6) fir: its own loop starts its lead with sol (row m3-kit-for-the-fifth-harness, its fixture)
  shape fir "the harness sol" harness '^harness sol$'
  printf '# Handover\nNEXT: read the fourth dune survey.\n' > "$c/fir/HANDOVER.md"
  printf '#!/usr/bin/env bash\n# the loop of fir: one turn an hour, its lead in sol\nC=$(cd "$(dirname "$0")" && pwd)\nSOL=${FIR_SOL:-/usr/local/bin/sol}\nwhile :; do\n  SOL_EXTRA_RULE="lead" $SOL --tools -t max -C "$C" --done-file "$C/turns/DECISION.md" "Read TURN.md and do what it says." < /dev/null\n  sleep 3600\ndone\n' > "$c/fir/loop.sh"
  # (7) gorse: nested project folders, each its own handover or plan, data not entered (row m3-move-in-takes-every-folder-shape)
  shape gorse "nested project folders" out '^projects: green '
  mkdir -p "$c/gorse/projects/ledger" "$c/gorse/projects/margins" "$c/gorse/code/fold" "$c/gorse/data"
  printf '# Handover\nNEXT: fold the kestrel ledger, page 14.\n' > "$c/gorse/HANDOVER.md"
  printf '# State of the ledger project\nPage 12 folded.\n' > "$c/gorse/projects/ledger/STATE.md"
  printf '# Handover of the margins project\nNEXT: measure the margin notes.\n' > "$c/gorse/projects/margins/HANDOVER.md"
  printf '# Plan of the fold package\n1. fold\n' > "$c/gorse/code/fold/PLAN.md"
  head -c 2000000 /dev/zero > "$c/gorse/data/pages.bin"
  # (8) hazel: no loop or turn script names its lead's harness (row m3-move-in-takes-every-folder-shape)
  shape hazel "the harness not named by any loop or turn script" out '^harness: green '
  printf '# Handover\nNEXT: index the wren letters, box 3.\n' > "$c/hazel/HANDOVER.md"
  printf '#!/usr/bin/env bash\n# the loop of hazel: one turn every hour\nwhile :; do ./take_turn TURN.md > turns.log 2>&1; sleep 3600; done\n' > "$c/hazel/loop.sh"
  # (9) ivy: no handover (a charter, a loop log, a package), and one binary file (row m3-move-in-takes-every-folder-shape)
  shape ivy "no handover (no HANDOVER.md, no STATE.md)" out '^move: green .*no handover found'
  mkdir -p "$c/ivy/code/probe"
  printf '# Charter of ivy\nWe probe runtimes and publish what we measure.\n' > "$c/ivy/CHARTER.md"
  printf '2026-12-08 06:00 turn 20261208-0600 started\n' > "$c/ivy/loop.log"
  printf 'print("probe")\n' > "$c/ivy/code/probe/job.py"
  head -c 1200000 /dev/zero > "$c/ivy/weights.bin"
  # (10) juniper: the answers kept in turns/<turn>/ alone (row m3-move-in-takes-every-folder-shape)
  shape juniper "the answers of a turn's requests kept in turns/ alone" out '^copy: green .* [1-9][0-9]* answers kept in turns/'
  mkdir -p "$c/juniper/turns/R-20261207-010000-aa01" "$c/juniper/turns/R-20261208-050000-bb02" "$c/juniper/turns/.20261208-0510-PUBLISH-1"
  printf '# Handover\nNEXT: read the plover archive index.\n' > "$c/juniper/HANDOVER.md"
  printf '{"fetch": ["the plover archive index"]}\n' > "$c/juniper/turns/R-20261207-010000-aa01/FETCH.json"
  printf '# Fetch answer\nFETCH: the plover archive index, 41 pages.\n' > "$c/juniper/turns/R-20261207-010000-aa01/FETCH-ANSWER.md"
  printf '{"door": "answered", "jobs": ["the gannet census"]}\n' > "$c/juniper/turns/R-20261208-050000-bb02/DOOR-ANSWER.json"
  printf '# Jobs answer\nJOBS: the gannet census queued as job 7.\n' > "$c/juniper/turns/R-20261208-050000-bb02/JOBS-ANSWER.md"
  printf '# Publish answer\nPUBLISH: held.\n' > "$c/juniper/turns/.20261208-0510-PUBLISH-1/PUBLISH-ANSWER.md"
  # (11) larch: the bus folder holds answers alone and no ASK-THE-OWNER.md: nothing open, no LACKS of the owner's phone (q94 (2))
  shape larch "the bus folder holding answers alone, no ASK-THE-OWNER.md (nothing open)" out "^CARRIER: the owner's phone (bus): nothing open " '^LACKS: the owner.s phone'
  mkdir -p "$c/larch/bus/answers/B-20261207-0813-01"
  printf '# Handover\nNEXT: count the curlew ledger, box 2.\n' > "$c/larch/HANDOVER.md"
  printf '# Answer\nYes, keep the second scale.\n' > "$c/larch/bus/answers/B-20261207-0813-01/answer.md"
  # (12) maple: LOOP-STATE.json and no pause file: the loop's wake held, and no pause CARRIER line (q94 (3))
  shape maple "LOOP-STATE.json and no pause file" out '^CARRIER: LOOP-STATE.json: ' '^CARRIER: the pause file '
  printf '# State\nNEXT: when the curlew count job ends, read its numbers.\n' > "$c/maple/STATE.md"
  python3 -I -c 'import json, time; print(json.dumps({"last_turn": "20261208-0700", "waiting_for": "the end of the curlew count job", "card_ids": ["CU-002-count"],
    "until": time.strftime("%Y-%m-%d %H:%M:%S", time.localtime(time.time() + 7200)), "since": time.time(), "updated": time.strftime("%Y-%m-%d %H:%M:%S")}))' > "$c/maple/LOOP-STATE.json"
  # STYLE: pictures and a style page, no company
  printf '# House style\n' > "$c/STYLE/STYLE.md"; printf 'png' > "$c/STYLE/logo.png"
  # the house loop beside the companies folder: its table names four of them, and their turn scripts
  printf 'COMPANIES = {\n    "alder": ("run_alder_turn.sh", "ALDER-LEAD-PAUSED"),\n    "birch": ("run_birch_turn.sh", "BIRCH-LEAD-PAUSED"),\n    "cedar": ("run_cedar_turn.sh", "CEDAR-LEAD-PAUSED"),\n    "dogwood": ("run_dogwood_turn.sh", "DOGWOOD-LEAD-PAUSED"),\n}\n' > "$t/run_company_loop.py"
  printf '#!/usr/bin/env bash\n# alder turn: the lead in claude print mode\ncd "$1" || exit 1\ntimeout -k 60 110m env HOME=/tmp \\\n  /usr/local/bin/claude -p --model some-model < /dev/null > turn.json\n' > "$t/run_alder_turn.sh"
  printf '#!/usr/bin/env bash\n# birch turn\nAGY=${BIRCH_AGY:-/usr/local/bin/agy-alt2}\n[[ -x "$AGY" ]] || { echo "no agy wrapper"; exit 75; }\n"$AGY" -p "Take your turn" --model gemini-4-xhigh --sandbox > agy-result.json\n' > "$t/run_birch_turn.sh"
  printf '#!/usr/bin/env bash\n# cedar turn: the lead in codex\ncd "$1" || exit 1\ntimeout 3600 codex exec --full-auto "Take your turn" < /dev/null > turn.log 2>&1\n' > "$t/run_cedar_turn.sh"
  printf '#!/usr/bin/env bash\n# dogwood turn: the lead in claude, a leg in grok\ncd "$1" || exit 1\nclaude -p "Take your turn" < /dev/null > turn.json && grok -p "check the fold" > leg.log\n' > "$t/run_dogwood_turn.sh"
  echo "$c"
}

# harness_of <company folder> <name>: "loop <kind>" and "harness <kind>" lines, from the scripts that start its lead (read only)
harness_of() {
  python3 -I - "$1" "$2" <<'PY'
import os, re, sys
folder, name = sys.argv[1:3]
tools = os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(folder))), "tools", "companies")
scripts, loop = [], "none found"
own = [os.path.join(folder, f) for f in sorted(os.listdir(folder))
       if os.path.isfile(os.path.join(folder, f)) and re.search(r"(loop|turn).*\.(sh|py)$|^run.*\.sh$", f, re.I)]
if own:
    scripts, loop = own, "a loop script in its folder"
else:
    under = name.replace("-", "_")
    table = os.path.join(tools, "run_company_loop.py")
    named = None
    if os.path.isfile(table):
        m = re.search(r'["\']%s["\']\s*:\s*\(\s*["\']([^"\']+)["\']' % re.escape(name), open(table, encoding="utf-8", errors="replace").read())
        if m: named = m.group(1)
    if os.path.isfile(os.path.join(tools, "run_%s_loop.py" % under)):
        loop = "a loop of its own beside the house loop"; scripts.append(os.path.join(tools, "run_%s_loop.py" % under))
    elif named:
        loop = "the house loop"
    for s in [named, "run_%s_turn.sh" % under]:
        p = s and os.path.join(tools, os.path.basename(s))
        if p and os.path.isfile(p) and p not in scripts:
            scripts.append(p)
            if loop == "none found": loop = "a turn script of the house loop's folder"
KIT = {"claude": "claude-code", "antigravity": "antigravity", "codex": "codex", "grok": "grok", "sol": "sol"}
OTHER = {"gemini", "aider", "opencode", "goose", "cursor-agent", "amp", "qwen", "crush", "droid", "kiro-cli", "copilot", "cline", "openhands"}
WRAP = {"exec", "timeout", "env", "nice", "nohup", "command", "stdbuf", "setsid", "sudo", "time", "ionice", "chrt", "taskset", "then", "do", "else", "!"}
def kind(word):
    b = os.path.basename(word.strip("\"'{}"))
    if b in KIT: return KIT[b]
    if re.fullmatch(r"agy(-[a-z0-9]+)*", b): return "antigravity"
    if b in OTHER: return b
    return None
found = []
def add(k):
    if k and k not in found: found.append(k)
def bare(v):
    return re.sub(r"^\$\{\w+:-", "", v.strip("\"'")).rstrip("}")
for p in scripts:
    text = open(p, encoding="utf-8", errors="replace").read()
    # a harness given to a variable (SOL=${X:-/path/sol}, read -r ACCT AGY): the command "$SOL" is read by its value, else its name
    given = {m.group(1): bare(m.group(2)) for m in re.finditer(r"^\s*(?:export\s+|local\s+)?([A-Za-z_]\w*)=(\S+)", text, re.M)}
    for line in text.splitlines():
        if line.lstrip().startswith("#"): continue
        for seg in re.split(r"\|\||&&|[;|&`(]|\$\(", line):
            words = seg.split()
            for w in words:      # a path to a harness anywhere, and a harness given to a variable (AGY=.../agy-alt2)
                v = w.split("=", 1)[1] if re.match(r"^[A-Za-z_]\w*=", w) else w
                v = bare(v)
                if "/" in v: add(kind(v))
            i = 0
            while i < len(words) and (re.match(r"^[A-Za-z_]\w*=", words[i]) or words[i] in WRAP or words[i].startswith("-")
                                      or re.fullmatch(r"\d+[smhd]?", words[i]) or (i and words[i - 1] in ("-n", "-k"))):
                i += 1
            if i < len(words):
                m = re.fullmatch(r"\$\{?(\w+)\}?", words[i].strip("\"'"))
                add(kind(given.get(m.group(1), "")) or kind(m.group(1).lower()) if m else kind(words[i]))
print("loop", loop)
for k in found: print("harness", k)
PY
}

# copy_company <folder> <out>: what the move reads, each file whole whatever its size. <out>.left: each file that did not go in,
# a line each with its cause. <out>.nested: how many handover-kind files of its subfolders went in, at their paths (the move
# carries each in as a project's note), and the answers its turns' folders keep (turns/<turn>/*-ANSWER.md|json) go in too
# (row m3-move-in-takes-every-folder-shape)
copy_company() {
  local src=$1 out=$2 name
  take() { python3 -I "$ROOT/kits/resident/inventory.py" --copy "$src" "$out" "$out.left" --company; }
  mkdir -p "$out" && : > "$out.left" || return 1
  # its folders by their names alone: the top's, and those of its bus folder (q94 (2); bus/answers: no answer's file)
  (cd "$src" && find . -mindepth 1 -maxdepth 1 ! -name '.*' -type d -printf '%P\0' && { [ ! -d bus ] || find bus -mindepth 1 -maxdepth 1 ! -name '.*' -type d -print0; }) \
    | while IFS= read -r -d '' name; do mkdir -p "$out/$name" || exit 1; done || return 1
  # the files at its top; those of its bus folder, so the move sees whether an ask is open there; and the request files of its
  # turns' folders (turns/<stamp>/<KIND>.json: the move holds the ones still open) with their answers
  (cd "$src" && find . -mindepth 1 -maxdepth 1 ! -type d -printf '%P\0' && { [ ! -d bus ] || find bus -mindepth 1 -maxdepth 1 ! -type d -print0; } \
     && { [ ! -d turns ] || find turns -mindepth 2 -maxdepth 2 -path 'turns/[!.]*' ! -type d \( -name FETCH.json -o -name JOBS.json \
       -o -name QUEUE-ORDER.json -o -name PUBLISH.json -o -name PICTURES.json -o -name '*-ANSWER.md' -o -name '*-ANSWER.json' \) -print0; }) \
    | take > /dev/null || return 1
  (cd "$src" && find . -mindepth 2 -maxdepth 3 \( -type d \( -name '.*' -o -iname data -o -iname models -o -iname runs -o -iname 'results*' -o -iname turns \
     -o -iname checkpoints -o -iname node_modules \) -prune \) -o ! -type d \( -name HANDOVER.md -o -name STATE.md -o -name PLAN.md \) -printf '%P\0') \
    | take | wc -l > "$out.nested"
}
# left_out <company>: the names of what its copy leaves out, a line each; LEFT: how many
left_out() {
  [ -f "$W/$1.left" ] || red "the copy of company $1 does not say what it leaves out: make the copies again with --copy-to"
  LEFT=$(wc -l < "$W/$1.left"); sed "s/^/company $1: /" "$W/$1.left"
}

# copy_all <companies folder> <out>: one folder a company under its ordinal, with <n>.left and <n>.harness beside it
copy_all() {
  local c=$1 out=$2 d name i=0 skip s tools own f
  [ -d "$c" ] || red "no folder at the path given"
  mkdir -p "$out" || red "no folder for the copies"
  tools=$(dirname "$(cd "$c" && pwd)")/tools/companies
  for d in "$c"/*/; do
    [ -d "$d" ] || continue
    d=${d%/}; name=$(basename "$d"); skip=""
    for s in ${SKIP[@]+"${SKIP[@]}"}; do [ "${name,,}" = "${s,,}" ] && skip=1; done
    if [ -n "$skip" ]; then SKIPPED=$((SKIPPED + 1)); continue; fi
    # a company: its own files, a turns/ or code/ folder, or a name the house loop's table holds
    own=""
    for f in CHARTER.md HANDOVER.md STATE.md PLAN.md TURN.md LOOP-STATE.json loop.log turns code; do [ -e "$d/$f" ] && own=1; done
    [ -n "$own" ] || grep -qF "\"$name\"" "$tools/run_company_loop.py" 2> /dev/null || continue
    i=$((i + 1))
    copy_company "$d" "$out/$i" 2> "$out/$i.err" || red "company $i did not copy: $(head -c 160 "$out/$i.err" | tr '\n' ' ' | sed 's|/[^ ]*|<path>|g')"
    harness_of "$d" "$name" > "$out/$i.harness" 2> "$out/$i.err" || red "company $i: its loop could not be read: $(tail -n 1 "$out/$i.err" | cut -c1-160 | sed 's|/[^ ]*|<path>|g')"
    # the fixture's company: its name, to read what it stands for (a real company's name is written nowhere)
    [ "${WHAT:-}" != fixture ] || echo "$name" > "$out/$i.name"
  done
  echo "$i" > "$out/count"; echo "$SKIPPED" > "$out/skipped"
}
SKIPPED=0

if [ -n "$COPIED" ]; then
  W=$COPIED; [ -f "$W/count" ] || red "the folder given holds no copies of this check"
else
  [ -n "$SRC" ] || { SRC=$(fixture) || red "the fixture companies could not be made"; WHAT=fixture; }
  W=${COPY_TO:-$S/copies}
  copy_all "$SRC" "$W"
  if [ -n "$COPY_TO" ]; then
    for i in $(seq 1 "$(cat "$W/count")"); do left_out "$i"; done
    echo "move-in all: copied $(cat "$W/count") companies ($(cat "$W/skipped") skipped by name) to the folder given; rehearse them with --copied"
    exit 0
  fi
fi
N=$(cat "$W/count"); SKIPPED=$(cat "$W/skipped" 2> /dev/null || echo 0)
[ "$N" -gt 0 ] || red "no company to rehearse in the folder given"

# the program, built once from this tree when not given (as the rehearsal would build it)
if [ -z "${M1_PROGRAM:-}" ]; then
  read -r pkg bin < <(python3 -I -c 'import sys, tomllib; t = tomllib.load(open(sys.argv[1], "rb")); p = t["package"]["name"]; b = [x.get("name", p) for x in t.get("bin", [])]; print(p, b[0] if b else p)' "$ROOT/hosts/home/Cargo.toml" 2> /dev/null)
  [ -n "${pkg:-}" ] || red "no M1_PROGRAM, and this tree has no program of hosts/home to build"
  ( cd "$ROOT" && PATH=$HOME/.cargo/bin:$PATH && cargo build -q -p host-node && cargo build -q -p "$pkg" ) > "$S/build.log" 2>&1 \
    || red "the program of this tree does not build: $(grep -m1 -E '^error' "$S/build.log" | cut -c1-200)"
  M1_PROGRAM=$ROOT/target/debug/$bin
fi
case "$M1_PROGRAM" in /*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
[ -x "$M1_PROGRAM" ] || red "no program at M1_PROGRAM"
export M1_PROGRAM

mask() { sed -E -e 's/[0-9a-f]{12,}/<id>/g' -e 's|/[^ ]*|<path>|g'; }
HOLES="LACKS: HOLES-ONEIRON.md: "   # the holes file's LACKS line: ruled to stay until stage 2 (q74 (6)), counted apart
ran=0 green=0 carrier_only=0 lacking=0 holes=0 left_all=0 failed="" fixture_red=""
: > "$S/all.lacks"; : > "$S/all.carrier"
for i in $(seq 1 "$N"); do
  out=$S/rehearsal.$i
  left_out "$i"; left_all=$((left_all + LEFT))
  # no loop or turn script names the lead's harness: the rehearsal moves the copy first with none named (its case harness)
  nh=""; grep -q '^harness ' "$W/$i.harness" || nh=--no-harness
  bash "$here/move_in_rehearsal.sh" $nh "$W/$i" > "$out" 2>&1 < /dev/null; rc=$?
  last=$(grep -v '^[[:space:]]*$' "$out" | tail -n 1)
  : > "$S/lacks.$i"; : > "$S/carrier.$i"
  # the fixture's company: what it stands for, and the line that shows it covered
  label="" shown=""
  if [ "${WHAT:-}" = fixture ] && [ -f "$W/$i.name" ]; then
    IFS='|' read -r fname what where pat nopat < <(grep "^$(cat "$W/$i.name")|" "$SRC/../shapes")
    label=" (fixture $fname: $what)"
  fi
  if [ "$rc" = 0 ] && [[ "$last" == "move-in rehearsal: green"* ]]; then
    grep '^LACKS: ' "$out" | grep -vx 'LACKS: nothing' >> "$S/lacks.$i"
    grep '^CARRIER: ' "$out" >> "$S/carrier.$i"
  elif grep -q '^copy: green' "$out"; then
    # the rehearsal reached the company's copy and stopped on it: what it stopped on is what the company lacks (its first words)
    why=${last#move-in rehearsal: red, }; why=${why%%:*}
    echo "LACKS: the rehearsal stopped on the company's copy: $(mask <<< "$why")" >> "$S/lacks.$i"
  else
    why=${last#move-in rehearsal: red, }; why=${why%%:*}
    failed="${failed:+$failed; }company $i$label: exit $rc, $(mask <<< "$why" | cut -c1-160)"
    echo "company $i$label: the rehearsal did not run (exit $rc)"
    continue
  fi
  ran=$((ran + 1))
  while read -r w k; do
    [ "$w" = harness ] || continue
    case "$k" in claude-code|antigravity|codex|grok|sol) ;;
      *) echo "LACKS: the harness $k: the company's loop starts a session with it (its lead or a leg), and the kit has no hook and MCP pair for it (the kit's: claude-code, antigravity, codex, grok, sol)" >> "$S/lacks.$i" ;;
    esac
  done < "$W/$i.harness"
  grep -q '^harness ' "$W/$i.harness" || grep -q '^harness: green' "$out" \
    || echo "LACKS: the harness: no loop or turn script read names the one the company's lead starts with, so no kit can be chosen for it" >> "$S/lacks.$i"
  [ "$(cat "$W/$i.nested" 2> /dev/null || echo 0)" = 0 ] || grep -q '^projects: green' "$out" \
    || echo "LACKS: nested project folders: a subfolder holds its own handover or plan (HANDOVER.md, STATE.md, PLAN.md); the move carries the top's alone and gives a project no note, place or room" >> "$S/lacks.$i"
  sort -u -o "$S/lacks.$i" "$S/lacks.$i"; cat "$S/lacks.$i" >> "$S/all.lacks"
  sort -u -o "$S/carrier.$i" "$S/carrier.$i"; cat "$S/carrier.$i" >> "$S/all.carrier"
  k=$(grep -vc "^$HOLES" "$S/lacks.$i"); h=$(grep -c "^$HOLES" "$S/lacks.$i"); cr=$(grep -c . "$S/carrier.$i")
  hl=""; [ "$h" = 0 ] || { hl=", and the holes file's LACKS line (q74 (6): it stays until stage 2)"; holes=$((holes + 1)); }
  if [ "$k" -gt 0 ]; then echo "company $i$label: $k LACKS, $cr CARRIER$hl ($LEFT files not carried)"; lacking=$((lacking + 1))
  elif [ "$cr" -gt 0 ]; then echo "company $i$label: CARRIER only, $cr CARRIER$hl ($LEFT files not carried)"; carrier_only=$((carrier_only + 1))
  else echo "company $i$label: green, 0 CARRIER$hl ($LEFT files not carried)"; green=$((green + 1)); fi
  # a fixture's company: no LACKS line but the holes file's, and the line that shows its shape covered
  if [ -n "$label" ]; then
    [ "$k" = 0 ] || fixture_red="${fixture_red:+$fixture_red; }company $i$label still prints $(grep -v "^$HOLES" "$S/lacks.$i" | head -n 1 | cut -c1-160)"
    if [ "$where" = harness ]; then grep -q -- "$pat" "$W/$i.harness"; else grep -q -- "$pat" "$out"; fi \
      || fixture_red="${fixture_red:+$fixture_red; }company $i$label does not show its shape covered (no line $pat)"
    [ -z "$nopat" ] || ! grep -q -- "$nopat" "$out" \
      || fixture_red="${fixture_red:+$fixture_red; }company $i$label prints a line its folder did not earn ($nopat)"
    [ "$(sed 's/^not carried: \(".*"\) .*/\1/' "$W/$i.left")" = "$([ "$fname" != ivy ] || echo '"weights.bin"')" ] \
      || fixture_red="${fixture_red:+$fixture_red; }company $i$label does not name the files its copy leaves out as its folder earned"
  fi
done

echo "TALLY: $(sort -u "$S/all.lacks" | grep -c .) distinct LACKS lines over the $ran companies rehearsed, the most hit first"
sort "$S/all.lacks" | uniq -c | sort -k1,1nr -k2 | while read -r count line; do echo "TALLY $count of $ran: $line"; done
# the CARRIER lines apart: held in the vault and read out by a command, the carrier outside not pointed at it yet
echo "TALLY CARRIER: $(sort -u "$S/all.carrier" | grep -c .) distinct CARRIER lines over the $ran companies rehearsed, apart from the LACKS lines"
sort "$S/all.carrier" | uniq -c | sort -k1,1nr -k2 | while read -r count line; do echo "TALLY CARRIER $count of $ran: $line"; done
[ -z "$failed" ] || red "$((N - ran)) of $N rehearsals did not run: $failed"
[ -z "$fixture_red" ] || red "every rehearsal ran, but on the fixture: $fixture_red"
if [ "$lacking" = 0 ]; then none="none has a LACKS line other than the holes file's ($holes with the holes file's, q74 (6): it stays until stage 2)"
else none="$lacking with a LACKS line other than the holes file's ($holes with the holes file's)"; fi
echo "move-in all: every rehearsal ran: $N companies$([ -n "${WHAT:-}" ] && echo " of the fixture"), $green green, $carrier_only CARRIER only, $lacking with LACKS; $none; $left_all files not carried, each named above; $SKIPPED skipped by name"
