use super::fixture::{Vault, card_kind, human, whole};
use core_base::register::Name;
use core_memory::*;
use core_rows::store::{Batch, Draft, KindDecl, RowKey, Shape};

pub(super) const PERSON: Name = Name::new("people.person");
pub(super) const VOICEPRINT: Name = Name::new("voice.voiceprint");
pub(super) const BADGE: Name = Name::new("badges.badge");
pub(super) fn declared() -> Vec<KindDecl> {
    let mut person = KindDecl::new(PERSON, TABLE_ENTITY, Shape::Entity { document: None });
    person.erased_with = vec![
        VOICEPRINT,
        Name::new("memory.claim"),
        Name::new("memory.lineage"),
    ];
    let mut voiceprint = KindDecl::new(VOICEPRINT, VOICEPRINT, Shape::Table);
    voiceprint.erased_with = vec![BADGE];
    let mut badge = KindDecl::new(BADGE, BADGE, Shape::Table);
    badge.erased_with = vec![VOICEPRINT];
    kinds()
        .into_iter()
        .chain([person, voiceprint, badge, card_kind()])
        .collect()
}
pub(super) struct Rows {
    pub person: RowKey,
    pub other_person: RowKey,
    pub voiceprint: RowKey,
    pub badge_by_prefix: RowKey,
    pub voiceprint_under_the_badge: RowKey,
    pub other_voiceprint: RowKey,
}

pub(super) fn vault() -> (Vault, Rows) {
    let mut v = Vault::new();
    let cx = human(10);
    let person_kind = declared().into_iter().find(|k| k.name == PERSON).unwrap();
    let mut persons = Vec::new();
    for origin in ["act-1/ann", "act-1/bo"] {
        let eid = entity_id(&PERSON, origin.as_bytes());
        let b = put_entity(
            &v.view(),
            &person_kind,
            &cx,
            eid,
            whole(),
            &EntityBody::new(PERSON, "a person"),
            &[],
        )
        .expect("a person");
        v.apply(&cx, b);
        persons.push(entity_key(eid));
    }
    let under = |table: Name, of: &RowKey, more: &[u8]| {
        RowKey::new(table, [of.key.as_slice(), more].concat())
    };
    let plain = |key: &RowKey, kind: Name| {
        Draft::of(
            key.clone(),
            kind,
            whole(),
            &"bytes of the pack's own".to_string(),
        )
    };
    let voiceprint = under(VOICEPRINT, &persons[0], b"/print");
    let badge_by_prefix = under(BADGE, &voiceprint, b"");
    let voiceprint_under_the_badge = under(VOICEPRINT, &badge_by_prefix, b"/again");
    let other_voiceprint = under(VOICEPRINT, &persons[1], b"/print");
    let (shared, own) = (
        v.handle.stage_blob(b"a recording both rows use").unwrap(),
        v.handle.stage_blob(b"a badge's picture").unwrap(),
    );
    let batch = Batch::new()
        .put(plain(&voiceprint, VOICEPRINT))
        .put(plain(&badge_by_prefix, BADGE))
        .put(plain(&voiceprint_under_the_badge, VOICEPRINT))
        .put(plain(&other_voiceprint, VOICEPRINT))
        .use_blob(voiceprint.clone(), shared)
        .use_blob(badge_by_prefix.clone(), shared)
        .use_blob(badge_by_prefix.clone(), own);
    v.apply(&cx, batch);

    let [person, other_person] = persons.try_into().unwrap();
    (
        v,
        Rows {
            person,
            other_person,
            voiceprint,
            badge_by_prefix,
            voiceprint_under_the_badge,
            other_voiceprint,
        },
    )
}
