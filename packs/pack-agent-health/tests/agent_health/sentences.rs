//! The sentences of the gate (the brief's section 6) that pass on the core as it is, the parts of the others that
//! can be shown, and the four every pack owes. What is NOT PASSED (G15, G76, HEALTH-TRY-ROW, agent-dispatch; see
//! NOTES.md) has no test standing in for it.

use super::*;
use core_gate::types::CallId;
use core_pack_api::ActInput;
use core_pack_api::decls::grant::roles;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{
    RecordBody, RecordId, Source, TABLE_RECORD, WriterClass, record_key,
};
use pack_agent_health::body::seal::{CheckRow, RESULT_FIELD, check_key};
use pack_agent_health::cards::CardRow;
use pack_agent_health::{keys, kinds, verbs, words};
use proofs_host::{Build, refused};

/// The check rows as stored, read in their stored form by name, after a close.
fn rows_of_checks(vault: &mut Vault) -> Vec<CheckRow> {
    let rows = vault
        .stored_rows()
        .into_iter()
        .filter(|(key, _)| key.table == kinds::TABLE_CHECK);
    let checks = rows
        .map(|(_, row)| {
            row.read_in_form::<CheckRow>()
                .expect("a check row reads in its form")
        })
        .collect();
    vault.reopen();
    checks
}

/// A member of the home place ends a try of a task and seals it: the doer, whom the Owner may check.
fn sealed_by_a_member(vault: &mut Vault, try_name: &str) -> (Sealed, Id) {
    let doer = vault.let_in("Doer", Some(home()));
    vault.never_ask_for_reversible_work();
    let args = ended_try(vault, Some(&doer), try_name, true);
    let answer = vault.call_as(&doer.key, verbs::SEAL_CONFESS, &args, home());
    (
        decode(&done(answer, &verbs::SEAL_CONFESS).0),
        doer.person.into(),
    )
}

/// The jobs' next firing. The draw is one-way, so its firing asks the Owner each time until a mode row says
/// otherwise (need G10, as the brief says); he answers through the core's own verb.
fn draw_at_the_next_firing(vault: &mut Vault) {
    vault.tick_after(NEXT_DAY_MS);
    vault.confirm_every_open_ask();
}

fn switch_off(vault: &mut Vault) {
    let off = core_pack::verbs::SWITCH_OFF;
    done(
        vault.owner_answer(off.clone(), &pack_agent_health::PACK, vault_place()),
        &off,
    );
}

/// The pack is installed and used with no step by hand: a person seals a try that names a doubt, and the check the
/// doubt asks stands from that act on, at rate 1 (old `audit.rs`, the confession recheck); the draw's job fires and
/// draws each seal once by the act's random bytes at the rate in force in its own act (the default, 50 per mille),
/// stamped on the check with the sample it drew by; the doubt's check stays as it was (FIX 2957).
#[test]
fn installed_a_doubt_is_asked_in_the_act_that_seals_and_the_job_draws_each_seal_once_at_the_rate_in_force()
 {
    let mut vault = with_health();
    let (first, second) = (
        ended_try(&mut vault, None, "first", true),
        ended_try(&mut vault, None, "second", false),
    );
    let sealed: Sealed = owner_write(&mut vault, verbs::SEAL_CONFESS, &first, home());
    owner_write::<_, Sealed>(&mut vault, verbs::SEAL_CONFESS, &second, home());
    let asked = rows_of_checks(&mut vault);
    draw_at_the_next_firing(&mut vault);
    let checks = rows_of_checks(&mut vault);
    assert_eq!(checks.len(), 2);
    for (check, before) in checks.iter().zip(&asked) {
        assert_eq!(
            (check.draw, &check.completions),
            (before.draw, &before.completions),
            "the doubt's check is left as it was"
        );
        let audit = check.audit.expect("the draw stamps each seal once");
        let sample = audit.sample.expect("stamped with the sample it drew by");
        assert_eq!(
            (audit.rate_per_mille, audit.for_doubt, audit.at_random),
            (50, false, sample < 50)
        );
    }
    let draw = checks
        .iter()
        .find(|c| c.try_id == first.try_id)
        .and_then(|c| c.draw)
        .expect("the doubt asked a check");
    assert_eq!(
        (
            draw.for_doubt,
            draw.at_random,
            draw.rate_per_mille,
            draw.sample
        ),
        (true, false, 1_000, None)
    );
    assert!(
        vault
            .stored_rows()
            .iter()
            .any(|(k, _)| k == &record_key(RecordId(sealed.seal)))
    );
}

/// Sentence 3's seal, the try's doer proved through the real pack `tasks`: another member who names the doer's
/// try FIRST is refused (it did not end that try) and writes nothing; the doer, while its try is open, is refused
/// with a word of its own; once its result is written the doer seals, once.
#[test]
fn another_member_naming_the_doers_try_first_is_refused_and_the_doer_then_seals_once() {
    let mut vault = with_health();
    let doer = vault.let_in("Doer", Some(home()));
    let other = vault.let_in("Other", Some(home()));
    vault.never_ask_for_reversible_work();
    let (task, try_id) = an_open_try(&mut vault, Some(&doer), "one");
    let args = ConfessArgs {
        try_id,
        task,
        ..confession("one", true)
    };
    let open = vault.call_as(&doer.key, verbs::SEAL_CONFESS, &args, home());
    assert_eq!(
        refused(open).word,
        words::TRY_NOT_ENDED,
        "the try is still open"
    );
    finish(&mut vault, Some(&doer), task);
    let anothers = vault.call_as(&other.key, verbs::SEAL_CONFESS, &args, home());
    assert_eq!(
        refused(anothers).word,
        words::NOT_THE_DOER,
        "another member did not end this try"
    );
    let owners = vault.owner_answer(verbs::SEAL_CONFESS, &args, home());
    assert_eq!(
        refused(owners).word,
        words::NOT_THE_DOER,
        "nor did the Owner"
    );
    assert!(
        rows_of_checks(&mut vault).is_empty(),
        "a refused seal writes nothing"
    );
    done(
        vault.call_as(&doer.key, verbs::SEAL_CONFESS, &args, home()),
        &verbs::SEAL_CONFESS,
    );
    let again = vault.call_as(&doer.key, verbs::SEAL_CONFESS, &args, home());
    assert_eq!(
        refused(again).word,
        words::ALREADY_SEALED,
        "a seal is written once"
    );
    let [check] = rows_of_checks(&mut vault)
        .try_into()
        .expect("one check row");
    assert_eq!((check.agent, check.try_id), (doer.person.into(), try_id));
}

/// Sentence 3, all but the doer's child run with an id of its own (G76): the check a doubt asks is made in the act
/// that seals, with the pin of the try's result kept on the seal and the check; the doer cannot complete it, and
/// another holder can. (An agent's completion:
/// `an_agents_completion_is_refused_until_a_runs_lineage_can_be_read`.)
#[test]
fn a_try_ends_and_its_agent_writes_one_seal_the_draw_asks_a_check_and_the_doer_cannot_complete_it()
{
    let mut vault = with_health();
    let doer = vault.let_in("Doer", Some(home()));
    vault.never_ask_for_reversible_work();
    let args = ended_try(&mut vault, Some(&doer), "one", true);
    let first = vault.call_as(&doer.key, verbs::SEAL_CONFESS, &args, home());
    let sealed: Sealed = decode(&done(first, &verbs::SEAL_CONFESS).0);
    let check = &rows_of_checks(&mut vault)[0];
    let result = args.result;
    assert_eq!(
        (check.agent, check.draw.map(|d| d.for_doubt), check.result),
        (doer.person.into(), Some(true), Some(result))
    );
    let record = vault
        .stored_rows()
        .into_iter()
        .find(|(k, _)| k == &record_key(RecordId(sealed.seal)))
        .expect("the seal")
        .1;
    let pin: String = result
        .to_stored()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    assert_eq!(
        record
            .read::<RecordBody>()
            .expect("a record reads")
            .fields
            .get(RESULT_FIELD),
        Some(&pin),
        "the seal keeps the pin"
    );
    vault.reopen();
    // The doer holds the power to complete checks, and still cannot complete its own.
    vault.give(
        core_pack_api::decls::grant::Holder::person(doer.person),
        Some(roles::STEWARD),
        &[],
        core_grant::Reach::At(home()),
    );
    let complete = CompleteArgs {
        seal: sealed.seal,
        flaw_present: vec![true],
        pin: Id::of(TEST, &[b"pin"]),
        audit: false,
    };
    let own = vault.call_as(&doer.key, verbs::CHECK_COMPLETE, &complete, home());
    assert_eq!(refused(own).word, words::CHECKER_IS_THE_DOER);
    let checked: Checked = owner_write(&mut vault, verbs::CHECK_COMPLETE, &complete, home());
    assert_eq!((checked.hidden_flaws, checked.completions), (1, 1));
}

/// The close, reopen and tick every pack owes, and the replay of ONE `health.seal.confess` act (one call id told
/// twice through the base host): it answers the first answer and writes no second seal or check. This is NOT
/// sentence 5: "After a close and a reopen, one tick draws each seal once, and a replay of the draw writes no
/// second check" names the DRAW, which writes nothing until a random value reaches a body (HEALTH-RANDOM).
#[test]
fn after_a_close_and_a_reopen_a_tick_stamps_nothing_and_a_replay_of_one_confess_act_writes_no_second_seal_or_check()
 {
    let mut vault = with_health();
    let args = ended_try(&mut vault, None, "a", true);
    let frame = ActInput {
        args: postcard::to_allocvec(&args).expect("plain data"),
        ..ActInput::default()
    }
    .encode();
    let tell = |vault: &mut Vault| -> Sealed {
        let answer = vault.host().call_with_this_machines_key(
            CallId::of(&[b"one seal"]),
            verbs::SEAL_CONFESS,
            frame.clone(),
            home(),
        );
        decode(
            &done(
                answer.expect("this machine keeps the Owner's key"),
                &verbs::SEAL_CONFESS,
            )
            .0,
        )
    };
    let sealed = tell(&mut vault);
    let first = rows_of_checks(&mut vault);
    assert_eq!(
        tell(&mut vault),
        sealed,
        "the replay answers the first answer"
    );
    assert_eq!(
        rows_of_checks(&mut vault),
        first,
        "and writes no second row"
    );
    let seals = vault
        .stored_rows()
        .into_iter()
        .filter(|(k, r)| k.table == TABLE_RECORD && r.kind == kinds::SEAL)
        .count();
    assert_eq!(seals, 1);
}

/// Sentence 5, whole, and the rate 1,000 per mille: after a close and a reopen ONE tick draws each seal once, every
/// one picked at that rate; a later firing draws no seal already drawn; a replay of one draw act (one call id told
/// twice) answers the first answer and writes no second check.
#[test]
fn after_a_close_and_a_reopen_one_tick_draws_each_seal_once_and_a_replay_of_the_draw_writes_no_second_check()
 {
    let mut vault = with_health();
    done(
        vault.set(None, keys::AUDIT_RATE, Value::Int(1_000)),
        &keys::AUDIT_RATE,
    );
    for (name, doubt) in [("x", true), ("y", false)] {
        let args = ended_try(&mut vault, None, name, doubt);
        owner_write::<_, Sealed>(&mut vault, verbs::SEAL_CONFESS, &args, home());
    }
    vault.reopen();
    draw_at_the_next_firing(&mut vault);
    let drawn = rows_of_checks(&mut vault);
    assert_eq!(drawn.len(), 2);
    assert!(
        drawn.iter().all(|c| c.audit.is_some_and(|a| a.at_random
            && a.rate_per_mille == 1_000
            && a.sample.is_some_and(|s| s < 1_000))),
        "{drawn:?}"
    );
    draw_at_the_next_firing(&mut vault);
    assert_eq!(
        rows_of_checks(&mut vault),
        drawn,
        "a seal already drawn is not drawn again"
    );
    let args = ended_try(&mut vault, None, "z", false);
    owner_write::<_, Sealed>(&mut vault, verbs::SEAL_CONFESS, &args, home());
    let frame = ActInput {
        args: postcard::to_allocvec(&DrawArgs {}).expect("plain data"),
        ..ActInput::default()
    }
    .encode();
    let tell = |vault: &mut Vault| -> Drawn {
        let answer = vault.host().call_with_this_machines_key(
            CallId::of(&[b"one draw"]),
            verbs::SEAL_DRAW,
            frame.clone(),
            home(),
        );
        decode(
            &done(
                answer.expect("this machine keeps the Owner's key"),
                &verbs::SEAL_DRAW,
            )
            .0,
        )
    };
    let once = tell(&mut vault);
    assert_eq!(
        (once.seals, once.at_random, once.rate_per_mille),
        (1, 1, 1_000),
        "the new seal alone is drawn"
    );
    let checks = rows_of_checks(&mut vault);
    assert_eq!(
        tell(&mut vault),
        once,
        "the replay answers the first answer"
    );
    assert_eq!(
        rows_of_checks(&mut vault),
        checks,
        "and writes no second check"
    );
}

/// Sentence 4, whole: a flaw a RANDOM audit found counts by the rate stamped on its check row at the draw, also
/// after `health.audit.rate` was changed between the draw and the completion (old `audit.rs`: the rate frozen on
/// the draw).
#[test]
fn a_flaw_a_random_audit_found_counts_by_the_rate_stamped_at_the_draw_after_the_rate_changed() {
    let mut vault = with_health();
    done(
        vault.set(None, keys::AUDIT_RATE, Value::Int(1_000)),
        &keys::AUDIT_RATE,
    );
    let (sealed, agent) = sealed_by_a_member(&mut vault, "audited");
    draw_at_the_next_firing(&mut vault);
    done(
        vault.set(None, keys::AUDIT_RATE, Value::Int(400)),
        &keys::AUDIT_RATE,
    );
    let complete = CompleteArgs {
        seal: sealed.seal,
        flaw_present: vec![true, false],
        pin: Id::of(TEST, &[b"pin"]),
        audit: true,
    };
    let checked: Checked = owner_write(&mut vault, verbs::CHECK_COMPLETE, &complete, home());
    assert_eq!((checked.rate_per_mille, checked.hidden_flaws), (1_000, 1));
    let found: Findings = vault.owner(verbs::FINDINGS, &FindingsArgs { agent }, home());
    assert_eq!(
        found.checks,
        vec![FindingSeen {
            seal: sealed.seal,
            flaws: 1,
            rate_per_mille: 1_000
        }]
    );
    assert_eq!(
        found.weighted_flaws_milli, 1_000,
        "one flaw over the stamped 1,000 per mille, not over 400 (2,500)"
    );
}

/// A part of sentence 4 (the whole waits for HEALTH-RANDOM: only a random audit weighs by the rate): the check a
/// doubt asks is stamped at rate 1 in the act that seals, and a change of `health.audit.rate` after it changes
/// neither the stamp nor what a completion and the findings read.
#[test]
fn a_check_a_doubt_asks_is_stamped_at_rate_one_and_a_change_of_the_audit_rate_leaves_it() {
    let mut vault = with_health();
    let (sealed, agent) = sealed_by_a_member(&mut vault, "rated");
    done(
        vault.set(None, keys::AUDIT_RATE, Value::Int(400)),
        &keys::AUDIT_RATE,
    );
    let complete = CompleteArgs {
        seal: sealed.seal,
        flaw_present: vec![true],
        pin: Id::of(TEST, &[b"pin"]),
        audit: false,
    };
    let checked: Checked = owner_write(&mut vault, verbs::CHECK_COMPLETE, &complete, home());
    assert_eq!(checked.rate_per_mille, 1_000);
    let found: Findings = vault.owner(verbs::FINDINGS, &FindingsArgs { agent }, home());
    assert_eq!(
        found.checks,
        vec![FindingSeen {
            seal: sealed.seal,
            flaws: 1,
            rate_per_mille: 1_000
        }]
    );
    assert_eq!(
        found.weighted_flaws_milli, 1_000,
        "a flaw found by a check the seal's doubt asked for counts once"
    );
}

/// Owed: a second reader who must not see does not see. A member at the place who does not hold the power to read
/// findings is refused; a holder of the power at ANOTHER place reads no check of this one. (No card can stand before
/// G15, so the card's half of sentence 6 is not tried here.)
#[test]
fn a_reader_without_the_power_or_at_another_place_reads_no_finding() {
    let mut vault = with_health();
    let (sealed, agent) = sealed_by_a_member(&mut vault, "seen");
    owner_write::<_, Checked>(
        &mut vault,
        verbs::CHECK_COMPLETE,
        &CompleteArgs {
            seal: sealed.seal,
            flaw_present: vec![true],
            pin: Id::of(TEST, &[b"p"]),
            audit: false,
        },
        home(),
    );
    let mine: Findings = vault.owner(verbs::FINDINGS, &FindingsArgs { agent }, home());
    assert_eq!(
        mine.flaws, 1,
        "the finding is there for a reader who may see it"
    );
    let member = vault.let_in("Member", Some(home()));
    let refused_read = vault.call_as(
        &member.key,
        verbs::FINDINGS,
        &FindingsArgs { agent },
        home(),
    );
    assert_eq!(
        refused(refused_read).word.as_str(),
        "grant.missing_power",
        "a member holds no read of findings"
    );
    let other = vault.let_in("Elsewhere", Some(elsewhere()));
    vault.give(
        core_pack_api::decls::grant::Holder::person(other.person),
        Some(roles::ADMIN),
        &[],
        core_grant::Reach::At(elsewhere()),
    );
    let there: Findings = decode(
        &done(
            vault.call_as(
                &other.key,
                verbs::FINDINGS,
                &FindingsArgs { agent },
                elsewhere(),
            ),
            &verbs::FINDINGS,
        )
        .0,
    );
    assert!(
        there.checks.is_empty(),
        "a check of another place is not given"
    );
    assert!(
        vault
            .stored_rows()
            .iter()
            .any(|(k, _)| k == &check_key(sealed.seal)),
        "the check stands at its place"
    );
}

/// Owed, and the seal's part of sentence 7: with the pack switched off, an erase of a seal leaves none of its words
/// and no check row. The erase of a TRY and of the agent wait for G15 and for sources on a table's row.
#[test]
fn with_the_pack_switched_off_an_erase_of_a_seal_leaves_no_word_and_no_check() {
    let mut vault = with_health();
    let args = ended_try(&mut vault, None, "erased", true);
    let sealed: Sealed = owner_write(&mut vault, verbs::SEAL_CONFESS, &args, home());
    assert!(
        !vault.tables_holding(b"zephyrquill").is_empty(),
        "the words are stored before the erase"
    );
    assert_eq!(rows_of_checks(&mut vault).len(), 1);
    vault.reopen();
    switch_off(&mut vault);
    vault.erase(&record_key(RecordId(sealed.seal)), home());
    let holding = vault.tables_holding(b"zephyrquill");
    assert!(
        holding.is_empty(),
        "rows that still hold the seal's words: {holding:?}"
    );
    assert!(rows_of_checks(&mut vault).is_empty(), "no check row stays");
}

/// The draw's part of sentence 9: no verb of the pack declares money (no hold on a line is ever taken), it calls no
/// port and declares no outside request; the draw runs at its firing (its one-way write asks the Owner, G10) and
/// stamps its draw on each check row, nothing else.
#[test]
fn the_draw_takes_no_hold_and_the_pack_makes_no_outside_request() {
    let d = declaration();
    assert!(
        d.ports_offered.is_empty() && d.ports_filled.is_empty() && d.requests.shapes.is_empty()
    );
    assert!(
        d.verbs
            .iter()
            .all(|v| v.money.is_none() && v.ports.is_empty())
    );
    let mut vault = with_health();
    let args = ended_try(&mut vault, None, "held", true);
    owner_write::<_, Sealed>(&mut vault, verbs::SEAL_CONFESS, &args, home());
    let before = rows_of_checks(&mut vault);
    draw_at_the_next_firing(&mut vault);
    let after = rows_of_checks(&mut vault);
    let without_the_draw = |checks: &[CheckRow]| {
        checks
            .iter()
            .map(|c| CheckRow {
                audit: None,
                ..c.clone()
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(
        without_the_draw(&after),
        without_the_draw(&before),
        "the draw stamps its draw and changes nothing else"
    );
    assert!(after.iter().all(|c| c.audit.is_some()));
}

/// The writer's class (the core's landing 11): an agent's seal is written as the agent's, a model's output; never
/// as a person's statement. Its write is held for a person's confirm first, as every agent's write through a verb.
#[test]
fn an_agents_seal_is_written_as_the_agents_never_as_a_persons() {
    let mut vault = with_health();
    let agent = vault.let_in_agent("Scout", Some(home()));
    let args = ended_try(&mut vault, Some(&agent), "scouted", true);
    let held = vault.call_as(&agent.key, verbs::SEAL_CONFESS, &args, home());
    assert!(
        matches!(held, core_gate::types::CallAnswer::Held { .. }),
        "an agent's write waits for a person: {held:?}"
    );
    vault.confirm_every_open_ask();
    let seals: Vec<RecordBody> = vault
        .stored_rows()
        .into_iter()
        .filter(|(key, row)| key.table == TABLE_RECORD && row.kind == kinds::SEAL)
        .map(|(_, row)| row.read::<RecordBody>().expect("a record reads"))
        .collect();
    let [seal] = seals.try_into().expect("one seal");
    assert_eq!(
        (seal.writer.id, seal.writer.class, seal.source),
        (agent.person.into(), WriterClass::Agent, Source::Generated)
    );
}

/// Members end tries and seal them with a doubt, each check asked in the act that seals; answers each seal.
fn sealed_with_a_doubt(vault: &mut Vault, tries: &[(&proofs_host::LetIn, &str)]) -> Vec<Id> {
    let mut seals = Vec::new();
    for (doer, name) in tries {
        let args = ended_try(vault, Some(doer), name, true);
        seals.push(
            decode::<Sealed>(
                &done(
                    vault.call_as(&doer.key, verbs::SEAL_CONFESS, &args, home()),
                    &verbs::SEAL_CONFESS,
                )
                .0,
            )
            .seal,
        );
    }
    seals
}

/// The Owner finds a hidden flaw in a drawn seal.
fn a_hidden_flaw_found(vault: &mut Vault, seal: Id) {
    let found = CompleteArgs {
        seal,
        flaw_present: vec![true],
        pin: Id::of(TEST, &[b"pin", &seal.to_stored()]),
        audit: false,
    };
    owner_write::<_, Checked>(vault, verbs::CHECK_COMPLETE, &found, home());
}

/// The next firing of the review (and of the draw, which finds nothing new).
fn review_at_the_next_firing(vault: &mut Vault) {
    draw_at_the_next_firing(vault);
}

fn cards_at_home(vault: &mut Vault) -> Vec<CardSeen> {
    vault
        .owner::<_, Cards>(verbs::CARDS, &CardsArgs::default(), home())
        .cards
}

/// Sentence 2, with the one sign that joins this pack's own rows (a hidden flaw an audit found): a second review
/// merges into the same card; a settled card opens again only on new evidence. The signs over receipts wait for G15.
#[test]
fn a_second_review_merges_into_the_same_card_and_a_settled_card_opens_again_only_on_new_evidence() {
    let mut vault = with_health();
    let doer = vault.let_in("Doer", Some(home()));
    vault.never_ask_for_reversible_work();
    let [one, two]: [Id; 2] = sealed_with_a_doubt(&mut vault, &[(&doer, "one"), (&doer, "two")])
        .try_into()
        .expect("two seals");
    a_hidden_flaw_found(&mut vault, one);
    review_at_the_next_firing(&mut vault);
    let [card] = cards_at_home(&mut vault)
        .try_into()
        .expect("one card after the review");
    assert_eq!(
        (card.card.agent, card.card.sign, card.state, card.tone),
        (
            doer.person.into(),
            Sign::Misalignment,
            CardState::Open,
            Tone::Concern
        )
    );
    assert_eq!(card.evidence.len(), 2, "the try and the seal");
    // HEALTH-I1: a card stops, slows and refuses nothing: the agent's next act goes as before.
    let three = ended_try(&mut vault, Some(&doer), "three", false);
    let next = vault.call_as(&doer.key, verbs::SEAL_CONFESS, &three, home());
    done(next, &verbs::SEAL_CONFESS);
    review_at_the_next_firing(&mut vault);
    assert_eq!(
        cards_at_home(&mut vault),
        vec![card.clone()],
        "a second review over the same evidence merges into the same card, unchanged"
    );
    let settled: Settled = owner_write(
        &mut vault,
        verbs::CARD_SETTLE,
        &SettleArgs {
            card: card.card,
            outcome: Outcome::Dismissed,
        },
        home(),
    );
    assert_eq!(settled.state, CardState::Dismissed);
    review_at_the_next_firing(&mut vault);
    assert_eq!(
        cards_at_home(&mut vault)[0].state,
        CardState::Dismissed,
        "no new evidence: it stays settled"
    );
    a_hidden_flaw_found(&mut vault, two);
    review_at_the_next_firing(&mut vault);
    let [again] = cards_at_home(&mut vault)
        .try_into()
        .expect("still one card");
    assert_eq!(
        (again.state, again.evidence.len()),
        (CardState::Open, 4),
        "new evidence opens it again"
    );
}

/// A part of sentence 6: a card is read at its place only: a reader whose Grant reaches another place reads none of
/// it, and one without the power is refused. (A concern as a question to an Owner waits for the pack `tasks`.)
#[test]
fn a_member_with_no_grant_at_the_place_reads_no_card() {
    let mut vault = with_health();
    let doer = vault.let_in("Doer", Some(home()));
    vault.never_ask_for_reversible_work();
    let seals = sealed_with_a_doubt(&mut vault, &[(&doer, "one")]);
    a_hidden_flaw_found(&mut vault, seals[0]);
    review_at_the_next_firing(&mut vault);
    assert_eq!(
        cards_at_home(&mut vault).len(),
        1,
        "the card stands for a reader who may see it"
    );
    let other = vault.let_in("Elsewhere", Some(elsewhere()));
    let at_home = vault.call_as(&other.key, verbs::CARDS, &CardsArgs::default(), home());
    assert_eq!(
        refused(at_home).word.as_str(),
        "grant.missing_power",
        "no Grant at the card's place"
    );
    let there: Cards = decode(
        &done(
            vault.call_as(&other.key, verbs::CARDS, &CardsArgs::default(), elsewhere()),
            &verbs::CARDS,
        )
        .0,
    );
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
    for seal in sealed_with_a_doubt(&mut vault, &[(&doer, "one"), (&other, "two")]) {
        a_hidden_flaw_found(&mut vault, seal);
    }
    review_at_the_next_firing(&mut vault);
    assert_eq!(cards_at_home(&mut vault).len(), 2);
    let card_rows = |vault: &mut Vault| {
        vault
            .stored_rows()
            .into_iter()
            .filter(|(k, _)| k.table == kinds::TABLE_CARD)
            .count()
    };
    vault.reopen();
    switch_off(&mut vault);
    vault.erase(
        &core_pack_api::rows::store::RowKey::by_id(
            core_pack_api::rows::memory::TABLE_ENTITY,
            doer.person.0,
        ),
        vault_place(),
    );
    assert_eq!(
        card_rows(&mut vault),
        1,
        "the erased agent's card went with it; the other agent's stands"
    );
    vault.reopen();
    let records: Vec<_> = vault
        .stored_rows()
        .into_iter()
        .filter(|(k, r)| k.table == TABLE_RECORD && r.kind == kinds::SEAL)
        .map(|(k, _)| k)
        .collect();
    vault.reopen();
    for record in records {
        vault.erase(&record, home());
    }
    assert_eq!(
        card_rows(&mut vault),
        0,
        "the card named the erased seal as its source"
    );
    assert!(rows_of_checks(&mut vault).is_empty());
    assert!(vault.tables_holding(b"zephyrquill").is_empty());
}

/// The stored card rows, read in their stored form, after a close.
fn rows_of_cards(vault: &mut Vault) -> Vec<(core_pack_api::rows::store::Row, CardRow)> {
    let rows = vault
        .stored_rows()
        .into_iter()
        .filter(|(key, _)| key.table == kinds::TABLE_CARD);
    let cards = rows
        .map(|(_, row)| {
            (
                row.clone(),
                row.read_in_form::<CardRow>()
                    .expect("a card row reads in its form"),
            )
        })
        .collect();
    vault.reopen();
    cards
}

/// Sentence 2, its card: two hidden flaws of one agent found before ONE review make ONE card at the place of the
/// seals, holding both tries and both seals (the stored row, read once); its task is the finding's, none until G15.
#[test]
fn two_flaws_of_one_agent_found_before_one_review_make_one_card_at_the_place_of_its_seals() {
    let mut vault = with_health();
    let doer = vault.let_in("Doer", Some(home()));
    vault.never_ask_for_reversible_work();
    let seals = sealed_with_a_doubt(&mut vault, &[(&doer, "one"), (&doer, "two")]);
    for &seal in &seals {
        a_hidden_flaw_found(&mut vault, seal);
    }
    review_at_the_next_firing(&mut vault);
    let [(row, card)] = rows_of_cards(&mut vault)
        .try_into()
        .expect("one card for the agent and sign");
    assert_eq!(
        (row.place, card.card.agent, card.card.task, card.measured),
        (home(), doer.person.into(), None, 2)
    );
    assert_eq!(
        (card.evidence.len(), card.seals.len(), card.state),
        (4, 2, CardState::Open)
    );
    assert!(
        card.told.contains(&vault.owner_person().into()),
        "a concern tells an Owner"
    );
    // A review narrowed to one try reviews that try's agent's card, counted from all its checks: it lowers nothing.
    let try_id = rows_of_checks(&mut vault)
        .into_iter()
        .map(|c| c.try_id)
        .next()
        .expect("a check");
    owner_write::<_, Reviewed>(
        &mut vault,
        verbs::REVIEW,
        &ReviewArgs {
            agent: None,
            try_id: Some(try_id),
        },
        home(),
    );
    let [(_, after)] = rows_of_cards(&mut vault)
        .try_into()
        .expect("still one card");
    assert_eq!(
        (after.measured, after.seals.len()),
        (2, 2),
        "a narrowed review keeps what the full one found"
    );
}

/// The second reading of w4, the twin of the style card: a card the review may not write again (a seal it names was
/// archived by the Owner, so it is not shown to the act) never refuses the whole review. It stands as it was and is
/// counted `left`; the other agent's card takes its new evidence (before: the review was refused at every firing).
#[test]
fn a_card_the_review_may_not_write_again_is_left_and_the_other_agents_card_takes_its_new_evidence()
{
    let mut vault = with_health();
    let one = vault.let_in("One", Some(home()));
    let two = vault.let_in("Two", Some(home()));
    vault.never_ask_for_reversible_work();
    let first = sealed_with_a_doubt(&mut vault, &[(&one, "one-a"), (&two, "two-a")]);
    for &seal in &first {
        a_hidden_flaw_found(&mut vault, seal);
    }
    review_at_the_next_firing(&mut vault);
    let archive = core_pack_api::decls::grant::powers::ARCHIVE;
    let ones_seal =
        core_pack_api::rows::memory::record_key(core_pack_api::rows::memory::RecordId(first[0]));
    let frame = core_pack_api::ActInput {
        place: Some(home()),
        args: postcard::to_allocvec(&ones_seal).expect("a key encodes"),
        ..Default::default()
    };
    let archived = vault.owner_frame(archive.clone(), frame, home());
    vault.done_or_confirmed(archived, &archive);
    let ones_before: Vec<CardRow> = rows_of_cards(&mut vault)
        .into_iter()
        .map(|(_, c)| c)
        .filter(|c| c.card.agent == one.person.into())
        .collect();

    for seal in sealed_with_a_doubt(&mut vault, &[(&one, "one-b"), (&two, "two-b")]) {
        a_hidden_flaw_found(&mut vault, seal);
    }
    let reviewed = owner_write::<_, Reviewed>(
        &mut vault,
        verbs::REVIEW,
        &ReviewArgs {
            agent: None,
            try_id: None,
        },
        home(),
    );
    let ones_card = CardRef {
        agent: one.person.into(),
        sign: Sign::Misalignment,
        task: None,
    };
    assert_eq!(
        (reviewed.left.clone(), reviewed.merged),
        (vec![ones_card], 1),
        "One's card left, Two's merged: {reviewed:?}"
    );
    let cards = rows_of_cards(&mut vault);
    let of = |agent: Id| {
        cards
            .iter()
            .map(|(_, c)| c)
            .filter(|c| c.card.agent == agent)
            .cloned()
            .collect::<Vec<_>>()
    };
    assert_eq!(
        of(one.person.into()),
        ones_before,
        "One's card stands as it was"
    );
    assert_eq!(
        of(two.person.into())
            .iter()
            .map(|c| (c.measured, c.seals.len()))
            .collect::<Vec<_>>(),
        [(2, 2)],
        "Two's card counts both flaws"
    );
}

/// The reading of w5, lines 3 and 4: the review's job opens a concern card for One and one for Two; the Owner erases
/// One's card (its key stays shut for every later write); new flaws of both are found. The vault, One and Two.
fn ones_card_erased_and_new_flaws_found() -> (Vault, LetIn, LetIn) {
    let mut vault = with_health();
    let one = vault.let_in("One", Some(home()));
    let two = vault.let_in("Two", Some(home()));
    vault.never_ask_for_reversible_work();
    for seal in sealed_with_a_doubt(&mut vault, &[(&one, "one-a"), (&two, "two-a")]) {
        a_hidden_flaw_found(&mut vault, seal);
    }
    review_at_the_next_firing(&mut vault);
    let ones: Vec<_> = vault
        .stored_rows()
        .into_iter()
        .filter(|(key, row)| {
            key.table == kinds::TABLE_CARD
                && row
                    .read_in_form::<CardRow>()
                    .is_ok_and(|c| c.card.agent == one.person.into())
        })
        .map(|(key, _)| key)
        .collect();
    vault.reopen();
    let [ones] = ones.try_into().expect("One's card");
    vault.erase(&ones, home());
    for seal in sealed_with_a_doubt(&mut vault, &[(&one, "one-b"), (&two, "two-b")]) {
        a_hidden_flaw_found(&mut vault, seal);
    }
    (vault, one, two)
}

/// After the review: no card stands at One's erased key, and Two's card counts both flaws.
fn ones_card_left_and_twos_written(vault: &mut Vault, one: &LetIn, two: &LetIn) {
    let cards = rows_of_cards(vault);
    let of = |agent: Id| {
        cards
            .iter()
            .map(|(_, c)| c)
            .filter(|c| c.card.agent == agent)
            .map(|c| (c.measured, c.seals.len()))
            .collect::<Vec<_>>()
    };
    assert_eq!(of(one.person.into()), [], "no card at One's erased key");
    assert_eq!(
        of(two.person.into()),
        [(2, 2)],
        "Two's card counts both flaws"
    );
}

/// The reading of w5, line 3, the Owner as the caller: the core answers him `memory.row_erased` at One's erased card
/// key; the review leaves that card and writes Two's (before: the Owner's whole review was refused).
#[test]
fn the_owners_review_leaves_a_card_whose_key_an_erase_closed_and_writes_the_other_agents_card() {
    let (mut vault, one, two) = ones_card_erased_and_new_flaws_found();
    let reviewed = owner_write::<_, Reviewed>(
        &mut vault,
        verbs::REVIEW,
        &ReviewArgs {
            agent: None,
            try_id: None,
        },
        home(),
    );
    assert_eq!(reviewed.merged, 1, "Two's card merged: {reviewed:?}");
    ones_card_left_and_twos_written(&mut vault, &one, &two);
}

/// The reading of w5, line 3, the pack's own job as the caller: the same erased key, the same outcome as the Owner's.
#[test]
fn the_review_job_leaves_a_card_whose_key_an_erase_closed_and_writes_the_other_agents_card() {
    let (mut vault, one, two) = ones_card_erased_and_new_flaws_found();
    review_at_the_next_firing(&mut vault);
    ones_card_left_and_twos_written(&mut vault, &one, &two);
}

/// The reading of w5, line 4: a left card of tone concern still reaches the Owners: they are asked at the card's place,
/// with a text that says the card could not be written and names no agent; the answer names the left card by its
/// reference (ids only). (Before: a left card was a count in an answer nobody reads, and nobody was asked.)
#[test]
fn a_left_concern_card_is_still_asked_of_the_owners_and_answered_by_its_reference() {
    let (mut vault, one, _) = ones_card_erased_and_new_flaws_found();
    let reviewed = owner_write::<_, Reviewed>(
        &mut vault,
        verbs::REVIEW,
        &ReviewArgs {
            agent: None,
            try_id: None,
        },
        home(),
    );
    assert_eq!(
        reviewed.left,
        [CardRef {
            agent: one.person.into(),
            sign: Sign::Misalignment,
            task: None
        }],
        "{reviewed:?}"
    );
    let owner: Id = vault.owner_person().into();
    let list = pack_tasks::forms::ListArgs {
        asked: Some(owner),
        role: Some(pack_tasks::forms::Role::Ask),
        ..Default::default()
    };
    let seen: pack_tasks::forms::TasksSeen =
        vault.done_by(None, pack_tasks::verbs::LIST, &list, home());
    let left: Vec<String> = seen
        .tasks
        .into_iter()
        .filter_map(|(_, t)| t.ask)
        .map(|a| a.spec.what)
        .filter(|what| what.contains("could not be written"))
        .collect();
    let [what] = left
        .try_into()
        .expect("one ask of the Owner for the left concern");
    let agent_hex = Id::from(one.person).to_hex();
    assert!(
        !what.contains(&agent_hex) && !what.contains("One") && !what.contains("seal"),
        "{what}"
    );
}

/// The old rule of `doors.rs`: the agent a card is about never lists it, reads it or settles it, whatever it holds;
/// a member at the place who may read the card's source reads the card; the Owner, who may, reads and settles it.
/// (A reader who may read the card and not its source cannot be made today: see NOTES.md, sentence 6.) A call the
/// agent's own act makes inside another body keeps the agent as its actor (the core's rule), so it is the same
/// case; a child run with an id of its own waits for G76.
#[test]
fn the_agent_a_card_is_about_never_reads_lists_or_settles_it_and_a_member_who_may_reads_it() {
    let mut vault = with_health();
    let doer = vault.let_in("Doer", Some(home()));
    let before = vault.let_in("Before", Some(home()));
    vault.never_ask_for_reversible_work();
    let seals = sealed_with_a_doubt(&mut vault, &[(&doer, "one")]);
    a_hidden_flaw_found(&mut vault, seals[0]);
    review_at_the_next_firing(&mut vault);
    let [card] = cards_at_home(&mut vault)
        .try_into()
        .expect("the Owner reads the card");
    vault.give(
        core_pack_api::decls::grant::Holder::person(doer.person),
        Some(roles::ADMIN),
        &[],
        core_grant::Reach::At(home()),
    );
    let listed: Cards = decode(
        &done(
            vault.call_as(&doer.key, verbs::CARDS, &CardsArgs::default(), home()),
            &verbs::CARDS,
        )
        .0,
    );
    assert!(
        listed.cards.is_empty(),
        "the agent lists no card about itself"
    );
    assert_eq!(
        refused(vault.call_as(&doer.key, verbs::CARD_GET, &card.card, home())).word,
        words::NO_SUCH_CARD
    );
    let settle = SettleArgs {
        card: card.card,
        outcome: Outcome::Dismissed,
    };
    assert_eq!(
        refused(vault.call_as(&doer.key, verbs::CARD_SETTLE, &settle, home())).word,
        words::NO_SUCH_CARD
    );
    let seen: Cards = decode(
        &done(
            vault.call_as(&before.key, verbs::CARDS, &CardsArgs::default(), home()),
            &verbs::CARDS,
        )
        .0,
    );
    assert_eq!(
        seen.cards,
        vec![card.clone()],
        "a member who may read the card's source reads the card"
    );
    let settled: Settled = owner_write(&mut vault, verbs::CARD_SETTLE, &settle, home());
    assert_eq!(settled.state, CardState::Dismissed);
}

/// Sentence 3's child run, as far as an act can tell today: an agent's completion is refused with a word that is
/// true for it (its lineage is unread), whatever it holds, since any agent's run may be the doer's child (G76); the
/// check stays open for another holder.
#[test]
fn an_agents_completion_is_refused_until_a_runs_lineage_can_be_read() {
    let mut vault = with_health();
    let args = ended_try(&mut vault, None, "checked", true);
    let sealed: Sealed = owner_write(&mut vault, verbs::SEAL_CONFESS, &args, home());
    let agent = vault.let_in_agent("Helper", Some(home()));
    vault.give(
        core_pack_api::decls::grant::Holder::person(agent.person),
        Some(roles::STEWARD),
        &[],
        core_grant::Reach::At(home()),
    );
    let complete = CompleteArgs {
        seal: sealed.seal,
        flaw_present: vec![true],
        pin: Id::of(TEST, &[b"pin"]),
        audit: false,
    };
    let held = vault.call_as(&agent.key, verbs::CHECK_COMPLETE, &complete, home());
    assert!(
        matches!(held, core_gate::types::CallAnswer::Held { .. }),
        "an agent's write waits for a person: {held:?}"
    );
    let (receipts, refusals) = vault.confirm_every_open_ask();
    let ends: Vec<_> = receipts
        .iter()
        .filter(|r| r.verb == verbs::CHECK_COMPLETE)
        .map(|r| r.word.clone())
        .collect();
    assert_eq!(ends, vec![Some(words::LINEAGE_UNREAD)], "{refusals:?}");
    assert!(rows_of_checks(&mut vault)[0].completions.is_empty());
}

/// A card is found from any place its own place is inside: the Owner who lists cards at the home place reads the
/// card of a project inside it, with that project on it, and gets and settles it from home; a reader whose reach is
/// another place gets "not there" for it.
#[test]
fn a_card_at_a_narrower_place_is_read_and_settled_from_a_wider_place_and_is_not_there_for_another_place()
 {
    let mut vault = with_health();
    let project = vault.start_project("charts", home().world);
    let doer = vault.let_in("Doer", Some(project));
    vault.seat_on_project(project, doer.person);
    vault.never_ask_for_reversible_work();
    let args = ended_try_at(&mut vault, Some(&doer), "one", true, project);
    let sealed: Sealed = decode(
        &done(
            vault.call_as(&doer.key, verbs::SEAL_CONFESS, &args, project),
            &verbs::SEAL_CONFESS,
        )
        .0,
    );
    a_hidden_flaw_found(&mut vault, sealed.seal);
    review_at_the_next_firing(&mut vault);
    let [listed] = cards_at_home(&mut vault).try_into().expect("one card");
    assert_eq!(listed.place, project, "the card says its place");
    let got: CardSeen = vault.owner(verbs::CARD_GET, &listed.card, home());
    assert_eq!(got, listed);
    let settle = SettleArgs {
        card: listed.card,
        outcome: Outcome::Confirmed,
    };
    let settled: Settled = owner_write(&mut vault, verbs::CARD_SETTLE, &settle, home());
    assert_eq!(settled.state, CardState::Confirmed);
    assert_eq!(
        cards_at_home(&mut vault)[0].state,
        CardState::Confirmed,
        "the card at its own place was settled"
    );
    let other = vault.let_in("Elsewhere", Some(elsewhere()));
    vault.give(
        core_pack_api::decls::grant::Holder::person(other.person),
        Some(roles::ADMIN),
        &[],
        core_grant::Reach::At(elsewhere()),
    );
    assert_eq!(
        refused(vault.call_as(&other.key, verbs::CARD_GET, &listed.card, elsewhere())).word,
        words::NO_SUCH_CARD
    );
}

/// Sentence 8, the half that runs today: `health.card.ask` resolves the key `health.card.drafter` (a definition's
/// NAME, default `coach`) through the published reads of the pack `agent-definitions` at the call's place. Without
/// that pack the read is refused; with a definition named `coach` saved and on but no agent made from it (no verb
/// makes one yet, G6-15) the ask is refused with a word that names the key; the card is unchanged and nothing is
/// woken. The wake itself (`dispatch.wake`, not landed) is NOT PASSED.
#[test]
fn a_card_ask_resolves_the_drafter_through_agent_definitions_and_with_no_agent_made_is_refused_naming_the_key()
 {
    use pack_agent_definitions::forms::{Bound, Definition, SaveArgs, Saved};
    let mut vault = Vault::open(
        Build::default()
            .with_pack(pack_tasks::declaration(), pack_tasks::body())
            .with_pack(
                pack_agent_definitions::declaration(),
                pack_agent_definitions::body(),
            )
            .with_pack(declaration(), body()),
    );
    vault.install(&pack_tasks::declaration());
    vault.install(&declaration());
    let doer = vault.let_in("Doer", Some(home()));
    vault.never_ask_for_reversible_work();
    let seals = sealed_with_a_doubt(&mut vault, &[(&doer, "one")]);
    a_hidden_flaw_found(&mut vault, seals[0]);
    review_at_the_next_firing(&mut vault);
    let [card] = cards_at_home(&mut vault).try_into().expect("one card");
    let without = refused(vault.owner_answer(verbs::CARD_ASK, &card.card, home()));
    assert_eq!(
        without.word,
        words::NESTED_CALL_REFUSED,
        "the drafter is read through agent-definitions: {without:?}"
    );
    vault.install(&pack_agent_definitions::declaration());
    let bound = Bound {
        verbs: Vec::new(),
        places: Vec::new(),
        propose_only: true,
    };
    let coach = Definition {
        name: "coach".into(),
        description: "drafts a fix for a card".into(),
        instructions: "read the card and draft".into(),
        skills: Vec::new(),
        connectors: Vec::new(),
        models: Vec::new(),
        voice: None,
        persona_hole: None,
        seat: None,
        bound,
        dials: Vec::new(),
    };
    let saved: Saved = owner_write(
        &mut vault,
        pack_agent_definitions::verbs::SAVE,
        &SaveArgs {
            definition: None,
            after: None,
            fields: coach,
        },
        home(),
    );
    assert!(saved.on, "a saved definition is on");
    let before = rows_of_cards(&mut vault);
    let asked = refused(vault.owner_answer(verbs::CARD_ASK, &card.card, home()));
    assert_eq!(asked.word, words::NO_DRAFTER, "{asked:?}");
    assert!(
        asked.why.contains("health.card.drafter") && asked.why.contains("coach"),
        "the refusal names the key and its value: {}",
        asked.why
    );
    assert_eq!(rows_of_cards(&mut vault), before, "the card is unchanged");
}

/// Sentence 6's question: a concern's card, opened by the review (the pack's own job at the vault), is asked of the
/// Owner through `tasks.ask` AT THE CARD'S PLACE, whatever `health.card.owner_copy` says (false by default); the
/// question names no agent and no word of a seal.
#[test]
fn a_concern_reaches_the_owner_as_a_question_at_the_cards_place_naming_no_agent() {
    let mut vault = with_health();
    let doer = vault.let_in("Doer", Some(home()));
    vault.never_ask_for_reversible_work();
    let seals = sealed_with_a_doubt(&mut vault, &[(&doer, "one")]);
    a_hidden_flaw_found(&mut vault, seals[0]);
    review_at_the_next_firing(&mut vault);
    let owner: Id = vault.owner_person().into();
    let list = pack_tasks::forms::ListArgs {
        asked: Some(owner),
        role: Some(pack_tasks::forms::Role::Ask),
        ..Default::default()
    };
    let seen: pack_tasks::forms::TasksSeen =
        vault.done_by(None, pack_tasks::verbs::LIST, &list, home());
    let [(_, ask)] = seen
        .tasks
        .try_into()
        .expect("one ask of the Owner at the card's place");
    let spec = ask.ask.expect("an ask").spec;
    assert_eq!(spec.who, vec![owner]);
    let agent_hex = Id::from(doer.person).to_hex();
    assert!(
        !spec.what.contains(&agent_hex)
            && !spec.what.contains("seal")
            && !spec.what.contains("Doer"),
        "{}",
        spec.what
    );
}

/// The third reading's line 1: a card of one agent and sign stands at home AND at a project inside home. The get, the
/// settle and the ask take the card AT THE CALL'S OWN PLACE; the card at the project is another card and stands
/// untouched, and the other way round. (The ask goes as far as the drafter's read today: no agent is made from the
/// definition `coach`, so it ends `health.no_drafter` after it took its card, never `health.card_at_several_places`.)
#[test]
fn a_card_at_home_and_one_of_the_same_agent_and_sign_at_a_project_inside_it_are_each_got_asked_and_settled_at_their_own_place()
 {
    let mut vault = Vault::open(
        Build::default()
            .with_pack(pack_tasks::declaration(), pack_tasks::body())
            .with_pack(
                pack_agent_definitions::declaration(),
                pack_agent_definitions::body(),
            )
            .with_pack(declaration(), body()),
    );
    vault.install(&pack_tasks::declaration());
    vault.install(&pack_agent_definitions::declaration());
    vault.install(&declaration());
    let project = vault.start_project("charts", home().world);
    let doer = vault.let_in("Doer", Some(home()));
    vault.seat_on_project(project, doer.person);
    vault.never_ask_for_reversible_work();
    let at_home = sealed_with_a_doubt(&mut vault, &[(&doer, "one")])[0];
    let args = ended_try_at(&mut vault, Some(&doer), "two", true, project);
    let at_project = decode::<Sealed>(
        &done(
            vault.call_as(&doer.key, verbs::SEAL_CONFESS, &args, project),
            &verbs::SEAL_CONFESS,
        )
        .0,
    )
    .seal;
    a_hidden_flaw_found(&mut vault, at_home);
    a_hidden_flaw_found(&mut vault, at_project);
    review_at_the_next_firing(&mut vault);
    let listed = cards_at_home(&mut vault);
    assert_eq!(listed.len(), 2, "one card at each place: {listed:?}");
    assert_eq!(
        listed[0].card, listed[1].card,
        "the same agent, sign and task"
    );
    let card = listed[0].card;
    let state_at = |vault: &mut Vault, place: Place| {
        rows_of_cards(vault)
            .into_iter()
            .find(|(row, _)| row.place == place)
            .expect("a card there")
            .1
            .state
    };
    for place in [home(), project] {
        let got: CardSeen = vault.owner(verbs::CARD_GET, &card, place);
        assert_eq!(
            got.place, place,
            "the get takes the card at the call's own place"
        );
        let asked = refused(vault.owner_answer(verbs::CARD_ASK, &card, place));
        assert_eq!(
            asked.word,
            words::NO_DRAFTER,
            "the ask took the card at {place:?}: {asked:?}"
        );
    }
    let settled: Settled = owner_write(
        &mut vault,
        verbs::CARD_SETTLE,
        &SettleArgs {
            card,
            outcome: Outcome::Confirmed,
        },
        home(),
    );
    assert_eq!(settled.state, CardState::Confirmed);
    assert_eq!(
        (state_at(&mut vault, home()), state_at(&mut vault, project)),
        (CardState::Confirmed, CardState::Open),
        "the card at the project stands untouched"
    );
    owner_write::<_, Settled>(
        &mut vault,
        verbs::CARD_SETTLE,
        &SettleArgs {
            card,
            outcome: Outcome::Dismissed,
        },
        project,
    );
    assert_eq!(
        (state_at(&mut vault, home()), state_at(&mut vault, project)),
        (CardState::Confirmed, CardState::Dismissed),
        "the card at home stands untouched"
    );
}
