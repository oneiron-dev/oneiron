#!/usr/bin/env bash
# The receipt probe owns both local hosts and the disposable repositories.
set -euo pipefail
export PATH=/usr/bin:/bin LANG=C.UTF-8 LC_ALL=C.UTF-8
umask 077

row=m3-house-06-independent-referee
probe=bind-landing-receipt-to-the-required-test
file=tools/m2/team4_receipt_bound_to_required_test.sh

lacks() {
    printf 'house 06 referee LACKS %s %s\n' "$1" "$2"
    exit 2
}

program=${M1_PROGRAM-}
[[ $# == 0 && $program == /* && -f $program && -x $program ]] || lacks unrun M1_PROGRAM
[[ -f $file ]] || lacks missing "$probe"
[[ -r $file ]] || lacks unrun "$probe"
[[ -f tools/m1/lib.sh && -r tools/m1/lib.sh ]] || lacks unrun "$row"
# The program is told here, once for the run: the probe's own standard error must stay empty.
. tools/m1/trees_program.sh
trees_program M1_PROGRAM oneiron

work=$(mktemp -d /tmp/referee.XXXXXXXX) || lacks unrun "$row"
trap 'rm -rf -- "$work"' EXIT
home=$work/home
mkdir "$home" || lacks unrun "$row"
out=$work/out
err=$work/err

# Bound the probe and its hosts, leaving time for cleanup within the minute.
status=0
env -i PATH="$PATH" LANG="$LANG" LC_ALL="$LC_ALL" HOME="$home" TMPDIR="$home" \
    M1_PROGRAM="$program" TREES_PROGRAM_KNOWN="$TREES_PROGRAM_KNOWN" M1_CONFIG=/dev/null \
    GIT_CONFIG_NOSYSTEM=1 GIT_ALLOW_PROTOCOL=file \
    timeout -k 3s 55s /bin/bash "$file" </dev/null >"$out" 2>"$err" || status=$?
case $status in
    0) ;;
    124|125|126|127|137) lacks unrun "$probe" ;;
    *) lacks failed "$probe" ;;
esac

if grep -aEqw 'TALK-N10|JOINT|OUTSIDE|disclosure' "$out" "$err"; then
    lacks disclosure "$probe"
fi
if [[ -s $err ]] || grep -aEiqw 'red|skip(s|ped|ping)?|UNRUN|not measured|LACKS|REAL RUN OWED|CARRIER' "$out"; then
    lacks failed "$probe"
fi
tail -n 1 "$out" | grep -a '^case 2 required: green (' >/dev/null || lacks 'wrong end' "$probe"
grep -aq '^case 1 other: green (' "$out" || lacks 'lost evidence' "$probe"
printf 'house 06 referee green\n'
