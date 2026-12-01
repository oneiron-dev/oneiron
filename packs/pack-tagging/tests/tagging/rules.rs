//! The rules beside the gate's sentences, each through the base host: what `tag.remark` leaves alone, a firing
//! whose row is gone, a turn with nothing to read, the old refusals of held tags, the old fix 11314.

use crate::gate::{SPANS, WORDS, armed, of_the_pack_or_memory, home, observations, read, set, stored_in, tag_now, turn, turn_and_message, vault, vault_as_installed, write_message};
use crate::standins::{model, talk};
use core_gate::ReceiptEnd;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::RecordBody;
use core_pack_api::rows::store::RowKey;
use pack_tagging::forms::{Freshness, HeldTags, MadeBy, Marked, Outcome, TurnArgs, TurnOutput};
use pack_tagging::{keys, kinds, verbs, words};
use proofs_host::{Vault, refused};

const NO_SPANS: &str = r#"{"spans":[]}"#;

fn held(turn: &RowKey, model: &str) -> TurnArgs {
    TurnArgs { turn: turn.clone(), held: Some(HeldTags { model: model.into(), answer: SPANS.into(), sent: None }) }
}

/// A run of `tag.remark` by the Owner's hand at the tests' place: what it answers.
fn remark(vault: &mut Vault) -> Marked {
    vault.owner(verbs::REMARK, &(), home())
}

/// Request TAG-N7, as the core stands: a row armed again while its firing waits for a person never fires again.
/// So `tag.remark` arms only a turn that has no row; a turn that waits is left as it is and counted.
#[test]
fn tag_remark_changes_nothing_of_a_turn_whose_firing_waits_for_a_person_and_after_his_yes_the_turn_is_paid_once() {
    let mut vault = vault_as_installed();
    let first = turn(&mut vault, "t1", None, WORDS);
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
    assert_eq!(stored_in(&mut vault, &model::CALLS), 0, "nothing was read");
    vault.answer_the_one_open_ask();
    // A job that waited on a held inner act can outlive its try's lease: that one refusal is the core's own.
    let (_, refusals) = vault.ticks_and_refusals(8);
    assert!(refusals.iter().all(|refusal| refusal.word.as_str() == "run.lease_over"), "{refusals:?}");
    assert_eq!(observations(&mut vault).into_iter().map(|(key, _)| key).collect::<Vec<_>>(), vec![first.key], "after the yes, the observation");
    assert_eq!(stored_in(&mut vault, &model::CALLS), 1, "the turn is paid once");
    assert!(vault.open_asks().is_empty() && armed(&mut vault).armed.is_empty());
}

/// The rule of the old `tagging/reconciler/older_sets.rs` ("a turn already owed a pass is left as it is"), and a
/// turn with nothing to read: it is read once, kept as a row of ids, passed over by `tag.remark` without a
/// place in its budget, and owed a reading again when it is written again.
#[test]
fn tag_remark_counts_a_turn_that_waits_and_passes_over_a_turn_with_nothing_to_read_until_it_is_written_again() {
    let mut vault = vault();
    set(&mut vault, model::ANSWER, Value::Text(NO_SPANS.into()));
    // A turn with no message: armed when it is heard, read, and nothing is owed for it.
    let empty: RowKey = vault.owner(talk::POST_TURN, &talk::PostTurn { origin: "e1".into(), follows: None, side: Some("A".into()) }, home());
    vault.ticks(8);
    assert!(armed(&mut vault).armed.is_empty() && observations(&mut vault).is_empty(), "nothing waits and nothing was saved");
    assert_eq!((stored_in(&mut vault, &kinds::EMPTY), stored_in(&mut vault, &model::CALLS)), (1, 0), "one row says the turn shows no text; the tagger was not asked");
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
    assert_eq!(stored_in(&mut vault, &model::CALLS), 1, "it was armed once and read once");
    assert_eq!(remark(&mut vault), Marked::default(), "and is current");
    // The turn with nothing to read is written again, with words: its row goes and it is read.
    write_message(&mut vault, "e1", &empty, "Now it has words.", home());
    vault.ticks(8);
    assert_eq!(stored_in(&mut vault, &kinds::EMPTY), 0, "the row is dropped when the turn is written again");
    assert_eq!(read(&mut vault, &empty).turns.len(), 1, "and the turn is observed");
}

/// The core drops an arming with the row it is about, so a firing meets no row only when it was already on its
/// way: here it waits for the Owner's yes while a person tags the turn by hand. It retires nothing.
#[test]
fn a_firing_of_tag_pay_that_finds_no_armed_row_writes_no_row_and_removes_none() {
    let mut vault = vault_as_installed();
    let first = turn(&mut vault, "t1", None, WORDS);
    vault.ticks_and_refusals(4);
    assert_eq!((vault.open_asks().len(), armed(&mut vault).armed.len()), (1, 1), "the firing waits for the Owner's yes");
    // A person tags it now: the observation is saved and the row the arming was about goes.
    assert_eq!(tag_now(&mut vault, &first).outcome, Outcome::Saved);
    assert!(armed(&mut vault).armed.is_empty());
    vault.answer_the_one_open_ask();
    let (receipts, _) = vault.ticks_and_refusals(8);
    let fired: Vec<_> = receipts.iter().filter(|receipt| receipt.verb == verbs::PAY && receipt.end == ReceiptEnd::Applied).map(|receipt| receipt.changed.iter().filter(|key| of_the_pack_or_memory(key)).count()).collect();
    assert!(!fired.is_empty() && fired.iter().all(|rows| *rows == 0), "the firing ran after the yes and changed no row of the pack's or of Memory's: {receipts:?}");
    assert_eq!(read(&mut vault, &first).turns.len(), 1, "the observation stands");
    // The call of model.tag the Owner said yes to is the core's to run: it runs once, beside the person's call.
    assert_eq!(stored_in(&mut vault, &model::CALLS), 2);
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
    let landed: TurnOutput = vault.owner(verbs::TURN, &held(&first, model::TAGGER), home());
    assert_eq!(landed.outcome, Outcome::Saved);
    vault.ticks(8);
    let writers: Vec<_> = vault.stored_rows().into_iter().filter(|(_, row)| row.kind == kinds::OBSERVATION).map(|(_, row)| row.read::<RecordBody>().expect("a record of Memory's").writer.id).collect();
    vault.reopen();
    assert_eq!(writers, vec![owner.into()], "the record's writer is the person the Gate proved for the call");
    assert_eq!(stored_in(&mut vault, &model::CALLS), 0, "no tagger was called");
    // The next run of tag.remark: a tagger serves, and held tags are not its reading.
    vault.tick_after(86_400_000);
    vault.ticks(8);
    let envelope = read(&mut vault, &first).turns.remove(0).observation.envelope;
    assert_eq!((envelope.made_by, envelope.model.as_str()), (MadeBy::Tagger, model::TAGGER), "the tagger read the turn, and its observation replaced the held tags");
    assert_eq!(stored_in(&mut vault, &model::CALLS), 1);
}

/// FIX 11314 of the old `tagging/tags.rs`: a turn whose observation goes with an erase of talk it was shown is
/// owed its reading in the pass that hears the erase, not at the next daily run.
#[test]
fn a_later_turn_whose_observation_went_with_an_erase_of_earlier_talk_is_armed_in_the_pass_that_hears_the_erase() {
    let mut vault = vault();
    let (first, _) = turn_and_message(&mut vault, "t1", None, WORDS, home());
    vault.ticks(8);
    set(&mut vault, model::ANSWER, Value::Text(NO_SPANS.into()));
    let second = turn(&mut vault, "t2", Some(&first), "Jonas stayed for a week!");
    vault.ticks(8);
    assert_eq!(observations(&mut vault).len(), 2, "both are observed; the second was shown the first");
    let calls = stored_in(&mut vault, &model::CALLS);
    // The erase and the ticks that follow it, a second apart: no day passes, so no run of tag.remark.
    let receipts = vault.erase(&first, home());
    assert!(receipts.iter().all(|receipt| receipt.verb != verbs::REMARK), "tag.remark did not run");
    assert_eq!(observations(&mut vault).into_iter().map(|(key, _)| key).collect::<Vec<_>>(), vec![second.key.clone()], "the later turn is observed again, from the talk that stands");
    assert_eq!(read(&mut vault, &second).turns[0].state, Freshness::Current);
    assert_eq!(stored_in(&mut vault, &model::CALLS), calls + 1, "by one reading");
    assert!(armed(&mut vault).armed.is_empty());
}
