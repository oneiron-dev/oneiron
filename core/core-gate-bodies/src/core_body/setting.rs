//! The Gate signs vault-wide settings in a rooted vault. Install-local values and
//! settings attached to a pack row stay on this machine. A risky change records
//! the Owner Grant it relied on in the same commit.

#[cfg(test)]
#[path = "setting/shape_alias.rs"]
mod shape_alias;

use core_grant::HolderPerson;
use super::{answer, args, encode, read_answer, words};
use crate::types::{ActDraft, CoreAnswer, CoreFacts, CoreVerb};
use core_checkin::classes;
use core_decls::grant::powers;
use core_pack_api::{ActContext, Undo, VerbDecl};
use core_base::register::{Name, Refusal};
use core_decls::setting::{
    ChangeSigner, KEY_MODEL_ROLES, SetBy, SlotStanding, Sync, VERB_READ_SLOT, VERB_SEAT_SLOT,
    Value,
};
use core_gate_read::setting_authority::{SetGrantVerdict, SettingAuthority};
use core_grant::Reach;
use core_setting::{Actor, Caller, ChangeOf, Direction, InForce, Kin, MayChange, OwnerGrant, ReadAt, RowRelation, SettingActPayload, SettingPlace, SlotId, SlotWrite};
pub use core_setting::MarkMove;
use core_rows::store::{Batch, Expected, RowKey, View};
use core_setting::GovernanceProof;
use serde::{Deserialize, Serialize};

/// The effect of a change of a Setting's value.
pub const EFFECT_VALUE: Name = Name::new("setting.value");

pub const READ: Name = Name::new("setting.read");
pub const LIST: Name = Name::new("setting.list");
/// The read and the list for one item of a family of keys (a line): the item's own value first, then the walk of `READ`.
pub const READ_ITEM: Name = Name::new("setting.read_item");
pub const LIST_ITEM: Name = Name::new("setting.list_item");
/// The core's set verb: a pack's hook before it may be bound to the pack's own keys (step 2, D5).
pub const SET: Name = Name::new("setting.set");
pub const CLEAR: Name = Name::new("setting.clear");
/// The Owner's move of a key's mark, risky or normal. The move is a row of `setting.mark`: an entry in the list of changes.
pub const MOVE_MARK: Name = Name::new("setting.move_mark");
/// The three verbs for a value at one row of a pack's own kind (need G80).
pub const READ_AT_ROW: Name = Name::new("setting.read_at_row");
pub const SET_AT_ROW: Name = Name::new("setting.set_at_row");
pub const CLEAR_AT_ROW: Name = Name::new("setting.clear_at_row");
/// Read one slot's own value (none when absent and inherited), standing, and signed heads.
pub const READ_SLOT: Name = VERB_READ_SLOT;
/// The ONE seat operation exposed to a body: replace or restore one role's offer list in
/// `model.roles` at an observed revision.
pub const SEAT_SLOT: Name = VERB_SEAT_SLOT;

const F_KEY: Name = Name::new("setting.key");
const F_NOTHING: Name = Name::new("setting.nothing");
const F_ITEM_KEY: Name = Name::new("setting.item_key");
const F_ITEM: Name = Name::new("setting.item");
const F_IN_FORCE: Name = Name::new("setting.in_force");
const F_ALL_IN_FORCE: Name = Name::new("setting.all_in_force");
const F_SLOT_VALUE: Name = Name::new("setting.slot_value");
const F_SLOT: Name = Name::new("setting.slot");
const F_CHANGE: Name = Name::new("setting.change");
const F_MARK_MOVE: Name = Name::new("setting.mark_move");
const F_MARK: Name = Name::new("setting.mark");
const F_ROW_SLOT: Name = Name::new("setting.row_slot");
const F_ROW_SLOT_VALUE: Name = Name::new("setting.row_slot_value");
const F_SLOT_REVISION: Name = Name::new("setting.slot_revision");
const F_SEAT_SLOT_WRITE: Name = Name::new("setting.seat_slot_write");
const F_SEAT_SLOT_DONE: Name = Name::new("setting.seat_slot_done");

pub(crate) fn verbs() -> Vec<CoreVerb> {
    vec![
        CoreVerb { decl: read_decl(), run: read },
        CoreVerb { decl: list_decl(), run: list },
        CoreVerb { decl: read_item_decl(), run: read_item },
        CoreVerb { decl: list_item_decl(), run: list_item },
        CoreVerb { decl: set_decl(), run: set },
        CoreVerb { decl: clear_decl(), run: clear },
        CoreVerb { decl: move_mark_decl(), run: move_mark },
        CoreVerb { decl: read_at_row_decl(), run: read_at_row },
        CoreVerb { decl: set_at_row_decl(), run: set_at_row },
        CoreVerb { decl: clear_at_row_decl(), run: clear_at_row },
        CoreVerb { decl: read_slot_decl(), run: read_slot },
        CoreVerb { decl: seat_slot_decl(), run: seat_slot },
    ]
}

fn read_decl() -> VerbDecl {
    VerbDecl { power: powers::READ, ..VerbDecl::read(READ, F_KEY, F_IN_FORCE) }
}
fn list_decl() -> VerbDecl {
    VerbDecl { power: powers::READ, ..VerbDecl::read(LIST, F_NOTHING, F_ALL_IN_FORCE) }
}
fn read_item_decl() -> VerbDecl {
    VerbDecl { power: powers::READ, ..VerbDecl::read(READ_ITEM, F_ITEM_KEY, F_IN_FORCE) }
}
fn list_item_decl() -> VerbDecl {
    VerbDecl { power: powers::READ, ..VerbDecl::read(LIST_ITEM, F_ITEM, F_ALL_IN_FORCE) }
}
// TRIAL[verbs-a-14]: "a person who holds the key changes it" (ARCH-0086 1.5): the power depends on the key in the input, and a `VerbDecl` names one power; built as the verb's own name, which only an Owner holds until a role lists it.
// TRIAL[verbs-a-15]: what a change can reach depends on the key and its direction (a loosened spend cap lets money leave; a security control turned off is a guarded effect); a `VerbDecl` declares effects and losses per verb and a `KeyDecl` has no class, so neither is declared here.
fn set_decl() -> VerbDecl {
    VerbDecl::write(SET, F_SLOT_VALUE, F_CHANGE, classes::REVERSIBLE_WORK, Undo::ByVerb { verb: SET }, &[EFFECT_VALUE])
}
/// A clear is a change of the value as a set is, under the one power to set: Setting's fold judges a signed change of
/// either kind by that power, as the act knew the Grants.
fn clear_decl() -> VerbDecl {
    VerbDecl { power: SET, ..VerbDecl::write(CLEAR, F_SLOT, F_CHANGE, classes::REVERSIBLE_WORK, Undo::ByVerb { verb: SET }, &[EFFECT_VALUE]) }
}
fn move_mark_decl() -> VerbDecl {
    VerbDecl::write(MOVE_MARK, F_MARK_MOVE, F_MARK, classes::REVERSIBLE_WORK, Undo::ByVerb { verb: MOVE_MARK }, &[EFFECT_VALUE])
}

fn read_at_row_decl() -> VerbDecl {
    VerbDecl { power: powers::READ, ..VerbDecl::read(READ_AT_ROW, F_ROW_SLOT, F_IN_FORCE) }
}
/// A set and a clear at a row are changes of a value under the one power to set, as [`clear_decl`] says.
fn set_at_row_decl() -> VerbDecl {
    VerbDecl { power: SET, ..VerbDecl::write(SET_AT_ROW, F_ROW_SLOT_VALUE, F_CHANGE, classes::REVERSIBLE_WORK, Undo::ByVerb { verb: SET_AT_ROW }, &[EFFECT_VALUE]) }
}
fn clear_at_row_decl() -> VerbDecl {
    VerbDecl { power: SET, ..VerbDecl::write(CLEAR_AT_ROW, F_ROW_SLOT, F_CHANGE, classes::REVERSIBLE_WORK, Undo::ByVerb { verb: SET_AT_ROW }, &[EFFECT_VALUE]) }
}
fn read_slot_decl() -> VerbDecl {
    VerbDecl { power: powers::READ, ..VerbDecl::read(READ_SLOT, F_SLOT, F_SLOT_REVISION) }
}
/// A seat slot change writes `model.roles` under the one power to set so Setting's fold judges
/// its signed act by that power.
fn seat_slot_decl() -> VerbDecl {
    VerbDecl {
        power: SET,
        ..VerbDecl::write(
            SEAT_SLOT,
            F_SEAT_SLOT_WRITE,
            F_SEAT_SLOT_DONE,
            classes::REVERSIBLE_WORK,
            Undo::ByVerb { verb: SEAT_SLOT },
            &[EFFECT_VALUE],
        )
    }
}

/// The input of a verb that takes nothing but its frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Nothing;

/// The input of `setting.set` and the answer of `setting.read` are the seam's, where a pack's body names them for a
/// nested call (the packs' need TRAIN-N1): defined once there.
pub use core_decls::setting::{
    SeatSlotChange, SeatSlotDone, SeatSlotPrevious, SeatSlotWrite, Slot, SlotRevision, SlotValue,
    SlotValueWithMode, SlotWithMode, ValueInForce, WriteMode,
};

/// The input of `setting.read_at_row` and `setting.clear_at_row`: a key, and the row of a kind the key names; with
/// `person`, that person's own value at the row.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RowSlot {
    pub key: Name,
    pub kind: Name,
    pub row: RowKey,
    pub person: Option<core_base::fingerprint::Id>,
}

/// The input of `setting.set_at_row`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RowSlotValue {
    pub at: RowSlot,
    pub value: Value,
}

/// The input of `setting.read_item`: a key of a family and the item (a line) whose value is read.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemKey {
    pub key: Name,
    pub item: core_base::fingerprint::Id,
}

/// A change, as Setting classifies it, and how it is written.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Change {
    pub direction: Direction,
    pub relation: RowRelation,
    /// True when the change is a signed act (`setting.set`) the Gate signs and folds; false when it
    /// is a row of this machine.
    pub signed: bool,
}

fn in_force(view: &dyn View, facts: &CoreFacts<'_>, key: Name, f: InForce) -> Result<ValueInForce, Refusal> {
    Ok(ValueInForce { mark: Some(mark_now(view, facts, &key)?), key, value: f.value, source: f.source, standing: f.standing })
}

/// Where a value is read for this act: along the chain of the act's project (Project's links), for
/// the person the act is for, on this machine.
pub(crate) fn read_at(view: &dyn View, cx: &ActContext, facts: &CoreFacts<'_>) -> Result<ReadAt, Refusal> {
    let chain = crate::core_body::chain_at(view, &cx.place)?;
    Ok(ReadAt { chain, person: cx.for_whom.as_person().map(|p| p.0), machine: Some(facts.machine), item: None, row: None })
}

fn context_for<'a>(cx: &ActContext, facts: &CoreFacts<'a>) -> core_setting::ReadContext<'a> {
    core_gate_read::judge::setting_proposal::setting_context(
        facts.folded,
        cx.place,
        cx.actor.person_id(),
    ).for_audience(&cx.for_whom)
}

fn circle_access(
    cx: &ActContext,
    facts: &CoreFacts<'_>,
    chain: &core_scope::ParentChain,
) -> core_setting::CircleAccess {
    let admits = |power: &Name| {
        core_gate_read::judge::judge_with_table_max_hops_folded(
            facts.folded,
            &facts.tables.keys,
            &cx.actor,
            power,
            &Reach::At(cx.place),
            facts.folded.role_table(),
            chain,
            facts.times.authority,
        ).into_result().is_ok_and(|a| {
            !core_gate_read::judge::setting_proposal::grants_cite_proposal(&facts.folded.grant, &a)
        })
    };
    core_setting::CircleAccess::admitted(admits)
}

/// The slot a change writes must be the act's own: Setting's one rule (`core_setting::slot_fits`), asked with what
/// the Gate proved of the act and the row it names, when it names one.
// TRIAL[verbs-a-16]: a Setting's place (vault, project, person, machine) is no `core_rows::scope::Place` (setting-2), so `PlaceFrom` cannot read it; the act is made at the call's place and the body checks the slot belongs to it.
fn slot_fits<'a>(
    cx: &ActContext,
    facts: &CoreFacts<'a>,
    place: &SettingPlace,
    row: Option<&core_setting::RowPlace>,
    writing: Option<&Kin>,
) -> Result<core_setting::ReadContext<'a>, Refusal> {
    let context = context_for(cx, facts);
    // Only a value change can target a verified child. Reads still require the actual
    // audience, and Setting still checks the named row and the place of the act.
    let for_whom = match place {
        SettingPlace::Person(person) | SettingPlace::PersonAtRow { person, .. }
            if writing.is_some_and(|kin| kin.children.contains(person)) =>
        {
            *person
        }
        _ => cx.for_whom.id,
    };
    let act = core_setting::ActAt {
        place: &cx.place,
        actor: cx.actor.id,
        for_whom,
        machine: facts.machine,
        row,
    };
    if context.slot_fits(&act, place) {
        Ok(context)
    } else {
        Err(Refusal::new(words::OUTSIDE_THE_PLACE, "the slot named is not one of the place the act was made at"))
    }
}

/// The place and the slot a verb at a row names. A body of the core is handed the whole view, so the row is fetched
/// as THE CALLER IS SHOWN IT: within the caller's reach for the verb's power, and given by Memory's own read rule
/// (a row of Memory's content by the caller's scope: its place, band, sources and marks; a row of a plain table by
/// the reader rule its kind declares). A row the caller is not shown is, for Setting, not there, and the refusal is
/// the one word for all of it (`setting.no_row_there`): it tells nothing of a row that is sealed, archived or
/// beyond reach. A pack's row has no making: Setting is handed none.
fn row_slot_with_row(
    cx: &ActContext,
    view: &dyn View,
    facts: &CoreFacts<'_>,
    power: Name,
    at: &RowSlot,
) -> Result<(core_setting::RowPlace, SettingPlace, core_rows::store::Row), Refusal> {
    let shown = |row: &core_rows::store::Row| match at.row.table.is_under(&core_rows::memory::MEMORY) {
        true => core_memory::read_row(view, &cx.scope, &at.row).is_some(),
        false => facts.tables.kinds.get(&row.kind).is_some_and(|kind| core_memory::plain_row_shown_to(view, kind, &at.row, row, [&cx.scope])),
    };
    let held = crate::core_body::within_reach(cx, view, facts, power).get(&at.row).filter(shown);
    let (row_place, slot) = core_setting::slot_at_row(
        &facts.tables.keys,
        &at.key,
        &at.kind,
        &at.row,
        held.as_ref(),
        None,
        at.person,
    )?;
    let row = held.expect("slot_at_row succeeded only when held row is Some");
    Ok((row_place, slot, row))
}

fn row_slot(cx: &ActContext, view: &dyn View, facts: &CoreFacts<'_>, power: Name, at: &RowSlot) -> Result<(core_setting::RowPlace, SettingPlace), Refusal> {
    row_slot_with_row(cx, view, facts, power, at).map(|(rp, slot, _)| (rp, slot))
}

/// The same grantor relation for Setting and Check-in. `standing_of` checks the folded
/// state, including the standing of a delegate's parent. Time can end a Grant before
/// its lapse has been recorded, so also check the deadlines at the authority clock.
pub(crate) fn granted_children(
    giver: core_people::PersonId,
    facts: &CoreFacts<'_>,
) -> Vec<core_people::PersonId> {
    let f = facts.folded;
    if !f.people.is_in(&giver) {
        return Vec::new();
    }
    let in_time =
        |g: &core_grant::Grant| g.kind.ends().is_none_or(|end| facts.times.authority < end);
    let mut children = f.people.everyone_in();
    children.retain(|child| {
        let holder = core_decls::grant::Holder::person(*child);
        *child != giver
            && f.grant.standing_of(&holder).into_iter().any(|g| {
                g.giver == core_grant::Giver::Person(giver)
                    && in_time(g)
                    && (!g.kind.is_delegate()
                        || g.parent
                            .and_then(|id| f.grant.grant(&id))
                            .is_some_and(|(p, _)| in_time(p)))
            })
    });
    children
}

/// A pack's Holder is derived from its name. An in-force catalogue is authoritative;
/// a body run without one can still identify the calling pack or a compiled declaration.
fn setting_actor(cx: &ActContext, facts: &CoreFacts<'_>) -> Result<Actor, Refusal> {
    use core_decls::grant::{HolderKind, pack_holder};

    match cx.actor.kind {
        HolderKind::Person => Ok(Actor::Person(cx.actor.id)),
        HolderKind::Machine => Ok(Actor::Machine(cx.actor.id)),
        HolderKind::Pack => {
            let pins = facts.folded.active_in_force_pins();
            let matches = |name: &&Name| pack_holder(name) == cx.actor;
            let name = if pins.is_empty() {
                facts
                    .called_by
                    .into_iter()
                    .chain(facts.tables.pins.iter().map(|pin| &pin.name))
                    .find(matches)
            } else {
                pins.keys().find(matches)
            };
            name.cloned().map(Actor::Pack).ok_or_else(|| {
                Refusal::new(
                    words::PACK_ACTOR_UNNAMED,
                    "no known pack matches the Setting actor",
                )
            })
        }
    }
}

/// Setting's `Kin` for `actor`: live granted children for a person, declared setting keys for
/// a pack.
fn setting_kin(actor: &Actor, facts: &CoreFacts<'_>) -> Kin {
    match actor {
        Actor::Person(id) => Kin {
            children: granted_children(core_people::PersonId(*id), facts)
                .into_iter()
                .map(|p| p.0)
                .collect(),
            pack_keys: Default::default(),
        },
        Actor::Pack(pack_name) => Kin {
            children: Default::default(),
            pack_keys: facts
                .tables
                .keys
                .all()
                .filter(|decl| facts.tables.keys.owner_of(&decl.name) == Some(pack_name))
                .map(|decl| decl.name.clone())
                .collect(),
        },
        Actor::Machine(_) => Kin::default(),
    }
}

fn read(cx: &ActContext, view: &dyn View, input: &[u8], facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    let key: Name = args(&read_decl(), cx, input)?;
    read_one(cx, view, facts, key, &read_at(view, cx, facts)?, None)
}

fn read_item(cx: &ActContext, view: &dyn View, input: &[u8], facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    let a: ItemKey = args(&read_item_decl(), cx, input)?;
    let item = item_within_reach(cx, view, facts, &a.key, a.item);
    let at = ReadAt { item, ..read_at(view, cx, facts)? };
    read_one(cx, view, facts, a.key, &at, None)
}

/// The item a read at an item names, for one key. An item's row beyond the caller's reach is, for Setting's reader,
/// not there (`WithinReach`): the read answers as for an item that has no row, the same value and the same source.
/// An item's row sits at the level of the whole vault, so the reach is Grant's answer there and never the place of the call.
fn item_within_reach(
    cx: &ActContext,
    view: &dyn View,
    facts: &CoreFacts<'_>,
    key: &Name,
    item: core_base::fingerprint::Id,
) -> Option<core_base::fingerprint::Id> {
    let place = SettingPlace::Item(item);
    let value_row = core_setting::value_row_key(key, &place);
    let pin_row = core_setting::pin_value_row_key(key, &place);
    let has_value = view.get(&value_row).is_some();
    let has_pin = view.get(&pin_row).is_some();
    if !has_value && !has_pin {
        return Some(item);
    }
    let reach = crate::core_body::within_reach(cx, view, facts, powers::READ);
    let value_ok = !has_value || reach.get(&value_row).is_some();
    let pin_ok = !has_pin || reach.get(&pin_row).is_some();
    (value_ok && pin_ok).then_some(item)
}

fn read_one(
    cx: &ActContext,
    view: &dyn View,
    facts: &CoreFacts<'_>,
    key: Name,
    at: &ReadAt,
    row: Option<&core_rows::store::Row>,
) -> Result<CoreAnswer, Refusal> {
    let mut context = context_for(cx, facts);
    if let Some(row) = row {
        context = context.contributed_by(row);
    }
    if facts.tables.keys.require(&key)?.admits(core_setting::PlaceKind::Circle) {
        context.access = circle_access(cx, facts, &at.chain);
    }
    let f = context.value_in_force(view, &facts.tables.keys, &key, at)?;
    Ok(read_answer(&in_force(view, facts, key, f)?))
}

fn list(cx: &ActContext, view: &dyn View, input: &[u8], facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    let Nothing = args(&list_decl(), cx, input)?;
    list_all(cx, view, facts, &read_at(view, cx, facts)?, None)
}

fn list_item(cx: &ActContext, view: &dyn View, input: &[u8], facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    let item: core_base::fingerprint::Id = args(&list_item_decl(), cx, input)?;
    list_all(cx, view, facts, &read_at(view, cx, facts)?, Some(item))
}

fn list_all(
    cx: &ActContext,
    view: &dyn View,
    facts: &CoreFacts<'_>,
    at: &ReadAt,
    item: Option<core_base::fingerprint::Id>,
) -> Result<CoreAnswer, Refusal> {
    let mut context = context_for(cx, facts);
    let keys = &facts.tables.keys;
    if keys.iter().any(|k| k.admits(core_setting::PlaceKind::Circle)) {
        context.access = circle_access(cx, facts, &at.chain);
    }
    list_each(view, facts, |key| {
        if let Some(item) = item {
            let item = item_within_reach(cx, view, facts, key, item);
            context.value_in_force(view, keys, key, &ReadAt { item, ..at.clone() })
        } else {
            context.value_in_force(view, keys, key, at)
        }
    })
}

fn list_each(view: &dyn View, facts: &CoreFacts<'_>, read: impl Fn(&Name) -> Result<core_setting::InForce, Refusal>) -> Result<CoreAnswer, Refusal> {
    let keys = &facts.tables.keys;
    let mut out = Vec::with_capacity(keys.len());
    for decl in keys.iter() {
        out.push(in_force(view, facts, decl.name.clone(), read(&decl.name)?)?);
    }
    Ok(read_answer(&out))
}

/// The mark in force for a judgement here. In a rooted vault it is the one the Owner's signed moves give (Setting's part
/// of the fold), so a row of `setting.mark` no move stands behind is nobody's word; with no root the row is the state.
fn mark_now(view: &dyn View, facts: &CoreFacts<'_>, key: &Name) -> Result<SetBy, Refusal> {
    let keys = &facts.tables.keys;
    if !facts.folded.rooted {
        return core_setting::mark_in_force(view, keys, key);
    }
    Ok(facts.folded.setting.mark(key).unwrap_or(keys.require(key)?.set_by))
}

fn expect_as_seen(view: &dyn View, key: RowKey, batch: Batch) -> Batch {
    let is = view.get(&key).map_or(Expected::Absent, |row| Expected::Version(row.version()));
    batch.expect(key, is)
}

fn authority<'a>(view: &'a dyn View, facts: &'a CoreFacts<'_>) -> SettingAuthority<'a> {
    SettingAuthority::live(
        facts.folded,
        &facts.tables.keys,
        view,
        facts.times.authority,
    )
}

// The Gate has already judged every holder. Recheck the actor at the write and
// bind the commit to the observed mark and Grant so a concurrent revocation wins.
#[allow(clippy::too_many_arguments)]
fn may_change(
    cx: &ActContext,
    view: &dyn View,
    facts: &CoreFacts<'_>,
    act_kind: &Name,
    key: &Name,
    place: &SettingPlace,
    is_row: bool,
    mode: WriteMode,
) -> Result<(MayChange, Batch), Refusal> {
    let is_pin = mode == WriteMode::Pin;
    let mark = mark_now(view, facts, key)?;
    let decl = facts.tables.keys.require(key)?;
    let auth = authority(view, facts);
    let is_owner = auth.holder_is_owner_for_write(
        cx.actor,
        act_kind,
        key,
        place,
        Some(cx.place),
        true,
        is_pin,
    );
    if is_pin {
        if auth.pin_write_suppressed(cx.actor, act_kind, key, place, Some(cx.place), true) {
            return Err(Refusal::new(
                core_grant::words::MISSING_POWER,
                format!("an active Limit suppresses Setting Pin changes on {key}"),
            ));
        }
        if mark == SetBy::Normal {
            let once_vault_ok = matches!(
                facts.grant_basis(),
                core_decls::grant::GrantBasis::Once { ask }
                    if !facts.folded.rooted
                        || facts
                            .folded
                            .once_yes
                            .for_ask(&core_checkin::AskId(*ask))
                            .is_some_and(|e| e.spent_by.is_none() && e.yes.reach == Reach::Vault)
            );
            let allowed = is_owner
                || once_vault_ok
                || auth.normal_pin_grant_live(
                    cx.actor,
                    act_kind,
                    key,
                    place,
                    Some(cx.place),
                    true,
                );
            if !allowed {
                return Err(Refusal::new(
                    core_grant::words::MISSING_POWER,
                    format!("Setting Pin changes on {key} require Reach::Vault authority"),
                ));
            }
        }
    }
    let grant_reach = if is_pin || (!is_row && facts.folded.rooted && decl.sync == Sync::Vault) {
        Reach::Vault
    } else {
        Reach::At(cx.place)
    };
    let owner_grants: Vec<OwnerGrant> = match mark {
        SetBy::Risky if !is_owner => auth.owner_grants_for_write(
            cx.actor,
            act_kind,
            key,
            place,
            Some(cx.place),
            true,
            &grant_reach,
            is_pin,
        ),
        _ => Vec::new(),
    };
    let verdict = core_setting::may_change(key, mark, &Caller { is_owner, owner_grants: &owner_grants })?;
    let batch = expect_as_seen(view, core_setting::mark_row_key(key), Batch::new());
    let batch = match &verdict {
        MayChange::UnderOwnerGrant(id) => expect_as_seen(view, RowKey::by_id(core_grant::rows::TABLE_GRANT, *id), batch),
        MayChange::Ordinary | MayChange::Owner => batch,
    };
    Ok((verdict, batch))
}

/// A value at an item is set only for an item that exists: the row of the family's item (a line's, for `line.cap`).
// TRIAL[join-setting-item-table]: a `KeyDecl` does not name the table of its family's items; the one family of this build is Line's, named here.
fn item_exists(view: &dyn View, key: &Name, place: &SettingPlace) -> Result<(), Refusal> {
    let SettingPlace::Item(item) = place else { return Ok(()) };
    if *key != core_line::KEY_CAP || view.get(&core_line::line_key(&core_line::LineId(*item))).is_some() {
        return Ok(());
    }
    Err(Refusal::new(core_line::words::NO_SUCH_LINE, format!("the setting key {key} is set at a line, and no line of that id is here")))
}

/// A set (`value: Some`) or a clear (`None`) of one slot. `row`: the row the act names, for a slot at a row; such a
/// change is a stored row of this machine in every vault and is never signed.
#[allow(clippy::too_many_arguments)]
fn change(
    cx: &ActContext,
    view: &dyn View,
    facts: &CoreFacts<'_>,
    key: Name,
    place: SettingPlace,
    value: Option<Value>,
    row: Option<&core_setting::RowPlace>,
    proof: Option<GovernanceProof>,
    mode: WriteMode,
) -> Result<CoreAnswer, Refusal> {
    let actor = setting_actor(cx, facts)?;
    let kin = setting_kin(&actor, facts);
    let context = slot_fits(cx, facts, &place, row, Some(&kin))?;
    let keys = &facts.tables.keys;
    require_own_admission(facts, &key)?;
    let is_pin = mode == WriteMode::Pin;
    let class = context.classify_change_with_mode(
        view, keys, &actor, &kin, &key, place, value.as_ref(), mode,
    )?;
    // A machine's level has Machine's guard on every path (RP-8): the picked home keeps everything, so a generic set
    // or clear of the level at its slot is judged as the verb `machine.set_residence` is. A clear returns to the default.
    if let (true, SettingPlace::Machine(machine)) = (key == core_machine::KEY_RESIDENCE, place) {
        let level = core_machine::ResidenceLevel::of_value(value.as_ref().unwrap_or(&keys.require(&key)?.default))?;
        core_machine::home_keeps_everything(&facts.folded.machine, &core_machine::MachineId(machine), level)?;
    }
    if key == core_machine::KEY_MCP_HTTP_LISTEN {
        let default = &keys.require(&key)?.default;
        core_machine::LoopbackListen::of_value(value.as_ref().unwrap_or(default))?;
    }
    // Setting's own checks of the key, the place and the value's type are its row moves'; their batch
    // is the row write, kept only when the change is a row.
    // A key whose owning notion supplies a check is told who signs: the Owner, or anyone else whose change counts.
    // In a rooted vault the check is asked of Setting's part of the folded state, on the values the fold of this act
    // will hand it: an act the fold would not count is refused here, before it is drafted and signed.
    let auth = authority(view, facts);
    let owner = auth.holder_is_owner_for_write(
        cx.actor,
        &core_setting::ACT_SET,
        &key,
        &place,
        Some(cx.place),
        true,
        is_pin,
    );
    let signer = if owner {
        ChangeSigner::Owner
    } else {
        ChangeSigner::UnderGrant
    };
    let folded = facts.folded.rooted.then_some(&*facts.folded.setting).filter(|_| row.is_none());
    let row_write = match (mode, &value) {
        (WriteMode::Value, Some(v)) => {
            core_setting::set_as(view, keys, &key, place, v.clone(), signer, folded)?
        }
        (WriteMode::Value, None) => {
            core_setting::clear_as(view, keys, &key, place, signer, folded)?
        }
        (WriteMode::Pin, Some(v)) => {
            core_setting::pin_as(view, keys, &key, place, v.clone(), signer, folded)?
        }
        (WriteMode::Pin, None) => {
            core_setting::clear_pin_as(view, keys, &key, place, signer, folded)?
        }
    };
    // The mark of the key: who may change it. What the verdict relied on is expected by the commit on both paths.
    let slot = SlotId {
        key: key.clone(),
        place,
    };
    let setting = &facts.folded.setting;
    let write = || match mode {
        WriteMode::Value => {
            let seen = setting.heads(&slot);
            match &value {
                Some(v) => SlotWrite::set(key.clone(), place, v, seen),
                None => SlotWrite::clear(key.clone(), place, seen),
            }
        }
        WriteMode::Pin => {
            let seen = setting.pin_heads(&slot);
            match &value {
                Some(v) => SlotWrite::pin_set(key.clone(), place, v, seen),
                None => SlotWrite::pin_clear(key.clone(), place, seen),
            }
        }
    };
    let (verdict, relied_on) = if let Some(proof) = &proof {
        let actor = cx
            .actor
            .as_person()
            .filter(|_| facts.folded.rooted && facts.called_by.is_none() && cx.actor == cx.for_whom)
            .ok_or_else(|| {
                Refusal::new(
                    core_setting::words::BOUND_REFUSED,
                    "a governor signs their own edit",
                )
            })?;
        facts.folded.with_governance(
            view,
            keys,
            &key,
            cx.place,
            actor,
            owner,
            facts.times.authority,
            None,
            |at| setting.check_governance(at, &write(), proof),
        )?;
        let verdict = match proof {
            GovernanceProof::Vote { version } | GovernanceProof::Decide { version, .. } => {
                MayChange::UnderOwnerGrant(*version)
            }
            _ => MayChange::Owner,
        };
        (
            verdict,
            expect_as_seen(view, core_setting::mark_row_key(&key), Batch::new()),
        )
    } else {
        if setting.delegation(&slot, None).is_some() {
            let word = if owner {
                core_setting::words::GOVERNANCE_RECOVERY_PENDING
            } else {
                core_setting::words::BOUND_REFUSED
            };
            return Err(Refusal::new(
                word,
                "this scoped slot needs its signed governance proof",
            ));
        }
        may_change(cx, view, facts, &core_setting::ACT_SET, &key, &place, row.is_some(), mode)?
    };
    if value.is_some() {
        item_exists(view, &key, &place)?;
    }
    let under = match verdict {
        MayChange::UnderOwnerGrant(id) => Some(id),
        MayChange::Ordinary | MayChange::Owner => None,
    };
    let listed = |batch: Batch| match mode {
        WriteMode::Value => {
            let of = core_setting::value_change(view, keys, &key, place, value.as_ref())?;
            core_setting::record_change(view, keys, batch, &key, of, under)
        }
        WriteMode::Pin => {
            let of = core_setting::pin_change(view, keys, &key, place, value.as_ref())?;
            core_setting::record_pin_change(view, keys, batch, &key, of, under)
        }
    };
    // CHOICE[C49]: with no root a change is a row of this one machine; once rooted, a vault key changes only by a signed act.
    let signed = row.is_none() && facts.folded.rooted && keys.require(&key)?.sync == Sync::Vault;
    let out = Change { direction: class.direction, relation: class.relation, signed };
    if !signed {
        return Ok(answer(&out, listed(relied_on.and(row_write))?));
    }
    if facts.signer.is_none() {
        return Err(Refusal::new(crate::words::NO_KEY_HERE, "a change of a vault's Setting is signed, and no key of the actor's is kept here"));
    }
    // A person's signed change is listed here: Setting's fold counts it in full (the Owner's, one under the Owner's Grant
    // that names a risky key, and a normal key's under the power to set, by the same Grants as the act knew them).
    // TRIAL[join-change-list-1]: a machine's signed change is counted by its proofs (a move to the stricter on its own row, else a proposal) and is not listed here; the fold's views would add the entry where the projection moves a row.
    let vote = matches!(proof, Some(GovernanceProof::Vote { .. }));
    let batch = if !vote && cx.actor.as_person().is_some() {
        listed(relied_on)?
    } else {
        relied_on
    };
    let payload = SettingActPayload {
        writes: vec![write()],
    };
    let bytes = match proof {
        None => payload.encode_at(&context),
        Some(proof) => payload.encode_governed(cx.place, &proof),
    };
    let draft = ActDraft {
        kind: core_setting::ACT_SET,
        payload: bytes,
    };
    Ok(CoreAnswer {
        output: encode(&out),
        batch,
        acts: vec![draft],
    })
}

fn require_own_admission(facts: &CoreFacts<'_>, key: &Name) -> Result<(), Refusal> {
    // The row stamp names the outer caller. A nested act must never admit an import for them.
    if let Some(pack) = facts.called_by
        && facts
            .tables
            .keys
            .require(key)
            .is_ok_and(core_decls::setting::is_import_settles_key)
    {
        return Err(Refusal::new(
            super::words::ADMISSION_NOT_OWN_ACT,
            format!(
                "the key {key} admits an import and is set only in an act of the caller's own, not by the body of {pack}"
            ),
        ));
    }
    Ok(())
}

/// The slot state on the permissions screen. Rollback reads the vault's own change list,
/// never a prior value supplied by a manifest or by the client.
pub(crate) fn install_diff(
    cx: &ActContext,
    view: &dyn View,
    facts: &CoreFacts<'_>,
    decl: &core_pack_api::Declaration,
    rollback: Option<core_base::fingerprint::Id>,
) -> Result<Vec<core_pack_api::declaration::InstallSetting>, Refusal> {
    use core_pack_api::declaration::InstallSetting;
    if decl.overrides().next().is_none() && rollback.is_none() {
        return Ok(Vec::new());
    }
    let place = SettingPlace::Vault;
    slot_fits(cx, facts, &place, None, None)?;
    let stale = || {
        Refusal::new(
            core_gate_read::words::STALE,
            "the binding changed or is unsettled; review the install again",
        )
    };
    let changes: Vec<_> = rollback
        .into_iter()
        .flat_map(|id| {
            view.scan(&core_setting::TABLE_CHANGE, b"")
                .into_iter()
                .filter(move |(_, row)| row.stamp.basis == id)
                .filter_map(|(_, row)| row.read_in_form::<core_setting::ChangeRow>().ok())
        })
        .collect();
    if rollback.is_some()
        && !changes
            .iter()
            .any(|line| decl.overrides().any(|(key, _)| key == &line.key))
    {
        return Err(stale());
    }
    // The install power cannot stand in for the vault-wide power needed by Setting's fold.
    // A proposal is not a standing power to write, even on a normal key.
    let auth = authority(view, facts);
    let setting_grant = if auth.holder_is_owner_for_act(cx.actor, &core_setting::ACT_BATCH)
        && auth.holder_is_owner_for_act(cx.actor, &core_setting::ACT_SET)
        && decl.overrides().all(|(k, _)| {
            auth.holder_is_owner_for_slot(
                cx.actor,
                &core_setting::ACT_BATCH,
                k,
                &place,
                Some(cx.place),
                true,
            )
        }) {
        None
    } else {
        if auth.act_suppressed(cx.actor, &core_setting::ACT_BATCH)
            || decl.overrides().any(|(k, _)| {
                auth.slot_write_suppressed(
                    cx.actor,
                    &core_setting::ACT_BATCH,
                    k,
                    &place,
                    Some(cx.place),
                    true,
                )
            })
        {
            return Err(Refusal::new(
                core_grant::words::MISSING_POWER,
                "setting batch write is suppressed by an active Limit",
            ));
        }
        match auth.set_grant_at(cx.actor, &Reach::Vault) {
            SetGrantVerdict::Allowed(grant) => grant,
            SetGrantVerdict::ProposalOnly => return Err(stale()),
            SetGrantVerdict::Refused(err) => return Err(err),
        }
    };
    let keys = &facts.tables.keys;
    decl.overrides()
        .map(|(key, requested)| {
            let target = keys.require(key)?;
            let under =
                match may_change(
                    cx,
                    view,
                    facts,
                    &core_setting::ACT_BATCH,
                    key,
                    &place,
                    false,
                    WriteMode::Value,
                )?.0 {
                MayChange::UnderOwnerGrant(id) => Some(id),
                MayChange::Owner => None,
                MayChange::Ordinary => setting_grant,
            };
            let core_setting::DefaultRead::Accepted(seed) =
                core_setting::read_default(view, target)
            else {
                return Err(stale());
            };
            if decl
                .replaces
                .iter()
                .any(|r| &r.target == key && r.compatibility != seed)
            {
                return Err(stale());
            }
            let row = view.get(&core_setting::slot_row_key(target, &place));
            let (before, heads) = if facts.folded.rooted && target.sync == Sync::Vault {
                let rev = facts.folded.setting.slot_revision(
                    &SlotId {
                        key: key.clone(),
                        place,
                    },
                    keys,
                )?;
                if !matches!(rev.standing, SlotStanding::Empty | SlotStanding::Settled) {
                    return Err(stale());
                }
                (rev.value, rev.heads)
            } else {
                let current = core_setting::value_in_force(view, keys, key, &ReadAt::vault())?;
                if !matches!(
                    current.standing,
                    SlotStanding::Empty | SlotStanding::Settled
                ) {
                    return Err(stale());
                }
                (row.as_ref().map(|_| current.value), Vec::new())
            };
            // Unchanged requests had no effect to reverse. Leave them alone.
            let after = if let Some(id) = rollback.filter(|_| changes.iter().any(|c| &c.key == key))
            {
                if !row.as_ref().is_some_and(|r| r.stamp.basis == id)
                    || before.as_ref() != Some(&requested)
                {
                    return Err(stale());
                }
                changes
                    .iter()
                    .find_map(|line| match &line.of {
                        ChangeOf::Value {
                            place: SettingPlace::Vault,
                            from,
                            to,
                            ..
                        } if line.key == *key && to == &before => Some(from.clone()),
                        _ => None,
                    })
                    .ok_or_else(stale)?
            } else if rollback.is_some() {
                before.clone()
            } else {
                Some(requested)
            };
            let guard = core_checkin::GuardedEffect::ALL
                .into_iter()
                .find(|g| g.switch_key().as_ref() == Some(key))
                .map(core_checkin::GuardedEffect::name);
            Ok(InstallSetting {
                key: key.clone(),
                seed,
                before,
                after,
                guard,
                risky: mark_now(view, facts, key)? == SetBy::Risky,
                heads,
                version: row.map(|r| r.version()),
                under,
            })
        })
        .collect()
}

/// Join exactly the ordinary change path, including signed writes, mark and Grant expectations
/// and the vault change list. No independent call, and no batch escapes on a later refusal.
pub(crate) fn install_change(
    cx: &ActContext,
    view: &dyn View,
    facts: &CoreFacts<'_>,
    line: &core_pack_api::declaration::InstallSetting,
) -> Result<CoreAnswer, Refusal> {
    let mut out = change(
        cx,
        view,
        facts,
        line.key.clone(),
        SettingPlace::Vault,
        line.after.clone(),
        None,
        None,
        WriteMode::Value,
    )?;
    let target = facts.tables.keys.require(&line.key)?;
    out.batch = out.batch.expect(
        core_setting::slot_row_key(target, &SettingPlace::Vault),
        line.version.map_or(Expected::Absent, Expected::Version),
    );
    if !line.risky
        && let Some(id) = line.under
    {
        out.batch = expect_as_seen(
            view,
            RowKey::by_id(core_grant::rows::TABLE_GRANT, id),
            out.batch,
        );
    }
    out.batch = expect_as_seen(view, core_setting::default_row_key(&line.key), out.batch);
    Ok(out)
}

/// What a verb that changes a Setting changes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Changed {
    /// The value at a slot of this key, set or cleared.
    Value(Name),
    /// An explicit Pin override at a slot of this key, set or cleared.
    Pin(Name),
    /// Every key in an approved install, including a reversal.
    Install(Vec<Name>),
    /// The mark, risky or normal, of this key.
    Mark(Name),
}

fn read_args<T: serde::de::DeserializeOwned>(args: &[u8]) -> Option<T> {
    postcard::from_bytes(args).ok()
}

/// THE ONE LIST of the core's verbs that change a Setting: the verb, whether it moves the key's MARK (else it sets
/// or clears a value), and the reader of the key its arguments name. A new verb that changes a Setting is a row
/// here and nowhere else: the door's judgement of who may change a key, its card T23 check and
/// [`crate::core_body::reaches`] all read this list.
const CHANGERS: [(Name, bool, fn(&[u8]) -> Option<Name>); 6] = [
    (SET, false, |args| read_args::<SlotValue>(args).map(|a| a.key)),
    (CLEAR, false, |args| read_args::<Slot>(args).map(|a| a.key)),
    (SET_AT_ROW, false, |args| read_args::<RowSlotValue>(args).map(|a| a.at.key)),
    (CLEAR_AT_ROW, false, |args| read_args::<RowSlot>(args).map(|a| a.key)),
    (SEAT_SLOT, false, |args| read_args::<SeatSlotWrite>(args).map(|_| KEY_MODEL_ROLES)),
    (MOVE_MARK, true, |args| read_args::<MarkMove>(args).map(|a| a.key)),
];

/// What `verb` changes of a Setting, read from the frame's own arguments; `None` for every verb outside
/// the one list and for arguments that do not read (the body then refuses them in its own word).
pub fn changed_by(verb: &Name, args: &[u8]) -> Option<Changed> {
    if *verb == core_pack::verbs::INSTALL {
        let consent: core_pack_api::declaration::InstallConsent =
            core_rows::form::decode(args).ok()?;
        let decl = core_pack_api::Declaration::decode(&consent.preview.declaration).ok()?;
        return Some(Changed::Install(
            decl.overrides().map(|(key, _)| key.clone()).collect(),
        ));
    }
    if *verb == SET {
        let (a, _, mode) = core_setting::decode_write_args::<SlotValue>(args).ok()?;
        return Some(match mode {
            WriteMode::Value => Changed::Value(a.key),
            WriteMode::Pin => Changed::Pin(a.key),
        });
    }
    if *verb == CLEAR {
        let (a, _, mode) = core_setting::decode_write_args::<Slot>(args).ok()?;
        return Some(match mode {
            WriteMode::Value => Changed::Value(a.key),
            WriteMode::Pin => Changed::Pin(a.key),
        });
    }
    let (_, mark, key_of) = CHANGERS.into_iter().find(|(v, _, _)| v == verb)?;
    key_of(args).map(|key| if mark { Changed::Mark(key) } else { Changed::Value(key) })
}

/// True for a verb of the one list that sets or clears a VALUE: its change is asked what it reaches ([`change_reaches`]).
pub fn changes_a_value(verb: &Name) -> bool {
    CHANGERS.into_iter().any(|(v, mark, _)| v == *verb && !mark)
}

/// What THIS set or clear reaches (card T15): Check-in's rule over the key's mark in force and the
/// direction of the change. A loosening of a risky key, or a change of one that cannot be compared,
/// is "a security control switched off"; a tightening and a normal key's change reach nothing. The
/// Gate asks it through [`crate::core_body::reaches`].
pub(crate) fn change_reaches(verb: &Name, cx: &ActContext, view: &dyn View, input: &[u8], facts: &CoreFacts<'_>) -> Result<std::collections::BTreeSet<Name>, Refusal> {
    let at_row = |at: RowSlot, value: Option<Value>| {
        row_slot(cx, view, facts, SET, &at).map(|(_, slot)| (at.key, slot, value, WriteMode::Value))
    };
    let (key, place, value, mode) = if *verb == SET {
        value_args::<SlotValue>(&set_decl(), cx, input)
            .map(|(a, _, mode)| (a.key, a.place, Some(a.value), mode))?
    } else if *verb == SET_AT_ROW {
        args::<RowSlotValue>(&set_at_row_decl(), cx, input).and_then(|a| at_row(a.at, Some(a.value)))?
    } else if *verb == CLEAR_AT_ROW {
        args::<RowSlot>(&clear_at_row_decl(), cx, input).and_then(|a| at_row(a, None))?
    } else if *verb == SEAT_SLOT {
        require_seat_signer(cx)?;
        let a: SeatSlotWrite = args(&seat_slot_decl(), cx, input)?;
        check_seat_place(&a.place)?;
        slot_fits(cx, facts, &a.place, None, None)?;
        let _ = may_change(
            cx,
            view,
            facts,
            &core_setting::ACT_SET,
            &KEY_MODEL_ROLES,
            &a.place,
            false,
            WriteMode::Value,
        )?;
        let (_, next_value, _) = seat_plan(view, facts, &a)?;
        (KEY_MODEL_ROLES, a.place, next_value, WriteMode::Value)
    } else {
        value_args::<Slot>(&clear_decl(), cx, input)
            .map(|(a, _, mode)| (a.key, a.place, None, mode))?
    };
    let actor = setting_actor(cx, facts)?;
    let kin = setting_kin(&actor, facts);
    let class = context_for(cx, facts).classify_change_with_mode(
        view,
        &facts.tables.keys,
        &actor,
        &kin,
        &key,
        place,
        value.as_ref(),
        mode,
    )?;
    Ok(core_checkin::setting_change_reaches(mark_now(view, facts, &key)?, class.direction))
}

/// Decodes `setting.set` / `setting.clear` arguments in all four canonical shapes:
/// 1. bare `T` -> `(T, None, WriteMode::Value)`,
/// 2. `(T, WriteMode)` -> `(T, None, mode)`,
/// 3. `(T, GovernanceProof)` -> `(T, Some(proof), WriteMode::Value)`,
/// 4. `(T, GovernanceProof, WriteMode)` -> `(T, Some(proof), mode)`.
/// Any malformed or non-canonical trailing bytes are strictly refused.
fn value_args<T: serde::Serialize + serde::de::DeserializeOwned>(
    decl: &VerbDecl,
    cx: &ActContext,
    input: &[u8],
) -> Result<(T, Option<GovernanceProof>, WriteMode), Refusal> {
    let bytes = super::frame_args(decl, cx, input)?;
    core_setting::decode_write_args::<T>(&bytes).map_err(|err| {
        if err.word == core_setting::words::ACT_UNREADABLE {
            Refusal::new(words::INPUT_UNREADABLE, err.why)
        } else {
            err
        }
    })
}

fn set(cx: &ActContext, view: &dyn View, input: &[u8], facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    let (a, proof, mode) = value_args::<SlotValue>(&set_decl(), cx, input)?;
    change(cx, view, facts, a.key, a.place, Some(a.value), None, proof, mode)
}

fn clear(cx: &ActContext, view: &dyn View, input: &[u8], facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    let (a, proof, mode) = value_args::<Slot>(&clear_decl(), cx, input)?;
    change(cx, view, facts, a.key, a.place, None, None, proof, mode)
}

fn read_at_row(cx: &ActContext, view: &dyn View, input: &[u8], facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    let a: RowSlot = args(&read_at_row_decl(), cx, input)?;
    let (row, slot, held) = row_slot_with_row(cx, view, facts, powers::READ, &a)?;
    // A person's own value at a row is read by that person or for them, as a person's value is at every place.
    if a.person.is_some() {
        slot_fits(cx, facts, &slot, Some(&row), None)?;
    }
    let chain = crate::core_body::chain_at(view, row.place())?;
    let at = ReadAt {
        chain, person: a.person, machine: Some(facts.machine), item: None, row: Some(row),
    };
    read_one(cx, view, facts, a.key, &at, Some(&held))
}

fn set_at_row(cx: &ActContext, view: &dyn View, input: &[u8], facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    let a: RowSlotValue = args(&set_at_row_decl(), cx, input)?;
    let (row, slot) = row_slot(cx, view, facts, SET, &a.at)?;
    change(
        cx,
        view,
        facts,
        a.at.key,
        slot,
        Some(a.value),
        Some(&row),
        None,
        WriteMode::Value,
    )
}

fn clear_at_row(cx: &ActContext, view: &dyn View, input: &[u8], facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    let a: RowSlot = args(&clear_at_row_decl(), cx, input)?;
    let (row, slot) = row_slot(cx, view, facts, SET, &a)?;
    change(cx, view, facts, a.key, slot, None, Some(&row), None, WriteMode::Value)
}

/// The bound source row resolved during preflight of a row-scoped Setting proposal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProposalBoundRow {
    pub kind: Name,
    pub row_key: RowKey,
    pub row_version: core_base::fingerprint::Id,
    pub row_place: core_rows::scope::Place,
}

/// Validated non-authority facts of a proposed Setting value edit, checked on the proposer's
/// narrowed view before any Check-in ask is opened (so unseen sources, out-of-place slots, and
/// invalid values are refused without leaking or holding).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProposalPreflight {
    pub key: Name,
    pub slot: SettingPlace,
    pub value: Option<Value>,
    pub row: Option<ProposalBoundRow>,
}

/// Runs Setting's non-authority checks (`args`, row visibility on the proposer's narrowed view,
/// `slot_fits`, `classify_change`, value/rule validation via `set_as`/`clear_as`, and
/// `item_exists`) while skipping `may_change` and local signer checks that belong to the current
/// holder who will accept and commit the edit.
pub fn preflight_proposal(
    verb: &Name,
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<ProposalPreflight, Refusal> {
    let (key, slot, value, row_place, bound_row) = if *verb == SET || *verb == CLEAR {
        let (slot, value, proof, mode) = if *verb == SET {
            let (a, proof, mode) = value_args::<SlotValue>(&set_decl(), cx, input)?;
            (
                Slot {
                    key: a.key,
                    place: a.place,
                },
                Some(a.value),
                proof,
                mode,
            )
        } else {
            let (a, proof, mode) = value_args::<Slot>(&clear_decl(), cx, input)?;
            (a, None, proof, mode)
        };
        if mode == WriteMode::Pin || proof.is_some() {
            return Err(Refusal::new(
                core_grant::words::MISSING_POWER,
                "Setting Pin overrides and governed edits cannot be proposed",
            ));
        }
        (slot.key, slot.place, value, None, None)
    } else if *verb == SET_AT_ROW || *verb == CLEAR_AT_ROW {
        let (at, value) = if *verb == SET_AT_ROW {
            let a: RowSlotValue = args(&set_at_row_decl(), cx, input)?;
            (a.at, Some(a.value))
        } else {
            (args::<RowSlot>(&clear_at_row_decl(), cx, input)?, None)
        };
        let (rp, slot, row) = row_slot_with_row(cx, view, facts, powers::READ, &at)?;
        let bound = ProposalBoundRow {
            kind: at.kind,
            row_key: at.row,
            row_version: row.version(),
            row_place: row.place,
        };
        (at.key, slot, value, Some(rp), Some(bound))
    } else {
        return Err(Refusal::new(
            words::OUTSIDE_THE_PLACE,
            format!("the verb {verb} is not a Setting value change"),
        ));
    };
    let actor = setting_actor(cx, facts)?;
    let kin = setting_kin(&actor, facts);
    let context = slot_fits(cx, facts, &slot, row_place.as_ref(), Some(&kin))?;
    let keys = &facts.tables.keys;
    require_own_admission(facts, &key)?;
    context.classify_change(view, keys, &actor, &kin, &key, slot, value.as_ref())?;
    if let (true, SettingPlace::Machine(machine)) = (key == core_machine::KEY_RESIDENCE, slot) {
        let level = core_machine::ResidenceLevel::of_value(
            value.as_ref().unwrap_or(&keys.require(&key)?.default),
        )?;
        core_machine::home_keeps_everything(
            &facts.folded.machine,
            &core_machine::MachineId(machine),
            level,
        )?;
    }
    if key == core_machine::KEY_MCP_HTTP_LISTEN {
        core_machine::LoopbackListen::of_value(
            value.as_ref().unwrap_or(&keys.require(&key)?.default),
        )?;
    }
    let folded = facts
        .folded
        .rooted
        .then_some(&*facts.folded.setting)
        .filter(|_| row_place.is_none());
    let _ = match &value {
        Some(v) => core_setting::set_as(view, keys, &key, slot, v.clone(), ChangeSigner::Owner, folded)?,
        None => core_setting::clear_as(view, keys, &key, slot, ChangeSigner::Owner, folded)?,
    };
    if value.is_some() {
        item_exists(view, &key, &slot)?;
    }
    Ok(ProposalPreflight {
        key,
        slot,
        value,
        row: bound_row,
    })
}

fn live_setting<'a>(
    view: &dyn View,
    facts: &'a CoreFacts<'_>,
) -> std::borrow::Cow<'a, core_setting::SettingPart> {
    if facts.folded.rooted {
        std::borrow::Cow::Borrowed(&facts.folded.setting)
    } else {
        std::borrow::Cow::Owned(core_setting::SettingPart::from_rows(view))
    }
}

fn stale_seat_slot() -> Refusal {
    Refusal::new(
        core_gate_read::words::STALE,
        "the model.roles slot changed since the observed heads were read or is not settled",
    )
}

fn check_seat_place(place: &SettingPlace) -> Result<(), Refusal> {
    if place.row().is_some() || matches!(place, SettingPlace::Item(_)) {
        return Err(Refusal::new(
            core_setting::words::PLACE_NOT_ADMITTED,
            "setting.seat_slot does not write at a row or item place",
        ));
    }
    Ok(())
}

/// Reads one slot's own value (none when absent and inherited), standing, and signed heads.
fn read_slot(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let a: Slot = args(&read_slot_decl(), cx, input)?;
    if a.place.row().is_some() {
        return Err(Refusal::new(
            core_setting::words::PLACE_NOT_ADMITTED,
            "setting.read_slot does not read a pack's row slot; use setting.read_at_row",
        ));
    }
    slot_fits(cx, facts, &a.place, None, None)?;
    if matches!(a.place, SettingPlace::Circle(_)) {
        let access = circle_access(cx, facts, &read_at(view, cx, facts)?.chain);
        if !access.may_identify() {
            return Err(Refusal::new(words::OUTSIDE_THE_PLACE, "circle slot not visible"));
        }
    }
    let keys = &facts.tables.keys;
    let decl = keys.require(&a.key)?;
    if !decl.admits(a.place.kind()) {
        return Err(Refusal::new(
            core_setting::words::PLACE_NOT_ADMITTED,
            format!("the setting key {} admits no value at {:?}", a.key, a.place.kind()),
        ));
    }
    // An item's slot sits at the level of the whole vault. Beyond the caller's reach it reads as
    // one never written, judged by that place and not by its row: the signed acts of a cleared
    // slot outlive the row, and their heads would tell of them.
    if matches!(a.place, SettingPlace::Item(_))
        && !crate::core_body::within_reach(cx, view, facts, powers::READ)
            .covers(&core_setting::store_place(&a.place))
    {
        return Ok(read_answer(&SlotRevision {
            key: a.key,
            place: a.place,
            value: None,
            standing: SlotStanding::Empty,
            heads: Vec::new(),
        }));
    }
    let rk = core_setting::slot_row_key(decl, &a.place);
    let row = view.get(&rk);
    let slot = SlotId { key: a.key.clone(), place: a.place };
    if facts.folded.rooted && decl.sync == Sync::Vault {
        let rev = facts.folded.setting.slot_revision(&slot, keys)?;
        return Ok(read_answer(&rev));
    }
    let (value, standing) = match &row {
        None => (None, SlotStanding::Empty),
        Some(r) => match r.read::<core_setting::ValueRow>() {
            Some(vr) if vr.key == a.key && vr.place == a.place => match vr.value {
                core_setting::RowValue::Set(v)
                    if vr.standing != SlotStanding::Unreadable
                        && core_setting::value_fits(decl, &v) =>
                {
                    (Some(v), vr.standing)
                }
                _ => (None, SlotStanding::Unreadable),
            },
            _ => (None, SlotStanding::Unreadable),
        },
    };
    let heads = if !facts.folded.rooted && decl.sync == Sync::Vault {
        row.map(|r| vec![r.stamp.basis]).unwrap_or_default()
    } else {
        Vec::new()
    };
    Ok(read_answer(&SlotRevision { key: a.key, place: a.place, value, standing, heads }))
}

/// What the Gate's seat step signs and commits for one `setting.seat_slot` call in a rooted vault.
pub struct PreparedSeatSlot {
    pub place: SettingPlace,
    pub role: String,
    pub seen: Vec<core_base::fingerprint::Id>,
    pub previous: SeatSlotPrevious,
    pub batch: Batch,
    pub draft: ActDraft,
}

/// Decodes the target before the Gate checks the observed heads.
pub fn seat_slot_place(cx: &ActContext, input: &[u8]) -> Result<SettingPlace, Refusal> {
    let a: SeatSlotWrite = args(&seat_slot_decl(), cx, input)?;
    Ok(a.place)
}

fn require_seat_signer(cx: &ActContext) -> Result<(), Refusal> {
    if cx.for_whom != cx.actor {
        return Err(Refusal::new(
            words::OUTSIDE_THE_PLACE,
            "setting.seat_slot must act for the signer themself",
        ));
    }
    Ok(())
}

fn seat_plan(
    view: &dyn View,
    facts: &CoreFacts<'_>,
    a: &SeatSlotWrite,
) -> Result<(SeatSlotPrevious, Option<Value>, SlotWrite), Refusal> {
    let slot = SlotId {
        key: KEY_MODEL_ROLES,
        place: a.place,
    };
    live_setting(view, facts)
        .plan_seat_slot(&slot, &facts.tables.keys, &a.seen, &a.role, &a.change)?
        .ok_or_else(stale_seat_slot)
}

struct SeatChange<'a> {
    context: core_setting::ReadContext<'a>,
    previous: SeatSlotPrevious,
    write: SlotWrite,
    batch: Batch,
}

fn seat_change<'a>(
    cx: &ActContext,
    view: &dyn View,
    facts: &CoreFacts<'a>,
    a: &SeatSlotWrite,
) -> Result<SeatChange<'a>, Refusal> {
    check_seat_place(&a.place)?;
    let context = slot_fits(cx, facts, &a.place, None, None)?;
    let key = KEY_MODEL_ROLES;
    let keys = &facts.tables.keys;
    let signed = facts.folded.rooted;
    if signed && keys.require(&key)?.sync == Sync::Install {
        return Err(Refusal::new(
            core_setting::words::INSTALL_KEY_DOES_NOT_TRAVEL,
            format!("the setting key {key} is install-local and cannot be signed"),
        ));
    }
    let (previous, next, write) = seat_plan(view, facts, a)?;
    let actor = setting_actor(cx, facts)?;
    let kin = setting_kin(&actor, facts);
    context.classify_change(view, keys, &actor, &kin, &key, a.place, next.as_ref())?;
    let signer = if authority(view, facts).holder_is_owner_for_slot(
        cx.actor,
        &core_setting::ACT_SET,
        &key,
        &a.place,
        Some(cx.place),
        true,
    ) {
        ChangeSigner::Owner
    } else {
        ChangeSigner::UnderGrant
    };

    // Run the key's value rules on both paths. For a signed change the fold writes
    // the row, so the batch only binds it to the observed revision.
    let folded = signed.then_some(&*facts.folded.setting);
    let row = match &next {
        Some(v) => core_setting::set_as(view, keys, &key, a.place, v.clone(), signer, folded)?,
        None => core_setting::clear_as(view, keys, &key, a.place, signer, folded)?,
    };
    let (verdict, relies) = may_change(
        cx,
        view,
        facts,
        &core_setting::ACT_SET,
        &key,
        &a.place,
        false,
        WriteMode::Value,
    )?;
    let mut batch = if signed {
        expect_as_seen(view, core_setting::value_row_key(&key, &a.place), relies)
    } else {
        relies.and(row)
    };
    if !signed || cx.actor.as_person().is_some() {
        let under = match verdict {
            MayChange::UnderOwnerGrant(id) => Some(id),
            MayChange::Ordinary | MayChange::Owner => None,
        };
        let change = core_setting::value_change(view, keys, &key, a.place, next.as_ref())?;
        batch = core_setting::record_change(view, keys, batch, &key, change, under)?;
    }
    Ok(SeatChange {
        context,
        previous,
        write,
        batch,
    })
}

/// Plans a signed change to one role at the observed revision of `model.roles`.
pub fn prepare_seat_slot(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<PreparedSeatSlot, Refusal> {
    let a: SeatSlotWrite = args(&seat_slot_decl(), cx, input)?;
    if !facts.folded.rooted {
        return Err(Refusal::new(
            crate::core_body::part_b::words::NEEDS_ROOT,
            "a signed seat slot change needs a rooted vault",
        ));
    }
    require_seat_signer(cx)?;
    let SeatChange {
        context,
        previous,
        write,
        batch,
    } = seat_change(cx, view, facts, &a)?;
    let seen = write.seen.clone();
    let payload = SettingActPayload { writes: vec![write] };
    Ok(PreparedSeatSlot {
        place: a.place,
        role: a.role,
        seen,
        previous,
        batch,
        draft: ActDraft { kind: core_setting::ACT_SET, payload: payload.encode_at(&context) },
    })
}

fn seat_slot(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    if facts.folded.rooted {
        return Err(Refusal::new(
            crate::core_body::part_b::words::BODY_NEEDS_SIGNED_ACT,
            "setting.seat_slot in a rooted vault is signed by the Gate's seat step",
        ));
    }
    require_seat_signer(cx)?;
    let a: SeatSlotWrite = args(&seat_slot_decl(), cx, input)?;
    let SeatChange {
        previous, batch, ..
    } = seat_change(cx, view, facts, &a)?;
    let out = SeatSlotDone {
        place: a.place,
        role: a.role,
        previous,
        heads: Vec::new(),
        signed: false,
    };
    Ok(answer(&out, batch))
}

/// The Owner moves a key's mark. Setting's rule refuses everyone else (`setting.mark_move_needs_owner`), whatever Grant they hold.
fn move_mark(cx: &ActContext, view: &dyn View, input: &[u8], facts: &CoreFacts<'_>) -> Result<CoreAnswer, Refusal> {
    let a: MarkMove = args(&move_mark_decl(), cx, input)?;
    slot_fits(cx, facts, &SettingPlace::Vault, None, None)?;
    let keys = &facts.tables.keys;
    let auth = authority(view, facts);
    let caller = Caller {
        is_owner: auth.holder_is_owner_for_act(cx.actor, &core_setting::ACT_MOVE_MARK),
        owner_grants: &[],
    };
    // Setting's rule refuses here on both paths; with no root its batch (the mark's row and the entry in the list) is the move.
    let row_move = core_setting::move_mark(view, keys, &a.key, a.to, &caller)?;
    if !facts.folded.rooted {
        return Ok(answer(&a.to, row_move));
    }
    // In a rooted vault the move is the Owner's signed act: the Gate signs it, Setting's fold judges it, and the mark's
    // row is the fold's view. A row of `setting.mark` that arrives from elsewhere is nobody's word.
    if facts.signer.is_none() {
        return Err(Refusal::new(crate::words::NO_KEY_HERE, "a move of a Setting's mark is signed, and no key of the actor's is kept here"));
    }
    let from = mark_now(view, facts, &a.key)?;
    let seen = expect_as_seen(view, core_setting::mark_row_key(&a.key), Batch::new());
    if from == a.to {
        return Ok(answer(&a.to, seen));
    }
    let batch = core_setting::record_change(view, keys, seen, &a.key, ChangeOf::Mark { from, to: a.to }, None)?;
    Ok(CoreAnswer { output: encode(&a.to), batch, acts: vec![ActDraft { kind: core_setting::ACT_MOVE_MARK, payload: a.encode() }] })
}

#[cfg(test)]
mod tests {
    use super::super::testing::{Bench, KEY_CAP, KEY_LOCAL, id, output, world};
    use super::*;
    use core_rows::scope::{Axis, Place};
    use core_people::PersonKind;
    use core_rows::store::Want;
    use core_setting::ValueRow;

    fn listed(batch: &Batch) -> Vec<core_setting::ChangeRow> {
        let entry = |w: &Want| match w {
            Want::Put(d) if d.key.table == core_setting::TABLE_CHANGE => core_rows::form::decode(&d.body).ok(),
            _ => None,
        };
        batch.wants.iter().filter_map(entry).collect()
    }

    const VAULT_CAP: Slot = Slot {
        key: KEY_CAP,
        place: SettingPlace::Vault,
    };

    fn cap(n: i64) -> SlotValue {
        SlotValue {
            key: KEY_CAP,
            place: SettingPlace::Vault,
            value: Value::Int(n),
        }
    }

    #[test]
    fn a_value_is_read_listed_set_and_cleared_as_rows_with_no_root() {
        let mut b = Bench::new();
        let ana = b.person("ana", PersonKind::Human);
        let read = |b: &mut Bench| b.ask::<ValueInForce>(&READ, ana, world(), &KEY_CAP);
        let first = read(&mut b);
        assert_eq!(first.value, Value::Int(10));
        assert_eq!(first.source, core_setting::Source::Default);
        let key = core_setting::value_row_key(&KEY_CAP, &SettingPlace::Vault);
        let change: Change = b.ask(&SET, ana, world(), &cap(4));
        assert_eq!(change.direction, Direction::Tightens);
        assert_eq!(change.relation, RowRelation::Other);
        assert!(!change.signed);
        let row: ValueRow = b.view().get(&key).unwrap().read().unwrap();
        assert_eq!(row.value, core_setting::RowValue::Set(Value::Int(4)));
        let now = read(&mut b);
        assert_eq!(now.value, Value::Int(4));
        let listed: Vec<ValueInForce> = b.ask(&LIST, ana, world(), &Nothing);
        assert_eq!(listed.len(), b.tables.keys.len());
        assert!(listed.contains(&now));
        let cleared: Change = b.ask(&CLEAR, ana, world(), &VAULT_CAP);
        assert_eq!(cleared.direction, Direction::Loosens);
        assert!(b.view().get(&key).is_none());
        assert_eq!(read(&mut b), first);
    }

    #[test]
    fn moving_the_mark_changes_both_reads_and_the_guarded_effect() {
        let (mut b, owner) = Bench::new().with_owner();
        let read = |b: &mut Bench| b.ask::<ValueInForce>(&READ, owner, world(), &KEY_CAP);
        let first = read(&mut b);
        assert_eq!(
            b.tables.keys.require(&KEY_CAP).unwrap().set_by,
            SetBy::Normal
        );
        assert_eq!(first.mark, Some(SetBy::Normal));
        let legacy = (
            KEY_CAP,
            Value::Int(10),
            core_setting::Source::Default,
            core_setting::SlotStanding::Settled,
        );
        let bytes = postcard::to_allocvec(&legacy).unwrap();
        let old: ValueInForce = postcard::from_bytes(&bytes).unwrap();
        assert_eq!(postcard::to_allocvec(&old).unwrap(), bytes);
        assert_eq!((old.value, old.mark), (Value::Int(10), None));

        assert!(b.reaches(&SET, owner, world(), &cap(40)).is_empty());
        let mark = MarkMove {
            key: KEY_CAP,
            to: SetBy::Risky,
        };
        let moved: SetBy = b.ask(&MOVE_MARK, owner, world(), &mark);
        assert_eq!(moved, SetBy::Risky);
        assert_eq!(read(&mut b).mark, Some(moved));
        let all: Vec<ValueInForce> = b.ask(&LIST, owner, world(), &Nothing);
        for entry in all {
            let expected = if entry.key == KEY_CAP {
                moved
            } else {
                b.tables.keys.require(&entry.key).unwrap().set_by
            };
            assert_eq!(entry.mark, Some(expected), "{}", entry.key);
        }
        let guard = [core_checkin::effects::SECURITY_CONTROL_OFF];
        assert_eq!(b.reaches(&SET, owner, world(), &cap(40)), guard);
        assert!(b.reaches(&SET, owner, world(), &cap(4)).is_empty());
        b.call(&SET, owner, world(), &cap(4)).unwrap();
        assert_eq!(b.reaches(&CLEAR, owner, world(), &VAULT_CAP), guard);
    }

    #[test]
    fn in_a_rooted_vault_a_vault_key_is_a_signed_act_and_a_machine_key_a_row() {
        let mut b = Bench::new();
        let ana = b.person("ana", PersonKind::Human);
        b.folded.rooted = true;
        let looser = SlotValue { key: KEY_CAP, place: SettingPlace::Vault, value: Value::Int(50) };
        assert_eq!(b.call(&SET, ana, world(), &looser).unwrap_err().word, crate::words::NO_KEY_HERE);
        let mut keys = core_secret::Keystore::in_memory();
        let handle = keys.generate();
        b.signer = keys.public(&handle);
        let answer = b.call(&SET, ana, world(), &looser).unwrap();
        let change: Change = output(&answer);
        assert_eq!(change, Change { direction: Direction::Loosens, relation: RowRelation::Other, signed: true });
        // The fold writes the value. Only the mark expectation and change entry are local.
        assert_eq!((answer.batch.wants.len(), listed(&answer.batch).len()), (1, 1));
        let [expected] = answer.batch.expects.as_slice() else { panic!("one expectation") };
        assert_eq!((&expected.key, &expected.is), (&core_setting::mark_row_key(&KEY_CAP), &Expected::Absent));
        let [draft] = answer.acts.as_slice() else { panic!("one signed act is asked for") };
        assert_eq!(draft.kind, core_setting::ACT_SET);
        let payload = SettingActPayload::decode(&draft.payload).unwrap();
        assert_eq!(payload.writes, vec![SlotWrite::set(KEY_CAP, SettingPlace::Vault, &Value::Int(50), Vec::new())]);
        let local = SlotValue { key: KEY_LOCAL, place: SettingPlace::Machine(b.machine), value: Value::Bool(false) };
        let answer = b.call(&SET, ana, world(), &local).unwrap();
        assert!(!output::<Change>(&answer).signed);
        assert!(answer.acts.is_empty() && !answer.batch.is_empty());
    }

    #[test]
    fn only_an_owner_can_move_a_mark_and_a_delegated_write_binds_its_grant() {
        let (mut b, owner) = Bench::new().with_owner();
        let member = b.person("member", PersonKind::Human);
        let mark = |to| MarkMove { key: KEY_CAP, to };
        b.call(&MOVE_MARK, owner, world(), &mark(SetBy::Risky))
            .unwrap();
        let denied = b
            .call(&MOVE_MARK, member, world(), &mark(SetBy::Normal))
            .unwrap_err();
        assert_eq!(denied.word, core_setting::words::MARK_NEEDS_OWNER);
        let denied = b.call(&SET, member, world(), &cap(4)).unwrap_err();
        assert_eq!(denied.word, core_setting::words::RISKY_NEEDS_OWNER);

        let power = core_grant::setting_key_power(&KEY_CAP).unwrap();
        b.give(owner, member, [power], Reach::Vault);
        let id = b.folded.grant.standing_of(&member)[0].id.0;
        let answer = b.call(&SET, member, world(), &cap(4)).unwrap();
        let mark = core_setting::mark_row_key(&KEY_CAP);
        let grant = RowKey::by_id(core_grant::rows::TABLE_GRANT, id);
        for key in [mark, grant] {
            let version = Expected::Version(b.view().get(&key).unwrap().version());
            let seen = answer.batch.expects.iter().find(|e| e.key == key).unwrap();
            assert_eq!(seen.is, version);
        }
        let changes = listed(&answer.batch);
        assert_eq!(changes.len(), 1);
        assert_eq!(changes[0].under, Some(id));
    }

    #[test]
    fn a_value_of_the_wrong_type_is_refused_by_setting() {
        let mut b = Bench::new();
        let ana = b.person("ana", PersonKind::Human);
        let wrong = SlotValue {
            value: Value::Bool(true),
            ..cap(4)
        };
        assert!(b.call(&SET, ana, world(), &wrong).is_err());
    }

    #[test]
    fn item_rows_and_pins_out_of_reach_answer_exactly_like_missing_items() {
        use core_setting::Source;
        const ITEM: Name = Name::new("setting.trial_item_cap");
        let mut decl = core_declaration();
        decl.keys.push(
            KeyDecl::new(
                ITEM,
                Value::Int(10),
                Value::Int(0),
                CompareRule::SmallerIsStricter,
            )
            .at(&[PlaceKind::Vault, PlaceKind::Item]),
        );
        let (mut b, owner) = Bench::of(&decl).with_owner();
        let reader = b.person("reader", PersonKind::Human);
        let elsewhere = Place::whole_world(id("elsewhere"));
        let missing = id("missing");
        for (item, pin) in [(id("item"), false), (id("pinned"), true)] {
            let place = SettingPlace::Item(item);
            let value = Value::Int(4);
            let source = if pin {
                b.call(
                    &SET,
                    owner,
                    world(),
                    &SlotValue::pin(ITEM, place, value.clone()),
                )
                .unwrap();
                Source::Pin(place)
            } else {
                b.call(
                    &SET,
                    owner,
                    world(),
                    &SlotValue {
                        key: ITEM,
                        place,
                        value: value.clone(),
                    },
                )
                .unwrap();
                Source::Row(place)
            };
            let view = b.view();
            assert_eq!(
                view.get(&core_setting::pin_value_row_key(&ITEM, &place))
                    .is_some(),
                pin
            );
            assert_eq!(
                view.get(&core_setting::value_row_key(&ITEM, &place))
                    .is_some(),
                !pin
            );
            for name in [READ_ITEM, LIST_ITEM] {
                let mut ask = |actor, at, item| {
                    if name == READ_ITEM {
                        b.call(&name, actor, at, &ItemKey { key: ITEM, item })
                    } else {
                        b.call(&name, actor, at, &item)
                    }
                };
                let hidden = ask(reader, elsewhere, item).map(|r| r.output);
                assert_eq!(hidden, ask(reader, elsewhere, missing).map(|r| r.output));
                let found = ask(owner, world(), item).unwrap();
                assert_ne!(Ok(found.output.clone()), hidden);
                assert_eq!(ask(owner, elsewhere, item).unwrap().output, found.output);
                let entry = if name == READ_ITEM {
                    output(&found)
                } else {
                    output::<Vec<ValueInForce>>(&found)
                        .into_iter()
                        .find(|v| v.key == ITEM)
                        .unwrap()
                };
                assert_eq!(entry.value, value);
                assert_eq!(entry.source, source);
            }
        }
    }

    #[test]
    fn a_generic_set_of_the_level_of_the_picked_home_is_refused() {
        use core_machine::{MachineClass, MachineId, MachineRecord, MachineStanding, Residence};
        let (mut b, owner) = Bench::new().with_owner();
        let mut ks = core_secret::Keystore::in_memory();
        let h = ks.generate();
        let this = MachineId(b.machine);
        b.folded.machine.admit(MachineRecord { id: this, key: ks.public(&h).unwrap(), class: MachineClass::Yours, residence: Residence(6), standing: MachineStanding::In });
        let slot = SettingPlace::Machine(b.machine);
        let thin = SlotValue { key: core_machine::KEY_RESIDENCE, place: slot, value: Value::Int(1) };
        b.call(&SET, owner, world(), &thin).expect("a machine that is not the home takes a lower level");
        b.folded.machine.set_home(this);
        assert_eq!(b.call(&SET, owner, world(), &thin).unwrap_err().word, core_machine::words::HOME_KEEPS_EVERYTHING);
        let back = Slot { key: core_machine::KEY_RESIDENCE, place: slot };
        assert_eq!(b.call(&CLEAR, owner, world(), &back).unwrap_err().word, core_machine::words::HOME_KEEPS_EVERYTHING, "a clear returns to the default, which is not everything");
    }

    #[test]
    fn mcp_http_listen_refuses_non_loopback_addresses() {
        let (mut b, owner) = Bench::new().with_owner();
        let slot = SettingPlace::Machine(b.machine);
        let bad_addrs = [
            "0.0.0.0:8080",
            "[::]:8080",
            "192.0.2.1:8080",
            "localhost:8080",
            "/tmp/mcp.sock",
        ];
        for bad in bad_addrs {
            let set = SlotValue {
                key: core_machine::KEY_MCP_HTTP_LISTEN,
                place: slot,
                value: Value::Text(bad.into()),
            };
            assert_eq!(
                b.call(&SET, owner, world(), &set).unwrap_err().word,
                core_machine::words::MCP_HTTP_NOT_LOOPBACK,
                "expected refusal for {bad:?}"
            );
        }
        let ok = SlotValue {
            key: core_machine::KEY_MCP_HTTP_LISTEN,
            place: slot,
            value: Value::Text("127.0.0.1:41234".into()),
        };
        b.call(&SET, owner, world(), &ok).expect("loopback address admitted");
        let clear = Slot { key: core_machine::KEY_MCP_HTTP_LISTEN, place: slot };
        b.call(&CLEAR, owner, world(), &clear).expect("clear returns to unset");
    }

    fn keys_from(packs: &[core_pack_api::Declaration]) -> Bench {
        let mut b = Bench::new();
        b.tables = super::super::testing::put_together(&core_declaration(), packs).unwrap();
        let added = core_setting::keys_new_in_build(&b.view(), &b.tables.keys).unwrap();
        b.apply(id("core"), added).unwrap();
        b
    }

    #[test]
    fn p07_omitted_subject_on_circle_key_reads_at_person_not_actor_via_read_at_row() {
        use super::super::{memory::PUT_ENTITY, testing::entity_input};
        use core_rows::store::{KindDecl, Shape};
        const NOTE: Name = Name::new("p07pack.note");
        const KEY: Name = Name::new("p07pack.row_circle_cap");
        let mut pack = core_pack_api::Declaration::new(
            Name::new("p07pack"),
            core_pack_api::Version::new(0, 1, 0),
        );
        pack.kinds.push(KindDecl::new(
            NOTE,
            core_rows::memory::TABLE_ENTITY,
            Shape::Entity { document: None },
        ));
        pack.keys.push(
            KeyDecl::new(
                KEY,
                Value::Int(100),
                Value::Int(0),
                CompareRule::SmallerIsStricter,
            )
            .at(&[
                PlaceKind::Vault,
                PlaceKind::Circle,
                PlaceKind::Person,
                PlaceKind::Row,
                PlaceKind::PersonAtRow,
            ])
            .rows_of(&[NOTE])
            .sync(Sync::Install)
            .risky(),
        );

        let rv = Rooted::new(keys_from(&[pack]));
        let actor = Holder::person(rv.owner);
        let mut b = rv.b;
        let vault = b.folded.vault.vault().unwrap().0;
        let target = b.person("target", PersonKind::Human);
        let row = b.ask(&PUT_ENTITY, actor, world(), &entity_input(NOTE, "note"));
        let args = RowSlot {
            key: KEY,
            kind: NOTE,
            row,
            person: Some(target.id),
        };
        let set = |b: &mut Bench, place, n| {
            let batch =
                core_setting::set(&b.view(), &b.tables.keys, &KEY, place, Value::Int(n)).unwrap();
            b.apply(actor.id, batch).unwrap();
        };
        for (who, n) in [(target.id, 12), (actor.id, 70)] {
            let maker = core_scope::Actor {
                who,
                kind: core_scope::ActorKind::Human,
            };
            let roles = core_scope::roles::RoomRoles::shipped();
            let room = core_scope::room::RoomRoster::make_at(world(), roles, &maker, b.now())
                .unwrap()
                .roster;
            let circle = core_setting::CircleRecord::of(vault, &room, None).place();
            b.folded.scope.rooms.insert(room.room(), room);
            set(&mut b, circle, n);
        }
        let read_for = |b: &Bench, name, raw, who| -> ValueInForce {
            let v = registered(&name);
            let (frame, mut cx) = b.framed(&v, actor, world(), raw);
            cx.for_whom = who;
            let facts = CoreFacts {
                grant_basis: b.grant_basis(&actor),
                ..b.facts()
            };
            output(&(v.run)(&cx, &b.view(), &frame, &facts).unwrap())
        };
        assert_eq!(
            read_for(&b, READ_AT_ROW, encode(&args), target).value,
            Value::Int(12)
        );
        assert_eq!(
            read_for(&b, READ, encode(&KEY), actor).value,
            Value::Int(70)
        );
        set(&mut b, SettingPlace::Person(target.id), 5);
        set(&mut b, SettingPlace::Person(actor.id), 40);
        for (name, raw) in [(READ_AT_ROW, encode(&args)), (READ, encode(&KEY))] {
            let value = read_for(&b, name, raw, target);
            assert_eq!(value.value, Value::Int(5));
            assert_eq!(
                value.source,
                core_setting::Source::Row(SettingPlace::Person(target.id))
            );
        }
        assert_eq!(
            read_for(&b, READ, encode(&KEY), actor).value,
            Value::Int(40)
        );
    }

    use super::super::testing::{core_declaration, registered};
    use crate::core_body::signed_tests::{Rooted, single};
    use core_decls::setting::{CompareRule, KeyDecl, PlaceKind, SuppliedRule};
    use core_gate_read::{fold::FoldOutcome, types::Times};
    use core_grant::{Holder, LimitKind};
    use core_people::PersonId;
    use core_rows::scope::Moment;
    use core_setting::{GovernanceReviewPayload, Governors, RecoveryPolicy, ValueBound};

    const KEY_GOV: Name = Name::new("setting.trial_gov_cap");
    const KEY_GOV2: Name = Name::new("setting.trial_gov_cap_two");
    const DEFAULT_DELAY_MS: u64 = 7 * 24 * 3_600_000;
    const UNDER_GRANT: Name = Name::new("model.trial_signer_under_grant");

    fn governed() -> Rooted {
        let mut decl = core_declaration();
        decl.keys
            .push(core_setting::governance_recovery_delay_key());
        for key in [KEY_GOV, KEY_GOV2] {
            decl.keys.push(
                KeyDecl::new(
                    key,
                    Value::Int(10),
                    Value::Int(0),
                    CompareRule::SmallerIsStricter,
                )
                .at(&[PlaceKind::Vault, PlaceKind::Project])
                .risky(),
            );
        }
        let mut rv = Rooted::new(Bench::of(&decl));
        rv.admit(PersonId(id("steward")));
        rv
    }

    fn seat_vault() -> Rooted {
        let decl = core_declaration();
        let mut b = Bench::of(&decl);
        let rule = SuppliedRule {
            no_wider: |_, _| false,
            check: |_, _, signer| match signer {
                ChangeSigner::Owner => Ok(()),
                ChangeSigner::UnderGrant => Err(Refusal::new(
                    UNDER_GRANT,
                    "seat slot evaluated ChangeSigner::UnderGrant",
                )),
            },
            check_signed: None,
        };
        let name = Name::new("model.trial_seat_requires_owner");
        let pack = Name::new("model");
        let mut model = core_pack_api::Declaration::new(pack, core_pack_api::Version::new(1, 0, 0));
        let empty = Value::Map(Default::default());
        model.keys.push(
            KeyDecl::new(
                KEY_MODEL_ROLES,
                empty.clone(),
                empty,
                CompareRule::NotComparable,
            )
            .at(&[
                PlaceKind::Vault,
                PlaceKind::Project,
                PlaceKind::Person,
                PlaceKind::Machine,
            ])
            .supplied_rule(name.clone()),
        );
        let mut rules = core_machine::settings::supplied_rules(core_pack::CORE);
        rules.push((Name::new("model"), name, rule));
        b.tables = core_pack::put_together_with(&decl, &[model], &rules).unwrap();
        let defaults = core_setting::keys_new_in_build(&b.view(), &b.tables.keys).unwrap();
        b.apply(id("core"), defaults).unwrap();
        Rooted::new(b)
    }

    fn area(project: &str) -> Place {
        Place {
            project: Axis::One(id(project)),
            ..crate::core_body::part_b::vault_place()
        }
    }

    fn slot(key: Name, area: Place) -> SlotId {
        let Axis::One(project) = area.project else {
            panic!("project required")
        };
        SlotId {
            key,
            place: SettingPlace::Project(project),
        }
    }

    fn review(rv: &Rooted, key: Name, area: Place, at: Moment) -> GovernanceReviewPayload {
        let b = &rv.b;
        b.folded
            .with_governance(
                &b.view(),
                &b.tables.keys,
                &key,
                area,
                rv.owner,
                true,
                at,
                None,
                |at| {
                    b.folded.setting.review_delegation(
                        at,
                        slot(key.clone(), area),
                        Governors::Steward(id("steward")),
                        Some(ValueBound::NoWiderThan(Value::Int(6))),
                        false,
                    )
                },
            )
            .unwrap()
    }

    fn delegate(review: GovernanceReviewPayload) -> GovernanceProof {
        GovernanceProof::Delegate {
            previous: None,
            review,
        }
    }

    fn governed_set(
        b: &Bench,
        actor: PersonId,
        area: Place,
        key: Name,
        proof: Option<&GovernanceProof>,
        times: Times,
    ) -> Result<ActDraft, Refusal> {
        let slot = slot(key, area);
        let value = if matches!(proof, Some(GovernanceProof::Delegate { .. })) {
            5
        } else {
            4
        };
        let write = SlotValue {
            key: slot.key,
            place: slot.place,
            value: Value::Int(value),
        };
        let mut raw = postcard::to_allocvec(&write).unwrap();
        if let Some(p) = proof {
            raw.extend(postcard::to_allocvec(p).unwrap());
        }
        let actor = Holder::person(actor);
        let verb = registered(&SET);
        let (frame, mut cx) = b.framed(&verb, actor, area, raw);
        cx.at = times.recording;
        let facts = CoreFacts {
            times,
            grant_basis: b.grant_basis(&actor),
            ..b.facts()
        };
        (verb.run)(&cx, &b.view(), &frame, &facts).map(single)
    }

    #[test]
    fn p09_delegate_default_recovery_and_recover_work_through_setting_set_with_clock_skew() {
        use core_setting::words::{GOVERNANCE_QUORUM_UNMET, GOVERNANCE_RECOVERY_PENDING};
        let mut rv = governed();
        let area = Place {
            project: Axis::One(id("project")),
            ..world()
        };
        let slot = slot(KEY_GOV, area);
        let preview = review(&rv, KEY_GOV, area, Moment(1000));
        assert_eq!(
            preview.recovery,
            RecoveryPolicy::OwnerAfterDelay(DEFAULT_DELAY_MS)
        );
        assert_eq!(preview.recovery_deadline, Some(1000 + DEFAULT_DELAY_MS));

        let set = |rv: &Rooted, proof: &GovernanceProof, recording, authority| {
            let times = Times {
                recording: Moment(recording),
                authority: Moment(authority),
            };
            governed_set(&rv.b, rv.owner, area, KEY_GOV, Some(proof), times)
        };
        let write = set(&rv, &delegate(preview.clone()), 9000, 5000).unwrap();
        let mut none = preview.clone();
        none.recovery_deadline = None;
        set(&rv, &delegate(none), 4000, 8000).unwrap();
        let mut loss = preview.clone();
        loss.loss_of_access = "tampered".into();
        let mut delay = preview;
        delay.recovery = RecoveryPolicy::OwnerAfterDelay(1);
        for invalid in [loss, delay] {
            assert_eq!(
                set(&rv, &delegate(invalid), 9000, 5000).unwrap_err().word,
                GOVERNANCE_QUORUM_UNMET
            );
        }

        rv.b.n = 4999;
        let version = rv.count(rv.key, write);
        let deadline = 5000 + DEFAULT_DELAY_MS;
        let (stored, review) = rv.b.folded.setting.delegation(&slot, None).unwrap();
        assert_eq!(stored, version);
        assert_eq!(review.recovery_deadline, Some(deadline));
        let recover = GovernanceProof::Recover { version };
        let early = set(&rv, &recover, deadline + 1000, deadline - 1).unwrap_err();
        assert_eq!(early.word, GOVERNANCE_RECOVERY_PENDING);
        let ready = set(&rv, &recover, deadline - 1000, deadline).unwrap();
        rv.b.n = deadline - 1;
        rv.count(rv.key, ready);
        assert!(rv.b.folded.setting.delegation(&slot, None).is_none());
    }

    fn restrict(power: Name) -> LimitKind {
        LimitKind::Restrict {
            removes: [power].into(),
        }
    }

    #[test]
    fn mark_moves_have_their_own_power_in_both_preflight_and_fold() {
        let mut rv = Rooted::new(Bench::new());
        let owner = PersonId(id("second"));
        let key = rv.second_owner(owner);
        let actor = Holder::person(owner);
        let vault = crate::core_body::part_b::vault_place();
        let limit = rv.block(owner, Reach::Vault, restrict(core_setting::ACT_SET));
        let mut change = MarkMove {
            key: KEY_CAP,
            to: SetBy::Risky,
        };
        let answer = single(rv.b.call(&MOVE_MARK, actor, vault, &change).unwrap());
        assert_eq!(answer.kind, core_setting::ACT_MOVE_MARK);
        rv.count(key, answer);
        assert_eq!(rv.b.folded.setting.mark(&KEY_CAP), Some(SetBy::Risky));
        rv.release(limit);

        let limit = rv.block(owner, Reach::Vault, restrict(core_setting::ACT_MOVE_MARK));
        change.to = SetBy::Normal;
        let err = rv.b.call(&MOVE_MARK, actor, vault, &change).unwrap_err();
        assert_eq!(err.word, core_setting::words::MARK_NEEDS_OWNER);
        let draft = ActDraft {
            kind: core_setting::ACT_MOVE_MARK,
            payload: change.encode(),
        };
        let step = rv.fold(&rv.sign(key, draft));
        assert_eq!(step.next.setting.mark(&KEY_CAP), Some(SetBy::Risky));
        rv.release(limit);
        rv.b.call(&MOVE_MARK, actor, vault, &change).unwrap();
    }

    #[test]
    fn project_and_key_limits_suppress_owner_governance_only_in_reach() {
        use core_setting::words::{
            BOUND_REFUSED, GOVERNANCE_QUORUM_UNMET, GOVERNANCE_RECOVERY_PENDING, RISKY_NEEDS_OWNER,
        };
        let mut rv = governed();
        let second = PersonId(id("second"));
        let key = rv.second_owner(second);
        let (a, b) = (area("a"), area("b"));
        let earlier = review(&rv, KEY_GOV, a, Moment(1000));
        assert_eq!(
            earlier.recovery,
            RecoveryPolicy::OwnerAfterDelay(DEFAULT_DELAY_MS)
        );
        let at = Times {
            recording: Moment(1000),
            authority: Moment(1000),
        };
        let write =
            governed_set(&rv.b, rv.owner, a, KEY_GOV, Some(&delegate(earlier)), at).unwrap();
        rv.b.n = 999;
        let version = rv.count(rv.key, write);
        rv.b.n = 1000 + DEFAULT_DELAY_MS;
        let recover = GovernanceProof::Recover { version };
        let set = |rv: &Rooted, area, key, proof: Option<&GovernanceProof>| {
            governed_set(&rv.b, second, area, key, proof, rv.b.facts().times)
        };
        assert_eq!(
            set(&rv, a, KEY_GOV, None).unwrap_err().word,
            GOVERNANCE_RECOVERY_PENDING
        );
        let accepted = set(&rv, a, KEY_GOV, Some(&recover)).unwrap();
        let delegate_a = delegate(review(&rv, KEY_GOV2, a, rv.b.now()));
        let delegate_b = delegate(review(&rv, KEY_GOV2, b, rv.b.now()));
        let key_power = core_grant::judge::setting_key_power(&KEY_GOV).unwrap();
        for (reach, power, refusal) in [
            (
                Reach::At(a),
                core_setting::ACT_SET,
                GOVERNANCE_RECOVERY_PENDING,
            ),
            (Reach::Vault, key_power, GOVERNANCE_QUORUM_UNMET),
        ] {
            let limit = rv.block(second, reach, restrict(power));
            assert_eq!(set(&rv, a, KEY_GOV, None).unwrap_err().word, BOUND_REFUSED);
            let blocked = set(&rv, a, KEY_GOV, Some(&recover)).unwrap_err();
            assert_eq!(blocked.word, refusal);
            let stale = rv.sign(key, accepted.clone());
            assert_eq!(rv.fold(&stale).outcome, FoldOutcome::Refused);
            let other_key = set(&rv, a, KEY_GOV2, Some(&delegate_a));
            if reach == Reach::At(a) {
                assert_eq!(other_key.unwrap_err().word, RISKY_NEEDS_OWNER);
            } else {
                other_key.unwrap();
            }
            set(&rv, b, KEY_GOV2, Some(&delegate_b)).unwrap();
            rv.release(limit);
            set(&rv, a, KEY_GOV, Some(&recover)).unwrap();
        }
    }

    fn seat(b: &Bench, who: PersonId, area: Place) -> Result<ActDraft, Refusal> {
        let write = SeatSlotWrite {
            place: slot(KEY_MODEL_ROLES, area).place,
            role: "primary".into(),
            seen: Vec::new(),
            change: SeatSlotChange::Replace(vec!["offer-a".into()]),
        };
        let actor = Holder::person(who);
        let verb = registered(&SEAT_SLOT);
        let (frame, cx) = b.framed(&verb, actor, area, postcard::to_allocvec(&write).unwrap());
        let view = b.view();
        let mut facts = CoreFacts {
            grant_basis: b.grant_basis(&actor),
            ..b.facts()
        };
        let prepared = prepare_seat_slot(&cx, &view, &frame, &facts);
        let mut local = b.folded.clone();
        local.rooted = false;
        facts.folded = &local;
        let row = (verb.run)(&cx, &view, &frame, &facts);
        assert_eq!(
            prepared.as_ref().err().map(|e| &e.word),
            row.as_ref().err().map(|e| &e.word)
        );
        prepared.map(|prepared| prepared.draft)
    }

    #[test]
    fn project_and_key_limits_suppress_seat_signers_in_preparation_execution_and_fold() {
        let mut rv = seat_vault();
        let owner = PersonId(id("second"));
        let key = rv.second_owner(owner);
        let (a, b) = (area("a"), area("b"));
        let slot = slot(KEY_MODEL_ROLES, a);
        let accepted = seat(&rv.b, owner, a).unwrap();
        let key_power = core_grant::judge::setting_key_power(&KEY_MODEL_ROLES).unwrap();
        for (reach, kind) in [
            (Reach::At(a), LimitKind::Deny),
            (Reach::Vault, restrict(key_power)),
        ] {
            let limit = rv.block(owner, reach, kind);
            assert_eq!(seat(&rv.b, owner, a).unwrap_err().word, UNDER_GRANT);
            let step = rv.fold(&rv.sign(key, accepted.clone()));
            let revision = step
                .next
                .setting
                .slot_revision(&slot, &rv.b.tables.keys)
                .unwrap();
            assert_eq!(revision.value, None);
            let sibling = seat(&rv.b, owner, b);
            if reach == Reach::At(a) {
                sibling.unwrap();
            } else {
                assert_eq!(sibling.unwrap_err().word, UNDER_GRANT);
            }
            rv.release(limit);
            seat(&rv.b, owner, a).unwrap();
        }
    }

    #[test]
    fn pin_writes_reach_the_guard_and_refuse_proposals() {
        let (mut b, owner) = Bench::new().with_owner();
        b.call(
            &MOVE_MARK,
            owner,
            world(),
            &MarkMove {
                key: KEY_CAP,
                to: SetBy::Risky,
            },
        )
        .unwrap();
        let value = SlotValue {
            key: KEY_CAP,
            place: SettingPlace::Vault,
            value: Value::Int(4),
        };
        let mut raw = encode(&value);
        assert_eq!(changed_by(&SET, &raw), Some(Changed::Value(KEY_CAP)));
        let pin = SlotValue::pin(KEY_CAP, SettingPlace::Vault, Value::Int(4));
        let clear = Slot::pin(KEY_CAP, SettingPlace::Vault);
        for (name, args) in [(SET, encode(&pin)), (CLEAR, encode(&clear))] {
            assert_eq!(changed_by(&name, &args), Some(Changed::Pin(KEY_CAP)));
            assert_eq!(
                b.reaches_raw(&name, owner, world(), args.clone()),
                vec![core_checkin::effects::SECURITY_CONTROL_OFF]
            );
            let (frame, cx) = b.framed(&registered(&name), owner, world(), args);
            let refused =
                preflight_proposal(&name, &cx, &b.view(), &frame, &b.facts()).unwrap_err();
            assert_eq!(refused.word, core_grant::words::MISSING_POWER);
        }
        raw.push(2);
        let (frame, cx) = b.framed(&registered(&SET), owner, world(), raw.clone());
        assert!(crate::core_body::reaches(&SET, &cx, &b.view(), &frame, &b.facts()).is_err());
        assert!(b.call_raw(&SET, owner, world(), raw).is_err());
    }

    #[test]
    fn pack_settings_resolve_the_caller_only_against_live_pins() {
        use core_decls::grant::pack_holder;
        const ALPHA: Name = Name::new("alpha");
        const BETA: Name = Name::new("beta");
        const KEY: Name = Name::new("alpha.limit");
        let pack = |name, key| {
            let mut d = core_pack_api::Declaration::new(name, core_pack_api::Version::new(0, 1, 0));
            d.keys.push(
                KeyDecl::new(
                    key,
                    Value::Int(10),
                    Value::Int(0),
                    CompareRule::SmallerIsStricter,
                )
                .at(&[PlaceKind::Vault, PlaceKind::Machine])
                .sync(Sync::Install),
            );
            d
        };
        let alpha = pack(ALPHA, KEY);
        let mut b = keys_from(&[alpha.clone(), pack(BETA, Name::new("beta.limit"))]);
        let slot = SlotValue {
            key: KEY,
            place: SettingPlace::Vault,
            value: Value::Int(4),
        };
        let ghost = Name::new("ghost");
        let probe = |actor, called_by| {
            let set = registered(&SET);
            let (frame, cx) = b.framed(&set, actor, world(), encode(&slot));
            let facts = CoreFacts {
                called_by,
                ..b.facts()
            };
            (set.run)(&cx, &b.view(), &frame, &facts)
        };
        let actor = pack_holder(&ALPHA);
        probe(actor, None).unwrap();
        assert_eq!(
            probe(pack_holder(&ghost), None).unwrap_err().word,
            words::PACK_ACTOR_UNNAMED
        );
        probe(pack_holder(&ghost), Some(&ghost)).unwrap();
        let (_, batch) =
            core_pack::catalogue::install_given(&b.view(), &alpha, false, world()).unwrap();
        b.apply(id("core"), batch).unwrap();
        b.folded.refresh_active_catalogue(&b.view(), &b.tables);
        let inactive = b
            .call(&SET, pack_holder(&BETA), world(), &slot)
            .unwrap_err();
        assert_eq!(inactive.word, words::PACK_ACTOR_UNNAMED);
        let change: Change = b.ask(&SET, actor, world(), &slot);
        assert_eq!(
            (change.direction, change.relation),
            (Direction::Tightens, RowRelation::Other)
        );
        let read: ValueInForce = b.ask(&READ, actor, world(), &KEY);
        assert_eq!(read.value, slot.value);
        let clear = Slot {
            key: KEY,
            place: slot.place,
        };
        let cleared: Change = b.ask(&CLEAR, actor, world(), &clear);
        assert_eq!(cleared.direction, Direction::Loosens);
    }

    #[test]
    fn only_a_current_grantor_can_tighten_a_child_slot_without_reading_it() {
        use crate::core_body::part_b::grant::TAKE_BACK;
        use core_grant::fold::TakeBack;
        let (mut b, owner) = Bench::new().with_owner();
        let parent = b.person("parent", PersonKind::Human);
        let stranger = b.person("stranger", PersonKind::Human);
        let child = b.person("child", PersonKind::Agent);
        for holder in [parent, stranger] {
            b.give(
                owner,
                holder,
                [powers::GIVE, powers::READ, SET],
                Reach::Vault,
            );
        }
        b.give(parent, child, [powers::READ], Reach::Vault);

        let write = |who: Holder, value| SlotValue {
            key: KEY_CAP,
            place: SettingPlace::Person(who.id),
            value: Value::Int(value),
        };
        let edit = write(child, 5);
        let landed: Change = b.ask(&SET, parent, world(), &edit);
        assert_eq!(
            (landed.relation, landed.direction),
            (RowRelation::Child, Direction::Tightens)
        );
        let read = Slot {
            key: KEY_CAP,
            place: edit.place,
        };
        assert_eq!(
            b.call(&READ_SLOT, parent, world(), &read).unwrap_err().word,
            words::OUTSIDE_THE_PLACE
        );
        assert_eq!(
            b.call(&SET, stranger, world(), &edit).unwrap_err().word,
            words::OUTSIDE_THE_PLACE
        );
        let own: Change = b.ask(&SET, parent, world(), &write(parent, 6));
        assert_eq!(own.relation, RowRelation::Own);
        let grant = b.folded.grant.standing_of(&child)[0].id;
        b.change_grants(parent, &TAKE_BACK, &TakeBack { grant });
        assert_eq!(
            b.call(&SET, parent, world(), &edit).unwrap_err().word,
            words::OUTSIDE_THE_PLACE
        );
    }
}

/// The forms of this notion's verbs, once each (the FormWalker seam, `crate::forms`).
pub(crate) fn forms(w: &mut impl core_pack_api::forms::FormWalker) {
    w.form::<Name>(F_KEY);
    w.form::<Nothing>(F_NOTHING);
    w.form::<ItemKey>(F_ITEM_KEY);
    w.form::<core_base::fingerprint::Id>(F_ITEM);
    w.form::<ValueInForce>(F_IN_FORCE);
    w.form::<Vec<ValueInForce>>(F_ALL_IN_FORCE);
    w.form::<SlotValue>(F_SLOT_VALUE);
    w.form::<Slot>(F_SLOT);
    w.form::<Change>(F_CHANGE);
    w.form::<MarkMove>(F_MARK_MOVE);
    w.form::<SetBy>(F_MARK);
    w.form::<RowSlot>(F_ROW_SLOT);
    w.form::<RowSlotValue>(F_ROW_SLOT_VALUE);
    w.form::<SlotRevision>(F_SLOT_REVISION);
    w.form::<SeatSlotWrite>(F_SEAT_SLOT_WRITE);
    w.form::<SeatSlotDone>(F_SEAT_SLOT_DONE);
}
