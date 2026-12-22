# Check uniqueness before kind and status: even an inactive twin makes the title ambiguous.
carry_identity() {
  unwrap < "$T/res.listed" | python3 -I -c '
import json, sys
writer, title, args = sys.argv[1:]
rows = [n for n in json.load(sys.stdin) if n["writer"] == writer and n["title"] == title]
if len(rows) != 1: sys.exit(1)
n = rows[0]
if n.get("kind") != json.load(open(args))["kind"] or n.get("status") != "Active": sys.exit(1)
if not all(isinstance(n.get(k), str) and n[k] for k in ("note", "pin")): sys.exit(1)
print(n["note"], n["pin"])' "$LEAD" "$1" "$2"
}

# Only the digest goes through shell substitution, never the text or its trailing newlines.
carry_head_sha256() (
  set -o pipefail
  lead_a call notes.brief.view --place "$COMPANY" "{\"note\":\"$NOTE\"}" < /dev/null \
    | unwrap | python3 -I -c 'import json, sys; sys.stdout.buffer.write(json.load(sys.stdin)["text"].encode("utf-8"))' \
    | sha256sum
)

carry_replace() {
  local file=$1 pin=$2
  lead_a call memory.edit_document --place "$COMPANY" "{\"entity\":\"$NOTE\",\"at\":\"$pin\",\"source\":\"Imported\",\"written_from\":[]}" \
    --stdin replace < "$file" > "$T/carry.out" 2> "$T/carry.err" || return 1
  [ "$(jget "$T/carry.out" answer)" = done ] || return 1
  unwrap < "$T/carry.out" | python3 -I -c '
import json, sys
out = json.load(sys.stdin)
pin = out.get("pin")
if out.get("stale") is not False or not isinstance(pin, str) or not pin or pin == sys.argv[1]: sys.exit(1)' "$pin"
}

# One writer per move; record state for the caller only after the door answered. A file of any size is one note, whole. Where
# the vault's holder set a ceiling on a note (its Setting notes.note.max_bytes) and the file is over it, nothing is written:
# ACTION=refused, and WHY holds the vault's words, for the caller to name the file with them.
carry_one() {
  local file=$1 title=$2 args=$3 rc
  NOTE= ACTION=before
  if grep -qxF -- "$title" "$T/res.titles"; then
    local pin current wanted
    read -r NOTE pin < <(carry_identity "$title" "$args") \
      || { WHY="not carried: $title (not one active pinned import of this kind)"; return 1; }
    current=$(carry_head_sha256) && wanted=$(sha256sum < "$file") \
      || { WHY="not carried: $title (could not read head or file)"; return 1; }
    [ "$current" = "$wanted" ] && return 0
    carry_replace "$file" "$pin" && current=$(carry_head_sha256) && [ "$current" = "$wanted" ] \
      || { WHY="not carried: $title (refused, stale or different head; inspect before retry)"; return 1; }
    ACTION=revised
    return 0
  fi
  lead_a call notes.create --place "$COMPANY" "$(cat "$args")" --stdin text < "$file" > "$T/carry.out" 2> "$T/carry.err"; rc=$?
  if [ "$rc" != 0 ]; then
    if grep -q '(notes\.too_long)' "$T/carry.err"; then
      WHY="over the vault's own ceiling on a note ($(sed -n 's/.*(notes\.too_long): *//p' "$T/carry.err" | head -n 1))"
      ACTION=refused
      return 0
    fi
    grep -q 'notes.too_short' "$T/carry.out" "$T/carry.err" || {
      [ "$rc" != 124 ] || rc="124: no answer within ${M1_CALL_SECS:-60} s"
      WHY="not carried: $title (notes.create, exit $rc $(first "$T/carry.err" "$T/carry.out"))"; return 1; }
    local private
    private=$(python3 -I -c 'import json,sys; d=json.load(open(sys.argv[1]));d["overrides"]["extraction"]="disabled";print(json.dumps(d))' "$args") || return 1
    lead_a call notes.create --place "$COMPANY" "$private" --stdin text < "$file" > "$T/carry.out" 2> "$T/carry.err" || { WHY="not carried: $title (private birth)"; return 1; }
  fi
  [ "$(jget "$T/carry.out" answer)" = done ] && NOTE=$(unwrap < "$T/carry.out" | python3 -I -c 'import json,sys; print(json.load(sys.stdin)["note"])') && [ -n "$NOTE" ] \
    || { WHY="not carried: $title (notes.create)"; return 1; }
  printf '%s\n' "$title" >> "$T/res.titles"
  ACTION=created
}
