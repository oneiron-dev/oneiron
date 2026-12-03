# pack-agent-definitions: notes (sixth run: a follow-up run on the landed pack, the core's pack tap)

- Lines of Rust, as `tools/check_budget.py` counts them: 1,236 of code, 667 of tests (1,903 in all). The pieces
  marked DONE below stand for 2,939 old lines, the pieces marked PART for 3,202 more; 11,821 old
  lines for the whole brief.
- `cargo check -p pack-agent-definitions` after a one-line edit: 0.26, 0.26 s; `cargo test -p
  pack-agent-definitions` after a one-line edit (build and run): 1.78, 1.71 s. On the builders' machine, shared with
  other builders (load about 16 to 23).
- Tests: 22 (5 of the pure rules, 3 of them properties; 17 through the base host in a rooted vault).

## What the pack is
A definition is a saved recipe for an agent (the pack brief, section 1). Each version is an entity of Memory's
(`agentdef.definition`, in Memory's entity table, indexed by words): its name is the entity's label, its description,
voice and persona hole are the entity's fields, its instructions are the entity's text document and stand nowhere else
(`get` reads them back with `MemoryCalls::read_document`). A new save makes a new version that names the version
before as its source, so an erase of earlier words reaches the later ones (the chief's rule 1); no version is changed
in place (ADEF-I4). Beside each version, a row `agentdef.form` (keyed `<the version's stored id>/form`, in the version
kind's `erased_with`) holds its references only: skills, connectors, models, seat, bound, dials. It is written from
the version's entity, put in the same batch (`MemoryCalls::put_table_row_in_batch`, the core's page 14): its readers
are the version's, and an erase of the version takes it by that lineage. One row per
definition in `agentdef.state` holds ids, numbers and states only: the newest version's number, on or off, retired,
the origin of a fork.

A definition lives at its own place: the place of the call that first saved it. Save, fork, set_off, set_on and
retire are called at that place; from any other place, a wider one too, they are refused `agentdef.not_at_its_place`
with the place to call at, and no write moves a row (the chief's rule 4; the lead's ruling 1). `get` answers the
definition's own place. A read from a wider place sees it.

CHOICE[ADEF-Q1] A is built: the Gate reads no row of this pack; the bound is to become a Grant at an admit and a run's
narrowing at a spawn. Neither is built yet (see the gate below).

## The gate (the pack brief, section 6)
| # | sentence | state | test or need |
|---|----------|-------|--------------|
| 1 | save and admit a resident; its Grant is the bound cut to the giver's; one `made` row | NOT PASSED | ADEF-NEW-6 (the core's tap, landing 70, admits only agents a declaration brings; a resident of this pack is made from a definition a person saves after the install: see "The pack tap" below); G140 |
| 2 | with the hold not lifted, the Gate judges the resident as before | NOT PASSED | ADEF-NEW-6 (no resident can be admitted) |
| 3 | a child spawned from a definition is refused a verb its bound leaves out | NOT PASSED | G31 |
| 4 | a tightening save narrows the resident's Grant in the same act, once | NOT PASSED | ADEF-NEW-1 (a Grant's narrow), G31 |
| 5 | spawn from an off definition refused `agentdef.off`; Member cannot switch on, Owner can; an arriving copy leaves it off | PART | PROVED: a Member cannot switch on and the Owner can (`a_member_cannot_switch_a_definition_on_and_an_owner_can`); the arriving copy as far as the set-up carries it: a second machine given save and not set_on is refused set_on for that power, and after the exchange the definition is off on the first machine and not on at the second (`a_second_machine_without_the_set_on_power_is_refused_and_nothing_is_on_after_the_exchange`, kept out of the proved part: the second machine is not shown the row after the exchange, so it proves no arriving copy). NOT PASSED: a forged arriving row that says on (no test door writes one), the spawn's `agentdef.off` (G31, `agent-dispatch`'s) |
| 6 | a second reader with no Grant at the place gets nothing from get, list, made_from | PART | PROVED for get and list (`a_second_reader_with_no_grant_at_the_definitions_place_gets_nothing_from_get_list_or_made_from`). NOT PASSED for `made_from`: no verb writes a `made` row (ADEF-NEW-6), so the test has none in the vault and its refusals come from the Gate and the state row; not counted as proved |
| 7 | erasing a version erases its document; agents made from it keep their rows; removing a resident erases its `made` row | PART | PROVED, the first half: `erasing_a_version_erases_its_instructions_document_with_the_pack_switched_off` (a scan of every stored row for the instructions, the name and the persona hole, and before the erase: no copy in a table of the pack's own). NOT PASSED, the second half: ADEF-NEW-6 (no resident, so no `made` row) |
| 8 | an admit over the caller's reach is cut or asked once; the last Owner stays | NOT PASSED | ADEF-NEW-6 |
| 9 | no verb leaves the Store, no money, no secret, no Grant asked for itself | PASSED | `the_installed_declaration_asks_nothing_but_the_entry_power_of_the_port_it_fills`, on the declaration the vault holds installed (its pin is the shipped one). RULING (the chief, 04:29, LEAD-RULING-FILLER-GRANT): a filler's entry power, which the port mechanism makes every filler declare, is not "a Grant for itself"; the test asserts the pack asks nothing but the entry power of the port it fills |

## The pack tap (the core's landing 70) and this pack
What the tap covers, in the core's words (its page 24, point 10, and the part on the tap): "declare `d.agents = vec![AgentBrought { .. }]`; after
the Owner's install, `core.call_verb(&ADMIT_AGENT, ..)` admits each once, keyless"; "Refused `pack.agent_not_tapped`
when the declaration in force does not bring the agent"; the agent's id "is fixed by (pack, agent, digest)". And of
this pack by name: "a definition a person saves at run time is NOT brought by the declaration, so the tap does not
cover it: bring the residents you admit as `agents` (one tap), or the Owner admits each himself (`people.invite` and
`grant.give` by hand)."

What it does not cover here: every resident of this pack is made from a definition a person (or an agent) saves after
the install. The pack brings no agent of its own (the old seeded roster of `manifest.rs` becomes files OTHER packs
declare, G14). A declaration is fixed in the build, so no save adds an `AgentBrought` to it; an agent declared to stand
for any later definition would bend the tap, and is not built. So `d.agents` stays empty and `agentdef.admit` stays
refused `agentdef.not_built`, its message naming the tap's word and ADEF-NEW-6
(`an_admit_from_a_definition_a_person_saved_lets_nobody_in_and_names_the_need_the_tap_leaves_open`: the core's screen
`pack.agents_brought` of the declaration shows no agent; the admit lets nobody in and opens no ask; run red: the
refusal named G6-15). The Owner's admission by hand (`people.invite` and `grant.give` at the door) ties no Grant to a
definition's bound and writes no `made` row, so it passes none of sentences 1, 2, 7 (second half) and 8, and no verb
of this pack stands in for it. What is missing is ADEF-NEW-6 (`CORE-CHANGE-REQUESTS.md`). G6-15 (a body's nested
`people.invite`, `people.accept`, `grant.give`) stays refused `gate.no_key_here` by the core's choice: the tap is its
answer, and ADEF-NEW-6 asks the same answer for one agent named by a person's own act.

For the ruling ADEF-NEW-6 will need: the tap's verb runs under `people.invite`, which a pack must ask in `grant_asked`;
sentence 9 says the pack asks no Grant for itself, and the chief's ruling LEAD-RULING-FILLER-GRANT covers a filler's
entry power only. An admit built on the tap, or on ADEF-NEW-6 in the tap's shape, needs that ruling for
`people.invite`.

## Rows a held call names (the core's landings 61 and 70)
The body makes no nested call: it calls `core.memory()`, `core.owners()` and `core.called_by_a_body()` only. So no call
of this pack may be held, none has rows to name in `ActInput::binds`, and there is none to prove through the base host.
The keys of a definition's rows are published at the crate root for a caller that names them: `state_key(&Id)`,
`version_key(&VersionRef)`, `form_key(&VersionRef)` (`the_published_keys_name_the_rows_a_save_writes_and_a_switch_changes_the_state_row`:
each names the row a save writes, and a switch writes the state row at its key; run red: the keys were private). The
test that kept a hand copy of the form key uses the published one. No kind is marked `named_by_callers`: the verbs
other packs call are reads and the hub's fill, none held with a caller's named row. A caller that names `state_key` in
a held call of ANOTHER pack's verb has it read through its own view (the core's page 15): a row its view does not give
is frozen as not there and covers nothing.

The four every pack owes: installed and used with no step by hand
(`installed_and_used_with_no_step_by_hand_a_saved_definition_reads_back_whole`); close, reopen and tick
(`close_reopen_and_tick_give_the_same_definition_once`); a second reader (sentence 6); an erase with the body switched
off (sentence 7's test).

The mends of the second reading, each proved through the base host: a write from the world on a definition saved in a
project (`a_write_called_from_the_world_on_a_definition_saved_in_a_project_changes_no_row`); the state after the
newest version is erased (`after_the_newest_version_is_erased_get_list_and_save_go_on_from_the_one_before`); an
agent's save (`an_agents_new_definition_that_names_a_model_list_is_saved_off_until_the_owner_switches_it_on`); the Owner's widening
(`a_save_makes_a_new_version_and_a_members_widened_model_list_switches_it_off_the_owners_does_not`). The form row
beside its version (ADEF-NEW-4): `a_versions_form_row_is_written_from_the_version_and_goes_with_its_erase_and_the_next_lands_at_a_new_key`.

## The old code, piece by piece
| piece (brief, section 3) | mark | old lines | new | state |
|---|---|---|---|---|
| save, fork, what a save may change (`agent_def/doors.rs`, `widening.rs`) | PORT | 1,579 | `body/write.rs`, `rules.rs` | DONE for save and fork, with the refusals listed below |
| three powers (`powers.rs`) | PORT | 432 | the declaration's powers and presets | DONE; read line by line in the third run: see "Rules kept" |
| the models a definition may use (`models.rs`) | PORT | 313 | `rules.rs::models_within`, `compare` | DONE (FIX 4472, 9558 as properties) |
| whether its writes land or wait (`plan_mode.rs`) | PORT | 292 | `Bound::propose_only` | PART: read line by line; see "Rules kept" and the line for the lead |
| the portable form (`portable.rs`, `portable_knowledge.rs`, `agent_facets.rs`) | PORT | 557 | `portable.rs`, `take_fetched` | PART: a pure module with a ceiling on the bytes it takes in; it reads this pack's own encoding, NOT yet the old facets (see "What is NOT done") |
| the declaration and the fields (`store/agent_definition.rs`, `types.rs`, `tables.rs`, `mod.rs`) | REWRITE | 615 | `lib.rs`, `forms.rs`, `declaration.rs` | DONE |
| admit a resident (`setup_plan.rs`) | REWRITE | 324 | `agentdef.admit` refuses `agentdef.not_built` | NOT STARTED: ADEF-NEW-6 (the tap does not cover it) |
| who was made from what, a fork's origin (`made_by.rs`, `creating_*.rs`, `portable_binding.rs`, `portable_source.rs`) | REWRITE | 1,274 | `MadeSeen`, `made_from`, `forked_from` | PART: the fork's origin and the read are built, `made` keyed by the definition first; no verb writes a `made` row yet (admit: ADEF-NEW-6; spawn: `agent-dispatch`'s) |
| off, a tightening and the living (`tree_pause.rs`) | REWRITE | 686 | `set_off`, `Saved::still_to_narrow` | PART: the answer names those made from it as still to narrow; the narrowing is ADEF-NEW-1 and G31 |
| shipped definitions as files (`manifest.rs`) | REWRITE | 385 | none | NOT STARTED: G14 |
| a fetched definition taken in (`agent_admission.rs`, `import_notice.rs`) | REWRITE | 393 | `take_fetched` | PART: lands off, written as imported; the notice of a place that does not cover the install's machine is not built; built against the brief of `hubs` (NAMES[hubs]) |

## Rules kept, and rules changed by a ruling
- A model list that leaves the version before (a model it did not name, or a cleared list) is the Owner's, and
  applies when he makes it (old `agent_def/widening.rs`, FIX 4472): the Owner's own save keeps the definition as it
  was; anyone else's switches it off until `agentdef.set_on` (#8850), and `Saved::on` says so. A narrowed list (FIX
  9558) is anyone's. The old compaction model, model tier and dreaming model held inside the same choice are not
  fields of this pack's `Definition`: they are the model routing's (`model-routing`) and are not carried here.
- After an erase of the newest version, the state row keeps its count: get and list read the newest version still
  shown, a save goes on after the count, and since the erased version's models are not known that save counts as one
  that leaves them (off, unless the Owner saves).
- A save names the newest version it read (`after`); a save after another save is refused `agentdef.not_the_newest`.
- A fork starts as its origin stands (off if the origin is off); a fetched definition lands off, written as imported.
- A fork's batch expects its origin's state row as the fork read it: a fork racing a set_off of its origin is
  refused, not landed on (no test through the base host: it commits a body's batch in the step that runs it).
- An AGENT's new definition (old `agent_def/doors.rs`, the agent-authored create, FIX 4472 "a grant lends no model
  choice") that names a model list, or reaches past its author's slice, is a proposal no dispatch runs: saved OFF
  (`Saved::on` false, the state row off, the receipt word `agentdef.receipt.proposed`) until the Owner's
  `agentdef.set_on`. The slice the body reads today is the act's place: a bound place past it counts as past the slice,
  and so do the skills, connectors and verbs it names, until the body can read its author's Grant (ADEF-NEW-5; the
  side the old code takes when no grant is found). One that names none of them lands on; a person's lands as before.
- The class and the undos (the lead's rulings on this run): `retire` is `reversible_work` with `Undo::OneWay`: the
  versions are archived, not deleted, and Memory's restore brings them back; the mark alone is one-way, so the act
  holds on silence (the brief names no ask of the class `delete_items`). Who may retire: the old `agent_def/doors.rs`
  has no retire door, so the holder of `agentdef.save` at the place retires, as it stands. A retired definition is not
  saved again and not switched on.
- `save` names `save` as its undo: a save of the version before restores what acts and the history keeps both. LIMIT:
  untrue for a first save, whose end is `set_off`.
- `set_off` names `set_on` as its undo: the true undo, under its own power (a Member does not hold it).
- Each field a caller writes has one ceiling in code (`rules::ceilings`: 4,096 bytes for the name and each reference,
  65,536 for the description, 1 MiB for the instructions, 4,096 entries per list), named in the refusal
  `agentdef.over_ceiling` (the chief's rule 5). The fetched bytes of a take: 4 MiB (`portable::FETCHED_BYTES`).
- `powers.rs` (read line by line): the two powers an agent holds beside its definition (`spawn`, `save_agent`) are
  Grant powers now (`agentdef.save` in the presets; a spawn is `agent-dispatch`'s); "a definition carries none, so it
  can neither grant one nor clear an owner's OFF" is kept by the Grant's give, which cuts a bound's verbs to what the
  giver holds (ADEF-NEW-6 for the admit); "a parent switches a power off for a child; only the owner switches it back on
  above the parent's" is the core's narrowing (ADEF-NEW-1, G31); "an authored definition by a holder whose
  `save_agent` is off is refused" is the Gate's power check of `agentdef.save`.
- `plan_mode.rs` (read line by line): the plan mode (required, optional, off) is "the owner's authority over one agent,
  not part of its definition: a saved, travelling or packed definition carries none". This pack carries only
  `Bound::propose_only`, a narrowing a definition asks for (it can only narrow at the give); the plan mode itself is
  not this pack's: a line for the lead.

## The refusals of the old `agent_def/doors.rs`, one by one
- "agents.put creates a new definition; use the update door for an existing row", "agent-authored definitions cannot
  assert fork lineage or a reserved logical id": KEPT. An agent's save (Memory's writer of the act says Agent) makes a
  new definition only; its save of a new version and its fork are refused `agentdef.agent_creates_only`.
- "author cannot replace its own definition through agents.put": KEPT by `agentdef.agent_creates_only` today: every
  author an agent's definition is made into is an agent, and an agent saves no new version of any stored definition.
  The narrower check on the author's own `made` row (and its word) comes back with the verb that writes a `made` row
  (the admit, ADEF-NEW-6, or a spawn's note); no word is declared that no code ends in.
- "agent definition id is already occupied": KEPT. A new definition's id is made from the act; the state row is put
  expecting it absent.
- "agent definition revision changed" (a concurrent write): KEPT as `after` (`agentdef.not_the_newest`) and the batch's
  expectation of the state row's version.
- "agent authoring requires a leased attempt", "authoring lease is no longer held by this worker": DROPPED (the brief:
  the author's lease is one place, a1 and a20, the core's).
- "setup requires the author's live credential", "author definition is not active and approved": the Gate's judgement
  of the caller's Grant; under A an off definition's residents are narrowed (ADEF-NEW-1, not built).
- "only the vault owner brings back a proposed change it answered", the charter revision: DROPPED with
  `proposed_change.rs` and the acting revisions of another pack.
- A version's references are read only when the view gives the version itself: the form row is written from the
  version (ADEF-NEW-4, landed and used), so its readers are the version's, and the body reads the version first.

## The writer and the source
Every row is written with Memory's writer of the act (`MemoryCalls::writer()`: a human, an agent, or outside the
vault's people), never a class the body picks; the version's source follows it (a person's statement, a model's
output, an import), and a fetched definition is `Source::Imported`.

## What stays after an erase, and why
- An erase of a version takes its entity (its label and fields: the name, description, voice, persona hole), its
  document (the instructions), its index entries, its lineage and its `agentdef.form` row, and every later version
  that names it as a source.
- The `agentdef.state` row of the definition stays: ids, numbers and states only (no word). Reads go on from the newest
  version still shown; a definition whose every version is erased reads `agentdef.no_such_definition` and is not listed.
- `agentdef.made` rows stay (agents keep their rows, the brief's sentence 7); they hold ids and a moment only.

## The form row and its version (ADEF-NEW-4, landed with the core's landing 41 and used)
The row `agentdef.form` at `form_key(made)` names as its SOURCE the version's entity at `version_key(made)`, put in
the same batch (`MemoryCalls::put_table_row_in_batch`), and is looked up by `form_key(made)`. Proved through the base
host (`a_versions_form_row_is_written_from_the_version_and_goes_with_its_erase_and_the_next_lands_at_a_new_key`): the
stored lineage of the form row names the version's entity; the erase of the version, with the pack switched off,
leaves no form row and no lineage of it and no row that holds its references (a scan of every stored row), and the
erase's mark keeps its key shut (the core's page 18); the next save puts its form row at a new key and reads back.
LIMIT of the proof: "a reader not shown the version is not given the form row" holds by the Gate's door (the row's
readers are its source's, the core's page 14) and the stored lineage above; no door through the base host shows a row
of a pack's plain table apart from the pack's own reads, which take the version first (`memory.read_row` gives no row
of a plain table of a pack's; an entity is not redactable, `memory.not_redactable`), so no test calls it as a reader.

## What is NOT done
- The admit (ADEF-NEW-6), the narrowing of the living at `set_off` and a tightening save (ADEF-NEW-1, G31), the spawn's
  narrowing (G31), shipped definitions as files (G14), dial values at the new person (G140, G80).
- The old shared form is not ported: the folder of facets (`identity.md`, `policy.md`, `skills.json`,
  `knowledge/*.json`) with its rules (the closed facet paths; the policy schema `oneiron.agent-policy.v1` and a
  canonical entity id; identity, name, description and version agreeing with the policy and the manifest; one pinned
  skill reference per dependency, unique, version at most 128 bytes; knowledge with no foreign rows; the travel form,
  FIX 2041; each travelling skill revalidated, FIX 3276). Its input is the `hubs` pack's common source path and the
  forms of `hubs.taker`, which `hubs` has not published: the lead's ruling forbids guessing them. `take_fetched` reads
  this pack's own encoding behind the ceiling until then.
- The old record ASKED past a byte bound and kept any length; that ask is not carried: a body asks nobody, so the
  bounds are ceilings in code, set high, and no Setting refuses a length.
- The brief's error words `agentdef.off` (a spawn from an off definition, `agent-dispatch`'s) and
  `agentdef.unknown_skill` (a check against the skills pack's names), and its receipt words `admitted` and `narrowed`,
  are not declared: no code says them yet. They come with the spawn, the skills check, the admit and the narrowing.
- No count of definitions or of versions is carried (the design's choice 4; the lead's ruling).
- Two machines that each save the same definition before an exchange make two versions of one number with one entity
  key (the origin `<definition>/v<n>`); the version number is a count. To be settled with the second machine's tests.
- `agentdef.made` is written by no verb yet: the admit (ADEF-NEW-6) and the spawn (`agent-dispatch`). The admit's forms
  `AdmitArgs` (read, then refused `agentdef.not_built`) and `Admitted` (its answer) wait for ADEF-NEW-6.

## Names other packs lean on
`agentdef.get` answers `DefinitionSeen` (in `src/forms.rs`, field order fixed; `place` is the definition's own place,
`fields.seat` AS SAVED, `None` when the definition names none, so a get, edit, save round trip pins no default; the
seat resolved with `agentdef.default_seat` is `agentdef.seat_of`'s answer alone, and `agent-dispatch` reads it there). The ids: a definition's is
`Id::of(Purpose "agentdef.definition", &[the first act's stored id])`, a version's is Memory's entity id of the kind
`agentdef.definition` with the origin `<definition id, hex>/v<number>`. Powers: `agentdef.save`, `agentdef.set_on`,
`agentdef.admit`, `agentdef.get`, `agentdef.seat_of`.
The keys of a definition's rows, published at the crate root for a caller that names them in `ActInput::binds`:
`state_key(&Id) -> RowKey` (the state row: on or off, retired, the newest version), `version_key(&VersionRef)` (the
version's entity), `form_key(&VersionRef)` (the version's form row). The pack brings no agent (`d.agents` is empty).

`agentdef.seat_of` (asked by `agent-dispatch`): a read by the agent's id, under its own name as its power, in
`SeatOfArgs { agent }`, out `SeatOf { definition, version, on, retired, seat }`, the seat resolved (the version's, or
the default seat in force). It reads the `made` row that names the agent at the call's place; NO verb writes a `made`
row yet (the admit waits for ADEF-NEW-6; a spawn is `agent-dispatch`'s act, and this pack offers it no verb to note one),
so today it answers `agentdef.no_such_agent` (test `seat_of_an_agent_no_definition_names_answers_no_such_agent`); the
door for an agent made from a definition (on, then off, then retired) waits for that writer. A look-up by the agent
reads the `made` table at the place (it is keyed by the definition first; a linear scan, kept) until that writer adds a key by the agent. It fills `hubs.taker` (operation `hubs.taker.take`) with `agentdef.take_fetched`.
The whole list: `NAMES.md` of the run.
