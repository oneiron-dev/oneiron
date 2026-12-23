//! MUST PROVE 2 (`call_across_change`): when a seat's Delegate Grant is taken back between
//! judgement and commit, neither a bind nor a bound inward write of a third-party pack (`porch`)
//! lands; each answers `relay.denied`.

mod laboratory;

use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_decls::grant::{GrantKind, Holder, Reach};
use core_gate::Gate;
use core_gate::call::call_across_change;
use core_gate::core_body::part_a::scope::{ADD_TO_ROOM, History, MAKE_ROOM, Nothing, RoomAdd};
use core_gate::core_body::part_b::grant::{GIVE, TAKE_BACK};
use core_gate::kinds::RELAY_SOURCE;
use core_gate::open::vault_place;
use core_grant::fold::{Give, TakeBack};
use core_pack_api::room_binding::{
    BoundVerbDecl, Ceiling, EventShape, EventSource, RoomBindArgs, RoomBindInput, RoomBinding,
    RoomBindingDecl, RoomBindingRow, Watermark, binding_row_key, words as relay_words,
};
use core_pack_api::{Answer, PlaceFrom};
use core_rows::scope::Moment;
use core_rows::store::{Batch, Draft, Expected, RowKey, View};
use laboratory::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const PORCH: Name = Name::new("porch");
const PORCH_BINDING: Name = Name::new("porch.binding");
const PORCH_NOTE: Name = Name::new("porch.note");
const PORCH_CONV: Name = Name::new("porch.conversation");
const PORCH_BIND: Name = Name::new("porch.bind");
const PORCH_SAY: Name = Name::new("porch.say");
const PURPOSE_BIND: Purpose = Purpose::new("porch.across.bind");
const PURPOSE_SAID: Purpose = Purpose::new("porch.across.said");

#[derive(Clone, Debug, Serialize, Deserialize)]
struct SayArgs {
    binding: Id,
    room: Id,
    source: EventSource,
    text: String,
}

fn porch() -> Pack {
    let mut d = declared(PORCH, &[]);
    d.kinds = vec![table(&PORCH_BINDING), table(&PORCH_NOTE)];
    let mut bind = writes(&PORCH, &PORCH_BIND);
    bind.place = PlaceFrom::Input;
    let mut say = writes(&PORCH, &PORCH_SAY);
    say.place = PlaceFrom::Input;
    d.verbs = vec![bind, say];
    d.room_bindings = vec![RoomBindingDecl {
        kind: PORCH_BINDING,
        bind_verb: PORCH_BIND,
        conversation_purpose: PORCH_CONV,
    }];
    d.bound_verbs = vec![BoundVerbDecl {
        verb: PORCH_SAY,
        binding_kind: PORCH_BINDING,
        event: Some(EventShape::Text),
    }];
    d.words.error_words = relay_words::ALL.to_vec();

    pack_of(d, |run| {
        if *run.verb == PORCH_BIND {
            let args: RoomBindInput = run.args();
            let giver = run.cx.actor.person_id().unwrap();
            let binding_id = Id::of(
                PURPOSE_BIND,
                &[
                    &run.cx.act.to_stored(),
                    &args.grant.to_stored(),
                    &args.room.to_stored(),
                    args.route.as_bytes(),
                ],
            );
            let row = RoomBindingRow {
                binding: RoomBinding {
                    binding: binding_id,
                    grant: args.grant,
                    place: run.cx.place,
                    room: args.room,
                    lead: args.lead,
                    giver,
                    route: args.route,
                    bound_watermark: Watermark {
                        at: run.cx.at,
                        at_ids: Vec::new(),
                    },
                },
                ceiling: Ceiling::default(),
            };
            let key = binding_row_key(PORCH_BINDING, &PORCH_CONV, args.room, binding_id);
            let batch = Batch::new()
                .expect(key.clone(), Expected::Absent)
                .put(Draft::new(key, PORCH_BINDING, run.cx.place, row.encode()));
            Ok(Answer {
                output: encode(&binding_id),
                batch,
                ..Answer::default()
            })
        } else {
            let (_owner, _grant, replay, raw_args): (Id, Id, Option<Id>, &[u8]) =
                postcard::from_bytes(run.input).unwrap();
            if let Some(effect) = replay {
                return Ok(says(&effect));
            }
            let args: SayArgs = postcard::from_bytes(raw_args).unwrap();
            let effect = Id::of(PURPOSE_SAID, &[&run.cx.act.to_stored()]);
            let key = RowKey::by_id(PORCH_NOTE, effect);
            let draft = Draft::of(key.clone(), PORCH_NOTE, run.cx.place, &args.text);
            let batch = Batch::new().expect(key, Expected::Absent).put(draft);
            Ok(Answer {
                output: encode(&effect),
                batch,
                ..Answer::default()
            })
        }
    })
}

fn give_delegate(
    lab: &mut Lab,
    holder: Holder,
    place: core_rows::scope::Place,
) -> core_grant::GrantId {
    let ends = Moment(lab.clock + 600_000);
    let give = Give {
        holder,
        role: None,
        powers: [PORCH_SAY].into_iter().collect(),
        reach: Reach::At(place),
        kind: GrantKind::Delegate { ends },
        line_maxima: BTreeMap::new(),
        widens: None,
    };
    let receipt = lab.owner(GIVE, &give);
    granted(&receipt)
}

#[test]
fn porch_bind_and_say_refuse_relay_denied_when_grant_is_taken_back_before_commit() {
    let mut lab = Lab::with_packs(vec![porch()]);
    let place = world("porch-room");
    let room: Id = decode(&done(lab.call_at(OWNER, MAKE_ROOM, &Nothing, place)).0);
    let lead = lab.let_in_agent("lead", &[]);
    let guest = lab.let_in_agent("guest", &[]);
    for who in [lead.person.0, guest.person.0] {
        done(lab.call_at(
            OWNER,
            ADD_TO_ROOM,
            &RoomAdd {
                room,
                who,
                history: History::Full,
                role: None,
            },
            place,
        ));
    }

    // 1. Grant taken back between judgement and commit of `porch.bind` -> `relay.denied`, nothing lands.
    let grant = give_delegate(&mut lab, guest.holder(), place);
    let bind_args = RoomBindArgs {
        grant: grant.0,
        room,
        lead: lead.person.0,
        route: "porch-1".into(),
    };
    let frame = lab.frame(&PORCH_BIND, encode(&bind_args), place);
    let mut bind_req = lab.request(PORCH_BIND, frame, place);
    let take_frame = lab.frame(&TAKE_BACK, encode(&TakeBack { grant }), vault_place());
    let mut take_req = lab.request(TAKE_BACK, take_frame, vault_place());
    let t = lab.next();
    bind_req.presented = lab.proof(OWNER, bind_req.call, t);
    take_req.presented = lab.proof(OWNER, take_req.call, t);
    let answer = call_across_change(
        &mut lab.gate,
        bind_req,
        t,
        |_| {},
        move |gate: &mut Gate| {
            done(gate.call(take_req, t));
        },
    );
    assert_eq!(refused(answer).word, relay_words::RELAY_DENIED);
    assert!(lab.rows().scan(&PORCH_BINDING, &[]).is_empty());

    // 2. Grant taken back between judgement and commit of `porch.say` -> `relay.denied`, nothing lands.
    let grant2 = give_delegate(&mut lab, guest.holder(), place);
    let bind_args2 = RoomBindArgs {
        grant: grant2.0,
        room,
        lead: lead.person.0,
        route: "porch-2".into(),
    };
    let binding: Id = decode(&done(lab.call_at(OWNER, PORCH_BIND, &bind_args2, place)).0);
    let say_args = SayArgs {
        binding,
        room,
        source: EventSource {
            route: "porch-2".into(),
            id: "e1".into(),
            at: Moment(123),
        },
        text: "too late".into(),
    };
    let say_frame = lab.frame(&PORCH_SAY, encode(&say_args), place);
    let mut say_req = lab.request(PORCH_SAY, say_frame, place);
    let take_frame2 = lab.frame(
        &TAKE_BACK,
        encode(&TakeBack { grant: grant2 }),
        vault_place(),
    );
    let mut take_req2 = lab.request(TAKE_BACK, take_frame2, vault_place());
    let t2 = lab.next();
    say_req.presented = lab.proof(Some(&guest), say_req.call, t2);
    take_req2.presented = lab.proof(OWNER, take_req2.call, t2);
    let answer2 = call_across_change(
        &mut lab.gate,
        say_req,
        t2,
        |_| {},
        move |gate: &mut Gate| {
            done(gate.call(take_req2, t2));
        },
    );
    assert_eq!(refused(answer2).word, relay_words::RELAY_DENIED);
    assert!(lab.rows().scan(&PORCH_NOTE, &[]).is_empty());
    assert!(lab.rows().scan(&RELAY_SOURCE, &[]).is_empty());
}
