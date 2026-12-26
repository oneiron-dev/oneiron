//! The ten verbs of rooms, private threads and contacts that are the Owner's (each opened by its key: proofs-host's
//! `openings_of_the_core`): what an opening does not reach, and what the fold makes of the signed acts under one.

#[path = "../laboratory/mod.rs"]
mod laboratory;
use core_base::fingerprint::Id;
use core_base::register::Name;
use core_decls::grant::{powers, roles};
use core_gate::CallAnswer;
use core_gate::core_body::part_a::scope::*;
use core_gate::core_body::part_b::grant::GIVE;
use core_gate::core_body::part_b::people::{LET_BACK_IN, LetBackInArgs, PUT_OUT, PutOutArgs};
use core_gate::open::vault_place;
use core_gate::words::OPENING_REQUIRED;
use core_pack_api::{READ_ROSTER, ScopeRoster, ScopeRosterQuery};
use core_people::acts::PutOutHow;
use core_rows::scope::{Axis, Moment, Place, Window};
use core_rows::store::{RowKey, View};
use core_scope::acts::*;
use core_scope::room::{RoomRoster, RoomState};
use core_scope::thread::PrivateThread;
use core_scope::words::*;
use core_scope::{Actor, ActorKind, TABLE_CONTACT, TABLE_ROOM, TABLE_THREAD, VaultStanding};
use core_vault::Verdict;
use laboratory::*;

const FROM_NOW: History = History::FromNow;

fn place(label: &str) -> Place {
    Place {
        relationship: Axis::One(id(label)),
        ..vault_place()
    }
}

/// Hana's room and her private thread in it, where the Owner is not.
struct Rooms {
    lab: Lab,
    room: Id,
    thread: Id,
}

impl Rooms {
    fn new(mut lab: Lab) -> (Rooms, Device) {
        lab.people_move_without_an_ask();
        let hana = lab.let_in("Hana", &[powers::READ, powers::WORK]);
        let room = decode(&done(lab.call_at(&hana, MAKE_ROOM, &Nothing, place("room"))).0);
        let thread = decode(&done(lab.call_at(&hana, START_THREAD, &room, place("thread"))).0);
        (Rooms { lab, room, thread }, hana)
    }

    fn mover(&mut self, label: &str) -> Device {
        self.lab
            .let_in(label, &[powers::READ, powers::WORK, powers::GIVE])
    }

    fn add(&mut self, who: &Device, newcomer: Id, history: History) -> CallAnswer {
        let add = RoomAdd {
            room: self.room,
            who: newcomer,
            history,
            role: None,
        };
        self.lab.call_at(who, ADD_TO_ROOM, &add, place("room"))
    }

    fn add_to_thread(&mut self, who: &Device, newcomer: Id, history: History) -> CallAnswer {
        let add = ThreadAdd {
            thread: self.thread,
            who: newcomer,
            history,
        };
        self.lab.call_at(who, ADD_TO_THREAD, &add, place("thread"))
    }

    fn roster(&self) -> RoomRoster {
        let row = self
            .lab
            .rows()
            .get(&RowKey::by_id(TABLE_ROOM, self.room))
            .unwrap();
        RoomRoster::from_bytes(&row.body).unwrap()
    }

    fn private(&self) -> PrivateThread {
        let row = self
            .lab
            .rows()
            .get(&RowKey::by_id(TABLE_THREAD, self.thread))
            .unwrap();
        PrivateThread::from_bytes(&row.body).unwrap()
    }

    fn receives(&mut self, who: &Device, kind: Name, payload: Vec<u8>) -> Verdict {
        let act = self.lab.sign(who, kind, payload, None);
        self.lab.receive(act)
    }
}

/// The key of one move opens that line and no other to its signer's own acts, and only while it is open.
#[test]
fn owner_key_scope() {
    let (mut r, hana) = Rooms::new(Lab::rooted());
    let nora = r.mover("Nora");
    let opening = r.lab.open_to(&nora, &ADD_TO_ROOM);
    r.lab.open_to(&nora, &ADD_TO_THREAD);
    let me = Actor {
        who: nora.person.0,
        kind: ActorKind::Human,
    };
    let (by, hers, at) = (
        VaultStanding::Owner,
        hana.person.0,
        Moment(r.lab.clock + 50),
    );
    let (rooms, private) = (r.roster(), r.private());
    let project = r.lab.root_project().0;
    let link = LinkRoomProject {
        room: r.room,
        project,
    };
    let role = rooms
        .set_role_by(&me, by, hers, core_scope::roles::MEMBER, at)
        .unwrap()
        .line;
    let removed = rooms.remove_by(&me, by, hers, at).unwrap().line;
    let erased = rooms.erase(hers, me.who, at).line;
    let started = PrivateThread::start_in(&rooms, place("other"), &me, by, at)
        .unwrap()
        .roster;
    let left = private.remove_by(&me, by, hers, at).unwrap().line;
    let line = |line| (ACT_ROOM_LINE, line_payload(r.room, line));
    for ((kind, payload), word) in [
        (line(&role), NOT_A_MEMBER),
        (line(&removed), NOT_A_MEMBER),
        (line(&erased), ERASURE_UNPROVED),
        ((ACT_ROOM_LINKED, head_payload(&link)), NOT_THE_OWNER),
        ((ACT_THREAD_STARTED, head_payload(&started)), NOT_A_MEMBER),
        (
            (ACT_THREAD_LINE, line_payload(r.thread, &left)),
            NOT_A_MEMBER,
        ),
    ] {
        assert_eq!(
            r.receives(&nora, kind.clone(), payload),
            Verdict::CountsForNothing(word),
            "{kind}"
        );
    }
    let mut add = |r: &mut Rooms, who: &str| {
        let at = Moment(r.lab.clock + 50);
        let line = r
            .roster()
            .add_by(&me, by, id(who), FROM_NOW, None, at)
            .unwrap()
            .line;
        r.receives(&nora, ACT_ROOM_LINE, line_payload(r.room, &line))
    };
    assert_eq!(add(&mut r, "one"), Verdict::Counted);
    r.lab.take_back(opening);
    assert_eq!(add(&mut r, "two"), Verdict::CountsForNothing(NOT_A_MEMBER));

    // what was done under an opening stands after it, over a fold of the whole log
    r.lab = r.lab.reopen();
    let state = |who| r.roster().state_of(&id(who));
    assert_eq!(
        [state("one"), state("two")],
        [RoomState::In, RoomState::NotIn]
    );
}

/// An opening of the reads shows every room and no private thread; one of a move makes nobody more than a mover.
#[test]
fn an_opening_leaves_the_rules_of_rooms_as_they_are() {
    let (mut r, hana) = Rooms::new(Lab::rooted());
    let nora = r.mover("Nora");
    r.lab.give_role(nora.holder(), roles::MEMBER);
    let scout = r.lab.let_in_agent("Scout", &[powers::READ, powers::WORK]);
    r.lab.give_role(scout.holder(), roles::MEMBER);
    for verb in [
        READ_ROSTER,
        READ_ROOMS,
        ADD_TO_ROOM,
        LINK_ROOM_PROJECT,
        START_THREAD,
    ] {
        r.lab.open_to_all(&verb, true);
    }
    let of = |of| ScopeRosterQuery {
        of,
        within: Window::ALWAYS,
        labels: false,
    };
    let room: Option<ScopeRoster> = r.lab.read(&nora, READ_ROSTER, &of(r.room));
    assert_eq!(room.unwrap().members.len(), 1);
    let private: Option<ScopeRoster> = r.lab.read(&nora, READ_ROSTER, &of(r.thread));
    assert_eq!(private, None);
    let rooms: Vec<ScopeRoom> = r.lab.read(&nora, READ_ROOMS, &Nothing);
    assert_eq!(
        rooms.iter().map(|r| (r.room, r.in_now)).collect::<Vec<_>>(),
        [(r.room, false)]
    );

    // an agent adds others, never itself; never at once with the history before; it links no room
    assert_eq!(
        refused(r.add(&scout, scout.person.0, FROM_NOW)).word,
        AGENT_NEVER_JOINS_ALONE
    );
    done(r.add(&scout, id("one"), FROM_NOW));
    let shown_all = r.add(&scout, id("two"), History::Full);
    assert!(
        !matches!(shown_all, CallAnswer::Done { .. }),
        "{shown_all:?}"
    );
    let link = LinkRoomProject {
        room: r.room,
        project: r.lab.root_project().0,
    };
    let linked = r
        .lab
        .call_at(&scout, LINK_ROOM_PROJECT, &link, place("room"));
    assert_eq!(refused(linked).word, NOT_THE_OWNER);
    let raw = r.receives(&scout, ACT_ROOM_LINKED, head_payload(&link));
    assert_eq!(raw, Verdict::CountsForNothing(NOT_THE_OWNER));

    // a thread's place may not lie in its room's; who is in the room starts one as before, under no opening
    let inside = Place {
        facet: Axis::One(id("a corner")),
        ..place("room")
    };
    assert_eq!(
        refused(r.lab.call_at(&nora, START_THREAD, &r.room, inside)).word,
        THREAD_PLACE_IN_ROOM
    );
    let (_, receipt) = done(r.lab.call_at(&hana, START_THREAD, &r.room, place("second")));
    assert_eq!(receipt.under.len(), 1);
}

/// An Admin moves a thread's people from outside with no opening, but for the history before; an Owner whose only key
/// here is a device's reads as an Owner and signs as anyone else, open or not.
#[test]
fn standing_beside_the_openings() {
    let (mut r, _) = Rooms::new(Lab::rooted());
    let admin = r.lab.let_in("Devon", &[]);
    let mut give = grant_of(admin.holder(), &[powers::READ, powers::WORK]);
    give.role = Some(roles::ADMIN);
    r.lab.owner(GIVE, &give);
    let (seen, receipt) = done(r.add_to_thread(&admin, id("one"), FROM_NOW));
    assert!(matches!(
        decode(&seen),
        ThreadSeen::FromOutside { members: 2, .. }
    ));
    assert_eq!(receipt.under.len(), 1);
    // Shipped `admin` role carries `scope.power.add_to_thread`; turning it off on `admin` forces Check-in.
    r.lab
        .set_role_power(&ADD_TO_THREAD, roles::ADMIN, vault_place(), false);
    let ans = r.add_to_thread(&admin, id("two"), History::Full);
    r.lab.assert_held_for_power(ans, &ADD_TO_THREAD);
    let opening = r.lab.open_to(&admin, &ADD_TO_THREAD);
    let (_, receipt) = done(r.add_to_thread(&admin, id("two"), History::Full));
    assert!(receipt.under.contains(&opening.0));

    // An Owner by role on a non-owner-grade key in a Rooted vault does not receive direct Owner
    // access on Scope act-power verbs (`READ_ROOMS` stays masked, writes hold for missing power),
    // while a second Owner proved at owner grade sees the room.
    let mina = r.lab.let_in("Mina", &[]);
    r.lab.make_owner(&mina);
    let rooms: Vec<ScopeRoom> = r.lab.read(&mina, READ_ROOMS, &Nothing);
    assert_eq!(rooms.len(), 0);
    r.lab.open_to_all(&ADD_TO_ROOM, true);
    r.lab.open_to_all(&GIVE_CONTACT_SCOPE, true);
    let held_add = r.add(&mina, id("three"), FROM_NOW);
    r.lab.assert_held_for_power(held_add, &ADD_TO_ROOM);
    let sights = ContactSights {
        contact: id("contact"),
        sights: vec![],
    };
    let held_contact = r.lab.call(&mina, GIVE_CONTACT_SCOPE, &sights);
    r.lab
        .assert_held_for_power(held_contact, &GIVE_CONTACT_SCOPE);
    let sora = r.lab.second_owner("Sora");
    let sora_rooms: Vec<ScopeRoom> = r.lab.read(&sora, READ_ROOMS, &Nothing);
    assert_eq!(sora_rooms.len(), 1);
}

/// Who left a room, was put out of the vault and let back in is added again to a room and a thread like anybody else: by who is in
/// it, or by one it is open to.
#[test]
fn who_was_let_back_in_is_added_again() {
    let (mut r, hana) = Rooms::new(Lab::rooted());
    let (nora, kael) = (r.mover("Nora"), r.mover("Kael"));
    done(r.add(&hana, kael.person.0, FROM_NOW));
    done(r.add_to_thread(&hana, kael.person.0, FROM_NOW));
    let person = kael.person;
    let (room, thread, who) = (r.room, r.thread, person.0);
    let out = RoomMember { room, who };
    done(r.lab.call_at(&hana, REMOVE_FROM_ROOM, &out, place("room")));
    let out = ThreadMember { thread, who };
    done(
        r.lab
            .call_at(&hana, REMOVE_FROM_THREAD, &out, place("thread")),
    );
    r.lab.owner(
        PUT_OUT,
        &PutOutArgs {
            person,
            how: PutOutHow::Remove,
        },
    );
    r.lab.owner(
        LET_BACK_IN,
        &LetBackInArgs {
            person,
            role: roles::MEMBER,
        },
    );
    let ans = r.add(&nora, person.0, FROM_NOW);
    r.lab.assert_held_for_power(ans, &ADD_TO_ROOM);
    let ans = r.add_to_thread(&nora, person.0, FROM_NOW);
    r.lab.assert_held_for_power(ans, &ADD_TO_THREAD);
    r.lab.give_role(nora.holder(), roles::MEMBER);
    r.lab.open_to_all(&ADD_TO_ROOM, true);
    done(r.add(&nora, person.0, FROM_NOW));
    done(r.add_to_thread(&hana, person.0, FROM_NOW));
    assert_eq!(r.roster().state_of(&person.0), RoomState::In);
}

/// On one machine with no root the same keys open the same moves, which write their rows and sign nothing; a room is
/// linked to no project there.
#[test]
fn opening_signal_scope() {
    let (mut r, _) = Rooms::new(Lab::unrooted());
    let nora = r.mover("Nora");
    let ans = r.add(&nora, id("one"), FROM_NOW);
    r.lab.assert_held_for_power(ans, &ADD_TO_ROOM);
    r.lab.open_to(&nora, &ADD_TO_ROOM);
    done(r.add(&nora, id("one"), FROM_NOW));
    assert_eq!(r.roster().state_of(&id("one")), RoomState::In);
    let sights = ContactSights {
        contact: id("contact"),
        sights: vec![],
    };
    let ans = r.lab.call(&nora, GIVE_CONTACT_SCOPE, &sights);
    r.lab.assert_held_for_power(ans, &GIVE_CONTACT_SCOPE);
    r.lab.give_role(nora.holder(), roles::MEMBER);
    r.lab.open_to_all(&GIVE_CONTACT_SCOPE, true);
    done(r.lab.call(&nora, GIVE_CONTACT_SCOPE, &sights));
    assert!(
        r.lab
            .rows()
            .get(&RowKey::by_id(TABLE_CONTACT, id("contact")))
            .is_some()
    );
    let link = LinkRoomProject {
        room: r.room,
        project: id("project"),
    };
    let linked = r
        .lab
        .call_at(OWNER, LINK_ROOM_PROJECT, &link, place("room"));
    assert_eq!(refused(linked).word, NOT_THE_OWNER);
}
