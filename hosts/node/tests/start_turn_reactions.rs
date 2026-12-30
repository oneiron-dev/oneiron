//! A mark on a turn across two machines of one vault, beside the wakes and the held asks of its room, and in the start
//! of an agent of that room. What else a Board's start says there of a turn the hooks kept, and of the handover carried
//! for the agent (row a-fresh-session-start-shows-carried-parts-until-seen-fix-hold).

use core_gate::types::{CallAnswer, ReceiptEnd};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::HolderKind;
use core_pack_api::rows::memory::TABLE_CLAIM;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;
use core_secret::KeyHandle;
use host_node::door::DOOR_VAR;
use host_node::hook::{self, stream};
use host_node::program::Linked;
use pack_room_participation as room_pack;
use pack_talk::forms::*;
use pack_talk::{kinds, verbs};
use proofs_host::between::{Between, unavailable};
use proofs_host::openings::at;
use proofs_host::program::{Seat, program_is, said, text};
use proofs_host::seats::Served;
use proofs_host::{Build, Vault, decode, done, output_of};
use serde::Serialize;
use serde_json::{Value, json};
use std::io::Write;
use std::path::Path;
use std::process::{Command, Output};

/// The place of the room.
fn home() -> Place {
    const TEST: Purpose = Purpose::new("host.start_turn_reactions_test");
    Place::whole_world(Id::of(TEST, &[b"home"]))
}

fn talk() -> Build {
    Build::default().with_pack(pack_talk::declaration(), pack_talk::body())
}

/// A vault with the packs of `build` in force, where reversible work asks nobody.
fn opened(build: Build) -> Vault {
    let packs = build.compiled.clone();
    let mut vault = Vault::open(build);
    for pack in &packs {
        vault.install(pack);
    }
    vault.never_ask_for_reversible_work();
    vault
}

/// A write of talk's in the room, the Gate's answer as it is.
fn act(v: &mut Vault, who: Option<KeyHandle>, verb: Name, args: &impl Serialize) -> CallAnswer {
    v.call(who, verb, at(home(), args), home())
}

/// A finished turn after `head`.
fn post(
    v: &mut Vault,
    who: Option<KeyHandle>,
    (room, head): (Id, Option<Id>),
    words: &str,
) -> CallAnswer {
    let placing = TurnPlacing {
        room,
        thread: None,
        head,
        answers: None,
        addressed: Vec::new(),
        once_for: None,
        continues: None,
        regenerates: None,
        started_session: None,
    };
    let parts = vec![PartArgs {
        text: words.into(),
        quote: None,
    }];
    let turn = PostArgs {
        placing,
        parts,
        end: End::Complete,
        level: None,
    };
    act(v, who, verbs::TURN_POST, &turn)
}

/// A mark on the one message of the turn that was posted.
fn mark_on(room: Id, posted: CallAnswer) -> ReactionArgs {
    let posted: Posted = decode(&done(posted, &verbs::TURN_POST).0);
    ReactionArgs {
        room,
        turn: posted.turn,
        message: posted.messages.first().copied(),
        mark: "👍".into(),
    }
}

/// A put or a take-back that writes its entry.
fn writes(v: &mut Vault, who: Option<KeyHandle>, verb: Name, mark: &ReactionArgs) {
    let told: Reacted = decode(&done(act(v, who, verb.clone(), mark), &verb).0);
    assert!(told.written, "{verb}");
}

/// Who put the marks that stand on that message, as `who` reads its turn on this machine.
fn reactors(v: &mut Vault, who: Option<KeyHandle>, on: &ReactionArgs) -> Vec<Reactor> {
    let turn = ReadTurnArgs {
        room: on.room,
        turn: on.turn,
    };
    let read: TurnRead = v.done_by(who, verbs::READ_TURN, &turn, home());
    let message = read.turn.expect("the turn is shown").messages.remove(0);
    let by = message.reactions.into_iter().flat_map(|mark| mark.by);
    by.map(|put| put.reactor).collect()
}

/// The entries this machine stores.
fn entries(v: &mut Vault) -> Vec<RowKey> {
    let stored = v.rows_and_reopen().into_iter();
    let of_marks = stored.filter(|(key, row)| {
        key.table == TABLE_CLAIM && row.kind == kinds::REACTION && !row.body.is_empty()
    });
    of_marks.map(|(key, _)| key).collect()
}

/// One person puts a mark on one machine and takes it back on another while the two are apart. Every act is an entry
/// of its own that no merge writes over: both machines hold them all, and the later act decides on both.
#[test]
fn a_put_and_a_take_back_made_apart_both_stand_and_the_later_decides_on_both_machines() {
    let mut a = opened(talk());
    let bo = a.let_in("Bo", Some(home()));
    let (key, his) = (Some(bo.key), Reactor::Person(bo.person.0));
    let room = a.make_room(home(), &[bo.person]);
    let mark = mark_on(room, post(&mut a, None, (room, None), "Shall it ship?"));
    let mut b = a.pair_a_second_machine();
    a.give_a_full_copy(&mut b);
    // The joined copy takes up what a role may do as it opens.
    b.reopen();

    writes(&mut b, key, verbs::REACTION_PUT, &mark);
    writes(&mut a, key, verbs::REACTION_PUT, &mark);
    writes(&mut b, key, verbs::REACTION_TAKE_BACK, &mark);
    a.exchange_with(&mut b);
    for machine in [&mut a, &mut b] {
        assert_eq!(reactors(machine, key, &mark), []);
        assert_eq!(entries(machine).len(), 3);
    }

    writes(&mut b, key, verbs::REACTION_PUT, &mark);
    writes(&mut b, key, verbs::REACTION_TAKE_BACK, &mark);
    writes(&mut a, key, verbs::REACTION_PUT, &mark);
    a.exchange_with(&mut b);
    for machine in [&mut a, &mut b] {
        assert_eq!(reactors(machine, key, &mark), [his.clone()]);
        assert_eq!(entries(machine).len(), 6);
    }
    assert_eq!(entries(&mut a), entries(&mut b));
}

/// Talk beside the pack that wakes the agents of a room: both packs as they are, with no stand-in kind.
fn beside_the_pack_that_wakes() -> Build {
    talk().with_pack(room_pack::declaration(), room_pack::body())
}

/// A mark is no turn and no answer. The pack that wakes a room's agents hears none of it, and it brings no wake of the
/// lead whose turn it is on, as another's turn does; the ask that waits for the Owner's yes waits on.
#[test]
fn a_mark_and_its_take_back_wake_nobody_and_answer_no_held_ask() {
    let mut v = opened(beside_the_pack_that_wakes());
    let acts_of_packs = |v: &mut Vault| -> Vec<Name> {
        let landed = v.ticks(8).into_iter();
        let of_packs = landed.filter(|r| r.actor.kind == HolderKind::Pack);
        of_packs.map(|r| r.verb).collect()
    };
    let bo = v.let_in("Bo", Some(home()));
    let room = v.make_room(home(), &[bo.person]);
    let wake = |v: &mut Vault, verb| {
        let lead = WakeArgs {
            room,
            lead: bo.person.0,
            page: None,
            expect_entry: None,
            filter: None,
        };
        let told: WakeLine = v.done_by(None, verb, &lead, home());
        told.line
    };
    let stones = post(&mut v, None, (room, None), "The stones came.");
    let stones: Posted = decode(&done(stones, &verbs::TURN_POST).0);
    assert_eq!(acts_of_packs(&mut v), [room_pack::verbs::HEARD]);
    let due = wake(&mut v, verbs::WAKE_READ);
    assert_eq!(due, "due now: an answer in the room");
    let taken = wake(&mut v, verbs::WAKE_TAKE);
    assert_eq!(taken, "taken: an answer in the room");

    let after = (room, Some(stones.turn));
    let bos = post(&mut v, Some(bo.key), after, "Shall I lay them?");
    let mark = mark_on(room, bos);
    v.always_ask_for_reversible_work_of(bo.person);
    let after = (room, Some(mark.turn));
    let held = post(&mut v, Some(bo.key), after, "I lay them now.");
    assert!(matches!(held, CallAnswer::Held { .. }), "{held:?}");
    acts_of_packs(&mut v);
    let asked = v.open_asks();
    assert_eq!(asked.len(), 1);
    for verb in [verbs::REACTION_PUT, verbs::REACTION_TAKE_BACK] {
        writes(&mut v, None, verb.clone(), &mark);
        assert_eq!(acts_of_packs(&mut v), [], "{verb}");
        assert_eq!(wake(&mut v, verbs::WAKE_READ), "nothing due", "{verb}");
        assert_eq!(v.open_asks(), asked, "{verb}");
    }
    let landed = v.confirm_the_one_open_ask();
    let posted = landed
        .iter()
        .any(|r| r.verb == verbs::TURN_POST && r.end == ReceiptEnd::Applied);
    assert!(posted, "{landed:?}");
}

const CHILD: &str = "START_TURN_REACTIONS_CHILD";
const START: &str = "a_start_shows_the_marks_on_a_turn_and_who_put_them";

/// This program links no pack: the host of these starts links the three a start reads.
fn linked() -> Linked {
    use pack_context_board as board;
    Linked::default()
        .pack(
            pack_notes::declaration(),
            pack_notes::body(),
            pack_notes::forms,
        )
        .pack(
            pack_talk::declaration(),
            pack_talk::body(),
            pack_talk::forms,
        )
        .pack(board::declaration(), board::body(), board::forms)
}

fn ranked_output(start: &Command) -> Output {
    let words: Vec<&str> = start
        .get_args()
        .map(|word| word.to_str().unwrap())
        .collect();
    let set = start
        .get_envs()
        .filter_map(|(name, value)| Some((name, value?)));
    let mut child = Command::new(std::env::current_exe().unwrap());
    child.args([START, "--exact", "--nocapture", "--test-threads=1"]);
    child
        .env_clear()
        .envs(set)
        .env(CHILD, json!(words).to_string());
    output_of(&mut child)
}

/// What the same start shows from a program that ranks what it recalls, as a host installs it: a run of this test's
/// own program does.
fn ranked(start: &Command) -> String {
    let shown = said(ranked_output(start));
    let (_, shown) = shown.split_once(&format!("{CHILD}\n")).unwrap();
    shown.to_owned()
}

/// Every line of a start that shows a turn of the room says which marks stand on it and who put each: the turn the
/// words find, the seat's own last turn at a session's first start, and the turn a ranking brings. The rest of the
/// line is what it was before there was a mark.
#[test]
fn a_start_shows_the_marks_on_a_turn_and_who_put_them() {
    if let Ok(words) = std::env::var(CHILD) {
        stream::install(|_, rows, _, _| Ok(Some(vec![1.; rows.len()])));
        let words: Vec<String> = serde_json::from_str(&words).unwrap();
        let words: Vec<&str> = words.iter().map(String::as_str).collect();
        let ["--as", seat, "hook", event, rest @ ..] = words.as_slice() else {
            panic!("a start of a seat: {words:?}");
        };
        println!("{CHILD}");
        let code = hook::main(Some(seat), event, rest);
        if format!("{code:?}") == format!("{:?}", std::process::ExitCode::SUCCESS) {
            std::io::stdout().flush().unwrap();
            std::process::exit(0);
        }
        eprintln!("hook {event} failed: {code:?}");
        std::process::exit(1);
    }
    program_is(env!("CARGO_BIN_EXE_host-node"));
    let home = Served::with(linked, "");
    let install = |pack| {
        home.install(pack);
        home.passes(2);
    };
    install("notes");
    install("talk");
    home.never_ask();
    home.plans();
    let [ada, bo] = ["Ada", "Bo"].map(|label| home.seat(label));
    home.member(&ada);
    home.member(&bo);
    let room = home.room(&[&ada, &bo]);
    let posted = home.post(&room, "The stones lie by the gate.", json!([]));
    let posted = home.by(&ada, "talk.turn.post", posted);
    let line = |shown: &str| {
        let turn = format!("- turn {} in room ", text(&posted["turn"]));
        let mut lines = shown.lines().filter(|line| line.starts_with(&turn));
        let line = lines.next().unwrap_or_else(|| panic!("{shown}"));
        assert_eq!(lines.next(), None);
        line.to_owned()
    };
    // Each start is asked for full ids, which are held against those of the turn, its room and its people.
    let whole = |session, query| {
        let asked = ["start", "--session", session, "--query", query];
        let mut start = home.hook(&ada, &room, &asked);
        start.env(hook::REPLY_VIEW_VAR, "whole");
        start
    };
    let start = |session, query| line(&said(output_of(&mut whole(session, query))));

    let bare = start("s1", "stones gate");
    let (kept, words) = bare.split_once(": ").unwrap();
    let by_ada = format!("{}, kept by {} at ", text(&room), text(&ada.id));
    assert!(kept.contains(&by_ada), "{bare}");
    assert_eq!(words, "The stones lie by the gate.");

    let on = |message: &Value, mark: &str| {
        let turn = &posted["turn"];
        json!({"room": room, "turn": turn, "message": message, "mark": mark})
    };
    let message = &posted["messages"][0];
    home.owner("talk.reaction.put", on(message, "👍"));
    home.by(&bo, "talk.reaction.put", on(message, "👍"));
    home.by(&bo, "talk.reaction.put", on(&Value::Null, "🎉"));
    let (ann, bo) = (text(home.first_person()), format!("Bo ({})", text(&bo.id)));
    let marked = format!("{kept}, marked \"🎉\" by {bo}; \"👍\" by {ann}, {bo}");
    assert_eq!(start("s2", "stones gate"), format!("{marked}: {words}"));
    let first = format!("{marked}, before this session: {words}");
    assert_eq!(start("s3", ""), first);

    install("board");
    for key in ["board.start.rank_ms", "board.start.deadline_ms"] {
        home.set(key, json!({"Int": 60_000}));
    }
    let shown = ranked(&whole("s4", "stones gate"));
    assert_eq!(line(&shown), format!("{marked}: {words}"));

    let mut invalid = whole("s5", "stones gate");
    invalid.args(["--count", "not a number"]);
    let failed = ranked_output(&invalid);
    assert_eq!(failed.status.code(), Some(1), "{failed:?}");
}

/// A vault with the Board in force, an agent of it, and the room the agent is in.
fn with_a_board() -> (Served, Seat, Value) {
    program_is(env!("CARGO_BIN_EXE_host-node"));
    let home = Served::with(linked, "");
    for pack in ["notes", "talk", "board"] {
        home.install(pack);
        home.passes(2);
    }
    home.never_ask();
    home.plans();
    for key in ["board.start.rank_ms", "board.start.deadline_ms"] {
        home.set(key, json!({"Int": 60_000}));
    }
    let ada = home.seat("Ada");
    home.member(&ada);
    let room = home.room(&[&ada]);
    (home, ada, room)
}

/// A session that was given the handover in ONE line hears no more of it at its next start, and is not told that it is
/// gone once the wake before it is: it is the newest plan then, shown as any other. A session that was given it whole
/// hears no more of it either.
#[test]
fn a_session_given_the_handovers_one_line_is_not_shown_it_whole_at_its_next_start() {
    let (home, ada, room) = with_a_board();
    let plan = |title: &str, words: &str, tags: &[&str]| {
        // Newer than every plan before it.
        home.pass();
        let note = home.note_by(&ada, "plan", title, words, tags);
        text(&note["note"]).to_owned()
    };
    let start = |session: &str| {
        let asked = ["start", "--session", session, "--query", ""];
        let mut start = home.hook(&ada, &room, &asked);
        start.env(hook::REPLY_VIEW_VAR, "whole");
        said(output_of(&mut start))
    };
    let words = "The wren ledger is folded to page nine.\n\nNext: bind the sparrow index.";
    let handover = plan("carried HANDOVER.md", words, &[]);
    let one_line = |shown: &str| {
        let lines = shown.lines().filter(|line| line.contains(&handover));
        let lines: Vec<&str> = lines.collect();
        let [line] = lines[..] else {
            panic!("not ONE line of {handover}: {shown}");
        };
        line.to_owned()
    };

    let shown = start("one");
    assert!(
        shown.contains("  | Next: bind the sparrow index."),
        "{shown}"
    );
    let ended = json!({"session_id": "one", "asked": "go on", "said": "The index is bound."});
    home.hooked(&ada, &room, &["end"], ended);
    let shown = start("one");
    assert!(!shown.contains(&handover), "{shown}");

    let wake = plan("wake not before 1", "the tide", &["wake"]);
    let shown = start("three");
    assert!(
        one_line(&shown).contains("you have seen it whole"),
        "{shown}"
    );
    assert!(!shown.contains("sparrow"), "{shown}");
    let shown = start("three");
    assert!(!shown.contains(&handover), "{shown}");

    home.by(&ada, "notes.archive", json!({"note": wake}));
    let shown = start("three");
    assert!(one_line(&shown).contains("; your newest plan, "), "{shown}");
}

/// A Board's start that names no session finds a turn on a page of the room that cuts each message. All that the agent
/// did in that turn stands in one message past the cut: an early text, a long result, then its answer. The line says
/// the answer last; where the turn cannot be read whole, it says that what was said last is not known.
#[test]
fn a_boards_start_naming_no_session_says_last_the_text_said_last_even_past_the_page_cut() {
    let (home, ada, room) = with_a_board();
    let field = |text: &str| format!("{}:{text}", text.len());
    let (asked, answer) = (
        "Where does the gull ledger stand?",
        "It stands at page nine.",
    );
    let early = field("I begin with the old pages.");
    let (id, name, input) = (field("c1"), field("read"), field("{}"));
    let result = field(&"An old page. ".repeat(400));
    let work = [
        format!("\nlead text {early}\nlead tool_call {id}{name}{input}"),
        format!(
            "\nlead tool_result {id}{result}\nlead text {}\nend 0:",
            field(answer)
        ),
    ];
    let source = format!("[oneiron.exchange/1]\nexternal text {}", field(asked));
    let mut record = home.post(&room, &source, json!([]));
    let parts = record["parts"].as_array_mut().unwrap();
    parts.push(json!({"text": work.concat(), "quote": null}));
    let posted = home.by(&ada, "talk.turn.post", record);
    let turn = format!("- turn {} in room ", text(&posted["turn"]));

    let told = |door: &Path| {
        let mut start = home.hook(&ada, &room, &["start", "--query", "gull ledger"]);
        start.env(hook::REPLY_VIEW_VAR, "whole").env(DOOR_VAR, door);
        let shown = ranked(&start);
        let line = shown.lines().find(|line| line.starts_with(&turn));
        let line = line.unwrap_or_else(|| panic!("{shown}"));
        let words = line.split_once(&format!(": asked: {asked}; "));
        words.unwrap_or_else(|| panic!("{line}")).1.to_owned()
    };
    assert_eq!(told(&home.seats), format!("said last: {answer}"));
    let refused = |call: &Value| (call["verb"] == "talk.read.turn").then(unavailable);
    let between = Between::new(&home.seats, refused);
    let not_known = "what was said last is not known: the turn was not read whole";
    assert_eq!(told(&between.door), not_known);
}
