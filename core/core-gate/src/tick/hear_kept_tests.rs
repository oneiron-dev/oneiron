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

fn start_project(gate: &mut Gate, owner: Id, name: &str, ms: u64) -> Place {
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
    let card_id: CardId = decode(
        &done(owner_call(
            gate,
            &format!("propose-{name}"),
            &project_body::PROPOSE,
            &project_body::CardProposal {
                card,
                shown_to: owner_person,
            },
            vault_place(),
            at(ms),
        ))
        .0,
    );
    let stored = core_project::moves::card(&gate.store.snapshot(), card_id).expect("card stored");
    let key = gate.signing_key.expect("owner key");
    let birth = SignedRevision::sign(birth_of(&stored), owner_person, &gate.keystore, &key)
        .expect("signed birth");
    let started: project_body::Started = decode(
        &done(owner_call(
            gate,
            &format!("start-{name}"),
            &project_body::START,
            &project_body::StartInput {
                card: card_id,
                signed: Some(birth),
            },
            vault_place(),
            at(ms + 1),
        ))
        .0,
    );
    Place {
        project: Axis::One(started.project.0),
        ..world()
    }
}

#[test]
fn room_n3_sub_place_room_turn_reads_room_roster_and_refuses_outside_places() {
    let dir = tempfile::tempdir().unwrap();
    let (mut gate, owner, plan, obs) = open_with_ear(&dir, true, empty_plan());
    let ana = admit_person(&mut gate, owner, "ana", PersonKind::Human, 1_200);
    let ada = admit_person(&mut gate, owner, "ada", PersonKind::Agent, 1_201);
    let outsider = admit_person(&mut gate, owner, "outsider", PersonKind::Human, 1_202);

    let r_wide: Id = decode(
        &done(owner_call(
            &mut gate,
            "mk r_wide",
            &MAKE_ROOM,
            &Nothing,
            world(),
            at(1_300),
        ))
        .0,
    );
    let r_rel_place = place_rel("room-rel");
    let r_rel: Id = decode(
        &done(owner_call(
            &mut gate,
            "mk r_rel",
            &MAKE_ROOM,
            &Nothing,
            r_rel_place,
            at(1_301),
        ))
        .0,
    );
    let sib_place = place_rel("room-sib");
    let r_sib: Id = decode(
        &done(owner_call(
            &mut gate,
            "mk r_sib",
            &MAKE_ROOM,
            &Nothing,
            sib_place,
            at(1_302),
        ))
        .0,
    );
    for (tag, room, place, who, ms) in [
        ("wide ana", r_wide, world(), ana, 1_310),
        ("wide ada", r_wide, world(), ada, 1_311),
        ("rel ana", r_rel, r_rel_place, ana, 1_312),
        ("rel ada", r_rel, r_rel_place, ada, 1_313),
        ("sib ana", r_sib, sib_place, ana, 1_314),
    ] {
        done(owner_call(
            &mut gate,
            tag,
            &ADD_TO_ROOM,
            &RoomAdd {
                room,
                who: who.0,
                history: History::Full,
                role: None,
            },
            place,
            at(ms),
        ));
    }

    // Stretch 1 (Case 3): room at `world()`, turn at a strict project+facet sub-place.
    let proj_a = start_project(&mut gate, owner, "proj-a", 1_320);
    let proj_sub = Place {
        facet: Axis::One(id("facet-a")),
        ..proj_a
    };
    let wide_sub_turn = write_turn(
        &mut gate,
        "wide sub turn",
        r_wide,
        world(),
        proj_sub,
        ana.0,
        ana.0,
        level::PRIVATE,
        1_400,
    );
    *plan.lock().unwrap() = ProbePlan {
        roster_queries: vec![
            (
                "wide_at_proj_sub".into(),
                proj_sub,
                ScopeRosterQuery {
                    of: r_wide,
                    within: Window::ALWAYS,
                    labels: true,
                },
            ),
            (
                "wide_at_vault".into(),
                vault_place(),
                ScopeRosterQuery {
                    of: r_wide,
                    within: Window::ALWAYS,
                    labels: false,
                },
            ),
            (
                "wide_at_world_unserved".into(),
                world(),
                ScopeRosterQuery {
                    of: r_wide,
                    within: Window::ALWAYS,
                    labels: false,
                },
            ),
        ],
        ..empty_plan()
    };
    for ms in [1_500, 1_510] {
        gate.tick(at(ms), TickBudget::default());
    }
    let got = obs.lock().unwrap().clone();
    assert_eq!(got.heard_keys, vec![wide_sub_turn]);
    let wide_roster = got.rosters[0]
        .1
        .as_ref()
        .expect("sub-place query succeeds")
        .as_ref()
        .expect("room roster answered at strict sub-place of world()");
    assert!(!wide_roster.private_thread);
    assert!(
        wide_roster
            .members
            .iter()
            .any(|m| m.who == ana.0 && !m.agent && m.in_now)
    );
    assert!(
        wide_roster
            .members
            .iter()
            .any(|m| m.who == ada.0 && m.agent && m.in_now)
    );
    assert!(!wide_roster.members.iter().any(|m| m.who == outsider.0));
    assert!(
        wide_roster
            .members
            .iter()
            .all(|m| m.label.is_none() && m.role.is_none() && m.stretches.is_empty())
    );
    assert_eq!(
        got.rosters[1].1,
        Ok(None),
        "room query at vault_place() outside room answers None"
    );
    assert_eq!(
        got.rosters[2].1,
        Err(crate::core_body::part_a::words::OUTSIDE_THE_PLACE),
        "place_named still refuses widening to unserved world() from proj_sub"
    );

    // Stretch 2 (Case 3 + Negative): room at `r_rel_place`, turn at strict facet sub-place, plus an
    // unrelated turn in `r_wide` at `world()` so wider `world()` and sibling `sib_place` pass
    // `place_named` and hit `heard_roster_seen` directly.
    *obs.lock().unwrap() = Observed::default();
    let rel_sub = Place {
        facet: Axis::One(id("facet-b")),
        ..r_rel_place
    };
    let _world_anchor = write_turn(
        &mut gate,
        "world anchor",
        r_wide,
        world(),
        world(),
        owner,
        owner,
        level::PRIVATE,
        1_600,
    );
    let _rel_sub_turn = write_turn(
        &mut gate,
        "rel sub turn",
        r_rel,
        r_rel_place,
        rel_sub,
        ana.0,
        ana.0,
        level::PRIVATE,
        1_601,
    );
    *plan.lock().unwrap() = ProbePlan {
        roster_queries: vec![
            (
                "rel_at_rel_sub".into(),
                rel_sub,
                ScopeRosterQuery {
                    of: r_rel,
                    within: Window::ALWAYS,
                    labels: false,
                },
            ),
            (
                "rel_at_wider_world".into(),
                world(),
                ScopeRosterQuery {
                    of: r_rel,
                    within: Window::ALWAYS,
                    labels: false,
                },
            ),
            (
                "rel_at_sibling".into(),
                sib_place,
                ScopeRosterQuery {
                    of: r_rel,
                    within: Window::ALWAYS,
                    labels: false,
                },
            ),
            (
                "rel_at_vault".into(),
                vault_place(),
                ScopeRosterQuery {
                    of: r_rel,
                    within: Window::ALWAYS,
                    labels: false,
                },
            ),
            (
                "sib_not_in_stretch".into(),
                sib_place,
                ScopeRosterQuery {
                    of: r_sib,
                    within: Window::ALWAYS,
                    labels: false,
                },
            ),
        ],
        ..empty_plan()
    };
    for ms in [1_700, 1_710] {
        gate.tick(at(ms), TickBudget::default());
    }
    let got2 = obs.lock().unwrap().clone();
    let rel_roster = got2.rosters[0]
        .1
        .as_ref()
        .expect("facet sub-place query succeeds")
        .as_ref()
        .expect("room roster answered at strict facet sub-place");
    assert!(!rel_roster.private_thread);
    assert!(rel_roster.members.iter().any(|m| m.who == ada.0 && m.agent));
    assert!(!rel_roster.members.iter().any(|m| m.who == outsider.0));
    assert_eq!(
        got2.rosters[1].1,
        Ok(None),
        "wider place world() outside r_rel_place answers None"
    );
    assert_eq!(
        got2.rosters[2].1,
        Ok(None),
        "sibling place outside r_rel_place answers None"
    );
    assert_eq!(
        got2.rosters[3].1,
        Ok(None),
        "vault_place() outside r_rel_place answers None"
    );
    assert_eq!(
        got2.rosters[4].1,
        Ok(None),
        "room not in stretch answers None"
    );
}

#[test]
fn room_n3_sub_place_private_thread_and_nested_threads_rosters_and_negative_places() {
    let dir = tempfile::tempdir().unwrap();
    let (mut gate, owner, plan, obs) = open_with_ear(&dir, true, empty_plan());
    let ana = admit_person(&mut gate, owner, "ana", PersonKind::Human, 1_200);
    let ada_both = admit_person(&mut gate, owner, "ada_both", PersonKind::Agent, 1_201);
    let bob_pt1 = admit_person(&mut gate, owner, "bob_pt1", PersonKind::Agent, 1_202);
    let cara_pt2 = admit_person(&mut gate, owner, "cara_pt2", PersonKind::Agent, 1_203);
    let dan_room = admit_person(&mut gate, owner, "dan_room", PersonKind::Agent, 1_204);

    // Unrelated room at `world()` so stretches can serve a row at `world()`, letting `place_named`
    // admit `r1_place`, `pt1_place`, `pt2_place`, `world()`, and `vault_place()` so `heard_roster_seen`
    // itself is exercised on every negative place.
    let r_world: Id = decode(
        &done(owner_call(
            &mut gate,
            "mk r_world",
            &MAKE_ROOM,
            &Nothing,
            world(),
            at(1_300),
        ))
        .0,
    );
    let r1_place = place_rel("room-parent");
    let r1: Id = decode(
        &done(owner_call(
            &mut gate,
            "mk r1",
            &MAKE_ROOM,
            &Nothing,
            r1_place,
            at(1_301),
        ))
        .0,
    );
    for (tag, who, ms) in [
        ("r1 ana", ana, 1_310),
        ("r1 ada_both", ada_both, 1_311),
        ("r1 bob_pt1", bob_pt1, 1_312),
        ("r1 cara_pt2", cara_pt2, 1_313),
        ("r1 dan_room", dan_room, 1_314),
    ] {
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
            at(ms),
        ));
    }

    let pt1_place = place_rel("pt-outer");
    let pt2_proj = start_project(&mut gate, owner, "pt-inner", 1_316);
    let pt2_place = Place {
        project: pt2_proj.project,
        ..pt1_place
    };
    let pt1: Id = decode(
        &done(owner_call(
            &mut gate,
            "mk pt1",
            &START_THREAD,
            &r1,
            pt1_place,
            at(1_320),
        ))
        .0,
    );
    for (tag, who, ms) in [
        ("pt1 ana", ana, 1_321),
        ("pt1 ada_both", ada_both, 1_322),
        ("pt1 bob_pt1", bob_pt1, 1_323),
    ] {
        done(owner_call(
            &mut gate,
            tag,
            &ADD_TO_THREAD,
            &ThreadAdd {
                thread: pt1,
                who: who.0,
                history: History::Full,
            },
            pt1_place,
            at(ms),
        ));
    }
    let pt2: Id = decode(
        &done(owner_call(
            &mut gate,
            "mk pt2",
            &START_THREAD,
            &r1,
            pt2_place,
            at(1_330),
        ))
        .0,
    );
    for (tag, who, ms) in [
        ("pt2 ana", ana, 1_331),
        ("pt2 ada_both", ada_both, 1_332),
        ("pt2 cara_pt2", cara_pt2, 1_333),
    ] {
        done(owner_call(
            &mut gate,
            tag,
            &ADD_TO_THREAD,
            &ThreadAdd {
                thread: pt2,
                who: who.0,
                history: History::Full,
            },
            pt2_place,
            at(ms),
        ));
    }

    // Stretch 1 (Case 1 & Case 2 & Negative): single private thread `pt1` covering a turn at strict
    // sub-place `pt1_sub` (not covered by `pt2`).
    let pt1_sub = Place {
        facet: Axis::One(id("pt1-sub-facet")),
        ..pt1_place
    };
    let _world_anchor_1 = write_turn(
        &mut gate,
        "world anchor 1",
        r_world,
        world(),
        world(),
        owner,
        owner,
        level::PRIVATE,
        1_400,
    );
    let _pt1_sub_turn = write_turn(
        &mut gate,
        "pt1 sub turn",
        r1,
        r1_place,
        pt1_sub,
        ana.0,
        ana.0,
        level::RESTRICTED,
        1_401,
    );
    let q_r1 = ScopeRosterQuery {
        of: r1,
        within: Window::ALWAYS,
        labels: true,
    };
    let q_pt1 = ScopeRosterQuery {
        of: pt1,
        within: Window::ALWAYS,
        labels: true,
    };
    *plan.lock().unwrap() = ProbePlan {
        roster_queries: vec![
            ("pt1_by_room_at_sub".into(), pt1_sub, q_r1),
            ("pt1_by_thread_at_sub".into(), pt1_sub, q_pt1),
            ("pt1_by_room_at_room_place".into(), r1_place, q_r1),
            ("pt1_by_room_at_pt1_place".into(), pt1_place, q_r1),
            ("pt1_by_room_at_vault".into(), vault_place(), q_r1),
            ("pt1_by_thread_at_room_place".into(), r1_place, q_pt1),
            ("pt1_by_thread_at_world".into(), world(), q_pt1),
            ("pt1_by_thread_at_vault".into(), vault_place(), q_pt1),
        ],
        ..empty_plan()
    };
    for ms in [1_500, 1_510] {
        gate.tick(at(ms), TickBudget::default());
    }
    let got1 = obs.lock().unwrap().clone();
    let pt1_by_room = got1.rosters[0]
        .1
        .as_ref()
        .expect("Case 2 query succeeds")
        .as_ref()
        .expect("Case 2 returns private thread roster at strict sub-place");
    assert!(pt1_by_room.private_thread);
    assert!(pt1_by_room.members.iter().any(|m| m.who == ana.0));
    assert!(
        pt1_by_room
            .members
            .iter()
            .any(|m| m.who == ada_both.0 && m.agent)
    );
    assert!(
        pt1_by_room
            .members
            .iter()
            .any(|m| m.who == bob_pt1.0 && m.agent)
    );
    assert!(
        !pt1_by_room.members.iter().any(|m| m.who == cara_pt2.0),
        "member outside pt1 must not appear"
    );
    assert!(
        !pt1_by_room.members.iter().any(|m| m.who == dan_room.0),
        "room-only member must not appear in private thread roster"
    );
    assert!(
        pt1_by_room
            .members
            .iter()
            .all(|m| m.label.is_none() && m.role.is_none() && m.stretches.is_empty())
    );
    let pt1_by_thread = got1.rosters[1]
        .1
        .as_ref()
        .expect("Case 1 query succeeds")
        .as_ref()
        .expect("Case 1 returns private thread roster at strict sub-place");
    assert!(pt1_by_thread.private_thread);
    assert_eq!(pt1_by_thread.members, pt1_by_room.members);
    for (idx, why) in [
        (2, "by room id at room.place() for private-thread turn"),
        (3, "by room id at wider thread.place() for sub-place turn"),
        (4, "by room id at vault_place() for private-thread turn"),
        (5, "by thread id at room.place() outside thread"),
        (6, "by thread id at wider world() outside thread"),
        (7, "by thread id at vault_place() outside thread"),
    ] {
        assert_eq!(got1.rosters[idx].1, Ok(None), "must return None: {why}");
    }

    // Stretch 2 (Case 2 nested covering private threads at different ancestor places + Negative +
    // ReadersOfSources isolation): `pt1` (at `pt1_place`) and `pt2` (at `pt2_place`) both cover
    // `nested_sub`.
    *obs.lock().unwrap() = Observed::default();
    let nested_sub = Place {
        facet: Axis::One(id("nested-sub-facet")),
        ..pt2_place
    };
    let _world_anchor_2 = write_turn(
        &mut gate,
        "world anchor 2",
        r_world,
        world(),
        world(),
        owner,
        owner,
        level::PRIVATE,
        1_600,
    );
    let nested_sub_turn = write_turn(
        &mut gate,
        "nested sub turn",
        r1,
        r1_place,
        nested_sub,
        ana.0,
        ana.0,
        level::RESTRICTED,
        1_601,
    );
    *plan.lock().unwrap() = ProbePlan {
        roster_queries: vec![
            ("nested_by_room_at_sub".into(), nested_sub, q_r1),
            ("nested_by_room_at_room_place".into(), r1_place, q_r1),
            ("nested_by_room_at_pt1_place".into(), pt1_place, q_r1),
            ("nested_by_room_at_pt2_place".into(), pt2_place, q_r1),
            ("nested_by_room_at_vault".into(), vault_place(), q_r1),
        ],
        write_wake_for: Some((nested_sub_turn, nested_sub)),
        ..empty_plan()
    };
    for ms in [1_700, 1_710] {
        gate.tick(at(ms), TickBudget::default());
    }
    let got2 = obs.lock().unwrap().clone();
    let nested_roster = got2.rosters[0]
        .1
        .as_ref()
        .expect("Case 2 nested query succeeds")
        .as_ref()
        .expect("Case 2 returns intersection of nested private threads at nested_sub");
    assert!(nested_roster.private_thread);
    assert!(nested_roster.members.iter().any(|m| m.who == ana.0));
    assert!(
        nested_roster
            .members
            .iter()
            .any(|m| m.who == ada_both.0 && m.agent)
    );
    assert!(
        !nested_roster.members.iter().any(|m| m.who == bob_pt1.0),
        "agent in pt1 only is outside the intersection"
    );
    assert!(
        !nested_roster.members.iter().any(|m| m.who == cara_pt2.0),
        "agent in pt2 only is outside the intersection"
    );
    assert!(
        !nested_roster.members.iter().any(|m| m.who == dan_room.0),
        "room-only agent is outside the intersection"
    );
    for (idx, why) in [
        (1, "nested private-thread turn at room.place()"),
        (2, "nested private-thread turn at outer thread place"),
        (3, "nested private-thread turn at inner thread place"),
        (4, "nested private-thread turn at vault_place()"),
    ] {
        assert_eq!(got2.rosters[idx].1, Ok(None), "must return None: {why}");
    }

    // Derived ReadersOfSources row written from nested_sub_turn is readable ONLY by the
    // intersection (ana, ada_both) and the Owner, never by single-thread or room-only members.
    let wake_key = got2.wrote_wake.expect("derived wake row written");
    let snap = gate.store.snapshot();
    let wake_row = snap.get(&wake_key).expect("wake row stands");
    let wake_kind = gate.tables.kinds.get(&EAR_WAKE).expect("ear.wake kind");
    let scope_for = |who: Id, is_owner: bool| {
        if is_owner {
            core_scope::reader::reader_scope(
                who,
                Moment(1_800),
                core_scope::reader::Proved::Owner {
                    worlds: &[world().world],
                },
            )
        } else {
            core_scope::reader::reader_scope(
                who,
                Moment(1_800),
                core_scope::reader::Proved::Sights(&[core_rows::scope::Sight {
                    place: world(),
                    window: Window::ALWAYS,
                    floor: level::RESTRICTED,
                }]),
            )
        }
    };
    for (who, is_owner, expected, label) in [
        (ana.0, false, true, "ana in both threads"),
        (ada_both.0, false, true, "ada_both in both threads"),
        (owner, true, true, "Owner"),
        (bob_pt1.0, false, false, "bob_pt1 in pt1 only"),
        (cara_pt2.0, false, false, "cara_pt2 in pt2 only"),
        (dan_room.0, false, false, "dan_room in room only"),
    ] {
        let s = scope_for(who, is_owner);
        assert_eq!(
            core_memory::plain_row_shown_to(&snap, wake_kind, &wake_key, &wake_row, [&s]),
            expected,
            "derived row visibility for {label}"
        );
    }
}
