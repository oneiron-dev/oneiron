//! The holders of a held row (`ReaderRule::Holders`; the row only named holders read, NOTE-N9 and its family): the
//! side row that names them, written by Memory's move at the row's birth (it names its writer), read beside the row
//! by the one judge of a read ([`crate::read`]), taken out with the row, and left by an erased person. A held row is
//! read by its holders and by the vault's Owner, whose access is logged (`core_rows::memory::TABLE_OWNER_ACCESS`,
//! the owner's ruling PERSONBAND-OWNER-READ): the log's keys and steps are here too.

use crate::lineage::{Held, band_and_sources, shown};
use crate::stored::Body;
use crate::shapes::{key_bytes, key_from_bytes};
use core_base::fingerprint::Id;
use core_base::register::Name;
use core_rows::memory::{Holder, Holders, KIND_HOLDERS, KIND_OWNER_ACCESS, OwnerAccess, OwnerAct, TABLE_HOLDERS, TABLE_OWNER_ACCESS};
use core_rows::scope::{Place, level};
use core_rows::store::{Batch, Expected, KindDecl, ReaderRule, Row, RowKey, View, Want};
use core_scope::ScopeValue;
use core_scope::reader::Asked;
use std::collections::BTreeSet;

/// The key of a row's holders row: the row's own key under [`TABLE_HOLDERS`], as its lineage row is keyed.
pub fn holders_key(row: &RowKey) -> RowKey {
    RowKey::new(TABLE_HOLDERS, key_bytes(row))
}

/// The row a holders row is about, from its key: the inverse of [`holders_key`] (fails closed).
pub fn row_of_holders_key(key: &RowKey) -> Option<RowKey> {
    let row = (key.table == TABLE_HOLDERS).then(|| key_from_bytes(&key.key)).flatten()?;
    (holders_key(&row) == *key).then_some(row)
}

/// The holders of the row at `key` as `view` holds them: `None` for a row that is not held. A holders row that does
/// not read answers a list of nobody, read by nobody (it fails closed, never open).
pub fn holders_of(view: &dyn View, key: &RowKey) -> Option<Holders> {
    let stands = view.get(&holders_key(key))?;
    Some(stands.body::<Holders>().unwrap_or(Holders { named: Vec::new() }))
}

/// The holders row of a row BORN now (`key`, written at `place` by `writer`) of a kind that declares
/// `ReaderRule::Holders`: a list that names its writer, in the row's own batch, expected absent. A kind with any other rule adds
/// nothing. A rewrite of a row that stands never writes it: only a give changes a list (a later run).
pub(crate) fn with_holders_at_birth(batch: Batch, kind: &KindDecl, writer: Id, key: &RowKey, place: Place) -> Batch {
    let ReaderRule::Holders = kind.readers else { return batch };
    let at = holders_key(key);
    batch.expect(at.clone(), Expected::Absent).put(crate::stored::draft(at, KIND_HOLDERS, place, &Holders::of_writer(writer)))
}

/// Every holders list on a row's way to a reader: the row's own, the subject entity's of a claim (a claim about a
/// held entity says something of it), and each source's of its lineage (a row written from a held row carries its
/// words). Empty for a row nothing held reaches; one more read per source only for a row with a lineage.
/// `known` is the row just read at `key` from this view, when the caller has it.
pub(crate) fn on_the_way(
    view: &dyn View,
    key: &RowKey,
    known: Option<&Row>,
    lineage: &Held,
) -> Vec<Holders> {
    let subject = core_rows::memory::claim_of_key(key).map(|(entity, _)| crate::entity_key(entity));
    let sources = match lineage {
        Held::Lineage(lineage) => Some(lineage.sources.keys().cloned()),
        Held::Ground | Held::Unreadable => None,
    }
    .into_iter()
    .flatten();
    // A row of a kind that declares `Holders` with no list stands held by no member (the Owner alone), never open.
    let held_by_its_kind = |on: &RowKey| {
        let rule = match known {
            Some(row) if on == key => view.kind_of(&row.kind),
            _ => view.get(on).and_then(|row| view.kind_of(&row.kind)),
        };
        (rule == Some(ReaderRule::Holders)).then(|| Holders { named: Vec::new() })
    };
    std::iter::once(key.clone()).chain(subject).chain(sources).filter_map(|on| holders_of(view, &on).or_else(|| held_by_its_kind(&on))).collect()
}

/// The holders rule beside the band, for ONE reader's own value (`scope`): true where every holders list on the
/// row's way ([`on_the_way`]) admits the reader by Scope's judge (`core_scope::reader::held_row_readable`) at the
/// row's place, moment and sources; true for a row no list reaches. It narrows what the band admits; it never
/// widens it.
pub(crate) fn held_admits(scope: &ScopeValue, row: &Row, level: u8, lineage: &Held, on_the_way: &[Holders]) -> bool {
    held_admits_as(scope, scope, row, level, lineage, on_the_way)
}

/// [`held_admits`] with each holders list judged against `caller`, the act's first caller, and the reader rule at
/// the row's place against `scope` (`core_scope::reader::held_row_readable_as`): a pack's own Grant on the way of a
/// person's act. With `caller` the reader itself it is [`held_admits`].
pub(crate) fn held_admits_as(scope: &ScopeValue, caller: &ScopeValue, row: &Row, level: u8, lineage: &Held, on_the_way: &[Holders]) -> bool {
    if on_the_way.is_empty() {
        return true;
    }
    let (level, sources) = band_and_sources(level, lineage);
    let asked = Asked { row: shown(row.place, row.stamp.when, level), sources, body: () };
    on_the_way.iter().all(|holders| core_scope::reader::held_row_readable_as(scope, caller, holders, &asked))
}

/// The Store files each holders list under every person it names for person erasure.
pub const HOLDERS_BY_PERSON: core_rows::store::RowIndex = core_rows::store::RowIndex {
    name: Name::new("memory.holders_by_person"),
    table: TABLE_HOLDERS,
    keys: holders_person_keys,
};

fn holders_person_keys(row: &Row) -> BTreeSet<Vec<u8>> {
    let Some(holders) = row.body::<Holders>() else {
        return BTreeSet::new();
    };
    holders
        .named
        .into_iter()
        .filter_map(|holder| match holder {
            Holder::Person(id) => Some(id.to_stored().to_vec()),
            Holder::Power(_) => None,
        })
        .collect()
}

/// The erase of a person: every holders list that names them, written again without them, in the erase's commit.
/// A row whose last person holder went is read by nobody, or by the Owner alone where its kind said so. Each list
/// written again keeps the readers of the list it replaces (the served floor).
pub fn holders_without(view: &dyn View, person: Id) -> Batch {
    let gone = Holder::Person(person);
    let mut batch = Batch::new();
    let rows = view
        .indexed(&HOLDERS_BY_PERSON, &person.to_stored())
        .unwrap_or_else(|| view.scan(&TABLE_HOLDERS, b""));
    for (key, row) in rows {
        let Some(mut holders) = row.body::<Holders>().filter(|holders| holders.named.contains(&gone)) else { continue };
        holders.named.retain(|holder| *holder != gone);
        let key = RowKey::new(TABLE_HOLDERS, key);
        batch = batch.expect(key.clone(), Expected::Version(row.version())).put(crate::stored::draft(key, KIND_HOLDERS, row.place, &holders).with_readers(row.readers.clone()));
    }
    batch
}

/// True when the row at `key` is HELD: a holders list stands for it, or it stands and its kind declares
/// `ReaderRule::Holders` (such a row with no list is held by no member: [`on_the_way`]). THE one test of "held" for
/// every answer that names a row: the view's index arm, a receipt line, the commit's rule, the Owner's access record.
pub fn is_held(view: &dyn View, key: &RowKey) -> bool {
    holders_of(view, key).is_some() || view.get(key).is_some_and(|row| view.kind_of(&row.kind) == Some(ReaderRule::Holders))
}

/// The row the row at `key` speaks of: the row it is a side row of (its lineage, mark, archive mark, holders row, an
/// access record of the Owner's), the entity it, or the row it is a side row of, is a document row of (the mark of an
/// edit speaks of its entity), else itself. So a receipt line of an access record is judged as a line of its row.
pub fn row_named_by(key: &RowKey) -> RowKey {
    let about = crate::keys::row_of_side_key(key).or_else(|| row_of_owner_access_key(key)).unwrap_or_else(|| key.clone());
    crate::keys::entity_of_document_key(&about).map(crate::entity_key).unwrap_or(about)
}

/// The held rows whose words the row at `key` carries ([`is_held`] each): the row it speaks of ([`row_named_by`]), the
/// subject of a claim, and each source of its lineage, as [`on_the_way`] judges a read. What an access record names
/// when the Owner is given a claim about a held row or a row written from one.
pub fn held_rows_carried_by(view: &dyn View, key: &RowKey) -> Vec<RowKey> {
    let row = row_named_by(key);
    let subject = core_rows::memory::claim_of_key(&row).map(|(entity, _)| crate::entity_key(entity));
    let sources: Vec<RowKey> = match crate::lineage::lineage_held(view, &row) {
        Held::Lineage(lineage) => lineage.sources.keys().cloned().collect(),
        Held::Ground | Held::Unreadable => Vec::new(),
    };
    std::iter::once(row).chain(subject).chain(sources).filter(|on| is_held(view, on)).collect()
}

/// Every row that has a holders list here: what an export of the whole vault gives of held rows.
pub fn rows_with_holders(view: &dyn View) -> Vec<RowKey> {
    view.scan(&TABLE_HOLDERS, b"").into_iter().filter_map(|(key, _)| row_of_holders_key(&RowKey::new(TABLE_HOLDERS, key))).collect()
}

/// True when the one judge of a read shows `own` (one reader's own value) the row at `key`, archived or not: what a
/// write on a held row asks of its caller (a holder, or the Owner through `core_scope::reader::owner_access`).
pub fn shown_ignoring_archive(view: &dyn View, own: &ScopeValue, key: &RowKey) -> bool {
    crate::read_row_ignoring_archive(view, own, key).is_some() || crate::read_row_by_one_reader(view, own, key).is_some()
}

/// True when `own` (one reader's own value) may open the row at `key`: whoever reads a held row
/// today, its holders and the Owner (never a non-holder non-Owner, and never a side row, a
/// document row, an index row, a sealed or redacted non-content row, or a deleted or erased row).
/// Already-open rows visible to `own` also return `true` so callers reach the idempotent
/// `unchanged` path without mutating them.
pub fn may_open_held(view: &dyn View, own: &ScopeValue, key: &RowKey) -> bool {
    if key.table == crate::shapes::TABLE_DOCUMENT
        || crate::shapes::is_side_table(&key.table)
        || core_rows::store::core_only_table(&key.table).is_some()
    {
        return false;
    }
    if crate::shapes::is_content_table(&key.table) {
        return shown_ignoring_archive(view, own, key);
    }
    let Some(row) = view.get(key) else {
        return false;
    };
    if !matches!(
        crate::marks::presence(view, key),
        Some(crate::life::PresenceState::Shown | crate::life::PresenceState::Archived)
    ) {
        return false;
    }
    if view.get(&crate::marks::mark_key(key)).is_some() {
        return false;
    }
    let lineage = crate::lineage::lineage_held(view, key);
    match &lineage {
        Held::Ground => {}
        Held::Lineage(l) if l.sealed.is_none() => {}
        Held::Lineage(_) | Held::Unreadable => return false,
    }
    let Some(own_band) = crate::word_band::plain_own_band(view, key, &row) else {
        return false;
    };
    if own_band >= level::SEALED {
        return false;
    }
    if !crate::lineage::admits(own, &row, own_band, &lineage) {
        return false;
    }
    if !crate::read::readers_field_admits(view, own, &row) {
        return false;
    }
    let way = on_the_way(view, key, Some(&row), &lineage);
    if !held_admits(own, &row, own_band, &lineage, &way) {
        return false;
    }
    let rosters = crate::kept_readers::Rosters::of(view, own.reader);
    if crate::kept_readers::names_kept(key, &lineage)
        && !crate::kept_readers::roster_admits(&rosters, own, key, &row, &lineage)
    {
        return false;
    }
    match view.kind_of(&row.kind) {
        Some(ReaderRule::Holders) => {
            let named = holders_of(view, key).is_some_and(|h| h.names_person(own.reader));
            let owner = core_scope::reader::owner_access(own, &row.place, row.stamp.when);
            named || owner
        }
        Some(ReaderRule::SubjectAndOwner) => {
            let subject = core_rows::store::subject_of_key(&key.key);
            let owner = core_scope::reader::owner_access(own, &row.place, row.stamp.when);
            owner || (subject == Some(own.reader) && !own.sights.is_empty())
        }
        Some(ReaderRule::ReadersOfSources) => {
            let owner = core_scope::reader::owner_access(own, &row.place, row.stamp.when);
            let has_sources = matches!(&lineage, Held::Lineage(l) if !l.sources.is_empty());
            owner || has_sources
        }
        Some(ReaderRule::AnyoneInThePlace | ReaderRule::Undeclared) => true,
        None => false,
    }
}

/// True when `key` depends on ANOTHER row outside `opening` (a claim's subject entity, or a source
/// in its lineage) that is still held or carries a `readers` field, or when `key`'s lineage is
/// unreadable, sealed, or unproved. Opening `key` alone would expose words carried from that
/// still-held or sealed source.
pub fn has_other_held_dependency_outside(
    view: &dyn View,
    key: &RowKey,
    opening: &std::collections::BTreeSet<RowKey>,
) -> bool {
    let subject =
        core_rows::memory::claim_of_key(key).map(|(entity, _)| crate::entity_key(entity));
    let sources: Vec<RowKey> = match crate::lineage::lineage_held(view, key) {
        Held::Lineage(lineage) => {
            if lineage.sealed.is_some()
                || lineage
                    .sources
                    .values()
                    .any(|m| matches!(m, crate::lineage::SourceMark::Unknown))
            {
                return true;
            }
            lineage
                .sources
                .keys()
                .chain(&lineage.written_from)
                .cloned()
                .collect()
        }
        Held::Ground => Vec::new(),
        Held::Unreadable => return true,
    };
    subject
        .into_iter()
        .chain(sources)
        .filter(|on| on != key && !opening.contains(on))
        .any(|on| {
            let named = row_named_by(&on);
            (!opening.contains(&named) && is_held(view, &named))
                || is_held(view, &on)
                || view.get(&on).is_some_and(|row| row.readers.is_some())
        })
}

/// True when `key` (or, for an entity, any edit/op of its document) depends on ANOTHER row (a
/// claim's subject entity, or a source in its lineage) that is still held or carries a `readers`
/// field, or has an unreadable, sealed, or unproved lineage. Opening `key` alone would expose
/// words carried from that still-held row.
pub fn has_other_held_dependency(view: &dyn View, key: &RowKey) -> bool {
    let mut opening = std::collections::BTreeSet::from([key.clone()]);
    if key.table == core_rows::memory::TABLE_ENTITY
        && let Some(id) = Id::from_stored(&key.key)
    {
        for (dkey, _) in crate::moves::document_rows(view, core_rows::memory::EntityId(id)) {
            opening.insert(dkey);
        }
    }
    opening
        .iter()
        .any(|k| has_other_held_dependency_outside(view, k, &opening))
}

/// True when `row.readers` carries no term narrower than a named-holders lock (`None`, or only
/// `Term::Named` terms): opening a held row clears named-holder locks alone and never strips a
/// room or thread roster, band, or later term.
pub fn readers_only_named(row: &Row) -> bool {
    row.readers.as_ref().is_none_or(|readers| {
        readers
            .terms()
            .iter()
            .all(|term| matches!(term, core_rows::readers::Term::Named(_)))
    })
}

/// The `Source` recorded at a row's birth: on a `RecordBody` or `ClaimBody` directly, or on the
/// earliest `memory.document` row (`OpRow`, `LayoutOpRow`, or `DocumentEdit`) of an entity with a
/// document. `None` when the row carries no source.
pub fn birth_source_of(view: &dyn View, key: &RowKey) -> Option<core_rows::memory::Source> {
    use crate::shapes::{ClaimBody, DocumentEdit, RecordBody, TABLE_CLAIM, TABLE_RECORD};
    use core_rows::memory::TABLE_ENTITY;
    let row = view.get(key)?;
    if key.table == TABLE_RECORD {
        return row.body::<RecordBody>().map(|b| b.source);
    }
    if key.table == TABLE_CLAIM {
        return row.body::<ClaimBody>().map(|b| b.source);
    }
    if key.table == TABLE_ENTITY {
        let id = core_rows::memory::EntityId(Id::from_stored(&key.key)?);
        let docs = crate::moves::document_rows(view, id);
        let (first_key, first) = docs.iter().min_by_key(|(k, r)| (r.stamp.when, &k.key))?;
        if crate::text_ops::op_of_key(first_key).is_some() {
            return first.body::<crate::text_ops::OpRow>().map(|b| b.source);
        }
        if crate::layout_ops::layout_op_of_key(first_key).is_some() {
            return first.body::<crate::layout_ops::LayoutOpRow>().map(|b| b.source);
        }
        if crate::keys::document_key_parts(first_key).is_some() {
            return first.body::<DocumentEdit>().map(|b| b.source);
        }
    }
    None
}

/// True when the row at `key`, or the held row it is a side row or a document row of ([`row_named_by`]), is HELD
/// ([`is_held`]) and the one judge of a read withholds that row from `own` (one reader's own value): what a receipt
/// line, a list of keys or any other answer that names a row must leave out (the key of a held row tells that it
/// exists). False for a key that hangs on no held row, and for a held row no longer there (the receipt of the
/// commit that took it out judges that one, by the holders row its own lines name).
pub fn held_from(view: &dyn View, own: &ScopeValue, key: &RowKey) -> bool {
    let row = row_named_by(key);
    is_held(view, &row) && !shown_ignoring_archive(view, own, &row)
}

/// The key of one record of the Owner's access log (`core_rows::memory::TABLE_OWNER_ACCESS`): the row's key as its
/// holders row is keyed (prefix-free), then the act's call, then the act's tag, so one row's records are one prefix.
pub fn owner_access_key(row: &RowKey, call: Id, act: OwnerAct) -> RowKey {
    RowKey::new(TABLE_OWNER_ACCESS, [key_bytes(row).as_slice(), &call.to_stored(), &[act as u8]].concat())
}

/// The row an access record's key names (the inverse of [`owner_access_key`]'s first part; fails closed).
pub fn row_of_owner_access_key(key: &RowKey) -> Option<RowKey> {
    let (row, rest) = (key.table == TABLE_OWNER_ACCESS).then(|| postcard::take_from_bytes::<RowKey>(&key.key).ok()).flatten()?;
    (key_bytes(&row).len() + rest.len() == key.key.len()).then_some(row)
}

/// The step of one access record in the act's own batch, at the held row's place: expected absent, so a record is
/// never written over and a commit that cannot write it lands nothing (the act's answer goes with it).
pub fn owner_access_step(record: &OwnerAccess, place: Place) -> Batch {
    let at = owner_access_key(&record.row, record.call, record.act);
    Batch::new()
        .expect(at.clone(), Expected::Absent)
        .put(crate::stored::draft(at, KIND_OWNER_ACCESS, place, record))
}

/// The access records of the row `row` (or of every row, `None`) as `view` holds them, in key order. A body's view
/// gives none ([`TABLE_OWNER_ACCESS`] is no table it is shown); the core's log verb judges who is handed which.
pub fn owner_access_of(view: &dyn View, row: Option<&RowKey>) -> Vec<OwnerAccess> {
    let prefix = row.map(key_bytes).unwrap_or_default();
    let records = view.scan(&TABLE_OWNER_ACCESS, &prefix).into_iter().filter_map(|(_, stored)| stored.body::<OwnerAccess>());
    records.filter(|record| row.is_none_or(|row| record.row == *row)).collect()
}

/// The access records of `row` as deletes: they go with their row when it is taken out ([`crate::moves::take_out`]).
pub(crate) fn owner_access_taken_out(view: &dyn View, row: &RowKey) -> Batch {
    view.scan(&TABLE_OWNER_ACCESS, &key_bytes(row)).into_iter().fold(Batch::new(), |batch, (key, _)| batch.delete(RowKey::new(TABLE_OWNER_ACCESS, key)))
}

/// What a step of an act named `verb` does to the held row it names ([`row_named_by`]), as the access record words
/// it: by the verb's last word for an erase, a delete, an archive or its restore; by the band of a put at the row
/// itself (to the sealed band: a seal; to another band: a level change); else an edit.
pub fn owner_act_of_step(view: &dyn View, verb: &Name, want: &Want) -> OwnerAct {
    let last = verb.as_str().rsplit('.').next().unwrap_or_default();
    if last.starts_with("erase") {
        return OwnerAct::Erase;
    }
    if last.starts_with("delete") {
        return OwnerAct::Delete;
    }
    if last.starts_with("archive") || last.starts_with("restore") {
        return OwnerAct::Archive;
    }
    let Want::Put(d) = want else { return OwnerAct::Delete };
    let now = view.get(&d.key).and_then(|stands| crate::shapes::level_of(view, &d.key, &stands));
    match (now, level_in_body(&d.key.table, &d.body)) {
        (Some(was), Some(level::SEALED)) if was != level::SEALED => OwnerAct::Seal,
        (Some(was), Some(new)) if was != new => OwnerAct::Level,
        _ => OwnerAct::Edit,
    }
}

/// The band a content row's body carries, read whole by its table's form.
fn level_in_body(table: &Name, body: &[u8]) -> Option<u8> {
    use crate::stored::read_whole;
    use core_rows::memory::{ClaimBody, EdgeBody, EntityBody, RecordBody, TABLE_CLAIM, TABLE_EDGE, TABLE_ENTITY, TABLE_RECORD};
    match table {
        t if *t == TABLE_ENTITY => read_whole::<EntityBody>(body).map(|b| b.level),
        t if *t == TABLE_RECORD => read_whole::<RecordBody>(body).map(|b| b.level),
        t if *t == TABLE_CLAIM => read_whole::<ClaimBody>(body).map(|b| b.level),
        t if *t == TABLE_EDGE => read_whole::<EdgeBody>(body).map(|b| b.level),
        _ => None,
    }
}
