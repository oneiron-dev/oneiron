//! One gate for every ask at a pooled account, and a dated picture of what its provider holds for us.
//!
//! A provider is a port that is asked and that records. It is no machine of the vault: it makes no
//! offer, takes no order and is no member. One machine carries the pool, the one the Setting
//! [`CARRIER`] registers, and only in the generation it is enrolled under now. It reads the
//! provider, makes each ask and tells what came of it.
//!
//! Every ask at an account, a person's own or the watch's, goes through the one [`Gate`] row of that
//! account. The row holds at most one intent whose outcome is open, and nothing more is asked there
//! until that outcome is known. [`CLAIM`] writes the intent, and takes only a [`Choice`] that the pool,
//! read again in the same act, would still make. [`START`] is the act the issuer holds the units for,
//! judged at the booker's own place. Only after it does the provider hear of the ask.
//!
//! The units of an account come in grants. A grant has one row a period and no sum is ever made of
//! two: a reading of a period that is over, or one that is stale, is shown with its age and starts
//! nothing.
//!
//! Each row has one writer: a person their want, the Schedule on the home machine the round that is
//! due, and the carrier every other row. So no two machines ever write over each other here.

mod book;
mod seen;
#[cfg(test)]
mod tests;

pub(super) use book::{all, has_a_price, permitted};
pub use seen::{AccountSeen, Booked, Grant, KindSeen, Pool, RuntimeSeen, WantSeen};

use super::super::body::{Call, answer, encode, refuse};
use super::admission::Generation;
use super::snapshot::Stamp;
use super::{OLD_SAMPLE, decode, enrolled_key, read_enrolled, stored};
use crate::forms::names;
use crate::{effects, words};
use book::Book;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::hex;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::schedule::{JobDecl, Trigger, When};
use core_pack_api::decls::setting::{ChangeHook, CompareRule, KeyDecl, Value};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Batch, Expected, KindDecl, RowKey, Shape};
use core_pack_api::{Answer, Declaration, Undo, VerbDecl};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// What every name of the pool is under.
pub const POOL: Name = Name::new("gpu.pool");

pub const READ: Name = Name::new("gpu.pool.read");
/// A person's own want of a runtime: one ask, or one kept filled by the watch.
pub const ASK: Name = Name::new("gpu.pool.ask");
pub const DROP: Name = Name::new("gpu.pool.drop");
/// The watch's job. A firing calls one round and asks nobody: the carrier takes the round up.
pub const WATCH: Name = Name::new("gpu.pool.watch");
pub const REPORT: Name = Name::new("gpu.pool.report");
/// Takes the gate of an account for one ask.
pub const CLAIM: Name = Name::new("gpu.pool.claim");
/// The last word before the ask leaves, said for its booker under units that are held.
pub const START: Name = Name::new("gpu.pool.start");
pub const TOLD: Name = Name::new("gpu.pool.told");
pub const SETTLED: Name = Name::new("gpu.pool.settled");

pub const ACCOUNT: Name = Name::new("gpu.pool.account");
pub const OBSERVATION: Name = Name::new("gpu.pool.observation");
pub const ASSIGNMENT: Name = Name::new("gpu.pool.assignment");
pub const REFUSAL: Name = Name::new("gpu.pool.refusal");
pub const WANT: Name = Name::new("gpu.pool.want");
/// The last ask started for a want, beside the want.
pub const STARTED: Name = Name::new("gpu.pool.started");
pub const DUE: Name = Name::new("gpu.pool.due");
pub const ROUND: Name = Name::new("gpu.pool.round");

/// The allowlist names no account for it, or no rate says what it costs there.
pub const NOT_PERMITTED: Name = Name::new("gpu.pool.not_permitted");
/// The pool would not make this ask now.
pub const NOT_OPEN: Name = Name::new("gpu.pool.not_open");
pub const NOT_THE_CARRIER: Name = Name::new("gpu.pool.not_the_carrier");
pub const NOT_THE_BOOKER: Name = Name::new("gpu.pool.not_the_booker");
pub const NO_SUCH_WANT: Name = Name::new("gpu.pool.no_such_want");
/// The round is not the one the Schedule called, or it was taken up before.
pub const NO_SUCH_ROUND: Name = Name::new("gpu.pool.no_such_round");
/// No intent of this key waits for this word.
pub const NO_SUCH_INTENT: Name = Name::new("gpu.pool.no_such_intent");
/// The provider named a runtime that already stands under another intent.
pub const RUNTIME_TAKEN: Name = Name::new("gpu.pool.runtime_taken");

/// RISKY. `<provider>/<account>` to the lines (hex ids) that may pay there. Empty: nothing is asked.
pub const ACCOUNTS: Name = Name::new("gpu.pool.accounts");
/// RISKY. The one machine (hex id) that carries the pool. Empty: no machine does.
pub const CARRIER: Name = Name::new("gpu.pool.carrier");
/// RISKY. `<provider>/<kind>` to the units one quantum of it costs. A kind with no rate is not asked.
pub const RATES: Name = Name::new("gpu.pool.rates");
/// RISKY. The stretch of time one rate pays for.
pub const QUANTUM_MS: Name = Name::new("gpu.pool.quantum_ms");
/// RISKY. The least time between two asks at one account, whoever makes them.
pub const ASK_GAP_MS: Name = Name::new("gpu.pool.ask_gap_ms");
/// RISKY. The least time between two early rounds, at any accounts.
pub const EARLY_GAP_MS: Name = Name::new("gpu.pool.early_gap_ms");
/// RISKY. The watch passes an account that refused this many rounds in a row.
pub const REFUSED_ROUNDS: Name = Name::new("gpu.pool.refused_rounds");
/// RISKY. The longest an account that said 412 while it held a runtime is taken as full.
pub const FULL_MS: Name = Name::new("gpu.pool.full_ms");
/// RISKY. A reading older than this starts nothing.
pub const READING_STALE_MS: Name = Name::new("gpu.pool.stale_after_ms");
/// The accounts in the order the watch refills them; one that is not named comes after, by name.
pub const REFILL_ORDER: Name = Name::new("gpu.pool.refill_order");
pub const WATCH_EVERY: Name = Name::new("gpu.pool.watch_every");

/// The risky keys, in the order they are declared.
pub const RISKY: [Name; 9] = [
    ACCOUNTS,
    CARRIER,
    RATES,
    QUANTUM_MS,
    ASK_GAP_MS,
    EARLY_GAP_MS,
    REFUSED_ROUNDS,
    FULL_MS,
    READING_STALE_MS,
];

pub mod defaults {
    pub const QUANTUM_MS: i64 = 60_000;
    pub const ASK_GAP_MS: i64 = 600_000;
    pub const EARLY_GAP_MS: i64 = 600_000;
    pub const REFUSED_ROUNDS: i64 = 3;
    pub const FULL_MS: i64 = 6 * 3_600_000;
    pub const READING_STALE_MS: i64 = 120_000;
    pub const WATCH_EVERY_MS: u64 = 60_000;
}

/// The status a provider answers when the account holds as many runtimes as it may.
pub const TOO_MANY_HELD: u16 = 412;

const READ_FORM: Name = Name::new("gpu.form.pool_read");
const POOL_FORM: Name = Name::new("gpu.form.pool");
const ASK_FORM: Name = Name::new("gpu.form.pool_ask");
const WANT_REF_FORM: Name = Name::new("gpu.form.pool_want_ref");
const REPORT_FORM: Name = Name::new("gpu.form.pool_report");
const CHOICES_FORM: Name = Name::new("gpu.form.pool_choices");
const CLAIM_FORM: Name = Name::new("gpu.form.pool_claim");
const INTENT_FORM: Name = Name::new("gpu.form.pool_intent");
const START_FORM: Name = Name::new("gpu.form.pool_start");
const TOLD_FORM: Name = Name::new("gpu.form.pool_told");
const SETTLED_FORM: Name = Name::new("gpu.form.pool_settled");

/// One account of one provider, written `<provider>/<account>`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Account {
    pub provider: String,
    pub name: String,
}

impl Account {
    pub fn parse(text: &str) -> Option<Account> {
        let (provider, name) = text.split_once('/')?;
        let plain = |s: &str| {
            !s.is_empty() && s.trim() == s && !s.chars().any(|letter| letter.is_control())
        };
        (plain(provider) && plain(name)).then(|| Account {
            provider: provider.into(),
            name: name.into(),
        })
    }

    pub fn text(&self) -> String {
        format!("{}/{}", self.provider, self.name)
    }
}

/// One grant of an account, from one reset to the next.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Period {
    pub from: Moment,
    pub until: Moment,
}

impl Period {
    pub fn holds(&self, at: Moment) -> bool {
        self.from <= at && at < self.until
    }
}

/// Whether the account could be charged money for a runtime. Anything short of `Impossible` holds
/// every ask there.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Cash {
    Impossible,
    Possible,
    Unknown,
}

/// A runtime the provider shows attached to the account.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Runtime {
    /// The provider's own name for it.
    pub key: String,
    pub kind: Name,
    pub since: Moment,
}

/// Why a runtime is gone.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Ending {
    Lost,
    Reclaimed,
    Switched,
    Signalled,
    WorkerKilled,
    UnitsExhausted,
    Released,
    RanOut,
}

impl Ending {
    /// The provider took the runtime from under its booker. Every other end was ours, or the grant's.
    pub fn is_a_loss(self) -> bool {
        matches!(self, Ending::Lost | Ending::Reclaimed)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ended {
    pub key: String,
    pub at: Moment,
    pub why: Ending,
}

/// One account as its provider showed it at one moment, inside one grant period.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reading {
    pub account: Account,
    pub at: Moment,
    pub period: Period,
    pub unit: Name,
    pub granted: u64,
    pub balance: u64,
    pub slots: u32,
    pub cash: Cash,
    pub runtimes: Vec<Runtime>,
    /// Runtimes that were let go of and that the provider has not confirmed gone.
    pub letting_go: Vec<String>,
    /// Ends the provider confirmed. A runtime that is only missing from `runtimes` has not ended.
    pub ended: Vec<Ended>,
}

/// A reading as the carrier reported it: one row an account and period.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Observation {
    pub stamp: Stamp,
    pub reading: Reading,
}

/// What a booker asks the pool for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ask {
    /// The kinds that will do, the one wanted most first.
    pub kinds: Vec<Name>,
    /// The longest one runtime is held: units for this long are reserved before the ask.
    pub run_ms: u64,
    pub until: Moment,
    /// Kept filled by the watch. Else it is one ask, made as soon as a gate allows it.
    pub kept: bool,
    /// The one account it is for; none: the permitted accounts in the refill order.
    pub account: Option<Account>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Want {
    pub booker: Id,
    pub at: Moment,
    pub ask: Ask,
    pub dropped: bool,
}

/// What calls an ask. All three pass the same gate.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Cause {
    /// The one early round after a loss: the same account, the ended kind first.
    Early,
    Direct,
    Watch,
}

/// One ask the pool would make now, whole: whoever starts it can change nothing of it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Choice {
    pub account: Account,
    /// The number this ask takes at the account.
    pub number: u64,
    /// The lines the allowlist lets pay at the account.
    pub lines: Vec<Id>,
    pub cause: Cause,
    pub want: Id,
    pub booker: Id,
    pub place: Place,
    pub kind: Name,
    pub period: Period,
    pub unit: Name,
    pub quantum_ms: u64,
    pub units: u64,
    pub run_ms: u64,
    pub amount: u64,
}

/// An ask that was written down before it left.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Intent {
    /// The act that claimed it: the effect its units are held for, and the key the provider is asked
    /// and looked up by.
    pub id: Id,
    /// The machine that claimed it. No other can tell that it never left.
    pub machine: Id,
    pub line: Id,
    /// The signed acts of the allowlist it was made under.
    pub allowed_by: Vec<Id>,
    pub at: Moment,
    pub choice: Choice,
}

/// A runtime of a kept want that ended a short while ago. For the gap of one ask the watch leaves the want alone;
/// a loss gives it one early round in that time, and no other end does.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Over {
    pub want: Id,
    pub kind: Name,
    pub period: Period,
    pub at: Moment,
    /// The early round is still to be had: here, and nowhere else.
    pub early: bool,
}

/// The one gate of an account.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Gate {
    pub account: Account,
    pub asks: u64,
    pub asked_at: Option<Moment>,
    /// The ask whose outcome is open.
    pub pending: Option<Intent>,
    /// The kinds refused since the last assignment: one a refused round.
    pub refused: Vec<Name>,
    pub full_at: Option<Moment>,
    pub over: Vec<Over>,
    /// When a runtime last came or went. A reading from before says nothing of the account now.
    pub changed_at: Option<Moment>,
    /// The assignments attached now, by intent.
    pub live: Vec<Id>,
    /// Intents that are over and whose hold the issuer has not settled.
    pub owed: Vec<Id>,
}

impl Gate {
    pub fn new(account: Account) -> Gate {
        Gate {
            account,
            asks: 0,
            asked_at: None,
            pending: None,
            refused: Vec::new(),
            full_at: None,
            over: Vec::new(),
            changed_at: None,
            live: Vec::new(),
            owed: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Assignment {
    pub intent: Intent,
    pub runtime: String,
    pub at: Moment,
    /// A release was asked and not confirmed: the runtime still counts as held.
    pub letting_go: bool,
    pub ended: Option<Ended>,
    /// The units the issuer settled for it.
    pub charged: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum No {
    Refused {
        status: u16,
        why: String,
    },
    /// 412 while the account held a runtime: full, and no refusal.
    Full,
    /// The provider holds no such ask and will take none under its key.
    NotTaken,
    /// It was never started, so the provider never heard of it.
    NotSent,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Refused {
    pub intent: Intent,
    pub at: Moment,
    pub no: No,
}

/// A round the Schedule called, bound to the enrolled observer that may take it up.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Due {
    pub round: u64,
    pub at: Moment,
    pub machine: Id,
    pub generation: Generation,
}

/// Where the carrier stands among the rounds.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Round {
    /// The last round it took up; one the Schedule called after it waits.
    pub taken: u64,
    /// The round it took up and has made no ask in. A round makes one ask at most.
    pub open: Option<u64>,
    /// The last early round, at any account.
    pub early_at: Option<Moment>,
    pub reported: Option<Stamp>,
}

/// What stands between an account and its next ask.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Closed {
    NotPermitted,
    /// An ask whose outcome nobody has confirmed.
    Unconfirmed,
    AskedAt {
        open_at: Moment,
    },
    /// Refused too many rounds in a row: the watch passes it, a person may still name it.
    Stopped,
    Full {
        until: Moment,
    },
    /// No reading of the period that runs now, by the carrier as it is enrolled now, that is not stale.
    NoReading,
    CashPossible,
    NoSlot,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Report {
    pub stamp: Stamp,
    /// The round this report takes up; none: it answers a person's own ask.
    pub round: Option<u64>,
    pub readings: Vec<Reading>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Claim {
    pub generation: Generation,
    pub line: Id,
    pub choice: Choice,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Start {
    pub generation: Generation,
    pub account: Account,
    pub intent: Id,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Answered {
    Assigned {
        runtime: String,
    },
    Refused {
        status: u16,
        why: String,
    },
    /// The exact look-up proved that the provider holds no such ask and will take none under its key.
    NotTaken,
    /// The claim was given up before it was started.
    NotSent,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Told {
    pub generation: Generation,
    pub intent: Id,
    pub at: Moment,
    pub answered: Answered,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settled {
    pub generation: Generation,
    pub intent: Id,
    pub charged: u64,
}

/// `gpu.pool.read`: how many of the newest assignments and refusals of each kind it shows, and of the bookings that
/// are over.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PoolAsk {
    pub history: u32,
}

pub(super) fn walk(w: &mut impl core_pack_api::FormWalker) {
    w.form::<PoolAsk>(READ_FORM);
    w.form::<Pool>(POOL_FORM);
    w.form::<Ask>(ASK_FORM);
    w.form::<Id>(WANT_REF_FORM);
    w.form::<Report>(REPORT_FORM);
    w.form::<Vec<Choice>>(CHOICES_FORM);
    w.form::<Claim>(CLAIM_FORM);
    w.form::<Intent>(INTENT_FORM);
    w.form::<Start>(START_FORM);
    w.form::<Told>(TOLD_FORM);
    w.form::<Settled>(SETTLED_FORM);
}

pub(super) fn declare(d: &mut Declaration) {
    let write = |name, input, output| {
        let fx = [effects::ROWS];
        VerbDecl::write(name, input, output, REVERSIBLE_WORK, Undo::Unstated, &fx)
    };
    d.kinds.extend(
        [
            ACCOUNT,
            OBSERVATION,
            ASSIGNMENT,
            REFUSAL,
            WANT,
            STARTED,
            DUE,
            ROUND,
        ]
        .map(|name| KindDecl::new(name.clone(), name, Shape::Table)),
    );
    d.verbs.extend([
        VerbDecl::read(READ, READ_FORM, POOL_FORM),
        write(ASK, ASK_FORM, WANT_REF_FORM),
        write(DROP, WANT_REF_FORM, names::NOTHING),
        write(WATCH, names::NOTHING, names::NOTHING),
        write(REPORT, REPORT_FORM, CHOICES_FORM),
        write(CLAIM, CLAIM_FORM, INTENT_FORM),
        // The carrier starts an ask for its booker, so the booker's own leave to ask must stand then.
        VerbDecl {
            power: ASK,
            ..write(START, START_FORM, names::NOTHING)
        },
        write(TOLD, TOLD_FORM, names::NOTHING),
        write(SETTLED, SETTLED_FORM, names::NOTHING),
    ]);
    d.direct_only
        .extend([ASK, DROP, REPORT, CLAIM, START, TOLD, SETTLED]);
    d.words.error_words.extend([
        NOT_PERMITTED,
        NOT_OPEN,
        NOT_THE_CARRIER,
        NOT_THE_BOOKER,
        NO_SUCH_WANT,
        NO_SUCH_ROUND,
        NO_SUCH_INTENT,
        RUNTIME_TAKEN,
    ]);
    d.jobs.push(
        JobDecl::new(WATCH, When::Setting(WATCH_EVERY))
            .on_the_home_machine()
            .may_be_taken_again()
            .under_power(WATCH),
    );
    d.grant_asked.powers.insert(WATCH);
    d.keys.extend(declared_keys());
}

fn declared_keys() -> Vec<KeyDecl> {
    use CompareRule::{
        LargerIsStricter, NotComparable, SmallerIsStricter, SubsetPerEntryIsStricter,
    };
    let key = |name, value: Value, rule| KeyDecl::new(name, value.clone(), value, rule);
    let int = |name, value, rule| key(name, Value::Int(value), rule).risky();
    let map = || Value::Map(Default::default());
    let every = Trigger::Every {
        period_ms: defaults::WATCH_EVERY_MS,
        first: None,
    };
    vec![
        key(ACCOUNTS, map(), SubsetPerEntryIsStricter).risky(),
        key(CARRIER, Value::Text(String::new()), NotComparable).risky(),
        key(RATES, map(), NotComparable).risky(),
        int(QUANTUM_MS, defaults::QUANTUM_MS, NotComparable),
        int(ASK_GAP_MS, defaults::ASK_GAP_MS, LargerIsStricter),
        int(EARLY_GAP_MS, defaults::EARLY_GAP_MS, LargerIsStricter),
        int(REFUSED_ROUNDS, defaults::REFUSED_ROUNDS, SmallerIsStricter),
        int(FULL_MS, defaults::FULL_MS, LargerIsStricter),
        int(
            READING_STALE_MS,
            defaults::READING_STALE_MS,
            SmallerIsStricter,
        ),
        key(REFILL_ORDER, Value::List(Vec::new()), NotComparable),
        key(WATCH_EVERY, every.to_value(), NotComparable).on_change(ChangeHook {
            jobs_armed_again: vec![WATCH],
            waits_cleared: Vec::new(),
        }),
    ]
}

pub(super) fn call(name: &Name, c: &Call) -> Option<Result<Answer, Refusal>> {
    name.is_under(&POOL).then(|| verb(c, name))
}

fn verb(c: &Call, name: &Name) -> Result<Answer, Refusal> {
    match name {
        n if n == &READ => seen::read(c),
        n if n == &ASK => ask(c),
        n if n == &DROP => drop_want(c),
        n if n == &WATCH => watch(c),
        n if n == &REPORT => report(c),
        n if n == &CLAIM => claim(c),
        n if n == &START => start(c),
        n if n == &TOLD => told(c),
        n if n == &SETTLED => settled(c),
        _ => Err(refuse(words::NO_SUCH_ENTRY, "no such pool entry")),
    }
}

pub fn account_key(account: &Account) -> RowKey {
    RowKey::new(ACCOUNT, account.text().into_bytes())
}

pub fn due_key() -> RowKey {
    RowKey::new(DUE, b"round".to_vec())
}

pub fn round_key() -> RowKey {
    RowKey::new(ROUND, b"round".to_vec())
}

/// An account's name holds no control character, so the zero ends it.
fn observation_key(reading: &Reading) -> RowKey {
    let mut key = reading.account.text().into_bytes();
    key.push(0);
    key.extend_from_slice(&reading.period.from.0.to_be_bytes());
    RowKey::new(OBSERVATION, key)
}

pub(super) fn id_of(text: &str) -> Option<Id> {
    hex::decode::<33>(text).and_then(|raw| Id::from_stored(&raw))
}

/// The machine the Setting registers, in the generation it is enrolled under now.
pub(super) fn registered(c: &Call) -> Option<(Id, Generation)> {
    let machine = c
        .setting(&CARRIER)
        .and_then(Value::as_text)
        .and_then(id_of)?;
    let (marker, _) = read_enrolled(c, machine);
    Some((machine, marker?.highest_generation))
}

pub(super) fn by_the_carrier(c: &Call, generation: Generation) -> Result<Id, Refusal> {
    registered(c)
        .filter(|(machine, enrolled)| {
            c.cx.actor == Holder::machine(*machine)
                && *enrolled == generation
                && !c.core.called_by_a_body()
        })
        .map(|(machine, _)| machine)
        .ok_or_else(|| {
            refuse(
                NOT_THE_CARRIER,
                "only the registered machine, as it is enrolled now, carries the pool",
            )
        })
}

/// The person who calls, for themselves and directly.
pub(super) fn booker(c: &Call) -> Result<Id, Refusal> {
    c.cx.actor
        .person_id()
        .filter(|_| c.cx.for_whom == c.cx.actor && !c.core.called_by_a_body())
        .ok_or_else(|| refuse(NOT_THE_BOOKER, "a want is a person's own, said directly"))
}

fn ask(c: &Call) -> Result<Answer, Refusal> {
    let ask: Ask = c.args()?;
    let booker = booker(c)?;
    let kinds: BTreeSet<&Name> = ask.kinds.iter().collect();
    if kinds.is_empty() || kinds.len() != ask.kinds.len() || ask.run_ms == 0 || ask.until <= c.cx.at
    {
        return Err(refuse(
            words::REQUEST_SHAPE,
            "a want names distinct kinds, a length of run and an end that is still to come",
        ));
    }
    if !book::has_a_price(c, &ask) {
        return Err(refuse(
            NOT_PERMITTED,
            "no account the allowlist names has a rate for what is wanted",
        ));
    }
    let want = Want {
        booker,
        at: c.cx.at,
        ask,
        dropped: false,
    };
    let key = RowKey::by_id(WANT, c.cx.act);
    Ok(Answer {
        output: encode(&c.cx.act),
        batch: c.put_as_read(Batch::new(), c.draft(key, &want)?),
        ..Answer::default()
    })
}

fn drop_want(c: &Call) -> Result<Answer, Refusal> {
    let id: Id = c.args()?;
    let person = booker(c)?;
    let key = RowKey::by_id(WANT, id);
    let mut want: Want = c
        .row(&key)
        .ok_or_else(|| refuse(NO_SUCH_WANT, "no such want at this place"))?;
    if person != want.booker && !c.cx.actor_is_owner(&c.core.owners()?) {
        return Err(refuse(NOT_THE_BOOKER, "the want is another person's"));
    }
    want.dropped = true;
    wrote(put(c, Batch::new(), key, &want)?)
}

/// Calls a round when the last one was taken up. A round nobody takes up stays one round.
fn watch(c: &Call) -> Result<Answer, Refusal> {
    if !c.own || c.core.called_by_a_body() {
        return Err(refuse(NOT_THE_CARRIER, "only the Schedule calls a round"));
    }
    let Some((machine, generation)) = registered(c).filter(|_| !book::permitted(c).is_empty())
    else {
        return Ok(Answer::default());
    };
    let Round { taken, .. } = stored(c, &round_key())?.unwrap_or_default();
    let last: Option<Due> = stored(c, &due_key())?;
    let waits =
        |due: &Due| due.round > taken && (due.machine, due.generation) == (machine, generation);
    if last.as_ref().is_some_and(waits) {
        return Ok(Answer::default());
    }
    let due = Due {
        round: last.map_or(0, |due| due.round).max(taken) + 1,
        at: c.cx.at,
        machine,
        generation,
    };
    wrote(put(c, Batch::new(), due_key(), &due)?)
}

/// Publishes the carrier's readings, takes the round up when the report names one, and answers what
/// the pool would ask now, the first choice first.
fn report(c: &Call) -> Result<Answer, Refusal> {
    let Report {
        stamp,
        round,
        readings,
    } = c.args()?;
    by_the_carrier(c, Generation::of(&stamp))?;
    let mut book = Book::load(c)?;
    book.report(stamp, round, readings)?;
    Ok(Answer {
        output: encode(&book.choices()),
        batch: book.save(c, Batch::new())?,
        ..Answer::default()
    })
}

/// Takes the account's gate for one of the asks the pool would make now.
fn claim(c: &Call) -> Result<Answer, Refusal> {
    let Claim {
        generation,
        line,
        choice,
    } = c.args()?;
    let machine = by_the_carrier(c, generation)?;
    let mut book = Book::load(c)?;
    let (intent, rests_on) = book.claim(c.cx.act, machine, line, choice)?;
    let mut batch = Batch::new();
    for key in [rests_on, enrolled_key(machine)] {
        batch = expect_as_read(c, batch, key);
    }
    Ok(Answer {
        output: encode(&intent),
        batch: book.save(c, batch)?,
        ..Answer::default()
    })
}

/// Marks the want as asked for. The host holds the units first and binds the hold to this act; the claim
/// it was made under must still stand.
fn start(c: &Call) -> Result<Answer, Refusal> {
    let Start {
        generation,
        account,
        intent,
    } = c.args()?;
    let machine = by_the_carrier(c, generation)?;
    let gate_key = account_key(&account);
    let gate: Option<Gate> = stored(c, &gate_key)?;
    let claimed = gate
        .and_then(|gate| gate.pending)
        .filter(|open| (open.id, open.machine) == (intent, machine));
    let not_open = || {
        refuse(
            NOT_OPEN,
            "no claim of this machine stands for the ask any more",
        )
    };
    let Intent { line, choice, .. } = claimed.ok_or_else(not_open)?;
    let booked = c.cx.for_whom.person_id() == Some(choice.booker) && c.cx.place == choice.place;
    let allowed = |(other, lines): &(Account, Vec<Id>)| *other == account && lines.contains(&line);
    let started_key = RowKey::by_id(STARTED, choice.want);
    let open = book::open_want(c, choice.want)?.is_some_and(|open| open.started != Some(intent));
    if !(booked && open && book::permitted(c).iter().any(allowed)) {
        return Err(not_open());
    }
    let batch = expect_as_read(c, Batch::new(), gate_key);
    let batch = expect_as_read(c, batch, RowKey::by_id(WANT, choice.want));
    wrote(c.put_as_read(batch, c.draft(started_key, &intent)?))
}

fn told(c: &Call) -> Result<Answer, Refusal> {
    let told: Told = c.args()?;
    let machine = by_the_carrier(c, told.generation)?;
    let mut book = Book::load(c)?;
    let unsent = |intent: &Intent| -> Result<bool, Refusal> {
        let started: Option<Id> = stored(c, &RowKey::by_id(STARTED, intent.choice.want))?;
        Ok(intent.machine == machine && started != Some(intent.id))
    };
    if told.answered == Answered::NotSent
        && !book
            .pending(told.intent)
            .map(unsent)
            .transpose()?
            .unwrap_or(false)
    {
        return Err(refuse(
            NO_SUCH_INTENT,
            "the ask was started: only a look-up tells of it",
        ));
    }
    book.told(told)?;
    wrote(book.save(c, Batch::new())?)
}

fn settled(c: &Call) -> Result<Answer, Refusal> {
    let settled: Settled = c.args()?;
    by_the_carrier(c, settled.generation)?;
    let mut book = Book::load(c)?;
    book.settled(settled)?;
    wrote(book.save(c, Batch::new())?)
}

fn wrote(batch: Batch) -> Result<Answer, Refusal> {
    Ok(Answer {
        batch,
        ..Answer::default()
    })
}

/// Holds the act to the row as it was read, without a write of it.
pub(super) fn expect_as_read(c: &Call, batch: Batch, key: RowKey) -> Batch {
    let read = c.view.get(&key).map(|row| Expected::Version(row.version()));
    batch.expect(key, read.unwrap_or(Expected::Absent))
}

/// `value` at `key`, where the row already lies; nothing when the row holds it.
pub(super) fn put<T>(c: &Call, batch: Batch, key: RowKey, value: &T) -> Result<Batch, Refusal>
where
    T: Serialize + serde::de::DeserializeOwned + PartialEq,
{
    if stored::<T>(c, &key)?.as_ref() == Some(value) {
        return Ok(batch);
    }
    let draft = c.draft_beside(&key, key.clone(), value)?;
    Ok(c.put_as_read(batch, draft))
}
