//! MUST PROVE 2 (`call_across_change`): when a seat's Delegate Grant is taken back between
//! judgement and commit, neither a bind nor a bound inward write of a third-party pack (`porch`)
//! lands; each answers `relay.denied`.

use crate::laboratory::*;
use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_decls::grant::{GrantId, GrantKind, Reach};
use core_decls::setting::{CompareRule, KeyDecl, Value};
use core_gate::call::call_across_change;
use core_gate::core_body::part_a::scope::{ADD_TO_ROOM, History, MAKE_ROOM, Nothing, RoomAdd};
use core_gate::core_body::part_b::grant::{GIVE, TAKE_BACK};
use core_gate::kinds::RELAY_SOURCE;
use core_gate::open::vault_place;
use core_grant::fold::TakeBack;
use core_pack_api::room_binding::{
    BoundVerbDecl, Ceiling, EventShape, EventSource, RoomBindArgs, RoomBindInput, RoomBinding,
    RoomBindingDecl, RoomBindingRow, RoomReadArgs, Watermark, binding_row_key,
    words as relay_words,
};
use core_pack_api::{Answer, PlaceFrom};
use core_rows::scope::{Moment, Place};
use core_rows::store::{Batch, Draft, Expected, RowKey, View};
use serde::{Deserialize, Serialize};

const PORCH: Name = Name::new("porch");
const PORCH_BINDING: Name = Name::new("porch.binding");
const PORCH_NOTE: Name = Name::new("porch.note");
const PORCH_CONV: Name = Name::new("porch.conversation");
const PORCH_BIND: Name = Name::new("porch.bind");
const PORCH_READ: Name = Name::new("porch.read");
const PORCH_SAY: Name = Name::new("porch.say");
const PORCH_RISKY: Name = Name::new("porch.risky");
const PORCH_RISKY_POWER: Name = Name::new("setting.key.porch.risky");
const PURPOSE_BIND: Purpose = Purpose::new("porch.across.bind");
const PURPOSE_SAID: Purpose = Purpose::new("porch.across.said");

#[derive(Clone, Debug, Serialize, Deserialize)]
struct SayArgs {
    binding: Id,
    room: Id,
    source: EventSource,
    text: String,
}

fn binding_row(args: RoomBindInput, binding: Id, giver: Id, place: Place, at: Moment) -> Batch {
    let key = binding_row_key(PORCH_BINDING, &PORCH_CONV, args.room, binding);
    let row = RoomBindingRow {
        binding: RoomBinding {
            binding,
            grant: args.grant,
            place,
            room: args.room,
            lead: args.lead,
            giver,
            route: args.route,
            bound_watermark: Watermark {
                at,
                at_ids: Vec::new(),
            },
        },
        ceiling: Ceiling::default(),
    };
    Batch::new()
        .expect(key.clone(), Expected::Absent)
        .put(Draft::new(key, PORCH_BINDING, place, row.encode()))
}

fn porch() -> Pack {
    let mut d = declared(PORCH, &[PORCH_READ]);
    d.kinds = vec![table(&PORCH_BINDING), table(&PORCH_NOTE)];
    d.keys = vec![
        KeyDecl::new(
            PORCH_RISKY,
            Value::Bool(false),
            Value::Bool(false),
            CompareRule::NotComparable,
        )
        .risky(),
    ];
    for verb in [PORCH_BIND, PORCH_SAY] {
        let mut write = writes(&PORCH, &verb);
        write.place = PlaceFrom::Input;
        d.verbs.push(write);
    }
    d.room_bindings = vec![RoomBindingDecl {
        kind: PORCH_BINDING,
        bind_verb: PORCH_BIND,
        conversation_purpose: PORCH_CONV,
    }];
    d.bound_verbs = vec![
        BoundVerbDecl {
            verb: PORCH_READ,
            binding_kind: PORCH_BINDING,
            event: None,
        },
        BoundVerbDecl {
            verb: PORCH_SAY,
            binding_kind: PORCH_BINDING,
            event: Some(EventShape::Text),
        },
    ];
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
            let batch = binding_row(args, binding_id, giver, run.cx.place, run.cx.at);
            Ok(Answer {
                output: encode(&binding_id),
                batch,
                ..Answer::default()
            })
        } else if *run.verb == PORCH_READ {
            let _args: RoomReadArgs = run.args();
            Ok(says(&true))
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

struct Seat {
    place: Place,
    room: Id,
    lead: Id,
    guest: Device,
}

impl Seat {
    fn open() -> (Lab, Self) {
        let mut lab = Lab::with_packs(vec![porch()]);
        let place = world("porch-room");
        let room = lab.read_at(OWNER, MAKE_ROOM, &Nothing, place);
        let lead = lab.let_in_agent("lead", &[]).person.0;
        let guest = lab.let_in_agent("guest", &[]);
        for who in [lead, guest.person.0] {
            let add = RoomAdd {
                room,
                who,
                history: History::Full,
                role: None,
            };
            done(lab.call_at(OWNER, ADD_TO_ROOM, &add, place));
        }
        (
            lab,
            Self {
                place,
                room,
                lead,
                guest,
            },
        )
    }

    fn delegate(&self, lab: &mut Lab, route: &str, powers: &[Name]) -> RoomBindArgs {
        let mut give = grant_of(self.guest.holder(), powers);
        give.reach = Reach::At(self.place);
        give.kind = GrantKind::Delegate {
            ends: Moment(lab.clock + 600_000),
        };
        let grant = granted(&lab.owner(GIVE, &give)).0;
        RoomBindArgs {
            grant,
            room: self.room,
            lead: self.lead,
            route: route.into(),
        }
    }

    fn read(&self, binding: Id) -> RoomReadArgs {
        RoomReadArgs {
            binding,
            room: self.room,
            after: None,
            page: None,
            rows: None,
        }
    }

    fn say(&self, binding: Id, route: &str) -> SayArgs {
        let source = EventSource {
            route: route.into(),
            id: format!("event-{route}"),
            at: Moment(123),
        };
        SayArgs {
            binding,
            room: self.room,
            source,
            text: "too late".into(),
        }
    }

    fn revoke_before_commit(&self, lab: &mut Lab, grant: Id, verb: Name, args: &impl Serialize) {
        let who = (verb == PORCH_SAY).then_some(&self.guest);
        let mut request = lab.request_at(verb, args, self.place);
        let mut take = lab.request_at(
            TAKE_BACK,
            &TakeBack {
                grant: GrantId(grant),
            },
            vault_place(),
        );
        let t = lab.next();
        request.presented = lab.proof(who, request.call, t);
        take.presented = lab.proof(OWNER, take.call, t);
        let answer = call_across_change(
            &mut lab.gate,
            request,
            t,
            |_| {},
            |gate| {
                done(gate.call(take, t));
            },
        );
        assert_eq!(refused(answer).word, relay_words::RELAY_DENIED);
        assert_no_event(lab);
    }
}

fn assert_no_event(lab: &Lab) {
    for table in [PORCH_NOTE, RELAY_SOURCE] {
        assert!(lab.rows().scan(&table, b"").is_empty(), "{table}");
    }
}

#[test]
fn porch_bind_and_say_refuse_relay_denied_when_grant_is_taken_back_before_commit() {
    let (mut lab, seat) = Seat::open();
    let first = seat.delegate(&mut lab, "porch-1", &[PORCH_SAY]);
    seat.revoke_before_commit(&mut lab, first.grant, PORCH_BIND, &first);
    assert!(lab.rows().scan(&PORCH_BINDING, b"").is_empty());

    let second = seat.delegate(&mut lab, "porch-2", &[PORCH_SAY]);
    let binding = lab.read_at(OWNER, PORCH_BIND, &second, seat.place);
    let say = seat.say(binding, &second.route);
    seat.revoke_before_commit(&mut lab, second.grant, PORCH_SAY, &say);
}

#[test]
fn porch_refuses_reserved_and_unknown_uninstalled_grant_powers_at_bind_and_call() {
    let (mut lab, seat) = Seat::open();
    let place = seat.place;
    let good = seat.delegate(&mut lab, "porch-ok", &[PORCH_READ, PORCH_SAY]);
    let live = lab.read_at(OWNER, PORCH_BIND, &good, place);
    let ok: bool = lab.read_at(&seat.guest, PORCH_READ, &seat.read(live), place);
    assert!(ok);
    assert_eq!(lab.rows().scan(&PORCH_BINDING, b"").len(), 1);

    for (n, extra) in [
        PORCH_RISKY_POWER,
        Name::new("extra.power"),
        Name::new("wallet.spend"),
    ]
    .into_iter()
    .enumerate()
    {
        let powers = [PORCH_READ, PORCH_SAY, extra.clone()];
        let args = seat.delegate(&mut lab, &format!("bad-{n}"), &powers);
        let bind = lab.call_at(OWNER, PORCH_BIND, &args, place);
        assert_eq!(
            refused(bind).word,
            relay_words::RELAY_DENIED,
            "bind {extra}"
        );
        assert_eq!(lab.rows().scan(&PORCH_BINDING, b"").len(), 1 + n);

        // A binding from an earlier build must be checked again at use.
        let old = id(&args.route);
        let row = binding_row(
            decode(&encode(&args)),
            old,
            lab.owner.0,
            place,
            Moment(lab.clock),
        );
        lab.plant(row);
        let read = lab.call_at(&seat.guest, PORCH_READ, &seat.read(old), place);
        assert_eq!(
            refused(read).word,
            relay_words::RELAY_DENIED,
            "read {extra}"
        );
        let say = lab.call_at(&seat.guest, PORCH_SAY, &seat.say(old, &args.route), place);
        assert_eq!(
            refused(say).word,
            relay_words::RELAY_DENIED,
            "write {extra}"
        );
        assert_no_event(&lab);
    }
}
