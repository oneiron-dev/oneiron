# core-scope: notes of the builder (notion 3, Scope)

## Built

- **The fixed surface** is unchanged (Moment, Axis, Place, Relation, Window, Sight, ScopeValue, Member, Roster, ParentChain).
  Beside it: `Window::is_inside`, `Sight::is_inside`, and the meet of windows and sights.
- **Step 3, table 1.1, the room** (`room.rs`): `RoomState` (not in, in, out), `RoomMove` (add, set a role, leave, remove),
  `ROOM_LIFE` with the table's rows in order (plus one, TRIAL scope-2). `RoomRoster` is the row body of `scope.room`: the room's
  id, its place, its roles and its change log. Pure moves `make`, `add`, `set_role`, `leave`, `remove` each pass `ROOM_LIFE.go`
  and give the new roster and the one line they add. Who may move is read from the roster (the mover's role) and from the
  `Actor` the Gate hands in (who, human or agent). An agent adding itself is refused (`scope.agent_never_joins_alone`).
  `roster()` gives the fixed `Roster` value of who is in now; `sights_of(who)` gives what membership lets them see.
- **Step 3, table 1.1, the private thread** (`thread.rs`): `ThreadState`, `ThreadMove`, `THREAD_LIFE` (rows 4 and 5, one `Row`
  per move). `PrivateThread` is the row body of `scope.thread`: the thread, its room, its place, its starter, its change log.
  Moves `start`, `add`, `remove` (the starter only, TRIAL scope-4), `leave`; the adder picks full history or from now.
- **The change log** (`log.rs`), shared by both: each line is hashed (`ChangeId`) and names the heads it knew. Its fold gives
  each person's windows, membership now and role. **SP-4**: an add counts only when every leave or remove of that person
  was known to it or knew of it; one made without knowing of it wins and the add gives no window. **SP-3**: a counted add's
  window ends at the earliest end that knew of it. `ChangeLog::merge` is a union of checked lines, so it is the same both
  ways round (tested both ways for a room and a thread). Two roles set at once: the stricter (later in the role list).
  Two open adds at once: the stricter window (the later start). A replay of a line changes nothing.
- **Roles inside a room as data** (`roles.rs`): `RoomRole` (a declared name; may add, may remove, may set a role),
  `RoomRoles` (declared once each through `RegisterBuilder`, ordered from most powers to fewest, with the role given on add).
  `RoomRoles::shipped()` declares `scope.room_role.owner`, `.admin`, `.member` (TRIAL scope-5). Giving a role other than the
  default on add needs the power to set roles.
- **The scope given to a contact** (`contact.rs`): row body `ContactScope` (table `scope.contact`), `give` (the owner only),
  `narrow` (each new sight inside an old one), and `contact_scope_value`, which gives an unknown contact (or one without a
  readable scope) only what is public.
- **The audience rule** (`audience.rs`): `judge_audience(rows, destination roster, contacts named, scope values, at)`. The
  readers are the roster's members open at `at` and the contacts the input names; a value for anyone else is not read. Every
  row and every source must be admitted by every reader. A no is `AudienceRefused` (each reader and row by id, with one of four
  declared words: no value, place, window, level) that turns into one `Refusal` (`scope.audience_wider`) with ids only. A yes is
  `AudienceBound` (destination, moment, readers, rows), for the Gate to commit with the write (A18).
- **The route out** (`route.rs`): `Route { name, carries: [Carry { bound: Place, floor }] }`, `check`, `may_carry`, `sort`
  (rows that travel and rows withheld, so the Gate can send empty text or not call), `check_all`.
- **The stricter of two** (`stricter.rs`): `StrictEnd`, trait `Ranked` (a type says once which end is strict), `stricter`,
  `strictest` (an empty family gives `None`: it adds no term, ILDF2 pin P1), `stricter_by` (for a type that serves both ends,
  such as a band), `strictest_along(ParentChain, value_at)`, and trait `Meet` for Place, Window, Sight.
- **Bands** (`lib.rs`, `level`): public 0, private 1, sensitive 2, restricted 3, unstamped = 2.
- `INVARIANTS` (SP-1 to SP-4), `words` and `words()` (19 words), table names, `kinds()` (as `ScopeKind`, below).
- Tests: 26, all pass. Named after invariants: `sp_1_...`, `sp_2_...`, `sp_3_...`, `sp_4_..._both_ways_round`,
  `sp_4_holds_for_a_private_thread_too`.

## Not built as designed

- **TRIAL[scope-1] A room and a private thread have no place of their own.** DESIGN.md 3.11 and step 2 4.1: the scope value is
  made from "the windows of a room and a private thread", and a `Sight` is a place with a window. But the four keys (world,
  facet, relationship, project) have no key for a room or a thread, and "A room is not a kind of project" (DESIGN.md 3.3), and a
  grouped room may hold outsiders, so it must not take its project's place (a guest would see the whole project). Built: the
  room's place is handed in when it is made and stored in its row; a thread has a place of its own, apart from its room's. The
  tests put the room's id on the relationship axis; that axis is today a set of relationships (see "For the lead"), so this is
  a stand-in, not an answer. The design must say which axis, or a fifth key, names a room.
- **TRIAL[scope-2] "Out" of a room has no way back.** Step 3 1.1: the room's add starts at "not in the room"; leave and remove
  end in "out", and no row leaves "out". The thread's add starts at "not in the private thread (never added, or out)". Built: one
  more room row, out, add, in, read as the thread's row says. Today's code lets a person join again.
- **TRIAL[scope-3] Making a room is not in the table.** Built: `RoomRoster::make` writes the maker's add as the first add,
  with the first role of the room's roles and the full history. Starting a private thread does the same for the starter. Who
  may make a room is not Scope's (Grant judges it).
- **TRIAL[scope-4] Who adds to a private thread.** Step 3 1.1 says "the thread's starter, at any time" and quotes his words
  "you can add and remove ppl anytime". The accepted page says "Anyone in the thread, and the vault's owner or admin, can add
  or remove people at any time", and RT-ADD refines who chooses the history (an Admin from outside adds from now, the Owner
  from outside may give full history, logged and told). Built as step 3 (step 3 wins). Step 3 reads his words narrower than
  the page does; it should be checked.
- **TRIAL[scope-5] The powers of each room role.** The design says "a member whose role in the room allows it" and names no
  roles and no powers. Built from today's code (`RoomRole` Owner, Admin, Member; the shipped room policy lets only the owner
  set roles): owner adds, removes, sets roles; admin adds and removes; member adds (an agent is added "by a mention", which any
  member can make). The table is data and can be handed another.
- **TRIAL[scope-6] A from-now reader and older rows.** DESIGN.md 3.11 puts the "from now or the full history" window inside the
  audience rule, and `ScopeValue::admits` checks the moment a row was written. So a reply that quotes a message from before a
  from-now member joined is refused in that room. The accepted page says "No extra filter by other members' join times
  applies: an agent that already knew something may tell a newcomer, as a person would" (ARCH-0006a `#agent-room-history`).
  Built strict, as the design says. If the page is meant, the audience rule should compare place and band only, and leave
  windows to reads.
- **TRIAL[scope-7] "What is public" has no place.** Seam 4 and ILDF2: "Unknown contact → empty clearance → public-only". A
  public row is one with a positive public stamp (band 0); the docs put exposure on a facet. A sight needs a place. Built:
  `contact_scope_value` takes the places whose band-0 rows anyone may see, from the Gate. Which places those are (every world
  of the vault? not a private one?) is not said; it touches C-01 and C-07.
- **TRIAL[scope-8] `floor` is named the other way round from the docs.** Asked by the lead; the answer is under "Trial
  points".
- **TRIAL[scope-9] SP-4 is carried for one person only.** Step 3 says SP-4 is "in the manner of GR-3", whose second half
  reads "a use made without knowing of a take-back does not count once the two meet". Built: only a person's own add and
  remove meet. If bob is removed on one machine while, on another, bob adds cat and cat adds dan, after the merge bob is out but
  cat's add (if no remove of cat met it) and dan's add still count (the test shows dan stays in). Carrying GR-3 whole needs the
  mover's own membership judged at each line against the merged log; that is a larger fold, and the table does not ask for it.
- **TRIAL[scope-10] A chain of parents and a graph.** Asked by the lead; the answer is under "Trial points".
- **The member list is not stored beside the log.** Step 3 says the add writes "the member in the room's member list, and a
  line in its change log". Built: the list is the fold of the log, given by `roster()`. Stored apart, a merge could leave the two
  disagreeing. No mark in the code: the row is the log.

## Trial points the lead asked for

1. **What cannot be written without naming a notion above Scope.** Each was solved by a value of Scope's own type handed in,
   so nothing names an upper crate, but each is a place where the rule is only as good as the Gate's value:
   - whether the mover is a human or an agent (People): `Actor.kind`;
   - whether the giver of a contact's scope is the owner (Grant/People): `Giver.is_owner`;
   - who is at the other end of an address (Memory's contacts): the `contacts` of `judge_audience`;
   - each reader's scope value (Grant, Project): handed in; Scope only gives the room and thread sights and the contact value;
   - a home room's roster (Project), and the vault's roster (Grant): handed in as `Roster`;
   - "an agent is added by a mention or by a task given to it there": the mention is the talk pack's and the task the tasks
     pack's; Scope can refuse only the self-add. The Gate must check that an agent's add comes from one of them;
   - "who is present" (SP-1) is the Gate's runtime knowledge; not built here (see "Invariants not tested here");
   - the world's choice of routes (a signed choice stored elsewhere): the Gate makes the `Route` value;
   - the Store's `KindDecl` (the Store stands after Scope in the order, so Scope cannot name it): `kinds()` gives `ScopeKind`
     for the Gate to turn into `KindDecl::new(kind, table, Shape::Table)`;
   - the vault owner as the implicit owner of every room (today's code), and what Owners and Admins see and do of a private
     thread (N22): both need the vault's standing (People/Grant) as a value; not built (see "Left to build").
2. **Does "a chain of parents" fit a graph of projects?** As a set, yes: every ancestor once, and "the strictest wins" is taken
   over all of them (`strictest_along`, tested with a diamond). Three gaps: (a) an ancestor reached by two paths of different
   length has two distances and the type does not say which is kept; (b) `nearest_first` orders equal distances by the order
   they were put in, so two machines that build the chain in another order give another order: any rule "the nearest wins"
   (a Setting) is not deterministic for two parents at the same distance, and must be "the strictest of the nearest" or the
   chain must be sorted by id; (c) a `Place` cannot say one project is under another: the project axis is one id or the
   whole, so a sub-project's place is apart from its parent's (test `a_sub_project_is_not_inside_its_parent_by_place`). So
   a sight at a parent project shows nothing of a sub-project, and narrowing along parents must always go through the chain,
   never `is_inside`. Whether a reader of a project sees its sub-projects is then a rule nobody holds yet.
3. **What `floor` must be for the docs' rule.** The docs' rule: a row is shown to a reader when it carries a positive public
   stamp or sits under the reader's clearance; an unstamped row reads at "the unstamped floor, band 2"; bands are public 0,
   private or internal 1, sensitive 2, restricted 3 [doc, DEC-0006 `#unstamped-claims`; ONE-1592-ILDF2 Tier A note; code
   `source_trust.rs:116, :224-235`]. So `Sight.floor` must be the **highest band the reader is cleared for** (the docs say
   "ceiling" or "clearance"), compared `level <= floor` as the fixed `admits` does; the stricter of two is the lower; public must
   be 0 and a row with no stamp must be handed in as 2, never 0 ("absence never reads public"). The docs' own "floor" is a
   property of the row, twice over: the unstamped floor (a band), and the read-lineage floor (a set of sources that only grows,
   Memory's, choice C11). The field name invites the wrong reading. Tier A (an off-record session, owner-marked rows, an
   unreadable band) is no band: it withholds from everyone but the owner, and must be Memory's before a band is compared.

## Open questions and choices marked

- OPEN[S1-Q1] (`room.rs`): the roster is core under either answer; under A the talk pack asks for these moves.
- OPEN[C-01] (`room.rs`): a project's default world would give a room's world.
- OPEN[C-07] (`lib.rs`): when a new subject is a world or a new vault changes what `Place::world` names, here only.
- CHOICE[C9] (`contact.rs`), CHOICE[C26] (`contact.rs`: nothing built; a link's holder is an unknown contact),
  CHOICE[C10] (`room.rs`), CHOICE[C11] (`audience.rs`), CHOICE[C27] (`route.rs`), CHOICE[C59] (`log.rs`).

## Invariants not tested here

- **SP-1**, its "who is present" half: presence is not stored (SESSION keeps runtime presence only) and the Gate knows it at
  the moment of a turn. What is tested: the audience follows the roster at each call and keeps nothing.
- **SP-4** between two real machines (Replica carries the lines, the Gate merges): tested here as the pure merge both ways.
- **SP-3** in a read: that Memory's read honours the window is Memory's; tested here are the sights Scope makes.

## Left to build

- What Owners and Admins see and do of a private thread (N22, ARCH-0006a `#private-thread-oversight`): the five metadata fields,
  ask to join, walk in from now with a notice, delete, the Owner's open of the full history; and agents by role.
- The vault owner as the implicit owner of every room (today's code), and a room's facet that limits what agents read there
  and never the Owner (N23); a shared world keeping the privacy settings of the vault that owns it (N24).
- The read side of a room: today's `room_scope(roster) -> Scope`, the meet of the present parties' clearances (ILDF2), which
  says what a turn in a room may draw on. The `Meet` trait is there for it; the rule was not asked for here.

## Lifted

Nothing lifted as code. Read and followed: the room roles `RoomRole` (`crates/oneiron-store/src/conversation_body.rs:35`), the
shipped room policy (`crates/oneiron/src/gate/room_policy.rs:221-245`), the membership windows and history choice
(`crates/oneiron/src/conversation/membership.rs:596-660`), the bands (`crates/oneiron-store/src/write_envelope/claim_body/source_trust.rs`).

## For the lead

- The Gate must: write `scope.room`, `scope.thread`, `scope.contact` from the moves' `roster` (or one row per `line`, if lines
  should travel apart; the merge is a union either way); declare the three kinds from `kinds()`; make each reader's scope value
  from their Grants plus `RoomRoster::sights_of`, `PrivateThread::sights_of`, and for a contact `contact_scope_value`; give the
  owner a value that admits every band of every world (ILDF2 P1: the owner adds no term); hand in a room's place when it is made;
  commit `AudienceBound` with the write; check `Route` before every call that leaves and before each fallback; check that an
  agent's add comes from a mention or a task.
- Fixed items that do not fit the design (not changed): `Sight.floor` should be named `ceiling` (scope-8). `Member` holds one
  window, but a person who left and came back has several; `Roster` lists who is in now and `sights_of` gives every window.
  `Axis` is one id or the whole, but today's relationship key is `all` or a sorted set of ids, where `[]` means nobody
  (LIFT-MAP 12); the fixed `Axis` cannot hold a set, so a row about two relationships has no place. `ParentChain` needs a rule
  for two paths and for equal distances (scope-10).
- No outside crate added.

## Size

Code 1,606 lines, tests 638 lines (`src/*.rs`, 2,244 together). Last `cargo check -p core-scope` after a change: 0.2 s (5.4 s
with the dependencies the first time); last `cargo test -p core-scope` after a change: 0.5 s (4.7 s the first time).
