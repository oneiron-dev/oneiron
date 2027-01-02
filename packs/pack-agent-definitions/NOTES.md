# pack-agent-definitions: notes (ninth run: a mend of the second reading, the retired admit and sentence 6)

- Lines of Rust, as `tools/check_budget.py` counts them: 1,339 of code, 816 of tests (2,155 in all); this run added
  3 lines of code (a retired definition is refused before its version is read) and 33 of tests. The pieces marked
  DONE below stand for 2,939 old lines, the pieces marked PART for 3,526 more (the admit, `setup_plan.rs`, 324, PART);
  11,821 old lines for the whole brief.
- `cargo check -p pack-agent-definitions` after a one-line edit: 5.24 s; `cargo test -p pack-agent-definitions`
  after a one-line edit (build and run): 2.71 s. On the builders' machine, shared with other builders.
- Tests: 27 (5 of the pure rules, 3 of them properties; 22 through the base host in a rooted vault, two of them on a
  hosted vault).

## The gate (the pack brief, section 6)
| # | sentence | state | test or need |
|---|----------|-------|--------------|
| 1 | save and admit a resident; its Grant is the bound cut to the giver's; one `made` row | PART | PROVED: `an_owners_own_admit_makes_one_agent_from_a_saved_version_with_its_bound_once` (the Owner's own act at the vault's place: one agent in, its Grant exactly the version's bound, one `made` row naming the version and the giver; a second admit of the same version is the core's `pack.agent_admitted_already` and writes nothing; run red: refused `grant.missing_power` for `people.invite` until the pack asked it). The bound is not CUT to the giver's, and the cut is NOT EXERCISED: the Owner holds every power, so no test reaches a cut; a power past the caller's is REFUSED before any ask, by the core (sentence 8), and a cut needs ADEF-NEW-1. NOT PASSED: the accept on a named machine (the core admits keyless, no machine; G6-15), a bound that names places (ADEF-NEW-7) or keeps writes as proposals (G31): refused `agentdef.not_built`, never widened (`an_admit_from_a_bound_the_core_would_widen_is_refused_and_names_its_need`); dial values at the new person (G140) |
| 2 | with the hold not lifted, the Gate judges the resident as before | NOT PASSED | the admitted agent is keyless: its next act comes through a run (`agent-dispatch`'s spawn, G6-15, G31); nothing of this pack can act as it through the base host yet |
| 3 | a child spawned from a definition is refused a verb its bound leaves out | NOT PASSED | G31 |
| 4 | a tightening save narrows the resident's Grant in the same act, once | NOT PASSED | ADEF-NEW-1 (a Grant's narrow), G31 |
| 5 | spawn from an off definition refused `agentdef.off`; Member cannot switch on, Owner can; an arriving copy leaves it off | PART | PROVED: a Member cannot switch on and the Owner can (`a_member_cannot_switch_a_definition_on_and_an_owner_can`); the arriving copy as far as the set-up carries it: a second machine given save and not set_on is refused set_on for that power, and after the exchange the definition is off on the first machine and not on at the second (`a_second_machine_without_the_set_on_power_is_refused_and_nothing_is_on_after_the_exchange`, kept out of the proved part: the second machine is not shown the row after the exchange, so it proves no arriving copy). NOT PASSED: a forged arriving row that says on (no test door writes one), the spawn's `agentdef.off` (G31, `agent-dispatch`'s) |
| 6 | a second reader with no Grant at the place gets nothing from get, list, made_from | PASSED | `a_second_reader_with_no_grant_at_the_definitions_place_gets_nothing_from_get_list_or_made_from`: get and list at the home world; `made_from` with a `made` row in the vault: the Owner admits at the vault's place (ADEF-NEW-6, landed) and reads the one row there, and a reader with no Grant there, and a member of another world, are refused it (run red: without the Owner's admit the Owner's `made_from` is empty and the test fails) |
| 7 | erasing a version erases its document; agents made from it keep their rows; removing a resident erases its `made` row | PART | PROVED, the first half: `erasing_a_version_erases_its_instructions_document_with_the_pack_switched_off` (a scan of every stored row for the instructions, the name and the persona hole, and before the erase: no copy in a table of the pack's own). NOT PASSED, the second half: ADEF-NEW-8 (a heard `people.person` change says only Written, Changed, Archived or Erased; no form of the person's row is reachable through `core-pack-api`, so the pack cannot tell a removal from a rename or a let-back-in) |
| 8 | an admit over the caller's reach is cut or asked once; the last Owner stays | PART | PROVED, as the core's half reaches: `an_admit_naming_more_than_its_caller_holds_is_refused_before_any_ask_and_admits_nobody` (a member without `people.invite` admits none; with it, a Grant naming a power the caller lacks at the vault is refused `gate.outside_the_place` before any ask; nobody in; the Owner stays) and `the_ask_of_a_persons_admit_shows_the_versions_digest_label_and_grant` (a caller within reach is asked ONCE, by the core's ask, which shows the agent, the version's digest, label and Grant; run red: under the class `member_add` the outer act asked first and its ask showed no admission). NOT PASSED: refused with the PACK's word before the core is called (ADEF-NEW-5: a body cannot read its caller's Grant); CUT instead of refused (the core refuses; ADEF-NEW-1) |
| 9 | no verb leaves the Store, no money, no secret, no Grant asked for itself | NOT PASSED | ADMIT-INVITE-CEILING. The declaration asks `people.invite` for the pack beside the filler's entry power, which the sentence as written forbids: the core's admission is a nested call judged under every pack on the way, this one too (CHOICE[G1-grant] of the core), so without it no admit passes (seen: with the filler's entry power alone, the Owner's own admit is refused `grant.missing_power`, "no standing Grant gives people.invite here"). `the_installed_declaration_asks_only_the_fillers_entry_power_and_the_invite_its_admit_is_judged_under` pins what the installed declaration asks (its pin is the shipped one). The rest of the sentence holds: no verb leaves the Store (no request shape), no money, no secret; the pack has no job, and the core refuses the admission in an act the pack started, so no act of its own can use the power |

## The pack tap (the core's landing 70) and this pack
What the tap covers, in the core's words (its page 24, point 10, and the part on the tap): "declare `d.agents = vec![AgentBrought { .. }]`; after
the Owner's install, `core.call_verb(&ADMIT_AGENT, ..)` admits each once, keyless"; "Refused `pack.agent_not_tapped`
when the declaration in force does not bring the agent"; the agent's id "is fixed by (pack, agent, digest)". And of
this pack by name: "a definition a person saves at run time is NOT brought by the declaration, so the tap does not
cover it: bring the residents you admit as `agents` (one tap), or the Owner admits each himself (`people.invite` and
`grant.give` by hand)."

Since ADEF-NEW-6 landed (the core's landing 90), the pack's residents are made by `pack.admit_agent_of_act` in a
person's own act, not by the tap: `d.agents` stays empty (the old tap test is turned round into the admit's tests).

## The admit (ADEF-NEW-6, landed) and the Grant of power it gives
- WHO MAY ADMIT: a person whose own act, at the door, calls `agentdef.admit` at the definition's own place, holding
  `agentdef.admit` (the Owner by his own proof; an Admin by the preset; anyone else by a Grant that names it) AND
  `people.invite` at that place (the core's invite path: never stronger than it; at a world place the Owner is refused
  `grant.missing_power`, so a definition to admit from is saved at the vault's place). Never a job (the pack has none),
  an entry that hears, a hook or another pack's body: the core refuses the admission in any act that is not a
  person's own (`pack.agent_not_tapped`).
- WHAT THE ASK SHOWS: one ask, the core's, for anyone but the Owner: the agent (`agentdef.def_<definition id, hex>`),
  the DIGEST of the version (the hash of the whole saved version in the pack's encoding: name, description,
  instructions, skills, connectors, models, voice, persona hole, seat, bound, dials), its LABEL (the version's name)
  and its GRANT (the bound's verbs, at the whole vault). The outer act is declared the pack's own reversible work (it
  writes only the `made` row) so the person is not asked twice. The class of the member add is the core's: its ask is
  `checkin.class.member_add`. Declared `member_add`, the outer act was held on an ask of its own before the body ran
  (seen in this run): that ask showed no admission (`admits: None`), a caller naming a power past theirs was asked
  instead of refused before any ask, and the core's ask would follow it. So `reversible_work` is the class that is
  true for the outer act, as in the core's own example pack (`proofs-host`, `example_packs/admit_of_act.rs`). The call names the state row, the version's entity and
  its form row in `ActInput::binds`: a change to any of them between the ask and the yes asks again.
- THE AGENT'S GRANT NEVER EXCEEDS THE ADMITTING PERSON'S: every power of it must be one the caller holds at the whole
  vault, or the core refuses before any ask (`gate.outside_the_place`). It never exceeds the version's bound either: a
  bound that names places or keeps writes as proposals, which the core's vault-wide Grant would widen, is refused
  `agentdef.not_built` (ADEF-NEW-7, G31). A definition that is off (`agentdef.off`) or retired admits nobody.
- ONCE: the agent's id is fixed by (pack, agent, digest): a second admit of the same version is the core's
  `pack.agent_admitted_already` and writes no second `made` row; a newer version is another agent. Nothing admits by
  itself: the pack has no job, and its removal is not yet heard (ADEF-NEW-8).
- The pack's own Grant asks `people.invite`, as a ceiling of the caller's act: sentence 9 is NOT PASSED for it
  (ADMIT-INVITE-CEILING).
- AFTER A HOLD the body asks the core's outcome of its admission (`core.inner_outcome`) BEFORE it reads the
  definition's state again: an admission the core applied gets its `made` row though the definition was set off
  since (the answer's `definition_stopped` then says `agentdef.off`), and one whose answer is
  not at hand (`DoneNotAtHand`) names the agent by the core's own id, `admitted_agent_id` (the pack, the agent's name,
  the digest; checked against the agent the core admitted). Only an admission not yet applied is refused by the
  state. Seen on the base host: a definition set off during a person's held admit changes a row the call named, so
  the yes does not apply the admission and the run again is refused `agentdef.off`, with no agent and no row
  (`a_definition_set_off_during_a_held_admit_lets_nobody_in_and_writes_no_made_row`). A person's held admission is
  never applied on the base host today: at the yes the core refuses it `gate.no_key_here` (it signs with the key of
  the person whose act it is, which no machine keeps; also signed in at a hosted machine). The applied half of the
  mend is reached only when the core applies it: ADMIT-HELD-KEY.
- A RETIRED definition admits nobody and is refused `agentdef.retired` BEFORE its version is read: retire archives
  every version, and the act's view shows no archived row, so the version cannot be read to make the request again
  (the digest is the whole saved version's). Seen on the base host: a definition retired during a person's held admit
  changes the state row the call named, so the yes does not apply the admission, and the run again is refused
  `agentdef.retired`, with no agent and no row (`a_definition_retired_during_a_held_admit_is_refused_retired_and_writes_no_made_row`;
  run red: refused `agentdef.no_such_definition`, the version read before the state). LIMIT: an admission the core
  APPLIED and then a retire before the act runs again would leave the agent in with no `made` row: the body cannot ask
  the core's outcome without the request it was made with, nor read its archived version (ADMIT-RETIRED-OUTCOME). No
  base-host path reaches it today (ADMIT-HELD-KEY: a person's held admission is never applied).

## Rows a held call names (the core's landings 61 and 70)
The admit's nested `pack.admit_agent_of_act` is the pack's one call that may be held: it names in `ActInput::binds`
the state row, the version's entity and its form row, every row its request is made from; proved through the base host
by `the_ask_of_a_persons_admit_shows_the_versions_digest_label_and_grant` (a held admission, one ask).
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
| admit a resident (`setup_plan.rs`) | REWRITE | 324 | `body/admit.rs`, `agentdef.admit` by `pack.admit_agent_of_act` | PART: the admit, its ask and its `made` row are built; the removal heard is ADEF-NEW-8, a place-bound or proposal-only bound ADEF-NEW-7 and G31 |
| who was made from what, a fork's origin (`made_by.rs`, `creating_*.rs`, `portable_binding.rs`, `portable_source.rs`) | REWRITE | 1,274 | `MadeSeen`, `made_from`, `forked_from` | PART: the fork's origin and the read are built, `made` keyed by the definition first; the admit writes a `made` row (ADEF-NEW-6, landed); a spawn's is `agent-dispatch`'s |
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
- A new definition (old `agent_def/doors.rs`, the agent-authored create, FIX 4472 "a grant lends no model choice")
  that names a model list, or reaches past its author's slice, is a proposal no dispatch runs: saved OFF (`Saved::on`
  false, the state row off, the receipt word `agentdef.receipt.proposed`) until the `agentdef.set_on` of somebody who
  holds that power. The slice the body reads today is the act's place: a bound place past it counts as past the slice,
  and so do the seat, skills, connectors and verbs it names, until the body can read its author's Grant (ADEF-NEW-5;
  the side the old code takes when no grant is found). Of a fork that says only its change, what its base has counts
  as lent. One that names none of them lands on, and so does the save of one who holds `agentdef.set_on` himself and
  acts in no agent's run: the second act would be his own. THE AUTHOR'S POWER decides and not whether he is a person or
  an agent: a member without that power gets what an agent with the same Grant gets.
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
  assert fork lineage or a reserved logical id": DROPPED (row agent-saves-a-document-version). The power to save
  decides, not who writes: an agent that holds it saves the next version and forks, under the same checks of what a
  save widens as a person. `agentdef.agent_creates_only` stays declared for the receipts that hold it; no act ends in it.
- "author cannot replace its own definition through agents.put": DROPPED with it. An agent runs from the exact version
  its `made` row names, so a save of its own definition changes nothing of the agent that is made already.
- "agent definition id is already occupied": KEPT. A new definition's id is made from the act; the state row is put
  expecting it absent.
- "agent definition revision changed" (a concurrent write): KEPT as `after` (`agentdef.not_the_newest`) and the batch's
  expectations: the state row as read, the new version's entity absent. A save that waited for a yes while another came
  is joined to that one instead ("The document of a definition").
- "agent authoring requires a leased attempt", "authoring lease is no longer held by this worker": DROPPED (the brief:
  the author's lease is one place, a1 and a20, the core's).
- "setup requires the author's live credential", "author definition is not active and approved": the Gate's judgement
  of the caller's Grant; under A an off definition's residents are narrowed (ADEF-NEW-1, not built).
- "only the vault owner brings back a proposed change it answered", the charter revision: DROPPED with
  `proposed_change.rs` and the acting revisions of another pack.
- A version is read only when the view gives its entity: the form row and the document's operations are written from
  it (ADEF-NEW-4, landed and used), and the body reads the entity first.

## The writer and the source
Every row is written with Memory's writer of the act (`MemoryCalls::writer()`: a human, an agent, or outside the
vault's people), never a class the body picks; the version's source follows it (a person's statement, a model's
output, an import), and a fetched definition is `Source::Imported`.

## The document of a definition (row agent-saves-a-document-version)
- ONE document per definition, of the kind `agentdef.document` (an owned tree, `Declaration::definitions`), at an id
  made of the definition's. All that its versions say is in it once, as blocks: the entries of the instructions under
  their own ids, and beside them, under ids that begin with `agentdef.`, the name, the description, the lists and what
  the definition is made of. A version is a CUT of it.
- A version's entity (`version_key`) is an anchor: it holds the name as its label and nothing else, and every operation
  its save writes in the document is written FROM it. So the erase of a version, with the pack off, takes exactly the
  words that save brought, and of the later versions what came from them, as before.
- `agentdef.version`, one row per save, outlives the erase: the label, the cut, who, when, and whether the save stopped
  the definition. Its key is of the label AND the act, so two saves that gave one number on two machines both stand.
  `agentdef.form` keeps the cut beside the anchor.
- WHAT A SAVE CALLS ITS MODELS (the name and the line of guidance beside each id) is words, and the document keeps a list
  as one value in a cell, which no search reads. So the words stand in an entity of their own, `agentdef.model_labels`,
  one for each save that says any, by the id of that save, and the cell with the ids names the save. It is written from
  the version's anchor in the same act and goes with its erase; then the ids stand alone. A list of ids alone says that
  there are no names, in every form of a save, a fork's change too. The digest an admission shows is of the ids and the
  names, as before; the digest a launch records is of the ids alone, as the Gate has always made it.
- A LABEL (`VersionRef`) with one save is that save's cut, and never another. With two it is both together; each is read
  by itself with `agentdef.resolve` (`Cuts`, `InspectCut`). The newest version is the document as it stands, whoever
  saved last: no arrival decides. What has to stay what it was is not read by a label: a fork and a pin keep the cut they
  were made at, a `made` row the cuts and the digest the agent was admitted with, and a recorded run is read back at the
  cuts that give the digest the Gate recorded.
- AN AGENT THAT HOLDS ITS DEFINITION BY THE BINDING ALONE (bound at the vault, with its powers at one project) is given
  the cuts its `made` row keeps and nothing else of the document. The Gate holds to that at the door to Memory
  (`core-gate-read`, `view/own_definition.rs`): the document as it stands, a save made beside its own under one number
  and a later save are not shown, and not one row of them is given to the pack's body. So every read answers it that
  cut, the one that names no version too, and `Cuts` tells it of its own save alone. The same holds for the versions its
  own stands on: who saved them, and when, is told of the save it was bound on. Two saves that changed nothing have one
  cut, so the `made` row keeps the acts of its saves too (`MadeRow::saves`). Where the row of that save is not here, the
  read is refused and the save made beside it is not told in its place. Who may read the document in Memory reads
  all of it, as before.
- TWO SAVES OF ONE VERSION on two machines are joined entry by entry, and inside one entry word by word: what either
  took out is out, what either put in is in. A list (models with their names, connectors, skills, verbs, places) is one
  value: one of the two stands, on every machine the same one, and the save that joins them can be saved over again.
- A DEFINITION FROM BEFORE it had a document is read as it was written and its rows are never changed. Its next save
  lays out the document, which says only what it changes of that last old version. The version is the same on every
  machine that holds it, so two machines that both do this first write over one base and no baseline is copied.
- A PARTIAL FORK's document says only its change, and which version that is of: pinned to its cut, or followed to the
  newest. The rest is read from there at each launch. A change that no longer fits a base that moved refuses a launch
  and an admission; `agentdef.get` and an inspection leave it out, so the fork can be read and mended.
- A SAVE FROM SOMEBODY WITHOUT THE POWER waits as a whole call: the Gate asks a holder, with the exact words and the
  version they were written on. On the yes it is judged again and saved once. Where another save came meanwhile, what
  the caller changed of the version he read is changed in what stands now. Which rows a save or a fork was made on, and
  the power that reads them, the body tells the Gate (`CompiledBody::made_on`): who may not read them asks nobody.
- A RUN THAT READS ONLY WHAT IT WAS GIVEN (a fork of the kind `function`) is given, of each definition it was made from,
  the exact version's entity and the rows the body names (`CompiledBody::words_of`): the document, and what each save of
  it calls its models.
- ON AND OFF. The state row is written by the first save and by a switch, and by no later save, so a save made on a
  machine that has not seen a switch does not undo it. A save that stops the definition says so in its own row, and the
  switch that starts it again names the saves it has seen: one it did not know of still stops it.

## What stays after an erase, and why
- An erase of a version takes its entity (its label: the name), the operations it wrote in the document (its words and
  lists), what it called its models, their index entries, its lineage and its `agentdef.form` row, and every later
  version that names it as a source. Of a version from before the document: its fields, its text and its references with
  them.
- The `agentdef.state` row of the definition and its `agentdef.version` rows stay: ids, numbers, cuts and states only (no
  word). A label is not given again. Reads go on from the newest version still shown; a definition whose every version is
  erased reads `agentdef.no_such_definition` and is not listed.
- `agentdef.made` rows stay (agents keep their rows, the brief's sentence 7); they hold ids and a moment only.

## The form row and its version (ADEF-NEW-4, landed with the core's landing 41 and used)
The row `agentdef.form` (the version's cut; its references where it is from before the document) at `form_key(made)`
names as its SOURCE the version's entity at `version_key(made)`, put in the same batch (`MemoryCalls::put_table_row_in_batch`), and is looked up by `form_key(made)`. Proved through the base
host (`a_versions_form_row_is_written_from_the_version_and_goes_with_its_erase_and_the_next_lands_at_a_new_key`): the
stored lineage of the form row names the version's entity; the erase of the version, with the pack switched off,
leaves no form row and no lineage of it and no row that holds its references (a scan of every stored row), and the
erase's mark keeps its key shut (the core's page 18); the next save puts its form row at a new key and reads back.
LIMIT of the proof: "a reader not shown the version is not given the form row" holds by the Gate's door (the row's
readers are its source's, the core's page 14) and the stored lineage above; no door through the base host shows a row
of a pack's plain table apart from the pack's own reads, which take the version first (`memory.read_row` gives no row
of a plain table of a pack's; an entity is not redactable, `memory.not_redactable`), so no test calls it as a reader.

## What is NOT done
- The admit's removal heard and its `made` row marked removed (ADEF-NEW-8); an admit from a bound that names places
  (ADEF-NEW-7) or keeps writes as proposals (G31); the narrowing of the living at `set_off` and a tightening save
  (ADEF-NEW-1, G31), the spawn's narrowing (G31), shipped definitions as files (G14), dial values at the new person
  (G140, G80).
- The old shared form is not ported: the folder of facets (`identity.md`, `policy.md`, `skills.json`,
  `knowledge/*.json`) with its rules (the closed facet paths; the policy schema `oneiron.agent-policy.v1` and a
  canonical entity id; identity, name, description and version agreeing with the policy and the manifest; one pinned
  skill reference per dependency, unique, version at most 128 bytes; knowledge with no foreign rows; the travel form,
  FIX 2041; each travelling skill revalidated, FIX 3276). Its input is the `hubs` pack's common source path and the
  forms of `hubs.taker`, which `hubs` has not published: the lead's ruling forbids guessing them. `take_fetched` reads
  this pack's own encoding behind the ceiling until then.
- The old record ASKED past a byte bound and kept any length; that ask is not carried: a body asks nobody, so the
  bounds are ceilings in code, set high, and no Setting refuses a length.
- The brief's error word `agentdef.unknown_skill` (a check against the skills pack's names) and its receipt word
  `narrowed` are not declared: no code says them yet. `agentdef.off` (an admit from an off definition; a spawn's is
  `agent-dispatch`'s) and `agentdef.receipt.admitted` are declared with the admit.
- No count of definitions or of versions is carried (the design's choice 4; the lead's ruling).
- Two versions of one number, saved on two machines before an exchange, have one entity between them (the origin
  `<definition>/v<n>`): the later stamp's label stands on it, and an erase of it takes the words of both. Both are read
  as in "The document of a definition".
- After such a pair, a spawn by somebody else from that number finds no resident admitted from it (each was admitted
  from one of the two): the definition is saved once more and that version admitted.
- `agentdef.made` is written by the admit for a resident; a child run's row is the spawn's (`agent-dispatch`).
  `seat_of` still reads the whole table at the place to find an agent (rows are keyed by the definition first).

## Names other packs lean on
`agentdef.get` answers `DefinitionSeen` (in `src/forms.rs`, field order fixed; `place` is the definition's own place,
`fields.seat` AS SAVED, `None` when the definition names none, so a get, edit, save round trip pins no default; the
seat resolved with `agentdef.default_seat` is `agentdef.seat_of`'s answer alone, and `agent-dispatch` reads it there). The ids: a definition's is
`Id::of(Purpose "agentdef.definition", &[the first act's stored id])`, a version's is Memory's entity id of the kind
`agentdef.definition` with the origin `<definition id, hex>/v<number>`. Powers: `agentdef.save`, `agentdef.set_on`,
`agentdef.admit`, `agentdef.get`, `agentdef.seat_of`.
`agentdef.resolve` (asked by the Gate and `agent-dispatch` at a launch, by `agent-loop` and the seat endpoint for a run's
context), under `agentdef.get`: `ResolveInput` in `src/definition_forms.rs`. `Select`, `Run` and `Inspect` answer an
`Option<Resolved>`, those bytes fixed with the Gate's; `Cuts`, `InspectCut` and `Blocks` came after them. An old call of
`agentdef.save` and `agentdef.list` keeps its bytes; a new form begins with a tag from 2 on.
The keys of a definition's rows, published at the crate root for a caller that names them in `ActInput::binds`:
`state_key(&Id) -> RowKey` (the state row: on or off, retired, the newest version when it was written),
`document_key(&Id)` (the definition's document), `version_key(&VersionRef)` (the version's entity),
`form_key(&VersionRef)` (the version's form row). The pack brings no agent (`d.agents` is empty).

`agentdef.admit` (a person's own act at the definition's own place): in `AdmitArgs { definition: Id, version: u32 }`,
out `Admitted { agent: Id, from: VersionRef, digest: ContentHash, definition_stopped: Option<Name> }` (the definition's
word when it was set off or retired while the admission was held and the core applied it), receipt `agentdef.receipt.admitted`. The caller
needs `agentdef.admit` and `people.invite` at the place and, at the whole vault, every verb of the version's bound. The
agent's name is `agent_name(&definition)` (`agentdef.def_<hex>`); its id is `admitted_agent_id(&AdmitOfActArgs)`. Refusals: the core's `grant.missing_power`,
`gate.outside_the_place`, `pack.agent_admitted_already`; the pack's `agentdef.off`, `agentdef.retired`,
`agentdef.not_at_its_place`, `agentdef.no_such_definition`, `agentdef.not_built` (a bound the core would widen).

`agentdef.seat_of` (asked by `agent-dispatch`): a read by the agent's id, under its own name as its power, in
`SeatOfArgs { agent }`, out `SeatOf { definition, version, on, retired, seat }`, the seat resolved (the version's, or
the default seat in force). It reads the `made` row that names the agent at the call's place: an admitted resident
has one (proved in `an_owners_own_admit_makes_one_agent_from_a_saved_version_with_its_bound_once`); an agent no
definition names answers `agentdef.no_such_agent` (`seat_of_an_agent_no_definition_names_answers_no_such_agent`). A
look-up by the agent reads the `made` table at the place (keyed by the definition first, then the agent; a linear
scan, kept). It fills `hubs.taker` (operation `hubs.taker.take`) with `agentdef.take_fetched`.
The whole list: `NAMES.md` of the run.

## Five-Loss Guard List (break-to-prove)

One line per guarantee: the loss it stands against (strictly one of five: secret leaves, read/write beyond grant, cash leaves, sole-copy data lost, owner locked out), the guarantee, its guard test, and the smallest break of the product that undoes it (white space folded). To prove a guard, make its break, run its test (in this crate, or in the crate the line names), see it red, undo the break, see it green. Each break below was made on 2026-12-23 in the test build and turned its guard red; without it the guard was green.

- **read/write beyond grant**: A definition whose bound names places is refused at admit instead of being widened to a Grant at the whole vault. Guard: `tests/definition_lines.rs::saves::an_admit_from_a_bound_that_names_places_is_refused_and_names_its_need`. Break: in `src/body/admit.rs`, `admission_of`, `if !definition.bound.places.is_empty() || definition.bound.propose_only {` becomes `if definition.bound.propose_only {`.
