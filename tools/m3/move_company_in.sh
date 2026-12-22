#!/usr/bin/env bash
# move_company_in.sh: A COMPANY MOVES INTO A STANDING VAULT BY ONE COMMAND (row m3-company-moves-in-by-one-command).
#   [M2_VAULT=<standing vault>] [M1_HOST_B=<ssh name>] [M3_MAX_FILE_BYTES=<bytes>] bash tools/m3/move_company_in.sh [--harness <kind>] [--vault-host <ssh name>] <company> <folder>
#   by a saved definition: the same with --definition <REF> (BY A SAVED DEFINITION, below)
# The vault is the standing vault named by M2_VAULT (tools/m2/attach.sh trial_vault; ja-ocr-trial when unset). With the
# Owner's key at A's door it does what tools/m2/attach.sh does for a company, in one go: the company's own place, its ONE
# room there, the lead's person (an agent, a member at that place and no further) with its key folder lead-<company>
# beside the vault on A and on B; then it writes the lead's kit, as tools/m2/attach.sh prints it for the harness (<kind>:
# claude-code, antigravity, codex, grok or sol), into <folder>/.oneiron/kit.txt (mode 600; the keys' paths, never a key)
# and prints the lead's start line: the hooks' variables and hook line 1. With no --harness it guesses none: the folder
# is carried in and ONE line says the kit waits for the harness's name. It starts no lead.
# THE SSH FORM (row m3-move-in-prints-the-ssh-form; q90): --vault-host <ssh name> (codex, grok and sol alone), the name
# of the vault's host as the lead's own machine reaches it by ssh (a parameter, never a name in the tree), is handed to
# the kit as tools/m2/attach.sh --vault-host takes it (VAULT_HOST): the kit written is the ssh form, whose MCP entry and
# wrapper reach the vault's host through ssh, and the start line runs hook start there through ssh. A caller that
# sources this file sets VAULT_HOST. Without it the output and the kit are as before, byte for byte.
# BY A SAVED DEFINITION (row moves-use-the-definition-kit): --definition <REF> beside the arguments above, or a caller's
# move_company_in <company> <folder> [<REF>]. REF is one JSON argument, {"place":PLACE,"definition":ID,"version":N}: the
# saved version's place object, the definition's whole id and the saved version's number. It goes on as it came, as the
# second argument of attach, which alone reads and admits it and returns the seat's harness and model. So no --harness is
# needed, and neither a --harness nor the caller's ONEIRON_MODEL stands in for them; what depends on the harness (whether
# a kit is written, its form) is chosen once attach has returned. The kit and the start line name that one pair, with
# --vault-host too; a seat of the vault's own loop gets its native handoff where the start line stands. One line more gives
# the same move again with its REF. A --vault-host is held to the harness attach returned: any but codex, grok, sol and the
# vault's own loop is refused before anything is carried in. A caller that sources this file has its own HARNESS and
# ONEIRON_MODEL back after the move, as they stood. Without REF every line is as before, byte for byte.
# THE HANDOVER (row m3-move-in-rehearsed-on-a-company-copy): when the folder holds the lead's handover, HANDOVER.md, else
# STATE.md (what the company's loop carries from one turn to the next), the move writes it with the lead's own key as the
# lead's first note at its place, of the kind plan (so hook start shows it as the newest plan), titled "handover: <file>,
# carried in at the move", and keeps its id in the record (handover=<note> <file>); a second run carries nothing again.
# A folder with neither moves in all the same: the lead's first note says no handover was found and names the files the
# move read (nohandover=<note>).
# WHAT THE LOOP KEEPS IN THE FOLDER (row m3-move-in-lacks-closed), carried in by the same move, each once, before the
# handover (so the handover stays the lead's newest plan): the charter (CHARTER.md, TURN-LEAD.md, CLAUDE.md, AGENTS.md,
# TURN-PROMPT*.md) and the plan (PLAN.md), each the lead's note of kind plan tagged charter or plan, its text the file's;
# the orders and letters (ORDER-*.md, FROM-*.md), each a turn of the Owner in the company's room, oldest first, its
# file's name first and then its text whole; the loop's logs (loop.log, turns.log), turns of the Owner in the room, the
# bytes not carried yet in pieces cut at a line's end; the asks of ASK-THE-OWNER.md, the lead's post in the room
# addressed to the Owner (an ask he reads by talk.read.asks), and with no such file and a bus/ folder holding answers alone,
# ONE line "the owner's phone: nothing open: ..." (no ask held; the answers stay files of the folder); the answers of the loop's scripts to a turn's requests
# (REQUEST-ANSWERS.md, TURN-CONTEXT.md; a folder with neither at its top: turns/<turn>/*-ANSWER.md and *-ANSWER.json, where
# such a company keeps them), each a turn of the Owner in the room; the handover or plan of a project in a subfolder (one
# or two deep: HANDOVER.md, STATE.md, PLAN.md), the lead's note of kind plan tagged project and the project's name, which
# hook start names, a line a project (row m3-move-in-takes-every-folder-shape). Each is kept in the record (carried=<note or turn>
# <file>[:<its sha256, 16 digits>][#<piece> of <pieces>] or <log>@<its end byte>); a run again carries only what is new:
# an order, a letter or an ask file not carried yet or changed, and the bytes a log grew by.
# NO FILE LEFT OUT IN SILENCE (row move-drops-no-file-in-silence): each file named above goes in whole, whatever its size. One
# stays out for its size only where M3_MAX_FILE_BYTES=<bytes> sets a ceiling (unset or 0: none), and it is then named on a line of
# its own: not carried: "<its path in the folder>" over the ceiling M3_MAX_FILE_BYTES=<bytes> (<n> bytes). A file the vault refuses
# for its own ceiling on a note (its Setting notes.note.max_bytes) ends the move red, named with the vault's words.
# WHAT A CEILING HOLDS BACK IS STILL IN THE FOLDER (row move-drops-fix-hold-defects): a HANDOVER.md held back, with STATE.md
# carried in its place, goes in at the next run it fits (a handover= line of the record speaks for its own <file> alone); and
# with an ASK-THE-OWNER.md held back the owner's phone is never "nothing open": its line says that the asks remain open.
# WHAT THE LOOP HOLDS OUTSIDE THE ROOM (row m3-rehearsal-uses-the-landed-pieces), as the records of tools/m3/company_wake.sh
# and tools/m3/company_asks.sh: LOOP-STATE.json's wake (its until, in this machine's local time, and its waiting_for) the
# lead's note tagged wake, as `company_wake.sh set` writes it (no until: a wake on the next turn in the room); the pause
# file's state (<NAME>-LEAD-PAUSED: paused; only <NAME>-LEAD-PAUSED.lifted-*: resumed) the Owner's note tagged wake-pause;
# each request file still open (turns/<stamp>/<KIND>.json of FETCH, JOBS, QUEUE-ORDER, PUBLISH, PICTURES with no
# <KIND>-ANSWER.md beside it) the lead's request note, as `company_asks.sh request` writes it, its text the file's after a
# line that names it (the answers come in as before, REQUEST-ANSWERS.md and TURN-CONTEXT.md). When the folder holds
# LOOP-STATE.json, the turns the
# move carried into the room are marked taken (a note tagged wake-taken), so the read-out shows the loop's wake and not the
# history. Each is kept in the record (held=<note> wake LOOP-STATE.json:<16 digits>, held=<note> pause <paused|resumed>,
# held=<note> request turns/<stamp>/<KIND>.json:<16 digits>, held=<note> taken <n>); a run again carries a wake or a pause
# only when it differs from the last carried, and a request file once.
# Run again it makes nothing: the same person, place and room, and the same kit. The last line is "company move-in green:
# <company>: place <p>, room <r>, lead <l>" or "company move-in red: <the first answer not expected>". Exit 0, 1, 2.
# Sourced (tools/m3/company_moves_in.sh), it defines move_company_in and does nothing else.
set -uo pipefail
M3_MOVE_HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=../m2/attach.sh
. "$M3_MOVE_HERE/../m2/attach.sh"
# shellcheck source=definition_move.sh
. "$M3_MOVE_HERE/definition_move.sh"

# move_company_in <company> <folder> [<REF>]: attach (made once; a second run reads the record), the kit into the folder,
# and START: the lead's start line, printed. With REF, attach by that definition, whose harness and model both then name
START=""
move_company_in() {
  local name=$1 folder=$2 ref=${3:-} pair=""
  if [ -n "$ref" ]; then
    local HARNESS="" ONEIRON_MODEL=""   # the definition's, for this move alone: the caller's own stand again when it returns
    definition_attach "$name" "$ref" || return 1
    # the ssh form is the wrapper harnesses' alone, as for a --harness; the loop's native handoff takes no ssh and stays
    [ -z "${VAULT_HOST:-}" ] || case "$HARNESS" in
      codex|grok|sol|loop) ;;
      *) WHY="--vault-host only supports codex, grok, or sol (not $HARNESS), and the definition given for $name is saved for $HARNESS: nothing was carried in and no kit was written"; return 1 ;;
    esac
    pair=" $(definition_pair)"
  else attach "$name" && attached "$name" || return 1; fi
  carry_in "$name" "$folder" && carry_handover "$name" "$folder" || return 1
  START=""
  echo "carried in: $CARRIED_SAID"
  [ -z "$PHONE_SAID" ] || echo "the owner's phone: $PHONE_SAID"
  [ -z "$HANDOVER" ] || echo "the handover${HANDOVER_FILE:+ $HANDOVER_FILE}: $HANDOVER_SAID"
  # THE HARNESS NOT NAMED (q77 (8)): HARNESS set and empty (the command with no --harness) writes no kit and guesses none:
  # the folder is carried in all the same, and ONE line says the kit waits for the harness's name. Unset (a caller that
  # sources this file), the kit is claude-code's, as before
  if [ -z "${HARNESS-claude-code}" ]; then
    echo "the kit waits for the harness's name: run the move again with --harness claude-code|antigravity|codex|grok|sol"
    return 0
  fi
  mkdir -p "$folder/.oneiron" && chmod 700 "$folder/.oneiron" || { WHY="the folder $folder/.oneiron could not be made"; return 1; }
  ( umask 077; kit "$name" > "$folder/.oneiron/kit.txt.new" && mv "$folder/.oneiron/kit.txt.new" "$folder/.oneiron/kit.txt" ) \
    || { WHY="the kit of $name was not written into $folder/.oneiron/kit.txt"; return 1; }
  if [ -n "$ref" ]; then
    echo "the same move again, by its definition: M2_VAULT=<the standing vault> bash tools/m3/move_company_in.sh --definition $(printf %q "$ref")${VAULT_HOST:+ --vault-host $(printf %q "$VAULT_HOST")} $(printf %q "$name") $(printf %q "$folder")"
    [ "$HARNESS" != loop ] || { definition_handoff "the lead's" "$folder"; return 0; }
  fi
  START="cd $(printf %q "$folder") && export ONEIRON_DOOR=$(printf %q "$SEAT_A") ONEIRON_AS=$(printf %q "$KA") ONEIRON_PLACE=$(printf %q "$COMPANY") ONEIRON_ROOM=$ROOM$pair && $(printf %q "$PA") hook start --query \"\$TASK\""
  # the ssh form: on the lead's own machine, hook start on the vault's host through ssh, as the kit's wrapper runs it
  [ -z "${VAULT_HOST:-}" ] || START="ssh -o BatchMode=yes -o ConnectTimeout=10 $(printf %q "$VAULT_HOST") $(printf %q "ONEIRON_DOOR=$(printf %q "$SEAT_A") ONEIRON_AS=$(printf %q "$KA") ONEIRON_PLACE=$(printf %q "$COMPANY") ONEIRON_ROOM=$ROOM$pair $(printf %q "$PA") hook start --query ")\"\$(printf %q \"\$TASK\")\""
  echo "the lead's start line (its kit: $folder/.oneiron/kit.txt):"
  echo "$START"
}

# carry_in <company> <folder>: the charter and the plan as the lead's notes, the orders, letters, logs and asks as turns
# in the company's room, what is not carried yet (the record's carried= lines). CARRIED_SAID: what was done
CARRIED_SAID="" PHONE_SAID=""
carry_in() {
  local name=$1 folder=$2 made=$FA/lead-$1.made list=$T/carry.$1 i who verb rk key args head="" got notes=0 posts=0
  CARRIED_SAID="" PHONE_SAID=""
  M3_MAX_FILE_BYTES=${M3_MAX_FILE_BYTES:-} python3 -I - "$folder" "$made" "$ROOM" "$OWNER" "$list" "$M3_MOVE_HERE/../../kits/resident" > "$list.items" 2> "$list.err" <<'PY' || { WHY="what the folder of $name holds could not be read for the move: $(first "$list.err")"; return 1; }
import fnmatch, hashlib, json, os, re, sys, time
folder, made, room, owner, out, kit = sys.argv[1:]
sys.dont_write_bytecode = True; sys.path.insert(0, kit)
from inventory import COMPANY_READS, ceiling, over, skip
PIECE = 48 * 1024   # the bytes of a log's piece: a post's arguments travel as one argument of the program
have, ends, held, last = set(), {}, set(), {}
for line in open(made, encoding="utf-8"):
    if line.startswith("carried="):
        key = line.rstrip("\n").split(" ", 1)[1]
        have.add(key)
        m = re.fullmatch(r"(.+)@(\d+)", key)
        if m: ends[m[1]] = max(ends.get(m[1], 0), int(m[2]))
    elif line.startswith("held="):
        key = line.rstrip("\n").split(" ", 1)[1]
        held.add(key); last[key.split(" ", 1)[0]] = key
    elif line.startswith("handover="):
        have.add(line.rstrip("\n").split(" ", 1)[1])
top = sorted(f for f in os.listdir(folder) if not f.startswith(".") and os.path.isfile(os.path.join(folder, f))) if os.path.isdir(folder) else []
most, left = ceiling(), open(f"{out}.left", "w", encoding="utf-8")
def fits(f):
    """no file stays out for its size but over the ceiling the caller set, and then it is named"""
    cause = over(os.path.getsize(os.path.join(folder, f)), most)
    if cause: skip(f, cause, left)
    return not cause
top = [f for f in top if f in have or not COMPANY_READS.fullmatch(f) or fits(f)]
print(next((f for f in ("HANDOVER.md", "STATE.md") if f in top), ""), file=open(f"{out}.handover", "w"))   # carry_handover's file
raw = lambda f: open(os.path.join(folder, f), "rb").read()
text = lambda b: b.decode("utf-8", errors="replace")
sha = lambda b: hashlib.sha256(b).hexdigest()[:16]
items = []
def note(f, tag, what):
    if f in have: return
    args = {"kind": "plan", "title": f"{what}: {f}, carried in at the move", "tags": [tag], "about": [],
            "overrides": {"extraction": None, "level": None, "retention": None, "archive_after_days": None}, "source": "Observed", "written_from": [], "origin": None}
    items.append(("lead_a", "notes.create", "carried", f, json.dumps(args, ensure_ascii=False), text(raw(f))))
def held_note(who, key, kind, title, tags, body):
    args = {"kind": kind, "title": title, "tags": tags, "about": [],
            "overrides": {"extraction": None, "level": None, "retention": None, "archive_after_days": None}, "source": "Observed", "written_from": [], "origin": None}
    items.append((who, "notes.create", "held", key, json.dumps(args, ensure_ascii=False), body))
def cut(b):
    """pieces of at most PIECE bytes, each cut after a line's end when the piece holds one, else between characters"""
    pieces = []
    while b:
        if len(b) <= PIECE: pieces.append(b); break
        at = b.rfind(b"\n", 0, PIECE) + 1
        if at == 0:
            at = PIECE
            while at > 0 and (b[at] & 0xC0) == 0x80: at -= 1
        pieces.append(b[:at]); b = b[at:]
    return pieces
def post(who, key, title, body, to_owner):
    args = {"placing": {"room": room, "thread": None, "head": "@HEAD@", "answers": None, "addressed": [{"Person": owner}] if to_owner else [],
            "once_for": None, "continues": None, "regenerates": None, "started_session": None},
            "parts": [{"text": f"{title}:\n\n{body}", "quote": None}], "end": "Complete"}
    items.append((who, "talk.turn.post", "carried", key, json.dumps(args, ensure_ascii=False), None))
def fresh(f):
    """the pieces of the file, as it stands, that the record does not hold: each one's key, its words in the title, its bytes"""
    b = raw(f); pieces = cut(b); n = len(pieces)
    for i, p in enumerate(pieces, 1):
        key = f"{f}:{sha(b)}" + (f"#{i} of {n}" if n > 1 else "")
        if key not in have: yield key, (f", piece {i} of {n}" if n > 1 else ""), p
def whole(who, f, title, to_owner):
    for key, nth, p in fresh(f): post(who, key, title + nth, text(p), to_owner)
for f in [f for f in ("CHARTER.md", "TURN-LEAD.md", "CLAUDE.md", "AGENTS.md") if f in top] + [f for f in top if fnmatch.fnmatch(f, "TURN-PROMPT*.md")]:
    note(f, "charter", "charter")
if "PLAN.md" in top: note("PLAN.md", "plan", "plan")
# NESTED PROJECT FOLDERS (q77 (7)): a subfolder (one or two deep; not data, models, runs, results, turns, checkpoints or a
# hidden one) that holds its own handover or plan (HANDOVER.md, STATE.md, PLAN.md) is a project: each such file is the
# lead's note of kind plan tagged project and the project's name (its folder's), at the company's ONE place
SKIP = re.compile(r"(\..*|data|models|runs|results.*|turns|checkpoints|node_modules)", re.I)
def projects(at, depth):
    for d in sorted(os.listdir(os.path.join(folder, at) if at else folder)):
        p = f"{at}/{d}" if at else d
        if SKIP.fullmatch(d) or not os.path.isdir(os.path.join(folder, p)): continue
        for f in ("HANDOVER.md", "STATE.md", "PLAN.md"):
            if os.path.isfile(os.path.join(folder, p, f)) and f"{p}/{f}" not in have and fits(f"{p}/{f}"):
                args = {"kind": "plan", "title": f"project {d}: {p}/{f}, carried in at the move", "tags": ["project", d], "about": [],
                        "overrides": {"extraction": None, "level": None, "retention": None, "archive_after_days": None}, "source": "Observed", "written_from": [], "origin": None}
                items.append(("lead_a", "notes.create", "carried", f"{p}/{f}", json.dumps(args, ensure_ascii=False), text(raw(f"{p}/{f}"))))
        if depth < 2: projects(p, depth + 1)
if os.path.isdir(folder): projects("", 1)
orders = [f for f in top if fnmatch.fnmatch(f, "ORDER-*.md") or fnmatch.fnmatch(f, "FROM-*.md")]
for f in sorted(orders, key=lambda f: (os.path.getmtime(os.path.join(folder, f)), f)):
    whole("oa", f, f"{f}, carried in at the move", False)
for f in ("loop.log", "turns.log"):
    if f not in top: continue
    b = raw(f); at = ends.get(f, 0)
    if len(b) <= at: continue
    for p in cut(b[at:]):
        post("oa", f"{f}@{at + len(p)}", f"{f}, its bytes {at} to {at + len(p)}, carried in at the move", text(p), False); at += len(p)
for f in ("REQUEST-ANSWERS.md", "TURN-CONTEXT.md"):
    if f in top: whole("oa", f, f"{f}, the answers of the loop's scripts to the turn's requests, carried in at the move", False)
# A COMPANY THAT KEEPS ITS ANSWERS IN turns/ ALONE (q77 (10)): no answers file at its top, each turn's folder holds the
# answers of the loop's scripts to that turn's requests (FETCH-ANSWER.md, JOBS-ANSWER.md, DOOR-ANSWER.json, ...): each is
# a turn of the Owner in the room, as REQUEST-ANSWERS.md is for the others, the turns' folders in the order of their names
turns = os.path.join(folder, "turns")
if not {"REQUEST-ANSWERS.md", "TURN-CONTEXT.md"} & set(top) and os.path.isdir(turns):
    for t in sorted(d for d in os.listdir(turns) if not d.startswith(".") and os.path.isdir(os.path.join(turns, d))):
        for a in sorted(os.listdir(os.path.join(turns, t))):
            f = f"turns/{t}/{a}"
            if re.fullmatch(r"[A-Z][A-Z0-9-]*-ANSWER\.(md|json)", a) and os.path.isfile(os.path.join(folder, f)) and fits(f):
                whole("oa", f, f"{f}, the answer of the loop's scripts to the turn's request, carried in at the move", False)
if "ASK-THE-OWNER.md" in top:
    whole("lead_a", "ASK-THE-OWNER.md", "ASK-THE-OWNER.md, the company's asks to the Owner, carried in at the move", True)
# NOTHING OPEN ON THE OWNER'S PHONE (q94 (2)): no ASK-THE-OWNER.md, and the bus folder holds answers alone (the bridge's
# answers to asks already answered, bus/answers): the move holds no ask, the answers stay files of the folder as they are,
# and ONE line says so. A bus folder holding anything else gets no such line: an ask the move cannot hold stays open. An
# ASK-THE-OWNER.md the ceiling held back is gone from top and not from the folder: the line says that its asks remain open,
# unless an earlier run carried it as it stands
phone, bus = "", os.path.join(folder, "bus")
if "ASK-THE-OWNER.md" not in top and os.path.isfile(os.path.join(folder, "ASK-THE-OWNER.md")):
    if any(fresh("ASK-THE-OWNER.md")): phone = "ASK-THE-OWNER.md was not carried so its asks remain open: it is over the ceiling, named above"
elif "ASK-THE-OWNER.md" not in top and os.path.isdir(bus):
    rest = [e for e in os.listdir(bus) if not e.startswith(".")]
    if all(e == "answers" and os.path.isdir(os.path.join(bus, e)) for e in rest):
        phone = "nothing open: no ASK-THE-OWNER.md, and bus/ holds " + ("answers alone" if rest else "nothing") + \
                "; the move holds no ask, the answers stay files of the folder as they are"
print(phone, file=open(f"{out}.phone", "w"))
# the wake: LOOP-STATE.json's until and waiting_for, the lead's note tagged wake (company_wake.sh set)
if "LOOP-STATE.json" in top:
    try:
        st = json.loads(raw("LOOP-STATE.json"))
    except ValueError:
        st = None
    if isinstance(st, dict) and (st.get("until") or st.get("waiting_for")):
        why = " ".join(str(st.get("waiting_for") or "the loop's wake").split())
        at = "-"
        try:
            if st.get("until"): at = str(int(time.mktime(time.strptime(str(st["until"])[:19], "%Y-%m-%d %H:%M:%S"))))
        except ValueError:
            at = "-"
        key = "wake LOOP-STATE.json:" + sha(f"{at} {why}".encode())
        if last.get("wake") != key:
            held_note("lead_a", key, "plan", f"wake not before {at}" if at != "-" else "wake on a turn in the room", ["wake"], "the next wake's reason: " + why)
# the pause: the pause file's state, the Owner's note tagged wake-pause (company_wake.sh pause and resume)
state = "paused" if any(re.fullmatch(r".+-LEAD-PAUSED", f) for f in top) else "resumed" if any(re.fullmatch(r".+-LEAD-PAUSED\.lifted-.+", f) for f in top) else None
if state and last.get("pause") != f"pause {state}":
    held_note("oa", f"pause {state}", "plan", state, ["wake-pause"], f"the Owner {state} the lead (the pause file's state, carried in at the move)")
# the requests still open: turns/<stamp>/<KIND>.json with no answer beside it, the lead's request note (company_asks.sh request)
td = os.path.join(folder, "turns")
for stamp in sorted(d for d in os.listdir(td) if not d.startswith(".") and os.path.isdir(os.path.join(td, d))) if os.path.isdir(td) else []:
    for K, k in (("FETCH", "fetch"), ("JOBS", "job"), ("QUEUE-ORDER", "queue-order"), ("PUBLISH", "publish"), ("PICTURES", "picture")):
        p = os.path.join(td, stamp, K + ".json")
        if not os.path.isfile(p) or os.path.exists(os.path.join(td, stamp, K + "-ANSWER.md")) or not fits(f"turns/{stamp}/{K}.json"): continue
        b = open(p, "rb").read()
        key = f"request turns/{stamp}/{K}.json:{sha(b)}"
        if key not in held:
            held_note("lead_a", key, "observation", f"request {k}: turns/{stamp}/{K}.json, still open, carried in at the move", ["request", f"request-{k}"],
                      f"the request file turns/{stamp}/{K}.json, still open at the move:\n\n" + text(b))   # a note of an agent holds 16 characters at least
for i, (who, verb, rec, key, args, body) in enumerate(items):
    open(f"{out}.{i}.args", "w", encoding="utf-8").write(args)
    if body is not None: open(f"{out}.{i}.text", "w", encoding="utf-8").write(body)
    print(f"{i}\t{who}\t{verb}\t{rec}\t{key}")
print("LOOP" if "LOOP-STATE.json" in top else "", file=open(f"{out}.loop", "w"))
PY
  local took="" held=0
  cat "$list.left"
  PHONE_SAID=$(cat "$list.phone" 2> /dev/null)
  while IFS=$'\t' read -r -u 3 i who verb rk key; do
    args=$(cat "$list.$i.args")
    if [ "$verb" = notes.create ]; then
      "$who" call notes.create --place "$COMPANY" "$args" --stdin text < "$list.$i.text" > "$list.$i.out" 2> "$list.$i.err" && [ "$(jget "$list.$i.out" answer)" = done ] \
        && got=$(unwrap < "$list.$i.out" | python3 -I -c 'import json, sys; print(json.load(sys.stdin)["note"])' 2> /dev/null) && [ -n "$got" ] \
        || { WHY="$key of $name was not carried in as a note: $(first "$list.$i.err" "$list.$i.out")"; return 1; }
      if [ "$rk" = held ]; then held=$((held + 1)); else notes=$((notes + 1)); fi
    else
      if [ -z "$head" ]; then
        oa call talk.read.room --place "$COMPANY" "{\"room\":\"$ROOM\",\"after\":null,\"rows\":1}" > "$list.room" 2> "$list.room.err" < /dev/null \
          && head=$(unwrap < "$list.room" | python3 -I -c 'import json, sys; print(json.dumps(json.load(sys.stdin)["head"]))' 2> /dev/null) && [ -n "$head" ] \
          || { WHY="the Owner's read of the room of $name gave no head: $(first "$list.room.err" "$list.room")"; return 1; }
      fi
      "$who" call talk.turn.post --place "$COMPANY" "${args/\"@HEAD@\"/$head}" > "$list.$i.out" 2> "$list.$i.err" < /dev/null && [ "$(jget "$list.$i.out" answer)" = done ] \
        && got=$(unwrap < "$list.$i.out" | python3 -I -c 'import json, sys; d = json.load(sys.stdin); print(d["turn"], json.dumps(d["head"]))' 2> /dev/null) && [ -n "$got" ] \
        || { WHY="$key of $name was not carried into its room: $(first "$list.$i.err" "$list.$i.out")"; return 1; }
      head=${got#* }; got=${got%% *}; posts=$((posts + 1)); took="$took $got"
    fi
    printf '%s=%s %s\n' "$rk" "$got" "$key" >> "$made"
  done 3< "$list.items"
  # the turns carried into the room are history the loop outside woke the lead for: with the loop's wake carried, taken
  if [ -n "$took" ] && [ -n "$(cat "$list.loop" 2> /dev/null)" ]; then
    args=$(python3 -I -c 'import json, sys; print(json.dumps({"kind": "plan", "title": "wake taken", "text": " ".join(sys.argv[1].split()), "tags": ["wake-taken"], "about": [],
  "overrides": {"extraction": None, "level": None, "retention": None, "archive_after_days": None}, "source": "Observed", "written_from": [], "origin": None}))' "$took")
    oa call notes.create --place "$COMPANY" "$args" > "$list.taken" 2> "$list.taken.err" < /dev/null && [ "$(jget "$list.taken" answer)" = done ] \
      && got=$(unwrap < "$list.taken" | python3 -I -c 'import json, sys; print(json.load(sys.stdin)["note"])' 2> /dev/null) && [ -n "$got" ] \
      || { WHY="the turns carried into the room of $name were not marked taken: $(first "$list.taken.err" "$list.taken")"; return 1; }
    printf 'held=%s taken %s\n' "$got" "$posts" >> "$made"; held=$((held + 1))
  fi
  CARRIED_SAID="$notes notes of the lead (the charter, the plan, the projects' handovers and plans), $posts turns in the room (orders, letters, the loop's logs, the asks to the Owner) and $held records of the wake, the pause and the open requests$( [ $((notes + posts + held)) -gt 0 ] || echo ": nothing new")"
}

# carry_handover <company> <folder>: the folder's handover (HANDOVER.md, else STATE.md, as carry_in found it) as the lead's
# first note, each of the two files once. HANDOVER: its note ("" when the folder holds none), HANDOVER_FILE its file's name,
# HANDOVER_SAID what was done
HANDOVER=""; HANDOVER_FILE=""; HANDOVER_SAID=""
carry_handover() {
  local name=$1 folder=$2 made=$FA/lead-$1.made args none="found (no HANDOVER.md, no STATE.md)"
  HANDOVER=""; HANDOVER_SAID=""
  HANDOVER_FILE=$(cat "$T/carry.$name.handover")
  if [ -z "$HANDOVER_FILE" ]; then
    # NO HANDOVER AT ITS TOP (q77 (9)): the company moves in all the same, and the lead's first note says that no handover
    # was found and names the files the move read (the record's carried= files); nothing is invented. Kept in the record
    # as nohandover=<note>, once; a folder that holds nothing (a company made by the move itself) gets no such note
    [ -n "$(ls -A "$folder" 2> /dev/null | grep -v '^\.')" ] || return 0
    HANDOVER=$(sed -n 's/^nohandover=\([^ ]*\).*/\1/p' "$made" | tail -n 1)
    if [ -n "$HANDOVER" ]; then HANDOVER_SAID="none found; already said so in the lead's note $HANDOVER"; return 0; fi
    args=$(python3 -I -c 'import json, re, sys
read = []
for l in open(sys.argv[1], encoding="utf-8"):
    if l.startswith("carried="):
        f = re.sub(r"(:[0-9a-f]{16}(#\d+ of \d+)?|@\d+)$", "", l.rstrip("\n").split(" ", 1)[1])
        if f not in read: read.append(f)
over = [l for l in open(sys.argv[2], encoding="utf-8") if re.match(r"not carried: \"(HANDOVER|STATE)\.md\" ", l)]
text = "No handover was carried in from the top of the folder.\n" + "".join(over) if over else "No handover was found at the top of the folder: no HANDOVER.md and no STATE.md.\n"
text += "The move read: %s.\n" % (", ".join(read) if read else "no file it carries in")
print(json.dumps({"kind": "plan", "title": "no handover: none found at the move", "text": text, "tags": ["handover"], "about": [],
  "overrides": {"extraction": None, "level": None, "retention": None, "archive_after_days": None}, "source": "Observed", "written_from": [], "origin": None}))' \
      "$made" "$T/carry.$name.left") || { WHY="the record of $name could not be read"; return 1; }
    lead_a call notes.create --place "$COMPANY" "$args" > "$T/handover.$name" 2> "$T/handover.$name.err" && [ "$(jget "$T/handover.$name" answer)" = done ] \
      || { WHY="the lead's note that no handover was found for $name was not written: $(first "$T/handover.$name.err" "$T/handover.$name")"; return 1; }
    HANDOVER=$(unwrap < "$T/handover.$name" | python3 -I -c 'import json, sys; print(json.load(sys.stdin)["note"])' 2> /dev/null)
    [ -n "$HANDOVER" ] || { WHY="notes.create of the no-handover note of $name named no note: $(first "$T/handover.$name")"; return 1; }
    printf 'nohandover=%s\n' "$HANDOVER" >> "$made"
    ! grep -qE '^not carried: "(HANDOVER|STATE)\.md" ' "$T/carry.$name.left" || none="carried in (over the ceiling, named above)"
    HANDOVER_SAID="none $none: the lead's first note $HANDOVER says so and names the files the move read"
    return 0
  fi
  # carried already only by a line of its own: STATE.md's, of a run whose ceiling held HANDOVER.md back, does not speak for it
  HANDOVER=$(sed -n "s/^handover=\([^ ]*\) $HANDOVER_FILE\$/\1/p" "$made" | tail -n 1)
  if [ -n "$HANDOVER" ]; then HANDOVER_SAID="already carried in as the lead's note $HANDOVER"; return 0; fi
  # its text goes in by standard input: one argument of a program holds 128 KiB at most
  args=$(python3 -I -c 'import json, sys
open(sys.argv[3], "w", encoding="utf-8").write(open(sys.argv[1], encoding="utf-8", errors="replace").read())
print(json.dumps({"kind": "plan", "title": "handover: %s, carried in at the move" % sys.argv[2], "tags": ["handover"], "about": [],
  "overrides": {"extraction": None, "level": None, "retention": None, "archive_after_days": None}, "source": "Observed", "written_from": [], "origin": None}))' \
    "$folder/$HANDOVER_FILE" "$HANDOVER_FILE" "$T/handover.$name.text") || { WHY="the handover $HANDOVER_FILE of $name could not be read"; return 1; }
  lead_a call notes.create --place "$COMPANY" "$args" --stdin text < "$T/handover.$name.text" > "$T/handover.$name" 2> "$T/handover.$name.err" && [ "$(jget "$T/handover.$name" answer)" = done ] \
    || { WHY="the handover $HANDOVER_FILE of $name was not written as the lead's note: $(first "$T/handover.$name.err" "$T/handover.$name")"; return 1; }
  HANDOVER=$(unwrap < "$T/handover.$name" | python3 -I -c 'import json, sys; print(json.load(sys.stdin)["note"])' 2> /dev/null)
  [ -n "$HANDOVER" ] || { WHY="notes.create of the handover of $name named no note: $(first "$T/handover.$name")"; return 1; }
  printf 'handover=%s %s\n' "$HANDOVER" "$HANDOVER_FILE" >> "$made"
  HANDOVER_SAID="carried in as the lead's first note $HANDOVER"
}

[ "${BASH_SOURCE[0]}" = "$0" ] || return 0
NAME=""; FOLDER=""; HARNESS=""; VAULT_HOST=""; DEFINITION=""
usage() { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
while [ $# -gt 0 ]; do
  case "$1" in
    --harness) [ $# -ge 2 ] || usage; HARNESS=$2; shift 2 ;;
    --vault-host) [ $# -ge 2 ] && [ -n "$2" ] || usage; VAULT_HOST=$2; shift 2 ;;
    --definition) [ $# -ge 2 ] && [ -n "$2" ] || usage; DEFINITION=$2; shift 2 ;;
    -*) usage ;;
    *) if [ -z "$NAME" ]; then NAME=$1; elif [ -z "$FOLDER" ]; then FOLDER=$1; else usage; fi; shift ;;
  esac
done
# by a definition the harness is attach's to return, so neither choice is made here
if [ -z "$DEFINITION" ]; then
  case "$HARNESS" in ""|claude-code|antigravity|codex|grok|sol) ;; *) usage ;; esac
  # the ssh form is the wrapper harnesses' (attach.sh --vault-host): the other two kits print both forms already
  case "$HARNESS:$VAULT_HOST" in *:|codex:*|grok:*|sol:*) ;; *) usage ;; esac
fi
[ -n "$NAME" ] && [ -n "$FOLDER" ] || usage
exec < /dev/null
m1_config
T=$(mktemp -d /tmp/m3-move-in.XXXXXX)
trap 'rm -rf "$T"' EXIT
WHY=""
if trial_vault && move_company_in "$NAME" "$FOLDER" ${DEFINITION:+"$DEFINITION"}; then
  echo "company move-in green: $NAME: place $COMPANY, room $ROOM, lead $LEAD"
  exit 0
fi
echo "company move-in red: ${WHY:-no answer}"; exit 1
