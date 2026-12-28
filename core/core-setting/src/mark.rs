//! The ONE mark of a Setting, risky or normal (the owner's ruling of 1 Dec 2026; draft.md chapter 2, "Unsafe switches and
//! the list of changes", where "an unsafe switch" now reads "a risky Setting"). A key declares the mark it starts with
//! (`KeyDecl::set_by`, the catalogue's `set_by` class); the Owner moves it, both ways, and the move is a row of its own,
//! so it is an entry in the list of changes. There is no switch beside it and no shrink-only lock.
//!
//! Who may change a key is judged here from values the Gate hands in (is the caller the Owner; which Grants of the
//! Owner's that name the key stand now); the Gate fetches them and applies the verdict with its ordinary checks.
//!
//! With no root the mark's row is the state ([`move_mark`]). In a rooted vault the Owner's move is a signed act of
//! kind [`ACT_MOVE_MARK`], folded by Setting's one fold rule ([`SettingFold`], the form `core_rows::act::FoldRule`), and
//! the row is a view of the fold, written by [`crate::projection`].

use crate::change::{ChangeOf, record_change};
use crate::compare::direction_under;
use crate::key::KeyTable;
use crate::read::read_mark;
use crate::row::{SettingPlace, expect_as_seen, store_place};
use crate::slot::{ActProofs, CountsBy, SettingAct, SettingPart, fold_act_per_key, heads_of};
use crate::{ACT_KINDS, KIND_MARK, TABLE_MARK, Value, words};
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_decls::setting::{ChangeSigner, CompareRule, KeyDecl, SetBy, SuppliedRule};
use core_rows::act::{ActParts, FoldRule};
use core_rows::form::{decode, encode};
use core_rows::store::{Batch, Draft, RowKey, View};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

use crate::{SlotId, SlotRead, SlotWrite, ValueBound};
use core_rows::scope::Place;

/// A scoped Grant is keyed by the exact slot. Absence at creation means Owner governance;
/// recovery restores this state but keeps its version so old votes cannot be replayed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Electorate {
    Named(BTreeSet<Id>),
    Owners,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Governors {
    Steward(Id),
    AtLeast { k: u32, electorate: Electorate },
}

impl Governors {
    pub fn includes(&self, person: Id, owner: bool) -> bool {
        match self {
            Self::Steward(id) => person == *id,
            Self::AtLeast {
                electorate: Electorate::Named(ids),
                ..
            } => ids.contains(&person),
            Self::AtLeast {
                electorate: Electorate::Owners,
                ..
            } => owner,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RecoveryPolicy {
    OwnerAfterDelay(u64),
    AcknowledgedNone,
}

/// Sent for review *before* the Owner signs. The same bytes go into the signed delegation;
/// the fold recomputes the deadline from the parents rather than trusting the display.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GovernanceReviewPayload {
    pub scope: SlotId,
    pub area: Place,
    pub governors: Governors,
    pub bound: ValueBound,
    pub recovery: RecoveryPolicy,
    pub recovery_deadline: Option<u64>,
    pub loss_of_access: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum GovernanceProof {
    Delegate {
        previous: Option<Id>,
        review: GovernanceReviewPayload,
    },
    Vote {
        version: Id,
    },
    Decide {
        version: Id,
        votes: Vec<Id>,
    },
    Recover {
        version: Id,
    },
}

/// Ids in a decision refer only to counted, separately signed votes. No signer list is
/// accepted from a caller. Gate supplies live standing and computed @owners membership.
pub struct GovernanceAt<'a> {
    pub keys: &'a KeyTable,
    pub ancestors: &'a BTreeSet<Id>,
    pub now: u64,
    pub area: Place,
    pub signer: Id,
    pub owner: bool,
    pub owners: &'a BTreeSet<Id>,
    pub live: &'a dyn Fn(Id, Option<Id>) -> bool,
}

pub(crate) fn bound_refused() -> Refusal {
    Refusal::new(
        words::BOUND_REFUSED,
        "the scoped write needs an explicit, applicable value bound",
    )
}

fn quorum() -> Refusal {
    Refusal::new(
        words::GOVERNANCE_QUORUM_UNMET,
        "a decision needs distinct live signatures on this exact revision",
    )
}

fn pending() -> Refusal {
    Refusal::new(
        words::GOVERNANCE_RECOVERY_PENDING,
        "Owner recovery is disabled or its deadline has not passed",
    )
}

impl SettingPart {
    /// Candidate authority for the Gate's preflight only. The exact slot and the
    /// signed value still have to pass check_governance at the write.
    pub fn governor_for(&self, key: &Name, area: Place, person: Id, owner: bool) -> Option<Id> {
        self.governance.iter().find_map(|(slot, history)| {
            let (id, review) = history.last()?;
            let rule = review.as_ref()?;
            (slot.key == *key && rule.area == area && rule.governors.includes(person, owner))
                .then_some(*id)
        })
    }

    pub fn delegation(
        &self,
        slot: &SlotId,
        ancestors: Option<&BTreeSet<Id>>,
    ) -> Option<(Id, &GovernanceReviewPayload)> {
        let (version, policy) = self
            .governance
            .get(slot)?
            .iter()
            .rev()
            .find(|(id, _)| ancestors.is_none_or(|ids| ids.contains(id)))?;
        Some((*version, policy.as_ref()?))
    }

    /// Scope-specific seed, then the vault's choice, then the declared default. A bad
    /// wait cannot accidentally turn a delayed recovery into an immediate takeover.
    pub fn recovery_seed(
        &self,
        keys: &KeyTable,
        place: SettingPlace,
        ancestors: &BTreeSet<Id>,
    ) -> RecoveryPolicy {
        let key = crate::GOVERNANCE_RECOVERY_DELAY_MS;
        let seed = crate::governance_recovery_delay_key();
        let read = |place| {
            let slot = SlotId {
                key: key.clone(),
                place,
            };
            let (value, _, _) = self.read_among(&slot, keys, &SlotRead::NoRow, ancestors)?;
            value.as_value(&seed)
        };
        let wait = read(place)
            .or_else(|| read(SettingPlace::Vault))
            .unwrap_or_else(|| seed.default.clone());
        RecoveryPolicy::OwnerAfterDelay(
            wait.as_int()
                .and_then(|n| u64::try_from(n).ok())
                .unwrap_or(u64::MAX),
        )
    }

    pub fn review_delegation(
        &self,
        at: &GovernanceAt<'_>,
        scope: SlotId,
        governors: Governors,
        bound: Option<ValueBound>,
        acknowledge_no_recovery: bool,
    ) -> Result<GovernanceReviewPayload, Refusal> {
        if !at.owner {
            return Err(Refusal::new(
                words::RISKY_NEEDS_OWNER,
                "only the Owner delegates this slot",
            ));
        }
        let bound = bound.ok_or_else(bound_refused)?;
        let decl = at.keys.require(&scope.key)?;
        crate::change::check_bound(decl, &bound)?;
        let eligible = |id| (at.live)(id, None);
        let valid = match &governors {
            Governors::Steward(id) => eligible(*id),
            Governors::AtLeast { k, electorate } => {
                let members = match electorate {
                    Electorate::Named(members) => members,
                    Electorate::Owners => at.owners,
                };
                *k > 0 && members.iter().copied().filter(|id| eligible(*id)).count() >= *k as usize
            }
        };
        if !valid {
            return Err(quorum());
        }
        let recovery = if acknowledge_no_recovery {
            RecoveryPolicy::AcknowledgedNone
        } else {
            self.recovery_seed(at.keys, scope.place, at.ancestors)
        };
        let (recovery_deadline, loss) = match recovery {
            RecoveryPolicy::OwnerAfterDelay(ms) => (
                Some(at.now.saturating_add(ms)),
                "Owner value control is suspended until recovery",
            ),
            RecoveryPolicy::AcknowledgedNone => (
                None,
                "Owner value control is lost; no recovery if the governors are unavailable",
            ),
        };
        Ok(GovernanceReviewPayload {
            scope,
            area: at.area,
            governors,
            bound,
            recovery,
            recovery_deadline,
            loss_of_access: loss.into(),
        })
    }

    /// Same check before signing and on every historical fold. The delegation id commits
    /// to its electorate, place, bound and recovery. The heads bind the value revision.
    pub fn check_governance(
        &self,
        at: &GovernanceAt<'_>,
        write: &SlotWrite,
        proof: &GovernanceProof,
    ) -> Result<(), Refusal> {
        let slot = SlotId {
            key: write.key.clone(),
            place: write.place,
        };
        let decl = at.keys.require(&write.key)?;
        let mark = self
            .mark_among(&write.key, at.ancestors)
            .unwrap_or(decl.set_by);
        if write.value.is_pin()
            || mark != SetBy::Risky
            || !decl.admits(write.place.kind())
            || decl.sync != crate::Sync::Vault
        {
            return Err(bound_refused());
        }
        match write.place {
            SettingPlace::Project(id) if at.area.project == core_rows::scope::Axis::One(id) => {}
            SettingPlace::Circle(_) => {} // Gate additionally proves the roster and area.
            SettingPlace::Vault if at.area.project == core_rows::scope::Axis::Whole => {}
            _ => return Err(quorum()),
        }
        let (before, _, heads) = self
            .read_among(&slot, at.keys, &SlotRead::NoRow, at.ancestors)
            .ok_or_else(quorum)?;
        if write.seen != heads || !(at.live)(at.signer, None) {
            return Err(quorum());
        }
        let current = self.governance.get(&slot).and_then(|versions| {
            versions
                .iter()
                .rev()
                .find(|(id, _)| at.ancestors.contains(id))
        });
        if let GovernanceProof::Delegate { previous, review } = proof {
            if current.is_some_and(|(_, p)| p.is_some()) || *previous != current.map(|(id, _)| *id)
            {
                return Err(pending());
            }
            let expected = self.review_delegation(
                at,
                slot,
                review.governors.clone(),
                Some(review.bound.clone()),
                review.recovery == RecoveryPolicy::AcknowledgedNone,
            )?;
            let GovernanceReviewPayload {
                scope,
                area,
                governors,
                bound,
                recovery,
                recovery_deadline: _,
                loss_of_access,
            } = expected;
            let deadline_ok = match recovery {
                RecoveryPolicy::AcknowledgedNone => review.recovery_deadline.is_none(),
                RecoveryPolicy::OwnerAfterDelay(_) => true,
            };
            return if deadline_ok
                && review.scope == scope
                && review.area == area
                && review.governors == governors
                && review.bound == bound
                && review.recovery == recovery
                && review.loss_of_access == loss_of_access
            {
                Ok(())
            } else {
                Err(quorum())
            };
        }
        let Some((id, Some(review))) = current else {
            return Err(quorum());
        };
        if review.area != at.area || review.scope != slot {
            return Err(quorum());
        }
        let version = match proof {
            GovernanceProof::Recover { version } => {
                return if *version == *id
                    && at.owner
                    && review.recovery_deadline.is_some_and(|t| t <= at.now)
                {
                    Ok(())
                } else {
                    Err(pending())
                };
            }
            GovernanceProof::Vote { version } | GovernanceProof::Decide { version, .. } => *version,
            GovernanceProof::Delegate { .. } => unreachable!(),
        };
        let member = |person| {
            review
                .governors
                .includes(person, at.owners.contains(&person))
        };
        if version != *id || !member(at.signer) {
            return Err(quorum());
        }
        crate::change::admit_bound(at.keys, decl, &review.bound, &before, write)?;
        match (&review.governors, proof) {
            (Governors::Steward(_), GovernanceProof::Decide { votes, .. }) if votes.is_empty() => {
                Ok(())
            }
            (Governors::AtLeast { .. }, GovernanceProof::Vote { .. }) => Ok(()),
            (Governors::AtLeast { k, .. }, GovernanceProof::Decide { votes, .. }) => {
                let digest = write.vote_digest(at.area, version);
                let mut distinct = BTreeSet::new();
                for vote in votes {
                    let &(signer, signed) = self.votes.get(vote).ok_or_else(quorum)?;
                    if signed != digest
                        || !at.ancestors.contains(vote)
                        || !member(signer)
                        || !(at.live)(signer, Some(*vote))
                        || !distinct.insert(signer)
                    {
                        return Err(quorum());
                    }
                }
                if distinct.len() < *k as usize {
                    return Err(quorum());
                }
                Ok(())
            }
            _ => Err(quorum()),
        }
    }
}

/// The kind of signed act by which the Owner moves a key's mark in a rooted vault.
pub const ACT_MOVE_MARK: Name = Name::new("setting.move_mark");

/// The body of a row of `setting.mark`: the mark the Owner moved a key to. No row: the key's declared mark.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarkRow {
    pub key: Name,
    pub set_by: SetBy,
}

pub fn mark_row_key(key: &Name) -> RowKey {
    RowKey::new(TABLE_MARK, key.as_str().as_bytes().to_vec())
}

/// A Grant of the Owner's that names Setting keys, as the Gate fetched it. The Gate hands in only Grants that stand
/// now: a Grant taken back is not handed in, so its holder's next change is refused.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OwnerGrant {
    pub grant: Id,
    /// The keys the Grant names.
    pub keys: Vec<Name>,
}

/// What the Gate proved of the caller of a change, for the judgement of who may change a key.
#[derive(Clone, Copy, Debug)]
pub struct Caller<'a> {
    /// The caller is an Owner of the vault.
    pub is_owner: bool,
    /// The Grants of the Owner's held by the caller that stand now.
    pub owner_grants: &'a [OwnerGrant],
}

/// Why a change of a key may go ahead.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MayChange {
    /// A normal key: the Gate's ordinary check of the Grant for Settings decides, as for any act.
    Ordinary,
    /// A risky key, changed by the Owner.
    Owner,
    /// A risky key, changed under this Grant of the Owner's that names it.
    UnderOwnerGrant(Id),
}

/// Who may change a key whose mark in force is `mark`: values in, a verdict out. A refusal names the key, which the
/// Owner may change or move to normal: the Setting that would let the change through.
pub fn may_change(key: &Name, mark: SetBy, caller: &Caller) -> Result<MayChange, Refusal> {
    match mark {
        SetBy::Normal => Ok(MayChange::Ordinary),
        SetBy::Risky if caller.is_owner => Ok(MayChange::Owner),
        // The Grant named is the first by id among those that name the key, whatever order the Gate lists them in; a
        // Grant that names no key names none (old FIX 8268: never a union, never a Grant over everything).
        SetBy::Risky => caller
            .owner_grants
            .iter()
            .filter(|g| g.keys.contains(key))
            .map(|g| g.grant)
            .min()
            .map(MayChange::UnderOwnerGrant)
            .ok_or_else(|| {
                Refusal::new(
                    words::RISKY_NEEDS_OWNER,
                    format!("the setting key {key} is risky: the Owner changes it, grants a change of it, or moves it to normal"),
                )
            }),
    }
}

/// The Owner's move of a key's mark, as a batch: one row of `setting.mark` and its entry in the list of changes. Only the
/// Owner moves a mark, in either direction. A move to the mark in force writes nothing and still expects the row as
/// this view saw it, so the same move made twice leaves one entry (SG17).
pub fn move_mark(view: &dyn View, keys: &KeyTable, key: &Name, to: SetBy, caller: &Caller) -> Result<Batch, Refusal> {
    let decl = keys.require(key)?;
    if !caller.is_owner {
        return Err(Refusal::new(
            words::MARK_NEEDS_OWNER,
            format!("the mark of the setting key {key} is moved by the Owner alone"),
        ));
    }
    let rk = mark_row_key(key);
    let batch = expect_as_seen(view, &rk, Batch::new());
    if read_mark(view, decl) == to {
        return Ok(batch);
    }
    let from = read_mark(view, decl);
    let batch = record_change(view, keys, batch, key, ChangeOf::Mark { from, to }, None)?;
    Ok(batch.put(mark_draft(&MarkRow { key: key.clone(), set_by: to })?))
}

fn mark_draft(row: &MarkRow) -> Result<Draft, Refusal> {
    Draft::in_form(mark_row_key(&row.key), KIND_MARK, store_place(&SettingPlace::Vault), row)
        .map_err(|e| Refusal::new(words::DECLARATION_INVALID, e.to_string()))
}

/// The payload of an act of kind [`ACT_MOVE_MARK`]: the key and the mark it moves to. In the stored form
/// (`core_rows::form`). Which earlier moves it saw is not the payload's to say: it is the act's ancestry, which the Gate
/// proves from the log's parents ([`SettingHanded::ancestors`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarkMove {
    pub key: Name,
    pub to: SetBy,
}

impl MarkMove {
    pub fn encode(&self) -> Vec<u8> {
        encode(self).expect("a move of a mark encodes")
    }
}

/// One move of a mark held in Setting's part.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct MarkAct {
    seen: Vec<Id>,
    to: SetBy,
}

/// Folds one Owner's move of a mark into the part. `signer_is_owner` is the Gate's proof at the act's basis; a move
/// by anyone else is refused and leaves the part as it was. The moves it saw are the held moves of its key among its
/// ancestors. A replay changes nothing; a key this build does not know is held, inert, and counts when the build
/// learns it.
pub(crate) fn fold_mark_act(
    part: &mut SettingPart,
    id: Id,
    payload: &[u8],
    signer_is_owner: bool,
    ancestors: &BTreeSet<Id>,
) -> Result<(), Refusal> {
    let mv: MarkMove = decode(payload).map_err(|_| Refusal::new(words::ACT_UNREADABLE, "the move of a mark does not decode"))?;
    if !signer_is_owner {
        return Err(Refusal::new(
            words::MARK_NEEDS_OWNER,
            format!("the mark of the setting key {} is moved by the Owner alone", mv.key),
        ));
    }
    let moves = part.marks.entry(mv.key).or_default();
    let seen = moves.keys().filter(|m| ancestors.contains(m)).copied().collect();
    moves.entry(id).or_insert(MarkAct { seen, to: mv.to });
    Ok(())
}

impl SettingPart {
    /// The mark the Owner's signed moves give a key; `None` when no move is held. The heads are the moves no other move
    /// saw: when they agree, theirs; when two Owners' moves that did not see each other differ, the stricter, risky
    /// (SG-1: whatever the order of arrival).
    pub fn mark(&self, key: &Name) -> Option<SetBy> {
        self.mark_where(key, &|_: &Id| true)
    }

    /// The mark the moves among an act's ancestors give a key (card T2): a move made at the same moment on another
    /// machine changes no write that did not see it, whatever the order of the fold. `None`: no such move.
    pub fn mark_among(&self, key: &Name, ancestors: &BTreeSet<Id>) -> Option<SetBy> {
        self.mark_where(key, &|id: &Id| ancestors.contains(id))
    }

    fn mark_where(&self, key: &Name, ancestor: &dyn Fn(&Id) -> bool) -> Option<SetBy> {
        let acts: BTreeMap<&Id, &MarkAct> = self.marks.get(key)?.iter().filter(|(id, _)| ancestor(id)).collect();
        let mut heads = heads_of(acts.iter().map(|(id, a)| (**id, a.seen.as_slice()))).into_iter().map(|h| acts[&h].to);
        let first = heads.next()?;
        Some(if heads.all(|h| h == first) { first } else { SetBy::Risky })
    }
}

/// With no root the mark rows are the state: each row is one move that counts, named by the act its row was written by.
/// A row that cannot be read is a move to risky.
pub(crate) fn marks_from_rows(view: &dyn View, part: &mut SettingPart) {
    for (key, row) in view.scan(&TABLE_MARK, b"") {
        let Ok(name) = std::str::from_utf8(&key).map_err(|_| ()).and_then(|k| Name::parse(k).map_err(|_| ())) else { continue };
        let to = match row.read_in_form::<MarkRow>() {
            Ok(body) if body.key == name => body.set_by,
            _ => SetBy::Risky,
        };
        part.marks.entry(name).or_default().insert(row.stamp.basis, MarkAct { seen: Vec::new(), to });
    }
}

/// The moves the rooting install signs for the marks this vault holds as rows, one act of kind [`ACT_MOVE_MARK`] each,
/// beside [`crate::rooting_payload`]'s batch act, so the rooting changes no mark.
pub fn rooting_mark_moves(view: &dyn View, keys: &KeyTable) -> Vec<MarkMove> {
    keys.iter()
        .filter(|decl| view.get(&mark_row_key(&decl.name)).is_some())
        .map(|decl| MarkMove { key: decl.name.clone(), to: read_mark(view, decl) })
        .collect()
}

/// The rows of `setting.mark` as the fold gives them, for every key of this build whose mark the Owner moved.
pub(crate) fn mark_projection(view: &dyn View, part: &SettingPart, keys: &KeyTable) -> Batch {
    let mut batch = Batch::new();
    for key in part.marks.keys().filter(|k| keys.get(k).is_some()) {
        let Some(to) = part.mark(key) else { continue };
        let rk = mark_row_key(key);
        let now = view.get(&rk).and_then(|r| r.read_in_form::<MarkRow>().ok());
        let want = MarkRow { key: key.clone(), set_by: to };
        if now.as_ref() != Some(&want) {
            if let Ok(draft) = mark_draft(&want) {
                batch = expect_as_seen(view, &rk, batch).put(draft);
            }
        }
    }
    batch
}

/// What the Gate hands Setting's fold rule for one act: the table of keys, what the authority fold proved of the act,
/// whether its signer is an Owner of the vault at the act's basis, the Grants of the Owner's the signer held then that
/// name keys, and the act's ancestry. Owner and Grants decide a move of a mark, and a write of a risky key, key by key,
/// against the key's mark among the act's ancestors.
#[derive(Clone, Copy)]
pub struct SettingHanded<'a> {
    pub keys: &'a KeyTable,
    pub proofs: &'a ActProofs,
    pub signer_is_owner: bool,
    pub owner_grants: &'a [OwnerGrant],
    /// The acts among this act's ancestors, as the Gate proved them from the log's parents (Vault folds parents first,
    /// so every ancestor is already held). A value: at least every held move of a mark, and every held write of a key
    /// that names a supplied rule, that is one; more ids do no harm.
    pub ancestors: &'a BTreeSet<Id>,
    /// The row the Gate proved for this act (need G80): the row the act names in clear with its making
    /// ([`crate::row_named`]; only an act of the kind [`crate::ACT_SET_AT_ROW`] names one), as the id of its place
    /// ([`crate::row_place_id`] with that making) and its kind, when at the act's parents that row stood, was made by
    /// the act named, and the signer reached it. Empty for an act that names no row and for a row not so proved. The
    /// fold reads no row of a pack: a write at a row not handed here, at a row of a kind its key did not declare, or
    /// in an act of another kind makes no slot, keeps no act and counts for nothing, whoever signed it. So no signed
    /// act reaches a value stored unsigned at a row with no making: no act names such a place. An entry not proved
    /// for THIS act's signer makes its write count: the Gate hands the one row this act names, never every row that
    /// stands, and never the place of a row with no making.
    pub rows: &'a BTreeMap<Id, Name>,
    /// The Gate proved that this act is the ONE batch act of the vault's rooting: the act of kind
    /// [`crate::ACT_BATCH`] that the rooting install signed, in the chain of the vault's first act, for the rows the
    /// vault held before it had a root (Vault admits one rooting per vault). Its first write on a place is put to no
    /// supplied check (`SuppliedRule::check`) and counts at the value it stands at: that value was checked against its
    /// row when it was written with no root ([`crate::check_change`]). `false` wherever that is not proved: the act is
    /// then checked as every other. It lifts nothing else: who may change a risky key, and what the act counts for by
    /// its proofs, are judged as for every act; an act of another kind, and a write on a place that already holds an
    /// act among this one's ancestors, are checked whatever is handed here.
    pub rootings_batch: bool,
}

impl std::fmt::Debug for SettingHanded<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SettingHanded")
            .field("proofs", self.proofs)
            .field("signer_is_owner", &self.signer_is_owner)
            .field("owner_grants", &self.owner_grants)
            .field("ancestors", self.ancestors)
            .field("rows", self.rows)
            .field("rootings_batch", &self.rootings_batch)
            .finish_non_exhaustive()
    }
}

/// Setting's one fold rule, in the one form of every notion's (`core_rows::act::FoldRule`, card T1): the Gate makes one
/// call for every kind of [`ACT_KINDS`], a write of values or a move of a mark.
#[derive(Clone, Copy, Debug, Default)]
pub struct SettingFold;

impl FoldRule for SettingFold {
    type Part = SettingPart;
    type Handed<'a> = SettingHanded<'a>;
    fn kinds(&self) -> &[Name] {
        ACT_KINDS
    }
    fn fold_act(&self, part: &mut SettingPart, act: &ActParts, h: &SettingHanded<'_>) -> Result<(), Refusal> {
        self.fold_with_line(part, act, h, None, None, false)
    }
}

impl SettingFold {
    /// [`FoldRule::fold_act`] for an act whose OWN signature the Gate's fold judged: `line` is the line that signature
    /// meets (Secret's `policy::line_met`), kept with each write of a key that names a supplied rule and handed to its
    /// `check_signed` every time the slot is judged, so the act is judged against the values it replaced, alike in
    /// every order of arrival. It can NOT widen what an act counts for: a key whose rule supplies no `check_signed`
    /// is judged by its `check` as before.
    pub fn fold_act_at_line(&self, part: &mut SettingPart, act: &ActParts, h: &SettingHanded<'_>, line: u8) -> Result<(), Refusal> {
        self.fold_with_line(part, act, h, Some(line), None, false)
    }

    /// [`Self::fold_act_at_line`] with `asks`, the line the act's value asks of the next act on such a key (Secret's
    /// `policy::line_asked`), kept beside `line`: an act of the slot that meets a lower line and stands apart from
    /// this one reads as not there while they stand apart. It can NOT widen what an act counts for.
    pub fn fold_act_at_lines(&self, part: &mut SettingPart, act: &ActParts, h: &SettingHanded<'_>, line: u8, asks: u8) -> Result<(), Refusal> {
        self.fold_with_line(part, act, h, Some(line), Some(asks), false)
    }

    pub fn fold_governed(
        &self,
        part: &mut SettingPart,
        act: &ActParts,
        h: &SettingHanded<'_>,
        at: &GovernanceAt<'_>,
        line: u8,
        asks: Option<u8>,
    ) -> Result<(), Refusal> {
        use crate::SettingActPayload;
        let (area, proof) =
            SettingActPayload::governance(&act.payload).ok_or_else(bound_refused)?;
        let payload = SettingActPayload::decode(&act.payload).ok_or_else(bound_refused)?;
        let [write] = payload.writes.as_slice() else {
            return Err(bound_refused());
        };
        if act.kind != crate::ACT_SET
            || area != at.area
            || h.signer_is_owner != at.owner
            || h.proofs.decider != Some(crate::Actor::Person(at.signer))
        {
            return Err(quorum());
        }
        part.check_governance(at, write, &proof)?;
        if let GovernanceProof::Vote { version } = proof {
            part.votes
                .insert(act.id, (at.signer, write.vote_digest(area, version)));
            return Ok(());
        }
        self.fold_with_line(part, act, h, Some(line), asks, true)?;
        let policy = match proof {
            GovernanceProof::Delegate { mut review, .. } => {
                review.recovery_deadline = match review.recovery {
                    RecoveryPolicy::OwnerAfterDelay(ms) => Some(at.now.saturating_add(ms)),
                    RecoveryPolicy::AcknowledgedNone => None,
                };
                Some(review)
            }
            GovernanceProof::Recover { .. } => None,
            _ => return Ok(()),
        };
        let slot = SlotId {
            key: write.key.clone(),
            place: write.place,
        };
        part.governance
            .entry(slot)
            .or_default()
            .push((act.id, policy));
        Ok(())
    }

    fn fold_with_line(
        &self,
        part: &mut SettingPart,
        act: &ActParts,
        h: &SettingHanded<'_>,
        line: Option<u8>,
        asks: Option<u8>,
        governed: bool,
    ) -> Result<(), Refusal> {
        if act.kind == ACT_MOVE_MARK {
            return fold_mark_act(part, act.id, &act.payload, h.signer_is_owner, h.ancestors);
        }
        if !governed && (act.kind == crate::ACT_SET || act.kind == crate::ACT_BATCH) {
            if crate::SettingActPayload::governance(&act.payload).is_some() {
                return Err(bound_refused());
            }
            if !part.governance.is_empty()
                && let Some(payload) = crate::SettingActPayload::decode(&act.payload)
            {
                for write in payload.writes {
                    let slot = SlotId {
                        key: write.key,
                        place: write.place,
                    };
                    if part.delegation(&slot, Some(h.ancestors)).is_some() {
                        return Err(if h.signer_is_owner {
                            pending()
                        } else {
                            bound_refused()
                        });
                    }
                }
            }
        }
        // A key's power is its mark at the act's own parents (the Owner's signed moves among its ancestors, else the
        // declared mark; card T2): a normal key counts by the act's proofs; a risky key counts in full for the Owner or
        // under a Grant of his that names it, and is a proposal for anyone else, its own row included.
        let caller = Caller { is_owner: h.signer_is_owner, owner_grants: h.owner_grants };
        let marks: BTreeMap<Name, SetBy> =
            part.marks.keys().filter_map(|k| Some((k.clone(), part.mark_among(k, h.ancestors)?))).collect();
        let by_key = |key: &Name, place: &SettingPlace| {
            // Need G80: a write at a row is held only for a row the Gate proved for this act, of a kind the key declared.
            let declared = |row: &Id| h.rows.get(row).zip(h.keys.get(key)).is_some_and(|(kind, decl)| decl.row_kinds.contains(kind) && decl.admits(place.kind()));
            if place.row().is_some_and(|row| !declared(&row)) {
                return CountsBy::NotHeld;
            }
            if governed {
                return CountsBy::Full;
            }
            let mark = marks.get(key).copied().or_else(|| h.keys.get(key).map(|d| d.set_by)).unwrap_or(SetBy::Normal);
            match may_change(key, mark, &caller) {
                Ok(MayChange::Ordinary) => CountsBy::Proofs,
                Ok(_) => CountsBy::Full,
                // A key whose notion judges each act by its own signature (the crypto policy, whose every seal waits
                // while its slot is Pending): a write by a signer with no power over it reads as not there, so that
                // Pending comes only from an Owner's or a Grant holder's act (the switch review's proposal MED).
                Err(_) if h.keys.supplied(key).is_some_and(|rule| rule.check_signed.is_some()) => CountsBy::NotHeld,
                Err(_) => CountsBy::Proposal,
            }
        };
        let signer = if h.signer_is_owner { ChangeSigner::Owner } else { ChangeSigner::UnderGrant };
        fold_act_per_key(part, &SettingAct { id: act.id, kind: &act.kind, payload: &act.payload, line, asks }, h.keys, &by_key, h.proofs, signer, h.ancestors, h.rootings_batch)
    }
}


/// A key declared risky that stands relaxed now.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RelaxedRisky {
    pub key: Name,
    /// The Owner moved the key's mark to normal.
    pub mark_now_normal: bool,
    /// The value in force at the vault is looser than the declared default (or cannot be compared with it).
    pub value_looser: bool,
    pub value_in_force: Value,
}

/// Whether a key stands relaxed, from values alone: its declaration, its mark in force and its value in force at the
/// vault. A key declared risky stands relaxed when the Owner moved its mark to normal or when its value is looser than
/// its declared default (or cannot be compared with it); a key declared normal never does. A risky key with no order
/// has no looser value: it stands relaxed only by its mark, and a change of its value is "changed" in the list of
/// changes ([`crate::Direction::Changed`]) and nothing on the taint line. A key ordered and never merged is compared
/// by the order `supplied`. The read that hands these in is [`crate::relaxed_risky`].
pub fn relaxation(decl: &KeyDecl, supplied: Option<&SuppliedRule>, mark: SetBy, in_force: &Value) -> Option<RelaxedRisky> {
    if decl.set_by != SetBy::Risky {
        return None;
    }
    let mark_now_normal = mark == SetBy::Normal;
    // A key ordered and never merged stands on the taint line by its value as a key with a meet does, by the order
    // its owning notion supplies (`KeyTable::supplied`).
    let ordered = decl.rule.has_meet() || (decl.rule == CompareRule::OrderedNeverMerged && supplied.is_some());
    let value_looser = ordered && direction_under(decl, supplied, &decl.default, in_force).is_loose();
    (mark_now_normal || value_looser).then(|| RelaxedRisky {
        key: decl.name.clone(),
        mark_now_normal,
        value_looser,
        value_in_force: in_force.clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ACT_SET, Actor, Doubt, Kin, PlaceKind, SettingActPayload};
    use core_base::fingerprint::Purpose;
    use core_rows::act::VaultRef;
    use core_rows::scope::{Axis, Moment};

    const P: Purpose = Purpose::new("test.setting.mark");
    const KEY: Name = Name::new("test.gov_cap");

    fn id(label: &str) -> Id {
        Id::of(P, &[label.as_bytes()])
    }

    #[test]
    fn p09_check_governance_accepts_earlier_preview_deadline_and_rejects_forged_policy() {
        let core = Name::new("core");
        let keys = KeyTable::build(vec![
            (
                core.clone(),
                KeyDecl::new(
                    KEY,
                    Value::Int(10),
                    Value::Int(0),
                    CompareRule::SmallerIsStricter,
                )
                .at(&[PlaceKind::Vault, PlaceKind::Project])
                .risky(),
            ),
            (core, crate::governance_recovery_delay_key()),
        ])
        .expect("key table builds");

        let project = id("project");
        let area = Place {
            project: Axis::One(project),
            ..Place::whole_world(id("world"))
        };
        let slot = SlotId {
            key: KEY,
            place: SettingPlace::Project(project),
        };
        let owner = id("owner");
        let steward = id("steward");
        let outsider = id("outsider");
        let owners = BTreeSet::from([owner]);
        let ancestors = BTreeSet::new();
        let live = |who: Id, _: Option<Id>| who == owner || who == steward;

        let earlier = 1_000u64;
        let signed_at = 5_500u64;
        let delay = 7 * 24 * 3_600_000u64;
        let earlier_at = GovernanceAt {
            keys: &keys,
            ancestors: &ancestors,
            now: earlier,
            area,
            signer: owner,
            owner: true,
            owners: &owners,
            live: &live,
        };
        let later_at = GovernanceAt {
            now: signed_at,
            ..earlier_at
        };

        let part = SettingPart::new();
        let bound = ValueBound::NoWiderThan(Value::Int(5));
        let governors = Governors::Steward(steward);
        let review = part
            .review_delegation(
                &earlier_at,
                slot.clone(),
                governors.clone(),
                Some(bound.clone()),
                false,
            )
            .expect("review builds at earlier timestamp");
        assert_eq!(review.recovery, RecoveryPolicy::OwnerAfterDelay(delay));
        assert_eq!(review.recovery_deadline, Some(earlier + delay));

        let write = SlotWrite::set(KEY, slot.place, &Value::Int(4), vec![]);
        let delegate = |review| GovernanceProof::Delegate {
            previous: None,
            review,
        };

        // Earlier preview deadline and omitted preview deadline both pass under OwnerAfterDelay.
        part.check_governance(&later_at, &write, &delegate(review.clone()))
            .expect("earlier preview deadline accepted");
        let mut without_deadline = review.clone();
        without_deadline.recovery_deadline = None;
        part.check_governance(&later_at, &write, &delegate(without_deadline.clone()))
            .expect("None preview deadline accepted under OwnerAfterDelay");

        let no_recovery = part
            .review_delegation(&earlier_at, slot.clone(), governors, Some(bound), true)
            .expect("AcknowledgedNone review builds");
        assert_eq!(no_recovery.recovery, RecoveryPolicy::AcknowledgedNone);
        assert_eq!(no_recovery.recovery_deadline, None);
        part.check_governance(&later_at, &write, &delegate(no_recovery.clone()))
            .expect("AcknowledgedNone with None deadline accepted");

        // Forged policy fields are still rejected.
        let mut forged_loss = review.clone();
        forged_loss.loss_of_access = "harmless".into();
        let mut forged_recovery = review.clone();
        forged_recovery.recovery = RecoveryPolicy::OwnerAfterDelay(1);
        let mut forged_scope = review.clone();
        forged_scope.scope.place = SettingPlace::Vault;
        let mut forged_area = review.clone();
        forged_area.area = Place::whole_world(id("other-world"));
        let mut forged_steward = review.clone();
        forged_steward.governors = Governors::Steward(outsider);
        let mut forged_quorum = review.clone();
        forged_quorum.governors = Governors::AtLeast {
            k: 2,
            electorate: Electorate::Named(BTreeSet::from([steward])),
        };
        let mut forged_none_deadline = no_recovery.clone();
        forged_none_deadline.recovery_deadline = Some(signed_at + delay);

        for forged in [
            forged_loss,
            forged_recovery,
            forged_scope,
            forged_area,
            forged_steward,
            forged_quorum,
            forged_none_deadline,
        ] {
            let err = part
                .check_governance(&later_at, &write, &delegate(forged))
                .expect_err("forged policy rejected");
            assert_eq!(err.word, words::GOVERNANCE_QUORUM_UNMET);
        }

        let mut forged_bound = review.clone();
        forged_bound.bound = ValueBound::OneOf(vec![]);
        let err = part
            .check_governance(&later_at, &write, &delegate(forged_bound))
            .expect_err("invalid bound rejected");
        assert_eq!(err.word, words::BOUND_REFUSED);

        // fold_governed derives recovery_deadline deterministically from at.now.
        let proofs = ActProofs {
            decider: Some(Actor::Person(owner)),
            power_live: true,
            doubt: Doubt::None,
            kin: Kin::default(),
        };
        let handed = SettingHanded {
            keys: &keys,
            proofs: &proofs,
            signer_is_owner: true,
            owner_grants: &[],
            ancestors: &ancestors,
            rows: &BTreeMap::new(),
            rootings_batch: false,
        };
        let payload = SettingActPayload {
            writes: vec![write],
        };
        let fold_at = |review_in: GovernanceReviewPayload, at_now: u64| {
            let mut folded = SettingPart::new();
            let act_id = id("delegate-act");
            let act = ActParts {
                id: act_id,
                vault: Some(VaultRef(id("vault"))),
                kind: ACT_SET,
                signer: owner,
                seq: 1,
                parents: vec![],
                at: Moment(at_now),
                payload: payload.encode_governed(area, &delegate(review_in)),
            };
            let at = GovernanceAt {
                now: at_now,
                ..earlier_at
            };
            SettingFold
                .fold_governed(&mut folded, &act, &handed, &at, 1, None)
                .expect("fold_governed succeeds");
            let (stored_id, stored) = folded
                .delegation(&slot, None)
                .expect("delegation stored");
            assert_eq!(stored_id, act_id);
            stored.clone()
        };

        for input_review in [review, without_deadline.clone()] {
            let stored = fold_at(input_review, signed_at);
            assert_eq!(
                stored.recovery_deadline,
                Some(signed_at.saturating_add(delay))
            );
        }
        let saturated = fold_at(without_deadline, u64::MAX - 5);
        assert_eq!(saturated.recovery_deadline, Some(u64::MAX));
        let stored_none = fold_at(no_recovery, signed_at);
        assert_eq!(stored_none.recovery_deadline, None);
    }
}
