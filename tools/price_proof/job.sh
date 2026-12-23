#!/usr/bin/env bash
# job.sh: the job that keeps the price proved. It stands apart from a row's checks, and it never holds a row back.
#
#   job.sh run    <clone> <branch> <state folder> <tell> [<its arguments> ...]
#   job.sh status <clone> <branch> <state folder>
#
# run: when quote.rs or this folder has changed on <branch> since the last judgement, judge the newest commit (check.py; about
# four minutes) and call `<tell> <its arguments> "<message>"` unless it is PROVED. With nothing new it ends at once, so a timer may call it
# every few minutes. What is not PROVED stays red: it is told again every day until a commit is PROVED, and NOT CHECKED
# (the check could not run) is tried again at the next call. There is no switch to silence it. A message that could not be
# told is told at the next call. Exit: check.py's own (0 proved, 3 steps moved, 1 not proved, 2 not checked); 4: not told.
#
# status: what was judged last, and whether that is what <branch> holds now. Exit 0 only when the present code is PROVED, or
# is being judged now; so a job that no longer runs shows as red here. Read it wherever the standing figures are read.
set -euo pipefail
do=$1 clone=$2 branch=$3; mkdir -p "$4"; state=$(cd "$4" && pwd); shift 4
paths=(core/core-gate-read/src/quote.rs tools/price_proof)
head=$(git -C "$clone" rev-parse --verify --quiet "$branch^{commit}") || { echo "price proof: NOT CHECKED: no branch $branch in the clone"; exit 2; }
key=$(git -C "$clone" ls-tree "$head" -- "${paths[@]}" | sha256sum | cut -d' ' -f1)
# judged: the key, the exit code, the commit, the time of the judgement, the time of the last telling (0: not told yet)
old_key=none code=2 commit=none at=0 told=0
[ ! -s "$state/judged" ] || read -r old_key code commit at told < "$state/judged"
word() { case $1 in 0) echo PROVED ;; 3) echo "STEPS MOVED" ;; 1) echo "NOT PROVED" ;; *) echo "NOT CHECKED" ;; esac; }
exec 9> "$state/lock"

if [ "$do" = status ]; then
  if ! flock -n 9; then echo "price proof: ${head:0:12} is being judged now"; exit 0; fi
  if [ "$key" != "$old_key" ]; then
    echo "price proof: RED: the code of ${head:0:12} was never judged (last judged: ${commit:0:12}). Does the job still run?"; exit 1
  fi
  echo "price proof: $(word "$code") at ${commit:0:12}, $(date -d "@$at" '+%F %H:%M'); the code is the same at ${head:0:12}"
  exit "$code"
fi
[ "$do" = run ] && [ $# -ge 1 ] || { sed -n '2,/^set/p' "$0" | sed '$d'; exit 2; }
flock -n 9 || exit 0

now=$(date +%s)
if [ "$key" != "$old_key" ] || [ "$code" = 2 ]; then
  tree=$(mktemp -d); trap 'rm -rf "$tree"' EXIT
  rm -rf "$state/last"; mkdir -p "$state/last"
  was=$code same=$([ "$key" = "$old_key" ] && echo yes || echo no) code=0
  { git -C "$clone" archive "$head" -- "${paths[@]}" | tar -xf - -C "$tree" &&
    python3 -I "$tree/tools/price_proof/check.py" --work "$state/verifier" --out "$state/last"; } > "$state/last/check.txt" 2>&1 || code=$?
  case $code in 0|1|3) ;; *) code=2 ;; esac
  commit=$head at=$now
  [ "$same" = yes ] && [ "$was" = "$code" ] || told=0
fi
if [ "$code" != 0 ] && [ $((now - told)) -ge 86400 ]; then
  case $code in
    3) what="the price is as it was, but the function compiles to other steps. Hand in the new ones: $state/last/<name>/Steps.lean goes to tools/price_proof/<name>/Steps.lean." ;;
    1) what="the statement no longer holds for quote.rs, or the function was built anew. Either a row repairs the proof, or it says that the price changed on purpose and changes Spec.lean with it." ;;
    2) what="the check could not run, so nothing is known about the price. It is tried again by itself." ;;
  esac
  if "$@" "price proof: $(word "$code") at ${commit:0:12}: $what Its words: $state/last/check.txt"; then told=$now; else code_told=4; fi
fi
echo "$key $code $commit $at $told" > "$state/judged.new"; mv "$state/judged.new" "$state/judged"
exit "${code_told:-$code}"
