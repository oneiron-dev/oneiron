#!/usr/bin/env bash
# stopwatch.sh: THE ENGINE'S STOPWATCH, first cut (row stopwatch-notes-find-cold-and-warm; the plan's D3 and D5). It times
# notes.find end to end on a pinned vault, cold and warm, and checks every timed reply exactly.
#   M1_PROGRAM=<oneiron> [STOPWATCH_DATA_ROOT=<folder>] bash tools/stopwatch.sh [--probes]
# The program is $M1_PROGRAM for every command; nothing is built. The vaults' data folders lie in a folder of their own
# under ${STOPWATCH_DATA_ROOT:-${CARGO_TARGET_DIR:-/tmp}} (a reply waits for its receipt to reach the disk, so the disk is
# part of the time); the keys, the doors' sockets and every other file lie in a folder of their own under /tmp, and each
# host reaches its data folder by the link a.data. Both folders are removed at exit and every host started is stopped.
# THE FILLED STATE: one vault (the Owner Ann, tools/m1/lib.sh), the notes pack, and 2,000 notes written at the Owner's door
# by the recipe of tools/m2/find_flat.sh (`vault fill 0 2000`: its generator, its seed, its texts), the ids of notes 0 to 4
# kept. THE MIX, three finds in the form M1_FIND: many (the six query words), one (the first query word), miss (the seventh
# word of the sorted candidates whose first six are the query words; it stands in no note). THE EXPECTED REPLIES: one
# untimed find of each on the host that did the fill, before any timing; many and one give the 5 kept notes, miss none.
# That host is stopped; its two folders are the filled state and are never opened again. Then TWO RUNS, each: COLD, 15
# samples (many, one, miss, five times over), each the first find of a host started on a fresh copy of the filled state;
# WARM, 150 samples, one host on a fresh copy, one untimed round, then 50 timed rounds on one connection. A time is from
# the request's line written and flushed to the reply's line read, by a monotonic clock, in ms. Every timed reply must
# answer done with the output of its expected reply exactly (the receipt is not compared). It prints p50 (the median) and
# p95 (nearest rank) of each regime and run, and the noise |p50 run 1 - p50 run 2| / p50 run 1 of each regime. It sets no
# bound on a time. Exit 0 when all 330 timed replies were exact; 1 with one line "stopwatch red: ..." when one was not (or
# an expected reply does not hold); 6 with one line "stopwatch cannot measure: ..." when it cannot measure.
# WITH --probes (row step-profile-of-notes-find-and-create): every host of the two runs starts with the step profile on
# (ONEIRON_STEP_PROFILE, hosts/node/src/door.rs), and the same 330 finds are timed and checked; then, on a warm copy of
# its own, 10 notes.create that are not counted and 50 that are, in a row, each a fresh note (M1_NOTE, "origin":null)
# with a word of its own that no other note holds; after a stop and a start (the profile off) each of the 50 is found by
# a notes.find of its word under the id its create answered. After the last timed call of a host and before it is
# stopped, one line that is not counted (`rows_read`) goes on the same connection, so the last record is in its log.
# Each timed sample is joined with its `host.steps` record, in order. Red (exit 1, named): a host's log that does not
# hold exactly one record for each call of the two verbs the script sent it with the profile on (none for a host with
# the profile off); a sample whose twelve steps are farther from its whole than the larger of 20 us and 2 % of it. After
# the seven lines: `steps <verb> <cold|warm> <step> n=<n> p50=<ms> p95=<ms> share=<% of the summed whole>` for
# notes.find cold (30), notes.find warm (300) and notes.create warm (50), the twelve steps each, then `whole` and
# `round_trip` (the client's clock) of each group, without a share.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/.." && pwd)
# shellcheck source=m1/lib.sh
. "$ROOT/tools/m1/lib.sh"
exec < /dev/null
unset ONEIRON_AS ONEIRON_TURN_TRACE ONEIRON_STEP_PROFILE M1_MODEL_SERVER
M1_HOST_B=""   # one machine: the stopwatch times the host that answers on it
M1_PROGRAM=${M1_PROGRAM:-}
case "$M1_PROGRAM" in "" | /*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
COLD=15        # cold samples a run
ROUNDS=50      # warm rounds a run, three timed finds each
MIX=(many one miss)
W=""; D=""; T=""
PROBES=no
[ "${1:-}" = --probes ] && PROBES=yes

cannot() { echo "stopwatch cannot measure: $*"; exit 6; }
cleanup() {
  set +e
  stop_a
  [ -n "$W" ] && rm -rf -- "$W"
  [ -n "$D" ] && rm -rf -- "$D"
}
trap cleanup EXIT
trap 'exit 6' INT TERM HUP

# client <mode> [args...]: the Owner at his side of the door of the host in $T, one connection, a call a line (the form of
# the client of tools/m2/find_flat.sh). Modes: fill, expect, cold <run> <sample> <find> [log], warm <run> [log], stats
# <file> <n>, noise; with --probes also creates <log>, found, quiet <log> <host>, steps (a [log] given: the host's profile
# is on, and the samples are joined with its records). Its own line on failure: "stopwatch red: ..." with exit 1, or
# "stopwatch cannot measure: ..." with exit 6.
client() {
  python3 -I - "$1" "$W" "$M1_NOTE" "$M1_FIND" "$T/a.keys/door" "${PLACE:-null}" "${@:2}" << 'PY'
import json, random, re, socket, statistics, sys, time
mode, work, note, find, door, place = sys.argv[1:7]
rest = sys.argv[7:]

def red(why):
    print("stopwatch red: " + why); sys.exit(1)

def cannot(why):
    print("stopwatch cannot measure: " + why); sys.exit(6)

# the recipe of tools/m2/find_flat.sh, its lines as they are: the same generator, the same seed, the same words
syll = ["ba", "ke", "mi", "to", "ru", "sa", "ne", "ho", "li", "du", "fa", "ge", "pi", "zo", "wu", "ja", "ve", "qi", "xo", "yu"]
r = random.Random(20261207)
vocab = sorted({"".join(r.choice(syll) for _ in range(4)) for _ in range(900)})[:600]   # filler: four syllables
cands = sorted({"".join(r.choice(syll) for _ in range(5)) for _ in range(12)})          # query: five, none in the filler
query = cands[:6]

def mix():
    if len(cands) < 7:
        cannot("the sorted candidates of the query words have no seventh word for the find miss")
    return {"many": " ".join(query), "one": query[0], "miss": cands[6]}

def canon(value):
    return json.dumps(value, sort_keys=True, separators=(",", ":"))

def p50_p95(times):
    s = sorted(times)
    return statistics.median(s), s[(95 * len(s) + 99) // 100 - 1]   # nearest rank: the ceil(0.95 n)-th smallest

def connect():
    s = socket.socket(socket.AF_UNIX)
    try:
        s.connect(door)
    except OSError as e:
        cannot("the door %s did not open: %s" % (door, e))
    return s.makefile("rw", encoding="utf-8")

def line(i, verb, args):
    return json.dumps({"jsonrpc": "2.0", "id": i, "method": "call", "params": {"verb": verb, "place": json.loads(place), "args": args}}) + "\n"

def find_args(words):
    return json.loads(find.replace("@WORDS@", words))

def untimed(f, i, verb, args):
    f.write(line(i, verb, args)); f.flush()
    back = f.readline()
    try:
        a = json.loads(back)
    except ValueError:
        cannot("%s %d had no reply: %r" % (verb, i, back[:200]))
    if a.get("result", {}).get("answer") != "done":
        return None, json.dumps(a)[:300]
    return a["result"].get("output"), None

def timed(f, request):
    t0 = time.monotonic_ns()
    f.write(request); f.flush()
    back = f.readline()
    t1 = time.monotonic_ns()
    return (t1 - t0) / 1e6, back

def differs(back, want):
    try:
        a = json.loads(back)
    except ValueError:
        return "no reply but %r" % back[:200]
    result = a.get("result") if isinstance(a, dict) else None
    if not isinstance(result, dict) or result.get("answer") != "done":
        return "it did not answer done: %s" % json.dumps(a)[:200]
    if canon(result.get("output")) != want:
        return "its output is not the expected reply: %s" % canon(result.get("output"))[:200]
    return None

# THE STEP PROFILE's records (hosts/node/src/door.rs STEP_PROFILE_VAR), with --probes
STEPS = "queue parse admission pack_body memory_reads commit_prepare store_build journal_append journal_sync publish receipt_view reply".split()
RECORD = re.compile(r"^host\.steps: (notes\.find|notes\.create) whole=([0-9]+) " + " ".join(s + "=([0-9]+)" for s in STEPS) + r" reads=([0-9]+)$")
EMPTY_SPAN = re.compile(r"^host\.steps: empty_span_ns=[0-9]+$")

def flush_line(f):   # one line that is not counted, on the same connection: the record of the line before is in the log
    f.write(json.dumps({"jsonrpc": "2.0", "id": -1, "method": "rows_read"}) + "\n"); f.flush()
    back = f.readline()
    try:
        json.loads(back)["result"]["rows_read"]
    except (ValueError, KeyError, TypeError):
        cannot("the line after the last timed call had no answer: %r" % back[:200])

def records(log, sent, host):   # the records of a host whose profile is on, one for each call of the two verbs sent it
    with open(log, encoding="utf-8", errors="replace") as l:
        said = [x.rstrip("\n") for x in l if x.startswith("host.steps:")]
    spans = [x for x in said if EMPTY_SPAN.match(x)]
    if len(spans) != 1:
        red("the log of %s holds %d lines 'host.steps: empty_span_ns=<n>', not the one of a start with the profile on" % (host, len(spans)))
    got = []
    for x in said:
        if EMPTY_SPAN.match(x):
            continue
        m = RECORD.match(x)
        if not m:
            red("the log of %s holds a line host.steps that is no record: %s" % (host, x[:200]))
        got.append(m)
    if [m.group(1) for m in got] != sent:
        red("the log of %s holds %d records host.steps (%s), not one for each of the %d calls of notes.find and notes.create the stopwatch sent it with the profile on" % (host, len(got), " ".join(m.group(1) for m in got)[:120], len(sent)))
    return [{"whole": int(m.group(2)), "steps": [int(x) for x in m.groups()[2:2 + len(STEPS)]], "reads": int(m.group(3 + len(STEPS)))} for m in got]

def joined(group, samples, recs):   # each timed sample with its record, in order; THE SUM RULE for every one
    with open("%s/steps.%s" % (work, group), "a", encoding="utf-8") as out:
        for (label, ms), rec in zip(samples, recs):
            total = sum(rec["steps"])
            if abs(rec["whole"] - total) > max(20, 0.02 * rec["whole"]):
                red("%s breaks the sum rule: whole %d us, its twelve steps sum to %d us" % (label, rec["whole"], total))
            out.write(json.dumps(dict(rec, round_trip=ms)) + "\n")

def probe_word(i):   # a word of its own for the create i: no other note of the vault holds it
    letters = "bcdfghjklmnpqrtvwxz"
    return "probe" + "".join(letters[i // len(letters) ** k % len(letters)] for k in (2, 1, 0))

def create_args(word):
    return json.loads(note.replace("@TITLE@", word).replace("@TEXT@", word))

def expected():
    out = {}
    for name in ("many", "one", "miss"):
        with open("%s/expect.%s" % (work, name), encoding="utf-8") as e:
            out[name] = e.read()
    return out

def main():
    if mode == "fill":   # `vault fill 0 2000` of tools/m2/find_flat.sh; the ids of notes 0 to 4 kept
        f = connect(); kept = []
        t0 = time.monotonic()
        for i in range(0, 2000):
            w = random.Random(i).choices(vocab, k=17)
            if i < 5:
                w[3 + i:9 + i] = query   # the six query words in the text, at a place of their own in each of the 5
            args = json.loads(note.replace("@TITLE@", " ".join(w[:3])).replace("@TEXT@", " ".join(w[3:])))
            out, why = untimed(f, i, "notes.create", args)
            if why:
                cannot("notes.create of note %d did not answer done: %s" % (i, why))
            if i < 5:
                kept.append(out["note"])
        with open(work + "/kept.json", "w", encoding="utf-8") as k:
            json.dump(kept, k)
        print("%.0f" % (time.monotonic() - t0))
    elif mode == "expect":   # one untimed find of each, on the host that did the fill, before any timing
        words = mix(); f = connect()
        with open(work + "/kept.json", encoding="utf-8") as k:
            kept = sorted(json.load(k))
        said = []
        for i, name in enumerate(("many", "one", "miss")):
            out, why = untimed(f, i, "notes.find", find_args(words[name]))
            if why:
                red("the expected reply of the find %s (%r) did not answer done: %s" % (name, words[name], why))
            if name == "miss":
                if out != []:
                    red("the expected reply of the find miss (%r) is not empty: %s" % (words[name], canon(out)[:200]))
            else:
                try:
                    ids = sorted({x["note"]["note"] for x in out})
                except (TypeError, KeyError):
                    red("the expected reply of the find %s (%r) holds no note ids: %s" % (name, words[name], canon(out)[:200]))
                if ids != kept:
                    red("the expected reply of the find %s (%r) gives the notes %s, not the notes 0 to 4 of the fill %s" % (name, words[name], ids, kept))
            with open("%s/expect.%s" % (work, name), "w", encoding="utf-8") as e:
                e.write(canon(out))
            said.append("%s %d notes" % (name, len(out)))
        print(", ".join(said) + " (miss is the word %s)" % words["miss"])
    elif mode == "cold":   # the first call this host answers after the status of its start: one timed find
        run, sample, name = rest[:3]
        want = expected()[name]; request = line(1, "notes.find", find_args(mix()[name]))
        f = connect()
        ms, back = timed(f, request)
        why = differs(back, want)
        if why:
            red("run %s cold sample %s find %s: %s" % (run, sample, name, why))
        with open("%s/r%s.cold" % (work, run), "a", encoding="utf-8") as t:
            t.write("%.6f\n" % ms)
        if len(rest) > 3:   # --probes: the host's one record joined with the sample
            flush_line(f)
            host = "the host of run %s cold sample %s" % (run, sample)
            joined("notes.find.cold", [("notes.find cold sample %s of run %s" % (sample, run), ms)], records(rest[3], ["notes.find"], host))
    elif mode == "warm":   # one untimed round, then the timed rounds in that order, all on one connection
        run, rounds = rest[0], int(rest[1])
        want = expected(); words = mix(); f = connect()
        requests = {name: line(0, "notes.find", find_args(words[name])) for name in ("many", "one", "miss")}
        for i, name in enumerate(("many", "one", "miss")):
            _, why = untimed(f, i, "notes.find", find_args(words[name]))
        times = []
        for k in range(rounds):
            for name in ("many", "one", "miss"):
                ms, back = timed(f, requests[name])
                why = differs(back, want[name])
                if why:
                    red("run %s warm sample %d find %s: %s" % (run, len(times) + 1, name, why))
                times.append(ms)
        with open("%s/r%s.warm" % (work, run), "w", encoding="utf-8") as t:
            t.write("".join("%.6f\n" % ms for ms in times))
        if len(rest) > 2:   # --probes: the untimed round's three records first, then one for each timed find
            flush_line(f)
            recs = records(rest[2], ["notes.find"] * (3 + len(times)), "the host of run %s warm" % run)
            joined("notes.find.warm", [("notes.find warm sample %d of run %s" % (i + 1, run), ms) for i, ms in enumerate(times)], recs[3:])
    elif mode == "creates":   # --probes: 10 creates not counted, then 50 timed, in a row on one host whose profile is on
        log = rest[0]; f = connect(); made = []; samples = []
        for i in range(60):
            word = probe_word(i)
            request = line(i, "notes.create", create_args(word))
            ms, back = timed(f, request)
            try:
                a = json.loads(back)
                note_id = a["result"]["output"]["note"] if a["result"]["answer"] == "done" else None
            except (ValueError, KeyError, TypeError):
                note_id = None
            if note_id is None:
                red("notes.create of the word %s did not answer done with a note: %s" % (word, back[:200]))
            made.append((word, note_id))
            if i >= 10:
                samples.append(("notes.create warm sample %d" % (i - 9), ms))
        if len({n for _, n in made}) != len(made):
            red("two of the 60 creates answered the same note: a create answered a note that stands")
        flush_line(f)
        joined("notes.create.warm", samples, records(log, ["notes.create"] * 60, "the host of the creates")[10:])
        with open(work + "/created.json", "w", encoding="utf-8") as c:
            json.dump(made[10:], c)
    elif mode == "found":   # --probes, after a stop and a start: each of the 50 found by its word, under its create's id
        f = connect()
        with open(work + "/created.json", encoding="utf-8") as c:
            made = json.load(c)
        for i, (word, note_id) in enumerate(made):
            out, why = untimed(f, i, "notes.find", find_args(word))
            if why:
                red("after the restart, the find of the word %s did not answer done: %s" % (word, why))
            try:
                ids = [x["note"]["note"] for x in out]
            except (TypeError, KeyError):
                red("after the restart, the find of the word %s holds no note ids: %s" % (word, canon(out)[:200]))
            if ids != [note_id]:
                red("after the restart, the find of the word %s gives the notes %s, not the one note %s its create answered" % (word, ids, note_id))
        print("%d timed notes.create found after a stop and a start, each under the id its create answered" % len(made))
    elif mode == "quiet":   # --probes: a host whose profile is off said no step
        log, host = rest
        with open(log, encoding="utf-8", errors="replace") as l:
            said = [x for x in l if x.startswith("host.steps:")]
        if said:
            red("the log of %s, whose profile is off, holds %d lines host.steps" % (host, len(said)))
    elif mode == "steps":   # --probes: the twelve steps, then whole and round_trip, of each group
        groups = [("notes.find", "cold", 30), ("notes.find", "warm", 300), ("notes.create", "warm", 50)]
        held = {}
        for verb, regime, n in groups:
            with open("%s/steps.%s.%s" % (work, verb, regime), encoding="utf-8") as s:
                held[verb, regime] = [json.loads(x) for x in s.read().split("\n") if x]
            if len(held[verb, regime]) != n:
                cannot("%s %s holds %d joined samples, not %d" % (verb, regime, len(held[verb, regime]), n))
        for verb, regime, n in groups:
            samples = held[verb, regime]
            summed = sum(x["whole"] for x in samples)
            if summed <= 0:
                cannot("the summed whole of %s %s is 0" % (verb, regime))
            for k, step in enumerate(STEPS):
                lengths = [x["steps"][k] for x in samples]
                p50, p95 = p50_p95(lengths)
                print("steps %s %s %s n=%d p50=%.3f p95=%.3f share=%.1f" % (verb, regime, step, n, p50 / 1000, p95 / 1000, sum(lengths) / summed * 100))
        for verb, regime, n in groups:
            samples = held[verb, regime]
            p50, p95 = p50_p95([x["whole"] for x in samples])
            print("steps %s %s whole n=%d p50=%.3f p95=%.3f" % (verb, regime, n, p50 / 1000, p95 / 1000))
            p50, p95 = p50_p95([x["round_trip"] for x in samples])
            print("steps %s %s round_trip n=%d p50=%.3f p95=%.3f" % (verb, regime, n, p50, p95))
    elif mode == "stats":   # p50 and p95 of a file of times, three decimals
        path, n = rest[0], int(rest[1])
        with open(path, encoding="utf-8") as t:
            times = [float(x) for x in t.read().split()]
        if len(times) != n:
            cannot("%s holds %d times, not %d" % (path, len(times), n))
        p50, p95 = p50_p95(times)
        print("p50 %.3f ms p95 %.3f ms" % (p50, p95))
    elif mode == "noise":   # |p50 of run 1 - p50 of run 2| / p50 of run 1 x 100, from the p50s as printed
        said = []
        for regime in ("cold", "warm"):
            a, b = [float("%.3f" % p50_p95([float(x) for x in open("%s/r%d.%s" % (work, run, regime)).read().split()])[0]) for run in (1, 2)]
            if a <= 0:
                cannot("the p50 of run 1 %s is 0" % regime)
            said.append("%s %.1f %%" % (regime, abs(a - b) / a * 100))
        print("noise " + " ".join(said))
    else:
        cannot("no client mode %s" % mode)

try:
    main()
except SystemExit:
    raise
except Exception as e:
    cannot("the client failed in %s: %s: %s" % (mode, type(e).__name__, str(e)[:200]))
PY
}

# host <name>: T is a folder of its own under $W for a host, its data folder $D/<name> reached by the link a.data
host() {
  T=$W/$1
  mkdir "$T" || cannot "the folder $T could not be made"
}
# fresh <name>: a fresh copy of the filled state (cp -a of its data folder and of its keys folder) for a host in $T
fresh() {
  host "$1"
  cp -a -- "$D/fill" "$D/$1" 2> "$T/cp.err" && cp -a -- "$W/fill/a.keys" "$T/a.keys" 2>> "$T/cp.err" \
    || cannot "a copy of the filled state could not be made for $1: $(first "$T/cp.err")"
  ln -s -- "$D/$1" "$T/a.data" || cannot "the data folder of $1 could not be linked"
}
# done_with <name>: its host stopped, its copy removed
done_with() {
  stop_a
  rm -rf -- "$D/$1" "$W/$1"
}
# start_host: start_a, with the step profile on under --probes
start_host() {
  if [ "$PROBES" = yes ]; then ONEIRON_STEP_PROFILE=1 start_a; else start_a; fi
}
# with_log <client mode and args>: under --probes, the host's run log follows them (its records are joined)
with_log() {
  if [ "$PROBES" = yes ]; then "$@" "$T/a.run.log"; else "$@"; fi
}

stopwatch() {
  [ -n "$M1_PROGRAM" ] && [ -x "$M1_PROGRAM" ] || cannot "no program: M1_PROGRAM names none that runs (${M1_PROGRAM:-unset})"
  local root=${STOPWATCH_DATA_ROOT:-${CARGO_TARGET_DIR:-/tmp}} fs said secs run k rc
  D=$(mktemp -d "$root/stopwatch-data.XXXXXX") || cannot "no data folder could be made under $root"
  W=$(mktemp -d /tmp/stopwatch.XXXXXX) || cannot "no folder could be made under /tmp"
  fs=$(stat -f -c %T -- "$D") || cannot "the file system of $D could not be read"

  # THE FILLED STATE and THE EXPECTED REPLIES, on one host
  host fill
  mkdir "$D/fill" && ln -s -- "$D/fill" "$T/a.data" || cannot "the data folder of the fill could not be made and linked"
  need_a || cannot "$WHY"
  need_pack notes || cannot "$WHY"
  secs=$(client fill) || { echo "$secs"; exit 6; }
  said=$(client expect); rc=$?
  [ "$rc" = 0 ] || { echo "$said"; exit "$rc"; }
  stop_a
  if [ "$PROBES" = yes ]; then client quiet "$T/a.run.log" "the host of the fill" || exit $?; fi
  echo "stopwatch fill: 2000 notes written in $secs s; the expected replies: $said"
  echo "stopwatch: vault 2000 notes, mix many one miss, cold $COLD warm $((3 * ROUNDS)), data on $fs"

  for run in 1 2; do
    for k in $(seq 1 "$COLD"); do
      fresh "r${run}c$k"
      start_host || cannot "a host did not start on a copy of the filled state (run $run, cold sample $k): $WHY"
      with_log client cold "$run" "$k" "${MIX[$(((k - 1) % 3))]}" || exit $?
      done_with "r${run}c$k"
    done
    said=$(client stats "$W/r$run.cold" "$COLD") || { echo "$said"; exit 6; }
    echo "stopwatch: run $run cold $said"
    fresh "r${run}w"
    start_host || cannot "a host did not start on a copy of the filled state (run $run, warm): $WHY"
    with_log client warm "$run" "$ROUNDS" || exit $?
    done_with "r${run}w"
    said=$(client stats "$W/r$run.warm" $((3 * ROUNDS))) || { echo "$said"; exit 6; }
    echo "stopwatch: run $run warm $said"
  done
  said=$(client noise) || { echo "$said"; exit 6; }
  echo "stopwatch: $said"
  echo "stopwatch: green: $((2 * (COLD + 3 * ROUNDS))) timed replies exact"
  [ "$PROBES" = yes ] || return 0

  # --probes: THE CREATES on a warm copy of their own, found again after a stop and a start; then the steps
  fresh creates
  start_host || cannot "a host did not start on a copy of the filled state (creates): $WHY"
  client creates "$T/a.run.log" || exit $?
  stop_a
  mv -- "$T/a.run.log" "$T/a.run.log.creates" || cannot "the run log of the creates could not be set aside"
  start_a || cannot "the host of the creates did not start again: $WHY"
  said=$(client found); rc=$?
  [ "$rc" = 0 ] || { echo "$said"; exit "$rc"; }
  client quiet "$T/a.run.log" "the host of the creates after its restart" || exit $?
  done_with creates
  echo "stopwatch probes: 10 notes.create not counted and 50 timed answered done; $said"
  client steps || exit $?
}

stopwatch
