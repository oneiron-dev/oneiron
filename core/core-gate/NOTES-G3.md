# core-gate, module G3: the narrowed view and the judgement of one call

Job core-trial-build, wave w3, Sun 29 Nov 2026. Builder: Claude Opus 5.5. Files: `src/view.rs`, `src/judge.rs`.

## Built

- **`view.rs`: `NarrowedView`**, a `core_store::View` over the Store's `shown()` moment of a `ReadState`. For a pack's body
  (`BodyOf::Pack`) it gives a row of Memory's content tables only where EVERY reader passes Memory's own rule
  (`core_memory::read_row`; for a document edit `core_memory::read_document`), a side row of Memory (lineage, mark, archive
  mark) only where the row it is about is given, never an index row, a row of the pack's own plain tables, and nothing of other
  packs' or the core's tables. A core body (`BodyOf::Core`) gets the whole shown view. `get`, `scan` and `scan_range` narrow
  before they return or cut (R4; `scan_range` reads the range whole, narrows, then takes `limit`). Every row given is recorded
  once: `served() -> Vec<ServedRow>`, and `shown() -> Vec<core_scope::audience::Shown>` (the served rows plus every source of
  their words, with bands) for the audience rule and the route check. Readers: `Reader::Value(ScopeValue)` and
  `Reader::Everything` for an Owner (see gate-g3-1). The caller is always a reader; the audience's readers are added when the
  verb shows to others; for an act for someone else, or a nested call, every holder on the way is a reader.
- **`judge.rs`**, one `pub(crate)` function per step, each taking `&ReadState` and values:
  (a) `copy_may_act` with `leaves_store` (GA-10); (b) `prove_actor` -> `ProvedActor` (People's `prove`; a machine's key, then
  `holder_stands`; a pack only from `Origin::Job` and only if installed; a nested call carries the outer chain);
  (c) `read_input` (`core_pack::read_input`); (d) `judge_power` -> `Power` (Project's `parent_chain`, the Setting
  `grant.role_scope` in force, Grant's `judge_all` over the holders: actor, who it is for, every holder on the way; Machine's
  `holder_stands` for machine holders; GR-8 through Machine's `agent_reach` on this machine); (e) `settings_in_force` (every key
  the verb's pack owns, by `value_in_force` with the chain, the person the act is for and this machine); (f) `scope_of` (Grants'
  reaches that give `memory.read`, Scope's room and thread `sights_of`, Project's rosters; an Owner is `Everything`) and
  `contact_reader` (Scope's `contact_scope_value`); (g) `audience_and_route` -> `Audience` before the body, and
  `Audience::bind(shown, at)` after it (`Route::check_all`, then Scope's `judge_audience`); (h) `wait_facts`, then
  `does_it_wait` -> `Waits` (Check-in's `read_mode_rows`, `mode_in_force`, `standing_row`, `act_classes`, `sureness`,
  `decide`; on an ask `ladder` with `Seats`, the spawn parent, `holders_of_power`, the Owners and one `Candidate` per person
  named); (i) `money` -> `Money` (Line's `read_line`, `needs_hold`, `cap_in_force`, the Grant's maximum from `Allowed`).
  `judge_call` runs (a) to (i) in that order and gives `Judged` (actor, for whom, input with place, power with the Grants,
  Settings, readers, audience, wait, money, times, the seq read); `Judged::view`, `Judged::context`, `Judged::under`.
  `judge_again(read, &Judged)`: on a newer read state, the copy, the actor's standing and key, the machines on the way, Grant's
  `judge_all` with the newer fold, role table and chain at the newer authority moment, and GR-8 again; a no ends in
  `gate.power_ended` with Grant's word in the reason (GA-2).
  Helpers for `call.rs`: `effect_of`, `held_of`, `pack_holder`, `rooting_of`, `scope_row_key`. Words: `judge::words`
  (eight, all under `gate.`). Purposes: `gate.shown_row`, `gate.pack_holder`, `gate.effect`, `gate.destination`.
- **Tests** (10 in `judge.rs`, all passing; the crate has 12): a caller with no Grant is refused with `grant.missing_power`;
  GA-2 (a take-back between `judge_call` and `judge_again` ends in `gate.power_ended`); GA-8 (an agent's read goes with
  `GoBasis::Read`, its write asks); R4 (a withheld row is not in a scan, a count, a cut range, a get, nor in `served()`; the
  pack's own table is given, another pack's and the core's are not); the Owner sees every world, a core body the whole shown
  view; an agent for a person runs under the stricter of two Grants and reads only what both may; GA-10 (an unjoined copy reads
  and writes inside, refuses a send); the audience narrows the view and `bind` refuses a wider row; a machine and a job are
  proved, a job runs only under its pack's own Grant.

## Not built as designed

Each id is a `TRIAL[...]` mark in the code.

- **gate-g3-1, the Owner sees everything.** Scope's notes ask the Gate for "a value that admits every band of every world".
  A `Sight` names one world (`Place.world`) and no notion keeps the list of a vault's worlds, so no `ScopeValue` can say it.
  Built `Reader::Everything`: for each row the view makes a value with one whole-world sight per world of the row and of its
  sources, at band `u8::MAX`, and still calls Memory's rule (a sealed, archived or deleted row stays withheld from the Owner).
- **gate-g3-2, Memory's side rows.** Memory gives `lineage_key(row)` but no inverse, and `mark_key` and `archive_key` are
  private. The view decodes a side row's key (postcard of the row's `RowKey`) itself to find the row it is about.
- **gate-g3-3, a row's band.** Memory's `level_of` is crate-private; `shown()` reads the band from Memory's public body types.
- **gate-g3-4, "an effect that leaves the Store".** RESOLVED in the mail wave: read from the port operations the verb declares (`judge::leaves_store`), no guess. Was: `VerbDecl` has no such field. Derived from money, a loss that leaves
  (money, a secret), `idempotent_outside`, or a check-in class of a send. A body's port call (`CoreCalls::call_port`) also leaves
  and is known only while the body runs; `call.rs`'s `CoreCalls` must apply GA-10 there too.
- **gate-g3-5, a pack as a Grant's holder.** No notion says how a pack's name becomes `Holder::pack(Id)`. Built an id of the
  name under `gate.pack_holder`. Grant (rows), Pack (install) and the Gate must use the same rule.
- **gate-g3-6, a machine's proof.** Machine has no caller proof. A machine's key signs the Gate's challenge under People's
  `people.caller_proof`, checked here; then `holder_stands`.
- **gate-g3-7, the frame before Grant.** Step 2's list has no step for reading the input; the place comes from the frame, so
  it is read before Grant judges at it.
- **gate-g3-8, the role table before Setting.** Grant needs the Setting `grant.role_scope` and Project's chain before the
  step "Setting (the values in force)". Both are read from the same snapshot, so SG-3 holds. Read along the act's chain (Muse
  reads it at the whole world; the design does not say).
- **gate-g3-9, `judge_all` reads the role table per act.** Grant's notes ask the Gate to keep a `RoleTable` per value; there
  is no `judge_all_with`, and combining `judge_with` answers here would rewrite Grant's "strictest of several" rule.
- **gate-g3-10, a reader's clearance.** A Grant carries no band, so a sight from a Grant or a project seat sits at
  `level::RESTRICTED`, as Scope's own room and thread sights do. The docs' clearance per reader has no home.
- **gate-g3-11, a narrowing inside a reach.** A `ScopeValue` only adds sights; a Grant narrowed at a sub-place still gives a
  sight at its whole reach, so the read admits the narrowed place.
- **gate-g3-12, the destination.** DESIGN.md 3.11: the audience is "worked out by the core from the destination's own
  roster, never from a list the caller hands in". The frame (`ActInput`) names a place and a list of people and contacts, no
  destination. Built: the destination is the private thread or room whose place is the act's place (Scope's rows); the people
  the frame names are added as readers (a reader more only narrows, so the caller's list cannot widen what is shown).
- **gate-g3-13, the audience before the body.** The audience rule judges rows shown; they exist only after the body ran. The
  readers are bound before the body (to narrow the view); the rows are judged by `Audience::bind` over `NarrowedView::shown`,
  which `call.rs` must run before the commit.
- **gate-g3-14, two `Undo` types** (Pack's and Check-in's) for one notion; mapped here.
- **gate-g3-15, Check-in's actor is a person.** A machine or a pack acting under its own Grant is handed as an agent with no
  role: its writes always ask. An agent that really has no role does ordinary reversible work with no ask since 22 Dec 2026;
  `WaitFacts::persons_default` keeps that default from a machine, a pack and an act that reaches an effect its pack guards.
- **gate-g3-16, a person's own data.** No notion says whose data a row is about, so `Act::own_data` is never set and Grant's
  `judge_own_data` is never called. It does not fit `ScopeValue` either: a `Place` has no axis for a person (setting-2).
- **gate-g3-17, GR-8 into Check-in.** Check-in takes no value for "the agent's machine is not named for it"; such an agent's
  write is handed the mode `AlwaysAsk` ("its writes wait"). Untested here: it needs a rooted vault (`agent_reach` answers
  `Acts` with no root).
- **gate-g3-18, the payer before the hold.** Check-in's ladder asks whoever pays from `HoldSummary`, which Line writes after
  Check-in in step 2's order. The ladder is built with `pays: None`.
- **gate-g3-19, the owner's own machine.** Nothing says when an effect runs on the owner's own machine, so the line's payer is
  always charged; `Charged::OwnersOwnMachine` is never handed to `needs_hold`.
- **gate-g3-20, the line of a place.** Resolved in the mail wave: Line has the lookup (`core_line::line_of_place`) and
  `money_judged` calls it for `PayerLine::OfPlace`; the mark is gone. `gate.no_line_of_place` stays for "no line of the
  unit at the place or above it".
- **gate-g3-21, which Grant set a line's maximum.** `Allowed.line_maxima` keeps the lowest number, not its Grant;
  `GrantMaximum.grant` names the first Grant the act ran under.
- **gate-g3-22, the challenge.** The fixed `CallReq` has no challenge; `prove_actor` takes one the Gate made and spends.
- **gate-g3-23, public places.** No notion says which places are public (scope-7); `judge_call` takes them as a value.
- **gate-g3-24, Check-in class names.** Pack's own core verbs use `checkin.reversible_work`; Check-in declares
  `checkin.class.reversible_work`. A verb spelled Pack's way finds no `ActClassDecl` and is judged as an undeclared class.
  Packs have no table for their own classes.
- **gate-g3-25, a core body reads everything.** As the brief says, a core verb's body gets the whole shown view. `CoreFacts`
  carries no scope value, so a core verb that reads Memory FOR a caller (a search, a read verb of Memory) cannot narrow it.
  Either `CoreFacts` gains the readers or a core read verb gets a narrowed view too.
- **gate-g3-26, a pack's plain rows are not narrowed.** They have a place but no band, and no rule says which of a pack's
  callers sees which of its rows. Given to the pack's body whole (DESIGN.md 4.3 item 4 says the view is narrowed to the caller).
- **gate-g3-27, no search for a pack's body.** An index row holds words of many rows; it cannot be narrowed row by row, so
  it is never given, and `core_memory::plain_search` over the narrowed view finds nothing. A search must be a core verb with
  the caller's scope (see gate-g3-25).
- **gate-g3-28, an Admin's whole-vault read.** A holder who is no Owner with `memory.read` over `Reach::Vault` gets
  `Everything`, private threads included; N22 (what Owners and Admins see of a private thread) is Scope's "left to build".
- **gate-g3-29, Memory's moves through a narrowed view.** A pack's body that calls Memory's moves hands them the narrowed
  view. They then cannot see the erase mark of a row the caller may not see, so ME-4 ("an erased id never comes back") is not
  checked by the move; its batch only expects the row absent. The commit must check a body's Memory batch against the whole
  view, or Memory's moves must run at the Gate.

### The trial points asked for, plainly

1. **Values a lower rule wants that step 2's table (4.1) does not list.** People: a `Challenge` (nonce, machine, vault,
   moment) and the `Rooting` (made from Vault's part). Grant: the moment; a `Reach`, not a `Place`; the holders on the way.
   Machine (GR-8): the machine the act runs on. Setting: a `ReadAt` with the person and the machine the act is for, beside the
   chain. Scope: the public places (contacts); a `Route` (the world's choice of routes, stored nowhere in the core); the
   contacts the input names; the destination of the act. Check-in: its mode rows, the role defaults, its class declarations,
   the model's answer, the number of live Owners, the veto window, the rung wait and the threshold (Settings); for the ladder
   the project's `Seats`, the spawn parent (Run), the holders of the power and the Owners (Grant), a `Candidate` per person
   (kind, role, power), the payer's hold, the asker's lineage (only the asker is put in `never`). Line: the line row, who is
   charged, whether money can leave, the cap (Setting), the Grant's maximum.
2. **Lower functions that had to be wrapped.** None reads rows of a notion above it. Adapters: `rooting_of` (Vault's part to
   People's `Rooting`); `undo_of` (gate-g3-14); the Check-in `Actor` for a non-person (gate-g3-15); the band of a row and the
   inverse of Memory's side-row keys (gate-g3-2, -3); the machine's caller proof (gate-g3-6); `pack_holder` (gate-g3-5). Taking a
   view rather than values: Setting's `value_in_force`, Line's `cap_in_force` (which reads Setting's rows), Check-in's
   `read_mode_rows`, Project's `parent_chain`, `read_seats`, `roster`, Run's `read_spawn_parent`, Memory's `read_row`; each
   reads only its own notion's rows (Line also Setting's, as 4.3 allows). `holder_stands` is not re-exported at Machine's root.
3. **"The Owner sees everything"** does not fit `ScopeValue` (gate-g3-1); **"a person's own data"** does not fit either
   (gate-g3-16).
4. **What `scope_of` costs on every call, per reader** (the actor, each holder on the way, each person of the audience):
   for each standing Grant of the reader one judgement of `memory.read` and, for a Grant at a project, Project's
   `parent_chain`, which scans `project.in_force` whole and, for each project, `project.revision` by prefix; a whole scan of
   `scope.room` and of `scope.thread`, each row decoded and its log folded; for a person, `project.in_force` scanned again with
   two more reads of each project's state in force (`read_in_force`, `roster`), each scanning its revisions. So four tables
   (`scope.room`, `scope.thread`, `project.in_force`, `project.revision`), the first three whole, nothing cached. Its result
   is a value of one moment, so a cache keyed by `store_seq` would be sound.
5. **Where step 2's order of `call` cannot be followed as written.** The input frame must be read before Grant (gate-g3-7);
   Grant needs a Setting and Project's chain before "Setting" (gate-g3-8); the audience rows exist only after the body
   (gate-g3-13); Check-in's ladder wants Line's hold, which comes after it (gate-g3-18); the route check needs the rows that
   travel, known only at a port call or the effect; the repeat of a call (GA-3, Muse's step 4) is not in the list at all and
   must come before any new work (`call.rs`); the Secret step (lend a key to the broker) is at the effect, after the commit's
   proof (Secret's SE-7), not before the body.

## Open questions and choices marked

- `OPEN[C-07]` (`judge_power`): an act is judged at `Reach::At(place)`; no verb can say it acts on the whole vault.

## Invariants not tested here

- **GA-2 inside the commit**: `judge_again` is tested; that `call.rs` runs it on the newest snapshot just before
  `commit::commit` is G6's.
- **GA-10 at `tick`** (no work of the image is claimed) and for a body's port call: G7's and `call.rs`'s `CoreCalls`.
- **GA-8 end to end**: `does_it_wait` is tested; that a read verb's body answers an empty batch is the commit's (`gate.read_wrote`).
- **GR-8**: needs a rooted vault and a machine named for an agent (G4's fold makes that part).

## Lifted

Nothing. The engine's `src/claim/scoped_read/` and `src/gate/` were not lifted: the lower crates hold the rules.

## For the lead

- `call.rs` (G6): make a `Challenge` per call (gate-g3-22); run `judge_call` (or the steps in its order); build the body's view
  with `Judged::view` on the newest snapshot and the context with `Judged::context`; after the body run `Audience::bind` over
  `view.shown()`, then `judge_again`, then commit; hand `served()` to the receipt and the run's record.
- G2 (`tables.rs`): the core's declaration must declare `grant.role_scope` as a key (Grant declares none; the tests declare it
  with `CompareRule::NotComparable` at the vault and projects) and include Setting's and Memory's kinds; join `judge::words()`
  and the four purposes above.
- Scope's rows (`scope.room`, `scope.thread`, `scope.contact`) are read here keyed by id with Scope's `to_bytes` as the body
  (`scope_row_key`); the core body that writes them must use the same.
- Lower crates: Memory a public `level_of` and the inverse of its side-row keys; Grant a `judge_all_with` and the Grant per line
  maximum; Line a lookup of a line by place; Pack and Check-in one spelling of class names and one `Undo`; Pack a field "its
  effect leaves the Store"; Machine a caller proof; Check-in an `Actor` that may be a machine or a pack.
- Outside crates added: none. Tests use the write handle only as `Store::open_in_memory()` gives it (`set_kinds`, `apply`),
  to make the rows a read state is over; no code outside the tests touches it.

## Size

- `view.rs` 314 lines; `judge.rs` 1,292 lines, of which code 892 and tests 400 (10 tests). Crate tests: 12, all pass.
- `nice -n 10 cargo check -p core-gate`: 19 s the first time (with every lower crate), 0.2 s after a touch.
  `nice -n 10 cargo test -p core-gate`: 24 s for the first test build, 0.7 s after a touch; the tests run in 0.05 s.
