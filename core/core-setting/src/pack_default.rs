// REWRITE OF crates/oneiron/src/setting/pack/accept_checks.rs @ fc850abbb26 (the old layer.rs and door.rs are dropped)
//! A pack's proposed default (DESIGN.md 3.8, "Keys arrive with a build"; ARCH-0086 1.5, "A pack changes its default").
//! A pack proposes a new default for a key; the proposal is kept as a row of its own and changes nothing until it is
//! accepted. The Owner accepts it, or a pack-trust Grant of the Owner's for `setting.default.<class>`, the class being
//! the key's mark in force, accepts a default of a key of that class. Accepting writes the accepted default and
//! nothing else: the vault's own row, a row below it and the mark stay as they are, so a proposal is never a second
//! way to set the vault's value, and no override, pin or vote follows from the Grant.

use crate::key::KeyTable;
use crate::mark::mark_row_key;
use crate::read::read_mark;
use crate::row::{SettingPlace, accept_default, default_row_key, expect_as_seen, fits, store_place};
use crate::{KIND_PROPOSED, TABLE_PROPOSED, Value, words};
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_decls::setting::SetBy;
use core_rows::store::{Batch, Draft, RowKey, View};
use serde::{Deserialize, Serialize};

/// The power of a pack-trust Grant that accepts a pack's new default of a normal key.
pub const POWER_ACCEPT_DEFAULT_NORMAL: Name = Name::new("setting.default.normal");
/// The power of a pack-trust Grant that accepts a pack's new default of a risky key.
pub const POWER_ACCEPT_DEFAULT_RISKY: Name = Name::new("setting.default.risky");

/// The body of a row of `setting.proposed`: a pack's proposed default of a key, and the version of the accepted
/// default's row it was proposed against (`None`: there was no row).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProposedDefault {
    pub pack: Name,
    pub key: Name,
    pub value: Value,
    pub replaces: Option<Id>,
}

/// Who accepts a proposal, as the Gate proved it: the Owner, or the powers of the pack-trust Grants of the Owner's
/// that stand now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Acceptor<'a> {
    Owner,
    PackTrust { grant: Id, powers: &'a [Name] },
}

pub fn proposed_row_key(key: &Name, pack: &Name) -> RowKey {
    let mut k = key.as_str().as_bytes().to_vec();
    k.push(0);
    k.extend_from_slice(pack.as_str().as_bytes());
    RowKey::new(TABLE_PROPOSED, k)
}

/// The power that accepts a new default of a key of this class.
pub fn power_to_accept_default(class: SetBy) -> Name {
    match class {
        SetBy::Normal => POWER_ACCEPT_DEFAULT_NORMAL,
        SetBy::Risky => POWER_ACCEPT_DEFAULT_RISKY,
    }
}

/// A pack proposes a new default for a key this build declares: one row per key and pack, replacing the pack's earlier
/// proposal for it. Whether the pack may propose for the key (its own layer) is judged at the Gate.
pub fn propose_default(view: &dyn View, keys: &KeyTable, pack: &Name, key: &Name, value: Value) -> Result<Batch, Refusal> {
    let decl = keys.require(key)?;
    fits(decl, &value)?;
    let replaces = view.get(&default_row_key(key)).map(|r| r.version());
    let rk = proposed_row_key(key, pack);
    let body = ProposedDefault { pack: pack.clone(), key: key.clone(), value, replaces };
    let draft = Draft::in_form(rk.clone(), KIND_PROPOSED, store_place(&SettingPlace::Vault), &body)
        .map_err(|e| Refusal::new(words::DECLARATION_INVALID, e.to_string()))?;
    Ok(expect_as_seen(view, &rk, Batch::new()).put(draft))
}

/// Who may accept a new default of a key whose mark in force is `class`: values in, a verdict out. The Owner always;
/// a pack-trust Grant only with the power for that class.
pub fn may_accept_default(key: &Name, class: SetBy, by: &Acceptor) -> Result<(), Refusal> {
    let Acceptor::PackTrust { powers, .. } = by else { return Ok(()) };
    let power = power_to_accept_default(class);
    if powers.contains(&power) {
        return Ok(());
    }
    Err(Refusal::new(
        words::DEFAULT_NEEDS_OWNER,
        format!("a new default of the setting key {key} is accepted by the Owner or under a Grant of {power}"),
    ))
}

/// Accepts a pack's proposal: the accepted default becomes the proposed value and the proposal row goes, in one batch.
/// Refused when the acceptor may not accept a default of the key's class ([`may_accept_default`]), when no such
/// proposal is kept, and when the accepted default moved since the proposal (old `checked_accept_in_txn`: "a row that
/// moved since the proposal"; SG7). The batch expects the mark's row as judged, so an acceptance judged while the key
/// was normal does not land after the Owner moved it to risky.
pub fn accept_proposed(view: &dyn View, keys: &KeyTable, pack: &Name, key: &Name, by: &Acceptor) -> Result<Batch, Refusal> {
    let decl = keys.require(key)?;
    may_accept_default(key, read_mark(view, decl), by)?;
    let rk = proposed_row_key(key, pack);
    let proposal = view
        .get(&rk)
        .and_then(|r| r.read_in_form::<ProposedDefault>().ok())
        .filter(|p| p.key == *key && p.pack == *pack)
        .ok_or_else(|| Refusal::new(words::NO_PROPOSAL, format!("the pack {pack} has no readable proposal for {key}")))?;
    if view.get(&default_row_key(key)).map(|r| r.version()) != proposal.replaces {
        return Err(Refusal::new(
            words::PROPOSAL_MOVED,
            format!("the default of {key} moved since the pack {pack} proposed; the pack proposes again"),
        ));
    }
    let batch = expect_as_seen(view, &mark_row_key(key), accept_default(view, keys, key, proposal.value)?);
    Ok(expect_as_seen(view, &rk, batch).delete(rk))
}
