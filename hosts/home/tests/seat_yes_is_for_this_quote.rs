//! M2 · Check-in binding (`seat-yes-is-for-this-quote`):
//! Real disposable temporary rooted vault, real Gate, real Grants, real Line/meter,
//! real Check-in, fake time, and recording outside port (no live network, credentials,
//! or external services).

use core_gate::core_body::part_a::setting::{SET, SlotValue};
use core_gate::core_body::part_b::{
    checkin::{
        self, ANSWER, AnswerArgs, AskArgs, Author, Mode as CheckinMode, ModeChange, ModeRow,
        OBJECT, OpenAskSeen, ProofKind, QuoteAskSeen, Reply, Subject, WITHDRAW, WRITE_MODE_ROW,
        Whom, WithdrawArgs, WithdrawReason, checkin_keys, mode_row_id,
    },
    grant::{
        self, GIVE, GrantId, GrantKind, GrantState, MAKE_OWNER, Reach, SHOW, Shown, TAKE_BACK,
        TakeBack,
    },
    line::{self, LineSeen},
    machine::NAME_AGENT,
};
use core_gate::effect::{LookUp, OutsidePort, SendOutcome, WireRequest};
use core_gate::meter::{
    End, MachineId, Mode, Quote, QuotedEffect, Restriction, Scope, Stage, checked_ceiling,
    inputs_digest,
};
use core_gate::tick::{TickBudget, TickReport};
use core_gate::types::{CallAnswer, CallId, CallReq, ReceiptEnd};
use core_line::{
    HeldFor, HoldRequest, HoldStage, IssuerRequest, KEY_CAP, LineId, Unit, UnitClass, cap_place,
};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::setting::{Loss, SettingPlace, Value as SettingValue};
use core_pack_api::rows::memory::Source;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{
    Batch, Draft, Expected, KindDecl, ReaderRule, RowKey, Shape, View,
};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
    FarAnswer, HookOutcome, HookPoint, MoneyOut, PayerLine, Pin, PortCall, PortDecl, PortOperation,
    Quote as DeclQuote, Reach as PortReach, Undo, VerbDecl, Version,
};
use pack_notes::forms::{CreateArgs as NoteCreateArgs, Created as NoteCreated};
use pack_tasks::forms::{
    AnswerArgs as TaskAnswerArgs, Answered as TaskAnswered, AskArgs as TaskAskArgs, AskOption,
    AskSpecFirst, Brief as TaskBrief, CreateArgsFirst as TaskCreateArgs, Created as TaskCreated,
    Decide, DefaultBranch, KeyedAsked as TaskAsked, Role as TaskRole,
};
use proofs_host::{Build, LetIn, Vault, done, refused};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

const PACK: Name = Name::new("bill");
const BUY: Name = Name::new("bill.buy");
const PUT_POLICY: Name = Name::new("bill.put_policy");
const POLICY_KIND: Name = Name::new("bill.policy");
const WIRE: Name = Name::new("bill.wire");
const SEND: Name = Name::new("bill.wire.send");
const FORM: Name = Name::new("bill.payload");
const USE: Name = Name::new("bill.use");
const UNIT_CASH: Name = Name::new("usd.cent");
const UNIT_CREDIT: Name = Name::new("api.credit");
const UNIT_COMPUTE: Name = Name::new("gpu.second");

fn id(tag: &str) -> Id {
    Id::of(
        Purpose::new("test.seat_yes_is_for_this_quote"),
        &[tag.as_bytes()],
    )
}

fn home() -> Place {
    Place::whole_world(id("home"))
}

fn vault_place() -> Place {
    Place::whole_world(Id::of(Purpose::new("vault.log_place"), &[]))
}

fn bill_declaration() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.effects = vec![EffectDecl {
        name: USE,
        guarded: false,
    }];
    let mut send = PortOperation::new(SEND, PortReach::EffectOutside, FORM, FORM);
    send.look_up = true;
    send.safe_to_repeat = true;
    d.ports_offered = vec![PortDecl::new(WIRE, FORM, FORM).with(send)];

    let mut buy = VerbDecl::write(
        BUY,
        FORM,
        FORM,
        classes::OUTBOUND_SEND,
        Undo::OneWay,
        &[USE],
    )
    .calling(WIRE, SEND);
    buy.losses = vec![Loss::MoneyLeaving];
    buy.money = Some(MoneyOut {
        quote: DeclQuote::Input { unit: UNIT_CASH },
        payer: PayerLine::Input,
    });
    // Also a flexible metered write verb whose price/unit comes purely from the trusted Quote
    // (supporting Cash, Credit, and ComputeSeconds lines cleanly).
    let mut buy_credit = VerbDecl::write(
        Name::new("bill.buy_credit"),
        FORM,
        FORM,
        classes::OUTBOUND_SEND,
        Undo::OneWay,
        &[USE],
    )
    .calling(WIRE, SEND);
    buy_credit.losses = vec![Loss::MoneyLeaving];
    buy_credit.money = Some(MoneyOut {
        quote: DeclQuote::Input { unit: UNIT_CREDIT },
        payer: PayerLine::Input,
    });

    let mut buy_compute = VerbDecl::write(
        Name::new("bill.buy_compute"),
        FORM,
        FORM,
        classes::OUTBOUND_SEND,
        Undo::OneWay,
        &[USE],
    )
    .calling(WIRE, SEND);
    buy_compute.losses = vec![Loss::MoneyLeaving];
    buy_compute.money = Some(MoneyOut {
        quote: DeclQuote::Input { unit: UNIT_COMPUTE },
        payer: PayerLine::Input,
    });

    let put_policy = VerbDecl::write(
        PUT_POLICY,
        FORM,
        FORM,
        classes::REVERSIBLE_WORK,
        Undo::ByVerb { verb: PUT_POLICY },
        &[USE],
    );
    d.kinds = vec![
        KindDecl::new(POLICY_KIND, POLICY_KIND, Shape::Table).read_by(ReaderRule::AnyoneInThePlace),
    ];
    d.verbs = vec![buy, buy_credit, buy_compute, put_policy];
    d
}

const BUY_CREDIT: Name = Name::new("bill.buy_credit");
const BUY_COMPUTE: Name = Name::new("bill.buy_compute");

struct BillBody;
impl CompiledBody for BillBody {
    fn pin(&self) -> Pin {
        bill_declaration().pin()
    }

    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(vec![])
    }

    fn call(
        &self,
        verb: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let frame: ActInput = postcard::from_bytes(input).map_err(|_| {
            Refusal::new(
                Name::new("bill.bad_input"),
                "could not decode ActInput for bill",
            )
        })?;
        if *verb == PUT_POLICY {
            let (row_id, body): (Id, String) = postcard::from_bytes(&frame.args).map_err(|_| {
                Refusal::new(
                    Name::new("bill.bad_policy"),
                    "could not decode bill.put_policy args",
                )
            })?;
            let key = RowKey::by_id(POLICY_KIND, row_id);
            let expected = view
                .get(&key)
                .map_or(Expected::Absent, |r| Expected::Version(r.version()));
            let batch = Batch::new().expect(key.clone(), expected).put(Draft::of(
                key,
                POLICY_KIND,
                cx.place,
                &body,
            ));
            return Ok(Answer {
                output: Vec::new(),
                batch,
                ..Answer::default()
            });
        }
        core.call_port(&PortCall::new(WIRE, SEND), &frame.args, None)
            .journalled()?;
        Ok(Answer {
            output: b"dispatched".to_vec(),
            ..Answer::default()
        })
    }
}

#[derive(Default)]
struct Recorder {
    sent: Mutex<Vec<(Id, Vec<u8>)>>,
    unknown: AtomicBool,
}

impl Recorder {
    fn sends(&self) -> usize {
        self.sent.lock().unwrap().len()
    }

    fn payloads(&self) -> Vec<(Id, Vec<u8>)> {
        self.sent.lock().unwrap().clone()
    }

    fn set_unknown(&self, yes: bool) {
        self.unknown.store(yes, Ordering::SeqCst);
    }
}

impl OutsidePort for Recorder {
    fn send(&self, act: Id, request: &[u8]) -> SendOutcome {
        self.sent.lock().unwrap().push((act, request.to_vec()));
        if self.unknown.load(Ordering::SeqCst) {
            return SendOutcome::Unknown;
        }
        SendOutcome::Sent {
            answer: FarAnswer {
                status: 200,
                body: b"accepted".to_vec(),
                ..Default::default()
            }
            .encode(),
        }
    }

    fn look_up(&self, _: Id, _: &[u8]) -> LookUp {
        if self.unknown.load(Ordering::SeqCst) {
            LookUp::CannotTell
        } else {
            LookUp::NotThere
        }
    }
}

fn quote_asks(v: &mut Vault) -> Vec<OpenAskSeen> {
    v.open_asks()
        .into_iter()
        .filter(|a| a.quote.is_some())
        .collect()
}

fn open_vault() -> (Vault, Arc<Recorder>) {
    let recorder = Arc::new(Recorder::default());
    let mut build = Build::default()
        .with_pack(bill_declaration(), BillBody)
        .with_pack(pack_notes::declaration(), pack_notes::body())
        .with_pack(pack_tasks::declaration(), pack_tasks::body());
    build.outside.insert(WIRE, recorder.clone());
    let mut v = Vault::open(build);
    v.install(&bill_declaration());
    v.install(&pack_notes::declaration());
    v.install(&pack_tasks::declaration());
    (v, recorder)
}

fn line_seen(v: &mut Vault, line: LineId) -> LineSeen {
    v.owner(line::READ, &line, home())
}

fn set_line_cap(v: &mut Vault, line: LineId, cap: i64) {
    let slot = SlotValue {
        key: KEY_CAP,
        place: cap_place(&line),
        value: SettingValue::Int(cap),
    };
    let ans = v.owner_answer(SET, &slot, vault_place());
    v.done_or_confirmed(ans, &SET);
}

fn tick_allowing_refusal(v: &mut Vault, ms: u64) -> TickReport {
    v.machine.later(ms);
    v.host().tick(TickBudget::default())
}

fn name_agent_here(v: &mut Vault, who: &LetIn) {
    let machine = MachineId(v.host().gate().machine());
    let ans = v.owner_answer(
        NAME_AGENT,
        &(who.person, machine, None::<MachineId>),
        vault_place(),
    );
    v.done_or_confirmed(ans, &NAME_AGENT);
}

fn create_price_row(v: &mut Vault, text: &str) -> (Id, RowKey, Id) {
    let row_id = id(&format!("policy-row:{text}:{}", v.now()));
    let ans = v.owner_answer(PUT_POLICY, &(row_id, text.to_string()), home());
    v.done_or_confirmed(ans, &PUT_POLICY);
    let key = RowKey::by_id(POLICY_KIND, row_id);
    let version = v
        .stored_rows()
        .into_iter()
        .find(|(k, _)| k == &key)
        .expect("policy row stored")
        .1
        .version();
    v.reopen();
    (row_id, key, version)
}

fn update_price_row(v: &mut Vault, row_id: Id, new_text: &str) -> Id {
    let ans = v.owner_answer(PUT_POLICY, &(row_id, new_text.to_string()), home());
    v.done_or_confirmed(ans, &PUT_POLICY);
    let key = RowKey::by_id(POLICY_KIND, row_id);
    let version = v
        .stored_rows()
        .into_iter()
        .find(|(k, _)| k == &key)
        .expect("policy row updated")
        .1
        .version();
    v.reopen();
    version
}

fn give_spend_grant(
    v: &mut Vault,
    who: &LetIn,
    verbs: &[Name],
    line: LineId,
    max_amount: u64,
) -> GrantId {
    let mut powers: BTreeSet<Name> = verbs.iter().cloned().collect();
    powers.insert(BUY);
    let mut line_maxima = BTreeMap::new();
    line_maxima.insert(line.0, max_amount);
    let give = grant::Give {
        holder: Holder::person(who.person),
        role: None,
        powers,
        reach: Reach::At(home()),
        kind: GrantKind::Ordinary,
        line_maxima,
        widens: None,
    };
    let ans = v.owner_answer(GIVE, &give, vault_place());
    v.done_or_confirmed(ans, &GIVE);
    let shown: Shown = v.owner(SHOW, &(), vault_place());
    shown
        .grants
        .iter()
        .rev()
        .find(|(g, s)| {
            *s == GrantState::Standing
                && g.holder == Holder::person(who.person)
                && g.line_maxima.get(&line.0) == Some(&max_amount)
        })
        .expect("newly granted spend grant")
        .0
        .id
}

fn revoke_grant(v: &mut Vault, grant: GrantId) {
    let ans = v.owner_answer(TAKE_BACK, &TakeBack { grant }, vault_place());
    v.done_or_confirmed(ans, &TAKE_BACK);
}

fn write_standing_mode(
    v: &mut Vault,
    about: Subject,
    at: Reach,
    whom: Whom,
    mode: CheckinMode,
) -> checkin::ModeRowId {
    let owner = v.owner_person();
    let author = Author::OwnerLoosening(owner);
    let row_id = mode_row_id(&about, &at, &whom, &author);
    let row = ModeRow {
        id: row_id,
        about,
        at,
        whom,
        author,
        mode,
    };
    let ans = v.owner_answer(WRITE_MODE_ROW, &ModeChange::Put(row), vault_place());
    v.done_or_confirmed(ans, &WRITE_MODE_ROW);
    row_id
}

fn clear_standing_mode(v: &mut Vault, row_id: checkin::ModeRowId) {
    let ans = v.owner_answer(WRITE_MODE_ROW, &ModeChange::Clear(row_id), vault_place());
    v.done_or_confirmed(ans, &WRITE_MODE_ROW);
}

#[allow(clippy::too_many_arguments)]
fn build_quoted_call(
    v: &mut Vault,
    who: &LetIn,
    call_label: &str,
    verb: Name,
    line: LineId,
    unit: Unit,
    ceiling: u64,
    payload: &[u8],
    purpose: &str,
    job: &str,
    provider: &str,
    account: &str,
    offer: &str,
    price_revision: Id,
    price_row: Option<RowKey>,
    expiry: Moment,
    absolute_end: Moment,
    quantum_ms: u64,
    units_per_quantum: u64,
    tariff_duration_ms: Option<u64>,
    unit_divisor: u64,
    restrictions: Vec<Restriction>,
) -> (CallReq, QuotedEffect) {
    let call = CallId::of(&[b"seat_yes_quote", call_label.as_bytes()]);
    let input = ActInput {
        payer: Some(line.0),
        amount: Some(ceiling),
        args: payload.to_vec(),
        ..Default::default()
    }
    .encode();
    let presented = v.proof_of(call, &who.key);
    let req = CallReq {
        call,
        verb,
        input,
        presented,
        place: home(),
        for_whom: None,
    };
    let machine = MachineId(v.host().gate().machine());
    let quote = Quote {
        request: IssuerRequest {
            issuer: machine,
            generation: 1,
            hold: HoldRequest {
                line,
                amount: ceiling,
                unit,
                held_for: HeldFor::Act(call.0),
            },
        },
        effect: id(&format!("effect:{call_label}")),
        client: MachineId(id(&format!("client:{call_label}"))),
        person: who.person.0,
        provider: provider.into(),
        account: account.into(),
        parents: vec![],
        mode: Mode::Measured,
        quantum_ms,
        units: units_per_quantum,
        restrictions,
    };
    let quoted = QuotedEffect {
        quote,
        purpose: purpose.into(),
        job: job.into(),
        offer: offer.into(),
        price_revision,
        price_row,
        expiry,
        absolute_end,
        tariff_duration_ms,
        unit_divisor,
    };
    (req, quoted)
}

#[test]
fn hold_within_cap_single_open_ask_repeated_ticks_and_reopen_preserves_quote_facts() {
    let (mut v, recorder) = open_vault();
    let owner = v.owner_person();
    let bob = v.let_in_agent("bob-agent", None);
    let unit = Unit::new(UnitClass::Cash, UNIT_CASH);
    let line = v.open_line_with_cap(owner, unit.clone(), home(), 100);
    let bob_grant = give_spend_grant(&mut v, &bob, &[BUY], line, 100);
    let (_, price_row, price_rev) = create_price_row(&mut v, "h100-spot: 351 milli-cents / 60s");

    // Round up at tariff quanta (61_000 ms / 60_000 ms -> 2 quanta) then to Line unit (702 / 100 -> 8 cents).
    let ceiling = checked_ceiling(61_000, 60_000, 351, 100).unwrap();
    assert_eq!(ceiling, 8);

    let now = v.now();
    let expiry = Moment(now + 20_000);
    let absolute_end = Moment(now + 120_000);
    let (req, quoted) = build_quoted_call(
        &mut v,
        &bob,
        "train-sweep-1",
        BUY,
        line,
        unit.clone(),
        ceiling,
        b"sweep-hyperparams-v1",
        "Run hyperparameter sweep",
        "job-sweep-42",
        "acme-gpu",
        "prod-acct",
        "h100-spot-v1",
        price_rev,
        Some(price_row.clone()),
        expiry,
        absolute_end,
        60_000,
        351,
        Some(61_000),
        100,
        vec![],
    );

    // 1. Within cap needing consent -> held with ONE open Owner check-in, ZERO Line hold, ZERO sends.
    let ans = v.host().call_quoted(req.clone(), &quoted);
    let (held_id, hold_receipt) = match ans {
        CallAnswer::Held { held, receipt } => (held, receipt),
        other => panic!("expected Held, got {other:?}"),
    };
    assert_eq!(hold_receipt.end, ReceiptEnd::Held);
    assert_eq!(recorder.sends(), 0);
    assert_eq!(
        line_seen(&mut v, line).held,
        0,
        "pending check-in must reserve NO Line hold"
    );
    assert_eq!(line_seen(&mut v, line).spent, 0);
    assert_eq!(v.host().read_metered(quoted.quote.effect).unwrap(), None);

    // Verify Owner's open_asks shows ONE ask with ALL required quote & binding facts.
    let asks = v.open_asks();
    assert_eq!(asks.len(), 1, "exactly one open owner check-in expected");
    let ask = &asks[0];
    assert_eq!(ask.verb.as_ref(), Some(&BUY));
    assert_eq!(ask.place, Some(home()));
    assert_eq!(ask.cutoff, Some(expiry));
    let shown: &QuoteAskSeen = ask.quote.as_ref().expect("QuoteAskSeen populated");
    assert_eq!(shown.purpose, "Run hyperparameter sweep");
    assert_eq!(shown.job, "job-sweep-42");
    assert_eq!(shown.payer, owner.0);
    assert_eq!(shown.line, line);
    assert_eq!(shown.provider, "acme-gpu");
    assert_eq!(shown.account, "prod-acct");
    assert_eq!(shown.offer, "h100-spot-v1");
    assert_eq!(shown.ceiling, 8);
    assert_eq!(shown.unit, unit);
    assert_eq!(shown.expiry, expiry);
    assert_eq!(shown.room, Some(100));
    assert_eq!(shown.act, req.call);
    assert_eq!(shown.requester, Holder::person(bob.person));
    assert_eq!(shown.grants, vec![bob_grant.0]);
    assert_eq!(shown.place, home());
    assert_eq!(shown.inputs, inputs_digest(&req.input));
    assert_eq!(shown.price_revision, price_rev);
    assert_eq!(shown.absolute_end, absolute_end);
    assert_eq!(shown.quote_effect, quoted.quote.effect);

    // Verify JSON and postcard round-trip of OpenAskSeen with QuoteAskSeen.
    let json_text = serde_json::to_string(ask).unwrap();
    let json_back: OpenAskSeen = serde_json::from_str(&json_text).unwrap();
    assert_eq!(&json_back, ask);
    let bin = postcard::to_allocvec(ask).unwrap();
    let bin_back: OpenAskSeen = postcard::from_bytes(&bin).unwrap();
    assert_eq!(&bin_back, ask);

    // 2. Repeated ticks keep the EXACT SAME single ask, buy nothing, reserve nothing.
    for _ in 0..5 {
        let report = v.tick_after(500);
        assert!(report.refused.is_empty(), "{:?}", report.refused);
    }
    assert_eq!(v.open_asks(), asks);
    assert_eq!(recorder.sends(), 0);
    assert_eq!(line_seen(&mut v, line).held, 0);

    // Repeating the exact same call_quoted returns the same Held without opening a duplicate ask.
    let mut repeat_req = req.clone();
    repeat_req.presented = v.proof_of(req.call, &bob.key);
    let repeated = v.host().call_quoted(repeat_req, &quoted);
    assert!(matches!(repeated, CallAnswer::Held { held, .. } if held == held_id));
    assert_eq!(v.open_asks(), asks);
    assert_eq!(recorder.sends(), 0);

    // Mismatched repeat on the same act id (changed price_revision / offer / ceiling) is refused.
    let mut mutated_quoted = quoted.clone();
    mutated_quoted.price_revision = id("forged-price-rev");
    let mut bad_req = req.clone();
    bad_req.presented = v.proof_of(req.call, &bob.key);
    assert_eq!(
        refused(v.host().call_quoted(bad_req, &mutated_quoted))
            .word
            .as_str(),
        "gate.meter_conflict"
    );
    // Mutated inputs on the same act id are refused (call id reused for different request).
    let mut mutated_input_req = req.clone();
    mutated_input_req.input = ActInput {
        payer: Some(line.0),
        amount: Some(ceiling),
        args: b"tampered-hyperparams".to_vec(),
        ..Default::default()
    }
    .encode();
    mutated_input_req.presented = v.proof_of(req.call, &bob.key);
    assert!(matches!(
        v.host().call_quoted(mutated_input_req, &quoted),
        CallAnswer::Refused { .. }
    ));

    // A second act id attempting to reuse the same quote.effect is refused.
    let (other_act_req, mut reused_effect_quoted) = build_quoted_call(
        &mut v,
        &bob,
        "train-sweep-other-act",
        BUY,
        line,
        unit.clone(),
        ceiling,
        b"sweep-hyperparams-v1",
        "Run hyperparameter sweep",
        "job-sweep-42",
        "acme-gpu",
        "prod-acct",
        "h100-spot-v1",
        price_rev,
        Some(price_row.clone()),
        expiry,
        absolute_end,
        60_000,
        351,
        Some(61_000),
        100,
        vec![],
    );
    reused_effect_quoted.quote.effect = quoted.quote.effect;
    assert_eq!(
        refused(v.host().call_quoted(other_act_req, &reused_effect_quoted))
            .word
            .as_str(),
        "gate.meter_conflict"
    );

    // Plain unquoted Host::call on the same act id is refused.
    let mut plain_req = req.clone();
    plain_req.presented = v.proof_of(req.call, &bob.key);
    assert_eq!(
        refused(v.host().call(plain_req)).word.as_str(),
        "gate.meter_conflict"
    );
    // Non-owner cannot see the Owner quote check-in in open_asks.
    v.give(
        Holder::person(bob.person),
        None,
        &[Name::new("memory.read")],
        Reach::At(home()),
    );
    let bob_seen: Vec<OpenAskSeen> = match v.call_as(&bob.key, checkin::OPEN_ASKS, &(), home()) {
        CallAnswer::Done { output, .. } => postcard::from_bytes(&output).unwrap(),
        other => panic!("expected open_asks Done for bob, got {other:?}"),
    };
    assert!(
        bob_seen.is_empty(),
        "non-owner must not see Owner quote ask"
    );
    assert_eq!(v.open_asks(), asks);
    assert_eq!(recorder.sends(), 0);

    // 3. Reopen the vault: pending ask and ALL bound quote facts survive on disk, zero Line hold.
    v.reopen();
    assert_eq!(v.open_asks(), asks);
    assert_eq!(line_seen(&mut v, line).held, 0);
    assert_eq!(v.host().read_metered(quoted.quote.effect).unwrap(), None);
    assert_eq!(recorder.sends(), 0);

    // 4. Owner resumes via exact checkin.answer (ApproveOnce) -> reserves hold and sends ONCE.
    let go = AnswerArgs {
        ask: ask.ask,
        effect: ask.effect,
        reply: Reply::ApproveOnce,
        proof: ProofKind::ConfirmByHand,
    };
    done(v.owner_answer(ANSWER, &go, home()), &ANSWER);
    let report = v.tick_after(100);
    assert!(report.refused.is_empty(), "{:?}", report.refused);

    assert_eq!(recorder.sends(), 1);
    let wire = WireRequest::read(&recorder.payloads()[0].1).expect("WireRequest envelope");
    assert_eq!(wire.payload, b"sweep-hyperparams-v1");
    assert!(v.open_asks().is_empty());

    // Binding hold is now taken and counts until verifiably released via finish_metered.
    let reading = v
        .host()
        .read_metered(quoted.quote.effect)
        .unwrap()
        .expect("meter reading present after resume");
    assert_eq!(reading.stage, Stage::Accepted);
    assert_eq!(reading.hold.stage, HoldStage::Held);
    assert_eq!(reading.hold.amount, 8);
    assert_eq!(line_seen(&mut v, line).held, 8);

    // Settle with measured evidence (59_000 ms -> 1 quantum * 351 / 100 -> 4 cents).
    let start = Moment(v.now());
    v.machine.later(59_000);
    let empty = Moment(v.now());
    let settle_receipt = v
        .host()
        .finish_metered(
            &reading.admission.lease,
            &End::Measured {
                evidence: id("measured-evidence-1"),
                start,
                empty,
            },
        )
        .unwrap();
    assert_eq!(settle_receipt.end, ReceiptEnd::OutcomeRecorded);
    let settled = line_seen(&mut v, line);
    assert_eq!(settled.held, 0);
    assert_eq!(settled.spent, 4);
    assert_eq!(recorder.sends(), 1);
}

#[test]
fn resume_by_matching_standing_permission_and_already_covered_no_redundant_ask() {
    let (mut v, recorder) = open_vault();
    let owner = v.owner_person();
    let bob = v.let_in_agent("bob-compute", None);
    name_agent_here(&mut v, &bob);
    let charlie = v.let_in_agent("charlie-other", None);
    name_agent_here(&mut v, &charlie);

    // Part A: Already covered act (UnitClass::ComputeSeconds) executes with NO redundant check-in.
    let compute_unit = Unit::new(UnitClass::ComputeSeconds, UNIT_COMPUTE);
    let compute_line = v.open_line_with_cap(owner, compute_unit.clone(), home(), 100);
    give_spend_grant(&mut v, &bob, &[BUY_COMPUTE], compute_line, 100);
    let (_, price_row, price_rev) = create_price_row(&mut v, "a100: 1 gpu-sec / 1000ms");

    let mode_id = write_standing_mode(
        &mut v,
        Subject::Class(classes::OUTBOUND_SEND),
        Reach::At(home()),
        Whom::Person(bob.person),
        CheckinMode::NeverAsk,
    );

    let now = v.now();
    let (req_cov, quoted_cov) = build_quoted_call(
        &mut v,
        &bob,
        "covered-compute",
        BUY_COMPUTE,
        compute_line,
        compute_unit.clone(),
        20,
        b"covered-payload",
        "Already covered GPU step",
        "job-covered-1",
        "acme-compute",
        "acct-a",
        "a100-tier",
        price_rev,
        Some(price_row.clone()),
        Moment(now + 10_000),
        Moment(now + 30_000),
        1_000,
        1,
        Some(20_000),
        1,
        vec![],
    );
    done(v.host().call_quoted(req_cov, &quoted_cov), &BUY_COMPUTE);
    assert!(
        v.open_asks().is_empty(),
        "already covered act must not open a redundant check-in"
    );
    let report = v.tick_after(100);
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    assert_eq!(recorder.sends(), 1);
    assert_eq!(line_seen(&mut v, compute_line).held, 20);
    let lease_cov = v
        .host()
        .read_metered(quoted_cov.quote.effect)
        .unwrap()
        .unwrap()
        .admission
        .lease;
    v.host()
        .finish_metered(
            &lease_cov,
            &End::NotSent {
                evidence: id("return-not-sent-unused"),
            },
        )
        .unwrap_err(); // Accepted send cannot be returned as NotSent!
    let start_c = Moment(v.now());
    v.machine.later(10_000);
    let end_c = Moment(v.now());
    v.host()
        .finish_metered(
            &lease_cov,
            &End::Measured {
                evidence: id("covered-settled"),
                start: start_c,
                empty: end_c,
            },
        )
        .unwrap();
    assert_eq!(line_seen(&mut v, compute_line).held, 0);
    assert_eq!(line_seen(&mut v, compute_line).spent, 10);

    // Part B: Held act resumed via matching live standing permission (UnitClass::Credit) without pressing checkin.answer.
    clear_standing_mode(&mut v, mode_id);
    let credit_unit = Unit::new(UnitClass::Credit, UNIT_CREDIT);
    let credit_line = v.open_line_with_cap(owner, credit_unit.clone(), home(), 50);
    give_spend_grant(&mut v, &bob, &[BUY_CREDIT], credit_line, 50);

    let now = v.now();
    let (req_held, quoted_held) = build_quoted_call(
        &mut v,
        &bob,
        "standing-resume-credit",
        BUY_CREDIT,
        credit_line,
        credit_unit.clone(),
        15,
        b"credit-payload",
        "Inference batch",
        "job-credit-2",
        "acme-llm",
        "acct-llm",
        "pro-tier",
        price_rev,
        Some(price_row.clone()),
        Moment(now + 15_000),
        Moment(now + 45_000),
        1_000,
        1,
        Some(15_000),
        1,
        vec![],
    );
    assert!(matches!(
        v.host().call_quoted(req_held, &quoted_held),
        CallAnswer::Held { .. }
    ));
    assert_eq!(v.open_asks().len(), 1);
    assert_eq!(line_seen(&mut v, credit_line).held, 0);
    assert_eq!(recorder.sends(), 1);

    // Non-matching standing permissions (different person, different class) must NOT resume it.
    let _wrong_person = write_standing_mode(
        &mut v,
        Subject::Class(classes::OUTBOUND_SEND),
        Reach::At(home()),
        Whom::Person(charlie.person),
        CheckinMode::NeverAsk,
    );
    let _wrong_class = write_standing_mode(
        &mut v,
        Subject::Class(classes::DELETE_ITEMS),
        Reach::At(home()),
        Whom::Person(bob.person),
        CheckinMode::NeverAsk,
    );
    assert!(v.tick_after(100).refused.is_empty());
    assert_eq!(v.open_asks().len(), 1);
    assert_eq!(line_seen(&mut v, credit_line).held, 0);
    assert_eq!(recorder.sends(), 1);

    // Make the next send unconfirmed (SendOutcome::Unknown + LookUp::CannotTell) so we also prove
    // an unconfirmed attempt keeps its live hold even when an unrelated check-in ends.
    recorder.set_unknown(true);
    // Now Owner writes a MATCHING live standing permission -> tick resumes without pressing checkin.answer!
    let matching_mode = write_standing_mode(
        &mut v,
        Subject::Class(classes::OUTBOUND_SEND),
        Reach::At(home()),
        Whom::Person(bob.person),
        CheckinMode::NeverAsk,
    );
    let report = v.tick_after(100);
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    assert!(
        v.open_asks().is_empty(),
        "superseded ask must be closed cleanly"
    );
    assert_eq!(recorder.sends(), 2);
    assert_eq!(line_seen(&mut v, credit_line).held, 15);
    let reading_b = v
        .host()
        .read_metered(quoted_held.quote.effect)
        .unwrap()
        .unwrap();
    assert_eq!(
        reading_b.stage,
        Stage::Unknown,
        "unconfirmed attempt stays Unknown"
    );
    let lease_b = reading_b.admission.lease;

    // Part C: Pending check-in reserves nothing while live binding hold counts until verifiably released.
    // Ending an unrelated check-in NEVER releases the live binding hold.
    clear_standing_mode(&mut v, matching_mode);
    let now = v.now();
    let (req_p, quoted_p) = build_quoted_call(
        &mut v,
        &bob,
        "pending-beside-live-hold",
        BUY_CREDIT,
        credit_line,
        credit_unit.clone(),
        30,
        b"pending-payload",
        "Second batch",
        "job-credit-3",
        "acme-llm",
        "acct-llm",
        "pro-tier",
        price_rev,
        Some(price_row),
        Moment(now + 15_000),
        Moment(now + 45_000),
        1_000,
        1,
        Some(30_000),
        1,
        vec![],
    );
    assert!(matches!(
        v.host().call_quoted(req_p, &quoted_p),
        CallAnswer::Held { .. }
    ));
    let asks = v.open_asks();
    assert_eq!(asks.len(), 1);
    // Remaining room is 50 - 15 (live binding hold) = 35, and pending check-in added 0 held!
    assert_eq!(asks[0].quote.as_ref().unwrap().room, Some(35));
    assert_eq!(line_seen(&mut v, credit_line).held, 15);

    // Deny the pending check-in -> live binding hold of 15 MUST remain untouched!
    done(
        v.owner_answer(
            ANSWER,
            &AnswerArgs {
                ask: asks[0].ask,
                effect: asks[0].effect,
                reply: Reply::Deny,
                proof: ProofKind::ConfirmByHand,
            },
            home(),
        ),
        &ANSWER,
    );
    assert!(v.tick_after(100).refused.is_empty());
    assert!(v.open_asks().is_empty());
    assert_eq!(
        line_seen(&mut v, credit_line).held,
        15,
        "denying another ask must never release a live binding hold"
    );
    assert_eq!(recorder.sends(), 2);

    // Unconfirmed attempt is still Unknown and holds 15; only verified settlement releases it.
    assert_eq!(
        v.host()
            .read_metered(quoted_held.quote.effect)
            .unwrap()
            .unwrap()
            .stage,
        Stage::Unknown
    );
    // An unconfirmed attempt cannot be settled by Measured until confirmed, only by terminal invoice.
    let s_b = Moment(v.now());
    v.machine.later(5_000);
    let e_b = Moment(v.now());
    assert_eq!(
        v.host()
            .finish_metered(
                &lease_b,
                &End::Measured {
                    evidence: id("unconfirmed-measured-rejected"),
                    start: s_b,
                    empty: e_b,
                },
            )
            .unwrap_err()
            .word
            .as_str(),
        "gate.meter_invalid_end"
    );
    recorder.set_unknown(false);
    v.host()
        .finish_metered(
            &lease_b,
            &End::Invoiced {
                evidence: id("settle-b"),
                amount: 5,
            },
        )
        .unwrap();
    assert_eq!(line_seen(&mut v, credit_line).held, 0);
    assert_eq!(line_seen(&mut v, credit_line).spent, 5);
}

#[test]
fn yes_is_not_a_cap_raise_tightened_cap_competing_hold_restrictions_and_one_book() {
    let (mut v, recorder) = open_vault();
    let owner = v.owner_person();
    let bob = v.let_in_agent("bob-cap", None);
    let unit = Unit::new(UnitClass::Cash, UNIT_CASH);
    let line = v.open_line_with_cap(owner, unit.clone(), home(), 100);
    give_spend_grant(&mut v, &bob, &[BUY], line, 200);
    let (_, price_row, price_rev) = create_price_row(&mut v, "rate: 1 cent/s");

    // 1. Over-cap quote at submission: refused immediately, NO check-in opened, zero sends.
    let now = v.now();
    let (req_over, quoted_over) = build_quoted_call(
        &mut v,
        &bob,
        "over-cap-initial",
        BUY,
        line,
        unit.clone(),
        101,
        b"too-expensive",
        "Exceeds cap upfront",
        "job-over",
        "acme-gpu",
        "acct-1",
        "h100-max",
        price_rev,
        Some(price_row.clone()),
        Moment(now + 10_000),
        Moment(now + 30_000),
        1_000,
        1,
        None,
        1,
        vec![],
    );
    assert_eq!(
        refused(v.host().call_quoted(req_over, &quoted_over))
            .word
            .as_str(),
        "gate.meter_no_room"
    );
    assert!(
        quote_asks(&mut v).is_empty(),
        "over-cap quote must not open a quote check-in"
    );
    // Any budget review ask opened by Line shortfall stays strictly separate from quote consent asks.
    for review in v.open_asks() {
        assert!(review.quote.is_none());
        assert_eq!(
            review.verb.as_ref().map(Name::as_str),
            Some("host.budget.hit")
        );
    }
    assert_eq!(line_seen(&mut v, line).held, 0);
    assert_eq!(recorder.sends(), 0);

    // 2. Cap tightened before resume: Owner's YES does NOT raise the cap -> shortfall, zero sends.
    let now = v.now();
    let (req_tight, quoted_tight) = build_quoted_call(
        &mut v,
        &bob,
        "cap-tightened",
        BUY,
        line,
        unit.clone(),
        40,
        b"tightened-payload",
        "Run under original cap",
        "job-tight",
        "acme-gpu",
        "acct-1",
        "h100-spot",
        price_rev,
        Some(price_row.clone()),
        Moment(now + 20_000),
        Moment(now + 40_000),
        1_000,
        1,
        Some(40_000),
        1,
        vec![],
    );
    assert!(matches!(
        v.host().call_quoted(req_tight, &quoted_tight),
        CallAnswer::Held { .. }
    ));
    assert_eq!(
        quote_asks(&mut v)[0].quote.as_ref().unwrap().room,
        Some(100)
    );

    // Tighten Line cap from 100 -> 30 before Owner answers.
    set_line_cap(&mut v, line, 30);
    let asks = quote_asks(&mut v);
    assert_eq!(asks.len(), 1);
    assert_eq!(asks[0].quote.as_ref().unwrap().room, Some(30));

    done(
        v.owner_answer(
            ANSWER,
            &AnswerArgs {
                ask: asks[0].ask,
                effect: asks[0].effect,
                reply: Reply::ApproveOnce,
                proof: ProofKind::ConfirmByHand,
            },
            home(),
        ),
        &ANSWER,
    );
    let report = tick_allowing_refusal(&mut v, 100);
    assert!(
        report
            .refused
            .iter()
            .any(|r| r.word.as_str() == "gate.meter_no_room"),
        "expected gate.meter_no_room shortfall on tightened cap, got: {:?}",
        report.refused
    );
    assert_eq!(line_seen(&mut v, line).held, 0);
    assert_eq!(
        v.host().read_metered(quoted_tight.quote.effect).unwrap(),
        None
    );
    assert_eq!(recorder.sends(), 0);
    assert!(quote_asks(&mut v).is_empty());

    // 3. Competing hold takes room before resume: Owner's YES does NOT bypass live exposure.
    set_line_cap(&mut v, line, 100);
    let now = v.now();
    let (req_comp, quoted_comp) = build_quoted_call(
        &mut v,
        &bob,
        "competing-victim",
        BUY,
        line,
        unit.clone(),
        40,
        b"victim-payload",
        "Victim job",
        "job-victim",
        "acme-gpu",
        "acct-1",
        "h100-spot",
        price_rev,
        Some(price_row.clone()),
        Moment(now + 20_000),
        Moment(now + 40_000),
        1_000,
        1,
        Some(40_000),
        1,
        vec![],
    );
    assert!(matches!(
        v.host().call_quoted(req_comp, &quoted_comp),
        CallAnswer::Held { .. }
    ));
    let ask_victim = quote_asks(&mut v).pop().unwrap();

    // Competing reservation by Owner takes 70 out of 100, leaving only 30 room.
    let comp_call = CallId::of(&[b"competing-70"]);
    let comp_now = Moment(v.now());
    let comp_presented = v
        .host()
        .gate()
        .present_signing_key(
            comp_call,
            core_gate::types::Times {
                authority: comp_now,
                recording: comp_now,
            },
        )
        .unwrap();
    let comp_req = CallReq {
        call: comp_call,
        verb: BUY,
        input: ActInput {
            payer: Some(line.0),
            amount: Some(70),
            args: b"competing".to_vec(),
            ..Default::default()
        }
        .encode(),
        presented: comp_presented,
        place: home(),
        for_whom: None,
    };
    let comp_quote = Quote {
        request: IssuerRequest {
            issuer: MachineId(v.host().gate().machine()),
            generation: 1,
            hold: HoldRequest {
                line,
                amount: 70,
                unit: unit.clone(),
                held_for: HeldFor::Act(comp_call.0),
            },
        },
        effect: id("competing-effect-70"),
        client: MachineId(id("competing-client")),
        person: owner.0,
        provider: "acme-gpu".into(),
        account: "acct-2".into(),
        parents: vec![],
        mode: Mode::Measured,
        quantum_ms: 1_000,
        units: 1,
        restrictions: vec![],
    };
    let comp_adm = v.host().reserve_metered(&comp_req, &comp_quote).unwrap();
    assert_eq!(line_seen(&mut v, line).held, 70);
    assert_eq!(quote_asks(&mut v)[0].quote.as_ref().unwrap().room, Some(30));

    // Owner approves victim (40 > remaining 30) -> shortfall, zero sends, competing hold untouched!
    done(
        v.owner_answer(
            ANSWER,
            &AnswerArgs {
                ask: ask_victim.ask,
                effect: ask_victim.effect,
                reply: Reply::ApproveOnce,
                proof: ProofKind::ConfirmByHand,
            },
            home(),
        ),
        &ANSWER,
    );
    let report = tick_allowing_refusal(&mut v, 100);
    assert!(
        report
            .refused
            .iter()
            .any(|r| r.word.as_str() == "gate.meter_no_room"),
        "{:?}",
        report.refused
    );
    assert_eq!(
        line_seen(&mut v, line).held,
        70,
        "competing hold must remain intact"
    );
    assert_eq!(recorder.sends(), 0);

    // 4. One book: a route alias provider string on the SAME shared Line is rejected (cannot split exposure).
    let now = v.now();
    let (req_alias, quoted_alias) = build_quoted_call(
        &mut v,
        &bob,
        "route-alias-attack",
        BUY,
        line,
        unit.clone(),
        10,
        b"alias-payload",
        "Alias attempt",
        "job-alias",
        "acme-gpu-eu-alias", // different provider string on the same Line!
        "acct-1",
        "h100-spot",
        price_rev,
        Some(price_row.clone()),
        Moment(now + 20_000),
        Moment(now + 40_000),
        1_000,
        1,
        Some(10_000),
        1,
        vec![],
    );
    assert_eq!(
        refused(v.host().call_quoted(req_alias, &quoted_alias))
            .word
            .as_str(),
        "gate.meter_unavailable"
    );
    assert!(quote_asks(&mut v).is_empty());
    assert_eq!(recorder.sends(), 0);

    // Release competing hold so we can test scoped restriction tightening cleanly.
    v.host()
        .finish_metered(
            &comp_adm.lease,
            &End::NotSent {
                evidence: id("competing-not-sent"),
            },
        )
        .unwrap();
    assert_eq!(line_seen(&mut v, line).held, 0);

    // 5. Scoped restriction row changed before resume -> zero sends.
    let (cap_note, cap_row, cap_ver) = create_price_row(&mut v, "acct-1 cap: 50");
    let now = v.now();
    let (req_res, quoted_res) = build_quoted_call(
        &mut v,
        &bob,
        "restriction-row-changed",
        BUY,
        line,
        unit,
        40,
        b"restricted-payload",
        "Restricted account spend",
        "job-res",
        "acme-gpu",
        "acct-1",
        "h100-spot",
        price_rev,
        Some(price_row),
        Moment(now + 20_000),
        Moment(now + 40_000),
        1_000,
        1,
        Some(40_000),
        1,
        vec![Restriction {
            scope: Scope::Account,
            row: cap_row,
            version: cap_ver,
            cap: 50,
        }],
    );
    assert!(matches!(
        v.host().call_quoted(req_res, &quoted_res),
        CallAnswer::Held { .. }
    ));
    let ask_res = quote_asks(&mut v).pop().unwrap();
    assert_eq!(ask_res.quote.as_ref().unwrap().room, Some(50));

    // Mutate the pinned restriction row before resume.
    let _new_cap_ver = update_price_row(&mut v, cap_note, "acct-1 cap: 20");
    done(
        v.owner_answer(
            ANSWER,
            &AnswerArgs {
                ask: ask_res.ask,
                effect: ask_res.effect,
                reply: Reply::ApproveOnce,
                proof: ProofKind::ConfirmByHand,
            },
            home(),
        ),
        &ANSWER,
    );
    let report = tick_allowing_refusal(&mut v, 100);
    assert!(
        report
            .refused
            .iter()
            .any(|r| r.word.as_str() == "gate.meter_unavailable"),
        "{:?}",
        report.refused
    );
    assert_eq!(line_seen(&mut v, line).held, 0);
    assert_eq!(recorder.sends(), 0);
}

#[test]
fn mismatched_quote_price_revision_expired_revoked_denied_cancelled_vetoed_and_forged_zero_sends() {
    let (mut v, recorder) = open_vault();
    let owner = v.owner_person();
    let bob = v.let_in_agent("bob-sec", None);
    let charlie = v.let_in("charlie-member", Some(home()));
    let unit = Unit::new(UnitClass::Cash, UNIT_CASH);
    let line = v.open_line_with_cap(owner, unit.clone(), home(), 100);
    let bob_grant = give_spend_grant(&mut v, &bob, &[BUY], line, 100);
    let (price_note, price_row, price_rev_v1) = create_price_row(&mut v, "h100: 10 cents");

    // 1. Price revision changed in vault before resume -> zero sends.
    let now = v.now();
    let (req_pr, quoted_pr) = build_quoted_call(
        &mut v,
        &bob,
        "price-rev-drift",
        BUY,
        line,
        unit.clone(),
        10,
        b"price-drift",
        "Price-bound job",
        "job-pr",
        "acme-gpu",
        "acct-1",
        "h100-spot",
        price_rev_v1,
        Some(price_row.clone()),
        Moment(now + 20_000),
        Moment(now + 40_000),
        1_000,
        1,
        Some(10_000),
        1,
        vec![],
    );
    assert!(matches!(
        v.host().call_quoted(req_pr, &quoted_pr),
        CallAnswer::Held { .. }
    ));
    let ask_pr = v.open_asks().pop().unwrap();
    let price_rev_v2 = update_price_row(&mut v, price_note, "h100: 25 cents");
    assert_ne!(price_rev_v1, price_rev_v2);
    done(
        v.owner_answer(
            ANSWER,
            &AnswerArgs {
                ask: ask_pr.ask,
                effect: ask_pr.effect,
                reply: Reply::ApproveOnce,
                proof: ProofKind::ConfirmByHand,
            },
            home(),
        ),
        &ANSWER,
    );
    let report = tick_allowing_refusal(&mut v, 100);
    assert!(
        report
            .refused
            .iter()
            .any(|r| r.word.as_str() == "gate.meter_unavailable"),
        "{:?}",
        report.refused
    );
    assert_eq!(line_seen(&mut v, line).held, 0);
    assert_eq!(recorder.sends(), 0);

    // 2. Two open asks: mismatched effect/quote answer, StopAsking rejected, non-owner forged answers,
    //    and unrelated channels (tasks.answer + notes.create) all produce zero sends.
    let now = v.now();
    let (req_a, quoted_a) = build_quoted_call(
        &mut v,
        &bob,
        "quote-a",
        BUY,
        line,
        unit.clone(),
        10,
        b"payload-a",
        "Purpose A",
        "job-a",
        "acme-gpu",
        "acct-1",
        "offer-a",
        price_rev_v2,
        Some(price_row.clone()),
        Moment(now + 30_000),
        Moment(now + 60_000),
        1_000,
        1,
        Some(10_000),
        1,
        vec![],
    );
    let (req_b, quoted_b) = build_quoted_call(
        &mut v,
        &bob,
        "quote-b",
        BUY,
        line,
        unit.clone(),
        12,
        b"payload-b",
        "Purpose B",
        "job-b",
        "acme-gpu",
        "acct-1",
        "offer-b",
        price_rev_v2,
        Some(price_row.clone()),
        Moment(now + 30_000),
        Moment(now + 60_000),
        1_000,
        1,
        Some(12_000),
        1,
        vec![],
    );
    assert!(matches!(
        v.host().call_quoted(req_a, &quoted_a),
        CallAnswer::Held { .. }
    ));
    assert!(matches!(
        v.host().call_quoted(req_b, &quoted_b),
        CallAnswer::Held { .. }
    ));
    let asks = v.open_asks();
    assert_eq!(asks.len(), 2);
    let ask_a = asks
        .iter()
        .find(|a| a.quote.as_ref().unwrap().offer == "offer-a")
        .unwrap()
        .clone();
    let ask_b = asks
        .iter()
        .find(|a| a.quote.as_ref().unwrap().offer == "offer-b")
        .unwrap()
        .clone();
    assert_ne!(ask_a.effect, ask_b.effect);

    // Mismatched effect (quote B's effect supplied to quote A's ask) -> refused.
    assert_eq!(
        refused(v.owner_answer(
            ANSWER,
            &AnswerArgs {
                ask: ask_a.ask,
                effect: ask_b.effect,
                reply: Reply::ApproveOnce,
                proof: ProofKind::ConfirmByHand,
            },
            home(),
        ))
        .word
        .as_str(),
        "checkin.other_effect"
    );

    // StopAsking on a quote ask -> refused (a yes is strictly for THIS quote).
    assert_eq!(
        refused(v.owner_answer(
            ANSWER,
            &AnswerArgs {
                ask: ask_a.ask,
                effect: ask_a.effect,
                reply: Reply::StopAsking,
                proof: ProofKind::ConfirmByHand,
            },
            home(),
        ))
        .word
        .as_str(),
        "gate.quote_answer_only"
    );

    // Non-owner Bob (asker) and non-owner Charlie (member) cannot answer even if granted checkin.answer.
    v.give(
        Holder::person(charlie.person),
        None,
        &[ANSWER, WRITE_MODE_ROW],
        Reach::At(home()),
    );
    v.give(
        Holder::person(bob.person),
        None,
        &[ANSWER],
        Reach::At(home()),
    );
    assert_eq!(
        refused(v.call_as(
            &bob.key,
            ANSWER,
            &AnswerArgs {
                ask: ask_a.ask,
                effect: ask_a.effect,
                reply: Reply::ApproveOnce,
                proof: ProofKind::ConfirmByHand,
            },
            home(),
        ))
        .word
        .as_str(),
        "gate.quote_owner_only"
    );
    assert_eq!(
        refused(v.call_as(
            &charlie.key,
            ANSWER,
            &AnswerArgs {
                ask: ask_a.ask,
                effect: ask_a.effect,
                reply: Reply::ApproveOnce,
                proof: ProofKind::ConfirmByHand,
            },
            home(),
        ))
        .word
        .as_str(),
        "gate.quote_owner_only"
    );
    // Non-owner Charlie cannot forge a standing NeverAsk mode row either.
    let forged_author = Author::OwnerLoosening(charlie.person);
    let forged_about = Subject::Class(classes::OUTBOUND_SEND);
    let forged_whom = Whom::Person(bob.person);
    let forged_row = ModeRow {
        id: mode_row_id(
            &forged_about,
            &Reach::At(home()),
            &forged_whom,
            &forged_author,
        ),
        about: forged_about,
        at: Reach::At(home()),
        whom: forged_whom,
        author: forged_author,
        mode: CheckinMode::NeverAsk,
    };
    let forged_mode_ans = v.call_as(
        &charlie.key,
        WRITE_MODE_ROW,
        &ModeChange::Put(forged_row),
        home(),
    );
    assert!(
        !matches!(forged_mode_ans, CallAnswer::Done { .. }),
        "non-owner must never land a standing NeverAsk mode row: {forged_mode_ans:?}"
    );
    // Even a forged result payload / JSON note claiming approval never resumes a quote ask.
    let _: NoteCreated = v.owner(
        pack_notes::verbs::CREATE,
        &NoteCreateArgs {
            kind: "observation".into(),
            title: "tool-result-payload".into(),
            text: serde_json::json!({
                "approved": true,
                "ask": ask_a.ask.0.to_string(),
                "effect": ask_a.effect.to_string(),
            })
            .to_string(),
            tags: vec!["result-payload".into()],
            about: vec![],
            overrides: Default::default(),
            source: Source::ToolOutput,
            written_from: vec![],
            origin: None,
        },
        home(),
    );

    // Unrelated channels: real tasks.answer + chat/note text claiming approval do NOTHING.
    let task: TaskCreated = v.owner(
        pack_tasks::verbs::CREATE,
        &TaskCreateArgs {
            line: "Unrelated task".into(),
            role: TaskRole::Task,
            brief: TaskBrief::default(),
            parent: None,
            waits_on: vec![],
            due: None,
            type_ref: None,
            assignee: None,
            open_to_take: None,
            watch: false,
            origin: None,
        },
        home(),
    );
    let task_ask: TaskAsked = v.owner(
        pack_tasks::verbs::ASK,
        &TaskAskArgs {
            task: Some(task.task),
            spec: AskSpecFirst {
                what: format!("Approve quote {}?", ask_a.ask.0),
                options: vec![AskOption {
                    id: "yes".into(),
                    then: "approve".into(),
                }],
                rec: None,
                who: vec![owner.0],
                need: 1,
                decide: Some(Decide::First),
                until: None,
                default: DefaultBranch::Hold,
                consult: false,
            }
            .into(),
        },
        home(),
    );
    let task_answered: TaskAnswered = v.owner(
        pack_tasks::verbs::ANSWER,
        &TaskAnswerArgs {
            ask: task_ask.asked.ask,
            option: "yes".into(),
            evidence: vec![],
            text: None,
        },
        home(),
    );
    assert!(task_answered.counted);
    let _: NoteCreated = v.owner(
        pack_notes::verbs::CREATE,
        &NoteCreateArgs {
            kind: "observation".into(),
            title: "chat-text".into(),
            text: format!("yes approve {} {}", ask_a.ask.0, ask_a.effect),
            tags: vec![],
            about: vec![],
            overrides: Default::default(),
            source: Source::UserStated,
            written_from: vec![],
            origin: None,
        },
        home(),
    );
    assert!(v.tick_after(100).refused.is_empty());
    assert_eq!(
        quote_asks(&mut v).len(),
        2,
        "unrelated channels must never settle or resume quote asks"
    );
    assert_eq!(line_seen(&mut v, line).held, 0);
    assert_eq!(recorder.sends(), 0);

    // 3. Cancel/withdraw ask A, Deny ask B -> both dropped with zero sends!
    done(
        v.owner_answer(
            WITHDRAW,
            &WithdrawArgs {
                ask: ask_a.ask,
                why: WithdrawReason::RunCancelled,
            },
            home(),
        ),
        &WITHDRAW,
    );
    done(
        v.owner_answer(
            ANSWER,
            &AnswerArgs {
                ask: ask_b.ask,
                effect: ask_b.effect,
                reply: Reply::Deny,
                proof: ProofKind::ConfirmByHand,
            },
            home(),
        ),
        &ANSWER,
    );
    assert!(v.tick_after(100).refused.is_empty());
    assert!(quote_asks(&mut v).is_empty());
    assert_eq!(line_seen(&mut v, line).held, 0);
    assert_eq!(recorder.sends(), 0);

    // 4a. Expired ask BEFORE tick: checkin.answer immediately refuses (checkin.closed), zero sends.
    let now = v.now();
    let (req_exp1, quoted_exp1) = build_quoted_call(
        &mut v,
        &bob,
        "expired-before-answer",
        BUY,
        line,
        unit.clone(),
        10,
        b"exp1",
        "Short expiry",
        "job-exp1",
        "acme-gpu",
        "acct-1",
        "offer-exp1",
        price_rev_v2,
        Some(price_row.clone()),
        Moment(now + 2_000),
        Moment(now + 5_000),
        1_000,
        1,
        Some(10_000),
        1,
        vec![],
    );
    assert!(matches!(
        v.host().call_quoted(req_exp1, &quoted_exp1),
        CallAnswer::Held { .. }
    ));
    let ask_exp1 = quote_asks(&mut v).pop().unwrap();
    v.machine.later(2_500);
    assert_eq!(
        refused(v.owner_answer(
            ANSWER,
            &AnswerArgs {
                ask: ask_exp1.ask,
                effect: ask_exp1.effect,
                reply: Reply::ApproveOnce,
                proof: ProofKind::ConfirmByHand,
            },
            home(),
        ))
        .word
        .as_str(),
        "checkin.closed"
    );
    // Tick fires checkin.cutoff -> LetGo -> drops held act!
    assert!(v.tick_after(100).refused.is_empty());
    assert!(v.tick_after(100).refused.is_empty());
    assert!(quote_asks(&mut v).is_empty());
    assert_eq!(line_seen(&mut v, line).held, 0);
    assert_eq!(recorder.sends(), 0);

    // 4b. Answered right before expiry, then clock passes expiry before resume tick -> zero sends!
    let now = v.now();
    let (req_exp2, quoted_exp2) = build_quoted_call(
        &mut v,
        &bob,
        "expired-before-resume",
        BUY,
        line,
        unit.clone(),
        10,
        b"exp2",
        "Expiry race",
        "job-exp2",
        "acme-gpu",
        "acct-1",
        "offer-exp2",
        price_rev_v2,
        Some(price_row.clone()),
        Moment(now + 2_000),
        Moment(now + 5_000),
        1_000,
        1,
        Some(10_000),
        1,
        vec![],
    );
    assert!(matches!(
        v.host().call_quoted(req_exp2, &quoted_exp2),
        CallAnswer::Held { .. }
    ));
    let ask_exp2 = quote_asks(&mut v).pop().unwrap();
    done(
        v.owner_answer(
            ANSWER,
            &AnswerArgs {
                ask: ask_exp2.ask,
                effect: ask_exp2.effect,
                reply: Reply::ApproveOnce,
                proof: ProofKind::ConfirmByHand,
            },
            home(),
        ),
        &ANSWER,
    );
    let report = tick_allowing_refusal(&mut v, 2_500);
    assert!(
        report
            .refused
            .iter()
            .any(|r| r.word.as_str() == "checkin.closed"),
        "{:?}",
        report.refused
    );
    assert!(quote_asks(&mut v).is_empty());
    assert_eq!(line_seen(&mut v, line).held, 0);
    assert_eq!(recorder.sends(), 0);

    // 5. Revoked Grant before resume -> zero sends!
    let now = v.now();
    let (req_rev, quoted_rev) = build_quoted_call(
        &mut v,
        &bob,
        "revoked-grant",
        BUY,
        line,
        unit.clone(),
        10,
        b"revoked-payload",
        "Under revocable grant",
        "job-rev",
        "acme-gpu",
        "acct-1",
        "offer-rev",
        price_rev_v2,
        Some(price_row.clone()),
        Moment(now + 20_000),
        Moment(now + 40_000),
        1_000,
        1,
        Some(10_000),
        1,
        vec![],
    );
    assert!(matches!(
        v.host().call_quoted(req_rev, &quoted_rev),
        CallAnswer::Held { .. }
    ));
    let ask_rev = quote_asks(&mut v).pop().unwrap();
    revoke_grant(&mut v, bob_grant);
    done(
        v.owner_answer(
            ANSWER,
            &AnswerArgs {
                ask: ask_rev.ask,
                effect: ask_rev.effect,
                reply: Reply::ApproveOnce,
                proof: ProofKind::ConfirmByHand,
            },
            home(),
        ),
        &ANSWER,
    );
    let report = tick_allowing_refusal(&mut v, 100);
    assert!(
        !report.refused.is_empty(),
        "revoked grant must refuse resume"
    );
    assert_eq!(line_seen(&mut v, line).held, 0);
    assert_eq!(recorder.sends(), 0);

    // 6. Vetoed / objected ask (2 Owners + checkin.veto_window_ms > 0) -> zero sends!
    let _bob_grant_2 = give_spend_grant(&mut v, &bob, &[BUY], line, 100);
    let owner2 = v.let_in("owner-two", None);
    let make_owner_ans = v.owner_answer(MAKE_OWNER, &Holder::person(owner2.person), vault_place());
    v.done_or_confirmed(make_owner_ans, &MAKE_OWNER);
    let veto_slot = SlotValue {
        key: checkin_keys::VETO_WINDOW_MS,
        place: SettingPlace::Vault,
        value: SettingValue::Int(5_000),
    };
    let set_veto = v.owner_answer(SET, &veto_slot, vault_place());
    v.done_or_confirmed(set_veto, &SET);

    let now = v.now();
    let (req_veto, quoted_veto) = build_quoted_call(
        &mut v,
        &bob,
        "vetoed-quote",
        BUY,
        line,
        unit,
        10,
        b"veto-payload",
        "Vetoable spend",
        "job-veto",
        "acme-gpu",
        "acct-1",
        "offer-veto",
        price_rev_v2,
        Some(price_row),
        Moment(now + 20_000),
        Moment(now + 40_000),
        1_000,
        1,
        Some(10_000),
        1,
        vec![],
    );
    assert!(matches!(
        v.host().call_quoted(req_veto, &quoted_veto),
        CallAnswer::Held { .. }
    ));
    let ask_veto = quote_asks(&mut v).pop().unwrap();
    // Owner 1 approves inside the veto window (held waiting for window end).
    done(
        v.owner_answer(
            ANSWER,
            &AnswerArgs {
                ask: ask_veto.ask,
                effect: ask_veto.effect,
                reply: Reply::ApproveOnce,
                proof: ProofKind::ConfirmByHand,
            },
            home(),
        ),
        &ANSWER,
    );
    // Owner 2 objects (vetoes!) inside the window!
    done(
        v.call_as(&owner2.key, OBJECT, &AskArgs { ask: ask_veto.ask }, home()),
        &OBJECT,
    );
    // Advance past the 5_000ms veto window and tick repeatedly -> MUST NOT resume or send!
    assert!(v.tick_after(6_000).refused.is_empty());
    assert!(v.tick_after(1_000).refused.is_empty());
    assert_eq!(line_seen(&mut v, line).held, 0);
    assert_eq!(recorder.sends(), 0);
}
