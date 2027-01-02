//! Security finding F-06 (ART-N1): secret-taint gating across `artifacts.publish`,
//! `artifacts.repoint`, `artifacts.serve` (including partial byte-range reads and Preview pages),
//! and `artifacts.tree.read`, failing closed on `TaintedLive` and unstamped/disallowed
//! `TaintedStale` while hiding taint from unauthorized callers.

#[path = "artifacts/sketches.rs"]
#[allow(dead_code)]
mod sketches;

use core_gate::types::CallAnswer;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{BlobHash, RowKey};
use core_pack_api::{ActInput, Audience};
use pack_artifacts::forms::*;
use pack_artifacts::{
    PACK, body, declaration, file_key, keys, kinds, pointer_key, verbs, version_key, words,
};
use proofs_host::{Build, Vault, done, refused};
use std::collections::BTreeMap;

const TEST: Purpose = Purpose::new("artifacts.secret_taint_gate");

fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"home"]))
}

fn vault() -> Vault {
    let mut v = Vault::open(Build::default().with_pack(declaration(), body()));
    v.install(&declaration());
    v
}

fn vault_with_trees() -> Vault {
    let mut v = Vault::open(
        Build::default()
            .with_pack(declaration(), body())
            .with_pack(sketches::declaration(), sketches::body()),
    );
    v.install(&declaration());
    v.install(&sketches::declaration());
    let fillers = Value::Map(BTreeMap::from([
        (kinds::FILE.as_str().to_owned(), Value::Name(PACK)),
        (
            sketches::SKETCH.as_str().to_owned(),
            Value::Name(sketches::PACK),
        ),
    ]));
    done(
        v.set(None, keys::KIND_FILLERS, fillers),
        &Name::new("setting.set"),
    );
    v
}

fn frame_of<T: serde::Serialize>(args: &T) -> ActInput {
    ActInput {
        args: postcard::to_allocvec(args).expect("plain data"),
        ..ActInput::default()
    }
}

fn word(answer: CallAnswer) -> Name {
    refused(answer).word
}

fn upload(v: &mut Vault, file: Option<Id>, text: &str) -> (RowKey, Uploaded) {
    let up: Uploaded = v.owner(
        verbs::UPLOAD,
        &Upload {
            file,
            name: "doc.txt".into(),
            media_type: "text/plain".into(),
            bytes: text.as_bytes().to_vec(),
            fork_from: None,
            made_from: None,
            bytes_b64: None,
        },
        home(),
    );
    (file_key(up.file), up)
}

fn publish_file_answer(
    v: &mut Vault,
    file: Id,
    version: u64,
    pointer: Pointer,
    tier: Tier,
) -> CallAnswer {
    let artifact = file_key(file);
    let publish = Publish {
        artifact: artifact.clone(),
        version,
        pointer,
        tier: Some(tier),
    };
    let binds = vec![
        version_key(file, version),
        artifact.clone(),
        pointer_key(&artifact, pointer),
    ];
    v.owner_frame(
        verbs::PUBLISH,
        ActInput {
            binds,
            ..frame_of(&publish)
        },
        home(),
    )
}

fn publish_file(v: &mut Vault, file: Id, version: u64, pointer: Pointer, tier: Tier) {
    let answer = publish_file_answer(v, file, version, pointer, tier);
    v.done_or_confirmed(answer, &verbs::PUBLISH);
}

fn serve_range(artifact: &RowKey, pointer: Pointer, from: u64, len: Option<u64>) -> Serve {
    Serve {
        artifact: artifact.clone(),
        pointer,
        link: None,
        path: String::new(),
        from,
        len,
        encoding: None,
        if_none_match: None,
    }
}

fn keep_secret(v: &mut Vault, tag: &str, value: &str) -> Id {
    v.keep_login(
        Id::of(TEST, &[b"account", tag.as_bytes()]),
        "api.example.test",
        &[Name::new("artifacts.publish")],
        value.as_bytes(),
    )
}

#[test]
fn a_matching_range_etag_does_not_bypass_new_secret_taint() {
    let mut v = vault();
    let secret = "custodied-after-first-read-449922";
    let (key, up) = upload(&mut v, None, &format!("head {secret}"));
    publish_file(&mut v, up.file, 1, Pointer::Published, Tier::Private);
    let mut ask = serve_range(&key, Pointer::Published, 0, Some(4));
    let before: BytesRead = v.owner(verbs::SERVE, &ask, home());
    ask.if_none_match = Some(before.etag.expect("range ETag"));
    keep_secret(&mut v, "after-read", secret);
    assert_eq!(
        word(v.owner_answer(verbs::SERVE, &ask, home())),
        words::SECRET_TAINTED
    );
}

#[test]
fn live_custodied_secret_blocks_publish_repoint_and_post_publish_serve_including_partial_ranges() {
    let mut v = vault();
    let live_secret = "live-custody-secret-token-alpha-998877";
    keep_secret(&mut v, "live", live_secret);

    // Direct publish of a live-tainted file fails closed even when allow_stale_taint is true.
    let (_tainted_key, tainted_up) = upload(&mut v, None, &format!("prefix-{live_secret}-suffix"));
    assert_eq!(
        word(publish_file_answer(
            &mut v,
            tainted_up.file,
            1,
            Pointer::Published,
            Tier::PlaceMembers
        )),
        words::SECRET_TAINTED,
        "publish refuses live-tainted bytes by default"
    );
    v.put_setting(keys::PUBLISH_ALLOW_STALE_TAINT, Value::Bool(true));
    assert_eq!(
        word(publish_file_answer(
            &mut v,
            tainted_up.file,
            1,
            Pointer::Published,
            Tier::PlaceMembers
        )),
        words::SECRET_TAINTED,
        "publish fails closed on live-tainted bytes even when allow_stale_taint is true"
    );
    v.put_setting(keys::PUBLISH_ALLOW_STALE_TAINT, Value::Bool(false));

    // Repoint from a clean version to a live-tainted version is refused and leaves v1 intact.
    let (repoint_key, v1) = upload(&mut v, None, "clean version one");
    upload(
        &mut v,
        Some(v1.file),
        &format!("version two with {live_secret}"),
    );
    publish_file(&mut v, v1.file, 1, Pointer::Published, Tier::PlaceMembers);
    let repoint = Repoint {
        artifact: repoint_key.clone(),
        pointer: Pointer::Published,
        expected: 1,
        version: 2,
    };
    let repoint_ans = v.owner_frame(
        verbs::REPOINT,
        ActInput {
            binds: vec![
                version_key(v1.file, 2),
                pointer_key(&repoint_key, Pointer::Published),
            ],
            ..frame_of(&repoint)
        },
        home(),
    );
    assert_eq!(word(repoint_ans), words::SECRET_TAINTED);
    let still_v1: BytesRead = v.owner(
        verbs::SERVE,
        &serve_range(&repoint_key, Pointer::Published, 0, None),
        home(),
    );
    assert_eq!(
        (still_v1.version, still_v1.bytes.as_slice()),
        (1, b"clean version one".as_slice())
    );

    // Post-publish taint: publish clean first, then custody the embedded token. Every serve
    // fails closed, including partial byte ranges that do not overlap the secret bytes.
    let later_secret = "later-custodied-secret-beta-445566";
    let body_text = format!("HDR0: clean lead-in | {later_secret} | clean trailer");
    let (later_key, later_up) = upload(&mut v, None, &body_text);
    publish_file(
        &mut v,
        later_up.file,
        1,
        Pointer::Published,
        Tier::PlaceMembers,
    );
    let ok_before: BytesRead = v.owner(
        verbs::SERVE,
        &serve_range(&later_key, Pointer::Published, 0, Some(4)),
        home(),
    );
    assert_eq!(ok_before.bytes, b"HDR0");

    keep_secret(&mut v, "later", later_secret);
    assert_eq!(
        word(v.owner_answer(
            verbs::SERVE,
            &serve_range(&later_key, Pointer::Published, 0, None),
            home()
        )),
        words::SECRET_TAINTED,
        "full serve refuses post-publish live secret"
    );
    assert_eq!(
        word(v.owner_answer(
            verbs::SERVE,
            &serve_range(&later_key, Pointer::Published, 0, Some(4)),
            home()
        )),
        words::SECRET_TAINTED,
        "non-overlapping leading byte-range serve refuses because whole blob is tainted"
    );
    assert_eq!(
        word(v.owner_answer(
            verbs::SERVE,
            &serve_range(&later_key, Pointer::Published, 24, Some(8)),
            home()
        )),
        words::SECRET_TAINTED,
        "mid-secret partial byte-range serve refuses"
    );

    // Pointer::Preview page branch also enforces whole-blob taint before returning bytes.
    let page_secret = "page-preview-secret-zeta-334455";
    let revised: Revised = v.owner(
        verbs::REVISE,
        &Revise {
            previous: None,
            name: "page.txt".into(),
            blocks: vec![Block {
                id: "b1".into(),
                producer_id: Some("b1".into()),
                text: format!("HEAD {page_secret} TAIL"),
            }],
            replacements: vec![],
            code_digest: BlobHash::of(b"producer"),
            schema_digest: BlobHash::of(b"schema"),
            meaning_hash: BlobHash::of(b"meaning"),
            clean: true,
        },
        home(),
    );
    let page_key = file_key(revised.manifest.file);
    publish_file(
        &mut v,
        revised.manifest.file,
        1,
        Pointer::Preview,
        Tier::PlaceMembers,
    );
    let ok_page: BytesRead = v.owner(
        verbs::SERVE,
        &serve_range(&page_key, Pointer::Preview, 0, Some(4)),
        home(),
    );
    assert_eq!(ok_page.bytes, b"HEAD");

    keep_secret(&mut v, "page", page_secret);
    assert_eq!(
        word(v.owner_answer(
            verbs::SERVE,
            &serve_range(&page_key, Pointer::Preview, 0, Some(4)),
            home()
        )),
        words::SECRET_TAINTED,
        "Preview page serve re-checks whole-blob taint before returning any slice"
    );
}

#[test]
fn rotated_stale_secret_requires_risky_setting_and_pointer_stamp_and_rechecks_on_narrow() {
    let mut v = vault();
    let old_secret = "rotated-old-secret-gamma-11223344";
    let new_secret = "rotated-new-secret-gamma-99887766";
    let stale_body = format!("historical export holding {old_secret}");

    // Publish while clean -> pointer has taint_stamped = false.
    let (file_key_row, up) = upload(&mut v, None, &stale_body);
    publish_file(&mut v, up.file, 1, Pointer::Published, Tier::PlaceMembers);
    let before: BytesRead = v.owner(
        verbs::SERVE,
        &serve_range(&file_key_row, Pointer::Published, 0, None),
        home(),
    );
    assert_eq!(before.bytes, stale_body.as_bytes());

    // Custody old_secret and rotate it to new_secret -> old_secret is now TaintedStale.
    let secret_id = keep_secret(&mut v, "rot", old_secret);
    v.rotate_login(secret_id, new_secret.as_bytes());
    v.ticks(2);

    // Default setting (false): unstamped pointer refuses serve, and fresh publish refuses.
    assert_eq!(
        word(v.owner_answer(
            verbs::SERVE,
            &serve_range(&file_key_row, Pointer::Published, 0, None),
            home()
        )),
        words::SECRET_TAINTED
    );
    assert_eq!(
        word(publish_file_answer(
            &mut v,
            up.file,
            1,
            Pointer::Preview,
            Tier::PlaceMembers
        )),
        words::SECRET_TAINTED,
        "stale-tainted publish requires risky setting artifacts.publish.allow_stale_taint"
    );

    // Enable risky setting: old unstamped pointer STILL refuses serve (lacks pointer stamp).
    v.put_setting(keys::PUBLISH_ALLOW_STALE_TAINT, Value::Bool(true));
    assert_eq!(
        word(v.owner_answer(
            verbs::SERVE,
            &serve_range(&file_key_row, Pointer::Published, 0, None),
            home()
        )),
        words::SECRET_TAINTED,
        "unstamped pointer cannot serve stale-tainted blob even when allow_stale_taint is true"
    );

    // Fresh publish under allow_stale_taint=true succeeds with taint_stamped=true and serves.
    publish_file(&mut v, up.file, 1, Pointer::Preview, Tier::PlaceMembers);
    let stamped_serve: BytesRead = v.owner(
        verbs::SERVE,
        &serve_range(&file_key_row, Pointer::Preview, 0, None),
        home(),
    );
    assert_eq!(stamped_serve.bytes, stale_body.as_bytes());

    // Current rotated version (new_secret) is TaintedLive and fails closed even if stale allowed.
    let (_, live_up) = upload(&mut v, None, &format!("live export holding {new_secret}"));
    assert_eq!(
        word(publish_file_answer(
            &mut v,
            live_up.file,
            1,
            Pointer::Published,
            Tier::PlaceMembers
        )),
        words::SECRET_TAINTED,
        "current rotated secret is TaintedLive and still blocked when allow_stale_taint is true"
    );

    // Narrow allow_stale_taint back to false -> stamped pointer immediately refuses serve.
    v.put_setting(keys::PUBLISH_ALLOW_STALE_TAINT, Value::Bool(false));
    assert_eq!(
        word(v.owner_answer(
            verbs::SERVE,
            &serve_range(&file_key_row, Pointer::Preview, 0, None),
            home()
        )),
        words::SECRET_TAINTED,
        "narrowing allow_stale_taint revokes serve on stamped pointer immediately"
    );
    // Partial slice also refuses on narrow.
    assert_eq!(
        word(v.owner_answer(
            verbs::SERVE,
            &serve_range(&file_key_row, Pointer::Preview, 0, Some(6)),
            home()
        )),
        words::SECRET_TAINTED
    );
}

#[test]
fn tree_publish_and_tree_read_enforce_taint_and_hide_taint_from_unauthorized_callers() {
    let mut v = vault_with_trees();
    let ned = v.let_in("Ned", Some(home()));
    let ula = v.let_in("Ula", Some(home()));

    let tree_live = "tree-live-secret-delta-44556677";
    keep_secret(&mut v, "tree-live", tree_live);

    // Multi-entry tree where entry 0 (manifest.json) is clean and entry 1 (src/handler.js)
    // holds a live secret: publish refuses SECRET_TAINTED.
    let live_label = format!("tree live-case{}{tree_live}", sketches::HANDLER_ONLY);
    let live_sketch = sketches::key_of(v.owner(sketches::DRAW, &live_label, home()));
    let live_pub = Publish {
        artifact: live_sketch.clone(),
        version: 1,
        pointer: Pointer::Published,
        tier: Some(Tier::Named),
    };
    let live_ans = v.owner_frame(
        verbs::PUBLISH,
        ActInput {
            audience: vec![Audience::Person(ned.person.0)],
            binds: vec![
                live_sketch.clone(),
                pointer_key(&live_sketch, Pointer::Published),
            ],
            ..frame_of(&live_pub)
        },
        home(),
    );
    assert_eq!(
        word(live_ans),
        words::SECRET_TAINTED,
        "pin_tree rejects tree with live-tainted non-first entry"
    );

    // Publish a multi-entry tree while clean (manifest clean, handler carries post_secret),
    // visible to Ned (Named) and NOT to Ula.
    let post_secret = "tree-post-secret-epsilon-77889900";
    let post_label = format!("tree post-case{}{post_secret}", sketches::HANDLER_ONLY);
    let sketch = sketches::key_of(v.owner(sketches::DRAW, &post_label, home()));
    let pub_clean = Publish {
        artifact: sketch.clone(),
        version: 1,
        pointer: Pointer::Published,
        tier: Some(Tier::Named),
    };
    let published = v.owner_frame(
        verbs::PUBLISH,
        ActInput {
            audience: vec![Audience::Person(ned.person.0)],
            binds: vec![sketch.clone(), pointer_key(&sketch, Pointer::Published)],
            ..frame_of(&pub_clean)
        },
        home(),
    );
    v.done_or_confirmed(published, &verbs::PUBLISH);

    let read_entry = |at: TreeAt, path: &str, from: u64, len: Option<u64>| TreeReadAsked {
        artifact: sketch.clone(),
        at,
        path: path.into(),
        from,
        len,
        encoding: None,
        if_none_match: None,
    };

    // Before custody: Ned reads both entries; Ula is unauthorized (NO_TREE_ENTRY).
    let ned_handler: EntryRead = v.done_by(
        Some(ned.key),
        verbs::TREE_READ,
        &read_entry(
            TreeAt::Pointer(Pointer::Published),
            "src/handler.js",
            0,
            None,
        ),
        home(),
    );
    assert!(
        ned_handler
            .bytes
            .windows(post_secret.len())
            .any(|w| w == post_secret.as_bytes())
    );
    assert_eq!(
        word(v.call_as(
            &ula.key,
            verbs::TREE_READ,
            &read_entry(
                TreeAt::Pointer(Pointer::Published),
                "src/handler.js",
                0,
                None
            ),
            home()
        )),
        words::NO_TREE_ENTRY
    );

    // Custody post_secret -> src/handler.js is now TaintedLive; manifest.json stays Clean.
    let secret_id = keep_secret(&mut v, "tree-post", post_secret);

    // Authorized caller (Ned): tainted entry refused for whole, partial range, and TreeAt::Version.
    assert_eq!(
        word(v.call_as(
            &ned.key,
            verbs::TREE_READ,
            &read_entry(
                TreeAt::Pointer(Pointer::Published),
                "src/handler.js",
                0,
                None
            ),
            home()
        )),
        words::SECRET_TAINTED
    );
    assert_eq!(
        word(v.call_as(
            &ned.key,
            verbs::TREE_READ,
            &read_entry(
                TreeAt::Pointer(Pointer::Published),
                "src/handler.js",
                0,
                Some(6)
            ),
            home()
        )),
        words::SECRET_TAINTED,
        "partial byte-range tree.read fails closed on whole-entry taint"
    );
    assert_eq!(
        word(v.call_as(
            &ned.key,
            verbs::TREE_READ,
            &read_entry(TreeAt::Version(1), "src/handler.js", 0, Some(6)),
            home()
        )),
        words::SECRET_TAINTED
    );
    // Clean entry still reads; missing entry still returns NO_TREE_ENTRY.
    let clean_manifest: EntryRead = v.done_by(
        Some(ned.key),
        verbs::TREE_READ,
        &read_entry(
            TreeAt::Pointer(Pointer::Published),
            "manifest.json",
            0,
            None,
        ),
        home(),
    );
    assert!(clean_manifest.bytes.starts_with(b"{"));
    assert_eq!(
        word(v.call_as(
            &ned.key,
            verbs::TREE_READ,
            &read_entry(
                TreeAt::Pointer(Pointer::Published),
                "src/missing.js",
                0,
                None
            ),
            home()
        )),
        words::NO_TREE_ENTRY
    );

    // Unauthorized caller (Ula): gets NO_TREE_ENTRY, never SECRET_TAINTED (no oracle).
    assert_eq!(
        word(v.call_as(
            &ula.key,
            verbs::TREE_READ,
            &read_entry(
                TreeAt::Pointer(Pointer::Published),
                "src/handler.js",
                0,
                None
            ),
            home()
        )),
        words::NO_TREE_ENTRY,
        "unauthorized tree.read must not observe SECRET_TAINTED"
    );
    assert_eq!(
        word(v.call_as(
            &ula.key,
            verbs::TREE_READ,
            &read_entry(TreeAt::Version(1), "src/handler.js", 0, None),
            home()
        )),
        words::NO_TREE_ENTRY
    );

    // Same zero-oracle guarantee on artifacts.serve for a private tainted file pointer.
    let priv_secret = "private-file-oracle-secret-123456";
    let (priv_key, priv_up) = upload(&mut v, None, &format!("private {priv_secret}"));
    publish_file(&mut v, priv_up.file, 1, Pointer::Published, Tier::Private);
    keep_secret(&mut v, "priv-oracle", priv_secret);
    assert_eq!(
        word(v.owner_answer(
            verbs::SERVE,
            &serve_range(&priv_key, Pointer::Published, 0, None),
            home()
        )),
        words::SECRET_TAINTED
    );
    assert_eq!(
        word(v.call_as(
            &ula.key,
            verbs::SERVE,
            &serve_range(&priv_key, Pointer::Published, 0, None),
            home()
        )),
        words::NOT_PUBLISHED,
        "unauthorized serve must receive NOT_PUBLISHED, never SECRET_TAINTED"
    );

    // Rotate post_secret -> stale tree requires allow_stale_taint + stamp and re-checks on narrow.
    v.rotate_login(secret_id, b"tree-post-rotated-replacement-99999");
    v.ticks(2);
    let pub_preview = Publish {
        artifact: sketch.clone(),
        version: 1,
        pointer: Pointer::Preview,
        tier: Some(Tier::Named),
    };
    let pub_preview_denied = v.owner_frame(
        verbs::PUBLISH,
        ActInput {
            audience: vec![Audience::Person(ned.person.0)],
            binds: vec![sketch.clone(), pointer_key(&sketch, Pointer::Preview)],
            ..frame_of(&pub_preview)
        },
        home(),
    );
    assert_eq!(word(pub_preview_denied), words::SECRET_TAINTED);

    v.put_setting(keys::PUBLISH_ALLOW_STALE_TAINT, Value::Bool(true));
    // Unstamped Published pointer still fails even with allow_stale_taint=true.
    assert_eq!(
        word(v.call_as(
            &ned.key,
            verbs::TREE_READ,
            &read_entry(
                TreeAt::Pointer(Pointer::Published),
                "src/handler.js",
                0,
                None
            ),
            home()
        )),
        words::SECRET_TAINTED
    );
    // Stamped Preview pointer succeeds and serves Ned.
    let pub_preview_ok = v.owner_frame(
        verbs::PUBLISH,
        ActInput {
            audience: vec![Audience::Person(ned.person.0)],
            binds: vec![sketch.clone(), pointer_key(&sketch, Pointer::Preview)],
            ..frame_of(&pub_preview)
        },
        home(),
    );
    v.done_or_confirmed(pub_preview_ok, &verbs::PUBLISH);
    let stale_ok: EntryRead = v.done_by(
        Some(ned.key),
        verbs::TREE_READ,
        &read_entry(TreeAt::Pointer(Pointer::Preview), "src/handler.js", 0, None),
        home(),
    );
    assert!(
        stale_ok
            .bytes
            .windows(post_secret.len())
            .any(|w| w == post_secret.as_bytes())
    );

    // Narrow setting -> Ned refused SECRET_TAINTED, Ula still refused NO_TREE_ENTRY.
    v.put_setting(keys::PUBLISH_ALLOW_STALE_TAINT, Value::Bool(false));
    assert_eq!(
        word(v.call_as(
            &ned.key,
            verbs::TREE_READ,
            &read_entry(TreeAt::Pointer(Pointer::Preview), "src/handler.js", 0, None),
            home()
        )),
        words::SECRET_TAINTED
    );
    assert_eq!(
        word(v.call_as(
            &ula.key,
            verbs::TREE_READ,
            &read_entry(TreeAt::Pointer(Pointer::Preview), "src/handler.js", 0, None),
            home()
        )),
        words::NO_TREE_ENTRY
    );
}
