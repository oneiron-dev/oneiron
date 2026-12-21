//! Compare the two Scope reads on the same rooms, including rooms the reader cannot see.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_decls::grant::Holder;
use core_gate_bodies::core_body::{self, part_a::scope::*};
use core_gate_read::folded::Folded;
use core_gate_read::types::{CoreFacts, Times};
use core_grant::HolderPerson;
use core_pack_api::{ActContext, ActInput, PlaceFrom, READ_ROSTER, ScopeRoster, ScopeRosterQuery};
use core_people::{PersonId, PersonKind};
use core_rows::replica::CopyState;
use core_rows::scope::{Axis, Moment, Place, ScopeValue, Window};
use core_rows::store::{Change, Stamp};
use core_store::{Store, WriteHandle};
use serde::Serialize;

fn id(label: &str) -> Id {
    Id::of(Purpose::new("test.scope_rooms"), &[label.as_bytes()])
}

fn world() -> Place {
    Place::whole_world(id("world"))
}

struct Vault {
    store: Store,
    handle: WriteHandle,
    folded: Folded,
    tables: core_pack::Tables,
    clock: u64,
}

impl Vault {
    fn new(owner: Holder, member: Holder) -> Self {
        let (store, handle) = Store::open_in_memory();
        let mut folded = Folded::empty();
        for who in [owner, member] {
            folded.people.admit(PersonId(who.id), PersonKind::Human);
        }
        (folded.grant, _) = core_grant::rows::first_commit(
            PersonId(owner.id),
            Vec::new(),
            [0; 32],
            &world(),
            id("receipt"),
            &folded.people,
        )
        .unwrap();
        Self {
            store,
            handle,
            folded,
            tables: core_pack::put_together(&core_pack::declaration_part(), &[]).unwrap(),
            clock: 0,
        }
    }

    // Exercise the registered bodies, applying their moves to an unrooted store.
    fn call(&mut self, name: Name, actor: Holder, place: Place, args: impl Serialize) -> Vec<u8> {
        let verb = core_body::all()
            .into_iter()
            .find(|v| v.decl.name == name)
            .unwrap();
        let frame = ActInput {
            place: (verb.decl.place == PlaceFrom::Input).then_some(place),
            args: postcard::to_allocvec(&args).unwrap(),
            ..ActInput::default()
        };
        self.clock += 1;
        let at = Moment(self.clock);
        let cx = ActContext {
            actor,
            for_whom: actor,
            place,
            settings: Default::default(),
            at,
            act: id(&format!("act {}", self.clock)),
            scope: ScopeValue::nothing(actor.id, at),
        };
        let machine = id("machine");
        let access = if actor
            .as_person()
            .is_some_and(|p| core_grant::is_owner(p, &self.folded.grant, &self.folded.people))
        {
            core_decls::grant::OwnerAccess::Direct
        } else {
            core_decls::grant::OwnerAccess::Closed
        };
        let owner_access_of = move || access;
        let facts = CoreFacts {
            folded: &self.folded,
            tables: &self.tables,
            machine,
            copy: CopyState {
                storage: machine,
                joined: true,
            },
            times: Times {
                recording: at,
                authority: at,
            },
            signer: None,
            large_bytes_of: &|_| vec![],
            parent_fields: &[],
            called_by: None,
            children_in_vault: &|_, _| vec![],
            owner_access_of: &owner_access_of,
        };
        let answer = (verb.run)(&cx, &self.store.snapshot(), &frame.encode(), &facts).unwrap();
        assert!(answer.acts.is_empty());
        if name == READ_ROOMS || name == READ_ROSTER {
            assert!(answer.batch.is_empty());
        } else {
            let stamp = Stamp {
                who: actor.id,
                when: at,
                basis: cx.act,
                machine,
            };
            self.handle
                .apply(Change::from_batch(answer.batch, &stamp))
                .unwrap();
        }
        answer.output
    }

    fn make(&mut self, maker: Holder, label: &str) -> ScopeRoom {
        let place = Place {
            relationship: Axis::One(id(label)),
            ..world()
        };
        let bytes = self.call(MAKE_ROOM, maker, place, Nothing);
        ScopeRoom {
            room: postcard::from_bytes(&bytes).unwrap(),
            place,
            in_now: true,
        }
    }

    // Compare both inclusion and current membership with the actual read of every roster.
    fn check(&mut self, actor: Holder, place: Place, rooms: &[ScopeRoom], want: &[ScopeRoom]) {
        let bytes = self.call(READ_ROOMS, actor, place, Nothing);
        let listed: Vec<ScopeRoom> = postcard::from_bytes(&bytes).unwrap();
        let mut expected = want.to_vec();
        expected.sort_by_key(|r| r.room);
        assert_eq!(listed, expected);
        for &ScopeRoom { room, .. } in rooms {
            let query = ScopeRosterQuery {
                of: room,
                within: Window::ALWAYS,
                labels: false,
            };
            let bytes = self.call(READ_ROSTER, actor, place, query);
            let roster: Option<ScopeRoster> = postcard::from_bytes(&bytes).unwrap();
            let entry = listed.iter().find(|r| r.room == room);
            assert_eq!(entry.is_some(), roster.is_some());
            if let Some(roster) = roster {
                let here = roster.members.iter().any(|m| m.who == actor.id && m.in_now);
                assert_eq!(entry.unwrap().in_now, here);
            }
        }
    }
}

#[test]
fn membership_owner_standing_and_place_follow_the_roster_read() {
    let owner = Holder::person(id("owner"));
    let member = Holder::person(id("member"));
    let mut vault = Vault::new(owner, member);
    let a = vault.make(owner, "A");
    let add = RoomAdd {
        room: a.room,
        who: member.id,
        history: History::Full,
        role: None,
    };
    vault.call(ADD_TO_ROOM, owner, a.place, add);
    let c = vault.make(member, "C");
    let before = vault.call(READ_ROOMS, member, world(), Nothing);
    let b = vault.make(owner, "B");
    assert_eq!(vault.call(READ_ROOMS, member, world(), Nothing), before);

    let rooms = [a, b, c];
    vault.check(member, world(), &rooms, &[a, c]);
    vault.check(member, a.place, &rooms, &[a]);
    vault.check(member, b.place, &rooms, &[]);
    let outside = ScopeRoom { in_now: false, ..c };
    vault.check(owner, world(), &rooms, &[a, b, outside]);
    vault.check(owner, c.place, &rooms, &[outside]);
}

#[test]
fn leaving_removal_and_loss_of_vault_standing_hide_rooms() {
    let owner = Holder::person(id("owner"));
    let member = Holder::person(id("member"));
    let mut vault = Vault::new(owner, member);
    let rooms = ["leave", "remove", "stay"].map(|label| {
        let r = vault.make(owner, label);
        let add = RoomAdd {
            room: r.room,
            who: member.id,
            history: History::FromNow,
            role: None,
        };
        vault.call(ADD_TO_ROOM, owner, r.place, add);
        r
    });
    let [leave, remove, stay] = rooms;
    vault.check(member, world(), &rooms, &rooms);
    vault.call(LEAVE_ROOM, member, leave.place, leave.room);
    vault.check(member, world(), &rooms, &[remove, stay]);
    let out = RoomMember {
        room: remove.room,
        who: member.id,
    };
    vault.call(REMOVE_FROM_ROOM, owner, remove.place, out);
    vault.check(member, world(), &rooms, &[stay]);

    // A non-person cannot read even with the same id as a current member.
    vault.check(Holder::machine(member.id), world(), &rooms, &[]);
    vault.check(Holder::pack(member.id), world(), &rooms, &[]);
    vault.folded.people.put_out(&PersonId(member.id));
    vault.check(member, world(), &rooms, &[]);
}
