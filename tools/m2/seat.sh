# tools/m2/seat.sh: sourced after tools/m1/lib.sh by a check that speaks for a company; never run. A company is handed only
# its own keyed door: each host of the check's vault is started with the seats' side of its door (`run --seats <path>`,
# hosts/node/src/door.rs), a second socket outside the keys folder where a call is proved by the caller's own key or not
# carried (host.door_not_the_owners_side), and where `stop` and the machine's own key are not taken. The seats' side is
# $T/a.seat on A and $TB/b.seat on B; a session of the company holds that path and its key folder, nothing else. The
# Owner speaks at <keys>/door as before (oa and ob of lib.sh).
eval "m1_$(declare -f start_a)"; eval "m1_$(declare -f start_b)"
start_a() { m1_start_a --seats "$T/a.seat" "$@"; }
start_b() { m1_start_b --seats "$TB/b.seat" "$@"; }
# own_key_only <a|b>: a call at the seats' side on that machine that names no key is not carried
own_key_only() {
  local out=$T/$1.nokey
  if [ "$1" = a ]; then ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$T/a.seat" timeout 20 "$M1_PROGRAM" call people.read null ) > "$out" 2>&1
  else on_b "cd $TB && env -i PATH=/usr/bin:/bin ONEIRON_DOOR=$TB/b.seat timeout 20 $TB/o call people.read null" > "$out" 2>&1; fi
  grep -q 'host.door_not_the_owners_side' "$out" && return 0
  WHY="a call with no key at the seats' side of the door on ${1^^} was not refused host.door_not_the_owners_side: $(first "$out")"; return 1
}
