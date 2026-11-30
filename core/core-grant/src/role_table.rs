//! The role table: roles as data. The seven presets are rows of ONE Setting, the key `grant.role_scope`
//! (DESIGN.md 3.6 "Roles"; ARCH-0093 1.0). "A role is a preset, never a rank. A missing power is a
//! missing verb" (ARCH-0082 `#powers-title`). The core fixes one role by structure, the Owner, where
//! every chain ends; every other row is data, so renaming or reshaping one costs a row, not code.

use crate::words;
use core_base::register::{Name, Refusal};
use core_decls::setting::Value;
use std::collections::{BTreeMap, BTreeSet};

/// The Setting key whose value is the role table: a `Value::Map` from a role's name to a
/// `Value::List` of `Value::Name` powers. Absent, "Bottom: the mint is refused" (ARCH-0093 1.0).
pub const KEY_ROLE_TABLE: Name = Name::new("grant.role_scope");

/// The names of the seven presets (ARCH-0043 `#seven-presets`; ROLES-CHECKIN = A, 10 Nov 2026).
pub mod roles {
    use core_base::register::Name;
    /// Fixed by structure: an Owner holds every power by its own proof, not by a row
    /// (ARCH-0093 1.5: "An Owner of the vault holds every class by his own proof").
    // TRIAL[grant-3]: the Owner is one of the seven rows of the Setting, yet fixed by structure; its row is shown and never read, so changing it changes nothing.
    pub const OWNER: Name = Name::new("owner");
    pub const DEPUTY: Name = Name::new("deputy");
    pub const ADMIN: Name = Name::new("admin");
    pub const STEWARD: Name = Name::new("steward");
    pub const MEMBER: Name = Name::new("member");
    pub const DELEGATE: Name = Name::new("delegate");
    pub const GUEST: Name = Name::new("guest");
}

/// The core's powers named by the default role table, one per act class of ARCH-0082 `#act-table`
/// and per capability of ARCH-0043 `#shared-vault-authority`.
// TRIAL[grant-5]: the docs give powers per act class, not per verb, and the other notions' verbs are not declared yet; these names are this crate's proposal, and each verb must declare which power it needs.
pub mod powers {
    use core_base::register::Name;
    /// Read (ARCH-0082 `#read-no-act-class`: "READ and DRAFT are powers").
    pub const READ: Name = Name::new("memory.read");
    /// Reversible work.
    pub const WORK: Name = Name::new("memory.write");
    /// Read and build (derive) across the vault root: the Steward's, never inherited.
    pub const DERIVE: Name = Name::new("memory.derive");
    pub const ARCHIVE: Name = Name::new("memory.archive");
    /// Delete one's own items: the baseline no role below Member lacks (`#delete-own-items`).
    pub const DELETE_OWN: Name = Name::new("memory.delete_own");
    /// Delete items in scope.
    pub const DELETE: Name = Name::new("memory.delete");
    pub const ERASE: Name = Name::new("memory.erase");
    /// Share one's own item (`#share-own-items`).
    pub const SHARE_OWN: Name = Name::new("memory.share_own");
    /// Outbound send under a delegated identity.
    pub const SEND_AS_IDENTITY: Name = Name::new("gate.send_as_identity");
    /// Add a member.
    pub const INVITE: Name = Name::new("people.invite");
    /// Remove a member.
    pub const REMOVE: Name = Name::new("people.remove");
    /// Raise or demote a member: give or take back a role.
    pub const ASSIGN_ROLE: Name = Name::new("grant.role.assign");
    /// Widen another's Grant, by named powers only: give powers one holds.
    pub const GIVE: Name = Name::new("grant.give");
    /// Take back or narrow a Grant one did not give.
    pub const TAKE_BACK: Name = Name::new("grant.take_back");
    pub const SPEND_ABOVE_CAP: Name = Name::new("line.spend_above_cap");
    pub const BILLING: Name = Name::new("line.billing");
    /// Sign as the vault.
    pub const SIGN_AS_VAULT: Name = Name::new("vault.sign");
    pub const VAULT_DELETE: Name = Name::new("vault.delete");

    /// Every power above, in one list.
    pub const CORE: &[Name] = &[
        READ, WORK, DERIVE, ARCHIVE, DELETE_OWN, DELETE, ERASE, SHARE_OWN, SEND_AS_IDENTITY, INVITE, REMOVE,
        ASSIGN_ROLE, GIVE, TAKE_BACK, SPEND_ABOVE_CAP, BILLING, SIGN_AS_VAULT, VAULT_DELETE,
    ];

    // Second pass: powers the core's verbs declare as their own names (the Gate's notes
    // NOTES-VERBS-A and -B), named here so that a role row can hold them. Each keeps the meaning
    // of the verb of that name; the notion under whose prefix it sits owns the verb.

    /// Start a project inside a parent: Project's power (`core_project::powers::START`); "The tap
    /// is the Grant move" (ARCH-0067 `#agents`).
    // TRIAL[grant-13]: no page names a role for starting a project; read from "the tap is the Grant move" and ARCH-0082's row "Widen another's grant" (Admin go, Member own items go, Steward blocked by ARCH-0043), though the verb declares the class reversible work.
    pub const START_PROJECT: Name = Name::new("project.start");
    /// A person's yes over their own data ("A person's own data: that person", ARCH-0082).
    pub const GIVE_OWN_DATA: Name = Name::new("grant.give_own_data");
    /// One's own keys and way back in ("members hold their own keys by default", ARCH-0043
    /// `#owner-enrol`). People's rule asks the power to add people for a key of someone else.
    pub const ENROL_KEY: Name = Name::new("people.enrol_key");
    pub const REMOVE_KEY: Name = Name::new("people.remove_key");
    pub const SET_RECOVERY_ROOT: Name = Name::new("people.set_recovery_root");
    pub const START_WAY_BACK: Name = Name::new("people.start_way_back");
    pub const CANCEL_WAY_BACK: Name = Name::new("people.cancel_way_back");
    /// Answer an ask: "a holder may answer only what it could do itself without asking"
    /// (ARCH-0082 `#ladder`); who is on the ladder is Check-in's.
    pub const ANSWER: Name = Name::new("checkin.answer");
    /// Write a check-in mode row: "Tighten your own row: the actor itself" (ARCH-0082 `#changing`);
    /// which rows a writer may change is Check-in's.
    pub const WRITE_MODE_ROW: Name = Name::new("checkin.write_mode_row");
    /// Erase the whole vault (the Erase row, C).
    pub const VAULT_ERASE: Name = Name::new("vault.erase");
    /// Erase a secret (the Erase row, C).
    pub const SECRET_ERASE: Name = Name::new("secret.erase");
    /// Line's billing moves beyond open, read and give back (the Billing row).
    pub const WRITE_OFF: Name = Name::new("line.write_off");
    pub const MOVE_ISSUER: Name = Name::new("line.move_issuer");

    /// The powers of a person's own keys and way back in.
    pub const OWN_KEYS: &[Name] = &[ENROL_KEY, REMOVE_KEY, SET_RECOVERY_ROOT, START_WAY_BACK, CANCEL_WAY_BACK];

    /// Every power of the second pass, in one list.
    pub const OF_VERBS: &[Name] = &[
        START_PROJECT, GIVE_OWN_DATA, ENROL_KEY, REMOVE_KEY, SET_RECOVERY_ROOT, START_WAY_BACK, CANCEL_WAY_BACK, ANSWER,
        WRITE_MODE_ROW, VAULT_ERASE, SECRET_ERASE, WRITE_OFF, MOVE_ISSUER,
    ];
}

/// Every power name Grant knows: the first pass's [`powers::CORE`] and the second pass's
/// [`powers::OF_VERBS`], each once. A verb whose power is in none of the notions' lists and is not
/// the verb's own name is a power nobody declares, and the Gate's build refuses it.
pub fn powers() -> Vec<Name> {
    let mut out: Vec<Name> = Vec::new();
    for p in powers::CORE.iter().chain(powers::OF_VERBS) {
        if !out.contains(p) {
            out.push(p.clone());
        }
    }
    out
}

/// The role table, read from the Setting's value. Made once per value; [`crate::judge_with`] takes it
/// so a Gate that keeps one per value in force does not read the `Value` again on every act.
#[derive(Clone, Debug, PartialEq, Eq)]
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
pub fn default_role_table() -> Value {
    use powers::*;
    // What every person's role holds over itself; the notions' rules say whose.
    let own: Vec<Name> = [GIVE_OWN_DATA, ANSWER, WRITE_MODE_ROW].into_iter().chain(OWN_KEYS.iter().cloned()).collect();
    let with_own = |mut row: Vec<Name>| {
        row.extend(own.iter().cloned());
        row
    };
    let admin: Vec<Name> = with_own(vec![
        READ, WORK, ARCHIVE, DELETE_OWN, DELETE, SHARE_OWN, SEND_AS_IDENTITY, INVITE, REMOVE, ASSIGN_ROLE, GIVE, TAKE_BACK,
        START_PROJECT,
    ]);
    let mut deputy = admin.clone();
    deputy.extend([ERASE, SPEND_ABOVE_CAP, BILLING, SIGN_AS_VAULT, VAULT_DELETE, VAULT_ERASE, SECRET_ERASE, WRITE_OFF, MOVE_ISSUER]);
    let rows: Vec<(Name, Vec<Name>)> = vec![
        (roles::OWNER, crate::role_table::powers()),
        (roles::DEPUTY, deputy),
        (roles::ADMIN, admin),
        (roles::STEWARD, with_own(vec![READ, WORK, DERIVE, ARCHIVE, DELETE_OWN, SHARE_OWN])),
        (roles::MEMBER, with_own(vec![READ, WORK, ARCHIVE, DELETE_OWN, SHARE_OWN, SEND_AS_IDENTITY, START_PROJECT])),
        (roles::DELEGATE, with_own(vec![READ, WORK, ARCHIVE])),
        (roles::GUEST, vec![READ]),
    ];
    Value::Map(
        rows.into_iter()
            .map(|(r, ps)| (r.as_str().to_string(), Value::List(ps.into_iter().map(Value::Name).collect())))
            .collect(),
    )
}
