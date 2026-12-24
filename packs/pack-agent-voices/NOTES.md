# pack-agent-voices: notes

- Lines of Rust (`tools/check_budget.py`): see the hand-in for the last count (code and tests apart).
  The old code it stands for: 1,288 lines of the row, plus the bank's sub-folder (1,141) the brief gives it.
- Seconds, on the builders' machine: `cargo check -p pack-agent-voices` after a one-line edit 0.28 s; `test_change.py`:
  41 tests (34 doors, 7 unit), built and run in about 3 s.
- One test binary (`tests/agent_voices/main.rs`); the crate names `core-pack-api` and no other crate of the core.

## The gate (the brief's section 6)

| # | sentence | state | test or need |
|---|----------|-------|--------------|
| 1 | a designed voice, an offer that takes a clip each call: `voice_for` hands the clip | PASSED (the clip part) | `gate::s1_with_a_designed_voice_and_an_offer_that_takes_a_clip_with_each_call_voice_for_hands_the_clip` |
| 1 | ... `model.speak` sends it; with the route closed, `agentvoice.not_allowed` and nothing leaves | NOT PASSED | G35. Until G35 the route to a provider is not judged before a clip leaves; the caller's Grant for the verb is what stands. |
| 2 | make asks as a send | PASSED (a steward's make is held and sends nothing; after the Owner's one yes it is applied once with the filler's make under the same yes, no second ask, one price on the line) | `gate::s2_a_stewards_make_on_the_line_they_pay_is_held_for_an_ask_and_sends_nothing` |
| 2 | ... holds on the payer's line; making, then verified | PASSED (two hold rows after make, look, look and a refused second make: the make's 500 spent once, the refused make's given back before anything left, none Held; the look settles making to verified) | `gate::s2_the_owners_make_holds_the_price_once_on_the_payers_line_and_the_look_settles_making_to_verified` |
| 2 | ... a failed make removes the row and gives the hold back | PASSED for a make the filler refuses (exactly one hold of 500 on the payer's line, and that row given back) and for a look that answers "not there"; "at the outcome" of the filler's send is NOT PASSED (G7) | `owed::a_make_the_filler_refuses_writes_no_pointer_makes_no_voice_and_gives_the_hold_back`, `owed::a_look_that_the_provider_holds_none_ends_the_failed_make_and_the_pointer_goes` |
| 3 | after a crash between the send and its answer, the voice is looked up by the act's id; one voice, no second make | NOT PASSED (G7: the crash sits in the filler's wire). This body's side passes: a pointer still making is looked up by its act id, and no second make leaves | s2; `owed::a_pointer_still_making_is_looked_up_by_its_act_before_the_drop_and_the_providers_copy_goes` |
| 4 | drop and make again: the same clips, a new pointer, the vault's clips unchanged | PASSED (the same fingerprint of the clips in both pointers and at the stand-in) | `gate::s4_drop_the_pointer_and_make_it_again_the_same_clips_a_new_pointer_and_the_vaults_clips_unchanged` |
| 5 | on the Owner's own machine a captured clip with no Grant of its subject is added and rendered | PASSED | `owed::s5_on_the_owners_own_machine_a_captured_clip_with_no_grant_of_its_subject_is_added_and_rendered` |
| 5 | the refusal for no own-data Grant of the subject; `no_voice` after the Grant is taken back | NOT BUILT: on the Owner's own machine no subject check is made | — |
| 6 | a member who may not read the clip's person gets neither the clip nor its row, nor removes or overwrites it | PASSED | `gate::s6_a_member_who_may_not_read_the_person_a_clip_was_captured_from_gets_neither_the_clip_nor_its_row` |
| 7 | erase the person: the captured clips and the targets made from them are gone | PASSED (in the vault, body switched off; scan of every stored row); the provider's copy: AV-2 | `gate::s7_erase_the_person_the_captured_clips_and_the_targets_made_from_them_are_gone_with_the_body_switched_off` |
| 8 | money: a make whose hold is refused sends nothing and writes no target | PASSED (no line; a line whose cap is under the price) | `gate::s8_money_leaving_a_make_with_no_line_to_hold_on_sends_nothing_and_writes_no_target`, `gate::s8_money_leaving_a_make_whose_hold_the_lines_cap_refuses_sends_nothing_and_writes_no_target` |
| 8 | data with no copy: `ref.remove` of a captured clip asks as the mode says | PASSED (held under the mode that asks, nothing removed; done under the mode that allows; scan of every stored row) | `owed::s8_data_with_no_copy_ref_remove_of_a_captured_clip_is_held_under_the_mode_that_asks_and_done_under_the_mode_that_allows` |
| 8 | ... only the subject or an Owner removes a captured clip (brief section 2) | PASSED (a member shown the person, holding the verb by the preset and not its act power `agentvoice.power.ref.remove`, is held for the Owner's yes; on his no the clip stays; the Owner's removal goes through) | `owed::s8_a_captured_clip_is_removed_only_by_its_subject_or_an_owner_a_member_shown_the_person_is_refused_and_the_clip_stays` |
| 8 | the subject's own removal goes through | NOT PASSED (G95: a person is not shown a row whose source is their own person row; pinned as today) | `owed::the_subject_of_a_captured_clip_is_not_shown_its_row_today_so_their_own_removal_waits_for_need_g95` |
| 8 | a secret leaving: the pack names no outside request | holds by the declaration (`d.requests` empty; every port operation `Reach::Inside`) | — |

### The told end (the lead's ruling for the filler's MW5-1 and MW5-2, run 4)
| ruling | state | test or need |
|--------|-------|--------------|
| (a) the port gains `agentvoice.cloner.told`, filled by this pack, called from the filler's own act at the place of its make or delete | BUILT (the stand-in's job tells from its own act, `PortCall::at` the end's place) | the four `told::` doors below |
| (b) a make told not done: the pointer goes and the voice can be made again (by the plain row `agentvoice.told_make`, the lead's ruling on AV-5) | PASSED: the next make settles the pointer in its own act and its told row goes in the same batch | `told::a_make_told_not_done_lets_the_voice_be_made_again_and_its_told_row_goes_in_that_act` |
| (b) the hold of a make told not done is given back | NOT PASSED: the Gate settles the hold in the make's own commit | AV-4 |
| (b) a make told done with an id: the pointer is verified at the next look, by the look's rule, with no request to the provider | PASSED | `told::a_make_told_done_is_verified_at_the_next_look_with_no_request_to_the_provider` |
| TODAY'S TRUTH: the told entry, reached from the filler's own act, is shown no pointer (a table under a reader rule), so the end waits in a told row; it turns round when the core gives AV-5 | PINNED | `told::todays_truth_av5_the_told_entry_from_the_fillers_own_act_is_shown_no_pointer_so_the_end_waits_in_a_told_row` |
| (c) the drop's answer reads not known yet; a later look reads deleted, not deleted with its word, or not known yet | PASSED | `told::a_delete_told_done_reads_deleted_and_the_answer_inside_the_act_reads_not_known_yet`, `told::a_delete_told_not_done_reads_not_deleted_with_its_word`, `told::a_delete_never_told_reads_not_known_yet` |
| a told for an act no row waits for changes nothing | PASSED | `told::a_told_for_an_act_no_pointer_waits_for_changes_nothing` |
| (d) a pointer `Making` with no id that is never told: a steward's drop is refused `cannot_tell`; the Owner's own drop clears it, nothing sent | PASSED | `owed::a_stewards_drop_whose_look_cannot_tell_is_refused_and_the_owners_own_drop_clears_it_with_nothing_sent` |

The four every pack owes: installed and used with no step by hand (every test: `install` and calls); close, reopen and tick
(`owed::close_reopen_and_tick_give_the_same_voice_and_one_make_at_the_provider`); a reader who must not see
(`owed::a_reader_without_the_power_here_or_with_it_elsewhere_gets_no_voice`, and s6); an erase with the body switched off (s7).
Doors of the ported rules: FIX 10177 and 10220 (`owed::a_lowered_intake_row_reports_a_new_pack_and_leaves_a_stored_pack_whole`),
FIX 1567 (`owed::fix_1567_a_voice_awaiting_the_providers_verification_is_no_voice_until_the_look_finds_it_verified`), a stale
pointer (`owed::a_pointer_whose_clips_were_removed_or_changed_is_evicted_or_stale_and_not_handed`), the drop that cannot tell
(`owed::a_stewards_drop_whose_look_cannot_tell_is_refused_and_the_owners_own_drop_clears_it_with_nothing_sent`), a generated pack
(`owed::a_generated_pack_is_optional_and_never_the_only_source`), the WAV
(`owed::a_clip_that_is_not_a_wav_with_its_words_is_not_handed`), the retry
(`owed::the_same_pack_sent_again_answers_the_first_counts_and_another_pack_in_its_register_is_refused`), the fallback
(`owed::a_fallback_voice_is_a_designed_one`).

## The stand-in filler
`tests/agent_voices/stand_in_cloner.rs` fills `agentvoice.cloner` inside the vault, as `model-wire` will: its make is a write
of class `outbound_send`, its delete a write of class `delete_items`, its look a read. It sends only over the route a request
carries: a request with no host, base path or login handle is refused, as the wire refuses one it cannot carry. It keeps the
provider's voices as rows of its own keyed by the make's act id, with a fingerprint of the clip bytes and the account of the
login; a look answers "made" only when it holds that row, else "cannot tell" (a search that finds nothing proves nothing),
or "not there" when a test sets it so. It does not speak HTTP: the provider's shapes (ElevenLabs `POST /v1/voices/add`,
`GET /v1/voices/{id}`, `DELETE /v1/voices/{id}`; Cartesia's clone) are `model-wire`'s rows, read from the old
`voice_cascade/hosted_tts.rs`.
For the told end, a request the stand-in is set to "leave after the commit" keeps a row of its end in a plain table of its
own; its hearing job (an act of its own, class `standing_grant_work`) tells each end through `agentvoice.cloner.told` at
the place the end was kept, and the row goes. Its delete then answers `deleted: false` ("not known inside the act"), as
the wire's journalled DELETE does.

## Old lines, piece by piece

| piece | mark | old lines | new lines |
|-------|------|-----------|-----------|
| the bank of clips and the pointers (`V/ref_bank.rs`, `validation.rs`, `target_verification.rs`) | PORT | 855 + 160 + 47 | `bank.rs` about 140, `intake.rs` 51, most of `body.rs` |
| which voice a call to speak gets (`media/routes.rs` 44 to 164, `media/tts.rs` binding) | PORT | about 140 | `body.rs` `voice_for`, about 40 |
| the declaration, the verbs, the intake rows (`owner_acts.rs`, `ref_limits.rs`, `gate/voice_ref_limits.rs`) | REWRITE | 359 + 5 + 231 | `declaration.rs` about 100, `lib.rs` about 135, `forms.rs` about 300 |
| making a voice at a provider (`hosted_speech.rs` 110 to 230) | REWRITE | about 120 | `body.rs` `target_make`, `target_look`, `target_drop` |
| render history, actor (`render_history.rs`, `actor.rs`) | DROP | 233 + 58 | none: the Gate's receipts and proved caller |
| rows in saved images (`checkpoint_response.rs`) | DROP | 127 | none: the erase by sources |

Rules kept from the old files: one pack per voice and register (`ref_exists`); a pack is not changed once stored
(AVOICE-I1), and the same pack sent again answers the first counts (old "an immutable retry"); a stored pack that does not
read is refused `agentvoice.unreadable` ("corrupt voice reference pack"), never skipped; a stored pack is checked for its
integrity only, never against the intake rows (FIX 10220); the sixth row measures a provider's id where it arrives (the
make, the look), reports the crossing in the answer and keeps the id whole
(`owed::the_sixth_intake_row_measures_the_providers_id_and_keeps_it_whole`); a new pack is measured and kept whole past a row (FIX 10177,
property); a row that is not a number above zero limits nothing (property); a voice held for verification is awaiting, not
made, and an answer with no id is making (FIX 1567, property and door); a provider value is present with no NUL; clips are
`audio/*` and not empty; a captured pack names the row of a person of the vault (`people.person`) that the act is shown
(`owed::a_captured_pack_names_the_row_of_a_person_of_the_vault`); a pointer keeps a fingerprint of the exact clips sent (the old list of source packs is not kept: the fingerprint over every pack shown now decides), and a pointer whose
clips changed or were removed is "evicted or stale" and not handed (`V/ref_bank.rs`, `media/routes.rs`); a generated pack is
optional, never the only source (`include_generated`); a clip handed with a call is a WAV with its words ("a voice
reference is a WAV with its transcript"). Not carried: per-clip registers inside one pack (a pack is one register here,
which is the brief's key); the incarnation fence (the pointer's row key and its expected version replace it).

## Choices
- CHOICE[AVOICE-designed-reader]: Memory refuses a row under `ReadersOfSources` that names no source, and a source must be a
  row of Memory. So a captured pack (`agentvoice.ref`) names its person's row (`people.person` in Memory's entity table) and a
  designed or generated one sits in `agentvoice.designed_ref`, read by anyone in its place; a pointer sits in
  `agentvoice.target` when made from a captured pack (it names the persons) and in `agentvoice.designed_target` otherwise.
- One pack per voice and register is checked across the two tables only as far as the caller is shown: a member who is not
  shown a captured pack can add a designed one at the same voice and register, and both stand. One key for both tables
  would need one table, which the reader rules forbid (above). The same root for pointers: `agentvoice.target_exists`
  sees only the pointers the caller is shown, so a steward who may not read the person of a captured pointer can make the
  same voice again from a designed pack beside it (a second pointer, a second price, a second copy at the provider).
- `agentvoice.ref.add` of a captured clip checks no subject (the owner's ruling, card VOICE-OTHER-PERSON); its removal is
  the subject's or an Owner's (`agentvoice.not_subject`), as the brief's section 2 gives it: a captured clip exists once.
- "The first" register, when a call names none, is the first pack in key order: the captured table first, then the
  designed one, each by the register's bytes. The old code took the identity's first banked pack.
- The look is a verb of its own, `agentvoice.target.look`, of class `reversible_work`, undo `Unstated`, with no money: it
  writes only what the provider tells of the pointer (a state, or the failed make's pointer gone). The pointer it drops on
  "not there" is not put back, so its class waits for the lead's word (LEAD AV2-4); until then its undo says nothing. `agentvoice.target.make` on any
  standing pointer is refused `agentvoice.target_exists`, so a price is held once per pointer.
- `agentvoice.target.make` and `agentvoice.target.drop` are both `OneWay`: a make is a send that spends, and a make after
  a drop is a new voice for a new charge, not an undo. The brief's section 2 asked for the two to name each other as undo;
  the guide (a send is one-way, an undo really undoes) holds over a brief.
- The drop is of class `delete_items`, as the filler's delete entry is, so one yes covers the drop's own chain. A drop whose
  look cannot tell is refused `agentvoice.cannot_tell` and the pointer, the one handle to a copy the provider may hold,
  stays; only a make the provider documents it holds none of is dropped without a delete.
- The route and the login handle a filler sends over are named by the make's input and kept in the pointer, so the look
  and the delete go over the same route. Until G35 the core does not judge that route before a clip leaves.
- CHOICE[AVOICE-rights]: the key `agentvoice.rights_confirmed` is declared (Bool, false, FalseIsStricter, RISKY, vault,
  Sync::Vault, Restore::Live); no verb reads it. The record of which confirmation stood when a voice first left needs AV-3.
- The writer of every row is the act's proved writer (`MemoryCalls::writer`); the body names no class of its own.
- Keys are fingerprints of the place and the voice's label, then `/` and the register or provider: two places never share a
  row. A pointer's put expects the row as read, so two makes of one pointer cannot both commit.
- Ceilings in code no Setting lifts, set high to keep the process alive (no policy): 4,096 clips, 256 MiB of audio, 1 MiB of
  words, 64 KiB of a name; a refusal names the ceiling. Below them the six intake rows (today's bounds) measure and report.

- A steward's make paid from the Owner's line is refused `line.payer_must_be_asked` before any ask (the line's own rule);
  a steward's make on a line they pay is held for an ask.

## What stays after an erase, and why
An erase of the person takes the captured pack and every pointer made from it (both name the person's row). The Gate's
kept answers hold counts and states only (`RefAdded`, `RefRemoved`, `TargetStateSeen`, `TargetLooked`, `TargetDropped`).
A designed pack belongs to no person and is removed by `agentvoice.ref.remove`. A pointer's last drop
(`agentvoice.target_drop`) stays: it holds the filler's name, the drop's act id and the end told (a word, no content),
under a key made of the voice's fingerprint and the provider's name; no label and no person. The provider keeps its copy of a voice made
from the erased person's clips: `agentvoice.target.drop` before the erase is the only way to remove it today (AV-2).
A told make (`agentvoice.told_make`) can stand after an erase until an act shown its pointer meets it: it holds the
make's act id, the teller's holder id, done or not, the provider's voice id, the bounded word (a name of at most 128
bytes) and the moment it was told; no voice label, no person, no address. Why: the told entry, reached from the
filler's own act, is shown no pointer (AV-5), so the end waits in a plain row, and an erased pointer leaves no act that
meets it by its key. A make, look or drop that settles or removes a pointer deletes its told row in the same batch;
`voice_for` is a read and only counts it. A told row for a pointer out of an act's reach is left for the act that reaches it.

## NOT done
- The route check of `voice_for` and of the make (G35) and the word `agentvoice.not_allowed` (not declared until code ends
  in it). The receipt word `agentvoice.made` of the brief is not declared: no code gives a receipt word.
- The outcome of the filler's send (G7): the row settles at the look, not at the outcome.
- The subject's own removal (G95); the provider's copy after an erase (AV-2); the record of the confirmation (AV-3).
- The hold of a make told not done is not given back (AV-4). A told row whose pointer was erased, or that names an act
  no pointer was made by, is never met and stands (above); the told entry settles a pointer itself once AV-5 is given.

## Names others lean on
The plain table `agentvoice.told_make` (form `ToldMakeRow` { act, teller, done, provider_voice_id, word, at }), written
only by `agentvoice.target.told`. The port `agentvoice.cloner` (operations `make`, `look`, `delete`, and `told`, which this pack fills), the verbs `agentvoice.voice_for` and
`agentvoice.target.look`, with their forms: the crate `forms-agent-voices`, and `src/forms.rs` for the look's own. The unit a
voice's price is quoted in is `agentvoice.unit.price_minor`: a payer line in that unit at the place, or the make is refused
`gate.no_line_of_place`.
