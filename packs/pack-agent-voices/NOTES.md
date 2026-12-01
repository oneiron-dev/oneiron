# pack-agent-voices: notes of the first build

- Lines of Rust (`tools/check_budget.py`): 1,412, of them 524 tests: 888 lines of code.
  The old code it stands for: 1,288 lines of the row, plus the bank's sub-folder (1,141) the brief gives it.
- Seconds, on the builders' machine (shared, load about 33), `tools/crate_seconds.sh` three times: check after a one-line edit
  0.32 / 0.32 / 0.44 s; tests 2.43 / 2.43 / 2.55 s. `test_change.py`: 19 tests, 19 passed, 0 ignored, 1.5 s.
- One test binary (`tests/agent_voices/main.rs`); the crate names `core-pack-api` and no other crate of the core.

## The gate (the brief's section 6), as the owner's rulings of 1 Dec 2026 read it

| # | sentence | state | test or need |
|---|----------|-------|--------------|
| 1 | a designed voice, an offer that takes a clip each call: `voice_for` hands the clip | PASSED (the clip part) | `gate::s1_with_a_designed_voice_and_an_offer_that_takes_a_clip_with_each_call_voice_for_hands_the_clip` |
| 1 | ... `model.speak` sends it; with the route closed, `agentvoice.not_allowed` and nothing leaves | NOT PASSED | G35 (the route cannot be asked before the attempt); `model.speak` is `voice`'s and `model-wire`'s, not built |
| 2 | make asks as a send and holds on the payer's line; making, then verified; a failed make removes the row and gives the hold back | PART: the send, the hold and making to verified on a SECOND call pass; "at the outcome" is NOT PASSED | `gate::s2_target_make_asks_as_a_send_holds_on_the_payers_line_and_the_row_goes_from_making_to_verified_on_a_second_call`; G7 (the outcome of the filler's send does not reach this body: CHOICE[WIRE-G1]) |
| 3 | after a crash between the send and its answer, the voice is looked up by the act's id; one voice, no second make | NOT PASSED | G7; the crash sits in the filler's wire (`model-wire`). This body's side (a pointer still making is asked about by its act id, and no second make leaves) is proved in s2 |
| 4 | drop and make again: the same clips, a new pointer, the vault's clips unchanged | PASSED | `gate::s4_drop_the_pointer_and_make_it_again_the_same_clips_a_new_pointer_and_the_vaults_clips_unchanged` |
| 5 | (as ruled) on the owner's own machines a captured clip with no Grant of its subject is added and rendered | PASSED | `owed::s5_on_the_owners_own_machine_a_captured_clip_with_no_grant_of_its_subject_is_added_and_rendered` |
| 5 | the refusal for no own-data Grant of the subject; `no_voice` after the Grant is taken back | NOT BUILT: the owner's ruling of 1 Dec ("Banking another person's voice and handing it to a render target is allowed and not checked"; "Build no subject check") | — |
| 6 | a member who may not read the clip's person gets neither the clip nor its row | PASSED | `gate::s6_a_member_who_may_not_read_the_person_a_clip_was_captured_from_gets_neither_the_clip_nor_its_row` |
| 7 | erase the person: the captured clips and the targets made from them are gone | PASSED (in the vault, with the body switched off; scan of every stored row) | `gate::s7_erase_the_person_the_captured_clips_and_the_targets_made_from_them_are_gone_with_the_body_switched_off`; the provider's copy is not asked to go: AV-2 |
| 8 | money: a make whose hold is refused sends nothing and writes no target | PASSED | `gate::s8_money_leaving_a_make_whose_hold_is_refused_sends_nothing_and_writes_no_target` |
| 8 | data with no copy: `ref.remove` of a captured clip asks as the mode says | PASSED (class `delete_items`, `OneWay`, loss DataWithNoCopy; the Owner's removal goes through as the shipped mode says, scan before and after) | `owed::s8_data_with_no_copy_ref_remove_of_a_captured_clip_goes_through_as_the_mode_in_force_says` |
| 8 | the subject's own removal goes through | NOT PASSED | G95 (its open half: the rule "the subject and the Owner" is refused at the install; a person does not read a row naming their own person row) |
| 8 | a secret leaving: the pack names no outside request | holds by the declaration (`d.requests` empty; every port operation `Reach::Inside`) | — |

The four every pack owes: installed and used with no step by hand (every test: `install` and calls); close, reopen and tick
(`owed::close_reopen_and_tick_give_the_same_voice_and_one_make_at_the_provider`); a reader who must not see
(`owed::a_reader_without_the_power_here_or_with_it_elsewhere_gets_no_voice`, and s6); an erase with the body switched off (s7).
Further doors: `owed::a_lowered_intake_row_reports_a_new_pack_and_leaves_a_stored_pack_whole` (FIX 10177 and 10220 through the
Setting) and `owed::a_pointer_still_making_is_looked_up_by_its_act_before_the_drop_and_the_providers_copy_goes`.

## The stand-in filler
`tests/agent_voices/stand_in_cloner.rs` fills `agentvoice.cloner` inside the vault, as `model-wire` will (its make and delete
entries are writes of class `outbound_send`, its look a read). It keeps the provider's voices as rows of its own keyed by the
make's act id, and answers a look-up "made" only when it holds that row, "cannot tell" otherwise (a search that finds nothing
proves nothing). It does not speak HTTP: the provider's shapes (ElevenLabs `POST /v1/voices/add`, `GET /v1/voices/{id}`,
`DELETE /v1/voices/{id}`; Cartesia's clone) are `model-wire`'s rows, read from the old `voice_cascade/hosted_tts.rs`.

## Old lines, piece by piece

| piece | mark | old lines | new lines |
|-------|------|-----------|-----------|
| the bank of clips and the pointers (`V/ref_bank.rs`, `validation.rs`, `target_verification.rs`) | PORT | 855 + 160 + 47 | `bank.rs` 111, `intake.rs` 51, most of `body.rs` |
| which voice a call to speak gets (`media/routes.rs` 44 to 164, `media/tts.rs` binding) | PORT | about 140 | `body.rs` `voice_for`, about 30 |
| the declaration, the verbs, the intake rows (`owner_acts.rs`, `ref_limits.rs`, `gate/voice_ref_limits.rs`) | REWRITE | 359 + 5 + 231 | `declaration.rs` 89, `lib.rs` 131, `forms.rs` 225 |
| making a voice at a provider (`hosted_speech.rs` 110 to 230) | REWRITE | about 120 | `body.rs` `target_make`, `look`, `target_drop` |
| render history, actor (`render_history.rs`, `actor.rs`) | DROP | 233 + 58 | none: the Gate's receipts and proved caller |
| rows in saved images (`checkpoint_response.rs`) | DROP | 127 | none: the erase by sources |

Rules kept from the old files: one pack per voice and register (`ref_exists`); a pack is not changed once stored
(AVOICE-I1); a stored pack is checked for its integrity only, never against the intake rows (FIX 10220: no verb reads the
intake rows but `ref.add`); a new pack is measured and kept whole past a row (FIX 10177, property); a row that is not a
number above zero limits nothing (old `decode`, property); a voice held for verification is awaiting, not made, and an
answer with no id is making (FIX 1567, property); a provider value is present with no NUL (old `valid_provider_value`);
clips are `audio/*` and not empty. Not carried: per-clip registers inside one pack (a pack is one register here, which is
the brief's key); the incarnation fence (the pointer's row key and its expected version replace it).

## Choices
- CHOICE[AVOICE-designed-reader]: Memory refuses a row under `ReadersOfSources` that names no source, and a source must be a
  row of Memory. So a captured pack (`agentvoice.ref`) names its person's row (`people.person` in Memory's entity table) and a
  designed or generated one sits in `agentvoice.designed_ref`, read by anyone in its place; a pointer sits in
  `agentvoice.target` when made from a captured pack (it names the persons) and in `agentvoice.designed_target` otherwise.
- CHOICE[WIRE-G1]: a pointer still making is asked about at a second call of `agentvoice.target.make`, through the port's
  `look` by the make's act id; no second make is sent. That second call holds the price again (Quote::Input): G7 ends this.
  A look that answers "not there" refuses `agentvoice.make_failed` and leaves the row; G7's outcome entry removes it.
- CHOICE[AVOICE-rights]: the key `agentvoice.rights_confirmed` is declared (Bool, false, FalseIsStricter, RISKY, vault,
  Sync::Vault, Restore::Live); no verb reads it. The record of which confirmation stood when a voice first left needs AV-3.
- A pointer keeps the persons whose captured clips were sent in its make and names their rows as its sources: it stays
  with them whatever becomes of the packs later. A drop of a pointer still making first asks the provider by the make's
  act id, so a copy made there is deleted too.
- Keys are fingerprints of the place and the voice's label, then `/` and the register or provider: two places never share a
  row. A pointer's put expects the row as read, so two makes of one pointer cannot both commit.
- Ceilings in code no Setting lifts, set high to keep the process alive (no policy): 4,096 clips, 256 MiB of audio, 1 MiB of
  words, 64 KiB of a name; a refusal names the ceiling. Below them the six intake rows (today's bounds) measure and report.

## What stays after an erase, and why
An erase of the person takes the captured pack and every pointer made from it (both name the person's row). The Gate's
kept answers hold counts and states only (`RefAdded`, `RefRemoved`, `TargetStateSeen`, `TargetDropped`). A designed pack
belongs to no person and is removed by `agentvoice.ref.remove`.
The provider keeps its copy of a voice made from the erased person's clips: `agentvoice.target.drop` before the erase is the
only way to remove it today (AV-2).

## NOT done
- The route check of `voice_for` (G35) and the word `agentvoice.not_allowed` (not declared until code ends in it). The
  receipt word `agentvoice.made` of the brief is not declared either: no code gives a receipt word.
- The outcome of the filler's send (G7): the row settles at a second call, not at the outcome.
- The subject's own removal (G95); the provider's copy after an erase (AV-2); the record of the confirmation (AV-3).
- A look that answers "not there" refuses and leaves the pointer making; `agentvoice.target.drop` then removes it (it asks
  the provider first and finds nothing to delete). G7's outcome entry would remove it at the outcome.

## Names others lean on
The port `agentvoice.cloner` (operations `make`, `look`, `delete`) and the verb `agentvoice.voice_for`, with their forms
field by field: `src/forms.rs` and the names file of this pack. The unit a voice's price is quoted in is
`agentvoice.unit.price_minor`: a payer line in that unit at the place, or the make is refused `gate.no_line_of_place`.
