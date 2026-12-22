//! The sentences of the gate (the brief's section 6) that pass on the core as it is, the parts of the others that
//! can be shown, and the four every pack owes. What is NOT PASSED (G15, G76, HEALTH-TRY-ROW, agent-dispatch; see
//! NOTES.md) has no test standing in for it.

use super::*;
use core_pack_api::decls::grant::roles;
use pack_agent_health::body::seal::{CheckRow, check_key};
use pack_agent_health::cards::CardRow;
use pack_agent_health::{kinds, verbs, words};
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
