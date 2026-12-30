//! Setting's verbs (DESIGN.md 3.8; "What a bare node can do", item 8: "Read, list and change every
//! Setting"): read one value in force; list every key with its value in force at a place; set; clear.
//!
//! A set or a clear of a `sync: vault` key in a rooted vault is a signed act: the body answers with
//! an `ActDraft` of Setting's kind (`setting.set`) naming the heads of the slot it saw, and the Gate
//! signs it, folds it (`core_setting::SettingFold`) and writes the rows of the fold (`projection`) in
//! the act's commit. With no root, and for a `sync: install` key, it is a row. Either way the output
//! carries Setting's classification of the change (tightens or loosens, and whose row it is), so the
//! Gate can ask before an agent's loosening (ARCH-0086 1.5).
//!
//! A value at a row of a pack's own kind (need G80): `setting.read_at_row`, `setting.set_at_row` and
//! `setting.clear_at_row` name the key, the kind and the row. The row is fetched within the caller's reach, Setting
//! makes the place and the slot (`core_setting::slot_at_row`), and the write is a stored row of this machine in every
//! vault, rooted or not: a pack's row has no making, so nothing at it is signed, and its values leave in the commit
//! by which the row leaves (the commit door's `values_leaving`).
//!
//! The mark of a Setting (design chapter 2, "Unsafe switches and the list of changes", where a switch reads "a risky
//! Setting"): before a set or a clear, on the row's path and on the signed act's, Setting judges who may change the key
//! (`core_setting::may_change`) from what is proved here: the mark in force, whether the actor is an Owner, and the Grant
//! of an Owner's the actor holds that stands now and names the key. `setting.move_mark` is the Owner's move of a mark:
//! a row with no root, and in a rooted vault a signed act of Setting's kind (`core_setting::ACT_MOVE_MARK`), so that a
//! mark is believed only from the Owner's signed move. A change that counts adds its entry to the vault's list of changes
//! (`core_setting::record_change`) in its own commit.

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

/// Setting's judgement of who may change `key` (`core_setting::may_change`), asked before a set and before a clear. The
/// verdict stands on the mark's row and on the Grant it names, so the batch it answers with expects both as this view saw
/// them: a mark moved or a Grant taken back before the commit lands refuses it.
///
/// The body judges the ACTOR ALONE (`cx.actor`: is it an Owner, and which Grants of an Owner's that name the key does it
/// hold here). The Gate's door judges EVERY holder on the way before the body runs (the actor, the holder it acts for,
/// each pack a nested call was carried through: `may_change_key` of the Gate's judgement), and one holder with no such
/// Grant refuses the act there. So this judgement is the second one, at the write, of the first holder only: it can
/// refuse what the door let through (the mark moved, the Grant ended), and it is never the proof that the other holders
/// may change the key. A caller that runs this body without the door has judged the actor and nobody else.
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
    let auth = SettingAuthority::live(
        facts.folded,
        &facts.tables.keys,
        view,
        facts.times.authority,
    );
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
    // An import admission counts only as its setter's own act (need CAL-N1): the row's stamp names the FIRST caller of
    // a body's call, so a body's call is refused here and every value at such a key was written by its stamp's actor.
    if let (Some(pack), true) = (facts.called_by, keys.require(&key).is_ok_and(core_decls::setting::is_import_settles_key)) {
        return Err(Refusal::new(super::words::ADMISSION_NOT_OWN_ACT, format!("the key {key} admits an import and is set only in an act of the caller's own, not by the body of {pack}")));
    }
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
    let auth = SettingAuthority::live(
        facts.folded,
        &facts.tables.keys,
        view,
        facts.times.authority,
    );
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
    // The entry of the vault's list of changes, in the change's own commit; it names the Owner's Grant a risky change stood on.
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
    let auth = SettingAuthority::live(
        facts.folded,
        &facts.tables.keys,
        view,
        facts.times.authority,
    );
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
        if cx.for_whom != cx.actor {
            return Err(Refusal::new(
                words::OUTSIDE_THE_PLACE,
                "setting.seat_slot must act for the signer themself",
            ));
        }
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
        let slot = SlotId { key: KEY_MODEL_ROLES, place: a.place };
        let part = live_setting(view, facts);
        let planned = part.plan_seat_slot(
            &slot,
            &facts.tables.keys,
            &a.seen,
            &a.role,
            &a.change,
        )?;
        let Some((_, next_value, _)) = planned else {
            return Err(stale_seat_slot());
        };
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
    let (key, slot, value, row_place, bound_row) = if *verb == SET {
        let (a, proof, mode) = value_args::<SlotValue>(&set_decl(), cx, input)?;
        if mode == WriteMode::Pin || proof.is_some() {
            return Err(Refusal::new(
                core_grant::words::MISSING_POWER,
                "Setting Pin overrides and governed edits cannot be proposed",
            ));
        }
        (a.key, a.place, Some(a.value), None, None)
    } else if *verb == CLEAR {
        let (a, proof, mode) = value_args::<Slot>(&clear_decl(), cx, input)?;
        if mode == WriteMode::Pin || proof.is_some() {
            return Err(Refusal::new(
                core_grant::words::MISSING_POWER,
                "Setting Pin overrides and governed edits cannot be proposed",
            ));
        }
        (a.key, a.place, None, None, None)
    } else if *verb == SET_AT_ROW {
        let a: RowSlotValue = args(&set_at_row_decl(), cx, input)?;
        let (rp, slot, row) = row_slot_with_row(cx, view, facts, powers::READ, &a.at)?;
        let bound = ProposalBoundRow {
            kind: a.at.kind,
            row_key: a.at.row,
            row_version: row.version(),
            row_place: row.place,
        };
        (a.at.key, slot, Some(a.value), Some(rp), Some(bound))
    } else if *verb == CLEAR_AT_ROW {
        let a: RowSlot = args(&clear_at_row_decl(), cx, input)?;
        let (rp, slot, row) = row_slot_with_row(cx, view, facts, powers::READ, &a)?;
        let bound = ProposalBoundRow {
            kind: a.kind,
            row_key: a.row,
            row_version: row.version(),
            row_place: row.place,
        };
        (a.key, slot, None, Some(rp), Some(bound))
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
    if let (Some(pack), true) = (
        facts.called_by,
        keys.require(&key)
            .is_ok_and(core_decls::setting::is_import_settles_key),
    ) {
        return Err(Refusal::new(
            super::words::ADMISSION_NOT_OWN_ACT,
            format!(
                "the key {key} admits an import and is set only in an act of the caller's own, not by the body of {pack}"
            ),
        ));
    }
    let _ = context.classify_change(
        view,
        keys,
        &actor,
        &kin,
        &key,
        slot,
        value.as_ref(),
    )?;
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
    let rk = shape_alias::row_of(decl, &a.place);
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

/// Validates and plans a signed `setting.seat_slot` act against the observed heads of `model.roles`
/// Decodes the target [`SettingPlace`] of a `setting.seat_slot` call input without running the
/// full `prepare_seat_slot` stale-heads check.
pub fn seat_slot_place(cx: &ActContext, input: &[u8]) -> Result<SettingPlace, Refusal> {
    let a: SeatSlotWrite = args(&seat_slot_decl(), cx, input)?;
    Ok(a.place)
}

/// at `place`, merging only `role`. Called by `core-gate`'s `call::hands::seat` step.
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
    if cx.for_whom != cx.actor {
        return Err(Refusal::new(
            words::OUTSIDE_THE_PLACE,
            "setting.seat_slot must act for the signer themself",
        ));
    }
    check_seat_place(&a.place)?;
    let context = slot_fits(cx, facts, &a.place, None, None)?;
    let key = KEY_MODEL_ROLES;
    let keys = &facts.tables.keys;
    let decl = keys.require(&key)?;
    if decl.sync == Sync::Install {
        return Err(Refusal::new(
            core_setting::words::INSTALL_KEY_DOES_NOT_TRAVEL,
            format!("the setting key {key} is install-local and cannot be signed"),
        ));
    }
    let slot = SlotId { key: key.clone(), place: a.place };
    let planned = facts.folded.setting.plan_seat_slot(
        &slot,
        keys,
        &a.seen,
        &a.role,
        &a.change,
    )?;
    let Some((previous, next_value, write)) = planned else {
        return Err(stale_seat_slot());
    };
    let actor = setting_actor(cx, facts)?;
    let kin = setting_kin(&actor, facts);
    let _class = context.classify_change(
        view,
        keys,
        &actor,
        &kin,
        &key,
        a.place,
        next_value.as_ref(),
    )?;
    let auth = SettingAuthority::live(
        facts.folded,
        &facts.tables.keys,
        view,
        facts.times.authority,
    );
    let signer = if auth.holder_is_owner_for_slot(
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
    let folded = Some(&*facts.folded.setting);
    let _row_write = match &next_value {
        Some(v) => core_setting::set_as(view, keys, &key, a.place, v.clone(), signer, folded)?,
        None => core_setting::clear_as(view, keys, &key, a.place, signer, folded)?,
    };
    let (verdict, relied_on) =
        may_change(
            cx,
            view,
            facts,
            &core_setting::ACT_SET,
            &key,
            &a.place,
            false,
            WriteMode::Value,
        )?;
    let relied_on = expect_as_seen(view, core_setting::value_row_key(&key, &a.place), relied_on);
    let under = match verdict {
        MayChange::UnderOwnerGrant(id) => Some(id),
        MayChange::Ordinary | MayChange::Owner => None,
    };
    let batch = if cx.actor.as_person().is_some() {
        let change = core_setting::value_change(view, keys, &key, a.place, next_value.as_ref())?;
        core_setting::record_change(view, keys, relied_on, &key, change, under)?
    } else {
        relied_on
    };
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

/// Core verb body for `setting.seat_slot`. In a rooted vault the Gate's `call::hands::seat` step
/// runs instead (so this fails closed if ever called directly); with no root it updates the slot
/// row.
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
    if cx.for_whom != cx.actor {
        return Err(Refusal::new(
            words::OUTSIDE_THE_PLACE,
            "setting.seat_slot must act for the signer themself",
        ));
    }
    let a: SeatSlotWrite = args(&seat_slot_decl(), cx, input)?;
    check_seat_place(&a.place)?;
    let context = slot_fits(cx, facts, &a.place, None, None)?;
    let key = KEY_MODEL_ROLES;
    let keys = &facts.tables.keys;
    let slot = SlotId { key: key.clone(), place: a.place };
    let part = core_setting::SettingPart::from_rows(view);
    let planned = part.plan_seat_slot(&slot, keys, &a.seen, &a.role, &a.change)?;
    let Some((previous, next_value, _)) = planned else {
        return Err(stale_seat_slot());
    };
    let actor = setting_actor(cx, facts)?;
    let kin = setting_kin(&actor, facts);
    let _class = context.classify_change(
        view,
        keys,
        &actor,
        &kin,
        &key,
        a.place,
        next_value.as_ref(),
    )?;
    let auth = SettingAuthority::live(
        facts.folded,
        &facts.tables.keys,
        view,
        facts.times.authority,
    );
    let signer = if auth.holder_is_owner_for_slot(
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
    let row_write = match &next_value {
        Some(v) => core_setting::set_as(view, keys, &key, a.place, v.clone(), signer, None)?,
        None => core_setting::clear_as(view, keys, &key, a.place, signer, None)?,
    };
    let (verdict, relied_on) =
        may_change(
            cx,
            view,
            facts,
            &core_setting::ACT_SET,
            &key,
            &a.place,
            false,
            WriteMode::Value,
        )?;
    let under = match verdict {
        MayChange::UnderOwnerGrant(id) => Some(id),
        MayChange::Ordinary | MayChange::Owner => None,
    };
    let change = core_setting::value_change(view, keys, &key, a.place, next_value.as_ref())?;
    let batch =
        core_setting::record_change(view, keys, relied_on.and(row_write), &key, change, under)?;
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
    let auth = SettingAuthority::live(
        facts.folded,
        &facts.tables.keys,
        view,
        facts.times.authority,
    );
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
    use core_scope::ParentChain;
    use core_people::PersonKind;
    use core_rows::store::Want;
    use core_setting::ValueRow;

    /// The entries of the list of changes a batch writes.
    fn listed(batch: &Batch) -> Vec<core_setting::ChangeRow> {
        let entry = |w: &Want| match w {
            Want::Put(d) if d.key.table == core_setting::TABLE_CHANGE => core_rows::form::decode(&d.body).ok(),
            _ => None,
        };
        batch.wants.iter().filter_map(entry).collect()
    }

    #[test]
    fn a_value_is_read_listed_set_and_cleared_as_rows_with_no_root() {
        let mut b = Bench::new();
        let ana = b.person("ana", PersonKind::Human);
        let first: ValueInForce = output(&b.call(&READ, ana, world(), &KEY_CAP).unwrap());
        assert_eq!((first.value, first.source), (Value::Int(10), core_setting::Source::Default), "the accepted default decides");

        let lower = SlotValue { key: KEY_CAP, place: SettingPlace::Vault, value: Value::Int(4) };
        let change: Change = output(&b.call(&SET, ana, world(), &lower).unwrap());
        assert_eq!(change, Change { direction: Direction::Tightens, relation: RowRelation::Other, signed: false });
        let row: ValueRow = b.view().get(&core_setting::value_row_key(&KEY_CAP, &SettingPlace::Vault)).unwrap().read().unwrap();
        assert_eq!(row.value, core_setting::RowValue::Set(Value::Int(4)));
        let now: ValueInForce = output(&b.call(&READ, ana, world(), &KEY_CAP).unwrap());
        assert_eq!(now.value, Value::Int(4));

        let listed: Vec<ValueInForce> = output(&b.call(&LIST, ana, world(), &Nothing).unwrap());
        assert!(listed.iter().any(|v| v.key == KEY_CAP && v.value == Value::Int(4)));
        assert_eq!(listed.len(), b.tables.keys.len(), "every key, each with its value in force");

        let cleared: Change = output(&b.call(&CLEAR, ana, world(), &Slot { key: KEY_CAP, place: SettingPlace::Vault }).unwrap());
        assert_eq!(cleared.direction, Direction::Loosens, "back to the default of 10 loosens the cap");
        assert!(b.view().get(&core_setting::value_row_key(&KEY_CAP, &SettingPlace::Vault)).is_none());
    }

    /// The door: `setting.read` and `setting.list` (need OPS-MARK-READ of the fan-out). The promise: each value in force
    /// names the key's mark as a change of it is judged, the declared one until the Owner moves it; an answer written
    /// before the mark was named still reads (with no mark), and is written again to the same bytes.
    #[test]
    fn a_read_and_a_list_name_the_keys_mark_and_an_answer_written_before_still_reads() {
        let mut b = Bench::new();
        let owner = b.person("owner", PersonKind::Human);
        b.owner(owner);
        let declared = b.tables.keys.require(&KEY_CAP).unwrap().set_by;
        let read = |b: &mut Bench| output::<ValueInForce>(&b.call(&READ, owner, world(), &KEY_CAP).unwrap()).mark;
        assert_eq!((declared, read(&mut b)), (SetBy::Normal, Some(SetBy::Normal)), "the declared mark");
        b.call(&MOVE_MARK, owner, world(), &MarkMove { key: KEY_CAP, to: SetBy::Risky }).unwrap();
        assert_eq!(read(&mut b), Some(SetBy::Risky), "the mark as the Owner moved it");
        let listed: Vec<ValueInForce> = output(&b.call(&LIST, owner, world(), &Nothing).unwrap());
        for v in &listed {
            let want = if v.key == KEY_CAP { SetBy::Risky } else { b.tables.keys.require(&v.key).unwrap().set_by };
            assert_eq!(v.mark, Some(want), "{}", v.key);
        }
        // The answer's form before this field: the same names, with no mark.
        #[derive(serde::Serialize)]
        struct Before {
            key: Name,
            value: Value,
            source: core_setting::Source,
            standing: core_setting::SlotStanding,
        }
        // Written as every core verb's output is (postcard, positional), and read as a pack reads it.
        let before = encode(&Before { key: KEY_CAP, value: Value::Int(10), source: core_setting::Source::Default, standing: core_setting::SlotStanding::Settled });
        let read_back: ValueInForce = postcard::from_bytes(&before).unwrap();
        assert_eq!(encode(&read_back), before, "written again to the same bytes");
        assert_eq!((read_back.value, read_back.mark), (Value::Int(10), None));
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
        // The value's rows are the fold's, written by the Gate. The body's batch holds the entry in the list of changes
        // and expects the key's mark as the judgement saw it: no row.
        assert_eq!((answer.batch.wants.len(), listed(&answer.batch).len()), (1, 1));
        let [expected] = answer.batch.expects.as_slice() else { panic!("one expectation") };
        assert_eq!((&expected.key, &expected.is), (&core_setting::mark_row_key(&KEY_CAP), &Expected::Absent));
        let [draft] = answer.acts.as_slice() else { panic!("one signed act is asked for") };
        assert_eq!(draft.kind, core_setting::ACT_SET);
        let payload = SettingActPayload::decode(&draft.payload).unwrap();
        assert_eq!(payload.writes, vec![SlotWrite::set(KEY_CAP, SettingPlace::Vault, &Value::Int(50), Vec::new())]);
        // A choice about this machine never travels and is never signed.
        let local = SlotValue { key: KEY_LOCAL, place: SettingPlace::Machine(b.machine), value: Value::Bool(false) };
        let answer = b.call(&SET, ana, world(), &local).unwrap();
        assert!(!output::<Change>(&answer).signed);
        assert!(answer.acts.is_empty() && !answer.batch.is_empty());
    }

    /// Card T15: a set or a clear answers what THIS change reaches. Only the loosening of a risky
    /// key is "a security control switched off"; its tightening, and any change of a normal key, reach nothing.
    #[test]
    fn a_change_of_a_setting_reaches_the_guard_only_when_it_loosens_a_risky_key() {
        let mut b = Bench::new();
        let owner = b.person("owner", PersonKind::Human);
        b.owner(owner);
        let to = |n: i64| SlotValue { key: KEY_CAP, place: SettingPlace::Vault, value: Value::Int(n) };
        assert!(b.reaches(&SET, owner, world(), &to(40)).is_empty(), "a normal key's loosening");
        b.call(&MOVE_MARK, owner, world(), &MarkMove { key: KEY_CAP, to: SetBy::Risky }).unwrap();
        assert_eq!(b.reaches(&SET, owner, world(), &to(40)), vec![core_checkin::effects::SECURITY_CONTROL_OFF], "a risky key's loosening");
        assert!(b.reaches(&SET, owner, world(), &to(4)).is_empty(), "a risky key's tightening");
        b.call(&SET, owner, world(), &to(4)).unwrap();
        let back = Slot { key: KEY_CAP, place: SettingPlace::Vault };
        assert_eq!(b.reaches(&CLEAR, owner, world(), &back), vec![core_checkin::effects::SECURITY_CONTROL_OFF], "a clear back to the looser default");
    }

    /// The mark's promise at the commit: a change of a risky key under an Owner's Grant expects the mark's row and that
    /// Grant's row as the judgement saw them, so a mark moved or a Grant taken back before the commit lands refuses it.
    /// The Grant names the key by Grant's own power for it, `setting.key.<key>` (card T15).
    #[test]
    fn a_change_of_a_risky_key_expects_its_mark_and_the_owners_grant_it_stands_on() {
        let mut b = Bench::new();
        let owner = b.person("owner", PersonKind::Human);
        let member = b.person("member", PersonKind::Human);
        b.owner(owner);
        let moved: SetBy = output(&b.call(&MOVE_MARK, owner, world(), &MarkMove { key: KEY_CAP, to: SetBy::Risky }).unwrap());
        assert_eq!(moved, SetBy::Risky);
        let back = MarkMove { key: KEY_CAP, to: SetBy::Normal };
        assert_eq!(b.call(&MOVE_MARK, member, world(), &back).unwrap_err().word, core_setting::words::MARK_NEEDS_OWNER);
        let lower = SlotValue { key: KEY_CAP, place: SettingPlace::Vault, value: Value::Int(4) };
        assert_eq!(b.call(&SET, member, world(), &lower).unwrap_err().word, core_setting::words::RISKY_NEEDS_OWNER);

        let give = core_grant::fold::Give {
            holder: member,
            role: None,
            powers: [core_grant::setting_key_power(&KEY_CAP).expect("the key's power")].into_iter().collect(),
            reach: Reach::Vault,
            kind: core_grant::GrantKind::Ordinary,
            line_maxima: Default::default(),
            widens: None,
        };
        let (part, rows) = core_grant::rows::apply_on_one_machine(
            &b.view(),
            &b.folded.grant,
            owner.as_person(),
            &core_grant::fold::act_kinds::GIVE,
            &core_grant::fold::payload(&give),
            id("the give"),
            b.now(),
            &b.folded.people,
            &core_grant::default_role_table(),
            &ParentChain::alone(world()),
            &world(),
        )
        .expect("the Owner gives the Grant that names the key");
        b.folded.grant = part.into();
        b.apply(owner.id, rows).unwrap();
        let grant = b.folded.grant.standing_of(&member).first().expect("the member's Grant").id;

        let answer = b.call(&SET, member, world(), &lower).unwrap();
        // Each row the verdict stood on is expected at the version this view holds.
        for key in [core_setting::mark_row_key(&KEY_CAP), RowKey::by_id(core_grant::rows::TABLE_GRANT, grant.0)] {
            let stored = Expected::Version(b.view().get(&key).expect("the row the verdict stood on").version());
            assert!(answer.batch.expects.iter().any(|e| e.key == key && e.is == stored), "{key:?} is expected as seen");
        }
        // The entry in the list of changes names the Grant the change was made under.
        assert_eq!(listed(&answer.batch).iter().map(|e| e.under).collect::<Vec<_>>(), vec![Some(grant.0)]);
    }

    #[test]
    fn a_value_of_the_wrong_type_is_refused_by_setting() {
        let mut b = Bench::new();
        let ana = b.person("ana", PersonKind::Human);
        let wrong = SlotValue { key: KEY_CAP, place: SettingPlace::Vault, value: Value::Bool(true) };
        assert!(b.call(&SET, ana, world(), &wrong).is_err());
    }

    /// A read door of the core (gate G1, the twin vaults): a value set at an item whose row sits beyond the caller's
    /// reach is read and listed, byte for byte, as for an item that has no row. An item's row sits at the level of the
    /// whole vault, so it is within the reach of a caller whose Grant holds the read there: the Owner, from anywhere.
    #[test]
    fn an_items_setting_out_of_reach_is_read_exactly_as_an_item_with_no_row() {
        use core_decls::setting::{CompareRule, KeyDecl, PlaceKind};
        const KEY_ITEM: Name = Name::new("setting.trial_item_cap");
        let mut declaration = super::super::testing::core_declaration();
        declaration.keys.push(KeyDecl::new(KEY_ITEM, Value::Int(10), Value::Int(0), CompareRule::SmallerIsStricter).at(&[PlaceKind::Vault, PlaceKind::Item]));
        let mut b = Bench::of(&declaration);
        let owner = b.person("owner", PersonKind::Human);
        b.owner(owner);
        let reader = b.person("reader", PersonKind::Human);
        let (item, no_such) = (id("an item"), id("no such item"));
        b.call(&SET, owner, world(), &SlotValue { key: KEY_ITEM, place: SettingPlace::Item(item), value: Value::Int(4) }).unwrap();
        let elsewhere = core_rows::scope::Place::whole_world(id("another world"));
        for verb in [READ_ITEM, LIST_ITEM] {
            let mut read = |who, place, item: core_base::fingerprint::Id| {
                let answer = if verb == READ_ITEM { b.call(&verb, who, place, &ItemKey { key: KEY_ITEM, item }) } else { b.call(&verb, who, place, &item) };
                answer.map(|a| a.output)
            };
            let out_of_reach = read(reader, elsewhere, item);
            assert_eq!(out_of_reach, read(reader, elsewhere, no_such), "{verb}: out of reach equals no row");
            let within = read(owner, world(), item);
            assert!(within.is_ok() && within != out_of_reach, "{verb} answers within reach");
            assert_eq!(read(owner, elsewhere, item), within, "{verb}: the Owner's Grant reaches the item's row from anywhere");
        }
    }

    #[test]
    fn an_items_pin_only_setting_out_of_reach_is_read_exactly_as_an_item_with_no_row() {
        use core_decls::setting::{CompareRule, KeyDecl, PlaceKind};
        const KEY_ITEM: Name = Name::new("setting.trial_item_pin_cap");
        let mut declaration = super::super::testing::core_declaration();
        declaration.keys.push(
            KeyDecl::new(
                KEY_ITEM,
                Value::Int(10),
                Value::Int(0),
                CompareRule::SmallerIsStricter,
            )
            .at(&[PlaceKind::Vault, PlaceKind::Item]),
        );
        let mut b = Bench::of(&declaration);
        let owner = b.person("owner", PersonKind::Human);
        b.owner(owner);
        let reader = b.person("reader", PersonKind::Human);
        let (item, no_such) = (id("a pinned item"), id("no such item"));
        let place = SettingPlace::Item(item);
        b.call(&SET, owner, world(), &SlotValue::pin(KEY_ITEM, place, Value::Int(4)))
            .unwrap();
        assert!(b.view().get(&core_setting::value_row_key(&KEY_ITEM, &place)).is_none());
        assert!(b.view().get(&core_setting::pin_value_row_key(&KEY_ITEM, &place)).is_some());

        let elsewhere = core_rows::scope::Place::whole_world(id("another world"));
        for verb in [READ_ITEM, LIST_ITEM] {
            let mut call = |who, call_place, item: core_base::fingerprint::Id| {
                if verb == READ_ITEM {
                    b.call(&verb, who, call_place, &ItemKey { key: KEY_ITEM, item })
                } else {
                    b.call(&verb, who, call_place, &item)
                }
            };
            let out_of_reach = call(reader, elsewhere, item).map(|a| a.output);
            let missing = call(reader, elsewhere, no_such).map(|a| a.output);
            assert_eq!(out_of_reach, missing, "{verb}: pin-only out of reach equals no row");

            let within_ans = call(owner, world(), item).unwrap();
            assert_ne!(Ok(within_ans.output.clone()), out_of_reach);
            assert_eq!(
                call(owner, elsewhere, item).unwrap().output,
                within_ans.output,
                "{verb}: the Owner's Grant reaches the item's pin row from anywhere"
            );
            let entry = if verb == READ_ITEM {
                output::<ValueInForce>(&within_ans)
            } else {
                output::<Vec<ValueInForce>>(&within_ans)
                    .into_iter()
                    .find(|v| v.key == KEY_ITEM)
                    .expect("key listed")
            };
            assert_eq!(entry.value, Value::Int(4));
            assert_eq!(entry.source, core_setting::Source::Pin(place));
        }
    }

    // Guards against lowering the picked home's residence level generically.
    #[test]
    fn a_generic_set_of_the_level_of_the_picked_home_is_refused() {
        use core_machine::{MachineClass, MachineId, MachineRecord, MachineStanding, Residence};
        let mut b = Bench::new();
        let owner = b.person("owner", PersonKind::Human);
        b.owner(owner);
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
        let mut b = Bench::new();
        let owner = b.person("owner", PersonKind::Human);
        b.owner(owner);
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

    #[test]
    fn p07_omitted_subject_on_circle_key_reads_at_person_not_actor_via_read_at_row() {
        use super::super::memory::{PUT_ENTITY, PutEntityInput};
        use core_decls::setting::{CompareRule, KeyDecl, PlaceKind, Sync};
        use core_setting::CircleRecord;

        const PACK_NAME: Name = Name::new("p07pack");
        const PACK_NOTE: Name = Name::new("p07pack.note");
        const KEY_ROW_CIRCLE: Name = Name::new("p07pack.row_circle_cap");
        let core = super::super::testing::core_declaration();
        let mut pack_decl = core_pack_api::Declaration::new(
            PACK_NAME,
            core_pack_api::Version::new(0, 1, 0),
        );
        pack_decl.kinds.push(core_rows::store::KindDecl::new(
            PACK_NOTE,
            core_rows::memory::TABLE_ENTITY,
            core_rows::store::Shape::Entity { document: None },
        ));
        pack_decl.keys.push(
            KeyDecl::new(
                KEY_ROW_CIRCLE,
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
            .rows_of(&[PACK_NOTE])
            .sync(Sync::Install)
            .risky(),
        );
        let mut b = Bench::of(&core);
        b.tables = crate::core_body::part_a::testing::put_together(&core, &[pack_decl])
            .expect("tables put together");
        let added = core_setting::keys_new_in_build(&b.view(), &b.tables.keys).expect("new keys");
        b.apply(id("core"), added).expect("new key defaults land");

        let mut ks = core_secret::Keystore::in_memory();
        let root_h = ks.generate();
        let chain =
            core_vault::start::start_a(&ks, &root_h, [9; 32], core_rows::scope::Moment(1))
                .expect("start A");
        let mut vault = core_vault::VaultPart::made();
        core_vault::fold_frame(&mut vault, chain.first()).expect("first frame");
        let ancestry = core_vault::Ancestry::of(chain.acts());
        core_vault::fold_act(
            &mut vault,
            chain.first(),
            &core_vault::Handed {
                ancestry: &ancestry,
                kit_anchor: None,
            },
        )
        .expect("first act");
        let vault_id = chain.vault().0;
        b.folded.vault = vault.into();

        let other = b.person("other", PersonKind::Human);
        let target = b.person("target", PersonKind::Human);
        b.owner(other);

        let mut add_circle = |who: core_base::fingerprint::Id, when: u64| {
            let maker = core_scope::Actor {
                who,
                kind: core_scope::ActorKind::Human,
            };
            let room = core_scope::room::RoomRoster::make_at(
                world(),
                core_scope::roles::RoomRoles::shipped(),
                &maker,
                core_rows::scope::Moment(when),
            )
            .expect("room made")
            .roster;
            let place = CircleRecord::of(vault_id, &room, None).place();
            b.folded.scope.rooms.insert(room.room(), room);
            place
        };
        let target_circle = add_circle(target.id, 10);
        let other_circle = add_circle(other.id, 11);

        let note = PutEntityInput {
            kind: PACK_NOTE,
            origin: b"p07-note-1".to_vec(),
            label: "note".into(),
            fields: std::collections::BTreeMap::new(),
            level: 0,
            written_from: Vec::new(),
        };
        let note_key: RowKey = output(&b.call(&PUT_ENTITY, other, world(), &note).unwrap());

        let set_slot = |b: &mut Bench, slot: SettingPlace, value: i64| {
            let batch = core_setting::set(
                &b.view(),
                &b.tables.keys,
                &KEY_ROW_CIRCLE,
                slot,
                Value::Int(value),
            )
            .expect("set slot");
            b.apply(other.id, batch).expect("apply set");
        };
        set_slot(&mut b, target_circle, 12);
        set_slot(&mut b, other_circle, 70);

        let read_for = |b: &Bench| -> ValueInForce {
            let v = verbs()
                .into_iter()
                .find(|v| v.decl.name == READ_AT_ROW)
                .expect("read_at_row verb");
            let args = RowSlot {
                key: KEY_ROW_CIRCLE,
                kind: PACK_NOTE,
                row: note_key.clone(),
                person: Some(target.id),
            };
            let (frame, mut cx) = b.framed(
                &v,
                other,
                world(),
                postcard::to_allocvec(&args).expect("args encode"),
            );
            cx.for_whom = target;
            let facts = CoreFacts {
                grant_basis: b.grant_basis(&other),
                ..b.facts()
            };
            let answer = read_at_row(&cx, &b.view(), &frame, &facts).expect("read_at_row ok");
            output(&answer)
        };

        assert_eq!(read_for(&b).value, Value::Int(12));

        set_slot(&mut b, SettingPlace::Person(target.id), 5);
        set_slot(&mut b, SettingPlace::Person(other.id), 40);
        let after_person = read_for(&b);
        assert_eq!(after_person.value, Value::Int(5));
        assert_eq!(
            after_person.source,
            core_setting::Source::Row(SettingPlace::Person(target.id))
        );

        let read_verb = verbs()
            .into_iter()
            .find(|v| v.decl.name == READ)
            .expect("read verb");
        let (frame, mut cx) = b.framed(
            &read_verb,
            other,
            world(),
            postcard::to_allocvec(&KEY_ROW_CIRCLE).expect("key encodes"),
        );
        cx.for_whom = target;
        let facts = CoreFacts {
            grant_basis: b.grant_basis(&other),
            ..b.facts()
        };
        let read_answer: ValueInForce =
            output(&read(&cx, &b.view(), &frame, &facts).expect("setting.read ok"));
        assert_eq!(read_answer.value, Value::Int(5));
    }

    #[test]
    fn p09_delegate_default_recovery_and_recover_work_through_setting_set_with_clock_skew() {
        use core_decls::setting::{CompareRule, KeyDecl, PlaceKind};
        use core_gate_read::fold::{FoldOutcome, fold_run};
        use core_gate_read::folded::{FoldContext, Folded};
        use core_gate_read::types::{ReadState, Times};
        use core_grant::Holder;
        use core_grant::fold::{FirstGrants, act_kinds as grant_kinds, payload as grant_payload};
        use core_machine::MachineClass;
        use core_people::acts::{
            Admitted, KIND_PERSON_ADMITTED, PURPOSE_KEY_POSSESSION, possession_message,
        };
        use core_people::{KeyClass, PersonId};
        use core_rows::replica::CopyState;
        use core_rows::scope::{Moment, Place};
        use core_secret::Keystore;
        use core_setting::{Governors, RecoveryPolicy, ValueBound};
        use core_vault::{ActBody, ActId, RootedBy, SignedAct, vault_id_of};
        use std::sync::Arc;

        const KEY_GOV: Name = Name::new("setting.trial_gov_cap");
        const DEFAULT_DELAY_MS: u64 = 7 * 24 * 3_600_000;

        let mut declaration = super::super::testing::core_declaration();
        declaration
            .keys
            .push(core_setting::governance_recovery_delay_key());
        declaration.keys.push(
            KeyDecl::new(
                KEY_GOV,
                Value::Int(10),
                Value::Int(0),
                CompareRule::SmallerIsStricter,
            )
            .at(&[PlaceKind::Vault, PlaceKind::Project])
            .risky(),
        );
        let mut b = Bench::of(&declaration);

        let owner_id = PersonId(id("owner"));
        let steward_id = PersonId(id("steward"));
        let owner = Holder::person(owner_id);
        let first_rows =
            core_people::person::first_person(owner_id, PersonKind::Human, "owner", world());
        b.apply(owner_id.0, first_rows)
            .expect("first person written");

        let read_of = |b: &Bench, recording: Moment, authority: Moment| ReadState {
            snapshot: b.store.snapshot(),
            folded: std::sync::Arc::new(b.folded.clone()),
            tables: Arc::new(b.tables.clone()),
            verbs: Arc::default(),
            copy: CopyState {
                storage: b.copy,
                joined: true,
            },
            machine: b.machine,
            times: Times {
                recording,
                authority,
            },
        };
        let initial_read = read_of(&b, Moment(1), Moment(1));
        b.folded = Folded::from_rows(&initial_read.snapshot, &FoldContext::of(&initial_read))
            .expect("initial state from rows");

        let mut ks = Keystore::in_memory();
        let owner_key = ks.generate();
        let owner_pub = ks.public(&owner_key).expect("owner public key");
        let recovery_key = ks.generate();
        let recovery_pub = ks.public(&recovery_key).expect("recovery public key");
        let kit_key = ks.generate();
        let kit_pub = ks.public(&kit_key).expect("kit public key");
        let machine_key = ks.generate();

        let first_body =
            core_vault::start::first_act_body(owner_pub, [3; 32], RootedBy::OwnerKey, Moment(1));
        let first_act = SignedAct::sign(first_body, &ks, &owner_key).expect("first act signed");
        let vault = vault_id_of(&first_act);

        let mut seq = 1u64;
        let mut head = first_act.id();
        let mut sign_next = |kind: Name, payload: Vec<u8>, at: Moment| -> SignedAct {
            seq += 1;
            let body = ActBody {
                vault: Some(vault),
                kind,
                payload,
                signer: owner_pub,
                seq,
                parents: vec![head],
                at,
                actor: None,
            };
            let act = SignedAct::sign(body, &ks, &owner_key).expect("act signed");
            head = act.id();
            act
        };

        let people_rows = core_people::person::part_from_rows(&b.view());
        let admit = core_people::person::rooting_admissions(&people_rows).remove(0);
        let enrol =
            core_people::keys::enrol_key(&people_rows, owner_id, owner_pub, KeyClass::Device, None)
                .expect("enrol owner key");
        let possession = ks
            .sign(
                &recovery_key,
                PURPOSE_KEY_POSSESSION,
                &possession_message(
                    Some(vault),
                    owner_id,
                    recovery_pub,
                    KeyClass::RecoveryRoot,
                ),
            )
            .expect("recovery possession signed");
        let root = core_people::keys::set_recovery_root_keys(
            &people_rows,
            owner_id,
            recovery_pub,
            Some(kit_pub),
            Some(possession),
        )
        .expect("recovery root");
        let profile = core_machine::pairing::first_machine_draft(
            &ks,
            &machine_key,
            vault,
            owner_id,
            MachineClass::Yours,
        )
        .expect("first machine draft");
        let grants = grant_payload(&FirstGrants {
            first_person: owner_id,
            defaults: vec![],
            build_table: [9; 32],
        });
        let admit_steward = postcard::to_allocvec(&Admitted {
            person: steward_id,
            kind: PersonKind::Human,
            invitation: None,
            rooting: false,
            first: false,
        })
        .expect("admit steward encodes");

        let mut rooting = vec![first_act];
        for (idx, (kind, payload)) in [
            (admit.kind, admit.payload),
            (grant_kinds::FIRST_GRANTS, grants),
            (enrol.kind, enrol.payload),
            (root.kind, root.payload),
            (profile.kind, profile.payload),
            (KIND_PERSON_ADMITTED, admit_steward),
        ]
        .into_iter()
        .enumerate()
        {
            let at = Moment(2 + idx as u64);
            rooting.push(sign_next(kind, payload, at));
        }

        let fold_acts = |b: &mut Bench, acts: &[SignedAct], at: Moment| {
            let read = read_of(b, at, at);
            let steps = fold_run(&read, acts).expect("fold_run succeeds");
            assert!(
                steps.iter().all(|s| s.outcome == FoldOutcome::Counted),
                "all acts counted: {:?}",
                steps.iter().map(|s| s.outcome).collect::<Vec<_>>()
            );
            let next = steps.last().expect("at least one step").next.clone();
            let batch = steps
                .into_iter()
                .fold(Batch::new(), |acc, s| acc.and(s.batch));
            b.apply(owner_id.0, batch).expect("fold batch applies");
            b.folded = next;
        };
        fold_acts(&mut b, &rooting, Moment(10));
        b.signer = Some(owner_pub);
        assert!(b.folded.rooted);

        let project = id("project");
        let area = Place {
            project: Axis::One(project),
            ..world()
        };
        let slot = SlotId {
            key: KEY_GOV,
            place: SettingPlace::Project(project),
        };
        let earlier = 1_000u64;
        let review_earlier = b
            .folded
            .with_governance(
                &b.view(),
                &b.tables.keys,
                &slot.key,
                area,
                owner_id,
                true,
                Moment(earlier),
                None,
                |at| {
                    b.folded.setting.review_delegation(
                        at,
                        slot.clone(),
                        Governors::Steward(steward_id.0),
                        Some(ValueBound::NoWiderThan(Value::Int(6))),
                        false,
                    )
                },
            )
            .expect("default OwnerAfterDelay review built at earlier timestamp");
        assert_eq!(
            review_earlier.recovery,
            RecoveryPolicy::OwnerAfterDelay(DEFAULT_DELAY_MS)
        );
        assert_eq!(
            review_earlier.recovery_deadline,
            Some(earlier + DEFAULT_DELAY_MS)
        );

        let set_verb = verbs()
            .into_iter()
            .find(|v| v.decl.name == SET)
            .expect("setting.set verb");
        let call_set = |b: &Bench,
                        slot_value: &SlotValue,
                        proof: &GovernanceProof,
                        recording: Moment,
                        authority: Moment|
         -> Result<CoreAnswer, Refusal> {
            let mut raw = postcard::to_allocvec(slot_value).expect("slot value encodes");
            raw.extend_from_slice(&postcard::to_allocvec(proof).expect("proof encodes"));
            let (frame, mut cx) = b.framed(&set_verb, owner, area, raw);
            cx.at = recording;
            let snap = b.store.snapshot();
            let live_held_of =
                |row: &core_pack::CatalogueRow| core_pack::catalogue::live_held(&snap, row);
            let mut facts = b.facts();
            facts.times = Times {
                recording,
                authority,
            };
            let facts = CoreFacts {
                grant_basis: b.grant_basis(&owner),
                live_held_of: &live_held_of,
                ..facts
            };
            (set_verb.run)(&cx, &snap, &frame, &facts)
        };

        let write_val = SlotValue {
            key: KEY_GOV,
            place: slot.place,
            value: Value::Int(5),
        };

        // Case 1: earlier < authority < recording with earlier Some(earlier + delay).
        let delegate_authority = 5_000u64;
        let answer_earlier = call_set(
            &b,
            &write_val,
            &GovernanceProof::Delegate {
                previous: None,
                review: review_earlier.clone(),
            },
            Moment(9_000),
            Moment(delegate_authority),
        )
        .expect("setting.set admits Delegate with earlier preview deadline");
        assert_eq!(answer_earlier.acts.len(), 1);

        // Case 2: earlier < recording < authority with recovery_deadline: None.
        let mut review_none = review_earlier.clone();
        review_none.recovery_deadline = None;
        let answer_none = call_set(
            &b,
            &write_val,
            &GovernanceProof::Delegate {
                previous: None,
                review: review_none,
            },
            Moment(4_000),
            Moment(8_000),
        )
        .expect("setting.set admits Delegate with None preview deadline under OwnerAfterDelay");
        assert_eq!(answer_none.acts.len(), 1);

        // Tampered policy payloads are still rejected by setting.set.
        let mut tampered_loss = review_earlier.clone();
        tampered_loss.loss_of_access = "tampered".into();
        let mut tampered_delay = review_earlier.clone();
        tampered_delay.recovery = RecoveryPolicy::OwnerAfterDelay(1);
        for tampered in [tampered_loss, tampered_delay] {
            let err = call_set(
                &b,
                &write_val,
                &GovernanceProof::Delegate {
                    previous: None,
                    review: tampered,
                },
                Moment(9_000),
                Moment(delegate_authority),
            )
            .expect_err("tampered delegation policy rejected");
            assert_eq!(err.word, core_setting::words::GOVERNANCE_QUORUM_UNMET);
        }

        // Fold the drafted Delegate act stamped at delegate_authority; stored deadline derives
        // deterministically from act.body.at (not earlier and not recording).
        let [draft] = answer_earlier.acts.as_slice() else {
            panic!("expected one drafted setting.set act");
        };
        let delegate_act = sign_next(
            draft.kind.clone(),
            draft.payload.clone(),
            Moment(delegate_authority),
        );
        let version: ActId = delegate_act.id();
        fold_acts(&mut b, &[delegate_act], Moment(delegate_authority));

        let deadline = delegate_authority + DEFAULT_DELAY_MS;
        let (stored_version, stored_review) = b
            .folded
            .setting
            .delegation(&slot, None)
            .expect("delegation active after fold");
        assert_eq!(stored_version, version.0);
        assert_eq!(stored_review.recovery_deadline, Some(deadline));

        let recover_val = SlotValue {
            key: KEY_GOV,
            place: slot.place,
            value: Value::Int(4),
        };
        let recover = GovernanceProof::Recover { version: version.0 };

        // Clock skew 1: recording (cx.at) >= deadline, but authority < deadline -> REFUSED.
        let err = call_set(
            &b,
            &recover_val,
            &recover,
            Moment(deadline + 1_000),
            Moment(deadline - 1),
        )
        .expect_err("Recover must be refused while authority clock is before deadline");
        assert_eq!(err.word, core_setting::words::GOVERNANCE_RECOVERY_PENDING);

        // Clock skew 2: authority >= deadline while recording (cx.at) < deadline -> ADMITTED.
        let recover_answer = call_set(
            &b,
            &recover_val,
            &recover,
            Moment(deadline - 1_000),
            Moment(deadline),
        )
        .expect("Recover must be admitted once authority clock reaches deadline");
        assert_eq!(recover_answer.acts.len(), 1);

        let [recover_draft] = recover_answer.acts.as_slice() else {
            panic!("expected one drafted Recover act");
        };
        let recover_act = sign_next(
            recover_draft.kind.clone(),
            recover_draft.payload.clone(),
            Moment(deadline),
        );
        fold_acts(&mut b, &[recover_act], Moment(deadline));
        assert!(b.folded.setting.delegation(&slot, None).is_none());
    }

    #[test]
    fn p08_preflight_move_mark_governance_and_seat_slot_align_with_fold_limits() {
        use core_decls::setting::{CompareRule, KeyDecl, PlaceKind, SuppliedRule};
        use core_gate_read::fold::{FoldOutcome, fold_run};
        use core_gate_read::folded::{FoldContext, Folded};
        use core_gate_read::types::{ReadState, Times};
        use core_grant::fold::{
            FirstGrants, Give, act_kinds as grant_kinds, payload as grant_payload,
        };
        use core_grant::{Change as Edit, ChangeSet, GrantKind, Holder, Limit, LimitKind};
        use core_machine::MachineClass;
        use core_people::acts::{
            Admitted, KIND_KEY_ENROLLED, KIND_PERSON_ADMITTED, KIND_RECOVERY_ROOT_SET,
            KeyEnrolment, PURPOSE_KEY_POSSESSION, PURPOSE_KIT_SECOND, RecoveryRootSet,
            kit_add_second, kit_message, possession_message,
        };
        use core_people::{KeyClass, PersonId};
        use core_rows::replica::CopyState;
        use core_rows::scope::Moment;
        use core_secret::Keystore;
        use core_setting::{Governors, RecoveryPolicy, ValueBound};
        use core_vault::{ActBody, ActId, RootedBy, SignedAct, vault_id_of};
        use std::collections::{BTreeMap, BTreeSet};
        use std::sync::Arc;

        const KEY_GOV: Name = Name::new("setting.p08_gov_cap");
        const KEY_GOV2: Name = Name::new("setting.p08_gov_cap_two");
        const PACK_MODEL: Name = Name::new("model");
        const RULE_SEAT_OWNER: Name = Name::new("model.p08_seat_requires_owner");
        const WORD_UNDER_GRANT: Name = Name::new("model.p08_signer_under_grant");
        const DEFAULT_DELAY_MS: u64 = 7 * 24 * 3_600_000;

        fn never_wider(_a: &Value, _b: &Value) -> bool {
            false
        }
        fn require_owner_signer(
            _before: &[Value],
            _after: Option<&Value>,
            signer: ChangeSigner,
        ) -> Result<(), Refusal> {
            match signer {
                ChangeSigner::Owner => Ok(()),
                ChangeSigner::UnderGrant => Err(Refusal::new(
                    WORD_UNDER_GRANT,
                    "seat slot evaluated ChangeSigner::UnderGrant",
                )),
            }
        }
        let seat_rule = SuppliedRule {
            no_wider: never_wider,
            check: require_owner_signer,
            check_signed: None,
        };

        let mut core_decl = super::super::testing::core_declaration();
        core_decl
            .keys
            .push(core_setting::governance_recovery_delay_key());
        for k in [KEY_GOV, KEY_GOV2] {
            core_decl.keys.push(
                KeyDecl::new(
                    k,
                    Value::Int(10),
                    Value::Int(0),
                    CompareRule::SmallerIsStricter,
                )
                .at(&[PlaceKind::Vault, PlaceKind::Project])
                .risky(),
            );
        }
        let empty = Value::Map(BTreeMap::new());
        let mut model_decl =
            core_pack_api::Declaration::new(PACK_MODEL, core_pack_api::Version::new(1, 0, 0));
        model_decl.keys.push(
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
            .supplied_rule(RULE_SEAT_OWNER),
        );

        let mut b = Bench::of(&core_decl);
        let mut supplied = core_machine::settings::supplied_rules(core_pack::CORE);
        supplied.push((PACK_MODEL, RULE_SEAT_OWNER, seat_rule));
        b.tables = core_pack::put_together_with(&core_decl, &[model_decl], &supplied)
        .expect("tables with seat signer supplied rule");
        let new_keys = core_setting::keys_new_in_build(&b.view(), &b.tables.keys)
            .expect("accept model.roles default");
        b.apply(id("core"), new_keys)
            .expect("model.roles default lands");

        let owner1_id = PersonId(id("p08-owner1"));
        let owner2_id = PersonId(id("p08-owner2"));
        let steward_id = PersonId(id("p08-steward"));
        let owner1 = Holder::person(owner1_id);
        let owner2 = Holder::person(owner2_id);
        let first_rows =
            core_people::person::first_person(owner1_id, PersonKind::Human, "owner1", world());
        b.apply(owner1_id.0, first_rows)
            .expect("first person written");

        let read_of = |b: &Bench, recording: Moment, authority: Moment| ReadState {
            snapshot: b.store.snapshot(),
            folded: std::sync::Arc::new(b.folded.clone()),
            tables: Arc::new(b.tables.clone()),
            verbs: Arc::default(),
            copy: CopyState {
                storage: b.copy,
                joined: true,
            },
            machine: b.machine,
            times: Times {
                recording,
                authority,
            },
        };
        let initial_read = read_of(&b, Moment(1), Moment(1));
        b.folded = Folded::from_rows(&initial_read.snapshot, &FoldContext::of(&initial_read))
            .expect("initial state from rows");

        let mut ks = Keystore::in_memory();
        let owner1_key = ks.generate();
        let owner1_pub = ks.public(&owner1_key).expect("owner1 pub");
        let owner2_first_key = ks.generate();
        let owner2_first_pub = ks.public(&owner2_first_key).expect("owner2 first pub");
        let owner2_root_key = ks.generate();
        let owner2_root_pub = ks.public(&owner2_root_key).expect("owner2 root pub");
        let owner2_kit_key = ks.generate();
        let owner2_kit_pub = ks.public(&owner2_kit_key).expect("owner2 kit pub");
        let owner2_key = ks.generate();
        let owner2_pub = ks.public(&owner2_key).expect("owner2 pub");
        let recovery_key = ks.generate();
        let recovery_pub = ks.public(&recovery_key).expect("recovery pub");
        let kit_key = ks.generate();
        let kit_pub = ks.public(&kit_key).expect("kit pub");
        let machine_key = ks.generate();

        let first_body =
            core_vault::start::first_act_body(owner1_pub, [7; 32], RootedBy::OwnerKey, Moment(1));
        let first_act = SignedAct::sign(first_body, &ks, &owner1_key).expect("first act signed");
        let vault = vault_id_of(&first_act);

        let mut seq1 = 1u64;
        let mut seq2 = 0u64;
        let mut head = first_act.id();
        let sign_by = |ks: &Keystore,
                       who: core_secret::KeyHandle,
                       signer_pub: core_secret::PublicKey,
                       seq: &mut u64,
                       parent: ActId,
                       kind: Name,
                       payload: Vec<u8>,
                       at: Moment|
         -> SignedAct {
            *seq += 1;
            let body = ActBody {
                vault: Some(vault),
                kind,
                payload,
                signer: signer_pub,
                seq: *seq,
                parents: vec![parent],
                at,
                actor: None,
            };
            SignedAct::sign(body, ks, &who).expect("act signed")
        };

        let people_rows = core_people::person::part_from_rows(&b.view());
        let admit1 = core_people::person::rooting_admissions(&people_rows).remove(0);
        let enrol1 = core_people::keys::enrol_key(
            &people_rows,
            owner1_id,
            owner1_pub,
            KeyClass::Device,
            None,
        )
        .expect("enrol owner1 key");
        let recovery_poss = ks
            .sign(
                &recovery_key,
                PURPOSE_KEY_POSSESSION,
                &possession_message(
                    Some(vault),
                    owner1_id,
                    recovery_pub,
                    KeyClass::RecoveryRoot,
                ),
            )
            .expect("recovery possession");
        let root_set = core_people::keys::set_recovery_root_keys(
            &people_rows,
            owner1_id,
            recovery_pub,
            Some(kit_pub),
            Some(recovery_poss),
        )
        .expect("recovery root");
        let profile = core_machine::pairing::first_machine_draft(
            &ks,
            &machine_key,
            vault,
            owner1_id,
            MachineClass::Yours,
        )
        .expect("first machine draft");
        let grants = grant_payload(&FirstGrants {
            first_person: owner1_id,
            defaults: vec![],
            build_table: [9; 32],
        });
        let admit_owner2 = postcard::to_allocvec(&Admitted {
            person: owner2_id,
            kind: PersonKind::Human,
            invitation: None,
            rooting: false,
            first: false,
        })
        .expect("admit owner2");
        let owner2_first_poss = ks
            .sign(
                &owner2_first_key,
                PURPOSE_KEY_POSSESSION,
                &possession_message(Some(vault), owner2_id, owner2_first_pub, KeyClass::Device),
            )
            .expect("owner2 first possession");
        let enrol_owner2_first = postcard::to_allocvec(&KeyEnrolment {
            person: owner2_id,
            key: owner2_first_pub,
            class: KeyClass::Device,
            possession: Some(owner2_first_poss),
        })
        .expect("enrol owner2 first");
        let give_owner2 = grant_payload(&Give {
            holder: owner2,
            role: Some(core_grant::roles::OWNER),
            powers: BTreeSet::new(),
            reach: Reach::Vault,
            kind: GrantKind::Ordinary,
            line_maxima: BTreeMap::new(),
            widens: None,
        });
        let admit_steward = postcard::to_allocvec(&Admitted {
            person: steward_id,
            kind: PersonKind::Human,
            invitation: None,
            rooting: false,
            first: false,
        })
        .expect("admit steward");

        let mut rooting = vec![first_act];
        for (idx, (kind, payload)) in [
            (admit1.kind, admit1.payload),
            (grant_kinds::FIRST_GRANTS, grants),
            (enrol1.kind, enrol1.payload),
            (root_set.kind, root_set.payload),
            (profile.kind, profile.payload),
            (KIND_PERSON_ADMITTED, admit_owner2),
            (KIND_KEY_ENROLLED, enrol_owner2_first),
            (grant_kinds::GIVE, give_owner2),
            (KIND_PERSON_ADMITTED, admit_steward),
        ]
        .into_iter()
        .enumerate()
        {
            let act = sign_by(
                &ks,
                owner1_key,
                owner1_pub,
                &mut seq1,
                head,
                kind,
                payload,
                Moment(2 + idx as u64),
            );
            head = act.id();
            rooting.push(act);
        }

        let fold_counted = |b: &mut Bench, acts: &[SignedAct], at: Moment| {
            let read = read_of(b, at, at);
            let steps = fold_run(&read, acts).expect("fold_run succeeds");
            assert!(
                steps.iter().all(|s| s.outcome == FoldOutcome::Counted),
                "expected all acts counted: {:?}",
                steps.iter().map(|s| s.outcome).collect::<Vec<_>>()
            );
            let next = steps.last().expect("at least one step").next.clone();
            let batch = steps
                .into_iter()
                .fold(Batch::new(), |acc, s| acc.and(s.batch));
            b.apply(owner1_id.0, batch).expect("fold batch applies");
            b.folded = next;
        };
        fold_counted(&mut b, &rooting, Moment(20));
        // owner2 sets their own recovery root and enrols an owner-grade key through their kit.
        let mut seq2_first = 0u64;
        let owner2_root_poss = ks
            .sign(
                &owner2_root_key,
                PURPOSE_KEY_POSSESSION,
                &possession_message(
                    Some(vault),
                    owner2_id,
                    owner2_root_pub,
                    KeyClass::RecoveryRoot,
                ),
            )
            .expect("owner2 root possession");
        let set_o2_root = sign_by(
            &ks,
            owner2_first_key,
            owner2_first_pub,
            &mut seq2_first,
            head,
            KIND_RECOVERY_ROOT_SET,
            postcard::to_allocvec(&RecoveryRootSet {
                person: owner2_id,
                root: owner2_root_pub,
                possession: Some(owner2_root_poss),
                anchor: owner2_kit_pub,
            })
            .expect("owner2 root set encodes"),
            Moment(21),
        );
        head = set_o2_root.id();
        fold_counted(&mut b, &[set_o2_root], Moment(21));

        let owner2_poss = ks
            .sign(
                &owner2_key,
                PURPOSE_KEY_POSSESSION,
                &possession_message(Some(vault), owner2_id, owner2_pub, KeyClass::Device),
            )
            .expect("owner2 owner-grade possession");
        let enrol_o2_payload = postcard::to_allocvec(&KeyEnrolment {
            person: owner2_id,
            key: owner2_pub,
            class: KeyClass::Device,
            possession: Some(owner2_poss),
        })
        .expect("enrol owner2 owner-grade");
        let mut kit_body = ActBody {
            vault: Some(vault),
            kind: KIND_KEY_ENROLLED,
            payload: enrol_o2_payload,
            signer: owner2_root_pub,
            seq: 1,
            parents: vec![head],
            at: Moment(22),
            actor: None,
        };
        let kit_second = ks
            .sign(
                &owner2_kit_key,
                PURPOSE_KIT_SECOND,
                &kit_message(&kit_body, &kit_body.payload),
            )
            .expect("owner2 kit second signature");
        kit_add_second(&mut kit_body, &kit_second);
        let enrol_o2_owner_grade =
            SignedAct::sign(kit_body, &ks, &owner2_root_key).expect("kit act signed");
        head = enrol_o2_owner_grade.id();
        fold_counted(&mut b, &[enrol_o2_owner_grade], Moment(22));
        b.signer = Some(owner2_pub);
        assert!(b.folded.rooted);
        assert!(
            b.folded
                .people
                .key_record(&owner2_pub)
                .is_some_and(|r| r.owner_grade),
            "owner2 device key must be owner-grade"
        );

        let root_grant = b
            .folded
            .grant
            .standing_of(&owner1)
            .into_iter()
            .find(|g| core_grant::judge::is_owner_grant(g))
            .expect("owner1 root grant")
            .id;

        let mut issue_seq = 0u64;
        let mut release_seq = 0u64;
        let mut issue_limit = |b: &mut Bench,
                               head: &mut ActId,
                               seq1: &mut u64,
                               reach: Reach,
                               kind: LimitKind,
                               at: Moment|
         -> core_base::fingerprint::Id {
            issue_seq += 1;
            let edit = ChangeSet {
                change_set_id: id(&format!("p08-preflight-limit-{issue_seq}")),
                authored_under: Some(root_grant),
                change: Edit::Block(Limit {
                    subject: owner2,
                    reach,
                    kind,
                    expires: None,
                }),
            };
            let act = sign_by(
                &ks,
                owner1_key,
                owner1_pub,
                seq1,
                *head,
                edit.kind(),
                postcard::to_allocvec(&edit).expect("limit encodes"),
                at,
            );
            *head = act.id();
            fold_counted(b, &[act], at);
            head.0
        };
        let mut release_limit = |b: &mut Bench,
                                 head: &mut ActId,
                                 seq1: &mut u64,
                                 limit: core_base::fingerprint::Id,
                                 at: Moment| {
            release_seq += 1;
            let edit = ChangeSet {
                change_set_id: id(&format!("p08-preflight-release-{release_seq}")),
                authored_under: Some(root_grant),
                change: Edit::ReleaseLimit(limit),
            };
            let act = sign_by(
                &ks,
                owner1_key,
                owner1_pub,
                seq1,
                *head,
                edit.kind(),
                postcard::to_allocvec(&edit).expect("release encodes"),
                at,
            );
            *head = act.id();
            fold_counted(b, &[act], at);
        };

        let all_verbs = verbs();
        let find_verb = |name: &Name| {
            all_verbs
                .iter()
                .find(|v| v.decl.name == *name)
                .expect("verb exists")
        };
        let move_mark_verb = find_verb(&MOVE_MARK);
        let set_verb = find_verb(&SET);
        let seat_verb = find_verb(&SEAT_SLOT);

        let run_verb = |b: &Bench,
                        folded_override: Option<&Folded>,
                        verb: &CoreVerb,
                        actor: Holder,
                        place: Place,
                        raw: Vec<u8>,
                        at: Moment|
         -> Result<CoreAnswer, Refusal> {
            let (frame, mut cx) = b.framed(verb, actor, place, raw);
            cx.at = at;
            let snap = b.store.snapshot();
            let live_held_of =
                |row: &core_pack::CatalogueRow| core_pack::catalogue::live_held(&snap, row);
            let mut facts = b.facts();
            if let Some(f) = folded_override {
                facts.folded = f;
            }
            facts.times = Times {
                recording: at,
                authority: at,
            };
            let facts = CoreFacts {
                grant_basis: b.grant_basis(&actor),
                live_held_of: &live_held_of,
                ..facts
            };
            (verb.run)(&cx, &snap, &frame, &facts)
        };

        let vp = crate::core_body::part_b::vault_place();
        let proj_a = id("p08-preflight-proj-a");
        let proj_b = id("p08-preflight-proj-b");
        let area_a = Place {
            project: Axis::One(proj_a),
            ..vp
        };
        let area_b = Place {
            project: Axis::One(proj_b),
            ..vp
        };

        // (a) `move_mark` under `LimitKind::Restrict { removes: [ACT_SET] }` vs `[ACT_MOVE_MARK]`.
        let lim_set = issue_limit(
            &mut b,
            &mut head,
            &mut seq1,
            Reach::Vault,
            LimitKind::Restrict {
                removes: [core_setting::ACT_SET].into(),
            },
            Moment(30),
        );
        let move_to_risky = MarkMove {
            key: KEY_CAP,
            to: SetBy::Risky,
        };
        let move_ans = run_verb(
            &b,
            None,
            move_mark_verb,
            owner2,
            vp,
            postcard::to_allocvec(&move_to_risky).expect("mark move encodes"),
            Moment(31),
        )
        .expect("ACT_SET restrict must NOT refuse owner's move_mark");
        assert_eq!(move_ans.acts.len(), 1);
        assert_eq!(move_ans.acts[0].kind, core_setting::ACT_MOVE_MARK);
        let move_act = sign_by(
            &ks,
            owner2_key,
            owner2_pub,
            &mut seq2,
            head,
            move_ans.acts[0].kind.clone(),
            move_ans.acts[0].payload.clone(),
            Moment(31),
        );
        head = move_act.id();
        fold_counted(&mut b, &[move_act], Moment(31));
        assert_eq!(
            b.folded.setting.mark(&KEY_CAP),
            Some(SetBy::Risky),
            "fold owner_at also permits move_mark under ACT_SET restrict"
        );
        release_limit(&mut b, &mut head, &mut seq1, lim_set, Moment(32));

        let lim_move = issue_limit(
            &mut b,
            &mut head,
            &mut seq1,
            Reach::Vault,
            LimitKind::Restrict {
                removes: [core_setting::ACT_MOVE_MARK].into(),
            },
            Moment(33),
        );
        let move_to_normal = MarkMove {
            key: KEY_CAP,
            to: SetBy::Normal,
        };
        let err = run_verb(
            &b,
            None,
            move_mark_verb,
            owner2,
            vp,
            postcard::to_allocvec(&move_to_normal).expect("mark move encodes"),
            Moment(34),
        )
        .expect_err("ACT_MOVE_MARK restrict must refuse move_mark");
        assert_eq!(err.word, core_setting::words::MARK_NEEDS_OWNER);
        let blocked_move_act = sign_by(
            &ks,
            owner2_key,
            owner2_pub,
            &mut seq2.clone(),
            head,
            core_setting::ACT_MOVE_MARK,
            move_to_normal.encode(),
            Moment(34),
        );
        let move_steps = fold_run(&read_of(&b, Moment(34), Moment(34)), &[blocked_move_act])
            .expect("fold_run");
        assert_eq!(
            move_steps[0].next.setting.mark(&KEY_CAP),
            Some(SetBy::Risky),
            "fold owner_at also rejects mark move under ACT_MOVE_MARK restrict"
        );
        release_limit(&mut b, &mut head, &mut seq1, lim_move, Moment(35));

        // (b1) Governed `change` (`with_governance`) and delegation recovery error word under
        //      project-scoped and per-key Owner-basis Limits.
        let gov_slot_a = SlotId {
            key: KEY_GOV,
            place: SettingPlace::Project(proj_a),
        };
        let delegate_at = Moment(1_000);
        let review_a = b
            .folded
            .with_governance(
                &b.view(),
                &b.tables.keys,
                &gov_slot_a.key,
                area_a,
                owner1_id,
                true,
                delegate_at,
                None,
                |at| {
                    b.folded.setting.review_delegation(
                        at,
                        gov_slot_a.clone(),
                        Governors::Steward(steward_id.0),
                        Some(ValueBound::NoWiderThan(Value::Int(6))),
                        false,
                    )
                },
            )
            .expect("owner1 reviews delegation");
        assert_eq!(
            review_a.recovery,
            RecoveryPolicy::OwnerAfterDelay(DEFAULT_DELAY_MS)
        );
        let call_gov_set = |b: &Bench,
                            actor: Holder,
                            area: Place,
                            val: &SlotValue,
                            proof: Option<&GovernanceProof>,
                            at: Moment|
         -> Result<CoreAnswer, Refusal> {
            let mut raw = postcard::to_allocvec(val).expect("slot value encodes");
            if let Some(p) = proof {
                raw.extend_from_slice(&postcard::to_allocvec(p).expect("proof encodes"));
            }
            run_verb(b, None, set_verb, actor, area, raw, at)
        };

        let del_ans = call_gov_set(
            &b,
            owner1,
            area_a,
            &SlotValue {
                key: KEY_GOV,
                place: SettingPlace::Project(proj_a),
                value: Value::Int(5),
            },
            Some(&GovernanceProof::Delegate {
                previous: None,
                review: review_a.clone(),
            }),
            delegate_at,
        )
        .expect("owner1 delegates slot");
        let del_act = sign_by(
            &ks,
            owner1_key,
            owner1_pub,
            &mut seq1,
            head,
            del_ans.acts[0].kind.clone(),
            del_ans.acts[0].payload.clone(),
            delegate_at,
        );
        let del_version = del_act.id().0;
        head = del_act.id();
        fold_counted(&mut b, &[del_act], delegate_at);

        let after_deadline = Moment(delegate_at.0 + DEFAULT_DELAY_MS);
        let recover_val = SlotValue {
            key: KEY_GOV,
            place: SettingPlace::Project(proj_a),
            value: Value::Int(4),
        };
        let recover_proof = GovernanceProof::Recover {
            version: del_version,
        };

        // Baseline before Limit: owner2 sees GOVERNANCE_RECOVERY_PENDING on plain change
        // and can draft Recover.
        let err_plain_before = call_gov_set(&b, owner2, area_a, &recover_val, None, after_deadline)
            .expect_err("delegated slot refuses plain edit");
        assert_eq!(
            err_plain_before.word,
            core_setting::words::GOVERNANCE_RECOVERY_PENDING
        );
        let recover_before = call_gov_set(
            &b,
            owner2,
            area_a,
            &recover_val,
            Some(&recover_proof),
            after_deadline,
        )
        .expect("unsuppressed owner2 can draft Recover after deadline");

        // Prepare undelegated KEY_GOV2 delegation review (built as unsuppressed owner1).
        let review_gov2_a = b
            .folded
            .with_governance(
                &b.view(),
                &b.tables.keys,
                &KEY_GOV2,
                area_a,
                owner1_id,
                true,
                after_deadline,
                None,
                |at| {
                    b.folded.setting.review_delegation(
                        at,
                        SlotId {
                            key: KEY_GOV2,
                            place: SettingPlace::Project(proj_a),
                        },
                        Governors::Steward(steward_id.0),
                        Some(ValueBound::NoWiderThan(Value::Int(6))),
                        false,
                    )
                },
            )
            .expect("review gov2 at proj_a");
        let review_gov2_b = b
            .folded
            .with_governance(
                &b.view(),
                &b.tables.keys,
                &KEY_GOV2,
                area_b,
                owner1_id,
                true,
                after_deadline,
                None,
                |at| {
                    b.folded.setting.review_delegation(
                        at,
                        SlotId {
                            key: KEY_GOV2,
                            place: SettingPlace::Project(proj_b),
                        },
                        Governors::Steward(steward_id.0),
                        Some(ValueBound::NoWiderThan(Value::Int(6))),
                        false,
                    )
                },
            )
            .expect("review gov2 at proj_b");

        // Project-scoped Owner-basis Limit on ACT_SET at proj_a: governor_live stays true, so
        // `with_governance` and plain change distinguish `owner == false` cleanly.
        let lim_proj_gov = issue_limit(
            &mut b,
            &mut head,
            &mut seq1,
            Reach::At(area_a),
            LimitKind::Restrict {
                removes: [core_setting::ACT_SET].into(),
            },
            Moment(after_deadline.0 + 1),
        );
        let at_gov_check = Moment(after_deadline.0 + 2);
        let err_plain_proj = call_gov_set(&b, owner2, area_a, &recover_val, None, at_gov_check)
            .expect_err("limited owner2 gets BOUND_REFUSED, matching fold");
        assert_eq!(err_plain_proj.word, core_setting::words::BOUND_REFUSED);

        let err_recover_proj = call_gov_set(
            &b,
            owner2,
            area_a,
            &recover_val,
            Some(&recover_proof),
            at_gov_check,
        )
        .expect_err("project-limited owner2 cannot Recover (owner == false)");
        assert_eq!(
            err_recover_proj.word,
            core_setting::words::GOVERNANCE_RECOVERY_PENDING
        );
        // Fold agrees: signing the earlier Recover draft under this Limit is Refused by fold.
        let recover_act = sign_by(
            &ks,
            owner2_key,
            owner2_pub,
            &mut seq2.clone(),
            head,
            recover_before.acts[0].kind.clone(),
            recover_before.acts[0].payload.clone(),
            at_gov_check,
        );
        let recover_steps = fold_run(&read_of(&b, at_gov_check, at_gov_check), &[recover_act])
            .expect("fold_run");
        assert_eq!(recover_steps[0].outcome, FoldOutcome::Refused);

        let err_delegate_proj = call_gov_set(
            &b,
            owner2,
            area_a,
            &SlotValue {
                key: KEY_GOV2,
                place: SettingPlace::Project(proj_a),
                value: Value::Int(5),
            },
            Some(&GovernanceProof::Delegate {
                previous: None,
                review: review_gov2_a,
            }),
            at_gov_check,
        )
        .expect_err("project-limited owner2 cannot Delegate (owner == false)");
        assert_eq!(err_delegate_proj.word, core_setting::words::RISKY_NEEDS_OWNER);

        // Unaffected proj_b still lets owner2 Delegate.
        call_gov_set(
            &b,
            owner2,
            area_b,
            &SlotValue {
                key: KEY_GOV2,
                place: SettingPlace::Project(proj_b),
                value: Value::Int(5),
            },
            Some(&GovernanceProof::Delegate {
                previous: None,
                review: review_gov2_b,
            }),
            at_gov_check,
        )
        .expect("proj_a Limit must not block governance on proj_b");

        release_limit(
            &mut b,
            &mut head,
            &mut seq1,
            lim_proj_gov,
            Moment(after_deadline.0 + 3),
        );

        // Per-key (`setting.key.<KEY_GOV>`) Owner-basis Limit also evaluates `owner == false`.
        let lim_key_gov = issue_limit(
            &mut b,
            &mut head,
            &mut seq1,
            Reach::Vault,
            LimitKind::Restrict {
                removes: [core_grant::judge::setting_key_power(&KEY_GOV).expect("key power")]
                    .into(),
            },
            Moment(after_deadline.0 + 4),
        );
        let at_key_gov = Moment(after_deadline.0 + 5);
        let err_plain_key = call_gov_set(&b, owner2, area_a, &recover_val, None, at_key_gov)
            .expect_err("per-key limited owner2 gets BOUND_REFUSED");
        assert_eq!(err_plain_key.word, core_setting::words::BOUND_REFUSED);
        assert!(
            call_gov_set(
                &b,
                owner2,
                area_a,
                &recover_val,
                Some(&recover_proof),
                at_key_gov,
            )
            .is_err(),
            "per-key limited owner2 cannot Recover"
        );
        release_limit(
            &mut b,
            &mut head,
            &mut seq1,
            lim_key_gov,
            Moment(after_deadline.0 + 6),
        );

        // (b2) `prepare_seat_slot` (rooted) and `seat_slot` (unrooted) under project-scoped
        //      and per-key (`setting.key.model.roles`) Owner-basis Limits.
        let call_prepare_seat = |b: &Bench,
                                 place: SettingPlace,
                                 area: Place,
                                 at: Moment|
         -> Result<PreparedSeatSlot, Refusal> {
                let write = SeatSlotWrite {
                    place,
                    role: "primary".into(),
                    seen: Vec::new(),
                    change: SeatSlotChange::Replace(vec!["offer-a".into()]),
                };
                let (frame, mut cx) = b.framed(
                    seat_verb,
                    owner2,
                    area,
                    postcard::to_allocvec(&write).expect("seat write encodes"),
                );
                cx.at = at;
                let snap = b.store.snapshot();
                let live_held_of =
                    |row: &core_pack::CatalogueRow| core_pack::catalogue::live_held(&snap, row);
                let mut facts = b.facts();
                facts.times = Times {
                    recording: at,
                    authority: at,
                };
                let facts = CoreFacts {
                    grant_basis: b.grant_basis(&owner2),
                    live_held_of: &live_held_of,
                    ..facts
                };
                prepare_seat_slot(&cx, &snap, &frame, &facts)
            };
        let call_unrooted_seat = |b: &Bench,
                                  place: SettingPlace,
                                  area: Place,
                                  at: Moment|
         -> Result<CoreAnswer, Refusal> {
                let mut unrooted = b.folded.clone();
                unrooted.rooted = false;
                let write = SeatSlotWrite {
                    place,
                    role: "primary".into(),
                    seen: Vec::new(),
                    change: SeatSlotChange::Replace(vec!["offer-a".into()]),
                };
                run_verb(
                    b,
                    Some(&unrooted),
                    seat_verb,
                    owner2,
                    area,
                    postcard::to_allocvec(&write).expect("seat write encodes"),
                    at,
                )
            };

        let at_seat_base = Moment(after_deadline.0 + 10);
        let prepared_base =
            call_prepare_seat(&b, SettingPlace::Project(proj_a), area_a, at_seat_base)
                .expect("unsuppressed owner2 prepares seat slot as ChangeSigner::Owner");
        call_unrooted_seat(&b, SettingPlace::Project(proj_a), area_a, at_seat_base)
            .expect("unsuppressed owner2 runs unrooted seat_slot as ChangeSigner::Owner");

        // Project-scoped Owner-basis Limit at proj_a forces ChangeSigner::UnderGrant on BOTH
        // `prepare_seat_slot` and `seat_slot` (matching fold), while proj_b stays Owner.
        let lim_proj_seat = issue_limit(
            &mut b,
            &mut head,
            &mut seq1,
            Reach::At(area_a),
            LimitKind::Deny,
            Moment(after_deadline.0 + 11),
        );
        let at_seat_proj = Moment(after_deadline.0 + 12);
        let err_prep_proj =
            call_prepare_seat(&b, SettingPlace::Project(proj_a), area_a, at_seat_proj)
                .err()
                .expect("project Limit must make prepare_seat_slot evaluate UnderGrant");
        assert_eq!(err_prep_proj.word, WORD_UNDER_GRANT);
        let err_unrooted_proj =
            call_unrooted_seat(&b, SettingPlace::Project(proj_a), area_a, at_seat_proj)
                .expect_err("project Limit must make seat_slot evaluate UnderGrant");
        assert_eq!(err_unrooted_proj.word, WORD_UNDER_GRANT);

        // Fold agrees: signing the drafted seat act under the proj_a Limit does NOT settle.
        let seat_act = sign_by(
            &ks,
            owner2_key,
            owner2_pub,
            &mut seq2.clone(),
            head,
            prepared_base.draft.kind.clone(),
            prepared_base.draft.payload.clone(),
            at_seat_proj,
        );
        let seat_steps =
            fold_run(&read_of(&b, at_seat_proj, at_seat_proj), &[seat_act]).expect("fold_run");
        let seat_rev = seat_steps[0]
            .next
            .setting
            .slot_revision(
                &SlotId {
                    key: KEY_MODEL_ROLES,
                    place: SettingPlace::Project(proj_a),
                },
                &b.tables.keys,
            )
            .expect("slot revision");
        assert_eq!(
            seat_rev.value, None,
            "fold must also evaluate ChangeSigner::UnderGrant under proj_a Limit"
        );

        // Unaffected proj_b still evaluates ChangeSigner::Owner in both paths.
        call_prepare_seat(&b, SettingPlace::Project(proj_b), area_b, at_seat_proj)
            .expect("proj_a Limit must not suppress prepare_seat_slot on proj_b");
        call_unrooted_seat(&b, SettingPlace::Project(proj_b), area_b, at_seat_proj)
            .expect("proj_a Limit must not suppress seat_slot on proj_b");

        release_limit(
            &mut b,
            &mut head,
            &mut seq1,
            lim_proj_seat,
            Moment(after_deadline.0 + 13),
        );

        // Per-key (`setting.key.model.roles`) Owner-basis Limit forces ChangeSigner::UnderGrant
        // on BOTH `prepare_seat_slot` and `seat_slot`, and releasing restores Owner.
        let lim_key_seat = issue_limit(
            &mut b,
            &mut head,
            &mut seq1,
            Reach::Vault,
            LimitKind::Restrict {
                removes: [core_grant::judge::setting_key_power(&KEY_MODEL_ROLES)
                    .expect("model.roles key power")]
                .into(),
            },
            Moment(after_deadline.0 + 14),
        );
        let at_seat_key = Moment(after_deadline.0 + 15);
        let err_prep_key =
            call_prepare_seat(&b, SettingPlace::Project(proj_a), area_a, at_seat_key)
                .err()
                .expect("per-key Limit must make prepare_seat_slot evaluate UnderGrant");
        assert_eq!(err_prep_key.word, WORD_UNDER_GRANT);
        let err_unrooted_key =
            call_unrooted_seat(&b, SettingPlace::Project(proj_a), area_a, at_seat_key)
                .expect_err("per-key Limit must make seat_slot evaluate UnderGrant");
        assert_eq!(err_unrooted_key.word, WORD_UNDER_GRANT);

        release_limit(
            &mut b,
            &mut head,
            &mut seq1,
            lim_key_seat,
            Moment(after_deadline.0 + 16),
        );
        let at_seat_released = Moment(after_deadline.0 + 17);
        call_prepare_seat(&b, SettingPlace::Project(proj_a), area_a, at_seat_released)
            .expect("released per-key Limit restores Owner in prepare_seat_slot");
        call_unrooted_seat(&b, SettingPlace::Project(proj_a), area_a, at_seat_released)
            .expect("released per-key Limit restores Owner in seat_slot");
    }

    #[test]
    fn pin_write_mode_value_args_change_reaches_changed_by_and_preflight_proposal() {
        let mut b = Bench::new();
        let owner = b.person("owner", PersonKind::Human);
        b.owner(owner);
        b.call(&MOVE_MARK, owner, world(), &MarkMove { key: KEY_CAP, to: SetBy::Risky }).unwrap();
        let place = world();
        let pin_set = SlotValue::pin(KEY_CAP, SettingPlace::Vault, Value::Int(4));
        let pin_clear = Slot::pin(KEY_CAP, SettingPlace::Vault);

        // 1. changed_by distinguishes Value vs Pin.
        let val_set = SlotValue {
            key: KEY_CAP,
            place: SettingPlace::Vault,
            value: Value::Int(4),
        };
        assert_eq!(changed_by(&SET, &encode(&val_set)), Some(Changed::Value(KEY_CAP)));
        assert_eq!(changed_by(&SET, &encode(&pin_set)), Some(Changed::Pin(KEY_CAP)));
        assert_eq!(changed_by(&CLEAR, &encode(&pin_clear)), Some(Changed::Pin(KEY_CAP)));

        // 2. change_reaches treats EVERY Pin set or clear as Direction::Loosens -> SecurityControlOff on Risky!
        assert_eq!(
            b.reaches(&SET, owner, place, &pin_set),
            vec![core_checkin::effects::SECURITY_CONTROL_OFF],
            "Risky Pin set classifies as Loosens and reaches SecurityControlOff"
        );
        assert_eq!(
            b.reaches(&CLEAR, owner, place, &pin_clear),
            vec![core_checkin::effects::SECURITY_CONTROL_OFF],
            "a Risky Pin clear classifies as Loosens and reaches SecurityControlOff"
        );

        // 3. preflight_proposal strictly rejects WriteMode::Pin.
        let set_v = verbs().into_iter().find(|v| v.decl.name == SET).unwrap();
        let clear_v = verbs().into_iter().find(|v| v.decl.name == CLEAR).unwrap();
        let (set_frame, set_cx) = b.framed(&set_v, owner, place, encode(&pin_set));
        let (clear_frame, clear_cx) = b.framed(&clear_v, owner, place, encode(&pin_clear));
        let snap = b.store.snapshot();
        let facts = b.facts();
        assert_eq!(
            preflight_proposal(&SET, &set_cx, &snap, &set_frame, &facts)
                .unwrap_err()
                .word,
            core_grant::words::MISSING_POWER
        );
        assert_eq!(
            preflight_proposal(&CLEAR, &clear_cx, &snap, &clear_frame, &facts)
                .unwrap_err()
                .word,
            core_grant::words::MISSING_POWER
        );

        // 4. Malformed / non-canonical trailing bytes are strictly refused (never fall back to Value).
        let mut malformed = encode(&SlotValue {
            key: KEY_CAP,
            place: SettingPlace::Vault,
            value: Value::Int(5),
        });
        malformed.push(0x02);
        let (bad_frame, bad_cx) = b.framed(&set_v, owner, place, malformed.clone());
        assert!(change_reaches(&SET, &bad_cx, &snap, &bad_frame, &facts).is_err());
        drop(snap);
        assert!(b.call_raw(&SET, owner, place, malformed).is_err());
    }

    #[test]
    fn pack_actor_resolves_and_populates_own_layer_kin() {
        use core_decls::grant::pack_holder;
        use core_decls::setting::{CompareRule, KeyDecl, PlaceKind};

        const ALPHA: Name = Name::new("alpha");
        const BETA: Name = Name::new("beta");
        const KEY_ALPHA: Name = Name::new("alpha.limit");
        const KEY_BETA: Name = Name::new("beta.limit");
        const GHOST: Name = Name::new("ghost");

        let core = super::super::testing::core_declaration();
        let pack = |name, key| {
            let mut declaration =
                core_pack_api::Declaration::new(name, core_pack_api::Version::new(0, 1, 0));
            declaration.keys.push(
                KeyDecl::new(
                    key,
                    Value::Int(10),
                    Value::Int(0),
                    CompareRule::SmallerIsStricter,
                )
                .at(&[PlaceKind::Vault, PlaceKind::Machine])
                .sync(Sync::Install),
            );
            declaration
        };
        let alpha_decl = pack(ALPHA, KEY_ALPHA);
        let mut b = Bench::of(&core);
        b.tables = crate::core_body::part_a::testing::put_together(
            &core,
            &[alpha_decl.clone(), pack(BETA, KEY_BETA)],
        )
        .unwrap();
        let added = core_setting::keys_new_in_build(&b.view(), &b.tables.keys).unwrap();
        b.apply(id("core"), added).unwrap();

        let set = verbs().into_iter().find(|v| v.decl.name == SET).unwrap();
        let slot = SlotValue {
            key: KEY_ALPHA,
            place: SettingPlace::Vault,
            value: Value::Int(4),
        };
        let context = |name| b.framed(&set, pack_holder(&name), world(), encode(&slot)).1;
        let alpha = context(ALPHA);
        let beta = context(BETA);
        let ghost = context(GHOST);
        assert_eq!(
            setting_actor(&alpha, &b.facts()).unwrap(),
            Actor::Pack(ALPHA)
        );
        assert_eq!(
            setting_actor(&ghost, &b.facts()).unwrap_err().word,
            words::PACK_ACTOR_UNNAMED
        );
        let caller = GHOST;
        let called = CoreFacts {
            called_by: Some(&caller),
            ..b.facts()
        };
        assert_eq!(setting_actor(&ghost, &called).unwrap(), Actor::Pack(GHOST));

        // Once the catalogue is populated, a compiled but inactive pack is not an actor.
        let (_, batch) =
            core_pack::catalogue::install_given(&b.view(), &alpha_decl, false, world()).unwrap();
        b.apply(id("core"), batch).unwrap();
        b.folded.refresh_active_catalogue(&b.view(), &b.tables);
        assert_eq!(
            setting_actor(&beta, &b.facts()).unwrap_err().word,
            words::PACK_ACTOR_UNNAMED
        );
        let actor = setting_actor(&alpha, &b.facts()).unwrap();
        assert_eq!(actor, Actor::Pack(ALPHA));
        let kin = setting_kin(&actor, &b.facts());
        assert_eq!(kin.pack_keys, [KEY_ALPHA].into_iter().collect());
        // Only a pack's default is its own layer, not another pack's default or a vault value.
        let classify = |key| {
            core_setting::classify_default(
                &b.view(),
                &b.tables.keys,
                &actor,
                &kin,
                &key,
                &slot.value,
            )
            .unwrap()
        };
        assert_eq!(classify(KEY_ALPHA).relation, RowRelation::OwnLayer);
        assert_eq!(classify(KEY_ALPHA).direction, Direction::Tightens);
        assert_eq!(classify(KEY_BETA).relation, RowRelation::Other);
        let change: Change = output(&b.call(&SET, alpha.actor, world(), &slot).unwrap());
        assert_eq!(change.direction, Direction::Tightens);
        assert_eq!(change.relation, RowRelation::Other);
        let read: ValueInForce = output(&b.call(&READ, alpha.actor, world(), &KEY_ALPHA).unwrap());
        assert_eq!(read.value, slot.value);
        let clear = Slot {
            key: KEY_ALPHA,
            place: slot.place,
        };
        let cleared: Change = output(&b.call(&CLEAR, alpha.actor, world(), &clear).unwrap());
        assert_eq!(cleared.direction, Direction::Loosens);
    }

    #[test]
    fn grantor_parent_populates_kin_children_and_writes_child_slot() {
        let mut b = Bench::new();
        let owner = b.person("owner", PersonKind::Human);
        let parent = b.person("parent", PersonKind::Human);
        let stranger = b.person("stranger", PersonKind::Human);
        let child = b.person("child", PersonKind::Agent);
        b.owner(owner);

        for (giver, holder, powers, tag) in [
            (
                owner,
                parent,
                vec![powers::GIVE, powers::READ, SET],
                "give-parent",
            ),
            (
                owner,
                stranger,
                vec![powers::GIVE, powers::READ, SET],
                "give-stranger",
            ),
            (parent, child, vec![powers::READ], "give-child"),
        ] {
            let give = core_grant::fold::Give::new(
                holder,
                None,
                powers.into_iter().collect(),
                Reach::Vault,
                core_grant::GrantKind::Ordinary,
            );
            let (part, rows) = core_grant::rows::apply_on_one_machine(
                &b.view(),
                &b.folded.grant,
                giver.as_person(),
                &core_grant::fold::act_kinds::GIVE,
                &core_grant::fold::payload(&give),
                id(tag),
                b.now(),
                &b.folded.people,
                &core_grant::default_role_table(),
                &ParentChain::alone(world()),
                &world(),
            )
            .unwrap();
            b.folded.grant = part.into();
            b.apply(giver.id, rows).unwrap();
        }

        let parent_kin = setting_kin(&Actor::Person(parent.id), &b.facts());
        assert!(parent_kin.children.contains(&child.id));
        assert!(!parent_kin.children.contains(&parent.id));
        assert!(
            setting_kin(&Actor::Person(stranger.id), &b.facts())
                .children
                .is_empty()
        );

        // Verified grantor writes child's Person slot and gets RowRelation::Child.
        let child_set = SlotValue {
            key: KEY_CAP,
            place: SettingPlace::Person(child.id),
            value: Value::Int(5),
        };
        let landed: Change = output(&b.call(&SET, parent, world(), &child_set).unwrap());
        assert_eq!(landed.relation, RowRelation::Child);
        assert_eq!(landed.direction, Direction::Tightens);

        // Writing a child slot does not give read access to that person's private slot.
        let read = Slot {
            key: KEY_CAP,
            place: child_set.place,
        };
        assert_eq!(
            b.call(&READ_SLOT, parent, world(), &read).unwrap_err().word,
            words::OUTSIDE_THE_PLACE
        );

        assert_eq!(
            b.call(&SET, stranger, world(), &child_set)
                .unwrap_err()
                .word,
            words::OUTSIDE_THE_PLACE
        );

        // Own slot still classifies as RowRelation::Own.
        let own_set = SlotValue {
            key: KEY_CAP,
            place: SettingPlace::Person(parent.id),
            value: Value::Int(6),
        };
        let own_landed: Change = output(&b.call(&SET, parent, world(), &own_set).unwrap());
        assert_eq!(own_landed.relation, RowRelation::Own);

        // Once child's Grant is taken back, parent is no longer grantor and is refused.
        let child_grant = b.folded.grant.standing_of(&child)[0].id;
        let tb = core_grant::fold::TakeBack { grant: child_grant };
        let (part, rows) = core_grant::rows::apply_on_one_machine(
            &b.view(),
            &b.folded.grant,
            parent.as_person(),
            &core_grant::fold::act_kinds::TAKE_BACK,
            &core_grant::fold::payload(&tb),
            id("take-back-child"),
            b.now(),
            &b.folded.people,
            &core_grant::default_role_table(),
            &ParentChain::alone(world()),
            &world(),
        )
        .expect("take back applies");
        b.folded.grant = part.into();
        b.apply(parent.id, rows).unwrap();

        assert!(
            setting_kin(&Actor::Person(parent.id), &b.facts())
                .children
                .is_empty()
        );
        assert_eq!(
            b.call(&SET, parent, world(), &child_set).unwrap_err().word,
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
