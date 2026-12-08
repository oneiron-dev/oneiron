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
#             results*/, turns/, checkpoints/ and hidden folders are not entered otherwise) and no file over 1 MiB: those are
#             skipped and counted;
#   harness   which loop starts its lead today and with which harness, read only: a loop or turn script in its folder, else
#             the house loop's turn script for it (tools/companies/ beside the companies folder: run_company_loop.py's table,
#             else run_<name>_turn.sh); the commands those scripts run are read, never run;
#   rehearse  the rehearsal on the copy (M1_PROGRAM built once from this tree when not given).
# One line a company, "company <n>: green, <c> CARRIER" or "company <n>: <k> LACKS, <c> CARRIER" (with the files over 1 MiB
# skipped); a CARRIER line (row m3-rehearsal-uses-the-landed-pieces) is no lack: the vault holds it and a command reads it out,
# the carrier outside not pointed at it yet, tallied apart from the LACKS lines. Its LACKS lines are
# the rehearsal's, one when the rehearsal stopped after its copy (its first words), one a harness the kit has no hook and MCP
# pair for (the kit's: claude-code, antigravity, codex, grok, sol), one when no loop or turn script names a harness and
# the rehearsal's case harness (--no-harness) is not green, and one for subfolders holding their own handover when its
# case projects is not green. Then the TALLY: each distinct LACKS line with the number of companies it hits, the
# most hit first. The last line: "move-in all: every rehearsal ran: ..." (exit 0), or "move-in all: red, ..." when a
# rehearsal did not reach its company's copy or nothing was rehearsed (exit 1); 2 usage. No line names a company, its path
# or a word of its files but the LACKS lines, which name kinds of files; the scratch copies go at the end (--keep keeps them).
# With no folder it makes three fixture companies of different shapes in scratch (one with no handover, one with nested
# project folders, one whose loop starts another harness) beside a folder that is no company, so it runs anywhere.
# --copy-to <dir> only copies (and reads the harness) into <dir>, for a machine that cannot see the companies folder;
# --copied <dir> rehearses the copies such a run made. No company's folder is written, no lead started, no live company
# switched.
#   [M1_PROGRAM=<oneiron>] bash tools/m3/move_in_all.sh [--keep] [--skip <name>]... [--copy-to <dir>] [<companies folder>]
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

# fixture: three companies of different shapes and a folder that is no company, with the house loop beside them
fixture() {
  local f=$S/fixture c t
  c=$f/companies; t=$f/tools/companies
  mkdir -p "$c/alder/turns/20261208-0600" "$c/alder/code/probe" "$c/birch/projects/ledger" "$c/birch/projects/margins" \
    "$c/birch/code/fold" "$c/birch/data" "$c/cedar/turns" "$c/STYLE" "$t" || return 1
  # alder: no handover (a charter, a loop log, a turn's folder with its answer, a package), and one file over 1 MiB
  printf '# Charter of alder\nWe probe runtimes and publish what we measure.\n' > "$c/alder/CHARTER.md"
  printf '2026-12-08 06:00 turn 20261208-0600 started\n' > "$c/alder/loop.log"
  printf '[]\n' > "$c/alder/turns/20261208-0600/JOBS.json"
  printf '# Jobs answer\nJOBS: none queued.\n' > "$c/alder/turns/20261208-0600/JOBS-ANSWER.md"
  printf 'print("probe")\n' > "$c/alder/code/probe/job.py"
  head -c 1200000 /dev/zero > "$c/alder/weights.bin"
  # birch: a handover at its top and nested project folders, each with its own handover or plan; data that is not read
  printf '# Charter of birch\nWe fold ledgers.\n' > "$c/birch/CHARTER.md"
  printf '# Handover\nNEXT: fold the kestrel ledger, page 14.\n' > "$c/birch/HANDOVER.md"
  printf '# State of the ledger project\nPage 12 folded.\n' > "$c/birch/projects/ledger/STATE.md"
  printf '# Handover of the margins project\nNEXT: measure the margin notes.\n' > "$c/birch/projects/margins/HANDOVER.md"
  printf '# Plan of the fold package\n1. fold\n' > "$c/birch/code/fold/PLAN.md"
  head -c 2000000 /dev/zero > "$c/birch/data/pages.bin"
  printf '{"next": "fold"}\n' > "$c/birch/LOOP-STATE.json"
  # cedar: a handover and its own loop in its folder, which starts its lead with a harness the kit has no pair for
  printf '# Handover\nNEXT: read the third scroll.\n' > "$c/cedar/HANDOVER.md"
  printf '# Plan\nRead the scrolls in order.\n' > "$c/cedar/PLAN.md"
  printf '# Ask the owner\n- may we publish the scroll index\n' > "$c/cedar/ASK-THE-OWNER.md"
  printf '#!/usr/bin/env bash\n# the loop of cedar: one turn every hour\nwhile :; do\n  timeout 3600 env HOME=/tmp nice -n 5 /opt/tools/bin/aider --yes --message-file TURN.md > turns/last.log 2>&1\n  sleep 3600\ndone\n' > "$c/cedar/loop.sh"
  # STYLE: pictures and a style page, no company
  printf '# House style\n' > "$c/STYLE/STYLE.md"; printf 'png' > "$c/STYLE/logo.png"
  # the house loop beside the companies folder: its table names alder and birch, and their turn scripts
  printf 'COMPANIES = {\n    "alder": ("run_alder_turn.sh", "ALDER-LEAD-PAUSED"),\n    "birch": ("run_birch_turn.sh", "BIRCH-LEAD-PAUSED"),\n}\n' > "$t/run_company_loop.py"
  printf '#!/usr/bin/env bash\n# alder turn: the lead in claude print mode\ncd "$1" || exit 1\ntimeout -k 60 110m env HOME=/tmp \\\n  /usr/local/bin/claude -p --model some-model < /dev/null > turn.json\n' > "$t/run_alder_turn.sh"
  printf '#!/usr/bin/env bash\n# birch turn\nAGY=${BIRCH_AGY:-/usr/local/bin/agy-alt2}\n[[ -x "$AGY" ]] || { echo "no agy wrapper"; exit 75; }\n"$AGY" -p "Take your turn" --model gemini-4-xhigh --sandbox > agy-result.json\n' > "$t/run_birch_turn.sh"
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

# copy_company <folder> <out>: what the move reads; prints the count of files over 1 MiB skipped. <out>.nested: how many
# handover-kind files its subfolders hold, copied at their paths (the move carries each in as a project's note), and the
# answers its turns' folders keep (turns/<turn>/*-ANSWER.md|json), copied too (row m3-move-in-takes-every-folder-shape)
copy_company() {
  local src=$1 out=$2 big=0 kind name
  mkdir -p "$out" || return 1
  while read -r kind name; do
    case "$kind" in
      d) mkdir -p "$out/$name" ;;
      f) cp -p "$src/$name" "$out/$name" || return 1 ;;
      b) big=$((big + 1)) ;;
    esac
  done < <(cd "$src" && find . -mindepth 1 -maxdepth 1 ! -name '.*' \( -type d -printf 'd %P\n' -o -type f -size -1025k -printf 'f %P\n' -o -type f -printf 'b %P\n' \))
  # the request files of its turns' folders (turns/<stamp>/<KIND>.json; their answers are copied above): the move holds the
  # ones still open
  while read -r name; do
    mkdir -p "$out/${name%/*}" && cp -p "$src/$name" "$out/$name" || return 1
  done < <(cd "$src" && [ ! -d turns ] || find turns -mindepth 2 -maxdepth 2 -path 'turns/[!.]*' -type f -size -1025k \( -name FETCH.json -o -name JOBS.json \
     -o -name QUEUE-ORDER.json -o -name PUBLISH.json -o -name PICTURES.json \) -print)
  (cd "$src" && find . -mindepth 2 -maxdepth 3 \( -type d \( -name '.*' -o -iname data -o -iname models -o -iname runs -o -iname 'results*' -o -iname turns \
     -o -iname checkpoints -o -iname node_modules \) -prune \) -o -type f \( -name HANDOVER.md -o -name STATE.md -o -name PLAN.md \) -printf '%s %P\n') > "$out.sizes" || return 1
  awk '$1 <= 1048576' "$out.sizes" | grep -c . > "$out.nested"
  (cd "$src" && [ ! -d turns ] || find turns -mindepth 2 -maxdepth 2 -path 'turns/[!.]*' -type f \( -name '*-ANSWER.md' -o -name '*-ANSWER.json' \) -printf '%s %p\n') >> "$out.sizes" || return 1
  while read -r size name; do
    [ "$size" -le 1048576 ] || continue
    mkdir -p "$out/$(dirname "$name")" && cp -p "$src/$name" "$out/$name" || return 1
  done < "$out.sizes"
  big=$((big + $(awk '$1 > 1048576' "$out.sizes" | grep -c .))); rm -f "$out.sizes"
  echo "$big"
}

# copy_all <companies folder> <out>: one folder a company under its ordinal, with <n>.big and <n>.harness beside it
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
    copy_company "$d" "$out/$i" > "$out/$i.big" 2> "$out/$i.err" || red "company $i did not copy: $(head -c 160 "$out/$i.err" | tr '\n' ' ' | sed 's|/[^ ]*|<path>|g')"
    harness_of "$d" "$name" > "$out/$i.harness" 2> "$out/$i.err" || red "company $i: its loop could not be read: $(tail -n 1 "$out/$i.err" | cut -c1-160 | sed 's|/[^ ]*|<path>|g')"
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
ran=0 green=0 big_all=0 failed=""
: > "$S/all.lacks"; : > "$S/all.carrier"
for i in $(seq 1 "$N"); do
  out=$S/rehearsal.$i
  # no loop or turn script names the lead's harness: the rehearsal moves the copy first with none named (its case harness)
  nh=""; grep -q '^harness ' "$W/$i.harness" || nh=--no-harness
  bash "$here/move_in_rehearsal.sh" $nh "$W/$i" > "$out" 2>&1 < /dev/null; rc=$?
  last=$(grep -v '^[[:space:]]*$' "$out" | tail -n 1)
  : > "$S/lacks.$i"; : > "$S/carrier.$i"
  if [ "$rc" = 0 ] && [[ "$last" == "move-in rehearsal: green"* ]]; then
    grep '^LACKS: ' "$out" | grep -vx 'LACKS: nothing' >> "$S/lacks.$i"
    grep '^CARRIER: ' "$out" >> "$S/carrier.$i"
  elif grep -q '^copy: green' "$out"; then
    # the rehearsal reached the company's copy and stopped on it: what it stopped on is what the company lacks (its first words)
    why=${last#move-in rehearsal: red, }; why=${why%%:*}
    echo "LACKS: the rehearsal stopped on the company's copy: $(mask <<< "$why")" >> "$S/lacks.$i"
  else
    why=${last#move-in rehearsal: red, }; why=${why%%:*}
    failed="${failed:+$failed; }company $i: exit $rc, $(mask <<< "$why" | cut -c1-160)"
    echo "company $i: the rehearsal did not run (exit $rc)"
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
  k=$(grep -c . "$S/lacks.$i"); cr=$(grep -c . "$S/carrier.$i"); b=$(cat "$W/$i.big" 2> /dev/null || echo 0); big_all=$((big_all + b))
  if [ "$k" = 0 ]; then echo "company $i: green, $cr CARRIER ($b files over 1 MiB not copied)"; green=$((green + 1))
  else echo "company $i: $k LACKS, $cr CARRIER ($b files over 1 MiB not copied)"; fi
done

echo "TALLY: $(sort -u "$S/all.lacks" | grep -c .) distinct LACKS lines over the $ran companies rehearsed, the most hit first"
sort "$S/all.lacks" | uniq -c | sort -k1,1nr -k2 | while read -r count line; do echo "TALLY $count of $ran: $line"; done
# the CARRIER lines apart: held in the vault and read out by a command, the carrier outside not pointed at it yet
echo "TALLY CARRIER: $(sort -u "$S/all.carrier" | grep -c .) distinct CARRIER lines over the $ran companies rehearsed, apart from the LACKS lines"
sort "$S/all.carrier" | uniq -c | sort -k1,1nr -k2 | while read -r count line; do echo "TALLY CARRIER $count of $ran: $line"; done
[ -z "$failed" ] || red "$((N - ran)) of $N rehearsals did not run: $failed"
echo "move-in all: every rehearsal ran: $N companies$([ -n "${WHAT:-}" ] && echo " of the fixture"), $green green, $((N - green)) with LACKS; $big_all files over 1 MiB not copied; $SKIPPED skipped by name"
