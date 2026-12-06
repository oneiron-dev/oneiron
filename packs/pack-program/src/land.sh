# The landing of the pack program (verb program.land), run by the host's port program.process with `sh -c` in the
# folder of the repository on the machine. What land_row.sh of the lane does from outside: the handed-in branch is
# squashed onto the target branch in a worktree of its own, the scan for secrets, private paths and host names runs
# on the added lines and the message BEFORE any push, a hit stops the push, else the commit is pushed to the remote
# and the target branch of the repository moves to it. Nothing checks a commit message; no confirm is asked.
# In (the environment): LAND_WORK, LAND_BRANCH, LAND_HEAD, LAND_TARGET, LAND_REMOTE, and LAND_PRIVATE: a file of this
# machine's own patterns (host names, account names, private paths; one extended regular expression a line), never
# in a repository; empty: none.
# Out: the last line, one of
#   LAND landed <commit> | <the scan's line>
#   LAND stopped <hits> | <file (what), ...>
#   LAND handed-back <why> | <the files of the conflict>
#   LAND failed <why>
set -u
say() { printf 'LAND %s\n' "$*"; exit 0; }
wt=""
cleanup() { [ -n "$wt" ] && { git worktree remove --force "$wt" > /dev/null 2>&1; rm -rf "$wt"; git worktree prune > /dev/null 2>&1; }; }
g() { git -C "$wt" -c commit.gpgsign=false "$@"; }
git rev-parse --git-dir > /dev/null 2>&1 || say "failed $PWD is no git repository"
at=$(git rev-parse -q --verify "refs/heads/$LAND_BRANCH^{commit}") || say "handed-back the branch $LAND_BRANCH is not in the repository |"
head=$(git rev-parse -q --verify "$LAND_HEAD^{commit}") || say "handed-back the handed-in head $LAND_HEAD is not in the repository |"
[ "$at" = "$head" ] || say "handed-back the branch $LAND_BRANCH is at $at, not at the handed-in head $head |"
base=$(git rev-parse -q --verify "refs/heads/$LAND_TARGET^{commit}") || say "failed the target branch $LAND_TARGET is not in the repository"
wt=$(mktemp -d "${TMPDIR:-/tmp}/oneiron-land.XXXXXX") && rmdir "$wt" && git worktree add -q --detach "$wt" "$base" > /dev/null 2>&1 || say "failed no worktree for the merge"
if ! g merge --squash -q "$at" > /dev/null 2>&1; then
  files=$(g diff --name-only --diff-filter=U | tr '\n' ' ')
  g reset -q --hard > /dev/null 2>&1; cleanup
  say "handed-back the merge with $LAND_TARGET at $(git rev-parse --short "$base") conflicts | ${files% }"
fi
g diff --cached --quiet && { cleanup; say "handed-back the branch $LAND_BRANCH adds nothing to $LAND_TARGET |"; }
ident=""; git config user.email > /dev/null 2>&1 || ident="-c user.name=oneiron-landing -c user.email=landing@oneiron.invalid"
# shellcheck disable=SC2086
g $ident commit -q --no-verify -m "$LAND_WORK: landed" -m "From the branch $LAND_BRANCH at $head." > /dev/null 2>&1 || { cleanup; say "failed the squash commit failed"; }
tip=$(g rev-parse HEAD)

# THE SCAN, before any push: land_row.sh's text scan (key shapes, private paths, and this machine's own names), then
# gitleaks when the machine has it.
keys='BEGIN [A-Z ]*PRIVATE KEY|sk-[A-Za-z0-9]{20,}|ghp_[A-Za-z0-9]{20,}|xox[bap]-[A-Za-z0-9-]{10,}|AKIA[0-9A-Z]{16}|eyJ[A-Za-z0-9_-]{20,}\.'
paths='(^|[^A-Za-z0-9_.-])(/home/[a-z]|/Users/[A-Za-z])'
own=""; [ -n "${LAND_PRIVATE:-}" ] && [ -r "$LAND_PRIVATE" ] && own=$(grep -v -e '^#' -e '^$' "$LAND_PRIVATE" | paste -sd'|' -)
added=$(mktemp)
{ git diff "$base..$tip" --unified=0 --no-color | awk '/^\+\+\+ b\//{f=substr($0,7)} /^\+[^+]/{print f": "substr($0,2)}' | grep -v '^Cargo.lock: '
  git log --format='commit message %h: %B' "$base..$tip"; } > "$added"
hits=""; n=0
kind() {  # <pattern> <what>: each file of the added lines the pattern hits, named with what was found (never the text)
  [ -n "$1" ] || return 0
  for f in $(grep -i -E "$1" "$added" | sed 's/: .*//' | sort -u); do hits="${hits:+$hits, }$f ($2)"; n=$((n + 1)); done
}
kind "$keys" "a key shape"; kind "$paths" "a private path"; kind "$own" "a name or path of this machine's own list"
line="text scan"
if command -v gitleaks > /dev/null 2>&1; then
  rep=$(mktemp)
  gitleaks git --log-opts="$base..$tip" --redact --no-banner --exit-code 3 --report-format json --report-path "$rep" "$wt" > /dev/null 2>&1; lrc=$?
  case "$lrc" in
    0) ;;
    3) for f in $(grep -o '"File": *"[^"]*"' "$rep" | sed 's/.*"File": *"//; s/"$//' | sort -u); do hits="${hits:+$hits, }$f (gitleaks)"; n=$((n + 1)); done ;;
    *) rm -f "$rep" "$added"; cleanup; say "failed gitleaks did not finish (exit $lrc); nothing was pushed" ;;
  esac
  rm -f "$rep"; line="text scan and gitleaks"
else line="text scan (no gitleaks on this machine)"; fi
rm -f "$added"
[ "$n" -eq 0 ] || { cleanup; say "stopped $n | $hits"; }

# THE PUSH, then the target branch of the repository moves to the commit (a fast-forward in the worktree that has it
# out, else the ref itself)
git push -q "$LAND_REMOTE" "$tip:refs/heads/$LAND_TARGET" > /dev/null 2>&1 || { cleanup; say "failed the push of $tip to $LAND_REMOTE was refused; the scan had 0 hits"; }
out=$(git worktree list --porcelain | awk -v b="refs/heads/$LAND_TARGET" '/^worktree /{w=substr($0,10)} $0=="branch "b{print w}')
cleanup
if [ -n "$out" ]; then git -C "$out" merge -q --ff-only "$tip" > /dev/null 2>&1 || git update-ref "refs/heads/$LAND_TARGET" "$tip" "$base"
else git update-ref "refs/heads/$LAND_TARGET" "$tip" "$base"; fi || say "failed $LAND_TARGET moved during the landing; the remote holds $tip"
say "landed $tip | ran before the push: $line, 0 hits"
