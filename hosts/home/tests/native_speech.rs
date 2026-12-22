#[path = "../src/native/speech.rs"]
mod speech;

use core_gate::core_body::part_a::scope::{ADD_TO_ROOM, History, MAKE_ROOM, Nothing, RoomAdd};
use core_gate::core_body::part_b::grant;
use core_gate::{CallAnswer, CallId, CallReq};
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::decls::grant::{Holder, Reach, powers};
use core_pack_api::decls::people::PersonId;
use core_pack_api::rows::scope::{Axis, Place};
use host_home as _;
use pack_talk::forms::{
    End, PartArgs, PostArgs, Posted, ReadRoomArgs, ReadTurnArgs, ReadTurnModelsArgs, RoomPage,
    TurnModels, TurnPlacing, TurnRead, TurnSeen,
};
use pack_talk::{body, declaration, verbs};
use proofs_host::{Build, Vault, decode, done, host_account, refused};
use speech::{Binding, Evidence, Talk, continue_turn};

fn frame(place: Place, args: &impl serde::Serialize) -> ActInput {
    ActInput {
        place: Some(place),
        args: postcard::to_allocvec(args).unwrap(),
        ..ActInput::default()
    }
}

fn page(room: Id) -> ReadRoomArgs {
    ReadRoomArgs {
        room,
        after: None,
        rows: None,
        order: None,
        limit: None,
    }
}

struct AsB {
    vault: Vault,
    b: PersonId,
    reads: usize,
    posts: Vec<(CallId, PostArgs)>,
}

impl Talk for AsB {
    fn read(&mut self, place: Place, args: ReadTurnArgs) -> Option<(TurnSeen, Option<Id>)> {
        self.reads += 1;
        let turn = self.vault.signed_in(self.b, verbs::READ_TURN, &args, place);
        let read: TurnRead = decode(&done(turn, &verbs::READ_TURN).0);
        let room = self
            .vault
            .signed_in(self.b, verbs::READ_ROOM, &page(args.room), place);
        let current: RoomPage = decode(&done(room, &verbs::READ_ROOM).0);
        Some((read.turn?, current.head))
    }

    fn post(&mut self, call: CallId, place: Place, args: PostArgs) -> Option<Posted> {
        let input = frame(place, &args).encode();
        self.posts.push((call, args));
        let host = self.vault.host();
        let challenge = host.challenge(call);
        let presented = host
            .gate()
            .vouch_for_sign_in(&challenge, self.b, host_account("B"))
            .unwrap();
        let answer = host.call(CallReq {
            call,
            verb: verbs::TURN_POST,
            input,
            presented,
            for_whom: None,
            place,
        });
        if let CallAnswer::Done { output, receipt } = answer {
            assert_eq!(receipt.actor, Holder::person(self.b));
            assert_eq!(receipt.call, call);
            assert!(receipt.made_with.is_none());
            return Some(decode(&output));
        }
        assert_eq!(refused(answer).word.as_str(), "grant.missing_power");
        None
    }
}

fn post(room: Id, head: Option<Id>, continues: Option<Id>, text: &str, end: End) -> PostArgs {
    PostArgs {
        placing: TurnPlacing {
            room,
            head,
            continues,
            thread: None,
            answers: None,
            addressed: vec![],
            once_for: None,
            regenerates: None,
            started_session: None,
        },
        parts: vec![PartArgs {
            text: text.into(),
            quote: None,
        }],
        end,
        level: None,
    }
}

fn setup() -> (AsB, Binding, Id) {
    let mut vault = Vault::open_hosted(Build::default().with_pack(declaration(), body()));
    vault.install(&declaration());
    vault.never_ask_for_reversible_work();
    let id = |name: &[u8]| Id::of(Purpose::new("native.speech"), &[name]);
    let home = Place::whole_world(id(b"home"));
    let place = Place {
        relationship: Axis::One(id(b"room")),
        ..home
    };
    let made = vault.owner_frame(MAKE_ROOM, frame(place, &Nothing), place);
    let room = decode(&done(made, &MAKE_ROOM).0);
    let b = vault.let_in_by_account("B", None);
    let who = Holder::person(b);
    vault.give(
        who,
        None,
        &[powers::READ, pack_talk::powers::READ],
        Reach::At(home),
    );
    vault.give(who, None, &[pack_talk::powers::POST], Reach::At(home));
    let add = RoomAdd {
        room,
        who: b.0,
        history: History::Full,
        role: None,
    };
    let added = vault.owner_frame(ADD_TO_ROOM, frame(place, &add), place);
    vault.done_or_confirmed(added, &ADD_TO_ROOM);

    let text = "turn started with the vault's recall: 0 lines\n\
                session: run-10\nasked: test\nsession: run-1";
    let open = post(room, None, None, text, End::Incomplete);
    let first = vault.call_signed_in(b, verbs::TURN_POST, frame(place, &open), place);
    let (bytes, receipt) = done(first, &verbs::TURN_POST);
    assert!(receipt.made_with.is_none());
    let turn = decode::<Posted>(&bytes).turn;
    let binding = Binding {
        writer: b.0,
        place,
        room,
        session: "run-10".into(),
        turn,
    };

    // An open turn with the same marker, but by another writer, is now the room head.
    let other = post(room, Some(turn), None, text, End::Incomplete);
    let second = vault.owner_frame(verbs::TURN_POST, frame(place, &other), place);
    let foreign = decode::<Posted>(&done(second, &verbs::TURN_POST).0).turn;
    (
        AsB {
            vault,
            b,
            reads: 0,
            posts: vec![],
        },
        binding,
        foreign,
    )
}

fn observe(vault: &mut Vault, binding: &Binding) -> RoomPage {
    vault.owner(verbs::READ_ROOM, &page(binding.room), binding.place)
}

fn models(vault: &mut Vault, binding: &Binding) -> TurnModels {
    let args = ReadTurnModelsArgs {
        room: binding.room,
        thread: None,
        after: None,
    };
    vault.owner(verbs::READ_TURN_MODELS, &args, binding.place)
}

fn proof(binding: &Binding) -> Evidence {
    Evidence {
        binding: binding.clone(),
        check_ok: true,
        hand_in_ok: true,
        check_ref: "check-17".into(),
        hand_in_ref: "receipt-45".into(),
    }
}

#[test]
fn native_speech() {
    let (mut seat, bound, head) = setup();
    let before = models(&mut seat.vault, &bound);
    assert_eq!(before.turns[0].turn, bound.turn);
    assert_eq!(before.turns[0].model, None);
    let say = CallId::of(&[b"say"]);
    let text = "  checking now\nsession: run-1";
    let midway = continue_turn(&mut seat, &bound, say, text, End::Incomplete, None).unwrap();
    let placing = |words: &str, end| post(bound.room, Some(head), Some(bound.turn), words, end);
    assert_eq!(seat.posts, [(say, placing(text, End::Incomplete))]);
    assert_eq!(seat.reads, 2);
    assert_eq!(midway.turn, bound.turn);
    assert!(!midway.head_moved);

    // The Owner reads independently, before B is allowed to close.
    let live = observe(&mut seat.vault, &bound);
    assert_eq!(live.turns.len(), 2);
    let turn = &live.turns[0];
    assert_eq!(turn.turn, bound.turn);
    assert_eq!(turn.end, End::Incomplete);
    assert_eq!(turn.messages.len(), 2);
    assert_eq!(turn.messages[1].text.as_deref(), Some(text));
    assert_eq!(turn.messages[1].message, midway.messages[0]);

    let end = CallId::of(&[b"end"]);
    let evidence = proof(&bound);
    let closed = continue_turn(
        &mut seat,
        &bound,
        end,
        "done",
        End::Complete,
        Some(&evidence),
    )
    .unwrap();
    let last = "done\ncheck: check-17\nhand-in: receipt-45";
    assert_eq!(seat.posts[1], (end, placing(last, End::Complete)));
    assert_eq!(seat.reads, 4);
    assert_eq!(closed.turn, bound.turn);
    assert!(!closed.head_moved);
    let after = observe(&mut seat.vault, &bound);
    assert_eq!(after.head, Some(head));
    assert_eq!(after.turns.len(), 2);
    assert_eq!(after.turns[1], live.turns[1]);
    let final_turn = &after.turns[0];
    assert_eq!(final_turn.turn, bound.turn);
    assert_eq!(final_turn.row.author, bound.writer);
    assert_eq!(final_turn.end, End::Complete);
    assert_eq!(final_turn.messages.len(), 3);
    assert_eq!(final_turn.messages[..2], turn.messages);
    assert_eq!(final_turn.messages[2].text.as_deref(), Some(last));
    assert_eq!(final_turn.messages[2].message, closed.messages[0]);
    assert_eq!(models(&mut seat.vault, &bound), before);
    let late = CallId::of(&[b"late"]);
    assert!(continue_turn(&mut seat, &bound, late, "late", End::Incomplete, None).is_none());
    assert_eq!(seat.posts.len(), 2);
}

#[test]
fn wrong_session_foreign_writer_and_unproved_ends_never_post() {
    let (mut seat, bound, foreign) = setup();
    let call = CallId::of(&[b"refused"]);
    let wrong = Binding {
        session: "run-1".into(),
        ..bound.clone()
    };
    let other = Binding {
        turn: foreign,
        ..bound.clone()
    };
    for binding in [&wrong, &other] {
        assert!(continue_turn(&mut seat, binding, call, "no", End::Incomplete, None).is_none());
    }
    for evidence in [
        None,
        Some(proof(&wrong)),
        Some(proof(&other)),
        Some(Evidence {
            check_ok: false,
            ..proof(&bound)
        }),
        Some(Evidence {
            hand_in_ok: false,
            ..proof(&bound)
        }),
        Some(Evidence {
            check_ref: " ".into(),
            ..proof(&bound)
        }),
        Some(Evidence {
            hand_in_ref: String::new(),
            ..proof(&bound)
        }),
    ] {
        let text = "done\ncheck: check-17\nhand-in: receipt-45";
        let result = continue_turn(
            &mut seat,
            &bound,
            call,
            text,
            End::Complete,
            evidence.as_ref(),
        );
        assert!(result.is_none());
    }
    assert!(seat.posts.is_empty());
}

#[test]
fn revoked_post_grant_does_not_fall_back_to_a_new_turn() {
    let (mut seat, bound, _) = setup();
    let before = observe(&mut seat.vault, &bound);
    let grants: grant::Shown = seat.vault.owner(grant::SHOW, &(), bound.place);
    let (post, _) = grants
        .grants
        .iter()
        .find(|(g, _)| {
            g.holder == Holder::person(seat.b) && g.powers.contains(&pack_talk::powers::POST)
        })
        .unwrap();
    let taken = seat
        .vault
        .owner_answer(grant::TAKE_BACK, &post.id, bound.place);
    seat.vault.done_or_confirmed(taken, &grant::TAKE_BACK);
    let call = CallId::of(&[b"revoked"]);
    assert!(continue_turn(&mut seat, &bound, call, "no", End::Incomplete, None).is_none());
    assert_eq!(seat.posts.len(), 1);
    assert_eq!(seat.posts[0].1.placing.continues, Some(bound.turn));
    assert_eq!(observe(&mut seat.vault, &bound), before);
}
