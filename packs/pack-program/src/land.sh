# The landing of the pack program (verb program.land), run by the host's port program.process with `sh -c` in the
# folder of the repository on the machine. What land_row.sh of the lane does from outside: the handed-in branch is
# squashed onto the target branch in a worktree of its own, the scan for secrets, private paths and host names runs
# on the added lines and the message BEFORE any push, a hit stops the push, else the commit is pushed to the remote
# and the target branch of the repository moves to it. Nothing checks a commit message; no confirm is asked.
# THE TURN (row land-one-at-a-time): landings into one repository and target branch take turns, in order of arrival.
# Each draws a number in the repository's own git folder (oneiron-land/<target>/) and holds a lock on its number's file
# for as long as it lives; it waits until every earlier number's lock is free (LAND_TURN_SECS, 900 s by default; then
# failed by name, holding nothing). The locks are the kernel's (flock): a landing that is killed frees its turn. When
# its turn comes the target is fetched from the remote and the branch is squashed onto the target AS IT STANDS THEN.
# A push still refused because the remote moved from outside: fetch, merge, scan and push again, at most 3 times.
# THE MERGED TREE (TEAM2-12): before each push, the done command of the receipt the landing took runs in the merged
# tree, with that run's environment pairs, and passes as a run passes: exit 0 with the expected lines printed last.
# A merged tree that fails it is handed back, its exit and last line named; nothing is pushed. Two heads that each
# passed alone can fail together: the second landing tests the target as the first left it.
# THE FENCE (row program-run-fenced): when the receipt taken ran behind a fence (LAND_FENCE, its name), the done command
# runs on the merged tree behind it too, through the host's sandbox runner (ONEIRON_PROGRAM sandbox-run --sh), and the
# record says "passed on the merged tree behind <fence>". The Owner's own receipt names none: his command runs as his.
# THE OWNER'S SCAN (row inside-landing-scans-before-publish): before each push, after the scan above, the command the
# Owner set as the Setting program.land.scan (LAND_SCAN_CMD; empty: none set) runs with `sh -c` in the merged tree,
# its arguments the merged tree ($1) and the range of the new commits ($2, <base>..<tip>; also LAND_SCAN_TREE and
# LAND_SCAN_RANGE). Exit 0: the landing goes on, and the scan's last line goes into the landed record ("scan: <line>").
# Any other exit is a hit: nothing is pushed, the row stays handed in, refused by name (land.scan_hit), and the record
# names each hit the scan printed as <file>:<line> at the start of a line (a file of the merged tree or of the range),
# never the rest of that line. No scan set: the landing lands as before and the record says "scan: not set".
# THE BUILD AND THE GUARD OF THE MERGED TREE (TEAM3-07, row t3-07-08-inside-landing-parity): before each push, after the
# done command, the merged tree is built as land_row.sh's gate builds it: every cargo workspace in it (each tracked
# Cargo.toml with a [workspace] table) with `cargo build --workspace --all-targets`, in the done command's environment
# pairs (its PATH finds cargo, its CARGO_TARGET_DIR keeps the build); then the guard the Owner set as the Setting
# program.land.guard (LAND_GUARD_CMD; empty: none set) runs with `sh -c` in the merged tree, in the same pairs, its
# arguments the merged tree ($1) and the range of the new commits ($2). A workspace that does not build (or a cargo that
# is not found to build it) is refused by name, land.build_red, a guard that exits other than 0 by land.guard_red: the
# landing is handed back with the compiler's or the guard's own last lines, and nothing is pushed. Both green: the record
# says what was built ("build: cargo build --workspace --all-targets of <manifests>, passed"; no workspace: "build: no
# cargo workspace") and the guard's last line ("guard: <line>"; none set: "guard: not set").
# THE STEPS AFTER THE PUBLISH (row m3-landing-after-and-grade): once the commit is pushed the landing lets go of its
# turn; once the target moved it runs the after command and then the grade command the Owner set as the Settings
# program.land.after and program.land.grade (LAND_AFTER_CMD, LAND_GRADE_CMD; empty: none set), each with `sh -c` in the
# repository's folder, its argument the published commit ($1; also LAND_COMMIT). The last line each printed goes into
# the landed record ("after: <line>", "grade: <line>"; none set: "after: not set", "grade: not set"). An exit other
# than 0 does not unpublish: the landing stands landed and names it (land.after_failed, land.grade_red).
# THE STEP AFTER THE LANDING (TEAM2-13): what the caller of program.land does once its landing has landed (the row's
# finish, the table's copy outside) is not lost when that caller is gone. A caller may leave it, while this landing
# runs, as a bash program in the repository's git folder: oneiron-land/after/<the work id in hex>. It is run once the
# commit is pushed and the turn let go, BEFORE the repository's own target moves and before this program says landed
# (row landing-exports-while-a-caller-waits: whoever sees the target moved or reads the landing landed reads what that
# step did, its copy of the table among it), with LAND_COMMIT (the landed commit) and LAND_SCAN (the scan's line said
# below, but for what the repository's own target did) beside the inputs; its output is its own
# (nothing of it is said here) and its exit does not change the landing, which stands pushed. Every end of the landing
# takes the file away (and the lock <file>.caller beside it, its caller's: tools/m2/lane.sh), run or not.
# THE CUT AND THE START (row m3-landing-survives-restart): a landing whose host stops is ended with the host's whole
# group (TERM; in its confinement it may die by KILL with no word). Its number stays in the turn, the step its caller
# left stays, and so does what it was pushing. The host sends the same landing again at its start (the operation is
# safe to repeat): this program then takes back the number its cut self held, and its worktree goes (no half merge
# stays); a landing behind a number whose lock is free while its file still names a work waits LAND_RESUME_SECS (10 s
# by default, from when it found it so) for it to be taken back, then goes on as before. A commit it was pushing is
# looked for on the remote first: when the remote's target holds it, nothing is merged or pushed again, and the
# landing goes on after its publish (the target moved, the after, the grade, the caller's step) and says landed with
# that commit. A push the remote does not hold is made anew, once.
# In (the environment): LAND_WORK, LAND_BRANCH, LAND_HEAD, LAND_TARGET, LAND_REMOTE, and LAND_PRIVATE: a file of this
# machine's own patterns (host names, account names, private paths; one extended regular expression a line), never
# in a repository; empty: none. LAND_CHECK, the done command (one line for `sh -c`), LAND_EXPECT, its expected
# output, and LAND_CHECK_ENV, its environment pairs as shell words ('NAME=value' each); LAND_FENCE, the fence its
# receipt ran behind (empty: none), with ONEIRON_PROGRAM, the host's program; LAND_ADMIT, the set the Owner admitted
# beyond the fence for that run (empty: none). LAND_SCAN_CMD, the Owner's scan;
# LAND_GUARD_CMD, his guard; LAND_AFTER_CMD and LAND_GRADE_CMD, his after and grade.
# Out: the last line, one of
#   LAND landed <commit> | <the scan's line> | after: <line> | grade: <line> | <land.after_failed: ...; land.grade_red: ...>
#   LAND build-red <why> | <the compiler's lines, a tab between two>
#   LAND guard-red <why> | <the guard's last lines, a tab between two>
#   LAND stopped <hits> | <file (what), ...>
#   LAND scan-hit <why> | <file>:<line>, ...
#   LAND handed-back <why> | <the files of the conflict, a tab between two>
#   LAND failed <why>
set -u
wt=""; mine=""; after=""; pub=""; cut=""
cleanup() { [ -n "$wt" ] && { git worktree remove --force "$wt" > /dev/null 2>&1; rm -rf "$wt"; git worktree prune > /dev/null 2>&1; }; wt=""; }
release() {
  cleanup
  if [ -n "$cut" ]; then
    # THE CUT: the number stays in the turn for the same landing sent again; the caller's step and what was being
    # pushed stay with it
    mine=""; return
  fi
  [ -n "$mine" ] && rm -f "$mine"; mine=""; [ -n "$after" ] && rm -f "$after" "$after.caller"; after=""
  [ -n "$pub" ] && rm -f "$pub"; pub=""
}
trap release EXIT
trap 'cut=1; exit 143' TERM INT HUP
say() { printf 'LAND %s\n' "$*"; exit 0; }
g() { git -C "$wt" -c commit.gpgsign=false "$@"; }
git rev-parse --git-dir > /dev/null 2>&1 || say "failed $PWD is no git repository"
at=$(git rev-parse -q --verify "refs/heads/$LAND_BRANCH^{commit}") || say "handed-back the branch $LAND_BRANCH is not in the repository |"
head=$(git rev-parse -q --verify "$LAND_HEAD^{commit}") || say "handed-back the handed-in head $LAND_HEAD is not in the repository |"
[ "$at" = "$head" ] || say "handed-back the branch $LAND_BRANCH is at $at, not at the handed-in head $head |"
command -v flock > /dev/null 2>&1 || say "failed this machine has no flock (util-linux): the landing takes no turn without it"

# THE TURN: a number drawn under a short lock, its own file locked before that lock is let go, then each earlier
# number's file waited for. A file whose lock is free is a landing that ended (or was killed): its worktree goes. One
# its host's stop cut is sent again and takes its number back: it keeps its place (THE CUT AND THE START, at the top).
common=$(cd "$(git rev-parse --git-common-dir)" && pwd) || say "failed the git folder of $PWD is not found"
q="$common/oneiron-land/$(printf '%s' "$LAND_TARGET" | od -An -tx1 | tr -d ' \n')"
published="$q/published-$(printf '%s' "$LAND_WORK" | od -An -tx1 | tr -d ' \n')"
mkdir -p "$q" || say "failed no folder for the turn in $q"
secs=${LAND_TURN_SECS:-900}; until=$(( $(date +%s) + secs )); resume=${LAND_RESUME_SECS:-10}
remote=$LAND_REMOTE; [ -d "$remote" ] && remote=$(cd "$remote" && pwd)
resumed=""
# A shared probe rules out a live (exclusive) owner, not other waiters. Open read-only so an owner
# finishing between the listing and the probe cannot leave us recreating its number.
observe() { flock -s "$@" 7 2> /dev/null 7< "$q/$f"; }
remaining() { left=$(( until - $(date +%s) )); [ "$left" -gt 0 ] || left=0; }
lock_draw() {
  remaining
  flock -w "$left" 8 || say "failed no number was drawn for the turn in $secs s"
}
take_turn() {
  exec 8>> "$q/draw"
  lock_draw
  n=""
  for f in $(ls "$q" | grep -E '^[0-9]+$' | sort -n); do
    grep -qxF "work $LAND_WORK" "$q/$f" 2> /dev/null || continue
    # Draw excludes both another claim and expiry. Wait out observers on this number, never draw a later one.
    observe -n && [ -f "$q/$f" ] || say "failed the turn's number $f was held by another landing"
    exec 9>> "$q/$f"
    remaining
    flock -w "$left" 9 || say "failed the turn's number $f was held by another landing"
    old=$(sed -n 's/^worktree //p' "$q/$f" | head -1)
    [ -n "$old" ] && { git worktree remove --force "$old" > /dev/null 2>&1; rm -rf "$old"; git worktree prune > /dev/null 2>&1; }
    # The previous owner may have published while we waited for either lock.
    resume_published
    if [ -n "$tip" ]; then rm -f "$q/$f"; exec 9>&-; continue; fi
    n=$f; break
  done
  # Only the owner may discard the caller's step or the record of a push, including on exit.
  after="$(cd "$common" && pwd -P)/oneiron-land/after/$(printf '%s' "$LAND_WORK" | od -An -tx1 | tr -d ' \n')"
  pub=$published
  # With no matching slot, draw alone protects the claim.
  [ -n "$n" ] || resume_published
  if [ -n "$tip" ]; then exec 8>&-; return; fi
  [ ! -f "$pub" ] || rm -f "$pub"
  if [ -n "$n" ]; then
    mine="$q/$n"
    : > "$mine"; resumed="; sent again after its host's stop, it took back its place $n in the turn"
  else
    n=$(( $(cat "$q/next" 2> /dev/null || echo 0) + 1 )); echo "$n" > "$q/next"
    mine="$q/$n"; exec 9> "$mine"; flock -n 9 || say "failed the turn's number $n was held by another landing"
  fi
  printf 'work %s\n' "$LAND_WORK" >&9
  flock -u 8
  for f in $(ls "$q" | grep -E '^[0-9]+$' | sort -n); do
    [ "$f" -lt "$n" ] || break
    seen=""
    while [ -f "$q/$f" ]; do
      # Check and expire under the same lock as reclaim. Never wait for a live owner with draw held.
      lock_draw
      if ! observe -n; then
        flock -u 8
        seen=""
        remaining
        observe -w "$left" && continue
        [ -f "$q/$f" ] || break
        who=$(sed -n 's/^work //p' "$q/$f" 2> /dev/null | head -1)
        say "failed no turn in $secs s: the landing ${who:-of number $f} held the turn on $LAND_TARGET; nothing was merged or pushed"
      fi
      # free, and still naming its work: killed, or cut by its host's stop and to be sent again (THE CUT AND THE START)
      now=$(date +%s); [ -n "$seen" ] || seen=$now
      if grep -q '^work ' "$q/$f" 2> /dev/null && [ $(( now - seen )) -lt "$resume" ] && [ "$now" -lt "$until" ]; then
        flock -u 8
        sleep 0.2
        continue
      fi
      old=$(sed -n 's/^worktree //p' "$q/$f" 2> /dev/null | head -1)
      [ -n "$old" ] && { git worktree remove --force "$old" > /dev/null 2>&1; rm -rf "$old"; }
      rm -f "$q/$f"
      flock -u 8
      break
    done
  done
  exec 8>&-
  git worktree prune > /dev/null 2>&1
}
# on_remote <commit>: the remote's target holds the commit (read into a ref of this landing's own, then let go)
on_remote() {
  ref="refs/oneiron-land/seen/$(printf '%s' "$LAND_WORK" | od -An -tx1 | tr -d ' \n')"
  git fetch -q "$remote" "+refs/heads/$LAND_TARGET:$ref" > /dev/null 2>&1 || return 1
  git merge-base --is-ancestor "$1" "$ref" > /dev/null 2>&1; rc=$?
  git update-ref -d "$ref" > /dev/null 2>&1; return $rc
}
# WHAT A CUT LANDING PUSHED: its commit, head and scan line, written before each push; the remote's target holds it:
# published, and nothing is merged or pushed again
resume_published() {
  [ -z "$tip" ] && [ -f "$published" ] || return 0
  ptip=$(sed -n 's/^tip //p' "$published" | head -1); phead=$(sed -n 's/^head //p' "$published" | head -1)
  if [ -n "$ptip" ] && [ "$phead" = "$head" ] && on_remote "$ptip"; then
    tip=$ptip; pre=$(sed -n 's/^scan //p' "$published" | head -1); [ -n "$pre" ] || pre="ran before the push"
    resumed="; sent again after its host's stop, it found $(git rev-parse --short "$tip") published on $LAND_TARGET: nothing was merged or pushed again"
  fi
}
tip=""; pre=""
take_turn

# THE TARGET AS IT STANDS NOW: the remote's, fetched into a worktree of the landing's own; the repository's own target
# when it is ahead of the remote (its commits go with the push) or the remote has none
local_at=$(git rev-parse -q --verify "refs/heads/$LAND_TARGET^{commit}")
[ -n "$tip" ] || {
wt=$(mktemp -d "${TMPDIR:-/tmp}/oneiron-land.XXXXXX") && rmdir "$wt" && git worktree add -q --detach "$wt" "$at" > /dev/null 2>&1 || { wt=""; say "failed no worktree for the merge"; }
printf 'worktree %s\n' "$wt" >&9
fetched() { g fetch -q "$remote" "refs/heads/$LAND_TARGET" > /dev/null 2>&1 && g rev-parse -q --verify "FETCH_HEAD^{commit}"; }
over() {  # over <fetched>: the base a merge is made on
  if [ -z "$1" ]; then echo "$local_at"
  elif [ -n "$local_at" ] && git merge-base --is-ancestor "$1" "$local_at" 2> /dev/null; then echo "$local_at"
  else echo "$1"; fi
}
base=$(over "$(fetched)")
[ -n "$base" ] || say "failed the target branch $LAND_TARGET is not in the repository nor on $LAND_REMOTE"
}

ident=""; git config user.email > /dev/null 2>&1 || ident="-c user.name=oneiron-landing -c user.email=landing@oneiron.invalid"
keys='BEGIN [A-Z ]*PRIVATE KEY|sk-[A-Za-z0-9]{20,}|ghp_[A-Za-z0-9]{20,}|xox[bap]-[A-Za-z0-9-]{10,}|AKIA[0-9A-Z]{16}|eyJ[A-Za-z0-9_-]{20,}\.'
paths='(^|[^A-Za-z0-9_.-])(/home/[a-z]|/Users/[A-Za-z])'
# THE NAMES LIST (row m3-inside-scan-stops-host-names): each line of LAND_PRIVATE is matched as a WHOLE WORD (not inside
# a longer word), in any case, in the added lines and the commit messages; a removed line is not scanned. The record
# says whether a list was scanned: "names list of <n> line(s)", or that none was (none given, or the one given not read).
own=""; names="no names list given: no names scanned"
if [ -n "${LAND_PRIVATE:-}" ]; then
  if [ -r "$LAND_PRIVATE" ] && n=$(grep -c -v -e '^#' -e '^$' "$LAND_PRIVATE") && [ "$n" -gt 0 ]; then
    own="(^|[^A-Za-z0-9_])($(grep -v -e '^#' -e '^$' "$LAND_PRIVATE" | paste -sd'|' -))([^A-Za-z0-9_]|\$)"; names="names list of $n line(s)"
  else names="the names list given was not read or holds no name: no names scanned"; fi
fi

# merge_and_scan: the squash of the branch onto $base, then THE SCAN before any push (land_row.sh's text scan: key
# shapes, private paths, and this machine's own names; then gitleaks when the machine has it). Sets tip and line.
merge_and_scan() {
  g reset -q --hard "$base" > /dev/null 2>&1 || say "failed the worktree of the merge could not stand at $base"
  g clean -fdq > /dev/null 2>&1  # what a done command left untracked on an earlier try
  # the merge takes the fallback identity too (a service account has none); only a merge that leaves unmerged files is a
  # conflict, handed back with them, each whole (a tab between two: a file name may hold a space)
  # shellcheck disable=SC2086
  if ! merged=$(g $ident merge --squash -q "$at" 2>&1); then
    files=$(g -c core.quotePath=false diff --name-only --diff-filter=U | tr '\n' '\t')
    g reset -q --hard > /dev/null 2>&1
    [ -n "$files" ] || say "failed the merge with $LAND_TARGET at $(git rev-parse --short "$base") could not be made: $(printf '%s' "$merged" | head -c 300 | tr '\n\t' '  ')"
    say "handed-back the merge with $LAND_TARGET at $(git rev-parse --short "$base") conflicts | ${files%"$(printf '\t')"}"
  fi
  g diff --cached --quiet && say "handed-back the branch $LAND_BRANCH adds nothing to $LAND_TARGET |"
  # shellcheck disable=SC2086
  g $ident commit -q --no-verify -m "$LAND_WORK: landed" -m "From the branch $LAND_BRANCH at $head." > /dev/null 2>&1 || say "failed the squash commit failed"
  tip=$(g rev-parse HEAD)
  added=$(mktemp)
  { git diff "$base..$tip" --unified=0 --no-color | awk '/^\+\+\+ b\//{f=substr($0,7)} /^\+[^+]/{print f": "substr($0,2)}' | grep -v '^Cargo.lock: '
    git log --format='commit message %h: %B' "$base..$tip"
    # the hand-in's own commit messages too (row m3-inside-scan-stops-host-names), as the outside landing scans them
    git log --format='commit message %h: %B' "$base..$at"; } > "$added"
  hits=""; nhits=0
  kind "$keys" "a key shape"; kind "$paths" "a private path"; kind "$own" "a name or path of this machine's own list"
  line="text scan ($names)"
  if command -v gitleaks > /dev/null 2>&1; then
    rep=$(mktemp)
    gitleaks git --log-opts="$base..$tip" --redact --no-banner --exit-code 3 --report-format json --report-path "$rep" "$wt" > /dev/null 2>&1; lrc=$?
    case "$lrc" in
      0) ;;
      3) for f in $(grep -o '"File": *"[^"]*"' "$rep" | sed 's/.*"File": *"//; s/"$//' | sort -u); do hits="${hits:+$hits, }$f (gitleaks)"; nhits=$((nhits + 1)); done ;;
      *) rm -f "$rep" "$added"; say "failed gitleaks did not finish (exit $lrc); nothing was pushed" ;;
    esac
    rm -f "$rep"; line="text scan ($names) and gitleaks"
  else line="text scan ($names; no gitleaks on this machine)"; fi
  rm -f "$added"
  [ "$nhits" -eq 0 ] || say "stopped $nhits | $hits"
}
kind() {  # <pattern> <what>: each file of the added lines the pattern hits, named with what was found (never the text)
  [ -n "$1" ] || return 0
  # one hit a line, whole: a commit message's "commit message <h>" (or a file name with a blank) is one name
  local found IFS='
'
  found=$(grep -i -E "$1" "$added" | sed 's/: .*//' | sort -u)
  for f in $found; do hits="${hits:+$hits, }$f ($2)"; nhits=$((nhits + 1)); done
}

# owner_scan: THE OWNER'S SCAN on the merged tree at $tip (the comment at the top). Sets oscan, the record's words.
owner_scan() {
  if [ -z "${LAND_SCAN_CMD:-}" ]; then oscan="scan: not set"; return 0; fi
  sout=$(mktemp)
  ( cd "$wt" && LAND_SCAN_TREE=$wt LAND_SCAN_RANGE="$base..$tip" exec sh -c "$LAND_SCAN_CMD" land-scan "$wt" "$base..$tip" ) < /dev/null > "$sout" 2>&1; src=$?
  if [ "$src" = 0 ]; then
    sl=$(sed 's/[[:space:]]*$//' "$sout" | grep -v '^$' | tail -n 1 | tr '|\t' '/ ' | head -c 300)
    rm -f "$sout"; oscan="scan: ${sl:-exit 0, it printed no line}"; return 0
  fi
  # the hits: <file>:<line> at a line's start, for a file of the merged tree or of the range; the rest of the line,
  # where a scan prints what it matched, is never read further
  known=$(mktemp); { g ls-files; git diff --name-only "$base..$tip"; } 2> /dev/null | sort -u > "$known"
  found=""
  while IFS= read -r l; do
    f=${l%%:*}; [ "$f" != "$l" ] || continue
    r=${l#*:}; n=${r%%[!0-9]*}; f=${f#./}
    [ -n "$n" ] && [ -n "$f" ] && grep -qxF -- "$f" "$known" || continue
    case ", $found, " in *", $f:$n, "*) continue ;; esac
    found="${found:+$found, }$f:$n"
  done < "$sout"
  rm -f "$sout" "$known"
  say "scan-hit the scan the Owner set exited $src on the merged tree with $LAND_TARGET at $(git rev-parse --short "$base"); nothing was pushed | $found"
}

# merged_check: THE DONE COMMAND ON THE MERGED TREE (TEAM2-12), in the merge's worktree at $tip, with the run's own
# environment pairs; it passes as program.run's receipt passed (exit 0, the expected lines the last lines printed,
# blanks at line ends and empty lines aside). Else the landing is handed back, and nothing is pushed.
merged_check() {
  cout=$(mktemp); cerr=$(mktemp)
  eval "set -- ${LAND_CHECK_ENV:-}"
  want=$(printf '%s\n' "${LAND_EXPECT:-}" | sed 's/[[:space:]]*$//' | grep -v '^$')
  n=$(printf '%s' "$want" | grep -c '')
  if [ -n "${LAND_FENCE:-}" ]; then
    # THE FENCE (row program-run-fenced): the receipt ran behind $LAND_FENCE, so the merged tree's run does too, through
    # the host's sandbox runner (the merge's worktree its run's folder, the pairs its whole environment); a fence not
    # proved here runs nothing and hands the landing back by its name
    [ -n "${ONEIRON_PROGRAM:-}" ] && [ -x "$ONEIRON_PROGRAM" ] \
      || say "handed-back the done command's receipt ran behind $LAND_FENCE and this host named no program of its sandbox runner (ONEIRON_PROGRAM); nothing was pushed |"
    keep=$(( n > 20 ? n : 20 ))
    # with the set the Owner admitted for that run (row fence-carries-real-done-command; LAND_ADMIT, empty: none)
    admit=""; [ -n "${LAND_ADMIT:-}" ] && admit="--admit"
    "$ONEIRON_PROGRAM" sandbox-run --sh --plain --keep "$keep" ${admit:+"$admit" "$LAND_ADMIT"} "$wt" "${LAND_CHECK:-}" "$@" < /dev/null > "$cout" 2> "$cerr" 8>&- 9>&-; crc=$?
    fenced=" behind $LAND_FENCE"
  else
    ( cd "$wt" && exec env "$@" sh -c "${LAND_CHECK:-}" ) < /dev/null > "$cout" 2> "$cerr"; crc=$?
    fenced=""
  fi
  got=$(sed 's/[[:space:]]*$//' "$cout" | grep -v '^$' | tail -n "$n")
  last=$(sed 's/[[:space:]]*$//' "$cout" | grep -v '^$' | tail -n 1)
  [ -n "$last" ] || last=$(sed 's/[[:space:]]*$//' "$cerr" | grep -v '^$' | tail -n 1)
  rm -f "$cout" "$cerr"
  [ "$crc" = 0 ] && [ "$got" = "$want" ] && return 0
  if [ "$crc" = 0 ]; then why="it did not print what it should"; else why="it exited $crc"; fi
  last=$(printf '%s' "$last" | tr '|\t' '/ ' | head -c 200)
  say "handed-back the merged tree with $LAND_TARGET at $(git rev-parse --short "$base") fails the done command ($why; its last line: ${last:-none}); nothing was pushed |"
}

# build_and_guard: THE BUILD AND THE GUARD OF THE MERGED TREE (TEAM3-07; the comment at the top), in the merge's worktree
# at $tip with the done command's environment pairs; the turn's locks are not handed to what they start. Sets built and
# guarded, the record's words; a red one is handed back by name and nothing is pushed.
build_and_guard() {
  eval "set -- ${LAND_CHECK_ENV:-}"
  manifests=$(g ls-files -- 'Cargo.toml' '*/Cargo.toml' 2> /dev/null | while IFS= read -r f; do
    grep -qs '^[[:space:]]*\[workspace\]' "$wt/$f" && printf '%s\n' "$f"; done)
  built="build: no cargo workspace"; names=""
  while IFS= read -r m; do
    [ -n "$m" ] || continue
    bout=$(mktemp)
    ( cd "$wt" && exec env "$@" sh -c 'exec "${CARGO:-cargo}" build --workspace --all-targets --manifest-path "$1"' land-build "$m" ) \
      < /dev/null > "$bout" 2>&1 8>&- 9>&-; brc=$?
    if [ "$brc" != 0 ]; then
      # the compiler's own lines: <file>:<line>:<column>: error..., at most five; else the last lines it printed
      lines=$(awk '/^error/ { if (e != "") print e; e = $0; next }
                   /^ *--> / && e != "" { sub(/^ *--> /, ""); print $0 ": " e; e = ""; next }
                   END { if (e != "") print e }' "$bout" | grep -v '^error: could not compile' | head -n 5)
      [ -n "$lines" ] || lines=$(sed 's/[[:space:]]*$//' "$bout" | grep -v '^$' | tail -n 3)
      lines=$(printf '%s\n' "$lines" | tr '|\t' '/ ' | cut -c1-300 | paste -sd'\t' -)
      rm -f "$bout"
      say "build-red the merged tree with $LAND_TARGET at $(git rev-parse --short "$base") does not build ($m: cargo build --workspace --all-targets exited $brc); nothing was pushed | $lines"
    fi
    rm -f "$bout"; names="${names:+$names, }$m"
  done <<EOF
$manifests
EOF
  [ -z "$names" ] || built="build: cargo build --workspace --all-targets of $names, passed"
  if [ -z "${LAND_GUARD_CMD:-}" ]; then guarded="guard: not set"; return 0; fi
  gout=$(mktemp)
  ( cd "$wt" && exec env "$@" sh -c "$LAND_GUARD_CMD" land-guard "$wt" "$base..$tip" ) < /dev/null > "$gout" 2>&1 8>&- 9>&-; grc=$?
  if [ "$grc" = 0 ]; then
    gl=$(sed 's/[[:space:]]*$//' "$gout" | grep -v '^$' | tail -n 1 | tr '|\t' '/ ' | head -c 300)
    rm -f "$gout"; guarded="guard: ${gl:-exit 0, it printed no line}"; return 0
  fi
  lines=$(sed 's/[[:space:]]*$//' "$gout" | grep -v '^$' | tail -n 5 | tr '|\t' '/ ' | cut -c1-300 | paste -sd'\t' -)
  rm -f "$gout"
  say "guard-red the guard the Owner set exited $grc on the merged tree with $LAND_TARGET at $(git rev-parse --short "$base"); nothing was pushed | $lines"
}

# THE PUSH. Refused while the remote moved from outside: fetched, merged, scanned, tested, built, guarded and pushed
# again, at most 3 times.
tries=0
while [ -z "$pre" ]; do
  merge_and_scan
  owner_scan
  merged_check
  build_and_guard
  tries=$((tries + 1))
  # what is pushed is kept first: a landing cut from here on finds it at its start (THE CUT AND THE START)
  pushing="ran before the push: the done command, passed on the merged tree${fenced:-}; $oscan; $built; $guarded; $line, 0 hits"
  printf 'tip %s\nhead %s\nscan %s\n' "$tip" "$head" "$pushing" > "$pub"
  git push -q "$LAND_REMOTE" "$tip:refs/heads/$LAND_TARGET" > /dev/null 2>&1 && { pre=$pushing; break; }
  now=$(fetched)
  if [ "$tries" -gt 3 ] || [ -z "$now" ] || [ "$now" = "$base" ]; then
    say "failed the push of $tip to $LAND_REMOTE was refused; the scan had 0 hits; tries: $tries"
  fi
  base=$now
done

cleanup
tried=""; [ "$tries" -le 1 ] || tried="; pushed at try $tries (the remote moved from outside)"
# THE TURN IS LET GO AT THE PUBLISH: the next landing merges onto what the remote holds now
[ -n "$mine" ] && rm -f "$mine"; mine=""; exec 9>&-
# THE COPY IS OWED FROM THE PUBLISH ON (row landing-exports-while-a-caller-waits; TEAM4-05): the step its caller left
# (the row's close and the table's copy outside, tools/m2/lane.sh) runs now, BEFORE the repository's own target moves
# and before this program says landed, whether its caller still waits or is gone: whoever sees the target moved or
# reads the landing landed finds the copy of this publication already outside
if [ -f "$after" ]; then
  LAND_COMMIT=$tip LAND_SCAN="$pre$tried$resumed" bash "$after" < /dev/null > /dev/null 2>&1 9>&- 8>&- || :
fi
# The target branch of the repository moves to the commit: a fast-forward in the worktree that has it out, else the
# ref itself, under a lock of its own (the turn is let go). A target a later landing moved past the commit already
# stands; a target of the repository's own that is not under the commit is left as it stands, and said.
exec 7>> "$q/local"; flock -w 120 7 || :
local_now=$(git rev-parse -q --verify "refs/heads/$LAND_TARGET^{commit}")
moved=""
if [ -n "$local_now" ] && git merge-base --is-ancestor "$tip" "$local_now" 2> /dev/null; then :
elif [ -z "$local_now" ] || git merge-base --is-ancestor "$local_now" "$tip" 2> /dev/null; then
  out=$(git worktree list --porcelain | awk -v b="refs/heads/$LAND_TARGET" '/^worktree /{w=substr($0,10)} $0=="branch "b{print w}')
  if [ -n "$out" ]; then git -C "$out" merge -q --ff-only "$tip" > /dev/null 2>&1 || git update-ref "refs/heads/$LAND_TARGET" "$tip" "$local_now"
  else git update-ref "refs/heads/$LAND_TARGET" "$tip" ${local_now:+"$local_now"}; fi \
    || moved="; the repository's own $LAND_TARGET moved during the landing and was left as it stands; the remote holds $tip"
else moved="; the repository's own $LAND_TARGET holds commits the remote does not and was left at $(git rev-parse --short "$local_now")"; fi
exec 7>&-
scan="$pre$moved$tried$resumed"
# THE STEPS AFTER THE PUBLISH: the after and the grade, each with the published commit; neither changes what was
# published
named=""
after_publish() {  # <what> <command> <name of a failure>: sets said ("<what>: <its last line>"), adds to named
  if [ -z "$2" ]; then said="$1: not set"; return 0; fi
  aout=$(mktemp)
  LAND_COMMIT=$tip sh -c "$2" "land-$1" "$tip" < /dev/null > "$aout" 2>&1 8>&- 9>&-; arc=$?
  al=$(sed 's/[[:space:]]*$//' "$aout" | grep -v '^$' | tail -n 1 | tr '|\t' '/ ' | head -c 300); rm -f "$aout"
  said="$1: ${al:-exit $arc, it printed no line}"
  [ "$arc" = 0 ] || named="${named:+$named; }$3: the $1 the Owner set exited $arc on $tip; nothing was unpublished"
}
after_publish after "${LAND_AFTER_CMD:-}" land.after_failed; asaid=$said
after_publish grade "${LAND_GRADE_CMD:-}" land.grade_red; gsaid=$said
say "landed $tip | $scan | $asaid | $gsaid${named:+ | $named}"
