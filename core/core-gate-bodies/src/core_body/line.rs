//! Line's verbs (step 2, seam 1; step 3, 1.11; "What a bare node can do" item 7, "reserve money
//! that may leave against a line before the effect"): open a line; read a line and its count; give
//! a hold back; write off a hold (an Owner's act); move the issuer. Holding and settling are steps
//! of the Gate's `call` (LN-3, LN-4), not verbs.

#[path = "spend.rs"]
mod spend;

use super::vault::ReceiptsCursor;
use core_base::Id;
use core_gate_read::types::{CallId, ReceiptId};
use core_line::{HeldFor, Unit};
use core_rows::scope::{Moment, Place};

use super::{args, effects, output, read, this_machine, write};
use crate::types::{CoreAnswer, CoreFacts, CoreVerb};
use core_checkin::classes;
use core_decls::grant::powers;
use core_line::{HandOnBasis, HoldId, LineCount, LineId, LineRow, LineSpec, NotHappened, ThisMachine};
use core_machine::MachineId;
use core_pack_api::{ActContext, Undo};
use core_base::register::{Name, Refusal};
use core_rows::store::View;
use serde::{Deserialize, Serialize};

pub const SPEND: Name = Name::new("line.spend");
pub const SPEND_ASK: Name = Name::new("line.spend_ask");
pub const SPEND_PAGE: Name = Name::new("line.spend_page");
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpendAsk {
    pub line: LineId,
    pub from: Moment,
    pub to: Moment,
    pub under: Option<Id>,
    pub after: Option<ReceiptsCursor>,
    pub size: u32,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SpendOperation {
    Turn(Id),
    Job { order: Id, attempt: u16 },
    Act(CallId),
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Transition {
    Reserved,
    Intended,
    Accepted,
    Unknown,
    Returned,
    Settled,
    Adjusted,
    Resolved,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpendEntry {
    pub at: Moment,
    pub receipt: ReceiptId,
    pub call: CallId,
    pub place: Place,
    pub under: Vec<Id>,
    pub line: LineId,
    pub generation: u64,
    pub hold: HoldId,
    pub take: u32,
    pub held_for: HeldFor,
    pub effect: Id,
    pub operation: SpendOperation,
    pub provider: String,
    pub account: String,
    pub payer: Id,
    pub person: Id,
    pub parents: Vec<Id>,
    pub period: String,
    pub from: Moment,
    pub until: Moment,
    pub unit: Unit,
    pub policy: Id,
    pub policy_revision: u64,
    pub quote: Id,
    pub quantum_ms: u64,
    pub units: u64,
    pub transition: Transition,
    pub amount: u64,
    pub charged: u64,
    pub reported: Option<u64>,
    pub returned: u64,
    pub exposure: u64,
    pub occupied: bool,
    pub occupied_ms: Option<u64>,
    pub cash: Option<u64>,
    pub evidence: Option<Id>,
    pub corrects: Option<ReceiptId>,
    pub suspended: bool,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Group {
    Line,
    Provider(String),
    Account { provider: String, account: String },
    Person(Id),
    Job(Id),
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpendTotal {
    pub group: Group,
    pub unit: Unit,
    pub period: String,
    pub from: Moment,
    pub until: Moment,
    pub actual: u64,
    pub exposure: u64,
    pub slots: u32,
    pub returned: u64,
    pub remaining: Option<u64>,
    pub cash: Option<u64>,
    pub suspended: bool,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpendPage {
    pub entries: Vec<SpendEntry>,
    pub next: Option<ReceiptsCursor>,
    pub totals: Vec<SpendTotal>,
}

pub const OPEN: Name = Name::new("line.open");
pub const READ: Name = Name::new("line.read");
pub const GIVE_BACK: Name = Name::new("line.give_back");
pub const WRITE_OFF: Name = Name::new("line.write_off");
pub const MOVE_ISSUER: Name = Name::new("line.move_issuer");

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LineArgs {
    pub line: LineId,
}

/// A line and its count summed over every generation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LineSeen {
    pub line: LineRow,
    pub held: u64,
    pub spent: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GiveBackArgs {
    pub hold: HoldId,
    pub why: NotHappened,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WriteOffArgs {
    pub hold: HoldId,
    /// The pack's bound after which an unconfirmed hold may be written off, measured from the hold
    /// row's stamp.
    // TRIAL[verbs-b-20]: Line's `write_off` is handed "the pack's bound", and the hold row does not say which pack's verb it was for; the Owner names it.
    pub bound: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MoveIssuerArgs {
    pub line: LineId,
    pub to: MachineId,
    pub basis: HandOnBasis,
}

pub(crate) fn verbs() -> Vec<CoreVerb> {
    let lines = [effects::LINES];
    // No verb of Line declares a loss: opening a line, giving back or writing off moves no money
    // (no line has a cap until somebody switches one on at the line's item, the Setting `line.cap`); money leaves
    // only by an effect whose verb declares `Loss::MoneyLeaving` and is held at the Gate's `call`.
    vec![
        CoreVerb { decl: write(OPEN, "line.line_spec", "line.line_id", classes::BILLING, Undo::Unstated, &lines, &[], powers::BILLING), run: open },
        CoreVerb { decl: read(READ, "line.line_args", "line.line_seen", powers::BILLING), run: read_line },
        CoreVerb {
            decl: read(SPEND, "line.spend_ask", "line.spend_page", SPEND),
            run: read_spend,
        },
        CoreVerb { decl: write(GIVE_BACK, "line.give_back_args", "line.nothing", classes::BILLING, Undo::OneWay, &lines, &[], powers::BILLING), run: give_back },
        // The effect may have happened: money that left is no longer counted against the line.
        CoreVerb { decl: write(WRITE_OFF, "line.write_off_args", "line.nothing", classes::BILLING, Undo::OneWay, &lines, &[], WRITE_OFF), run: write_off },
        CoreVerb {
            decl: write(MOVE_ISSUER, "line.move_issuer_args", "line.nothing", classes::BILLING, Undo::ByVerb { verb: MOVE_ISSUER }, &lines, &[], MOVE_ISSUER),
            run: move_issuer,
        },
    ]
}

fn here<'a>(facts: &'a CoreFacts<'a>) -> ThisMachine<'a> {
    ThisMachine { machine: this_machine(facts), machines: &facts.folded.machine }
}

fn open(cx: &ActContext, view: &dyn View, input: &[u8], facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    let spec: LineSpec = args(&OPEN, input)?;
    let (line, batch) = core_line::open_line(view, &here(facts), &spec, cx.act)?;
    Ok(CoreAnswer { output: output(&line), batch, acts: Vec::new() })
}

/// A line beyond the caller's reach is answered exactly as a line that is not there (`WithinReach`).
fn read_line(cx: &ActContext, view: &dyn View, input: &[u8], facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    let a: LineArgs = args(&READ, input)?;
    let reach = crate::core_body::within_reach(cx, view, facts, powers::BILLING);
    let line = core_line::read_line(&reach, &a.line).ok_or_else(|| Refusal::new(super::words::ROW_MISSING, "no such line here"))?;
    let seen = with_count(view, &a.line, line)?;
    Ok(CoreAnswer {
        output: output(&seen),
        ..Default::default()
    })
}

// Both reads use the count of the requested key across every generation, never
// a count inferred from a subset of the receipts.
fn with_count(view: &dyn View, id: &LineId, line: LineRow) -> Result<LineSeen, Refusal> {
    let LineCount { held, spent } = core_line::read_line_count(view, id)?;
    Ok(LineSeen { line, held, spent })
}

fn read_spend(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let ask = spend::ask(input)?;
    let reach = crate::core_body::within_reach(cx, view, facts, SPEND);
    let missing = || Refusal::new(super::words::ROW_MISSING, "no such line here");
    let line = core_line::read_line(view, &ask.line)
        .filter(|line| reach.covers(&line.place) || cx.place.is_inside(&line.place))
        .ok_or_else(missing)?;
    let page = spend::page(cx, &reach, facts, line, ask)?;
    Ok(CoreAnswer {
        output: output(&page),
        ..Default::default()
    })
}

fn give_back(_cx: &ActContext, view: &dyn View, input: &[u8], facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    let a: GiveBackArgs = args(&GIVE_BACK, input)?;
    let batch = core_line::give_back(view, &here(facts), &a.hold, a.why)?;
    Ok(CoreAnswer { output: Vec::new(), batch, acts: Vec::new() })
}

fn write_off(cx: &ActContext, view: &dyn View, input: &[u8], facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    let a: WriteOffArgs = args(&WRITE_OFF, input)?;
    let batch = core_line::write_off(view, &here(facts), &a.hold, cx.at, a.bound)?;
    Ok(CoreAnswer { output: Vec::new(), batch, acts: Vec::new() })
}

fn move_issuer(_cx: &ActContext, view: &dyn View, input: &[u8], facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    let a: MoveIssuerArgs = args(&MOVE_ISSUER, input)?;
    let batch = core_line::move_issuer(view, &here(facts), &a.line, a.to, a.basis)?;
    Ok(CoreAnswer { output: Vec::new(), batch, acts: Vec::new() })
}

#[cfg(test)]
mod tests {
    use super::super::testing::*;
    use super::*;
    use core_line::{Unit, UnitClass};
    use core_machine::{MachineClass, MachineRecord, MachineStanding, Residence};

    fn bed_with_this_machine() -> Bed {
        let mut bed = Bed::with_owner("ann");
        let mut ks = core_secret::Keystore::in_memory();
        let h = ks.generate();
        let key = ks.public(&h).unwrap();
        let m = MachineId::of_key(&key);
        bed.machine = m.0;
        bed.folded.machine.admit(MachineRecord { id: m, key, class: MachineClass::Yours, residence: Residence(6), standing: MachineStanding::In });
        bed
    }

    #[test]
    fn a_line_opens_at_zero_and_reads_back() {
        let mut bed = bed_with_this_machine();
        let spec = LineSpec { payer: person("ann").0, unit: Unit::new(UnitClass::Cash, Name::new("line.usd")), place: place(), issuer: Some(MachineId(bed.machine)) };
        let a = bed.run(&verb("line.open"), person("ann"), "open", &spec).expect("the line opens");
        let line: LineId = postcard::from_bytes(&a.output).unwrap();
        bed.apply(a.batch);
        let r = bed.run(&verb("line.read"), person("ann"), "read", &LineArgs { line }).expect("the read");
        let seen: LineSeen = postcard::from_bytes(&r.output).unwrap();
        assert_eq!((seen.held, seen.spent), (0, 0));
        assert_eq!(seen.line.issuer, MachineId(bed.machine));
    }

    /// A read door of the core (gate G1, the twin vaults): a line that the caller's reach does not cover is answered
    /// EXACTLY as a line that is not there, the same word and the same bytes. Within reach it is read: at its own
    /// place, and from anywhere by the Owner, whose Grant reaches the whole vault.
    #[test]
    fn a_line_out_of_reach_is_answered_exactly_as_one_that_is_not_there() {
        let mut bed = bed_with_this_machine();
        let spec = LineSpec { payer: person("ann").0, unit: Unit::new(UnitClass::Cash, Name::new("line.usd")), place: place(), issuer: Some(MachineId(bed.machine)) };
        let a = bed.run(&verb("line.open"), person("ann"), "open", &spec).expect("the line opens");
        let line: LineId = postcard::from_bytes(&a.output).unwrap();
        bed.apply(a.batch);
        bed.run(&verb("line.read"), person("ann"), "read", &LineArgs { line }).expect("within reach it is read");
        bed.folded.people.admit(person("bob"), core_people::PersonKind::Human);
        let from_elsewhere = |who: &str, line: LineId| {
            let mut cx = bed.cx(person(who), "read from elsewhere");
            cx.place = core_rows::scope::Place::whole_world(id("another world"));
            (verb("line.read").run)(&cx, &bed.store.snapshot(), &frame(&LineArgs { line }), &bed.facts()).map(|a| a.output)
        };
        assert!(from_elsewhere("ann", line).is_ok(), "the Owner's Grant reaches the line's place");
        let (out_of_reach, not_there) = (from_elsewhere("bob", line), from_elsewhere("bob", LineId(id("no such line"))));
        assert_eq!(out_of_reach, not_there);
        assert_eq!(word(out_of_reach), super::super::words::ROW_MISSING);
    }

    #[test]
    fn with_no_machine_in_no_line_opens() {
        let bed = Bed::with_owner("ann");
        let spec = LineSpec { payer: person("ann").0, unit: Unit::new(UnitClass::Credit, Name::new("line.api_credit")), place: place(), issuer: None };
        assert!(bed.run(&verb("line.open"), person("ann"), "open", &spec).is_err(), "TRIAL[line-8]: with no root Machine's part is empty");
    }
}

/// The forms of this notion's verbs, once each (the FormWalker seam, `crate::forms`).
pub(crate) fn forms(w: &mut impl core_pack_api::forms::FormWalker) {
    w.form::<()>(Name::new("line.nothing"));
    w.form::<LineSpec>(Name::new("line.line_spec"));
    w.form::<LineId>(Name::new("line.line_id"));
    w.form::<LineArgs>(Name::new("line.line_args"));
    w.form::<LineSeen>(Name::new("line.line_seen"));
    w.form::<SpendAsk>(SPEND_ASK);
    w.form::<SpendPage>(SPEND_PAGE);
    w.form::<GiveBackArgs>(Name::new("line.give_back_args"));
    w.form::<WriteOffArgs>(Name::new("line.write_off_args"));
    w.form::<MoveIssuerArgs>(Name::new("line.move_issuer_args"));
}
