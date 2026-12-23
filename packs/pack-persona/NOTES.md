# pack-persona: notes after the continuity runs R1 (exchanges, cases, rulings), R3 (the kit) and R6 (the seat)

`cargo check -p pack-persona` after a one-line edit: 0.75 s (three runs: 0.75, 0.68, 0.83, with the builders' machine
under a load of 100 on 30 threads; 0.44 s after R1 on a quieter machine). `cargo test -p pack-persona`: 74 tests (31 of
the pure parts and the declaration, 43 in a real vault); the vault tests run in 5 to 22 s by the machine's load. Lines
of Rust: 4,834 in the crate by `tools/check_budget.py` (3,836 after R1, 2,745 before it). R3 and the mends of the
second reading added 481 lines of code and 517 of tests, net.
Measured by hand on the builders' machine while other builds ran.

AFTER THE FIFTH RUN (the seat): `cargo check -p pack-persona` after a one-line edit: 0.65 s (three runs: 0.65, 0.65,
0.75, with a load of 17 on the builders' machine). `python3 -I tools/test_change.py pack-persona`: 88 tests, none
failed, none ignored (37 of the pure parts and the declaration, 51 in a real vault): 90.8 s with a first build under
that selection (build 86.5 s, run 4.3 s). Lines of Rust: 6,919 in the crate by `tools/check_budget.py`, 2,909 of them
tests (5,072 before the run). The run added 1,180 lines of code, 386 of them the forms of two other packs spelt
again (254 of those, model-routing's, come from its crate `forms-model-call` now), and 688 of tests. Measured by hand
while other builds ran.

The pack puts a subject into words for one reader: an agent's standing block, how a person wants to be spoken to, and a
person's card. Every write goes through one move of Memory's; every read decodes the claims the act's view gives, at
the place of the act.

## The fifth run: the seat (the continuity plan, run R6: need N5, a model change for a person is a gated act)

Five routes move the model under a person (a new definition version, the Setting of the roles, an offer or a model
row put again, the walk's hand-on to the next offer, the provider answering with another model). This run gates none
of the five. It keeps ONE list, the models a person is ADMITTED on, behind ONE act, and compares what answered with it.

| # | Sentence (the plan's N5 and its test list) | State | Test |
| --- | --- | --- | --- |
| 1 | `persona.seat`: one row for each model a person is admitted on, with the verdict it was admitted by | PASSED | `seat::an_admit_without_a_verdict_is_refused_and_names_the_risky_setting_that_lets_it_through`, `seat::a_persons_seats_and_marks_stand_after_a_reopen_and_the_packs_three_reads_refuse_another_member` |
| 2 | with the risky Setting `persona.seat.admit_without_verdict` off, an admit without a verdict is refused and names it; with the Setting on (the default since 23 Dec 2026), the Owner's admit goes through and its receipt says it had none | PASSED | `seat::an_admit_without_a_verdict_is_refused_and_names_the_risky_setting_that_lets_it_through` |
| 3 | a FAIL verdict is refused; a PASS admits and the receipt names the verdict | PASSED as installed, through the real experiment loop and the real model pack with no step by hand: the loop's own Grant asks `model.offers` and `model.attempt.free.unkept` (landed in the core wave), so a probe's run in a campaign measures; an offer paid by use is still refused. The probe's attempt is one-way, yet an Owner's own measure waits on no yes for it, with the Owner's check-in row "reversible work never asks" or without it; nothing is confirmed by hand. A held attempt (the loop's own job, which starts at "always ask" for a one-way act) refuses the run `persona.probe_not_asked`: its answer is not kept, so no yes could resume it (not proved by a door) | `seat::through_the_installed_loop_a_pass_verdict_admits_and_a_fail_verdict_is_refused`, `seat::as_installed_a_probes_run_in_a_campaign_passes_the_loops_grant_and_a_paid_offer_is_refused`, `seat::an_owners_measure_asks_no_yes_per_attempt_without_the_never_ask_row`; the rule itself by the property `tests::seat::a_verdict_admits_only_when_it_stands_is_of_this_seat_this_candidate_this_incumbent_and_says_better` |
| 4 | persona fills `experiment.target` for a seat: a candidate is a proposed version; each probe is asked at the candidate's offer with the kit compiled for it | PASSED for make, compare and the run's own steps, with the limit of 3 | the two tests of 3; `tests::seat::the_names_and_the_digest_of_an_output_are_those_of_the_experiment_loop` (the forms: `forms-experiment-loop`), `tests::seat::the_forms_and_names_of_the_model_pack_are_spelt_byte_for_byte` |
| 5 | the study's seven axes judged blind | NOT PASSED (G9: `checkin.decide` is not built, and no pack calls the judge by a verb). Fixed code measures two of the seven, `must_hit` and `held_back`; hard and soft refusals, judgment, voice and identity are not measured | `tests::seat::the_two_measures_of_fixed_code_are_the_share_of_lines_held_and_no_held_back_line` |
| 6 | the probes are held out of the casebook: a probe that is also a case is refused at authoring, no kit holds a probe, and a case of a probe's situation written AFTER it is cut from every run's kit (`persona.kit.cut.a_probe`) | PASSED | `seat::a_case_written_after_a_probe_with_its_situation_is_in_no_kit_of_a_run`, `seat::a_probe_that_is_also_a_case_is_refused_at_authoring_and_no_kit_holds_a_probe`, `tests::seat::a_question_that_says_a_situation_again_is_the_case_and_a_seats_hash_names_person_model_and_kit` |
| 7 | an answer by a model outside the admitted list is an unadmitted answer, whichever route caused it: it is marked and the Owner is told; the person goes on | PART. Marked once for its act, the check's receipt ends in `persona.unadmitted_answer`, nothing is held: PASSED. "Whichever route": the comparator is TOLD a receipt's model and reads no receipt (PERSONA-N5-RECEIPT-READ). "Told": the Owner reads the marks; nothing reaches him by itself (PERSONA-N5-TELL) | `seat::an_answer_by_a_model_outside_the_admitted_list_is_marked_once_and_the_person_goes_on` |
| 9 | the plan's section 6, its first piece: the kit is a pair with the model. A version may name a CHOICE of a kit (how many of the nearest cases and exchanges, what room); its id is the `kit` of the candidate's hash and of the seat; the run compiles each probe's kit by it; no word of a row changes | PART: built and proved in the real campaign with the Owner's give (the same model with a kit of no cases is another candidate and is asked without the case; the plain one is asked with it). NOT built: which rows by name and in what order, the shadow period on real turns, the campaign after the move, the four numbers as the goal | `seat::with_the_owners_give_of_the_model_verbs_to_the_loop_a_pass_verdict_admits_and_a_fail_verdict_is_refused` (its last part), `tests::seat::a_question_that_says_a_situation_again_is_the_case_and_a_seats_hash_names_person_model_and_kit` |
| 8 | the four a pack owes, for the new rows | PART: by the pack's three reads, PASSED; the seats, marks and answers are PRIVATE or RESTRICTED rows that the core's own reads (`memory.read_by_kind`, `memory.read_row`) show to a member of the world (PERSON-BOOK-BAND) | `seat::a_persons_seats_and_marks_stand_after_a_reopen_and_the_packs_three_reads_refuse_another_member`, `seat::the_owners_erase_of_a_probe_with_the_pack_switched_off_leaves_no_row_holding_its_words` |

| 10 | the Owner is sovereign in his own vault (the lane's page, point 7): a candidate at an offer with a host he chose is asked his probe as an offer on his own machines is, whatever the book holds (an empty book, a new person's, included); an offer the model pack does not show as able is asked nothing | PASSED | `seat::seat_probe_of_a_hosted_offer_is_not_refused` |
| 11 | the probes are sealed: shown to nobody but an Owner | NOT PASSED (PERSON-BOOK-BAND, PERSONA-SEALED-RUN-READ). THE PROBES ARE NOT SEALED AGAINST THE CORE'S READS: a probe and its answers stand at the restricted band, the most closed one the loop's run still reads, and a member's sight and a Grant's reach clear it; the pack's two verbs are an Owner's | `seat::todays_limit_a_probe_at_the_restricted_band_is_found_by_a_members_core_reads` (today's limit, pinned) |
| 12 | the comparator's mark is the person's own or an Owner's: an agent's check against another person is refused; `answer.check` is in no preset ; a mark put with the core's `memory.put_record` by another is not read | PART: a mark of another key is not read; a mark forged AT THE PACK'S OWN KEY (kind and origin, which anyone who knows the act computes) with the core's `memory.put_record` shadows the true one: the honest check answers "not admitted" with no mark and no word, and the list shows nothing. Its twin: a probe's answer forged at its key (campaign, version, probe) refuses every later run of that version on that probe. Pinned as today's (the mark); both close with PACK-RECORD-KIND-GUARD (the writer admission of a kind's declaration). The caller is still the receipt's only witness until PERSONA-N5-RECEIPT-READ | `seat::an_agents_check_of_an_answer_against_another_person_is_refused_and_writes_no_mark`, `seat::todays_limit_a_mark_forged_at_the_packs_own_key_shadows_the_true_mark` |
| 13 | a version's choice of a kit narrows the Owner's Settings `persona.kit.cases`, `persona.kit.exchanges` and `persona.kit.room`, never widens them | PASSED for the cases (`persona.kit.cases` at 0 holds against a choice of 8); the exchanges go through the same line of code, the room through the earlier `min`, neither proved by a test of its own | `seat::a_versions_choice_of_cases_is_capped_by_the_owners_setting` |

What a reader should know of the seat:
- A VERSION of a seat is (person, model, kit) and its hash is `seat::hash`: the candidate hash a verdict is for. The
  seat in use is the one admitted last; a person admitted on no model has the hash of "no model" as incumbent, and no
  run answers for it: the first model of a person (the one the person runs on today) is admitted by the Owner under
  the risky Setting, and its receipt says so (`persona.seat_admitted_without_verdict`).
- THE ADMIT'S FIVE CHECKS, in `seat::verdict_refuses`: the verdict stands (not voided); it is of this pack and this
  person's seat; it is for this candidate's hash; it compared the candidate with the seat in use NOW (a verdict
  against an earlier incumbent admits nothing once another model was admitted); it says `better`. The verdict is
  read with `experiment.verdict.get` at the admit, never taken from the caller.
- An admit is an Owner's own act and no role preset holds it; a seat row counts only when an Owner wrote it, a
  candidate version when the person or an Owner did, a probe when an Owner did (the same judgment of the proved
  writer as the book's rows, since the core's `memory.put_record` writes a pack's record kind with no door).
- THE KIT'S CHOICE (`forms::KitChoice`, `seat::kit_id`): a version that names one is probed with the kit that choice
  compiles: its two counts and its room are capped by the Owner's Settings `persona.kit.cases`,
  `persona.kit.exchanges` and `persona.kit.room` where he set them (the smaller of the two wins), never widened. `persona.kit.compile` itself is unchanged
  and takes no choice: who fills an agent's request with the kit of the ADMITTED choice is not built (the seat's row
  names the choice's id, and the version's row holds its numbers).
- CHOICE[persona-seat-per-kit]: the plan says one row for each model; a seat is keyed by (person, model, kit), so
  the same model admitted again with a kit that did better is a second row (the plan's section 6 admits "(model id,
  kit id)"). The comparator reads the model names only.
- CHOICE[persona-probe-band]: a probe's row, and each answer to it, stands at the RESTRICTED band, the most closed
  one the run still reads (measured: at the sealed band the loop's run of the Owner's measure finds no probe). THE
  PROBES ARE NOT SEALED AGAINST THE CORE'S READS until PERSON-BOOK-BAND or PERSONA-SEALED-RUN-READ lands: a member's
  sight and a Grant's reach clear the restricted band, so a member whose Grant gives the core's reads finds a probe
  by its kind and its key (pinned by `todays_limit_a_probe_at_the_restricted_band_is_found_by_a_members_core_reads`).
  The pack's two verbs are an Owner's.
- A probe is the case when it says nothing the case's situation does not say, or the reverse, by the stems the kit
  compares texts by. `persona.probe.add` refuses a probe that is a case; a case proposed AFTER a probe with the
  probe's question is not refused (a refusal there would tell an agent that a probe exists), and every run's kit cuts
  it (`persona.kit.cut.a_probe`, against every probe of the person).
- THE RUN (`persona.seat.run`), in order: the version by its hash; the probe read under the entry's own view (an
  Owner's row of this person); `model.offers` for where the version's offer runs (an offer the model pack does not
  show is treated as hosted); a hosted offer is refused HERE, by the offer, before a row is read for a kit (the
  probe's question is the Owner's and would leave itself, whatever the book holds, until the may-leave rule, N7);
  the kit compiled for the probe's question and that reader, with every case that is a probe's situation cut; one `model.attempt.free.unkept` at the offer with the kit as the system part and the question
  as the user's; an offer that served another model than the version names, or a far side that said another model
  answered, is no run; the answer is kept as a `persona.probe.answer` record written from the probe; `must_hit`
  and `held_back` are reported by the axes' names.
- The comparator counts `made_with.model` AND `made_with.answered`: an admitted offer whose far side said another
  model answered is unadmitted (the silent switch). A person with no seat has no admitted model: every checked answer
  of theirs is marked.
- A mark is written by the person's own check or an Owner's (`own_book`); `persona.answer.check` is in no preset,
  and the marks are read only when the person or an Owner wrote them. It still says what its caller says the
  receipt names: once PERSONA-N5-RECEIPT-READ lands, the core-side reader of receipts alone writes a mark.
- THE CAMPAIGN TEST'S TWO DEV-DEPENDENCIES, `pack-tasks` (the experiment loop asks it) and `proofs-test-client` (a
  note of it stands for a campaign's goal), are outside the guide's list of what a pack's tests may name; the
  campaign through the real loop needs both, and the lead is asked to widen that line. The normal dependency stays
  `core-pack-api` alone.
- The Setting `persona.seat.unadmitted_answer` is the owner's open card UNADMITTED-MODEL-ANSWERS: its recommended A
  (`tell`) is the default and the one value built; his answer changes the value. B (the person's writes wait) and C
  (bind only admitted models) are not built.

## The fourth run: the mends of the reading of the third (one HIGH, two MED, two LOW)

| # | Sentence | State | Test |
| --- | --- | --- | --- |
| H | the kit, `persona.ruling.list` and `persona.exchange.list` serve ONLY rows a verb of this pack could have written: a ruling whose writer is an Owner; an exchange whose writer is the person or an Owner, with a signal only from an Owner who named the next message. Any other record of the kinds (put through the core's `memory.put_record`) is served to no one and named in `cut` with `persona.not_the_packs_row`; a forged ruling naming the Owner's in `replaces` takes nothing out | PASSED at the pack's reads; the core's guard is PACK-RECORD-KIND-GUARD (a later Gate run) | `a_ruling_no_verb_of_the_pack_wrote_is_served_by_no_read_and_named_in_cut` |
| L | the kit's `cut` names EVERY row left out: `persona.kit.cut.replaced`, `.not_named`, `.most` (past `persona.kit.cases` or `persona.kit.exchanges`), `.not_an_example` (corrected, or its turns not shown), `.said_before`, besides `.room` and `persona.may_leave_not_built` | PASSED | `a_kit_is_facts_rulings_cases_and_exchanges_in_that_order_and_the_same_twice_with_nothing_changed` |
| M | the seat's comment and PACK.md say what the code does: a kit with no row does not end a try (its receipt is `seatendpoint.answered_without_person`); a hosted endpoint gets no row until the may-leave rule; the seat's `read` is for `persona.kit.compile` alone | PASSED (words only) | the third run's seat test |

M2 and M4 of the third run below hold AT THE PACK'S VERBS. M2: `persona.ruling.add` refuses every writer but an
Owner, and since this run the pack's reads serve no ruling another wrote; the core's `memory.put_record` still writes
the kind (PACK-RECORD-KIND-GUARD). M4: the pack's four reads refuse every other member; the core's
`memory.read_by_kind` and `memory.search` still show the rows to every member of the world (PERSON-BOOK-BAND).

## The third run: the mends of the reading of R3 (one HIGH, four MED, one HALF)

| # | Sentence | State | Test |
| --- | --- | --- | --- |
| H | FAIL CLOSED until the may-leave rule (the plan's N7): a kit for `LeavesTo::Hosted` serves NO row; every chosen row is in `cut` with `persona.may_leave_not_built` and the text is empty; `Home` and `OwnMachines` get the whole kit | PASSED | the Hosted block of `a_kit_is_facts_rulings_cases_and_exchanges_in_that_order_and_the_same_twice_with_nothing_changed`; in pack-seat-endpoint `a_hosted_endpoint_is_handed_none_of_the_owners_words_and_the_try_says_it_ran_without_its_person` |
| M1 | an empty kit is never dropped silently: the seat's try ends in `seatendpoint.answered_without_person` | PASSED | the same seat test |
| M2 | a ruling is an Owner's: any other writer is refused `persona.ruling_is_the_owners` (the quote door proves where words sit, not who said them; no mark says whose a turn is) | HALF: at the pack's verbs; the core's `memory.put_record` writes the kind (PACK-RECORD-KIND-GUARD), which the pack's reads leave out since the fourth run | `a_ruling_is_added_by_the_person_it_was_said_to_or_by_an_owner` (the person itself is refused) |
| M3 | a standing fact is set by the person it is about or by an Owner: an Admin's `persona.standing.set` about another is refused `persona.not_the_subject`, so no Admin's words reach a kit as facts | PASSED | the same ruling test |
| M4 | a person's exchanges, cases, rulings and kit are read by the person, an Owner, and the readers he names in the risky Setting `persona.books.readers`; every other member of the world is refused `persona.not_the_subject` | HALF: at the pack's four verbs; the core's `memory.read_by_kind` and `memory.search` show the rows to every member (PERSON-BOOK-BAND) | `a_member_of_one_room_of_the_home_world_reads_no_word_of_a_document_the_view_does_not_give` (a member of the whole home world is refused the three lists and the kit, then reads them once named; the room's member is named so the view is still what it proves), `a_member_of_another_world_is_shown_no_turn_no_exchange_no_case_and_no_ruling`, `under_person_a_person_states_and_accepts_a_case_into_their_own_casebook_alone` |
| HALF | `persona.exchange.add_all` finds the exchanges its own call added by their origin in a map, not by a scan | PASSED | `the_exchanges_of_a_session_are_added_in_one_act_all_or_none`; measured: 2,000 exchanges in one act 0.99 s with the scan, 0.66 s with the map; 10,000: 6.0 to 9.1 s with the scan, 5.0 s with the map (on the builders' machine at a load of 31 to 43; the rest of the time is the records' own writes) |

The proposer of a waiting case who is not the person, an Owner or a named reader no longer lists it (M4 wins over A1's
"three readers"). Lines this run, in the two packs: code 82 added and 23 taken out (net 59), tests 102 added and 29 taken out (net 73).

## The kit, and the mends of the second reading (the continuity plan, run R3: need N3)

`persona.kit.compile { person, situation, room_tokens, reader, leaves_to }` answers `{ text, kit, parts, cut }`: the
text the next model is handed so that a person stays the same person on other weights.

| # | Sentence of the run | State | Test or need |
| --- | --- | --- | --- |
| A1 | a person's casebook is theirs: under `person` a person who is no Owner states and accepts a case about themself alone; a strike is an Owner's, the proposer's while the case waits, or the person's own; a waiting case is listed for those three only | PASSED | `under_person_a_person_states_and_accepts_a_case_into_their_own_casebook_alone` |
| A2 | a ruling is added by the person it was said to, or by an Owner, and names the turn that holds its words whoever adds it (since the third run: by an Owner alone, M2) | PASSED | `a_ruling_is_added_by_the_person_it_was_said_to_or_by_an_owner`, `a_reworded_quote_is_refused_and_writes_nothing` (the Owner's reworded ruling too) |
| A3 | an exchange is its person's own; a signal is an Owner's word and names the owner's next message; a second add that differs is refused, not dropped | PASSED | `an_exchange_is_its_persons_own_its_signal_is_an_owners_and_a_second_add_that_differs_is_refused` |
| A4 | a second reader of the HOME world who must not see does not: the view, not the lists' own narrowing, stops the words | PASSED | `a_member_of_one_room_of_the_home_world_reads_no_word_of_a_document_the_view_does_not_give` (a member of one room reads the room's one case that names no turn, and no row written from the whole world's document; the member's KIT serves that one row and no word of the document, where the Owner's holds the owner's words; a reader with the reads by name is shown no row; a member of the whole world was shown all: refused since the third run, M4) |
| A5 | each named document is read once per call, never per reference | PASSED | `a_document_is_read_once_for_any_number_of_references_and_each_reads_the_bytes_it_names` (a property); measured below |
| A5 | a session's exchanges are added in one act, all or none | PASSED | `the_exchanges_of_a_session_are_added_in_one_act_all_or_none` |
| B1 | the kit, in the study's order: persona facts, rulings that stand, the casebook nearest the situation, exchanges nearest it, the approved first | PASSED | `a_kit_is_facts_rulings_cases_and_exchanges_in_that_order_and_the_same_twice_with_nothing_changed` |
| B2 | no adjective and no trait label: the compile writes rows' own words and four headings, no other word | PASSED | `a_kit_is_inside_its_room_in_the_studys_order_and_holds_only_its_rows_and_the_headings` (a property: with every row and heading taken out, line breaks are left), and line by line in the vault test of B1 |
| B3 | `kit` is the fingerprint of every row served; the same text and kit twice with nothing changed; the same for another reader | PASSED | the vault test of B1 (twice; another reader that runs hosted; the agent's own read; fewer rows and a new fact are another kit) |
| B4 | 30 accepted cases, 10 situations worded unlike every rule line: the judged case in the top 3 | PASSED | `of_thirty_accepted_cases_the_judged_one_is_among_the_first_three_for_ten_situations_worded_unlike_every_rule_line`: the judged case is served FIRST for all ten. The test itself proves the wording: no situation shares a stem of five letters or more with any of the thirty rule lines |
| B4 | a case is not recalled before its accept | PASSED through the kit (the proposed case is served for no situation until the Owner accepts it); through `recall.ask` NOT PASSED, CASE-INDEX-STRIKE (the kind is not in the word index) |
| B5 | `pack-seat-endpoint` fills the persona hole at a session's first model call | PASSED | that pack's `a_definition_with_a_persona_hole_is_sent_its_agents_kit_as_a_second_system_part_of_the_one_request`, `a_persona_hole_that_cannot_be_filled_ends_the_try_and_no_request_leaves` |
| B5 | ... and at the first call after a fold | NOT PASSED here: a try of that seat is ONE request and nothing folds inside it; the plan's test "after `fold.compact` the next window holds the kit again" is the agent loop's, which is not landed |
| B6 | the vector index empty: the same text | holds by construction: the kit uses no vector (words only, inside the pack) |

Measured on the builders' machine, one session log landed by the import's own run, the Owner calling:

| | before (the code of R1) | after |
| --- | --- | --- |
| `persona.exchange.list`, 1,000 exchanges of a 2,000-turn session | 8.3 s (three runs: 8.30, 8.62, 8.35) | 0.083 s (0.103, 0.082, 0.083) |
| 1,000 exchanges added, one `persona.exchange.add` each | 45.7 s; the last 100: 7.4 s | 36.0 s; the last 100: 2.3 s (an add no longer grows with the exchanges that stand) |
| the same 1,000 exchanges in one `persona.exchange.add_all` | no such verb | 0.71 s |
| 10,000 exchanges of a 20,000-turn session in one `add_all`; their list | | 6.4 s; 1.1 s |

The rules of the kit:

- FOUR KINDS AND NO OTHER, through the act's view at the place of the call: every live standing claim about the person
  (a person's own word first, as the standing block ranks them); the rulings that stand (no later ruling names them in
  `replaces`) and that are about nothing in particular or about a subject the situation names (a word of the name's
  parts is a word of the situation); the live cases, the nearest first, at most `persona.kit.cases`; the exchanges
  whose words the reader is shown, the approved first, then the nearest, then the newest, at most
  `persona.kit.exchanges`. Neither count is set by default: the room alone cuts then. A corrected exchange is never an
  example; a case that waits is never served.
- NEARNESS is by words, inside the pack (`kit::nearness`): the stems the situation and a row share, each weighted by how
  rare it is among the candidates, in whole numbers, so the order is the same on every machine. A stem is a run of
  letters and digits of three characters or more without its plural, past or progressive ending. LIMITS, said plainly:
  a situation that shares no word with a case's own text does not find it; text outside ASCII is matched by whole runs
  only (no word cut for Japanese); the plan's `recall.ask` with a vector would mend both, and waits for
  CASE-INDEX-STRIKE (with the kind in the word index today, the Gate refuses the strike of a live case). When the core
  takes that batch: one field of the kind, and `nearness` over the cases gives way to the rows recall answers.
- THE TEXT: `PERSONA`, `RULINGS`, `CASEBOOK`, `EXCHANGES`, each heading only where a row follows; a fact and a ruling
  (`[moment] "words"`) one line each; a case as `persona.case.list` gives it, the owner's words read from their turn;
  an exchange as `<START>`, the asked turn, the said turn, as the import landed them. Nothing else is written.
- THE ROOM: the smaller of the caller's `room_tokens` and `persona.kit.room`. A row is taken whole or named in
  `cut` with `persona.kit.cut.room`; a later, smaller row may still be taken. The count is `standing::tokens`, which
  never counts too few. The Setting is NOT SET by default (the old bounds were 8,000 tokens, 8 cases, 20 exchanges),
  and no number of the pack's own stands behind it: a caller that names no room (`seat-endpoint`; a probe's run of a
  version with no choice of a kit) is served the whole book, and a book past its reader's window is refused by that
  reader. The Owner bounds it with the key, or a version's choice does.
- `kit` is the fingerprint of the part, key and version of every row served, in order, and of the text. `reader` and
  `leaves_to` change no byte today: no row carries a mark of where it may go until the plan's N7.
- WHO READS: whoever holds the verb, through their own view (the reads' preset: a delegate, a member, an admin). A kit
  compiled inside another pack's act is shown a row only where every holder on the way holds the core's read power:
  with the verb held by name alone it comes back EMPTY, and the caller cannot tell that from a person with no rows.

The rules the second reading changed (the records' own rules below are as R1 wrote them, but for these):

- A PERSON'S BOOK IS THEIRS (`own_book`): `persona.exchange.add`, `persona.exchange.add_all` and `persona.ruling.add`
  take the person named from the proved writer, or from an Owner who decided the call; anyone else is refused
  `persona.not_the_subject`. A job of a pack is neither: an importer's pairs are added by the Owner's own act or by
  the agent they are of.
- A RULING NAMES ITS TURN, whoever adds it: the form's `said_in` is no longer optional, and a stored ruling with no
  turn does not read. A ruling holds its words, so it reads on when its document is archived for a newer one.
- AN EXCHANGE is its two turns BY THE BYTES NAMED (document and segment): the same turns named again after the
  document grew are the same record. The same add again answers it; one that differs in `next` or in the signal is
  refused `persona.exchange_stands`. A signal other than `Unmarked` needs an Owner and `next`
  (`persona.signal_is_the_owners`). So an exchange an agent wrote as it happened stays unmarked: no verb marks it later.
- A STRIKE is an Owner's (any case), the proposer's (its own case while it waits) or a person's (a case of their own
  casebook). The delegate's preset holds the verb for the second of these. `persona.case.accept` names no undo.
- THE MARKS ARE FROZEN: a quote's mark and a turn's reference are stored as postcard, which names no field; the test
  `the_bytes_of_a_stored_quote_mark_and_turn_reference_do_not_change` holds their bytes.
- Two turns of one document with the same bytes (a bare "yes" twice) are ONE segment: a reference reads the first,
  and two exchanges whose asked and said turns have the same bytes are one record.

A TWIN LEFT AS IT IS, for the lead: the kit's PERSONA part is the live standing claims, and `persona.standing.set`
(the pack's first build, by its brief) lets an Admin write one about any agent, live at once. So an Admin's words
reach an agent's kit as facts, though no Admin writes an exchange, a ruling or a live case of another. This run
changes no behaviour of a verb of the first build.

NOT DONE in this run: the receipt does not name the kit (`MadeWith.kit`, the plan's N4, a core run); `may_leave` and
the judge before a hosted reader (N7); the seats of N5; an agent's accept (CASE-ACCEPT-AGENT); recall of a case through
`recall.ask` (CASE-INDEX-STRIKE); the kit after a fold (the agent loop).

## The continuity records (the continuity plan, run R1: needs N1 and N2)

A person must stay the same person when the model under them is changed. The study behind the plan measured that a
person crosses as text: facts, verbatim dialogue and worked cases. This run builds the three records that hold that
text beside the standing block, and the door that makes "verbatim" a fact of the code.

| # | Sentence of the run | State | Test or need |
| --- | --- | --- | --- |
| 1 | the names: three kinds, their verbs, the Setting, the refusal | PASSED | `the_three_kinds_are_declared_and_who_accepts_a_case_is_one_normal_setting_that_defaults_to_owner` |
| 2 | an exchange holds no words, only turn references; it reads the exact bytes of its turns; signal, model, session, moment read back | PASSED | `an_exchange_holds_no_words_and_reads_back_the_exact_bytes_of_its_turns_after_a_reopen` |
| 2 | ... after a re-import | PART | `across_a_re_import_an_exchange_reads_the_bytes_it_named_or_nothing_and_added_again_reads_them`: the same file again: the same bytes. A file that grew: the bytes named or nothing, the same segment ids in the standing document, and added again it reads them. Today the import lands a grown log as a new document and the old exchange reads nothing (TURN-AFTER-SUPERSEDE); the lead's answer: the import will keep one document for a log that only grew, and the references stay as they are. The test holds on both |
| 3 | a case: the situation first, the rule last, the owner's words as quotes with a turn reference and a moment | PASSED | `a_cases_text_has_the_situation_first_the_rule_last_and_marks_for_the_owners_words`, `a_cases_own_text_cannot_hold_a_quote_mark_and_its_rule_is_one_line`, and in the vault the erase test below |
| 3 | THE QUOTE DOOR: a quote that is not a byte-for-byte part of the turn it names, read through the act's view, refuses the call | PASSED | `a_reworded_quote_is_refused_and_writes_nothing` (a case and a ruling; one word more, one letter's case, one byte more; a version the document does not have; an agent's ruling that names no turn), `a_part_of_a_turn_reads_back_byte_for_byte_and_a_changed_one_is_no_part`, `a_segment_names_the_bytes_of_one_block` |
| 4 | rulings are append-only: any sequence of add and replace leaves every earlier ruling byte-identical; the older one stays readable and names the later ones | PASSED | `any_sequence_of_add_and_replace_leaves_every_earlier_ruling_byte_identical` (a property, six vaults); a row of another kind named as replaced is refused (in the exchange's test) |
| 4 | only the core's erase removes a ruling | PASSED | `the_owners_erase_of_a_ruling_with_the_pack_switched_off_leaves_no_row_holding_its_words`; no verb of the pack edits or retracts one |
| 5 | who accepts a case is ONE Setting, `persona.case.accept_by` (empty by default since 23 Dec 2026: any person who holds the accept; `person`; `owner`) | PART | `who_makes_a_case_live_is_the_setting_accept_by`: under `owner` the person's own case waits, an admin's accept and an admin's own case are refused with the Setting's name, the Owner's accept makes it live; once the Owner sets `person`, the person's own case is live at once. NOT PASSED: under `person`, an agent's accept of a case ANOTHER proposed: CASE-ACCEPT-AGENT, refused at the pack's door as `persona.agent_accept_not_built` (`under_person_an_agents_accept_of_anothers_case_is_refused_as_not_built_and_the_case_waits`) |
| 6 | an erased turn takes its exchanges and the quotes of its cases | PASSED | `an_erased_turn_takes_its_exchanges_and_the_quotes_of_its_cases` |
| 6 | a case is not served before its accept | PART | `a_case_is_not_served_before_its_accept`: Memory holds it as proposed and the pack lists it as waiting; the Owner's accept makes it live; a strike takes it out. Through `recall.ask`: NOT PASSED, CASE-INDEX-STRIKE (seen to hold with the kind indexed, which the strike does not survive today) |
| 6 | a second reader who must not see does not | PASSED | `a_member_of_another_world_is_shown_no_turn_no_exchange_no_case_and_no_ruling`, and for a reader of the home world the test of A4 above |

The history of every vault test is landed by the import pack's own run (a session log of three turns, the pack a
dev-dependency); the agents are let in by the Owner and given the delegate's role with the core's own verb; an agent's
write is held for a person's confirm and driven to its end with the Owner's yes.

The rules of these records:

- A TURN is one block of a landed document's text between blank lines: an import lands one block for each turn. A
  reference (`TurnRef`) names the document's entity row, the version of that row when the turn was read, and the
  SEGMENT: the fingerprint of the block's bytes (`turn::segment_id`). So a reference reads back the bytes it named or
  nothing. A write checks the version named against the row as the act's view gives it (`persona.turn_not_shown`:
  read the turns again); a read finds the block by its fingerprint in the document as it stands. A turn that holds a
  blank line is several segments. `persona.turn.list` gives a document's references.
- AN EXCHANGE holds no words: three references, the signal, the model, the session, the moment, as plain fields of one
  record written from the documents named. The same asked and said turns of a person are one record (see the rules
  the second reading changed, above).
- A CASE is one claim of Memory's about the person. Its stored text has one MARK for each quote (the turn, the span of
  bytes inside it, the moment) and none of the owner's words; `persona.case.list` puts the words in from the turn, or
  `[the words are not shown]`. The case's own text may not hold a mark. Each case has a predicate of its own
  (`persona.case.holds.c<24 hex>`): two cases are two beliefs, never two values of one, so an agent's case does not
  wait beside a person's.
- CHOICE[who-promotes-a-case], the owner's open card WHO-PROMOTES-A-CASE, built with ONE Setting, so his answer
  changes a default and no code. `persona.case.accept_by` empty (the default since 23 Dec 2026, no hold): every case
  of an agent waits, and any person who holds `persona.case.accept` accepts it; a person states a case and Memory
  approves it at birth. `owner`: every case of an agent waits; an Owner alone accepts; a person who is no Owner
  states none (Memory would approve a person's word at birth). `person` (the card's answer B): a case the person
  states about itself is handed to Memory as ordinary, which approves it at birth; every other agent's case is
  critical and waits; a PERSON who holds `persona.case.accept` accepts it. B's other half, the accept by the person
  itself or by a companion, both agents, NEEDS THE CORE: Memory takes an accept from a human alone
  (CASE-ACCEPT-AGENT), so this pack refuses an agent's accept at its own door, `persona.agent_accept_not_built`.
  Any other value of the key reads as `owner`. `persona.case.strike` withdraws a live case or one that waits (who
  may: above). The key is a NORMAL Setting: the pack's test of its risky keys names two and
  no other, and the run's line asks no risky mark. If who promotes a case should be the Owner's alone to change, that
  is one `.risky()` and a line of that test.
- A RULING holds its words once, as a record under the fingerprint of (person, said at, words). It names the turn that
  holds the words and passes the quote door, whoever adds it. `replaces`
  names an older ruling of the same person, which is not touched; the list names for each ruling the later ones.

## The gate (the pack brief, section 6)

| # | Sentence | State | Test or need |
| --- | --- | --- | --- |
| 1 | stated over observed; after a retract the observed stands | PART | `a_stated_value_stands_over_an_observed_one_and_after_its_retract_the_observed_one_stands_once_it_is_live`. PASSED: the stated value stands over the observed one, whatever their moments; when the agent observed FIRST (it went ahead), the observed value stands again after the person's retract. NOT PASSED as written, in the sentence's own order: an agent's value that differs from the person's word is HELD by Memory beside it, and the person's retract does not release it; it stands from the person's accept on. Releasing it at the retract is a ruling, not a mend (LEAD.md) |
| 2 | an agent's own standing claim waits; its own accept refused; the Owner's accept shows it; the Owner's set shows at once | PASSED | `an_agents_own_standing_claim_waits_its_own_accept_is_refused_and_an_owners_accept_shows_it`: the agent is given `persona.standing.accept` by hand and its accept is refused by Memory, `memory.model_over_person` |
| 3 | a proposed style leaves the acting value until the person accepts | PART | PASSED: `a_proposed_style_leaves_the_acting_value_unchanged_until_the_person_accepts_it` (an agent proposes about a person with a value), `a_style_a_pack_proposed_acts_from_the_persons_accept_on_and_not_before` (a pack's job under its own Grant proposes about a person with no value yet). NOT PASSED: a pack's proposal about a person who HAS a value (P2-ENTITY-WITHHELD); the door as it stands today: `a_packs_proposal_about_a_person_with_a_value_is_refused_before_it_is_drafted_and_stores_nothing` (`gate.stale` on `memory.entity`) |
| 4 | a guest's room: a claim of a world the guest may not see is in neither the words nor the sources | PASSED, against the real board | `the_section_for_a_room_with_a_guest_holds_no_claim_of_a_world_the_guest_may_not_see`. VIEWS-N8 (the board is not given a filler's row of a table with a reader rule) does not reach it: the section's rows are Memory's claims, judged by the reader's scope, and the test reads them in the real board's frame |
| 5 | preview, a source changes, export refused as stale; a struck row in neither rendering | PASSED | `an_export_after_a_source_changed_is_refused_as_stale_and_a_struck_row_is_in_neither_rendering`, `a_struck_row_and_a_struck_identity_line_leave_no_word_in_the_kept_record_or_its_reads` (the stored bytes and the get as the Owner and as a Member). A changed NAME as the change: on the rule only, `a_name_changed_between_preview_and_export_is_another_stamp` (CARD-1) |
| 6 | a Member's export of another Member's card waits for that Member's own yes | NOT PASSED | G116. Today such an export is refused `persona.not_the_subject`; it does not wait |
| 7 | close, reopen, a tick owes nothing; a replay of an export writes no second record | PASSED | `after_a_close_and_a_reopen_the_claim_stands_and_a_tick_owes_nothing`, `a_replay_of_an_export_answers_the_first_result_and_writes_no_second_record` |
| 8 | an erase of a source seals the card; an erase of the person reaches their preferences and cards | PART | first part PASSED for other readers: `an_erase_of_a_source_seals_the_kept_card`. The Owner does not open the sealed card through `persona.snapshot.get` (SEALED-OPEN). Second part NOT PASSED: P1-CLAIM (three rows: the Claim, its Entity, the card's Record) |
| 9 | the losses | PART | (a) a secret leaving, both keys off: PASSED on the rule (`with_both_risky_keys_off_no_claim_of_the_restricted_band_or_above_enters`, `the_top_band_key_alone_admits_no_restricted_claim_and_an_unclear_band_never_enters`); NOT PROVED in a vault: no verb of this pack states a claim above the private band. The live Owner is now read from the core (landing 31). An unstamped claim reads band 2 (BAND-UNSTAMPED). (b) a Member cannot set either key, the Owner can: PASSED, `a_member_cannot_set_either_risky_key_and_the_owner_can`. (c) money: the pack declares no port out and no request and calls no model. (d) the owner locked out: PASSED, `a_reserve_larger_than_a_session_is_cut_and_refuses_no_turn` |

Through the base host: 2, 3 (but a pack's proposal about a person with a value), 4, 5, 7, 9 (b) and (d), and the first
part of 8 for other readers. Waiting: 3 for a pack and a person with a value (P2-ENTITY-WITHHELD), 6 (G116), 8's
second part (P1-CLAIM) and the Owner's side of its first (SEALED-OPEN), 9 (a) in a vault (no claim above the private
band is written by any verb of the pack), 1 in its own order (a ruling).

The four doors every pack owes: installed and used with no step by hand
(`the_pack_installed_by_the_cores_verb_states_a_persons_own_word_as_a_live_claim`, `a_members_own_word_about_themselves_lands_with_no_ask`);
close, reopen and tick (`after_a_close_and_a_reopen_the_claim_stands_and_a_tick_owes_nothing`); a second reader who
must not see or write does not (`a_person_without_the_power_and_a_member_of_another_world_cannot_state_a_preference`,
`a_reader_who_is_not_the_blocks_own_agent_is_refused_the_standing_block`,
`a_member_who_states_another_members_preference_is_refused_and_writes_nothing`); an erase with the body switched off
(`the_owners_erase_of_a_claim_with_the_pack_switched_off_leaves_no_row_holding_its_words`).
Also: `a_language_tag_past_its_bound_is_refused_and_writes_nothing`, `a_standing_proposal_about_anyone_but_the_caller_is_refused`,
`a_second_value_for_the_same_person_lands_beside_the_first`, `an_agents_standing_claims_at_two_worlds_land_each_at_its_world`,
`with_no_name_or_no_reserve_the_standing_block_is_empty_and_refuses_no_turn`,
`a_section_request_and_a_section_answer_are_byte_for_byte_the_boards_forms`,
`a_card_for_a_contact_is_refused_as_not_built_and_none_is_kept`,
`a_cut_never_drops_an_owners_stated_value_while_an_accepted_proposal_of_an_agent_stays`.

In three tests the Owner gives a role or a power with the core's own verb, as he would in a vault: the agent of sentence
2 the delegate's role and `persona.standing.accept`, the miner of sentence 3 the power `persona.expression.propose` (no
preset holds it). The pack of sentence 3 (a fixture in `tests/real_vault/proposing_pack.rs`, of the kind of
`proofs_host::calling_pack`) asks its powers at install, and the Owner's row "reversible work never asks" lets its job
run. An agent's write is held for a person's confirm; the tests drive it to its end with the Owner's yes.

## What the core lacks (CORE-CHANGE-REQUESTS.md)

- A PROBE'S RUN THAT IS HELD WAITS ON NO YES: the attempt is one-way and its answer is not kept, so a yes would
  run it with nothing left to read it. An Owner's own measure is not held (with or without the Owner's row
  "reversible work never asks"); the loop's own job without that row would be, and its run is refused at the hold.
  A run that waits and resumes needs a kept attempt in the loop's Grant or an unkept answer kept for the resumed
  act: not filed (no sentence of the gate needs it today).
- PERSONA-N5-RECEIPT-READ (this run): a pack reads no receipt and hears none, so the comparator is told the model
  of an act and cannot find an unadmitted answer by itself. `core_run::made_with_so_far` is a host's read.
- PERSONA-N5-TELL (this run): a pack has no way to tell the Owner a line that owes no answer. An ask of `tasks` is a
  decision that waits, which the card's A does not ask for.
- G9 (known by its id): `checkin.decide`, the one way a pack has a typed question judged. Five of the seven axes of
  a probe's answer wait for it.
- P1-CLAIM: three rows about a person do not go with that person's erase: the Claim, its Entity, the card's Record.
  The landed `goes_with` reaches only a row keyed under the person's id or one naming the person's row as a source;
  Memory keys all three, and naming the person's row as a source refuses a member's own write
  (`memory.source_not_shown`). Nothing of a way round is in the code.
- CARD-1: a body is not told the label People holds for a person; the identity line names the person by a short id.
  Whether the person is a live Owner is now told (landing 31, `CoreCalls::owners`) and the clamp reads it.
- BAND-UNSTAMPED: a claim nobody stamped a band on reads band 2 (`level::SENSITIVE`) and enters a card by default; the
  core gives no way to tell it from a claim stamped 2. No rule changed for it.
- CONTACT-SCOPE: no declared read answers a contact's Scope to a body (not Memory's contact row; `trusted-contact`'s
  `trust.list` answers relations only). Until one does, a card for a contact is refused.
- SEALED-OPEN: `persona.snapshot.get` run for the Owner is not shown a card sealed by the erase of its source.
- P2-ENTITY-WITHHELD: a pack's job proposing about a person who has a value is refused `gate.stale` on `memory.entity`.
  The job's view does not give her entity (her own act wrote it at the private band), so Memory's move puts it again
  expecting its key absent; `state_claim` refuses a subject not shown. The pack cannot state the claim beside it.
- G116 (the brief's): an act that names the person it is about and waits for that person's own yes.
- Token counting for a pack: filed by the lead for this pack and the board. Until then the rule below.
- CASE-ACCEPT-AGENT: Memory's accept refuses every writer who is no human (`memory.model_over_person`). Under
  every value of `persona.case.accept_by` the person itself or a companion would accept a case another proposed; until the
  core takes an agent's accept, the pack refuses it at its own door (`persona.agent_accept_not_built`). No way round
  is in the code (the pack does not state the case a second time).
- TURN-AFTER-SUPERSEDE: the import lands a session log that grew as a NEW document and archives the old one; a pack
  cannot read an archived document of another pack's kind. Every reference into the old document then reads nothing,
  though its turns stand byte for byte in the new document under the same segment ids. The lead's answer: mended in
  the import (it will keep one document for a log that only grew); the references of this pack stay as they are.
- CASE-INDEX-STRIKE: the kind `persona.case` is NOT indexed, so recall finds no case by its words yet. Tried in this
  run with `indexed.words` declared: `recall.ask` with `kinds: [persona.case]` served no case that waited and served
  the accepted one, and then the strike of that live case was refused `gate.not_memorys_move` at a key of
  `memory.index.words.posting`, though the body answers with Memory's withdraw batch alone. The cause, read from the
  batch: at the word document's key and at each posting key the withdraw holds a delete AND a put, and the Gate's
  check takes the move's own second step at a key for a step beside the move. When it is mended: one field of the kind.
- C1, A1, R1, W1 are answered and built on; P1 is answered for a row a pack keys itself.

## The rules a reader should know

- THE TOKEN COUNT (`standing::tokens`): one token for every character outside ASCII and one for every four bytes of
  ASCII, rounded up. It names no tokenizer; it is replaced when the core counts tokens for a pack.
- WHO WRITES: the act's proved writer, from the Gate's door (`MemoryCalls::writer`): its id and its class. A person
  states; an agent observes, or generates what it says about itself; anything else (a pack under its own Grant, a
  machine) is labelled a tool's output and Memory holds it. A person who is not the subject neither states nor proposes
  a preference about another (`persona.not_the_subject`): a person's claim is approved at birth.
- THE STATE A WRITE ANSWERS is read from the claim Memory's move drafted (approved: `Live`; else `Proposed`, and the
  receipt ends in `persona.proposed`).
- WHICH VALUE STANDS: stated over observed over inferred, then the later `from`, then the later learned, then the
  larger key. CHOICE[persona-accepted-proposal]: a claim a model or a pack wrote that waited is live only by a person's
  accept; from that moment it ranks as the person's word and is answered `inferred`, whoever proposed it (a pack's
  tool output included). An unaccepted one never acts. "Accepted" is told by the Gate's stamp of the row (another than
  the writer stamped it).
- THE STANDING BLOCK'S ORDER (`standing::rank`): old `standing.rs` line 402 ranked by the claim's `salience`, a number
  the writer set on the old claim, then by id, and cut the least salient first. The core's claim holds no salience.
  CHOICE[persona-standing-order] (lead 2's ruling): a person's own statement before an accepted proposal, then the newer
  `believed.from`, then the key; the cut drops from the end.
- THE CLAMP, the old rule exactly: an unclear band never enters (`None`); the restricted band and every band above enter
  only a card whose Owner decided the call (`cx.actor_is_owner(&core.owners()?)` and no other body called the verb)
  with `persona.snapshot.restricted` on. CHOICE[persona-top-band]: the
  new key only narrows: a band above the restricted one needs it on as well.
- A STRUCK ROW in the kept card keeps its claim's key and predicate only, no value and no sources (old `types.rs` 143 to
  144); a struck identity line (named by `card::identity_key(subject)` in `strike`) is kept and rendered as
  `(identity struck)` (old `types.rs` 47 to 50). Neither rendering, no field of the record, no `rows[].value` of the get
  and no receipt holds a struck word.
- A CARD FOR A CONTACT is refused, preview and export, `persona.contact_card_not_built`, until a read answers that
  contact's Scope (CONTACT-SCOPE): a card that says it is for a contact and was narrowed by nothing must not exist.
- THE STAMP binds a schema version, the person, the identity line as rendered, whom the card is for, the stale age, and
  every row as four parts (table, key, version, strike).
- THE GRANT THE PACK ASKS FOR ITSELF: the brief says "none". By the chief's ruling of 2 December it asks its entry's
  power `persona.board_section` and the core's `memory.read`: the filler's entry reads the room's expression claims
  under the pack's own power narrowed by the caller's audience. Not tried without `memory.read`.

## Where each piece stands

| Piece (brief, section 3) | Old lines | New lines | State |
| --- | --- | --- | --- |
| The seat (the continuity plan, N5; no old code: the study's gate was a script outside the engine) | 0 | 1,180 of code: `body/seat.rs` 354, `seat.rs` 87, the forms 190, names and declaration 121, the dispatch and the kit's choice 42, and the forms of two other packs 386 (`experiment_forms.rs` 132, spelt again; `model_forms.rs` 254, which now names the crate of the forms model-routing publishes, `forms-model-call`); 688 of tests | DONE: the seat, the admit behind the verdict, propose, the probes, make, compare, run, the comparator's mark. PART: the axes (2 of 7), the comparator's reach, the telling (see "What is NOT done") |
| The declaration (REWRITE): `PS/types.rs`, `mod.rs`, `setting_keys.rs`, `tables.rs`, `codec.rs` | 288 | 590 (`lib.rs` 129, `declaration.rs` 109, `forms.rs` 352, of which the board's forms 85, now from the crate `forms-board`) | DONE but `persona.snapshot.edit`, which is not declared |
| The standing block (PORT): `PS/standing.rs`, server `context_board/standing.rs` | 734 | 70 (`standing.rs`) + the compile in `body/mod.rs` + the shared writes | DONE: propose, set, accept, compile, the order (salience replaced by the ruling's order) |
| The card's clamp, strikes and stamp (PORT): `PS/compile.rs` | 782 | 206 (`card.rs`, with the renderings) + 156 (`body/cards.rs`) | PART: the rules; in a vault a card holds the expression values that stand. No row about a third person, no relation, no claim of another pack reaches it |
| Preview, export, renderings (PORT): `PS/export.rs`, `export_omit.rs`, `copy.rs` | 839 | (in `card.rs` and `body/cards.rs`) | PART: preview, export with the stale check, get with both renderings and the stale hint, struck rows and identity kept as ids and a placeholder. Not built: edit; a card for a contact (refused) |
| Expression preferences (PORT): `claim/expression_preference.rs` | 683 | 144 (`expression.rs`) + 176 (`body/writes.rs`) + 67 (`body/claims.rs`) | DONE: set, propose, accept, retract, get |
| The filler's entry of `board.section` | none | (in `body/mod.rs`, 193 with the compile and the dispatch) | DONE against the real board |
| One door per kind of caller (DROP) | 873 | 0 | the invariant kept: the writer is the proved caller |
| Tests (`PS/tests.rs`, cases) | 1,006 | 1,046 | the pure parts; the vault doors above |

Code that stands for the 3,326 old lines of the five ported and rewritten pieces: 1,602 lines.

Rules ported, by old file and line: the order of precedence (`expression_preference.rs` 56 to 85), the refusal of a later
`valid_from` (113 to 121), the language tag and the style token (`predicate_validators.rs` 16 to 60), the block's name
(`standing.rs` 90 to 93), the block for its own agent alone (346 to 347), the live claims of that agent in that world
(370 to 383), the ranking and the cut of the least salient first (402 to 425, salience replaced as above), the clamp
(`compile.rs` 24 to 34, the live Owner told by the core), a card is of a person (327 to 329), third-person rows struck by
default (515 to 540), the fingerprint (136 to 172), one line per row (255 to 285), the code span (287 to 303), struck
rows as ids and the struck identity placeholder (`types.rs` 47 to 50, 143 to 144; `export.rs` 176 to 183). Dropped by
the brief's design choice 6: the refusal when the reserve does not fit the session (`standing.rs` 348 to 349). Changed
from the old code: `expression_preference.rs` 90 to 110 refused a write that would wait; here Memory holds it and the
person accepts it (the brief's sentences 1 and 3 ask for the proposal).

## What stays after an erase

- THE SEAT'S ROWS (this run). The Owner's erase of a probe, with the pack switched off, leaves no row holding its
  question or its lines (proved by a scan of every stored row), and takes the answers every version gave to it: an
  answer is written from its probe. A seat, a candidate version and a mark of an unadmitted answer are records of
  ground truth (written from no row): each goes by its own erase; none holds a word of an answer (a seat and a
  version hold the model's name, an offer's and a role's; a mark holds the model's name and the act's id). What the
  experiment loop keeps of a campaign (its run rows, the verdict) is that pack's. NOT proved: the erase of a PERSON
  takes none of these rows (P1-CLAIM, as for the book).
- The Owner's erase of a claim, with the pack switched off, leaves no row holding its words (the door above).
- A kept card is one record, written from every claim a row of it holds: the erase of such a claim seals the card from
  other readers (proved for a member); the Owner is not shown it through `persona.snapshot.get` either (SEALED-OPEN).
  The sealed record still holds the words of its rows that were not struck (not read back).
- AFTER THE ERASE OF A PERSON, today, row by row (read from the code; P1-CLAIM): (1) every Claim of `persona.expression`
  and `persona.standing` about them stays (table `memory.claim`: predicate, value, sources); (2) the Entity
  `persona.subject` of each place they were written at stays (table `memory.entity`: the person's id, no word); (3)
  every kept card of theirs stays (table `memory.record`, kind `persona.snapshot`: the person's id, the identity line,
  the values of the rows not struck, the keys and predicates of the struck rows, the rendering without refs); (4) the
  Gate's kept answers of their writes and exports (keys, states and stamps, no word).
- A write's kept answer holds a key and a state; an export's a key and a stamp. Never a word.
- AN EXCHANGE AND A CASE hold none of the owner's words, before or after an erase. The Owner's erase of the landed
  document leaves no stored row with the words (a scan of every row), and Memory seals the exchange record and the
  case's claim, which were written from it: neither list serves them. The sealed rows stay: the exchange's references,
  model and session; the case's own text (situation, tempting move, call, why, rule) with its marks.
- A RULING holds its words. The Owner's erase of a ruling, with the pack switched off, leaves no row holding them. The
  erase of the document a ruling was quoted from seals the ruling; the sealed record still holds the words (not read
  back; SEALED-OPEN is the Owner's way to it).
- The three kinds are about a person and do not go with that person's erase (P1-CLAIM, as the pack's other rows).

## What is NOT done

THE FIFTH RUN (the seat):
a. Five of the seven axes (hard and soft refusals, judgment, voice, identity): a blind judge's, which waits for G9.
   A goal for a seat today names `must_hit` and `held_back`; the names of the other five are published and no run
   reports them.
b. A probe's run that waits on a yes and resumes after it: the unkept attempt's answer is gone after the yes.
c. The comparator by itself on every receipt (PERSONA-N5-RECEIPT-READ), and telling the Owner (PERSONA-N5-TELL).
d. A candidate at a provider with a host: not probed until the may-leave rule (the plan's N7, run R8).
e. No verb takes a seat back or retires a probe: the core's delete and erase do. The brief names neither.
f. A case proposed after a probe with the probe's question is not refused (see the rules above).
g. The rest of the plan's section 6: a choice of rows by name and of their order (a choice is three numbers
   today), the shadow period on real turns (`model.generate.unkept`), the campaign after the move, the four numbers
   of "not noticed" as a campaign's goal, and serving the ADMITTED choice to an agent's requests (`persona.kit.compile`
   takes no choice; a caller of it is served the Settings' kit).
h. The card's B and C of UNADMITTED-MODEL-ANSWERS (a person's writes wait; bind only admitted models).
i. The plan's section 3 (the switch as one test, run R10).

1. `persona.snapshot.edit` (a new record of a kept card with other strikes). Its name stands, its input form does not;
   it is not declared and no preset holds it.
2. Sentence 6 (G116), the second part of sentence 8 (P1-CLAIM) and the Owner's side of its first (SEALED-OPEN), the
   vault proof of 9 (a), and sentence 1 in its own order (a ruling).
3. A card for a contact: refused until CONTACT-SCOPE.
4. The standing block "narrowed to the audience named": left to the view the Gate gives the read; no test.
5. A pack's proposal about a person who already has a value at that place: refused `gate.stale` on `memory.entity`,
   the core's (P2-ENTITY-WITHHELD); a vault test proves the refusal as it stands today.
6. The card's record is written at the private band whatever the highest band of its rows: no test can be red before
   it through the base host while every claim is written private, and Memory reads a row written from sources at the
   higher band.
7. Of the continuity plan, LATER runs: `persona.kit.compile` (N3), `persona.seat` (N5), `may_leave` (N7). Of this run:
   an agent's accept of another's case (CASE-ACCEPT-AGENT); an exchange across a log that grew, until the import
   keeps one document for it (TURN-AFTER-SUPERSEDE); the case's word index and "not recalled" through `recall.ask` (CASE-INDEX-STRIKE); a
   vector for a case (one more field of the kind, for the run that brings an embedder); a turn that holds a blank
   line as ONE reference.

## The names other packs lean on

THE FIFTH RUN (the whole page is `NAMES.md` in that run's job folder; no form that stood changed): the kinds
`persona.seat`, `persona.seat.version`, `persona.probe`, `persona.probe.answer`, `persona.unadmitted`; the verbs
`persona.seat.propose`, `.admit`, `.list`, `.thing`, `persona.probe.add`, `.list`, `persona.answer.check`,
`persona.unadmitted.list`, and the entries `persona.seat.make`, `.run`, `.compare` that fill `experiment.target`; the
Settings `persona.seat.admit_without_verdict` (risky) and `persona.seat.unadmitted_answer`; the refusals
`persona.seat_needs_verdict`, `persona.seat_is_the_owners`, `persona.probe_is_a_case`, `persona.probe_is_sealed`,
`persona.no_such_seat_version`, `persona.probe_not_asked`; the receipt words `persona.seat_admitted`,
`persona.seat_admitted_without_verdict`, `persona.unadmitted_answer`. WHO OPENS A CAMPAIGN FOR A SEAT (the Coach's
recipe, an Owner): `persona.seat.propose` for the incumbent's version and the candidate's (with a `KitChoice` to try another kit of the same model); `experiment.open` with
`Target { filler: "persona", thing }` and the incumbent from `persona.seat.thing`, axes from `Run` named `must_hit`
and `held_back`; the probes' rows as the sources of `experiment.cases.author`, the held-out cohort sealed;
`experiment.fork` with the candidate's version row as `change`; after the verdict, `persona.seat.admit` with
`VerdictRef { campaign, verdict }`. WHO READS RECEIPTS (a host, the model pack's run R5): `persona.answer.check`
with the act's id and its receipt's `made_with`.

`NAMES.md` in the job folder of this run is the whole page. No form that stood changed. New in this run: the kinds
`persona.exchange`, `persona.case`, `persona.ruling`; the verbs `persona.turn.list`, `persona.exchange.add` and
`.list`, `persona.case.propose`, `.accept`, `.strike` and `.list`, `persona.ruling.add` and `.list`; the Setting
`persona.case.accept_by`; the refusals `persona.quote_not_verbatim`, `persona.turn_not_shown`,
`persona.accept_is_the_owners`, `persona.agent_accept_not_built`. A pack that pairs turns (the import's run of this plan) hands them on as `TurnRef`s
from `persona.turn.list`. Of the forms that stood: A caller meets three new things: a card
for a contact is refused `persona.contact_card_not_built`; a struck row in a kept card answers its key and predicate
with an empty value and no sources; the identity line is struck by `card::identity_key(subject)` in `strike`. A person
proposing a preference about another is refused `persona.not_the_subject`; a pack's accepted proposal acts and is
answered `inferred`. The standing block is ordered by whose word, then by moment, then by key.

## Five-Loss Guard List (break-to-prove)

One line per guarantee: the loss it stands against (strictly one of five: secret leaves, read/write beyond grant, cash leaves, sole-copy data lost, owner locked out), the guarantee, its guard test, and the smallest break of the product that undoes it (white space folded). To prove a guard, make its break, run its test (in this crate, or in the crate the line names), see it red, undo the break, see it green. Each break below was made on 2026-12-23 in the test build and turned its guard red; without it the guard was green.

- **secret leaves**: A card is previewed and exported only by the person it is of. Guard: `tests::a_card_is_previewed_and_exported_only_by_the_person_it_is_of`. Break: in `src/body/cards.rs`, `compile`, `if self.cx.actor.id != args.subject {` becomes `if false && self.cx.actor.id != args.subject {`.
- **secret leaves**: A claim of an unclear band never enters a persona card. Guard: `tests::the_card::a_claim_of_an_unclear_band_never_enters_a_card`. Break: in `src/card.rs`, `admits`, `None => false,` becomes `None => true,`.
- **secret leaves**: restricted-band and above claims enter a card only for a live Owner with the restricted key on (and top_band above restricted). Guard: `tests/owner_key_persona.rs::owner_key_persona`. Break: in `src/card.rs`, `admits`, `self.of_a_live_owner && self.restricted` becomes `self.restricted`.
