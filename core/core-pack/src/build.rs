//! Putting a build together: the Register's rule at the level of packs (DESIGN.md 3.17 and 4.5;
//! step 2, 4.2 and 4.5 "Before any vault: the build").
//!
//! From the core's own declaration and the declarations of the compiled packs, sorted by name, one
//! closed `Register` per sort. A name declared twice is refused, naming both packs. The result is
//! ONE value, [`Tables`], with a part for each notion: the Gate hands each notion its own part
//! (step 2, 4.2: "Nobody below the Gate reads the catalogue").

use crate::declaration::{
    ActPowerDecl, Callers, Declaration, EffectDecl, FencePolicyDecl, HookAt, HookDecl, NameTable,
    NameTables, NameUsed, Pin, PortDecl, SettlementDecl, VerbDecl, VerbPattern,
};
use crate::validate::{is_reserved, validate};
use crate::{CORE, CORE_PREFIXES, words};
use core_base::register::{Name, Refusal, Register, RegisterBuilder};
use core_decls::schedule::JobDecl;
use core_decls::secret::RequestTable;
use core_decls::setting::KeyDecl;
use core_setting::KeyTable;
use core_rows::store::KindDecl;
use std::collections::{BTreeMap, BTreeSet};

/// Need G34 (design part e): the notions EVERY write of which is direct-only, so no forward and no call nested in
/// one reaches it. The sweep of the core's bodies for the verbs that append a signed act (an `ActDraft`, or a
/// revision the signer's device signs) found them in Grant, Pack, People, Machine, Vault, Setting, Scope (a room's
/// or a thread's roster, in a rooted vault) and Project (the seats' revisions); with them stand Check-in (mode rows,
/// asks, answers: a bridge never lifts an ask), Secret, Replica, Line (money lines) and Schedule (an arming outlives
/// its session and fires as its armer: a standing act in the caller's name). A risky Setting is among
/// Setting's writes: until a forward reads the mark per key, every Setting write is direct-only. Their reads stay
/// forwardable; an erase anywhere is direct-only by its effect (`core_pack_api::VerbDecl::is_direct_only`).
const CORE_DIRECT_ONLY_NOTIONS: &[&str] = &[
    "grant", "checkin", "mcp", "pack", "people", "vault", "machine", "secret", "replica",
    "setting", "line", "scope", "project", "schedule",
];

/// A write of the core's in one of [`CORE_DIRECT_ONLY_NOTIONS`]. The core's declaration keeps its bytes and its pin:
/// the mark is set in the table of verbs alone.
fn is_a_cores_direct_only_write(verb: &VerbDecl) -> bool {
    verb.is_write()
        && verb.name.as_str().split('.').next()
            .is_some_and(|notion| CORE_DIRECT_ONLY_NOTIONS.contains(&notion))
}

/// A verb in the table of verbs, with what the Gate reads off it as data.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VerbEntry {
    pub decl: VerbDecl,
    /// It names no way to be undone, or says it cannot be: on silence it holds (DESIGN.md 3.7).
    pub holds_on_silence: bool,
    /// Need G34: no forward reaches it, nor any call nested inside one (`Declaration::is_direct_only`).
    pub direct_only: bool,
    /// A caller's program must stop here. A guarded effect alone goes to Check-in instead.
    pub direct_only_in_program: bool,
    /// This verb may call on behalf of its caller without adding this pack to the chain.
    pub runs_caller_program: bool,
    /// Room-seat guard role declared in `room_bindings` or `bound_verbs`.
    pub room_seat: Option<crate::room_binding::RoomSeatVerb>,
    /// The plain facts its pack says of it (`Declaration::verb_marks`); most verbs have none.
    pub marks: BTreeSet<core_pack_api::VerbMark>,
}

/// A hook in the order the Gate runs hooks at one point: higher priority first; ties break on the
/// content hash of the declaring pack, then the hook's name (ARCH-0080 "Ordering": "Every device
/// orders two installs the same way").
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HookEntry {
    pub owner: Name,
    pub decl: HookDecl,
    pub tie: crate::declaration::ContentHash,
}

/// The tables of declarations: one value, with a part for each notion.
#[derive(Clone, Debug)]
pub struct Tables {
    /// For Store and Memory: the table of kinds.
    pub kinds: Register<KindDecl>,
    /// For Setting: the table of keys.
    pub keys: KeyTable,
    /// For Schedule: the jobs.
    pub jobs: Register<JobDecl>,
    /// For the Gate: the verbs, their declared privileged act powers, the effects they reach, the hooks in running order, the ports.
    pub verbs: Register<VerbEntry>,
    pub act_powers: Register<ActPowerDecl>,
    pub effects: Register<EffectDecl>,
    pub hooks: Vec<HookEntry>,
    pub ports: Register<PortDecl>,
    /// For every notion's refusals and receipts: the words.
    pub words: Register<()>,
    /// For Fingerprint's distinctness check: the purposes.
    pub purposes: Register<()>,
    /// For Secret's broker: each pack's table of request classes (D10).
    pub requests: BTreeMap<Name, RequestTable>,
    /// The declarations that went in, in name order.
    pub pins: Vec<Pin>,
    /// For the Gate's tick (need G2): the kinds each pack hears, by pack; a pack that hears nothing is not here.
    pub hears: BTreeMap<Name, Vec<Name>>,
    /// The kinds of work the packs in force declare (need G4), by the kind's name, each with its pack.
    pub work: BTreeMap<Name, (Name, core_pack_api::WorkDecl)>,
    /// Need G34: the carries the packs in force declare, by their entry verb, each with its bridge pack.
    pub carries: BTreeMap<Name, (Name, core_pack_api::CarryDecl)>,
    /// The declared room-binding kinds of the packs in force, keyed by binding kind.
    pub room_bindings: BTreeMap<Name, crate::room_binding::RoomBindingEntry>,
    /// Memory settlement bindings by the pack that owns the kinds and policy keys.
    pub settlements: BTreeMap<Name, SettlementDecl>,
    /// Runner fence policy keys and taint labels by the one pack that declares them.
    pub fence_policy: Option<(Name, FencePolicyDecl)>,
    /// The role presets of the packs that went in (`RolePreset`), by role. Only a verb of the declaring pack's OWN
    /// that reaches no guarded effect is here: a power of the core, of another pack or of a guarded effect is held
    /// by a Grant, never by a preset. A pack of the build is in these tables whatever its state in a vault: the
    /// Gate joins to the role table in force only the presets of the packs in force there.
    pub role_presets: BTreeMap<Name, BTreeSet<Name>>,
    /// Names under the prefix of a pack that is not in this build: the item that uses one is not available here
    /// until that pack arrives (card T15). The build is not refused for them.
    pub waiting: Vec<NameUsed>,
    /// Powers the core's own declaration uses that no verb is named by and the role table's core powers do not hold
    /// (card T15: "the five get their verb, or move under the pack that will bring it").
    // TRIAL[pack-core-powers]: shown, not refused, until each gets its verb (`machine.hold` is the first); a pack's power that resolves nowhere is refused.
    pub core_powers_without_verb: Vec<NameUsed>,
    /// Whether this build allows an act on `vault.crypto_policy` to ask a signature line above format 1 (the Gate's
    /// open sets it from its host's option `line_raise_allowed`; false here, from declarations alone). Off, such an
    /// act counts for nothing in the fold and the signer refuses it (`secret.policy_line_raise_not_built`).
    pub line_raise_allowed: bool,
    /// Need G50: the one pack, by its pin, that fills each keeper port a kind of the core's names
    /// (`KindDecl::keeper_port`). A port nobody fills is not here: its kinds stay unwritten. A second filler is
    /// refused where it is added (`pack.keeper_port_filled_twice`); an upgrade of the filler keeps the port.
    pub keepers: BTreeMap<Name, Pin>,
    /// The texts the packs in force ship for a vault to fork, and the bytes this build holds of them. The Gate sets them
    /// from the catalogue and the bodies it opened with; empty here, from declarations alone.
    pub texts: crate::files::text::Texts,
    /// How the rows of the packs' kinds are cited to a model (`Declaration::cited`), by the kind: a kind that is not
    /// here is cited by the ordinary letters of its table. The Gate sets it from the declarations it opened with and
    /// the catalogue, which says whose letters are whose; empty here, from declarations alone.
    pub cited: BTreeMap<Name, core_pack_api::Citation>,
    /// The plain facts each pack says of its own kinds (`Declaration::kind_marks`); most kinds have none.
    pub kind_marks: BTreeMap<Name, BTreeSet<core_pack_api::KindMark>>,
    /// The kinds of file the packs keep (`Declaration::file_kinds`), by the file's kind, each with its pack. A pack of
    /// the build is here whatever its state in a vault: its read verb is in force only where the pack is.
    pub file_kinds: BTreeMap<Name, (Name, core_pack_api::FileKindDecl)>,
}

// TRIAL[pack-powers]: the core still has powers with no corresponding verb.
// Before-hooks and risky Settings also grant powers independently of a verb declaration.
fn implicit_power<'a>(name: &Name, key: impl FnOnce(&Name) -> Option<&'a KeyDecl>) -> bool {
    core_decls::grant::powers::CORE.contains(name)
        || crate::hooks::verb_run_before(name).is_some()
        || name.as_str()
            .strip_prefix("setting.key.")
            .and_then(|k| Name::parse(k).ok())
            .and_then(|k| key(&k))
            .is_some_and(|d| !d.set_by.is_normal())
}

impl NameTables for Tables {
    fn holds(&self, table: NameTable, name: &Name) -> bool {
        match table {
            NameTable::CheckinClass => core_decls::checkin::classes::ALL.contains(name),
            NameTable::Power => self.verbs.get(name).is_some()
                || self.act_powers.get(name).is_some()
                || implicit_power(name, |key| self.keys.get(key)),
            NameTable::Effect => self.effects.get(name).is_some(),
            NameTable::Port => self.ports.get(name).is_some(),
            NameTable::SettingKey => self.keys.get(name).is_some(),
            NameTable::Verb => self.verbs.get(name).is_some(),
            NameTable::Kind => self.kinds.get(name).is_some(),
        }
    }
}

/// A verb's call to a port operation, or the line of a verb that fills one (need G1): the operation is one the port
/// declares. A port that lists no operations is called whole, inside the vault, under any operation name (card T12).
pub fn check_operation(verb: &Name, port: &PortDecl, operation: &Name) -> Result<(), Refusal> {
    if port.operations.is_empty() || port.operation(operation).is_some() {
        return Ok(());
    }
    Err(Refusal::new(
        words::NO_SUCH_OPERATION,
        format!("the verb {verb} calls the operation {operation} of the port {}, which declares no such operation", port.name),
    ))
}

/// A pack's verb may fill only an inside operation not reserved for the host.
pub fn check_filled_inside(verb: &core_pack_api::VerbDecl, port: &PortDecl) -> Result<(), Refusal> {
    let Some(op) = verb.fills.as_ref()
        .filter(|line| line.port == port.name)
        .and_then(|line| port.operation(&line.operation))
        .filter(|op| op.reach != core_pack_api::Reach::Inside || op.host_filled)
    else {
        return Ok(());
    };
    let why = if op.host_filled { "which the host fills" } else { "which leaves the vault" };
    Err(Refusal::new(words::FILLER_ENTRY, format!(
        "the verb {}: it fills the operation {} of the port {}, {why}: \
         a host fills such an operation, never a pack's verb",
        verb.name, op.name, port.name,
    )))
}

/// What the check of the role rows against the verbs found (card T15).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RoleCheck {
    /// Verbs of the core whose callers are holders of their power and whose power no role row holds: the Owner, or
    /// a holder a Grant names the power to, calls them. Shown, not refused: some are the Owner's by design.
    pub in_no_role_row: Vec<Name>,
}

/// Card T15: the role rows, given as (role, power) pairs, checked against the table of verbs both ways. A power a
/// role row holds that no verb of the build is guarded by stops the build ("A missing power is a missing verb",
/// ARCH-0082); a core verb that no role row reaches and whose callers say no other way is listed (`in_no_role_row`).
pub fn check_role_rows<'a>(tables: &Tables, rows: impl IntoIterator<Item = (&'a Name, &'a Name)>) -> Result<RoleCheck, Refusal> {
    let mut held = std::collections::BTreeSet::new();
    for (role, power) in rows {
        if !tables.verbs.iter().any(|d| &d.what.decl.power == power) {
            return Err(Refusal::new(
                words::UNKNOWN_REFERENCE,
                format!("the role {role} holds the power {power}, which no verb of this build is guarded by"),
            ));
        }
        held.insert(power.clone());
    }
    let in_no_role_row = tables
        .verbs
        .iter()
        .filter(|d| d.owner == CORE && d.what.decl.callers == Callers::HoldersOfPower && !held.contains(&d.what.decl.power))
        .map(|d| d.name.clone())
        .collect();
    Ok(RoleCheck { in_no_role_row })
}

impl Tables {

    /// The verbs whose owner is this pack.
    pub fn verbs_of<'a>(&'a self, pack: &'a Name) -> impl Iterator<Item = &'a VerbEntry> + 'a {
        self.verbs.iter().filter(move |d| &d.owner == pack).map(|d| &d.what)
    }
    /// True when the verb declares at least one port operation that is an effect outside, and every such operation is
    /// declared safe to send again (card T12: "An operation of a port declared safe to repeat"; GA-5).
    pub fn safe_to_repeat(&self, verb: &Name) -> bool {
        let Some(entry) = self.verbs.get(verb) else { return false };
        let mut effects = entry.decl.ports.iter().filter_map(|c| self.ports.get(&c.port).and_then(|p| p.operation(&c.operation)));
        let mut any = false;
        let all = effects.all(|op| {
            if op.reach != crate::declaration::Reach::EffectOutside {
                return true;
            }
            any = true;
            op.safe_to_repeat
        });
        any && all
    }
    /// The hooks that run before (or after) a verb, in order.
    pub fn hooks_on<'a>(&'a self, verb: &'a Name, phase: crate::declaration::Phase) -> impl Iterator<Item = &'a HookEntry> + 'a {
        self.hooks.iter().filter(move |h| match (&h.decl.at, phase) {
            (HookAt::Before(s), crate::declaration::Phase::Before) | (HookAt::After(s), crate::declaration::Phase::After) => {
                s.verbs.iter().any(|p| p.matches(verb))
            }
            _ => false,
        })
    }
}

/// Puts a build together from the core's own declaration and the declarations of the compiled
/// packs. Every declaration is validated; the packs are taken in name order whatever order they
/// are handed in, so the result is the same on every platform (DESIGN.md 4.5).
pub fn put_together(core: &Declaration, compiled: &[Declaration]) -> Result<Tables, Refusal> {
    put_together_with(core, compiled, &[])
}

/// The rules the core's notions supply for keys they own, each as its owner, the name a key's declaration gives
/// (`KeyDecl::supplied_rule`) and the rule: plain functions, so they travel beside the declarations and never in
/// one. The table of keys finds a rule by its owner and its name, so a key of another owner cannot name it.
pub type SuppliedRules<'a> = &'a [(Name, Name, core_decls::setting::SuppliedRule)];

/// [`put_together`] with the supplied rules of the core's notions, handed on to the table of keys
/// (`KeyTable::build_with`): a key that names a rule not handed in stops the build.
pub fn put_together_with(core: &Declaration, compiled: &[Declaration], supplied: SuppliedRules<'_>) -> Result<Tables, Refusal> {
    TablesBuilder::compiled(core, compiled)?.close(supplied)
}

/// The tables at `open`: the build's, then the declarations installed in this vault that are not
/// compiled in, in name order. An installed declaration that does not fit (it fails validation,
/// or a name of it clashes) is left out with its refusal, and the vault still opens (PK-5).
pub fn open_tables(
    core: &Declaration,
    compiled: &[Declaration],
    installed: &[Declaration],
) -> Result<(Tables, Vec<(Pin, Refusal)>), Refusal> {
    open_tables_with(core, compiled, installed, &[])
}

/// [`open_tables`] with the supplied rules of the core's notions, as [`put_together_with`].
pub fn open_tables_with(
    core: &Declaration,
    compiled: &[Declaration],
    installed: &[Declaration],
    supplied: SuppliedRules<'_>,
) -> Result<(Tables, Vec<(Pin, Refusal)>), Refusal> {
    let mut b = TablesBuilder::compiled(core, compiled)?;
    let mut rest: Vec<&Declaration> = installed.iter().filter(|d| !compiled.iter().any(|c| c.name == d.name)).collect();
    rest.sort_by(|a, c| a.name.cmp(&c.name));
    let mut left_out = Vec::new();
    for decl in rest {
        if let Err(refusal) = b.add(decl) {
            left_out.push((decl.pin(), refusal));
        }
    }
    Ok((b.close(supplied)?, left_out))
}

/// Checks a declaration that is about to be installed while the vault runs against the tables in
/// force: it validates, its names clash with none in force, its references resolve, and it brings
/// values for keys that exist and no new key (DESIGN.md 3.8 and 4.5; Setting's own check). For an
/// upgrade, the names of the version in force are left out first: a newer version is not a clash. The answer is the
/// names under a pack that is not installed: the item that uses one is not available here until that pack arrives
/// (card T15); the install is not refused for them.
pub fn check_install(tables: &Tables, decl: &Declaration) -> Result<Vec<NameUsed>, Refusal> {
    if is_reserved(&decl.name) {
        return Err(reserved(&decl.name));
    }
    validate(decl)?;
    decl.check_overrides()?;
    for replacement in &decl.replaces {
        let key = tables.keys.require(&replacement.target)?;
        if key.default != replacement.compatibility {
            return Err(Refusal::new(
                core_setting::words::DECLARATION_INVALID,
                format!(
                    "{} is not compatible with the stock binding for {}",
                    decl.name, key.name
                ),
            ));
        }
    }
    core_setting::check_pack_install(
        &tables.keys,
        &decl.keys,
        &decl
            .values
            .iter()
            .map(|v| (v.key.clone(), v.value.clone()))
            .chain(decl.overrides().map(|(key, value)| (key.clone(), value)))
            .collect::<Vec<_>>(),
    )?;
    blocking_hooks_ask_their_powers(tables, decl)?;
    carries_admitted(tables, decl)?;
    let mut b = TablesBuilder::from_tables(tables, &decl.name);
    b.check_owner(&decl.name)?;
    // Only a build may introduce keys. Setting checked the installed pack's values above.
    b.add_validated(decl, std::iter::empty())?;
    b.resolve_names().map(|(waiting, _)| waiting)
}

/// A blocking hook ([`crate::hooks::blocks`]) is run only for an act its pack's own Grant reaches, and an act it is
/// not run for goes on unguarded. So a pack that declares one on a verb that is not its own asks for that verb's
/// power (`grant_asked.powers`), or the install, the replace and the upgrade are refused: for a verb its selector
/// names exactly, the power the verb in force declares, else the verb's own name; for a prefix, the power of
/// every verb in force under it. It does not give
/// the Grant: the Owner still may narrow it, and the hook is then passed over with its note on the act.
/// A verb that arrives later, named exactly or under a prefix, is checked when its pack is installed ([`hooks_that_waited_ask_the_power`]).
fn blocking_hooks_ask_their_powers(tables: &Tables, decl: &Declaration) -> Result<(), Refusal> {
    let own = |verb: &Name| decl.verbs.iter().any(|v| &v.name == verb);
    for hook in decl.hooks.iter().filter(|hook| crate::hooks::blocks(hook)) {
        let (HookAt::Before(on) | HookAt::After(on)) = &hook.at else { continue };
        // For each verb the hook binds to: the verb, the power its acts are judged under, and whether it is the core's.
        let named = on.verbs.iter().filter_map(|pattern| match pattern {
            VerbPattern::Exact(verb) if !own(verb) => {
                let in_force = tables
                    .verbs
                    .iter()
                    .find(|entry| entry.owner != decl.name && entry.what.decl.name == *verb);
                Some((verb.clone(), in_force.map_or(verb.clone(), |entry| entry.what.decl.power.clone()), in_force.is_some_and(|entry| entry.owner == CORE)))
            }
            _ => None,
        });
        let in_force = tables.verbs.iter().filter(|entry| entry.owner != decl.name && on.verbs.iter().any(|pattern| matches!(pattern, VerbPattern::Under(_)) && pattern.matches(&entry.what.decl.name))).map(|entry| (entry.what.decl.name.clone(), entry.what.decl.power.clone(), entry.owner == CORE));
        if let Some((verb, power, of_the_core)) = named.chain(in_force).find(|(verb, power, of_the_core)| !asks_the_power(&decl.grant_asked.powers, &hook.at, verb, power, *of_the_core)) {
            let narrower = if of_the_core { "the power to run before a verb is taken for a verb of a pack, not for one of the core".to_string() } else { format!("or, for a hook before the verb, the narrower {}", crate::hooks::run_before(&verb)) };
            return Err(Refusal::new(words::BLOCKING_HOOK_ASKS_NO_POWER, format!("the hook {} of the pack {} may stop an act (it declares Skip or Ask) and binds to the verb {verb}, whose power {power} the pack does not ask for: a hook is run only inside its pack's own Grant, so add {power} to grant_asked.powers; {narrower}", hook.name, decl.name)));
        }
    }
    Ok(())
}

/// Need G34 (the design "Carried calls", part a, ADMISSION): each carry's entry is a verb of the pack's own that
/// holders of its power call and that is not direct-only; its life is a run (a try and an attachment are not built
/// yet); every target exists (an exact verb in force or of this declaration, or `Under` a pack in force that is not
/// the core), is not an exact direct-only verb (a direct-only verb `Under` a pack is refused at every forward), is
/// no carry entry (no bridge behind a bridge), is no verb of the bridge's own pack, `Exact` or `Under` (a carried
/// answer handed to the bridge's own write would land where the bridge's later acts read it under its own Grant), and
/// is a read when the carry carries reads only.
fn carries_admitted(tables: &Tables, decl: &Declaration) -> Result<(), Refusal> {
    let refused = |carry: &core_pack_api::CarryDecl, why: String| Err(Refusal::new(words::CARRY_NOT_ADMITTED, format!("the carry of {} by {}: {why}", carry.entry, decl.name)));
    let is_entry = |verb: &Name| {
        tables.carries.get(verb).is_some_and(|(owner, _)| owner != &decl.name)
            || decl.carries.iter().any(|carry| &carry.entry == verb)
    };
    for carry in &decl.carries {
        match decl.verbs.iter().find(|v| v.name == carry.entry) {
            Some(entry) if !decl.is_direct_only(entry) => {}
            _ => return refused(carry, "the entry is no verb of the pack's own that holders of its power call".into()),
        }
        if carry.live != core_pack_api::CarryLive::Run {
            return refused(carry, "only a carry that lives with a run is built; a try's and an attachment's come later".into());
        }
        for pattern in &carry.targets {
            if matches!(pattern, VerbPattern::Under(pack) if *pack == decl.name) || decl.verbs.iter().any(|v| pattern.matches(&v.name)) {
                return refused(carry, "a target is a verb of the bridge's own pack: what a forward answers never reaches the bridge's own acts".into());
            }
            let reached = || {
                tables.verbs.iter()
                    .filter(|entry| entry.owner != decl.name && pattern.matches(&entry.what.decl.name))
                    .map(|entry| &entry.what)
            };
            match pattern {
                VerbPattern::Under(pack) if *pack == CORE || !tables.pins.iter().any(|p| &p.name == pack) => {
                    return refused(carry, format!("{pack} is no pack in force whose verbs it may carry"));
                }
                VerbPattern::Exact(verb) if reached().next().is_none() => {
                    return refused(carry, format!("no verb {verb} is in force"));
                }
                VerbPattern::Exact(verb) if reached().any(|v| v.direct_only) => {
                    return refused(carry, format!("{verb} is direct-only: the caller calls it themselves"));
                }
                _ => {}
            }
            if let Some(v) = reached().find(|v| is_entry(&v.decl.name)) {
                return refused(carry, format!("{} is a carry entry: no bridge behind a bridge", v.decl.name));
            }
            if carry.reads_only && let Some(v) = reached().find(|v| v.decl.is_write()) {
                return refused(carry, format!("it carries reads only, and {} writes", v.decl.name));
            }
        }
    }
    Ok(())
}

/// What a blocking hook at `at` must have asked for to be run for the acts of `verb`: the power those acts are
/// judged under; or, BEFORE a verb that is not the core's, the narrower power to run before it
/// (`hooks::run_before`). A hook after the verb is handed the verb's result and needs the verb's own power.
fn asks_the_power(asked: &BTreeSet<Name>, at: &HookAt, verb: &Name, power: &Name, of_the_core: bool) -> bool {
    asked.contains(power) || (!of_the_core && matches!(at, HookAt::Before(_)) && asked.contains(&crate::hooks::run_before(verb)))
}

/// The same check for the blocking hooks IN FORCE that waited for a verb the declaration `decl` now brings (a hook
/// may name exactly a verb of a pack that is not installed): each is checked against the power that verb is judged
/// under, which nobody knew when the hook's pack was installed. The same for a verb in force that `decl` (a replace or
/// an upgrade of its pack) gives ANOTHER power: every blocking hook in force that binds to it, by its name or by a
/// pattern, is checked against the new power. `asked_by`: the powers the declaration in force of
/// a pack asks for (the caller reads the catalogue). A hook whose pack asks neither that power nor, before the
/// verb, the power to run before it would be passed over on every act: the install of `decl` is refused, and the
/// word's line names the hook's pack and what it must ask.
pub fn hooks_that_waited_ask_the_power(tables: &Tables, decl: &Declaration, asked_by: &dyn Fn(&Name) -> BTreeSet<Name>) -> Result<(), Refusal> {
    for hook in tables.hooks.iter().filter(|hook| hook.owner != decl.name && crate::hooks::blocks(&hook.decl)) {
        let (HookAt::Before(on) | HookAt::After(on)) = &hook.decl.at else { continue };
        let brought = decl.verbs.iter().filter(|verb| match tables.verbs.get(&verb.name) {
            // A verb that arrives: a hook that names it, exactly or by a prefix, waited for it.
            None => on.verbs.iter().any(|pattern| pattern.matches(&verb.name)),
            // A verb in force that a replace or an upgrade gives another power: every hook that binds to it.
            Some(in_force) => in_force.decl.power != verb.power && on.verbs.iter().any(|pattern| pattern.matches(&verb.name)),
        });
        let asked = asked_by(&hook.owner);
        if let Some(verb) = brought.into_iter().find(|verb| !asks_the_power(&asked, &hook.decl.at, &verb.name, &verb.power, false)) {
            return Err(Refusal::new(words::BLOCKING_HOOK_ASKS_NO_POWER, format!("the hook {} of the pack {} may stop an act and waited for the verb {}, which the pack {} brings under the power {}: the pack {} asks neither for it nor for {}, so its hook would be passed over on every such act; upgrade it to ask for one of them, or remove it, and install again", hook.decl.name, hook.owner, verb.name, decl.name, verb.power, hook.owner, crate::hooks::run_before(&verb.name))));
        }
    }
    Ok(())
}

fn reserved(name: &Name) -> Refusal {
    Refusal::new(words::RESERVED_NAME, format!("{name} is the core's own name or a notion's; no pack may take it"))
}

/// The lists while they are put together. Each [`TablesBuilder::add`] takes a declaration whole or
/// not at all, so a declaration left out leaves nothing behind.
#[derive(Default)]
struct TablesBuilder<'a> {
    kinds: BTreeMap<Name, (Name, KindDecl)>,
    keys: BTreeMap<Name, (Name, KeyDecl)>,
    jobs: BTreeMap<Name, (Name, JobDecl)>,
    verbs: BTreeMap<Name, (Name, VerbEntry)>,
    act_powers: BTreeMap<Name, (Name, ActPowerDecl)>,
    effects: BTreeMap<Name, (Name, EffectDecl)>,
    hooks: BTreeMap<Name, (Name, HookEntry)>,
    ports: BTreeMap<Name, (Name, PortDecl)>,
    words: BTreeMap<Name, (Name, ())>,
    purposes: BTreeMap<Name, (Name, ())>,
    pins: Vec<Pin>,
    room_bindings: BTreeMap<Name, crate::room_binding::RoomBindingEntry>,
    fence_policy: Option<(Name, FencePolicyDecl)>,
    /// The declarations taken, whose names are resolved at the end, when every declaration is in (card T15).
    taken: Vec<&'a Declaration>,
    /// Need G50: the filler of each keeper port taken so far (`Tables::keepers`).
    keepers: BTreeMap<Name, Pin>,
}

impl NameTables for TablesBuilder<'_> {
    fn holds(&self, table: NameTable, name: &Name) -> bool {
        match table {
            NameTable::CheckinClass => core_decls::checkin::classes::ALL.contains(name),
            NameTable::Power => self.verbs.contains_key(name)
                || self.act_powers.contains_key(name)
                || implicit_power(name, |key| self.keys.get(key).map(|(_, d)| d)),
            NameTable::Effect => self.effects.contains_key(name),
            NameTable::Port => self.ports.contains_key(name),
            NameTable::SettingKey => self.keys.contains_key(name),
            NameTable::Verb => self.verbs.contains_key(name),
            NameTable::Kind => self.kinds.contains_key(name),
        }
    }
}

fn twice(sort: &str, name: &Name, first: &Name, second: &Name) -> Refusal {
    Refusal::new(words::DECLARED_TWICE, format!("the {sort} {name} is declared twice: by {first} and by {second}"))
}

fn stage<T>(
    map: &BTreeMap<Name, (Name, T)>,
    sort: &str,
    owner: &Name,
    items: impl IntoIterator<Item = (Name, T)>,
) -> Result<Vec<(Name, T)>, Refusal> {
    let items = items.into_iter();
    let mut staged = Vec::with_capacity(items.size_hint().0);
    for (name, what) in items {
        if let Some((first, _)) = map.get(&name) {
            return Err(twice(sort, &name, first, owner));
        }
        staged.push((name, what));
    }
    Ok(staged)
}

impl<'a> TablesBuilder<'a> {
    fn compiled(core: &'a Declaration, compiled: &'a [Declaration]) -> Result<Self, Refusal> {
        if core.name != CORE {
            return Err(Refusal::new(words::RESERVED_NAME, format!("the core's own declaration is named {CORE}, not {}", core.name)));
        }
        let mut builder = Self::default();
        builder.add(core)?;
        let mut sorted: Vec<_> = compiled.iter().collect();
        sorted.sort_by(|a, b| a.name.cmp(&b.name));
        for decl in sorted {
            builder.add(decl)?;
        }
        Ok(builder)
    }

    // Replacing a pack frees its names. The existing keys stay because only a build can add keys.
    fn from_tables(t: &Tables, without: &Name) -> Self {
        fn keep<T: Clone>(r: &Register<T>, without: &Name) -> BTreeMap<Name, (Name, T)> {
            r.iter().filter(|d| &d.owner != without).map(|d| (d.name.clone(), (d.owner.clone(), d.what.clone()))).collect()
        }
        TablesBuilder {
            kinds: keep(&t.kinds, without),
            keys: t.keys.all().map(|k| (k.name.clone(), (t.keys.owner_of(&k.name).cloned().unwrap_or(CORE), k.clone()))).collect(),
            jobs: keep(&t.jobs, without),
            verbs: keep(&t.verbs, without),
            act_powers: keep(&t.act_powers, without),
            effects: keep(&t.effects, without),
            hooks: t.hooks.iter().filter(|h| &h.owner != without).map(|h| (h.decl.name.clone(), (h.owner.clone(), h.clone()))).collect(),
            ports: keep(&t.ports, without),
            words: keep(&t.words, without),
            purposes: keep(&t.purposes, without),
            pins: t.pins.iter().filter(|p| &p.name != without).cloned().collect(),
            room_bindings: t.room_bindings.iter().filter(|(_, e)| &e.owner != without).map(|(k, e)| (k.clone(), e.clone())).collect(),
            fence_policy: t
                .fence_policy
                .as_ref()
                .filter(|(owner, _)| owner != without)
                .cloned(),
            taken: Vec::new(),
            keepers: t.keepers.iter().filter(|(_, pin)| &pin.name != without).map(|(port, pin)| (port.clone(), pin.clone())).collect(),
        }
    }

    /// Adds one declaration whole, or refuses it and changes nothing.
    fn add(&mut self, decl: &'a Declaration) -> Result<(), Refusal> {
        self.check_owner(&decl.name)?;
        validate(decl)?;
        let retired = decl.retired_keys.iter().map(|k| KeyDecl { retired: true, ..k.clone() });
        self.add_validated(decl, decl.keys.iter().cloned().chain(retired))
    }

    fn already_shared(&self, decl: &Declaration, word: &Name) -> bool {
        self.words.contains_key(word)
            && crate::room_binding::is_room_binding_error_word(word)
            && crate::room_binding::decl_uses_room_binding(decl)
    }

    fn check_owner(&self, owner: &Name) -> Result<(), Refusal> {
        if *owner == CORE {
            return Ok(());
        }
        if is_reserved(owner) {
            return Err(reserved(owner));
        }
        // Otherwise `a` would also own all the names of `a.b`.
        if let Some(other) = self.pins.iter().map(|p| &p.name)
            .find(|o| **o != CORE && (owner.is_under(o) || o.is_under(owner)))
        {
            return Err(Refusal::new(
                words::DECLARED_TWICE,
                format!("the pack {owner} and the pack {other} share a name: one sits under the other"),
            ));
        }
        Ok(())
    }

    fn add_validated(
        &mut self,
        decl: &'a Declaration,
        keys: impl Iterator<Item = KeyDecl>,
    ) -> Result<(), Refusal> {
        let owner = &decl.name;
        let pin = decl.pin();
        let tie = pin.hash;

        let kinds = stage(&self.kinds, "kind", owner, decl.kinds.iter().map(|k| (k.name.clone(), k.clone())))?;
        let keys = stage(&self.keys, "setting key", owner, keys.map(|k| (k.name.clone(), k)))?;
        let jobs = stage(&self.jobs, "job", owner, decl.jobs.iter().map(|j| (j.name.clone(), j.clone())))?;
        if let Some((first_verb, (first_owner, _))) = self
            .verbs
            .iter()
            .find(|(_, (_, e))| e.marks.contains(&core_pack_api::VerbMark::RunsArmersProgram))
            && decl.verb_marks.iter().any(|(v, m)| {
                *m == core_pack_api::VerbMark::RunsArmersProgram
                    && decl.verbs.iter().any(|d| &d.name == v)
            })
        {
            return Err(twice("armers program runner verb", first_verb, first_owner, owner));
        }
        let verbs = stage(
            &self.verbs,
            "verb",
            owner,
            decl.verbs.iter().map(|v| {
                let core_write = *owner == CORE && is_a_cores_direct_only_write(v);
                let entry = VerbEntry {
                    holds_on_silence: v.holds_on_silence(),
                    direct_only: decl.is_direct_only(v) || core_write,
                    direct_only_in_program: (!v.callers.is_holders_of_power() && v.fills.is_none())
                        || decl.direct_only.contains(&v.name)
                        || core_write,
                    runs_caller_program: decl.runs_caller_program(&v.name),
                    room_seat: room_seat_for(decl, &v.name),
                    marks: decl.verb_marks.iter().filter(|(verb, _)| *verb == v.name).map(|(_, mark)| *mark).collect(),
                    decl: v.clone(),
                };
                (v.name.clone(), entry)
            }),
        )?;
        let act_powers = stage(
            &self.act_powers,
            "act power",
            owner,
            decl.act_powers.iter().map(|ap| (ap.power.clone(), ap.clone())),
        )?;
        let effects = stage(&self.effects, "effect", owner, decl.effects.iter().map(|e| (e.name.clone(), e.clone())))?;
        let hooks = stage(
            &self.hooks,
            "hook",
            owner,
            decl.hooks.iter().map(|h| {
                (h.name.clone(), HookEntry { owner: owner.clone(), decl: h.clone(), tie })
            }),
        )?;
        let ports = stage(&self.ports, "port", owner, decl.ports_offered.iter().map(|p| (p.name.clone(), p.clone())))?;
        let ws = stage(
            &self.words,
            "word",
            owner,
            decl.words
                .receipt_words
                .iter()
                .chain(&decl.words.error_words)
                .filter(|w| !self.already_shared(decl, w))
                .map(|w| (w.clone(), ())),
        )?;
        let purposes = stage(&self.purposes, "purpose", owner, decl.words.purposes.iter().map(|p| (p.clone(), ())))?;
        let keeps = self.keeper_ports_filled(decl)?;
        let mut room_bindings = Vec::new();
        for rb in &decl.room_bindings {
            if let Some(first) = self.room_bindings.get(&rb.kind) {
                return Err(twice("room binding", &rb.kind, &first.owner, owner));
            }
            let table = decl
                .kinds
                .iter()
                .find(|k| k.name == rb.kind)
                .expect("validated: room binding kind is declared")
                .table
                .clone();
            room_bindings.push((
                rb.kind.clone(),
                crate::room_binding::RoomBindingEntry {
                    owner: owner.clone(),
                    kind: rb.kind.clone(),
                    table,
                    bind_verb: rb.bind_verb.clone(),
                    conversation_purpose: rb.conversation_purpose.clone(),
                },
            ));
        }
        if decl.fence_policy.is_some()
            && let Some((first_owner, _)) = &self.fence_policy
        {
            return Err(Refusal::new(
                words::DECLARED_TWICE,
                format!("fence_policy is declared twice: by {first_owner} and by {owner}"),
            ));
        }

        // Only mutate the builder after the last possible refusal (PK-5).
        fn put<T>(map: &mut BTreeMap<Name, (Name, T)>, owner: &Name, items: Vec<(Name, T)>) {
            for (n, t) in items {
                map.insert(n, (owner.clone(), t));
            }
        }
        put(&mut self.kinds, owner, kinds);
        self.keepers.extend(keeps.into_iter().map(|port| (port, pin.clone())));
        put(&mut self.keys, owner, keys);
        put(&mut self.jobs, owner, jobs);
        put(&mut self.verbs, owner, verbs);
        put(&mut self.act_powers, owner, act_powers);
        put(&mut self.effects, owner, effects);
        put(&mut self.hooks, owner, hooks);
        put(&mut self.ports, owner, ports);
        put(&mut self.words, owner, ws);
        put(&mut self.purposes, owner, purposes);
        self.pins.push(pin);
        self.taken.push(decl);

        if let Some(fence_policy) = &decl.fence_policy {
            self.fence_policy = Some((owner.clone(), fence_policy.clone()));
        }
        self.room_bindings.extend(room_bindings);
        Ok(())
    }

    /// A hook and a hearing wait for missing packs. A bound verb can also wait
    /// for a newer version of a pack that doesn't declare its binding kind yet.
    fn check_references(&self) -> Result<Vec<NameUsed>, Refusal> {
        let mut waiting = Vec::new();
        // Keep refusal and wait-list order stable: hook/hearing references, then
        // bound verbs, then the references that cannot wait.
        for decl in &self.taken {
            let owner = &decl.name;
            let mut check = |table, name: &Name, by: &Name| {
                if self.holds(table, name) {
                    return Ok(());
                }
                if self.owns_prefix(name) {
                    let sort = if table == NameTable::Verb { "verb" } else { "kind" };
                    return Err(Refusal::new(words::UNKNOWN_REFERENCE,
                        format!("the pack {owner} names the {sort} {name} (in {by}), which nobody in this build declares")));
                }
                waiting.push(NameUsed { table, name: name.clone(), by: by.clone() });
                Ok(())
            };
            for hook in &decl.hooks {
                if let HookAt::Before(on) | HookAt::After(on) = &hook.at {
                    for pattern in &on.verbs {
                        if let VerbPattern::Exact(verb) = pattern {
                            check(NameTable::Verb, verb, &hook.name)?;
                        }
                    }
                }
            }
            for kind in &decl.hears {
                check(NameTable::Kind, kind, owner)?;
            }
        }
        for decl in &self.taken {
            let owner = &decl.name;
            for bound in &decl.bound_verbs {
                let (verb, binding_kind) = (&bound.verb, &bound.binding_kind);
                if self.room_bindings.contains_key(binding_kind) {
                    continue;
                }
                if *binding_kind == CORE
                    || CORE_PREFIXES.iter().any(|p| binding_kind.is_under(p))
                    || binding_kind.is_under(owner)
                {
                    return Err(Refusal::new(
                        words::UNKNOWN_REFERENCE,
                        format!("the pack {owner} binds {verb} to the room binding kind {binding_kind}, which nobody in this build declares in room_bindings"),
                    ));
                }
                waiting.push(NameUsed {
                    table: NameTable::Kind,
                    name: binding_kind.clone(),
                    by: verb.clone(),
                });
            }
        }
        for decl in &self.taken {
            self.require_references(decl)?;
        }
        // Need G80: a key takes a value at a row only of a kind its OWN pack declares.
        for (owner, key) in self.keys.values() {
            if let Some(kind) = key.row_kinds.iter().find(|kind| !self.kinds.get(kind).is_some_and(|(of, _)| of == owner)) {
                let why = format!("the setting key {} of the pack {owner} takes a value at a row of the kind {kind}, which that pack does not declare", key.name);
                return Err(Refusal::new(words::UNKNOWN_REFERENCE, why));
            }
            // A value at a pack's row is never signed: it is kept on the machine it was set on and leaves with its
            // row. So the key says `sync: install`, at every place it admits; and the core's own keys name no rows,
            // since the rows of the core's notions travel as signed acts.
            if !key.row_kinds.is_empty() && (key.sync != core_decls::setting::Sync::Install || owner == &crate::CORE) {
                let why = format!("the setting key {} of {owner} takes a value at a row: such a key is declared `sync: install` (its values stay on the machine they were set on), and by a pack, for kinds of its own", key.name);
                return Err(Refusal::new(words::KEY_AT_ROW_UNFIT, why));
            }
        }
        Ok(waiting)
    }

    fn require_references(&self, decl: &Declaration) -> Result<(), Refusal> {
        let owner = &decl.name;
        let missing = |sort: &str, name: &Name| Refusal::new(
            words::UNKNOWN_REFERENCE,
            format!("the pack {owner} names the {sort} {name}, which nobody in this build declares"),
        );
        for verb in &decl.verbs {
            if let Some(name) = verb.effects.iter().find(|name| !self.effects.contains_key(*name)) {
                return Err(missing("effect", name));
            }
            if let crate::declaration::Access::Write { undo, .. } = &verb.access
                && let Some(name) = undo.verb()
                && !self.verbs.contains_key(name)
            {
                return Err(missing("verb", name));
            }
        }
        for kind in &decl.kinds {
            // A missing companion kind would survive its subject's erase.
            let mut kinds = kind.erased_with.iter().chain(&kind.goes_with);
            if let Some(name) = kinds.find(|name| !self.kinds.contains_key(*name)) {
                return Err(missing("kind", name));
            }
        }
        for key in decl.jobs.iter().flat_map(|job| job.keys()) {
            if !self.keys.contains_key(&key) {
                return Err(missing("setting key", &key));
            }
        }
        for hook in &decl.hooks {
            if let HookAt::Before(on) | HookAt::After(on) = &hook.at
                && let Some(name) = on.keys.iter().find(|name| !self.keys.contains_key(*name))
            {
                return Err(missing("setting key", name));
            }
        }
        Ok(())
    }

    fn owns_prefix(&self, name: &Name) -> bool {
        *name == CORE
            || CORE_PREFIXES.iter().any(|prefix| name.is_under(prefix))
            || self.pins.iter().any(|pin| name.is_under(&pin.name))
    }

    /// Card T15: every class, effect, power, port and Setting key a declaration names resolves in the table that owns
    /// it. A name under the core's prefixes, the pack's own name or a pack of this build that resolves nowhere stops
    /// the build or the install, naming the nearest declared name; a name under a pack not here waits for it.
    fn resolve_names(&self) -> Result<(Vec<NameUsed>, Vec<NameUsed>), Refusal> {
        let references_that_wait = self.check_references()?;
        let mut waiting = Vec::new();
        let mut core_powers = Vec::new();
        for decl in &self.taken {
            for used in decl.unresolved(self) {
                if decl.name == CORE && used.table == NameTable::Power {
                    core_powers.push(used); // TRIAL[pack-core-powers]
                    continue;
                }
                if !self.owns_prefix(&used.name) {
                    waiting.push(used);
                    continue;
                }
                let nearest = self.nearest(used.table, &used.name).map(|n| format!("; the nearest declared name is {n}")).unwrap_or_default();
                return Err(Refusal::new(
                    words::UNKNOWN_REFERENCE,
                    format!("the pack {} names the {:?} {} (in {}), which nobody in this build declares{nearest}", decl.name, used.table, used.name, used.by),
                ));
            }
            for verb in &decl.verbs {
                for call in verb.ports.iter().chain(&verb.fills) {
                    if let Some((_, port)) = self.ports.get(&call.port) {
                        check_operation(&verb.name, port, &call.operation)?;
                        check_filled_inside(verb, port)?;
                    }
                }
            }
        }
        waiting.extend(references_that_wait);
        Ok((waiting, core_powers))
    }

    /// The declared name of the table that shares the longest start with `name`.
    fn nearest(&self, table: NameTable, name: &Name) -> Option<Name> {
        let names: Vec<&Name> = match table {
            NameTable::Effect => self.effects.keys().collect(),
            NameTable::Power => self.verbs.keys().chain(self.act_powers.keys()).chain(core_decls::grant::powers::CORE).collect(),
            NameTable::Verb => self.verbs.keys().collect(),
            NameTable::Kind => self.kinds.keys().collect(),
            NameTable::Port => self.ports.keys().collect(),
            NameTable::SettingKey => self.keys.keys().collect(),
            NameTable::CheckinClass => core_decls::checkin::classes::ALL.iter().collect(),
        };
        let shared = |n: &Name| n.as_str().chars().zip(name.as_str().chars()).take_while(|(a, b)| a == b).count();
        names.into_iter().max_by_key(|n| (shared(n), std::cmp::Reverse((*n).clone()))).cloned()
    }

    // A role grants a power across every verb that uses it. One guarded verb
    // therefore excludes the power, even for a sibling verb without effects.
    fn role_presets(&self) -> BTreeMap<Name, BTreeSet<Name>> {
        let guarded = |verb: &VerbDecl| {
            verb.effects.iter().any(|e| self.effects.get(e).is_some_and(|(_, effect)| effect.guarded))
        };
        let mut joined: BTreeMap<Name, BTreeSet<Name>> = BTreeMap::new();
        for decl in &self.taken {
            if decl.name == CORE || decl.words.role_presets.is_empty() {
                continue;
            }
            let mut ordinary = BTreeMap::new();
            for verb in &decl.verbs {
                *ordinary.entry(&verb.power).or_insert(true) &= !guarded(verb);
            }
            let joins = |power: &Name| {
                if let Some(allowed) = ordinary.get(power) {
                    return *allowed;
                }
                self.act_powers
                    .get(power)
                    .filter(|(owner, ap)| owner == &decl.name && !ap.is_shut())
                    .and_then(|(_, ap)| self.verbs.get(&ap.verb))
                    .is_some_and(|(owner, verb)| owner == &decl.name && !guarded(&verb.decl))
            };
            for preset in &decl.words.role_presets {
                joined.entry(preset.role.clone()).or_default().extend(preset.powers.iter().filter(|p| joins(p)).cloned());
            }
        }
        joined.retain(|_, powers| !powers.is_empty());
        joined
    }

    fn close(self, supplied: SuppliedRules<'_>) -> Result<Tables, Refusal> {
        let (waiting, core_powers_without_verb) = self.resolve_names()?;
        let role_presets = self.role_presets();
        fn register<T>(list: &'static str, map: BTreeMap<Name, (Name, T)>) -> Register<T> {
            let mut b = RegisterBuilder::new(list);
            for (name, (owner, what)) in map {
                b.declare(&owner, name, what).expect("each name is staged once: the map is keyed by it");
            }
            b.close()
        }
        let keys = KeyTable::build_with(self.keys.into_values(), supplied.iter().cloned())?;
        for (owner, key, value) in self.taken.iter().flat_map(|pack| {
            pack.values.iter().map(move |v| (&pack.name, &v.key, &v.value))
        }) {
            let decl = keys.get(key).ok_or_else(|| {
                Refusal::new(words::UNKNOWN_REFERENCE, format!("the pack {owner} brings a value for {key}, which no declaration has"))
            })?;
            if !core_setting::value_fits(decl, value) {
                let why = if core_decls::setting::ValueType::of(value) != decl.value_type {
                    "of another type"
                } else {
                    "of the right type that does not fit the key's rule (a set holds an entry twice)"
                };
                return Err(Refusal::new(core_setting::words::WRONG_TYPE, format!("the pack {owner} brings a value for {key} {why}")));
            }
        }
        let mut hooks: Vec<HookEntry> = self.hooks.into_values().map(|(_, h)| h).collect();
        hooks.sort_by(|a, b| b.decl.priority.cmp(&a.decl.priority).then(a.tie.cmp(&b.tie)).then(a.decl.name.cmp(&b.decl.name)));
        let mut pins = self.pins;
        pins.sort();
        let mut tables = Tables {
            kinds: register("kind", self.kinds),
            keys,
            jobs: register("job", self.jobs),
            verbs: register("verb", self.verbs),
            act_powers: register("act power", self.act_powers),
            effects: register("effect", self.effects),
            hooks,
            ports: register("port", self.ports),
            words: register("word", self.words),
            purposes: register("purpose", self.purposes),
            requests: BTreeMap::new(),
            pins,
            hears: BTreeMap::new(),
            work: BTreeMap::new(),
            carries: BTreeMap::new(),
            room_bindings: self.room_bindings,
            settlements: BTreeMap::new(),
            fence_policy: self.fence_policy,
            role_presets,
            waiting,
            core_powers_without_verb,
            line_raise_allowed: false,
            keepers: self.keepers,
            texts: crate::files::text::Texts::default(),
            cited: BTreeMap::new(),
            kind_marks: BTreeMap::new(),
            file_kinds: BTreeMap::new(),
        };
        for decl in self.taken {
            tables.index_declaration(decl);
        }
        Ok(tables)
    }

    /// Need G50: the keeper ports `decl` fills (a port a kind of the core's names in `keeper_port`), each refused when
    /// another pack already fills it. The same pack's newer pin keeps its port.
    fn keeper_ports_filled(&self, decl: &Declaration) -> Result<Vec<Name>, Refusal> {
        let keeper_port = |port: &Name| self.kinds.values().any(|(_, kind)| kind.keeper_port.as_ref().is_some_and(|k| &k.port == port));
        let mut keeps = Vec::new();
        for port in decl.ports_filled.iter().filter(|port| keeper_port(port)) {
            if let Some(other) = self.keepers.get(port).filter(|pin| pin.name != decl.name) {
                let why = format!("the pack {} fills the keeper port {port}, which the pack {} fills: one pack writes the kinds it keeps", decl.name, other.name);
                return Err(Refusal::new(words::KEEPER_PORT_FILLED_TWICE, why));
            }
            keeps.push(port.clone());
        }
        Ok(keeps)
    }
}

impl Tables {
    // These indexes are only read after a successful build. Install checks need
    // the names and ownership above, without rebuilding the indexes.
    fn index_declaration(&mut self, decl: &Declaration) {
        let owner = &decl.name;
        if !decl.requests.shapes.is_empty() {
            self.requests.insert(owner.clone(), decl.requests.clone());
        }
        if !decl.hears.is_empty() {
            self.hears.insert(owner.clone(), decl.hears.clone());
        }
        for work in &decl.work {
            self.work.insert(work.name.clone(), (owner.clone(), work.clone()));
        }
        for carry in &decl.carries {
            self.carries.insert(carry.entry.clone(), (owner.clone(), carry.clone()));
        }
        for file in &decl.file_kinds {
            self.file_kinds.insert(file.kind.clone(), (owner.clone(), file.clone()));
        }
        if let Some(settlement) = &decl.settlement {
            self.settlements.insert(owner.clone(), settlement.clone());
        }
        for (name, mark) in &decl.kind_marks {
            if decl.kinds.iter().any(|kind| &kind.name == name) {
                self.kind_marks.entry(name.clone()).or_default().insert(*mark);
            }
        }
    }

    /// Need G50: the pin of the one pack that fills `port`, the keeper of the kinds that name it; `None` when no
    /// pack in force fills it (those kinds stay unwritten).
    pub fn keeper_of(&self, port: &Name) -> Option<&Pin> {
        self.keepers.get(port)
    }

    /// True when the declaring pack marks `kind` with `mark` (`Declaration::kind_marks`).
    pub fn has_kind_mark(&self, kind: &Name, mark: core_pack_api::KindMark) -> bool {
        self.kind_marks.get(kind).is_some_and(|marks| marks.contains(&mark))
    }

    #[cfg(test)]
    pub(crate) fn without(&self, pack: &Name) -> Tables {
        TablesBuilder::from_tables(self, pack)
            .close(&[])
            .expect("tables without one pack close cleanly")
    }
}


fn room_seat_for(decl: &Declaration, verb: &Name) -> Option<crate::room_binding::RoomSeatVerb> {
    if let Some(rb) = decl.room_bindings.iter().find(|rb| &rb.bind_verb == verb) {
        let table = decl
            .kinds
            .iter()
            .find(|k| k.name == rb.kind)
            .expect("validated: room binding kind is declared")
            .table
            .clone();
        return Some(crate::room_binding::RoomSeatVerb::Bind {
            kind: rb.kind.clone(),
            table,
            conversation_purpose: rb.conversation_purpose.clone(),
        });
    }
    decl.bound_verbs
        .iter()
        .find(|bv| &bv.verb == verb)
        .map(|bv| crate::room_binding::RoomSeatVerb::Bound {
            binding_kind: bv.binding_kind.clone(),
            event: bv.event,
        })
}

#[cfg(test)]
mod stranded_tests;
#[cfg(test)]
mod tests;
