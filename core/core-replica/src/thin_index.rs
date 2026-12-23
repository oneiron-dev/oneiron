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
use core_rows::memory::{EntityBody, Holder, Holders, TABLE_ENTITY};
use core_rows::readers::Readers;
use core_rows::scope::Moment;
use core_rows::store::{ReaderRule, Row, RowKey, WholeView};
use serde::{Deserialize, Serialize};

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

/// Builds the thin index `Unit::Row` summarizing an entity row (`memory.entity`) for a shallow
/// peer that has not opened it. Returns `None` if `key` is not in `TABLE_ENTITY` or its body
/// does not read as an `EntityBody`.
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
        readers = Readers::meet_fields(readers.as_ref(), Some(&band));
    }
    let kind_held = snapshot
        .kind(&row.kind)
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
        readers = Readers::meet_fields(readers.as_ref(), Some(&held));
        if let Some(hr) = &holders_row {
            readers = Readers::meet_fields(readers.as_ref(), hr.readers.as_ref());
            if hr.stamp.when > stamp.when {
                stamp = hr.stamp;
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
}
