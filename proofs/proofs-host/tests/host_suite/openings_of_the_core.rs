//! Each verb of the core's that answers the Owner alone is opened by its own key, as a pack's is
//! (`proofs_host::openings`). The verbs a base host cannot bring to a valid call (the pacts', whose match no verb
//! makes, and `memory.owner_access`, whose records no verb writes any more) are proved in core-gate-tests.

use core_checkin::classes::*;
use core_gate::core_body::part_a::memory::{PUT_RECORD, PutRecordInput};
use core_gate::core_body::part_a::scope::*;
use core_gate::core_body::part_b::checkin::ERASE_ENTRIES;
use core_gate::core_body::part_b::grant::{MAKE_OWNER, RESUME};
use core_gate::core_body::part_b::machine::{NameArgs, SET_NAME};
use core_gate::core_body::part_b::people::*;
use core_gate::core_body::part_b::vault::{RECEIPTS, ReceiptsAsk, ReceiptsPage};
use core_gate::types::CallAnswer;
use core_gate::words::OPENING_REQUIRED;
use core_machine::MachineId;
use core_pack::verbs::ACCEPT_UPGRADE;
use core_pack::words::UPGRADE_WAITS;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, Reach, owner_open_key, pack_holder, powers, roles};
use core_pack_api::rows::memory::{Source, TABLE_RECORD};
use core_pack_api::rows::scope::{Axis, Moment, Place, Sight, Window};
use core_pack_api::{ActInput, Declaration, READ_ROSTER, ScopeRoster, ScopeRosterQuery, Version};
use core_people::PersonKind;
use core_people::acts::PutOutHow;
use core_people::words::NOT_AN_OWNER_KEY;
use core_vault::log::log_place;
use proofs_host::openings::{Openings, at, plain};
use proofs_host::{Vault, decode, done, refused, setting_key_power};
use serde::Serialize;
use std::cell::OnceCell;

const NOT_A_MEMBER: Name = Name::new("scope.not_a_member");
const NOT_THE_OWNER: Name = Name::new("scope.not_the_owner");
const ROOM_ADMIN: Name = Name::new("scope.room_role.admin");

fn id(n: u32, what: &str) -> Id {
    Id::of(
        Purpose::new("proofs.openings_of_the_core"),
        &[what.as_bytes(), &n.to_le_bytes()],
    )
}

fn place(n: u32, what: &str) -> Place {
    let relationship = Axis::One(id(n, what));
    Place {
        relationship,
        ..log_place()
    }
}

/// An act of the Owner's at a place that its frame names: what it answers.
fn owner<T: Serialize>(v: &mut Vault, verb: Name, args: &T, place: Place) -> Vec<u8> {
    done(v.owner_frame(verb.clone(), at(place, args), place), &verb).0
}

/// A room of the Owner's.
fn room(v: &mut Vault, n: u32) -> (Id, Place) {
    let place = place(n, "room");
    (decode(&owner(v, MAKE_ROOM, &Nothing, place)), place)
}

/// The one room and the one private thread of the Owner's whose people the moves are of.
#[derive(Default)]
struct Rosters(OnceCell<(Id, Id)>);

impl Rosters {
    fn make(&self, v: &mut Vault) {
        let (room, _) = room(v, 0);
        let thread = decode(&owner(v, START_THREAD, &room, place(0, "thread")));
        self.0.set((room, thread)).unwrap();
    }

    fn room(&self) -> Id {
        self.0.get().unwrap().0
    }

    fn thread(&self) -> Id {
        self.0.get().unwrap().1
    }

    /// One more person in the room.
    fn in_the_room(&self, v: &mut Vault, n: u32) -> Id {
        let (room, who) = (self.room(), id(n, "person"));
        let add = RoomAdd {
            room,
            who,
            history: History::Full,
            role: None,
        };
        owner(v, ADD_TO_ROOM, &add, place(0, "room"));
        who
    }
}

/// The next version of a pack compiled into the build, waiting for its yes.
fn upgrade(v: &mut Vault, n: u32) -> ActInput {
    let lamp = Name::new("lamp");
    if v.host().gate().changed_packs().is_empty() {
        v.build.compiled = vec![Declaration::new(lamp, Version::new(1, n, 0))];
        v.reopen();
    }
    let next = v.build.compiled.last().unwrap();
    ActInput {
        args: next.encode(),
        ..ActInput::default()
    }
}

fn put_out(v: &mut Vault, n: u32) -> LetBackInArgs {
    let invite = InviteArgs {
        kind: PersonKind::Human,
        label: format!("Guest {n}"),
        lasts: 86_400_000,
        by_link: false,
        asks_account: false,
    };
    let invited: Invited = v.owner(INVITE, &invite, log_place());
    let person = invited.person;
    let accept = InvitationArgs {
        invitation: invited.invitation,
    };
    done(v.owner_answer(ACCEPT, &accept, log_place()), &ACCEPT);
    let out = v.owner_answer(
        PUT_OUT,
        &PutOutArgs {
            person,
            how: PutOutHow::Remove,
        },
        log_place(),
    );
    v.done_or_confirmed(out, &PUT_OUT);
    LetBackInArgs {
        person,
        role: roles::GUEST,
    }
}

/// The core's law over persons who hold the ordinary powers, with a pack that has a next version.
fn core(prepare: impl Fn(&mut Vault) + 'static) -> Openings {
    let ordinary = [
        powers::READ,
        powers::WORK,
        powers::GIVE,
        powers::ASSIGN_ROLE,
        MAKE_OWNER,
    ];
    Openings::of_the_core()
        .prepared(move |v| {
            for class in [MEMBER_ADD, MEMBER_REMOVE, WIDEN_OTHERS_GRANT] {
                v.never_ask_for(class);
            }
            prepare(v);
        })
        .ordinary(&ordinary, log_place())
}

#[test]
fn openings_of_the_core() {
    core(|v| {
        let lamp = Declaration::new(Name::new("lamp"), Version::new(1, 0, 0));
        v.build.compiled.push(lamp.clone());
        v.reopen();
        v.install(&lamp);
        v.put_setting(
            core_pack_api::decls::pack::keys::ASK_ON_EVERY_UPGRADE,
            core_pack_api::decls::setting::Value::Bool(true),
        );
        let note = PutRecordInput {
            kind: TABLE_RECORD,
            text: "gone".into(),
            fields: Default::default(),
            source: Source::UserStated,
            level: 0,
            written_from: vec![],
            origin: vec![],
            occurred: None,
        };
        let notes = Place::whole_world(id(0, "notes"));
        let row = decode(&owner(v, PUT_RECORD, &note, notes));
        v.erase(&row, notes);
    })
    .reads(
        RECEIPTS,
        |_, _| {
            plain(&ReceiptsAsk {
                from: Moment(0),
                to: Moment(u64::MAX),
                after: None,
            })
        },
        |_, _, seen| assert_eq!(decode::<ReceiptsPage>(seen).receipts, []),
    )
    .open(|_, _, seen| assert!(!decode::<ReceiptsPage>(seen).receipts.is_empty()))
    .reads(
        ERASE_ENTRIES,
        |_, _| plain(&()),
        |_, _, seen| assert_eq!(seen, [0]),
    )
    .open(|_, _, seen| assert!(seen[0] > 0))
    .verb(RESUME, OPENING_REQUIRED, |v, _| {
        plain(&v.grant(
            pack_holder(&Name::new("lamp")),
            None,
            &[powers::READ],
            Reach::Vault,
        ))
    })
    .verb(ACCEPT_UPGRADE, UPGRADE_WAITS, upgrade)
    .verb(SET_NAME, OPENING_REQUIRED, |v, n| {
        let machine = MachineId(v.host().gate().machine());
        plain(&NameArgs {
            machine,
            name: format!("Desk {n}"),
        })
    })
    .verb(LET_BACK_IN, OPENING_REQUIRED, |v, n| plain(&put_out(v, n)))
    .nested_word(NOT_AN_OWNER_KEY)
    .hold();
}

/// A move of Scope's that is the Owner's: the verb, its own word for "not you", and one valid call.
type Move = (Name, Name, fn(&mut Vault, &Rosters, u32) -> ActInput);

const MOVES: [Move; 8] = [
    (LINK_ROOM_PROJECT, NOT_THE_OWNER, |v, _, n| {
        let project = core_project::moves::root_id(v.owner_person()).0;
        let (room, _) = room(v, n);
        at(log_place(), &LinkRoomProject { room, project })
    }),
    (ADD_TO_ROOM, NOT_A_MEMBER, |_, of, n| {
        let (room, who, history) = (of.room(), id(n, "newcomer"), History::Full);
        at(
            place(0, "room"),
            &RoomAdd {
                room,
                who,
                history,
                role: None,
            },
        )
    }),
    (SET_ROOM_ROLE, NOT_A_MEMBER, |v, of, n| {
        let (room, who, role) = (of.room(), of.in_the_room(v, n), ROOM_ADMIN);
        at(place(0, "room"), &RoomRole { room, who, role })
    }),
    (REMOVE_FROM_ROOM, NOT_A_MEMBER, |v, of, n| {
        let (room, who) = (of.room(), of.in_the_room(v, n));
        at(place(0, "room"), &RoomMember { room, who })
    }),
    (START_THREAD, NOT_A_MEMBER, |_, of, n| {
        at(place(n, "thread"), &of.room())
    }),
    (ADD_TO_THREAD, NOT_A_MEMBER, |_, of, n| {
        let (thread, who, history) = (of.thread(), id(n, "newcomer"), History::Full);
        at(
            place(0, "thread"),
            &ThreadAdd {
                thread,
                who,
                history,
            },
        )
    }),
    (REMOVE_FROM_THREAD, NOT_A_MEMBER, |v, of, n| {
        let (thread, who, history) = (of.thread(), id(n, "person"), History::Full);
        owner(
            v,
            ADD_TO_THREAD,
            &ThreadAdd {
                thread,
                who,
                history,
            },
            place(0, "thread"),
        );
        at(place(0, "thread"), &ThreadMember { thread, who })
    }),
    (GIVE_CONTACT_SCOPE, NOT_THE_OWNER, |_, _, n| {
        let (place, window) = (place(n, "room"), Window::ALWAYS);
        let sights = vec![Sight {
            place,
            window,
            floor: 1,
        }];
        plain(&ContactSights {
            contact: id(n, "contact"),
            sights,
        })
    }),
];

#[test]
fn openings_of_scope() {
    let of: &'static Rosters = Box::leak(Box::default());
    let roster = |_: &mut Vault, _| {
        plain(&ScopeRosterQuery {
            of: of.room(),
            within: Window::ALWAYS,
            labels: false,
        })
    };
    let reads = core(|v| of.make(v))
        .reads(READ_ROSTER, roster, |_, _, seen| {
            assert_eq!(decode::<Option<ScopeRoster>>(seen), None)
        })
        .open(|_, _, seen| assert!(decode::<Option<ScopeRoster>>(seen).is_some()))
        .reads(
            READ_ROOMS,
            |_, _| plain(&Nothing),
            |_, _, seen| assert_eq!(seen, [0]),
        )
        .open(|_, _, seen| assert!(seen[0] > 0));
    let with_the_moves = MOVES.into_iter().fold(reads, |law, (verb, closed, call)| {
        law.verb(verb, OPENING_REQUIRED, move |v, n| call(v, of, n))
            .nested_word(closed)
    });
    with_the_moves.hold();
}

/// A closed move is refused before it waits for an ask, and an opened one waits; to a person who only signed in, and
/// so signs nothing, no opening is offered.
#[test]
fn a_closed_move_asks_nobody() {
    let classes = [
        MEMBER_ADD,
        MEMBER_REMOVE,
        WIDEN_OTHERS_GRANT,
        REVERSIBLE_WORK,
    ];
    let (mut v, of) = (Vault::open(Default::default()), Rosters::default());
    of.make(&mut v);
    let powers = [powers::READ, powers::WORK, powers::GIVE];
    let mina = v.let_in("Mina", None);
    v.give(Holder::person(mina.person), None, &powers, Reach::Vault);
    for class in classes.clone() {
        v.always_ask_for(class, mina.person);
    }
    let mut hosted = Vault::open_hosted(Default::default());
    for class in classes {
        hosted.never_ask_for(class);
    }
    let of_the_hosted = Rosters::default();
    of_the_hosted.make(&mut hosted);
    let mia = hosted.let_in_by_account("Mia", None);
    hosted.give(Holder::person(mia), None, &powers, Reach::Vault);

    for (n, (verb, _closed, call)) in (100..).zip(MOVES) {
        let frame = call(&mut hosted, &of_the_hosted, n);
        let place = frame.place.unwrap_or(log_place());
        let answer = hosted.call_signed_in(mia, verb.clone(), frame, place);
        let CallAnswer::Held {
            held: hosted_held, ..
        } = answer
        else {
            panic!("hosted {verb} must enter missing-power Check-in directly: {answer:?}");
        };
        let snap = hosted.host().gate().store.snapshot();
        let (hrow, _) = core_gate::call::read_held(&snap, &hosted_held).unwrap();
        let expected_power = core_pack_api::act_power_name(verb.as_str()).unwrap();
        let (ask, _) = core_checkin::read_ask(&snap, hrow.ask).unwrap();
        assert_eq!(ask.missing_power(), Some(&expected_power));
        hosted.open_sudo();
        hosted.deny_power_ask(hrow.ask);
        hosted.tick_after(86_400_001);
        hosted.ticks(4);

        let frame = call(&mut v, &of, n);
        let tell =
            |v: &mut Vault| v.call_frame_signed(Some(mina.key), verb.clone(), frame.clone(), place);
        let CallAnswer::Held { held: pow_held, .. } = tell(&mut v) else {
            panic!("{verb} must enter missing-power Check-in directly without its act power")
        };
        let snap = v.host().gate().store.snapshot();
        let (hrow, _) = core_gate::call::read_held(&snap, &pow_held).unwrap();
        let power = core_pack_api::act_power_name(verb.as_str()).unwrap();
        let (ask, _) = core_checkin::read_ask(&snap, hrow.ask).unwrap();
        assert_eq!(ask.missing_power(), Some(&power));
        v.deny_power_ask(hrow.ask);
        v.tick_after(86_400_001);
        v.ticks(4);
        let opening = v.grant(Holder::person(mina.person), None, &[power], Reach::Vault);
        let CallAnswer::Held { held, .. } = tell(&mut v) else {
            panic!("{verb} waits for ordinary Check-in once its act power is granted")
        };
        v.answer_the_ask_of(held);
        v.ticks(4);
        v.take_back(opening);
    }
}
