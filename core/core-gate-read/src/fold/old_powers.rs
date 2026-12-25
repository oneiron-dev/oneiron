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
use core_setting::{DefaultRow, SettingPlace, SlotId, SlotRead};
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
        if !tables.pins.contains(&pin) || row.declaration(&pin.hash).is_err() {
            continue;
        }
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
        // Verify declaring namespace matches the verb's owner.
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
        // Replay accepted default under original rules (strictest = false if missing/unreadable/wider).
        let empty = match view
            .get(&core_setting::default_row_key(key))
            .and_then(|r| r.read::<DefaultRow>())
        {
            Some(d)
                if d.key == *key
                    && core_setting::value_fits(key_decl, &d.value)
                    && d.value == Value::Bool(false) =>
            {
                SlotRead::Value(d.value)
            }
            _ => SlotRead::Value(Value::Bool(false)),
        };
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
mod tests {
    use super::*;
    use crate::fold::{FoldOutcome, fold_one, fold_run};
    use crate::folded::FoldContext;
    use crate::types::{CoreFacts, ReadState, Times};
    use crate::verbs::VerbTable;
    use core_base::fingerprint::{Id, Purpose};
    use core_decls::grant::{Holder, powers, roles};
    use core_decls::setting::{CompareRule, KeyDecl, Loss, PlaceKind, SetBy, Value};
    use core_grant::fold::{FirstGrants, Give, act_kinds as grant_kinds, payload as grant_payload};
    use core_grant::{
        ActPowerBasis, ActPowerBinding, ActPowerSource, GrantId, GrantKind, Reach, RolePowerCell,
        RolePowerChange,
    };
    use core_pack::{Tables, put_together};
    use core_pack_api::{Access, Declaration, PlaceFrom, ShownTo, Undo, VerbDecl, Version};
    use core_people::acts::{
        Admitted, KIND_KEY_ENROLLED, KIND_PERSON_ADMITTED, KeyClass, KeyEnrolment,
        PURPOSE_KEY_POSSESSION, possession_message,
    };
    use core_people::{PersonId, PersonKind};
    use core_project::{ProjectId, Revision, RevisionKind, Seats, SignedRevision, Slice};
    use core_rows::replica::CopyState;
    use core_rows::scope::{Axis, Moment, Place};
    use core_rows::store::{Batch, Change, Stamp};
    use core_secret::{KeyHandle, Keystore, PublicKey};
    use core_setting::{
        ACT_MOVE_MARK, ACT_SET, MarkMove, SettingActPayload, SettingPlace, SlotWrite,
    };
    use core_store::{Store, WriteHandle};
    use core_vault::{ActBody, ActId, SignedAct, VaultId, log};
    use std::sync::Arc;

    const P: Purpose = Purpose::new("test.gate_read.old_powers");

    fn tid(label: &str) -> Id {
        Id::of(P, &[label.as_bytes()])
    }

    fn world() -> Place {
        Place::whole_world(tid("world"))
    }

    fn stamp() -> Stamp {
        Stamp {
            who: tid("gate"),
            when: Moment(1),
            basis: tid("rcpt"),
            machine: tid("m"),
        }
    }

    fn verb_decl(name: &'static str, power: &'static str, effect: &'static str) -> VerbDecl {
        VerbDecl {
            name: Name::new(name),
            input: Name::new("test.in"),
            output: Name::new("test.out"),
            access: Access::Write {
                class: core_checkin::classes::REVERSIBLE_WORK,
                undo: Undo::Unstated,
            },
            effects: vec![Name::new(effect)],
            losses: vec![Loss::SecretLeaving],
            place: PlaceFrom::Call,
            shows_to: ShownTo::Caller,
            money: None,
            answer_not_kept: false,
            power: Name::new(power),
            reads_recipients: false,
            ports: Vec::new(),
            on_outcome: None,
            fills: None,
            callers: Callers::HoldersOfPower,
            logged_in: None,
        }
    }

    fn core_with_set_name() -> Declaration {
        let mut d = Declaration::new(Name::new("core"), Version::new(1, 0, 0));
        d.body = core_pack_api::BodyForm::Compiled;
        d.effects.push(core_pack_api::EffectDecl {
            name: Name::new("machine.eff"),
            guarded: false,
        });
        d.verbs.push(verb_decl(
            "machine.set_name",
            "machine.set_name",
            "machine.eff",
        ));
        d.keys.push(
            KeyDecl::new(
                core_grant::KEY_ROLE_TABLE,
                core_grant::default_role_table(),
                Value::Map(BTreeMap::new()),
                CompareRule::NotComparable,
            )
            .at(&[PlaceKind::Vault])
            .risky(),
        );
        d.keys.push(
            KeyDecl::new(
                Name::new("machine.owner_open.set_name"),
                Value::Bool(false),
                Value::Bool(false),
                CompareRule::FalseIsStricter,
            )
            .at(&[PlaceKind::Vault])
            .risky(),
        );
        // Malformed / inert legacy shapes: wrong type, wrong default, non-risky, wrong place.
        d.verbs.push(verb_decl(
            "machine.bad_normal",
            "machine.bad_normal",
            "machine.eff",
        ));
        d.keys.push(
            KeyDecl::new(
                Name::new("machine.owner_open.bad_normal"),
                Value::Bool(false),
                Value::Bool(false),
                CompareRule::FalseIsStricter,
            )
            .at(&[PlaceKind::Vault]),
        );
        d.verbs.push(verb_decl(
            "machine.bad_place",
            "machine.bad_place",
            "machine.eff",
        ));
        d.keys.push(
            KeyDecl::new(
                Name::new("machine.owner_open.bad_place"),
                Value::Bool(false),
                Value::Bool(false),
                CompareRule::FalseIsStricter,
            )
            .at(&[PlaceKind::Vault, PlaceKind::Project])
            .risky(),
        );
        d
    }

    fn pack_decl(name: &'static str, verb: &'static str) -> Declaration {
        let mut d = Declaration::new(Name::new(name), Version::new(1, 0, 0));
        d.body = core_pack_api::BodyForm::Compiled;
        let eff = format!("{name}.eff");
        d.effects.push(core_pack_api::EffectDecl {
            name: Name::parse(&eff).unwrap(),
            guarded: false,
        });
        d.verbs
            .push(verb_decl(verb, verb, Box::leak(eff.into_boxed_str())));
        let key = owner_open_key(verb).expect("owner_open key");
        d.keys.push(
            KeyDecl::new(
                key,
                Value::Bool(false),
                Value::Bool(false),
                CompareRule::FalseIsStricter,
            )
            .at(&[PlaceKind::Vault])
            .risky(),
        );
        d
    }

    struct Bench {
        store: Store,
        write: WriteHandle,
        folded: Folded,
        tables: Arc<Tables>,
        ks: Keystore,
        seq: BTreeMap<PublicKey, u64>,
        owner: PersonId,
        owner_key: KeyHandle,
        vault: VaultId,
    }

    impl Bench {
        fn new(extra_packs: &[Declaration]) -> Self {
            Self::new_with_core(core_with_set_name(), extra_packs)
        }

        fn new_with_core(core: Declaration, extra_packs: &[Declaration]) -> Self {
            let tables = Arc::new(put_together(&core, extra_packs).expect("tables"));
            let (store, mut write) = Store::open_in_memory();
            // Write accepted default row for grant.role_scope so refresh_role_table reads it.
            let def_batch = core_setting::first_commit(&tables.keys);
            write
                .apply(Change::from_batch(def_batch, &stamp()))
                .expect("defaults apply");

            let mut ks = Keystore::in_memory();
            let owner_key = ks.generate();
            let owner_pub = ks.public(&owner_key).unwrap();
            let owner = PersonId::of(&[b"owner"]);

            let first_chain =
                core_vault::start::start_a(&ks, &owner_key, [3u8; 32], Moment(10)).unwrap();
            let vault = first_chain.vault();
            let first = first_chain.first().clone();

            let mut seq = BTreeMap::new();
            seq.insert(owner_pub, 1);
            let sign = |ks: &Keystore,
                        seq: &mut BTreeMap<PublicKey, u64>,
                        kh: &KeyHandle,
                        kind: Name,
                        payload: Vec<u8>,
                        parents: Vec<ActId>| {
                let pubk = ks.public(kh).unwrap();
                let n = seq.entry(pubk).or_insert(0);
                *n += 1;
                let mut parents = parents;
                parents.sort();
                let body = ActBody {
                    vault: Some(vault),
                    kind,
                    payload,
                    signer: pubk,
                    seq: *n,
                    parents,
                    at: Moment(10 + *n),
                    actor: None,
                };
                SignedAct::sign(body, ks, kh).unwrap()
            };

            let admit = sign(
                &ks,
                &mut seq,
                &owner_key,
                KIND_PERSON_ADMITTED,
                postcard::to_allocvec(&Admitted {
                    person: owner,
                    kind: PersonKind::Human,
                    invitation: None,
                    rooting: true,
                    first: true,
                })
                .unwrap(),
                vec![first.id()],
            );
            let fg = sign(
                &ks,
                &mut seq,
                &owner_key,
                grant_kinds::FIRST_GRANTS,
                grant_payload(&FirstGrants::of_build(owner, vec![])),
                vec![admit.id()],
            );
            let poss = ks
                .sign(
                    &owner_key,
                    PURPOSE_KEY_POSSESSION,
                    &possession_message(Some(vault), owner, owner_pub, KeyClass::Device),
                )
                .unwrap();
            let enrol = sign(
                &ks,
                &mut seq,
                &owner_key,
                KIND_KEY_ENROLLED,
                postcard::to_allocvec(&KeyEnrolment {
                    person: owner,
                    key: owner_pub,
                    class: KeyClass::Device,
                    possession: Some(poss),
                })
                .unwrap(),
                vec![fg.id()],
            );

            let mut b = Self {
                store,
                write,
                folded: Folded::empty(),
                tables,
                ks,
                seq,
                owner,
                owner_key,
                vault,
            };
            let steps = fold_run(&b.read(), &[first, admit, fg, enrol]).expect("rooting folds");
            assert!(steps.iter().all(|s| s.outcome == FoldOutcome::Counted));
            b.apply(steps);
            b
        }

        fn read(&self) -> ReadState {
            ReadState {
                snapshot: self.store.snapshot(),
                folded: self.folded.clone(),
                tables: self.tables.clone(),
                verbs: Arc::new(VerbTable::default()),
                copy: CopyState {
                    storage: tid("copy"),
                    joined: true,
                },
                machine: tid("copy"),
                times: Times {
                    recording: Moment(100),
                    authority: Moment(100),
                },
            }
        }

        fn apply(&mut self, steps: Vec<crate::fold::FoldStep>) {
            let Some(next) = steps.last().map(|s| s.next.clone()) else {
                return;
            };
            let batch = steps.into_iter().fold(Batch::new(), |b, s| b.and(s.batch));
            let done = self
                .write
                .apply(Change::from_batch(batch, &stamp()))
                .expect("apply");
            self.folded = next;
            self.folded.store_seq = done.seq;
        }

        fn sign(
            &mut self,
            kh: &KeyHandle,
            kind: Name,
            payload: Vec<u8>,
            mut parents: Vec<ActId>,
            at: u64,
        ) -> SignedAct {
            let pubk = self.ks.public(kh).unwrap();
            let n = self.seq.entry(pubk).or_insert(0);
            *n += 1;
            parents.sort();
            let body = ActBody {
                vault: Some(self.vault),
                kind,
                payload,
                signer: pubk,
                seq: *n,
                parents,
                at: Moment(at),
                actor: None,
            };
            SignedAct::sign(body, &self.ks, kh).unwrap()
        }

        fn take(&mut self, act: &SignedAct) -> FoldOutcome {
            let step = fold_one(&self.read(), act).expect("fold");
            let out = step.outcome;
            self.apply(vec![step]);
            out
        }

        fn heads(&self) -> Vec<ActId> {
            log::heads(&self.store.snapshot())
        }

        fn admit_person(&mut self, label: &str) -> (PersonId, KeyHandle) {
            self.admit_person_kind(label, PersonKind::Human)
        }

        fn admit_person_kind(&mut self, label: &str, kind: PersonKind) -> (PersonId, KeyHandle) {
            let person = PersonId::of(&[label.as_bytes()]);
            let key = self.ks.generate();
            let pubk = self.ks.public(&key).unwrap();
            let admit = self.sign(
                &self.owner_key.clone(),
                KIND_PERSON_ADMITTED,
                postcard::to_allocvec(&Admitted {
                    person,
                    kind,
                    invitation: None,
                    rooting: false,
                    first: false,
                })
                .unwrap(),
                self.heads(),
                50,
            );
            assert_eq!(self.take(&admit), FoldOutcome::Counted);
            let poss = self
                .ks
                .sign(
                    &key,
                    PURPOSE_KEY_POSSESSION,
                    &possession_message(Some(self.vault), person, pubk, KeyClass::Device),
                )
                .unwrap();
            let enrol = self.sign(
                &self.owner_key.clone(),
                KIND_KEY_ENROLLED,
                postcard::to_allocvec(&KeyEnrolment {
                    person,
                    key: pubk,
                    class: KeyClass::Device,
                    possession: Some(poss),
                })
                .unwrap(),
                self.heads(),
                51,
            );
            assert_eq!(self.take(&enrol), FoldOutcome::Counted);
            (person, key)
        }
    }

    #[test]
    fn active_descriptors_exclude_inactive_packs_and_malformed_keys_and_expose_via_core_facts() {
        let alpha = pack_decl("alpha", "alpha.do_thing");
        let beta = pack_decl("beta", "beta.do_thing");
        let mut b = Bench::new(&[alpha.clone(), beta.clone()]);

        // Neither alpha nor beta is installed yet -> only valid core verb `machine.set_name` participates
        // (malformed `bad_normal` and `bad_place` are excluded!).
        let active: Vec<Name> = b
            .folded
            .active_act_power_descriptors(&b.tables)
            .map(|d| d.verb().clone())
            .collect();
        assert_eq!(active, vec![Name::new("machine.set_name")]);

        // Install alpha as Active (`hold_code = false`), beta as Active then switched Off -> only core + alpha participate!
        let (_, alpha_batch) =
            core_pack::install_given(&b.store.snapshot(), &alpha, false, world()).unwrap();
        b.write
            .apply(Change::from_batch(alpha_batch, &stamp()))
            .unwrap();
        let (_, beta_batch) =
            core_pack::install_given(&b.store.snapshot(), &beta, false, world()).unwrap();
        b.write
            .apply(Change::from_batch(beta_batch, &stamp()))
            .unwrap();
        let beta_off =
            core_pack::switch_off(&b.store.snapshot(), &Name::new("beta"), world()).unwrap();
        b.write
            .apply(Change::from_batch(beta_off, &stamp()))
            .unwrap();

        b.folded
            .refresh_active_catalogue(&b.store.snapshot(), &b.tables);
        let active2: Vec<Name> = b
            .folded
            .active_act_power_descriptors(&b.tables)
            .map(|d| d.verb().clone())
            .collect();
        assert_eq!(
            active2,
            vec![Name::new("alpha.do_thing"), Name::new("machine.set_name")]
        );

        // Verify CoreFacts exposes the exact same iterator via its existing `tables` and `folded` fields.
        let facts = CoreFacts {
            folded: &b.folded,
            tables: &b.tables,
            machine: tid("copy"),
            copy: CopyState {
                storage: tid("copy"),
                joined: true,
            },
            times: Times {
                recording: Moment(100),
                authority: Moment(100),
            },
            signer: None,
            large_bytes_of: &|_| Vec::new(),
            called_by: None,
            parent_fields: &[],
            children_in_vault: &|_, _| Vec::new(),
            live_held_of: &|_| Ok(std::collections::BTreeSet::new()),
            grant_basis: core_decls::grant::GrantBasis::None,
            heard_rows: None,
        };
        let from_facts: Vec<ActPowerDescriptor> = facts.active_act_power_descriptors().collect();
        let from_folded: Vec<ActPowerDescriptor> =
            b.folded.active_act_power_descriptors(&b.tables).collect();
        assert_eq!(from_facts, from_folded);
    }

    #[test]
    fn legacy_slot_conflict_false_clear_mark_move_and_concurrent_true_heads() {
        let mut b = Bench::new(&[]);
        let key = Name::new("machine.owner_open.set_name");
        let verb = Name::new("machine.set_name");
        let slot = SlotId {
            key: key.clone(),
            place: SettingPlace::Vault,
        };
        let (alice, alice_key) = b.admit_person("alice");
        let (owner2, owner2_key) = b.admit_person("owner2");
        let make_o2 = b.sign(
            &b.owner_key.clone(),
            grant_kinds::GIVE,
            grant_payload(&Give::new(
                Holder::person(owner2),
                Some(roles::OWNER),
                BTreeSet::new(),
                Reach::Vault,
                GrantKind::Ordinary,
            )),
            b.heads(),
            55,
        );
        assert_eq!(b.take(&make_o2), FoldOutcome::Counted);
        let give_ord = b.sign(
            &b.owner_key.clone(),
            grant_kinds::GIVE,
            grant_payload(&Give::new(
                Holder::person(alice),
                None,
                [verb.clone()].into(),
                Reach::Vault,
                GrantKind::Ordinary,
            )),
            b.heads(),
            60,
        );
        assert_eq!(b.take(&give_ord), FoldOutcome::Counted);

        let base_heads = b.heads();
        // Unauthorized Proposal write of `true` by alice -> Pending, NOT Settled -> no legacy opening!
        let prop_true = b.sign(
            &alice_key,
            ACT_SET,
            SettingActPayload {
                writes: vec![SlotWrite::set(
                    key.clone(),
                    SettingPlace::Vault,
                    &Value::Bool(true),
                    vec![],
                )],
            }
            .encode(),
            base_heads.clone(),
            61,
        );
        assert_eq!(b.take(&prop_true), FoldOutcome::Counted);
        assert!(b.folded.grant.legacy_opening_for_verb(&verb).is_none());

        // Owner sets true seeing the pending proposal -> Settled true!
        let seen = b.folded.setting.heads(&slot);
        let set_true = b.sign(
            &b.owner_key.clone(),
            ACT_SET,
            SettingActPayload {
                writes: vec![SlotWrite::set(
                    key.clone(),
                    SettingPlace::Vault,
                    &Value::Bool(true),
                    seen,
                )],
            }
            .encode(),
            b.heads(),
            62,
        );
        assert_eq!(b.take(&set_true), FoldOutcome::Counted);
        let legacy = b
            .folded
            .grant
            .legacy_opening_for_verb(&verb)
            .expect("settled true creates legacy opening")
            .clone();
        assert_eq!(legacy.giver, Giver::Person(b.owner));
        assert_eq!(legacy.source_ids, vec![set_true.id().0]);

        // Move mark to Normal -> no longer a risky opening -> closed!
        let move_normal = b.sign(
            &b.owner_key.clone(),
            ACT_MOVE_MARK,
            MarkMove {
                key: key.clone(),
                to: SetBy::Normal,
            }
            .encode(),
            b.heads(),
            63,
        );
        assert_eq!(b.take(&move_normal), FoldOutcome::Counted);
        assert!(b.folded.grant.legacy_opening_for_verb(&verb).is_none());

        // Move mark back to Risky -> standing again with same id.
        let move_risky = b.sign(
            &b.owner_key.clone(),
            ACT_MOVE_MARK,
            MarkMove {
                key: key.clone(),
                to: SetBy::Risky,
            }
            .encode(),
            b.heads(),
            64,
        );
        assert_eq!(b.take(&move_risky), FoldOutcome::Counted);
        assert_eq!(
            b.folded.grant.legacy_opening_for_verb(&verb).map(|g| g.id),
            Some(legacy.id)
        );

        // Clear replaces `true` -> no legacy opening!
        let heads_before_clear = b.heads();
        let seen_true = b.folded.setting.heads(&slot);
        let clear = b.sign(
            &b.owner_key.clone(),
            ACT_SET,
            SettingActPayload {
                writes: vec![SlotWrite::clear(
                    key.clone(),
                    SettingPlace::Vault,
                    seen_true.clone(),
                )],
            }
            .encode(),
            heads_before_clear.clone(),
            65,
        );
        assert_eq!(b.take(&clear), FoldOutcome::Counted);
        assert!(b.folded.grant.legacy_opening_for_verb(&verb).is_none());

        // Concurrent `true` || `Clear` on a fresh branch from `set_true` (signed by second Owner):
        // FalseIsStricter meets `true` with `Clear` (`false`) -> false!
        let branch_true = b.sign(
            &owner2_key,
            ACT_SET,
            SettingActPayload {
                writes: vec![SlotWrite::set(
                    key.clone(),
                    SettingPlace::Vault,
                    &Value::Bool(true),
                    seen_true.clone(),
                )],
            }
            .encode(),
            heads_before_clear,
            66,
        );
        // `branch_true` is concurrent with `clear` -> `true` meets `Clear` (`false`) -> false!
        assert_eq!(b.take(&branch_true), FoldOutcome::Counted);
        assert!(
            b.folded.grant.legacy_opening_for_verb(&verb).is_none(),
            "concurrent true and Clear must meet to false"
        );
        // Read-only `Folded::from_log` derives the exact same state.
        let read = b.read();
        let refolded = Folded::from_log(&read.snapshot, &FoldContext::of(&read)).unwrap();
        assert_eq!(refolded.grant, b.folded.grant);
    }

    #[test]
    fn fold_grant_reconstructs_actual_project_ancestry_and_verifies_act_power_binding() {
        let mut b = Bench::new(&[]);
        let (deputy, deputy_key) = b.admit_person("deputy");
        let (alice, alice_key) = b.admit_person("alice");

        // Create real parent -> child Project revisions in the Store.
        let parent_id = ProjectId::of(&[b"parent-proj"]);
        let child_id = ProjectId::of(&[b"child-proj"]);
        let parent_place = Place {
            world: tid("world"),
            facet: Axis::Whole,
            relationship: Axis::Whole,
            project: Axis::One(parent_id.0),
        };
        let child_place = Place {
            world: tid("world"),
            facet: Axis::Whole,
            relationship: Axis::Whole,
            project: Axis::One(child_id.0),
        };
        let parent_rev = SignedRevision::sign(
            Revision {
                project: parent_id,
                kind: RevisionKind::Birth,
                follows: None,
                seats: core_project::normalized(&Seats {
                    lead: Some(b.owner),
                    board: vec![b.owner],
                    members: vec![b.owner, deputy, alice],
                    parents: vec![],
                }),
                goal: None,
                home_room: tid("room-parent"),
                place: parent_place,
                slice: Slice::whole(),
                at: Moment(20),
            },
            b.owner,
            &b.ks,
            &b.owner_key,
        )
        .unwrap();
        let child_rev = SignedRevision::sign(
            Revision {
                project: child_id,
                kind: RevisionKind::Birth,
                follows: None,
                seats: core_project::normalized(&Seats {
                    lead: Some(b.owner),
                    board: vec![b.owner],
                    members: vec![b.owner, deputy, alice],
                    parents: vec![parent_id],
                }),
                goal: None,
                home_room: tid("room-child"),
                place: child_place,
                slice: Slice::whole(),
                at: Moment(21),
            },
            b.owner,
            &b.ks,
            &b.owner_key,
        )
        .unwrap();
        let rev_batch = Batch::new()
            .put(core_rows::store::Draft::of(
                core_project::read::revision_key(parent_id, parent_rev.id()),
                core_project::KIND_REVISION,
                parent_place,
                &parent_rev,
            ))
            .put(core_rows::store::Draft::of(
                core_project::read::revision_key(child_id, child_rev.id()),
                core_project::KIND_REVISION,
                child_place,
                &child_rev,
            ));
        b.write
            .apply(Change::from_batch(rev_batch, &stamp()))
            .unwrap();
        // Do NOT even pre-write project.in_force: `fold_grant` must reconstruct Project ancestry!
        let branch_power = Name::new("machine.power.set_name");
        // Give deputy `ASSIGN_ROLE` + `branch_power` at `parent_place` ONLY (not Vault!).
        let give_deputy = b.sign(
            &b.owner_key.clone(),
            grant_kinds::GIVE,
            grant_payload(&Give::new(
                Holder::person(deputy),
                None,
                [powers::ASSIGN_ROLE, branch_power.clone()].into(),
                Reach::At(parent_place),
                GrantKind::Ordinary,
            )),
            b.heads(),
            60,
        );
        assert_eq!(b.take(&give_deputy), FoldOutcome::Counted);

        // Give alice `member` at `child_place`.
        let give_alice = b.sign(
            &b.owner_key.clone(),
            grant_kinds::GIVE,
            grant_payload(&Give::new(
                Holder::person(alice),
                Some(roles::MEMBER),
                BTreeSet::new(),
                Reach::At(child_place),
                GrantKind::Ordinary,
            )),
            b.heads(),
            61,
        );
        assert_eq!(b.take(&give_alice), FoldOutcome::Counted);
        let alice_mem_grant = GrantId::of(&[&give_alice.id().0.to_stored()]);

        // Deputy uses their `parent_place` Grant to run `RolePowerChange` at `child_place`!
        // This ONLY succeeds because `fold_grant` reconstructed the real parent->child Project chain!
        let rpc = b.sign(
            &deputy_key,
            grant_kinds::ROLE_POWER_CHANGE,
            grant_payload(
                &RolePowerChange::give(
                    roles::MEMBER,
                    branch_power.clone(),
                    Reach::At(child_place),
                    vec![],
                )
                .unwrap(),
            ),
            b.heads(),
            62,
        );
        assert_eq!(
            b.take(&rpc),
            FoldOutcome::Counted,
            "parent-project Grant must reach child-project RolePowerChange via reconstructed Project ancestry"
        );

        // Verify `ActPowerBinding` for a new signed effect by alice at `child_place`!
        let desc = b
            .folded
            .act_power_descriptor(&b.tables, &Name::new("machine.set_name"))
            .expect("descriptor");
        let cell = RolePowerCell::new(roles::MEMBER, branch_power.clone(), Reach::At(child_place))
            .unwrap();
        let role_rev = b.folded.grant.role_power_heads(&cell, None);
        assert_eq!(role_rev, vec![rpc.id()]);

        let alice_effect = b.sign(
            &alice_key,
            Name::new("machine.name_set"),
            vec![],
            b.heads(),
            71,
        );
        let binding = ActPowerBinding {
            power: branch_power.clone(),
            reach: Reach::At(child_place),
            basis: ActPowerBasis::Role {
                role: roles::MEMBER,
                membership_grant: alice_mem_grant,
                role_reach: Reach::At(child_place),
            },
            declaration_pin: desc.pin_hash().unwrap(),
            role_revision: vec![rpc.id()],
        };
        let verified = b
            .folded
            .verify_act_power_binding(
                &b.store.snapshot(),
                &b.tables,
                &alice_effect,
                &desc,
                &binding,
            )
            .expect("binding verifies against parents, declaration pin, and role revision");
        assert!(verified.sources.iter().any(|s| matches!(
            s,
            ActPowerSource::Role { membership_grant, role_change_act: Some(a), .. }
                if *membership_grant == alice_mem_grant && *a == rpc.id()
        )));

        // Wrong declaration pin or stale role revision must be refused!
        let bad_pin = ActPowerBinding {
            declaration_pin: [0xee; 32],
            ..binding.clone()
        };
        assert!(
            b.folded
                .verify_act_power_binding(
                    &b.store.snapshot(),
                    &b.tables,
                    &alice_effect,
                    &desc,
                    &bad_pin
                )
                .is_err()
        );
        let bad_rev = ActPowerBinding {
            role_revision: vec![],
            ..binding
        };
        assert!(
            b.folded
                .verify_act_power_binding(
                    &b.store.snapshot(),
                    &b.tables,
                    &alice_effect,
                    &desc,
                    &bad_rev
                )
                .is_err()
        );
    }

    fn core_with_set_name_and_scope_thread() -> Declaration {
        let mut d = core_with_set_name();
        d.verbs.push(verb_decl(
            "scope.start_thread",
            "scope.start_thread",
            "machine.eff",
        ));
        d.keys.push(
            KeyDecl::new(
                Name::new("scope.owner_open.start_thread"),
                Value::Bool(false),
                Value::Bool(false),
                CompareRule::FalseIsStricter,
            )
            .at(&[PlaceKind::Vault])
            .risky(),
        );
        d
    }

    fn run_both_act_id_orders(mut case: impl FnMut() -> (ActId, ActId)) {
        let (mut a_first, mut b_first) = (false, false);
        for _ in 0..64 {
            let (a, b) = case();
            a_first |= a < b;
            b_first |= b < a;
            if a_first && b_first {
                return;
            }
        }
        panic!("64 fresh runs hit only one ActId sort order");
    }

    #[test]
    fn proved_project_role_power_off_refuses_concurrent_subproject_act_in_both_act_id_orders() {
        run_both_act_id_orders(|| {
            let mut b = Bench::new_with_core(core_with_set_name_and_scope_thread(), &[]);
            let (alice, alice_key) = b.admit_person("alice");

            let parent_id = ProjectId::of(&[b"hold2-parent"]);
            let child_id = ProjectId::of(&[b"hold2-child"]);
            let parent_place = Place {
                world: tid("world"),
                facet: Axis::Whole,
                relationship: Axis::Whole,
                project: Axis::One(parent_id.0),
            };
            let child_place = Place {
                world: tid("world"),
                facet: Axis::Whole,
                relationship: Axis::Whole,
                project: Axis::One(child_id.0),
            };
            let room_place = Place {
                world: tid("world"),
                facet: Axis::Whole,
                relationship: Axis::One(tid("hold2-room-rel")),
                project: Axis::Whole,
            };
            let thread_place = Place {
                world: tid("world"),
                facet: Axis::Whole,
                relationship: Axis::One(tid("hold2-thread-rel")),
                project: Axis::One(child_id.0),
            };
            let parent_rev = SignedRevision::sign(
                Revision {
                    project: parent_id,
                    kind: RevisionKind::Birth,
                    follows: None,
                    seats: core_project::normalized(&Seats {
                        lead: Some(b.owner),
                        board: vec![b.owner],
                        members: vec![b.owner, alice],
                        parents: vec![],
                    }),
                    goal: None,
                    home_room: tid("hold2-room-parent"),
                    place: parent_place,
                    slice: Slice::whole(),
                    at: Moment(20),
                },
                b.owner,
                &b.ks,
                &b.owner_key,
            )
            .unwrap();
            let child_rev = SignedRevision::sign(
                Revision {
                    project: child_id,
                    kind: RevisionKind::Birth,
                    follows: None,
                    seats: core_project::normalized(&Seats {
                        lead: Some(b.owner),
                        board: vec![b.owner],
                        members: vec![b.owner, alice],
                        parents: vec![parent_id],
                    }),
                    goal: None,
                    home_room: tid("hold2-room-child"),
                    place: child_place,
                    slice: Slice::whole(),
                    at: Moment(21),
                },
                b.owner,
                &b.ks,
                &b.owner_key,
            )
            .unwrap();
            let rev_batch = Batch::new()
                .put(core_rows::store::Draft::of(
                    core_project::read::revision_key(parent_id, parent_rev.id()),
                    core_project::KIND_REVISION,
                    parent_place,
                    &parent_rev,
                ))
                .put(core_rows::store::Draft::of(
                    core_project::read::revision_key(child_id, child_rev.id()),
                    core_project::KIND_REVISION,
                    child_place,
                    &child_rev,
                ));
            b.write
                .apply(Change::from_batch(rev_batch, &stamp()))
                .unwrap();

            // Owner makes a room without alice, enables `scope.power.start_thread` on `member` at
            // Vault, and gives alice `member`.
            let owner_actor = core_scope::Actor {
                who: b.owner.0,
                kind: core_scope::ActorKind::Human,
            };
            let made_room = core_scope::room::RoomRoster::make_seeded(
                room_place,
                core_scope::roles::RoomRoles::shipped(),
                &owner_actor,
                Moment(55),
                Some(tid("hold2-room-seed")),
            )
            .unwrap();
            let (room_kind, room_payload) = made_room.as_act();
            let room_act = b.sign(&b.owner_key.clone(), room_kind, room_payload, b.heads(), 55);
            assert_eq!(b.take(&room_act), FoldOutcome::Counted);

            let power = Name::new("scope.power.start_thread");
            let enable_vault = b.sign(
                &b.owner_key.clone(),
                grant_kinds::ROLE_POWER_CHANGE,
                grant_payload(
                    &RolePowerChange::give(roles::MEMBER, power.clone(), Reach::Vault, vec![])
                        .unwrap(),
                ),
                b.heads(),
                56,
            );
            assert_eq!(b.take(&enable_vault), FoldOutcome::Counted);
            let give_alice = b.sign(
                &b.owner_key.clone(),
                grant_kinds::GIVE,
                grant_payload(&Give::new(
                    Holder::person(alice),
                    Some(roles::MEMBER),
                    BTreeSet::new(),
                    Reach::Vault,
                    GrantKind::Ordinary,
                )),
                b.heads(),
                57,
            );
            assert_eq!(b.take(&give_alice), FoldOutcome::Counted);

            let fork_heads = b.heads();
            // Concurrent: Owner turns `scope.power.start_thread` OFF for `member` at `parent_place`
            // (no earlier Project cell in `role_powers`), while alice starts a thread at `child_place`.
            let proj_off = b.sign(
                &b.owner_key.clone(),
                grant_kinds::ROLE_POWER_CHANGE,
                grant_payload(
                    &RolePowerChange::take(roles::MEMBER, power, Reach::At(parent_place), vec![])
                        .unwrap(),
                ),
                fork_heads.clone(),
                60,
            );
            let alice_actor = core_scope::Actor {
                who: alice.0,
                kind: core_scope::ActorKind::Human,
            };
            let started = core_scope::thread::PrivateThread::start_seeded(
                &made_room.roster,
                thread_place,
                &alice_actor,
                core_scope::VaultStanding::Owner,
                Moment(60),
                Some(tid("hold2-thread-seed")),
            )
            .unwrap();
            let (thread_kind, thread_payload) = started.as_act();
            let thread_act = b.sign(&alice_key, thread_kind, thread_payload, fork_heads, 60);

            // Non-vacuous check: WITHOUT `proj_off`, `thread_act` counts via Vault `member` power.
            let step_alone = fold_one(&b.read(), &thread_act).expect("fold alone");
            assert_eq!(step_alone.outcome, FoldOutcome::Counted);

            // WITH concurrent `proj_off`, `thread_act` MUST be refused regardless of ActId order!
            assert_eq!(b.take(&thread_act), FoldOutcome::Counted);
            assert_eq!(b.take(&proj_off), FoldOutcome::Counted);
            assert_eq!(
                log::verdict(&b.store.snapshot(), &proj_off.id()),
                Some(core_vault::log::Verdict::Proved)
            );
            assert!(
                matches!(
                    log::verdict(&b.store.snapshot(), &thread_act.id()),
                    Some(core_vault::log::Verdict::CountsForNothing(_))
                ),
                "proved Project off must refuse concurrent sub-project act in both ActId orders"
            );
            assert!(
                b.folded.scope.threads.is_empty(),
                "refused thread must not stand in folded scope"
            );
            (proj_off.id(), thread_act.id())
        });
    }

    #[test]
    fn concurrent_legacy_take_back_and_mark_normal_keeps_legacy_taken_back_in_both_orders() {
        let key = Name::new("machine.owner_open.set_name");
        let verb = Name::new("machine.set_name");

        run_both_act_id_orders(|| {
            let mut b = Bench::new(&[]);
            let (owner2, owner2_key) = b.admit_person("owner2");
            let make_o2 = b.sign(
                &b.owner_key.clone(),
                grant_kinds::GIVE,
                grant_payload(&Give::new(
                    Holder::person(owner2),
                    Some(roles::OWNER),
                    BTreeSet::new(),
                    Reach::Vault,
                    GrantKind::Ordinary,
                )),
                b.heads(),
                55,
            );
            assert_eq!(b.take(&make_o2), FoldOutcome::Counted);

            let set_true = b.sign(
                &b.owner_key.clone(),
                ACT_SET,
                SettingActPayload {
                    writes: vec![SlotWrite::set(
                        key.clone(),
                        SettingPlace::Vault,
                        &Value::Bool(true),
                        vec![],
                    )],
                }
                .encode(),
                b.heads(),
                60,
            );
            assert_eq!(b.take(&set_true), FoldOutcome::Counted);
            let legacy = b
                .folded
                .grant
                .legacy_opening_for_verb(&verb)
                .expect("settled true legacy opening")
                .clone();

            let fork_heads = b.heads();
            // Concurrent: Owner2 takes back `L` while Owner (owner-grade key) moves mark to Normal.
            let tb = b.sign(
                &owner2_key,
                grant_kinds::TAKE_BACK,
                grant_payload(&core_grant::fold::TakeBack { grant: legacy.id }),
                fork_heads.clone(),
                65,
            );
            let move_normal = b.sign(
                &b.owner_key.clone(),
                ACT_MOVE_MARK,
                MarkMove {
                    key: key.clone(),
                    to: SetBy::Normal,
                }
                .encode(),
                fork_heads,
                65,
            );

            assert_eq!(b.take(&move_normal), FoldOutcome::Counted);
            assert_eq!(b.take(&tb), FoldOutcome::Counted);

            assert_eq!(
                log::verdict(&b.store.snapshot(), &tb.id()),
                Some(core_vault::log::Verdict::Proved),
                "proved TAKE_BACK(L) must not be dropped when concurrent ACT_MOVE_MARK(Normal) sorts first"
            );
            assert_eq!(
                b.folded.grant.legacy_opening(&legacy.id).map(|(_, s)| s),
                Some(GrantState::Ended)
            );
            assert!(b.folded.grant.is_legacy_opening_closed_for_verb(&verb));
            assert_eq!(
                b.folded.grant.end_of(&legacy.id).map(|e| e.by),
                Some(Some(tb.id()))
            );

            // Moving mark back to Risky MUST NOT revive `L` in either ActId sort order!
            let move_risky = b.sign(
                &b.owner_key.clone(),
                ACT_MOVE_MARK,
                MarkMove {
                    key: key.clone(),
                    to: SetBy::Risky,
                }
                .encode(),
                b.heads(),
                70,
            );
            assert_eq!(b.take(&move_risky), FoldOutcome::Counted);
            assert!(
                b.folded.grant.legacy_opening_for_verb(&verb).is_none(),
                "L must remain taken back after ACT_MOVE_MARK(Risky) in both ActId sort orders"
            );
            assert_eq!(
                b.folded.grant.legacy_opening(&legacy.id).map(|(_, s)| s),
                Some(GrantState::Ended)
            );

            // Full read-only refold matches live state identically.
            let read = b.read();
            let refolded = Folded::from_log(&read.snapshot, &FoldContext::of(&read)).unwrap();
            assert_eq!(refolded.grant, b.folded.grant);
            (tb.id(), move_normal.id())
        });
    }

    #[test]
    fn concurrent_non_owner_role_power_change_and_take_back_refused_in_both_act_id_orders() {
        let power = Name::new("machine.power.set_name");

        for take_assign in [true, false] {
            run_both_act_id_orders(|| {
                let mut b = Bench::new(&[]);
                let (deputy, deputy_key) = b.admit_person("deputy");
                let (alice, alice_key) = b.admit_person("alice");

                // Register a machine so we can also verify a descendant `machine.name_set` act.
                let mach_key = b.ks.generate();
                let mach_pub = b.ks.public(&mach_key).unwrap();
                let mach_id = core_machine::MachineId::of_key(&mach_pub);
                let mach_draft = core_machine::pairing::first_machine_draft(
                    &b.ks,
                    &mach_key,
                    b.vault,
                    b.owner,
                    core_machine::MachineClass::Yours,
                )
                .unwrap();
                let mach_act = b.sign(
                    &b.owner_key.clone(),
                    mach_draft.kind,
                    mach_draft.payload,
                    b.heads(),
                    52,
                );
                assert_eq!(b.take(&mach_act), FoldOutcome::Counted);

                let give_assign = b.sign(
                    &b.owner_key.clone(),
                    grant_kinds::GIVE,
                    grant_payload(&Give::new(
                        Holder::person(deputy),
                        None,
                        [powers::ASSIGN_ROLE].into(),
                        Reach::Vault,
                        GrantKind::Ordinary,
                    )),
                    b.heads(),
                    55,
                );
                assert_eq!(b.take(&give_assign), FoldOutcome::Counted);
                let assign_grant = GrantId::of(&[&give_assign.id().0.to_stored()]);

                let give_power = b.sign(
                    &b.owner_key.clone(),
                    grant_kinds::GIVE,
                    grant_payload(&Give::new(
                        Holder::person(deputy),
                        None,
                        [power.clone()].into(),
                        Reach::Vault,
                        GrantKind::Ordinary,
                    )),
                    b.heads(),
                    56,
                );
                assert_eq!(b.take(&give_power), FoldOutcome::Counted);
                let power_grant = GrantId::of(&[&give_power.id().0.to_stored()]);

                let give_alice = b.sign(
                    &b.owner_key.clone(),
                    grant_kinds::GIVE,
                    grant_payload(&Give::new(
                        Holder::person(alice),
                        Some(roles::MEMBER),
                        BTreeSet::new(),
                        Reach::Vault,
                        GrantKind::Ordinary,
                    )),
                    b.heads(),
                    57,
                );
                assert_eq!(b.take(&give_alice), FoldOutcome::Counted);

                let fork_heads = b.heads();
                let taken_grant = if take_assign {
                    assign_grant
                } else {
                    power_grant
                };
                let tb = b.sign(
                    &b.owner_key.clone(),
                    grant_kinds::TAKE_BACK,
                    grant_payload(&core_grant::fold::TakeBack { grant: taken_grant }),
                    fork_heads.clone(),
                    60,
                );
                let rpc = b.sign(
                    &deputy_key,
                    grant_kinds::ROLE_POWER_CHANGE,
                    grant_payload(
                        &RolePowerChange::give(roles::MEMBER, power.clone(), Reach::Vault, vec![])
                            .unwrap(),
                    ),
                    fork_heads,
                    60,
                );
                let alice_rename = b.sign(
                    &alice_key,
                    core_machine::acts::KIND_NAME_SET,
                    postcard::to_allocvec(&core_machine::acts::NameSet {
                        machine: mach_id,
                        name: core_machine::DisplayName::try_from("Sneaky".to_string()).unwrap(),
                    })
                    .unwrap(),
                    vec![rpc.id()],
                    65,
                );

                assert_eq!(b.take(&rpc), FoldOutcome::Counted);
                assert_eq!(b.take(&alice_rename), FoldOutcome::Counted);
                assert_eq!(b.take(&tb), FoldOutcome::Counted);

                assert_eq!(
                    log::verdict(&b.store.snapshot(), &tb.id()),
                    Some(core_vault::log::Verdict::Proved)
                );
                assert_eq!(
                    log::verdict(&b.store.snapshot(), &rpc.id()),
                    Some(core_vault::log::Verdict::CountsForNothing(
                        core_grant::words::CONCURRENT_TAKE_BACK
                    )),
                    "voided non-Owner RolePowerChange must count for nothing (take_assign={take_assign})"
                );
                assert!(
                    matches!(
                        log::verdict(&b.store.snapshot(), &alice_rename.id()),
                        Some(core_vault::log::Verdict::CountsForNothing(_))
                    ),
                    "descendant act relying on voided RolePowerChange must be refused in both ActId orders (take_assign={take_assign})"
                );
                assert!(b.folded.machine.display_name(&mach_id).is_none());
                assert!(b.folded.grant.is_role_power_change_voided(&rpc.id()));
                assert!(b.folded.grant.role_power_rows().is_empty());
                (tb.id(), rpc.id())
            });
        }
    }

    #[test]
    fn proposal_only_act_power_grant_refused_for_signed_execution_and_binding() {
        let mut b = Bench::new(&[]);
        let verb = Name::new("machine.set_name");
        let branch_power = Name::new("machine.power.set_name");
        let legacy_key = Name::new("machine.owner_open.set_name");
        let sk_power = core_grant::judge::setting_key_power(&legacy_key).unwrap();

        let (scout, scout_key) = b.admit_person_kind("scout", PersonKind::Agent);
        let (scout2, scout2_key) = b.admit_person_kind("scout2", PersonKind::Agent);
        let (scout3, scout3_key) = b.admit_person_kind("scout3", PersonKind::Agent);

        // Register a machine so `machine.name_set` folds end-to-end.
        let mach_key = b.ks.generate();
        let mach_pub = b.ks.public(&mach_key).unwrap();
        let mach_id = core_machine::MachineId::of_key(&mach_pub);
        let mach_draft = core_machine::pairing::first_machine_draft(
            &b.ks,
            &mach_key,
            b.vault,
            b.owner,
            core_machine::MachineClass::Yours,
        )
        .unwrap();
        let mach_act = b.sign(
            &b.owner_key.clone(),
            mach_draft.kind,
            mach_draft.payload,
            b.heads(),
            52,
        );
        assert_eq!(b.take(&mach_act), FoldOutcome::Counted);

        // Case 1: `scout` holds ONLY a `GrantKind::Proposal` Grant for `machine.power.set_name`.
        let g_scout = b.sign(
            &b.owner_key.clone(),
            grant_kinds::GIVE,
            grant_payload(&Give::new(
                Holder::person(scout),
                None,
                [branch_power.clone()].into(),
                Reach::Vault,
                GrantKind::Proposal {
                    end: core_decls::grant::EndChoice::Never,
                },
            )),
            b.heads(),
            55,
        );
        assert_eq!(b.take(&g_scout), FoldOutcome::Counted);
        let g_scout_id = GrantId::of(&[&g_scout.id().0.to_stored()]);

        // Case 2: `scout2` holds `Ordinary` `machine.set_name` + `GrantKind::Proposal` `setting.key.*`.
        let g_s2_ord = b.sign(
            &b.owner_key.clone(),
            grant_kinds::GIVE,
            grant_payload(&Give::new(
                Holder::person(scout2),
                None,
                [verb.clone()].into(),
                Reach::Vault,
                GrantKind::Ordinary,
            )),
            b.heads(),
            56,
        );
        assert_eq!(b.take(&g_s2_ord), FoldOutcome::Counted);
        let g_s2_prop = b.sign(
            &b.owner_key.clone(),
            grant_kinds::GIVE,
            grant_payload(&Give::new(
                Holder::person(scout2),
                None,
                [sk_power].into(),
                Reach::Vault,
                GrantKind::Proposal {
                    end: core_decls::grant::EndChoice::Never,
                },
            )),
            b.heads(),
            57,
        );
        assert_eq!(b.take(&g_s2_prop), FoldOutcome::Counted);
        let g_s2_prop_id = GrantId::of(&[&g_s2_prop.id().0.to_stored()]);

        let desc = b
            .folded
            .act_power_descriptor(&b.tables, &verb)
            .expect("descriptor");
        let pin = desc.pin_hash().unwrap();

        let make_rename = |b: &mut Bench, kh: &KeyHandle, label: &str, at: u64| {
            b.sign(
                kh,
                core_machine::acts::KIND_NAME_SET,
                postcard::to_allocvec(&core_machine::acts::NameSet {
                    machine: mach_id,
                    name: core_machine::DisplayName::try_from(label.to_string()).unwrap(),
                })
                .unwrap(),
                b.heads(),
                at,
            )
        };

        let assert_refused = |b: &Bench, act: &SignedAct, basis: ActPowerBasis, label: &str| {
            let read = b.read();
            let cx = FoldContext::of(&read);
            let opened = crate::fold::signer_act_power_opened_at(
                &b.folded,
                &read.snapshot,
                &cx,
                act,
                &verb,
                &Reach::Vault,
            );
            assert_eq!(
                opened,
                core_decls::grant::GrantBasis::None,
                "signer_act_power_opened_at must refuse {label}"
            );
            let binding = ActPowerBinding {
                power: branch_power.clone(),
                reach: Reach::Vault,
                basis,
                declaration_pin: pin,
                role_revision: vec![],
            };
            let err = b
                .folded
                .verify_act_power_binding(&read.snapshot, &b.tables, act, &desc, &binding)
                .expect_err("verify_act_power_binding must refuse proposal-only authority");
            assert_eq!(err.word, core_grant::words::MISSING_POWER, "{label}");
        };

        let act1 = make_rename(&mut b, &scout_key, "ProposalDirect", 70);
        assert_refused(
            &b,
            &act1,
            ActPowerBasis::Explicit { grant: g_scout_id },
            "proposal explicit x.power.y Grant",
        );
        let act2 = make_rename(&mut b, &scout2_key, "ProposalTranslated", 71);
        assert_refused(
            &b,
            &act2,
            ActPowerBasis::Explicit {
                grant: g_s2_prop_id,
            },
            "proposal translated setting.key.<K> Grant",
        );
        // Folding the actual `machine.name_set` act signed by `scout` is refused!
        assert_eq!(b.take(&act1), FoldOutcome::Refused);
        assert!(b.folded.machine.display_name(&mach_id).is_none());

        // Case 3: `scout3` holds `GrantKind::Proposal` ordinary `machine.set_name` + standing `LegacyVaultOpening`.
        let g_s3_prop_ord = b.sign(
            &b.owner_key.clone(),
            grant_kinds::GIVE,
            grant_payload(&Give::new(
                Holder::person(scout3),
                None,
                [verb.clone()].into(),
                Reach::Vault,
                GrantKind::Proposal {
                    end: core_decls::grant::EndChoice::Never,
                },
            )),
            b.heads(),
            72,
        );
        assert_eq!(b.take(&g_s3_prop_ord), FoldOutcome::Counted);
        let set_true = b.sign(
            &b.owner_key.clone(),
            ACT_SET,
            SettingActPayload {
                writes: vec![SlotWrite::set(
                    legacy_key,
                    SettingPlace::Vault,
                    &Value::Bool(true),
                    vec![],
                )],
            }
            .encode(),
            b.heads(),
            73,
        );
        assert_eq!(b.take(&set_true), FoldOutcome::Counted);
        let legacy_id = b
            .folded
            .grant
            .legacy_opening_for_verb(&verb)
            .expect("legacy opening")
            .id;
        let act3 = make_rename(&mut b, &scout3_key, "ProposalLegacy", 74);
        assert_refused(
            &b,
            &act3,
            ActPowerBasis::LegacyOpening { grant: legacy_id },
            "proposal ordinary Grant paired with LegacyVaultOpening",
        );
        assert_eq!(b.take(&act3), FoldOutcome::Refused);
        assert!(b.folded.machine.display_name(&mach_id).is_none());

        // Positive control: an `Ordinary` Grant for `machine.power.set_name` DOES authorize both!
        let g_scout_ord = b.sign(
            &b.owner_key.clone(),
            grant_kinds::GIVE,
            grant_payload(&Give::new(
                Holder::person(scout),
                None,
                [branch_power.clone()].into(),
                Reach::Vault,
                GrantKind::Ordinary,
            )),
            b.heads(),
            80,
        );
        assert_eq!(b.take(&g_scout_ord), FoldOutcome::Counted);
        let g_scout_ord_id = GrantId::of(&[&g_scout_ord.id().0.to_stored()]);
        let ok_rename = make_rename(&mut b, &scout_key, "AllowedOrdinary", 81);
        let read2 = b.read();
        let cx2 = FoldContext::of(&read2);
        assert!(
            crate::fold::signer_act_power_opened_at(
                &b.folded,
                &read2.snapshot,
                &cx2,
                &ok_rename,
                &verb,
                &Reach::Vault
            )
            .is_granted()
        );
        let ok_binding = ActPowerBinding {
            power: branch_power,
            reach: Reach::Vault,
            basis: ActPowerBasis::Explicit {
                grant: g_scout_ord_id,
            },
            declaration_pin: pin,
            role_revision: vec![],
        };
        assert!(
            b.folded
                .verify_act_power_binding(
                    &read2.snapshot,
                    &b.tables,
                    &ok_rename,
                    &desc,
                    &ok_binding
                )
                .is_ok()
        );
        assert_eq!(b.take(&ok_rename), FoldOutcome::Counted);
        assert_eq!(
            b.folded.machine.display_name(&mach_id),
            Some("AllowedOrdinary")
        );
    }

    fn replay_acts(tables: &Arc<Tables>, acts: &[SignedAct]) -> (Store, Folded) {
        let (store, mut write) = Store::open_in_memory();
        let def_batch = core_setting::first_commit(&tables.keys);
        write
            .apply(Change::from_batch(def_batch, &stamp()))
            .expect("defaults apply");
        let mut folded = Folded::empty();
        for act in acts {
            let read = ReadState {
                snapshot: store.snapshot(),
                folded: folded.clone(),
                tables: tables.clone(),
                verbs: Arc::new(VerbTable::default()),
                copy: CopyState {
                    storage: tid("copy"),
                    joined: true,
                },
                machine: tid("copy"),
                times: Times {
                    recording: Moment(100),
                    authority: Moment(100),
                },
            };
            let step = fold_one(&read, act).expect("fold");
            let next = step.next;
            let done = write
                .apply(Change::from_batch(step.batch, &stamp()))
                .expect("apply");
            folded = next;
            folded.store_seq = done.seq;
        }
        (store, folded)
    }

    fn read_of(store: &Store, folded: &Folded, tables: &Arc<Tables>) -> ReadState {
        ReadState {
            snapshot: store.snapshot(),
            folded: folded.clone(),
            tables: tables.clone(),
            verbs: Arc::new(VerbTable::default()),
            copy: CopyState {
                storage: tid("copy"),
                joined: true,
            },
            machine: tid("copy"),
            times: Times {
                recording: Moment(100),
                authority: Moment(100),
            },
        }
    }

    #[test]
    fn concurrent_grant_lapse_and_pre_expiry_role_power_change_count_in_all_act_id_orders() {
        let power = Name::new("machine.power.set_name");

        for lapse_assign in [true, false] {
            let mut b = Bench::new(&[]);
            let (deputy, deputy_key) = b.admit_person("deputy");
            let (alice, alice_key) = b.admit_person("alice");

            let mach_key = b.ks.generate();
            let mach_pub = b.ks.public(&mach_key).unwrap();
            let mach_id = core_machine::MachineId::of_key(&mach_pub);
            let mach_draft = core_machine::pairing::first_machine_draft(
                &b.ks,
                &mach_key,
                b.vault,
                b.owner,
                core_machine::MachineClass::Yours,
            )
            .unwrap();
            let mach_act = b.sign(
                &b.owner_key.clone(),
                mach_draft.kind,
                mach_draft.payload,
                b.heads(),
                52,
            );
            assert_eq!(b.take(&mach_act), FoldOutcome::Counted);

            let assign_kind = if lapse_assign {
                GrantKind::OrdinaryEnding {
                    end: core_decls::grant::EndChoice::At(Moment(100)),
                }
            } else {
                GrantKind::Ordinary
            };
            let power_kind = if lapse_assign {
                GrantKind::Ordinary
            } else {
                GrantKind::OrdinaryEnding {
                    end: core_decls::grant::EndChoice::At(Moment(100)),
                }
            };
            let give_assign = b.sign(
                &b.owner_key.clone(),
                grant_kinds::GIVE,
                grant_payload(&Give::new(
                    Holder::person(deputy),
                    None,
                    [powers::ASSIGN_ROLE].into(),
                    Reach::Vault,
                    assign_kind,
                )),
                b.heads(),
                55,
            );
            assert_eq!(b.take(&give_assign), FoldOutcome::Counted);
            let assign_grant = GrantId::of(&[&give_assign.id().0.to_stored()]);

            let give_power = b.sign(
                &b.owner_key.clone(),
                grant_kinds::GIVE,
                grant_payload(&Give::new(
                    Holder::person(deputy),
                    None,
                    [power.clone()].into(),
                    Reach::Vault,
                    power_kind,
                )),
                b.heads(),
                56,
            );
            assert_eq!(b.take(&give_power), FoldOutcome::Counted);
            let power_grant = GrantId::of(&[&give_power.id().0.to_stored()]);

            let give_alice = b.sign(
                &b.owner_key.clone(),
                grant_kinds::GIVE,
                grant_payload(&Give::new(
                    Holder::person(alice),
                    Some(roles::MEMBER),
                    BTreeSet::new(),
                    Reach::Vault,
                    GrantKind::Ordinary,
                )),
                b.heads(),
                57,
            );
            assert_eq!(b.take(&give_alice), FoldOutcome::Counted);

            let snap = b.store.snapshot();
            let base_acts: Vec<SignedAct> = b
                .folded
                .order()
                .iter()
                .map(|id| log::act(&snap, id).expect("base act"))
                .collect();
            let fork_heads = b.heads();
            let base_seq = b.seq.clone();
            let lapsed_grant = if lapse_assign {
                assign_grant
            } else {
                power_grant
            };

            // Collect one valid triple for each of the 3 topological Vault fold orders:
            //   0: [rpc, alice_rename, lapse] (`alice_rename` judged BEFORE `lapse` folds!)
            //   1: [rpc, lapse, alice_rename]
            //   2: [lapse, rpc, alice_rename]
            let mut cases: [Option<(SignedAct, SignedAct, SignedAct)>; 3] = [None, None, None];
            for n in 0u64..512 {
                if cases.iter().all(Option::is_some) {
                    break;
                }
                b.seq = base_seq.clone();
                let rpc = b.sign(
                    &deputy_key,
                    grant_kinds::ROLE_POWER_CHANGE,
                    grant_payload(
                        &RolePowerChange::give(roles::MEMBER, power.clone(), Reach::Vault, vec![])
                            .unwrap(),
                    ),
                    fork_heads.clone(),
                    60 + (n % 20),
                );
                let alice_rename = b.sign(
                    &alice_key,
                    core_machine::acts::KIND_NAME_SET,
                    postcard::to_allocvec(&core_machine::acts::NameSet {
                        machine: mach_id,
                        name: core_machine::DisplayName::try_from("PreExpiry".to_string()).unwrap(),
                    })
                    .unwrap(),
                    vec![rpc.id()],
                    80 + (n % 19),
                );
                let lapse = b.sign(
                    &b.owner_key.clone(),
                    grant_kinds::LAPSE,
                    grant_payload(&core_grant::fold::Lapse {
                        grant: lapsed_grant,
                    }),
                    fork_heads.clone(),
                    100 + n,
                );
                let slot = if lapse.id() < rpc.id() {
                    2
                } else if alice_rename.id() < lapse.id() {
                    0
                } else {
                    1
                };
                if cases[slot].is_none() {
                    cases[slot] = Some((rpc, alice_rename, lapse));
                }
            }
            assert!(
                cases.iter().all(Option::is_some),
                "expected all 3 topological ActId orders of (rpc, alice_rename, lapse)"
            );

            for (slot, case) in cases.into_iter().enumerate() {
                let (rpc, alice_rename, lapse) = case.unwrap();
                let arrivals = [
                    vec![rpc.clone(), alice_rename.clone(), lapse.clone()],
                    vec![lapse.clone(), rpc.clone(), alice_rename.clone()],
                ];
                let mut grants = Vec::new();
                for tail in arrivals {
                    let mut all = base_acts.clone();
                    all.extend(tail);
                    let (store, folded) = replay_acts(&b.tables, &all);
                    let pos = |id: ActId| folded.order().iter().position(|a| *a == id).unwrap();
                    match slot {
                        0 => assert!(
                            pos(rpc.id()) < pos(alice_rename.id())
                                && pos(alice_rename.id()) < pos(lapse.id())
                        ),
                        1 => assert!(
                            pos(rpc.id()) < pos(lapse.id())
                                && pos(lapse.id()) < pos(alice_rename.id())
                        ),
                        2 => assert!(
                            pos(lapse.id()) < pos(rpc.id())
                                && pos(rpc.id()) < pos(alice_rename.id())
                        ),
                        _ => unreachable!(),
                    }
                    let s = store.snapshot();
                    assert_eq!(
                        log::verdict(&s, &lapse.id()),
                        Some(core_vault::log::Verdict::Proved),
                        "slot={slot} lapse_assign={lapse_assign}"
                    );
                    assert_eq!(
                        log::verdict(&s, &rpc.id()),
                        Some(core_vault::log::Verdict::Counted),
                        "slot={slot} lapse_assign={lapse_assign}"
                    );
                    assert_eq!(
                        log::verdict(&s, &alice_rename.id()),
                        Some(core_vault::log::Verdict::Counted),
                        "descendant act must count in every ActId order (slot={slot}, lapse_assign={lapse_assign})"
                    );
                    assert_eq!(folded.machine.display_name(&mach_id), Some("PreExpiry"));
                    assert!(!folded.grant.is_role_power_change_voided(&rpc.id()));
                    assert_eq!(
                        folded.grant.end_of(&lapsed_grant).map(|e| e.cause),
                        Some(core_grant::EndCause::RanOut)
                    );
                    let read = read_of(&store, &folded, &b.tables);
                    let refolded =
                        Folded::from_log(&read.snapshot, &FoldContext::of(&read)).unwrap();
                    assert_eq!(refolded.grant, folded.grant);
                    grants.push(folded.grant);
                }
                assert_eq!(grants[0], grants[1]);
            }
        }
    }

    #[test]
    fn concurrent_mutual_owner_take_backs_and_role_power_change_match_in_all_act_id_orders() {
        let power = Name::new("machine.power.set_name");
        let mut b = Bench::new(&[]);
        let owner1 = b.owner;
        let owner1_grant = b.folded.grant.standing_of(&Holder::person(owner1))[0].id;

        // Enrol a second owner-grade device key for `owner1` so `tb1` and `rpc` can be signed
        // concurrently on two devices without sequence conflicts.
        let owner1_dev2 = b.ks.generate();
        let owner1_dev2_pub = b.ks.public(&owner1_dev2).unwrap();
        let dev2_poss =
            b.ks.sign(
                &owner1_dev2,
                PURPOSE_KEY_POSSESSION,
                &possession_message(Some(b.vault), owner1, owner1_dev2_pub, KeyClass::Device),
            )
            .unwrap();
        let enrol_dev2 = b.sign(
            &b.owner_key.clone(),
            KIND_KEY_ENROLLED,
            postcard::to_allocvec(&KeyEnrolment {
                person: owner1,
                key: owner1_dev2_pub,
                class: KeyClass::Device,
                possession: Some(dev2_poss),
            })
            .unwrap(),
            b.heads(),
            48,
        );
        assert_eq!(b.take(&enrol_dev2), FoldOutcome::Counted);

        // Admit `owner2`, give them the Owner role, and bind an owner-grade key through their kit.
        let (owner2, owner2_first) = b.admit_person("owner2");
        let give_owner2 = b.sign(
            &b.owner_key.clone(),
            grant_kinds::GIVE,
            grant_payload(&Give::new(
                Holder::person(owner2),
                Some(roles::OWNER),
                BTreeSet::new(),
                Reach::Vault,
                GrantKind::Ordinary,
            )),
            b.heads(),
            52,
        );
        assert_eq!(b.take(&give_owner2), FoldOutcome::Counted);
        let owner2_grant = GrantId::of(&[&give_owner2.id().0.to_stored()]);

        let o2_root = b.ks.generate();
        let o2_root_pub = b.ks.public(&o2_root).unwrap();
        let o2_kit = b.ks.generate();
        let o2_kit_pub = b.ks.public(&o2_kit).unwrap();
        let root_poss =
            b.ks.sign(
                &o2_root,
                PURPOSE_KEY_POSSESSION,
                &possession_message(Some(b.vault), owner2, o2_root_pub, KeyClass::RecoveryRoot),
            )
            .unwrap();
        let set_o2_root = b.sign(
            &owner2_first,
            core_people::acts::KIND_RECOVERY_ROOT_SET,
            postcard::to_allocvec(&core_people::acts::RecoveryRootSet {
                person: owner2,
                root: o2_root_pub,
                possession: Some(root_poss),
                anchor: o2_kit_pub,
            })
            .unwrap(),
            b.heads(),
            53,
        );
        assert_eq!(b.take(&set_o2_root), FoldOutcome::Counted);

        let owner2_key = b.ks.generate();
        let owner2_pub = b.ks.public(&owner2_key).unwrap();
        let o2_poss =
            b.ks.sign(
                &owner2_key,
                PURPOSE_KEY_POSSESSION,
                &possession_message(Some(b.vault), owner2, owner2_pub, KeyClass::Device),
            )
            .unwrap();
        let o2_enrol_payload = postcard::to_allocvec(&KeyEnrolment {
            person: owner2,
            key: owner2_pub,
            class: KeyClass::Device,
            possession: Some(o2_poss),
        })
        .unwrap();
        let mut o2_heads = b.heads();
        o2_heads.sort();
        let o2_root_seq = b.seq.entry(o2_root_pub).or_insert(0);
        *o2_root_seq += 1;
        let mut o2_body = ActBody {
            vault: Some(b.vault),
            kind: KIND_KEY_ENROLLED,
            payload: o2_enrol_payload,
            signer: o2_root_pub,
            seq: *o2_root_seq,
            parents: o2_heads,
            at: Moment(54),
            actor: None,
        };
        let o2_kit_sig =
            b.ks.sign(
                &o2_kit,
                core_people::acts::PURPOSE_KIT_SECOND,
                &core_people::acts::kit_message(&o2_body, &o2_body.payload),
            )
            .unwrap();
        core_people::acts::kit_add_second(&mut o2_body, &o2_kit_sig);
        let enrol_o2_owner = SignedAct::sign(o2_body, &b.ks, &o2_root).unwrap();
        assert_eq!(b.take(&enrol_o2_owner), FoldOutcome::Counted);
        assert!(
            b.folded
                .people
                .key_record(&owner2_pub)
                .is_some_and(|r| r.owner_grade),
            "owner2 key must be owner-grade to sign Owner Grant take-back"
        );

        let (alice, alice_key) = b.admit_person("alice");
        let give_alice = b.sign(
            &b.owner_key.clone(),
            grant_kinds::GIVE,
            grant_payload(&Give::new(
                Holder::person(alice),
                Some(roles::MEMBER),
                BTreeSet::new(),
                Reach::Vault,
                GrantKind::Ordinary,
            )),
            b.heads(),
            55,
        );
        assert_eq!(b.take(&give_alice), FoldOutcome::Counted);

        let mach_key = b.ks.generate();
        let mach_pub = b.ks.public(&mach_key).unwrap();
        let mach_id = core_machine::MachineId::of_key(&mach_pub);
        let mach_draft = core_machine::pairing::first_machine_draft(
            &b.ks,
            &mach_key,
            b.vault,
            b.owner,
            core_machine::MachineClass::Yours,
        )
        .unwrap();
        let mach_act = b.sign(
            &b.owner_key.clone(),
            mach_draft.kind,
            mach_draft.payload,
            b.heads(),
            56,
        );
        assert_eq!(b.take(&mach_act), FoldOutcome::Counted);

        let snap = b.store.snapshot();
        let base_acts: Vec<SignedAct> = b
            .folded
            .order()
            .iter()
            .map(|id| log::act(&snap, id).expect("base act"))
            .collect();
        let fork_heads = b.heads();
        let base_seq = b.seq.clone();

        // Collect all 6 `ActId` permutations of `(tb1, tb2, rpc)`:
        //   0: tb1 < tb2 < rpc     3: tb2 < tb1 < rpc
        //   1: tb1 < rpc < tb2     4: tb2 < rpc < tb1
        //   2: rpc < tb1 < tb2     5: rpc < tb2 < tb1
        let mut perms: [Option<(SignedAct, SignedAct, SignedAct, SignedAct)>; 6] =
            [None, None, None, None, None, None];
        for n in 0u64..1024 {
            if perms.iter().all(Option::is_some) {
                break;
            }
            b.seq = base_seq.clone();
            let tb1 = b.sign(
                &b.owner_key.clone(),
                grant_kinds::TAKE_BACK,
                grant_payload(&core_grant::fold::TakeBack {
                    grant: owner2_grant,
                }),
                fork_heads.clone(),
                60 + n,
            );
            let tb2 = b.sign(
                &owner2_key,
                grant_kinds::TAKE_BACK,
                grant_payload(&core_grant::fold::TakeBack {
                    grant: owner1_grant,
                }),
                fork_heads.clone(),
                60 + n,
            );
            let rpc = b.sign(
                &owner1_dev2,
                grant_kinds::ROLE_POWER_CHANGE,
                grant_payload(
                    &RolePowerChange::give(roles::MEMBER, power.clone(), Reach::Vault, vec![])
                        .unwrap(),
                ),
                fork_heads.clone(),
                60 + n,
            );
            let alice_rename = b.sign(
                &alice_key,
                core_machine::acts::KIND_NAME_SET,
                postcard::to_allocvec(&core_machine::acts::NameSet {
                    machine: mach_id,
                    name: core_machine::DisplayName::try_from("SurvivingOwner".to_string())
                        .unwrap(),
                })
                .unwrap(),
                vec![rpc.id()],
                65 + n,
            );
            let (a, c, r) = (tb1.id(), tb2.id(), rpc.id());
            let slot = if a < c && c < r {
                0
            } else if a < r && r < c {
                1
            } else if r < a && a < c {
                2
            } else if c < a && a < r {
                3
            } else if c < r && r < a {
                4
            } else {
                5
            };
            if perms[slot].is_none() {
                perms[slot] = Some((tb1, tb2, rpc, alice_rename));
            }
        }
        assert!(
            perms.iter().all(Option::is_some),
            "expected all 6 ActId permutations of (tb1, tb2, rpc)"
        );

        for (slot, perm) in perms.into_iter().enumerate() {
            let (tb1, tb2, rpc, alice_rename) = perm.unwrap();
            let arrivals = [
                vec![tb2.clone(), rpc.clone(), alice_rename.clone(), tb1.clone()],
                vec![rpc.clone(), alice_rename.clone(), tb2.clone(), tb1.clone()],
                vec![tb1.clone(), tb2.clone(), rpc.clone(), alice_rename.clone()],
            ];
            let mut grants = Vec::new();
            for (arr_idx, tail) in arrivals.into_iter().enumerate() {
                let mut all = base_acts.clone();
                all.extend(tail);
                let (store, folded) = replay_acts(&b.tables, &all);
                let s = store.snapshot();
                assert_eq!(
                    folded.owners(),
                    &[owner1],
                    "root holder owner1 must survive (slot={slot}, arr={arr_idx})"
                );
                assert_eq!(
                    log::verdict(&s, &tb1.id()),
                    Some(core_vault::log::Verdict::Proved),
                    "winning tb1 must be Proved (slot={slot}, arr={arr_idx})"
                );
                assert_eq!(
                    log::verdict(&s, &tb2.id()),
                    Some(core_vault::log::Verdict::CountsForNothing(
                        core_grant::words::LAST_OWNER
                    )),
                    "undone tb2 must count for nothing with LAST_OWNER (slot={slot}, arr={arr_idx})"
                );
                assert_eq!(
                    log::verdict(&s, &rpc.id()),
                    Some(core_vault::log::Verdict::Counted),
                    "rpc under surviving owner1 must count (slot={slot}, arr={arr_idx})"
                );
                assert_eq!(
                    log::verdict(&s, &alice_rename.id()),
                    Some(core_vault::log::Verdict::Counted),
                    "descendant act relying on rpc must count (slot={slot}, arr={arr_idx})"
                );
                assert!(
                    !folded.grant.is_role_power_change_voided(&rpc.id()),
                    "rpc must not remain voided after tb2 is undone (slot={slot}, arr={arr_idx})"
                );
                let rows = folded.grant.role_power_rows();
                assert_eq!(rows.len(), 1);
                assert!(rows[0].member);
                assert_eq!(rows[0].act, Some(rpc.id()));
                assert_eq!(
                    folded.machine.display_name(&mach_id),
                    Some("SurvivingOwner")
                );
                let read = read_of(&store, &folded, &b.tables);
                let refolded = Folded::from_log(&read.snapshot, &FoldContext::of(&read)).unwrap();
                assert_eq!(refolded.grant, folded.grant);
                grants.push(folded.grant);
            }
            assert_eq!(grants[0], grants[1]);
            assert_eq!(grants[0], grants[2]);
        }
    }
}
