#!/usr/bin/env bash
# stopwatch.sh: THE ENGINE'S STOPWATCH, first cut (row stopwatch-notes-find-cold-and-warm; the plan's D3 and D5). It times
# notes.find end to end on a pinned vault, cold and warm, and checks every timed reply exactly.
#   M1_PROGRAM=<oneiron> [STOPWATCH_DATA_ROOT=<folder>] bash tools/stopwatch.sh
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
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/.." && pwd)
# shellcheck source=m1/lib.sh
. "$ROOT/tools/m1/lib.sh"
exec < /dev/null
unset ONEIRON_AS ONEIRON_TURN_TRACE M1_MODEL_SERVER
M1_HOST_B=""   # one machine: the stopwatch times the host that answers on it
M1_PROGRAM=${M1_PROGRAM:-}
case "$M1_PROGRAM" in "" | /*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
COLD=15        # cold samples a run
ROUNDS=50      # warm rounds a run, three timed finds each
MIX=(many one miss)
W=""; D=""; T=""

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
# the client of tools/m2/find_flat.sh). Modes: fill, expect, cold <run> <sample> <find>, warm <run>, stats <file> <n>, noise.
# Its own line on failure: "stopwatch red: ..." with exit 1, or "stopwatch cannot measure: ..." with exit 6.
client() {
  python3 -I - "$1" "$W" "$M1_NOTE" "$M1_FIND" "$T/a.keys/door" "${PLACE:-null}" "${@:2}" << 'PY'
import json, random, socket, statistics, sys, time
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
        run, sample, name = rest
        want = expected()[name]; request = line(1, "notes.find", find_args(mix()[name]))
        f = connect()
        ms, back = timed(f, request)
        why = differs(back, want)
        if why:
            red("run %s cold sample %s find %s: %s" % (run, sample, name, why))
        with open("%s/r%s.cold" % (work, run), "a", encoding="utf-8") as t:
            t.write("%.6f\n" % ms)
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
  echo "stopwatch fill: 2000 notes written in $secs s; the expected replies: $said"
  echo "stopwatch: vault 2000 notes, mix many one miss, cold $COLD warm $((3 * ROUNDS)), data on $fs"

  for run in 1 2; do
    for k in $(seq 1 "$COLD"); do
      fresh "r${run}c$k"
      start_a || cannot "a host did not start on a copy of the filled state (run $run, cold sample $k): $WHY"
      client cold "$run" "$k" "${MIX[$(((k - 1) % 3))]}" || exit $?
      done_with "r${run}c$k"
    done
    said=$(client stats "$W/r$run.cold" "$COLD") || { echo "$said"; exit 6; }
    echo "stopwatch: run $run cold $said"
    fresh "r${run}w"
    start_a || cannot "a host did not start on a copy of the filled state (run $run, warm): $WHY"
    client warm "$run" "$ROUNDS" || exit $?
    done_with "r${run}w"
    said=$(client stats "$W/r$run.warm" $((3 * ROUNDS))) || { echo "$said"; exit 6; }
    echo "stopwatch: run $run warm $said"
  done
  said=$(client noise) || { echo "$said"; exit 6; }
  echo "stopwatch: $said"
  echo "stopwatch: green: $((2 * (COLD + 3 * ROUNDS))) timed replies exact"
}

stopwatch
