//! Resident seat instructions (`agentdef.seat_of` -> `agentdef.get`), `room.claim` opener grammar,
//! wake-only Talk lineage preservation, `loop.moment.{wake,generate,reply,rest}` hook sequence,
//! and `fold.window` -> `WindowPartName::Epoch` / `StepOpened.fold_epoch`.

use crate::laboratory::*;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::rows::conversation::{
    ConversationBody, ConversationId, MessageBody, MessageId, PORT_CONVERSATION_KEEPER,
    SessionBody, SessionId, TABLE_CONVERSATION, TABLE_MESSAGE, TABLE_SESSION, TABLE_TURN, TurnBody,
    TurnId, conversation_key, message_key, session_key, turn_key,
};
use core_pack_api::rows::form::encode as encode_stored_form;
use core_pack_api::rows::scope::{Moment, level};
use core_pack_api::rows::store::{Batch, Draft, Expected, RowKey, View};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
    HookAt, HookDecl, HookOutcome, HookPoint, OutcomeKind, Pin, Undo, VerbDecl, VerbPattern,
    VerbSelector, Version,
};
use forms_talk::{
    End as TalkEnd, Message as TalkMessage, MessageKept as TalkMessageKept,
    MessageSeen as TalkMessageSeen, ReadSpanArgs as TalkReadSpanArgs,
    ReadTurnArgs as TalkReadTurnArgs, SpanRead as TalkSpanRead, Turn as TalkTurn,
    TurnKept as TalkTurnKept, TurnRead as TalkTurnRead, TurnSeen as TalkTurnSeen,
};
use pack_agent_definitions::forms::{BindArgs, Definition, MadeSeen, SaveArgs, Saved};
use pack_agent_loop::forms::{
    Cause, MessageClass, MomentAt, Part, Role, RunRef, SeatEnd, SeatRun, StepPart, WakeCarried,
    WindowPart, WindowPartName, fold,
};
use pack_agent_loop::steps::{Half, step_key};
use pack_agent_loop::{outside, verbs};
use pack_model_routing::forms::{PaidBy, Part as RoutingPart};
use proofs_host::{Build, decode};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

const RESIDENT_INSTRUCTIONS: &str = "Answer concisely from verified vault facts only.";
const EARLIER_SENTINEL: &str = "EARLIER_PREDECESSOR_MUST_NOT_LEAK";
const WAKE_SENTINEL: &str = "WAKING_TURN_EXACT_WORDS";
const TALK_SEED: Name = Name::new("talk.test_seed");

fn talk_conversation(room: Id) -> ConversationId {
    ConversationId(Id::of(
        Purpose::new("talk.conversation"),
        &[room.to_stored().as_slice()],
    ))
}

struct TalkSeedData {
    room: Id,
    session: Id,
    author: Id,
    earlier_turn: Id,
    earlier_msg: Id,
    wake_turn: Id,
    wake_msg: Id,
}

struct TalkStandIn {
    decl: Declaration,
    data: TalkSeedData,
    turns: BTreeMap<(Id, Id), TalkTurnSeen>,
    span_turns: Vec<TalkTurnSeen>,
}

impl TalkStandIn {
    fn new(data: TalkSeedData) -> Self {
        let effect = Name::new("talk.test_rows");
        let mut decl = Declaration::new(Name::new("talk"), Version::new(0, 1, 0));
        decl.body = BodyForm::Compiled;
        decl.ports_filled = vec![PORT_CONVERSATION_KEEPER];
        decl.effects = vec![EffectDecl {
            name: effect.clone(),
            guarded: false,
        }];
        decl.verbs = vec![
            VerbDecl::write(
                TALK_SEED,
                Name::new("talk.form.seed_in"),
                Name::new("talk.form.seed_out"),
                REVERSIBLE_WORK,
                Undo::Unstated,
                std::slice::from_ref(&effect),
            ),
            VerbDecl::read(
                outside::TALK_READ_ROOM,
                Name::new("talk.form.read_room_args"),
                Name::new("talk.form.room_page"),
            ),
            VerbDecl::read(
                outside::TALK_READ_TURN,
                Name::new("talk.form.read_turn_args"),
                Name::new("talk.form.turn_read"),
            ),
            VerbDecl::read(
                outside::TALK_READ_SPAN,
                Name::new("talk.form.read_span_args"),
                Name::new("talk.form.span_read"),
            ),
            VerbDecl::write(
                outside::TALK_TURN_POST,
                Name::new("talk.form.post_args"),
                Name::new("talk.form.posted"),
                REVERSIBLE_WORK,
                Undo::Unstated,
                &[effect],
            ),
        ];

        let make_seen = |turn: Id, msg: Id, follows: Option<Id>, text: &str| TalkTurnSeen {
            turn,
            row: TalkTurn {
                room: data.room,
                session: data.session,
                author: data.author,
                at: Moment(10),
                follows,
                thread: None,
                answers: None,
                addressed_to: Vec::new(),
                once_for: None,
                regenerates: None,
                asks_again: None,
                started_session: None,
                end: TalkEnd::Complete,
                mark: None,
            },
            messages: vec![TalkMessageSeen {
                message: msg,
                row: TalkMessage {
                    turn,
                    order: 0,
                    parent: None,
                    answers: None,
                    quote: None,
                    end: Some(TalkEnd::Complete),
                },
                text: Some(text.to_owned()),
                reactions: Vec::new(),
            }],
            end: TalkEnd::Complete,
            answered: None,
            reactions: Vec::new(),
        };

        let earlier_seen = make_seen(data.earlier_turn, data.earlier_msg, None, EARLIER_SENTINEL);
        let wake_seen = make_seen(
            data.wake_turn,
            data.wake_msg,
            Some(data.earlier_turn),
            WAKE_SENTINEL,
        );
        let mut turns = BTreeMap::new();
        turns.insert((data.room, data.earlier_turn), earlier_seen);
        turns.insert((data.room, data.wake_turn), wake_seen.clone());

        Self {
            decl,
            data,
            turns,
            span_turns: vec![wake_seen],
        }
    }
}

impl CompiledBody for TalkStandIn {
    fn pin(&self) -> Pin {
        self.decl.pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        _: &dyn View,
        input: &[u8],
        _: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let args = decode::<ActInput>(input).args;
        if *name == TALK_SEED {
            let conv = talk_conversation(self.data.room);
            let conv_key = conversation_key(conv);
            let conv_body = ConversationBody {
                person: self.data.author,
                at: Moment(1),
                level: level::PRIVATE,
                within: None,
                kept: Vec::new(),
            };
            let sess_key = session_key(conv, SessionId(self.data.session));
            let sess_body = SessionBody {
                conversation: conv,
                at: Moment(1),
                anchor: None,
                seated: None,
                level: level::PRIVATE,
                kept: Vec::new(),
            };
            let mut batch = Batch::new()
                .expect(conv_key.clone(), Expected::Absent)
                .put(Draft::in_form(conv_key, TABLE_CONVERSATION, cx.place, &conv_body).unwrap())
                .expect(sess_key.clone(), Expected::Absent)
                .put(Draft::in_form(sess_key, TABLE_SESSION, cx.place, &sess_body).unwrap());

            for (turn, msg, follows, text) in [
                (
                    self.data.earlier_turn,
                    self.data.earlier_msg,
                    None,
                    EARLIER_SENTINEL,
                ),
                (
                    self.data.wake_turn,
                    self.data.wake_msg,
                    Some(self.data.earlier_turn),
                    WAKE_SENTINEL,
                ),
            ] {
                let t_kept = TalkTurnKept {
                    room: self.data.room,
                    answers: None,
                    addressed_to: Vec::new(),
                    once_for: None,
                    regenerates: None,
                    asks_again: None,
                    started_session: None,
                    end: TalkEnd::Complete,
                    mark: None,
                    thread_participants: Vec::new(),
                };
                let t_body = TurnBody {
                    conversation: conv,
                    session: SessionId(self.data.session),
                    author: self.data.author,
                    at: Moment(10),
                    follows: follows.map(TurnId),
                    thread: None,
                    text: String::new(),
                    level: level::PRIVATE,
                    kept: encode_stored_form(&t_kept).unwrap(),
                };
                let t_key = turn_key(conv, TurnId(turn));
                let m_kept = TalkMessageKept {
                    parent: None,
                    answers: None,
                    quote: None,
                    end: Some(TalkEnd::Complete),
                    host_ended: false,
                };
                let m_body = MessageBody {
                    conversation: conv,
                    turn: TurnId(turn),
                    order: 0,
                    text: text.to_owned(),
                    level: level::PRIVATE,
                    kept: encode_stored_form(&m_kept).unwrap(),
                };
                let m_key = message_key(conv, TurnId(turn), MessageId(msg));
                batch = batch
                    .expect(t_key.clone(), Expected::Absent)
                    .put(Draft::in_form(t_key, TABLE_TURN, cx.place, &t_body).unwrap())
                    .expect(m_key.clone(), Expected::Absent)
                    .put(Draft::in_form(m_key, TABLE_MESSAGE, cx.place, &m_body).unwrap());
            }
            return Ok(Answer {
                batch,
                ..Answer::default()
            });
        }
        if *name == outside::TALK_READ_TURN {
            let asked: TalkReadTurnArgs = decode(&args);
            let read = TalkTurnRead {
                turn: self.turns.get(&(asked.room, asked.turn)).cloned(),
                exchange: None,
            };
            return Ok(Answer {
                output: bytes(&read),
                ..Answer::default()
            });
        }
        if *name == outside::TALK_READ_SPAN {
            let asked: TalkReadSpanArgs = decode(&args);
            assert_eq!(asked.room, self.data.room);
            assert_eq!(asked.after, self.data.earlier_turn);
            assert_eq!(asked.through, self.data.wake_turn);
            assert_eq!(asked.session, Some(self.data.session));
            let read = TalkSpanRead {
                turns: self.span_turns.clone(),
            };
            return Ok(Answer {
                output: bytes(&read),
                ..Answer::default()
            });
        }
        Err(Refusal::new(
            outside::NO_SUCH_VERB,
            format!("unexpected talk verb {name}"),
        ))
    }

    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

struct MomentObserver {
    decl: Declaration,
    seen: Arc<Mutex<Vec<(Name, MomentAt)>>>,
    block_on: Arc<Mutex<Option<Name>>>,
}

impl MomentObserver {
    fn new(
        seen: Arc<Mutex<Vec<(Name, MomentAt)>>>,
        block_on: Arc<Mutex<Option<Name>>>,
    ) -> (Declaration, Self) {
        let moments = [
            verbs::MOMENT_WAKE,
            verbs::MOMENT_GENERATE,
            verbs::MOMENT_REPLY,
            verbs::MOMENT_REST,
        ];
        let mut decl = Declaration::new(Name::new("observer"), Version::new(0, 1, 0));
        decl.body = BodyForm::Compiled;
        decl.grant_asked.powers = moments.iter().cloned().collect();
        decl.hooks = vec![HookDecl {
            name: Name::new("observer.moments"),
            at: HookAt::Before(VerbSelector {
                verbs: moments.into_iter().map(VerbPattern::Exact).collect(),
                keys: Vec::new(),
            }),
            actors: Vec::new(),
            priority: 10,
            outcomes: vec![OutcomeKind::Continue, OutcomeKind::Skip],
        }];
        (
            decl.clone(),
            Self {
                decl,
                seen,
                block_on,
            },
        )
    }
}

impl CompiledBody for MomentObserver {
    fn pin(&self) -> Pin {
        self.decl.pin()
    }

    fn call(
        &self,
        name: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &[u8],
        _: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        Err(Refusal::new(
            outside::NO_SUCH_VERB,
            format!("observer has no verb {name}"),
        ))
    }

    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        let input: ActInput = decode(&point.args);
        let at: MomentAt = decode(&input.args);
        self.seen.lock().unwrap().push((point.verb.clone(), at));
        if self.block_on.lock().unwrap().as_ref() == Some(&point.verb) {
            return Ok(vec![HookOutcome::Skip {
                reason: "blocked by moment hook".into(),
            }]);
        }
        Ok(vec![HookOutcome::Continue])
    }
}

struct FoldStandIn {
    decl: Declaration,
    epoch: fold::EpochRef,
    asked: Arc<Mutex<Vec<fold::WindowArgs>>>,
}

impl FoldStandIn {
    fn new(epoch: fold::EpochRef, asked: Arc<Mutex<Vec<fold::WindowArgs>>>) -> (Declaration, Self) {
        let mut decl = Declaration::new(Name::new("fold"), Version::new(0, 1, 0));
        decl.body = BodyForm::Compiled;
        decl.verbs = vec![VerbDecl::read(
            outside::FOLD_WINDOW,
            Name::new("fold.form.window_args"),
            Name::new("fold.form.window"),
        )];
        (decl.clone(), Self { decl, epoch, asked })
    }
}

impl CompiledBody for FoldStandIn {
    fn pin(&self) -> Pin {
        self.decl.pin()
    }

    fn call(
        &self,
        name: &Name,
        _: &ActContext,
        _: &dyn View,
        input: &[u8],
        _: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        assert_eq!(*name, outside::FOLD_WINDOW);
        let args: fold::WindowArgs = decode(&decode::<ActInput>(input).args);
        self.asked.lock().unwrap().push(args);
        let head = fold::WindowHead {
            mode: fold::Mode::Own,
            epoch: Some(self.epoch.clone()),
        };
        // Append trailing bytes to mirror `Window` / `WindowWithPlan` after the `WindowHead` prefix.
        let mut output = bytes(&head);
        output.extend_from_slice(&[0u8; 8]);
        Ok(Answer {
            output,
            ..Answer::default()
        })
    }

    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

#[test]
fn resident_window_loads_seat_instructions_and_uses_room_claim() {
    let room = id("talk-room");
    let session = id("talk-session");
    let author = id("talk-author");
    let earlier_turn = id("talk-earlier-turn");
    let earlier_msg = id("talk-earlier-msg");
    let wake_turn = id("talk-wake-turn");
    let wake_msg = id("talk-wake-msg");
    let talk = TalkStandIn::new(TalkSeedData {
        room,
        session,
        author,
        earlier_turn,
        earlier_msg,
        wake_turn,
        wake_msg,
    });
    let talk_decl = talk.decl.clone();
    let mut l = Loop::build(
        Build::default().with_pack(talk_decl, talk),
        Box::new(|_| replies("rest()")),
        PaidBy::Free,
        Definitions::Landed,
    );
    let _: () = l.v.owner(TALK_SEED, &(), home());

    let agent = l.v.let_in_agent("Cedar", Some(home())).person.0;
    let saved: Saved = l.v.owner(
        pack_agent_definitions::verbs::SAVE,
        &SaveArgs {
            definition: None,
            after: None,
            fields: Definition {
                name: "Cedar".into(),
                instructions: RESIDENT_INSTRUCTIONS.into(),
                seat: Some(pack_agent_loop::PACK),
                ..Definition::default()
            },
        },
        home(),
    );
    let bound: Vec<MadeSeen> = l.v.owner(
        pack_agent_definitions::verbs::BIND,
        &BindArgs {
            agent,
            definition: saved.made.definition,
            version: saved.made.version,
        },
        home(),
    );
    assert_eq!(bound.len(), 1);

    let conv = talk_conversation(room);
    let wake_turn_key = turn_key(conv, TurnId(wake_turn));
    let wake_msg_key = message_key(conv, TurnId(wake_turn), MessageId(wake_msg));
    let mut run = SeatRun {
        run: RunRef::OfAgent { agent, n: 1 },
        id: id("resident-talk-run"),
        agent,
        landed: 0,
        wakes: vec![WakeCarried {
            wake: id("talk-wake"),
            cause: Cause {
                kind: TABLE_TURN,
                row: wake_turn_key.clone(),
            },
            class: MessageClass::FollowUp,
            caused_by: author,
        }],
        line: None,
        recipe: None,
        wrap_at: None,
        child: None,
        left: None,
    };

    let win = l.window(&run);
    assert_eq!(win.messages[0].role, Role::System);
    let Part::Text { text: system, .. } = &win.messages[0].parts[0] else {
        panic!("system text");
    };
    let expected_lead = format!("The instructions of this agent:\n{RESIDENT_INSTRUCTIONS}\n\n");
    assert!(
        system.starts_with(&expected_lead),
        "system prompt must prepend resident instructions: {system}"
    );
    assert!(
        system.contains("room.claim"),
        "system prompt must include room.claim: {system}"
    );
    assert!(
        !system.contains("rooms.claim"),
        "system prompt must never include rooms.claim: {system}"
    );

    let expected_version = pack_agent_definitions::version_key(&saved.made);
    assert_eq!(
        win.parts[0],
        WindowPart {
            part: WindowPartName::Prefix,
            rows: vec![expected_version],
        }
    );
    assert_eq!(
        win.parts[1],
        WindowPart {
            part: WindowPartName::NewTurn,
            rows: vec![wake_turn_key.clone(), wake_msg_key.clone()],
        }
    );
    let Part::Text { text: task, .. } = &win.messages[1].parts[0] else {
        panic!("task text");
    };
    assert_eq!(task, &format!("Task:\n{WAKE_SENTINEL}"));
    for msg in &win.messages {
        for part in &msg.parts {
            if let Part::Text { text, .. } = part {
                assert!(
                    !text.contains(EARLIER_SENTINEL),
                    "Talk wake must not include predecessor text: {text}"
                );
            }
        }
    }

    l.drive(&mut run);
    let expected_sources = BTreeSet::from([wake_turn_key, wake_msg_key]);
    assert_eq!(
        l.lineage_written_from(&step_key(&run.id, 0, Half::Opened)),
        expected_sources,
        "Opened loop.step lineage must stay strictly on the waking turn"
    );
    assert_eq!(
        l.lineage_written_from(&step_key(&run.id, 0, Half::Closed)),
        expected_sources,
        "Closed loop.step lineage must stay strictly on the waking turn"
    );
    let sent = l.sent();
    assert_eq!(sent.len(), 1);
    let RoutingPart::Text {
        text: sent_system, ..
    } = &sent[0].messages[0].parts[0]
    else {
        panic!("sent system text");
    };
    assert_eq!(sent_system, system);
    for msg in &sent[0].messages {
        for part in &msg.parts {
            if let RoutingPart::Text { text, .. } = part {
                assert!(
                    !text.contains(EARLIER_SENTINEL),
                    "sent request must not leak predecessor text: {text}"
                );
            }
        }
    }
}

#[test]
fn loop_step_fires_moment_wake_generate_reply_rest_hooks_in_sequence() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let block_on = Arc::new(Mutex::new(None));
    let (obs_decl, obs_body) = MomentObserver::new(seen.clone(), block_on.clone());
    let mut l = Loop::build(
        Build::default().with_pack(obs_decl, obs_body),
        Box::new(|_| replies("rest()")),
        PaidBy::Free,
        Definitions::Landed,
    );
    let cause = l.message("moments-wake", "Complete this step and rest.");
    let agent = l.v.owner_person().0;
    let mut run = SeatRun {
        run: RunRef::OfAgent { agent, n: 1 },
        agent,
        ..woken_by(&cause)
    };
    assert_eq!(l.drive(&mut run), SeatEnd::Ended);
    assert_eq!(
        *seen.lock().unwrap(),
        vec![
            (
                verbs::MOMENT_WAKE,
                MomentAt {
                    run: run.id,
                    step: 0
                }
            ),
            (
                verbs::MOMENT_GENERATE,
                MomentAt {
                    run: run.id,
                    step: 0
                }
            ),
            (
                verbs::MOMENT_REPLY,
                MomentAt {
                    run: run.id,
                    step: 0
                }
            ),
            (
                verbs::MOMENT_REST,
                MomentAt {
                    run: run.id,
                    step: 0
                }
            ),
        ]
    );
    assert_eq!(l.sent().len(), 1);

    // An explicit Before-hook Skip refusal on a moment must propagate, never be swallowed.
    seen.lock().unwrap().clear();
    *block_on.lock().unwrap() = Some(verbs::MOMENT_GENERATE);
    let mut blocked_run = SeatRun {
        run: RunRef::OfAgent { agent, n: 2 },
        id: id("moments-run-blocked"),
        agent,
        ..woken_by(&cause)
    };
    assert_eq!(
        l.drive(&mut blocked_run),
        SeatEnd::Failed {
            word: Name::new("gate.skipped_by_hook"),
        }
    );
    assert_eq!(
        *seen.lock().unwrap(),
        vec![
            (
                verbs::MOMENT_WAKE,
                MomentAt {
                    run: blocked_run.id,
                    step: 0,
                },
            ),
            (
                verbs::MOMENT_GENERATE,
                MomentAt {
                    run: blocked_run.id,
                    step: 0,
                },
            ),
        ]
    );
    assert_eq!(
        l.sent().len(),
        1,
        "blocked generate moment must stop before calling the model"
    );
}

#[test]
fn folded_run_window_populates_fold_epoch_from_fold_window() {
    let epoch_key = RowKey::by_id(Name::new("memory.entity"), id("standing-epoch-1"));
    let epoch_ref = fold::EpochRef {
        key: epoch_key.clone(),
        version: id("standing-epoch-v1"),
        number: 1,
        from: 0,
        through: 0,
    };
    let asked = Arc::new(Mutex::new(Vec::new()));
    let (fold_decl, fold_body) = FoldStandIn::new(epoch_ref, asked.clone());
    let mut l = Loop::build(
        Build::default().with_pack(fold_decl, fold_body),
        Box::new(|_| replies("rest()")),
        PaidBy::Free,
        Definitions::Landed,
    );
    let cause = l.message("folded-cause", "Continue from standing fold epoch.");
    let agent = l.v.owner_person().0;
    let mut run = SeatRun {
        run: RunRef::OfAgent { agent, n: 1 },
        id: id("folded-run"),
        agent,
        ..woken_by(&cause)
    };

    let win = l.window(&run);
    assert_eq!(win.parts[0].part, WindowPartName::Prefix);
    assert_eq!(
        win.parts[1],
        WindowPart {
            part: WindowPartName::Epoch,
            rows: vec![epoch_key.clone()],
        }
    );

    assert_eq!(l.drive(&mut run), SeatEnd::Ended);
    let opened = l
        .step_rows()
        .into_iter()
        .find_map(|row| match row.part {
            StepPart::Opened(opened) if row.step == 0 => Some(opened),
            _ => None,
        })
        .expect("opened step 0");
    assert_eq!(opened.fold_epoch, Some(epoch_key));

    let calls = asked.lock().unwrap();
    assert!(!calls.is_empty());
    assert!(calls.iter().all(|c| c.run == run.id && c.step == 0));
}
