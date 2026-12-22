# tools/m2/definition_kit.sh: A COMPANY'S LEAD FROM A SAVED DEFINITION (row attach-takes-a-saved-definition). Sourced by
# tools/m2/attach.sh, never run. A definition is the Owner's saved recipe of an agent (the pack agentdef). A REF names one
# saved version of it at the place it was saved at, as one JSON argument: {"place":<place>,"definition":"<id>","version":<n>}.
# `attach <company> <REF>` takes the lead from that version's ONE admission (`oneiron resident admit <REF>`) where a company
# with no REF invites its lead and gives it the member role. The kinds, the machines and the keys are attach.sh's own for
# both. The place the definition was saved at decides the home:
#   SAVED AT THE ROOT PROJECT'S PLACE, IT IS A NEW COMPANY'S (row attach-definition-lands-in-its-project). That place is
#   nobody's home, for powers given there reach every project under it. The lead gets the home of every company's lead, a
#   project of its own under the root, in the vault's own world (company_project.sh), and sits on its lead seat. The Grant that
#   its admission gave it At the root's place is taken back and the same powers are given At the project's, before it has a
#   key. The definition stays where it was saved, the one place where `oneiron resident show` finds it.
#   SAVED AT ANY OTHER PLACE, THAT PLACE IS THE HOME, for the bound's powers are given there and no further: no project is
#   started and no place is drawn. The room is the one of that place, made now or standing there already.
#   THE RECORD SAYS WHERE TO LOOK AND DECIDES NOTHING. lead-<company>.made has no project= line, but for a home that is a
#   project, and two others: definition=<id> <version> [<digest>] (the digest of its admission: none for a lead that was
#   invited and is bound to the definition since) and models=<the version's list>; a third, key_on_b=none, for a lead with
#   one key; and definition_place=<place>, for a definition saved at the root's. A company attached again, with a REF or
#   without, has its definition read from the vault by the person of its record and that place, or the record's own where
#   there is no such line (`oneiron resident show <person> <place>`): nothing is admitted, no key, Grant or room is made. A
#   record without those lines, and no REF, is a plain company's: the vault is asked nothing of definitions.
#   THE ADMISSION IS ASKED ONCE. An attachment that is begun keeps its stages in .stages/<company>.stages, as every company's
#   does (company_project.sh); a definition's has its REF there before the admission is asked, then whom it made, the room
#   and the lead's key on each machine (its public half). A run that ended red in between is gone on with, as that person
#   with those keys. An admission that gave no profile is not asked again, for it may have made an agent, and a refused one
#   too: the vault makes the agent before it judges the rest of the act. One that was refused or held, with nobody new among
#   the vault's people, made nobody and leaves no stages.
#   THE KEYS ARE MADE AS EVERY LEAD'S, one on each machine, B's enrolled by A's. That takes the power people.enrol_key, which
#   the role member holds and a version's bound may not: without it the lead's one key is A's, where every line of the kit
#   runs. Its private key is not copied to B, and no power beyond the bound is given for a second one.
#   THE DEFINITION NAMES THE RUNNER, whatever --harness or the environment says: HARNESS is its seat and ONEIRON_MODEL,
#   exported, the first of its models in the Owner's order (`unknown` when it names none: the house's routing chooses). Both
#   are the caller's own again when another company is attached. A seat is data: compared and printed, never run.
#   A DEFINITION IS AT HAND FOR ITS OWN COMPANY ALONE, once its attach is green or its record is read (DEFINITION_NAME). An
#   attach that ends red leaves nothing of it in the shell that sourced this, and the next company takes nothing over from it.
#   THE SEAT loop is the vault's own. Its lead is handed its identity and no harness's files; for one that was admitted the
#   Owner's side keeps lead-<company>.resident.json, the reference the native host reads (hosts/node/src/clock/native.rs,
#   ResidentReference). That host has a lead read its definition at the place it works at (hosts/home/src/native/resident.rs),
#   where one saved at the root's is not: its lead gets no reference, and is told so. Nothing is started here.

# definition_read ref <REF>, or admit|show <file> <REF or ""> [<person> <place>]: the REF, or the profile in the file held to
# what was asked for, as fields that each end in a NUL; else one line says why not, and exit 1
definition_read() {
  python3 -I - "$@" <<'PY'
import json, re, sys
AXES = ["world", "facet", "relationship", "project"]   # in the order `oneiron id` prints them: one place, one text

def once(pairs):
    if len(dict(pairs)) < len(pairs): raise ValueError("one of its keys stands twice")
    return dict(pairs)

def compact(v): return json.dumps(v, separators=(",", ":"))

def word(v): return isinstance(v, str) and re.fullmatch(r"[\w.:-]+", v, re.A)

def saved(text, what):
    try: d = json.loads(text, object_pairs_hook=once)
    except ValueError as e: sys.exit(f"{what} is no JSON object: {e}")
    if not isinstance(d, dict): sys.exit(f"{what} is no JSON object")
    place, definition, version = d.get("place"), d.get("definition"), d.get("version")
    if not isinstance(place, dict) or not place: sys.exit(f"{what} names no place")
    if not word(definition): sys.exit(f"{what} names no definition by its id")
    if type(version) is not int or version < 1: sys.exit(f"{what} names no saved version (a number, from 1)")
    if sorted(place) == sorted(AXES): place = {k: place[k] for k in AXES}
    return d, {"place": place, "definition": definition, "version": version}

how, given, *rest = sys.argv[1:]
if how == "ref":
    ref = saved(given, "the REF")[1]
    fields = [compact(ref), compact(ref["place"])]
else:
    ref, person, place = (rest + ["", ""])[:3]
    d, has = saved(open(given, encoding="utf-8", errors="replace").read(), "the profile")
    agent, seat, models, digest, powers = d.get("agent"), d.get("seat"), d.get("models") or [], d.get("digest"), d.get("max_powers") or []
    if not word(agent): sys.exit("the profile names no agent")
    got, asked = dict(has, agent=agent), {"agent": person, "place": json.loads(place)} if person else {}
    for k, v in [*asked.items(), *json.loads(ref or "{}").items()]:
        if got[k] != v: sys.exit(f"asked of the {k} {compact(v)}, the vault answers of the {k} {compact(got[k])}")
    if not isinstance(seat, str) or not seat.strip() or not seat.isprintable(): sys.exit("the profile names no seat")
    if not isinstance(models, list) or not all(isinstance(m, str) for m in models): sys.exit("the profile's models are no list of names")
    if not isinstance(powers, list) or not all(map(word, powers)): sys.exit("the profile's max_powers are no list of verbs")
    if how == "admit" and not (isinstance(digest, str) and re.fullmatch("[0-9a-f]{64}", digest)): sys.exit("the profile names no digest of the admission")
    stamp = models[0] if models and models[0].strip() and models[0].isprintable() else "unknown"
    state = "retired" if d.get("retired") is True else "off" if d.get("on") is False else ""
    fields = [agent, compact(has["place"]), has["definition"], str(has["version"]), seat, stamp, json.dumps(models), digest if how == "admit" else "", state, " ".join(powers)]
sys.stdout.buffer.write("".join(f + "\0" for f in fields).encode())
PY
}
# definition_fields <what> <definition_read's words...>: its fields in DEFINITION_READ
definition_fields() {
  local what=$1; shift
  definition_read "$@" > "$T/definition.read" 2> "$T/definition.read.err" || { WHY="$what: $(tail -n 1 "$T/definition.read.err")"; return 1; }
  mapfile -d '' -t DEFINITION_READ < "$T/definition.read"
}
# definition_profile <what> admit|show <file> [<person> <place>]: the lead's definition, as the vault answered of it
definition_profile() {
  definition_fields "$1" "$2" "$3" "$DEFINITION_REF" "${@:4}" || return 1
  DEFINITION_PERSON=${DEFINITION_READ[0]} DEFINITION_PLACE=${DEFINITION_READ[1]} DEFINITION_ID=${DEFINITION_READ[2]} DEFINITION_VERSION=${DEFINITION_READ[3]}
  DEFINITION_SEAT=${DEFINITION_READ[4]} DEFINITION_MODEL=${DEFINITION_READ[5]} DEFINITION_MODELS=${DEFINITION_READ[6]} DEFINITION_DIGEST=${DEFINITION_READ[7]}
  DEFINITION_POWERS=${DEFINITION_READ[9]}
  [ -z "${DEFINITION_READ[8]}" ] || echo "the definition ${DEFINITION_ID:0:12} is ${DEFINITION_READ[8]}: the vault makes no new lead from it, and this one's kit is printed all the same" >&2
}
# definition_show <person> <place>: the same, read from the vault as it stands now
definition_show() {
  ask "\`resident show\` of the lead ${1:0:12} at its place on A" "$T/definition.show" oa resident show "$1" "$2" || return 1
  definition_profile "\`resident show\` of the lead ${1:0:12} on A" show "$T/definition.show" "$1" "$2"
}

# ---- WHOSE THE RUNNER IS. HARNESS and ONEIRON_MODEL are the caller's own again when another company is attached: each gets
# back what it was (DEFINITION_HAD) where it still is what the definition made it (DEFINITION_PUT). A function may have made
# the two local to itself before it called, as the moves of tools/m3 do: those go when it returns, and the shell's own were
# never changed. So both are kept by whose variable it was.
# definition_whose <variable>: its name and "shell", when the one in sight is the shell's own; else its name and the call of
# the function that brought its own, the outermost on the stack, by name and line
definition_whose() {
  local i=${#FUNCNAME[@]}
  if ( declare -g "$1=$BASHPID"; [ "${!1-}" = "$BASHPID" ] ); then echo "$1 shell"; return; fi
  while i=$((i - 1)); [ "$i" -gt 0 ]; do case "${FUNCNAME[i]}" in main|source) ;; *) break ;; esac; done
  echo "$1 ${FUNCNAME[i]}:${BASH_LINENO[i]}"
}
! declare -F definition_leave > /dev/null || definition_leave   # this file is sourced again: the caller's own first
declare -gA DEFINITION_HAD=() DEFINITION_PUT=(); DEFINITION_NAME=""
# definition_leave [<company>]: no definition is at hand, and the runner is the caller's own. With a company, its own stays, and
# no other: what is at hand under no DEFINITION_NAME was read by an attach that did not end green, and is nobody's
definition_leave() {
  local v whose
  [ $# = 0 ] || case "$DEFINITION_NAME" in "") ;; "$1") return 0 ;; esac
  for v in HARNESS ONEIRON_MODEL; do
    [ "${#DEFINITION_HAD[@]}" -gt 0 ] || break
    whose=$(definition_whose "$v")
    [ "${!v-}" != "${DEFINITION_PUT[$whose]-}" ] || case "${DEFINITION_HAD[$whose]-}" in
      unset) unset -v "$v" ;;
      own=*) export -n "$v=${DEFINITION_HAD[$whose]#*=}" ;;
      exported=*) export "$v=${DEFINITION_HAD[$whose]#*=}" ;;
    esac
    unset "DEFINITION_HAD[$whose]" "DEFINITION_PUT[$whose]"
  done
  DEFINITION_READ=()
  DEFINITION_NAME="" DEFINITION_ASK="" DEFINITION_REF="" DEFINITION_PIN="" DEFINITION_PERSON="" DEFINITION_PLACE="" DEFINITION_ID=""
  DEFINITION_VERSION="" DEFINITION_SEAT="" DEFINITION_MODEL="" DEFINITION_MODELS="" DEFINITION_DIGEST="" DEFINITION_POWERS=""
  DEFINITION_ONE_KEY="" DEFINITION_UNREAD="" DEFINITION_AT=""
}
definition_leave
# definition_runner: HARNESS is the definition's seat and ONEIRON_MODEL, exported, its model
definition_runner() {
  local v whose
  for v in HARNESS ONEIRON_MODEL; do
    local -n own=$v
    whose=$(definition_whose "$v")
    if [ -z "${own+set}" ]; then DEFINITION_HAD[$whose]=unset
    elif [[ "${own@a}" = *x* ]]; then DEFINITION_HAD[$whose]=exported=$own
    else DEFINITION_HAD[$whose]=own=$own; fi
    if [ "$v" = HARNESS ]; then DEFINITION_PUT[$whose]=$DEFINITION_SEAT; else DEFINITION_PUT[$whose]=$DEFINITION_MODEL; fi
  done
  HARNESS=$DEFINITION_SEAT; export ONEIRON_MODEL="$DEFINITION_MODEL"
}

# ---- THE ATTACH (attach in attach.sh). definition_begun <company>: HOME_STAGES is its file of stages where an attachment of
# it is begun and not finished, and "" where none is. home_open (company_project.sh) makes the file where there is none, so
# it is asked only where one stands, by the name it has now or the one of before
definition_begun() {
  HOME_STAGES=""
  [ ! -f "$FA/.stages/$1.stages" ] && [ ! -f "$FA/lead-$1.stages" ] || home_open "$1"
}
# definition_there <file> <field>...: the file's JSON names there the very place the definition was saved at
definition_there() { python3 -I -c '
import json, sys
d = json.load(open(sys.argv[2]))
for k in sys.argv[3:]: d = d[k]
sys.exit(d != json.loads(sys.argv[1]))' "$DEFINITION_PLACE" "$@" 2> /dev/null; }
# definition_rooted: DEFINITION_AT is the place the definition was saved at when it is the root project's, as `project-frame {}`
# names it, and "" for any other. That is asked only of a place that may be it: the one where the vault took the Owner's
# people.read, told with none (its receipt, in $T/definition.was), or one that names a project. A place drawn with
# `oneiron id` has the same form as the root's and another world, so the form of a place decides nothing
definition_rooted() {
  DEFINITION_AT=""
  definition_there "$T/definition.was" receipt place || [[ "$DEFINITION_PLACE" = *'"project":{'* ]] || return 0
  ask "\`project-frame {}\` on A (the vault's root project)" "$T/definition.root" oa project-frame '{}' || return 1
  unwrap < "$T/definition.root" > "$T/definition.root.json"
  home_text "$T/definition.root.json" place world > /dev/null \
    || { WHY="\`project-frame {}\` on A named no place of the root project, so the definition was not admitted: $(first "$T/definition.root")"; return 1; }
  ! definition_there "$T/definition.root.json" place || DEFINITION_AT=$DEFINITION_PLACE
}
# definition_begin <company>: this run alone makes its file of stages, with the REF in it before anything is asked; one that
# finds the file made since asks nothing. home_open then has it at hand
definition_begin() {
  local made=$FA/.stages/$1.stages
  ( umask 077; mkdir -p "$FA/.stages" && set -C && printf 'ref=%s\nasked_at=%s\n%s' "$DEFINITION_REF" "$(date '+%F %T')" "${DEFINITION_AT:+definition_place=$DEFINITION_AT
}" > "$made" ) 2> "$T/definition.begun.err" \
    || { WHY="$made could not be made, so nothing was asked: $(first "$T/definition.begun.err")"; return 1; }
  home_open "$1" && home_did ref "$DEFINITION_REF" && return 0
  rm -f "$made"; WHY="$made does not keep the stages of $1, so nothing was asked: $WHY"; return 1
}
# definition_ref <company> [<REF>]: what it is asked for; with no REF, the one whose admission an earlier run began and did not
# finish, and never an invitation in its place
definition_ref() {
  local what="the definition asked for $1"
  definition_leave
  [ -f "$FA/lead-$1.made" ] || definition_begun "$1" || return 1
  if [ $# -gt 1 ]; then DEFINITION_ASK=$2
  else
    [ -f "$FA/lead-$1.made" ] || DEFINITION_ASK=$(home_had ref)
    [ -n "$DEFINITION_ASK" ] || return 0
    what="the admission begun for $1 ($HOME_STAGES)"
  fi
  definition_fields "$what" ref "$DEFINITION_ASK" || return 1
  DEFINITION_REF=${DEFINITION_READ[0]} DEFINITION_PLACE=${DEFINITION_READ[1]}
}
# definition_came: who is among the vault's people now and was not before the admission was asked; 1 when they cannot be read.
# They are what shows an agent that was made: agentdef.admit has the core make it, with its Grant, before the vault judges
# the act's own row, by which alone agentdef.made_from names it, and a refusal of that row (scope.audience_wider) leaves the
# agent there; and `resident admit` cuts the new agent's Grant to its place after (hosts/home/src/resident_command.rs)
definition_came() {
  home_call "people.read" "$T/definition.now" people.read null && python3 -I -c '
import json, sys
was, now = ({p[0] for p in json.load(open(f))["people"]} for f in sys.argv[1:])
print(*sorted(now - was))' "$T/definition.was.json" "$T/definition.now.json" 2> /dev/null
}
# definition_admit <company>: LEAD and COMPANY by the version's one admission, or by the one an earlier run was answered.
# COMPANY is the place the definition was saved at, until definition_home says otherwise
definition_admit() {
  local what="the admission of the definition's version on A" person rc came nobody=""
  if [ -n "$HOME_STAGES" ]; then
    [ "$(home_had ref)" = "$DEFINITION_REF" ] || { WHY="an attachment of $1 is begun and not finished, by an invitation or by another definition or version ($HOME_STAGES): nothing was asked"; return 1; }
    person=$(home_had person)
    [ -n "$person" ] || { WHY="$what was asked by an earlier run, which got no profile from it ($HOME_STAGES): it is not asked again. \`oneiron call people.read null\` shows whether it made an agent, by the definition's name; move the file away, and if it did, attach a new version of the definition"; return 1; }
    definition_show "$person" "$DEFINITION_PLACE" || return 1
    DEFINITION_DIGEST=$(home_had digest) DEFINITION_AT=$(home_had definition_place)
  else
    pack_in agentdef && home_call "people.read" "$T/definition.was" people.read null && definition_rooted && definition_begin "$1" || return 1
    oa resident admit "$DEFINITION_ASK" > "$T/definition.admit" 2> "$T/definition.admit.err"; rc=$?
    if [ "$rc" != 0 ]; then
      came=$(definition_came) && [ -z "$came" ] && nobody=yes
      # exit 2: the REF was not taken, and nothing was asked. What is neither refused nor held may still come
      if [ "$rc" = 2 ] || { [ -n "$nobody" ] && grep -Eq '^(resident\.held: agentdef\.admit |refused \()' "$T/definition.admit.err"; }; then
        rm -f "$HOME_STAGES"; WHY="$what was not taken, and made nobody: $(first "$T/definition.admit.err" "$T/definition.admit")"; return 1
      fi
      [ -z "$came" ] || came=" (new among the vault's people: $came)"
      WHY="$what gave exit $rc and no profile: it may have made an agent$came, which is no lead without one, so it is not asked again ($HOME_STAGES): $(first "$T/definition.admit.err" "$T/definition.admit")"; return 1
    fi
    definition_profile "$what answered no profile of it, so whom it made is not known, and it is not asked again ($HOME_STAGES)" admit "$T/definition.admit" || return 1
    home_keep digest "$DEFINITION_DIGEST" && home_keep person "$DEFINITION_PERSON" || { WHY="$what made the agent $DEFINITION_PERSON: $WHY"; return 1; }
  fi
  LEAD=$DEFINITION_PERSON COMPANY=$DEFINITION_PLACE
}
# definition_home <company>: where the lead lives. For a definition saved at the root's place, PROJECT, COMPANY and ROOM of the
# company's own project, with the lead on its lead seat (company_home), and the lead's powers there. For any other, ROOM, the
# one room of the place the definition was saved at, with the lead in it: made now, or standing there already, and then it is
# the one that the refusal to make a second names
definition_home() {
  [ -z "$DEFINITION_AT" ] || { company_home "$1" "$LEAD" && definition_powers; return; }
  PROJECT=""; ROOM=$(home_had room)
  if [ -z "$ROOM" ]; then
    if ask "scope.make_room at the definition's place on A" "$T/rm" oa call scope.make_room --place "$COMPANY" "$M1_MAKE_ROOM"; then
      ROOM=$(room_made "$T/rm") || { WHY="scope.make_room on A did not answer done with a room: $(first "$T/rm")"; return 1; }
    else ROOM=$(sed -n 's/.*(scope\.place_has_a_room): .* holds the room \([0-9a-f]\{66\}\) already.*/\1/p' "$T/rm.err"); [ -n "$ROOM" ] || return 1; fi
    home_keep room "$ROOM" || return 1
  fi
  home_did seated "$LEAD" || home_seat "$COMPANY" "$ROOM" "$LEAD"
}
M2_BOUND='{"holder":{"kind":"Person","id":"@PERSON@"},"role":null,"powers":@POWERS@,"reach":{"At":@PLACE@},"kind":"Ordinary","line_maxima":{},"widens":null}'
# definition_stands: STANDS, the one Grant that stands for the lead, as the vault shows it now: "home", the bound of its
# version At the company's place; "root <id>", the same At the root's; or "none". Whatever else stands was given by somebody
# else: it is named, and neither taken back nor added to
definition_stands() {
  home_call "grant.show" "$T/definition.grants" grant.show null || return 1
  STANDS=$(python3 -I -c '
import json, sys
shown, lead, home, root, powers = json.load(open(sys.argv[1])), sys.argv[2], *map(json.loads, sys.argv[3:5]), sys.argv[5].split()
stand = [g for g, state in shown["grants"] if g["holder"] == {"kind": "Person", "id": lead} and state == "Standing"]
held = [(g["reach"], g["role"], g["kind"], sorted(g["powers"])) for g in stand]
if not held: print("none")
elif held == [({"At": home}, None, "Ordinary", sorted(powers))]: print("home")
elif held == [({"At": root}, None, "Ordinary", sorted(powers))]: print("root", stand[0]["id"])
else: sys.exit("what stands for it is not the bound of its version alone: " + json.dumps(stand))' \
    "$T/definition.grants.json" "$LEAD" "$COMPANY" "$DEFINITION_AT" "$DEFINITION_POWERS" 2> "$T/definition.stands.err") \
    || { WHY="grant.show of the lead ${LEAD:0:12} on A: $(tail -n 1 "$T/definition.stands.err" | head -c 900)"; return 1; }
}
# definition_powers: the bound of the lead's version stands At its project's place, and nothing else stands for it. The lead has
# no key yet, so nobody speaks with what it holds in between. What stands is read before the two acts and after them: a run
# that goes on after a lost answer does only what is still to be done
definition_powers() {
  local STANDS powers
  ! home_did bound "$COMPANY" || return 0
  definition_stands || return 1
  [[ "$STANDS" != root* ]] || home_call "grant.take_back of the lead's powers At the root's place" "$T/definition.back" grant.take_back "{\"grant\":\"${STANDS#root }\"}" || return 1
  powers=$(python3 -I -c 'import json, sys; print(json.dumps(sys.argv[1].split()))' "$DEFINITION_POWERS")
  [ "$STANDS" = home ] || home_call "grant.give of the bound At the project's place" "$T/definition.give" \
    grant.give --call "$HOME_CALLS-bound" "$(fill "$M2_BOUND" PERSON "$LEAD" POWERS "$powers" PLACE "$COMPANY")" || return 1
  definition_stands || return 1
  [ "$STANDS" = home ] || { WHY="grant.give on A answered done, and grant.show does not show the bound of the lead ${LEAD:0:12} At its project's place: $STANDS"; return 1; }
  home_keep bound "$COMPANY"
}
# definition_key <company> <a|b>: the key an earlier run made there for the lead that was admitted. What `key new` answered,
# no private key in it, is kept among the stages before the key is enrolled (definition_keep), and is in $T/key or $T/key.b
# again. The lead is the same person in every run, so a run that goes on makes no key anew: only his own key vouches for one.
# AGAIN, the end of the name of the call that enrols it, is of that key: the same call is told again, and another key has another
definition_key() {
  local kept answer=$T/key; [ "$2" = a ] || answer=$T/key.b
  [ -n "$DEFINITION_REF" ] && kept=$(home_had "key_$2") && [ -n "$kept" ] || return 1
  if [ "$2" = a ]; then [ -e "$KA" ]; else on_b "[ -e $(printf %q "$KB") ]"; fi || return 1
  printf '%s\n' "$kept" > "$answer" && AGAIN=-$(jget "$answer" key | cut -c 3-14)
}
definition_keep() {
  local answer=$T/key; [ "$2" = a ] || answer=$T/key.b
  [ -n "$DEFINITION_REF" ] || return 0
  AGAIN=-$(jget "$answer" key | cut -c 3-14)
  home_keep "key_$2" "$(tr -d '\n' < "$answer")" || { WHY="the key made for $1 on ${2^^} could not be kept in $HOME_STAGES, so it was not enrolled"; return 1; }
}
# definition_half <company>: WHY, when only B's folder stands in the way of a run that goes on: A's is the lead's key, and stays
definition_half() {
  ! definition_key "$1" a || WHY="the key folder lead-$1 on B is not the one kept with the admission begun for $1 ($HOME_STAGES): an earlier run ended red as it made it, and its key speaks for nobody. Move it away on B alone (the one on A is the lead's key), then attach"
}
# definition_refused <answer> <power>: the vault refused the lead's own call, proved by its key, for want of a power that the
# bound of its version does not hold. One that the bound holds and the vault does not give is no answer of a bound
definition_refused() {
  case " $DEFINITION_POWERS " in *" $2 "*) return 1 ;; esac
  python3 -I -c '
import json, sys
d = json.load(open(sys.argv[1]))["data"]
sys.exit(0 if d["word"] == "grant.missing_power" and d["receipt"]["actor"] == {"kind": "Person", "id": sys.argv[2]} else 1)' "$1" "$LEAD" 2> /dev/null
}
# definition_one_key: B's key was refused so, in $T/b.enrol: the lead's one key is A's, and the key made on B, which
# speaks for nobody, is taken away there. DEFINITION_ONE_KEY is then what the last line says of it
DEFINITION_ALONE=" (it has no key on B, the vault's second machine: the bound of its version holds no people.enrol_key, by which a lead enrols one there)"
definition_one_key() {
  [ -n "$DEFINITION_REF" ] && definition_refused "$T/b.enrol" people.enrol_key || return 1
  DEFINITION_ONE_KEY=$DEFINITION_ALONE
  on_b "rm -rf -- $(printf %q "$KB")" || echo "the key folder $KB, whose key speaks for nobody, could not be taken away on B" >&2
}
# definition_bound <a|b> <answer>: people.read was refused to a definition's lead because its bound holds no memory.read: the
# vault named the lead as the one whose key asked, which is what is checked (definition_done says so once)
definition_bound() {
  { [ -n "$DEFINITION_ID" ] || definition_of "${KA##*/lead-}"; } && [ -n "$DEFINITION_ID" ] && definition_refused "$2" memory.read && DEFINITION_UNREAD=$1
}
# definition_pin: DEFINITION_PIN, the two lines of the record that follow what the vault answers
definition_pin() { printf -v DEFINITION_PIN 'definition=%s %s%s\nmodels=%s\n' "$DEFINITION_ID" "$DEFINITION_VERSION" "${DEFINITION_DIGEST:+ $DEFINITION_DIGEST}" "$DEFINITION_MODELS"; }
# definition_made <company>: the record of a lead just admitted, whose place and room may stand in the two lists already; for
# the seat loop, before it, the native host's reference on the Owner's side alone, six fields in a file of mode 600 that is
# put in place whole: not for a definition saved at the root's place, by which that host runs nobody. The stages go when the
# record is there
definition_made() {
  definition_pin
  [ -z "$DEFINITION_ONE_KEY" ] || DEFINITION_PIN+=$'key_on_b=none\n'
  [ -z "$DEFINITION_AT" ] || DEFINITION_PIN+="definition_place=$DEFINITION_AT"$'\n'
  if [ "$DEFINITION_SEAT" = loop ] && [ -z "$DEFINITION_AT" ]; then
    python3 -I - "$FA/lead-$1.resident.json" "$A_VAULT" "$COMPANY" "$LEAD" "$DEFINITION_ID" "$DEFINITION_VERSION" "$DEFINITION_DIGEST" 2> "$T/definition.record.err" <<'PY' \
      || { WHY="the native host's reference of $1 could not be written: $(tail -n 1 "$T/definition.record.err")"; return 1; }
import json, os, sys, tempfile
path, vault, place, person, definition, version, digest = sys.argv[1:]
fd, new = tempfile.mkstemp(dir=os.path.dirname(path), prefix=".lead-", suffix=".resident")
with os.fdopen(fd, "w") as f:
    json.dump({"vault": vault, "place": json.loads(place), "person": person, "definition": definition, "version": int(version), "digest": digest}, f)
    f.write("\n"); f.flush(); os.fsync(f.fileno())
os.replace(new, path)
PY
  fi
  grep -qsxF -- "$COMPANY" "$FA/places" || printf '%s\n' "$COMPANY" >> "$FA/places"
  grep -qsxF -- "$ROOM $COMPANY" "$FA/rooms" || printf '%s %s\n' "$ROOM" "$COMPANY" >> "$FA/rooms"
  printf 'company=%s\nperson=%s\n%splace=%s\nroom=%s\nmade_at=%s\n%s' "$1" "$LEAD" "${PROJECT:+project=$PROJECT
}" "$COMPANY" "$ROOM" "$(date '+%F %T')" "$DEFINITION_PIN" > "$FA/lead-$1.made" \
    && rm -f "$HOME_STAGES" && definition_done "$1"
}
# definition_recorded <company>: its definition as the vault answers now, read at the place its record names for it, and what the
# record alone says: the digest of the lead's admission, and that it has one key
definition_recorded() {
  DEFINITION_AT=$(sed -n 's/^definition_place=//p' "$FA/lead-$1.made" | tail -n 1)
  definition_show "$LEAD" "${DEFINITION_AT:-$COMPANY}" || return 1
  read -r _ _ DEFINITION_DIGEST <<< "$(sed -n 's/^definition=//p' "$FA/lead-$1.made" | tail -n 1)"
  ! grep -qx 'key_on_b=none' "$FA/lead-$1.made" || DEFINITION_ONE_KEY=$DEFINITION_ALONE
}
# definition_reprint <company>: the attached lead's definition by its record; the record's two lines follow what the vault
# answers, set after its other lines, which stay as they are
definition_reprint() {
  local f=$FA/lead-$1.made
  [ -n "$DEFINITION_REF" ] || grep -q '^definition=' "$f" || return 0
  definition_recorded "$1" || return 1
  definition_pin
  [ "$(grep -E '^(definition|models)=' "$f" | tail -n 2)"$'\n' = "$DEFINITION_PIN" ] || printf '%s' "$DEFINITION_PIN" >> "$f"
}
# definition_done <company>: the attach of a definition's lead is green: it is at hand, and names the runner
definition_done() {
  [ -n "$DEFINITION_ID" ] || return 0
  definition_runner; DEFINITION_NAME=$1
  [ -z "$DEFINITION_UNREAD" ] || echo "the lead ${LEAD:0:12} speaks with its key: the vault knew it, and refused it people.read, for which the bound of its version holds no memory.read" >&2
}

# ---- THE KIT (kit in attach.sh). definition_of <company>: its definition is at hand, read by its record when this shell
# has not attached it; a plain company has none (DEFINITION_ID is empty), nor has one whose definition is not read to the end
definition_of() {
  definition_leave "$1"
  [ "$DEFINITION_NAME" != "$1" ] && [ -f "$FA/lead-$1.made" ] && grep -q '^definition=' "$FA/lead-$1.made" || return 0
  definition_recorded "$1" || { definition_leave; return 1; }
  DEFINITION_NAME=$1
}
# definition_told: M2_DEFINITION_TOLD, the kit's line of the lead's definition, M2_DEFINITION_PLAIN, for a seat that has no kit
# of its own, the start of the heading of the vault's plain lines, which names it, and, for a lead that was admitted, what the
# kit's first line says it is (M2_DEFINITION_WHO) and that its key is one (M2_DEFINITION_ONE_KEY)
definition_told() {
  local who="the lead is bound to the saved definition $DEFINITION_ID, version $DEFINITION_VERSION, and keeps the role it was invited with"
  if [ -n "$DEFINITION_DIGEST" ]; then
    who="the lead is made from the saved definition $DEFINITION_ID, version $DEFINITION_VERSION, which gives it what that version's bound allows and no member role$DEFINITION_ONE_KEY"
    M2_DEFINITION_WHO="(an agent, made from a saved definition), " M2_DEFINITION_ONE_KEY=$DEFINITION_ONE_KEY
  fi
  M2_DEFINITION_TOLD="$who; its seat is $DEFINITION_SEAT; its models in the Owner's order are $DEFINITION_MODELS, and ONEIRON_MODEL says $DEFINITION_MODEL (a stamp: it chooses no model)"
  case "$DEFINITION_SEAT" in claude-code|antigravity|codex|grok|sol) ;; *) M2_DEFINITION_PLAIN="no kit is rendered for the seat $DEFINITION_SEAT: these are the vault's plain lines, for its harness to be wired with. MCP config" ;; esac
}
# definition_native <company>: the native host's reference stands, and is this lead's
definition_native() { [ -f "$FA/lead-$1.resident.json" ] && [ "$(jget "$FA/lead-$1.resident.json" person)" = "$LEAD" ]; }
# definition_loop <company>: what the lead of the seat loop is handed: its identity
definition_loop() {
  local native="the reference of its admission, which the vault's native host asks for, is on the Owner's side"
  definition_native "$1" || native="no reference of an admission to it is on the Owner's side, and by this identity alone the vault's native host does not run it"
  [ -z "$DEFINITION_AT" ] || native+=": that host has a lead read its definition at the place it works at, and this one was saved at the root project's"
  printf '%s\n' "attached: the company $1 to the vault ${A_VAULT:0:12}: its lead is the person $LEAD; the company's room is $ROOM, the Owner $OWNER in it" \
    "the company's place: $COMPANY" "$M2_DEFINITION_TOLD" "loop is the vault's own seat: it takes no harness's files, and nothing was started; $native. The lead's identity:"
  python3 -I -c '
import json, sys
model, person, place, room, definition, version, models = sys.argv[1:]
print(json.dumps({"ONEIRON_HARNESS": "loop", "ONEIRON_MODEL": model, "person": person, "place": json.loads(place), "room": room,
                  "definition": definition, "version": int(version), "models": json.loads(models)}))' \
    "$DEFINITION_MODEL" "$LEAD" "$COMPANY" "$ROOM" "$DEFINITION_ID" "$DEFINITION_VERSION" "$DEFINITION_MODELS"
}
# definition_owner <company>: M2_DEFINITION_TOLD, the Owner's own line: where the native host's reference is
definition_owner() { ! definition_native "$1" || M2_DEFINITION_TOLD="the reference of the admission of $1's lead, which the vault's native host asks for (the seat loop), on the Owner's side alone: $FA/lead-$1.resident.json"; }
# definition_kept: KEPT, the ending of the kept kit's name, by the seat of a definition's lead; --vault-host asks for the ssh
# form, which its seat must have
definition_kept() {
  [ -n "$DEFINITION_ID" ] || return 0
  case "$HARNESS" in claude-code) KEPT="" ;; antigravity|codex|grok|sol|loop) KEPT=.$HARNESS ;; *) KEPT=.unrendered ;; esac
  case "$HARNESS:$VAULT_HOST" in *:) ;; codex:*|grok:*|sol:*) KEPT=$KEPT.ssh ;; *) WHY="$NAME is attached, and the seat of its definition, $HARNESS, has no ssh form (codex, grok and sol have one): attach it again without --vault-host for its kit"; return 1 ;; esac
}
