#!/usr/bin/env bash
# move_resident_back.sh: A RESIDENT THAT MOVED IN GOES BACK TO ITS OLD SEAT BY ONE COMMAND, AND TAKES WHAT IT WROTE INSIDE
# (row m3-resident-way-back-runs-as-typed; the owner's line 4, the continuity of the house's people).
#   [M2_VAULT=<standing vault>] [M1_HOST_B=<ssh name>] bash tools/m3/move_resident_back.sh <resident> --out <a new folder>
# The way back of tools/m3/move_resident_in.sh, in the same standing vault (M2_VAULT; ja-ocr-trial when unset), for the
# resident its record lead-<resident>.made beside the vault names. With the RESIDENT'S OWN KEY at the seats' side of A's
# door (so a held note of another holder never leaves: the holders term) it reads what the resident's person wrote in the
# vault since the move (the record's moved_at=; what the move carried in is no word of the new seat's) and writes it
# into the folder --out names, as plain files a seat outside reads:
#   notes/<kind>-<note>.md   each note the resident wrote at its place: a header of plain lines (note, kind, tags,
#                            title, written, edited, version), then its text whole;
#   turns/<turn>.txt         each turn of the resident in its own room (a turn not Complete says so), its messages;
#   tasks/<task>.txt         each open task at its place the resident owns, holds or is assigned: its line, state,
#                            objective, what done means, then the task as the vault gives it (JSON);
#   README.md                what lies where, one line a file, newest first, and the start line below.
# It closes, finishes and deletes nothing in the vault and writes nothing there. It REFUSES by name, before anything is
# written, an --out that is, lies in or holds the old seat's folder (the record's old_seat=) or a memory folder (its
# memory_folder=): resident.out_the_old_seat; the old seat stays untouched. A run again writes no file whose bytes stand
# there already. It prints the old seat's start line (the harness as before, started in the old seat's own folder,
# its first words pointing at README.md) and where the carried words lie; it starts no seat.
# The last line: "resident way back green: <resident>: <n> notes, <m> turns, <k> open tasks in <folder>; <w> files
# written" or "resident way back red: <the first answer not expected>". Exit 0, 1, 2. Sourced, it defines
# move_resident_back and does nothing else.
set -uo pipefail
M3_RB_HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=../m2/attach.sh
declare -F attached > /dev/null || . "$M3_RB_HERE/../m2/attach.sh"

M3_RB_TASKS='{"asked":null,"origin":null,"role":null,"live_only":true,"count":0,"after":@AFTER@,"ready_only":false}'
# RB_SAID: the lines the way back prints (the start line and where the words lie); RB_LAST: its green line's middle;
# RB_WROTE: the files written now (0 when every one stood there already)
RB_SAID=""; RB_LAST=""; RB_WROTE=0
# rb_tasks <out>: the live tasks at the resident's place as it reads them, every page, one JSON list ("none" in <out>.none
# when the tasks pack is not in force in the vault)
rb_tasks() {
  local out=$1 after=null
  echo '[]' > "$out"; rm -f "$out.none"
  while [ -n "$after" ]; do
    if ! lead_a call tasks.list --place "$COMPANY" "${M3_RB_TASKS/@AFTER@/$after}" > "$T/rb.tpage" 2> "$T/rb.tpage.err"; then
      if grep -q 'gate.no_such_verb' "$T/rb.tpage.err" "$T/rb.tpage" 2> /dev/null; then echo none > "$out.none"; return 0; fi
      WHY="tasks.list at the resident's place with its own key: $(first "$T/rb.tpage.err" "$T/rb.tpage")"; return 1
    fi
    after=$(python3 -I -c '
import json, sys
page, out = json.load(open(sys.argv[1]))["output"], sys.argv[2]
rows = [p[1] if isinstance(p, list) else p for p in page.get("tasks") or []]
json.dump(json.load(open(out)) + rows, open(out + ".new", "w"))
print(json.dumps(page["next"]) if page.get("more") and page.get("next") else "")' "$T/rb.tpage" "$out" 2> "$T/rb.tpage.err") && mv "$out.new" "$out" \
      || { WHY="tasks.list at the resident's place gave no page: $(first "$T/rb.tpage.err" "$T/rb.tpage")"; return 1; }
  done
}
# move_resident_back <resident> <out>
move_resident_back() {
  local name=$1 out=$2 made why moved n
  RB_SAID=""; RB_LAST=""; RB_WROTE=0
  attached "$name" || return 1
  made=$FA/lead-$name.made
  grep -q '^old_seat=' "$made" || { WHY="the record lead-$name.made names no old seat: $name was not moved in by tools/m3/move_resident_in.sh"; return 1; }
  # the folder named by --out, held against the old seat's folders and the memory folders, before anything is read
  why=$(python3 -I - "$out" "$made" <<'PY'
import os, sys
out, made = os.path.realpath(sys.argv[1]), sys.argv[2]
held = []
for l in open(made, encoding="utf-8"):
    k, _, v = l.rstrip("\n").partition("=")
    if k in ("old_seat", "memory_folder") and v: held.append(("the old seat's folder" if k == "old_seat" else "a memory folder of the old seat", v))
def inside(a, b): return a == b or a.startswith(b.rstrip("/") + "/")
for label, p in held:
    rp = os.path.realpath(p)
    if inside(out, rp) or inside(rp, out): print(f"{label} {p}"); break
PY
) || { WHY="the folder given by --out could not be held against the old seat's"; return 1; }
  [ -z "$why" ] || { WHY="resident.out_the_old_seat: the folder given by --out, $out, is, lies in or holds $why; the way back writes nothing into the old seat, so nothing was written"; return 1; }
  [ ! -e "$out" ] || [ -d "$out" ] || { WHY="--out names $out, which is no folder"; return 1; }
  moved=$(sed -n 's/^moved_at=\([0-9]*\).*/\1/p' "$made" | head -1)
  notes_of a "$T/rb.notes" && room_of a "$T/rb.room" && rb_tasks "$T/rb.tasks" || return 1
  # the resident's own notes since the move (not one the move carried in), their texts whole
  python3 -I -c '
import json, sys
notes, lead, moved = json.load(open(sys.argv[1])), sys.argv[2], int(sys.argv[3] or 0)
for n in notes:
    t = n.get("title") or ""
    if n["writer"] != lead or n["written"] < moved: continue
    if t.startswith("carried ") or (t.startswith("charter: ") and t.endswith(", carried in at the move")): continue
    print(n["note"])' "$T/rb.notes" "$LEAD" "${moved:-0}" > "$T/rb.mine" || { WHY="the notes of $name could not be read: $(first "$T/rb.notes")"; return 1; }
  mkdir -p "$T/rb.texts"
  while read -r n; do
    lead_a call notes.brief.view --place "$COMPANY" "{\"note\":\"$n\"}" > "$T/rb.texts/$n.raw" 2> "$T/rb.texts/$n.err" \
      && unwrap < "$T/rb.texts/$n.raw" | python3 -I -c 'import json, sys; sys.stdout.write(json.load(sys.stdin)["text"])' > "$T/rb.texts/$n" 2>> "$T/rb.texts/$n.err" \
      || { WHY="notes.brief.view of the note ${n:0:12} with the resident's key: $(first "$T/rb.texts/$n.err" "$T/rb.texts/$n.raw")"; return 1; }
  done < "$T/rb.mine"
  # its open tasks, each whole by tasks.get (a list gives no brief)
  python3 -I -c '
import json, sys
lead = sys.argv[2]
[print(t["task"]) for t in json.load(open(sys.argv[1])) if lead in (t.get("owner"), t.get("holder"), t.get("assignee"))]' "$T/rb.tasks" "$LEAD" > "$T/rb.mytasks" \
    || { WHY="the tasks at the resident's place could not be read: $(first "$T/rb.tasks")"; return 1; }
  echo '[]' > "$T/rb.tasks.whole"
  while read -r n; do
    lead_a call tasks.get --place "$COMPANY" "{\"task\":\"$n\"}" > "$T/rb.task.raw" 2> "$T/rb.task.err" && unwrap < "$T/rb.task.raw" > "$T/rb.task.json" \
      && python3 -I -c 'import json, sys; l = json.load(open(sys.argv[1])); l.append(json.load(open(sys.argv[2]))); json.dump(l, open(sys.argv[1], "w"))' "$T/rb.tasks.whole" "$T/rb.task.json" \
      || { WHY="tasks.get of the task ${n:0:12} with the resident's key: $(first "$T/rb.task.err" "$T/rb.task.raw")"; return 1; }
  done < "$T/rb.mytasks"
  mkdir -p "$out" || { WHY="the folder $out could not be made"; return 1; }
  out=$(cd "$out" && pwd -P)
  python3 -I - "$out" "$made" "$T/rb.notes" "$T/rb.mine" "$T/rb.texts" "$T/rb.room" "$T/rb.tasks.whole" "$LEAD" "${moved:-0}" "$name" > "$T/rb.wrote" 2> "$T/rb.wrote.err" <<'PY' \
    || { WHY="the files could not be written into $out: $(first "$T/rb.wrote.err" "$T/rb.wrote")"; return 1; }
import datetime, json, os, shlex, sys
out, made, notes, mine, texts, room, tasks, lead, moved, name = sys.argv[1:]
moved = int(moved)
rec = [l.rstrip("\n").partition("=") for l in open(made, encoding="utf-8")]
olds = [v for k, _, v in rec if k == "old_seat"]
carried = {v.split(" ", 1)[0] for k, _, v in rec if k == "carried"}
mine = [l.strip() for l in open(mine) if l.strip()]
notes = {n["note"]: n for n in json.load(open(notes))}
room, tasks = json.load(open(room)), json.load(open(tasks))
wrote = []
def put(rel, body):
    # a file is written only when its bytes are not there already
    path, data = os.path.join(out, rel), body.encode("utf-8")
    try:
        if open(path, "rb").read() == data: return
    except FileNotFoundError:
        pass
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path + ".new", "wb") as f: f.write(data)
    os.replace(path + ".new", path)
    wrote.append(rel)
flat = lambda s: " ".join(str(s).split())
def when(ms):
    try: return f"{ms} ({datetime.datetime.fromtimestamp(int(ms) / 1000, datetime.timezone.utc):%Y-%m-%d %H:%M:%S} UTC)"
    except (TypeError, ValueError, OverflowError): return str(ms)
index = []
for i in mine:
    n = notes[i]
    rel = f"notes/{n['kind']}-{i}.md"
    head = [f"note: {i}", f"kind: {n['kind']}", f"tags: {', '.join(n.get('tags') or [])}", f"title: {flat(n.get('title') or '')}",
            f"written: {when(n.get('written'))}", f"edited: {when(n.get('edited'))}", f"version: {json.dumps(n.get('version'), sort_keys=True)}"]
    put(rel, "\n".join(head) + "\n\n" + open(os.path.join(texts, i), encoding="utf-8", errors="replace").read())
    index.append((n.get("edited") or n.get("written") or 0, f"{rel}  {n['kind']}{' [' + ', '.join(n['tags']) + ']' if n.get('tags') else ''}: {flat(n.get('title') or '')}"))
turns = 0
for t in room:
    r = t["row"]
    if r.get("author") != lead or t["turn"] in carried or (r.get("at") or 0) < moved: continue
    rel = f"turns/{t['turn']}.txt"
    head = [f"turn: {t['turn']}", f"author: {r['author']}", f"at: {when(r.get('at'))}", f"end: {t['end']}"]
    if t["end"] != "Complete": head.append("this turn is not Complete: it was open (or its end not kept) when the resident went back")
    body = "\n".join(head) + "\n"
    for k, m in enumerate(t["messages"], 1):
        body += f"\n--- message {k}\n" + (m.get("text") or json.dumps(m, sort_keys=True, ensure_ascii=False)) + "\n"
    put(rel, body); turns += 1
    index.append((r.get("at") or 0, f"{rel}  {t['end']} turn, {len(t['messages'])} messages"))
open_tasks = 0
for t in tasks:
    if lead not in (t.get("owner"), t.get("holder"), t.get("assignee")): continue
    b = t.get("brief") or {}
    rel = f"tasks/{t['task']}.txt"
    head = [f"task: {t['task']}", f"line: {t.get('line')}", f"state: {t.get('state')}", f"objective: {flat(b.get('objective') or '')}",
            f"done means: {flat(' | '.join(x for x in (b.get('done_means') or []) if x))}"]
    put(rel, "\n".join(head) + "\n\n" + json.dumps(t, sort_keys=True, ensure_ascii=False, indent=1) + "\n"); open_tasks += 1
    index.append((0, f"{rel}  open task {t.get('line')}: {flat(b.get('objective') or '')}"))
old = olds[-1] if olds else ""
start = (f"cd {shlex.quote(old)} && <the old seat's harness, started as before> "
         + shlex.quote(f"You are back in your own folder from the vault. What you wrote inside (notes, turns, open tasks) lies in {out}: read {os.path.join(out, 'README.md')} first."))
readme = [f"# What {name} wrote in the vault since its move, carried out by the way back", "",
          "Read by the way back (tools/m3/move_resident_back.sh) with the resident's own key; nothing in the vault was closed or deleted.", "",
          f"- {len(mine)} notes under notes/, {turns} turns under turns/, {open_tasks} open tasks under tasks/", "",
          "The old seat's start line:", "", start, "", "## Files, newest first", ""]
readme += [l for _, l in sorted(index, key=lambda x: -int(x[0] or 0))]
put("README.md", "\n".join(readme) + "\n")
print(json.dumps({"count": len(wrote), "notes": len(mine), "turns": turns, "tasks": open_tasks, "start": start}))
PY
  RB_WROTE=$(jget "$T/rb.wrote" count)
  RB_LAST="$(jget "$T/rb.wrote" notes) notes, $(jget "$T/rb.wrote" turns) turns, $(jget "$T/rb.wrote" tasks) open tasks$([ -f "$T/rb.tasks.none" ] && echo " (no tasks pack in force)") in $out; $RB_WROTE files written"
  RB_SAID="the old seat's start line (its harness as before, in its own folder; nothing is started here):"$'\n'"$(jget "$T/rb.wrote" start)"$'\n'"the carried words lie in $out: README.md first, then notes/, turns/ and tasks/"
  printf '%s\n' "$RB_SAID"
}

[ "${BASH_SOURCE[0]}" = "$0" ] || return 0
NAME=""; OUT=""
usage() { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
while [ $# -gt 0 ]; do
  case "$1" in
    --out) [ $# -ge 2 ] && [ -n "$2" ] || usage; OUT=$2; shift 2 ;;
    -*) usage ;;
    *) [ -z "$NAME" ] || usage; NAME=$1; shift ;;
  esac
done
[ -n "$NAME" ] && [ -n "$OUT" ] || usage
exec < /dev/null
m1_config
T=$(mktemp -d /tmp/m3-resident-back.XXXXXX)
trap 'rm -rf "$T"' EXIT
WHY=""
if trial_vault && move_resident_back "$NAME" "$OUT"; then
  echo "resident way back green: $NAME: $RB_LAST"
  exit 0
fi
echo "resident way back red: ${WHY:-no answer}"; exit 1
