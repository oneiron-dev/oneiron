//! Row checkin-reversible-work-never-asks, in a real vault: notes, tasks and talk run on the Gate of a rooted vault,
//! through the base host. An agent just let in, given its powers by name (no role, no mode row), writes a note, makes a
//! task and posts a turn in a room, and nobody is asked. One row of the Owner's makes the same three wait. An act that
//! cannot be undone waits with no row at all.

use core_gate::core_body::part_a::memory::ERASE;
use core_gate::core_body::part_a::scope::{ADD_TO_ROOM, History, MAKE_ROOM, Nothing, RoomAdd};
use core_gate::core_body::part_b::grant::{SHOW, Shown};
use core_gate::core_body::part_b::machine::NAME_AGENT;
use core_gate::types::{CallAnswer, ReceiptEnd};
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, Reach, powers::READ};
use core_pack_api::rows::memory::Source;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;
use host_home as _;
use pack_notes::forms::NoteSeen;
use pack_talk::forms::{End, PartArgs, PostArgs, Posted, ReadTurnArgs, TurnPlacing, TurnRead};
use pack_tasks::forms::TaskSeen;
use proofs_host::{Build, LetIn, Vault, decode, done};
use serde::Serialize;

const NOTE: Name = pack_notes::verbs::CREATE;
const TASK: Name = pack_tasks::verbs::CREATE;
const TURN: Name = pack_talk::verbs::TURN_POST;
/// Check-in's kind of one stored mode row.
const MODE_ROW: Name = Name::new("checkin.mode_row");

fn place() -> Place {
    let world = Id::of(Purpose::new("host-home.agent_with_no_role"), &[b"garden"]);
    Place::whole_world(world)
}

fn at_the_place<T: Serialize>(args: &T) -> ActInput {
    let args = postcard::to_allocvec(args).expect("plain data");
    ActInput {
        place: Some(place()),
        args,
        ..ActInput::default()
    }
}

struct Garden {
    vault: Vault,
    room: Id,
    /// The room's last turn, which the next one follows.
    head: Option<Id>,
}

impl Garden {
    /// A rooted vault with the three packs installed and a room. No mode row is written.
    fn new() -> Garden {
        let build = Build::default()
            .with_pack(pack_notes::declaration(), pack_notes::body())
            .with_pack(pack_tasks::declaration(), pack_tasks::body())
            .with_pack(pack_talk::declaration(), pack_talk::body());
        let mut vault = Vault::open(build);
        for pack in [
            pack_notes::declaration(),
            pack_tasks::declaration(),
            pack_talk::declaration(),
        ] {
            vault.install(&pack);
        }
        let made = vault.owner_frame(MAKE_ROOM, at_the_place(&Nothing), place());
        let room = decode(&done(made, &MAKE_ROOM).0);
        Garden {
            vault,
            room,
            head: None,
        }
    }

    /// The Owner lets an agent in as anyone would: this machine named for it, the room opened to it, and one Grant of
    /// `powers` by name at the place, with no role.
    fn let_an_agent_in(&mut self, label: &str, powers: &[Name]) -> LetIn {
        let agent = self.vault.let_in_agent(label, None);
        let named = (
            agent.person.0,
            self.vault.host().gate().machine(),
            None::<Id>,
        );
        let named = self.vault.owner_answer(NAME_AGENT, &named, place());
        self.vault.done_or_confirmed(named, &NAME_AGENT);
        let add = RoomAdd {
            room: self.room,
            who: agent.person.0,
            history: History::Full,
            role: None,
        };
        let added = self
            .vault
            .owner_frame(ADD_TO_ROOM, at_the_place(&add), place());
        self.vault.done_or_confirmed(added, &ADD_TO_ROOM);
        self.vault.give(
            Holder::person(agent.person),
            None,
            powers,
            Reach::At(place()),
        );
        agent
    }

    /// The agent writes a note, makes a task and posts a turn in the room: the Gate's three answers as they are.
    fn three_acts(&mut self, agent: &LetIn, words: &str) -> [(Name, CallAnswer); 3] {
        let note = pack_notes::forms::CreateArgs {
            kind: "observation".into(),
            title: words.into(),
            text: format!("Seen in the garden: {words}."),
            tags: vec![],
            about: vec![],
            overrides: Default::default(),
            source: Source::Observed,
            written_from: vec![],
            origin: None,
        };
        let task = pack_tasks::forms::CreateArgs::line(words);
        let turn = PostArgs {
            placing: TurnPlacing {
                room: self.room,
                thread: None,
                head: self.head,
                answers: None,
                addressed: vec![],
                once_for: None,
                continues: None,
                regenerates: None,
                started_session: None,
            },
            parts: vec![PartArgs {
                text: words.into(),
                quote: None,
            }],
            end: End::Complete,
            level: None,
        };
        let vault = &mut self.vault;
        [
            (NOTE, vault.call_as(&agent.key, NOTE, &note, place())),
            (TASK, vault.call_as(&agent.key, TASK, &task, place())),
            (
                TURN,
                vault.call(Some(agent.key), TURN, at_the_place(&turn), place()),
            ),
        ]
    }

    /// The three acts are done at once, each the agent's own, no ask is left behind, and the Owner reads what each one
    /// wrote. Gives the note's row, by which it is erased.
    fn three_done(&mut self, agent: &LetIn, words: &str) -> RowKey {
        let asks = self.vault.open_asks().len();
        let [note, task, turn] = self.three_acts(agent, words).map(|(verb, answer)| {
            let (output, receipt) = done(answer, &verb);
            assert_eq!(
                receipt.actor,
                Holder::person(agent.person),
                "{verb} is the agent's own act"
            );
            assert_eq!(receipt.end, ReceiptEnd::Applied, "{verb}");
            output
        });
        assert_eq!(
            self.vault.open_asks().len(),
            asks,
            "nobody was asked about {words}"
        );

        let by = agent.person.0;
        let created: pack_notes::forms::Created = decode(&note);
        let every = pack_notes::forms::ListArgs::default();
        let notes: Vec<NoteSeen> = self.vault.owner(pack_notes::verbs::LIST, &every, place());
        let note = notes
            .into_iter()
            .find(|n| n.note == created.note)
            .expect("the note");
        assert_eq!((note.title.as_str(), note.writer), (words, by));
        let created: pack_tasks::forms::Created = decode(&task);
        let task = pack_tasks::forms::TaskRef { task: created.task };
        let task: TaskSeen = self.vault.owner(pack_tasks::verbs::GET, &task, place());
        assert_eq!((task.line.as_str(), task.owner), (words, Some(by)));
        let posted: Posted = decode(&turn);
        let turn = ReadTurnArgs {
            room: self.room,
            turn: posted.turn,
        };
        let turn: TurnRead = self
            .vault
            .owner(pack_talk::verbs::READ_TURN, &turn, place());
        let turn = turn.turn.expect("the turn");
        let said: Vec<_> = turn
            .messages
            .iter()
            .filter_map(|m| m.text.as_deref())
            .collect();
        assert_eq!((said, turn.row.author), (vec![words], by));
        self.head = posted.head;
        note.key
    }

    /// The Check-in rows the vault holds, by the scan of its stored rows.
    fn mode_rows(&mut self) -> usize {
        let stored = self.vault.stored_rows();
        self.vault.reopen();
        stored
            .iter()
            .filter(|(key, _)| key.table == MODE_ROW)
            .count()
    }
}

/// The promise, and what it leaves gated. The agent holds one Grant, by name and with no role, and the vault holds no
/// mode row: its note, its task and its turn are done at once and no ask opens. The erase of its own note, which it
/// also holds the power for, waits for the Owner: an erase is a guarded act.
#[test]
fn an_agent_with_no_role_and_no_mode_row_writes_a_note_a_task_and_a_turn_with_no_ask() {
    let mut garden = Garden::new();
    let agent = garden.let_an_agent_in(
        "gardener",
        &[NOTE, TASK, pack_talk::powers::POST, READ, ERASE],
    );
    let shown: Shown = garden.vault.owner(SHOW, &(), place());
    let its_grants = shown
        .grants
        .iter()
        .filter(|(g, _)| g.holder == Holder::person(agent.person));
    assert_eq!(
        its_grants.map(|(g, _)| g.role.clone()).collect::<Vec<_>>(),
        [None],
        "one Grant, no role"
    );
    assert_eq!(garden.mode_rows(), 0, "no mode row stands");
    assert!(garden.vault.open_asks().is_empty());

    let note = garden.three_done(&agent, "the pear by the wall flowers early");
    assert_eq!(garden.mode_rows(), 0, "and none was needed");
    assert!(garden.vault.open_asks().is_empty(), "no ask at all");

    let erase = garden
        .vault
        .call(Some(agent.key), ERASE, at_the_place(&note), place());
    assert!(
        matches!(erase, CallAnswer::Held { .. }),
        "an erase waits: {erase:?}"
    );
    assert_eq!(garden.vault.open_asks().len(), 1, "for the Owner's word");
}

/// Always ask is one row away. The Owner's row holds the same three acts of the same agent, and each ask is before him
/// at once: another agent that holds the same powers with no role is not asked about them, nor held by the row. With
/// the row taken back the three are done at once again.
#[test]
fn one_mode_row_makes_the_same_three_acts_wait_and_taken_back_lets_them_go() {
    let mut garden = Garden::new();
    let powers = [NOTE, TASK, pack_talk::powers::POST, READ];
    let agent = garden.let_an_agent_in("gardener", &powers);
    let other = garden.let_an_agent_in("neighbour", &powers);

    let row = garden.vault.always_ask_for_reversible_work_of(agent.person);
    assert_eq!(garden.mode_rows(), 1, "one row");
    for (verb, answer) in garden.three_acts(&agent, "the hedge needs a cut") {
        assert!(
            matches!(answer, CallAnswer::Held { .. }),
            "{verb} waits under the row: {answer:?}"
        );
    }
    let asks = garden.vault.open_asks();
    let asked: Vec<_> = asks
        .iter()
        .map(|ask| (ask.asker, ask.verb.clone()))
        .collect();
    for verb in [NOTE, TASK, TURN] {
        assert!(
            asked.contains(&(agent.person, Some(verb.clone()))),
            "{verb} is before the Owner: {asks:?}"
        );
    }
    assert_eq!(asks.len(), 3);
    garden.three_done(&other, "the neighbour's gate stands open");

    garden.vault.take_back_mode_row(row);
    garden.three_done(&agent, "the hedge is cut");
}
