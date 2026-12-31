//! The pack beside the real `talk` and `agent-dispatch`: `room.heard` hears `memory.turn` directly through the Gate,
//! reads `scope.read_roster` at each heard turn's place (room or private thread), and wakes named standing agents via
//! `dispatch.wake`. No stand-in kind is declared anywhere.

use crate::{agent, at, home, own_acts, owner, write_as, write_as_at};
use core_gate::core_body::part_a::scope::{
    ADD_TO_ROOM, ADD_TO_THREAD, History, LEAVE_ROOM, REMOVE_FROM_ROOM, REMOVE_FROM_THREAD, RoomAdd,
    RoomMember, START_THREAD, ThreadAdd, ThreadMember,
};
use core_gate::core_body::part_b::checkin::{
    ANSWER as CHECKIN_ANSWER, OPEN_ASKS as CHECKIN_OPEN_ASKS,
};
use core_gate::types::ReceiptEnd;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::{Holder, HolderKind, Reach, powers};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::conversation::{TABLE_TURN, TurnBody, TurnId, turn_key};
use core_pack_api::rows::scope::{Axis, Moment, Place, Window, level};
use core_pack_api::rows::store::{Draft, Row, RowKey, View};
use core_pack_api::{
    ActContext, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, HeardChange, HeardChanges,
    HeardHow, HookOutcome, HookPoint, Pin, READ_ROSTER, ScopeRoster, ScopeRosterQuery, VerbDecl,
    Version,
};
use pack_agent_dispatch::kinds::CURSOR as DISPATCH_CURSOR;
use pack_agent_dispatch::wake_id;
use pack_room_participation::forms::{
    AwaitedSeen, Cause, ClaimArgs, OfferPostArgs, OnceFor, OnceScope, TurnPlacing, Wakes, Who,
    WhoArgs,
};
use pack_room_participation::{
    RoomBody, StampedTurn, body, declaration, keys, receipts, stamped_turn, verbs, words,
};
use pack_talk::forms::{Addressed, End, PartArgs, PostArgs, Posted, StreamBeginArgs, Turn};
use pack_talk::kept_forms::{conversation_of, turn_body, turn_row_key};
use pack_talk::verbs::{STREAM_BEGIN, TURN_POST};
use proofs_host::models::{BodyAlone, Rows, call_of_a_person, encode, id, stamp};
use proofs_host::{Build, KeyHandle, LetIn, Steered, Steps, Vault, decode, done};
use std::collections::BTreeMap;

/// A place inside `home()` distinguished by relationship, so a room and its private threads stand at disjoint places.
fn rel_place(tag: &str) -> Place {
    Place {
        relationship: Axis::One(id(tag)),
        ..home()
    }
}

/// A vault where the real `talk`, `agent-dispatch`, `tasks` and `room` packs are in force, with a room of the Owner's
/// and one agent in it.
struct Scene {
    vault: Vault,
    room: Id,
    agent: LetIn,
}

impl Scene {
    fn open() -> Scene {
        let build = Build::default()
            .with_pack(pack_talk::declaration(), pack_talk::body())
            .with_pack(
                pack_agent_dispatch::declaration(),
                pack_agent_dispatch::body(),
            )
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

/// Calls a `PlaceFrom::Input` verb at `place` as `who` (`None` = Owner) and decodes its output.
fn placed_done<T: serde::Serialize, O: serde::de::DeserializeOwned>(
    vault: &mut Vault,
    who: Option<KeyHandle>,
    verb: Name,
    args: &T,
    place: Place,
) -> O {
    let ans = vault.call_frame_signed(who, verb.clone(), at(args, place), place);
    decode(&done(ans, &verb).0)
}

/// Posts a real `pack-talk` turn at `place` as `who` (`None` = Owner), confirming if an agent's post is held by
/// Check-in, and returns its turn id.
fn post_at(
    vault: &mut Vault,
    who: Option<KeyHandle>,
    approver: Option<KeyHandle>,
    place: Place,
    placing: TurnPlacing,
) -> Id {
    match vault.call(who, TURN_POST, at(&said(placing), place), place) {
        core_gate::types::CallAnswer::Done { output, .. } => decode::<Posted>(&output).turn,
        core_gate::types::CallAnswer::Held { held, .. } => {
            vault.answer_the_ask_as(approver, held);
            let (receipts, refused) = vault.ticks_and_refusals(8);
            assert!(
                refused.is_empty(),
                "confirmed talk.turn.post refused: {refused:?}"
            );
            let post = receipts
                .iter()
                .find(|r| r.verb == TURN_POST && r.end == ReceiptEnd::Applied)
                .unwrap_or_else(|| {
                    panic!("confirmed talk.turn.post applied; receipts={receipts:?}")
                });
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

fn room_wake_vault() -> Vault {
    room_wake_with(pack_talk::body())
}

fn room_wake_with(talk: impl CompiledBody + Send + Sync + 'static) -> Vault {
    let build = Build::default()
        .with_pack(pack_talk::declaration(), talk)
        .with_pack(
            pack_agent_dispatch::declaration(),
            pack_agent_dispatch::body(),
        )
        .with_pack(pack_tasks::declaration(), pack_tasks::body())
        .with_pack(declaration(), body());
    let packs = build.compiled.clone();
    let mut vault = Vault::open(build);
    for pack in &packs {
        vault.install(pack);
    }
    vault.never_ask_for_reversible_work();
    vault
}

/// All wake rows currently stored in `dispatch.cursor`, keyed by `RowKey`.
fn stored_wakes(vault: &mut Vault) -> BTreeMap<RowKey, Row> {
    vault
        .rows_and_reopen()
        .into_iter()
        .filter(|(key, _)| key.table == DISPATCH_CURSOR && key.key.ends_with(b"/wake"))
        .collect()
}

/// The key `dispatch.wake` stores for one `(agent, turn)` wake.
fn dispatch_wake_key(agent_id: Id, turn_key: RowKey) -> RowKey {
    let cause = Cause {
        kind: TABLE_TURN,
        row: turn_key,
    };
    let wid = wake_id(&agent_id, &cause);
    let mut key = wid.to_stored().to_vec();
    key.extend_from_slice(b"/wake");
    RowKey::new(DISPATCH_CURSOR, key)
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

/// Minimal wrapper over `RoomBody` for direct unit calls of `room.heard` where `scope.read_roster` answers `None`.
struct WithNoRoster(RoomBody);

impl CompiledBody for WithNoRoster {
    fn pin(&self) -> Pin {
        self.0.pin()
    }
    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        if name == &READ_ROSTER {
            return Ok(Answer {
                output: encode(&Option::<ScopeRoster>::None),
                ..Answer::default()
            });
        }
        self.0.call(name, cx, view, input, core)
    }
    fn hook(
        &self,
        hook: &Name,
        cx: &ActContext,
        view: &dyn View,
        point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        self.0.hook(hook, cx, view, point)
    }
}

/// What `room.heard` reads of `rows`, told of them as new ones (with `scope.read_roster` answering `None`).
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
    let stub = WithNoRoster(body());
    let cx = call_of_a_person(home(), 1, Default::default());
    let shown = Rows(rows.iter().cloned().collect());
    let alone = BodyAlone::new(&stub, cx, shown, []);
    let answer = alone.call(&verbs::HEARD, encode(&stretch));
    let answer = answer.expect("no row stops the stretch");
    assert!(answer.batch.is_empty());
    (read.collect(), decode(&answer.output))
}

/// A tiny test-only probe pack that hears `dispatch.cursor` (`ReadersOfSources`) so tests can verify through the real
/// Gate's `NarrowedView` exactly which callers are shown a stored wake row.
const PROBE_PACK: Name = Name::new("probe");
const PROBE_WAKE_SEEN: Name = Name::new("probe.wake_seen");
const PROBE_FORM: Name = Name::new("probe.form");

fn probe_decl() -> Declaration {
    let mut d = Declaration::new(PROBE_PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.hears = vec![DISPATCH_CURSOR];
    d.verbs = vec![VerbDecl {
        power: PROBE_WAKE_SEEN,
        ..VerbDecl::read(PROBE_WAKE_SEEN, PROBE_FORM, PROBE_FORM)
    }];
    d.grant_asked.powers.insert(powers::READ);
    d
}

struct ProbeBody(Pin);

impl CompiledBody for ProbeBody {
    fn pin(&self) -> Pin {
        self.0.clone()
    }
    fn call(
        &self,
        name: &Name,
        _cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        _core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        assert_eq!(name, &PROBE_WAKE_SEEN);
        let frame: core_pack_api::ActInput = decode(input);
        let key: RowKey = decode(&frame.args);
        let seen = view.get(&key).map(|row| row.body);
        Ok(Answer {
            output: encode(&seen),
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

/// A room's turns as the real `talk` stores them, one on the trunk and one in its thread. The core runs `room.heard`
/// for both turns, reads every stamped field under the turn's own id, and wakes the named agent via `dispatch.wake`.
/// `room.who`, `room.claim` and `room.offer.post` read the same turn through the Gate.
#[test]
fn room_heard_decodes_real_talk_turn_in_room() {
    let mut scene = Scene::open();
    scene.vault.never_ask_for_reversible_work();
    let (trunk, reply) = scene.a_trunk_turn_and_its_reply();
    let ticked = scene.vault.ticks(8);
    assert!(
        own_acts(&ticked, &verbs::HEARD) >= 1,
        "room.heard now runs on real pack-talk turns: {ticked:?}"
    );

    let (room, agent) = (scene.room, scene.agent.person.0);
    let wakes = stored_wakes(&mut scene.vault);
    assert_eq!(wakes.len(), 2, "both turns named the agent: {wakes:?}");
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

/// The same decoding of a turn of a private thread, which stands at the thread's own place, apart from the room's.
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

/// A row that is no turn as `talk` posts one stops no stretch: the turn after it is read. An imported session's turn
/// keeps its source's own words where a posted one keeps `talk`'s fields.
#[test]
fn room_heard_passes_over_a_row_that_is_no_posted_turn_and_reads_the_turn_after_it() {
    let other_kind = Name::new("other.row");
    let key = RowKey::new(other_kind.clone(), b"not a turn".to_vec());
    let other = Draft::new(key, other_kind, home(), b"not a turn".to_vec());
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
        let args = InboxArgs {
            agent: who.person.0,
            cursor: Vec::new(),
            size: None,
        };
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

    // The Owner's mention at the head invites A to speak under room.guard_speech.
    let reply = said(TurnPlacing {
        addressed: vec![Addressed::Person(agent_b.person.0)],
        ..in_thread(room, None, Some(first))
    });
    let second: Posted = placed_done(
        &mut scene.vault,
        Some(agent_a.key),
        TURN_POST,
        &reply,
        home(),
    );
    check_delivery(&mut scene.vault, second.turn, agent_b);
}

/// NOTES table line 1 (real `pack-talk` through the Gate):
/// - A member's turn naming two standing agents produces two wakes, the speaker gets none, and ticking again produces
///   no third wake (nor does hearing the same feed entry twice in one stretch);
/// - An agent speaker naming itself and another agent wakes ONLY the other agent, never the speaker;
/// - An agent removed from the room before the tick (not in the room NOW) is NOT woken;
/// - An agent not in the room is never woken;
/// - An Owner's turn also runs `room.heard` and wakes the named standing agent.
#[test]
fn real_talk_turn_in_room_wakes_named_agents_skips_speaker_and_outsider_and_never_wakes_twice() {
    let mut vault = room_wake_vault();

    let alice = vault.let_in("Alice", Some(home()));
    let agent_a = agent(&mut vault, "Agent A");
    let agent_b = agent(&mut vault, "Agent B");
    let agent_leaving = agent(&mut vault, "Agent Leaving");
    let agent_out = agent(&mut vault, "Agent Outside");
    for who in [&alice, &agent_a, &agent_b, &agent_leaving, &agent_out] {
        vault.give(
            Holder::person(who.person),
            None,
            &[TURN_POST, powers::READ],
            Reach::At(home()),
        );
    }

    let room_place = rel_place("room-wake-1");
    let room = vault.make_room(
        room_place,
        &[
            alice.person,
            agent_a.person,
            agent_b.person,
            agent_leaving.person,
        ],
    );

    // 1. Member Alice posts a turn naming Agent A, Agent B, and herself -> two wakes, speaker none.
    vault.give(
        Holder::person(alice.person),
        None,
        &[powers::READ, CHECKIN_OPEN_ASKS, CHECKIN_ANSWER],
        Reach::Vault,
    );
    let t1 = post_at(
        &mut vault,
        Some(alice.key),
        None,
        room_place,
        TurnPlacing {
            room,
            thread: None,
            head: None,
            answers: None,
            addressed: vec![
                Addressed::Person(agent_a.person.0),
                Addressed::Person(agent_b.person.0),
                Addressed::Person(alice.person.0),
            ],
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        },
    );
    let ticked = vault.ticks(8);
    assert!(
        ticked.iter().any(|r| r.verb == verbs::HEARD
            && r.end == ReceiptEnd::Applied
            && r.word == Some(receipts::WOKEN)),
        "expected room.heard to end in room.woken: {ticked:?}"
    );
    let wakes = stored_wakes(&mut vault);
    let t1_key = turn_row_key(room, t1);
    assert_eq!(wakes.len(), 2, "two named agents -> two wakes: {wakes:?}");
    assert!(wakes.contains_key(&dispatch_wake_key(agent_a.person.0, t1_key.clone())));
    assert!(wakes.contains_key(&dispatch_wake_key(agent_b.person.0, t1_key)));
    assert!(wakes.values().all(|row| row.place == room_place));

    // Re-ticking gives no third wake.
    let more = vault.ticks(4);
    assert_eq!(own_acts(&more, &verbs::HEARD), 0);
    assert_eq!(
        stored_wakes(&mut vault).len(),
        2,
        "no third wake after re-tick"
    );

    // 2. Agent A posts naming itself AND Agent B -> speaker Agent A gets NO wake, Agent B gets 1 wake.
    let t2 = post_at(
        &mut vault,
        Some(agent_a.key),
        Some(alice.key),
        room_place,
        TurnPlacing {
            room,
            thread: None,
            head: Some(t1),
            answers: None,
            addressed: vec![
                Addressed::Person(agent_a.person.0),
                Addressed::Person(agent_b.person.0),
            ],
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        },
    );
    vault.ticks(8);
    let t2_key = turn_row_key(room, t2);
    let wakes = stored_wakes(&mut vault);
    assert_eq!(
        wakes.len(),
        3,
        "only Agent B woken for t2 (not speaker Agent A)"
    );
    assert!(wakes.contains_key(&dispatch_wake_key(agent_b.person.0, t2_key.clone())));
    assert!(
        !wakes.contains_key(&dispatch_wake_key(agent_a.person.0, t2_key)),
        "agent speaker is never woken"
    );

    // 3. Alice posts naming Agent A and Agent Leaving, then Agent Leaving is removed BEFORE tick ->
    //    only Agent A is woken; an agent no longer in the room NOW is not woken.
    let t3 = post_at(
        &mut vault,
        Some(alice.key),
        None,
        room_place,
        TurnPlacing {
            room,
            thread: None,
            head: Some(t2),
            answers: None,
            addressed: vec![
                Addressed::Person(agent_a.person.0),
                Addressed::Person(agent_leaving.person.0),
            ],
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        },
    );
    let _: () = placed_done(
        &mut vault,
        None,
        REMOVE_FROM_ROOM,
        &RoomMember {
            room,
            who: agent_leaving.person.0,
        },
        room_place,
    );
    vault.ticks(8);
    let t3_key = turn_row_key(room, t3);
    let wakes = stored_wakes(&mut vault);
    assert_eq!(wakes.len(), 4, "only Agent A woken for t3");
    assert!(wakes.contains_key(&dispatch_wake_key(agent_a.person.0, t3_key.clone())));
    assert!(
        !wakes.contains_key(&dispatch_wake_key(agent_leaving.person.0, t3_key)),
        "agent removed from room before tick is not woken"
    );

    // 4. Owner posts naming Agent A -> Owner's turn also runs room.heard and wakes Agent A.
    let t4 = post_at(
        &mut vault,
        None,
        None,
        room_place,
        TurnPlacing {
            room,
            thread: None,
            head: Some(t3),
            answers: None,
            addressed: vec![Addressed::Person(agent_a.person.0)],
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        },
    );
    vault.ticks(8);
    let t4_key = turn_row_key(room, t4);
    let wakes = stored_wakes(&mut vault);
    assert_eq!(wakes.len(), 5, "Owner's turn wakes named agent");
    assert!(wakes.contains_key(&dispatch_wake_key(agent_a.person.0, t4_key)));
}

/// Real `pack-talk` private-thread posts:
/// - Waking works identically inside a private thread (two named agents -> two wakes, speaker none, agent removed
///   from private thread before tick not woken, agent in room outside private thread not woken, no duplicate wakes);
/// - A wake row written for a private-thread turn is readable ONLY by members of that private thread and the Owner,
///   and NEVER by a room member outside the private thread or an outsider (even with `powers::READ` at `home()`);
/// - `scope.read_roster` answers `None` at the private thread's place to a room member outside the thread and to
///   the Owner when the Owner is not in the private thread.
#[test]
fn real_talk_turn_in_private_thread_wakes_named_agents_and_isolates_wake_rows() {
    let probe = probe_decl();
    let probe_body = ProbeBody(probe.pin());
    let build = Build::default()
        .with_pack(pack_talk::declaration(), pack_talk::body())
        .with_pack(
            pack_agent_dispatch::declaration(),
            pack_agent_dispatch::body(),
        )
        .with_pack(pack_tasks::declaration(), pack_tasks::body())
        .with_pack(declaration(), body())
        .with_pack(probe.clone(), probe_body);
    let packs = build.compiled.clone();
    let mut vault = Vault::open(build);
    for pack in &packs {
        vault.install(pack);
    }
    vault.never_ask_for_reversible_work();
    vault.never_ask_for(core_pack_api::decls::checkin::classes::MEMBER_ADD);
    vault.never_ask_for(core_pack_api::decls::checkin::classes::MEMBER_REMOVE);

    let alice = vault.let_in("Alice", Some(home()));
    let agent_a = agent(&mut vault, "Agent A");
    let agent_b = agent(&mut vault, "Agent B");
    let agent_leaving = agent(&mut vault, "Agent Leaving PT");
    let agent_room_only = agent(&mut vault, "Agent Room Only");
    let outsider = vault.let_in("Outsider", Some(home()));
    for who in [
        &alice,
        &agent_a,
        &agent_b,
        &agent_leaving,
        &agent_room_only,
        &outsider,
    ] {
        vault.give(
            Holder::person(who.person),
            None,
            &[
                TURN_POST,
                START_THREAD,
                ADD_TO_THREAD,
                REMOVE_FROM_THREAD,
                PROBE_WAKE_SEEN,
                powers::READ,
            ],
            Reach::At(home()),
        );
    }

    let room_place = rel_place("room-for-pt");
    let pt_place = rel_place("private-thread-ab");
    let room = vault.make_room(
        room_place,
        &[
            alice.person,
            agent_a.person,
            agent_b.person,
            agent_leaving.person,
            agent_room_only.person,
        ],
    );

    // Trunk anchor turn in the room; drain its tick first.
    vault.give(
        Holder::person(alice.person),
        None,
        &[powers::READ, CHECKIN_OPEN_ASKS, CHECKIN_ANSWER],
        Reach::Vault,
    );
    let anchor = post_at(
        &mut vault,
        Some(alice.key),
        None,
        room_place,
        TurnPlacing {
            room,
            thread: None,
            head: None,
            answers: None,
            addressed: Vec::new(),
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        },
    );
    vault.ticks(8);
    assert!(stored_wakes(&mut vault).is_empty());

    // Alice starts a private thread at `pt_place` (so the Owner is NOT in the private thread!).
    let thread: Id = placed_done(&mut vault, Some(alice.key), START_THREAD, &room, pt_place);
    for who in [agent_a.person.0, agent_b.person.0, agent_leaving.person.0] {
        let add = ThreadAdd {
            thread,
            who,
            history: History::Full,
        };
        done(
            vault.call_frame_signed(Some(alice.key), ADD_TO_THREAD, at(&add, pt_place), pt_place),
            &ADD_TO_THREAD,
        );
    }

    // Security proof: `scope.read_roster` answers `None` at `pt_place` to a room member outside the thread AND to the Owner.
    for query in [
        ScopeRosterQuery {
            of: thread,
            within: Window::ALWAYS,
            labels: false,
        },
        ScopeRosterQuery {
            of: room,
            within: Window::ALWAYS,
            labels: false,
        },
    ] {
        let by_room_only: Option<ScopeRoster> =
            vault.done_by(Some(agent_room_only.key), READ_ROSTER, &query, pt_place);
        assert_eq!(
            by_room_only, None,
            "room member outside private thread gets None"
        );
        let by_owner: Option<ScopeRoster> = vault.done_by(None, READ_ROSTER, &query, pt_place);
        assert_eq!(by_owner, None, "Owner outside private thread gets None");
    }

    // Alice posts a real private-thread turn via `pack-talk` addressing Agent A, Agent B, Agent Leaving, and herself.
    let pt_turn = post_at(
        &mut vault,
        Some(alice.key),
        None,
        pt_place,
        TurnPlacing {
            room,
            thread: Some(anchor),
            head: Some(anchor),
            answers: None,
            addressed: vec![
                Addressed::Person(agent_a.person.0),
                Addressed::Person(agent_b.person.0),
                Addressed::Person(agent_leaving.person.0),
                Addressed::Person(alice.person.0),
            ],
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        },
    );
    // Remove `agent_leaving` from the private thread BEFORE the tick runs.
    let remove = ThreadMember {
        thread,
        who: agent_leaving.person.0,
    };
    done(
        vault.call_frame_signed(
            Some(alice.key),
            REMOVE_FROM_THREAD,
            at(&remove, pt_place),
            pt_place,
        ),
        &REMOVE_FROM_THREAD,
    );

    vault.ticks(8);
    let pt_turn_key = turn_row_key(room, pt_turn);
    let wakes = stored_wakes(&mut vault);
    assert_eq!(
        wakes.len(),
        2,
        "two standing named agents in private thread -> two wakes: {wakes:?}"
    );
    assert!(wakes.contains_key(&dispatch_wake_key(agent_a.person.0, pt_turn_key.clone())));
    assert!(wakes.contains_key(&dispatch_wake_key(agent_b.person.0, pt_turn_key.clone())));
    assert!(wakes.values().all(|row| row.place == pt_place));

    // Re-ticking gives no third wake.
    vault.ticks(4);
    assert_eq!(stored_wakes(&mut vault).len(), 2);

    // Agent A posting in the private thread addressing itself and Agent B wakes ONLY Agent B.
    let pt_reply = post_at(
        &mut vault,
        Some(agent_a.key),
        Some(alice.key),
        pt_place,
        TurnPlacing {
            room,
            thread: Some(anchor),
            head: Some(pt_turn),
            answers: None,
            addressed: vec![
                Addressed::Person(agent_a.person.0),
                Addressed::Person(agent_b.person.0),
            ],
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        },
    );
    vault.ticks(8);
    let pt_reply_key = turn_row_key(room, pt_reply);
    let wakes = stored_wakes(&mut vault);
    assert_eq!(
        wakes.len(),
        3,
        "only Agent B woken for private-thread reply"
    );
    assert!(wakes.contains_key(&dispatch_wake_key(agent_b.person.0, pt_reply_key.clone())));
    assert!(
        !wakes.contains_key(&dispatch_wake_key(agent_a.person.0, pt_reply_key)),
        "agent speaker in private thread is not woken"
    );

    // Wake row isolation through the real Gate (`probe.wake_seen` reads `dispatch.cursor` under NarrowedView):
    // ONLY private-thread members (Alice, Agent A, Agent B) and the Owner read the wake row; a room member outside
    // the thread (`agent_room_only`) and an `outsider` both get `None`!
    let wake_key = dispatch_wake_key(agent_a.person.0, pt_turn_key);
    let read_wake_as = |vault: &mut Vault, who: Option<KeyHandle>| -> Option<Vec<u8>> {
        vault.done_by(who, PROBE_WAKE_SEEN, &wake_key, pt_place)
    };
    assert!(
        read_wake_as(&mut vault, Some(alice.key)).is_some(),
        "thread member Alice reads wake row"
    );
    assert!(
        read_wake_as(&mut vault, Some(agent_a.key)).is_some(),
        "thread member Agent A reads wake row"
    );
    assert!(
        read_wake_as(&mut vault, Some(agent_b.key)).is_some(),
        "thread member Agent B reads wake row"
    );
    assert!(
        read_wake_as(&mut vault, None).is_some(),
        "Owner reads wake row"
    );
    assert!(
        read_wake_as(&mut vault, Some(agent_room_only.key)).is_none(),
        "room member outside private thread gets None for wake row"
    );
    assert!(
        read_wake_as(&mut vault, Some(outsider.key)).is_none(),
        "outsider gets None for wake row"
    );
}

/// As-of-the-turn vs NOW: a writer who leaves the room after posting still has their turn heard (`room.heard` runs
/// and decodes the turn), while `scope.read_roster` checks who is in NOW, answers `None`, and wakes nobody.
#[test]
fn writer_who_leaves_room_after_posting_is_still_heard_and_read_roster_answers_none() {
    let mut vault = room_wake_vault();

    let alice = vault.let_in("Alice", Some(home()));
    let agent_a = agent(&mut vault, "Agent A");
    vault.give(
        Holder::person(alice.person),
        None,
        &[TURN_POST, LEAVE_ROOM, powers::READ],
        Reach::At(home()),
    );
    let room_place = rel_place("room-writer-leaves");
    let room = vault.make_room(room_place, &[alice.person, agent_a.person]);

    // Alice posts addressing Agent A, then leaves the room BEFORE the tick runs.
    let _turn = post_at(
        &mut vault,
        Some(alice.key),
        None,
        room_place,
        TurnPlacing {
            room,
            thread: None,
            head: None,
            answers: None,
            addressed: vec![Addressed::Person(agent_a.person.0)],
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        },
    );
    let _: () = placed_done(&mut vault, Some(alice.key), LEAVE_ROOM, &room, room_place);

    let ticked = vault.ticks(8);
    let heard_receipt = ticked
        .iter()
        .find(|r| r.verb == verbs::HEARD && r.actor.kind == HolderKind::Pack)
        .expect("room.heard still runs on the turn of a writer who left after posting");
    assert_eq!(heard_receipt.end, ReceiptEnd::Applied);
    assert_eq!(
        heard_receipt.word,
        Some(receipts::OPEN_GROUND),
        "scope.read_roster answered None because writer is no longer in the room now"
    );
    assert!(
        stored_wakes(&mut vault).is_empty(),
        "nobody is woken when the turn's writer is no longer in the room now"
    );
}

/// Pack declaration enforcement: if `scope.read_roster` is omitted from `pack-room-participation`'s declaration,
/// `room.heard` is refused with `grant.missing_power` and writes no wake.
#[test]
fn hearing_entry_without_read_roster_declaration_is_refused_missing_power() {
    let mut room_decl = declaration();
    assert!(
        room_decl.grant_asked.powers.remove(&READ_ROSTER),
        "real declaration asks for scope.read_roster"
    );
    let room_body = Steered::pinned(room_decl.pin(), body(), Steps::default());
    let build = Build::default()
        .with_pack(pack_talk::declaration(), pack_talk::body())
        .with_pack(
            pack_agent_dispatch::declaration(),
            pack_agent_dispatch::body(),
        )
        .with_pack(room_decl, room_body);
    let packs = build.compiled.clone();
    let mut vault = Vault::open(build);
    for pack in &packs {
        vault.install(pack);
    }
    vault.never_ask_for_reversible_work();

    let agent_a = agent(&mut vault, "Agent A");
    let room_place = rel_place("room-undeclared-roster");
    let room = vault.make_room(room_place, &[agent_a.person]);
    let _turn = post_at(
        &mut vault,
        None,
        None,
        room_place,
        TurnPlacing {
            room,
            thread: None,
            head: None,
            answers: None,
            addressed: vec![Addressed::Person(agent_a.person.0)],
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        },
    );

    let (receipts, refused) = vault.ticks_and_refusals(4);
    let missing_power = Name::new("grant.missing_power");
    assert!(
        refused.iter().any(|r| r.word == missing_power)
            || receipts.iter().any(|r| r.verb == verbs::HEARD
                && r.end == ReceiptEnd::Refused
                && r.word.as_ref() == Some(&missing_power)),
        "room.heard must be refused with grant.missing_power; receipts={receipts:?}, refused={refused:?}"
    );
    assert!(
        stored_wakes(&mut vault).is_empty(),
        "refused entry writes no wake"
    );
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
    create_conv: bool,
}

fn sub_place_keeper_decl() -> Declaration {
    use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
    use core_pack_api::rows::conversation::PORT_CONVERSATION_KEEPER;
    use core_pack_api::{EffectDecl, PlaceFrom, Undo};

    let mut d = Declaration::new(SUB_KEEPER_PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.effects = vec![EffectDecl {
        name: SUB_KEEPER_ROWS,
        guarded: false,
    }];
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

struct SubPlaceKeeperBody(Pin);

impl CompiledBody for SubPlaceKeeperBody {
    fn pin(&self) -> Pin {
        self.0.clone()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        _view: &dyn View,
        input: &[u8],
        _core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        use core_pack_api::ActInput;
        use core_pack_api::rows::conversation::{
            ConversationBody, SessionBody, SessionId, TABLE_CONVERSATION, TABLE_SESSION, Within,
            conversation_key, session_key,
        };
        use core_pack_api::rows::store::{Batch, Expected};

        assert_eq!(name, &SUB_KEEPER_POST);
        let frame: ActInput = decode(input);
        let args: SubKeeperPostArgs = decode(&frame.args);
        let conv_id = conversation_of(args.room);
        let conv_key = conversation_key(conv_id);
        let sess_id = SessionId(args.session);
        let sess_key = session_key(conv_id, sess_id);
        let turn_id = TurnId(args.turn);
        let t_key = turn_key(conv_id, turn_id);
        let mut batch = Batch::new();
        if args.create_conv {
            let conv = ConversationBody {
                person: cx.actor.id,
                at: cx.at,
                level: level::PRIVATE,
                within: Some(Within::Room(args.room)),
                kept: Vec::new(),
            };
            batch = batch
                .expect(conv_key.clone(), Expected::Absent)
                .put(Draft::in_form(conv_key, TABLE_CONVERSATION, cx.place, &conv).unwrap());
        }
        let sess = SessionBody {
            conversation: conv_id,
            at: cx.at,
            anchor: None,
            seated: None,
            level: level::PRIVATE,
            kept: Vec::new(),
        };
        let turn = Turn {
            room: args.room,
            session: args.session,
            author: cx.actor.id,
            at: cx.at,
            follows: None,
            thread: None,
            answers: None,
            addressed_to: args.addressed_to,
            once_for: None,
            regenerates: None,
            asks_again: None,
            started_session: None,
            end: End::Complete,
            mark: None,
        };
        let body = turn_body(&turn, "sub-place turn".into(), level::PRIVATE).unwrap();
        batch = batch
            .expect(sess_key.clone(), Expected::Absent)
            .put(Draft::in_form(sess_key, TABLE_SESSION, cx.place, &sess).unwrap())
            .expect(t_key.clone(), Expected::Absent)
            .put(Draft::in_form(t_key.clone(), TABLE_TURN, cx.place, &body).unwrap());
        Ok(Answer {
            output: encode(&t_key),
            batch,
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

/// End-to-end `room.heard` waking through the real Gate and `agent-dispatch` when a turn stands at
/// a strict sub-place of:
/// 1. a room created at `home()` (Case 3),
/// 2. a single covering private thread at a wider place (Case 2), and
/// 3. two nested covering private threads at different ancestor places (Case 2 intersection).
#[test]
fn room_heard_wakes_named_agents_at_strict_sub_places_of_room_thread_and_nested_threads() {
    let keeper = sub_place_keeper_decl();
    let keeper_body = SubPlaceKeeperBody(keeper.pin());
    let probe = probe_decl();
    let probe_body = ProbeBody(probe.pin());
    let build = Build::default()
        .with_pack(keeper.clone(), keeper_body)
        .with_pack(
            pack_agent_dispatch::declaration(),
            pack_agent_dispatch::body(),
        )
        .with_pack(declaration(), body())
        .with_pack(probe.clone(), probe_body);
    let packs = build.compiled.clone();
    let mut vault = Vault::open(build);
    for pack in &packs {
        vault.install(pack);
    }
    vault.never_ask_for_reversible_work();
    vault.never_ask_for(core_pack_api::decls::checkin::classes::MEMBER_ADD);
    vault.never_ask_for(core_pack_api::decls::checkin::classes::MEMBER_REMOVE);

    let alice = vault.let_in("Alice", Some(home()));
    let agent_both = agent(&mut vault, "Agent Both");
    let agent_pt1_only = agent(&mut vault, "Agent PT1 Only");
    let agent_pt2_only = agent(&mut vault, "Agent PT2 Only");
    let agent_room_only = agent(&mut vault, "Agent Room Only");
    let outsider = vault.let_in("Outsider", Some(home()));
    for who in [
        &alice,
        &agent_both,
        &agent_pt1_only,
        &agent_pt2_only,
        &agent_room_only,
        &outsider,
    ] {
        vault.give(
            Holder::person(who.person),
            None,
            &[
                SUB_KEEPER_POST,
                START_THREAD,
                ADD_TO_THREAD,
                PROBE_WAKE_SEEN,
                powers::READ,
            ],
            Reach::At(home()),
        );
    }

    // 1. Room sub-place (Case 3): room at `home()`, turn at strict project+facet sub-place.
    let room_wide = vault.make_room(home(), &[alice.person, agent_room_only.person]);
    let wide_proj = vault.start_project("sub-room-proj", home().world);
    let proj_sub = Place {
        facet: Axis::One(id("sub-room-facet")),
        ..wide_proj
    };
    let wide_turn_key: RowKey = placed_done(
        &mut vault,
        Some(alice.key),
        SUB_KEEPER_POST,
        &SubKeeperPostArgs {
            room: room_wide,
            turn: id("t-wide-sub"),
            session: id("s-wide-sub"),
            addressed_to: vec![agent_room_only.person.0, agent_both.person.0],
            create_conv: true,
        },
        proj_sub,
    );
    vault.ticks(8);
    let wakes = stored_wakes(&mut vault);
    assert_eq!(
        wakes.len(),
        1,
        "strict sub-place room turn wakes the named standing room agent alone: {wakes:?}"
    );
    let wide_wake_key = dispatch_wake_key(agent_room_only.person.0, wide_turn_key);
    assert_eq!(
        wakes.get(&wide_wake_key).expect("room agent woken").place,
        proj_sub
    );

    // 2. Private thread sub-place (Case 2): private thread at `pt_place` covering a turn at strict
    // sub-place `pt_sub`. Wakes ONLY the thread member and NEVER the wider room's member.
    let room_pt_place = rel_place("room-sub-pt");
    let room_pt = vault.make_room(
        room_pt_place,
        &[alice.person, agent_pt1_only.person, agent_room_only.person],
    );
    let pt_place = rel_place("pt-wide");
    let pt: Id = placed_done(
        &mut vault,
        Some(alice.key),
        START_THREAD,
        &room_pt,
        pt_place,
    );
    done(
        vault.call_frame_signed(
            Some(alice.key),
            ADD_TO_THREAD,
            at(
                &ThreadAdd {
                    thread: pt,
                    who: agent_pt1_only.person.0,
                    history: History::Full,
                },
                pt_place,
            ),
            pt_place,
        ),
        &ADD_TO_THREAD,
    );
    let pt_proj = vault.start_project("pt-sub-proj", home().world);
    let pt_sub = Place {
        project: pt_proj.project,
        ..pt_place
    };
    let pt_turn_key: RowKey = placed_done(
        &mut vault,
        Some(alice.key),
        SUB_KEEPER_POST,
        &SubKeeperPostArgs {
            room: room_pt,
            turn: id("t-pt-sub"),
            session: id("s-pt-sub"),
            addressed_to: vec![agent_pt1_only.person.0, agent_room_only.person.0],
            create_conv: true,
        },
        pt_sub,
    );
    vault.ticks(8);
    let wakes = stored_wakes(&mut vault);
    assert_eq!(
        wakes.len(),
        2,
        "strict sub-place private-thread turn wakes only the named thread member: {wakes:?}"
    );
    let pt_wake_key = dispatch_wake_key(agent_pt1_only.person.0, pt_turn_key.clone());
    assert_eq!(
        wakes.get(&pt_wake_key).expect("thread agent woken").place,
        pt_sub
    );
    assert!(
        !wakes.contains_key(&dispatch_wake_key(agent_room_only.person.0, pt_turn_key)),
        "room member outside private thread must not be woken"
    );
    for (who, expected, label) in [
        (Some(alice.key), true, "thread member Alice"),
        (Some(agent_pt1_only.key), true, "thread agent"),
        (None, true, "Owner"),
        (Some(agent_room_only.key), false, "room-only agent"),
        (Some(outsider.key), false, "outsider"),
    ] {
        let seen: Option<Vec<u8>> = vault.done_by(who, PROBE_WAKE_SEEN, &pt_wake_key, pt_sub);
        assert_eq!(
            seen.is_some(),
            expected,
            "sub-place private-thread wake visibility for {label}"
        );
    }

    // 3. Nested covering private threads at different ancestor places (Case 2 intersection):
    // `pt1` at `pt1_place` and `pt2` at `pt2_place` both cover `nested_sub`. Wakes ONLY
    // `agent_both` (in both threads) and NOT single-thread or room-only agents.
    let room_nested_place = rel_place("room-nested-pt");
    let room_nested = vault.make_room(
        room_nested_place,
        &[
            alice.person,
            agent_both.person,
            agent_pt1_only.person,
            agent_pt2_only.person,
            agent_room_only.person,
        ],
    );
    let pt1_place = rel_place("nested-pt-outer");
    let pt2_proj = vault.start_project("nested-pt-inner", home().world);
    let pt2_place = Place {
        project: pt2_proj.project,
        ..pt1_place
    };
    let nested_sub = Place {
        facet: Axis::One(id("nested-pt-leaf")),
        ..pt2_place
    };
    let pt1: Id = placed_done(
        &mut vault,
        Some(alice.key),
        START_THREAD,
        &room_nested,
        pt1_place,
    );
    for who in [agent_both.person.0, agent_pt1_only.person.0] {
        done(
            vault.call_frame_signed(
                Some(alice.key),
                ADD_TO_THREAD,
                at(
                    &ThreadAdd {
                        thread: pt1,
                        who,
                        history: History::Full,
                    },
                    pt1_place,
                ),
                pt1_place,
            ),
            &ADD_TO_THREAD,
        );
    }
    let pt2: Id = placed_done(
        &mut vault,
        Some(alice.key),
        START_THREAD,
        &room_nested,
        pt2_place,
    );
    for who in [agent_both.person.0, agent_pt2_only.person.0] {
        done(
            vault.call_frame_signed(
                Some(alice.key),
                ADD_TO_THREAD,
                at(
                    &ThreadAdd {
                        thread: pt2,
                        who,
                        history: History::Full,
                    },
                    pt2_place,
                ),
                pt2_place,
            ),
            &ADD_TO_THREAD,
        );
    }
    let nested_turn_key: RowKey = placed_done(
        &mut vault,
        Some(alice.key),
        SUB_KEEPER_POST,
        &SubKeeperPostArgs {
            room: room_nested,
            turn: id("t-nested-sub"),
            session: id("s-nested-sub"),
            addressed_to: vec![
                agent_both.person.0,
                agent_pt1_only.person.0,
                agent_pt2_only.person.0,
                agent_room_only.person.0,
            ],
            create_conv: true,
        },
        nested_sub,
    );
    vault.ticks(8);
    let wakes = stored_wakes(&mut vault);
    assert_eq!(
        wakes.len(),
        3,
        "nested covering private threads wake only the agent in BOTH threads: {wakes:?}"
    );
    let nested_wake_key = dispatch_wake_key(agent_both.person.0, nested_turn_key.clone());
    assert_eq!(
        wakes
            .get(&nested_wake_key)
            .expect("intersection agent woken")
            .place,
        nested_sub
    );
    for (excluded, label) in [
        (agent_pt1_only.person.0, "agent in pt1 only"),
        (agent_pt2_only.person.0, "agent in pt2 only"),
        (agent_room_only.person.0, "room-only agent"),
    ] {
        assert!(
            !wakes.contains_key(&dispatch_wake_key(excluded, nested_turn_key.clone())),
            "{label} must not be woken outside intersection"
        );
    }
    for (who, expected, label) in [
        (Some(alice.key), true, "Alice in both threads"),
        (Some(agent_both.key), true, "agent in both threads"),
        (None, true, "Owner"),
        (Some(agent_pt1_only.key), false, "agent in pt1 only"),
        (Some(agent_pt2_only.key), false, "agent in pt2 only"),
        (Some(agent_room_only.key), false, "room-only agent"),
        (Some(outsider.key), false, "outsider"),
    ] {
        let seen: Option<Vec<u8>> =
            vault.done_by(who, PROBE_WAKE_SEEN, &nested_wake_key, nested_sub);
        assert_eq!(
            seen.is_some(),
            expected,
            "nested private-thread wake visibility for {label}"
        );
    }
}

#[test]
fn who_awaiting_filters_out_turns_from_other_rooms_and_threads() {
    let mut scene = Scene::open();
    let other_place = rel_place("other-room-who");
    let other_room = scene.vault.make_room(other_place, &[scene.agent.person]);
    let agent = scene.agent.person.0;
    let agent_key = Some(scene.agent.key);

    let (trunk_a, reply_a) = scene.a_trunk_turn_and_its_reply();
    let trunk_b = scene.post(scene.to_the_agent(Some(trunk_a)));
    let reply_b = scene.post(TurnPlacing {
        thread: Some(trunk_b),
        ..scene.to_the_agent(Some(trunk_b))
    });
    let other_placing = TurnPlacing {
        room: other_room,
        thread: None,
        head: None,
        ..scene.to_the_agent(None)
    };
    let other_room_claimed = post_at(&mut scene.vault, None, None, other_place, other_placing);
    let other_unclaimed_placing = TurnPlacing {
        room: other_room,
        thread: None,
        head: Some(other_room_claimed),
        ..scene.to_the_agent(None)
    };
    let other_room_unclaimed = post_at(
        &mut scene.vault,
        None,
        None,
        other_place,
        other_unclaimed_placing,
    );

    // Claim one turn in the other room and one reply in `trunk_b` so both addressed and claimed
    // turns from other rooms/threads are tested.
    let claim_other_room = ClaimArgs {
        room: other_room,
        thread: None,
        turn: turn_row_key(other_room, other_room_claimed),
        agent,
    };
    crate::write_as_at(
        &mut scene.vault,
        &scene.agent,
        verbs::CLAIM,
        &claim_other_room,
        other_place,
    )
    .expect("claimed in other room");
    let claim_reply_b = ClaimArgs {
        room: scene.room,
        thread: Some(trunk_b),
        turn: turn_row_key(scene.room, reply_b),
        agent,
    };
    write_as(&mut scene.vault, &scene.agent, verbs::CLAIM, &claim_reply_b)
        .expect("claimed in thread b");

    let mixed_turns = vec![
        turn_row_key(other_room, other_room_unclaimed),
        turn_row_key(other_room, other_room_claimed),
        turn_row_key(scene.room, reply_b),
        turn_row_key(scene.room, reply_a),
        turn_row_key(scene.room, trunk_a),
    ];

    let awaited = |turn, holder| AwaitedSeen { turn, holder };
    let ask = |vault: &mut Vault, reader: Option<KeyHandle>, thread: Option<Id>| -> Who {
        let asked = WhoArgs {
            room: scene.room,
            thread,
            turns: mixed_turns.clone(),
        };
        vault.done_by(reader, verbs::WHO, &asked, home())
    };

    // Room-wide query excludes both addressed and claimed turns from `other_room`.
    assert_eq!(
        ask(&mut scene.vault, agent_key, None).awaiting,
        vec![awaited(reply_a, None), awaited(trunk_a, None)]
    );
    assert_eq!(
        ask(&mut scene.vault, None, None).awaiting,
        vec![awaited(reply_b, Some(agent))]
    );

    // Thread-scoped query keeps only turns in the requested thread (excluding other rooms, trunk,
    // and sibling threads).
    assert_eq!(
        ask(&mut scene.vault, agent_key, Some(trunk_a)).awaiting,
        vec![awaited(reply_a, None)]
    );
    assert_eq!(
        ask(&mut scene.vault, None, Some(trunk_a)).awaiting,
        Vec::<AwaitedSeen>::new()
    );
    assert_eq!(
        ask(&mut scene.vault, None, Some(trunk_b)).awaiting,
        vec![awaited(reply_b, Some(agent))]
    );
}

fn speaking_agent(vault: &mut Vault, label: &str) -> LetIn {
    let speaker = agent(vault, label);
    vault.give(
        Holder::person(speaker.person),
        None,
        &[TURN_POST, pack_talk::verbs::READ_ROOM, powers::READ],
        Reach::At(home()),
    );
    speaker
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
        pack_talk::body().call(
            &pack_talk::verbs::BOARD_SECTION,
            call.cx,
            call.view,
            &input,
            call.core,
        )
    });
    vault.done_by(Some(reader.key), pack_talk::verbs::READ_ROOM, &(), place)
}

#[test]
fn room_claim_and_who_seal_when_once_for_answer_turn_posts() {
    let mut scene = Scene::open();
    scene.vault.never_ask_for_reversible_work();
    scene
        .vault
        .put_setting(keys::CLAIM_BEFORE_SPEAKING, Value::Bool(true));
    let next = speaking_agent(&mut scene.vault, "next speaker");
    let room = scene.room;
    scene.vault.add_to_room(home(), room, next.person);
    let mut question = scene.to_the_agent(None);
    question.addressed.push(Addressed::Person(next.person.0));
    let first = scene.post(question.clone());
    question.head = Some(first);
    let second = scene.post(question);
    scene.claim(first).expect("named on the first turn");
    scene.claim(second).expect("named on the second turn");
    let holder = scene.agent.person.0;
    let awaited = |turn| AwaitedSeen {
        turn,
        holder: Some(holder),
    };
    let turns = [second, first];
    assert_eq!(
        scene.who(None, &turns).awaiting,
        [awaited(second), awaited(first)]
    );

    let mut answer = in_thread(room, None, Some(second));
    answer.once_for = Some(OnceFor {
        turn: first,
        scope: OnceScope::Author,
    });
    write_as(&mut scene.vault, &scene.agent, TURN_POST, &said(answer)).expect("claimed slot");
    // The reader did not have to include the reply in the list of questions.
    assert_eq!(scene.who(None, &turns).awaiting, [awaited(second)]);

    let member = RoomMember { room, who: holder };
    let _: () = placed_done(&mut scene.vault, None, REMOVE_FROM_ROOM, &member, home());
    let claim = |id| ClaimArgs {
        room,
        thread: None,
        turn: turn_row_key(room, id),
        agent: next.person.0,
    };
    let sealed = write_as(&mut scene.vault, &next, verbs::CLAIM, &claim(first));
    assert_eq!(
        sealed.expect_err("the answer sealed the line").word,
        words::LINE_HELD
    );
    write_as(&mut scene.vault, &next, verbs::CLAIM, &claim(second))
        .expect("the departed agent's unanswered claim is released");
}

#[test]
fn room_who_reads_participants_from_the_roster_and_follows_message_answers() {
    let mut scene = Scene::open();
    let question: Posted = owner(
        &mut scene.vault,
        TURN_POST,
        &said(TurnPlacing {
            addressed: vec![Addressed::Person(scene.agent.person.0)],
            ..in_thread(scene.room, None, None)
        }),
    );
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

fn assign_work(vault: &mut Vault, place: Place, origin: Id, speaker: &LetIn) -> Id {
    use pack_tasks::forms::{CreateArgs, Created};
    let create = CreateArgs {
        assignee: Some(speaker.person.0),
        origin: Some(origin),
        ..CreateArgs::line("inspect the pump")
    };
    let made: Created = vault.owner(pack_tasks::verbs::CREATE, &create, place);
    made.task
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

    // The invitation gives the poster a ground to speak, and is its only wake.
    let mut invite = in_thread(room, None, None);
    invite.addressed.push(Addressed::Person(poster.person.0));
    let first = post_at(&mut vault, None, None, home(), invite);
    let post = |vault: &mut Vault, placing| post_at(vault, Some(poster.key), None, home(), placing);
    let unwatched = post(&mut vault, in_thread(room, None, Some(first)));
    vault.ticks(8);
    let wake = |who: LetIn, turn| dispatch_wake_key(who.person.0, turn_row_key(room, turn));
    let wakes = stored_wakes(&mut vault);
    assert_eq!(wakes.len(), 1);
    assert!(wakes.contains_key(&wake(poster, first)));

    vault.put_setting(keys::WATCH_UNNAMED, Value::Bool(true));
    let drop = post(&mut vault, in_thread(room, None, Some(unwatched)));
    vault.ticks(8);
    let wakes = stored_wakes(&mut vault);
    assert_eq!(wakes.len(), 3);
    assert!(wakes.contains_key(&wake(a, drop)));
    assert!(wakes.contains_key(&wake(b, drop)));
    assert!(!wakes.contains_key(&wake(poster, drop)));
    assert!(!wakes.contains_key(&wake(silent, drop)));

    let mut address = in_thread(room, None, Some(drop));
    address.addressed.push(Addressed::Person(a.person.0));
    let named = post(&mut vault, address);
    vault.ticks(8);
    let wakes = stored_wakes(&mut vault);
    assert_eq!(wakes.len(), 4);
    assert!(wakes.contains_key(&wake(a, named)));
    assert!(!wakes.contains_key(&wake(b, named)));
}

#[test]
fn room_wake_a4_human_answer_to_agent_turn_wakes_agent() {
    let mut vault = room_wake_vault();
    let author = speaking_agent(&mut vault, "author");
    let room = vault.make_room(home(), &[author.person]);
    let mut invite = in_thread(room, None, None);
    invite.addressed.push(Addressed::Person(author.person.0));
    let first = post_at(&mut vault, None, None, home(), invite);
    let post = said(in_thread(room, None, Some(first)));
    let t1: Posted = placed_done(&mut vault, Some(author.key), TURN_POST, &post, home());

    // Talk's answers names a message. Stay on the trunk so thread participation cannot wake us.
    let mut answer = in_thread(room, None, Some(t1.turn));
    answer.answers = Some(t1.messages[0]);
    let reply = post_at(&mut vault, None, None, home(), answer);
    vault.ticks(8);
    let wakes = stored_wakes(&mut vault);
    assert!(wakes.contains_key(&dispatch_wake_key(
        author.person.0,
        turn_row_key(room, reply)
    )));
    assert_eq!(wakes.len(), 2, "only the invitation and the answer");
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
    let wakes = stored_wakes(&mut vault);
    assert_eq!(wakes.len(), 1);
    assert!(wakes.contains_key(&dispatch_wake_key(
        holder.person.0,
        turn_row_key(room, turn)
    )));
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
    let head: Posted = owner(&mut scene.vault, TURN_POST, &question);
    let rows = Rows(scene.vault.rows_and_reopen().into_iter().collect());
    let mut cx = call_of_a_person(home(), 1, Default::default());
    cx.actor = Holder::person(scene.agent.person);
    cx.for_whom = cx.actor;
    let mut reply = in_thread(scene.room, None, Some(head.turn));
    reply.answers = Some(head.messages[0]);
    let point = HookPoint {
        verb: TURN_POST,
        phase: core_pack_api::Phase::Before,
        args: at(&said(reply), home()).encode(),
        result: None,
    };
    let outcomes = body()
        .hook(&HOOK_GUARD_SPEECH, &cx, &NoHistoryScan(rows), &point)
        .expect("the head names this agent");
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
        assert!(
            denied.why.contains(words::NOT_IN_THREAD.as_str()),
            "{denied:?}"
        );
    };
    refused(&mut vault);

    // Close before the assignee writes: no prior participation can mask a stale assignment.
    let task = assign_work(&mut vault, home(), root, &agent);
    let failure = NoteArgs::new(task, "pump unavailable");
    let _: Moved = vault.owner(pack_tasks::verbs::FAIL, &failure, home());
    let (_, refused_ticks) = vault.ticks_and_refusals(8);
    assert!(refused_ticks.is_empty(), "{refused_ticks:?}");
    assert!(
        stored_wakes(&mut vault).is_empty(),
        "task writes never wake speakers"
    );
    refused(&mut vault);

    let mut question = in_thread(room, None, Some(root));
    question.addressed.push(Addressed::Person(named.person.0));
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
    let query = ScopeRosterQuery {
        of: room,
        within: Window::ALWAYS,
        labels: false,
    };
    let roster: Option<ScopeRoster> = scene.vault.owner(READ_ROSTER, &query, home());
    let project = id("project with a home room");
    let place = Place {
        project: Axis::One(project),
        ..home()
    };
    let cx = call_of_a_person(place, 1, Default::default());
    let steps = Steps::default();
    let room_body = Steered::new(body(), steps.clone());
    let alone = BodyAlone::new(&room_body, cx, Rows::default(), []);
    let next = steps.clone();
    steps.next(READ_ROSTER, move |_| {
        let seats = next.clone();
        next.next(Name::new("project.read"), move |_| {
            seats.next(Name::new("project.read_seats"), move |_| {
                let roles = (Some(lead), Vec::<Id>::new(), vec![lead], Vec::<Id>::new());
                Ok(Answer {
                    output: encode(&Some(roles)),
                    ..Answer::default()
                })
            });
            let project = (
                project,
                None::<String>,
                None::<(String, Option<String>)>,
                Some(lead),
                room,
                0u8,
            );
            Ok(Answer {
                output: encode(&Some(project)),
                ..Answer::default()
            })
        });
        Ok(Answer {
            output: encode(&roster),
            ..Answer::default()
        })
    });
    let args = WhoArgs {
        room,
        thread: None,
        turns: vec![],
    };
    let answer = alone.call(&verbs::WHO, encode(&args)).expect("room.who");
    assert_eq!(decode::<Who>(&answer.output).host, Some(lead));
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
    reply.once_for = Some(OnceFor {
        turn: root,
        scope: OnceScope::All,
    });
    write_as(&mut scene.vault, &scene.agent, TURN_POST, &said(reply)).expect("holds the line");
}

#[test]
fn giving_back_a_self_taken_task_removes_the_task_ground() {
    use pack_tasks::forms::{CreateArgs, Created, NoteArgs, TaskRef};
    use pack_tasks::verbs::{CREATE, GIVE_BACK, TAKE};
    let mut vault = room_wake_vault();
    let agent = speaking_agent(&mut vault, "taker");
    vault.give(
        Holder::person(agent.person),
        None,
        &[TAKE, GIVE_BACK],
        Reach::At(home()),
    );
    let room = vault.make_room(home(), &[agent.person]);
    let root = post_at(&mut vault, None, None, home(), in_thread(room, None, None));
    let args = CreateArgs {
        origin: Some(root),
        open_to_take: Some(true),
        ..CreateArgs::line("inspect the pump")
    };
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
    let denied = write_as(&mut scene.vault, &scene.agent, TURN_POST, &reply)
        .expect_err("posting a card is not enough");
    assert!(denied.why.contains(words::NOT_IN_THREAD.as_str()));
    let yes = OfferAnswerArgs {
        card: CardRef {
            room,
            thread: Some(root),
            agent: scene.agent.person.0,
        },
        epoch: 1,
        yes: true,
        with_history: false,
    };
    let answer = crate::answer_of(&mut scene.vault, verbs::OFFER_ANSWER, &yes);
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
    assert!(
        ticked
            .iter()
            .any(|r| r.verb == verbs::HEARD && r.word == Some(receipts::WOKEN))
    );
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
    let root = post_at(
        &mut vault,
        Some(a.key),
        None,
        home(),
        in_thread(room, None, Some(start)),
    );
    vault.ticks(8);
    let mut reply = in_thread(room, Some(root), Some(root));
    reply.addressed.push(Addressed::Person(b.person.0));
    let named = post_at(&mut vault, None, None, home(), reply);
    vault.ticks(8);
    let wakes = stored_wakes(&mut vault);
    assert_eq!(wakes.len(), 1);
    assert!(wakes.contains_key(&dispatch_wake_key(b.person.0, turn_row_key(room, named))));
}

#[test]
fn agent_thread_reply_without_mention_does_not_wake_other_agents() {
    let mut vault = room_wake_vault();
    let a = speaking_agent(&mut vault, "Agent A");
    let b = speaking_agent(&mut vault, "Agent B");
    let room = vault.make_room(home(), &[a.person, b.person]);
    let start = post_at(&mut vault, None, None, home(), in_thread(room, None, None));
    assign_work(&mut vault, home(), start, &a);
    let root = post_at(
        &mut vault,
        Some(a.key),
        None,
        home(),
        in_thread(room, None, Some(start)),
    );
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
    let wakes = stored_wakes(&mut vault);
    for prior in [a, b] {
        let key = dispatch_wake_key(prior.person.0, turn_row_key(room, human));
        assert!(wakes.contains_key(&key));
    }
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
    let thread = placed_done(&mut vault, None, START_THREAD, &room, private);
    let add = ThreadAdd {
        thread,
        who: member.person.0,
        history: History::Full,
    };
    done(
        vault.owner_frame(ADD_TO_THREAD, at(&add, private), private),
        &ADD_TO_THREAD,
    );
    let reply = |head| in_thread(room, Some(root), Some(head));
    let question = post_at(&mut vault, None, None, private, reply(root));
    assign_work(&mut vault, private, root, &member);
    let prior = post_at(&mut vault, Some(member.key), None, private, reply(question));
    vault.ticks(8);
    let latest = post_at(&mut vault, None, None, private, reply(prior));
    vault.ticks(8);
    let wakes = stored_wakes(&mut vault);
    let turn = turn_row_key(room, latest);
    assert_eq!(wakes.len(), 1);
    assert_eq!(
        wakes[&dispatch_wake_key(member.person.0, turn.clone())].place,
        private
    );
    assert_eq!(
        attention(&mut vault, &steps, member, private).rows[0].key,
        turn
    );
    assert_eq!(attention(&mut vault, &steps, outside, private).total, 0);
}

#[test]
fn private_thread_task_holder_and_addressed_agent_may_reply_directly_to_root() {
    let mut vault = room_wake_vault();
    vault.never_ask_for(core_pack_api::decls::checkin::classes::MEMBER_ADD);
    let task_holder = speaking_agent(&mut vault, "private task holder");
    let addressed = speaking_agent(&mut vault, "addressed on root");
    let from_now = speaking_agent(&mut vault, "from-now task holder");
    let uninvited = speaking_agent(&mut vault, "uninvited private member");

    let place = rel_place("trunk");
    let private = rel_place("thread");
    let room = vault.make_room(
        place,
        &[task_holder.person, addressed.person, uninvited.person],
    );

    let mut root_placing = in_thread(room, None, None);
    root_placing
        .addressed
        .push(Addressed::Person(addressed.person.0));
    let root = post_at(&mut vault, None, None, place, root_placing);

    let thread: Id = placed_done(&mut vault, None, START_THREAD, &room, private);
    for who in [task_holder.person.0, addressed.person.0, uninvited.person.0] {
        let add = ThreadAdd {
            thread,
            who,
            history: History::Full,
        };
        done(
            vault.owner_frame(ADD_TO_THREAD, at(&add, private), private),
            &ADD_TO_THREAD,
        );
    }

    // No intervening Owner turn inside `private`: replies target `root` directly.
    let direct_root = in_thread(room, Some(root), Some(root));
    let direct_post = said(direct_root.clone());

    // (d) Uninvited private-thread member with no task and not addressed by `root` is refused.
    let denied = write_as_at(&mut vault, &uninvited, TURN_POST, &direct_post, private)
        .expect_err("uninvited private thread member without task or mention must be refused");
    assert!(
        denied.why.contains(words::NOT_IN_THREAD.as_str()),
        "{denied:?}"
    );

    // (a) Open task holder for `root` at `private` can reply directly to `root`.
    assign_work(&mut vault, private, root, &task_holder);
    write_as_at(&mut vault, &task_holder, TURN_POST, &direct_post, private)
        .expect("task holder for root at private may reply directly to root");

    // (b) Agent addressed by `root` (added with `History::Full`, holding no task) can reply directly.
    write_as_at(&mut vault, &addressed, TURN_POST, &direct_post, private)
        .expect("agent addressed by root may reply directly in private thread");

    // (d) Uninvited member stays refused after others have replied.
    let still_denied = write_as_at(&mut vault, &uninvited, TURN_POST, &direct_post, private)
        .expect_err("uninvited member remains refused after others reply");
    assert!(
        still_denied.why.contains(words::NOT_IN_THREAD.as_str()),
        "{still_denied:?}"
    );

    // (c) Agent added with `History::FromNow` after `root` cannot see `root`, is refused without
    // a task, and is admitted by `guard_speech` once it holds an open task for `root` at `private`.
    let add_room = RoomAdd {
        room,
        who: from_now.person.0,
        history: History::FromNow,
        role: None,
    };
    done(
        vault.owner_frame(ADD_TO_ROOM, at(&add_room, place), place),
        &ADD_TO_ROOM,
    );
    let add_thread = ThreadAdd {
        thread,
        who: from_now.person.0,
        history: History::FromNow,
    };
    done(
        vault.owner_frame(ADD_TO_THREAD, at(&add_thread, private), private),
        &ADD_TO_THREAD,
    );

    let without_task = write_as_at(&mut vault, &from_now, TURN_POST, &direct_post, private)
        .expect_err("from-now member without task must be refused by guard_speech");
    assert!(
        without_task.why.contains(words::NOT_IN_THREAD.as_str()),
        "{without_task:?}"
    );

    assign_work(&mut vault, private, root, &from_now);
    let post_refused = write_as_at(&mut vault, &from_now, TURN_POST, &direct_post, private)
        .expect_err("talk.turn.post still refuses because History::FromNow hides root");
    assert_eq!(
        post_refused.word,
        pack_talk::words::LINK_REFUSED,
        "guard_speech must admit (reaching talk.link_refused, not room.not_in_thread): {post_refused:?}"
    );
    assert!(
        !post_refused.why.contains(words::NOT_IN_THREAD.as_str()),
        "{post_refused:?}"
    );
    write_as_at(
        &mut vault,
        &from_now,
        STREAM_BEGIN,
        &StreamBeginArgs {
            placing: direct_root,
            quote: None,
        },
        private,
    )
    .expect("guard_speech admits History::FromNow task holder on talk.stream.begin");
}
