//! Signed Gate calls through a real owner vault.
use crate::core_body::part_a::memory::{PUT_RECORD, PutRecordInput};
use crate::core_body::part_a::scope::{
    ADD_TO_ROOM, ADD_TO_THREAD, MAKE_ROOM, Nothing, REMOVE_FROM_THREAD, RoomAdd, START_THREAD,
    ThreadAdd, ThreadMember, ThreadSeen,
};
use crate::core_body::part_b::{
    act_switch::{
        DesiredPower, SET_POWER, SetPowerArgs, SwitchTarget, WHO_MAY, WhoMayAnswer, WhoMayArgs,
    },
    checkin::ANSWER,
    grant::{GIVE, Give, TAKE_BACK, TakeBack},
    people::{ENROL_KEY, EnrolKeyArgs},
};
use crate::open::vault_place as vault;
use crate::types::{CallAnswer, CallId};
use crate::walk::bench::{Bench, at, confirm_held, done, done_as, open_with, signed_call};
use crate::walk::verbs::verbs;
use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_decls::grant::{Holder, powers, roles};
use core_grant::{GrantKind, Reach};
use core_pack_api::{Answer, BodyForm, Declaration, VerbDecl, Version};
use core_people::PersonId;
use core_people::acts::{KeyClass, PURPOSE_KEY_POSSESSION, possession_message};
use core_rows::scope::{Axis, Moment, Place, level};
use core_rows::store::{RowKey, View};
use core_scope::log::History;
use core_scope::thread::{PrivateThread, ThreadState};
use core_secret::KeyHandle;
use proofs_host::openings::plain as frame;
use serde::Serialize;
use std::sync::Arc;

mod model_routes;
mod role_presets;

fn id(label: &str) -> Id {
    Id::of(Purpose::new("test.gate.joins_bodies"), &[label.as_bytes()])
}
fn home() -> Place {
    Place::whole_world(id("home world"))
}
fn word(answer: CallAnswer) -> Name {
    match answer {
        CallAnswer::Refused { refusal, .. } => refusal.word,
        other => panic!("expected refusal, got {other:?}"),
    }
}

impl Bench {
    // The local signer supplies the actor's signed log acts for this call.
    fn sign(
        &mut self,
        key: KeyHandle,
        verb: Name,
        args: &impl Serialize,
        place: Place,
    ) -> CallAnswer {
        self.now += 10;
        let tag = format!("{verb} at {}", self.now);
        let kept = self.gate.signing_key.replace(key);
        let answer = self.call(key, &tag, verb, args, place, self.now);
        self.gate.signing_key = kept;
        answer
    }

    fn person(&mut self, label: &str) -> (PersonId, KeyHandle) {
        let person = self.admit(label);
        let keys = &mut self.gate.keystore;
        let key = keys.generate();
        let public = keys.public(&key).unwrap();
        let class = KeyClass::Device;
        let message = possession_message(self.gate.folded.vault.vault(), person, public, class);
        let possession = keys.sign(&key, PURPOSE_KEY_POSSESSION, &message).unwrap();
        let enrol = EnrolKeyArgs {
            person,
            key: public,
            class,
            possession: Some(possession),
        };
        let owner = self.owner;
        let held = match self.sign(owner, ENROL_KEY, &enrol, vault()) {
            CallAnswer::Held { held, .. } => held,
            other => panic!("expected the owner to confirm enrolment, got {other:?}"),
        };
        let report = confirm_held(&mut self.gate, &held, at(self.now), |gate, args, t| {
            let call = CallId::of(&[b"confirm", label.as_bytes()]);
            signed_call(gate, owner, call, ANSWER, vault(), frame(args), t)
        });
        assert!(report.refused.is_empty(), "{:?}", report.refused);
        (person, key)
    }

    fn give(&mut self, person: PersonId, role: Option<Name>, powers: &[Name]) {
        let grant = Give::new(
            Holder::person(person),
            role,
            powers.iter().cloned().collect(),
            Reach::Vault,
            GrantKind::Ordinary,
        );
        done(self.sign(self.owner, GIVE, &grant, vault()));
    }

    fn thread(&self, id: Id) -> PrivateThread {
        let key = RowKey::by_id(core_scope::TABLE_THREAD, id);
        let row = self.gate.store.snapshot().get(&key).unwrap();
        PrivateThread::from_bytes(&row.body).unwrap()
    }

    fn disable_admin_power(&mut self, verb: Name) {
        let query = WhoMayArgs {
            verb: Some(verb.clone()),
        };
        let who: WhoMayAnswer = done_as(self.sign(self.owner, WHO_MAY, &query, home()));
        let observed = who
            .acts
            .iter()
            .find(|act| act.verb == verb)
            .and_then(|act| act.roles.iter().find(|role| role.role == roles::ADMIN))
            .map(|role| role.switch.source_ref.clone())
            .into_iter()
            .collect();
        let change = SetPowerArgs {
            verb,
            target: SwitchTarget::Role(roles::ADMIN),
            reach: Reach::Vault,
            desired: DesiredPower::Off,
            observed,
        };
        done(self.sign(self.owner, SET_POWER, &change, home()));
    }
}

const NOTES_COUNT: Name = Name::new("joinnotes.count");

fn notes() -> Declaration {
    let mut decl = Declaration::new(Name::new("joinnotes"), Version::new(1, 0, 0));
    decl.body = BodyForm::Compiled;
    decl.verbs = vec![VerbDecl::read(
        NOTES_COUNT,
        Name::new("joinnotes.nothing"),
        NOTES_COUNT,
    )];
    decl
}
fn notes_vault() -> Bench {
    let decl = notes();
    let body = verbs(decl.pin(), |call| {
        let count = call.view.scan(&core_rows::memory::TABLE_RECORD, b"").len() as u32;
        Ok(Answer {
            output: postcard::to_allocvec(&count).unwrap(),
            ..Answer::default()
        })
    });
    open_with(vec![decl], vec![Arc::new(body)])
}

#[test]
fn a_sealed_row_is_read_by_the_owner_and_by_no_holder_of_a_vault_wide_read_grant() {
    let mut b = notes_vault();
    b.install(&notes());
    let (member, key) = b.person("Member");
    b.give(member, None, &[powers::READ, NOTES_COUNT]);
    for (level, text) in [
        (level::PRIVATE, "a plain word"),
        (level::SEALED, "a sealed word"),
    ] {
        let record = PutRecordInput {
            kind: core_memory::shapes::KIND_RECORD,
            text: text.into(),
            fields: Default::default(),
            source: core_rows::memory::Source::UserStated,
            level,
            written_from: Vec::new(),
            origin: vec![level],
            occurred: None,
        };
        done(b.sign(b.owner, PUT_RECORD, &record, home()));
    }
    for (reader, count) in [(b.owner, 2), (key, 1)] {
        assert_eq!(
            done_as::<u32>(b.sign(reader, NOTES_COUNT, &(), home())),
            count
        );
    }
}

#[test]
fn the_owner_and_an_admin_add_people_to_a_private_thread_they_are_not_in() {
    let mut b = open_with(vec![], vec![]);
    let me = b.owner;
    let (member, starter) = b.person("Member");
    let (guest, _) = b.person("Guest");
    let (second, _) = b.person("Second guest");
    let (third, _) = b.person("Third guest");
    b.give(member, Some(roles::MEMBER), &[]);
    let room_place = Place {
        relationship: Axis::One(id("a room")),
        ..home()
    };
    let room: Id = done_as(b.sign(me, MAKE_ROOM, &Nothing, room_place));
    let add = RoomAdd {
        room,
        who: member.0,
        history: History::Full,
        role: None,
    };
    done(b.sign(me, ADD_TO_ROOM, &add, room_place));
    let private = Axis::One(id("a private word"));
    let inside = Place {
        facet: private,
        ..room_place
    };
    assert_eq!(
        word(b.sign(starter, START_THREAD, &room, inside)),
        core_scope::words::THREAD_PLACE_IN_ROOM
    );

    let at = Place {
        relationship: private,
        ..home()
    };
    let thread: Id = done_as(b.sign(starter, START_THREAD, &room, at));
    let started = Moment(b.now);
    let outside = |members, ms| ThreadSeen::FromOutside {
        thread,
        starter: member.0,
        started,
        changed: Moment(ms),
        members,
    };
    let add = |who: PersonId, history| ThreadAdd {
        thread,
        who: who.0,
        history,
    };
    let remove = |who: PersonId| ThreadMember { thread, who: who.0 };

    // Disable the act-specific powers to isolate ordinary Admin standing.
    let (admin, admin_key) = b.person("Admin");
    b.give(admin, Some(roles::ADMIN), &[]);
    for verb in [ADD_TO_THREAD, REMOVE_FROM_THREAD] {
        b.disable_admin_power(verb);
    }
    let full = b.sign(admin_key, ADD_TO_THREAD, &add(guest, History::Full), at);
    assert!(matches!(full, CallAnswer::Held { .. }));
    let added =
        done_as::<ThreadSeen>(b.sign(admin_key, ADD_TO_THREAD, &add(guest, History::FromNow), at));
    assert_eq!(added, outside(2, b.now));
    let roster = b.thread(thread).roster();
    let window = roster.member(&guest.0).unwrap().window;
    assert!(!window.contains(Moment(b.now - 1)) && window.contains(Moment(b.now)));

    let full = done_as::<ThreadSeen>(b.sign(me, ADD_TO_THREAD, &add(second, History::Full), at));
    assert_eq!(full, outside(3, b.now));
    assert!(
        b.thread(thread)
            .roster()
            .member(&second.0)
            .unwrap()
            .window
            .contains(started)
    );
    let removed = done_as::<ThreadSeen>(b.sign(me, REMOVE_FROM_THREAD, &remove(guest), at));
    assert_eq!(removed, outside(2, b.now));
    assert_eq!(b.thread(thread).state_of(&guest.0), ThreadState::Out);
    let owner = b.gate.first_person().unwrap();
    let seen = done_as::<ThreadSeen>(b.sign(me, ADD_TO_THREAD, &add(owner, History::Full), at));
    assert!(matches!(seen,ThreadSeen::Roster(roster) if roster.members.len()==3));

    let (helper, helper_key) = b.person("Helper");
    let role = |reach, kind| {
        Give::new(
            Holder::person(helper),
            Some(roles::ADMIN),
            Default::default(),
            reach,
            kind,
        )
    };
    let local = role(Reach::At(home()), GrantKind::Ordinary);
    done(b.sign(me, GIVE, &local, vault()));
    let before = b.sign(helper_key, REMOVE_FROM_THREAD, &remove(second), at);
    assert!(matches!(before, CallAnswer::Held { .. }));
    let delegate = role(
        Reach::Vault,
        GrantKind::Delegate {
            ends: Moment(1_000_000),
        },
    );
    done(b.sign(admin_key, GIVE, &delegate, vault()));
    let added =
        done_as::<ThreadSeen>(b.sign(helper_key, ADD_TO_THREAD, &add(third, History::FromNow), at));
    assert_eq!(added, outside(4, b.now));

    let standing = |b: &Bench, person| {
        b.gate
            .folded
            .grant
            .standing_of(&Holder::person(person))
            .into_iter()
            .find(|g| g.role == Some(roles::ADMIN))
            .map(|g| g.id)
    };
    let parent = TakeBack {
        grant: standing(&b, admin).unwrap(),
    };
    done(b.sign(me, TAKE_BACK, &parent, vault()));
    assert!(standing(&b, helper).is_some());
    let after = b.sign(helper_key, REMOVE_FROM_THREAD, &remove(third), at);
    assert_eq!(
        word(after),
        crate::core_body::part_b::opening_request::words::OPENING_REQUEST_WAITS
    );
    let former = b.sign(admin_key, REMOVE_FROM_THREAD, &remove(third), at);
    assert!(matches!(former, CallAnswer::Held { .. }));
    assert_eq!(b.thread(thread).state_of(&third.0), ThreadState::In);
}
