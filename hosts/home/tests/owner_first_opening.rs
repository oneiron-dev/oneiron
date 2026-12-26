//! The Owner's words come first in the opening a resident really sees: the linked program's `hook start`, in a room of
//! a disposable vault, with a stand-in for whatever runs between a start and its end.
#[path = "../src/native/lead_start.rs"]
mod lead_start;

use core_gate::core_body::part_a::scope::{ADD_TO_ROOM, History, MAKE_ROOM, Nothing, RoomAdd};
use core_gate::{CallId, CallReq};
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::scope::Place;
use host_home::linked::linked;
use host_node::{door, hook};
use lead_start::{Input, open};
use pack_talk::forms::{
    CARRIED_WORDS, End, PartArgs, PostArgs, Posted, ReadRoomArgs, RoomOrder, RoomPageWithSources,
    TurnPlacing,
};
use pack_talk::kept_forms::message_row_key;
use pack_talk::verbs;
use proofs_host::program::{Seat, fed, in_a_home_of_its_own, program, read, said, text};
use proofs_host::seats::{Served, at_a_door};
use proofs_host::{Build, Vault, decode, done, frame};
use serde_json::{Value, json};
use std::path::Path;
use std::process::Command;

const HEAD: &str = "Owner's words since your last turn:";
const ANSWERS: &str = "the answers to your asks and requests (";
const POST: &str = "talk.turn.post";
const READ: &str = "talk.read.turn";

/// The two views of a start: the one it has with nothing set, which shows the vault's short numbers, and full ids.
const VIEWS: [Option<&str>; 2] = [None, Some("whole")];

/// A test in a process of its own: the log its host writes stays off the test's line.
fn apart(name: &str, test: impl FnOnce()) {
    in_a_home_of_its_own(module_path!(), name, |_| test());
}

struct Desk {
    home: Served,
    /// The view its starts are asked for.
    view: Option<&'static str>,
    lead: Seat,
    other: Seat,
    /// Carries what the Owner says on his phone.
    relay: Seat,
    room: Value,
}

impl Desk {
    fn of(packs: &str, view: Option<&'static str>) -> Desk {
        let home = Served::with(linked, packs);
        home.never_ask();
        let [lead, other, relay] = ["lead", "other", "relay"].map(|label| home.seat(label));
        home.member(&lead);
        home.member(&other);
        let room = home.room(&[&lead, &other, &relay]);
        Desk {
            home,
            view,
            lead,
            other,
            relay,
            room,
        }
    }

    /// The arguments of a finished turn after the room's newest, in one message for each of `parts`.
    fn turn(&self, parts: &[&str], to: &[&Value], answers: &Value) -> Value {
        let to: Vec<_> = to.iter().map(|who| json!({"Person": who})).collect();
        let parts = parts
            .iter()
            .map(|part| json!({"text": part, "quote": null}));
        let mut turn = self.home.post(&self.room, "", json!(to));
        turn["parts"] = parts.collect();
        turn["placing"]["answers"] = answers.clone();
        turn
    }

    /// The Owner speaks to the room.
    fn says(&self, parts: &[&str]) -> Value {
        self.home.owner(POST, self.turn(parts, &[], &Value::Null))
    }

    /// The Owner speaks on his phone, and the relay he bound carries it into the room.
    fn carries(&self, words: &str) -> Value {
        let (home, say) = (&self.home, "talk.relay.say");
        let ends = json!({"Delegate": {"ends": home.machine.now() + 60_000}});
        let grant = home.give_at(&home.place, self.relay.holder(), &[say], ends);
        let bind =
            json!({"grant": grant, "room": self.room, "lead": self.lead.id, "route": "phone"});
        let binding = &home.owner("talk.relay.bind", bind)["binding"];
        let source = json!({"route": "phone", "id": "one", "at": 1});
        let args = json!({"binding": binding, "room": self.room, "source": source, "text": words});
        home.by(&self.relay, say, args)
    }

    fn command(&self, seat: &Seat, args: &[&str]) -> Command {
        let mut command = self.home.hook(seat, &self.room, args);
        command.envs(self.view.map(|view| (hook::REPLY_VIEW_VAR, view)));
        command
    }

    /// A hook of a seat's harness: what it prints. It complains of nothing.
    fn hook(&self, seat: &Seat, args: &[&str], event: &Value) -> String {
        let ended = fed(&mut self.command(seat, args), event.to_string().as_bytes());
        assert!(ended.stderr.is_empty(), "{args:?}: {ended:?}");
        said(ended)
    }

    fn start(&self, session: &str) -> String {
        let event = json!({"session_id": session, "prompt": "ferns"});
        self.hook(&self.lead, &["start"], &event)
    }

    fn end(&self, session: &str) {
        let event = json!({"session_id": session, "asked": "ferns", "said": "done"});
        let kept = self.hook(&self.lead, &["end"], &event);
        assert!(kept.starts_with("kept turn "), "{kept}");
    }

    /// A start at a door where the Owner says `words` once the start has read the room, just before it opens its turn
    /// there.
    fn start_while(&self, session: &str, words: &str) -> (String, Value) {
        let mut raced = None;
        let between = |request: &Value| {
            if raced.is_none() && request.to_string().contains(POST) {
                raced = Some(self.says(&[words]));
            }
            Some(self.home.passes_on(request))
        };
        let event = json!({"session_id": session, "prompt": "ferns"}).to_string();
        let mut start = self.command(&self.lead, &["start"]);
        let run = |door: &Path| said(fed(start.env(door::DOOR_VAR, door), event.as_bytes()));
        let shown = at_a_door(self.home.machine.folder(), between, run);
        (shown, raced.expect("the start opened a turn"))
    }

    /// Turns of the room as the lead reads them.
    fn read(&self, rows: usize, order: &str) -> Vec<Value> {
        let read = json!({"room": self.room, "rows": rows, "order": order});
        let mut page = self.home.by(&self.lead, "talk.read.room", read);
        serde_json::from_value(page["turns"].take()).unwrap()
    }

    /// What the newest opening in the room says. (A turn of the same moment can stand after it.)
    fn opening(&self) -> String {
        let turns = self.read(4, "NewestFirst");
        let mut texts = turns.iter().map(|t| text(&t["messages"][0]["text"]));
        let opening = texts.find(|text| text.starts_with(hook::OPENED));
        opening.unwrap().into()
    }

    /// The call by which the start's own map reads the block again: on the part's line, or in the whole map it left.
    fn block_call(&self, start: &str) -> String {
        const AGAIN: &str = "; read it again: ";
        let part = |map: &str| {
            let mut lines = map.lines().filter(|l| l.starts_with("start part "));
            let part = lines.find(|l| l.contains("the Owner's words since your last turn"));
            part.filter(|l| l.contains(AGAIN)).map(str::to_owned)
        };
        let whole = || std::fs::read_to_string(self.lead.folder.join("start-map")).unwrap();
        let part = part(start).or_else(|| part(&whole()));
        call_after(&part.expect("a part of its own"), AGAIN)
    }

    /// Runs a call as a start prints it, with the seat's own key.
    fn follow(&self, call: &str) -> Value {
        let (verb, args) = call.split_once(' ').unwrap();
        let args = serde_json::from_str(args).unwrap();
        self.home.by(&self.lead, verb, args)
    }

    /// What the desk's starts show for `id`, which this read of the lead's gives: the id, or the vault's number for it.
    fn shown(&self, id: &Value, verb: &str, args: Value) -> String {
        match self.view {
            Some(_) => text(id).to_owned(),
            None => self.home.number(&self.lead, id, verb, args),
        }
    }

    fn shown_room(&self) -> String {
        self.shown(&self.room, "scope.read_rooms", Value::Null)
    }

    /// The same for a turn, or for its author.
    fn shown_of(&self, turn: &str, id: &Value) -> String {
        self.shown(id, READ, json!({"room": self.room, "turn": turn}))
    }

    fn shown_turn(&self, turn: &str) -> String {
        self.shown_of(turn, &json!(turn))
    }

    /// The turns the block names, in its order, each by its id: what a start shows for it reads it. None when the start
    /// has no block.
    fn named(&self, start: &str) -> Vec<String> {
        let Some((_, block)) = start.split_once(&format!("{HEAD}\n")) else {
            return Vec::new();
        };
        let mine = |line: &&str| line.starts_with("- turn ") || line.starts_with("  | ");
        let turns = block.lines().take_while(mine);
        let turns = turns.filter_map(|line| line.strip_prefix("- turn ")?.split(' ').next());
        let read = |turn: &str| {
            assert_eq!(turn.len() > 32, self.view.is_some(), "{start}");
            let args = json!({"room": self.room, "turn": turn});
            id(&self.home.by(&self.lead, READ, args)["turn"]).to_owned()
        };
        turns.map(read).collect()
    }

    /// Lets the vault's clock go on, or stand: a turn may be written in the moment of the one before it.
    fn later(&self, moves: bool) {
        self.home.machine.later(u64::from(moves));
    }
}

fn id(turn: &Value) -> &str {
    text(&turn["turn"])
}

fn ids<'a>(turns: impl IntoIterator<Item = &'a Value>) -> Vec<&'a str> {
    turns.into_iter().map(id).collect()
}

/// The first call after `mark` in `text`, as it is run: its verb and the one JSON object after it.
fn call_after(text: &str, mark: &str) -> String {
    let (_, call) = text.split_once(mark).expect(text);
    let (verb, args) = call.split_once(' ').unwrap();
    let mut read = serde_json::Deserializer::from_str(args).into_iter::<Value>();
    format!("{verb} {}", read.next().unwrap().unwrap())
}

#[test]
fn owner_first_opening() {
    apart("owner_first_opening", || {
        for (view, moves) in VIEWS.into_iter().zip([true, false]) {
            words_until_a_turn_has_ended(&Desk::of("notes talk", view), moves);
        }
    });
}

fn words_until_a_turn_has_ended(d: &Desk, moves: bool) {
    let (home, owner) = (&d.home, d.home.first_person());
    let title = "ASK-FROM-THE-BINDERY-20261201.md, an ask to you from the bindery, \
                 dated 2026-12-01, carried in at the move:";
    d.says(&[&format!("{title}\n\nMay we keep the old spine?")]);
    d.later(moves);
    home.note("observation", "the ferns", "ferns want shade", &[]);
    let ask = d.turn(&["Which colour?"], &[owner], &Value::Null);
    let ask = home.by(&d.lead, POST, ask);
    let mut before = Vec::new();
    let mut says = |parts: &[&str]| {
        d.later(moves);
        before.push(d.says(parts));
    };
    says(&["Water the moss.\n\n  Twice.", "Then rest."]);
    says(&["The same words"]);
    says(&["The same words"]);
    d.later(moves);
    let carried = d.carries("From the garden.\nAll of it.");
    before.push(carried.clone());
    // To someone else, by the lead itself, and by another member: none of these is the Owner's word to the lead.
    d.later(moves);
    let elsewhere = d.turn(&["Not for you"], &[&d.other.id], &Value::Null);
    home.owner(POST, elsewhere);
    let mine = d.turn(&["A plain turn of mine"], &[], &Value::Null);
    home.by(&d.lead, POST, mine);
    let member = d.turn(&["A member's word"], &[], &Value::Null);
    home.by(&d.other, POST, member);
    d.later(moves);
    let words = ["Blue.\nKeep the border."];
    let answer = d.turn(&words, &[&d.lead.id], &ask["messages"][0]);
    before.push(home.owner(POST, answer));
    // The room's own order: by time, then id.
    let sorted = |turns: &[Value]| -> Vec<String> {
        let turns = ids(turns);
        let room = d.read(256, "OldestFirst");
        let mut room = ids(&room);
        room.retain(|turn| turns.contains(turn));
        room.into_iter().map(str::to_owned).collect()
    };

    let labels = home.by(&d.lead, "people.read", Value::Null)["labels"].take();
    let label = |who: &Value| {
        let mut labels = labels.as_array().unwrap().iter();
        labels.find(|label| label[0] == *who).map(|l| text(&l[1]))
    };

    // A start, and one more before the first has ended: the same words, first of all, and all else as ever.
    d.later(moves);
    for session in ["one", "two"] {
        let start = d.start(session);
        assert!(start.starts_with(&format!("{HEAD}\n")), "{start}");
        assert_eq!(d.named(&start), sorted(&before), "{start}");
        let mut met = Vec::new();
        for turn in sorted(&before) {
            let (author, how) = if turn == id(&carried) {
                (&d.relay.id, "relayed (not Owner-signed)")
            } else {
                (owner, "direct")
            };
            // Beside a number stands the author's name, where the start first shows him.
            let mut by = d.shown_of(&turn, author);
            if let Some(name) = label(author).filter(|_| d.view.is_none() && !met.contains(&author))
            {
                by = format!("{name} ({by})");
            }
            met.push(author);
            let (turn, room) = (d.shown_turn(&turn), d.shown_room());
            let line = format!("- turn {turn} in room {room}, by {by}, {how}, at ");
            assert_eq!(start.matches(&line).count(), 1, "{line} in {start}");
        }
        let twice = "  | Water the moss.\n  | \n  |   Twice.\n  | Then rest.\n";
        let garden = format!("  | {CARRIED_WORDS}\n  | From the garden.\n  | All of it.\n");
        assert!(start.contains(twice) && start.contains(&garden), "{start}");
        // The answer stands whole in its own block too, after the ask from outside and before the recall.
        let parts = [
            HEAD,
            "- carried from outside the vault at your move",
            ANSWERS,
            "the vault recalls",
        ];
        let at: Vec<_> = parts.iter().map(|part| start.find(part).unwrap()).collect();
        assert!(at.is_sorted(), "{at:?} in {start}");
        let answer = "  | Blue.\n  | Keep the border.\n";
        assert_eq!(start.matches(answer).count(), 2, "{start}");
        let block = &start[at[0]..at[1]];
        for other in ["spine", "Not for you", "plain turn", "member's", "ferns"] {
            assert!(!block.contains(other), "{other}: {start}");
        }
        assert!(start[at[1]..at[2]].contains(title.split(',').next().unwrap()));
        assert!(start[at[3]..].contains("the ferns"), "{start}");
    }
    // While the turn runs the Owner says more, and the other lead starts and ends a turn of its own.
    d.later(moves);
    let ran = d.says(&["While you worked"]);
    d.later(moves);
    let theirs = json!({"session_id": "theirs", "prompt": "ferns"});
    let start = d.hook(&d.other, &["start"], &theirs);
    assert!(d.named(&start).iter().any(|t| t == id(&ran)), "{start}");
    let theirs = json!({"session_id": "theirs", "asked": "ferns", "said": "done"});
    d.hook(&d.other, &["end"], &theirs);
    d.later(moves);
    let all: Vec<Value> = before.iter().chain([&ran]).cloned().collect();
    // Whatever a start is asked, and by whichever line: a harness's with a prompt or none, the kit's own, which names
    // no session, and one with neither.
    let of_all = sorted(&all);
    assert_eq!(d.named(&d.start("three")), of_all);
    for (args, event) in [
        (&["start"][..], json!({"session_id": "unasked"})),
        (&["start", "--query", "moss"][..], Value::Null),
        (&["start", "--query", ""][..], Value::Null),
    ] {
        let start = d.hook(&d.lead, args, &event);
        assert!(start.starts_with(&format!("{HEAD}\n")), "{args:?}: {start}");
        assert_eq!(d.named(&start), of_all, "{args:?}: {start}");
    }
    // The second start's turn ends. What it showed is had; what came while it ran is not.
    d.later(moves);
    d.end("two");
    d.later(moves);
    let later = d.start("four");
    assert_eq!(d.named(&later), [id(&ran)], "{later}");
    assert!(!later.contains("The same words"), "{later}");
    d.end("four");
    // Nothing said: no block. The next arrival is shown alone, once a turn.
    d.later(moves);
    let silent = d.start("five");
    assert!(!silent.contains(HEAD), "{silent}");
    d.later(moves);
    let next = d.says(&["One more thing"]);
    d.later(moves);
    d.end("five");
    let arrival = d.start("six");
    assert_eq!(d.named(&arrival), [id(&next)], "{arrival}");
    d.end("six");
    d.later(moves);
    let last = d.says(&["And the kettle"]);
    d.later(moves);
    let arrival = d.hook(&d.lead, &["start", "--query", "ferns"], &Value::Null);
    assert_eq!(d.named(&arrival), [id(&last)], "{arrival}");
    // An end that names no session finds its turn by what it asked.
    let event = json!({"asked": "ferns", "said": "done"});
    let kept = d.hook(&d.lead, &["end"], &event);
    assert!(kept.starts_with("kept turn "), "{kept}");
    let silent = d.start("seven");
    assert!(!silent.contains(HEAD), "{silent}");
}

#[test]
fn a_backlog_is_shown_from_its_first_word_and_read_on_by_its_call() {
    let name = "a_backlog_is_shown_from_its_first_word_and_read_on_by_its_call";
    apart(name, || {
        for view in VIEWS {
            a_backlog(&Desk::of("notes talk", view));
        }
    });
}

fn a_backlog(d: &Desk) {
    let ask = d.turn(&["Which of them?"], &[d.home.first_person()], &Value::Null);
    let ask = d.home.by(&d.lead, POST, ask);
    let mut said: Vec<Value> = (0..90)
        .map(|n| {
            d.later(true);
            d.says(&[&format!("word {n}:\n{}end {n}", "leaf ".repeat(60))])
        })
        .collect();
    // The last is an answer too, so long that no start is whole with it: the first one shows it in the answers' block.
    d.later(true);
    let long = format!("{}the long word's end", "root ".repeat(4_000));
    let long = d.turn(&[&long], &[&d.lead.id], &ask["messages"][0]);
    said.push(d.home.owner(POST, long));
    let all = ids(&said);
    let ours = |page: &Value| -> Vec<String> {
        let turns = page["turns"].as_array().unwrap().iter().map(id);
        let ours = turns.filter(|turn| all.contains(turn));
        ours.map(str::to_owned).collect()
    };
    let (mut had, mut starts, mut cut) = (0, 0, 0);
    while had < all.len() {
        let session = format!("s{starts}");
        d.later(true);
        let start = d.start(&session);
        starts += 1;
        // Whole words from the first one owed, before anything but the start's own map (a short start has none).
        let shown = d.named(&start);
        let in_parts = start.starts_with("the start in parts: ");
        cut += usize::from(in_parts);
        // A page of short words leaves room for all else the start shows: a harness shows it whole.
        let long = start.contains("the long word's end\n");
        assert_eq!(in_parts, long, "{start}");
        assert!(in_parts || start.chars().count() <= 10_000, "{start}");
        let of_the_map =
            |l: &&str| l.starts_with("the start in parts: ") || l.starts_with("start part ");
        let mut content = start.lines().skip_while(of_the_map);
        assert_eq!(content.next(), Some(HEAD), "{start}");
        let few_left = had + shown.len() + 1 >= all.len();
        assert!(
            !shown.is_empty() && (shown.len() > 9 || few_left),
            "{start}"
        );
        assert_eq!(shown, all[had..had + shown.len()], "{start}");
        let count = |what: &str| start.matches(what).count();
        assert_eq!(count("  | word "), count("leaf end "), "{start}");
        // The block is a part that its own call reads again, from its first word on.
        if in_parts {
            let again = d.follow(&d.block_call(&start));
            if shown.len() == 1 {
                assert_eq!(id(&again["turn"]), shown[0]);
            } else {
                assert_eq!(ours(&again)[..shown.len()], shown);
            }
        }
        had += shown.len();
        let rest = &all[had..];
        const MORE: &str = " more of the Owner's words, ";
        if let (Some(first), Some(last)) = (rest.first(), rest.last()) {
            // It says where and how many wait and where they end; its call reads them in order to that end.
            let line = start.lines().find(|l| l.contains(MORE)).unwrap();
            let (room, count) = (d.shown_room(), rest.len());
            let owed = format!("- still owed in room {room}: {count}{MORE}");
            assert!(line.starts_with(&owed), "{line}");
            let [first, last] = [first, last].map(|turn| d.shown_turn(turn));
            let extent = format!("from turn {first} to turn {last};");
            assert!(line.contains(&extent), "{line}");
            let page = d.follow(&call_after(line, "oldest first: "));
            assert_eq!(ours(&page), rest, "{line}");
        } else {
            assert!(long && !start.contains(MORE), "{start}");
        }
        // Only what a start showed is had once its turn has ended.
        d.later(true);
        d.end(&session);
    }
    assert!(starts > 3 && cut == 2, "{starts} starts, {cut} in parts");
    assert!(!d.start("last").contains(HEAD));
}

#[test]
fn a_word_between_the_read_and_a_retried_post_stays_owed() {
    // With what the key folder keeps, and from the room alone.
    let ways = [(true, true), (true, false), (false, true), (false, false)];
    let name = "a_word_between_the_read_and_a_retried_post_stays_owed";
    apart(name, || {
        for (moves, kept) in ways {
            a_raced_word(&Desk::of("notes talk", None), moves, kept);
        }
    });
}

fn a_raced_word(d: &Desk, moves: bool, kept: bool) {
    let read = d.says(&["Before the start"]);
    d.later(moves);
    let (start, raced) = d.start_while("one", "Before its turn opens");
    assert_eq!(d.named(&start), [id(&read)], "{start}");
    let opening = d.opening();
    assert!(opening.contains(id(&read)), "{opening}");
    assert!(!opening.contains(id(&raced)), "{opening}");
    d.later(moves);
    d.end("one");
    if !kept {
        std::fs::remove_dir_all(d.lead.folder.join("rooms-owner-words")).unwrap();
    }
    d.later(moves);
    let next = d.start("two");
    assert_eq!(d.named(&next), [id(&raced)], "{next}");
    d.end("two");
    assert!(!d.start("three").contains(HEAD));
}

#[test]
fn a_word_the_owner_had_not_ended_is_shown_once_it_has() {
    let name = "a_word_the_owner_had_not_ended_is_shown_once_it_has";
    apart(name, || a_word_ended_later(&Desk::of("notes talk", None)));
}

fn a_word_ended_later(d: &Desk) {
    let mut begun = d.turn(&["As I was saying"], &[], &Value::Null);
    begun["end"] = json!("Incomplete");
    let begun = d.home.owner(POST, begun);
    d.later(true);
    assert!(!d.start("one").contains(HEAD));
    d.later(true);
    d.end("one");
    d.later(true);
    let mut more = d.turn(&["water the moss"], &[], &Value::Null);
    more["placing"]["continues"] = begun["turn"].clone();
    d.home.owner(POST, more);
    let start = d.start("two");
    assert_eq!(d.named(&start), [id(&begun)], "{start}");
    let whole = "  | As I was saying\n  | water the moss\n";
    assert!(start.contains(whole), "{start}");
    d.later(true);
    d.end("two");
    assert!(!d.start("three").contains(HEAD));
}

#[test]
fn on_a_board_the_cap_wins_and_the_word_it_cuts_stays_owed() {
    let name = "on_a_board_the_cap_wins_and_the_word_it_cuts_stays_owed";
    apart(name, || {
        for view in VIEWS {
            a_small_cap(&Desk::of("notes talk board", view));
        }
    });
}

fn a_small_cap(d: &Desk) {
    let set = |key: &str, n: u64| d.home.set(key, json!({ "Int": n }));
    // Ranking that takes too long on a busy machine is told in a line before all content.
    set("board.start.rank_ms", 5_000);
    let ask = d.turn(&["And then?"], &[d.home.first_person()], &Value::Null);
    let ask = d.home.by(&d.lead, POST, ask);
    d.later(true);
    let short = d.says(&["Water the moss"]);
    d.later(true);
    // It answers the lead too, whose answers a start names on their own.
    let words = format!("Read this: {}to its end", "leaf ".repeat(600));
    let long = d.turn(&[&words], &[&d.lead.id], &ask["messages"][0]);
    let long = d.home.owner(POST, long);
    d.later(true);
    let after = d.says(&["Short again"]);
    set("board.start.bytes", 1_500);
    d.later(true);
    let cut = d.start("one");
    assert!(cut.len() <= 1_500, "{cut}");
    assert!(cut.starts_with(&format!("{HEAD}\n")), "{cut}");
    // In order: the word after the one that does not fit waits with it. Each is named by the call that reads it, once.
    assert_eq!(d.named(&cut), [id(&short)], "{cut}");
    let args = json!({"room": d.shown_room(), "turn": d.shown_turn(id(&long))});
    let read = format!("{READ} {args}\n");
    assert_eq!(cut.matches(&read).count(), 1, "{cut}");
    let (_, rest) = cut.split_once("talk.read.room ").expect(&cut);
    let rest = rest.lines().next().unwrap();
    let rest = d.follow(&format!("talk.read.room {rest}"));
    assert_eq!(
        ids(rest["turns"].as_array().unwrap()),
        [id(&after)],
        "{cut}"
    );
    let opening = d.opening();
    assert!(opening.contains(id(&short)), "{opening}");
    assert!(!opening.contains(id(&long)), "{opening}");
    d.later(true);
    d.end("one");
    set("board.start.bytes", 327_680);
    d.later(true);
    let next = d.start("two");
    assert!(next.starts_with(&format!("{HEAD}\n")), "{next}");
    assert_eq!(d.named(&next), [id(&long), id(&after)], "{next}");
    assert_eq!(next.matches("leaf to its end\n").count(), 2, "{next}");
    d.later(true);
    d.end("two");
    d.later(true);
    assert!(!d.start("three").contains(HEAD));
}

/// A native lead is given the same start. It is told what the start left, and it reads the words shown again before a
/// step: one that is gone by then is not told on.
#[test]
fn a_native_lead_is_given_the_words_and_reads_them_again() {
    let name = "a_native_lead_is_given_the_words_and_reads_them_again";
    // Its start is asked for full ids by itself.
    apart(name, || {
        a_native_lead(&Desk::of("notes talk board", Some("whole")))
    });
}

fn a_native_lead(d: &Desk) {
    let set = |key: &str, n: u64| d.home.set(key, json!({ "Int": n }));
    set("board.start.rank_ms", 5_000);
    set("board.start.bytes", 1_500);
    let short = d.says(&["Water the moss"]);
    d.later(true);
    let long = d.says(&[&format!("Read this: {}to its end", "leaf ".repeat(600))]);
    let (program, place) = (program(), d.home.place.to_string());
    let input = Input {
        program: &program,
        door: &d.home.seats,
        key: &d.lead.folder,
        person: text(&d.lead.id),
        place: &place,
        room: text(&d.room),
        session: "native",
        wake: "ferns",
        model: "paper",
        system: "Use the evidence.",
        steps: "",
        prior: None,
        compact: false,
        window: usize::MAX,
        reserve: 0,
        measure: |system, data| system.len() + data.len(),
    };
    let opened = open(&input).unwrap();
    let (_, data) = opened.input(&input).unwrap();
    assert!(data.starts_with(&format!("{HEAD}\n")), "{data}");
    assert_eq!(d.named(&data), [id(&short)], "{data}");
    let call = json!({"room": d.room, "turn": long["turn"]});
    let call = format!("{READ} {call}\n");
    assert_eq!(data.matches(&call).count(), 1, "{data}");
    let message = [&d.room, &short["turn"], &short["messages"][0]].map(read);
    let [room, turn, message] = message;
    let gone = json!(message_row_key(room, turn, message));
    d.home.owner("memory.erase", gone);
    assert!(opened.input(&input).is_err());
}

/// A start reads its room among other calls. That run of reads must tell of the Owner what one call alone tells.
#[test]
fn a_batched_read_names_the_same_word_sources_as_a_single_call() {
    let place = Place::whole_world(Id::of(Purpose::new("owner.first.test"), &[b"place"]));
    let talk = Build::default().with_pack(pack_talk::declaration(), pack_talk::body());
    let mut v = Vault::open_hosted(talk);
    v.install(&pack_talk::declaration());
    v.never_ask_for_reversible_work();
    let act = |args: Vec<u8>| ActInput {
        place: Some(place),
        args,
        ..ActInput::default()
    };
    let made = act(postcard::to_allocvec(&Nothing).unwrap());
    let room: Id = decode(&done(v.owner_frame(MAKE_ROOM, made, place), &MAKE_ROOM).0);
    let lead = v.let_in_by_account("Lead", Some(place));
    let add = RoomAdd {
        room,
        who: lead.0,
        history: History::Full,
        role: None,
    };
    let add = act(postcard::to_allocvec(&add).unwrap());
    let added = v.owner_frame(ADD_TO_ROOM, add, place);
    v.done_or_confirmed(added, &ADD_TO_ROOM);
    let mut head = None;
    let said = ["Water the moss", "Then rest"].map(|text| {
        let post = PostArgs {
            placing: TurnPlacing {
                room,
                head,
                thread: None,
                answers: None,
                addressed: Vec::new(),
                once_for: None,
                continues: None,
                regenerates: None,
                started_session: None,
            },
            parts: vec![PartArgs {
                text: text.into(),
                quote: None,
            }],
            end: End::Complete,
            level: None,
        };
        let post = act(postcard::to_allocvec(&post).unwrap());
        let answer = v.owner_frame(verbs::TURN_POST, post, place);
        let posted: Posted = decode(&done(answer, &verbs::TURN_POST).0);
        head = posted.head;
        v.machine.later(1);
        posted.turn
    });
    let reads = [RoomOrder::OldestFirst, RoomOrder::NewestFirst].map(|order| ReadRoomArgs {
        room,
        after: None,
        rows: None,
        order: Some(order),
        limit: None,
    });
    let page = |answer| decode::<RoomPageWithSources>(&done(answer, &verbs::READ_ROOM).0);
    let single = reads.map(|args| page(v.signed_in(lead, verbs::READ_ROOM, &args, place)));
    let requests = reads.map(|args| {
        let input = frame(postcard::to_allocvec(&args).unwrap());
        let call = CallId::of(&[b"batched", &input]);
        let challenge = v.host().challenge(call);
        let account = proofs_host::host_account("Lead");
        let gate = v.host().gate();
        CallReq {
            call,
            verb: verbs::READ_ROOM,
            presented: gate.vouch_for_sign_in(&challenge, lead, account).unwrap(),
            place,
            for_whom: None,
            input,
        }
    });
    let batched = v.host().recall_reads(&requests, &|_, _| || {}).unwrap();
    let batched: Vec<_> = batched.into_iter().map(page).collect();
    assert_eq!(batched, single);
    let sources = |page: &RoomPageWithSources| -> Vec<Id> {
        page.word_sources.iter().map(|source| source.turn).collect()
    };
    assert_eq!(sources(&batched[0]), said);
    assert_eq!(sources(&batched[1]), [said[1], said[0]]);
}
