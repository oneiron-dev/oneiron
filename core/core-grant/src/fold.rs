//! The rules of Grant's own kinds of signed act (step 2, seam 3: "Grant: Grants and pacts"), and
//! Grant's part of the folded state. The Gate folds; each rule is a pure function of the part
//! before, the act, and the values handed down (step 2, 4.1 rule 2). The same rules run on one
//! machine with no root, where the rows are the state ([`crate::rows::apply_on_one_machine`]).

use crate::ends::{EndActMeta, EndCause, Ended, reached_by, reaches_whole};
use crate::judge::{Basis, holds, is_owner_grant, owner_grant_of, owners};
use crate::pass::{Pass, PassEndReason, PassId, pass_of_ask};
use crate::role_table::{RoleTable, powers, roles};
use crate::types::*;
use crate::{GRANT_LIFE, words};
use core_base::fingerprint::Id;
use core_people::{ActDraft, PeoplePart, PersonId, PersonKind, Rooting};
use core_base::register::{Name, Refusal};
use core_rows::scope::{Moment, Place};
use core_scope::ParentChain;
use core_secret::PublicKey;
use core_decls::setting::Value;
use core_vault::{ActId, Ancestry, SignedAct};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// The names of Grant's kinds of signed act.
pub mod act_kinds {
    use core_base::register::Name;
    /// The batch of the first commit: the first Owner and the engine's default Grants.
    pub const FIRST_GRANTS: Name = Name::new("grant.act.first_grants");
    pub const GIVE: Name = Name::new("grant.act.give");
    pub const GIVE_V2: Name = Name::new("grant.act.give_v2");
    pub const CIRCLE: Name = Name::new("grant.act.circle");
    pub const BINDING: Name = Name::new("grant.act.binding");
    pub const LIMIT: Name = Name::new("grant.act.limit");
    pub const MOVE: Name = Name::new("grant.act.move");
    pub const RELEASE: Name = Name::new("grant.act.release");
    pub const DELTA: Name = Name::new("grant.act.delta");
    pub const NARROW: Name = Name::new("grant.act.narrow");
    /// "take back, or give up".
    pub const TAKE_BACK: Name = Name::new("grant.act.take_back");
    /// "this Grant has lapsed": the entry a run-out writes (ARCH-0086 1.6: "A lapse is an entry").
    pub const LAPSE: Name = Name::new("grant.act.lapse");
    pub const OWN_DATA_GIVE: Name = Name::new("grant.act.own_data_give");
    pub const PASS_MAKE: Name = Name::new("grant.act.pass_make");
    pub const PASS_BIND: Name = Name::new("grant.act.pass_bind");
    pub const PASS_SPEND: Name = Name::new("grant.act.pass_spend");
    pub const PASS_TAKE_BACK: Name = Name::new("grant.act.pass_take_back");
    pub const PASS_END: Name = Name::new("grant.act.pass_end");
    pub const PACT_MAKE: Name = Name::new("grant.act.pact_make");
    pub const GUEST_GIVE: Name = Name::new("grant.act.guest_give");
    pub const GUEST_TAKE_BACK: Name = Name::new("grant.act.guest_take_back");
    pub const PACT_END: Name = Name::new("grant.act.pact_end");
    /// The two-Owner moves of a pact (need G52; `crate::pact`).
    pub const PACT_OFFER: Name = Name::new("grant.act.pact_offer");
    pub const PACT_MATCH: Name = Name::new("grant.act.pact_match");
    pub const PACT_NARROW: Name = Name::new("grant.act.pact_narrow");
    pub const PACT_RESIGN: Name = Name::new("grant.act.pact_resign");
    pub const PACT_END_V2: Name = Name::new("grant.act.pact_end_v2");
    /// "approve once" landing on the pass of the ask that was answered: the pass's id is the ask's
    /// ([`crate::pass::pass_of_ask`]), so one ask carries at most one pass (second pass, item 7).
    pub const PASS_MAKE_FOR_ASK: Name = Name::new("grant.act.pass_make_for_ask");
    /// One signed Grant role-power operation over `(role, exact act power, reach, member, observed_basis)`.
    pub const ROLE_POWER_CHANGE: Name = Name::new("grant.act.role_power_change");
}

/// Every kind of signed act whose rule Grant keeps.
pub const ACT_KINDS: &[Name] = &[
    act_kinds::FIRST_GRANTS,
    act_kinds::GIVE,
    act_kinds::GIVE_V2,
    act_kinds::CIRCLE,
    act_kinds::BINDING,
    act_kinds::LIMIT,
    act_kinds::MOVE,
    act_kinds::RELEASE,
    act_kinds::DELTA,
    act_kinds::NARROW,
    act_kinds::TAKE_BACK,
    act_kinds::LAPSE,
    act_kinds::OWN_DATA_GIVE,
    act_kinds::PASS_MAKE,
    act_kinds::PASS_BIND,
    act_kinds::PASS_SPEND,
    act_kinds::PASS_TAKE_BACK,
    act_kinds::PASS_END,
    act_kinds::PACT_MAKE,
    act_kinds::GUEST_GIVE,
    act_kinds::GUEST_TAKE_BACK,
    act_kinds::PACT_END,
    act_kinds::PASS_MAKE_FOR_ASK,
    act_kinds::PACT_OFFER,
    act_kinds::PACT_MATCH,
    act_kinds::PACT_NARROW,
    act_kinds::PACT_RESIGN,
    act_kinds::PACT_END_V2,
    act_kinds::ROLE_POWER_CHANGE,
];

// --- Payloads -----------------------------------------------------------------------------------

/// One line of the engine's default Grants (ARCH-0093 1.5): given by the build, never an Owner.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DefaultLine {
    pub holder: Holder,
    pub role: Option<Name>,
    pub powers: BTreeSet<Name>,
    pub reach: Reach,
}

/// The purpose under which the build's table of default Grants is digested.
pub const PURPOSE_DEFAULT_GRANTS: core_base::fingerprint::Purpose = core_base::fingerprint::Purpose::new("grant.default_grants");

/// The digest of the build's table of default Grants: the id of the table's stored form (DEC-0005:
/// one entity holds the defaults; GR29: one canonical encoding). A reader proves the defaults of
/// the first commit by it (GR2, GR-10).
// PORTED FROM crates/oneiron/src/gate/default_manifest.rs (the defaults as one entity proved by its digest; the old manifest's lines of other notions are theirs).
pub fn default_grants_digest(lines: &[DefaultLine]) -> [u8; 32] {
    let stored = core_rows::form::encode(lines).expect("default lines hold holders, names, sets and reaches, which have a stored form");
    *core_rows::form::pin_of_stored(PURPOSE_DEFAULT_GRANTS, &stored).as_bytes()
}

impl FirstGrants {
    /// The first Grants of a build: the first person, Owner, and the build's default lines with
    /// the digest made from those lines, so the two never differ.
    pub fn of_build(first_person: PersonId, defaults: Vec<DefaultLine>) -> FirstGrants {
        let build_table = default_grants_digest(&defaults);
        FirstGrants { first_person, defaults, build_table }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FirstGrants {
    /// The first person, who is Owner of the vault.
    pub first_person: PersonId,
    pub defaults: Vec<DefaultLine>,
    /// The digest of the build's table of default Grants, by which a reader proves them.
    pub build_table: [u8; 32],
}

/// The input form of `grant.give` is the seam's (a pack's body builds it for a nested call): defined once there.
pub use core_decls::grant::Give;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Narrow {
    pub grant: GrantId,
    pub at: Reach,
    pub removes: BTreeSet<Name>,
    /// New, lower maxima on lines (or a maximum where there was none).
    pub lower_maxima: BTreeMap<Id, u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TakeBack {
    pub grant: GrantId,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lapse {
    pub grant: GrantId,
}

/// A person's own yes over their own data; the giver is the signer, who is the person the data
/// is about.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OwnDataGive {
    pub holder: Holder,
    pub powers: BTreeSet<Name>,
    pub reach: Reach,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PassMake {
    pub holder: Holder,
    pub power: Name,
    pub reach: Reach,
    pub effect: Id,
    pub machine: Id,
    pub ends: Option<Moment>,
    pub fork: Option<Id>,
}

/// The pass of an answered ask: the same fields as [`PassMake`], and the ask whose go it carries.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PassMakeForAsk {
    pub ask: Id,
    pub make: PassMake,
}

/// A bind or a spend of a pass, by the Gate on the admitting machine.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PassUse {
    pub pass: PassId,
    pub act: Id,
    pub machine: Id,
}

impl PassUse {
    /// The bind or the spend of the pass that carries an ask's go: the ask's id is the value the
    /// Gate holds, and the pass is found from it ([`crate::pass::pass_of_ask`]).
    pub fn for_ask(ask: Id, act: Id, machine: Id) -> PassUse {
        PassUse { pass: pass_of_ask(ask), act, machine }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PassTakeBack {
    pub pass: PassId,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PassEnd {
    pub pass: PassId,
    pub reason: PassEndReason,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PactMake {
    pub peer_vault: Id,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GuestGive {
    pub pact: PactId,
    pub guest: Id,
    pub powers: BTreeSet<GuestPower>,
    pub place: Place,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GuestTakeBack {
    pub pact: PactId,
    pub grant: GrantId,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PactEnd {
    pub pact: PactId,
}

/// Encodes a payload for a signed act of one of Grant's kinds.
pub fn payload<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("a payload of plain data encodes")
}

// --- The part -----------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Entry {
    pub(crate) grant: Grant,
    pub(crate) state: GrantState,
    /// The signed act that gave (or last widened) it; `None` on one machine with no root.
    pub(crate) given_by: Option<ActId>,
    /// The act that started it: its first give (as Machine's part keeps for a machine, VA-11).
    pub(crate) started_by: Option<ActId>,
    /// The act that ended it: a take-back (also one that voided it, GR-3) or a lapse.
    pub(crate) ended_by: Option<ActId>,
    /// How it ended (taken back, given up, ran out, reached by another end).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) cause: Option<EndCause>,
    /// Every accepted end of the Grant on a rooted vault, by its act, with how it ended the Grant:
    /// two ends of one moment are both kept, as the lowerings are, so the entry is the same in
    /// whichever order the fold met them (card T2). `ended_by` and `cause` are its first, in the
    /// order of the acts' ids.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) ends: BTreeMap<ActId, EndCause>,
    /// The act of each narrowing, in the order of `grant.narrowings` (`None` on one machine): a
    /// narrowing reaches the acts it had not seen (card T2).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) narrowed_by: Vec<Option<ActId>>,
    /// Each accepted narrowing that lowered or added a maximum on a line: its act (`None` on one
    /// machine) and the maximum it set on each such line, in the order of the acts' ids, so the
    /// entry is the same in whichever order the fold met them. A lowering reaches only the acts it
    /// had not seen, as a narrowing does (card T2).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) lowered_by: Vec<(Option<ActId>, BTreeMap<Id, u64>)>,
    /// The maxima the Grant carried before its first lowering; read only while `lowered_by` holds one.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) maxima_given: BTreeMap<Id, u64>,
    /// The lowerings and the given maxima of the Grant before each widening, in the order of
    /// `widenings`: an act that had not seen a widening is judged under the Grant before it, and a
    /// lowering of that Grant still reaches only the acts it had not seen.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) lowered_before: Vec<(Lowerings, BTreeMap<Id, u64>)>,
    /// Each widening's act and the Grant as it stood before it, oldest first: "a grant
    /// authorizes only its own causal descendants" (ARCH-0040 `#vault-authority`), so an act that
    /// did not know of a widening is judged under the Grant before it.
    pub(crate) widenings: Vec<(ActId, Grant)>,
    /// Only on one machine: the authority times of explicit opening keys. Never used to
    /// decide standing. A rooted vault has the acts themselves instead.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) unsigned_since: BTreeMap<Name, Moment>,
}

/// Each lowering's act and the maximum it set on each line, in the order of the acts' ids.
pub(crate) type Lowerings = Vec<(Option<ActId>, BTreeMap<Id, u64>)>;

/// The maxima a Grant was `given`, and on each line the least that a lowering for which `applies`
/// says yes set. The minimum does not depend on the order the lowerings were folded in.
pub(crate) fn maxima_of(given: &BTreeMap<Id, u64>, lowered: &Lowerings, applies: impl Fn(&Option<ActId>) -> bool) -> BTreeMap<Id, u64> {
    let mut out = given.clone();
    for (_, set) in lowered.iter().filter(|(by, _)| applies(by)) {
        merge_min(&mut out, set.clone());
    }
    out
}

/// True when `x` is one of `parents` or among their ancestors.
pub(crate) fn saw(parents: &[ActId], ancestry: &Ancestry, x: &ActId) -> bool {
    parents.contains(x) || parents.iter().any(|p| ancestry.is_ancestor(x, p))
}

impl Entry {
    /// Records an accepted end: its act (on a rooted vault) and its cause. `ended_by` and `cause`
    /// become the first end in the order of the acts' ids; on one machine, the first met.
    pub(crate) fn record_end(&mut self, by: Option<ActId>, cause: EndCause) {
        match by {
            Some(act) => {
                self.ends.insert(act, cause);
                let (first, how) = self.ends.first_key_value().map(|(a, c)| (*a, *c)).expect("an end was just kept");
                (self.ended_by, self.cause) = (Some(first), Some(how));
            }
            None => {
                self.ended_by = self.ended_by.or(by);
                self.cause = self.cause.or(Some(cause));
            }
        }
    }

    /// True when the Grant is ended only by take-backs (no lapse) that an act knowing `knows` had
    /// not seen: an end of its own moment, which that act still reaches or joins (card T2).
    pub(crate) fn ended_only_unseen(&self, knows: impl Fn(&ActId) -> bool) -> bool {
        self.state == GrantState::Ended
            && !self.ends.is_empty()
            && self.ends.iter().all(|(act, cause)| *cause != EndCause::RanOut && !knows(act))
    }

    /// The Grant's maxima on lines with only the lowerings for which `applies` says yes (by the
    /// lowering's act).
    pub(crate) fn maxima_with(&self, applies: impl Fn(&Option<ActId>) -> bool) -> BTreeMap<Id, u64> {
        if self.lowered_by.is_empty() {
            return self.grant.line_maxima.clone();
        }
        maxima_of(&self.maxima_given, &self.lowered_by, applies)
    }

    /// Machine's rule (`MachinePart::stood_at`), for a Grant: standing, no end of it held here,
    /// and the act that started it is among the act's ancestors. A Grant with no start act (rows
    /// of one machine) stood.
    // TRIAL[join-t2-gate]: this is the one-pass reading (only the ends folded before the act); card T2's judgement is `ends::stands_for` with the proved ends, and the Gate's fold moves to `judge_act` when it makes its two passes.
    pub(crate) fn stood_at(&self, parents: &[ActId], ancestry: &Ancestry) -> bool {
        self.state == GrantState::Standing
            && self.ended_by.is_none()
            && self.started_by.is_none_or(|start| saw(parents, ancestry, &start))
    }
}

/// Talk read power carried by an admitted agent's automatic house-room Grant.
pub const HOUSE_ROOM_TALK_READ: Name = Name::new("talk.read.room");
/// Talk post power carried by an admitted agent's automatic house-room Grant.
pub const HOUSE_ROOM_TALK_POST: Name = Name::new("talk.turn.post");

/// Deterministic Grant id for an admitted agent's automatic role-free house-room Talk Grant.
pub fn house_room_talk_grant_id(agent: PersonId, house_room: Id) -> GrantId {
    GrantId::of(&[b"house_room.talk", &agent.0.to_stored(), &house_room.to_stored()])
}

fn house_room_grant_table() -> [u8; 32] {
    *core_rows::form::pin_of_stored(PURPOSE_DEFAULT_GRANTS, b"house_room.talk").as_bytes()
}

fn grant_narrows_power_at(g: &Grant, place: &Place, power: &Name) -> bool {
    g.narrowings.iter().any(|n| {
        n.removes.contains(power)
            && match &n.at {
                Reach::Vault => true,
                Reach::At(outer) => place.is_inside(outer),
            }
    })
}

/// Grant's part of the folded state: every Grant given (ended ones stay, so a second take-back
/// writes nothing, GR-6), by holder; a person's own yeses; the passes; the pacts with their guest
/// Grants, apart. Filled only by [`fold_act`] or, with no root, from rows.
#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct GrantPart {
    pub(crate) grants: BTreeMap<GrantId, Entry>,
    pub(crate) by_holder: BTreeMap<Holder, BTreeSet<GrantId>>,
    pub(crate) own_data: BTreeMap<GrantId, (OwnDataGrant, GrantState)>,
    pub(crate) passes: BTreeMap<PassId, Pass>,
    pub(crate) pacts: BTreeMap<PactId, Pact>,
    /// Each take-back's act and the Grant it ended, by holder (GR-3).
    pub(crate) take_backs: BTreeMap<Holder, Vec<(ActId, GrantId)>>,
    /// One signed body can end many Grants, including gives folded after the end.
    /// Keep its display facts once, independently of which end each entry selects.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) end_acts: BTreeMap<ActId, EndActMeta>,
    pub(crate) first_done: bool,
    #[serde(default)]
    pub(crate) circles: crate::circles::CircleBook,
    #[serde(skip)]
    pub(crate) policy: crate::access::Policy,
    /// Derived from a counted end; not an ambient switch for the next removal.
    #[serde(skip)]
    zero_owners_authorized: bool,
    /// Imported base role table from `grant.role_scope` (retaining custom rows/removals, stripped
    /// of any privileged `x.power.y` act powers so a live Setting never votes on act powers).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) imported_role_table: Option<RoleTable>,
    /// Grant-owned per-cell role power edits (`RolePowerChange` at Vault or Project reach).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) role_powers: BTreeMap<crate::act_power::RolePowerCell, crate::act_power::RolePowerHistory>,
    /// Translated revocable vault Grant sources derived from settled `true` historical risky
    /// `<first>.owner_open.<rest>` slots.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) legacy_openings: BTreeMap<GrantId, crate::act_power::LegacyOpeningEntry>,
    /// Permanent record of consumed/taken-back legacy opening source ids so they never revive.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) legacy_take_backs: BTreeMap<GrantId, crate::act_power::LegacyEndRecord>,
    /// Translated act powers (`x.power.y`) on standing Grants with live Owner-parented
    /// `setting.key.<K>` powers (keyed by that same Grant's id).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) translated_grants: BTreeMap<GrantId, BTreeMap<Name, crate::act_power::TranslatedGrantPower>>,
    /// Derived standing role-free Talk Grants for agents currently on the house room's roster.
    /// Recomputed deterministically from `(people, scope)` and never persisted as `grant.grant` rows.
    #[serde(skip)]
    pub(crate) house_room_grants: BTreeMap<GrantId, Grant>,
    #[serde(skip)]
    pub(crate) house_room_by_holder: BTreeMap<Holder, GrantId>,
}

impl GrantPart {
    pub fn note_zero_owners(&mut self, authorized: bool) {
        self.zero_owners_authorized = authorized;
    }

    pub fn allows_zero_owners(&self) -> bool {
        self.zero_owners_authorized
    }

    /// True when `id` is a derived automatic house-room Talk Grant rather than a persisted Grant.
    pub fn is_house_room_grant(&self, id: &GrantId) -> bool {
        self.house_room_grants.contains_key(id)
    }

    /// True when the persisted portion of two Grant parts (excluding derived house-room Grants)
    /// is identical.
    pub fn stored_eq(&self, other: &Self) -> bool {
        self.grants == other.grants
            && self.by_holder == other.by_holder
            && self.own_data == other.own_data
            && self.passes == other.passes
            && self.pacts == other.pacts
            && self.take_backs == other.take_backs
            && self.first_done == other.first_done
            && self.circles == other.circles
            && self.imported_role_table == other.imported_role_table
            && self.role_powers == other.role_powers
            && self.legacy_openings == other.legacy_openings
            && self.legacy_take_backs == other.legacy_take_backs
            && self.translated_grants == other.translated_grants
    }

    /// Recomputes derived standing role-free Talk Grants at `house_room` for `members`.
    ///
    /// Agents who already hold an explicit standing role-free Ordinary Grant covering both Talk
    /// powers at exact `At(house_place)` are skipped so no duplicate standing root Grant is minted.
    pub fn sync_house_room_grants(&mut self, house_room: Option<(Id, Place)>, members: &[PersonId]) {
        self.house_room_grants.clear();
        self.house_room_by_holder.clear();
        let Some((room_id, house_place)) = house_room else {
            return;
        };
        let table = house_room_grant_table();
        let powers: BTreeSet<Name> = [HOUSE_ROOM_TALK_READ, HOUSE_ROOM_TALK_POST]
            .into_iter()
            .collect();
        for &agent in members {
            let holder = Holder::person(agent);
            let covered = self.by_holder.get(&holder).into_iter().flatten().any(|gid| {
                self.stands_with_parents(gid)
                    && self.grants.get(gid).is_some_and(|e| {
                        let g = &e.grant;
                        g.role.is_none()
                            && g.kind == GrantKind::Ordinary
                            && g.reach == Reach::At(house_place)
                            && g.powers.contains(&HOUSE_ROOM_TALK_READ)
                            && g.powers.contains(&HOUSE_ROOM_TALK_POST)
                            && !grant_narrows_power_at(g, &house_place, &HOUSE_ROOM_TALK_READ)
                            && !grant_narrows_power_at(g, &house_place, &HOUSE_ROOM_TALK_POST)
                    })
            });
            if covered {
                continue;
            }
            let id = house_room_talk_grant_id(agent, room_id);
            let grant = Grant::new(
                id,
                holder,
                None,
                powers.clone(),
                Reach::At(house_place),
                Giver::Build { table },
                None,
                GrantKind::Ordinary,
            );
            self.house_room_grants.insert(id, grant);
            self.house_room_by_holder.insert(holder, id);
        }
    }

    /// A Grant and its standing.
    pub fn grant(&self, id: &GrantId) -> Option<(&Grant, GrantState)> {
        self.grants
            .get(id)
            .map(|e| (&e.grant, e.state))
            .or_else(|| self.house_room_grants.get(id).map(|g| (g, GrantState::Standing)))
    }
    /// The standing Grants of a holder, explicit Grants in id order followed by any derived
    /// automatic house-room Talk Grant (so an explicit role Grant at a narrower place is never
    /// shadowed by the role-free house-room Grant during Check-in evaluation).
    ///
    /// A Delegate's Grant whose parent Grant has ended has no standing: it is met with its parent
    /// at each use, so the stored state says what the judgement on use says.
    pub fn standing_of(&self, holder: &Holder) -> Vec<&Grant> {
        let mut out: Vec<&Grant> = self
            .by_holder
            .get(holder)
            .into_iter()
            .flatten()
            .filter(|id| self.stands_with_parents(id))
            .filter_map(|id| self.grants.get(id))
            .map(|e| &e.grant)
            .collect();
        if let Some(gid) = self.house_room_by_holder.get(holder)
            && let Some(g) = self.house_room_grants.get(gid)
        {
            out.push(g);
        }
        out
    }
    /// Every Grant of a holder, standing or ended, explicit Grants in id order followed by any
    /// derived automatic house-room Talk Grant.
    pub(crate) fn all_of(&self, holder: &Holder) -> Vec<&Grant> {
        let mut out: Vec<&Grant> = self
            .by_holder
            .get(holder)
            .into_iter()
            .flatten()
            .filter_map(|id| self.grants.get(id))
            .map(|e| &e.grant)
            .collect();
        if let Some(gid) = self.house_room_by_holder.get(holder)
            && let Some(g) = self.house_room_grants.get(gid)
        {
            out.push(g);
        }
        out
    }
    /// Standing, and for a Delegate's Grant, its chain of parents standing too.
    fn stands_with_parents(&self, id: &GrantId) -> bool {
        let mut walk = crate::judge::Walk::new(self);
        let mut id = *id;
        loop {
            let Some(e) = self.grants.get(&id) else {
                return false;
            };
            if e.state != GrantState::Standing {
                return false;
            }
            let parent = if e.grant.kind.is_delegate() {
                e.grant.parent
            } else {
                self.bound_parent(id)
            };
            let Some(parent) = parent else {
                return !e.grant.kind.is_delegate();
            };
            if !walk.step(id) {
                return false;
            }
            id = parent;
        }
    }
    pub(crate) fn remember_end(&mut self, by: Option<ActId>, meta: Option<EndActMeta>) {
        if let Some((id, meta)) = by.zip(meta) {
            self.end_acts.insert(id, meta);
        }
    }

    /// How a Grant ended, and by which act; `None` while it stands (or for no such Grant).
    pub fn end_of(&self, id: &GrantId) -> Option<Ended> {
        let ended = |by: Option<ActId>, cause: Option<EndCause>| Ended {
            by,
            cause: cause.unwrap_or(EndCause::TakenBack),
            meta: by.and_then(|act| self.end_acts.get(&act).copied()),
        };
        if let Some(e) = self.grants.get(id) {
            return (e.state == GrantState::Ended).then(|| ended(e.ended_by, e.cause));
        }
        if let Some(e) = self.legacy_openings.get(id) {
            return (e.grant.state == GrantState::Ended).then(|| ended(e.ended_by, e.cause));
        }
        self.legacy_take_backs.get(id).map(|r| ended(r.ended_by, r.cause))
    }
    /// Every Grant with its standing, explicit Grants in id order followed by derived house-room Grants.
    pub fn all(&self) -> impl Iterator<Item = (&Grant, GrantState)> {
        self.grants
            .values()
            .map(|e| (&e.grant, e.state))
            .chain(self.house_room_grants.values().map(|g| (g, GrantState::Standing)))
    }
    pub fn own_data_grant(&self, id: &GrantId) -> Option<(&OwnDataGrant, GrantState)> {
        self.own_data.get(id).map(|(g, s)| (g, *s))
    }
    pub fn pass(&self, id: &PassId) -> Option<&Pass> {
        self.passes.get(id)
    }
    pub fn pact(&self, id: &PactId) -> Option<&Pact> {
        self.pacts.get(id)
    }
    /// Every pact, in id order.
    pub fn pacts(&self) -> impl Iterator<Item = &Pact> {
        self.pacts.values()
    }
    /// The scoped read of one pact ([`crate::pact::view`], need G52): its own record, nothing else of the vault.
    pub fn pact_view(&self, id: &PactId) -> Option<core_decls::grant::PactView> {
        self.pacts.get(id).map(crate::pact::view)
    }
    /// The pass that carries an ask's go, if one was made ([`crate::pass::pass_of_ask`]).
    pub fn pass_of_ask(&self, ask: Id) -> Option<&Pass> {
        self.passes.get(&pass_of_ask(ask))
    }
    /// The act that started a Grant and the act that ended it (as Machine's `standing_acts`).
    pub fn standing_acts(&self, grant: &GrantId) -> (Option<ActId>, Option<ActId>) {
        self.grants.get(grant).map(|e| (e.started_by, e.ended_by)).unwrap_or((None, None))
    }
    /// Whether a Grant stood when an act with these parents was written (VA-11): it is standing,
    /// no end of it is held here, and the act that started it is among the act's ancestors.
    pub fn stood_at(&self, grant: &GrantId, parents: &[ActId], ancestry: &Ancestry) -> bool {
        self.grants.get(grant).is_some_and(|e| e.stood_at(parents, ancestry))
    }

    /// A new Grant: its give is the act that starts it.
    pub(crate) fn insert(
        &mut self,
        grant: Grant,
        state: GrantState,
        given_by: Option<ActId>,
    ) -> &mut Entry {
        self.by_holder.entry(grant.holder).or_default().insert(grant.id);
        let entry = Entry {
            grant,
            state,
            given_by,
            started_by: given_by,
            ended_by: None,
            ends: BTreeMap::new(),
            cause: None,
            narrowed_by: Vec::new(),
            lowered_by: Vec::new(),
            maxima_given: BTreeMap::new(),
            lowered_before: Vec::new(),
            widenings: Vec::new(),
            unsigned_since: BTreeMap::new(),
        };
        self.grants.entry(entry.grant.id).insert_entry(entry).into_mut()
    }
}

/// Explicit opening names, in key order, paired with the verb to check. The Gate still
/// checks registration, and only Owner access decides whether the Grant opens that verb.
pub fn opening_names(grant: &Grant) -> impl Iterator<Item = (Name, Name)> {
    crate::judge::setting_keys_named(grant).into_iter().filter_map(|key| {
        let (first, tail) = key.as_str().split_once('.')?;
        let rest = tail.strip_prefix("owner_open.")?;
        let verb = Name::parse(&format!("{first}.{rest}")).ok()?;
        Some((key, verb))
    })
}

impl crate::judge::OwnerAccessIn<'_> {
    /// Test one named edge before the least-id tie break. Give the live judge exactly
    /// this candidate and its actual parent: the only possible proof of the giver's
    /// ownership. Neither direct access nor an open Setting can stand in for this edge.
    pub fn named_candidate(
        &self,
        id: GrantId,
        last_use_of: impl Fn(&GrantId) -> Option<Moment>,
    ) -> bool {
        let Some((grant, state)) = self.grants.grant(&id) else {
            return false;
        };
        let Some((parent, standing)) = grant.parent.and_then(|p| self.grants.grant(&p)) else {
            return false;
        };
        let mut pair = GrantPart::default();
        pair.insert(grant.clone(), state, None);
        pair.insert(parent.clone(), standing, None);
        let input = crate::judge::OwnerAccessIn {
            grants: &pair,
            direct_eligible: false,
            setting_open: false,
            ..*self
        };
        matches!(
            crate::judge::owner_access(&input, last_use_of),
            crate::judge::OwnerAccess::Named { grant, .. } if grant == id
        )
    }
}

/// A widening can keep a key, introduce one, or restore one removed everywhere. A
/// replacement under another giver or another parent starts a new edge too.
pub(crate) fn kept_opening(before: &Grant, now: &Grant, key: &Name, chain: &ParentChain) -> bool {
    let Some(power) = crate::judge::setting_key_power(key) else {
        return false;
    };
    before.giver == now.giver
        && before.parent == now.parent
        && before.powers.contains(&power)
        && !before.narrowings.iter().any(|n| {
            n.removes.contains(&power) && n.at.reaches(&before.reach, chain)
        })
}

impl GrantPart {
    /// Time of the give introducing this key, using only accepted versions. Walk back
    /// through widenings that kept it, not through all give attempts in the log.
    pub fn opening_since(
        &self,
        id: &GrantId,
        key: &Name,
        chain: &ParentChain,
        act_time: impl FnOnce(ActId) -> Option<Moment>,
    ) -> Option<Moment> {
        let entry = self.grants.get(id)?;
        let Some(start) = self.standing_acts(id).0 else {
            return entry.unsigned_since.get(key).copied();
        };
        let added = entry.widenings.iter().rev().find(|(_, before)| {
            !kept_opening(before, &entry.grant, key, chain)
        });
        act_time(added.map_or(start, |(act, _)| *act))
    }
}

/// What the rule knows of the act's history, to tell an act that knew of a take-back from one made
/// without knowing of it (GR-3; VA-11).
#[derive(Clone, Copy)]
pub(crate) enum History<'a> {
    /// One machine, one order: every earlier act is known.
    Linear,
    /// Every act this act was written after, as Vault's frame holds them.
    Ancestors(&'a BTreeSet<ActId>),
}

impl History<'_> {
    pub(crate) fn knows(&self, act: &ActId) -> bool {
        match self {
            History::Linear => true,
            History::Ancestors(known) => known.contains(act),
        }
    }
}

/// One act as a rule meets it, from either carrier.
pub(crate) struct Decided<'a> {
    /// The person the act counts for, if any (for a row on one machine, the proved caller).
    pub(crate) signer: Option<PersonId>,
    /// Why the act counts for nobody, when `signer` is `None` and a rule needs a signer.
    pub(crate) unsigned: Option<Refusal>,
    /// The act's id (rooted) or the receipt's id (one machine): the seed of every id the act makes.
    pub(crate) seed: Id,
    pub(crate) act_id: Option<ActId>,
    pub(crate) at: Moment,
    pub(crate) history: History<'a>,
    /// Vault's: the person who holds the root, when the Gate hands it (ruling 8 of the flags: of
    /// two Owners who remove each other at one moment, the holder of the root stays).
    pub(crate) root_holder: Option<PersonId>,
    /// People's: whether the signer's proof stands for an Owner's OWNING ([`SignerProves::carries_owning`]).
    pub(crate) owning: bool,
}

/// Folds one signed act of Grant's kinds into the part. On a refusal the part is unchanged and the
/// act counts for nothing.
///
/// Handed down: People's part (who is in, which key speaks for whom), the role table in force (the
/// value of [`crate::KEY_ROLE_TABLE`]), the chain of parents of the act's place (ask
/// [`place_of_act`] which place), and `history`: every act this act was written after.
///
/// It is not handed how the vault is rooted, so an act signed by our host's key counts for nobody
/// here (`grant.signer_unknown`), as in the first pass; [`fold_act_handed`] is the same fold with
/// our host's stand-in.
// TRIAL[grant-4]: GR-3 cannot be decided without the act's ancestry; the fold is handed one more value, `history`, that the brief's signature does not name.
pub fn fold_act(
    part: &mut GrantPart,
    act: &SignedAct,
    people: &PeoplePart,
    role_table: &Value,
    parents: &ParentChain,
    history: &BTreeSet<ActId>,
) -> Result<(), Refusal> {
    let signer = signers_own_act(act, people.person_of_key(&act.body.signer).ok_or_else(signer_unknown));
    fold_signed(part, act, signer, key_carries_owning(people, &act.body.signer), people, role_table, parents, history, None)
}

/// For the two folds that read the signer alone ([`fold_act`], [`fold_act_handed`]): an act made
/// FOR another person than the one the signer speaks for is nobody's there (People's answer for
/// it goes through [`fold_act_proved`]).
fn signers_own_act(act: &SignedAct, signer: Result<PersonId, Refusal>) -> Result<PersonId, Refusal> {
    signer.and_then(|person| if act.body.actor.is_some_and(|actor| actor != person.0) { Err(signer_unknown()) } else { Ok(person) })
}

/// Whether the key that signed carries an OWNING act, for the two folds that are handed no answer
/// of People's: a key the roster records carries it only when it is an owner key and not limited
/// ([`core_people::SignerProves::owner_grade`]'s rule). A key with no record (a part read from the
/// rows of one machine; our host's key, which [`person_signing`] judges) is not narrowed here.
fn key_carries_owning(people: &PeoplePart, key: &PublicKey) -> bool {
    people.key_record(key).is_none_or(|r| r.owner_grade && !r.limited)
}

/// The values the Gate hands to [`fold_act_handed`]: those of [`fold_act`], and how the vault is
/// rooted. Each field says whose it is.
#[derive(Clone, Copy, Debug)]
pub struct Handed<'a> {
    /// People's: who is in, which key speaks for whom, whether an owner key was ever bound
    /// (`PeoplePart::owner_key_required`), who the first person is.
    pub people: &'a PeoplePart,
    /// Setting's: the value of [`crate::KEY_ROLE_TABLE`] in force.
    pub role_table: &'a Value,
    /// Project's: the chain of parents of the act's place ([`place_of_act`] says which place).
    pub chain: &'a ParentChain,
    /// Vault's: every act this act was written after (GR-3).
    pub history: &'a BTreeSet<ActId>,
    /// Vault's, in People's form: how the vault is rooted; on our host, our host's key.
    pub rooting: Rooting,
}

/// [`fold_act`] with our host's stand-in (second pass, item 1): on a vault rooted by our host,
/// while the vault holds no owner key, an act signed by our host's key counts as the first
/// person's, if that person is in and an Owner; once an owner key exists such an act is refused
/// (`grant.owner_key_required`). See [`person_signing`]. In every other case it folds exactly as
/// [`fold_act`].
// Grant's own rules (the giver holds what is given, the maker of a pass holds its power) judge on the part as the act's own ancestors knew it (`GrantPart::as_known`), carried by `history`.
pub fn fold_act_handed(part: &mut GrantPart, act: &SignedAct, handed: &Handed<'_>) -> Result<(), Refusal> {
    let signer = signers_own_act(act, person_signing(part, handed.people, &handed.rooting, &act.body.signer));
    fold_signed(part, act, signer, key_carries_owning(handed.people, &act.body.signer), handed.people, handed.role_table, handed.chain, handed.history, None)
}

/// The person an act signed by `key` counts for (DESIGN.md 3.6; step 2, 4.5 start B).
///
/// - A key bound to a person who is in speaks for that person.
/// - Our host's key, on a vault it roots, speaks for the first person, and for nobody else,
///   while no owner key was ever bound (or the owner switched back to web sign-in): "On a hosted
///   vault with no owner key the managed node's word is the owner's for every act except making a
///   proof. This is ruled." (ARCH-0095 3, item 3; CARRIER-HOSTED-WEB-ACTS = C: "With no owner key
///   enrolled the managed node is that proof; once a key exists it is the only one"). It never
///   speaks as itself: "the operator root acts as nobody inside a customer's vault" (identity hub
///   `#cloud-agent-recovery`), so what it signs is the first person's act, with the first person
///   as giver, and only while that person is an Owner ("the managed node stands for him there",
///   ARCH-0086 1.6). None of Grant's kinds makes a proof (a key an owner key, a machine the
///   owner's, a machine named for an agent: ARCH-0095 1.2), so the stand-in covers all of them.
/// - Any other key speaks for nobody (`grant.signer_unknown`).
// TRIAL[join-people-proof]: the trial's own rule (our host's key is the first person's) stays until People answers "whom does this signer prove, at these parents" (card T23); the Gate then hands that answer to `fold_act_proved` and this function goes.
pub fn person_signing(part: &GrantPart, people: &PeoplePart, rooting: &Rooting, key: &PublicKey) -> Result<PersonId, Refusal> {
    if let Some(person) = people.person_of_key(key) {
        return Ok(person);
    }
    let Rooting::Hosted { host } = rooting else { return Err(signer_unknown()) };
    if host != key {
        return Err(signer_unknown());
    }
    // People's ratchet (DEC-0005 `#last-owner-key`): once an owner key was bound, removing keys
    // never falls back to our host, unless the owner switched back to web sign-in with a key.
    // TRIAL[grant-19]: "the owner holds no key yet" has two carriers, People's `owner_key_required` (with the switch back) and Vault's `RootState::RootedNoOwnerKey` (moved by the Gate); Grant reads People's.
    if people.owner_key_required() {
        return Err(refuse(words::OWNER_KEY_REQUIRED, "the vault holds an owner key: our host's word no longer stands for the Owner"));
    }
    match people.first_person() {
        Some(first) if owner_grant_of(first, part, people).is_some() => Ok(first),
        _ => Err(refuse(words::HOST_STANDS_FOR_NOBODY, "our host stands only for the first person, while that person is in and an Owner")),
    }
}

/// How People proved the actor of a signed act (card T23): People's own value, under the name the
/// Gate's fold still maps to.
// TRIAL[join-people-proof]: the old name goes when the Gate's fold makes Grant's value with `SignerProves::of`.
pub use core_people::HowProved as ProvedBy;

/// People's one answer for every notion (card T23), as Grant's fold takes it: whom this signer
/// proves, at the act's parents, with the refusal that says why when it proves nobody.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SignerProves {
    /// The signer proves this person, the act's actor. The act counts for everything the actor's
    /// Grants cover, however the actor was proved: a key of their own, their kit, or the word of a
    /// machine that signs people in. `owner_grade` is People's own fact
    /// (`core_people::SignerProves::owner_grade`), never read off `by`: "the machine's word" is the
    /// first Owner's sign-in while the vault holds no owner key, which is owner-grade, and a
    /// member's sign-in at a machine that signs people in, which is not.
    Person { actor: PersonId, by: core_people::HowProved, owner_grade: bool },
    /// The signer proves nobody; the word says why.
    Nobody(Refusal),
}

impl SignerProves {
    /// People's answer (`core_people::whom_signer_proves`) as Grant's fold takes it. `nobody` is
    /// the refusal an act carries when its signer proves nobody.
    pub fn of(people: Option<core_people::SignerProves>, nobody: impl FnOnce() -> Refusal) -> SignerProves {
        match people {
            Some(p) => SignerProves::Person { actor: p.person, by: p.how(), owner_grade: p.owner_grade() },
            None => SignerProves::Nobody(nobody()),
        }
    }
    /// The actor, or why the act is nobody's.
    fn actor(&self) -> Result<PersonId, Refusal> {
        match self {
            SignerProves::Person { actor, .. } => Ok(*actor),
            SignerProves::Nobody(why) => Err(why.clone()),
        }
    }
    /// False when People says the proof is not owner-grade: a sign-in at a machine that signs
    /// people in, and a key that is no owner key. Such an act counts for everything the actor's
    /// Grants cover and for no OWNING act (card T23: the word "does not stand for an Owner's
    /// owning"). It reads People's one fact and never `by`, so no mapping of how the actor was
    /// proved can let a sign-in through.
    // CHOICE[T23]: in Grant, OWNING is a give of the Owner's role and every taking of one (a take-back, the holder's own giving up); the three other acts only an Owner makes (a support Grant, a pact, a guest Grant) are USING and ride the sign-in, by the owner's words on the card ("otherwise ok for now").
    fn carries_owning(&self) -> bool {
        !matches!(self, SignerProves::Person { owner_grade: false, .. })
    }
}

/// [`fold_act_handed`] with People's answer for the act's signer (card T23): the act counts for the
/// person People says the signer proves, and for nobody when People says nobody. Grant keeps no rule
/// of its own about keys, our host or sign-in: the actor's own Grants decide what the act may do.
pub fn fold_act_proved(part: &mut GrantPart, act: &SignedAct, proves: &SignerProves, handed: &Handed<'_>) -> Result<(), Refusal> {
    fold_act_proved_rooted(part, act, proves, handed, None)
}

/// [`fold_act_proved`] with Vault's holder of the root (ruling 8 of the flags): of two Owners who
/// remove each other at one moment, the removal of the root holder's Owner Grant is the one that
/// counts for nothing (`grant.last_owner`), in whichever order the fold meets the two. With
/// `root_holder` `None`, or when neither removal touches the root holder, the take-back first in
/// the order of the acts' ids stands. Beside [`fold_act_proved`], whose callers build unchanged.
pub fn fold_act_proved_rooted(
    part: &mut GrantPart,
    act: &SignedAct,
    proves: &SignerProves,
    handed: &Handed<'_>,
    root_holder: Option<PersonId>,
) -> Result<(), Refusal> {
    fold_act_proved_rooted_opened(
        part,
        act,
        proves,
        handed,
        root_holder,
        || core_decls::grant::GrantBasis::None,
    )
}

/// [`fold_act_proved_rooted`] handing a lazy Owner-access opening check invoked only when a
/// local pact re-sign or local pact disconnect falls back past direct Owner verification (`Named`
/// or `SettingOpen` at the act's parents, else `Closed`).
pub fn fold_act_proved_rooted_opened(
    part: &mut GrantPart,
    act: &SignedAct,
    proves: &SignerProves,
    handed: &Handed<'_>,
    root_holder: Option<PersonId>,
    pact_opening: impl FnOnce() -> core_decls::grant::GrantBasis,
) -> Result<(), Refusal> {
    fold_decided(
        part,
        &act.body.kind,
        &act.body.payload,
        act.id(),
        act.body.at,
        Some(EndActMeta::from(&act.body)),
        proves.actor(),
        proves.carries_owning(),
        handed.people,
        handed.role_table,
        handed.chain,
        handed.history,
        root_holder,
        pact_opening,
    )
}

fn signer_unknown() -> Refusal {
    refuse(words::SIGNER_UNKNOWN, "the key that signed speaks for nobody who is in the vault")
}

/// [`fold_act_proved`] on the seam's one value of a signed act ([`core_rows::act::ActParts`], card
/// T1), which Vault hands on only once it has verified the signature: the rule of
/// [`crate::rule::GrantRule`].
pub(crate) fn fold_parts(part: &mut GrantPart, act: &core_rows::act::ActParts, proves: &SignerProves, handed: &Handed<'_>) -> Result<(), Refusal> {
    fold_decided(
        part,
        &act.kind,
        &act.payload,
        ActId(act.id),
        act.at,
        None, // ActParts carries only the signer id, not the key or actor.
        proves.actor(),
        proves.carries_owning(),
        handed.people,
        handed.role_table,
        handed.chain,
        handed.history,
        None,
        || core_decls::grant::GrantBasis::None,
    )
}

#[allow(clippy::too_many_arguments)]
fn fold_signed(
    part: &mut GrantPart,
    act: &SignedAct,
    signer: Result<PersonId, Refusal>,
    owning: bool,
    people: &PeoplePart,
    role_table: &Value,
    parents: &ParentChain,
    history: &BTreeSet<ActId>,
    root_holder: Option<PersonId>,
) -> Result<(), Refusal> {
    fold_decided(
        part,
        &act.body.kind,
        &act.body.payload,
        act.id(),
        act.body.at,
        Some(EndActMeta::from(&act.body)),
        signer,
        owning,
        people,
        role_table,
        parents,
        history,
        root_holder,
        || core_decls::grant::GrantBasis::None,
    )
}

/// One signed act, from either carrier, applied on a copy of the part that replaces it only on a yes.
#[allow(clippy::too_many_arguments)]
fn fold_decided(
    part: &mut GrantPart,
    kind: &Name,
    payload: &[u8],
    id: ActId,
    at: Moment,
    meta: Option<EndActMeta>,
    signer: Result<PersonId, Refusal>,
    owning: bool,
    people: &PeoplePart,
    role_table: &Value,
    chain: &ParentChain,
    history: &BTreeSet<ActId>,
    root_holder: Option<PersonId>,
    pact_opening: impl FnOnce() -> core_decls::grant::GrantBasis,
) -> Result<(), Refusal> {
    let (signer, unsigned) = match signer {
        Ok(p) => (Some(p), None),
        Err(r) => (None, Some(r)),
    };
    let decided = Decided { signer, unsigned, seed: id.0, act_id: Some(id), at, history: History::Ancestors(history), root_holder, owning };
    let mut next = part.clone();
    apply_opened(
        &mut next, kind, payload, &decided, meta, people, role_table, chain, pact_opening,
    )?;
    *part = next;
    Ok(())
}

impl ChangeSet {
    /// The selector is computed from live Owner Grants, never from membership of itself.
    pub fn check_owners_electorate(&self) -> Result<(), Refusal> {
        use crate::circles::{OWNERS, starter};
        let owners = starter(OWNERS);
        let circular = match &self.change {
            Change::Circle(c) => c.id == owners || c.label == OWNERS,
            Change::Bind(m) | Change::Move { to: m, .. } => m.circle == owners,
            _ => false,
        };
        if circular {
            return Err(refuse(
                words::CIRCULAR_OWNERS_ELECTORATE,
                "@owners is not a writable roster",
            ));
        }
        Ok(())
    }
}

/// The place whose chain of parents the Gate must hand to [`fold_act`] for this act, if any.
pub fn place_of_act(kind: &Name, payload: &[u8]) -> Option<Reach> {
    if *kind == act_kinds::GIVE {
        decode::<Give>(payload).ok().map(|g| g.reach)
    } else if *kind == act_kinds::GIVE_V2 {
        decode::<GiveV2>(payload).ok().map(|g| g.reach)
    } else if crate::circles::is_change(kind) {
        decode::<ChangeSet>(payload).ok().map(|g| g.reach())
    } else if *kind == act_kinds::NARROW {
        decode::<Narrow>(payload).ok().map(|n| n.at)
    } else if *kind == act_kinds::OWN_DATA_GIVE {
        decode::<OwnDataGive>(payload).ok().map(|g| g.reach)
    } else if *kind == act_kinds::PASS_MAKE {
        decode::<PassMake>(payload).ok().map(|p| p.reach)
    } else if *kind == act_kinds::PASS_MAKE_FOR_ASK {
        decode::<PassMakeForAsk>(payload).ok().map(|p| p.make.reach)
    } else if *kind == act_kinds::ROLE_POWER_CHANGE {
        decode::<crate::act_power::RolePowerChange>(payload).ok().map(|p| p.reach)
    } else {
        None
    }
}

pub(crate) fn decode<T: for<'a> Deserialize<'a>>(payload: &[u8]) -> Result<T, Refusal> {
    postcard::from_bytes(payload).map_err(|_| Refusal::new(words::PAYLOAD_UNREADABLE, "the act's payload is not in its kind's form"))
}

pub(crate) fn refuse(word: Name, why: impl Into<String>) -> Refusal {
    Refusal::new(word, why)
}

pub(crate) fn signer(d: &Decided) -> Result<PersonId, Refusal> {
    d.signer.ok_or_else(|| d.unsigned.clone().unwrap_or_else(signer_unknown))
}

/// Card T23: an OWNING act (a give of the Owner's role, a taking of one) by an actor whose proof is
/// not owner-grade (a sign-in at a machine that signs people in; a key that is no owner key) is
/// refused, with the word that names the Owner's key.
pub(crate) fn owning(d: &Decided) -> Result<(), Refusal> {
    if d.owning {
        return Ok(());
    }
    Err(refuse(words::OWNER_KEY_REQUIRED, "a sign-in, or a key that is no owner key, gives and takes no Owner's role: the Owner's key on a device signs this act"))
}

/// Card T23, "An invitation to be an Owner asks for a key": true when the person held a key of
/// their own as this act knew it (People's fact, read at the act's own ancestors: a removal the act
/// had not seen changes nothing, in whichever order the fold meets the two).
fn holds_a_key(person: &PersonId, people: &PeoplePart, d: &Decided) -> bool {
    people.held_a_key(person, |act| d.history.knows(act))
}

/// The part on which the signer's authority for this act is judged: as the act's own ancestors
/// knew it ([`GrantPart::as_known`]), never as folded so far; on one machine, the part itself.
pub(crate) fn authority<'a>(part: &'a GrantPart, d: &Decided) -> std::borrow::Cow<'a, GrantPart> {
    match d.history {
        History::Ancestors(known) => {
            let mut auth = part.as_known(known);
            auth.circles.retain_known(known);
            std::borrow::Cow::Owned(auth)
        }
        History::Linear => std::borrow::Cow::Borrowed(part),
    }
}

pub(crate) fn apply(
    part: &mut GrantPart,
    kind: &Name,
    bytes: &[u8],
    d: &Decided,
    people: &PeoplePart,
    role_table: &Value,
    chain: &ParentChain,
) -> Result<(), Refusal> {
    apply_opened(part, kind, bytes, d, None, people, role_table, chain, || {
        core_decls::grant::GrantBasis::None
    })
}

#[allow(clippy::too_many_arguments)]
fn apply_opened(
    part: &mut GrantPart,
    kind: &Name,
    bytes: &[u8],
    d: &Decided,
    meta: Option<EndActMeta>,
    people: &PeoplePart,
    role_table: &Value,
    chain: &ParentChain,
    pact_opening: impl FnOnce() -> core_decls::grant::GrantBasis,
) -> Result<(), Refusal> {
    let table = RoleTable::read(role_table);
    let table = table.as_ref();
    use act_kinds as k;
    if *kind == k::FIRST_GRANTS {
        first_grants(part, decode(bytes)?, d, people)
    } else if *kind == k::GIVE {
        give(part, decode(bytes)?, d, people, table, chain)
    } else if *kind == k::GIVE_V2 {
        crate::circles::give_v2(part, decode(bytes)?, d, people, table, chain)
    } else if crate::circles::is_change(kind) {
        let set: ChangeSet = decode(bytes)?;
        if set.kind() != *kind {
            return Err(refuse(
                words::PAYLOAD_UNREADABLE,
                "wrong kind for this change",
            ));
        }
        set.check_owners_electorate()?;
        match crate::circles::apply(part, set, d, people, table, chain) {
            Err(r) if r.word == words::LAST_OWNER => Err(refuse(
                words::LAST_OWNER,
                format!(
                    "a Limit would leave no active Owner; {}",
                    core_people::start::LOCK_OUT_WAY
                ),
            )),
            result => result.map(|_| ()),
        }
    } else if *kind == k::NARROW {
        narrow(part, decode(bytes)?, d, people, table, chain)
    } else if *kind == k::TAKE_BACK {
        take_back(part, decode(bytes)?, d, meta, people, table, chain)
    } else if *kind == k::LAPSE {
        lapse(part, decode(bytes)?, d, meta)
    } else if *kind == k::OWN_DATA_GIVE {
        own_data_give(part, decode(bytes)?, d, people)
    } else if *kind == k::PASS_MAKE {
        let p: PassMake = decode(bytes)?;
        let id = PassId::of(&[&d.seed.to_stored()]);
        pass_make(part, p, id, d, people, table, chain)
    } else if *kind == k::PASS_MAKE_FOR_ASK {
        let p: PassMakeForAsk = decode(bytes)?;
        pass_make(part, p.make, pass_of_ask(p.ask), d, people, table, chain)
    } else if *kind == k::PASS_BIND {
        let u: PassUse = decode(bytes)?;
        pass_move(part, u.pass, |p| p.bind(u.act, u.machine))
    } else if *kind == k::PASS_SPEND {
        let u: PassUse = decode(bytes)?;
        pass_move(part, u.pass, |p| p.spend(u.act, u.machine))
    } else if *kind == k::PASS_TAKE_BACK {
        pass_take_back(part, decode(bytes)?, d, people)
    } else if *kind == k::PASS_END {
        let e: PassEnd = decode(bytes)?;
        pass_move(part, e.pass, |p| p.end(e.reason, d.at))
    } else if *kind == k::PACT_MAKE {
        pact_make(part, decode(bytes)?, d, people)
    } else if *kind == k::GUEST_GIVE {
        guest_give(part, decode(bytes)?, d, people)
    } else if *kind == k::GUEST_TAKE_BACK {
        guest_take_back(part, decode(bytes)?, d, people)
    } else if *kind == k::PACT_END {
        pact_end(part, decode(bytes)?, d, people)
    } else if *kind == k::PACT_OFFER {
        crate::pact::offer(part, decode(bytes)?, d, people)
    } else if *kind == k::PACT_MATCH {
        crate::pact::sign(part, decode(bytes)?, d, people, true, || {
            core_decls::grant::GrantBasis::None
        })
    } else if *kind == k::PACT_RESIGN {
        crate::pact::sign(part, decode(bytes)?, d, people, false, pact_opening)
    } else if *kind == k::PACT_NARROW {
        crate::pact::narrow(part, decode(bytes)?, d, people)
    } else if *kind == k::PACT_END_V2 {
        crate::pact::end(part, decode(bytes)?, d, people, pact_opening)
    } else if *kind == k::ROLE_POWER_CHANGE {
        role_power_change(part, decode(bytes)?, d, people, table, chain)
    } else {
        Err(refuse(words::NOT_A_KIND_OF_GRANT, format!("{kind} is not one of Grant's kinds of signed act")))
    }
}

// --- The rules ----------------------------------------------------------------------------------

/// The first Owner and the engine's default Grants, once, on an empty part (step 2, 4.5; GR-10).
fn first_grants(part: &mut GrantPart, p: FirstGrants, d: &Decided, people: &PeoplePart) -> Result<(), Refusal> {
    if part.first_done || !part.grants.is_empty() {
        return Err(refuse(words::FIRST_GRANTS_TWICE, "the vault's first Grants are given once"));
    }
    if !people.is_in(&p.first_person) {
        return Err(refuse(words::NOT_STANDING, "the first person is not in the vault"));
    }
    let owner = Grant {
        id: GrantId::of(&[&d.seed.to_stored(), b"owner"]),
        holder: Holder::person(p.first_person),
        role: Some(roles::OWNER),
        powers: BTreeSet::new(),
        reach: Reach::Vault,
        giver: Giver::Root,
        parent: None,
        kind: GrantKind::Ordinary,
        line_maxima: BTreeMap::new(),
        narrowings: Vec::new(),
    };
    GRANT_LIFE.go(GrantState::None, GrantMove::Give, GrantState::Standing)?;
    part.circles.seed(owner.id);
    part.insert(owner, GrantState::Standing, d.act_id);
    for (n, line) in p.defaults.into_iter().enumerate() {
        if line.role.as_ref() == Some(&roles::OWNER) {
            return Err(refuse(words::OWNER_BY_STRUCTURE, "a build's default never makes an Owner"));
        }
        let grant = Grant {
            id: GrantId::of(&[&d.seed.to_stored(), &(n as u64).to_le_bytes()]),
            holder: line.holder,
            role: line.role,
            powers: line.powers,
            reach: line.reach,
            giver: Giver::Build { table: p.build_table },
            parent: None,
            kind: GrantKind::Ordinary,
            line_maxima: BTreeMap::new(),
            narrowings: Vec::new(),
        };
        GRANT_LIFE.go(GrantState::None, GrantMove::Give, GrantState::Standing)?;
        part.insert(grant, GrantState::Standing, d.act_id);
    }
    part.first_done = true;
    Ok(())
}

// PORTED FROM crates/oneiron/src/authority/support_grant.rs and crates/oneiron/src/authority/support_admission.rs (a support Grant is an Owner's give and ends at its deadline; a host credential gives no Owner power, GR19).
fn check_kind(kind: &GrantKind, at: Moment, by: PersonId, part: &GrantPart, people: &PeoplePart) -> Result<(), Refusal> {
    // An end left to the vault is resolved at the give and never folds as
    // "no end".
    if matches!(
        kind,
        GrantKind::OrdinaryEnding { end: EndChoice::Default }
            | GrantKind::DelegateEnding { end: EndChoice::Default }
            | GrantKind::Proposal { end: EndChoice::Default }
    ) {
        return Err(refuse(
            words::END_NOT_ALLOWED,
            "an end left to the vault is written at the give, from grant.person_access_ends_after_ms or grant.delegate_ends_after_ms",
        ));
    }
    if let Some(ends) = kind.ends()
        && ends <= at
    {
        return Err(refuse(words::END_NOT_ALLOWED, "a Grant that ends must end after it is given"));
    }
    match kind {
        // A Delegate's end is the one its giver writes, however far (the design's register of the Delegate's
        // envelope: an end one chooses); the core sets no ceiling on it.
        GrantKind::Ordinary
        | GrantKind::OrdinaryEnding { .. }
        | GrantKind::ComputePermit { .. }
        | GrantKind::Delegate { .. }
        | GrantKind::DelegateEnding { .. }
        | GrantKind::Proposal { .. } => Ok(()),
        GrantKind::Support { .. } => {
            if owner_grant_of(by, part, people).is_none() {
                return Err(refuse(words::OWNER_ONLY, "only an Owner gives a support Grant"));
            }
            Ok(())
        }
    }
}


fn check_proposal_give(p: &Give, people: &PeoplePart) -> Result<(), Refusal> {
    if !p.kind.is_proposal() {
        return Ok(());
    }
    if p.role.is_some() {
        return Err(refuse(
            words::NOT_A_KIND_OF_GRANT,
            "a proposal Grant names explicit powers only, not a role",
        ));
    }
    if !p.holder.as_person().is_some_and(|person| people.kind(&person) == Some(PersonKind::Agent)) {
        return Err(refuse(
            words::NOT_A_KIND_OF_GRANT,
            "a proposal Grant may be given only to an agent person",
        ));
    }
    Ok(())
}

fn check_widen_kind(old: &GrantKind, new: &GrantKind) -> Result<(), Refusal> {
    if old.is_proposal() != new.is_proposal() {
        return Err(refuse(
            words::NOT_A_KIND_OF_GRANT,
            "a widening does not change a Grant between proposal and ordinary",
        ));
    }
    Ok(())
}

fn check_pass_make_basis(auth: &GrantPart, basis: &Basis, power: &Name) -> Result<(), Refusal> {
    if basis.grant().is_some_and(|id| auth.grant(&id).is_some_and(|(g, _)| g.kind.is_proposal())) {
        return Err(refuse(
            words::GIVER_LACKS_POWER,
            format!("the giver does not hold {power} there to pass on"),
        ));
    }
    Ok(())
}

pub(crate) fn merge_min(into: &mut BTreeMap<Id, u64>, from: BTreeMap<Id, u64>) {
    for (line, most) in from {
        into.entry(line).and_modify(|m| *m = (*m).min(most)).or_insert(most);
    }
}

fn lacks(power: &Name) -> impl Fn(Refusal) -> Refusal + '_ {
    move |_| refuse(words::GIVER_LACKS_POWER, format!("the giver does not hold {power} there to pass on"))
}

pub(crate) fn overlaps(grant: &Grant, role: &Option<Name>, powers: &BTreeSet<Name>) -> bool {
    (grant.role.is_some() && grant.role == *role) || !grant.powers.is_disjoint(powers)
}

/// "Giving needs someone who holds what is given" (DESIGN.md 3.6), "at a place that holds the
/// Grant's place", "and whose own Grant lets them pass it on" (step 3, 1.8).
// PORTED FROM crates/oneiron/src/access_grant/delegation.rs and crates/oneiron/src/authority/past_grant_standing.rs (the delegation ceiling: one who gives holds what is given, on the chain back to an Owner, GR9); the old engine's widen/mod.rs (brief 11, row "propose-only widening") (a proposal confers nothing: only a new give by one who holds the wider power widens, GR3, GR4).
pub(crate) fn give(
    part: &mut GrantPart,
    p: Give,
    d: &Decided,
    people: &PeoplePart,
    table: Result<&RoleTable, &Refusal>,
    chain: &ParentChain,
) -> Result<(), Refusal> {
    let by = signer(d)?;
    let giver = Holder::person(by);
    if p.widens
        .is_some_and(|id| part.circles.direct.contains_key(&id))
    {
        return Err(refuse(
            words::END_NOT_ALLOWED,
            "expand a versioned Grant by a new give",
        ));
    }
    // Which Grant the give stands on, and whether the giver may give, are decided at the give's
    // own parents: two machines that meet the give and an end of its moment in either order pick
    // the same parent.
    let auth = authority(part, d);
    if p.holder == giver {
        return Err(refuse(words::OWN_WIDENING, "nobody gives to themselves: nobody widens their own Grant"));
    }
    if p.role.is_none() && p.powers.is_empty() {
        return Err(refuse(words::EMPTY_GIVE, "a Grant names a role or at least one power"));
    }
    check_kind(&p.kind, d.at, by, &auth, people)?;
    check_proposal_give(&p, people)?;

    let role_powers: BTreeSet<Name> = match &p.role {
        None => BTreeSet::new(),
        Some(r) if *r == roles::OWNER => {
            // TRIAL[grant-7]: ARCH-0082 gives the Deputy "ownership transfer: ask", but giving needs someone who holds what is given and only an Owner holds every power; built: only an Owner makes an Owner, and the Deputy's cell is a proposal.
            if owner_grant_of(by, &auth, people).is_none() {
                return Err(refuse(words::OWNER_ONLY, "only an Owner makes another Owner"));
            }
            owning(d)?;
            if p.reach != Reach::Vault || p.kind != GrantKind::Ordinary || p.holder.kind != HolderKind::Person {
                return Err(refuse(words::OWNER_BY_STRUCTURE, "an Owner is a person who holds the whole vault, with no end"));
            }
            if p.holder.as_person().is_some_and(|person| !holds_a_key(&person, people, d)) {
                return Err(refuse(words::OWNER_KEY_REQUIRED, "the Owner's role is given to a person who holds a key of their own: they enrol one first"));
            }
            BTreeSet::new()
        }
        Some(r) => {
            let effective = match &auth.imported_role_table {
                Some(t) => Ok(t),
                None => table,
            };
            let t = effective.map_err(Clone::clone)?;
            let mut ps = t.powers_of(r).cloned().ok_or_else(|| {
                refuse(words::UNKNOWN_ROLE, format!("the role table has no row {r}"))
            })?;
            ps.extend(auth.active_role_powers_for(r, &p.reach, chain, effective));
            ps
        }
    };

    // Card T23: the power to sign people in is given as an Owner's owning act, so no machine's word
    // (its own, for an actor it names) gives it to a machine.
    if p.powers.contains(&powers::SIGN_PEOPLE_IN) {
        owning(d)?;
    }

    let mut parent = None;
    let mut giver_maxima = BTreeMap::new();
    if p.role.is_some() {
        let (basis, m) = holds(&giver, &powers::ASSIGN_ROLE, &p.reach, &auth, table, people, chain, d.at, true)
            .map_err(lacks(&powers::ASSIGN_ROLE))?;
        parent = basis.grant();
        merge_min(&mut giver_maxima, m);
    }
    if !p.powers.is_empty() {
        let (basis, m) =
            holds(&giver, &powers::GIVE, &p.reach, &auth, table, people, chain, d.at, true).map_err(lacks(&powers::GIVE))?;
        parent = parent.or(basis.grant());
        merge_min(&mut giver_maxima, m);
    }
    let mut bases = vec![parent];
    for power in role_powers.iter().chain(p.powers.iter()) {
        let (basis, m) = holds(&giver, power, &p.reach, &auth, table, people, chain, d.at, true).map_err(lacks(power))?;
        bases.push(basis.grant());
        merge_min(&mut giver_maxima, m);
    }
    // A Grant given under a Grant that ends ends no later than it, as a
    // Delegate's parent bounds it; with no such end the giver's Grants bound nothing.
    let bound = bases.into_iter().flatten().filter_map(|g| auth.grant(&g).and_then(|(grant, _)| grant.kind.ends())).min();
    if let Some(bound) = bound
        && p.kind.ends().is_none_or(|ends| ends > bound)
    {
        return Err(refuse(words::END_NOT_ALLOWED, "a Grant given under a Grant that ends ends no later than it"));
    }
    for (line, most) in &giver_maxima {
        if p.line_maxima.get(line).is_none_or(|m| m > most) {
            return Err(refuse(words::LINE_MAXIMUM_WIDER, "a Grant carries no more on a line than its giver holds"));
        }
    }
    // The payer's permission is a value of its own (Line): a giver who is no Owner names only the
    // lines its own Grants name, so every line on a Grant traces to its payer or one above it.
    if owner_grant_of(by, &auth, people).is_none() && p.line_maxima.keys().any(|line| !giver_maxima.contains_key(line)) {
        return Err(refuse(words::LINE_NOT_THE_GIVERS, "a giver who is no Owner names only a line its own Grant names"));
    }
    drop(auth);

    // Card T2, the order where the end came first: the parent chosen at the give's parents was
    // ended, taken back or reached as a whole, by ends the give had not seen. Those ends reach the
    // give: it folds into an entry they end (`ReachedByEnd`), exactly what `take_back` leaves in the
    // other order (lead's word b11-3-2). A lapse is no take-back: it reaches no give made under the
    // Grant.
    let mut reached_by_ends: BTreeSet<ActId> = BTreeSet::new();
    if let Some(e) = parent.and_then(|id| part.grants.get(&id))
        && e.state == GrantState::Ended
        && e.cause != Some(EndCause::RanOut)
        && e.ended_by.is_some_and(|end| !d.history.knows(&end))
    {
        reached_by_ends.extend(e.ends.iter().filter(|(act, cause)| **cause != EndCause::RanOut && !d.history.knows(act)).map(|(act, _)| *act));
        if reached_by_ends.is_empty() {
            return Err(refuse(words::CONCURRENT_TAKE_BACK, "this give stands on a Grant taken back by an end it did not know of"));
        }
    }

    // GR-3, card T2: a give made without knowing of a take-back on the same holder does not undo
    // it; the one rule of `ends::reaches_whole`, met here in the order where the end came first
    // (so the end had not seen this give).
    if let Some(taken) = part.take_backs.get(&p.holder) {
        let this = Grant {
            id: GrantId::of(&[&d.seed.to_stored()]),
            holder: p.holder,
            role: p.role.clone(),
            powers: p.powers.clone(),
            reach: p.reach,
            giver: Giver::Person(by),
            parent,
            kind: p.kind,
            line_maxima: BTreeMap::new(),
            narrowings: Vec::new(),
        };
        for (act, gid) in taken {
            let Some(ended) = part.grants.get(gid) else { continue };
            if reaches_whole(&ended.grant, &[*gid].into(), &this, false, d.history.knows(act)) {
                if d.history.knows(act) || d.act_id.is_none() {
                    return Err(refuse(words::CONCURRENT_TAKE_BACK, "this give did not know of a take-back of the same powers"));
                }
                reached_by_ends.insert(*act);
            }
        }
    }
    // A widening that an end of its moment reaches stays refused: the entry it would replace is
    // the ended one.
    if !reached_by_ends.is_empty() && p.widens.is_some() {
        return Err(refuse(words::CONCURRENT_TAKE_BACK, "this widening did not know of an end that reaches it"));
    }

    let fresh = |id: GrantId| Grant {
        id,
        holder: p.holder,
        role: p.role.clone(),
        powers: p.powers.clone(),
        reach: p.reach,
        giver: Giver::Person(by),
        parent,
        kind: p.kind,
        line_maxima: p.line_maxima.clone(),
        narrowings: Vec::new(),
    };
    match p.widens {
        Some(old) => {
            let e = part.grants.get(&old).ok_or_else(|| refuse(words::UNKNOWN_GRANT, "no such Grant to widen"))?;
            if e.grant.holder != p.holder {
                return Err(refuse(words::UNKNOWN_GRANT, "a widening replaces a Grant of the same holder"));
            }
            if is_owner_grant(&e.grant) {
                return Err(refuse(words::OWNER_BY_STRUCTURE, "an Owner's Grant holds everything already"));
            }
            check_widen_kind(&e.grant.kind, &p.kind)?;
            let state = GRANT_LIFE.go(e.state, GrantMove::Widen, GrantState::Standing)?;
            let mut entry = e.clone();
            if let Some(act) = d.act_id {
                entry.lowered_before.resize(entry.widenings.len(), Default::default());
                entry.widenings.push((act, entry.grant.clone()));
                entry.lowered_before.push((std::mem::take(&mut entry.lowered_by), std::mem::take(&mut entry.maxima_given)));
            }
            // A narrowing or a lowering that the widening had not seen is not undone by it, as a
            // take-back is not undone by a give made without knowing of it (GR-3): it stays on the
            // widened Grant, in whichever order the fold meets the two.
            let unseen = |by: &Option<ActId>| by.is_some_and(|a| !d.history.knows(&a));
            let acts = e.narrowed_by.iter().copied().chain(std::iter::repeat(None));
            let (narrowings, narrowed_by) = e.grant.narrowings.iter().cloned().zip(acts).filter(|(_, by)| unseen(by)).unzip();
            entry.grant = fresh(old);
            (entry.grant.narrowings, entry.narrowed_by) = (narrowings, narrowed_by);
            entry.lowered_by = e.lowered_by.iter().filter(|(by, _)| unseen(by)).cloned().collect();
            entry.maxima_given.clear();
            if !entry.lowered_by.is_empty() {
                entry.maxima_given = entry.grant.line_maxima.clone();
                entry.grant.line_maxima = entry.maxima_with(|_| true);
            }
            entry.state = state;
            entry.given_by = d.act_id;
            part.grants.insert(old, entry);
        }
        None => {
            GRANT_LIFE.go(GrantState::None, GrantMove::Give, GrantState::Standing)?;
            let id = GrantId::of(&[&d.seed.to_stored()]);
            let holder = fresh(id).holder;
            part.insert(fresh(id), GrantState::Standing, d.act_id);
            for end in reached_by_ends {
                end_grant(part, id, Some(end), EndCause::ReachedByEnd)?;
            }
            for out in put_outs_unseen(&holder, people, d) {
                end_grant(part, id, Some(out), EndCause::HolderWentOut)?;
            }
        }
    }
    Ok(())
}

/// The acts that put `holder` out (or by which they left) that this act had not seen: each ends a
/// Grant the act gives them, so a give that met a put-out in either order of folding ends the same.
pub(crate) fn put_outs_unseen(holder: &Holder, people: &PeoplePart, d: &Decided) -> Vec<ActId> {
    let Some(person) = holder.person_id() else { return Vec::new() };
    people.erased_by(&PersonId(person)).into_iter().filter(|out| !d.history.knows(out)).collect()
}

/// Keep the signed put-out even if it precedes all the gives it reaches.
pub fn holder_went_out_by_act(part: &mut GrantPart, person: PersonId, act: &SignedAct) {
    let by = act.id();
    part.end_acts.insert(by, EndActMeta::from(&act.body));
    holder_went_out(part, person, Some(by));
}

/// The lead's ruling on a let-back-in: every Grant whose holder `person` was put out or left by
/// the act `by` is ENDED by it, whatever comes later; a person let back in holds only what is
/// given after. The Gate calls this in the commit that folds People's put-out or leave; a give
/// folded later that had not seen `by` is ended at its own fold ([`put_outs_unseen`]). What it can
/// NOT do: end a Grant of anyone else, or bring one back (a let-back-in gives nothing).
pub fn holder_went_out(part: &mut GrantPart, person: PersonId, by: Option<ActId>) {
    part.circles.end_subject(Holder::person(person), by);
    let ids: Vec<GrantId> = part.by_holder.get(&Holder::person(person)).into_iter().flatten().copied().collect();
    for id in ids {
        // Every id of the holder's list is in the part, and a Standing or Ended Grant takes an end.
        let ended = end_grant(part, id, by, EndCause::HolderWentOut);
        debug_assert!(ended.is_ok(), "a Grant of the holder's list ends: {ended:?}");
    }
    // A yes over someone's own data that the person held ends the same way, by the same move of Grant's life.
    for (grant, state) in part.own_data.values_mut() {
        if grant.holder == Holder::person(person) && *state != GrantState::Ended {
            *state = GRANT_LIFE.go(*state, GrantMove::TakeBack, GrantState::Ended).unwrap_or(GrantState::Ended);
        }
    }
}

/// Taking away is free for the one who gave or holds; anyone else needs the power over that Grant;
/// an Owner's Grant is touched only by an Owner or its holder.
// PORTED FROM the old engine's grantee_revocation.rs (brief 11, row "take-back and revocation") (take-back by the giver, an Owner or a holder of `grant.take_back`; a holder gives up only its own, GR20).
fn may_restrict(
    grant: &Grant,
    by: PersonId,
    part: &GrantPart,
    people: &PeoplePart,
    table: Result<&RoleTable, &Refusal>,
    chain: &ParentChain,
    now: Moment,
) -> Result<(), Refusal> {
    let who = Holder::person(by);
    if grant.holder == who {
        return Ok(());
    }
    if part.suppressed(who, &powers::TAKE_BACK, &grant.reach, chain, now, None) {
        return Err(if is_owner_grant(grant) {
            refuse(words::OWNER_ONLY, "only an Owner takes back an Owner")
        } else {
            refuse(
                words::NOT_YOURS_TO_TAKE_BACK,
                "only the giver, the holder or a holder of the power over it takes this Grant back",
            )
        });
    }
    let by_owner = owner_grant_of(by, part, people).is_some();
    if is_owner_grant(grant) {
        return if by_owner { Ok(()) } else { Err(refuse(words::OWNER_ONLY, "only an Owner takes back an Owner")) };
    }
    if grant.giver == Giver::Person(by) || by_owner {
        return Ok(());
    }
    holds(&who, &powers::TAKE_BACK, &grant.reach, part, table, people, chain, now, false)
        .map(|_| ())
        .map_err(|_| refuse(words::NOT_YOURS_TO_TAKE_BACK, "only the giver, the holder or a holder of the power over it takes this Grant back"))
}

fn narrow(
    part: &mut GrantPart,
    p: Narrow,
    d: &Decided,
    people: &PeoplePart,
    table: Result<&RoleTable, &Refusal>,
    chain: &ParentChain,
) -> Result<(), Refusal> {
    let by = signer(d)?;
    // Card T2: a narrowing is an end proved on its own branch. Its target, the signer's right over
    // it and every maximum it sets are judged on the Grant as it stood at the narrowing's own
    // parents, never on the entry as folded so far: two narrowings of one moment each count or not
    // by what their own signer saw, in whichever order the fold meets them. An end of the Grant
    // that the narrowing had not seen does not refuse it: it is recorded on the ended Grant.
    let auth = authority(part, d);
    let known = auth.grants.get(&p.grant).ok_or_else(|| refuse(words::UNKNOWN_GRANT, "no such Grant"))?;
    if is_owner_grant(&known.grant) {
        return Err(refuse(words::OWNER_BY_STRUCTURE, "an Owner holds every power by structure; to hold less, take another role"));
    }
    may_restrict(&known.grant, by, &auth, people, table, chain, d.at)?;
    GRANT_LIFE.go(known.state, GrantMove::Narrow, GrantState::Standing)?;
    let by_owner = owner_grant_of(by, &auth, people).is_some()
        && !auth.suppressed(
            Holder::person(by),
            &powers::TAKE_BACK,
            &known.grant.reach,
            chain,
            d.at,
            None,
        );
    for (line, most) in &p.lower_maxima {
        match known.grant.line_maxima.get(line) {
            Some(old) if most > old => {
                return Err(refuse(words::LINE_MAXIMUM_WIDER, "a narrowing only lowers a maximum"));
            }
            Some(_) => {}
            // A new line on a Grant: only an Owner, or the Grant's giver whose own Grants name it.
            None if by_owner => {}
            None if known.grant.giver == Giver::Person(by)
                && auth.standing_of(&Holder::person(by)).iter().any(|g| g.line_maxima.contains_key(line)) => {}
            None => {
                return Err(refuse(words::LINE_NOT_THE_GIVERS, "a line is added to a Grant only by an Owner or by a giver whose own Grant names it"));
            }
        }
    }
    drop(auth);
    // Only now the merged entry moves: the accepted narrowings and lowerings are kept with their
    // acts, in the order of the acts' ids, and the maxima are the least of the accepted lowerings.
    let entry = part.grants.get_mut(&p.grant).ok_or_else(|| refuse(words::UNKNOWN_GRANT, "no such Grant"))?;
    if !p.removes.is_empty() {
        entry.narrowed_by.resize(entry.grant.narrowings.len(), None);
        let at = entry.narrowed_by.partition_point(|have| *have <= d.act_id);
        entry.narrowed_by.insert(at, d.act_id);
        entry.grant.narrowings.insert(at, Narrowing { at: p.at, removes: p.removes });
    }
    if !p.lower_maxima.is_empty() {
        if entry.lowered_by.is_empty() {
            entry.maxima_given = entry.grant.line_maxima.clone();
        }
        let at = entry.lowered_by.partition_point(|(have, _)| *have <= d.act_id);
        entry.lowered_by.insert(at, (d.act_id, p.lower_maxima));
        entry.grant.line_maxima = entry.maxima_with(|_| true);
    }
    Ok(())
}

/// Folds one signed (or one-machine row) `RolePowerChange` over `(role, exact act power, reach,
/// member, observed_basis)`. Distinct cells fold independently; the same cell retains GR-3
/// grant/end semantics.
fn role_power_change(
    part: &mut GrantPart,
    p: crate::act_power::RolePowerChange,
    d: &Decided,
    people: &PeoplePart,
    table: Result<&RoleTable, &Refusal>,
    chain: &ParentChain,
) -> Result<(), Refusal> {
    let by = signer(d)?;
    let cell = p.cell()?;
    if p.observed_basis.iter().any(|obs| !d.history.knows(obs)) {
        return Err(refuse(
            words::PAYLOAD_UNREADABLE,
            "RolePowerChange names an observed basis that is not in its causal history",
        ));
    }
    let auth = authority(part, d);
    let effective = match &auth.imported_role_table {
        Some(t) => Ok(t),
        None => table,
    };
    let t = effective.map_err(Clone::clone)?;
    if t.powers_of(&cell.role).is_none() {
        return Err(refuse(
            words::UNKNOWN_ROLE,
            format!("the role table has no row {}", cell.role),
        ));
    }
    let giver = Holder::person(by);
    let mut auth_grants: BTreeSet<GrantId> = BTreeSet::new();
    let parent = if let Some(owner_grant) = owner_grant_of(by, &auth, people) {
        if auth.suppressed(giver, &powers::ASSIGN_ROLE, &cell.reach, chain, d.at, None)
            || (p.member
                && auth.suppressed(giver, &cell.power, &cell.reach, chain, d.at, None))
        {
            return Err(refuse(
                words::GIVER_LACKS_POWER,
                "a principal restriction suppresses this role power change",
            ));
        }
        if p.member {
            auth_grants.insert(owner_grant);
        }
        Some(owner_grant)
    } else {
        let (assign_basis, _) = holds(
            &giver,
            &powers::ASSIGN_ROLE,
            &cell.reach,
            &auth,
            effective,
            people,
            chain,
            d.at,
            p.member,
        )
        .map_err(lacks(&powers::ASSIGN_ROLE))?;
        if p.member {
            if let Some(g) = assign_basis.grant() {
                auth_grants.insert(g);
            }
            let (power_basis, _) = holds(
                &giver,
                &cell.power,
                &cell.reach,
                &auth,
                effective,
                people,
                chain,
                d.at,
                true,
            )
            .map_err(lacks(&cell.power))?;
            if let Some(g) = power_basis.grant() {
                auth_grants.insert(g);
            }
        } else {
            holds(
                &giver,
                &powers::TAKE_BACK,
                &cell.reach,
                &auth,
                effective,
                people,
                chain,
                d.at,
                false,
            )
            .map_err(|_| {
                refuse(
                    words::NOT_YOURS_TO_TAKE_BACK,
                    "only an Owner or a holder of grant.role.assign and grant.take_back takes a role power off",
                )
            })?;
        }
        assign_basis.grant()
    };
    drop(auth);
    let voided_by = if p.member {
        unseen_take_backs_on(part, &auth_grants, d)?
    } else {
        BTreeSet::new()
    };
    let hist = part.role_powers.entry(cell).or_default();
    match d.act_id {
        Some(act_id) => {
            let mut seen_cell_acts: BTreeSet<ActId> = hist
                .entries
                .keys()
                .filter(|existing| d.history.knows(existing))
                .copied()
                .collect();
            seen_cell_acts.extend(p.observed_basis.iter().copied());
            hist.apply_rooted(
                act_id,
                crate::act_power::RolePowerRecord {
                    act: Some(act_id),
                    member: p.member,
                    giver: Giver::Person(by),
                    parent,
                    observed_basis: p.observed_basis,
                    seen_cell_acts,
                    auth_grants,
                    voided_by,
                },
            );
        }
        None => {
            hist.apply_linear(crate::act_power::RolePowerRecord {
                act: None,
                member: p.member,
                giver: Giver::Person(by),
                parent,
                observed_basis: Vec::new(),
                seen_cell_acts: BTreeSet::new(),
                auth_grants,
                voided_by: BTreeSet::new(),
            });
        }
    }
    Ok(())
}

/// GR-3 / Card T2: concurrent unseen take-backs on any authorizing Grant of a
/// `RolePowerChange { member: true }`. A lapse (`RanOut`) is not a take-back.
fn unseen_take_backs_on(
    part: &GrantPart,
    auth_grants: &BTreeSet<GrantId>,
    d: &Decided,
) -> Result<BTreeSet<ActId>, Refusal> {
    let is_tb = |c: &EndCause| {
        matches!(
            c,
            EndCause::TakenBack | EndCause::GivenUp | EndCause::ReachedByEnd
        )
    };
    let mut voided = BTreeSet::new();
    for gid in auth_grants {
        let Some(e) = part.grants.get(gid).filter(|e| e.state == GrantState::Ended) else {
            continue;
        };
        let unseen: Vec<ActId> = e
            .ends
            .iter()
            .filter(|(act, cause)| is_tb(cause) && !d.history.knows(act))
            .map(|(act, _)| *act)
            .collect();
        if !unseen.is_empty() {
            voided.extend(unseen);
        } else if e.ends.is_empty()
            && e.cause.as_ref().is_some_and(is_tb)
            && e.ended_by.is_some_and(|end| !d.history.knows(&end))
        {
            return Err(refuse(
                words::CONCURRENT_TAKE_BACK,
                "this role power change stands on a Grant taken back by an unseen end",
            ));
        }
    }
    Ok(voided)
}

/// GR-3 / Card T2: voids any concurrent `RolePowerChange { member: true }` whose authorizing Grant
/// is in `ended_grants` and which `take_act` had not seen.
fn void_reached_role_powers(
    part: &mut GrantPart,
    ended_grants: &BTreeSet<GrantId>,
    take_act: ActId,
    d: &Decided,
) {
    for hist in part.role_powers.values_mut() {
        for (rpc_act, rec) in &mut hist.entries {
            if rec.member
                && !d.history.knows(rpc_act)
                && rec.auth_grants.iter().any(|g| ended_grants.contains(g))
            {
                rec.voided_by.insert(take_act);
            }
        }
    }
}

fn take_back(
    part: &mut GrantPart,
    p: TakeBack,
    d: &Decided,
    meta: Option<EndActMeta>,
    people: &PeoplePart,
    table: Result<&RoleTable, &Refusal>,
    chain: &ParentChain,
) -> Result<(), Refusal> {
    if part.circles.clauses.contains_key(&p.grant) {
        return crate::circles::revoke(part, p.grant, d, meta, people, table, chain);
    }
    if let Some((g, state)) = part.own_data.get(&p.grant).cloned() {
        if state == GrantState::Ended {
            return Ok(()); // GR-6
        }
        let by = signer(d)?;
        if by != g.about && g.holder != Holder::person(by) {
            return Err(refuse(words::OWN_DATA_NOT_THEIRS, "only the person the data is about, or the holder, takes this back"));
        }
        let state = GRANT_LIFE.go(state, GrantMove::TakeBack, GrantState::Ended)?;
        part.own_data.insert(p.grant, (g, state));
        part.remember_end(d.act_id, meta);
        return Ok(());
    }
    // Card T2: the target is the Grant as it stood at the take-back's own parents (its holder, its
    // giver, its reach); a Grant whose give the take-back had not seen is no Grant to it, whether
    // the give is folded already or not.
    let auth = authority(part, d);
    if let Some(legacy_known) = auth.legacy_openings.get(&p.grant).cloned() {
        let joins = |e: &crate::act_power::LegacyOpeningEntry| {
            d.act_id.is_some()
                && e.grant.state == GrantState::Ended
                && !e.ends.is_empty()
                && e.ends.keys().all(|a| !d.history.knows(a))
        };
        if part
            .legacy_openings
            .get(&p.grant)
            .is_some_and(|e| e.grant.state == GrantState::Ended && !joins(e))
        {
            return Ok(());
        }
        let by = signer(d)?;
        let suppressed = auth.suppressed(
            Holder::person(by),
            &powers::TAKE_BACK,
            &Reach::Vault,
            chain,
            d.at,
            None,
        );
        let by_owner = owner_grant_of(by, &auth, people).is_some();
        let may = !suppressed
            && (by_owner
                || legacy_known.grant.giver == Giver::Person(by)
            || holds(
                &Holder::person(by),
                &powers::TAKE_BACK,
                &Reach::Vault,
                &auth,
                table,
                people,
                chain,
                d.at,
                false,
            )
            .is_ok());
        if !may {
            return Err(refuse(
                words::NOT_YOURS_TO_TAKE_BACK,
                "only the giver, an Owner, or a holder of grant.take_back takes this Grant back",
            ));
        }
        drop(auth);
        let entry = part
            .legacy_openings
            .entry(p.grant)
            .or_insert_with(|| legacy_known);
        entry.record_end(d.act_id, EndCause::TakenBack);
        let record = crate::act_power::LegacyEndRecord::from_entry(entry);
        part.legacy_take_backs.insert(p.grant, record);
        part.remember_end(d.act_id, meta);
        return Ok(());
    }
    if auth.legacy_take_backs.contains_key(&p.grant) {
        return Ok(());
    }
    let target = auth.grants.get(&p.grant).map(|e| e.grant.clone()).ok_or_else(|| refuse(words::UNKNOWN_GRANT, "no such Grant"))?;
    // GR-6: taking back twice is the same as once, and writes nothing. A second authorised end of
    // one moment (it had not seen the first) is kept beside it, in both orders (lead's word b11-3-3).
    let joins = |e: &Entry| d.act_id.is_some() && e.ended_only_unseen(|a| d.history.knows(a));
    if part.grants.get(&p.grant).is_none_or(|e| e.state == GrantState::Ended && !joins(e)) {
        return Ok(());
    }
    let by = signer(d)?;
    may_restrict(&target, by, &auth, people, table, chain, d.at)?;
    if is_owner_grant(&target) {
        owning(d)?;
    }
    drop(auth);
    let had_owner = !owners(part, people).is_empty();
    let holder = target.holder;
    let cause = if holder == Holder::person(by) { EndCause::GivenUp } else { EndCause::TakenBack };
    // GR-3, card T2: the take-back projects onto concurrent history. Gives under the taken Grant,
    // and gives of the same powers to the same holder, made without knowing of this take-back, do
    // not count: the one rule of `ends::reaches_whole`, met here in the order where the gives came
    // first (so no give had the end among its ancestors).
    // PORTED FROM crates/oneiron/src/authority/withdrawn_grant.rs (the durable withdrawal marker is `Entry::ended_by` with its cause).
    let reached = match d.history {
        History::Ancestors(known) => reached_by(part, p.grant, |y| known.contains(y), |_| false),
        History::Linear => [p.grant].into(),
    };
    let mut ended_grants: BTreeSet<GrantId> = BTreeSet::new();
    for id in reached {
        // A Grant whose give the take-back had seen and that a widening it had not seen replaced:
        // the widening counts for nothing and the Grant as the take-back knew it stays, as in the
        // order where the end came first and the widening was refused.
        if let Some(e) = part.grants.get_mut(&id)
            && id != p.grant
            && e.state == GrantState::Standing
            && e.started_by.is_some_and(|start| d.history.knows(&start))
            && e.narrowed_by.is_empty()
            && let Some(first) = e.widenings.iter().position(|(act, _)| !d.history.knows(act))
        {
            e.grant = e.widenings[first].1.clone();
            e.given_by = first.checked_sub(1).map(|i| e.widenings[i].0).or(e.started_by);
            e.widenings.truncate(first);
            (e.lowered_by, e.maxima_given) = e.lowered_before.get(first).cloned().unwrap_or_default();
            e.lowered_before.truncate(first);
            continue;
        }
        let meets = part.grants.get(&id).is_some_and(|e| e.state == GrantState::Standing || joins(e));
        if meets {
            end_grant(part, id, d.act_id, if id == p.grant { cause } else { EndCause::ReachedByEnd })?;
        }
        if part.grants.get(&id).is_some_and(|e| e.state == GrantState::Ended) {
            ended_grants.insert(id);
        }
    }
    part.remember_end(d.act_id, meta);
    if let Some(act) = d.act_id {
        void_reached_role_powers(part, &ended_grants, act, d);
        // In the order of the acts' ids, so the part is the same in whichever order they were met.
        let held = part.take_backs.entry(holder).or_default();
        if let Err(at) = held.binary_search(&(act, p.grant)) {
            held.insert(at, (act, p.grant));
        }
    }
    // Only the Gate's decision for this end may bypass the default concurrent tie-break.
    if had_owner && owners(part, people).is_empty() && part.policy.last_owner_lockout {
        return keep_an_owner(part, people, p.grant, d);
    }
    Ok(())
}

/// The owner's ruling: two Owners who remove each other at one moment never leave the vault
/// without an Owner; ruling 8 of the flags: one fixed order, and the holder of the root always
/// stays. Called when this take-back would leave no Owner. The other ends of the moment are the
/// take-backs of an Owner's Grant this act had not seen. This act wins over one of them when that
/// one removes the root holder's Owner Grant and this one does not; with no root holder handed,
/// or neither touching the root holder, the act first in the order of the acts' ids wins. When
/// this act wins over every one, they count for nothing (their ends are taken off every entry)
/// and this one stands; otherwise this one is refused (`grant.last_owner`). The same Grants stand
/// in whichever order the fold meets them.
// TRIAL[grant-20]: "Vault's order of acts" is read as the order of the acts' ids, the order the lowerings of one moment are kept in; if Vault's one order is another, the Gate hands it.
fn keep_an_owner(part: &mut GrantPart, people: &PeoplePart, target: GrantId, d: &Decided) -> Result<(), Refusal> {
    let last = || refuse(words::LAST_OWNER, format!("this would take back the vault's last Owner's Grant; {}", core_people::start::LOCK_OUT_WAY));
    let (History::Ancestors(known), Some(this)) = (d.history, d.act_id) else { return Err(last()) };
    let of_root = |g: &GrantId| d.root_holder.is_some_and(|r| part.grants.get(g).is_some_and(|e| e.grant.holder == Holder::person(r)));
    let others: Vec<(ActId, GrantId)> = part
        .take_backs
        .values()
        .flatten()
        .filter(|(act, g)| *act != this && !known.contains(act) && part.grants.get(g).is_some_and(|e| is_owner_grant(&e.grant)))
        .copied()
        .collect();
    let wins = |(other, theirs): &(ActId, GrantId)| match (of_root(&target), of_root(theirs)) {
        (true, false) => false,
        (false, true) => true,
        _ => this < *other,
    };
    if others.is_empty() || !others.iter().all(wins) {
        return Err(last());
    }
    for (other, _) in &others {
        part.undo_end(*other);
    }
    if owners(part, people).is_empty() {
        return Err(last());
    }
    Ok(())
}

impl GrantPart {
    /// True when `act` currently stands as an active take-back in this part (not undone by the
    /// owner's ruling).
    pub fn has_take_back(&self, act: &ActId) -> bool {
        self.take_backs.values().any(|ends| ends.iter().any(|(a, _)| a == act))
    }

    /// Takes the end made by `act` off every entry and off the take-backs held: the act counts for
    /// nothing. An entry left with no end stands again, as it does in the order where the act was
    /// refused when met.
    fn undo_end(&mut self, act: ActId) {
        self.end_acts.remove(&act);
        for e in self.grants.values_mut() {
            if e.ends.remove(&act).is_none() {
                continue;
            }
            match e.ends.first_key_value().map(|(a, c)| (*a, *c)) {
                Some((first, how)) => (e.ended_by, e.cause) = (Some(first), Some(how)),
                None => (e.state, e.ended_by, e.cause) = (GrantState::Standing, None, None),
            }
        }
        for ends in self.take_backs.values_mut() {
            ends.retain(|(a, _)| *a != act);
        }
        self.take_backs.retain(|_, ends| !ends.is_empty());
        for hist in self.role_powers.values_mut() {
            for rec in hist.entries.values_mut() {
                rec.voided_by.remove(&act);
            }
            if let Some(rec) = &mut hist.linear {
                rec.voided_by.remove(&act);
            }
        }
    }
}

fn end_grant(part: &mut GrantPart, id: GrantId, by: Option<ActId>, cause: EndCause) -> Result<(), Refusal> {
    let e = part.grants.get_mut(&id).ok_or_else(|| refuse(words::UNKNOWN_GRANT, "no such Grant"))?;
    if e.state != GrantState::Ended {
        e.state = GRANT_LIFE.go(e.state, GrantMove::TakeBack, GrantState::Ended)?;
    }
    e.record_end(by, cause);
    Ok(())
}

/// "this Grant has lapsed": written by the first live machine whose own clock passed the end, at
/// `tick` (step 3, 1.8 "run out"). The act's own moment is the signer's clock.
fn lapse(part: &mut GrantPart, p: Lapse, d: &Decided, meta: Option<EndActMeta>) -> Result<(), Refusal> {
    let e = part.grants.get_mut(&p.grant).ok_or_else(|| refuse(words::UNKNOWN_GRANT, "no such Grant"))?;
    if e.state == GrantState::Ended {
        return Ok(());
    }
    let ends = e
        .grant
        .kind
        .ends()
        .ok_or_else(|| refuse(words::END_NOT_ALLOWED, "a Grant with no end date never runs out"))?;
    if d.at < ends {
        return Err(refuse(words::LAPSE_EARLY, "a lapse is written only after the Grant's end"));
    }
    e.state = GRANT_LIFE.go(e.state, GrantMove::RunOut, GrantState::Ended)?;
    e.record_end(d.act_id, EndCause::RanOut);
    part.remember_end(d.act_id, meta);
    Ok(())
}

/// True when this machine's own clock `now` is past the end of a Grant that ends by time: at
/// `tick` the Gate then writes the lapse entry, and a lapse entry that arrived from another machine
/// is folded only from then on ("A reader takes a lapse only when its own clock is past that expiry
/// too", ARCH-0086 1.6). Until then the judgement already refuses the Grant at `now >= end`.
// TRIAL[grant-10]: `fold_act` is handed no clock, so "a reader takes a lapse only when its own clock is past the end" is the Gate's to hold, by this test, before it folds the entry.
pub fn lapse_due(part: &GrantPart, grant: &GrantId, now: Moment) -> bool {
    part.grant(grant)
        .is_some_and(|(g, s)| s == GrantState::Standing && g.kind.ends().is_some_and(|ends| now >= ends))
}

fn own_data_give(part: &mut GrantPart, p: OwnDataGive, d: &Decided, people: &PeoplePart) -> Result<(), Refusal> {
    let about = signer(d)?;
    if p.holder == Holder::person(about) {
        return Err(refuse(words::EMPTY_GIVE, "a person needs no Grant over their own data"));
    }
    if p.powers.is_empty() {
        return Err(refuse(words::EMPTY_GIVE, "a Grant names at least one power"));
    }
    let mut state = GRANT_LIFE.go(GrantState::None, GrantMove::Give, GrantState::Standing)?;
    if !put_outs_unseen(&p.holder, people, d).is_empty() {
        state = GRANT_LIFE.go(state, GrantMove::TakeBack, GrantState::Ended)?;
    }
    let id = GrantId::of(&[&d.seed.to_stored()]);
    part.own_data.insert(id, (OwnDataGrant { id, about, holder: p.holder, powers: p.powers, reach: p.reach }, state));
    Ok(())
}

/// For "approve once" the pass is made on "a holder of the power, with an accepted proof"
/// (DEC-0006 `#model`, invariant 2): the signer must hold the power at the pass's reach.
/// `id` is the make act's own (a plain pass) or the ask's ([`pass_of_ask`]): a second pass for one
/// ask is refused like a replayed make, so an ask's go is carried by one pass (CK-1 with OP-1).
#[allow(clippy::too_many_arguments)]
fn pass_make(
    part: &mut GrantPart,
    p: PassMake,
    id: PassId,
    d: &Decided,
    people: &PeoplePart,
    table: Result<&RoleTable, &Refusal>,
    chain: &ParentChain,
) -> Result<(), Refusal> {
    let by = signer(d)?;
    let auth = authority(part, d);
    let (basis, _) = holds(
        &Holder::person(by),
        &p.power,
        &p.reach,
        &auth,
        table,
        people,
        chain,
        d.at,
        false,
    )?;
    check_pass_make_basis(&auth, &basis, &p.power)?;
    drop(auth);
    if part.passes.contains_key(&id) {
        return Err(refuse(words::PASS_EXISTS, "this pass was made before"));
    }
    let pass = Pass::make(id, p.holder, p.power, p.reach, p.effect, p.machine, p.ends, p.fork)?;
    part.passes.insert(id, pass);
    Ok(())
}

fn pass_move(part: &mut GrantPart, id: PassId, step: impl FnOnce(&Pass) -> Result<Pass, Refusal>) -> Result<(), Refusal> {
    let pass = part.passes.get(&id).ok_or_else(|| refuse(words::UNKNOWN_PASS, "no such pass"))?;
    let next = step(pass)?;
    part.passes.insert(id, next);
    Ok(())
}

/// "the one who made it, or a proved holder of that power" takes a live pass back.
fn pass_take_back(part: &mut GrantPart, p: PassTakeBack, d: &Decided, people: &PeoplePart) -> Result<(), Refusal> {
    let by = signer(d)?;
    let pass = part.passes.get(&p.pass).ok_or_else(|| refuse(words::UNKNOWN_PASS, "no such pass"))?;
    if pass.holder != Holder::person(by) && owner_grant_of(by, &authority(part, d), people).is_none() {
        return Err(refuse(words::NOT_YOURS_TO_TAKE_BACK, "only the holder or an Owner takes this pass back"));
    }
    pass_move(part, p.pass, Pass::take_back)
}

/// A pact widens what another vault may see: an explicit Owner act (ARCH-0043 `#guest-grants`:
/// "widening is an explicit owner act").
// PORTED FROM crates/oneiron-authority/src/authority/federation_pact.rs and crates/oneiron-authority/src/federation/pact_scope.rs (guest powers closed to read and propose, inside the pact's namespace, GR10).
fn pact_make(part: &mut GrantPart, p: PactMake, d: &Decided, people: &PeoplePart) -> Result<(), Refusal> {
    let by = signer(d)?;
    if owner_grant_of(by, &authority(part, d), people).is_none() {
        return Err(refuse(words::OWNER_ONLY, "only an Owner makes a pact with another vault"));
    }
    let id = PactId::of(&[&d.seed.to_stored()]);
    let mut moves = crate::pact::PactMoves::default();
    moves.made_in.extend(d.act_id);
    part.pacts.insert(id, Pact { id, peer_vault: p.peer_vault, made_by: by, standing: true, guests: BTreeMap::new(), moves });
    Ok(())
}

fn guest_give(part: &mut GrantPart, p: GuestGive, d: &Decided, people: &PeoplePart) -> Result<(), Refusal> {
    let by = signer(d)?;
    if owner_grant_of(by, &authority(part, d), people).is_none() {
        return Err(refuse(words::OWNER_ONLY, "only an Owner gives a guest Grant"));
    }
    if p.powers.is_empty() {
        return Err(refuse(words::EMPTY_GIVE, "a guest Grant reads or proposes"));
    }
    let pact = part.pacts.get_mut(&p.pact).ok_or_else(|| refuse(words::UNKNOWN_PACT, "no such pact"))?;
    if !crate::pact::gives_under(pact, d) {
        return Err(refuse(words::PACT_NOT_STANDING, "the pact has ended, or the act knows no terms both Owners signed"));
    }
    let state = GRANT_LIFE.go(GrantState::None, GrantMove::Give, GrantState::Standing)?;
    let id = GrantId::of(&[&d.seed.to_stored()]);
    pact.guests.insert(id, GuestGrant { id, guest: p.guest, powers: p.powers, place: p.place, state });
    // A give that meets an end folded before it ends at once, as it would had the end come after it.
    if pact.moves.is_empty() { Ok(()) } else { crate::pact::settle(pact) }
}

fn guest_take_back(part: &mut GrantPart, p: GuestTakeBack, d: &Decided, people: &PeoplePart) -> Result<(), Refusal> {
    let by = signer(d)?;
    let is_owner = owner_grant_of(by, &authority(part, d), people).is_some();
    let pact = part.pacts.get_mut(&p.pact).ok_or_else(|| refuse(words::UNKNOWN_PACT, "no such pact"))?;
    let g = pact.guests.get_mut(&p.grant).ok_or_else(|| refuse(words::UNKNOWN_GRANT, "no such guest Grant"))?;
    if g.state == GrantState::Ended {
        return Ok(());
    }
    if !is_owner && pact.made_by != by {
        return Err(refuse(words::NOT_YOURS_TO_TAKE_BACK, "an Owner of the host vault takes a guest Grant back"));
    }
    g.state = GRANT_LIFE.go(g.state, GrantMove::TakeBack, GrantState::Ended)?;
    Ok(())
}

fn pact_end(part: &mut GrantPart, p: PactEnd, d: &Decided, people: &PeoplePart) -> Result<(), Refusal> {
    let by = signer(d)?;
    let is_owner = owner_grant_of(by, &authority(part, d), people).is_some();
    let pact = part.pacts.get_mut(&p.pact).ok_or_else(|| refuse(words::UNKNOWN_PACT, "no such pact"))?;
    if !is_owner && pact.made_by != by {
        return Err(refuse(words::NOT_YOURS_TO_TAKE_BACK, "an Owner of the host vault ends a pact"));
    }
    pact.moves.legacy_ended_in.extend(d.act_id);
    crate::pact::end_by_owner(pact, d);
    pact.standing = false;
    crate::pact::end_guests(pact)
}

/// The check the Gate runs before it folds a People act that puts a person out: Grant alone cannot
/// stop People's "remove" of the last Owner (GR-5).
// TRIAL[grant-8]: GR-5 cannot live in Grant alone: People's own act puts a person out; the Gate must ask this before it folds that act.
pub fn would_leave_no_owner(person: PersonId, part: &GrantPart, people: &PeoplePart) -> bool {
    let left = owners(part, people);
    !left.is_empty() && left.iter().all(|p| *p == person)
}

// --- Holders that are not persons: a pack's own Grant, and the take-back of a holder ------------

/// The standing Grants of a holder, in id order: what the Gate takes back when a machine is
/// unpaired or a pack is removed (grant-1: Grant cannot tell a gone machine or pack from one that
/// is there). A person's yes over their own data given to the holder is not among them: only that
/// person or the holder takes it back.
// TRIAL[grant-18]: a person's yes over their own data given to a pack or a machine outlives its removal: only that person or the holder may take it back, and a removed pack signs nothing.
pub fn grants_of_holder(part: &GrantPart, holder: &Holder) -> Vec<GrantId> {
    part.standing_of(holder).into_iter().map(|g| g.id).collect()
}

/// The take-backs of every standing Grant of a holder, as drafts for the Gate to sign in the
/// commit that unpairs the machine or removes the pack. Each is folded like any take-back: the
/// signer must be the giver, an Owner, or a holder of `grant.take_back` there (GR-6: a Grant
/// already ended writes nothing).
pub fn take_back_drafts(part: &GrantPart, holder: &Holder) -> Vec<ActDraft> {
    grants_of_holder(part, holder).into_iter().map(|grant| ActDraft::of(act_kinds::TAKE_BACK, &TakeBack { grant })).collect()
}

/// The give of a pack's own Grant, for its jobs and hooks: "A Grant of its own for jobs and hooks:
/// given at install or later, shown, revocable" (DESIGN.md 4.3 item 13; 4.2 item 8; ARCH-0093 1.7,
/// SETTING-PACK-TRUST = A). The pack is the holder; the powers are what its declaration asks for
/// (`core_pack_api::GrantAsked::powers`, handed as plain values: Pack sits above Grant); the reach is
/// the Gate's (the install's place, or the whole vault). No role and no line maximum: a pack may
/// ship presets for its own verbs, not a kind of Grant. `None` when the pack asks for no power.
///
/// The give is judged like any give when it is folded: the one who signs it must hold every power
/// given there and may pass it on ("giving needs someone who holds what is given"), so an
/// install by someone who lacks one of them gives the pack nothing.
pub fn pack_give(pack: Id, asked: &BTreeSet<Name>, reach: Reach) -> Option<Give> {
    if asked.is_empty() {
        return None;
    }
    Some(Give::new(Holder::pack(pack), None, asked.clone(), reach, GrantKind::Ordinary))
}

/// [`pack_give`] as a draft of a signed act of kind [`act_kinds::GIVE`].
pub fn pack_give_draft(pack: Id, asked: &BTreeSet<Name>, reach: Reach) -> Option<ActDraft> {
    pack_give(pack, asked, reach).map(|g| ActDraft::of(act_kinds::GIVE, &g))
}

/// The chain of a Grant back to an Owner's Grant or a build's default (GR-10), nearest first.
pub fn chain_to_owner(part: &GrantPart, id: GrantId) -> Result<Vec<GrantId>, Refusal> {
    let mut chain = Vec::new();
    let mut at = id;
    for _ in 0..64 {
        let (grant, _) = part
            .grant(&at)
            .ok_or_else(|| refuse(words::NO_CHAIN_TO_OWNER, "a link of the chain is missing"))?;
        chain.push(at);
        if is_owner_grant(grant) || matches!(grant.giver, Giver::Build { .. } | Giver::Root) {
            return Ok(chain);
        }
        at = grant.parent.ok_or_else(|| {
            refuse(words::NO_CHAIN_TO_OWNER, "a Grant names no parent and no root")
        })?;
    }
    Err(refuse(words::NO_CHAIN_TO_OWNER, "the chain does not end"))
}

#[cfg(test)]
mod proposal_tests {
    mod membership {
        include!("membership_tests.rs");
    }

    use super::*;
    use crate::access::{paused};
    use crate::judge::{judge};
    use crate::role_table::default_role_table;
    use crate::rows::{GrantRow, KIND_GRANT, TABLE_GRANT, read_body};
    use core_base::fingerprint::{Id, Purpose};
    use core_rows::scope::Place;
    use core_rows::store::{Batch, Change, Draft, RowKey, Stamp, View};
    use core_secret::{KeyHandle, Keystore};
    use core_store::Store;
    use core_vault::{ActBody, SignedAct};

    const P: Purpose = Purpose::new("test.grant.proposal");

    fn tid(s: &str) -> Id {
        Id::of(P, &[s.as_bytes()])
    }

    fn world() -> Place {
        Place::whole_world(tid("world"))
    }

    struct Env {
        ks: Keystore,
        people: PeoplePart,
        keys: BTreeMap<&'static str, (PersonId, KeyHandle)>,
        part: GrantPart,
        table: Value,
        seq: u64,
        history: BTreeSet<ActId>,
        log: Vec<SignedAct>,
    }

    impl Env {
        fn new(humans: &[&'static str], agents: &[&'static str]) -> Env {
            let mut ks = Keystore::in_memory();
            let mut people = PeoplePart::default();
            let mut keys = BTreeMap::new();
            for n in humans {
                let p = PersonId::of(&[n.as_bytes()]);
                let h = ks.generate();
                people.admit(p, PersonKind::Human);
                people.bind_key(p, ks.public(&h).expect("key"));
                keys.insert(*n, (p, h));
            }
            for n in agents {
                let p = PersonId::of(&[n.as_bytes()]);
                let h = ks.generate();
                people.admit(p, PersonKind::Agent);
                people.bind_key(p, ks.public(&h).expect("key"));
                keys.insert(*n, (p, h));
            }
            let mut env = Env {
                ks,
                people,
                keys,
                part: GrantPart::default(),
                table: default_role_table(),
                seq: 0,
                history: BTreeSet::new(),
                log: Vec::new(),
            };
            let first = env.person(humans[0]);
            let fg = FirstGrants {
                first_person: first,
                defaults: vec![],
                build_table: [9; 32],
            };
            let act = env.sign(humans[0], act_kinds::FIRST_GRANTS, payload(&fg), 1);
            env.fold(&act).expect("first grants");
            env
        }

        fn person(&self, n: &str) -> PersonId {
            self.keys[n].0
        }

        fn holder(&self, n: &str) -> Holder {
            Holder::person(self.person(n))
        }

        fn sign(&mut self, by: &str, kind: Name, bytes: Vec<u8>, at: u64) -> SignedAct {
            self.seq += 1;
            let h = self.keys[by].1;
            let body = ActBody {
                vault: None,
                kind,
                payload: bytes,
                signer: self.ks.public(&h).expect("key"),
                seq: self.seq,
                parents: vec![],
                at: Moment(at),
                actor: None,
            };
            SignedAct::sign(body, &self.ks, &h).expect("sign")
        }

        fn fold(&mut self, act: &SignedAct) -> Result<(), Refusal> {
            let known = self.history.clone();
            fold_act(
                &mut self.part,
                act,
                &self.people,
                &self.table,
                &ParentChain::default(),
                &known,
            )?;
            self.history.insert(act.id());
            self.log.push(act.clone());
            Ok(())
        }

        fn refold(&self) -> GrantPart {
            let mut fresh = GrantPart::default();
            let mut known = BTreeSet::new();
            for act in &self.log {
                fold_act(
                    &mut fresh,
                    act,
                    &self.people,
                    &self.table,
                    &ParentChain::default(),
                    &known,
                )
                .expect("signed refold");
                known.insert(act.id());
            }
            fresh
        }
    }

    #[test]
    fn old_grant_kind_bytes_stay_exact_and_proposal_round_trips() {
        // Older GrantKind variants keep exact positional discriminant indices 0..=5.
        assert_eq!(postcard::to_allocvec(&GrantKind::Ordinary).unwrap(), vec![0]);
        assert_eq!(
            postcard::to_allocvec(&GrantKind::Delegate { ends: Moment(7) }).unwrap(),
            vec![1, 7]
        );
        assert_eq!(
            postcard::to_allocvec(&GrantKind::Support { ends: Moment(8) }).unwrap(),
            vec![2, 8]
        );
        assert_eq!(
            postcard::to_allocvec(&GrantKind::ComputePermit { ends: Moment(9) }).unwrap(),
            vec![3, 9]
        );
        assert_eq!(
            postcard::to_allocvec(&GrantKind::OrdinaryEnding { end: EndChoice::Default }).unwrap(),
            vec![4, 0]
        );
        assert_eq!(
            postcard::to_allocvec(&GrantKind::DelegateEnding { end: EndChoice::Never }).unwrap(),
            vec![5, 2]
        );

        // GrantKind::Proposal uses discriminant 6 and round-trips inside Give & GrantRow.
        let holder = Holder::person(PersonId::of(&[b"agent-bytes"]));
        for (end, end_bytes) in [
            (EndChoice::Default, vec![6, 0]),
            (EndChoice::At(Moment(55)), vec![6, 1, 55]),
            (EndChoice::Never, vec![6, 2]),
        ] {
            let kind = GrantKind::Proposal { end };
            assert_eq!(postcard::to_allocvec(&kind).unwrap(), end_bytes);
            let give = Give::new(
                holder,
                None,
                BTreeSet::from([powers::WORK]),
                Reach::At(world()),
                kind,
            );
            let encoded = postcard::to_allocvec(&give).unwrap();
            let decoded: Give = postcard::from_bytes(&encoded).unwrap();
            assert_eq!(decoded, give);
        }

        // Both row writers (positional and canonical in_form) read back GrantKind::Proposal.
        let grant = Grant::new(
            GrantId::of(&[b"pg"]),
            holder,
            None,
            BTreeSet::from([powers::WORK]),
            Reach::At(world()),
            Giver::Person(PersonId::of(&[b"owner-bytes"])),
            None,
            GrantKind::Proposal {
                end: EndChoice::At(Moment(123)),
            },
        );
        let row_body = GrantRow::vault(grant.clone(), GrantState::Standing);
        let key = RowKey::by_id(TABLE_GRANT, grant.id.0);
        let drafts = [
            crate::rows::draft(key.clone(), KIND_GRANT, world(), &row_body),
            Draft::in_form(key.clone(), KIND_GRANT, world(), &row_body).expect("stored form"),
        ];
        let stamp = Stamp {
            who: tid("u"),
            when: Moment(1),
            basis: tid("r"),
            machine: tid("m"),
        };
        for draft in drafts {
            let (store, mut write) = Store::open_in_memory();
            write
                .apply(Change::from_batch(Batch::new().put(draft), &stamp))
                .expect("put");
            let row = store.snapshot().get(&key).expect("row");
            assert_eq!(read_body::<GrantRow>(&row), Some(row_body.clone()));
        }
    }

    #[test]
    fn proposal_grant_fold_rules_refold_and_no_pass_on() {
        let mut env = Env::new(&["ada", "ben"], &["scout", "pilot"]);
        let scout = env.holder("scout");
        let pilot = env.holder("pilot");
        let ben = env.holder("ben");
        let pack = Holder::pack(tid("pack"));
        let machine = Holder::machine(tid("machine"));

        // Default end never folds unresolved; past end is refused.
        for bad in [
            GrantKind::Proposal { end: EndChoice::Default },
            GrantKind::Proposal { end: EndChoice::At(Moment(5)) },
        ] {
            let g = Give::new(scout, None, BTreeSet::from([powers::WORK]), Reach::Vault, bad);
            let act = env.sign("ada", act_kinds::GIVE, payload(&g), 10);
            assert_eq!(env.fold(&act).unwrap_err().word, words::END_NOT_ALLOWED);
        }

        // Role is forbidden on a proposal Grant.
        let with_role = Give::new(
            scout,
            Some(roles::MEMBER),
            BTreeSet::new(),
            Reach::Vault,
            GrantKind::Proposal { end: EndChoice::Never },
        );
        let act = env.sign("ada", act_kinds::GIVE, payload(&with_role), 10);
        assert_eq!(env.fold(&act).unwrap_err().word, words::NOT_A_KIND_OF_GRANT);

        // Human, pack, and machine holders are forbidden on a proposal Grant.
        for bad_holder in [ben, pack, machine] {
            let g = Give::new(
                bad_holder,
                None,
                BTreeSet::from([powers::WORK]),
                Reach::Vault,
                GrantKind::Proposal { end: EndChoice::Never },
            );
            let act = env.sign("ada", act_kinds::GIVE, payload(&g), 10);
            assert_eq!(env.fold(&act).unwrap_err().word, words::NOT_A_KIND_OF_GRANT);
        }

        // Valid proposal Grant to agent with explicit powers (including GIVE to test no pass-on).
        let prop_give = Give::new(
            scout,
            None,
            BTreeSet::from([powers::GIVE, powers::WORK, powers::READ]),
            Reach::Vault,
            GrantKind::Proposal {
                end: EndChoice::At(Moment(500)),
            },
        );
        let prop_act = env.sign("ada", act_kinds::GIVE, payload(&prop_give), 10);
        env.fold(&prop_act).expect("proposal grant folds");
        let prop_id = GrantId::of(&[&prop_act.id().0.to_stored()]);

        // Signed re-fold preserves GrantKind::Proposal identically.
        let refolded = env.refold();
        let (re_grant, re_state) = refolded.grant(&prop_id).expect("refolded grant");
        assert_eq!(re_state, GrantState::Standing);
        assert_eq!(
            re_grant.kind,
            GrantKind::Proposal {
                end: EndChoice::At(Moment(500))
            }
        );

        // Agent cannot pass proposal powers on in any GrantKind, nor mint a one-time pass.
        for (target, kind) in [
            (ben, GrantKind::Ordinary),
            (ben, GrantKind::OrdinaryEnding { end: EndChoice::Never }),
            (ben, GrantKind::Delegate { ends: Moment(200) }),
            (pilot, GrantKind::Proposal { end: EndChoice::At(Moment(200)) }),
        ] {
            let pass_on =
                Give::new(target, None, BTreeSet::from([powers::WORK]), Reach::Vault, kind);
            let act = env.sign("scout", act_kinds::GIVE, payload(&pass_on), 20);
            assert_eq!(env.fold(&act).unwrap_err().word, words::GIVER_LACKS_POWER);
        }
        let pass_make = PassMake {
            holder: ben,
            power: powers::WORK,
            reach: Reach::Vault,
            effect: tid("eff"),
            machine: tid("m"),
            ends: None,
            fork: None,
        };
        let pm_act = env.sign("scout", act_kinds::PASS_MAKE, payload(&pass_make), 20);
        assert_eq!(env.fold(&pm_act).unwrap_err().word, words::GIVER_LACKS_POWER);

        // Widening cannot convert Proposal into Ordinary.
        let bad_widen = Give::new(
            scout,
            None,
            BTreeSet::from([powers::WORK]),
            Reach::Vault,
            GrantKind::Ordinary,
        )
        .widening(prop_id);
        let act = env.sign("ada", act_kinds::GIVE, payload(&bad_widen), 25);
        assert_eq!(env.fold(&act).unwrap_err().word, words::NOT_A_KIND_OF_GRANT);

        // Narrowing, expiry, lapse, and pause match ordinary rules.
        let narrow = Narrow {
            grant: prop_id,
            at: Reach::Vault,
            removes: BTreeSet::from([powers::WORK]),
            lower_maxima: BTreeMap::new(),
        };
        let n_act = env.sign("ada", act_kinds::NARROW, payload(&narrow), 30);
        env.fold(&n_act).expect("narrow proposal grant");
        let eval = |power: &Name, at: u64| {
            judge(
                &scout,
                power,
                &Reach::Vault,
                &env.part,
                &env.table,
                &env.people,
                &ParentChain::default(),
                Moment(at),
            )
        };
        assert!(!eval(&powers::WORK, 35).is_yes());
        assert!(eval(&powers::READ, 35).is_yes());
        assert!(!eval(&powers::READ, 500).is_yes());

        let (g_live, _) = env.part.grant(&prop_id).unwrap();
        assert_eq!(
            paused(
                g_live,
                Some(Moment(10)),
                &Value::Int(100),
                &env.people,
                Moment(110),
            )
            .unwrap_err()
            .word,
            words::PAUSED
        );

        let lapse = Lapse { grant: prop_id };
        let l_act = env.sign("ada", act_kinds::LAPSE, payload(&lapse), 500);
        env.fold(&l_act).expect("proposal grant lapses at end");
        assert_eq!(env.part.grant(&prop_id).unwrap().1, GrantState::Ended);
    }

    // Guards against a proposal Grant reading as an Owner's open key for a risky Setting key.
    #[test]
    fn a_proposal_grant_is_never_an_owners_grant_naming_a_setting_key() {
        let mut env = Env::new(&["ada", "ben"], &["scout"]);
        let scout = env.holder("scout");
        let key = Name::new("checkin.guard.erase");
        let key_power = crate::judge::setting_key_power(&key).expect("key power");
        let p_give = Give::new(scout, None, BTreeSet::from([powers::WORK, key_power.clone()]), Reach::Vault, GrantKind::Proposal { end: EndChoice::Never });
        let p_act = env.sign("ada", act_kinds::GIVE, payload(&p_give), 10);
        env.fold(&p_act).expect("proposal grant");
        let naming = |part: &GrantPart, people: &PeoplePart| crate::judge::owner_grants_naming(&scout, &key, &Reach::Vault, part, people, &ParentChain::default(), Moment(20));
        assert!(naming(&env.part, &env.people).is_empty(), "a proposal never names an Owner's open key");
        let o_give = Give::new(scout, None, BTreeSet::from([key_power]), Reach::Vault, GrantKind::Ordinary);
        let o_act = env.sign("ada", act_kinds::GIVE, payload(&o_give), 15);
        env.fold(&o_act).expect("ordinary grant");
        assert_eq!(naming(&env.part, &env.people), vec![GrantId::of(&[&o_act.id().0.to_stored()])]);
    }

    // Guards against an agent delegating a proposal Grant's powers onward as if granted.
    #[test]
    fn a_delegate_under_a_proposal_grant_gives_no_power() {
        let mut env = Env::new(&["ada", "ben"], &["scout"]);
        let (scout, ben) = (env.holder("scout"), env.holder("ben"));
        let p_give = Give::new(scout, None, BTreeSet::from([powers::WORK]), Reach::Vault, GrantKind::Proposal { end: EndChoice::Never });
        let p_act = env.sign("ada", act_kinds::GIVE, payload(&p_give), 10);
        env.fold(&p_act).expect("proposal grant");
        let prop_id = GrantId::of(&[&p_act.id().0.to_stored()]);
        let mut crafted = env.part.clone();
        let del = Grant::new(GrantId::of(&[b"crafted-delegate"]), ben, None, BTreeSet::from([powers::WORK]), Reach::Vault, Giver::Person(env.person("scout")), Some(prop_id), GrantKind::Delegate { ends: Moment(999) });
        crafted.insert(del, GrantState::Standing, None);
        let verdict = judge(&ben, &powers::WORK, &Reach::Vault, &crafted, &env.table, &env.people, &ParentChain::default(), Moment(30));
        assert_eq!(verdict.into_result().unwrap_err().word, words::MISSING_POWER);
    }
}
