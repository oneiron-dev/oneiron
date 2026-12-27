//! Claim-setting proposal recognition, request-only standing, and Check-in ladder filtering.
//!
//! Recognizes `memory.source_levels`, `memory.claim_admission`, and an installed declaring pack's
//! `<pack>.source.level` (Row, Name, NotComparable, Install, default `standard`) by registered
//! ownership and declaration shape — never by a suffix alone, and regardless of whether the key's
//! mark is currently `Normal` or `Risky`.
//!
//! Authenticated, in-scope non-holders (including callers without `setting.set`, callers with
//! `GrantKind::Proposal`, callers with broad `setting.set` only on a `Risky` key, and call chains
//! where a named Grant exists in only one direction) receive proposal-only standing rather than
//! immediate refusal or direct execution. A `Power` carrying [`SettingProposalStanding`] can never
//! commit directly: `judge_again` refuses it, Check-in always holds it as an independent ask, and
//! holder acceptance commits the edit under a current holder's own authority.

use super::{
    Judged, Power, ProvedActor, WaitFacts, agent_reach_of, delegate_parents_stand_live, holders_of,
    mark_of_key, not_paused_after, owner_grants_naming_for_reach, pack_holder, parent_chain_of,
    pause_after, proposal_grant, role_table_in_force, role_under, scope_of, who_may_change_key,
};
use crate::types::ReadState;
use crate::view::Reader;
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_checkin::{
    AskPlan, AskTo, Candidate, Ladder, LadderValues, ModeRows, RoleDefaults, Rung, RungKind,
    ladder, may_answer,
};
use core_decls::grant::{Holder, HolderKind};
use core_decls::setting::{
    CompareRule, KeyDecl, PlaceKind, SetBy, SettingPlace, SlotValue, Sync, Value, ValueType,
};
use core_grant::{
    Allowed, Basis, GrantPart, HolderPerson, Reach, ReachRule, Under, Verdict, is_owner, judge,
    owners,
};
use core_pack::{CORE, Tables};
use core_pack_api::{InputRead, VerbDecl};
use core_people::{PersonId, PersonKind, ProofKind};
use core_rows::scope::Place;
use core_rows::store::{RowKey, View};
use core_scope::ParentChain;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const SETTING_SET: Name = Name::new("setting.set");
pub const SETTING_CLEAR: Name = Name::new("setting.clear");
pub const SETTING_SET_AT_ROW: Name = Name::new("setting.set_at_row");
pub const SETTING_CLEAR_AT_ROW: Name = Name::new("setting.clear_at_row");

pub const MEMORY_SOURCE_LEVELS: Name = Name::new("memory.source_levels");
pub const MEMORY_CLAIM_ADMISSION: Name = Name::new("memory.claim_admission");
pub const SOURCE_LEVEL_SUFFIX: &str = "source.level";
pub const SOURCE_LEVEL_DEFAULT: Name = Name::new("standard");

/// Which registered claim-setting family a key belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ClaimSettingKind {
    /// Core-owned non-row claim setting (`memory.source_levels` or `memory.claim_admission`).
    CoreVault,
    /// Installed pack's `<pack>.source.level` (Row, Name, NotComparable, Install, default `standard`).
    PackSourceRow,
}

/// The caller's Grant basis at proposal time (bound into the Check-in ask).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SettingProposalBasis {
    /// Authenticated, in-scope caller without `setting.set` power; stood on `Basis::Itself`.
    RequestOnly,
    /// Caller's `setting.set` standing rested on `GrantKind::Proposal`.
    ProposalGrant { grants: Vec<Id> },
    /// Caller held ordinary `setting.set` but lacked direct risky-key authority on one or more
    /// holders of the call chain (e.g., broad `setting.set` only or named Grant on one side only).
    LacksKeyAuthority { grants: Vec<Id> },
}

/// Canonical decoded target of one core Setting value-edit call.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SettingEditTarget {
    Set {
        key: Name,
        place: SettingPlace,
        value: Value,
    },
    Clear {
        key: Name,
        place: SettingPlace,
    },
    SetAtRow {
        key: Name,
        kind: Name,
        row: RowKey,
        person: Option<Id>,
        value: Value,
    },
    ClearAtRow {
        key: Name,
        kind: Name,
        row: RowKey,
        person: Option<Id>,
    },
}

impl SettingEditTarget {
    pub fn key(&self) -> &Name {
        match self {
            Self::Set { key, .. }
            | Self::Clear { key, .. }
            | Self::SetAtRow { key, .. }
            | Self::ClearAtRow { key, .. } => key,
        }
    }

    pub fn value(&self) -> Option<&Value> {
        match self {
            Self::Set { value, .. } | Self::SetAtRow { value, .. } => Some(value),
            Self::Clear { .. } | Self::ClearAtRow { .. } => None,
        }
    }

    pub fn is_at_row(&self) -> bool {
        matches!(self, Self::SetAtRow { .. } | Self::ClearAtRow { .. })
    }

    pub fn row_key(&self) -> Option<&RowKey> {
        match self {
            Self::SetAtRow { row, .. } | Self::ClearAtRow { row, .. } => Some(row),
            Self::Set { .. } | Self::Clear { .. } => None,
        }
    }
}

/// Private wire mirror of `core_gate_bodies::core_body::setting::Slot`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct SlotWire {
    key: Name,
    place: SettingPlace,
}

/// Private wire mirror of `core_gate_bodies::core_body::setting::RowSlot`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct RowSlotWire {
    key: Name,
    kind: Name,
    row: RowKey,
    person: Option<Id>,
}

/// Private wire mirror of `core_gate_bodies::core_body::setting::RowSlotValue`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct RowSlotValueWire {
    at: RowSlotWire,
    value: Value,
}

/// Validated witness that one call is a claim-setting proposal that must wait as an independent
/// Check-in ask and commit only under a current holder's own authority.
///
/// Constructible only inside this module.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SettingProposalStanding {
    proposer: PersonId,
    key: Name,
    key_owner: Name,
    kind: ClaimSettingKind,
    mark: SetBy,
    basis: SettingProposalBasis,
    target: SettingEditTarget,
}

impl SettingProposalStanding {
    pub fn proposer(&self) -> PersonId {
        self.proposer
    }

    pub fn key(&self) -> &Name {
        &self.key
    }

    pub fn key_owner(&self) -> &Name {
        &self.key_owner
    }

    pub fn kind(&self) -> ClaimSettingKind {
        self.kind
    }

    pub fn mark(&self) -> SetBy {
        self.mark
    }

    pub fn basis(&self) -> &SettingProposalBasis {
        &self.basis
    }

    pub fn target(&self) -> &SettingEditTarget {
        &self.target
    }
}

/// True when `verb` is one of the four core Setting value-edit verbs (`setting.set`,
/// `setting.clear`, `setting.set_at_row`, `setting.clear_at_row`) registered under `core` with
/// power `setting.set`.
#[inline]
pub(super) fn is_setting_value_verb_name(name: &Name) -> bool {
    matches!(
        name.as_str(),
        "setting.set" | "setting.clear" | "setting.set_at_row" | "setting.clear_at_row"
    )
}

pub fn is_setting_value_verb(read: &ReadState, verb: &VerbDecl) -> bool {
    if !is_setting_value_verb_name(&verb.name) || verb.power != SETTING_SET {
        return false;
    }
    let in_verbs = read
        .verbs
        .get(&verb.name)
        .is_some_and(|row| row.owner == CORE && row.entry.decl == *verb);
    let in_tables = read
        .tables
        .verbs
        .declared(&verb.name)
        .is_some_and(|d| d.owner == CORE && d.what.decl == *verb);
    in_verbs && in_tables
}

/// Recognizes a registered claim-setting key by registered ownership and declaration shape, never
/// by suffix alone. Accepts keys regardless of whether their declared/current mark is `Normal` or
/// `Risky`.
pub fn recognize_claim_setting_key(
    tables: &Tables,
    key: &Name,
) -> Option<(ClaimSettingKind, Name)> {
    let decl = tables.keys.get(key)?;
    let owner = tables.keys.owner_of(key)?;
    if *key == MEMORY_SOURCE_LEVELS || *key == MEMORY_CLAIM_ADMISSION {
        if *owner != CORE || !is_valid_core_claim_decl(decl) {
            return None;
        }
        return Some((ClaimSettingKind::CoreVault, owner.clone()));
    }
    if *owner == CORE {
        return None;
    }
    if !tables.pins.iter().any(|pin| pin.name == *owner) {
        return None;
    }
    let rest = key
        .as_str()
        .strip_prefix(owner.as_str())
        .and_then(|s| s.strip_prefix('.'));
    if rest != Some(SOURCE_LEVEL_SUFFIX) {
        return None;
    }
    if !is_valid_pack_source_level_decl(tables, owner, decl) {
        return None;
    }
    Some((ClaimSettingKind::PackSourceRow, owner.clone()))
}

fn is_valid_core_claim_decl(decl: &KeyDecl) -> bool {
    !decl.places.is_empty()
        && decl.row_kinds.is_empty()
        && !decl.admits(PlaceKind::Row)
        && !decl.admits(PlaceKind::PersonAtRow)
}

fn is_valid_pack_source_level_decl(tables: &Tables, owner: &Name, decl: &KeyDecl) -> bool {
    decl.value_type == ValueType::Name
        && decl.default == Value::Name(SOURCE_LEVEL_DEFAULT)
        && matches!(decl.strictest, Value::Name(_))
        && decl.rule == CompareRule::NotComparable
        && decl.sync == Sync::Install
        && decl.places == [PlaceKind::Row]
        && !decl.row_kinds.is_empty()
        && decl
            .row_kinds
            .iter()
            .all(|k| tables.kinds.owner_of(k) == Some(owner))
        && decl.absent.is_none()
        && decl.refuses_work.is_none()
}

fn decode_canonical<T: Serialize + for<'de> Deserialize<'de>>(args: &[u8]) -> Option<T> {
    let (value, rest) = postcard::take_from_bytes::<T>(args).ok()?;
    if !rest.is_empty() {
        return None;
    }
    let canonical = postcard::to_allocvec(&value).ok()?;
    (canonical == args).then_some(value)
}

/// Decodes canonical arguments for one of the four core Setting value-edit verbs.
pub fn decode_edit_target(verb: &Name, args: &[u8]) -> Option<SettingEditTarget> {
    if *verb == SETTING_SET {
        let a: SlotValue = decode_canonical(args)?;
        Some(SettingEditTarget::Set {
            key: a.key,
            place: a.place,
            value: a.value,
        })
    } else if *verb == SETTING_CLEAR {
        let a: SlotWire = decode_canonical(args)?;
        Some(SettingEditTarget::Clear {
            key: a.key,
            place: a.place,
        })
    } else if *verb == SETTING_SET_AT_ROW {
        let a: RowSlotValueWire = decode_canonical(args)?;
        Some(SettingEditTarget::SetAtRow {
            key: a.at.key,
            kind: a.at.kind,
            row: a.at.row,
            person: a.at.person,
            value: a.value,
        })
    } else if *verb == SETTING_CLEAR_AT_ROW {
        let a: RowSlotWire = decode_canonical(args)?;
        Some(SettingEditTarget::ClearAtRow {
            key: a.key,
            kind: a.kind,
            row: a.row,
            person: a.person,
        })
    } else {
        None
    }
}

/// Recognizes a call targeting a registered claim-setting key with matching verb/key shape.
pub fn recognize_call(
    read: &ReadState,
    verb: &VerbDecl,
    args: &[u8],
) -> Option<(ClaimSettingKind, Name, SettingEditTarget)> {
    if !is_setting_value_verb(read, verb) {
        return None;
    }
    recognize_target(read, decode_edit_target(&verb.name, args)?)
}

fn recognize_target(
    read: &ReadState,
    target: SettingEditTarget,
) -> Option<(ClaimSettingKind, Name, SettingEditTarget)> {
    let (kind, owner) = recognize_claim_setting_key(&read.tables, target.key())?;
    let matches_verb = match kind {
        ClaimSettingKind::CoreVault => !target.is_at_row(),
        ClaimSettingKind::PackSourceRow => target.is_at_row(),
    };
    matches_verb.then_some((kind, owner, target))
}

/// Setting gets the same vault, actor and roster evidence at the live door and on
/// replay. A vault without a signed namespace has no signed circle references.
pub fn setting_context(
    folded: &crate::folded::Folded,
    area: Place,
    actor: Option<Id>,
) -> core_setting::ReadContext<'_> {
    let vault = folded
        .vault
        .first()
        .map(|first| core_vault::vault_id_of_first(&first).0);
    core_setting::ReadContext::new(vault, area, actor, &folded.scope)
}

pub(crate) fn check_circle(
    context: &core_setting::ReadContext<'_>,
    keys: &core_setting::KeyTable,
    key: &Name,
    slot: &SettingPlace,
) -> Result<(), Refusal> {
    if !keys.require(key)?.admits(PlaceKind::Circle) || !context.circle_fits(slot) {
        return Err(Refusal::new(
            core_setting::words::PLACE_NOT_ADMITTED,
            "the key has no active circle at this place",
        ));
    }
    Ok(())
}

/// Consulted by `judge_power_of_call` for Setting value-edit calls on recognized claim-setting
/// keys. Preserves the direct path for current holders and unrelated denials for every other key.
#[inline(never)]
pub(super) fn judge_call(
    read: &ReadState,
    verb: &VerbDecl,
    actor: &ProvedActor,
    for_whom: Option<Holder>,
    input: &InputRead,
    ordinary: Result<Power, Refusal>,
) -> Result<Power, Refusal> {
    if !is_setting_value_verb(read, verb) {
        return ordinary;
    }
    let Some(target) = decode_edit_target(&verb.name, &input.args) else {
        return ordinary;
    };
    // Check before the claim-key fast exit: a circle is not necessarily a claim key.
    if let SettingEditTarget::Set { key, place, .. } | SettingEditTarget::Clear { key, place } =
        &target
        && matches!(place, SettingPlace::Circle(_))
    {
        let context = setting_context(&read.folded, input.place, actor.holder().person_id());
        check_circle(&context, &read.tables.keys, key, place)?;
    }
    let Some((kind, key_owner, target)) = recognize_target(read, target) else {
        return ordinary;
    };
    let key = target.key().clone();
    let mark = match mark_of_key(read, &key) {
        Ok(mark) => mark,
        Err(_) => return ordinary,
    };

    match ordinary {
        Ok(mut power) => {
            let direct_key_ok = who_may_change_key(read, actor, &power, &key, mark).is_ok()
                && signed_vault_direct_ok(read, actor, &power, &key, kind, mark);
            if !power.is_proposal_grant() && direct_key_ok {
                return Ok(power);
            }
            let Some(proposer) = authenticated_proposer(read, actor, &power.holders) else {
                return Ok(power);
            };
            let grants = cited_grants(&power.allowed);
            let basis = if power.is_proposal_grant() {
                SettingProposalBasis::ProposalGrant { grants }
            } else {
                SettingProposalBasis::LacksKeyAuthority { grants }
            };
            power.setting_proposal = Some(Box::new(SettingProposalStanding {
                proposer,
                key,
                key_owner,
                kind,
                mark,
                basis,
                target,
            }));
            Ok(power)
        }
        Err(refusal) if refusal.word == core_grant::words::MISSING_POWER => request_only_power(
            read,
            verb,
            actor,
            for_whom,
            &input.place,
            kind,
            key_owner,
            mark,
            target,
        )
        .ok_or(refusal),
        Err(refusal) => Err(refusal),
    }
}

fn needs_vault_reach(read: &ReadState, key: &Name, kind: ClaimSettingKind) -> bool {
    kind == ClaimSettingKind::CoreVault
        && read.folded.rooted
        && read
            .tables
            .keys
            .get(key)
            .is_some_and(|d| d.sync == Sync::Vault)
}

fn holds_direct_set_at_vault(read: &ReadState, holder: &Holder) -> bool {
    let empty = ParentChain::default();
    let Ok(role_table) = role_table_in_force(read, &empty) else {
        return false;
    };
    let Ok(pause_val) = pause_after(read, &empty) else {
        return false;
    };
    let verdict = judge(
        holder,
        &SETTING_SET,
        &Reach::Vault,
        &read.folded.grant,
        &role_table,
        &read.folded.people,
        &empty,
        read.times.authority,
    );
    matches!(
        verdict,
        Verdict::Yes(ref allowed)
            if !proposal_grant::cites_proposal_grant(&read.folded.grant, allowed)
                && not_paused_after(read, allowed, &pause_val).is_ok()
    )
}

/// For a `Sync::Vault` key in a rooted vault, Setting's fold evaluates every signed write against
/// `Reach::Vault`: non-Owner signers need non-proposal `setting.set` at `Reach::Vault` (and, when
/// `Risky`, a `Reach::Vault` Owner Grant naming the key).
fn signed_vault_direct_ok(
    read: &ReadState,
    actor: &ProvedActor,
    power: &Power,
    key: &Name,
    kind: ClaimSettingKind,
    mark: SetBy,
) -> bool {
    if !needs_vault_reach(read, key, kind) || super::proved_owner(read, actor) {
        return true;
    }
    let (grant, people) = (&read.folded.grant, &read.folded.people);
    let empty_chain = ParentChain::default();
    let owner_on_the_way = |h: &Holder| h.as_person().is_some_and(|p| is_owner(p, grant, people));
    let actor_holder = actor.holder();
    let first_is_proved = matches!(
        actor,
        ProvedActor::Carried {
            owner_grade: true,
            ..
        }
    ) && owner_on_the_way(&actor_holder);
    let mut judged: Vec<Holder> = power
        .holders
        .iter()
        .filter(|h| **h != actor_holder && !owner_on_the_way(h))
        .copied()
        .collect();
    if mark == SetBy::Risky {
        if !first_is_proved || judged.is_empty() {
            judged.insert(0, actor_holder);
        }
        judged.iter().all(|h| {
            holds_direct_set_at_vault(read, h)
                && !owner_grants_naming_for_reach(read, h, key, &Reach::Vault, &empty_chain)
                    .is_empty()
        })
    } else {
        if !owner_on_the_way(&actor_holder) {
            judged.insert(0, actor_holder);
        }
        judged.iter().all(|h| holds_direct_set_at_vault(read, h))
    }
}

fn cited_grants(allowed: &Allowed) -> Vec<Id> {
    let mut ids: Vec<Id> = allowed
        .under
        .iter()
        .filter_map(|u| u.basis.grant().map(|g| g.0))
        .collect();
    ids.sort();
    ids.dedup();
    ids
}

#[allow(clippy::too_many_arguments)]
fn request_only_power(
    read: &ReadState,
    verb: &VerbDecl,
    actor: &ProvedActor,
    for_whom: Option<Holder>,
    place: &Place,
    kind: ClaimSettingKind,
    key_owner: Name,
    mark: SetBy,
    target: SettingEditTarget,
) -> Option<Power> {
    let holders = holders_of(actor, for_whom);
    let proposer = authenticated_proposer(read, actor, &holders)?;
    // Request-only standing never lets a non-holder propose on behalf of another person.
    let self_holder = Holder::person(proposer);
    if for_whom.is_some_and(|target_holder| target_holder != self_holder) {
        return None;
    }
    if holders
        .iter()
        .any(|h| !core_machine::pairing::holder_stands(&read.folded.machine, h))
    {
        return None;
    }
    let chain = parent_chain_of(read, place).ok()?;
    let role_table = role_table_in_force(read, &chain).ok()?;
    let pause_val = pause_after(read, &chain).ok()?;
    if !in_scope_at_place(read, &self_holder, place, &chain, &role_table, &pause_val) {
        return None;
    }
    // Check that no live holder on the chain has a paused Grant for `setting.set` at `place`.
    let reach = Reach::At(*place);
    for h in &holders {
        if let Verdict::Yes(a) = judge(
            h,
            &verb.power,
            &reach,
            &read.folded.grant,
            &role_table,
            &read.folded.people,
            &chain,
            read.times.authority,
        ) && not_paused_after(read, &a, &pause_val).is_err()
        {
            return None;
        }
    }
    let allowed = Allowed {
        under: holders
            .iter()
            .copied()
            .map(|holder| Under {
                holder,
                basis: Basis::Itself,
            })
            .collect(),
        line_maxima: BTreeMap::new(),
    };
    let agent = agent_reach_of(read, &holders);
    let key = target.key().clone();
    Some(Power {
        power: verb.power.clone(),
        asked: holders.clone(),
        holders,
        on_the_way: None,
        place: *place,
        reach,
        chain,
        role_table,
        allowed,
        agent,
        proposal_grant: false,
        grant_basis: core_decls::grant::GrantBasis::None,
        act_power_route: None,
        bound_selection: Vec::new(),
        setting_proposal: Some(Box::new(SettingProposalStanding {
            proposer,
            key,
            key_owner,
            kind,
            mark,
            basis: SettingProposalBasis::RequestOnly,
            target,
        })),
        read_own: None,
    })
}

/// Validates that the caller is an authenticated live in-vault human or agent (directly or as the
/// first caller of a carried chain whose other holders all stand in the vault).
fn authenticated_proposer(
    read: &ReadState,
    actor: &ProvedActor,
    holders: &[Holder],
) -> Option<PersonId> {
    let people = &read.folded.people;
    let proposer = match actor {
        ProvedActor::Person(proved) => {
            if !people.is_in(&proved.person)
                || !matches!(
                    people.kind(&proved.person),
                    Some(PersonKind::Human | PersonKind::Agent)
                )
            {
                return None;
            }
            if let ProofKind::Key { key, .. } = proved.kind
                && people.person_of_key(&key) != Some(proved.person)
            {
                return None;
            }
            proved.person
        }
        ProvedActor::Carried { first, .. } => {
            let p = first.as_person()?;
            if !people.is_in(&p)
                || !matches!(people.kind(&p), Some(PersonKind::Human | PersonKind::Agent))
            {
                return None;
            }
            p
        }
        ProvedActor::Invitee { .. } | ProvedActor::Machine(_) | ProvedActor::Pack(_) => {
            return None;
        }
    };
    for h in holders {
        let stands = match h.kind {
            HolderKind::Person => people.is_in(&PersonId(h.id)),
            HolderKind::Pack => read
                .tables
                .pins
                .iter()
                .any(|pin| pack_holder(&pin.name) == *h),
            HolderKind::Machine => core_machine::pairing::holder_stands(&read.folded.machine, h),
        };
        if !stands {
            return None;
        }
    }
    Some(proposer)
}

/// True when `holder` is in-scope at `place`: holds at least one live, non-expired, non-paused
/// standing Grant reaching `place`, or holds a scope sight covering `place`.
fn in_scope_at_place(
    read: &ReadState,
    holder: &Holder,
    place: &Place,
    chain: &ParentChain,
    role_table: &Value,
    pause_val: &Value,
) -> bool {
    let grants = &read.folded.grant;
    let people = &read.folded.people;
    let at = Reach::At(*place);
    let has_grant_at_place = grants.standing_of(holder).into_iter().any(|g| {
        g.kind.ends().is_none_or(|ends| read.times.authority < ends)
            && g.reach.reaches(&at, chain)
            && core_grant::access::paused(
                g,
                core_grant::access::last_use_of(&read.snapshot, &g.id),
                pause_val,
                people,
                read.times.recording,
            )
            .is_ok()
            && delegate_parents_stand_live(read, g, &at, chain, pause_val, |_| true)
    });
    if has_grant_at_place {
        return true;
    }
    match scope_of(read, holder, role_table) {
        Reader::Everything { .. } | Reader::EveryWorld { .. } => true,
        Reader::Value(sv) => sv.sights.iter().any(|s| place.is_inside(&s.place)),
    }
}

/// Write-time GA-2 guard: a claim-setting proposal standing can never commit directly.
pub(super) fn forbid_direct_commit(judged: &Judged) -> Result<(), Refusal> {
    if judged.power.is_setting_proposal() {
        return Err(Refusal::new(
            crate::words::POWER_ENDED,
            "a claim-setting proposal cannot commit under proposal standing; a current holder must accept and commit it",
        ));
    }
    Ok(())
}

/// Builds the Check-in ladder for a claim-setting proposal so that:
/// - Only current holders of this exact key (Owners, plus non-Owner holders who hold non-proposal
///   `setting.set` and, when `Risky`, a standing non-proposal Owner Grant naming the key) may appear;
/// - The proposer, every person on the proposal chain, proposal-grant holders, and the proposer's
///   spawned agent lineage/forks (CK-2) are excluded via `never`;
/// - Live Owners are always reached immediately on rung 0 (alongside any eligible delegated
///   holders when delegated holders exist), so both the Owner and delegated holders can see and
///   accept the ask.
#[allow(clippy::too_many_arguments)]
#[inline(never)]
pub(super) fn ladder_for_proposal(
    read: &ReadState,
    facts: &WaitFacts,
    power: &Power,
    standing: &SettingProposalStanding,
    plan: &AskPlan,
    rows: &ModeRows,
    defaults: &RoleDefaults,
    pays: Option<PersonId>,
    rung_wait: u64,
) -> Result<Ladder, Refusal> {
    let (grant, people, now) = (
        &read.folded.grant,
        &read.folded.people,
        read.times.authority,
    );
    let all_owners = owners(grant, people);
    let raw_holders = super::holders_of_ordinary_answer_power(
        &read.folded,
        &SETTING_SET,
        &facts.act.reach,
        &power.chain,
        now,
        false,
    );
    let vault_chain = ParentChain::default();
    let needs_vault = needs_vault_reach(read, &standing.key, standing.kind);
    let pause_val = pause_after(read, &power.chain)?;

    let mut delegated = Vec::new();
    for p in raw_holders {
        let holder = Holder::person(p);
        let Some(allowed) = super::ordinary_answer_power(
            &read.folded,
            p,
            &SETTING_SET,
            &facts.act.reach,
            &power.chain,
            now,
            None,
            false,
        ) else {
            continue;
        };
        if not_paused_after(read, &allowed, &pause_val).is_err() {
            continue;
        }
        if needs_vault && !is_owner(p, grant, people) && !holds_direct_set_at_vault(read, &holder) {
            continue;
        }
        if standing.mark == SetBy::Risky {
            let has_at_place = !owner_grants_naming_for_reach(
                read,
                &holder,
                &standing.key,
                &facts.act.reach,
                &power.chain,
            )
            .is_empty();
            let has_at_vault = !needs_vault
                || !owner_grants_naming_for_reach(
                    read,
                    &holder,
                    &standing.key,
                    &Reach::Vault,
                    &vault_chain,
                )
                .is_empty();
            if !has_at_place || !has_at_vault {
                continue;
            }
        }
        if let Some(row_key) = standing.target.row_key()
            && !is_owner(p, grant, people)
            && !row_visible_to_holder(read, &holder, &power.role_table, row_key)
        {
            continue;
        }
        delegated.push(p);
    }

    let mut never: BTreeSet<Id> = [facts.actor.person.0, standing.proposer.0]
        .into_iter()
        .collect();
    for h in &power.holders {
        if let Some(p) = h.as_person() {
            never.insert(p.0);
        }
    }
    never.extend(proposal_grant::proposal_holders(grant, &power.allowed));
    never.extend(agent_lineage_and_forks(
        &read.snapshot,
        people,
        standing.proposer,
    ));

    // Evaluate whether each delegated holder could execute this edit without asking (for a Risky
    // key under their named Owner Grant, Card T10 grants `SecurityControlOff`).
    let mut act_for_delegated = facts.act.clone();
    if standing.mark == SetBy::Risky {
        act_for_delegated
            .reaches
            .remove(&core_checkin::GuardedEffect::SecurityControlOff.name());
    }

    let pause_val = pause_after(read, &power.chain).unwrap_or(Value::Absent);
    let mut eligible_delegated = Vec::new();
    let mut candidates = BTreeMap::new();
    for p in delegated.iter().chain(all_owners.iter()).copied() {
        let holder = Holder::person(p);
        let role = super::ordinary_answer_power(
            &read.folded,
            p,
            &SETTING_SET,
            &facts.act.reach,
            &power.chain,
            now,
            None,
            false,
        )
        .filter(|a| not_paused_after(read, a, &pause_val).is_ok())
        .and_then(|a| role_under(read, &a, &holder));
        let is_own = is_owner(p, grant, people);
        let actor = core_checkin::Actor {
            person: p,
            kind: people.kind(&p).unwrap_or(PersonKind::Agent),
            role,
            is_owner: is_own,
        };
        let holds_power = is_own || delegated.contains(&p);
        let cand = Candidate { actor, holds_power };
        if !is_own
            && !never.contains(&p.0)
            && may_answer(&cand, &act_for_delegated, rows, defaults, &power.chain)
        {
            eligible_delegated.push(p);
        }
        candidates.insert(p, cand);
    }

    let no_eligible_holder = || {
        if standing.mark == SetBy::Risky {
            Refusal::new(
                core_setting::words::RISKY_NEEDS_OWNER,
                format!(
                    "no other current holder can approve a proposal for risky key {}",
                    standing.key
                ),
            )
        } else {
            Refusal::new(
                core_grant::words::MISSING_POWER,
                format!(
                    "no other current holder can approve a proposal for key {}",
                    standing.key
                ),
            )
        }
    };

    if plan.to != AskTo::Ladder || pays.is_some() {
        let values = LadderValues {
            spawn_parent: None,
            companion_of: people.companion_of(&standing.proposer),
            seats: None,
            pays,
            holders: eligible_delegated,
            owners: all_owners,
            affected: Vec::new(),
            candidates: &candidates,
        };
        let built = ladder(
            plan.to,
            &values,
            &facts.act,
            &never,
            rows,
            defaults,
            &power.chain,
            rung_wait,
        );
        if built.rungs.is_empty() {
            return Err(no_eligible_holder());
        }
        return Ok(built);
    }

    let eligible_owners: Vec<PersonId> = all_owners
        .into_iter()
        .filter(|p| !never.contains(&p.0))
        .collect();
    if eligible_delegated.is_empty() {
        if eligible_owners.is_empty() {
            return Err(no_eligible_holder());
        }
        return Ok(Ladder {
            rungs: vec![Rung {
                kind: RungKind::Owners,
                people: eligible_owners,
                waits_ms: None,
            }],
            skipped: Vec::new(),
        });
    }
    let mut people_rung0 = eligible_delegated;
    for owner in eligible_owners {
        if !people_rung0.contains(&owner) {
            people_rung0.push(owner);
        }
    }
    Ok(Ladder {
        rungs: vec![Rung {
            kind: RungKind::Holders,
            people: people_rung0,
            waits_ms: None,
        }],
        skipped: Vec::new(),
    })
}

/// CK-2 agent lineage & fork exclusions derived strictly from `run.spawn`: excludes agent
/// ancestors, siblings, and spawned descendants, while never excluding a Human Owner who started
/// an agent.
pub fn agent_lineage_and_forks(
    view: &dyn View,
    people: &core_people::PeoplePart,
    requester: PersonId,
) -> BTreeSet<Id> {
    let mut lineage = BTreeSet::new();
    let mut root = requester.0;
    while let Some(spawn) = core_run::read_spawn_parent(view, root) {
        if people.kind(&PersonId(spawn.parent)) == Some(PersonKind::Agent) {
            if spawn.parent == root || !lineage.insert(spawn.parent) {
                break;
            }
            root = spawn.parent;
        } else {
            break;
        }
    }
    let spawns: Vec<core_run::SpawnParent> = view
        .scan(&core_run::TABLE_SPAWN, &[])
        .into_iter()
        .filter_map(|(_, row)| row.read_in_form::<core_run::SpawnParent>().ok())
        .collect();
    let mut seeds = lineage.clone();
    seeds.insert(requester.0);
    seeds.insert(root);
    loop {
        let mut added = false;
        for spawn in &spawns {
            if seeds.contains(&spawn.parent) && seeds.insert(spawn.agent) {
                added = true;
            }
        }
        if !added {
            break;
        }
    }
    seeds.remove(&requester.0);
    seeds.retain(|id| people.kind(&PersonId(*id)) == Some(PersonKind::Agent));
    lineage.extend(seeds);
    lineage
}

/// Helper: checks whether `holder` currently holds non-proposal direct authority for `key` at
/// `place` (and `Reach::Vault` for `Sync::Vault` keys in a rooted vault). Used at answer & resume
/// time.
pub fn is_current_direct_holder(
    read: &ReadState,
    actor: &ProvedActor,
    verb: &VerbDecl,
    place: &Place,
    key: &Name,
    kind: ClaimSettingKind,
    slot: &SettingPlace,
) -> Result<(), Refusal> {
    if matches!(slot, SettingPlace::Circle(_)) {
        let context = setting_context(&read.folded, *place, actor.holder().person_id());
        check_circle(&context, &read.tables.keys, key, slot)?;
    }
    let power = super::judge_power(read, verb, actor, None, place)?;
    if power.is_proposal_grant() {
        return Err(Refusal::new(
            crate::words::POWER_ENDED,
            "a proposal Grant cannot approve or commit a claim-setting proposal",
        ));
    }
    let mark = mark_of_key(read, key)?;
    let _ = super::may_change_key(read, actor, &power, key)?;
    if needs_vault_reach(read, key, kind) && !super::proved_owner(read, actor) {
        let actor_holder = actor.holder();
        let actor_is_owner = actor_holder
            .as_person()
            .is_some_and(|p| is_owner(p, &read.folded.grant, &read.folded.people));
        if !actor_is_owner && !holds_direct_set_at_vault(read, &actor_holder) {
            return Err(Refusal::new(
                core_grant::words::MISSING_POWER,
                format!("the Vault-synced setting key {key} needs Vault-reach setting.set power"),
            ));
        }
        if mark == SetBy::Risky {
            let empty = ParentChain::default();
            if owner_grants_naming_for_reach(read, &actor_holder, key, &Reach::Vault, &empty)
                .is_empty()
            {
                return Err(Refusal::new(
                    core_setting::words::RISKY_NEEDS_OWNER,
                    format!(
                        "the Vault-synced setting key {key} needs an Owner or a Vault-reach Owner Grant naming it"
                    ),
                ));
            }
        }
    }
    Ok(())
}

/// Helper exposed for `core-gate` tests & validation to check whether a key is a recognized
/// claim-setting key in `tables`.
pub fn is_claim_setting_key(tables: &Tables, key: &Name) -> bool {
    recognize_claim_setting_key(tables, key).is_some()
}

/// Resolves the role (if any) under which `person` holds `setting.set` at `place`.
pub fn answerer_role(read: &ReadState, person: PersonId, place: &Place) -> Option<Name> {
    let chain = parent_chain_of(read, place).ok()?;
    let holder = Holder::person(person);
    let allowed = super::ordinary_answer_power(
        &read.folded,
        person,
        &SETTING_SET,
        &Reach::At(*place),
        &chain,
        read.times.authority,
        None,
        false,
    )?;
    super::not_paused(read, &allowed, &chain)
        .ok()
        .and_then(|()| role_under(read, &allowed, &holder))
}

/// True when `holder` can read `row_key` at `place` under the same Memory / plain-row visibility
/// rule that `setting.set_at_row` and `setting.clear_at_row` enforce at commit time.
pub fn row_visible_to_holder_at(
    read: &ReadState,
    holder: &Holder,
    place: &Place,
    row_key: &RowKey,
) -> bool {
    let Ok(chain) = parent_chain_of(read, place) else {
        return false;
    };
    let Ok(role_table) = role_table_in_force(read, &chain) else {
        return false;
    };
    row_visible_to_holder(read, holder, &role_table, row_key)
}

/// True when `holder` can read `row_key` under the same Memory / plain-row visibility rule that
/// `setting.set_at_row` and `setting.clear_at_row` enforce at commit time.
pub fn row_visible_to_holder(
    read: &ReadState,
    holder: &Holder,
    role_table: &Value,
    row_key: &RowKey,
) -> bool {
    let Some(row) = read.snapshot.get(row_key) else {
        return false;
    };
    let reader = scope_of(read, holder, role_table);
    let mut worlds = BTreeSet::new();
    worlds.insert(row.place.world);
    let scope = reader.value_over(&worlds);
    if row_key.table.is_under(&core_rows::memory::MEMORY) {
        core_memory::read_row(&read.snapshot, &scope, row_key).is_some()
    } else {
        read.tables.kinds.get(&row.kind).is_some_and(|kind| {
            core_memory::plain_row_shown_to(&read.snapshot, kind, row_key, &row, [&scope])
        })
    }
}

/// Checks if a Grant-table entry cites a proposal Grant for `grants`.
pub fn grants_cite_proposal(grants: &GrantPart, allowed: &Allowed) -> bool {
    proposal_grant::cites_proposal_grant(grants, allowed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_pack_api::rows::store::{KindDecl, Shape};
    use core_pack_api::{BodyForm, Declaration, Version};

    fn pack_with_source_level(
        pack_name: &str,
        key_name: &str,
        risky: bool,
        mut tweak: impl FnMut(&mut KeyDecl),
    ) -> Declaration {
        let pack = Name::parse(pack_name).unwrap();
        let kind = Name::parse(&format!("{pack_name}.account")).unwrap();
        let mut d = Declaration::new(pack, Version::new(0, 1, 0));
        d.body = BodyForm::Compiled;
        d.kinds = vec![KindDecl::new(kind.clone(), kind.clone(), Shape::Table)];
        let mut key = KeyDecl::new(
            Name::parse(key_name).unwrap(),
            Value::Name(SOURCE_LEVEL_DEFAULT),
            Value::Name(SOURCE_LEVEL_DEFAULT),
            CompareRule::NotComparable,
        )
        .at(&[PlaceKind::Row])
        .rows_of(&[kind])
        .sync(Sync::Install);
        if risky {
            key = key.risky();
        }
        tweak(&mut key);
        d.keys = vec![key];
        d
    }

    fn core_decl_with_claim_keys(risky: bool) -> Declaration {
        let mut core = Declaration::new(CORE, Version::new(0, 1, 0));
        core.body = BodyForm::Compiled;
        let mut sl = KeyDecl::new(
            MEMORY_SOURCE_LEVELS,
            Value::Map(BTreeMap::new()),
            Value::Map(BTreeMap::new()),
            CompareRule::NotComparable,
        )
        .at(&[PlaceKind::Vault]);
        let mut ca = KeyDecl::new(
            MEMORY_CLAIM_ADMISSION,
            Value::Map(BTreeMap::new()),
            Value::Map(BTreeMap::new()),
            CompareRule::NotComparable,
        )
        .at(&[PlaceKind::Vault]);
        if risky {
            sl = sl.risky();
            ca = ca.risky();
        }
        core.keys = vec![sl, ca];
        core
    }

    #[test]
    fn recognizes_core_and_pack_keys_for_both_normal_and_risky_marks() {
        for risky in [false, true] {
            let core = core_decl_with_claim_keys(risky);
            let pack = pack_with_source_level("mail", "mail.source.level", risky, |_| {});
            let tables = core_pack::put_together(&core, &[pack]).expect("tables build");
            assert_eq!(
                recognize_claim_setting_key(&tables, &MEMORY_SOURCE_LEVELS),
                Some((ClaimSettingKind::CoreVault, CORE))
            );
            assert_eq!(
                recognize_claim_setting_key(&tables, &MEMORY_CLAIM_ADMISSION),
                Some((ClaimSettingKind::CoreVault, CORE))
            );
            assert_eq!(
                recognize_claim_setting_key(&tables, &Name::new("mail.source.level")),
                Some((ClaimSettingKind::PackSourceRow, Name::new("mail")))
            );
        }
    }

    #[test]
    fn rejects_forged_lookalikes_wrong_shapes_and_import_settles() {
        let core = core_decl_with_claim_keys(false);

        // 1. Suffix-only forgery: `evil.fake.source.level` owned by `evil` (not `evil.source.level`).
        let forged_suffix = pack_with_source_level("evil", "evil.fake.source.level", true, |_| {});
        // 2. Wrong default (`trusted` instead of `standard`).
        let wrong_default = pack_with_source_level("baddef", "baddef.source.level", true, |k| {
            k.default = Value::Name(Name::new("trusted"));
        });
        // 3. Wrong value type (Bool like `import.settles`, not Name).
        let mut bad_type = Declaration::new(Name::new("badtype"), Version::new(0, 1, 0));
        bad_type.body = BodyForm::Compiled;
        bad_type.kinds = vec![KindDecl::new(
            Name::new("badtype.acct"),
            Name::new("badtype.acct"),
            Shape::Table,
        )];
        bad_type.keys = vec![
            core_decls::setting::import_settles_key(
                Name::new("badtype.source.level"),
                &[Name::new("badtype.acct")],
            ),
            core_decls::setting::import_settles_key(
                Name::new("badtype.import.settles"),
                &[Name::new("badtype.acct")],
            ),
        ];
        // 4. Wrong place (Vault instead of Row).
        let mut bad_place = Declaration::new(Name::new("badplace"), Version::new(0, 1, 0));
        bad_place.body = BodyForm::Compiled;
        bad_place.keys = vec![
            KeyDecl::new(
                Name::new("badplace.source.level"),
                Value::Name(SOURCE_LEVEL_DEFAULT),
                Value::Name(SOURCE_LEVEL_DEFAULT),
                CompareRule::NotComparable,
            )
            .at(&[PlaceKind::Vault])
            .sync(Sync::Install)
            .risky(),
        ];
        // 5. Unrelated risky key.
        let mut unrelated = Declaration::new(Name::new("other"), Version::new(0, 1, 0));
        unrelated.body = BodyForm::Compiled;
        unrelated.keys = vec![
            KeyDecl::new(
                Name::new("other.risky_switch"),
                Value::Bool(true),
                Value::Bool(true),
                CompareRule::NotComparable,
            )
            .at(&[PlaceKind::Vault])
            .risky(),
        ];

        let tables = core_pack::put_together(
            &core,
            &[forged_suffix, wrong_default, bad_type, bad_place, unrelated],
        )
        .expect("tables build");

        for rejected in [
            "evil.fake.source.level",
            "baddef.source.level",
            "badtype.source.level",
            "badtype.import.settles",
            "badplace.source.level",
            "other.risky_switch",
            "memory.other",
            "nonexistent.source.level",
        ] {
            assert_eq!(
                recognize_claim_setting_key(&tables, &Name::new(rejected)),
                None,
                "{rejected} must NOT be recognized as a claim-setting key"
            );
        }
    }
}
