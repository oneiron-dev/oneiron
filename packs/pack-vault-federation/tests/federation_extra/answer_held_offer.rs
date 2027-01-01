use core_checkin::{ProofKind, Reply, RiskCause, TABLE_MODE_ROW};
use core_gate::core_body::part_b::{
    checkin::{ANSWER, AnswerArgs, OWN_ASK_STATE, OWN_HELD_ACTS, OwnAskSeen, OwnHeldActSeen},
    grant::{SHOW, Shown, TAKE_BACK},
    opening_request::{GrantBeneficiary, OpeningRequest, OpeningTarget, REQUEST_OPENING, words},
};
use core_gate::{CallAnswer, ReceiptEnd};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, Reach, owner_open_key, powers};
use core_pack_api::rows::scope::Place;
use core_vault::log::log_place;
use pack_vault_federation::forms::{Offer, OfferArgs, OfferOrigin, OfferState, ReadAnswer};
use pack_vault_federation::{kinds, verbs::OFFER_MAKE};
use proofs_host::openings::{opening_of, plain};
use proofs_host::{Giver, GrantId, LetIn, Vault, done, refused};

fn offer(place: Place, label: &str) -> OfferArgs {
    let id = Id::of(Purpose::new("fed.answer_held_offer"), &[label.as_bytes()]);
    OfferArgs {
        terms: super::terms(place, id),
    }
}

fn request(place: Place, reason: &str) -> OpeningRequest {
    OpeningRequest {
        key: owner_open_key(OFFER_MAKE.as_str()).unwrap(),
        requester_reason: reason.into(),
        target: Some(OpeningTarget {
            verb: OFFER_MAKE,
            frame: plain(&offer(place, reason)).encode(),
        }),
    }
}

fn offers(v: &mut Vault) -> Vec<Offer> {
    let read: ReadAnswer = v.owner(pack_vault_federation::verbs::READ, &(), log_place());
    read.offers
}

fn answer(
    v: &mut Vault,
    agent: &LetIn,
    place: Place,
    reason: &str,
    reply: Reply,
) -> Option<GrantId> {
    let holder = Holder::person(agent.person);
    let power = opening_of(&OFFER_MAKE);
    let before = offers(v);
    let settings = v.setting_history_snapshot();
    let ask = request(place, reason);
    let CallAnswer::Held { held, receipt } =
        v.call(Some(agent.key), REQUEST_OPENING, plain(&ask), place)
    else {
        panic!("expected held offer: {reason}");
    };
    assert_eq!(
        (receipt.end, receipt.actor, receipt.place),
        (ReceiptEnd::Held, holder, place)
    );
    assert_eq!(offers(v), before);

    let (id, row) = {
        let snapshot = v.host().gate().store.snapshot();
        let id = core_gate::call::read_held(&snapshot, &held).unwrap().0.ask;
        (id, core_checkin::read_ask(&snapshot, id).unwrap().0)
    };
    assert!(row.is_power_ask() && row.is_risky());
    assert_eq!(row.power_cause(), Some(RiskCause::RiskyPower));
    assert_eq!(row.missing_power(), Some(&power));
    assert!(!row.act.reaches.contains(&Name::new("checkin.opening")));
    let own = |v: &mut Vault| -> Vec<OwnHeldActSeen> {
        v.done_by(Some(agent.key), OWN_HELD_ACTS, &(), log_place())
    };
    let state = |v: &mut Vault| -> OwnAskSeen {
        v.done_by(Some(agent.key), OWN_ASK_STATE, &id, log_place())
    };
    let [pending]: [_; 1] = own(v).try_into().unwrap();
    assert_eq!(
        (pending.ask, pending.verb, pending.place),
        (id, OFFER_MAKE, place)
    );
    assert_eq!(state(v), OwnAskSeen::Waits);

    v.reopen();
    let [ask]: [_; 1] = v.open_asks().try_into().unwrap();
    assert!(ask.risky);
    assert_eq!((ask.ask, ask.asker), (id, agent.person));
    assert_eq!(
        (ask.verb.clone(), ask.place),
        (Some(OFFER_MAKE), Some(place))
    );
    let preview = ask.opening.as_ref().unwrap();
    assert!(preview.risky && !preview.grant_terms.sets_setting_true);
    assert_eq!((preview.requester, preview.place), (agent.person, place));
    assert_eq!(preview.reach, Reach::At(place));
    assert_eq!(preview.requester_reason, reason);
    let target = preview.target.as_ref().unwrap();
    assert_eq!(target.verb, OFFER_MAKE);
    assert_eq!(target.place, place);
    let choice = |r| {
        preview
            .choices
            .iter()
            .find(|c| c.choice == r && c.proof == ProofKind::HolderKey)
            .unwrap()
    };
    for r in [Reply::ApproveOnce, Reply::ApproveAlways, Reply::Deny] {
        let text = &choice(r).consequence;
        assert!(!text.is_empty() && !text.contains(reason));
    }
    let grant = choice(Reply::ApproveAlways).grant_target.as_ref().unwrap();
    assert_eq!(grant.beneficiary, GrantBeneficiary::Person(agent.person));
    assert_eq!(grant.reach, Reach::At(place));
    let args = AnswerArgs {
        ask: id,
        reply,
        proof: ProofKind::HolderKey,
        effect: ask.effect,
    };
    let signed = v
        .host()
        .call_with_this_machines_key(choice(reply).call_id, ANSWER, plain(&args).encode(), place)
        .unwrap();
    done(signed, &ANSWER);
    let receipt = v
        .ticks(4)
        .into_iter()
        .find(|r| r.verb == OFFER_MAKE)
        .unwrap();
    assert_eq!(receipt.actor, holder);
    assert!(v.open_asks().is_empty() && own(v).is_empty());
    assert_eq!(v.setting_history_snapshot(), settings);
    let shown: Shown = v.owner(SHOW, &(), log_place());
    assert!(shown.openings.is_empty());
    let rows = v.rows_and_reopen();
    assert!(!rows.iter().any(|(k, _)| k.table == TABLE_MODE_ROW));
    if reply == Reply::Deny {
        let denied = Name::new("gate.ask_denied");
        assert_eq!(receipt.end, ReceiptEnd::Dropped);
        assert_eq!(receipt.word, Some(denied.clone()));
        assert!(matches!(state(v),OwnAskSeen::Ended{word,..} if word==denied));
        assert_eq!(offers(v), before);
        assert!(
            !v.standing_grants()
                .iter()
                .any(|g| g.holder == holder && g.powers.contains(&power))
        );
        return None;
    }
    assert_eq!(receipt.end, ReceiptEnd::Applied);
    assert_eq!((receipt.for_whom, receipt.place), (holder, place));
    assert!(matches!(state(v), OwnAskSeen::Went { .. }));
    let after = offers(v);
    assert_eq!(after.len(), before.len() + 1);
    let expected = offer(place, reason).terms;
    let added = after.iter().find(|o| o.terms == expected).unwrap();
    assert_eq!(
        (added.state, added.origin),
        (OfferState::Open, OfferOrigin::MadeHere)
    );
    let stored: Vec<_> = rows
        .iter()
        .filter(|(k, _)| k.table == kinds::OFFER)
        .collect();
    assert_eq!(stored.len(), after.len());
    for (_, row) in stored {
        assert_eq!((row.stamp.who, row.place), (agent.person.0, place));
        let saved: Offer = row.read_in_form().unwrap();
        assert!(after.contains(&saved));
    }

    let grants: Vec<_> = shown
        .grants
        .into_iter()
        .map(|(g, _)| g)
        .filter(|g| g.powers.contains(&power))
        .collect();
    if reply == Reply::ApproveOnce {
        assert!(grants.is_empty());
        return None;
    }
    let [grant]: [_; 1] = grants.try_into().unwrap();
    assert!(!shown.ends.iter().any(|end| end.grant == grant.id));
    assert_eq!(grant.holder, holder);
    assert_eq!(grant.reach, Reach::At(place));
    assert_eq!(grant.powers, [power].into());
    assert_eq!(grant.giver, Giver::Person(v.owner_person()));
    Some(grant.id)
}

#[test]
fn answer_held_offer() {
    let mut v = super::vault();
    let [orchard, meadow] = ["orchard", "meadow"].map(|p| v.start_project(p, log_place().world));
    let agent = v.let_in_agent("Courier", None);
    v.name_agent(agent.person);
    let holder = Holder::person(agent.person);
    v.give(holder, None, &[OFFER_MAKE, powers::READ], Reach::Vault);
    let direct = |v: &mut Vault, place, label: &str| {
        v.call(
            Some(agent.key),
            OFFER_MAKE,
            plain(&offer(place, label)),
            place,
        )
    };
    let blocked = |v: &mut Vault, place, label: &str| {
        let prior = offers(v);
        let call = direct(v, place, label);
        assert_eq!(offers(v), prior);
        let [ask]: [_; 1] = v.open_asks().try_into().unwrap();
        assert_eq!(ask.opening.unwrap().key, opening_of(&OFFER_MAKE));
        v.deny_held_power(call, &OFFER_MAKE);
        v.tick_after(86_400_001);
        v.ticks(4);
        assert_eq!(offers(v), prior);
    };
    assert!(offers(&mut v).is_empty());
    blocked(&mut v, orchard, "before");
    assert_eq!(
        answer(&mut v, &agent, orchard, "offer once", Reply::ApproveOnce),
        None
    );
    blocked(&mut v, orchard, "after once");
    let id = answer(
        &mut v,
        &agent,
        orchard,
        "offer always",
        Reply::ApproveAlways,
    )
    .unwrap();

    let (_, receipt) = done(direct(&mut v, orchard, "distinct"), &OFFER_MAKE);
    assert_eq!(receipt.end, ReceiptEnd::Applied);
    assert_eq!((receipt.actor, receipt.place), (holder, orchard));
    assert!(receipt.under.contains(&id.0));
    assert!(v.open_asks().is_empty());
    let accepted = offers(&mut v);
    assert_eq!(accepted.len(), 3);
    for reason in ["offer once", "offer always", "distinct"] {
        let terms = offer(orchard, reason).terms;
        assert!(accepted.iter().any(|o| o.terms == terms));
    }
    blocked(&mut v, meadow, "sibling");
    let (_, taken) = done(v.owner_answer(TAKE_BACK, &id, log_place()), &TAKE_BACK);
    assert_eq!(taken.end, ReceiptEnd::Applied);
    let shown: Shown = v.owner(SHOW, &(), log_place());
    assert!(shown.openings.is_empty() && shown.ends.iter().any(|e| e.grant == id));
    blocked(&mut v, orchard, "revoked");

    assert_eq!(
        answer(&mut v, &agent, orchard, "offer denied", Reply::Deny),
        None
    );
    let retry = plain(&request(orchard, "retry immediately"));
    assert_eq!(
        refused(v.call(Some(agent.key), REQUEST_OPENING, retry, orchard)).word,
        words::OPENING_ASKED_TOO_SOON
    );
    v.reopen();
    assert_eq!(offers(&mut v), accepted);
    assert!(v.open_asks().is_empty());
}
