//! G2: the table of verbs for the bodies this machine has (step 2, 4.4 `open`; step 3, 1.16
//! PK-4; DESIGN.md 4.5 "Two lists meet when a vault opens"): built at `open` from the tables of
//! declarations, the catalogue rows and the compiled bodies handed in; built again from the marker
//! an install commits (`core_pack::WORK_REBUILD_VERB_TABLE`).
//!
//! SEAM (keep the names and signatures): [`VerbRow`], [`VerbBody`], [`VerbTable::get`].
//!
//! For the builders of `open`, `call`, `tick` and `receive`: [`build_verb_table`];
//! [`VerbTable::iter`], [`VerbTable::of_pack`], [`VerbTable::here_of`], [`VerbTable::runs_here`]; and `tables::jobs_for_schedule`, which reads `runs_here`.

use crate::types::{CoreVerb, CoreVerbFn};
use core_pack_api::CompiledBody;
use core_pack::{BodyHere, CORE, Here, Tables};
use core_base::register::{Name, Refusal};
use core_rows::store::View;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// The body of a verb on this machine.
#[derive(Clone)]
pub enum VerbBody {
    /// One of the core's own verbs.
    Core(CoreVerbFn),
    /// A compiled pack's body (DESIGN.md 4.6, the fourth form; OPEN[S1-Q3]).
    Pack(Arc<dyn core_pack_api::CompiledBody + Send + Sync>),
    /// Declared, installed and on, but the body is not on this machine or does not match the pin:
    /// the verb is passed on to a machine that has it, or reported as not available here.
    NotHere,
}

/// One verb as the Gate runs it.
#[derive(Clone)]
pub struct VerbRow {
    pub entry: core_pack::VerbEntry,
    /// The pack that declared it (`core` for the core's own).
    pub owner: Name,
    pub body: VerbBody,
}

#[derive(Default)]
struct VerbTableInner {
    rows: BTreeMap<Name, VerbRow>,
    /// What each installed pack is on this machine (`core_pack::here`), the core included (always
    /// active). A pack with no catalogue row is not here: a body with no install is inert.
    packs: BTreeMap<Name, Here>,
    /// The role presets in force, by role (`core_pack_api::RolePreset`): of the presets the tables carry, the powers
    /// whose verb is in this table.
    role_presets: BTreeMap<Name, BTreeSet<Name>>,
    /// Same as `role_presets`, pre-filtered to exclude privileged act powers (`<first>.power.<rest>`).
    ordinary_role_presets: BTreeMap<Name, BTreeSet<Name>>,
}

#[derive(Clone, Default)]
pub struct VerbTable {
    inner: Arc<VerbTableInner>,
}

impl VerbTable {
    #[cfg(test)]
    pub(crate) fn from_rows(rows: BTreeMap<Name, VerbRow>) -> Self {
        Self {
            inner: Arc::new(VerbTableInner {
                rows,
                ..VerbTableInner::default()
            }),
        }
    }
    pub fn get(&self, verb: &Name) -> Option<&VerbRow> {
        self.inner.rows.get(verb)
    }
    pub fn len(&self) -> usize {
        self.inner.rows.len()
    }
    pub fn is_empty(&self) -> bool {
        self.inner.rows.is_empty()
    }
    /// Every verb in the table, by name.
    pub fn iter(&self) -> impl Iterator<Item = &VerbRow> {
        self.inner.rows.values()
    }
    /// The verbs one pack (or `core`) declared, by name.
    pub fn of_pack<'a>(&'a self, pack: &'a Name) -> impl Iterator<Item = &'a VerbRow> + 'a {
        self.inner.rows.values().filter(move |r| &r.owner == pack)
    }
    /// What the pack is on this machine; `None` when the vault has not installed it.
    pub fn here_of(&self, pack: &Name) -> Option<Here> {
        self.inner.packs.get(pack).copied()
    }
    /// The installed non-core pack owning `name` and its state on this machine, if any.
    pub fn owner_here(&self, name: &Name) -> Option<(&Name, Here)> {
        self.inner.packs
            .iter()
            .filter(|(pack, _)| **pack != CORE && name.is_under(pack))
            .max_by_key(|(pack, _)| pack.as_str().len())
            .map(|(pack, here)| (pack, *here))
    }
    /// The role presets of the packs in force: these powers join the role's row of the role table where a call's
    /// power is judged. A pack that is a candidate, switched off, removed or not installed has no verb in this
    /// table and adds nothing; a preset goes with its pack.
    pub fn role_presets(&self) -> &BTreeMap<Name, BTreeSet<Name>> {
        &self.inner.role_presets
    }
    /// Ordinary (non-act-power) role presets in force, pre-filtered once at build time.
    pub fn ordinary_role_presets(&self) -> &BTreeMap<Name, BTreeSet<Name>> {
        &self.inner.ordinary_role_presets
    }
    /// PK-4: the pack's verbs and jobs run on this machine.
    pub fn runs_here(&self, pack: &Name) -> bool {
        self.here_of(pack).is_some_and(Here::runs_here)
    }
}

fn refused(why: String) -> Refusal {
    Refusal::new(crate::words::CANNOT_OPEN, why)
}

/// The table of verbs for the bodies this machine has.
///
/// - The core's own verbs get [`VerbBody::Core`]. Each body in `core_verbs` must have its
///   declaration in the tables, under `core`, in the same form; each verb the core declares must
///   have a body. Either missing refuses the build: the core cannot run without its own verbs.
/// - A pack's verb gets [`VerbBody::Pack`] only when the pack is installed, switched on and a body
///   here matches the pin in force (PK-4, `core_pack::here`). Installed and on with no matching
///   body: [`VerbBody::NotHere`]. Switched off, a candidate, removed, two pins apart with none in
///   force, or not installed: the verb is not in the table.
/// - A body with no install is inert (DESIGN.md 4.5).
pub fn build_verb_table(
    tables: &Tables,
    core_verbs: &[CoreVerb],
    bodies: &[Arc<dyn CompiledBody + Send + Sync>],
    catalogue: &dyn View,
) -> Result<VerbTable, Refusal> {
    let mut table = VerbTableInner::default();

    let mut core_bodies: BTreeMap<&Name, &CoreVerb> = BTreeMap::new();
    for verb in core_verbs {
        let name = &verb.decl.name;
        if core_bodies.insert(name, verb).is_some() {
            return Err(refused(format!("the core has two bodies for its verb {name}")));
        }
        match tables.verbs.declared(name) {
            None => return Err(refused(format!("the core has a body for {name}, which its declaration does not declare"))),
            Some(d) if d.owner != CORE => {
                return Err(refused(format!("the core has a body for {name}, which the pack {} declares", d.owner)));
            }
            Some(d) if d.what.decl != verb.decl => {
                return Err(refused(format!("the core's body for {name} was built for another declaration of it")));
            }
            Some(_) => {}
        }
    }
    for declared in tables.verbs.iter().filter(|d| d.owner == CORE) {
        let body = core_bodies
            .get(&declared.name)
            .ok_or_else(|| refused(format!("the core declares the verb {} and has no body for it", declared.name)))?;
        table.rows.insert(
            declared.name.clone(),
            VerbRow { entry: declared.what.clone(), owner: CORE, body: VerbBody::Core(body.run) },
        );
    }
    table.packs.insert(CORE, Here::Active);

    // The two lists that meet when a vault opens: the bodies this machine has, and the catalogue.
    let here_list: Vec<BodyHere> = bodies
        .iter()
        .map(|b| {
            let pin = b.pin();
            BodyHere { name: pin.name, version: pin.version, hash: pin.hash }
        })
        .collect();
    let (rows, _unreadable) = core_pack::read_catalogue(catalogue);
    for row in rows {
        let pack = row.name().clone();
        if pack == CORE {
            continue;
        }
        let here = core_pack::here(&row, &here_list);
        table.packs.insert(pack.clone(), here);
        let body = match here {
            Here::Active => row.pin_in_force().and_then(|pin| bodies.iter().find(|b| b.pin() == pin).cloned()),
            Here::PassedOn => None,
            Here::NoPinInForce | Here::Candidate | Here::Off | Here::Removed => continue,
        };
        // TRIAL[gate-g2-9]: the bodies handed in are compiled ones only; a sandboxed or organ pack's verbs are `NotHere` until the host lists its runner's bodies.
        for entry in tables.verbs_of(&pack) {
            let body = match &body {
                Some(b) => VerbBody::Pack(b.clone()),
                None => VerbBody::NotHere,
            };
            table.rows.insert(entry.decl.name.clone(), VerbRow { entry: entry.clone(), owner: pack.clone(), body });
        }
    }
    // A preset's power is in force when an active verb in force declares it (either as primary power or as an active declared act power).
    let in_force = |powers: &BTreeSet<Name>| {
        powers
            .iter()
            .filter(|power| {
                table.rows.values().any(|row| &row.entry.decl.power == *power)
                    || tables.act_powers.get(power).is_some_and(|ap| {
                        table.rows.get(&ap.verb).is_some_and(|row| {
                            tables.act_powers.owner_of(power) == Some(&row.owner)
                        })
                    })
            })
            .cloned()
            .collect::<BTreeSet<Name>>()
    };
    table.role_presets = tables.role_presets.iter().map(|(role, powers)| (role.clone(), in_force(powers))).filter(|(_, powers)| !powers.is_empty()).collect();
    table.ordinary_role_presets = table
        .role_presets
        .iter()
        .map(|(role, powers)| {
            let ord: BTreeSet<Name> = powers
                .iter()
                .filter(|p| !core_decls::grant::is_act_power_name(p))
                .cloned()
                .collect();
            (role.clone(), ord)
        })
        .filter(|(_, powers)| !powers.is_empty())
        .collect();
    Ok(VerbTable { inner: Arc::new(table) })
}
