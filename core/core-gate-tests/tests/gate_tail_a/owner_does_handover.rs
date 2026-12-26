//! A device hand-over: a sign-in (or a device) of the Owner's asks for one more key, and the first other device of
//! his that approves performs it with its own signature. What is asked stays as it was filed, and settles once.

#[path = "../laboratory/mod.rs"]
mod laboratory;
use core_base::register::Name;
use core_checkin::ask::{KIND_HANDOVER, handover_key, read_handover};
use core_checkin::words::*;
use core_checkin::{AskId, AskState, ProofKind, Reply, Settlement, read_ask};
use core_gate::core_body::part_b::checkin::{ANSWER, AnswerArgs, HANDOVER, HandoverTarget};
use core_gate::core_body::part_b::people::REMOVE_KEY;
use core_gate::open::vault_place;
use core_people::acts::{KIND_KEY_ENROLLED, KeyClass, KeyEnrolment};
use core_rows::store::{Batch, Draft};
use core_vault::log;
use laboratory::*;

/// A hand-over to `new` asked for by `by`: the approval of it.
fn file(lab: &mut Lab, by: Option<&Device>, new: &Device) -> AnswerArgs {
    let args = new.handover(&lab.gate);
    let ask: AskId = lab.read(by, HANDOVER, &args);
    AnswerArgs {
        ask,
        reply: Reply::ApproveOnce,
        proof: ProofKind::HolderKey,
        effect: read_handover(&lab.rows(), ask).unwrap().0.effect,
    }
}

#[track_caller]
fn not_taken(lab: &mut Lab, by: Option<&Device>, answer: &AnswerArgs, word: Name) {
    assert_eq!(refused(lab.call(by, ANSWER, answer)).word, word);
}

/// The devices whose signature enrolled this one.
fn enrolled_by(lab: &Lab, new: &Device) -> Vec<core_secret::PublicKey> {
    let acts = log::acts(&lab.rows()).into_iter();
    let of_new = |act: &core_vault::SignedAct| {
        act.body.kind == KIND_KEY_ENROLLED
            && decode::<KeyEnrolment>(&act.body.payload).key == new.public()
    };
    acts.filter(of_new).map(|act| act.body.signer).collect()
}

#[test]
fn owner_does_handover() {
    let mut lab = Lab::hosted();
    let a = lab.first_owner_key();
    let [b, c, d, e] = [(); 4].map(|_| Device::new(lab.owner));

    let approve = file(&mut lab, OWNER, &b);
    assert!(lab.asks(OWNER).is_empty(), "a sign-in may not confirm it");
    let target = HandoverTarget {
        person: lab.owner,
        key: b.public(),
        class: KeyClass::Device,
    };
    assert_eq!(lab.asks(&a)[0].target, Some(target));
    let with = |change: fn(&mut AnswerArgs)| {
        let mut answer = approve.clone();
        change(&mut answer);
        answer
    };
    not_taken(&mut lab, OWNER, &approve, PROOF_NOT_ACCEPTED);
    let by_hand = with(|x| x.proof = ProofKind::ConfirmByHand);
    not_taken(&mut lab, Some(&a), &by_hand, PROOF_NOT_ACCEPTED);
    let forever = with(|x| x.reply = Reply::StopAsking);
    not_taken(&mut lab, Some(&a), &forever, FLOOR_NOT_LOOSENED);
    let other = with(|x| x.effect = id("another effect"));
    not_taken(&mut lab, Some(&a), &other, OTHER_EFFECT);

    let frame = lab.frame(&ANSWER, encode(&approve), vault_place());
    let req = lab.request(ANSWER, frame, vault_place());
    let settled: Option<Settlement> = decode(&done(lab.tell(&a, &req)).0);
    assert_eq!(settled.as_ref().unwrap().by, [lab.owner]);
    assert_eq!(
        decode::<Option<Settlement>>(&done(lab.tell(&a, &req)).0),
        settled
    );
    assert_eq!(enrolled_by(&lab, &b), [a.public()]);
    assert_eq!(lab.key_stands(&b), Some(true));

    // Two devices race: the first that commits wins, not the first that was asked to sign.
    let approve = file(&mut lab, OWNER, &c);
    let frame = lab.frame(&ANSWER, encode(&approve), vault_place());
    let req = lab.request(ANSWER, frame, vault_place());
    let signed = lab.signed_in_advance(&a, &req);
    done(lab.call(&b, ANSWER, &approve));
    lab.gate.hand_signed_acts(req.call, signed);
    assert_eq!(refused(lab.tell(&a, &req)).word, ALREADY_SETTLED);
    assert_eq!(enrolled_by(&lab, &c), [b.public()]);

    // The device that asks does not answer itself.
    let approve = file(&mut lab, Some(&a), &d);
    not_taken(&mut lab, Some(&a), &approve, OWN_ASK);
    done(lab.call(&b, ANSWER, &approve));
    assert_eq!(enrolled_by(&lab, &d), [b.public()]);

    let mut deny = file(&mut lab, OWNER, &e);
    deny.reply = Reply::Deny;
    done(lab.call(&b, ANSWER, &deny));
    deny.reply = Reply::ApproveOnce;
    not_taken(&mut lab, Some(&a), &deny, ALREADY_SETTLED);
    assert_eq!(lab.key_stands(&e), None);

    lab = lab.reopen();
    assert!(lab.tick().refused.is_empty());
    not_taken(&mut lab, Some(&b), &approve, ALREADY_SETTLED);
    let row = read_ask(&lab.rows(), approve.ask).unwrap().0;
    assert_eq!(row.state, AskState::Spent);
    assert!(read_handover(&lab.rows(), approve.ask).is_err());
    assert_eq!(enrolled_by(&lab, &d).len(), 1);
}

#[test]
fn tampered_stored_handover_request_is_refused_without_enrolling() {
    let mut lab = Lab::hosted();
    let a = lab.first_owner_key();
    let [new, attacker] = [(); 2].map(|_| Device::new(lab.owner));
    let approve = file(&mut lab, OWNER, &new);
    let filed = read_handover(&lab.rows(), approve.ask).unwrap().0;
    let other = file(&mut lab, OWNER, &attacker);
    let other = read_handover(&lab.rows(), other.ask).unwrap().0;
    let mut bad = [filed.clone(), filed.clone(), filed];
    bad[0].frame = other.frame;
    bad[1].verb = REMOVE_KEY;
    bad[2].call = id("another call");
    for row in bad {
        let key = handover_key(approve.ask);
        let draft = Draft::of(key, KIND_HANDOVER, vault_place(), &row);
        lab.plant(Batch::new().put(draft));
        not_taken(&mut lab, Some(&a), &approve, OTHER_EFFECT);
    }
    assert_eq!([&new, &attacker].map(|x| lab.key_stands(x)), [None, None]);
}
