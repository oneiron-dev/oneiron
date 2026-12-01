//! What an erase and a delete take with a row by the kinds in force (`core_memory::erased_with`,
//! need G85): rows of the kinds a kind declares as erased with it, by key prefix and by lineage,
//! also of a kind of another pack; the closure ends over a cycle of kinds and is the same in every
//! order of declaration.

use super::body_moves::{Vault, card_kind, human, id, whole};
use core_base::register::{Name, Register, RegisterBuilder};
use core_memory::*;
use core_rows::memory::TABLE_RECORD;
use core_rows::store::{Batch, BlobHash, Draft, KindDecl, RowKey, Shape, View};
use std::collections::{BTreeMap, BTreeSet};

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
    let new = NewRecord { place: whole(), text: "ten seconds of speech".into(), fields: BTreeMap::new(), source: Source::UserStated, level: 0, written_from: vec![], origin: b"act-2/1".to_vec() };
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

#[test]
fn what_goes_with_a_row_ends_over_a_cycle_of_kinds_and_is_the_same_in_every_order() {
    let (v, r, shared, own) = vault();
    let view = v.view();
    let bytes_of = |key: &RowKey| view.blobs_of_row(key);
    let asked = erased_with(&view, &register(declared()), &bytes_of, &r.person, Walk::Erase(DERIVED_ON_ERASE));
    let reached: BTreeSet<RowKey> = asked.statement.keys().into_iter().collect();
    let expected = [&r.person, &r.voiceprint, &r.badge_by_prefix, &r.voiceprint_under_the_badge].into_iter().cloned().collect::<BTreeSet<_>>();
    assert_eq!(reached, expected, "the person, the rows under its key, the other pack's badge under the voiceprint's key; the walk ends");
    assert_eq!((asked.statement.reach.len(), &asked.statement.reach[0].key), (4, &r.person), "each row once, the asked row first");
    let badge = asked.statement.reach.iter().find(|x| x.key == r.badge_by_prefix).expect("the badge");
    assert_eq!(badge.why, Reach::PartOf(r.voiceprint.clone()), "the badge goes with the voiceprint, whose kind names it");
    let mut both = vec![shared, own];
    both.sort();
    assert_eq!(asked.large_bytes, both, "the staged large bytes those rows used, each once");
    assert!(!asked.statement.keys().contains(&r.other_voiceprint) && !asked.statement.keys().contains(&r.other_person), "nothing of another person");

    // Every order of the kinds in force, and of each kind's own list, gives the same answer.
    let mut backwards = declared();
    backwards.reverse();
    for k in &mut backwards {
        k.erased_with.reverse();
    }
    let mut rotated = declared();
    rotated.rotate_left(7);
    for other in [backwards, rotated] {
        assert_eq!(erased_with(&view, &register(other), &bytes_of, &r.person, Walk::Erase(DERIVED_ON_ERASE)), asked);
    }

    // By lineage: a delete takes the declared badge with the sample and leaves the card, whose kind is not declared; an erase takes both.
    let kinds = register(declared());
    let deleted = erased_with(&view, &kinds, &bytes_of, &r.sample, Walk::Delete);
    assert_eq!(deleted.statement.keys(), [r.sample.clone(), r.badge_by_lineage.clone()]);
    assert_eq!(deleted.statement.reach[1].why, Reach::DerivedFrom(r.sample.clone()));
    let erased = erased_with(&view, &kinds, &bytes_of, &r.sample, Walk::Erase(DERIVED_ON_ERASE));
    assert!(erased.statement.keys().contains(&r.badge_by_lineage) && erased.statement.keys().contains(&r.card));
    // With no kinds in force the walk is Memory's own, as before the declarations were read.
    assert_eq!(erase_statement(&view, &r.person).keys(), [r.person.clone()]);
}

#[test]
fn an_erase_and_a_delete_with_the_kinds_in_force_take_the_declared_rows_and_free_their_large_bytes() {
    let (mut v, r, shared, own) = vault();
    let kinds = register(declared());
    let (statement, taken) = erase_taken_with(&v.view(), &kinds, &human(20), &r.person).expect("the erase is taken");
    assert_eq!(statement.keys().len(), 4);
    v.apply(&human(20), taken);
    let view = v.view();
    for gone in [&r.person, &r.voiceprint, &r.badge_by_prefix, &r.voiceprint_under_the_badge] {
        assert!(view.get(gone).is_none(), "{gone:?} is gone");
        assert!(matches!(mark_of(&view, gone), Some(Mark::Erased { .. })), "{gone:?} carries the erase's mark");
    }
    assert!(view.get(&r.other_voiceprint).is_some() && view.get(&r.other_person).is_some());
    assert_eq!((v.store.blob_uses(&shared), v.store.blob_uses(&own)), (0, 0), "no row uses the bytes any more: the Store frees them");

    let (_, batch) = delete_with(&v.view(), &kinds, &human(30), &r.sample, DeleteCause::Asked).expect("the delete");
    v.apply(&human(30), batch);
    let view = v.view();
    assert!(view.get(&r.sample).is_none() && view.get(&r.badge_by_lineage).is_none(), "the sample and the badge its kind declares");
    assert!(matches!(mark_of(&view, &r.sample), Some(Mark::Deleted { parts, .. }) if parts == [r.badge_by_lineage.clone()]), "the mark keeps what went with it, for a later erase");
    assert!(view.get(&r.card).is_some(), "a delete follows no other lineage");
}

/// The door on the other machine: an erase mark and a delete mark that ARRIVE take this machine's
/// own rows of the declared kinds too, so a row the sender never held does not outlive them here.
#[test]
fn a_mark_that_arrives_takes_the_rows_of_the_declared_kinds_written_on_this_machine() {
    let kinds = register(declared());
    // The sender takes the erase of the person and the delete of the sample; their marks travel.
    let (mut sender, r, _, _) = vault();
    let (_, taken) = erase_taken_with(&sender.view(), &kinds, &human(20), &r.person).expect("the erase is taken");
    sender.apply(&human(20), taken);
    let (_, batch) = delete_with(&sender.view(), &kinds, &human(21), &r.sample, DeleteCause::Asked).expect("the delete");
    sender.apply(&human(21), batch);
    let mark = |of: &RowKey| (mark_key_of(of), sender.view().get(&mark_key_of(of)).expect("the mark stands on the sender"));

    // This machine holds the same rows, written here.
    let (mut here, _, _, _) = vault();
    let (key, row) = mark(&r.person);
    let arrived = erase_arrived_with(&here.view(), &kinds, &key, &row, MarkLanding::InBatch).expect("the erase arrives");
    here.apply(&human(30), arrived.batch);
    let (key, row) = mark(&r.sample);
    let arrived = delete_arrived_with(&here.view(), &kinds, &key, &row, MarkLanding::InBatch).expect("the delete arrives");
    here.apply(&human(31), arrived.batch);
    let view = here.view();
    for gone in [&r.person, &r.voiceprint, &r.badge_by_prefix, &r.voiceprint_under_the_badge, &r.sample, &r.badge_by_lineage] {
        assert!(view.get(gone).is_none(), "{gone:?} did not outlive the mark that arrived");
    }
    assert!(view.get(&r.other_voiceprint).is_some() && view.get(&r.card).is_some(), "what the marks do not reach stays");
}

/// The erase's later steps read the case's keys alone: an erase that took rows of plain tables by the declared
/// kinds is swept, confirmed and complete by the same steps as any other, and leaves no marker.
#[test]
fn an_erase_that_took_declared_rows_is_walked_to_its_end_by_the_steps() {
    use core_memory::words as w;
    use core_rows::memory::{WriteContext, Writer, WriterClass};
    use core_rows::scope::Moment;
    use core_rows::store::{Change, Op, Stamp};
    let (mut v, r, _, _) = vault();
    let kinds = register(declared());
    let (statement, taken) = erase_taken_with(&v.view(), &kinds, &human(20), &r.person).expect("the erase is taken");
    v.apply(&human(20), taken);

    let this = id("machine");
    let core = |at: u64| WriteContext { writer: Writer { id: this, class: WriterClass::Core }, at: Moment(at) };
    let mut facts = HolderFacts { held_by: BTreeSet::from([this]), confirmed: BTreeSet::new(), removed: BTreeSet::new() };
    // Two ticks: the sweep of this machine's old carriers, then the carry once this machine's confirmation is in.
    for at in [30u64, 40] {
        for work in [w::WORK_ERASE_SWEEP, w::WORK_ERASE_CARRY] {
            for m in v.store.markers(&work) {
                let view = v.view();
                let step = if work == w::WORK_ERASE_CARRY { carry_step(&view, &core(at), &m, &facts) } else { sweep_step(&view, &core(at), &m) }.expect("a step of the erase");
                match step.needs {
                    Needs::Nothing => {}
                    Needs::StoreImageThrough(seq) => assert!(v.handle.compact().expect("the store compacts").seq >= seq),
                    _ => continue,
                }
                let mut change = Change::from_batch(step.batch, &Stamp { who: this, when: Moment(at), basis: id("act"), machine: this });
                if step.done {
                    change.ops.push(Op::Clear { work: m.work.clone(), key: m.key.clone(), token: m.token });
                }
                v.handle.apply(change).expect("the step lands");
            }
        }
        facts.confirmed.insert(this);
    }
    let progress = erase_progress(&v.view(), &r.person).expect("the erase's progress");
    assert_eq!((progress.stage, progress.complete), (PresenceState::ErasedCompleteInVault, true));
    assert_eq!(progress.reach, statement.keys(), "the case keeps every row reached, the plain rows included");
    assert!([w::WORK_ERASE_PURGE, w::WORK_ERASE_SWEEP, w::WORK_ERASE_CARRY].iter().all(|work| v.store.markers(work).is_empty()), "no marker is left");
    assert!(progress.reach.iter().all(|key| v.view().get(key).is_none()));
}
