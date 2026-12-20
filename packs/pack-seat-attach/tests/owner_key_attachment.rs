//! Owner-key opening matrix and boundary invariants for `pack-seat-attach`:
//! - `seatattach.wakes.take`, `seatattach.alive`, `seatattach.wakes.ack`, `seatattach.result`
//!   authorize only `a.by` in `bound` via `CoreCalls::owner_access()` while keeping agent self
//!   independent and preserving the `by` conjunction.
//! - `seatattach.detach` authorizes third-party detach via `CoreCalls::owner_access()` while
//!   keeping attacher and agent self detach independent.

use core_gate::core_body::{part_a::setting, part_b::machine};
use core_gate::{CallAnswer, Receipt, ReceiptEnd, ReceiptId, commit::receipt_key};
use core_pack_api::Reach as PortReach;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::grant::{
    Give, GrantId, GrantKind, Holder, Reach as GrantReach, owner_open_key,
    owner_open_setting_basis, pack_holder, powers, roles,
};
use core_pack_api::decls::setting::{CompareRule, PlaceKind, SetBy, Value, ValueType};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Row, RowKey, View};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
    HookOutcome, HookPoint, Pin, PortAnswer, PortCall, PortDecl, PortOperation, Undo, VerbDecl,
    Version,
};
use core_vault::log::log_place;
use pack_seat_attach::body::attachment_key;
use pack_seat_attach::declaration::LEASE_MS;
use pack_seat_attach::forms::names as form;
use pack_seat_attach::forms::{
    AckArgs, Acked, AgentArgs, Alive, AliveArgs, AttachArgs, Attached, AttachmentRow, Cause,
    Detached, HarnessEnd, MessageClass, ResultArgs, ResultTaken, RunRef, SeatEnd, SeatEnded,
    SeatRun, TakeArgs, WakeCarried, WakesTaken,
};
use pack_seat_attach::{PACK, declaration, keys, kinds, outside, verbs, words};
use proofs_host::{Build, LetIn, Vault, calling_pack, decode, done, refused, setting_key_power};
use std::collections::BTreeMap;

const TEST_PURPOSE: Purpose = Purpose::new("seatattach.owner_key_test");
const DISPATCH_TRY: Name = Name::new("dispatch.try");

fn id(label: &str) -> Id {
    Id::of(TEST_PURPOSE, &[label.as_bytes()])
}

fn home() -> Place {
    Place::whole_world(id("home"))
}

fn elsewhere() -> Place {
    Place::whole_world(id("other-place"))
}

fn wake(label: &str, agent: Id) -> WakeCarried {
    WakeCarried {
        wake: id(label),
        cause: Cause {
            kind: Name::new("notes.note"),
            row: RowKey::by_id(Name::new("notes.note"), id(label)),
        },
        class: MessageClass::FollowUp,
        caused_by: agent,
    }
}

fn the_try(agent: Id, n: u64, landed: u32, wakes: Vec<WakeCarried>) -> SeatRun {
    SeatRun {
        run: RunRef::OfAgent { agent, n },
        id: Id::of(
            TEST_PURPOSE,
            &[b"run", &agent.to_stored(), &n.to_be_bytes()],
        ),
        agent,
        landed,
        wakes,
        line: None,
        recipe: None,
        wrap_at: None,
        child: None,
        left: (landed > 0).then(Vec::new),
    }
}

fn the_try_after(earlier: &SeatRun) -> SeatRun {
    SeatRun {
        landed: earlier.landed + 1,
        left: Some(Vec::new()),
        ..earlier.clone()
    }
}

fn dispatch_decl() -> Declaration {
    let mut d = Declaration::new(Name::new("dispatch"), Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.ports_offered = vec![
        PortDecl::new(outside::DISPATCH_SEAT, form::SEAT_RUN, form::SEAT_ENDED)
            .with(PortOperation::new(
                outside::DISPATCH_SEAT_DESCRIBE,
                PortReach::Inside,
                form::SEAT_NOTHING,
                form::SEAT_DESCRIBED,
            ))
            .with(PortOperation::new(
                outside::DISPATCH_SEAT_RUN,
                PortReach::Inside,
                form::SEAT_RUN,
                form::SEAT_ENDED,
            ))
            .with(PortOperation::new(
                outside::DISPATCH_SEAT_NOTE,
                PortReach::Inside,
                form::SEAT_NOTE,
                form::SEAT_NOTED,
            )),
    ];
    d.effects = vec![EffectDecl {
        name: Name::new("dispatch.try_handed"),
        guarded: false,
    }];
    let mut try_verb = VerbDecl::write(
        DISPATCH_TRY,
        form::SEAT_RUN,
        form::SEAT_ENDED,
        REVERSIBLE_WORK,
        Undo::Unstated,
        &[Name::new("dispatch.try_handed")],
    )
    .calling(outside::DISPATCH_SEAT, outside::DISPATCH_SEAT_RUN);
    try_verb.answer_not_kept = true;
    d.verbs = vec![try_verb];
    d.words.error_words = vec![Name::new("dispatch.unreadable")];
    d
}

struct Dispatch(Declaration);

impl CompiledBody for Dispatch {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let request = postcard::from_bytes::<ActInput>(input)
            .map_err(|_| Refusal::new(Name::new("dispatch.unreadable"), "unreadable frame"))?
            .args;
        let filled =
            PortCall::new(outside::DISPATCH_SEAT, outside::DISPATCH_SEAT_RUN).filled_by(PACK);
        match core.call_port(&filled, &request, None) {
            PortAnswer::Held(held) => Ok(Answer::waiting_on(held)),
            PortAnswer::Refused(refusal) => {
                let failed = SeatEnded {
                    end: SeatEnd::Failed { word: refusal.word },
                    undone: Vec::new(),
                    streams: Vec::new(),
                };
                Ok(Answer {
                    output: postcard::to_allocvec(&failed).expect("plain data"),
                    ..Answer::default()
                })
            }
            other => Ok(Answer {
                output: other.answered()?,
                ..Answer::default()
            }),
        }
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Take,
    Alive,
    Ack,
    Result,
    Detach,
}

impl Action {
    const ALL: [Self; 5] = [
        Self::Take,
        Self::Alive,
        Self::Ack,
        Self::Result,
        Self::Detach,
    ];

    const BOUND: [Self; 4] = [Self::Take, Self::Alive, Self::Ack, Self::Result];

    fn verb(self) -> Name {
        match self {
            Self::Take => verbs::TAKE,
            Self::Alive => verbs::ALIVE,
            Self::Ack => verbs::ACK,
            Self::Result => verbs::RESULT,
            Self::Detach => verbs::DETACH,
        }
    }

    fn key(self) -> Name {
        match self {
            Self::Take => Name::new("seatattach.owner_open.wakes.take"),
            Self::Alive => Name::new("seatattach.owner_open.alive"),
            Self::Ack => Name::new("seatattach.owner_open.wakes.ack"),
            Self::Result => Name::new("seatattach.owner_open.result"),
            Self::Detach => Name::new("seatattach.owner_open.detach"),
        }
    }

    fn is_bound(self) -> bool {
        !matches!(self, Self::Detach)
    }
}

fn vault_with_caller(verb: Name) -> Vault {
    let (caller_decl, caller_body) = calling_pack::calling(verb);
    let disp = dispatch_decl();
    let mut v = Vault::open(
        Build::default()
            .with_pack(declaration(), pack_seat_attach::body())
            .with_pack(disp.clone(), Dispatch(disp.clone()))
            .with_pack(caller_decl.clone(), caller_body),
    );
    v.install(&declaration());
    v.install(&disp);
    v.install(&caller_decl);
    v.never_ask_for_reversible_work();
    v.give(
        pack_holder(&calling_pack::PACK),
        None,
        &[powers::READ],
        GrantReach::Vault,
    );
    v
}

fn give(v: &mut Vault, to: LetIn, role: Option<Name>, granted: &[Name]) -> GrantId {
    let args = Give::new(
        Holder::person(to.person),
        role,
        granted.iter().cloned().collect(),
        GrantReach::Vault,
        GrantKind::Ordinary,
    );
    let (_, receipt) = done(
        v.owner_answer(powers::GIVE, &args, log_place()),
        &powers::GIVE,
    );
    GrantId::of(&[&receipt.acts[0].0.to_stored()])
}

fn give_ordinary(v: &mut Vault, to: LetIn) -> Id {
    give(
        v,
        to,
        None,
        &[
            verbs::ATTACH,
            verbs::DETACH,
            verbs::TAKE,
            verbs::ALIVE,
            verbs::ACK,
            verbs::RESULT,
            calling_pack::CALL,
            powers::READ,
        ],
    )
    .0
}

fn give_indirectly(v: &mut Vault, to: LetIn, power: Name, label: &str) {
    let intermediary = v.let_in(label, None);
    give(
        v,
        intermediary,
        Some(roles::MEMBER),
        &[powers::GIVE, power.clone()],
    );
    let args = Give::new(
        Holder::person(to.person),
        None,
        [power].into(),
        GrantReach::Vault,
        GrantKind::Ordinary,
    );
    let answer = v.call_signed(&intermediary.key, powers::GIVE, &args, log_place());
    v.done_or_confirmed(answer, &powers::GIVE);
}

fn take_back(v: &mut Vault, grant: GrantId) {
    let answer = v.owner_answer(powers::TAKE_BACK, &(grant,), log_place());
    v.done_or_confirmed(answer, &powers::TAKE_BACK);
}

fn set_key(v: &mut Vault, key: &Name, open: bool) {
    let answer = v.set(None, key.clone(), Value::Bool(open));
    v.done_or_confirmed(answer, &setting::SET);
}

fn stored_map(v: &mut Vault) -> BTreeMap<RowKey, Row> {
    let rows = v.stored_rows();
    v.reopen();
    rows.into_iter().collect()
}

fn seat_rows(v: &mut Vault) -> BTreeMap<RowKey, Row> {
    stored_map(v)
        .into_iter()
        .filter(|(k, _)| k.table == kinds::ATTACHMENT || k.table == kinds::ALIVE_LOG)
        .collect()
}

fn alive_log_count(v: &mut Vault) -> usize {
    seat_rows(v)
        .keys()
        .filter(|k| k.table == kinds::ALIVE_LOG)
        .count()
}

fn stored_attachment_raw(v: &mut Vault, agent: Id) -> (Row, AttachmentRow) {
    let rows = stored_map(v);
    let row = rows
        .get(&attachment_key(&agent))
        .expect("stored attachment row")
        .clone();
    let parsed: AttachmentRow = row.read_in_form().expect("attachment form");
    (row, parsed)
}

fn stored_receipt(v: &mut Vault, id: ReceiptId) -> Receipt {
    let rows = stored_map(v);
    rows.get(&receipt_key(&id))
        .expect("stored receipt")
        .read_in_form()
        .expect("receipt form")
}

fn hand(v: &mut Vault, request: &SeatRun) -> SeatEnded {
    v.owner(DISPATCH_TRY, request, home())
}

fn attach_by(v: &mut Vault, who: Option<LetIn>, agent: Id, harness: &str) -> Option<Receipt> {
    let args = AttachArgs {
        agent,
        harness: harness.to_string(),
    };
    let answer = match who {
        Some(person) => v.call_as(&person.key, verbs::ATTACH, &args, home()),
        None => v.owner_answer(verbs::ATTACH, &args, home()),
    };
    match answer {
        CallAnswer::Done { output, receipt } => {
            let attached: Attached = decode(&output);
            assert_eq!(attached.agent, agent);
            Some(receipt)
        }
        CallAnswer::Held { held, .. } => {
            if v.open_asks().is_empty() {
                let _ = v.tick_after(86_400_001);
            }
            v.answer_the_ask_of(held);
            let (receipts, refusals) = v.ticks_and_refusals(8);
            assert!(
                refusals.is_empty(),
                "confirmed attach refused: {refusals:?}"
            );
            assert!(
                receipts
                    .iter()
                    .any(|r| r.verb == verbs::ATTACH && r.end == ReceiptEnd::Applied),
                "confirmed attach applied: {receipts:?}"
            );
            None
        }
        other => panic!("unexpected attach answer: {other:?}"),
    }
}

fn invoke_action(
    v: &mut Vault,
    who: Option<LetIn>,
    action: Action,
    agent: Id,
    run: Id,
    wakes: Vec<Id>,
    place: Place,
) -> CallAnswer {
    match action {
        Action::Take => {
            let args = TakeArgs { agent, cursor: 0 };
            match who {
                Some(p) => v.call_as(&p.key, verbs::TAKE, &args, place),
                None => v.owner_answer(verbs::TAKE, &args, place),
            }
        }
        Action::Alive => {
            let args = AliveArgs { agent, run };
            match who {
                Some(p) => v.call_as(&p.key, verbs::ALIVE, &args, place),
                None => v.owner_answer(verbs::ALIVE, &args, place),
            }
        }
        Action::Ack => {
            let args = AckArgs { agent, run, wakes };
            match who {
                Some(p) => v.call_as(&p.key, verbs::ACK, &args, place),
                None => v.owner_answer(verbs::ACK, &args, place),
            }
        }
        Action::Result => {
            let args = ResultArgs {
                agent,
                run,
                end: HarnessEnd::Ended,
                streams: Vec::new(),
            };
            match who {
                Some(p) => v.call_as(&p.key, verbs::RESULT, &args, place),
                None => v.owner_answer(verbs::RESULT, &args, place),
            }
        }
        Action::Detach => {
            let args = AgentArgs { agent };
            match who {
                Some(p) => v.call_as(&p.key, verbs::DETACH, &args, place),
                None => v.owner_answer(verbs::DETACH, &args, place),
            }
        }
    }
}

fn invoke_nested(
    v: &mut Vault,
    who: LetIn,
    action: Action,
    agent: Id,
    run: Id,
    wakes: Vec<Id>,
) -> calling_pack::Called {
    let answer = match action {
        Action::Take => v.call_as(
            &who.key,
            calling_pack::CALL,
            &TakeArgs { agent, cursor: 0 },
            home(),
        ),
        Action::Alive => v.call_as(
            &who.key,
            calling_pack::CALL,
            &AliveArgs { agent, run },
            home(),
        ),
        Action::Ack => v.call_as(
            &who.key,
            calling_pack::CALL,
            &AckArgs { agent, run, wakes },
            home(),
        ),
        Action::Result => v.call_as(
            &who.key,
            calling_pack::CALL,
            &ResultArgs {
                agent,
                run,
                end: HarnessEnd::Ended,
                streams: Vec::new(),
            },
            home(),
        ),
        Action::Detach => v.call_as(&who.key, calling_pack::CALL, &AgentArgs { agent }, home()),
    };
    match answer {
        CallAnswer::Done { output, .. } => decode(&output),
        CallAnswer::Held { held, .. } => {
            let before: BTreeMap<RowKey, Row> = stored_map(v)
                .into_iter()
                .filter(|(k, _)| k.table == calling_pack::TABLE_CALLED)
                .collect();
            if v.open_asks().is_empty() {
                let _ = v.tick_after(86_400_001);
            }
            v.answer_the_ask_of(held);
            let (_, refusals) = v.ticks_and_refusals(8);
            assert!(
                refusals.is_empty(),
                "confirmed nested call refused: {refusals:?}"
            );
            let after: Vec<calling_pack::Called> = stored_map(v)
                .into_iter()
                .filter(|(k, r)| {
                    k.table == calling_pack::TABLE_CALLED
                        && !before.contains_key(k)
                        && r.stamp.who == who.person.0
                })
                .map(|(_, r)| {
                    postcard::from_bytes::<calling_pack::Called>(&r.body).expect("called row")
                })
                .collect();
            assert_eq!(after.len(), 1, "expected one new called row");
            after.into_iter().next().unwrap()
        }
        other => panic!("unexpected nested call answer: {other:?}"),
    }
}

fn check_declaration() {
    let d = declaration();
    for normal in [keys::WAKES_PAGE, keys::LEASE_MS, keys::ENDED_KEPT] {
        let k = d
            .keys
            .iter()
            .find(|k| k.name == normal)
            .expect("normal key preserved");
        assert_eq!(k.set_by, SetBy::Normal);
    }
    assert_eq!(d.keys.len(), 8);
    assert_eq!(
        d.keys.iter().filter(|k| k.set_by == SetBy::Risky).count(),
        5
    );
    assert!(
        d.keys
            .iter()
            .all(|k| k.name != owner_open_key(verbs::ATTACH.as_str()).unwrap()),
        "attach has no owner_open key"
    );
    for action in Action::ALL {
        let expected_key = action.key();
        assert_eq!(
            owner_open_key(action.verb().as_str()),
            Some(expected_key.clone())
        );
        let mut found = d.keys.iter().filter(|k| k.name == expected_key);
        let k = found.next().expect("risky opening key declared");
        assert!(found.next().is_none(), "unique key {expected_key}");
        assert_eq!(k.value_type, ValueType::Bool);
        assert_eq!(k.default, Value::Bool(false));
        assert_eq!(k.strictest, Value::Bool(false));
        assert_eq!(k.rule, CompareRule::FalseIsStricter);
        assert_eq!(k.set_by, SetBy::Risky);
        assert_eq!(k.places, [PlaceKind::Vault]);
        let power = setting_key_power(&expected_key).expect("setting key power");
        assert!(!d.grant_asked.powers.contains(&power));
        assert!(
            d.words
                .role_presets
                .iter()
                .all(|preset| !preset.powers.contains(&power))
        );
    }
}

fn setup_carried(
    v: &mut Vault,
    attacher: Option<LetIn>,
    agent: Id,
    run_n: u64,
    w1: &str,
    w2: &str,
) -> (SeatRun, Vec<Id>) {
    let existing = stored_map(v).get(&attachment_key(&agent)).map(|row| {
        row.read_in_form::<AttachmentRow>()
            .expect("attachment form")
    });
    if let Some(parsed) = existing.as_ref()
        && let Some(c) = parsed.carried.as_ref()
    {
        if parsed.attached {
            done(
                v.owner_answer(verbs::DETACH, &AgentArgs { agent }, home()),
                &verbs::DETACH,
            );
        }
        let drain = SeatRun {
            run: c.run.clone(),
            id: c.id,
            agent,
            landed: 1,
            wakes: Vec::new(),
            line: None,
            recipe: None,
            wrap_at: None,
            child: None,
            left: Some(Vec::new()),
        };
        let _ = hand(v, &drain);
    }
    let needs_attach = stored_map(v)
        .get(&attachment_key(&agent))
        .map(|row| {
            !row.read_in_form::<AttachmentRow>()
                .expect("attachment form")
                .attached
        })
        .unwrap_or(true);
    if needs_attach {
        attach_by(v, attacher, agent, "harness-main");
    }
    let wakes = vec![wake(w1, agent), wake(w2, agent)];
    let wake_ids: Vec<Id> = wakes.iter().map(|w| w.wake).collect();
    let req = the_try(agent, run_n, 0, wakes);
    let parked = hand(v, &req);
    assert!(
        matches!(parked.end, SeatEnd::Parked { .. }),
        "hand-over parks try {run_n}: {parked:?}"
    );
    (req, wake_ids)
}

fn assert_applied_action(
    v: &mut Vault,
    who: Option<LetIn>,
    expected_by: Id,
    action: Action,
    req: &SeatRun,
    wake_ids: &[Id],
    expected_under: &[Id],
) -> Receipt {
    let owner_id = v.owner_person();
    let actor_person = who.map_or(owner_id, |p| p.person);
    let actor_holder = Holder::person(actor_person);
    let (_, before_att) = stored_attachment_raw(v, req.agent);
    let answer = invoke_action(v, who, action, req.agent, req.id, vec![wake_ids[0]], home());
    let (out, receipt) = done(answer, &action.verb());
    let head = stored_receipt(v, receipt.id);
    assert_eq!(head.call, receipt.call);
    assert_eq!(head.actor, actor_holder);
    assert_eq!(head.for_whom, actor_holder);
    assert_eq!(head.verb, action.verb());
    assert_eq!(head.end, ReceiptEnd::Applied);
    assert_eq!(head.under, expected_under);

    match action {
        Action::Take => {
            let taken: WakesTaken = decode(&out);
            assert_eq!(taken.run, Some(req.id));
            assert_eq!(taken.wakes, wake_ids);
            assert_eq!(taken.cursor, before_att.handed + wake_ids.len() as u64);
            assert_eq!(alive_log_count(v), 0, "take leaves no alive_log row");
        }
        Action::Alive => {
            let alive: Alive = decode(&out);
            assert_eq!(
                alive,
                Alive {
                    run: req.id,
                    result: false,
                    wrap_at: None
                }
            );
            assert_eq!(alive_log_count(v), 1, "answered alive leaves one log row");
            let _ = v.tick_after((LEASE_MS as u64) * 3 / 4);
            let still = hand(v, &the_try_after(req));
            assert!(
                matches!(still.end, SeatEnd::Parked { .. }),
                "authorized alive keeps the carried try parked: {still:?}"
            );
            assert_eq!(alive_log_count(v), 0, "hand-over clears alive_log");
        }
        Action::Ack => {
            let acked: Acked = decode(&out);
            assert_eq!(
                acked,
                Acked {
                    run: req.id,
                    marked: 1,
                    taken: 1
                }
            );
            assert_eq!(head.word, Some(words::TAKEN));
            let (raw, after) = stored_attachment_raw(v, req.agent);
            assert_eq!(after.by, expected_by);
            assert!(after.attached);
            assert_eq!(after.place, home());
            assert_eq!(after.handed, before_att.handed);
            let c = after.carried.expect("try still carried");
            assert_eq!(c.id, req.id);
            assert!(c.taken.contains(&wake_ids[0]));
            assert_eq!(raw.stamp.who, actor_person.0);
            assert_eq!(raw.stamp.basis, receipt.id.into());
        }
        Action::Result => {
            let res: ResultTaken = decode(&out);
            assert_eq!(
                res,
                ResultTaken {
                    run: req.id,
                    first: true
                }
            );
            assert_eq!(head.word, Some(words::ENDED));
            let (raw, after) = stored_attachment_raw(v, req.agent);
            assert_eq!(after.by, expected_by);
            assert!(after.attached);
            assert_eq!(after.place, home());
            let c = after.carried.expect("try kept until hand-over");
            assert_eq!(c.id, req.id);
            assert_eq!(c.end, Some(HarnessEnd::Ended));
            assert_eq!(raw.stamp.who, actor_person.0);
            assert_eq!(raw.stamp.basis, receipt.id.into());
            let ended = hand(v, &the_try_after(req));
            assert_eq!(ended.end, SeatEnd::Ended);
        }
        Action::Detach => {
            let det: Detached = decode(&out);
            assert_eq!(
                det,
                Detached {
                    agent: req.agent,
                    ended: Some(req.id)
                }
            );
            assert_eq!(head.word, Some(words::DETACHED));
            let (raw, after) = stored_attachment_raw(v, req.agent);
            assert_eq!(after.by, expected_by, "detach preserves real attacher");
            assert!(!after.attached);
            assert_eq!(after.place, home());
            assert!(after.carried.is_none());
            assert_eq!(alive_log_count(v), 0);
            assert_eq!(raw.stamp.who, actor_person.0);
            assert_eq!(raw.stamp.basis, receipt.id.into());
            let ended = hand(v, &the_try_after(req));
            assert_eq!(
                ended.end,
                SeatEnd::Failed {
                    word: words::SEAT_GONE
                }
            );
        }
    }
    receipt
}

fn assert_refused_matching_twin(
    v: &mut Vault,
    twin: &mut Vault,
    twin_actor: LetIn,
    twin_agent: Id,
    who: LetIn,
    action: Action,
    req: &SeatRun,
    wake_ids: &[Id],
) {
    let before = seat_rows(v);
    let actual = refused(invoke_action(
        v,
        Some(who),
        action,
        req.agent,
        req.id,
        vec![wake_ids[0]],
        home(),
    ));
    assert_eq!(actual.word, words::NOT_ATTACHED);
    assert_eq!(seat_rows(v), before, "denied {action:?} writes nothing");
    let twin_refusal = refused(invoke_action(
        twin,
        Some(twin_actor),
        action,
        twin_agent,
        req.id,
        vec![wake_ids[0]],
        home(),
    ));
    assert_eq!(
        actual, twin_refusal,
        "closed {action:?} matches absent-attachment twin byte-for-byte"
    );
}

fn run_matrix_for(action: Action, twin: &mut Vault, twin_actor: LetIn, twin_agent: Id) {
    let key = action.key();
    let power = setting_key_power(&key).expect("setting key power");

    let mut v = vault_with_caller(action.verb());

    let owner_agent: Id = v
        .let_in_agent("agent-owner-case", Some(home()))
        .person
        .into();
    let agent_let_in = v.let_in_agent("agent-main", Some(home()));
    let agent: Id = agent_let_in.person.into();
    give(&mut v, agent_let_in, None, &[calling_pack::CALL]);
    let extra_agent: Id = v.let_in_agent("agent-extra", Some(home())).person.into();
    let other_agent: Id = v.let_in_agent("agent-sibling", Some(home())).person.into();
    let attacher = v.let_in("attacher-one", None);
    let outsider = v.let_in("outsider-one", None);
    let attacher_base = give_ordinary(&mut v, attacher);
    let outsider_base = give_ordinary(&mut v, outsider);

    let owner_id: Id = v.owner_person().0;
    let probe_attach =
        attach_by(&mut v, None, other_agent, "harness-owner-probe").expect("owner attach");
    assert_eq!(probe_attach.under.len(), 1);
    let owner_under = probe_attach.under.clone();

    // 1. Owner direct: original result and identity, no opening slot.
    let (owner_req, owner_wakes) = if action.is_bound() {
        setup_carried(&mut v, None, owner_agent, 1, "ow1", "ow2")
    } else {
        setup_carried(&mut v, Some(attacher), owner_agent, 1, "ow1", "ow2")
    };
    let expected_owner_by = if action.is_bound() {
        owner_id
    } else {
        attacher.person.0
    };
    assert_applied_action(
        &mut v,
        None,
        expected_owner_by,
        action,
        &owner_req,
        &owner_wakes,
        &owner_under,
    );

    // 2. Non-Owner with ordinary power explicitly from Owner, no K -> closed.
    let (actor, actor_base) = if action.is_bound() {
        (attacher, attacher_base)
    } else {
        (outsider, outsider_base)
    };
    let mut next_run = 10u64;
    let (req, wakes) = setup_carried(&mut v, Some(attacher), agent, next_run, "w1", "w2");
    next_run += 1;
    assert_refused_matching_twin(
        &mut v, twin, twin_actor, twin_agent, actor, action, &req, &wakes,
    );

    // Independent agent self rights stay open while closed, without any opening basis.
    let (own_take_bytes, own_take_receipt) = done(
        invoke_action(
            &mut v,
            Some(agent_let_in),
            Action::Take,
            agent,
            req.id,
            Vec::new(),
            home(),
        ),
        &verbs::TAKE,
    );
    let own_take: WakesTaken = decode(&own_take_bytes);
    assert_eq!(own_take.wakes, wakes);
    assert!(
        !stored_receipt(&mut v, own_take_receipt.id)
            .under
            .contains(&owner_open_setting_basis(&Action::Take.key()))
    );

    // 4. Distinct non-Owner attempting to grant setting.key.<K> -> closed.
    give_indirectly(&mut v, actor, power.clone(), "intermediary-one");
    assert_refused_matching_twin(
        &mut v, twin, twin_actor, twin_agent, actor, action, &req, &wakes,
    );

    // 3. Direct Owner Grant naming setting.key.<K> -> succeeds with exact opening Grant id.
    let opening = give(&mut v, actor, None, std::slice::from_ref(&power));
    assert_applied_action(
        &mut v,
        Some(actor),
        attacher.person.0,
        action,
        &req,
        &wakes,
        &[actor_base, opening.0],
    );

    // 7a. Sibling key separation while holding ONLY `opening`.
    let (sib_req, sib_wakes) = setup_carried(&mut v, Some(attacher), agent, next_run, "sw1", "sw2");
    next_run += 1;
    for sibling in Action::ALL.into_iter().filter(|s| *s != action) {
        if sibling == Action::Detach && action.is_bound() {
            // `attacher` owns `agent`, so test detach separation on `other_agent` (owned by Owner).
            let before = seat_rows(&mut v);
            let r = refused(invoke_action(
                &mut v,
                Some(attacher),
                Action::Detach,
                other_agent,
                sib_req.id,
                Vec::new(),
                home(),
            ));
            assert_eq!(r.word, words::NOT_ATTACHED);
            assert_eq!(seat_rows(&mut v), before);
        } else {
            assert_refused_matching_twin(
                &mut v, twin, twin_actor, twin_agent, actor, sibling, &sib_req, &sib_wakes,
            );
        }
    }

    // 7b. Nested call isolation: Grant opening does NOT pass through another pack's body.
    let before_nested = seat_rows(&mut v);
    let nested_denied = invoke_nested(&mut v, actor, action, agent, sib_req.id, vec![sib_wakes[0]]);
    assert_eq!(nested_denied.verb, action.verb());
    assert_eq!(
        nested_denied.refused.as_deref(),
        Some(words::NOT_ATTACHED.as_str())
    );
    assert!(nested_denied.done.is_none());
    assert_eq!(seat_rows(&mut v), before_nested);

    // Ordinary nested call (not using the privileged path) still succeeds.
    match action {
        Action::Detach => {
            // Attacher detaching its own attachment via calling_pack needs no opening.
            let nested_ok = invoke_nested(
                &mut v,
                attacher,
                Action::Detach,
                agent,
                sib_req.id,
                Vec::new(),
            );
            assert!(
                nested_ok.refused.is_none(),
                "ordinary nested attacher detach succeeds: {nested_ok:?}"
            );
            let det: Detached = decode(&nested_ok.done.expect("detached output"));
            assert_eq!(det.ended, Some(sib_req.id));
            let _ = hand(&mut v, &the_try_after(&sib_req));
        }
        Action::Take | Action::Alive => {
            // Agent self via calling_pack needs no opening.
            let nested_ok =
                invoke_nested(&mut v, agent_let_in, action, agent, sib_req.id, Vec::new());
            assert!(
                nested_ok.refused.is_none(),
                "ordinary nested agent self succeeds: {nested_ok:?}"
            );
            assert!(nested_ok.done.is_some());
            if action == Action::Alive {
                let _ = hand(&mut v, &the_try_after(&sib_req));
            }
        }
        Action::Ack | Action::Result => {}
    }

    // 5. Owner takes back the Grant once -> fresh call closes while ordinary power stands.
    take_back(&mut v, opening);
    let (rev_req, rev_wakes) = setup_carried(&mut v, Some(attacher), agent, next_run, "rw1", "rw2");
    next_run += 1;
    assert_refused_matching_twin(
        &mut v, twin, twin_actor, twin_agent, actor, action, &rev_req, &rev_wakes,
    );
    // Ordinary power still stands: actor attaches and detaches its own attachment of extra_agent.
    attach_by(&mut v, Some(actor), extra_agent, "harness-ordinary");
    let (_, own_det) = done(
        invoke_action(
            &mut v,
            Some(actor),
            Action::Detach,
            extra_agent,
            rev_req.id,
            Vec::new(),
            home(),
        ),
        &verbs::DETACH,
    );
    assert_eq!(stored_receipt(&mut v, own_det.id).under, vec![actor_base]);

    // 6. Setting K = true (Change One) -> opens with Setting basis; sibling stays closed; K = false closes.
    set_key(&mut v, &key, true);
    assert_applied_action(
        &mut v,
        Some(actor),
        attacher.person.0,
        action,
        &rev_req,
        &rev_wakes,
        &[actor_base, owner_open_setting_basis(&key)],
    );

    // Independent right does NOT record Setting basis even while K == true.
    let (ind_req, ind_wakes) = setup_carried(&mut v, Some(attacher), agent, next_run, "iw1", "iw2");
    next_run += 1;
    if action == Action::Detach {
        attach_by(&mut v, Some(attacher), extra_agent, "harness-independent");
        let (_, det_rcpt) = done(
            invoke_action(
                &mut v,
                Some(attacher),
                Action::Detach,
                extra_agent,
                ind_req.id,
                Vec::new(),
                home(),
            ),
            &verbs::DETACH,
        );
        assert_eq!(
            stored_receipt(&mut v, det_rcpt.id).under,
            vec![attacher_base],
            "attacher own detach must not record Setting basis"
        );
    }
    if action == Action::Take {
        let (_, ag_rcpt) = done(
            invoke_action(
                &mut v,
                Some(agent_let_in),
                Action::Take,
                agent,
                ind_req.id,
                Vec::new(),
                home(),
            ),
            &verbs::TAKE,
        );
        assert!(
            !stored_receipt(&mut v, ag_rcpt.id)
                .under
                .contains(&owner_open_setting_basis(&key)),
            "agent self take must not record Setting basis"
        );
    }

    // Sibling verbs stay closed while only K == true.
    for sibling in Action::ALL.into_iter().filter(|s| *s != action) {
        if sibling == Action::Detach && action.is_bound() {
            let r = refused(invoke_action(
                &mut v,
                Some(attacher),
                Action::Detach,
                other_agent,
                ind_req.id,
                Vec::new(),
                home(),
            ));
            assert_eq!(r.word, words::NOT_ATTACHED);
        } else {
            assert_refused_matching_twin(
                &mut v, twin, twin_actor, twin_agent, actor, sibling, &ind_req, &ind_wakes,
            );
        }
    }

    set_key(&mut v, &key, false);
    assert_refused_matching_twin(
        &mut v, twin, twin_actor, twin_agent, actor, action, &ind_req, &ind_wakes,
    );
    let _ = next_run;
}

fn check_boundaries(twin: &mut Vault, twin_actor: LetIn, twin_agent: Id) {
    let mut v = vault_with_caller(verbs::TAKE);

    let agent: Id = v.let_in_agent("agent-boundary", Some(home())).person.into();
    let agent2: Id = v
        .let_in_agent("agent-boundary-two", Some(home()))
        .person
        .into();
    let attacher = v.let_in("attacher-boundary", None);
    let outsider = v.let_in("outsider-boundary", None);
    let attacher_base = give_ordinary(&mut v, attacher);
    let outsider_base = give_ordinary(&mut v, outsider);

    // A. Absent attachment: even with bound openings granted, no synthetic heartbeat or success form.
    let take_grant = give(
        &mut v,
        attacher,
        None,
        &[setting_key_power(&Action::Take.key()).unwrap()],
    );
    let alive_grant = give(
        &mut v,
        attacher,
        None,
        &[setting_key_power(&Action::Alive.key()).unwrap()],
    );
    let dummy_req = the_try(agent, 1, 0, vec![wake("bw0", agent)]);
    for read_action in [Action::Take, Action::Alive] {
        assert_refused_matching_twin(
            &mut v,
            twin,
            twin_actor,
            twin_agent,
            attacher,
            read_action,
            &dummy_req,
            &[id("bw0")],
        );
    }
    assert_eq!(alive_log_count(&mut v), 0);

    // B. Idle attachment (no carried run): alive refused NOT_THIS_TRY and writes NO alive_log row.
    attach_by(&mut v, Some(attacher), agent, "harness-boundary");
    let (idle_bytes, _) = done(
        invoke_action(
            &mut v,
            Some(attacher),
            Action::Take,
            agent,
            dummy_req.id,
            Vec::new(),
            home(),
        ),
        &verbs::TAKE,
    );
    assert_eq!(
        decode::<WakesTaken>(&idle_bytes),
        WakesTaken {
            run: None,
            wakes: Vec::new(),
            cursor: 0
        }
    );
    let idle_alive = refused(invoke_action(
        &mut v,
        Some(attacher),
        Action::Alive,
        agent,
        dummy_req.id,
        Vec::new(),
        home(),
    ));
    assert_eq!(idle_alive.word, words::NOT_THIS_TRY);
    assert_eq!(alive_log_count(&mut v), 0);

    // C. Third party with ALL 4 bound keys (and with all 4 bound Settings = true):
    // still NOT a.by -> cannot take, renew/alive, ack, file result, or detach!
    let bound_powers: Vec<Name> = Action::BOUND
        .iter()
        .map(|a| setting_key_power(&a.key()).unwrap())
        .collect();
    give(&mut v, outsider, None, &bound_powers);
    for a in Action::BOUND {
        set_key(&mut v, &a.key(), true);
    }

    let (run1, wakes1) = setup_carried(&mut v, Some(attacher), agent, 1, "bw1", "bw2");
    let _ = v.tick_after((LEASE_MS as u64) * 3 / 4);
    for a in Action::ALL {
        assert_refused_matching_twin(
            &mut v, twin, twin_actor, twin_agent, outsider, a, &run1, &wakes1,
        );
    }
    assert_eq!(
        alive_log_count(&mut v),
        0,
        "denied third-party alive leaves no log"
    );

    // Denied third-party alive/ack did NOT renew the lease: advancing past LEASE_MS ends run1 as SEAT_GONE.
    let _ = v.tick_after((LEASE_MS as u64) / 2);
    let gone = hand(&mut v, &the_try_after(&run1));
    assert_eq!(
        gone.end,
        SeatEnd::Failed {
            word: words::SEAT_GONE
        }
    );
    assert_eq!(gone.undone, wakes1);

    for a in Action::BOUND {
        set_key(&mut v, &a.key(), false);
    }

    // D. Wrong place and wrong run id for authorized attacher: alive leaves no log.
    let (run2, wakes2) = setup_carried(&mut v, Some(attacher), agent, 2, "bw3", "bw4");
    let wrong_run = refused(invoke_action(
        &mut v,
        Some(attacher),
        Action::Alive,
        agent,
        run1.id,
        Vec::new(),
        home(),
    ));
    assert_eq!(wrong_run.word, words::NOT_THIS_TRY);
    let wrong_place_take = refused(invoke_action(
        &mut v,
        Some(attacher),
        Action::Take,
        agent,
        run2.id,
        Vec::new(),
        elsewhere(),
    ));
    assert_eq!(wrong_place_take.word, words::NOT_ATTACHED);
    let wrong_place_alive = refused(invoke_action(
        &mut v,
        Some(attacher),
        Action::Alive,
        agent,
        run2.id,
        Vec::new(),
        elsewhere(),
    ));
    assert_eq!(wrong_place_alive.word, words::NOT_ATTACHED);
    assert_eq!(alive_log_count(&mut v), 0);

    // E. Third-party detach succeeds ONLY with the detach key, preserving real `by`.
    let detach_grant = give(
        &mut v,
        outsider,
        None,
        &[setting_key_power(&Action::Detach.key()).unwrap()],
    );
    assert_applied_action(
        &mut v,
        Some(outsider),
        attacher.person.0,
        Action::Detach,
        &run2,
        &wakes2,
        &[outsider_base, detach_grant.0],
    );
    // Detached attachment: authorized attacher gets exact absent-attachment refusal, no synthetic heartbeat.
    for read_action in [Action::Take, Action::Alive] {
        assert_refused_matching_twin(
            &mut v,
            twin,
            twin_actor,
            twin_agent,
            attacher,
            read_action,
            &run2,
            &wakes2,
        );
    }
    assert_eq!(alive_log_count(&mut v), 0);

    // F. Replay, cursor continuity, and prior-lease checks on re-attached seat.
    let ack_grant = give(
        &mut v,
        attacher,
        None,
        &[setting_key_power(&Action::Ack.key()).unwrap()],
    );
    let res_grant = give(
        &mut v,
        attacher,
        None,
        &[setting_key_power(&Action::Result.key()).unwrap()],
    );
    let (run3, wakes3) = setup_carried(&mut v, Some(attacher), agent, 3, "bw5", "bw6");
    let (_, att_before_3) = stored_attachment_raw(&mut v, agent);
    assert_eq!(
        att_before_3.handed, 4,
        "prior runs' wakes stay in cursor base"
    );
    let (page_bytes, _) = done(
        v.call_as(
            &attacher.key,
            verbs::TAKE,
            &TakeArgs {
                agent,
                cursor: att_before_3.handed + 1,
            },
            home(),
        ),
        &verbs::TAKE,
    );
    assert_eq!(
        decode::<WakesTaken>(&page_bytes),
        WakesTaken {
            run: Some(run3.id),
            wakes: vec![wakes3[1]],
            cursor: att_before_3.handed + 2,
        }
    );

    // Ack replay: second identical ack marks 0.
    let (ack1_bytes, ack1_rcpt) = done(
        invoke_action(
            &mut v,
            Some(attacher),
            Action::Ack,
            agent,
            run3.id,
            vec![wakes3[0]],
            home(),
        ),
        &verbs::ACK,
    );
    assert_eq!(
        decode::<Acked>(&ack1_bytes),
        Acked {
            run: run3.id,
            marked: 1,
            taken: 1
        }
    );
    assert_eq!(
        stored_receipt(&mut v, ack1_rcpt.id).under,
        vec![attacher_base, ack_grant.0]
    );
    let (ack2_bytes, _) = done(
        invoke_action(
            &mut v,
            Some(attacher),
            Action::Ack,
            agent,
            run3.id,
            vec![wakes3[0]],
            home(),
        ),
        &verbs::ACK,
    );
    assert_eq!(
        decode::<Acked>(&ack2_bytes),
        Acked {
            run: run3.id,
            marked: 0,
            taken: 1
        }
    );

    // Result replay and post-result ack change nothing.
    let (res1_bytes, res1_rcpt) = done(
        invoke_action(
            &mut v,
            Some(attacher),
            Action::Result,
            agent,
            run3.id,
            Vec::new(),
            home(),
        ),
        &verbs::RESULT,
    );
    assert_eq!(
        decode::<ResultTaken>(&res1_bytes),
        ResultTaken {
            run: run3.id,
            first: true
        }
    );
    assert_eq!(
        stored_receipt(&mut v, res1_rcpt.id).under,
        vec![attacher_base, res_grant.0]
    );
    let (raw_after_res1, _) = stored_attachment_raw(&mut v, agent);
    let (res2_bytes, _) = done(
        invoke_action(
            &mut v,
            Some(attacher),
            Action::Result,
            agent,
            run3.id,
            Vec::new(),
            home(),
        ),
        &verbs::RESULT,
    );
    assert_eq!(
        decode::<ResultTaken>(&res2_bytes),
        ResultTaken {
            run: run3.id,
            first: false
        }
    );
    let (ack_after_res_bytes, _) = done(
        invoke_action(
            &mut v,
            Some(attacher),
            Action::Ack,
            agent,
            run3.id,
            vec![wakes3[1]],
            home(),
        ),
        &verbs::ACK,
    );
    assert_eq!(
        decode::<Acked>(&ack_after_res_bytes),
        Acked {
            run: run3.id,
            marked: 0,
            taken: 1
        }
    );
    let (raw_after_repeats, _) = stored_attachment_raw(&mut v, agent);
    assert_eq!(
        raw_after_repeats.stamp, raw_after_res1.stamp,
        "repeat result and post-result ack do not rewrite row"
    );
    let end3 = hand(&mut v, &the_try_after(&run3));
    assert_eq!(end3.end, SeatEnd::Ended);
    assert_eq!(end3.undone, vec![wakes3[1]]);

    // Prior-run alive/ack/result while run4 is carried: refused NOT_THIS_TRY, no lease renewal.
    let (run4, wakes4) = setup_carried(&mut v, Some(attacher), agent, 4, "bw7", "bw8");
    let _ = v.tick_after((LEASE_MS as u64) * 3 / 4);
    for prior_action in [Action::Alive, Action::Ack, Action::Result] {
        let r = refused(invoke_action(
            &mut v,
            Some(attacher),
            prior_action,
            agent,
            run3.id,
            vec![wakes3[0]],
            home(),
        ));
        assert_eq!(r.word, words::NOT_THIS_TRY);
    }
    assert_eq!(alive_log_count(&mut v), 0);
    let _ = v.tick_after((LEASE_MS as u64) / 2);
    let gone4 = hand(&mut v, &the_try_after(&run4));
    assert_eq!(
        gone4.end,
        SeatEnd::Failed {
            word: words::SEAT_GONE
        }
    );
    assert_eq!(gone4.undone, wakes4);

    // Revoke alive_grant: denied alive on run5 does NOT renew the lease.
    take_back(&mut v, alive_grant);
    let (run5, wakes5) = setup_carried(&mut v, Some(attacher), agent, 5, "bw9", "bw10");
    let _ = v.tick_after((LEASE_MS as u64) * 3 / 4);
    assert_refused_matching_twin(
        &mut v,
        twin,
        twin_actor,
        twin_agent,
        attacher,
        Action::Alive,
        &run5,
        &wakes5,
    );
    assert_eq!(alive_log_count(&mut v), 0);
    let _ = v.tick_after((LEASE_MS as u64) / 2);
    let gone5 = hand(&mut v, &the_try_after(&run5));
    assert_eq!(
        gone5.end,
        SeatEnd::Failed {
            word: words::SEAT_GONE
        }
    );
    let _ = (take_grant, ack_grant, res_grant);

    // G. Agent eligibility for named openings (as attacher on take/alive and as outsider on detach).
    let helper = v.let_in_agent("agent-helper", None);
    let named = (helper.person, v.host().gate().machine(), None::<Id>);
    let answer = v.owner_answer(machine::NAME_AGENT, &named, log_place());
    v.done_or_confirmed(answer, &machine::NAME_AGENT);
    let helper_base = give_ordinary(&mut v, helper);
    let (h_req, h_wakes) = setup_carried(&mut v, Some(helper), agent2, 1, "hw1", "hw2");
    assert_refused_matching_twin(
        &mut v,
        twin,
        twin_actor,
        twin_agent,
        helper,
        Action::Take,
        &h_req,
        &h_wakes,
    );
    assert_refused_matching_twin(
        &mut v,
        twin,
        twin_actor,
        twin_agent,
        helper,
        Action::Alive,
        &h_req,
        &h_wakes,
    );
    let h_take = give(
        &mut v,
        helper,
        None,
        &[setting_key_power(&Action::Take.key()).unwrap()],
    );
    assert_applied_action(
        &mut v,
        Some(helper),
        helper.person.0,
        Action::Take,
        &h_req,
        &h_wakes,
        &[helper_base, h_take.0],
    );
    let h_alive = give(
        &mut v,
        helper,
        None,
        &[setting_key_power(&Action::Alive.key()).unwrap()],
    );
    assert_applied_action(
        &mut v,
        Some(helper),
        helper.person.0,
        Action::Alive,
        &h_req,
        &h_wakes,
        &[helper_base, h_alive.0],
    );

    // Agent as third-party detacher on attacher's seat of `agent`.
    let (run6, wakes6) = setup_carried(&mut v, Some(attacher), agent, 6, "bw11", "bw12");
    assert_refused_matching_twin(
        &mut v,
        twin,
        twin_actor,
        twin_agent,
        helper,
        Action::Detach,
        &run6,
        &wakes6,
    );
    let h_detach = give(
        &mut v,
        helper,
        None,
        &[setting_key_power(&Action::Detach.key()).unwrap()],
    );
    assert_applied_action(
        &mut v,
        Some(helper),
        attacher.person.0,
        Action::Detach,
        &run6,
        &wakes6,
        &[helper_base, h_detach.0],
    );
}

#[test]
fn owner_key_attachment() {
    check_declaration();
    let mut twin = vault_with_caller(verbs::TAKE);
    let twin_agent: Id = twin
        .let_in_agent("agent-absent", Some(home()))
        .person
        .into();
    let twin_actor = twin.let_in("actor-absent", None);
    give_ordinary(&mut twin, twin_actor);
    for action in Action::ALL {
        run_matrix_for(action, &mut twin, twin_actor, twin_agent);
    }
    check_boundaries(&mut twin, twin_actor, twin_agent);
}
