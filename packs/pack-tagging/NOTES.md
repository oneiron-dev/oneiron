# pack-tagging: notes of the first build

Three numbers, on the builders' machine: `cargo check -p pack-tagging` after a one-line edit 0.36 to 0.87 s (twelve
runs of `tools/crate_seconds.sh` in four sets of three; the last set, with a load of 40 on the machine, 0.79 to
0.87 s; the quietest set 0.36 to 0.52 s); `cargo test -p pack-tagging` 2.5 to 10.3 s, build and run together (27
tests; the run alone 0.9 to 5.8 s); 2,779 lines of Rust, 1,686 of code and 1,093 of tests.

The pack `tag` keeps what a tagger model observed in a turn of talk as the ONE current observation of that turn,
with the identity of what made it. Design: the pack design "Pack tagging", chapters 1 to 3; brief: `tagging`.

## The gate, sentence by sentence (tests in `tests/tagging/gate.rs`, each named as its sentence)

| # | Sentence (short) | Result | Test |
| --- | --- | --- | --- |
| 1 | `tag.turn` writes one observation whose envelope names the input's hash, the model and the label map; `tag.read` returns it; a second `tag.turn` leaves one row | PASSED | `tag_turn_on_one_turn_writes_one_observation_...` |
| 2 | a turn in a place that is on is armed in the commit that follows the write and observed after a tick, with no ask; off: nothing is armed; switching on arms through `tag.remark` | PASSED WITH THE OWNER'S ROW "reversible work never asks" written at set-up; without that row NOT PASSED: need G10 (the firing waits for the Owner at its call of `model.tag`, because a pack that calls another pack's verb starts at "always ask"). After the switch-on the turn is armed at the next run of `tag.remark`, one cadence later (request TAG-N3). `tag.on` is read at the vault, not at a project (request TAG-N4) | `a_turn_written_in_a_place_that_is_on_has_tag_pay_armed_...` |
| 3 | close, reopen, tick: a turn armed before the close is paid once; a turn paid twice has one row | PASSED (the tagger's calls are counted at the stand-in, before and after the reopen) | `after_a_close_a_reopen_and_a_tick_...` |
| 4 | edit the turn: stale until the next pay; after `tag.again_after` later turns it is armed once more; the first reading did not wait | PASSED, and this is what it proves under the way round of request TAG-N7: (a) a turn that was READ and is then edited is stale at once, is armed by the entry that hears, and is current after the next pay; two later turns arm it once more for a second reading. (b) A turn that still WAITS when it is edited (or when its later turns arrive) is NOT armed again: its row is written again, and the firing already on its way reads the turn as it is then (`a_turn_edited_while_it_still_waits_for_its_reading_is_read_from_its_new_text_and_nothing_stays_armed`). (c) Where that firing was HELD for a person and runs again after the edit, it is refused at `model.tag` (its request changed), nothing of the earlier text is saved, and the turn is read at the next run of `tag.remark`, up to one cadence later (`a_turn_edited_while_its_reading_waits_is_observed_only_from_text_the_tagger_was_sent`). So "until the next pay" is at once in (a) and (b), and up to `tag.remark.every` in (c), until the core's fault is mended | `edit_the_turn_and_tag_read_answers_stale_...` and the two named |
| 5 | a reader who may not read the turn, or the earlier talk the tagger was shown, gets nothing from `tag.read` and `tag.status` | PASSED, with one reading stated: a turn that is only armed was shown no talk yet, so a reader of that turn sees it in `tag.status`; its observation, once made from talk he may not read, he does not get | `a_reader_who_may_not_read_the_turn_...` |
| 6 | erase the turn or an earlier turn the tagger was shown: the observation is gone in the erase's own commit; a job that fires for a gone turn ends with no row | PASSED (the pack's body is switched off for the erase; one tick applies the confirmed erase, and no row of the pack stands after it) | `erase_the_turn_or_an_earlier_turn_...` |
| 7 | no tagger here: the turn stays armed with a later due time, the firing ends in `tag.no_tagger_here`; a span outside the text or a label over the bound ends in `tag.output_refused`, nothing saved | PASSED (one refusal in the three seconds after the firing, the next after the wait) | `with_no_tagger_on_this_machine_...` |
| 8a | a paid tag offer whose hold is refused inside `model.tag`: no observation, nothing spent, the turn stays armed | NOT PASSED as written: the pack `model` has not landed on this branch, so "nothing is spent" cannot be seen. Proved against the stand-in that refuses with `model.unpaid`: no observation, the turn stays armed, the firing ends in `tag.tagger_refused` | `with_a_tag_offer_whose_hold_is_refused_inside_model_tag_...` |
| 8b | a batch of this pack that names a claim, an entity or an edge is refused by the Gate; it deletes only its own rows | PASSED | `a_batch_of_this_pack_that_names_a_claim_an_entity_or_an_edge_...` |

The four every pack owes: installed and used with no step by hand but the Owner's one row of sentence 2 (test 2);
close, reopen and tick (test 3); a second reader, in the same place without the power and in another place with it
(test 5); an erase with the body switched off, proved by a scan of every stored row (test 6).

Also proved: a reading under the default asking policy
(`with_no_row_of_the_owners_a_reading_waits_for_his_yes_at_model_tag_and_is_then_saved_once`); a turn edited while
its reading waits (`a_turn_edited_while_its_reading_waits_is_observed_only_from_text_the_tagger_was_sent`); an archived turn
(`a_turn_the_owner_archived_owes_nothing_...`); the old readable rule
(`an_observation_is_not_answered_once_a_message_it_was_read_from_is_deleted`); a pack that hears `tag.observation` is told of it and reads it through `tag.read` with the heard key
(`another_pack_that_hears_tag_observation_is_told_of_it_...`, with the stand-in pack `listener`); held tags of an
import (`held_tags_of_an_import_land_through_the_same_checks_with_no_tagger_call`); a changed tagger
(`tag_remark_arms_a_turn_whose_observation_was_made_by_another_tagger_...`); and ten tests of the pure parts in
`src/tests.rs`, four of them properties.

## The rows

- `tag.observation`: a derived Record of Memory's, in Memory's record table, as the brief's section 2 says (a plain
  table of a pack is not told to a pack that hears it). Its text is the observation as JSON (fields by name, so a
  field can be added with a default); its field `turn` is the turn's key in hex. It is written from the turn, its
  messages and every turn and message the tagger was shown, at the highest level among them. A record cannot be
  replaced: a new observation is a new record of the saving act, and the one it replaces is ARCHIVED in the same
  batch (request TAG-N6 asks for a replace).
- `tag.current`: a plain row of the pack's own for each turn, with the observation's own sources: the key of the
  current observation's record, nothing else.
- `tag.armed`: a plain row of the pack's own for each turn that waits for a reading (the row an arming of `tag.pay`
  is about): the reading, the moment, the keys of the later turns of a second reading. Written from its turn.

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
- The receipt words `tag.saved` and `tag.stale` of the brief: not declared. A body cannot yet name the word an
  applied act ends in (the core's `Answer::ending_in` is announced, not landed): `save` is the one place to add
  `tag.saved`; `tag.read` says stale in its answer.
- The old freshness also said "a retag is pending" beside "stale"; here `tag.read` says stale, and whether the turn
  waits for a reading is `tag.status` (one more call for a reader who wants both).
- The old read doors served a mention only while its own message reads; here the whole observation is withheld
  unless the turn and every message the tagger read are given to the caller (stricter).
- The old "shadow" mode (check an answer and save nothing, to try a new tagger) is not carried: no key of the brief
  names it.
- `tag.remark` reads the row of every turn its Grant shows in one run (keys and fields, no text) before it arms
  `tag.remark.turns_per_run` of them: the old sweep was paged. A cursor of the job would page it.
- `tag.pay.retry`: not declared (request TAG-N1). `tag.status` lists what is armed; why a try failed is in the
  refusal of the firing (need G15).
- After an earlier turn is erased, a later turn that was shown it loses its observation in the erase and is armed
  again by the next run of `tag.remark`, not at once (the pack is not told of the erase of its own row).
- On a vault with two machines the entry that hears runs on the home machine only; another machine with a tagger
  arms its turns at its own run of `tag.remark` (the guide's mistake 17; need G13).

## Two things the tests found about a firing that runs again

- A try that is taken again after a refusal is the same act: its nested call of `model.tag` is handed the answer
  kept from the first try (request TAG-N2). So a tagger answer the check refused would repeat for good; `tag.remark`
  arms a waiting turn afresh, which is a new act that asks the tagger again.
- An act that waited for a person and runs again with ANOTHER request (the turn was edited meanwhile) is refused at
  `model.tag` by the Gate (`gate.call_id_reused`), so the tags of the earlier text are never saved under the
  fingerprint of the new text: the old rule "an answer settles against the text it tagged" holds, by the Gate. The
  turn stays armed and is read at the next run of `tag.remark`. The entry that hears does NOT arm a turn again while
  it waits (it writes its row only): arming a row again while its firing is held left the job unable to fire for
  that row at all (request TAG-N7).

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
  request and answer is the old tagger wire's. NOT DONE: the comparison of one request and one answer byte for byte
  with the pack `model` as a dev-dependency (the guide's mistake 15): that pack has not landed on this branch.

## What stays after an erase, and why

Nothing of this pack. An observation names the turn, its messages and every turn and message the tagger was shown
as its sources; the row that names the current one has the same sources; the row an arming is about names its
turn. An erase of any source takes them in the erase's own commit, with the body switched off: proved by a scan of
every stored row, over a turn that also had a REPLACED observation (an archived earlier record goes with the same
erase, because it names the same turn). No row of this pack holds a word of a turn: offsets, labels of the tagger,
confidences, fingerprints, keys and moments. A write answers a key, a state and a count.
What stays WITHOUT an erase: every replaced observation, archived, until a source of it is erased (TAG-N6).
Not this pack's: the answer of `model.tag` that the Gate keeps for a repeat of the call holds the tagger's spans and
labels (no text) and outlives the erase (need G115, the pack `model`'s).

## The names others lean on

`tag.observation` (the kind three packs hear: a Record of Memory's), `tag.read`, `tag.status`, `tag.turn`,
`tag.forget`, with their forms in `src/forms.rs` (postcard, fields and variants in the order of that file).
`tag.read` and `tag.status` act at the place the call's FRAME names; `tag.read` takes a turn's key or the key of an
observation as it was heard, and answers the label map and the relation map in force. The label map names NAME
labels only and ships empty, as the old default did. The hearer's exact call is in the test stand-in `listener`.

## Files of the pack

`PACK.md` (for models) and `TAG-SLOT.md`: the JSON a tagger is sent and answers, with the rules an answer must hold,
for the packs that serve the tag slot. A test pins the request's JSON.

## Marks in the code

`// NAMES[talk]` (`src/talk.rs`, `src/lib.rs`), `// NAMES[model-routing]` (`src/slot.rs`, `src/lib.rs`). Files
opened outside the pack's folder during the build: about 55.
