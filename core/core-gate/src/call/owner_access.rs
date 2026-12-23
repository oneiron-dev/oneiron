//! Call-bound Owner-access evaluation, per-run usage tracking, commit revalidation,
//! kept-answer opening checks, and narrow receipt read-back for the Gate; and the transport's
//! denial adapter ([`BoundRun`]), by which a family signals its terminal missing-opening branch.

use super::{Flight, judge_flight, words};
use crate::Gate;
use crate::commit::{self, KeptCall};
use crate::judge::{Judged, ProvedActor};
use crate::types::{Origin, ReadState, Receipt, ReceiptEnd};
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_checkin::{AskId, Reply};
use core_decls::grant::{
    GrantId, Holder, HolderKind, OwnerAccess, OwnerAccessBound, owner_open_key,
    owner_open_setting_basis,
};
use core_decls::setting::{
    CompareRule, KeyDecl, PlaceKind, SetBy, SlotStanding, Source, Value, ValueType,
};
use core_gate_read::opening::{OpeningRequest, REQUEST_OPENING, normalize_reach};
use core_grant::judge::{OwnerAccessIn, is_owner, is_owner_grant, owner_access, setting_key_power};
use core_grant::{Giver, Grant};
use core_pack_api::{ActInput, AnswerNotAtHand};
use core_people::PersonId;
use core_rows::store::{Batch, Expected, RowKey, View};
use core_setting::SettingPlace;
use std::cell::{Cell, RefCell};

/// Call-bound per-run tracker for `owner_access()` calls inside one body execution.
/// Coalesces repeated open checks within one call to a single slot; never records `Closed`.
/// Each check is the run's bound check on the transport too ([`BoundRun::checked`]).
pub(crate) struct Tracker {
    decision: OwnerAccess,
    used: Cell<Option<OwnerAccess>>,
}

impl Tracker {
    pub(crate) fn new(decision: OwnerAccess) -> Self {
        Self {
            decision,
            used: Cell::new(None),
        }
    }

    pub(crate) fn check(&self) -> OwnerAccess {
        if self.decision.is_open() && self.used.get().is_none() {
            self.used.set(Some(self.decision));
        }
        bound_check(self.decision);
        self.decision
    }

    pub(crate) fn used(&self) -> Option<OwnerAccess> {
        self.used.get()
    }
}

impl core_gate_read::types::OwnerAccessHandle for Tracker {
    fn check(&self) -> OwnerAccess {
        Tracker::check(self)
    }

    fn deny_opening(&self, family: Refusal) -> Refusal {
        super::deny_opening(family)
    }
}

/// What one body run told the call-bound transport: the decision its family's bound check
/// answered, and the refusal the family signalled after it as its terminal missing-opening
/// branch ([`signal_denial`]). A probe (a read-back, a masking, a fallback) signals nothing.
struct Told {
    /// The verb's `owner_open` key is declared and not `true` in force: an opening would open
    /// the branch ([`opening_would_open`]).
    closable: bool,
    checked: Option<OwnerAccess>,
    denial: Option<Refusal>,
    bound: Option<(Name, Refusal)>,
}

impl Told {
    fn new(closable: bool) -> Told {
        Told {
            closable,
            checked: None,
            denial: None,
            bound: None,
        }
    }
}

thread_local! {
    /// The body runs open on this thread, innermost last: an inner act's check and denial never
    /// reach the act whose body called it.
    static RUNS: RefCell<Vec<Told>> = const { RefCell::new(Vec::new()) };
    /// Single-use denial signal for standalone hook calls outside any Gate body run.
    static STANDALONE_DENIAL: RefCell<Option<Refusal>> = const { RefCell::new(None) };
}

/// The denial adapter of the call-bound transport for one body run: opened before the family's
/// body runs, closed when dropped, so a panic closes it too.
pub(crate) struct BoundRun {
    depth: usize,
}

impl BoundRun {
    /// `closable`: an opening of the verb's key would open its branch ([`opening_would_open`]).
    pub(crate) fn open(closable: bool) -> BoundRun {
        clear_standalone_denial();
        RUNS.with_borrow_mut(|runs| {
            runs.push(Told::new(closable));
            BoundRun { depth: runs.len() }
        })
    }

    /// The decision the family's bound check answered in this run, when it checked.
    pub(crate) fn checked(&self) -> Option<OwnerAccess> {
        RUNS.with_borrow(|runs| runs.get(self.depth - 1).and_then(|told| told.checked))
    }

    /// True when `refusal` was bound on this run for `verb` after a closed bound check, consuming
    /// that bound record.
    pub(crate) fn take_bound(&self, verb: &Name, refusal: &Refusal) -> bool {
        RUNS.with_borrow_mut(|runs| {
            let Some(told) = runs.get_mut(self.depth - 1) else {
                return false;
            };
            let matched = told.closable
                && told.checked == Some(OwnerAccess::Closed)
                && told
                    .bound
                    .as_ref()
                    .is_some_and(|(v, r)| v == verb && r == refusal);
            if matched {
                told.bound = None;
            }
            matched
        })
    }
}

impl Drop for BoundRun {
    fn drop(&mut self) {
        RUNS.with_borrow_mut(|runs| runs.truncate(self.depth - 1));
    }
}

fn innermost<T>(tell: impl FnOnce(&mut Told) -> T) -> Option<T> {
    RUNS.with_borrow_mut(|runs| runs.last_mut().map(tell))
}

fn bound_check(decision: OwnerAccess) {
    innermost(|told| told.checked = Some(decision));
}

/// The family's terminal signal after its bound check: `family` ends the innermost run's
/// missing-opening branch, or arms one standalone hook call when no run is open.
pub(crate) fn signal_denial(family: &Refusal) {
    let signalled = innermost(|told| {
        told.denial = Some(family.clone());
        told.bound = None;
    });
    if signalled.is_none() {
        STANDALONE_DENIAL.with_borrow_mut(|slot| *slot = Some(family.clone()));
    }
}

/// Discards any unconsumed standalone denial signal on this thread.
pub(crate) fn clear_standalone_denial() {
    STANDALONE_DENIAL.with_borrow_mut(|slot| *slot = None);
}

/// Unconditionally takes and clears the standalone denial signal on this thread.
pub(crate) fn take_standalone_denial() -> Option<Refusal> {
    STANDALONE_DENIAL.with_borrow_mut(Option::take)
}

/// Consumes the matching denial signal when eligible for binding: inside an open run, the run
/// must be closable with a closed bound check; outside any run, the standalone signal taken at the
/// start of `closed_write` is matched once so no unconsumed signal leaks to a later call.
pub(crate) fn take_denial(refusal: &Refusal, standalone: Option<Refusal>) -> bool {
    if let Some(matched) = innermost(|told| take_run_denial(told, refusal)) {
        return matched;
    }
    standalone.as_ref() == Some(refusal)
}

fn take_run_denial(told: &mut Told, refusal: &Refusal) -> bool {
    let matched = told.closable
        && told.checked == Some(OwnerAccess::Closed)
        && told.denial.as_ref() == Some(refusal);
    if matched {
        told.denial = None;
    }
    matched
}

/// Records that the innermost open run bound `refusal` for `verb` via `closed_write`.
pub(crate) fn record_bound(verb: &Name, refusal: &Refusal) {
    innermost(|told| told.bound = Some((verb.clone(), refusal.clone())));
}

/// True when `verb`'s `owner_open` key is declared as one and is not open in force at the
/// vault: an opening of that key would open the verb's Owner-only branch. It reads the table of
/// keys and the vault's Setting alone, no row of the act's target.
pub(crate) fn opening_would_open(read: &ReadState, verb: &Name) -> bool {
    declared_owner_open_key(&read.tables.keys, verb).is_some_and(|key| !setting_is_open(read, &key))
}

/// True when `decl` has the exact shape of a valid vault-level risky `owner_open` key.
pub(crate) fn is_valid_owner_open_decl(decl: &KeyDecl) -> bool {
    decl.value_type == ValueType::Bool
        && decl.default == Value::Bool(false)
        && decl.strictest == Value::Bool(false)
        && decl.rule == CompareRule::FalseIsStricter
        && decl.set_by == SetBy::Risky
        && decl.places == [PlaceKind::Vault]
}

struct Decided {
    access: OwnerAccess,
    policy_verb: Name,
    actor_person: Option<PersonId>,
    waiting_pin: Option<(RowKey, Id)>,
}

/// Evaluates the single Owner-access policy freshly on `read` for `(f, judged)`.
pub(crate) fn decide(read: &ReadState, f: &Flight, judged: &Judged) -> OwnerAccess {
    decide_detail(read, f, judged).access
}

/// True when `key` is already open for direct `person` at `(place, reach)` via Direct Owner,
/// vault Setting `K == true` in force, or a live Named Owner Grant — without probing target data.
pub(crate) fn is_already_open(
    read: &ReadState,
    person: PersonId,
    key: &Name,
    place: &core_rows::scope::Place,
    reach: &core_decls::grant::Reach,
) -> bool {
    if is_owner(person, &read.folded.grant, &read.folded.people) {
        return true;
    }
    if setting_is_open(read, key) {
        return true;
    }
    let Some((first, rest)) = key.as_str().split_once(".owner_open.") else {
        return false;
    };
    let Ok(verb) = Name::parse(&format!("{first}.{rest}")) else {
        return false;
    };
    if owner_open_key(verb.as_str()).as_ref() != Some(key) {
        return false;
    }
    decide_direct_for(read, person, &verb, place, reach).is_open()
}

/// Bound Owner-access decision for `(f, judged)`: evaluates ordinary policy for regular calls,
/// and for a resumed opening-approved attached write enforces exact-Grant `Named` (for
/// `ApproveAlways`, never falling back to `Once`) or `OwnerAccessBound::from_once` (for
/// signed `ApproveOnce` across single-machine and multi-machine vaults).
pub(crate) fn decide_bound(
    read: &ReadState,
    f: &Flight,
    judged: &Judged,
) -> OwnerAccessBound<AskId> {
    if let Some((held, _)) = &f.resumed
        && !held
            .origin
            .opening_meta()
            .is_some_and(|m| m.reheld_ordinary)
        && held.verb != REQUEST_OPENING
        && let Ok((ask, _)) = core_checkin::read_ask(&read.snapshot, held.ask)
        && ask.is_power_ask()
        && super::held::resolve_power_hold(held, &ask).is_some_and(|m| m.legacy_key.is_some())
    {
        return decide_resumed_opening(read, f, judged, held, &ask);
    }
    OwnerAccessBound::from_ordinary(decide(read, f, judged))
}

fn decide_resumed_opening(
    read: &ReadState,
    f: &Flight,
    judged: &Judged,
    held: &super::HeldAct,
    ask: &core_checkin::AskRow,
) -> OwnerAccessBound<AskId> {
    let Some(person) = direct_person(read, f, judged) else {
        return OwnerAccessBound::closed();
    };
    if person != ask.asker {
        return OwnerAccessBound::closed();
    }
    let Some((_, slot, joined)) = super::hands::opening::local_slot(&read.snapshot, ask, held)
    else {
        return OwnerAccessBound::closed();
    };
    let Some((_, approved_grant)) = joined.approval else {
        return OwnerAccessBound::closed();
    };
    let Some(settlement) = &ask.settlement else {
        return OwnerAccessBound::closed();
    };
    let reach = normalize_reach(judged.power.reach);
    if reach != normalize_reach(slot.reach) {
        return OwnerAccessBound::closed();
    }
    let Ok(chain) = crate::judge::parent_chain_of(read, &judged.power.place) else {
        return OwnerAccessBound::closed();
    };
    let pause_after = pause_after_in_force(read, &chain);
    match settlement.reply {
        Reply::ApproveAlways => {
            let Some(expected_grant) = approved_grant else {
                return OwnerAccessBound::closed();
            };
            let input = OwnerAccessIn {
                caller: Some(person),
                direct_eligible: false,
                verb: &judged.verb.name,
                at: &reach,
                grants: &read.folded.grant,
                people: &read.folded.people,
                chain: &chain,
                authority_now: read.times.authority,
                recording_now: read.times.recording,
                pause_after: &pause_after,
                setting_open: false,
            };
            if !input.named_candidate(expected_grant, |id| {
                core_grant::access::last_use_of(&read.snapshot, id)
            }) {
                return OwnerAccessBound::closed();
            }
            let Some((grant, _)) = read.folded.grant.grant(&expected_grant) else {
                return OwnerAccessBound::closed();
            };
            let Giver::Person(giver) = grant.giver else {
                return OwnerAccessBound::closed();
            };
            if !is_owner(giver, &read.folded.grant, &read.folded.people) {
                return OwnerAccessBound::closed();
            }
            OwnerAccessBound::from_ordinary(OwnerAccess::Named {
                grant: expected_grant,
                giver,
            })
        }
        Reply::ApproveOnce => {
            if approved_grant.is_some() || !slot.attached {
                return OwnerAccessBound::closed();
            }
            if !judged.verb.is_write()
                || matches!(f.row.body, crate::verbs::VerbBody::NotHere)
                || crate::core_body::part_a::pack::opening_control(&read.tables, &judged.verb)
                    .as_ref()
                    != Some(&slot.key)
            {
                return OwnerAccessBound::closed();
            }
            if settlement.by.is_empty()
                || !settlement
                    .by
                    .iter()
                    .all(|owner| is_owner(*owner, &read.folded.grant, &read.folded.people))
            {
                return OwnerAccessBound::closed();
            }
            if !signed_once_yes_stands(
                read,
                ask,
                held,
                person,
                &judged.verb.name,
                &slot.key,
                reach,
                &settlement.by,
            ) {
                return OwnerAccessBound::closed();
            }
            let input = OwnerAccessIn {
                caller: Some(person),
                direct_eligible: false,
                verb: &judged.verb.name,
                at: &reach,
                grants: &read.folded.grant,
                people: &read.folded.people,
                chain: &chain,
                authority_now: read.times.authority,
                recording_now: read.times.recording,
                pause_after: &pause_after,
                setting_open: false,
            };
            let here = core_checkin::Here {
                machine: read.machine,
                copy: read.copy.storage,
                now: read.times.recording,
            };
            input.owner_access_bound(
                |id| core_grant::access::last_use_of(&read.snapshot, id),
                Some((held.ask, held.id.0, held.effect)),
                Some((
                    slot.ask,
                    slot.requester,
                    slot.key.clone(),
                    reach,
                    slot.held.0,
                    held.effect,
                )),
                |ask_id, held_id, effect| {
                    core_checkin::spend(&read.snapshot, ask_id, held_id, effect, &here).ok()
                },
            )
        }
        _ => OwnerAccessBound::closed(),
    }
}

#[allow(clippy::too_many_arguments)]
fn signed_once_yes_stands(
    read: &ReadState,
    ask: &core_checkin::AskRow,
    held: &super::HeldAct,
    person: PersonId,
    verb: &Name,
    key: &Name,
    reach: core_decls::grant::Reach,
    settled_by: &[PersonId],
) -> bool {
    if !read.folded.rooted {
        return true;
    }
    let Ok(target_digest) = core_gate_bodies::core_body::opening::once_target_digest(
        read,
        &read.snapshot,
        verb,
        held.place,
        &held.input,
    ) else {
        return false;
    };
    let expected_power = core_grant::judge::setting_key_power(key);
    read.folded.once_yes.for_ask(&ask.id).is_some_and(|entry| {
        entry.spent_by.is_none()
            && entry.approver_is_owner
            && entry.approver_step_up
            && !entry.yes.program
            && settled_by.contains(&entry.approver)
            && is_owner(entry.approver, &read.folded.grant, &read.folded.people)
            && entry.yes.held_act == held.id.0
            && entry.yes.effect == held.effect
            && entry.yes.requester == person
            && entry.yes.verb == *verb
            && expected_power.as_ref() == Some(&entry.yes.power)
            && entry.yes.opening_key.as_ref() == Some(key)
            && entry.yes.reach == reach
            && entry.yes.target_digest == target_digest
    })
}

fn decide_detail(read: &ReadState, f: &Flight, judged: &Judged) -> Decided {
    if let Some(person) = direct_person(read, f, judged) {
        return Decided {
            access: decide_direct(read, person, judged),
            policy_verb: judged.verb.name.clone(),
            actor_person: Some(person),
            waiting_pin: None,
        };
    }
    if nested_setting_open(read, f, judged) {
        return Decided {
            access: OwnerAccess::SettingOpen,
            policy_verb: judged.verb.name.clone(),
            actor_person: None,
            waiting_pin: None,
        };
    }
    if let Some(decided) = decide_resumed_waiting(read, f, judged) {
        return decided;
    }
    Decided {
        access: OwnerAccess::Closed,
        policy_verb: judged.verb.name.clone(),
        actor_person: None,
        waiting_pin: None,
    }
}

/// When `f` is a resumed held inner act whose own verb declares no `owner_open` key, evaluates
/// live `owner_open` access against its verified durable `gate.waiting` outer verb.
fn decide_resumed_waiting(read: &ReadState, f: &Flight, judged: &Judged) -> Option<Decided> {
    if declared_owner_open_key(&read.tables.keys, &judged.verb.name).is_some() {
        return None;
    }
    let (waiting, waiting_version) = super::waiting::verified_waiting_outer(read, f, judged)?;
    declared_owner_open_key(&read.tables.keys, &waiting.verb)?;
    let waiting_pin = Some((super::waiting::waiting_key(&waiting.inner), waiting_version));
    let origin = waiting.origin.thaw();
    let actor = waiting.actor.thaw();
    let holder = actor.holder();
    let for_whom = waiting.for_whom.unwrap_or(holder);
    let holders = waiting_holders(&actor, waiting.for_whom);
    if matches!(origin, Origin::Host)
        && let ProvedActor::Person(proved) = &actor
        && for_whom == holder
        && holders == [holder]
        && person_stands(read, proved)
    {
        let reach = core_decls::grant::Reach::At(waiting.at);
        let access = decide_direct_for(read, proved.person, &waiting.verb, &waiting.at, &reach);
        return Some(Decided {
            access,
            policy_verb: waiting.verb,
            actor_person: Some(proved.person),
            waiting_pin,
        });
    }
    if let Origin::Nested { carried: None, .. } = origin
        && let ProvedActor::Carried { first, chain, .. } = &actor
        && first.kind == HolderKind::Person
        && for_whom == *first
        && holders == *chain
        && read.folded.people.is_in(&PersonId(first.id))
        && declared_owner_open_key(&read.tables.keys, &waiting.verb)
            .is_some_and(|key| setting_is_open(read, &key))
    {
        return Some(Decided {
            access: OwnerAccess::SettingOpen,
            policy_verb: waiting.verb,
            actor_person: None,
            waiting_pin,
        });
    }
    Some(Decided {
        access: OwnerAccess::Closed,
        policy_verb: waiting.verb,
        actor_person: None,
        waiting_pin,
    })
}

fn waiting_holders(actor: &ProvedActor, for_whom: Option<Holder>) -> Vec<Holder> {
    let mut out = match actor {
        ProvedActor::Carried { chain, .. } => chain.clone(),
        other => vec![other.holder()],
    };
    if let Some(who) = for_whom
        && !out.contains(&who)
    {
        out.push(who);
    }
    out
}

fn decide_direct(read: &ReadState, person: PersonId, judged: &Judged) -> OwnerAccess {
    decide_direct_for(
        read,
        person,
        &judged.verb.name,
        &judged.power.place,
        &judged.power.reach,
    )
}

fn decide_direct_for(
    read: &ReadState,
    person: PersonId,
    verb: &Name,
    place: &core_rows::scope::Place,
    reach: &core_decls::grant::Reach,
) -> OwnerAccess {
    if is_owner(person, &read.folded.grant, &read.folded.people) {
        return OwnerAccess::Direct;
    }
    let Some(key) = declared_owner_open_key(&read.tables.keys, verb) else {
        return OwnerAccess::Closed;
    };
    let Ok(chain) = crate::judge::parent_chain_of(read, place) else {
        return OwnerAccess::Closed;
    };
    let pause_after = pause_after_in_force(read, &chain);
    let setting_open = setting_is_open(read, &key);
    let input = OwnerAccessIn {
        caller: Some(person),
        direct_eligible: true,
        verb,
        at: reach,
        grants: &read.folded.grant,
        people: &read.folded.people,
        chain: &chain,
        authority_now: read.times.authority,
        recording_now: read.times.recording,
        pause_after: &pause_after,
        setting_open,
    };
    owner_access(&input, |id| {
        core_grant::access::last_use_of(&read.snapshot, id)
    })
}

/// True when a non-forwarded nested call for a live person acting for self has its verb's
/// declared `owner_open` key settled `true` at the vault: `K = true` opens the bound branch at
/// the bound check itself once ordinary Grants stand on the call chain.
fn nested_setting_open(read: &ReadState, f: &Flight, judged: &Judged) -> bool {
    let Origin::Nested { carried: None, .. } = f.origin else {
        return false;
    };
    let ProvedActor::Carried { first, chain, .. } = &f.actor else {
        return false;
    };
    if first.kind != HolderKind::Person
        || judged.for_whom != *first
        || judged.power.holders != *chain
        || !read.folded.people.is_in(&PersonId(first.id))
    {
        return false;
    }
    declared_owner_open_key(&read.tables.keys, &judged.verb.name)
        .is_some_and(|key| setting_is_open(read, &key))
}

/// Revalidates an opening used by a body freshly on `read` at commit time.
/// Refuses with `gate.owner_access_changed` if the opening no longer stands.
/// Appends the single trailing opening basis slot to `under` for `Named` or `SettingOpen`,
/// and returns store version expectations pinning the relied-on authority rows.
/// Runs GA-2 `judge_again` and freshly revalidates any Owner-access opening used by the body on
/// `read`, returning `(allowed, under, owner_pins)`.
pub(crate) fn judge_again_for_commit_bound(
    read: &ReadState,
    f: &Flight,
    judged: &Judged,
    used: Option<OwnerAccess>,
    used_once: Option<AskId>,
) -> Result<(core_grant::Allowed, Vec<Id>, Batch, Option<Batch>), Refusal> {
    let allowed = crate::judge::judge_again(read, judged)?;
    let mut under: Vec<Id> = allowed
        .under
        .iter()
        .filter_map(|u| u.basis.grant())
        .map(|g| g.0)
        .collect();
    if let Some(ask_id) = used_once {
        let fresh = decide_bound(read, f, judged);
        if fresh.once() != Some(ask_id) {
            return Err(changed_refusal(
                &judged.verb.name,
                OwnerAccess::Closed,
                fresh.ordinary(),
            ));
        }
        let mut pins = Batch::new();
        if let Ok((ask, _)) = core_checkin::read_ask(&read.snapshot, ask_id)
            && let Some(settlement) = &ask.settlement
        {
            for owner in &settlement.by {
                pins = pins.and(owner_grant_pin(read, *owner));
            }
        }
        let spend = fresh.into_spend();
        if spend.is_empty() {
            return Err(changed_refusal(
                &judged.verb.name,
                OwnerAccess::Closed,
                OwnerAccess::Closed,
            ));
        }
        return Ok((allowed, under, pins, Some(spend)));
    }
    let pins = revalidate_for_commit(read, f, judged, used, &mut under)?;
    Ok((allowed, under, pins, None))
}

pub(crate) fn revalidate_for_commit(
    read: &ReadState,
    f: &Flight,
    judged: &Judged,
    used: Option<OwnerAccess>,
    under: &mut Vec<Id>,
) -> Result<Batch, Refusal> {
    let Some(used) = used else {
        return Ok(Batch::new());
    };
    let is_resumed_opening = f.resumed.as_ref().is_some_and(|(held, _)| {
        !held
            .origin
            .opening_meta()
            .is_some_and(|m| m.reheld_ordinary)
            && held.verb != REQUEST_OPENING
            && core_checkin::read_ask(&read.snapshot, held.ask).is_ok_and(|(ask, _)| {
                ask.is_power_ask()
                    && super::held::resolve_power_hold(held, &ask)
                        .is_some_and(|m| m.legacy_key.is_some())
            })
    });
    let now = if is_resumed_opening {
        let access = decide_bound(read, f, judged).ordinary();
        Decided {
            access,
            policy_verb: judged.verb.name.clone(),
            actor_person: direct_person(read, f, judged),
            waiting_pin: None,
        }
    } else {
        decide_detail(read, f, judged)
    };
    if now.access != used {
        return Err(changed_refusal(&now.policy_verb, used, now.access));
    }
    let mut pins = match used {
        OwnerAccess::Direct => now
            .actor_person
            .map_or_else(Batch::new, |person| owner_grant_pin(read, person)),
        OwnerAccess::Named { grant, giver } => {
            under.push(grant.0);
            named_pins(read, grant, giver)
        }
        OwnerAccess::SettingOpen => {
            let Some(key) = owner_open_key(now.policy_verb.as_str()) else {
                return Err(changed_refusal(&now.policy_verb, used, OwnerAccess::Closed));
            };
            under.push(owner_open_setting_basis(&key));
            setting_pins(read, &key)
        }
        OwnerAccess::Closed => Batch::new(),
    };
    if let Some((key, version)) = now.waiting_pin {
        pins = pins.expect(key, Expected::Version(version));
    }
    Ok(pins)
}

/// Verifies on a repeat of a kept call (including no-sources returns) that if the original receipt
/// relied on Owner access for an `owner_open`-keyed verb, an opening still stands for this caller.
/// For an attached `checkin.request_opening` repeat whose receipt applied a different target verb,
/// returns the freshly judged target [`Judged`] so SC17 re-checks recorded rows through the target
/// verb's view.
pub(crate) fn kept_opening_stands(
    gate: &Gate,
    read: &ReadState,
    kept: &KeptCall,
    f: &Flight,
) -> Result<Option<Judged>, AnswerNotAtHand> {
    clear_standalone_denial();
    let Some(receipt) = commit::read_receipt(&read.snapshot, &kept.receipt) else {
        return Err(AnswerNotAtHand::Withheld);
    };
    if !receipt_head_made_by_owner_access(&read.tables.keys, &read.folded.grant, &receipt) {
        return Ok(None);
    }
    if f.row.entry.decl.name == REQUEST_OPENING && receipt.verb != REQUEST_OPENING {
        let ProvedActor::Person(proved) = &f.actor else {
            return Err(AnswerNotAtHand::Withheld);
        };
        if !matches!(f.origin, Origin::Host) || !person_stands(read, proved) {
            return Err(AnswerNotAtHand::Withheld);
        }
        let (outer_frame, outer_rest) = postcard::take_from_bytes::<ActInput>(&f.input)
            .map_err(|_| AnswerNotAtHand::Withheld)?;
        if !outer_rest.is_empty() || outer_frame.encode() != f.input {
            return Err(AnswerNotAtHand::Withheld);
        }
        let (request, req_rest) = postcard::take_from_bytes::<OpeningRequest>(&outer_frame.args)
            .map_err(|_| AnswerNotAtHand::Withheld)?;
        if !req_rest.is_empty()
            || postcard::to_allocvec(&request).ok().as_deref() != Some(outer_frame.args.as_slice())
        {
            return Err(AnswerNotAtHand::Withheld);
        }
        let Some(target) = request.target else {
            return Err(AnswerNotAtHand::Withheld);
        };
        if target.verb != receipt.verb {
            return Err(AnswerNotAtHand::Withheld);
        }
        let Some(target_row) = read.verbs.get(&receipt.verb) else {
            return Err(AnswerNotAtHand::Withheld);
        };
        let target_flight = Flight {
            call: f.call,
            row: target_row.clone(),
            origin: f.origin.clone(),
            actor: f.actor.clone(),
            request: f.request,
            input: target.frame,
            place: receipt.place,
            for_whom: f.for_whom,
            resumed: None,
            hold: None,
            clear: Vec::new(),
            waited: None,
            notes: f.notes.clone(),
            from_outer: f.from_outer.clone(),
            heard: None,
            hooks_floor: f.hooks_floor.clone(),
        };
        let target_judged = judge_flight(gate, read, &target_flight, false)
            .map_err(|_| AnswerNotAtHand::Withheld)?;
        if !decide(read, &target_flight, &target_judged).is_open() {
            return Err(AnswerNotAtHand::Withheld);
        }
        return Ok(Some(target_judged));
    }
    let judged = judge_flight(gate, read, f, false).map_err(|_| AnswerNotAtHand::Withheld)?;
    if !decide(read, f, &judged).is_open() {
        return Err(AnswerNotAtHand::Withheld);
    }
    Ok(None)
}

fn declared_owner_open_key(keys: &core_setting::KeyTable, verb: &Name) -> Option<Name> {
    let key = owner_open_key(verb.as_str())?;
    keys.get(&key)
        .is_some_and(is_valid_owner_open_decl)
        .then_some(key)
}

fn named_grant_has_owner_provenance(
    grants: &core_grant::GrantPart,
    grant: &Grant,
    actor: Holder,
    power: &Name,
) -> bool {
    let Giver::Person(giver) = grant.giver else {
        return false;
    };
    let giver_holder = Holder::person(giver);
    let Some(parent) = grant.parent else {
        return false;
    };
    grant.holder == actor
        && giver_holder != actor
        && grant.powers.contains(power)
        && grants
            .grant(&parent)
            .is_some_and(|(own, _)| is_owner_grant(own) && own.holder == giver_holder)
}

fn receipt_last_is_owner_opening(
    grants: &core_grant::GrantPart,
    receipt: &Receipt,
    key: &Name,
) -> bool {
    let Some(last) = receipt.under.last() else {
        return false;
    };
    if *last == owner_open_setting_basis(key) {
        return true;
    }
    let Some(power) = setting_key_power(key) else {
        return false;
    };
    grants
        .grant(&GrantId(*last))
        .is_some_and(|(g, _)| named_grant_has_owner_provenance(grants, g, receipt.actor, &power))
}

fn is_person_self_receipt(receipt: &Receipt) -> bool {
    matches!(receipt.end, ReceiptEnd::Applied | ReceiptEnd::IntentWritten)
        && receipt.carried.is_none()
        && receipt.actor == receipt.for_whom
        && receipt.actor.kind == HolderKind::Person
}

/// Narrow read-back predicate for whether a making receipt head recorded an Owner-opened act
/// (`Direct`, `Named`, or `SettingOpen`) for a verb with a declared valid `owner_open` key,
/// exposing no other field of the receipt.
pub(crate) fn receipt_head_made_by_owner_access(
    keys: &core_setting::KeyTable,
    grants: &core_grant::GrantPart,
    receipt: &Receipt,
) -> bool {
    let Some(key) = declared_owner_open_key(keys, &receipt.verb) else {
        return false;
    };
    if !is_person_self_receipt(receipt) {
        return false;
    }
    if receipt.outer.is_some() {
        return receipt.under.last() == Some(&owner_open_setting_basis(&key));
    }
    if receipt_last_is_owner_opening(grants, receipt, &key) {
        return true;
    }
    receipt.under.iter().any(|id| {
        grants
            .grant(&GrantId(*id))
            .is_some_and(|(g, _)| g.holder == receipt.actor && is_owner_grant(g))
    })
}

fn person_stands(read: &ReadState, proved: &core_people::Proved) -> bool {
    if let core_people::ProofKind::Key { key, .. } = proved.kind
        && read.folded.people.person_of_key(&key) != Some(proved.person)
    {
        return false;
    }
    read.folded.people.is_in(&proved.person)
}

fn direct_person(read: &ReadState, f: &Flight, judged: &Judged) -> Option<PersonId> {
    if !matches!(f.origin, Origin::Host) {
        return None;
    }
    let ProvedActor::Person(proved) = &f.actor else {
        return None;
    };
    let holder = Holder::person(proved.person);
    if judged.for_whom != holder || judged.power.holders != [holder] {
        return None;
    }
    person_stands(read, proved).then_some(proved.person)
}

fn pause_after_in_force(read: &ReadState, chain: &core_scope::ParentChain) -> Value {
    let key = core_decls::grant::keys::AGENT_ACCESS_PAUSES_AFTER_UNUSED_MS;
    if read.tables.keys.get(&key).is_none() {
        return Value::Absent;
    }
    let at = core_setting::ReadAt {
        chain: chain.clone(),
        person: None,
        machine: None,
        item: None,
        row: None,
    };
    match core_setting::value_in_force(&read.snapshot, &read.tables.keys, &key, &at) {
        Ok(in_force) => in_force.value,
        Err(_) => Value::Int(0),
    }
}

pub(crate) fn setting_is_open(read: &ReadState, key: &Name) -> bool {
    if read.folded.grant.is_legacy_opening_closed_for_key(key) {
        return false;
    }
    if crate::judge::mark_of_key(read, key).ok() != Some(SetBy::Risky) {
        return false;
    }
    let Ok(in_force) = core_setting::value_in_force(
        &read.snapshot,
        &read.tables.keys,
        key,
        &core_setting::ReadAt::vault(),
    ) else {
        return false;
    };
    let row_open = in_force.value == Value::Bool(true)
        && in_force.source == Source::Row(SettingPlace::Vault)
        && in_force.standing == SlotStanding::Settled;
    if !row_open {
        return false;
    }
    if !read.folded.rooted {
        return true;
    }
    let slot = core_setting::SlotId {
        key: key.clone(),
        place: SettingPlace::Vault,
    };
    matches!(
        read.folded
            .setting
            .read(&slot, &read.tables.keys, &core_setting::SlotRead::NoRow),
        Some((
            core_setting::SlotRead::Value(Value::Bool(true)),
            SlotStanding::Settled,
        ))
    )
}

fn changed_refusal(verb: &Name, used: OwnerAccess, now: OwnerAccess) -> Refusal {
    Refusal::new(
        words::OWNER_ACCESS_CHANGED,
        format!(
            "the Owner-access opening for {verb} changed before commit (was {used:?}, now {now:?})"
        ),
    )
}

fn pin_grant(read: &ReadState, id: GrantId, batch: Batch) -> Batch {
    let key = RowKey::by_id(core_grant::rows::TABLE_GRANT, id.0);
    match read.snapshot.get(&key) {
        Some(row) => batch.expect(key, Expected::Version(row.version())),
        None => batch,
    }
}

fn owner_grant_pin(read: &ReadState, person: PersonId) -> Batch {
    let Some(own) = read
        .folded
        .grant
        .standing_of(&Holder::person(person))
        .into_iter()
        .find(|g| is_owner_grant(g))
    else {
        return Batch::new();
    };
    pin_grant(read, own.id, Batch::new())
}

fn named_pins(read: &ReadState, grant: GrantId, giver: PersonId) -> Batch {
    let batch = pin_grant(read, grant, Batch::new());
    let Some(own) = read
        .folded
        .grant
        .standing_of(&Holder::person(giver))
        .into_iter()
        .find(|g| is_owner_grant(g))
    else {
        return batch;
    };
    pin_grant(read, own.id, batch)
}

fn setting_pins(read: &ReadState, key: &Name) -> Batch {
    let mut batch = Batch::new();
    for row_key in [
        core_setting::value_row_key(key, &SettingPlace::Vault),
        core_setting::mark_row_key(key),
    ] {
        let is = read
            .snapshot
            .get(&row_key)
            .map_or(Expected::Absent, |row| Expected::Version(row.version()));
        batch = batch.expect(row_key, is);
    }
    batch
}
