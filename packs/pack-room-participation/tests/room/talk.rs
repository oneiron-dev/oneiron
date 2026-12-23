//! The pack beside the real `talk`: what its four bodies that read a turn read of the rows `talk` keeps. A room's turns
//! are posted through `talk`'s own verb in a real vault. A private thread's turn is made with the functions `talk`'s
//! post makes one with; that such a post lands is proved by `talk`'s own tests. The core runs `room.heard` for neither
//! yet (need ROOM-N3): the entry is handed the rows.

use crate::{agent, home, own_acts, owner, write_as};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::conversation::{TABLE_TURN, TurnBody, TurnId, turn_key};
use core_pack_api::rows::scope::{Axis, Moment, Place, level};
use core_pack_api::rows::store::{Draft, KindDecl, ReaderRule, Row, RowKey, Shape};
use core_pack_api::{Declaration, HeardChange, HeardChanges, HeardHow};
use pack_room_participation::forms::{
    AwaitedSeen, ClaimArgs, OfferPostArgs, OnceFor, OnceScope, TurnPlacing, Wakes, Who, WhoArgs,
};
use pack_room_participation::leans_on::TALK_TURN;
use pack_room_participation::{StampedTurn, body, declaration, keys, stamped_turn, verbs, words};
use pack_talk::forms::{Addressed, End, PartArgs, PostArgs, Posted, Turn};
use pack_talk::kept_forms::{conversation_of, turn_body, turn_row_key};
use pack_talk::verbs::TURN_POST;
use proofs_host::models::{BodyAlone, Rows, call_of_a_person, encode, id, stamp};
use proofs_host::{Build, KeyHandle, LetIn, Steered, Steps, Vault, decode};
use std::collections::BTreeMap;

/// The real `talk`. Beside its own kinds its declaration here holds the kind this pack hears, which `talk` does not
/// declare: no vault opens with a pack that hears a kind nobody declares. Its body is its own and writes no row of it.
fn talk() -> (Declaration, Steered) {
    let mut talk = pack_talk::declaration();
    let heard = KindDecl::new(TALK_TURN, TALK_TURN, Shape::Table);
    talk.kinds.push(heard.read_by(ReaderRule::AnyoneInThePlace));
    let body = Steered::pinned(talk.pin(), pack_talk::body(), Steps::default());
    (talk, body)
}

/// A vault where the real `talk` and this pack are in force, and a room of the Owner's with one agent in it.
struct Scene {
    vault: Vault,
    room: Id,
    agent: LetIn,
}

impl Scene {
    fn open() -> Scene {
        let (talk, its_body) = talk();
        let build = Build::default()
            .with_pack(talk, its_body)
            .with_pack(pack_tasks::declaration(), pack_tasks::body())
            .with_pack(declaration(), body());
        let packs = build.compiled.clone();
        let mut vault = Vault::open(build);
        for pack in &packs {
            vault.install(pack);
        }
        let agent = agent(&mut vault, "an agent");
        let room = vault.make_room(home(), &[agent.person]);
        Scene { vault, room, agent }
    }

    /// On the trunk after `head`, addressed to the agent.
    fn to_the_agent(&self, head: Option<Id>) -> TurnPlacing {
        TurnPlacing {
            room: self.room,
            thread: None,
            head,
            answers: None,
            addressed: vec![Addressed::Person(self.agent.person.0)],
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        }
    }

    /// The Owner's turn there: its id.
    fn post(&mut self, placing: TurnPlacing) -> Id {
        let posted: Posted = owner(&mut self.vault, TURN_POST, &said(placing));
        posted.turn
    }

    /// A trunk turn of the Owner's to the agent, and the first reply in its thread.
    fn a_trunk_turn_and_its_reply(&mut self) -> (Id, Id) {
        let trunk = self.post(self.to_the_agent(None));
        let in_its_thread = TurnPlacing {
            thread: Some(trunk),
            ..self.to_the_agent(Some(trunk))
        };
        (trunk, self.post(in_its_thread))
    }

    /// The rows `talk` keeps of these turns, as the vault stores them.
    fn stored(&mut self, turns: &[Id]) -> Vec<(RowKey, Row)> {
        let rows: BTreeMap<_, _> = self.vault.rows_and_reopen().into_iter().collect();
        let keys = turns.iter().map(|turn| turn_row_key(self.room, *turn));
        keys.map(|key| (key.clone(), rows[&key].clone())).collect()
    }

    /// The agent's claim of the line of `turn`.
    fn claim(&mut self, turn: Id) -> Result<(), Refusal> {
        let claim = ClaimArgs {
            room: self.room,
            thread: None,
            turn: turn_row_key(self.room, turn),
            agent: self.agent.person.0,
        };
        write_as(&mut self.vault, &self.agent, verbs::CLAIM, &claim)
    }

    /// The agent's card for the thread of `turn`, as one of the room `of`.
    fn card(&mut self, of: Id, turn: Id) -> Result<(), Refusal> {
        let card = OfferPostArgs {
            room: of,
            thread: Some(turn),
            source: turn_row_key(self.room, turn),
            agent: self.agent.person.0,
            offers: "offers the tide tables".into(),
            artifact: None,
            share: 0,
            deadline: None,
        };
        write_as(&mut self.vault, &self.agent, verbs::OFFER_POST, &card)
    }

    /// `room.who` over `turns`, as `reader` (`None`: the Owner) is answered it.
    fn who(&mut self, reader: Option<KeyHandle>, turns: &[Id]) -> Who {
        let keys = turns.iter().map(|turn| turn_row_key(self.room, *turn));
        let asked = WhoArgs {
            room: self.room,
            thread: None,
            turns: keys.collect(),
        };
        self.vault.done_by(reader, verbs::WHO, &asked, home())
    }
}

/// A finished turn of one part there.
fn said(placing: TurnPlacing) -> PostArgs {
    let text = "Can you look at the pump?".into();
    PostArgs {
        placing,
        parts: vec![PartArgs { text, quote: None }],
        end: End::Complete,
        level: None,
    }
}

/// The core's row of a turn to an agent, as `talk`'s post plans and makes one.
fn planned(room: Id, thread: Option<Id>) -> TurnBody {
    let turn = Turn {
        room,
        session: id("a session"),
        author: id("an author"),
        at: Moment(1),
        follows: thread,
        thread,
        answers: None,
        addressed_to: vec![id("an agent")],
        once_for: None,
        regenerates: None,
        asks_again: None,
        started_session: None,
        end: End::Complete,
        mark: None,
    };
    turn_body(&turn, String::new(), level::PRIVATE).expect("plain data")
}

/// The turn `turn` of that body, as it stands at `place`.
fn standing(turn: Id, body: &TurnBody, place: Place) -> (RowKey, Row) {
    let key = turn_key(body.conversation, TurnId(turn));
    let draft = Draft::in_form(key, TABLE_TURN, place, body).expect("plain data");
    draft.stamped(&stamp("a post"))
}

/// What `room.heard` reads of `rows`, told of them as new ones, and what it answers. It writes nothing. A turn's key is
/// two ids, its conversation's and then its own: the turn is read under the second, never under the first.
fn heard(rows: &[(RowKey, Row)]) -> (Vec<StampedTurn>, Wakes) {
    let read = rows.iter().filter_map(|(key, row)| {
        let turn = stamped_turn(key, row)?;
        let conversation = conversation_of(turn.room).0;
        assert_ne!(turn.id, conversation);
        let ids = [conversation, turn.id];
        assert_eq!(key.key, ids.map(|id| id.to_stored()).concat());
        Some(turn)
    });
    let told_of = |(key, row): &(RowKey, Row)| HeardChange {
        key: key.clone(),
        kind: row.kind.clone(),
        how: HeardHow::Written,
    };
    let stretch = HeardChanges {
        changes: rows.iter().map(told_of).collect(),
        more: false,
    };
    let body = body();
    let cx = call_of_a_person(home(), 1, Default::default());
    let shown = Rows(rows.iter().cloned().collect());
    let alone = BodyAlone::new(&body, cx, shown, []);
    let answer = alone.call(&verbs::HEARD, encode(&stretch));
    let answer = answer.expect("no row stops the stretch");
    assert!(answer.batch.is_empty());
    (read.collect(), decode(&answer.output))
}

/// A room's turns as the real `talk` stores them, one on the trunk and one in its thread. `room.heard` reads each under
/// the turn's own id, with its room, its thread, its author and whom it addresses, and wakes nobody. `room.who`,
/// `room.claim` and `room.offer.post` read the same turn through the Gate. The core runs the entry for neither turn.
#[test]
fn room_heard_decodes_real_talk_turn_in_room() {
    let mut scene = Scene::open();
    let (trunk, reply) = scene.a_trunk_turn_and_its_reply();
    let ticked = scene.vault.ticks(8);
    assert_eq!(own_acts(&ticked, &verbs::HEARD), 0);

    let (room, agent) = (scene.room, scene.agent.person.0);
    let author = scene.vault.owner_person().0;
    let read = |id, thread| StampedTurn {
        id,
        room,
        thread,
        author,
        addressed_to: vec![agent],
    };
    let both = vec![read(trunk, None), read(reply, Some(trunk))];
    let told = Wakes { turns: 2, wakes: 0 };
    assert_eq!(heard(&scene.stored(&[trunk, reply])), (both, told));

    let awaited = |turn, holder| AwaitedSeen { turn, holder };
    let shown = scene.who(Some(scene.agent.key), &[trunk]);
    assert_eq!(shown.awaiting, [awaited(trunk, None)]);
    scene.claim(trunk).expect("the turn names the agent");
    let card = scene.card(room, trunk);
    card.expect("it is the trunk turn of its thread, in its room");
    let shown = scene.who(None, &[trunk]);
    assert_eq!(shown.awaiting, [awaited(trunk, Some(agent))]);
    assert_eq!(shown.cards[0].thread, Some(trunk));
}

/// The same of a turn of a private thread, which stands at the thread's own place, apart from the room's.
#[test]
fn room_heard_decodes_real_talk_turn_in_private_thread() {
    let [room, trunk, turn] = ["a room", "a trunk turn", "a turn aside"].map(id);
    let aside = Place {
        relationship: Axis::One(id("aside")),
        ..home()
    };
    let read = StampedTurn {
        id: turn,
        room,
        thread: Some(trunk),
        author: id("an author"),
        addressed_to: vec![id("an agent")],
    };
    let told = Wakes { turns: 1, wakes: 0 };
    let row = standing(turn, &planned(room, Some(trunk)), aside);
    assert_eq!(heard(&[row]), (vec![read], told));
}

/// A row that is no turn as `talk` posts one stops no stretch: the turn after it is read. A row of the kind this pack
/// hears holds whatever its writer put there, and an imported session's turn keeps its source's own words where a posted
/// one keeps `talk`'s fields.
#[test]
fn room_heard_passes_over_a_row_that_is_no_posted_turn_and_reads_the_turn_after_it() {
    let key = RowKey::new(TALK_TURN, b"a turn".to_vec());
    let other = Draft::new(key, TALK_TURN, home(), b"a turn".to_vec());
    let posted = planned(id("a room"), None);
    let imported = TurnBody {
        kept: br#"{"imported":true}"#.to_vec(),
        ..posted.clone()
    };
    let (read, told) = heard(&[
        other.stamped(&stamp("another's")),
        standing(id("an imported turn"), &imported, home()),
        standing(id("a posted turn"), &posted, home()),
    ]);
    let read: Vec<Id> = read.iter().map(|turn| turn.id).collect();
    assert_eq!(read, [id("a posted turn")]);
    assert_eq!(told, Wakes { turns: 1, wakes: 0 });
}

/// The turns of a room share their conversation's id, and each has a line of its own: the agent a turn names takes that
/// turn's line and no other, and a turn that names nobody is not the agent's to claim. Where an agent claims before it
/// speaks, the hook finds the claim on that line and lets the agent's answer through.
#[test]
fn the_agent_a_real_turn_names_takes_the_line_of_that_turn_alone_and_answers_it() {
    let mut scene = Scene::open();
    let guard = keys::CLAIM_BEFORE_SPEAKING;
    scene.vault.put_setting(guard, Value::Bool(true));
    let (agent, key) = (scene.agent.person.0, Some(scene.agent.key));
    let first = scene.post(scene.to_the_agent(None));
    let second = scene.post(scene.to_the_agent(Some(first)));
    let to_nobody = TurnPlacing {
        addressed: Vec::new(),
        ..scene.to_the_agent(Some(second))
    };
    let unnamed = scene.post(to_nobody.clone());
    let turns = [unnamed, second, first];
    let awaited = |turn, holder| AwaitedSeen { turn, holder };
    let names_the_agent = [awaited(second, None), awaited(first, None)];
    assert_eq!(scene.who(key, &turns).awaiting, names_the_agent);

    let refused = scene.claim(unnamed).expect_err("it names nobody");
    assert_eq!(refused.word, words::NOT_ADDRESSED);
    let once_for = Some(OnceFor {
        turn: first,
        scope: OnceScope::Author,
    });
    let answer = said(TurnPlacing {
        head: Some(unnamed),
        once_for,
        ..to_nobody
    });
    let early = write_as(&mut scene.vault, &scene.agent, TURN_POST, &answer);
    let early = early.expect_err("the agent holds no line yet");
    assert!(early.why.contains(words::LINE_HELD.as_str()), "{early:?}");

    scene.claim(first).expect("the turn names the agent");
    let held = [awaited(first, Some(agent))];
    assert_eq!(scene.who(None, &turns).awaiting, held);
    let posted = write_as(&mut scene.vault, &scene.agent, TURN_POST, &answer);
    posted.expect("it holds the line");
}

/// A thread's card is written from the thread's trunk turn as `talk`'s own row says it stands: in the card's own room,
/// and in no thread itself.
#[test]
fn a_threads_card_is_refused_on_another_rooms_turn_and_on_a_turn_in_a_thread() {
    let mut scene = Scene::open();
    let (trunk, reply) = scene.a_trunk_turn_and_its_reply();
    for (room, turn) in [(crate::room(), trunk), (scene.room, reply)] {
        let refused = scene.card(room, turn).expect_err("no trunk turn of it");
        assert_eq!(refused.word, words::NOT_IN_THREAD);
        assert!(refused.why.contains("no trunk turn"), "{refused:?}");
    }
}
