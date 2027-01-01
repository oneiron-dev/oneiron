//! Verify each signed act at its parents, then fold it onto the preceding
//! step's rows and authority state. A refusing act can stay in the log.
//!
//! Commit the resulting batches together, in order. Only the last step's
//! state survives. [`check_ways_remain`] applies only to local changes.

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
use core_rows::store::{Batch, Row, RowKey, View};
#[cfg(test)]
use core_rows::store::Stamp;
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

/// Folding uses the same staged rows as a commit but its own stamp domain.
/// Only raw reads participate, never the caller's search or disclosure hooks.
struct Work<'a>(crate::overlay::Overlay<'a>);

impl<'a> Work<'a> {
    fn new(base: &'a dyn View) -> Self {
        Self(crate::overlay::Overlay::new(base))
    }

    fn take_in(&mut self, batch: Batch) -> Batch {
        self.0.take_in_for(batch, Moment(0), PURPOSE_FOLD_OVERLAY)
    }
}

impl View for Work<'_> {
    fn get(&self, key: &RowKey) -> Option<Row> {
        self.0.get(key)
    }

    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        self.0.scan(table, prefix)
    }

    fn seq(&self) -> u64 {
        self.0.seq()
    }
}

#[cfg(test)]
pub(crate) fn fold_one(read: &ReadState, act: &SignedAct) -> Result<FoldStep, Refusal> {
    Ok(fold_run(read, std::slice::from_ref(act))?.remove(0))
}

/// The acts of one commit, in the order given, each folded on the state the ones before it leave.
pub fn fold_run(read: &ReadState, acts: &[SignedAct]) -> Result<Vec<FoldStep>, Refusal> {
    let cx = FoldContext::of(read);
    let mut work = Work::new(&read.snapshot);
    let mut out: Vec<FoldStep> = Vec::with_capacity(acts.len());
    for act in acts {
        let folded = out.last().map_or(read.folded.as_ref(), |s| &s.next);
        out.push(step(&mut work, folded, &cx, act)?);
    }
    Ok(out)
}

/// The acts held aside whose wait has landed: one step per marker of `vault.retry_held` in
/// `read.snapshot`, in the markers' order, chained. `tick` clears each of those markers in the
/// commit that applies the steps. A marker whose act is no longer held gives `Known`.
pub fn retry_held(read: &ReadState) -> Result<Vec<FoldStep>, Refusal> {
    let cx = FoldContext::of(read);
    let mut work = Work::new(&read.snapshot);
    let mut out: Vec<FoldStep> = Vec::new();
    for m in read.snapshot.markers(&log::WORK_RETRY_HELD) {
        let folded = out.last().map_or(read.folded.as_ref(), |s| &s.next);
        let held = Id::from_stored(&m.key).and_then(|id| log::held(&work, &ActId(id)));
        out.push(match held {
            Some(h) => step(&mut work, folded, &cx, &h.act)?,
            None => unchanged(FoldOutcome::Known, Batch::new(), folded),
        });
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
        core_grant::fold::holder_went_out_by_act(&mut f.grant, out.person, act);
        f.refresh_owners();
    }
}

pub(super) fn ancestors_of_act(ancestry: &core_vault::Ancestry, act: &SignedAct) -> BTreeSet<Id> {
    let mut out = BTreeSet::new();
    for parent in &act.body.parents {
        out.insert(parent.0);
        out.extend(ancestry.ancestors(parent).into_iter().map(|a| a.0));
    }
    out
}

/// Neither a machine signature nor a delegated actor proves direct authority.
fn direct_signer(f: &Folded, act: &SignedAct) -> Option<core_people::SignerProves> {
    if act.body.actor.is_some() || signer_machine(f, act).is_some() {
        return None;
    }
    signer_proves(f, act)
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

/// Only a direct signer can prove Owner grade. An approver named by a
/// once-yes must still belong to the vault at the approved act.
enum PowerOf<'a> {
    Signer(&'a core_people::SignerProves),
    Approver(PersonId),
}

fn historical_act_power(
    f: &Folded,
    act: &SignedAct,
    descriptor: &core_grant::ActPowerDescriptor,
    holder: PowerOf<'_>,
    reach: &Reach,
    chain: &ParentChain,
) -> Option<core_grant::ActPowerAllowed> {
    let (person, direct_owner_eligible) = match holder {
        PowerOf::Signer(proves) => (proves.person, proves.owner_grade()),
        PowerOf::Approver(person) if f.people.is_in(&person) => (person, false),
        PowerOf::Approver(_) => return None,
    };
    let at = act_at(f, act.id(), act);
    f.act_power_at(&core_grant::ActPowerQuery {
        descriptor,
        holder: Holder::person(person),
        reach,
        chain,
        route: core_grant::ActPowerRoute::Historical {
            direct_owner_eligible,
            signer_excluded: false,
        },
        context: core_grant::ActPowerContext::Historical {
            act_moment: act.body.at,
            act: &at,
        },
        role_presets: None,
    })
    .into_result()
    .ok()
}

fn signer_act_power_opened_at(
    f: &Folded,
    view: &dyn View,
    cx: &FoldContext<'_>,
    act: &SignedAct,
    verb: &Name,
    reach: &Reach,
) -> core_decls::grant::GrantBasis {
    use core_decls::grant::GrantBasis;
    let Some(signer) = direct_signer(f, act) else {
        return GrantBasis::None;
    };
    let Some(desc) = f.act_power_descriptor(cx.tables, verb) else {
        return GrantBasis::None;
    };
    let chain = project_chain_at(view, f, Some(*reach));
    historical_act_power(f, act, &desc, PowerOf::Signer(&signer), reach, &chain)
        .filter(|allowed| !allowed.proposal_only)
        .as_ref()
        .and_then(|allowed| allowed.primary())
        .map(grant_basis_of_source)
        .unwrap_or(GrantBasis::None)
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
pub(crate) mod tests;
