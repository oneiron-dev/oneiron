# core-gate, the core's own verbs, part A: notes of the builder

Job core-trial-build, wave w3, Sun 29 Nov 2026. Builder: Claude Opus 5.5. Files: `src/core_body/part_a.rs` (the module, the
shared helpers, the test bench, the declaration tests) and `memory.rs`, `scope.rs`, `setting.rs`, `pack.rs`, `project.rs`,
`schedule.rs` beside it. In this copy only, `src/core_body/mod.rs` has the line `pub mod part_a;`.

## Built

50 verbs, each a `core_pack::VerbDecl` and a body of the form `CoreVerbFn`. A body reads its input's frame as its
declaration says (`core_pack::read_input`) and decodes its own form from the frame's `args` with postcard. It then calls the
lower notion's move with the view and values taken from `ActContext` and `CoreFacts`, and answers with a `CoreAnswer`
(output in postcard). No body writes or signs, and no body judges a power, with one exception (`project.start`, verbs-a-19).

- **Places.** A new row lands at `cx.place`, which its verb reads from the frame (`PlaceFrom::Input`). A move on a row
  that is already there names a row that must sit inside `cx.place` (`inside_act_place`). That way the Gate's judgement of
  the power at that place covers the row.
- **Powers.** A power follows Grant's role table where the table has a fitting power: `memory.read`, `memory.write`,
  `memory.archive`, `memory.delete`, `memory.delete_own`, `memory.erase`, `grant.give`, `project.start`. Memory's archive,
  delete, delete_own and erase are named like their powers ("a power is a verb's name"). Where the table has no fitting
  power, the verb's own name is its power, so only an Owner holds it until a role lists it: `setting.set`,
  `setting.clear`, `schedule.run_now`.
- **Classes.** Every write names one of Check-in's classes (`core_checkin::classes`), and a test checks this.
- **Pack's seven install verbs** keep the declaration `core_pack::declaration_part()` gives them. They get bodies here and
  are not declared again: `declarations()` leaves them out.

For the merge (G2, G6), `part_a.rs` gives:
- `verbs()`: every verb with its body;
- `declarations()`: the declarations to add to the core's `core`;
- `effects()`: six plain effects, `memory.content`, `scope.roster`, `scope.contact_scope`, `setting.value`, `project.seats`,
  `schedule.due`;
- `kinds()`: Scope's three kinds as `KindDecl`;
- `words()`: nine words under `gate.`;
- `purposes()`: `gate.room_id` and `gate.thread_id`.

| Verb | Lower function it wraps | Item of "What a bare node can do" |
|---|---|---|
| `memory.put_record` | `core_memory::put_record` | 5 keep a record with its sources |
| `memory.put_entity` | `core_memory::put_entity` | 5 keep an entity |
| `memory.edit_document` | `core_memory::edit_document` | 5 (an entity's text document) |
| `memory.state_claim` | `core_memory::state_claim` | 5 keep a claim |
| `memory.supersede_claim` | `core_memory::supersede_claim` | 5 change a belief by a newer claim |
| `memory.withdraw_claim` | `core_memory::withdraw_claim` | 5 (the undo of a claim) |
| `memory.read_row` | `core_memory::read_row` | 5 read back by id |
| `memory.read_by_kind` | `core_memory::read_by_kind` | 5 by kind |
| `memory.read_by_place` | `core_memory::read_by_place` | 5 by place |
| `memory.read_by_time` | `core_memory::read_by_time` | 5 by time |
| `memory.read_document` | `core_memory::read_document` | 5 |
| `memory.search` | `core_memory::plain_search` | 5 the one plain search |
| `memory.archive` | `core_memory::archive` | 5 archive |
| `memory.restore` | `core_memory::restore` | 5 (the undo of an archive) |
| `memory.delete` | `core_memory::delete` (asked) | 5 delete |
| `memory.delete_own` | `core_memory::delete` (asked; stamp's who is the actor) | 5 delete |
| `memory.erase` | `core_memory::erase_begin` (first commit; output the erase statement) | 5 erase after the ask |
| `memory.read_erase` | `core_memory::erase_case` | 5 "reported complete only when every machine ... confirmed" |
| `memory.redact` | `core_memory::redact` | 5 (seam 8, R5) |
| `scope.make_room` | `RoomRoster::make` | none of the ten (rooms: OPEN[S1-Q1]) |
| `scope.add_to_room` | `RoomRoster::add` | none of the ten |
| `scope.set_room_role` | `RoomRoster::set_role` | none of the ten |
| `scope.remove_from_room` | `RoomRoster::remove` | none of the ten |
| `scope.leave_room` | `RoomRoster::leave` | none of the ten |
| `scope.start_thread` | `PrivateThread::start` | none of the ten |
| `scope.add_to_thread` | `PrivateThread::add` | none of the ten |
| `scope.remove_from_thread` | `PrivateThread::remove` | none of the ten |
| `scope.leave_thread` | `PrivateThread::leave` | none of the ten |
| `scope.give_contact_scope` | `ContactScope::give` (Owner from `core_grant::owners`) | 5 "seeing only what the reader may see", for a reader outside |
| `setting.read` | `core_setting::value_in_force` (chain from `core_project::parent_chain`) | 8 read |
| `setting.list` | `core_setting::value_in_force` for every key in `facts.tables.keys` | 8 list |
| `setting.set` | `classify_change`, then `core_setting::set` (a row) or an `ActDraft` of `setting.set` (`SlotWrite::set`) | 8 change |
| `setting.clear` | `classify_change`, then `core_setting::clear` or an `ActDraft` (`SlotWrite::clear`) | 8 change |
| `pack.install` | `core_pack::check_install`, `core_pack::install` | 10 install |
| `pack.replace` | `check_install`, `core_pack::replace` | 10 |
| `pack.upgrade` | `check_install`, `core_pack::upgrade` (output: the row after and the `Widening`) | 10 |
| `pack.lift_hold` | `core_pack::lift_hold` | 10 |
| `pack.switch_off` | `core_pack::switch_off` | 10 switch it off |
| `pack.switch_on` | `core_pack::switch_on` | 10 |
| `pack.remove` | `core_pack::remove` (the declaration stays: PK-1) | 10 remove, keeping the declaration |
| `pack.list_catalogue` | `core_pack::read_catalogue`, `pin_in_force`, `core_pack::here` (no bodies told) | 10 tell an agent what this vault knows |
| `pack.list_verbs` | `Tables::verbs` with each owner | 10 what it can call |
| `project.propose` | `core_project::moves::propose` | 3 |
| `project.dismiss` | `core_project::moves::dismiss` | 3 (the undo of a card) |
| `project.start` | `moves::confirm` (with `birth_of`, `RoleTable::read_in_force`) | 3 start a project in a project, lead, board, goal |
| `project.draft_revision` | `moves::draft_change` | 3 (the body to sign) |
| `project.revise` | `moves::revise` | 3 name the lead, put people in it |
| `project.read_seats` | `core_project::read_seats` | 3 |
| `project.read_parent_chain` | `core_project::parent_chain` | 3 |
| `project.read_children` | `core_project::read::children` | 3 |
| `schedule.read_due` | `core_schedule::due` (with `ThisCopy` from `facts.copy`) | 8 keep what is due |
| `schedule.run_now` | `core_schedule::ask_for_run_now` | 8 |

- **Scope's rows are written here**, as Scope's notes ask. There is one row per room (`scope.room`, keyed by room id),
  one per thread (`scope.thread`) and one per contact (`scope.contact`). Each row holds the roster after the move, as
  `to_bytes`, and each batch expects the row exactly as it was read. A room's or a thread's id is made from the act's id,
  so a repeat of the same act makes the same room.
- **Setting, rooted or not.**
  - With no root, a set is a row.
  - In a rooted vault, a `sync: vault` key changes only by a signed act. The answer is an `ActDraft { kind: setting.set }`
    with an empty batch, and `seen` is the slot's heads from `facts.folded.setting`. Setting's own row move still runs, so
    that its checks of the key, the place and the value's type apply.
  - A `sync: install` key is a row in either vault.
  - The output carries `Direction` and `RowRelation`, so the Gate can ask before an agent's loosening.
  - With no key for the actor (`facts.signer` is `None`), the set is refused `gate.no_key_here`.
- **Tests: 36, all pass** (38 in the crate with the lead's two).
  - The declarations, run through Pack's checks:
    - every declaration passes `core_pack::validate`, inside a `core` declaration made as G2 would make it;
    - that declaration `put_together`s, so every undo verb and every effect is declared;
    - each verb's entry in the table equals the declaration its body runs under;
    - every class is one of Check-in's;
    - the erase reaches `checkin.effect.erase` (guarded) and `DataWithNoCopy`, and holds on silence;
    - `core.verbs.list` is refused;
    - Pack's own classes are not Check-in's.
  - Every body runs on `Store::open_in_memory()`, and its batch is applied with `Change::from_batch` as the commit door
    would apply it. The rows are then checked as the lower crates' own tests check them. The bench asserts that every
    read's batch is empty and asks for no act.

## Not built as designed

The ids are `verbs-a-N`, so that they do not clash with the other Gate builders' `gate-N`.

- **TRIAL[verbs-a-1] The reader's scope value is not in `CoreFacts`.** Step 2 4.1 rule 2 lists it among the values the Gate
  hands down, and Memory's reads and search need it. `CoreFacts` (fixed) has no such field.
  - Built: a stand-in with one sight at `cx.place`, every moment, up to `level::RESTRICTED`. That is the place where the
    Gate judged `memory.read`, and the stand-in leaves the rest to the narrowed view.
  - It over-admits: a band above the reader's clearance, a room's or thread's window (SP-3), and a Grant's time window.
  - Lineage still narrows against it, so a derived row whose source sits outside the place is withheld.
  - The lead should add `scope: ScopeValue` to `CoreFacts`.
- **TRIAL[verbs-a-2]** A machine or a pack acting under its own Grant writes as `WriterClass::Outside`. Memory names only
  humans, agents and outside writers.
- **TRIAL[verbs-a-3]** `PlaceFrom` has only `Call` and `Input`. It cannot say "the place of the row the input names".
  Built: such a verb reads its place from the frame, and the body refuses a row that sits outside it
  (`gate.outside_the_place`). The same holds for a due row's place.
- **TRIAL[verbs-a-4] Pack's install verbs name a class Check-in does not declare.** `core_pack::declaration_part()` gives
  `checkin.reversible_work`, and Check-in's class is `checkin.class.reversible_work`. The Gate's look-up of the class
  fails for all seven. A test keeps the mismatch visible; Pack's part must change.
- **TRIAL[verbs-a-5]** `memory.put_entity` says `Undo::Unstated`, because an entity's fields are rewritten in place with no
  history (Memory's notes). It holds on silence.
- **TRIAL[verbs-a-6]** A delete is "backup-only, 90 days" (ARCH-0082). The way back is restoring a backup, which is not a
  verb, so `Undo::ByVerbWithin` cannot name it. Built: `OneWay`.
- **TRIAL[verbs-a-7]** A redaction has no class in Check-in's table and no power in Grant's. Built: class `delete_items`,
  power `memory.delete`, one-way.
- **TRIAL[verbs-a-8]** "Which claims are critical is the kind's or the Setting's to say" (Memory). Neither holds it, so the
  stake is the input's, and the writer fills it in itself. An agent can say `Ordinary` and land its claim at once.
- **TRIAL[verbs-a-9]** Grant's `Holder` names a pack by id; Setting's `Actor::Pack` names it by name. Nothing handed to a
  body maps one to the other, so a pack's own `setting.set` is refused (`gate.pack_actor_unnamed`).
- **TRIAL[verbs-a-10]** A `VerbDecl` names one power. "Delete" and "delete one's own" are two powers in Grant's table, so
  they are two verbs. "One's own" is read from the stamp's `who`.
- **TRIAL[verbs-a-11]** A deleted row is gone, and its place with it, so an erase of a deleted row cannot be held to the
  act's place. Only the guarded effect fences it. (The mark's place is Memory's private layout.)
- **TRIAL[verbs-a-12]** Grant's role table has no power for a move inside a room. The class "member add" names the vault's
  invite (`people.invite`), which a Member does not hold, while Scope lets a room's member add. Built: the Grant floor of a
  roster move is `memory.write`, and the room's roles decide.
- **TRIAL[verbs-a-13]** Scope's `PrivateThread::start` does not check that the starter is in the room. The body checks it
  from the room's roster (`scope.not_a_member`). This rule belongs in Scope.
- **TRIAL[verbs-a-14]** "A person who holds the key changes it" (ARCH-0086 1.5): the power depends on the key in the input.
  Built: power `setting.set` / `setting.clear`, which only an Owner holds until a role lists it.
- **TRIAL[verbs-a-15] A set can reach a guarded effect, and that is not declared.** What a change reaches depends on the
  key and its direction: a loosened spend cap lets money leave, and turning off a security control is the guarded effect
  `security_control_off`. A `VerbDecl` declares effects and losses per verb, and a `KeyDecl` has no class. Declaring the
  guarded effect on every set would make every agent's tightening ask, against ARCH-0086. So `setting.set` declares
  neither, and the floor is not met for security keys. This needs a key class (pack-5), or per-key effects in `KeyDecl`.
- **TRIAL[verbs-a-16]** A Setting's place (vault, project, person, machine) is not a `core_scope::Place` (setting-2).
  Built: the act is made at the call's place, and the body checks that the slot belongs to it:
  - the vault's slot at a whole world;
  - a project's slot at that project;
  - a person's slot for the actor or the one the act is for;
  - a machine's slot on this machine.
- **TRIAL[verbs-a-17]** `classify_change` takes `Kin`: the actor's children (the people it is the verified grantor of), and
  for a pack its keys. `CoreFacts` does not carry them. Built: `Kin::default()`, so no row is ever "child" or "own layer".
- **TRIAL[verbs-a-18]** `CoreFacts` carries neither the bodies this machine has nor the table of verbs.
  `pack.list_catalogue` therefore answers `here: None`; given the bodies, `listing(view, Some(bodies))` answers. And
  "what it can call on another machine" cannot be told at all.
- **TRIAL[verbs-a-19] `project.start` judges a power inside the body.** Project's `confirm` calls
  `core_grant::judge_with(project.start)` at every parent (project-10). A `VerbDecl` names one power at one place, and the
  Gate judges it at the act's place only.
  - Built: the body hands `confirm` the role table, which it reads itself (`value_in_force(grant.role_scope)`), so it does
    the Gate's fetch.
  - Step 2 4.1 rule 1 is broken here.
- **TRIAL[verbs-a-20]** One revision may add, remove and change the lead at once, and Check-in gives each move its own
  class. Built: `member_add` for `project.revise`, with Grant floor `memory.write`. Project's own seat rule decides (PJ-2).
- **TRIAL[verbs-a-21]** "Only the agent that was asked may propose" a person's card. No row and no act holds an ask, and
  `CoreFacts` does not carry one. Built: it is read from the seats. An agent proposes a card for an Owner under the
  projects it leads (every parent of the card), and otherwise only its own card. The Owner confirms, as before.
- **TRIAL[verbs-a-22]** A run now is asked by "an Owner, or a holder of the power over the class of job". That power is the
  job's (`ArmBy::Power`), and a `VerbDecl` names one. Built: `schedule.run_now`, which only an Owner holds for now.
- **TRIAL[verbs-a-23]** The brief named the read of every verb `core.verbs.list`. `core` is no notion's prefix, and
  `validate` refuses it (`pack.not_under_own_name`; tested). Built: `pack.list_verbs`, since Pack owns the tables of
  declarations.
- **TRIAL[verbs-a-24] The body cannot sign a project revision.** A revision is signed under Project's own purpose and is
  not an act of the vault's log, so an `ActDraft` cannot carry it. `CoreFacts::signer` is only a public key, and the body
  has no keystore. What the body can do without a key:
  - with no root, it makes the revision unsigned, with the actor as signer, and Project counts it;
  - in a rooted vault, it takes a `SignedRevision` that the signer's own device made and handed in with the input.
    `project.draft_revision` gives the body to sign, and Project checks the signature and the seat.
  - An unsigned revision in a rooted vault is refused `project.unsigned_in_rooted_vault` (tested).
  - Whether the Gate should sign with the actor's kept key (a "sign this payload under purpose P" in `CoreAnswer`) is the
    lead's call.
- **TRIAL[verbs-a-25] Two lower crates' notes contradict each other on the home room.** Project's notes say the Gate makes
  it with `RoomRoster::make` under `Confirmed::home_room` in the confirm's commit. Scope's say "A project's home room is
  not kept here: its people are the project's". Built: no room row. The project's Grants for its seats are not written
  either (Project leaves them to the Gate; they are Grant's moves, part B).
- **TRIAL[scope-1]** Marked again in `make_room`, where it bites: the room's place is the act's place, handed in when the
  room is made.

## The trial points the brief asked for

1. **Lower moves that could not be wrapped as "view and values in, batch out", and the value each lacks.**
   - Memory's reads and search lack the reader's `ScopeValue` (verbs-a-1).
   - Setting's `classify_change` lacks `Kin`, the actor's children and a pack's keys (verbs-a-17), and a pack's name
     (verbs-a-9).
   - Project's `propose` lacks "the agent was asked"; the body reads it from the seats (verbs-a-21).
   - Project's `confirm` wraps, but judges a Grant and needs the role table (verbs-a-19).
   - Project's signed revision needs a keystore and a purpose of Project's own, which is no `ActDraft` (verbs-a-24).
   - Pack's `here` lacks the bodies this machine has (verbs-a-18).
   - A search by meaning lacks the embedder. It is a port of `Ports`, not of `CoreFacts`, so the caller must bring the
     query's vector.
   - The erase statement is Memory's half only. Replica's "who else holds these bytes" is not handed in, and
     `confirm_erase` / `close_erase_case` need `held_by` and the removed machines: they are tick work, not verbs.
   - Everything else wraps cleanly: no clock (`cx.at`, `facts.times`), no random number (ids come from the act's id), no
     keystore (Setting's signed act is an `ActDraft`).
2. **Can `VerbDecl` say what each core verb needs?**
   - **Place:** only the call's place or the frame's. It cannot say the row's place (verbs-a-3, 11), a Setting's place
     (verbs-a-16), or every parent of a new project (verbs-a-19).
   - **Audience:** every verb of part A shows only to the caller. A room add or a contact's scope widens who sees later,
     not at the act, and `ShownTo` has no form for that.
   - **Guarded effect:** yes where it is fixed per verb (erase; a contact's scope as world widening). No where it depends
     on the key and the direction (verbs-a-15).
   - **One power, one class and one set of losses per verb:** this does not fit verbs-a-10, 14, 15, 20 and 22.
   - **Undo:** a backup restore has no verb (verbs-a-6).
3. **Verbs of "What a bare node can do" (items 3, 5, 8, 10) that no lower crate gives a move for.**
   - Item 5: listing what is archived (the trash). Memory's "Left to build".
   - Item 8: a person's arm and disarm of a schedule (Schedule's "Left to build": `vault.schedules.arm/disarm`). Firing
     itself is tick's, not a verb.
   - Item 10: "what it can call on another machine" (verbs-a-18).
   - Item 3: a tear-down of a project is a move (`tear_down`) but no verb, since it is not in the item. A project's home
     room is not made (verbs-a-25).

## Open questions and choices marked

- `OPEN[S1-Q1]`, `scope.rs`: rooms are the talk pack's to call under A.
- `OPEN[S1-Q2]`, `memory.search`: under B the search leaves the core.
- `CHOICE[C71]`, `memory.search`: narrow before any cut.
- `CHOICE[C49]`, `setting.rs`: unsigned rows with no root, signed acts once rooted.
- No other open point changes these bodies.

## Invariants not tested here

Part A owns no table of step 3 and no invariant. The invariants its bodies keep are the lower crates' and are tested
there (ME-*, SP-*, SG-*, PK-*, PJ-*, SC-*). These need the Gate:

- **memory-1**, `writer.id == stamp.who`: the bench stamps with the actor's id, so it holds in the tests. The commit door
  must stamp so.
- **GA-8**, a read writes nothing: the bench asserts it for every read. The Gate's refusal (`gate.read_wrote`) is G6's.
- **GA-6**, a stale batch is refused whole: every batch here expects its rows as read. The refusal is the commit door's.

## Lifted

Nothing.

## For the lead

- **`CoreFacts`** needs:
  - the reader's `ScopeValue` (verbs-a-1);
  - the actor's `Kin` (verbs-a-17);
  - the bodies this machine has, or the table of verbs (verbs-a-18);
  - "the agent was asked" (verbs-a-21, read from the seats until then);
  - the role table already read (verbs-a-19);
  - and, for a search by meaning, the embedder.
- **G2** (`tables.rs`) should:
  - put `part_a::declarations()`, `effects()`, `kinds()`, `words()` and `purposes()` into `core`;
  - declare the nine guarded effects as `EffectDecl { name: GuardedEffect::name(), guarded: true }` from
    `core_checkin::GuardedEffect::ALL`, which no lower crate does (the test bench does it this way);
  - put `part_a::verbs()` into the table of verbs.
- **The Gate** must:
  - sign and fold `setting.set` drafts and write the projection;
  - join a new pack's own Grant (through the Check-in) and its jobs into the install commit;
  - open the ask with an upgrade's `Widening`;
  - drain `memory.erase.purge`;
  - check that an agent's room add comes from a mention or a task.
  - Bodies are pure, so the Gate can run `memory.erase` on the view at hold time and show its statement as the held
    act's preview, then run it again when the act resumes.
- **Pack:** its part must name Check-in's class `checkin.class.reversible_work` (verbs-a-4).
- **Scope:** `PrivateThread::start` should check that the starter is in the room (verbs-a-13).
- **Project and Scope** must settle the home room (verbs-a-25).
- **Setting / Pack:** a key class, or per-key effects and losses, so that `setting.set` meets `security_control_off`
  (verbs-a-15).
- **Outside crates added:** none.

## Size

- Code: 1,854 lines (`part_a.rs` 224, `memory.rs` 520, `scope.rs` 355, `setting.rs` 205, `pack.rs` 234,
  `project.rs` 212, `schedule.rs` 104, without their test modules).
- Tests: 864 lines (the test bench is about 170 of them).
- Last `nice -n 10 cargo check -p core-gate` after a touch: 0.4 s. Last `nice -n 10 cargo test -p core-gate` after a
  touch: 1.1 s (38 tests in 0.01 s; the first build with the lower crates took 17 s).
