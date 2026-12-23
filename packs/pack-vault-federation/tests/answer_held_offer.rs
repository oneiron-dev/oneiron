//! End-to-end integration proof for row `one-answer-runs-the-held-call`:
//! 1. Agent submits attached `fed.offer.make` through `checkin.request_opening`; ordinary
//!    `checkin.open_asks` shows one risky offer with its effective place; answering `ApproveOnce`
//!    lands the exact offer under that agent and leaves no standing right.
//! 2. For a fresh offer, answering `ApproveAlways` lands the offer, issues one standing Grant to
//!    the asker at that reach (never mutating a Setting or mode row), lets a distinct offer land
//!    directly without asking, and one `grant.take_back` ends it.
//! 3. Denying a fresh attached offer surfaces the refusal to the caller and lands no offer.

use core_checkin::{AskRow, ProofKind, Reply, RiskCause, TABLE_ASK, TABLE_MODE_ROW};
use core_gate::core_body::part_b::{
    checkin::{
        ANSWER, AnswerArgs, OPEN_ASKS, OWN_ASK_STATE, OWN_HELD_ACTS, OpenAskSeen, OwnAskSeen,
        OwnHeldActSeen,
    },
    grant::{GIVE, SHOW, Shown, TAKE_BACK},
    machine,
    opening_request::{
        GrantBeneficiary, OpeningRequest, OpeningTarget, REQUEST_OPENING, words as req_words,
    },
};
use core_gate::{CallAnswer, ReceiptEnd};
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{
    Give, GrantKind, GuestPower, Holder, PactParty, PactShare, PactTerms, Reach, owner_open_key,
    powers,
};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;
use core_vault::log::log_place;
use pack_vault_federation::forms::{Offer, OfferArgs, OfferOrigin, OfferState, ReadAnswer};
use pack_vault_federation::{FedBody, body, declaration, kinds, verbs, words};
use proofs_host::{Build, LetIn, Vault, decode, done, refused};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

fn tid(label: &str) -> Id {
    Id::of(Purpose::new("fed.answer_held_offer"), &[label.as_bytes()])
}

fn frame<T: Serialize>(args: &T) -> ActInput {
    ActInput {
        args: postcard::to_allocvec(args).expect("args encode"),
        ..ActInput::default()
    }
}

fn terms(project: Place, tag: &str) -> PactTerms {
    let party = |label| PactParty {
        vault: tid(label),
        key: Vec::new(),
    };
    let share = PactShare {
        place: project,
        powers: [GuestPower::Read].into(),
    };
    PactTerms::new(
        tid(tag),
        1,
        (party("near"), [share].into()),
        (party("far"), BTreeSet::new()),
    )
}

fn offer_request(project: Place, tag: &str, reason: &str) -> (PactTerms, OpeningRequest) {
    let t = terms(project, tag);
    let target_frame = frame(&OfferArgs { terms: t.clone() }).encode();
    let req = OpeningRequest {
        key: owner_open_key(verbs::OFFER_MAKE.as_str()).expect("fed.offer.make key"),
        requester_reason: reason.to_string(),
        target: Some(OpeningTarget {
            verb: verbs::OFFER_MAKE,
            frame: target_frame,
        }),
    };
    (t, req)
}

fn read_offers(v: &mut Vault) -> ReadAnswer {
    v.owner(verbs::READ, &(), log_place())
}

fn stored_rows_live(v: &mut Vault) -> Vec<(RowKey, core_pack_api::rows::store::Row)> {
    let rows = v.stored_rows();
    v.reopen();
    rows
}

fn answer_opening(v: &mut Vault, ask: &OpenAskSeen, reply: Reply, place: Place) {
    let preview = ask.opening.as_ref().expect("safe opening preview");
    let offered = preview
        .choices
        .iter()
        .find(|c| c.choice == reply && c.proof == ProofKind::HolderKey)
        .unwrap_or_else(|| panic!("expected offered choice {reply:?} with HolderKey"));
    assert!(
        !offered.consequence.is_empty(),
        "each offered choice carries a fixed engine consequence"
    );
    assert!(
        !offered.consequence.contains(&preview.requester_reason)
            || preview.requester_reason.is_empty(),
        "consequence must never interpolate requester note"
    );
    let args = AnswerArgs {
        ask: ask.ask,
        reply,
        proof: ProofKind::HolderKey,
        effect: ask.effect,
    };
    let ans = v
        .host()
        .call_with_this_machines_key(offered.call_id, ANSWER, frame(&args).encode(), place)
        .expect("Owner key signs bound answer");
    done(ans, &ANSWER);
}

fn setup_vault_and_agent() -> (Vault, LetIn, Place, Place) {
    let d = declaration();
    let b: FedBody = body();
    let mut v = Vault::open(Build::default().with_pack(d.clone(), b));
    v.install(&d);

    let orchard = v.start_project("orchard", log_place().world);
    let meadow = v.start_project("meadow", log_place().world);

    let agent = v.let_in_agent("Courier", None);
    let here = v.host().gate().machine();
    let named = v.owner_answer(
        machine::NAME_AGENT,
        &(agent.person.0, here, None::<Id>),
        log_place(),
    );
    v.done_or_confirmed(named, &machine::NAME_AGENT);

    // Supply ONLY the ordinary offer power and read to reach the existing request path;
    // NEVER supply the missing risky privilege (`setting.key.fed.owner_open.offer.make`).
    let ordinary_give = Give::new(
        Holder::person(agent.person),
        None,
        [verbs::OFFER_MAKE, powers::READ].into_iter().collect(),
        Reach::Vault,
        GrantKind::Ordinary,
    );
    let given = v.owner_answer(GIVE, &ordinary_give, log_place());
    v.done_or_confirmed(given, &GIVE);

    (v, agent, orchard, meadow)
}

#[test]
fn answer_held_offer() {
    let (mut v, agent, orchard, meadow) = setup_vault_and_agent();
    let owner = v.owner_person();
    let offer_power =
        core_pack_api::act_power_name(verbs::OFFER_MAKE.as_str()).expect("fed.power.offer.make");

    // Pre-check: direct call by the agent lacks `fed.power.offer.make`, enters Check-in directly
    // (lands no offer), and denying it clears the slot cleanly.
    let pre_terms = terms(orchard, "direct-before-ask");
    let CallAnswer::Held { held: pre_held, .. } = v.call(
        Some(agent.key),
        verbs::OFFER_MAKE,
        frame(&OfferArgs { terms: pre_terms }),
        orchard,
    ) else {
        panic!("direct fed.offer.make without power must enter Check-in directly");
    };
    assert!(read_offers(&mut v).offers.is_empty());
    let snap = v.host().gate().store.snapshot();
    let (pre_row, _) = core_gate::call::read_held(&snap, &pre_held).unwrap();
    v.deny_power_ask(pre_row.ask);
    v.tick_after(86_400_001);
    v.ticks(4);

    // -------------------------------------------------------------------------
    // MUST PROVE 1: Attached fed.offer.make -> ordinary ask list shows one risky
    // offer with its place -> answer once -> exact offer lands under that agent
    // and no standing right is left.
    // -------------------------------------------------------------------------
    let reason_once = "Prepare orchard partnership offer once";
    let (terms_once, req_once) = offer_request(orchard, "offer-once", reason_once);
    let held_once = match v.call(Some(agent.key), REQUEST_OPENING, frame(&req_once), orchard) {
        CallAnswer::Held { held, receipt } => {
            assert_eq!(receipt.end, ReceiptEnd::Held);
            assert_eq!(receipt.actor, Holder::person(agent.person));
            assert_eq!(receipt.place, orchard);
            held
        }
        other => panic!("expected Held for attached fed.offer.make: {other:?}"),
    };
    assert!(
        read_offers(&mut v).offers.is_empty(),
        "holding must execute no effect before assent"
    );

    // Asker's own view and status are preserved while waiting.
    let own_held: Vec<OwnHeldActSeen> = v.done_by(Some(agent.key), OWN_HELD_ACTS, &(), log_place());
    assert_eq!(own_held.len(), 1);
    assert_eq!(own_held[0].verb, verbs::OFFER_MAKE);
    assert_eq!(own_held[0].place, orchard);
    let ask_once_id = own_held[0].ask;
    let state_waiting: OwnAskSeen =
        v.done_by(Some(agent.key), OWN_ASK_STATE, &ask_once_id, log_place());
    assert_eq!(state_waiting, OwnAskSeen::Waits);

    // Stored AskRow carries typed PowerAsk + RiskCause with no private reach tags.
    let rows: BTreeMap<RowKey, _> = stored_rows_live(&mut v).into_iter().collect();
    let ask_row: AskRow = rows[&RowKey::by_id(TABLE_ASK, ask_once_id.0)]
        .read()
        .expect("AskRow decodes");
    assert!(ask_row.is_power_ask());
    assert!(ask_row.is_risky());
    assert_eq!(ask_row.power_cause(), Some(RiskCause::RiskyPower));
    assert_eq!(ask_row.missing_power(), Some(&offer_power));
    assert!(
        !ask_row.act.reaches.contains(&Name::new("checkin.opening")),
        "no private opening tag on new AskRow"
    );

    // Ordinary ask list shows ONE risky offer with its place, safe preview, and consequences.
    let open_list: Vec<OpenAskSeen> = v.owner(OPEN_ASKS, &(), log_place());
    assert_eq!(open_list.len(), 1);
    let ask_once = &open_list[0];
    assert_eq!(ask_once.ask, ask_once_id);
    assert!(ask_once.risky, "ordinary ask list shows the risky mark");
    assert_eq!(ask_once.verb, Some(verbs::OFFER_MAKE));
    assert_eq!(ask_once.asker, agent.person);
    assert_eq!(ask_once.place, Some(orchard));
    let preview_once = ask_once.opening.as_ref().expect("safe preview");
    assert!(preview_once.risky);
    assert_eq!(preview_once.requester, agent.person);
    assert_eq!(preview_once.place, orchard);
    assert_eq!(preview_once.reach, Reach::At(orchard));
    assert_eq!(preview_once.requester_reason, reason_once);
    assert!(!preview_once.grant_terms.sets_setting_true);
    let target_proj = preview_once.target.as_ref().expect("attached target");
    assert_eq!(target_proj.verb, verbs::OFFER_MAKE);
    assert_eq!(target_proj.place, orchard);
    assert!(
        preview_once
            .choices
            .iter()
            .any(|c| c.choice == Reply::ApproveOnce)
    );
    assert!(
        preview_once
            .choices
            .iter()
            .any(|c| c.choice == Reply::ApproveAlways)
    );
    assert!(preview_once.choices.iter().any(|c| c.choice == Reply::Deny));

    // Answer once -> tick resumes and lands the exact offer under that agent.
    answer_opening(&mut v, ask_once, Reply::ApproveOnce, orchard);
    let receipts_once = v.ticks(4);
    let applied_once = receipts_once
        .iter()
        .find(|r| r.verb == verbs::OFFER_MAKE && r.end == ReceiptEnd::Applied)
        .expect("resumed fed.offer.make applied");
    assert_eq!(applied_once.actor, Holder::person(agent.person));
    assert_eq!(applied_once.for_whom, Holder::person(agent.person));
    assert_eq!(applied_once.place, orchard);
    assert_ne!(held_once.0, Id::of(Purpose::new("fed.dummy"), &[b"dummy"]));

    let after_once = read_offers(&mut v);
    assert_eq!(after_once.offers.len(), 1);
    assert_eq!(after_once.offers[0].terms, terms_once);
    assert_eq!(after_once.offers[0].state, OfferState::Open);
    assert_eq!(after_once.offers[0].origin, OfferOrigin::MadeHere);

    // Stored offer row is attributed directly to the agent at orchard (never Owner impersonation).
    let offer_rows_once: Vec<_> = stored_rows_live(&mut v)
        .into_iter()
        .filter(|(k, _)| k.table == kinds::OFFER)
        .collect();
    assert_eq!(offer_rows_once.len(), 1);
    assert_eq!(offer_rows_once[0].1.stamp.who, agent.person.0);
    assert_eq!(offer_rows_once[0].1.place, orchard);
    let decoded_offer: Offer = offer_rows_once[0].1.read_in_form().expect("Offer decodes");
    assert_eq!(decoded_offer.terms, terms_once);

    // Asker sees Went; open list is empty; NO standing Grant or Setting or mode row was left.
    let state_went: OwnAskSeen =
        v.done_by(Some(agent.key), OWN_ASK_STATE, &ask_once_id, log_place());
    assert!(matches!(state_went, OwnAskSeen::Went { .. }));
    assert!(v.open_asks().is_empty());
    let shown_after_once: Shown = v.owner(SHOW, &(), log_place());
    assert!(shown_after_once.openings.is_empty());
    assert!(
        shown_after_once
            .grants
            .iter()
            .all(|(g, _)| !g.powers.contains(&offer_power)),
        "ApproveOnce must leave no standing Grant"
    );
    assert!(
        stored_rows_live(&mut v)
            .iter()
            .all(|(k, _)| k.table != TABLE_MODE_ROW),
        "ApproveOnce must write no standing mode row"
    );
    let direct_after_once = v.call(
        Some(agent.key),
        verbs::OFFER_MAKE,
        frame(&OfferArgs {
            terms: terms(orchard, "after-once-blocked"),
        }),
        orchard,
    );
    let CallAnswer::Held { held: h_once, .. } = direct_after_once else {
        panic!("direct offer without act power must enter Check-in: {direct_after_once:?}");
    };
    let ask_after_once = v
        .open_asks()
        .into_iter()
        .find(|a| a.opening.as_ref().is_some_and(|p| p.key == offer_power))
        .expect("missing-power ask after once");
    assert_eq!(
        core_gate::call::read_held(&v.host().gate().store.snapshot(), &h_once)
            .unwrap()
            .0
            .ask,
        ask_after_once.ask
    );
    v.deny_power_ask(ask_after_once.ask);
    v.tick_after(86_400_001);
    v.ticks(4);

    // -------------------------------------------------------------------------
    // MUST PROVE 2: Fresh offer -> accept always -> inspect the single Grant to
    // the asker at that reach -> make a distinct offer without asking -> take
    // the Grant back in one act.
    // -------------------------------------------------------------------------
    let (terms_always, req_always) = offer_request(
        orchard,
        "offer-always",
        "Allow orchard federation offers going forward",
    );
    let CallAnswer::Held { .. } = v.call(
        Some(agent.key),
        REQUEST_OPENING,
        frame(&req_always),
        orchard,
    ) else {
        panic!("expected Held for second attached offer");
    };
    let open_always = v.open_asks();
    assert_eq!(open_always.len(), 1);
    let ask_always = &open_always[0];
    assert!(ask_always.risky);
    assert_eq!(ask_always.verb, Some(verbs::OFFER_MAKE));
    assert_eq!(ask_always.place, Some(orchard));
    let preview_always = ask_always.opening.as_ref().expect("preview");
    let always_offered = preview_always
        .choices
        .iter()
        .find(|c| c.choice == Reply::ApproveAlways && c.proof == ProofKind::HolderKey)
        .expect("ApproveAlways choice");
    let bound_target = always_offered
        .grant_target
        .as_ref()
        .expect("bound durable grant target");
    assert_eq!(
        bound_target.beneficiary,
        GrantBeneficiary::Person(agent.person)
    );
    assert_eq!(bound_target.reach, Reach::At(orchard));

    answer_opening(&mut v, ask_always, Reply::ApproveAlways, orchard);
    let receipts_always = v.ticks(4);
    let applied_always = receipts_always
        .iter()
        .find(|r| r.verb == verbs::OFFER_MAKE && r.end == ReceiptEnd::Applied)
        .expect("ApproveAlways resumed offer landed");
    assert_eq!(applied_always.actor, Holder::person(agent.person));
    assert_eq!(applied_always.place, orchard);
    assert!(v.open_asks().is_empty());

    // Inspect the single standing Grant to the asker at that reach (never a mode row or Setting).
    let shown_always: Shown = v.owner(SHOW, &(), log_place());
    let ended_ids: BTreeSet<_> = shown_always.ends.iter().map(|e| e.grant).collect();
    let standing_grants: Vec<_> = shown_always
        .grants
        .iter()
        .filter(|(g, _)| {
            !ended_ids.contains(&g.id)
                && g.holder == Holder::person(agent.person)
                && g.powers.contains(&offer_power)
        })
        .collect();
    assert_eq!(
        standing_grants.len(),
        1,
        "ApproveAlways issues exactly one personal standing Grant"
    );
    let (personal_grant, _) = standing_grants[0];
    assert_eq!(personal_grant.holder, Holder::person(agent.person));
    assert_eq!(personal_grant.reach, Reach::At(orchard));
    assert_eq!(personal_grant.powers, BTreeSet::from([offer_power.clone()]));
    assert_eq!(
        format!("{:?}", personal_grant.giver),
        format!("Person({owner:?})")
    );
    let grant_id = personal_grant.id;
    assert!(
        shown_always.openings.is_empty(),
        "retired grant.show opening enumeration stays empty while Grant history keeps live ids"
    );
    assert!(
        shown_always.grants.iter().any(|(g, _)| g.id == grant_id),
        "live Grant id stands in grant.show"
    );
    assert!(
        stored_rows_live(&mut v)
            .iter()
            .all(|(k, _)| k.table != TABLE_MODE_ROW),
        "ApproveAlways gives a personal Grant, never a standing mode row"
    );

    // Make a distinct offer DIRECTLY without asking!
    let terms_distinct = terms(orchard, "offer-distinct-standing");
    let (_, distinct_receipt) = done(
        v.call(
            Some(agent.key),
            verbs::OFFER_MAKE,
            frame(&OfferArgs {
                terms: terms_distinct.clone(),
            }),
            orchard,
        ),
        &verbs::OFFER_MAKE,
    );
    assert_eq!(distinct_receipt.end, ReceiptEnd::Applied);
    assert_eq!(distinct_receipt.actor, Holder::person(agent.person));
    assert_eq!(distinct_receipt.place, orchard);
    assert!(
        distinct_receipt.under.contains(&grant_id.0),
        "direct offer cites the standing Grant"
    );
    assert!(v.open_asks().is_empty());

    let after_distinct = read_offers(&mut v);
    assert_eq!(after_distinct.offers.len(), 3);
    assert!(after_distinct.offers.iter().any(|o| o.terms == terms_once));
    assert!(
        after_distinct
            .offers
            .iter()
            .any(|o| o.terms == terms_always)
    );
    assert!(
        after_distinct
            .offers
            .iter()
            .any(|o| o.terms == terms_distinct)
    );

    // Reach scoping: a different project (`meadow`) is NOT opened by the `orchard` Grant.
    let meadow_ans = v.call(
        Some(agent.key),
        verbs::OFFER_MAKE,
        frame(&OfferArgs {
            terms: terms(meadow, "meadow-out-of-reach"),
        }),
        meadow,
    );
    let CallAnswer::Held { .. } = meadow_ans else {
        panic!("out-of-reach meadow offer must enter Check-in: {meadow_ans:?}");
    };
    let meadow_ask = v
        .open_asks()
        .into_iter()
        .find(|a| a.opening.as_ref().is_some_and(|p| p.key == offer_power))
        .expect("meadow missing-power ask");
    v.deny_power_ask(meadow_ask.ask);
    v.tick_after(86_400_001);
    v.ticks(4);

    // Take the Grant back in ONE act -> further direct offers enter Check-in again.
    let take_back_ans = v.owner_answer(TAKE_BACK, &grant_id, log_place());
    let (_, tb_receipt) = done(take_back_ans, &TAKE_BACK);
    assert_eq!(tb_receipt.end, ReceiptEnd::Applied);
    let shown_after_tb: Shown = v.owner(SHOW, &(), log_place());
    assert!(shown_after_tb.openings.is_empty());
    let after_tb_ans = v.call(
        Some(agent.key),
        verbs::OFFER_MAKE,
        frame(&OfferArgs {
            terms: terms(orchard, "after-take-back"),
        }),
        orchard,
    );
    let CallAnswer::Held { .. } = after_tb_ans else {
        panic!("revoked orchard offer must enter Check-in: {after_tb_ans:?}");
    };
    let after_tb_ask = v
        .open_asks()
        .into_iter()
        .find(|a| a.opening.as_ref().is_some_and(|p| p.key == offer_power))
        .expect("after take_back missing-power ask");
    v.deny_power_ask(after_tb_ask.ask);
    v.tick_after(86_400_001);
    v.ticks(4);
    assert_eq!(read_offers(&mut v).offers.len(), 3);

    // -------------------------------------------------------------------------
    // MUST PROVE 3: Deny a fresh attached offer; the caller sees the refusal and
    // no offer lands.
    // -------------------------------------------------------------------------
    let (terms_deny, req_deny) = offer_request(orchard, "offer-denied", "Denied orchard offer");
    let CallAnswer::Held { .. } =
        v.call(Some(agent.key), REQUEST_OPENING, frame(&req_deny), orchard)
    else {
        panic!("expected Held for offer to deny");
    };
    let open_deny = v.open_asks();
    assert_eq!(open_deny.len(), 1);
    let ask_deny = &open_deny[0];
    assert!(ask_deny.risky);
    assert_eq!(ask_deny.verb, Some(verbs::OFFER_MAKE));
    assert_eq!(ask_deny.place, Some(orchard));

    answer_opening(&mut v, ask_deny, Reply::Deny, orchard);
    let receipts_deny = v.ticks(4);
    let dropped_receipt = receipts_deny
        .iter()
        .find(|r| r.verb == verbs::OFFER_MAKE && r.end == ReceiptEnd::Dropped)
        .expect("denied offer dropped");
    assert_eq!(dropped_receipt.actor, Holder::person(agent.person));
    assert_eq!(dropped_receipt.word, Some(Name::new("gate.ask_denied")));

    // Caller sees the refusal in its own ask state and held list; no offer lands; cooldown holds.
    let denied_state: OwnAskSeen =
        v.done_by(Some(agent.key), OWN_ASK_STATE, &ask_deny.ask, log_place());
    assert!(
        matches!(denied_state, OwnAskSeen::Ended { ref word, .. } if word.as_str() == "gate.ask_denied"),
        "caller must see gate.ask_denied refusal: {denied_state:?}"
    );
    let remaining_held: Vec<OwnHeldActSeen> =
        v.done_by(Some(agent.key), OWN_HELD_ACTS, &(), log_place());
    assert!(remaining_held.is_empty());
    assert!(v.open_asks().is_empty());

    let final_offers = read_offers(&mut v);
    assert_eq!(final_offers.offers.len(), 3);
    assert!(
        final_offers.offers.iter().all(|o| o.terms != terms_deny),
        "denied offer must never land"
    );

    // Re-asking immediately during denial cooldown is refused (`checkin.opening_asked_too_soon`).
    let (_, req_too_soon) = offer_request(orchard, "offer-too-soon", "Retry immediately");
    let too_soon = refused(v.call(
        Some(agent.key),
        REQUEST_OPENING,
        frame(&req_too_soon),
        orchard,
    ));
    assert_eq!(too_soon.word, req_words::OPENING_ASKED_TOO_SOON);

    // Reopen vault: final state persists cleanly across restart.
    v.reopen();
    let persisted = read_offers(&mut v);
    assert_eq!(persisted.offers.len(), 3);
    assert!(v.open_asks().is_empty());
    let _: ReadAnswer =
        decode(&done(v.owner_answer(verbs::READ, &(), log_place()), &verbs::READ).0);
}
