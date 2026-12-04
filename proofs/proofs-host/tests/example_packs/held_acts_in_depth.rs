//! HELD ACTS IN DEPTH, through the base host in a rooted vault (install, a member's call, the Owner's answers,
//! ticks), with the three packs of [`super::model_hub`]: a caller, a hub whose one-way verb calls its one-way
//! attempt, and a filler whose fill is one-way (the packs' needs TAG-N10, CHAN-R1, MR-5, H2D).

use super::home;
use super::library::{self, PageArgs};
use super::model_hub::{Ask, Reply, asker, hub, serving};
use core_gate::types::{CallAnswer, ReceiptEnd};
use core_pack_api::base::register::Name;
use proofs_host::{Build, LetIn, Vault};

/// A rooted vault with the caller, the hub and the filler `server` (its answer kept, or not), and a member.
fn vault(unkept: bool) -> (Vault, LetIn) {
    let (filler, body) = serving::filler("server", unkept);
    let build = Build::default().with_pack(asker::declaration(), asker::body()).with_pack(hub::declaration(), hub::body()).with_pack(filler.clone(), body).with_pack(library::declaration(), library::body());
    let mut vault = Vault::open(build);
    for declaration in [hub::declaration(), filler, asker::declaration(), library::declaration()] {
        vault.install(&declaration);
    }
    let bea = vault.let_in("Bea", Some(home()));
    (vault, bea)
}

fn ask(verb: Name, text: &str) -> Ask {
    Ask { verb, filler: Name::new("server"), text: text.into() }
}

/// How many requests the filler served: the request that leaves, counted by the filler itself. Read after a close;
/// the vault is opened again.
fn served(vault: &mut Vault) -> u64 {
    let count = vault.rows_of::<u64>(&serving::served("server")).into_iter().sum();
    vault.reopen();
    count
}

/// Piece 0 (the second reading of the run before, its line of `called_by_a_body` at a resume): a body's inner call
/// that was held and runs after the Owner's yes is still told it was called by a body, so an "Owner only" verb and
/// the refusal of an invitation by a link are not passed by a held inner call that runs later.
#[test]
fn a_held_inner_call_that_runs_after_the_owners_yes_is_still_called_by_a_body() {
    let (mut vault, bea) = vault(false);
    let answer = vault.call_as(&bea.key, asker::ASK, &ask(hub::NOTE, "a heron"), home());
    assert!(matches!(answer, CallAnswer::Held { .. }), "the caller waits on the hub's one-way verb: {answer:?}");
    vault.confirm_the_one_open_ask();
    let replies = vault.rows_of::<Reply>(&asker::REPLIES);
    assert_eq!(replies, vec![Reply { answer: "a heron".into(), by_a_body: vec![true] }], "inside the run after the yes, the inner act is still called by a body");
}

/// TAG-N10 with CHAN-R1 (ruling R1): the Owner's yes to the hub's held verb covers the one-way attempt its own body
/// calls and the one-way fill below that, for the same request: ONE ask, one request served, and the caller's act
/// ends done with the answer.
#[test]
fn one_yes_to_a_held_model_call_covers_its_own_one_way_attempt_and_fill_and_the_caller_gets_the_answer() {
    let (mut vault, bea) = vault(false);
    let answer = vault.call_as(&bea.key, asker::ASK, &ask(hub::TAG, "a kestrel"), home());
    assert!(matches!(answer, CallAnswer::Held { .. }), "the caller waits on the hub's held verb: {answer:?}");
    assert_eq!(vault.open_asks().len(), 1, "one ask: the hub's verb");
    let receipts = vault.confirm_the_one_open_ask();
    let (_, refusals) = vault.ticks_and_refusals(4);
    assert!(vault.open_asks().is_empty(), "no second ask after the one yes: {receipts:?} {refusals:?}");
    assert_eq!(served(&mut vault), 1, "one request served for one yes");
    let replies = vault.rows_of::<Reply>(&asker::REPLIES);
    assert_eq!(replies, vec![Reply { answer: "server served: a kestrel".into(), by_a_body: vec![true, true, true] }], "the caller's act ends done with the answer: {receipts:?}");
    let applied = |verb: &Name| receipts.iter().filter(|r| &r.verb == verb && r.end == ReceiptEnd::Applied).count();
    assert_eq!((applied(&hub::TAG), applied(&asker::ASK)), (1, 1), "the held verb and the act that waited on it are applied once: {receipts:?}");
}

/// The twin (ruling R1, "anything else below asks again", and R2): an act of ANOTHER class below the yes is held
/// again; the act above it, itself run after a yes, WAITS on it (no `gate.nested_act_held`), nothing is served before
/// the second yes, and after the yeses the caller gets the answer of one request: the send's answer is not kept, and
/// it is handed once to the hub's verb that waited on it, two deep (H2D).
#[test]
fn an_act_of_another_class_below_the_yes_asks_again_and_the_act_above_it_waits() {
    let (mut vault, bea) = vault(false);
    let answer = vault.call_as(&bea.key, asker::ASK, &ask(hub::TAG_SENDING, "a wren"), home());
    assert!(matches!(answer, CallAnswer::Held { .. }), "the caller waits: {answer:?}");
    let (first, refusals) = vault.confirm_every_open_ask();
    assert!(refusals.is_empty() && first.iter().all(|r| r.end != ReceiptEnd::Refused), "no level is refused for the depth: {first:?} {refusals:?}");
    assert_eq!(vault.open_asks().len(), 1, "the send below asks again: {first:?}");
    assert_eq!(served(&mut vault), 0, "nothing is served before its own yes");
    for _ in 0..3 {
        if vault.open_asks().is_empty() {
            break;
        }
        vault.confirm_every_open_ask();
    }
    assert_eq!(served(&mut vault), 1, "one request served");
    let replies = vault.rows_of::<Reply>(&asker::REPLIES);
    assert_eq!(replies.iter().map(|r| r.answer.as_str()).collect::<Vec<_>>(), vec!["server served: a wren"], "the caller's act ends done with the answer");
}

/// Four rounds of the core's tries of queued work, each past the wait between two tries; a try may fail only
/// because it met a held act (a try cannot wait).
fn tries(vault: &mut Vault) {
    for _ in 0..4 {
        vault.machine.later(core_pack_api::decls::schedule::RETRY_FIRST_MS * 8);
        let (_, refusals) = vault.ticks_and_refusals(4);
        assert!(refusals.iter().all(|r| r.word == Name::new("gate.work_entry_guarded")), "no other refusal: {refusals:?}");
    }
}

/// DISP-N4 (ruling R3): the held fill made by a try of a pack's work is found by the NEXT try of the same work for
/// the same request: a try that meets the held fill fails (a try cannot wait) and the core tries again, and every
/// later try finds the same held act, so ONE ask stands; after the one yes the request is served once and the next
/// try lands with its answer.
#[test]
fn the_next_try_of_a_packs_work_finds_the_held_fill_of_its_earlier_try_and_one_yes_serves_it_once() {
    let (mut vault, bea) = vault(false);
    let _: Reply = vault.done_by(Some(bea.key), asker::POST, &ask(hub::SERVE, "a plover"), home());
    tries(&mut vault);
    assert_eq!(vault.open_asks().len(), 1, "every try found the one held fill: one ask stands");
    assert_eq!(served(&mut vault), 0, "nothing served before the yes");
    vault.confirm_the_one_open_ask();
    tries(&mut vault);
    assert!(vault.open_asks().is_empty(), "no second ask after the yes");
    assert_eq!(served(&mut vault), 1, "one request served for one yes");
    let replies = vault.rows_of::<Reply>(&asker::REPLIES);
    assert_eq!(replies.iter().map(|r| r.answer.as_str()).collect::<Vec<_>>(), vec!["server served: a plover"], "the next try lands with the answer");
}

/// Ruling R3's other side (the second reading's LOW on `slot_base`: a later piece of work under the same key with
/// the same request bytes would find the earlier work's done fill and send nothing). Run makes no later piece: the
/// same key posted again after its work landed is the SAME work (`core_run::enqueue_pack_work`), so no try runs,
/// nothing is asked and nothing more is served; the one request was served once, after its one yes.
#[test]
fn the_same_key_posted_again_with_the_same_request_after_its_work_landed_is_the_same_work_and_nothing_more_is_served() {
    let (mut vault, bea) = vault(false);
    let _: Reply = vault.done_by(Some(bea.key), asker::POST, &ask(hub::SERVE, "a tern"), home());
    tries(&mut vault);
    vault.confirm_the_one_open_ask();
    tries(&mut vault);
    assert_eq!(served(&mut vault), 1, "the first post: one request served after its yes");
    let _: Reply = vault.done_by(Some(bea.key), asker::POST, &ask(hub::SERVE, "a tern"), home());
    let (receipts, refusals) = vault.ticks_and_refusals(4);
    tries(&mut vault);
    assert!(receipts.iter().all(|r| r.verb != Name::new("gate.pack_work")) && refusals.is_empty(), "no try of a second piece of work: {receipts:?} {refusals:?}");
    assert!(vault.open_asks().is_empty(), "nothing is asked");
    assert_eq!(served(&mut vault), 1, "nothing more is served");
}

/// H2D and MR-5 (ruling R2): THREE levels below a try of a pack's work. The try calls the hub's held verb, whose body
/// calls the hub's send (another class, its answer NOT kept), whose fill is held in turn. Each level waits on the one
/// below; every try meets the same held chain and fails; after each yes the levels run again once, innermost first,
/// the send's unkept answer is handed ONCE to the level above it, one request is served, and the next try lands with
/// the answer.
#[test]
fn three_levels_below_a_try_wait_and_after_the_yeses_one_request_is_served_and_the_try_gets_the_answer() {
    let (mut vault, bea) = vault(false);
    let _: Reply = vault.done_by(Some(bea.key), asker::POST, &ask(hub::TAG_SENDING, "a curlew"), home());
    tries(&mut vault);
    for yes in 0..3 {
        assert_eq!(vault.open_asks().len(), 1, "one ask at a time: yes {yes}");
        assert_eq!(served(&mut vault), 0, "nothing served before the last yes: yes {yes}");
        let (_, refusals) = vault.confirm_every_open_ask();
        assert!(refusals.iter().all(|r| r.word == Name::new("gate.work_entry_guarded")), "no level is refused: {refusals:?}");
        tries(&mut vault);
    }
    assert!(vault.open_asks().is_empty(), "no ask after the third yes");
    // The wait between two tries grew with every try that met the held chain: the next try comes within the cap.
    vault.machine.later(3_600_000);
    vault.ticks(4);
    assert_eq!(served(&mut vault), 1, "one request served");
    let replies = vault.rows_of::<Reply>(&asker::REPLIES);
    assert_eq!(replies, vec![Reply { answer: "server served: a curlew".into(), by_a_body: vec![true, true, true] }], "the try lands with the answer handed up through every level");
}

/// GPU-N1 (rulings R1, R2): a nested call of a pack's OWN one-way verb from the pack's own job. The hub's job,
/// fired for a member's order, calls the hub's attempt: it is held for its ask and the firing waits; after the one
/// yes the attempt runs, its one-way fill goes under the same yes, one request is served and the firing ends done
/// with the answer (no `gate.nested_act_held`).
#[test]
fn a_packs_own_job_that_calls_its_own_one_way_verb_waits_and_one_yes_carries_the_order_out() {
    let (mut vault, bea) = vault(false);
    let _: Reply = vault.done_by(Some(bea.key), hub::ORDER, &ask(hub::ATTEMPT, "a lapwing"), home());
    vault.ticks(4);
    assert_eq!(vault.open_asks().len(), 1, "the job's call of the hub's attempt asks once");
    vault.confirm_the_one_open_ask();
    assert!(vault.open_asks().is_empty(), "no second ask for the attempt's fill");
    assert_eq!(served(&mut vault), 1, "one request served");
    let carried_out = vault.rows_of::<Reply>(&hub::CARRIED_OUT);
    assert_eq!(carried_out, vec![Reply { answer: "server served: a lapwing".into(), by_a_body: vec![true, true] }], "the firing ends done with the answer");
}

const WORDS: &[u8] = b"zebra-quartz";

/// Ruling R4 at depth THREE: Bea quotes a page through the hub's verb whose send (another class) is held after the
/// first yes, so the quote waits on the hub's verb, which waits on the held send. The Owner then erases the page,
/// or redacts it: every level ends (the held send dropped, both waiting acts with it), nothing the Gate keeps holds
/// the page's words, no ask is open, and a later yes to whatever asks serves nothing.
fn erased_or_redacted_at_depth_three(redacts: bool) {
    let (mut vault, bea) = vault(false);
    let page: core_pack_api::base::fingerprint::Id = vault.done_by(Some(bea.key), library::verbs::ADD_PAGE, &PageArgs { text: "the owl said zebra-quartz".into() }, home());
    let answer = vault.call_as(&bea.key, asker::QUOTE, &asker::Quote { verb: hub::TAG_SENDING, filler: Name::new("server"), page }, home());
    assert!(matches!(answer, CallAnswer::Held { .. }), "the quote waits: {answer:?}");
    vault.confirm_every_open_ask();
    assert_eq!(vault.open_asks().len(), 1, "the send three deep is held after the first yes");
    let before: Vec<String> = vault.tables_holding(WORDS).into_iter().filter(|table| table.starts_with("gate.held") || table.starts_with("gate.waiting")).collect();
    vault.reopen();
    assert!(before.iter().any(|t| t.starts_with("gate.held")) && before.iter().any(|t| t.starts_with("gate.waiting")), "before: the held send and the waiting acts keep the words: {before:?}");
    let key = core_pack_api::rows::memory::record_key(core_pack_api::rows::memory::RecordId(page));
    match redacts {
        false => vault.erase_confirmed(&key, home()),
        true => {
            let redaction = core_gate::core_body::part_a::memory::Redaction { key, text: "taken back".into() };
            let frame = core_pack_api::ActInput { place: Some(home()), args: postcard::to_allocvec(&redaction).expect("plain data"), ..core_pack_api::ActInput::default() };
            let redacted = vault.owner_frame(core_gate::core_body::part_a::memory::REDACT, frame, home());
            vault.done_or_confirmed(redacted, &core_gate::core_body::part_a::memory::REDACT);
        }
    }
    vault.ticks_and_refusals(8);
    let kept: Vec<(String, String)> = vault.stored_rows().into_iter().filter(|(key, _)| key.table.as_str().starts_with("gate.held") || key.table.as_str().starts_with("gate.waiting")).map(|(key, row)| (key.table.to_string(), row.kind.to_string())).collect();
    let words = vault.tables_holding(WORDS).into_iter().filter(|table| table.starts_with("gate.")).collect::<Vec<_>>();
    vault.reopen();
    assert_eq!(kept, Vec::<(String, String)>::new(), "no held or waiting act stands at any depth");
    assert_eq!(words, Vec::<String>::new(), "no table of the Gate keeps the page's words");
    assert!(vault.open_asks().is_empty(), "the ask of the held send is withdrawn");
    vault.confirm_every_open_ask();
    assert_eq!(served(&mut vault), 0, "nothing is served");
    assert!(vault.rows_of::<Reply>(&asker::REPLIES).is_empty(), "the quote is not done");
}

/// Piece 0 of c-gate-16b (MR13C-1, tagging's depth): the same quote three deep, and the Owner says yes to the
/// held send (and to every ask after it) instead of erasing the page. The page reached the inner acts through the
/// request of the act that read it; the kept answer of the inner act that is done is judged by the view that served
/// the page, not by the inner act's own: the quote ends done with the answer, once.
#[test]
fn a_quote_of_a_read_page_three_deep_gets_its_answer_after_the_yeses() {
    let (mut vault, bea) = vault(false);
    let page: core_pack_api::base::fingerprint::Id = vault.done_by(Some(bea.key), library::verbs::ADD_PAGE, &PageArgs { text: "the owl said zebra-quartz".into() }, home());
    let answer = vault.call_as(&bea.key, asker::QUOTE, &asker::Quote { verb: hub::TAG_SENDING, filler: Name::new("server"), page }, home());
    assert!(matches!(answer, CallAnswer::Held { .. }), "the quote waits: {answer:?}");
    vault.confirm_every_open_ask();
    assert_eq!(vault.open_asks().len(), 1, "the send three deep is held after the first yes");
    let mut refused = Vec::new();
    for _ in 0..3 {
        refused.extend(vault.confirm_every_open_ask().1);
        refused.extend(vault.ticks_and_refusals(4).1);
    }
    assert!(refused.is_empty(), "no level is refused: {refused:?}");
    assert!(vault.open_asks().is_empty(), "every ask is answered");
    let replies = vault.rows_of::<Reply>(&asker::REPLIES);
    assert_eq!(replies.len(), 1, "the quote is done once: {replies:?}");
    assert!(replies[0].answer.starts_with("server served"), "with the answer: {replies:?}");
    assert_eq!(served(&mut vault), 1, "one request served");
}

#[test]
fn an_erase_of_a_read_page_ends_every_held_and_waiting_act_three_deep_and_its_words_go() {
    erased_or_redacted_at_depth_three(false);
}

#[test]
fn a_redaction_of_a_read_page_ends_every_held_and_waiting_act_three_deep_and_its_words_go() {
    erased_or_redacted_at_depth_three(true);
}

/// The twin of TAG-N10 inside one run (ruling R1, "one ask for one request"): a held verb whose body makes TWO
/// one-way attempts for two requests. The yes covers the first; the second is another request and asks again, the
/// verb above waits on it, and after the second yes both are served once and the caller gets both answers.
#[test]
fn one_yes_covers_one_attempt_and_a_second_attempt_for_another_request_asks_again() {
    let (mut vault, bea) = vault(false);
    let answer = vault.call_as(&bea.key, asker::ASK, &ask(hub::TAG_TWICE, "a stint"), home());
    assert!(matches!(answer, CallAnswer::Held { .. }), "the caller waits: {answer:?}");
    vault.confirm_the_one_open_ask();
    assert_eq!(vault.open_asks().len(), 1, "the second attempt asks again");
    assert_eq!(served(&mut vault), 1, "the first attempt was served under the first yes");
    vault.confirm_the_one_open_ask();
    assert!(vault.open_asks().is_empty(), "no third ask");
    assert_eq!(served(&mut vault), 2, "each request served once");
    let replies = vault.rows_of::<Reply>(&asker::REPLIES);
    assert_eq!(replies.iter().map(|r| r.answer.as_str()).collect::<Vec<_>>(), vec!["server served: a stint | server served: a stint again"], "the caller gets both answers");
}
