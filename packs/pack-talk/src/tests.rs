//! The declaration, and the plan of a post as properties: the sentences of the pack's gate that wait for the
//! keeper of a conversation's rows (need G50) are held here on values, so the keeper's run joins rows to a plan
//! that is already proved.

use crate::forms::{Addressed, AskAgain, AskHow, End, OnceFor, OnceScope, PartArgs, QuoteArgs, TurnPlacing};
use crate::room_pages::{RoomCursor, rows_after};
use crate::turn_plan::{Ceilings, ExpectedRow, HandOver, HandedOver, Limits, PlanRefused, PostAsk, PostPlan, Quotable, RosterMember, Standing, StandingTurn, StreamRead, TailRead, ask_again, plan_hand_over, plan_head_move, plan_post, resolve_addressed};
use core_pack_api::rows::store::{Expected, RowKey};
use std::collections::BTreeMap;
use crate::{declaration, keys, kinds, receipts, verbs, words};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::scope::Moment;
use proptest::prelude::*;

const TEST: Purpose = Purpose::new("talk.plan_test");
const CEILINGS: Ceilings = Ceilings { addressed_max: 4_096, parts_max: 4_096 };
pub(crate) const LIMITS: Limits = Limits { split_at: 1_048_576, session_idle_after_ms: 1_200_000, ceilings: CEILINGS };
/// The number keys that are not set by default.
const NOT_SET: [core_pack_api::base::register::Name; 5] = [
    keys::STREAM_IDLE_AFTER,
    keys::TURN_ADDRESSED_MAX,
    keys::TURN_PARTS_MAX,
    keys::STREAM_PARTS_MAX,
    keys::READ_ROOM_PAGE_MAX,
];

pub(crate) fn id(n: u64) -> Id {
    Id::of(TEST, &[&n.to_be_bytes()])
}

/// The people of the tests' room: 1, 2 and 3, each with one handle.
pub(crate) fn room() -> Standing {
    let roster = (1..=3).map(|n| RosterMember { person: id(n), handles: vec![format!("person{n}")] }).collect();
    Standing { roster, ..Standing::default() }
}

pub(crate) fn placing(head: Option<Id>) -> TurnPlacing {
    TurnPlacing { room: id(100), thread: None, head, answers: None, addressed: Vec::new(), once_for: None, continues: None, regenerates: None, started_session: None }
}

pub(crate) fn ask(writer: u64, act: u64, at: u64, placing: TurnPlacing, text: &str) -> PostAsk {
    PostAsk { writer: id(writer), at: Moment(at), act: id(1_000 + act), placing, parts: vec![PartArgs { text: text.to_string(), quote: None }], end: End::Complete, asks_again: None, may_be_empty: false, mark: None, from_stream: None }
}

/// What stands after a plan is written: the test's stand-in for the commit, which the keeper's run makes real.
pub(crate) fn written(standing: &mut Standing, plan: &PostPlan) {
    let messages = plan.messages.iter().map(|message| message.id);
    match &plan.new_turn {
        Some(row) => standing.turns.push(StandingTurn { id: plan.turn, row: row.clone(), live: true, messages: messages.collect(), end: row.end, tail: None }),
        None => {
            let turn = standing.turns.iter_mut().find(|turn| turn.id == plan.turn).expect("a post that continues names a standing turn");
            turn.messages.extend(messages);
            turn.end = plan.messages.last().and_then(|message| message.row.end).unwrap_or(turn.end);
            // A written tail row has a new version: the stand-in makes one from the last message the act wrote.
            turn.tail = plan.tail.map(|tail| TailRead { last_order: tail.last_order, version: plan.messages.last().map_or(plan.turn, |message| message.id) });
        }
    }
    if plan.head_moved {
        standing.head_version = Some(plan.turn);
    }
    standing.head = plan.head;
    for message in &plan.messages {
        standing.quotable.insert(message.id, Quotable { turn: plan.turn, scalars: message.text.chars().count() as u32, private_thread: None });
    }
}

pub(crate) fn posted(standing: &mut Standing, ask: &PostAsk) -> PostPlan {
    let plan = plan_post(standing, ask, LIMITS).expect("the post passes");
    written(standing, &plan);
    plan
}

#[test]
fn it_declares_none_of_the_cores_four_kinds_and_every_key_is_normal_at_todays_value() {
    let d = declaration();
    let declared: Vec<_> = d.kinds.iter().map(|kind| kind.name.clone()).collect();
    assert_eq!(
        declared,
        [
            kinds::STREAM,
            kinds::STREAM_PART,
            kinds::HEAD,
            kinds::LINE,
            kinds::TURN_TAIL,
            kinds::TURN_ONCE,
            kinds::SESSION_CLOSED,
            kinds::ROOM_INDEX,
            kinds::ROOM_BY_PLACE,
            kinds::ROOM_ORIGIN,
            kinds::WAKE_MARK,
            kinds::WATCH_HIT,
            kinds::WAKE_SLOT,
            kinds::RELAY_BINDING,
            kinds::RELAY_EVIDENCE,
            kinds::CHOICE,
            kinds::CHOICE_WINNER,
            kinds::REACTION,
            kinds::TURN_FILE,
            kinds::TURN_VIEW,
            kinds::TURN_EDIT,
            kinds::TURN_EDIT_PURGE,
        ],
        "a kind is declared with the code that writes it"
    );
    assert!(declared.iter().all(|kind| !core_pack_api::rows::conversation::KEPT_TABLES.contains(kind)), "none of the core's four");
    assert!(d.ports_filled.contains(&core_pack_api::rows::conversation::PORT_CONVERSATION_KEEPER), "it fills the keeper's port");
    assert!(
        d.hears == [forms_artifacts::kinds::VERSION]
            && d.hooks.is_empty()
            && d.ports_offered.iter().map(|p| &p.name).collect::<Vec<_>>() == [&crate::ports::ROOM]
    );
    assert_eq!(
        d.keys
            .iter()
            .filter(|k| k.set_by == core_pack_api::decls::setting::SetBy::Risky)
            .map(|k| &k.name)
            .collect::<Vec<_>>(),
        [
            &keys::WAKE_CLOCK,
            &keys::LEAD_DEFAULTS,
            &keys::LEAD_PLACES,
            &keys::CARRY,
            &keys::WATCH_RULES,
            &keys::WAKE_PLACEMENT,
        ]
    );
    let int = |name| d.keys.iter().find(|key| key.name == name).map(|key| key.default.clone());
    use core_pack_api::decls::setting::{AbsentEnd, Value, Value::Int};
    assert_eq!(
        [
            keys::SESSION_IDLE_AFTER,
            keys::MESSAGE_SPLIT_AT,
            keys::THREAD_FRESH_FOR,
            keys::REPLY_STRIPS_PAGE_MAX,
            keys::READ_TURN_MODELS_MAX,
            keys::CHOICE_OPTIONS_MAX,
            keys::CHOICE_TEXT_BYTES_MAX,
        ]
        .map(int),
        [1200, 1_048_576, 604_800, 256, 256, 16, 4096].map(|n| Some(Int(n)))
    );
    // The idle end of a stream and the four ceilings are not set, and not set is the loosest: no limit.
    for name in NOT_SET {
        let key = d
            .keys
            .iter()
            .find(|key| key.name == name)
            .expect("declared");
        assert_eq!(key.default, Value::Absent, "{name}");
        assert_eq!(key.absent, Some(AbsentEnd::Loosest), "{name}");
    }
    // The lead kit's map names no budget: what it holds are paces, which refuse and cut nothing, and the MCP HTTP door's
    // two caps against a request that would fill the host (good defaults B16, 28 Dec 2026).
    let Some(Value::Map(groups)) = int(keys::LEAD_DEFAULTS) else {
        panic!("the lead kit's map");
    };
    let names: Vec<String> = groups
        .iter()
        .flat_map(|(group, fields)| match fields {
            Value::Map(fields) => fields
                .keys()
                .map(|name| format!("{group}.{name}"))
                .collect(),
            _ => vec![group.clone()],
        })
        .collect();
    assert_eq!(
        names,
        [
            "desk.blocks_min",
            "desk.blocks_wakes",
            "desk.gap_min",
            "desk.refresh_min",
            "desk.research_refresh_hours",
            "desk.stack_delay_min",
            "desk.stale_hours",
            "helpers.ageing_min",
            "helpers.default_min",
            "helpers.fable_settle_min",
            "helpers.intake_min",
            "mcp.http_body_bytes",
            "mcp.http_header_bytes",
            "mcp.poll_ms",
            "phone.panel_px",
            "phone.working_min",
        ]
    );
    assert_eq!(d.keys.len(), 20, "no key that no code reads");
    // The people of the room see what a post, a job's end, an origin link and EVERY verb that can hand a stream's text to the
    // room write (its begin, an append that flushes, its two ends, the idle firing); every other verb shows to its caller.
    let shown: Vec<_> = d.verbs.iter().filter(|verb| verb.shows_to == core_pack_api::ShownTo::Input { people: true, contacts: true }).map(|verb| verb.name.clone()).collect();
    assert_eq!(
        shown,
        [
            verbs::TURN_POST,
            verbs::TURN_JOB_END,
            verbs::STREAM_BEGIN,
            verbs::STREAM_APPEND,
            verbs::STREAM_FINISH,
            verbs::STREAM_CANCEL,
            verbs::STREAM_END_IDLE,
            verbs::ROOM_LINK_ORIGIN,
            verbs::RELAY_SAY,
            verbs::TURN_CHOICE,
            verbs::RELAY_PRESS,
        ]
    );
    assert_eq!(
        d.verbs
            .iter()
            .filter(|verb| verb.shows_to == core_pack_api::ShownTo::Caller)
            .count(),
        d.verbs.len() - 11
    );
    // Every write that names a room is judged at the place its frame names, the room's; the idle firing is fired
    // at its subject (the stream's row, at the room's place), and the reads are cut by Scope at the caller's place.
    let at_the_room: Vec<_> = d.verbs.iter().filter(|verb| verb.place == core_pack_api::PlaceFrom::Input).map(|verb| verb.name.clone()).collect();
    // A carrier's take and its carried answer are judged at the frame's place, the company's ONE place (rows
    // m3-carrier-reads-are-verbs-of-their-own, m3-carried-answer-on-one-ask).
    assert_eq!(at_the_room, d.verbs.iter().filter(|verb| verb.is_write() && verb.name != verbs::STREAM_END_IDLE && verb.name != verbs::WAKE_TAKE && verb.name != verbs::TURN_CARRY_ANSWER).map(|verb| verb.name.clone()).collect::<Vec<_>>());
    // The one job is the deadline of one stream; only `talk.head.move` names an undo, itself.
    assert!(d.jobs.len() == 1 && d.jobs[0].name == verbs::STREAM_END_IDLE);
    for verb in d.verbs.iter().filter(|verb| verb.is_write()) {
        assert_eq!(verb.holds_on_silence(), verb.name != verbs::HEAD_MOVE, "{}", verb.name);
    }
}

proptest! {
    // Sentence 1 of the gate, on the plan: two posts on the same head both stand, in time order, and the head
    // moved once (TALK-I1, TALK-I2).
    #[test]
    fn two_posts_on_the_same_head_both_stand_in_time_order_and_the_head_moves_once(first_at in 10u64..1_000, second_at in 10u64..1_000) {
        let mut standing = room();
        let root = posted(&mut standing, &ask(1, 0, 1, placing(None), "the first turn"));
        prop_assert!(root.head_moved && root.conversation_opens && root.session_opens && root.word == receipts::POSTED);
        let one = posted(&mut standing, &ask(1, 1, first_at, placing(Some(root.turn)), "one answer"));
        let two = posted(&mut standing, &ask(2, 2, second_at, placing(Some(root.turn)), "another answer"));
        prop_assert!(one.head_moved && !two.head_moved, "the head moves only from the head the writer read");
        // The move is a value of the plan: the batch expects the head the plan read. Two posts planned from ONE
        // reading of that head both carry it, the Store commits one, and the other is planned again as `two` is.
        // The expectation is the head ROW at the version read: the root's post found no head row, the next one the row the root's post wrote.
        prop_assert_eq!(&root.expects_rows, &vec![ExpectedRow::Head { room: id(100), version: None }]);
        prop_assert_eq!((&one.expects_rows, &two.expects_rows), (&vec![ExpectedRow::Head { room: id(100), version: Some(root.turn) }], &Vec::new()));
        prop_assert_eq!(one.expects_rows[0].in_the_store(id(100)), (crate::turn_plan::head_key(id(100)), Expected::Version(root.turn)));
        prop_assert_eq!((standing.head, one.main_child, two.main_child), (Some(one.turn), Some((root.turn, one.turn)), None));
        prop_assert_eq!(two.new_turn.as_ref().and_then(|turn| turn.follows), Some(root.turn), "a second child of the same parent: no text is copied");
        let mut by_time: Vec<_> = standing.turns.iter().map(|turn| RoomCursor { at: turn.row.at.0, turn: turn.id }).collect();
        by_time.sort();
        let shown = rows_after(&by_time, |cursor| *cursor, None, 256);
        prop_assert_eq!(shown.len(), 3, "a room is read by time and id: no branch hides");
        prop_assert!(shown.windows(2).all(|pair| pair[0] < pair[1]));
        prop_assert!(!one.session_opens && !two.session_opens && one.session == root.session);
    }

    // Sentence 2: with `once_for` in scope author a second answer by the same author is refused and names the
    // first; in scope all a second answer by another author is refused too (TALK-I5).
    #[test]
    fn once_for_refuses_a_second_answer_and_names_the_first(scope_all in any::<bool>(), second_author in 1u64..=2, second_all in any::<bool>()) {
        let mut standing = room();
        let asked = posted(&mut standing, &ask(3, 0, 1, placing(None), "a question"));
        let once = |all: bool| Some(OnceFor { turn: asked.turn, scope: if all { OnceScope::All } else { OnceScope::Author } });
        let answer = |writer, act, all| ask(writer, act, 5 + act, TurnPlacing { once_for: once(all), ..placing(Some(asked.turn)) }, "an answer");
        let first = posted(&mut standing, &answer(1, 1, scope_all));
        prop_assert_eq!(first.expects_no_answer.len(), if scope_all { 2 } else { 1 });
        let second = plan_post(&standing, &answer(second_author, 2, second_all), LIMITS);
        if second_author == 1 || (scope_all && second_all) {
            let refused = second.expect_err("the turn has its one answer");
            prop_assert_eq!(&refused, &PlanRefused::AlreadyAnswered { first: first.turn });
            prop_assert_eq!(refused.word(), words::ALREADY_ANSWERED);
            let (reason, named) = (refused.reason(), first.turn.to_hex());
            prop_assert_eq!(reason.rsplit(' ').next(), Some(named.as_str()), "the refusal names the first answer");
        } else {
            prop_assert!(second.is_ok(), "another author's own answer stands beside it");
        }
    }

    // A text over `talk.message.split_at` goes on in further messages of the same turn and is not refused.
    #[test]
    fn a_text_over_the_bound_is_split_over_the_messages_of_one_turn(text in "\\PC{1,120}", split_at in 1usize..48) {
        let mut standing = room();
        let quoted = posted(&mut standing, &ask(2, 0, 1, placing(None), "words to quote"));
        let quote = QuoteArgs { message: quoted.messages[0].id, start: 0, end: 5 };
        let post = PostAsk { parts: vec![PartArgs { text: text.clone(), quote: Some(quote) }], ..ask(1, 1, 2, placing(Some(quoted.turn)), "") };
        let plan = plan_post(&standing, &post, Limits { split_at, ..LIMITS }).expect("a long text is not refused");
        prop_assert_eq!(plan.messages.iter().map(|message| message.text.as_str()).collect::<String>(), text);
        for (order, message) in plan.messages.iter().enumerate() {
            prop_assert_eq!((message.row.turn, message.row.order as usize), (plan.turn, order));
            prop_assert_eq!(message.row.parent, order.checked_sub(1).map(|before| plan.messages[before].id));
            prop_assert_eq!(message.row.quote.is_some(), order == 0, "the quote sits on the first piece");
            prop_assert_eq!(message.row.end, (order + 1 == plan.messages.len()).then_some(End::Complete), "the end is on the last message");
            prop_assert!(message.text.len() <= split_at.max(4));
        }
    }

    // A session ends by its quiet or by a close; the next turn opens a new one. Nothing is refused.
    #[test]
    fn the_next_turn_after_the_quiet_or_after_a_close_opens_a_new_session(quiet in 0u64..3_000_000, closed in any::<bool>()) {
        let mut standing = room();
        let first = posted(&mut standing, &ask(1, 0, 1_000, placing(None), "before"));
        if closed {
            standing.closed_sessions.insert(first.session);
        }
        let next = posted(&mut standing, &ask(1, 1, 1_000 + quiet, placing(Some(first.turn)), "after"));
        prop_assert_eq!(next.session_opens, closed || quiet > LIMITS.session_idle_after_ms);
        prop_assert_eq!(next.session == first.session, !next.session_opens);
    }
}

// Sentence 4: a turn that `regenerates` another leaves the old turn standing; only its author makes it again.
#[test]
fn a_turn_that_regenerates_another_is_a_new_turn_and_the_old_one_stays() {
    let mut standing = room();
    let asked = posted(&mut standing, &ask(2, 0, 1, placing(None), "a question"));
    let old = posted(&mut standing, &ask(1, 1, 2, placing(Some(asked.turn)), "a first answer"));
    let before = standing.turns.clone();
    let again = |writer| ask(writer, 2, 3, TurnPlacing { regenerates: Some(old.turn), ..placing(Some(asked.turn)) }, "a second answer");
    assert_eq!(plan_post(&standing, &again(2), LIMITS).map_err(|refused| refused.word()), Err(words::LINK_REFUSED), "only its own author makes a turn again");
    let new = posted(&mut standing, &again(1));
    assert_eq!((new.word, new.new_turn.as_ref().and_then(|turn| turn.regenerates)), (receipts::REGENERATED, Some(old.turn)));
    assert_ne!(new.turn, old.turn);
    assert_eq!(&standing.turns[..2], &before[..], "TALK-I7: a retry never replaces; the old turn stays as it was");
    assert!(!new.head_moved && standing.head == Some(old.turn), "made again beside the old turn: this machine's main line stays until the head is moved");
    // The old rule of a retry: a sibling of the old turn at ITS parent, and the head is never moved by it.
    let under_the_old_turn = ask(1, 4, 5, TurnPlacing { regenerates: Some(old.turn), ..placing(Some(old.turn)) }, "a third answer");
    assert_eq!(plan_post(&standing, &under_the_old_turn, LIMITS).map_err(|refused| refused.word()), Err(words::LINK_REFUSED), "another parent than the old turn's is refused");
    standing.head = Some(asked.turn);
    let beside = plan_post(&standing, &ask(1, 5, 6, TurnPlacing { regenerates: Some(old.turn), ..placing(Some(asked.turn)) }, "a third answer"), LIMITS).expect("a sibling at the old turn's parent");
    assert!(!beside.head_moved && beside.head == Some(asked.turn), "also when the head IS that parent, a retry leaves it there");
    standing.head = Some(old.turn);
    let unknown = ask(1, 3, 4, TurnPlacing { regenerates: Some(id(77)), ..placing(Some(asked.turn)) }, "x");
    assert_eq!(plan_post(&standing, &unknown, LIMITS).map_err(|refused| refused.word()), Err(words::LINK_REFUSED));
}

// Sentence 3, its last clause: a post with `continues` adds messages to the same turn.
#[test]
fn a_post_that_continues_an_incomplete_turn_adds_messages_to_that_turn_and_writes_no_turn() {
    let mut standing = room();
    let cut_short = PostAsk { end: End::Incomplete, ..ask(1, 0, 1, placing(None), "the text saved before the stop") };
    let first = posted(&mut standing, &cut_short);
    assert_eq!((first.word, first.messages[0].row.end), (receipts::INCOMPLETE, Some(End::Incomplete)));
    let go_on = |writer, act| ask(writer, act, 9, TurnPlacing { continues: Some(first.turn), ..placing(Some(first.turn)) }, "and the rest of it");
    assert_eq!(plan_post(&standing, &go_on(2, 1), LIMITS).map_err(|refused| refused.word()), Err(words::LINK_REFUSED), "FIX 9771: a message joins a turn its own writer wrote");
    let more = posted(&mut standing, &go_on(1, 1));
    assert!(more.new_turn.is_none() && more.turn == first.turn && more.word == receipts::CONTINUED && !more.head_moved && !more.session_opens);
    assert_eq!((more.messages[0].row.order, more.messages[0].row.parent, more.messages[0].row.end), (1, Some(first.messages[0].id), Some(End::Complete)));
    assert_eq!((standing.turns.len(), standing.turns[0].messages.len(), standing.turns[0].end), (1, 2, End::Complete));
    assert_eq!(plan_post(&standing, &go_on(1, 2), LIMITS).map_err(|refused| refused.word()), Err(words::LINK_REFUSED), "a complete turn takes no further message");
}

// The next order of a continue is the tail's last order + 1 when a tail stands, never the count of the messages this
// act was shown (old conversation_dag/writes/messages.rs:250 checked every message of the turn): a message at a
// band this act cannot read sits in the tail, and the next message takes a fresh order.
#[test]
fn a_continue_takes_the_order_after_the_tails_last_though_a_message_in_the_tail_is_not_shown_to_this_act() {
    let mut standing = room();
    let first = posted(&mut standing, &PostAsk { end: End::Incomplete, ..ask(1, 0, 1, placing(None), "shown") });
    let turn = standing.turns.iter_mut().find(|turn| turn.id == first.turn).expect("the turn stands");
    turn.tail = Some(TailRead { last_order: 1, version: id(55) });
    let go_on = ask(1, 1, 9, TurnPlacing { continues: Some(first.turn), ..placing(Some(first.turn)) }, "more");
    let plan = plan_post(&standing, &go_on, LIMITS).expect("the post goes on");
    assert_eq!((plan.messages[0].row.order, plan.tail.map(|tail| tail.last_order)), (2, Some(2)), "a fresh order after the unseen message at order 1");
}

// The same rows give the same state: an id is made from the act, never from a count of what one machine holds.
// Two machines that both go on with one incomplete turn make two messages with two ids; neither replaces the other.
#[test]
fn two_machines_that_go_on_with_the_same_turn_make_two_messages_with_two_ids() {
    let mut standing = room();
    let first = posted(&mut standing, &PostAsk { end: End::Incomplete, ..ask(1, 0, 1, placing(None), "cut short") });
    let go_on = |act, text: &str| ask(1, act, 9, TurnPlacing { continues: Some(first.turn), ..placing(Some(first.turn)) }, text);
    let here = plan_post(&standing, &go_on(1, "the rest, written here"), LIMITS).expect("this machine goes on");
    let there = plan_post(&standing, &go_on(2, "the rest, written there"), LIMITS).expect("another machine read the same rows");
    assert_ne!(here.messages[0].id, there.messages[0].id);
    assert!(![here.messages[0].id, there.messages[0].id].contains(&first.messages[0].id));
    assert_eq!((here.messages[0].row.order, there.messages[0].row.order), (1, 1), "both read one message in the turn; readers order by place, then id");
    let again = plan_post(&standing, &go_on(1, "the rest, written here"), LIMITS).expect("the same act planned again");
    assert_eq!(again, here, "the same act on the same rows plans the same rows");
}

#[test]
fn a_count_the_caller_chose_meets_the_value_of_a_setting_and_the_refusal_names_the_key_that_lets_it_through() {
    use crate::turn_plan::check_ask;
    let ceilings = Ceilings { addressed_max: 3, parts_max: 2 };
    let many = TurnPlacing { addressed: vec![Addressed::Handle("someone".into()); 4], ..placing(None) };
    let part = PartArgs { text: "x".into(), quote: None };
    let refused = check_ask(&many, std::slice::from_ref(&part), false, ceilings).expect_err("over the ceiling");
    assert!(refused.word() == words::TOO_MANY && refused.reason().contains("talk.turn.addressed_max") && refused.reason().contains("at most 3"), "{}", refused.reason());
    let refused = check_ask(&placing(None), &vec![part.clone(); 3], false, ceilings).expect_err("over the ceiling");
    assert!(refused.word() == words::TOO_MANY && refused.reason().contains("talk.turn.parts_max") && refused.reason().contains("at most 2"), "{}", refused.reason());
    assert_eq!(check_ask(&TurnPlacing { addressed: vec![Addressed::Handle("someone".into()); 3], ..placing(None) }, &vec![part.clone(); 2], false, ceilings), Ok(()));
    // The same post passes once the Setting is raised: nothing else stood in its way.
    assert_eq!(check_ask(&many, &vec![part; 3], false, Ceilings { addressed_max: 4, parts_max: 3 }), Ok(()));
}

// A value that does not read as an Int is the key's declared default, never 0: `talk.stream.idle_after` read as 0
// would end every stream at the next tick.
#[test]
fn an_int_key_whose_value_does_not_read_falls_back_to_its_declared_default_and_never_to_zero() {
    use core_pack_api::decls::setting::Value;
    let d = declaration();
    let ints: Vec<_> = d.keys.iter().filter_map(|key| match key.default { Value::Int(n) => Some((key.name.clone(), n)), _ => None }).collect();
    assert_eq!(ints.len(), 8);
    for key in NOT_SET {
        let read =
            |value: Option<Value>| crate::declaration::int_in_force(&d.keys, value.as_ref(), &key);
        let none = [None, Some(Value::Absent)].map(read);
        assert_eq!(
            none,
            [Some(crate::declaration::NO_LIMIT); 2],
            "{key}: not set is no limit"
        );
        assert_eq!(
            read(Some(Value::Int(7))),
            Some(7),
            "{key}: a number that was set stands"
        );
    }
    for (key, default) in ints {
        assert_ne!(default, 0, "{key}");
        for unread in [None, Some(Value::Bool(true)), Some(Value::Text("thirty".into())), Some(Value::Int(-1))] {
            assert_eq!(crate::declaration::int_in_force(&d.keys, unread.as_ref(), &key), Some(default), "{key}");
        }
        assert_eq!([7, 0].map(|set| crate::declaration::int_in_force(&d.keys, Some(&Value::Int(set)), &key)), [Some(7), Some(0)], "a number that was set is read as it is, 0 too");
    }
    assert_eq!(crate::declaration::int_in_force(&d.keys, None, &core_pack_api::base::register::Name::new("talk.no_such_key")), None, "a key not declared has no number");
}

// A ceiling is `SmallerIsStricter`: a stored 0 and a stored negative number read as 1, never as the default (the
// loosest value); a value that is no Int reads as the default.
#[test]
fn a_ceiling_set_to_zero_or_below_reads_as_one_and_never_as_its_loosest_value() {
    use core_pack_api::decls::setting::{CompareRule, Value};
    let d = declaration();
    let ceilings: Vec<_> = d
        .keys
        .iter()
        .filter(|key| {
            key.rule == CompareRule::SmallerIsStricter && key.name != keys::STREAM_IDLE_AFTER
        })
        .map(|key| key.name.clone())
        .collect();
    assert_eq!(
        ceilings,
        [
            keys::REPLY_STRIPS_PAGE_MAX,
            keys::TURN_ADDRESSED_MAX,
            keys::TURN_PARTS_MAX,
            keys::TURN_FILE_BYTES_MAX,
            keys::CHOICE_OPTIONS_MAX,
            keys::CHOICE_TEXT_BYTES_MAX,
            keys::STREAM_PARTS_MAX,
            keys::READ_ROOM_PAGE_MAX,
        ]
    );
    for key in ceilings {
        let read = |value: Option<Value>| crate::declaration::ceiling_in_force(&d.keys, value.as_ref(), &key);
        assert_eq!([0, -1, i64::MIN].map(|set| read(Some(Value::Int(set)))), [Some(1); 3], "{key}");
        assert_eq!([1, 7].map(|set| read(Some(Value::Int(set)))), [Some(1), Some(7)], "{key}");
        assert_eq!(read(None), read(Some(Value::Bool(true))), "{key}");
        if key == keys::CHOICE_OPTIONS_MAX {
            assert_eq!(read(None), Some(16));
        } else {
            assert!(read(None).is_some_and(|default| default >= 256), "{key}");
        }
    }
    assert_eq!(crate::declaration::ceiling_in_force(&d.keys, Some(&Value::Int(3)), &core_pack_api::base::register::Name::new("talk.no_such_key")), None, "a key not declared has no count");
}

proptest! {
    // Two ends of one stream (two finishes, or a finish and the deadline's firing) that read the same row plan the
    // same expectation of that row's version, in every shape of post: the Store commits one of them, and the
    // text is posted once.
    #[test]
    fn every_plan_of_a_streams_end_expects_the_streams_row_at_the_version_that_end_read(version in any::<u64>(), finish_act in 1u64..50, idle_act in 50u64..100, goes_on in any::<bool>(), incomplete in any::<bool>()) {
        let mut standing = room();
        let first = posted(&mut standing, &PostAsk { end: End::Incomplete, ..ask(1, 0, 1, placing(None), "cut short") });
        let named = if goes_on { first.turn } else { crate::stream_text::turn_of_stream(id(500)) };
        let read = StreamRead { writer: id(1), stream: id(500), version: id(version), turn: named, by: HandOver::Finish };
        let placing_of = || if goes_on { TurnPlacing { continues: Some(first.turn), ..placing(Some(first.turn)) } } else { placing(Some(first.turn)) };
        let end_of = |act| PostAsk { from_stream: Some(read), end: if incomplete { End::Incomplete } else { End::Complete }, ..ask(1, act, 9, placing_of(), "the saved text") };
        let finish = plan_post(&standing, &end_of(finish_act), LIMITS).expect("the finish plans");
        let idle = plan_post(&standing, &end_of(idle_act), LIMITS).expect("the firing plans from the same reading");
        prop_assert!(finish.expects_rows.contains(&ExpectedRow::Stream(read)) && idle.expects_rows.contains(&ExpectedRow::Stream(read)));
        prop_assert_eq!((finish.turn, idle.turn), (named, named), "both ends name the stream's one turn, never a turn of their own act");
        let by_hand = plan_post(&standing, &ask(1, 200, 9, placing(Some(first.turn)), "typed"), LIMITS).expect("a post by hand");
        prop_assert_eq!(&by_hand.expects_rows, &vec![ExpectedRow::Head { room: id(100), version: Some(first.turn) }], "a post that ends no stream expects only the head it moves");
        prop_assert_eq!(ExpectedRow::Stream(read).in_the_store(id(100)), (crate::stream_text::stream_key(id(1), id(500)), Expected::Version(id(version))));
    }

    // Two posts that go on with one turn MEET in one row, the turn's tail: each puts it and expects it as it read
    // it (absent, or at a version). Of two plans made from one reading the Store's rule lets one land; the other is
    // answered stale and is planned again on what stands, at the next order. The same holds for two flushes of a
    // stream and for a flush and a post by hand.
    #[test]
    fn of_two_posts_that_go_on_with_one_turn_from_one_reading_the_stores_rule_lets_one_land(first_act in 1u64..50, second_act in 50u64..100, gone_on_before in any::<bool>()) {
        let mut standing = room();
        let first = posted(&mut standing, &PostAsk { end: End::Incomplete, ..ask(1, 0, 1, placing(None), "cut short") });
        let go_on = |act| PostAsk { end: End::Incomplete, ..ask(1, act, 9, TurnPlacing { continues: Some(first.turn), ..placing(Some(first.turn)) }, "more") };
        let mut store = Stored::default();
        if gone_on_before {
            let before = posted(&mut standing, &go_on(200));
            prop_assert!(store.lands(&before), "the first post that goes on finds no tail row and puts it");
        }
        let read = standing.turns[0].tail.map(|tail| tail.version);
        prop_assert_eq!(read.is_some(), gone_on_before);
        let here = plan_post(&standing, &go_on(first_act), LIMITS).expect("goes on");
        let there = plan_post(&standing, &go_on(second_act), LIMITS).expect("goes on from the same reading");
        prop_assert_eq!((&here.expects_rows, &there.expects_rows), (&vec![ExpectedRow::Tail { turn: first.turn, version: read }], &vec![ExpectedRow::Tail { turn: first.turn, version: read }]));
        prop_assert_eq!((here.tail.map(|tail| tail.last_order), here.messages[0].row.order), (there.tail.map(|tail| tail.last_order), there.messages[0].row.order), "both planned the same order");
        prop_assert!(store.lands(&here), "one lands");
        prop_assert!(!store.lands(&there), "and the Store answers the other stale: the tail row is no longer as it read it");
        written(&mut standing, &here);
        let again = plan_post(&standing, &go_on(second_act), LIMITS).expect("planned again on what stands");
        prop_assert_eq!(again.messages[0].row.order, here.messages[0].row.order + 1);
        prop_assert_eq!(again.tail.map(|tail| tail.last_order), Some(again.messages[0].row.order), "the tail holds the last order, a number");
        prop_assert!(store.lands(&again));
    }

    // A stream's saved text is posted by its END (`finish`, `cancel`: judged at the caller's place, which may be
    // wider than the room; the idle firing: the pack's own act, where no writer is judged) or by a FLUSH. On each
    // of these paths the plan reads the roster as a value and a writer who is no longer of the room posts nothing.
    #[test]
    fn a_streams_saved_text_is_posted_only_while_its_writer_is_of_the_room_on_every_path_that_hands_it_over(writer in 1u64..=5, by in 0usize..4, goes_on in any::<bool>(), version in any::<u64>(), too_many_addressed in any::<bool>()) {
        let by = [HandOver::Flush, HandOver::Finish, HandOver::Cancel, HandOver::IdleFiring][by];
        let mut standing = room();
        standing.roster.push(RosterMember { person: id(5), handles: Vec::new() });
        let first = posted(&mut standing, &PostAsk { end: End::Incomplete, ..ask(writer, 0, 1, placing(None), "the flushed start of the turn") });
        standing.roster.retain(|member| member.person != id(5) && member.person != id(4));
        let of_the_room = writer <= 3;
        let placing_of = || if goes_on { TurnPlacing { continues: Some(first.turn), ..placing(Some(first.turn)) } } else { placing(Some(first.turn)) };
        // A cancel, the idle firing and a flush end the turn incomplete; a finish ends it complete.
        let named = if goes_on { first.turn } else { crate::stream_text::turn_of_stream(id(500)) };
        let handed_over = PostAsk { from_stream: Some(StreamRead { writer: id(writer), stream: id(500), version: id(version), turn: named, by }), end: if by == HandOver::Finish { End::Complete } else { End::Incomplete }, ..ask(writer, 1, 9, placing_of(), "the saved text") };
        // The writer's leaving is read before every other check: a ceiling lowered since the begin does not keep a
        // writer who left from dropping their text.
        let limits = if too_many_addressed && !of_the_room { Limits { ceilings: Ceilings { addressed_max: 0, parts_max: 0 }, ..LIMITS } } else { LIMITS };
        match plan_hand_over(&standing, &handed_over, limits) {
            Ok(HandedOver::Posted(plan)) => prop_assert!(of_the_room && plan.turn == named && plan.messages.iter().map(|message| message.text.as_str()).collect::<String>() == "the saved text"),
            Ok(HandedOver::Dropped) => prop_assert!(!of_the_room && by == HandOver::Cancel, "only a cancel by a writer who left drops the text"),
            Ok(HandedOver::Waits) => prop_assert!(!of_the_room && by == HandOver::IdleFiring, "only the idle firing leaves the text waiting for its writer"),
            Err(refused) => {
                prop_assert!(!of_the_room && matches!(by, HandOver::Flush | HandOver::Finish), "a writer of the room is not refused: {}", refused.reason());
                prop_assert_eq!((&refused, refused.word()), (&PlanRefused::WriterLeftRoom(id(writer)), words::NOT_IN_ROOM));
                prop_assert!(refused.reason().contains("stays saved under its writer") && refused.reason().contains("talk.stream.cancel"), "the refusal says what becomes of the text and how its writer drops it");
            }
        }
        prop_assert_eq!(plan_post(&standing, &handed_over, limits).is_ok(), of_the_room, "the post itself never passes for a writer who left");
        // The same post BY HAND is not judged by the plan: the Gate judged that writer's power at the room's place.
        let by_hand = PostAsk { from_stream: None, ..handed_over };
        prop_assert!(plan_post(&standing, &by_hand, LIMITS).is_ok());
    }
}

/// The Store's rule for a batch's expectations (the core's `Expected`), on the versions of the rows these plans
/// name: a batch lands only if every row is absent, or at the version, as the plan read it; then the rows it puts
/// take a new version. The keeper's run hands the same expectations to the real Store.
#[derive(Default)]
struct Stored(BTreeMap<RowKey, Id>);

impl Stored {
    fn lands(&mut self, plan: &PostPlan) -> bool {
        let holds = plan.expects_rows.iter().map(|row| row.in_the_store(id(100))).all(|(key, expected)| match expected {
            Expected::Absent => !self.0.contains_key(&key),
            Expected::Present => self.0.contains_key(&key),
            Expected::Version(version) => self.0.get(&key) == Some(&version),
        });
        if let (true, Some(tail)) = (holds, plan.tail) {
            self.0.insert(crate::turn_plan::tail_key(id(100), tail.turn), plan.messages.last().map_or(plan.turn, |message| message.id));
        }
        holds
    }
}

// Sentence 5, the half the pack holds: a person addressed by id is on the roster, and a typed handle names its one
// member or the post is refused by name. The plan judges no permission: whether the WRITER may post is the Gate's judgement of the
// power at the room's place, and who reads a turn is Scope's (TALK-I4): the plan hands in no reader.
#[test]
fn the_plan_judges_no_writer_and_the_people_addressed_are_resolved_under_the_roster() {
    let standing = room();
    let unlisted = plan_post(&standing, &ask(9, 0, 1, placing(None), "hello"), LIMITS).expect("the Gate judged the writer; the plan reads no roster for them");
    assert_eq!(unlisted.new_turn.map(|turn| turn.author), Some(id(9)));
    let to_a_stranger = plan_post(&standing, &ask(1, 0, 1, TurnPlacing { addressed: vec![Addressed::Person(id(9))], ..placing(None) }, "hello"), LIMITS);
    assert_eq!(to_a_stranger.map_err(|refused| refused.word()), Err(words::NOT_IN_ROOM));
    let addressed = vec![Addressed::Handle("@person2".into()), Addressed::Person(id(3)), Addressed::Handle("person2".into())];
    assert_eq!(resolve_addressed(&standing.roster, &addressed), Ok(vec![id(2), id(3)]), "each person once, in the order named");
    assert_eq!(resolve_addressed(&standing.roster, &[Addressed::Person(id(9))]), Err(PlanRefused::NotInRoom(id(9))));
    let nobody = resolve_addressed(&standing.roster, &[Addressed::Handle("person2".into()), Addressed::Handle("@nobody".into())]);
    assert_eq!(nobody, Err(PlanRefused::HandleNamesNobody("nobody".into())), "a handle nobody carries is refused, never an ask to nobody");
    assert_eq!(nobody.map_err(|refused| (refused.word(), refused.reason().ends_with(": nobody"))), Err((words::NOT_IN_ROOM, true)), "refused by name");
    assert_eq!(resolve_addressed(&standing.roster, &[Addressed::Handle("@".into())]), Err(PlanRefused::HandleNamesNobody(String::new())));
    let mut twice = standing.roster.clone();
    twice.push(RosterMember { person: id(4), handles: vec!["person2".into()] });
    assert_eq!(resolve_addressed(&twice, &[Addressed::Handle("person2".into())]), Err(PlanRefused::HandleNamesMany("person2".into())), "a handle two members carry names no one person");
    let plan = plan_post(&standing, &ask(1, 0, 1, TurnPlacing { addressed, ..placing(None) }, "hello"), LIMITS).expect("the post passes");
    assert_eq!(plan.new_turn.map(|turn| turn.addressed_to), Some(vec![id(2), id(3)]));
}

#[test]
fn a_reply_in_a_thread_never_moves_the_head_and_follows_its_thread() {
    let mut standing = room();
    let trunk = posted(&mut standing, &ask(1, 0, 1, placing(None), "a trunk turn"));
    let in_thread = |head, act| ask(2, act, 5 + act, TurnPlacing { thread: Some(trunk.turn), ..placing(head) }, "a reply");
    let first = posted(&mut standing, &in_thread(Some(trunk.turn), 1));
    assert!(!first.head_moved && standing.head == Some(trunk.turn) && first.thread_gained == Some(trunk.turn) && first.main_child.is_none());
    let second = posted(&mut standing, &in_thread(Some(first.turn), 2));
    assert_eq!(second.new_turn.as_ref().and_then(|turn| turn.follows), Some(first.turn));
    let other = posted(&mut standing, &ask(1, 3, 20, placing(Some(trunk.turn)), "the trunk goes on"));
    assert!(other.head_moved);
    assert_eq!(plan_post(&standing, &in_thread(Some(other.turn), 4), LIMITS).map_err(|refused| refused.word()), Err(words::SHAPE_REFUSED), "a reply follows the trunk turn or a turn of the same thread");
    assert_eq!(plan_post(&standing, &ask(2, 5, 30, TurnPlacing { thread: Some(first.turn), ..placing(Some(first.turn)) }, "x"), LIMITS).map_err(|refused| refused.word()), Err(words::SHAPE_REFUSED), "a thread hangs off a trunk turn");
    assert_eq!(plan_post(&standing, &ask(1, 6, 40, placing(Some(first.turn)), "x"), LIMITS).map_err(|refused| refused.word()), Err(words::SHAPE_REFUSED), "a trunk turn does not follow a thread's turn");
}

// A reply that names its thread and no head goes on from the thread's tip, on its writer's own root as on any other.
#[test]
fn a_thread_reply_with_no_head_follows_the_root_and_then_the_newest_reply() {
    let mut standing = room();
    let root = posted(&mut standing, &ask(1, 0, 1, placing(None), "my own root"));
    let trunk = posted(
        &mut standing,
        &ask(2, 1, 2, placing(Some(root.turn)), "the trunk goes on"),
    );
    let reply = |act: u64, head| {
        ask(
            1,
            10 + act,
            2 + act,
            TurnPlacing {
                thread: Some(root.turn),
                answers: Some(root.messages[0].id),
                ..placing(head)
            },
            "more on it",
        )
    };
    let followed = |plan: &PostPlan| plan.new_turn.as_ref().and_then(|turn| turn.follows);
    let first = posted(&mut standing, &reply(1, None));
    assert_eq!(
        (followed(&first), first.thread_gained),
        (Some(root.turn), Some(root.turn)),
        "the thread is empty: its root"
    );
    assert_eq!(first.messages[0].row.answers, Some(root.messages[0].id));
    let second = posted(&mut standing, &reply(2, None));
    assert_eq!(
        followed(&second),
        Some(first.turn),
        "the newest reply, though both answer the root's message"
    );
    let third = posted(&mut standing, &reply(3, None));
    assert_eq!(followed(&third), Some(second.turn));
    assert_eq!(
        standing.head,
        Some(trunk.turn),
        "no reply moved the room's head"
    );
    assert_eq!(
        followed(
            &plan_post(&standing, &reply(4, Some(root.turn)), LIMITS).expect("the root is named")
        ),
        Some(root.turn),
        "a named head is taken as named"
    );
    assert_eq!(
        followed(
            &plan_post(&standing, &reply(4, Some(third.turn)), LIMITS).expect("the tip is named")
        ),
        Some(third.turn)
    );
    // A reply this act is not shown is never followed, and another thread's newer reply is not of this one.
    posted(
        &mut standing,
        &ask(
            2,
            5,
            20,
            TurnPlacing {
                thread: Some(trunk.turn),
                ..placing(None)
            },
            "in another thread",
        ),
    );
    standing.unseen.insert(third.turn);
    assert_eq!(
        followed(&plan_post(&standing, &reply(6, None), LIMITS).expect("the shown tip")),
        Some(second.turn)
    );
}

// A quote reads on the branch the reply lands on, so the tip is found before the quotes are judged; a stream's first
// hand-over in a thread finds it too.
#[test]
fn the_tip_is_found_for_a_quote_of_the_thread_and_for_a_streams_text() {
    let mut standing = room();
    let root = posted(&mut standing, &ask(1, 0, 1, placing(None), "the root"));
    let in_thread = TurnPlacing {
        thread: Some(root.turn),
        ..placing(None)
    };
    let first = posted(&mut standing, &ask(2, 1, 2, in_thread.clone(), "a reply"));
    let quote = QuoteArgs {
        message: first.messages[0].id,
        start: 0,
        end: 7,
    };
    let quoting = PostAsk {
        parts: vec![PartArgs {
            text: "as you say".into(),
            quote: Some(quote),
        }],
        ..ask(1, 2, 3, in_thread.clone(), "")
    };
    let plan =
        plan_post(&standing, &quoting, LIMITS).expect("the quoted reply is on the thread's branch");
    assert_eq!(
        plan.new_turn.and_then(|turn| turn.follows),
        Some(first.turn)
    );
    let turn = crate::stream_text::turn_of_stream(id(500));
    let from_stream = Some(StreamRead {
        writer: id(1),
        stream: id(500),
        version: id(7),
        turn,
        by: HandOver::Finish,
    });
    match plan_hand_over(
        &standing,
        &PostAsk {
            from_stream,
            ..ask(1, 3, 4, in_thread, "the saved text")
        },
        LIMITS,
    ) {
        Ok(HandedOver::Posted(plan)) => assert_eq!(
            plan.new_turn.and_then(|turn| turn.follows),
            Some(first.turn)
        ),
        other => panic!("the stream's text lands in its thread: {other:?}"),
    }
}

// Each wrong placing is refused in words that name the field to change.
#[test]
fn a_placing_off_its_thread_is_refused_by_the_name_of_its_field() {
    let mut standing = room();
    let root = posted(&mut standing, &ask(1, 0, 1, placing(None), "the root"));
    let in_thread = |thread, head| TurnPlacing {
        thread: Some(thread),
        ..placing(head)
    };
    let reply = posted(
        &mut standing,
        &ask(1, 1, 2, in_thread(root.turn, None), "a reply"),
    );
    let head = posted(
        &mut standing,
        &ask(2, 2, 3, placing(Some(root.turn)), "the room's head"),
    );
    let refused = |placing: TurnPlacing| {
        let refused =
            plan_post(&standing, &ask(1, 3, 4, placing, "x"), LIMITS).expect_err("a wrong placing");
        assert_eq!(refused.word(), words::SHAPE_REFUSED);
        assert!(
            !refused.reason().contains("reply_in_thread"),
            "no such verb: {}",
            refused.reason()
        );
        refused.reason()
    };
    assert_eq!(
        refused(in_thread(root.turn, Some(head.turn))),
        "a thread reply's placing.head must be the thread root or a reply in that thread (not the room head); omit placing.head to append to the thread tip"
    );
    for named in [None, Some(reply.turn)] {
        assert_eq!(
            refused(in_thread(reply.turn, named)),
            "placing.thread must name a trunk turn, not a reply inside a thread"
        );
    }
    assert_eq!(
        refused(placing(Some(reply.turn))),
        "a trunk turn cannot follow a turn inside a thread; set placing.thread to that thread's root"
    );
    let missing = plan_post(&standing, &ask(1, 3, 4, placing(None), "x"), LIMITS).unwrap_err();
    assert_eq!(missing, PlanRefused::MissingHead { head: head.turn });
    assert!(missing.reason().contains(&head.turn.to_hex()));
    // A root this act is not shown reads as one that never was; so does a post that makes a turn again with no head.
    let link = |standing: &Standing, placing: TurnPlacing| {
        plan_post(standing, &ask(1, 3, 4, placing, "x"), LIMITS).map_err(|refused| refused.word())
    };
    assert_eq!(
        link(
            &standing,
            TurnPlacing {
                regenerates: Some(reply.turn),
                ..in_thread(root.turn, None)
            }
        ),
        Err(words::LINK_REFUSED)
    );
    let never = plan_post(
        &standing,
        &ask(1, 3, 4, in_thread(id(77), None), "x"),
        LIMITS,
    );
    assert_eq!(
        link(&standing, in_thread(id(77), None)),
        Err(words::LINK_REFUSED)
    );
    standing.unseen.insert(root.turn);
    assert_eq!(
        plan_post(
            &standing,
            &ask(1, 3, 4, in_thread(root.turn, None), "x"),
            LIMITS
        ),
        never
    );
}

// `talk.head.move`: the head moves only from the head the writer read, to a turn of the trunk; its undo is the
// same move with the two swapped.
#[test]
fn the_head_moves_only_from_the_head_the_writer_read_to_a_trunk_turn_and_the_same_move_swapped_undoes_it() {
    let mut standing = room();
    let root = posted(&mut standing, &ask(1, 0, 1, placing(None), "the first turn"));
    let main = posted(&mut standing, &ask(1, 1, 2, placing(Some(root.turn)), "the main answer"));
    let fork = posted(&mut standing, &ask(2, 2, 3, placing(Some(root.turn)), "another answer"));
    let reply = posted(&mut standing, &ask(2, 3, 4, TurnPlacing { thread: Some(main.turn), ..placing(Some(main.turn)) }, "in a thread"));
    assert_eq!(standing.head, Some(main.turn));
    assert_eq!(plan_head_move(&standing, Some(root.turn), fork.turn).map_err(|(word, _)| word), Err(words::STALE_HEAD));
    assert_eq!(plan_head_move(&standing, Some(main.turn), reply.turn).map_err(|(word, _)| word), Err(words::SHAPE_REFUSED), "the head never enters a thread");
    assert_eq!(plan_head_move(&standing, Some(main.turn), id(77)).map_err(|(word, _)| word), Err(words::LINK_REFUSED), "one word for a turn this act is not shown");
    let moved = plan_head_move(&standing, Some(main.turn), fork.turn).expect("the head the writer read stands");
    assert_eq!((moved.head, moved.main_children.clone()), (fork.turn, vec![(root.turn, fork.turn)]), "the fork becomes the main child of its parent");
    assert_eq!((moved.head_version_read, standing.head_version), (Some(main.turn), Some(main.turn)), "the move expects the head ROW at the version it read: two moves from one reading do not both land");
    standing.head = Some(moved.head);
    let back = plan_head_move(&standing, Some(fork.turn), main.turn).expect("the undo is the same move, swapped");
    assert_eq!((back.head, back.main_children), (main.turn, vec![(root.turn, main.turn)]));
}

// Sentence 9, on the plan: the request turn holds no text, addresses the old turn's author and names the old turn.
#[test]
fn ask_again_plans_a_turn_with_no_text_that_addresses_the_author_and_names_the_old_turn() {
    let mut standing = room();
    let old = posted(&mut standing, &ask(1, 0, 1, placing(None), "an answer"));
    let mark = AskAgain { turn: old.turn, how: AskHow::MakeAgain };
    let request = ask_again(&standing, id(2), Moment(9), id(2_000), id(100), mark).expect("the old turn stands");
    let plan = posted(&mut standing, &request);
    let turn = plan.new_turn.expect("a request is a turn");
    assert!(plan.messages.is_empty() && plan.word == receipts::ASKED_AGAIN && plan.expects_no_answer.is_empty());
    assert!(!plan.head_moved && standing.head == Some(old.turn), "kept from the old turn actions: a request moves no head");
    assert_eq!((turn.addressed_to, turn.asks_again, turn.follows, turn.author), (vec![id(1)], Some(mark), Some(old.turn), id(2)));
    let word = |standing: &Standing, turn: Id, how: AskHow| ask_again(standing, id(2), Moment(9), id(2_001), id(100), AskAgain { turn, how }).map(|_| ()).map_err(|refused| refused.word());
    assert_eq!(word(&standing, id(77), AskHow::GoOn), Err(words::LINK_REFUSED), "no such turn");
    assert_eq!(word(&standing, old.turn, AskHow::GoOn), Err(words::LINK_REFUSED), "old rule: the reply is complete; only a retry acts on it");
    assert_eq!(word(&standing, plan.turn, AskHow::MakeAgain), Err(words::LINK_REFUSED), "old rule: the turn holds a reply; a request turn holds none");
    let head = standing.head;
    let cut_short = posted(&mut standing, &PostAsk { end: End::Incomplete, ..ask(1, 7, 20, placing(head), "half an ans") });
    assert_eq!(word(&standing, cut_short.turn, AskHow::GoOn), Ok(()), "an incomplete reply is gone on with");
}

#[test]
fn a_quote_names_text_the_writer_reads_on_its_own_branch_and_a_private_threads_message_only_inside_it() {
    let mut standing = room();
    let said = posted(&mut standing, &ask(1, 0, 1, placing(None), "twelve chars"));
    let message = said.messages[0].id;
    let quoting = |quote: QuoteArgs, thread: Option<Id>| PostAsk { parts: vec![PartArgs { text: "see this".into(), quote: Some(quote) }], ..ask(2, 1, 2, TurnPlacing { thread, ..placing(Some(said.turn)) }, "") };
    let word = |standing: &Standing, post: &PostAsk| plan_post(standing, post, LIMITS).map(|_| ()).map_err(|refused| refused.word());
    assert_eq!(word(&standing, &quoting(QuoteArgs { message, start: 0, end: 12 }, None)), Ok(()));
    assert_eq!(word(&standing, &quoting(QuoteArgs { message, start: 0, end: 13 }, None)), Err(words::QUOTE_REFUSED), "a span outside the quoted text");
    assert_eq!(word(&standing, &quoting(QuoteArgs { message, start: 4, end: 4 }, None)), Err(words::QUOTE_REFUSED), "an empty span");
    assert_eq!(word(&standing, &quoting(QuoteArgs { message: id(77), start: 0, end: 1 }, None)), Err(words::QUOTE_REFUSED), "a message the writer does not read");
    // FIX 3127: a private thread's message is quoted only inside that thread.
    standing.quotable.get_mut(&message).expect("the message stands").private_thread = Some(said.turn);
    assert_eq!(word(&standing, &quoting(QuoteArgs { message, start: 0, end: 5 }, None)), Err(words::QUOTE_REFUSED));
    assert_eq!(word(&standing, &quoting(QuoteArgs { message, start: 0, end: 5 }, Some(said.turn))), Ok(()));
}

// A stream's text whose thread anchor or answered message this act is no longer shown is never stuck for good: a
// cancel drops the text (rows deleted, nothing posted), and an answered message not shown is left off the turn (a
// stream's begin reads no message, as it reads no head). A post by hand that names one is refused.
#[test]
fn a_streams_cancel_drops_a_text_whose_links_are_not_shown_and_its_finish_leaves_off_an_answered_message_not_shown() {
    let mut standing = room();
    let anchor = posted(&mut standing, &ask(1, 0, 1, placing(None), "the trunk turn"));
    let stream = |by: HandOver, placing: TurnPlacing| PostAsk { from_stream: Some(StreamRead { writer: id(1), stream: id(500), version: id(7), turn: crate::stream_text::turn_of_stream(id(500)), by }), end: End::Incomplete, ..ask(1, 1, 9, placing, "the saved text") };
    let in_thread = TurnPlacing { thread: Some(anchor.turn), ..placing(Some(anchor.turn)) };
    standing.unseen.insert(anchor.turn);
    assert_eq!(plan_hand_over(&standing, &stream(HandOver::Cancel, in_thread.clone()), LIMITS), Ok(HandedOver::Dropped), "a cancel is never stuck");
    assert!(matches!(plan_hand_over(&standing, &stream(HandOver::Finish, in_thread), LIMITS), Err(PlanRefused::Link(_))), "a finish is refused and the text stays saved");
    standing.unseen.clear();
    let answering = TurnPlacing { answers: Some(id(900)), ..placing(Some(anchor.turn)) };
    match plan_hand_over(&standing, &stream(HandOver::Finish, answering.clone()), LIMITS) {
        Ok(HandedOver::Posted(plan)) => assert!(plan.new_turn.as_ref().is_some_and(|turn| turn.answers.is_none()) && plan.messages.iter().all(|message| message.row.answers.is_none()), "{plan:?}"),
        other => panic!("the finish posts with no answered message: {other:?}"),
    }
    assert!(matches!(plan_post(&standing, &ask(1, 2, 9, answering, "by hand"), LIMITS), Err(PlanRefused::Link(_))));
}

/// A job's end is a named mark (row m3-wake-read-by-mark-and-since): `talk.turn.job_end` is declared under a power of
/// its own that no role preset holds, its turn carries `TurnMark::JobEnd` on its row and keeps it in the stored form,
/// and a post whose words say "job end" carries no mark.
#[test]
fn a_job_end_is_a_named_mark_on_its_turn_and_words_alone_are_none() {
    use crate::forms::TurnMark;
    use crate::kept_forms::turn_body;
    let d = declaration();
    let verb = d.verbs.iter().find(|verb| verb.name == verbs::TURN_JOB_END).expect("talk.turn.job_end is declared");
    assert_eq!(verb.power, crate::powers::JOB_END);
    assert!(d.words.role_presets.iter().all(|preset| !preset.powers.contains(&crate::powers::JOB_END)), "no role preset holds the power of a job's end");
    let mut standing = room();
    let words = posted(&mut standing, &ask(1, 1, 1, placing(None), "job end: the margin notes are folded"));
    assert_eq!(words.new_turn.as_ref().and_then(|turn| turn.mark), None, "words alone make no mark");
    let end = posted(&mut standing, &PostAsk { mark: Some(TurnMark::JobEnd), ..ask(2, 2, 2, placing(Some(words.turn)), "the run is over") });
    let turn = end.new_turn.expect("a job's end is a turn of its own");
    assert_eq!(turn.mark, Some(TurnMark::JobEnd));
    let body = turn_body(&turn, "the run is over".into(), core_pack_api::rows::scope::level::PRIVATE).expect("the turn's row encodes");
    let kept: crate::kept_forms::TurnKept = core_pack_api::rows::form::decode(&body.kept).expect("the kept form reads back");
    assert_eq!(kept.mark, Some(TurnMark::JobEnd), "the mark is kept with the turn");
    let plain = turn_body(words.new_turn.as_ref().expect("a turn"), "job end".into(), core_pack_api::rows::scope::level::PRIVATE).expect("encodes");
    let unmarked: crate::kept_forms::TurnKept = core_pack_api::rows::form::decode(&plain.kept).expect("reads back");
    assert_eq!(unmarked.mark, None);
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[crate::declaration()],
        "0.31.0 4b3f734de55fd575ad41c87ad5dfaaa2e278d64860e467990c0c94833662e231",
    );
}

/// One kind more under the same VERSION is another digest, the one the Gate pins: the pin refuses it and says to raise
/// VERSION (q56: hole-room-read-flat changed talk's kinds under 0.3.0 and a standing vault could not take it).
#[test]
fn declaration_pin_one_kind_more() {
    use core_pack_api::base::register::Name;
    use core_pack_api::rows::store::{KindDecl, Shape};
    let d = declaration();
    let mut more = d.clone();
    more.kinds.push(KindDecl::new(Name::new("talk.pin_probe"), Name::new("talk.pin_probe"), Shape::Table));
    assert_eq!(more.version, d.version);
    let (pinned, now) = (declaration_pin::line(&[d.clone()]), declaration_pin::line(&[more.clone()]));
    assert_eq!(pinned, format!("{} {}", d.version, core_pack_api::base::hex::encode(&d.pin().hash.0)), "the digest is the Gate's pin");
    assert_ne!(now, pinned, "one kind more is another digest");
    let refused = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| declaration_pin::holds(&[more], &pinned))).expect_err("the pin refuses the changed declaration");
    let why = refused.downcast::<String>().expect("the refusal says why");
    assert!(why.contains("changed under version") && why.contains("Raise VERSION"), "{why}");
}

proptest! {
    #[test]
    fn two_step_handle_resolution_always_prefers_shown_names_and_never_picks_ties(
        shown in prop::collection::vec(prop::option::of("[A-Za-z]{1,4}"), 1..=5),
        alias_sets in prop::collection::vec(prop::collection::vec("[A-Za-z]{1,4}", 0..=3), 1..=5),
        query in "[A-Za-z]{1,4}",
        at_prefix in any::<bool>(),
    ) {
        use crate::turn_plan::resolve_addressed_with_aliases;
        let count = shown.len().min(alias_sets.len());
        let roster: Vec<RosterMember> = (0..count)
            .map(|i| RosterMember {
                person: id((i + 1) as u64),
                handles: shown[i].clone().into_iter().collect(),
            })
            .collect();
        let mut aliases: Vec<(Id, String)> = Vec::new();
        for (i, list) in alias_sets.iter().take(count).enumerate() {
            for a in list {
                aliases.push((id((i + 1) as u64), a.clone()));
            }
        }
        aliases.push((id(99), query.clone()));

        let typed = if at_prefix {
            format!("@{query}")
        } else {
            query.clone()
        };
        let got = resolve_addressed_with_aliases(
            &roster,
            &aliases,
            &[Addressed::Handle(typed), Addressed::Handle(query.clone())],
        );

        let shown_hits: Vec<Id> = roster
            .iter()
            .filter(|m| m.handles.iter().any(|h| h == &query))
            .map(|m| m.person)
            .collect();
        if !shown_hits.is_empty() {
            match shown_hits.as_slice() {
                [only] => prop_assert_eq!(got, Ok(vec![*only])),
                _ => prop_assert_eq!(got, Err(PlanRefused::HandleNamesMany(query))),
            }
        } else {
            let mut alias_hits: Vec<Id> = aliases
                .iter()
                .filter(|(who, a)| a == &query && roster.iter().any(|m| m.person == *who))
                .map(|(who, _)| *who)
                .collect();
            alias_hits.sort();
            alias_hits.dedup();
            match alias_hits.as_slice() {
                [] => prop_assert_eq!(got, Err(PlanRefused::HandleNamesNobody(query))),
                [only] => prop_assert_eq!(got, Ok(vec![*only])),
                _ => prop_assert_eq!(got, Err(PlanRefused::HandleNamesMany(query))),
            }
        }
    }
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
