//! ROOM-N3 uses real hearing entries. Roster visibility depends on both the stamped
//! writer's membership and the exact places served by this batch of turns.

use super::*;
use crate::core_body::part_a::scope::{
    ADD_TO_ROOM, ADD_TO_THREAD, History, MAKE_ROOM, Nothing, REMOVE_FROM_ROOM, RoomAdd, RoomMember,
    START_THREAD, ThreadAdd,
};
use crate::open::vault_place;
use crate::types::ReceiptEnd;
use crate::walk::bench::{Bench, at, done, done_as, open_with};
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
use core_rows::conversation::{
    ConversationBody, ConversationId, SessionBody, SessionId, TABLE_CONVERSATION, TABLE_SESSION,
    TABLE_TURN, TurnBody, TurnId, Within, conversation_key, session_key, turn_key,
};
use core_rows::memory::{WriteContext, Writer, WriterClass};
use core_rows::scope::{Axis, Moment, Place, ScopeValue, Window, level};
use core_rows::store::{Batch, Draft, Expected, KindDecl, ReaderRule, RowKey, Shape, View};
use proofs_host::openings::at as frame_at;
use serde::{Deserialize, Serialize};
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

fn encode<T: Serialize>(v: &T) -> Vec<u8> {
    postcard::to_allocvec(v).expect("plain data encodes")
}

fn decode<T: for<'de> Deserialize<'de>>(bytes: &[u8]) -> T {
    postcard::from_bytes(bytes).expect("plain data decodes")
}

fn ear_decl(declare_read_roster: bool) -> Declaration {
    let mut d = Declaration::new(EAR, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.kinds =
        vec![KindDecl::new(EAR_WAKE, EAR_WAKE, Shape::Table).read_by(ReaderRule::ReadersOfSources)];
    d.effects = vec![EffectDecl {
        name: EAR_KEEP,
        guarded: false,
    }];
    d.hears = vec![TABLE_TURN];
    let heard_verb = VerbDecl {
        callers: Callers::CoreOnly,
        ..VerbDecl::write(
            EAR_HEARD,
            EAR_FORM,
            EAR_FORM,
            core_checkin::classes::STANDING_GRANT_WORK,
            Undo::Unstated,
            &[EAR_KEEP],
        )
    };
    let probe_verb = VerbDecl::write(
        EAR_PROBE,
        EAR_FORM,
        EAR_FORM,
        core_checkin::classes::REVERSIBLE_WORK,
        Undo::Unstated,
        &[EAR_KEEP],
    );
    let write_wake_verb = VerbDecl {
        place: core_pack_api::PlaceFrom::Input,
        ..VerbDecl::write(
            EAR_WRITE_WAKE,
            EAR_FORM,
            EAR_FORM,
            core_checkin::classes::REVERSIBLE_WORK,
            Undo::Unstated,
            &[EAR_KEEP],
        )
    };
    d.verbs = vec![heard_verb, probe_verb, write_wake_verb];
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
    fn only_turn(&self, key: &RowKey) {
        assert_eq!(self.turns.len(), 1);
        assert_eq!(&self.turns[0].0, key);
        assert!(self.turns[0].1.is_some());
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

#[derive(Clone, Default)]
struct Probe {
    plan: Arc<Mutex<ProbePlan>>,
    obs: Arc<Mutex<Observed>>,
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
            let kind = KindDecl::new(EAR_WAKE, EAR_WAKE, Shape::Table)
                .read_by(ReaderRule::ReadersOfSources);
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
                .put_table_row(view, &kind, &wcx, draft, &[source])?;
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

    fn hear(&self, b: &mut Bench, ms: u64, plan: ProbePlan) -> Observed {
        *self.plan.lock().unwrap() = plan;
        for ms in [ms, ms + 10] {
            b.gate.tick(at(ms), TickBudget::default());
        }
        std::mem::take(&mut *self.obs.lock().unwrap())
    }
}

fn setup(declare_roster: bool) -> (Bench, Id, Probe) {
    let decl = ear_decl(declare_roster);
    let probe = Probe::default();
    let listener = probe.clone();
    let body = verbs(decl.pin(), move |call| listener.run(call));
    let mut b = open_with(vec![decl.clone()], vec![Arc::new(body)]);
    let owner = b.gate.first_person().unwrap().0;
    let install = b.call_raw(
        b.owner,
        "install ear",
        core_pack::verbs::INSTALL,
        decl.encode(),
        core_vault::log::log_place(),
        1100,
    );
    done(install);
    use crate::core_body::part_b::checkin::{ModeChange, WRITE_MODE_ROW};
    use core_checkin::mode::{Author, Mode, ModeRow, Subject, Whom, mode_row_id};
    let author = Author::PolicyHolder(PersonId(owner));
    let about = Subject::Class(core_checkin::classes::REVERSIBLE_WORK);
    let reach = core_decls::grant::Reach::Vault;
    let row = ModeRow {
        id: mode_row_id(&about, &reach, &Whom::Everyone, &author),
        about,
        at: reach,
        whom: Whom::Everyone,
        mode: Mode::NeverAsk,
        author,
    };
    done(b.call(
        b.owner,
        "never ask reversible",
        WRITE_MODE_ROW,
        &ModeChange::Put(row),
        core_vault::log::log_place(),
        1120,
    ));
    probe.hear(&mut b, 1150, ProbePlan::default());
    (b, owner, probe)
}

#[derive(Clone, Copy)]
struct Room {
    id: Id,
    place: Place,
}

impl Room {
    fn make(b: &mut Bench, place: Place, ms: u64) -> Self {
        let id = done_as(b.call(
            b.owner,
            &format!("room {ms}"),
            MAKE_ROOM,
            &Nothing,
            place,
            ms,
        ));
        Self { id, place }
    }

    fn add(self, b: &mut Bench, person: PersonId, history: History, ms: u64) {
        let add = RoomAdd {
            room: self.id,
            who: person.0,
            history,
            role: None,
        };
        done(b.call(
            b.owner,
            &format!("add {} to {}", person.0, self.id),
            ADD_TO_ROOM,
            &add,
            self.place,
            ms,
        ));
    }

    fn thread(self, b: &mut Bench, place: Place, people: &[PersonId], ms: u64) -> Id {
        let thread = done_as(b.call(
            b.owner,
            &format!("thread {ms}"),
            START_THREAD,
            &self.id,
            place,
            ms,
        ));
        for (i, person) in people.iter().enumerate() {
            let add = ThreadAdd {
                thread,
                who: person.0,
                history: History::Full,
            };
            done(b.call(
                b.owner,
                &format!("invite {ms} {i}"),
                ADD_TO_THREAD,
                &add,
                place,
                ms + 1 + i as u64,
            ));
        }
        thread
    }

    fn turn(
        self,
        b: &mut Bench,
        turn_place: Place,
        stamp_who: Id,
        body_author: Id,
        band: u8,
        ms: u64,
    ) -> RowKey {
        let gate = &mut b.gate;
        let tag = format!("turn {ms}");
        let room = self.id;
        let conv_place = self.place;
        let conv_id = ConversationId::of(&[b"conv", &room.to_stored()]);
        let conv_key = conversation_key(conv_id);
        let sess_id = SessionId::of(&[b"sess", tag.as_bytes()]);
        let sess_key = session_key(conv_id, sess_id);
        let turn_id = TurnId::of(&[b"turn", tag.as_bytes()]);
        let t_key = turn_key(conv_id, turn_id);
        let mut batch = Batch::new();
        if gate.store.snapshot().get(&conv_key).is_none() {
            let conv = ConversationBody {
                person: stamp_who,
                at: Moment(ms),
                level: level::PUBLIC,
                within: Some(Within::Room(room)),
                kept: Vec::new(),
            };
            batch = batch
                .expect(conv_key.clone(), Expected::Absent)
                .put(Draft::in_form(conv_key, TABLE_CONVERSATION, conv_place, &conv).unwrap());
        }
        let sess = SessionBody {
            conversation: conv_id,
            at: Moment(ms),
            anchor: None,
            seated: None,
            level: band,
            kept: Vec::new(),
        };
        let turn = TurnBody {
            conversation: conv_id,
            session: sess_id,
            author: body_author,
            at: Moment(ms),
            follows: None,
            thread: None,
            text: format!("body of {tag}"),
            level: band,
            kept: Vec::new(),
        };
        batch = batch
            .expect(sess_key.clone(), Expected::Absent)
            .put(Draft::in_form(sess_key, TABLE_SESSION, turn_place, &sess).unwrap())
            .expect(t_key.clone(), Expected::Absent)
            .put(Draft::in_form(t_key.clone(), TABLE_TURN, turn_place, &turn).unwrap());
        let mut c = CoreCommit::new(gate, Name::new("test.turn"), tag.as_bytes()).batch(batch);
        c.actor = Holder::person(stamp_who);
        c.place = turn_place;
        land(gate, c, at(ms)).expect("turn lands");
        t_key
    }
}
fn admit_person(gate: &mut Gate, owner: Id, label: &str, kind: PersonKind, ms: u64) -> PersonId {
    let person = PersonId(id(label));
    let row = core_people::person::PersonRow {
        person,
        kind,
        standing: core_people::Standing::In,
        label: label.into(),
        first: false,
        face: None,
    };
    let draft = core_people::person::person_draft(&row, world());
    let mut c = CoreCommit::new(gate, Name::new("test.admit"), label.as_bytes())
        .batch(Batch::new().put(draft));
    c.actor = Holder::person(owner);
    land(gate, c, at(ms)).expect("person row lands");
    std::sync::Arc::make_mut(&mut gate.folded)
        .people
        .admit(person, kind);
    person
}
fn scope_for(who: Id, is_owner: bool, at: Moment) -> ScopeValue {
    if is_owner {
        core_scope::reader::reader_scope(
            who,
            at,
            core_scope::reader::Proved::Owner {
                worlds: &[world().world],
            },
        )
    } else {
        core_scope::reader::reader_scope(
            who,
            at,
            core_scope::reader::Proved::Sights(&[core_rows::scope::Sight {
                place: world(),
                window: Window::ALWAYS,
                floor: level::RESTRICTED,
            }]),
        )
    }
}
fn start_project(b: &mut Bench, owner: Id, name: &str, ms: u64) -> Place {
    use crate::core_body::part_a::project as project_body;
    use core_project::moves::{NewCard, birth_of, root_id};
    use core_project::{CardId, SignedRevision, Slice};

    let owner_person = PersonId(owner);
    let card = NewCard {
        name: name.into(),
        goal: None,
        lead: None,
        board: vec![owner_person],
        members: Vec::new(),
        parents: vec![root_id(owner_person)],
        world: world().world,
        slice: Slice::default(),
    };

    let proposal = project_body::CardProposal {
        card,
        shown_to: owner_person,
    };
    let card_id: CardId = done_as(b.call(
        b.owner,
        &format!("propose {name}"),
        project_body::PROPOSE,
        &proposal,
        vault_place(),
        ms,
    ));
    let stored = core_project::moves::card(&b.gate.store.snapshot(), card_id).unwrap();
    let birth =
        SignedRevision::sign(birth_of(&stored), owner_person, &b.gate.keystore, &b.owner).unwrap();
    let start = project_body::StartInput {
        card: card_id,
        signed: Some(birth),
    };
    let started: project_body::Started = done_as(b.call(
        b.owner,
        &format!("start {name}"),
        project_body::START,
        &start,
        vault_place(),
        ms + 1,
    ));
    Place {
        project: Axis::One(started.project.0),
        ..world()
    }
}

#[test]
fn room_n3_owner_turn_narrow_sight_and_non_entry_returns_none() {
    let (mut b, owner, probe) = setup(true);
    let bob = admit_person(&mut b.gate, owner, "bob", PersonKind::Human, 1200);
    let ada = admit_person(&mut b.gate, owner, "ada", PersonKind::Agent, 1201);
    let r1 = Room::make(&mut b, place_rel("room1"), 1300);
    let r2 = Room::make(&mut b, place_rel("room2"), 1301);
    r1.add(&mut b, ada, History::Full, 1302);
    r2.add(&mut b, bob, History::Full, 1303);
    let earlier = r1.turn(&mut b, r1.place, owner, owner, level::PRIVATE, 1400);
    let other = r2.turn(&mut b, r2.place, owner, owner, level::PRIVATE, 1401);
    probe.hear(&mut b, 1450, ProbePlan::default());
    let sealed = r1.turn(&mut b, r1.place, owner, owner, level::SEALED, 1500);
    let current = r1.turn(&mut b, r1.place, owner, owner, level::PRIVATE, 1501);
    let plan = ProbePlan {
        extra_keys: vec![earlier, other, sealed],
        roster_queries: vec![
            query(r1.id, r1.place, true),
            query(r2.id, r1.place, false),
            query(r2.id, vault_place(), false),
        ],
        ..Default::default()
    };
    let heard = probe.hear(&mut b, 1550, plan);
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
    let gate = &mut b.gate;
    let job = gate
        .tables
        .jobs
        .iter()
        .find(|d| d.what.name == EAR_PROBE)
        .unwrap()
        .what
        .clone();
    let arming = core_schedule::Arming {
        now: Moment(1600),
        place: vault_place(),
        this_copy: gate.copy.storage,
        armed_by: None,
    };
    let batch = core_schedule::arm(
        &gate.store.snapshot(),
        &job,
        None,
        Some(core_schedule::Trigger::At(Moment(1600))),
        &core_schedule::InForce::new(),
        &arming,
    )
    .unwrap();
    let commit = CoreCommit::new(gate, Name::new("test.arm"), b"probe").batch(batch);
    land(gate, commit, at(1600)).unwrap();
    let plan = ProbePlan {
        non_entry_query: Some(query(r1.id, vault_place(), false)),
        ..Default::default()
    };
    assert_eq!(
        probe.hear(&mut b, 1650, plan).non_entry_roster,
        Some(Ok(None))
    );
}

#[test]
fn room_n3_writer_left_after_posting_still_heard_and_stamp_wins_over_body_author() {
    let (mut b, owner, probe) = setup(true);
    let bob = admit_person(&mut b.gate, owner, "bob", PersonKind::Human, 1200);
    let room = Room::make(&mut b, place_rel("room1"), 1300);
    room.add(&mut b, bob, History::FromNow, 1350);
    let key = room.turn(&mut b, room.place, bob.0, owner, level::PRIVATE, 1400);
    let remove = RoomMember {
        room: room.id,
        who: bob.0,
    };
    done(b.call(
        b.owner,
        "remove bob",
        REMOVE_FROM_ROOM,
        &remove,
        room.place,
        1500,
    ));
    let plan = ProbePlan {
        roster_queries: vec![query(room.id, room.place, false)],
        ..Default::default()
    };
    let heard = probe.hear(&mut b, 1600, plan);
    heard.only_turn(&key);
    heard.absent_from(0, 1);
}

#[test]
fn room_n3_missing_read_roster_declaration_refuses_entry_with_missing_power() {
    let (mut b, owner, probe) = setup(false);
    let room = Room::make(&mut b, place_rel("room1"), 1300);
    room.turn(&mut b, room.place, owner, owner, level::PRIVATE, 1400);
    let plan = ProbePlan {
        roster_queries: vec![query(room.id, room.place, false)],
        propagate_roster_refusal: true,
        ..Default::default()
    };
    let heard = probe.hear(&mut b, 1500, plan);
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

fn check_wake(
    b: &Bench,
    heard: Observed,
    ms: u64,
    owner: Id,
    admitted: &[PersonId],
    absent: &[PersonId],
) {
    let key = heard.wrote_wake.expect("derived wake row");
    let snap = b.gate.store.snapshot();
    let row = snap.get(&key).unwrap();
    let kind = b.gate.tables.kinds.get(&EAR_WAKE).unwrap();
    let visible = |who| {
        let s = scope_for(who, who == owner, Moment(ms));
        core_memory::plain_row_shown_to(&snap, kind, &key, &row, [&s])
    };
    assert!(visible(owner));
    for person in admitted {
        assert!(visible(person.0), "{person:?}");
    }
    for person in absent {
        assert!(!visible(person.0), "{person:?}");
    }
}

#[test]
fn room_n3_private_thread_shown_rows_and_derived_row_isolation() {
    let (mut b, owner, probe) = setup(true);
    let ana = admit_person(&mut b.gate, owner, "ana", PersonKind::Human, 1200);
    let bob = admit_person(&mut b.gate, owner, "bob", PersonKind::Human, 1201);
    let ada = admit_person(&mut b.gate, owner, "ada", PersonKind::Agent, 1202);
    let room = Room::make(&mut b, place_rel("room1"), 1300);
    for person in [ana, bob, ada] {
        room.add(&mut b, person, History::Full, 1310);
    }
    let place = place_rel("private-ana-ada");
    room.thread(&mut b, place, &[ana, ada], 1320);
    let key = room.turn(&mut b, place, ana.0, ana.0, level::RESTRICTED, 1400);
    let plan = ProbePlan {
        roster_queries: vec![
            query(room.id, place, false),
            query(room.id, vault_place(), false),
        ],
        write_wake_for: Some((key.clone(), place)),
        ..Default::default()
    };
    let heard = probe.hear(&mut b, 1500, plan);
    heard.only_turn(&key);
    let roster = heard.roster(0);
    assert!(roster.private_thread);
    assert!(roster.members.iter().any(|m| m.who == ada.0 && m.agent));
    assert!(!roster.members.iter().any(|m| m.who == bob.0));
    heard.absent_from(1, 1);
    check_wake(&b, heard, 1600, owner, &[ana, ada], &[bob]);
}

fn facet(at: Place, label: &str) -> Place {
    Place {
        facet: Axis::One(id(label)),
        ..at
    }
}

#[test]
fn room_n3_sub_place_room_turn_reads_room_roster_and_refuses_outside_places() {
    let (mut b, owner, probe) = setup(true);
    let ana = admit_person(&mut b.gate, owner, "ana", PersonKind::Human, 1200);
    let ada = admit_person(&mut b.gate, owner, "ada", PersonKind::Agent, 1201);
    let outsider = admit_person(&mut b.gate, owner, "outsider", PersonKind::Human, 1202);
    let wide = Room::make(&mut b, world(), 1300);
    let rel = Room::make(&mut b, place_rel("room-rel"), 1301);
    let sib = Room::make(&mut b, place_rel("room-sib"), 1302);
    for (i, (room, person)) in [(wide, ana), (wide, ada), (rel, ana), (rel, ada), (sib, ana)]
        .into_iter()
        .enumerate()
    {
        room.add(&mut b, person, History::Full, 1310 + i as u64);
    }
    let sub = facet(start_project(&mut b, owner, "proj-a", 1320), "facet-a");
    let key = wide.turn(&mut b, sub, ana.0, ana.0, level::PRIVATE, 1400);
    let plan = ProbePlan {
        roster_queries: vec![
            query(wide.id, sub, true),
            query(wide.id, vault_place(), false),
            query(wide.id, world(), false),
        ],
        ..Default::default()
    };
    let heard = probe.hear(&mut b, 1500, plan);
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
    wide.turn(&mut b, world(), owner, owner, level::PRIVATE, 1600);
    rel.turn(&mut b, sub, ana.0, ana.0, level::PRIVATE, 1601);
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
    let heard = probe.hear(&mut b, 1700, plan);
    let roster = heard.roster(0);
    assert!(!roster.private_thread);
    assert!(roster.members.iter().any(|m| m.who == ada.0 && m.agent));
    assert!(!roster.members.iter().any(|m| m.who == outsider.0));
    heard.absent_from(1, 4);
}

#[test]
fn room_n3_sub_place_private_thread_and_nested_threads_rosters_and_negative_places() {
    let (mut b, owner, probe) = setup(true);
    let ana = admit_person(&mut b.gate, owner, "ana", PersonKind::Human, 1200);
    let ada = admit_person(&mut b.gate, owner, "ada_both", PersonKind::Agent, 1201);
    let bob = admit_person(&mut b.gate, owner, "bob_pt1", PersonKind::Agent, 1202);
    let cara = admit_person(&mut b.gate, owner, "cara_pt2", PersonKind::Agent, 1203);
    let dan = admit_person(&mut b.gate, owner, "dan_room", PersonKind::Agent, 1204);
    let wide = Room::make(&mut b, world(), 1300);
    let room = Room::make(&mut b, place_rel("room-parent"), 1301);
    for (i, person) in [ana, ada, bob, cara, dan].into_iter().enumerate() {
        room.add(&mut b, person, History::Full, 1310 + i as u64);
    }
    let outer = place_rel("pt-outer");
    let inner = Place {
        project: start_project(&mut b, owner, "pt-inner", 1316).project,
        ..outer
    };
    let thread = room.thread(&mut b, outer, &[ana, ada, bob], 1320);
    room.thread(&mut b, inner, &[ana, ada, cara], 1330);

    // The world turn serves the wider places. The thread itself still limits the roster.
    let sub = facet(outer, "outer-facet");
    wide.turn(&mut b, world(), owner, owner, level::PRIVATE, 1400);
    room.turn(&mut b, sub, ana.0, ana.0, level::RESTRICTED, 1401);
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
    let heard = probe.hear(&mut b, 1500, plan);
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
    wide.turn(&mut b, world(), owner, owner, level::PRIVATE, 1600);
    let turn = room.turn(&mut b, sub, ana.0, ana.0, level::RESTRICTED, 1601);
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
    let heard = probe.hear(&mut b, 1700, plan);
    let roster = heard.roster(0);
    assert!(roster.private_thread);
    assert!(roster.members.iter().any(|m| m.who == ana.0));
    assert!(roster.members.iter().any(|m| m.who == ada.0 && m.agent));
    for person in [bob, cara, dan] {
        assert!(!roster.members.iter().any(|m| m.who == person.0));
    }
    heard.absent_from(1, 4);
    check_wake(&b, heard, 1800, owner, &[ana, ada], &[bob, cara, dan]);
}
