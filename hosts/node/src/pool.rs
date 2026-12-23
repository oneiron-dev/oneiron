//! Carries the GPU pool on the machine the vault registered for it. Each pass takes up the round the Schedule
//! called, reads the provider, and makes at most one ask: the first the pack would make now that the signed limits
//! cover. The pack decides what may be asked and keeps what came of it ([`pack_gpu_jobs::fleet::pool`]); this module
//! holds the units, asks, looks up and settles.
//!
//! The order is what makes a crash safe: the account's gate is claimed, the issuer holds the units, the ask is
//! started under that hold, and then the provider is asked. A claim whose start was never applied was never sent. One
//! that was started is looked up by its exact key and never asked again.

pub mod booking;

use crate::outside::pool::{Answer, Ask, Provider};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_gate::effect::{LookUp, OutsidePort, SendOutcome};
use core_gate::meter::{End, Mode, Quote, Reconciliation, Restriction, Scope as MeterScope, Stage};
use core_gate::types::{CallAnswer, CallId, CallReq, Clock, ReceiptId, Times};
use core_gate::{Gate, commit};
use core_line::{HeldFor, HoldRequest, HoldStage, IssuerRequest, LineId, LineRow, UnitClass};
use core_machine::MachineId;
use core_pack_api::ActInput;
use core_pack_api::decls::grant::Holder;
use core_rows::scope::{Moment, Place};
use core_rows::store::{RowKey, View};
use core_vault::log::log_place;
use pack_budget_presets::{kinds::TABLE_LIMITS, limits_snapshot, policy};
use pack_gpu_jobs::fleet::admission::Generation;
use pack_gpu_jobs::fleet::pool::{self, Answered, Choice, Intent};
use pack_gpu_jobs::fleet::snapshot::Stamp;
use serde::{Serialize, de::DeserializeOwned};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};

/// The name the carrier stands under among the ports of an opening. No operation is declared for it.
pub const PORT: Name = Name::new("gpu.pool.carrier_port");

const PURPOSE_EVIDENCE: Purpose = Purpose::new("host.pool.evidence");
const NOT_COVERED: Name = Name::new("host.pool_not_covered");

/// Lets this host carry the pool as `generation` of its machine. The vault decides whether it does: only the
/// machine, and the generation, that a round is bound to takes the round up.
pub fn install(opening: &mut crate::Opening, generation: Generation, provider: Arc<dyn Provider>) {
    install_carrier(opening, generation, provider, None);
}

/// The same for a host that also runs the jobs booked on the pool's cards, through the worker of its desk.
pub fn install_with_desk(
    opening: &mut crate::Opening,
    generation: Generation,
    provider: Arc<dyn Provider>,
    desk: booking::Desk,
) {
    install_carrier(opening, generation, provider, Some(desk));
}

fn install_carrier(
    opening: &mut crate::Opening,
    generation: Generation,
    provider: Arc<dyn Provider>,
    desk: Option<booking::Desk>,
) {
    let carrier = Carrier {
        generation,
        provider,
        desk,
        clock: opening.clock.clone(),
        rested_at: Mutex::new(None),
    };
    opening.ports.outside.insert(PORT, Arc::new(carrier));
}

struct Carrier {
    generation: Generation,
    provider: Arc<dyn Provider>,
    /// None: this host starts no job.
    desk: Option<booking::Desk>,
    clock: Arc<dyn Clock + Send + Sync>,
    /// Where the store stood after the last pass. All that calls a pass is written there.
    rested_at: Mutex<Option<u64>>,
}

impl OutsidePort for Carrier {
    fn send(&self, _act: Id, _request: &[u8]) -> SendOutcome {
        SendOutcome::Failed {
            why: "the pool's carrier takes no request".into(),
        }
    }

    fn look_up(&self, _act: Id, _request: &[u8]) -> LookUp {
        LookUp::CannotTell
    }

    /// The Gate gives a turn in its tick only to a port that says so.
    fn observes_vault(&self) -> bool {
        true
    }

    fn reconcile_tick(&self, gate: &mut Gate) {
        let mut rested_at = self
            .rested_at
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if *rested_at == Some(gate.seq()) {
            return;
        }
        let first = rested_at.is_none();
        self.pass(gate, first);
        *rested_at = Some(gate.seq());
    }
}

/// The rows of `table` that read in their form.
fn rows<T: Serialize + DeserializeOwned>(view: &dyn View, table: &Name) -> Vec<T> {
    let rows = view.scan(table, &[]).into_iter();
    rows.filter_map(|(_, row)| row.read_in_form().ok())
        .collect()
}

fn row<T: Serialize + DeserializeOwned>(view: &dyn View, key: &RowKey) -> Option<T> {
    view.get(key)?.read_in_form().ok()
}

fn start_call(intent: Id) -> CallId {
    CallId::of(&[b"host.pool.start", intent.as_bytes()])
}

fn not_covered(why: &str) -> Refusal {
    Refusal::new(NOT_COVERED, why)
}

impl Carrier {
    fn pass(&self, gate: &mut Gate, first: bool) {
        let now = self.clock.now();
        let view = gate.store_snapshot();
        let round: pool::Round = row(&view, &pool::round_key()).unwrap_or_default();
        let waits = row::<pool::Due>(&view, &pool::due_key()).filter(|due| due.round > round.taken);
        let me = (gate.machine(), self.generation);
        let reported = round
            .reported
            .filter(|stamp| (stamp.machine, Generation::of(stamp)) == me);
        let due = match waits {
            Some(due) if (due.machine, due.generation) == me => Some(due.round),
            None if reported.is_some() => None,
            // Another machine, or this one as it was enrolled before, carries the pool.
            _ => return,
        };
        self.look_at_jobs(gate, now);
        let view = gate.store_snapshot();
        // A direct want is taken up at once and then at each round, not at every tick a gate stays closed.
        let new_want = |want: &pool::Want| {
            let is_new = reported.as_ref().is_none_or(|stamp| want.at >= stamp.at);
            is_new && !want.ask.kept && !want.dropped
        };
        let wanted = rows::<pool::Want>(&view, &pool::WANT).iter().any(new_want);
        if first || due.is_some() {
            for at in rows::<pool::Gate>(&view, &pool::ACCOUNT) {
                if let Some(intent) = at.pending {
                    self.resolve(gate, &intent, now);
                }
            }
        }
        if due.is_some() || wanted {
            let seq = reported.map_or(1, |stamp| stamp.seq + 1);
            let choices = self.report(gate, due, seq, now);
            self.settle_what_ended(gate, now);
            self.ask_one(gate, choices, now);
        }
        self.settle_what_ended(gate, now);
        self.see_to_jobs(gate, now);
    }

    /// Calls the vault as this machine, at the place of the pool's own rows; the output of an act that was applied.
    fn call<T: Serialize>(
        &self,
        gate: &mut Gate,
        verb: Name,
        args: &T,
        now: Times,
    ) -> Option<Vec<u8>> {
        self.call_at(gate, verb, args, None, log_place(), now)
    }

    /// The same at a place of the vault, and for a booker when the act is theirs.
    fn call_at<T: Serialize>(
        &self,
        gate: &mut Gate,
        verb: Name,
        args: &T,
        for_whom: Option<Holder>,
        place: Place,
        now: Times,
    ) -> Option<Vec<u8>> {
        let args = postcard::to_allocvec(args).ok()?;
        // Each call is a new one: a word that was refused may be said again on a later pass.
        let seq = gate.seq().to_be_bytes();
        let at = now.recording.0.to_be_bytes();
        let call = CallId::of(&[
            b"host.pool.call",
            verb.as_str().as_bytes(),
            &seq,
            &at,
            &args,
        ]);
        let req = request(gate, call, verb, args, for_whom, place, now)?;
        match gate.call(req, now) {
            CallAnswer::Done { output, .. } => Some(output),
            _ => None,
        }
    }

    /// Learns what became of an intent that stands without an answer. The issuer's own record tells whether it was
    /// ever started: if it was, only the provider knows the rest.
    fn resolve(&self, gate: &mut Gate, intent: &Intent, now: Times) {
        if intent.machine == gate.machine() {
            let Ok(standing) = gate.read_metered(intent.id, now) else {
                return;
            };
            let unsent = match standing {
                None => true,
                Some(left) if left.stage == Stage::Held => {
                    let end = End::NotSent {
                        evidence: evidence(intent.id, b"not sent"),
                    };
                    // A hold that does not go back now is tried again in the next round.
                    if gate
                        .finish_metered(&left.admission.lease, &end, now)
                        .is_err()
                    {
                        return;
                    }
                    true
                }
                Some(left) => left.stage == Stage::Returned,
            };
            if unsent {
                self.tell(gate, intent, now.recording, Answered::NotSent, now);
                return;
            }
        }
        let account = &intent.choice.account;
        let answer = self.provider.look_up(account, intent.id, now.recording);
        self.hear(gate, intent, answer, now);
    }

    fn hear(&self, gate: &mut Gate, intent: &Intent, answer: Answer, now: Times) {
        let (at, answered) = match answer {
            Answer::Assigned { runtime, at } => (at, Answered::Assigned { runtime }),
            Answer::Refused { status, why, at } => (at, Answered::Refused { status, why }),
            Answer::NotTaken => (now.recording, Answered::NotTaken),
            Answer::Unknown => return,
        };
        self.tell(gate, intent, at, answered, now);
    }

    fn tell(&self, gate: &mut Gate, intent: &Intent, at: Moment, answered: Answered, now: Times) {
        let told = pool::Told {
            generation: self.generation,
            intent: intent.id,
            // The far clock is not ours: its word lies between the ask and now.
            at: at.clamp(intent.at, now.recording.max(intent.at)),
            answered,
        };
        self.call(gate, pool::TOLD, &told, now);
    }

    /// Reads every permitted account and reports it. It answers the asks the pool would make now.
    fn report(&self, gate: &mut Gate, round: Option<u64>, seq: u64, now: Times) -> Vec<Choice> {
        let ask = pool::PoolAsk { history: 0 };
        let shown = self
            .call(gate, pool::READ, &ask, now)
            .and_then(|out| postcard::from_bytes::<pool::Pool>(&out).ok());
        let accounts = shown.map(|shown| shown.accounts).unwrap_or_default();
        let read = |seen: &pool::AccountSeen| self.provider.read(&seen.account, now.recording);
        let report = pool::Report {
            stamp: Stamp {
                machine: gate.machine(),
                membership: self.generation.membership,
                boot: self.generation.boot,
                seq,
                at: now.recording,
            },
            round,
            readings: accounts.iter().filter_map(read).collect(),
        };
        self.call(gate, pool::REPORT, &report, now)
            .and_then(|out| postcard::from_bytes(&out).ok())
            .unwrap_or_default()
    }

    /// Makes the first of the choices that the signed limits cover on one of its lines.
    fn ask_one(&self, gate: &mut Gate, choices: Vec<Choice>, now: Times) {
        let covered = choices.into_iter().find_map(|choice| {
            let covers = |line: &&Id| cover(gate, &choice, LineId(**line), now).is_ok();
            let line = choice.lines.iter().find(covers).copied()?;
            Some((choice, line))
        });
        let Some((choice, line)) = covered else {
            return;
        };
        let claim = pool::Claim {
            generation: self.generation,
            line,
            choice,
        };
        let claimed = self
            .call(gate, pool::CLAIM, &claim, now)
            .and_then(|out| postcard::from_bytes::<Intent>(&out).ok());
        let Some(intent) = claimed else {
            return;
        };
        if self.start(gate, &intent, now).is_err() {
            // Nothing was sent: the hold goes back and the gate learns it at once.
            self.resolve(gate, &intent, now);
            return;
        }
        let ask = Ask {
            key: intent.id,
            account: intent.choice.account.clone(),
            kind: intent.choice.kind.clone(),
            until: Moment(intent.at.0.saturating_add(intent.choice.run_ms)),
        };
        let answer = self.provider.ask(&ask, now.recording);
        self.hear(gate, &intent, answer, now);
    }

    /// Holds the units of the claim and starts it under that hold, for its booker and at their place.
    fn start(&self, gate: &mut Gate, intent: &Intent, now: Times) -> Result<(), Refusal> {
        let choice = &intent.choice;
        let start = pool::Start {
            generation: self.generation,
            account: choice.account.clone(),
            intent: intent.id,
        };
        let args = postcard::to_allocvec(&start).map_err(|_| not_covered("no form"))?;
        let booker = Some(Holder::person(choice.booker));
        let call = start_call(intent.id);
        let req = request(gate, call, pool::START, args, booker, choice.place, now)
            .ok_or_else(|| not_covered("this machine holds no key"))?;
        let quote = cover(gate, choice, LineId(intent.line), now)?.quote(gate, intent);
        let admission = gate.reserve_metered(&req, &quote, now)?;
        if let CallAnswer::Refused { refusal, .. } = gate.call_metered(req, &quote, &admission, now)
        {
            return Err(refusal);
        }
        // An act that waits for a yes was not applied either: the issuer's record is what counts.
        match gate.read_metered(intent.id, now)? {
            Some(reading) if reading.stage == Stage::Accepted => Ok(()),
            _ => Err(not_covered("the start was not applied")),
        }
    }

    /// Closes the hold of every intent that is over: an assignment by the time it held its runtime, a refusal at
    /// nothing. The provider's balance is never the measure.
    fn settle_what_ended(&self, gate: &mut Gate, now: Times) {
        let view = gate.store_snapshot();
        for id in rows::<pool::Gate>(&view, &pool::ACCOUNT)
            .into_iter()
            .flat_map(|at| at.owed)
        {
            let assigned: Option<pool::Assignment> =
                row(&view, &RowKey::by_id(pool::ASSIGNMENT, id));
            let refused: Option<pool::Refused> = row(&view, &RowKey::by_id(pool::REFUSAL, id));
            let (intent, start, empty) = match (assigned, refused) {
                (Some(one), _) => match one.ended {
                    Some(end) => (one.intent, one.at, end.at),
                    None => continue,
                },
                (None, Some(no)) => (no.intent, no.at, no.at),
                (None, None) => continue,
            };
            let Some(charged) = settle(gate, &intent, start, empty, now) else {
                continue;
            };
            let settled = pool::Settled {
                generation: self.generation,
                intent: id,
                charged,
            };
            self.call(gate, pool::SETTLED, &settled, now);
        }
    }
}

fn request(
    gate: &Gate,
    call: CallId,
    verb: Name,
    args: Vec<u8>,
    for_whom: Option<Holder>,
    place: Place,
    now: Times,
) -> Option<CallReq> {
    let input = ActInput {
        args,
        ..ActInput::default()
    };
    Some(CallReq {
        call,
        verb,
        input: input.encode(),
        presented: gate.present_machine_key(call, now)?,
        for_whom,
        place,
    })
}

fn evidence(key: Id, what: &[u8]) -> Id {
    Id::of(PURPOSE_EVIDENCE, &[key.as_bytes(), what])
}

/// The units the issuer charged for the intent, once its hold is closed.
fn settle(
    gate: &mut Gate,
    intent: &Intent,
    start: Moment,
    empty: Moment,
    now: Times,
) -> Option<u64> {
    let standing = gate.read_metered(intent.id, now).ok()??;
    if standing.stage == Stage::Accepted {
        let lease = &standing.admission.lease;
        let choice = &intent.choice;
        let ran = empty.0.saturating_sub(start.0);
        let reported = ran.div_ceil(choice.quantum_ms).saturating_mul(choice.units);
        if reported > choice.amount {
            let evidence = evidence(intent.id, b"over the hold");
            let excess = Reconciliation::Excess { evidence, reported };
            gate.reconcile_metered(lease, &excess, now).ok()?;
        } else {
            let end = End::Measured {
                evidence: evidence(intent.id, b"measured"),
                start,
                empty,
            };
            gate.finish_metered(lease, &end, now).ok()?;
        }
    }
    let closed = gate.read_metered(intent.id, now).ok()??;
    (closed.stage == Stage::Settled).then_some(closed.hold.charged)
}

/// A line that may pay for a choice now, and the limits it stands under.
struct Cover {
    line: LineRow,
    restrictions: Vec<Restriction>,
}

impl Cover {
    fn quote(self, gate: &Gate, intent: &Intent) -> Quote {
        let machine = MachineId(gate.machine());
        let choice = &intent.choice;
        Quote {
            request: IssuerRequest {
                issuer: machine,
                generation: self.line.generation,
                hold: HoldRequest {
                    line: self.line.line,
                    amount: choice.amount,
                    unit: self.line.unit,
                    held_for: HeldFor::Act(start_call(intent.id).0),
                },
            },
            effect: intent.id,
            client: machine,
            person: choice.booker,
            provider: choice.account.provider.clone(),
            account: choice.account.name.clone(),
            parents: Vec::new(),
            mode: Mode::Measured,
            quantum_ms: choice.quantum_ms,
            units: choice.units,
            restrictions: self.restrictions,
        }
    }
}

/// Whether the signed limits in force cover the choice on this line: for this payer, account, booker and place, no
/// pause stands, one authority lasts the whole run, and the units fit every cap and window.
fn cover(gate: &Gate, choice: &Choice, line: LineId, now: Times) -> Result<Cover, Refusal> {
    let view = gate.store_snapshot();
    let machine = MachineId(gate.machine());
    let line = core_line::read_line(&view, &line)
        .filter(|line| line.issuer == machine && line.unit.name == choice.unit)
        .ok_or_else(|| {
            not_covered("the line is not this machine's, or not of the account's unit")
        })?;
    let class = match line.unit.class {
        UnitClass::Cash => return Err(not_covered("a pool never spends cash")),
        UnitClass::Credit => policy::Class::Credit,
        UnitClass::ComputeSeconds => policy::Class::ComputeSeconds,
    };
    let scope = policy::Scope {
        line: policy::LineKey {
            provider: choice.account.provider.clone(),
            payer: line.payer,
            class,
            unit: line.unit.name.clone(),
        },
        place: choice.place,
        account: Some(choice.account.name.clone()),
        person: Some(choice.booker),
        tree: None,
        project: None,
        purpose: None,
    };
    let query = policy::Query {
        scope: scope.clone(),
        ancestors: Vec::new(),
        at: now.authority,
        line_cap: None,
        duration_ms: choice.run_ms,
        price: policy::Tariff {
            quantum_ms: choice.quantum_ms,
            units: choice.units,
        },
        usage: usage(&view, &line, &scope),
    };
    let shown = policy::show(&limits_snapshot(&view)?, &query)
        .map_err(|_| not_covered("the signed limits do not read"))?;
    let over = now.authority.0.saturating_add(choice.run_ms);
    let limits = || shown.effective.iter().flat_map(|e| &e.change.limits);
    let authority = |l: &policy::Limit| l.kind == policy::Kind::Authority && l.until.0 >= over;
    if !limits().any(authority) || limits().any(|l| l.kind == policy::Kind::Pause) {
        return Err(not_covered("no authority lasts the run, or a pause stands"));
    }
    if !shown.allowed || shown.quote != choice.amount {
        return Err(not_covered("the signed limits leave no room for the ask"));
    }
    let restrictions = restrictions(&view, &shown, now.authority)?;
    Ok(Cover { line, restrictions })
}

/// Every limit that bounds the ask, pinned to the row it stands in: one that changes before the hold is written
/// refuses the hold.
fn restrictions(
    view: &dyn View,
    shown: &policy::Shown,
    at: Moment,
) -> Result<Vec<Restriction>, Refusal> {
    let mut signed = BTreeMap::new();
    for (key, row) in view.scan(&TABLE_LIMITS, &[]) {
        if let Ok(entry) = row.read_in_form::<policy::Entry>() {
            signed.insert(
                entry.signed.act,
                (RowKey::new(TABLE_LIMITS, key), row.version()),
            );
        }
    }
    let mut out = Vec::new();
    for entry in &shown.effective {
        let (row, version) = signed
            .get(&entry.signed.act)
            .ok_or_else(|| not_covered("a signed limit has no row"))?;
        let bounds =
            |l: &&policy::Limit| matches!(l.kind, policy::Kind::Authority | policy::Kind::Ceiling);
        for limit in entry.change.limits.iter().filter(bounds) {
            // Of a limit that names an account and a person, the wider count is taken.
            let scope = match (&limit.scope.account, limit.scope.person) {
                (Some(_), _) => MeterScope::Account,
                (None, Some(person)) => MeterScope::Person(person),
                (None, None) => MeterScope::Provider,
            };
            let running = limit
                .windows
                .iter()
                .filter(|w| (w.from..w.until).contains(&at));
            out.push(Restriction {
                scope,
                row: row.clone(),
                version: *version,
                cap: running.map(|w| w.cap).fold(limit.cap, u64::min),
            });
        }
    }
    Ok(out)
}

/// Every hold of the line, as the limits count it. A hold the pool cannot name the account of counts at the one
/// that is asked.
fn usage(view: &dyn View, line: &LineRow, asked: &policy::Scope) -> Vec<policy::Use> {
    let mut intents: Vec<Intent> = Vec::new();
    intents.extend(
        rows::<pool::Gate>(view, &pool::ACCOUNT)
            .into_iter()
            .filter_map(|at| at.pending),
    );
    intents.extend(
        rows::<pool::Assignment>(view, &pool::ASSIGNMENT)
            .into_iter()
            .map(|a| a.intent),
    );
    intents.extend(
        rows::<pool::Refused>(view, &pool::REFUSAL)
            .into_iter()
            .map(|r| r.intent),
    );
    let known: BTreeMap<Id, Intent> = intents
        .into_iter()
        .map(|intent| (start_call(intent.id).0, intent))
        .collect();
    let mut out = Vec::new();
    for (_, row) in view.scan(&core_line::TABLE_HOLD, &[]) {
        let Some(hold) = core_line::hold_row_of(&row).filter(|hold| hold.line == line.line) else {
            continue;
        };
        let (held, spent) = match hold.stage {
            HoldStage::GivenBack | HoldStage::WrittenOff => continue,
            HoldStage::Spent => (0, hold.charged),
            HoldStage::NoHold | HoldStage::Held | HoldStage::HeldOutcomeUnknown => (hold.amount, 0),
        };
        let receipt = commit::read_receipt(view, &ReceiptId(row.stamp.basis));
        let mut scope = asked.clone();
        scope.place = receipt.as_ref().map_or(asked.place, |r| r.place);
        scope.person = receipt
            .and_then(|r| r.for_whom.person_id())
            .or(asked.person);
        // A hold counts in the window it was taken in, not in the one it was settled in.
        let mut at = row.stamp.when;
        if let Some(intent) = known.get(&hold.held_for.id()) {
            scope.line.provider = intent.choice.account.provider.clone();
            scope.account = Some(intent.choice.account.name.clone());
            at = intent.at;
        }
        out.push(policy::Use {
            key: hold.hold.0,
            scope,
            ancestors: Vec::new(),
            at,
            held,
            spent,
            occupied: held > 0,
        });
    }
    out
}
