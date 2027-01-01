use super::fixture::{Vault, human, id, page, register, whole};
use super::erased_with::declared;
use core_base::register::Name;
use core_memory::shapes::KIND_ERASE_MARK;
use core_memory::words as w;
use core_memory::*;
use core_rows::store::{Batch, Draft, KindDecl, Marker, RowKey, Shape, View};

fn with_a_grant() -> (Vault, RowKey, core_base::register::Register<KindDecl>) {
    let mut v = Vault::new();
    let table = Name::new("grant.grant");
    let grant = RowKey::new(table.clone(), &b"a grant of the Owner's"[..]);
    v.apply(
        &human(10),
        Batch::new().put(Draft::of(
            grant.clone(),
            table.clone(),
            whole(),
            &"the bytes of a grant".to_string(),
        )),
    );
    let in_force = register(
        declared()
            .into_iter()
            .chain([KindDecl::new(table.clone(), table, Shape::Table)])
            .collect(),
    );
    (v, grant, in_force)
}

// Replica can land a mark whose reach names a key outside this case.
// Neither reading the case nor applying the purge may trust that key.
fn purge_with_extra(v: &mut Vault, note: &RowKey, extra: &[RowKey]) {
    let (_, begun) = erase_begin(&v.view(), &human(20), note).unwrap();
    v.apply(&human(20), begun);
    let mut sent = mark_of(&v.view(), note).unwrap();
    let Mark::Erased {
        detail: Some(case), ..
    } = &mut sent
    else {
        panic!("missing case")
    };
    case.reach.extend_from_slice(extra);
    let mark = Draft::of(mark_key_of(note), KIND_ERASE_MARK, whole(), &sent);
    v.apply(&human(21), Batch::new().put(mark));
    let (_, read) = erase_case(&v.view(), note).unwrap();
    let marker = Marker {
        work: w::WORK_ERASE_PURGE,
        key: erase_marker_key(note),
        token: id("token"),
    };
    let step = purge_step(&v.view(), &human(22), &marker).unwrap();
    for allowed in [&read.reach, &step.retire] {
        assert!(allowed.contains(note));
        assert!(
            extra.iter().all(|key| !allowed.contains(key)),
            "{allowed:?}"
        );
    }
    v.apply(&human(22), step.batch);
    assert!(v.view().get(note).is_none());
}

#[test]
fn an_erase_mark_that_names_another_notions_row_in_its_case_takes_that_row_out_at_no_purge() {
    let (mut v, grant, _) = with_a_grant();
    let note = entity_key(v.open_page(12, page("act-1/note", Some("the heron stands"), vec![])));
    purge_with_extra(&mut v, &note, &[grant.clone(), lineage_key(&grant)]);
    assert!(v.view().get(&grant).is_some());
    assert!(mark_of(&v.view(), &grant).is_none());
}

// Guards against Memory taking out a Grant row only its own notion may take out.
#[test]
fn a_delete_or_an_erase_asked_of_memory_for_another_notions_row_is_refused_and_the_row_stands() {
    let (v, grant, in_force) = with_a_grant();
    super::asked_key::refuses_removal(&v.view(), &in_force, &grant);
    assert!(v.view().get(&grant).is_some(), "the grant stands");
}

// Guards against a sender-named unrelated row being purged with no copy left.
#[test]
fn an_unrelated_row_named_in_an_erase_reach_stays_out_of_the_purge() {
    let mut v = Vault::new();
    let note = entity_key(v.open_page(12, page("act-1/note", Some("the heron stands"), vec![])));
    let other = entity_key(v.open_page(13, page("act-1/other", Some("an unrelated note"), vec![])));
    purge_with_extra(&mut v, &note, std::slice::from_ref(&other));
    assert!(v.view().get(&other).is_some());
    assert!(mark_of(&v.view(), &other).is_none());
}
