use super::*;
use crate::copies::archive::{ARCHIVE_VERSION, ARCHIVE_VERSION_NAMES_READERS, FILE_MANIFEST};
use crate::unit::RowBefore;
use core_rows::readers::Readers;

pub(super) fn three_terms() -> Readers {
    Readers::named([id("ann")])
        .meet(&Readers::roster(id("thread")))
        .meet(&Readers::level(core_rows::scope::level::SENSITIVE))
}

#[test]
fn servedfloor_an_archive_brings_a_row_back_with_its_readers_under_version_2() {
    let mut s = source();
    let plain = take(&s, Fullness::ProvedFull, &[]);
    let manifest = |a: &VaultArchive| serde_json::from_slice::<serde_json::Value>(&a.files()[FILE_MANIFEST]).unwrap()["version"].as_u64();
    assert_eq!(manifest(&plain), Some(u64::from(ARCHIVE_VERSION)), "an archive whose rows name no readers is written as before");
    put(&mut s.wh, row(NOTE, "held", &"held words").with_readers(Some(three_terms())));
    let archive = take(&s, Fullness::ProvedFull, &[]);
    assert_eq!(manifest(&archive), Some(u64::from(ARCHIVE_VERSION_NAMES_READERS)), "a build from before refuses it by its version");
    let (target, mut twh) = new_store("target");
    let kinds = kinds_here();
    let keys = owner_keys(&s);
    let cx = BringIn { kinds: &kinds, owner_keys: &keys, now: Moment(10_000), by: id("owner") };
    let brought = bring_in(&target.snapshot(), &archive, &cx).expect("the owner's own archive comes in");
    apply(&mut twh, brought.batch());
    let back = target.snapshot().get(&RowKey::new(NOTE, b"held".to_vec())).expect("the held row came back");
    assert_eq!(back.readers, Some(three_terms()));
    assert_eq!(target.snapshot().get(&RowKey::new(NOTE, b"a".to_vec())).expect("an open row").readers, None);
}

#[test]
fn legal_copy_keeps_open_rows_legacy_and_refuses_a_false_reader_tag() {
    use crate::unit::RowForm;
    use core_secret::SealPurpose;

    let note = row(NOTE, "held", &"under the order");
    let order = LegalOrder {
        order: id("order"),
        rows: [note.key.clone()].into(),
        places: vec![],
    };
    let opened = |readers| {
        let (store, mut wh) = new_store("source");
        put(&mut wh, note.clone().with_readers(readers));
        let owner = FileKey::generate();
        let seal = SealForTheOwner(&owner);
        let (copy, _) = make_sealed_copy(&store.snapshot(), &order, &seal, Moment(2)).unwrap();
        owner
            .open_for(SealPurpose::Image, &copy.binding(), copy.sealed())
            .unwrap()
    };

    type Legacy = (Id, Vec<(RowKey, RowBefore)>);
    let plain = opened(None);
    let (id_before, mut rows) = postcard::from_bytes::<Legacy>(&plain).unwrap();
    assert_eq!(id_before, order.order);
    assert_eq!(rows.len(), 1);
    let (key, before) = rows.pop().unwrap();
    let open = (order.order, vec![note.clone().stamped(&stamp())]);
    assert_eq!((key, before.into_row()), open.1[0]);
    assert_eq!(postcard::to_allocvec(&open).unwrap(), plain);
    assert_eq!(read_legal_copy(&plain).unwrap(), open);

    let readers = Readers::named([id("member-a")]).meet(&Readers::roster(id("a-thread")));
    let held = opened(Some(readers.clone()));
    assert_eq!(held[0], LEGAL_COPY_FORMAT_NAMES_READERS);
    assert!(postcard::from_bytes::<Legacy>(&held).is_err());
    let expected = note.with_readers(Some(readers)).stamped(&stamp());
    assert_eq!(
        read_legal_copy(&held).unwrap(),
        (order.order, vec![expected])
    );

    let mut forged = vec![LEGAL_COPY_FORMAT_NAMES_READERS];
    forged.extend_from_slice(&plain);
    assert_eq!(
        read_legal_copy(&forged).unwrap_err().word,
        words::LEGAL_COPY_UNREADABLE
    );
}
