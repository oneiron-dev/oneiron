//! THE DEFAULT POLICY (no row of the Owner's that lets reversible work go unasked): the work `fold.write` makes no
//! held call; its act `fold.land` is asked first (it names no row), then the writer's paid call it makes (it names
//! every row its request is made from). Each try walks the attempts from the first, so a held attempt is found
//! again and no ask opens while one waits.

use crate::set_up::{home, log, run};
use crate::writer::{Heard, MORE, NOTE, Replies, TEXTS, epoch_spans, epochs, vault_with_a_writer_that_asks};
use core_pack_api::ActInput;
use core_pack_api::base::register::Name;
use pack_context_folding::forms::{CompactArgs, CompactAsked};
use pack_context_folding::{kinds, verbs};
use pack_model_routing::forms::Part;
use proofs_host::Vault;
use std::collections::BTreeMap;

/// The work's tries through many of the core's back-offs (each up to its cap of an hour): what a try after a
/// guarded one asks is what these ticks would show.
fn through_back_offs(vault: &mut Vault) {
    for _ in 0..6 {
        vault.machine.later(3_600_000);
        let _ = vault.ticks_and_refusals(3);
    }
}

/// The ids of the asks open now, added to `seen`.
fn look(vault: &mut Vault, seen: &mut std::collections::BTreeSet<String>) {
    seen.extend(vault.open_asks().iter().map(|ask| format!("{:?}", ask.ask)));
}

/// [`through_back_offs`], reading the open asks after every tick.
fn through_back_offs_looking(vault: &mut Vault, seen: &mut std::collections::BTreeSet<String>) {
    for _ in 0..6 {
        vault.machine.later(3_600_000);
        for _ in 0..3 {
            let _ = vault.ticks_and_refusals(1);
            look(vault, seen);
        }
    }
}

fn heard_count(heard: &Heard) -> usize {
    heard.lock().unwrap().len()
}

/// THE READING'S HIGH: a writer whose first summary fails its check. Attempt 1 is asked twice (the land act, then
/// its paid call); its answer is received and fails; the work's next try walks attempt 1 (its kept `Again`) and
/// calls attempt 2, asked twice too. Through many back-offs between the yeses the count of open asks never passes
/// one, and no attempt is asked again: FOUR asks for the fold, and the hub's stand-in hears exactly the two
/// requests whose answers the land acts received. The epoch lands and no ask is left open or in flight.
#[test]
fn under_the_default_policy_a_retry_after_a_failed_check_asks_twice_an_attempt_and_never_while_one_waits() {
    let (mut vault, heard) = vault_with_a_writer_that_asks(Replies::TooShortOnce);
    let turns = log(&mut vault, &TEXTS, home());
    let _: CompactAsked = vault.owner(verbs::COMPACT, &CompactArgs { run: run(), turns, note: Some(NOTE.into()) }, home());
    // (the readings' LOW) Every ask the Gate opens is seen: the open asks are read after EVERY tick, so an ask that
    // opens and closes between two checks is counted too.
    let mut seen = std::collections::BTreeSet::new();
    for _ in 0..4 {
        let _ = vault.ticks_and_refusals(1);
        look(&mut vault, &mut seen);
    }
    let mut asked_before_landing = 0;
    for attempt in 1..=2 {
        through_back_offs_looking(&mut vault, &mut seen);
        assert_eq!(vault.open_asks().len(), 1, "attempt {attempt}: one ask open through the back-offs: {:?}", vault.open_asks());
        yes_to_the_land_act(&mut vault);
        look(&mut vault, &mut seen);
        assert_eq!(vault.open_asks().len(), 1, "attempt {attempt}: its paid call waits");
        through_back_offs_looking(&mut vault, &mut seen);
        assert_eq!(vault.open_asks().len(), 1, "attempt {attempt}: no new ask while its paid call waits: {:?}", vault.open_asks());
        vault.answer_the_one_open_ask();
        if attempt == 2 {
            asked_before_landing = seen.len();
        }
        through_back_offs_looking(&mut vault, &mut seen);
        assert_eq!(heard_count(&heard), attempt, "attempt {attempt}: one paid request, its answer received");
    }
    through_back_offs(&mut vault);
    assert_eq!((asked_before_landing, heard_count(&heard)), (4, 2), "four distinct asks opened, two an attempt; the paid requests are the attempts answered");
    assert_eq!(epochs(&mut vault), 1, "attempt 2's summary landed");
    assert_eq!(crate::set_up::asks_and_notes_left(&mut vault), 0, "no ask in flight");
    // The owed board fold of the folded frames is held for the Owner's word (the board's G10): its yes sends nothing.
    vault.answer_the_one_open_ask();
    through_back_offs(&mut vault);
    assert_eq!(heard_count(&heard), 2, "no request after the landing");
    assert!(vault.open_asks().is_empty(), "no ask left open: {:?}", vault.open_asks());
}

/// THE READING'S HIGH, the bound: with `fold.tries` 3 (the default) and a writer whose every summary fails, three
/// attempts are asked (two asks each) and three paid requests heard; then the fold is given up, its ask answered,
/// nothing landed, and no fourth attempt is ever asked through many back-offs.
#[test]
fn under_the_default_policy_fold_tries_bounds_the_attempts_asked_and_no_ask_is_left_open() {
    let (mut vault, heard) = vault_with_a_writer_that_asks(Replies::TooShort);
    let turns = log(&mut vault, &TEXTS, home());
    let _: CompactAsked = vault.owner(verbs::COMPACT, &CompactArgs { run: run(), turns, note: Some(NOTE.into()) }, home());
    let _ = vault.ticks_and_refusals(4);
    for attempt in 1..=3 {
        through_back_offs(&mut vault);
        yes_to_the_land_act(&mut vault);
        vault.answer_the_one_open_ask();
        through_back_offs(&mut vault);
        assert_eq!(heard_count(&heard), attempt, "attempt {attempt}: one paid request");
    }
    through_back_offs(&mut vault);
    through_back_offs(&mut vault);
    assert_eq!(heard_count(&heard), 3, "three summaries asked, no fourth");
    // The last attempt gives the fold up `fold.kept_raw` (sentence 7's word) and the work ends on it.
    let kept_raw = vault.tables_holding(b"fold.kept_raw");
    vault.reopen();
    assert!(kept_raw.iter().any(|table| table == "run.try (run.try)"), "the work ended fold.kept_raw: {kept_raw:?}");
    assert!(vault.open_asks().is_empty(), "no ask left open: {:?}", vault.open_asks());
    assert_eq!(epochs(&mut vault), 0, "nothing landed");
    assert_eq!(crate::set_up::asks_and_notes_left(&mut vault), 0, "the fold's ask is answered");
}

/// THE DEFAULT POLICY, an erase BEFORE the yes to the land act: the one open ask is `fold.land`'s (the pack's own
/// reversible work; its ask names no row). A turn of the span erased before that yes: the land act reads its span
/// again, finds the turn gone and gives the fold up `fold.source_gone` before the writer's call, which is never
/// made: nothing is heard at the hub, no epoch lands, and the ask is answered (no ask stays in flight).
#[test]
fn an_erase_of_a_span_turn_before_the_yes_to_the_land_act_makes_no_writers_call_and_answers_its_ask() {
    let (mut vault, heard) = vault_with_a_writer_that_asks(Replies::Summary);
    let turns = log(&mut vault, &TEXTS, home());
    let _: CompactAsked = vault.owner(verbs::COMPACT, &CompactArgs { run: run(), turns: turns.clone(), note: Some(NOTE.into()) }, home());
    let (_, refusals) = vault.ticks_and_refusals(4);
    assert!(refusals.iter().all(|refusal| refusal.word.as_str() == "gate.work_entry_guarded"), "the land act is asked, not refused: {refusals:?}");
    assert_eq!(vault.open_asks().len(), 1, "the land act waits for the Owner's word");
    vault.erase_confirmed(&turns[1], home());
    vault.answer_the_one_open_ask();
    let _ = vault.ticks_and_refusals(8);
    through_back_offs(&mut vault);
    assert!(heard.lock().unwrap().is_empty(), "the writer's call was never made: {:?}", heard.lock().unwrap());
    assert_eq!(epochs(&mut vault), 0, "no epoch");
    assert_eq!(crate::set_up::asks_and_notes_left(&mut vault), 0, "the ask is answered: none stays in flight");
    assert!(!vault.tables_holding(b"fold.source_gone").is_empty(), "the land act gave the fold up by name");
    vault.reopen();
}

/// The pack's rows in `table`, by key.
fn keys_in(vault: &mut Vault, table: &Name) -> Vec<core_pack_api::rows::store::RowKey> {
    let keys = vault.stored_rows().into_iter().filter(|(_, row)| &row.kind == table).map(|(key, _)| key).collect();
    vault.reopen();
    keys
}

/// The rows the one open ask names, by key, with whose view froze each.
fn named_by_the_open_ask(vault: &mut Vault) -> Vec<(core_pack_api::rows::store::RowKey, Option<Name>, bool)> {
    let asks = vault.open_asks();
    assert_eq!(asks.len(), 1, "one open ask: {asks:?}");
    let mut named: Vec<_> = asks[0].named.iter().map(|row| (row.key.clone(), row.through.clone(), row.shown.is_some())).collect();
    named.sort();
    named
}

/// Under the default policy the work's act `fold.land` (the pack's own reversible work) is asked first: its ask names
/// no row and no money. The Owner says yes; the act runs and its writer's call is held for the second ask.
fn yes_to_the_land_act(vault: &mut Vault) {
    let asks = vault.open_asks();
    assert_eq!(asks.len(), 1, "the land act's ask: {asks:?}");
    assert!(asks[0].named.is_empty(), "the land act's ask names no row: {asks:?}");
    vault.answer_the_one_open_ask();
    let _ = vault.ticks_and_refusals(4);
}

/// The hub's fill turn at `place`, as the hub's names page spells its key.
fn fill_turn_at(place: &core_pack_api::rows::scope::Place) -> core_pack_api::rows::store::RowKey {
    core_pack_api::rows::store::RowKey::new(Name::new("model.fill"), postcard::to_allocvec(place).expect("plain data"))
}

/// The Owner's own call of the hub at home (a walk at the run's place).
fn the_owners_own_call_at_home(vault: &mut Vault) {
    use pack_model_routing::forms as hub;
    let request = serde_json::json!({ "from": 0, "through": 0, "pins": [], "note": "the Owner's own question" }).to_string();
    let asked = hub::CallAsked { bind: hub::Bind::Role("compaction".into()), messages: vec![hub::Message { role: hub::Role::User, parts: vec![Part::Text { text: request, signature: None }] }], tools: Vec::new(), params: BTreeMap::new(), schema: None, deadline: None, nobody_waits: false, voice: None };
    let _: hub::CallAnswered = vault.owner(pack_model_routing::verbs::GENERATE, &asked, home());
}

/// THE DEFAULT POLICY (the reading's HIGH): no paid request leaves whose answer nobody receives. The work's try
/// makes no held call; its act `fold.land` makes the writer's call and waits on it. The Owner is asked twice: first
/// for the land act (the pack's own reversible work; its ask names nothing), then for the writer's paid call, whose
/// ask names EVERY row its request is made from (the chief's rule of 03:45; landing 70): the span's turns and the
/// ask's own row (`fold.pending`), each at the version this body's view gave, and the hub's fill turn, frozen through
/// the hub's view. After the second yes ONE request is heard at the hub's stand-in, the land act receives its
/// unkept answer, and the epoch lands; no third ask opens for the writer.
#[test]
fn under_the_default_policy_the_writers_paid_call_is_asked_once_heard_once_and_its_answer_lands_the_epoch() {
    let (mut vault, heard) = vault_with_a_writer_that_asks(Replies::Summary);
    // A walk at home first: the fill turn stands at the ask, so the ask shows it frozen through the hub's view.
    the_owners_own_call_at_home(&mut vault);
    let turns = log(&mut vault, &TEXTS, home());
    let _: CompactAsked = vault.owner(verbs::COMPACT, &CompactArgs { run: run(), turns: turns.clone(), note: Some(NOTE.into()) }, home());
    let _ = vault.ticks_and_refusals(4);
    assert_eq!(heard.lock().unwrap().len(), 1, "no request before the Owner's word");
    yes_to_the_land_act(&mut vault);
    assert_eq!(heard.lock().unwrap().len(), 1, "no request before the yes to the paid call");
    let ask_rows: Vec<_> = keys_in(&mut vault, &kinds::RUN_STATE).into_iter().chain(keys_in(&mut vault, &kinds::PENDING)).collect();
    assert_eq!(ask_rows.len(), 2, "one ask in flight (its flight row), and its note's own row");
    let named = named_by_the_open_ask(&mut vault);
    let mut expected: Vec<_> = turns[..3].iter().chain(&ask_rows).map(|key| (key.clone(), None, true)).collect();
    expected.push((fill_turn_at(&home()), Some(Name::new("model")), false));
    expected.sort();
    assert_eq!(named, expected, "the ask shows the span's turns, the ask's row and its note's row at the versions shown, and the hub's fill turn");
    vault.answer_the_one_open_ask();
    let (_, refusals) = vault.ticks_and_refusals(8);
    assert_eq!(heard.lock().unwrap().len(), 2, "the Owner's own call, and ONE paid request under the yes: {refusals:?}");
    assert_eq!(epochs(&mut vault), 1, "the land act received the unkept answer and the epoch landed");
    assert!(vault.open_asks().iter().all(|ask| ask.named.iter().all(|row| row.key.table != kinds::PENDING && row.key.table != kinds::RUN_STATE)), "no second ask for the writer's call: {:?}", vault.open_asks());
}

/// The ask's NOTE row erased between the ask and the yes (an erase of a turn in the hot tail it was asked on takes
/// it; no turn of the span changes): the held call, which names that row, ends with it, so the Owner's ask closes
/// with no yes to give; no request leaves, no epoch lands, the work's next try answers the ask (no flight row stays)
/// and no ask opens again. (Without the
/// row in `binds` the core's rule on the rows a body read ended the call too; the name is what the ask shows.)
#[test]
fn a_held_writers_call_whose_asks_row_is_erased_before_the_yes_sends_no_request_and_lands_nothing() {
    let (mut vault, heard) = vault_with_a_writer_that_asks(Replies::Summary);
    let turns = log(&mut vault, &TEXTS, home());
    let _: CompactAsked = vault.owner(verbs::COMPACT, &CompactArgs { run: run(), turns: turns.clone(), note: Some(NOTE.into()) }, home());
    let _ = vault.ticks_and_refusals(4);
    yes_to_the_land_act(&mut vault);
    let ask_rows = keys_in(&mut vault, &kinds::PENDING);
    assert!(named_by_the_open_ask(&mut vault).iter().any(|(key, _, _)| key == &ask_rows[0]), "the held call names the note's row");
    vault.erase_confirmed(&turns[4], home());
    let _ = vault.ticks_and_refusals(6);
    through_back_offs(&mut vault);
    assert_eq!(crate::set_up::asks_and_notes_left(&mut vault), 0, "the erase took the note's row and the work's try the ask's: no ask stays in flight");
    assert!(vault.open_asks().is_empty(), "the held call ended with its named row: no yes is left to give: {:?}", vault.open_asks());
    let _ = vault.ticks_and_refusals(8);
    assert!(heard.lock().unwrap().is_empty(), "no request left with the ask's row erased since the ask: {:?}", heard.lock().unwrap());
    assert_eq!(epochs(&mut vault), 0, "no epoch");
    assert!(vault.open_asks().is_empty(), "no ask opened again: {:?}", vault.open_asks());
}

/// Another model call at the run's place between the ask and the yes, where the fill turn already stands (a walk
/// ran there before the ask): the walk puts no turn again, the named rows stand as shown, and the one yes serves
/// the writer's call with no second ask. (Where no turn stood at the ask, the first walk puts it: see the test
/// below.)
#[test]
fn another_model_call_at_the_place_between_the_ask_and_the_yes_where_the_fill_turn_stands_leaves_one_yes_serving() {
    let (mut vault, heard) = vault_with_a_writer_that_asks(Replies::Summary);
    the_owners_own_call_at_home(&mut vault);
    let turns = log(&mut vault, &TEXTS, home());
    let _: CompactAsked = vault.owner(verbs::COMPACT, &CompactArgs { run: run(), turns, note: Some(NOTE.into()) }, home());
    let _ = vault.ticks_and_refusals(4);
    yes_to_the_land_act(&mut vault);
    assert_eq!(vault.open_asks().len(), 1, "the writer's call waits for the Owner's word");
    the_owners_own_call_at_home(&mut vault);
    vault.answer_the_one_open_ask();
    let (_, refusals) = vault.ticks_and_refusals(8);
    assert_eq!(heard.lock().unwrap().len(), 3, "two calls of the Owner's own, and the writer's call under the one yes: {refusals:?}");
    assert!(vault.open_asks().is_empty(), "no second ask opened: {:?}", vault.open_asks());
}

/// A held writer's call names the hub's fill turn; the first walk at the place puts that turn while the call waits,
/// so the Gate ends the call `gate.envelope_changed` and NO request leaves. UNDER THE DEFAULT POLICY (the Owner said
/// yes to the land act and to the call) the land act that waited is told the call is not at hand and gives the fold
/// up `fold.writer_unreachable`; the work's next try reads that word, ends on it and answers the ask: nothing landed
/// and nothing was paid. The fold lands at the agent's
/// next ask ONLY under the Owner's row "reversible work never asks" (switched here with the Owner's own verb):
/// there the new fold asks nobody and lands, and the core's later tries of the ended work send nothing more.
#[test]
fn a_held_writers_call_the_gate_ended_sends_no_request_and_the_next_ask_lands_under_the_owners_row() {
    let (mut vault, heard) = vault_with_a_writer_that_asks(Replies::Summary);
    let turns = log(&mut vault, &TEXTS, home());
    let _: CompactAsked = vault.owner(verbs::COMPACT, &CompactArgs { run: run(), turns: turns.clone(), note: Some(NOTE.into()) }, home());
    let _ = vault.ticks_and_refusals(4);
    yes_to_the_land_act(&mut vault);
    assert_eq!(vault.open_asks().len(), 1, "the writer's call waits for the Owner's word");
    // The Owner's own call of the hub at home: the first walk there puts the fill turn.
    the_owners_own_call_at_home(&mut vault);
    vault.answer_the_one_open_ask();
    let _ = vault.ticks_and_refusals(8);
    let ended = vault.tables_holding(b"gate.envelope_changed");
    vault.reopen();
    assert!(ended.iter().any(|table| table == "gate.receipt (gate.receipt)"), "the held call ended by its named row: {ended:?}");
    assert_eq!(heard.lock().unwrap().len(), 1, "only the Owner's own call: the yes sent no request");
    through_back_offs(&mut vault);
    assert_eq!(crate::set_up::asks_and_notes_left(&mut vault), 0, "the land act gave the fold up and the work's try answered its ask");
    let ended = vault.tables_holding(b"fold.writer_unreachable");
    assert!(ended.iter().any(|table| table == "run.try (run.try)"), "the work ended on the land act's word: {ended:?}");
    vault.reopen();
    assert_eq!(epochs(&mut vault), 0, "nothing landed");
    assert!(vault.open_asks().is_empty(), "no ask stays open: {:?}", vault.open_asks());
    vault.never_ask_for_reversible_work();
    let _: CompactAsked = vault.owner(verbs::COMPACT, &CompactArgs { run: run(), turns, note: Some(NOTE.into()) }, home());
    let _ = vault.ticks_and_refusals(8);
    assert_eq!(epoch_spans(&mut vault), vec![(1, 0, 2)], "the agent's next ask landed the fold under the Owner's row");
    let _ = vault.tick_after(61_000);
    let _ = vault.ticks_and_refusals(8);
    assert!(vault.open_asks().is_empty(), "no ask opened again");
    assert_eq!(heard.lock().unwrap().len(), 2, "the Owner's own call and the fold's: the ended work sent nothing more");
}

/// The ask's flight rows of `fold.run_state` (the content-free row of each ask; its note's row is apart).
fn flight_rows(vault: &mut Vault) -> usize {
    crate::set_up::asks_left(vault)
}

/// The Owner's next ask under the default policy: the fold is owed again, its land act is asked (an ask that names
/// no row), and after the yes the writer's paid call is asked. Then the Owner's yes to that call: what the hub hears,
/// whether an epoch lands, and the words the ticks refused with are handed back for the door to assert.
fn the_owners_next_fold_is_asked_again_and_given_the_yes(vault: &mut Vault, turns: Vec<core_pack_api::rows::store::RowKey>) -> Vec<String> {
    let _: CompactAsked = vault.owner(verbs::COMPACT, &CompactArgs { run: run(), turns, note: Some(NOTE.into()) }, home());
    let _ = vault.ticks_and_refusals(4);
    yes_to_the_land_act(vault);
    assert_eq!(vault.open_asks().len(), 1, "the writer's paid call of the next fold is asked: {:?}", vault.open_asks());
    vault.answer_the_one_open_ask();
    let (_, refusals) = vault.ticks_and_refusals(8);
    refusals.iter().map(|refusal| refusal.to_string()).collect()
}

/// A turn of the span CHANGED between the ask and the yes (the core's `memory.redact` changes the record in place, it
/// is not erased): the writer's held call names that turn at the version shown, so the Gate ends it and its ask goes.
/// Nothing is heard at the hub, no epoch lands, and the Owner's ask goes; the core's later tries, through many
/// back-offs, send nothing and ask nobody. The ask's flight row is written from nothing, so the redaction seals none
/// of it: the work's give-up takes it, NO flight row is left, and the Owner's NEXT `fold.compact` owes the fold
/// again, asked as every fold is; its note is written from the turns it was asked on, the redacted one too, so the
/// core seals it, and the next fold goes without a note: one request heard, epoch 1.
#[test]
fn a_turn_of_the_span_redacted_between_the_ask_and_the_yes_sends_no_request_lands_nothing_and_the_next_fold_lands_without_its_sealed_note() {
    use core_gate::core_body::part_a::memory::{REDACT, Redaction};
    let (mut vault, heard) = vault_with_a_writer_that_asks(Replies::Summary);
    let turns = log(&mut vault, &TEXTS, home());
    let _: CompactAsked = vault.owner(verbs::COMPACT, &CompactArgs { run: run(), turns: turns.clone(), note: Some(NOTE.into()) }, home());
    let _ = vault.ticks_and_refusals(4);
    yes_to_the_land_act(&mut vault);
    assert!(named_by_the_open_ask(&mut vault).iter().any(|(key, _, _)| key == &turns[1]), "the held call names the turn");
    // The Owner's words in the turn's place, about as long as the words taken back, so the next fold's span keeps
    // its size and the stand-in writer's summary fits its budget.
    let redaction = Redaction { key: turns[1].clone(), text: "the Owner took this turn back and it is not to be quoted in any summary of the log".into() };
    let redacted = vault.owner_frame(REDACT, ActInput { place: Some(home()), args: postcard::to_allocvec(&redaction).expect("plain data"), ..ActInput::default() }, home());
    vault.done_or_confirmed(redacted, &REDACT);
    let _ = vault.confirm_every_open_ask();
    let _ = vault.ticks_and_refusals(8);
    through_back_offs(&mut vault);
    assert!(heard.lock().unwrap().is_empty(), "no request left with a turn changed since the ask: {:?}", heard.lock().unwrap());
    assert_eq!(epochs(&mut vault), 0, "no epoch");
    assert!(vault.open_asks().is_empty(), "the Owner's ask went with the change: no yes is left to give: {:?}", vault.open_asks());
    let _ = vault.tick_after(61_000);
    let _ = vault.ticks_and_refusals(8);
    assert!(heard.lock().unwrap().is_empty(), "the core's later try sent nothing either");
    assert!(vault.open_asks().is_empty(), "and opened no ask again: {:?}", vault.open_asks());
    assert_eq!(flight_rows(&mut vault), 0, "no flight row is left: the fold of the run is not in flight");
    // The Owner's NEXT ask: it is owed, its land act asked, its writer's call asked, and the Owner says yes.
    let words = the_owners_next_fold_is_asked_again_and_given_the_yes(&mut vault, turns.clone());
    // THE ROOT, read in the stored rows: the next ask's note row stands, and its lineage names the redacted turn (the
    // note is written from the turns the ask was made on). The core seals a row written from a redacted source for
    // every reader (Memory's lineage, ME-13), so the fold's work is not shown the note: its request goes WITHOUT one,
    // as a fold whose note is no longer shown goes (NOTES.md, sentence 3).
    let note_rows: Vec<_> = vault.stored_rows().into_iter().filter(|(key, _)| key.table == kinds::PENDING && key.key.starts_with(b"note/")).map(|(key, _)| key).collect();
    vault.reopen();
    let redacted = postcard::to_allocvec(&turns[1]).expect("a row key encodes");
    let written_from_the_redacted_turn = vault.stored_rows().into_iter().filter(|(key, row)| row.kind == core_pack_api::rows::memory::KIND_LINEAGE && note_rows.iter().any(|note| postcard::to_allocvec(note).ok().as_deref() == Some(key.key.as_slice())) && row.body.windows(redacted.len()).any(|bytes| bytes == redacted.as_slice())).count();
    vault.reopen();
    assert_eq!(note_rows.len(), 2, "the first ask's note (sealed, for the Owner) and the next ask's stand: {note_rows:?}");
    assert_eq!(written_from_the_redacted_turn, 2, "both notes are written from the turns their asks were made on, the redacted one too");
    assert!(words.is_empty(), "nothing refused: {words:?}");
    let heard = heard.lock().unwrap().clone();
    assert_eq!(heard.len(), 1, "one request is heard, the next fold's: {heard:?}");
    assert!(heard[0].contains("\"note\":null"), "the work was not shown the sealed note: its request carries none: {heard:?}");
    for words in [TEXTS[1], NOTE] {
        assert!(!heard[0].contains(words), "no word of the redacted turn or of the note sealed with it is in the request: {heard:?}");
    }
    assert_eq!(epochs(&mut vault), 1, "the next fold lands epoch 1");
}

/// The same state, with an ERASE of a span turn while the paid call waits: no request, no epoch, no flight row, and
/// no row of the vault (the core's tables too: the held request, a handed answer, queued work) holds anything of the
/// turn or of the note made on it, both between the erase and the yes and after the yes.
#[test]
fn a_turn_of_the_span_erased_while_the_paid_call_waits_leaves_no_row_of_the_fold_holding_it_and_no_flight() {
    let (mut vault, heard) = vault_with_a_writer_that_asks(Replies::Summary);
    let turns = log(&mut vault, &TEXTS, home());
    let _: CompactAsked = vault.owner(verbs::COMPACT, &CompactArgs { run: run(), turns: turns.clone(), note: Some(NOTE.into()) }, home());
    let _ = vault.ticks_and_refusals(4);
    yes_to_the_land_act(&mut vault);
    vault.erase(&turns[1], home());
    for value in [TEXTS[1], NOTE] {
        let tables = vault.tables_holding(value.as_bytes());
        vault.reopen();
        assert!(tables.is_empty(), "no row of the vault holds {value:?} while the paid call waits for its yes: {tables:?}");
    }
    let _ = vault.confirm_every_open_ask();
    let _ = vault.ticks_and_refusals(8);
    through_back_offs(&mut vault);
    assert!(heard.lock().unwrap().is_empty(), "no request: {:?}", heard.lock().unwrap());
    assert_eq!(epochs(&mut vault), 0, "no epoch");
    assert_eq!(flight_rows(&mut vault), 0, "no flight row is left");
    for value in [TEXTS[1], NOTE] {
        let tables = vault.tables_holding(value.as_bytes());
        vault.reopen();
        assert!(tables.is_empty(), "no row of the vault holds {value:?} after the yes: {tables:?}");
    }
}

/// (the reading's LOW, owed_fold.rs 225 to 266) The writer's held call names every turn of the span READ, the turns
/// past the cut too: the budget its request carries is the share of all of them. The ask shows turns t0 to t7 (the
/// span before the hot tail), though the request folds t0 to t4 only; no turn of the hot tail is named.
#[test]
fn a_held_writers_call_names_the_turns_past_the_cut_its_budget_was_read_from() {
    let (mut vault, _heard) = vault_with_a_writer_that_asks(Replies::Summary);
    let silent: Vec<String> = (1..=60).map(|probe| format!("probe{probe}")).collect();
    let failed = format!("{}\nHost bridge call failed: no answer from {}\nretried the reading by hand and wrote the moisture down", TEXTS[2], silent.join(" "));
    let texts: Vec<&str> = [TEXTS[0], TEXTS[1], TEXTS[2], MORE[0], MORE[1], failed.as_str(), MORE[2], MORE[3], MORE[4], TEXTS[4]].into_iter().collect();
    let turns = log(&mut vault, &texts, home());
    let _: CompactAsked = vault.owner(verbs::COMPACT, &CompactArgs { run: run(), turns: turns.clone(), note: Some(NOTE.into()) }, home());
    let _ = vault.ticks_and_refusals(4);
    yes_to_the_land_act(&mut vault);
    let named: Vec<_> = named_by_the_open_ask(&mut vault).into_iter().map(|(key, _, _)| key).filter(|key| turns.contains(key)).collect();
    let mut expected = turns[..8].to_vec();
    expected.sort();
    assert_eq!(named, expected, "every turn of the span read is named, the turns past the cut too, and none of the hot tail");
}
