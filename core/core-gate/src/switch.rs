//! One book of a line across a switch of its writer (row seat-one-book-across-the-switch).
//!
//! A switch moves the book of a scope, never its spending authority. Three things have to agree
//! in one decision before this Gate holds or sends anything on a line under a switch:
//! - a proof from OUTSIDE every copy of the vault ([`Authority`]) that the writer before it is
//!   shut out at a head, and that this open Gate alone writes now;
//! - the generation of the line, and its book open at that proof's epoch;
//! - the frontier [`readback`] gave: the old book, the providers' statements and every page of
//!   this book agree about every operation, live and ended.
//!
//! The clearance is memory of the open Gate. So each start, each restore and each archive that is
//! brought in begins frozen, a backup from before the switch too: no row of a copy can clear it.
//! A look-up, and a request that holds nothing (a stop), are never stopped here.
//!
//! What was billed or is out is brought in through the issuer's meter ([`crate::meter`]), past
//! today's cap where it must be; nothing brought in is ever sent. The host maps authenticated
//! documents to the plain values below; nothing here reads a provider's form.
//!
//! A line also carries what no metered operation accounts for: the hold of ordinary work, and money
//! charged by hand. The book tells each of them by its hold and its take. It comes in as that very
//! hold and never as an operation of a provider: its act has no second hold here, the Owner ends it
//! like any other, and the line goes on with the provider it has. The book opens only where the
//! line has those very rows, so it always adds up to the line's count.
use crate::core_body::part_b::line::{LineSeen, SpendAsk, SpendEntry, SpendPage, Transition};
use crate::meter::{self, Attested, Beside, End, Incoming, Mode, Operation, Reconciliation};
use crate::types::{CallId, Origin, Receipt, ReceiptEnd, ReceiptId, Times};
use crate::{Gate, commit, effect};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_decls::grant::Holder;
use core_decls::setting::Value;
use core_line::{BookStage, CutRow, EventId, HeldFor, HoldId, HoldRow, HoldStage};
use core_line::{LineCount, LineId, LineRow, NotHappened, ThisMachine, Unit};
use core_machine::MachineId;
use core_rows::scope::Moment;
use core_rows::store::{Batch, View};
use core_vault::VaultId;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub use crate::meter::Share;

pub(crate) const PURPOSE: Purpose = Purpose::new("gate.switch");
const VERB_FREEZE: Name = Name::new("gate.book_freeze");
const VERB_CUT: Name = Name::new("gate.book_cut");
const VERB_OPEN: Name = Name::new("gate.book_open");
const VERB_HAND_BACK: Name = Name::new("gate.book_hand_back");

/// What the Gate's own steps of a switch are called on their receipts.
pub fn receipt_words() -> Vec<Name> {
    vec![VERB_FREEZE, VERB_CUT, VERB_OPEN, VERB_HAND_BACK]
}

/// Who numbers the operations this issuer reserved itself: their effect ids, whatever machine,
/// generation or day they came by.
const OWN_SOURCE: &str = "gate.meter";
/// Who numbers what stands on the line with no such operation: the hold's id and its take.
const LINE_SOURCE: &str = "gate.line";
/// The largest page of the spend history asked at once.
const PAGE: u32 = 100;

pub mod words {
    use core_base::register::Name;
    /// The line's book is frozen here: nothing was compared since this Gate opened.
    pub const FROZEN: Name = Name::new("gate.book_frozen");
    /// No fresh proof from outside names this open Gate as the one writer.
    pub const UNPROVED: Name = Name::new("gate.book_unproved");
    /// The work was open when the book was switched and nobody adopted it: it is drained.
    pub const MUTED: Name = Name::new("gate.book_muted");
    /// The books or the statement do not agree.
    pub const DIFFERS: Name = Name::new("gate.book_differs");
    pub const NOT_ADOPTABLE: Name = Name::new("gate.book_not_adoptable");

    pub fn words() -> Vec<Name> {
        vec![FROZEN, UNPROVED, MUTED, DIFFERS, NOT_ADOPTABLE]
    }
}

// --- What the host knows from outside every copy ------------------------------------------------

/// The writer before this one, shut out: at which epoch it wrote, the head its book ended at, and
/// when.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sealed {
    pub epoch: u64,
    pub head: Id,
    pub at: Moment,
}

/// A fencing proof the host verified. Its authority gives each epoch once.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fence {
    pub line: LineId,
    pub epoch: u64,
    /// The one open Gate that may write at this epoch ([`Gate::book_writer`]); none while the
    /// books are compared.
    pub writer: Option<Id>,
    pub sealed: Sealed,
    /// The proof stands in this half-open time only.
    pub from: Moment,
    pub until: Moment,
}

/// Who may write a line's one book, kept outside every copy of the vault. It is asked again at
/// every decision, so an answer is never older than the decision.
///
/// It names a new epoch only when the writer before it can issue nothing more: that writer froze
/// its own book, or the time of the last proof it was given (`until`) is over. So a writer that
/// nobody can reach is waited for, and two never issue at one time.
pub trait Authority {
    /// Whether the line's book is one that is switched. Such a line starts nothing by itself.
    fn manages(&self, line: &LineId) -> bool;
    /// The newest proof of the line, or none where there is no answer.
    fn fence(&self, line: &LineId) -> Option<Fence>;
}

/// Linked means authenticated contact with the current Home. A working network,
/// including a connection to some other peer, is not such a contact.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HomeLinkState {
    Linked,
    Away,
    Handed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuthorityInvalidation {
    Open,
    Gap,
    Wake,
    Handover,
    ConflictingProof,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AuthoritySnapshot {
    pub home_term: u64,
    pub contact_generation: u64,
    pub state: HomeLinkState,
    pub executor_epoch: u64,
    pub account_epoch: u64,
    pub expires_at: Option<Moment>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TakeoverMode {
    PeerOrOwner,
    StrictWitness,
}

impl TakeoverMode {
    pub fn from_value(value: &Value) -> Option<Self> {
        let Value::Text(mode) = value else {
            return None;
        };
        match mode.as_str() {
            "peer_or_owner" => Some(Self::PeerOrOwner),
            "strict_witness" => Some(Self::StrictWitness),
            _ => None,
        }
    }

    pub fn to_value(&self) -> Value {
        Value::Text(
            match self {
                Self::PeerOrOwner => "peer_or_owner",
                Self::StrictWitness => "strict_witness",
            }
            .into(),
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VaultFence {
    pub vault: VaultId,
    pub term: u64,
    pub holder: MachineId,
    pub cut: Id,
    pub from: Moment,
    pub until: Moment,
}

/// A witness outside every vault copy. It issues half-open intervals without overlap
/// across holders, including across reopens. Each fresh grant asks it again.
pub trait VaultAuthority {
    fn manages(&self, vault: &VaultId) -> bool;
    fn fence(&self, vault: &VaultId) -> Option<VaultFence>;

    /// Run `write` synchronously, at most once, at the egress service. The same
    /// serialization that changes term/holder/cut must cover the entire write.
    /// Reject a stale or expired binding by not invoking it. A lease-only witness
    /// is NOT a serialized egress service and grants no writes by default.
    fn present(
        &self,
        _lease: &VaultFence,
        _binding: &effect::SendBinding,
        _write: &mut dyn FnMut(),
    ) {
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ManualTakeoverConfirmation {
    pub confirmed_by_owner: bool,
    pub partition_safety_proved: bool,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuthorityRecheck {
    pub snapshot: Option<AuthoritySnapshot>,
    pub invalidated_reason: Option<AuthorityInvalidation>,
    pub takeover_mode: TakeoverMode,
    pub away_gap_ms: u64,
    pub clock_margin_ms: u64,
    /// Zero when a conflict blocks a fresh lease. Existing leases never change here.
    pub lease_ms: u64,
    pub lease_conflict: Option<String>,
}

/// Memory of this open Gate only. Invalidation drops permission, not the high water
/// of a witnessed interval or the age of the last authenticated contact.
pub(crate) struct HomeAuthority {
    pub snapshot: Option<AuthoritySnapshot>,
    pub invalidated: Option<AuthorityInvalidation>,
    pub home: Option<MachineId>,
    pub contact_at: Option<Moment>,
    pub generation: Option<u64>,
    pub(crate) witness: Option<std::sync::Arc<dyn VaultAuthority + Send + Sync>>,
    pub(crate) egress: Option<VaultFence>,
    last_fence: Option<VaultFence>,
}

impl HomeAuthority {
    pub fn open() -> Self {
        Self {
            snapshot: None,
            invalidated: Some(AuthorityInvalidation::Open),
            home: None,
            contact_at: None,
            generation: None,
            witness: None,
            last_fence: None,
            egress: None,
        }
    }
}

pub(crate) fn policy(gate: &Gate) -> AuthorityRecheck {
    use crate::tables::keys;
    let read = |key: Name| {
        gate.machine_setting_in_force(&key).or_else(|| {
            core_run::keys()
                .into_iter()
                .find(|k| k.name == key)
                .map(|k| k.default)
        })
    };
    let duration = |key| {
        read(key)
            .and_then(|v| v.as_int())
            .and_then(|ms| u64::try_from(ms).ok())
            .unwrap_or(u64::MAX)
    };
    let mode = read(keys::TAKEOVER_MODE)
        .as_ref()
        .and_then(TakeoverMode::from_value);
    let lease = crate::tick::lease_ms(gate);
    AuthorityRecheck {
        snapshot: None,
        invalidated_reason: None,
        takeover_mode: mode.unwrap_or(TakeoverMode::StrictWitness),
        away_gap_ms: duration(keys::AWAY_GAP_MS),
        clock_margin_ms: duration(keys::CLOCK_MARGIN_MS),
        lease_ms: lease.as_ref().copied().unwrap_or(0),
        lease_conflict: lease.err().map(|r| r.why),
    }
}

impl Gate {
    /// Record a contact at its actual authority-clock time. A connection to any
    /// machine other than Home cannot refresh a Linked snapshot.
    pub fn authenticated_home_contact(
        &mut self,
        home: MachineId,
        snapshot: AuthoritySnapshot,
        at: Moment,
    ) -> bool {
        if self.folded.machine.effective_home() != Some(home)
            || snapshot.state != HomeLinkState::Linked
            || self
                .home_authority
                .generation
                .is_some_and(|g| snapshot.contact_generation <= g)
        {
            return false;
        }
        self.set_authority_snapshot(snapshot);
        self.recheck_authority(at).snapshot == Some(snapshot)
    }

    pub(crate) fn home_change(&self, snapshot: AuthoritySnapshot) -> Option<AuthorityInvalidation> {
        use AuthorityInvalidation::{ConflictingProof, Handover};
        use core_replica::copies::rows::{HandOverTermEvidence, handovers};
        if self.folded.machine.effective_home() != self.home_authority.home {
            return Some(Handover);
        }
        let view = self.store.snapshot();
        let Ok(head) = HandOverTermEvidence::current(&view) else {
            return Some(ConflictingProof);
        };
        if head.as_ref().is_some_and(|h| h.term != snapshot.home_term) {
            return Some(Handover);
        }
        for record in handovers(&view) {
            use core_replica::copies::HomeState;
            if record.state == HomeState::HomeIsA {
                continue;
            }
            if record.state == HomeState::SealedNotYetAdopted {
                return Some(Handover);
            }
            if let Some(p) = record.term_evidence {
                if Some(p.vault) != self.folded.vault.vault() || p.term > snapshot.home_term {
                    return Some(Handover);
                }
                if p.term == snapshot.home_term && head.as_ref() != Some(&p) {
                    return Some(ConflictingProof);
                }
            }
        }
        if head.is_some_and(|h| Some(h.successor) != self.home_authority.home) {
            return Some(Handover);
        }
        None
    }

    pub fn set_vault_authority(
        &mut self,
        witness: std::sync::Arc<dyn VaultAuthority + Send + Sync>,
    ) {
        self.home_authority.witness = Some(witness);
        self.invalidate_authority_snapshot(AuthorityInvalidation::Open);
    }

    /// Check a fresh lease for this Gate at the requested Home term and cut. Never
    /// substitute a cached fence on outage. Remember the whole witnessed interval,
    /// even if only a shorter lease was requested from it.
    pub fn witnessed_lease(
        &mut self,
        term: u64,
        cut: Id,
        at: Moment,
    ) -> Result<VaultFence, Refusal> {
        let policy = self.recheck_authority(at);
        if let Some(why) = policy.lease_conflict {
            return Err(Refusal::new(crate::tick::words::SETTING_UNREADABLE, why));
        }
        let vault = self
            .folded
            .vault
            .vault()
            .ok_or_else(|| unproved("no rooted vault"))?;
        let proof = self
            .home_authority
            .witness
            .as_ref()
            .filter(|w| w.manages(&vault))
            .and_then(|w| w.fence(&vault))
            .ok_or_else(|| unproved("no fresh witnessed Home lease"))?;
        let conflict = self.home_authority.last_fence.is_some_and(|old| {
            proof.term < old.term
                || proof.from < old.until
                || (proof.term == old.term && (proof.holder != old.holder || proof.cut != old.cut))
        });
        let head =
            core_replica::copies::rows::HandOverTermEvidence::current(&self.store.snapshot())?;
        if conflict
            || head.is_some_and(|h| {
                term < h.term || (term == h.term && (cut != h.cut || proof.holder != h.successor))
            })
            || proof.vault != vault
            || proof.holder != MachineId(self.machine)
            || proof.term != term
            || proof.cut != cut
            || policy.snapshot.is_some_and(|s| s.home_term > term)
        {
            self.invalidate_authority_snapshot(AuthorityInvalidation::ConflictingProof);
            return Err(unproved(
                "conflicting Home term, holder, cut or witness interval",
            ));
        }
        let margin = policy.clock_margin_ms;
        let until =
            at.0.checked_add(policy.lease_ms)
                .ok_or_else(|| unproved("lease overflow"))?;
        if proof
            .from
            .0
            .checked_add(margin)
            .is_none_or(|start| start > at.0)
            || until
                .checked_add(margin)
                .is_none_or(|end| end > proof.until.0)
        {
            return Err(unproved("the witness does not cover lease plus margin"));
        }
        self.send_fence.revoke();
        self.home_authority.last_fence = Some(proof);
        let lease = VaultFence {
            from: at,
            until: Moment(until),
            ..proof
        };
        self.home_authority.egress = Some(lease);
        Ok(lease)
    }

    /// The host supplies an explicit Owner decision and the result of quarantining
    /// the unproved tail. Neither one is evidence of a safe partition.
    pub fn manual_takeover(
        &mut self,
        at: Moment,
        confirmed_by_owner: bool,
        tail_quarantined: bool,
    ) -> Result<ManualTakeoverConfirmation, Refusal> {
        let policy = self.recheck_authority(at);
        if policy.takeover_mode == TakeoverMode::StrictWitness {
            return Err(unproved(
                "strict_witness requires a fresh witnessed Home lease",
            ));
        }
        let gap = self
            .home_authority
            .contact_at
            .and_then(|last| at.0.checked_sub(last.0));
        if gap.is_none_or(|ms| ms < policy.away_gap_ms) || policy.snapshot.is_some() {
            return Err(unproved(
                "the authenticated Home contact gap has not elapsed",
            ));
        }
        if !confirmed_by_owner || !tail_quarantined || policy.lease_conflict.is_some() {
            return Err(unproved(
                "need owner confirmation, quarantined tail and a resolved lease",
            ));
        }
        if self
            .home_authority
            .last_fence
            .is_some_and(|old| at < old.until)
        {
            return Err(unproved("a witnessed Home lease is still in force"));
        }
        Ok(ManualTakeoverConfirmation {
            confirmed_by_owner,
            partition_safety_proved: false,
            reason: "Owner confirmed after gap and quarantine; partition safety is unproved".into(),
        })
    }
}

// --- The plain values that are compared ---------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Account {
    pub provider: String,
    pub account: String,
    pub aliases: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum State {
    /// Reserved, and its request never left.
    Reserved,
    /// Its request may have left: nobody sends it again.
    Sent,
    /// The book says it ended at this cost. Only a provider's bill credits the rest.
    Ended { spent: u64 },
    /// It surely never left and holds nothing.
    Returned,
}

/// One operation of a book.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Booking {
    /// The lasting name of who numbered the operation, and the number. Both outlive the page, the
    /// cut, the day, the alias and the issuer it is told by.
    pub source: String,
    pub operation: String,
    pub effect: Id,
    pub provider: String,
    pub account: String,
    /// Who it is attributed to. With none the Owner alone reads it.
    pub person: Option<Id>,
    pub parents: Vec<Id>,
    /// The policy act it was admitted under.
    pub policy: Id,
    /// The provider's own ids of what ran for it.
    pub resources: Vec<String>,
    /// What it may cost at most.
    pub reserved: u64,
    pub at: Moment,
    /// When its lease ran out. That gives nothing back.
    pub expires: Option<Moment>,
    /// It occupies a slot of its account while it is open.
    pub job: bool,
    /// The hold it stands on in the book that tells of it.
    pub hold: Option<HoldId>,
    /// No book reserved it: the provider alone told of it.
    pub outside: bool,
    pub state: State,
}

/// The last book of the writer that is shut out.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CutProof {
    pub line: LineId,
    /// The epoch that writer wrote at.
    pub epoch: u64,
    pub at: Moment,
    pub payer: Id,
    pub unit: Unit,
    pub accounts: Vec<Account>,
    /// How many operations the book ever had.
    pub mark: u64,
    pub bookings: Vec<Booking>,
    /// The digest of all of the above.
    pub head: Id,
}

/// A billing interval of a signed policy, half-open, in the provider's time.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Period {
    pub label: String,
    pub from: Moment,
    pub until: Moment,
    pub policy: Id,
    pub revision: u64,
}

/// One line of a provider's bill.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Charge {
    /// The provider's own lasting id of this line.
    pub event: String,
    pub resource: String,
    pub account: String,
    /// When the use was, not when it was billed.
    pub from: Moment,
    pub until: Moment,
    pub amount: u64,
    /// The provider bills this resource no more.
    pub terminal: bool,
    /// How the provider splits the amount over billing intervals, where it says so.
    pub shares: Vec<Share>,
}

/// What still runs at the provider.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Live {
    pub resource: String,
    pub account: String,
    pub since: Moment,
    pub accrued: u64,
    /// What it can cost at most in all, where the provider holds it to that.
    pub bound: Option<u64>,
}

/// All that one provider billed and still runs for the accounts of a scope.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Part {
    /// The provider's lasting name as the one who numbers its bill.
    pub source: String,
    pub provider: String,
    /// It is complete for use in this half-open time.
    pub from: Moment,
    pub until: Moment,
    /// When the provider made it.
    pub at: Moment,
    /// How many charges and live resources it has.
    pub mark: u64,
    /// The authenticated document it was read from.
    pub evidence: Id,
    pub periods: Vec<Period>,
    pub charges: Vec<Charge>,
    pub live: Vec<Live>,
    /// The digest of all of the above.
    pub digest: Id,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Statement {
    pub parts: Vec<Part>,
}

fn digest<T: Serialize>(tag: &[u8], value: &T) -> Id {
    let bytes = postcard::to_allocvec(value).expect("a plain value is written in memory");
    Id::of(PURPOSE, &[tag, &bytes])
}

impl CutProof {
    /// The digest that the head of this book has to be.
    pub fn digest(&self) -> Id {
        let of = (&self.line, self.epoch, self.at, &self.payer, &self.unit);
        digest(b"cut", &(of, &self.accounts, self.mark, &self.bookings))
    }
    /// The same book with its mark and head made from what it holds.
    pub fn sealed(mut self) -> CutProof {
        self.mark = self.bookings.len() as u64;
        self.head = self.digest();
        self
    }
}

impl Part {
    pub fn digest(&self) -> Id {
        let of = (&self.source, &self.provider, self.from, self.until, self.at);
        let has = (self.mark, &self.evidence, &self.periods);
        digest(b"part", &(of, has, &self.charges, &self.live))
    }
    /// The same part with its digest made from what it holds. The mark is the provider's word.
    pub fn sealed(mut self) -> Part {
        self.digest = self.digest();
        self
    }
}

/// The two documents a book is switched by, as one id.
fn cut_id(proof: &CutProof, statement: &Statement) -> Id {
    let parts: Vec<Id> = statement.parts.iter().map(|p| p.digest).collect();
    digest(b"both", &(proof.head, parts))
}

// --- This issuer's own book, read whole ---------------------------------------------------------

/// Every page of the spend history of one line, and its count over every generation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScopedSpend {
    line: LineRow,
    count: LineCount,
    entries: BTreeMap<ReceiptId, SpendEntry>,
}

/// An operation as its receipts tell it.
#[derive(Clone, Debug, Default)]
struct Own {
    provider: String,
    account: String,
    hold: Option<(HoldId, u32)>,
    amount: u64,
    spent: u64,
    ended: bool,
    returned: bool,
    corrected: u32,
    resolved: u32,
}

impl ScopedSpend {
    /// Reads every page of `periods` to its end before anything is added up. `page` answers one
    /// `line.spend` as the reader is shown it.
    pub fn read(
        seen: LineSeen,
        periods: &[(Moment, Moment)],
        mut page: impl FnMut(&SpendAsk) -> Result<SpendPage, Refusal>,
    ) -> Result<ScopedSpend, Refusal> {
        let line = seen.line.line;
        let mut entries = BTreeMap::new();
        for (from, to) in periods.iter().copied().collect::<BTreeSet<_>>() {
            let mut ask = SpendAsk {
                line,
                from,
                to,
                under: None,
                after: None,
                size: PAGE,
            };
            loop {
                let told = page(&ask)?;
                for entry in told.entries {
                    if entry.line != line || entries.insert(entry.receipt, entry).is_some() {
                        return Err(differs(
                            "a page of the spend history is not this line's own",
                        ));
                    }
                }
                match told.next {
                    Some(next) if ask.after.as_ref() != Some(&next) => ask.after = Some(next),
                    Some(_) => return Err(differs("the spend history does not go on")),
                    None => break,
                }
            }
        }
        let count = LineCount {
            held: seen.held,
            spent: seen.spent,
        };
        Ok(ScopedSpend {
            line: seen.line,
            count,
            entries,
        })
    }

    fn here(view: &dyn View, line: &LineId) -> Result<ScopedSpend, Refusal> {
        let row = core_line::read_line(view, line).ok_or_else(|| differs("no such line here"))?;
        let facts = meter::facts(view, line)?;
        Ok(ScopedSpend {
            line: row,
            count: core_line::read_line_count(view, line)?,
            entries: facts.into_iter().map(|e| (e.receipt, e)).collect(),
        })
    }

    fn digest(&self) -> Id {
        let count = (self.count.held, self.count.spent);
        let receipts: Vec<&ReceiptId> = self.entries.keys().collect();
        digest(
            b"book",
            &(self.line.line, self.line.generation, count, receipts),
        )
    }

    fn operations(&self) -> BTreeMap<Id, Own> {
        let mut all: BTreeMap<Id, Own> = BTreeMap::new();
        for e in self.entries.values() {
            let own = all.entry(e.effect).or_default();
            // A take that was given back may be taken again under the same hold.
            if own.hold.is_none_or(|(_, take)| take < e.take) {
                *own = Own {
                    provider: e.provider.clone(),
                    account: e.account.clone(),
                    hold: Some((e.hold, e.take)),
                    amount: e.amount,
                    ..Own::default()
                };
            } else if own.hold.is_some_and(|(_, take)| take > e.take) {
                continue;
            }
            own.spent = own.spent.saturating_add(e.charged);
            match e.transition {
                Transition::Returned => (own.ended, own.returned) = (true, true),
                Transition::Settled => own.ended = true,
                Transition::Adjusted => own.corrected += 1,
                Transition::Resolved => own.resolved += 1,
                _ => {}
            }
        }
        all
    }
}

// --- The comparison -----------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Finding {
    /// Another line, payer or unit.
    Scope,
    Corrupt,
    /// A high-water mark, a provider or a time that is not covered.
    Incomplete,
    /// It ends before the old writer was shut out.
    Stale,
    /// No signed billing interval has the use.
    Unverified,
    /// Work begun after the old writer was shut out.
    SecondWriter,
    UnknownAccount,
    UnknownOperation,
    /// Booked, and told by nobody else.
    Missing,
    /// The same operation under another account.
    Changed,
    Amount,
    /// The line's count over every generation is not what its receipts add up to.
    Count,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Difference {
    pub provider: String,
    pub account: String,
    /// The operation, the resource, the event or the document.
    pub what: String,
    pub found: Finding,
    pub here: Option<u64>,
    pub there: Option<u64>,
}

/// What was compared and agrees. Only [`readback`] makes one, and only where nothing differs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frontier {
    line: LineId,
    generation: u64,
    sealed: Sealed,
    cut: Id,
    book: Id,
    count: LineCount,
    /// The open operations, and whether both books say that nothing of one ever left.
    open: BTreeMap<Id, bool>,
    suspended: BTreeSet<Id>,
    /// What the old book has on the line itself, with no operation here that accounts for it.
    ordinary: BTreeMap<HoldId, Counted>,
}

impl Frontier {
    pub fn line(&self) -> LineId {
        self.line
    }
    pub fn generation(&self) -> u64 {
        self.generation
    }
    pub fn sealed(&self) -> Sealed {
        self.sealed
    }
    /// Held and spent over every generation, as both sides have it.
    pub fn count(&self) -> LineCount {
        self.count
    }
    pub fn open(&self) -> impl Iterator<Item = &Id> {
        self.open.keys()
    }
    /// Operations that cost more than was reserved and wait for the Owner's resolution.
    pub fn suspended(&self) -> impl Iterator<Item = &Id> {
        self.suspended.iter()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Readback {
    pub frontier: Option<Frontier>,
    /// By provider, account and what differs. One is enough to block the scope.
    pub differences: Vec<Difference>,
}

#[derive(Default)]
struct Found(Vec<Difference>);

impl Found {
    fn say(&mut self, found: Finding, (provider, account): (&str, &str), what: &str) {
        self.numbers(found, (provider, account), what, None, None);
    }
    fn numbers(
        &mut self,
        found: Finding,
        (provider, account): (&str, &str),
        what: &str,
        here: Option<u64>,
        there: Option<u64>,
    ) {
        self.0.push(Difference {
            provider: provider.to_owned(),
            account: account.to_owned(),
            what: what.to_owned(),
            found,
            here,
            there,
        });
    }
}

/// How an operation stands after the book and the bill are joined.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Bill {
    /// All of this may still be charged.
    Open(u64),
    Spent(u64),
    Returned,
}

/// One operation, joined: its booking, its bill and its original effect.
struct Entry {
    booking: Booking,
    bill: Bill,
    /// The operation itself first, then each line of its bill.
    events: Vec<Event>,
    period: Period,
    from: Moment,
    until: Option<Moment>,
    shares: Vec<Share>,
}

/// What a hold counts for on its line: its take, its amount and, once it ended, its cost.
type Counted = (u32, u64, Option<u64>);

struct Event {
    source: String,
    name: String,
    digest: Id,
    from: Moment,
    until: Option<Moment>,
}

impl Event {
    fn id(&self) -> EventId {
        EventId::at(&self.source, &self.name)
    }
}

impl Entry {
    fn unsent(&self) -> bool {
        self.booking.state == State::Reserved && self.booking.resources.is_empty()
    }
    fn scope(&self) -> (&str, &str) {
        (&self.booking.provider, &self.booking.account)
    }
    /// What the book has on the line itself, where this is ordinary work that holds or cost anything.
    fn counted(&self) -> Option<(HoldId, Counted)> {
        let (hold, take) = self.booking.ordinary()?;
        let paid = match self.bill {
            Bill::Returned | Bill::Spent(0) => return None,
            Bill::Open(_) => None,
            Bill::Spent(paid) => Some(paid),
        };
        Some((hold, (take, self.booking.reserved, paid)))
    }
    /// What proves the money: the provider's last line about it, else the booking itself.
    fn evidence(&self) -> Id {
        self.events.last().map_or(self.booking.effect, |e| e.id().0)
    }
    fn attested(&self) -> Attested {
        Attested {
            imported: true,
            nobody: self.booking.person.is_none(),
            resources: self.booking.resources.clone(),
            from: self.from,
            until: self.until,
            shares: self.shares.clone(),
        }
    }
}

impl Booking {
    /// What stands on a line with no operation of its issuer's record: the hold of ordinary work or
    /// a charge by hand. No provider's bill names it, so its row is all there is to tell, and every
    /// issuer tells it alike.
    fn of_row(row: &HoldRow, at: Moment) -> Booking {
        Booking {
            source: LINE_SOURCE.to_owned(),
            operation: format!("{}/{}", row.hold.0.to_hex(), row.take),
            effect: digest(b"hold", &(row.hold, row.take)),
            provider: String::new(),
            account: String::new(),
            person: None,
            parents: vec![],
            policy: row.held_for.id(),
            resources: vec![],
            reserved: row.amount,
            at,
            expires: None,
            job: false,
            hold: Some(row.hold),
            outside: false,
            state: state_of(row),
        }
    }
    /// The hold and the take of the ordinary work it tells of. It has none if it says anything that
    /// [`Booking::of_row`] does not: only its amount, its time and its end are its own.
    fn ordinary(&self) -> Option<(HoldId, u32)> {
        let (_, take) = self.operation.rsplit_once('/')?;
        let (act, take) = (self.policy, take.parse().ok()?);
        let hold = HeldFor::Act(act).hold_id();
        let plain = self.source == LINE_SOURCE
            && self.operation == format!("{}/{take}", hold.0.to_hex())
            && self.effect == digest(b"hold", &(hold, take))
            && (self.provider.as_str(), self.account.as_str()) == ("", "")
            && (self.person, self.expires) == (None, None)
            && self.hold.is_none_or(|told| told == hold)
            && (self.job, self.outside) == (false, false)
            && self.parents.is_empty()
            && self.resources.is_empty();
        plain.then_some((hold, take))
    }
    /// What may never change under the operation's id, whoever tells of it. A resource nobody
    /// booked has no reservation and no policy of its own that could.
    fn identity(&self) -> Id {
        let admitted = (!self.outside).then_some((self.reserved, &self.policy));
        let who = (&self.person, &self.parents);
        digest(
            b"booking",
            &(&self.effect, &self.provider, &self.account, who, admitted),
        )
    }
    /// What another writer has to have of it too: the same operation with the same cost or, while
    /// it is open, the same exposure. An operation that holds and cost nothing is none.
    fn standing(&self) -> Option<(Id, Id, Option<u64>, BTreeSet<&String>)> {
        let spent = match self.state {
            State::Returned => return None,
            State::Ended { spent } => Some(spent),
            State::Reserved | State::Sent => None,
        };
        Some((
            self.effect,
            self.identity(),
            spent,
            self.resources.iter().collect(),
        ))
    }
    fn event(&self) -> Event {
        Event {
            source: self.source.clone(),
            name: self.operation.clone(),
            digest: self.identity(),
            from: self.at,
            until: None,
        }
    }
}

/// The lines of one resource on a provider's bill.
#[derive(Default)]
struct Billed<'a> {
    account: String,
    charges: Vec<&'a Charge>,
    live: Option<&'a Live>,
}

impl Billed<'_> {
    fn total(&self) -> u64 {
        self.charges
            .iter()
            .fold(0, |n, c| n.saturating_add(c.amount))
    }
    fn terminal(&self) -> bool {
        self.live.is_none() && self.charges.iter().any(|c| c.terminal)
    }
    fn begun(&self) -> Option<Moment> {
        let charged = self.charges.iter().map(|c| c.from);
        charged.chain(self.live.map(|l| l.since)).min()
    }
    /// What it can cost at most as far as the provider says; none where nothing holds it.
    fn most(&self) -> Option<u64> {
        let live = self.live?;
        Some(live.bound?.max(live.accrued).max(self.total()))
    }
}

struct Joining<'a> {
    names: BTreeMap<(&'a str, &'a str), &'a Account>,
    parts: BTreeMap<&'a str, &'a Part>,
    bills: BTreeMap<(&'a str, &'a str), Billed<'a>>,
    found: Found,
    entries: Vec<Entry>,
}

/// Joins the old book with the bills, by the provider's id of what ran and then by the original
/// effect. Nothing is credited that only one of them tells.
fn join(proof: &CutProof, statement: &Statement) -> (Vec<Entry>, Vec<Difference>) {
    let mut joining = Joining {
        names: BTreeMap::new(),
        parts: BTreeMap::new(),
        bills: BTreeMap::new(),
        found: Found::default(),
        entries: Vec::new(),
    };
    joining.book(proof);
    for part in &statement.parts {
        joining.part(proof, part);
    }
    for account in &proof.accounts {
        if !joining.parts.contains_key(account.provider.as_str()) {
            let of = (account.provider.as_str(), account.account.as_str());
            joining.found.say(Finding::Incomplete, of, "statement");
        }
    }
    joining.bookings(proof);
    joining.outside(proof);
    joining.entries.sort_by_key(|e| (e.from, e.booking.effect));
    (joining.entries, joining.found.0)
}

impl<'a> Joining<'a> {
    fn book(&mut self, proof: &'a CutProof) {
        if proof.digest() != proof.head {
            self.found.say(Finding::Corrupt, ("", ""), "cut");
        }
        if proof.mark != proof.bookings.len() as u64 {
            let (has, says) = (Some(proof.bookings.len() as u64), Some(proof.mark));
            self.found
                .numbers(Finding::Incomplete, ("", ""), "cut", has, says);
        }
        for account in &proof.accounts {
            for name in std::iter::once(&account.account).chain(&account.aliases) {
                let of = (account.provider.as_str(), name.as_str());
                if self.names.insert(of, account).is_some_and(|a| a != account) {
                    self.found.say(Finding::Corrupt, of, "alias");
                }
            }
        }
    }

    fn part(&mut self, proof: &CutProof, part: &'a Part) {
        let of = (part.provider.as_str(), "");
        if !proof.accounts.iter().any(|a| a.provider == part.provider) {
            self.found.say(Finding::UnknownAccount, of, "statement");
        }
        let shaped = part.from < part.until && part.until <= part.at;
        let whole = part.periods.iter().all(|p| p.from < p.until);
        if part.digest() != part.digest
            || !shaped
            || !whole
            || self.parts.insert(&part.provider, part).is_some()
        {
            self.found.say(Finding::Corrupt, of, "statement");
        }
        let has = (part.charges.len() + part.live.len()) as u64;
        if part.mark != has {
            let (has, says) = (Some(has), Some(part.mark));
            self.found
                .numbers(Finding::Incomplete, of, "statement", has, says);
        }
        if part.until < proof.at {
            self.found.say(Finding::Stale, of, "statement");
        }
        let mine = |b: &&Booking| b.provider == part.provider;
        if proof.bookings.iter().filter(mine).any(|b| b.at < part.from) {
            self.found.say(Finding::Incomplete, of, "statement");
        }
        let mut events = BTreeSet::new();
        for charge in &part.charges {
            let shared = charge
                .shares
                .iter()
                .try_fold(0u64, |n, s| n.checked_add(s.amount));
            let split = charge.shares.is_empty() || shared == Some(charge.amount);
            let ordered = charge.from <= charge.until && charge.until <= part.until;
            let fits = charge.shares.iter().all(|s| s.from < s.until);
            if !events.insert(&charge.event) || !split || !ordered || !fits {
                self.found.say(
                    Finding::Corrupt,
                    (&part.provider, &charge.account),
                    &charge.event,
                );
            }
            if let Some(bill) = self.bill(part, &charge.account, &charge.resource) {
                let again = charge.terminal && bill.charges.iter().any(|c| c.terminal);
                bill.charges.push(charge);
                if again {
                    let of = (part.provider.as_str(), charge.account.as_str());
                    self.found.say(Finding::Corrupt, of, &charge.event);
                }
            }
        }
        for live in &part.live {
            let of = (part.provider.as_str(), live.account.as_str());
            if let Some(bill) = self.bill(part, &live.account, &live.resource) {
                let over = bill.charges.iter().any(|c| c.terminal);
                if bill.live.replace(live).is_some() || over {
                    self.found.say(Finding::Corrupt, of, &live.resource);
                }
            }
        }
    }

    /// The lines of one resource, under its account's own name whatever alias the bill used.
    fn bill(
        &mut self,
        part: &'a Part,
        account: &'a str,
        resource: &'a str,
    ) -> Option<&mut Billed<'a>> {
        let provider = part.provider.as_str();
        let Some(known) = self.names.get(&(provider, account)) else {
            self.found
                .say(Finding::UnknownAccount, (provider, account), resource);
            return None;
        };
        let bill = self.bills.entry((provider, resource)).or_default();
        if !bill.account.is_empty() && bill.account != known.account {
            self.found
                .say(Finding::Corrupt, (provider, account), resource);
        }
        bill.account.clone_from(&known.account);
        Some(bill)
    }

    fn bookings(&mut self, proof: &'a CutProof) {
        let (mut effects, mut names) = (BTreeSet::new(), BTreeSet::new());
        for booking in &proof.bookings {
            let of = (booking.provider.as_str(), booking.account.as_str());
            // With nothing reserved it can only be one that cost nothing and is over.
            let over = matches!(booking.state, State::Returned | State::Ended { spent: 0 });
            if !effects.insert(booking.effect)
                || !names.insert((&booking.source, &booking.operation))
                || (booking.reserved == 0 && !over)
            {
                self.found.say(Finding::Corrupt, of, &booking.operation);
            }
            if booking.source == LINE_SOURCE {
                self.on_the_line(booking);
                continue;
            }
            let Some(known) = self.names.get(&of) else {
                self.found
                    .say(Finding::UnknownAccount, of, &booking.operation);
                continue;
            };
            let mut booking = booking.clone();
            booking.account.clone_from(&known.account);
            let mut billed = Vec::new();
            for resource in &booking.resources {
                let key = (of.0, resource.as_str());
                let key = self.bills.keys().find(|k| **k == key).copied();
                match key.and_then(|k| self.bills.remove(&k)) {
                    Some(bill) if bill.account == booking.account => billed.push(bill),
                    Some(_) => self.found.say(Finding::Changed, of, resource),
                    None => self.found.say(Finding::Missing, of, resource),
                }
            }
            if matches!(booking.state, State::Ended { .. }) && booking.resources.is_empty() {
                // It cost something, and names nothing a bill could be found by.
                self.found.say(Finding::Missing, of, &booking.operation);
            }
            self.entry(booking, &billed);
        }
    }

    /// What stands on the line itself has no provider, so the book alone says what it holds or cost.
    fn on_the_line(&mut self, booking: &Booking) {
        let bill = match booking.state {
            State::Sent => Some(Bill::Open(booking.reserved)),
            State::Ended { spent } if spent <= booking.reserved => Some(Bill::Spent(spent)),
            State::Returned => Some(Bill::Returned),
            State::Reserved | State::Ended { .. } => None,
        };
        let Some(bill) = bill.filter(|_| booking.ordinary().is_some()) else {
            let of = (booking.provider.as_str(), booking.account.as_str());
            self.found.say(Finding::Corrupt, of, &booking.operation);
            return;
        };
        self.entries.push(Entry {
            booking: booking.clone(),
            bill,
            events: vec![booking.event()],
            // No signed interval is about it, so it stands in all of them.
            period: Period {
                label: LINE_SOURCE.to_owned(),
                from: Moment(0),
                until: Moment(u64::MAX),
                policy: booking.policy,
                revision: 0,
            },
            from: booking.at,
            until: matches!(bill, Bill::Spent(_)).then_some(booking.at),
            shares: vec![],
        });
    }

    /// What the bills have and no book does.
    fn outside(&mut self, proof: &CutProof) {
        for ((provider, resource), bill) in std::mem::take(&mut self.bills) {
            let account = bill.account.clone();
            let of = (provider, account.as_str());
            let Some(part) = self.parts.get(provider).copied() else {
                continue;
            };
            let begun = bill.begun().unwrap_or(part.from);
            if begun >= proof.at {
                self.found.say(Finding::SecondWriter, of, resource);
                continue;
            }
            let ended = bill.terminal().then(|| bill.total());
            let Some(reserved) = ended.or_else(|| bill.most()) else {
                self.found.say(Finding::UnknownOperation, of, resource);
                continue;
            };
            let state = ended.map_or(State::Sent, |spent| State::Ended { spent });
            let booking = Booking {
                source: format!("{}#resource", part.source),
                operation: resource.to_owned(),
                effect: digest(b"outside", &(&part.source, resource)),
                provider: provider.to_owned(),
                account: account.clone(),
                person: None,
                parents: vec![],
                policy: part.evidence,
                resources: vec![resource.to_owned()],
                reserved,
                at: begun,
                expires: None,
                job: bill.live.is_some(),
                hold: None,
                outside: true,
                state,
            };
            self.entry(booking, &[bill]);
        }
    }

    fn entry(&mut self, booking: Booking, billed: &[Billed<'a>]) {
        let Some(part) = self.parts.get(booking.provider.as_str()).copied() else {
            return;
        };
        let begun = billed.iter().filter_map(Billed::begun).min();
        let from = begun.unwrap_or(booking.at);
        let total = billed.iter().fold(0u64, |n, b| n.saturating_add(b.total()));
        let ended = !billed.is_empty()
            && billed.len() == booking.resources.len()
            && billed.iter().all(Billed::terminal);
        let bill = match booking.state {
            _ if ended => Bill::Spent(total),
            State::Returned if booking.resources.is_empty() => Bill::Returned,
            _ => {
                // Until the provider's last line all of the reservation stays out. A bill that is
                // past it already is one nobody can say the end of.
                let told = billed.iter().fold(0u64, |n, b| {
                    n.saturating_add(b.live.map_or(0, |l| l.accrued).max(b.total()))
                });
                if told > booking.reserved {
                    let of = (booking.provider.as_str(), booking.account.as_str());
                    let (here, there) = (Some(booking.reserved), Some(told));
                    self.found
                        .numbers(Finding::Amount, of, &booking.operation, here, there);
                }
                Bill::Open(booking.reserved)
            }
        };
        if booking.reserved == 0 && !booking.outside && matches!(bill, Bill::Spent(1..)) {
            // What was reserved is part of its identity, and no book can tell a cost over nothing.
            let of = (booking.provider.as_str(), booking.account.as_str());
            let (here, there) = (Some(0), Some(total));
            self.found
                .numbers(Finding::Amount, of, &booking.operation, here, there);
        }
        // The provider's last line about it proves it, in whatever order a page has them.
        let mut charges: Vec<&Charge> = billed.iter().flat_map(|b| b.charges.clone()).collect();
        charges.sort_by_key(|c| (c.terminal, c.until, &c.event));
        let mut events = vec![booking.event()];
        let mut shares = Vec::new();
        for charge in &charges {
            let of = (&charge.resource, &booking.account);
            let when = (charge.from, charge.until, charge.terminal);
            events.push(Event {
                source: part.source.clone(),
                name: charge.event.clone(),
                digest: digest(b"charge", &(of, when, charge.amount, &charge.shares)),
                from: charge.from,
                until: Some(charge.until),
            });
            if charge.shares.is_empty() {
                // The use the provider bills is its own word on when that part was.
                shares.push(Share {
                    from: charge.from,
                    until: Moment(charge.until.0.max(charge.from.0.saturating_add(1))),
                    amount: charge.amount,
                });
            }
            shares.extend(charge.shares.iter().copied());
        }
        let last = charges.iter().map(|c| c.until).max();
        let holds = |p: &&Period| p.from <= from && from < p.until;
        let window = part.periods.iter().filter(holds);
        let period = window.min_by_key(|p| (p.until.0 - p.from.0, p.label.clone()));
        let period = period.cloned().unwrap_or_else(|| {
            let of = (booking.provider.as_str(), booking.account.as_str());
            self.found.say(Finding::Unverified, of, &booking.operation);
            Period {
                label: part.source.clone(),
                from: part.from,
                until: part.until,
                policy: part.evidence,
                revision: 0,
            }
        });
        self.entries.push(Entry {
            until: last.filter(|_| matches!(bill, Bill::Spent(_))),
            booking,
            bill,
            events,
            period,
            from,
            shares,
        });
    }
}

/// Compares the last book of the writer that is shut out, the providers' full statement and every
/// page of this issuer's own book. Where they agree about every operation, live and ended, and
/// about the count over every generation, it gives the frontier a book may be opened from; else it
/// says what differs, and that scope stays blocked. It changes nothing.
///
/// The spend history has no page for ordinary work, so here its holds only have to add up to the
/// count; [`Gate::open_book`] compares the rows themselves.
pub fn readback(proof: &CutProof, statement: &Statement, spend: &ScopedSpend) -> Readback {
    let (entries, differences) = join(proof, statement);
    let mut found = Found(differences);
    let line = &spend.line;
    if (line.line, line.payer, &line.unit) != (proof.line, proof.payer, &proof.unit) {
        found.say(Finding::Scope, ("", ""), "line");
    }
    let mut own = spend.operations();
    let (mut open, mut suspended) = (BTreeMap::new(), BTreeSet::new());
    let mut ordinary = BTreeMap::new();
    let mut added = LineCount::default();
    for own in own.values().filter(|o| !o.ended) {
        added.held = added.held.saturating_add(own.amount);
    }
    for own in own.values() {
        added.spent = added.spent.saturating_add(own.spent);
    }
    for entry in &entries {
        let what = entry.booking.operation.as_str();
        let Some(ours) = own.remove(&entry.booking.effect) else {
            if let Some((hold, counted)) = entry.counted() {
                let (_, amount, paid) = counted;
                match paid {
                    Some(paid) => added.spent = added.spent.saturating_add(paid),
                    None => {
                        added.held = added.held.saturating_add(amount);
                        open.insert(entry.booking.effect, false);
                    }
                }
                ordinary.insert(hold, counted);
            } else if entry.bill != Bill::Returned && entry.booking.ordinary().is_none() {
                found.say(Finding::Missing, entry.scope(), what);
            }
            continue;
        };
        if (ours.provider.as_str(), ours.account.as_str()) != entry.scope() {
            found.say(Finding::Changed, entry.scope(), what);
        }
        let (here, there, agree) = match entry.bill {
            // A hold may be larger than the provider's newest bound, never smaller.
            Bill::Open(most) => (ours.amount, most, !ours.ended && ours.amount >= most),
            Bill::Spent(paid) => {
                let agree = ours.ended && !ours.returned && ours.spent == paid;
                (ours.spent, paid, agree)
            }
            Bill::Returned => (ours.spent, 0, ours.returned),
        };
        if !agree {
            found.numbers(
                Finding::Amount,
                entry.scope(),
                what,
                Some(here),
                Some(there),
            );
        }
        if !ours.ended {
            open.insert(entry.booking.effect, entry.unsent());
        }
        if ours.corrected > ours.resolved {
            suspended.insert(entry.booking.effect);
        }
    }
    for (effect, ours) in &own {
        let of = (ours.provider.as_str(), ours.account.as_str());
        found.say(Finding::UnknownOperation, of, &effect.to_hex());
    }
    if added != spend.count {
        let sum = |c: LineCount| c.held.checked_add(c.spent);
        let (here, there) = (sum(added), sum(spend.count));
        found.numbers(Finding::Count, ("", ""), "line", here, there);
    }
    let mut differences = found.0;
    differences.sort();
    differences.dedup();
    let frontier = differences.is_empty().then(|| Frontier {
        line: proof.line,
        generation: line.generation,
        sealed: proof.seal(),
        cut: cut_id(proof, statement),
        book: spend.digest(),
        count: spend.count,
        open,
        suspended,
        ordinary,
    });
    Readback {
        frontier,
        differences,
    }
}

impl CutProof {
    /// What the authority outside has to say of this book for it to be the last one.
    pub fn seal(&self) -> Sealed {
        Sealed {
            epoch: self.epoch,
            head: self.head,
            at: self.at,
        }
    }
}

// --- The one decision ---------------------------------------------------------------------------

/// What this open Gate compared and opened. Memory only: nothing that is stored can say it.
#[derive(Default)]
pub(crate) struct Cleared(BTreeMap<LineId, Clearance>);

struct Clearance {
    frontier: Frontier,
    epoch: u64,
    /// The takes that were open then and nobody adopted: they are drained, never sent.
    muted: BTreeSet<(HoldId, u32)>,
}

impl Cleared {
    /// Forgets every clearance: after rows of another copy came in, nothing compared stands.
    pub(crate) fn forget(&mut self) {
        self.0.clear();
    }
}

fn unproved(why: &'static str) -> Refusal {
    Refusal::new(words::UNPROVED, why)
}
fn differs(why: &'static str) -> Refusal {
    Refusal::new(words::DIFFERS, why)
}

/// The newest proof from outside about a line, if it stands at this moment.
fn proof_now(gate: &Gate, line: &LineId, now: Moment) -> Result<Fence, Refusal> {
    let port = gate.ports.book_authority.as_ref();
    let fence = port.and_then(|a| a.fence(line));
    fence
        .filter(|f| f.line == *line && f.from <= now && now < f.until && f.sealed.epoch < f.epoch)
        .ok_or_else(|| unproved("no proof that stands now says who writes the line's book"))
}

/// Whether this Gate may write anything new on the line, in one decision: the fresh proof, the
/// generation, the open book and the compared frontier. A line no switch is about is as it was.
fn cleared<'a>(
    gate: &'a Gate,
    view: &dyn View,
    line: &LineRow,
    now: Moment,
) -> Result<Option<&'a Clearance>, Refusal> {
    let id = &line.line;
    let book = core_line::read_book(view, id)?;
    let managed = gate
        .ports
        .book_authority
        .as_ref()
        .is_some_and(|a| a.manages(id));
    if !managed && book.is_none() {
        return Ok(None);
    }
    let frozen = || {
        Refusal::new(
            words::FROZEN,
            "the line's book was not compared and opened here since this Gate opened",
        )
    };
    let clear = gate.cleared.0.get(id).ok_or_else(frozen)?;
    let stands = book.is_some_and(|b| {
        (b.stage, b.epoch, b.generation) == (BookStage::Open, clear.epoch, line.generation)
    });
    if !stands || clear.frontier.generation != line.generation {
        return Err(frozen());
    }
    let fence = proof_now(gate, id, now)?;
    if (fence.epoch, fence.writer, fence.sealed)
        != (clear.epoch, Some(gate.book_writer()), clear.frontier.sealed)
    {
        return Err(unproved(
            "another writer or another epoch holds the line's book",
        ));
    }
    Ok(Some(clear))
}

/// Judged before anything new is held.
pub(crate) fn admits(
    gate: &Gate,
    view: &dyn View,
    line: &LineRow,
    now: Moment,
) -> Result<(), Refusal> {
    cleared(gate, view, line, now).map(|_| ())
}

/// Judged again right before a request leaves on a hold it already has. A request that holds
/// nothing passes: a stop is never kept back.
pub(crate) fn dispatches(
    gate: &Gate,
    view: &dyn View,
    hold: Option<HoldId>,
    now: Moment,
) -> Result<(), Refusal> {
    let Some(row) = hold.and_then(|h| core_line::read_hold_row(view, &h)) else {
        return Ok(());
    };
    let line = core_line::read_line(view, &row.line).ok_or_else(|| differs("no such line here"))?;
    let clear = cleared(gate, view, &line, now)?;
    if clear.is_some_and(|c| c.muted.contains(&(row.hold, row.take))) {
        return Err(Refusal::new(
            words::MUTED,
            "the work was open at the switch and was not adopted: it is drained, not sent",
        ));
    }
    Ok(())
}

/// What the operations of an account take of one billing interval.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Usage {
    pub provider: String,
    pub account: String,
    pub held: u64,
    pub spent: u64,
}

impl Gate {
    /// This open Gate as the one writer of a book. Another machine, a copy and the next open of
    /// this very folder are each another one, so a proof for one is a proof for no other.
    pub fn book_writer(&self) -> Id {
        digest(b"writer", &(self.machine, self.boot))
    }

    /// The intervals the spend history of a line is kept under: the pages to read for it.
    pub fn book_periods(&self, line: &LineId) -> Result<Vec<(Moment, Moment)>, Refusal> {
        let periods = meter::intervals(&self.store.snapshot(), line)?;
        Ok(periods.into_iter().collect())
    }

    /// What one billing interval holds and spent, by provider and account. Each interval is a
    /// reading of its own: two that overlap are never added up.
    pub fn book_usage(
        &self,
        line: &LineId,
        window: (Moment, Moment),
    ) -> Result<Vec<Usage>, Refusal> {
        let all = meter::usage(&self.store.snapshot(), line, window)?;
        let usage = |((provider, account), c): ((String, String), LineCount)| Usage {
            provider,
            account,
            held: c.held,
            spent: c.spent,
        };
        Ok(all.into_iter().map(usage).collect())
    }

    fn book_step(
        &mut self,
        (verb, call, end): (Name, CallId, ReceiptEnd),
        batch: Batch,
        times: Times,
    ) -> Result<Receipt, Refusal> {
        let me = Holder::machine(self.machine);
        let plan = crate::open::plan_of(call, verb, me, Origin::Host, end, batch);
        Ok(commit::commit_at(self, plan, times)?.receipt)
    }

    /// Freezes the book of a line: from here on nothing is held or sent on it. The clearance goes
    /// first, so that a write that fails leaves the line shut too.
    pub fn freeze_book(&mut self, line: &LineId, times: Times) -> Result<(), Refusal> {
        self.serves()?;
        self.send_fence.revoke();
        self.cleared.0.remove(line);
        let view = self.store.snapshot();
        let batch = core_line::freeze_book(&view, &effect::this_machine(self), line)?;
        if batch.wants.is_empty() {
            return Ok(());
        }
        let call = CallId(digest(b"freeze", &(line, view.seq())));
        self.book_step((VERB_FREEZE, call, ReceiptEnd::Applied), batch, times)?;
        Ok(())
    }

    /// Brings a cut in: every operation of the old book and of the providers' bills, each with its
    /// evidence in the one commit that changes its count. Nothing is written unless the proof from
    /// outside names this very book as the last one and the two documents join without a
    /// difference; nor is anything added to a line with a hold or a charge that nothing accounts
    /// for. The same cut again writes nothing and gives the receipts it gave at first.
    pub fn import_cut(
        &mut self,
        proof: &CutProof,
        statement: &Statement,
        times: Times,
    ) -> Result<Vec<ReceiptId>, Refusal> {
        self.serves()?;
        let line = proof.line;
        let fence = proof_now(self, &line, times.authority)?;
        if fence.sealed != proof.seal() {
            return Err(unproved(
                "the old writer was not shut out at the head of this book",
            ));
        }
        let late = |p: &Part| p.at > times.authority;
        let (entries, differences) = join(proof, statement);
        if let Some(first) = differences.first() {
            let why = format!("{:?}: {} {}", first.found, first.provider, first.what);
            return Err(Refusal::new(words::DIFFERS, why));
        }
        if proof.at > times.authority || statement.parts.iter().any(late) {
            return Err(differs("a document of the cut is from later than now"));
        }
        let view = self.store.snapshot();
        let row = core_line::read_line(&view, &line).ok_or_else(|| differs("no such line here"))?;
        if (row.payer, &row.unit) != (proof.payer, &proof.unit) {
            return Err(differs("the cut has another payer or unit than the line"));
        }
        let cut = cut_id(proof, statement);
        let mut owed = 0;
        for entry in &entries {
            reachable(&view, &effect::this_machine(self), line, entry)?;
            for event in &entry.events {
                match core_line::read_event(&view, &event.id())? {
                    None => owed += 1,
                    Some(e) if (e.line, e.digest) == (line, event.digest) => {}
                    Some(_) => {
                        self.send_fence.revoke();
                        self.cleared.0.remove(&line);
                        return Err(Refusal::new(
                            core_line::words::EVENT_CHANGED,
                            "an event was brought in before with other bytes",
                        ));
                    }
                }
            }
        }
        let charged = charged_before(&view, &line, &entries)?;
        let batch = core_line::begin_cut(&view, &effect::this_machine(self), &line, cut, owed)?;
        if !batch.wants.is_empty() {
            let call = CallId(digest(b"begin", &(line, cut, view.seq())));
            self.book_step((VERB_CUT, call, ReceiptEnd::Applied), batch, times)?;
        }
        let mut receipts = Vec::new();
        for entry in &entries {
            let charged = charged.get(&entry.booking.effect).copied();
            self.import_entry(&row, entry, charged, cut, times)?;
            let view = self.store.snapshot();
            for event in &entry.events {
                let landed = core_line::read_event(&view, &event.id())?;
                let landed = landed.ok_or_else(|| differs("an event of the cut did not land"))?;
                let receipt = ReceiptId(landed.receipt);
                if !receipts.contains(&receipt) {
                    receipts.push(receipt);
                }
            }
        }
        Ok(receipts)
    }

    fn import_entry(
        &mut self,
        line: &LineRow,
        entry: &Entry,
        charged: Option<Id>,
        cut: Id,
        times: Times,
    ) -> Result<(), Refusal> {
        if let Some(of) = entry.booking.ordinary() {
            return self.import_ordinary(line.line, entry, of, cut, times);
        }
        let effect = entry.booking.effect;
        let view = self.store.snapshot();
        if meter::operation(&view, effect)?.is_none() && entry.bill != Bill::Returned {
            // More than was reserved is a correction of its own, after the reservation itself; and
            // a hold that is here from the start is linked first and then closed by its bill.
            let original = original(&view, line.line, &entry.booking);
            let most = entry.booking.reserved;
            let paid = match entry.bill {
                // Nothing can be held of nothing: that comes in as paid, and its cost on top.
                Bill::Spent(paid) if original.is_none() && (paid <= most || most == 0) => {
                    Some(paid.min(most))
                }
                _ => None,
            };
            let whole = match entry.bill {
                Bill::Spent(cost) => paid == Some(cost),
                _ => true,
            };
            let events = if whole {
                &entry.events[..]
            } else {
                &entry.events[..1]
            };
            self.bring_in(line, entry, (original, paid, events), cut, times)?;
        }
        let view = self.store.snapshot();
        let own = meter::operation(&view, effect)?;
        // Every event can be here and the record still behind them: the line brought them along.
        let mut due = match (&own, entry.bill) {
            (Some(own), Bill::Spent(paid)) => own.spent != Some(paid),
            (Some(own), Bill::Returned) => own.spent.is_none(),
            _ => false,
        };
        for event in &entry.events {
            due |= core_line::read_event(&view, &event.id())?.is_none();
        }
        if !due {
            return Ok(());
        }
        let evidence = |gate: &Gate, receipt: ReceiptId| {
            let rows = rows_of(entry, &entry.events, line.line, cut, receipt);
            core_line::land(&gate.store.snapshot(), &effect::this_machine(gate), &rows)
        };
        let told = entry.attested();
        let beside = Beside {
            attested: &told,
            evidence: &evidence,
            charged: charged.is_some(),
        };
        let id = entry.evidence();
        match (own, entry.bill) {
            (Some(own), Bill::Spent(paid)) if own.spent != Some(paid) => {
                if paid > own.amount {
                    let report = Reconciliation::Excess {
                        evidence: charged.unwrap_or(id),
                        reported: paid,
                    };
                    self.reconcile_beside(&own.lease, &report, times, Some(&beside))?;
                } else {
                    let end = End::Invoiced {
                        evidence: id,
                        amount: paid,
                    };
                    self.finish_beside(&own.lease, &end, times, Some(&beside))?;
                }
            }
            (Some(own), Bill::Returned) if own.spent.is_none() => {
                let end = End::NotSent { evidence: id };
                self.finish_beside(&own.lease, &end, times, Some(&beside))?;
            }
            (own, _) => {
                let call = CallId(entry.events[0].id().0);
                let end = ReceiptEnd::OutcomeRecorded;
                let receipt = ReceiptId(commit::basis_of_next(self, &call, end));
                let mut batch = evidence(self, receipt)?;
                if own.is_some() {
                    batch = batch.and(meter::attested(&view, effect, &told)?);
                }
                self.book_step((VERB_CUT, call, end), batch, times)?;
            }
        }
        Ok(())
    }

    /// Brings ordinary work in as the very hold it has in the book. Its event lands with the last of
    /// the moves, so a book that got only part of the way still owes it and opens nothing.
    fn import_ordinary(
        &mut self,
        line: LineId,
        entry: &Entry,
        of: (HoldId, u32),
        cut: Id,
        times: Times,
    ) -> Result<(), Refusal> {
        let (call, end) = (CallId(entry.events[0].id().0), ReceiptEnd::OutcomeRecorded);
        loop {
            let view = self.store.snapshot();
            let here = effect::this_machine(self);
            let (mut batch, there) = toward(&view, &here, line, &entry.booking, of)?;
            if there {
                let receipt = ReceiptId(commit::basis_of_next(self, &call, end));
                let rows = rows_of(entry, &entry.events, line, cut, receipt);
                batch = batch.and(core_line::land(&view, &here, &rows)?);
            }
            if !batch.wants.is_empty() {
                self.book_step((VERB_CUT, call, end), batch, times)?;
            }
            if there {
                return Ok(());
            }
        }
    }

    fn bring_in(
        &mut self,
        line: &LineRow,
        entry: &Entry,
        (original, paid, events): (Option<HoldRow>, Option<u64>, &[Event]),
        cut: Id,
        times: Times,
    ) -> Result<(), Refusal> {
        let view = self.store.snapshot();
        let booking = &entry.booking;
        let event = entry.events[0].id().0;
        let call = CallId(event);
        let end = ReceiptEnd::OutcomeRecorded;
        let receipt = ReceiptId(commit::basis_of_next(self, &call, end));
        let nobody = || digest(b"nobody", &(&booking.provider, &booking.account));
        let mut attested = entry.attested();
        if paid.is_none() {
            attested.until = None;
        }
        let amount = bound(booking, original.as_ref());
        let period = &entry.period;
        let mode = if booking.job {
            // What it can cost is bounded, how long it runs is not known.
            Mode::Job {
                maximum_ms: u64::MAX,
                slots: 1,
            }
        } else {
            Mode::Measured
        };
        let op = Incoming {
            line: line.clone(),
            effect: booking.effect,
            event,
            // The last of what comes in with it: a hold that ended before its bill is linked by the
            // booking alone.
            evidence: events.last().map_or(event, |e| e.id().0),
            provider: booking.provider.clone(),
            account: booking.account.clone(),
            person: booking.person.unwrap_or_else(nobody),
            parents: booking.parents.clone(),
            mode,
            amount,
            paid,
            original,
            policy: booking.policy,
            revision: period.revision,
            period: (period.label.clone(), period.from, period.until),
            attested,
        };
        let batch = meter::bring_in(self, &view, op, receipt, times)?;
        let rows = rows_of(entry, events, line.line, cut, receipt);
        let landed = core_line::land(&view, &effect::this_machine(self), &rows)?;
        self.book_step((VERB_CUT, call, end), batch.and(landed), times)?;
        Ok(())
    }

    /// Opens a compared book for this Gate alone. `adopt` names the open operations that go on
    /// here under their own identity: only ones both books know and nothing of which ever left.
    /// Every other open one is drained. The proof, the generation, the cut that landed whole and
    /// the book as it is now are judged together, in the commit that opens it.
    pub fn open_book(
        &mut self,
        frontier: &Frontier,
        adopt: &BTreeSet<Id>,
        times: Times,
    ) -> Result<Receipt, Refusal> {
        self.serves()?;
        let line = frontier.line;
        self.send_fence.revoke();
        self.cleared.0.remove(&line);
        let fence = proof_now(self, &line, times.authority)?;
        if fence.writer != Some(self.book_writer()) || fence.sealed != frontier.sealed {
            return Err(unproved(
                "the proof names another writer or another last book",
            ));
        }
        let view = self.store.snapshot();
        let own = ScopedSpend::here(&view, &line)?;
        if own.line.generation != frontier.generation || own.digest() != frontier.book {
            return Err(differs("the book changed since it was compared"));
        }
        let mut muted = BTreeSet::new();
        let mut ordinary = BTreeMap::new();
        // Nothing here says that a request of ordinary work never left, so none of it goes on.
        for (row, _) in unmetered(&view, &line)? {
            muted.insert((row.hold, row.take));
            ordinary.extend(counted(&row).map(|counted| (row.hold, counted)));
        }
        if ordinary != frontier.ordinary {
            return Err(differs(
                "the line has other ordinary holds or charges than the book that was compared",
            ));
        }
        let mut adopted = BTreeSet::new();
        for op in meter::operations(&view, &line)? {
            if op.spent.is_some() {
                continue;
            }
            let effect = op.lease.effect;
            if !adopt.contains(&effect) {
                muted.insert((op.lease.hold, op.lease.take));
            } else if op.event.is_none() && !op.left && frontier.open.get(&effect) == Some(&true) {
                adopted.insert(effect);
            }
        }
        if adopted != *adopt {
            return Err(Refusal::new(
                words::NOT_ADOPTABLE,
                "only open work that both books know and that never left goes on here",
            ));
        }
        let here = effect::this_machine(self);
        let batch = core_line::open_book(&view, &here, &line, frontier.cut, fence.epoch)?;
        let call = CallId(digest(b"open", &(line, fence.epoch, view.seq())));
        let receipt = self.book_step((VERB_OPEN, call, ReceiptEnd::Applied), batch, times)?;
        let clear = Clearance {
            frontier: frontier.clone(),
            epoch: fence.epoch,
            muted,
        };
        self.cleared.0.insert(line, clear);
        Ok(receipt)
    }

    /// The last book of this writer, for the next one: every operation with its original identity,
    /// what is unresolved too, and every hold or charge the line has beside them. Only a frozen book
    /// is exported, and only one that came in whole and adds up to the line's count. `resources` are
    /// the provider's ids of what each effect ran as, which the host keeps.
    pub fn export_book(
        &self,
        line: &LineId,
        accounts: &[Account],
        resources: &BTreeMap<Id, Vec<String>>,
        at: Moment,
    ) -> Result<CutProof, Refusal> {
        let view = self.store.snapshot();
        let row = core_line::read_line(&view, line).ok_or_else(|| differs("no such line here"))?;
        core_line::check_issuer(&view, line, row.generation, &effect::this_machine(self))?;
        let book = core_line::read_book(&view, line)?;
        let book = book
            .filter(|b| b.stage == BookStage::Frozen)
            .ok_or_else(|| {
                Refusal::new(
                    core_line::words::BOOK_NOT_FROZEN,
                    "freeze the book before it is exported",
                )
            })?;
        if book.owed != 0 {
            return Err(Refusal::new(
                core_line::words::CUT_OWED,
                "a cut came in here in part: what is still owed is in no book of this writer",
            ));
        }
        let mut bookings = Vec::new();
        for op in meter::operations(&view, line)? {
            let ran = resources.get(&op.lease.effect);
            let booking = exported(&view, op, ran.map_or(&[], Vec::as_slice))?;
            let known =
                |a: &Account| (&a.provider, &a.account) == (&booking.provider, &booking.account);
            if !accounts.iter().any(known) {
                return Err(differs("an account of the book is not in the inventory"));
            }
            bookings.push(booking);
        }
        for (hold, at) in unmetered(&view, line)? {
            let booking = Booking::of_row(&hold, at);
            // Of a row that another issuer wrote only that issuer can say whose operation it is.
            let known = hold.generation == row.generation
                || core_line::read_event(&view, &booking.event().id())?.is_some();
            if known {
                bookings.push(booking);
            } else if counted(&hold).is_some() {
                return Err(differs(
                    "the line has a hold or a charge that this book cannot tell the origin of",
                ));
            }
        }
        if count_of(&bookings) != core_line::read_line_count(&view, line)? {
            return Err(differs("the book does not add up to the line's count"));
        }
        Ok(CutProof {
            line: *line,
            epoch: book.epoch,
            at,
            payer: row.payer,
            unit: row.unit,
            accounts: accounts.to_vec(),
            mark: 0,
            bookings,
            head: Id::of(PURPOSE, &[b"not sealed"]),
        }
        .sealed())
    }

    /// Leaves the frozen book to another writer, once its own inventory (`theirs`) has every
    /// operation, and every hold or charge beside them, as this book exported it. The authority
    /// outside has to have shut this Gate out at that export, and enables the other writer only
    /// after this.
    pub fn hand_back_book(
        &mut self,
        export: &CutProof,
        theirs: &CutProof,
        times: Times,
    ) -> Result<Receipt, Refusal> {
        self.serves()?;
        let line = export.line;
        self.send_fence.revoke();
        self.cleared.0.remove(&line);
        let ran: BTreeMap<Id, Vec<String>> = export
            .bookings
            .iter()
            .map(|b| (b.effect, b.resources.clone()))
            .collect();
        let now = self.export_book(&line, &export.accounts, &ran, export.at)?;
        if now.head != export.head {
            return Err(differs("the book changed since it was exported"));
        }
        fn standing(proof: &CutProof) -> BTreeSet<(Id, Id, Option<u64>, BTreeSet<&String>)> {
            proof
                .bookings
                .iter()
                .filter_map(Booking::standing)
                .collect()
        }
        let same = (theirs.line, theirs.payer, &theirs.unit) == (line, export.payer, &export.unit);
        if theirs.digest() != theirs.head || !same || standing(theirs) != standing(export) {
            return Err(differs(
                "the other writer's book is not the one that was exported",
            ));
        }
        let fence = proof_now(self, &line, times.authority)?;
        if fence.sealed != export.seal() || fence.writer == Some(self.book_writer()) {
            return Err(unproved(
                "this writer was not shut out at the exported book",
            ));
        }
        let view = self.store.snapshot();
        let here = effect::this_machine(self);
        let batch = core_line::hand_back_book(&view, &here, &line, export.head, fence.epoch)?;
        let call = CallId(digest(b"back", &(line, fence.epoch, view.seq())));
        self.book_step((VERB_HAND_BACK, call, ReceiptEnd::Applied), batch, times)
    }
}

/// The hold a booking stands on, where the line brought its row along from another issuer: the one
/// its book names, or the one this very operation was brought in on there. One that was given back
/// holds nothing, so nothing is linked to it.
fn original(view: &dyn View, line: LineId, booking: &Booking) -> Option<HoldRow> {
    let event = EventId::at(&booking.source, &booking.operation);
    let brought_in = HeldFor::Act(event.0).hold_id();
    let holds = booking.hold.into_iter().chain([brought_in]);
    let mut rows = holds.filter_map(|hold| core_line::read_hold_row(view, &hold));
    rows.find(|row| row.line == line && row.stage != HoldStage::GivenBack)
}

/// What the issuer's record has as the most an operation may be charged on its hold. Nobody
/// reserved a resource that the provider alone told of: where its hold came along, that says it.
fn bound(booking: &Booking, original: Option<&HoldRow>) -> u64 {
    let hold = original.filter(|_| booking.outside);
    hold.map_or(booking.reserved, |row| row.amount)
}

/// How the work of a row stands, as a book tells it.
fn state_of(row: &HoldRow) -> State {
    match row.stage {
        // The row does not say whether the request left, so it is told as one that may have.
        HoldStage::NoHold | HoldStage::Held | HoldStage::HeldOutcomeUnknown => State::Sent,
        HoldStage::Spent | HoldStage::WrittenOff => State::Ended { spent: row.charged },
        HoldStage::GivenBack => State::Returned,
    }
}

/// What a row counts for. One that holds nothing and cost nothing counts for nothing.
fn counted(row: &HoldRow) -> Option<Counted> {
    match row.stage {
        HoldStage::Held => Some((row.take, row.amount, None)),
        HoldStage::Spent if row.charged > 0 => Some((row.take, row.amount, Some(row.charged))),
        _ => None,
    }
}

/// What a book adds up to.
fn count_of(bookings: &[Booking]) -> LineCount {
    let mut count = LineCount::default();
    for booking in bookings {
        match booking.state {
            State::Reserved | State::Sent => {
                count.held = count.held.saturating_add(booking.reserved);
            }
            State::Ended { spent } => count.spent = count.spent.saturating_add(spent),
            State::Returned => {}
        }
    }
    count
}

/// The rows of a line that no operation of the issuer's record accounts for, and when each was
/// written: holds of ordinary work, charges by hand, and what another issuer metered and nobody
/// brought in here. All rows of the line have to add up to its count, so none is missed. A row of
/// nothing is no work's: use that was billed at nothing left it, and it has nothing to tell.
fn unmetered(view: &dyn View, line: &LineId) -> Result<Vec<(HoldRow, Moment)>, Refusal> {
    let mut metered = BTreeSet::new();
    for op in meter::operations(view, line)? {
        metered.insert((op.lease.hold, op.lease.take));
        metered.extend(op.excess.map(|hold| (hold, 0)));
    }
    let mut count = LineCount::default();
    let mut rows = Vec::new();
    for (_, seen) in view.scan(&core_line::TABLE_HOLD, b"") {
        let row = core_line::hold_row_of(&seen);
        let Some(row) = row.filter(|r| r.line == *line && r.amount > 0) else {
            continue;
        };
        match counted(&row) {
            Some((_, amount, None)) => count.held = count.held.saturating_add(amount),
            Some((_, _, Some(paid))) => count.spent = count.spent.saturating_add(paid),
            None => {}
        }
        if !metered.contains(&(row.hold, row.take)) {
            rows.push((row, seen.stamp.when));
        }
    }
    if count != core_line::read_line_count(view, line)? {
        return Err(differs("the holds of the line do not add up to its count"));
    }
    Ok(rows)
}

/// One move of the line nearer to where the book has this ordinary work, on the very hold it has
/// there, and whether the line is there with that move. A take that the line never had is held
/// first, and then ended as the book has it ended. What ended here is never opened again.
fn toward(
    view: &dyn View,
    here: &ThisMachine,
    line: LineId,
    told: &Booking,
    (hold, take): (HoldId, u32),
) -> Result<(Batch, bool), Refusal> {
    let behind = |row: &HoldRow| row.stage == HoldStage::GivenBack && row.take < take;
    let row = core_line::read_hold_row(view, &hold).filter(|row| !behind(row));
    let Some(row) = row else {
        let of = (told.policy, take);
        let held = core_line::import_hold(view, here, &line, told.reserved, of)?;
        return Ok((held, told.state == State::Sent));
    };
    let alike = (row.line, row.take, row.amount) == (line, take, told.reserved);
    // Work that was given back may have been asked for again since, on this line or on another.
    let again = told.state == State::Returned && row.take > take;
    if again || alike && state_of(&row) == told.state {
        return Ok((Batch::new(), true));
    }
    let open = row.stage == HoldStage::Held && (alike || row.take < take);
    if !open || meter::metered_hold(view, &hold) {
        return Err(differs(
            "the line has this ordinary hold at another take, amount or end than the book",
        ));
    }
    let ended = match told.state {
        State::Ended { spent } if alike => core_line::settle(view, here, &hold, Some(spent))?,
        // Told as given back, or told at a later take, which it only has after this one was.
        _ => core_line::give_back_take(view, here, &hold, row.take, NotHappened::SurelyNotSent)?,
    };
    Ok((core_run::settled_in(view, hold, ended), alike))
}

/// An operation whose hold ended on the line below its bill, which is past its reservation.
struct Over<'a> {
    entry: &'a Entry,
    paid: u64,
    /// What its hold was charged, and when that was.
    base: u64,
    ended: Moment,
}

/// What an entry adds to the money of the line.
enum Adds<'a> {
    Nothing,
    /// A hold or a charge that the line does not have.
    New,
    /// A charge over its reservation, unless an issuer before this one made it.
    Over(Over<'a>),
}

fn adds<'a>(view: &dyn View, line: LineId, entry: &'a Entry) -> Result<Adds<'a>, Refusal> {
    let or_nothing = |new: bool| if new { Adds::New } else { Adds::Nothing };
    if let Some((hold, take)) = entry.booking.ordinary() {
        let row = core_line::read_hold_row(view, &hold);
        let here = row.is_some_and(|row| (row.line, row.take) == (line, take));
        return Ok(or_nothing(!here && entry.counted().is_some()));
    }
    let own = meter::operation(view, entry.booking.effect)?;
    let (hold, most) = match (own, original(view, line, &entry.booking)) {
        (Some(own), _) if own.returned || own.excess.is_some() => return Ok(Adds::Nothing),
        (Some(own), _) => (own.lease.hold, own.amount),
        (None, Some(row)) => (row.hold, bound(&entry.booking, Some(&row))),
        (None, None) => {
            let money = matches!(entry.bill, Bill::Open(1..) | Bill::Spent(1..));
            return Ok(or_nothing(money));
        }
    };
    let paid = match entry.bill {
        Bill::Spent(paid) if paid > most => paid,
        _ => return Ok(Adds::Nothing),
    };
    let ended = view.get(&core_line::hold_key(&hold)).and_then(|seen| {
        let row = core_line::hold_row_of(&seen)?;
        (row.stage == HoldStage::Spent).then_some((row.charged, seen.stamp.when))
    });
    Ok(ended.map_or(Adds::New, |(base, ended)| {
        Adds::Over(Over {
            entry,
            paid,
            base,
            ended,
        })
    }))
}

/// Joins operations with what an issuer before this one charged over their reservations, by the act
/// of that charge: by the bill's own event where a cut brought it in there; else, where that issuer
/// took the report itself, by the cost its book tells. Of charges that are alike it is the one that
/// was written nearest to the end of the hold.
fn joined(over: &[Over<'_>], left: &[(HoldRow, Moment)]) -> Result<BTreeMap<Id, Id>, Refusal> {
    let mut pairs = Vec::new();
    for (one, of) in over.iter().enumerate() {
        for (other, (row, at)) in left.iter().enumerate() {
            let act = row.held_for.id();
            let billed = of.entry.events[1..].iter().any(|e| e.id().0 == act);
            let spent = of.base.saturating_add(row.charged);
            let told = of.entry.booking.state == State::Ended { spent };
            let charge = row.stage == HoldStage::Spent && row.held_for == HeldFor::Act(act);
            if charge && (billed || told) {
                pairs.push((!billed, at.0.abs_diff(of.ended.0), one, other));
            }
        }
    }
    pairs.sort_unstable();
    let (mut joined, mut used) = (BTreeMap::new(), BTreeSet::new());
    for (_, _, one, other) in pairs {
        let (of, (row, _)) = (&over[one], &left[other]);
        let effect = of.entry.booking.effect;
        if joined.contains_key(&effect) || !used.insert(other) {
            continue;
        }
        if of.base.checked_add(row.charged) != Some(of.paid) {
            return Err(differs(
                "the line has a charge over this reservation that its bill does not agree with",
            ));
        }
        joined.insert(effect, row.held_for.id());
    }
    Ok(joined)
}

/// The charges over a reservation that came along on the line, by the operation they are of. The
/// record that joined the two did not come along, so they are linked here and never made again.
///
/// While the line has a hold or a charge that neither this issuer's record nor the book accounts
/// for, nothing new is held or charged beside it: it may be that very one, and no book opens a line
/// with a count that it does not add up to.
fn charged_before(
    view: &dyn View,
    line: &LineId,
    entries: &[Entry],
) -> Result<BTreeMap<Id, Id>, Refusal> {
    let (mut over, mut new) = (Vec::new(), false);
    let mut told = BTreeMap::new();
    for entry in entries {
        let stands = || original(view, *line, &entry.booking).map(|row| (row.hold, row.take));
        told.extend(entry.booking.ordinary().or_else(stands));
        match adds(view, *line, entry)? {
            Adds::Nothing => {}
            Adds::New => new = true,
            Adds::Over(one) => over.push(one),
        }
    }
    let mut left = unmetered(view, line)?;
    left.retain(|(row, _)| {
        // The take that is told accounts for every take before it: they were given back.
        let told = told.get(&row.hold).is_some_and(|take| row.take <= *take);
        counted(row).is_some() && !told
    });
    let charged = joined(&over, &left)?;
    new |= charged.len() < over.len();
    if new && charged.len() < left.len() {
        return Err(differs(
            "the line has a hold or a charge that nothing accounts for: nothing is added beside it",
        ));
    }
    Ok(charged)
}

/// Whether the issuer's record of an operation can be brought to where the bill has it. It is
/// asked of every entry before the first is written.
fn reachable(
    view: &dyn View,
    here: &ThisMachine,
    line: LineId,
    entry: &Entry,
) -> Result<(), Refusal> {
    if let Some(of) = entry.booking.ordinary() {
        return toward(view, here, line, &entry.booking, of).map(|_| ());
    }
    let Some(own) = meter::operation(view, entry.booking.effect)? else {
        let original = original(view, line, &entry.booking);
        let most = bound(&entry.booking, original.as_ref());
        let stands = original.is_none_or(|row| match entry.bill {
            Bill::Returned => false,
            Bill::Open(open) => row.stage == HoldStage::Held && row.amount == most && most >= open,
            Bill::Spent(_) if row.stage == HoldStage::Held => row.amount == most,
            Bill::Spent(cost) => {
                row.stage == HoldStage::Spent && (row.charged == cost || cost > most)
            }
        });
        return if stands {
            Ok(())
        } else {
            Err(differs(
                "the line has a hold of this work that its bill does not agree with",
            ))
        };
    };
    let reached = match (entry.bill, own.spent) {
        (Bill::Open(most), None) => own.amount >= most,
        (Bill::Open(_), Some(_)) => false,
        (Bill::Spent(_), None) => true,
        (Bill::Spent(paid), Some(spent)) => {
            paid == spent && !own.returned || paid > own.amount && !own.returned
        }
        (Bill::Returned, None) => !own.left,
        (Bill::Returned, Some(_)) => own.returned,
    };
    if reached && (own.provider.as_str(), own.account.as_str()) == entry.scope() {
        return Ok(());
    }
    Err(differs(
        "this book has an operation at another amount or account than its bill",
    ))
}

fn rows_of(
    entry: &Entry,
    events: &[Event],
    line: LineId,
    cut: Id,
    receipt: ReceiptId,
) -> Vec<CutRow> {
    let row = |(at, event): (usize, &Event)| CutRow {
        event: event.id(),
        line,
        source: event.source.clone(),
        name: event.name.clone(),
        digest: event.digest,
        effect: entry.booking.effect,
        from: event.from,
        until: event.until,
        expires: entry.booking.expires.filter(|_| at == 0),
        cut,
        receipt: receipt.0,
    };
    events.iter().enumerate().map(row).collect()
}

fn exported(view: &dyn View, op: Operation, ran: &[String]) -> Result<Booking, Refusal> {
    let known = match op.event {
        Some(event) => core_line::read_event(view, &EventId(event))?,
        None => None,
    };
    let (source, operation) = match &known {
        Some(row) => (row.source.clone(), row.name.clone()),
        None => (OWN_SOURCE.to_owned(), op.lease.effect.to_hex()),
    };
    let hold = Some(op.lease.hold);
    let told = op.attested.as_ref();
    let mut resources: Vec<String> = told.map_or_else(Vec::new, |a| a.resources.clone());
    for resource in ran {
        if !resources.contains(resource) {
            resources.push(resource.clone());
        }
    }
    let expires = match op.mode {
        Mode::Turn { until, .. } => Some(until),
        Mode::Job { maximum_ms, .. } if op.event.is_none() => {
            Some(Moment(op.reserved.0.saturating_add(maximum_ms)))
        }
        _ => known.as_ref().and_then(|row| row.expires),
    };
    let state = match op.spent {
        Some(_) if op.returned => State::Returned,
        Some(spent) => State::Ended { spent },
        // What another writer started may have left, and this one never sends it.
        None if op.left || op.event.is_some() => State::Sent,
        None => State::Reserved,
    };
    let outside = source.ends_with("#resource");
    let reserved = match state {
        // Nobody reserved it and its first bill was nothing: at most it costs what it did cost.
        State::Ended { spent } if outside && op.amount == 0 => spent,
        _ => op.amount,
    };
    Ok(Booking {
        outside,
        source,
        operation,
        effect: op.lease.effect,
        provider: op.provider,
        account: op.account,
        person: (!told.is_some_and(|a| a.nobody)).then_some(op.person),
        parents: op.parents,
        policy: op.policy,
        resources,
        reserved,
        at: known.as_ref().map_or(op.reserved, |row| row.from),
        expires,
        job: !matches!(op.mode, Mode::Measured),
        hold,
        state,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::open::{OpenArgs, Start, StoreAt};
    use crate::tables::keys;
    use crate::{CallAnswer, CallReq, tick};
    use core_decls::setting::{SettingPlace, SlotValue};
    use core_secret::Keystore;
    use std::sync::Arc;

    fn times(ms: u64) -> Times {
        Times {
            recording: Moment(ms),
            authority: Moment(ms),
        }
    }

    fn open() -> Gate {
        OpenArgs::new(StoreAt::InMemory, Keystore::in_memory(), times(1_000))
            .start(Start::OwnersKey)
            .first_person("Owner")
            .open()
            .unwrap()
    }

    fn set(gate: &mut Gate, slot: &SlotValue, owner: bool, ms: u64) -> CallAnswer {
        let args = postcard::to_allocvec(slot).unwrap();
        let call = CallId::of(&[&args, &ms.to_le_bytes()]);
        let t = times(ms);
        let presented = if owner {
            gate.present_signing_key(call, t).unwrap()
        } else {
            let mut other = Keystore::in_memory();
            let key = other.generate();
            let msg = gate.challenge_for(call, t).message();
            core_people::Presented::Key {
                key: other.public(&key).unwrap(),
                signature: other
                    .sign(&key, core_people::proof::PURPOSE_CALLER_PROOF, &msg)
                    .unwrap(),
            }
        };
        gate.call(
            CallReq {
                call,
                presented,
                verb: crate::core_body::part_a::setting::SET,
                input: core_pack_api::ActInput {
                    args,
                    ..Default::default()
                }
                .encode(),
                for_whom: None,
                place: core_vault::log::log_place(),
            },
            t,
        )
    }

    fn owner_sets(gate: &mut Gate, slot: &SlotValue, ms: u64) {
        let answer = set(gate, slot, true, ms);
        assert!(matches!(answer, CallAnswer::Done { .. }), "{answer:?}");
        let (_, signer) = gate.setting_slot_signed_act(&slot.key, slot.place).unwrap();
        assert_eq!(signer, Holder::person(gate.first_person().unwrap().0));
    }

    #[test]
    fn a_recheck_reads_the_current_signed_policy_not_an_unproved_request() {
        let mut g = open();
        let seed = g.recheck_authority(Moment(1_001));
        assert_eq!(seed.takeover_mode, TakeoverMode::PeerOrOwner);
        assert_eq!(
            (seed.away_gap_ms, seed.clock_margin_ms, seed.lease_ms),
            (300_000, 30_000, 60_000)
        );
        let place = SettingPlace::Machine(g.machine);
        let choices = [
            (keys::TAKEOVER_MODE, TakeoverMode::StrictWitness.to_value()),
            (keys::AWAY_GAP_MS, Value::Int(17)),
            (keys::CLOCK_MARGIN_MS, Value::Int(3)),
            (core_run::KEY_LEASE_MS, Value::Int(50)),
        ];
        for (i, (key, value)) in choices.into_iter().enumerate() {
            let slot = SlotValue { key, place, value };
            let ms = 1_100 + 2 * i as u64;
            let denied = set(&mut g, &slot, false, ms);
            assert!(
                matches!(&denied, CallAnswer::Refused { refusal, .. }
                if !refusal.why.is_empty()),
                "{denied:?}"
            );
            assert!(g.setting_slot_revision(&slot.key, place).is_none());
            owner_sets(&mut g, &slot, ms + 1);
        }
        let changed = g.recheck_authority(Moment(1_200));
        assert_eq!(changed.takeover_mode, TakeoverMode::StrictWitness);
        assert_eq!(
            (
                changed.away_gap_ms,
                changed.clock_margin_ms,
                changed.lease_ms
            ),
            (17, 3, 50)
        );
        assert!(changed.snapshot.is_none());
        let bad = SlotValue {
            key: keys::TAKEOVER_MODE,
            place,
            value: Value::Text("auto".into()),
        };
        assert!(matches!(
            set(&mut g, &bad, true, 1_300),
            CallAnswer::Refused { .. }
        ));
    }

    #[test]
    fn gate_home_change_accepts_arrived_term_after_production_receive() {
        use core_gate_read::overlay::Overlay;
        use core_grant::rows::{part_from_rows, rewrite_rows};
        use core_replica::copies::rows::{HandOverTermEvidence, TABLE_HOME_HANDOVER};
        use core_replica::copies::{
            HandOverOnCompare, compare_with_home, keep_compare, pick_another,
        };
        use core_replica::{CarriedRow, MergeRule};
        use core_rows::store::RowKey;

        let mut g = open();
        let peer = open();
        let (a, b) = (MachineId(g.machine), MachineId(peer.machine));
        let mut machine = peer.folded.machine.record(&b).unwrap().clone();
        machine.residence = core_machine::Residence(core_machine::ResidenceLevel::FullCopy as u8);
        std::sync::Arc::make_mut(&mut g.folded)
            .machine
            .admit(machine);
        std::sync::Arc::make_mut(&mut g.folded).machine.set_home(a);
        let view = g.store.snapshot();
        // Both machines keep the same signed compare. Use that snapshot as B's last
        // full copy, before either decision was made.
        let kinds: Vec<_> = g.tables.kinds.iter().map(|d| d.what.clone()).collect();
        let key = peer.own_machine_key().unwrap();
        let point = g.home_point(times(1_010));
        let signed = compare_with_home(&view, &kinds, &point, b, &peer.keystore, &key).unwrap();
        let compare = g.countersign_compare(&point, &signed).unwrap();
        let plan = crate::open::plan_of(
            CallId(compare.id()),
            Name::new("test.keep_compare"),
            Holder::machine(a.0),
            Origin::Host,
            ReceiptEnd::Applied,
            keep_compare(&compare),
        );
        commit::commit_at(&mut g, plan, times(1_015)).unwrap();
        let copy = g.store.snapshot();
        let mut grants = Overlay::new(&copy);
        grants.take_in(rewrite_rows(
            &copy,
            &peer.folded.grant,
            &core_vault::log::log_place(),
        ));
        std::sync::Arc::make_mut(&mut g.folded).grant = part_from_rows(&grants).0.into();
        let machines = g.folded.machine.clone();
        let facts = HandOverOnCompare {
            kinds: &kinds,
            local: &[],
            machines: &machines,
            me: b,
            to: b,
            compare: &compare,
        };
        let decision = |at| {
            let (record, batch) =
                pick_another(&copy, &facts, a, Moment(at), &peer.keystore, &key).unwrap();
            // Only the signed record travels, never B's local term row.
            let mut picked = Overlay::new(&copy);
            picked.take_in(batch);
            let key = RowKey::by_id(TABLE_HOME_HANDOVER, record.id);
            let row = picked.get(&key).unwrap();
            core_replica::encode(&core_replica::Unit::Row(CarriedRow::new(
                key,
                row,
                MergeRule::LaterStamp,
                Vec::new(),
            )))
        };
        std::sync::Arc::make_mut(&mut g.folded).machine.set_home(b);
        let report = g.receive(b, vec![decision(1_020)], times(1_030));
        assert_eq!(report.taken, 1, "{:?}", report.refused);
        let head = HandOverTermEvidence::current(&g.store.snapshot()).unwrap();
        assert_eq!(head.map(|p| (p.term, p.successor)), Some((1, b)));
        let snapshot = AuthoritySnapshot {
            home_term: 1,
            contact_generation: 1,
            state: HomeLinkState::Linked,
            executor_epoch: 2,
            account_epoch: 3,
            expires_at: None,
        };
        std::sync::Arc::make_mut(&mut g.folded).machine.set_home(a);
        g.set_authority_snapshot(snapshot);
        assert_eq!(
            g.home_change(snapshot),
            Some(AuthorityInvalidation::Handover)
        );
        std::sync::Arc::make_mut(&mut g.folded).machine.set_home(b);
        let snapshot = AuthoritySnapshot {
            contact_generation: 2,
            ..snapshot
        };
        assert!(g.authenticated_home_contact(b, snapshot, Moment(1_040)));
        assert_eq!(g.home_change(snapshot), None);
        assert_eq!(
            g.home_change(AuthoritySnapshot {
                home_term: 0,
                ..snapshot
            }),
            Some(AuthorityInvalidation::Handover)
        );
        let report = g.receive(b, vec![decision(1_025)], times(1_050));
        assert_eq!(report.taken, 1, "{:?}", report.refused);
        assert_eq!(
            g.home_change(snapshot),
            Some(AuthorityInvalidation::ConflictingProof)
        );
    }

    #[test]
    fn only_current_home_contact_refreshes_the_gap_and_no_wake_restores_it() {
        let mut g = open();
        let status = g.recheck_authority(Moment(1_001));
        assert_eq!(status.invalidated_reason, Some(AuthorityInvalidation::Open));
        let home = g.folded.machine.effective_home().unwrap();
        let mut s = AuthoritySnapshot {
            home_term: 0,
            contact_generation: 1,
            state: HomeLinkState::Linked,
            executor_epoch: 2,
            account_epoch: 3,
            expires_at: None,
        };
        assert!(g.authenticated_home_contact(home, s, Moment(2_000)));
        assert!(!g.authenticated_home_contact(MachineId::of(&[b"peer"]), s, Moment(300_000)));
        assert_eq!(g.recheck_authority(Moment(301_999)).snapshot, Some(s));
        let gap = g.recheck_authority(Moment(302_000));
        assert_eq!(gap.invalidated_reason, Some(AuthorityInvalidation::Gap));
        assert!(gap.snapshot.is_none());
        for reason in [
            AuthorityInvalidation::Wake,
            AuthorityInvalidation::Handover,
            AuthorityInvalidation::ConflictingProof,
        ] {
            s.contact_generation += 1;
            g.set_authority_snapshot(s);
            assert_eq!(g.authority_snapshot(), Some(&s));
            g.invalidate_authority_snapshot(reason);
            g.set_authority_snapshot(s);
            assert_eq!(
                g.recheck_authority(Moment(303_000)).invalidated_reason,
                Some(reason)
            );
            assert!(g.authority_snapshot().is_none());
        }
        s.contact_generation += 1;
        s.expires_at = Some(Moment(304_000));
        g.set_authority_snapshot(s);
        assert!(g.recheck_authority(Moment(304_000)).snapshot.is_none());
    }

    #[test]
    fn p04_policy_seed_authorized_override_and_unauthorized_refusal() {
        use effect::EgressEvidence;
        struct Service(std::sync::Mutex<VaultFence>);
        impl VaultAuthority for Service {
            fn manages(&self, vault: &VaultId) -> bool {
                self.0.lock().unwrap().vault == *vault
            }
            fn fence(&self, _: &VaultId) -> Option<VaultFence> {
                Some(*self.0.lock().unwrap())
            }
            fn present(
                &self,
                lease: &VaultFence,
                send: &effect::SendBinding,
                write: &mut dyn FnMut(),
            ) {
                let head = self.0.lock().unwrap();
                if head.term == send.term && head.cut == lease.cut && head.holder.0 == send.executor
                {
                    write();
                }
            }
        }
        let mut g = open();
        let mint = |g: &Gate| g.send_permit(g.machine, 1, g.boot, 1, times(40_000), None, None);
        let local = mint(&g).unwrap();
        assert_eq!(
            local.evidence(),
            EgressEvidence::LocalUnproved {
                from: Moment(40_000),
                until: Moment(100_000),
            }
        );
        let place = SettingPlace::Machine(g.machine);
        let mode = SlotValue {
            key: keys::TAKEOVER_MODE,
            place,
            value: TakeoverMode::StrictWitness.to_value(),
        };
        let lease = SlotValue {
            key: core_run::KEY_LEASE_MS,
            place,
            value: Value::Int(42_000),
        };
        for (at, choice) in [(1_100, &mode), (1_101, &lease)] {
            assert!(matches!(
                set(&mut g, choice, false, at),
                CallAnswer::Refused { .. }
            ));
            assert_eq!(mint(&g).unwrap().evidence(), local.evidence());
        }
        owner_sets(&mut g, &lease, 1_200);
        assert_eq!(mint(&g).unwrap().binding().expires, Moment(82_000));
        owner_sets(&mut g, &mode, 1_201);
        assert!(local.cancellation().stopped());
        assert!(mint(&g).is_err(), "strict mode cannot use a local interval");
        let proof = VaultFence {
            vault: g.folded.vault.vault().unwrap(),
            term: 1,
            holder: MachineId(g.machine),
            cut: g.boot,
            from: Moment(10_000),
            until: Moment(112_000),
        };
        let service = Arc::new(Service(std::sync::Mutex::new(proof)));
        g.set_vault_authority(service.clone());
        let lease = g.witnessed_lease(1, proof.cut, Moment(40_000)).unwrap();
        let permit = mint(&g).unwrap();
        assert_eq!(permit.evidence(), EgressEvidence::Witnessed(lease));
        let mut writes = 0;
        permit.present(|| writes += 1).unwrap();
        assert!(permit.valid());
        service.0.lock().unwrap().term += 1;
        assert!(permit.present(|| writes += 1).is_none());
        assert_eq!(writes, 1, "a cut after the local check must win");
    }

    struct Witness(Option<VaultFence>);

    impl VaultAuthority for Witness {
        fn manages(&self, _: &VaultId) -> bool {
            true
        }
        fn fence(&self, _: &VaultId) -> Option<VaultFence> {
            self.0
        }
    }

    #[test]
    fn manual_confirmation_is_not_partition_proof_and_strict_outage_grants_nothing() {
        let mut g = open();
        g.recheck_authority(Moment(1_000));
        let at = Moment(301_000);
        assert!(g.manual_takeover(Moment(300_999), true, true).is_err());
        assert!(g.manual_takeover(at, false, true).is_err());
        assert!(g.manual_takeover(at, true, false).is_err());
        let decision = g.manual_takeover(at, true, true).unwrap();
        assert!(decision.confirmed_by_owner && !decision.partition_safety_proved);
        let strict = SlotValue {
            key: keys::TAKEOVER_MODE,
            place: SettingPlace::Vault,
            value: TakeoverMode::StrictWitness.to_value(),
        };
        owner_sets(&mut g, &strict, at.0);
        let proof = VaultFence {
            vault: g.folded.vault.vault().unwrap(),
            term: 1,
            cut: g.machine,
            holder: MachineId(g.machine),
            from: Moment(271_000),
            until: Moment(391_000),
        };
        g.set_vault_authority(Arc::new(Witness(Some(proof))));
        let lease = g.witnessed_lease(1, proof.cut, at).unwrap();
        assert_eq!(lease.until, Moment(361_000));
        assert!(g.witnessed_lease(1, proof.cut, at).is_err(), "no replay");
        g.set_vault_authority(Arc::new(Witness(None)));
        assert!(g.witnessed_lease(1, proof.cut, at).is_err());
        assert!(g.manual_takeover(Moment(500_000), true, true).is_err());
        let overlap = VaultFence {
            term: 2,
            from: Moment(390_999),
            until: Moment(600_000),
            ..proof
        };
        g.set_vault_authority(Arc::new(Witness(Some(overlap))));
        assert!(g.witnessed_lease(2, proof.cut, Moment(430_000)).is_err());
        let recheck = g.recheck_authority(Moment(430_000));
        assert_eq!(
            recheck.invalidated_reason,
            Some(AuthorityInvalidation::ConflictingProof)
        );
    }

    // Commit a real Run claim with the shared lease reader used by due and effect/step.
    fn claim(g: &mut Gate, kind: Name, ms: u64) -> core_run::TryId {
        let here = tick::due::run_here(g, Moment(ms));
        let work = core_run::WorkId::of(&[&ms.to_le_bytes()]);
        let new = core_run::NewWork {
            work,
            kind: core_run::WorkKind::new(kind),
            place: core_vault::log::log_place(),
            paid: false,
            named: [MachineId(g.machine)].into_iter().collect(),
            root: None,
            started_under: core_run::StartedUnder {
                act: work.0,
                grant: None,
            },
            parent: None,
        };
        let (id, batch) = core_run::enqueue_and_start(
            &g.store.snapshot(),
            &here,
            new,
            tick::due::worker(g),
            tick::lease_ms(g).unwrap(),
            true,
            None,
        )
        .unwrap();
        let commit = tick::CoreCommit::new(g, tick::VERB_TICK, &work.0.to_stored()).batch(batch);
        tick::land(g, commit, times(ms)).unwrap();
        id
    }

    #[test]
    fn both_spellings_resolve_per_place_at_tick_and_send_without_rewriting_running_tries() {
        let mut g = open();
        let legacy = keys::TRY_LEASE_MS;
        let new = core_run::KEY_LEASE_MS;
        let machine = SettingPlace::Machine(g.machine);
        let mut only_new = open();
        let canonical = SlotValue {
            key: new.clone(),
            place: SettingPlace::Vault,
            value: Value::Int(72_000),
        };
        owner_sets(&mut only_new, &canonical, 1_100);
        for (ms, kind) in [
            (1_101, tick::VERB_TICK),
            (1_102, effect::rows::KIND_SEND_WORK),
        ] {
            let id = claim(&mut only_new, kind, ms);
            let tr = core_run::read_try(&only_new.store.snapshot(), id).unwrap();
            assert_eq!(tr.lease_end(), Some(Moment(ms + 72_000)));
        }
        let mut leases = Vec::new();
        for (i, (slot, expected)) in [
            (None, 60_000),
            (Some((legacy.clone(), SettingPlace::Vault, 80_000)), 80_000),
            (Some((new.clone(), machine, 70_000)), 70_000),
            (Some((new.clone(), machine, 61_000)), 61_000),
            (Some((legacy.clone(), machine, 61_000)), 61_000),
        ]
        .into_iter()
        .enumerate()
        {
            let ms = 2_000 + 10 * i as u64;
            if let Some((key, place, n)) = slot {
                owner_sets(
                    &mut g,
                    &SlotValue {
                        key,
                        place,
                        value: Value::Int(n),
                    },
                    ms,
                );
            }
            for (kind, at) in [
                (tick::VERB_TICK, ms + 1),
                (effect::rows::KIND_SEND_WORK, ms + 2),
            ] {
                leases.push((claim(&mut g, kind, at), Moment(at + expected)));
            }
        }
        let conflict = SlotValue {
            key: new,
            place: machine,
            value: Value::Int(62_000),
        };
        owner_sets(&mut g, &conflict, 2_100);
        let why = g.recheck_authority(Moment(2_101)).lease_conflict.unwrap();
        assert!(why.contains("61000") && why.contains("62000"));
        assert_eq!(tick::lease_ms(&g).unwrap_err().why, why);
        for (id, end) in leases {
            assert_eq!(
                core_run::read_try(&g.store.snapshot(), id)
                    .unwrap()
                    .lease_end(),
                Some(end)
            );
        }
    }
}
