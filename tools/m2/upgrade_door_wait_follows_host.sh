#!/usr/bin/env bash
# upgrade_door_wait_follows_host.sh: THE UPGRADE WAITS FOR THE UNIT IT RESTARTED AS LONG AS THE HOST NEEDS, UP TO 120 s
# (row upgrade-door-wait-follows-the-host). A healthy program once opened for calls 37 s after its restart, and the
# upgrade, whose wait was door's 30 s, had refused it already.
#   bash tools/m2/upgrade_door_wait_follows_host.sh        (from the workspace root)
# The WHOLE `tools/m2/trial.sh upgrade` of this tree runs here as it is, in real elapsed time, so the call site of the wait
# and the wait are the real ones. What stands in is the two machines, in a disposable vault fixture under /tmp: on PATH,
# ssh (a shell of this machine in B's home), scp, systemctl, journalctl and the sha256sum of /proc/<pid>/exe, and the
# program, old and new, which answers `status` at its door as the case says. M2_PROGRAM names the new program (nothing is
# built), M1_COMMIT its commit. Nothing here starts a unit, reads a live journal, uses ssh, a bus or the network, or
# touches another vault. Each case says, for each side, how long its restart takes, when its door answers after the
# restart, its invocations and its journal; the stand-ins write down every call they answer, with its time since the
# restart was issued.
# In this order:
#   cut      M2_CUT_AFTER=b kills the run right after B's restart, before any status call to B.
#   healthy  B's restart takes 3 s, its door answers from 40 s; no journal is available on either machine. B is taken at
#            40 s by a fresh status call and not before (its door answered before the restart), with no journal read, no
#            invocation looked up and no is-active asked; A (its door at 2 s) the same; the upgrade ends green.
#   never    B's restart takes 3 s and its door never answers, while the unit is active and both an older start's journal
#            and this invocation's say `serving at`. B is refused at 120 s by side, unit, is-active, elapsed time and this
#            invocation's own last message (the key in it withheld), not the older start's nor another unit's later line;
#            nothing is written for B and A is not touched.
#   silent   the refusal's reading alone (trial.sh's unserved, no wait): an invocation with no message of its own, and a
#            machine with no journal, must each say that no message of this invocation was available.
# The last line is "upgrade door wait green: ..." or "upgrade door wait red: <the first answer that was not the expected
# one>". Exit 0 green, 1 red, 2 usage.
set -uo pipefail
[ $# = 0 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
TRIAL=$ROOT/tools/m2/trial.sh
exec < /dev/null
umask 077
W=$(mktemp -d /tmp/upgrade-door-wait.XXXXXXXX) || { echo "upgrade door wait red: no folder of its own under /tmp"; exit 1; }
trap 'rm -rf -- "$W"' EXIT
red() { echo "upgrade door wait red: $*"; exit 1; }
[ -f "$TRIAL" ] && [ -f "$ROOT/tools/m1/lib.sh" ] || red "no tools/m2/trial.sh or tools/m1/lib.sh beside this check"

# ---- the two machines: one stand-in for systemctl, journalctl and the program, reading the side's folder $HOME/machine
export STANDIN_VAULT=door-wait-check
export STANDIN_UNIT=oneiron-$STANDIN_VAULT STANDIN_REL=.local/share/oneiron/$STANDIN_VAULT STANDIN_B=$W/b
mkdir -p "$W/bin" "$W/new" || red "no folder for the stand-ins"
cat > "$W/machine.py" <<'PY'
import hashlib, json, os, sys, time
kind, args = sys.argv[1], sys.argv[2:]
home = os.environ["HOME"]
m = os.path.join(home, "machine")
def read(name):
    try:
        return open(os.path.join(m, name)).read()
    except OSError:
        return ""
def since():  # seconds since this side's unit restart was issued; None before it
    r = read("restarted").split()
    return (time.monotonic_ns() - int(r[0])) / 1e9 if r else None
def log(what):
    t = since()
    with open(os.path.join(m, "log"), "a") as f:
        f.write("%s %s\n" % ("-" if t is None else "%.3f" % t, what))
def due(what):  # the case's inputs of that kind due now, in order
    t = since()
    out = []
    for line in read("schedule").splitlines():
        s, k, rest = (line.split(" ", 2) + ["", ""])[:3]
        if t is not None and k == what and float(s) <= t:
            out.append(rest)
    return out
def invocation():
    inv = read("invocation0").strip()
    for rest in due("invocation"):
        inv = rest
    return inv
def door_open():  # the old program answers until the restart stops it; then as the case says
    return since() is None or "open" in due("door")
if kind == "systemctl":
    a = [x for x in args if x != "--user"]
    verb, unit = (a[0] if a else ""), (a[-1] if len(a) > 1 else "")
    main = unit in (os.environ["STANDIN_UNIT"], os.environ["STANDIN_UNIT"] + ".service")
    if verb == "restart" and main:
        with open(os.path.join(m, "restarted"), "a") as f:
            f.write("%d\n" % time.monotonic_ns())
        prog = os.path.join(home, os.environ["STANDIN_REL"], "bin", "oneiron")
        with open(os.path.join(m, "running"), "w") as f:
            f.write(hashlib.sha256(open(prog, "rb").read()).hexdigest())
        log("restart " + unit)
        time.sleep(float(read("restart_secs").strip() or 0))  # the old process stops, then the new one starts
        sys.exit(0)
    if verb == "show" and "InvocationID" in a:
        log("invocation lookup")
        print(invocation())
        sys.exit(0)
    if verb == "show" and "MainPID" in a:
        log("mainpid")
        print(4242 if read("running") else 0)
        sys.exit(0)
    if verb == "is-active":
        log("is-active")
        print("active")
        sys.exit(0)
    if verb in ("daemon-reload", "restart", "is-enabled", "enable", "start"):
        log("other " + verb + " " + unit)
        if verb == "is-enabled":
            print("enabled")
        sys.exit(0)
    log("unknown systemctl " + " ".join(a))
    sys.exit(1)
if kind == "journalctl":
    want, cat, n, i = None, False, None, 0
    while i < len(args):
        x = args[i]
        if x.startswith("_SYSTEMD_INVOCATION_ID="):
            want = x.split("=", 1)[1]
        elif x in ("-o", "--output", "-n", "--lines") and i + 1 < len(args):
            if x in ("-o", "--output"):
                cat = args[i + 1] == "cat"
            else:
                n = int(args[i + 1])
            i += 1
        i += 1
    log("journal read")
    if os.path.exists(os.path.join(m, "journal_off")):
        print("No journal files were found.", file=sys.stderr)
        sys.exit(1)
    lines = [l.split(" ", 1) for l in read("journal0").splitlines() if " " in l] + [r.split(" ", 1) for r in due("journal")]
    msgs = [msg for inv, msg in lines if want is None or inv == want]
    for msg in (msgs if n is None else msgs[len(msgs) - n:] if n > 0 else []):
        print(msg if cat else "Dec 13 00:00:00 stand-in oneiron[4242]: " + msg)
    sys.exit(0)
if kind == "oneiron":
    which = "seat" if os.environ.get("ONEIRON_DOOR", "").endswith(".seats") else "status"
    if args[:1] == ["status"]:
        if door_open():
            log(which + " answered")
            print(json.dumps({"vault": read("vault").strip(), "commit": 7, "joined": True, "packs_changed": []}))
            sys.exit(0)
        log(which + " refused")
        print("host.door: the door at %s does not answer: Connection refused (os error 111)" % os.environ.get("ONEIRON_DOOR", "?"), file=sys.stderr)
        sys.exit(1)
    log("unknown oneiron " + " ".join(args))
    sys.exit(2)
sys.exit(2)
PY
for cmd in systemctl journalctl; do
  printf '#!/bin/sh\nexec python3 -I %s %s "$@"\n' "$W/machine.py" "$cmd" > "$W/bin/$cmd" || red "no stand-in $cmd"
done
cat > "$W/bin/ssh" <<'SH'
#!/bin/sh
# ssh to B: a shell of this machine in B's home (the host's name is skipped)
while [ $# -gt 0 ]; do case "$1" in -o) shift 2 ;; -*) shift ;; *) break ;; esac; done
shift
cd "$STANDIN_B" && HOME=$STANDIN_B exec bash -c "$*"
SH
cat > "$W/bin/scp" <<'SH'
#!/bin/sh
while [ $# -gt 0 ]; do case "$1" in -o) shift 2 ;; -*) shift ;; *) break ;; esac; done
exec cp "$1" "${2#*:}"
SH
cat > "$W/bin/sha256sum" <<'SH'
#!/bin/sh
# the program a unit's process runs (/proc/<pid>/exe) is the one its last restart started; any other file is read
case "$1" in /proc/*/exe) printf '%s  %s\n' "$(cat "$HOME/machine/running" 2> /dev/null)" "$1" ;; *) exec /usr/bin/sha256sum "$@" ;; esac
SH
chmod 700 "$W/bin"/* || red "the stand-ins are not runnable"
program() { printf '#!/bin/sh\n# the %s program of the check\nexec python3 -I %s oneiron "$@"\n' "$2" "$W/machine.py" > "$1" && chmod 700 "$1"; }
program "$W/new/oneiron" new || red "no new program"
NEW_SHA=$(sha256sum "$W/new/oneiron" | cut -c1-64)

# ---- the fixture: the check's own vault on two homes; A is this one
A_VAULT=$(python3 -I -c 'import secrets; print(secrets.token_hex(32))') COMMIT=c0ffee0123
invocation_id() { python3 -I -c 'import uuid; print(uuid.uuid4().hex)'; }
clock() { python3 -I -c 'import time; print(time.monotonic_ns())'; }
secs() { python3 -I -c 'import sys; print("%.1f" % ((int(sys.argv[2]) - int(sys.argv[1])) / 1e9))' "$1" "$2"; }
within_s() { python3 -I -c 'import sys; v = float(sys.argv[1]); sys.exit(0 if float(sys.argv[2]) <= v < float(sys.argv[3]) else 1)' "$@"; }
# side <a|b> <restart seconds>: that side's home made anew, the old program in place and running, its record beside it
side() {
  local h=$W/$1 d=$W/$1/$STANDIN_REL
  rm -rf "$h" && mkdir -p "$h/machine" "$d/bin" "$d/keys" "$d/data" && program "$d/bin/oneiron" old || return 1
  printf 'oldcommit\n%s\n1790000000\nupgrade\n' "$(sha256sum "$d/bin/oneiron" | cut -c1-64)" > "$d/bin/commit" || return 1
  sha256sum "$d/bin/oneiron" | cut -c1-64 | tr -d '\n' > "$h/machine/running" || return 1
  printf '%s\n' "$A_VAULT" > "$h/machine/vault" && printf '%s\n' "$2" > "$h/machine/restart_secs"
}
# case_fixture <name> <A restart seconds> <B restart seconds>: a fresh fixture; CASE the case's folder
case_fixture() {
  CASE=$W/$1; rm -rf "$CASE"; mkdir -p "$CASE" && side a "$2" && side b "$3" || red "$1: the fixture was not made"
  printf 'vault=%s\nmachine_a=%s\nmachine_b=%s\nowner=%s\nhost_b=b-standin\nmade_at=2026-12-13 00:00:00\n' \
    "$A_VAULT" "$(invocation_id)" "$(invocation_id)" "$(invocation_id)" > "$W/a/$STANDIN_REL/made" || red "$1: no record made"
}
# upgrade_run [VAR=value...]: the whole `tools/m2/trial.sh upgrade` on the fixture; its lines in $CASE/out and $CASE/err,
# its exit in RC, the clock read just before and after it in START and END
upgrade_run() {
  START=$(clock)
  ( cd "$ROOT" && env -u M2_CUT_AFTER -u M1_CALL_SECS -u M1_CONFIG HOME="$W/a" PATH="$W/bin:$PATH" M1_HOST_B=b-standin \
      M1_COMMIT=$COMMIT M2_PROGRAM="$W/new/oneiron" M2_READBACK=one M2_VAULT=$STANDIN_VAULT "$@" bash "$TRIAL" upgrade ) \
    > "$CASE/out" 2> "$CASE/err"
  RC=$?; END=$(clock)
}
log_of() { cat "$W/$1/machine/log" 2> /dev/null; }
after() { log_of "$1" | awk '$1 != "-"'; }   # what that side was asked after its restart was issued
restart_ns() { head -1 "$W/$1/machine/restarted" 2> /dev/null; }
first_at() { after "$1" | awk -v e="$2" 'substr($0, index($0, " ") + 1) == e { print $1; exit }'; }
count_of() { after "$1" | awk -v e="$2" 'substr($0, index($0, " ") + 1) == e' | wc -l; }
record() { sed -n "${2}p" "$W/$1/$STANDIN_REL/bin/commit"; }
SERVING="serving at $W/b/$STANDIN_REL/keys/door (export ONEIRON_DOOR=$W/b/$STANDIN_REL/keys/door)"
RUNNER="code runner: none (every start is refused)"

# ---- cut: M2_CUT_AFTER=b; the cut kills trial.sh itself, so its exit is 137 and it prints no line
case_fixture cut 1 1
printf '0 door open\n' > "$W/b/machine/schedule"
upgrade_run M2_CUT_AFTER=b 2> "$CASE/killed"   # what this shell says of the kill
r=$(restart_ns b)
[ -n "$r" ] || red "cut: B was not restarted (exit $RC): $(tail -1 "$CASE/out")"
cut_at=$(secs "$r" "$END"); asked=$(after b | grep -v ' restart ' | head -3 | tr '\n' ';')
echo "cut: B: restart issued (it takes 1 s), the run killed $cut_at s after it with exit $RC ($(grep -o 'Killed' "$CASE/killed" | head -1)); B asked after its restart: ${asked:-nothing}; A restarted: $([ -e "$W/a/machine/restarted" ] && echo yes || echo no); trial.sh's line: $(tail -1 "$CASE/out" | head -c 80)"
[ "$RC" = 137 ] && [ ! -s "$CASE/out" ] || red "cut: M2_CUT_AFTER=b did not kill the run after B's restart (exit $RC: $(head -c 200 "$CASE/out"))"
[ -z "$asked" ] || red "cut: after B's restart the cut run still asked B: $asked"
within_s "$cut_at" 1 3 || red "cut: the run was killed $cut_at s after B's restart was issued, not right after its 1 s restart"
[ ! -e "$W/a/machine/restarted" ] && [ "$(record b 1)" = oldcommit ] || red "cut: the run went past B's restart"

# ---- healthy: B's door answers 40 s after its restart is issued; no journal on either machine
case_fixture healthy 1 3
printf '40 door open\n' > "$W/b/machine/schedule"; printf '2 door open\n' > "$W/a/machine/schedule"
: > "$W/a/machine/journal_off"; : > "$W/b/machine/journal_off"
upgrade_run
r=$(restart_ns b); green=$(tail -1 "$CASE/out")
[ -n "$r" ] || red "healthy: B was not restarted (exit $RC): $green"
before_b=$(log_of b | awk '$1 == "-" && $2 == "status" && $3 == "answered"' | wc -l)
refused_b=$(count_of b "status refused"); taken_b=$(first_at b "status answered"); seat_b=$(first_at b "seat answered")
taken_a=$(first_at a "status answered")
said_b=$(grep -m1 '^trial.sh upgrade: B answers status at its door ' "$CASE/err")
said_a=$(grep -m1 '^trial.sh upgrade: A answers status at its door ' "$CASE/err")
looked=$( { log_of a; log_of b; } | grep -cE ' (journal read|invocation lookup|is-active)$')
echo "healthy: B: restart issued (it takes 3 s); its door answered status $before_b times before the restart and refused $refused_b fresh calls after it; taken at its first answer, ${taken_b:-never} s after the restart was issued; then its seat at ${seat_b:-never} s, the process digest ($(count_of b mainpid) reads) and the record beside its copy: $(record b 4) of $(record b 1)"
echo "healthy: B: trial.sh says: ${said_b:-NO LINE}"
echo "healthy: A: its door at ${taken_a:-never} s after its restart; trial.sh says: ${said_a:-NO LINE}"
echo "healthy: journal reads, invocation lookups and is-active asked on either machine: $looked (journalctl on both says: No journal files were found.)"
echo "healthy: outcome: exit $RC, $(secs "$r" "$END") s after B's restart was issued: ${green:0:160}"
[ "$RC" = 0 ] && [[ $green == "trial vault green: upgraded to the program of commit $COMMIT "* ]] || red "healthy: the upgrade did not end green (exit $RC): $green"
[ "$(wc -l < "$W/b/machine/restarted")" = 1 ] && [ "$(wc -l < "$W/a/machine/restarted")" = 1 ] || red "healthy: not one restart on each side"
[ "$before_b" -ge 1 ] && [ "$refused_b" -ge 30 ] || red "healthy: no evidence that a fresh answer was needed (answered before the restart $before_b, refused after it $refused_b)"
[ -n "$taken_b" ] && within_s "$taken_b" 40 41.5 || red "healthy: B was taken ${taken_b:-never} s after its restart was issued, not at its door's 40 s"
said_s=$(sed -n 's/^trial.sh upgrade: B answers status at its door \([0-9.]*\) s after its restart was issued (fresh status call [0-9]* after the restart)$/\1/p' <<< "$said_b")
[ -n "$said_s" ] && within_s "$said_s" 40 41.5 || red "healthy: trial.sh did not report B's elapsed time: ${said_b:-no line}"
[ "$looked" = 0 ] || red "healthy: the way to green consulted a journal, an invocation or is-active ($looked times): $(log_of b | grep -E 'journal|invocation|is-active' | head -2 | tr '\n' ';')"
[ -n "$seat_b" ] && within_s "$seat_b" "$taken_b" 45 && [ "$(count_of b mainpid)" -ge 1 ] || red "healthy: B's seat and process were not checked after its door answered"
[ "$(record b 1)" = "$COMMIT" ] && [ "$(record b 2)" = "$NEW_SHA" ] && [ "$(record a 1)" = "$COMMIT" ] || red "healthy: no commit record of the new program beside each copy"
[ -n "$said_a" ] && [ -n "$taken_a" ] && within_s "$taken_a" 2 3.5 || red "healthy: A, restarted after B, was not taken at its door's 2 s (${taken_a:-never}): ${said_a:-no line}"
within_s "$(secs "$r" "$END")" 40 55 || red "healthy: the upgrade did not end promptly after B was taken ($(secs "$r" "$END") s after the restart was issued)"

# ---- never: B's door never answers; the unit is active and journals say `serving at`
case_fixture never 1 3
N0=$(invocation_id) N2=$(invocation_id) N9=$(invocation_id)
KEY=$(python3 -I -c 'import secrets; print(secrets.token_hex(32))')
OWN="host.open: the vault's log is read again from segment 3 of 9 (key $KEY)"
OWN_SHOWN="host.open: the vault's log is read again from segment 3 of 9 (key <withheld>)"
OTHER="path: the forward between the two doors is up again"
printf '%s\n' "$N0" > "$W/b/machine/invocation0"
printf '%s %s\n%s %s\n' "$N0" "$RUNNER" "$N0" "$SERVING" > "$W/b/machine/journal0"
printf '0 invocation %s\n1 journal %s %s\n20 journal %s %s\n30 journal %s %s\n100 journal %s %s\n' \
  "$N2" "$N2" "$RUNNER" "$N2" "$SERVING" "$N2" "$OWN" "$N9" "$OTHER" > "$W/b/machine/schedule"
upgrade_run
r=$(restart_ns b); why=$(tail -1 "$CASE/out")
[ -n "$r" ] || red "never: B was not restarted (exit $RC): $why"
refused_at=$(secs "$r" "$END"); refused_b=$(count_of b "status refused")
last_call=$(after b | awk '$2 == "status" { t = $1 } END { print t + 0 }')
told=$(sed -n 's/.* refused \([0-9.]*\) s after the restart was issued, after [0-9]* fresh status calls .*/\1/p' <<< "$why")
reads=$(after b | awk '$2 != "status" && $2 != "restart" { print $1 " " $2 }' | tr '\n' ';')
echo "never: B: restart issued (it takes 3 s); $refused_b fresh status calls refused, none answered, the last ${last_call} s after the restart was issued; the unit active; \`serving at\` in the journal of the older start ${N0:0:12} and of this invocation ${N2:0:12} (at 20 s), its own last message at 30 s, another unit's line at 100 s"
echo "never: B: after the wait, once each (seconds after the restart, what): ${reads:-nothing}"
echo "never: B: refused $refused_at s after the restart was issued (trial.sh says ${told:-nothing}); its record: $(record b 4) of $(record b 1); A restarted: $([ -e "$W/a/machine/restarted" ] && echo yes || echo no)"
echo "never: outcome: exit $RC: $why"
[ "$RC" = 1 ] && [[ $why == "trial vault red: the unit $STANDIN_UNIT on B does not answer status at its door within 120 s of its restart: refused "* ]] || red "never: B was not refused by side and unit (exit $RC): $why"
[ -n "$told" ] && within_s "$told" 120 120.6 && within_s "$refused_at" 120 122 || red "never: B was refused $refused_at s after its restart was issued (trial.sh: ${told:-none}), not at 120 s"
[[ $why == *"; its is-active: active; the last message of this invocation ${N2:0:12}: $OWN_SHOWN" ]] || red "never: the refusal does not name the unit's state and this invocation's own last message: $why"
[[ $why != *"$KEY"* && $why != *"serving at"* && $why != *"$N0"* && $why != *"${N0:0:12}"* && $why != *"$OTHER"* ]] || red "never: the refusal names a key, \`serving at\`, an older start or another unit's line: $why"
[ "$refused_b" -ge 100 ] && [ "$(count_of b "status answered")" = 0 ] && within_s "$last_call" 118.5 120.1 || red "never: the status calls did not fill the budget and stop at it ($refused_b refused, the last at $last_call s)"
[ "$reads" = "$(after b | awk '$2 == "is-active" || $2 == "invocation" || $2 == "journal" { if ($1 >= 120 && $1 < 125) print $1 " " $2 }' | tr '\n' ';')" ] \
  && [ "$(count_of b is-active)" = 1 ] && [ "$(count_of b "invocation lookup")" = 1 ] && [ "$(count_of b "journal read")" = 1 ] \
  || red "never: the refusal's reading was not one bounded read after the wait: ${reads:-none}"
[ "$(count_of b "seat answered")$(count_of b "seat refused")$(count_of b mainpid)" = 000 ] && [ "$(record b 1)" = oldcommit ] || red "never: B was taken on after the refusal"
[ ! -e "$W/a/machine/restarted" ] && [ "$(record a 1)" = oldcommit ] || red "never: the upgrade went on past B"

# ---- silent: the refusal's reading alone, as trial.sh writes it (its own unserved, within, secs_of, withheld and on)
pick() {
  local file=$1 name text; shift
  for name in "$@"; do
    text=$(sed -n "/^$name() {\$/,/^}\$/p; /^$name() { .*; }\$/p" "$file")
    [ -n "$text" ] || { echo "no function $name in $file" >&2; return 1; }
    printf '%s\n' "$text"
  done
}
{ pick "$TRIAL" unserved within secs_of withheld on && pick "$ROOT/tools/m1/lib.sh" first on_b; } > "$W/reading.sh" 2> "$W/pick.err" \
  || red "silent: trial.sh does not hold the refusal's reading: $(head -c 200 "$W/pick.err")"
case_fixture silent 0 0
N5=$(invocation_id)
printf '%s\n' "$N5" > "$W/b/machine/invocation0"
printf '%s %s\n%s %s\n' "$N0" "$RUNNER" "$N0" "$SERVING" > "$W/b/machine/journal0"
for journal in kept none; do
  [ "$journal" = kept ] || : > "$W/b/machine/journal_off"
  why=$(PATH="$W/bin:$PATH" bash -c '. "$1"; UNIT=$2; T=$3; M1_HOST_B=b-standin; M1_SSH=(ssh -o BatchMode=yes); : > "$T/b.status.err"; unserved b 120000 200; printf "%s\n" "$WHY"' \
    silent "$W/reading.sh" "$STANDIN_UNIT" "$CASE")
  echo "silent: journal $journal: $why"
  [[ $why == *"; its is-active: active; no message of this invocation ${N5:0:12} was available" ]] || red "silent: with the journal $journal and no message of this invocation, the refusal does not say so: $why"
  [[ $why != *"serving at"* && $why != *"${N0:0:12}"* ]] || red "silent: the refusal names an older start's line: $why"
done

echo "upgrade door wait green: 40 s door taken; never-serving unit refused at 120 s"
