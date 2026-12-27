# core-scope: notes of the builder (notion 3, Scope)

cut-tests-only | ORDER | light | Row `cut-core-items-only-tests-call`, 23 Dec 2026: no product code called these, only tests, so they are gone with what only they used: `relation_along`, `with_notice`, `restamp`, `is_nobody`, `of_axis`. A line below that names one tells how it was; the code stands in the history at 461504815.

`cargo check -p core-scope` after a warm one-line edit: 1.00 s | `cargo test -p core-scope`: 1.36 s | lines of Rust: 4,955

(`tools/crate_seconds.sh core-scope` at the last code commit of the fan-out's fourth Memory run, on the builders' host at 5 jobs, beside other builders, load average over 50. At the end of the second core wave's run on a plain table's reader rule: 0.22 s, 1.03 s, 4,925 lines. Before it: 0.23 s, 1.18 s, 4,830 lines.)

- scope-fo-1 | CROSS-NOTION | medium | "a sealed row is sealed from everyone else": besides an Owner, the WRITER of a row at the sealed band opens it (`reader::sealed_row_opened_by_its_writer`; the fan-out's need CLIP-N4). The rule reads the reader's NAME, so it is asked with ONE reader's own value, once for every reader an answer reaches, and never with a value met into one (`met_into_one` keeps the caller's name). `reader_scope` is unchanged: nobody but an Owner is given a sight at the sealed band. Which row is a reader's own, and that a row sealed by its lineage is not, is the caller's (Memory's) to say.

(`tools/crate_seconds.sh core-scope` at the end of the sixth run of the core wave, on a shared build machine at 4 jobs; the whole workspace checks again in 2.56 s. At the end of the fifth run: 0.28 s, 1.08 s, 4,575 lines (by this run's count 2,839 above the test modules, `test_values.rs` counted with the tests). At the end of the fourth run: 0.28 s, 1.45 s, 4,305 lines, of which 2,512 above the test modules; at the end of the third run: 0.41 s, 1.02 s, 4,051 lines, of which 2,380 above the test modules by the same count; at the end of the second: 0.25 s, 0.85 s, 3,739 lines.)

## Second core wave: who reads a row of a plain table (need G95)

One line per point: `id | kind | weight | one line`.

- cw2s-1 | CHOICE | medium | `reader::plain_row_readable` judges ONE reader and one row from values; the Gate asks it for every reader an answer reaches. A value met into one keeps the caller's name, and the subject rule reads that name, so a met value must not be handed in.
- cw2s-2 | CHOICE | medium | "Whoever may read the rows it names as sources" is the reader rule in full (`readable`): the row's own place and every source. A row under that rule that names no source is the Owner's alone.
- cw2s-3 | CHOICE | medium | "The Owner" is told from values alone: the one scope that reaches the sealed band of the row's place. The subject is the reader the value names, with at least one sight (SC20); the subject need not hold a sight of the row's place.
- cw2s-4 | CROSS-NOTION | light | The subject a row names is an id the Gate hands in (`core_rows::store::subject_of_key`); whether a person's reader id and the id in a key are one id is People's and the Gate's to settle.

## Core wave, sixth run: the roster rows written from the fold

**The rows of rosters in a rooted vault.** The Gate's fold counts Scope's four signed kinds into `acts::Rosters`, and a body in a rooted vault writes no roster row (its change leaves as a signed act). Until this run nothing wrote a roster row from `Rosters`, so a room made in a rooted vault could not be read. Built in `roster_rows.rs` (re-exported in `acts`):

- `acts::rewrite_rows(view, &rosters) -> Batch`: the rows of `scope.room` and `scope.thread` exactly as `rosters` holds them. A row is put only where the one in `view` differs in kind, place or body (or none is there); a row of a roster `rosters` does not hold is deleted. Every put and delete expects the row as `view` shows it (`Expected::Absent` or `Expected::Version`), so a batch worked out on a moment that has passed is refused at the commit, not applied over a newer row.
- `Rosters::from_rows(view) -> Result<Rosters, Refusal>`: for a vault with no root, the rooms and threads read back from the rows a body wrote. Each row goes through the strict reader of its form and must sit under its own roster's id (`scope.other_roster` otherwise); a row that does not read is refused, not passed over. `carried` stays empty: no act is signed there.
- Two values the fold hands in beside the proved mover (`acts::Mover`), read from the act: `Rosters::room_place_of(&act)` (the place of the room a room line is about: where the Setting `scope.room.agent_joins_by_itself` is read) and `acts::erasure_in(&act)` (the person an erasure line names: the one person the Gate asks People about before it hands `erased`).
- `KIND_ROOM_ROSTER` and `KIND_THREAD_AUDIENCE` name the two kinds once; `kinds()` uses them.

roster-rows-1 | CONTRACT-GAP | heavy | The fold's call: in a rooted vault, after Scope's acts are counted, the fold joins `rewrite_rows(view, &folded.scope)` to its batch, `view` being the unnarrowed moment the batch is applied on. The promise is held by `roster_rows::tests::the_rows_rewritten_from_the_fold_are_the_same_in_every_order_of_arrival` (a graph of one room and two threads written by three keys without knowing of each other, every order of arrival: the same rows, a second rewrite is empty, and `from_rows` reads back the same rosters) and `every_roster_the_fold_holds_has_its_row_and_no_other_row_stays` (a stale moment: one put for the room that moved on, none for the threads that did not, one delete for a thread the state does not hold). Each mend was taken out once and its test failed.
roster-rows-2 | CROSS-NOTION | medium | `Mover::erased` is `Some(p)` only when `erasure_in(&act) == Some(p)` and People's part counted an erasure of `p` among the acts this act was written after. People's part does not yet say that (the Gate's line BGF-8 b); Scope offers the person to ask about, not the answer.
roster-rows-3 | CROSS-NOTION | medium | `Mover::agent_joins_by_itself` is the Setting `room::SETTING_AGENT_JOINS_BY_ITSELF` in force at `rosters.room_place_of(&act)` (the room's own place; its declared default where no row is set), as the fold stands at that act. Scope reads it only for a room line that adds the agent who signs; for every other act its value changes nothing (BGF-8 c).
roster-rows-4 | ORDER | light | `rewrite_rows` scans both roster tables at every call: the work is the number of rosters, not the number of changed ones. A fold that knows which rosters an act changed can hand a `Rosters` of those alone only together with a view narrowed to them, or the others would be deleted; not built, the measure comes first.

Second reader's lines on the fifth run (`thread.rs`, `room.rs`, `acts.rs`, `two_threads.rs`): the two LOW lines are taken (one `test_values::person(Id)` for the mover of the fold's tests, the local copies in `acts.rs` and `two_threads.rs` gone; `two_threads.rs` calls the shared `human(id(..))`). Not taken: HIGH `thread.rs:140` (a row's thread is `OPEN[scope-thread-of-a-row]`, which this run's brief keeps open and the seam unchanged), MED `room.rs:83` and MED `acts.rs:181` (bytes of the form before the seed; no vault holds them).

## Core wave, fifth run: two threads at one place, the seed of a making, the table of old-fix properties

**Two private threads of one room at one place.** A place has four axes and none is a thread. `start_in` compares a thread's place with its room's only (it is handed no list of the other threads), so two threads of one room may sit at one place and hold different people. Until this run a thread's sight was the bare place, and whoever looked a roster up by that place found the first thread there: a reader of one thread could be judged by the other thread's audience. Mended inside this crate:

- A sight on a private thread names the thread: `thread::ThreadSight` holds the thread's id beside the sight, and gives the sight out only for the thread it names (`ThreadSight::in_thread`; `thread::sights_in_thread` over the sights of every thread a reader is in). `PrivateThread::thread_sights_of` makes them.
- A thread's audience is read by the thread's id, never found by a place: `PrivateThread::of_thread(thread, bytes)` reads the stored row under that id and refuses a row that holds another thread (`scope.other_roster`). In the fold, `Rosters::threads` is keyed by the thread's id.
- The fold holds one roster for each thread: a thread's id is the fingerprint of its start, so a second roster under the id of a thread (another place, another starter) is refused (`scope.log_line_altered`) and the part stays as it was.
- Tests, in `src/two_threads.rs`: `two_threads_of_one_room_with_different_rosters_never_share_a_reader`, `the_fold_holds_one_roster_for_each_thread_and_refuses_a_second_bound_to_the_same_thread`, `the_release_of_a_threads_five_facts_gives_no_sight_of_its_rows`.

What this run could not close, and marked:

- `// OPEN[scope-thread-of-a-row]` (`thread.rs`): a row carries a place and no thread. The design has no sentence for which private thread a row at a shared place was written in. With the sight named, the Gate keeps two threads apart by the destination of the call; someone who is in both threads still carries a row of one into the other through their own sight, because the row does not say which thread it is of. Either a row names its thread, or a thread's place is allocated so that no two threads share one: that is a sentence of the design (chapter 6, "Private threads and who sees them").
- `// TRIAL[join-scope-12]` (`thread.rs`): `PrivateThread::sights_of`, the sights without their thread, stays for the Gate's reader, which calls it today. Through it two threads at one place are one. It goes when the Gate calls `thread_sights_of`.

For the Gate's builder (the three calls):

1. The reader's scope (`core-gate-read/src/judge.rs`, the loop over the thread table): collect `thread.thread_sights_of(&holder.id)` apart from the plain sights, and for a call in the thread `t` add only `core_scope::thread::sights_in_thread(&thread_sights, &t)`.
2. The destination's roster (`core-gate-read/src/judge.rs`, `destination_roster`): the frame names the destination's id, and a thread's roster is `PrivateThread::of_thread(&t, &row.body)?.roster()`, with `row` the row of `TABLE_THREAD` under the key of `t`. No scan, no comparison of places.
3. The bodies that make a room and start a thread: `RoomRoster::make_seeded(place, roles, &maker, at, Some(call))` and `PrivateThread::start_seeded(&room, place, &starter, standing, at, Some(call))`, with `call` the id of the body's call (`ActContext::act`).

**The seed of a making.** A room's id was the fingerprint of place, role table, maker and moment, a thread's of room, place, starter and moment: two makings by one maker in one moment of the clock were one roster. `RoomRoster::make_seeded` and `PrivateThread::start_seeded` take the id of the call that makes the roster as a seed: it is known before any act is signed, the same on a retry of the call, and different for two calls. The seed is the last field of the stored roster and part of the id's fingerprint; the fold makes a roster anew with the seed its head carries, so a head that carries a seeded id without its seed is refused. A making without a seed keeps the id it had (`make_at`, `start_in`). The field is always written: a roster's row is a positional form, where a field left out cannot be read back. Test: `acts::tests::two_makings_in_one_moment_are_two_rosters_when_their_calls_differ`.

**The property of one making** (`a_roster_is_one_making_in_every_order_of_arrival`) now runs over a graph of the shape a vault's log takes: every act is written after an act of the log, and the numbers of one key rise by one along its own ancestry, so the acts written without knowing of each other are by three keys of one mover.

Small: the notes of the four kinds name the checked makings; one `test_values::human` for the fold's tests; the mailbox fixture is put together from labels, so no text of the test has the shape of a host.

## Old-fix properties

The thirty properties of the old engine's fixes that brief 04 names (SC1 to SC30), each with the test that holds it here, or the line why it fell away. A test's doc comment or name carries the id.

Held by a test of this crate:

- SC1: `sp_1_what_a_room_may_show_is_worked_out_from_its_roster_at_each_read`, `sc_6_the_scope_of_an_audience_admits_a_row_exactly_when_the_audience_rule_lets_it_be_shown`.
- SC2: `t1_a_line_of_a_roster_is_a_signed_act_and_the_acts_fold_to_the_same_log_on_every_machine`, `members_move_as_their_role_allows`, `a_roster_is_one_making_in_every_order_of_arrival`.
- SC3: `two_threads_of_one_room_with_different_rosters_never_share_a_reader`, `anyone_in_the_thread_the_owner_or_an_admin_adds_and_removes_and_from_outside_five_facts_show`.
- SC4: `sp_3_someone_removed_is_shown_nothing_written_after_the_removal`, `a_reader_added_from_now_is_refused_what_was_written_before`.
- SC5: `sc_5_an_erased_person_is_never_restored_by_a_late_add_both_ways_round`.
- SC6: `sc_6_the_scope_of_an_audience_admits_a_row_exactly_when_the_audience_rule_lets_it_be_shown`.
- SC7, SC8: `sc_7_the_met_scope_admits_exactly_what_every_reader_admits`.
- SC10, SC12, SC13, SC14: `ni_1_what_a_reader_may_not_read_does_not_reach_it_and_does_not_change_what_it_gets`.
- SC15: `sc_22_a_row_is_born_where_its_act_sits_or_at_its_kinds_default_and_else_not_at_all` (where a row was written is another type than what a read is bounded by).
- SC16: `sc_16_someone_more_present_narrows_what_a_turn_may_draw_on_and_never_widens_it`, `a_row_travels_only_where_its_world_and_band_allow_and_again_before_a_fallback`.
- SC17: `sc_17_a_kept_result_is_served_only_while_its_row_and_every_recorded_source_are_still_readable`.
- SC18, Scope's own writes: `the_fold_holds_one_roster_for_each_thread_and_refuses_a_second_bound_to_the_same_thread` (the mover is judged at the roster before anything changes; a refused act leaves every roster as it was). The other half fell to the Gate: a write of another notion's rows is authorised at every place it touches in the Gate's commit (`core-gate`), in one transaction of the Store.
- SC19, Scope's half: `ni_1_what_a_reader_may_not_read_does_not_reach_it_and_does_not_change_what_it_gets` (one admission for every row asked, wherever it was taken from). The overlay itself is no crate's now: `core-store` held the one there was (`overlay.rs`, an off-record stretch over one moment of the store) until 23 Dec 2026, when it was cut because nothing opened one.
- SC20, SC24: `all_a_set_and_nobody_are_three_keys_and_a_set_is_sorted_once`, `the_meet_of_two_relationship_keys_holds_exactly_what_both_hold`.
- SC21, SC23: `t6_a_place_compares_along_the_chain_of_its_own_project_and_of_no_other`, `t6_an_ancestor_reached_by_two_paths_stands_once_and_the_order_is_the_same_on_every_machine`.
- SC22: `sc_22_a_row_is_born_where_its_act_sits_or_at_its_kinds_default_and_else_not_at_all`.
- SC25, SC27: the tests named `sc_25_` and `sc_27_` in `addressed.rs`.
- SC26: `a_row_of_unproved_sources_reaches_nobody_and_the_owner_is_no_exception`.
- SC28: `the_release_of_a_threads_five_facts_gives_no_sight_of_its_rows`, for the one named exception Scope gives (a private thread's five facts, shown to the vault's Owner and Admins). The old fix itself was about a mechanism that no longer exists: a read exception that lifted one named restriction (a row held for legal non-use). The new design has no such restriction and no exception by name; when a notion brings one, Scope's part is one line in `reader::readable`.

Held by a type and no test of its own:

- SC11: `reader::readable` gives only admitted rows, so ranking, counting and paging have nothing else to work on; the continuation is the Gate's.
- SC30: `reader::Asked::body` may be a key; a body is loaded only for a `Readable`.

Fell away:

- SC9: another crate holds it. The Gate (`core-gate-read`) makes the reader's scope and serves the rows from one snapshot of the Store for each call; Scope is handed values of that one view and reads nothing itself.
- SC29: it was about a mechanism that no longer exists. The old engine kept worlds and facets as records with a move that retired them (old `crates/oneiron/src/workspace_roster/project/`). In the new core a world and a facet are ids on the axes of a place (`core_rows::scope::Place`); nothing retires one, so no retirement has facets to take along. If a world becomes a record with a life (`OPEN[C-07]` in `lib.rs`), the property comes back with that record's owner.

Through the real Gate the properties of the twin-vault harness (SC3, SC4, SC10 to SC15, SC19, SC27) are the Gate's builders' to hold; here they are held over values.

## Core wave, fourth run: the fold of rosters mended before the Gate wires it

No live path reaches `acts::RosterActs` yet. A second reader found five heavy faults in it and beside it; each is mended
here, with the test that holds it.

- **What a line knew comes from its act's whole signed ancestry** (`acts.rs`, `Carried`, `Rosters::after`): the part keeps,
  for every act that counted, the line it carried and the counted acts of Scope it was written after. The walk goes from an
  act's parents, and from the acts the Gate hands in (`Mover::before`), through Scope's acts of every other roster, and
  stops at the nearest acts of the roster asked for. Before, an act of another roster between two acts of a room hid what
  lay behind it. Test: `what_a_line_knew_is_found_through_the_acts_of_another_roster`.
- **A roster is one making** (`room.rs`, `RoomRoster::id_of`, `make_at`; `thread.rs`, `PrivateThread::id_of`, `start_in`):
  a room's id is the fingerprint of its making (place, roles, maker, moment), a thread's of its start (room, place, starter,
  moment). The fold makes the roster anew and refuses a head that differs in anything, so two acts that make one id carry
  one roster and the first to arrive chooses nothing; a making written after an act of the same roster is refused. The id
  of the making ACT cannot bind the roster: the act's id covers its payload, which carries the roster's id. Property:
  `a_roster_is_one_making_in_every_order_of_arrival`.
- **The room is proved for every starter** (`thread.rs`, `start_in`): a thread is started in a room the start's act was
  written after, for the vault's Owner too; the Owner's standing only stands in for being a member of it.
- **A thread's place shares no row with its room's** (`thread.rs`, `start_in`): not inside it, not covering it, not
  crossing it. Test: `a_thread_is_started_in_a_room_its_starter_knows_at_a_place_that_shares_nothing_with_the_rooms`.
- **SC27 holds for every source** (`reader.rs`, `Source`, `Sources::Proved`; `addressed.rs`, `readable_addressed`): a source
  carries who it is addressed to, and a row made from an addressed source reaches nobody that source shuts out. The plain
  `readable` and `kept_result` know nobody an address is for: such a row is absent there.
- Lighter: an Admin's move in a thread stands on the vault standing for everything an Admin may do from outside it
  (`PrivateThread::footing`); one list of the powers a line asks, for the moves and the fold (`room::powers_for`);
  `kept_result` asks no row of a reader with no sight; `AddressKey` is made only by its rule (no `Deserialize`);
  `Changed::as_act` gives the kind and payload of the signed act that carries a change.

The join, for the Gate: `RosterActs.fold_act(&mut Rosters, &ActParts, &Mover)` for the four kinds of `RosterActs.kinds()`;
acts are folded after their signed ancestors; `Mover::before` holds the counted acts of Scope (`Rosters::counted`) reached
from the act's parents through acts that are not such. A body makes its move (`RoomRoster::make_at`,
`PrivateThread::start_in`, `add_by`, `set_role_by`, `remove_by`, `leave`, `join_by_itself`, `erase`) and calls
`Changed::as_act` on what it gives.

Where a stopwatch or a counter will hang: `Rosters::after` (acts visited per fold); `ChangeLog::fold` (lines per fold, the
hottest loop of a roster read); `ChangeLog::ancestors` (passes per log); `reader::readable_where` (rows asked and rows
given, as two counts the Gate keeps to itself); `RosterActs::fold_act` (acts refused, by word).

Points, in the fixed form `id | kind | weight | one line`:

- core-scope-w4-1 | CROSS-NOTION | heavy | The fold reads an act as written after nothing of a roster when its parents of Scope's kinds have not been folded yet: the Gate folds an act after its signed ancestors, and hands in as `Mover::before` the counted acts reached through acts of other notions and through refused acts of Scope's kinds.
- core-scope-w4-2 | CONTRACT-GAP | medium | One maker, one place, one role table and one moment are one room; one room, place, starter and moment are one thread. Two such rooms at once need a seed chosen by the caller in the stored form; the design has no sentence for it.
- core-scope-w4-3 | CROSS-NOTION | medium | A thread's place shares nothing with its room's; that no other roster sits at that place is not seen from the values handed in. The one who allocates the place holds that.
- core-scope-w4-4 | CROSS-NOTION | medium | A kept answer made from an addressed source is not served again: `kept_result` is not handed who the read stands for. It is closed, not open.
- core-scope-w4-5 | CONTRACT-GAP | light | `FoldRule::ends` is not answered for Scope: a removal travels in the kind of every line of a roster, so the kind alone does not say that a membership ends.
- core-scope-w4-6 | SILENT | light | `Rosters::after` walks the acts of other rosters between an act and the nearest acts of its own roster, once per fold.

## Core wave, third run: what was added, and the points found

- **What a line knew is what its act was written after** (`acts.rs`, `log.rs`: `ChangeLog::as_proved_for`): a line's own
  list of the lines it knew is no longer taken as its history. The fold keeps, for every act it folded, the line that act
  carried (`Rosters::carried`); for a new act it takes the lines of the roster carried by the act's signed parents
  (`ActParts::parents`) and by the acts the Gate hands in as reached through acts of other notions (`Mover::before`), with
  every line before those. The line must name exactly the heads of that log, and the move is made anew on it. A line that
  leaves out a removal its writer's act was written after is refused (`scope.line_knew_otherwise`), and so is a line in an
  act written after nothing of the roster.
- **Each line records what its mover stood on** (`log.rs`, `Basis::{Roster, Outside}`, part of the line's id): the mover's
  own place and role in the roster, or a standing proved outside it (the making, the vault's Owner or an Admin, the Setting
  that lets an agent join by itself, People's erasure). The replay of a signed act works the basis out again, so a line
  cannot claim one its mover did not have.
- **GR-3's second half follows role changes too** (`log.rs`, `ChangeLog::fold`, `RoleRules`): an add or a role set that
  stood on the roster counts only while, over the lines before it THAT COUNT, its mover is in and holds a role that may
  write it. So an add that needed a promotion falls when the promotion falls; an add the mover's own role allowed stands. A
  line that stood on a standing outside the roster does not fall with the mover's place in it.
- **A roster is made by one act** (`acts.rs`): a second making of the same room or thread, by another maker or at another
  moment, is refused (`scope.other_roster`); a replay of the first changes nothing.
- **A private thread is started by someone in its room, at a place apart** (`thread.rs`, `PrivateThread::start_in`): the
  fold of the starting act reads the room as that act knew it; the starter is in it there, or is the vault's Owner; and the
  thread's place is not inside the room's (`scope.thread_place_in_room`).
- **No key of the mail channel holds a text that is no mailbox** (`address.rs`): `AddressKey::of` gives the refusal.
- **A kept answer is served whole or not at all** (`reader.rs`, `kept_result`): every row recorded with it, and every
  source of each, is readable to the reader now, or the answer is absent.
- **Who an audience names, and who an addressed row is for** (`addressed.rs`; SC25, SC27; built from the old code's cases
  under `CHOICE[SC25]` and `CHOICE[SC27]`): `named` (a named person brings each live pen anchored to them once, under the
  pen's own id; a pen named alone brings neither its person nor its siblings); `Addressed::is_for` (bound recipients, roles
  held at the read, recorded exclusions first) and `readable_addressed` (the address narrows the reader rule, widens nothing).

Sentences the design lacks (for the design, not decided here):

- **The relationship key.** Is a row keyed "all" on the relationship axis read under every single relationship (the old
  engine's reading: "its relationship key is all or holds the active relationship"), or only by a reader whose sight is the
  whole axis (the reading of `Place::is_inside` today)? When that is said, the key as a set takes the place of the axis's one
  id, and `relationship.rs` moves to the seam as it is.
- **SC25.** "An audience that names a person names that person and each live pen anchored to them, each once under its own
  id; an audience that names a pen names that pen alone."
- **SC27.** "A row may be addressed: it then reaches only the readers bound to it when it was written and whoever holds a
  role it admits at the read, never a reader it excludes, and always inside what the reader rule gives." The design must
  also say where the address is kept (on the row beside its place, or with the pack that wrote it) and who may exclude.

Points, in the fixed form `id | kind | weight | one line`:

- core-scope-w3-1 | CROSS-NOTION | heavy | The fold proves what a line knew only from the acts it is told the act was written after: the act's own parents where they are Scope's acts, and `Mover::before` for Scope's acts reached through acts of other notions. The Gate must fill `before` from Vault's proved parents; an act whose Scope ancestors are not handed in is refused (`scope.log_incomplete`), never taken on its own word.
- core-scope-w3-2 | CONTRACT-GAP | medium | A signer can still sign an act whose parents leave out an act it had seen. Scope cannot see that; it reads as "made without knowing of it", and the fold then takes the use back (SP-4, GR-3). Whether a signer's acts must name its own last act is Vault's rule.
- core-scope-w3-3 | CONTRACT-GAP | medium | A remove still counts when its mover's footing fell (removed at the same time, or allowed only by a promotion that fell): a take-back wins. Someone removed can so take one more person out through a member they promoted first; the vault's Owner adds them again. The design should say whether a remove is a use.
- core-scope-w3-9 | CONTRACT-GAP | medium | Only a removal or an erasure made at the same time takes a concurrent use back; a demotion made at the same time does not (as before this run). A rule for it must say what two members who demote each other at once are left with.
- core-scope-w3-4 | TYPE-GAP | medium | The stored form of a line gained `on` (what the mover stood on), inside the line's id. No vault holds a roster of the new format; the form of a roster has no version of its own.
- core-scope-w3-5 | CROSS-NOTION | medium | `PrivateThread::start_in` is the start the design means; the Gate's body still calls `start` and checks the room itself. `scope.thread_place_in_room` names no Setting: a thread inside its room's place is no private thread, so there is nothing to switch.
- core-scope-w3-6 | TABLE-GAP | medium | SC25 and SC27 are built from the old cases without a sentence of the design (above). Nothing calls them yet: the Gate hands in the anchors, the roles held now and the address of a row.
- core-scope-w3-7 | SILENT | light | `Rosters::carried` holds one entry per folded act for as long as the part lives.
- core-scope-w3-8 | CROSS-NOTION | medium | A kept answer is served again only through `reader::kept_result` over the rows and sources recorded with it: whole, or not at all (SC17, SC12). The Gate's replay of a kept answer must call it with what it recorded; the rule here cannot.

Properties of the brief, and the test of this run that holds each:

- The second reader's HIGH on what a line knew, the one making, the thread's start: `t1_a_line_of_a_roster_is_a_signed_act_and_the_acts_fold_to_the_same_log_on_every_machine`.
- The second reader's HIGH on GR-3 through role changes, and a standing outside the roster: `sp_4_an_add_that_needed_a_promotion_falls_with_it_and_a_standing_outside_the_room_does_not`.
- SC17 for one kept output: `sc_17_a_kept_result_is_served_only_while_its_row_and_every_recorded_source_are_still_readable` (the lines on `kept_result`).
- SC25: `sc_25_a_named_person_brings_their_live_pens_once_and_a_pen_named_alone_brings_no_sibling`.
- SC27: `sc_27_an_addressed_row_is_for_its_recipients_and_admitted_roles_and_never_for_the_excluded`.
- b4 at the key: `two_spellings_of_one_mailbox_are_one_address_and_what_is_no_mailbox_is_refused`.

Where a stopwatch or a counter of the engine will hang, beside the earlier places: `acts::RosterActs::fold_act` (lines
refused because they knew otherwise; entries of `Rosters::carried`); `log::ChangeLog::fold` (uses whose footing fell; it
folds one mover's lines once more for each add and role set that stood on the roster); `addressed::readable_addressed`
(addressed rows withheld by the address, apart from rows withheld by the reader rule). No meter is built.

## Core wave, second run: what was added, and the points found

- **Unproved sources are a value of their own** (`reader.rs`, `Sources::{Proved, Unproved}` on `Asked`): a row whose sources
  could not be proved is refused by `readable` before any band or place is compared, so no scope reaches it, the Owner's
  included. The sealed band is another thing: a sealed row's sources are proved, its band is `level::SEALED`, and the Owner opens it.
- **The sealed band is in `core-rows`** (`core_rows::scope::level::SEALED`); the stand-in here and its mark are gone.
- **Card T1, Scope's signed acts** (`acts.rs`): `RosterActs` implements `core_rows::act::FoldRule`. Four kinds of act: a room
  is made (`scope.room.made`), a private thread is started (`scope.thread.started`), and one line of either log
  (`scope.room.line`, `scope.thread.line`). The part is `Rosters` (every room and thread with its log). The Gate hands in a
  `Mover`: who the act's signer writes for, a person or an agent, their standing in the vault, the Setting's value for an
  agent that joins by itself, and the person People erased, if the act goes with an erasure. Every move is judged again as
  the machine that wrote it judged it: it is made anew on the roster as the line knew it (`ChangeLog::as_known_by`) and must
  give the very line that came (`RoomRoster::take_line`, `PrivateThread::take_line`). A refused act leaves the part as it
  was; a replay changes nothing; any order of arrival that `knew` allows gives the same rosters.
- **GR-3's second half in the roster fold** (`log.rs`, `ChangeLog::fold`; `TRIAL[scope-9]` resolved): an add or a role set by a
  mover whose own removal or erasure neither knew of the line nor was known to it counts for nothing once the two machines
  meet, and neither does a move by someone whose every add known to that move counts for nothing. A mover with no add before
  the line moved on a standing proved outside the roster (its maker, the vault's Owner) and stands.
- **The vault's Owner is the implicit owner of every room** (`room.rs`, `add_by`, `set_role_by`, `remove_by` with a
  `VaultStanding`): an Owner of the vault holds every power in a room, in it or not. The moves without a standing are the same
  moves for someone with none.
- **An agent joins a room by itself while a Setting lets it** (`room.rs`, `join_by_itself`, `SETTING_AGENT_JOINS_BY_ITSELF` =
  `scope.room.agent_joins_by_itself`): design chapter 8, the roster's table. The value of the Setting is handed in; the default
  refusal (`scope.agent_never_joins_alone`) names the Setting. The agent joins from now, with the role given on add.
- **The relationship key as a set, and its meet** (`relationship.rs`, a port): every relationship, these and no other, or
  nobody; `includes`, `is_inside`, `meet`, and the join with the axis (`of_axis`, `axis`). Kept beside the axis under
  `TRIAL[seam-relationship-set]`.
- **Address to contact: the one spelling of an address** (`address.rs`, a port, candidate b4): `mail_address` and
  `AddressKey::of(channel, raw)`. Brought once; the old engine held the rule in two files.
- **The placement stamp as two rules over values** (`placement.rs`, a port): `birth(producing act, declared default)` and
  `restamp(stored, next)`.
- **A contact's scope is made as everyone else's** (`contact.rs`): `contact_scope_value` ends in `reader_scope`, so a given
  scope that claims every band, a stored one included, reaches no sealed row.
- **Smaller:** a window that ends before the first moment shows nothing (`Window::meet`), so a scope of only such sights asks
  for no row; a private thread's start is the moment of its first line, not the earliest clock reading of any line.

Points, in the fixed form `id | kind | weight | one line`:

- core-scope-w2-1 | TYPE-GAP | heavy | A set cannot sit on the relationship axis as the seam stands: `Axis` and `Place` are `Copy`, and with them every value that holds a place, which a set is not; a place is also stored positionally in `Row::version()` and in Scope's own rows, where a field left out when absent does not read back; and the meanings differ in direction: the design's "relationship key is all or holds the active relationship" reads a row keyed "all" under every relationship, while a row whose axis is `Whole` is not inside a sight on one relationship. Kept beside the axis (`TRIAL[seam-relationship-set]`).
- core-scope-w2-2 | CROSS-NOTION | heavy | Memory must hand a row of unknown or unreadable sources in as `Sources::Unproved`, never at a band; the band `level::SEALED` is only for the seal the Owner opens.
- core-scope-w2-3 | CONTRACT-GAP | medium | The Gate's body still writes a whole roster as a row; with `RosterActs` a room and a thread can be kept as the fold of their acts. Until the body writes acts, both ways stand side by side. Who may make a room is not judged here (Grant's).
- core-scope-w2-13 | CROSS-NOTION | heavy | The fold of acts judges every move again from the `Mover` the Gate hands in. The rule is only as good as that value: the standing and the Setting's value must be the ones in force AT the act (Grant's and Setting's parts folded up to it), and `erased` must come from People's own act of erasure.
- core-scope-w2-4 | CONTRACT-GAP | medium | In the roster fold a remove by someone removed at the same time still counts (as both take-backs count in Grant), and a leave is no take-back. Two members who remove each other at once are both out; the vault's Owner adds from outside. Whether a room keeps someone as a vault keeps the holder of its root is not said.
- core-scope-w2-5 | CONTRACT-GAP | medium | `placement::restamp` refuses a later write that moves a row or lowers its band with `scope.placement.changed_in_passing`; the act that does move a row or open its band, and the Setting that names it, are the Gate's and are not built.
- core-scope-w2-6 | TABLE-GAP | medium | SC25 (a named person and their pens) and SC27 (a row addressed to named readers) have no sentence in the design. (Third run: built from the old cases, `addressed.rs`.)
- core-scope-w2-7 | ORDER | medium | The read frontier (SC9) is not a value of Scope: no value of the Store's snapshot sits below Scope. A body gets one view per act, and a scope value is made from values of that view; a snapshot named on `ScopeValue` would be a seam.
- core-scope-w2-8 | CONTRACT-GAP | light | `audience_scope` meets whoever calls with the readers there; it does not ask whether the caller is on the roster (the old room ceiling gave none to a caller off the roster). Whether someone outside may act in a room is the act's judgement.
- core-scope-w2-9 | SILENT | light | `ChangeLog::fold` now walks every line against the lines of its mover and of the person it names; with the ancestors it is quadratic in the lines of one roster, at every `roster()` and `sights_of`.
- core-scope-w2-11 | CROSS-NOTION | medium | The Setting `scope.room.agent_joins_by_itself` is named here and declared nowhere yet: Setting's catalogue must hold the key, and the Gate hands its value in force at the room's place to `join_by_itself`.
- core-scope-w2-12 | CONTRACT-GAP | light | To someone who was never in a room the Gate must answer as for a room that does not exist (design chapter 6, "outsiders get the same 404"); `scope.not_a_member` names the room's id and is for the Gate to map, not to pass on.
- core-scope-w2-10 | DOCS-DIFFER | light | Kept from the trial, each needing a sentence of the design: `scope-1` (no axis names a room), `scope-2` (the room's table has no way back from "out"), `scope-3` (making a room is no row of the table), `scope-5` (the powers of each room role), `scope-6` (a from-now reader and older rows: the design and the accepted page differ), `scope-7` ("what is public" has no place), `scope-11` (no row for an erased person).

Properties of the brief, and the test of this run that holds each:

- SC26 and the second reader's finding: `a_row_of_unproved_sources_reaches_nobody_and_the_owner_is_no_exception`.
- SC17: `sc_17_a_kept_result_is_served_only_while_its_row_and_every_recorded_source_are_still_readable`.
- SC2 (the governing ledger; moves obey live role and state rules; a repeated add moves no window), card T1: `t1_a_line_of_a_roster_is_a_signed_act_and_the_acts_fold_to_the_same_log_on_every_machine`.
- SC22, SC15 (where a row was written is another type than what a read is bounded by): `sc_22_a_row_is_born_where_its_act_sits_or_at_its_kinds_default_and_else_not_at_all`.
- SC24, SC20 (a key of nobody), a14: `the_meet_of_two_relationship_keys_holds_exactly_what_both_hold`, `all_a_set_and_nobody_are_three_keys_and_a_set_is_sorted_once`.
- b4: `two_spellings_of_one_mailbox_are_one_address_and_what_is_no_mailbox_is_refused`.
- SP-4 with GR-3's second half: `sp_4_a_move_made_without_knowing_of_the_movers_own_removal_counts_for_nothing_nor_what_hangs_on_it`, and the changed condition in `sp_4_a_remove_that_meets_an_add_made_without_knowing_of_it_wins_both_ways_round`.
- SC3, SC7 (the cases of the old room ceiling for a private thread): `an_owner_reading_a_private_thread_from_outside_meets_its_members_and_stands_alone_when_it_is_empty`.
- The vault's Owner in every room: `the_owner_of_the_vault_holds_every_power_in_a_room_they_are_not_in`.
- The roster's table, "a Setting lets it join by itself": `an_agent_joins_by_itself_only_while_the_setting_lets_it`.
- The sealed ruling for a contact: `a_contact_given_every_band_is_still_shown_no_sealed_row`.

Where a stopwatch or a counter of the engine will hang, beside the first run's places: `acts::RosterActs::fold_act` (acts
folded, acts refused by word; each line act folds the log as the line knew it once more); `log::ChangeLog::fold` (lines folded, adds that count for nothing); `address::AddressKey::of`
(calls; mail addresses that did not read and were carried as they came); `placement::birth` and `placement::restamp` (refusals
by word).

Stored forms read with `postcard::from_bytes` directly: still 1 place (`decode` in `lib.rs`, from the trial). The payload of
an act is read through `core_rows::form::decode`.

## Core wave, first run: what was added, and the points found

Built on top of the trial's code (below): `reader.rs`, `ancestry.rs`, `disclosure.rs`, one function in `audience.rs`, one line
kind in `log.rs`.

- **The reader's scope, one function** (`reader.rs`): `reader_scope(reader: Id, at: Moment, proved: Proved<'_>) -> ScopeValue`,
  with `Proved::Owner { worlds: &[Id] }` or `Proved::Sights(&[Sight])`. For everyone but an Owner no sight reaches above band 3;
  the value is the same whatever order the facts were proved in. `met_into_one(caller, others)` is design chapter 6's "the
  caller, the machine the answer goes to, and the audience, met into one": it admits a row exactly when every one of them does.
- **A resumed read** (`reader.rs`, `resumed(saved, now)`): what the reader may read now, met with what the saved lane held; a
  lane saved by another reader resumes as nothing.
- **The reader rule NI-1** (`reader.rs`): `readable(reader, asked) -> Vec<Readable<T>>`. A row is given when the reader's scope
  admits it and every source of its words; else it is absent, with no reason and no count. `Readable` is made only there.
- **The sealed band** (`reader.rs`, `SEALED = 255`): above every band a Grant, a seat, a room or a given scope can clear; only
  `Proved::Owner` gives a sight that reaches it. Ruling of 1 Dec 2026: "a sealed row is sealed from everyone else, and the Owner
  opens it." Read here as: the Owner's scope always reaches the sealed band; nobody else's does, whatever the proved fact claims.
- **What may be shown at a destination, as one scope** (`audience.rs`, `audience_scope`): the caller met with every reader on the
  roster now and every contact named. It admits a row exactly when the caller may read it and `judge_audience` lets it be shown.
- **The disclosure clamp by who is present** (`disclosure.rs`, a port): Owner alone, Owner with others (tier A absent, tier B
  given with a notice), no Owner (absent for both tiers). Someone more who is present never widens it.
- **The receipt of a read** (`reader.rs`, `read_receipt`, a port): what was asked under, whose scope bounded it, what it was read
  under.
- **Card T6, one comparison along a project's ancestry** (`ancestry.rs`): `relation_along(a, b, chain)`, its halves
  `inside_along` and `meet_along`, and `ParentChain::projects()` (each project once, at its shortest distance, nearest first and
  then by id). `ParentChain::nearest_first` now gives each place once and orders equal distances by place.
- **Who changes a private thread's audience, and what is seen of it from outside** (`thread.rs`): `add_by` and `remove_by` take
  the mover's standing in the vault (`VaultStanding`, a value from the Gate) and follow the design's "Private threads and who
  sees them": anyone in the thread, the Owner or an Admin, at any time. An Admin who is not in the thread gives "from now" only
  (`scope.full_history_from_outside`); the Owner gives either. `facts(standing)` gives the Owner and Admins the five facts of the
  declared release (id, starter, started, last change of the audience, members now) and gives anyone else nothing.
- **An erased person** (`log.rs`, `ChangeWhat::Erase`; `RoomRoster::erase`, `PrivateThread::erase`): the fold says nothing of them
  on any machine, and an add of them is refused (`scope.person_erased`).

Points, in the fixed form `id | kind | weight | one line`:

- core-scope-w1-1 | CONTRACT-GAP | heavy | (Mended in the second run: the band is `core_rows::scope::level::SEALED`.) Memory must hand a sealed row in at that band for the ruling to hold in a read.
- core-scope-w1-2 | CROSS-NOTION | heavy | A holder who is no Owner and reads the whole vault must be handed in as `Proved::Sights` (whole worlds), never as `Proved::Owner`: only then is a sealed row sealed from them.
- core-scope-w1-3 | CONTRADICTION | medium | Design chapter 6 lists no count of withheld rows among the releases; the old read receipt (`crates/oneiron/src/claim/scoped_read/receipt.rs`, `suppressed_count`) and the old disclosure block (`clamped_out`) carried one. Not brought.
- core-scope-w1-4 | TYPE-GAP | medium | `Axis` is the whole or one id; the old relationship key is all, a set of ids, or nobody (`crates/oneiron-store/src/write_envelope/claim_body/relationship_scope.rs`). The set and its meet cannot be copied onto this `Axis`; the piece waits for the seam's answer.
- core-scope-w1-5 | CONTRACT-GAP | medium | `inside_along` reads a place along a chain only when the place sits in the chain's own project (distance 0). A chain proves the descent of its own project and of no other; an empty chain (a failed read) proves nothing.
- core-scope-w1-6 | TABLE-GAP | medium | Step 3's table 1.1 has no row for a person erased from the vault; the erase is a line of the log that passes no row of the table (`TRIAL[scope-11]`). The lines of the log still name the erased person's id.
- core-scope-w1-7 | CROSS-NOTION | medium | Which tier a row has (tier A: rows about other people's standing, rows the Owner marked, rows of an unreadable band) is said by the notion that owns the row; Scope takes the tier as a value.
- core-scope-w1-11 | CONTRACT-GAP | medium | `TRIAL[scope-4]` is resolved as the design text has it, in `add_by` and `remove_by`. The old `add` and `remove` keep the starter-only rule under `TRIAL[join-scope-4]`, because the Gate's body calls them and holds a test on that refusal; they go when the body hands in the mover's standing.
- core-scope-w1-12 | DOCS-DIFFER | light | The design says the Owner and Admins see a private thread's "id, creator, dates and member count". Built as two dates of the roster (started, audience last changed); the date of the last message is Memory's and is not here.
- core-scope-w1-8 | SILENT | light | `met_into_one` grows as the product of the sights of every reader before the sights inside another are dropped; a room of many members each with many sights is the case to measure.
- core-scope-w1-9 | ORDER | light | For the Gate's notes: a narrowed view that gives the Store's own commit number tells a reader of hidden commits (NI-12). Nothing of Scope's carries a commit number.
- core-scope-w1-10 | DOCS-DIFFER | light | `TRIAL[scope-10]` is resolved by `ancestry.rs`; trial point 2 below (gaps a and b) is answered by `ParentChain::projects()` and the new order of `nearest_first`; gap (c) by `relation_along`.

Properties of the brief, and the test that holds each (others are not held yet, see the hand-in):

- NI-1, SC10, SC12, SC13, SC14 (order kept): `ni_1_what_a_reader_may_not_read_does_not_reach_it_and_does_not_change_what_it_gets`.
- SC6, SC7, SC8, SC4 (windows meet): `sc_7_the_met_scope_admits_exactly_what_every_reader_admits`.
- SP-1, SC1, SC6: `sc_6_the_scope_of_an_audience_admits_a_row_exactly_when_the_audience_rule_lets_it_be_shown`.
- SC16: `sc_16_someone_more_present_narrows_what_a_turn_may_draw_on_and_never_widens_it`.
- SC20 and the sealed ruling: `a_sealed_row_is_sealed_from_everyone_else_and_the_owner_opens_it`.
- SC21, SC23, card T6: `t6_a_place_compares_along_the_chain_of_its_own_project_and_of_no_other`, `t6_an_ancestor_reached_by_two_paths_stands_once_and_the_order_is_the_same_on_every_machine`.
- SC5: `sc_5_an_erased_person_is_never_restored_by_a_late_add_both_ways_round`.
- SC3 (live standing for the privileged exception) and the release "that a private thread exists": `anyone_in_the_thread_the_owner_or_an_admin_adds_and_removes_and_from_outside_five_facts_show`.
- a14, the laws of the stricter of two: `the_stricter_of_two_sights_is_inside_both_the_same_both_ways_round_and_the_widest_such`.

Where a stopwatch or a counter of the engine will hang: `reader::reader_scope` (sights in, sights kept, per reader);
`reader::met_into_one` (seconds, pairs of sights met); `reader::readable` (seconds per read, rows asked; the number withheld is
the engine's own figure and never part of an answer); `audience::judge_audience` (seconds, readers times rows);
`log::ChangeLog::fold` (seconds, lines folded; it runs at every `roster()` and `sights_of`); `ancestry::inside_along` (calls per
judgement).

Stored forms read with `postcard::from_bytes` directly: 1 place (`decode` in `lib.rs`, from the trial; left as it is).

## Built (the trial)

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
- `INVARIANTS` (SP-1 to SP-4), `words` and `words()` (19 words in the trial, 21 after the first run of the core wave, 26 after the second), table names, `kinds()` (as `ScopeKind`, below).
- Tests: 26 in the trial, 37 after the first run of the core wave; all pass. Named after invariants: `sp_1_...`, `sp_2_...`, `sp_3_...`, `sp_4_..._both_ways_round`,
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
- **scope-4 (resolved in the core wave, see `add_by`) Who adds to a private thread.** Step 3 1.1 says "the thread's starter, at any time" and quotes his words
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
- **scope-9 (resolved in the core wave, second run: the fold carries GR-3's second half) SP-4 was carried for one person only.** Step 3 says SP-4 is "in the manner of GR-3", whose second half
  reads "a use made without knowing of a take-back does not count once the two meet". Built: only a person's own add and
  remove meet. If bob is removed on one machine while, on another, bob adds cat and cat adds dan, after the merge bob is out but
  cat's add (if no remove of cat met it) and dan's add still count (the test shows dan stays in). Carrying GR-3 whole needs the
  mover's own membership judged at each line against the merged log; that is a larger fold, and the table does not ask for it.
- **scope-10 (resolved in the core wave) A chain of parents and a graph.** The answer is under "Trial points"; the comparison is `ancestry.rs`.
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

- Of what Owners and Admins see and do of a private thread (N22, ARCH-0006a `#private-thread-oversight`), the five facts and the
  walk in from now are built (`thread.rs`). Left: ask to join, the notice to the thread, delete, the log and the telling when the
  Owner opens the full history; and agents by role.
- The vault owner as the implicit owner of every room (today's code), and a room's facet that limits what agents read there
  and never the Owner (N23); a shared world keeping the privacy settings of the vault that owns it (N24).
- (Built in the core wave: the read side of a room is `audience::audience_scope`, and by presence `disclosure::Clamp`.)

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

The trial: code 1,606 lines, tests 638 lines. After wave 0's cut: 2,090 lines (code 1,452, tests 638). After the first run of the
core wave: 2,838 lines (code 1,870, tests 968); the figures of the check and the tests are at the top.

## Five-Loss Guard List (break-to-prove)

One line per guarantee: the loss it stands against (strictly one of five: secret leaves, read/write beyond grant, cash leaves, sole-copy data lost, owner locked out), the guarantee, its guard test, and the smallest break of the product that undoes it (white space folded). To prove a guard, make its break, run its test (in this crate, or in the crate the line names), see it red, undo the break, see it green. Each break below was made on 2026-12-23 in the test build and turned its guard red; without it the guard was green.

- **secret leaves**: A scope admits a row only at/after its sight window's from moment, so a reader added from-now is refused rows written before the join. Guard: `tests/gate_tail_b/main.rs::threads_by_member::scope_and_visible_rows_match_a_scan_with_both_either_or_neither_index` (in `core-gate-tests`). Break: in `src/lib.rs`, `admits`, `.any(|s| place.is_inside(&s.place) && s.window.contains(written) && level <= s.floor)` becomes `.any(|s| place.is_inside(&s.place) && s.window.until.is_none_or(|u| written < u) && level <= s.floor)`.
- **secret leaves**: A non-member who is not the vault's Owner reads no room roster (None) from RoomRoster::read_by. Guard: `call::shallow_read::tests::shallow_gate_thin_index_on_demand_fetch_auth_follow_and_partial_search` (in `core-gate`). Break: in `src/roster_read.rs`, `read_by_with_implicit`, `_ => return None,` becomes `_ => vec![Window::ALWAYS],`.
- **secret leaves**: A row travels on a route only where its world and its band allow. Guard: `tests/ordered_route_sources.rs::ordered_route_sources`. Break: in `src/route.rs`, `check`, `if !inside.iter().any(|c| level <= c.floor) {` becomes `if false && !inside.iter().any(|c| level <= c.floor) {`.
- **secret leaves**: A pack on an act's way reads a named-held row only when the act's first caller is named. Guard: `row_readers::tests::a_pack_acting_for_an_unnamed_caller_is_refused_by_a_named_readers_field`. Break: in `src/row_readers.rs`, `field_admits_as`, `Term::Named(persons) => callers_owner || persons.contains(&caller.reader),` becomes `Term::Named(_persons) => true,`.
- **secret leaves**: A roster readers term admits a row on the way of an act only when the first caller is on the roster or is the Owner. Guard: `row_readers::tests::a_roster_term_as_a_caller_admits_only_a_caller_on_the_roster_or_the_owner`. Break: in `src/row_readers.rs`, `field_admits_as`, `Term::Roster(of) => callers_owner || on_roster(*of, caller.reader, at.written),` becomes `Term::Roster(_) => true,`.
- **secret leaves**: A roster readers term admits members now or at the row's moment, not former members for later rows. Guard: `row_readers::tests::a_roster_term_does_not_admit_a_former_member_for_a_row_written_after_their_removal`. Break: in `src/row_readers.rs`, `member_now_or_at`, `fold.and_then(|mut fold| fold.remove(&person)).is_some_and(|f| f.is_in || f.stretches.iter().any(|s| s.contains(written)))` becomes `fold.and_then(|mut fold| fold.remove(&person)).is_some_and(|f| f.is_in || true)`.
- **read/write beyond grant**: A thread start that is not the checked making of its id is refused, binding one id to one start. Guard: `acts::tests::a_thread_start_that_is_not_the_checked_making_of_its_id_is_refused`. Break: in `src/acts.rs`, `fold_act`, `?.roster != made` becomes `?.roster != made && false`.
- **read/write beyond grant**: what a roster line knew is found through counted acts of other rosters, so a removal reached via a thread act still defeats a room line that hides it. Guard: `acts::tests::two_makings_in_one_moment_are_two_rosters_when_their_calls_differ`. Break: in `src/acts.rs`, `nearest`, `todo.extend(&self.carried[&act].after);` becomes `// break experiment: do not walk through acts of other rosters`.
- **read/write beyond grant**: A contact is shown only its own given scope, never another contact's. Guard: `contact::tests::an_unknown_contact_sees_only_what_is_public`. Break: in `src/contact.rs`, `contact_scope_value`, `if let Some(g) = given.filter(|g| g.contact == contact) {` becomes `if let Some(g) = given {`.
- **read/write beyond grant**: A counted add's window ends at the earliest end (leave/remove) that knew of it, so a removed member sees nothing written after the first removal. Guard: `tests/gate_tail_b/main.rs::threads_by_member::scope_and_visible_rows_match_a_scan_with_both_either_or_neither_index` (in `core-gate-tests`). Break: in `src/log.rs`, `judged`, `let until = ends.iter().filter(|e| before(&a.id, &e.id)).map(|e| e.at).min();` becomes `let until = ends.iter().filter(|e| before(&a.id, &e.id)).map(|e| e.at).max();`.
- **read/write beyond grant**: An add that needed a promotion falls with that promotion when the promoter's removal meets it. Guard: `tests::sp_4_an_add_that_needed_a_promotion_falls_with_it`. Break: in `src/log.rs`, `judged`, `taken_back || !member(&line.by, Some(&line.id), &counts).is_some_and(|m| m.is_in && roles.may_write(m.role.as_ref(), &line.what))` becomes `taken_back || !member(&line.by, Some(&line.id), &counts).is_some_and(|m| m.is_in)`.
- **read/write beyond grant**: An add that needed a promotion falls with that promotion when two room logs are folded together. Guard: `tests::an_add_that_needed_a_promotion_falls_with_the_promotion_when_the_logs_meet`. Break: in `src/log.rs`, `judged`, `roles.may_write(m.role.as_ref(), &line.what)` becomes `true`.
- **read/write beyond grant**: A room add line for an erased person is taken only with People's let-back-in for that person. Guard: `tests_let_back_in::a_room_add_line_for_an_erased_person_is_taken_only_when_people_let_that_person_back_in`. Break: in `src/room.rs`, `take_line`, `mover.let_back_in == Some(*who)` becomes `true`.
- **read/write beyond grant**: A thread add for an erased person is taken on another machine only for the person let back in. Guard: `tests_let_back_in::a_person_let_back_in_is_added_to_a_private_thread_again_and_one_still_out_stays_refused`. Break: in `src/thread.rs`, `take_line`, `ChangeWhat::Add { who, history, .. } if mover.let_back_in == Some(*who) => known.add_let_back_in(&actor, mover.standing, *who, *history, line.at())?,` becomes `ChangeWhat::Add { who, history, .. } if true => known.add_let_back_in(&actor, mover.standing, *who, *history, line.at())?,`.
- **read/write beyond grant**: membership in a thread/room widens nothing readable elsewhere; sights stay at that place. Guard: `two_threads::a_reader_made_from_every_thread_reads_at_a_shared_place_only_what_both_threads_show_them`. Break: in `src/thread.rs`, `thread_sights_of`, `let sight = |w: &crate::Window| ThreadSight { thread: self.thread, sight: Sight { place: self.place, window: *w, floor: level::RESTRICTED } };` becomes `let sight = |w: &crate::Window| ThreadSight { thread: self.thread, sight: Sight { place: Place::whole_world(self.place.world), window: *w, floor: level::RESTRICTED } };`.
