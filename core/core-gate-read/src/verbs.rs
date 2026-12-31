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
use core_base::register::{Name, Refusal};
use core_pack::{BodyHere, CORE, Here, Tables};
use core_pack_api::{BodyForm, CompiledBody, ContentHash};
use core_rows::store::View;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, OnceLock};

/// The body of a verb on this machine.
#[derive(Clone)]
pub enum VerbBody {
    /// One of the core's own verbs.
    Core(CoreVerbFn),
    /// A compiled pack's body (DESIGN.md 4.6, the fourth form; OPEN[S1-Q3]).
    Pack(Arc<dyn core_pack_api::CompiledBody + Send + Sync>),
    /// The in-force declaration pins the source. Only the Gate can start it.
    Sandboxed { code: ContentHash },
    /// A pinned WebAssembly component. Only the Gate can start it.
    Wasm { module: ContentHash },
    /// The in-force declaration pins the build of an organ, a process of its own, and the organ host
    /// attached to this table has that build. Only the Gate can start it.
    Organ { build: ContentHash },
    /// Declared, installed and on, but the body is not on this machine or does not match the pin:
    /// the verb is passed on to a machine that has it, or reported as not available here.
    NotHere,
}

/// The only source a sandboxed start can stage: the bytes returned for this
/// pin, checked independently of their storage key.
pub struct PinnedSource {
    code: ContentHash,
    bytes: Vec<u8>,
}

impl PinnedSource {
    pub fn load(
        code: ContentHash,
        fetch: impl FnOnce(&core_rows::store::BlobHash) -> Result<Option<Vec<u8>>, Refusal>,
    ) -> Result<Self, Refusal> {
        let bytes = fetch(&core_rows::store::BlobHash(code.0))?.ok_or_else(|| {
            Refusal::new(
                core_pack::words::FILE_BYTES_MISSING,
                format!("sandboxed source {} is missing", code.short()),
            )
        })?;
        if ContentHash::of(&bytes) != code {
            return Err(Refusal::new(
                core_pack::words::FILE_BYTES_NOT_PINNED,
                format!("sandboxed source does not match pin {}", code.short()),
            ));
        }
        Ok(Self { code, bytes })
    }

    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    pub fn stage(&self, calls: &dyn core_pack_api::CoreCalls) -> Result<ContentHash, Refusal> {
        calls.stage_blob(&self.bytes)?;
        Ok(self.code)
    }
}

#[cfg(test)]
#[test]
fn substituted_bytes_are_refused_before_a_guest_can_be_staged() {
    let code = ContentHash::of(b"finish(1)");
    let fetched = PinnedSource::load(code, |_| Ok(Some(b"finish(2)".to_vec())));
    assert!(matches!(fetched, Err(r) if r.word == core_pack::words::FILE_BYTES_NOT_PINNED));
}

/// One verb as the Gate runs it.
#[derive(Clone)]
pub struct VerbRow {
    pub entry: core_pack::VerbEntry,
    /// The pack that declared it (`core` for the core's own).
    pub owner: Name,
    pub body: VerbBody,
}

/// A runner pin binds both the interpreter and its bytes, even when two packs
/// happen to name the same hash.
#[derive(Clone, Copy, PartialEq, Eq)]
enum SandboxPin {
    Javascript(ContentHash),
    Wasm(ContentHash),
}

#[derive(Default)]
struct VerbTableInner {
    rows: BTreeMap<Name, VerbRow>,
    /// What each installed pack is on this machine (`core_pack::here`), the core included (always
    /// active). A pack with no catalogue row is not here: a body with no install is inert.
    packs: BTreeMap<Name, Here>,
    /// The catalogue can pin a sandbox even on a machine without a runner.
    sandboxes: BTreeMap<Name, (SandboxPin, BTreeSet<Name>)>,
    /// Only the rows which change when the Gate supplies its local runner.
    running: OnceLock<BTreeMap<Name, VerbRow>>,
    /// The catalogue can pin an organ's build even on a machine without an organ host: an absent
    /// host or build is a visible non-start, never a success (PK6 and PK22).
    organs: BTreeMap<Name, ContentHash>,
    /// The organ packs whose build the Gate's organ host has, and only the rows which change with it.
    organs_here: OnceLock<(BTreeSet<Name>, BTreeMap<Name, VerbRow>)>,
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
    /// Bind this Gate's runner before sharing a read of a new or rebuilt table.
    /// Without it sandboxed packs stay PassedOn, including in listings.
    pub fn attach_runner(&self) {
        if !self.inner.sandboxes.is_empty() {
            self.inner.running.get_or_init(|| {
                self.inner
                    .rows
                    .iter()
                    .filter_map(|(name, row)| {
                        let &(pin, _) = self.inner.sandboxes.get(&row.owner)?;
                        let body = match pin {
                            SandboxPin::Javascript(code) => VerbBody::Sandboxed { code },
                            SandboxPin::Wasm(module) => VerbBody::Wasm { module },
                        };
                        let row = VerbRow {
                            body,
                            ..row.clone()
                        };
                        Some((name.clone(), row))
                    })
                    .collect()
            });
        }
    }
    /// Bind this Gate's organ host before sharing a read of a new or rebuilt table: an organ pack
    /// in force runs here when `has_build` says the host has the build its declaration pins.
    /// Without the host or the build it stays PassedOn, including in listings. The runner and the
    /// organ host are bound apart, in either order: neither changes what the other bound.
    pub fn attach_organ_host(&self, has_build: &dyn Fn(&ContentHash) -> bool) {
        if !self.inner.organs.is_empty() {
            self.inner.organs_here.get_or_init(|| {
                let organs = &self.inner.organs;
                let here = |pack: &Name| organs.get(pack).filter(|build| has_build(build));
                let packs = organs.keys().filter(|pack| here(pack).is_some());
                let rows = self.inner.rows.iter().filter_map(|(name, row)| {
                    let row = VerbRow {
                        body: VerbBody::Organ {
                            build: *here(&row.owner)?,
                        },
                        ..row.clone()
                    };
                    Some((name.clone(), row))
                });
                (packs.cloned().collect(), rows.collect())
            });
        }
    }
    /// The builds the organ packs in force pin, whether or not this machine has them: what an
    /// organ host may run for this table.
    pub fn organ_builds(&self) -> impl Iterator<Item = ContentHash> + '_ {
        self.inner.organs.values().copied()
    }
    fn resolve<'a>(&'a self, row: &'a VerbRow) -> &'a VerbRow {
        if matches!(row.body, VerbBody::NotHere) {
            let name = &row.entry.decl.name;
            if let Some(here) = self.inner.running.get().and_then(|rows| rows.get(name)) {
                return here;
            }
            if let Some((_, rows)) = self.inner.organs_here.get()
                && let Some(here) = rows.get(name)
            {
                return here;
            }
        }
        row
    }
    /// The in-force pack's requested powers limit what its guest may import.
    /// This does not authorize a call: the Gate judges every holder again.
    pub fn sandbox_imports(
        &self,
        pack: &Name,
        code: ContentHash,
        verb: &core_pack_api::VerbDecl,
    ) -> Result<Vec<Name>, Refusal> {
        self.guest_imports(pack, SandboxPin::Javascript(code), verb)
    }
    pub fn wasm_imports(
        &self,
        pack: &Name,
        module: ContentHash,
        verb: &core_pack_api::VerbDecl,
    ) -> Result<Vec<Name>, Refusal> {
        self.guest_imports(pack, SandboxPin::Wasm(module), verb)
    }
    fn guest_imports(
        &self,
        pack: &Name,
        expected: SandboxPin,
        verb: &core_pack_api::VerbDecl,
    ) -> Result<Vec<Name>, Refusal> {
        let (_, powers) = self
            .inner
            .sandboxes
            .get(pack)
            .filter(|(pin, _)| *pin == expected)
            .ok_or_else(|| {
                Refusal::new(crate::words::STALE, "the sandbox's declaration changed")
            })?;
        Ok(self
            .iter()
            .filter(|row| {
                let target = &row.entry.decl;
                !row.entry.direct_only_in_program
                    && powers.contains(&target.power)
                    && (!target.is_write() || verb.is_write())
                    && target
                        .effects
                        .iter()
                        .all(|effect| verb.effects.contains(effect))
                    && target.losses.iter().all(|loss| verb.losses.contains(loss))
            })
            .map(|row| row.entry.decl.name.clone())
            .collect())
    }
    pub fn get(&self, verb: &Name) -> Option<&VerbRow> {
        self.inner.rows.get(verb).map(|row| self.resolve(row))
    }
    pub fn len(&self) -> usize {
        self.inner.rows.len()
    }
    pub fn is_empty(&self) -> bool {
        self.inner.rows.is_empty()
    }
    /// Every verb in the table, by name.
    pub fn iter(&self) -> impl Iterator<Item = &VerbRow> {
        self.inner.rows.values().map(|row| self.resolve(row))
    }
    /// The verbs one pack (or `core`) declared, by name.
    pub fn of_pack<'a>(&'a self, pack: &'a Name) -> impl Iterator<Item = &'a VerbRow> + 'a {
        self.iter().filter(move |r| &r.owner == pack)
    }
    /// What the pack is on this machine; `None` when the vault has not installed it.
    pub fn here_of(&self, pack: &Name) -> Option<Here> {
        if self.inner.running.get().is_some() && self.inner.sandboxes.contains_key(pack) {
            return Some(Here::Active);
        }
        if let Some((packs, _)) = self.inner.organs_here.get()
            && packs.contains(pack)
        {
            return Some(Here::Active);
        }
        self.inner.packs.get(pack).copied()
    }
    /// The installed non-core pack owning `name` and its state on this machine, if any.
    pub fn owner_here(&self, name: &Name) -> Option<(&Name, Here)> {
        self.inner
            .packs
            .iter()
            .filter(|(pack, _)| **pack != CORE && name.is_under(pack))
            .max_by_key(|(pack, _)| pack.as_str().len())
            .and_then(|(pack, _)| self.here_of(pack).map(|here| (pack, here)))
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
    /// Only a JavaScript pin may supply source to a sandboxed hook.
    /// Works even for a hook-only sandboxed pack that declares zero verbs.
    pub fn sandbox_code(&self, pack: &Name) -> Option<ContentHash> {
        self.inner.running.get()?;
        match self.inner.sandboxes.get(pack)?.0 {
            SandboxPin::Javascript(code) => Some(code),
            SandboxPin::Wasm(_) => None,
        }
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
        let mut here = core_pack::here(&row, &here_list);
        if matches!(here, Here::Active | Here::PassedOn)
            && let Some(pin) = row.pin_in_force()
            && tables.pins.contains(&pin)
            && let Ok(decl) = row.declaration(&pin.hash)
        {
            // Even a linked body claiming this pin cannot stand in for the sandbox or the organ.
            match decl.body {
                BodyForm::Sandboxed { code } => {
                    table.sandboxes.insert(
                        pack.clone(),
                        (SandboxPin::Javascript(code), decl.grant_asked.powers),
                    );
                    here = Here::PassedOn;
                }
                BodyForm::Wasm { module } => {
                    table.sandboxes.insert(
                        pack.clone(),
                        (SandboxPin::Wasm(module), decl.grant_asked.powers),
                    );
                    here = Here::PassedOn;
                }
                BodyForm::Organ { build } => {
                    table.organs.insert(pack.clone(), build);
                    here = Here::PassedOn;
                }
                BodyForm::None | BodyForm::Compiled => {}
            }
        }
        table.packs.insert(pack.clone(), here);
        let body = match here {
            Here::Active => row.pin_in_force().and_then(|pin| bodies.iter().find(|b| b.pin() == pin).cloned()),
            Here::PassedOn => None,
            Here::NoPinInForce | Here::Candidate | Here::Off | Here::Removed => continue,
        };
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
