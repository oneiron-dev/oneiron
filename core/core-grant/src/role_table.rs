//! The role table: roles as data. The seven presets are rows of ONE Setting, the key `grant.role_scope`
//! (DESIGN.md 3.6 "Roles"; ARCH-0093 1.0). "A role is a preset, never a rank. A missing power is a
//! missing verb" (ARCH-0082 `#powers-title`). The core fixes one role by structure, the Owner, where
//! every chain ends; every other row is data, so renaming or reshaping one costs a row, not code.

use crate::words;
use core_base::register::{Name, Refusal};
use core_decls::setting::Value;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub use core_decls::grant::{powers, roles};

/// The Setting key whose value is the role table: a `Value::Map` from a role's name to a
/// `Value::List` of `Value::Name` powers. Absent, "Bottom: the mint is refused" (ARCH-0093 1.0).
pub const KEY_ROLE_TABLE: Name = Name::new("grant.role_scope");

/// Every power name Grant knows: the first pass's [`powers::CORE`] and the second pass's
/// [`powers::OF_VERBS`], each once. A verb whose power is in none of the notions' lists and is not
/// the verb's own name is a power nobody declares, and the Gate's build refuses it.
pub fn powers() -> Vec<Name> {
    let mut out: Vec<Name> = Vec::new();
    for p in powers::CORE.iter().chain(powers::OF_VERBS).chain(powers::CORE_ACT_POWERS) {
        if !out.contains(p) {
            out.push(p.clone());
        }
    }
    out
}

/// The role table, read from the Setting's value. Made once per value; [`crate::judge_with`] takes it
/// so a Gate that keeps one per value in force does not read the `Value` again on every act.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoleTable {
    roles: BTreeMap<Name, BTreeSet<Name>>,
}

impl RoleTable {
    /// Reads the role table. Anything but a map of role names to lists of power names is
    /// unreadable, and an unreadable table gives nothing: "never everything allowed".
    pub fn read(value: &Value) -> Result<RoleTable, Refusal> {
        let unreadable = |why: String| Refusal::new(words::ROLE_TABLE_UNREADABLE, why);
        let map = value.as_map().ok_or_else(|| unreadable("the role table is not a map".into()))?;
        let mut roles = BTreeMap::new();
        for (role, list) in map {
            let role = Name::parse(role).map_err(|_| unreadable(format!("{role:?} is not a role's name")))?;
            let list = list.as_list().ok_or_else(|| unreadable(format!("the row {role} is not a list")))?;
            let mut powers = BTreeSet::new();
            for p in list {
                let p = p.as_name().ok_or_else(|| unreadable(format!("the row {role} holds something that is not a power's name")))?;
                powers.insert(p.clone());
            }
            roles.insert(role, powers);
        }
        Ok(RoleTable { roles })
    }

    /// Reads the value in force; `None` (no row, no default left) refuses (ARCH-0093 1.0: "Bottom:
    /// the mint is refused"; step 2, 4.3).
    pub fn read_in_force(value: Option<&Value>) -> Result<RoleTable, Refusal> {
        let value = value.ok_or_else(|| {
            Refusal::new(words::ROLE_TABLE_MISSING, "no role table is in force, so no Grant of a role is given")
        })?;
        RoleTable::read(value)
    }

    /// The powers of a role. For the Owner this is only what its row shows: an Owner holds every
    /// power by structure, and no judgement reads this row.
    pub fn powers_of(&self, role: &Name) -> Option<&BTreeSet<Name>> {
        self.roles.get(role)
    }

    pub fn roles(&self) -> impl Iterator<Item = &Name> {
        self.roles.keys()
    }

    /// Imports existing `grant.role_scope` contents into Grant's effective role table:
    /// retains custom rows and removals while stripping any privileged `x.power.y` act powers
    /// so a live Setting cannot vote on act powers.
    pub fn import_from_setting(value: &Value) -> Result<RoleTable, Refusal> {
        let mut table = RoleTable::read(value)?;
        table.strip_act_powers();
        Ok(table)
    }

    /// Removes any privileged `x.power.y` act powers from all non-Owner rows.
    pub fn strip_act_powers(&mut self) {
        for (role, powers) in &mut self.roles {
            if *role != roles::OWNER {
                powers.retain(|p| !core_decls::grant::is_act_power_name(p));
            }
        }
    }

    pub fn contains_role(&self, role: &Name) -> bool {
        self.roles.contains_key(role)
    }

    /// This table with the role presets of the packs in force joined (`core_pack_api::RolePreset`): each preset's
    /// powers join the row of its role and the rows of the roles above it ([`preset_sources_of`]: a Member preset
    /// also joins Admin and Deputy, an Admin preset also joins Deputy). A role with no row gets none: a preset joins
    /// a row and makes no role, so a role the Owner took out of the table holds nothing through a pack either.
    pub fn with_presets(mut self, presets: &BTreeMap<Name, BTreeSet<Name>>) -> RoleTable {
        for (role, row) in self.roles.iter_mut() {
            let chain = preset_sources_of(role.as_str());
            let sources: &[Name] = if chain.is_empty() { std::slice::from_ref(role) } else { chain };
            for source in sources {
                if let Some(powers) = presets.get(source) {
                    row.extend(powers.iter().cloned());
                }
            }
        }
        self
    }

    pub fn to_value(&self) -> Value {
        Value::Map(
            self.roles
                .iter()
                .map(|(r, ps)| (r.as_str().to_string(), Value::List(ps.iter().cloned().map(Value::Name).collect())))
                .collect(),
        )
    }
}

/// The default role table, the accepted default written in the first commit (step 2, 4.5).
///
/// Read from ARCH-0082 `#role-defaults` (a cell that is not "—", "propose" or "if named" gives the
/// power; the check-in mode of the cell is Check-in's) and ARCH-0043 `#shared-vault-authority`.
/// What each never inherits is written by leaving it out (a missing power is a missing verb):
/// - Deputy is Admin's row plus the delegated Owner powers (ARCH-0082 `#powers`), flattened into
///   its row; it never holds the org root and never inherits the Steward's `DERIVE`.
/// - Admin never inherits the Steward's `DERIVE` ("Steward is not inherited"), and holds no owner
///   act (erase, billing, spend above the cap, sign, vault delete).
/// - Steward: propose-only on membership and roles, never widens a Grant, no owner acts; deletes
///   only its own items (STEWARD-OWN-DELETE = B, 14 Nov 2026, newer than ARCH-0043's "Delete in
///   scope", and the newest ruling wins).
/// - Member: no membership, role or Grant powers; Delegate: only reversible work inside its narrow
///   reach, everything else only when its Grant names it; Guest: read.
///
/// Ownership transfer is no row: only an Owner gives the Owner role (see `NOTES.md`, grant-7).
/// Legal sending for signature is a pack's verb, and a pack ships its own presets.
///
/// Second pass (`NOTES.md`, "Second pass", item 4): the rows name the powers the core's verbs
/// declare, by the page's cell for the verb's act class:
/// - every person's role (Deputy to Delegate) holds its own keys and way back, its yes over its own
///   data, answering an ask and tightening its own mode row: the notions' own rules (People's
///   voucher, Grant's "the person the data is about", Check-in's ladder and row rules) decide whose;
/// - `project.start` for Deputy, Admin and Member ("Widen another's grant": Admin go, Member own
///   items go); not Steward ("Cannot widen its own or anyone's Grant", ARCH-0043), not Delegate or
///   Guest (no verb);
/// - Delegate holds archive (reversible work: go), as its act class says;
/// - Deputy holds the whole vault's erase, a secret's erase and Line's write-off and issuer move
///   (the Erase and Billing rows: ask, unsure).
/// The Owner's row shows every power Grant knows ([`powers()`]); no judgement reads it.
// TRIAL[grant-12]: a power is per verb and the page's cells are per act class; a verb whose rule is "one's own" or "the key's holder" (keys, own data, mode rows, settings, export) cannot be said by a role row, so the row gives the verb and the notion's own rule narrows it, or the verb stays the Owner's.
// PORTED FROM crates/oneiron/src/check_in/role_preset.rs and crates/oneiron/src/vault_shape/member.rs (the seven presets, now rows of `grant.role_scope`; a person still invited holds nothing, GR2, GR17).
pub fn default_role_table() -> Value {
    use powers::*;
    // What every person's role holds over itself; the notions' rules say whose.
    let own: Vec<Name> = [GIVE_OWN_DATA, ANSWER, WRITE_MODE_ROW].into_iter().chain(OWN_KEYS.iter().cloned()).collect();
    let with_own = |mut row: Vec<Name>| {
        row.extend(own.iter().cloned());
        row
    };
    let mut admin: Vec<Name> = with_own(vec![
        READ, WORK, ARCHIVE, DELETE_OWN, DELETE, SHARE_OWN, SEND_AS_IDENTITY, INVITE, REMOVE, ASSIGN_ROLE, GIVE, TAKE_BACK,
        START_PROJECT, WITHDRAW,
    ]);
    admin.extend(CORE_ACT_POWERS.iter().cloned());
    let mut deputy = admin.clone();
    deputy.extend([ERASE, SPEND_ABOVE_CAP, BILLING, SIGN_AS_VAULT, VAULT_DELETE, VAULT_ERASE, SECRET_ERASE, WRITE_OFF, MOVE_ISSUER]);
    let rows: Vec<(Name, Vec<Name>)> = vec![
        (roles::OWNER, crate::role_table::powers()),
        (roles::DEPUTY, deputy),
        (roles::ADMIN, admin),
        (roles::STEWARD, with_own(vec![READ, WORK, DERIVE, ARCHIVE, DELETE_OWN, SHARE_OWN])),
        (roles::MEMBER, with_own(vec![READ, WORK, ARCHIVE, DELETE_OWN, SHARE_OWN, SEND_AS_IDENTITY, START_PROJECT, WITHDRAW])),
        (roles::DELEGATE, with_own(vec![READ, WORK, ARCHIVE])),
        (roles::GUEST, vec![READ]),
    ];
    Value::Map(
        rows.into_iter()
            .map(|(r, ps)| (r.as_str().to_string(), Value::List(ps.into_iter().map(Value::Name).collect())))
            .collect(),
    )
}

/// The roles whose pack presets join the row of `role` (B1 of the good-defaults fix, 28 Dec 2026): the role itself
/// and every role below it on the one chain Member < Admin < Deputy. The default table's doc says Deputy is "Admin's
/// row plus the delegated Owner powers, flattened" and Admin holds every Member power; a preset written for
/// `member` (Code Mode, the context board, folds, notes, recall) therefore also joins `admin` and `deputy`, and a
/// preset written for `admin` also joins `deputy`. Steward, Delegate and Guest stand off the chain: they take only
/// their own presets (the Steward's `DERIVE` is never inherited, and nothing inherits from Steward or Delegate).
/// A role with no row in the table still gets nothing ([`RoleTable::with_presets`]).
pub fn preset_sources_of(role: &str) -> &'static [Name] {
    static DEPUTY_TAKES: [Name; 3] = [roles::DEPUTY, roles::ADMIN, roles::MEMBER];
    static ADMIN_TAKES: [Name; 2] = [roles::ADMIN, roles::MEMBER];
    static OWNER_TAKES: [Name; 1] = [roles::OWNER];
    static STEWARD_TAKES: [Name; 1] = [roles::STEWARD];
    static MEMBER_TAKES: [Name; 1] = [roles::MEMBER];
    static DELEGATE_TAKES: [Name; 1] = [roles::DELEGATE];
    static GUEST_TAKES: [Name; 1] = [roles::GUEST];
    match role {
        r if r == roles::DEPUTY.as_str() => &DEPUTY_TAKES,
        r if r == roles::ADMIN.as_str() => &ADMIN_TAKES,
        r if r == roles::OWNER.as_str() => &OWNER_TAKES,
        r if r == roles::STEWARD.as_str() => &STEWARD_TAKES,
        r if r == roles::MEMBER.as_str() => &MEMBER_TAKES,
        r if r == roles::DELEGATE.as_str() => &DELEGATE_TAKES,
        r if r == roles::GUEST.as_str() => &GUEST_TAKES,
        _ => &[],
    }
}

/// The value of the role table in force with the role presets of the packs in force joined
/// ([`RoleTable::with_presets`]). With no preset the value is handed back untouched; a value that does not read as a
/// role table is handed back as it is, and the judgement refuses it as it always did.
pub fn with_presets(value: Value, presets: &BTreeMap<Name, BTreeSet<Name>>) -> Value {
    if presets.is_empty() {
        return value;
    }
    match RoleTable::read(&value) {
        Ok(table) => table.with_presets(presets).to_value(),
        Err(_) => value,
    }
}

/// Fast single-pass in-place equivalent of `with_presets` + `strip_act_powers` for ordinary role
/// judgement: strips any privileged `<first>.power.<rest>` act powers from non-Owner rows and
/// appends pre-filtered `ordinary_presets` directly on the `Value::Map`, avoiding redundant
/// `RoleTable::read`/`to_value` round-trips on hot read paths.
pub fn with_presets_ordinary(
    mut value: Value,
    ordinary_presets: &BTreeMap<Name, BTreeSet<Name>>,
) -> Value {
    let Value::Map(ref mut map) = value else {
        return value;
    };
    let owner = roles::OWNER;
    for (role, row) in map.iter_mut() {
        let Value::List(items) = row else {
            continue;
        };
        if role != owner.as_str() {
            items.retain(|v| {
                !matches!(v, Value::Name(n) if core_decls::grant::is_act_power_name(n))
            });
        }
        // A custom row (a role the Owner added by name) takes only a preset of its own name; the seven take theirs
        // and those of the roles below them on the chain ([`preset_sources_of`]).
        let chain = preset_sources_of(role);
        let extras: Vec<&BTreeSet<Name>> = ordinary_presets
            .iter()
            .filter(|(r, _)| if chain.is_empty() { r.as_str() == role.as_str() } else { chain.contains(*r) })
            .map(|(_, ps)| ps)
            .collect();
        if !extras.is_empty() {
            let mut seen: std::collections::HashSet<&str> = items
                .iter()
                .filter_map(|v| match v {
                    Value::Name(n) => Some(n.as_str()),
                    _ => None,
                })
                .collect();
            let mut to_add: Vec<Value> = Vec::new();
            for p in extras.into_iter().flatten() {
                if seen.insert(p.as_str()) {
                    to_add.push(Value::Name(p.clone()));
                }
            }
            items.extend(to_add);
        }
    }
    value
}

/// A mismatch between the role table and the verb table (card T15), found when the build is put
/// together.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum PowerMismatch {
    /// A role names a power that no verb needs: a missing power is a missing verb.
    RolePowerWithoutVerb { role: Name, power: Name },
    /// A verb needs a power that is declared nowhere.
    VerbPowerUndeclared { verb: Name, power: Name },
}

/// The role table checked against the verb table in both directions (card T15): every power a
/// role names is the power some verb needs, and every power a verb needs is declared. `verbs` is
/// the verb table as values (a verb, the power it needs); `declared` is every declared power
/// ([`powers()`] and those of the packs installed). The Owner's row is not checked: it only shows
/// every power, and the Owner holds every power by structure. Empty when the two agree.
pub fn check_roles_against_verbs(table: &RoleTable, verbs: &[(Name, Name)], declared: &[Name]) -> Vec<PowerMismatch> {
    let needed: BTreeSet<&Name> = verbs.iter().map(|(_, p)| p).collect();
    let mut out: Vec<PowerMismatch> = table
        .roles
        .iter()
        .filter(|(role, _)| **role != roles::OWNER)
        .flat_map(|(role, ps)| ps.iter().map(move |p| (role, p)))
        .filter(|(_, p)| !needed.contains(p))
        .map(|(role, power)| PowerMismatch::RolePowerWithoutVerb { role: role.clone(), power: power.clone() })
        .collect();
    out.extend(
        verbs
            .iter()
            .filter(|(_, p)| !declared.contains(p))
            .map(|(verb, power)| PowerMismatch::VerbPowerUndeclared { verb: verb.clone(), power: power.clone() }),
    );
    out.sort();
    out
}

#[cfg(test)]
mod presets {
    use super::*;

    /// The door of the join (`with_presets`): a preset's powers join the row of a role the table has, a role the
    /// table has no row for gets none (a preset makes no role), a table with no preset is handed back untouched,
    /// and a value that is no role table is handed back as it is.
    #[test]
    fn a_preset_joins_the_row_of_its_role_and_makes_no_role() {
        let n = |s: &'static str| Name::new(s);
        let presets: BTreeMap<Name, BTreeSet<Name>> = [(roles::MEMBER, [n("mail.draft.put")].into()), (n("auditor"), [n("mail.draft.put")].into())].into();
        let joined = RoleTable::read(&with_presets(default_role_table(), &presets)).expect("a role table");
        let before = RoleTable::read(&default_role_table()).expect("the default");
        assert!(joined.powers_of(&roles::MEMBER).is_some_and(|row| row.contains(&n("mail.draft.put"))));
        assert_eq!(joined.powers_of(&roles::MEMBER).map(BTreeSet::len), before.powers_of(&roles::MEMBER).map(|row| row.len() + 1), "the row keeps what it held");
        assert_eq!((joined.powers_of(&n("auditor")), joined.powers_of(&roles::GUEST)), (None, before.powers_of(&roles::GUEST)), "no role is made, no other row changes");
        assert_eq!(with_presets(default_role_table(), &BTreeMap::new()), default_role_table());
        assert_eq!(with_presets(Value::Int(7), &presets), Value::Int(7));
    }

    /// B1 (good defaults, 28 Dec 2026): a Member preset (the agent toolkit: Code Mode, the board, folds, notes, recall)
    /// joins Admin and Deputy too, an Admin preset joins Deputy, and nothing climbs into Steward, Delegate or Guest or
    /// down the chain. Each of the three joins (`RoleTable::with_presets`, the value's `with_presets`, the hot read's
    /// `with_presets_ordinary`) gives the same rows.
    #[test]
    fn member_presets_climb_to_admin_and_deputy_and_admin_presets_to_deputy() {
        let n = |s: &'static str| Name::new(s);
        let toolkit = [
            n("codemode.execute"),
            n("codemode.resume"),
            n("board.frame.build"),
            n("board.pin.put"),
            n("notes.find"),
            n("notes.pad.open"),
            n("recall.ask"),
            n("fold.run"),
        ];
        let presets: BTreeMap<Name, BTreeSet<Name>> = [
            (roles::MEMBER, toolkit.iter().cloned().collect()),
            (roles::ADMIN, [n("skills.admin.only")].into()),
            (roles::DELEGATE, [n("room.claim")].into()),
            (n("auditor"), [n("audit.look")].into()),
        ]
        .into();
        let mut table = default_role_table();
        if let Value::Map(map) = &mut table {
            map.insert("auditor".into(), Value::List(vec![Value::Name(powers::READ)]));
        }
        let joined = RoleTable::read(&with_presets(table.clone(), &presets)).expect("a role table");
        let direct = RoleTable::read(&table).expect("a role table").with_presets(&presets);
        let ordinary = RoleTable::read(&with_presets_ordinary(table.clone(), &presets)).expect("a role table");
        for t in [&joined, &direct, &ordinary] {
            let row = |r: &Name| t.powers_of(r).cloned().unwrap_or_default();
            for role in [roles::MEMBER, roles::ADMIN, roles::DEPUTY] {
                for p in &toolkit {
                    assert!(row(&role).contains(p), "{role} holds the member preset {p}");
                }
            }
            assert!(row(&roles::ADMIN).contains(&n("skills.admin.only")) && row(&roles::DEPUTY).contains(&n("skills.admin.only")));
            assert!(!row(&roles::MEMBER).contains(&n("skills.admin.only")), "an admin preset does not climb down");
            for role in [roles::STEWARD, roles::GUEST, roles::DELEGATE] {
                assert!(toolkit.iter().all(|p| !row(&role).contains(p)), "{role} takes no member preset");
            }
            assert!(row(&roles::DELEGATE).contains(&n("room.claim")));
            assert!([roles::MEMBER, roles::ADMIN, roles::DEPUTY].iter().all(|r| !row(r).contains(&n("room.claim"))), "nothing inherits from delegate");
            assert!(row(&n("auditor")).contains(&n("audit.look")), "a custom row still takes its own preset");
            assert!(toolkit.iter().all(|p| !row(&n("auditor")).contains(p)), "a custom row inherits nothing");
        }
        assert_eq!(joined, direct);
        let mut stripped = joined.clone();
        stripped.strip_act_powers();
        assert_eq!(stripped, ordinary, "the hot read joins the same presets; it only strips the act powers as well");
        assert_eq!(preset_sources_of("guest"), &[roles::GUEST]);
        assert!(preset_sources_of("auditor").is_empty());
    }
}
