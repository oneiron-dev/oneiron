//! Need ROOM-N3 (Design 12:33 + 14:01): the one core hearing rule for kept rows.
//!
//! Proves directly in `core-gate` (over a rooted `Gate` with real Scope rosters and real ticks):
//! 1. Owner's turn runs the hearing entry, which reads every field of THAT turn and its room's
//!    roster ONLY — while reading any other kept row (earlier turn of this room not in stretch,
//!    turn of another room, sealed row) and another room's roster all answer absent / `None`;
//!    non-entry acts of the same pack calling `scope.read_roster` answer `None`.
//! 2. Writer provenance comes strictly from `row.stamp.who`, never from `TurnBody::author`, and
//!    "as of the turn" still hears a turn whose writer left after posting while `scope.read_roster`
//!    checks who is in NOW (and answers `None`).
//! 3. Pack declaration enforcement: a hearing pack that omits `scope.read_roster` from
//!    `grant_asked.powers` is refused with `grant.missing_power`.
//! 4. Shown-rows accounting & private-thread isolation: both the heard turn and the roster row
//!    enter `out.shown`/`out.sources`, a derived `ReadersOfSources` row written from a private
//!    thread turn is readable ONLY by that private thread's members and the Owner, and a private
//!    thread turn cannot widen `scope.read_roster` to the outer room.

use super::*;
use crate::core_body::part_a::scope::{
    ADD_TO_ROOM, ADD_TO_THREAD, History, MAKE_ROOM, Nothing, REMOVE_FROM_ROOM, RoomAdd, RoomMember,
    START_THREAD, ThreadAdd,
};
use crate::open::{OpenArgs, Start, StoreAt, vault_place};
use crate::types::{CallAnswer, CallId, CallReq, Ports, Receipt, ReceiptEnd};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_decls::grant::{Holder, powers};
use core_decls::schedule::{JobDecl, When};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, Callers, CompiledBody, CoreCalls, Declaration,
    EffectDecl, HeardChanges, HookOutcome, HookPoint, InnerCall, Pin, READ_ROSTER, ScopeRoster,
    ScopeRosterQuery, Undo, VerbDecl, Version,
};
use core_people::{PersonId, PersonKind};
use core_rows::conversation::{
    ConversationBody, ConversationId, SessionBody, SessionId, TABLE_CONVERSATION, TABLE_SESSION,
    TABLE_TURN, TurnBody, TurnId, Within, conversation_key, session_key, turn_key,
};
use core_rows::memory::{WriteContext, Writer, WriterClass};
use core_rows::scope::{Axis, Moment, Place, Window, level};
use core_rows::store::{Batch, Draft, Expected, KindDecl, ReaderRule, RowKey, Shape, View};
use core_secret::Keystore;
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

fn at(ms: u64) -> Times {
    Times {
        recording: Moment(ms),
        authority: Moment(ms),
    }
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

fn owner_call<T: Serialize>(
    gate: &mut Gate,
    tag: &str,
    verb: &Name,
    args: &T,
    place: Place,
    t: Times,
) -> CallAnswer {
    let call = CallId::of(&[tag.as_bytes()]);
    let mut frame = ActInput {
        args: encode(args),
        ..ActInput::default()
    };
    if gate
        .tables
        .verbs
        .get(verb)
        .is_some_and(|e| e.decl.place == core_pack_api::PlaceFrom::Input)
    {
        frame.place = Some(place);
    }
    let presented = gate
        .present_signing_key(call, t)
        .expect("machine holds Owner signing key");
    gate.call(
        CallReq {
            call,
            verb: verb.clone(),
            input: frame.encode(),
            presented,
            for_whom: None,
            place,
        },
        t,
    )
}

fn done(answer: CallAnswer) -> (Vec<u8>, Receipt) {
    match answer {
        CallAnswer::Done { output, receipt } => (output, receipt),
        other => panic!("expected Done, got {other:?}"),
    }
}

/// What the probe hearing entry observed during its run.
#[derive(Clone, Debug, Default)]
struct Observed {
    heard_keys: Vec<RowKey>,
    read_turn: Vec<(RowKey, Option<TurnBody>)>,
    extra_reads: Vec<(String, bool)>,
    rosters: Vec<(String, Result<Option<ScopeRoster>, Name>)>,
    wrote_wake: Option<RowKey>,
    non_entry_roster: Option<Result<Option<ScopeRoster>, Name>>,
}

#[derive(Clone)]
struct ProbePlan {
    extra_keys: Vec<(String, RowKey)>,
    roster_queries: Vec<(String, Place, ScopeRosterQuery)>,
    write_wake_for: Option<(RowKey, Place)>,
    propagate_roster_refusal: bool,
    non_entry_query: Option<(Place, ScopeRosterQuery)>,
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

struct EarBody {
    decl: Declaration,
    plan: Arc<Mutex<ProbePlan>>,
    obs: Arc<Mutex<Observed>>,
}

impl CompiledBody for EarBody {
    fn pin(&self) -> Pin {
        self.decl.pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let plan = self.plan.lock().unwrap().clone();
        if name == &EAR_PROBE {
            if let Some((place, q)) = plan.non_entry_query {
                let raw = ActInput {
                    place: Some(place),
                    args: encode(&q),
                    ..ActInput::default()
                }
                .encode();
                let res = match core.call_verb(&READ_ROSTER, &raw) {
                    InnerCall::Done(bytes) => Ok(decode::<Option<ScopeRoster>>(&bytes)),
                    InnerCall::Refused(r) => Err(r.word),
                    other => panic!("unexpected inner answer: {other:?}"),
                };
                self.obs.lock().unwrap().non_entry_roster = Some(res);
            }
            return Ok(Answer::default());
        }
        if name == &EAR_WRITE_WAKE {
            let frame: ActInput = decode(input);
            let source: RowKey = decode(&frame.args);
            let wake_key = RowKey::by_id(EAR_WAKE, id("derived wake"));
            let wake_kind = KindDecl::new(EAR_WAKE, EAR_WAKE, Shape::Table)
                .read_by(ReaderRule::ReadersOfSources);
            let draft = Draft::of(wake_key.clone(), EAR_WAKE, cx.place, &"wake".to_string());
            let wcx = WriteContext {
                writer: Writer {
                    id: cx.actor.id,
                    class: WriterClass::Outside,
                },
                at: cx.at,
            };
            let batch = core
                .memory()
                .put_table_row(view, &wake_kind, &wcx, draft, &[source])?;
            return Ok(Answer {
                output: encode(&wake_key),
                batch,
                ..Answer::default()
            });
        }
        assert_eq!(name, &EAR_HEARD);
        let heard = HeardChanges::read(input)?;
        let mut obs = self.obs.lock().unwrap();
        for ch in &heard.changes {
            obs.heard_keys.push(ch.key.clone());
            let body = view
                .get(&ch.key)
                .and_then(|row| row.read_in_form::<TurnBody>().ok());
            obs.read_turn.push((ch.key.clone(), body));
        }
        for (label, key) in &plan.extra_keys {
            obs.extra_reads
                .push((label.clone(), view.get(key).is_some()));
        }
        for (label, place, q) in &plan.roster_queries {
            let raw = ActInput {
                place: Some(*place),
                args: encode(q),
                ..ActInput::default()
            }
            .encode();
            match core.call_verb(&READ_ROSTER, &raw) {
                InnerCall::Done(bytes) => {
                    obs.rosters
                        .push((label.clone(), Ok(decode::<Option<ScopeRoster>>(&bytes))));
                }
                InnerCall::Refused(r) => {
                    obs.rosters.push((label.clone(), Err(r.word.clone())));
                    if plan.propagate_roster_refusal {
                        return Err(r);
                    }
                }
                other => panic!("unexpected read_roster answer: {other:?}"),
            }
        }
        drop(obs);
        if let Some((source, place)) = plan.write_wake_for {
            let raw = ActInput {
                place: Some(place),
                args: encode(&source),
                ..ActInput::default()
            }
            .encode();
            match core.call_verb(&EAR_WRITE_WAKE, &raw) {
                InnerCall::Done(bytes) => {
                    self.obs.lock().unwrap().wrote_wake = Some(decode(&bytes));
                }
                other => panic!("expected EAR_WRITE_WAKE to succeed, got {other:?}"),
            }
        }
        Ok(Answer::default())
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

fn open_with_ear(
    dir: &tempfile::TempDir,
    declare_read_roster: bool,
    plan: ProbePlan,
) -> (Gate, Id, Arc<Mutex<ProbePlan>>, Arc<Mutex<Observed>>) {
    let decl = ear_decl(declare_read_roster);
    let plan = Arc::new(Mutex::new(plan));
    let obs = Arc::new(Mutex::new(Observed::default()));
    let body = Arc::new(EarBody {
        decl: decl.clone(),
        plan: plan.clone(),
        obs: obs.clone(),
    });
    let mut gate = Gate::open(OpenArgs {
        store: StoreAt::Folder(dir.path().join("vault")),
        keystore: Keystore::open(&dir.path().join("keys")).expect("keystore opens"),
        compiled: vec![decl.clone()],
        bodies: vec![body],
        ports: Ports::default(),
        start: Start::OwnersKey,
        first_person: "Ann".into(),
        times: at(1_000),
    })
    .expect("rooted Gate opens");
    let owner = gate.first_person().expect("first person").0;
    let install_call = CallId::of(&[b"install ear"]);
    let install_req = CallReq {
        call: install_call,
        verb: Name::new("pack.install"),
        input: ActInput {
            args: decl.encode(),
            ..ActInput::default()
        }
        .encode(),
        presented: gate
            .present_signing_key(install_call, at(1_100))
            .expect("machine holds Owner signing key"),
        for_whom: None,
        place: core_vault::log::log_place(),
    };
    done(gate.call(install_req, at(1_100)));
    // Allow reversible work without Check-in holds so nested `ear.write_wake` and `ear.probe` run.
    let author = core_checkin::mode::Author::PolicyHolder(PersonId(owner));
    let about = core_checkin::mode::Subject::Class(core_checkin::classes::REVERSIBLE_WORK);
    let mode_row = core_checkin::mode::ModeRow {
        id: core_checkin::mode::mode_row_id(
            &about,
            &core_decls::grant::Reach::Vault,
            &core_checkin::mode::Whom::Everyone,
            &author,
        ),
        about,
        at: core_decls::grant::Reach::Vault,
        whom: core_checkin::mode::Whom::Everyone,
        mode: core_checkin::mode::Mode::NeverAsk,
        author,
    };
    done(owner_call(
        &mut gate,
        "never ask reversible",
        &crate::core_body::part_b::checkin::WRITE_MODE_ROW,
        &crate::core_body::part_b::checkin::ModeChange::Put(mode_row),
        core_vault::log::log_place(),
        at(1_120),
    ));
    // Bring `ear` into force and initialize its feed cursor.
    for ms in [1_150, 1_160] {
        gate.tick(at(ms), TickBudget::default());
    }
    (gate, owner, plan, obs)
}

/// Adds a person directly into People's part + person row so we can add them to Scope rosters.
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
    gate.folded.people.admit(person, kind);
    person
}

/// Commits a room conversation + session (once) and one turn stamped by `stamp_who` at `ms`,
/// with `body_author` inside `TurnBody` (so tests can verify writer provenance ignores `body.author`).
#[allow(clippy::too_many_arguments)]
fn write_turn(
    gate: &mut Gate,
    tag: &str,
    room: Id,
    conv_place: Place,
    turn_place: Place,
    stamp_who: Id,
    body_author: Id,
    band: u8,
    ms: u64,
) -> RowKey {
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

fn empty_plan() -> ProbePlan {
    ProbePlan {
        extra_keys: Vec::new(),
        roster_queries: Vec::new(),
        write_wake_for: None,
        propagate_roster_refusal: false,
        non_entry_query: None,
    }
}

#[test]
fn room_n3_owner_turn_narrow_sight_and_non_entry_returns_none() {
    let dir = tempfile::tempdir().unwrap();
    let (mut gate, owner, plan, obs) = open_with_ear(&dir, true, empty_plan());
    let bob = admit_person(&mut gate, owner, "bob", PersonKind::Human, 1_200);
    let ada = admit_person(&mut gate, owner, "ada", PersonKind::Agent, 1_201);

    let r1_place = place_rel("room1");
    let r2_place = place_rel("room2");
    let r1: Id = decode(
        &done(owner_call(
            &mut gate,
            "mk r1",
            &MAKE_ROOM,
            &Nothing,
            r1_place,
            at(1_300),
        ))
        .0,
    );
    let r2: Id = decode(
        &done(owner_call(
            &mut gate,
            "mk r2",
            &MAKE_ROOM,
            &Nothing,
            r2_place,
            at(1_301),
        ))
        .0,
    );
    done(owner_call(
        &mut gate,
        "add ada r1",
        &ADD_TO_ROOM,
        &RoomAdd {
            room: r1,
            who: ada.0,
            history: History::Full,
            role: None,
        },
        r1_place,
        at(1_302),
    ));
    done(owner_call(
        &mut gate,
        "add bob r2",
        &ADD_TO_ROOM,
        &RoomAdd {
            room: r2,
            who: bob.0,
            history: History::Full,
            role: None,
        },
        r2_place,
        at(1_303),
    ));

    // Write an earlier turn in r1 and a turn in r2, and let `ear` finish that first stretch so
    // neither is in the second stretch.
    let earlier_r1 = write_turn(
        &mut gate,
        "earlier r1",
        r1,
        r1_place,
        r1_place,
        owner,
        owner,
        level::PRIVATE,
        1_400,
    );
    let other_r2 = write_turn(
        &mut gate,
        "other r2",
        r2,
        r2_place,
        r2_place,
        owner,
        owner,
        level::PRIVATE,
        1_401,
    );
    for ms in [1_450, 1_460] {
        gate.tick(at(ms), TickBudget::default());
    }
    *obs.lock().unwrap() = Observed::default();

    // Now write a SEALED turn by Owner AND a PRIVATE turn by Owner in r1.
    let sealed_r1 = write_turn(
        &mut gate,
        "sealed r1",
        r1,
        r1_place,
        r1_place,
        owner,
        owner,
        level::SEALED,
        1_500,
    );
    let owner_r1 = write_turn(
        &mut gate,
        "owner r1",
        r1,
        r1_place,
        r1_place,
        owner,
        owner,
        level::PRIVATE,
        1_501,
    );

    *plan.lock().unwrap() = ProbePlan {
        extra_keys: vec![
            ("earlier_r1".into(), earlier_r1.clone()),
            ("other_r2".into(), other_r2.clone()),
            ("sealed_r1".into(), sealed_r1.clone()),
        ],
        roster_queries: vec![
            (
                "r1".into(),
                r1_place,
                ScopeRosterQuery {
                    of: r1,
                    within: Window::ALWAYS,
                    labels: true,
                },
            ),
            (
                "r2_at_r1".into(),
                r1_place,
                ScopeRosterQuery {
                    of: r2,
                    within: Window::ALWAYS,
                    labels: false,
                },
            ),
            (
                "r2_at_vault".into(),
                vault_place(),
                ScopeRosterQuery {
                    of: r2,
                    within: Window::ALWAYS,
                    labels: false,
                },
            ),
        ],
        write_wake_for: None,
        propagate_roster_refusal: false,
        non_entry_query: Some((
            vault_place(),
            ScopeRosterQuery {
                of: r1,
                within: Window::ALWAYS,
                labels: false,
            },
        )),
    };

    for ms in [1_550, 1_560] {
        gate.tick(at(ms), TickBudget::default());
    }

    let got = obs.lock().unwrap().clone();
    assert_eq!(
        got.heard_keys,
        vec![owner_r1.clone()],
        "sealed turn is NOT heard"
    );
    assert_eq!(got.read_turn.len(), 1);
    assert!(
        got.read_turn[0].1.is_some(),
        "entry reads every field of Owner's non-sealed turn"
    );
    assert_eq!(
        got.extra_reads,
        vec![
            ("earlier_r1".into(), false),
            ("other_r2".into(), false),
            ("sealed_r1".into(), false),
        ],
        "from the Owner's turn act, every other kept row (earlier turn, other room, sealed row) answers absent"
    );
    let r1_roster = got.rosters[0]
        .1
        .as_ref()
        .expect("r1 query succeeds")
        .as_ref()
        .expect("r1 roster answered");
    assert!(!r1_roster.private_thread);
    assert!(
        r1_roster
            .members
            .iter()
            .any(|m| m.who == ada.0 && m.agent && m.in_now)
    );
    assert!(
        r1_roster
            .members
            .iter()
            .all(|m| m.label.is_none() && m.stretches.is_empty())
    );
    assert_eq!(
        got.rosters[1].1,
        Ok(None),
        "room not in stretch answers None"
    );
    assert_eq!(
        got.rosters[2].1,
        Ok(None),
        "room not in stretch at vault_place answers None"
    );

    // Non-entry act of the SAME pack (which holds scope.read_roster): arm ear.probe and tick.
    let job = gate
        .tables
        .jobs
        .iter()
        .find(|d| d.what.name == EAR_PROBE)
        .expect("ear.probe job")
        .what
        .clone();
    let arming = core_schedule::Arming {
        now: Moment(1_600),
        place: vault_place(),
        this_copy: gate.copy.storage,
        armed_by: None,
    };
    let arm_batch = core_schedule::arm(
        &gate.store.snapshot(),
        &job,
        None,
        Some(core_schedule::Trigger::At(Moment(1_600))),
        &core_schedule::InForce::new(),
        &arming,
    )
    .expect("arm ear.probe");
    let arm_commit = CoreCommit::new(&gate, Name::new("test.arm"), b"probe").batch(arm_batch);
    land(&mut gate, arm_commit, at(1_600)).unwrap();
    for ms in [1_650, 1_660] {
        gate.tick(at(ms), TickBudget::default());
    }
    assert_eq!(
        obs.lock().unwrap().non_entry_roster,
        Some(Ok(None)),
        "scope.read_roster from a non-entry pack act answers None"
    );
}

#[test]
fn room_n3_writer_left_after_posting_still_heard_and_stamp_wins_over_body_author() {
    let dir = tempfile::tempdir().unwrap();
    let (mut gate, owner, plan, obs) = open_with_ear(&dir, true, empty_plan());
    let bob = admit_person(&mut gate, owner, "bob", PersonKind::Human, 1_200);
    let r1_place = place_rel("room1");
    let r1: Id = decode(
        &done(owner_call(
            &mut gate,
            "mk r1",
            &MAKE_ROOM,
            &Nothing,
            r1_place,
            at(1_300),
        ))
        .0,
    );
    done(owner_call(
        &mut gate,
        "add bob",
        &ADD_TO_ROOM,
        &RoomAdd {
            room: r1,
            who: bob.0,
            history: History::FromNow,
            role: None,
        },
        r1_place,
        at(1_350),
    ));

    // Bob posts at t=1400 with `TurnBody::author` forged to `owner`, then is removed at t=1500
    // BEFORE the tick runs at t=1600.
    let bobs_turn = write_turn(
        &mut gate,
        "bob turn",
        r1,
        r1_place,
        r1_place,
        bob.0,
        owner,
        level::PRIVATE,
        1_400,
    );
    done(owner_call(
        &mut gate,
        "remove bob",
        &REMOVE_FROM_ROOM,
        &RoomMember {
            room: r1,
            who: bob.0,
        },
        r1_place,
        at(1_500),
    ));
    *plan.lock().unwrap() = ProbePlan {
        roster_queries: vec![(
            "r1".into(),
            r1_place,
            ScopeRosterQuery {
                of: r1,
                within: Window::ALWAYS,
                labels: false,
            },
        )],
        ..empty_plan()
    };

    for ms in [1_600, 1_610] {
        gate.tick(at(ms), TickBudget::default());
    }
    let got = obs.lock().unwrap().clone();
    assert_eq!(
        got.heard_keys,
        vec![bobs_turn],
        "writer who left after posting is still heard as of the turn"
    );
    assert!(got.read_turn[0].1.is_some(), "entry reads Bob's turn");
    assert_eq!(
        got.rosters,
        vec![("r1".into(), Ok(None))],
        "scope.read_roster uses row.stamp.who (Bob, now out) — NEVER TurnBody::author (Owner)!"
    );
}

#[test]
fn room_n3_missing_read_roster_declaration_refuses_entry_with_missing_power() {
    let dir = tempfile::tempdir().unwrap();
    let (mut gate, owner, plan, obs) = open_with_ear(&dir, false, empty_plan());
    let r1_place = place_rel("room1");
    let r1: Id = decode(
        &done(owner_call(
            &mut gate,
            "mk r1",
            &MAKE_ROOM,
            &Nothing,
            r1_place,
            at(1_300),
        ))
        .0,
    );
    let _turn = write_turn(
        &mut gate,
        "owner turn",
        r1,
        r1_place,
        r1_place,
        owner,
        owner,
        level::PRIVATE,
        1_400,
    );
    *plan.lock().unwrap() = ProbePlan {
        roster_queries: vec![(
            "r1".into(),
            r1_place,
            ScopeRosterQuery {
                of: r1,
                within: Window::ALWAYS,
                labels: false,
            },
        )],
        propagate_roster_refusal: true,
        ..empty_plan()
    };

    let mut refused = Vec::new();
    for ms in [1_500, 1_510] {
        let rep = gate.tick(at(ms), TickBudget::default());
        refused.extend(rep.refused.into_iter().map(|r| r.word));
    }
    assert_eq!(
        obs.lock().unwrap().rosters,
        vec![("r1".into(), Err(core_grant::words::MISSING_POWER))],
        "undeclared scope.read_roster is refused with grant.missing_power"
    );
    let receipts = crate::commit::every_receipt(&gate.store.snapshot());
    assert!(
        receipts.iter().any(|r| r.verb == EAR_HEARD
            && r.end == ReceiptEnd::Refused
            && r.word.as_ref() == Some(&core_grant::words::MISSING_POWER)),
        "the entry itself is refused with grant.missing_power; receipts={receipts:?}, tick_refused={refused:?}"
    );
}

#[test]
fn room_n3_private_thread_shown_rows_and_derived_row_isolation() {
    let dir = tempfile::tempdir().unwrap();
    let (mut gate, owner, plan, obs) = open_with_ear(&dir, true, empty_plan());
    let ana = admit_person(&mut gate, owner, "ana", PersonKind::Human, 1_200);
    let bob = admit_person(&mut gate, owner, "bob", PersonKind::Human, 1_201);
    let ada = admit_person(&mut gate, owner, "ada", PersonKind::Agent, 1_202);

    let r1_place = place_rel("room1");
    let pt_place = place_rel("private-ana-ada");
    let r1: Id = decode(
        &done(owner_call(
            &mut gate,
            "mk r1",
            &MAKE_ROOM,
            &Nothing,
            r1_place,
            at(1_300),
        ))
        .0,
    );
    for (tag, who) in [("add ana", ana), ("add bob", bob), ("add ada", ada)] {
        done(owner_call(
            &mut gate,
            tag,
            &ADD_TO_ROOM,
            &RoomAdd {
                room: r1,
                who: who.0,
                history: History::Full,
                role: None,
            },
            r1_place,
            at(1_310),
        ));
    }
    let pt: Id = decode(
        &done(owner_call(
            &mut gate,
            "mk pt",
            &START_THREAD,
            &r1,
            pt_place,
            at(1_320),
        ))
        .0,
    );
    for (tag, who) in [("pt ana", ana), ("pt ada", ada)] {
        done(owner_call(
            &mut gate,
            tag,
            &ADD_TO_THREAD,
            &ThreadAdd {
                thread: pt,
                who: who.0,
                history: History::Full,
            },
            pt_place,
            at(1_330),
        ));
    }

    // Write a private-thread turn stamped by ana at pt_place (under room r1's conversation, as pack-talk does).
    let pt_turn = write_turn(
        &mut gate,
        "pt turn",
        r1,
        r1_place,
        pt_place,
        ana.0,
        ana.0,
        level::RESTRICTED,
        1_400,
    );
    *plan.lock().unwrap() = ProbePlan {
        roster_queries: vec![
            (
                "pt_via_room_at_pt".into(),
                pt_place,
                ScopeRosterQuery {
                    of: r1,
                    within: Window::ALWAYS,
                    labels: false,
                },
            ),
            (
                "room_at_vault_blocked".into(),
                vault_place(),
                ScopeRosterQuery {
                    of: r1,
                    within: Window::ALWAYS,
                    labels: false,
                },
            ),
        ],
        write_wake_for: Some((pt_turn.clone(), pt_place)),
        ..empty_plan()
    };

    for ms in [1_500, 1_510] {
        gate.tick(at(ms), TickBudget::default());
    }
    let got = obs.lock().unwrap().clone();
    assert_eq!(got.heard_keys, vec![pt_turn.clone()]);
    let pt_roster = got.rosters[0]
        .1
        .as_ref()
        .unwrap()
        .as_ref()
        .expect("private thread roster via room at pt_place");
    assert!(pt_roster.private_thread);
    assert!(pt_roster.members.iter().any(|m| m.who == ada.0 && m.agent));
    assert!(
        !pt_roster.members.iter().any(|m| m.who == bob.0),
        "room member bob outside thread is not listed"
    );
    assert_eq!(
        got.rosters[1].1,
        Ok(None),
        "private-thread turn never widens to room roster"
    );

    // Derived ReadersOfSources row written from pt_turn is readable ONLY by thread members + Owner, never room member bob!
    let wake_key = got.wrote_wake.expect("derived wake row written");
    let snap = gate.store.snapshot();
    let wake_row = snap.get(&wake_key).expect("wake row stands");
    let wake_kind = gate.tables.kinds.get(&EAR_WAKE).expect("ear.wake kind");
    let scope_for = |who: Id, is_owner: bool| {
        if is_owner {
            core_scope::reader::reader_scope(
                who,
                Moment(1_600),
                core_scope::reader::Proved::Owner {
                    worlds: &[world().world],
                },
            )
        } else {
            core_scope::reader::reader_scope(
                who,
                Moment(1_600),
                core_scope::reader::Proved::Sights(&[core_rows::scope::Sight {
                    place: world(),
                    window: Window::ALWAYS,
                    floor: level::RESTRICTED,
                }]),
            )
        }
    };
    let ana_s = scope_for(ana.0, false);
    let ada_s = scope_for(ada.0, false);
    let bob_s = scope_for(bob.0, false);
    let owner_s = scope_for(owner, true);
    assert!(core_memory::plain_row_shown_to(
        &snap,
        wake_kind,
        &wake_key,
        &wake_row,
        [&ana_s]
    ));
    assert!(core_memory::plain_row_shown_to(
        &snap,
        wake_kind,
        &wake_key,
        &wake_row,
        [&ada_s]
    ));
    assert!(core_memory::plain_row_shown_to(
        &snap,
        wake_kind,
        &wake_key,
        &wake_row,
        [&owner_s]
    ));
    assert!(
        !core_memory::plain_row_shown_to(&snap, wake_kind, &wake_key, &wake_row, [&bob_s]),
        "room member outside private thread MUST NOT read row derived from private-thread turn"
    );
}
