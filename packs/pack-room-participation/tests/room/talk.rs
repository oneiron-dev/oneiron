//! Talk posts, scoped rosters, and dispatch wakes observed through the Gate.

mod large;

use crate::{agent, assign_work, home, installed, own_acts, write_as, write_as_at};
use core_gate::core_body::part_a::scope::{
    ADD_TO_ROOM, ADD_TO_THREAD, History, LEAVE_ROOM, REMOVE_FROM_ROOM, REMOVE_FROM_THREAD, RoomAdd, RoomMember,
    START_THREAD, ThreadAdd, ThreadMember,
};
use core_gate::core_body::part_b::checkin::{ANSWER as CHECKIN_ANSWER, OPEN_ASKS as CHECKIN_OPEN_ASKS};
use core_gate::types::ReceiptEnd;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::{Holder, HolderKind, Reach, powers};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::conversation::{TABLE_TURN, TurnBody, TurnId, turn_key};
use core_pack_api::rows::scope::{Axis, Moment, Place, Window, level};
use core_pack_api::rows::store::{Draft, Row, RowKey, View};
use core_pack_api::{
    ActContext, Answer, BodyForm, CompiledBody, Declaration, HeardChange, HeardChanges, HeardHow, HookOutcome,
    HookPoint, READ_ROSTER, ScopeRoster, ScopeRosterQuery, VerbDecl, Version,
};
use pack_agent_dispatch::kinds::CURSOR as DISPATCH_CURSOR;
use pack_agent_dispatch::wake_id;
use pack_room_participation::forms::{
    AwaitedSeen, Cause, ClaimArgs, OfferPostArgs, OnceFor, OnceScope, TurnPlacing, Wakes, Who, WhoArgs,
};
use pack_room_participation::{StampedTurn, body, declaration, keys, receipts, stamped_turn, verbs, words};
use pack_talk::forms::{Addressed, End, PartArgs, PostArgs, Posted, StreamBeginArgs, Turn};
use pack_talk::kept_forms::{conversation_of, turn_body, turn_row_key};
use pack_talk::verbs::{STREAM_BEGIN, TURN_POST};
use proofs_host::models::{BodyAlone, Rows, call_of_a_person, encode, id, stamp};
use proofs_host::openings::{at, overlaid};
use proofs_host::{Build, KeyHandle, LetIn, Steered, Steps, Vault, decode, done};
use std::collections::BTreeMap;

fn rel_place(tag: &str) -> Place {
    Place { relationship: Axis::One(id(tag)), ..home() }
}

fn with_talk(talk: impl CompiledBody + Send + Sync + 'static) -> Build {
    with_dispatch(Build::default().with_pack(pack_talk::declaration(), talk))
        .with_pack(pack_tasks::declaration(), pack_tasks::body())
        .with_pack(declaration(), body())
}

fn with_dispatch(build: Build) -> Build {
    build.with_pack(pack_agent_dispatch::declaration(), pack_agent_dispatch::body())
}

fn room_wake_vault() -> Vault {
    room_wake_with(pack_talk::body())
}

fn room_wake_with(talk: impl CompiledBody + Send + Sync + 'static) -> Vault {
    let mut vault = installed(with_talk(talk));
    vault.never_ask_for_reversible_work();
    vault
}

fn with_probe(build: Build) -> Vault {
    use core_pack_api::decls::checkin::classes::{MEMBER_ADD, MEMBER_REMOVE};
    let probe = probe_decl();
    let reader = overlaid(&probe, body(), |_, name, _, view, input, _| {
        assert_eq!(name, &PROBE_WAKE_SEEN);
        let frame: core_pack_api::ActInput = decode(input);
        let key: RowKey = decode(&frame.args);
        let output = encode(&view.get(&key).map(|row| row.body));
        Some(Ok(Answer { output, ..Answer::default() }))
    });
    let mut vault = installed(build.with_pack(probe, reader));
    vault.never_ask_for_reversible_work();
    vault.never_ask_for(MEMBER_ADD);
    vault.never_ask_for(MEMBER_REMOVE);
    vault
}

fn grant(vault: &mut Vault, people: &[LetIn], powers: &[Name]) {
    for who in people {
        vault.give(Holder::person(who.person), None, powers, Reach::At(home()));
    }
}

fn grant_approval(vault: &mut Vault, who: LetIn) {
    vault.give(Holder::person(who.person), None, &[powers::READ, CHECKIN_OPEN_ASKS, CHECKIN_ANSWER], Reach::Vault);
}

fn speaking_agent(vault: &mut Vault, label: &str) -> LetIn {
    let speaker = agent(vault, label);
    grant(vault, &[speaker], &[TURN_POST, pack_talk::verbs::READ_ROOM, powers::READ]);
    speaker
}

struct Scene {
    vault: Vault,
    room: Id,
    agent: LetIn,
}

impl Scene {
    fn open() -> Scene {
        let mut vault = installed(with_talk(pack_talk::body()));
        let agent = agent(&mut vault, "an agent");
        let room = vault.make_room(home(), &[agent.person]);
        Scene { vault, room, agent }
    }

    fn to_the_agent(&self, head: Option<Id>) -> TurnPlacing {
        addressed(self.room, None, head, &[self.agent])
    }

    fn post(&mut self, placing: TurnPlacing) -> Id {
        let posted: Posted = self.vault.owner_at(TURN_POST, &said(placing), home());
        posted.turn
    }

    fn a_trunk_turn_and_its_reply(&mut self) -> (Id, Id) {
        let trunk = self.post(self.to_the_agent(None));
        let reply = addressed(self.room, Some(trunk), Some(trunk), &[self.agent]);
        (trunk, self.post(reply))
    }

    fn stored(&mut self, turns: &[Id]) -> Vec<(RowKey, Row)> {
        let rows: BTreeMap<_, _> = self.vault.rows_and_reopen().into_iter().collect();
        let keys = turns.iter().map(|turn| turn_row_key(self.room, *turn));
        keys.map(|key| (key.clone(), rows[&key].clone())).collect()
    }

    fn claim(&mut self, turn: Id) -> Result<(), Refusal> {
        let claim = ClaimArgs {
            room: self.room,
            thread: None,
            turn: turn_row_key(self.room, turn),
            agent: self.agent.person.0,
        };
        write_as(&mut self.vault, &self.agent, verbs::CLAIM, &claim)
    }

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

    fn who(&mut self, reader: Option<KeyHandle>, turns: &[Id]) -> Who {
        let keys = turns.iter().map(|turn| turn_row_key(self.room, *turn));
        let asked = WhoArgs { room: self.room, thread: None, turns: keys.collect() };
        self.vault.done_by(reader, verbs::WHO, &asked, home())
    }
}

fn in_thread(room: Id, thread: Option<Id>, head: Option<Id>) -> TurnPlacing {
    TurnPlacing {
        room,
        thread,
        head,
        answers: None,
        addressed: Vec::new(),
        once_for: None,
        continues: None,
        regenerates: None,
        started_session: None,
    }
}

fn addressed(room: Id, thread: Option<Id>, head: Option<Id>, people: &[LetIn]) -> TurnPlacing {
    TurnPlacing {
        addressed: people.iter().map(|p| Addressed::Person(p.person.0)).collect(),
        ..in_thread(room, thread, head)
    }
}

fn start_thread(vault: &mut Vault, by: Option<KeyHandle>, room: Id, place: Place, members: &[LetIn]) -> Id {
    let thread = placed_done(vault, by, START_THREAD, &room, place);
    for member in members {
        let add = ThreadAdd { thread, who: member.person.0, history: History::Full };
        done(vault.call_frame_signed(by, ADD_TO_THREAD, at(place, &add), place), &ADD_TO_THREAD);
    }
    thread
}

fn said(placing: TurnPlacing) -> PostArgs {
    let text = "Can you look at the pump?".into();
    PostArgs { placing, parts: vec![PartArgs { text, quote: None }], end: End::Complete, level: None }
}

fn placed_done<T: serde::Serialize, O: serde::de::DeserializeOwned>(
    vault: &mut Vault,
    who: Option<KeyHandle>,
    verb: Name,
    args: &T,
    place: Place,
) -> O {
    let ans = vault.call_frame_signed(who, verb.clone(), at(place, args), place);
    decode(&done(ans, &verb).0)
}

fn post_at(
    vault: &mut Vault,
    who: Option<KeyHandle>,
    approver: Option<KeyHandle>,
    place: Place,
    placing: TurnPlacing,
) -> Id {
    match vault.call(who, TURN_POST, at(place, &said(placing)), place) {
        core_gate::types::CallAnswer::Done { output, .. } => decode::<Posted>(&output).turn,
        core_gate::types::CallAnswer::Held { held, .. } => {
            vault.answer_the_ask_as(approver, held);
            let (receipts, refused) = vault.ticks_and_refusals(8);
            assert!(refused.is_empty(), "confirmed talk.turn.post refused: {refused:?}");
            let post = receipts
                .iter()
                .find(|r| r.verb == TURN_POST && r.end == ReceiptEnd::Applied)
                .unwrap_or_else(|| panic!("confirmed talk.turn.post applied; receipts={receipts:?}"));
            let turn_key = post
                .changed
                .iter()
                .find(|k| k.table == TABLE_TURN)
                .expect("talk.turn.post wrote a memory.turn row");
            Id::from_stored(&turn_key.key[33..]).expect("turn key ends in turn id")
        }
        other => panic!("expected talk.turn.post Done or Held, got {other:?}"),
    }
}

fn stored_wakes(vault: &mut Vault) -> BTreeMap<RowKey, Row> {
    vault
        .rows_and_reopen()
        .into_iter()
        .filter(|(key, _)| key.table == DISPATCH_CURSOR && key.key.ends_with(b"/wake"))
        .collect()
}

fn dispatch_wake_key(agent_id: Id, turn_key: RowKey) -> RowKey {
    let cause = Cause { kind: TABLE_TURN, row: turn_key };
    let wid = wake_id(&agent_id, &cause);
    let mut key = wid.to_stored().to_vec();
    key.extend_from_slice(b"/wake");
    RowKey::new(DISPATCH_CURSOR, key)
}

#[derive(Default)]
struct ExpectedWakes(BTreeMap<RowKey, Place>);

impl ExpectedWakes {
    fn check(&self, vault: &mut Vault) {
        let got: BTreeMap<_, _> = stored_wakes(vault).into_iter().map(|(key, row)| (key, row.place)).collect();
        assert_eq!(got, self.0);
    }

    fn expect(&mut self, vault: &mut Vault, place: Place, turn: RowKey, recipients: &[LetIn]) {
        for person in recipients {
            let key = dispatch_wake_key(person.person.0, turn.clone());
            self.0.insert(key, place);
        }
        self.check(vault);
    }

    fn replay(&self, vault: &mut Vault) {
        assert_eq!(own_acts(&vault.ticks(4), &verbs::HEARD), 0);
        self.check(vault);
    }
}

// Gate narrows the probe's view to the caller, even when all readers have powers::READ.
fn check_access(vault: &mut Vault, place: Place, wake: RowKey, members: &[LetIn], excluded: &[LetIn]) {
    let readers = members.iter().map(|m| Some(m.key)).chain([None]);
    for (reader, visible) in readers.map(|key| (key, true)).chain(excluded.iter().map(|p| (Some(p.key), false))) {
        let seen: Option<Vec<u8>> = vault.done_by(reader, PROBE_WAKE_SEEN, &wake, place);
        assert_eq!(seen.is_some(), visible, "wake at {place:?}");
    }
}

const PROBE_PACK: Name = Name::new("probe");
const PROBE_WAKE_SEEN: Name = Name::new("probe.wake_seen");
const PROBE_FORM: Name = Name::new("probe.form");

fn probe_decl() -> Declaration {
    let mut d = Declaration::new(PROBE_PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.hears = vec![DISPATCH_CURSOR];
    d.verbs = vec![VerbDecl { power: PROBE_WAKE_SEEN, ..VerbDecl::read(PROBE_WAKE_SEEN, PROBE_FORM, PROBE_FORM) }];
    d.grant_asked.powers.insert(powers::READ);
    d
}

const SUB_KEEPER_PACK: Name = Name::new("sub_keeper");
const SUB_KEEPER_POST: Name = Name::new("sub_keeper.post");
const SUB_KEEPER_FORM: Name = Name::new("sub_keeper.form");
const SUB_KEEPER_ROWS: Name = Name::new("sub_keeper.rows");

#[derive(serde::Serialize, serde::Deserialize)]
struct SubKeeperPostArgs {
    room: Id,
    turn: Id,
    session: Id,
    addressed_to: Vec<Id>,
}

fn sub_place_keeper_decl() -> Declaration {
    use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
    use core_pack_api::rows::conversation::PORT_CONVERSATION_KEEPER;
    use core_pack_api::{EffectDecl, PlaceFrom, Undo};

    let mut d = Declaration::new(SUB_KEEPER_PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.effects = vec![EffectDecl { name: SUB_KEEPER_ROWS, guarded: false }];
    d.ports_filled = vec![PORT_CONVERSATION_KEEPER];
    d.verbs = vec![VerbDecl {
        place: PlaceFrom::Input,
        ..VerbDecl::write(
            SUB_KEEPER_POST,
            SUB_KEEPER_FORM,
            SUB_KEEPER_FORM,
            REVERSIBLE_WORK,
            Undo::Unstated,
            &[SUB_KEEPER_ROWS],
        )
    }];
    d
}

fn room_with_reads(replies: BTreeMap<Name, Vec<u8>>) -> impl CompiledBody {
    overlaid(&declaration(), body(), move |_, name, _, _, _, _| {
        let output = replies.get(name)?.clone();
        Some(Ok(Answer { output, ..Answer::default() }))
    })
}

// A conversation keeper can place a turn at a strict sub-place, beyond talk's public posting form.
fn sub_place_turn(cx: &ActContext, args: SubKeeperPostArgs) -> Answer {
    use core_pack_api::rows::conversation::{
        ConversationBody, SessionBody, SessionId, TABLE_CONVERSATION, TABLE_SESSION, Within, conversation_key,
        session_key,
    };
    use core_pack_api::rows::store::{Batch, Expected};

    let conv_id = conversation_of(args.room);
    let conv_key = conversation_key(conv_id);
    let sess_id = SessionId(args.session);
    let sess_key = session_key(conv_id, sess_id);
    let turn_id = TurnId(args.turn);
    let t_key = turn_key(conv_id, turn_id);

    let conv = ConversationBody {
        person: cx.actor.id,
        at: cx.at,
        level: level::PRIVATE,
        within: Some(Within::Room(args.room)),
        kept: Vec::new(),
    };

    let sess = SessionBody {
        conversation: conv_id,
        at: cx.at,
        anchor: None,
        seated: None,
        level: level::PRIVATE,
        kept: Vec::new(),
    };

    let turn = Turn {
        session: args.session,
        author: cx.actor.id,
        at: cx.at,
        addressed_to: args.addressed_to,
        ..planned(args.room, None)
    };
    let body = turn_body(&turn, "sub-place turn".into(), level::PRIVATE).unwrap();
    let batch = Batch::new()
        .expect(conv_key.clone(), Expected::Absent)
        .put(Draft::in_form(conv_key, TABLE_CONVERSATION, cx.place, &conv).unwrap())
        .expect(sess_key.clone(), Expected::Absent)
        .put(Draft::in_form(sess_key, TABLE_SESSION, cx.place, &sess).unwrap())
        .expect(t_key.clone(), Expected::Absent)
        .put(Draft::in_form(t_key.clone(), TABLE_TURN, cx.place, &body).unwrap());

    Answer { output: encode(&t_key), batch, ..Answer::default() }
}

fn planned(room: Id, thread: Option<Id>) -> Turn {
    Turn {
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
    }
}

fn planned_body(room: Id, thread: Option<Id>) -> TurnBody {
    turn_body(&planned(room, thread), String::new(), level::PRIVATE).unwrap()
}

fn standing(turn: Id, body: &TurnBody, place: Place) -> (RowKey, Row) {
    let key = turn_key(body.conversation, TurnId(turn));
    let draft = Draft::in_form(key, TABLE_TURN, place, body).expect("plain data");
    draft.stamped(&stamp("a post"))
}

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
    let stretch = HeardChanges { changes: rows.iter().map(told_of).collect(), more: false };
    let stub = room_with_reads(BTreeMap::from([(READ_ROSTER, encode(&Option::<ScopeRoster>::None))]));
    let cx = call_of_a_person(home(), 1, Default::default());
    let shown = Rows(rows.iter().cloned().collect());
    let alone = BodyAlone::new(&stub, cx, shown, []);
    let answer = alone.call(&verbs::HEARD, encode(&stretch));
    let answer = answer.expect("no row stops the stretch");
    assert!(answer.batch.is_empty());
    (read.collect(), decode(&answer.output))
}

#[test]
fn room_heard_decodes_real_talk_turn_in_room() {
    let mut scene = Scene::open();
    scene.vault.never_ask_for_reversible_work();
    let (trunk, reply) = scene.a_trunk_turn_and_its_reply();
    let ticked = scene.vault.ticks(8);
    assert!(own_acts(&ticked, &verbs::HEARD) >= 1, "room.heard now runs on real pack-talk turns: {ticked:?}");

    let (room, agent) = (scene.room, scene.agent.person.0);
    let wakes = stored_wakes(&mut scene.vault);
    assert_eq!(wakes.len(), 2, "both turns named the agent: {wakes:?}");
    let author = scene.vault.owner_person().0;
    let read = |id, thread| StampedTurn { id, room, thread, author, addressed_to: vec![agent] };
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

#[test]
fn room_heard_decodes_real_talk_turn_in_private_thread() {
    let [room, trunk, turn] = ["a room", "a trunk turn", "a turn aside"].map(id);

    let aside = rel_place("aside");
    let read = StampedTurn {
        id: turn,
        room,
        thread: Some(trunk),
        author: id("an author"),
        addressed_to: vec![id("an agent")],
    };
    let told = Wakes { turns: 1, wakes: 0 };
    let row = standing(turn, &planned_body(room, Some(trunk)), aside);
    assert_eq!(heard(&[row]), (vec![read], told));
}

// Imported turns keep source fields in place of Talk's posting form.
#[test]
fn room_heard_passes_over_a_row_that_is_no_posted_turn_and_reads_the_turn_after_it() {
    let other_kind = Name::new("other.row");
    let key = RowKey::new(other_kind.clone(), b"not a turn".to_vec());
    let other = Draft::new(key, other_kind, home(), b"not a turn".to_vec());
    let posted = planned_body(id("a room"), None);
    let imported = TurnBody { kept: br#"{"imported":true}"#.to_vec(), ..posted.clone() };
    let (read, told) = heard(&[
        other.stamped(&stamp("another's")),
        standing(id("an imported turn"), &imported, home()),
        standing(id("a posted turn"), &posted, home()),
    ]);
    let read: Vec<Id> = read.iter().map(|turn| turn.id).collect();
    assert_eq!(read, [id("a posted turn")]);
    assert_eq!(told, Wakes { turns: 1, wakes: 0 });
}

#[test]
fn addressed_turns_land_in_dispatch_inbox_without_never_ask() {
    use core_pack_api::Access;
    use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
    use pack_agent_dispatch::forms::{InboxArgs, InboxShown};
    use pack_agent_dispatch::verbs::{INBOX, WAKE};

    let dispatch = pack_agent_dispatch::declaration();
    let wake = dispatch.verbs.iter().find(|v| v.name == WAKE).unwrap();
    let Access::Write { class, .. } = &wake.access else {
        panic!("dispatch.wake must be a write");
    };
    assert_eq!(class, &REVERSIBLE_WORK);

    // The Member presets grant posting and inbox reads. No agent has a local seat.
    let mut scene = Scene::open();
    let room = scene.room;
    let agent_a = scene.agent;
    let agent_b = agent(&mut scene.vault, "Agent B");
    let agent_c = agent(&mut scene.vault, "Agent C");
    for who in [agent_b, agent_c] {
        scene.vault.add_to_room(home(), room, who.person);
    }

    let inbox = |vault: &mut Vault, who: LetIn| -> InboxShown {
        let args = InboxArgs { agent: who.person.0, cursor: Vec::new(), size: None };
        vault.done_by(Some(who.key), INBOX, &args, home())
    };
    let check_delivery = |vault: &mut Vault, turn, recipient| {
        let ticked = vault.ticks(8);
        let asks = vault.open_asks();
        assert!(asks.is_empty(), "open asks after {turn:?}: {asks:?}");
        assert!(own_acts(&ticked, &verbs::HEARD) > 0, "{ticked:?}");

        let wakes = inbox(vault, recipient).wakes;
        assert_eq!(wakes.len(), 1, "expected one wake for {turn:?}: {wakes:?}");
        assert_eq!(wakes[0].cause.row, turn_row_key(room, turn));
        let unaddressed = inbox(vault, agent_c).wakes;
        assert!(unaddressed.is_empty(), "Agent C got {unaddressed:?}");
    };

    let first = scene.post(scene.to_the_agent(None));
    check_delivery(&mut scene.vault, first, agent_a);

    let reply = said(addressed(room, None, Some(first), &[agent_b]));
    let second: Posted = placed_done(&mut scene.vault, Some(agent_a.key), TURN_POST, &reply, home());
    check_delivery(&mut scene.vault, second.turn, agent_b);
}

#[test]
fn real_talk_turn_in_room_wakes_named_agents_skips_speaker_and_outsider_and_never_wakes_twice() {
    let mut vault = room_wake_vault();
    let alice = vault.let_in("Alice", Some(home()));
    let [a, b, leaving, outside] = ["A", "B", "Leaving", "Outside"].map(|label| agent(&mut vault, label));
    grant(&mut vault, &[alice, a, b, leaving, outside], &[TURN_POST, powers::READ]);
    let place = rel_place("room-wake-1");
    let room = vault.make_room(place, &[alice.person, a.person, b.person, leaving.person]);
    grant_approval(&mut vault, alice);

    let to = |head, people: &[LetIn]| addressed(room, None, head, people);
    let mut wakes = ExpectedWakes::default();
    let first = post_at(&mut vault, Some(alice.key), None, place, to(None, &[a, b, alice]));
    assert!(
        vault
            .ticks(8)
            .iter()
            .any(|r| r.verb == verbs::HEARD && r.end == ReceiptEnd::Applied && r.word == Some(receipts::WOKEN))
    );
    wakes.expect(&mut vault, place, turn_row_key(room, first), &[a, b]);
    wakes.replay(&mut vault);

    let second = post_at(&mut vault, Some(a.key), Some(alice.key), place, to(Some(first), &[a, b]));
    vault.ticks(8);
    wakes.expect(&mut vault, place, turn_row_key(room, second), &[b]);

    let third = post_at(&mut vault, Some(alice.key), None, place, to(Some(second), &[a, leaving]));
    let remove = RoomMember { room, who: leaving.person.0 };
    let _: () = placed_done(&mut vault, None, REMOVE_FROM_ROOM, &remove, place);
    vault.ticks(8);
    wakes.expect(&mut vault, place, turn_row_key(room, third), &[a]);

    let fourth = post_at(&mut vault, None, None, place, to(Some(third), &[a]));
    vault.ticks(8);
    wakes.expect(&mut vault, place, turn_row_key(room, fourth), &[a]);
}

#[test]
fn real_talk_turn_in_private_thread_wakes_named_agents_and_isolates_wake_rows() {
    let mut vault = with_probe(with_talk(pack_talk::body()));
    let alice = vault.let_in("Alice", Some(home()));
    let [a, b, leaving, room_only] = ["A", "B", "Leaving", "Room Only"].map(|label| agent(&mut vault, label));
    let outsider = vault.let_in("Outsider", Some(home()));
    grant(
        &mut vault,
        &[alice, a, b, leaving, room_only, outsider],
        &[TURN_POST, START_THREAD, ADD_TO_THREAD, REMOVE_FROM_THREAD, PROBE_WAKE_SEEN, powers::READ],
    );
    let place = rel_place("room");
    let private = rel_place("thread");
    let room = vault.make_room(place, &[alice.person, a.person, b.person, leaving.person, room_only.person]);
    grant_approval(&mut vault, alice);

    let by = Some(alice.key);
    let anchor = post_at(&mut vault, by, None, place, in_thread(room, None, None));
    vault.ticks(8);
    let mut wakes = ExpectedWakes::default();
    wakes.check(&mut vault);

    let thread = start_thread(&mut vault, by, room, private, &[a, b, leaving]);
    // The Owner can see the wake below, but isn't a roster member of this private thread.
    for of in [thread, room] {
        let query = ScopeRosterQuery { of, within: Window::ALWAYS, labels: false };
        for reader in [Some(room_only.key), None] {
            let roster: Option<ScopeRoster> = vault.done_by(reader, READ_ROSTER, &query, private);
            assert_eq!(roster, None);
        }
    }

    let to = |head, people: &[LetIn]| addressed(room, Some(anchor), Some(head), people);
    let first = post_at(&mut vault, by, None, private, to(anchor, &[a, b, leaving, alice]));
    let remove = ThreadMember { thread, who: leaving.person.0 };
    done(vault.call_frame_signed(by, REMOVE_FROM_THREAD, at(private, &remove), private), &REMOVE_FROM_THREAD);
    vault.ticks(8);
    wakes.expect(&mut vault, private, turn_row_key(room, first), &[a, b]);
    wakes.replay(&mut vault);

    let reply = post_at(&mut vault, Some(a.key), by, private, to(first, &[a, b]));
    vault.ticks(8);
    wakes.expect(&mut vault, private, turn_row_key(room, reply), &[b]);
    let wake = dispatch_wake_key(a.person.0, turn_row_key(room, first));
    check_access(&mut vault, private, wake, &[alice, a, b], &[room_only, outsider]);
}

#[test]
fn writer_who_leaves_room_after_posting_is_still_heard_and_read_roster_answers_none() {
    let mut vault = room_wake_vault();
    let alice = vault.let_in("Alice", Some(home()));
    let a = agent(&mut vault, "A");
    grant(&mut vault, &[alice], &[TURN_POST, LEAVE_ROOM, powers::READ]);
    let place = rel_place("room-writer-leaves");
    let room = vault.make_room(place, &[alice.person, a.person]);
    post_at(&mut vault, Some(alice.key), None, place, addressed(room, None, None, &[a]));
    let _: () = placed_done(&mut vault, Some(alice.key), LEAVE_ROOM, &room, place);
    let ticked = vault.ticks(8);
    let heard = ticked
        .iter()
        .find(|r| r.verb == verbs::HEARD && r.actor.kind == HolderKind::Pack)
        .expect("heard the post");
    assert_eq!(heard.end, ReceiptEnd::Applied);
    assert_eq!(heard.word, Some(receipts::OPEN_GROUND));
    assert!(stored_wakes(&mut vault).is_empty());
}

#[test]
fn hearing_entry_without_read_roster_declaration_is_refused_missing_power() {
    let mut room_decl = declaration();
    assert!(room_decl.grant_asked.powers.remove(&READ_ROSTER), "real declaration asks for scope.read_roster");
    let room_body = Steered::pinned(room_decl.pin(), body(), Steps::default());

    let talk = Build::default().with_pack(pack_talk::declaration(), pack_talk::body());
    let mut vault = installed(with_dispatch(talk).with_pack(room_decl, room_body));
    vault.never_ask_for_reversible_work();
    let a = agent(&mut vault, "A");
    let place = rel_place("room-undeclared-roster");
    let room = vault.make_room(place, &[a.person]);
    post_at(&mut vault, None, None, place, addressed(room, None, None, &[a]));

    let (receipts, refused) = vault.ticks_and_refusals(4);
    let missing_power = Name::new("grant.missing_power");
    assert!(
        refused.iter().any(|r| r.word == missing_power)
            || receipts.iter().any(|r| r.verb == verbs::HEARD
                && r.end == ReceiptEnd::Refused
                && r.word.as_ref() == Some(&missing_power)),
        "room.heard must be refused with grant.missing_power; receipts={receipts:?}, refused={refused:?}"
    );
    assert!(stored_wakes(&mut vault).is_empty(), "refused entry writes no wake");
}

#[test]
fn the_agent_a_real_turn_names_takes_the_line_of_that_turn_alone_and_answers_it() {
    let mut scene = Scene::open();
    let guard = keys::CLAIM_BEFORE_SPEAKING;
    scene.vault.put_setting(guard, Value::Bool(true));
    let (agent, key) = (scene.agent.person.0, Some(scene.agent.key));
    let first = scene.post(scene.to_the_agent(None));
    let second = scene.post(scene.to_the_agent(Some(first)));
    let to_nobody = TurnPlacing { addressed: Vec::new(), ..scene.to_the_agent(Some(second)) };
    let unnamed = scene.post(to_nobody.clone());
    let turns = [unnamed, second, first];
    let awaited = |turn, holder| AwaitedSeen { turn, holder };
    let names_the_agent = [awaited(second, None), awaited(first, None)];
    assert_eq!(scene.who(key, &turns).awaiting, names_the_agent);

    let refused = scene.claim(unnamed).expect_err("it names nobody");
    assert_eq!(refused.word, words::NOT_ADDRESSED);
    let once_for = Some(OnceFor { turn: first, scope: OnceScope::Author });
    let answer = said(TurnPlacing { head: Some(unnamed), once_for, ..to_nobody });
    let early = write_as(&mut scene.vault, &scene.agent, TURN_POST, &answer);
    let early = early.expect_err("the agent holds no line yet");
    assert!(early.why.contains(words::LINE_HELD.as_str()), "{early:?}");

    scene.claim(first).expect("the turn names the agent");
    let held = [awaited(first, Some(agent))];
    assert_eq!(scene.who(None, &turns).awaiting, held);
    let posted = write_as(&mut scene.vault, &scene.agent, TURN_POST, &answer);
    posted.expect("it holds the line");
}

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

#[test]
fn room_heard_wakes_named_agents_at_strict_sub_places_of_room_thread_and_nested_threads() {
    let keeper = sub_place_keeper_decl();
    let writer = overlaid(&keeper, body(), |_, name, cx, _, input, _| {
        assert_eq!(name, &SUB_KEEPER_POST);
        let frame: core_pack_api::ActInput = decode(input);
        Some(Ok(sub_place_turn(cx, decode(&frame.args))))
    });
    let build = with_dispatch(Build::default().with_pack(keeper, writer)).with_pack(declaration(), body());
    let mut vault = with_probe(build);
    let alice = vault.let_in("Alice", Some(home()));
    let [both, first, second, room_only] =
        ["Both", "First", "Second", "Room Only"].map(|label| agent(&mut vault, label));
    let outsider = vault.let_in("Outsider", Some(home()));
    grant(
        &mut vault,
        &[alice, both, first, second, room_only, outsider],
        &[SUB_KEEPER_POST, START_THREAD, ADD_TO_THREAD, PROBE_WAKE_SEEN, powers::READ],
    );

    let by = Some(alice.key);
    let mut wakes = ExpectedWakes::default();
    let mut post = |vault: &mut Vault, room, place, label: &str, named: &[LetIn], recipient: LetIn| {
        let args = SubKeeperPostArgs {
            room,
            turn: id(label),
            session: id(&format!("{label} session")),
            addressed_to: named.iter().map(|a| a.person.0).collect(),
        };
        let key: RowKey = placed_done(vault, by, SUB_KEEPER_POST, &args, place);
        vault.ticks(8);
        wakes.expect(vault, place, key.clone(), &[recipient]);
        dispatch_wake_key(recipient.person.0, key)
    };

    let room = vault.make_room(home(), &[alice.person, room_only.person]);
    let project = vault.start_project("room project", home().world);
    let facet = Place { facet: Axis::One(id("room facet")), ..project };
    post(&mut vault, room, facet, "room turn", &[room_only, both], room_only);

    let room = vault.make_room(rel_place("single"), &[alice.person, first.person, room_only.person]);
    let private = rel_place("private");
    start_thread(&mut vault, by, room, private, &[first]);
    let project = vault.start_project("private project", home().world);
    let sub = Place { project: project.project, ..private };
    let wake = post(&mut vault, room, sub, "thread turn", &[first, room_only], first);
    check_access(&mut vault, sub, wake, &[alice, first], &[room_only, outsider]);

    let people = [alice, both, first, second, room_only];
    let room = vault.make_room(rel_place("nested"), &people.map(|p| p.person));
    let outer = rel_place("outer");
    let project = vault.start_project("inner project", home().world);
    let inner = Place { project: project.project, ..outer };
    let leaf = Place { facet: Axis::One(id("leaf")), ..inner };
    start_thread(&mut vault, by, room, outer, &[both, first]);
    start_thread(&mut vault, by, room, inner, &[both, second]);
    let wake = post(&mut vault, room, leaf, "nested turn", &[both, first, second, room_only], both);
    check_access(&mut vault, leaf, wake, &[alice, both], &[first, second, room_only, outsider]);
}

#[test]
fn who_awaiting_filters_out_turns_from_other_rooms_and_threads() {
    let mut scene = Scene::open();
    let agent = scene.agent;
    let room = scene.room;
    let elsewhere = rel_place("other-room-who");
    let other = scene.vault.make_room(elsewhere, &[agent.person]);
    let (a, reply_a) = scene.a_trunk_turn_and_its_reply();
    let b = scene.post(scene.to_the_agent(Some(a)));
    let reply_b = scene.post(addressed(room, Some(b), Some(b), &[agent]));
    let mut post = |head| post_at(&mut scene.vault, None, None, elsewhere, addressed(other, None, head, &[agent]));
    let claimed = post(None);
    let unclaimed = post(Some(claimed));

    for (room, thread, id, place) in [(other, None, claimed, elsewhere), (room, Some(b), reply_b, home())] {
        let args = ClaimArgs { room, thread, turn: turn_row_key(room, id), agent: agent.person.0 };
        write_as_at(&mut scene.vault, &agent, verbs::CLAIM, &args, place).unwrap();
    }
    let turns = vec![
        turn_row_key(other, unclaimed),
        turn_row_key(other, claimed),
        turn_row_key(room, reply_b),
        turn_row_key(room, reply_a),
        turn_row_key(room, a),
    ];
    let open = |turn| AwaitedSeen { turn, holder: None };
    let taken = || AwaitedSeen { turn: reply_b, holder: Some(agent.person.0) };
    for (reader, thread, expected) in [
        (Some(agent.key), None, vec![open(reply_a), open(a)]),
        (None, None, vec![taken()]),
        (Some(agent.key), Some(a), vec![open(reply_a)]),
        (None, Some(a), vec![]),
        (None, Some(b), vec![taken()]),
    ] {
        let query = WhoArgs { room, thread, turns: turns.clone() };
        let shown: Who = scene.vault.done_by(reader, verbs::WHO, &query, home());
        assert_eq!(shown.awaiting, expected);
    }
}

fn attention(
    vault: &mut Vault,
    steps: &Steps,
    reader: LetIn,
    place: Place,
) -> pack_talk::board_section::SectionAnswer {
    let request = pack_talk::board_section::SectionRequest {
        part: pack_tasks::board_forms::Part::State,
        message: None,
        budget_tokens: 4096,
        rows_max: 8,
        after: None,
        layout: Default::default(),
    };
    // Talk's section is a port entry. Give it the agent's narrowed room view.
    let input = proofs_host::frame(encode(&request));
    steps.next(pack_talk::verbs::READ_ROOM, move |call| {
        pack_talk::body().call(&pack_talk::verbs::BOARD_SECTION, call.cx, call.view, &input, call.core)
    });
    vault.done_by(Some(reader.key), pack_talk::verbs::READ_ROOM, &(), place)
}

#[test]
fn room_claim_and_who_seal_when_once_for_answer_turn_posts() {
    let mut scene = Scene::open();
    scene.vault.never_ask_for_reversible_work();
    scene.vault.put_setting(keys::CLAIM_BEFORE_SPEAKING, Value::Bool(true));
    let next = speaking_agent(&mut scene.vault, "next speaker");
    let room = scene.room;
    scene.vault.add_to_room(home(), room, next.person);
    let mut question = addressed(room, None, None, &[scene.agent, next]);
    let first = scene.post(question.clone());
    question.head = Some(first);
    let second = scene.post(question);
    scene.claim(first).expect("named on the first turn");
    scene.claim(second).expect("named on the second turn");
    let holder = scene.agent.person.0;
    let awaited = |turn| AwaitedSeen { turn, holder: Some(holder) };
    let turns = [second, first];
    assert_eq!(scene.who(None, &turns).awaiting, [awaited(second), awaited(first)]);

    let mut answer = in_thread(room, None, Some(second));
    answer.once_for = Some(OnceFor { turn: first, scope: OnceScope::Author });
    write_as(&mut scene.vault, &scene.agent, TURN_POST, &said(answer)).expect("claimed slot");
    // The reader did not have to include the reply in the list of questions.
    assert_eq!(scene.who(None, &turns).awaiting, [awaited(second)]);

    let member = RoomMember { room, who: holder };
    let _: () = placed_done(&mut scene.vault, None, REMOVE_FROM_ROOM, &member, home());
    let claim = |id| ClaimArgs { room, thread: None, turn: turn_row_key(room, id), agent: next.person.0 };
    let sealed = write_as(&mut scene.vault, &next, verbs::CLAIM, &claim(first));
    assert_eq!(sealed.expect_err("the answer sealed the line").word, words::LINE_HELD);
    write_as(&mut scene.vault, &next, verbs::CLAIM, &claim(second))
        .expect("the departed agent's unanswered claim is released");
}

#[test]
fn room_who_reads_participants_from_the_roster_and_follows_message_answers() {
    let mut scene = Scene::open();

    let post = said(scene.to_the_agent(None));
    let question: Posted = scene.vault.owner_at(TURN_POST, &post, home());

    let key = Some(scene.agent.key);
    let turns = [question.turn];
    let before = scene.who(key, &turns);
    assert_eq!(before.awaiting.len(), 1);
    let mut expected = [scene.agent.person.0, scene.vault.owner_person().0];
    expected.sort();
    assert_eq!(before.taking_part.as_deref(), Some(&expected[..]));
    assert_eq!(before.host, None, "standing alone gives no host duty");
    let mut answer = in_thread(scene.room, None, Some(question.turn));
    answer.answers = Some(question.messages[0]);
    scene.post(answer);
    assert!(scene.who(key, &turns).awaiting.is_empty());
}

#[test]
fn room_wake_a4_unnamed_agent_post_wakes_opted_in_watchers_once() {
    use core_gate::core_body::part_a::setting::SET;
    use core_pack_api::decls::setting::SettingPlace;

    let mut vault = room_wake_vault();
    let poster = speaking_agent(&mut vault, "poster");
    let a = agent(&mut vault, "watcher a");
    let b = agent(&mut vault, "watcher b");
    let silent = agent(&mut vault, "silent");
    let members = [poster.person, a.person, b.person, silent.person];
    let room = vault.make_room(home(), &members);
    vault.give(
        Holder::person(silent.person),
        None,
        &[SET, proofs_host::setting_key_power(&keys::POSTURE).unwrap()],
        Reach::Vault,
    );
    let setting = vault.set_signed_at(
        Some(silent.key),
        keys::POSTURE,
        SettingPlace::Person(silent.person.0),
        Value::Name(Name::new("silent")),
    );
    vault.done_or_confirmed(setting, &SET);

    let invite = addressed(room, None, None, &[poster]);
    let first = post_at(&mut vault, None, None, home(), invite);
    let post = |vault: &mut Vault, head, people: &[LetIn]| {
        let turn = post_at(vault, Some(poster.key), None, home(), addressed(room, None, Some(head), people));
        vault.ticks(8);
        turn
    };
    let mut wakes = ExpectedWakes::default();
    let unwatched = post(&mut vault, first, &[]);
    wakes.expect(&mut vault, home(), turn_row_key(room, first), &[poster]);

    vault.put_setting(keys::WATCH_UNNAMED, Value::Bool(true));
    let watched = post(&mut vault, unwatched, &[]);
    wakes.expect(&mut vault, home(), turn_row_key(room, watched), &[a, b]);
    let named = post(&mut vault, watched, &[a]);
    wakes.expect(&mut vault, home(), turn_row_key(room, named), &[a]);
}

#[test]
fn room_wake_a4_human_answer_to_agent_turn_wakes_agent() {
    let mut vault = room_wake_vault();
    let author = speaking_agent(&mut vault, "author");
    let room = vault.make_room(home(), &[author.person]);

    let invite = addressed(room, None, None, &[author]);
    let first = post_at(&mut vault, None, None, home(), invite);
    let post = said(in_thread(room, None, Some(first)));
    let t1: Posted = placed_done(&mut vault, Some(author.key), TURN_POST, &post, home());

    // Talk's answers names a message. Stay on the trunk so thread participation cannot wake us.
    let mut answer = in_thread(room, None, Some(t1.turn));
    answer.answers = Some(t1.messages[0]);
    let reply = post_at(&mut vault, None, None, home(), answer);
    vault.ticks(8);

    let keys = [first, reply].map(|turn| dispatch_wake_key(author.person.0, turn_row_key(room, turn)));
    assert_eq!(stored_wakes(&mut vault).into_keys().collect::<std::collections::BTreeSet<_>>(), keys.into());
}

#[test]
fn room_wake_a4_open_task_holder_woken_on_thread_turn() {
    let mut vault = room_wake_vault();
    let holder = agent(&mut vault, "task holder");
    let room = vault.make_room(home(), &[holder.person]);
    let root = post_at(&mut vault, None, None, home(), in_thread(room, None, None));
    vault.ticks(8);
    assign_work(&mut vault, home(), root, &holder);
    let reply = in_thread(room, Some(root), Some(root));
    let turn = post_at(&mut vault, None, None, home(), reply);
    vault.ticks(8);

    ExpectedWakes::default().expect(&mut vault, home(), turn_row_key(room, turn), &[holder]);
}
#[test]
fn answering_a_named_head_does_not_scan_the_rooms_history() {
    use core_pack_api::rows::conversation::TABLE_MESSAGE;
    use pack_room_participation::HOOK_GUARD_SPEECH;

    struct NoHistoryScan(Rows);
    impl View for NoHistoryScan {
        fn get(&self, key: &RowKey) -> Option<Row> {
            self.0.get(key)
        }

        fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
            assert_ne!(table, &TABLE_TURN);
            assert_ne!(table, &TABLE_MESSAGE);
            self.0.scan(table, prefix)
        }

        fn seq(&self) -> u64 {
            self.0.seq()
        }
    }

    let mut scene = Scene::open();
    let question = said(scene.to_the_agent(None));
    let head: Posted = scene.vault.owner_at(TURN_POST, &question, home());
    let rows = Rows(scene.vault.rows_and_reopen().into_iter().collect());
    let mut cx = call_of_a_person(home(), 1, Default::default());
    cx.actor = Holder::person(scene.agent.person);
    cx.for_whom = cx.actor;
    let mut reply = in_thread(scene.room, None, Some(head.turn));
    reply.answers = Some(head.messages[0]);
    let point = HookPoint {
        verb: TURN_POST,
        phase: core_pack_api::Phase::Before,
        args: at(home(), &said(reply)).encode(),
        result: None,
    };
    let outcomes =
        body().hook(&HOOK_GUARD_SPEECH, &cx, &NoHistoryScan(rows), &point).expect("the head names this agent");
    assert_eq!(outcomes, [HookOutcome::Continue]);
}

#[test]
fn room_guard_speech_refuses_uninvited_agent_without_grounds_when_claim_off() {
    use pack_tasks::forms::{Moved, NoteArgs};
    let mut vault = room_wake_vault();
    vault.put_setting(keys::CLAIM_BEFORE_SPEAKING, Value::Bool(false));
    let agent = speaking_agent(&mut vault, "standing, not invited");
    let named = speaking_agent(&mut vault, "addressed");
    let room = vault.make_room(home(), &[agent.person, named.person]);
    let root = post_at(&mut vault, None, None, home(), in_thread(room, None, None));
    let reply = said(in_thread(room, Some(root), Some(root)));
    let refused = |vault: &mut Vault| {
        let denied = write_as(vault, &agent, TURN_POST, &reply)
            .expect_err("membership and the thread id are not an invitation");
        assert!(denied.why.contains(words::NOT_IN_THREAD.as_str()), "{denied:?}");
    };
    refused(&mut vault);

    // Close before the assignee writes: no prior participation can mask a stale assignment.
    let task = assign_work(&mut vault, home(), root, &agent);
    let failure = NoteArgs::new(task, "pump unavailable");
    let _: Moved = vault.owner(pack_tasks::verbs::FAIL, &failure, home());
    let (_, refused_ticks) = vault.ticks_and_refusals(8);
    assert!(refused_ticks.is_empty(), "{refused_ticks:?}");
    assert!(stored_wakes(&mut vault).is_empty(), "task writes never wake speakers");
    refused(&mut vault);

    let question = addressed(room, None, Some(root), &[named]);
    let next = post_at(&mut vault, None, None, home(), question);
    assign_work(&mut vault, home(), next, &agent);
    refused(&mut vault); // An open task of another thread is not a ground here.
    let direct = in_thread(room, Some(next), Some(next));
    let prior = post_at(&mut vault, Some(named.key), None, home(), direct);
    let follow = said(in_thread(room, Some(next), Some(prior)));
    write_as(&mut vault, &agent, TURN_POST, &follow).expect("open task of this thread");
}

#[test]
fn room_who_names_the_standing_leader_of_the_home_project() {
    let mut scene = Scene::open();
    let room = scene.room;
    let lead = scene.agent.person.0;
    let query = ScopeRosterQuery { of: room, within: Window::ALWAYS, labels: false };
    let roster: Option<ScopeRoster> = scene.vault.owner(READ_ROSTER, &query, home());
    let shown = large::project_who(roster.unwrap(), lead, Rows::default(), id("reader"), vec![]);
    assert_eq!(shown.host, Some(lead));
}

#[test]
fn an_active_claim_can_ground_a_reply_after_the_task_ends() {
    use pack_tasks::forms::{Moved, NoteArgs};
    let mut scene = Scene::open();
    scene.vault.never_ask_for_reversible_work();
    let root = scene.post(in_thread(scene.room, None, None));
    let task = assign_work(&mut scene.vault, home(), root, &scene.agent);
    scene.claim(root).expect("task holder claims the line");
    let failure = NoteArgs::new(task, "pump unavailable");
    let _: Moved = scene.vault.owner(pack_tasks::verbs::FAIL, &failure, home());
    let mut reply = in_thread(scene.room, Some(root), Some(root));
    reply.once_for = Some(OnceFor { turn: root, scope: OnceScope::All });
    write_as(&mut scene.vault, &scene.agent, TURN_POST, &said(reply)).expect("holds the line");
}

#[test]
fn giving_back_a_self_taken_task_removes_the_task_ground() {
    use pack_tasks::forms::{CreateArgs, Created, NoteArgs, TaskRef};
    use pack_tasks::verbs::{CREATE, GIVE_BACK, TAKE};
    let mut vault = room_wake_vault();
    let agent = speaking_agent(&mut vault, "taker");

    grant(&mut vault, &[agent], &[TAKE, GIVE_BACK]);
    let room = vault.make_room(home(), &[agent.person]);
    let root = post_at(&mut vault, None, None, home(), in_thread(room, None, None));
    let args = CreateArgs { origin: Some(root), open_to_take: Some(true), ..CreateArgs::line("inspect the pump") };
    let made: Created = vault.owner(CREATE, &args, home());
    let take = TaskRef { task: made.task };
    let answer = vault.call_as(&agent.key, TAKE, &take, home());
    vault.done_or_confirmed(answer, &TAKE);
    let back = NoteArgs::new(made.task, "no time");
    let answer = vault.call_as(&agent.key, GIVE_BACK, &back, home());
    vault.done_or_confirmed(answer, &GIVE_BACK);
    let reply = said(in_thread(room, Some(root), Some(root)));
    let denied = write_as(&mut vault, &agent, TURN_POST, &reply).expect_err("returned the task");
    assert!(denied.why.contains(words::NOT_IN_THREAD.as_str()));
    let answer = vault.call_as(&agent.key, TAKE, &take, home());
    vault.done_or_confirmed(answer, &TAKE);
    write_as(&mut vault, &agent, TURN_POST, &reply).expect("a new take stands");
}

#[test]
fn an_accepted_offer_admits_the_agent_in_its_thread() {
    use pack_room_participation::forms::{CardRef, OfferAnswerArgs};
    let mut scene = Scene::open();
    scene.vault.never_ask_for_reversible_work();
    let room = scene.room;
    let root = scene.post(in_thread(room, None, None));
    scene.card(room, root).expect("the agent offers to join");
    let reply = said(in_thread(room, Some(root), Some(root)));
    let denied =
        write_as(&mut scene.vault, &scene.agent, TURN_POST, &reply).expect_err("posting a card is not enough");
    assert!(denied.why.contains(words::NOT_IN_THREAD.as_str()));
    let yes = OfferAnswerArgs {
        card: CardRef { room, thread: Some(root), agent: scene.agent.person.0 },
        epoch: 1,
        yes: true,
        with_history: false,
    };
    let answer = scene.vault.call_at(None, verbs::OFFER_ANSWER, &yes, home());
    scene.vault.done_or_confirmed(answer, &verbs::OFFER_ANSWER);
    write_as(&mut scene.vault, &scene.agent, TURN_POST, &reply).expect("accepted card");
}

#[test]
fn owner_thread_reply_without_mention_wakes_prior_agent_and_shows_in_board_section_until_reply() {
    let steps = Steps::default();
    let mut vault = room_wake_with(Steered::new(pack_talk::body(), steps.clone()));
    let a = speaking_agent(&mut vault, "respondent");
    let place = home();
    let room = vault.make_room(place, &[a.person]);
    let root = post_at(&mut vault, None, None, place, in_thread(room, None, None));
    let work = assign_work(&mut vault, place, root, &a);
    vault.ticks(8);
    let reply = |head| in_thread(room, Some(root), Some(head));
    let prior = post_at(&mut vault, Some(a.key), None, place, reply(root));
    // The last reply must now stand on participation alone, not the initial task.
    let end = pack_tasks::forms::NoteArgs::new(work, "pump unavailable");
    let _: pack_tasks::forms::Moved = vault.owner(pack_tasks::verbs::FAIL, &end, place);
    vault.ticks(8);
    assert!(stored_wakes(&mut vault).is_empty());

    // Both earlier turns are outside the hearing's stretch.
    let latest = post_at(&mut vault, None, None, place, reply(prior));
    let ticked = vault.ticks(8);
    assert!(ticked.iter().any(|r| r.verb == verbs::HEARD && r.word == Some(receipts::WOKEN)));
    let key = turn_row_key(room, latest);
    let wakes = stored_wakes(&mut vault);
    assert_eq!(wakes.len(), 1);
    let wake = &wakes[&dispatch_wake_key(a.person.0, key.clone())];
    assert_eq!(wake.place, place);
    let board = attention(&mut vault, &steps, a, place);
    assert_eq!(board.total, 1);
    assert_eq!(board.rows[0].key, key);
    assert!(board.rows[0].pinned);
    post_at(&mut vault, Some(a.key), None, place, reply(latest));
    vault.ticks(8);
    assert_eq!(attention(&mut vault, &steps, a, place).total, 0);
    assert_eq!(stored_wakes(&mut vault), wakes);
}

#[test]
fn owner_thread_reply_addressing_only_agent_b_does_not_wake_agent_a() {
    let mut vault = room_wake_vault();
    let a = speaking_agent(&mut vault, "Agent A");
    let b = agent(&mut vault, "Agent B");
    let room = vault.make_room(home(), &[a.person, b.person]);
    let start = post_at(&mut vault, None, None, home(), in_thread(room, None, None));
    assign_work(&mut vault, home(), start, &a);
    let root = post_at(&mut vault, Some(a.key), None, home(), in_thread(room, None, Some(start)));
    vault.ticks(8);

    let reply = addressed(room, Some(root), Some(root), &[b]);
    let named = post_at(&mut vault, None, None, home(), reply);
    vault.ticks(8);
    ExpectedWakes::default().expect(&mut vault, home(), turn_row_key(room, named), &[b]);
}

#[test]
fn agent_thread_reply_without_mention_does_not_wake_other_agents() {
    let mut vault = room_wake_vault();
    let a = speaking_agent(&mut vault, "Agent A");
    let b = speaking_agent(&mut vault, "Agent B");
    let room = vault.make_room(home(), &[a.person, b.person]);
    let start = post_at(&mut vault, None, None, home(), in_thread(room, None, None));
    assign_work(&mut vault, home(), start, &a);
    let root = post_at(&mut vault, Some(a.key), None, home(), in_thread(room, None, Some(start)));
    assign_work(&mut vault, home(), root, &b);
    vault.ticks(8);
    let reply = in_thread(room, Some(root), Some(root));
    let latest = post_at(&mut vault, Some(b.key), None, home(), reply);
    vault.ticks(8);
    assert!(stored_wakes(&mut vault).is_empty());
    // Both authors do wake when the next speaker is human.
    let next = in_thread(room, Some(root), Some(latest));
    let human = post_at(&mut vault, None, None, home(), next);
    vault.ticks(8);

    ExpectedWakes::default().expect(&mut vault, home(), turn_row_key(room, human), &[a, b]);
}

#[test]
fn private_thread_reply_wakes_only_thread_members_and_hides_from_non_members() {
    let steps = Steps::default();
    let mut vault = room_wake_with(Steered::new(pack_talk::body(), steps.clone()));
    vault.never_ask_for(core_pack_api::decls::checkin::classes::MEMBER_ADD);
    let member = speaking_agent(&mut vault, "thread member");
    let outside = speaking_agent(&mut vault, "room only");
    let place = rel_place("trunk");
    let private = rel_place("thread");
    let room = vault.make_room(place, &[member.person, outside.person]);
    let start = post_at(&mut vault, None, None, place, in_thread(room, None, None));
    assign_work(&mut vault, place, start, &outside);
    let trunk = in_thread(room, None, Some(start));
    let root = post_at(&mut vault, Some(outside.key), None, place, trunk);
    vault.ticks(8);

    start_thread(&mut vault, None, room, private, &[member]);
    let reply = |head| in_thread(room, Some(root), Some(head));
    let question = post_at(&mut vault, None, None, private, reply(root));
    assign_work(&mut vault, private, root, &member);
    let prior = post_at(&mut vault, Some(member.key), None, private, reply(question));
    vault.ticks(8);
    let latest = post_at(&mut vault, None, None, private, reply(prior));
    vault.ticks(8);

    let turn = turn_row_key(room, latest);
    ExpectedWakes::default().expect(&mut vault, private, turn.clone(), &[member]);
    assert_eq!(attention(&mut vault, &steps, member, private).rows[0].key, turn);
    assert_eq!(attention(&mut vault, &steps, outside, private).total, 0);
}

#[test]
fn private_thread_task_holder_and_addressed_agent_may_reply_directly_to_root() {
    let mut vault = room_wake_vault();
    vault.never_ask_for(core_pack_api::decls::checkin::classes::MEMBER_ADD);
    let task_holder = speaking_agent(&mut vault, "private task holder");
    let mentioned = speaking_agent(&mut vault, "addressed on root");
    let from_now = speaking_agent(&mut vault, "from-now task holder");
    let uninvited = speaking_agent(&mut vault, "uninvited private member");

    let place = rel_place("trunk");
    let private = rel_place("thread");
    let room = vault.make_room(place, &[task_holder.person, mentioned.person, uninvited.person]);

    let root = post_at(&mut vault, None, None, place, addressed(room, None, None, &[mentioned]));
    let thread = start_thread(&mut vault, None, room, private, &[task_holder, mentioned, uninvited]);
    let direct_root = in_thread(room, Some(root), Some(root));
    let direct_post = said(direct_root.clone());
    let reply = |vault: &mut Vault, who: &LetIn| write_as_at(vault, who, TURN_POST, &direct_post, private);
    let denied = |vault: &mut Vault, who: &LetIn| {
        let refusal = reply(vault, who).expect_err("member has no grounds to speak");
        assert!(refusal.why.contains(words::NOT_IN_THREAD.as_str()), "{refusal:?}");
    };
    denied(&mut vault, &uninvited);
    assign_work(&mut vault, private, root, &task_holder);
    for speaker in [task_holder, mentioned] {
        reply(&mut vault, &speaker).expect("task or mention permits direct reply");
    }
    denied(&mut vault, &uninvited);

    let add_room = RoomAdd { room, who: from_now.person.0, history: History::FromNow, role: None };
    done(vault.owner_frame(ADD_TO_ROOM, at(place, &add_room), place), &ADD_TO_ROOM);
    let add_thread = ThreadAdd { thread, who: from_now.person.0, history: History::FromNow };
    done(vault.owner_frame(ADD_TO_THREAD, at(private, &add_thread), private), &ADD_TO_THREAD);

    denied(&mut vault, &from_now);
    assign_work(&mut vault, private, root, &from_now);
    let post_refused = reply(&mut vault, &from_now).expect_err("History::FromNow hides the root from talk");

    assert_eq!(
        post_refused.word,
        pack_talk::words::LINK_REFUSED,
        "guard_speech must admit (reaching talk.link_refused, not room.not_in_thread): {post_refused:?}"
    );
    assert!(!post_refused.why.contains(words::NOT_IN_THREAD.as_str()), "{post_refused:?}");
    write_as_at(
        &mut vault,
        &from_now,
        STREAM_BEGIN,
        &StreamBeginArgs { placing: direct_root, quote: None },
        private,
    )
    .expect("guard_speech admits History::FromNow task holder on talk.stream.begin");
}
