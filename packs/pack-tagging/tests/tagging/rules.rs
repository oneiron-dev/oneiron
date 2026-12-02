//! The rules beside the gate's sentences, each through the base host: what `tag.remark` leaves alone, a firing
//! whose row is gone, a turn with nothing to read, the old refusals of held tags, the old fix 11314.

use crate::gate::{SPANS, WORDS, armed, both_yeses_today, home, observations, pay_words, read, set, stored_in, tag_now, turn, turn_and_message, vault, vault_as_installed, write_message};
use crate::standins::{tagger, talk};
use core_checkin::{ProofKind, Reply};
use core_gate::ReceiptEnd;
use core_gate::core_body::part_b::checkin::{self, AnswerArgs};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::RecordBody;
use core_pack_api::rows::store::RowKey;
use pack_tagging::forms::{ForgetArgs, ForgetOutput, Freshness, HeldTags, MadeBy, Marked, Outcome, Reading, TurnArgs, TurnOutput};
use pack_tagging::{keys, kinds, verbs, words};
use proofs_host::{Vault, done, refused};

const NO_SPANS: &str = r#"{"spans":[]}"#;
/// An answer of the tagger that does not read as the tag slot's answer.
const NOT_THE_FORM: &str = "not the tag slot's form";

/// How `tag.read` answers the one turn: stale, current, or nothing.
fn states(vault: &mut Vault, turn: &RowKey) -> Vec<Freshness> {
    read(vault, turn).turns.iter().map(|each| each.state).collect()
}

fn held(turn: &RowKey, model: &str) -> TurnArgs {
    TurnArgs { turn: turn.clone(), held: Some(HeldTags { model: model.into(), answer: SPANS.into(), sent: None }) }
}

/// A run of `tag.remark` by the Owner's hand at the tests' place: what it answers.
fn remark(vault: &mut Vault) -> Marked {
    vault.owner(verbs::REMARK, &(), home())
}

/// Under the default asking policy against the real serving pack (requests G10 and TAG-N10, mended in the core):
/// the Owner's yes runs the held `model.tag`, and the one-way attempt its body makes goes under the same yes, so
/// the ONE request he was shown reaches the tagger once. OPEN (noted for the contract: a way for a pack to end its
/// own held act): it is paid once also when a verb of this pack ended the reading, or an edit or a lost text
/// changed the turn meanwhile; what is saved of it is what each door says.
const PAID_ONCE_AFTER_THE_YES: &str = "TAG-N10: after the Owner's yes model.tag runs and its attempt goes under the same yes: one request reaches the tagger";
/// The same pin where a verb of this pack ended the reading before the yes.
const OPEN_PAID_AFTER_FORGET: &str = "open: after tag.forget the held reading is still paid once (no way for a pack to end its own held act)";

/// MR-11, today: the serving pack's fill, held first, is asked a second time; this turns back to one ask when the
/// Gate lets a callee mark its kind nameable.
/// Request TAG-N7, as the core stands: a row armed again while its firing waits for a person never fires again.
/// So `tag.remark` arms only a turn that has no row; a turn that waits is left as it is and counted.
#[test]
fn today_tag_remark_changes_nothing_of_a_turn_whose_firing_waits_for_a_person() {
    let mut vault = vault_as_installed();
    turn(&mut vault, "t1", None, WORDS);
    vault.ticks_and_refusals(4);
    let asks: Vec<_> = vault.open_asks().into_iter().map(|ask| ask.ask).collect();
    let waiting = armed(&mut vault).armed;
    assert_eq!((asks.len(), waiting.len()), (1, 1), "the firing waits for the Owner's yes, and the turn's row stands");
    // The job's own run of tag.remark, a day later.
    vault.machine.later(86_400_000);
    let (receipts, _) = vault.ticks_and_refusals(4);
    assert!(receipts.iter().any(|receipt| receipt.verb == verbs::REMARK && receipt.end == ReceiptEnd::Applied), "tag.remark ran: {receipts:?}");
    assert_eq!(vault.open_asks().into_iter().map(|ask| ask.ask).collect::<Vec<_>>(), asks, "the one ask is the same ask");
    assert_eq!(armed(&mut vault).armed, waiting, "the row stands as it was");
    assert_eq!(stored_in(&mut vault, &tagger::CALLS), 0, "nothing was read");
    both_yeses_today(&mut vault);
    assert_eq!((observations(&mut vault).len(), stored_in(&mut vault, &tagger::CALLS)), (1, 1), "{PAID_ONCE_AFTER_THE_YES}");
}

/// The rule of the old `tagging/reconciler/older_sets.rs` ("a turn already owed a pass is left as it is"), and a
/// turn with nothing to read: it is read once, kept as a row of ids, passed over by `tag.remark` without a
/// place in its budget, and owed a reading again when it is written again.
#[test]
fn tag_remark_counts_a_turn_that_waits_and_passes_over_a_turn_with_nothing_to_read_until_it_is_written_again() {
    let mut vault = vault();
    set(&mut vault, tagger::ANSWER, Value::Text(NO_SPANS.into()));
    // A turn with no message: armed when it is heard, read, and nothing is owed for it.
    let empty: RowKey = vault.owner(talk::POST_TURN, &talk::PostTurn { origin: "e1".into(), follows: None, side: Some("A".into()) }, home());
    vault.ticks(8);
    assert!(armed(&mut vault).armed.is_empty() && observations(&mut vault).is_empty(), "nothing waits and nothing was saved");
    assert_eq!((stored_in(&mut vault, &kinds::PASSED_OVER), stored_in(&mut vault, &tagger::CALLS)), (1, 0), "one row says the turn shows no text; the tagger was not asked");
    assert_eq!(remark(&mut vault), Marked::default(), "tag.remark passes it over: not armed, not counted");
    // A turn written while the vault is off has no row at all; with a budget of one, it is the one armed.
    set(&mut vault, keys::ON, Value::Bool(false));
    let unread = turn(&mut vault, "t1", None, WORDS);
    vault.ticks(8);
    set(&mut vault, keys::ON, Value::Bool(true));
    set(&mut vault, keys::REMARK_TURNS_PER_RUN, Value::Int(1));
    assert_eq!(remark(&mut vault), Marked { armed: 1, dropped: 0, waiting: 0 }, "the turn with nothing to read takes no place in the budget");
    assert_eq!(armed(&mut vault).armed.iter().map(|each| each.turn.clone()).collect::<Vec<_>>(), vec![unread.clone()]);
    assert_eq!(remark(&mut vault), Marked { armed: 0, dropped: 0, waiting: 1 }, "a turn that waits is left as it is and counted");
    vault.ticks(8);
    assert_eq!(stored_in(&mut vault, &tagger::CALLS), 1, "it was armed once and read once");
    assert_eq!(remark(&mut vault), Marked::default(), "and is current");
    // The turn with nothing to read is written again, with words: its row goes and it is read.
    write_message(&mut vault, "e1", &empty, "Now it has words.", home());
    vault.ticks(8);
    assert_eq!(stored_in(&mut vault, &kinds::PASSED_OVER), 0, "the row is dropped when the turn is written again");
    assert_eq!(read(&mut vault, &empty).turns.len(), 1, "and the turn is observed");
}

/// The refusals of the old `tagging/held.rs` (`NoMarker`, `WorkerOwned`): held tags land only on a turn that is
/// owed its reading, and never over an observation a tagger made.
#[test]
fn held_tags_are_refused_for_a_turn_that_is_not_owed_a_reading_and_never_replace_a_taggers_observation() {
    let mut vault = vault();
    // Read by the tagger: nothing is owed.
    let first = turn(&mut vault, "t1", None, WORDS);
    vault.ticks(8);
    assert_eq!(refused(vault.owner_answer(verbs::TURN, &held(&first, "import-tagger-v0"), home())).word, words::HELD_NOT_OWED, "a turn that waits for no reading");
    // Edited: owed a reading again, and it still holds the tagger's observation.
    write_message(&mut vault, "t1", &first, "Marguerite saw Jonas in Lisbon", home());
    vault.tick_after(1_000);
    assert_eq!(armed(&mut vault).armed.len(), 1, "owed again");
    assert_eq!(refused(vault.owner_answer(verbs::TURN, &held(&first, "import-tagger-v0"), home())).word, words::HELD_NOT_OWED, "a tagger's observation is never replaced by held tags");
    let stands = read(&mut vault, &first).turns.remove(0);
    assert_eq!((stands.observation.envelope.made_by, stands.state), (MadeBy::Tagger, Freshness::Stale), "the tagger's observation stands, stale until its reading");
    // A vault that is off arms nothing: nothing is owed there.
    set(&mut vault, keys::ON, Value::Bool(false));
    let quiet = turn(&mut vault, "t2", None, WORDS);
    vault.ticks(8);
    assert_eq!(refused(vault.owner_answer(verbs::TURN, &held(&quiet, "import-tagger-v0"), home())).word, words::HELD_NOT_OWED, "no reading is owed where tag.on is off");
    assert!(read(&mut vault, &quiet).turns.is_empty(), "and nothing was saved");
}

/// What arrives is data, not proof: the name held tags give for their maker is the caller's word. Who landed
/// them is the actor the Gate judged, kept as the writer of the record; and under a tagger that serves the tag
/// slot they are not its reading, whatever name they carry.
#[test]
fn held_tags_are_written_by_the_actor_the_gate_judged_and_tag_remark_does_not_count_them_as_a_reading_of_the_tagger_they_name() {
    let mut vault = vault();
    let owner = vault.owner_person();
    let first = turn(&mut vault, "t1", None, WORDS);
    vault.tick_after(1_000);
    // The held tags claim the very model that serves the tag slot.
    let landed: TurnOutput = vault.owner(verbs::TURN, &held(&first, tagger::MODEL), home());
    assert_eq!(landed.outcome, Outcome::Saved);
    vault.ticks(8);
    let writers: Vec<_> = vault.stored_rows().into_iter().filter(|(_, row)| row.kind == kinds::OBSERVATION).map(|(_, row)| row.read::<RecordBody>().expect("a record of Memory's").writer.id).collect();
    vault.reopen();
    assert_eq!(writers, vec![owner.into()], "the record's writer is the person the Gate proved for the call");
    assert_eq!(stored_in(&mut vault, &tagger::CALLS), 0, "no tagger was called");
    // The next run of tag.remark: a tagger serves, and held tags are not its reading.
    vault.tick_after(86_400_000);
    vault.ticks(8);
    let envelope = read(&mut vault, &first).turns.remove(0).observation.envelope;
    assert_eq!((envelope.made_by, envelope.model.as_str()), (MadeBy::Tagger, tagger::MODEL), "the tagger read the turn, and its observation replaced the held tags");
    assert_eq!(stored_in(&mut vault, &tagger::CALLS), 1);
}

/// FIX 11314 of the old `tagging/tags.rs`: a turn whose observation goes with an erase of talk it was shown is
/// owed its reading in the pass that hears the erase, not at the next daily run.
#[test]
fn a_later_turn_whose_observation_went_with_an_erase_of_earlier_talk_is_armed_in_the_pass_that_hears_the_erase() {
    let mut vault = vault();
    let (first, _) = turn_and_message(&mut vault, "t1", None, WORDS, home());
    vault.ticks(8);
    set(&mut vault, tagger::ANSWER, Value::Text(NO_SPANS.into()));
    let second = turn(&mut vault, "t2", Some(&first), "Jonas stayed for a week!");
    vault.ticks(8);
    assert_eq!(observations(&mut vault).len(), 2, "both are observed; the second was shown the first");
    let calls = stored_in(&mut vault, &tagger::CALLS);
    // The erase and the ticks that follow it, a second apart: no day passes, so no run of tag.remark.
    let receipts = vault.erase(&first, home());
    assert!(receipts.iter().all(|receipt| receipt.verb != verbs::REMARK), "tag.remark did not run");
    assert_eq!(observations(&mut vault).into_iter().map(|(key, _)| key).collect::<Vec<_>>(), vec![second.key.clone()], "the later turn is observed again, from the talk that stands");
    assert_eq!(read(&mut vault, &second).turns[0].state, Freshness::Current);
    assert_eq!(stored_in(&mut vault, &tagger::CALLS), calls + 1, "by one reading");
    assert!(armed(&mut vault).armed.is_empty());
}

/// A try taken again is the same act and is handed the answer `model.tag` already gave it (request TAG-N2): a
/// firing whose answer breaks the form ends done, saves nothing and leaves its row as refused, and no try of it
/// is taken again. The next run of `tag.remark` arms the row again as a NEW act, which asks the tagger again.
#[test]
fn a_firing_whose_answer_is_refused_ends_done_and_asks_no_more_and_the_next_tag_remark_arms_the_turn_as_a_new_act_that_is_observed_once() {
    let mut vault = vault();
    set(&mut vault, tagger::ANSWER, Value::Text(SPANS.replace(r#""start":24,"end":30"#, r#""start":24,"end":31"#)));
    let first = turn(&mut vault, "t1", None, WORDS);
    let (receipts, refusals) = vault.ticks_and_refusals(4);
    assert_eq!((pay_words(&receipts), refusals.len()), (vec![words::READING_REFUSED], 0), "the firing ends done in the word, once: {receipts:?} {refusals:?}");
    assert_eq!((armed(&mut vault).armed.len(), observations(&mut vault).len()), (1, 0), "the reading is still owed and nothing is saved");
    assert_eq!(stored_in(&mut vault, &kinds::ARMED), 1, "the row stands, as refused");
    // A good answer is set. No try of the ended act is taken again after the back-off.
    set(&mut vault, tagger::ANSWER, Value::Text(SPANS.into()));
    vault.machine.later(400_000);
    let (receipts, refusals) = vault.ticks_and_refusals(4);
    assert!(receipts.iter().all(|receipt| receipt.verb != verbs::PAY) && refusals.is_empty(), "{receipts:?} {refusals:?}");
    assert_eq!(stored_in(&mut vault, &tagger::CALLS), 1, "no call of the tagger between");
    // One day: the job's own run of tag.remark finds the row of the refused reading and arms it again.
    vault.tick_after(86_400_000);
    vault.ticks(8);
    assert_eq!(observations(&mut vault).into_iter().map(|(key, _)| key).collect::<Vec<_>>(), vec![first.key.clone()], "one observation");
    assert_eq!(stored_in(&mut vault, &tagger::CALLS), 2, "by one new call of the tagger");
    assert!(armed(&mut vault).armed.is_empty());
    assert_eq!(stored_in(&mut vault, &kinds::ARMED), 0, "the firing that saved took its row");
}

fn waiting_for_the_owner(vault: &mut Vault) -> RowKey {
    let first = turn(vault, "t1", None, WORDS);
    vault.ticks_and_refusals(4);
    assert_eq!((vault.open_asks().len(), armed(vault).armed.len()), (1, 1), "the firing waits for the Owner's yes at model.tag");
    first
}

/// MR-11, today: the serving pack's fill, held first, is asked a second time; this turns back to one ask when the
/// Gate lets a callee mark its kind nameable.
/// Request TAG-N7, first door: while a firing waits for a person, a person's `tag.turn` saves and MARKS the row
/// the arming is about; an edit then writes the row again as owed and arms no second firing. The call by hand put
/// the place's fill turn, which the held reading's call names (need BOUND-KEYS). Today the fill is held and asked
/// at the first yes, after that put: its yes sends the held reading's request (the earlier text) once more and no
/// ask is left; nothing of its answer is saved, and the observation made by hand stands, stale.
#[test]
fn today_while_a_firing_waits_for_a_person_tag_turn_by_hand_marks_its_row_and_the_held_fill_asked_again_sends_the_earlier_request_at_its_yes() {
    let mut vault = vault_as_installed();
    let first = waiting_for_the_owner(&mut vault);
    let asks: Vec<_> = vault.open_asks().into_iter().map(|ask| ask.ask).collect();
    assert_eq!(tag_now(&mut vault, &first).outcome, Outcome::Saved);
    assert_eq!((armed(&mut vault).armed.len(), stored_in(&mut vault, &kinds::ARMED)), (0, 1), "nothing is owed, and the row of the waiting firing stands, marked");
    write_message(&mut vault, "t1", &first, "Marguerite saw Jonas in Lisbon", home());
    let (receipts, _) = vault.ticks_and_refusals(4);
    assert!(receipts.iter().all(|receipt| receipt.verb != verbs::PAY), "no firing ran: {receipts:?}");
    assert_eq!(vault.open_asks().into_iter().map(|ask| ask.ask).collect::<Vec<_>>(), asks, "the one ask is the same ask");
    assert_eq!((armed(&mut vault).armed.len(), stored_in(&mut vault, &kinds::ARMED)), (1, 1), "the one row is owed again");
    both_yeses_today(&mut vault);
    assert_eq!(states(&mut vault, &first), vec![Freshness::Stale], "the observation of the earlier text stands in the reads, stale");
    // Need MQ-N9 (BOUND-KEYS) covers the first ask: the call by hand put the bound fill turn before its yes. MR-11
    // today: the fill's own ask is made at that yes, after the put, so its yes sends the held request once more.
    assert_eq!((stored_in(&mut vault, &tagger::CALLS), vault.open_asks().len()), (2, 0), "MR-11 today: the call by hand and the held reading's one request after the second yes; no ask is left");
}

/// MR-11, today: the serving pack's fill, held first, is asked a second time; this turns back to one ask when the
/// Gate lets a callee mark its kind nameable.
/// Request TAG-N7, second door, and the old refusal `WorkerOwned` of `tagging/held.rs` as far as the row tells
/// it: held tags land on a turn that is owed, mark its row, and land no second time; the firing that waited
/// ends by the row and leaves them.
#[test]
fn today_while_a_firing_waits_for_a_person_held_tags_land_once_and_mark_its_row_and_the_firing_ends_by_the_row_and_leaves_them() {
    let mut vault = vault_as_installed();
    let first = waiting_for_the_owner(&mut vault);
    let landed: TurnOutput = vault.owner(verbs::TURN, &held(&first, "import-tagger-v0"), home());
    assert_eq!(landed.outcome, Outcome::Saved);
    assert_eq!((armed(&mut vault).armed.len(), stored_in(&mut vault, &kinds::ARMED)), (0, 1), "nothing is owed, and the row of the waiting firing stands, marked");
    assert_eq!(refused(vault.owner_answer(verbs::TURN, &held(&first, "import-tagger-v1"), home())).word, words::HELD_NOT_OWED, "the turn is owed nothing now");
    let (receipts, _) = both_yeses_today(&mut vault);
    assert!(receipts.iter().any(|receipt| receipt.verb == verbs::PAY) && pay_words(&receipts).is_empty(), "the firing ran and ended with no word: {receipts:?}");
    assert_eq!(stored_in(&mut vault, &kinds::ARMED), 0, "the firing took its row");
    assert_eq!(stored_in(&mut vault, &tagger::CALLS), 1, "{PAID_ONCE_AFTER_THE_YES}");
    let envelope = read(&mut vault, &first).turns.remove(0).observation.envelope;
    assert_eq!((envelope.made_by, envelope.model.as_str()), (MadeBy::Held, "import-tagger-v0"), "the held tags stand");
}

/// MR-11, today: the serving pack's fill, held first, is asked a second time; this turns back to one ask when the
/// Gate lets a callee mark its kind nameable.
/// Request TAG-N7, third door, and `tag.forget` against the pack's own job: a forgotten turn keeps the marked
/// row of its waiting firing, is passed over by `tag.remark` day after day, and is owed a reading again only
/// when it is written again.
#[test]
fn today_tag_forget_while_a_firing_waits_marks_its_row_and_tag_remark_never_arms_the_forgotten_turn_until_it_is_written_again() {
    let mut vault = vault_as_installed();
    let first = waiting_for_the_owner(&mut vault);
    let forgot: ForgetOutput = vault.owner(verbs::FORGET, &ForgetArgs { turn: first.clone() }, home());
    assert!(forgot.dropped, "the reading it waited for is ended");
    assert_eq!((armed(&mut vault).armed.len(), stored_in(&mut vault, &kinds::ARMED), stored_in(&mut vault, &kinds::PASSED_OVER)), (0, 1, 1), "the row of the waiting firing stands, marked; one row keeps the job from the turn");
    vault.machine.later(86_400_000);
    let (receipts, _) = vault.ticks_and_refusals(4);
    assert!(receipts.iter().any(|receipt| receipt.verb == verbs::REMARK && receipt.end == ReceiptEnd::Applied), "tag.remark ran: {receipts:?}");
    assert_eq!((armed(&mut vault).armed.len(), vault.open_asks().len()), (0, 1), "and armed nothing");
    let (receipts, _) = both_yeses_today(&mut vault);
    assert!(receipts.iter().any(|receipt| receipt.verb == verbs::PAY) && pay_words(&receipts).is_empty(), "the firing ran and ended with no word: {receipts:?}");
    assert_eq!(stored_in(&mut vault, &kinds::ARMED), 0, "the firing took its row");
    assert_eq!(stored_in(&mut vault, &tagger::CALLS), 1, "{OPEN_PAID_AFTER_FORGET}");
    vault.machine.later(86_400_000);
    vault.ticks_and_refusals(4);
    assert!(observations(&mut vault).is_empty() && armed(&mut vault).armed.is_empty() && vault.open_asks().is_empty(), "a day later tag.remark has not undone tag.forget");
    write_message(&mut vault, "t1", &first, "Marguerite saw Jonas in Lisbon", home());
    vault.ticks_and_refusals(4);
    assert_eq!((armed(&mut vault).armed.len(), stored_in(&mut vault, &kinds::PASSED_OVER)), (1, 0), "written again, the turn is owed its reading");
}

/// MR-11, today: the serving pack's fill, held first, is asked a second time; this turns back to one ask when the
/// Gate lets a callee mark its kind nameable.
/// Request TAG-N7, fourth door: a turn a person's `tag.turn` finds with no text owes nothing; the row of its
/// waiting firing stands, marked, and the firing ends by it.
#[test]
fn today_while_a_firing_waits_for_a_person_a_turn_found_with_no_text_keeps_its_row_marked_and_the_firing_ends_by_the_row() {
    let mut vault = vault_as_installed();
    let first = waiting_for_the_owner(&mut vault);
    write_message(&mut vault, "t1", &first, "", home());
    vault.ticks_and_refusals(4);
    assert_eq!(tag_now(&mut vault, &first).outcome, Outcome::OwesNothing, "the turn shows no text now");
    assert_eq!((armed(&mut vault).armed.len(), stored_in(&mut vault, &kinds::ARMED), stored_in(&mut vault, &kinds::PASSED_OVER), vault.open_asks().len()), (0, 1, 1, 1), "the row of the waiting firing stands, marked");
    both_yeses_today(&mut vault);
    assert_eq!((stored_in(&mut vault, &kinds::ARMED), stored_in(&mut vault, &kinds::PASSED_OVER)), (0, 1), "the firing took its row, and the turn is passed over");
    assert_eq!(stored_in(&mut vault, &tagger::CALLS), 1, "{PAID_ONCE_AFTER_THE_YES}");
    assert!(observations(&mut vault).is_empty() && vault.open_asks().is_empty());
}

/// A second reading refused for good is not lost: the firing leaves its row as refused, with which reading it
/// was and its later turns; the first reading's observation stands, current; the next run of `tag.remark` arms
/// the row again, and the second reading's observation stands by one more call.
#[test]
fn a_second_reading_whose_answer_is_refused_stays_owed_and_the_next_tag_remark_arms_it_again_and_the_second_readings_observation_stands() {
    let mut vault = vault();
    set(&mut vault, keys::AGAIN_AFTER, Value::Int(1));
    let first = turn(&mut vault, "t1", None, WORDS);
    vault.ticks(8);
    set(&mut vault, tagger::ANSWER, Value::Text(NOT_THE_FORM.into()));
    // A later turn with no message: it makes the first due for its second reading, and no tagger reads it.
    let _later: RowKey = vault.owner(talk::POST_TURN, &talk::PostTurn { origin: "t2".into(), follows: Some(first.clone()), side: Some("A".into()) }, home());
    let (receipts, refusals) = vault.ticks_and_refusals(8);
    assert_eq!((pay_words(&receipts), refusals.len()), (vec![words::READING_REFUSED], 0), "the second reading ends done in the word, once: {receipts:?} {refusals:?}");
    assert_eq!(armed(&mut vault).armed.iter().map(|each| (each.turn.clone(), each.reading)).collect::<Vec<_>>(), vec![(first.clone(), Reading::Second)], "tag.status lists the second reading as owed");
    let stands = read(&mut vault, &first).turns.remove(0);
    assert_eq!((stands.state, stands.observation.envelope.reading), (Freshness::Current, Reading::First), "the first reading's observation stands, current");
    assert_eq!(stored_in(&mut vault, &tagger::CALLS), 2);
    // A good answer is set. Nothing arms the row before the sweep.
    set(&mut vault, tagger::ANSWER, Value::Text(SPANS.into()));
    vault.machine.later(400_000);
    let (receipts, refusals) = vault.ticks_and_refusals(4);
    assert!(receipts.iter().all(|receipt| receipt.verb != verbs::PAY) && refusals.is_empty(), "{receipts:?} {refusals:?}");
    vault.tick_after(86_400_000);
    vault.ticks(8);
    let stands = read(&mut vault, &first).turns.remove(0);
    assert_eq!((stands.state, stands.observation.envelope.reading), (Freshness::Current, Reading::Second), "the second reading's observation stands");
    assert_eq!((stored_in(&mut vault, &tagger::CALLS), stored_in(&mut vault, &kinds::ARMED)), (3, 0), "by one more call, and the firing that saved took its row");
}

/// Sentence 4, where the reading of the new text is refused for good: the observation of the earlier text stays
/// in the reads, stale, until the day's run of `tag.remark` arms the row again; then the turn reads current.
#[test]
fn an_edited_turn_whose_new_reading_is_refused_reads_stale_and_not_nothing_until_the_days_tag_remark_and_then_current() {
    let mut vault = vault();
    let first = turn(&mut vault, "t1", None, WORDS);
    vault.ticks(8);
    set(&mut vault, tagger::ANSWER, Value::Text(NOT_THE_FORM.into()));
    write_message(&mut vault, "t1", &first, "Marguerite saw Jonas in Lisbon", home());
    let (receipts, refusals) = vault.ticks_and_refusals(8);
    assert_eq!((pay_words(&receipts), refusals.len()), (vec![words::READING_REFUSED], 0), "the reading of the new text ends done in the word: {receipts:?} {refusals:?}");
    assert_eq!(states(&mut vault, &first), vec![Freshness::Stale], "tag.read answers the observation of the earlier text, stale");
    assert_eq!(armed(&mut vault).armed.len(), 1, "and tag.status lists the turn as owed");
    set(&mut vault, tagger::ANSWER, Value::Text(SPANS.into()));
    vault.machine.later(400_000);
    vault.ticks_and_refusals(4);
    assert_eq!((states(&mut vault, &first), stored_in(&mut vault, &tagger::CALLS)), (vec![Freshness::Stale], 2), "stale still: nothing arms the row before the sweep");
    vault.tick_after(86_400_000);
    vault.ticks(8);
    assert_eq!(states(&mut vault, &first), vec![Freshness::Current], "after the sweep, the text as it reads now");
    assert_eq!((stored_in(&mut vault, &tagger::CALLS), stored_in(&mut vault, &kinds::ARMED)), (3, 0));
}

/// `tag.on` is read by the firing too: a turn armed while the key was on is not shown to the tagger after the
/// Owner switched it off; the firing ends done and leaves its row to the sweep, and `tag.remark` arms the turn
/// when the key is on again.
#[test]
fn a_turn_armed_while_tag_on_was_on_is_not_read_once_it_is_off_and_tag_remark_arms_it_when_it_is_on_again() {
    let mut vault = vault();
    let first = turn(&mut vault, "t1", None, WORDS);
    vault.tick_after(1_000);
    assert_eq!((armed(&mut vault).armed.len(), stored_in(&mut vault, &tagger::CALLS)), (1, 0), "armed, not read yet");
    set(&mut vault, keys::ON, Value::Bool(false));
    let (receipts, refusals) = vault.ticks_and_refusals(8);
    assert!(receipts.iter().any(|receipt| receipt.verb == verbs::PAY && receipt.end == ReceiptEnd::Applied) && refusals.is_empty(), "the firing ran and ended done: {receipts:?} {refusals:?}");
    assert_eq!((stored_in(&mut vault, &tagger::CALLS), observations(&mut vault).len(), stored_in(&mut vault, &kinds::ARMED)), (0, 0, 1), "no call of the tagger, no observation, and the row is kept for the sweep");
    set(&mut vault, keys::ON, Value::Bool(true));
    vault.tick_after(86_400_000);
    vault.ticks(8);
    assert_eq!(observations(&mut vault).into_iter().map(|(key, _)| key).collect::<Vec<_>>(), vec![first.key], "on again, the sweep arms the turn and it is observed");
    assert_eq!((stored_in(&mut vault, &tagger::CALLS), stored_in(&mut vault, &kinds::ARMED)), (1, 0), "by one call, and the firing that saved took its row");
}

/// `tag.on` switched off loses no reading of an EDITED turn that holds an observation: neither when the edit
/// was armed and its firing ran with the key off, nor when the edit was heard with the key off. `tag.read`
/// answers stale until the key is on again and the day's `tag.remark` ran; then current, by one call each.
#[test]
fn an_edited_turn_that_holds_an_observation_is_read_again_after_tag_on_was_off_whether_its_firing_ran_or_the_edit_was_heard_while_it_was_off() {
    let mut vault = vault();
    let first = turn(&mut vault, "t1", None, WORDS);
    vault.ticks(8);
    assert_eq!((states(&mut vault, &first), stored_in(&mut vault, &tagger::CALLS)), (vec![Freshness::Current], 1));
    // The edit is armed while the key is on; its firing runs with the key off.
    write_message(&mut vault, "t1", &first, "Marguerite saw Jonas in Lisbon", home());
    vault.tick_after(1_000);
    set(&mut vault, keys::ON, Value::Bool(false));
    vault.ticks_and_refusals(8);
    assert_eq!((states(&mut vault, &first), stored_in(&mut vault, &tagger::CALLS)), (vec![Freshness::Stale], 1), "off: the new text is not shown to the tagger");
    set(&mut vault, keys::ON, Value::Bool(true));
    vault.tick_after(86_400_000);
    vault.ticks(8);
    assert_eq!((states(&mut vault, &first), stored_in(&mut vault, &tagger::CALLS), stored_in(&mut vault, &kinds::ARMED)), (vec![Freshness::Current], 2, 0), "on again, the sweep arms the edited turn and it reads current");
    // The edit is HEARD while the key is off: nothing is armed then, and the sweep finds the turn all the same.
    set(&mut vault, keys::ON, Value::Bool(false));
    write_message(&mut vault, "t1", &first, "Marguerite met Jonas in Lisbon", home());
    vault.ticks_and_refusals(8);
    assert_eq!((states(&mut vault, &first), stored_in(&mut vault, &kinds::ARMED)), (vec![Freshness::Stale], 0), "off: the edit arms nothing");
    set(&mut vault, keys::ON, Value::Bool(true));
    vault.tick_after(86_400_000);
    vault.ticks(8);
    assert_eq!((states(&mut vault, &first), stored_in(&mut vault, &tagger::CALLS)), (vec![Freshness::Current], 3), "on again, the sweep reads the turn whose observation is of another text");
}

/// `tag.on` switched off loses no SECOND reading: the firing that runs with the key off leaves its row with
/// which reading it was and its later turns, and the sweep arms it when the key is on again.
#[test]
fn a_second_reading_whose_firing_ran_while_tag_on_was_off_is_made_after_it_is_on_again() {
    let mut vault = vault();
    set(&mut vault, keys::AGAIN_AFTER, Value::Int(1));
    let first = turn(&mut vault, "t1", None, WORDS);
    vault.ticks(8);
    // A later turn with no message: it makes the first due for its second reading, and no tagger reads it.
    let _later: RowKey = vault.owner(talk::POST_TURN, &talk::PostTurn { origin: "t2".into(), follows: Some(first.clone()), side: Some("A".into()) }, home());
    vault.tick_after(1_000);
    assert!(armed(&mut vault).armed.iter().any(|each| (each.turn.clone(), each.reading) == (first.clone(), Reading::Second)), "the second reading is armed");
    set(&mut vault, keys::ON, Value::Bool(false));
    vault.ticks_and_refusals(8);
    let stands = read(&mut vault, &first).turns.remove(0);
    assert_eq!((stands.observation.envelope.reading, stored_in(&mut vault, &tagger::CALLS)), (Reading::First, 1), "off: no second reading is made");
    set(&mut vault, keys::ON, Value::Bool(true));
    vault.tick_after(86_400_000);
    vault.ticks(8);
    let stands = read(&mut vault, &first).turns.remove(0);
    assert_eq!((stands.state, stands.observation.envelope.reading), (Freshness::Current, Reading::Second), "on again, the second reading's observation stands");
    assert_eq!((stored_in(&mut vault, &tagger::CALLS), stored_in(&mut vault, &kinds::ARMED)), (2, 0), "by one more call, and no row waits");
}

/// The Owner's NO to the held call of the tag slot is a no: the firing ends done, the tagger is not called, and
/// the turn is passed over like a forgotten one. No run of `tag.remark` asks him again; the turn is owed a
/// reading again when it is written again.
#[test]
fn after_the_owners_no_the_firing_ends_done_with_no_call_of_the_tagger_and_tag_remark_asks_him_no_more_until_the_turn_is_written_again() {
    let mut vault = vault_as_installed();
    let first = waiting_for_the_owner(&mut vault);
    let asks = vault.open_asks();
    let [ask] = asks.as_slice() else { panic!("one open ask, the held model.tag's: {asks:?}") };
    let no = AnswerArgs { ask: ask.ask, reply: Reply::Deny, proof: ProofKind::ConfirmByHand, effect: ask.effect };
    done(vault.owner_answer(checkin::ANSWER, &no, core_vault::log::log_place()), &checkin::ANSWER);
    let (receipts, refusals) = vault.ticks_and_refusals(8);
    assert!(receipts.iter().any(|receipt| receipt.verb == verbs::PAY && receipt.end == ReceiptEnd::Applied), "the firing ends done: {receipts:?} {refusals:?}");
    assert!(refusals.iter().all(|refusal| refusal.word.as_str() == "run.lease_over"), "{refusals:?}");
    let left = (stored_in(&mut vault, &tagger::CALLS), observations(&mut vault).len(), stored_in(&mut vault, &kinds::ARMED), stored_in(&mut vault, &kinds::PASSED_OVER), vault.open_asks().len());
    assert_eq!(left, (0, 0, 0, 1, 0), "no call, no observation, no row of an arming, one row that keeps the job from the turn, no ask");
    for day in 1..=2 {
        vault.machine.later(86_400_000);
        let (receipts, _) = vault.ticks_and_refusals(4);
        assert!(receipts.iter().any(|receipt| receipt.verb == verbs::REMARK && receipt.end == ReceiptEnd::Applied), "day {day}: tag.remark ran: {receipts:?}");
        assert_eq!((armed(&mut vault).armed.len(), vault.open_asks().len(), stored_in(&mut vault, &tagger::CALLS)), (0, 0, 0), "day {day}: nothing is armed and nothing asks the Owner again");
    }
    write_message(&mut vault, "t1", &first, "Marguerite saw Jonas in Lisbon", home());
    vault.ticks_and_refusals(4);
    assert_eq!((armed(&mut vault).armed.len(), stored_in(&mut vault, &kinds::PASSED_OVER), vault.open_asks().len()), (1, 0, 1), "written again, the turn is owed its reading, which asks");
}

/// The serving pack's `model.not_confirmed` (a request left and its end is not known): no second request leaves.
/// The firing's later tries are the same act, which the serving pack answers with the same word and sends
/// nothing; the day's `tag.remark` counts the turn as waiting and arms no new act; `tag.status` lists the turn.
#[test]
fn after_model_not_confirmed_no_second_request_leaves_by_the_jobs_later_tries_or_by_tag_remark_and_tag_status_lists_the_turn() {
    let mut vault = vault();
    set(&mut vault, tagger::ANSWER, Value::Text("cut_after_send".into()));
    let first = turn(&mut vault, "t1", None, WORDS);
    let (_, refusals) = vault.ticks_and_refusals(3);
    assert!(refusals.iter().any(|refusal| refusal.word == words::TAGGER_REFUSED && refusal.why.contains("model.not_confirmed")), "{refusals:?}");
    assert_eq!(stored_in(&mut vault, &tagger::CALLS), 1, "one request left");
    set(&mut vault, tagger::ANSWER, Value::Text(SPANS.into()));
    for wait in [400_000, 400_000, 86_400_000] {
        vault.machine.later(wait);
        let (_, refusals) = vault.ticks_and_refusals(4);
        assert!(refusals.iter().all(|refusal| refusal.word != words::TAGGER_REFUSED || refusal.why.contains("model.not_confirmed")), "{refusals:?}");
    }
    assert_eq!((stored_in(&mut vault, &tagger::CALLS), observations(&mut vault).len()), (1, 0), "no second request left: not by a later try, not by the day's tag.remark");
    assert_eq!(armed(&mut vault).armed.iter().map(|each| each.turn.clone()).collect::<Vec<_>>(), vec![first], "tag.status lists the turn");
}
