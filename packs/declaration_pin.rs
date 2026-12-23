//! The pin of a pack's declaration (row pack-declaration-pin, q56). Each pack's `src/tests.rs` holds ONE line in its
//! test `declaration_pin`: `<VERSION> <digest>`. The digest is the declaration's content hash, the plain hash of its
//! canonical bytes: the pin the Gate compares at `pack.accept_upgrade`, so a comment or a format change of the source
//! moves nothing. A crate of several declarations under one VERSION (one per wire) pins the hash of their hashes, in
//! order. A standing vault's Owner refuses a declaration changed under the version in force
//! (`pack.version_not_newer`): this test refuses it first, and two rows that change one pack's declaration meet on
//! that one line at their merge. Each pack's tests include this file (`#[path]`); it names `core-pack-api` alone.

use core_pack_api::{ContentHash, Declaration};

/// The line `decls` pin: `<version> <digest in lowercase hex>`.
pub fn line(decls: &[Declaration]) -> String {
    let first = decls.first().expect("a pack has a declaration");
    assert!(
        decls.iter().all(|d| d.version == first.version),
        "the declarations of one crate share one VERSION"
    );
    let digest = match decls {
        [one] => one.content_hash(),
        many => ContentHash::of(
            &many
                .iter()
                .flat_map(|d| d.content_hash().0)
                .collect::<Vec<u8>>(),
        ),
    };
    format!(
        "{} {}",
        first.version,
        core_pack_api::base::hex::encode(&digest.0)
    )
}

/// Panics, saying what to do, when `pinned` is not the line of `decls`.
pub fn holds(decls: &[Declaration], pinned: &str) {
    let now = line(decls);
    if now == pinned {
        return;
    }
    let names: Vec<String> = decls.iter().map(|d| d.name.to_string()).collect();
    let (version, _) = now
        .split_once(' ')
        .expect("a line is a version and a digest");
    let (was, _) = pinned.split_once(' ').unwrap_or((pinned, ""));
    if was == version {
        panic!(
            "the declaration of {} changed under version {version}: a standing vault's Owner cannot take it \
             (pack.version_not_newer). Raise VERSION, then pin again (this test then prints the line).\n  pinned: {pinned}\n  now:    {now}",
            names.join(", ")
        );
    }
    panic!(
        "the declaration of {} is version {version} now: pin again, with the line\n  {now}\n  (pinned: {pinned})",
        names.join(", ")
    );
}
