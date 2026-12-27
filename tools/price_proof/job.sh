#!/usr/bin/env bash
# job.sh: the job that keeps the price, money lines and policy matches proved. It stands apart from a row's checks, and it never holds a row back.
#
#   job.sh run    <clone> <branch> <state folder> <tell> [<its arguments> ...]
#   job.sh status <clone> <branch> <state folder>
#
# run: when a file of `paths` (the sources that are copied, and this folder with the patches of the fork) has changed on <branch>
# since the last judgement, judge the newest commit (check.py) and call `<tell> <its arguments> "<message>"` unless it is
# PROVED. When the verifier itself has changed (a pin, a patch, the check), its planted faults are run as well: a verifier that has
# begun to say yes to everything shows only there. With nothing new it ends at once, so a timer may call it every few
# minutes. What is not PROVED stays red: it is told again every day until a commit is PROVED, and NOT CHECKED (the check could
# not run, or a fault was not run) is tried again at the next call. There is no switch to silence it. A message that could not be
# told is told at the next call. Exit: check.py's own (0 proved, 3 steps moved, 1 not proved, 2 not checked); 5: a planted
# fault was proved, so no word of this verifier counts; 4: not told.
#
# status: what was judged last, and whether that is what <branch> holds now. Exit 0 only when the present code is PROVED, or
# is being judged now; so a job that no longer runs shows as red here. Read it wherever the standing figures are read.
set -euo pipefail
do=$1 clone=$2 branch=$3; mkdir -p "$4"; state=$(cd "$4" && pwd); shift 4
head=$(git -C "$clone" rev-parse --verify --quiet "$branch^{commit}") || { echo "price proof: NOT CHECKED: no branch $branch in the clone"; exit 2; }
listed=$(git -C "$clone" show "$head:tools/price_proof/paths") || { echo "price proof: NOT CHECKED: ${head:0:12} holds no tools/price_proof/paths"; exit 2; }
mapfile -t paths <<< "$listed"
key_of() { git -C "$clone" ls-tree "$head" -- "$@" | sha256sum | cut -d' ' -f1; }
key=$(key_of "${paths[@]}")
verifier_key=$(key_of tools/price_proof/{pins.sh,fork,setup.sh,box.sh,check.py})
# judged: the key, the exit code, the commit, the time of the judgement, the time of the last telling (0: not told yet)
old_key=none code=2 commit=none at=0 told=0
[ ! -s "$state/judged" ] || read -r old_key code commit at told < "$state/judged"
word() { case $1 in 0) echo PROVED ;; 3) echo "STEPS MOVED" ;; 1) echo "NOT PROVED" ;; 5) echo "THE VERIFIER IS WRONG" ;; *) echo "NOT CHECKED" ;; esac; }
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
  check() { python3 -I "$tree/tools/price_proof/check.py" --work "$state/verifier" "$@"; }
  if git -C "$clone" archive "$head" -- "${paths[@]}" | tar -xf - -C "$tree"; then
    if [ "$(cat "$state/faults-refused" 2>/dev/null)" != "$verifier_key" ]; then
      check --faults --out "$state/last/faults" > "$state/last/faults.txt" 2>&1 || code=$?
      case $code in 0) echo "$verifier_key" > "$state/faults-refused" ;; 1) code=5 ;; *) code=2 ;; esac
    fi
    [ "$code" != 0 ] || check --out "$state/last" > "$state/last/check.txt" 2>&1 || code=$?
  else
    code=2
  fi
  case $code in 0|1|3|5) ;; *) code=2 ;; esac
  commit=$head at=$now
  [ "$same" = yes ] && [ "$was" = "$code" ] || told=0
fi
if [ "$code" != 0 ] && [ $((now - told)) -ge 86400 ]; then
  words=$state/last/check.txt; [ -s "$words" ] || words=$state/last/faults.txt
  case $code in
    3) what="the statements hold as they did, but a function compiles to other steps. Hand in the new ones: $state/last/<name>/Steps.lean goes to tools/price_proof/<name>/Steps.lean." ;;
    1) what="a statement no longer holds for the price, money lines or policy matches, or a function was built anew. Either a row repairs the proof, or it says that the answer changed on purpose and changes Spec.lean with it." ;;
    5) what="a planted fault was PROVED: the fork of Anneal says yes to wrong code, so no word of it counts until a row repairs tools/price_proof/fork." ;;
    2) what="the check could not run, so nothing is known about the code. It is tried again by itself." ;;
  esac
  if "$@" "price proof: $(word "$code") at ${commit:0:12}: $what Its words: $words"; then told=$now; else code_told=4; fi
fi
echo "$key $code $commit $at $told" > "$state/judged.new"; mv "$state/judged.new" "$state/judged"
exit "${code_told:-$code}"
