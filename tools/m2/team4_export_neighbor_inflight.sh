#!/usr/bin/env bash
# A real post-landing export while another accepted landing is still running its guard.
# The next guard returns red, so there is no later successful landing to repair that copy.
# Restore just the file into a fresh vault with the named builder. Do not import a receipt.
set -uo pipefail
[ $# = 0 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
here=$(cd "$(dirname "$0")" && pwd); evidence=$(mktemp -d); trap 'rm -rf "$evidence"' EXIT
source_day() (
  eval "$(sed '/^M2_TABLE_EXPORT=/,$d' "$here/team2_lander_disconnect.sh")"
  rm "$T/bin/git"; hash -r; git init --bare -q "$T/local.git" && git -C "$repo" push -q "$T/local.git" main || exit 2
  printf '%s\n' '[{"id":"s","done":"true"}]' > "$T/other"; lane_import seat "$T/other" || exit 2
  other=$(awk '$1=="row" && $2=="s" {print $3; exit}' "$FA/imported")
  git -C "$repo" worktree add -qb second "$T/second" main && echo 'needs guard' > "$T/second/check-me" && git -C "$T/second" add . && git -C "$T/second" commit -qm second || exit 2
  h2=$(git -C "$T/second" rev-parse HEAD); echo "$h2" > "$evidence/expected-head"
  sc tasks.take "{\"task\":\"$other\"}" && sc program.run "{\"work\":\"$other\",\"worktree\":\"$T/second\",\"command\":\"true\",\"expect\":\"\",\"env\":[]}" || exit 2
  for i in $(seq 1 100); do sc program.read "\"$other\"" && [ "$(jget "$T/res" state)" = Ended ] && break; sleep .2; done
  [ "$(jget "$T/res" passed)" = true ] && sc program.hand_in "{\"work\":\"$other\",\"repo\":\"$repo\",\"branch\":\"second\",\"head\":\"$h2\"}" || exit 2
  gcmd="if [ -f check-me ]; then touch '$T/in-guard'; for i in \$(seq 1 600); do [ -f '$T/release-guard' ] && break; sleep .15; done; echo 'guard: change required'; exit 1; fi; echo 'guard: ok'"
  setting=$(python3 -I -c 'import json,sys;print(json.dumps({"key":"program.land.guard","place":"Vault","value":{"Text":sys.argv[1]}}))' "$gcmd")
  oa call setting.set "$setting" > "$T/set" && [ "$(jget "$T/set" answer)" = done ] || exit 2
  at_table() {
    if [ "$2" = tasks.get ] && [ ! -e "$T/neighbor-called" ]; then
      touch "$T/neighbor-called"
      sc program.land "{\"work\":\"$other\",\"target\":\"main\",\"remote\":\"$T/local.git\",\"private\":\"\"}" || return 1
      for i in $(seq 1 150); do [ -e "$T/in-guard" ] && break; sleep .2; done
      [ -e "$T/in-guard" ] || return 1
    fi
    oa "$@"
  }
  M2_TABLE_EXPORT=$evidence/copy
  lane_land seat "$task" main "$T/local.git" '' || { echo "first landing: $WHY"; exit 2; }
  sc program.landing "\"$other\"" && [ "$(jget "$T/res" reads)" = landing ] && [ "$(jget "$T/res" head)" = "$h2" ] || exit 2
  echo 'A landed and ran its own export; B’s accepted landing still at its guard, live head matches hand-in.'
  touch "$T/release-guard"; for i in $(seq 1 150); do sc program.landing "\"$other\"" && [ "$(jget "$T/res" reads)" != landing ] && break; sleep .2; done
  [ "$(jget "$T/res" reads)" = 'handed back' ] && git --git-dir="$T/local.git" show main:output >/dev/null && ! git --git-dir="$T/local.git" cat-file -e main:check-me 2>/dev/null || exit 2
  python3 -I - "$evidence/copy/table.json" <<'PY'
import json,sys
rows={r['id']:r for r in json.load(open(sys.argv[1]))}; a,b=rows['r'],rows['s']; assert a['state']=='landed'; print('A published, B did not publish. Exported B: state=%s, branch=%s, head=%r, repo present=%s' % (b['state'],b['branch'],b['head'],bool(b['repo'])))
PY
)
restore() (
  . "$here/lane.sh"; eval "$(sed '/^turn_sessions() {/,$d' "$here/turn_sessions.sh")"
  need_a && need_pack talk && need_pack tasks && need_pack program && make_person >/dev/null || exit 2
  FA=$T; PA=$M1_PROGRAM; SEAT_A=$T/a.seat; TABLE=$(oa id); ln -s "$KA" "$FA/lead-seat"
  printf 'person=%s\nplace=%s\nroom=%s\n' "$LEAD" "$PLACE" "$ROOM" > "$FA/lead-seat.made"
  lane_import seat "$evidence/copy/table.json" || { echo "restore: $WHY"; exit 2; }
  other=$(awk '$1=="row" && $2=="s" {print $3; exit}' "$FA/imported")
  oa call tasks.get --place "$TABLE" "{\"task\":\"$other\"}" > "$T/g" && [ "$(jget "$T/g" holder)" = "$LEAD" ] || exit 2
  oa call program.landing --place "$TABLE" "\"$other\"" > "$T/res" 2> "$T/err" || {
    grep -q 'program.not_handed_in' "$T/err" "$T/res" || exit 2; echo 'FAIL restored B: right holder, program.not_handed_in; submitted head is gone.'; exit 1; }
  [ "$(jget "$T/res" head)" = "$(cat "$evidence/expected-head")" ] || { echo 'FAIL restored B: wrong submitted head'; exit 1; }
  echo 'green: the accepted, unpublished head can be recovered without inventing a receipt'
)
source_day || exit $?; restore
