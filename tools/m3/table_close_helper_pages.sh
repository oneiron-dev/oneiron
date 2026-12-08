#!/usr/bin/env bash
# table_close_helper_pages.sh: THE TABLE CLOSE HELPER FINDS A TASK PAST THE FIRST PAGE (row
# m3-table-close-helper-reads-every-page; the Orchestrator's ruling of Tue 8 Dec 20:25: the helper of
# m3-table-close-helper-is-callable made ONE tasks.list, ignored its next cursor and answered tasks.not_found for a task
# past page one, also when it was given the task's exact id).
# Its OWN scratch vault on A (this machine; no B, no ssh, no unit, no lane or trial folder, no key printed), the pack
# tasks in force, FILLED with 300 rows at the table's place as the Owner through the door's `calls`
# (tools/m3/fill_history.py: the lines row-000 to row-299), so that tasks.list (256 tasks a page by default) has a second
# page. The helper (tools/m3/table_close_in_vault.sh --close, the callable mode) is called as the lane calls it, at the
# Owner's door and the table's place, with M1_PROGRAM a wrapper that writes each call it makes (verb and argument) to a
# trace of its own, so the pages it followed are counted from outside it:
#   fill     the tasks at the table's place, counted by this check's own read of every page of tasks.list (at least
#            257), and the pages that read took (at least 2); the tasks of page one and those past it;
#   by row   a task past page one closed by its row id (its line): exit 0 and its one line; its trace: the list pages it
#            followed (at least 2), the first with no after, each next one after the cursor the page before gave, and
#            ONE tasks.steer; tasks.get reads it Done, by the Owner, the reason its result's text;
#   by id    another task past page one closed by its exact task id: exit 0 and its one line; its trace: tasks.get, no
#            tasks.list, ONE tasks.steer; tasks.get reads it Done, by the Owner, with its reason;
#   unknown  a row no task has: exit 4, tasks.not_found on stderr, nothing on stdout; its trace: every list page, the
#            last one with no next cursor, and no tasks.steer;
#   landed   a LANDED row past page one: exit 3, table.row_landed on stderr, nothing on stdout, no call of the vault; its
#            task still reads Open;
#   kept     every page read again: the same count of tasks, the two closed read Done and every other task Open.
#   [M1_PROGRAM=<oneiron>] [M3_FILL=300] bash tools/m3/table_close_helper_pages.sh [--keep]
# With no M1_PROGRAM it builds this tree's program first (cargo). One line a case, then the last line: "table close
# helper pages: green (...)" or "table close helper pages: red, <first unexpected answer>"; exit 0, 1, 2 (usage).
# M3 piece: 7
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd); m2=$(cd "$here/../m2" && pwd)
eval "$(sed -e '/^team_claim_dep() {/,$d' -e "s|^HERE=.*|HERE=$m2|" "$m2/team_claim_dep.sh")"
red() { echo "table close helper pages: red, $1"; exit 1; }
FILL=${M3_FILL:-300}
build || red "$WHY"
need_a && need_pack tasks || red "$WHY"
PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; FA=$T
for i in $(seq 1 60); do
  oa call pack.list_verbs null > "$T/verbs" 2> "$T/verbs.err" \
    && python3 -I -c 'import json, sys; sys.exit(0 if any(v["name"].startswith("tasks.") for v in json.load(open(sys.argv[1]))["output"]) else 1)' "$T/verbs" 2> /dev/null && break
  [ "$i" = 60 ] && red "the pack tasks is not in force at A's door in 60 s: $(first "$T/verbs.err" "$T/verbs")"
  sleep 1
done
table_place || red "the table's place: $WHY"
touch "$FA/places" "$FA/rooms"
f0=$(date +%s)
python3 -I "$here/fill_history.py" "$DOOR_A" "$TABLE" "$FA/places" "$FA/rooms" "$FILL" "$T/fill.tasks" > "$T/fill" 2>&1 || red "the fill: $(first "$T/fill")"
echo "filled in $(( $(date +%s) - f0 )) s (the Owner's \`calls\`, tools/m3/fill_history.py): $(tail -n 1 "$T/fill")"
task_of_row() { awk -v r="$1" '$1 == r { print $2 }' "$T/fill.tasks"; }

# read_all <name>: this check's own read of every page of tasks.list at the table's place, as the Owner; writes
# <name>.pages ("<n> <after> <next>" a page) and <name>.tasks ("<page> <task> <line> <state>" a task)
read_all() {
  local after=null p=0 out
  : > "$T/$1.pages"; : > "$T/$1.tasks"
  while :; do
    p=$((p + 1))
    oa call tasks.list --place "$TABLE" "{\"asked\":null,\"origin\":null,\"role\":null,\"live_only\":false,\"count\":0,\"after\":$after,\"ready_only\":false}" > "$T/$1.$p" 2> "$T/$1.$p.err" \
      || { WHY="the Owner's tasks.list page $p: $(first "$T/$1.$p.err" "$T/$1.$p")"; return 1; }
    out=$(python3 -I - "$T/$1.$p" "$p" "$T/$1.tasks" <<'PY'
import json, sys
d = json.load(open(sys.argv[1])); d = d.get("output", d)
with open(sys.argv[3], "a") as f:
    for item in d.get("tasks") or []:
        t = item[-1] if isinstance(item, list) else item
        f.write("%s %s %s %s\n" % (sys.argv[2], t["task"], t.get("line") or "-", t.get("state")))
print(len(d.get("tasks") or []), json.dumps(d["next"]) if d.get("next") else "null")
PY
) || { WHY="the Owner's tasks.list page $p did not read: $(first "$T/$1.$p")"; return 1; }
    set -- "$1" ${out% *} "${out#* }"
    echo "$2 $after $3" >> "$T/$1.pages"
    [ "$3" = null ] && return 0
    [ "$3" != "$after" ] || { WHY="tasks.list gave the same next cursor twice: $3"; return 1; }
    after=$3
  done
}
read_all before || red "$WHY"
N=$(wc -l < "$T/before.tasks"); P=$(wc -l < "$T/before.pages")
SIZES=$(awk '{ printf "%s%s", (NR > 1 ? ", " : ""), $1 }' "$T/before.pages")
[ "$N" -ge 257 ] && [ "$P" -ge 2 ] || red "the scratch vault has $N tasks at the table's place in $P list page(s) ($SIZES), not at least 257 in at least 2"
mapfile -t PAST < <(awk '$1 > 1 && $3 ~ /^row-/ { print $3 }' "$T/before.tasks")
[ "${#PAST[@]}" -ge 3 ] || red "fewer than three filled rows are past page one: ${#PAST[@]}"
P1NEXT=$(awk 'NR == 1 { print $3 }' "$T/before.pages")
echo "fill: green ($N tasks in the scratch vault at the table's place; tasks.list read in $P pages of $SIZES; page one ends at the cursor ${P1NEXT:1:12}; ${#PAST[@]} filled rows past page one, e.g. ${PAST[0]} on page $(awk -v r="${PAST[0]}" '$3 == r { print $1 }' "$T/before.tasks"))"

# the helper, as the lane calls it, with each of its calls traced from outside
cat > "$T/traced" <<WRAP
#!/usr/bin/env bash
printf '%s\t%s\n' "\$2" "\${5:-}" >> "\$M3_TRACE"
exec "$PA" "\$@"
WRAP
chmod +x "$T/traced"
helper() {  # helper <case> <row> <table state>
  : > "$T/trace.$1"
  M3_TRACE=$T/trace.$1 M1_PROGRAM=$T/traced bash "$here/table_close_in_vault.sh" --close "$2" --reason "closed on the table: $2 ($1)" --table-state "$3" --door "$DOOR_A" --place "$TABLE" > "$T/out.$1" 2> "$T/err.$1"
}
verbs() { cut -f1 "$T/trace.$1" | tr '\n' ' ' | sed 's/ $//'; }
lists() { awk -F'\t' '$1 == "tasks.list"' "$T/trace.$1" | python3 -I -c 'import json, sys; [print(json.dumps(json.loads(l.split("\t", 1)[1]).get("after"))) for l in sys.stdin]'; }
reads_closed() {  # reads_closed <row> <task> <reason>: tasks.get says Done, by the Owner with no try, the reason its text
  oa call tasks.get --place "$TABLE" "{\"task\":\"$2\"}" > "$T/get.$1" 2> "$T/get.$1.err" || return 1
  python3 -I - "$T/get.$1" "$OWNER" "$3" <<'PY'
import json, sys
d = json.load(open(sys.argv[1])); d = d.get("output", d)
r = d.get("result") or {}
ok = d.get("state") == "Done" and r.get("by") == sys.argv[2] and r.get("attempt") is None and r.get("text") == sys.argv[3]
print(json.dumps({k: d.get(k) for k in ("line", "state", "result")})[:300]); sys.exit(0 if ok else 1)
PY
}

# by row: a task past page one, by its row id
ROW1=${PAST[0]}; TASK1=$(task_of_row "$ROW1")
helper byrow "$ROW1" closed; rc=$?
[ $rc = 0 ] && [ "$(cat "$T/out.byrow")" = "closed: task $TASK1 (row $ROW1) from Open, why: closed on the table: $ROW1 (byrow)" ] \
  || red "the helper's close of $ROW1 (past page one) by its row id (exit $rc): $(first "$T/err.byrow" "$T/out.byrow"); its calls: $(verbs byrow)"
mapfile -t AFTERS < <(lists byrow)
want_afters=$(awk '{ print $2 }' "$T/before.pages" | head -n "${#AFTERS[@]}" | tr '\n' ' ')
[ "${#AFTERS[@]}" -ge 2 ] && [ "${AFTERS[0]}" = null ] && [ "$(printf '%s ' "${AFTERS[@]}")" = "$want_afters" ] && [ "$(grep -c '^tasks.steer' "$T/trace.byrow")" = 1 ] \
  || red "the helper's close of $ROW1 did not follow the pages: its calls $(verbs byrow); its afters ${AFTERS[*]}; the pages' $want_afters"
reads_closed "$ROW1" "$TASK1" "closed on the table: $ROW1 (byrow)" > "$T/say.byrow" || red "$ROW1 does not read closed by the Owner with its reason: $(first "$T/say.byrow" "$T/get.$ROW1.err")"
echo "by row: green (exit 0, $(cat "$T/out.byrow" | cut -c1-140); it followed ${#AFTERS[@]} list pages, the second after ${AFTERS[1]:1:12}, page one's next cursor; then ONE tasks.steer; tasks.get: $(cut -c1-160 "$T/say.byrow"))"

# by id: another task past page one, by its exact task id
ROW2=${PAST[1]}; TASK2=$(task_of_row "$ROW2")
helper byid "$TASK2" closed; rc=$?
[ $rc = 0 ] && [ "$(cat "$T/out.byid")" = "closed: task $TASK2 (row $TASK2) from Open, why: closed on the table: $TASK2 (byid)" ] \
  || red "the helper's close of $ROW2 (past page one) by its exact task id $TASK2 (exit $rc): $(first "$T/err.byid" "$T/out.byid"); its calls: $(verbs byid)"
[ "$(verbs byid)" = "tasks.get tasks.steer" ] || red "the helper's close by the exact id did not read the task with tasks.get alone: its calls $(verbs byid)"
reads_closed "$ROW2" "$TASK2" "closed on the table: $TASK2 (byid)" > "$T/say.byid" || red "$ROW2 does not read closed by the Owner with its reason: $(first "$T/say.byid" "$T/get.$ROW2.err")"
echo "by id: green (exit 0, $(cut -c1-140 "$T/out.byid"); its calls: $(verbs byid), no list; it is the row $ROW2 on page $(awk -v r="$ROW2" '$3 == r { print $1 }' "$T/before.tasks"))"

# unknown: a row no task has, refused after the last page
helper unknown row-nowhere closed; rc=$?
mapfile -t AFTERS < <(lists unknown)
want_afters=$(awk '{ print $2 }' "$T/before.pages" | tr '\n' ' ')
[ $rc = 4 ] && grep -qF "tasks.not_found" "$T/err.unknown" && [ ! -s "$T/out.unknown" ] && [ "${#AFTERS[@]}" = "$P" ] && [ "$(printf '%s ' "${AFTERS[@]}")" = "$want_afters" ] && ! grep -q '^tasks.steer' "$T/trace.unknown" \
  || red "the helper's close of the unknown row-nowhere was not refused tasks.not_found after every page (exit $rc, ${#AFTERS[@]} list calls of $P pages): $(first "$T/err.unknown" "$T/out.unknown"); its calls: $(verbs unknown)"
echo "unknown: green (exit 4 after all ${#AFTERS[@]} list pages, the last with no next cursor, no close: $(cut -c1-230 "$T/err.unknown"))"

# landed: a LANDED row past page one, refused by name, with no call
ROW3=${PAST[2]}; TASK3=$(task_of_row "$ROW3")
helper landed "$ROW3" landed; rc=$?
oa call tasks.get --place "$TABLE" "{\"task\":\"$TASK3\"}" > "$T/get.landed" 2> "$T/get.landed.err"
[ $rc = 3 ] && grep -qF "table.row_landed" "$T/err.landed" && [ ! -s "$T/out.landed" ] && [ ! -s "$T/trace.landed" ] && [ "$(jget "$T/get.landed" state)" = Open ] \
  || red "the helper's close of the LANDED $ROW3 was not refused by name with nothing changed (exit $rc, state $(jget "$T/get.landed" state)): $(first "$T/err.landed" "$T/out.landed"); its calls: $(verbs landed)"
echo "landed: green (exit 3, no call of the vault, $(cut -c1-140 "$T/err.landed"); $ROW3 still Open)"

# kept: the same tasks, two closed
read_all after || red "$WHY"
N2=$(wc -l < "$T/after.tasks")
closed=$(awk '$4 != "Open" { print $3 "=" $4 }' "$T/after.tasks" | sort | tr '\n' ' ' | sed 's/ $//')
want=$(printf '%s\n' "$ROW1=Done" "$ROW2=Done" | sort | tr '\n' ' ' | sed 's/ $//')
[ "$N2" = "$N" ] && [ "$closed" = "$want" ] || red "the tasks do not stand as before with two closed: $N2 of $N; not Open: ${closed:-none}"
echo "kept: green ($N2 tasks in $(wc -l < "$T/after.pages") pages; not Open: $closed)"

echo "table close helper pages: green ($N tasks in the scratch vault, tasks.list $P pages of $SIZES; the helper followed every page to close $ROW1 past page one by its row id, read $ROW2 past page one by its exact id with tasks.get and closed it, refused row-nowhere tasks.not_found after the last page and the LANDED $ROW3 table.row_landed)"
