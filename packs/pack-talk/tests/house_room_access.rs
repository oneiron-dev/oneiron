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
