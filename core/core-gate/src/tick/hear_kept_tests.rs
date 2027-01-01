//! ROOM-N3 uses real hearing entries. Roster visibility depends on both the stamped
//! writer's membership and the exact places served by this batch of turns.

use super::*;
use crate::call::tests::encode;
use crate::call::tests::rooted::Vault;
use crate::core_body::part_a::scope::{
    ADD_TO_ROOM, ADD_TO_THREAD, History, MAKE_ROOM, Nothing, REMOVE_FROM_ROOM, RoomAdd, RoomMember,
    START_THREAD, ThreadAdd,
};
use crate::open::{Start, vault_place};
use crate::types::ReceiptEnd;
use crate::walk::bench::{done, done_as};
use crate::walk::conversation::{Session, insert};
use crate::walk::paired::disk;
use crate::walk::verbs::{Call, verbs};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_decls::grant::{Holder, powers};
use core_decls::schedule::{JobDecl, When};
use core_pack_api::{
    ActInput, Answer, BodyForm, Callers, CoreCalls, Declaration, EffectDecl, HeardChanges,
    InnerCall, READ_ROSTER, ScopeRoster, ScopeRosterQuery, Undo, VerbDecl, Version,
};
use core_people::{PersonId, PersonKind};
use core_rows::conversation::{ConversationId, SessionId, TABLE_TURN, TurnBody, TurnId, Within};
use core_rows::memory::{WriteContext, Writer, WriterClass};
use core_rows::scope::{Axis, Place, Sight, Window, level};
use core_rows::store::{Draft, KindDecl, ReaderRule, RowKey, Shape, View};
use proofs_host::openings::at as frame_at;
use serde::Deserialize;
use std::sync::{Arc, Mutex};

const P: Purpose = Purpose::new("test.gate.hear_kept");

const EAR: Name = Name::new("ear");
const EAR_HEARD: Name = Name::new("ear.heard");
const EAR_PROBE: Name = Name::new("ear.probe");
const EAR_WRITE_WAKE: Name = Name::new("ear.write_wake");
const EAR_WAKE: Name = Name::new("ear.wake");
const EAR_KEEP: Name = Name::new("ear.keep");
const EAR_FORM: Name = Name::new("ear.form");

fn id(s: &str) -> Id {
    Id::of(P, &[s.as_bytes()])
}

fn world() -> Place {
    Place::whole_world(id("home world"))
}

fn place_rel(tag: &str) -> Place {
    Place {
        relationship: Axis::One(id(tag)),
        ..world()
    }
}

fn decode<T: for<'de> Deserialize<'de>>(bytes: &[u8]) -> T {
    postcard::from_bytes(bytes).expect("plain data decodes")
}

fn wake_kind() -> KindDecl {
    KindDecl::new(EAR_WAKE, EAR_WAKE, Shape::Table).read_by(ReaderRule::ReadersOfSources)
}

fn ear_decl(declare_read_roster: bool) -> Declaration {
    let mut d = Declaration::new(EAR, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![wake_kind()];
    d.effects = vec![EffectDecl {
        name: EAR_KEEP,
        guarded: false,
    }];
    d.hears = vec![TABLE_TURN];
    let write =
        |name, class| VerbDecl::write(name, EAR_FORM, EAR_FORM, class, Undo::Unstated, &[EAR_KEEP]);
    d.verbs = vec![
        VerbDecl {
            callers: Callers::CoreOnly,
            ..write(EAR_HEARD, core_checkin::classes::STANDING_GRANT_WORK)
        },
        write(EAR_PROBE, core_checkin::classes::REVERSIBLE_WORK),
        VerbDecl {
            place: core_pack_api::PlaceFrom::Input,
            ..write(EAR_WRITE_WAKE, core_checkin::classes::REVERSIBLE_WORK)
        },
    ];
    d.jobs = vec![
        JobDecl::hearing(EAR_HEARD).under_power(EAR_HEARD),
        JobDecl::new(EAR_PROBE, When::PerArming).under_power(EAR_PROBE),
    ];
    d.grant_asked
        .powers
        .extend([EAR_HEARD, EAR_PROBE, EAR_WRITE_WAKE, powers::READ]);
    if declare_read_roster {
        d.grant_asked.powers.insert(READ_ROSTER);
    }
    d
}
type Roster = Result<Option<ScopeRoster>, Name>;
type Query = (Place, ScopeRosterQuery);

#[derive(Default)]
struct Observed {
    turns: Vec<(RowKey, Option<TurnBody>)>,
    extra_reads: Vec<bool>,
    rosters: Vec<Roster>,
    wrote_wake: Option<RowKey>,
    non_entry_roster: Option<Roster>,
}

impl Observed {
    fn only_turn(&self, key: &RowKey) -> &TurnBody {
        assert_eq!(self.turns.len(), 1);
        assert_eq!(&self.turns[0].0, key);
        self.turns[0].1.as_ref().expect("visible turn")
    }

    fn roster(&self, index: usize) -> &ScopeRoster {
        self.rosters[index]
            .as_ref()
            .unwrap()
            .as_ref()
            .expect("visible roster")
    }

    fn absent_from(&self, first: usize, count: usize) {
        assert_eq!(self.rosters.len(), first + count);
        for (i, result) in self.rosters.iter().enumerate().skip(first) {
            assert_eq!(result, &Ok(None), "roster request {i}");
        }
    }
}

#[derive(Clone, Default)]
struct ProbePlan {
    extra_keys: Vec<RowKey>,
    roster_queries: Vec<Query>,
    write_wake_for: Option<(RowKey, Place)>,
    propagate_roster_refusal: bool,
    non_entry_query: Option<Query>,
}

fn query(of: Id, at: Place, labels: bool) -> Query {
    (
        at,
        ScopeRosterQuery {
            of,
            within: Window::ALWAYS,
            labels,
        },
    )
}

fn read_roster(
    core: &dyn CoreCalls,
    (place, query): Query,
) -> Result<Option<ScopeRoster>, Refusal> {
    match core.call_verb(&READ_ROSTER, &frame_at(place, &query).encode()) {
        InnerCall::Done(bytes) => Ok(decode(&bytes)),
        InnerCall::Refused(r) => Err(r),
        other => panic!("unexpected read_roster answer {other:?}"),
    }
}

#[derive(Default)]
struct Probe {
    plan: Mutex<ProbePlan>,
    obs: Mutex<Observed>,
}

impl Probe {
    fn run(
        &self,
        Call {
            verb,
            context,
            view,
            input,
            core,
        }: Call<'_>,
    ) -> Result<Answer, Refusal> {
        let plan = self.plan.lock().unwrap().clone();
        if *verb == EAR_PROBE {
            if let Some(query) = plan.non_entry_query {
                let result = read_roster(core, query).map_err(|r| r.word);
                self.obs.lock().unwrap().non_entry_roster = Some(result);
            }
            return Ok(Answer::default());
        }
        if *verb == EAR_WRITE_WAKE {
            let frame: ActInput = decode(input);
            let source: RowKey = decode(&frame.args);
            let key = RowKey::by_id(EAR_WAKE, id("derived wake"));
            let draft = Draft::of(key.clone(), EAR_WAKE, context.place, &"wake".to_string());
            let writer = Writer {
                id: context.actor.id,
                class: WriterClass::Outside,
            };
            let wcx = WriteContext {
                writer,
                at: context.at,
            };
            let batch = core
                .memory()
                .put_table_row(view, &wake_kind(), &wcx, draft, &[source])?;
            return Ok(Answer {
                output: encode(&key),
                batch,
                ..Default::default()
            });
        }

        assert_eq!(*verb, EAR_HEARD);
        let heard = HeardChanges::read(input)?;
        let mut obs = self.obs.lock().unwrap();
        for change in &heard.changes {
            let turn = view
                .get(&change.key)
                .and_then(|row| row.read_in_form::<TurnBody>().ok());
            obs.turns.push((change.key.clone(), turn));
        }
        obs.extra_reads
            .extend(plan.extra_keys.iter().map(|key| view.get(key).is_some()));
        for query in plan.roster_queries {
            let result = read_roster(core, query);
            match result {
                Ok(roster) => obs.rosters.push(Ok(roster)),
                Err(r) => {
                    obs.rosters.push(Err(r.word.clone()));
                    if plan.propagate_roster_refusal {
                        return Err(r);
                    }
                }
            }
        }
        drop(obs);
        if let Some((source, place)) = plan.write_wake_for {
            let raw = frame_at(place, &source).encode();
            let result = core.call_verb(&EAR_WRITE_WAKE, &raw);
            let InnerCall::Done(bytes) = result else {
                panic!("wake write failed {result:?}")
            };
            self.obs.lock().unwrap().wrote_wake = Some(decode(&bytes));
        }
        Ok(Answer::default())
    }

    fn hear(&self, b: &mut Vault, plan: ProbePlan) -> Observed {
        *self.plan.lock().unwrap() = plan;
        for _ in 0..2 {
            let time = b.next_time();
            b.gate.tick(time, TickBudget::default());
        }
        std::mem::take(&mut *self.obs.lock().unwrap())
    }
}

fn setup(declare_roster: bool) -> (tempfile::TempDir, Vault, Arc<Probe>) {
    let decl = ear_decl(declare_roster);
    let probe = Arc::new(Probe::default());
    let listener = probe.clone();
    let body = verbs(decl.pin(), move |call| listener.run(call));
    let folder = tempfile::tempdir().unwrap();
    let args = disk(folder.path(), Start::OwnersKey, 1_000)
        .compiled(vec![decl])
        .bodies(vec![Arc::new(body)]);
    let mut b = Vault::installed(args);
    b.set_mode(
        core_checkin::classes::REVERSIBLE_WORK,
        core_checkin::Whom::Everyone,
        core_checkin::Mode::NeverAsk,
    );
    probe.hear(&mut b, ProbePlan::default());
    (folder, b, probe)
}

#[derive(Clone, Copy)]
struct Room {
    id: Id,
    place: Place,
}

impl Room {
    fn make(b: &mut Vault, place: Place) -> Self {
        let id = done_as(b.call_at(MAKE_ROOM, frame_at(place, &Nothing), place));
        Self { id, place }
    }

    fn add(self, b: &mut Vault, person: PersonId, history: History) {
        let add = RoomAdd {
            room: self.id,
            who: person.0,
            history,
            role: None,
        };
        done(b.call_at(ADD_TO_ROOM, frame_at(self.place, &add), self.place));
    }

    fn thread(self, b: &mut Vault, place: Place, people: &[PersonId]) -> Id {
        let thread = done_as(b.call_at(START_THREAD, frame_at(place, &self.id), place));
        for person in people {
            let add = ThreadAdd {
                thread,
                who: person.0,
                history: History::Full,
            };
            done(b.call_at(ADD_TO_THREAD, frame_at(place, &add), place));
        }
        thread
    }

    fn turn(
        self,
        b: &mut Vault,
        turn_place: Place,
        stamp_who: Id,
        body_author: Id,
        band: u8,
    ) -> RowKey {
        let time = b.next_time();
        let gate = &mut b.gate;
        let tag = format!("turn {}", time.recording.0);
        let session = Session {
            conv: ConversationId::of(&[b"conv", &self.id.to_stored()]),
            session: SessionId::of(&[b"sess", tag.as_bytes()]),
            author: body_author,
            place: turn_place,
            at: time.recording,
            level: band,
        };
        let conversation = Session {
            author: stamp_who,
            place: self.place,
            level: level::PUBLIC,
            ..session
        }
        .conversation(Some(Within::Room(self.id)));
        let turn = session.turn(
            TurnId::of(&[b"turn", tag.as_bytes()]),
            &format!("body of {tag}"),
            None,
            None,
        );
        let t_key = turn.key.clone();
        let batch = if gate.store.snapshot().get(&conversation.key).is_none() {
            insert([conversation, session.session(), turn])
        } else {
            insert([session.session(), turn])
        };
        let mut c = CoreCommit::new(gate, Name::new("test.turn"), tag.as_bytes()).batch(batch);
        c.actor = Holder::person(stamp_who);
        c.place = turn_place;
        land(gate, c, time).expect("turn lands");
        t_key
    }
}

fn start_project(b: &mut Vault, name: &str) -> Place {
    use core_project::moves::{NewCard, root_id};
    let project = b.start_project(NewCard {
        name: name.into(),
        goal: None,
        lead: None,
        board: vec![b.owner],
        members: Vec::new(),
        parents: vec![root_id(b.owner)],
        world: world().world,
        slice: core_project::Slice::default(),
    });
    Place {
        project: Axis::One(project.0),
        ..world()
    }
}

#[test]
fn room_n3_owner_turn_narrow_sight_and_non_entry_returns_none() {
    let (_folder, mut b, probe) = setup(true);
    let owner = b.owner.0;
    let bob = b.admit(PersonKind::Human, "bob");
    let ada = b.admit(PersonKind::Agent, "ada");
    let r1 = Room::make(&mut b, place_rel("room1"));
    let r2 = Room::make(&mut b, place_rel("room2"));
    r1.add(&mut b, ada, History::Full);
    r2.add(&mut b, bob, History::Full);
    let earlier = r1.turn(&mut b, r1.place, owner, owner, level::PRIVATE);
    let other = r2.turn(&mut b, r2.place, owner, owner, level::PRIVATE);
    probe.hear(&mut b, ProbePlan::default());
    let sealed = r1.turn(&mut b, r1.place, owner, owner, level::SEALED);
    let current = r1.turn(&mut b, r1.place, owner, owner, level::PRIVATE);
    let plan = ProbePlan {
        extra_keys: vec![earlier, other, sealed],
        roster_queries: vec![
            query(r1.id, r1.place, true),
            query(r2.id, r1.place, false),
            query(r2.id, vault_place(), false),
        ],
        ..Default::default()
    };
    let heard = probe.hear(&mut b, plan);
    heard.only_turn(&current);
    assert_eq!(heard.extra_reads, [false; 3]);
    let room = heard.roster(0);
    assert!(!room.private_thread);
    assert!(
        room.members
            .iter()
            .any(|m| m.who == ada.0 && m.agent && m.in_now)
    );
    assert!(
        room.members
            .iter()
            .all(|m| m.label.is_none() && m.stretches.is_empty())
    );
    heard.absent_from(1, 2);

    // Outside the hearing entry even this pack's own scheduled job cannot see the roster.
    let time = b.next_time();
    let gate = &mut b.gate;
    let arming = core_schedule::Arming {
        now: time.recording,
        place: vault_place(),
        this_copy: gate.copy.storage,
        armed_by: None,
    };
    let batch = core_schedule::arm(
        &gate.store.snapshot(),
        gate.tables.jobs.get(&EAR_PROBE).unwrap(),
        None,
        Some(core_schedule::Trigger::At(time.recording)),
        &core_schedule::InForce::new(),
        &arming,
    )
    .unwrap();
    let commit = CoreCommit::new(gate, Name::new("test.arm"), b"probe").batch(batch);
    land(gate, commit, time).unwrap();
    let plan = ProbePlan {
        non_entry_query: Some(query(r1.id, vault_place(), false)),
        ..Default::default()
    };
    assert_eq!(probe.hear(&mut b, plan).non_entry_roster, Some(Ok(None)));
}

#[test]
fn room_n3_writer_left_after_posting_still_heard_and_stamp_wins_over_body_author() {
    let (_folder, mut b, probe) = setup(true);
    let owner = b.owner.0;
    let bob = b.admit(PersonKind::Human, "bob");
    let room = Room::make(&mut b, place_rel("room1"));
    room.add(&mut b, bob, History::FromNow);
    let key = room.turn(&mut b, room.place, bob.0, owner, level::PRIVATE);
    let remove = RoomMember {
        room: room.id,
        who: bob.0,
    };
    done(b.call_at(REMOVE_FROM_ROOM, frame_at(room.place, &remove), room.place));
    let plan = ProbePlan {
        roster_queries: vec![query(room.id, room.place, false)],
        ..Default::default()
    };
    let heard = probe.hear(&mut b, plan);
    assert_eq!(heard.only_turn(&key).author, owner);
    heard.absent_from(0, 1);
}

#[test]
fn room_n3_missing_read_roster_declaration_refuses_entry_with_missing_power() {
    let (_folder, mut b, probe) = setup(false);
    let owner = b.owner.0;
    let room = Room::make(&mut b, place_rel("room1"));
    room.turn(&mut b, room.place, owner, owner, level::PRIVATE);
    let plan = ProbePlan {
        roster_queries: vec![query(room.id, room.place, false)],
        propagate_roster_refusal: true,
        ..Default::default()
    };
    let heard = probe.hear(&mut b, plan);
    let word = core_grant::words::MISSING_POWER;
    assert_eq!(heard.rosters, [Err(word.clone())]);
    let receipts = crate::commit::every_receipt(&b.gate.store.snapshot());
    assert!(
        receipts.iter().any(|r| r.verb == EAR_HEARD
            && r.end == ReceiptEnd::Refused
            && r.word.as_ref() == Some(&word)),
        "{receipts:?}"
    );
}

fn check_wake(b: &mut Vault, heard: Observed, admitted: &[PersonId], absent: &[PersonId]) {
    use core_scope::reader::{Proved, reader_scope};

    let at = b.next_time().recording;
    let key = heard.wrote_wake.expect("derived wake row");
    let snap = b.gate.store.snapshot();
    let row = snap.get(&key).unwrap();
    let kind = b.gate.tables.kinds.get(&EAR_WAKE).unwrap();
    let worlds = [world().world];
    let sights = [Sight {
        place: world(),
        window: Window::ALWAYS,
        floor: level::RESTRICTED,
    }];
    let visible = |who, proof| {
        let scope = reader_scope(who, at, proof);
        core_memory::plain_row_shown_to(&snap, kind, &key, &row, [&scope])
    };
    assert!(visible(b.owner.0, Proved::Owner { worlds: &worlds }));
    for (people, expected) in [(admitted, true), (absent, false)] {
        for person in people {
            assert_eq!(
                visible(person.0, Proved::Sights(&sights)),
                expected,
                "{person:?}"
            );
        }
    }
}

#[test]
fn room_n3_private_thread_shown_rows_and_derived_row_isolation() {
    let (_folder, mut b, probe) = setup(true);
    let ana = b.admit(PersonKind::Human, "ana");
    let bob = b.admit(PersonKind::Human, "bob");
    let ada = b.admit(PersonKind::Agent, "ada");
    let room = Room::make(&mut b, place_rel("room1"));
    for person in [ana, bob, ada] {
        room.add(&mut b, person, History::Full);
    }
    let place = place_rel("private-ana-ada");
    room.thread(&mut b, place, &[ana, ada]);
    let key = room.turn(&mut b, place, ana.0, ana.0, level::RESTRICTED);
    let plan = ProbePlan {
        roster_queries: vec![
            query(room.id, place, false),
            query(room.id, vault_place(), false),
        ],
        write_wake_for: Some((key.clone(), place)),
        ..Default::default()
    };
    let heard = probe.hear(&mut b, plan);
    heard.only_turn(&key);
    let roster = heard.roster(0);
    assert!(roster.private_thread);
    assert!(roster.members.iter().any(|m| m.who == ada.0 && m.agent));
    assert!(!roster.members.iter().any(|m| m.who == bob.0));
    heard.absent_from(1, 1);
    check_wake(&mut b, heard, &[ana, ada], &[bob]);
}

fn facet(at: Place, label: &str) -> Place {
    Place {
        facet: Axis::One(id(label)),
        ..at
    }
}

#[test]
fn room_n3_sub_place_room_turn_reads_room_roster_and_refuses_outside_places() {
    let (_folder, mut b, probe) = setup(true);
    let owner = b.owner.0;
    let ana = b.admit(PersonKind::Human, "ana");
    let ada = b.admit(PersonKind::Agent, "ada");
    let outsider = b.admit(PersonKind::Human, "outsider");
    let wide = Room::make(&mut b, world());
    let rel = Room::make(&mut b, place_rel("room-rel"));
    let sib = Room::make(&mut b, place_rel("room-sib"));
    for (room, person) in [(wide, ana), (wide, ada), (rel, ana), (rel, ada), (sib, ana)] {
        room.add(&mut b, person, History::Full);
    }
    let sub = facet(start_project(&mut b, "proj-a"), "facet-a");
    let key = wide.turn(&mut b, sub, ana.0, ana.0, level::PRIVATE);
    let plan = ProbePlan {
        roster_queries: vec![
            query(wide.id, sub, true),
            query(wide.id, vault_place(), false),
            query(wide.id, world(), false),
        ],
        ..Default::default()
    };
    let heard = probe.hear(&mut b, plan);
    heard.only_turn(&key);
    let roster = heard.roster(0);
    assert!(!roster.private_thread);
    for (person, agent) in [(ana, false), (ada, true)] {
        assert!(
            roster
                .members
                .iter()
                .any(|m| m.who == person.0 && m.agent == agent && m.in_now)
        );
    }
    assert!(!roster.members.iter().any(|m| m.who == outsider.0));
    assert!(
        roster
            .members
            .iter()
            .all(|m| m.label.is_none() && m.role.is_none() && m.stretches.is_empty())
    );
    assert_eq!(heard.rosters[1], Ok(None));
    assert_eq!(
        heard.rosters[2],
        Err(crate::core_body::part_a::words::OUTSIDE_THE_PLACE)
    );

    let sub = facet(rel.place, "facet-b");
    wide.turn(&mut b, world(), owner, owner, level::PRIVATE);
    rel.turn(&mut b, sub, ana.0, ana.0, level::PRIVATE);
    let plan = ProbePlan {
        roster_queries: vec![
            query(rel.id, sub, false),
            query(rel.id, world(), false),
            query(rel.id, sib.place, false),
            query(rel.id, vault_place(), false),
            query(sib.id, sib.place, false),
        ],
        ..Default::default()
    };
    let heard = probe.hear(&mut b, plan);
    let roster = heard.roster(0);
    assert!(!roster.private_thread);
    assert!(roster.members.iter().any(|m| m.who == ada.0 && m.agent));
    assert!(!roster.members.iter().any(|m| m.who == outsider.0));
    heard.absent_from(1, 4);
}

#[test]
fn room_n3_sub_place_private_thread_and_nested_threads_rosters_and_negative_places() {
    let (_folder, mut b, probe) = setup(true);
    let owner = b.owner.0;
    let ana = b.admit(PersonKind::Human, "ana");
    let ada = b.admit(PersonKind::Agent, "ada_both");
    let bob = b.admit(PersonKind::Agent, "bob_pt1");
    let cara = b.admit(PersonKind::Agent, "cara_pt2");
    let dan = b.admit(PersonKind::Agent, "dan_room");
    let wide = Room::make(&mut b, world());
    let room = Room::make(&mut b, place_rel("room-parent"));
    for person in [ana, ada, bob, cara, dan] {
        room.add(&mut b, person, History::Full);
    }
    let outer = place_rel("pt-outer");
    let inner = Place {
        project: start_project(&mut b, "pt-inner").project,
        ..outer
    };
    let thread = room.thread(&mut b, outer, &[ana, ada, bob]);
    room.thread(&mut b, inner, &[ana, ada, cara]);

    // The world turn serves the wider places. The thread itself still limits the roster.
    let sub = facet(outer, "outer-facet");
    wide.turn(&mut b, world(), owner, owner, level::PRIVATE);
    room.turn(&mut b, sub, ana.0, ana.0, level::RESTRICTED);
    let by_room = |place| query(room.id, place, true);
    let by_thread = |place| query(thread, place, true);
    let plan = ProbePlan {
        roster_queries: vec![
            by_room(sub),
            by_thread(sub),
            by_room(room.place),
            by_room(outer),
            by_room(vault_place()),
            by_thread(room.place),
            by_thread(world()),
            by_thread(vault_place()),
        ],
        ..Default::default()
    };
    let heard = probe.hear(&mut b, plan);
    let roster = heard.roster(0);
    assert!(roster.private_thread && heard.roster(1).private_thread);
    assert_eq!(roster.members, heard.roster(1).members);
    assert!(roster.members.iter().any(|m| m.who == ana.0));
    for person in [ada, bob] {
        assert!(roster.members.iter().any(|m| m.who == person.0 && m.agent));
    }
    for person in [cara, dan] {
        assert!(!roster.members.iter().any(|m| m.who == person.0));
    }
    assert!(
        roster
            .members
            .iter()
            .all(|m| m.label.is_none() && m.role.is_none() && m.stretches.is_empty())
    );
    heard.absent_from(2, 6);

    let sub = facet(inner, "inner-facet");
    wide.turn(&mut b, world(), owner, owner, level::PRIVATE);
    let turn = room.turn(&mut b, sub, ana.0, ana.0, level::RESTRICTED);
    let plan = ProbePlan {
        roster_queries: vec![
            by_room(sub),
            by_room(room.place),
            by_room(outer),
            by_room(inner),
            by_room(vault_place()),
        ],
        write_wake_for: Some((turn, sub)),
        ..Default::default()
    };
    let heard = probe.hear(&mut b, plan);
    let roster = heard.roster(0);
    assert!(roster.private_thread);
    assert!(roster.members.iter().any(|m| m.who == ana.0));
    assert!(roster.members.iter().any(|m| m.who == ada.0 && m.agent));
    for person in [bob, cara, dan] {
        assert!(!roster.members.iter().any(|m| m.who == person.0));
    }
    heard.absent_from(1, 4);
    check_wake(&mut b, heard, &[ana, ada], &[bob, cara, dan]);
}
