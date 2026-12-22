//! Exact-place isolation (vault home, project place, dedicated room place), Member Grant vs room
//! roster enforcement, Member preset scope (`keepsake.read`, not `keepsake.propose`), withheld
//! standing parent reads, the archive selector at each place, room history across an archive and
//! a restore, and Home hook pattern non-interference tests for `pack-keepsake`.

use core_gate::core_body::part_a::scope::{self, History, Nothing, RoomAdd};
use core_gate::types::CallAnswer;
use core_grant::Reach;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::Holder;
use core_pack_api::rows::scope::{Axis, Place};
use core_pack_api::{ActInput, Declaration, HookAt};
use pack_keepsake::forms::{
    DecisionArgs, ListReply, PlaceArgs, ReadReply, Reply, ReplyState, SummaryState, WhichArgs,
};
use pack_keepsake::{body, declaration, verbs, words};
use proofs_host::{Build, Vault, decode, done};
use serde::Serialize;

mod support;
use support::{decision, gguf_v3, proposal, require_yes};

fn test_id(label: &str) -> Id {
    Id::of(Purpose::new("keepsake.place_test"), &[label.as_bytes()])
}

fn world_id() -> Id {
    core_vault::log::log_place().world
}

fn home() -> Place {
    Place::whole_world(world_id())
}

fn room_place() -> Place {
    Place {
        relationship: Axis::One(test_id("dedicated-room")),
        ..home()
    }
}

fn refusal_of(answer: CallAnswer) -> Refusal {
    match answer {
        CallAnswer::Refused { refusal, .. } => refusal,
        other => panic!("expected refusal, got {other:?}"),
    }
}

fn scope_move(vault: &mut Vault, at: Place, verb: Name, args: &impl Serialize) -> CallAnswer {
    let input = ActInput {
        place: Some(at),
        args: postcard::to_allocvec(args).expect("scope args"),
        ..ActInput::default()
    };
    vault.owner_frame(verb, input, at)
}

fn open_vault() -> (Vault, Place, Place, Id) {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()));
    vault.install(&declaration());
    vault.never_ask_for_reversible_work();
    require_yes(&mut vault);

    let project = vault.start_project("Studio", world_id());
    let room_at = room_place();
    let made = scope_move(&mut vault, room_at, scope::MAKE_ROOM, &Nothing);
    let room_id: Id = decode(&done(made, &scope::MAKE_ROOM).0);
    (vault, project, room_at, room_id)
}

#[test]
fn exact_place_isolation_across_home_project_and_room_and_withheld_parent_reads() {
    let (mut vault, project, room_at, room_id) = open_vault();
    let owner = vault.owner_person().0;
    let alice = vault.let_in("Alice", Some(home()));
    let room_only = vault.let_in("RoomMember", Some(room_at));

    // Add room_only to the room roster too, while keeping their Grant strictly at `room_at`
    // (so `people.person` rows at `whole_world` are withheld from `room_only`).
    let added = scope_move(
        &mut vault,
        room_at,
        scope::ADD_TO_ROOM,
        &RoomAdd {
            room: room_id,
            who: room_only.person.0,
            history: History::Full,
            role: None,
        },
    );
    vault.done_or_confirmed(added, &scope::ADD_TO_ROOM);

    // Create two keepsakes at home (one kept, one draft), one at project, one at room.
    let home_kept_prop: Reply = vault.owner(
        verbs::PROPOSE,
        &proposal("Home Kept", vec![owner], gguf_v3(b"home-kept")),
        home(),
    );
    let _: Reply = vault.owner(
        verbs::YES,
        &DecisionArgs {
            id: home_kept_prop.id,
            words: " Here is my answer. ".into(),
        },
        home(),
    );
    let home_draft: Reply = vault.owner(
        verbs::PROPOSE,
        &proposal("Home Draft", vec![alice.person.0], gguf_v3(b"home-draft")),
        home(),
    );

    let proj_draft: Reply = vault.owner(
        verbs::PROPOSE,
        &proposal(
            "Project Draft",
            vec![alice.person.0],
            gguf_v3(b"proj-draft"),
        ),
        project,
    );

    let room_kept_prop: Reply = vault.owner(
        verbs::PROPOSE,
        &proposal("Room Kept", vec![owner], gguf_v3(b"room-kept")),
        room_at,
    );
    let _: Reply = vault.owner(
        verbs::YES,
        &DecisionArgs {
            id: room_kept_prop.id,
            words: " Here is my answer. ".into(),
        },
        room_at,
    );

    // `keepsake.list` at `home` returns ONLY `home`'s entries (sorted by id ascending),
    // never enumerating child `project` or `room_at` places.
    let home_list: ListReply = vault.owner(verbs::LIST, &PlaceArgs::default(), home());
    let mut expected_home_ids = vec![home_kept_prop.id, home_draft.id];
    expected_home_ids.sort();
    let got_home_ids: Vec<Id> = home_list.items.iter().map(|s| s.id).collect();
    assert_eq!(got_home_ids, expected_home_ids);
    assert!(home_list.items.iter().all(|s| s.place == home()));

    // `keepsake.list` at `project` sees ONLY `proj_draft`.
    let proj_list: ListReply = vault.owner(verbs::LIST, &PlaceArgs::default(), project);
    assert_eq!(proj_list.items.len(), 1);
    assert_eq!(proj_list.items[0].id, proj_draft.id);
    assert_eq!(proj_list.items[0].place, project);

    // `keepsake.list` at `room_at` sees ONLY `room_kept_prop`.
    let room_list: ListReply = vault.owner(verbs::LIST, &PlaceArgs::default(), room_at);
    assert_eq!(room_list.items.len(), 1);
    assert_eq!(room_list.items[0].id, room_kept_prop.id);
    assert_eq!(room_list.items[0].place, room_at);

    // Cross-place read / yes / no ALL fail `keepsake.unavailable`.
    assert_eq!(
        refusal_of(vault.owner_answer(verbs::READ, &WhichArgs { id: proj_draft.id }, home())).word,
        words::UNAVAILABLE
    );
    assert_eq!(
        refusal_of(vault.owner_answer(
            verbs::READ,
            &WhichArgs {
                id: room_kept_prop.id
            },
            home()
        ))
        .word,
        words::UNAVAILABLE
    );
    assert_eq!(
        refusal_of(vault.owner_answer(
            verbs::READ,
            &WhichArgs {
                id: home_kept_prop.id
            },
            project
        ))
        .word,
        words::UNAVAILABLE
    );
    assert_eq!(
        refusal_of(vault.call_as(
            &alice.key,
            verbs::YES,
            &DecisionArgs {
                id: proj_draft.id,
                words: " Here is my answer. ".into(),
            },
            home(),
        ))
        .word,
        words::UNAVAILABLE
    );
    assert_eq!(
        refusal_of(vault.call_as(&alice.key, verbs::NO, &decision(proj_draft.id, ""), room_at,))
            .word,
        words::UNAVAILABLE
    );

    // `room_only` holds Member Grant strictly at `room_at`: parent `people.person` row sits at
    // `whole_world` (withheld-but-standing, not gone), so `room_only` CAN list and read at `room_at`.
    let member_room_list: ListReply = decode(
        &done(
            vault.call_as(&room_only.key, verbs::LIST, &PlaceArgs::default(), room_at),
            &verbs::LIST,
        )
        .0,
    );
    assert_eq!(member_room_list.items.len(), 1);
    assert_eq!(member_room_list.items[0].id, room_kept_prop.id);
    assert_eq!(member_room_list.items[0].state, SummaryState::Kept);

    let member_room_read: ReadReply = decode(
        &done(
            vault.call_as(
                &room_only.key,
                verbs::READ,
                &WhichArgs {
                    id: room_kept_prop.id,
                },
                room_at,
            ),
            &verbs::READ,
        )
        .0,
    );
    assert_eq!(member_room_read.summary.id, room_kept_prop.id);
    assert_eq!(member_room_read.summary.parents, [owner]);
    assert_eq!(member_room_read.summary.parent_count, 1);
    assert_eq!(member_room_read.keeper, Some(owner));
    assert_eq!(member_room_read.words, " Here is my answer. ");

    // Narrower Grant refused outside its place: `room_only` cannot read or list at `home` or `project`.
    for outside_place in [home(), project] {
        let r = refusal_of(vault.call_as(
            &room_only.key,
            verbs::LIST,
            &PlaceArgs::default(),
            outside_place,
        ));
        assert_ne!(r.word, words::INVALID);
    }
}

#[test]
fn room_history_limits_even_a_source_free_kept_model() {
    let (mut vault, _, room, room_id) = open_vault();
    let owner = vault.owner_person().0;
    let draft: Reply = vault.owner(
        verbs::PROPOSE,
        &proposal("Earlier", vec![owner], gguf_v3(b"earlier file")),
        room,
    );
    let kept: Reply = vault.owner(verbs::YES, &decision(draft.id, "earlier yes"), room);
    let which = WhichArgs { id: kept.id };
    // Grant the verb alone. A Member grant also gives independent, full read sight.
    let late = vault.let_in("Juniper", None);
    vault.give(
        Holder::person(late.person),
        None,
        &[verbs::READ],
        Reach::At(room),
    );
    let added = scope_move(
        &mut vault,
        room,
        scope::ADD_TO_ROOM,
        &RoomAdd {
            room: room_id,
            who: late.person.0,
            history: History::FromNow,
            role: None,
        },
    );
    vault.done_or_confirmed(added, &scope::ADD_TO_ROOM);
    let next: Reply = vault.owner(
        verbs::PROPOSE,
        &proposal("Later", vec![owner], gguf_v3(b"later file")),
        room,
    );
    let _: Reply = vault.owner(verbs::YES, &decision(next.id, "later yes"), room);
    let listed: ListReply = decode(
        &done(
            vault.call_as(&late.key, verbs::LIST, &PlaceArgs::default(), room),
            &verbs::LIST,
        )
        .0,
    );
    assert_eq!(listed.items.len(), 1);
    assert_eq!(listed.items[0].id, next.id);
    let read: ReadReply = decode(
        &done(
            vault.call_as(&late.key, verbs::READ, &WhichArgs { id: next.id }, room),
            &verbs::READ,
        )
        .0,
    );
    assert_eq!(read.summary, listed.items[0]);
    assert_eq!(read.words, "later yes");
    for verb in [verbs::READ, verbs::PARENT_COPY] {
        assert_eq!(
            refusal_of(vault.call_as(&late.key, verb, &which, room)).word,
            words::UNAVAILABLE
        );
    }
    let earlier: ReadReply = vault.owner(verbs::READ, &which, room);
    assert_eq!(earlier.words, "earlier yes");
}

#[test]
fn the_archive_selector_stays_at_its_place_and_member_may_read_it_but_not_archive() {
    let (mut vault, project, room, _) = open_vault();
    let owner = vault.owner_person().0;
    let places = [home(), project, room];
    // At each place: a model to archive, one to leave active, and a draft.
    let made = places.map(|place| {
        ["archived", "active", "draft"].map(|name| {
            let file = gguf_v3(name.as_bytes());
            let args = proposal(name, vec![owner], file);
            let draft: Reply = vault.owner(verbs::PROPOSE, &args, place);
            if name != "draft" {
                let kept: Reply = vault.owner(verbs::YES, &decision(draft.id, ""), place);
                assert_eq!(kept.state, ReplyState::Kept);
            }
            draft.id
        })
    });
    for (place, [archived, ..]) in places.into_iter().zip(made) {
        let which = WhichArgs { id: archived };
        for elsewhere in places.into_iter().filter(|other| *other != place) {
            for verb in [verbs::ARCHIVE, verbs::RESTORE, verbs::DELETE] {
                let refusal = refusal_of(vault.owner_answer(verb, &which, elsewhere));
                assert_eq!(refusal.word, words::UNAVAILABLE);
            }
        }
        let echoed: WhichArgs = vault.owner(verbs::ARCHIVE, &which, place);
        assert_eq!(echoed, which);
    }
    let labels = ["Bryony", "Sorrel", "Tansy"];
    for ((place, label), [archived, active, draft]) in places.into_iter().zip(labels).zip(made) {
        let member = vault.let_in(label, Some(place));
        let mut current = vec![active, draft];
        current.sort();
        for (selector, ids) in [(false, current), (true, vec![archived])] {
            let args = PlaceArgs { archived: selector };
            let list: ListReply = vault.owner(verbs::LIST, &args, place);
            assert!(list.items.iter().all(|item| item.place == place));
            let listed: Vec<Id> = list.items.iter().map(|item| item.id).collect();
            assert_eq!(listed, ids);
            let answer = vault.call_as(&member.key, verbs::LIST, &args, place);
            let seen: ListReply = decode(&done(answer, &verbs::LIST).0);
            let seen: Vec<Id> = seen.items.iter().map(|item| item.id).collect();
            // A draft needs all its people standing, and each of them does.
            assert_eq!(seen, ids);
        }
        for (verb, id) in [
            (verbs::ARCHIVE, active),
            (verbs::RESTORE, archived),
            (verbs::DELETE, active),
        ] {
            let answer = vault.call_as(&member.key, verb, &WhichArgs { id }, place);
            assert_eq!(refusal_of(answer).word, Name::new("grant.missing_power"));
        }
        for (id, bit) in [(archived, true), (active, false), (draft, false)] {
            let read: ReadReply = vault.owner(verbs::READ, &WhichArgs { id }, place);
            assert_eq!(read.archived, bit);
        }
    }
}

#[test]
fn an_archive_and_a_restore_show_an_earlier_model_to_nobody_new() {
    let (mut vault, _, room, room_id) = open_vault();
    let owner = vault.owner_person().0;
    let keep = |vault: &mut Vault, name: &str| {
        let args = proposal(name, vec![owner], gguf_v3(name.as_bytes()));
        let draft: Reply = vault.owner(verbs::PROPOSE, &args, room);
        let kept: Reply = vault.owner(verbs::YES, &decision(draft.id, ""), room);
        assert_eq!(kept.state, ReplyState::Kept);
        WhichArgs { id: kept.id }
    };
    let earlier = keep(&mut vault, "Earlier");
    let powers = [
        verbs::READ,
        verbs::COPY,
        verbs::ARCHIVE,
        verbs::RESTORE,
        verbs::DELETE,
    ];
    // Both hold every power. One has the whole history of the room, one has it from now on.
    let [all, late] =
        [("Rowan", History::Full), ("Juniper", History::FromNow)].map(|(label, history)| {
            let who = vault.let_in(label, None);
            vault.give(Holder::person(who.person), None, &powers, Reach::At(room));
            let add = RoomAdd {
                room: room_id,
                who: who.person.0,
                history,
                role: None,
            };
            let added = scope_move(&mut vault, room, scope::ADD_TO_ROOM, &add);
            vault.done_or_confirmed(added, &scope::ADD_TO_ROOM);
            who
        });
    let later = keep(&mut vault, "Later");
    for verb in [verbs::ARCHIVE, verbs::RESTORE] {
        let archived = verb == verbs::ARCHIVE;
        for which in [&earlier, &later] {
            let answer = vault.call_as(&all.key, verb.clone(), which, room);
            done(answer, &verb);
        }
        for (who, seen) in [(&all, vec![&earlier, &later]), (&late, vec![&later])] {
            let args = PlaceArgs { archived };
            let answer = vault.call_as(&who.key, verbs::LIST, &args, room);
            let list: ListReply = decode(&done(answer, &verbs::LIST).0);
            let mut ids: Vec<Id> = seen.iter().map(|which| which.id).collect();
            ids.sort();
            let listed: Vec<Id> = list.items.iter().map(|item| item.id).collect();
            assert_eq!(listed, ids);
        }
        // The new time of the root opens nothing: not its record, its file or its state.
        for verb in [verbs::READ, verbs::COPY, verbs::ARCHIVE, verbs::RESTORE] {
            let answer = vault.call_as(&late.key, verb, &earlier, room);
            assert_eq!(refusal_of(answer).word, words::UNAVAILABLE);
        }
    }
    // The Gate asks the Owner before a member's delete. His yes does not open the model either.
    let held = vault.call_as(&late.key, verbs::DELETE, &earlier, room);
    assert!(matches!(held, CallAnswer::Held { .. }), "{held:?}");
    vault.confirm_every_open_ask();
    for (who, which) in [(&all, &earlier), (&all, &later), (&late, &later)] {
        let answer = vault.call_as(&who.key, verbs::COPY, which, room);
        done(answer, &verbs::COPY);
    }
}

#[test]
fn roster_without_grant_refused_and_member_preset_grants_read_not_propose() {
    let (mut vault, _project, room_at, room_id) = open_vault();
    let owner = vault.owner_person().0;

    // 1. Person on room roster ONLY (NO Grant at all).
    let roster_only = vault.let_in("RosterOnly", None);
    let added = scope_move(
        &mut vault,
        room_at,
        scope::ADD_TO_ROOM,
        &RoomAdd {
            room: room_id,
            who: roster_only.person.0,
            history: History::Full,
            role: None,
        },
    );
    vault.done_or_confirmed(added, &scope::ADD_TO_ROOM);

    let room_draft: Reply = vault.owner(
        verbs::PROPOSE,
        &proposal(
            "Room Draft",
            vec![roster_only.person.0],
            gguf_v3(b"roster-check"),
        ),
        room_at,
    );

    // Every keepsake verb is refused by the Gate without a Grant covering `room_at`.
    assert!(matches!(
        vault.call_as(
            &roster_only.key,
            verbs::LIST,
            &PlaceArgs::default(),
            room_at
        ),
        CallAnswer::Refused { .. }
    ));
    assert!(matches!(
        vault.call_as(
            &roster_only.key,
            verbs::READ,
            &WhichArgs { id: room_draft.id },
            room_at
        ),
        CallAnswer::Refused { .. }
    ));
    assert!(matches!(
        vault.call_as(
            &roster_only.key,
            verbs::YES,
            &DecisionArgs {
                id: room_draft.id,
                words: " Here is my answer. ".into(),
            },
            room_at
        ),
        CallAnswer::Refused { .. }
    ));
    assert!(matches!(
        vault.call_as(
            &roster_only.key,
            verbs::NO,
            &decision(room_draft.id, ""),
            room_at
        ),
        CallAnswer::Refused { .. }
    ));

    // 2. Member Grant includes `keepsake.read` (list, read, yes, no), NOT `keepsake.propose`.
    let member = vault.let_in("Member", Some(home()));
    let home_draft: Reply = vault.owner(
        verbs::PROPOSE,
        &proposal(
            "Member Draft",
            vec![member.person.0],
            gguf_v3(b"member-preset"),
        ),
        home(),
    );

    // Member CAN list, read, yes, no via the Member preset (`keepsake.read`).
    let listed: ListReply = decode(
        &done(
            vault.call_as(&member.key, verbs::LIST, &PlaceArgs::default(), home()),
            &verbs::LIST,
        )
        .0,
    );
    assert_eq!(listed.items.len(), 1);

    let read: ReadReply = decode(
        &done(
            vault.call_as(
                &member.key,
                verbs::READ,
                &WhichArgs { id: home_draft.id },
                home(),
            ),
            &verbs::READ,
        )
        .0,
    );
    assert_eq!(read.summary.id, home_draft.id);

    // Member CANNOT call `keepsake.propose` without an explicit `keepsake.propose` Grant.
    assert!(matches!(
        vault.call_as(
            &member.key,
            verbs::PROPOSE,
            &proposal("Blocked", vec![owner], gguf_v3(b"blocked-propose")),
            home(),
        ),
        CallAnswer::Refused { .. }
    ));

    // Member CAN vote `keepsake.no` (covered by `keepsake.read`) on their own draft.
    let ended: Reply = decode(
        &done(
            vault.call_as(&member.key, verbs::NO, &decision(home_draft.id, ""), home()),
            &verbs::NO,
        )
        .0,
    );
    assert_eq!(ended.state, ReplyState::Ended);

    // Once granted `keepsake.propose` explicitly, Member CAN propose.
    vault.give(
        Holder::person(member.person),
        None,
        &[verbs::PROPOSE],
        Reach::At(home()),
    );
    let proposed: Reply = decode(
        &done(
            vault.call_as(
                &member.key,
                verbs::PROPOSE,
                &proposal(
                    "Allowed",
                    vec![member.person.0],
                    gguf_v3(b"allowed-propose"),
                ),
                home(),
            ),
            &verbs::PROPOSE,
        )
        .0,
    );
    assert_eq!(proposed.state, ReplyState::Proposed);
}

#[test]
fn no_home_linked_hook_matches_any_keepsake_verb() {
    let probe_verbs = [
        verbs::LIST,
        verbs::READ,
        verbs::PROPOSE,
        verbs::YES,
        verbs::NO,
        verbs::ARCHIVE,
        verbs::RESTORE,
        verbs::DELETE,
        Name::new("keepsake.talk"),
    ];
    let declarations: Vec<Declaration> = vec![
        core_gate::tables::core_decl().expect("core declaration"),
        declaration(),
        pack_notes::declaration(),
        pack_recall_ranking::declaration(),
        pack_claim_extraction::declaration(),
        pack_budget_presets::declaration(),
    ];

    for decl in &declarations {
        assert!(!decl.hears.contains(&pack_keepsake::kinds::KEPT));
        for hook in &decl.hooks {
            let selector = match &hook.at {
                HookAt::Before(verb_selector) | HookAt::After(verb_selector) => verb_selector,
                HookAt::Host { .. } => continue,
            };
            for pattern in &selector.verbs {
                for verb in &probe_verbs {
                    assert!(
                        !pattern.matches(verb),
                        "hook {} in pack {} matched keepsake verb {} via {:?}",
                        hook.name,
                        decl.name,
                        verb,
                        pattern
                    );
                }
            }
        }
    }
}
