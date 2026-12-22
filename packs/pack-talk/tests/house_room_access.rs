//! Real-Gate integration tests for `house-room-at-the-root`:
//! role-free Talk grants at `At(root)`, started project room isolation, missing room,
//! repeated add, unrelated sibling conversation, nonmember isolation (including by-id reads
//! and writes), private-thread visibility, and former-member read/write boundaries.

use core_gate::core_body::part_a::project::READ_SEATS;
use core_gate::core_body::part_a::scope::{
    ADD_TO_ROOM, ADD_TO_THREAD, History, MAKE_ROOM, Nothing, READ_ROOMS, REMOVE_FROM_ROOM, RoomAdd,
    RoomMember, START_THREAD, ThreadAdd,
};
use core_gate::core_body::part_b::machine::NAME_AGENT;
use core_gate::types::CallAnswer;
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, Reach};
use core_pack_api::rows::scope::{Axis, Place};
use pack_talk::forms::{
    End, HeadMoveArgs, LastActivities, PartArgs, PostArgs, Posted, ReadLastActivityArgs,
    ReadRepliesArgs, ReadRoomArgs, ReadSpanArgs, ReadThreadArgs, ReadTurnArgs, ReadTurnModelsArgs,
    RepliesPage, RoomPage, SessionCloseArgs, SessionClosed, SpanRead, ThreadPage, TurnModels,
    TurnPlacing, TurnRead,
};
use pack_talk::{body, declaration, powers, verbs, words};
use proofs_host::{Build, LetIn, Vault, decode, done, refused};
use serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize)]
struct ProjectSeats {
    lead: Option<Id>,
    board: Vec<Id>,
    members: Vec<Id>,
    #[allow(dead_code)]
    parents: Vec<Id>,
}

const TEST: Purpose = Purpose::new("talk.house_room_access_test");

fn id(label: &[u8]) -> Id {
    Id::of(TEST, &[label])
}

fn root_place() -> Place {
    Place::whole_world(id(b"default-world"))
}

fn child_rel(label: &[u8]) -> Place {
    Place {
        relationship: Axis::One(id(label)),
        ..root_place()
    }
}

fn frame_at<T: Serialize>(place: Place, args: &T) -> ActInput {
    ActInput {
        place: Some(place),
        args: postcard::to_allocvec(args).expect("plain args"),
        ..ActInput::default()
    }
}

fn frame_read<T: Serialize>(args: &T) -> ActInput {
    ActInput {
        args: postcard::to_allocvec(args).expect("plain args"),
        ..ActInput::default()
    }
}

fn owner_move<T: Serialize>(vault: &mut Vault, verb: Name, args: &T, place: Place) -> Vec<u8> {
    let ans = vault.owner_frame(verb.clone(), frame_at(place, args), place);
    done(ans, &verb).0
}

fn open_vault() -> Vault {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()));
    vault.install(&declaration());
    vault.never_ask_for_reversible_work();
    vault
}

fn name_agent(vault: &mut Vault, who: Id) {
    let machine = vault.host().gate().machine();
    let named = (who, machine, None::<Id>);
    let answer = vault.owner_answer(NAME_AGENT, &named, core_vault::log::log_place());
    vault.done_or_confirmed(answer, &NAME_AGENT);
}

fn seat_role_free_agent(vault: &mut Vault, label: &str, root: Place, room: Id) -> LetIn {
    let agent = vault.let_in_agent(label, None);
    name_agent(vault, agent.person.0);
    owner_move(
        vault,
        ADD_TO_ROOM,
        &RoomAdd {
            room,
            who: agent.person.0,
            history: History::Full,
            role: None,
        },
        root,
    );
    vault.give(
        Holder::person(agent.person),
        None,
        &[powers::READ, powers::POST],
        Reach::At(root),
    );
    agent
}

fn post_args(room: Id, head: Option<Id>, text: &str) -> PostArgs {
    PostArgs {
        placing: TurnPlacing {
            room,
            thread: None,
            head,
            answers: None,
            addressed: Vec::new(),
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        },
        parts: vec![PartArgs {
            text: text.to_string(),
            quote: None,
        }],
        end: End::Complete,
        level: None,
    }
}

fn texts(page: &RoomPage) -> Vec<String> {
    page.turns
        .iter()
        .flat_map(|t| t.messages.iter().filter_map(|m| m.text.clone()))
        .collect()
}

#[test]
fn role_free_root_talk_grant_posts_and_reads_own_words_without_memory_read() {
    let mut vault = open_vault();
    let root = root_place();
    let house_room: Id = decode(&owner_move(&mut vault, MAKE_ROOM, &Nothing, root));
    let orch = seat_role_free_agent(&mut vault, "orchestrator", root, house_room);
    let lead_a = seat_role_free_agent(&mut vault, "lead-a", root, house_room);

    let posted: Posted = decode(
        &done(
            vault.call(
                Some(lead_a.key.clone()),
                verbs::TURN_POST,
                frame_at(root, &post_args(house_room, None, "hello from lead-a")),
                root,
            ),
            &verbs::TURN_POST,
        )
        .0,
    );

    let page: RoomPage = decode(
        &done(
            vault.call(
                Some(lead_a.key.clone()),
                verbs::READ_ROOM,
                frame_read(&ReadRoomArgs {
                    room: house_room,
                    after: None,
                    rows: None,
                    order: None,
                    limit: None,
                }),
                root,
            ),
            &verbs::READ_ROOM,
        )
        .0,
    );
    assert_eq!(texts(&page), ["hello from lead-a"]);

    let by_id: TurnRead = decode(
        &done(
            vault.call(
                Some(lead_a.key.clone()),
                verbs::READ_TURN,
                frame_read(&ReadTurnArgs {
                    room: house_room,
                    turn: posted.turn,
                }),
                root,
            ),
            &verbs::READ_TURN,
        )
        .0,
    );
    assert_eq!(
        by_id.turn.as_ref().map(|t| t.turn),
        Some(posted.turn),
        "member reads its own turn by id without memory.read"
    );

    let orch_page: RoomPage = decode(
        &done(
            vault.call(
                Some(orch.key.clone()),
                verbs::READ_ROOM,
                frame_read(&ReadRoomArgs {
                    room: house_room,
                    after: None,
                    rows: None,
                    order: None,
                    limit: None,
                }),
                root,
            ),
            &verbs::READ_ROOM,
        )
        .0,
    );
    assert_eq!(texts(&orch_page), ["hello from lead-a"]);

    // Role-free Talk grant does NOT confer `memory.read` (`scope.read_rooms`).
    let no_mem = refused(vault.call(
        Some(orch.key.clone()),
        READ_ROOMS,
        frame_read(&Nothing),
        root,
    ));
    assert_eq!(no_mem.word.as_str(), "grant.missing_power");
}

#[test]
fn nonmember_with_root_talk_grant_is_isolated_from_child_relationship_and_started_project_rooms() {
    let mut vault = open_vault();
    let root = root_place();
    let child = child_rel(b"other-company");
    let house_room: Id = decode(&owner_move(&mut vault, MAKE_ROOM, &Nothing, root));
    let other_room: Id = decode(&owner_move(&mut vault, MAKE_ROOM, &Nothing, child));

    // Also start an actual project inside `root.world`, with its own home room at `proj_place`.
    let proj_place = vault.start_project("company-b", root.world);
    let Axis::One(proj_id) = proj_place.project else {
        panic!("expected started project place");
    };
    let proj_rooms: Vec<core_gate::core_body::part_a::scope::ScopeRoom> = decode(
        &done(
            vault.owner_frame(READ_ROOMS, frame_read(&Nothing), proj_place),
            &READ_ROOMS,
        )
        .0,
    );
    let proj_room = match proj_rooms.iter().find(|r| r.place == proj_place) {
        Some(existing) => existing.room,
        None => decode(&owner_move(&mut vault, MAKE_ROOM, &Nothing, proj_place)),
    };

    let orch = seat_role_free_agent(&mut vault, "orchestrator", root, house_room);
    let other_lead = vault.let_in_agent("other-lead", Some(child));
    name_agent(&mut vault, other_lead.person.0);
    owner_move(
        &mut vault,
        ADD_TO_ROOM,
        &RoomAdd {
            room: other_room,
            who: other_lead.person.0,
            history: History::Full,
            role: None,
        },
        child,
    );
    let proj_lead = vault.let_in_agent("proj-lead", Some(proj_place));
    name_agent(&mut vault, proj_lead.person.0);
    owner_move(
        &mut vault,
        ADD_TO_ROOM,
        &RoomAdd {
            room: proj_room,
            who: proj_lead.person.0,
            history: History::Full,
            role: None,
        },
        proj_place,
    );

    let secret_rel: Posted = decode(
        &done(
            vault.owner_frame(
                verbs::TURN_POST,
                frame_at(child, &post_args(other_room, None, "secret rel words")),
                child,
            ),
            &verbs::TURN_POST,
        )
        .0,
    );
    let secret_proj: Posted = decode(
        &done(
            vault.owner_frame(
                verbs::TURN_POST,
                frame_at(
                    proj_place,
                    &post_args(proj_room, None, "secret project words"),
                ),
                proj_place,
            ),
            &verbs::TURN_POST,
        )
        .0,
    );

    // Nonmember `orch` has Talk powers at At(root) covering both `child` and `proj_place`,
    // yet cannot read or write either room, and gains no project seat.
    for (target_place, target_room, target_turn) in [
        (child, other_room, secret_rel.turn),
        (proj_place, proj_room, secret_proj.turn),
    ] {
        for place in [target_place, root] {
            let page: RoomPage = decode(
                &done(
                    vault.call(
                        Some(orch.key.clone()),
                        verbs::READ_ROOM,
                        frame_read(&ReadRoomArgs {
                            room: target_room,
                            after: None,
                            rows: None,
                            order: None,
                            limit: None,
                        }),
                        place,
                    ),
                    &verbs::READ_ROOM,
                )
                .0,
            );
            assert!(page.turns.is_empty() && page.head.is_none());

            assert_eq!(
                refused(vault.call(
                    Some(orch.key.clone()),
                    verbs::READ_TURN,
                    frame_read(&ReadTurnArgs {
                        room: target_room,
                        turn: target_turn,
                    }),
                    place,
                ))
                .word,
                words::NOT_IN_ROOM
            );
            assert_eq!(
                refused(vault.call(
                    Some(orch.key.clone()),
                    verbs::READ_THREAD,
                    frame_read(&ReadThreadArgs {
                        room: target_room,
                        thread: target_turn,
                        after: None,
                        rows: None,
                    }),
                    place,
                ))
                .word,
                words::NOT_IN_ROOM
            );
            assert_eq!(
                refused(vault.call(
                    Some(orch.key.clone()),
                    verbs::READ_REPLIES,
                    frame_read(&ReadRepliesArgs {
                        room: target_room,
                        turn: target_turn,
                        after: None,
                        rows: None,
                    }),
                    place,
                ))
                .word,
                words::NOT_IN_ROOM
            );
            assert_eq!(
                refused(vault.call(
                    Some(orch.key.clone()),
                    verbs::READ_SPAN,
                    frame_read(&ReadSpanArgs {
                        room: target_room,
                        after: target_turn,
                        through: target_turn,
                        session: None,
                        include_forks: false,
                    }),
                    place,
                ))
                .word,
                words::NOT_IN_ROOM
            );
            assert_eq!(
                refused(vault.call(
                    Some(orch.key.clone()),
                    verbs::READ_TURN_MODELS,
                    frame_read(&ReadTurnModelsArgs {
                        room: target_room,
                        thread: None,
                        after: None,
                    }),
                    place,
                ))
                .word,
                words::NOT_IN_ROOM
            );
            assert_eq!(
                refused(vault.call(
                    Some(orch.key.clone()),
                    verbs::TURN_POST,
                    frame_at(place, &post_args(target_room, None, "intrusion")),
                    place,
                ))
                .word,
                words::NOT_IN_ROOM
            );
            assert_eq!(
                refused(vault.call(
                    Some(orch.key.clone()),
                    verbs::HEAD_MOVE,
                    frame_at(
                        place,
                        &HeadMoveArgs {
                            room: target_room,
                            from: None,
                            to: target_turn,
                        }
                    ),
                    place,
                ))
                .word,
                words::LINK_REFUSED
            );
            let closed: SessionClosed = decode(
                &done(
                    vault.call(
                        Some(orch.key.clone()),
                        verbs::SESSION_CLOSE,
                        frame_at(place, &SessionCloseArgs { room: target_room }),
                        place,
                    ),
                    &verbs::SESSION_CLOSE,
                )
                .0,
            );
            assert!(closed.session.is_none());

            let activity: LastActivities = decode(
                &done(
                    vault.call(
                        Some(orch.key.clone()),
                        verbs::READ_LAST_ACTIVITY,
                        frame_read(&ReadLastActivityArgs {
                            rooms: vec![target_room],
                        }),
                        place,
                    ),
                    &verbs::READ_LAST_ACTIVITY,
                )
                .0,
            );
            assert_eq!(activity.rooms[0].last_activity_at, None);
        }

        // Posting to `house_room` from `target_place` (wrong place) is also refused.
        assert_eq!(
            refused(vault.call(
                Some(orch.key.clone()),
                verbs::TURN_POST,
                frame_at(target_place, &post_args(house_room, None, "wrong place")),
                target_place,
            ))
            .word,
            words::NOT_IN_ROOM
        );
    }

    // House room membership grants NO project seat on the started project.
    let seats: Option<ProjectSeats> = vault.owner(READ_SEATS, &proj_id, proj_place);
    let seats = seats.expect("started project has seats");
    assert!(
        !seats.members.contains(&orch.person.0)
            && !seats.board.contains(&orch.person.0)
            && seats.lead != Some(orch.person.0),
        "house room membership must not grant a project seat: {seats:?}"
    );

    // `other_lead` and `proj_lead` (NOT in `house_room`) keep full read & write access in their rooms!
    for (member, target_place, target_room, expected_text, head) in [
        (
            &other_lead,
            child,
            other_room,
            "secret rel words",
            secret_rel.turn,
        ),
        (
            &proj_lead,
            proj_place,
            proj_room,
            "secret project words",
            secret_proj.turn,
        ),
    ] {
        let page: RoomPage = decode(
            &done(
                vault.call(
                    Some(member.key.clone()),
                    verbs::READ_ROOM,
                    frame_read(&ReadRoomArgs {
                        room: target_room,
                        after: None,
                        rows: None,
                        order: None,
                        limit: None,
                    }),
                    target_place,
                ),
                &verbs::READ_ROOM,
            )
            .0,
        );
        assert_eq!(texts(&page), [expected_text]);
        let reply: Posted = decode(
            &done(
                vault.call(
                    Some(member.key.clone()),
                    verbs::TURN_POST,
                    frame_at(
                        target_place,
                        &post_args(target_room, Some(head), "child member reply"),
                    ),
                    target_place,
                ),
                &verbs::TURN_POST,
            )
            .0,
        );
        assert_ne!(reply.turn, head);
    }
}

#[test]
fn missing_room_refuses_writes_and_by_id_reads() {
    let mut vault = open_vault();
    let root = root_place();
    let house_room: Id = decode(&owner_move(&mut vault, MAKE_ROOM, &Nothing, root));
    let orch = seat_role_free_agent(&mut vault, "orchestrator", root, house_room);
    let missing = id(b"nonexistent-room");
    let fake_turn = id(b"nonexistent-turn");

    for who in [Some(orch.key.clone()), None] {
        assert_eq!(
            refused(vault.call(
                who.clone(),
                verbs::TURN_POST,
                frame_at(root, &post_args(missing, None, "into the void")),
                root,
            ))
            .word,
            words::NOT_IN_ROOM
        );
        assert_eq!(
            refused(vault.call(
                who.clone(),
                verbs::READ_TURN,
                frame_read(&ReadTurnArgs {
                    room: missing,
                    turn: fake_turn,
                }),
                root,
            ))
            .word,
            words::NOT_IN_ROOM
        );
        let page: RoomPage = decode(
            &done(
                vault.call(
                    who,
                    verbs::READ_ROOM,
                    frame_read(&ReadRoomArgs {
                        room: missing,
                        after: None,
                        rows: None,
                        order: None,
                        limit: None,
                    }),
                    root,
                ),
                &verbs::READ_ROOM,
            )
            .0,
        );
        assert!(page.turns.is_empty() && page.head.is_none());
    }
}

#[test]
fn repeated_add_to_house_room_refuses_duplicate_add_and_keeps_membership_intact() {
    let mut vault = open_vault();
    let root = root_place();
    let house_room: Id = decode(&owner_move(&mut vault, MAKE_ROOM, &Nothing, root));
    let agent = seat_role_free_agent(&mut vault, "lead-repeat", root, house_room);

    let second = vault.owner_frame(
        ADD_TO_ROOM,
        frame_at(
            root,
            &RoomAdd {
                room: house_room,
                who: agent.person.0,
                history: History::Full,
                role: None,
            },
        ),
        root,
    );
    assert!(matches!(second, CallAnswer::Refused { .. }));

    done(
        vault.call(
            Some(agent.key.clone()),
            verbs::TURN_POST,
            frame_at(root, &post_args(house_room, None, "still seated")),
            root,
        ),
        &verbs::TURN_POST,
    );
}

#[test]
fn unrelated_sibling_conversation_stays_isolated_across_places_and_worlds() {
    let mut vault = open_vault();
    let root = root_place();
    let house_room: Id = decode(&owner_move(&mut vault, MAKE_ROOM, &Nothing, root));
    let orch = seat_role_free_agent(&mut vault, "orchestrator", root, house_room);

    let sib_rel_a = child_rel(b"sibling-a");
    let sib_rel_b = child_rel(b"sibling-b");
    let other_world = Place::whole_world(id(b"other-world"));

    for (label, place) in [
        ("sibling-a", sib_rel_a),
        ("sibling-b", sib_rel_b),
        ("other-world", other_world),
    ] {
        let room: Id = decode(&owner_move(&mut vault, MAKE_ROOM, &Nothing, place));
        let posted: Posted = decode(
            &done(
                vault.owner_frame(
                    verbs::TURN_POST,
                    frame_at(place, &post_args(room, None, &format!("secret in {label}"))),
                    place,
                ),
                &verbs::TURN_POST,
            )
            .0,
        );
        let page: RoomPage = decode(
            &done(
                vault.call(
                    Some(orch.key.clone()),
                    verbs::READ_ROOM,
                    frame_read(&ReadRoomArgs {
                        room,
                        after: None,
                        rows: None,
                        order: None,
                        limit: None,
                    }),
                    root,
                ),
                &verbs::READ_ROOM,
            )
            .0,
        );
        assert!(page.turns.is_empty() && page.head.is_none());
        assert_eq!(
            refused(vault.call(
                Some(orch.key.clone()),
                verbs::READ_TURN,
                frame_read(&ReadTurnArgs {
                    room,
                    turn: posted.turn,
                }),
                root,
            ))
            .word,
            words::NOT_IN_ROOM
        );
        assert_eq!(
            refused(vault.call(
                Some(orch.key.clone()),
                verbs::TURN_POST,
                frame_at(root, &post_args(room, None, "sibling write")),
                root,
            ))
            .word,
            words::NOT_IN_ROOM
        );
    }
}

#[test]
fn private_thread_at_child_place_refuses_non_thread_member_write_and_by_id_read() {
    let mut vault = open_vault();
    let root = root_place();
    let house_room: Id = decode(&owner_move(&mut vault, MAKE_ROOM, &Nothing, root));
    let in_thread = seat_role_free_agent(&mut vault, "in-thread", root, house_room);
    let out_thread = seat_role_free_agent(&mut vault, "out-thread", root, house_room);

    let anchor: Posted = decode(
        &done(
            vault.owner_frame(
                verbs::TURN_POST,
                frame_at(root, &post_args(house_room, None, "trunk anchor")),
                root,
            ),
            &verbs::TURN_POST,
        )
        .0,
    );

    let thread_place = Place::whole_world(id(b"private-thread-world"));
    let thread_id: Id = decode(&owner_move(
        &mut vault,
        START_THREAD,
        &house_room,
        thread_place,
    ));
    owner_move(
        &mut vault,
        ADD_TO_THREAD,
        &ThreadAdd {
            thread: thread_id,
            who: in_thread.person.0,
            history: History::Full,
        },
        thread_place,
    );
    vault.give(
        Holder::person(out_thread.person),
        None,
        &[powers::READ, powers::POST],
        Reach::At(thread_place),
    );

    // Non-thread member cannot post into `thread_place` (trunk or threaded) and cannot read a hidden thread id there.
    assert_eq!(
        refused(vault.call(
            Some(out_thread.key.clone()),
            verbs::TURN_POST,
            frame_at(thread_place, &post_args(house_room, None, "thread hijack")),
            thread_place,
        ))
        .word,
        words::NOT_IN_ROOM
    );
    let threaded = TurnPlacing {
        thread: Some(anchor.turn),
        ..post_args(house_room, Some(anchor.turn), "thread hijack 2").placing
    };
    assert_eq!(
        refused(vault.call(
            Some(out_thread.key.clone()),
            verbs::TURN_POST,
            frame_at(
                thread_place,
                &PostArgs {
                    placing: threaded,
                    parts: vec![PartArgs {
                        text: "thread hijack 2".into(),
                        quote: None,
                    }],
                    end: End::Complete,
                    level: None,
                }
            ),
            thread_place,
        ))
        .word,
        words::LINK_REFUSED
    );
    let page: RoomPage = decode(
        &done(
            vault.call(
                Some(out_thread.key.clone()),
                verbs::READ_ROOM,
                frame_read(&ReadRoomArgs {
                    room: house_room,
                    after: None,
                    rows: None,
                    order: None,
                    limit: None,
                }),
                thread_place,
            ),
            &verbs::READ_ROOM,
        )
        .0,
    );
    assert!(page.turns.is_empty() && page.head.is_none());
    assert_eq!(
        refused(vault.call(
            Some(out_thread.key.clone()),
            verbs::READ_TURN,
            frame_read(&ReadTurnArgs {
                room: house_room,
                turn: id(b"hidden-thread-turn"),
            }),
            thread_place,
        ))
        .word,
        words::NOT_IN_ROOM
    );
}

#[test]
fn former_member_reads_prior_turns_and_cannot_post_after_removal() {
    let mut vault = open_vault();
    let root = root_place();
    let house_room: Id = decode(&owner_move(&mut vault, MAKE_ROOM, &Nothing, root));
    let agent = seat_role_free_agent(&mut vault, "leaving-agent", root, house_room);

    let before: Posted = decode(
        &done(
            vault.call(
                Some(agent.key.clone()),
                verbs::TURN_POST,
                frame_at(root, &post_args(house_room, None, "while in house")),
                root,
            ),
            &verbs::TURN_POST,
        )
        .0,
    );
    vault.machine.later(1_000);
    owner_move(
        &mut vault,
        REMOVE_FROM_ROOM,
        &RoomMember {
            room: house_room,
            who: agent.person.0,
        },
        root,
    );
    vault.machine.later(1_000);
    let after: Posted = decode(
        &done(
            vault.owner_frame(
                verbs::TURN_POST,
                frame_at(
                    root,
                    &post_args(house_room, Some(before.turn), "after removal"),
                ),
                root,
            ),
            &verbs::TURN_POST,
        )
        .0,
    );

    let page: RoomPage = decode(
        &done(
            vault.call(
                Some(agent.key.clone()),
                verbs::READ_ROOM,
                frame_read(&ReadRoomArgs {
                    room: house_room,
                    after: None,
                    rows: None,
                    order: None,
                    limit: None,
                }),
                root,
            ),
            &verbs::READ_ROOM,
        )
        .0,
    );
    assert_eq!(texts(&page), ["while in house"]);
    let prior: TurnRead = decode(
        &done(
            vault.call(
                Some(agent.key.clone()),
                verbs::READ_TURN,
                frame_read(&ReadTurnArgs {
                    room: house_room,
                    turn: before.turn,
                }),
                root,
            ),
            &verbs::READ_TURN,
        )
        .0,
    );
    assert_eq!(prior.turn.as_ref().map(|t| t.turn), Some(before.turn));
    assert_eq!(
        refused(vault.call(
            Some(agent.key.clone()),
            verbs::READ_TURN,
            frame_read(&ReadTurnArgs {
                room: house_room,
                turn: after.turn,
            }),
            root,
        ))
        .word,
        words::NOT_IN_ROOM
    );
    assert_eq!(
        refused(vault.call(
            Some(agent.key.clone()),
            verbs::TURN_POST,
            frame_at(root, &post_args(house_room, None, "post after removal")),
            root,
        ))
        .word,
        words::NOT_IN_ROOM
    );
}

#[test]
fn former_member_empty_subreads_stay_ok() {
    let mut vault = open_vault();
    let root = root_place();
    let house_room: Id = decode(&owner_move(&mut vault, MAKE_ROOM, &Nothing, root));
    let agent = seat_role_free_agent(&mut vault, "former-subread-agent", root, house_room);
    let mem_agent = seat_role_free_agent(&mut vault, "former-mem-agent", root, house_room);
    vault.give(
        Holder::person(mem_agent.person),
        None,
        &[Name::new("memory.read")],
        Reach::At(root),
    );
    // Unauthorized non-member with root Talk grant (never in `house_room`).
    let outsider = vault.let_in_agent("outsider-subread", None);
    name_agent(&mut vault, outsider.person.0);
    vault.give(
        Holder::person(outsider.person),
        None,
        &[powers::READ, powers::POST],
        Reach::At(root),
    );

    let before: Posted = decode(
        &done(
            vault.call(
                Some(agent.key.clone()),
                verbs::TURN_POST,
                frame_at(root, &post_args(house_room, None, "visible prior turn")),
                root,
            ),
            &verbs::TURN_POST,
        )
        .0,
    );
    vault.machine.later(1_000);
    for who in [agent.person.0, mem_agent.person.0] {
        owner_move(
            &mut vault,
            REMOVE_FROM_ROOM,
            &RoomMember {
                room: house_room,
                who,
            },
            root,
        );
    }
    vault.machine.later(1_000);
    let after: Posted = decode(
        &done(
            vault.owner_frame(
                verbs::TURN_POST,
                frame_at(
                    root,
                    &post_args(house_room, Some(before.turn), "post-removal turn"),
                ),
                root,
            ),
            &verbs::TURN_POST,
        )
        .0,
    );

    // Both former members (role-free and with memory.read) keep valid empty sub-reads
    // and SHAPE_REFUSED on bad talk.read.span shapes.
    for key in [&agent.key, &mem_agent.key] {
        let replies: RepliesPage = decode(
            &done(
                vault.call(
                    Some(key.clone()),
                    verbs::READ_REPLIES,
                    frame_read(&ReadRepliesArgs {
                        room: house_room,
                        turn: before.turn,
                        after: None,
                        rows: None,
                    }),
                    root,
                ),
                &verbs::READ_REPLIES,
            )
            .0,
        );
        assert!(replies.replies.is_empty());

        let thread: ThreadPage = decode(
            &done(
                vault.call(
                    Some(key.clone()),
                    verbs::READ_THREAD,
                    frame_read(&ReadThreadArgs {
                        room: house_room,
                        thread: before.turn,
                        after: None,
                        rows: None,
                    }),
                    root,
                ),
                &verbs::READ_THREAD,
            )
            .0,
        );
        assert!(thread.turns.is_empty() && thread.count == 0);

        let span: SpanRead = decode(
            &done(
                vault.call(
                    Some(key.clone()),
                    verbs::READ_SPAN,
                    frame_read(&ReadSpanArgs {
                        room: house_room,
                        after: before.turn,
                        through: before.turn,
                        session: None,
                        include_forks: false,
                    }),
                    root,
                ),
                &verbs::READ_SPAN,
            )
            .0,
        );
        assert!(span.turns.is_empty());

        let models: TurnModels = decode(
            &done(
                vault.call(
                    Some(key.clone()),
                    verbs::READ_TURN_MODELS,
                    frame_read(&ReadTurnModelsArgs {
                        room: house_room,
                        thread: Some(before.turn),
                        after: None,
                    }),
                    root,
                ),
                &verbs::READ_TURN_MODELS,
            )
            .0,
        );
        assert!(models.turns.is_empty());

        // Bad talk.read.span shapes preserve words::SHAPE_REFUSED rather than NOT_IN_ROOM.
        assert_eq!(
            refused(vault.call(
                Some(key.clone()),
                verbs::READ_SPAN,
                frame_read(&ReadSpanArgs {
                    room: house_room,
                    after: before.turn,
                    through: before.turn,
                    session: None,
                    include_forks: true,
                }),
                root,
            ))
            .word,
            words::SHAPE_REFUSED
        );
        assert_eq!(
            refused(vault.call(
                Some(key.clone()),
                verbs::READ_SPAN,
                frame_read(&ReadSpanArgs {
                    room: house_room,
                    after: before.turn,
                    through: after.turn,
                    session: None,
                    include_forks: false,
                }),
                root,
            ))
            .word,
            words::SHAPE_REFUSED
        );
        assert_eq!(
            refused(vault.call(
                Some(key.clone()),
                verbs::READ_SPAN,
                frame_read(&ReadSpanArgs {
                    room: house_room,
                    after: id(b"missing-span-a"),
                    through: id(b"missing-span-b"),
                    session: None,
                    include_forks: false,
                }),
                root,
            ))
            .word,
            words::SHAPE_REFUSED
        );
    }

    // Unauthorized non-member with no historical sight is still refused talk.not_in_room.
    assert_eq!(
        refused(vault.call(
            Some(outsider.key.clone()),
            verbs::READ_REPLIES,
            frame_read(&ReadRepliesArgs {
                room: house_room,
                turn: before.turn,
                after: None,
                rows: None,
            }),
            root,
        ))
        .word,
        words::NOT_IN_ROOM
    );
    assert_eq!(
        refused(vault.call(
            Some(outsider.key.clone()),
            verbs::READ_THREAD,
            frame_read(&ReadThreadArgs {
                room: house_room,
                thread: before.turn,
                after: None,
                rows: None,
            }),
            root,
        ))
        .word,
        words::NOT_IN_ROOM
    );
    assert_eq!(
        refused(vault.call(
            Some(outsider.key.clone()),
            verbs::READ_SPAN,
            frame_read(&ReadSpanArgs {
                room: house_room,
                after: before.turn,
                through: before.turn,
                session: None,
                include_forks: false,
            }),
            root,
        ))
        .word,
        words::NOT_IN_ROOM
    );
    assert_eq!(
        refused(vault.call(
            Some(outsider.key.clone()),
            verbs::READ_TURN_MODELS,
            frame_read(&ReadTurnModelsArgs {
                room: house_room,
                thread: Some(before.turn),
                after: None,
            }),
            root,
        ))
        .word,
        words::NOT_IN_ROOM
    );
}

#[test]
fn wrong_place_subreads_refuse_not_in_room_for_child_room_member() {
    let mut vault = open_vault();
    let root = root_place();
    let child_place = child_rel(b"wrong-place-child");
    let sibling_place = child_rel(b"wrong-place-sibling");
    assert!(!root.is_inside(&child_place) && !sibling_place.is_inside(&child_place));

    let child_room: Id = decode(&owner_move(&mut vault, MAKE_ROOM, &Nothing, child_place));
    let member = vault.let_in_agent("child-room-member", None);
    name_agent(&mut vault, member.person.0);
    let mem_member = vault.let_in_agent("child-room-mem-member", None);
    name_agent(&mut vault, mem_member.person.0);
    for who in [member.person, mem_member.person] {
        owner_move(
            &mut vault,
            ADD_TO_ROOM,
            &RoomAdd {
                room: child_room,
                who: who.0,
                history: History::Full,
                role: None,
            },
            child_place,
        );
        vault.give(
            Holder::person(who),
            None,
            &[powers::READ, powers::POST],
            Reach::At(root),
        );
    }
    vault.give(
        Holder::person(mem_member.person),
        None,
        &[Name::new("memory.read")],
        Reach::At(root),
    );

    let posted: Posted = decode(
        &done(
            vault.call(
                Some(member.key.clone()),
                verbs::TURN_POST,
                frame_at(child_place, &post_args(child_room, None, "child room turn")),
                child_place,
            ),
            &verbs::TURN_POST,
        )
        .0,
    );

    // Positive control at `child_place`: the member sees the turn and keeps empty sub-reads.
    let at_child: TurnRead = decode(
        &done(
            vault.call(
                Some(member.key.clone()),
                verbs::READ_TURN,
                frame_read(&ReadTurnArgs {
                    room: child_room,
                    turn: posted.turn,
                }),
                child_place,
            ),
            &verbs::READ_TURN,
        )
        .0,
    );
    assert_eq!(at_child.turn.as_ref().map(|t| t.turn), Some(posted.turn));

    // Querying `child_room` at `root` or a sibling place (where `!place.is_inside(&child_place)`)
    // must refuse `talk.not_in_room` across every sub-read (never empty `Ok` or `talk.shape_refused`).
    for wrong_place in [root, sibling_place] {
        for key in [&member.key, &mem_member.key] {
            assert_eq!(
                refused(vault.call(
                    Some(key.clone()),
                    verbs::READ_TURN,
                    frame_read(&ReadTurnArgs {
                        room: child_room,
                        turn: posted.turn,
                    }),
                    wrong_place,
                ))
                .word,
                words::NOT_IN_ROOM
            );
            assert_eq!(
                refused(vault.call(
                    Some(key.clone()),
                    verbs::READ_THREAD,
                    frame_read(&ReadThreadArgs {
                        room: child_room,
                        thread: posted.turn,
                        after: None,
                        rows: None,
                    }),
                    wrong_place,
                ))
                .word,
                words::NOT_IN_ROOM
            );
            assert_eq!(
                refused(vault.call(
                    Some(key.clone()),
                    verbs::READ_REPLIES,
                    frame_read(&ReadRepliesArgs {
                        room: child_room,
                        turn: posted.turn,
                        after: None,
                        rows: None,
                    }),
                    wrong_place,
                ))
                .word,
                words::NOT_IN_ROOM
            );
            assert_eq!(
                refused(vault.call(
                    Some(key.clone()),
                    verbs::READ_SPAN,
                    frame_read(&ReadSpanArgs {
                        room: child_room,
                        after: posted.turn,
                        through: posted.turn,
                        session: None,
                        include_forks: false,
                    }),
                    wrong_place,
                ))
                .word,
                words::NOT_IN_ROOM
            );
            assert_eq!(
                refused(vault.call(
                    Some(key.clone()),
                    verbs::READ_SPAN,
                    frame_read(&ReadSpanArgs {
                        room: child_room,
                        after: posted.turn,
                        through: posted.turn,
                        session: None,
                        include_forks: true,
                    }),
                    wrong_place,
                ))
                .word,
                words::NOT_IN_ROOM
            );
            assert_eq!(
                refused(vault.call(
                    Some(key.clone()),
                    verbs::READ_TURN_MODELS,
                    frame_read(&ReadTurnModelsArgs {
                        room: child_room,
                        thread: Some(posted.turn),
                        after: None,
                    }),
                    wrong_place,
                ))
                .word,
                words::NOT_IN_ROOM
            );
            assert_eq!(
                refused(vault.call(
                    Some(key.clone()),
                    verbs::READ_TURN_MODELS,
                    frame_read(&ReadTurnModelsArgs {
                        room: child_room,
                        thread: None,
                        after: None,
                    }),
                    wrong_place,
                ))
                .word,
                words::NOT_IN_ROOM
            );
        }
    }
}

#[test]
fn private_thread_non_member_cross_place_subreads_refuse_not_in_room() {
    let mut vault = open_vault();
    let root = root_place();
    let house_room: Id = decode(&owner_move(&mut vault, MAKE_ROOM, &Nothing, root));
    let in_thread = seat_role_free_agent(&mut vault, "in-thread-subread", root, house_room);
    let out_thread = seat_role_free_agent(&mut vault, "out-thread-subread", root, house_room);

    let anchor: Posted = decode(
        &done(
            vault.owner_frame(
                verbs::TURN_POST,
                frame_at(root, &post_args(house_room, None, "trunk anchor")),
                root,
            ),
            &verbs::TURN_POST,
        )
        .0,
    );

    let thread_place = Place::whole_world(id(b"private-thread-cross-place-world"));
    assert!(!thread_place.is_inside(&root));
    let thread_id: Id = decode(&owner_move(
        &mut vault,
        START_THREAD,
        &house_room,
        thread_place,
    ));
    owner_move(
        &mut vault,
        ADD_TO_THREAD,
        &ThreadAdd {
            thread: thread_id,
            who: in_thread.person.0,
            history: History::Full,
        },
        thread_place,
    );
    vault.give(
        Holder::person(out_thread.person),
        None,
        &[powers::READ, powers::POST],
        Reach::At(thread_place),
    );

    // Positive control: `out_thread` sees `anchor` at `root`.
    let at_root: TurnRead = decode(
        &done(
            vault.call(
                Some(out_thread.key.clone()),
                verbs::READ_TURN,
                frame_read(&ReadTurnArgs {
                    room: house_room,
                    turn: anchor.turn,
                }),
                root,
            ),
            &verbs::READ_TURN,
        )
        .0,
    );
    assert_eq!(at_root.turn.as_ref().map(|t| t.turn), Some(anchor.turn));

    // At `thread_place` (where zero turns of `house_room` are visible to `out_thread`),
    // every sub-read naming `anchor.turn` or scanning `house_room` must refuse `talk.not_in_room`.
    assert_eq!(
        refused(vault.call(
            Some(out_thread.key.clone()),
            verbs::READ_TURN,
            frame_read(&ReadTurnArgs {
                room: house_room,
                turn: anchor.turn,
            }),
            thread_place,
        ))
        .word,
        words::NOT_IN_ROOM
    );
    assert_eq!(
        refused(vault.call(
            Some(out_thread.key.clone()),
            verbs::READ_THREAD,
            frame_read(&ReadThreadArgs {
                room: house_room,
                thread: anchor.turn,
                after: None,
                rows: None,
            }),
            thread_place,
        ))
        .word,
        words::NOT_IN_ROOM
    );
    assert_eq!(
        refused(vault.call(
            Some(out_thread.key.clone()),
            verbs::READ_REPLIES,
            frame_read(&ReadRepliesArgs {
                room: house_room,
                turn: anchor.turn,
                after: None,
                rows: None,
            }),
            thread_place,
        ))
        .word,
        words::NOT_IN_ROOM
    );
    assert_eq!(
        refused(vault.call(
            Some(out_thread.key.clone()),
            verbs::READ_SPAN,
            frame_read(&ReadSpanArgs {
                room: house_room,
                after: anchor.turn,
                through: anchor.turn,
                session: None,
                include_forks: false,
            }),
            thread_place,
        ))
        .word,
        words::NOT_IN_ROOM
    );
    assert_eq!(
        refused(vault.call(
            Some(out_thread.key.clone()),
            verbs::READ_SPAN,
            frame_read(&ReadSpanArgs {
                room: house_room,
                after: anchor.turn,
                through: anchor.turn,
                session: None,
                include_forks: true,
            }),
            thread_place,
        ))
        .word,
        words::NOT_IN_ROOM
    );
    assert_eq!(
        refused(vault.call(
            Some(out_thread.key.clone()),
            verbs::READ_TURN_MODELS,
            frame_read(&ReadTurnModelsArgs {
                room: house_room,
                thread: Some(anchor.turn),
                after: None,
            }),
            thread_place,
        ))
        .word,
        words::NOT_IN_ROOM
    );
    assert_eq!(
        refused(vault.call(
            Some(out_thread.key.clone()),
            verbs::READ_TURN_MODELS,
            frame_read(&ReadTurnModelsArgs {
                room: house_room,
                thread: None,
                after: None,
            }),
            thread_place,
        ))
        .word,
        words::NOT_IN_ROOM
    );
}

#[test]
fn former_member_with_only_narrower_private_thread_turn_is_refused_at_root() {
    use core_pack_api::base::register::Refusal;
    use core_pack_api::decls::grant::pack_holder;
    use core_pack_api::decls::schedule::{JobDecl, When};
    use core_pack_api::rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
    use core_pack_api::{
        ActContext, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, GrantAsked,
        HookOutcome, HookPoint, InnerCall, Pin, Undo, VerbDecl, Version,
    };
    use std::sync::{Arc, Mutex};

    const POSTER_PACK: Name = Name::new("test_thread_poster");
    const POSTER_JOB: Name = Name::new("test_thread_poster.post");
    const POSTER_SEED: Name = Name::new("test_thread_poster.seed");
    const POSTER_EFFECT: Name = Name::new("test_thread_poster.posted");
    const POSTER_KIND: Name = Name::new("test_thread_poster.seed_row");
    const POSTER_TABLE: Name = Name::new("test_thread_poster.seed_row");

    struct PosterBody {
        decl: Declaration,
        pending: Arc<Mutex<Option<(Place, Vec<u8>, PostArgs)>>>,
        outcome: Arc<Mutex<Option<Result<Posted, String>>>>,
    }

    impl CompiledBody for PosterBody {
        fn pin(&self) -> Pin {
            self.decl.pin()
        }

        fn call(
            &self,
            name: &Name,
            cx: &ActContext,
            view: &dyn View,
            input: &[u8],
            core: &dyn CoreCalls,
        ) -> Result<Answer, Refusal> {
            if *name == POSTER_SEED {
                let frame: ActInput = postcard::from_bytes(input).expect("seed frame");
                let key = RowKey::new(POSTER_TABLE, frame.args);
                let draft = Draft::new(key, POSTER_KIND, cx.place, b"seed".to_vec());
                return Ok(Answer {
                    output: Vec::new(),
                    batch: Batch::new().put(draft),
                    ..Answer::default()
                });
            }
            let task = self.pending.lock().expect("pending lock").take();
            if let Some((place, seed_bytes, args)) = task {
                // Read a row at `place` so the Vault-level job may place its nested post there.
                let _ = view.get(&RowKey::new(POSTER_TABLE, seed_bytes));
                let frame = ActInput {
                    place: Some(place),
                    args: postcard::to_allocvec(&args).expect("post args"),
                    ..ActInput::default()
                }
                .encode();
                let res = match core.call_verb(&verbs::TURN_POST, &frame) {
                    InnerCall::Done(bytes) => Ok(decode::<Posted>(&bytes)),
                    InnerCall::Refused(r) => Err(format!("{}: {}", r.word, r.why)),
                    other => Err(format!("unexpected inner answer: {other:?}")),
                };
                *self.outcome.lock().expect("outcome lock") = Some(res);
            }
            Ok(Answer {
                output: Vec::new(),
                batch: Batch::new(),
                ..Answer::default()
            })
        }

        fn hook(
            &self,
            _hook: &Name,
            _cx: &ActContext,
            _view: &dyn View,
            _point: &HookPoint,
        ) -> Result<Vec<HookOutcome>, Refusal> {
            Ok(Vec::new())
        }
    }

    let mut poster_decl = Declaration::new(POSTER_PACK, Version::new(0, 1, 0));
    poster_decl.body = BodyForm::Compiled;
    poster_decl.kinds = vec![KindDecl::new(POSTER_KIND, POSTER_TABLE, Shape::Table)];
    poster_decl.effects = vec![EffectDecl {
        name: POSTER_EFFECT,
        guarded: false,
    }];
    poster_decl.verbs = vec![
        VerbDecl::write(
            POSTER_JOB,
            Name::new("test_thread_poster.args"),
            Name::new("test_thread_poster.out"),
            Name::new("checkin.class.reversible_work"),
            Undo::Unstated,
            &[POSTER_EFFECT],
        ),
        VerbDecl::write(
            POSTER_SEED,
            Name::new("test_thread_poster.seed_args"),
            Name::new("test_thread_poster.seed_out"),
            Name::new("checkin.class.reversible_work"),
            Undo::Unstated,
            &[POSTER_EFFECT],
        ),
    ];
    poster_decl.jobs = vec![
        JobDecl::new(POSTER_JOB, When::Every { period_ms: 60_000 })
            .on_the_home_machine()
            .may_be_taken_again(),
    ];
    poster_decl.grant_asked = GrantAsked {
        powers: [POSTER_JOB, powers::POST].into_iter().collect(),
    };

    let pending = Arc::new(Mutex::new(None));
    let outcome = Arc::new(Mutex::new(None));
    let poster_body = PosterBody {
        decl: poster_decl.clone(),
        pending: Arc::clone(&pending),
        outcome: Arc::clone(&outcome),
    };

    let mut vault = Vault::open(
        Build::default()
            .with_pack(declaration(), body())
            .with_pack(poster_decl.clone(), poster_body),
    );
    vault.install(&declaration());
    vault.install(&poster_decl);
    vault.never_ask_for_reversible_work();

    let root = root_place();
    let root_b = Place::whole_world(id(b"former-private-thread-root-b"));
    let narrower_place = child_rel(b"narrower-turn-inside-root");
    let private_thread_world = Place::whole_world(id(b"former-private-thread-world"));
    assert!(narrower_place.is_inside(&root) && !root.is_inside(&narrower_place));
    assert!(!root_b.is_inside(&private_thread_world));

    vault.give(pack_holder(&POSTER_PACK), None, &[POSTER_JOB], Reach::Vault);
    for reach_place in [root, root_b, private_thread_world] {
        vault.give(
            pack_holder(&POSTER_PACK),
            None,
            &[powers::POST, powers::READ],
            Reach::At(reach_place),
        );
    }

    // Case A: former member of `house_room` at `root` who only saw a narrower-place turn inside
    // `root` (`!root.is_inside(&narrower_place)`).
    // Case B: former member of `house_room_b` at `root_b` who only saw a `START_THREAD` private
    // thread turn at `private_thread_world` (`!root_b.is_inside(&private_thread_world)`).
    let mut posted_turns = Vec::new();
    for (label, room_place, turn_place, with_thread) in [
        ("narrower-inside-root", root, narrower_place, false),
        ("private-thread-world", root_b, private_thread_world, true),
    ] {
        let house_room: Id = decode(&owner_move(&mut vault, MAKE_ROOM, &Nothing, room_place));
        let former = seat_role_free_agent(&mut vault, label, room_place, house_room);
        if with_thread {
            let thread_id: Id = decode(&owner_move(
                &mut vault,
                START_THREAD,
                &house_room,
                turn_place,
            ));
            owner_move(
                &mut vault,
                ADD_TO_THREAD,
                &ThreadAdd {
                    thread: thread_id,
                    who: former.person.0,
                    history: History::Full,
                },
                turn_place,
            );
            vault.give(
                Holder::person(former.person),
                None,
                &[powers::READ, powers::POST],
                Reach::At(turn_place),
            );
        }

        let seed_label = label.to_string();
        done(
            vault.owner_frame(POSTER_SEED, frame_read(&seed_label), turn_place),
            &POSTER_SEED,
        );
        let seed_bytes = postcard::to_allocvec(&seed_label).expect("seed bytes");
        *pending.lock().expect("pending lock") = Some((
            turn_place,
            seed_bytes,
            post_args(house_room, None, &format!("turn at {label}")),
        ));
        vault.machine.later(60_000);
        vault.ticks(4);
        let thread_turn = outcome
            .lock()
            .expect("outcome lock")
            .take()
            .expect("poster job ran")
            .expect("narrower/private-thread turn committed");
        posted_turns.push((house_room, thread_turn.turn, turn_place));

        vault.machine.later(1_000);
        owner_move(
            &mut vault,
            REMOVE_FROM_ROOM,
            &RoomMember {
                room: house_room,
                who: former.person.0,
            },
            room_place,
        );

        // Positive control: `former` still sees `thread_turn` at `turn_place`.
        let at_turn_place: TurnRead = decode(
            &done(
                vault.call(
                    Some(former.key.clone()),
                    verbs::READ_TURN,
                    frame_read(&ReadTurnArgs {
                        room: house_room,
                        turn: thread_turn.turn,
                    }),
                    turn_place,
                ),
                &verbs::READ_TURN,
            )
            .0,
        );
        assert_eq!(
            at_turn_place.turn.as_ref().map(|t| t.turn),
            Some(thread_turn.turn)
        );

        // At `room_place`, `former` has zero turns covering `room_place` (`!room_place.is_inside(&turn_place)`):
        // `talk.read.turn` and every sub-read must consistently refuse `talk.not_in_room`.
        assert_eq!(
            refused(vault.call(
                Some(former.key.clone()),
                verbs::READ_TURN,
                frame_read(&ReadTurnArgs {
                    room: house_room,
                    turn: thread_turn.turn,
                }),
                room_place,
            ))
            .word,
            words::NOT_IN_ROOM
        );
        assert_eq!(
            refused(vault.call(
                Some(former.key.clone()),
                verbs::READ_THREAD,
                frame_read(&ReadThreadArgs {
                    room: house_room,
                    thread: thread_turn.turn,
                    after: None,
                    rows: None,
                }),
                room_place,
            ))
            .word,
            words::NOT_IN_ROOM
        );
        assert_eq!(
            refused(vault.call(
                Some(former.key.clone()),
                verbs::READ_REPLIES,
                frame_read(&ReadRepliesArgs {
                    room: house_room,
                    turn: thread_turn.turn,
                    after: None,
                    rows: None,
                }),
                room_place,
            ))
            .word,
            words::NOT_IN_ROOM
        );
        assert_eq!(
            refused(vault.call(
                Some(former.key.clone()),
                verbs::READ_SPAN,
                frame_read(&ReadSpanArgs {
                    room: house_room,
                    after: thread_turn.turn,
                    through: thread_turn.turn,
                    session: None,
                    include_forks: false,
                }),
                room_place,
            ))
            .word,
            words::NOT_IN_ROOM
        );
        assert_eq!(
            refused(vault.call(
                Some(former.key.clone()),
                verbs::READ_SPAN,
                frame_read(&ReadSpanArgs {
                    room: house_room,
                    after: thread_turn.turn,
                    through: thread_turn.turn,
                    session: None,
                    include_forks: true,
                }),
                room_place,
            ))
            .word,
            words::NOT_IN_ROOM
        );
        assert_eq!(
            refused(vault.call(
                Some(former.key.clone()),
                verbs::READ_TURN_MODELS,
                frame_read(&ReadTurnModelsArgs {
                    room: house_room,
                    thread: Some(thread_turn.turn),
                    after: None,
                }),
                room_place,
            ))
            .word,
            words::NOT_IN_ROOM
        );
        assert_eq!(
            refused(vault.call(
                Some(former.key.clone()),
                verbs::READ_TURN_MODELS,
                frame_read(&ReadTurnModelsArgs {
                    room: house_room,
                    thread: None,
                    after: None,
                }),
                room_place,
            ))
            .word,
            words::NOT_IN_ROOM
        );
    }

    let stored = vault.stored_rows();
    for (house_room, turn_id, expected_place) in posted_turns {
        let row = stored
            .iter()
            .find(|(k, _)| *k == pack_talk::kept_forms::turn_row_key(house_room, turn_id))
            .expect("narrower/private-thread turn row stored");
        assert_eq!(row.1.place, expected_place);
    }
}

#[test]
fn multi_turn_scan_advances_past_narrower_turns_to_find_visible_turn_at_act_place() {
    use core_pack_api::base::register::Refusal;
    use core_pack_api::decls::grant::HolderKind;
    use core_pack_api::rows::conversation::{
        ConversationBody, TABLE_CONVERSATION, TABLE_TURN, Within,
    };
    use core_pack_api::rows::scope::{Moment, ScopeValue, level};
    use core_pack_api::rows::store::{Draft, KindDecl, Row, RowKey, Stamp, View};
    use core_pack_api::{CompiledBody, CoreCalls, InnerCall, READ_ROSTER, ScopeRoster};
    use pack_talk::forms::Turn;
    use pack_talk::kept_forms::{conversation_row_key, turn_body, turn_row_key};
    use pack_talk::kinds;
    use std::cell::RefCell;
    use std::collections::BTreeMap;

    struct UnfilteredScanView {
        rows: BTreeMap<RowKey, Row>,
        act_place: Place,
        range_scans: RefCell<Vec<(Vec<u8>, usize, usize)>>,
    }

    impl View for UnfilteredScanView {
        fn get(&self, key: &RowKey) -> Option<Row> {
            self.rows.get(key).cloned()
        }

        fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
            self.rows
                .iter()
                .filter(|(k, r)| {
                    k.table == *table
                        && k.key.starts_with(prefix)
                        && (*table != TABLE_TURN || self.act_place.is_inside(&r.place))
                })
                .map(|(k, r)| (k.key.clone(), r.clone()))
                .collect()
        }

        fn scan_range(
            &self,
            table: &Name,
            from: &[u8],
            to: Option<&[u8]>,
            limit: usize,
        ) -> Vec<(Vec<u8>, Row)> {
            // Deliberately does NOT pre-filter `TABLE_TURN` by `act_place.is_inside(&r.place)`
            // so `has_visible_turn_in_room` itself must filter and paginate past narrower turns.
            let page: Vec<(Vec<u8>, Row)> = self
                .rows
                .iter()
                .filter(|(k, _)| {
                    k.table == *table
                        && k.key.as_slice() >= from
                        && to.is_none_or(|end| k.key.as_slice() < end)
                })
                .take(limit)
                .map(|(k, r)| (k.key.clone(), r.clone()))
                .collect();
            self.range_scans
                .borrow_mut()
                .push((from.to_vec(), limit, page.len()));
            page
        }

        fn seq(&self) -> u64 {
            1
        }
    }

    struct FormerMemberCore {
        owner: Id,
    }

    impl core_pack_api::rows::memory::MemoryCalls for FormerMemberCore {
        fn put_record(
            &self,
            _: &dyn View,
            _: &KindDecl,
            _: &core_pack_api::rows::memory::WriteContext,
            _: core_pack_api::rows::memory::NewRecord,
        ) -> Result<
            (
                core_pack_api::rows::memory::RecordId,
                core_pack_api::rows::store::Batch,
            ),
            Refusal,
        > {
            Err(Refusal::new(Name::new("test.no_record"), "unused"))
        }

        fn archive(
            &self,
            _: &dyn View,
            _: &core_pack_api::rows::memory::WriteContext,
            _: &RowKey,
        ) -> Result<core_pack_api::rows::store::Batch, Refusal> {
            Err(Refusal::new(Name::new("test.no_archive"), "unused"))
        }

        fn put_table_row(
            &self,
            _: &dyn View,
            _: &KindDecl,
            _: &core_pack_api::rows::memory::WriteContext,
            _: Draft,
            _: &[RowKey],
        ) -> Result<core_pack_api::rows::store::Batch, Refusal> {
            Err(Refusal::new(Name::new("test.no_put"), "unused"))
        }

        fn read_row(&self, view: &dyn View, key: &RowKey) -> Option<Row> {
            view.get(key)
        }

        fn read_rows(
            &self,
            _: &dyn View,
            _: &Name,
            _: &core_pack_api::rows::memory::Filter,
            _: usize,
        ) -> Vec<core_pack_api::rows::memory::Seen> {
            Vec::new()
        }

        fn plain_search(
            &self,
            _: &dyn View,
            _: &core_pack_api::rows::memory::Query,
        ) -> Vec<core_pack_api::rows::memory::Found> {
            Vec::new()
        }
    }

    impl CoreCalls for FormerMemberCore {
        fn call_verb(&self, verb: &Name, _input: &[u8]) -> InnerCall {
            if *verb == READ_ROSTER {
                // Report roster out of sight to also exercise `room_index::read`'s guard path.
                return InnerCall::Done(
                    postcard::to_allocvec(&None::<ScopeRoster>).expect("encode none roster"),
                );
            }
            InnerCall::Refused(Refusal::new(Name::new("test.no_verb"), "unused"))
        }

        fn call_port(
            &self,
            _: &core_pack_api::PortCall,
            _: &[u8],
            _: Option<&core_pack_api::BoundEnvelope>,
        ) -> core_pack_api::PortAnswer {
            core_pack_api::PortAnswer::Refused(Refusal::new(Name::new("test.no_port"), "unused"))
        }

        fn stage_blob(&self, _: &[u8]) -> Result<core_pack_api::rows::store::BlobHash, Refusal> {
            Err(Refusal::new(Name::new("test.no_blob"), "unused"))
        }

        fn read_blob(
            &self,
            _: &dyn View,
            _: &RowKey,
            _: &core_pack_api::rows::store::BlobHash,
            _: core_pack_api::rows::store::ByteRange,
        ) -> Result<Vec<u8>, Refusal> {
            Err(Refusal::new(Name::new("test.no_blob"), "unused"))
        }

        fn memory(&self) -> &dyn core_pack_api::rows::memory::MemoryCalls {
            self
        }

        fn owners(&self) -> Result<Vec<Id>, Refusal> {
            Ok(vec![self.owner])
        }

        fn setting_origin(&self, _: &Name) -> Result<core_pack_api::SettingOrigin, Refusal> {
            Err(Refusal::new(Name::new("test.no_origin"), "unused"))
        }

        fn fill_outcome(&self, _: &core_pack_api::PortCall) -> Option<core_pack_api::PortAnswer> {
            None
        }

        fn room_has_member(&self, _room: Id, _person: Id) -> bool {
            false
        }
    }

    let root = root_place();
    let narrower = child_rel(b"scan-narrower-thread");
    assert!(narrower.is_inside(&root) && !root.is_inside(&narrower));

    let room = id(b"scan-pagination-room");
    let session = id(b"scan-pagination-session");
    let owner = id(b"scan-pagination-owner");
    let former = id(b"scan-pagination-former");
    let stamp = Stamp {
        who: owner,
        when: Moment(1_000),
        basis: id(b"scan-basis"),
        machine: id(b"scan-machine"),
    };
    let settings: BTreeMap<Name, core_pack_api::decls::setting::Value> = declaration()
        .keys
        .into_iter()
        .map(|k| (k.name, k.default))
        .collect();
    let actor = Holder {
        kind: HolderKind::Person,
        id: former,
    };
    let cx = core_pack_api::ActContext {
        actor,
        for_whom: actor,
        place: root,
        settings,
        at: Moment(2_000),
        act: id(b"scan-act"),
        scope: ScopeValue::nothing(former, Moment(2_000)),
    };
    let talk = body();
    let core = FormerMemberCore { owner };

    let insert_turn = |rows: &mut BTreeMap<RowKey, Row>, turn_id: Id, place: Place, at: u64| {
        let turn = Turn {
            room,
            session,
            author: owner,
            at: Moment(at),
            follows: None,
            thread: None,
            answers: None,
            addressed_to: Vec::new(),
            once_for: None,
            regenerates: None,
            asks_again: None,
            started_session: None,
            end: End::Complete,
            mark: None,
        };
        let body = turn_body(&turn, "turn".into(), level::PRIVATE).expect("turn body");
        let draft = Draft::in_form(turn_row_key(room, turn_id), TABLE_TURN, place, &body)
            .expect("turn draft");
        let (k, r) = draft.stamped(&stamp);
        rows.insert(k, r);
    };

    // Test both 1 narrower turn before the visible turn (single-step pagination) and
    // 75 narrower turns before the visible turn (multi-page pagination past page cap).
    for narrower_count in [1usize, 75usize] {
        let mut turn_ids: Vec<Id> = (0..=narrower_count)
            .map(|i| {
                Id::of(
                    TEST,
                    &[
                        b"scan-turn",
                        &narrower_count.to_le_bytes(),
                        &i.to_le_bytes(),
                    ],
                )
            })
            .collect();
        turn_ids.sort_by_key(|tid| turn_row_key(room, *tid).key);
        let narrower_turns = &turn_ids[..narrower_count];
        let visible_turn = turn_ids[narrower_count];

        let mut rows = BTreeMap::new();
        let conv = ConversationBody {
            person: owner,
            at: Moment(1_000),
            level: level::PRIVATE,
            within: Some(Within::Room(room)),
            kept: Vec::new(),
        };
        let (ck, cr) = Draft::in_form(conversation_row_key(room), TABLE_CONVERSATION, root, &conv)
            .expect("conv draft")
            .stamped(&stamp);
        rows.insert(ck, cr);

        // Include room index markers so indexed sub-read paths (`room_index::read`) run too.
        let index_base = [conversation_row_key(room).key.as_slice(), b"/index"].concat();
        rows.insert(
            RowKey::new(kinds::ROOM_INDEX, index_base.clone()),
            Row::new(kinds::ROOM_INDEX, root, stamp, b"indexed".to_vec()),
        );
        rows.insert(
            RowKey::new(
                kinds::ROOM_INDEX,
                [index_base.as_slice(), b"/links"].concat(),
            ),
            Row::new(kinds::ROOM_INDEX, root, stamp, b"links".to_vec()),
        );

        for (idx, tid) in narrower_turns.iter().enumerate() {
            insert_turn(&mut rows, *tid, narrower, 1_000 + idx as u64);
        }
        insert_turn(&mut rows, visible_turn, root, 1_000 + narrower_count as u64);

        let view = UnfilteredScanView {
            rows: rows.clone(),
            act_place: root,
            range_scans: RefCell::new(Vec::new()),
        };
        let first_narrower = narrower_turns[0];

        // Positive control: `has_visible_turn_in_room` advances past the narrower-place turns
        // and finds `visible_turn` at `root`, keeping empty sub-reads / `talk.shape_refused`.
        view.range_scans.borrow_mut().clear();
        let thread_ans = talk
            .call(
                &verbs::READ_THREAD,
                &cx,
                &view,
                &frame_read(&ReadThreadArgs {
                    room,
                    thread: first_narrower,
                    after: None,
                    rows: None,
                })
                .encode(),
                &core,
            )
            .expect("READ_THREAD keeps empty when later turn at root exists");
        let thread_page: ThreadPage = decode(&thread_ans.output);
        assert!(thread_page.turns.is_empty());
        assert!(
            view.range_scans.borrow().len() >= 2,
            "expected multi-page scan_range advancing past narrower turns: {:?}",
            view.range_scans.borrow()
        );

        view.range_scans.borrow_mut().clear();
        let replies_ans = talk
            .call(
                &verbs::READ_REPLIES,
                &cx,
                &view,
                &frame_read(&ReadRepliesArgs {
                    room,
                    turn: first_narrower,
                    after: None,
                    rows: None,
                })
                .encode(),
                &core,
            )
            .expect("READ_REPLIES keeps empty when later turn at root exists");
        let replies_page: RepliesPage = decode(&replies_ans.output);
        assert!(replies_page.replies.is_empty());
        assert!(view.range_scans.borrow().len() >= 2);

        view.range_scans.borrow_mut().clear();
        let span_err = talk
            .call(
                &verbs::READ_SPAN,
                &cx,
                &view,
                &frame_read(&ReadSpanArgs {
                    room,
                    after: first_narrower,
                    through: first_narrower,
                    session: None,
                    include_forks: false,
                })
                .encode(),
                &core,
            )
            .expect_err("READ_SPAN with unseen narrower turns returns SHAPE_REFUSED");
        assert_eq!(span_err.word, words::SHAPE_REFUSED);
        assert!(view.range_scans.borrow().len() >= 2);

        view.range_scans.borrow_mut().clear();
        let models_ans = talk
            .call(
                &verbs::READ_TURN_MODELS,
                &cx,
                &view,
                &frame_read(&ReadTurnModelsArgs {
                    room,
                    thread: Some(first_narrower),
                    after: None,
                })
                .encode(),
                &core,
            )
            .expect("READ_TURN_MODELS keeps empty when later turn at root exists");
        let models_page: TurnModels = decode(&models_ans.output);
        assert!(models_page.turns.is_empty());
        assert!(view.range_scans.borrow().len() >= 2);

        // Negative control: remove the sole `root` turn so only narrower turns remain -> NOT_IN_ROOM.
        rows.remove(&turn_row_key(room, visible_turn));
        let narrow_only_view = UnfilteredScanView {
            rows,
            act_place: root,
            range_scans: RefCell::new(Vec::new()),
        };
        assert_eq!(
            talk.call(
                &verbs::READ_THREAD,
                &cx,
                &narrow_only_view,
                &frame_read(&ReadThreadArgs {
                    room,
                    thread: first_narrower,
                    after: None,
                    rows: None,
                })
                .encode(),
                &core,
            )
            .expect_err("narrow-only room must refuse READ_THREAD")
            .word,
            words::NOT_IN_ROOM
        );
        assert_eq!(
            talk.call(
                &verbs::READ_REPLIES,
                &cx,
                &narrow_only_view,
                &frame_read(&ReadRepliesArgs {
                    room,
                    turn: first_narrower,
                    after: None,
                    rows: None,
                })
                .encode(),
                &core,
            )
            .expect_err("narrow-only room must refuse READ_REPLIES")
            .word,
            words::NOT_IN_ROOM
        );
        assert_eq!(
            talk.call(
                &verbs::READ_SPAN,
                &cx,
                &narrow_only_view,
                &frame_read(&ReadSpanArgs {
                    room,
                    after: first_narrower,
                    through: first_narrower,
                    session: None,
                    include_forks: false,
                })
                .encode(),
                &core,
            )
            .expect_err("narrow-only room must refuse READ_SPAN")
            .word,
            words::NOT_IN_ROOM
        );
        assert_eq!(
            talk.call(
                &verbs::READ_TURN_MODELS,
                &cx,
                &narrow_only_view,
                &frame_read(&ReadTurnModelsArgs {
                    room,
                    thread: Some(first_narrower),
                    after: None,
                })
                .encode(),
                &core,
            )
            .expect_err("narrow-only room must refuse READ_TURN_MODELS")
            .word,
            words::NOT_IN_ROOM
        );
    }
}
