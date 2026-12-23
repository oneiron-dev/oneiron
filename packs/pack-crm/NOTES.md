# crm: notes of the first build

- Lines of Rust: 4,398 of code (2,872 in `lib.rs`, `declaration.rs`, `forms.rs` and `body/`; 1,526 in the twelve
  modules of pure rules ported ahead of them, `PORTED.md`), 2,010 of tests (797 in the modules' own, 161 in
  `src/tests.rs`, 1,052 in `tests/crm/`). 6,408 lines in all. The mend after the second reading added 156 lines
  of code and 254 of tests; the mend after the reading of that mend (the hearings, below) 99 lines of code and 124
  of tests, and took out 29 and 25.
- `cargo check -p pack-crm` after a one-line edit: 0.49 to 0.50 s; `cargo test -p pack-crm`: 4.62 to 4.68 s
  (`tools/crate_seconds.sh pack-crm`, three runs on the builders' machine beside other builds). 66 tests: 49 pure
  (the ported rules' properties among them) and 17 in a rooted vault through the base host (the doors alone: 3.4 s).
  Since the hearings: 68 tests, 49 pure and 19 doors (the doors alone: about 10 s beside other builds).
- Files opened or searched outside the crate: about 53 of the tree (the guide; the packs notes, mail, calendar,
  compliance, saved-query and egress-policy as examples and for their forms; 15 files of the core for signatures and
  for two refusals; the set-up of `proofs-host`), and the shared pages of the core's news and of four packs' names.

## What it is

Where the vault stands with a person outside, and the campaign that works that person. A campaign, its one program
and each step are Entities of Memory (a step's words are its document, filed before any send). What the pack knows of
a person is a set of Claims on that person: a membership for each campaign, a stage that names its evidence, a fit, a
cadence, the last contact. A campaign keeps no list of people (CRM-I1). One send of one step to one member is one
row, an entry, and one entry is at most one message.

The pack sends nothing by itself: a step leaves by `mail`'s own verbs, called from inside the pack's act
(`mail.draft.put`, then `mail.message.send` of exactly that revision), judged and asked by themselves. Before that,
`compliance.judge` is asked for the receiver and must pass.

Choices built and marked in the code or said here:
- `CHOICE[CRM-ADDR]`: a member's address is the core's own address claim of the contact (`memory.contact.address`);
  the pack keeps no copy of an address.
- `// NAMES[channels]`: a step of another channel than `email` is refused when it is written; `channels.send` is not
  called yet.
- THE FOLD ORDER of a membership is the old code's: suppressed over paused over enrolled over exited (an exit yields
  to a membership another head holds). The brief's CRM-I3 lists the states in another order; the old code is followed.
- A WRITE CONVERGES: every write of a membership reads the heads the act is shown, folds them, withdraws them and
  states one head (the old `EffectiveMember::heads`). Several live heads arise only where two writers did not see
  each other; the fold reads them.
- WHICH CLAIM TAKES WHICH SOURCE, AND WHY. The label follows the writer Memory proved for the act, never a habit:
  - a PERSON's own act (enrol, pause, exit, stop, a stage advanced or attested, a fit, a cadence, the last contact of
    a reply the person coded): `UserStated`. The person states it; Memory approves it at birth.
  - an AGENT's act through the same verbs: `Inferred` (reasoned from rows of the vault). Memory approves an agent's
    ordinary claim at birth and holds nothing here as critical.
  - the PACK'S OWN JOB (a membership the backstop derives from `saved-query`'s changes, a wake, the last contact of
    a send that mail's row proves): Memory takes only "a tool's output" or "an import" from a writer outside the
    vault's people, and holds both at birth. These claims are labelled `ToolOutput`, which no admission approves.
    NOTHING IS LABELLED AN IMPORT, and the pack declares no import Setting: a claim the pack derives itself is not
    passed through the Owner's import admission. So what the job states ALWAYS WAITS: nothing is built on it (no
    member, no due send, no last contact shown) until a person accepts it with `crm.proposal.accept`. No label says
    "derived by a pack's own job"; the nearer of the two Memory takes is used: need CRM-N2.
  - an accept of an enrolment asks `saved-query` again: where the entry into the query has ended since, the accept
    is refused. An accepted head stands in the place of the heads it was worked out from, and lifts no stop.
- A CAMPAIGN'S LIFE (state, version, launcher) is a row of the pack's own table written from the campaign
  (`crm.campaign_life`), not a field of the entity: a pause or a launch that wrote the entity again in the batch that
  arms entries was refused by Memory's lineage rule.
- THE JOB THAT HANDS A DUE STEP OVER (`crm.step.due`) is declared reversible work with an unguarded effect
  (`crm.handed_to_sender`): what it does itself is write its rows and a draft at mail; the send is mail's own act and
  is judged there. Under the default asking policy the Owner is asked twice for a step the pack's own job hands over:
  once by `mail.draft.put` (reversible work of a pack, which no person started), once by `mail.message.send`. Under his
  row "reversible work never asks" it is once. A person's own `crm.step.send` is an outbound send with a guarded effect.
- A SCOPE CAUSE IS NEVER APPLIED BY ITSELF. The old fix 9661 held a change of reach for review only when the
  declared-and-granted half of the scope moved; `savedquery.change` does not say which half moved. So every change
  whose cause is Scope is held: an Entered enrols nobody, a Left pauses the member with no date.
- A stored ladder's reply disposition is in the externally tagged form (`{"promote":{"stage":".."}}`).

## The gate (pack brief, section 6)

| # | Sentence | State | Test or need |
| --- | --- | --- | --- |
| 1 | a member enrolled by hand; `crm.stage.advance` with an evidence row lands and names its evidence; with none it is refused `crm.no_evidence` | PASSED | `a_member_enrolled_by_hand_and_crm_stage_advance_with_an_evidence_row_the_stage_lands_and_names_its_evidence_and_with_no_evidence_row_it_is_refused_with_crm_no_evidence` (the evidence is a message mail's own job copied; also: a row that is not there, and a row that is no message, are no evidence of a reply; a stage does not go back; a class the ladder does not name earns nothing); beside it `the_owners_word_moves_a_stage_only_past_the_ladders_proposal_stage_and_a_class_of_evidence_names_its_source` |
| 2 | "entered" delivered twice: one membership, one due send; "left" exits only a membership the query made | NOT PASSED, with CRM-N2 alone: what the pack's own job states is held for a person (the ruling on CRM-N2: held at birth by the design), so an "entered" gives one PROPOSED membership and no due send until a person accepts it. CHID-N4 (this pack's CRM-N1) is answered: the change is HEARD, and `crm.enrol` takes it in the ticks after a sweep of the real saved-query pack, before the backstop's next run: `a_change_of_saved_query_heard_by_crm_enrol_entered_twice_is_one_membership_and_one_due_send_and_left_exits_only_the_querys_membership` (accepted: one membership and one due send; the Entered written again and heard again writes nothing; a Left proposes the exit of the query's membership and of none a person made). The backstop's own door stands: `what_the_backstop_reads_of_saved_query_waits_for_a_person_and_accepted_an_entered_is_one_membership_and_one_due_send_and_a_left_exits_only_a_membership_the_query_made`, `an_enrolment_proposed_from_an_entry_into_the_query_that_has_ended_since_is_not_accepted` |
| 3 | a launched campaign's due step sends exactly one message through mail's send verb with the reviewed copy; after a close, a reopen and a tick still one | PART. PASSED for a due step sent by a PERSON's own `crm.step.send`: exactly one message, the reviewed copy, counted at the far side (mail's own service on loopback), still one after a close, a reopen and ticks; the entry is then settled by the pack's job from mail's row, as soon as the pack HEARS that row ended (CRM-N3, route A). NOT PASSED: the automatic send. The pack's own job sends nothing: it runs under the pack's own Grant alone, whoever launched (CRM-N6) | `a_launched_campaigns_due_step_waits_for_a_person_whose_own_send_leaves_exactly_one_message_through_mails_send_verb_with_the_reviewed_copy_and_after_a_close_a_reopen_and_a_tick_still_one`; beside it `a_persons_own_send_of_an_armed_entry_and_the_firing_at_its_moment_leave_one_message`, `an_entry_in_mails_hands_is_looked_at_again_until_mails_row_ends_then_a_follow_up_with_no_wait_is_armed_and_the_last_step_is_settled_and_a_paused_campaign_sends_nothing`, `an_entry_in_mails_hands_is_settled_sent_when_mails_outgoing_row_is_heard_ended_before_its_first_look`, `an_edit_of_a_launched_steps_words_clears_its_review_and_nothing_is_sent_until_a_person_reviews_the_new_words` |
| 4 | the launcher's power taken back before a due step: refused, nothing sent, the receipt names the missing power | PART. PASSED: after the launcher is put out, the due step leaves nothing at mail's far side, no draft is written, nobody is asked, the entry says that it waits for a person's send (`AwaitsSender`; the firing's receipt ends in `crm.awaits_a_persons_send`), and the launcher's own send is refused by the Gate. NOT PASSED: "the step is refused and the receipt names the missing power" for the automatic send: no due step is sent for ANY launcher, with or without the power (CRM-N6; the brief's G12) | `after_the_launcher_is_put_out_a_due_step_leaves_nothing_at_mails_far_side_its_entry_waits_for_a_persons_send_and_the_launchers_own_send_is_refused` |
| 5 | a reply "not interested" and a due step that cross: the member is exited and the step is refused as stale | PASSED, three ways round: the reply before the entry's moment (the firing is refused `crm.member_not_due`, nothing drafted, and a person's own send is refused too); the reply after a person's send was asked and before its yes (an Admin's send waits for the Owner; the yes sends nothing: the member has exited); and the reply after MAIL's own send was asked and before its yes (the send named the membership's head in `binds`, which changed: the yes sends nothing; a member who stays gets one message by the same two asks) | `a_reply_not_interested_and_a_due_step_that_cross_the_member_is_exited_and_the_step_is_refused_as_stale`, `a_yes_to_mails_held_send_after_the_member_exited_sends_nothing` |
| 6 | two heads, one suppressed and one enrolled, read as suppressed; `crm.unsubscribe.redeem` with a good link suppresses every membership and writes the stop; a forged link writes nothing | NOT PASSED | G24 (no door for an outsider's press, no key of the vault that signs a link: the verb is not declared). Its first clause is proved on VALUES only (`the_heads_of_one_membership_fold_to_the_most_restrictive_state_whatever_their_order` and the ported fold's own properties): two live heads of one membership need two writers who do not see each other, which one machine does not stage. A stop by a person's own call is proved: `a_suppressed_member_gets_nothing_from_a_due_step_nor_from_a_persons_own_send_and_a_stop_forbids_every_later_enrolment` |
| 7 | a second reader with no power at the campaign's place sees no member, stage or step; a contact's own stop is read by a one-off send of mail | PART. First clause PASSED: `a_second_reader_with_no_power_at_the_campaigns_place_sees_no_member_stage_or_step`. Second clause NOT PASSED: CRM-N4 (mail publishes no stop that its send reads; this pack's stop holds for this pack's sends) | |
| 8 | erase a person: memberships, stages, fit, cadence and last contact go; erase an evidence row: the stage that names it goes | PASSED | `erase_a_person_memberships_stages_fit_cadence_last_contact_and_entries_go_with_the_packs_body_switched_off` (the body switched off; a scan of every stored row for the person's id, asserted present before); the evidence's erase in the test of sentence 1 |
| 9 | the losses | PART. PROVED by the declaration: `a_send_is_an_outbound_send_that_is_never_taken_back_the_jobs_ask_nobody_and_no_key_admits_the_jobs_own_word` (no request of the pack's own leaves, no port, no sealed format, no verb with an amount; a send leaves only by mail's verb, inside a person's act; the firing of an entry reaches `crm.rows` alone). NOT PASSED: "on the launcher's line" (CRM-N6; the brief's G12); "the link's key is in no row" has nothing to prove (no link is built: G24) | |

What every pack owes: installed and used with no step by hand (every door's set-up: the core's install and one tick
for each of four packs); a close, a reopen and more ticks with the same result once (sentence 3); the second reader
(sentence 7); the erase with the body switched off (sentence 8).

## One entry is one send: how, and what a reader should try

- An entry's key is the person, then the id of (campaign, person, the entry into the campaign, step). The entry into
  the campaign is the saved query's epoch, or the act of the enrolment by hand; it is carried through every later
  head. The same change read again, a second launch and a second enrolment find the row.
- Only an entry in the state `Due` hands anything over. The hand-over reads again: the campaign (launched), the
  member (enrolled, of the same entry into the campaign), the step (still one of the program's) and its words (FIX
  11513), the review of the copy, the address, the sender bound to the member's channel (CRM-I6), and asks
  `compliance.judge`. Each of these REFUSES: nothing is drafted.
- Then: the draft at mail; this pack's own row (`Sending`, with mail's id of the message), made before the send is
  asked; then mail's send of exactly that revision. Nothing that can refuse stands after the send.
- The send's call NAMES every row its request is made from (`ActInput::binds`): the draft's record, the membership's
  head, the step, the person's address claim, and compliance's claims on the person that the judge was told from.
  This is how the verdict is bound: a yes after the basis was withdrawn, the member exited or the step was edited
  runs nothing. The rows this act itself writes (the entry) are not named.
- "Sent" is written only when mail's own row says so (`mail.draft.read`): at the entry's next firing, when the step
  after it is due, or at a person's `crm.step.send` of the same entry. Only a proved send arms the next step. An
  outcome nobody could confirm is written as such and the entry is never handed over again.
- NOT PROVED: a crash between mail's own commit of the send and this pack's commit of the entry. The Gate runs an act
  again as the same act, whose nested calls are bound to it; no door here stops the process there.

## From the old code (paths in the old repository; `K/` is `crates/oneiron/src/campaign/`)

| Piece (brief section 3) | Old lines | Here | New lines |
| --- | --- | --- | --- |
| Membership as claims, and its fold: `K/claims/*`, `K/enrollment/reconcile.rs` | 990 | `member_fold` (ported), `body/member.rs`, `body/rows.rs` | 247 + 333 + 135 |
| Stages on named evidence: `K/stage/*` | 1,366 | `ladder`, `stage_moves` (ported), `body/stage.rs` | 222 + 198 + 236 |
| The rules of enrolment: `K/enrollment/detection.rs`, `manual.rs`, `audience.rs` | 980 | `body/hear.rs`; the intake rule is `reconcile_intake`; the detection pass is `saved-query`'s | 203 |
| Programs, steps and the step's send: `K/enrollment/program.rs`, `step_connector.rs`, `target.rs`, `K/step_body.rs`, `K/sender.rs` | 2,262 | `step_rules`, `opt_out_line`, `sticky_sender` (ported), `body/campaign.rs`, `body/send.rs` | 252 + 126 + 62 + 206 + 260 |
| The review of copy and its arms: `K/enrollment/copy_review.rs`, `copy_arms.rs`, `K/house_voice_guide.rs` | 1,009 | `copy_review_rule`, `arm_outcomes` (ported); a person's mark on the step | 98 + 51 |
| Suppression, the one-click link, the sender that stays: `K/send_hygiene.rs`, `K/one_click_unsubscribe.rs`, `K/compliance/opt_out_language.rs` | 926 | `unsubscribe_link` (ported, not called: G24); the stop in `body/member.rs` | 42 |
| The ladder as data, and its validator: `K/presets/*` | 853 | `ladder`, `consultancy_ladder` (ported); a ladder is a Record put by a verb (G93) | 169 |
| The reads: `K/judgments.rs`, `K/surface/campaign.rs`, `membership.rs` | 1,306 | `fit_fold`, `judgment_rows` (ported); `crm.campaign.read`, `crm.members`, `crm.pipeline`, `crm.dossier` | 28 + 31 |
| REWRITE: the declaration, the keys and the verbs (ten old files) | 1,462 | `lib.rs`, `declaration.rs`, `forms.rs`, `body/mod.rs` | 205 + 199 + 760 + 179 |
| DROP: the queue and the frozen envelope, held asks, the ranking of homes, the private index | 4,340 | none; the invariants are doors: one entry is one send (sentences 3 and 5); a reviewed step sends the copy that was approved (sentence 3); `crm.members` is a read over claims | 0 |

About 11,150 old lines ported or rewritten stand behind 4,242 new ones.

A second reading, as far as this build came. Three pieces of the old code were read again line by line, and a
fourth by its refusals:
- `K/enrollment/reconcile.rs` against `member_fold` and `body/member.rs`: the fold, its order of states, the merge
  of channels and the intake rule are the old file's. One rule the body had dropped is mended: a replacement head is
  written at the place of the oldest head it replaces (`keep_isolation_stamps`). One is not carried: the second
  derivation a head kept for a foreign query's exit that landed only as a record (FIX 9664,
  `Reconciliation::recorded_exit`). Here a Left is taken only when its epoch is the one the membership carries, so a
  foreign exit never reaches the intake rule and never takes the head's derivation; the exit stays in
  `saved-query`'s rows.
- `K/stage/external.rs` and `K/stage/projector.rs` against `body/stage.rs`: three rules the body had dropped are
  mended. `require_source_evidence`: a class of evidence names its source (a reply is a message of mail's, a booking
  an event of calendar's, a held call a believed `meetings.outcome` that says "held", cited by the claim or by its
  event; the other four classes ask a reference only). `require_owner_attestable`: the owner's word is admissible
  only where the rule allows it and past the ladder's proposal stage; an attested move still names its rows and its
  class. `live_stage_head_in`: two stage heads standing are a torn pipeline, and no move is made from them. Not
  carried: a move the ladder has no rule for answered "no change" in the old code and is REFUSED here
  (`crm.move_not_allowed`); the old proposal mode's head check is Memory's own (a proposed claim replaces nothing).
- `K/enrollment/manual.rs` and `K/enrollment/target.rs` against `body/member.rs` and `body/send.rs`: four rules the
  body had dropped are mended. Only a launched campaign enrols. A membership is about a person: here a contact of
  the core's own kind (`memory.contact`), never any entity. An enrolment names at least one channel with its basis,
  each channel once. A stop forbids an enrolment and every send: a stop standing for the person in ANY campaign
  the act is shown is read at an enrolment by hand, at one by the query and at every hand-over. Not carried: the
  check of a channel's sender when the enrolment is written (here the sender is read when a step is handed over: a
  sender that is no connected account sends nothing); the live counterparty contact of the (channel, sender) pair
  (no such row exists here: the address is the contact's own address claim); the stop's twins by a shared party key.
- `K/surface/campaign.rs`, by its refusals only: a launch asked for no program in the old code, so the body's own
  refusal of a launch with no step is taken out again (no new rule); a campaign's guide must name a note the act is
  shown (`notes.note`; only its refusal is proved here, the notes pack is not in the doors' build). Kept as built: a
  launch is of a draft (the old code also launched a paused campaign: here `crm.campaign.resume` does that, as the
  brief declares it).
The other pieces were NOT read against their old files in this build: the eleven other ported modules (none was
changed), and the old files behind `body/campaign.rs`, the rest of `body/send.rs` (`K/sender.rs`, `K/step_body.rs`,
`K/send_hygiene.rs` past its header) and the reads, which were built from the brief's rows and the ported rules' own
comments.
Expect findings there.

## What stays after an erase, and why

- Of a PERSON: nothing of this pack's. Every claim about the person and every entry go in the erase's commit
  (sentence 8). What still holds the person's id is the core's own: Memory's marks of the erase, the erase's entry,
  receipt lines.
- AT MAIL: a draft this pack wrote at mail, and a message that left, are mail's content (the recipient's address and
  the words sent). The person's erase does not reach them: mail's draft takes no source for its words. A send that
  still waits for its yes is ended by the erase of a row it named (the Gate's rule for named rows); no door here
  proves that for an erase (it is proved for an exit).
- Of a CAMPAIGN: its program, its steps with their words and its life row go with it (they are written from it). A
  membership stays as history, and an entry stays until its person goes; both hold ids and no word.
- A write of this pack answers ids, counts and states. A refusal's words name a rule or a reason, never a person's
  place or address.

## What is NOT done, each with its reason

- A STOP OF A PERSON WHO IS A MEMBER OF NO CAMPAIGN WRITES NOTHING: `crm.member.suppress` answers 0. The stop is
  kept on the memberships (one head for each campaign the person is in; read for every campaign from then on); a
  person-level stop with no membership is the sending pack's to keep (CRM-N4).
- THE PAUSE AT THE COMPLAINT THRESHOLD is not built: the old `K/surface/campaign.rs` paused a campaign whose
  complaints passed a rate and asked the owner whether to resume it. No complaint is told to this pack, and
  `compliance.complaint_pause_ppm` is not read.
- A HARD BOUNCE DOES NOT SUPPRESS. The old `K/send_hygiene.rs` (its first leg) wrote, in one turn, the bounce's
  fact, the stop on the channel and the member's head as suppressed; a soft bounce moved statistics only. Here mail
  tells this pack nothing of a bounce, hard or soft (its row of an outgoing message says sent, failed or not
  confirmed): an entry whose send failed is written `Failed`, and no stop is written from it. CRM-N3 and CRM-N4.
- `crm.unsubscribe.redeem` and the one-click link: G24. `unsubscribe_link` is ported and not called. Bulk mode with a
  List-Unsubscribe header: not built (the header is the sending pack's).
- THE AUTOMATIC SEND OF A DUE STEP: not built. A job runs under the pack's own Grant alone, and the core gives a
  body no way to arm a job under the Grant of the person who armed it (a body's arming records no armer) and no
  read of whether a named person still holds a power. So the pack's job sends nothing: at its moment an entry is
  written `AwaitsSender`, and a person who holds `crm.step.send` and mail's send sends it. CRM-N6 (the brief's G12).
- The hearing of `savedquery.change` (`crm.enrol`) fires since the core built CHID-N4 (this pack's CRM-N1), and is
  proved through the base host. The backstop job of the brief (`crm.enrol.every_secs`, here the trigger key
  `crm.enrol.every`) still reads the changes; it is the brief's own second trigger, not a way round the hearing.
- A step's send is settled when the pack HEARS mail's outgoing row ended (CRM-N3 by route A): the same entry,
  `crm.enrol`, reads each heard `mail.outgoing` row as it stands through its own view (matching on the row's
  state, never on how it was told) and settles every entry in mail's hands whose row is `Sent`, `Failed`,
  `Discarded` or `NotConfirmed`. The looks stay as the fallback the old rule had: an entry in mail's hands is armed
  to be looked at after 30 seconds, then after waits that double up to 15 minutes (the waits of the old held send, as
  constants of the declaration), for as long as the send has not ended. How many looks there are is the Setting
  `crm.step.look_again_most`, which starts not set (the old count was 192): where the Owner sets a number, a send
  whose row has not ended after the last look FAILS, with the receipt word `crm.send_not_ended_at_the_last_look`
  (old `crates/oneiron-server/src/campaign_enrollment.rs` lines 44 to 49, FIX 11514). The hearing reads the entries by a scan of the pack's own table `crm.entry` once a stretch.
- A send REFUSED at mail's call (`InnerCall::Refused`) refuses the person's `crm.step.send` at once with
  `crm.sender_refused`, naming mail's word and why; the entry is not written (it stays due or waiting for a person,
  and a person who holds mail's send may send it). "The entry says so" is NOT DONE: written `Failed`, the entry
  would be spent for every other sender and mail's word would be lost from the answer (a word on it is asked).
- `crm.last_contact.at` is the moment of the settle (the stretch in which the pack heard mail's row ended), not the
  moment mail sent: the pack reads only the first fields of mail's row, and `settled_at` is not among them yet.
  CRM-N7 stays open until a next run reads it.
- A send mail's person declined, or one mail dropped, is not asked again by this pack: a discarded row settles the
  entry `Failed` at once; a row left `Drafted` fails the send at the last look, where the Owner set one. A row mail sends
  after that last look leaves the entry `Failed` (the old held send failed the same way).
- A firing that was refused (the campaign not launched, the member not due, the copy not reviewed) is not armed
  again by itself: a pause and a resume of the campaign arm every still-due entry again, and a person's
  `crm.step.send` sends one. The judge's verdict and the sender are checked at a person's send, not at the firing.
- Evidence heard from `calendar` and `meetings` (a booked event, a held meeting, a no-show and its recovery): not
  built. `stage_moves::outcome_move` is ported and not called; no key for the no-show's wait is declared. A stage
  moves by `crm.stage.advance` naming rows the caller is shown (a held call: its believed `meetings.outcome`, read by
  its published kind and value, `// NAMES[meetings]`; no door proves that class with the real meetings pack). A reply is coded by a person (`crm.reply.route`),
  not heard from mail and not judged by `typed-judgments` (G9).
- The copy review by a judge, the house voice guide and the tally of A/B arms: not built (G9). A step's `arm` label
  and a campaign's `guide` are stored and not read; `arm_outcomes` and the judge's half of `copy_review_rule` are
  not called. The review is a person's own act apart from the writing (`crm.program.review`, which names the
  program's version its reviewer read); a put carries no word about it, and an edit of a step's words or subject
  clears it. The same person may write and then review: two acts, and a Member's preset holds no review.
- The three keys of a coded reply's disposition (`crm.reply.referral`, `.objection`, `.not_interested`): not
  declared; a ladder's own routes decide. `consultancy_ladder` (the preset's validator and dials) is ported and not
  called, and no ladder is shipped as a file (G93): a ladder is put by `crm.ladder.put`.
- `crm.today`, `crm.overdue` and `crm.judgment_rows` as verbs: not built. `crm.dossier` answers what is overdue for
  one person; `judgment_rows` is ported and not called.
- The rotation of a dead sender (`crm.sender.rotate_on_dead`): not declared. A member whose bound sender is not a
  connected account gets nothing (`crm.member_not_due`). `identity.pin` of `channel-identity` is not called: the
  sender that stays is the member's own channel row.
- `crm.copy_review` at one campaign (G80): the key is read at the vault alone.
- A PAUSE A PERSON SET IS NOT ENDED BY THE PACK'S OWN JOB. At the date of the pause `crm.member.wake` states
  "enrolled" again, and Memory holds the job's word for a person: the member
  stays paused until a person accepts the wake (`crm.proposal.accept`), and then the step refused meanwhile is armed
  again (`at_the_date_of_a_persons_pause_the_job_proposes_the_wake_and_a_person_accepts_it`). The same holds for a
  saved query's change over a membership whose head a person stated last (a Left over a member a person paused, a
  re-entry over a member a person exited). The wake asks `saved-query` for no fresh judgment.
- A marking a law asks for inside the subject line: the campaign's `marking` is a first line of the body.
- An agent's own role preset ("all but the launch"): not declared; the member's and the admin's presets stand.
  `// CHOICE[CRM-7]` in the declaration: an Admin holds every verb a person calls that a role can give (the launch
  and the review among them); the brief names no preset for a Member, who works campaigns and people and holds no
  launch, review, send or archive. `crm.step.send` is in NO preset: the core joins to a role no verb that reaches
  a guarded effect, so a send is held by a Grant that names it (the same holds for mail's send).
- Two machines: nothing is proved on a second machine.

## The names other packs lean on

No pack leans on this one. `offer` reads that a campaign names the note that is its brief: `CampaignPut::brief` and
`CampaignView::brief` (an id; read as words, no price is enforced from it). `compliance`'s mark of a governed person
names this pack as `crm`; the pack does not call `compliance.governed.mark` yet (its hook judges no receiver today, so
the pack asks `compliance.judge` itself before every send).

What this pack leans on. The forms of `saved-query` and `compliance` and the names of their kinds are those of the crates
`forms-saved-query` and `forms-compliance`; mail's forms are copied from its page and compared byte for byte in
`the_copies_of_saved_querys_mails_and_compliances_forms_write_the_bytes_those_packs_write`:
- `saved-query`: the kind `savedquery.change` and its stored form `Change`; the read verb `savedquery.changes`.
- `compliance`: `compliance.judge` with `JudgeArgs` and `Verdicts`; the JSON values of its claims `compliance.basis`
  and `compliance.place` on a person, which the judge's facts are read from.
- `mail`: the kind `mail.outgoing` (heard; the first fields of its stored `OutgoingRow`, read through the hearing's
  own view), `mail.account.list`, `mail.draft.put`, `mail.draft.read` (the head of its view), `mail.message.send`. The
  pack's own Grant asks for all four: the Gate asks every pack on the way of a nested call for the called verb's
  power, so a person's `crm.step.send` reaches mail's draft and send only when the pack holds them too. No job of
  the pack calls the draft or the send.
- the core: the predicate `memory.contact.address`.
The tests reuse the mail pack's own harness (its mail service on loopback, in Gmail's shapes as that pack's notes
say) by path, and write no stand-in of their own.

## The mend after the second reading of the first build

Nine lines were read; each was checked in the code first.
- HEAVY, a due step sent under the pack's own Grant after the launcher's power was gone: MENDED. The job sends
  nothing (above); the two verbs of mail's stay in the pack's Grant because a person's own send needs them there.
- The job's verb declared as reversible work while its body sent: MENDED by the body. It no longer sends, and is
  declared as what it does: reversible work on `crm.rows`.
- An entry settled only by chance, a follow-up with no wait never armed, the last step never settled: MENDED.
- A review set by the author in the same put: MENDED (`crm.program.review`). ITS TWIN, found in the mend: the
  campaign's marking and postal address leave with every step, round its words, and a `crm.campaign.put` could
  change them after a review. MENDED: a review names the lines it was given with (`StepStored::reviewed_with`, an
  id over the two lines; no word of them), and it counts only while they stand so. The way out line and the
  sender's address are not under the review: they follow the receiver and the member's bound account.
- The way out always in English: MENDED (`opt_out_line::one_to_one_opt_out`; since the next mend, by the receiver's
  LATEST observed place, as the old code chose it).
- `crm.member.enroll`'s undo: MENDED (not stated). The entry's id cut at a byte offset: MENDED.
- The role presets: MENDED for the launch and the review; `crm.step.send` in a preset is NOT A FAULT to mend: the
  core gives no verb with a guarded effect by a role. CHOICE[CRM-7] says the rest.
- `crm.last_contact.at`: NOT DONE as asked (CRM-N7); the moment is now at most one look after the send.
- What the pack's JOB writes, row by row (the ruling on CRM-N2: what no person wrote is held at birth by the
  design): an ENTRY, with its `AwaitsSender` and its count of looks, stands in the pack's own plain table
  `crm.entry` and is held by nobody; a membership the backstop derives, a wake at the date of a pause and the last
  contact of a proved send stay CLAIMS held at birth until a person accepts them, and sentence 2 stays NOT PASSED
  with CRM-N2.
- What the core offers for "a send for the launcher", as read for this mend: a job's power is a power of its
  pack's own Grant; a body's arming of a job records no armer; `CoreCalls` holds no read of whether a named person
  holds a power at a place. So the job sends nothing, and CRM-N6 asks for one of the two.

## The mend after the reading of that mend (a run on the landed pack)

After the merge of the core's tree (the hearing of another pack's rows) and of mail's reader rule on
`mail.outgoing`, every test of the pack passed (49 and 17) before any change. Then, in this order:
- CHID-N4 = CRM-N1, built in the core: sentence 2's hearing is proved through the real saved-query pack (the door
  above); it was seen red with `crm.enrol` taking nothing it hears. Sentence 2 stays NOT PASSED with CRM-N2 alone.
- CRM-N3 by route A: the pack hears `mail.outgoing` and settles an entry when mail's row ends (above). Seen red
  with `mail.outgoing` not heard. The refusal at the call: told at once, the entry not written (NOT DONE as asked).
- The reading's three MED lines, each seen red before its mend: after the last look the send FAILS (`after_look`,
  the old FIX 11514; since then only where the Owner set how many there are); the way out's language is the receiver's latest observation, the weight plays no part (old
  `K/compliance/opt_out_language.rs` lines 82 to 95 and `select_jurisdiction`); `crm.program.review` names no undo
  (`Undo::Unstated`: a put of the same words keeps a review).

## Five-Loss Guard List (break-to-prove)

One line per guarantee: the loss it stands against (strictly one of five: secret leaves, read/write beyond grant, cash leaves, sole-copy data lost, owner locked out), the guarantee, its guard test, and the smallest break of the product that undoes it (white space folded). To prove a guard, make its break, run its test (in this crate, or in the crate the line names), see it red, undo the break, see it green. Each break below was made on 2026-12-23 in the test build and turned its guard red; without it the guard was green.

- **secret leaves**: A person's crm.step.send names exactly the member's own address as To; any other recipient frame is refused. Guard: `tests/crm/main.rs::gate::a_send_naming_another_address_than_the_members_own_is_refused`. Break: in `src/body/send.rs`, `hand_to_sender`, `!named[0].address.trim().eq_ignore_ascii_case(address.trim())` becomes `false && !named[0].address.trim().eq_ignore_ascii_case(address.trim())`.
- **read/write beyond grant**: A step is not handed to the sending pack when compliance asks about the receiver; nothing is drafted. Guard: `tests/crm/main.rs::gate::a_receiver_compliance_asks_about_is_refused_before_anything_is_drafted`. Break: in `src/body/send.rs`, `hand_to_sender`, `if !verdict.asks.is_empty() {` becomes `if false && !verdict.asks.is_empty() {`.
- **read/write beyond grant**: A stop standing for a person forbids every later send to them, including from another campaign. Guard: `tests/crm/main.rs::gate::a_stop_in_one_campaign_forbids_a_send_from_another_campaign_the_person_is_enrolled_in`. Break: in `src/body/send.rs`, `standing`, `if member::stopped(call, entry.person) {` becomes `if false && member::stopped(call, entry.person) {`.
