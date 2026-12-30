//! The failover and place binding of ruling R1 ([`Cover`]): a second act of a verb goes under the yes only when no
//! request left through the earlier acts of that verb (whether the request left from the act itself or from a fill
//! below it), and only when the nested act's judged place sits at or inside the held act's judged place.

use super::{Cover, FrozenActor, FrozenOrigin, HeldAct, Spent};
use crate::judge::{
    ActPowerJudgedRoute, Audience, Judged, Money, Power, ProvedActor, WaitFacts, Waits,
};
use crate::types::{CallId, HeldId, Origin, Times};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_checkin::{Act, Actor, AskId, GoBasis, Undo as CheckinUndo, classes};
use core_decls::grant::{GrantBasis, Holder};
use core_decls::setting::Value;
use core_grant::{Allowed, Reach};
use core_machine::AgentReach;
use core_pack_api::{
    Access, Callers, InputRead, PlaceFrom, SettingsInForce, ShownTo, Undo, VerbDecl,
};
use core_people::{PersonId, PersonKind};
use core_rows::scope::{Axis, Moment, Place};
use core_scope::{ParentChain, Roster};
use std::collections::{BTreeMap, BTreeSet};

const PACK: Name = Name::new("hub");
const SEND: Name = Name::new("hub.tag");
const ATTEMPT: Name = Name::new("hub.attempt");
const CLASS: Name = classes::OUTBOUND_SEND;
const TEST_PURPOSE: Purpose = Purpose::new("test.gate.cover.place_binding");

fn tid(label: &str) -> Id {
    Id::of(TEST_PURPOSE, &[label.as_bytes()])
}

fn test_judged(call: CallId, verb: Name, owner: Name, place: Place, person: PersonId) -> Judged {
    let holder = Holder::person(person);
    let power = Power::from_act_power(
        verb.clone(),
        vec![holder],
        place,
        Reach::At(place),
        ParentChain::alone(place),
        Value::Map(BTreeMap::new()),
        Allowed {
            under: Vec::new(),
            line_maxima: BTreeMap::new(),
        },
        AgentReach::Acts,
        false,
        GrantBasis::None,
        ActPowerJudgedRoute::NestedNonForwarded { for_self: true },
        Vec::new(),
    );
    let verb_decl = VerbDecl {
        name: verb.clone(),
        input: Name::new("hub.in"),
        output: Name::new("hub.out"),
        access: Access::Write {
            class: CLASS,
            undo: Undo::OneWay,
        },
        effects: Vec::new(),
        losses: Vec::new(),
        place: PlaceFrom::Call,
        shows_to: ShownTo::Caller,
        money: None,
        answer_not_kept: false,
        power: verb,
        reads_recipients: false,
        ports: Vec::new(),
        on_outcome: None,
        fills: None,
        callers: Callers::HoldersOfPower,
        logged_in: None,
        output_placement: None,
    };
    Judged {
        call,
        verb: verb_decl,
        owner,
        actor: ProvedActor::Carried {
            outer: CallId::of(&[b"outer held send"]),
            first: holder,
            chain: vec![holder],
            owner_grade: true,
            sign_in_alone: false,
        },
        for_whom: holder,
        input: InputRead {
            place,
            audience: Vec::new(),
            money: None,
            args: Vec::new(),
            recipients: Vec::new(),
        },
        power,
        settings: SettingsInForce::new(),
        readers: Vec::new(),
        audience: Audience {
            destination: Roster {
                of: tid("dest"),
                members: Vec::new(),
            },
            contacts: Vec::new(),
            readers: Vec::new(),
            route: None,
            proved_members: BTreeSet::new(),
        },
        wait: Waits::Go(GoBasis::NeverAsk {
            bypassed_by: Vec::new(),
        }),
        money: Money::None,
        times: Times {
            recording: Moment(1),
            authority: Moment(1),
        },
        seq: 1,
    }
}

fn test_wait_facts(call: CallId, place: Place, person: PersonId) -> WaitFacts {
    let held = HeldId::of(&[&call.0.to_stored()]);
    WaitFacts {
        act: Act {
            held_act: held.0,
            effect: tid("inner-effect"),
            class: CLASS,
            reaches: BTreeSet::new(),
            undo: CheckinUndo::OneWay,
            reach: Reach::At(place),
            place,
            reads_only: false,
            own_data: None,
            owner_own: None,
            statutory_request: false,
        },
        actor: Actor {
            person,
            kind: PersonKind::Human,
            role: None,
            is_owner: true,
        },
        held,
        granted: BTreeSet::new(),
        standing_grant: false,
        persons_default: false,
        run_proposal: false,
        never_answers: BTreeSet::new(),
    }
}

/// The yes to the held send `SEND`, with its first attempt and that attempt's fill gone under it.
fn after_one_attempt() -> (Cover, CallId) {
    let (held, attempt, fill) = (
        CallId::of(&[b"the held send"]),
        CallId::of(&[b"the first attempt"]),
        CallId::of(&[b"its fill"]),
    );
    let gone = |verb: Name, call: CallId, outer: Option<CallId>, sent: bool| Spent {
        verb,
        call,
        outer,
        held: None,
        sent,
    };
    let spent = vec![
        gone(SEND, held, None, true),
        gone(ATTEMPT, attempt, Some(held), false),
        gone(Name::new("server.serve"), fill, Some(attempt), false),
    ];
    let cover = Cover {
        pack: PACK,
        class: CLASS,
        place: crate::open::vault_place(),
        reaches: Vec::new(),
        money: None,
        bound: Vec::new(),
        named: Vec::new(),
        spent: std::rc::Rc::new(std::cell::RefCell::new(spent)),
    };
    (cover, fill)
}

/// The first attempt's fill sent its request: a second attempt, to another filler, is another request and asks
/// again; when the fill sent nothing (it was refused), the second attempt is a failover and goes under the yes.
#[test]
fn a_second_attempt_after_one_whose_fill_sent_asks_again_and_after_one_whose_fill_sent_nothing_fails_over()
 {
    let second = CallId::of(&[b"the second attempt"]);
    let (cover, fill) = after_one_attempt();
    assert!(
        !cover.another_request(&ATTEMPT, second, false),
        "nothing left through the first attempt: a failover"
    );
    cover.sent(fill);
    assert!(
        cover.another_request(&ATTEMPT, second, false),
        "a request left through the first attempt's fill: another request"
    );
    assert!(
        cover.another_request(
            &Name::new("server.serve"),
            CallId::of(&[b"a second fill"]),
            true
        ),
        "a second fill of the same entry is another request"
    );
}

/// A Check-in `ApproveOnce` bound to `project_a` covers nested acts at `project_a` or strictly inside it,
/// and never covers a sibling project, the enclosing whole world, or another world.
#[test]
fn cover_binds_place_and_rejects_sibling_or_wider_place() {
    let world = tid("world-1");
    let other_world = tid("world-2");
    let project_a = Place {
        world,
        facet: Axis::Whole,
        relationship: Axis::Whole,
        project: Axis::One(tid("project-a")),
    };
    let facet_in_a = Place {
        world,
        facet: Axis::One(tid("facet-1")),
        relationship: Axis::Whole,
        project: Axis::One(tid("project-a")),
    };
    let project_b = Place {
        world,
        facet: Axis::Whole,
        relationship: Axis::Whole,
        project: Axis::One(tid("project-b")),
    };
    let whole_world = Place::whole_world(world);
    let same_project_other_world = Place {
        world: other_world,
        facet: Axis::Whole,
        relationship: Axis::Whole,
        project: Axis::One(tid("project-a")),
    };
    let other_whole_world = Place::whole_world(other_world);

    let person = PersonId::of(&[b"owner"]);
    let holder = Holder::person(person);
    let outer_call = CallId::of(&[b"outer held send"]);
    let outer_held = HeldAct {
        id: HeldId::of(&[b"outer held"]),
        call: outer_call,
        verb: SEND,
        input: Vec::new(),
        // Deliberately wider than `outer_judged.power.place` to prove `Cover::of` binds `judged.power.place`.
        place: whole_world,
        actor: FrozenActor::Pack(PACK),
        for_whom: None,
        origin: FrozenOrigin::Host,
        request: tid("outer-request"),
        effect: tid("outer-effect"),
        ask: AskId::of(&[b"outer-ask"]),
        under: Vec::new(),
        reaches: Vec::new(),
        seq: 1,
    };
    let outer_judged = test_judged(outer_call, SEND, PACK, project_a, person);
    let cover = Cover::of(&outer_held, &outer_judged, &Origin::Host)
        .expect("ordinary write held act yields a Cover");
    assert_eq!(
        cover.place, project_a,
        "Cover::of must capture judged.power.place"
    );

    let check = |label: &[u8], target: Place| -> bool {
        let inner_call = CallId::of(&[label]);
        let judged = test_judged(inner_call, ATTEMPT, PACK, target, person);
        let facts = test_wait_facts(inner_call, target, person);
        let origin = Origin::Nested {
            outer: outer_call,
            chain: vec![holder],
            fills: None,
            in_fill: 0,
            audience: Vec::new(),
            bound: Vec::new(),
            read: Vec::new(),
            carried: None,
            ordinal: 1,
        };
        cover.covers(&facts, &judged, &origin)
    };

    assert!(
        check(b"exact-project-a", project_a),
        "nested call at the exact approved project_a place must be covered"
    );
    assert!(
        check(b"narrower-facet-in-project-a", facet_in_a),
        "nested call at a strictly narrower sub-place inside project_a must be covered"
    );
    assert!(
        !check(b"sibling-project-b", project_b),
        "nested call at a sibling project must NOT be covered"
    );
    assert!(
        !check(b"enclosing-whole-world", whole_world),
        "nested call at the enclosing whole world must NOT be covered"
    );
    assert!(
        !check(b"same-project-in-other-world", same_project_other_world),
        "nested call in another world with the same project axis must NOT be covered"
    );
    assert!(
        !check(b"other-whole-world", other_whole_world),
        "nested call in another whole world must NOT be covered"
    );
}
