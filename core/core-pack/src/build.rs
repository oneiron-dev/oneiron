//! Putting a build together: the Register's rule at the level of packs (DESIGN.md 3.17 and 4.5;
//! step 2, 4.2 and 4.5 "Before any vault: the build").
//!
//! From the core's own declaration and the declarations of the compiled packs, sorted by name, one
//! closed `Register` per sort. A name declared twice is refused, naming both packs. The result is
//! ONE value, [`Tables`], with a part for each notion: the Gate hands each notion its own part
//! (step 2, 4.2: "Nobody below the Gate reads the catalogue").

use crate::declaration::{Declaration, EffectDecl, HookAt, HookDecl, PortDecl, Pin, VerbDecl, VerbPattern};
use crate::validate::{is_reserved, validate};
use crate::{CORE, words};
use core_base::register::{Name, Refusal, Register, RegisterBuilder};
use core_decls::schedule::JobDecl;
use core_decls::secret::RequestTable;
use core_setting::KeyTable;
use core_rows::store::KindDecl;
use std::collections::BTreeMap;

/// A verb in the table of verbs, with what the Gate reads off it as data.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VerbEntry {
    pub decl: VerbDecl,
    /// It names no way to be undone, or says it cannot be: on silence it holds (DESIGN.md 3.7).
    pub holds_on_silence: bool,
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
    /// For the Gate: the verbs, the effects they reach, the hooks in running order, the ports.
    pub verbs: Register<VerbEntry>,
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
    let mut b = TablesBuilder::new(core)?;
    let mut sorted: Vec<&Declaration> = compiled.iter().collect();
    sorted.sort_by(|a, c| a.name.cmp(&c.name));
    for decl in sorted {
        b.add(decl)?;
    }
    b.close()
}

/// The tables at `open`: the build's, then the declarations installed in this vault that are not
/// compiled in, in name order. An installed declaration that does not fit (it fails validation,
/// or a name of it clashes) is left out with its refusal, and the vault still opens (PK-5).
pub fn open_tables(
    core: &Declaration,
    compiled: &[Declaration],
    installed: &[Declaration],
) -> Result<(Tables, Vec<(Pin, Refusal)>), Refusal> {
    let mut b = TablesBuilder::new(core)?;
    let mut sorted: Vec<&Declaration> = compiled.iter().collect();
    sorted.sort_by(|a, c| a.name.cmp(&c.name));
    for decl in sorted {
        b.add(decl)?;
    }
    let mut rest: Vec<&Declaration> = installed.iter().filter(|d| !compiled.iter().any(|c| c.name == d.name)).collect();
    rest.sort_by(|a, c| a.name.cmp(&c.name));
    let mut left_out = Vec::new();
    for decl in rest {
        if let Err(refusal) = b.add(decl) {
            left_out.push((decl.pin(), refusal));
        }
    }
    Ok((b.close()?, left_out))
}

/// Checks a declaration that is about to be installed while the vault runs against the tables in
/// force: it validates, its names clash with none in force, its references resolve, and it brings
/// values for keys that exist and no new key (DESIGN.md 3.8 and 4.5; Setting's own check). For an
/// upgrade, the names of the version in force are left out first: a newer version is not a clash.
pub fn check_install(tables: &Tables, decl: &Declaration) -> Result<(), Refusal> {
    if is_reserved(&decl.name) {
        return Err(reserved(&decl.name));
    }
    validate(decl)?;
    core_setting::check_pack_install(
        &tables.keys,
        &decl.keys,
        &decl.values.iter().map(|v| (v.key.clone(), v.value.clone())).collect::<Vec<_>>(),
    )?;
    let mut b = TablesBuilder::from_tables(tables, &decl.name);
    b.add_without_keys(decl)
}

fn reserved(name: &Name) -> Refusal {
    Refusal::new(words::RESERVED_NAME, format!("{name} is the core's own name or a notion's; no pack may take it"))
}

/// The lists while they are put together. Each [`TablesBuilder::add`] takes a declaration whole or
/// not at all, so a declaration left out leaves nothing behind.
struct TablesBuilder {
    owners: Vec<Name>,
    kinds: BTreeMap<Name, (Name, KindDecl)>,
    keys: BTreeMap<Name, (Name, core_decls::setting::KeyDecl)>,
    jobs: BTreeMap<Name, (Name, JobDecl)>,
    verbs: BTreeMap<Name, (Name, VerbEntry)>,
    effects: BTreeMap<Name, (Name, EffectDecl)>,
    hooks: BTreeMap<Name, (Name, HookEntry)>,
    ports: BTreeMap<Name, (Name, PortDecl)>,
    words: BTreeMap<Name, (Name, ())>,
    purposes: BTreeMap<Name, (Name, ())>,
    requests: BTreeMap<Name, RequestTable>,
    pins: Vec<Pin>,
    /// References kept until the end, when every declaration is in: (pack, sort, name).
    references: Vec<(Name, &'static str, Name)>,
    /// Values for keys, checked against the table of keys at the end.
    values: Vec<(Name, Name, core_decls::setting::Value)>,
}

fn twice(sort: &str, name: &Name, first: &Name, second: &Name) -> Refusal {
    Refusal::new(words::DECLARED_TWICE, format!("the {sort} {name} is declared twice: by {first} and by {second}"))
}

fn stage<T>(map: &BTreeMap<Name, (Name, T)>, sort: &str, owner: &Name, items: Vec<(Name, T)>, into: &mut Vec<(Name, T)>) -> Result<(), Refusal> {
    for (name, what) in items {
        if let Some((first, _)) = map.get(&name) {
            return Err(twice(sort, &name, first, owner));
        }
        into.push((name, what));
    }
    Ok(())
}

impl TablesBuilder {
    fn new(core: &Declaration) -> Result<TablesBuilder, Refusal> {
        if core.name != CORE {
            return Err(Refusal::new(words::RESERVED_NAME, format!("the core's own declaration is named {CORE}, not {}", core.name)));
        }
        let mut b = TablesBuilder {
            owners: Vec::new(),
            kinds: BTreeMap::new(),
            keys: BTreeMap::new(),
            jobs: BTreeMap::new(),
            verbs: BTreeMap::new(),
            effects: BTreeMap::new(),
            hooks: BTreeMap::new(),
            ports: BTreeMap::new(),
            words: BTreeMap::new(),
            purposes: BTreeMap::new(),
            requests: BTreeMap::new(),
            pins: Vec::new(),
            references: Vec::new(),
            values: Vec::new(),
        };
        b.add(core)?;
        Ok(b)
    }

    /// The tables in force, without the names of `without` (the pack being installed or upgraded).
    /// Its keys stay: keys arrive only with a build.
    fn from_tables(t: &Tables, without: &Name) -> TablesBuilder {
        fn keep<T: Clone>(r: &Register<T>, without: &Name) -> BTreeMap<Name, (Name, T)> {
            r.iter().filter(|d| &d.owner != without).map(|d| (d.name.clone(), (d.owner.clone(), d.what.clone()))).collect()
        }
        TablesBuilder {
            owners: t.pins.iter().map(|p| p.name.clone()).filter(|n| n != without).collect(),
            kinds: keep(&t.kinds, without),
            keys: t.keys.iter().map(|k| (k.name.clone(), (t.keys.owner_of(&k.name).cloned().unwrap_or(CORE), k.clone()))).collect(),
            jobs: keep(&t.jobs, without),
            verbs: keep(&t.verbs, without),
            effects: keep(&t.effects, without),
            hooks: t.hooks.iter().filter(|h| &h.owner != without).map(|h| (h.decl.name.clone(), (h.owner.clone(), h.clone()))).collect(),
            ports: keep(&t.ports, without),
            words: keep(&t.words, without),
            purposes: keep(&t.purposes, without),
            requests: t.requests.iter().filter(|(n, _)| *n != without).map(|(n, r)| (n.clone(), r.clone())).collect(),
            pins: t.pins.iter().filter(|p| &p.name != without).cloned().collect(),
            references: Vec::new(),
            values: Vec::new(),
        }
    }

    /// Adds one declaration whole, or refuses it and changes nothing.
    fn add(&mut self, decl: &Declaration) -> Result<(), Refusal> {
        self.add_inner(decl, true)
    }

    /// As `add`, for an install while the vault runs: its keys are already in the build, so they
    /// are not declared again (Setting's `check_pack_install` checked them).
    fn add_without_keys(&mut self, decl: &Declaration) -> Result<(), Refusal> {
        self.add_inner(decl, false)?;
        self.check_references()
    }

    fn add_inner(&mut self, decl: &Declaration, with_keys: bool) -> Result<(), Refusal> {
        let owner = &decl.name;
        if decl.name != CORE {
            if is_reserved(owner) {
                return Err(reserved(owner));
            }
            // One pack's names may not sit under another's: `a` would own the names of `a.b`.
            if let Some(other) = self.owners.iter().find(|o| **o != CORE && (owner.is_under(o) || o.is_under(owner))) {
                return Err(Refusal::new(
                    words::DECLARED_TWICE,
                    format!("the pack {owner} and the pack {other} share a name: one sits under the other"),
                ));
            }
        }
        validate(decl)?;
        let tie = decl.content_hash();

        let mut kinds = Vec::new();
        stage(&self.kinds, "kind", owner, decl.kinds.iter().map(|k| (k.name.clone(), k.clone())).collect(), &mut kinds)?;
        let mut keys = Vec::new();
        if with_keys {
            stage(&self.keys, "setting key", owner, decl.keys.iter().map(|k| (k.name.clone(), k.clone())).collect(), &mut keys)?;
        }
        let mut jobs = Vec::new();
        stage(&self.jobs, "job", owner, decl.jobs.iter().map(|j| (j.name.clone(), j.clone())).collect(), &mut jobs)?;
        let mut verbs = Vec::new();
        stage(
            &self.verbs,
            "verb",
            owner,
            decl.verbs.iter().map(|v| (v.name.clone(), VerbEntry { holds_on_silence: v.holds_on_silence(), decl: v.clone() })).collect(),
            &mut verbs,
        )?;
        let mut effects = Vec::new();
        stage(&self.effects, "effect", owner, decl.effects.iter().map(|e| (e.name.clone(), e.clone())).collect(), &mut effects)?;
        let mut hooks = Vec::new();
        stage(
            &self.hooks,
            "hook",
            owner,
            decl.hooks.iter().map(|h| (h.name.clone(), HookEntry { owner: owner.clone(), decl: h.clone(), tie })).collect(),
            &mut hooks,
        )?;
        let mut ports = Vec::new();
        stage(&self.ports, "port", owner, decl.ports_offered.iter().map(|p| (p.name.clone(), p.clone())).collect(), &mut ports)?;
        let mut ws = Vec::new();
        stage(
            &self.words,
            "word",
            owner,
            decl.words.receipt_words.iter().chain(&decl.words.error_words).map(|w| (w.clone(), ())).collect(),
            &mut ws,
        )?;
        let mut purposes = Vec::new();
        stage(&self.purposes, "purpose", owner, decl.words.purposes.iter().map(|p| (p.clone(), ())).collect(), &mut purposes)?;

        // Everything fits: take it.
        fn put<T>(map: &mut BTreeMap<Name, (Name, T)>, owner: &Name, items: Vec<(Name, T)>) {
            for (n, t) in items {
                map.insert(n, (owner.clone(), t));
            }
        }
        put(&mut self.kinds, owner, kinds);
        put(&mut self.keys, owner, keys);
        put(&mut self.jobs, owner, jobs);
        put(&mut self.verbs, owner, verbs);
        put(&mut self.effects, owner, effects);
        put(&mut self.hooks, owner, hooks);
        put(&mut self.ports, owner, ports);
        put(&mut self.words, owner, ws);
        put(&mut self.purposes, owner, purposes);
        if !decl.requests.shapes.is_empty() {
            self.requests.insert(owner.clone(), decl.requests.clone());
        }
        self.owners.push(owner.clone());
        self.pins.push(decl.pin());

        for v in &decl.verbs {
            for e in &v.effects {
                self.references.push((owner.clone(), "effect", e.clone()));
            }
            if let crate::declaration::Access::Write { undo, .. } = &v.access {
                if let Some(u) = undo.verb() {
                    self.references.push((owner.clone(), "verb", u.clone()));
                }
            }
        }
        for k in &decl.kinds {
            for e in &k.erased_with {
                self.references.push((owner.clone(), "kind", e.clone()));
            }
        }
        for j in &decl.jobs {
            for key in j.keys() {
                self.references.push((owner.clone(), "setting key", key));
            }
        }
        for h in &decl.hooks {
            if let HookAt::Before(s) | HookAt::After(s) = &h.at {
                for p in &s.verbs {
                    if let VerbPattern::Exact(v) = p {
                        self.references.push((owner.clone(), "verb", v.clone()));
                    }
                }
                for key in &s.keys {
                    self.references.push((owner.clone(), "setting key", key.clone()));
                }
            }
        }
        for k in &decl.hears {
            self.references.push((owner.clone(), "kind", k.clone()));
        }
        for p in &decl.ports_filled {
            self.references.push((owner.clone(), "port", p.clone()));
        }
        for v in &decl.values {
            self.values.push((owner.clone(), v.key.clone(), v.value.clone()));
        }
        Ok(())
    }

    /// Every name a declaration refers to is declared by someone in the build.
    fn check_references(&self) -> Result<(), Refusal> {
        for (owner, sort, name) in &self.references {
            let found = match *sort {
                "effect" => self.effects.contains_key(name),
                "verb" => self.verbs.contains_key(name),
                "kind" => self.kinds.contains_key(name),
                "setting key" => self.keys.contains_key(name),
                "port" => self.ports.contains_key(name),
                _ => false,
            };
            if !found {
                return Err(Refusal::new(
                    words::UNKNOWN_REFERENCE,
                    format!("the pack {owner} names the {sort} {name}, which nobody in this build declares"),
                ));
            }
        }
        Ok(())
    }

    fn close(self) -> Result<Tables, Refusal> {
        self.check_references()?;
        fn register<T>(list: &'static str, map: BTreeMap<Name, (Name, T)>) -> Register<T> {
            let mut b = RegisterBuilder::new(list);
            for (name, (owner, what)) in map {
                b.declare(&owner, name, what).expect("each name is staged once: the map is keyed by it");
            }
            b.close()
        }
        let keys = KeyTable::build(self.keys.values().map(|(o, k)| (o.clone(), k.clone())))?;
        for (owner, key, value) in &self.values {
            let decl = keys.get(key).ok_or_else(|| {
                Refusal::new(words::UNKNOWN_REFERENCE, format!("the pack {owner} brings a value for {key}, which no declaration has"))
            })?;
            if !core_setting::value_fits(decl, value) {
                return Err(Refusal::new(core_setting::words::WRONG_TYPE, format!("the pack {owner} brings a value for {key} of another type")));
            }
        }
        let mut hooks: Vec<HookEntry> = self.hooks.into_values().map(|(_, h)| h).collect();
        hooks.sort_by(|a, b| b.decl.priority.cmp(&a.decl.priority).then(a.tie.cmp(&b.tie)).then(a.decl.name.cmp(&b.decl.name)));
        let mut pins = self.pins;
        pins.sort();
        Ok(Tables {
            kinds: register("kind", self.kinds),
            keys,
            jobs: register("job", self.jobs),
            verbs: register("verb", self.verbs),
            effects: register("effect", self.effects),
            hooks,
            ports: register("port", self.ports),
            words: register("word", self.words),
            purposes: register("purpose", self.purposes),
            requests: self.requests,
            pins,
        })
    }
}
