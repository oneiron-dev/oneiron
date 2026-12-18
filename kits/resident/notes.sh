# One writer per move; record state for the caller only after the door answered.
carry_one() {
  local file=$1 title=$2 args=$3
  NOTE= ACTION=before
  if grep -qxF -- "$title" "$T/res.titles"; then return 0; fi
  if ! lead_a call notes.create --place "$COMPANY" "$(cat "$args")" --stdin text < "$file" > "$T/carry.out" 2> "$T/carry.err"; then
    grep -q 'notes.too_short' "$T/carry.out" "$T/carry.err" || { WHY="not carried: $title (notes.create)"; return 1; }
    local private
    private=$(python3 -I -c 'import json,sys; d=json.load(open(sys.argv[1]));d["overrides"]["extraction"]="disabled";print(json.dumps(d))' "$args") || return 1
    lead_a call notes.create --place "$COMPANY" "$private" --stdin text < "$file" > "$T/carry.out" 2> "$T/carry.err" || { WHY="not carried: $title (private birth)"; return 1; }
  fi
  [ "$(jget "$T/carry.out" answer)" = done ] && NOTE=$(unwrap < "$T/carry.out" | python3 -I -c 'import json,sys; print(json.load(sys.stdin)["note"])') && [ -n "$NOTE" ] \
    || { WHY="not carried: $title (notes.create)"; return 1; }
  printf '%s\n' "$title" >> "$T/res.titles"
  ACTION=created
}
