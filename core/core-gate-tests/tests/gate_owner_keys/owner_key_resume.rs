//! `grant.resume` gives a Grant that paused for want of use its life back: by the Owner, or by whom he opened it to
//! with an opening that is itself alive. Nobody resumes a Grant of their own, and a Grant that ended stays ended.

use crate::laboratory::*;
use core_base::register::Name;
use core_checkin::Reply;
use core_decls::grant::keys::AGENT_ACCESS_PAUSES_AFTER_UNUSED_MS;
use core_decls::grant::{EndChoice, GrantId, GrantKind, pack_holder, powers};
use core_decls::schedule::DAY_MS;
use core_decls::setting::Value;
use core_gate::CallAnswer;
use core_gate::core_body::part_b::grant::{GIVE, RESUME};
use core_gate::core_body::part_b::machine::READ as READ_MACHINES;
use core_gate::open::vault_place;
use core_grant::GrantState;
use core_grant::words::{MISSING_POWER, OWN_WIDENING, PAUSED, UNKNOWN_GRANT};
use core_rows::scope::Moment;

const PAUSE: u64 = 3 * DAY_MS;

fn lab() -> Lab {
    let mut lab = Lab::with_packs(vec![probe()]);
    lab.set(
        AGENT_ACCESS_PAUSES_AFTER_UNUSED_MS,
        Value::Int(PAUSE as i64),
    );
    lab
}

/// What this person's reading comes to: nothing, or the word it is refused with.
fn reads(lab: &mut Lab, who: &Device) -> Option<Name> {
    match lab.call(who, READ_MACHINES, &()) {
        CallAnswer::Refused { refusal, .. } => Some(refusal.word),
        CallAnswer::Done { .. } => None,
        other => panic!("unexpected machine read: {other:?}"),
    }
}

#[test]
fn owner_key_resume() {
    let mut lab = lab();
    let [scout, ended, expired, quin] =
        ["Scout", "Ended", "Expired", "Quin"].map(|who| lab.let_in_agent(who, &[]));
    let [works, gone, own] =
        [&scout, &ended, &quin].map(|who| lab.give(who.holder(), &[powers::READ]));
    let mut ending = grant_of(expired.holder(), &[powers::READ]);
    ending.kind = GrantKind::OrdinaryEnding {
        end: EndChoice::At(Moment(lab.clock + DAY_MS)),
    };
    let past = granted(&lab.owner(GIVE, &ending));
    let of_the_pack = lab.give(pack_holder(&PROBE), &[powers::READ]);
    lab.take_back(gone);
    lab.later(PAUSE + 5_000);
    assert_eq!(reads(&mut lab, &scout), Some(PAUSED));

    // Quin's own two Grants live, and the one he works by is paused: he resumes another's, never his own
    let ordinary = lab.give(quin.holder(), &[RESUME, RELAY]);
    lab.give(pack_holder(&PROBE), &[RESUME]);
    let opening = lab.open_to(&quin, &RESUME);
    let own_ones = [own, ordinary, opening];
    for his in own_ones {
        assert_eq!(refused(lab.call(&quin, RESUME, &his)).word, OWN_WIDENING);
    }
    let unknown = GrantId::of(&[b"no such Grant"]);
    assert_eq!(
        refused(lab.call(&quin, RESUME, &unknown)).word,
        UNKNOWN_GRANT
    );
    done(lab.call(&quin, RESUME, &works));
    assert_eq!(reads(&mut lab, &scout), None);
    assert_eq!(reads(&mut lab, &quin), Some(PAUSED));

    // what ended, by the Owner's hand or by its own end, is not brought back
    for (grant, who) in [(gone, &ended), (past, &expired)] {
        let before = lab
            .gate
            .folded
            .grant
            .grant(&grant)
            .map(|(g, state)| (g.clone(), state));
        done(lab.call(&quin, RESUME, &grant));
        let after = lab
            .gate
            .folded
            .grant
            .grant(&grant)
            .map(|(g, state)| (g.clone(), state));
        assert_eq!(after, before);
        assert_eq!(reads(&mut lab, who), Some(MISSING_POWER));
    }
    assert_eq!(
        lab.gate.folded.grant.grant(&gone).unwrap().1,
        GrantState::Ended
    );

    // Role switch + pack act power opens it through a pack too, and neither the pack nor its caller resumes their own.
    lab.give_role(quin.holder(), core_decls::grant::roles::MEMBER);
    let pack_open = lab.give(
        core_decls::grant::pack_holder(&PROBE),
        &[opening_of(&RESUME).1],
    );
    lab.open_to_all(&RESUME, true);
    for his in [of_the_pack, ordinary] {
        let inner = lab.through_a_pack(&quin, RESUME, &his);
        assert_eq!(inner, Inner::Refused(OWN_WIDENING));
    }
    let other = lab.through_a_pack(&quin, RESUME, &works);
    assert_eq!(other, Inner::Done(vec![]));
    lab.open_to_all(&RESUME, false);
    lab.take_back(pack_open);

    // An opening that paused opens nothing, itself included; once the Owner resumes it, it does.
    lab.later(PAUSE + 5_000);
    lab.owner(RESUME, &ordinary);
    for grant in [works, opening] {
        assert_eq!(
            refused(lab.call(&quin, RESUME, &grant)).word,
            core_grant::words::PAUSED
        );
    }
    lab.owner(RESUME, &opening);
    done(lab.call(&quin, RESUME, &works));
    assert_eq!(reads(&mut lab, &scout), None);
}

#[test]
fn opening_signal_resume() {
    let mut lab = lab();
    let calls = [lab.owner_grant(), GrantId::of(&[b"no such Grant"])];
    lab.is_refused_before_it_waits(&RESUME, &RESUME, vault_place(), &calls);

    // an opening taken back while the act waits is gone when the act resumes
    let mina = lab.let_in("Mina", &[RESUME]);
    lab.asks_first(mina.person, true);
    let opening = lab.open_to(&mina, &RESUME);
    let (waits, _) = held(lab.call(&mina, RESUME, &calls[0]));
    lab.take_back(opening);
    done(lab.answer(OWNER, waits, Reply::ApproveOnce));
    let refused = lab.tick().refused;
    assert!(
        refused
            .iter()
            .any(|r| r.word == core_grant::words::MISSING_POWER),
        "{refused:?}"
    );
}
