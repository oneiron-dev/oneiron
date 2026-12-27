//! The catalogue: the declarations installed in a vault, as rows that every machine holds, each
//! pinned by version and content hash (DESIGN.md 3.17 and 4.5). It is not a Register: it grows
//! while the engine runs. Step 3's table 1.16 is [`PACK_LIFE`]; its moves answer with a `Batch`.

use crate::declaration::{ContentHash, Declaration, OutcomeKind, Pin, Reach, Version, loss_rank};
use crate::validate::{is_reserved, validate};
use crate::words;
use core_base::fingerprint::Id;
use core_base::register::{Life, Name, Refusal, Row as LifeRow};
use core_decls::grant::Holder;
use core_pack_api::AgentBrought;
use core_rows::scope::Place;
use core_decls::secret::RequestShape;
use core_decls::setting::Loss;
use core_rows::store::{Batch, Draft, Expected, KindDecl, Row, RowKey, Stamp, View, Want};
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};

/// The table of the catalogue: one row per pack, keyed by its name.
pub const TABLE_CATALOGUE: Name = Name::new("pack.catalogue");
pub const KIND_CATALOGUE: Name = Name::new("pack.catalogue");
/// Work owed after a change of what is in force: the Gate builds the table of verbs again
/// (step 3, 1.16: "an install commits a marker to build it again"). The marker's key is the pack's name.
pub const WORK_REBUILD_VERB_TABLE: Name = Name::new("pack.rebuild_verb_table");
/// Work owed when code is installed (card T13): the core runs the pack's own sentences in a real vault where the body
/// is, at a tick, and records the verdict for the candidate's hash (`record_verdict`). The marker's key is the pack's
/// name; the hash is read from its catalogue row when the work is done, so a later candidate is the one tested.
pub const WORK_TEST_RUN: Name = Name::new("pack.test_run");
/// CF-13's own memory: one row per pack name and version, holding the first hash that stood under them (came into
/// force, or the row moved on from it), written in the commit that makes it stand. No removal, forget, replace,
/// upgrade or reinstall deletes or changes it: it outlives the catalogue row. Every door that brings a hash in reads it.
pub const TABLE_VERSION_HASH: Name = Name::new("pack.version_hash");
pub const KIND_VERSION_HASH: Name = Name::new("pack.version_hash");
/// Records which compiled packs landed automatically at open on this machine, from which version to which.
pub const TABLE_AUTO_LANDED: Name = Name::new("pack.auto_landed");
pub const KIND_AUTO_LANDED: Name = Name::new("pack.auto_landed");
/// The kind of the owner's signed act that installs or upgrades a pack and names its hash (PK-7).
pub const ACT_INSTALL: Name = Name::new("pack.install");
/// Signed act kind that permanently spends a `pack.accept_non_widening_upgrades` once-yes when
/// an approved batch execution lands zero packs (preventing replay/collision on every machine).
pub const ACT_BATCH_ONCE_CLOSE: Name = Name::new("pack.batch_once_close");

/// The states of step 3's table 1.16. `Absent` is "no row".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PackState {
    Absent,
    Candidate,
    /// "candidate, refused": its test failed; it stays and does not run.
    RefusedCandidate,
    Active,
    Off,
    Removed,
}

/// The moves of step 3's table 1.16, in its own words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PackMove {
    Install,
    TestPasses,
    /// "a holder lifts the hold".
    LiftHold,
    TestFails,
    Remove,
    /// "replace by another hash".
    Replace,
    Upgrade,
    SwitchOff,
    SwitchOn,
    /// The verdict on an upgrade candidate beside the active pin.
    UpgradeTested,
    /// "the pin moves only when the new one is accepted".
    AcceptUpgrade,
    DropUpgrade,
    /// The removed declaration goes, once no rows of its kinds remain (PK-1).
    Forget,
}

use PackMove as M;
use PackState as S;

/// Step 3's table 1.16, one row per row of the table, in its order; then the rows it needs and
/// does not have.
pub static PACK_LIFE: Life<PackState, PackMove> = Life {
    of: "Pack, step 3 1.16",
    rows: &[
        LifeRow { from: S::Absent, by: M::Install, to: S::Active, keeps: &["PK-3", "PK-7"] },
        LifeRow { from: S::Absent, by: M::Install, to: S::Candidate, keeps: &["PK-2", "PK-3", "PK-7"] },
        LifeRow { from: S::Candidate, by: M::TestPasses, to: S::Active, keeps: &["PK-2"] },
        LifeRow { from: S::Candidate, by: M::LiftHold, to: S::Active, keeps: &["PK-2"] },
        LifeRow { from: S::Candidate, by: M::TestFails, to: S::RefusedCandidate, keeps: &["PK-2"] },
        LifeRow { from: S::Candidate, by: M::Remove, to: S::Absent, keeps: &[] },
        LifeRow { from: S::RefusedCandidate, by: M::Remove, to: S::Absent, keeps: &[] },
        LifeRow { from: S::Candidate, by: M::Replace, to: S::Candidate, keeps: &["PK-2"] },
        LifeRow { from: S::RefusedCandidate, by: M::Replace, to: S::Candidate, keeps: &["PK-2"] },
        LifeRow { from: S::Active, by: M::Upgrade, to: S::Active, keeps: &["PK-2", "PK-6"] },
        LifeRow { from: S::Active, by: M::SwitchOff, to: S::Off, keeps: &["PK-1", "PK-4"] },
        LifeRow { from: S::Off, by: M::SwitchOn, to: S::Active, keeps: &["PK-4"] },
        LifeRow { from: S::Active, by: M::Remove, to: S::Removed, keeps: &["PK-1"] },
        LifeRow { from: S::Off, by: M::Remove, to: S::Removed, keeps: &["PK-1"] },
        // TRIAL[pack-7]: the table has no rows for the candidate beside the active pin: its verdict, its acceptance, its drop.
        LifeRow { from: S::Active, by: M::UpgradeTested, to: S::Active, keeps: &["PK-2"] },
        LifeRow { from: S::Active, by: M::AcceptUpgrade, to: S::Active, keeps: &["PK-2", "PK-6"] },
        LifeRow { from: S::Active, by: M::DropUpgrade, to: S::Active, keeps: &[] },
        // TRIAL[pack-8]: the table has no way out of "removed": installing again, and forgetting once no row of its kinds remains.
        LifeRow { from: S::Removed, by: M::Install, to: S::Active, keeps: &["PK-1", "PK-3", "PK-7"] },
        LifeRow { from: S::Removed, by: M::Install, to: S::Candidate, keeps: &["PK-1", "PK-2", "PK-3", "PK-7"] },
        LifeRow { from: S::Removed, by: M::Forget, to: S::Absent, keeps: &["PK-1"] },
        // Code in force with the hold off (Pack's Setting `pack.hold_code_until_its_tests_pass`): its test run's verdict
        // is recorded on the active row, and a failed one switches nothing off.
        LifeRow { from: S::Active, by: M::TestPasses, to: S::Active, keeps: &["PK-2"] },
        LifeRow { from: S::Active, by: M::TestFails, to: S::Active, keeps: &["PK-2"] },
        // A candidate whose row holds the bytes rows still in the vault are read by (a reinstall carries them, a replace
        // keeps them) is removed into "removed", not out of the catalogue (PK-1).
        LifeRow { from: S::Candidate, by: M::Remove, to: S::Removed, keeps: &["PK-1"] },
        LifeRow { from: S::RefusedCandidate, by: M::Remove, to: S::Removed, keeps: &["PK-1"] },
    ],
};

/// A test's verdict, tied to the one content hash it judged (PK-2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Verdict {
    pub hash: ContentHash,
    pub passed: bool,
}

/// A pin as it was chosen: the pin, and every pin it was chosen after (its ancestors), so that two
/// machines' choices can be compared when they meet (step 3, 1.16 "Where order matters"; C76).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PinChoice {
    pub pin: Pin,
    pub saw: BTreeSet<Pin>,
}

impl PinChoice {
    pub fn first(pin: Pin) -> PinChoice {
        PinChoice { pin, saw: BTreeSet::new() }
    }
    /// The choice of `pin` after this one.
    pub fn then(&self, pin: Pin) -> PinChoice {
        let mut saw = self.saw.clone();
        saw.insert(self.pin.clone());
        PinChoice { pin, saw }
    }
}

/// An upgrade: the new version as a candidate beside the active pin (step 3, 1.16, row "upgrade").
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpgradeCandidate {
    pub pin: Pin,
    pub verdict: Option<Verdict>,
    /// What the new version wants that the active one did not: when not empty, the upgrade asks (PK-6).
    pub widening: Widening,
}

/// The give an install act carries for one content hash (card T13, "The Grant and the jobs"): who installed that hash
/// (the act's proved actor) and the powers its declaration asks for the pack itself. It gives nothing by standing in
/// the row: the commit that makes the hash active gives what the installer may give then, and asks for the rest.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CarriedGive {
    pub installer: Holder,
    pub powers: BTreeSet<Name>,
    /// The act was made by the installer's own hand, not by a pack's body nested in their act: only such an act names
    /// the agents its declaration brings (the pack tap). Written always, as `reach` is (the row is read by position).
    #[serde(default)]
    pub by_own_hand: bool,
}

/// One row of the catalogue.
// CHOICE[C64]: names and purposes are declared by packs and checked when a build is put together; the live list of installed packs is Pack's.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(remote = "Self")]
pub struct CatalogueRow {
    pub choice: PinChoice,
    /// The first concurrent choice, if any. A split always has `apart`, even when more
    /// choices stand apart in `extra_apart` (C76).
    pub apart: Option<PinChoice>,
    /// The canonical bytes of every declaration this row has pinned, by hash. A pin's hash is the
    /// hash of its bytes. They stay for as long as rows of their kinds may remain (PK-1).
    pub held: BTreeMap<ContentHash, Vec<u8>>,
    pub state: PackState,
    pub verdict: Option<Verdict>,
    pub upgrade: Option<UpgradeCandidate>,
    /// The give each install act carried, by the hash it installed ([`carry_give`]): of the pin chosen and of the
    /// upgrade beside it, no other. Written always, as [`Widening::reach`] is: the row is read by
    /// position, also inside a verb's answer, where a skipped field cannot be ([`read_body`]).
    #[serde(default)]
    pub gives: BTreeMap<ContentHash, CarriedGive>,
    /// The Grants that came with an install, each with the hash it came with ([`grant_came_with`]). Kept for as long
    /// as the row is, also after that hash left it, so such a Grant never counts for another hash ([`grant_counts`]).
    #[serde(default)]
    pub came_with: BTreeMap<Id, ContentHash>,
    /// The hashes that have been in force on this row, each once, the one that came into force last at the end: the
    /// declarations the pack's rows were written under, recorded by every write of the row ([`was_in_force`]). A
    /// candidate that never came into force is never in it. Written always, as `gives` is (the row is read by position).
    ///
    /// [`was_in_force`]: CatalogueRow::was_in_force
    #[serde(default)]
    pub in_force: Vec<ContentHash>,
    /// Need G50, the ONE moment of each port this pack fills: when, in its present stay in force, it first held a
    /// version in force that fills that port ([`fills_since`]). The write that brings such a version into force
    /// records it as [`FillsSince::ThisWrite`] (that write's own stamp) and the next write of the row turns it into
    /// that stamp, so it never moves again; a removal ends the stay and drops it, and a later install begins a new
    /// one. It travels in this row, the unit that asks the tables to be rebuilt, never apart from it. Written always,
    /// as `gives` is (the row is read by position); a row written before it holds none (no pack filled the keeper
    /// port before it).
    #[serde(default)]
    pub fills_since: BTreeMap<Name, FillsSince>,
    /// Further maximal choices, in the same descending (version, hash) order as `choice`
    /// and `apart`. Written last in the extended positional form.
    #[serde(default)]
    pub extra_apart: Vec<PinChoice>,
}

// Postcard reads by position, even inside a verb answer. Its Option tags for `apart`
// are exactly the first two variant tags below. Keep both layouts byte-for-byte; only
// the third tag promises a trailing vector. A cut there is not a complete old row.
#[derive(Serialize, Deserialize)]
enum CatalogueTail<Choice, Fields, Extra> {
    Single(Fields),
    Pair(Choice, Fields),
    Many(Choice, Fields, Extra),
}

impl Serialize for CatalogueRow {
    fn serialize<S: serde::Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        if to.is_human_readable() {
            return Self::serialize(self, to);
        }
        let fields = (
            &self.held,
            self.state,
            self.verdict,
            &self.upgrade,
            &self.gives,
            &self.came_with,
            &self.in_force,
            &self.fills_since,
        );
        let tail = match (&self.apart, self.extra_apart.is_empty()) {
            (None, true) => CatalogueTail::Single(fields),
            (Some(other), true) => CatalogueTail::Pair(other, fields),
            (Some(other), false) => CatalogueTail::Many(other, fields, &self.extra_apart),
            (None, false) => return Err(serde::ser::Error::custom("extra choices without apart")),
        };
        (&self.choice, tail).serialize(to)
    }
}

impl<'de> Deserialize<'de> for CatalogueRow {
    fn deserialize<D: serde::Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        if from.is_human_readable() {
            return Self::deserialize(from);
        }
        let (choice, tail) = Deserialize::deserialize(from)?;
        let (apart, fields, extra_apart) = match tail {
            CatalogueTail::Single(fields) => (None, fields, Vec::new()),
            CatalogueTail::Pair(other, fields) => (Some(other), fields, Vec::new()),
            CatalogueTail::Many(other, fields, extra) => (Some(other), fields, extra),
        };
        let (held, state, verdict, upgrade, gives, came_with, in_force, fills_since) = fields;
        Ok(Self {
            choice,
            apart,
            held,
            state,
            verdict,
            upgrade,
            gives,
            came_with,
            in_force,
            fills_since,
            extra_apart,
        })
    }
}

/// When a pack began to fill a port in its present stay in force ([`CatalogueRow::fills_since`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FillsSince {
    /// The stamp of the write of the row that holds this value: the write that began it.
    ThisWrite,
    /// The stamp of that write, as the next write of the row read it.
    At { when: core_rows::scope::Moment, machine: Id },
}

/// The one moment the pack of `body`, its catalogue row `row` as it stands, began to fill `port` in its present stay
/// in force (`(moment, machine)`, the stamp of the write that began it): the same on every machine that holds the
/// row. `None`: it holds no such moment (it does not fill the port in force, or the row was written before the
/// moment was). Need G50: the keeper port goes to the filler with the earliest.
pub fn fills_since(row: &Row, body: &CatalogueRow, port: &Name) -> Option<(core_rows::scope::Moment, Id)> {
    match body.fills_since.get(port)? {
        FillsSince::ThisWrite => Some((row.stamp.when, row.stamp.machine)),
        FillsSince::At { when, machine } => Some((*when, *machine)),
    }
}

/// When the pack of `row` first came into force, `(moment, machine)`: the earliest stamp of CF-13's rows
/// ([`TABLE_VERSION_HASH`]) of the versions that were in force on it. Such a row is written once, in the commit that
/// makes its version stand, so no upgrade, switch or removal moves the answer, and it is the same on every machine
/// that holds the rows. `None`, which stands before every moment: a version of it was in force before the vault kept
/// such rows, or none ever was ([`CatalogueRow::was_in_force`] tells the two apart).
pub fn first_in_force(view: &dyn View, row: &CatalogueRow) -> Option<(core_rows::scope::Moment, Id)> {
    let since = |hash| {
        let version = row.declaration(&hash).ok()?.version;
        let kept = view.get(&version_hash_key(row.name(), version))?;
        Some((kept.stamp.when, kept.stamp.machine))
    };
    row.was_in_force().into_iter().map(since).min().flatten()
}

impl CatalogueRow {
    pub fn name(&self) -> &Name {
        &self.choice.pin.name
    }
    fn is_split(&self) -> bool {
        self.apart.is_some() || !self.extra_apart.is_empty()
    }
    fn choices(&self) -> impl Iterator<Item = &PinChoice> + Clone {
        std::iter::once(&self.choice)
            .chain(&self.apart)
            .chain(&self.extra_apart)
    }
    /// Drops any branch in `apart` / `extra_apart` dominated by `self.choice` (same pin or
    /// already seen), absorbing its `saw` history into `self.choice`, and keeps any remaining
    /// undominated branches in canonical descending `(version, hash)` order.
    fn prune_dominated_apart(&mut self) {
        if !self.is_split() {
            return;
        }
        let mut remaining: Vec<PinChoice> = self
            .apart
            .take()
            .into_iter()
            .chain(std::mem::take(&mut self.extra_apart))
            .collect();
        loop {
            let (dominated, kept): (Vec<_>, Vec<_>) = remaining
                .into_iter()
                .partition(|other| dominates(&self.choice, other));
            remaining = kept;
            if dominated.is_empty() {
                break;
            }
            for other in dominated {
                self.choice.saw.extend(other.saw);
            }
            self.choice.saw.remove(&self.choice.pin);
        }
        remaining.sort_by(|a, b| (b.pin.version, b.pin.hash).cmp(&(a.pin.version, a.pin.hash)));
        let mut iter = remaining.into_iter();
        self.apart = iter.next();
        self.extra_apart = iter.collect();
    }
    /// While split, a choice that dominates every other choice stands in force; otherwise only
    /// the latest pin seen by every maximal branch stays in force (C76).
    pub fn pin_in_force(&self) -> Option<Pin> {
        if !self.is_split() {
            return Some(self.choice.pin.clone());
        }
        if let Some(winner) = self
            .choices()
            .find(|candidate| self.choices().all(|other| dominates(candidate, other)))
        {
            return Some(winner.pin.clone());
        }
        let maximal = self.choices().filter(|candidate| {
            !self.choices().any(|other| {
                other.pin != candidate.pin
                    && other.saw.contains(&candidate.pin)
                    && !candidate.saw.contains(&other.pin)
            })
        });
        let mut iter = maximal.clone();
        match (iter.next(), iter.next()) {
            (None, _) => common_pin_of(self.choices()),
            (Some(sole), None) => Some(sole.pin.clone()),
            (Some(first), Some(second))
                if second.pin == first.pin && iter.all(|other| other.pin == first.pin) =>
            {
                Some(first.pin.clone())
            }
            (Some(_), Some(_)) => common_pin_of(maximal),
        }
    }
    /// The hashes that were in force on this row, the last first ([`CatalogueRow::in_force`]); while the row is active
    /// or switched off, the pin in force leads. A pin that never came into force is never among them (PK-1).
    pub fn was_in_force(&self) -> Vec<ContentHash> {
        let now = self.pin_in_force().filter(|_| matches!(self.state, S::Active | S::Off)).map(|p| p.hash);
        let mut was: Vec<ContentHash> = now.into_iter().collect();
        was.extend(self.in_force.iter().rev().filter(|h| Some(**h) != now));
        was
    }
    /// Drops the bytes of a declaration this row holds and, with them, the hash from the record of the pins in force:
    /// a hash whose bytes are gone reads nothing, so no rule ever asks to read by it (PK-1).
    pub(crate) fn drop_declaration(&mut self, hash: &ContentHash) {
        self.held.remove(hash);
        self.in_force.retain(|h| h != hash);
    }
    /// The declaration of a pin this row holds.
    pub fn declaration(&self, hash: &ContentHash) -> Result<Declaration, Refusal> {
        let bytes = self.held.get(hash).ok_or_else(|| {
            Refusal::new(words::DECLARATION_UNREADABLE, format!("the catalogue row of {} holds no declaration of that hash", self.name()))
        })?;
        // FP4: the hash a row files the bytes under is used only once it is verified for those bytes.
        Declaration::decode_pinned(bytes, hash)
    }
}

// ---------------------------------------------------------------------------------------------
// Where order matters: two installs of different versions before two machines meet (C76)
// ---------------------------------------------------------------------------------------------

/// How two machines' choices of a pack's pin compare when they meet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PinsMeet {
    /// Both chose the same pin; what each saw is joined.
    Same(PinChoice),
    /// Ours was chosen after theirs: ours stands.
    Ours(PinChoice),
    /// Theirs was chosen after ours: theirs stands.
    Theirs(PinChoice),
    /// Neither saw the other. The pin both saw stays in force until an act that saw both picks
    /// one; neither new version runs meanwhile. `None`: they saw no pin in common.
    Apart { in_force: Option<Pin> },
}

// CHOICE[C76]: two machines' different installs keep the version both saw until a choice that sees both picks one.
/// The rule of step 3, 1.16 "Where order matters", as a pure function. It gives the same answer
/// whichever machine runs it and in whichever order the two are handed in.
pub fn meet(ours: &PinChoice, theirs: &PinChoice) -> PinsMeet {
    if ours.pin == theirs.pin {
        let saw = ours.saw.union(&theirs.saw).cloned().collect();
        return PinsMeet::Same(PinChoice { pin: ours.pin.clone(), saw });
    }
    if ours.saw.contains(&theirs.pin) {
        return PinsMeet::Ours(ours.clone());
    }
    if theirs.saw.contains(&ours.pin) {
        return PinsMeet::Theirs(theirs.clone());
    }
    PinsMeet::Apart {
        in_force: common_pin_of([ours, theirs].into_iter()),
    }
}

fn dominates(a: &PinChoice, b: &PinChoice) -> bool {
    a.pin == b.pin || a.saw.contains(&b.pin)
}

/// Of the pins every branch saw, the latest by version, then by hash, on every machine.
fn common_pin_of<'a>(mut choices: impl Iterator<Item = &'a PinChoice> + Clone) -> Option<Pin> {
    let first = choices.next()?;
    first
        .saw
        .iter()
        .filter(|pin| choices.clone().all(|c| c.saw.contains(*pin)))
        .max_by_key(|pin| (pin.version, pin.hash))
        .cloned()
}

/// The choice an act that saw both makes: `chosen` is one of the two pins, and the result has seen
/// the other, so it stands against either when they meet again.
pub fn pick(chosen: &Pin, a: &PinChoice, b: &PinChoice) -> Result<PinChoice, Refusal> {
    if chosen != &a.pin && chosen != &b.pin {
        return Err(Refusal::new(words::NOT_PROVED, "a pick chooses one of the two pins that stand apart"));
    }
    let mut saw: BTreeSet<Pin> = a.saw.union(&b.saw).cloned().collect();
    saw.insert(a.pin.clone());
    saw.insert(b.pin.clone());
    saw.remove(chosen);
    Ok(PinChoice { pin: chosen.clone(), saw })
}

// ---------------------------------------------------------------------------------------------
// Whether a pack is active on THIS machine (PK-4)
// ---------------------------------------------------------------------------------------------

/// A body this machine has: for compiled bodies the build makes the list from its packs'
/// directories; the host lists its sandboxed and organ bodies (DESIGN.md 4.5).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BodyHere {
    pub name: Name,
    pub version: Version,
    pub hash: ContentHash,
}

/// What a catalogue row means on this machine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Here {
    /// Installed, switched on, and the body here matches the pin in force (or it has no body):
    /// its verbs and jobs run here.
    Active,
    /// Installed and on, and no body here matches the pin: its rows are carried and its verbs are
    /// passed on to a machine that has both (DESIGN.md 4.3 item 12), or reported as not available.
    PassedOn,
    /// Two machines' choices stand apart and they saw no pin in common: nothing of it runs.
    NoPinInForce,
    Candidate,
    Off,
    Removed,
}

impl Here {
    /// PK-4: verbs and jobs run here only when active here. Its rows are carried in every state (PK-1).
    pub fn runs_here(self) -> bool {
        self == Here::Active
    }
}

/// Whether the pack of this row is active on this machine (PK-4), from the row and the bodies this
/// machine has. A pack with no body needs none.
pub fn here(row: &CatalogueRow, bodies: &[BodyHere]) -> Here {
    match row.state {
        PackState::Absent | PackState::Removed => return Here::Removed,
        PackState::Off => return Here::Off,
        PackState::Candidate | PackState::RefusedCandidate => return Here::Candidate,
        PackState::Active => {}
    }
    let Some(pin) = row.pin_in_force() else { return Here::NoPinInForce };
    let needs_body = row.declaration(&pin.hash).map(|d| d.body.carries_code()).unwrap_or(true);
    if !needs_body {
        return Here::Active;
    }
    if bodies.iter().any(|b| b.name == pin.name && b.version == pin.version && b.hash == pin.hash) {
        Here::Active
    } else {
        Here::PassedOn
    }
}

// ---------------------------------------------------------------------------------------------
// The upgrade's comparison (PK-6)
// ---------------------------------------------------------------------------------------------

/// What a new version wants that the old did not. The same or narrower lands by policy, a wider
/// one asks again (ARCH-0053 `#r4b-hubs-h`, "Updates"); here for each thing a declaration can widen.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Widening {
    /// New powers in the Grant it asks for itself.
    pub powers: BTreeSet<Name>,
    /// New setting classes in the pack-trust Grant it asks for.
    pub setting_classes: BTreeSet<Name>,
    /// (verb, effect) pairs no verb of the old version reached.
    pub effects: BTreeSet<(Name, Name)>,
    /// (verb, loss) pairs: a loss a verb can reach that it could not before.
    pub losses: Vec<(Name, Loss)>,
    /// (role, power) pairs new in its role presets.
    pub presets: BTreeSet<(Name, Name)>,
    /// Outside requests made with a secret that the old version did not list.
    pub requests: Vec<RequestShape>,
    /// (hook, outcome) pairs new among its hooks.
    pub hooks: BTreeSet<(Name, OutcomeKind)>,
    /// Ports of others it newly fills.
    pub ports_filled: BTreeSet<Name>,
    /// Risky Settings it newly asks the Owner to relax (`Declaration.risky_asked`, by key).
    pub risky_asked: BTreeSet<Name>,
    /// (verb, port, operation) triples: a port operation a verb may call that it could not before (card T12).
    pub port_calls: BTreeSet<(Name, Name, Name)>,
    /// Verbs whose way of saying who may call them is new or changed (card T15).
    pub callers: BTreeSet<Name>,
    /// (port, operation, reach, safe to repeat) of its own ports: an operation that is new outside the vault, reaches
    /// farther than before, or newly says it is safe to repeat (card T12; the second reader of brief 19's first run).
    /// Written always: the catalogue row is still read by position (`Row::read`), where a skipped field cannot be.
    pub reach: BTreeSet<(Name, Name, Reach, bool)>,
    /// Agents it brings that the old version did not bring with the same definition and no fewer powers
    /// ([`agent_tapped_in`]): an upgrade that brings them asks again. Written always, as `reach` is.
    pub agents: BTreeSet<Name>,
}

impl Widening {
    pub fn is_empty(&self) -> bool {
        self.powers.is_empty()
            && self.setting_classes.is_empty()
            && self.effects.is_empty()
            && self.losses.is_empty()
            && self.presets.is_empty()
            && self.requests.is_empty()
            && self.hooks.is_empty()
            && self.ports_filled.is_empty()
            && self.risky_asked.is_empty()
            && self.port_calls.is_empty()
            && self.callers.is_empty()
            && self.reach.is_empty()
            && self.agents.is_empty()
    }
}

/// The comparison of two declarations: which new powers an upgrade wants (PK-6).
pub fn widening(old: &Declaration, new: &Declaration) -> Widening {
    fn new_in<T: Ord + Clone>(old: &BTreeSet<T>, new: &BTreeSet<T>) -> BTreeSet<T> {
        new.difference(old).cloned().collect()
    }
    let effects = |d: &Declaration| -> BTreeSet<(Name, Name)> {
        d.verbs.iter().flat_map(|v| v.effects.iter().map(|e| (v.name.clone(), e.clone()))).collect()
    };
    let losses = |d: &Declaration| -> BTreeSet<(Name, u8)> {
        d.verbs.iter().flat_map(|v| v.losses.iter().map(|l| (v.name.clone(), loss_rank(*l)))).collect()
    };
    let presets = |d: &Declaration| -> BTreeSet<(Name, Name)> {
        d.words.role_presets.iter().flat_map(|p| p.powers.iter().map(|w| (p.role.clone(), w.clone()))).collect()
    };
    let hooks = |d: &Declaration| -> BTreeSet<(Name, OutcomeKind)> {
        d.hooks.iter().flat_map(|h| h.outcomes.iter().map(|o| (h.name.clone(), *o))).collect()
    };
    let old_losses = losses(old);
    let new_losses: Vec<(Name, Loss)> = new
        .verbs
        .iter()
        .flat_map(|v| v.losses.iter().map(|l| (v.name.clone(), *l)))
        .filter(|(v, l)| !old_losses.contains(&(v.clone(), loss_rank(*l))))
        .collect();
    let requests = new
        .requests
        .shapes
        .iter()
        .filter(|s| !old.requests.shapes.iter().any(|o| o == *s))
        .cloned()
        .collect();
    Widening {
        powers: new_in(&old.grant_asked.powers, &new.grant_asked.powers),
        setting_classes: new_in(&old.trust_asked.setting_classes, &new.trust_asked.setting_classes),
        effects: new_in(&effects(old), &effects(new)),
        losses: new_losses,
        presets: new_in(&presets(old), &presets(new)),
        requests,
        hooks: new_in(&hooks(old), &hooks(new)),
        ports_filled: new_in(&old.ports_filled.iter().cloned().collect(), &new.ports_filled.iter().cloned().collect()),
        risky_asked: new_in(&old.risky_asked.iter().map(|r| r.key.clone()).collect(), &new.risky_asked.iter().map(|r| r.key.clone()).collect()),
        port_calls: new_in(&port_calls(old), &port_calls(new)),
        callers: new
            .verbs
            .iter()
            .filter(|v| !old.verbs.iter().any(|o| o.name == v.name && o.callers == v.callers))
            .filter(|v| old.verbs.iter().any(|o| o.name == v.name) || !v.callers.is_holders_of_power())
            .map(|v| v.name.clone())
            .collect(),
        reach: reach_widened(old, new),
        agents: new.agents.iter().filter(|a| !agent_tapped_in(old, a)).map(|a| a.name.clone()).collect(),
    }
}

/// True when `decl` brings `agent` by the same name and definition (digest) with no fewer powers: an act that named
/// `decl` tapped it already. It can NOT say whether such an act was made (that is the catalogue row's give).
pub fn agent_tapped_in(decl: &Declaration, agent: &AgentBrought) -> bool {
    decl.agents.iter().any(|b| b.name == agent.name && b.digest() == agent.digest() && agent.grant.powers.is_subset(&b.grant.powers))
}

fn reach_widened(old: &Declaration, new: &Declaration) -> BTreeSet<(Name, Name, Reach, bool)> {
    let before = |port: &Name, op: &Name| old.ports_offered.iter().find(|p| &p.name == port).and_then(|p| p.operation(op));
    new.ports_offered
        .iter()
        .flat_map(|p| p.operations.iter().map(move |o| (p, o)))
        .filter(|(p, o)| match before(&p.name, &o.name) {
            None => o.reach != Reach::Inside,
            Some(was) => o.reach > was.reach || (o.safe_to_repeat && !was.safe_to_repeat),
        })
        .map(|(p, o)| (p.name.clone(), o.name.clone(), o.reach, o.safe_to_repeat))
        .collect()
}

fn port_calls(d: &Declaration) -> BTreeSet<(Name, Name, Name)> {
    d.verbs.iter().flat_map(|v| v.ports.iter().map(|c| (v.name.clone(), c.port.clone(), c.operation.clone()))).collect()
}

/// One non-widening compiled pack upgrade that landed automatically at open on this machine.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AutoLanded {
    pub pack: Name,
    pub from: Version,
    pub to: Version,
}

/// Key of one [`TABLE_AUTO_LANDED`] record for `pack` moving from `from` to `to`.
pub fn auto_landed_key(pack: &Name, from: Version, to: Version) -> RowKey {
    RowKey::new(TABLE_AUTO_LANDED, format!("{pack}@{from}->{to}").as_bytes())
}

/// Every auto-landed upgrade recorded on this machine, sorted by `(pack, from, to)`.
/// Malformed or misfiled rows are skipped.
pub fn read_auto_landed(view: &dyn View) -> Vec<AutoLanded> {
    let mut entries = Vec::new();
    for (key, row) in view.scan(&TABLE_AUTO_LANDED, b"") {
        let Some(entry) = row.read::<AutoLanded>() else {
            continue;
        };
        if auto_landed_key(&entry.pack, entry.from, entry.to).key == key {
            entries.push(entry);
        }
    }
    entries.sort_by(|a, b| (&a.pack, a.from, a.to).cmp(&(&b.pack, b.from, b.to)));
    entries
}

/// Kinds declared by `old` whose [`core_rows::store::ReaderRule`] `new` loosens or changes
/// incompatibly.
pub fn widened_kind_readers(old: &Declaration, new: &Declaration) -> Vec<Name> {
    use core_rows::store::ReaderRule;
    let same_or_narrower = |was: ReaderRule, now: ReaderRule| -> bool {
        was == now
            || matches!(
                (was, now),
                (
                    ReaderRule::Undeclared | ReaderRule::AnyoneInThePlace,
                    ReaderRule::Holders
                        | ReaderRule::SubjectAndOwner
                        | ReaderRule::ReadersOfSources
                )
            )
    };
    old.kinds
        .iter()
        .filter(|was| {
            new.kinds
                .iter()
                .find(|now| now.name == was.name)
                .is_some_and(|now| !same_or_narrower(was.readers, now.readers))
        })
        .map(|was| was.name.clone())
        .collect()
}

/// True when `new` loosens (or changes incompatibly) the [`core_rows::store::ReaderRule`] of any
/// kind that `old` declared.
pub fn kind_readers_widened(old: &Declaration, new: &Declaration) -> bool {
    !widened_kind_readers(old, new).is_empty()
}

/// Shipped Owner-only text paths from `old` that `new` alters, drops, renames the kind of, or
/// clears `owner_only` on.
pub fn changed_owner_only_texts(old: &Declaration, new: &Declaration) -> Vec<String> {
    use crate::files::text::{OwnerBring, judge_non_owner_bring, shipped_files};
    let brought = shipped_files(new);
    shipped_files(old)
        .iter()
        .filter(|kept| judge_non_owner_bring(kept, &brought) != OwnerBring::Allowed)
        .map(|kept| kept.file.path.clone())
        .collect()
}

/// True when `new` alters, drops, renames the kind of, or clears `owner_only` on any shipped text
/// `old` kept for the Owners.
pub fn owner_only_texts_changed(old: &Declaration, new: &Declaration) -> bool {
    !changed_owner_only_texts(old, new).is_empty()
}

/// Descriptions of every execution or forwarding surface widening in `new` relative to `old`.
pub fn widened_surface_items(old: &Declaration, new: &Declaration) -> Vec<String> {
    let mut items = Vec::new();
    if old.replaces != new.replaces || old.switches_off != new.switches_off {
        items.push("replacement or switch-off requests changed".into());
    }
    if old.body != new.body {
        items.push(format!("body changed from {:?} to {:?}", old.body, new.body));
    }
    for verb in &new.runs_caller_program {
        if !old.runs_caller_program.contains(verb) {
            items.push(format!("runs_caller_program added {verb}"));
        }
    }
    for job in &new.jobs {
        if job.runs_armers_program
            && !old
                .jobs
                .iter()
                .any(|was| was.name == job.name && was.runs_armers_program)
        {
            items.push(format!("runs_armers_program added {}", job.name));
        }
    }
    for carry in &new.carries {
        if !old.carries.contains(carry) {
            items.push(format!("carries added {carry:?}"));
        }
    }
    for verb in &old.direct_only {
        if new.verbs.iter().any(|decl| decl.name == *verb) && !new.direct_only.contains(verb) {
            items.push(format!("direct_only removed for {verb}"));
        }
    }
    for kind in &new.hears {
        if !old.hears.contains(kind) {
            items.push(format!("hears added {kind}"));
        }
    }
    items
}

/// True when `new` widens execution or forwarding surface beyond [`Widening`]: changing `body` form,
/// adding a verb to `runs_caller_program`, adding a bridge `carries` entry, removing a verb from
/// `direct_only` while keeping the verb, or subscribing to a newly heard kind.
pub fn surface_widened(old: &Declaration, new: &Declaration) -> bool {
    !widened_surface_items(old, new).is_empty()
}

/// What `new` asks beyond `old` across every clause of [`can_auto_land`]: the [`Widening`] diff
/// plus any loosened kind reader rules, altered Owner-only shipped texts, or widened execution
/// surface. Empty iff all four widening clauses of [`can_auto_land`] pass.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpgradeAsks {
    pub widening: Widening,
    pub kind_readers_widened: Vec<Name>,
    pub owner_only_texts_changed: Vec<String>,
    pub surface_widened: Vec<String>,
}

impl UpgradeAsks {
    pub fn is_empty(&self) -> bool {
        self.widening.is_empty()
            && self.kind_readers_widened.is_empty()
            && self.owner_only_texts_changed.is_empty()
            && self.surface_widened.is_empty()
    }

    /// Plain-text summary naming every widening clause present, for Owner-facing answers.
    pub fn summary(&self) -> String {
        let mut parts = Vec::new();
        let w = &self.widening;
        if !w.powers.is_empty() {
            let names: Vec<_> = w.powers.iter().map(Name::as_str).collect();
            parts.push(format!("new powers: {}", names.join(", ")));
        }
        if !w.setting_classes.is_empty() {
            let names: Vec<_> = w.setting_classes.iter().map(Name::as_str).collect();
            parts.push(format!("new setting classes: {}", names.join(", ")));
        }
        if !w.effects.is_empty() {
            let names: Vec<_> = w.effects.iter().map(|(v, e)| format!("{v}->{e}")).collect();
            parts.push(format!("new effects: {}", names.join(", ")));
        }
        if !w.losses.is_empty() {
            let names: Vec<_> = w.losses.iter().map(|(v, l)| format!("{v}:{l:?}")).collect();
            parts.push(format!("new losses: {}", names.join(", ")));
        }
        if !w.presets.is_empty() {
            let names: Vec<_> = w.presets.iter().map(|(r, p)| format!("{r}:{p}")).collect();
            parts.push(format!("new role presets: {}", names.join(", ")));
        }
        if !w.requests.is_empty() {
            parts.push(format!("{} new outside request(s)", w.requests.len()));
        }
        if !w.hooks.is_empty() {
            let names: Vec<_> = w.hooks.iter().map(|(h, o)| format!("{h}:{o:?}")).collect();
            parts.push(format!("new hooks: {}", names.join(", ")));
        }
        if !w.ports_filled.is_empty() {
            let names: Vec<_> = w.ports_filled.iter().map(Name::as_str).collect();
            parts.push(format!("newly filled ports: {}", names.join(", ")));
        }
        if !w.risky_asked.is_empty() {
            let names: Vec<_> = w.risky_asked.iter().map(Name::as_str).collect();
            parts.push(format!("risky settings asked: {}", names.join(", ")));
        }
        if !w.port_calls.is_empty() {
            let names: Vec<_> = w
                .port_calls
                .iter()
                .map(|(v, p, o)| format!("{v}->{p}.{o}"))
                .collect();
            parts.push(format!("new port calls: {}", names.join(", ")));
        }
        if !w.callers.is_empty() {
            let names: Vec<_> = w.callers.iter().map(Name::as_str).collect();
            parts.push(format!("changed callers: {}", names.join(", ")));
        }
        if !w.reach.is_empty() {
            parts.push(format!("{} widened port operation(s)", w.reach.len()));
        }
        if !w.agents.is_empty() {
            let names: Vec<_> = w.agents.iter().map(Name::as_str).collect();
            parts.push(format!("new agents: {}", names.join(", ")));
        }
        if !self.kind_readers_widened.is_empty() {
            let names: Vec<_> = self.kind_readers_widened.iter().map(Name::as_str).collect();
            parts.push(format!("looser reader rules on kinds: {}", names.join(", ")));
        }
        if !self.owner_only_texts_changed.is_empty() {
            parts.push(format!(
                "changed Owner-only texts: {}",
                self.owner_only_texts_changed.join(", ")
            ));
        }
        if !self.surface_widened.is_empty() {
            parts.push(format!("wider surface: {}", self.surface_widened.join(", ")));
        }
        parts.join("; ")
    }
}

/// Computes [`UpgradeAsks`] between `old` and `new`, using the exact same checks as
/// [`can_auto_land`].
pub fn upgrade_asks(old: &Declaration, new: &Declaration) -> UpgradeAsks {
    UpgradeAsks {
        widening: widening(old, new),
        kind_readers_widened: widened_kind_readers(old, new),
        owner_only_texts_changed: changed_owner_only_texts(old, new),
        surface_widened: widened_surface_items(old, new),
    }
}

/// Whether `new` may land automatically over `old` when `pack.ask_on_every_upgrade` is off:
/// same pack, strictly newer version, empty [`Widening`], no kind reader rule loosened,
/// no Owner-only shipped text altered, and no execution/bridge surface widened.
pub fn can_auto_land(old: &Declaration, new: &Declaration) -> bool {
    new.name == old.name
        && new.version > old.version
        && widening(old, new).is_empty()
        && !kind_readers_widened(old, new)
        && !owner_only_texts_changed(old, new)
        && !surface_widened(old, new)
}

// ---------------------------------------------------------------------------------------------
// The moves: each reads the row, passes the table, and answers with a Batch
// ---------------------------------------------------------------------------------------------

pub fn row_key(pack: &Name) -> RowKey {
    RowKey::new(TABLE_CATALOGUE, pack.as_str().as_bytes())
}

/// A catalogue row from its stored body, whole or not at all. The body is positional (`Row::read`) and carries every
/// field, each collection with its own length, so the body ends exactly where its last field does: a body cut anywhere
/// runs out before its last field and a body with bytes appended leaves them over; both are unreadable, never read as
/// another row. The tag of `CatalogueTail` distinguishes the original and extended layouts.
pub fn read_body(body: &[u8]) -> Option<CatalogueRow> {
    match postcard::take_from_bytes::<CatalogueRow>(body) {
        Ok((row, [])) => Some(row),
        _ => None,
    }
}

/// The catalogue row of a pack, if there is one. An unreadable row is refused, never read as absent. A row is the row
/// of the pack its slot names (every write keys it by its own name, [`row_key`]): a body that decodes to another pack's
/// row is misfiled, and so unreadable, never read as the row of `pack` (F18).
pub fn read_row(view: &dyn View, pack: &Name) -> Result<Option<(Row, CatalogueRow)>, Refusal> {
    match view.get(&row_key(pack)) {
        None => Ok(None),
        Some(row) => {
            let body = read_body(&row.body).ok_or_else(|| {
                Refusal::new(words::ROW_UNREADABLE, format!("the catalogue row of {pack} cannot be read"))
            })?;
            if body.name() != pack {
                return Err(Refusal::new(words::ROW_UNREADABLE, format!("the catalogue row of {pack} holds the row of another pack")));
            }
            Ok(Some((row, body)))
        }
    }
}

/// Every catalogue row, in name order. Unreadable rows are named apart; the vault still opens. A row whose body names
/// another pack than its slot is misfiled and named among the unreadable, never listed as that other pack (F18).
pub fn read_catalogue(view: &dyn View) -> (Vec<CatalogueRow>, Vec<RowKey>) {
    let mut rows = Vec::new();
    let mut unreadable = Vec::new();
    for (key, row) in view.scan(&TABLE_CATALOGUE, b"") {
        match read_body(&row.body).filter(|r| r.name().as_str().as_bytes() == key.as_slice()) {
            Some(in_its_slot) => rows.push(in_its_slot),
            None => unreadable.push(RowKey::new(TABLE_CATALOGUE, key)),
        }
    }
    (rows, unreadable)
}

/// The key of CF-13's row of `pack` at `version` ([`TABLE_VERSION_HASH`]).
fn version_hash_key(pack: &Name, version: Version) -> RowKey {
    RowKey::new(TABLE_VERSION_HASH, format!("{pack}@{version}").as_bytes())
}

/// The versions and hashes that stood in `row`: every pin it moved on from and every hash that was in force.
fn stood(row: &CatalogueRow) -> BTreeSet<(Version, ContentHash)> {
    let in_force = row.in_force.iter().filter_map(|h| row.declaration(h).ok().map(|d| (d.version, *h)));
    row.choice.saw.iter().map(|p| (p.version, p.hash)).chain(in_force).collect()
}

pub(crate) fn need_row(view: &dyn View, pack: &Name) -> Result<(Row, CatalogueRow), Refusal> {
    read_row(view, pack)?.ok_or_else(|| Refusal::new(words::NOT_INSTALLED, format!("the pack {pack} is not installed in this vault")))
}

/// The batch that writes `row`, expecting the row exactly as it was read, and, when what is in
/// force changes, the marker that has the Gate build the table of verbs again. An active row's pin in force is recorded
/// on it as the last in force first: the one place a pin comes into force is a write of its row.
pub(crate) fn write(found: Option<&Row>, row: &mut CatalogueRow, place: Place, rebuild: bool) -> Batch {
    // Need G50, the one moment of each port filled (`CatalogueRow::fills_since`): the write before this one is turned
    // into its stamp, a removal ends the stay, and a version in force that fills a port with no moment begins one here.
    if let Some(before) = found {
        for since in row.fills_since.values_mut().filter(|since| **since == FillsSince::ThisWrite) {
            *since = FillsSince::At { when: before.stamp.when, machine: before.stamp.machine };
        }
    }
    if row.state == S::Removed {
        row.fills_since.clear();
    }
    if let Some(pin) = row.pin_in_force().filter(|_| row.state == S::Active) {
        row.in_force.retain(|h| *h != pin.hash);
        row.in_force.push(pin.hash);
        for port in row.declaration(&pin.hash).map(|d| d.ports_filled).unwrap_or_default() {
            row.fills_since.entry(port).or_insert(FillsSince::ThisWrite);
        }
    }
    let row = &*row;
    let key = row_key(row.name());
    let is = found.map_or(Expected::Absent, |r| Expected::Version(r.version()));
    let mut batch = Batch::new().expect(key.clone(), is).put(Draft::of(key, KIND_CATALOGUE, place, row));
    // CF-13: a version and hash that first stand in this write are remembered in their own row (the doors refused any
    // other hash under that version, so a row put again holds the same hash). No door brings a hash in under the
    // core's own name or a notion's, so nothing is remembered for them (the first commit stays as step 2 lists it).
    let before = found.and_then(|r| read_body(&r.body)).map(|r| stood(&r)).unwrap_or_default();
    let remembered = if is_reserved(row.name()) { BTreeSet::new() } else { stood(row) };
    for (version, hash) in remembered.difference(&before) {
        batch = batch.put(Draft::of(version_hash_key(row.name(), *version), KIND_VERSION_HASH, place, hash));
    }
    if rebuild {
        batch = batch.owe(WORK_REBUILD_VERB_TABLE, row.name().as_str().as_bytes());
    }
    batch
}

/// The batch, with the test run owed when the declaration carries code (card T13).
fn owing_test_run(batch: Batch, decl: &Declaration) -> Batch {
    if decl.body.carries_code() { batch.owe(WORK_TEST_RUN, decl.name.as_str().as_bytes()) } else { batch }
}

fn new_row(decl: &Declaration, choice: PinChoice, mut held: BTreeMap<ContentHash, Vec<u8>>, state: PackState) -> CatalogueRow {
    held.insert(choice.pin.hash, decl.encode());
    CatalogueRow {
        choice,
        apart: None,
        held,
        state,
        verdict: None,
        upgrade: None,
        gives: BTreeMap::new(),
        came_with: BTreeMap::new(),
        in_force: Vec::new(),
        fills_since: BTreeMap::new(),
        extra_apart: Vec::new(),
    }
}

/// `batch`, with the catalogue row it writes for `pack` changed by `change`. A batch that writes no such row is as it was.
fn with_row_written(mut batch: Batch, pack: &Name, change: impl Fn(&mut CatalogueRow)) -> Batch {
    let key = row_key(pack);
    for want in batch.wants.iter_mut() {
        let Want::Put(draft) = want else { continue };
        let Some(mut row) = Some(&*draft).filter(|d| d.key == key).and_then(|d| read_body(&d.body)) else { continue };
        change(&mut row);
        *draft = Draft::of(key.clone(), KIND_CATALOGUE, draft.place.clone(), &row);
    }
    batch
}

/// Card T13: the batch of an install, a replace or an upgrade, with the give its act carries written on the catalogue
/// row for the hash of `decl`: `installer`, the act's proved actor, and the powers the declaration asks. A batch that
/// writes no row (a replay) and a declaration that asks nothing and brings no agent carry none. A new row starts with
/// no give, so the give of a replaced hash is gone, and no hash uses another's. The installer it records is also the
/// one whose act named the agents the declaration brings (the pack tap), when `by_own_hand`: no pack's body made the call.
pub fn carry_give(batch: Batch, decl: &Declaration, installer: Holder, by_own_hand: bool) -> Batch {
    if decl.grant_asked.powers.is_empty() && decl.agents.is_empty() {
        return batch;
    }
    let give = CarriedGive { installer, powers: decl.grant_asked.powers.clone(), by_own_hand };
    with_row_written(batch, &decl.name, |row| {
        row.gives.insert(decl.content_hash(), give.clone());
    })
}

/// The batch of an install, with the Grant that came with it recorded on the catalogue row beside the hash it came
/// with: the Grant its installer signed for the pack in the install's own commit, while the hash is still a candidate.
pub fn grant_came_with(batch: Batch, pack: &Name, hash: ContentHash, grant: Id) -> Batch {
    with_row_written(batch, pack, |row| {
        row.came_with.insert(grant, hash);
    })
}

/// Card T13, for the Gate's commit door AFTER it signs: `batch` (an install's, a replace's or an upgrade's, whose
/// catalogue row carries a give) with `grant`, the id of the Grant the signed give act made, recorded on the row against
/// the hash the give was carried for: the upgrade beside the pin when the row carries a give for it (an upgrade's
/// Grant is inert until the upgrade is accepted), else the hash the row has chosen. A batch that writes no row of
/// `pack` is as it was.
pub fn signed_give_came_with(batch: Batch, pack: &Name, grant: Id) -> Batch {
    with_row_written(batch, pack, |row| {
        let hash = row.upgrade.as_ref().map(|up| up.pin.hash).filter(|h| row.gives.contains_key(h)).unwrap_or(row.choice.pin.hash);
        row.came_with.insert(grant, hash);
    })
}

/// The catalogue row of `pack` that `batch` writes, if it writes one: the one reading of a batch's row for the Gate's
/// bodies and the tests.
pub fn row_written(batch: &Batch, pack: &Name) -> Option<CatalogueRow> {
    let key = row_key(pack);
    batch.wants.iter().find_map(|want| match want {
        Want::Put(draft) if draft.key == key => read_body(&draft.body),
        _ => None,
    })
}

/// The ONE question of the judgement of a pack's own power: whether `grant`, held by the pack of `row`, counts now.
/// A Grant the row does not record (a holder gave it later) counts. One that came with an install counts only while
/// the hash it came with is the hash in force: a candidate's Grant is inert, a refused or dropped candidate's never
/// counts, and another hash installed later under the same name does not inherit it (card T13).
pub fn grant_counts(row: &CatalogueRow, grant: Id) -> bool {
    row.came_with.get(&grant).is_none_or(|hash| row.state == S::Active && row.pin_in_force().is_some_and(|pin| &pin.hash == hash))
}

/// The catalogue row of the core's own declaration, in the vault's first commit (step 2, 4.5),
/// so that the catalogue itself can be read before any catalogue is known.
pub fn first_commit(core: &Declaration, place: Place) -> Result<Batch, Refusal> {
    if core.name != crate::CORE {
        return Err(Refusal::new(words::RESERVED_NAME, "the first commit holds the core's own declaration"));
    }
    validate(core)?;
    let to = PACK_LIFE.go(S::Absent, M::Install, S::Active)?;
    let mut row = new_row(core, PinChoice::first(core.pin()), BTreeMap::new(), to);
    Ok(write(None, &mut row, place, true))
}

/// Install (step 3, 1.16, the first row) with the hold of code ON: a pack that carries code lands as a candidate.
/// Tests only; the Gate calls [`install_given`], the install with the Owner's Setting handed in.
pub fn install(view: &dyn View, decl: &Declaration, place: Place) -> Result<(CatalogueRow, Batch), Refusal> {
    install_given(view, decl, true, place)
}

/// Install (step 3, 1.16, the first row). Installing asks nothing (PK-3): the Gate judges only the install power; the
/// Grant the pack asks for goes through the Check-in. `hold_code` is the value in force of Pack's Setting
/// `pack.hold_code_until_its_tests_pass`, read by the Gate: on, a pack that carries code lands as a candidate; off, it
/// lands active at once. Either way its test run is owed and its verdict recorded (PK-2); a pack with no code never
/// waits for one. A replay of an install with the same hash is the same row and writes nothing (PK-2). One name and
/// version stand for one hash (CF-13): another hash under them is refused, and another version goes by `pack.upgrade`.
/// The Gate joins the pack's own Grant and the first due rows of its jobs.
pub fn install_given(view: &dyn View, decl: &Declaration, hold_code: bool, place: Place) -> Result<(CatalogueRow, Batch), Refusal> {
    if is_reserved(&decl.name) {
        return Err(Refusal::new(words::RESERVED_NAME, format!("{} is the core's own name or a notion's; no pack may take it", decl.name)));
    }
    validate(decl)?;
    let to = if decl.body.carries_code() && hold_code { S::Candidate } else { S::Active };
    let found = read_row(view, &decl.name)?;
    one_hash_per_version(view, found.as_ref().map(|f| &f.1), decl, None)?;
    match found {
        None => {
            let to = PACK_LIFE.go(S::Absent, M::Install, to)?;
            let mut row = new_row(decl, PinChoice::first(decl.pin()), BTreeMap::new(), to);
            let batch = owing_test_run(write(None, &mut row, place, true), decl);
            Ok((row, batch))
        }
        Some((_, row)) if row.choice.pin == decl.pin() && row.state != S::Removed => Ok((row, Batch::new())),
        Some((found, old)) if old.state == S::Removed => {
            // PK2, PK9: a passed verdict is honoured again for exactly the hash it judged; any other hash is tested.
            let passed = old.verdict.filter(|v| v.passed && v.hash == decl.content_hash());
            let to = PACK_LIFE.go(S::Removed, M::Install, if passed.is_some() { S::Active } else { to })?;
            let mut row = new_row(decl, old.choice.then(decl.pin()), old.held.clone(), to);
            (row.apart, row.extra_apart) = (old.apart, old.extra_apart);
            row.prune_dominated_apart();
            (row.verdict, row.came_with, row.in_force) = (passed, old.came_with.clone(), old.in_force.clone());
            let written = write(Some(&found), &mut row, place, true);
            let batch = if passed.is_some() { written } else { owing_test_run(written, decl) };
            Ok((row, batch))
        }
        Some(_) => Err(Refusal::new(
            words::ALREADY_INSTALLED,
            format!("the pack {} is installed already; another version of it goes by pack.upgrade", decl.name),
        )),
    }
}

/// CF-13, the ONE check of every door that brings a hash under a name and version (install, replace, upgrade, accept
/// of an upgrade): a name and version keep the first hash that stood under them. It reads CF-13's own row
/// ([`TABLE_VERSION_HASH`]), which no removal, forget or replace touches, and the catalogue `row` when there is one:
/// every pin the row saw, every hash that was in force, the row's pin and the upgrade beside it. `replaced` is the one
/// pin the door replaces in place (`pack.replace`'s candidate, an upgrade a newer one supersedes): it is free to change
/// while it never stood (the row never moved on from it and it never came into force). Another hash under them is
/// refused; it reaches no row.
fn one_hash_per_version(view: &dyn View, row: Option<&CatalogueRow>, decl: &Declaration, replaced: Option<&Pin>) -> Result<(), Refusal> {
    let hash = decl.content_hash();
    let remembered = match view.get(&version_hash_key(&decl.name, decl.version)) {
        None => None,
        Some(r) => Some(r.read::<ContentHash>().ok_or_else(|| {
            Refusal::new(words::ROW_UNREADABLE, format!("the row of {} {} that keeps its hash cannot be read", decl.name, decl.version))
        })?),
    };
    let in_row = row.is_some_and(|row| {
        let counts = |p: &&Pin| Some(*p) != replaced || row.choice.saw.contains(*p) || row.in_force.contains(&p.hash);
        let pins = row
            .choices()
            .flat_map(|c| c.saw.iter().chain([&c.pin]))
            .chain(row.upgrade.as_ref().map(|u| &u.pin))
            .filter(counts)
            .map(|p| (p.version, p.hash));
        pins.chain(stood(row)).any(|(version, h)| version == decl.version && h != hash)
    });
    if in_row || remembered.is_some_and(|h| h != hash) {
        return Err(Refusal::new(
            words::ALREADY_INSTALLED,
            format!("{} {} stands for another hash in this vault; a changed pack installs under a new version", decl.name, decl.version),
        ));
    }
    Ok(())
}

/// Card T13, PK-2: the pins of `row` whose test run is owed, the hash IN FORCE first: the candidate; the code in force
/// with no verdict for its hash (it came into force with Pack's hold off, by a lifted hold or an accepted upgrade); then
/// the upgrade beside it with no verdict. A pin that carries no code owes none. The tick runs the first and keeps the
/// pack's one mark while another is owed, so an upgrade waiting beside the pin never takes the run of the code in force.
pub fn pins_owed_a_test_run(row: &CatalogueRow) -> Vec<Pin> {
    let pin = match row.state {
        S::Candidate => Some(&row.choice.pin),
        S::Active => Some(&row.choice.pin).filter(|p| row.verdict.is_none_or(|v| v.hash != p.hash)),
        _ => None,
    };
    let up = row.upgrade.as_ref().filter(|u| row.state == S::Active && u.verdict.is_none()).map(|u| &u.pin);
    pin.into_iter().chain(up).filter(|p| row.declaration(&p.hash).is_ok_and(|d| d.body.carries_code())).cloned().collect()
}

/// The core's test run gives its verdict on a candidate, on the candidate beside the active pin, or on code that came
/// into force with the hold off (also while an upgrade waits beside it): there it is recorded and switches nothing
/// off. The verdict belongs to the one hash it judged (PK-2).
pub fn record_verdict(view: &dyn View, pack: &Name, verdict: Verdict, place: Place) -> Result<Batch, Refusal> {
    let (found, mut row) = need_row(view, pack)?;
    let other_hash = || Refusal::new(words::VERDICT_FOR_OTHER_HASH, format!("the verdict judged another hash than the candidate of {pack}"));
    match (row.state, &mut row.upgrade) {
        (S::Active, Some(up)) if verdict.hash != row.choice.pin.hash => {
            if verdict.hash != up.pin.hash {
                return Err(other_hash());
            }
            PACK_LIFE.go(S::Active, M::UpgradeTested, S::Active)?;
            up.verdict = Some(verdict);
            Ok(write(Some(&found), &mut row, place, false))
        }
        (state, _) => {
            if matches!(state, S::Candidate | S::Active) && verdict.hash != row.choice.pin.hash {
                return Err(other_hash());
            }
            let in_force = state == S::Active;
            let (by, to) = match (verdict.passed, in_force) {
                (true, _) => (M::TestPasses, S::Active),
                (false, true) => (M::TestFails, S::Active),
                (false, false) => (M::TestFails, S::RefusedCandidate),
            };
            row.state = PACK_LIFE.go(state, by, to)?;
            row.verdict = Some(verdict);
            if row.state == S::RefusedCandidate {
                // A refused candidate keeps nothing: the give its install carried goes with the refusal.
                row.gives.clear();
            }
            Ok(write(Some(&found), &mut row, place, verdict.passed && !in_force))
        }
    }
}

/// A holder lifts the hold on a candidate (an Owner where a hold needs one; the Gate judges who). A pack nothing holds
/// (in force or off) gives an empty batch: nothing was held, and nothing is written. A removed pack is not installed
/// and is refused as one never installed; a refused candidate is refused by the table.
pub fn lift_hold(view: &dyn View, pack: &Name, place: Place) -> Result<Batch, Refusal> {
    let (found, mut row) = need_row(view, pack)?;
    if row.state == S::Removed {
        return Err(Refusal::new(words::NOT_INSTALLED, format!("the pack {pack} is removed from this vault")));
    }
    if matches!(row.state, S::Active | S::Off) {
        return Ok(Batch::new());
    }
    row.state = PACK_LIFE.go(row.state, M::LiftHold, S::Active)?;
    Ok(write(Some(&found), &mut row, place, true))
}

/// Replace a candidate, refused or not, by another hash: a new candidate whose verdict starts
/// again (PK-2). Liveness is read in `view`; a body whose view is narrowed calls [`replace_given`].
pub fn replace(view: &dyn View, decl: &Declaration, place: Place) -> Result<(CatalogueRow, Batch), Refusal> {
    replace_judged(view, decl, |row| live_held(view, row), place)
}

/// [`replace`] with the liveness handed in: `live` is the held hashes with rows of their kinds, computed by the Gate's
/// door on the whole moment ([`live_held_for`]), never on a body's narrowed view (PK1).
pub fn replace_given(view: &dyn View, decl: &Declaration, live: &BTreeSet<ContentHash>, place: Place) -> Result<(CatalogueRow, Batch), Refusal> {
    replace_judged(view, decl, |_| Ok(live.clone()), place)
}

/// The replace, with the liveness asked of `live` only after the cheap refusals and a replay have answered.
pub fn replace_judged(view: &dyn View, decl: &Declaration, live: impl FnOnce(&CatalogueRow) -> Result<BTreeSet<ContentHash>, Refusal>, place: Place) -> Result<(CatalogueRow, Batch), Refusal> {
    validate(decl)?;
    let (found, old) = need_row(view, &decl.name)?;
    if old.choice.pin == decl.pin() {
        return Ok((old, Batch::new()));
    }
    PACK_LIFE.go(old.state, M::Replace, S::Candidate)?;
    one_hash_per_version(view, Some(&old), decl, Some(&old.choice.pin))?;
    let live = live(&old)?;
    let mut row = new_row(decl, PinChoice { pin: decl.pin(), saw: old.choice.saw.clone() }, old.held.clone(), S::Candidate);
    (row.apart, row.extra_apart) = (old.apart, old.extra_apart);
    row.prune_dominated_apart();
    (row.came_with, row.in_force) = (old.came_with.clone(), old.in_force.clone());
    // PK1, PK12: the replaced declaration's bytes stay while rows of its kinds remain; they are how those rows are read.
    if !live.contains(&old.choice.pin.hash) && !row.choices().any(|c| c.pin.hash == old.choice.pin.hash) {
        row.drop_declaration(&old.choice.pin.hash);
    }
    let batch = owing_test_run(write(Some(&found), &mut row, place, false), decl);
    Ok((row, batch))
}

/// Upgrade: the new version as a candidate beside the active pin. Nothing in force changes here;
/// the pin moves only at [`accept_upgrade`] (PK-6). The answer says what the new version wants
/// that the old did not; when it is not empty, the Gate opens the ask (Check-in). Liveness is read in `view`.
pub fn upgrade(view: &dyn View, new: &Declaration, place: Place) -> Result<(Widening, Batch), Refusal> {
    upgrade_judged(view, new, |row| live_held(view, row), place)
}

/// [`upgrade`] with the liveness handed in (see [`replace_given`]): a superseded upgrade's bytes stay while `live` has them.
pub fn upgrade_given(view: &dyn View, new: &Declaration, live: &BTreeSet<ContentHash>, place: Place) -> Result<(Widening, Batch), Refusal> {
    upgrade_judged(view, new, |_| Ok(live.clone()), place)
}

/// The upgrade, with the liveness asked of `live` only when an upgrade beside the pin is superseded.
pub fn upgrade_judged(view: &dyn View, new: &Declaration, live: impl FnOnce(&CatalogueRow) -> Result<BTreeSet<ContentHash>, Refusal>, place: Place) -> Result<(Widening, Batch), Refusal> {
    validate(new)?;
    let (found, mut row) = need_row(view, &new.name)?;
    let old = row.declaration(&row.choice.pin.hash)?;
    if new.version <= old.version {
        return Err(Refusal::new(
            words::VERSION_NOT_NEWER,
            format!("the pack {} {} is not newer than the version in force, {}", new.name, new.version, old.version),
        ));
    }
    PACK_LIFE.go(row.state, M::Upgrade, S::Active)?;
    one_hash_per_version(view, Some(&row), new, row.upgrade.as_ref().map(|u| &u.pin))?;
    let wider = widening(&old, new);
    if let Some(up) = row.upgrade.clone() {
        let live = live(&row)?;
        row.upgrade = None;
        release_upgrade_bytes(&mut row, &up, &live);
    }
    row.held.insert(new.content_hash(), new.encode());
    row.upgrade = Some(UpgradeCandidate { pin: new.pin(), verdict: None, widening: wider.clone() });
    Ok((wider, owing_test_run(write(Some(&found), &mut row, place, false), new)))
}

/// The pin moves to the upgrade candidate, with the hold of code ON. Tests only; the Gate calls
/// [`accept_upgrade_given`], with the Owner's Setting handed in.
pub fn accept_upgrade(view: &dyn View, pack: &Name, ask_settled: bool, place: Place) -> Result<Batch, Refusal> {
    accept_upgrade_given(view, pack, ask_settled, true, place)
}

/// The pin moves to the upgrade candidate: only when, if it carries code and `hold_code` (Pack's Setting, read by the
/// Gate) is on, its test passed, and, when it wants more than before, the ask was answered yes (`ask_settled`, handed
/// in by the Gate from the Check-in's settlement) (PK-2, PK-6). With the hold off a verdict already recorded travels
/// with the new pin, and the test run owed since the upgrade records one on the active row.
pub fn accept_upgrade_given(view: &dyn View, pack: &Name, ask_settled: bool, hold_code: bool, place: Place) -> Result<Batch, Refusal> {
    let (found, mut row) = need_row(view, pack)?;
    let up = row.upgrade.clone().ok_or_else(|| Refusal::new(words::UPGRADE_WAITS, format!("the pack {pack} has no upgrade beside its pin")))?;
    PACK_LIFE.go(row.state, M::AcceptUpgrade, S::Active)?;
    if !up.widening.is_empty() && !ask_settled {
        return Err(Refusal::new(words::UPGRADE_WAITS, format!("the upgrade of {pack} asks for more powers, and the ask is not answered")));
    }
    let decl = row.declaration(&up.pin.hash)?;
    one_hash_per_version(view, Some(&row), &decl, None)?;
    let carries_code = decl.body.carries_code();
    if carries_code && hold_code && !up.verdict.is_some_and(|v| v.passed && v.hash == up.pin.hash) {
        return Err(Refusal::new(words::UPGRADE_WAITS, format!("the upgrade of {pack} carries code and its test has not passed")));
    }
    row.gives.remove(&row.choice.pin.hash);
    // PK-6: an accepted upgrade keeps the pack's Grant: what came with the old pin counts under the new one.
    let old = row.choice.pin.hash;
    row.came_with.values_mut().filter(|h| **h == old).for_each(|h| *h = up.pin.hash);
    row.choice = row.choice.then(up.pin.clone());
    row.prune_dominated_apart();
    row.verdict = up.verdict;
    row.upgrade = None;
    Ok(write(Some(&found), &mut row, place, true))
}

/// The changed declaration of a pack in force is taken in ONE commit (the Owner's `pack.accept_upgrade`): the upgrade
/// and its acceptance together. `new` is another version than the one in force: newer, or older when the program
/// that serves the vault links the declaration of a build before (row pack-refusal-true: the act the changed-pack
/// refusal names is one that runs on the program that is linked; the declaration it replaces keeps its bytes, PK1).
/// The pin moves to it; a candidate beside the pin is dropped; the Grant that came with the old pin counts under the
/// new one (PK-6); the test run of new code is owed and its verdict is recorded on the active row, as after a lifted
/// hold. The answer says what the new declaration asks beyond the old.
pub fn accept_declared(view: &dyn View, new: &Declaration, place: Place) -> Result<(Widening, Batch), Refusal> {
    accept_declared_judged(view, new, |row| live_held(view, row), place)
}

/// [`accept_declared`], with the liveness asked of `live` only when an upgrade beside the pin is dropped.
pub fn accept_declared_judged(
    view: &dyn View,
    new: &Declaration,
    live: impl FnOnce(&CatalogueRow) -> Result<BTreeSet<ContentHash>, Refusal>,
    place: Place,
) -> Result<(Widening, Batch), Refusal> {
    validate(new)?;
    let (found, mut row) = need_row(view, &new.name)?;
    let old = row.declaration(&row.choice.pin.hash)?;
    if new.version == old.version {
        return Err(Refusal::new(
            words::VERSION_NOT_NEWER,
            format!("the pack {} {} is the version in force; a changed declaration comes under another version", new.name, new.version),
        ));
    }
    PACK_LIFE.go(row.state, M::AcceptUpgrade, S::Active)?;
    one_hash_per_version(view, Some(&row), new, row.upgrade.as_ref().map(|u| &u.pin))?;
    let wider = widening(&old, new);
    if let Some(up) = row.upgrade.clone() {
        let live = live(&row)?;
        row.upgrade = None;
        release_upgrade_bytes(&mut row, &up, &live);
    }
    row.held.insert(new.content_hash(), new.encode());
    let was = row.choice.pin.hash;
    row.gives.remove(&was);
    row.came_with.values_mut().filter(|h| **h == was).for_each(|h| *h = new.content_hash());
    row.choice = row.choice.then(new.pin());
    row.prune_dominated_apart();
    row.verdict = None;
    Ok((wider, owing_test_run(write(Some(&found), &mut row, place, true), new)))
}

/// Moves an active pack's pin automatically to a strictly newer, non-widening compiled declaration
/// (ARCH-0053, PK-6): no Grant is given, the Grant that came with the old pin counts under the new
/// one, any candidate beside the pin not newer than the auto-landed version is dropped (keeping
/// bytes for live rows, PK-1), while a strictly newer staged upgrade stays beside the pin, the test run
/// of new code is owed (`WORK_TEST_RUN`) with its verdict recorded on the active row, and the
/// transition is recorded in [`TABLE_AUTO_LANDED`] so the Owner can read it afterwards.
pub fn auto_land_upgrade(
    view: &dyn View,
    new: &Declaration,
    place: Place,
) -> Result<(AutoLanded, Batch), Refusal> {
    land_non_widening(view, new, |row| live_held(view, row), place, true)
}

/// Moves an active pack's pin to a strictly newer, non-widening compiled declaration on the
/// Owner's explicit batch act (`pack.accept_non_widening_upgrades`): identical rule and move to
/// [`auto_land_upgrade`] (judged strictly by [`can_auto_land`], Grant kept, test run owed),
/// without recording an automatic landing entry in [`TABLE_AUTO_LANDED`].
pub fn accept_non_widening(
    view: &dyn View,
    new: &Declaration,
    place: Place,
) -> Result<(AutoLanded, Batch), Refusal> {
    land_non_widening(view, new, |row| live_held(view, row), place, false)
}

/// [`accept_non_widening`], with the liveness asked of `live` only when an upgrade beside the pin is dropped.
pub fn accept_non_widening_judged(
    view: &dyn View,
    new: &Declaration,
    live: impl FnOnce(&CatalogueRow) -> Result<BTreeSet<ContentHash>, Refusal>,
    place: Place,
) -> Result<(AutoLanded, Batch), Refusal> {
    land_non_widening(view, new, live, place, false)
}

fn land_non_widening(
    view: &dyn View,
    new: &Declaration,
    live: impl FnOnce(&CatalogueRow) -> Result<BTreeSet<ContentHash>, Refusal>,
    place: Place,
    record_auto_landed: bool,
) -> Result<(AutoLanded, Batch), Refusal> {
    if is_reserved(&new.name) {
        return Err(Refusal::new(
            words::RESERVED_NAME,
            format!(
                "{} is the core's own name or a notion's; no pack may auto-land it",
                new.name
            ),
        ));
    }
    validate(new)?;
    let (found, mut row) = need_row(view, &new.name)?;
    if row.state != S::Active {
        return Err(Refusal::new(
            words::UPGRADE_WAITS,
            format!(
                "the pack {} is not active; only an active pack auto-lands",
                new.name
            ),
        ));
    }
    if row.is_split() {
        return Err(Refusal::new(
            words::UPGRADE_WAITS,
            format!(
                "the pack {} has pins standing apart; an explicit pick is required",
                new.name
            ),
        ));
    }
    let old = row.declaration(&row.choice.pin.hash)?;
    if old.pin() != row.choice.pin {
        return Err(Refusal::new(
            words::NOT_PROVED,
            format!(
                "the declaration held for {} does not match its pin in force",
                new.name
            ),
        ));
    }
    if new.version <= old.version {
        return Err(Refusal::new(
            words::VERSION_NOT_NEWER,
            format!(
                "the pack {} {} is not newer than the version in force, {}",
                new.name, new.version, old.version
            ),
        ));
    }
    if !can_auto_land(&old, new) {
        return Err(Refusal::new(
            words::UPGRADE_WAITS,
            format!(
                "the upgrade of {} {} asks beyond {} and waits for pack.accept_upgrade",
                new.name, new.version, old.version
            ),
        ));
    }
    PACK_LIFE.go(row.state, M::AcceptUpgrade, S::Active)?;
    let drop_upgrade = row
        .upgrade
        .as_ref()
        .is_some_and(|up| up.pin.version <= new.version);
    one_hash_per_version(
        view,
        Some(&row),
        new,
        drop_upgrade
            .then(|| row.upgrade.as_ref().map(|u| &u.pin))
            .flatten(),
    )?;
    if drop_upgrade && let Some(up) = row.upgrade.clone() {
        let live = live(&row)?;
        row.upgrade = None;
        release_upgrade_bytes(&mut row, &up, &live);
    }
    row.held.insert(new.content_hash(), new.encode());
    let was = row.choice.pin.hash;
    row.gives.remove(&was);
    row.came_with
        .values_mut()
        .filter(|h| **h == was)
        .for_each(|h| *h = new.content_hash());
    row.choice = row.choice.then(new.pin());
    row.verdict = None;
    let record = AutoLanded {
        pack: new.name.clone(),
        from: old.version,
        to: new.version,
    };
    let mut batch = owing_test_run(write(Some(&found), &mut row, place, true), new);
    if record_auto_landed {
        let record_key = auto_landed_key(&record.pack, record.from, record.to);
        let record_expected = view
            .get(&record_key)
            .map_or(Expected::Absent, |r| Expected::Version(r.version()));
        batch = batch
            .expect(record_key.clone(), record_expected)
            .put(Draft::of(record_key, KIND_AUTO_LANDED, place, &record));
    }
    Ok((record, batch))
}

/// The candidate beside the pin is dropped; the pin stays. Liveness is read in `view`.
pub fn drop_upgrade(view: &dyn View, pack: &Name, place: Place) -> Result<Batch, Refusal> {
    drop_upgrade_judged(view, pack, |row| live_held(view, row), place)
}

/// [`drop_upgrade`] with the liveness handed in (see [`replace_given`]).
pub fn drop_upgrade_given(view: &dyn View, pack: &Name, live: &BTreeSet<ContentHash>, place: Place) -> Result<Batch, Refusal> {
    drop_upgrade_judged(view, pack, |_| Ok(live.clone()), place)
}

/// The drop, with the liveness asked of `live` only once there is an upgrade to drop.
pub fn drop_upgrade_judged(view: &dyn View, pack: &Name, live: impl FnOnce(&CatalogueRow) -> Result<BTreeSet<ContentHash>, Refusal>, place: Place) -> Result<Batch, Refusal> {
    let (found, mut row) = need_row(view, pack)?;
    PACK_LIFE.go(row.state, M::DropUpgrade, S::Active)?;
    let up = row.upgrade.clone().ok_or_else(|| Refusal::new(words::UPGRADE_WAITS, format!("the pack {pack} has no upgrade beside its pin")))?;
    let live = live(&row)?;
    row.upgrade = None;
    release_upgrade_bytes(&mut row, &up, &live);
    Ok(write(Some(&found), &mut row, place, false))
}

/// Switch off: its verbs are gone and its jobs stop; its rows stay (DESIGN.md 4.3 item 17). The
/// Gate withdraws the asks of its held acts and drops them with a receipt, and a running try ends
/// at its next safe point (C78).
// CHOICE[C78]: switching a pack off withdraws its asks, drops its held acts with a receipt, and stops its running try at the next safe point.
pub fn switch_off(view: &dyn View, pack: &Name, place: Place) -> Result<Batch, Refusal> {
    let (found, mut row) = need_row(view, pack)?;
    row.state = PACK_LIFE.go(row.state, M::SwitchOff, S::Off)?;
    Ok(write(Some(&found), &mut row, place, true))
}

/// Switch on. Card T13, PK-2: code switched off before its tick (the tick clears the mark of a pack that is off) owes
/// its test run again here, while no verdict is recorded for the hash in force or for the upgrade beside it.
pub fn switch_on(view: &dyn View, pack: &Name, place: Place) -> Result<Batch, Refusal> {
    let (found, mut row) = need_row(view, pack)?;
    row.state = PACK_LIFE.go(row.state, M::SwitchOn, S::Active)?;
    let batch = write(Some(&found), &mut row, place, true);
    Ok(if pins_owed_a_test_run(&row).is_empty() { batch } else { batch.owe(WORK_TEST_RUN, pack.as_str().as_bytes()) })
}

// CHOICE[C61]: a pack's declaration is enough to keep, sync, export and erase its rows, and stays until those rows are gone.
/// Remove. A candidate's row goes, unless it holds bytes rows still in the vault are read by. An active or
/// switched-off pack's verbs and jobs go (the Gate disarms its jobs from the marker); ITS DECLARATION STAYS for as
/// long as rows of its kinds remain (PK-1).
pub fn remove(view: &dyn View, pack: &Name, place: Place) -> Result<Batch, Refusal> {
    remove_given(view, pack, &live_held_for(view, pack)?, place).map(|r| r.batch)
}

/// The removal with the liveness handed in (see [`replace_given`]), and the ports it halts.
pub fn remove_given(view: &dyn View, pack: &Name, live: &BTreeSet<ContentHash>, place: Place) -> Result<crate::removal::Removal, Refusal> {
    let (found, row) = need_row(view, pack)?;
    crate::removal::removal(&found, row, live, place)
}

/// True when a row of a kind any held declaration of this pack declares is still in the vault.
pub fn rows_remain(view: &dyn View, row: &CatalogueRow) -> Result<bool, Refusal> {
    Ok(!live_held(view, row)?.is_empty())
}

/// The held declarations of `row` with a row of one of their kinds in `view`: the facts a removal or a replace judges
/// on, read at the door in the act's own view (PK-1).
pub fn live_held(view: &dyn View, row: &CatalogueRow) -> Result<BTreeSet<ContentHash>, Refusal> {
    let mut live = BTreeSet::new();
    for hash in row.held.keys() {
        if kinds_have_rows(view, &row.declaration(hash)?) {
            live.insert(*hash);
        }
    }
    Ok(live)
}

/// An upgrade that goes (dropped, superseded, or the pack removed) takes its bytes with it, unless rows of a kind they
/// declare remain (`live`, whatever the ancestry: a hash imported into as a candidate and replaced is in no pin's
/// `saw`) or a pin this row chose had the same hash (PK-1). The give its install carried goes with it always.
pub(crate) fn release_upgrade_bytes(row: &mut CatalogueRow, up: &UpgradeCandidate, live: &BTreeSet<ContentHash>) {
    row.gives.remove(&up.pin.hash);
    let chosen = |c: &PinChoice| c.pin.hash == up.pin.hash || c.saw.iter().any(|p| p.hash == up.pin.hash);
    if !live.contains(&up.pin.hash) && !row.choices().any(chosen) {
        row.drop_declaration(&up.pin.hash);
    }
}

/// The facts a removal, a replace or an upgrade's going judges on, for the Gate's door to compute on the WHOLE moment
/// (the snapshot before any narrowing to a body's sight) and hand to the `_given` forms: the held hashes of `pack`'s
/// row with a row of one of their kinds. No row: none.
pub fn live_held_for(view: &dyn View, pack: &Name) -> Result<BTreeSet<ContentHash>, Refusal> {
    match read_row(view, pack)? {
        Some((_, row)) => live_held(view, &row),
        None => Ok(BTreeSet::new()),
    }
}

/// The kinds a pack's rows are read by, one declaration per kind name: each kind by the declaration its rows were
/// written under (PK-1). First the pins in force, the last first ([`CatalogueRow::was_in_force`]): the last counts
/// whether live or not, an older one only while `live` has it (the facts of [`live_held`] or [`live_held_for`]). Then,
/// for a kind name no pin in force declares, a live declaration that never came into force: the rows of such a kind
/// can only have come under it (imported into a candidate), the row's own pin and its upgrade before the rest. So a
/// declaration never in force reads its own rows and never another declaration's. A hash whose bytes are gone is never
/// read. The Gate's table of a removed pack carries these.
pub fn kept_kinds(row: &CatalogueRow, live: &BTreeSet<ContentHash>) -> Result<Vec<KindDecl>, Refusal> {
    let was = row.was_in_force();
    let in_force = was.iter().enumerate().filter(|(at, h)| *at == 0 || live.contains(*h)).map(|(_, h)| *h);
    let never = [Some(row.choice.pin.hash), row.upgrade.as_ref().map(|u| u.pin.hash)].into_iter().flatten().chain(live.iter().copied());
    let never = never.filter(|h| live.contains(h) && !was.contains(h));
    let mut read = BTreeSet::new();
    let mut kinds = Vec::<KindDecl>::new();
    for hash in in_force.chain(never) {
        if !row.held.contains_key(&hash) || !read.insert(hash) {
            continue;
        }
        for kind in row.declaration(&hash)?.kinds {
            if !kinds.iter().any(|k| k.name == kind.name) {
                kinds.push(kind);
            }
        }
    }
    Ok(kinds)
}

/// True when a row of a kind this declaration declares is in the vault.
fn kinds_have_rows(view: &dyn View, decl: &Declaration) -> bool {
    decl.kinds.iter().any(|kind| view.scan(&kind.table, b"").iter().any(|(_, r)| r.kind == kind.name))
}

/// A removed pack's declaration goes, once no rows of its kinds remain (PK-1).
pub fn forget(view: &dyn View, pack: &Name) -> Result<Batch, Refusal> {
    let (found, row) = need_row(view, pack)?;
    PACK_LIFE.go(row.state, M::Forget, S::Absent)?;
    if rows_remain(view, &row)? {
        return Err(Refusal::new(words::ROWS_REMAIN, format!("rows of the kinds of {pack} remain; its declaration stays")));
    }
    let key = row_key(pack);
    Ok(Batch::new().expect(key.clone(), Expected::Version(found.version())).delete(key))
}

// ---------------------------------------------------------------------------------------------
// PK-7: a catalogue row is proved by the owner's install act, which names its hash
// ---------------------------------------------------------------------------------------------

/// The payload of the owner's install or upgrade act (`ACT_INSTALL`): the pin it names.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstallAct {
    pub pin: Pin,
}

/// Checks a catalogue row that arrived against the install act that proves it: the act names the
/// row's pin, and the bytes the row holds for that pin hash to it. The machine that sent the row
/// proves nothing (PK-7). That the act is the owner's, and signed, is the Gate's and Vault's.
pub fn check_proof(row: &CatalogueRow, act: &InstallAct) -> Result<(), Refusal> {
    let not = |why: &str| Err(Refusal::new(words::NOT_PROVED, format!("the catalogue row of {}: {why}", row.name())));
    if row.choice.pin != act.pin {
        return not("the install act names another pin");
    }
    match row.held.get(&act.pin.hash) {
        Some(bytes) if ContentHash::of(bytes) == act.pin.hash => Ok(()),
        Some(_) => not("the bytes it holds do not hash to the pin the act names"),
        None => not("it holds no declaration for the pin the act names"),
    }
}

/// PK-7 where a catalogue row ARRIVES (Replica's catalogue unit, F17): `pins` are the hashes the install acts folded
/// here named for the pack of `key`. The row is proved when it reads as the pack of that key (F18), the pin it chooses
/// is one of them and the bytes it holds for it hash to it ([`check_proof`]), and an upgrade it carries beside it is
/// one of them too. The machine that sent it proves nothing.
pub fn proved_by_installs(key: &RowKey, row: &Row, pins: &BTreeSet<[u8; 32]>) -> bool {
    let Some(c) = read_body(&row.body).filter(|c| row_key(c.name()) == *key) else { return false };
    let named = |pin: &Pin| pins.contains(&pin.hash.0);
    named(&c.choice.pin) && check_proof(&c, &InstallAct { pin: c.choice.pin.clone() }).is_ok() && c.upgrade.as_ref().map_or(true, |u| named(&u.pin))
}

/// True when `current` is a local non-widening auto-land over the Owner-proved catalogue row
/// `saved_proved` under `pins` (PK-7): `saved_proved` is proved by `pins`, `current` has no split
/// pin, `current` saw `saved_proved`'s pin, and [`can_auto_land`] holds between the two
/// hash-verified declarations. An unproved widening upgrade always returns `false`.
pub fn is_non_widening_over_proved(
    key: &RowKey,
    current: &Row,
    saved_proved: &Row,
    pins: &BTreeSet<[u8; 32]>,
) -> bool {
    if !proved_by_installs(key, saved_proved, pins) {
        return false;
    }
    let Some(saved_body) = read_body(&saved_proved.body).filter(|c| row_key(c.name()) == *key) else {
        return false;
    };
    let Some(curr_body) = read_body(&current.body).filter(|c| c.name() == saved_body.name()) else {
        return false;
    };
    if curr_body.is_split() || !curr_body.choice.saw.contains(&saved_body.choice.pin) {
        return false;
    }
    let Ok(base_decl) = saved_body.declaration(&saved_body.choice.pin.hash) else {
        return false;
    };
    let Ok(curr_decl) = curr_body.declaration(&curr_body.choice.pin.hash) else {
        return false;
    };
    base_decl.pin() == saved_body.choice.pin
        && curr_decl.pin() == curr_body.choice.pin
        && can_auto_land(&base_decl, &curr_decl)
}

/// Projects replicated catalogue mutations on a locally auto-landed row `current` (such as
/// `switch_off`, `switch_on`, `remove`, two-step `upgrade`, `drop_upgrade`, or `record_verdict` on
/// a proved upgrade candidate) back onto the Owner-proved base row `saved_proved`, keeping
/// `current.stamp` so peers converge without ever leaking an unproved pin (PK-7).
///
/// Returns `None` when `current` is not a valid non-widening auto-land over `saved_proved`, when
/// `current` carries an unproved upgrade candidate, or when no replicated field changed relative to
/// `saved_proved` (for example, a local test verdict recorded only for the auto-landed pin).
pub fn project_auto_landed_to_proved(
    key: &RowKey,
    current: &Row,
    saved_proved: &Row,
    pins: &BTreeSet<[u8; 32]>,
) -> Option<Row> {
    project_auto_landed_inner(key, None, current, saved_proved, pins)
}

/// Like [`project_auto_landed_to_proved`], with the pre-commit catalogue row `previous` handed in
/// so commits that never dropped a staged upgrade (such as `pack.record_verdict` on the local
/// auto-landed pin, or `pack.switch_off` after an earlier auto-land cleared `upgrade` locally)
/// preserve `saved_proved`'s staged upgrade instead of treating its absence as an Owner drop.
pub fn project_auto_landed_commit(
    key: &RowKey,
    previous: Option<&Row>,
    current: &Row,
    saved_proved: &Row,
    pins: &BTreeSet<[u8; 32]>,
) -> Option<Row> {
    project_auto_landed_inner(key, previous, current, saved_proved, pins)
}

fn project_auto_landed_inner(
    key: &RowKey,
    previous: Option<&Row>,
    current: &Row,
    saved_proved: &Row,
    pins: &BTreeSet<[u8; 32]>,
) -> Option<Row> {
    if !is_non_widening_over_proved(key, current, saved_proved, pins) {
        return None;
    }
    let saved_body = read_body(&saved_proved.body)?;
    let curr_body = read_body(&current.body)?;
    if let Some(up) = &curr_body.upgrade {
        if !pins.contains(&up.pin.hash.0)
            || !curr_body
                .declaration(&up.pin.hash)
                .is_ok_and(|d| d.pin() == up.pin)
        {
            return None;
        }
    }
    let base_hash = saved_body.choice.pin.hash;
    let curr_hash = curr_body.choice.pin.hash;
    let preserve_saved_upgrade = curr_body.state != S::Removed
        && curr_body.upgrade.is_none()
        && saved_body.upgrade.as_ref().is_some_and(|up| {
            match previous.and_then(|r| read_body(&r.body)) {
                Some(b) => {
                    b.upgrade.is_none()
                        || (b.choice.pin != curr_body.choice.pin
                            && up.pin.version <= curr_body.choice.pin.version)
                }
                None => up.pin.version <= curr_body.choice.pin.version,
            }
        });
    let upgrade = if preserve_saved_upgrade {
        saved_body.upgrade.clone()
    } else {
        curr_body.upgrade.clone()
    };
    let verdict = if curr_body.verdict.is_some_and(|v| v.hash == base_hash) {
        curr_body.verdict
    } else {
        saved_body.verdict
    };
    let mut held = BTreeMap::new();
    for (hash, bytes) in &curr_body.held {
        if *hash == base_hash || pins.contains(&hash.0) || saved_body.held.contains_key(hash) {
            held.insert(*hash, bytes.clone());
        }
    }
    if let Some(bytes) = saved_body.held.get(&base_hash) {
        held.entry(base_hash).or_insert_with(|| bytes.clone());
    }
    if preserve_saved_upgrade
        && let Some(up) = &saved_body.upgrade
        && let Some(bytes) = saved_body.held.get(&up.pin.hash)
    {
        held.entry(up.pin.hash).or_insert_with(|| bytes.clone());
    }
    let mut gives: BTreeMap<ContentHash, CarriedGive> = curr_body
        .gives
        .iter()
        .filter(|(hash, _)| held.contains_key(hash))
        .map(|(hash, give)| (*hash, give.clone()))
        .collect();
    if curr_body.state != S::Removed {
        if let Some(give) = saved_body.gives.get(&base_hash) {
            gives.entry(base_hash).or_insert_with(|| give.clone());
        }
        if preserve_saved_upgrade
            && let Some(up) = &saved_body.upgrade
            && let Some(give) = saved_body.gives.get(&up.pin.hash)
        {
            gives.entry(up.pin.hash).or_insert_with(|| give.clone());
        }
    }
    let came_with: BTreeMap<Id, ContentHash> = curr_body
        .came_with
        .iter()
        .map(|(id, hash)| (*id, if *hash == curr_hash { base_hash } else { *hash }))
        .collect();
    let replicated_changed = curr_body.state != saved_body.state
        || upgrade != saved_body.upgrade
        || verdict != saved_body.verdict
        || held != saved_body.held
        || gives != saved_body.gives
        || came_with != saved_body.came_with;
    if !replicated_changed {
        return None;
    }
    let fills_since = if curr_body.state == S::Removed {
        BTreeMap::new()
    } else {
        saved_body
            .fills_since
            .iter()
            .map(|(port, since)| {
                let resolved = match *since {
                    FillsSince::ThisWrite => FillsSince::At {
                        when: saved_proved.stamp.when,
                        machine: saved_proved.stamp.machine,
                    },
                    other => other,
                };
                (port.clone(), resolved)
            })
            .collect()
    };
    let projected = CatalogueRow {
        choice: saved_body.choice,
        apart: saved_body.apart,
        held,
        state: curr_body.state,
        verdict,
        upgrade,
        gives,
        came_with,
        in_force: saved_body.in_force,
        fills_since,
        extra_apart: saved_body.extra_apart,
    };
    let body = postcard::to_allocvec(&projected).ok()?;
    let row = Row::new(current.kind.clone(), current.place, current.stamp, body)
        .with_readers(current.readers.clone());
    proved_by_installs(key, &row, pins).then_some(row)
}

/// Applies an arriving Owner-proved catalogue update (`arriving`, at the same Owner-proved pin as
/// `previous_proved`, with no split pin) onto a machine's locally auto-landed row `local`, keeping
/// `local`'s auto-landed pin while adopting `arriving`'s replicated state, upgrade candidate, gives
/// and PK-6 Grant mapping.
pub fn apply_proved_to_auto_landed(
    local: &CatalogueRow,
    local_stamp: Stamp,
    arriving: &CatalogueRow,
    previous_proved: &CatalogueRow,
) -> Option<CatalogueRow> {
    if local.name() != arriving.name()
        || local.name() != previous_proved.name()
        || local.is_split()
        || arriving.is_split()
        || arriving.choice.pin != previous_proved.choice.pin
    {
        return None;
    }
    let local_hash = local.choice.pin.hash;
    let base_hash = arriving.choice.pin.hash;
    let local_pin_bytes = local.held.get(&local_hash)?.clone();
    let mut saw = local.choice.saw.clone();
    saw.extend(arriving.choice.saw.iter().cloned());
    saw.remove(&local.choice.pin);
    let choice = PinChoice {
        pin: local.choice.pin.clone(),
        saw,
    };
    let mut held = arriving.held.clone();
    held.insert(local_hash, local_pin_bytes);
    for hash in local
        .in_force
        .iter()
        .copied()
        .chain(local.choice.saw.iter().map(|p| p.hash))
    {
        if let Some(bytes) = local.held.get(&hash) {
            held.entry(hash).or_insert_with(|| bytes.clone());
        }
    }
    let mut gives = arriving.gives.clone();
    gives.remove(&local_hash);
    gives.remove(&base_hash);
    let came_with: BTreeMap<Id, ContentHash> = arriving
        .came_with
        .iter()
        .map(|(id, hash)| (*id, if *hash == base_hash { local_hash } else { *hash }))
        .collect();
    let mut in_force = local.in_force.clone();
    if arriving.state == S::Active {
        in_force.retain(|h| *h != local_hash);
        in_force.push(local_hash);
    }
    let mut fills_since = if arriving.state == S::Removed {
        BTreeMap::new()
    } else {
        local
            .fills_since
            .iter()
            .map(|(port, since)| {
                let resolved = match *since {
                    FillsSince::ThisWrite => FillsSince::At {
                        when: local_stamp.when,
                        machine: local_stamp.machine,
                    },
                    other => other,
                };
                (port.clone(), resolved)
            })
            .collect()
    };
    if arriving.state == S::Active
        && let Ok(decl) = local.declaration(&local_hash)
    {
        for port in decl.ports_filled {
            fills_since.entry(port).or_insert(FillsSince::ThisWrite);
        }
    }
    Some(CatalogueRow {
        choice,
        apart: None,
        held,
        state: arriving.state,
        verdict: local.verdict,
        upgrade: arriving.upgrade.clone(),
        gives,
        came_with,
        in_force,
        fills_since,
        extra_apart: Vec::new(),
    })
}

/// Outcome of C76-merging two Owner-proved catalogue rows ([`merge_catalogue_rows`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CatalogueMerge {
    /// The local row already stands as the C76 join.
    KeepLocal,
    /// The arriving row stands verbatim as the C76 join.
    TakeArriving,
    /// Neither side stands verbatim (for example, concurrent branches entered or updated a split
    /// pin, or `saw` histories joined): write this canonical row, stamp included.
    Merged(Row),
}

fn catalogue_choices(row: &CatalogueRow) -> Vec<PinChoice> {
    row.choices().cloned().collect()
}

fn later_catalogue(
    a_row: &Row,
    a_body: &CatalogueRow,
    b_row: &Row,
    b_body: &CatalogueRow,
) -> Ordering {
    let key = |row: &Row, body: &CatalogueRow| {
        let saw_total = body.choices().map(|c| c.saw.len()).sum::<usize>();
        (
            row.stamp.when,
            row.stamp.machine,
            body.apart.is_some(),
            body.extra_apart.len(),
            saw_total,
            body.held.len(),
            body.choice.pin.version,
            body.choice.pin.hash,
            row.version(),
        )
    };
    key(a_row, a_body).cmp(&key(b_row, b_body))
}

fn build_merged_catalogue_row(
    (primary_row, primary_body): (&Row, &CatalogueRow),
    (other_row, other_body): (&Row, &CatalogueRow),
    mut survivors: Vec<PinChoice>,
    stamp_row: &Row,
) -> Option<Row> {
    let mut held = other_body.held.clone();
    held.extend(primary_body.held.iter().map(|(h, b)| (*h, b.clone())));
    let gives = if primary_body.state == S::Removed {
        BTreeMap::new()
    } else {
        let mut g = other_body.gives.clone();
        g.extend(primary_body.gives.iter().map(|(h, v)| (*h, v.clone())));
        g.retain(|h, _| held.contains_key(h));
        g
    };
    let mut came_with = other_body.came_with.clone();
    came_with.extend(primary_body.came_with.iter().map(|(id, h)| (*id, *h)));
    let mut in_force = Vec::new();
    for hash in other_body
        .in_force
        .iter()
        .chain(primary_body.in_force.iter())
        .copied()
    {
        if held.contains_key(&hash) {
            in_force.retain(|h| *h != hash);
            in_force.push(hash);
        }
    }
    if survivors.len() > 2 {
        // Concurrent installs have no relative chronology. Order just those hashes by pin,
        // not by which pair met first; leave the earlier history in its original order.
        let rank: BTreeMap<_, _> = survivors
            .iter()
            .enumerate()
            .map(|(i, c)| (c.pin.hash, i))
            .collect();
        in_force.sort_by_key(|h| rank.get(h).copied());
    }
    let fills_since = if primary_body.state == S::Removed {
        BTreeMap::new()
    } else {
        let mut earliest: BTreeMap<Name, (core_rows::scope::Moment, Id)> = BTreeMap::new();
        for (row, body) in [(other_row, other_body), (primary_row, primary_body)] {
            for (port, since) in &body.fills_since {
                let at = match *since {
                    FillsSince::ThisWrite => (row.stamp.when, row.stamp.machine),
                    FillsSince::At { when, machine } => (when, machine),
                };
                earliest
                    .entry(port.clone())
                    .and_modify(|cur| {
                        if at < *cur {
                            *cur = at;
                        }
                    })
                    .or_insert(at);
            }
        }
        earliest
            .into_iter()
            .map(|(port, (when, machine))| (port, FillsSince::At { when, machine }))
            .collect()
    };
    // The pool is in ascending pin order. Store all survivors, greatest first.
    let choice = survivors.pop()?;
    let apart = survivors.pop();
    survivors.reverse();
    let mut merged = CatalogueRow {
        choice,
        apart,
        held,
        state: primary_body.state,
        verdict: primary_body.verdict,
        upgrade: primary_body.upgrade.clone(),
        gives,
        came_with,
        in_force,
        fills_since,
        extra_apart: survivors,
    };
    if let Some(pin) = merged.pin_in_force() {
        merged.verdict = primary_body
            .verdict
            .filter(|v| v.hash == pin.hash)
            .or_else(|| other_body.verdict.filter(|v| v.hash == pin.hash))
            .or(primary_body.verdict);
    }
    let body = postcard::to_allocvec(&merged).ok()?;
    let readers = core_rows::readers::Readers::meet_fields(
        primary_row.readers.as_ref(),
        other_row.readers.as_ref(),
    );
    Some(
        Row::new(stamp_row.kind.clone(), stamp_row.place, stamp_row.stamp, body)
            .with_readers(readers),
    )
}

/// Commutative, idempotent, absorptive C76 merge of two Owner-proved catalogue rows:
/// - pools all choices from both rows, closes `saw` transitively, and keeps every causally
///   maximal (undominated) choice;
/// - drops `apart` only when a single choice causally saw every other branch;
/// - while two or more concurrent branches remain, `pin_in_force()` keeps their common
///   ancestor (or `None`) and never activates an unseen branch.
pub fn merge_catalogue_rows(local_row: &Row, arriving_row: &Row) -> Option<CatalogueMerge> {
    if local_row == arriving_row {
        return Some(CatalogueMerge::KeepLocal);
    }
    let local = read_body(&local_row.body)?;
    let arriving = read_body(&arriving_row.body)?;
    if local.name() != arriving.name() {
        return None;
    }

    let mut by_pin: BTreeMap<(Version, ContentHash), PinChoice> = BTreeMap::new();
    for c in catalogue_choices(&local)
        .into_iter()
        .chain(catalogue_choices(&arriving))
    {
        let key = (c.pin.version, c.pin.hash);
        by_pin
            .entry(key)
            .and_modify(|existing| {
                existing.saw.extend(c.saw.iter().cloned());
                existing.saw.remove(&existing.pin);
            })
            .or_insert_with(|| {
                let mut saw = c.saw;
                saw.remove(&c.pin);
                PinChoice { pin: c.pin, saw }
            });
    }

    // Close `saw` transitively over the pooled choices.
    loop {
        let snapshot: Vec<PinChoice> = by_pin.values().cloned().collect();
        let mut grew = false;
        for entry in by_pin.values_mut() {
            for other in &snapshot {
                if other.pin != entry.pin && entry.saw.contains(&other.pin) {
                    let before = entry.saw.len();
                    entry.saw.extend(other.saw.iter().cloned());
                    entry.saw.remove(&entry.pin);
                    if entry.saw.len() > before {
                        grew = true;
                    }
                }
            }
        }
        if !grew {
            break;
        }
    }

    let pooled: Vec<PinChoice> = by_pin.into_values().collect();
    let survivors: Vec<PinChoice> = pooled
        .iter()
        .filter(|candidate| {
            !pooled.iter().any(|other| {
                other.pin != candidate.pin
                    && other.saw.contains(&candidate.pin)
                    && !candidate.saw.contains(&other.pin)
            })
        })
        .cloned()
        .collect();

    let arriving_later =
        later_catalogue(local_row, &local, arriving_row, &arriving) == Ordering::Less;
    let (later_row, later_body, earlier_row, earlier_body) = if arriving_later {
        (arriving_row, &arriving, local_row, &local)
    } else {
        (local_row, &local, arriving_row, &arriving)
    };

    let mut primary = (later_row, later_body);
    let mut other = (earlier_row, earlier_body);
    if let [sole] = survivors.as_slice() {
        let local_dominates = !local.is_split()
            && local.choice.pin == sole.pin
            && (arriving.is_split() || arriving.choice.pin != sole.pin);
        let arriving_dominates = !arriving.is_split()
            && arriving.choice.pin == sole.pin
            && (local.is_split() || local.choice.pin != sole.pin);
        if local_dominates {
            if local.choice.saw == sole.saw {
                return Some(CatalogueMerge::KeepLocal);
            }
            primary = (local_row, &local);
            other = (arriving_row, &arriving);
        } else if arriving_dominates {
            if arriving.choice.saw == sole.saw {
                return Some(CatalogueMerge::TakeArriving);
            }
            primary = (arriving_row, &arriving);
            other = (local_row, &local);
        } else if !later_body.is_split() && later_body.choice == *sole {
            return Some(if arriving_later {
                CatalogueMerge::TakeArriving
            } else {
                CatalogueMerge::KeepLocal
            });
        }
    }
    let merged_row = build_merged_catalogue_row(primary, other, survivors, later_row)?;

    if merged_row == *local_row {
        Some(CatalogueMerge::KeepLocal)
    } else if merged_row == *arriving_row {
        Some(CatalogueMerge::TakeArriving)
    } else {
        Some(CatalogueMerge::Merged(merged_row))
    }
}

#[cfg(test)]
mod auto_land_tests;
#[cfg(test)]
mod given_tests;
#[cfg(test)]
mod hold_tests;
#[cfg(test)]
mod one_hash_tests;
#[cfg(test)]
mod version_hash_row_tests;
#[cfg(test)]
mod kept_kinds_tests;
#[cfg(test)]
mod in_force_tests;
#[cfg(test)]
mod read_body_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod written_under_tests;
