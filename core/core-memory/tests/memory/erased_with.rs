//! What an erase and a delete take with a row by the kinds in force (`core_memory::erased_with`,
//! need G85): rows of the kinds a kind declares as erased with it, by key prefix and by lineage,
//! also of a kind of another pack; the closure ends over a cycle of kinds and is the same in every
//! order of declaration.

use super::body_moves::{Vault, card_kind, human, whole};
use core_base::register::{Name, Register, RegisterBuilder};
use core_memory::*;
use core_rows::memory::TABLE_RECORD;
use core_rows::store::{Batch, BlobHash, Draft, KindDecl, RowKey, Shape};
use std::collections::{BTreeMap};

pub(super) const PERSON: Name = Name::new("people.person");
/// A plain table of the pack "voice", keyed by its person first.
pub(super) const VOICEPRINT: Name = Name::new("voice.voiceprint");
/// A plain table of ANOTHER pack, keyed like the row it hangs from.
pub(super) const BADGE: Name = Name::new("badges.badge");
/// A record kind of the pack "voice", in Memory's table.
const SAMPLE: Name = Name::new("voice.sample");

/// The kinds in force. `voice.voiceprint` and `badges.badge` name each other: a cycle of kinds.
pub(super) fn declared() -> Vec<KindDecl> {
    let mut person = KindDecl::new(PERSON, TABLE_ENTITY, Shape::Entity { document: None });
    person.erased_with = vec![VOICEPRINT, Name::new("memory.claim"), Name::new("memory.lineage")];
    let mut voiceprint = KindDecl::new(VOICEPRINT, VOICEPRINT, Shape::Table);
    voiceprint.erased_with = vec![BADGE];
    let mut badge = KindDecl::new(BADGE, BADGE, Shape::Table);
    badge.erased_with = vec![VOICEPRINT];
    let mut sample = KindDecl::new(SAMPLE, TABLE_RECORD, Shape::Record);
    sample.erased_with = vec![BADGE, Name::new("memory.lineage"), Name::new("memory.archive_mark")];
    kinds().into_iter().chain([person, voiceprint, badge, sample, card_kind()]).collect()
}
pub(super) fn register(kinds: Vec<KindDecl>) -> Register<KindDecl> {
    let mut b = RegisterBuilder::new("kind");
    for k in kinds {
        b.declare(&Name::new(k.name.first_segment().to_string().leak()), k.name.clone(), k).expect("a kind declared once");
    }
    b.close()
}

pub(super) struct Rows {
    pub person: RowKey,
    pub other_person: RowKey,
    pub voiceprint: RowKey,
    pub badge_by_prefix: RowKey,
    pub voiceprint_under_the_badge: RowKey,
    pub other_voiceprint: RowKey,
    pub sample: RowKey,
    pub badge_by_lineage: RowKey,
    pub card: RowKey,
}

/// A vault with two persons. The first has a voiceprint keyed by the person, a badge under the
/// voiceprint's key and a voiceprint under the badge's key (the cycle of kinds, three rows deep).
/// A sample has a badge and a card that name it as their source.
pub(super) fn vault() -> (Vault, Rows, BlobHash, BlobHash) {
    let mut v = Vault::new();
    let cx = human(10);
    let all = |_: &RowKey| true;
    let person_kind = declared().into_iter().find(|k| k.name == PERSON).unwrap();
    let mut persons = Vec::new();
    for origin in ["act-1/ann", "act-1/bo"] {
        let eid = entity_id(&PERSON, origin.as_bytes());
        let b = put_entity(&v.view(), &person_kind, &cx, eid, whole(), &EntityBody::new(PERSON, "a person"), &[]).expect("a person");
        v.apply(&cx, b);
        persons.push(entity_key(eid));
    }
    let under = |table: Name, of: &RowKey, more: &[u8]| RowKey::new(table, [of.key.as_slice(), more].concat());
    let plain = |key: &RowKey, kind: Name| Draft::of(key.clone(), kind, whole(), &"bytes of the pack's own".to_string());
    let voiceprint = under(VOICEPRINT, &persons[0], b"/print");
    let badge_by_prefix = under(BADGE, &voiceprint, b"");
    let voiceprint_under_the_badge = under(VOICEPRINT, &badge_by_prefix, b"/again");
    let other_voiceprint = under(VOICEPRINT, &persons[1], b"/print");
    let (shared, own) = (v.handle.stage_blob(b"a recording both rows use").unwrap(), v.handle.stage_blob(b"a badge's picture").unwrap());
    let batch = Batch::new()
        .put(plain(&voiceprint, VOICEPRINT))
        .put(plain(&badge_by_prefix, BADGE))
        .put(plain(&voiceprint_under_the_badge, VOICEPRINT))
        .put(plain(&other_voiceprint, VOICEPRINT))
        .use_blob(voiceprint.clone(), shared)
        .use_blob(badge_by_prefix.clone(), shared)
        .use_blob(badge_by_prefix.clone(), own);
    v.apply(&cx, batch);

    let sample_kind = declared().into_iter().find(|k| k.name == SAMPLE).unwrap();
    let new = NewRecord {
        place: whole(),
        text: "ten seconds of speech".into(),
        fields: BTreeMap::new(),
        source: Source::UserStated,
        level: 0,
        written_from: vec![],
        origin: b"act-2/1".to_vec(),
        occurred: None,
    };
    let (rid, b) = put_record(&v.view(), &sample_kind, &cx, new).expect("the sample");
    v.apply(&cx, b);
    let sample = record_key(rid);
    let badge_kind = declared().into_iter().find(|k| k.name == BADGE).unwrap();
    let badge_by_lineage = RowKey::new(BADGE, &b"badge-of-the-sample"[..]);
    let b = put_table_row(&v.view(), SideRows(&v.view()), &all, &badge_kind, &cx, plain(&badge_by_lineage, BADGE), &[sample.clone()]).expect("a badge from the sample");
    v.apply(&cx, b);
    let card = RowKey::new(card_kind().table, &b"card-of-the-sample"[..]);
    let b = put_table_row(&v.view(), SideRows(&v.view()), &all, &card_kind(), &cx, plain(&card, card_kind().name), &[sample.clone()]).expect("a card from the sample");
    v.apply(&cx, b);
    let rows = Rows { person: persons[0].clone(), other_person: persons[1].clone(), voiceprint, badge_by_prefix, voiceprint_under_the_badge, other_voiceprint, sample, badge_by_lineage, card };
    (v, rows, shared, own)
}
