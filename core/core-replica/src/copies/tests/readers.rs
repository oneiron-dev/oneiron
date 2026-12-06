//! A row's readers through an image and an archive (the served floor, run 1): each comes back with the row unchanged,
//! and a build from before refuses an image or an archive that holds them.

use super::*;
use crate::copies::archive::{ARCHIVE_VERSION, ARCHIVE_VERSION_NAMES_READERS, FILE_MANIFEST};
use crate::copies::image::IMAGE_FORMAT_NAMES_READERS;
use crate::unit::RowBefore;
use core_rows::readers::Readers;

fn three_terms() -> Readers {
    Readers::named([id("ann")]).meet(&Readers::roster(id("thread"))).meet(&Readers::level(core_rows::scope::level::SENSITIVE))
}
fn held_note(key: &str) -> Draft {
    row(NOTE, key, &"held words".to_string()).with_readers(Some(three_terms()))
}
/// The sealed rows of an image, opened (the piece every image is sealed under is 0).
fn plain_of(image: &SavedImage, key: &FileKey) -> Vec<u8> {
    let mut image = image.clone();
    key.open(0, image.sealed_mut()).expect("the image opens")
}

#[test]
fn servedfloor_an_image_brings_a_row_back_with_its_readers_and_a_build_from_before_refuses_it() {
    let (store, mut wh) = new_store("imaged");
    put(&mut wh, row(NOTE, "open", &"open words".to_string()));
    let key = FileKey::generate();
    let before = image_of(&store, &key);
    assert_eq!(plain_of(&before, &key)[0], 33, "an image of rows that name no readers keeps the layout of a build from before");
    put(&mut wh, held_note("held"));
    let image = image_of(&store, &key);
    let plain = plain_of(&image, &key);
    assert_eq!(plain[0], IMAGE_FORMAT_NAMES_READERS);
    // A build from before reads the rows as (storage, seq, rows of four parts): the first byte is no id's length.
    assert!(postcard::from_bytes::<(Id, u64, Vec<(RowKey, RowBefore)>)>(&plain).is_err());
    let (landed, _) = landed_copy("landed", &image, &key);
    let back = landed.snapshot().get(&RowKey::new(NOTE, b"held".to_vec())).expect("the held row came back");
    assert_eq!(back.readers, Some(three_terms()), "restored with its readers, the restore's stamp clearing nothing");
    let open = landed.snapshot().get(&RowKey::new(NOTE, b"open".to_vec())).expect("the open row came back");
    assert_eq!(open.readers, None, "an open row comes back open, not as the empty named set");
}

#[test]
fn servedfloor_an_archive_brings_a_row_back_with_its_readers_under_version_2() {
    let mut s = source();
    let plain = take(&s, Fullness::ProvedFull, &[]);
    let manifest = |a: &VaultArchive| serde_json::from_slice::<serde_json::Value>(&a.files()[FILE_MANIFEST]).unwrap()["version"].as_u64();
    assert_eq!(manifest(&plain), Some(u64::from(ARCHIVE_VERSION)), "an archive whose rows name no readers is written as before");
    put(&mut s.wh, held_note("held"));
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
