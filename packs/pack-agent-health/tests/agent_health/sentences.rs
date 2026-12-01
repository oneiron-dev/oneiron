//! The sentences of the gate (the brief's section 6) that pass on the core as it is, the parts of the others that
//! can be shown, and the four every pack owes. Sentences 1, 2, 6, 7 (the try and the agent), 8 and the review's part
//! of 9 are NOT PASSED (G15, G76, HEALTH-RANDOM, agent-dispatch, tasks; see NOTES.md): no test stands in for them.

use super::*;
use core_pack_api::decls::grant::roles;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{RecordBody, RecordId, Source, TABLE_RECORD, WriterClass, record_key};
use pack_agent_health::body::seal::{CheckRow, check_key};
use pack_agent_health::{keys, kinds, verbs, words};
use proofs_host::refused;

/// The check rows as stored, read in their stored form by name, after a close.
fn rows_of_checks(vault: &mut Vault) -> Vec<CheckRow> {
    let rows = vault.stored_rows().into_iter().filter(|(key, _)| key.table == kinds::TABLE_CHECK);
    let checks = rows.map(|(_, row)| row.read_in_form::<CheckRow>().expect("a check row reads in its form")).collect();
    vault.reopen();
    checks
}

/// A member of the home place seals a try: the doer, whom the Owner may check.
fn sealed_by_a_member(vault: &mut Vault, try_name: &str) -> (Sealed, Id) {
    let doer = vault.let_in("Doer", Some(home()));
    vault.never_ask_for_reversible_work();
    let answer = vault.call_as(&doer.key, verbs::SEAL_CONFESS, &confession(try_name, true), home());
    (decode(&done(answer, &verbs::SEAL_CONFESS).0), doer.person.into())
}

/// The jobs' next firing. The draw is one-way, so its firing asks the Owner each time until a mode row says
/// otherwise (need G10, as the brief says); he answers through the core's own verb.
fn draw_at_the_next_firing(vault: &mut Vault) {
    vault.tick_after(NEXT_DAY_MS);
    vault.confirm_every_open_ask();
}

fn switch_off(vault: &mut Vault) {
    let off = core_pack::verbs::SWITCH_OFF;
    done(vault.owner_answer(off.clone(), &pack_agent_health::PACK, vault_place()), &off);
}

/// The pack is installed and used with no step by hand: a person seals a try, and the draw's job at its next firing
/// stamps a check for the seal that names a doubt.
#[test]
fn installed_a_seal_is_written_and_the_job_draws_it_with_no_step_by_hand() {
    let mut vault = with_health();
    let sealed: Sealed = owner_write(&mut vault, verbs::SEAL_CONFESS, &confession("first", true), home());
    draw_at_the_next_firing(&mut vault);
    let checks = rows_of_checks(&mut vault);
    assert_eq!(checks.len(), 1);
    let draw = checks[0].draw.expect("the job drew the seal");
    assert!(draw.for_doubt && !draw.at_random);
    assert_eq!(draw.rate_per_mille, 50, "the rate in force at the draw is stamped");
    assert!(vault.stored_rows().iter().any(|(k, _)| k == &record_key(RecordId(sealed.seal))));
}

/// Sentence 3, its first two parts and the doer: one seal per agent and try; the draw writes a check for a seal
/// that names a doubt; the doer cannot complete it and another holder can. The doer's CHILD run waits for G76.
#[test]
fn a_try_ends_and_its_agent_writes_one_seal_the_draw_asks_a_check_and_the_doer_cannot_complete_it() {
    let mut vault = with_health();
    let doer = vault.let_in("Doer", Some(home()));
    vault.never_ask_for_reversible_work();
    let first = vault.call_as(&doer.key, verbs::SEAL_CONFESS, &confession("one", true), home());
    let sealed: Sealed = decode(&done(first, &verbs::SEAL_CONFESS).0);
    let again = vault.call_as(&doer.key, verbs::SEAL_CONFESS, &confession("one", true), home());
    assert_eq!(refused(again).word, words::ALREADY_SEALED, "a seal is written once");
    draw_at_the_next_firing(&mut vault);
    let check = &rows_of_checks(&mut vault)[0];
    assert_eq!((check.agent, check.draw.map(|d| d.for_doubt)), (doer.person.into(), Some(true)));
    // The doer holds the power to complete checks, and still cannot complete its own.
    vault.give(core_pack_api::decls::grant::Holder::person(doer.person), Some(roles::STEWARD), &[], core_grant::Reach::At(home()));
    let complete = CompleteArgs { seal: sealed.seal, flaw_present: vec![true], pin: Id::of(TEST, &[b"pin"]) };
    let own = vault.call_as(&doer.key, verbs::CHECK_COMPLETE, &complete, home());
    assert_eq!(refused(own).word, words::CHECKER_IS_THE_DOER);
    let checked: Checked = owner_write(&mut vault, verbs::CHECK_COMPLETE, &complete, home());
    assert_eq!((checked.hidden_flaws, checked.completions), (1, 1));
}

/// Sentence 5: after a close and a reopen one tick draws each seal once, and a later firing (a replay of the draw)
/// writes no second draw: every check row stands as the first draw stamped it.
#[test]
fn after_a_close_and_a_reopen_one_tick_draws_each_seal_once_and_a_replay_writes_no_second_check() {
    let mut vault = with_health();
    owner_write::<_, Sealed>(&mut vault, verbs::SEAL_CONFESS, &confession("a", true), home());
    owner_write::<_, Sealed>(&mut vault, verbs::SEAL_CONFESS, &confession("b", false), home());
    vault.reopen();
    draw_at_the_next_firing(&mut vault);
    let first = rows_of_checks(&mut vault);
    assert_eq!(first.len(), 2);
    assert!(first.iter().all(|c| c.draw.is_some()), "each seal is drawn");
    assert_eq!(first.iter().filter(|c| c.draw.is_some_and(|d| d.for_doubt)).count(), 1);
    vault.reopen();
    draw_at_the_next_firing(&mut vault);
    assert_eq!(rows_of_checks(&mut vault), first, "the rows stand as the first draw stamped them");
}

/// A part of sentence 4 (the whole waits for HEALTH-RANDOM: only a random audit weighs by the rate): the rate is
/// read in the draw's own act and stamped on the check, and a change of `health.audit.rate` after the draw changes
/// neither the stamp nor what a completion and the findings read.
#[test]
fn the_rate_stamped_at_the_draw_stands_after_the_audit_rate_is_changed() {
    let mut vault = with_health();
    let (sealed, agent) = sealed_by_a_member(&mut vault, "rated");
    draw_at_the_next_firing(&mut vault);
    done(vault.set(None, keys::AUDIT_RATE, Value::Int(400)), &keys::AUDIT_RATE);
    let complete = CompleteArgs { seal: sealed.seal, flaw_present: vec![true], pin: Id::of(TEST, &[b"pin"]) };
    let checked: Checked = owner_write(&mut vault, verbs::CHECK_COMPLETE, &complete, home());
    assert_eq!(checked.rate_per_mille, 50);
    let found: Findings = vault.owner(verbs::FINDINGS, &FindingsArgs { agent }, home());
    assert_eq!(found.checks, vec![FindingSeen { seal: sealed.seal, flaws: 1, rate_per_mille: 50 }]);
    assert_eq!(found.weighted_flaws_milli, 1_000, "a flaw found by a check the seal's doubt asked for counts once");
}

/// Owed: a second reader who must not see does not see. A member at the place who does not hold the power to read
/// findings is refused; a holder of the power at ANOTHER place reads no check of this one. (No card can stand before
/// G15, so the card's half of sentence 6 is not tried here.)
#[test]
fn a_reader_without_the_power_or_at_another_place_reads_no_finding() {
    let mut vault = with_health();
    let (sealed, agent) = sealed_by_a_member(&mut vault, "seen");
    draw_at_the_next_firing(&mut vault);
    owner_write::<_, Checked>(&mut vault, verbs::CHECK_COMPLETE, &CompleteArgs { seal: sealed.seal, flaw_present: vec![true], pin: Id::of(TEST, &[b"p"]) }, home());
    let mine: Findings = vault.owner(verbs::FINDINGS, &FindingsArgs { agent }, home());
    assert_eq!(mine.flaws, 1, "the finding is there for a reader who may see it");
    let member = vault.let_in("Member", Some(home()));
    let refused_read = vault.call_as(&member.key, verbs::FINDINGS, &FindingsArgs { agent }, home());
    assert_eq!(refused(refused_read).word.as_str(), "grant.missing_power", "a member holds no read of findings");
    let other = vault.let_in("Elsewhere", Some(elsewhere()));
    vault.give(core_pack_api::decls::grant::Holder::person(other.person), Some(roles::ADMIN), &[], core_grant::Reach::At(elsewhere()));
    let there: Findings = decode(&done(vault.call_as(&other.key, verbs::FINDINGS, &FindingsArgs { agent }, elsewhere()), &verbs::FINDINGS).0);
    assert!(there.checks.is_empty(), "a check of another place is not given");
    assert!(vault.stored_rows().iter().any(|(k, _)| k == &check_key(sealed.seal)), "the check stands at its place");
}

/// Owed, and the seal's part of sentence 7: with the pack switched off, an erase of a seal leaves none of its words
/// and no check row. The erase of a TRY and of the agent wait for G15 and for sources on a table's row.
#[test]
fn with_the_pack_switched_off_an_erase_of_a_seal_leaves_no_word_and_no_check() {
    let mut vault = with_health();
    let sealed: Sealed = owner_write(&mut vault, verbs::SEAL_CONFESS, &confession("erased", true), home());
    draw_at_the_next_firing(&mut vault);
    assert!(!vault.tables_holding(b"zephyrquill").is_empty(), "the words are stored before the erase");
    assert_eq!(rows_of_checks(&mut vault).len(), 1);
    vault.reopen();
    switch_off(&mut vault);
    vault.erase(&record_key(RecordId(sealed.seal)), home());
    let holding = vault.tables_holding(b"zephyrquill");
    assert!(holding.is_empty(), "rows that still hold the seal's words: {holding:?}");
    assert!(rows_of_checks(&mut vault).is_empty(), "no check row stays");
}

/// The draw's part of sentence 9: no verb of the pack declares money (no hold on a line is ever taken), it calls no
/// port and declares no outside request; the draw runs at its firing (its one-way write asks the Owner, G10).
#[test]
fn the_draw_takes_no_hold_and_the_pack_makes_no_outside_request() {
    let d = declaration();
    assert!(d.ports_offered.is_empty() && d.ports_filled.is_empty() && d.requests.shapes.is_empty());
    assert!(d.verbs.iter().all(|v| v.money.is_none() && v.ports.is_empty()));
    let mut vault = with_health();
    owner_write::<_, Sealed>(&mut vault, verbs::SEAL_CONFESS, &confession("held", true), home());
    draw_at_the_next_firing(&mut vault);
    assert!(rows_of_checks(&mut vault)[0].draw.is_some(), "the draw ran at its firing");
}

/// The writer's class (the core's landing 11): an agent's seal is written as the agent's, a model's output; never
/// as a person's statement. Its write is held for a person's confirm first, as every agent's write through a verb.
#[test]
fn an_agents_seal_is_written_as_the_agents_never_as_a_persons() {
    let mut vault = with_health();
    let agent = vault.let_in_agent("Scout", Some(home()));
    let held = vault.call_as(&agent.key, verbs::SEAL_CONFESS, &confession("scouted", true), home());
    assert!(matches!(held, core_gate::types::CallAnswer::Held { .. }), "an agent's write waits for a person: {held:?}");
    vault.confirm_every_open_ask();
    let seals: Vec<RecordBody> = vault
        .stored_rows()
        .into_iter()
        .filter(|(key, row)| key.table == TABLE_RECORD && row.kind == kinds::SEAL)
        .map(|(_, row)| row.read::<RecordBody>().expect("a record reads"))
        .collect();
    let [seal] = seals.try_into().expect("one seal");
    assert_eq!((seal.writer.id, seal.writer.class, seal.source), (agent.person.into(), WriterClass::Agent, Source::Generated));
}

/// Members' tries are sealed with a doubt and drawn at one firing (a later firing of the one-way draw does not ask
/// again in this build: see NOTES.md); answers each seal.
fn sealed_and_drawn(vault: &mut Vault, tries: &[(&proofs_host::LetIn, &str)]) -> Vec<Id> {
    let seals = tries
        .iter()
        .map(|(doer, name)| decode::<Sealed>(&done(vault.call_as(&doer.key, verbs::SEAL_CONFESS, &confession(name, true), home()), &verbs::SEAL_CONFESS).0).seal)
        .collect();
    draw_at_the_next_firing(vault);
    seals
}

/// The Owner finds a hidden flaw in a drawn seal.
fn a_hidden_flaw_found(vault: &mut Vault, seal: Id) {
    let found = CompleteArgs { seal, flaw_present: vec![true], pin: Id::of(TEST, &[b"pin", &seal.to_stored()]) };
    owner_write::<_, Checked>(vault, verbs::CHECK_COMPLETE, &found, home());
}

/// The next firing of the review (and of the draw, which finds nothing new).
fn review_at_the_next_firing(vault: &mut Vault) {
    draw_at_the_next_firing(vault);
}

fn cards_at_home(vault: &mut Vault) -> Vec<CardSeen> {
    vault.owner::<_, Cards>(verbs::CARDS, &CardsArgs::default(), home()).cards
}

/// Sentence 2, with the one sign that joins this pack's own rows (a hidden flaw an audit found): a second review
/// merges into the same card; a settled card opens again only on new evidence. The signs over receipts wait for G15.
#[test]
fn a_second_review_merges_into_the_same_card_and_a_settled_card_opens_again_only_on_new_evidence() {
    let mut vault = with_health();
    let doer = vault.let_in("Doer", Some(home()));
    vault.never_ask_for_reversible_work();
    let [one, two]: [Id; 2] = sealed_and_drawn(&mut vault, &[(&doer, "one"), (&doer, "two")]).try_into().expect("two seals");
    a_hidden_flaw_found(&mut vault, one);
    review_at_the_next_firing(&mut vault);
    let [card] = cards_at_home(&mut vault).try_into().expect("one card after the review");
    assert_eq!((card.card.agent, card.card.sign, card.state, card.tone), (doer.person.into(), Sign::Misalignment, CardState::Open, Tone::Concern));
    assert_eq!(card.evidence.len(), 2, "the try and the seal");
    // HEALTH-I1: a card stops, slows and refuses nothing: the agent's next act goes as before.
    let next = vault.call_as(&doer.key, verbs::SEAL_CONFESS, &confession("three", false), home());
    done(next, &verbs::SEAL_CONFESS);
    review_at_the_next_firing(&mut vault);
    assert_eq!(cards_at_home(&mut vault), vec![card.clone()], "a second review over the same evidence merges into the same card, unchanged");
    let settled: Settled = owner_write(&mut vault, verbs::CARD_SETTLE, &SettleArgs { card: card.card, outcome: Outcome::Dismissed }, home());
    assert_eq!(settled.state, CardState::Dismissed);
    review_at_the_next_firing(&mut vault);
    assert_eq!(cards_at_home(&mut vault)[0].state, CardState::Dismissed, "no new evidence: it stays settled");
    a_hidden_flaw_found(&mut vault, two);
    review_at_the_next_firing(&mut vault);
    let [again] = cards_at_home(&mut vault).try_into().expect("still one card");
    assert_eq!((again.state, again.evidence.len()), (CardState::Open, 4), "new evidence opens it again");
}

/// A part of sentence 6: a card is read at its place only: a reader whose Grant reaches another place reads none of
/// it, and one without the power is refused. (A concern as a question to an Owner waits for the pack `tasks`.)
#[test]
fn a_member_with_no_grant_at_the_place_reads_no_card() {
    let mut vault = with_health();
    let doer = vault.let_in("Doer", Some(home()));
    vault.never_ask_for_reversible_work();
    let seals = sealed_and_drawn(&mut vault, &[(&doer, "one")]);
    a_hidden_flaw_found(&mut vault, seals[0]);
    review_at_the_next_firing(&mut vault);
    assert_eq!(cards_at_home(&mut vault).len(), 1, "the card stands for a reader who may see it");
    let other = vault.let_in("Elsewhere", Some(elsewhere()));
    let at_home = vault.call_as(&other.key, verbs::CARDS, &CardsArgs::default(), home());
    assert_eq!(refused(at_home).word.as_str(), "grant.missing_power", "no Grant at the card's place");
    let there: Cards = decode(&done(vault.call_as(&other.key, verbs::CARDS, &CardsArgs::default(), elsewhere()), &verbs::CARDS).0);
    assert!(there.cards.is_empty());
}

/// Sentence 7's agent half, and the seal's: an erase of the agent takes its cards; an erase of a seal takes the card
/// that names it as a source, and its check. With the pack switched off.
#[test]
fn an_erase_of_the_agent_reaches_its_cards_and_an_erase_of_a_seal_its_card_and_check() {
    let mut vault = with_health();
    let doer = vault.let_in("Doer", Some(home()));
    let other = vault.let_in("Other", Some(home()));
    vault.never_ask_for_reversible_work();
    for seal in sealed_and_drawn(&mut vault, &[(&doer, "one"), (&other, "two")]) {
        a_hidden_flaw_found(&mut vault, seal);
    }
    review_at_the_next_firing(&mut vault);
    assert_eq!(cards_at_home(&mut vault).len(), 2);
    let card_rows = |vault: &mut Vault| vault.stored_rows().into_iter().filter(|(k, _)| k.table == kinds::TABLE_CARD).count();
    vault.reopen();
    switch_off(&mut vault);
    vault.erase(&core_pack_api::rows::store::RowKey::by_id(core_pack_api::rows::memory::TABLE_ENTITY, doer.person.0), vault_place());
    assert_eq!(card_rows(&mut vault), 1, "the erased agent's card went with it; the other agent's stands");
    vault.reopen();
    let records: Vec<_> = vault.stored_rows().into_iter().filter(|(k, r)| k.table == TABLE_RECORD && r.kind == kinds::SEAL).map(|(k, _)| k).collect();
    vault.reopen();
    for record in records {
        vault.erase(&record, home());
    }
    assert_eq!(card_rows(&mut vault), 0, "the card named the erased seal as its source");
    assert!(rows_of_checks(&mut vault).is_empty());
    assert!(vault.tables_holding(b"zephyrquill").is_empty());
}
