//! A nested act may use a one-time approval inside its judged place. A fill that
//! sent consumes its parent's approval, even if that parent sent nothing itself.

use super::{Cover, read_held};
use crate::call::{
    admit, judge_flight,
    tests::{
        held_of, id,
        rooted::{Caller, Vault, open_args},
    },
};
use crate::judge::{self, FirstProof, Judged};
use crate::open::vault_place;
use crate::types::{CallId, Origin, ReadState};
use crate::walk::verbs::verbs;
use core_base::register::Name;
use core_checkin::{Mode, Whom, classes::OUTBOUND_SEND};
use core_decls::grant::Holder;
use core_grant::Reach;
use core_pack_api::{ActInput, BodyForm, Declaration, EffectDecl, Undo, VerbDecl, Version};
use core_rows::scope::{Axis, Place};
use core_scope::ParentChain;
use std::sync::Arc;

const PACK: Name = Name::new("hub");
const SEND: Name = Name::new("hub.tag");
const ATTEMPT: Name = Name::new("hub.attempt");
const SERVE: Name = Name::new("server.serve");

fn nested(outer: CallId, actor: Holder) -> Origin {
    Origin::Nested {
        outer,
        chain: vec![actor],
        fills: None,
        in_fill: 0,
        audience: vec![],
        bound: vec![],
        read: vec![],
        carried: None,
        ordinal: 1,
    }
}

fn approval(undo: Undo, approved: Place) -> (ReadState, Cover, Judged, Origin) {
    const EFFECT: Name = Name::new("hub.send");
    let mut decl = Declaration::new(PACK, Version::new(1, 0, 0));
    decl.body = BodyForm::Compiled;
    decl.effects.push(EffectDecl {
        name: EFFECT,
        guarded: false,
    });
    decl.verbs = [SEND, ATTEMPT]
        .map(|verb| {
            VerbDecl::write(
                verb,
                Name::new("hub.in"),
                Name::new("hub.out"),
                OUTBOUND_SEND,
                undo.clone(),
                &[EFFECT],
            )
        })
        .into();
    let body = verbs(decl.pin(), |_| panic!("approval must precede the body"));
    let mut vault = Vault::installed(open_args(vec![decl], vec![Arc::new(body)]));
    vault.set_mode(OUTBOUND_SEND, Whom::Person(vault.owner), Mode::AlwaysAsk);
    let times = vault.next_time();
    let gate = &mut vault.gate;
    let read = gate.read_state(times);
    let request = |tag: &[u8], verb| {
        Caller::Owner.request(
            gate,
            CallId::of(&[tag]),
            verb,
            ActInput::default().encode(),
            times,
        )
    };
    let send = request(b"send", SEND);
    let attempt = request(b"attempt", ATTEMPT);
    let judge = |req, origin| {
        let flight = admit(
            gate,
            req,
            origin,
            FirstProof {
                owner_grade: true,
                sign_in_alone: false,
            },
            times,
        )
        .unwrap_or_else(|err| panic!("{err:?}"));
        judge_flight(gate, &read, &flight, true).expect("judged")
    };
    let mut outer = judge(send.clone(), Origin::Host);
    // The held request names a wider place. Only the judged power bounds approval.
    outer.input.place = approved;
    outer.power.place = approved;
    outer.power.reach = Reach::At(approved);
    outer.power.chain = ParentChain::alone(approved);
    let origin = nested(outer.call, outer.actor.holder());
    let inner = judge(
        attempt,
        if undo == Undo::OneWay {
            origin.clone()
        } else {
            Origin::Host
        },
    );
    let (held, _) = held_of(gate.call(send, times));
    let (held, _) = read_held(&gate.store.snapshot(), &held).expect("stored hold");
    let cover = Cover::of(&held, &outer, &Origin::Host).expect("ordinary held write");
    assert_eq!(cover.place, approved);
    (read, cover, inner, origin)
}

#[test]
fn a_second_attempt_after_one_whose_fill_sent_asks_again_and_after_one_whose_fill_sent_nothing_fails_over()
 {
    let (_, cover, mut act, origin) = approval(Undo::OneWay, vault_place());
    cover.spend(&act, &origin);
    let filling = nested(act.call, act.actor.holder());
    act.call = CallId::of(&[b"its fill"]);
    act.verb.name = SERVE;
    cover.spend(&act, &filling);
    let second = CallId::of(&[b"second attempt"]);
    assert!(!cover.another_request(&ATTEMPT, second, false));
    cover.sent(act.call);
    assert!(cover.another_request(&ATTEMPT, second, false));
    assert!(cover.another_request(&SERVE, CallId::of(&[b"second fill"]), true));
}

#[test]
fn cover_binds_place_and_rejects_sibling_or_wider_place() {
    let world = vault_place();
    let other = Place::whole_world(id("other-world"));
    let project = Place {
        project: Axis::One(id("project-a")),
        ..world
    };
    let sibling = Place {
        project: Axis::One(id("project-b")),
        ..world
    };
    let facet = Place {
        facet: Axis::One(id("facet")),
        ..project
    };
    let relationship = Place {
        relationship: Axis::One(id("relationship")),
        ..project
    };
    let elsewhere = Place {
        world: other.world,
        ..project
    };
    for undo in [Undo::OneWay, Undo::Unstated] {
        let (read, cover, mut inner, origin) = approval(undo, project);
        for (target, allowed) in [
            (project, true),
            (facet, true),
            (relationship, true),
            (sibling, false),
            (world, false),
            (elsewhere, false),
            (other, false),
            (Place::whole_world(id("another-world")), false),
        ] {
            inner.input.place = target;
            inner.power.place = target;
            inner.power.reach = Reach::At(target);
            inner.power.chain = ParentChain::alone(target);
            let facts = judge::wait_facts(
                &read,
                inner.call,
                &inner.verb,
                &ActInput::default().encode(),
                &inner.actor,
                &inner.power,
            );
            assert_eq!(cover.covers(&facts, &inner, &origin), allowed, "{target:?}");
        }
    }
}
