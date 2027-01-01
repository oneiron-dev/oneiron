//! Lens entities through the real artifacts port, including its public carry verb,
//! `artifacts.thread.carry`.

use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{BlobHash, RowKey};
use pack_artifacts::forms::*;
use pack_artifacts::{keys, kinds, pointer_key, verbs};
use pack_lens::forms::{LensFile, Proposed, Slot};
use pack_lens::wire::atom::{LensAtom, LensNode, LensText, SectionAtom};
use pack_lens::wire::generated_ui::GeneratedLens;
use pack_lens::wire::wire_ids::LensAtomId;
use proofs_host::openings::plain;
use proofs_host::{Build, Vault, done, refused};

fn home() -> Place {
    Place::whole_world(Id::of(pack_lens::PURPOSE_REF, &[b"lens artifacts"]))
}

fn vault() -> Vault {
    let build = Build::default()
        .with_pack(pack_artifacts::declaration(), pack_artifacts::body())
        .with_pack(pack_lens::declaration(), pack_lens::body());
    let mut vault = Vault::open(build);
    vault.install(&pack_artifacts::declaration());
    vault.install(&pack_lens::declaration());
    let fillers = Value::Map(
        [
            (kinds::FILE.to_string(), Value::Name(pack_artifacts::PACK)),
            (
                pack_lens::kinds::LENS.to_string(),
                Value::Name(pack_lens::PACK),
            ),
        ]
        .into(),
    );
    done(
        vault.set(None, keys::KIND_FILLERS, fillers),
        &Name::new("setting.set"),
    );
    vault
}

fn file(sections: &[(&str, &str)]) -> LensFile {
    let section = |id: &str, title: &str| {
        let title = LensText::new(title).unwrap();
        LensNode::with_fallback_text(
            LensAtomId::new(id).unwrap(),
            LensAtom::DossierSection(SectionAtom {
                title: title.clone(),
                lines: vec![],
            }),
            title,
        )
    };
    let mut root = section("root", "Birds");
    root.children = sections
        .iter()
        .map(|(id, title)| section(id, title))
        .collect();
    LensFile {
        slot: Slot {
            pack: pack_lens::PACK,
            view: "birds".into(),
        },
        tree: serde_json::to_string(&GeneratedLens::new(root).unwrap()).unwrap(),
        reads: vec![],
        actions: vec![],
        intent: "Compare birds".into(),
    }
}

fn freeze(vault: &mut Vault, file: &LensFile) -> RowKey {
    let saved: Proposed = vault.owner_at(pack_lens::verbs::PROPOSE, file, home());
    RowKey::by_id(TABLE_ENTITY, saved.version)
}

fn versions(vault: &mut Vault, key: &RowKey) -> Vec<VersionSeen> {
    vault.owner(
        verbs::VERSIONS,
        &ArtifactAsked {
            artifact: key.clone(),
        },
        home(),
    )
}

fn units(vault: &mut Vault, key: &RowKey, version: u64) -> Vec<Unit> {
    vault.owner(
        verbs::UNITS,
        &VersionAsked {
            artifact: key.clone(),
            version,
        },
        home(),
    )
}

fn carry(vault: &mut Vault, key: &RowKey, unit: &Unit, to: u64) -> ThreadCarried {
    let comment: Commented = vault.owner(
        verbs::COMMENT,
        &CommentAsked {
            artifact: key.clone(),
            on: CommentOn::NewThread {
                version: 1,
                locator: unit.locator.clone(),
            },
            text: "Check the name".into(),
        },
        home(),
    );
    vault.owner(
        verbs::THREAD_CARRY,
        &CarryThread {
            artifact: key.clone(),
            thread: comment.thread,
            to,
            pick: None,
        },
        home(),
    )
}

#[test]
fn lens_kind_port_versions_file_and_pin_work_through_artifacts() {
    let mut vault = vault();
    let first = file(&[("tern", "Tern")]);
    let expected = serde_json::to_vec(&first).unwrap();
    let hash = BlobHash::of(&expected);
    let key = freeze(&mut vault, &first);
    let saved = versions(&mut vault, &key);
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].number, 1);
    assert_eq!(saved[0].hash, hash);
    assert_eq!(saved[0].bytes, expected.len() as u64);
    let named = units(&mut vault, &key, 1);
    assert_eq!(named[1].text.as_deref(), Some("Tern"));

    let read: BytesRead = vault.owner(
        verbs::READ,
        &ReadAsked {
            artifact: key.clone(),
            version: None,
            from: 0,
            len: None,
            encoding: None,
        },
        home(),
    );
    assert_eq!(read.bytes, expected);
    assert_eq!(read.media_type, "application/vnd.oneiron.lens+json");
    assert_eq!(read.name, saved[0].name);
    let publish = Publish {
        artifact: key.clone(),
        version: 1,
        pointer: Pointer::Published,
        tier: Some(Tier::Private),
    };
    let frame = ActInput {
        binds: vec![key.clone(), pointer_key(&key, publish.pointer)],
        ..plain(&publish)
    };
    let published = vault.owner_frame(verbs::PUBLISH, frame, home());
    vault.done_or_confirmed(published, &verbs::PUBLISH);

    freeze(&mut vault, &file(&[("tern", "Tern"), ("owl", "Owl")]));
    let history = versions(&mut vault, &key);
    assert_eq!(history.len(), 2);
    assert_eq!(history[1].before, Some(1));
    let carried = carry(&mut vault, &key, &named[1], history[1].number);
    assert_eq!(carried.anchor, Anchor::Attached);
    let served: BytesRead = vault.owner(
        verbs::SERVE,
        &Serve {
            artifact: key,
            pointer: Pointer::Published,
            link: None,
            path: String::new(),
            from: 0,
            len: None,
            encoding: None,
            if_none_match: None,
        },
        home(),
    );
    assert_eq!(served.hash, hash);
    assert_eq!(
        served.bytes, expected,
        "the original freeze, not the new head"
    );
    assert!(
        !vault
            .stored_rows()
            .iter()
            .any(|(_, row)| row.kind == kinds::FILE || row.kind == kinds::VERSION)
    );
}

#[test]
fn lens_kind_port_carry_tracks_unchanged_moved_and_detached_units() {
    let mut vault = vault();
    let key = freeze(
        &mut vault,
        &file(&[("owl", "Owl"), ("heron", "Héron"), ("tern", "Tern")]),
    );
    let from = units(&mut vault, &key, 1);
    freeze(
        &mut vault,
        &file(&[
            ("owl", "Owl"),
            ("new", "Héron"),
            ("egret", "Egret"),
            ("tern", "Tern"),
        ]),
    );
    let next = versions(&mut vault, &key)[1].number;
    let to = units(&mut vault, &key, next);
    let kept = carry(&mut vault, &key, &from[1], next);
    assert_eq!((kept.anchor, kept.moved), (Anchor::Attached, false));
    let moved = carry(&mut vault, &key, &from[3], next);
    assert_eq!((moved.anchor, moved.moved), (Anchor::Attached, true));
    let detached = carry(&mut vault, &key, &from[2], next);
    assert_eq!((detached.anchor, detached.offers), (Anchor::Detached, 1));
    let threads: Vec<ThreadSeen> =
        vault.owner(verbs::THREADS, &ArtifactAsked { artifact: key }, home());
    let standing = |id| threads.iter().find(|t| t.thread == id).unwrap();
    assert_eq!(standing(moved.thread).locator, to[4].locator);
    assert_eq!(
        standing(detached.thread).detached_text.as_deref(),
        Some("Héron")
    );
    assert_eq!(standing(detached.thread).offers, [to[2].locator.clone()]);
}

#[test]
fn lens_kind_port_fails_closed_for_unshown_or_wrong_kind_artifact() {
    let mut vault = vault();
    let lens = file(&[("owl", "Owl")]);
    let artifact = freeze(&mut vault, &lens);
    let elsewhere = Place::whole_world(Id::of(pack_lens::PURPOSE_REF, &[b"elsewhere"]));
    let outside = vault.let_in("Outside", Some(elsewhere));
    let denied = vault.call_as(
        &outside.key,
        verbs::VERSIONS,
        &ArtifactAsked { artifact },
        elsewhere,
    );
    assert_eq!(
        refused(denied).word,
        pack_artifacts::words::NO_SUCH_ARTIFACT
    );

    // Even an explicit routing mistake must not turn a file containing Lens JSON into a Lens.
    let wrong: Uploaded = vault.owner(
        verbs::UPLOAD,
        &Upload {
            file: None,
            name: "birds.lens.json".into(),
            media_type: "application/vnd.oneiron.lens+json".into(),
            bytes: serde_json::to_vec(&lens).unwrap(),
            fork_from: None,
            made_from: None,
        },
        home(),
    );
    let route = Value::Map([(kinds::FILE.to_string(), Value::Name(pack_lens::PACK))].into());
    done(
        vault.set(None, keys::KIND_FILLERS, route),
        &Name::new("setting.set"),
    );
    let asked = ArtifactAsked {
        artifact: pack_artifacts::file_key(wrong.file),
    };
    let wrong_kind = vault.owner_answer(verbs::VERSIONS, &asked, home());
    assert_eq!(refused(wrong_kind).word, pack_lens::words::NO_SUCH);
}
