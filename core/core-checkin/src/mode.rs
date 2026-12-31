// PORTED FROM crates/oneiron-records/src/check_in/mode.rs @ fc850abbb26 (the brief's COPY: the meet is core_scope's, see NOTES.md mode-copy)
//! The three modes and the rows that say which holds (ARCH-0082 `#modes-title`,
//! `#composing-title`, `#changing-title`, `#role-defaults-title`, `#bypass-grant-row`).
//!
//! Where the rows are kept: rows of Check-in's own (`checkin.mode_row`), not keys of
//! `core_setting`. The strictest of two modes is defined (see [`Mode::to_value`]); what Setting
//! cannot carry is the rest of the page's rule, said in `NOTES.md` under the first trial point.
// TRIAL[checkin-1]: the page keeps the check_in rows as one Setting; built as Check-in's own rows, because Setting's read cannot hold a mode per role, a row at a thread, an Owner's loosening below the vault, or who wrote the row.

use crate::act::{Act, Actor, GuardedEffect, Undo, classes, effects};
use crate::words;
use core_decls::grant::roles;
use core_grant::{Reach, ReachRule};
use core_people::{PersonId, PersonKind};
use core_base::register::{Name, Refusal};
use core_scope::stricter::{Ranked, StrictEnd, stricter, strictest};
use core_rows::scope::Place;
use core_scope::ParentChain;
use core_decls::setting::Value;
use core_rows::store::{Batch, Draft, Expected, RowKey, View};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// The three modes (ARCH-0082 `#modes-title`). Declared from the least strict to the strictest:
/// "AlwaysAsk beats AskWhenUnsure beats NeverAsk".
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Mode {
    /// The act goes, with a receipt and an undo where one exists.
    NeverAsk,
    /// A decision-model check runs. Sure: go. Unsure, refusal or error: ask.
    AskWhenUnsure,
    /// The act waits for a proof from the ladder.
    AlwaysAsk,
}

impl Ranked for Mode {
    const STRICT_END: StrictEnd = StrictEnd::High;
}

impl Mode {
    /// A mode as a Setting value: an `Int` whose larger is stricter, so a key of
    /// `CompareRule::LargerIsStricter` meets two modes at the stricter.
    pub fn to_value(self) -> Value {
        Value::Int(self as i64)
    }
    /// Anything else is unreadable, which counts as AlwaysAsk where it is read.
    pub fn from_value(value: &Value) -> Option<Mode> {
        match value.as_int()? {
            0 => Some(Mode::NeverAsk),
            1 => Some(Mode::AskWhenUnsure),
            2 => Some(Mode::AlwaysAsk),
            _ => None,
        }
    }
}

core_base::typed_id!(
    /// The id of one mode row.
    pub ModeRowId, "checkin.mode_row"
);

/// What a row is about: an act class, or a declared effect (then every act that reaches the
/// effect meets it, whatever its class).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Subject {
    Class(Name),
    Effect(Name),
}

/// Whom a row applies to.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Whom {
    Everyone,
    Role(Name),
    Person(PersonId),
}

/// Who wrote a row, which fixes how it composes (ARCH-0082 `#changing-title`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Author {
    /// A policy holder (an Owner, or an Admin or Delegate whose Grant names the policy power).
    /// At the vault, about a class, its row takes the place of the role's default; anywhere else it
    /// narrows.
    PolicyHolder(PersonId),
    /// The actor itself, tightening its own row: it only narrows.
    Itself(PersonId),
    /// The parent or grantor, narrowing a child's row: it only narrows.
    Parent(PersonId),
    /// The Owner's explicit row at one project or one thread (the bypass grant): it may loosen,
    /// a guarded act too, but never at the vault.
    OwnerLoosening(PersonId),
    /// "Stop asking writes a rung 0 row with a bound": a standing row from an answer. It is not
    /// part of the mode; it is rung 0 of the ladder (nobody is asked), and never on the floor.
    StopAsking(PersonId),
}

impl Author {
    pub fn person(&self) -> PersonId {
        match self {
            Author::PolicyHolder(p)
            | Author::Itself(p)
            | Author::Parent(p)
            | Author::OwnerLoosening(p)
            | Author::StopAsking(p) => *p,
        }
    }
    /// The same kind of author, another person.
    pub fn with_person(self, p: PersonId) -> Author {
        match self {
            Author::PolicyHolder(_) => Author::PolicyHolder(p),
            Author::Itself(_) => Author::Itself(p),
            Author::Parent(_) => Author::Parent(p),
            Author::OwnerLoosening(_) => Author::OwnerLoosening(p),
            Author::StopAsking(_) => Author::StopAsking(p),
        }
    }
}

/// One mode row: for a subject, at a place, for whom, which mode holds; and who wrote it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModeRow {
    pub id: ModeRowId,
    pub about: Subject,
    // OPEN[C-07]: a row "at the vault" is `Reach::Vault` because a Place names one world; if a vault is one world, it becomes that world's Place.
    pub at: Reach,
    pub whom: Whom,
    pub mode: Mode,
    pub author: Author,
}

impl ModeRow {
    fn about_act(&self, act: &Act, actor: PersonKind) -> bool {
        match &self.about {
            Subject::Class(c) => c == &act.class,
            Subject::Effect(e) => act.reaches.contains(e) && GuardedEffect::of_name(e).is_none_or(|g| act.guarded(actor).contains(&g)),
        }
    }
    fn for_actor(&self, actor: &Actor) -> bool {
        match &self.whom {
            Whom::Everyone => true,
            Whom::Role(r) => actor.role.as_ref() == Some(r),
            Whom::Person(p) => *p == actor.person,
        }
    }
    /// True when this row applies to `act` by `actor`, the act's place reached through `chain`.
    pub fn applies(&self, act: &Act, actor: &Actor, chain: &ParentChain) -> bool {
        self.about_act(act, actor.kind) && self.for_actor(actor) && self.at.reaches(&act.reach, chain)
    }
}

/// The table and the kind of the mode rows.
pub const TABLE_MODE_ROW: Name = Name::new("checkin.mode_row");
pub const KIND_MODE_ROW: Name = Name::new("checkin.mode_row");

pub fn mode_row_key(id: ModeRowId) -> RowKey {
    RowKey::by_id(TABLE_MODE_ROW, id.0)
}

/// The rows as read from a view, with the count of rows that could not be read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModeRows {
    pub rows: Vec<ModeRow>,
    pub unreadable: usize,
}

pub fn read_mode_rows(view: &dyn View) -> ModeRows {
    let mut out = ModeRows::default();
    for (_, row) in view.scan(&TABLE_MODE_ROW, &[]) {
        match row.read::<ModeRow>() {
            Some(r) => out.rows.push(r),
            None => out.unreadable += 1,
        }
    }
    out
}

/// CK23 for the mode rows, a part of [`crate::erase_person`]. A row written for the erased person
/// alone speaks for nobody now and is deleted. A row the person wrote about others is a decision that
/// stays: it is written again under a stand-in author, made from what the row is about and a count
/// and never from the person (so two rows of one erased person are not linked), and the row under the
/// person's id is deleted.
// TRIAL[checkin-30]: no page says what becomes of a row whose author is erased; built: the decision stays under a stand-in author, an erased Owner's loosening too (any Owner clears it).
pub(crate) fn erase_person_from_rows(view: &dyn View, person: PersonId) -> Batch {
    let stand_in = |parts: &[&[u8]]| PersonId(core_base::fingerprint::Id::of(crate::ask::PURPOSE_ERASED, parts));
    let mut batch = Batch::new();
    for (_, stored) in view.scan(&TABLE_MODE_ROW, &[]) {
        let Some(row) = stored.read::<ModeRow>() else { continue };
        let for_the_person = row.whom == Whom::Person(person);
        if !for_the_person && row.author.person() != person {
            continue;
        }
        batch = batch.and(row_write(view, &RowChange::Clear(row.id), stored.place));
        if for_the_person {
            continue;
        }
        let parts = postcard::to_allocvec(&(&row.about, &row.at, &row.whom, row.author.with_person(stand_in(&[]))))
            .expect("a mode row's parts encode");
        let again = (0u32..)
            .map(|n| {
                let author = row.author.with_person(stand_in(&[&parts, &n.to_le_bytes()]));
                ModeRow { id: mode_row_id(&row.about, &row.at, &row.whom, &author), author, ..row.clone() }
            })
            .find(|r| view.get(&mode_row_key(r.id)).is_none())
            .expect("a free stand-in exists");
        batch = batch.and(row_write(view, &RowChange::Put(again), stored.place));
    }
    batch
}

/// The role's shipped default mode per act class (ARCH-0082 `#role-defaults-title`). Cells that
/// say "propose" or "—" are a missing power, Grant's answer, and have no mode here; "own" (the
/// Owner on a guarded act) is the Owner's own proof, decided in [`crate::decide`].
#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct RoleDefaults {
    cells: BTreeMap<(Name, Name), Mode>,
}

impl RoleDefaults {
    pub fn get(&self, class: &Name, role: &Name) -> Option<Mode> {
        self.cells.get(&(class.clone(), role.clone())).copied()
    }
    pub fn set(&mut self, class: Name, role: Name, mode: Mode) {
        self.cells.insert((class, role), mode);
    }
}

/// The shipped defaults, read cell by cell from the page's table.
pub fn shipped_role_defaults() -> RoleDefaults {
    use Mode::*;
    use classes as c;
    use roles as r;
    let mut d = RoleDefaults::default();
    let rows: &[(Name, &[(Name, Mode)])] = &[
        (
            c::REVERSIBLE_WORK,
            &[(r::OWNER, NeverAsk), (r::DEPUTY, NeverAsk), (r::ADMIN, NeverAsk), (r::STEWARD, NeverAsk), (r::MEMBER, NeverAsk), (r::DELEGATE, NeverAsk)],
        ),
        (c::SPEND_ABOVE_CAP, &[(r::OWNER, NeverAsk), (r::DEPUTY, AskWhenUnsure)]),
        (
            c::OUTBOUND_SEND,
            &[(r::OWNER, NeverAsk), (r::DEPUTY, AskWhenUnsure), (r::ADMIN, AlwaysAsk), (r::MEMBER, AlwaysAsk), (r::DELEGATE, AlwaysAsk)],
        ),
        (c::MEMBER_ADD, &[(r::OWNER, NeverAsk), (r::DEPUTY, AskWhenUnsure), (r::ADMIN, NeverAsk)]),
        (c::MEMBER_REMOVE, &[(r::OWNER, NeverAsk), (r::DEPUTY, AlwaysAsk), (r::ADMIN, NeverAsk)]),
        (c::LEGAL_SEND, &[(r::OWNER, NeverAsk), (r::DEPUTY, AskWhenUnsure), (r::DELEGATE, AlwaysAsk)]),
        (c::SIGN_AS_VAULT, &[(r::DEPUTY, AlwaysAsk)]),
        (c::BILLING, &[(r::OWNER, NeverAsk), (r::DEPUTY, AskWhenUnsure)]),
        (
            c::DELETE_ITEMS,
            &[(r::OWNER, NeverAsk), (r::DEPUTY, AskWhenUnsure), (r::ADMIN, NeverAsk), (r::STEWARD, NeverAsk), (r::MEMBER, NeverAsk), (r::DELEGATE, NeverAsk)],
        ),
        (c::VAULT_DELETE, &[(r::DEPUTY, AlwaysAsk)]),
        (c::ERASE, &[(r::DEPUTY, AlwaysAsk)]),
        (c::OWNERSHIP_TRANSFER, &[(r::DEPUTY, AlwaysAsk)]),
        (
            c::WIDEN_OTHERS_GRANT,
            &[(r::OWNER, NeverAsk), (r::DEPUTY, AskWhenUnsure), (r::ADMIN, NeverAsk), (r::STEWARD, NeverAsk), (r::MEMBER, NeverAsk)],
        ),
    ];
    for (class, cells) in rows {
        for (role, mode) in *cells {
            d.set(class.clone(), role.clone(), *mode);
        }
    }
    d
}

/// Where the starting value of the composition came from, for the receipt ("With no row, the
/// role's shipped default decides, and the receipt says so").
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Start {
    VaultRow(Vec<ModeRowId>),
    RoleDefault,
    /// No cell for this class and role, and no default below that lets the act go: it counts as AlwaysAsk.
    NoDefault,
    /// The pack's standing Grant covers its job's reversible work: NeverAsk by default (card T13).
    StandingGrant,
    /// A person with no cell (no role, or a role the table does not name) does ordinary reversible work of their own:
    /// NeverAsk by default, as for every role of the shipped table. After the older variants, which keep their numbers
    /// in a stored form.
    ReversibleWork,
}

/// The mode, loosening rows, and floor flag composed with [`GuardedEffect::WorldWideningByAgent`]
/// excluded from the non-Owner guard floor (preserving every other guard, default, vault row,
/// narrowing row, class loosening row, and unreadable-row rule).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WithoutWidening {
    pub mode: Mode,
    pub bypassed_by: Vec<ModeRowId>,
    pub floor: bool,
}

/// The mode in force for one act by one actor, and why.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModeInForce {
    pub mode: Mode,
    pub start: Start,
    pub narrowed_by: Vec<ModeRowId>,
    /// The Owner's loosening rows the act goes under: "Every act under it is receipted as bypassed".
    pub bypassed_by: Vec<ModeRowId>,
    /// True when a guarded effect made it AlwaysAsk.
    pub floor: bool,
    /// True when an unreadable row made it AlwaysAsk.
    pub unreadable: bool,
    /// Present when [`GuardedEffect::WorldWideningByAgent`] participated in the non-Owner floor
    /// during composition: carries the mode, loosening rows, and floor flag composed without that
    /// single guard, so [`crate::decide::decide_with_guards`] can lift ONLY the widening floor
    /// without losing the act's composed mode or rows.
    #[serde(default)]
    pub without_widening: Option<WithoutWidening>,
}

/// The ONE composition (ARCH-0082 `#composing-title`): the role's default; explicit rows from
/// the vault down to the thread, nested narrowing; a parent's narrowing; the strictest wins; an
/// unreadable row counts as AlwaysAsk. Then the floor: a guarded effect is AlwaysAsk for every role
/// but Owner, unless an Owner's explicit row at one project or one thread covers it.
///
/// A person whose role has no cell, or who has no role (an agent let in and given its powers by name), starts at
/// NeverAsk for ordinary reversible work inside the vault, as every role of the shipped table does, and at AlwaysAsk
/// for everything else. It is a default like a role's: one row makes it ask.
///
/// The power is judged before this (CK-7) and is not read here.
pub fn mode_in_force(rows: &ModeRows, defaults: &RoleDefaults, act: &Act, actor: &Actor, chain: &ParentChain) -> ModeInForce {
    compose_with_off(rows, defaults, act, actor, chain, NoCell::OwnReversibleWork, &BTreeSet::new())
}

/// [`mode_in_force`] with the guard switches in `off` taken into account: when `off` contains
/// [`GuardedEffect::WorldWideningByAgent`], only that guard is excluded from the non-Owner floor
/// while every other guard, default, vault row, narrowing row, class loosening row, and unreadable
/// row still holds.
pub fn mode_in_force_with_guards_off(
    rows: &ModeRows,
    defaults: &RoleDefaults,
    act: &Act,
    actor: &Actor,
    chain: &ParentChain,
    off: &BTreeSet<GuardedEffect>,
) -> ModeInForce {
    compose_with_off(rows, defaults, act, actor, chain, NoCell::OwnReversibleWork, off)
}

/// [`mode_in_force`] where only a row or a cell of the role table lets an act go, and whoever has neither starts at
/// AlwaysAsk for everything. The default of a person's own reversible work speaks for no one else: not for a machine,
/// nor for a pack outside its own standing Grant (the Gate hands each as an agent with no role), nor for a person who
/// would answer the ask of another ([`crate::ladder::may_answer`]). Nor does it speak for an act that reaches an
/// effect a pack declares guarded: Check-in knows the core's guarded effects alone (checkin-14), so the Gate says.
pub fn mode_in_force_by_row_or_role(rows: &ModeRows, defaults: &RoleDefaults, act: &Act, actor: &Actor, chain: &ParentChain) -> ModeInForce {
    compose_with_off(rows, defaults, act, actor, chain, NoCell::Nothing, &BTreeSet::new())
}

/// [`mode_in_force_by_row_or_role`] with the guard switches in `off` taken into account.
pub fn mode_in_force_by_row_or_role_with_guards_off(
    rows: &ModeRows,
    defaults: &RoleDefaults,
    act: &Act,
    actor: &Actor,
    chain: &ParentChain,
    off: &BTreeSet<GuardedEffect>,
) -> ModeInForce {
    compose_with_off(rows, defaults, act, actor, chain, NoCell::Nothing, off)
}

/// [`mode_in_force`] for an act a pack does under its own standing Grant: a firing of its own job, or its entry
/// hearing the outcome of its own send (card T13: "A job under the pack's Grant does reversible work with no ask,
/// and tells"; ruling B50: "Where a standing Grant covers it, it acts at once"). A pack has no role, so no cell of
/// the role table speaks for it; for its reversible work ([`standing_grant_covers`]) the composition starts at
/// NeverAsk in place of "no default". It is a default like a role's: a policy holder's row at the vault takes its
/// place, every narrowing row narrows it, and the floor of a guarded effect stands above it. Every other act of
/// the pack starts at "no default", which is AlwaysAsk.
pub fn mode_in_force_under_standing_grant(rows: &ModeRows, defaults: &RoleDefaults, act: &Act, actor: &Actor, chain: &ParentChain) -> ModeInForce {
    compose_with_off(rows, defaults, act, actor, chain, NoCell::StandingGrant, &BTreeSet::new())
}

/// [`mode_in_force_under_standing_grant`] with the guard switches in `off` taken into account.
pub fn mode_in_force_under_standing_grant_with_guards_off(
    rows: &ModeRows,
    defaults: &RoleDefaults,
    act: &Act,
    actor: &Actor,
    chain: &ParentChain,
    off: &BTreeSet<GuardedEffect>,
) -> ModeInForce {
    compose_with_off(rows, defaults, act, actor, chain, NoCell::StandingGrant, off)
}

/// The work a pack's standing Grant covers with no ask: the class reversible work, or the class of an entry only
/// the core calls (the entry that hears is judged here as a job's verb is), reaching no guarded effect, of
/// a verb that does not say itself that its work is one-way. A verb that names no way back is covered, as it is for
/// a Member under the role's default: "an unstated undo holds on silence" (DESIGN.md 3.7) says what silence does to
/// an ask, not whether one is opened. A send, a guarded act, and a verb declared one-way (whatever its class) are
/// not reversible work.
pub fn standing_grant_covers(act: &Act, actor: &Actor) -> bool {
    [classes::REVERSIBLE_WORK, classes::STANDING_GRANT_WORK].contains(&act.class) && !matches!(act.undo, Undo::OneWay | Undo::OneWayOnceSent) && act.guarded(actor.kind).is_empty()
}

/// Ordinary reversible work inside the vault: the class reversible work, reaching no guarded effect, of a verb that
/// does not say itself that its work is one-way. The work a pack's standing Grant covers ([`standing_grant_covers`])
/// but for the class only the core calls, which no person's call has.
fn is_ordinary_reversible_work(act: &Act, actor: &Actor) -> bool {
    act.class == classes::REVERSIBLE_WORK && standing_grant_covers(act, actor)
}

/// What goes with no ask where no row and no cell of the role table speaks.
#[derive(Clone, Copy, PartialEq, Eq)]
enum NoCell {
    /// A person's own ordinary reversible work ([`is_ordinary_reversible_work`]).
    OwnReversibleWork,
    /// What a pack's standing Grant covers ([`standing_grant_covers`]).
    StandingGrant,
    Nothing,
}

fn apply_floor_and_loosening(
    active_guarded: &BTreeSet<GuardedEffect>,
    actor_is_owner: bool,
    base_mode: Mode,
    own_narrowing: Option<Mode>,
    loosening: &[&ModeRow],
    unreadable: bool,
) -> (Mode, Vec<ModeRowId>, bool) {
    let mut mode = base_mode;
    let mut floor = false;
    let mut bypassed_by = Vec::new();
    if !active_guarded.is_empty() && !actor_is_owner {
        // Every active guarded effect the act reaches must be covered by an Owner's row about it.
        let covering: Option<Vec<&ModeRow>> = active_guarded
            .iter()
            .map(|g| {
                let name = g.name();
                let rows: Vec<&ModeRow> = loosening
                    .iter()
                    .copied()
                    .filter(|r| r.about == Subject::Effect(name.clone()))
                    .collect();
                (!rows.is_empty()).then_some(rows)
            })
            .collect::<Option<Vec<Vec<&ModeRow>>>>()
            .map(|v| v.into_iter().flatten().collect());
        match covering {
            Some(rows) => {
                let loose = strictest(rows.iter().map(|r| r.mode)).unwrap_or(Mode::AlwaysAsk);
                mode = own_narrowing.map_or(loose, |n| stricter(loose, n));
                bypassed_by = rows.iter().map(|r| r.id).collect();
            }
            None => {
                mode = Mode::AlwaysAsk;
                floor = true;
            }
        }
    } else {
        let class_rows: Vec<&ModeRow> = loosening
            .iter()
            .copied()
            .filter(|r| matches!(r.about, Subject::Class(_)))
            .collect();
        if let Some(loose) = strictest(class_rows.iter().map(|r| r.mode)) {
            mode = own_narrowing.map_or(loose, |n| stricter(loose, n));
            bypassed_by = class_rows.iter().map(|r| r.id).collect();
        }
    }
    if unreadable {
        mode = Mode::AlwaysAsk;
    }
    (mode, bypassed_by, floor)
}

fn compose_with_off(
    rows: &ModeRows,
    defaults: &RoleDefaults,
    act: &Act,
    actor: &Actor,
    chain: &ParentChain,
    no_cell: NoCell,
    off: &BTreeSet<GuardedEffect>,
) -> ModeInForce {
    let applying: Vec<&ModeRow> = rows.rows.iter().filter(|r| r.applies(act, actor, chain)).collect();

    let vault_rows: Vec<&ModeRow> = applying
        .iter()
        .copied()
        .filter(|r| matches!(r.author, Author::PolicyHolder(_)) && r.at == Reach::Vault && matches!(r.about, Subject::Class(_)))
        .collect();
    let (start_mode, start) = match strictest(vault_rows.iter().map(|r| r.mode)) {
        Some(m) => (m, Start::VaultRow(vault_rows.iter().map(|r| r.id).collect())),
        None => match actor.role.as_ref().and_then(|role| defaults.get(&act.class, role)) {
            Some(m) => (m, Start::RoleDefault),
            None if actor.is_owner => (Mode::NeverAsk, Start::RoleDefault),
            None if no_cell == NoCell::StandingGrant && standing_grant_covers(act, actor) => (Mode::NeverAsk, Start::StandingGrant),
            None if no_cell == NoCell::OwnReversibleWork && is_ordinary_reversible_work(act, actor) => (Mode::NeverAsk, Start::ReversibleWork),
            None => (Mode::AlwaysAsk, Start::NoDefault),
        },
    };

    let narrowing: Vec<&ModeRow> = applying
        .iter()
        .copied()
        .filter(|r| match r.author {
            Author::Itself(_) | Author::Parent(_) => true,
            Author::PolicyHolder(_) => !vault_rows.iter().any(|v| v.id == r.id),
            Author::OwnerLoosening(_) | Author::StopAsking(_) => false,
        })
        .collect();
    let own_narrowing: Option<Mode> = strictest(
        narrowing.iter().filter(|r| matches!(r.author, Author::Itself(_) | Author::Parent(_))).map(|r| r.mode),
    );
    let all_narrowing: Option<Mode> = strictest(narrowing.iter().map(|r| r.mode));
    let base_mode = all_narrowing.map_or(start_mode, |n| stricter(start_mode, n));

    let loosening: Vec<&ModeRow> = applying
        .iter()
        .copied()
        .filter(|r| matches!(r.author, Author::OwnerLoosening(_)) && r.at != Reach::Vault)
        .collect();
    let mut active_guarded = act.guarded(actor.kind);
    if off.contains(&GuardedEffect::WorldWideningByAgent) {
        active_guarded.remove(&GuardedEffect::WorldWideningByAgent);
    }
    let unreadable = rows.unreadable > 0;
    let (mode, bypassed_by, floor) = apply_floor_and_loosening(
        &active_guarded,
        actor.is_owner,
        base_mode,
        own_narrowing,
        &loosening,
        unreadable,
    );
    let without_widening =
        if !actor.is_owner && active_guarded.contains(&GuardedEffect::WorldWideningByAgent) {
            let mut reduced = active_guarded;
            reduced.remove(&GuardedEffect::WorldWideningByAgent);
            let (mode, bypassed_by, floor) = apply_floor_and_loosening(
                &reduced,
                actor.is_owner,
                base_mode,
                own_narrowing,
                &loosening,
                unreadable,
            );
            Some(WithoutWidening { mode, bypassed_by, floor })
        } else {
            None
        };

    ModeInForce {
        mode,
        start,
        narrowed_by: narrowing.iter().map(|r| r.id).collect(),
        bypassed_by,
        floor,
        unreadable,
        without_widening,
    }
}

/// Rung 0 of the ladder: a standing row that covers this exact act ("Stop asking writes a rung 0
/// row with a bound"). Never for a guarded act: "no streak offer or stop-asking reaches it".
pub fn standing_row(rows: &ModeRows, act: &Act, actor: &Actor, chain: &ParentChain) -> Option<ModeRowId> {
    if !act.guarded(actor.kind).is_empty() {
        return None;
    }
    rows.rows
        .iter()
        .find(|r| matches!(r.author, Author::StopAsking(_)) && r.mode == Mode::NeverAsk && r.applies(act, actor, chain))
        .map(|r| r.id)
}

/// What the Gate knows of the person who changes a row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Changer {
    pub person: PersonId,
    pub kind: PersonKind,
    /// Strictly an Owner of the vault.
    pub is_owner: bool,
    /// An Owner, or a holder of `crate::powers::LOOSEN_GUARD` (which an Owner gives): authorizes
    /// ONLY single-place `Author::OwnerLoosening` writes and clearing `Author::OwnerLoosening`
    /// rows — never `Author::PolicyHolder` writes, clearing other rows, or loosening `Parent`.
    pub loosens_guard: bool,
    /// Holds the policy power for the act the row is about (ARCH-0082 `#changing-title`): an Owner, or a holder of
    /// `crate::powers::WRITE_POLICY_ROW` by a Grant an Owner gave.
    pub policy_holder: bool,
    /// The people whose parent or grantor the changer is.
    pub parent_of: Vec<PersonId>,
}

/// A change of one mode row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RowChange {
    Put(ModeRow),
    Clear(ModeRowId),
}

/// The guarded effects one change of a mode row reaches: Check-in's side of the Gate's `reaches(input,
/// state)` (card T15), bound to what the change does and not to the verb that carries it. `before`
/// is the row as it stood (the Gate's body reads it for the replacement anyway); with no row the
/// guarded effect stood at its floor, always ask. An Owner's row that makes a guarded effect looser
/// than it stood switches a security control off for its project or thread. The same row moved back
/// towards asking ("never ask" to "ask when unsure"), a row left as it was, a row that narrows, any
/// clear (it returns to the floor) and a row about a class reach nothing.
pub fn row_change_reaches(change: &RowChange, before: Option<&ModeRow>) -> BTreeSet<Name> {
    let RowChange::Put(row) = change else { return BTreeSet::new() };
    let owners_row_of_a_guard =
        matches!((&row.about, row.author), (Subject::Effect(e), Author::OwnerLoosening(_)) if GuardedEffect::of_name(e).is_some());
    let stood_at = before.filter(|old| old.id == row.id).map_or(Mode::AlwaysAsk, |old| old.mode);
    if owners_row_of_a_guard && row.mode < stood_at {
        [effects::SECURITY_CONTROL_OFF].into_iter().collect()
    } else {
        BTreeSet::new()
    }
}

/// The judgement of a change of a row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChangeVerdict {
    /// It lands at once.
    Lands,
    /// It is a proposal to a holder, never standing by itself: an ask of the class `widen`, opened
    /// by the Gate like any other ("Loosen your own row: ... It is a proposal to a holder").
    Asks(Refusal),
    Refused(Refusal),
}

fn refused(word: Name, why: &str) -> ChangeVerdict {
    ChangeVerdict::Refused(Refusal::new(word, why))
}

/// Who may make which change of a row (ARCH-0082 `#changing-title`): decided by the power held
/// (`is_owner`, `loosens_guard`, `policy_holder`, `parent_of`), never by whether the changer is
/// human or agent. `replaced` is the row the change replaces or clears, as read.
pub fn judge_row_change(
    change: &RowChange,
    replaced: Option<&ModeRow>,
    changer: &Changer,
    _defaults: &RoleDefaults,
) -> ChangeVerdict {
    let row = match change {
        RowChange::Put(row) => row,
        RowChange::Clear(_) => {
            let Some(old) = replaced else { return ChangeVerdict::Lands };
            return match old.author {
                // Taking back a loosening tightens: free for the writer, Owner, or `checkin.loosen_guard`.
                Author::OwnerLoosening(p)
                    if changer.is_owner || changer.loosens_guard || p == changer.person =>
                {
                    ChangeVerdict::Lands
                }
                Author::OwnerLoosening(_) => refused(words::OWNER_ONLY, "a loosening row is taken back by the one who wrote it, an Owner, or a holder of checkin.loosen_guard"),
                _ if changer.is_owner || changer.policy_holder => ChangeVerdict::Lands,
                _ => ChangeVerdict::Asks(Refusal::new(words::LOOSENING_OWN_ROW, "clearing a row loosens it: it is a proposal to a holder")),
            };
        }
    };
    if replaced.is_some_and(|old| old.id != row.id) {
        return refused(words::NOT_THE_SAME_ROW, "a row is replaced only under its own id");
    }
    let guarded = match &row.about {
        Subject::Effect(e) => GuardedEffect::of_name(e),
        Subject::Class(_) => None,
    };
    let looser_than_before = replaced.is_some_and(|old| row.mode < old.mode);
    match row.author {
        Author::OwnerLoosening(p) => {
            if !(changer.is_owner || changer.loosens_guard) || p != changer.person {
                return refused(
                    words::OWNER_ONLY,
                    "an explicit loosening row is written by an Owner or a holder of checkin.loosen_guard (an Owner may give it to anyone), in their own name",
                );
            }
            if row.at == Reach::Vault {
                return refused(words::NEVER_THE_VAULT, "an Owner's row loosens a guarded act for one project or one thread, never the vault");
            }
            ChangeVerdict::Lands
        }
        Author::Itself(p) => {
            if p != changer.person || row.whom != Whom::Person(p) {
                return refused(words::NOT_YOUR_ROW, "a row of one's own names oneself");
            }
            if looser_than_before {
                return ChangeVerdict::Asks(Refusal::new(words::LOOSENING_OWN_ROW, "nobody loosens their own row: it is a proposal to a holder"));
            }
            ChangeVerdict::Lands
        }
        Author::Parent(p) => {
            let Whom::Person(child) = row.whom else {
                return refused(words::NOT_YOUR_ROW, "a parent's row names the child");
            };
            if p != changer.person || !changer.parent_of.contains(&child) {
                return refused(words::NOT_YOUR_ROW, "only the parent or grantor narrows a child's row");
            }
            if looser_than_before && !changer.is_owner {
                return ChangeVerdict::Asks(Refusal::new(words::LOOSENING_OWN_ROW, "loosening a child's row again is a widening: an Owner's"));
            }
            ChangeVerdict::Lands
        }
        Author::PolicyHolder(p) => {
            if p != changer.person || !(changer.policy_holder || changer.is_owner) {
                return refused(words::NOT_A_POLICY_HOLDER, "a row for an act is written by a policy holder of that act");
            }
            if guarded.is_some() && row.mode != Mode::AlwaysAsk {
                return refused(
                    words::FLOOR_NOT_LOOSENED,
                    "a guarded act moves only by an Owner's explicit row at one project or one thread",
                );
            }
            ChangeVerdict::Lands
        }
        Author::StopAsking(_) => refused(words::STOP_ASKING_BY_ANSWER, "a standing row is written by the answer that stops asking"),
    }
}

/// The batch that writes or clears one row, expecting it as `replaced` was read. The Gate judges
/// the change first ([`judge_row_change`]) and applies only what lands.
// TRIAL[checkin-2]: in a rooted vault these rows should be signed acts of the authority log, like a signed Setting; built as plain rows (no ACT_KINDS).
pub fn write_row(view: &dyn View, change: &RowChange, place: Place) -> Result<Batch, Refusal> {
    Ok(row_write(view, change, place))
}

/// The one place a mode row is written or cleared, expecting it as it is read now.
fn row_write(view: &dyn View, change: &RowChange, place: Place) -> Batch {
    let id = match change {
        RowChange::Put(row) => row.id,
        RowChange::Clear(id) => *id,
    };
    let key = mode_row_key(id);
    let expected = match view.get(&key) {
        Some(found) => Expected::Version(found.version()),
        None => Expected::Absent,
    };
    let batch = Batch::new().expect(key.clone(), expected);
    match change {
        RowChange::Put(row) => batch.put(Draft::of(key, KIND_MODE_ROW, place, row)),
        RowChange::Clear(_) if expected == Expected::Absent => batch,
        RowChange::Clear(_) => batch.delete(key),
    }
}

/// The id of a mode row from its parts.
pub fn mode_row_id(about: &Subject, at: &Reach, whom: &Whom, author: &Author) -> ModeRowId {
    let bytes = postcard::to_allocvec(&(about, at, whom, author)).expect("a mode row's parts encode");
    ModeRowId::of(&[&bytes])
}
