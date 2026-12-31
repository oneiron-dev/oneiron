//! The declaration and the pure parts of the spine.

use crate::declaration;
use crate::steps::{Half, page_size, step_key};
use core_pack_api::base::fingerprint::{Id, Purpose};

#[test]
fn a_page_is_never_above_its_most_nor_below_one() {
    assert_eq!(page_size(None, 32, 128), 32);
    assert_eq!(page_size(Some(500), 32, 128), 128);
    assert_eq!(page_size(Some(0), 32, 128), 1);
    // A stored 0 for the most reads as 1.
    assert_eq!(page_size(Some(10), 32, 0), 1);
}

use crate::body::run::{replied_from, retry_wait_ms};
use crate::{outside, verbs};
use core_pack_api::decls::grant::powers::READ;
use proptest::prelude::*;

fn model() -> String {
    "family/wire".to_owned()
}

proptest! {
    /// The wait before the next try is one of the key's waits, the last one again past its end (no count ends a
    /// try, LOOP-I5); an empty list waits nothing.
    #[test]
    fn a_retry_waits_one_of_the_keys_waits_and_the_last_again_past_its_end(waits in proptest::collection::vec(0u64..100_000, 0..6), k in 0usize..20) {
        let wait = retry_wait_ms(&waits, k);
        match waits.last() {
            None => prop_assert_eq!(wait, 0),
            Some(last) if k >= waits.len() => prop_assert_eq!(wait, *last),
            Some(_) => prop_assert_eq!(wait, waits[k]),
        }
    }

    /// The keys of one run sort by step, the opened part before the closed one, whatever the numbers.
    #[test]
    fn the_keys_sort_by_step_then_part(a in any::<u64>(), b in any::<u64>()) {
        let run = Id::of(Purpose::new("loop.test.run"), &[b"one"]);
        let (low, high) = (a.min(b), a.max(b));
        prop_assert!(step_key(&run, low, Half::Opened).key < step_key(&run, low, Half::Closed).key);
        if low < high {
            prop_assert!(step_key(&run, low, Half::Closed).key < step_key(&run, high, Half::Opened).key);
        }
    }
}

/// A reply cut before its end is not a whole program: it is kept as a refused step, with no program.
#[test]
fn a_reply_that_did_not_finish_cleanly_keeps_no_program() {
    let replied = replied_from(&["const answer = 1;"], false, model());
    assert!(replied.program.is_none());
    assert!(replied.heal.refusal.is_some());
}

/// Sentence 9's own-row half, on the declaration only: the Grant the pack asks for itself LISTS its own entries and
/// moments, the seat's model call (`model.bind` among them, which writes model-routing's fill rows inside the call),
/// the window reads, Code Mode, note creation/listing, the speech post, heal report and core read, and
/// no power that gives a Grant; the pack's own effects are `loop.*`.
#[test]
fn the_packs_own_grant_lists_only_its_entries_its_moments_the_model_call_the_windows_reads_the_heal_report_and_read()
 {
    let d = declaration();
    let allowed: Vec<_> = [
        verbs::SEAT_DESCRIBE,
        verbs::SEAT_RUN,
        verbs::SEAT_NOTE,
        verbs::MOMENT_WAKE,
        verbs::MOMENT_GENERATE,
        verbs::MOMENT_REPLY,
        verbs::MOMENT_REST,
        READ,
        outside::MODEL_HEAL_REPORT,
        outside::RECALL_ASK,
        outside::CODEMODE_VIEW,
        outside::CODEMODE_EXECUTE,
        outside::CODEMODE_RESUME,
        outside::NOTES_CREATE,
        outside::NOTES_LIST,
        outside::TALK_TURN_POST,
        outside::AGENTDEF_GET,
        outside::AGENTDEF_SEAT_OF,
        outside::FOLD_WINDOW,
        outside::BOARD_FRAME_PEEK,
        outside::TALK_READ_ROOM,
        outside::TALK_READ_TURN,
        outside::TALK_READ_SPAN,
        verbs::TRY,
        verbs::CARRY,
        core_pack_api::decls::grant::powers::WORK,
    ]
    .into_iter()
    .chain(outside::MODEL_CALL_POWERS)
    .collect();
    // One try at the door (`body::one_try`): its entry, the work of one carried call, and the power to enqueue it.
    for power in &d.grant_asked.powers {
        assert!(
            allowed.contains(power),
            "{power} is not a power the pack needs"
        );
        assert!(
            !power.as_str().starts_with("grant."),
            "{power} gives a Grant"
        );
    }
    // Every write of the pack's own writes only `loop.*` rows: its effects are its own.
    assert!(
        d.effects
            .iter()
            .all(|effect| effect.name.as_str().starts_with("loop.") && !effect.guarded)
    );
}

mod replay_rules {
    use crate::forms::StepEnd;
    use crate::replay::{CallMet, call_id, replayed, speech_id};

    use core_pack_api::base::fingerprint::{Id, Purpose};

    fn run(n: u8) -> Id {
        Id::of(Purpose::new("loop.test.run"), &[&[n]])
    }

    /// A repeat meets the same call ids; the first changed call cuts the step with the acts before it, and none after it counts.
    #[test]
    fn a_repeat_has_the_same_call_ids_and_a_changed_call_cuts_the_step() {
        let mine = call_id(&run(1), 2, 3);
        assert_eq!(mine, call_id(&run(1), 2, 3));
        assert!([call_id(&run(0), 2, 3), call_id(&run(1), 1, 3), call_id(&run(1), 2, 4), speech_id(&run(1), 2)].iter().all(|other| *other != mine));
        let met = [CallMet::Answered { act: run(1) }, CallMet::Refused { act: run(2) }, CallMet::RequestChanged, CallMet::Answered { act: run(3) }];
        let cut = replayed(&met);
        assert_eq!(cut.acts, [run(1), run(2)]);
        assert_eq!(cut.end, Some(StepEnd::Cut { settled: cut.acts.clone() }));
    }
}

/// MED (lib.rs:134, run.rs:271; the lead's rulings A1 and A2): the strict rule is for an unknown outcome only. An
/// outage or a sign-in the provider answered parks; a timeout that started no request (model-routing's own
/// sentences, its `walk.rs` and `attempt.rs`) ends the run landed; a timeout after a send, `model.not_confirmed` and
/// a word this build does not know stay not confirmed; a request the provider cannot take fails.
#[test]
fn only_an_unknown_outcome_is_not_confirmed() {
    use crate::body::run::{AfterRefusal, after_refusal};
    use core_pack_api::base::register::{Name, Refusal};
    let refused =
        |word: &'static str, why: &str| after_refusal(&Refusal::new(Name::new(word), why), true);
    for word in [
        "model.failure.server_error",
        "model.failure.empty",
        "model.failure.auth",
        "model.failure.seat_signed_out",
        "model.failure.rate_limited",
        "model.all_cooling",
    ] {
        assert_eq!(
            refused(word, "the provider answered"),
            AfterRefusal::Parks,
            "{word}"
        );
    }
    for why in [
        "the call's deadline had passed when it was bound: no request was started",
        "the call's deadline has passed: no request was started",
        "every offer of the role rests past the call's deadline",
    ] {
        assert_eq!(
            refused("model.failure.timeout", why),
            AfterRefusal::Lands,
            "{why}"
        );
    }
    // With no wrap there is no deadline to be past: such a timeout parks.
    assert_eq!(
        after_refusal(
            &Refusal::new(
                Name::new("model.failure.timeout"),
                "every offer of the role rests past the call's deadline"
            ),
            false
        ),
        AfterRefusal::Parks
    );
    assert_eq!(
        refused(
            "model.failure.timeout",
            "no offer of the role served; the last one failed (offer-wire: Failed(Timeout))"
        ),
        AfterRefusal::NotConfirmed
    );
    assert_eq!(
        refused(
            "model.not_confirmed",
            "this call was bound before and its binding is not at hand"
        ),
        AfterRefusal::NotConfirmed
    );
    assert_eq!(
        refused("model.a_word_of_a_later_build", ""),
        AfterRefusal::NotConfirmed
    );
    assert_eq!(
        refused("model.failure.invalid_request", ""),
        AfterRefusal::Fails
    );
    assert_eq!(refused("grant.missing_power", ""), AfterRefusal::Fails);
}

proptest::proptest! {
    /// LOW (body/steps.rs:34): a page bounds every text of a closed part: the reply, the program and the speech
    /// by the most bytes of a kept reply, the console by the most shown inline.
    #[test]
    fn a_page_cuts_the_reply_the_program_the_speech_and_the_console_to_their_bounds(text in "[a-z\u{e9}\u{1f600} ]{0,64}", most in 0usize..40) {
        use crate::body::steps::shown_closed;
        use crate::forms::{HealSeen, Replied, StepClosed, StepEnd};
        let heal = HealSeen { trimmed_transport_whitespace: false, stripped_code_fence: false, stripped_exec_wrapper: false, discarded_console_blocks: 0, refusal: None };
        let replied = Replied { model: "a-model".into(), reply: text.clone(), heal, program: Some(text.clone()), speech: Some(text.clone()) };
        let closed = shown_closed(StepClosed { replied: Some(replied), console: text.clone(), acts: Vec::new(), turn: None, end: StepEnd::NotCarried }, most, most / 2);
        let replied = closed.replied.expect("the reply stays");
        for shown in [replied.reply, replied.program.unwrap_or_default(), replied.speech.unwrap_or_default()] {
            proptest::prop_assert!(shown.len() <= most, "{} bytes past {most}", shown.len());
        }
        proptest::prop_assert!(closed.console.len() <= most / 2);
    }
}

/// CM-11: the prompt and the pack's file teach the same calls of the sandbox, and the prompt stays short.
#[test]
fn cm11_loop_wire_teaching_and_pack_md_name_help_and_short_ids() {
    use crate::body::run::WIRE_TEACHING;
    let pack = std::str::from_utf8(declaration::PACK_TEXT).unwrap();
    for text in [WIRE_TEACHING, pack] {
        for taught in [
            "finish(text)",
            "rest()",
            "await verb.name(args)",
            "await help()",
            "await help(\"branch\")",
            "await help(\"verb.name\")",
            "await help({ search: \"words\" })",
            "short model IDs",
        ] {
            assert!(text.contains(taught), "{taught} is not in: {text}");
        }
    }
    assert!(WIRE_TEACHING.len() <= 600, "{}", WIRE_TEACHING.len());
}

/// CM-11: what a try sends `codemode.execute` for the program its step kept reads as Code Mode's own input, and asks
/// for the model view of ids in the byte after the ordinary fields.
#[test]
fn cm11_loop_execute_wire_sets_model_ids_true() {
    use crate::body::run::closed_after;
    use crate::forms::{
        Cause, MessageClass, RunRef, SeatRun, StepEnd, StepPart, StepRow, WakeCarried,
    };
    use core_pack_api::base::register::Name;
    use core_pack_api::rows::memory::{
        RecordBody, RecordId, Source, TABLE_RECORD, Writer, WriterClass, record_key,
    };
    use core_pack_api::rows::scope::{Place, level};
    use core_pack_api::rows::store::Draft;
    use pack_code_mode::forms::ExecuteInput;
    use proofs_host::models::{BodyAlone, Rows, call_of_a_person, encode, id, stamp};

    const PROGRAM: &str = "finish('hi');";
    let home = Place::whole_world(id("home"));
    let cx = call_of_a_person(home, 1, Default::default());
    let agent = cx.actor.person_id().unwrap();
    let message = record_key(RecordId(id("message")));
    let imports = vec![Name::new("people.read")];
    let run = SeatRun {
        run: RunRef::OfAgent { agent, n: 1 },
        id: id("run"),
        agent,
        landed: 2,
        wakes: vec![WakeCarried {
            wake: id("wake"),
            cause: Cause {
                kind: TABLE_RECORD,
                row: message.clone(),
            },
            class: MessageClass::FollowUp,
            caused_by: agent,
        }],
        line: None,
        recipe: None,
        wrap_at: None,
        child: None,
        left: Some(encode(&imports)),
    };
    let words = RecordBody {
        text: "Use the vault.".into(),
        fields: Default::default(),
        writer: Writer {
            id: agent,
            class: WriterClass::Human,
        },
        source: Source::UserStated,
        level: level::PRIVATE,
        occurred: None,
    };
    let mut kept = closed_after(replied_from(&[PROGRAM], true, model()));
    kept.end = StepEnd::Waits {
        on: outside::CODEMODE_EXECUTE,
    };
    let step = StepRow {
        run: run.id,
        step: 0,
        part: StepPart::Closed(kept),
    };
    let key = step_key(&run.id, 0, Half::Closed);
    let mut rows = Rows::default();
    for draft in [
        Draft::of(message, TABLE_RECORD, home, &words),
        Draft::in_form(key, crate::kinds::STEP, home, &step).unwrap(),
    ] {
        let (key, row) = draft.stamped(&stamp("kept"));
        rows.0.insert(key, row);
    }
    let body = crate::body();
    let seat = BodyAlone::new(&body, cx, rows, []);
    // A body alone has no writer for the step that follows the call.
    seat.call(&verbs::SEAT_RUN, encode(&run)).unwrap_err();
    let calls = seat.verbs.borrow();
    let (_, sent) = calls
        .iter()
        .find(|(verb, _)| *verb == outside::CODEMODE_EXECUTE)
        .expect("the try runs the program");
    let read: ExecuteInput = pack_code_mode::forms::read(sent).expect("Code Mode's own input");
    assert_eq!((read.code.as_str(), read.imports), (PROGRAM, imports));
    assert!(read.model_ids);
    assert_eq!(sent.last(), Some(&1));
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &crate::declarations(),
        "0.7.0 2bd36c4583c43104aa3f1aa09535344ab367d8030ca45772c1ef04f5e1018843",
    );
}

#[rustfmt::skip]
#[path = "../../declaration_pin.rs"]
mod declaration_pin;

mod talk_cause_and_branch_rules {
    use crate::body::run::shown_text;
    use crate::body::talk::{
        conversation_of, message_row_key, read_cause_turn, resolve_branch, turn_row_key,
    };
    use crate::outside;
    use core_pack_api::base::fingerprint::{Id, Purpose};
    use core_pack_api::base::register::{Name, Refusal};
    use core_pack_api::rows::conversation::{
        MessageBody, SessionId, TABLE_MESSAGE, TABLE_TURN, TurnBody, TurnId,
    };
    use core_pack_api::rows::form::encode as encode_stored_form;
    use core_pack_api::rows::memory::{
        Filter, Found, MemoryCalls, NewRecord, Query, RecordId, Seen, WriteContext, Writer,
    };
    use core_pack_api::rows::scope::{Moment, Place};
    use core_pack_api::rows::store::{
        Batch, BlobHash, ByteRange, Draft, KindDecl, Row, RowKey, Stamp, View,
    };
    use core_pack_api::{ActInput, BoundEnvelope, CoreCalls, InnerCall, PortAnswer, PortCall};
    use forms_talk::{
        End as TalkEnd, Message as TalkMessage, MessageKept as TalkMessageKept,
        MessageSeen as TalkMessageSeen, ReadSpanArgs as TalkReadSpanArgs,
        ReadTurnArgs as TalkReadTurnArgs, SpanRead as TalkSpanRead, Turn as TalkTurn,
        TurnKept as TalkTurnKept, TurnRead as TalkTurnRead, TurnSeen as TalkTurnSeen,
    };
    use std::cell::RefCell;
    use std::collections::BTreeMap;

    fn tid(tag: &[u8]) -> Id {
        Id::of(Purpose::new("loop.talk.tests"), &[tag])
    }

    fn place_of(tag: &[u8]) -> Place {
        Place::whole_world(tid(tag))
    }

    #[derive(Default)]
    struct MockView {
        rows: BTreeMap<(Name, Vec<u8>), Row>,
    }

    impl MockView {
        fn put_in_form<T: serde::Serialize>(
            &mut self,
            key: RowKey,
            kind: Name,
            place: Place,
            value: &T,
        ) {
            let stamp = Stamp {
                who: tid(b"writer"),
                machine: tid(b"machine"),
                when: Moment(1),
                basis: tid(b"basis"),
            };
            let draft = Draft::in_form(key, kind, place, value).expect("form encodes");
            let (k, row) = draft.stamped(&stamp);
            self.rows.insert((k.table, k.key), row);
        }

        fn remove(&mut self, key: &RowKey) {
            self.rows.remove(&(key.table.clone(), key.key.clone()));
        }
    }

    impl View for MockView {
        fn get(&self, key: &RowKey) -> Option<Row> {
            self.rows
                .get(&(key.table.clone(), key.key.clone()))
                .cloned()
        }

        fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
            self.rows
                .iter()
                .filter(|((t, k), _)| t == table && k.starts_with(prefix))
                .map(|((_, k), r)| (k.clone(), r.clone()))
                .collect()
        }

        fn seq(&self) -> u64 {
            1
        }
    }

    struct DummyMemory;
    impl MemoryCalls for DummyMemory {
        fn put_record(
            &self,
            _: &dyn View,
            _: &KindDecl,
            _: &WriteContext,
            _: NewRecord,
        ) -> Result<(RecordId, Batch), Refusal> {
            unreachable!()
        }
        fn archive(&self, _: &dyn View, _: &WriteContext, _: &RowKey) -> Result<Batch, Refusal> {
            unreachable!()
        }
        fn put_table_row(
            &self,
            _: &dyn View,
            _: &KindDecl,
            _: &WriteContext,
            _: Draft,
            _: &[RowKey],
        ) -> Result<Batch, Refusal> {
            Ok(Batch::default())
        }
        fn writer(&self) -> Option<Writer> {
            None
        }
        fn read_row(&self, view: &dyn View, key: &RowKey) -> Option<Row> {
            view.get(key)
        }
        fn read_rows(&self, _: &dyn View, _: &Name, _: &Filter, _: usize) -> Vec<Seen> {
            Vec::new()
        }
        fn plain_search(&self, _: &dyn View, _: &Query) -> Vec<Found> {
            Vec::new()
        }
    }

    struct MockTalkCore {
        memory: DummyMemory,
        turns: BTreeMap<(Id, Id), TalkTurnSeen>,
        spans: BTreeMap<(Id, Id, Id, Option<Id>), Vec<TalkTurnSeen>>,
        turn_calls: RefCell<Vec<(Id, Id)>>,
        span_calls: RefCell<Vec<TalkReadSpanArgs>>,
    }

    impl MockTalkCore {
        fn new() -> Self {
            Self {
                memory: DummyMemory,
                turns: BTreeMap::new(),
                spans: BTreeMap::new(),
                turn_calls: RefCell::new(Vec::new()),
                span_calls: RefCell::new(Vec::new()),
            }
        }
    }

    impl CoreCalls for MockTalkCore {
        fn call_verb(&self, verb: &Name, input: &[u8]) -> InnerCall {
            let frame: ActInput = postcard::from_bytes(input).expect("ActInput decodes");
            assert!(
                frame.place.is_none(),
                "talk.read.* verbs are PlaceFrom::Call and must not set frame.place"
            );
            if verb == &outside::TALK_READ_TURN {
                let args: TalkReadTurnArgs =
                    postcard::from_bytes(&frame.args).expect("ReadTurnArgs decodes");
                self.turn_calls.borrow_mut().push((args.room, args.turn));
                let out = TalkTurnRead {
                    turn: self.turns.get(&(args.room, args.turn)).cloned(),
                    exchange: None,
                };
                return InnerCall::Done(postcard::to_allocvec(&out).expect("encodes"));
            }
            if verb == &outside::TALK_READ_SPAN {
                let args: TalkReadSpanArgs =
                    postcard::from_bytes(&frame.args).expect("ReadSpanArgs decodes");
                assert!(!args.include_forks, "span read must never include forks");
                self.span_calls.borrow_mut().push(args);
                let Some(turns) = self
                    .spans
                    .get(&(args.room, args.after, args.through, args.session))
                    .cloned()
                else {
                    return InnerCall::Refused(Refusal::new(
                        Name::new("talk.shape_refused"),
                        "no matching span",
                    ));
                };
                return InnerCall::Done(
                    postcard::to_allocvec(&TalkSpanRead { turns }).expect("encodes"),
                );
            }
            InnerCall::Refused(Refusal::new(
                Name::new("gate.no_such_verb"),
                format!("unexpected verb {verb}"),
            ))
        }

        fn call_port(&self, _: &PortCall, _: &[u8], _: Option<&BoundEnvelope>) -> PortAnswer {
            unreachable!()
        }

        fn stage_blob(&self, _: &[u8]) -> Result<BlobHash, Refusal> {
            unreachable!()
        }

        fn read_blob(
            &self,
            _: &dyn View,
            _: &RowKey,
            _: &BlobHash,
            _: ByteRange,
        ) -> Result<Vec<u8>, Refusal> {
            unreachable!()
        }

        fn memory(&self) -> &dyn MemoryCalls {
            &self.memory
        }

        fn fill_outcome(&self, _: &PortCall) -> Option<PortAnswer> {
            None
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn insert_turn(
        view: &mut MockView,
        core: &mut MockTalkCore,
        place: Place,
        room: Id,
        turn: Id,
        session: Id,
        follows: Option<Id>,
        thread: Option<Id>,
        end: TalkEnd,
        parts: &[(Id, &str)],
    ) -> TalkTurnSeen {
        let conv = conversation_of(room);
        let t_kept = TalkTurnKept {
            room,
            answers: None,
            addressed_to: Vec::new(),
            once_for: None,
            regenerates: None,
            asks_again: None,
            started_session: None,
            end,
            mark: None,
            thread_participants: Vec::new(),
        };
        let t_body = TurnBody {
            conversation: conv,
            session: SessionId(session),
            author: tid(b"author"),
            at: Moment(100),
            follows: follows.map(TurnId),
            thread: thread.map(TurnId),
            text: String::new(),
            level: 1,
            kept: encode_stored_form(&t_kept).expect("kept encodes"),
        };
        view.put_in_form(turn_row_key(room, turn), TABLE_TURN, place, &t_body);

        let mut messages = Vec::new();
        let mut parent = None;
        for (idx, (mid, text)) in parts.iter().enumerate() {
            let m_end = if idx + 1 == parts.len() {
                Some(end)
            } else {
                None
            };
            let m_kept = TalkMessageKept {
                parent,
                answers: None,
                quote: None,
                end: m_end,
                host_ended: false,
            };
            let m_body = MessageBody {
                conversation: conv,
                turn: TurnId(turn),
                order: idx as u32,
                text: (*text).to_owned(),
                level: 1,
                kept: encode_stored_form(&m_kept).expect("msg kept encodes"),
            };
            view.put_in_form(
                message_row_key(room, turn, *mid),
                TABLE_MESSAGE,
                place,
                &m_body,
            );
            messages.push(TalkMessageSeen {
                message: *mid,
                row: TalkMessage {
                    turn,
                    order: idx as u32,
                    parent,
                    answers: None,
                    quote: None,
                    end: m_end,
                },
                text: Some((*text).to_owned()),
                reactions: Vec::new(),
            });
            parent = Some(*mid);
        }

        let seen = TalkTurnSeen {
            turn,
            row: TalkTurn {
                room,
                session,
                author: tid(b"author"),
                at: Moment(100),
                follows,
                thread,
                answers: None,
                addressed_to: Vec::new(),
                once_for: None,
                regenerates: None,
                asks_again: None,
                started_session: None,
                end,
                mark: None,
            },
            messages,
            end,
            answered: None,
            reactions: Vec::new(),
        };
        core.turns.insert((room, turn), seen.clone());
        seen
    }

    #[test]
    fn turn_and_message_causes_resolve_full_multipart_turn_and_keep_all_source_keys() {
        let place = place_of(b"w");
        let room = tid(b"room");
        let session = tid(b"s1");
        let t0 = tid(b"t0");
        let m0 = tid(b"m0");
        let m1 = tid(b"m1");
        let m2 = tid(b"m2");

        let mut view = MockView::default();
        let mut core = MockTalkCore::new();
        insert_turn(
            &mut view,
            &mut core,
            place,
            room,
            t0,
            session,
            None,
            None,
            TalkEnd::Complete,
            &[(m0, "Alpha "), (m1, "Beta "), (m2, "Gamma")],
        );

        let t_key = turn_row_key(room, t0);
        let m0_key = message_row_key(room, t0, m0);
        let m1_key = message_row_key(room, t0, m1);
        let m2_key = message_row_key(room, t0, m2);

        // `memory.turn` cause -> full ordered text, all source keys, no IDs.
        assert_eq!(
            shown_text(&view, &core, &t_key).as_deref(),
            Some("Alpha Beta Gamma")
        );
        let validated =
            read_cause_turn(Some(place), &view, &core, &t_key).expect("turn cause validates");
        assert_eq!(validated.wake.text, "Alpha Beta Gamma");
        assert_eq!(
            validated.wake.source_keys(),
            vec![
                t_key.clone(),
                m0_key.clone(),
                m1_key.clone(),
                m2_key.clone()
            ]
        );
        assert_eq!(validated.predecessor, None);
        assert_eq!(validated.anchor, t0);

        // Single-turn branch resolves via `talk.read.turn` alone (zero `talk.read.span` calls).
        let branch = resolve_branch(Some(place), &view, &core, &validated, None)
            .expect("single-turn branch resolves");
        assert!(branch.predecessors.is_empty());
        assert!(core.span_calls.borrow().is_empty());

        // Kept `memory.message` cause (middle or last fragment) resolves the FULL containing turn,
        // NOT just that single fragment, and keeps all source keys.
        assert_eq!(
            shown_text(&view, &core, &m2_key).as_deref(),
            Some("Alpha Beta Gamma")
        );
        let from_mid =
            read_cause_turn(Some(place), &view, &core, &m1_key).expect("message cause validates");
        assert_eq!(from_mid.wake.text, "Alpha Beta Gamma");
        assert_eq!(from_mid.wake.turn_key, t_key);
        assert_eq!(
            from_mid.wake.source_keys(),
            vec![t_key, m0_key, m1_key, m2_key]
        );
    }

    #[test]
    fn talk_edit_b15_room_wake_uses_new_text_but_checks_the_posted_message() {
        use core_pack_api::rows::form::decode;
        use proofs_host::models::id;

        let (room, turn, message) = (id("room"), id("turn"), id("message"));
        let place = place_of(b"room");
        let mut view = MockView::default();
        let mut core = MockTalkCore::new();
        let mut seen = insert_turn(
            &mut view,
            &mut core,
            place,
            room,
            turn,
            id("session"),
            None,
            None,
            TalkEnd::Complete,
            &[(message, "posted")],
        );
        seen.messages[0].text = Some("edited".into());
        core.turns.insert((room, turn), seen.clone());
        let cause = turn_row_key(room, turn);
        let key = message_row_key(room, turn, message);
        let wake =
            |view: &MockView, core: &MockTalkCore| read_cause_turn(Some(place), view, core, &cause);
        let validated = wake(&view, &core).expect("edited turn").wake;
        assert_eq!(validated.text, "edited");
        assert_eq!(validated.message_keys, [key.clone()]);

        let posted: MessageBody = view.get(&key).unwrap().read_in_form().unwrap();
        let kept: TalkMessageKept = decode(&posted.kept).unwrap();
        // Change only what is stored so Talk's own order, parent and end still pass.
        for (order, parent, end) in [
            (1, None, kept.end),
            (0, Some(turn), kept.end),
            (0, None, None),
        ] {
            let mut body = posted.clone();
            body.order = order;
            let meta = TalkMessageKept {
                parent,
                end,
                ..kept.clone()
            };
            body.kept = encode_stored_form(&meta).unwrap();
            view.put_in_form(key.clone(), TABLE_MESSAGE, place, &body);
            assert!(wake(&view, &core).is_none());
        }
        view.put_in_form(key.clone(), TABLE_MESSAGE, place_of(b"other"), &posted);
        assert!(wake(&view, &core).is_none());
        view.remove(&key);
        assert!(wake(&view, &core).is_none());

        view.put_in_form(key, TABLE_MESSAGE, place, &posted);
        for text in [None, Some("  ")] {
            seen.messages[0].text = text.map(str::to_owned);
            core.turns.insert((room, turn), seen.clone());
            assert!(wake(&view, &core).is_none());
        }
    }

    #[test]
    fn missing_body_incomplete_order_gap_and_wrong_place_fail_closed() {
        let place = place_of(b"w");
        let other_place = place_of(b"other");
        let room = tid(b"room");
        let session = tid(b"s1");
        let t0 = tid(b"t0");
        let m0 = tid(b"m0");
        let m1 = tid(b"m1");
        let t_key = turn_row_key(room, t0);

        // 1. Known missing body (`text: None`) is NOT empty text.
        {
            let mut view = MockView::default();
            let mut core = MockTalkCore::new();
            let mut seen = insert_turn(
                &mut view,
                &mut core,
                place,
                room,
                t0,
                session,
                None,
                None,
                TalkEnd::Complete,
                &[(m0, "hello"), (m1, "world")],
            );
            seen.messages[1].text = None;
            core.turns.insert((room, t0), seen);
            assert!(read_cause_turn(Some(place), &view, &core, &t_key).is_none());
            assert!(shown_text(&view, &core, &t_key).is_none());
        }

        // 2. Incomplete turn fails closed.
        {
            let mut view = MockView::default();
            let mut core = MockTalkCore::new();
            insert_turn(
                &mut view,
                &mut core,
                place,
                room,
                t0,
                session,
                None,
                None,
                TalkEnd::Incomplete,
                &[(m0, "partial")],
            );
            assert!(read_cause_turn(Some(place), &view, &core, &t_key).is_none());
        }

        // 3. Missing message row from view / order gap fails closed.
        {
            let mut view = MockView::default();
            let mut core = MockTalkCore::new();
            insert_turn(
                &mut view,
                &mut core,
                place,
                room,
                t0,
                session,
                None,
                None,
                TalkEnd::Complete,
                &[(m0, "one"), (m1, "two")],
            );
            // Wrong place rejected.
            assert!(read_cause_turn(Some(other_place), &view, &core, &t_key).is_none());
            // Remove message 1 from view -> rejected.
            view.remove(&message_row_key(room, t0, m1));
            assert!(read_cause_turn(Some(place), &view, &core, &t_key).is_none());
        }

        // 4. Stripped visible `follows` fails closed (talk.read.turn cannot hide a shown parent).
        {
            let mut view = MockView::default();
            let mut core = MockTalkCore::new();
            let t_prev = tid(b"t_prev_vis");
            insert_turn(
                &mut view,
                &mut core,
                place,
                room,
                t_prev,
                session,
                None,
                None,
                TalkEnd::Complete,
                &[(tid(b"m_prev_vis"), "parent")],
            );
            let mut seen = insert_turn(
                &mut view,
                &mut core,
                place,
                room,
                t0,
                session,
                Some(t_prev),
                None,
                TalkEnd::Complete,
                &[(m0, "child")],
            );
            seen.row.follows = None;
            core.turns.insert((room, t0), seen);
            assert!(read_cause_turn(Some(place), &view, &core, &t_key).is_none());
        }
    }

    #[test]
    fn branch_resolution_uses_span_excludes_siblings_threads_other_sessions_and_incomplete() {
        let place = place_of(b"w");
        let room = tid(b"room");
        let s0 = tid(b"s0");
        let s1 = tid(b"s1");
        let t_old_sess = tid(b"t_old_sess");
        let t0 = tid(b"t0");
        let t_inc = tid(b"t_inc");
        let t1 = tid(b"t1");
        let t2 = tid(b"t2");
        let t_sib = tid(b"t_sib");
        let t_thread = tid(b"t_thread");

        let mut view = MockView::default();
        let mut core = MockTalkCore::new();

        // Prior session turn (must NOT enter s1 branch).
        insert_turn(
            &mut view,
            &mut core,
            place,
            room,
            t_old_sess,
            s0,
            None,
            None,
            TalkEnd::Complete,
            &[(tid(b"m_old"), "prior session")],
        );
        // s1 branch: t0 (Complete) -> t_inc (Incomplete) -> t1 (Complete) -> t2 (wake, Complete).
        insert_turn(
            &mut view,
            &mut core,
            place,
            room,
            t0,
            s1,
            Some(t_old_sess),
            None,
            TalkEnd::Complete,
            &[(tid(b"m_t0"), "first")],
        );
        let seen_inc = insert_turn(
            &mut view,
            &mut core,
            place,
            room,
            t_inc,
            s1,
            Some(t0),
            None,
            TalkEnd::Incomplete,
            &[(tid(b"m_inc"), "interrupted")],
        );
        let seen_t1 = insert_turn(
            &mut view,
            &mut core,
            place,
            room,
            t1,
            s1,
            Some(t_inc),
            None,
            TalkEnd::Complete,
            &[(tid(b"m_t1"), "second")],
        );
        let seen_t2 = insert_turn(
            &mut view,
            &mut core,
            place,
            room,
            t2,
            s1,
            Some(t1),
            None,
            TalkEnd::Complete,
            &[(tid(b"m_t2a"), "wake "), (tid(b"m_t2b"), "words")],
        );
        // Sibling fork and unrelated thread (must NOT appear).
        insert_turn(
            &mut view,
            &mut core,
            place,
            room,
            t_sib,
            s1,
            Some(t0),
            None,
            TalkEnd::Complete,
            &[(tid(b"m_sib"), "sibling branch")],
        );
        insert_turn(
            &mut view,
            &mut core,
            place,
            room,
            t_thread,
            s1,
            Some(t0),
            Some(t0),
            TalkEnd::Complete,
            &[(tid(b"m_th"), "unrelated thread")],
        );

        core.spans
            .insert((room, t0, t2, Some(s1)), vec![seen_inc, seen_t1, seen_t2]);

        let t2_key = turn_row_key(room, t2);
        let validated =
            read_cause_turn(Some(place), &view, &core, &t2_key).expect("wake validates");
        assert_eq!(validated.predecessor, Some(t1));
        assert_eq!(validated.anchor, t0);

        let branch = resolve_branch(Some(place), &view, &core, &validated, None)
            .expect("branch resolves via talk.read.span");
        assert_eq!(branch.anchor, t0);
        // Only earlier complete readable turns of s1 branch, oldest first: [t0, t1].
        let pred_ids: Vec<Id> = branch.predecessors.iter().map(|t| t.turn).collect();
        assert_eq!(pred_ids, vec![t0, t1]);
        assert_eq!(
            branch
                .predecessors
                .iter()
                .map(|t| t.text.as_str())
                .collect::<Vec<_>>(),
            vec!["first", "second"]
        );

        // Verify the wake was read via `talk.read.turn` ONCE, the exclusive anchor `t0` was read
        // separately once, and `talk.read.span` was called once from `t0` through `t2`.
        assert_eq!(*core.turn_calls.borrow(), vec![(room, t2), (room, t0)]);
        assert_eq!(
            *core.span_calls.borrow(),
            vec![TalkReadSpanArgs {
                room,
                after: t0,
                through: t2,
                session: Some(s1),
                include_forks: false,
            }]
        );

        // Caller-pasted anchor off the branch (sibling, unrelated thread, prior session) is refused.
        assert!(resolve_branch(Some(place), &view, &core, &validated, Some(t_sib)).is_none());
        assert!(resolve_branch(Some(place), &view, &core, &validated, Some(t_thread)).is_none());
        assert!(resolve_branch(Some(place), &view, &core, &validated, Some(t_old_sess)).is_none());
    }
}
