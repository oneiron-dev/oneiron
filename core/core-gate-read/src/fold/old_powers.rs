//! Deterministic translation of legacy `owner_open` Setting slots and live Owner-parented
//! `setting.key.<K>` Grants into the Grant fold, plus the active registered act-power descriptor
//! feed from in-force pinned declarations.
//!
//! No migration verb, no Owner online, no per-machine issuance, no re-signing, and no Setting
//! write: both `Folded::from_log` and `Folded::from_rows` (read-only rebuilds, incremental
//! receive, late refold, and later rooting) derive the exact same Grant state.

use crate::folded::Folded;
use core_base::fingerprint::Id;
use core_base::register::Name;
use core_decls::grant::{Holder, owner_open_key};
use core_decls::setting::{CompareRule, KeyDecl, PlaceKind, SetBy, SlotStanding, Value, ValueType};
use core_grant::judge::is_owner_grant;
use core_grant::{
    ActPowerDescriptor, Giver, GrantId, GrantState, LegacyOpeningGrant, legacy_opening_grant_id,
};
use core_pack::{CORE, PackState, Tables};
use core_pack_api::{Callers, Pin};
use core_people::PersonId;
use core_rows::store::View;
use core_setting::{SettingPlace, SlotId, SlotRead};
use core_vault::{ActId, log};
use std::collections::{BTreeMap, BTreeSet};

/// Exact historical declaration shape for a vault-level risky `owner_open` Setting key.
/// A spelling alone, an ordinary guard key, a non-Bool key, a default-true key, or a key
/// declared at a non-Vault place is inert and never normalized.
pub fn is_valid_legacy_owner_open_decl(decl: &KeyDecl) -> bool {
    decl.value_type == ValueType::Bool
        && decl.default == Value::Bool(false)
        && decl.strictest == Value::Bool(false)
        && decl.rule == CompareRule::FalseIsStricter
        && decl.set_by == SetBy::Risky
        && decl.places == [PlaceKind::Vault]
}

/// Computes the exact in-force pinned declarations for this store view and folded install pins.
///
/// - `core` is always active when present in `tables.pins`.
/// - A pack with a `pack.catalogue` row is active ONLY when `row.state == PackState::Active`,
///   `row.pin_in_force()` resolves to a verified `Pin` in `tables.pins`, and its held declaration
///   decodes under that pin hash (Off, Removed, Candidate, or NoPinInForce packs never participate).
/// - On a log-only replay without catalogue rows, a rooted vault's signed `ACT_INSTALL` pins in
///   `folded_pins` matching `tables.pins` participate.
///
/// A pin of `tables.pins` is the hash of a declaration the tables were built of: a row that holds the bytes of that
/// hash holds that declaration, and it is not decoded again here (each receive asks this for every pack).
pub fn active_in_force_pins(
    view: &dyn View,
    tables: &Tables,
    folded_pins: &BTreeMap<Name, BTreeSet<[u8; 32]>>,
    rooted: bool,
) -> BTreeMap<Name, Pin> {
    let mut out = BTreeMap::new();
    if let Some(core_pin) = tables.pins.iter().find(|p| p.name == CORE) {
        out.insert(CORE, core_pin.clone());
    }
    let (rows, _unreadable) = core_pack::read_catalogue(view);
    let mut in_catalogue = BTreeSet::new();
    for row in rows {
        let name = row.name().clone();
        if name == CORE {
            continue;
        }
        in_catalogue.insert(name.clone());
        if row.state != PackState::Active {
            continue;
        }
        let Some(pin) = row.pin_in_force() else {
            continue;
        };
        if !tables.pins.contains(&pin) || !row.holds(&pin.hash) {
            continue;
        }
        debug_assert!(
            row.declaration(&pin.hash).is_ok(),
            "a pin of the tables names a declaration that reads"
        );
        out.insert(name, pin);
    }
    if rooted {
        for (name, hashes) in folded_pins {
            if *name == CORE || in_catalogue.contains(name) {
                continue;
            }
            if let Some(pin) = tables
                .pins
                .iter()
                .find(|p| p.name == *name && hashes.contains(&p.hash.0))
            {
                out.insert(name.clone(), pin.clone());
            }
        }
    }
    out
}

/// Builds the active registered [`ActPowerDescriptor`] feed from `tables` and an explicit map of
/// in-force pinned declarations:
/// - Active declared `act_powers` supply exact verb, ordinary power, branch power (`x.power.y`),
///   risky mark, guarded loss (when shut), and shipped start roles (from declared pack
///   `role_presets` or core's default role rows in `grant.role_scope`).
/// - Old pinned declarations that still carry legacy vault-level risky `owner_open` keys continue
///   to produce legacy descriptors with empty `role_defaults` so old vaults keep working.
pub fn descriptors_from_pins(
    tables: &Tables,
    in_force_pins: &BTreeMap<Name, Pin>,
) -> Vec<ActPowerDescriptor> {
    let core_role_defaults = tables
        .keys
        .get(&core_grant::KEY_ROLE_TABLE)
        .and_then(|decl| core_grant::RoleTable::read(&decl.default).ok());

    let mut out = Vec::new();
    let mut seen_verbs = BTreeSet::new();

    // 1. Active declared `act_powers` (primary source).
    for declared in tables.act_powers.iter() {
        let Some(pin) = in_force_pins.get(&declared.owner) else {
            continue;
        };
        if !tables.pins.contains(pin) {
            continue;
        }
        let ap = &declared.what;
        let Some(verb_declared) = tables.verbs.declared(&ap.verb) else {
            continue;
        };
        if verb_declared.owner != declared.owner {
            continue;
        }
        let verb = &verb_declared.what.decl;
        if verb.callers == Callers::CoreOnly || verb.fills.is_some() {
            continue;
        }
        let mut role_defaults = BTreeSet::new();
        if !ap.is_shut() {
            if declared.owner == CORE {
                if let Some(table) = &core_role_defaults {
                    for role in table.roles() {
                        if *role != core_decls::grant::roles::OWNER
                            && table
                                .powers_of(role)
                                .is_some_and(|ps| ps.contains(&ap.power))
                        {
                            role_defaults.insert(role.clone());
                        }
                    }
                }
            } else {
                for (role, powers) in &tables.role_presets {
                    if *role != core_decls::grant::roles::OWNER && powers.contains(&ap.power) {
                        role_defaults.insert(role.clone());
                    }
                }
            }
        }
        let legacy_key = owner_open_key(verb.name.as_str());
        if let Ok(desc) = ActPowerDescriptor::new(
            declared.owner.clone(),
            Some(pin.hash.0),
            verb.name.clone(),
            verb.power.clone(),
            ap.power.clone(),
            legacy_key,
            role_defaults,
            ap.risky,
            ap.loss,
        ) {
            seen_verbs.insert(verb.name.clone());
            out.push(desc);
        }
    }

    // 2. Old-pin compatibility fallback for verbs not yet migrated to `act_powers`.
    for declared in tables.verbs.iter() {
        if seen_verbs.contains(&declared.name) {
            continue;
        }
        let Some(pin) = in_force_pins.get(&declared.owner) else {
            continue;
        };
        if !tables.pins.contains(pin) {
            continue;
        }
        let verb = &declared.what.decl;
        if verb.callers == Callers::CoreOnly || verb.fills.is_some() {
            continue;
        }
        let Some(key) = owner_open_key(verb.name.as_str()) else {
            continue;
        };
        if tables.keys.owner_of(&key) != Some(&declared.owner) {
            continue;
        }
        let Some(key_decl) = tables.keys.get(&key) else {
            continue;
        };
        if !is_valid_legacy_owner_open_decl(key_decl) {
            continue;
        }
        if let Ok(desc) = ActPowerDescriptor::from_legacy_registration(
            declared.owner.clone(),
            Some(pin.hash.0),
            verb.name.clone(),
            verb.power.clone(),
            key,
            verb.losses.first().copied(),
        ) {
            out.push(desc);
        }
    }
    out
}

/// Active registered [`ActPowerDescriptor`]s for `(folded, tables)`.
///
/// When `folded` was built through `from_log`, `from_rows`, or `refresh_active_catalogue`, uses
/// its folded in-force catalogue pins strictly (excluding Off/Removed/Candidate/uninstalled packs).
/// For hand-built test fixtures starting from `Folded::empty()`, falls back to `core`'s pin alone.
pub fn active_descriptors_for(folded: &Folded, tables: &Tables) -> Vec<ActPowerDescriptor> {
    if folded.values.catalogue_loaded {
        return folded.values.active_descriptors.as_ref().clone();
    }
    let mut pins = BTreeMap::new();
    if let Some(core_pin) = tables.pins.iter().find(|p| p.name == CORE) {
        pins.insert(CORE, core_pin.clone());
    }
    descriptors_from_pins(tables, &pins)
}

fn live_owner_grant_of(f: &Folded, person: PersonId) -> Option<GrantId> {
    if !f.people.is_in(&person) {
        return None;
    }
    f.grant
        .standing_of(&Holder::person(person))
        .into_iter()
        .find(|g| is_owner_grant(g))
        .map(|g| g.id)
}

fn originating_signer_for_slot(
    f: &Folded,
    view: &dyn View,
    key: &Name,
    canonical_head: Id,
) -> (Giver, Option<GrantId>) {
    if let Some((giver, parent)) = f.values.setting_act_signers.get(&canonical_head) {
        return (*giver, *parent);
    }
    if f.rooted {
        if let Some(act) = log::act(view, &ActId(canonical_head)) {
            if let Some(p) = f.people.person_of_key(&act.body.signer) {
                return (Giver::Person(p), live_owner_grant_of(f, p));
            }
            if f.vault.root().is_some_and(|r| r.key == act.body.signer)
                && let Some(first) = f.people.first_person()
            {
                return (Giver::Person(first), live_owner_grant_of(f, first));
            }
        }
        return (Giver::Root, None);
    }
    // Unrooted one-machine store: read originating actor from the Setting row's stamp.
    if let Some(row) = view.get(&core_setting::value_row_key(key, &SettingPlace::Vault)) {
        let who = PersonId(row.stamp.who);
        if f.people.is_in(&who) {
            return (Giver::Person(who), live_owner_grant_of(f, who));
        }
    }
    (Giver::Root, None)
}

/// Deterministically synchronizes Grant's imported `grant.role_scope`, derived `LegacyOpeningGrant`
/// sources, and translated `setting.key.<K>` Grant act powers on `f`.
pub fn sync_folded_grant_translations(
    f: &mut Folded,
    view: &dyn View,
    tables: &Tables,
    refresh_catalogue: bool,
) {
    if refresh_catalogue || !f.values.catalogue_loaded {
        let pins = active_in_force_pins(view, tables, &f.pins, f.rooted);
        let descriptors = descriptors_from_pins(tables, &pins);
        let by_verb: BTreeMap<Name, usize> = descriptors
            .iter()
            .enumerate()
            .map(|(i, d)| (d.verb().clone(), i))
            .collect();
        f.values.active_pins = std::sync::Arc::new(pins);
        f.values.active_descriptors = std::sync::Arc::new(descriptors);
        f.values.active_descriptors_by_verb = std::sync::Arc::new(by_verb);
        f.values.catalogue_loaded = true;
    }

    if tables.keys.get(&core_grant::KEY_ROLE_TABLE).is_some() {
        f.grant.import_role_table(&f.values.role_value);
    } else {
        f.grant.clear_imported_role_table();
    }

    // 1. Normalize registered historical settled-true `owner_open` Setting slots.
    let mut active_legacy = Vec::new();
    for desc in f.values.active_descriptors.as_ref() {
        let Some(key) = desc.legacy_key() else {
            continue;
        };
        let slot = SlotId {
            key: key.clone(),
            place: SettingPlace::Vault,
        };
        if !f.setting.has_slot(&slot) {
            continue;
        }
        // Use declared legacy key when present (old pin), else synthesize the historical
        // vault-level risky Bool key shape so upgraded vaults still translate old settled slots.
        let synthesized;
        let key_decl = match tables.keys.get(key) {
            Some(decl) => {
                if !is_valid_legacy_owner_open_decl(decl) {
                    continue;
                }
                decl
            }
            None => {
                synthesized = KeyDecl::new(
                    key.clone(),
                    Value::Bool(false),
                    Value::Bool(false),
                    CompareRule::FalseIsStricter,
                )
                .at(&[PlaceKind::Vault])
                .risky();
                &synthesized
            }
        };
        if f.setting.mark(key).unwrap_or(key_decl.set_by) != SetBy::Risky {
            continue;
        }
        // Snapshots trace this read even though both the accepted default and fallback are false.
        let _ = view.get(&core_setting::default_row_key(key));
        let empty = SlotRead::Value(Value::Bool(false));
        let settled_true = matches!(
            f.setting.read_decl(&slot, key_decl, &empty),
            (SlotRead::Value(Value::Bool(true)), SlotStanding::Settled)
        );
        if !settled_true {
            continue;
        }
        let mut heads = f.setting.heads(&slot);
        heads.sort();
        heads.dedup();
        if heads.is_empty() {
            continue;
        }
        let id = legacy_opening_grant_id(f.vault.vault(), desc.verb(), desc.branch_power(), &heads);
        let (giver, parent) = originating_signer_for_slot(f, view, key, heads[0]);
        active_legacy.push(LegacyOpeningGrant {
            id,
            verb: desc.verb().clone(),
            ordinary_power: desc.ordinary_power().clone(),
            branch_power: desc.branch_power().clone(),
            legacy_key: key.clone(),
            giver,
            parent,
            source_ids: heads,
            state: GrantState::Standing,
        });
    }
    f.grant.sync_legacy_openings(active_legacy);

    // 2. Translate live Owner-parented `setting.key.<K>` Grants into act powers on the same Grant.
    f.grant
        .sync_translated_grants(&f.values.active_descriptors, &f.people);
}

/// Private historical replay decoder for an old vault-level risky `owner_open` Setting slot at an
/// act's own parents (`act`), never consulted for live verdicts.
///
/// Replays accepted default (`false`), marks, replacements, clears, proposals, and concurrent
/// heads strictly within `act`'s causal ancestors, computes the canonical `GrantId`, and verifies
/// that no proved/folded `TAKE_BACK` of that `GrantId` reaches `act`.
pub(crate) fn historical_legacy_opening_at(
    f: &Folded,
    desc: &ActPowerDescriptor,
    act: &core_grant::ActAt<'_>,
) -> Option<LegacyOpeningGrant> {
    let key = desc.legacy_key()?;
    let slot = SlotId {
        key: key.clone(),
        place: SettingPlace::Vault,
    };
    if !f.setting.has_slot(&slot) {
        return None;
    }
    let mut ancestors = BTreeSet::new();
    for parent in act.parents {
        ancestors.insert(parent.0);
        ancestors.extend(act.ancestry.ancestors(parent).into_iter().map(|a| a.0));
    }
    if f.setting
        .mark_among(key, &ancestors)
        .unwrap_or(SetBy::Risky)
        != SetBy::Risky
    {
        return None;
    }
    let decl = KeyDecl::new(
        key.clone(),
        Value::Bool(false),
        Value::Bool(false),
        CompareRule::FalseIsStricter,
    )
    .at(&[PlaceKind::Vault])
    .risky();
    let (read, standing, mut heads) = f.setting.read_decl_among(
        &slot,
        &decl,
        &SlotRead::Value(Value::Bool(false)),
        &ancestors,
    );
    if read != SlotRead::Value(Value::Bool(true)) || standing != SlotStanding::Settled {
        return None;
    }
    heads.sort();
    heads.dedup();
    if heads.is_empty() {
        return None;
    }
    let id = legacy_opening_grant_id(f.vault.vault(), desc.verb(), desc.branch_power(), &heads);
    if f.grant.is_legacy_opening_ended_for_act(&id, act) {
        return None;
    }
    let (giver, parent) = f
        .values
        .setting_act_signers
        .get(&heads[0])
        .copied()
        .unwrap_or((Giver::Root, None));
    Some(LegacyOpeningGrant {
        id,
        verb: desc.verb().clone(),
        ordinary_power: desc.ordinary_power().clone(),
        branch_power: desc.branch_power().clone(),
        legacy_key: key.clone(),
        giver,
        parent,
        source_ids: heads,
        state: GrantState::Standing,
    })
}

#[cfg(test)]
mod tests;
