//! G4: the fold step (step 2, seam 3 and 4.4; step 3, 1.4): the frame's checks, the signer's
//! standing, the dispatch of one signed act to the rule of the notion its kind belongs to, with
//! the values that rule is handed, and acts held aside.
//!
//! SEAM (keep the signature): [`fold_one`].
//!
//! For the builders of `open`, `call`, `tick` and `receive`:
//! - [`fold_one`]: one act against one read state (`call`: an act a core verb asked for, signed;
//!   `receive`: an act that arrived);
//! - [`fold_run`]: the acts of one commit, each against the state the ones before it leave (the
//!   rooting commit; a wave of acts that arrived together);
//! - [`retry_held`]: the acts held aside whose wait has landed (Vault's marker
//!   `vault.retry_held`), for `tick`;
//! - [`refold`]: the whole log folded again, for a recount;
//! - [`check_ways_remain`]: step 2's choice 19 (VA-3), for the commit of a change made on this
//!   machine; never run on an act that arrived;
//! - `Folded::from_log`, `Folded::from_rows`, `Folded::at_open` in `folded.rs`.
//!
//! The steps of one `Vec<FoldStep>` are chained: each was folded on the view and the state the
//! ones before it leave. Their batches are joined IN ORDER into ONE commit (expectations on rows
//! an earlier step wrote are already left out); the last step's `next` is the state after them.
//!
//! The order inside one step (vault's NOTES): Vault's `append` (the frame against the log's rows)
//! and `fold_frame` (against Vault's part); the signer's standing with the whole log's
//! `Ancestry`; the rule of the kind's notion with the values it is handed; the checks no notion
//! can make alone; `record_verdict`; the views of what changed. All in one batch.

use crate::folded::{FoldContext, Folded, Took};
use crate::types::ReadState;
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_decls::grant::{Holder, HolderKind};
use core_grant::fold::{Give, act_kinds as grant_kinds};
use core_grant::{ActAt, GrantId, Reach};
use core_machine::MachineId;
use core_people::acts as people_acts;
use core_people::{PersonId, Power};
use core_rows::act::{ActParts, FoldRule};
use core_rows::scope::Moment;
use core_rows::store::{Batch, Row, RowKey, Stamp, View, Want};
use core_scope::ParentChain;
use core_secret::PublicKey;
use core_vault::life::RootState;
use core_vault::log::{self, Arrival, Verdict};
use core_vault::part::KIND_FIRST_ACT;
use core_vault::{ActId, Ancestry, SignedAct, VaultPart};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

mod machine_entry;
pub mod old_powers;
mod once_yes;
mod person_entry;

/// What the fold did with one act.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FoldOutcome {
    /// The act counts: the folded state moved.
    Counted,
    /// The act is kept in the log and changes nothing (its signer had no standing, or its own rule refused it).
    Refused,
    /// The act waits for a parent or a signer the fold does not know yet. Never applied, never run.
    HeldAside,
    /// The act was already in the log: nothing changes.
    Known,
}

/// One step of the fold: pure. It works on a clone of the folded state; a failed fold changes
/// nothing live. `batch` holds the log's rows (through `core_vault::append`), the verdict, and the
/// rewritten views (Grant rows, Setting rows, machine profiles) of what the act changed.
pub struct FoldStep {
    pub outcome: FoldOutcome,
    pub batch: Batch,
    pub next: crate::folded::Folded,
}

// ---------------------------------------------------------------------------------------------
// Words
// ---------------------------------------------------------------------------------------------

/// The signer's key did not stand at the act's parents: its start is not among them, or an end
/// of it is held here (VA-11).
pub const SIGNER_WITHOUT_STANDING: Name = Name::new("gate.signer_without_standing");
/// No notion keeps the rule of this kind of signed act: kept in the log, counts for nothing.
pub const KIND_NOT_OWNED: Name = Name::new("gate.kind_not_owned");
/// This act is signed only by the key that roots the vault (Grant's first Grants).
pub const NOT_THE_ROOT: Name = Name::new("gate.not_the_root");
/// A Grant given to a person who is not in, or to a machine that is not in.
pub const HOLDER_NOT_IN: Name = Name::new("gate.holder_not_in");
/// A signed Setting names as seen an act that is not among its ancestors.
pub const SEEN_NOT_ANCESTOR: Name = Name::new("gate.seen_not_ancestor");

/// The words of this module, joined into the Gate's at the merge.
pub fn words() -> Vec<Name> {
    vec![
        SIGNER_WITHOUT_STANDING,
        KIND_NOT_OWNED,
        NOT_THE_ROOT,
        HOLDER_NOT_IN,
        SEEN_NOT_ANCESTOR,
        crate::folded::ROOTED_STORE,
    ]
}

const PURPOSE_FOLD_OVERLAY: Purpose = Purpose::new("gate.fold_overlay");

// ---------------------------------------------------------------------------------------------
// Which notion owns which kind
// ---------------------------------------------------------------------------------------------

/// The notion whose rule a kind of signed act is folded by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum KindOwner {
    Vault,
    People,
    Grant,
    Machine,
    Setting,
    Secret,
    Replica,
    Scope,
    Pack,
    Checkin,
}

/// Scope's fold rule (the seam's `FoldRule`): its four signed kinds and their fold.
static SCOPE_RULE: core_scope::acts::RosterActs = core_scope::acts::RosterActs;

/// Pack's kinds of signed act: the install act (PK-7) and the zero-landed batch once-yes close act.
const PACK_ACT_KINDS: &[Name] = &[core_pack::ACT_INSTALL, core_pack::ACT_BATCH_ONCE_CLOSE];

/// The verbs whose move drafts an install act: whoever holds the power of one of them may sign one.
const INSTALL_POWERS: [Name; 4] = [
    core_pack::verbs::INSTALL,
    core_pack::verbs::REPLACE,
    core_pack::verbs::UPGRADE,
    core_pack::verbs::ACCEPT_UPGRADE,
];

/// The table of kinds of signed act to their notion, made once from each notion's `ACT_KINDS`.
pub(crate) fn kind_owners() -> &'static BTreeMap<Name, KindOwner> {
    static TABLE: OnceLock<BTreeMap<Name, KindOwner>> = OnceLock::new();
    TABLE.get_or_init(|| {
        let lists: [(&[Name], KindOwner); 10] = [
            (core_vault::ACT_KINDS, KindOwner::Vault),
            (core_people::ACT_KINDS, KindOwner::People),
            (core_grant::ACT_KINDS, KindOwner::Grant),
            (core_machine::ACT_KINDS, KindOwner::Machine),
            (core_setting::ACT_KINDS, KindOwner::Setting),
            (core_secret::acts::ACT_KINDS, KindOwner::Secret),
            (core_replica::copies::ACT_KINDS, KindOwner::Replica),
            (SCOPE_RULE.kinds(), KindOwner::Scope),
            (PACK_ACT_KINDS, KindOwner::Pack),
            (core_checkin::ACT_KINDS, KindOwner::Checkin),
        ];
        let mut table = BTreeMap::new();
        for (kinds, owner) in lists {
            for kind in kinds {
                // A kind two notions name keeps the first (the test `the_table_of_kind_owners_...`
                // shows there is none).
                table.entry(kind.clone()).or_insert(owner);
            }
        }
        table
    })
}

// ---------------------------------------------------------------------------------------------
// The view a run of steps folds on
// ---------------------------------------------------------------------------------------------

/// A view with the batches of earlier steps laid over it, so that the acts of one commit fold
/// one after the other before the commit is applied. Its rows carry a stamp of no one; nothing
/// outside this module reads them.
struct Work<'a> {
    base: &'a dyn View,
    rows: BTreeMap<RowKey, Option<Row>>,
}

impl<'a> Work<'a> {
    fn new(base: &'a dyn View) -> Work<'a> {
        Work {
            base,
            rows: BTreeMap::new(),
        }
    }

    /// Lays a step's batch over the view and gives it back without the expectations on rows an
    /// earlier step wrote: those are about the store before this commit and would never hold.
    fn take_in(&mut self, batch: Batch) -> Batch {
        let expects = batch
            .expects
            .into_iter()
            .filter(|e| !self.rows.contains_key(&e.key))
            .collect();
        let nobody = Id::of(PURPOSE_FOLD_OVERLAY, &[]);
        let stamp = Stamp {
            who: nobody,
            when: Moment(0),
            basis: nobody,
            machine: nobody,
        };
        for w in &batch.wants {
            match w {
                Want::Put(d) => {
                    let row = Row::new(d.kind.clone(), d.place, stamp, d.body.clone())
                        .with_readers(d.readers.clone());
                    self.rows.insert(d.key.clone(), Some(row));
                }
                Want::Delete(k) => {
                    self.rows.insert(k.clone(), None);
                }
                Want::Owe { .. } => {}
            }
        }
        Batch {
            expects,
            wants: batch.wants,
            uses: batch.uses,
        }
    }
}

impl View for Work<'_> {
    fn get(&self, key: &RowKey) -> Option<Row> {
        match self.rows.get(key) {
            Some(r) => r.clone(),
            None => self.base.get(key),
        }
    }
    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        let mut merged: BTreeMap<Vec<u8>, Row> =
            self.base.scan(table, prefix).into_iter().collect();
        for (k, r) in &self.rows {
            if &k.table == table && k.key.starts_with(prefix) {
                match r {
                    Some(row) => {
                        merged.insert(k.key.clone(), row.clone());
                    }
                    None => {
                        merged.remove(&k.key);
                    }
                }
            }
        }
        merged.into_iter().collect()
    }
    fn seq(&self) -> u64 {
        self.base.seq()
    }
}

// ---------------------------------------------------------------------------------------------
// The entries
// ---------------------------------------------------------------------------------------------

/// One signed act, folded against one read state.
#[allow(dead_code)] // a seam for commit.rs, open.rs, call.rs, tick.rs and receive.rs (next wave)
pub(crate) fn fold_one(read: &ReadState, act: &SignedAct) -> Result<FoldStep, Refusal> {
    let cx = FoldContext::of(read);
    let mut work = Work::new(&read.snapshot);
    step(&mut work, &read.folded, &cx, act)
}

/// The acts of one commit, in the order given, each folded on the state the ones before it leave.
#[allow(dead_code)] // a seam for commit.rs, open.rs, call.rs, tick.rs and receive.rs (next wave)
pub fn fold_run(read: &ReadState, acts: &[SignedAct]) -> Result<Vec<FoldStep>, Refusal> {
    let cx = FoldContext::of(read);
    let mut work = Work::new(&read.snapshot);
    let mut folded = (*read.folded).clone();
    let mut out = Vec::with_capacity(acts.len());
    for act in acts {
        let s = step(&mut work, &folded, &cx, act)?;
        folded = s.next.clone();
        out.push(s);
    }
    Ok(out)
}

/// The acts held aside whose wait has landed: one step per marker of `vault.retry_held` in
/// `read.snapshot`, in the markers' order, chained. `tick` clears each of those markers in the
/// commit that applies the steps. A marker whose act is no longer held gives `Known`.
#[allow(dead_code)] // a seam for commit.rs, open.rs, call.rs, tick.rs and receive.rs (next wave)
pub fn retry_held(read: &ReadState) -> Result<Vec<FoldStep>, Refusal> {
    let cx = FoldContext::of(read);
    let mut work = Work::new(&read.snapshot);
    let mut folded = (*read.folded).clone();
    let mut out = Vec::new();
    for m in read.snapshot.markers(&log::WORK_RETRY_HELD) {
        let held = Id::from_stored(&m.key).and_then(|id| log::held(&work, &ActId(id)));
        let s = match held {
            Some(h) => step(&mut work, &folded, &cx, &h.act)?,
            None => FoldStep {
                outcome: FoldOutcome::Known,
                batch: Batch::new(),
                next: folded.clone(),
            },
        };
        folded = s.next.clone();
        out.push(s);
    }
    Ok(out)
}

/// The whole log of `read.snapshot` folded again from its first act, with the verdicts that
/// changed and the views rewritten. `from` is the first place in the fold's order whose verdict
/// may change; a real fold restarts there from a checkpoint of every part, the trial folds the
/// whole log (see NOTES-G4, "the cost of folding again").
/// `receive` calls it once the projects a peer sent are folded (need LANE-N4, GRANT-ROW): an act judged before its
/// project was known here (a Grant at a project's place) is judged again on it.
pub fn refold(read: &ReadState, from: usize) -> Result<FoldStep, Refusal> {
    let cx = FoldContext::of(read);
    let mut work = Work::new(&read.snapshot);
    // TRIAL[gate-g4-12]: the trial keeps no state per act, so it folds from the first act whatever `from` says.
    let _ = from;
    let (next, verdicts) = fold_log(&work, &cx)?;
    let mut batch = Batch::new();
    for (id, v) in verdicts {
        let b = record(&work, &id, v)?;
        batch = batch.and(work.take_in(b));
    }
    let b = wake_batch(&work, &read.folded, &next);
    batch = batch.and(work.take_in(b));
    let b = views(&work, &read.folded, &next, &cx, Folding::Again);
    batch = batch.and(work.take_in(b));
    Ok(FoldStep {
        outcome: FoldOutcome::Counted,
        batch,
        next,
    })
}

impl Folded {
    pub fn allows_zero_owners(&self) -> bool {
        self.grant.allows_zero_owners() && self.owners().is_empty()
    }

    /// Called on the end's own branch. The legacy Grant switch is specific to Limits;
    /// an explicit Check-in choice takes precedence there as well.
    pub fn lockout_guard(&self, keys: &core_setting::KeyTable, limit: bool) -> bool {
        use core_setting::{SettingPlace, SlotId, SlotRead, Value};
        let slot = SlotId {
            key: core_checkin::keys::LAST_OWNER_LOCKOUT,
            place: SettingPlace::Vault,
        };
        match self.setting.read(&slot, keys, &SlotRead::NoRow) {
            Some((SlotRead::Value(Value::Bool(on)), _)) => on,
            Some((SlotRead::NoRow, _)) | None if limit => self.grant.policy().last_owner_lockout,
            _ => true,
        }
    }
}

fn lockout_override(s: &Folded, cx: &FoldContext<'_>, act: &SignedAct) -> bool {
    use core_checkin::act::LockoutReview;
    let (kind, bytes) = (&act.body.kind, &act.body.payload);
    let limit = *kind == grant_kinds::LIMIT;
    if !s.lockout_guard(&cx.tables.keys, limit) {
        return true;
    }
    let reviewed = if limit {
        LockoutReview::signed_with::<core_grant::ChangeSet>(kind, bytes)
    } else if *kind == grant_kinds::TAKE_BACK {
        LockoutReview::signed_with::<core_grant::fold::TakeBack>(kind, bytes)
    } else {
        LockoutReview::signed_with::<people_acts::PutOut>(kind, bytes)
    };
    reviewed && signer_proves(s, act).is_some_and(|p| owner_grade_at(s, act, &p))
}

/// Step 2's choice 19 (VA-3): after a change of keys, owners or recovery made ON THIS MACHINE,
/// one way to own the vault remains. `before` is the state the commit started from, `after` the
/// last step's `next`. It is the commit's check, not a rule of the fold ("There is no last-key
/// rule in the fold", ARCH-0096 1.5): an act that arrived is folded whatever it leaves.
// TRIAL[gate-g4-3]: "one way to open the vault remains" is Secret's half (the wraps of the data key) and is not built (TRIAL[people-14]); only People's half runs, with Grant's Owners.
// CHOICE[C25]: the Gate checks in the commit of every change of keys, owners or recovery that a way to own remains.
#[allow(dead_code)] // a seam for commit.rs, open.rs, call.rs, tick.rs and receive.rs (next wave)
pub fn check_ways_remain(before: &Folded, after: &Folded) -> Result<(), Refusal> {
    // Vault's part too: a hand-over of the root or the end of "the account alone vouches" changes the ways to own.
    // Its root and how it is rooted, never the signers' sequence numbers, which move with every framed act.
    let root = |f: &Folded| {
        (
            f.vault.root().map(|r| (r.key, r.since)),
            f.vault.state(),
            f.rooting(),
        )
    };
    let changed = before.people != after.people
        || before.owners() != after.owners()
        || root(before) != root(after);
    if !changed {
        return Ok(());
    }
    core_people::start::check_commit_with_lockout_override(
        &after.people,
        &after.rooting(),
        after.owners(),
        after.allows_zero_owners(),
    )
}

// ---------------------------------------------------------------------------------------------
// One step
// ---------------------------------------------------------------------------------------------

fn unchanged(outcome: FoldOutcome, batch: Batch, folded: &Folded) -> FoldStep {
    FoldStep {
        outcome,
        batch,
        next: folded.clone(),
    }
}

fn step(
    work: &mut Work<'_>,
    folded: &Folded,
    cx: &FoldContext<'_>,
    act: &SignedAct,
) -> Result<FoldStep, Refusal> {
    // a. The frame against the log's rows. A new act the frame refuses is refused whole.
    let appended = core_vault::append(work, act)?;
    let id = appended.id;
    match appended.arrival {
        Arrival::AlreadyInLog => return Ok(unchanged(FoldOutcome::Known, Batch::new(), folded)),
        Arrival::HeldAside(_) | Arrival::StillHeld(_) => {
            let batch = work.take_in(appended.batch);
            return Ok(unchanged(FoldOutcome::HeldAside, batch, folded));
        }
        // TRIAL[gate-g4-4]: a held act that the frame now refuses leaves the held rows and is not in the log; the fixed FoldOutcome has no word for "set aside", Refused is the nearest.
        Arrival::SetAside(_) => {
            let batch = work.take_in(appended.batch);
            return Ok(unchanged(FoldOutcome::Refused, batch, folded));
        }
        Arrival::Framed => {}
    }

    // b, first half. A signer no act of the fold ever made known: held aside, out of the log.
    // TRIAL[gate-g4-15]: with every parent present the standing at the parents is final, so this hold can only end refused; a key enrolled by a parent not here yet is held by the frame instead.
    if act.body.kind != KIND_FIRST_ACT
        && !signs_before_standing(act)
        && !signer_known(folded, &act.body.signer)
    {
        let held = log::hold_signer_not_known(work, act)?;
        let batch = work.take_in(held);
        return Ok(unchanged(FoldOutcome::HeldAside, batch, folded));
    }

    let mut ancestry = folded.values.ancestry.clone();
    ancestry.add(act);
    let ancestors = ancestry.ancestors(&id);
    let mut batch = work.take_in(appended.batch);

    // A late or concurrent act: some act already folded is not among its ancestors. Rules read
    // the whole log's ancestry (VA-6's rivals, GR-3's history, MA-3's "saw"), so acts folded
    // before it may count otherwise now: the fold is made again (VA-9).
    if folded.values.order.iter().any(|a| !ancestors.contains(a)) {
        let (next, verdicts) = fold_log(work, cx)?;
        let mut outcome = FoldOutcome::Refused;
        for (a, v) in verdicts {
            if a == id && matches!(v.verdict, Verdict::Counted | Verdict::Proved) {
                outcome = FoldOutcome::Counted;
            }
            let b = record(work, &a, v)?;
            batch = batch.and(work.take_in(b));
        }
        let b = wake_batch(work, folded, &next);
        batch = batch.and(work.take_in(b));
        let b = views(work, folded, &next, cx, Folding::Again);
        batch = batch.and(work.take_in(b));
        return Ok(FoldStep {
            outcome,
            batch,
            next,
        });
    }

    // The act goes at the end of the fold's order.
    let mut next = folded.clone();
    next.values.ancestry = ancestry;
    next.values.order.push(id);
    next.store_seq = work.seq();
    // Card T2 at the tip: every act held is among this act's ancestors, so the state folded so far IS
    // the fold of its own ancestors alone. An end that counts here is proved, and held from now on.
    let judged = judge(&mut next, None, work, cx, act);
    let ends = act_ends(act);
    let verdict = match &judged {
        Ok(()) => Verdict::Counted,
        Err(r) => Verdict::CountsForNothing(r.word.clone()),
    };
    if ends.is_some() && judged.is_ok() {
        next.hold_end(id, took(Some(&folded.people), &next, act));
    }
    // e. The verdict and the views, in the same batch.
    let b = record(work, &id, Judged { verdict, ends })?;
    batch = batch.and(work.take_in(b));
    if judged.is_err() {
        return Ok(FoldStep {
            outcome: FoldOutcome::Refused,
            batch,
            next,
        });
    }
    if next.people != folded.people
        || next.scope != folded.scope
        || !next.grant.stored_eq(&folded.grant)
    {
        next.sync_house_room_grants();
    }
    let b = wake_batch(work, folded, &next);
    batch = batch.and(work.take_in(b));
    let b = views(work, folded, &next, cx, Folding::OneStep);
    batch = batch.and(work.take_in(b));
    // f. The moved folded state.
    Ok(FoldStep {
        outcome: FoldOutcome::Counted,
        batch,
        next,
    })
}

/// The fold's word on one act: its verdict, and for an end of standing (card T2) the standing its
/// kind ends ([`kind_ends`]).
pub(crate) struct Judged {
    pub(crate) verdict: Verdict,
    pub(crate) ends: Option<Name>,
}

/// Writes the fold's word on one act: a verdict for an act that is no end; for an end a proof,
/// made once and kept for good (Vault's `record_end_proof`, which takes `Counted -> Proved` only
/// for a kind that ends a standing). An end proved on its own branch that THIS fold makes count
/// for nothing takes the one move out of `Proved` (Vault's `record_no_owner_left`): the end that
/// the proved ends of one moment would leave the vault without an Owner by, and an end whose
/// landing its own notion refuses (Machine's last full copy of one moment). The row then says what
/// the fold says in every order of arrival: over a row `Proved` at the tip, over a `Counted` row
/// and over a row that counts for nothing with another word, the row is this fold's word.
// TRIAL[join-vault-proved-end-lands-nothing]: Vault names its one move out of `Proved` for Grant's word alone (`record_no_owner_left`, `ActMove::NoOwnerLeft`); the fold takes it for every proved end that lands nothing, until Vault names the move for what it is.
fn record(view: &dyn View, id: &ActId, j: Judged) -> Result<Batch, Refusal> {
    match (j.ends, j.verdict) {
        (None, verdict) => log::record_verdict(view, id, verdict),
        (Some(_), Verdict::CountsForNothing(word))
            if word == core_grant::words::LAST_OWNER
                || log::verdict(view, id) == Some(Verdict::Proved) =>
        {
            log::record_no_owner_left(view, id, word)
        }
        (ends, verdict) => log::record_end_proof(view, id, ends.is_some(), verdict),
    }
}

/// Card T2: the standing an act of `kind` ends, by the Register field of the notion that keeps the
/// kind (the seam's `FoldRule::ends`), or `None` for an act that is no end.
pub(crate) fn kind_ends(kind: &Name) -> Option<Name> {
    core_people::acts::ends(kind)
        .or_else(|| core_machine::MachineFold.ends(kind))
        .or_else(|| core_grant::GrantRule.ends(kind))
}

/// Card T2 end classification for a specific act: includes payload-discriminated ends such as
/// `RolePowerChange { member: false }` (`Ends::RolePower`), while leaving `member: true` as a give.
pub(crate) fn act_ends(act: &SignedAct) -> Option<Name> {
    if act.body.kind == grant_kinds::ROLE_POWER_CHANGE
        || core_grant::circles::is_change(&act.body.kind)
    {
        return core_grant::ends_of(&act.body.kind, &act.body.payload).map(|e| e.standing());
    }
    kind_ends(&act.body.kind)
}

/// What an end that counted took: Machine's and Grant's ends say it from the act alone; People's is
/// read from People's part before the end and after it.
fn took(people_before: Option<&core_people::PeoplePart>, after: &Folded, act: &SignedAct) -> Took {
    if let Some(m) = core_machine::ends(act) {
        Took::Machine(m)
    } else if let Some(e) = core_grant::ends_of(&act.body.kind, &act.body.payload) {
        Took::Grant(e)
    } else {
        Took::People(
            people_before
                .map(|before| after.people.ended_since(before))
                .unwrap_or_default(),
        )
    }
}

/// One act judged where every act held is among its own ancestors (the tip of a step; the trunk of
/// a log): the state folded so far IS the fold of the act's ancestors alone, so an end that counts
/// here is proved (card T2) and held from now on. No state is copied: only People's part, and only
/// for an end of People's, whose rule does not say what it took.
fn judge_at_tip(f: &mut Folded, view: &dyn View, cx: &FoldContext<'_>, act: &SignedAct) -> Judged {
    let ends = act_ends(act);
    let end = ends.is_some();
    let people_before =
        (end && core_people::acts::ends(&act.body.kind).is_some()).then(|| f.people.clone());
    let verdict = match judge(f, None, view, cx, act) {
        Ok(()) if end => {
            let took = took(people_before.as_deref(), f, act);
            f.hold_end(act.id(), took);
            Verdict::Proved
        }
        Ok(()) => Verdict::Counted,
        Err(r) => Verdict::CountsForNothing(r.word),
    };
    Judged { verdict, ends }
}

/// The length of the TRUNK of `order` (Vault's order of a set of acts that holds every ancestor of
/// its acts): the acts from the first on that EVERY later act of the set was written after. No act
/// is of the same moment as an act of the trunk, so no end reaches one and no rule finds a rival of
/// one: the trunk folds in one pass, each act at the tip, as a step does. One walk of the order.
fn trunk_len(order: &[ActId], by_id: &BTreeMap<ActId, &SignedAct>) -> usize {
    // For each act: how many acts of the chain the order starts with it was written after (an act of the chain: itself too).
    let mut saw: BTreeMap<ActId, usize> = BTreeMap::new();
    let (mut chain, mut trunk) = (0usize, usize::MAX);
    for (i, id) in order.iter().enumerate() {
        let parents: &[ActId] = by_id.get(id).map_or(&[], |a| a.body.parents.as_slice());
        if chain == i && (i == 0 || parents.contains(&order[i - 1])) {
            chain = i + 1;
            saw.insert(*id, i + 1);
        } else {
            let reach = parents
                .iter()
                .filter_map(|p| saw.get(p))
                .copied()
                .max()
                .unwrap_or(0);
            trunk = trunk.min(reach);
            saw.insert(*id, reach);
        }
    }
    trunk.min(chain)
}

/// The keys an end of People's or Machine's would take standing from, for Vault's `end_spares_root`.
fn standing_taken(f: &Folded, act: &SignedAct) -> Vec<PublicKey> {
    let mut keys = core_people::acts::standing_taken(&f.people, act);
    keys.extend(core_machine::ends(act).and_then(|m| f.machine.record(&m).map(|r| r.key)));
    keys
}

/// One end of standing as the first pass left it.
struct Proof {
    /// The fold of the end's own ancestors alone (with the end in its ancestry): the state the
    /// end's rule is handed its values from, in the first pass and again in the second.
    at: Folded,
    /// What the end took; or the word it counts for nothing with, kept in the log as a proposal.
    took: Result<Took, Name>,
}

/// The log of `view` folded from its first act, in the two passes of card T2, with the fold's word
/// on each act. THE REFERENCE: (1) each end is proved on its own branch, by its signature and its
/// signer's standing in the fold of the end's own ancestors alone; (2) every other act is judged in
/// Vault's order against every proved end held. Anything faster must equal this.
pub(crate) fn fold_log(
    view: &dyn View,
    cx: &FoldContext<'_>,
) -> Result<(Folded, Vec<(ActId, Judged)>), Refusal> {
    let acts = log::acts(view);
    let by_id: BTreeMap<ActId, &SignedAct> = acts.iter().map(|a| (a.id(), a)).collect();
    // The WHOLE log's ancestry: VA-11 and VA-6 count every act this machine holds.
    fold_acts(
        view,
        cx,
        &by_id,
        Ancestry::of(acts.iter()),
        &mut BTreeMap::new(),
        true,
        None,
    )
}

/// [`fold_log`] by the reference alone, with no shorter way: what every shorter way must equal.
#[cfg(test)]
fn fold_log_by_the_reference(
    view: &dyn View,
    cx: &FoldContext<'_>,
) -> Result<(Folded, Vec<(ActId, Judged)>), Refusal> {
    let acts = log::acts(view);
    let by_id: BTreeMap<ActId, &SignedAct> = acts.iter().map(|a| (a.id(), a)).collect();
    fold_acts(
        view,
        cx,
        &by_id,
        Ancestry::of(acts.iter()),
        &mut BTreeMap::new(),
        false,
        None,
    )
}

/// The two passes over the acts of `acts`: the whole log, or the branch of one end. A proof is made
/// once for each end (its branch never changes) and kept in `proofs` for every fold that holds it.
///
/// `trunk_first`: the one shorter way. The TRUNK ([`trunk_len`]: the acts that every later act was
/// written after) is folded in ONE pass, each act judged at the tip as a step judges it, with no
/// proof kept and no state copied: for an act of the trunk the state folded so far is the fold of
/// its own ancestors alone, and no act is of its moment. The two passes run over the acts after
/// the trunk. A log that is one chain is all trunk. The reference folds no trunk.
///
/// `start`: for the branch of an end, the state at the trunk of the fold that asks for it. A branch
/// holds that whole trunk, first in its order (every later act was written after it), so its fold
/// goes on from there and folds only the acts after. The words answered are then of those acts only.
fn fold_acts(
    view: &dyn View,
    cx: &FoldContext<'_>,
    by_id: &BTreeMap<ActId, &SignedAct>,
    acts: Ancestry,
    proofs: &mut BTreeMap<ActId, Proof>,
    trunk_first: bool,
    start: Option<&Folded>,
) -> Result<(Folded, Vec<(ActId, Judged)>), Refusal> {
    let order = acts.order(&BTreeSet::new()).acts;
    let act_of = |id: &ActId| {
        by_id.get(id).copied().ok_or_else(|| {
            Refusal::new(
                crate::words::CANNOT_OPEN,
                "an act of the order is not in the log",
            )
        })
    };
    let trunk = if trunk_first {
        trunk_len(&order, by_id)
    } else {
        0
    };
    let (mut at_trunk, folded_before) = match start
        .filter(|s| s.values.order.len() <= trunk && order.starts_with(&s.values.order))
    {
        Some(s) => (s.clone(), s.values.order.len()),
        None => (Folded::base(view, &cx.tables.keys), 0),
    };
    let mut verdicts = Vec::with_capacity(order.len());
    for id in &order[folded_before..trunk] {
        let act = act_of(id)?;
        at_trunk.values.ancestry.add(act);
        verdicts.push((*id, judge_at_tip(&mut at_trunk, view, cx, act)));
        at_trunk.values.order.push(*id);
    }
    // The first pass, for the ends after the trunk. Vault's order has parents first, so every end
    // among an end's own ancestors is proved before it and the fold of its branch asks for no further proof.
    for id in &order[trunk..] {
        let act = act_of(id)?;
        if act_ends(act).is_none() || proofs.contains_key(id) {
            continue;
        }
        let (mut at, _) = fold_acts(
            view,
            cx,
            by_id,
            acts.branch_of(id),
            proofs,
            trunk_first,
            trunk_first.then_some(&at_trunk),
        )?;
        at.values.ancestry.add(act);
        let mut after = at.clone();
        let took = judge(&mut after, None, view, cx, act)
            .map(|()| took(Some(&at.people), &after, act))
            .map_err(|r| r.word);
        proofs.insert(*id, Proof { at, took });
    }
    at_trunk.values.ancestry = acts;
    at_trunk.store_seq = view.seq();
    if !at_trunk.values.catalogue_loaded {
        old_powers::sync_folded_grant_translations(&mut at_trunk, view, cx.tables, true);
    }
    if trunk == order.len() {
        at_trunk.sync_house_room_grants();
        return Ok((at_trunk, verdicts));
    }
    // The second pass: Vault's order, unchanged, against every proved end these acts hold.
    // THE OWNER'S RULING (1 Dec 2026): two Owners removing each other never leave a vault without an
    // Owner. When the proved ends of one moment together would leave no Owner, the end that comes
    // LATER in Vault's order counts for nothing, with Grant's word; the pass is then made again
    // without it, so that no act is reached by an end that does not count. It counts for nothing in
    // THIS fold only: on a branch that does not hold the other end, its proof stands.
    let mut no_owner_left: BTreeSet<ActId> = BTreeSet::new();
    'pass: loop {
        let mut f = at_trunk.clone();
        let mut rest = Vec::with_capacity(order.len() - trunk);
        // Every end of a machine's that Machine's rule for one moment made count for nothing at some act of this pass.
        let mut was_lost: BTreeSet<ActId> = BTreeSet::new();
        // Every Grant take-back landed in this pass so far, to catch earlier ends undone by Grant's `keep_an_owner`.
        let mut landed_grant_take_backs: Vec<ActId> = Vec::new();
        for id in &order[trunk..] {
            if let (Some(Proof { took: Ok(t), .. }), false) =
                (proofs.get(id), no_owner_left.contains(id))
            {
                f.hold_end(*id, t.clone());
            }
        }
        for id in &order[trunk..] {
            let act = act_of(id)?;
            let proposal = |f: &mut Folded| {
                // A proposal: only Vault's frame moves (the signer's sequence moves for every stored act).
                let _ = core_vault::fold_frame(&mut f.vault, act);
            };
            let (verdict, end) = match proofs.get(id) {
                Some(_) if no_owner_left.contains(id) => {
                    proposal(&mut f);
                    (
                        Verdict::CountsForNothing(core_grant::words::LAST_OWNER),
                        true,
                    )
                }
                Some(Proof { at, took: Ok(took) }) => {
                    let owned = !matches!(took, Took::Machine(_)) && !f.owners().is_empty();
                    let landed = land_proved(&mut f, at, took, view, cx, act);
                    if (owned && f.owners().is_empty() && !f.allows_zero_owners())
                        || landed
                            .as_ref()
                            .is_err_and(|r| r.word == core_grant::words::LAST_OWNER)
                    {
                        no_owner_left.insert(*id);
                        continue 'pass;
                    }
                    if landed.is_ok() && matches!(took, Took::Grant(core_grant::Ends::Grant(_))) {
                        let undone: Vec<ActId> = landed_grant_take_backs
                            .iter()
                            .copied()
                            .filter(|prev| !f.grant.has_take_back(prev))
                            .collect();
                        if !undone.is_empty() {
                            no_owner_left.extend(undone);
                            continue 'pass;
                        }
                        if f.grant.has_take_back(id) {
                            landed_grant_take_backs.push(*id);
                        }
                    }
                    match landed {
                        Ok(()) => (Verdict::Proved, true),
                        // The end's own notion refused the landing: it took nothing in this fold, so it
                        // counts for nothing with that notion's word, and `record` writes that word over
                        // whatever row the end had (also over a row `Proved` at the tip).
                        Err(r) => (Verdict::CountsForNothing(r.word), true),
                    }
                }
                Some(Proof {
                    took: Err(word), ..
                }) => {
                    proposal(&mut f);
                    (Verdict::CountsForNothing(word.clone()), true)
                }
                None => match judge(&mut f, None, view, cx, act) {
                    Ok(()) => (Verdict::Counted, false),
                    Err(r) => (Verdict::CountsForNothing(r.word), false),
                },
            };
            f.values.order.push(*id);
            rest.push((
                *id,
                Judged {
                    verdict,
                    ends: if end { act_ends(act) } else { None },
                },
            ));
            was_lost.extend(f.machine.ends_lost().map(|(end, _)| *end));
        }
        // Machine's word on every end of a machine's, read at the END of the pass: a later fold of Machine's can make
        // an end taken in before count for nothing, and can take a loser again (when the end it lost to counts for
        // nothing). The row of such an end says what the whole fold says, not what the fold said when it met the end.
        for (id, judged) in rest.iter_mut().filter(|(id, _)| was_lost.contains(id)) {
            judged.verdict = match f.machine.end_counts_for_nothing_because(id) {
                Some(_) => Verdict::CountsForNothing(core_machine::words::LAST_FULL_COPY),
                None => Verdict::Proved,
            };
        }
        // A give that counted and that a proved end of its moment then reached (Vault's order met the
        // give first): Grant's part says so (`EndCause::ReachedByEnd`), and the give counts for nothing
        // with the word it has when the order meets the end first.
        for (id, judged) in rest.iter_mut() {
            let kind = &act_of(id)?.body.kind;
            let give = judged.verdict == Verdict::Counted
                && (*kind == grant_kinds::GIVE || *kind == grant_kinds::GIVE_V2);
            // TRIAL[join-grant-of-give]: the id of the Grant a give makes is Grant's rule (the fingerprint of the act's id); until Grant names it (`grant_of_give(&ActId) -> GrantId`) it is written out here.
            if give
                && f.grant
                    .end_of(&GrantId::of(&[&id.0.to_stored()]))
                    .is_some_and(|e| e.cause == core_grant::EndCause::ReachedByEnd)
            {
                judged.verdict = Verdict::CountsForNothing(core_grant::words::CONCURRENT_TAKE_BACK);
            } else if judged.verdict == Verdict::Counted
                && *kind == grant_kinds::ROLE_POWER_CHANGE
                && f.grant.is_role_power_change_voided(id)
            {
                judged.verdict = Verdict::CountsForNothing(core_grant::words::CONCURRENT_TAKE_BACK);
            }
        }
        f.sync_house_room_grants();
        verdicts.extend(rest);
        return Ok((f, verdicts));
    }
}

/// The second pass for a proved end: what it takes lands on the state folded so far. Its rule is
/// handed the values of its own branch (`at`), and its signer is not judged again: a proved end
/// holds whichever branch wins, also when an end of the same moment took its signer's standing.
/// `Err`: the rule of the end's notion refused the landing (Grant's last Owner, a refusal of People's
/// `fold_proved_end`), and nothing landed: the caller gives the end that word as its verdict.
fn land_proved(
    f: &mut Folded,
    at: &Folded,
    took: &Took,
    view: &dyn View,
    cx: &FoldContext<'_>,
    act: &SignedAct,
) -> Result<(), Refusal> {
    let landed = judge(f, Some(at), view, cx, act);
    if landed.is_ok() {
        return landed;
    }
    // People's rule reads the signer's record from the part it folds into, so it refuses a proved end whose signer an
    // end of the same moment removed (two keys of one person that remove each other; a leave beside the removal of its
    // key). People's `fold_proved_end` writes what such an end writes (the roster's key state, the binding, the person's
    // standing, the end's act) without judging its signer again. A proved binding took the host's word for owning only.
    if matches!(took, Took::People(_)) {
        if landed
            .as_ref()
            .is_err_and(|r| r.word == core_people::words::LAST_OWNER)
        {
            return Err(Refusal::new(
                core_grant::words::LAST_OWNER,
                core_people::start::LOCK_OUT_WAY,
            ));
        }
        if act.body.kind != people_acts::KIND_HUMAN_BINDING {
            let handed = people_acts::Handed::new(at.rooting(), cx.times.authority);
            core_people::acts::fold_proved_end(&mut f.people, act, &handed, &at.values.ancestry)?;
        }
        grants_end_with_a_put_out(f, act);
        f.refresh_owners();
        if act.body.kind == people_acts::KIND_PERSON_PUT_OUT && f.owners().is_empty() {
            f.grant.note_zero_owners(lockout_override(at, cx, act));
        }
        return Ok(());
    }
    landed
}

// ---------------------------------------------------------------------------------------------
// b to d: standing, dispatch, the checks across notions
// ---------------------------------------------------------------------------------------------

/// Folds one framed act into `next`. `Err` is the word it counts for nothing with; then only
/// Vault's frame has moved (step 2nd design, E.6: the signer's sequence moves for every stored act).
///
/// `proved_at`: for an end the first pass proved (card T2), the fold of its own ancestors. Its
/// signer is not judged again, and its rule is handed its values from there.
fn judge(
    next: &mut Folded,
    proved_at: Option<&Folded>,
    view: &dyn View,
    cx: &FoldContext<'_>,
    act: &SignedAct,
) -> Result<(), Refusal> {
    if next.vault.state() == RootState::EmptyFolder {
        // Every store that holds an act has had its first commit.
        next.vault = VaultPart::made().into();
    }
    // Vault's frame checks the signature, once, and answers the act's verified parts. A frame that
    // refuses moves nothing of Vault's part (its one write is its last line), so no copy is made.
    let parts = match (core_vault::fold_frame(&mut next.vault, act), proved_at) {
        (Ok(parts), _) => Some(parts),
        (Err(r), None) => return Err(r),
        // A proved end was framed on its own branch; a frame that refuses it here moves nothing of Vault's.
        (Err(_), Some(_)) => None,
    };
    // The owner's ruling of 1 Dec 2026: the holder of the root always stays. Asked before an end of
    // People's or Machine's is proved.
    let root_stays = match proved_at {
        None if act_ends(act).is_some() => {
            core_vault::end_spares_root(&next.vault, &standing_taken(next, act)).err()
        }
        _ => None,
    };

    // b. The signer's standing as the act knew it: at its parents (VA-11), by the records of the
    // notion that keeps each kind of key.
    // Card T2 (gate-g4-13 closed): every proved end held is asked, also one that sorts after this act.
    if proved_at.is_none()
        && act.body.kind != KIND_FIRST_ACT
        && !signs_before_standing(act)
        && !signer_stood(next, act)
    {
        return Err(Refusal::new(
            SIGNER_WITHOUT_STANDING,
            "the signer's key did not stand at this act's parents",
        ));
    }

    if let Some(root_stays) = root_stays {
        // The rule's own refusal is the act's word; an end the rule would count is refused here.
        dispatch(&mut next.clone(), proved_at, view, cx, act, parts)?;
        return Err(root_stays);
    }
    dispatch(next, proved_at, view, cx, act, parts)?;
    after_counted(next, view, cx, act);
    Ok(())
}

/// c and d. The kind's notion. A refusal leaves every part as it was: People's, Grant's, Machine's,
/// Secret's and Scope's rules say so of their own part ("on a refusal the part is unchanged") and
/// fold straight into it; Vault's and Setting's own kinds, which are few, fold into a copy. The one
/// refusal that moves a part: an end of a machine's that loses its moment, which Machine folds `Ok`
/// and keeps as lost (and which may turn other ends of that moment) before the fold gives it its word.
fn dispatch(
    next: &mut Folded,
    proved_at: Option<&Folded>,
    view: &dyn View,
    cx: &FoldContext<'_>,
    act: &SignedAct,
    parts: Option<ActParts>,
) -> Result<(), Refusal> {
    match kind_owners().get(&act.body.kind) {
        Some(KindOwner::Vault) => fold_vault(next, act),
        Some(KindOwner::People) => person_entry::fold_people(next, proved_at, view, cx, act),
        Some(KindOwner::Grant) => fold_grant(next, proved_at, view, cx, act),
        Some(KindOwner::Machine) => machine_entry::fold_machine(next, proved_at, view, cx, act),
        Some(KindOwner::Setting) => fold_setting(next, view, cx, act, parts),
        Some(KindOwner::Secret) => fold_secret(next, act),
        Some(KindOwner::Replica) => fold_replica(next, act),
        Some(KindOwner::Scope) => fold_scope(next, view, cx, act, parts),
        Some(KindOwner::Pack) => fold_pack(next, view, cx, act),
        Some(KindOwner::Checkin) => once_yes::fold_checkin(next, view, cx, act),
        None => Err(Refusal::new(
            KIND_NOT_OWNED,
            format!("no notion keeps the rule of {}", act.body.kind),
        )),
    }
}

/// A kind whose signer is the key the act itself brings in (People's `Signer::NewKey`: the
/// invitee's accept). That key has no standing before the act, so check (b) lets it through and
/// People's rule judges it: the inviter's co-signature over the invitation, the inviter's power at
/// the act's parents, and the key bound in the same act (People's notes, second pass, item 1).
fn signs_before_standing(act: &SignedAct) -> bool {
    core_people::signer_of(&act.body.kind).is_some_and(|w| w.signs_before_standing())
}

/// What the values made once per state become after an act counted.
fn after_counted(f: &mut Folded, view: &dyn View, cx: &FoldContext<'_>, act: &SignedAct) {
    f.rooted = f.vault.is_rooted();
    if let Some(root) = f.vault.root() {
        f.values.last_root = Some(root.key);
    }
    // No Grant is scanned here: the Owners are read when a rule or a view next asks for them.
    f.refresh_owners();
    if act.body.kind == KIND_FIRST_ACT || core_setting::ACT_KINDS.contains(&act.body.kind) {
        f.refresh_role_table(view, &cx.tables.keys);
    }
    if act.body.kind == KIND_FIRST_ACT || act.body.kind == core_pack::ACT_INSTALL {
        old_powers::sync_folded_grant_translations(f, view, cx.tables, true);
    } else if core_setting::ACT_KINDS.contains(&act.body.kind)
        || core_grant::ACT_KINDS.contains(&act.body.kind)
        || core_people::ACT_KINDS.contains(&act.body.kind)
    {
        old_powers::sync_folded_grant_translations(f, view, cx.tables, false);
    }
}

/// Whether the signer's key stood for the act: the act that started its standing is among the act's
/// ancestors and every proved end of it held here had seen the act (VA-11 as card T2 amends it). The root is Vault's
/// (`RootKey::since`), a person's key People's (`stood_at`), a machine's key Machine's (`stood_at`);
/// the Gate keeps no record of its own (gate-g4-1 closed).
fn signer_stood(f: &Folded, act: &SignedAct) -> bool {
    let key = &act.body.signer;
    let (parents, ancestry) = (&act.body.parents, &f.values.ancestry);
    let id = act.id();
    f.vault
        .root()
        .is_some_and(|r| r.key == *key && (r.since == id || ancestry.is_ancestor(&r.since, &id)))
        || key_stood_for(f, key, act)
        || f.machine
            .machine_of_key(key)
            .is_some_and(|m| f.machine.stood_for(&m, &id, parents, ancestry))
}

/// Whether a person's key stood for the act: its start among the act's ancestors, and no end of it proved anywhere in
/// the log (card T2's first pass) that had not seen the act, unless that end was lifted for it.
fn key_stood_for(f: &Folded, key: &PublicKey, act: &SignedAct) -> bool {
    let (parents, ancestry, id) = (&act.body.parents, &f.values.ancestry, act.id());
    f.people.stood_for(key, &id, parents, ancestry)
        && !f.values.ends.of_key(&f.people, key).any(|end| {
            ancestry.reaches(&end, &id) && !f.people.end_lifted(key, &end, parents, ancestry)
        })
}

/// Whether some act of the fold ever made the key known: a root (now or in the succession), a
/// person's key whose standing started, a machine's key that stood. An act by any other key waits.
fn signer_known(f: &Folded, key: &PublicKey) -> bool {
    f.vault.root().is_some_and(|r| r.key == *key)
        || f.values.last_root == Some(*key)
        || f.vault
            .succession()
            .iter()
            .any(|s| s.to == *key || s.from == Some(*key))
        || f.people.key_standing_acts(key).0.is_some()
        || f.machine
            .machine_of_key(key)
            .is_some_and(|m| f.machine.standing_acts(&m).0.is_some() || f.machine.is_in(&m))
}

/// WHOM THE SIGNER PROVES at the act's parents: People's one answer (card T23), the same value for
/// every notion's rule. Card T2: our host's word for owning does not reach an act that the first
/// owner key's own binding, held here proved, had not seen.
pub(super) fn signer_proves(f: &Folded, act: &SignedAct) -> Option<core_people::SignerProves> {
    let seen = core_people::SignerSeen::of(&f.people, act, &f.values.ancestry)
        .signing_people_in(signs_people_in(f, act), &f.values.ends.people);
    let proves = core_people::whom_signer_proves(&f.people, &f.rooting(), &seen)?;
    let id = act.id();
    let host_word_ended = proves.by == core_people::ProvedBy::FirstOwnerSignIn
        && f.values
            .ends
            .of_host_word()
            .any(|end| f.values.ancestry.reaches(&end, &id));
    (!host_word_ended).then_some(proves)
}

/// The person the signer proves, for the rules that ask only whom.
pub(super) fn signer_person(f: &Folded, act: &SignedAct) -> Option<PersonId> {
    signer_proves(f, act).map(|p| p.person)
}

/// People's answer in the form Grant's fold takes it, with why an act is nobody's in Grant's words:
/// our host's key once the vault holds an owner key; any other key.
fn signer_proves_for_grant(f: &Folded, act: &SignedAct) -> core_grant::fold::SignerProves {
    core_grant::fold::SignerProves::of(signer_proves(f, act), || {
        if host_word_ended(f, act) {
            Refusal::new(
                core_grant::words::OWNER_KEY_REQUIRED,
                "the vault holds an owner key: our host's word no longer counts for owning",
            )
        } else {
            Refusal::new(
                core_grant::words::SIGNER_UNKNOWN,
                "the key that signed speaks for nobody who is in the vault",
            )
        }
    })
}

/// Card T23: the machine whose key signed, when the act names an actor and Grant says that machine
/// held the power to sign people in as the act knew the Grants. `None` for every other signer.
pub(super) fn signs_people_in(f: &Folded, act: &SignedAct) -> Option<Id> {
    act.body.actor?;
    let m = signer_machine(f, act)?;
    let at = act_at(f, act.id(), act);
    let (holder, power) = (
        Holder::machine(m.0),
        core_decls::grant::powers::SIGN_PEOPLE_IN,
    );
    core_grant::judge_act(
        &holder,
        &power,
        &Reach::Vault,
        &f.grant,
        f.role_table(),
        &f.people,
        &ParentChain::default(),
        act.body.at,
        &at,
    )
    .is_yes()
    .then_some(m.0)
}

/// The machine the signing key is, when that machine stood for the act.
pub(super) fn signer_machine(f: &Folded, act: &SignedAct) -> Option<MachineId> {
    let m = f.machine.machine_of_key(&act.body.signer)?;
    f.machine
        .stood_for(&m, &act.id(), &act.body.parents, &f.values.ancestry)
        .then_some(m)
}

/// Card T24: the machine at the vault's root as the act knew it: the machine the rooting commit
/// names, while it stood for the act. A hold counts only when it names this machine to settle it.
// TRIAL[join-T24-root-handed-on]: after a hand-over of the root (VA-6) the card has the new root's machine settle; Vault's part names the new root by its key and Machine's part names no machine for it, so the machine that made the vault stays the answer until Machine says which machine holds a handed-on root.
pub(super) fn root_machine_at(f: &Folded, act: &SignedAct) -> Option<MachineId> {
    let m = f.machine.first_machine()?;
    f.machine
        .stood_for(&m, &act.id(), &act.body.parents, &f.values.ancestry)
        .then_some(m)
}

/// Grant's judgement of the signer for `power` over the whole vault, at the act's parents, made
/// with the role table read once for this state.
pub(super) fn signer_holds(f: &Folded, act: &SignedAct, power: &Name) -> Power {
    match signer_person(f, act) {
        Some(person) => person_holds(f, act, person, power),
        None => Power::Lacks,
    }
}

/// One act as Grant's judgement meets it in the second pass: its id, its parents, the ancestry, and
/// every end of a Grant the first pass proved.
pub(crate) fn act_at<'a>(f: &'a Folded, id: ActId, act: &'a SignedAct) -> ActAt<'a> {
    ActAt {
        act: id,
        parents: &act.body.parents,
        ancestry: &f.values.ancestry,
        ends: &f.values.ends.grant,
    }
}

/// Whether `person` was an Owner as the act knew the Grants: an Owner by Grant's answer, whose
/// Grant of the Owner's role stood for the act (its give among the act's ancestors, no proved end
/// of it that had not seen the act). A give of the same moment that the fold met first does not
/// make the signer an Owner for this act.
// TRIAL[join-owner-at]: Grant keeps this question private (`owner_grant_at`); until it gives `is_owner_at(person, part, people, &ActAt)`, the Gate asks `is_owner` and then `stands_for` of the person's Grants of the Owner's role.
pub(super) fn owner_at(f: &Folded, act: &SignedAct, person: PersonId) -> bool {
    let at = act_at(f, act.id(), act);
    crate::setting_authority::holder_is_owner_for_act(
        f,
        Holder::person(person),
        &act.body.kind,
        act.body.at,
        Some(&at),
    )
}

/// Card T24: the signer acts AS AN OWNER for this act: People's one answer proves the person at
/// owner grade (a bound owner key, the kit with its second signature, the first Owner's sign-in;
/// never the box's key alone, never a limited key), and that person was an Owner as the act knew
/// the Grants. The one question for Setting, Secret, Scope, Replica and Vault's kit.
pub(super) fn owner_grade_at(
    f: &Folded,
    act: &SignedAct,
    proves: &core_people::SignerProves,
) -> bool {
    proves.owner_grade() && owner_at(f, act, proves.person)
}

/// Our host's key on a vault that holds an owner key: its word for owning has ended.
fn host_word_ended(f: &Folded, act: &SignedAct) -> bool {
    f.rooting()
        == (core_people::Rooting::Hosted {
            host: act.body.signer,
        })
        && f.people.owner_key_required()
}

/// The switch review's second HIGH, the sequences reading's MED: the policy was stated again AFTER the join act
/// `join` BY AN OWNER: every head of the slot is, or descends from, a counted act on the policy written after `join`
/// whose signer acted as an Owner for it (People's proof at owner grade, an Owner as the act knew the Grants:
/// [`owner_grade_at`]). A Grant holder's tightening lifts no hold on a backup's policy, and one written after the
/// Owner's restatement brings no hold back. Walks the acts after the join (a vault restored from a backup only).
/// What it can NOT reach: a row other than the log's acts and verdicts.
pub(crate) fn policy_restated_by_an_owner(f: &Folded, view: &dyn View, join: &ActId) -> bool {
    let slot = core_setting::SlotId {
        key: core_secret::policy::KEY_CRYPTO_POLICY,
        place: core_setting::SettingPlace::Vault,
    };
    let ancestry = &f.values.ancestry;
    let by_an_owner = |id: &ActId| {
        ancestry.is_ancestor(join, id)
            && log::verdict(view, id) == Some(Verdict::Counted)
            && log::act(view, id).is_some_and(|act| {
                crate::crypto_policy::writes_the_policy(&act.body.kind, &act.body.payload)
                    && signer_proves(f, &act).is_some_and(|p| owner_grade_at(f, &act, &p))
            })
    };
    let heads = f.setting.heads(&slot);
    !heads.is_empty()
        && heads
            .into_iter()
            .map(ActId)
            .all(|head| by_an_owner(&head) || ancestry.ancestors(&head).iter().any(by_an_owner))
}

/// Grant's judgement of `person` for `power` over the whole vault, as the act knew the Grants.
// Grant's `judge_act` (card T2): a Grant counts only when its start is among the act's ancestors and
// every proved end of it held here has the act among its own ancestors. The time is the act's own
// stamp, never a reader's clock: a Grant that runs out later does not change the fold at a reopen.
pub(super) fn person_holds(f: &Folded, act: &SignedAct, person: PersonId, power: &Name) -> Power {
    let verdict = core_grant::judge_act(
        &Holder::person(person),
        power,
        &Reach::Vault,
        &f.grant,
        f.role_table(),
        &f.people,
        &ParentChain::default(),
        act.body.at,
        &act_at(f, act.id(), act),
    );
    if verdict.is_yes() {
        Power::Holds
    } else {
        Power::Lacks
    }
}

fn fold_vault(f: &mut Folded, act: &SignedAct) -> Result<(), Refusal> {
    // Card T24: Vault is handed the kit only when the act shows the kit's second signature (People's
    // `signed_by_kit`: the box's key alone proves no kit) and the person whose recovery root signed
    // was an Owner as the act knew the Grants.
    // TRIAL[vault-11]: the anchor of the owner's printed kit is People's.
    let kit_anchor = f
        .people
        .recovery_root_holder(&act.body.signer)
        .filter(|owner| f.people.signed_by_kit(&act.body) && owner_at(f, act, *owner))
        .map(|_| act.body.signer);
    let mut vault = f.vault.clone();
    // The switch review's first HIGH, bound to the enrolment: every pin act but the root's own OFFERS a key's pins,
    // which stand only at the act that binds the key when that act builds on the offer (`pins_at_binding`); the root's
    // pin act stays Vault's rule of the root.
    let offered = core_vault::offered_pins(act)
        .map(|(key, _)| key)
        .filter(|key| {
            f.vault
                .root()
                .is_none_or(|r| r.key != act.body.signer || r.key != *key)
        });
    match offered {
        // An offer is refused once a binding of its key is among its own ancestors; one beside a binding waits for a
        // binding on its own branch (S3 of the pin line).
        Some(key) => core_vault::fold_pins_offered(
            &mut vault,
            act,
            f.people.key_bound_among(&key, |bound| {
                f.values.ancestry.is_ancestor(bound, &act.id())
            }),
        )?,
        None => core_vault::fold_act(
            &mut vault,
            act,
            &core_vault::Handed {
                ancestry: &f.values.ancestry,
                kit_anchor,
            },
        )?,
    }
    f.vault = vault;
    if act.body.kind == KIND_FIRST_ACT {
        // VA-12: from the rooting on every part is the log's. The rooting commit's acts fold
        // into empty parts (People's and Grant's notes): a part made from rows would give the
        // first Grants twice.
        f.people = Default::default();
        f.grant = Default::default();
        f.machine = Default::default();
        f.setting = Default::default();
        f.secret = Default::default();
        f.copies = Default::default();
        f.scope = Default::default();
        f.once_yes = Default::default();
        std::sync::Arc::make_mut(&mut f.values.setting_act_signers).clear();
        std::sync::Arc::make_mut(&mut f.values.batch_pack_once_spent).clear();
        f.clear_install_presets();
        f.hold_machine_ends_again();
    }
    Ok(())
}

/// S1 of the pin line for a give of the Owner's role over the vault: while line 2 stands among the give's ancestors,
/// every live key of owner grade of the person given it, bound by an act among them, holds pins among them (a key
/// bound beside the give is not asked: the verdict is the give's ancestry's). What it can NOT reach: a give of any
/// other role, a recovery root.
fn owner_keys_pinned_at_give(
    f: &Folded,
    cx: &FoldContext<'_>,
    act: &SignedAct,
    person: &PersonId,
) -> Result<(), Refusal> {
    let (id, ancestry) = (act.id(), &f.values.ancestry);
    let asked = |key: &PublicKey| {
        f.people
            .key_record(key)
            .is_some_and(|r| r.class != core_people::KeyClass::RecoveryRoot)
            && f.people
                .key_bound_among(key, |bound| ancestry.is_ancestor(bound, &id))
    };
    let unpinned = f.people.owner_keys_of(person).into_iter().filter(asked);
    let Some(key) = unpinned
        .into_iter()
        .find(|key| f.vault.pins_among(key, &f.values.ancestry, &id).is_none())
    else {
        return Ok(());
    };
    let line =
        crate::crypto_policy::line_among(&f.setting, &cx.tables.keys, &f.values.ancestry, &id);
    if line < core_secret::SIGNATURE_FORMAT_DUAL {
        return Ok(());
    }
    let why = format!(
        "line {line} stands among the give's ancestors and the person's owner key {} holds no pins: that key is removed, or the Owner's Grant waits",
        key.id()
    );
    Err(Refusal::new(
        core_secret::words::POLICY_LINE_OWNER_KEY_NOT_PINNED,
        why,
    ))
}

/// The lead's ruling on a let-back-in, at both landings of a put-out that counted (this fold and a proved end's second
/// pass): Grant ends every Grant of the person put out or who left, their yeses over others' own data too
/// (`core_grant::fold::holder_went_out`), so a let-back-in revives none. A give folded later that had not seen the
/// put-out is ended by Grant's own fold. It reaches no Grant of anyone else.
pub(super) fn grants_end_with_a_put_out(f: &mut Folded, act: &SignedAct) {
    if act.body.kind != people_acts::KIND_PERSON_PUT_OUT {
        return;
    }
    if let Some(out) = act.read::<people_acts::PutOut>() {
        core_grant::fold::holder_went_out(&mut f.grant, out.person, Some(act.id()));
        f.refresh_owners();
    }
}

#[allow(dead_code)]
pub(super) fn ancestors_of_act(ancestry: &core_vault::Ancestry, act: &SignedAct) -> BTreeSet<Id> {
    let mut out = BTreeSet::new();
    for parent in &act.body.parents {
        out.insert(parent.0);
        out.extend(ancestry.ancestors(parent).into_iter().map(|a| a.0));
    }
    out
}

/// Signed-act Owner-access predicate evaluated from verified signer and parent authority alone,
/// preserving deterministic historical replay (no wall clock, no local rows).
#[allow(dead_code)]
pub(crate) fn signer_owner_access(
    f: &Folded,
    cx: &FoldContext<'_>,
    act: &SignedAct,
    verb: &Name,
) -> core_decls::grant::OwnerAccess {
    signer_owner_access_at(f, cx, act, verb, &Reach::Vault)
}

/// Reconstructs the actual Project [`ParentChain`] for `reach` from `view` and the folded state
/// `s` at the act's parents (never returning an empty chain for a Project whose revisions exist).
pub(crate) fn project_chain_at(view: &dyn View, s: &Folded, reach: Option<Reach>) -> ParentChain {
    let Some(Reach::At(place)) = reach else {
        return ParentChain::default();
    };
    match place.project {
        core_rows::scope::Axis::Whole => ParentChain::alone(place),
        core_rows::scope::Axis::One(project) => {
            let pid = core_project::ProjectId(project);
            if let Ok(chain) = core_project::parent_chain(view, pid) {
                return chain;
            }
            let batch = core_project::moves::fold_unfolded(view, &project_handed(s));
            if !batch.is_empty() {
                let mut overlay = Work::new(view);
                overlay.take_in(batch);
                if let Ok(chain) = core_project::parent_chain(&overlay, pid) {
                    return chain;
                }
            }
            ParentChain::alone(place)
        }
    }
}

/// Signed-act Owner-access predicate evaluated at `reach` from verified signer and parent
/// authority alone, preserving deterministic historical replay (no wall clock, no local rows).
pub(crate) fn signer_owner_access_at(
    f: &Folded,
    cx: &FoldContext<'_>,
    act: &SignedAct,
    verb: &Name,
    reach: &Reach,
) -> core_decls::grant::OwnerAccess {
    signer_owner_access_at_chain(f, cx, act, verb, reach, &ParentChain::default())
}

pub(super) fn signer_owner_access_at_chain(
    f: &Folded,
    cx: &FoldContext<'_>,
    act: &SignedAct,
    verb: &Name,
    reach: &Reach,
    chain: &ParentChain,
) -> core_decls::grant::OwnerAccess {
    if act.body.actor.is_some() || signer_machine(f, act).is_some() {
        return core_decls::grant::OwnerAccess::Closed;
    }
    let Some(proves) = signer_proves(f, act) else {
        return core_decls::grant::OwnerAccess::Closed;
    };
    let id = act.id();
    let ancestors = ancestors_of_act(&f.values.ancestry, act);
    let at = act_at(f, id, act);
    let setting_open = owner_open_setting_among(f, &cx.tables.keys, verb, &ancestors);
    let input = core_grant::judge::OwnerAccessAtIn {
        caller: Some(proves.person),
        direct_eligible: proves.owner_grade(),
        verb,
        at: reach,
        grants: &f.grant,
        people: &f.people,
        chain,
        act_moment: act.body.at,
        act: &at,
        setting_open,
    };
    core_grant::judge::owner_access_at(&input)
}

/// Converts a primary [`core_grant::ActPowerSource`] into the body/fold [`GrantBasis`].
pub fn grant_basis_of_source(source: &core_grant::ActPowerSource) -> core_decls::grant::GrantBasis {
    let giver_person = |g: &core_grant::Giver| match g {
        core_grant::Giver::Person(p) => Some(*p),
        core_grant::Giver::Root | core_grant::Giver::Build { .. } => None,
    };
    match source {
        core_grant::ActPowerSource::Owner { grant } => {
            core_decls::grant::GrantBasis::Owner { grant: *grant }
        }
        core_grant::ActPowerSource::Role {
            role,
            membership_grant,
            giver,
            from_default,
            ..
        } => core_decls::grant::GrantBasis::Role {
            role: role.clone(),
            membership_grant: *membership_grant,
            giver: giver_person(giver),
            from_default: *from_default,
        },
        core_grant::ActPowerSource::Explicit { grant, giver, .. } => {
            core_decls::grant::GrantBasis::Explicit {
                grant: *grant,
                giver: giver_person(giver),
            }
        }
        core_grant::ActPowerSource::LegacyVaultOpening { grant, giver, .. } => {
            core_decls::grant::GrantBasis::LegacyOpening {
                grant: *grant,
                giver: giver_person(giver),
            }
        }
    }
}

/// Unified historical Grant act-power check for signed-act fold entries (`machine.name_set`,
/// `people.person_let_back_in`, `scope.*`, `grant.pact_*`), reconstructing actual Project ancestry
/// and judging through `Folded::act_power_at`.
pub(crate) fn signer_act_power_opened_at(
    f: &Folded,
    view: &dyn View,
    cx: &FoldContext<'_>,
    act: &SignedAct,
    verb: &Name,
    reach: &Reach,
) -> core_decls::grant::GrantBasis {
    if act.body.actor.is_some() || signer_machine(f, act).is_some() {
        return core_decls::grant::GrantBasis::None;
    }
    let Some(proves) = signer_proves(f, act) else {
        return core_decls::grant::GrantBasis::None;
    };
    let chain = project_chain_at(view, f, Some(*reach));
    if let Some(desc) = f.act_power_descriptor(cx.tables, verb) {
        let id = act.id();
        let at = act_at(f, id, act);
        let query = core_grant::ActPowerQuery {
            descriptor: &desc,
            holder: Holder::person(proves.person),
            reach,
            chain: &chain,
            route: core_grant::ActPowerRoute::Historical {
                direct_owner_eligible: proves.owner_grade(),
                signer_excluded: false,
            },
            context: core_grant::ActPowerContext::Historical {
                act_moment: act.body.at,
                act: &at,
            },
            role_presets: None,
        };
        return match f.act_power_at(&query) {
            core_grant::ActPowerJudgement::Allowed(allowed) if !allowed.proposal_only => allowed
                .primary()
                .map(grant_basis_of_source)
                .unwrap_or(core_decls::grant::GrantBasis::None),
            core_grant::ActPowerJudgement::Allowed(_)
            | core_grant::ActPowerJudgement::Missing(_) => core_decls::grant::GrantBasis::None,
        };
    }
    core_decls::grant::GrantBasis::None
}

/// True when `act`'s signer holds a live `GrantKind::Proposal` grant for `verb`'s act power at
/// `reach` among `act`'s ancestors (never grants autonomous execution; only enables an authorized
/// non-proposal holder's ordinary `ApproveOnce` to count).
pub(super) fn signer_act_power_proposal_at(
    f: &Folded,
    view: &dyn View,
    cx: &FoldContext<'_>,
    act: &SignedAct,
    verb: &Name,
    reach: &Reach,
) -> bool {
    if act.body.actor.is_some() || signer_machine(f, act).is_some() {
        return false;
    }
    let Some(proves) = signer_proves(f, act) else {
        return false;
    };
    let chain = project_chain_at(view, f, Some(*reach));
    if let Some(desc) = f.act_power_descriptor(cx.tables, verb) {
        let id = act.id();
        let at = act_at(f, id, act);
        let query = core_grant::ActPowerQuery {
            descriptor: &desc,
            holder: Holder::person(proves.person),
            reach,
            chain: &chain,
            route: core_grant::ActPowerRoute::Historical {
                direct_owner_eligible: proves.owner_grade(),
                signer_excluded: false,
            },
            context: core_grant::ActPowerContext::Historical {
                act_moment: act.body.at,
                act: &at,
            },
            role_presets: None,
        };
        return matches!(
            f.act_power_at(&query),
            core_grant::ActPowerJudgement::Allowed(allowed) if allowed.proposal_only
        );
    }
    false
}

/// Historical non-proposal act-power check for a named `person` (such as the signer of an
/// ordinary `checkin.once_yes` approval) evaluated at `act`'s parents and stamp through
/// `Folded::act_power_at`. Includes shipped role defaults where the active descriptor declares
/// them (shut / Owner-only descriptors have empty `role_defaults`), and never counts a
/// proposal-only Grant (`allowed.proposal_only`).
pub(super) fn person_holds_act_power_non_proposal_at(
    f: &Folded,
    view: &dyn View,
    cx: &FoldContext<'_>,
    act: &SignedAct,
    person: PersonId,
    verb: &Name,
    reach: &Reach,
) -> bool {
    if !f.people.is_in(&person) {
        return false;
    }
    let chain = project_chain_at(view, f, Some(*reach));
    if let Some(desc) = f.act_power_descriptor(cx.tables, verb) {
        let id = act.id();
        let at = act_at(f, id, act);
        let query = core_grant::ActPowerQuery {
            descriptor: &desc,
            holder: Holder::person(person),
            reach,
            chain: &chain,
            route: core_grant::ActPowerRoute::Historical {
                direct_owner_eligible: false,
                signer_excluded: false,
            },
            context: core_grant::ActPowerContext::Historical {
                act_moment: act.body.at,
                act: &at,
            },
            role_presets: None,
        };
        return matches!(
            f.act_power_at(&query),
            core_grant::ActPowerJudgement::Allowed(allowed) if !allowed.proposal_only
        );
    }
    false
}

#[allow(dead_code)]
fn owner_open_setting_among(
    f: &Folded,
    keys: &core_setting::KeyTable,
    verb: &Name,
    ancestors: &BTreeSet<Id>,
) -> bool {
    use core_decls::setting::{SetBy, SlotStanding, Value};
    let Some(key) = core_decls::grant::owner_open_key(verb.as_str()) else {
        return false;
    };
    let Some(decl) = keys.get(&key) else {
        return false;
    };
    if !old_powers::is_valid_legacy_owner_open_decl(decl)
        || f.setting.mark_among(&key, ancestors).unwrap_or(decl.set_by) != SetBy::Risky
    {
        return false;
    }
    let slot = core_setting::SlotId {
        key,
        place: core_setting::SettingPlace::Vault,
    };
    matches!(
        f.setting.read_among(
            &slot,
            keys,
            &core_setting::SlotRead::Value(Value::Bool(false)),
            ancestors,
        ),
        Some((
            core_setting::SlotRead::Value(Value::Bool(true)),
            SlotStanding::Settled,
            ref heads,
        )) if !heads.is_empty()
    )
}

fn grant_act_reach(s: &Folded, act: &SignedAct) -> Option<Reach> {
    core_grant::place_of_act(&act.body.kind, &act.body.payload).or_else(|| {
        (act.body.kind == grant_kinds::TAKE_BACK)
            .then(|| act.read::<core_grant::fold::TakeBack>())
            .flatten()
            .and_then(|t| s.grant.grant(&t.grant).map(|(g, _)| g.reach))
    })
}

fn fold_grant(
    f: &mut Folded,
    proved_at: Option<&Folded>,
    view: &dyn View,
    cx: &FoldContext<'_>,
    act: &SignedAct,
) -> Result<(), Refusal> {
    let k = &act.body.kind;
    let (history, proves, chain) = {
        let s: &Folded = proved_at.unwrap_or(f);
        // d. Grant's first Grants need no Grant (none exists) and Grant cannot see Vault's part: the
        // Gate checks that the key that roots the vault signed them.
        if *k == grant_kinds::FIRST_GRANTS
            && s.vault.root().is_none_or(|r| r.key != act.body.signer)
        {
            return Err(Refusal::new(
                NOT_THE_ROOT,
                "the vault's first Grants are signed by the key that roots it",
            ));
        }
        // d. Grant's holder is a plain id (TRIAL[grant-1]): a give to a person or a machine that is
        // not in counts for nothing.
        let holder = if *k == grant_kinds::GIVE {
            act.read::<Give>().map(|g| g.holder)
        } else if *k == grant_kinds::GIVE_V2 {
            act.read::<core_grant::GiveV2>()
                .and_then(|g| match g.target {
                    core_grant::GrantTarget::Direct(h) => Some(h),
                    core_grant::GrantTarget::Conditional(_) => None,
                })
        } else {
            None
        };
        if let Some(holder) = holder {
            let holder_in = match holder.kind {
                HolderKind::Person => s.people.is_in(&PersonId(holder.id)),
                HolderKind::Machine => s.machine.is_in(&MachineId(holder.id)),
                // Pack sits above Grant and the fold holds no catalogue: an installed pack is not checked here.
                HolderKind::Pack => true,
            };
            if !holder_in {
                return Err(Refusal::new(
                    HOLDER_NOT_IN,
                    "a Grant is given to a person or a machine that is in",
                ));
            }
        }
        let history = s.values.ancestry.ancestors(&act.id());
        if *k == grant_kinds::CIRCLE
            && let Some(set) = act.read::<core_grant::ChangeSet>()
            && let core_grant::Change::Circle(circle) = set.change
            && let Reach::At(area) = circle.reach
        {
            use crate::judge::setting_proposal::{check_circle, setting_context};
            let actor = signer_person(s, act).map(|p| p.0);
            let known = history.iter().map(|id| id.0).collect();
            let context = setting_context(s, area, actor).among(&known);
            check_circle(
                &context,
                &cx.tables.keys,
                &core_decls::grant::keys::CIRCLE_VISIBILITY,
                &circle.id.place(),
            )?;
        }
        if *k == grant_kinds::ROLE_POWER_CHANGE {
            let change = act.read::<core_grant::RolePowerChange>().ok_or_else(|| {
                Refusal::new(
                    core_grant::words::PAYLOAD_UNREADABLE,
                    "the RolePowerChange payload does not decode",
                )
            })?;
            if change
                .observed_basis
                .iter()
                .any(|obs| !history.contains(obs))
            {
                return Err(Refusal::new(
                    SEEN_NOT_ANCESTOR,
                    "a RolePowerChange names an observed basis it was not written after",
                ));
            }
            let registered = old_powers::active_descriptors_for(s, cx.tables)
                .iter()
                .any(|d| *d.branch_power() == change.power);
            if !registered {
                return Err(Refusal::new(
                    core_grant::words::MISSING_POWER,
                    format!("act power {} is not registered in force", change.power),
                ));
            }
        }
        let chain = project_chain_at(view, s, grant_act_reach(s, act));
        // Grant judges a narrowing and a take-back on their target as it stood at the act's own parents: the history is the act's own ancestors.
        (history, signer_proves_for_grant(s, act), chain)
    };
    // The values of the state folded so far, or of a proved end's own branch; Grant's part is folded
    // in place (Grant's rule leaves it as it was when it refuses).
    let (people, role_table, rooting) = match proved_at {
        Some(at) => (&at.people, &at.values.role_value, at.rooting()),
        None => (&f.people, &f.values.role_value, f.rooting()),
    };
    // The owner's ruling of 1 Dec 2026 (the holder of the root always stays), in Grant's own rule: the
    // person whose key roots the vault in this state. Of two Owners who take each other's Owner
    // Grant back at one moment, the take-back of the root holder's is the one that counts for nothing.
    let root_holder = {
        let s: &Folded = proved_at.unwrap_or(f);
        s.vault.root().and_then(|r| s.people.person_of_key(&r.key))
    };
    let handed = core_grant::fold::Handed {
        people,
        role_table,
        chain: &chain,
        history: &history,
        rooting,
    };
    // S1 of the pin line: a give of the Owner's role is judged after Grant's rule, over a copy of Grant's part.
    let owner_given = (*k == grant_kinds::GIVE)
        .then(|| act.read::<Give>())
        .flatten()
        .filter(|g| g.role == Some(core_grant::roles::OWNER) && g.reach == Reach::Vault)
        .and_then(|g| core_grant::HolderPerson::as_person(&g.holder));
    let grant_before = owner_given.map(|_| f.grant.clone());
    // Card T23: the act counts for the person People says its signer proves, and for nobody else.
    let mut next_grant = f.grant.clone();
    let versioned = core_grant::circles::is_change(k) || *k == grant_kinds::GIVE_V2;
    if versioned {
        let ancestors = history.iter().map(|a| a.0).collect();
        let policy = proved_at
            .unwrap_or(f)
            .grant_policy(view, &cx.tables.keys, Some(&ancestors));
        next_grant.resolve_policy(policy);
    }
    let removal = *k == grant_kinds::TAKE_BACK || *k == grant_kinds::LIMIT;
    let permit = removal && lockout_override(proved_at.unwrap_or(f), cx, act);
    if removal {
        let mut policy = next_grant.policy().clone();
        policy.last_owner_lockout = !permit;
        next_grant.resolve_policy(policy);
    }
    let consumed_once = std::cell::Cell::new(None);
    if let Some(at) = proved_at
        && *k == grant_kinds::TAKE_BACK
        && let Some(t) = act.read::<core_grant::fold::TakeBack>()
    {
        next_grant.ensure_legacy_opening_from(&at.grant, &t.grant);
    }
    {
        let s: &Folded = proved_at.unwrap_or(f);
        let pact_opening = || {
            [
                (grant_kinds::PACT_END_V2, Name::new("grant.pact_disconnect")),
                (grant_kinds::PACT_RESIGN, Name::new("grant.pact_resign")),
            ]
            .into_iter()
            .find(|(kind, _)| kind == k)
            .and_then(|(_, verb)| {
                let basis = signer_act_power_opened_at(s, view, cx, act, &verb, &Reach::Vault);
                if basis.is_granted() && !basis.is_direct_owner() {
                    return Some(basis);
                }
                let target = once_yes::pact_once_target(act)?;
                let once_id = once_yes::matching_opening_once_yes(
                    &f.once_yes,
                    s,
                    view,
                    cx,
                    act,
                    &verb,
                    &Reach::Vault,
                    target.digest(),
                )?;
                consumed_once.set(Some(once_id));
                Some(core_decls::grant::GrantBasis::Once { ask: once_id })
            })
            .unwrap_or(core_decls::grant::GrantBasis::None)
        };
        core_grant::fold::fold_act_proved_rooted_opened(
            &mut next_grant,
            act,
            &proves,
            &handed,
            root_holder,
            pact_opening,
        )?;
    }
    if versioned || removal {
        next_grant.resolve_policy(f.grant.policy().clone());
    }
    if removal {
        let available = |g| core_grant::judge::available_owners(g, &f.people, act.body.at);
        if !permit && !available(&f.grant).is_empty() && available(&next_grant).is_empty() {
            return Err(Refusal::new(
                core_grant::words::LAST_OWNER,
                core_checkin::act::LockoutReview::for_action(k.clone()).loss_of_access,
            ));
        }
        if !f.owners().is_empty() && core_grant::owners(&next_grant, &f.people).is_empty() {
            next_grant.note_zero_owners(permit);
        }
    }
    if owner_given.is_some() && next_grant.allows_zero_owners() {
        next_grant.note_zero_owners(false);
    }
    f.grant = next_grant;
    if let (Some(person), Some(before)) = (owner_given, grant_before)
        && let Err(r) = owner_keys_pinned_at_give(f, cx, act, &person)
    {
        f.grant = before;
        return Err(r);
    }
    if let Some(once_id) = consumed_once.get() {
        f.once_yes.spend(once_id, act.id().0);
    }
    Ok(())
}

impl Folded {
    /// Supply exactly the same standing facts to preflight and to the signed fold. A vote
    /// must still have a live signer, including the key which actually signed that vote.
    pub fn with_governance<T>(
        &self,
        view: &dyn View,
        keys: &core_setting::KeyTable,
        key: &Name,
        area: core_rows::scope::Place,
        signer: PersonId,
        owner: bool,
        now: Moment,
        act: Option<&SignedAct>,
        check: impl FnOnce(&core_setting::GovernanceAt<'_>) -> Result<T, Refusal>,
    ) -> Result<T, Refusal> {
        let ancestors = act.map_or_else(
            || self.order().iter().map(|id| id.0).collect(),
            |a| ancestors_of_act(self.ancestry(), a),
        );
        let owners = core_grant::judge::available_owners(&self.grant, &self.people, now)
            .into_iter()
            .filter(|p| act.is_none_or(|a| owner_at(self, a, *p)))
            .map(|p| p.0)
            .collect();
        let chain = project_chain_at(view, self, Some(Reach::At(area)));
        let at = act.map(|a| act_at(self, a.id(), a));
        let live = |person, vote: Option<Id>| {
            let p = PersonId(person);
            self.people.is_in(&p)
                && core_grant::judge::governor_live(
                    &self.grant,
                    p,
                    key,
                    area,
                    &chain,
                    now,
                    at.as_ref(),
                )
                && vote.is_none_or(|id| {
                    log::act(view, &ActId(id)).is_some_and(|v| {
                        self.people.person_of_key(&v.body.signer) == Some(p)
                            && act.is_none_or(|a| key_stood_for(self, &v.body.signer, a))
                    })
                })
        };
        check(&core_setting::GovernanceAt {
            keys,
            ancestors: &ancestors,
            now: now.0,
            area,
            signer: signer.0,
            owner,
            owners: &owners,
            live: &live,
        })
    }
}

fn fold_setting(
    f: &mut Folded,
    view: &dyn View,
    cx: &FoldContext<'_>,
    act: &SignedAct,
    parts: Option<ActParts>,
) -> Result<(), Refusal> {
    use core_setting::{
        ActProofs, Actor, Doubt, Kin, OwnerGrant, SettingActPayload, SettingFold, SettingHanded,
    };
    let id = act.id();
    let ancestry = &f.values.ancestry;
    // d. Setting trusts the heads a write says it saw; the Gate checks they are among the act's
    // ancestors (Setting's notes).
    let payload = SettingActPayload::decode(&act.body.payload);
    if let Some(p) = &payload
        && p.writes
            .iter()
            .flat_map(|w| w.seen.iter())
            .any(|s| !ancestry.is_ancestor(&ActId(*s), &id))
    {
        return Err(Refusal::new(
            SEEN_NOT_ANCESTOR,
            "a write names as seen an act it was not written after",
        ));
    }
    let ancestors: BTreeSet<Id> = ancestry.ancestors(&id).into_iter().map(|a| a.0).collect();
    let (decider, holder, mut signer_is_owner) = if let Some(p) = signer_proves(f, act) {
        (
            Some(Actor::Person(p.person.0)),
            Some(Holder::person(p.person)),
            owner_grade_at(f, act, &p),
        )
    } else if let Some(m) = signer_machine(f, act) {
        (Some(Actor::Machine(m.0)), Some(Holder::machine(m.0)), false)
    } else if f.vault.root().is_some_and(|r| r.key == act.body.signer) && !host_word_ended(f, act) {
        // Never our host's key once the vault holds an owner key: an ended word for owning proves no Owner.
        // TRIAL[gate-g4-8]: Setting's `Actor` has no "the root"; the rooting's acts (the moves of the marks and the batch of the rows the first person made on the one machine), signed by the root, are decided by the first person, as an Owner's.
        (
            f.people.first_person().map(|p| Actor::Person(p.0)),
            None,
            true,
        )
    } else {
        (None, None, false)
    };
    let circle_area = if [core_setting::ACT_SET, core_setting::ACT_BATCH].contains(&act.body.kind)
        && let Some(payload) = &payload
        && payload
            .writes
            .iter()
            .any(|w| matches!(w.place, core_setting::SettingPlace::Circle(_)))
    {
        use crate::judge::setting_proposal::{check_circle, setting_context};
        let area = SettingActPayload::signed_area(&act.body.payload)?;
        let actor = match &decider {
            Some(Actor::Person(person)) => Some(*person),
            _ => None,
        };
        let context = setting_context(f, area, actor).among(&ancestors);
        for write in &payload.writes {
            if matches!(write.place, core_setting::SettingPlace::Circle(_)) {
                check_circle(&context, &cx.tables.keys, &write.key, &write.place)?;
            }
        }
        Some(area)
    } else {
        None
    };
    let at = act_at(f, id, act);
    let auth = crate::setting_authority::SettingAuthority::for_act(f, view, act, &at);
    if signer_is_owner
        && let (Some(holder), Some(p)) = (holder, &payload)
        && p.writes.iter().any(|w| {
            auth.write_suppressed(
                holder,
                &act.body.kind,
                &w.key,
                &w.place,
                circle_area,
                false,
                w.value.is_pin(),
            )
        })
    {
        signer_is_owner = false;
    }
    // The Grants of an Owner's the signer held at the act's parents that name a key the act writes,
    // evaluated through the shared SettingAuthority module (matching live preflight).
    let owner_grants: Vec<OwnerGrant> =
        if let (Some(holder), false, Some(p)) = (holder, signer_is_owner, &payload) {
            auth.owner_grants_for_writes_with_pins(
                holder,
                &act.body.kind,
                p.writes
                    .iter()
                    .map(|w| (&w.key, &w.place, w.value.is_pin())),
                circle_area,
                false,
                &Reach::Vault,
            )
        } else {
            Vec::new()
        };
    let mark_of = |key: &Name| {
        f.setting
            .mark_among(key, &ancestors)
            .or_else(|| cx.tables.keys.get(key).map(|d| d.set_by))
    };
    // For a normal key the act counts by these proofs: the power is live for an Owner, for a signer whose non-proposal
    // standing Grant for `setting.set` at the act's parents covers the required reach of every write in the act
    // (a normal ordinary Value write at `SettingPlace::Project(project)` is judged at that project's reach; every Pin
    // write/clear, every other place, and every risky key stay judged at `Reach::Vault`), or under an unspent
    // direct-power `checkin.once_yes` for that exact normal-key `setting.set` / `setting.clear` write (at `Reach::Vault`
    // for Pins). For a risky key Setting's rule decides strictly from the Owner and Grant facts against the key's mark
    // among the act's own ancestors: neither a project Grant nor a once-yes ever elevates `signer_is_owner` or bypasses
    // `SetBy::Risky`.
    let setting_once = if act.body.kind == core_setting::ACT_SET
        && let Some(p) = &payload
        && let [write] = p.writes.as_slice()
        && write.place.row().is_none()
        && !holder.is_some_and(|h| {
            auth.write_suppressed(
                h,
                &act.body.kind,
                &write.key,
                &write.place,
                circle_area,
                false,
                write.value.is_pin(),
            )
        }) {
        let mark = mark_of(&write.key);
        if mark != Some(core_decls::setting::SetBy::Risky) {
            let (verb, target_digest) = match &write.value {
                core_setting::Written::Set(bytes) => (
                    Name::new("setting.set"),
                    crate::opening::OnceTarget::SettingSet {
                        key: write.key.clone(),
                        place: write.place,
                        value: bytes.clone(),
                    }
                    .digest(),
                ),
                core_setting::Written::Clear => (
                    Name::new("setting.clear"),
                    crate::opening::OnceTarget::SettingClear {
                        key: write.key.clone(),
                        place: write.place,
                    }
                    .digest(),
                ),
                core_setting::Written::PinSet(bytes) => (
                    Name::new("setting.set"),
                    crate::opening::OnceTarget::SettingPinSet {
                        key: write.key.clone(),
                        place: write.place,
                        value: bytes.clone(),
                    }
                    .digest(),
                ),
                core_setting::Written::PinClear => (
                    Name::new("setting.clear"),
                    crate::opening::OnceTarget::SettingPinClear {
                        key: write.key.clone(),
                        place: write.place,
                    }
                    .digest(),
                ),
            };
            let target_reach = crate::setting_authority::positive_write_reach_for(
                mark,
                &write.place,
                circle_area,
                write.value.is_pin(),
            );
            once_yes::matching_direct_power_once_yes(
                &f.once_yes,
                f,
                view,
                act,
                &verb,
                &core_setting::ACT_SET,
                &core_setting::ACT_SET,
                &target_reach,
                target_digest,
            )
        } else {
            None
        }
    } else {
        None
    };
    let power_live = signer_is_owner
        || setting_once.is_some()
        || signer_person(f, act).is_some_and(|person| {
            auth.writes_grant_live_with_pins(
                Holder::person(person),
                &act.body.kind,
                payload.as_ref().into_iter().flat_map(|p| {
                    p.writes
                        .iter()
                        .map(|w| (&w.key, &w.place, w.value.is_pin()))
                }),
                mark_of,
                circle_area,
                false,
            )
        });
    let proofs = ActProofs {
        decider,
        power_live,
        doubt: Doubt::None,
        kin: Kin::default(),
    };
    // Vault's frame verified the signature and made the parts: they are not made or checked again here.
    let parts = parts.ok_or_else(|| {
        Refusal::new(
            core_setting::words::ACT_UNREADABLE,
            "the act's signature is not its signer's",
        )
    })?;
    // The switch's piece 11: an act on the crypto policy meets the signature line of the values it REPLACES (Setting's
    // one answer, the values its judge hands the policy's check: never the value in force when this machine folds
    // it), by the verdict of its OWN signature against its signer's pins (a vault rooted before format 2 and not
    // pinned: legacy).
    if crate::crypto_policy::writes_the_policy(&act.body.kind, &act.body.payload) {
        // THE GATE ON THE RAISE, first: under a build that does not allow it, an act asking a line above 1 counts for
        // nothing here, whoever signed it and however it came (another machine, a backup, a joined image).
        core_secret::policy::line_raise_built(
            &crate::crypto_policy::policy_values_written(&act.body.kind, &act.body.payload),
            cx.tables.line_raise_allowed,
        )?;
        let before = crate::crypto_policy::policy_values_replaced(
            &f.setting,
            &cx.tables.keys,
            &act.body.payload,
            &ancestors,
        );
        let verdict = f.vault.verdict_among(act, ancestry);
        core_secret::policy::signed_at_least(&before, verdict)?;
        // The switch review's first HIGH: nobody raises a line they cannot themselves meet (Setting's check says the
        // same at every read), and line 2 is entered only while every key that signs as an Owner (bound, live and of
        // owner grade; a recovery root signs as the kit, which enrols a key) holds pins among the act's ancestors.
        let written =
            crate::crypto_policy::policy_values_written(&act.body.kind, &act.body.payload);
        written.iter().try_for_each(|value| {
            core_secret::policy::line_met_by_itself(
                Some(value),
                core_secret::policy::line_met(verdict),
            )
        })?;
        // The set of those keys is the act's OWN, candidates and all (the switch review): every person a Grant of
        // the Owner's role over the vault stood for AT THE ACT (Grant's `stands_for` with the proved ends, whatever the
        // Grant's state as folded so far), and every key the roster ever held for them that was bound by an act among
        // its ancestors and stood for it ([`key_stood_for`]), so a key, or an Owner's Grant, ended or enrolled beside
        // the raise flips no verdict by the fold's order or a refold.
        let at = act_at(f, id, act);
        let owners: BTreeSet<PersonId> = f
            .grant
            .all()
            .filter(|(g, _)| {
                g.role == Some(core_grant::roles::OWNER)
                    && g.reach == Reach::Vault
                    && core_grant::stands_for(&f.grant, &g.id, &at)
            })
            .filter_map(|(g, _)| core_grant::HolderPerson::as_person(&g.holder))
            .collect();
        // S3 of the pin line: a key bound on the raise's branch by an act refused here only because the key's binding
        // beside it came first in Vault's order is asked as well, unless an end of the key reaches the raise.
        let ended = |key: &PublicKey| {
            f.values
                .ends
                .of_key(&f.people, key)
                .any(|end| ancestry.reaches(&end, &id))
                || f.people
                    .key_standing_acts(key)
                    .1
                    .is_some_and(|end| ancestry.is_ancestor(&end, &id))
        };
        let bound_beside_only = |key: &PublicKey| {
            !f.people
                .key_bound_by(key)
                .is_some_and(|bound| ancestry.is_ancestor(&bound, &id))
                && !ended(key)
        };
        let signs_as_owner = |key: &PublicKey| {
            f.people
                .key_record(key)
                .is_some_and(|r| r.owner_grade && r.class != core_people::KeyClass::RecoveryRoot)
                && f.people
                    .key_bound_among(key, |bound| ancestry.is_ancestor(bound, &id))
                && (key_stood_for(f, key, act) || bound_beside_only(key))
        };
        let owner_keys: Vec<PublicKey> = owners
            .iter()
            .flat_map(|owner| f.people.roster_keys_of(owner))
            .filter(signs_as_owner)
            .collect();
        crate::crypto_policy::owners_pinned_for_a_raise(&written, &before, &owner_keys, |key| {
            f.vault.pins_among(key, ancestry, &id).is_some()
        })?;
    }
    // TRIAL[cw2-s1-setting-2]: no row is proved yet (need G80's join): a signed write at a pack's row counts for nothing
    let handed = SettingHanded {
        keys: &cx.tables.keys,
        proofs: &proofs,
        signer_is_owner,
        owner_grants: &owner_grants,
        ancestors: &ancestors,
        rows: &BTreeMap::new(),
        rootings_batch: is_the_rootings_batch(f, act, &ancestors),
    };
    let mut setting = f.setting.clone();
    // The line the act's own signature meets, kept by Setting for a key whose notion supplies a check of it and judged
    // again at every fold (the root of the second readings' HIGH): judged only for an act that writes such a key.
    if act.body.kind == core_setting::ACT_SET
        && let Some((area, _)) = SettingActPayload::governance(&act.body.payload)
    {
        let signer = signer_person(f, act).ok_or_else(|| {
            Refusal::new(
                core_setting::words::GOVERNANCE_QUORUM_UNMET,
                "no live signer",
            )
        })?;
        let write = payload
            .as_ref()
            .and_then(|p| p.writes.first())
            .ok_or_else(|| {
                Refusal::new(
                    core_setting::words::ACT_UNREADABLE,
                    "missing governed write",
                )
            })?;
        let line = core_secret::policy::line_met(f.vault.verdict_among(act, ancestry));
        let asks = crate::crypto_policy::policy_values_written(&act.body.kind, &act.body.payload)
            .iter()
            .filter_map(core_secret::policy::line_asked)
            .max();
        f.with_governance(
            view,
            &cx.tables.keys,
            &write.key,
            area,
            signer,
            signer_is_owner,
            act.body.at,
            Some(act),
            |at| SettingFold.fold_governed(&mut setting, &parts, &handed, at, line, asks),
        )?;
    } else {
        match payload.iter().flat_map(|p| &p.writes).any(|w| {
            cx.tables
                .keys
                .supplied(&w.key)
                .is_some_and(|rule| rule.check_signed.is_some())
        }) {
            true => {
                let line = core_secret::policy::line_met(f.vault.verdict_among(act, ancestry));
                // The line the act asks of the next act on the policy (Secret's reading of its value): an act beside it that
                // meets a lower line reads as not there while the two stand apart (the switch review's fork MED).
                let asks =
                    crate::crypto_policy::policy_values_written(&act.body.kind, &act.body.payload)
                        .iter()
                        .filter_map(core_secret::policy::line_asked)
                        .max();
                match asks {
                    Some(asks) => {
                        SettingFold.fold_act_at_lines(&mut setting, &parts, &handed, line, asks)?
                    }
                    None => SettingFold.fold_act_at_line(&mut setting, &parts, &handed, line)?,
                }
            }
            false => SettingFold.fold_act(&mut setting, &parts, &handed)?,
        }
    }
    // Card T23, the owner's addition: once Setting's rule counts the act, a write of a key that was RISKY as the act
    // knew the marks, and a move of a mark, ask for more than a sign-in on a hosted vault (People's rule, with how
    // People says the signer was proved), unless the vault's Setting that lets a sign-in alone through stood on.
    // The rooting's own acts are no sign-in: the key that roots the vault signs the rows the vault held before.
    // TRIAL[cw2-g6-joins-2]: that Setting is read from Setting's part as folded so far, which is the part at the act's parents on the trunk and at the tip (as `TRIAL[join-t24-wait]`): Setting's part gives no reading among an act's ancestors.
    if let Some(p) = signer_proves(f, act).filter(|_| {
        !in_the_rooting(f, act) && !sign_in_changes_risky_settings(&f.setting, &cx.tables.keys)
    }) {
        let risky = |key: &Name| {
            f.setting
                .mark_among(key, &ancestors)
                .or(cx.tables.keys.get(key).map(|d| d.set_by))
                == Some(core_decls::setting::SetBy::Risky)
        };
        if (act.body.kind == core_setting::ACT_MOVE_MARK
            || payload
                .iter()
                .flat_map(|p| &p.writes)
                .any(|w| risky(&w.key)))
            && !sudo_mark_stands_in(f, cx, act, p.person)
        {
            core_people::asks_more_than_a_sign_in(&f.rooting(), p.how())?;
        }
    }
    if let Some(p) = signer_proves(f, act) {
        let owner_grant = f
            .grant
            .standing_of(&Holder::person(p.person))
            .into_iter()
            .find(|g| core_grant::judge::is_owner_grant(g))
            .map(|g| g.id);
        std::sync::Arc::make_mut(&mut f.values.setting_act_signers)
            .insert(id.0, (core_grant::Giver::Person(p.person), owner_grant));
    } else if f.vault.root().is_some_and(|r| r.key == act.body.signer) {
        let first = f.people.first_person();
        let giver = first.map_or(core_grant::Giver::Root, core_grant::Giver::Person);
        let owner_grant = first.and_then(|p| {
            f.grant
                .standing_of(&Holder::person(p))
                .into_iter()
                .find(|g| core_grant::judge::is_owner_grant(g))
                .map(|g| g.id)
        });
        std::sync::Arc::make_mut(&mut f.values.setting_act_signers)
            .insert(id.0, (giver, owner_grant));
    }
    f.setting = setting;
    f.machine.follow_setting(&f.setting);
    if let Some(once_id) = setting_once {
        f.once_yes.spend(once_id, act.id().0);
    }
    Ok(())
}

/// Card T23-FIRST-KEY: the sudo mark the act names as its one parent stands in for a key (People's rule
/// `sudo_mark_stands_in`: a hosted vault, the same signer, a person with no key of their own, within the mode's idle
/// length in force), and the person is an Owner of the vault. Nothing else stands in for a key here.
pub(super) fn sudo_mark_stands_in(
    f: &Folded,
    cx: &FoldContext<'_>,
    act: &SignedAct,
    person: PersonId,
) -> bool {
    let [parent] = act.body.parents.as_slice() else {
        return false;
    };
    let idle = sudo_idle_ms(&f.setting, &cx.tables.keys);
    core_grant::is_owner(person, &f.grant, &f.people)
        && f.people.sudo_mark_stands_in(
            &f.rooting(),
            parent,
            &act.body.signer,
            person,
            act.body.at,
            idle,
        )
}

/// Card T23-FIRST-KEY: the sudo mode's length without use, `checkin.sudo_idle_ms`, at the vault as Setting's part holds
/// it (its default when no act set it). The door and the fold read this one value.
pub(crate) fn sudo_idle_ms(
    setting: &core_setting::SettingPart,
    keys: &core_setting::KeyTable,
) -> u64 {
    use core_setting::{SettingPlace, SlotId, SlotRead};
    let slot = SlotId {
        key: core_checkin::keys::SUDO_IDLE_MS,
        place: SettingPlace::Vault,
    };
    let value = match setting.read(&slot, keys, &SlotRead::NoRow) {
        Some((SlotRead::Value(v), _)) => v.as_int(),
        _ => keys.get(&slot.key).and_then(|d| d.default.as_int()),
    };
    value.and_then(|n| u64::try_from(n).ok()).unwrap_or(0)
}

/// Card T23: true when the vault's Setting `people.sign_in_changes_risky_settings` stands ON in Setting's part of the
/// fold: a sign-in alone then changes a risky Setting and a mark on a hosted vault. No act on the slot, or a value
/// that does not read: false, the strictest.
pub(crate) fn sign_in_changes_risky_settings(
    setting: &core_setting::SettingPart,
    keys: &core_setting::KeyTable,
) -> bool {
    use core_setting::{SettingPlace, SlotId, SlotRead};
    let slot = SlotId {
        key: core_people::whom::SIGN_IN_CHANGES_RISKY_SETTINGS,
        place: SettingPlace::Vault,
    };
    matches!(setting.read(&slot, keys, &SlotRead::NoRow), Some((SlotRead::Value(v), _)) if v.as_bool() == Some(true))
}

/// The encryption switch's join line C10, the rooting's fact Setting is handed (`SettingHanded::rootings_batch`): true
/// only for the ONE batch act of the vault's rooting. It is of the kind `setting.batch`; the signer of the vault's
/// first act signed it; its ancestors are exactly that signer's own acts before it (as many as its number less
/// one: Vault's rule puts each signer's earlier acts among the ancestors of the next, so one act of another signer
/// among them makes them more); and no other batch of that signer is among them. A later batch of the Owner's own
/// is handed false and is put to every supplied check. Setting then counts the rooting's write of a key at the value
/// the vault held before its root, so a vault rooted past the declared default reads what it had on every machine.
fn is_the_rootings_batch(f: &Folded, act: &SignedAct, ancestors: &BTreeSet<Id>) -> bool {
    let (ancestry, signer) = (&f.values.ancestry, act.body.signer.id());
    act.body.kind == core_setting::ACT_BATCH
        && signed_the_first_act(f, &signer)
        && ancestors.len() as u64 + 1 == act.body.seq
        && !ancestry
            .acts_of(&core_setting::ACT_BATCH, &signer)
            .iter()
            .any(|batch| ancestors.contains(&batch.0))
}

/// True for an act of the rooting's own chain, known by the chain's own acts: the signer of the vault's first act
/// signed it, and it is the rooting's batch act or one of that batch's ancestors (the batch is the rooting's last
/// act). While the batch is not held yet (the rooting is being folded act by act) every act of that signer is the
/// rooting's. An act of that key that names parents from before the batch is NOT among the batch's ancestors and
/// is no act of the rooting, whatever it names; Vault's rule refuses such an act before this is asked
/// (`vault.sequence_off_chain`; a test of the Gate's holds it). Two batches of that signer that each have no
/// other among their ancestors leave no chain that is the rooting's.
pub(super) fn in_the_rooting(f: &Folded, act: &SignedAct) -> bool {
    let (id, ancestry, signer) = (act.id(), &f.values.ancestry, act.body.signer.id());
    if !signed_the_first_act(f, &signer) {
        return false;
    }
    let batches = ancestry.acts_of(&core_setting::ACT_BATCH, &signer);
    let mut first_batches = batches.iter().filter(|batch| {
        !batches
            .iter()
            .any(|other| ancestry.is_ancestor(other, batch))
    });
    match (first_batches.next(), first_batches.next()) {
        (None, _) => true,
        (Some(batch), None) => *batch == id || ancestry.is_ancestor(&id, batch),
        (Some(_), Some(_)) => false,
    }
}

/// True when the key of this id signed the vault's first act: the rooting's signer, whoever holds the root now.
fn signed_the_first_act(f: &Folded, signer: &Id) -> bool {
    f.vault.first().is_some_and(|first| {
        f.values
            .ancestry
            .acts_of(&core_vault::part::KIND_FIRST_ACT, signer)
            .contains(&first)
    })
}

fn fold_secret(f: &mut Folded, act: &SignedAct) -> Result<(), Refusal> {
    use core_secret::acts::{ActFacts, ActParts, SignerStanding};
    let signer = if signer_proves(f, act).is_some_and(|p| owner_grade_at(f, act, &p)) {
        SignerStanding::LiveOwner
    } else if signer_machine(f, act).is_some() {
        SignerStanding::AdmittedMachine
    } else {
        SignerStanding::NoStanding
    };
    let may_hold: BTreeSet<PublicKey> = f
        .machine
        .everyone_in()
        .iter()
        .filter_map(|m| f.machine.record(m).map(|r| r.key))
        .collect();
    let parts = ActParts {
        kind: &act.body.kind,
        payload: &act.body.payload,
        signer: &act.body.signer,
    };
    core_secret::acts::fold_act(
        &mut f.secret,
        parts,
        &ActFacts {
            signer,
            may_hold: &may_hold,
        },
    )
}

/// Scope's four signed kinds: a room made, a line of its member list, a private thread started, a
/// line of its audience. People, Grant and Setting sit above Scope, so the Gate hands what it
/// proved of the mover at this act as values: whom the signer proves (People's one answer), their
/// standing in the vault (Grant's), and the counted acts of Scope the act was written after.
// TRIAL[join-scope-fold]: two values are not yet as the act knew them: `agent_joins_by_itself` is the value set at the vault in Setting's part as folded so far (no default row, not the room's own place, which Scope now names: `Rosters::room_place_of`); `erased` is never handed (`core_scope::acts::erasure_in` names the person; People's part does not say which act erased a person); `let_back_in` is People's put-out and let-back-in as the act knew them (`erased_before`), not which roster erasure came last.
fn fold_scope(
    f: &mut Folded,
    view: &dyn View,
    cx: &FoldContext<'_>,
    act: &SignedAct,
    parts: Option<ActParts>,
) -> Result<(), Refusal> {
    use core_scope::ActorKind;
    use core_scope::acts::Mover;
    let nobody = || {
        Refusal::new(
            core_grant::words::SIGNER_UNKNOWN,
            "the key that signed speaks for nobody who is in the vault",
        )
    };
    let (parts, proves) = (
        parts.ok_or_else(nobody)?,
        signer_proves(f, act).ok_or_else(nobody)?,
    );
    let person = proves.person;
    let kind = match f.people.kind(&person) {
        Some(core_people::PersonKind::Agent) => ActorKind::Agent,
        _ => ActorKind::Human,
    };
    let (standing, consumed_once) = scope_standing(f, view, cx, act, &parts, &proves);
    // The counted acts of Scope nearest before this act: the walk goes from its parents through
    // the acts of every other notion, and through Scope's acts that counted for nothing.
    let (mut todo, mut seen, mut before) = (act.body.parents.clone(), BTreeSet::new(), Vec::new());
    while let Some(a) = todo.pop() {
        if !seen.insert(a) {
            continue;
        }
        if f.scope.counted(&a.0) {
            before.push(a.0);
        } else if let Some(parents) = f.values.ancestry.parents(&a) {
            todo.extend_from_slice(parents);
        }
    }
    let slot = core_setting::SlotId {
        key: core_scope::room::SETTING_AGENT_JOINS_BY_ITSELF,
        place: core_setting::SettingPlace::Vault,
    };
    let agent_joins_by_itself = matches!(
        f.setting
            .read(&slot, &cx.tables.keys, &core_setting::SlotRead::Unreadable),
        Some((
            core_setting::SlotRead::Value(core_decls::setting::Value::Bool(true)),
            _
        ))
    );
    // A person People put out and let back in, as this act knew it: an add of them that knew their erasure is taken.
    let let_back_in = core_scope::roster_rows::addition_in(&parts).filter(|who| {
        let p = core_people::PersonId(*who);
        !f.people.erased_by(&p).is_empty()
            && !f
                .people
                .erased_before(&p, &act.body.parents, &f.values.ancestry)
    });
    let implicit_member =
        core_scope::roster_rows::implicit_member_in(&parts).and_then(|(room_id, who)| {
            f.scope
                .rooms
                .get(&room_id)
                .filter(|r| *r.place() == vault_place())?;
            let p = core_people::PersonId(who);
            let is_agent = f.people.kind(&p) == Some(core_people::PersonKind::Agent);
            let in_at_act = f.people.is_in(&p)
                || !f
                    .people
                    .erased_before(&p, &act.body.parents, &f.values.ancestry);
            (is_agent && in_at_act).then_some(who)
        });
    let mover = Mover {
        before: &before,
        who: person.0,
        kind,
        standing,
        agent_joins_by_itself,
        erased: None,
        let_back_in,
        implicit_member,
    };
    SCOPE_RULE.fold_act(&mut f.scope, &parts, &mover)?;
    for once_id in consumed_once {
        f.once_yes.spend(once_id, act.id().0);
    }
    Ok(())
}

/// Vault standing of the signer of a signed Scope act: direct owner-grade proof, else a verified
/// verb-local Owner-access opening (standing or single-use `checkin.once_yes`) for that exact
/// operation at its target place, else vault Admin standing at the act's parents, else `Other`.
fn scope_standing(
    f: &Folded,
    view: &dyn View,
    cx: &FoldContext<'_>,
    act: &SignedAct,
    parts: &ActParts,
    proves: &core_people::SignerProves,
) -> (core_scope::VaultStanding, Vec<Id>) {
    use core_scope::VaultStanding;
    let person = proves.person;
    if owner_grade_at(f, act, proves) {
        return (VaultStanding::Owner, Vec::new());
    }
    if let Some(consumed) = scope_owner_opened(f, view, cx, act, parts, person) {
        return (VaultStanding::Owner, consumed);
    }
    // For operations governed by a declared `scope.power.*` act power, authority comes strictly
    // from `owner_grade_at` or `Folded::act_power_at` so `RolePowerChange::take` takes effect,
    // except vault-wide Admin's ordinary `FromNow` thread add (Design ch. 6).
    if let Some((target, _)) = f.scope.owner_open_target(parts)
        && f.act_power_descriptor(cx.tables, &target.verb()).is_some()
        && !matches!(
            target,
            core_scope::roster_rows::OwnerOpenTarget::AddToThread {
                history: core_scope::log::History::FromNow,
                ..
            }
        )
    {
        return (VaultStanding::Other, Vec::new());
    }
    let at = act_at(f, act.id(), act);
    let admin = f
        .grant
        .standing_of(&Holder::person(person))
        .iter()
        .any(|g| historical_vault_admin_grant_stands(f, g, act, &at));
    let standing = if admin {
        VaultStanding::Admin
    } else {
        VaultStanding::Other
    };
    (standing, Vec::new())
}

/// True when `g` is a standing non-proposal vault-wide `ADMIN` Grant at `act`'s parents and stamp,
/// including full Delegate parent chain standing (parent standing, `stands_for`, unexpired, vault
/// reach, non-proposal, and parent holder still in `People`).
fn historical_vault_admin_grant_stands(
    f: &Folded,
    g: &core_grant::Grant,
    act: &SignedAct,
    at: &core_grant::ActAt<'_>,
) -> bool {
    if g.role != Some(core_decls::grant::roles::ADMIN)
        || g.reach != Reach::Vault
        || g.kind.is_proposal()
        || g.kind.ends().is_some_and(|e| act.body.at >= e)
        || !core_grant::stands_for(&f.grant, &g.id, at)
    {
        return false;
    }
    let mut cur = g;
    let mut depth = 0u8;
    while cur.kind.is_delegate() {
        if depth >= 8 {
            return false;
        }
        let Some(parent_id) = cur.parent else {
            return false;
        };
        let Some((parent, state)) = f.grant.grant(&parent_id) else {
            return false;
        };
        if state != core_grant::GrantState::Standing
            || core_grant::HolderPerson::as_person(&parent.holder)
                .is_some_and(|p| !f.people.is_in(&p))
            || parent.kind.is_proposal()
            || parent.kind.ends().is_some_and(|e| act.body.at >= e)
            || parent.reach != Reach::Vault
            || !core_grant::stands_for(&f.grant, &parent.id, at)
        {
            return false;
        }
        cur = parent;
        depth += 1;
    }
    true
}

/// Verified verb-local Owner-access opening for a single signed Scope operation at its target
/// place (`Some(None)` for a standing opening; `Some(Some(once_act))` when a single-use
/// `checkin.once_yes` is consumed). Owners stay on `owner_grade_at` so direct signer-grade rules
/// remain intact.
fn scope_owner_opened(
    f: &Folded,
    view: &dyn View,
    cx: &FoldContext<'_>,
    act: &SignedAct,
    parts: &ActParts,
    person: PersonId,
) -> Option<Vec<Id>> {
    if owner_at(f, act, person) {
        return None;
    }
    let (target, place) = f.scope.owner_open_target(parts)?;
    let secondary_place = match &target {
        core_scope::roster_rows::OwnerOpenTarget::StartThread {
            place: thread_place,
            ..
        } => Some(*thread_place),
        core_scope::roster_rows::OwnerOpenTarget::LinkRoomProject { project, .. } => {
            Some(core_project::read_in_force(view, core_project::ProjectId(*project))?.place)
        }
        _ => None,
    };
    let verb = target.verb();
    let digest = crate::opening::OnceTarget::from_scope(&target).digest();
    let check_place = |reach: &Reach| -> Option<Option<Id>> {
        if signer_act_power_opened_at(f, view, cx, act, &verb, reach).is_granted() {
            return Some(None);
        }
        once_yes::matching_opening_once_yes(&f.once_yes, f, view, cx, act, &verb, reach, digest)
            .map(Some)
    };
    let primary_ok = check_place(&Reach::At(place))?;
    let mut consumed = Vec::new();
    if let Some(once_id) = primary_ok {
        consumed.push(once_id);
    }
    if let Some(extra) = secondary_place {
        let secondary_ok = check_place(&Reach::At(extra))?;
        if let Some(once_id) = secondary_ok
            && !consumed.contains(&once_id)
        {
            consumed.push(once_id);
        }
    }
    Some(consumed)
}

fn fold_replica(f: &mut Folded, act: &SignedAct) -> Result<(), Refusal> {
    // Card T24: the owner's word is the word of a signer People's one answer proves at owner grade
    // FOR THIS ACT, who was an Owner as the act knew the Grants. A key on the roster (the box's bare
    // recovery key among them) is no such proof.
    let owner_keys: BTreeSet<PublicKey> = signer_proves(f, act)
        .filter(|p| owner_grade_at(f, act, p))
        .map(|_| act.body.signer)
        .into_iter()
        .collect();
    core_replica::copies::fold_act(&mut f.copies, act, &owner_keys)
}

/// Pack's install act (PK-7, F17): it names the pin of a declaration, and every machine keeps the hashes such acts
/// named for each pack, so that a catalogue row that arrives is proved by the installer's signed word and not by the
/// machine that sent it. Its signer acts as an Owner, or holds the power of a verb that drafts it, as the act knew
/// the Grants; else it counts for nothing and Pack's part is unchanged.
enum ConsumedPackOnce {
    Single(Id),
    Batch {
        once_id: Id,
        expected_pins: usize,
        close: bool,
    },
}

fn fold_pack_batch_once_close(
    f: &mut Folded,
    view: &dyn View,
    act: &SignedAct,
) -> Result<(), Refusal> {
    let close = crate::opening::decode_pack_batch_once_close_payload(&act.body.payload)?;
    if !crate::opening::is_canonical_batch_upgrade_pins(&close.pins) {
        return Err(Refusal::new(
            core_pack::words::NOT_PROVED,
            "the batch once-yes close act does not carry canonical upgrade pins",
        ));
    }
    let batch_digest =
        crate::opening::OnceTarget::PackAcceptNonWideningUpgrades { pins: close.pins }.digest();
    let Some(once_id) = once_yes::matching_batch_pack_once_yes_close(
        &f.once_yes,
        f,
        view,
        act,
        close.once_id,
        batch_digest,
    ) else {
        return Err(Refusal::new(
            core_pack::words::NOT_PROVED,
            "the signer of this batch once-yes close act does not match an unspent approval",
        ));
    };
    f.once_yes.spend(once_id, act.id().0);
    Ok(())
}

fn install_presets_valid_for_pack(pack: &Name, presets: &BTreeMap<Name, BTreeSet<Name>>) -> bool {
    if presets.is_empty() {
        return true;
    }
    if core_pack::is_reserved(pack) {
        return false;
    }
    presets.values().all(|powers| {
        powers
            .iter()
            .all(|power| power.is_under(pack) && !core_decls::grant::is_act_power_name(power))
    })
}

fn install_presets_fit_within(
    carried: &BTreeMap<Name, BTreeSet<Name>>,
    current: Option<&BTreeMap<Name, BTreeSet<Name>>>,
) -> bool {
    carried.iter().all(|(role, powers)| {
        powers.is_empty()
            || current
                .and_then(|c| c.get(role))
                .is_some_and(|allowed| powers.is_subset(allowed))
    })
}

fn fold_pack(
    f: &mut Folded,
    view: &dyn View,
    cx: &FoldContext<'_>,
    act: &SignedAct,
) -> Result<(), Refusal> {
    if act.body.kind == core_pack::ACT_BATCH_ONCE_CLOSE {
        return fold_pack_batch_once_close(f, view, act);
    }
    if act.body.kind != core_pack::ACT_INSTALL {
        return Err(Refusal::new(
            KIND_NOT_OWNED,
            format!("no rule for pack signed act {}", act.body.kind),
        ));
    }
    let crate::opening::DecodedPackInstallPayload {
        act: core_pack::InstallAct { pin },
        batch_once_witness: batch_witness,
        role_presets,
    } = crate::opening::decode_pack_install_payload_full(&act.body.payload)?;
    if !install_presets_valid_for_pack(&pin.name, &role_presets) {
        return Err(Refusal::new(
            core_pack::words::NOT_PROVED,
            format!(
                "the install act of {} carries role presets outside its own ordinary powers",
                pin.name
            ),
        ));
    }
    if batch_witness.is_some()
        && !install_presets_fit_within(&role_presets, f.install_presets_of(&pin.name))
    {
        return Err(Refusal::new(
            core_pack::words::NOT_PROVED,
            format!(
                "the batch install act of {} carries role presets wider than the log holds for it",
                pin.name
            ),
        ));
    }
    let owner = signer_proves(f, act).is_some_and(|p| owner_grade_at(f, act, &p));
    let opened = signer_act_power_opened_at(
        f,
        view,
        cx,
        act,
        &core_pack::verbs::ACCEPT_UPGRADE,
        &Reach::Vault,
    )
    .is_granted();
    let consumed_once = if let Some(witness) = batch_witness {
        if crate::opening::is_canonical_batch_upgrade_pins(&witness.pins)
            && witness.pins.contains(&pin)
        {
            let expected_pins = witness.pins.len();
            let once_id = witness.once_id;
            let close = witness.close;
            let batch_digest =
                crate::opening::OnceTarget::PackAcceptNonWideningUpgrades { pins: witness.pins }
                    .digest();
            once_yes::matching_batch_pack_once_yes(
                &f.once_yes,
                &f.values.batch_pack_once_spent,
                f,
                view,
                cx,
                act,
                once_id,
                &pin.name,
                batch_digest,
                !owner && !opened,
            )
            .map(|once_id| ConsumedPackOnce::Batch {
                once_id,
                expected_pins,
                close,
            })
        } else {
            None
        }
    } else if owner || opened {
        None
    } else {
        let digest = crate::opening::OnceTarget::PackInstall { pin: pin.clone() }.digest();
        once_yes::matching_opening_once_yes(
            &f.once_yes,
            f,
            view,
            cx,
            act,
            &core_pack::verbs::ACCEPT_UPGRADE,
            &Reach::Vault,
            digest,
        )
        .or_else(|| {
            [
                core_pack::verbs::INSTALL,
                core_pack::verbs::UPGRADE,
                core_pack::verbs::ACCEPT_UPGRADE,
            ]
            .iter()
            .find_map(|verb| {
                once_yes::matching_direct_power_once_yes(
                    &f.once_yes,
                    f,
                    view,
                    act,
                    verb,
                    verb,
                    verb,
                    &Reach::Vault,
                    digest,
                )
            })
        })
        .map(ConsumedPackOnce::Single)
    };
    if !owner
        && !opened
        && consumed_once.is_none()
        && !INSTALL_POWERS
            .iter()
            .any(|power| matches!(signer_holds(f, act, power), Power::Holds))
    {
        return Err(Refusal::new(
            core_pack::words::NOT_PROVED,
            format!(
                "the signer of the install act of {} may not install it",
                pin.name
            ),
        ));
    }
    f.pins
        .entry(pin.name.clone())
        .or_default()
        .insert(pin.hash.0);
    f.set_install_presets(pin.name.clone(), role_presets);
    match consumed_once {
        Some(ConsumedPackOnce::Single(once_id)) => {
            f.once_yes.spend(once_id, act.id().0);
        }
        Some(ConsumedPackOnce::Batch {
            once_id,
            expected_pins,
            close,
        }) => {
            let spent_count = {
                let spent = std::sync::Arc::make_mut(&mut f.values.batch_pack_once_spent)
                    .entry(once_id)
                    .or_default();
                spent.insert(pin.name, act.id().0);
                spent.len()
            };
            if close || spent_count >= expected_pins {
                f.once_yes.spend(once_id, act.id().0);
            }
        }
        None => {}
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// e. The views of what changed
// ---------------------------------------------------------------------------------------------

/// The place of the vault's own rows: the place of the log (TRIAL[vault-7], TRIAL[grant-2]).
// TRIAL[gate-g4-10]: Scope has no place for the whole vault; Grant's and Machine's views are written at the log's place, which the lead should name once for every notion.
fn vault_place() -> core_rows::scope::Place {
    log::log_place()
}

/// The held acts that waited for a signer the fold now knows and did not before (Vault's notes:
/// `wake_for_signer` when a key's enrolment counts).
fn wake_batch(view: &dyn View, before: &Folded, after: &Folded) -> Batch {
    let waited: BTreeSet<PublicKey> = log::held_all(view)
        .into_iter()
        .flat_map(|(_, h)| h.reasons)
        .filter_map(|r| match r {
            core_vault::HeldReason::SignerNotKnown(k) => Some(k),
            _ => None,
        })
        .collect();
    waited
        .into_iter()
        .filter(|k| !signer_known(before, k) && signer_known(after, k))
        .fold(Batch::new(), |b, key| {
            b.and(log::wake_for_signer(view, &key))
        })
}

/// Whether the views are written after one act at the tip, or after the log was folded again.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Folding {
    OneStep,
    Again,
}

/// Local `scope.house_agents` projection rows from `(scope, people)`: one row for the house room
/// at `vault_place()` holding the sorted live admitted agent ids, or deleted when no house room
/// exists. Empty batch when the store already matches.
pub fn house_agents_rows_for(
    view: &dyn View,
    scope: &core_scope::acts::Rosters,
    people: &core_people::PeoplePart,
) -> Batch {
    let place = vault_place();
    let house_room = scope
        .rooms
        .values()
        .find(|r| *r.place() == place)
        .map(|r| (r.room(), *r.place()));
    let agents = crate::folded::house_room_agents(&place, people);
    core_scope::house_agents::rewrite_rows(view, house_room, &agents)
}

/// [`house_agents_rows_for`] from one folded state.
pub fn house_agents_rows(view: &dyn View, folded: &Folded) -> Batch {
    house_agents_rows_for(view, &folded.scope, &folded.people)
}

/// Every view of a part that changed, rewritten from the part after the act.
fn views(
    view: &dyn View,
    before: &Folded,
    after: &Folded,
    cx: &FoldContext<'_>,
    folding: Folding,
) -> Batch {
    let place = vault_place();
    let mut batch = Batch::new();
    if !before.grant.stored_eq(&after.grant) {
        // A fold made again can drop a Grant the fold before it held (a take-back that arrived late
        // reaches its give): in a rooted vault that standing row is deleted, not left. One act at the
        // tip only adds or changes rows.
        batch = batch.and(match (folding, after.rooted) {
            (Folding::Again, true) => {
                core_grant::rows::rewrite_rows_with_deletes(view, &after.grant, &place)
            }
            _ => core_grant::rows::rewrite_rows_syncing_derived(
                view,
                &before.grant,
                &after.grant,
                &place,
            ),
        });
    }
    if before.setting != after.setting {
        // TRIAL[gate-g4-11]: a changed value's hook (`KeyDecl::on_change`: jobs armed again, waits cleared) is written by the commit, not here.
        batch = batch.and(core_setting::projection(
            view,
            &after.setting,
            &cx.tables.keys,
        ));
    }
    if before.machine != after.machine {
        batch = batch.and(core_machine::rows::rewrite_rows(
            view,
            &after.machine,
            &place,
        ));
    }
    if before.people != after.people {
        batch = batch.and(people_rows(view, before, after));
    }
    if before.scope != after.scope {
        // Scope's rows of rooms and private threads as the fold holds them (put where a row differs,
        // deleted where the fold no longer holds it): the body writes no roster row in a rooted vault,
        // so a room made there is read from these.
        batch = batch.and(core_scope::acts::rewrite_rows(view, &after.scope));
    }
    if before.people != after.people || before.scope != after.scope {
        batch = batch.and(house_agents_rows(view, after));
    }
    if before.owners() != after.owners() || before.rooted != after.rooted {
        batch = batch.and(project_rows(view, after));
    }
    batch
}

/// People has no view function: the person row's standing is rewritten where the fold moved it.
/// A person with no row here keeps none: the row travels, and its label is in no act.
fn people_rows(view: &dyn View, before: &Folded, after: &Folded) -> Batch {
    let mut persons: BTreeSet<PersonId> = before.people.everyone_in().into_iter().collect();
    persons.extend(after.people.everyone_in());
    let mut batch = Batch::new();
    for p in persons {
        let Some(want) = after.people.standing(&p) else {
            continue;
        };
        if let Some(updated) = core_people::person::set_standing_batch(view, p, want) {
            batch = batch.and(updated);
        }
    }
    batch
}

/// What Project's fold is handed from the fold of the log: People, the Owners and the rooting.
/// Project's judgement of the root project's first seal reads People's first admission (the act by
/// which the rooting admitted the first person, and the key that signed it).
pub fn project_handed(after: &Folded) -> core_project::Handed<'_> {
    core_project::Handed::new(&after.people, after.owners().iter().copied(), after.rooted)
        .with_rooting(after.rooting(), after.people.first_admission())
}

/// Project's state in force is a row of this machine, made with the Owners and the rooting handed
/// in: it is made again when either changes (Project's notes, TRIAL[project-13]), parents first and
/// only where the fold differs from the row (`core_project::moves::fold_unfolded`).
fn project_rows(view: &dyn View, after: &Folded) -> Batch {
    core_project::moves::fold_unfolded(view, &project_handed(after))
}

#[cfg(test)]
pub(crate) mod tests {
    //! The fold step on stores in memory, as the Gate's commit would apply its batches. Named
    //! after VA-3, VA-9, VA-10, VA-12, GR-3 and GR-5 where they fit.

    use super::*;
    use crate::types::Times;
    use crate::verbs::VerbTable;
    use core_decls::grant::powers;
    use core_grant::GrantKind;
    use core_grant::fold::{FirstGrants, TakeBack, payload as grant_payload};
    use core_machine::MachineClass;
    use core_pack::{Tables, put_together};
    use core_pack_api::{Declaration, Version};
    use core_people::PersonKind;
    use core_people::acts::{
        Admitted, KIND_KEY_ENROLLED, KIND_KEY_REMOVED, KIND_PERSON_ADMITTED, KIND_PERSON_PUT_OUT,
        KeyClass, KeyEnrolment, KeyRemoval, PURPOSE_KEY_POSSESSION, PutOut, PutOutHow,
        possession_message,
    };
    use core_rows::replica::CopyState;
    use core_rows::scope::Place;
    use core_rows::store::{Change, Marker, Op};
    use core_secret::{KeyHandle, Keystore};
    use core_store::{Store, WriteHandle};
    use core_vault::{ActBody, RootedBy, VaultId, vault_id_of};
    use serde::Serialize;
    use std::sync::Arc;

    mod enrolment_pins;
    mod joined_backup;
    mod order_machine;
    mod owner_reach;
    mod pin_order;
    mod policy_line;
    mod raise_candidates;
    mod raise_gate;

    const P: Purpose = Purpose::new("test.gate_fold");

    pub(crate) fn id(name: &str) -> Id {
        Id::of(P, &[name.as_bytes()])
    }
    fn place() -> Place {
        Place::whole_world(id("world"))
    }
    fn stamp() -> Stamp {
        Stamp {
            who: id("gate"),
            when: Moment(1),
            basis: id("receipt"),
            machine: id("machine"),
        }
    }
    fn tables() -> Arc<Tables> {
        Arc::new(
            put_together(
                &Declaration::new(Name::new("core"), Version::new(1, 0, 0)),
                &[],
            )
            .expect("an empty core declaration"),
        )
    }
    pub(crate) fn bytes<T: Serialize>(v: &T) -> Vec<u8> {
        postcard::to_allocvec(v).expect("a payload encodes")
    }
    pub(crate) fn first_person() -> PersonId {
        PersonId::of(&[b"first"])
    }

    /// One machine's store, its folded state, and the commits the fold's steps make.
    pub(crate) struct TestMachine {
        store: Store,
        write: WriteHandle,
        pub(crate) folded: Folded,
        tables: Arc<Tables>,
    }

    impl TestMachine {
        /// The first commit of start C: the first person, and with `grants` the first Owner's Grant.
        pub(crate) fn new(tables: &Arc<Tables>, grants: bool) -> TestMachine {
            let (store, mut write) = Store::open_in_memory();
            let first = first_person();
            let rows =
                core_people::person::first_person(first, PersonKind::Human, "the owner", place());
            write
                .apply(Change::from_batch(rows, &stamp()))
                .expect("the first person is written");
            if grants {
                let people = core_people::person::part_from_rows(&store.snapshot());
                let (_, b) = core_grant::rows::first_commit(
                    first,
                    vec![],
                    [1; 32],
                    &log::log_place(),
                    id("receipt 1"),
                    &people,
                )
                .expect("the first Grants");
                write
                    .apply(Change::from_batch(b, &stamp()))
                    .expect("the first Grants are written");
            }
            let mut m = TestMachine {
                store,
                write,
                folded: Folded::empty(),
                tables: tables.clone(),
            };
            let read = m.read();
            m.folded = Folded::from_rows(&read.snapshot, &FoldContext::of(&read))
                .expect("no root: from rows");
            m
        }
        fn read(&self) -> ReadState {
            ReadState {
                snapshot: self.store.snapshot(),
                folded: std::sync::Arc::new(self.folded.clone()),
                tables: self.tables.clone(),
                verbs: Arc::new(VerbTable::default()),
                copy: CopyState {
                    storage: id("copy"),
                    joined: true,
                },
                machine: id("copy"),
                times: Times {
                    recording: Moment(100),
                    authority: Moment(100),
                },
            }
        }
        pub(crate) fn view(&self) -> core_store::Snapshot {
            self.store.snapshot()
        }
        /// The commit door, cut short: the steps' batches in one commit, the markers cleared.
        fn apply(&mut self, steps: Vec<FoldStep>, clear: Vec<Marker>) {
            let Some(next) = steps.last().map(|s| s.next.clone()) else {
                return;
            };
            let batch = steps.into_iter().fold(Batch::new(), |b, s| b.and(s.batch));
            let mut change = Change::from_batch(batch, &stamp());
            change.ops.extend(clear.into_iter().map(|m| Op::Clear {
                work: m.work,
                key: m.key,
                token: m.token,
            }));
            let done = self.write.apply(change).expect("the fold's batch applies");
            self.folded = next;
            self.folded.store_seq = done.seq;
        }
        pub(crate) fn take(&mut self, act: &SignedAct) -> FoldOutcome {
            let step = fold_one(&self.read(), act).expect("the act folds");
            let outcome = step.outcome;
            self.apply(vec![step], vec![]);
            outcome
        }
        pub(crate) fn take_all(&mut self, acts: &[SignedAct]) -> Vec<FoldOutcome> {
            let steps = fold_run(&self.read(), acts).expect("the acts fold");
            let outcomes = steps.iter().map(|s| s.outcome).collect();
            self.apply(steps, vec![]);
            outcomes
        }
        fn tick(&mut self) -> Vec<FoldOutcome> {
            let read = self.read();
            let markers = read.snapshot.markers(&log::WORK_RETRY_HELD);
            let steps = retry_held(&read).expect("the held acts fold");
            let outcomes = steps.iter().map(|s| s.outcome).collect();
            self.apply(steps, markers);
            outcomes
        }
    }

    /// The keys of one test and each signer's sequence.
    pub(crate) struct Signers {
        ks: Keystore,
        seq: BTreeMap<PublicKey, u64>,
    }

    impl Signers {
        fn key(&mut self) -> (KeyHandle, PublicKey) {
            let h = self.ks.generate();
            let p = self.ks.public(&h).expect("the key was just made");
            (h, p)
        }
        fn sign(
            &mut self,
            key: &KeyHandle,
            vault: VaultId,
            kind: Name,
            payload: Vec<u8>,
            mut parents: Vec<ActId>,
        ) -> SignedAct {
            let signer = self.ks.public(key).expect("a key of this test");
            let seq = self.seq.entry(signer).or_insert(0);
            *seq += 1;
            parents.sort();
            let body = ActBody {
                vault: Some(vault),
                kind,
                payload,
                signer,
                seq: *seq,
                parents,
                at: Moment(10 + *seq),
                actor: None,
            };
            SignedAct::sign(body, &self.ks, key).expect("the keystore signs")
        }
        /// An act after every head of `m`'s log.
        pub(crate) fn next(
            &mut self,
            m: &TestMachine,
            key: &KeyHandle,
            vault: VaultId,
            kind: Name,
            payload: Vec<u8>,
        ) -> SignedAct {
            self.sign(key, vault, kind, payload, log::heads(&m.view()))
        }
    }

    /// Start A's rooting commit (step 2, 4.5): the first act by the owner's key, then on its
    /// chain the admission of the first person, the first Grants, the owner key's enrolment, the
    /// recovery root and this machine's profile. The first Grants come before the enrolment so
    /// that People is handed "the first person is an Owner" for it.
    pub(crate) struct StartA {
        pub(crate) s: Signers,
        pub(crate) owner: KeyHandle,
        owner_pub: PublicKey,
        recovery: KeyHandle,
        /// The kit's second key of the recovery root.
        kit: KeyHandle,
        recovery_pub: PublicKey,
        pub(crate) vault: VaultId,
        pub(crate) acts: Vec<SignedAct>,
        /// The key of the machine that made the vault (the home at first).
        machine: KeyHandle,
    }

    pub(crate) fn start_a(m: &TestMachine) -> StartA {
        let mut s = Signers {
            ks: Keystore::in_memory(),
            seq: BTreeMap::new(),
        };
        let (owner, owner_pub) = s.key();
        let (recovery, recovery_pub) = s.key();
        let (kit, kit_pub) = s.key();
        let (machine_key, _) = s.key();
        let first = first_person();
        let body =
            core_vault::start::first_act_body(owner_pub, [3; 32], RootedBy::OwnerKey, Moment(1));
        let first_act = SignedAct::sign(body, &s.ks, &owner).expect("the first act is signed");
        s.seq.insert(owner_pub, 1);
        let vault = vault_id_of(&first_act);
        let rows = core_people::person::part_from_rows(&m.view());
        let admit = core_people::person::rooting_admissions(&rows).remove(0);
        let enrol = core_people::keys::enrol_key(&rows, first, owner_pub, KeyClass::Device, None)
            .expect("enrol");
        let possession =
            s.ks.sign(
                &recovery,
                PURPOSE_KEY_POSSESSION,
                &possession_message(Some(vault), first, recovery_pub, KeyClass::RecoveryRoot),
            )
            .expect("the root proves it holds its key");
        // Card T24: a recovery root names both of its keys, the authority key and the kit's second key.
        let root = core_people::keys::set_recovery_root_keys(
            &rows,
            first,
            recovery_pub,
            Some(kit_pub),
            Some(possession),
        )
        .expect("recovery root");
        let profile = core_machine::pairing::first_machine_draft(
            &s.ks,
            &machine_key,
            vault,
            first,
            MachineClass::Yours,
        )
        .expect("the machine signs its identity");
        let grants = grant_payload(&FirstGrants {
            first_person: first,
            defaults: vec![],
            build_table: [9; 32],
        });
        let drafts = vec![
            (admit.kind, admit.payload),
            (grant_kinds::FIRST_GRANTS, grants),
            (enrol.kind, enrol.payload),
            (root.kind, root.payload),
            (profile.kind, profile.payload),
        ];
        let mut acts = vec![first_act];
        for (kind, payload) in drafts {
            let parent = acts.last().expect("the first act").id();
            let act = s.sign(&owner, vault, kind, payload, vec![parent]);
            acts.push(act);
        }
        StartA {
            s,
            owner,
            owner_pub,
            recovery,
            recovery_pub,
            kit,
            vault,
            acts,
            machine: machine_key,
        }
    }

    /// An act signed AS THE KIT (card T24): the recovery root's authority key signs the frame, and
    /// the kit's second key signs beside it. The authority key alone is the box's and opens a hold only.
    fn as_the_kit(a: &mut StartA, kind: Name, payload: Vec<u8>, parents: Vec<ActId>) -> SignedAct {
        let (root, root_pub, kit) = (a.recovery, a.recovery_pub, a.kit);
        as_a_kit(a, (&root, root_pub), &kit, kind, payload, parents)
    }

    /// [`as_the_kit`] for any person's recovery root: its authority key and the kit's second key.
    fn as_a_kit(
        a: &mut StartA,
        root: (&KeyHandle, PublicKey),
        kit: &KeyHandle,
        kind: Name,
        payload: Vec<u8>,
        mut parents: Vec<ActId>,
    ) -> SignedAct {
        let seq = a.s.seq.entry(root.1).or_insert(0);
        *seq += 1;
        parents.sort();
        let mut body = ActBody {
            vault: Some(a.vault),
            kind,
            payload,
            signer: root.1,
            seq: *seq,
            parents,
            at: Moment(10 + *seq),
            actor: None,
        };
        let second =
            a.s.ks
                .sign(
                    kit,
                    people_acts::PURPOSE_KIT_SECOND,
                    &people_acts::kit_message(&body, &body.payload),
                )
                .expect("the kit signs");
        people_acts::kit_add_second(&mut body, &second);
        SignedAct::sign(body, &a.s.ks, root.0).expect("the keystore signs")
    }

    /// Card T23 with People's rule for a further key (a person who holds a key takes one more only from a key or
    /// the kit of their own): `person`, who is in and holds no key, made an Owner WITH A KEY OF OWNER GRADE. The
    /// Owner binds a first key for them (of no owner grade: they were no Owner then) and gives them the Owner's
    /// role, which asks for that key; they set their own recovery root, and their kit enrols the key that is an
    /// Owner's. Gives that key, the give, and the four acts in order.
    pub(crate) fn made_an_owner_with_an_owner_key(
        a: &mut StartA,
        m: &mut TestMachine,
        person: PersonId,
    ) -> (KeyHandle, SignedAct, Vec<SignedAct>) {
        let (first, _, first_key) = enrolment(a, person);
        let first_key = a.s.next(m, &a.owner, a.vault, KIND_KEY_ENROLLED, first_key);
        assert_eq!(
            m.take(&first_key),
            FoldOutcome::Counted,
            "the Owner binds the person's first key"
        );
        let owner_role = Give {
            holder: Holder::person(person),
            role: Some(core_grant::roles::OWNER),
            powers: BTreeSet::new(),
            reach: Reach::Vault,
            kind: GrantKind::Ordinary,
            line_maxima: BTreeMap::new(),
            widens: None,
        };
        let give = a.s.next(
            m,
            &a.owner,
            a.vault,
            grant_kinds::GIVE,
            grant_payload(&owner_role),
        );
        assert_eq!(
            m.take(&give),
            FoldOutcome::Counted,
            "the Owner's role, given to a person who holds a key"
        );
        let (key, by_kit) = an_owner_key_from_their_kit(a, m, person, &first);
        (key, give.clone(), [vec![first_key, give], by_kit].concat())
    }

    /// The second half of [`made_an_owner_with_an_owner_key`], for an Owner who holds the key `own` (of no owner
    /// grade): their own key sets their recovery root, and their kit enrols the key that is an Owner's. Gives that
    /// key and the two acts in order.
    fn an_owner_key_from_their_kit(
        a: &mut StartA,
        m: &mut TestMachine,
        person: PersonId,
        own: &KeyHandle,
    ) -> (KeyHandle, Vec<SignedAct>) {
        let ((root, root_pub), (kit, kit_pub)) = (a.s.key(), a.s.key());
        let possession =
            a.s.ks
                .sign(
                    &root,
                    PURPOSE_KEY_POSSESSION,
                    &possession_message(Some(a.vault), person, root_pub, KeyClass::RecoveryRoot),
                )
                .expect("the root proves it holds its key");
        let set = people_acts::RecoveryRootSet {
            person,
            root: root_pub,
            possession: Some(possession),
            anchor: kit_pub,
        };
        let set = a.s.next(
            m,
            own,
            a.vault,
            people_acts::KIND_RECOVERY_ROOT_SET,
            bytes(&set),
        );
        assert_eq!(
            m.take(&set),
            FoldOutcome::Counted,
            "their own key sets their recovery root"
        );
        let (key, key_pub, enrol) = enrolment(a, person);
        let enrol = as_a_kit(
            a,
            (&root, root_pub),
            &kit,
            KIND_KEY_ENROLLED,
            enrol,
            log::heads(&m.view()),
        );
        assert_eq!(
            m.take(&enrol),
            FoldOutcome::Counted,
            "their kit enrols a further key"
        );
        assert!(
            m.folded
                .people
                .key_record(&key_pub)
                .is_some_and(|r| r.owner_grade),
            "a key bound as an Owner's"
        );
        (key, vec![set, enrol])
    }

    /// After start A: the Owner admits a second person, gives them `memory.read`, and enrols a
    /// key for them. Gives the machine, the signers, the second person, their key, every act in
    /// order, and the Grant given.
    struct Second {
        m: TestMachine,
        a: StartA,
        p2: PersonId,
        k2: KeyHandle,
        acts: Vec<SignedAct>,
        g2: GrantId,
    }

    fn give_payload(holder: Holder, power: Name) -> Vec<u8> {
        grant_payload(&give_of(holder, power))
    }

    /// A give of one power over the whole vault.
    fn give_of(holder: Holder, power: Name) -> Give {
        Give {
            holder,
            role: None,
            powers: [power].into(),
            reach: Reach::Vault,
            kind: GrantKind::Ordinary,
            line_maxima: BTreeMap::new(),
            widens: None,
        }
    }

    fn second() -> Second {
        let t = tables();
        let mut m = TestMachine::new(&t, false);
        let mut a = start_a(&m);
        let outcomes = m.take_all(&a.acts);
        assert!(
            outcomes.iter().all(|o| *o == FoldOutcome::Counted),
            "the rooting commit counts whole: {outcomes:?}"
        );
        let mut acts = a.acts.clone();
        let p2 = PersonId::of(&[b"second"]);
        let admitted = Admitted {
            person: p2,
            kind: PersonKind::Human,
            invitation: None,
            rooting: false,
            first: false,
        };
        let admit = a.s.next(
            &m,
            &a.owner,
            a.vault,
            KIND_PERSON_ADMITTED,
            bytes(&admitted),
        );
        assert_eq!(m.take(&admit), FoldOutcome::Counted);
        let give = a.s.next(
            &m,
            &a.owner,
            a.vault,
            grant_kinds::GIVE,
            give_payload(Holder::person(p2), powers::READ),
        );
        assert_eq!(m.take(&give), FoldOutcome::Counted);
        let (k2, k2_pub) = a.s.key();
        let possession =
            a.s.ks
                .sign(
                    &k2,
                    PURPOSE_KEY_POSSESSION,
                    &possession_message(Some(a.vault), p2, k2_pub, KeyClass::Device),
                )
                .expect("sign");
        let enrolment = KeyEnrolment {
            person: p2,
            key: k2_pub,
            class: KeyClass::Device,
            possession: Some(possession),
        };
        let enrol =
            a.s.next(&m, &a.owner, a.vault, KIND_KEY_ENROLLED, bytes(&enrolment));
        assert_eq!(m.take(&enrol), FoldOutcome::Counted);
        let g2 = GrantId::of(&[&give.id().0.to_stored()]);
        acts.extend([admit, give, enrol]);
        Second {
            m,
            a,
            p2,
            k2,
            acts,
            g2,
        }
    }

    /// The ruling on a let-back-in, at the fold: a Grant the fold met BEFORE a put-out (here
    /// a put-out with no take-back after it, as one comes from a machine that had not seen the give) is ended by the
    /// put-out's own fold, and a let-back-in revives none of it.
    #[test]
    fn a_grant_the_fold_met_before_a_put_out_is_ended_by_it_and_a_let_back_in_revives_none() {
        let Second {
            mut m,
            mut a,
            p2,
            g2,
            ..
        } = second();
        let out = a.s.next(
            &m,
            &a.owner,
            a.vault,
            KIND_PERSON_PUT_OUT,
            bytes(&PutOut {
                person: p2,
                how: PutOutHow::Remove,
            }),
        );
        assert_eq!(m.take(&out), FoldOutcome::Counted);
        assert_eq!(
            m.folded.grant.grant(&g2).map(|(_, state)| state),
            Some(core_grant::GrantState::Ended),
            "the put-out ended her Grant"
        );
        let back = a.s.next(
            &m,
            &a.owner,
            a.vault,
            people_acts::KIND_PERSON_LET_BACK_IN,
            bytes(&people_acts::LetBackIn { person: p2 }),
        );
        assert_eq!(m.take(&back), FoldOutcome::Counted);
        assert!(m.folded.people.is_in(&p2), "she is in again");
        assert!(
            m.folded.grant.standing_of(&Holder::person(p2)).is_empty(),
            "no Grant of before stands"
        );
    }

    /// A key put out, let back in and put out again reports the SECOND
    /// put-out as its end, and none while its person is in.
    #[test]
    fn a_keys_standing_ends_at_the_put_out_that_holds_not_at_a_lifted_one() {
        let Second {
            mut m,
            mut a,
            p2,
            k2,
            ..
        } = second();
        let k2_pub = a.s.ks.public(&k2).expect("a key of the test");
        let mut step = |m: &mut TestMachine, kind, body: Vec<u8>| {
            let act = a.s.next(m, &a.owner, a.vault, kind, body);
            assert_eq!(m.take(&act), FoldOutcome::Counted, "{}", act.body.kind);
            act.id()
        };
        let out = bytes(&PutOut {
            person: p2,
            how: PutOutHow::Remove,
        });
        let back = bytes(&people_acts::LetBackIn { person: p2 });
        let first = step(&mut m, KIND_PERSON_PUT_OUT, out.clone());
        assert_eq!(
            m.folded.standing_of(&k2_pub).and_then(|s| s.until),
            Some(first)
        );
        step(&mut m, people_acts::KIND_PERSON_LET_BACK_IN, back);
        assert_eq!(
            m.folded.standing_of(&k2_pub).and_then(|s| s.until),
            None,
            "in again: the first end is lifted"
        );
        let second = step(&mut m, KIND_PERSON_PUT_OUT, out);
        assert_eq!(
            m.folded.standing_of(&k2_pub).and_then(|s| s.until),
            Some(second),
            "the second put-out ends it"
        );
    }

    // Guards against a machine removal counting on one machine only.
    #[test]
    fn a_proved_end_that_lands_nothing_is_recorded_as_counting_for_nothing_over_every_earlier_row()
    {
        let (store, mut write) = Store::open_in_memory();
        let word = core_machine::words::LAST_FULL_COPY;
        let earlier_rows = [
            Verdict::Counted,
            Verdict::CountsForNothing(SIGNER_WITHOUT_STANDING),
            Verdict::Proved,
        ];
        for (n, earlier) in earlier_rows.into_iter().enumerate() {
            let end = ActId(id(&format!("end {n}")));
            let before = match &earlier {
                Verdict::Proved => {
                    log::record_end_proof(&store.snapshot(), &end, true, Verdict::Counted)
                }
                v => log::record_verdict(&store.snapshot(), &end, v.clone()),
            };
            write
                .apply(Change::from_batch(
                    before.expect("the earlier row"),
                    &stamp(),
                ))
                .expect("the earlier row is written");
            let judged = Judged {
                verdict: Verdict::CountsForNothing(word.clone()),
                ends: Some(Name::new("machine.standing")),
            };
            let batch = record(&store.snapshot(), &end, judged)
                .unwrap_or_else(|r| panic!("over {earlier:?}: {}", r.word));
            write
                .apply(Change::from_batch(batch, &stamp()))
                .expect("the fold's word is written");
            assert_eq!(
                log::verdict(&store.snapshot(), &end),
                Some(Verdict::CountsForNothing(word.clone())),
                "over {earlier:?}"
            );
        }
    }

    // Guards against a once-yes spent on a person it never approved.
    #[test]
    fn a_once_yes_for_one_put_out_does_not_authorize_a_put_out_of_another_person() {
        use crate::opening::OnceTarget;
        use core_checkin::{AskId, OnceYes};
        let Second {
            mut m,
            mut a,
            p2,
            k2,
            ..
        } = second();
        let (one, other) = (
            PersonId::of(&[b"first victim"]),
            PersonId::of(&[b"second victim"]),
        );
        for victim in [one, other] {
            let admitted = Admitted {
                person: victim,
                kind: PersonKind::Human,
                invitation: None,
                rooting: false,
                first: false,
            };
            let admit = a.s.next(
                &m,
                &a.owner,
                a.vault,
                KIND_PERSON_ADMITTED,
                bytes(&admitted),
            );
            assert_eq!(m.take(&admit), FoldOutcome::Counted);
        }
        let digest = OnceTarget::PeoplePutOut {
            person: one,
            how: PutOutHow::Remove,
        }
        .digest();
        let once = OnceYes {
            ask: AskId(id("once-ask")),
            held_act: id("once-held"),
            effect: id("once-effect"),
            requester: p2,
            verb: Name::new("people.put_out"),
            power: powers::REMOVE,
            opening_key: None,
            reach: Reach::Vault,
            target_digest: digest,
            program: false,
        };
        let once_act = a.s.next(
            &m,
            &a.owner,
            a.vault,
            core_checkin::ACT_ONCE_YES,
            bytes(&once),
        );
        assert_eq!(
            m.take(&once_act),
            FoldOutcome::Counted,
            "the Owner's once-yes counts"
        );
        let wrong = a.s.sign(
            &k2,
            a.vault,
            KIND_PERSON_PUT_OUT,
            bytes(&PutOut {
                person: other,
                how: PutOutHow::Remove,
            }),
            log::heads(&m.view()),
        );
        m.take(&wrong);
        assert!(
            matches!(
                log::verdict(&m.view(), &wrong.id()),
                Some(Verdict::CountsForNothing(_))
            ),
            "a put-out of another person counts for nothing: {:?}",
            log::verdict(&m.view(), &wrong.id())
        );
        assert!(
            m.folded.people.is_in(&other),
            "the second victim is still in"
        );
        let exact = a.s.sign(
            &k2,
            a.vault,
            KIND_PERSON_PUT_OUT,
            bytes(&PutOut {
                person: one,
                how: PutOutHow::Remove,
            }),
            log::heads(&m.view()),
        );
        assert_eq!(
            m.take(&exact),
            FoldOutcome::Counted,
            "the exact put-out the once-yes approved counts"
        );
        assert!(!m.folded.people.is_in(&one), "the first victim is out");
    }

    // Guards against first Grants from a key that does not root the vault.
    #[test]
    fn the_first_grants_count_only_when_the_key_that_roots_the_vault_signs_them() {
        let Second {
            mut m, mut a, k2, ..
        } = second();
        let forged = a.s.sign(
            &k2,
            a.vault,
            grant_kinds::FIRST_GRANTS,
            grant_payload(&FirstGrants {
                first_person: first_person(),
                defaults: vec![],
                build_table: [9; 32],
            }),
            log::heads(&m.view()),
        );
        assert_eq!(
            m.take(&forged),
            FoldOutcome::Refused,
            "first Grants signed by another key count for nothing"
        );
        assert_eq!(
            log::verdict(&m.view(), &forged.id()),
            Some(Verdict::CountsForNothing(NOT_THE_ROOT))
        );
        assert_eq!(
            m.folded.owners(),
            &[first_person()],
            "the forged act changes no Owner"
        );
    }

    fn assert_same(x: &Folded, y: &Folded) {
        assert_eq!(x.vault, y.vault);
        assert_eq!(x.people, y.people);
        assert_eq!(x.grant, y.grant);
        assert_eq!(x.machine, y.machine);
        assert_eq!(x.setting, y.setting);
        assert_eq!(x.secret, y.secret);
        assert_eq!(x.copies, y.copies);
        assert_eq!(x.scope, y.scope);
        assert_eq!(x.once_yes, y.once_yes, "the signed once-yes approvals");
        assert_eq!(
            x.values.batch_pack_once_spent, y.values.batch_pack_once_spent,
            "the batch pack once-yes spend ledger"
        );
        assert_eq!(x.values.ends, y.values.ends, "the proved ends held");
        assert_eq!(x.rooted, y.rooted);
        assert_eq!(x.order(), y.order());
        assert_eq!(x.owners(), y.owners());
    }

    /// The log folded again, as at `open`. "Anything faster must equal it": the fold with the
    /// chain's shorter way is compared here with the reference alone, by the state and by the word
    /// on every act.
    fn opened(m: &TestMachine) -> Folded {
        opened_as(m, true)
    }

    /// The log folded again, as at `open`, by the way the Gate folds; `with_reference`: compared
    /// with the reference alone. The reference is a function of the acts a log holds, never of the
    /// order they arrived in: one comparison holds for every arrival order of the same acts.
    fn opened_as(m: &TestMachine, with_reference: bool) -> Folded {
        let read = m.read();
        let cx = FoldContext::of(&read);
        let (f, words) = fold_log(&read.snapshot, &cx).expect("the log folds at open");
        if with_reference {
            let (reference, reference_words) =
                fold_log_by_the_reference(&read.snapshot, &cx).expect("the reference folds");
            assert_same(&reference, &f);
            let plain = |w: Vec<(ActId, Judged)>| {
                w.into_iter()
                    .map(|(id, j)| (id, j.verdict, j.ends.is_some()))
                    .collect::<Vec<_>>()
            };
            assert_eq!(
                plain(reference_words),
                plain(words),
                "the words on the acts"
            );
        }
        f
    }

    /// Scope's four signed kinds have an owner in the fold: a room its maker signs counts and is in
    /// Scope's part (before, the act fell to "kind not owned"); a making signed by another person
    /// than its maker counts for nothing, with Scope's own word.
    #[test]
    fn a_room_made_by_a_signed_act_is_folded_by_scopes_rule() {
        use core_scope::roles::RoomRoles;
        use core_scope::room::RoomRoster;
        use core_scope::{Actor, ActorKind};
        let Second {
            mut m, mut a, k2, ..
        } = second();
        let maker = Actor {
            who: first_person().0,
            kind: ActorKind::Human,
        };
        let made = RoomRoster::make_at(
            Place::whole_world(id("the room's world")),
            RoomRoles::shipped(),
            &maker,
            Moment(50),
        )
        .expect("a room");
        let (kind, payload) = made.as_act();
        let act = a.s.next(&m, &a.owner, a.vault, kind, payload);
        assert_eq!(m.take(&act), FoldOutcome::Counted);
        assert_eq!(log::verdict(&m.view(), &act.id()), Some(Verdict::Counted));
        assert!(m.folded.scope.rooms.contains_key(&made.roster.room()));
        assert!(m.folded.scope.counted(&act.id().0));
        // The room's row is written from the part, at the room's own place: a room made in a rooted vault can be read.
        let row = m
            .view()
            .get(&RowKey::by_id(core_scope::TABLE_ROOM, made.roster.room()))
            .expect("the room's row");
        assert_eq!(
            RoomRoster::from_bytes(&row.body).expect("the row reads"),
            made.roster
        );
        assert_eq!(row.place, *made.roster.place());
        let other = RoomRoster::make_at(
            Place::whole_world(id("another world")),
            RoomRoles::shipped(),
            &maker,
            Moment(51),
        )
        .expect("a room");
        let (kind, payload) = other.as_act();
        let not_by_its_maker = a.s.next(&m, &k2, a.vault, kind, payload);
        assert_eq!(m.take(&not_by_its_maker), FoldOutcome::Refused);
        assert_eq!(
            log::verdict(&m.view(), &not_by_its_maker.id()),
            Some(Verdict::CountsForNothing(
                core_scope::words::LOG_LINE_ALTERED
            ))
        );
        assert!(!m.folded.scope.rooms.contains_key(&other.roster.room()));
        assert!(
            m.view()
                .get(&RowKey::by_id(core_scope::TABLE_ROOM, other.roster.room()))
                .is_none(),
            "an act that counts for nothing writes no row"
        );
        assert_same(&opened(&m), &m.folded);
    }

    #[test]
    fn start_a_folded_from_an_empty_state_gives_an_owner_who_can_then_give_a_grant() {
        let Second {
            m, a, p2, g2, acts, ..
        } = second();
        let first = first_person();
        assert!(m.folded.rooted);
        assert_eq!(
            m.folded.rooting(),
            core_people::Rooting::SelfHosted { root: a.owner_pub }
        );
        assert_eq!(m.folded.owners(), &[first]);
        assert_eq!(m.folded.people.person_of_key(&a.owner_pub), Some(first));
        assert!(
            m.folded
                .people
                .key_record(&a.owner_pub)
                .is_some_and(|r| r.owner_grade),
            "the first key is an owner key"
        );
        assert_eq!(
            m.folded.people.recovery_root_of(&first),
            Some(a.recovery_pub)
        );
        assert_eq!(
            m.folded.machine.everyone_in().len(),
            1,
            "this machine's profile"
        );
        assert!(m.folded.people.is_in(&p2));
        let standing = m.folded.grant.standing_of(&Holder::person(p2));
        assert_eq!(standing.iter().map(|g| g.id).collect::<Vec<_>>(), vec![g2]);
        // VA-10: the act, its verdict and its view in the same commit.
        let v = m.view();
        let give = &acts[acts.len() - 2];
        assert!(log::in_log(&v, &give.id()));
        assert_eq!(log::verdict(&v, &give.id()), Some(Verdict::Counted));
        assert!(
            v.get(&RowKey::by_id(core_grant::rows::TABLE_GRANT, g2.0))
                .is_some(),
            "the Grant row is the act's view"
        );
        assert!(
            core_machine::rows::read_machine_row(&v, &m.folded.machine.everyone_in()[0]).is_some()
        );
        assert_same(&opened(&m), &m.folded);
    }

    #[test]
    fn a_give_by_someone_without_the_power_is_kept_in_the_log_and_counts_for_nothing() {
        let Second {
            mut m, mut a, k2, ..
        } = second();
        let first = first_person();
        let before = m.folded.grant.clone();
        let give = a.s.next(
            &m,
            &k2,
            a.vault,
            grant_kinds::GIVE,
            give_payload(Holder::person(first), powers::READ),
        );
        assert_eq!(m.take(&give), FoldOutcome::Refused);
        let v = m.view();
        assert!(log::in_log(&v, &give.id()), "kept in the log");
        assert_eq!(
            log::verdict(&v, &give.id()),
            Some(Verdict::CountsForNothing(
                core_grant::words::GIVER_LACKS_POWER
            ))
        );
        assert_eq!(m.folded.grant, before, "it changes nothing");
        assert_eq!(
            m.folded.order().last(),
            Some(&give.id()),
            "its signer's sequence moved: it is in the fold's order"
        );
    }

    #[test]
    fn gr_5_the_last_owner_cannot_be_removed() {
        let Second { mut m, mut a, .. } = second();
        let first = first_person();
        let leave = a.s.next(
            &m,
            &a.owner,
            a.vault,
            KIND_PERSON_PUT_OUT,
            bytes(&PutOut {
                person: first,
                how: PutOutHow::Leave,
            }),
        );
        assert_eq!(m.take(&leave), FoldOutcome::Refused);
        assert_eq!(
            log::verdict(&m.view(), &leave.id()),
            Some(Verdict::CountsForNothing(core_people::words::LAST_OWNER))
        );
        assert!(m.folded.people.is_in(&first));
        // Grant's own half: the Owner's Grant taken back by its holder.
        let owner_grant = GrantId::of(&[&a.acts[2].id().0.to_stored(), b"owner"]);
        let take = a.s.next(
            &m,
            &a.owner,
            a.vault,
            grant_kinds::TAKE_BACK,
            grant_payload(&TakeBack { grant: owner_grant }),
        );
        assert_eq!(m.take(&take), FoldOutcome::Refused);
        assert_eq!(
            log::verdict(&m.view(), &take.id()),
            Some(Verdict::CountsForNothing(core_grant::words::LAST_OWNER))
        );
        assert_eq!(m.folded.owners(), &[first]);
    }

    #[test]
    fn va_10_an_act_held_aside_for_its_signers_enrolment_counts_when_the_enrolment_arrives() {
        let Second {
            m: mut x,
            mut a,
            p2,
            k2,
            acts,
            ..
        } = second();
        let leave = a.s.next(
            &x,
            &k2,
            a.vault,
            KIND_PERSON_PUT_OUT,
            bytes(&PutOut {
                person: p2,
                how: PutOutHow::Leave,
            }),
        );
        let (enrolment, before) = acts.split_last().expect("acts");
        let mut y = TestMachine::new(&tables(), false);
        y.take_all(before);
        assert_eq!(y.take(&leave), FoldOutcome::HeldAside);
        let v = y.view();
        assert!(
            !log::in_log(&v, &leave.id()) && log::held(&v, &leave.id()).is_some(),
            "held aside: not in the log"
        );
        assert!(y.folded.people.is_in(&p2), "nothing is applied");
        assert_eq!(y.take(enrolment), FoldOutcome::Counted);
        assert_eq!(
            y.view().markers(&log::WORK_RETRY_HELD).len(),
            1,
            "the enrolment's arrival owes a retry"
        );
        assert_eq!(y.tick(), vec![FoldOutcome::Counted]);
        assert!(!y.folded.people.is_in(&p2));
        assert!(y.view().markers(&log::WORK_RETRY_HELD).is_empty());
        assert_eq!(x.take(&leave), FoldOutcome::Counted);
        assert_same(&x.folded, &y.folded);
    }

    #[test]
    fn a_signer_the_fold_never_knew_is_held_aside_and_nothing_is_applied() {
        let Second {
            mut m, mut a, p2, ..
        } = second();
        let (stranger, stranger_pub) = a.s.key();
        let before = m.folded.clone();
        let give = a.s.next(
            &m,
            &stranger,
            a.vault,
            grant_kinds::GIVE,
            give_payload(Holder::person(p2), powers::WORK),
        );
        assert_eq!(m.take(&give), FoldOutcome::HeldAside);
        let v = m.view();
        assert!(!log::in_log(&v, &give.id()));
        let held = log::held(&v, &give.id()).expect("a held row");
        assert!(
            held.reasons
                .contains(&core_vault::HeldReason::SignerNotKnown(stranger_pub))
        );
        assert_same(&m.folded, &before);
    }

    #[test]
    fn va_12_with_no_root_the_folded_state_is_made_from_the_rows_of_this_one_machine() {
        let mut m = TestMachine::new(&tables(), true);
        let first = first_person();
        let v = m.view();
        let f = &m.folded;
        assert_eq!(*f.people, core_people::person::part_from_rows(&v));
        assert_eq!(*f.grant, core_grant::rows::part_from_rows(&v).0);
        assert_eq!(*f.setting, core_setting::SettingPart::from_rows(&v));
        assert!(!f.rooted);
        assert_eq!(f.rooting(), core_people::Rooting::None);
        assert_eq!(f.vault.state(), RootState::MadeNotRooted);
        // Machine's second pass: the one machine is in and is the home, by its storage id, with no record.
        assert_eq!(
            f.machine.everyone_in(),
            vec![MachineId(id("copy"))],
            "the one machine is in"
        );
        assert_eq!(f.machine.home(), Some(MachineId(id("copy"))));
        assert!(
            f.machine.record(&MachineId(id("copy"))).is_none(),
            "the one machine has no profile"
        );
        assert_eq!(f.owners(), &[first]);
        let read = m.read();
        assert_same(
            &Folded::at_open(&read.snapshot, &FoldContext::of(&read)).expect("open"),
            f,
        );
        // The rooting folds into empty parts: the Grants of the rows are not given twice.
        let a = start_a(&m);
        assert!(
            m.take_all(&a.acts)
                .iter()
                .all(|o| *o == FoldOutcome::Counted)
        );
        assert!(m.folded.rooted);
        assert_eq!(m.folded.owners(), &[first]);
        let read = m.read();
        let refused = Folded::from_rows(&read.snapshot, &FoldContext::of(&read))
            .err()
            .map(|r| r.word);
        assert_eq!(refused, Some(crate::folded::ROOTED_STORE));
        assert_same(
            &Folded::at_open(&read.snapshot, &FoldContext::of(&read)).expect("open"),
            &m.folded,
        );
    }

    /// Card T26 (MA-6): with no root the one machine is named by its signing key, the name its
    /// profile carries after the rooting; the storage id names a copy.
    #[test]
    fn t26_with_no_root_the_one_machine_is_named_by_its_signing_key() {
        let m = TestMachine::new(&tables(), true);
        let (_, key) = Signers {
            ks: Keystore::in_memory(),
            seq: BTreeMap::new(),
        }
        .key();
        let read = m.read();
        let f =
            Folded::at_open_of_key(&read.snapshot, &FoldContext::of(&read), &key).expect("open");
        assert_eq!(f.machine.everyone_in(), vec![MachineId::of_key(&key)]);
        assert_eq!(f.machine.home(), Some(MachineId::of_key(&key)));
        assert_eq!(
            f.machine.machine_of_key(&key),
            Some(MachineId::of_key(&key))
        );
        assert_ne!(
            MachineId::of_key(&key),
            MachineId(id("copy")),
            "not the storage id"
        );
    }

    #[test]
    fn va_3_the_commit_check_refuses_what_the_fold_counts() {
        let t = tables();
        let mut m = TestMachine::new(&t, false);
        let mut a = start_a(&m);
        m.take_all(&a.acts);
        let first = first_person();
        let heads = log::heads(&m.view());
        // The owner's ruling of 1 Dec 2026 (card T2): the holder of the root always stays. Start A's
        // owner key is the root, so the fold itself counts its removal for nothing.
        let drop_owner_key = a.s.sign(
            &a.owner,
            a.vault,
            KIND_KEY_REMOVED,
            bytes(&KeyRemoval {
                person: first,
                key: a.owner_pub,
            }),
            heads,
        );
        // Card T24: the recovery root's removal is signed as the kit; its authority key alone is the box's.
        let root_removal = bytes(&KeyRemoval {
            person: first,
            key: a.recovery_pub,
        });
        let drop_root = as_the_kit(
            &mut a,
            KIND_KEY_REMOVED,
            root_removal.clone(),
            vec![drop_owner_key.id()],
        );
        let read = m.read();
        let steps = fold_run(&read, &[drop_owner_key.clone(), drop_root]).expect("folds");
        assert_eq!(
            steps.iter().map(|s| s.outcome).collect::<Vec<_>>(),
            vec![FoldOutcome::Refused, FoldOutcome::Counted]
        );
        // For every other key there is no last-key rule in the fold: the recovery root's own removal
        // counts, and the commit's check refuses it (PE-8: an owner key stands and no recovery root does).
        let after = &steps.last().expect("two steps").next;
        assert_eq!(
            check_ways_remain(&read.folded, after).err().map(|r| r.word),
            Some(core_people::words::RECOVERY_ROOT_MISSING)
        );
        // On this machine only the recovery root removes itself: the fold counts it, the check
        // refuses it, and the removed key stands no more (VA-11).
        a.s.seq.insert(a.recovery_pub, 0);
        let drop_root_alone = as_the_kit(
            &mut a,
            KIND_KEY_REMOVED,
            root_removal,
            log::heads(&m.view()),
        );
        assert_eq!(m.take(&drop_root_alone), FoldOutcome::Counted);
        assert_eq!(
            log::verdict(&m.view(), &drop_root_alone.id()),
            Some(Verdict::Proved),
            "an end that counts is proved"
        );
        assert_eq!(
            check_ways_remain(&read.folded, &m.folded)
                .err()
                .map(|r| r.word),
            Some(core_people::words::RECOVERY_ROOT_MISSING)
        );
        assert!(
            m.folded
                .standing_of(&a.recovery_pub)
                .is_some_and(|s| s.until == Some(drop_root_alone.id()))
        );
        let late = a.s.next(
            &m,
            &a.recovery,
            a.vault,
            grant_kinds::GIVE,
            give_payload(Holder::person(first), powers::READ),
        );
        assert_eq!(m.take(&late), FoldOutcome::Refused);
        assert_eq!(
            log::verdict(&m.view(), &late.id()),
            Some(Verdict::CountsForNothing(SIGNER_WITHOUT_STANDING))
        );
        // The removal of the root's key, arriving late (the fold is made again): it counts for
        // nothing on its own branch, the key still speaks for the first person, and its acts count.
        assert_eq!(m.take(&drop_owner_key), FoldOutcome::Refused);
        assert_eq!(
            log::verdict(&m.view(), &drop_owner_key.id()),
            Some(Verdict::CountsForNothing(core_vault::words::ROOT_STAYS))
        );
        assert_eq!(m.folded.people.person_of_key(&a.owner_pub), Some(first));
        assert!(
            m.folded
                .standing_of(&a.owner_pub)
                .is_some_and(|s| s.until.is_none()),
            "the root's standing is Vault's"
        );
        let by_root = a.s.next(
            &m,
            &a.owner,
            a.vault,
            grant_kinds::GIVE,
            give_payload(Holder::person(first), powers::READ),
        );
        // Grant's own rule answers, for the first person: the key was not taken as speaking for nobody.
        assert_eq!(m.take(&by_root), FoldOutcome::Refused);
        assert_eq!(
            log::verdict(&m.view(), &by_root.id()),
            Some(Verdict::CountsForNothing(core_grant::words::OWN_WIDENING))
        );
    }

    /// Card T2 (gate-g4-13 closed). Before the card this test showed VA-11 broken: an end stopped
    /// an act of its moment only when it sorted first. Now: the removal of a key and the leave its
    /// person signs with that key are made at the same moment. Both are ends; each is proved on its
    /// own branch and BOTH COUNT, in both orders of their ids and in both arrival orders.
    #[test]
    fn va_11_an_end_of_a_key_concurrent_with_its_act_stops_the_act_only_when_it_sorts_first() {
        for end_sorts_first in [true, false] {
            let Second {
                m: mut x,
                mut a,
                p2,
                k2,
                acts,
                ..
            } = second();
            let k2_pub = a.s.ks.public(&k2).expect("the second person's key");
            let mut heads = log::heads(&x.view());
            heads.sort();
            // The leave signed by the key and the Owner's removal of that key, each signed at 64
            // moments: one pair whose ids fall the wanted way is taken.
            let sign_at = |key: &KeyHandle,
                           signer: PublicKey,
                           seq: u64,
                           kind: Name,
                           payload: Vec<u8>,
                           t: u64| {
                let body = ActBody {
                    vault: Some(a.vault),
                    kind,
                    payload,
                    signer,
                    seq,
                    parents: heads.clone(),
                    at: Moment(200 + t),
                    actor: None,
                };
                SignedAct::sign(body, &a.s.ks, key).expect("the keystore signs")
            };
            let next_of = |k: &PublicKey| a.s.seq.get(k).copied().unwrap_or(0) + 1;
            let (seq, k2_seq) = (next_of(&a.owner_pub), next_of(&k2_pub));
            let leaves: Vec<SignedAct> = (0..64)
                .map(|t| {
                    sign_at(
                        &k2,
                        k2_pub,
                        k2_seq,
                        KIND_PERSON_PUT_OUT,
                        bytes(&PutOut {
                            person: p2,
                            how: PutOutHow::Leave,
                        }),
                        t,
                    )
                })
                .collect();
            let removals: Vec<SignedAct> = (0..64)
                .map(|t| {
                    sign_at(
                        &a.owner,
                        a.owner_pub,
                        seq,
                        KIND_KEY_REMOVED,
                        bytes(&KeyRemoval {
                            person: p2,
                            key: k2_pub,
                        }),
                        t,
                    )
                })
                .collect();
            let (leave, removal) = leaves
                .iter()
                .flat_map(|l| removals.iter().map(move |r| (l, r)))
                .find(|(l, r)| (r.id() < l.id()) == end_sorts_first)
                .map(|(l, r)| (l.clone(), r.clone()))
                .expect("of 64 x 64 pairs one falls each way");
            a.s.seq.insert(k2_pub, k2_seq);
            a.s.seq.insert(a.owner_pub, seq);
            let mut y = TestMachine::new(&tables(), false);
            y.take_all(&acts);
            x.take(&removal);
            x.take(&leave);
            y.take(&leave);
            y.take(&removal);
            assert_same(&x.folded, &y.folded);
            for m in [&x, &y] {
                assert_eq!(
                    log::verdict(&m.view(), &removal.id()),
                    Some(Verdict::Proved),
                    "the removal counts"
                );
                assert_eq!(
                    log::verdict(&m.view(), &leave.id()),
                    Some(Verdict::Proved),
                    "the leave counts"
                );
                assert!(!m.folded.people.is_in(&p2), "the person left");
                assert_eq!(
                    m.folded.people.person_of_key(&k2_pub),
                    None,
                    "the key speaks for nobody"
                );
                assert!(
                    m.folded
                        .standing_of(&k2_pub)
                        .is_some_and(|s| s.until.is_some()),
                    "the key's standing ended"
                );
                assert!(
                    !m.folded.ancestry().is_ancestor(&leave.id(), &removal.id()),
                    "neither end had seen the other"
                );
                assert_same(&opened(m), &m.folded);
            }
        }
    }

    // -----------------------------------------------------------------------------------------
    // Card T2: every arrival order of small logs
    // -----------------------------------------------------------------------------------------

    /// Every arrival order of `late` after `base`: a machine takes the acts one by one and retries
    /// what it held; every machine ends in the same folded state, with the same verdicts, equal to
    /// the log folded again at `open`. Gives one of the machines.
    fn every_arrival_order(base: &[SignedAct], late: &[SignedAct]) -> TestMachine {
        every_arrival_order_on(&tables(), base, late)
    }

    /// [`every_arrival_order`] on machines of a build with these tables.
    fn every_arrival_order_on(
        tables: &Arc<Tables>,
        base: &[SignedAct],
        late: &[SignedAct],
    ) -> TestMachine {
        every_arrival_order_with(tables, base, late, &|_| {})
    }

    /// [`every_arrival_order_on`], each machine made ready by `prepare` after it took `base` (rows of its own that are no acts).
    fn every_arrival_order_with(
        tables: &Arc<Tables>,
        base: &[SignedAct],
        late: &[SignedAct],
        prepare: &dyn Fn(&mut TestMachine),
    ) -> TestMachine {
        let mut orders: Vec<Vec<usize>> = vec![vec![]];
        for _ in 0..late.len() {
            orders = orders
                .into_iter()
                .flat_map(|o| {
                    (0..late.len())
                        .filter(|i| !o.contains(i))
                        .map(|i| o.iter().copied().chain([i]).collect::<Vec<_>>())
                        .collect::<Vec<_>>()
                })
                .collect();
        }
        let mut first: Option<TestMachine> = None;
        for order in orders {
            let mut m = TestMachine::new(tables, false);
            m.take_all(base);
            prepare(&mut m);
            for i in &order {
                m.take(&late[*i]);
                for _ in 0..8 {
                    if m.view().markers(&log::WORK_RETRY_HELD).is_empty() {
                        break;
                    }
                    m.tick();
                }
            }
            assert_same(&opened_as(&m, first.is_none()), &m.folded);
            match &first {
                Some(f) => {
                    assert_same(&f.folded, &m.folded);
                    for act in late {
                        assert_eq!(
                            log::verdict(&f.view(), &act.id()),
                            log::verdict(&m.view(), &act.id()),
                            "arrival order {order:?}"
                        );
                    }
                }
                None => first = Some(m),
            }
        }
        first.expect("one arrival order")
    }

    // Guards a same-moment owner give lending owner grade to a mark move.
    #[test]
    fn a_mark_moved_by_a_person_made_an_owner_at_the_same_moment_counts_for_nothing_in_every_arrival_order()
     {
        use core_decls::setting::SetBy;
        use core_setting::MarkMove;
        let undo_key = core_setting::undo_send_window_key();
        let to = if undo_key.set_by == SetBy::Risky {
            SetBy::Normal
        } else {
            SetBy::Risky
        };
        let mv = MarkMove {
            key: undo_key.name.clone(),
            to,
        }
        .encode();
        let mut d = Declaration::new(Name::new("core"), Version::new(1, 0, 0));
        d.keys.push(undo_key);
        let t = Arc::new(put_together(&d, &[]).expect("a core declaration with one key"));
        let Second {
            mut a, mut acts, ..
        } = second();
        let mut m = TestMachine::new(&t, false);
        m.take_all(&acts);
        let person = PersonId::of(&[b"an owner for a while"]);
        let admitted = Admitted {
            person,
            kind: PersonKind::Human,
            invitation: None,
            rooting: false,
            first: false,
        };
        let admit = a.s.next(
            &m,
            &a.owner,
            a.vault,
            KIND_PERSON_ADMITTED,
            bytes(&admitted),
        );
        assert_eq!(m.take(&admit), FoldOutcome::Counted);
        let (owner_key, was_owner, made) = made_an_owner_with_an_owner_key(&mut a, &mut m, person);
        let taken = TakeBack {
            grant: GrantId::of(&[&was_owner.id().0.to_stored()]),
        };
        let take = a.s.next(
            &m,
            &a.owner,
            a.vault,
            grant_kinds::TAKE_BACK,
            grant_payload(&taken),
        );
        assert_eq!(m.take(&take), FoldOutcome::Counted);
        acts.push(admit);
        acts.extend(made);
        acts.push(take);
        let heads = log::heads(&m.view());
        let make_owner = Give {
            holder: Holder::person(person),
            role: Some(core_grant::roles::OWNER),
            powers: BTreeSet::new(),
            reach: Reach::Vault,
            kind: GrantKind::Ordinary,
            line_maxima: BTreeMap::new(),
            widens: None,
        };
        let owner_pub = a.s.ks.public(&a.owner).expect("the owner's key");
        let owner_key_pub = a.s.ks.public(&owner_key).expect("the new owner's key");
        let sign_at =
            |key: &KeyHandle, signer: PublicKey, seq: u64, kind: Name, payload: Vec<u8>, t: u64| {
                let body = ActBody {
                    vault: Some(a.vault),
                    kind,
                    payload,
                    signer,
                    seq,
                    parents: heads.clone(),
                    at: Moment(200 + t),
                    actor: None,
                };
                SignedAct::sign(body, &a.s.ks, key).expect("the keystore signs")
            };
        let give_seq = a.s.seq.get(&owner_pub).copied().unwrap_or(0) + 1;
        let move_seq = a.s.seq.get(&owner_key_pub).copied().unwrap_or(0) + 1;
        let gives: Vec<SignedAct> = (0..64)
            .map(|t| {
                sign_at(
                    &a.owner,
                    owner_pub,
                    give_seq,
                    grant_kinds::GIVE,
                    grant_payload(&make_owner),
                    t,
                )
            })
            .collect();
        let moves: Vec<SignedAct> = (0..64)
            .map(|t| {
                sign_at(
                    &owner_key,
                    owner_key_pub,
                    move_seq,
                    core_setting::ACT_MOVE_MARK,
                    mv.clone(),
                    t,
                )
            })
            .collect();
        let (give, unseen) = gives
            .iter()
            .flat_map(|g| moves.iter().map(move |u| (g, u)))
            .find(|(g, u)| g.id() < u.id())
            .map(|(g, u)| (g.clone(), u.clone()))
            .expect("of 64 x 64 pairs one falls each way");
        let m = every_arrival_order_on(&t, &acts, &[give.clone(), unseen.clone()]);
        assert_eq!(
            log::verdict(&m.view(), &give.id()),
            Some(Verdict::Counted),
            "the give"
        );
        assert!(
            matches!(
                log::verdict(&m.view(), &unseen.id()),
                Some(Verdict::CountsForNothing(_))
            ),
            "the move: {:?}",
            log::verdict(&m.view(), &unseen.id())
        );
    }

    pub(crate) fn enrolment(a: &mut StartA, person: PersonId) -> (KeyHandle, PublicKey, Vec<u8>) {
        let (k, k_pub) = a.s.key();
        let possession =
            a.s.ks
                .sign(
                    &k,
                    PURPOSE_KEY_POSSESSION,
                    &possession_message(Some(a.vault), person, k_pub, KeyClass::Device),
                )
                .expect("sign");
        (
            k,
            k_pub,
            bytes(&KeyEnrolment {
                person,
                key: k_pub,
                class: KeyClass::Device,
                possession: Some(possession),
            }),
        )
    }

    /// Card T2: an end reaches every act it had not seen, also when the end waits on its parent.
    /// The Owner removes the second person's key in an act that follows another act of the Owner's;
    /// at the same moment that key enrols one more key for its person. In all six arrival orders
    /// (the removal before its parent among them) the removal is proved and the enrolment counts
    /// for nothing: it is kept in the log as a proposal.
    #[test]
    fn t2_an_end_that_waits_on_its_parent_reaches_an_act_of_its_moment_in_every_arrival_order() {
        let Second {
            m,
            mut a,
            p2,
            k2,
            acts,
            ..
        } = second();
        let k2_pub = a.s.ks.public(&k2).expect("the second person's key");
        let heads = log::heads(&m.view());
        let parent = a.s.sign(
            &a.owner,
            a.vault,
            grant_kinds::GIVE,
            give_payload(Holder::person(p2), powers::WORK),
            heads.clone(),
        );
        let removal = a.s.sign(
            &a.owner,
            a.vault,
            KIND_KEY_REMOVED,
            bytes(&KeyRemoval {
                person: p2,
                key: k2_pub,
            }),
            vec![parent.id()],
        );
        let (_, k4_pub, enrol) = enrolment(&mut a, p2);
        let by_removed_key = a.s.sign(&k2, a.vault, KIND_KEY_ENROLLED, enrol, heads);
        // Without the removal, the key's enrolment of one more key counts.
        let mut alone = TestMachine::new(&tables(), false);
        alone.take_all(&acts);
        assert_eq!(alone.take(&by_removed_key), FoldOutcome::Counted);
        assert_eq!(alone.folded.people.person_of_key(&k4_pub), Some(p2));
        let m = every_arrival_order(&acts, &[parent, removal.clone(), by_removed_key.clone()]);
        assert_eq!(
            log::verdict(&m.view(), &removal.id()),
            Some(Verdict::Proved)
        );
        assert_eq!(
            log::verdict(&m.view(), &by_removed_key.id()),
            Some(Verdict::CountsForNothing(SIGNER_WITHOUT_STANDING))
        );
        assert!(
            log::in_log(&m.view(), &by_removed_key.id()),
            "kept in the log as a proposal"
        );
        assert_eq!(m.folded.people.person_of_key(&k4_pub), None);
        assert_eq!(m.folded.people.person_of_key(&k2_pub), None);
    }

    // Guards a removed key still signing beside its own removal.
    #[test]
    fn an_act_whose_signer_key_has_an_unseen_proved_end_counts_for_nothing() {
        let Second {
            m,
            mut a,
            p2,
            k2,
            acts,
            ..
        } = second();
        let k2_pub = a.s.ks.public(&k2).expect("the second person's key");
        let heads = log::heads(&m.view());
        let (_, k4_pub, enrol) = enrolment(&mut a, p2);
        let sign_at =
            |key: &KeyHandle, signer: PublicKey, seq: u64, kind: Name, payload: Vec<u8>, t: u64| {
                let body = ActBody {
                    vault: Some(a.vault),
                    kind,
                    payload,
                    signer,
                    seq,
                    parents: heads.clone(),
                    at: Moment(200 + t),
                    actor: None,
                };
                SignedAct::sign(body, &a.s.ks, key).expect("the keystore signs")
            };
        let enrol_seq = a.s.seq.get(&k2_pub).copied().unwrap_or(0) + 1;
        let remove_seq = a.s.seq.get(&a.owner_pub).copied().unwrap_or(0) + 1;
        let by_key: Vec<SignedAct> = (0..64)
            .map(|t| sign_at(&k2, k2_pub, enrol_seq, KIND_KEY_ENROLLED, enrol.clone(), t))
            .collect();
        let removals: Vec<SignedAct> = (0..64)
            .map(|t| {
                sign_at(
                    &a.owner,
                    a.owner_pub,
                    remove_seq,
                    KIND_KEY_REMOVED,
                    bytes(&KeyRemoval {
                        person: p2,
                        key: k2_pub,
                    }),
                    t,
                )
            })
            .collect();
        let (by_removed_key, removal) = by_key
            .iter()
            .flat_map(|l| removals.iter().map(move |r| (l, r)))
            .find(|(l, r)| l.id() < r.id())
            .map(|(l, r)| (l.clone(), r.clone()))
            .expect("of 64 x 64 pairs one falls each way");
        let mut alone = TestMachine::new(&tables(), false);
        alone.take_all(&acts);
        assert_eq!(
            alone.take(&by_removed_key),
            FoldOutcome::Counted,
            "without the removal the act counts"
        );
        assert_eq!(alone.folded.people.person_of_key(&k4_pub), Some(p2));
        let m = every_arrival_order(&acts, &[removal.clone(), by_removed_key.clone()]);
        assert_eq!(
            log::verdict(&m.view(), &removal.id()),
            Some(Verdict::Proved),
            "the removal"
        );
        assert_eq!(
            log::verdict(&m.view(), &by_removed_key.id()),
            Some(Verdict::CountsForNothing(SIGNER_WITHOUT_STANDING)),
            "the act beside its key's unseen end"
        );
        assert_eq!(
            m.folded.people.person_of_key(&k4_pub),
            None,
            "the act's key is not bound"
        );
        assert_eq!(
            m.folded.people.person_of_key(&k2_pub),
            None,
            "the removed key speaks for nobody"
        );
    }

    /// Card T2: "Two keys of one person that remove each other at the same moment both end", in
    /// both arrival orders, and neither signs anything that counts afterwards.
    #[test]
    fn t2_two_keys_of_one_person_that_remove_each_other_at_the_same_moment_both_end() {
        let Second {
            mut m,
            mut a,
            p2,
            k2,
            mut acts,
            ..
        } = second();
        let k2_pub = a.s.ks.public(&k2).expect("the second person's key");
        // The second key of the second person, vouched for by the first.
        let (k3, k3_pub, enrol) = enrolment(&mut a, p2);
        let enrol = a.s.next(&m, &k2, a.vault, KIND_KEY_ENROLLED, enrol);
        assert_eq!(m.take(&enrol), FoldOutcome::Counted);
        acts.push(enrol);
        let heads = log::heads(&m.view());
        let e1 = a.s.sign(
            &k2,
            a.vault,
            KIND_KEY_REMOVED,
            bytes(&KeyRemoval {
                person: p2,
                key: k3_pub,
            }),
            heads.clone(),
        );
        let e2 = a.s.sign(
            &k3,
            a.vault,
            KIND_KEY_REMOVED,
            bytes(&KeyRemoval {
                person: p2,
                key: k2_pub,
            }),
            heads,
        );
        let mut m = every_arrival_order(&acts, &[e1.clone(), e2.clone()]);
        for (end, key) in [(&e1, k3_pub), (&e2, k2_pub)] {
            assert_eq!(log::verdict(&m.view(), &end.id()), Some(Verdict::Proved));
            assert_eq!(m.folded.people.person_of_key(&key), None, "both keys end");
            assert!(
                m.folded
                    .standing_of(&key)
                    .is_some_and(|s| s.until.is_some())
            );
        }
        assert!(
            m.folded.people.is_in(&p2),
            "the person is still in: the kit or the box is the way back in"
        );
        for key in [&k2, &k3] {
            let (_, k_pub, enrol) = enrolment(&mut a, p2);
            let late = a.s.next(&m, key, a.vault, KIND_KEY_ENROLLED, enrol);
            assert_eq!(m.take(&late), FoldOutcome::Refused);
            assert_eq!(
                log::verdict(&m.view(), &late.id()),
                Some(Verdict::CountsForNothing(SIGNER_WITHOUT_STANDING))
            );
            assert_eq!(m.folded.people.person_of_key(&k_pub), None);
        }
    }

    /// Card T2 through Grant's `judge_act`: a take-back reaches an act made under the Grant at the
    /// same moment. The Owner gives the second person the power to add people; then, at one moment,
    /// the Owner takes that Grant back and the second person admits a third. In both arrival orders
    /// (and whichever id sorts first: four rounds with new keys) the take-back is proved and the
    /// admission counts for nothing; without the take-back it counts.
    #[test]
    fn t2_a_take_back_reaches_an_act_made_under_the_grant_at_the_same_moment_in_every_arrival_order()
     {
        for round in 0u8..4 {
            let Second {
                mut m,
                mut a,
                p2,
                k2,
                mut acts,
                ..
            } = second();
            let give = a.s.next(
                &m,
                &a.owner,
                a.vault,
                grant_kinds::GIVE,
                give_payload(Holder::person(p2), powers::INVITE),
            );
            assert_eq!(m.take(&give), FoldOutcome::Counted);
            let given = GrantId::of(&[&give.id().0.to_stored()]);
            acts.push(give);
            let heads = log::heads(&m.view());
            let p3 = PersonId::of(&[b"third", &[round]]);
            let admitted = Admitted {
                person: p3,
                kind: PersonKind::Human,
                invitation: None,
                rooting: false,
                first: false,
            };
            let admit = a.s.sign(
                &k2,
                a.vault,
                KIND_PERSON_ADMITTED,
                bytes(&admitted),
                heads.clone(),
            );
            let take = a.s.sign(
                &a.owner,
                a.vault,
                grant_kinds::TAKE_BACK,
                grant_payload(&TakeBack { grant: given }),
                heads,
            );
            let mut alone = TestMachine::new(&tables(), false);
            alone.take_all(&acts);
            assert_eq!(
                alone.take(&admit),
                FoldOutcome::Counted,
                "under the Grant the admission counts"
            );
            let m = every_arrival_order(&acts, &[take.clone(), admit.clone()]);
            assert_eq!(log::verdict(&m.view(), &take.id()), Some(Verdict::Proved));
            assert!(
                matches!(
                    log::verdict(&m.view(), &admit.id()),
                    Some(Verdict::CountsForNothing(_))
                ),
                "round {round}"
            );
            assert!(!m.folded.people.is_in(&p3), "round {round}");
            assert!(
                log::in_log(&m.view(), &admit.id()),
                "kept in the log as a proposal"
            );
        }
    }

    /// The owner's ruling of 1 Dec 2026 where NEITHER Owner holds the root (it was handed on): at one
    /// moment each puts the other out. Each end is proved on its own branch, where two Owners stand;
    /// together they would leave no Owner, so the end that comes LATER in Vault's order counts for
    /// nothing with Grant's word for the last Owner, in both arrival orders and in both orders of the
    /// two ids (rounds with new keys until each was met). The word is read from the fold: Vault's
    /// stored verdict of an end proved at the tip is not written again (a line for Vault's builder).
    #[test]
    fn t2_two_owners_of_whom_neither_holds_the_root_never_leave_the_vault_without_an_owner() {
        let (mut first_stays, mut second_stays) = (false, false);
        for round in 0..64 {
            if first_stays && second_stays {
                break;
            }
            let Second {
                mut m,
                mut a,
                p2,
                k2,
                mut acts,
                ..
            } = second();
            let first = first_person();
            let make_owner = Give {
                holder: Holder::person(p2),
                role: Some(core_grant::roles::OWNER),
                powers: BTreeSet::new(),
                reach: Reach::Vault,
                kind: GrantKind::Ordinary,
                line_maxima: BTreeMap::new(),
                widens: None,
            };
            let give = a.s.next(
                &m,
                &a.owner,
                a.vault,
                grant_kinds::GIVE,
                grant_payload(&make_owner),
            );
            assert_eq!(m.take(&give), FoldOutcome::Counted);
            let (_, elsewhere) = a.s.key();
            let handed_on = core_vault::part::RootHandedOn { to: elsewhere };
            let hand_on = a.s.next(
                &m,
                &a.owner,
                a.vault,
                core_vault::part::KIND_ROOT_HANDED_ON,
                bytes(&handed_on),
            );
            assert_eq!(
                m.take(&hand_on),
                FoldOutcome::Counted,
                "the root is handed on to a key of neither Owner"
            );
            assert_eq!(m.folded.owners().len(), 2, "two Owners");
            // An Owner is put out only with an owner key (People's fold). The second Owner's first key is of no owner
            // grade (they were no Owner when it was bound): its put-out of the first counts for nothing, though two
            // Owners stand and the root is held elsewhere. They take an owner key by their kit.
            let no_owner_key = a.s.next(
                &m,
                &k2,
                a.vault,
                KIND_PERSON_PUT_OUT,
                bytes(&PutOut {
                    person: first,
                    how: PutOutHow::Remove,
                }),
            );
            assert_eq!(m.take(&no_owner_key), FoldOutcome::Refused, "round {round}");
            assert_eq!(
                log::verdict(&m.view(), &no_owner_key.id()),
                Some(Verdict::CountsForNothing(
                    core_people::words::NOT_AN_OWNER_KEY
                ))
            );
            let (k2, by_kit) = an_owner_key_from_their_kit(&mut a, &mut m, p2, &k2);
            acts.extend([vec![give, hand_on, no_owner_key], by_kit].concat());
            let heads = log::heads(&m.view());
            let second_out = a.s.sign(
                &a.owner,
                a.vault,
                KIND_PERSON_PUT_OUT,
                bytes(&PutOut {
                    person: p2,
                    how: PutOutHow::Remove,
                }),
                heads.clone(),
            );
            let first_out = a.s.sign(
                &k2,
                a.vault,
                KIND_PERSON_PUT_OUT,
                bytes(&PutOut {
                    person: first,
                    how: PutOutHow::Remove,
                }),
                heads,
            );
            let late = [second_out.clone(), first_out.clone()];
            let mut stays_in = Vec::new();
            for arrival in [[0usize, 1], [1, 0]] {
                let mut m = TestMachine::new(&tables(), false);
                m.take_all(&acts);
                // Alone, each put-out counts: two Owners stand and the root is held elsewhere.
                assert_eq!(
                    m.take(&late[arrival[0]]),
                    FoldOutcome::Counted,
                    "round {round}"
                );
                m.take(&late[arrival[1]]);
                let f = opened(&m);
                assert_same(&f, &m.folded);
                let place = |act: &SignedAct| {
                    f.order()
                        .iter()
                        .position(|a| *a == act.id())
                        .expect("in the order")
                };
                let (earlier, later, stays, out) = if place(&second_out) < place(&first_out) {
                    (&second_out, &first_out, first, p2)
                } else {
                    (&first_out, &second_out, p2, first)
                };
                let read = m.read();
                let (_, words) =
                    fold_log(&read.snapshot, &FoldContext::of(&read)).expect("the log folds");
                let word = |act: &SignedAct| {
                    words
                        .iter()
                        .find(|(a, _)| *a == act.id())
                        .map(|(_, j)| j.verdict.clone())
                };
                assert_eq!(word(earlier), Some(Verdict::Proved), "round {round}");
                assert_eq!(
                    word(later),
                    Some(Verdict::CountsForNothing(core_grant::words::LAST_OWNER)),
                    "round {round}"
                );
                assert_eq!(
                    f.owners(),
                    &[stays],
                    "the vault keeps one Owner, round {round}"
                );
                assert!(
                    f.people.is_in(&stays) && !f.people.is_in(&out),
                    "round {round}"
                );
                stays_in.push(stays);
            }
            assert_eq!(
                stays_in[0], stays_in[1],
                "the same Owner stays in both arrival orders"
            );
            first_stays |= stays_in[0] == first;
            second_stays |= stays_in[0] == p2;
        }
        assert!(
            first_stays && second_stays,
            "both orders of the two ids were met"
        );
    }

    /// Grant's rows at a fold made again (the second reader's line on Grant's second run): a give
    /// made under an Owner's Grant counts and its row stands; the take-back of that Owner's Grant, of
    /// the same moment, arrives late and reaches the give. The give then counts for nothing and no
    /// standing row of it is left: Grant folds a reached give into an ENDED entry whichever of the
    /// two Vault's order meets first, so the row is rewritten as ended and Grant's rows are the
    /// part's. Shown for a give that sorts before the take-back and for one that sorts after it
    /// (the same give at another place, until both orders of the two ids were met). "Deleted" in
    /// the name is the baseline's word: the STANDING row written before the take-back arrived is
    /// gone from the store in both orders; since Grant keeps the reached give as an ended entry,
    /// its key holds an ended row and no key is deleted.
    #[test]
    fn a_standing_grant_row_that_a_late_take_back_reaches_is_deleted_when_the_log_is_folded_again()
    {
        let Second {
            mut m,
            mut a,
            p2,
            k2,
            mut acts,
            ..
        } = second();
        let make_owner = Give {
            holder: Holder::person(p2),
            role: Some(core_grant::roles::OWNER),
            powers: BTreeSet::new(),
            reach: Reach::Vault,
            kind: GrantKind::Ordinary,
            line_maxima: BTreeMap::new(),
            widens: None,
        };
        let owner_give = a.s.next(
            &m,
            &a.owner,
            a.vault,
            grant_kinds::GIVE,
            grant_payload(&make_owner),
        );
        assert_eq!(m.take(&owner_give), FoldOutcome::Counted);
        let owner_grant = GrantId::of(&[&owner_give.id().0.to_stored()]);
        acts.push(owner_give);
        let heads = log::heads(&m.view());
        let take = a.s.sign(
            &a.owner,
            a.vault,
            grant_kinds::TAKE_BACK,
            grant_payload(&TakeBack { grant: owner_grant }),
            heads.clone(),
        );
        let k2_pub = a.s.ks.public(&k2).expect("the second Owner's key");
        let k2_seq = a.s.seq.get(&k2_pub).copied().unwrap_or(0);
        let holder = Holder::person(first_person());
        let (mut give_first, mut take_first) = (false, false);
        // The keys are made new at each run, so where the take-back's id sorts is chance: with 64 tries the test failed
        // about 3 runs in 100 (one side never met). A try that meets a side already seen costs one signature.
        for n in 0..(1u32 << 16) {
            if give_first && take_first {
                break;
            }
            // The same give, by the same key with the same number, at another place: another id.
            a.s.seq.insert(k2_pub, k2_seq);
            let give = Give {
                reach: Reach::At(Place::whole_world(id(&format!("a world {n}")))),
                ..give_of(holder, powers::READ)
            };
            let under = a.s.sign(
                &k2,
                a.vault,
                grant_kinds::GIVE,
                grant_payload(&give),
                heads.clone(),
            );
            let sorts_first = under.id() < take.id();
            if if sorts_first { give_first } else { take_first } {
                continue;
            }
            let under_grant = GrantId::of(&[&under.id().0.to_stored()]);
            let row = RowKey::by_id(core_grant::rows::TABLE_GRANT, under_grant.0);
            let mut late = TestMachine::new(&tables(), false);
            late.take_all(&acts);
            assert_eq!(
                late.take(&under),
                FoldOutcome::Counted,
                "under the Owner's Grant the give counts"
            );
            assert!(
                core_grant::rows::part_from_rows(&late.view())
                    .0
                    .standing_of(&holder)
                    .iter()
                    .any(|g| g.id == under_grant),
                "the row of the give stands"
            );
            let stood = late
                .view()
                .get(&row)
                .expect("the standing row is in the store before the take-back arrives");
            assert_eq!(late.take(&take), FoldOutcome::Counted);
            assert!(
                matches!(
                    log::verdict(&late.view(), &under.id()),
                    Some(Verdict::CountsForNothing(_))
                ),
                "the take-back reaches the give (the give sorts first: {sorts_first})"
            );
            assert!(
                !late
                    .folded
                    .grant
                    .standing_of(&holder)
                    .iter()
                    .any(|g| g.id == under_grant),
                "the give no longer stands"
            );
            let owed = core_grant::rows::rewrite_rows_with_deletes(
                &late.view(),
                &late.folded.grant,
                &vault_place(),
            );
            assert!(
                owed.is_empty(),
                "Grant's rows are the part's: nothing to put, nothing to delete"
            );
            let (of_rows, unreadable) = core_grant::rows::part_from_rows(&late.view());
            assert!(
                unreadable.is_empty()
                    && !of_rows
                        .standing_of(&holder)
                        .iter()
                        .any(|g| g.id == under_grant),
                "no standing row of the give is left"
            );
            assert_eq!(
                late.view().get(&row).is_some(),
                late.folded.grant.grant(&under_grant).is_some(),
                "a row for an entry the part holds, none for one it does not"
            );
            // The promise in the test's name: the standing row that was written before the take-back
            // arrived is GONE from the store after the fold made again (its key holds an ended row or none).
            assert!(
                late.view().get(&row).is_none_or(|now| now != stood),
                "the standing row written before the take-back is gone from the store"
            );
            assert_ne!(
                late.folded.grant.grant(&under_grant).map(|g| g.1),
                Some(core_grant::GrantState::Standing),
                "and the part holds no standing entry for it"
            );
            every_arrival_order(&acts, &[take.clone(), under]);
            give_first |= sorts_first;
            take_first |= !sorts_first;
        }
        assert!(
            give_first && take_first,
            "both orders of the two ids were met"
        );
    }

    /// The owner's ruling of 1 Dec 2026 with card T2: the holder of the root always stays. A member
    /// removes the root holder's key at the same moment at which the Owner puts that member out: in
    /// both arrival orders the Owner's end is proved, the member's counts for nothing, and the vault
    /// keeps its Owner.
    #[test]
    fn t2_an_end_never_takes_the_standing_of_the_roots_holder_in_any_arrival_order() {
        let Second {
            m,
            mut a,
            p2,
            k2,
            acts,
            ..
        } = second();
        let first = first_person();
        let heads = log::heads(&m.view());
        let against_root = a.s.sign(
            &k2,
            a.vault,
            KIND_KEY_REMOVED,
            bytes(&KeyRemoval {
                person: first,
                key: a.owner_pub,
            }),
            heads.clone(),
        );
        let put_out = a.s.sign(
            &a.owner,
            a.vault,
            KIND_PERSON_PUT_OUT,
            bytes(&PutOut {
                person: p2,
                how: PutOutHow::Remove,
            }),
            heads,
        );
        let m = every_arrival_order(&acts, &[against_root.clone(), put_out.clone()]);
        assert_eq!(
            log::verdict(&m.view(), &put_out.id()),
            Some(Verdict::Proved)
        );
        assert!(matches!(
            log::verdict(&m.view(), &against_root.id()),
            Some(Verdict::CountsForNothing(_))
        ));
        assert!(!m.folded.people.is_in(&p2));
        assert_eq!(m.folded.people.person_of_key(&a.owner_pub), Some(first));
        assert_eq!(m.folded.owners(), &[first]);
        // The same against a signer who MAY remove an owner key: a second Owner, with a key bound as an
        // Owner's. Only the ruling stands between that signer and the root's holder, and its word is Vault's.
        let Second {
            mut m,
            mut a,
            mut acts,
            ..
        } = second();
        let p3 = PersonId::of(&[b"a second owner"]);
        let admitted = Admitted {
            person: p3,
            kind: PersonKind::Human,
            invitation: None,
            rooting: false,
            first: false,
        };
        let admit = a.s.next(
            &m,
            &a.owner,
            a.vault,
            KIND_PERSON_ADMITTED,
            bytes(&admitted),
        );
        assert_eq!(m.take(&admit), FoldOutcome::Counted);
        // Card T23: the Owner's role asks for a key first, and the key that is an Owner's comes from their own kit.
        let (k3, _, made) = made_an_owner_with_an_owner_key(&mut a, &mut m, p3);
        acts.push(admit);
        acts.extend(made);
        let heads = log::heads(&m.view());
        let against_root = a.s.sign(
            &k3,
            a.vault,
            KIND_KEY_REMOVED,
            bytes(&KeyRemoval {
                person: first,
                key: a.owner_pub,
            }),
            heads.clone(),
        );
        let put_out = a.s.sign(
            &a.owner,
            a.vault,
            KIND_PERSON_PUT_OUT,
            bytes(&PutOut {
                person: p3,
                how: PutOutHow::Remove,
            }),
            heads,
        );
        let mut alone = TestMachine::new(&tables(), false);
        alone.take_all(&acts);
        assert_eq!(alone.take(&against_root), FoldOutcome::Refused);
        assert_eq!(
            log::verdict(&alone.view(), &against_root.id()),
            Some(Verdict::CountsForNothing(core_vault::words::ROOT_STAYS))
        );
        let m = every_arrival_order(&acts, &[against_root.clone(), put_out.clone()]);
        assert_eq!(
            log::verdict(&m.view(), &put_out.id()),
            Some(Verdict::Proved)
        );
        assert_eq!(
            log::verdict(&m.view(), &against_root.id()),
            Some(Verdict::CountsForNothing(core_vault::words::ROOT_STAYS))
        );
        assert_eq!(m.folded.people.person_of_key(&a.owner_pub), Some(first));
        assert_eq!(m.folded.owners(), &[first]);
    }

    // -----------------------------------------------------------------------------------------
    // The second person by an invitation: People's `people.invitee_accepted`, signed by a new key
    // -----------------------------------------------------------------------------------------

    const LINK_SECRET: [u8; 32] = [42; 32];

    /// The first person invites by a link (People's `invite_by_link`), the terms co-signed by
    /// `cosigner`; the invitation's row is written as the commit of the invite would.
    fn invite_by_link(
        m: &mut TestMachine,
        a: &mut StartA,
        cosigner: &KeyHandle,
        nonce: u8,
    ) -> core_people::InvitationId {
        use core_people::invitee::{LinkInvite, PURPOSE_INVITER_ADMISSION, invite_by_link};
        let args = LinkInvite {
            inviter: first_person(),
            kind: PersonKind::Human,
            label: "the second person".into(),
            machine: id("copy"),
            now: Moment(10),
            lasts: 1_000,
            nonce: [nonce; 32],
            secret: LINK_SECRET,
            invitee_key: None,
            vault: Some(a.vault),
        };
        let d = invite_by_link(&m.folded.people, args).expect("the invite is drafted");
        let invitation = d.invitation.id;
        let terms = d
            .terms
            .clone()
            .expect("a rooted vault's invitation has terms");
        let cosign = (
            a.s.ks.public(cosigner).expect("a key of this test"),
            a.s.ks
                .sign(cosigner, PURPOSE_INVITER_ADMISSION, &terms.message())
                .expect("the inviter's key signs the terms"),
        );
        let batch = d
            .batch(&m.folded.people, &m.folded.rooting(), Some(cosign), place())
            .expect("the invitation's row");
        let done = m
            .write
            .apply(Change::from_batch(batch, &stamp()))
            .expect("the invitation is written");
        m.folded.store_seq = done.seq;
        invitation
    }

    /// The invitee's side: proves itself on this machine with a key it made, and signs People's
    /// draft of the accept as that key's first act over the log's heads.
    fn invitee_accept(
        m: &TestMachine,
        a: &mut StartA,
        invitation: core_people::InvitationId,
    ) -> (KeyHandle, PublicKey, SignedAct) {
        use core_people::invitee::{
            PURPOSE_INVITEE_PROOF, PresentedInvitee, invitee_accept_draft, invitee_message,
            prove_invitee,
        };
        let (nh, nk) = a.s.key();
        let ch = core_people::Challenge {
            vault: Some(a.vault),
            machine: id("copy"),
            nonce: [7; 32],
            at: Moment(20),
        };
        let signature =
            a.s.ks
                .sign(
                    &nh,
                    PURPOSE_INVITEE_PROOF,
                    &invitee_message(&ch, &invitation),
                )
                .expect("the invitee signs");
        let presented = PresentedInvitee {
            invitation,
            secret: LINK_SECRET,
            key: nk,
            signature,
        };
        let proved = prove_invitee(&m.view(), &presented, &ch).expect("the invitee is proved");
        let d = invitee_accept_draft(&m.view(), &proved, LINK_SECRET, KeyClass::Device)
            .expect("the accept is drafted");
        let act = a.s.next(m, &nh, a.vault, d.kind, d.payload);
        (nh, nk, act)
    }

    #[test]
    fn an_invitees_accept_signed_by_its_new_key_counts_and_that_key_then_speaks_for_the_new_person()
    {
        let Second { mut m, mut a, .. } = second();
        let owner = a.owner.clone();
        let invitation = invite_by_link(&mut m, &mut a, &owner, 1);
        // A wrong invitation: the secret in the accept does not open the commitment the inviter
        // signed. Its key is new too: check (b) lets it through, People's rule refuses it.
        let (_, _, good) = invitee_accept(&m, &mut a, invitation);
        let mut wrong: core_people::invitee::InviteeAccepted =
            good.read().expect("People's payload");
        wrong.secret = [1; 32];
        let (wh, _) = a.s.key();
        let wrong = a.s.next(
            &m,
            &wh,
            a.vault,
            core_people::acts::KIND_INVITEE_ACCEPTED,
            bytes(&wrong),
        );
        assert_eq!(m.take(&wrong), FoldOutcome::Refused);
        assert_eq!(
            log::verdict(&m.view(), &wrong.id()),
            Some(Verdict::CountsForNothing(
                core_people::words::INVITATION_SECRET_WRONG
            ))
        );
        // The good accept, signed by the key it binds: admitted and bound in one act.
        let (nh, nk, accept) = invitee_accept(&m, &mut a, invitation);
        let person = accept
            .read::<core_people::invitee::InviteeAccepted>()
            .expect("payload")
            .admission
            .terms
            .person;
        assert!(!m.folded.people.is_in(&person));
        assert_eq!(m.take(&accept), FoldOutcome::Counted);
        assert_eq!(
            log::verdict(&m.view(), &accept.id()),
            Some(Verdict::Counted)
        );
        assert!(m.folded.people.is_in(&person));
        assert_eq!(m.folded.people.person_of_key(&nk), Some(person));
        assert_eq!(
            m.folded.people.key_standing_acts(&nk),
            (Some(accept.id()), None)
        );
        // The new person's next act, signed by the key just bound, counts.
        let leave = a.s.next(
            &m,
            &nh,
            a.vault,
            KIND_PERSON_PUT_OUT,
            bytes(&PutOut {
                person,
                how: PutOutHow::Leave,
            }),
        );
        assert_eq!(m.take(&leave), FoldOutcome::Counted);
        assert!(!m.folded.people.is_in(&person));
        assert_same(&opened(&m), &m.folded);
    }

    #[test]
    fn an_invitees_accept_after_the_inviters_key_was_removed_is_refused() {
        let Second { mut m, mut a, .. } = second();
        // The inviter's key is a second key of the first person: the root's own key always stays
        // (the owner's ruling of 1 Dec 2026), so it cannot be the key that is removed here.
        let (inviter, inviter_pub, enrol) = enrolment(&mut a, first_person());
        let enrol =
            a.s.next(&m, &a.owner.clone(), a.vault, KIND_KEY_ENROLLED, enrol);
        assert_eq!(m.take(&enrol), FoldOutcome::Counted);
        let invitation = invite_by_link(&mut m, &mut a, &inviter, 2);
        // The Owner removes the key that co-signed the invitation's terms.
        let removal = KeyRemoval {
            person: first_person(),
            key: inviter_pub,
        };
        let removal = a.s.next(
            &m,
            &a.owner.clone(),
            a.vault,
            KIND_KEY_REMOVED,
            bytes(&removal),
        );
        assert_eq!(m.take(&removal), FoldOutcome::Counted);
        let (_, nk, accept) = invitee_accept(&m, &mut a, invitation);
        assert_eq!(m.take(&accept), FoldOutcome::Refused);
        assert_eq!(
            log::verdict(&m.view(), &accept.id()),
            Some(Verdict::CountsForNothing(core_people::words::NO_VOUCHER))
        );
        assert_eq!(m.folded.people.person_of_key(&nk), None);
    }

    /// The home and `n` more machines of the Owner's, paired, each with Replica's proof that it keeps
    /// everything: the record of its compare with the home, signed by both.
    struct FullCopies {
        a: StartA,
        base: Vec<SignedAct>,
        home: MachineId,
        /// Each paired machine with its key.
        paired: Vec<(MachineId, KeyHandle)>,
        records: Vec<core_replica::copies::CompareRecord>,
        heads: Vec<ActId>,
    }

    fn keep(m: &mut TestMachine, batch: Batch) {
        let done = m
            .write
            .apply(Change::from_batch(batch, &stamp()))
            .expect("the rows are written");
        m.folded.store_seq = done.seq;
    }

    fn full_copies_beside_the_home(tables: &Arc<Tables>, n: u8) -> FullCopies {
        use core_machine::pairing::{LinkAnswer, answer_pin, redeem, show_link};
        use core_replica::copies::{compare_with_home, countersign_compare, point_at_home};
        use core_vault::checkpoint::{PairingPin, QuorumPolicy};
        let mut author = TestMachine::new(tables, false);
        let mut a = start_a(&author);
        author.take_all(&a.acts);
        let home = author
            .folded
            .machine
            .effective_home()
            .expect("the machine that made the vault");
        let owner = a.owner.clone();
        let mut base = a.acts.clone();
        let mut paired = Vec::new();
        for k in 0..n {
            // The link is shown and redeemed on the home; the Owner signs the pairing commit.
            let pin = PairingPin {
                vault: a.vault,
                checkpoint: None,
                quorum: QuorumPolicy::owner_roots([a.owner_pub]),
            };
            let yours = Some(LinkAnswer {
                owner: first_person(),
                class: MachineClass::Yours,
            });
            let (link, shown) = show_link(
                &author.view(),
                &author.folded.machine,
                home,
                [7 + k; 32],
                pin,
                Reach::Vault,
                yours,
                None,
                Moment(5),
                place(),
            )
            .expect("the link is shown");
            keep(&mut author, shown);
            let (key, _) = a.s.key();
            let reply = answer_pin(&a.s.ks, &key, &link.offer()).expect("the machine answers");
            let redeemed = redeem(&author.view(), home, &reply).expect("the link is redeemed");
            let machine = redeemed.machine;
            keep(&mut author, redeemed.batch);
            for draft in redeemed.acts {
                let act =
                    a.s.next(&author, &owner, a.vault, draft.kind, draft.payload);
                assert_eq!(
                    author.take(&act),
                    FoldOutcome::Counted,
                    "the pairing commit counts"
                );
                base.push(act);
            }
            paired.push((machine, key));
        }
        let point = point_at_home(&author.view(), &[], home, Moment(20));
        let records: Vec<_> = paired
            .iter()
            .map(|(machine, key)| {
                let record = compare_with_home(&author.view(), &[], &point, *machine, &a.s.ks, key)
                    .expect("the copy holds every row");
                countersign_compare(&point, &record, &author.folded.machine, &a.s.ks, &a.machine)
                    .expect("the home signs")
            })
            .collect();
        let heads = log::heads(&author.view());
        FullCopies {
            a,
            base,
            home,
            paired,
            records,
            heads,
        }
    }

    impl FullCopies {
        /// Replica's rows on one machine: the records of the compares, and each paired machine's own
        /// row of what it holds, at the level that may become the home.
        fn keep_proofs(&self, m: &mut TestMachine) {
            use core_replica::holding::{Carriage, Holding, record_holding};
            for record in &self.records {
                keep(m, core_replica::copies::keep_compare(record));
            }
            for (machine, _) in &self.paired {
                let level = core_machine::settings::ResidenceLevel::FullCopy.residence();
                let row = record_holding(
                    &m.view(),
                    &Holding {
                        machine: *machine,
                        level,
                        carriage: Carriage::whole_vault(),
                        compared_at: None,
                    },
                );
                keep(m, row);
            }
        }
    }

    impl FullCopies {
        /// A machine's own rows are no part of the log: every second machine keeps Replica's proofs before the ends
        /// arrive and the others keep none, and all of them must fold one state.
        fn proofs_on_every_second_machine(&self) -> impl Fn(&mut TestMachine) + '_ {
            let made = std::cell::Cell::new(0u32);
            move |m: &mut TestMachine| {
                made.set(made.get() + 1);
                if made.get() % 2 == 0 {
                    self.keep_proofs(m);
                }
            }
        }

        fn removal(
            &mut self,
            key: &KeyHandle,
            machine: MachineId,
            reason: core_machine::acts::RemovalReason,
            parents: &[ActId],
        ) -> SignedAct {
            let payload = bytes(&core_machine::acts::Removal { machine, reason });
            self.a.s.sign(
                key,
                self.a.vault,
                core_machine::acts::KIND_REMOVED,
                payload,
                parents.to_vec(),
            )
        }

        /// The Owner's act that switches on the vault's risky Setting `machine.remove_last_full_copy`.
        fn relax(&mut self, parents: &[ActId]) -> SignedAct {
            let on = core_decls::setting::Value::Bool(true);
            let write = core_setting::SlotWrite::set(
                core_machine::settings::KEY_REMOVE_LAST_FULL_COPY,
                core_setting::SettingPlace::Vault,
                &on,
                vec![],
            );
            let owner = self.a.owner.clone();
            self.a.s.sign(
                &owner,
                self.a.vault,
                core_setting::ACT_SET,
                core_setting::SettingActPayload {
                    writes: vec![write],
                }
                .encode(),
                parents.to_vec(),
            )
        }
    }

    /// Each end with its machine and whether it counts: an end that counts is proved and its machine is out; an end
    /// that counts for nothing has Machine's word `machine.last_full_copy` and its machine stays in.
    fn assert_ends(m: &TestMachine, ends: &[(&SignedAct, MachineId, bool)]) {
        for (n, (act, machine, counts)) in ends.iter().enumerate() {
            let word = if *counts {
                Verdict::Proved
            } else {
                Verdict::CountsForNothing(core_machine::words::LAST_FULL_COPY)
            };
            assert_eq!(
                log::verdict(&m.view(), &act.id()),
                Some(word),
                "the verdict of end {n}"
            );
            assert_eq!(
                m.folded.machine.is_in(machine),
                !*counts,
                "the machine of end {n}"
            );
        }
    }

    /// The same for three ends of one moment of which one saw another, with the risky Setting on, where the end of
    /// the home must count: the Owner removes machine one and, after that, machine two, while the home gives itself
    /// up on the heads the first removal was signed on. In all six orders of arrival (the second removal before its
    /// parent among them) every end counts and one state is folded, with or without Replica's records on the machine.
    #[test]
    fn three_ends_of_one_moment_of_which_one_saw_another_give_one_state_in_every_arrival_order() {
        use core_machine::acts::RemovalReason::{ByOwner, GaveUp};
        let tables = tables();
        let mut c = full_copies_beside_the_home(&tables, 2);
        let (one, two, home) = (c.paired[0].0, c.paired[1].0, c.home);
        let (owner, home_key) = (c.a.owner.clone(), c.a.machine.clone());
        let relaxed = c.relax(&c.heads.clone());
        let base: Vec<SignedAct> = c.base.iter().cloned().chain([relaxed.clone()]).collect();
        let of_one = c.removal(&owner, one, ByOwner, &[relaxed.id()]);
        let of_two = c.removal(&owner, two, ByOwner, &[of_one.id()]);
        let of_home = c.removal(&home_key, home, GaveUp, &[relaxed.id()]);
        let late = [of_one, of_two, of_home];
        let m =
            every_arrival_order_with(&tables, &base, &late, &c.proofs_on_every_second_machine());
        assert_ends(
            &m,
            &[
                (&late[0], one, true),
                (&late[1], two, true),
                (&late[2], home, true),
            ],
        );
    }

    // Guards the last full copy being removed with the risky setting off.
    #[test]
    fn removing_the_home_machine_counts_for_nothing_while_the_risky_setting_is_off() {
        use core_machine::acts::RemovalReason;
        let Second { mut m, mut a, .. } = second();
        let home = m.folded.machine.effective_home().expect("the home machine");
        assert!(m.folded.machine.is_in(&home));
        let removal = a.s.next(
            &m,
            &a.owner,
            a.vault,
            core_machine::acts::KIND_REMOVED,
            bytes(&core_machine::acts::Removal {
                machine: home,
                reason: RemovalReason::ByOwner,
            }),
        );
        m.take(&removal);
        assert_eq!(
            log::verdict(&m.view(), &removal.id()),
            Some(Verdict::CountsForNothing(
                core_machine::words::LAST_FULL_COPY
            ))
        );
        assert!(m.folded.machine.is_in(&home), "the home stays in");
    }

    /// The cost of a step at the tip and of a step that folds again, on a log of `n` gives.
    /// Run by hand: `cargo test -p core-gate fold_cost -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn fold_cost_of_a_step_at_the_tip_and_of_folding_again() {
        for n in [100usize, 400] {
            let Second {
                mut m, mut a, p2, ..
            } = second();
            let fork_point = log::heads(&m.view());
            for _ in 0..n {
                let give = a.s.next(
                    &m,
                    &a.owner,
                    a.vault,
                    grant_kinds::GIVE,
                    give_payload(Holder::person(p2), powers::READ),
                );
                m.take(&give);
            }
            let tip = a.s.next(
                &m,
                &a.owner,
                a.vault,
                grant_kinds::GIVE,
                give_payload(Holder::person(p2), powers::READ),
            );
            let t = std::time::Instant::now();
            let step = fold_one(&m.read(), &tip).expect("folds");
            let at_tip = t.elapsed();
            assert_eq!(step.outcome, FoldOutcome::Counted);
            // Signed as the kit (card T24): the recovery root's key alone is the box's and gives nothing.
            let late = as_the_kit(
                &mut a,
                grant_kinds::GIVE,
                give_payload(Holder::person(p2), powers::WORK),
                fork_point,
            );
            let t = std::time::Instant::now();
            let step = fold_one(&m.read(), &late).expect("folds");
            let again = t.elapsed();
            assert_eq!(step.outcome, FoldOutcome::Counted);
            let acts = log::acts(&m.view());
            let t = std::time::Instant::now();
            assert!(acts.iter().all(SignedAct::verify));
            let verify = t.elapsed();
            println!(
                "log of {} acts: a step at the tip {:?}; a concurrent step, folded again, {:?}; of which checking every signature once {:?}",
                m.folded.order().len(),
                at_tip,
                again,
                verify
            );
        }
    }

    /// The cost of a log where every other act is an end: 100 gives, each taken back (209 acts). The
    /// whole log folded once; then an act of the tip's own moment, for which the log is folded again.
    /// Run by hand: `cargo test -p core-gate-read fold_cost -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn fold_cost_of_a_chain_with_a_hundred_take_backs() {
        let Second {
            mut m, mut a, p2, ..
        } = second();
        let mut before_the_tip = log::heads(&m.view());
        for _ in 0..100 {
            let give = a.s.next(
                &m,
                &a.owner,
                a.vault,
                grant_kinds::GIVE,
                give_payload(Holder::person(p2), powers::READ),
            );
            m.take(&give);
            before_the_tip = log::heads(&m.view());
            let take = TakeBack {
                grant: GrantId::of(&[&give.id().0.to_stored()]),
            };
            let take = a.s.next(
                &m,
                &a.owner,
                a.vault,
                grant_kinds::TAKE_BACK,
                grant_payload(&take),
            );
            m.take(&take);
        }
        let read = m.read();
        let cx = FoldContext::of(&read);
        let t = std::time::Instant::now();
        let (f, _) = fold_log(&read.snapshot, &cx).expect("the log folds");
        let whole = t.elapsed();
        let n = f.order().len();
        let late = as_the_kit(
            &mut a,
            grant_kinds::GIVE,
            give_payload(Holder::person(p2), powers::WORK),
            before_the_tip,
        );
        let t = std::time::Instant::now();
        let step = fold_one(&m.read(), &late).expect("folds");
        let again = t.elapsed();
        assert_eq!(step.outcome, FoldOutcome::Counted);
        println!(
            "a chain of {n} acts with 100 take-backs: folded in {whole:?} ({:?} an act); a step of the tip's own moment, folded again, {again:?}",
            whole / n as u32
        );
    }

    #[test]
    fn signer_owner_access_rejects_machine_signed_and_actor_bearing_acts() {
        use core_decls::grant::{OwnerAccess, owner_open_key};
        use core_decls::setting::{CompareRule, KeyDecl, PlaceKind, Value};
        use core_people::InvitationId;
        use core_people::acts::KIND_INVITEE_ACCEPTED_BY_ACCOUNT;
        use core_people::invitee::{
            InvitationTerms, InviteeAcceptedByAccount, InviterAdmission,
            PURPOSE_INVITER_ADMISSION_BY_ACCOUNT, secret_commitment,
        };
        use core_setting::{ACT_SET, SettingActPayload, SettingPlace, SlotWrite};

        let verb = Name::new("probe.secret");
        let key = owner_open_key(verb.as_str()).expect("valid owner_open key");
        let open_power = core_grant::judge::setting_key_power(&key).expect("setting key power");

        let core_decl = Declaration::new(Name::new("core"), Version::new(1, 0, 0));
        let mut probe_decl = Declaration::new(Name::new("probe"), Version::new(1, 0, 0));
        probe_decl.keys.push(
            KeyDecl::new(
                key.clone(),
                Value::Bool(false),
                Value::Bool(false),
                CompareRule::FalseIsStricter,
            )
            .at(&[PlaceKind::Vault])
            .risky(),
        );
        let t = Arc::new(put_together(&core_decl, &[probe_decl]).expect("tables"));
        let mut m = TestMachine::new(&t, false);
        let mut a = start_a(&m);
        let outcomes = m.take_all(&a.acts);
        assert!(
            outcomes.iter().all(|o| *o == FoldOutcome::Counted),
            "rooting counts: {outcomes:?}"
        );

        let home = m.folded.machine.first_machine().expect("first machine");
        let sign_in_give = a.s.next(
            &m,
            &a.owner,
            a.vault,
            grant_kinds::GIVE,
            give_payload(Holder::machine(home.0), powers::SIGN_PEOPLE_IN),
        );
        assert_eq!(m.take(&sign_in_give), FoldOutcome::Counted);

        let bob = PersonId::of(&[b"bob-account"]);
        let invitation = InvitationId::of(&[b"inv-bob-account"]);
        let secret = [7u8; 32];
        let terms = InvitationTerms {
            vault: Some(a.vault),
            invitation,
            person: bob,
            kind: PersonKind::Human,
            inviter: first_person(),
            machine: home.0,
            ends_at: Moment(10_000),
            secret: secret_commitment(&invitation, &secret),
            invitee_key: None,
        };
        let admission_sig =
            a.s.ks
                .sign(
                    &a.owner,
                    PURPOSE_INVITER_ADMISSION_BY_ACCOUNT,
                    &terms.message(),
                )
                .expect("owner signs admission");
        let accepted = InviteeAcceptedByAccount {
            admission: InviterAdmission {
                terms,
                key: a.owner_pub,
                signature: admission_sig,
            },
            secret,
            subject: id("bob-account-subject"),
        };
        let sign_with_actor = |s: &mut Signers,
                               m: &TestMachine,
                               signer_key: &KeyHandle,
                               kind: Name,
                               payload: Vec<u8>,
                               actor: Option<Id>| {
            let signer = s.ks.public(signer_key).expect("signer public key");
            let seq = s.seq.entry(signer).or_insert(0);
            *seq += 1;
            let mut parents = log::heads(&m.view());
            parents.sort();
            let body = ActBody {
                vault: Some(a.vault),
                kind,
                payload,
                signer,
                seq: *seq,
                parents,
                at: Moment(10 + *seq),
                actor,
            };
            SignedAct::sign(body, &s.ks, signer_key).expect("signs")
        };

        let accept_act = sign_with_actor(
            &mut a.s,
            &m,
            &a.machine,
            KIND_INVITEE_ACCEPTED_BY_ACCOUNT,
            bytes(&accepted),
            Some(bob.0),
        );
        assert_eq!(m.take(&accept_act), FoldOutcome::Counted);
        assert!(m.folded.people.is_in(&bob));
        assert_eq!(
            m.folded
                .people
                .account_of(&bob)
                .expect("bob account")
                .machine,
            home.0
        );

        let (bob_key, bob_pub) = a.s.key();
        let bob_poss =
            a.s.ks
                .sign(
                    &bob_key,
                    PURPOSE_KEY_POSSESSION,
                    &possession_message(Some(a.vault), bob, bob_pub, KeyClass::Device),
                )
                .expect("bob possession");
        let enrol_bob = a.s.next(
            &m,
            &a.owner,
            a.vault,
            KIND_KEY_ENROLLED,
            bytes(&KeyEnrolment {
                person: bob,
                key: bob_pub,
                class: KeyClass::Device,
                possession: Some(bob_poss),
            }),
        );
        assert_eq!(m.take(&enrol_bob), FoldOutcome::Counted);

        // 1. Live Named Grant for bob: machine signing on behalf of bob must still be Closed.
        let give_named = a.s.next(
            &m,
            &a.owner,
            a.vault,
            grant_kinds::GIVE,
            give_payload(Holder::person(bob), open_power),
        );
        assert_eq!(m.take(&give_named), FoldOutcome::Counted);
        let named_grant = GrantId::of(&[&give_named.id().0.to_stored()]);

        let read1 = m.read();
        let cx1 = FoldContext::of(&read1);
        let machine_for_bob_named = sign_with_actor(
            &mut a.s,
            &m,
            &a.machine,
            Name::new("probe.act"),
            Vec::new(),
            Some(bob.0),
        );
        assert_eq!(
            signer_machine(&m.folded, &machine_for_bob_named),
            Some(home)
        );
        assert_eq!(
            signer_proves(&m.folded, &machine_for_bob_named).map(|p| p.person),
            Some(bob),
            "standing machine holding signs_people_in resolves bob"
        );
        assert_eq!(
            signer_owner_access(&m.folded, &cx1, &machine_for_bob_named, &verb),
            OwnerAccess::Closed,
            "machine-signed act on behalf of bob must be Closed even with live Named Grant"
        );

        let machine_no_actor = sign_with_actor(
            &mut a.s,
            &m,
            &a.machine,
            Name::new("probe.act"),
            Vec::new(),
            None,
        );
        assert_eq!(
            signer_owner_access(&m.folded, &cx1, &machine_no_actor, &verb),
            OwnerAccess::Closed,
            "machine-signed act without actor must be Closed"
        );

        let bob_with_actor = sign_with_actor(
            &mut a.s,
            &m,
            &bob_key,
            Name::new("probe.act"),
            Vec::new(),
            Some(bob.0),
        );
        assert_eq!(
            signer_owner_access(&m.folded, &cx1, &bob_with_actor, &verb),
            OwnerAccess::Closed,
            "any act carrying actor = Some(..) must be Closed"
        );

        let bob_direct_named = sign_with_actor(
            &mut a.s,
            &m,
            &bob_key,
            Name::new("probe.act"),
            Vec::new(),
            None,
        );
        assert_eq!(
            signer_owner_access(&m.folded, &cx1, &bob_direct_named, &verb),
            OwnerAccess::Named {
                grant: named_grant,
                giver: first_person(),
            },
            "direct person-signed act still opens via Named Grant"
        );

        // 2. Setting key true (both with Named Grant and after revoking Named Grant):
        //    machine signing on behalf of bob must remain Closed.
        let set_open = a.s.next(
            &m,
            &a.owner,
            a.vault,
            ACT_SET,
            SettingActPayload {
                writes: vec![SlotWrite::set(
                    key,
                    SettingPlace::Vault,
                    &Value::Bool(true),
                    Vec::new(),
                )],
            }
            .encode(),
        );
        assert_eq!(m.take(&set_open), FoldOutcome::Counted);

        let read2 = m.read();
        let cx2 = FoldContext::of(&read2);
        let machine_for_bob_both = sign_with_actor(
            &mut a.s,
            &m,
            &a.machine,
            Name::new("probe.act"),
            Vec::new(),
            Some(bob.0),
        );
        assert_eq!(
            signer_proves(&m.folded, &machine_for_bob_both).map(|p| p.person),
            Some(bob)
        );
        assert_eq!(
            signer_owner_access(&m.folded, &cx2, &machine_for_bob_both, &verb),
            OwnerAccess::Closed,
            "machine-signed act must be Closed when both Named Grant and SettingOpen are active"
        );

        let revoke = a.s.next(
            &m,
            &a.owner,
            a.vault,
            grant_kinds::TAKE_BACK,
            grant_payload(&TakeBack { grant: named_grant }),
        );
        assert_eq!(m.take(&revoke), FoldOutcome::Counted);

        let read3 = m.read();
        let cx3 = FoldContext::of(&read3);
        let machine_for_bob_setting = sign_with_actor(
            &mut a.s,
            &m,
            &a.machine,
            Name::new("probe.act"),
            Vec::new(),
            Some(bob.0),
        );
        assert_eq!(
            signer_proves(&m.folded, &machine_for_bob_setting).map(|p| p.person),
            Some(bob)
        );
        assert_eq!(
            signer_owner_access(&m.folded, &cx3, &machine_for_bob_setting, &verb),
            OwnerAccess::Closed,
            "machine-signed act must be Closed even when owner_open Setting key is true"
        );

        let bob_direct_setting = sign_with_actor(
            &mut a.s,
            &m,
            &bob_key,
            Name::new("probe.act"),
            Vec::new(),
            None,
        );
        // SettingOpen is retired; legacy settled owner_open slots translate into LegacyVaultOpening via act_power_at.
        assert_eq!(
            signer_owner_access(&m.folded, &cx3, &bob_direct_setting, &verb),
            OwnerAccess::Closed,
            "SettingOpen is retired on signer_owner_access"
        );

        let owner_direct = sign_with_actor(
            &mut a.s,
            &m,
            &a.owner,
            Name::new("probe.act"),
            Vec::new(),
            None,
        );
        assert_eq!(
            signer_owner_access(&m.folded, &cx3, &owner_direct, &verb),
            OwnerAccess::Direct,
            "direct owner-signed act opens via Direct"
        );
    }

    mod governance {
        use super::*;
        use core_checkin::{GuardedEffect, keys::LAST_OWNER_LOCKOUT};
        use core_decls::setting::{CompareRule, KeyDecl, PlaceKind, SetBy, Value, ValueBound};
        use core_rows::scope::Axis;
        use core_setting::{
            ACT_SET, Electorate, GOVERNANCE_RECOVERY_DELAY_MS, GovernanceProof,
            GovernanceReviewPayload, Governors, RecoveryPolicy, SettingActPayload, SettingPlace,
            SlotId, SlotRead, SlotWrite,
        };

        const MODE: Name = Name::new("probe.choice");

        fn governed() -> Second {
            let mut vault = second();
            let mut core = Declaration::new(Name::new("core"), Version::new(1, 0, 0));
            core.keys.extend(core_checkin::setting_keys());
            core.keys
                .push(core_setting::governance_recovery_delay_key());
            let mut probe = Declaration::new(Name::new("probe"), Version::new(1, 0, 0));
            probe.keys.push(
                KeyDecl::new(
                    MODE,
                    Value::Int(1),
                    Value::Int(1),
                    CompareRule::NotComparable,
                )
                .at(&[PlaceKind::Vault, PlaceKind::Project, PlaceKind::Circle])
                .risky(),
            );
            vault.m.tables = Arc::new(put_together(&core, &[probe]).unwrap());
            vault
        }

        fn area(slot: &SlotId) -> Place {
            if let SettingPlace::Project(project) = slot.place {
                Place {
                    project: Axis::One(project),
                    ..vault_place()
                }
            } else {
                vault_place()
            }
        }

        fn at_vault(key: Name) -> SlotId {
            SlotId {
                key,
                place: SettingPlace::Vault,
            }
        }

        fn world() -> Name {
            GuardedEffect::WorldWideningByAgent.switch_key().unwrap()
        }

        impl Second {
            fn review(
                &self,
                slot: &SlotId,
                governors: Governors,
                bound: Option<ValueBound>,
                none: bool,
            ) -> Result<GovernanceReviewPayload, Refusal> {
                let next = Moment(11 + self.a.s.seq[&self.a.owner_pub]);
                self.m.folded.with_governance(
                    &self.m.view(),
                    &self.m.tables.keys,
                    &slot.key,
                    area(slot),
                    first_person(),
                    true,
                    next,
                    None,
                    |at| {
                        self.m.folded.setting.review_delegation(
                            at,
                            slot.clone(),
                            governors,
                            bound,
                            none,
                        )
                    },
                )
            }

            fn value(&self, slot: &SlotId) -> SlotRead {
                let keys = &self.m.tables.keys;
                let empty = SlotRead::Value(keys.require(&slot.key).unwrap().default.clone());
                self.m.folded.setting.read(slot, keys, &empty).unwrap().0
            }

            fn edit(
                &mut self,
                owner: bool,
                slot: &SlotId,
                value: Value,
                proof: Option<GovernanceProof>,
                refused: Option<Name>,
            ) -> Id {
                let write = SlotWrite::set(
                    slot.key.clone(),
                    slot.place,
                    &value,
                    self.m.folded.setting.heads(slot),
                );
                let payload = SettingActPayload {
                    writes: vec![write],
                };
                let bytes = match proof {
                    Some(p) => payload.encode_governed(area(slot), &p),
                    None => payload.encode(),
                };
                let key = if owner { &self.a.owner } else { &self.k2 };
                let act = self.a.s.next(&self.m, key, self.a.vault, ACT_SET, bytes);
                let outcome = self.m.take(&act);
                if let Some(word) = refused {
                    assert_eq!(outcome, FoldOutcome::Refused);
                    assert_eq!(
                        log::verdict(&self.m.view(), &act.id()),
                        Some(Verdict::CountsForNothing(word))
                    );
                } else {
                    assert_eq!(
                        outcome,
                        FoldOutcome::Counted,
                        "{:?}",
                        log::verdict(&self.m.view(), &act.id())
                    );
                }
                act.id().0
            }
        }

        #[test]
        fn p09_electorate_quorum_dedup_recovery_and_no_recovery_honesty() {
            use GovernanceProof::*;
            use core_setting::words::{
                BOUND_REFUSED, GOVERNANCE_QUORUM_UNMET as QUORUM,
                GOVERNANCE_RECOVERY_PENDING as WAIT,
            };
            let mut v = governed();
            let board = Governors::AtLeast {
                k: 2,
                electorate: Electorate::Named([first_person().0, v.p2.0].into()),
            };
            let slot = SlotId {
                key: MODE,
                place: SettingPlace::Project(id("a")),
            };
            let other = SlotId {
                key: MODE,
                place: SettingPlace::Project(id("b")),
            };
            let modes = ValueBound::OneOf(vec![Value::Int(1), Value::Int(2)]);
            let review = v.review(&slot, board.clone(), Some(modes), false).unwrap();
            let version = v.edit(
                true,
                &slot,
                Value::Int(1),
                Some(Delegate {
                    previous: None,
                    review,
                }),
                None,
            );
            let vote = Some(Vote { version });
            let one = v.edit(false, &slot, Value::Int(2), vote.clone(), None);
            let same = v.edit(false, &slot, Value::Int(2), vote.clone(), None);
            let different = v.edit(true, &slot, Value::Int(1), vote.clone(), None);
            let decide = |votes| Some(Decide { version, votes });
            for votes in [
                vec![one],
                vec![one, one],
                vec![one, same],
                vec![one, different],
            ] {
                v.edit(false, &slot, Value::Int(2), decide(votes), Some(QUORUM));
            }
            v.edit(
                false,
                &slot,
                Value::Int(3),
                vote.clone(),
                Some(BOUND_REFUSED),
            );
            v.edit(false, &other, Value::Int(2), vote.clone(), Some(QUORUM));
            assert_eq!(v.value(&slot), SlotRead::Value(Value::Int(1)));
            let two = v.edit(true, &slot, Value::Int(2), vote, None);
            v.edit(
                false,
                &other,
                Value::Int(2),
                decide(vec![one, two]),
                Some(QUORUM),
            );
            v.edit(false, &slot, Value::Int(2), decide(vec![one, two]), None);
            assert_eq!(v.value(&slot), SlotRead::Value(Value::Int(2)));
            v.edit(
                false,
                &slot,
                Value::Int(2),
                decide(vec![one, two]),
                Some(QUORUM),
            );
            v.edit(
                true,
                &slot,
                Value::Int(1),
                Some(Recover { version }),
                Some(WAIT),
            );

            v.edit(
                true,
                &at_vault(GOVERNANCE_RECOVERY_DELAY_MS),
                Value::Int(2),
                None,
                None,
            );
            let review = v
                .review(&other, board.clone(), Some(ValueBound::Any), false)
                .unwrap();
            let version = v.edit(
                true,
                &other,
                Value::Int(1),
                Some(Delegate {
                    previous: None,
                    review,
                }),
                None,
            );
            v.edit(
                true,
                &other,
                Value::Int(4),
                Some(Recover { version }),
                Some(WAIT),
            );
            let recovered = v.edit(true, &other, Value::Int(4), Some(Recover { version }), None);
            assert!(v.m.folded.setting.delegation(&other, None).is_none());
            let review = v
                .review(&other, board, Some(ValueBound::Any), true)
                .unwrap();
            assert_eq!(review.recovery, RecoveryPolicy::AcknowledgedNone);
            assert_eq!(review.recovery_deadline, None);
            let grant = Delegate {
                previous: Some(recovered),
                review,
            };
            let version = v.edit(true, &other, Value::Int(4), Some(grant), None);
            let one = v.edit(false, &other, Value::Int(7), Some(Vote { version }), None);
            let two = v.edit(true, &other, Value::Int(7), Some(Vote { version }), None);
            v.edit(
                false,
                &other,
                Value::Int(7),
                Some(Decide {
                    version,
                    votes: vec![one, two],
                }),
                None,
            );
            v.edit(
                true,
                &other,
                Value::Int(1),
                Some(Recover { version }),
                Some(WAIT),
            );
            v.edit(true, &other, Value::Int(1), None, Some(WAIT));
            assert_eq!(v.value(&other), SlotRead::Value(Value::Int(7)));
            assert_eq!(*opened(&v.m).setting, *v.m.folded.setting);
        }

        #[test]
        fn p09_last_owner_lockout_all_three_paths_and_replay_convergence() {
            use core_checkin::act::LockoutReview;
            use core_grant::{Change as Edit, ChangeSet, Limit, LimitKind};
            use core_setting::words::{BOUND_REFUSED, GOVERNANCE_QUORUM_UNMET};
            let lock = at_vault(LAST_OWNER_LOCKOUT);
            for kind in [
                grant_kinds::TAKE_BACK,
                KIND_PERSON_PUT_OUT,
                grant_kinds::LIMIT,
            ] {
                for (off, acknowledge) in [(false, false), (false, true), (true, false)] {
                    let mut v = governed();
                    if off {
                        v.edit(true, &lock, Value::Bool(false), None, None);
                    }
                    let Second { mut a, mut m, .. } = v;
                    let grant = GrantId::of(&[&a.acts[2].id().0.to_stored(), b"owner"]);
                    let mut payload = if kind == grant_kinds::TAKE_BACK {
                        bytes(&TakeBack { grant })
                    } else if kind == KIND_PERSON_PUT_OUT {
                        // Root standing is independent of the lockout switch.
                        let (_, to) = a.s.key();
                        let hand = a.s.next(
                            &m,
                            &a.owner,
                            a.vault,
                            core_vault::part::KIND_ROOT_HANDED_ON,
                            bytes(&core_vault::part::RootHandedOn { to }),
                        );
                        assert_eq!(m.take(&hand), FoldOutcome::Counted);
                        bytes(&PutOut {
                            person: first_person(),
                            how: PutOutHow::Leave,
                        })
                    } else {
                        bytes(&ChangeSet {
                            change_set_id: id("limit"),
                            authored_under: Some(grant),
                            change: Edit::Block(Limit {
                                subject: Holder::person(first_person()),
                                reach: Reach::Vault,
                                kind: LimitKind::Deny,
                                expires: Some(Moment(500)),
                            }),
                        })
                    };
                    if acknowledge {
                        payload.extend(bytes(&LockoutReview::for_action(kind.clone())));
                    }
                    let act = a.s.next(&m, &a.owner, a.vault, kind.clone(), payload);
                    let before = m.folded.clone();
                    let result = m.take(&act);
                    let allowed = off || acknowledge;
                    assert_eq!(
                        result == FoldOutcome::Counted,
                        allowed,
                        "{kind} {off} {acknowledge}: {:?}",
                        log::verdict(&m.view(), &act.id())
                    );
                    let after = opened(&m);
                    assert_eq!(
                        after.allows_zero_owners(),
                        allowed && kind != grant_kinds::LIMIT
                    );
                    assert_eq!(
                        core_grant::judge::available_owners(
                            &after.grant,
                            &after.people,
                            Moment(100)
                        )
                        .is_empty(),
                        allowed
                    );
                    if kind == grant_kinds::LIMIT {
                        assert_eq!(
                            core_grant::judge::available_owners(
                                &after.grant,
                                &after.people,
                                Moment(500)
                            ),
                            [first_person()]
                        );
                    } else if allowed {
                        check_ways_remain(&before, &after).unwrap();
                        assert_eq!(
                            core_people::start::check_commit(
                                &after.people,
                                &after.rooting(),
                                after.owners()
                            )
                            .unwrap_err()
                            .word,
                            core_people::words::NO_OWNER_IN
                        );
                    }
                }
            }

            // The same two withdrawals arrive in both orders. The second branch has
            // not seen the first withdrawal; only the switch at their shared parents counts.
            for off in [false, true] {
                let mut v = governed();
                if off {
                    let id = v.edit(true, &lock, Value::Bool(false), None, None);
                    v.acts.push(log::act(&v.m.view(), &ActId(id)).unwrap());
                }
                let Second {
                    mut a,
                    mut m,
                    p2,
                    k2,
                    mut acts,
                    ..
                } = v;
                let root = GrantId::of(&[&a.acts[2].id().0.to_stored(), b"owner"]);
                let role = Give {
                    holder: Holder::person(p2),
                    role: Some(core_grant::roles::OWNER),
                    powers: BTreeSet::new(),
                    reach: Reach::Vault,
                    kind: GrantKind::Ordinary,
                    line_maxima: BTreeMap::new(),
                    widens: None,
                };
                let give =
                    a.s.next(&m, &a.owner, a.vault, grant_kinds::GIVE, bytes(&role));
                assert_eq!(m.take(&give), FoldOutcome::Counted);
                let (key, more) = an_owner_key_from_their_kit(&mut a, &mut m, p2, &k2);
                acts.push(give.clone());
                acts.extend(more);
                let next = GrantId::of(&[&give.id().0.to_stored()]);
                let first = a.s.next(
                    &m,
                    &a.owner,
                    a.vault,
                    grant_kinds::TAKE_BACK,
                    bytes(&TakeBack { grant: next }),
                );
                let second = a.s.next(
                    &m,
                    &key,
                    a.vault,
                    grant_kinds::TAKE_BACK,
                    bytes(&TakeBack { grant: root }),
                );
                let merged = every_arrival_order_on(&m.tables, &acts, &[first, second]);
                assert_eq!(merged.folded.owners().is_empty(), off);
                assert_eq!(merged.folded.allows_zero_owners(), off);
            }

            // A concurrent switch-off does not authorize an end whose parents held the guard on.
            let Second {
                mut a,
                mut m,
                p2,
                k2,
                mut acts,
                ..
            } = governed();
            let naming = core_grant::setting_key_power(&lock.key).unwrap();
            let give = a.s.next(
                &m,
                &a.owner,
                a.vault,
                grant_kinds::GIVE,
                give_payload(Holder::person(p2), naming),
            );
            assert_eq!(m.take(&give), FoldOutcome::Counted);
            acts.push(give);
            let grant = GrantId::of(&[&a.acts[2].id().0.to_stored(), b"owner"]);
            let remove = a.s.next(
                &m,
                &a.owner,
                a.vault,
                grant_kinds::TAKE_BACK,
                bytes(&TakeBack { grant }),
            );
            let disable = SettingActPayload {
                writes: vec![SlotWrite::set(
                    lock.key.clone(),
                    lock.place,
                    &Value::Bool(false),
                    vec![],
                )],
            };
            let switch = a.s.next(&m, &k2, a.vault, ACT_SET, disable.encode());
            let merged = every_arrival_order_on(&m.tables, &acts, &[switch, remove]);
            assert!(!merged.folded.lockout_guard(&merged.tables.keys, false));
            assert_eq!(merged.folded.owners(), &[first_person()]);

            let mut v = governed();
            for slot in [&lock, &at_vault(world())] {
                v.edit(false, slot, Value::Bool(false), None, None);
                assert_eq!(v.value(slot), SlotRead::Value(Value::Bool(true)));
            }
            let review = v
                .review(
                    &lock,
                    Governors::Steward(v.p2.0),
                    Some(ValueBound::OneOf(vec![Value::Bool(false)])),
                    false,
                )
                .unwrap();
            let grant = GovernanceProof::Delegate {
                previous: None,
                review,
            };
            let version = v.edit(true, &lock, Value::Bool(true), Some(grant), None);
            let proof = Some(GovernanceProof::Decide {
                version,
                votes: vec![],
            });
            v.edit(false, &lock, Value::Bool(false), None, Some(BOUND_REFUSED));
            v.edit(
                false,
                &at_vault(world()),
                Value::Bool(false),
                proof.clone(),
                Some(GOVERNANCE_QUORUM_UNMET),
            );
            v.edit(
                false,
                &lock,
                Value::Bool(true),
                proof.clone(),
                Some(BOUND_REFUSED),
            );
            v.edit(false, &lock, Value::Bool(false), proof, None);
            assert!(!v.m.folded.lockout_guard(&v.m.tables.keys, false));
            let mark = core_setting::MarkMove {
                key: LAST_OWNER_LOCKOUT,
                to: SetBy::Normal,
            };
            let act = v.a.s.next(
                &v.m,
                &v.k2,
                v.a.vault,
                core_setting::ACT_MOVE_MARK,
                mark.encode(),
            );
            assert_eq!(v.m.take(&act), FoldOutcome::Refused);
            assert_eq!(
                log::verdict(&v.m.view(), &act.id()),
                Some(Verdict::CountsForNothing(
                    core_setting::words::MARK_MOVE_NEEDS_OWNER
                ))
            );
        }

        #[test]
        fn p09_policy_seed_authorized_override_and_unauthorized_attempt_evidence() {
            use core_setting::words::{BOUND_REFUSED, GOVERNANCE_QUORUM_UNMET, RISKY_NEEDS_OWNER};
            let mut v = governed();
            let slot = SlotId {
                key: MODE,
                place: SettingPlace::Project(id("policy")),
            };
            assert!(v.m.folded.setting.delegation(&slot, None).is_none());
            let steward = Governors::Steward(v.p2.0);
            let review = v
                .review(&slot, steward.clone(), Some(ValueBound::Any), false)
                .unwrap();
            assert_eq!(review.scope, slot);
            assert_eq!(
                review.recovery,
                RecoveryPolicy::OwnerAfterDelay(604_800_000)
            );
            assert_eq!(review.bound, ValueBound::Any);
            assert!(review.loss_of_access.contains("suspended"));
            for bound in [
                None,
                Some(ValueBound::Meet),
                Some(ValueBound::NoWiderThan(Value::Int(1))),
                Some(ValueBound::OneOf(vec![Value::Int(2), Value::Int(1)])),
            ] {
                assert_eq!(
                    v.review(&slot, steward.clone(), bound, false)
                        .unwrap_err()
                        .word,
                    BOUND_REFUSED
                );
            }
            let delegate = |review| {
                Some(GovernanceProof::Delegate {
                    previous: None,
                    review,
                })
            };
            v.edit(
                false,
                &slot,
                Value::Int(1),
                delegate(review.clone()),
                Some(RISKY_NEEDS_OWNER),
            );
            let mut tampered = v
                .review(&slot, steward.clone(), Some(ValueBound::Any), true)
                .unwrap();
            tampered.loss_of_access.clear();
            v.edit(
                true,
                &slot,
                Value::Int(1),
                delegate(tampered),
                Some(GOVERNANCE_QUORUM_UNMET),
            );
            assert!(v.m.folded.setting.delegation(&slot, None).is_none());
            for (key, default, changed) in [
                (
                    GOVERNANCE_RECOVERY_DELAY_MS,
                    Value::Int(604_800_000),
                    Value::Int(300),
                ),
                (LAST_OWNER_LOCKOUT, Value::Bool(true), Value::Bool(false)),
                (world(), Value::Bool(true), Value::Bool(false)),
                (
                    core_checkin::keys::MULTI_OWNER_ERASE_VETO_MS,
                    Value::Int(604_800_000),
                    Value::Int(400),
                ),
            ] {
                let key = at_vault(key);
                assert_eq!(v.value(&key), SlotRead::Value(default.clone()));
                v.edit(false, &key, changed.clone(), None, None);
                assert_eq!(v.value(&key), SlotRead::Value(default));
                v.edit(true, &key, changed.clone(), None, None);
                assert_eq!(v.value(&key), SlotRead::Value(changed));
            }
            let review = v
                .review(
                    &slot,
                    steward,
                    Some(ValueBound::OneOf(vec![Value::Int(2)])),
                    false,
                )
                .unwrap();
            let version = v.edit(true, &slot, Value::Int(1), delegate(review.clone()), None);
            assert_eq!(
                review.recovery_deadline,
                Some(310 + v.a.s.seq[&v.a.owner_pub])
            );
            assert_eq!(
                v.m.folded.setting.delegation(&slot, None),
                Some((version, &review))
            );
            let proof = Some(GovernanceProof::Decide {
                version,
                votes: vec![],
            });
            v.edit(
                false,
                &slot,
                Value::Int(3),
                proof.clone(),
                Some(BOUND_REFUSED),
            );
            v.edit(false, &slot, Value::Int(2), proof, None);
            assert_eq!(v.value(&slot), SlotRead::Value(Value::Int(2)));
            let circle = core_grant::ChangeSet {
                authored_under: None,
                change_set_id: id("circular"),
                change: core_grant::Change::Bind(core_grant::Membership {
                    subject: Holder::person(v.p2),
                    circle: core_grant::circles::starter(core_grant::circles::OWNERS),
                    pin: None,
                    expires: None,
                    timed_release: false,
                }),
            };
            let act =
                v.a.s
                    .next(&v.m, &v.a.owner, v.a.vault, circle.kind(), bytes(&circle));
            assert_eq!(v.m.take(&act), FoldOutcome::Refused);
            assert_eq!(
                log::verdict(&v.m.view(), &act.id()),
                Some(Verdict::CountsForNothing(
                    core_grant::words::CIRCULAR_OWNERS_ELECTORATE
                ))
            );
        }
    }

    #[test]
    fn p08_limit_leave_block_atomic_move_issuer_loss_owner_basis_and_restrictions_only() {
        use core_grant::{
            BindingId, BindingState, Change as Edit, ChangeSet, EndMembership, GiveV2, GrantTarget,
            Impact, Limit, LimitKind, Membership, Regime, circles::starter,
        };
        let Second {
            mut m,
            mut a,
            p2,
            k2,
            ..
        } = second();
        let owner = first_person();
        let owners = m.folded.grant.owner_selector(&m.folded.people);
        assert!(owners[&owner].contains(&a.owner_pub));
        assert!(!owners.contains_key(&p2));
        let root = GrantId::of(&[&a.acts[2].id().0.to_stored(), b"owner"]);
        let subject = Holder::person(p2);
        let now = Moment(100);
        let circle = starter("guests");
        let pins = |m: &TestMachine| m.folded.effective_grants(subject, circle, now).pins;
        let before = pins(&m);
        let member = |slot| Membership {
            subject,
            circle: starter(slot),
            pin: None,
            expires: None,
            timed_release: false,
        };
        let set = |change, authored_under| ChangeSet {
            change_set_id: id("membership change"),
            authored_under,
            change,
        };
        let submit =
            |m: &mut TestMachine, a: &mut StartA, edit: ChangeSet, as_owner: bool, expected| {
                let key = if as_owner { &a.owner } else { &k2 };
                let act = a.s.next(m, key, a.vault, edit.kind(), bytes(&edit));
                assert_eq!(m.take(&act), expected, "{:?}", edit.change);
                act.id().0
            };
        let write = |m: &mut TestMachine, a: &mut StartA, edit| {
            submit(m, a, set(edit, Some(root)), true, FoldOutcome::Counted)
        };
        let add = write(&mut m, &mut a, Edit::Bind(member("guests")));
        let guests = BindingId::of(&[&add.to_stored()]);
        let joined = pins(&m);
        assert_ne!(joined.membership, before.membership);
        assert_eq!(joined.limits, before.limits);
        let expand = GiveV2 {
            target: GrantTarget::Conditional(circle),
            powers: [powers::ARCHIVE].into(),
            reach: Reach::Vault,
            regime: Regime::Bound {
                sponsor_basis: root,
            },
            authored_under: root,
            parents: [add].into(),
            change_set_id: id("expansion"),
            kind: core_grant::GrantKind::Ordinary,
        };
        let act =
            a.s.next(&m, &a.owner, a.vault, grant_kinds::GIVE_V2, bytes(&expand));
        assert_eq!(m.take(&act), FoldOutcome::Counted);
        assert_ne!(pins(&m).clause_heads, joined.clause_heads);
        let allowed = |m: &TestMachine, power: Name, at| {
            core_grant::judge_with(
                &subject,
                &power,
                &Reach::Vault,
                &m.folded.grant,
                m.folded.role_table(),
                &m.folded.people,
                &Default::default(),
                Moment(at),
            )
            .is_yes()
        };
        assert!(allowed(&m, powers::ARCHIVE, 100));
        let end = |binding| EndMembership {
            binding,
            keep: BTreeSet::new(),
        };
        let mv = set(
            Edit::Move {
                from: end(guests),
                to: member("collaborators"),
            },
            Some(root),
        );
        let preview = m
            .folded
            .grant
            .preview(
                mv.clone(),
                owner,
                now,
                &m.folded.people,
                m.folded.role_table(),
                &Default::default(),
            )
            .unwrap();
        assert_eq!(preview.change_set_id, mv.change_set_id);
        assert!(matches!(
            &preview.impacts[..],
            [
                Impact::Positive { added: false, .. },
                Impact::Positive { added: true, .. }
            ]
        ));
        assert!(!allowed(&m, powers::WORK, 100));
        let moved = submit(&mut m, &mut a, mv, true, FoldOutcome::Counted);
        assert!(!allowed(&m, powers::ARCHIVE, 100));
        assert!(allowed(&m, powers::WORK, 100));
        let leave = Edit::Leave(end(BindingId::of(&[&moved.to_stored()])));
        submit(
            &mut m,
            &mut a,
            set(leave, None),
            false,
            FoldOutcome::Counted,
        );
        assert!(!allowed(&m, powers::WORK, 100));
        assert!(allowed(&m, powers::READ, 100), "independent grant survived");

        let grant = a.s.next(
            &m,
            &a.owner,
            a.vault,
            grant_kinds::GIVE,
            give_payload(subject, powers::TAKE_BACK),
        );
        assert_eq!(m.take(&grant), FoldOutcome::Counted);
        assert_ne!(pins(&m).subject, before.subject);
        let admin = GrantId::of(&[&grant.id().0.to_stored()]);
        let block = |subject, expires| {
            Edit::Block(Limit {
                subject,
                reach: Reach::Vault,
                kind: LimitKind::Deny,
                expires,
            })
        };
        let lockout = block(Holder::person(owner), None);
        submit(
            &mut m,
            &mut a,
            set(lockout.clone(), Some(admin)),
            false,
            FoldOutcome::Refused,
        );
        let refused = submit(
            &mut m,
            &mut a,
            set(lockout, Some(root)),
            true,
            FoldOutcome::Refused,
        );
        assert_eq!(
            log::verdict(&m.view(), &ActId(refused)),
            Some(Verdict::CountsForNothing(core_grant::words::LAST_OWNER))
        );
        let limit = submit(
            &mut m,
            &mut a,
            set(block(subject, None), Some(admin)),
            false,
            FoldOutcome::Counted,
        );
        assert_ne!(pins(&m).limits, before.limits);
        let take = a.s.next(
            &m,
            &a.owner,
            a.vault,
            grant_kinds::TAKE_BACK,
            bytes(&TakeBack { grant: admin }),
        );
        assert_eq!(m.take(&take), FoldOutcome::Counted);
        assert!(!allowed(&m, powers::READ, 100));
        write(&mut m, &mut a, Edit::ReleaseLimit(limit));
        assert!(allowed(&m, powers::READ, 100));
        write(&mut m, &mut a, block(subject, Some(Moment(200))));
        assert!(!allowed(&m, powers::READ, 100));
        assert!(allowed(&m, powers::READ, 200));

        let mut c = m
            .folded
            .grant
            .circles()
            .find(|c| c.id == circle)
            .unwrap()
            .clone();
        c.restrictions.insert(powers::READ);
        write(&mut m, &mut a, Edit::Circle(c));
        let add = write(&mut m, &mut a, Edit::Bind(member("guests")));
        let binding = BindingId::of(&[&add.to_stored()]);
        assert!(allowed(&m, powers::ARCHIVE, 200));
        submit(
            &mut m,
            &mut a,
            set(Edit::Leave(end(binding)), None),
            false,
            FoldOutcome::Counted,
        );
        assert_eq!(
            m.folded.grant.binding_state(binding, now),
            Some(BindingState::RestrictionsOnly)
        );
        assert!(!allowed(&m, powers::READ, 200));
        assert!(!allowed(&m, powers::ARCHIVE, 200));
        write(&mut m, &mut a, Edit::ReleaseRestrictions(binding));
        assert!(allowed(&m, powers::READ, 200));
        let mut timed = member("guests");
        timed.expires = Some(Moment(250));
        timed.timed_release = true;
        write(&mut m, &mut a, Edit::Bind(timed));
        assert!(!allowed(&m, powers::READ, 249));
        assert!(allowed(&m, powers::READ, 250));
    }

    #[test]
    fn p07_legacy_seven_tags_and_fingerprints_roundtrip_without_circle_collision() {
        use crate::judge::setting_proposal::{check_circle, setting_context};
        use crate::opening::OnceTarget;
        use SettingPlace::*;
        use core_decls::setting::{CompareRule, KeyDecl, PlaceKind, Value};
        use core_setting::{CircleRecord, SettingActPayload, SettingPlace, SlotWrite};
        let key = Name::new("probe.ceiling");
        let (x, y) = (id("same slot id"), id("person"));
        let mut digests = BTreeSet::new();
        let mut rows = BTreeSet::new();
        let places = [
            Vault,
            Project(x),
            Person(x),
            Machine(x),
            Item(x),
            Row(x),
            PersonAtRow { row: x, person: y },
            Circle(x),
        ];
        for (tag, slot) in places.into_iter().enumerate() {
            let tag = [tag as u8];
            let ids = match slot {
                Vault => vec![],
                PersonAtRow { .. } => vec![x.to_stored(), y.to_stored()],
                _ => vec![x.to_stored()],
            };
            let mut bytes = tag.to_vec();
            let mut row_bytes = key.as_str().as_bytes().to_vec();
            row_bytes.push(0);
            row_bytes.extend(tag);
            for stored in &ids {
                bytes.push(stored.len() as u8);
                bytes.extend(stored);
                row_bytes.extend(stored);
            }
            assert_eq!(postcard::from_bytes::<SettingPlace>(&bytes), Ok(slot));
            assert_eq!(postcard::from_bytes::<PlaceKind>(&tag), Ok(slot.kind()));
            let row = core_setting::value_row_key(&key, &slot);
            assert_eq!(row.key, row_bytes);
            assert_eq!(core_setting::slot_of_row_key(&row).unwrap().place, slot);
            assert!(rows.insert(row));
            let key_bytes = key.as_str().as_bytes();
            let mut parts: Vec<&[u8]> = vec![b"setting.clear.v1", key_bytes, &tag];
            parts.extend(ids.iter().map(|i| i.as_slice()));
            let clear = OnceTarget::SettingClear {
                key: key.clone(),
                place: slot,
            };
            assert_eq!(
                clear.digest(),
                Id::of(core_checkin::PURPOSE_ONCE_TARGET, &parts)
            );
            assert!(digests.insert(clear.digest()));
            let value = core_setting::encode_value(&Value::Int(6));
            parts[0] = b"setting.set.v1";
            parts.push(&value);
            let set = OnceTarget::SettingSet {
                key: key.clone(),
                place: slot,
                value: value.clone(),
            };
            assert_eq!(
                set.digest(),
                Id::of(core_checkin::PURPOSE_ONCE_TARGET, &parts)
            );
            assert!(digests.insert(set.digest()));
        }

        let core = Declaration::new(Name::new("core"), Version::new(1, 0, 0));
        let mut probe = Declaration::new(Name::new("probe"), Version::new(1, 0, 0));
        probe.keys.push(
            KeyDecl::new(
                key.clone(),
                Value::Int(10),
                Value::Int(0),
                CompareRule::SmallerIsStricter,
            )
            .at(&[PlaceKind::Vault, PlaceKind::Circle]),
        );
        let t = Arc::new(put_together(&core, &[probe]).unwrap());
        let mut m = TestMachine::new(&t, false);
        let mut a = start_a(&m);
        m.take_all(&a.acts);
        let maker = core_scope::Actor {
            who: first_person().0,
            kind: core_scope::ActorKind::Human,
        };
        let made = core_scope::room::RoomRoster::make_at(
            place(),
            core_scope::roles::RoomRoles::shipped(),
            &maker,
            Moment(50),
        )
        .unwrap();
        let (kind, bytes) = made.as_act();
        let making = a.s.next(&m, &a.owner, a.vault, kind, bytes);
        assert_eq!(m.take(&making), FoldOutcome::Counted);
        let record = CircleRecord::of(a.vault.0, &made.roster, None);
        let valid = record.place();
        let other_vault = CircleRecord {
            vault: id("elsewhere"),
            ..record
        };
        let private = CircleRecord {
            personal: Some(y),
            ..record
        };
        let other_project = Place {
            project: core_rows::scope::Axis::One(x),
            ..place()
        };
        let mut refused = Vec::new();
        for (area, slot, ok) in [
            (place(), valid, true),
            (other_project, valid, false),
            (Place::whole_world(y), valid, false),
            (place(), Circle(x), false),
            (place(), other_vault.place(), false),
            (place(), private.place(), false),
        ] {
            let cx = setting_context(&m.folded, area, Some(maker.who));
            let proposal = check_circle(&cx, &t.keys, &key, &slot);
            assert_eq!(proposal.is_ok(), ok);
            let act_at = core_setting::ActAt {
                place: &area,
                actor: maker.who,
                for_whom: maker.who,
                machine: x,
                row: None,
            };
            assert_eq!(cx.slot_fits(&act_at, &slot), ok);
            let value = Value::Int(6);
            let classified = cx.classify_change(
                &m.view(),
                &t.keys,
                &core_setting::Actor::Person(maker.who),
                &core_setting::Kin::default(),
                &key,
                slot,
                Some(&value),
            );
            assert_eq!(classified.is_ok(), ok);
            let write = SlotWrite::set(key.clone(), slot, &value, vec![]);
            let bytes = SettingActPayload {
                writes: vec![write],
            }
            .encode_at(&cx);
            let edit =
                a.s.next(&m, &a.owner, a.vault, core_setting::ACT_SET, bytes);
            let outcome = m.take(&edit);
            if ok {
                assert_eq!(outcome, FoldOutcome::Counted);
            } else {
                assert_eq!(outcome, FoldOutcome::Refused);
                refused.push(edit.id());
            }
        }
        let archived = made
            .roster
            .set_status_by(
                &maker,
                core_scope::VaultStanding::Owner,
                core_scope::log::RoomStatus::Archived,
            )
            .unwrap()
            .unwrap();
        let (kind, bytes) = archived.as_act();
        let archive = a.s.next(&m, &a.owner, a.vault, kind, bytes);
        assert_eq!(m.take(&archive), FoldOutcome::Counted);
        let cx = setting_context(&m.folded, place(), Some(maker.who));
        assert!(check_circle(&cx, &t.keys, &key, &valid).is_err());
        let write = SlotWrite::clear(key.clone(), valid, vec![]);
        let bytes = SettingActPayload {
            writes: vec![write],
        }
        .encode_at(&cx);
        let edit =
            a.s.next(&m, &a.owner, a.vault, core_setting::ACT_BATCH, bytes);
        assert_eq!(m.take(&edit), FoldOutcome::Refused);
        refused.push(edit.id());
        let replay = refold(&m.read(), 0).unwrap();
        assert_eq!(*replay.next.setting, *m.folded.setting);
        m.apply(vec![replay], vec![]);
        for id in refused {
            let word = core_setting::words::PLACE_NOT_ADMITTED;
            assert_eq!(
                log::verdict(&m.view(), &id),
                Some(Verdict::CountsForNothing(word))
            );
        }
    }

    #[test]
    fn setting_project_grant_reach_and_multi_write_rules() {
        use core_decls::grant::EndChoice;
        use core_decls::setting::{CompareRule, KeyDecl, PlaceKind, SetBy, SlotStanding, Value};
        use core_rows::scope::Axis;
        use core_setting::{
            ACT_BATCH, ACT_MOVE_MARK, ACT_SET, MarkMove, SettingActPayload, SettingPlace, SlotId,
            SlotWrite,
        };

        let normal_key = Name::new("probe.choice");
        let risky_key = Name::new("probe.guard");
        let core_decl = Declaration::new(Name::new("core"), Version::new(1, 0, 0));
        let mut probe_decl = Declaration::new(Name::new("probe"), Version::new(1, 0, 0));
        probe_decl.keys.push(
            KeyDecl::new(
                normal_key.clone(),
                Value::Text("default".into()),
                Value::Text("default".into()),
                CompareRule::NotComparable,
            )
            .at(&[
                PlaceKind::Vault,
                PlaceKind::Project,
                PlaceKind::Person,
                PlaceKind::Machine,
            ]),
        );
        probe_decl.keys.push(
            KeyDecl::new(
                risky_key.clone(),
                Value::Bool(true),
                Value::Bool(true),
                CompareRule::TrueIsStricter,
            )
            .at(&[PlaceKind::Vault, PlaceKind::Project])
            .risky(),
        );
        let t = Arc::new(put_together(&core_decl, &[probe_decl]).expect("tables"));
        let mut m = TestMachine::new(&t, false);
        let mut a = start_a(&m);
        assert!(
            m.take_all(&a.acts)
                .iter()
                .all(|o| *o == FoldOutcome::Counted)
        );

        let proj_a = id("project-a");
        let proj_b = id("project-b");
        let place_a = Place {
            project: Axis::One(proj_a),
            ..vault_place()
        };
        let facet_place_a = Place {
            facet: Axis::One(id("facet-only")),
            project: Axis::One(proj_a),
            ..vault_place()
        };

        let admit_and_enrol =
            |m: &mut TestMachine, a: &mut StartA, tag: &[u8], kind: PersonKind| {
                let person = PersonId::of(&[tag]);
                let admit = a.s.next(
                    m,
                    &a.owner,
                    a.vault,
                    KIND_PERSON_ADMITTED,
                    bytes(&Admitted {
                        person,
                        kind,
                        invitation: None,
                        rooting: false,
                        first: false,
                    }),
                );
                assert_eq!(m.take(&admit), FoldOutcome::Counted);
                let (key, _pub, body) = enrolment(a, person);
                let enrol = a.s.next(m, &a.owner, a.vault, KIND_KEY_ENROLLED, body);
                assert_eq!(m.take(&enrol), FoldOutcome::Counted);
                (person, key)
            };

        let (bob, bob_key) = admit_and_enrol(&mut m, &mut a, b"bob-proj-a", PersonKind::Human);
        let (carol, carol_key) =
            admit_and_enrol(&mut m, &mut a, b"carol-proposal", PersonKind::Agent);
        let (dave, dave_key) = admit_and_enrol(&mut m, &mut a, b"dave-facet", PersonKind::Human);

        let give_bob = Give {
            holder: Holder::person(bob),
            role: None,
            powers: [ACT_SET].into(),
            reach: Reach::At(place_a),
            kind: GrantKind::Ordinary,
            line_maxima: BTreeMap::new(),
            widens: None,
        };
        assert_eq!(
            m.take(&a.s.next(
                &m,
                &a.owner,
                a.vault,
                grant_kinds::GIVE,
                grant_payload(&give_bob)
            )),
            FoldOutcome::Counted
        );

        let give_carol = Give {
            holder: Holder::person(carol),
            role: None,
            powers: [ACT_SET].into(),
            reach: Reach::At(place_a),
            kind: GrantKind::Proposal {
                end: EndChoice::Never,
            },
            line_maxima: BTreeMap::new(),
            widens: None,
        };
        assert_eq!(
            m.take(&a.s.next(
                &m,
                &a.owner,
                a.vault,
                grant_kinds::GIVE,
                grant_payload(&give_carol)
            )),
            FoldOutcome::Counted
        );

        let give_dave = Give {
            holder: Holder::person(dave),
            role: None,
            powers: [ACT_SET].into(),
            reach: Reach::At(facet_place_a),
            kind: GrantKind::Ordinary,
            line_maxima: BTreeMap::new(),
            widens: None,
        };
        assert_eq!(
            m.take(&a.s.next(
                &m,
                &a.owner,
                a.vault,
                grant_kinds::GIVE,
                grant_payload(&give_dave)
            )),
            FoldOutcome::Counted
        );

        let check_live = |m: &TestMachine,
                          a: &StartA,
                          who: PersonId,
                          key: &KeyHandle,
                          kind: Name,
                          writes: Vec<SlotWrite>| {
            let payload = SettingActPayload { writes };
            let signer = a.s.ks.public(key).expect("signer pub");
            let mut parents = log::heads(&m.view());
            parents.sort();
            let act = SignedAct::sign(
                ActBody {
                    vault: Some(a.vault),
                    kind,
                    payload: payload.encode(),
                    signer,
                    seq: 1,
                    parents,
                    at: Moment(20),
                    actor: None,
                },
                &a.s.ks,
                key,
            )
            .expect("sign");
            let read = m.read();
            let cx = FoldContext::of(&read);
            let ancestors = ancestors_of_act(&m.folded.values.ancestry, &act);
            let at = act_at(&m.folded, act.id(), &act);
            crate::setting_authority::SettingAuthority::for_act(
                &m.folded,
                &read.snapshot,
                &act,
                &at,
            )
            .writes_grant_live(
                Holder::person(who),
                &act.body.kind,
                payload.writes.iter().map(|w| (&w.key, &w.place)),
                |key| {
                    m.folded
                        .setting
                        .mark_among(key, &ancestors)
                        .or_else(|| cx.tables.keys.get(key).map(|d| d.set_by))
                },
                None,
                false,
            )
        };

        let w_proj_a = SlotWrite::set(
            normal_key.clone(),
            SettingPlace::Project(proj_a),
            &Value::Text("alpha".into()),
            Vec::new(),
        );
        let w_proj_a_clear = SlotWrite::clear(
            normal_key.clone(),
            SettingPlace::Project(proj_a),
            Vec::new(),
        );
        let w_proj_b = SlotWrite::set(
            normal_key.clone(),
            SettingPlace::Project(proj_b),
            &Value::Text("beta".into()),
            Vec::new(),
        );
        let w_vault = SlotWrite::set(
            normal_key.clone(),
            SettingPlace::Vault,
            &Value::Text("vault".into()),
            Vec::new(),
        );
        let w_risky_a = SlotWrite::set(
            risky_key.clone(),
            SettingPlace::Project(proj_a),
            &Value::Bool(false),
            Vec::new(),
        );

        // Single normal write (set and clear) at Project A counts for Bob.
        assert!(check_live(
            &m,
            &a,
            bob,
            &bob_key,
            ACT_SET,
            vec![w_proj_a.clone()]
        ));
        assert!(check_live(
            &m,
            &a,
            bob,
            &bob_key,
            ACT_SET,
            vec![w_proj_a_clear]
        ));

        // Proposal Grant at Project A and facet-narrowed Grant at Project A never count.
        assert!(!check_live(
            &m,
            &a,
            carol,
            &carol_key,
            ACT_SET,
            vec![w_proj_a.clone()]
        ));
        assert!(!check_live(
            &m,
            &a,
            dave,
            &dave_key,
            ACT_SET,
            vec![w_proj_a.clone()]
        ));

        // Every non-Project A place and every Risky key require Reach::Vault -> false for Bob.
        for place in [
            SettingPlace::Project(proj_b),
            SettingPlace::Vault,
            SettingPlace::Person(bob.0),
            SettingPlace::Machine(id("some-machine")),
            SettingPlace::Item(id("some-item")),
            SettingPlace::Row(id("some-row")),
            SettingPlace::PersonAtRow {
                row: id("some-row"),
                person: bob.0,
            },
        ] {
            let w = SlotWrite::set(
                normal_key.clone(),
                place,
                &Value::Text("nope".into()),
                Vec::new(),
            );
            assert!(
                !check_live(&m, &a, bob, &bob_key, ACT_SET, vec![w]),
                "place {place:?} must require Reach::Vault"
            );
        }
        assert!(!check_live(
            &m,
            &a,
            bob,
            &bob_key,
            ACT_SET,
            vec![w_risky_a.clone()]
        ));
        assert!(!check_live(&m, &a, bob, &bob_key, ACT_SET, Vec::new()));

        // Multi-write ACT_SET touching Project A + anything outside Project A -> power_live == false.
        for second in [
            w_proj_b.clone(),
            w_vault.clone(),
            w_risky_a.clone(),
            SlotWrite::set(
                normal_key.clone(),
                SettingPlace::Person(bob.0),
                &Value::Text("p".into()),
                Vec::new(),
            ),
            SlotWrite::set(
                normal_key.clone(),
                SettingPlace::Machine(id("m")),
                &Value::Text("m".into()),
                Vec::new(),
            ),
            SlotWrite::set(
                normal_key.clone(),
                SettingPlace::Row(id("r")),
                &Value::Text("r".into()),
                Vec::new(),
            ),
        ] {
            assert!(
                !check_live(
                    &m,
                    &mut a,
                    bob,
                    &bob_key,
                    ACT_SET,
                    vec![w_proj_a.clone(), second.clone()]
                ),
                "multi-write ACT_SET with second write {:?} must have power_live == false",
                second.place
            );
        }

        // Multi-write ACT_BATCH touching Project A + Project B also folds with power_live == false
        // so NEITHER write counts as full (both land as Pending proposals with no value).
        assert!(!check_live(
            &m,
            &a,
            bob,
            &bob_key,
            ACT_BATCH,
            vec![w_proj_a.clone(), w_proj_b.clone()]
        ));
        let batch_act = a.s.next(
            &m,
            &bob_key,
            a.vault,
            ACT_BATCH,
            SettingActPayload {
                writes: vec![w_proj_a.clone(), w_proj_b],
            }
            .encode(),
        );
        assert_eq!(m.take(&batch_act), FoldOutcome::Counted);
        for proj in [proj_a, proj_b] {
            let rev = m
                .folded
                .setting
                .slot_revision(
                    &SlotId {
                        key: normal_key.clone(),
                        place: SettingPlace::Project(proj),
                    },
                    &t.keys,
                )
                .expect("slot revision");
            assert_eq!(rev.value, None);
            assert_eq!(rev.standing, SlotStanding::Pending);
        }

        // Owner dynamically moves `normal_key` to `SetBy::Risky`: Project A Grant no longer counts.
        let move_risky = a.s.next(
            &m,
            &a.owner,
            a.vault,
            ACT_MOVE_MARK,
            MarkMove {
                key: normal_key.clone(),
                to: SetBy::Risky,
            }
            .encode(),
        );
        assert_eq!(m.take(&move_risky), FoldOutcome::Counted);
        assert!(
            !check_live(&m, &a, bob, &bob_key, ACT_SET, vec![w_proj_a]),
            "key moved to SetBy::Risky among ancestors must require Reach::Vault"
        );
    }

    #[test]
    fn batch_pack_once_yes_binds_exact_once_id_and_spends_on_close_or_zero_landed() {
        use crate::opening::{
            OnceTarget, PackBatchOnceClose, PackBatchOnceWitness, canonical_batch_upgrade_pins,
            encode_pack_batch_once_close_payload, encode_pack_install_payload,
        };
        let mut core_decl = core_pack::declaration_part();
        core_decl.act_powers.push(core_pack_api::ActPowerDecl::open(
            core_pack::verbs::ACCEPT_UPGRADE,
        ));
        let t = Arc::new(put_together(&core_decl, &[]).expect("tables"));
        let mut m = TestMachine::new(&t, false);
        let mut a = start_a(&m);
        assert!(
            m.take_all(&a.acts)
                .iter()
                .all(|o| *o == FoldOutcome::Counted)
        );

        let admit_and_enrol = |m: &mut TestMachine, a: &mut StartA, tag: &[u8]| {
            let person = PersonId::of(&[tag]);
            let admit = a.s.next(
                m,
                &a.owner,
                a.vault,
                KIND_PERSON_ADMITTED,
                bytes(&Admitted {
                    person,
                    kind: PersonKind::Human,
                    invitation: None,
                    rooting: false,
                    first: false,
                }),
            );
            assert_eq!(m.take(&admit), FoldOutcome::Counted);
            let (key, _pub, body) = enrolment(a, person);
            let enrol = a.s.next(m, &a.owner, a.vault, KIND_KEY_ENROLLED, body);
            assert_eq!(m.take(&enrol), FoldOutcome::Counted);
            (person, key)
        };

        let (bob, bob_key) = admit_and_enrol(&mut m, &mut a, b"bob-batch-once");
        let (carol, carol_key) = admit_and_enrol(&mut m, &mut a, b"carol-batch-once");

        let p1 = core_pack_api::Pin {
            name: Name::new("beacon"),
            version: Version::new(1, 2, 0),
            hash: core_pack_api::ContentHash([0x11; 32]),
        };
        let p2 = core_pack_api::Pin {
            name: Name::new("compass"),
            version: Version::new(1, 2, 0),
            hash: core_pack_api::ContentHash([0x22; 32]),
        };
        let canon = canonical_batch_upgrade_pins(&[p1.clone(), p2.clone()]);
        let digest = OnceTarget::PackAcceptNonWideningUpgrades {
            pins: canon.clone(),
        }
        .digest();
        let power = core_decls::grant::act_power_name("pack.accept_upgrade").expect("act power");

        let make_once = |m: &mut TestMachine, a: &mut StartA, tag: &str| {
            let once = core_checkin::OnceYes {
                ask: core_checkin::AskId(id(&format!("ask-{tag}"))),
                held_act: id(&format!("held-{tag}")),
                effect: id(&format!("eff-{tag}")),
                requester: bob,
                verb: core_pack::verbs::ACCEPT_NON_WIDENING_UPGRADES,
                power: power.clone(),
                opening_key: None,
                reach: Reach::Vault,
                target_digest: digest,
                program: false,
            };
            let act = a.s.next(
                m,
                &a.owner,
                a.vault,
                core_checkin::ACT_ONCE_YES,
                bytes(&once),
            );
            assert_eq!(m.take(&act), FoldOutcome::Counted);
            act.id().0
        };

        // Two distinct ApproveOnce entries with identical [p1, p2] digest for bob.
        let once_1 = make_once(&mut m, &mut a, "one");
        let once_2 = make_once(&mut m, &mut a, "two");

        // Partial batch under once_1 with `close: true` lands p1 and immediately spends once_1,
        // without touching once_2.
        let partial_install = a.s.next(
            &m,
            &bob_key,
            a.vault,
            core_pack::ACT_INSTALL,
            encode_pack_install_payload(
                p1.clone(),
                Some(&PackBatchOnceWitness {
                    once_id: once_1,
                    pins: canon.clone(),
                    close: true,
                }),
            ),
        );
        assert_eq!(m.take(&partial_install), FoldOutcome::Counted);
        assert!(m.folded.once_yes.get(&once_1).unwrap().spent_by.is_some());
        assert!(m.folded.once_yes.get(&once_2).unwrap().spent_by.is_none());
        assert!(
            m.folded
                .pins
                .get(&p1.name)
                .is_some_and(|s| s.contains(&p1.hash.0))
        );
        assert!(
            !m.folded
                .pins
                .get(&p2.name)
                .is_some_and(|s| s.contains(&p2.hash.0))
        );

        // Forging p2 naming spent once_1 MUST fail (never falls through to unspent once_2!).
        let forged_p2_on_once_1 = a.s.next(
            &m,
            &bob_key,
            a.vault,
            core_pack::ACT_INSTALL,
            encode_pack_install_payload(
                p2.clone(),
                Some(&PackBatchOnceWitness {
                    once_id: once_1,
                    pins: canon.clone(),
                    close: false,
                }),
            ),
        );
        assert_eq!(m.take(&forged_p2_on_once_1), FoldOutcome::Refused);
        assert_eq!(
            log::verdict(&m.view(), &forged_p2_on_once_1.id()),
            Some(Verdict::CountsForNothing(core_pack::words::NOT_PROVED))
        );

        // Another person (carol) CANNOT close bob's once_2.
        let carol_close = a.s.next(
            &m,
            &carol_key,
            a.vault,
            core_pack::ACT_BATCH_ONCE_CLOSE,
            encode_pack_batch_once_close_payload(&PackBatchOnceClose {
                once_id: once_2,
                pins: canon.clone(),
            }),
        );
        assert_eq!(m.take(&carol_close), FoldOutcome::Refused);
        assert_eq!(
            log::verdict(&m.view(), &carol_close.id()),
            Some(Verdict::CountsForNothing(core_pack::words::NOT_PROVED))
        );
        assert!(m.folded.once_yes.get(&once_2).unwrap().spent_by.is_none());

        // Zero-landed close act by bob permanently spends once_2 without inserting p2.
        let bob_close = a.s.next(
            &m,
            &bob_key,
            a.vault,
            core_pack::ACT_BATCH_ONCE_CLOSE,
            encode_pack_batch_once_close_payload(&PackBatchOnceClose {
                once_id: once_2,
                pins: canon.clone(),
            }),
        );
        assert_eq!(m.take(&bob_close), FoldOutcome::Counted);
        assert!(m.folded.once_yes.get(&once_2).unwrap().spent_by.is_some());
        assert!(
            !m.folded
                .pins
                .get(&p2.name)
                .is_some_and(|s| s.contains(&p2.hash.0))
        );

        // Both once_1 and once_2 are spent: neither ACT_INSTALL nor ACT_BATCH_ONCE_CLOSE counts.
        let replay_p2_on_once_2 = a.s.next(
            &m,
            &bob_key,
            a.vault,
            core_pack::ACT_INSTALL,
            encode_pack_install_payload(
                p2.clone(),
                Some(&PackBatchOnceWitness {
                    once_id: once_2,
                    pins: canon.clone(),
                    close: true,
                }),
            ),
        );
        assert_eq!(m.take(&replay_p2_on_once_2), FoldOutcome::Refused);
        assert_eq!(
            log::verdict(&m.view(), &replay_p2_on_once_2.id()),
            Some(Verdict::CountsForNothing(core_pack::words::NOT_PROVED))
        );
        let replay_close = a.s.next(
            &m,
            &bob_key,
            a.vault,
            core_pack::ACT_BATCH_ONCE_CLOSE,
            encode_pack_batch_once_close_payload(&PackBatchOnceClose {
                once_id: once_2,
                pins: canon,
            }),
        );
        assert_eq!(m.take(&replay_close), FoldOutcome::Refused);
        assert_eq!(
            log::verdict(&m.view(), &replay_close.id()),
            Some(Verdict::CountsForNothing(core_pack::words::NOT_PROVED))
        );

        let replayed = opened(&m);
        assert_same(&replayed, &m.folded);
    }

    #[test]
    fn p07_circle_edit_with_project_scoped_setting_grant_counts_in_fold() {
        use crate::judge::setting_proposal::setting_context;
        use core_decls::setting::{CompareRule, KeyDecl, PlaceKind, SlotStanding, Value};
        use core_rows::scope::Axis;
        use core_setting::{
            ACT_SET, CircleRecord, RowValue, SettingActPayload, SettingPlace, SlotWrite, ValueRow,
        };

        let normal_key = Name::new("probe.p07_circle_normal");
        let risky_key = Name::new("probe.p07_circle_risky");
        let core_decl = Declaration::new(Name::new("core"), Version::new(1, 0, 0));
        let mut probe_decl = Declaration::new(Name::new("probe"), Version::new(1, 0, 0));
        probe_decl.keys.push(
            KeyDecl::new(
                normal_key.clone(),
                Value::Int(100),
                Value::Int(0),
                CompareRule::SmallerIsStricter,
            )
            .at(&[PlaceKind::Vault, PlaceKind::Circle]),
        );
        probe_decl.keys.push(
            KeyDecl::new(
                risky_key.clone(),
                Value::Int(100),
                Value::Int(0),
                CompareRule::SmallerIsStricter,
            )
            .at(&[PlaceKind::Vault, PlaceKind::Circle])
            .risky(),
        );
        let t = Arc::new(put_together(&core_decl, &[probe_decl]).expect("tables"));
        let mut m = TestMachine::new(&t, false);
        let mut a = start_a(&m);
        assert!(
            m.take_all(&a.acts)
                .iter()
                .all(|o| *o == FoldOutcome::Counted)
        );

        let proj_x = id("p07-project-x");
        let proj_y = id("p07-project-y");
        let place_x = Place {
            project: Axis::One(proj_x),
            ..vault_place()
        };
        let place_y = Place {
            project: Axis::One(proj_y),
            ..vault_place()
        };

        let maker = core_scope::Actor {
            who: first_person().0,
            kind: core_scope::ActorKind::Human,
        };
        let make_circle = |m: &mut TestMachine, a: &mut StartA, when: u64| {
            let made = core_scope::room::RoomRoster::make_at(
                place_x,
                core_scope::roles::RoomRoles::shipped(),
                &maker,
                Moment(when),
            )
            .expect("room made");
            let (kind, payload) = made.as_act();
            let act = a.s.next(m, &a.owner, a.vault, kind, payload);
            assert_eq!(m.take(&act), FoldOutcome::Counted);
            CircleRecord::of(a.vault.0, &made.roster, None).place()
        };
        let circle_x = make_circle(&mut m, &mut a, 50);
        let circle_x2 = make_circle(&mut m, &mut a, 51);

        let admit_and_enrol = |m: &mut TestMachine, a: &mut StartA, tag: &[u8], reach: Reach| {
            let person = PersonId::of(&[tag]);
            let admit = a.s.next(
                m,
                &a.owner,
                a.vault,
                KIND_PERSON_ADMITTED,
                bytes(&Admitted {
                    person,
                    kind: PersonKind::Human,
                    invitation: None,
                    rooting: false,
                    first: false,
                }),
            );
            assert_eq!(m.take(&admit), FoldOutcome::Counted);
            let (key, _pub, body) = enrolment(a, person);
            let enrol = a.s.next(m, &a.owner, a.vault, KIND_KEY_ENROLLED, body);
            assert_eq!(m.take(&enrol), FoldOutcome::Counted);
            let give = Give {
                holder: Holder::person(person),
                role: None,
                powers: [ACT_SET].into(),
                reach,
                kind: GrantKind::Ordinary,
                line_maxima: BTreeMap::new(),
                widens: None,
            };
            assert_eq!(
                m.take(&a.s.next(
                    m,
                    &a.owner,
                    a.vault,
                    grant_kinds::GIVE,
                    grant_payload(&give),
                )),
                FoldOutcome::Counted
            );
            (person, key)
        };

        let (bob, bob_key) = admit_and_enrol(&mut m, &mut a, b"p07-bob-x", Reach::At(place_x));
        let (carol, carol_key) =
            admit_and_enrol(&mut m, &mut a, b"p07-carol-y", Reach::At(place_y));

        let read_row = |m: &TestMachine, key: &Name, slot: &SettingPlace| -> Option<ValueRow> {
            m.view()
                .get(&core_setting::value_row_key(key, slot))
                .and_then(|r| r.read::<ValueRow>())
        };
        let sign_circle = |m: &TestMachine,
                           s: &mut Signers,
                           vault: VaultId,
                           signer_key: &KeyHandle,
                           actor: Id,
                           area: Place,
                           key: &Name,
                           slot: SettingPlace,
                           value: i64,
                           seen: Vec<Id>| {
            let cx = setting_context(&m.folded, area, Some(actor));
            let payload = SettingActPayload {
                writes: vec![SlotWrite::set(key.clone(), slot, &Value::Int(value), seen)],
            }
            .encode_at(&cx);
            s.next(m, signer_key, vault, ACT_SET, payload)
        };

        // 1. Non-Owner Bob with project_x-only setting.set counts live at a circle of project_x.
        let bob_normal = sign_circle(
            &m,
            &mut a.s,
            a.vault,
            &bob_key,
            bob.0,
            place_x,
            &normal_key,
            circle_x,
            42,
            vec![],
        );
        assert_eq!(m.take(&bob_normal), FoldOutcome::Counted);
        assert_eq!(
            read_row(&m, &normal_key, &circle_x),
            Some(ValueRow {
                key: normal_key.clone(),
                place: circle_x,
                value: RowValue::Set(Value::Int(42)),
                standing: SlotStanding::Settled,
            })
        );

        // 2. Non-Owner Carol with project_y-only setting.set never moves project_x circles.
        let carol_on_bob = sign_circle(
            &m,
            &mut a.s,
            a.vault,
            &carol_key,
            carol.0,
            place_x,
            &normal_key,
            circle_x,
            7,
            vec![bob_normal.id().0],
        );
        assert_eq!(m.take(&carol_on_bob), FoldOutcome::Counted);
        assert_eq!(
            read_row(&m, &normal_key, &circle_x),
            Some(ValueRow {
                key: normal_key.clone(),
                place: circle_x,
                value: RowValue::Set(Value::Int(42)),
                standing: SlotStanding::Pending,
            })
        );
        let carol_empty = sign_circle(
            &m,
            &mut a.s,
            a.vault,
            &carol_key,
            carol.0,
            place_x,
            &normal_key,
            circle_x2,
            7,
            vec![],
        );
        assert_eq!(m.take(&carol_empty), FoldOutcome::Counted);
        assert_eq!(read_row(&m, &normal_key, &circle_x2), None);

        // Forging project_y as the signed area for a project_x circle is still refused.
        let carol_forged = sign_circle(
            &m,
            &mut a.s,
            a.vault,
            &carol_key,
            carol.0,
            place_y,
            &normal_key,
            circle_x2,
            7,
            vec![],
        );
        assert_eq!(m.take(&carol_forged), FoldOutcome::Refused);
        assert_eq!(
            log::verdict(&m.view(), &carol_forged.id()),
            Some(Verdict::CountsForNothing(
                core_setting::words::PLACE_NOT_ADMITTED
            ))
        );

        // 3. Non-Owner Bob with project_x-only setting.set never moves a SetBy::Risky circle slot.
        let bob_risky_empty = sign_circle(
            &m,
            &mut a.s,
            a.vault,
            &bob_key,
            bob.0,
            place_x,
            &risky_key,
            circle_x,
            3,
            vec![],
        );
        assert_eq!(m.take(&bob_risky_empty), FoldOutcome::Counted);
        assert_eq!(read_row(&m, &risky_key, &circle_x), None);

        let owner_risky = sign_circle(
            &m,
            &mut a.s,
            a.vault,
            &a.owner,
            first_person().0,
            place_x,
            &risky_key,
            circle_x2,
            20,
            vec![],
        );
        assert_eq!(m.take(&owner_risky), FoldOutcome::Counted);
        assert_eq!(
            read_row(&m, &risky_key, &circle_x2),
            Some(ValueRow {
                key: risky_key.clone(),
                place: circle_x2,
                value: RowValue::Set(Value::Int(20)),
                standing: SlotStanding::Settled,
            })
        );
        let bob_risky_over_owner = sign_circle(
            &m,
            &mut a.s,
            a.vault,
            &bob_key,
            bob.0,
            place_x,
            &risky_key,
            circle_x2,
            3,
            vec![owner_risky.id().0],
        );
        assert_eq!(m.take(&bob_risky_over_owner), FoldOutcome::Counted);
        assert_eq!(
            read_row(&m, &risky_key, &circle_x2),
            Some(ValueRow {
                key: risky_key.clone(),
                place: circle_x2,
                value: RowValue::Set(Value::Int(20)),
                standing: SlotStanding::Pending,
            })
        );

        let replayed = refold(&m.read(), 0).expect("refold succeeds");
        assert_eq!(*replayed.next.setting, *m.folded.setting);
    }

    #[test]
    fn p08_act_batch_honors_project_per_key_and_batch_restrict_limits() {
        use core_decls::setting::{CompareRule, KeyDecl, PlaceKind, SlotStanding, Value};
        use core_grant::{Change as Edit, ChangeSet, Limit, LimitKind};
        use core_rows::scope::Axis;
        use core_setting::{
            ACT_BATCH, ACT_SET, SettingActPayload, SettingPlace, SlotId, SlotWrite,
        };

        let key_a = Name::new("probe.p08_batch_a");
        let key_b = Name::new("probe.p08_batch_b");
        let core_decl = Declaration::new(Name::new("core"), Version::new(1, 0, 0));
        let mut probe_decl = Declaration::new(Name::new("probe"), Version::new(1, 0, 0));
        for key in [&key_a, &key_b] {
            probe_decl.keys.push(
                KeyDecl::new(
                    key.clone(),
                    Value::Text("default".into()),
                    Value::Text("default".into()),
                    CompareRule::NotComparable,
                )
                .at(&[PlaceKind::Vault, PlaceKind::Project]),
            );
        }
        let t = Arc::new(put_together(&core_decl, &[probe_decl]).expect("tables"));
        let mut m = TestMachine::new(&t, false);
        let mut a = start_a(&m);
        assert!(
            m.take_all(&a.acts)
                .iter()
                .all(|o| *o == FoldOutcome::Counted)
        );
        let root = GrantId::of(&[&a.acts[2].id().0.to_stored(), b"owner"]);

        let admit_and_enrol = |m: &mut TestMachine, a: &mut StartA, tag: &[u8]| {
            let person = PersonId::of(&[tag]);
            let admit = a.s.next(
                m,
                &a.owner,
                a.vault,
                KIND_PERSON_ADMITTED,
                bytes(&Admitted {
                    person,
                    kind: PersonKind::Human,
                    invitation: None,
                    rooting: false,
                    first: false,
                }),
            );
            assert_eq!(m.take(&admit), FoldOutcome::Counted);
            let (key, _pub, body) = enrolment(a, person);
            let enrol = a.s.next(m, &a.owner, a.vault, KIND_KEY_ENROLLED, body);
            assert_eq!(m.take(&enrol), FoldOutcome::Counted);
            (person, key)
        };

        let owner2 = PersonId::of(&[b"p08-batch-owner2"]);
        let admit_owner2 = a.s.next(
            &m,
            &a.owner,
            a.vault,
            KIND_PERSON_ADMITTED,
            bytes(&Admitted {
                person: owner2,
                kind: PersonKind::Human,
                invitation: None,
                rooting: false,
                first: false,
            }),
        );
        assert_eq!(m.take(&admit_owner2), FoldOutcome::Counted);
        let (owner2_key, _, _) = made_an_owner_with_an_owner_key(&mut a, &mut m, owner2);
        let (bob, bob_key) = admit_and_enrol(&mut m, &mut a, b"p08-batch-bob");
        let (carol, carol_key) = admit_and_enrol(&mut m, &mut a, b"p08-batch-carol");

        let proj_carol = id("p08-batch-proj-carol");
        let place_carol = Place {
            project: Axis::One(proj_carol),
            ..vault_place()
        };

        for give in [
            Give {
                holder: Holder::person(bob),
                role: None,
                powers: [ACT_SET].into(),
                reach: Reach::Vault,
                kind: GrantKind::Ordinary,
                line_maxima: BTreeMap::new(),
                widens: None,
            },
            Give {
                holder: Holder::person(carol),
                role: None,
                powers: [ACT_SET].into(),
                reach: Reach::At(place_carol),
                kind: GrantKind::Ordinary,
                line_maxima: BTreeMap::new(),
                widens: None,
            },
        ] {
            assert_eq!(
                m.take(&a.s.next(
                    &m,
                    &a.owner,
                    a.vault,
                    grant_kinds::GIVE,
                    grant_payload(&give),
                )),
                FoldOutcome::Counted
            );
        }

        let mut issue_seq = 0u64;
        let mut release_seq = 0u64;
        let mut issue_limit = |m: &mut TestMachine,
                               a: &mut StartA,
                               subject: Holder,
                               reach: Reach,
                               kind: LimitKind|
         -> Id {
            issue_seq += 1;
            let edit = ChangeSet {
                change_set_id: id(&format!("p08-batch-limit-{issue_seq}")),
                authored_under: Some(root),
                change: Edit::Block(Limit {
                    subject,
                    reach,
                    kind,
                    expires: None,
                }),
            };
            let act = a.s.next(m, &a.owner, a.vault, edit.kind(), bytes(&edit));
            assert_eq!(m.take(&act), FoldOutcome::Counted);
            act.id().0
        };
        let mut release_limit = |m: &mut TestMachine, a: &mut StartA, limit: Id| {
            release_seq += 1;
            let edit = ChangeSet {
                change_set_id: id(&format!("p08-batch-release-{release_seq}")),
                authored_under: Some(root),
                change: Edit::ReleaseLimit(limit),
            };
            let act = a.s.next(m, &a.owner, a.vault, edit.kind(), bytes(&edit));
            assert_eq!(m.take(&act), FoldOutcome::Counted);
        };

        let check_and_fold_batch = |m: &mut TestMachine,
                                    a: &mut StartA,
                                    who: PersonId,
                                    signer: &KeyHandle,
                                    writes: Vec<SlotWrite>|
         -> bool {
            let payload = SettingActPayload { writes };
            let act = a.s.next(m, signer, a.vault, ACT_BATCH, payload.encode());
            let read = m.read();
            let cx = FoldContext::of(&read);
            let ancestors = ancestors_of_act(&m.folded.values.ancestry, &act);
            let at = act_at(&m.folded, act.id(), &act);
            let live = crate::setting_authority::SettingAuthority::for_act(
                &m.folded,
                &read.snapshot,
                &act,
                &at,
            )
            .writes_grant_live(
                Holder::person(who),
                &act.body.kind,
                payload.writes.iter().map(|w| (&w.key, &w.place)),
                |key| {
                    m.folded
                        .setting
                        .mark_among(key, &ancestors)
                        .or_else(|| cx.tables.keys.get(key).map(|d| d.set_by))
                },
                None,
                false,
            );
            assert_eq!(m.take(&act), FoldOutcome::Counted);
            live
        };

        let rev_of = |m: &TestMachine, key: &Name, place: SettingPlace| {
            m.folded
                .setting
                .slot_revision(
                    &SlotId {
                        key: key.clone(),
                        place,
                    },
                    &t.keys,
                )
                .expect("slot revision")
        };

        // Project-only non-Owner Grant still yields power_live == false on ACT_BATCH.
        let carol_live = check_and_fold_batch(
            &mut m,
            &mut a,
            carol,
            &carol_key,
            vec![SlotWrite::set(
                key_a.clone(),
                SettingPlace::Project(proj_carol),
                &Value::Text("carol-batch".into()),
                Vec::new(),
            )],
        );
        assert!(!carol_live);
        let carol_rev = rev_of(&m, &key_a, SettingPlace::Project(proj_carol));
        assert_eq!(carol_rev.value, None);
        assert_eq!(carol_rev.standing, SlotStanding::Pending);

        for (label, person, signer_key) in [
            ("owner2", owner2, &owner2_key),
            ("bob-vault-grant", bob, &bob_key),
        ] {
            let proj_a = id(&format!("p08-batch-{label}-a"));
            let proj_b = id(&format!("p08-batch-{label}-b"));
            let place_a = Place {
                project: Axis::One(proj_a),
                ..vault_place()
            };
            let holder = Holder::person(person);

            // (a) Project-scoped Limit blocks ACT_BATCH on proj_a, allows proj_b, and settles after release.
            let lim_proj = issue_limit(&mut m, &mut a, holder, Reach::At(place_a), LimitKind::Deny);
            let live_blocked = check_and_fold_batch(
                &mut m,
                &mut a,
                person,
                signer_key,
                vec![SlotWrite::set(
                    key_a.clone(),
                    SettingPlace::Project(proj_a),
                    &Value::Text("blocked-proj".into()),
                    Vec::new(),
                )],
            );
            assert!(
                !live_blocked,
                "{label}: project Limit must suppress ACT_BATCH"
            );
            let rev_a = rev_of(&m, &key_a, SettingPlace::Project(proj_a));
            assert_eq!(
                rev_a.value, None,
                "{label}: blocked proj_a write must not settle"
            );
            assert_eq!(rev_a.standing, SlotStanding::Pending);

            let live_outside = check_and_fold_batch(
                &mut m,
                &mut a,
                person,
                signer_key,
                vec![SlotWrite::set(
                    key_a.clone(),
                    SettingPlace::Project(proj_b),
                    &Value::Text("outside-proj".into()),
                    Vec::new(),
                )],
            );
            assert!(live_outside, "{label}: unaffected proj_b must stay live");
            let rev_b = rev_of(&m, &key_a, SettingPlace::Project(proj_b));
            assert_eq!(rev_b.value, Some(Value::Text("outside-proj".into())));
            assert_eq!(rev_b.standing, SlotStanding::Settled);

            release_limit(&mut m, &mut a, lim_proj);
            let heads_a = rev_of(&m, &key_a, SettingPlace::Project(proj_a)).heads;
            let live_after_release = check_and_fold_batch(
                &mut m,
                &mut a,
                person,
                signer_key,
                vec![SlotWrite::set(
                    key_a.clone(),
                    SettingPlace::Project(proj_a),
                    &Value::Text("after-proj-release".into()),
                    heads_a,
                )],
            );
            assert!(
                live_after_release,
                "{label}: released project Limit must allow ACT_BATCH"
            );
            let rev_a = rev_of(&m, &key_a, SettingPlace::Project(proj_a));
            assert_eq!(rev_a.value, Some(Value::Text("after-proj-release".into())));
            assert_eq!(rev_a.standing, SlotStanding::Settled);

            // (b) Per-key `setting.key.<k>` Limit blocks ACT_BATCH touching key_a, allows unaffected key_b.
            let key_a_power = core_grant::judge::setting_key_power(&key_a).expect("key power");
            let lim_key = issue_limit(
                &mut m,
                &mut a,
                holder,
                Reach::Vault,
                LimitKind::Restrict {
                    removes: [key_a_power].into(),
                },
            );
            let heads_a = rev_of(&m, &key_a, SettingPlace::Project(proj_a)).heads;
            let live_key_blocked = check_and_fold_batch(
                &mut m,
                &mut a,
                person,
                signer_key,
                vec![
                    SlotWrite::set(
                        key_a.clone(),
                        SettingPlace::Project(proj_a),
                        &Value::Text("blocked-key".into()),
                        heads_a,
                    ),
                    SlotWrite::set(
                        key_b.clone(),
                        SettingPlace::Project(proj_a),
                        &Value::Text("collateral".into()),
                        Vec::new(),
                    ),
                ],
            );
            assert!(
                !live_key_blocked,
                "{label}: per-key Limit must suppress ACT_BATCH"
            );
            let rev_a = rev_of(&m, &key_a, SettingPlace::Project(proj_a));
            assert_eq!(rev_a.value, Some(Value::Text("after-proj-release".into())));
            assert_eq!(rev_a.standing, SlotStanding::Pending);
            let rev_b_in_a = rev_of(&m, &key_b, SettingPlace::Project(proj_a));
            assert_eq!(rev_b_in_a.value, None);
            assert_eq!(rev_b_in_a.standing, SlotStanding::Pending);

            let live_key_b = check_and_fold_batch(
                &mut m,
                &mut a,
                person,
                signer_key,
                vec![SlotWrite::set(
                    key_b.clone(),
                    SettingPlace::Project(proj_b),
                    &Value::Text("unaffected-key".into()),
                    Vec::new(),
                )],
            );
            assert!(live_key_b, "{label}: unaffected key_b must settle");
            let rev_b2 = rev_of(&m, &key_b, SettingPlace::Project(proj_b));
            assert_eq!(rev_b2.value, Some(Value::Text("unaffected-key".into())));
            assert_eq!(rev_b2.standing, SlotStanding::Settled);

            release_limit(&mut m, &mut a, lim_key);
            let heads_a = rev_of(&m, &key_a, SettingPlace::Project(proj_a)).heads;
            let live_key_released = check_and_fold_batch(
                &mut m,
                &mut a,
                person,
                signer_key,
                vec![SlotWrite::set(
                    key_a.clone(),
                    SettingPlace::Project(proj_a),
                    &Value::Text("after-key-release".into()),
                    heads_a,
                )],
            );
            assert!(
                live_key_released,
                "{label}: released per-key Limit must allow ACT_BATCH"
            );
            let rev_a = rev_of(&m, &key_a, SettingPlace::Project(proj_a));
            assert_eq!(rev_a.value, Some(Value::Text("after-key-release".into())));
            assert_eq!(rev_a.standing, SlotStanding::Settled);

            // (c) `LimitKind::Restrict { removes: [ACT_BATCH] }` blocks ACT_BATCH until released.
            let lim_batch = issue_limit(
                &mut m,
                &mut a,
                holder,
                Reach::Vault,
                LimitKind::Restrict {
                    removes: [ACT_BATCH].into(),
                },
            );
            let heads_b = rev_of(&m, &key_b, SettingPlace::Project(proj_a)).heads;
            let live_batch_blocked = check_and_fold_batch(
                &mut m,
                &mut a,
                person,
                signer_key,
                vec![SlotWrite::set(
                    key_b.clone(),
                    SettingPlace::Project(proj_a),
                    &Value::Text("blocked-batch-restrict".into()),
                    heads_b,
                )],
            );
            assert!(
                !live_batch_blocked,
                "{label}: ACT_BATCH restrict must suppress ACT_BATCH"
            );
            let rev_b_in_a = rev_of(&m, &key_b, SettingPlace::Project(proj_a));
            assert_eq!(rev_b_in_a.value, None);
            assert_eq!(rev_b_in_a.standing, SlotStanding::Pending);

            release_limit(&mut m, &mut a, lim_batch);
            let heads_b = rev_of(&m, &key_b, SettingPlace::Project(proj_a)).heads;
            let live_batch_released = check_and_fold_batch(
                &mut m,
                &mut a,
                person,
                signer_key,
                vec![SlotWrite::set(
                    key_b.clone(),
                    SettingPlace::Project(proj_a),
                    &Value::Text("after-batch-release".into()),
                    heads_b,
                )],
            );
            assert!(
                live_batch_released,
                "{label}: released ACT_BATCH restrict must allow ACT_BATCH"
            );
            let rev_b_in_a = rev_of(&m, &key_b, SettingPlace::Project(proj_a));
            assert_eq!(
                rev_b_in_a.value,
                Some(Value::Text("after-batch-release".into()))
            );
            assert_eq!(rev_b_in_a.standing, SlotStanding::Settled);
        }

        let replayed = refold(&m.read(), 0).expect("refold succeeds");
        assert_eq!(*replayed.next.setting, *m.folded.setting);
    }

    #[test]
    fn p08_project_and_circle_limits_block_risky_setting_writes_in_fold() {
        use crate::judge::setting_proposal::setting_context;
        use core_decls::setting::{CompareRule, KeyDecl, PlaceKind, SlotStanding, Value};
        use core_grant::{Change as Edit, ChangeSet, Limit, LimitKind};
        use core_rows::scope::Axis;
        use core_setting::{
            ACT_SET, CircleRecord, SettingActPayload, SettingPlace, SlotId, SlotWrite,
        };

        let risky_key = Name::new("probe.p08_risky_scoped");
        let core_decl = Declaration::new(Name::new("core"), Version::new(1, 0, 0));
        let mut probe_decl = Declaration::new(Name::new("probe"), Version::new(1, 0, 0));
        probe_decl.keys.push(
            KeyDecl::new(
                risky_key.clone(),
                Value::Int(100),
                Value::Int(0),
                CompareRule::SmallerIsStricter,
            )
            .at(&[PlaceKind::Vault, PlaceKind::Project, PlaceKind::Circle])
            .risky(),
        );
        let t = Arc::new(put_together(&core_decl, &[probe_decl]).expect("tables"));
        let mut m = TestMachine::new(&t, false);
        let mut a = start_a(&m);
        assert!(
            m.take_all(&a.acts)
                .iter()
                .all(|o| *o == FoldOutcome::Counted)
        );
        let root = GrantId::of(&[&a.acts[2].id().0.to_stored(), b"owner"]);

        let owner2 = PersonId::of(&[b"p08-risky-owner2"]);
        let admit = a.s.next(
            &m,
            &a.owner,
            a.vault,
            KIND_PERSON_ADMITTED,
            bytes(&Admitted {
                person: owner2,
                kind: PersonKind::Human,
                invitation: None,
                rooting: false,
                first: false,
            }),
        );
        assert_eq!(m.take(&admit), FoldOutcome::Counted);
        let (owner2_key, _, _) = made_an_owner_with_an_owner_key(&mut a, &mut m, owner2);
        let risky_key_power = core_grant::judge::setting_key_power(&risky_key).expect("key power");
        // Standing vault-wide `setting.key.<k>` Grant must NOT bypass scoped Limits either.
        let give_key = Give {
            holder: Holder::person(owner2),
            role: None,
            powers: [ACT_SET, risky_key_power].into(),
            reach: Reach::Vault,
            kind: GrantKind::Ordinary,
            line_maxima: BTreeMap::new(),
            widens: None,
        };
        assert_eq!(
            m.take(&a.s.next(
                &m,
                &a.owner,
                a.vault,
                grant_kinds::GIVE,
                grant_payload(&give_key),
            )),
            FoldOutcome::Counted
        );

        let proj_a = id("p08-risky-proj-a");
        let proj_b = id("p08-risky-proj-b");
        let proj_c = id("p08-risky-proj-c");
        let place_a = Place {
            project: Axis::One(proj_a),
            ..vault_place()
        };
        let place_c = Place {
            facet: Axis::One(id("p08-risky-circle-facet")),
            project: Axis::One(proj_c),
            ..vault_place()
        };
        let maker = core_scope::Actor {
            who: first_person().0,
            kind: core_scope::ActorKind::Human,
        };
        let made = core_scope::room::RoomRoster::make_at(
            place_c,
            core_scope::roles::RoomRoles::shipped(),
            &maker,
            Moment(50),
        )
        .expect("room made");
        let (room_kind, room_payload) = made.as_act();
        let room_act = a.s.next(&m, &a.owner, a.vault, room_kind, room_payload);
        assert_eq!(m.take(&room_act), FoldOutcome::Counted);
        let circle_c = CircleRecord::of(a.vault.0, &made.roster, None).place();

        let submit_limit =
            |m: &mut TestMachine, a: &mut StartA, tag: &str, reach: Reach, kind: LimitKind| -> Id {
                let edit = ChangeSet {
                    change_set_id: id(tag),
                    authored_under: Some(root),
                    change: Edit::Block(Limit {
                        subject: Holder::person(owner2),
                        reach,
                        kind,
                        expires: None,
                    }),
                };
                let act = a.s.next(m, &a.owner, a.vault, edit.kind(), bytes(&edit));
                assert_eq!(m.take(&act), FoldOutcome::Counted);
                act.id().0
            };
        let rev_of = |m: &TestMachine, place: SettingPlace| {
            m.folded
                .setting
                .slot_revision(
                    &SlotId {
                        key: risky_key.clone(),
                        place,
                    },
                    &t.keys,
                )
                .expect("slot revision")
        };
        let inspect_write = |m: &TestMachine,
                             act: &SignedAct,
                             payload: &SettingActPayload,
                             circle_area: Option<Place>| {
            let read = m.read();
            let cx = FoldContext::of(&read);
            let ancestors = ancestors_of_act(&m.folded.values.ancestry, act);
            let at = act_at(&m.folded, act.id(), act);
            let auth = crate::setting_authority::SettingAuthority::for_act(
                &m.folded,
                &read.snapshot,
                act,
                &at,
            );
            let suppressed = auth.slot_write_suppressed(
                Holder::person(owner2),
                &act.body.kind,
                &payload.writes[0].key,
                &payload.writes[0].place,
                circle_area,
                false,
            );
            let live = auth.writes_grant_live(
                Holder::person(owner2),
                &act.body.kind,
                payload.writes.iter().map(|w| (&w.key, &w.place)),
                |key| {
                    m.folded
                        .setting
                        .mark_among(key, &ancestors)
                        .or_else(|| cx.tables.keys.get(key).map(|d| d.set_by))
                },
                circle_area,
                false,
            );
            (suppressed, live)
        };

        // 1. Project-scoped Owner-basis Limit blocks owner2's risky write at Project(proj_a)
        //    even though owner2 holds both an Owner Grant and a vault-wide `setting.key.<k>` Grant.
        let _lim_proj_a = submit_limit(
            &mut m,
            &mut a,
            "p08-risky-limit-proj-a",
            Reach::At(place_a),
            LimitKind::Deny,
        );
        let payload_proj_a = SettingActPayload {
            writes: vec![SlotWrite::set(
                risky_key.clone(),
                SettingPlace::Project(proj_a),
                &Value::Int(15),
                Vec::new(),
            )],
        };
        let act_proj_a =
            a.s.next(&m, &owner2_key, a.vault, ACT_SET, payload_proj_a.encode());
        let (suppressed_a, live_a) = inspect_write(&m, &act_proj_a, &payload_proj_a, None);
        assert!(
            suppressed_a,
            "project Limit must suppress risky slot at proj_a"
        );
        assert!(
            !live_a,
            "project Limit must make power_live false at proj_a"
        );
        assert_eq!(m.take(&act_proj_a), FoldOutcome::Counted);
        let rev_a = rev_of(&m, SettingPlace::Project(proj_a));
        assert_eq!(rev_a.value, None);
        assert_eq!(rev_a.standing, SlotStanding::Pending);

        // 2. Under only the proj_a Limit, owner2 can still edit the same risky key at Vault and proj_b.
        for (place, val) in [
            (SettingPlace::Vault, 25i64),
            (SettingPlace::Project(proj_b), 35i64),
        ] {
            let payload = SettingActPayload {
                writes: vec![SlotWrite::set(
                    risky_key.clone(),
                    place,
                    &Value::Int(val),
                    Vec::new(),
                )],
            };
            let act =
                a.s.next(&m, &owner2_key, a.vault, ACT_SET, payload.encode());
            let (suppressed, live) = inspect_write(&m, &act, &payload, None);
            assert!(!suppressed, "proj_a Limit must not suppress {place:?}");
            assert!(live, "owner2 remains live at {place:?}");
            assert_eq!(m.take(&act), FoldOutcome::Counted);
            let rev = rev_of(&m, place);
            assert_eq!(rev.value, Some(Value::Int(val)));
            assert_eq!(rev.standing, SlotStanding::Settled);
        }

        // 3. Circle-scoped Owner-basis Limit blocks owner2's risky write at SettingPlace::Circle.
        let lim_circle = submit_limit(
            &mut m,
            &mut a,
            "p08-risky-limit-circle",
            Reach::At(place_c),
            LimitKind::Deny,
        );
        let circle_payload = SettingActPayload {
            writes: vec![SlotWrite::set(
                risky_key.clone(),
                circle_c,
                &Value::Int(12),
                Vec::new(),
            )],
        };
        let circle_cx = setting_context(&m.folded, place_c, Some(owner2.0));
        let act_circle = a.s.next(
            &m,
            &owner2_key,
            a.vault,
            ACT_SET,
            circle_payload.encode_at(&circle_cx),
        );
        let (suppressed_c, live_c) = inspect_write(&m, &act_circle, &circle_payload, Some(place_c));
        assert!(suppressed_c, "circle Limit must suppress risky circle slot");
        assert!(!live_c, "circle Limit must make power_live false at circle");
        assert_eq!(m.take(&act_circle), FoldOutcome::Counted);
        let rev_c = rev_of(&m, circle_c);
        assert_eq!(rev_c.value, None);
        assert_eq!(rev_c.standing, SlotStanding::Pending);

        // Releasing the circle-scoped Limit allows owner2's risky circle edit to settle in force.
        let release = ChangeSet {
            change_set_id: id("p08-risky-release-circle"),
            authored_under: Some(root),
            change: Edit::ReleaseLimit(lim_circle),
        };
        let release_act =
            a.s.next(&m, &a.owner, a.vault, release.kind(), bytes(&release));
        assert_eq!(m.take(&release_act), FoldOutcome::Counted);
        let heads_c = rev_of(&m, circle_c).heads;
        let circle_payload_ok = SettingActPayload {
            writes: vec![SlotWrite::set(
                risky_key.clone(),
                circle_c,
                &Value::Int(18),
                heads_c,
            )],
        };
        let circle_cx_ok = setting_context(&m.folded, place_c, Some(owner2.0));
        let act_circle_ok = a.s.next(
            &m,
            &owner2_key,
            a.vault,
            ACT_SET,
            circle_payload_ok.encode_at(&circle_cx_ok),
        );
        let (suppressed_ok, live_ok) =
            inspect_write(&m, &act_circle_ok, &circle_payload_ok, Some(place_c));
        assert!(!suppressed_ok);
        assert!(live_ok);
        assert_eq!(m.take(&act_circle_ok), FoldOutcome::Counted);
        let rev_c = rev_of(&m, circle_c);
        assert_eq!(rev_c.value, Some(Value::Int(18)));
        assert_eq!(rev_c.standing, SlotStanding::Settled);

        let replayed = refold(&m.read(), 0).expect("refold succeeds");
        assert_eq!(*replayed.next.setting, *m.folded.setting);
    }

    #[test]
    fn scope_owner_opened_requires_both_primary_and_secondary_places() {
        use core_checkin::{AskId, OnceYes};
        use core_grant::fold::Give;
        use core_pack_api::{ActPowerDecl, EffectDecl, PlaceFrom, Undo, VerbDecl};
        use core_project::{ProjectId, Revision, RevisionKind, Seats, SignedRevision, Slice};
        use core_rows::scope::Axis;
        use core_rows::store::Draft;
        use core_scope::acts::{ACT_ROOM_LINKED, head_payload};
        use core_scope::roles::RoomRoles;
        use core_scope::room::RoomRoster;
        use core_scope::roster_rows::OwnerOpenTarget;
        use core_scope::thread::PrivateThread;
        use core_scope::{Actor, ActorKind, VaultStanding};

        #[derive(Serialize)]
        struct LinkPair {
            room: Id,
            project: Id,
        }

        let mut core_decl = core_pack::declaration_part();
        core_decl.effects.push(EffectDecl {
            name: Name::new("scope.roster"),
            guarded: false,
        });
        for verb in ["scope.start_thread", "scope.link_room_project"] {
            let vname = Name::new(verb);
            core_decl.verbs.push(VerbDecl {
                place: PlaceFrom::Input,
                power: powers::WORK,
                ..VerbDecl::write(
                    vname.clone(),
                    Name::new("scope.in"),
                    Name::new("scope.out"),
                    core_checkin::classes::REVERSIBLE_WORK,
                    Undo::Unstated,
                    &[Name::new("scope.roster")],
                )
            });
            core_decl.act_powers.push(ActPowerDecl::open(vname));
        }
        let t = Arc::new(put_together(&core_decl, &[]).expect("tables"));
        let mut m = TestMachine::new(&t, false);
        let mut a = start_a(&m);
        for act in &a.acts {
            assert_eq!(m.take(act), FoldOutcome::Counted);
        }

        // Admit non-owner helper `bob` with a device key.
        let bob = PersonId::of(&[b"dual-place-bob"]);
        let (bob_key, bob_pub) = a.s.key();
        let admit = a.s.next(
            &m,
            &a.owner,
            a.vault,
            KIND_PERSON_ADMITTED,
            bytes(&Admitted {
                person: bob,
                kind: PersonKind::Human,
                invitation: None,
                rooting: false,
                first: false,
            }),
        );
        assert_eq!(m.take(&admit), FoldOutcome::Counted);
        let possession =
            a.s.ks
                .sign(
                    &bob_key,
                    PURPOSE_KEY_POSSESSION,
                    &possession_message(Some(a.vault), bob, bob_pub, KeyClass::Device),
                )
                .expect("sign possession");
        let enrol = a.s.next(
            &m,
            &a.owner,
            a.vault,
            KIND_KEY_ENROLLED,
            bytes(&KeyEnrolment {
                person: bob,
                key: bob_pub,
                class: KeyClass::Device,
                possession: Some(possession),
            }),
        );
        assert_eq!(m.take(&enrol), FoldOutcome::Counted);

        let world_id = id("world");
        let room_place = Place {
            relationship: Axis::One(id("dual-room-place")),
            ..Place::whole_world(world_id)
        };
        let thread_place = Place {
            relationship: Axis::One(id("dual-thread-place")),
            ..Place::whole_world(world_id)
        };
        let project_id = ProjectId::of(&[b"dual-project"]);
        let project_place = Place {
            project: Axis::One(project_id.0),
            ..Place::whole_world(world_id)
        };

        // Owner creates a room at `room_place` (bob is NOT in the room).
        let owner_actor = Actor {
            who: first_person().0,
            kind: ActorKind::Human,
        };
        let bob_actor = Actor {
            who: bob.0,
            kind: ActorKind::Human,
        };
        let made_room = RoomRoster::make_seeded(
            room_place,
            RoomRoles::shipped(),
            &owner_actor,
            Moment(20),
            Some(id("dual-room-seed")),
        )
        .unwrap();
        let (rk, rp) = made_room.as_act();
        let room_act = a.s.next(&m, &a.owner, a.vault, rk, rp);
        assert_eq!(m.take(&room_act), FoldOutcome::Counted);

        let give_bob = |a: &mut StartA, m: &mut TestMachine, power: Name, reach: Reach| {
            let g = a.s.next(
                m,
                &a.owner,
                a.vault,
                grant_kinds::GIVE,
                grant_payload(&Give::new(
                    Holder::person(bob),
                    None,
                    BTreeSet::from([power]),
                    reach,
                    GrantKind::Ordinary,
                )),
            );
            assert_eq!(m.take(&g), FoldOutcome::Counted);
        };

        // 1. StartThread: authority ONLY at `room_place` is refused (missing `thread_place`).
        give_bob(
            &mut a,
            &mut m,
            powers::SCOPE_START_THREAD,
            Reach::At(room_place),
        );
        let start1 = PrivateThread::start_seeded(
            &made_room.roster,
            thread_place,
            &bob_actor,
            VaultStanding::Owner,
            Moment(30),
            Some(id("dual-t1")),
        )
        .unwrap();
        let (tk1, tp1) = start1.as_act();
        let t_act1 = a.s.next(&m, &bob_key, a.vault, tk1, tp1);
        assert_eq!(m.take(&t_act1), FoldOutcome::Refused);
        assert!(!m.folded.scope.threads.contains_key(&start1.roster.thread()));

        // StartThread: standing at `room_place` + matching `once_yes` at `thread_place` succeeds and spends it.
        let start2 = PrivateThread::start_seeded(
            &made_room.roster,
            thread_place,
            &bob_actor,
            VaultStanding::Owner,
            Moment(31),
            Some(id("dual-t2")),
        )
        .unwrap();
        let target2 = OwnerOpenTarget::StartThread {
            room: made_room.roster.room(),
            place: thread_place,
        };
        let once2 = OnceYes {
            ask: AskId(id("dual-ask-t2")),
            held_act: id("dual-held-t2"),
            effect: id("dual-eff-t2"),
            requester: bob,
            verb: Name::new("scope.start_thread"),
            power: powers::SCOPE_START_THREAD,
            opening_key: None,
            reach: Reach::At(thread_place),
            target_digest: crate::opening::OnceTarget::from_scope(&target2).digest(),
            program: false,
        };
        let once2_act = a.s.next(
            &m,
            &a.owner,
            a.vault,
            core_checkin::ACT_ONCE_YES,
            bytes(&once2),
        );
        assert_eq!(m.take(&once2_act), FoldOutcome::Counted);
        let (tk2, tp2) = start2.as_act();
        let t_act2 = a.s.next(&m, &bob_key, a.vault, tk2, tp2);
        assert_eq!(m.take(&t_act2), FoldOutcome::Counted);
        assert!(m.folded.scope.threads.contains_key(&start2.roster.thread()));
        assert!(
            m.folded
                .once_yes
                .get(&once2_act.id().0)
                .is_some_and(|e| e.spent_by == Some(t_act2.id().0)),
            "secondary-place once_yes must be spent"
        );

        // 2. LinkRoomProject: missing in-force project is refused.
        let link = LinkPair {
            room: made_room.roster.room(),
            project: project_id.0,
        };
        give_bob(
            &mut a,
            &mut m,
            powers::SCOPE_LINK_ROOM_PROJECT,
            Reach::At(room_place),
        );
        let link_missing =
            a.s.next(&m, &bob_key, a.vault, ACT_ROOM_LINKED, head_payload(&link));
        assert_eq!(m.take(&link_missing), FoldOutcome::Refused);

        // Write in-force project at `project_place`.
        let rev = SignedRevision::unsigned(
            Revision {
                project: project_id,
                kind: RevisionKind::Birth,
                follows: None,
                seats: core_project::normalized(&Seats {
                    lead: Some(first_person()),
                    board: vec![first_person()],
                    members: vec![first_person()],
                    parents: vec![],
                }),
                goal: None,
                home_room: id("dual-project-home"),
                place: project_place,
                slice: Slice::whole(),
                at: Moment(25),
            },
            first_person(),
        );
        let put_rev = Batch::new().put(Draft::of(
            core_project::read::revision_key(project_id, rev.id()),
            core_project::KIND_REVISION,
            project_place,
            &rev,
        ));
        m.write
            .apply(Change::from_batch(put_rev, &stamp()))
            .unwrap();
        let handed = core_project::Handed::new(&m.folded.people, [first_person()], false);
        let refresh = core_project::moves::refresh(&m.view(), project_id, &handed).unwrap();
        m.write
            .apply(Change::from_batch(refresh, &stamp()))
            .unwrap();
        assert!(core_project::read_in_force(&m.view(), project_id).is_some());

        // Standing ONLY at `room_place` is refused (missing `project_place`).
        let link_only_room =
            a.s.next(&m, &bob_key, a.vault, ACT_ROOM_LINKED, head_payload(&link));
        assert_eq!(m.take(&link_only_room), FoldOutcome::Refused);

        // Granting `scope.power.link_room_project` at `project_place` too satisfies BOTH places.
        give_bob(
            &mut a,
            &mut m,
            powers::SCOPE_LINK_ROOM_PROJECT,
            Reach::At(project_place),
        );
        let link_both =
            a.s.next(&m, &bob_key, a.vault, ACT_ROOM_LINKED, head_payload(&link));
        assert_eq!(m.take(&link_both), FoldOutcome::Counted);
        assert_eq!(
            core_scope::room::linked_project(&m.view(), made_room.roster.room()),
            Some(project_id.0)
        );
    }
}
