use super::*;
use crate::types::CarriedBy;
use core_grant::Basis;
use core_pack_api::{CarrySessionId, ContentHash, Pin};

fn setup() -> (People, TestStore, VerbDecl) {
    let p = People::new(&["ann", "bob"], &[]);
    let mut core = core_declaration();
    let verb = VerbDecl {
        power: powers::READ,
        ..VerbDecl::read(read_own::READ_OWN, n("people.nothing"), n("people.person"))
    };
    core.verbs.push(verb.clone());
    let db = TestStore::new(&p, &core, &[]);
    (p, db, verb)
}

#[test]
fn carried_session_forward_stays_on_grant_path() {
    let (mut p, db, verb) = setup();
    let bob = p.holder("bob");
    let outer = CallId(id("outer"));
    let carry = CarriedBy {
        session: CarrySessionId(id("session")),
        bridge: n("bridge"),
        pin: Pin {
            name: n("bridge"),
            version: Version::new(1, 0, 0),
            hash: ContentHash([1; 32]),
        },
        step: outer,
        work: id("work"),
    };
    let actor = ProvedActor::Carried {
        outer,
        first: bob,
        chain: vec![bob],
        owner_grade: false,
        sign_in_alone: false,
    };
    let input = input_at(world("a"));
    let origin = nested(vec![bob], Some(carry));
    let check =
        |read: &ReadState| judge_power_of_call_at(read, &verb, &actor, &origin, None, &input);
    assert_eq!(
        word_of(check(&db.read_at(&p, 100))),
        core_grant::words::MISSING_POWER
    );
    let grant = p.give(bob, &[powers::READ], Reach::At(input.place));
    let allowed = check(&db.read_at(&p, 100)).unwrap();
    assert!(allowed.read_own.is_none());
    assert_eq!(
        allowed.allowed.under,
        [core_grant::Under {
            holder: bob,
            basis: Basis::Grant(grant)
        }]
    );
    p.take_back("ann", grant);
    assert_eq!(
        word_of(check(&db.read_at(&p, 100))),
        core_grant::words::MISSING_POWER
    );
}

#[test]
fn recheck_at_write_requires_live_standing_and_witness() {
    let (mut p, db, _) = setup();
    let bob = p.person("bob");
    let req = request(&p, "bob", "people.read_own", ActInput::default());
    let live = db.read_at(&p, 100);
    p.people.put_out(&bob);
    let out = db.read_at(&p, 100);
    let program = CallReq {
        call: CallId(id("program")),
        presented: Presented::OneMachine,
        ..req.clone()
    };
    for (origin, request) in [
        (Origin::Host, req),
        (nested(vec![Holder::person(bob)], None), program),
    ] {
        let mut j = call_from(&live, &request, &origin).unwrap();
        assert!(j.power.read_own.is_some());
        judge_again(&live, &j).unwrap();
        assert_eq!(word_of(judge_again(&out, &j)), crate::words::POWER_ENDED);
        j.power.read_own = None;
        assert_eq!(word_of(judge_again(&live, &j)), crate::words::POWER_ENDED);
    }
}
