#!/usr/bin/env bash
# Check the three tiers through the dispatch probe, using only the supplied program.
set -euo pipefail
export PATH=/usr/bin:/bin LC_ALL=C.UTF-8
umask 077

lacks() {
    printf 'house 01 tiers LACKS %s %s\n' "$1" "$2"
    exit 2
}

program=${M1_PROGRAM-}
[[ $# == 0 && -f $program && -x $program ]] || lacks unrun M1_PROGRAM

row=m3-house-01-three-tiers
probe=m3-dispatch-many-by-a-seat
root=$(CDPATH= cd -- "$(dirname -- "$0")/../../.." && pwd) || lacks unrun "$row"
file=$root/tools/m3/dispatch_many.sh
[[ -f $root/tools/m1/lib.sh ]] || lacks unrun "$row"
[[ -f $file ]] || lacks missing "$probe"

home=$(mktemp -d /tmp/tiers.XXXXXXXX) || lacks unrun "$row"
trap 'rm -rf -- "$home"' EXIT
out=$home/out
err=$home/err
env -i PATH="$PATH" LC_ALL="$LC_ALL" LANG="$LC_ALL" HOME="$home" TMPDIR="$home" \
    M1_PROGRAM="$program" M1_CONFIG=/dev/null GIT_CONFIG_NOSYSTEM=1 GIT_ALLOW_PROTOCOL=file \
    /bin/bash "$file" </dev/null >"$out" 2>"$err" || lacks failed "$probe"

# A passing probe also writes progress to stderr. Only stdout can supply evidence.
if grep -aEqw 'red|skip|UNRUN|not measured|LACKS|REAL RUN OWED|CARRIER' "$out" "$err"; then
    lacks failed "$probe"
fi
tail -n 1 "$out" | grep -a '^dispatch many: green (' >/dev/null || lacks 'wrong end' "$probe"
for evidence in 'refused: green (' 'hand-in: green ('; do
    grep -aFq "$evidence" "$out" || lacks 'lost evidence' "$probe"
done
printf 'house 01 tiers green\n'
