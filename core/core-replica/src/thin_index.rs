//! The thin index for shallow machines (`oneiron-arch-0023b:518`, `TRIAL[replica-27]`):
//! what exists, its title and its time, without any content body, document, or turns.
//!
//! Each thin index row lives in its own table (`replica.thin_index`, kind `replica.thin_index`)
//! and is never the content row itself. Its `row.place` matches the summarized content row's
//! place (so machine `Carriage` and caller place scope hold) and its `row.readers` preserves
//! sensitivity bands and held-row visibility (`ReaderRule::Holders` / `memory.holders`), failing
//! closed so an unauthorized caller never sees even the title of a held item.

use crate::merge::MergeRule;
use crate::unit::{CarriedRow, Unit};
use crate::{KIND_THIN_INDEX, TABLE_THIN_INDEX};
use core_base::fingerprint::Id;
use core_base::register::Name;
use core_memory::holders_key;
use core_memory::lineage::{Held, SealCause, SourceMark, lineage_held, lineage_key};
use core_memory::shapes::is_content_table;
use core_memory::word_band::{PlainBand, plain_band_of, strict_content_level};
use core_rows::conversation::{ConversationBody, KEPT_TABLES, Within, conversation_of};
use core_rows::memory::{EntityBody, Holder, Holders, TABLE_ENTITY};
use core_rows::readers::Readers;
use core_rows::scope::{Moment, Place, level};
use core_rows::store::{ReaderRule, Row, RowKey, Stamp, WholeView};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// One entry of the thin index: what exists, its kind, its title and its time.
/// Never carries note text, task briefs, record bodies, or conversation turns.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThinIndexEntry {
    /// The content row this entry summarizes (e.g. `memory.entity` for a task or note).
    pub target: RowKey,
    /// The declared kind of the item (e.g. `tasks.task`, `notes.note`, `notes.note.private`).
    pub kind: Name,
    /// The item's title/label (empty if untitled).
    pub title: String,
    /// Creation or last-written moment of the item.
    pub time: Moment,
}

/// The row key in `replica.thin_index` for `target`.
pub fn thin_index_key(target: &RowKey) -> RowKey {
    RowKey::new(
        TABLE_THIN_INDEX,
        postcard::to_allocvec(target).expect("a row key encodes"),
    )
}

/// The target content row key named by a `replica.thin_index` key. Fails closed.
pub fn target_of_thin_index_key(key: &RowKey) -> Option<RowKey> {
    if key.table != TABLE_THIN_INDEX {
        return None;
    }
    let target: RowKey = postcard::from_bytes(&key.key).ok()?;
    (thin_index_key(&target) == *key).then_some(target)
}

fn advance_stamp(stamp: &mut Stamp, cand: Stamp) {
    if (cand.when, cand.machine, cand.basis, cand.who)
        > (stamp.when, stamp.machine, stamp.basis, stamp.who)
    {
        *stamp = cand;
    }
}

fn intersect_readers(readers: &mut Option<Readers>, more: Option<&Readers>) {
    *readers = Readers::meet_fields(readers.as_ref(), more);
}

fn owner_only(readers: &mut Option<Readers>) {
    let none = Readers::named(Vec::new());
    intersect_readers(readers, Some(&none));
}

fn apply_holders(
    snapshot: &dyn WholeView,
    key: &RowKey,
    row: Option<&Row>,
    readers: &mut Option<Readers>,
    stamp: &mut Stamp,
) {
    let kind_held = row
        .and_then(|r| snapshot.kind(&r.kind))
        .is_some_and(|k| k.readers == ReaderRule::Holders);
    let holders_row = snapshot.get(&holders_key(key));
    if kind_held || holders_row.is_some() {
        let named: Vec<Id> = holders_row
            .as_ref()
            .and_then(|r| core_memory::Body::body::<Holders>(r))
            .map(|h| {
                h.named
                    .into_iter()
                    .filter_map(|holder| match holder {
                        Holder::Person(id) => Some(id),
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default();
        let held = Readers::named(named);
        intersect_readers(readers, Some(&held));
        if let Some(hr) = &holders_row {
            intersect_readers(readers, hr.readers.as_ref());
            advance_stamp(stamp, hr.stamp);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn apply_dependency(
    snapshot: &dyn WholeView,
    dep_key: &RowKey,
    root_place: Place,
    readers: &mut Option<Readers>,
    stamp: &mut Stamp,
    visited: &mut BTreeSet<RowKey>,
    dep_queue: &mut Vec<RowKey>,
    lin_queue: &mut Vec<RowKey>,
) -> bool {
    if !visited.insert(dep_key.clone()) {
        return true;
    }
    let dep_row = snapshot.get(dep_key);
    apply_holders(snapshot, dep_key, dep_row.as_ref(), readers, stamp);
    match dep_row {
        None => {
            // A named source missing from this snapshot fails closed (never open `readers: None`).
            owner_only(readers);
        }
        Some(sr) => {
            advance_stamp(stamp, sr.stamp);
            intersect_readers(readers, sr.readers.as_ref());
            if sr.place != root_place {
                owner_only(readers);
            }
            if is_content_table(&dep_key.table) {
                match strict_content_level(snapshot, dep_key, &sr) {
                    Some(lvl) if lvl > 0 => {
                        let band = Readers::level(lvl);
                        intersect_readers(readers, Some(&band));
                    }
                    Some(_) => {}
                    None => owner_only(readers),
                }
            } else {
                match plain_band_of(snapshot, dep_key, &sr) {
                    PlainBand::Stamped(lvl) if lvl > 0 => {
                        let band = Readers::level(lvl);
                        intersect_readers(readers, Some(&band));
                    }
                    PlainBand::Stamped(_) | PlainBand::Unstamped => {}
                    PlainBand::Unproved => return false,
                }
            }
            if snapshot
                .kind(&sr.kind)
                .is_some_and(|k| k.readers == ReaderRule::SubjectAndOwner)
            {
                match core_rows::store::subject_of_key(&dep_key.key) {
                    Some(sub) => {
                        let subject_only = Readers::named([sub]);
                        intersect_readers(readers, Some(&subject_only));
                    }
                    None => owner_only(readers),
                }
            }
            if KEPT_TABLES.contains(&dep_key.table) {
                let conv = conversation_of(dep_key)
                    .and_then(|c| snapshot.get(&c))
                    .and_then(|r| r.read_in_form::<ConversationBody>().ok());
                match conv {
                    Some(ConversationBody {
                        within: Some(Within::Room(id) | Within::Thread(id)),
                        ..
                    }) => {
                        let roster = Readers::roster(id);
                        intersect_readers(readers, Some(&roster));
                    }
                    Some(ConversationBody {
                        within: None,
                        person,
                        ..
                    }) => {
                        let home_person = Readers::named([person]);
                        intersect_readers(readers, Some(&home_person));
                    }
                    None => owner_only(readers),
                }
            }
            if let Some((subject, _)) = core_rows::memory::claim_of_key(dep_key) {
                dep_queue.push(core_memory::entity_key(subject));
            }
            if let Some(entity) = core_memory::keys::entity_of_document_key(dep_key) {
                dep_queue.push(core_memory::entity_key(entity));
            }
        }
    }
    lin_queue.push(dep_key.clone());
    true
}

/// Builds the thin index `Unit::Row` summarizing an entity row (`memory.entity`) for a shallow
/// peer that has not opened it. Returns `None` if `key` is not in `TABLE_ENTITY`, its body
/// does not read as an `EntityBody`, or its lineage is unproved/unreadable.
pub(crate) fn unit_for_entity(snapshot: &dyn WholeView, key: &RowKey, row: &Row) -> Option<Unit> {
    if key.table != TABLE_ENTITY {
        return None;
    }
    let body: EntityBody = row.read()?;
    let entry = ThinIndexEntry {
        target: key.clone(),
        kind: row.kind.clone(),
        title: body.label,
        time: row.stamp.when,
    };
    let mut readers = row.readers.clone();
    let mut stamp = row.stamp;
    if body.level > 0 {
        let band = Readers::level(body.level);
        intersect_readers(&mut readers, Some(&band));
    }
    apply_holders(snapshot, key, Some(row), &mut readers, &mut stamp);

    let mut visited: BTreeSet<RowKey> = BTreeSet::from([key.clone()]);
    let mut dep_queue: Vec<RowKey> = Vec::new();
    let mut lin_queue: Vec<RowKey> = vec![key.clone()];
    while !lin_queue.is_empty() || !dep_queue.is_empty() {
        while let Some(dep_key) = dep_queue.pop() {
            if !apply_dependency(
                snapshot,
                &dep_key,
                row.place,
                &mut readers,
                &mut stamp,
                &mut visited,
                &mut dep_queue,
                &mut lin_queue,
            ) {
                return None;
            }
        }
        while let Some(current) = lin_queue.pop() {
            let Some(lin_row) = snapshot.get(&lineage_key(&current)) else {
                continue;
            };
            advance_stamp(&mut stamp, lin_row.stamp);
            intersect_readers(&mut readers, lin_row.readers.as_ref());
            match lineage_held(snapshot, &current) {
                Held::Unreadable | Held::Ground => return None,
                Held::Lineage(lin) => {
                    match lin.sealed {
                        None => {}
                        Some(SealCause::SourceRedacted) => {
                            let sealed = Readers::level(level::SEALED);
                            intersect_readers(&mut readers, Some(&sealed));
                        }
                        Some(SealCause::SourceErased | SealCause::SourceDropped) => return None,
                    }
                    for (src_key, src_mark) in &lin.sources {
                        match src_mark {
                            SourceMark::Unknown => return None,
                            SourceMark::Seen {
                                place: src_place,
                                level: mark_level,
                                ..
                            } => {
                                let eff = (*mark_level)
                                    .max(lin.kept_levels.get(src_key).copied().unwrap_or(0));
                                if eff > 0 {
                                    let band = Readers::level(eff);
                                    intersect_readers(&mut readers, Some(&band));
                                }
                                if *src_place != row.place {
                                    owner_only(&mut readers);
                                }
                            }
                        }
                        dep_queue.push(src_key.clone());
                    }
                    for direct in &lin.written_from {
                        if !lin.sources.contains_key(direct) {
                            owner_only(&mut readers);
                            dep_queue.push(direct.clone());
                        }
                    }
                }
            }
        }
    }

    let bytes = core_rows::form::encode(&entry).ok()?;
    let thin_row = Row::new(KIND_THIN_INDEX, row.place, stamp, bytes).with_readers(readers);
    Some(Unit::Row(CarriedRow::new(
        thin_index_key(key),
        thin_row,
        MergeRule::LaterStamp,
        Vec::new(),
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::behind::{Level, PeerWants, row_unit_for_peer, units_for_peer};
    use crate::holding::{Carriage, say_opened};
    use crate::tests::{Copy, Vault, id, mid, world};
    use crate::tests_third_pass::{entity_at, write_as};
    use core_base::register::RegisterBuilder;
    use core_memory::{DeleteCause, delete, entity_key, put_entity};
    use core_rows::conversation::{
        ConversationBody, ConversationId, SessionBody, SessionId, TABLE_CONVERSATION,
        TABLE_MESSAGE, TABLE_SESSION, TABLE_TURN, TurnBody, TurnId, conversation_key, message_key,
        session_key, turn_key,
    };
    use core_rows::memory::{EntityBody, EntityId};
    use core_rows::store::{Batch, Draft, KindDecl, Shape, View};

    #[test]
    fn shallow_peer_gets_thin_index_matching_row_unit_for_peer_and_no_unopened_turns() {
        let v = Vault::of(&["a", "b", "c"]);
        let mut a = Copy::new("a", true, true);
        let (_, ann_key) = entity_at(&mut a, 10, "Ann Contact", world("w1"));

        // Private/held entity (ReaderRule::Holders)
        let private_kind = Name::new("notes.note.private");
        let priv_decl = KindDecl::new(
            private_kind.clone(),
            TABLE_ENTITY,
            Shape::Entity { document: None },
        )
        .read_by(ReaderRule::Holders);
        let mut rb = RegisterBuilder::new("kind");
        for d in a.kinds.iter() {
            rb.declare(&d.owner, d.name.clone(), d.what.clone())
                .unwrap();
        }
        rb.declare(
            &Name::new("notes"),
            priv_decl.name.clone(),
            priv_decl.clone(),
        )
        .unwrap();
        a.kinds = rb.close();
        a.handle.set_kinds(&a.kinds).unwrap();
        let priv_id = EntityId::of(&[b"private-note"]);
        let priv_key = entity_key(priv_id);
        let batch = put_entity(
            &a.view(),
            &priv_decl,
            &a.cx(12),
            priv_id,
            world("w1"),
            &EntityBody::new(private_kind.clone(), "Secret Diary"),
            &[],
        )
        .expect("private entity put");
        a.write(12, batch);

        // Two rooms (conversations) with turns: B opens room 1, never opens room 2.
        let c1 = ConversationId::of(&[b"room-1"]);
        let c2 = ConversationId::of(&[b"room-2"]);
        for (at, c, txt) in [(14, c1, "room 1 turn"), (15, c2, "room 2 turn")] {
            let s = SessionId::of(&[txt.as_bytes()]);
            let t = TurnId::of(&[txt.as_bytes()]);
            let m = core_rows::conversation::MessageId::of(&[txt.as_bytes()]);
            let conv = ConversationBody {
                person: id("ann"),
                at: Moment(at),
                level: 0,
                within: None,
                kept: vec![],
            };
            let sess = SessionBody {
                conversation: c,
                at: Moment(at),
                anchor: None,
                seated: None,
                level: 0,
                kept: vec![],
            };
            let turn = TurnBody {
                conversation: c,
                session: s,
                author: id("ann"),
                at: Moment(at),
                follows: None,
                thread: None,
                text: txt.into(),
                level: 0,
                kept: vec![],
            };
            let msg = core_rows::conversation::MessageBody {
                conversation: c,
                turn: t,
                order: 0,
                text: txt.into(),
                level: 0,
                kept: vec![],
            };
            let batch = Batch::new()
                .put(
                    Draft::in_form(conversation_key(c), TABLE_CONVERSATION, world("w1"), &conv)
                        .unwrap(),
                )
                .put(Draft::in_form(session_key(c, s), TABLE_SESSION, world("w1"), &sess).unwrap())
                .put(Draft::in_form(turn_key(c, t), TABLE_TURN, world("w1"), &turn).unwrap())
                .put(
                    Draft::in_form(message_key(c, t, m), TABLE_MESSAGE, world("w1"), &msg).unwrap(),
                );
            a.write(at, batch);
        }
        // B opens room 1 only. C opens nothing.
        let batch = say_opened(
            &a.view(),
            mid("b"),
            &Carriage::whole_vault(),
            &[conversation_key(c1)],
            Moment(20),
        )
        .unwrap();
        write_as(&mut a, mid("b"), 20, batch);

        let view = a.view();
        let b_shallow = PeerWants {
            level: Level::Shallow,
            ..v.full(mid("b"))
        };
        let c_shallow = PeerWants {
            level: Level::Shallow,
            ..v.full(mid("c"))
        };
        let b_full = v.full(mid("b"));

        // For B (shallow): gets thin index for unopened entities, turns for room 1 ONLY, NO turns for room 2.
        let list_b = units_for_peer(&view, &v.machines, &b_shallow, None);
        let ann_idx = thin_index_key(&ann_key);
        let priv_idx = thin_index_key(&priv_key);
        assert!(
            list_b
                .iter()
                .any(|u| matches!(u, Unit::Row(c) if c.key == ann_idx))
        );
        assert!(
            list_b
                .iter()
                .all(|u| !matches!(u, Unit::Row(c) if c.key == ann_key))
        );

        // Private entity's thin index carries Readers::named (preserving holders lock).
        let priv_unit = list_b
            .iter()
            .find_map(|u| match u {
                Unit::Row(c) if c.key == priv_idx => Some(c),
                _ => None,
            })
            .expect("private entity has thin index row");
        assert!(
            priv_unit.row.readers.is_some(),
            "held entity thin index must carry readers"
        );
        let entry: ThinIndexEntry = priv_unit.row.read_in_form().expect("entry decodes");
        assert_eq!(entry.title, "Secret Diary");
        assert_eq!(entry.kind, private_kind);
        assert_eq!(entry.target, priv_key);

        // Room 1 turns sent to B; room 2 turns NOT sent to B; neither room's turns sent to C.
        let has_turn_for = |list: &[Unit], conv: ConversationId| {
            list.iter().any(|u| {
                matches!(
                    u,
                    Unit::Row(c) if c.key.table == TABLE_TURN && c.key.key.starts_with(&conv.0.to_stored())
                )
            })
        };
        assert!(has_turn_for(&list_b, c1), "opened room 1 turns go to B");
        assert!(
            !has_turn_for(&list_b, c2),
            "unopened room 2 turns do NOT go to B"
        );
        let list_c = units_for_peer(&view, &v.machines, &c_shallow, None);
        assert!(
            !has_turn_for(&list_c, c1) && !has_turn_for(&list_c, c2),
            "C opened nothing, gets no turns"
        );

        // Full copy gets content rows directly and NO thin index rows.
        let list_full = units_for_peer(&view, &v.machines, &b_full, None);
        assert!(
            list_full
                .iter()
                .any(|u| matches!(u, Unit::Row(c) if c.key == ann_key))
        );
        assert!(
            list_full
                .iter()
                .all(|u| !matches!(u, Unit::Row(c) if c.key.table == TABLE_THIN_INDEX))
        );

        // row_unit_for_peer matches units_for_peer for every content key AND thin index key!
        let mut check_keys: Vec<RowKey> = view.raw_rows().map(|(k, _)| k.clone()).collect();
        check_keys.push(ann_idx.clone());
        check_keys.push(priv_idx.clone());
        for peer in [&b_shallow, &c_shallow, &b_full] {
            let list = units_for_peer(&view, &v.machines, peer, None);
            for k in &check_keys {
                let of_list = list
                    .iter()
                    .find(|u| matches!(u, Unit::Row(c) if c.key == *k))
                    .cloned();
                assert_eq!(
                    row_unit_for_peer(&view, &v.machines, peer, None, k),
                    of_list,
                    "key {k:?}"
                );
            }
        }

        // Receiving a delete mark removes the thin index entry and keeps stale thin index out.
        let mut b_copy = Copy::new("b", true, true);
        b_copy.take_all(&v, mid("a"), &list_b);
        assert!(
            b_copy.view().get(&ann_idx).is_some(),
            "B stored thin index row"
        );
        assert!(
            b_copy.view().get(&ann_key).is_none(),
            "B did NOT store full entity row"
        );

        let del = delete(&a.view(), &a.cx(30), &ann_key, DeleteCause::Asked).unwrap();
        a.write(30, del);
        let after_del = units_for_peer(&a.view(), &v.machines, &b_shallow, None);
        assert!(
            after_del
                .iter()
                .all(|u| !matches!(u, Unit::Row(c) if c.key == ann_idx)),
            "deleted entity emits no thin index"
        );
        b_copy.take_all(&v, mid("a"), &after_del);
        assert!(
            b_copy.view().get(&ann_idx).is_none(),
            "delete mark removed B's thin index row"
        );
    }

    #[test]
    fn take_row_drops_stale_thin_index_and_ignores_thin_index_when_entity_held() {
        use crate::behind::holding_digest;
        let v = Vault::of(&["a", "b"]);
        let mut a = Copy::new("a", true, true);
        let (_, ann_key) = entity_at(&mut a, 10, "Ann Contact", world("w1"));
        let ann_idx = thin_index_key(&ann_key);
        let b_shallow = PeerWants {
            level: Level::Shallow,
            ..v.full(mid("b"))
        };

        // 1. Shallow B first syncs unopened entity -> holds thin index row only.
        let initial = units_for_peer(&a.view(), &v.machines, &b_shallow, None);
        let mut b = Copy::new("b", true, true);
        b.take_all(&v, mid("a"), &initial);
        assert!(
            b.view().get(&ann_idx).is_some(),
            "unopened entity stores thin index"
        );
        assert!(
            b.view().get(&ann_key).is_none(),
            "unopened entity does not store body"
        );
        assert_eq!(
            holding_digest(&units_for_peer(&a.view(), &v.machines, &b_shallow, None)),
            holding_digest(&units_for_peer(&b.view(), &v.machines, &b_shallow, None)),
            "holding digests match before opening"
        );

        // 2. B opens the entity -> receiving full TABLE_ENTITY drops stale thin_index in same batch.
        let open_batch = say_opened(
            &a.view(),
            mid("b"),
            &Carriage::whole_vault(),
            std::slice::from_ref(&ann_key),
            Moment(20),
        )
        .unwrap();
        write_as(&mut a, mid("b"), 20, open_batch.clone());
        write_as(&mut b, mid("b"), 20, open_batch);
        let opened_units = units_for_peer(&a.view(), &v.machines, &b_shallow, None);
        b.take_all(&v, mid("a"), &opened_units);
        assert!(b.view().get(&ann_key).is_some(), "opened entity landed");
        assert!(
            b.view().get(&ann_idx).is_none(),
            "receiving TABLE_ENTITY must drop stale thin_index row"
        );
        assert_eq!(
            holding_digest(&units_for_peer(&a.view(), &v.machines, &b_shallow, None)),
            holding_digest(&units_for_peer(&b.view(), &v.machines, &b_shallow, None)),
            "holding digests still match after opening and dropping thin index"
        );

        // 3. A late TABLE_THIN_INDEX unit arriving while entity is held must not re-store stale index.
        let stale_thin: Vec<Unit> = initial
            .into_iter()
            .filter(|u| matches!(u, Unit::Row(c) if c.key == ann_idx))
            .collect();
        assert_eq!(stale_thin.len(), 1);
        b.take_all(&v, mid("a"), &stale_thin);
        assert!(
            b.view().get(&ann_idx).is_none(),
            "late thin_index must not land beside a locally held entity"
        );
    }

    #[test]
    fn unit_for_entity_inherits_lineage_source_holders_level_readers_and_fails_closed() {
        use crate::behind::units_for_rows;
        use core_memory::{holders_without, lineage_key};
        use core_rows::memory::{KIND_LINEAGE, TABLE_HOLDERS};
        use std::collections::BTreeSet;

        let v = Vault::of(&["a", "b"]);
        let mut a = Copy::new("a", true, true);
        let private_kind = Name::new("notes.note.private");
        let open_kind = Name::new("notes.note.open");
        let priv_decl = KindDecl::new(
            private_kind.clone(),
            TABLE_ENTITY,
            Shape::Entity { document: None },
        )
        .read_by(ReaderRule::Holders);
        let open_decl = KindDecl::new(
            open_kind.clone(),
            TABLE_ENTITY,
            Shape::Entity { document: None },
        );
        let mut rb = RegisterBuilder::new("kind");
        for d in a.kinds.iter() {
            rb.declare(&d.owner, d.name.clone(), d.what.clone())
                .unwrap();
        }
        rb.declare(
            &Name::new("notes"),
            priv_decl.name.clone(),
            priv_decl.clone(),
        )
        .unwrap();
        rb.declare(
            &Name::new("notes"),
            open_decl.name.clone(),
            open_decl.clone(),
        )
        .unwrap();
        a.kinds = rb.close();
        a.handle.set_kinds(&a.kinds).unwrap();

        // Held source entity written by "ann" (a.cx uses mid("a").0).
        let src_id = EntityId::of(&[b"held-src"]);
        let src_key = entity_key(src_id);
        let batch = put_entity(
            &a.view(),
            &priv_decl,
            &a.cx(10),
            src_id,
            world("w1"),
            &EntityBody::new(private_kind, "Held Source"),
            &[],
        )
        .unwrap();
        a.write(10, batch);

        // Open-kind entity derived from held source (`row.readers` is None; restriction is via lineage -> source holders).
        let derived_id = EntityId::of(&[b"derived-open"]);
        let derived_key = entity_key(derived_id);
        let batch = put_entity(
            &a.view(),
            &open_decl,
            &a.cx(20),
            derived_id,
            world("w1"),
            &EntityBody::new(open_kind.clone(), "Derived Open"),
            std::slice::from_ref(&src_key),
        )
        .unwrap();
        a.write(20, batch);

        // Second-hop transitive open-kind entity derived from `derived_key`.
        let hop2_id = EntityId::of(&[b"derived-hop2"]);
        let hop2_key = entity_key(hop2_id);
        let batch = put_entity(
            &a.view(),
            &open_decl,
            &a.cx(25),
            hop2_id,
            world("w1"),
            &EntityBody::new(open_kind.clone(), "Second Hop"),
            std::slice::from_ref(&derived_key),
        )
        .unwrap();
        a.write(25, batch);

        let b_shallow = PeerWants {
            level: Level::Shallow,
            ..v.full(mid("b"))
        };
        let derived_idx = thin_index_key(&derived_key);
        let hop2_idx = thin_index_key(&hop2_key);

        let find_row = |units: &[Unit], key: &RowKey| -> Row {
            units
                .iter()
                .find_map(|u| match u {
                    Unit::Row(c) if &c.key == key => Some(c.row.clone()),
                    _ => None,
                })
                .expect("expected thin index unit")
        };

        let units_t25 = units_for_peer(&a.view(), &v.machines, &b_shallow, None);
        let derived_thin = find_row(&units_t25, &derived_idx);
        let hop2_thin = find_row(&units_t25, &hop2_idx);
        assert_eq!(
            derived_thin.readers,
            Some(Readers::named([mid("a").0])),
            "derived open entity thin index must inherit source holders restriction"
        );
        assert_eq!(
            hop2_thin.readers,
            Some(Readers::named([mid("a").0])),
            "transitive derived open entity thin index must inherit source holders restriction"
        );

        // Sync initial thin index to shallow B, then remove "ann" from source holders at t = 40.
        let mut b = Copy::new("b", true, true);
        b.take_all(&v, mid("a"), &units_t25);
        assert_eq!(
            b.view().get(&derived_idx).unwrap().readers,
            Some(Readers::named([mid("a").0]))
        );

        let rm_batch = holders_without(&a.view(), mid("a").0);
        a.write(40, rm_batch);

        // Incremental sync when source's holders row changed must re-emit updated thin index with advanced stamp!
        let changed = BTreeSet::from([RowKey::new(TABLE_HOLDERS, holders_key(&src_key).key)]);
        let (inc_units, _) = units_for_rows(&a.view(), &v.machines, &b_shallow, None, &changed);
        let updated_derived = find_row(&inc_units, &derived_idx);
        assert_eq!(
            updated_derived.readers,
            Some(Readers::named(Vec::new())),
            "removed holder narrows derived thin index to owner-only"
        );
        assert_eq!(
            updated_derived.stamp.when,
            Moment(40),
            "thin index stamp advances to narrowed holders stamp"
        );
        b.take_all(&v, mid("a"), &inc_units);
        assert_eq!(
            b.view().get(&derived_idx).unwrap().readers,
            Some(Readers::named(Vec::new())),
            "narrowed thin index overwrites older thin index on shallow peer under LaterStamp"
        );

        // High-level open source narrows derived entity's thin index by sensitivity level.
        let sens_id = EntityId::of(&[b"sens-src"]);
        let sens_key = entity_key(sens_id);
        let mut sens_body = EntityBody::new(open_kind.clone(), "Sensitive Source");
        sens_body.level = level::SENSITIVE;
        let batch = put_entity(
            &a.view(),
            &open_decl,
            &a.cx(50),
            sens_id,
            world("w1"),
            &sens_body,
            &[],
        )
        .unwrap();
        a.write(50, batch);
        let from_sens_id = EntityId::of(&[b"from-sens"]);
        let from_sens_key = entity_key(from_sens_id);
        let batch = put_entity(
            &a.view(),
            &open_decl,
            &a.cx(55),
            from_sens_id,
            world("w1"),
            &EntityBody::new(open_kind.clone(), "From Sensitive"),
            std::slice::from_ref(&sens_key),
        )
        .unwrap();
        a.write(55, batch);
        let from_sens_row = a.view().get(&from_sens_key).unwrap();
        let Unit::Row(from_sens_unit) =
            unit_for_entity(&a.view(), &from_sens_key, &from_sens_row).expect("thin index emitted")
        else {
            panic!("expected Row unit");
        };
        assert_eq!(
            from_sens_unit.row.readers,
            Some(Readers::level(level::SENSITIVE)),
            "derived entity inherits source sensitivity level"
        );

        // Unreadable lineage row fails closed (returns None, never open readers: None).
        let bad_id = EntityId::of(&[b"bad-lineage"]);
        let bad_key = entity_key(bad_id);
        let batch = put_entity(
            &a.view(),
            &open_decl,
            &a.cx(60),
            bad_id,
            world("w1"),
            &EntityBody::new(open_kind, "Corrupt Lineage"),
            &[],
        )
        .unwrap();
        a.write(60, batch);
        a.write(
            61,
            Batch::new().put(Draft::new(
                lineage_key(&bad_key),
                KIND_LINEAGE,
                world("w1"),
                vec![0xff, 0xfe, 0xfd],
            )),
        );
        let bad_row = a.view().get(&bad_key).unwrap();
        assert!(
            unit_for_entity(&a.view(), &bad_key, &bad_row).is_none(),
            "unreadable lineage must fail closed"
        );
    }
}
