# tools/m2/company_project.sh: A COMPANY'S HOME IS A PROJECT OF THE VAULT (row company-at-attach-and-move). Sourced by
# tools/m2/attach.sh, whose argument texts it uses; never run. Two functions, both the Owner's words through `oa`:
#   company_lead <company>                        LEAD, the company's one agent: invited and accepted;
#   company_home <company> <person> [<helper>...] PROJECT, COMPANY (its place, JSON) and ROOM, for a person who is in the
#                                                 vault already: at attach, or later for one who was attached before.
# The home is ONE project in the vault's world. A new home sits under the root unless M2_PARENT_PROJECT names another
# parent. Its lead and the Owner (board) are on its card; the signed start mints its one room. With M2_EXISTING_PROJECT
# the person joins that project's seats and room instead: no new card, no change of lead, and never the root itself.
# company_home admits no person and gives no Grant: its caller gives each one the role that person's work needs, At this
# home and no further. A helper named after the person is in the vault already too, is a member on the same card and sits in
# the same room; no helper gets a project of its own.
# A RETRY GOES ON. What the door answered done is kept at once, a line each, in .stages/<company>.stages beside the vault (a
# folder no company's name can give: a key folder is lead-<company>), and is not told again: a second try has the same
# person, card, project and room. AN ACT WHOSE ANSWER WAS LOST IS NOT DONE TWICE: the invitation, the card and each Grant are
# told under a name that every try shares (HOME_CALLS), and the door answers a named call told again as it did the first
# time and does nothing. A STAGE IS KEPT ON PROOF ALONE: an answer that says done and does not name the very room, project or
# person asked for is red. attach removes the file once its record lead-<company>.made holds them, and so does a later
# caller of company_home once a record of its own does. No line of it is a key or a signed input.
M2_CARD_FRAME='{"card":"@CARD@"}'
M2_ROOM_LINK='{"room":"@ROOM@","project":"@PROJECT@"}'
M2_ROSTER='{"of":"@ROOM@","within":{"from":null,"until":null},"labels":false}'

# AGAIN: "" on an attachment's first try, then -2, -3: a try after a stopped enrolment has a new key for the same person,
# and the name of a call that was held or done takes no other key (gate.call_id_reused)
PROJECT=""; AGAIN=""; HOME_STAGES=""; HOME_CALLS=""

# home_open <company>: HOME_STAGES, its file of stages (one that an earlier try left as lead-<company>.stages goes on there),
# and HOME_CALLS, what the names of its calls begin with. Its mark is drawn once and kept before the first call, so a home
# begun anew, with its file moved away, has names of its own. home_had <key>: what is kept under the key, "" when nothing is;
# home_did <key> <value>: that very value is kept; home_keep <key> <value>: it is kept now
home_open() {
  local dir=${FA:-$T}/.stages old=${FA:-$T}/lead-$1.stages mark
  [[ "$1" != */* ]] || { WHY="the name of a company holds no /, and $1 does: its files would lie in another's folder"; return 1; }
  HOME_STAGES=$dir/$1.stages
  ( umask 077; mkdir -p "$dir" && { [ ! -f "$old" ] || [ -e "$HOME_STAGES" ] || mv "$old" "$HOME_STAGES"; } ) 2> "$T/home.keep" \
    || { WHY="the stages of $1 could not be kept in $dir: $(first "$T/home.keep")"; return 1; }
  # Pin the choice before the invitation. A stage with neither key was begun for a new child of the root.
  if [ -f "$HOME_STAGES" ]; then
    [ "$(home_had parent)" = "${M2_PARENT_PROJECT:-}" ] && [ "$(home_had existing)" = "${M2_EXISTING_PROJECT:-}" ] \
      || { WHY="a different --parent or --project was chosen for $1 in $HOME_STAGES; retry with the original choice"; return 1; }
  elif [ -n "${M2_PARENT_PROJECT:-}" ]; then
    home_target "$M2_PARENT_PROJECT" parent && home_keep parent "$M2_PARENT_PROJECT" || return 1
  elif [ -n "${M2_EXISTING_PROJECT:-}" ]; then
    home_target "$M2_EXISTING_PROJECT" && home_keep existing "$M2_EXISTING_PROJECT" || return 1
  fi
  mark=$(home_had calls)
  [ -n "$mark" ] || { mark=$(python3 -I -c 'import secrets; print(secrets.token_hex(6))') && home_keep calls "$mark" || return 1; }
  HOME_CALLS=m2-attach-$1-$mark
}
home_had() { [ ! -f "$HOME_STAGES" ] || sed -n "s/^$1=//p" "$HOME_STAGES" | tail -n 1; }
home_did() { [ -f "$HOME_STAGES" ] && grep -qxF -- "$1=$2" "$HOME_STAGES"; }
home_keep() {
  ( umask 077; printf '%s=%s\n' "$1" "$2" >> "$HOME_STAGES" ) 2> "$T/home.keep" && return 0
  WHY="the stage $1=$2 could not be kept in $HOME_STAGES: $(first "$T/home.keep")"; return 1
}
# home_call <what> <out> <args...>: the Owner's call on A is answered done; its output alone is in <out>.json
home_call() {
  local what=$1 out=$2; shift 2
  ask "$what on A" "$out" oa call "$@" || return 1
  [ "$(jget "$out" answer)" = done ] && unwrap < "$out" > "$out.json" \
    || { WHY="$what on A did not answer done: $(first "$out")"; return 1; }
}
# home_text <file> [<field>...]: the text the file's JSON holds there, or 1 when it holds none
home_text() { python3 -I -c '
import json, sys
d = json.load(open(sys.argv[1]))
for k in sys.argv[2:]: d = d.get(k) if isinstance(d, dict) else None
if not isinstance(d, str) or not d: sys.exit(1)
print(d)' "$@" 2> /dev/null; }
# home_place <frame> <root> <world> OR <parent chain> <root> <world> <project>: only distance zero is the requested
# project's own place. Return it as one line of JSON, or 1 when it is no child's
# home: the root itself, another world, or a place that does not name that project (the role is given At it, so a wider
# place would reach past the home)
home_place() { python3 -I -c '
import json, sys
d = json.load(open(sys.argv[1]))
if len(sys.argv) == 5:
    project = sys.argv[4]
    place, = [p for distance, p in d["ancestors"] if distance == 0]
else:
    project, place = d["project"], d["place"]
own = place["project"]
if isinstance(own, dict): own = own.get("One")
if own != project or own == sys.argv[2] or place["world"] != sys.argv[3]: sys.exit(1)
print(json.dumps(place, separators=(",", ":")))' "$@" 2> /dev/null; }
# home_refused <out>: the door refused that call in words, so its act was not done; no word came for a lost answer or a held act
home_refused() { home_text "$1" data word > /dev/null; }
# home_roster <file> <room> <person>: the file holds the roster of that very room and the person is in it now; 1 for anything
# else: another room's roster, one that names no room or no members, one without the person, and a file that does not read
home_roster() { python3 -I -c '
import json, sys
d, room, who = json.load(open(sys.argv[1])), sys.argv[2], sys.argv[3]
sys.exit(0 if d["of"] == room and any(m["who"] == who and m.get("in_now", True) for m in d["members"]) else 1)' "$@" 2> /dev/null; }
# home_in_room <place> <room> <person>: the room's roster, read now, has the person
home_in_room() {
  home_call "scope.read_roster of the home room ${2:0:12}" "$T/home.roster" scope.read_roster --place "$1" "$(fill "$M2_ROSTER" ROOM "$2")" \
    && home_roster "$T/home.roster.json" "$2" "$3"
}
# home_member <project> <person>: the project's seats, read now, have the person as a member: by its card, or a revision since
home_member() {
  home_call "project.read_seats of the home project ${1:0:12}" "$T/home.seats" project.read_seats "\"$1\"" \
    && python3 -I -c 'import json, sys; sys.exit(0 if any(m == sys.argv[2] for m in json.load(open(sys.argv[1]))["members"]) else 1)' \
      "$T/home.seats.json" "$2" 2> /dev/null
}

# home_accept <invitation>: LEAD is in the vault. 1: a red answer; 2: the invitation is over and nobody came in by it. A
# closed invitation may be this one's own accept, whose answer was lost: the vault's people then have LEAD
home_accept() {
  local got
  if home_call "people.accept of the agent's invitation" "$T/acc" people.accept "$(fill "$M2_ACCEPT" INVITATION "$1")"; then
    got=$(home_text "$T/acc.json") || { WHY="people.accept on A named nobody it brought in: $(first "$T/acc")"; return 1; }
    [ "$got" = "$LEAD" ] || { WHY="people.accept on A brought in $got, not the invited person $LEAD"; return 1; }
    return 0
  fi
  grep -q 'people\.invitation_' "$T/acc.err" && home_call "people.read" "$T/home.people" people.read null || return 1
  python3 -I -c 'import json, sys; sys.exit(0 if any(p[0] == sys.argv[2] for p in json.load(open(sys.argv[1]))["people"]) else 2)' \
    "$T/home.people.json" "$LEAD" 2> /dev/null
}
company_lead() {
  local name=$1 inv tries rc=2
  home_open "$name" || return 1
  tries=$(home_had try); tries=$((${tries:-0} + 1)); home_keep try "$tries" || return 1
  AGAIN=""; [ "$tries" = 1 ] || { AGAIN=-$tries; echo "try $tries of $name goes on from what $HOME_STAGES keeps" >&2; }
  LEAD=$(home_had person); [ -z "$LEAD" ] || return 0
  read -r inv LEAD <<< "$(home_had invited)"
  [ -z "$inv" ] || { rc=0; home_accept "$inv" || rc=$?; }
  if [ "$rc" = 2 ]; then
    # the invitation after one that is over is another act, so that one is in its name
    home_call "people.invite of an agent" "$T/inv" people.invite --call "$HOME_CALLS-invite${inv:+-after-${inv:0:12}}" "$(fill "$M2_INVITE" NAME "$name")" || return 1
    inv=$(home_text "$T/inv.json" invitation) || { WHY="people.invite on A answered no invitation: $(first "$T/inv")"; return 1; }
    LEAD=$(home_text "$T/inv.json" person) || { WHY="people.invite on A answered no person: $(first "$T/inv")"; return 1; }
    home_keep invited "$inv $LEAD" || return 1
    rc=0; home_accept "$inv" || rc=$?
  fi
  [ "$rc" = 0 ] && home_keep person "$LEAD"
}

home_root() {
  ask "\`project-frame {}\` on A (the vault's root project)" "$T/home.root" oa project-frame '{}' || return 1
  unwrap < "$T/home.root" > "$T/home.root.json"
  HOME_ROOT=$(home_text "$T/home.root.json" project) && HOME_WORLD=$(home_text "$T/home.root.json" place world) \
    || { WHY="\`project-frame {}\` on A named no root project in a world: $(first "$T/home.root")"; return 1; }
}
# home_target <id> [parent]: a standing project in the root's world, and its HOME_TARGET_PLACE for a non-root.
# The root may be a parent but never the home to join.
home_target() {
  local id=$1
  [[ "$id" =~ ^[0-9a-f]{66}$ ]] || { WHY="--parent or --project needs a project id"; return 1; }
  home_root || return 1
  if [ "$id" = "$HOME_ROOT" ]; then
    [ "${2:-}" = parent ] || { WHY="--project cannot join the vault's root project"; return 1; }
    return 0
  fi
  home_call "project.read_parent_chain of ${id:0:12}" "$T/home.chain" project.read_parent_chain "\"$id\"" || return 1
  HOME_TARGET_PLACE=$(home_place "$T/home.chain.json" "$HOME_ROOT" "$HOME_WORLD" "$id") \
    || { WHY="project.read_parent_chain did not show ${id:0:12} at its own place in the vault's world"; return 1; }
}
# home_matches <project> <place>: a retry or reprint never moves a seat. Check the kept home against the vault.
home_matches() {
  [ -n "${M2_PARENT_PROJECT:-}${M2_EXISTING_PROJECT:-}" ] || return 0
  home_target "$1" || return 1
  [ "$2" = "$HOME_TARGET_PLACE" ] || { WHY="the recorded place is not project ${1:0:12}'s own place"; return 1; }
  if [ -n "${M2_EXISTING_PROJECT:-}" ]; then
    [ "$1" = "$M2_EXISTING_PROJECT" ] || { WHY="the attached seat is not on --project $M2_EXISTING_PROJECT"; return 1; }
  else
    home_call "project.read_seats of ${1:0:12}" "$T/home.seats" project.read_seats "\"$1\"" || return 1
    [ "$(jget "$T/home.seats.json" parents)" = "[\"$M2_PARENT_PROJECT\"]" ] \
      || { WHY="the attached seat's project is not under --parent $M2_PARENT_PROJECT"; return 1; }
  fi
}
# home_card <company> <parent> <world> <person> [<helper>...]: the card of the home, shown to the Owner
home_card() { python3 -I -c '
import json, sys
owner, name, parent, world, *members = sys.argv[1:]
print(json.dumps({"shown_to": owner, "card": {"name": name, "goal": None, "lead": members[0], "board": [owner], "members": members,
  "parents": [parent], "world": world, "slice": {"places": None, "powers": None}}}))' "$OWNER" "$@"; }
# home_start <company> <member>...: the card proposed, its birth signed by project-frame, the project started: its project,
# place and room are kept. A kept card is never proposed anew, for its start may have been done with the answer lost; a start
# told again answers the same project and room and writes nothing. Whom the card is asked for is kept before it is: after a
# lost answer the same card is asked for again, whichever of them this try names; the door's refusal of a first asking lets
# them go, for it made no card
home_start() {
  local name=$1 root world card asked members project place room raw; shift
  home_root || return 1
  root=$HOME_ROOT; world=$HOME_WORLD
  read -r card _ <<< "$(home_had card)"
  if [ -z "$card" ]; then
    asked=$(home_had asked); members=${asked:-$*}
    [ -n "$asked" ] || home_keep asked "$members" || return 1
    # shellcheck disable=SC2086 # the members are ids, a word each
    home_call "project.propose of the home of $name" "$T/home.card" project.propose --call "$HOME_CALLS-propose" "$(home_card "$name" "${M2_PARENT_PROJECT:-$root}" "$world" $members)" \
      || { [ -n "$asked" ] || ! home_refused "$T/home.card" || home_keep asked ""; return 1; }
    card=$(home_text "$T/home.card.json") || { WHY="project.propose of the home of $name on A answered no card: $(first "$T/home.card")"; return 1; }
    home_keep card "$card $members" || return 1
  fi
  ask "\`project-frame\` of the card ${card:0:12} on A" "$T/home.child" oa project-frame "$(fill "$M2_CARD_FRAME" CARD "$card")" || return 1
  unwrap < "$T/home.child" > "$T/home.child.json"
  project=$(home_text "$T/home.child.json" project) && raw=$(home_text "$T/home.child.json" args_raw) \
    && [ "$project" != "${M2_PARENT_PROJECT:-}" ] && place=$(home_place "$T/home.child.json" "$root" "$world") \
    || { WHY="\`project-frame\` of the card ${card:0:12} on A gave no signed start of a project below the root ${root:0:12} at its own place in the vault's world: $(first "$T/home.child")"; return 1; }
  home_call "project.start of the home of $name" "$T/home.start" project.start --args-raw "$raw" || return 1
  [ "$(home_text "$T/home.start.json" project)" = "$project" ] && room=$(home_text "$T/home.start.json" home_room) \
    || { WHY="project.start of the home of $name on A did not answer the project ${project:0:12} with its room: $(first "$T/home.start")"; return 1; }
  home_keep project "$project" && home_keep place "$place" && home_keep room "$room"
}
# home_join <person>...: re-read the standing project, including after a lost reply to project.revise.
# The Owner signs only a seat addition, and we check the seats before going on to the room and Grant.
home_join() {
  local project=$M2_EXISTING_PROJECT place room who frame raw
  home_target "$project" || return 1
  place=$HOME_TARGET_PLACE
  home_call "project.read of ${project:0:12}" "$T/home.read" project.read "\"$project\"" || return 1
  [ "$(home_text "$T/home.read.json" project)" = "$project" ] && room=$(home_text "$T/home.read.json" home_room) \
    || { WHY="project.read did not show project ${project:0:12} with its home room"; return 1; }
  for who in "$@"; do
    home_member "$project" "$who" && continue
    frame=$(fill '{"project":"@PROJECT@","add_members":["@PERSON@"]}' PROJECT "$project" PERSON "$who")
    ask "project-frame adding ${who:0:12} on A" "$T/home.change" oa project-frame "$frame" || return 1
    unwrap < "$T/home.change" > "$T/home.change.json"
    [ "$(home_text "$T/home.change.json" project)" = "$project" ] \
      && [ "$(home_place "$T/home.change.json" "$HOME_ROOT" "$HOME_WORLD")" = "$place" ] \
      && raw=$(home_text "$T/home.change.json" args_raw) \
      || { WHY="project-frame gave no signed seat change at project ${project:0:12}'s own place"; return 1; }
    home_call "project.revise adding ${who:0:12}" "$T/home.revise" project.revise --place "$place" --args-raw "$raw" || return 1
    home_member "$project" "$who" || { WHY="project.read_seats does not show ${who:0:12} in project ${project:0:12}"; return 1; }
  done
  home_keep project "$project" && home_keep place "$place" && home_keep room "$room"
}
# home_link <project> <place> <room>: the room is linked to the project
home_link() {
  local room project
  home_call "scope.link_room_project of the home room ${3:0:12}" "$T/home.link" scope.link_room_project --place "$2" "$(fill "$M2_ROOM_LINK" ROOM "$3" PROJECT "$1")" || return 1
  room=$(home_text "$T/home.link.json" room) && project=$(home_text "$T/home.link.json" project) && [ "$room $project" = "$3 $1" ] \
    || { WHY="scope.link_room_project on A answered another room or project than ${3:0:12} and ${1:0:12}, or did not name both: $(first "$T/home.link")"; return 1; }
  home_keep linked "$3"
}
# home_seat <place> <room> <person>: the person is in the room. A person who is in cannot be added again, so when the add is
# not answered done (an earlier one's answer was lost) the room's roster says whether the person is in
home_seat() {
  local why
  if home_call "scope.add_to_room of ${3:0:12} to the home room" "$T/home.add" scope.add_to_room --place "$1" "$(fill "$M2_ROOM_ADD" ROOM "$2" PERSON "$3")"; then
    home_roster "$T/home.add.json" "$2" "$3" \
      || { WHY="scope.add_to_room on A answered no roster of the room ${2:0:12} with ${3:0:12} in it, or another room's: $(first "$T/home.add")"; return 1; }
  else
    why=$WHY; home_in_room "$1" "$2" "$3" || { WHY=$why; return 1; }
  fi
  home_keep seated "$3"
}
company_home() {
  local name=$1 person=$2 made=${FA:-$T}/lead-$1.made had who card project place room members; shift 2
  members=("$person")
  for who in "$@"; do [[ " ${members[*]} " = *" $who "* ]] || members+=("$who"); done
  if grep -q '^project=' "$made" 2> /dev/null; then
    # the company's home stands in its record: it is that person's, and a helper is one who is in its room AND a member of its
    # project; one who sits in the room alone is no member of the home
    had=$(sed -n 's/^person=//p' "$made"); project=$(sed -n 's/^project=//p' "$made")
    place=$(sed -n 's/^place=//p' "$made"); room=$(sed -n 's/^room=//p' "$made")
    [ "$had" = "$person" ] || { WHY="the home of $name in the record $made is the person ${had:0:12}'s, not ${person:0:12}'s"; return 1; }
    for who in "${members[@]:1}"; do
      home_in_room "$place" "$room" "$who" || { WHY="${who:0:12} is not in the home of $name, which stands already (project ${project:0:12}): its members are changed by a revision of the project, not by a second home"; return 1; }
      home_member "$project" "$who" || { WHY="${who:0:12} is in the room of the home of $name, and the seats of its project ${project:0:12} do not show ${who:0:12} as a member: a revision of the project puts one on it, the room alone does not"; return 1; }
    done
  else
    home_open "$name" || return 1
    had=$(home_had person)
    [ -n "$had" ] || { had=$person; home_keep person "$person" || return 1; }
    [ "$had" = "$person" ] || { WHY="the home of $name was begun for the person ${had:0:12}, not ${person:0:12} ($HOME_STAGES)"; return 1; }
    read -r card had <<< "$(home_had card)"; had=${had:-$(home_had asked)}
    for who in "${members[@]}"; do
      [ -z "$had" ] || [[ " $had " = *" $who "* ]] || { WHY="the home of $name was begun by a card that has no member ${who:0:12} ($HOME_STAGES)"; return 1; }
    done
    if [ -n "$(home_had room)" ]; then
      home_matches "$(home_had project)" "$(home_had place)" || return 1
    elif [ -n "${M2_EXISTING_PROJECT:-}" ]; then
      home_join "${members[@]}" || return 1
    else
      home_start "$name" "${members[@]}" || return 1
    fi
    project=$(home_had project); place=$(home_had place); room=$(home_had room)
    home_did linked "$room" || home_link "$project" "$place" "$room" || return 1
    for who in "${members[@]}"; do home_did seated "$who" || home_seat "$place" "$room" "$who" || return 1; done
  fi
  PROJECT=$project; COMPANY=$place; ROOM=$room
}
