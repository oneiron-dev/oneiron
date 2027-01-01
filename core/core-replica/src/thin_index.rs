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
    use crate::behind::{
        Level, PeerWants, holding_digest, row_unit_for_peer, units_for_peer, units_for_rows,
    };
    use crate::holding::{Carriage, say_opened};
    use crate::tests::{Copy, Vault, id, mid, pack_kinds, registered, unit_of, world};
    use crate::tests_third_pass::{entity_at, write_as};
    use core_memory::{DeleteCause, delete, entity_key, holders_without, put_entity};
    use core_rows::conversation::{
        ConversationId, MessageBody, MessageId, SessionBody, SessionId, TABLE_CONVERSATION,
        TABLE_MESSAGE, TABLE_SESSION, TABLE_TURN, TurnBody, TurnId, conversation_key, message_key,
        session_key, turn_key,
    };
    use core_rows::memory::{EntityId, KIND_LINEAGE};
    use core_rows::store::{Batch, Draft, KindDecl, Shape, View};

    const HELD: Name = Name::new("notes.note.private");
    const OPEN: Name = Name::new("notes.note.open");

    fn source() -> Copy {
        let note = |name| KindDecl::new(name, TABLE_ENTITY, Shape::Entity { document: None });
        let mut notes = pack_kinds();
        notes.extend([note(HELD).read_by(ReaderRule::Holders), note(OPEN)]);
        Copy::with_kinds("a", registered(true, [("notes", notes)]))
    }

    fn note(
        copy: &mut Copy,
        at: u64,
        kind: Name,
        label: &str,
        level: u8,
        from: &[RowKey],
    ) -> RowKey {
        let key = EntityId::of(&[b"note", &at.to_be_bytes()]);
        let mut body = EntityBody::new(kind.clone(), label);
        body.level = level;
        let batch = put_entity(
            &copy.view(),
            copy.kinds.get(&kind).unwrap(),
            &copy.cx(at),
            key,
            world("w1"),
            &body,
            from,
        )
        .unwrap();
        copy.write(at, batch);
        entity_key(key)
    }

    fn shallow(v: &Vault, name: &str) -> PeerWants {
        PeerWants {
            level: Level::Shallow,
            ..v.full(mid(name))
        }
    }

    fn open(copy: &Copy, key: RowKey) -> Batch {
        say_opened(
            &copy.view(),
            mid("b"),
            &Carriage::whole_vault(),
            &[key],
            Moment(20),
        )
        .unwrap()
    }

    fn index<'a>(units: &'a [Unit], key: &RowKey) -> &'a Row {
        let Unit::Row(carried) = unit_of(units, &thin_index_key(key)) else {
            unreachable!()
        };
        &carried.row
    }

    fn conversation(a: &mut Copy, at: u64, txt: &str) -> (RowKey, RowKey) {
        let origin = at.to_be_bytes();
        let c = ConversationId::of(&[&origin]);
        let s = SessionId::of(&[&origin]);
        let t = TurnId::of(&[&origin]);
        let m = MessageId::of(&[&origin]);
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
        let msg = MessageBody {
            conversation: c,
            turn: t,
            order: 0,
            text: txt.into(),
            level: 0,
            kept: vec![],
        };
        let w = world("w1");
        a.write(
            at,
            Batch::new()
                .put(Draft::in_form(conversation_key(c), TABLE_CONVERSATION, w, &conv).unwrap())
                .put(Draft::in_form(session_key(c, s), TABLE_SESSION, w, &sess).unwrap())
                .put(Draft::in_form(turn_key(c, t), TABLE_TURN, w, &turn).unwrap())
                .put(Draft::in_form(message_key(c, t, m), TABLE_MESSAGE, w, &msg).unwrap()),
        );
        (conversation_key(c), turn_key(c, t))
    }

    #[test]
    fn shallow_peer_gets_thin_index_matching_row_unit_for_peer_and_no_unopened_turns() {
        let v = Vault::of(&["a", "b", "c"]);
        let mut a = source();
        let (_, ann) = entity_at(&mut a, 10, "Ann Contact", world("w1"));
        let private = note(&mut a, 12, HELD, "Secret Diary", 0, &[]);
        let (room, first) = conversation(&mut a, 14, "room 1 turn");
        let (_, second) = conversation(&mut a, 15, "room 2 turn");
        let opened = open(&a, room);
        write_as(&mut a, mid("b"), 20, opened);

        let view = a.view();
        let summary = thin_index_key(&ann);
        let private_summary = thin_index_key(&private);
        let peer = shallow(&v, "b");
        let mut b = Copy::new("b", true, true);
        for (want, full, opened) in [
            (&peer, false, true),
            (&shallow(&v, "c"), false, false),
            (&v.full(mid("b")), true, true),
        ] {
            let units = units_for_peer(&view, &v.machines, want, None);
            let row = |key: &RowKey| {
                units
                    .iter()
                    .find(|u| matches!(u, Unit::Row(c) if &c.key == key))
            };
            for key in view
                .raw_rows()
                .map(|(k, _)| k)
                .chain([summary.clone(), private_summary.clone()])
            {
                assert_eq!(
                    row_unit_for_peer(&view, &v.machines, want, None, &key).as_ref(),
                    row(&key),
                    "{key:?}"
                );
            }
            assert_eq!(row(&ann).is_some(), full);
            assert_eq!(row(&first).is_some(), opened);
            assert_eq!(row(&second).is_some(), full);
            if full {
                assert!(
                    !units
                        .iter()
                        .any(|u| matches!(u, Unit::Row(c) if c.key.table == TABLE_THIN_INDEX))
                );
                continue;
            }
            assert!(row(&summary).is_some());
            let private_row = index(&units, &private);
            assert_eq!(private_row.readers, Some(Readers::named([mid("a").0])));
            assert_eq!(
                private_row.read_in_form::<ThinIndexEntry>().unwrap(),
                ThinIndexEntry {
                    kind: HELD,
                    title: "Secret Diary".into(),
                    target: private.clone(),
                    time: Moment(12),
                }
            );
            if opened {
                b.take_all(&v, a.me, &units);
            }
        }
        assert!(b.view().get(&summary).is_some());
        assert!(b.view().get(&ann).is_none());
        a.write(
            30,
            delete(&a.view(), &a.cx(30), &ann, DeleteCause::Asked).unwrap(),
        );
        let after = units_for_peer(&a.view(), &v.machines, &peer, None);
        assert!(
            !after
                .iter()
                .any(|u| matches!(u, Unit::Row(c) if c.key == summary))
        );
        b.take_all(&v, a.me, &after);
        assert!(b.view().get(&summary).is_none());
    }

    #[test]
    fn take_row_drops_stale_thin_index_and_ignores_thin_index_when_entity_held() {
        let v = Vault::of(&["a", "b"]);
        let mut a = Copy::new("a", true, true);
        let mut b = Copy::new("b", true, true);
        let (_, key) = entity_at(&mut a, 10, "Ann Contact", world("w1"));
        let summary = thin_index_key(&key);
        let units =
            |copy: &Copy| units_for_peer(&copy.view(), &v.machines, &shallow(&v, "b"), None);
        let initial = units(&a);
        let stale: Vec<_> = initial
            .iter()
            .filter(|u| matches!(u, Unit::Row(c) if c.key == summary))
            .collect();
        assert_eq!(stale.len(), 1);
        for opened in [false, true] {
            if opened {
                let batch = open(&a, key.clone());
                write_as(&mut a, mid("b"), 20, batch.clone());
                write_as(&mut b, mid("b"), 20, batch);
            }
            let sent = units(&a);
            b.take_all(&v, a.me, &sent);
            assert_eq!(b.view().get(&summary).is_none(), opened);
            assert_eq!(b.view().get(&key).is_some(), opened);
            assert_eq!(holding_digest(&sent), holding_digest(&units(&b)));
        }
        b.take(&v, a.me, stale[0]).unwrap();
        assert!(b.view().get(&summary).is_none());
        assert_eq!(b.view().get(&key), a.view().get(&key));
    }

    #[test]
    fn a_shallow_index_inherits_source_holders_and_sensitivity_and_refuses_bad_lineage() {
        let v = Vault::of(&["a", "b"]);
        let mut a = source();
        let mut b = Copy::new("b", true, true);
        let peer = shallow(&v, "b");
        let all = |copy: &Copy| units_for_peer(&copy.view(), &v.machines, &peer, None);
        let held = note(&mut a, 10, HELD, "Held Source", 0, &[]);
        let derived = note(
            &mut a,
            20,
            OPEN,
            "Derived Open",
            0,
            std::slice::from_ref(&held),
        );
        let hop = note(
            &mut a,
            25,
            OPEN,
            "Second Hop",
            0,
            std::slice::from_ref(&derived),
        );
        let initial = all(&a);
        b.take_all(&v, a.me, &initial);
        for key in [&derived, &hop] {
            let row = index(&initial, key);
            assert_eq!(row.readers, Some(Readers::named([mid("a").0])));
            assert_eq!(b.view().get(&thin_index_key(key)).as_ref(), Some(row));
        }
        a.write(40, holders_without(&a.view(), mid("a").0));
        let changed = BTreeSet::from([holders_key(&held)]);
        let (delta, _) = units_for_rows(&a.view(), &v.machines, &peer, None, &changed);
        let narrowed = index(&delta, &derived);
        assert_eq!(narrowed.readers, Some(Readers::named([])));
        assert_eq!(narrowed.stamp.when, Moment(40));
        b.take_all(&v, a.me, &delta);
        assert_eq!(
            b.view().get(&thin_index_key(&derived)).as_ref(),
            Some(narrowed)
        );

        let source = note(&mut a, 50, OPEN, "Sensitive Source", level::SENSITIVE, &[]);
        let restricted = note(&mut a, 55, OPEN, "From Sensitive", 0, &[source]);
        let bad = note(&mut a, 60, OPEN, "Corrupt Lineage", 0, &[]);
        let before = all(&a);
        assert_eq!(
            index(&before, &restricted).readers,
            Some(Readers::level(level::SENSITIVE))
        );
        assert_eq!(index(&before, &bad).readers, None);
        a.write(
            61,
            Batch::new().put(Draft::new(
                lineage_key(&bad),
                KIND_LINEAGE,
                world("w1"),
                vec![0xff, 0xfe, 0xfd],
            )),
        );
        let offered = all(&a);
        for key in [thin_index_key(&bad), bad] {
            assert!(row_unit_for_peer(&a.view(), &v.machines, &peer, None, &key).is_none());
            assert!(
                !offered
                    .iter()
                    .any(|u| matches!(u, Unit::Row(c) if c.key == key))
            );
        }
    }
}
