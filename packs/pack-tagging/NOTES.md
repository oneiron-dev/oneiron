# pack-tagging: notes (a first build, then four mend runs after second readings)

Three numbers, on the builders' machine, after the fourth mend run (one run each, with other builders at work):
`cargo check -p pack-tagging` after a one-line edit 1.1 s (earlier runs measured 0.36 to 0.87 s);
the pack's tests 8.1 s, build 1.3 s and run 6.8 s (46 tests: 10 in the crate, 36 through the base host, which now
installs the real serving pack and its catalogue in every vault); 3,752 lines of Rust, 1,955 of code and
1,797 of tests (the fourth mend run added 22 of code and took 11 away; in the tests 343 and 195).

The pack `tag` keeps what a tagger model observed in a turn of talk as the ONE current observation of that turn,
with the identity of what made it. Design: the pack design "Pack tagging", chapters 1 to 3; brief: `tagging`.

## The gate as of the fourth mend run: every line against the REAL pack `model-routing`

The tests' vault holds the real serving pack with its catalogue put through its own verbs; only the OUTSIDE
tagger is a stand-in, a filler of that pack's port `model.slot` (`tests/tagging/standins.rs`, module `tagger`).

| # | result | what is proved, and what is not |
|---|---|---|
| 1 | PASSED | one observation by `tag.turn`, its envelope, `tag.read`, a second `tag.turn` leaves one row; the envelope's model is the catalogue's model id as the serving pack answers it |
| 2 | NOT PASSED: G10, TAG-N10 | proved under the Owner's row "reversible work never asks": armed by the commit of the entry that hears, observed after a tick with no ask, off arms nothing, on arms through `tag.remark`. Under the default asking policy the firing waits for the Owner at `model.tag` (G10) and, after his yes, `model.tag` ends `gate.nested_act_held` and nothing is saved (TAG-N10; pinned by `with_no_row_of_the_owners_...`) |
| 3 | PASSED | close, reopen, tick: paid once, counted at the outside tagger; paid twice, one row |
| 4 | PASSED | stale after an edit until the next pay; a second reading after `tag.again_after` later turns; and, new, an edit or a second reading met while `tag.on` was off is read after it is on again |
| 5 | PASSED | a reader who may not read the turn or the talk the tagger was shown gets nothing |
| 6 | PASSED, under both policies | no reading waits: the observation goes in the erase's own commit. A reading waits for the Owner (default policy): after the erase of the turn and its message NO stored row holds the words (the Gate's row of the held call went too), the ask is withdrawn, the firing ends done with no row, the tagger is never called |
| 7 | PASSED | no tagger: `tag.no_tagger_here`, the turn stays armed and is tried later; a span outside the text or a label over the bound: `tag.output_refused` by hand, `tag.reading_refused` for the job (TAG-N9). NOT in the sentence and open: once a tagger serves, the SAME act's next try is still answered `model.no_offer` (TAG-N2, pinned in the test) |
| 8 | NOT PASSED: MW-1 | the data half PASSED (a batch that names a claim, an entity or an edge is refused; the erase half is sentence 6). The money half, tried: with the tag slot bound to an offer paid by use alone the firing ends `tag.no_tagger_here` (`model.no_offer`), no request leaves, nothing is saved, the turn stays armed (`with_the_tag_slot_bound_to_an_offer_paid_by_use_...`). No hold is asked, so none is refused: the serving pack passes an offer paid by use over until a paid request can be answered inside its act (its word `model.paid_not_carried`, read in its code) |

## The gate, sentence by sentence, as the third mend run wrote it (against a stand-in of the serving pack; kept for its detail, the table above holds)

| # | Sentence (short) | Result | Test |
| --- | --- | --- | --- |
| 1 | `tag.turn` writes one observation whose envelope names the input's hash, the model and the label map; `tag.read` returns it; a second `tag.turn` leaves one row | PASSED | `tag_turn_on_one_turn_writes_one_observation_...` |
| 2 | a turn in a place that is on is armed in the commit that follows the write and observed after a tick, with no ask; off: nothing is armed; switching on arms through `tag.remark` | PASSED WITH THE OWNER'S ROW "reversible work never asks" written at set-up; without that row NOT PASSED: need G10 (the firing waits for the Owner at its call of `model.tag`). "Armed in the commit that follows the write" is proved as the lead ruled it: the commit of the entry that hears, at the first tick after the write. The write's own commit arms nothing; after ONE tick the turn is armed and not yet read; every commit of the pack in that tick is `tag.mark`. After the switch-on the turn is armed at the next run of `tag.remark`, one cadence later (request TAG-N3). `tag.on` is read at the vault, not at a project (request TAG-N4) | `a_turn_written_in_a_place_that_is_on_is_armed_by_the_commit_of_the_entry_that_hears_at_the_first_tick_after_the_write_with_no_other_commit_of_the_pack_between_...` |
| 3 | close, reopen, tick: a turn armed before the close is paid once; a turn paid twice has one row | PASSED (the tagger's calls are counted at the stand-in, before and after the reopen) | `after_a_close_a_reopen_and_a_tick_...` |
| 4 | edit the turn: stale until the next pay; after `tag.again_after` later turns it is armed once more; the first reading did not wait | PASSED, and this is what it proves under the way round of request TAG-N7: (a) a turn that was READ and is then edited is stale at once, is armed by the entry that hears, and is current after the next pay; two later turns arm it once more for a second reading. (b) A turn that still WAITS when it is edited (or when its later turns arrive) is NOT armed again: its row is written again, and the firing already on its way reads the turn as it is then (`a_turn_edited_while_it_still_waits_for_its_reading_is_read_from_its_new_text_and_nothing_stays_armed`). (c) Where that firing was HELD for a person and runs again after the edit, it is refused at `model.tag` (its request changed), nothing of the earlier text is saved, the firing leaves its row as refused, and the turn is read at the next run of `tag.remark` (`a_turn_edited_while_its_reading_waits_is_observed_only_from_text_the_tagger_was_sent`). (d) Where the reading of the new text is refused for good (an answer that breaks the form), the same (`an_edited_turn_whose_new_reading_is_refused_reads_stale_and_not_nothing_until_the_days_tag_remark_and_then_current`). BETWEEN AN EDIT AND THE NEXT PAY `tag.read` ANSWERS THE OBSERVATION OF THE EARLIER TEXT AS STALE, in all four, never nothing: no firing that ends takes it out of the reads. The next pay is at once in (a) and (b), and at the next run of `tag.remark` in (c) and (d), a day at most | `edit_the_turn_and_tag_read_answers_stale_...` and the two named |
| 5 | a reader who may not read the turn, or the earlier talk the tagger was shown, gets nothing from `tag.read` and `tag.status` | PASSED, with its control: the second reader sees in `tag.status` exactly the two armed turns of his own place, and `tag.read` answers him exactly the observation of the turn that follows nothing; of the turns he may not read, and of the observation made from talk he may not read, he gets nothing. One reading stated: a turn that is only armed was shown no talk yet, so a reader of that turn sees it in `tag.status` | `a_reader_who_may_not_read_the_turn_...` |
| 6 | erase the turn or an earlier turn the tagger was shown: the observation is gone in the erase's own commit; a job that fires for a gone turn ends with no row | PASSED WHERE NO READING WAITS FOR A PERSON (the Owner's row of sentence 2): the body is switched off, one tick applies the confirmed erase, and no observation stands after it, current or replaced, of the erased turn or of the turn that was shown it; the one row of the pack left is `tag.current` of that later turn, a key whose record is gone. The last clause, on receipts: the core drops an arming with the row it is about, so no firing runs for a turn erased before its firing; a firing that already waited for the Owner runs after his yes for a turn that is gone and ends done, with no row written and none removed. NOT PASSED under the default asking policy while a reading waits: request TAG-N8 (the Gate's row of the held call of `model.tag` keeps the request with the turn's words past the erase, and the call is run after the yes). The test ASSERTS both as the core stands (after the erase of the turn and its message a scan of every stored row finds the words outside Memory's and the pack's tables only; after the yes the tagger's calls count 1): the day the core is mended it fails and is rewritten as the sentence | `erase_the_turn_or_an_earlier_turn_...` |
| 7 | no tagger here: the turn stays armed with a later due time, the firing ends in `tag.no_tagger_here`; a span outside the text or a label over the bound ends in `tag.output_refused`, nothing saved | PASSED for a person's `tag.turn` (the refusal ends in `tag.output_refused` and names `BadOffsets`, or `BadLabel` and `tag.label.max_bytes = 64`; a label of 64 bytes is saved). The JOB's firing for the same answer ends DONE in `tag.reading_refused` and leaves its row as refused for the next sweep, since every later try of it would be handed the same answer (TAG-N2); one word cannot end both a done act and a refused one (request TAG-N9), so the firing's word is not `tag.output_refused` | `with_no_tagger_on_this_machine_...` |
| 8a | a paid tag offer whose hold is refused inside `model.tag`: no observation, nothing spent, the turn stays armed | NOT PASSED: MW-1 (the pack `model` serves no paid offer until the core answers a paid request inside the act), and that pack is not in this tree. Proved against the stand-in that refuses with `model.unpaid`: no observation, the turn stays armed, the firing ends in `tag.tagger_refused` | `with_a_tag_offer_whose_hold_is_refused_inside_model_tag_...` |
| 8b | a batch of this pack that names a claim, an entity or an edge is refused by the Gate; it deletes only its own rows | PASSED (the Gate's word for each of the three is `gate.not_your_table`) | `a_batch_of_this_pack_that_names_a_claim_an_entity_or_an_edge_...` |

The four every pack owes: installed and used with no step by hand but the Owner's one row of sentence 2 (test 2);
close, reopen and tick (test 3); a second reader, in the same place without the power and in another place with it
(test 5); an erase with the body switched off, proved by a scan of every stored row (test 6).

Also proved, in `tests/tagging/gate.rs`: a reading under the default asking policy
(`with_no_row_of_the_owners_a_reading_waits_for_his_yes_at_model_tag_and_is_then_saved_once`); a turn edited while
its reading waits (`a_turn_edited_while_its_reading_waits_is_observed_only_from_text_the_tagger_was_sent`); an
archived turn (`a_turn_the_owner_archived_owes_nothing_...`); the old readable rule
(`an_observation_is_not_answered_once_a_message_it_was_read_from_is_deleted`); a pack that hears `tag.observation`
is told of it and reads it through `tag.read` with the heard key (`another_pack_that_hears_tag_observation_...`,
with the stand-in pack `listener`); held tags of an import, landed while the turn is owed
(`held_tags_of_an_import_land_through_the_same_checks_with_no_tagger_call`); a changed tagger
(`tag_remark_arms_a_turn_whose_observation_was_made_by_another_tagger_...`).

The rules a second reading asked for, in `tests/tagging/rules.rs` (each failed before its mend):
- `tag_remark_changes_nothing_of_a_turn_whose_firing_waits_for_a_person_and_after_his_yes_the_turn_is_paid_once`
- `tag_remark_counts_a_turn_that_waits_and_passes_over_a_turn_with_nothing_to_read_until_it_is_written_again`
- `a_firing_whose_answer_is_refused_ends_done_and_asks_no_more_and_the_next_tag_remark_arms_the_turn_as_a_new_act_that_is_observed_once`
- `while_a_firing_waits_for_a_person_tag_turn_by_hand_marks_its_row_and_an_edit_arms_no_second_firing_and_the_new_text_is_observed_once`
- `while_a_firing_waits_for_a_person_held_tags_land_once_and_mark_its_row_and_the_firing_ends_by_the_row_and_leaves_them`
- `tag_forget_while_a_firing_waits_marks_its_row_and_tag_remark_never_arms_the_forgotten_turn_until_it_is_written_again`
- `while_a_firing_waits_for_a_person_a_turn_found_with_no_text_keeps_its_row_marked_and_the_firing_ends_by_the_row`
- `held_tags_are_refused_for_a_turn_that_is_not_owed_a_reading_and_never_replace_a_taggers_observation`
- `held_tags_are_written_by_the_actor_the_gate_judged_and_tag_remark_does_not_count_them_as_a_reading_of_the_tagger_they_name`
- `a_later_turn_whose_observation_went_with_an_erase_of_earlier_talk_is_armed_in_the_pass_that_hears_the_erase`
- `a_second_reading_whose_answer_is_refused_stays_owed_and_the_next_tag_remark_arms_it_again_and_the_second_readings_observation_stands`
- `an_edited_turn_whose_new_reading_is_refused_reads_stale_and_not_nothing_until_the_days_tag_remark_and_then_current`
- `a_turn_armed_while_tag_on_was_on_is_not_read_once_it_is_off_and_tag_remark_arms_it_when_it_is_on_again`
- `after_the_owners_no_the_firing_ends_done_with_no_call_of_the_tagger_and_tag_remark_asks_him_no_more_until_the_turn_is_written_again`

And ten tests of the pure parts in `src/tests.rs`, four of them properties (the label bound among them).

## The rows

- `tag.observation`: a derived Record of Memory's, in Memory's record table, as the brief's section 2 says (a plain
  table of a pack is not told to a pack that hears it). Its text is the observation as JSON (fields by name, so a
  field can be added with a default); its field `turn` is the turn's key in hex. It is written from the turn, its
  messages and every turn and message the tagger was shown, at the highest level among them. A record cannot be
  replaced: a new observation is a new record of the saving act, and the one it replaces is ARCHIVED in the same
  batch (request TAG-N6 asks for a replace).
- `tag.current`: a plain row of the pack's own for each turn, WRITTEN FROM ITS TURN ALONE: the key of the current
  observation's record, nothing else. A reader of the turn can be given this key; the record keeps its own readers
  (every source). It was written from every source of the observation until the mend run: an erase of earlier talk
  then took it, Memory lets no row be made again at an erased key, and such a turn could never be tagged again.
  For a turn of the keeper's it also holds how many observations the turn has had ("The keeper's turns", below).
- `tag.armed`: a plain row of the pack's own, the row an arming of `tag.pay` is about: the reading, the moment, the
  keys of the later turns of a second reading, and a STATE (owed; tagged by hand; forgotten; nothing to read;
  reading refused). Written from its turn. While its firing is on its way or waits for a person ONLY the firing
  takes it away: every other verb marks it, and the firing ends by the mark (request TAG-N7). In the state
  "reading refused" no firing is on its way: `tag.remark` arms the row again, and a verb that ends what it is
  owed takes it away. `tag.status` lists the rows that are owed or refused.
- `tag.passed_over` (was `tag.empty`): a plain row of the pack's own, a key and a state (no text; forgotten;
  declined: the Owner said no to the firing's call of the tag slot), for a
  turn the pack's own job passes over: `tag.remark`, the arming after an erase and the arming of a second reading
  leave it. It goes when the turn is written again, when a person's `tag.turn` saves an observation, or with the
  turn.
- The brief's `CHOICE[TAG-5]` ("no table of what is owed") is NOT HELD as written: `tag.armed` is the row an arming
  is about (Schedule's arming needs one), and `tag.current` exists because a derived record cannot be replaced
  (request TAG-N6; it goes when that lands). All three tables hold keys, states and moments only.

## The keeper's turns (`memory.turn` and `memory.message`, `src/talk/keeper.rs`)

- HEARD BESIDE the older two kinds (`talk.turn`, `talk.message`), whose turns are read, sent and tagged as before.
  A build whose pack `talk` is the keeper declares neither older name, and the core takes no build in which a pack
  hears a kind of another pack of the build that nobody declares (`pack.unknown_reference`). Such a host adds
  `declaration_beside_keeper()` with `body_beside_keeper()`: the same pack without the two older names. When nothing
  writes the older kinds any more, `declaration()` drops them and this pair goes.
- A message's turn is what its stored body names (`talk::turn_of_message`), also where it says nothing. A message
  that is gone still names its turn by its key.
- WHAT AN IMPORTED TURN SAYS is the ordered parts of its messages, each with its kind (`text`, `reasoning`,
  `tool_call`, `tool_result`) and the keeper's pin (session, turn, message, place, source). The request carries both
  beside each text, so a thought is never sent as speech; what the source states of a role or a speaker is sent as
  the source's word, and whoever ran the import is named nowhere. A part with no words (an image) is not sent. A
  large value that the message holds behind a binding is read whole from the keeper's record of that part.
  `Observation.messages` of such a turn are the keys of those records: a mark points at one part.
- NUMBERED: the observations of one of these turns are numbered from 0 (`forms::observation_key`), so a pack that is
  given Memory's records and not this pack's tables finds the current one by its key: the only one that is shown.
- FROM OUTSIDE A CONVERSATION'S PLACE the core gives a pack's scan none of its turns and messages, only a row asked by
  its key; and the entry that hears and the daily run of `tag.remark` stand at the vault's own place, outside every
  one. So that run finds these turns by the pack's own rows; a turn heard while `tag.on` is off gets its row, in the
  state "reading refused" (still owed, no firing on its way); an act that cannot read what a turn says takes its
  observation for current while no reading of it is owed (the keeper writes a row once, and each new one is heard);
  and `tag.turn` is taken inside the conversation's place only, since a turn that reads empty elsewhere is not known
  to be. Tests of all this: `packs/pack-dreamer/tests/session_claims.rs`, in one vault with the real keeper.
- NOT DONE: a turn that stood before the pack was installed is in none of its rows (a pack hears nothing of what was
  committed before it), so the daily run does not find it. A call of `tag.remark` at the conversation's place does.

## The old lines each piece stands for

| Piece (the brief's section 3) | Old files | Old lines | New | New lines |
| --- | --- | --- | --- | --- |
| PORT the save of a checked answer | `tagging/save.rs` (plain half), `tagging/output.rs` | 425 | `src/check.rs`, `save` in `src/body.rs` | 150 + about 40 |
| PORT storage, read and staleness | `tagging/tags.rs`, `tagging/freshness.rs` | 1,102 | `src/forms.rs`, `read`, `is_current`, `observation`, `retire` | 292 + about 60 |
| PORT what the tagger is shown | `tagging/input.rs`, `tagging/register.rs` | 1,001 | `src/input.rs`, `src/talk.rs`, `shown` | 108 + 77 + about 20 |
| PORT tags that came with an import | `tagging/held.rs` | 296 | `turn` in `src/body.rs`, `onto_shown` in `src/check.rs` | about 20 + 35 |
| REWRITE the declaration and the reads | `tagging/tables.rs`, `mod.rs`, `verbs.rs` | 846 | `src/lib.rs`, `src/declaration.rs`, `status` | 110 + 112 + about 15 |
| REWRITE the mark and the pay | `tagging/reconciler/call.rs`, `settle.rs` | 473 | `mark`, `pay`, `ask_tagger`, `arm` | about 130 |
| REWRITE reading again when the tagger changed | `tagging/reconciler/older_sets.rs` | 98 | `remark`, `tagger_now` | about 45 |
| the tag slot's forms, spelt again | the old tagger wire types and the published forms of the pack `model` | about 350 | `src/slot.rs` | 276 |
| DROP the private outbox, the private trace, the host's worker | 11 files | 2,485 | nothing: the core's arming, Run's tries, the receipt | 0 |

## What the port kept, and what it did not carry

Kept, rule for rule and in the old order (`src/check.rs`): spans in (message, start, end) order with no shared
coordinates; a mood in range (valence -1 to 1, arousal and dominance 0 to 1, finite); each window's mood in range,
from a place to a later or equal place on character boundaries; each span in a message of the turn, nonempty,
inside the text, on character boundaries, with a label of 1 to `tag.label.max_bytes` bytes and a confidence in 0 to
1; a span carries at most one link of the three kinds; a link in the turn points back; a link out of the turn names
a turn and a message the input sent (an earlier one, or a later one of a second reading); a relation joins two
different spans. The check is of structure, never of size. An answer is read strictly: a field outside the form
refuses it. The save: a turn that already holds an observation under the same envelope is left as it is; a new one
replaces the old whole; a turn read in windows keeps the mood it held, marked carried. Freshness: current when the
envelope names the input the turn reads as now, with or without its window, or, for a reading that was shown later
turns, the turn's own text now; a turn that reads gone or empty is stale; a stale observation is answered, never
withheld. The window: at most `tag.context` turns and 16 characters for each token, nearest first, oldest cut from
the left; a turn with no text is passed over; a turn that names more than `tag.context.messages_per_turn` messages
ends the window before it, and its messages are not read.

NOT carried, each with its reason:
- The pinned stack (`OtherStack` in the old check): which tagger serves is a binding of the pack `model`; no key of
  this pack pins a stack. The envelope keeps the stack the answer named.
- The conversation register of a bulk reading (old `tagging/register.rs`: every earlier and later turn whole, up to
  10,000 on each side, with the marks of where it stops short): NOT BUILT, and not buildable before the pack `talk`
  says how the turns AFTER a turn are found (the form read today names only the turn a turn follows). A second
  reading is shown the live window and the `tag.again_after` later turns it was armed with. The key
  `tag.register.turns` is not declared, since nothing would read it.
- A message whose text lives in a document ended the old window (the fixes about document-backed messages): in the
  form this pack reads, every message's text is a document read whole through the view, so the rule has no case.
- The language of the input and the envelope's "version of the save path": not carried; the pack's version is in
  its declaration's pin.
- The surprise of a new observation beside the old one, the links to entities, merge evidence, the index from an
  entity to the turns that mention it, `tagging/save/lane.rs`: the pack `entity-resolution`'s, as the brief says.
- The receipt word `tag.stale` is set on a `tag.read` that answered at least one stale observation; `tag.saved` on
  every done act that saved one (`tag.turn`, a firing of `tag.pay`). Both are asserted on receipts.
- The old freshness also said "a retag is pending" beside "stale"; here `tag.read` says stale, and whether the turn
  waits for a reading is `tag.status` (one more call for a reader who wants both).
- The old read doors served a mention only while its own message reads; here the whole observation is withheld
  unless the turn and every message the tagger read are given to the caller (stricter).
- The old "shadow" mode (check an answer and save nothing, to try a new tagger) is not carried: no key of the brief
  names it.
- `tag.remark` reads the row of every turn its Grant shows in one run (keys and fields, no text) before it arms
  `tag.remark.turns_per_run` of them: the old sweep read 4,096 rows a pass from a kept cursor. NOT PAGED: the read of
  rows takes no key to start after, and a job keeps no cursor; named for the lead, no request filed in this run.
- `tag.remark` does not ask whether an observation is still current against the turn's text and window (the second
  reading's first light line): an observation made stale by an EDIT of earlier talk in its window stays stale until
  the turn itself, the label map or the tagger changes. Not mended: the answer needs the window of every turn read
  at every run, which waits for the paged sweep.
- Held tags, "still queued": the old code refused held tags once the worker held the marker's lease. A body cannot
  see whether a firing runs or waits, so the rule kept is: the turn's row stands and no tagger's observation does.
- Not declared, as before: `tag.pay.retry` (request TAG-N1), `tag.register.turns` (nothing reads it); `tag.on` is
  offered at the vault and a machine, not at a project (request TAG-N4). `tag.remark` declares its undo as not
  stated where the brief says one-way (a one-way job would ask at every run): the lead rules.
- The undo pairs of the brief (`tag.pay` and `tag.turn` undone by `tag.forget`, `tag.forget` by `tag.turn`) take back
  no model call, and forgotten held tags do not come back by `tag.turn`: for the lead, once a tag offer can be paid.
- `tag.pay.retry`: not declared (request TAG-N1). `tag.status` lists what is armed; why a try failed is in the
  refusal of the firing (need G15).
- After talk is erased or deleted, the turns left with no observation are armed by the entry that hears the erase,
  in the same pass (FIX 11314 of the old `tagging/tags.rs`), within `tag.remark.turns_per_run`. A pack that was
  switched off during the erase is told of it with the next change it hears.
- FIX 3859 of the old `tagging/tags.rs` (a turn one of whose MESSAGES this machine lacks is not read as a fragment:
  its tag pass waits until the row is back): NOT CARRIED. A message the act is not given is left out and the turn is
  read from the messages that are there. In the form this pack reads, a turn keeps naming a message that was
  deleted, so "it names more messages than it shows" cannot tell "not here yet" from "gone for good"; the rule needs
  the pack `talk`'s names and what the core says of a row another machine holds (need G13). FIX 10169 (a mood read
  from text the turn no longer shows stays readable, said to be stale) is carried for an edit (`tag.read` answers
  the observation as stale) and is stricter for a deleted message (the observation is withheld, see above).
- On a vault with two machines the entry that hears runs on the home machine only; another machine with a tagger
  arms its turns at its own run of `tag.remark` (the guide's mistake 17; need G13).

## What the tests found about a firing that runs again, and what the pack does about it

- A try that is taken again after a refusal is the same act: its nested call of `model.tag` is handed the answer
  kept from the first try (request TAG-N2). So a tagger answer the check refused repeats at every try.
- An act that waited for a person and runs again with ANOTHER request (the turn was edited meanwhile) is refused at
  `model.tag` by the Gate (`gate.call_id_reused`), so the tags of the earlier text are never saved under the
  fingerprint of the new text: the old rule "an answer settles against the text it tagged" holds, by the Gate.
- Arming a row again while its firing is held for a person leaves the job unable to fire for that row for good
  (request TAG-N7). So NO entry of the pack arms a turn whose row stands: the entry that hears writes the row again
  and arms nothing; `tag.remark` counts such a turn in its answer (`Marked.waiting`) and leaves it alone.
- SO A FIRING THAT IS REFUSED FOR GOOD ENDS DONE (the mend run of 2 Dec): an answer that breaks the form, an answer
  not at hand and a request the Gate refuses as changed come back at every try of the same act. The firing ends
  done in `tag.reading_refused`, saves nothing and LEAVES ITS ROW in the state "reading refused", with which
  reading it was and its later turns (the third mend run; before, it deleted the row, and a refused second
  reading was lost for good). The observation that stood before stays in the reads. The next run of `tag.remark`
  arms the row again as a NEW act, which asks the tagger again. A refusal a later try can pass
  (no tagger here, a hold refused inside `model.tag`) stays a refusal: the turn stays armed (sentences 7 and 8).
- ONLY THE FIRING TAKES THE ROW `tag.armed` AWAY WHILE ONE IS ON ITS WAY. A person's `tag.turn`, held tags, `tag.forget` and a turn found
  with no text mark the row with what they did; an edit or a second reading writes a marked row again as owed and
  arms nothing; the firing, when it runs, reads the state: owed, it reads the turn; marked, it deletes its row
  and ends. So no key is armed again under a firing that waits for a person. One door for each of the four.
- Held tags land only on a row whose state is OWED (the old refusals `NoMarker` and `WorkerOwned`, as far as the
  row tells it): not on a turn a person already tagged or forgot while its firing waits, and never over a
  tagger's observation. The row cannot tell a firing that waits for a person from one that is queued (an act that
  waits writes nothing), so held tags still land while a firing waits; that firing then ends by the mark and
  leaves them.
- The call of `model.tag` the Owner said yes to is the core's to run: the tagger is asked once by it also where
  the firing then ends by a mark (request TAG-N8 covers the erase; the cost is one call).
- A key armed again just after a firing that waited for a person ended (an edit heard in the next tick) fires: the
  new act waits for the Owner, and after his yes the text as it is now is observed
  (`a_turn_edited_while_its_reading_waits_...`). On the core before its mend of "a job armed again" that arming
  never fired (`run.no_such_work` at every tick, a day later too); the test asserted that, and turned red the
  moment the mended core was merged.
- THE CORE HAS MENDED TAG-N7 (the news page "arming again and refused work"; the core's own proof is the example
  pack `held_firing_and_refused_work`). The pack's rule is NOT loosened in this run: only the firing takes the
  row `tag.armed` away, and no entry arms a key whose row stands. It stays safe; a next run may let `tag.remark`
  and an edit arm a waiting turn again and drop the states.

## The mend run of 2 Dec: what is not done

- The arming after an erase is found from the pack's own rows `tag.current` (the rows that name a record that is
  gone), no longer by reading every turn row of the vault; it is still a scan of that table in each stretch
  that holds an erase, not a lookup by key. By key needs a row for each turn under the key of the turn it follows
  (a fourth table of the pack's own): for the lead to rule.
- `tag.remark` still reads every turn row in one call; a walk in pages by a cursor is not built.
- A person's `tag.turn` on a turn that holds a second reading and has no row still reads it as a first reading.
- The byte-for-byte comparison of the tag slot with the pack that serves it was not done in that run (the pack
  stood in no tree it merged). DONE in the third mend run: see the stand-ins below.
- After an erase of earlier talk the row `tag.current` of a later turn names a record that is gone until the turn
  is read again (in the same pass where `tag.on` is on; never where it is off). It is a key, no word of a turn.

## Stand-ins of the tests, and what they answer as

- `talk` (`tests/tagging/standins.rs`): NO PROVIDER EXISTS YET. The pack `talk` has published no names; the form
  is this pack's assumption from talk's brief, kept in ONE file, `src/talk.rs`: a turn is an entity of the kind
  `talk.turn` with the fields `follows`, `side`, `messages`; a message is an entity of the kind `talk.message`
  whose document is its text, with the field `turn`. When talk publishes its names, that file and the stand-in follow.
  A BUILD THAT HOLDS THIS PACK MUST HOLD A PACK THAT DECLARES THE KINDS `talk.turn` AND `talk.message`: the core
  refuses to open a build whose pack hears a kind nobody declares (`pack.unknown_reference`). The two names are
  constants of `src/lib.rs` (`theirs::TURN`, `theirs::MESSAGE`).
- `model`: answers `model.tag` and `model.offers` in the forms the pack `model` published (`CallAsked`,
  `CallAnswered`, `OffersAsked`, `OffersShown`), declared as that pack declares them (a write of reversible work that
  is one way; a read), and refuses with its words `model.no_offer` and `model.unpaid`. The JSON of the tag slot's
  request and answer is the old tagger wire's.
  CHECKED IN THE MEND RUN, field by field, against that pack's names file at its commit 1d3e86e4 (`src/slot.rs`
  against its parts 1, 2 and 6). Three things differed and were mended: `CallAsked` had no last field `voice`;
  `Part` had no ninth variant `ImageMask`; the pack bound the tag slot by the purpose `extraction`, where that pack
  says `tag` (bound by default to the role `extraction_encoder`; `extraction` is not the tag slot). The same:
  `Bind`, `Message`, `Role`, `ReasoningKind`, `ImageContent`, `ToolSpec`, `Finish`, `CallKind`, `OfferAble`,
  `Locality`, `PaidBy`, the heads of `CallAnswered` and `OffersShown`. `Usage` is spelt here as two arrays of three
  numbers where that pack names six fields: the same bytes. The tag slot's own JSON (`TAG-SLOT.md`) is not in that
  names file ("JSON text"): nothing to compare.
  DONE IN THE THIRD MEND RUN (`tests/tagging/slot.rs`, with `pack-model-routing` as a dev-dependency, the guide's
  mistake 15): the request of `model.tag` and of `model.offers` are the serving pack's bytes, and the serving pack
  reads them; the head this pack reads of `CallAnswered` and of `OffersShown` is the first bytes of that pack's
  answer with every field filled (among them the fields it gained last: `ServedBy.model_answered`,
  `CallAnswered.partial`, the two new variants of `Unable`). Nothing of `src/slot.rs` had to change.
  NOT DONE: the stand-in's removal (the tests still run against the stand-in `model`, not that pack's body with
  fillers of its port).

## What stays after an erase, and why

Nothing of this pack. An observation names the turn, its messages and every turn and message the tagger was shown
as its sources; the row that names the current one has the same sources; the row an arming is about names its
turn. An erase of any source takes them in the erase's own commit, with the body switched off: proved by a scan of
every stored row, over a turn that also had a REPLACED observation (an archived earlier record goes with the same
erase, because it names the same turn). No row of this pack holds a word of a turn: offsets, labels of the tagger,
confidences, fingerprints, keys and moments. A write answers a key, a state and a count.
What stays after an erase of EARLIER talk: the row `tag.current` of each later turn that was shown it (a key of a
record that is gone; it goes with its own turn). The turn is read again in the pass that hears the erase.
What stays WITHOUT an erase: every replaced observation, archived, until a source of it is erased (TAG-N6).
Not this pack's: the answer of `model.tag` that the Gate keeps for a repeat of the call holds the tagger's spans and
labels (no text) and outlives the erase (need G115, the pack `model`'s). And, measured in the mend run under the
default asking policy: while a reading waits for a person, the Gate's row of the held call (`gate.held`) holds the
request with the turn's words; an erase of the turn and of its message leaves that row, and the call is run after
the yes (request TAG-N8). After the yes no stored row holds the words.

## The names others lean on

`tag.observation` (the kind three packs hear: a Record of Memory's), `tag.read`, `tag.status`, `tag.turn`,
`tag.forget`, with their forms in `src/forms.rs` (postcard, fields and variants in the order of that file).
Changed by the mend run: `tag.turn` with held tags is refused `tag.held_not_owed` unless the turn waits for a
reading and holds no observation a tagger made; `Envelope.model` of held tags is the caller's word (who landed them
is the record's writer); `Marked` (the answer of `tag.mark` and `tag.remark`) has a last field `waiting`; receipts
end in `tag.saved` and `tag.stale`; the tag slot is bound by the purpose `tag`.
`tag.read` and `tag.status` act at the place the call's FRAME names; `tag.read` takes a turn's key or the key of an
observation as it was heard, and answers the label map and the relation map in force. The label map names NAME
labels only and ships empty, as the old default did. The hearer's exact call is in the test stand-in `listener`.

## Files of the pack

`PACK.md` (for models) and `TAG-SLOT.md`: the JSON a tagger is sent and answers, with the rules an answer must hold,
for the packs that serve the tag slot. A test pins the request's JSON.

## Marks in the code

`// NAMES[talk]` (`src/talk.rs`, `src/talk/keeper.rs`, `src/lib.rs`), `// NAMES[model-routing]` (`src/slot.rs`,
`src/lib.rs`). Files opened outside the pack's folder during the build: about 55.

## The third mend run of 2 Dec: what changed, and what is open

Changed:
- A reading refused for good stays owed (the row's state "reading refused"); `tag.remark` alone arms it again.
  Tried on the merged core first: a key whose firing ended and whose row stands IS armed again and fires.
- The Gate has TWO words for a request that changed under an act: `gate.call_id_reused` for a verb call and
  `gate.fill_changed` where a fill hands the same refusal on. Both end the firing the same way.
- `tag.pay` reads `tag.on` first: off, it ends done, reads nothing and takes its row.
- THE OWNER'S NO IS A NO. Established by a test first: the Owner's answer `Deny` to the ask of the held
  `model.tag` drops the held call in `gate.ask_denied`, and the firing runs again and is handed that word. Before
  this run the pack refused the try (`tag.tagger_refused`), the turn stayed owed and the job tried again after its
  back-off. Now the firing ends done, no tagger is called, and the turn gets the row `tag.passed_over` in the
  state "declined": `tag.remark`, a second reading and the arming after an erase leave it, until the turn is
  written again or a person calls `tag.turn` for it. A person's own `tag.turn` that is denied is refused in
  `tag.tagger_refused` and writes nothing.
- `arm` keeps the reading and the later turns of a row that stands, whoever calls it.
- The tag slot's forms are compared byte for byte with the pack that serves the slot (`tests/tagging/slot.rs`).

Open:
- TAG-N8, what a person pays for today: on the Owner's yes the Gate runs the held call of `model.tag` with the
  request it kept, also where the firing's body no longer asks it. One call of the tagger is paid for nothing
  after `tag.forget`, after held tags landed, after the turn lost its text (its earlier words are sent), and
  after a person's `tag.turn` read the same text (paid twice). The four doors in `tests/tagging/rules.rs` assert
  those counts as the core stands, each marked `TAG-N8`.
- TAG-N2, as a wait: a refused answer is asked again at the next run of `tag.remark`, a day at most. The old code
  tried again on the failure back-off, with a new call.
- The arming after an erase walks every row `tag.current` of the vault, one get of the record for each, in each
  stretch that holds an erase or a delete of a turn or a message. By key it needs a fourth table (not built).
- `tag.remark` reads every turn row in one call: no cursor, no pages (not built: it needs one more row).
- `tag.remark` judges by the label map and the tagger, not by the input: a turn made stale by an edit of EARLIER
  talk in its window stays stale until the turn, the label map or the tagger changes.
- An edit of a turn whose reading was refused is read at the next sweep, not at once: nothing but `tag.remark`
  arms a refused row.

## The fourth mend run of 2 Dec: what changed, and what is open

Changed:
- The pack's Grant asks `model.bind`, `model.attempt.free` and `model.attempt.paid` beside `model.tag`: the serving
  pack calls them inside `model.tag`, and a nested verb needs the first caller's power too. Against the real pack
  every reading ended `grant.missing_power` without them.
- A firing that runs while `tag.on` is off leaves its row to the sweep (the state `ReadingRefused`, which now
  means "the firing ended with no reading": refused for good, or the key was off) instead of deleting it; and
  the sweep counts an observation as current only when it is of the text the turn reads as now. So an edited turn
  and a second reading met while the key was off are read after it is on again. `tag.status` lists such a turn.
- Sentence 6 passes under the default asking policy: the core ends a held call when a row its request was read
  from is erased, and takes the request it kept (TAG-N8, closed for the erase).

Open:
- TAG-N10 (new): under the default asking policy, after the Owner's yes `model.tag` ends `gate.nested_act_held`,
  because the attempt its body makes is held for an ask of its own and the Gate keeps no wait two deep. No
  reading can be paid after a yes. Seven tests that paid after a yes against the stand-in are turned to this
  and marked; what they proved beyond it has NO proof now: that a turn edited while its reading waits is observed
  by the sweep's new act from the text as it is; that after `tag.turn` by hand and an edit the new text is
  observed once; that `tag.remark` leaves a waiting turn to be paid once.
- The four doors of TAG-N7 (a person's `tag.turn`, held tags, `tag.forget`, a turn found with no text, while a
  firing waits): the Owner's yes pays for nothing there today, but for the reason above. Whether the Gate would
  run the held call of a reading that a verb of this pack ended cannot be seen until TAG-N10 is mended. A firing
  that waits is run again only when its held call ends, so it cannot end refused before the yes; what would end
  the held call is a call of a verb bound to the row `tag.armed`, as a port's fill can be bound to a row.
- TAG-N2, now with the real pack: after `model.no_offer` the same act's later tries are handed the binding the
  serving pack kept for the act. A turn that met no tagger is read by a new act only (a person's `tag.turn`, the
  turn written again); `tag.remark` counts it as waiting. Not mended in this run.
- `model.not_confirmed`: no second request leaves (the serving pack answers the same act's later tries with the
  same word and sends nothing; `tag.remark` arms no new act; `tag.status` lists the turn; one test). NOT DONE: the
  firing does not END with a state of its own for it; it is tried again by the back-off, 300 s apart at most,
  and refused each time. `model.answer_kept` was not met: the pack makes no call off the record.
- As before: the walk after an erase, the cursor of `tag.remark`, the LOW lines of the fourth reading.
