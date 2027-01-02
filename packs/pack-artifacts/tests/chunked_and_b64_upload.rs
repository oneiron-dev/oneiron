//! `artifacts.upload` with its bytes in base64, and `artifacts.upload_chunk`: a large file kept over several calls as
//! ONE version, through the Gate of a rooted vault.

use base64::{Engine, engine::general_purpose::STANDARD};
use core_grant::Reach;
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::hex;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, roles};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{BlobHash, RowKey, View};
use host_node::forms::Forms;
use pack_artifacts::forms::*;
use pack_artifacts::{body, declaration, file_key, receipts, tables, verbs, words};
use proofs_host::models::id;
use proofs_host::{Build, Vault, decode, done, refused};
use serde::Serialize;
use serde_json::json;

const KIB: usize = 1024;
const BLOCK: usize = 256 * KIB;
const NO_SUCH_UPLOAD: &str = "gate.no_such_large_bytes";
const WRONG_OFFSET: &str = "store.staging_not_written";
const HOLDS_A_SECRET: &str = "secret.content_holds_a_secret";

/// 3.5 MiB, and the SHA-256 of that many bytes of [`noise`], computed by another program.
const LARGE: usize = 3 * KIB * KIB + 512 * KIB;
const LARGE_SHA256: &str = "9d2044101c115b5ad71b683f832032ca330cfa49adc96790d4388fb0c491ff54";

fn home() -> Place {
    Place::whole_world(id("home"))
}

fn vault() -> Vault {
    let mut v = Vault::open(Build::default().with_pack(declaration(), body()));
    v.install(&declaration());
    v
}

/// Bytes of no text and no pattern (xorshift64).
fn noise(len: usize) -> Vec<u8> {
    let mut x = 0x9E37_79B9_7F4A_7C15_u64;
    let words = std::iter::repeat_with(|| {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        x.to_le_bytes()
    });
    words.flatten().take(len).collect()
}

/// A call that says nothing: an upload opened with no piece.
fn nothing() -> UploadChunk {
    UploadChunk {
        upload_id: None,
        offset: 0,
        bytes: Vec::new(),
        bytes_b64: None,
        finish: false,
        cancel: false,
        file: None,
        name: None,
        media_type: None,
        fork_from: None,
        made_from: None,
        expected_blake3: None,
        expected_sha256: None,
        expected_bytes: None,
    }
}

fn piece(upload_id: Option<Id>, offset: usize, bytes: &[u8]) -> UploadChunk {
    UploadChunk {
        upload_id,
        offset: offset as u64,
        bytes: bytes.to_vec(),
        ..nothing()
    }
}

/// The last piece, which says what the file is.
fn last(upload_id: Option<Id>, offset: usize, bytes: &[u8]) -> UploadChunk {
    UploadChunk {
        finish: true,
        name: Some("large.bin".into()),
        media_type: Some("application/octet-stream".into()),
        ..piece(upload_id, offset, bytes)
    }
}

fn cancel(upload_id: Id) -> UploadChunk {
    UploadChunk {
        upload_id: Some(upload_id),
        cancel: true,
        ..nothing()
    }
}

fn sent(v: &mut Vault, chunk: &UploadChunk) -> UploadChunked {
    v.owner(verbs::UPLOAD_CHUNK, chunk, home())
}

fn word<T: Serialize>(v: &mut Vault, verb: Name, args: &T) -> Name {
    refused(v.owner_answer(verb, args, home())).word
}

fn chunk_word(v: &mut Vault, chunk: &UploadChunk) -> Name {
    word(v, verbs::UPLOAD_CHUNK, chunk)
}

/// An upload of `bytes` in pieces of `len`, all but its finish: its id.
fn opened(v: &mut Vault, bytes: &[u8], len: usize) -> Id {
    let mut upload = None;
    let mut at = 0;
    for part in bytes.chunks(len) {
        let went = sent(v, &piece(upload, at, part));
        at += part.len();
        assert_eq!(
            (went.offset, went.done, went.cancelled, &went.uploaded),
            (at as u64, false, false, &None)
        );
        upload = Some(went.upload_id);
    }
    upload.expect("a piece")
}

fn versions(v: &mut Vault, file: Id) -> Vec<VersionSeen> {
    v.owner(
        verbs::VERSIONS,
        &ArtifactAsked {
            artifact: file_key(file),
        },
        home(),
    )
}

fn files(v: &mut Vault) -> Vec<FileSeen> {
    v.owner(
        verbs::LIST,
        &ListAsked {
            after: None,
            count: 100,
        },
        home(),
    )
}

fn read(v: &mut Vault, file: Id, version: Option<u64>) -> BytesRead {
    let asked = ReadAsked {
        artifact: file_key(file),
        version,
        from: 0,
        len: None,
        encoding: None,
    };
    v.owner(verbs::READ, &asked, home())
}

/// The names in the open vault's folder of large bytes: kept files, and the temporary file of an open upload.
fn on_disk(v: &Vault) -> Vec<String> {
    let Ok(folder) = std::fs::read_dir(v.machine.data().join("blobs")) else {
        return Vec::new();
    };
    folder
        .map(|file| file.unwrap().file_name().into_string().unwrap())
        .collect()
}

/// No file, no row of a version or of a numbering, and no byte on the disk.
fn nothing_is_kept(v: &mut Vault) {
    assert_eq!(files(v), []);
    let rows = v
        .host()
        .gate()
        .store_snapshot()
        .scan(&tables::VERSION, b"")
        .len();
    assert_eq!(rows, 0, "no version row and no numbering row");
    assert_eq!(on_disk(v), Vec::<String>::new());
}

fn b64_upload(file: Option<Id>, bytes: &[u8]) -> Upload {
    Upload {
        file,
        name: "picture.bin".into(),
        media_type: "application/octet-stream".into(),
        bytes: Vec::new(),
        fork_from: None,
        made_from: None,
        bytes_b64: Some(STANDARD.encode(bytes)),
    }
}

/// The forms as a door over JSON reads them.
fn door() -> Forms {
    let core = core_gate::tables::core_decl().expect("the core's declaration");
    Forms::of(&core, &[declaration()], &[pack_artifacts::forms])
}

fn door_args(verb: &Name, args: serde_json::Value) -> Vec<u8> {
    let read = door()
        .args(verb, &args.to_string(), None)
        .expect("a form the door has");
    read.unwrap_or_else(|why| panic!("{}", why.why))
}

#[test]
fn an_upload_in_base64_is_a_new_file_and_then_a_new_version_of_it() {
    let mut v = vault();
    let (one, two) = (noise(3_001), noise(300 * KIB + 1));
    let first: Uploaded = v.owner(verbs::UPLOAD, &b64_upload(None, &one), home());
    assert_eq!(
        (first.version, first.hash, first.bytes, first.new_version),
        (1, BlobHash::of(&one), 3_001, true)
    );
    let second: Uploaded = v.owner(verbs::UPLOAD, &b64_upload(Some(first.file), &two), home());
    assert_eq!(
        (second.file, second.version, second.hash, second.new_version),
        (first.file, 2, BlobHash::of(&two), true)
    );
    assert_eq!(read(&mut v, first.file, Some(1)).bytes, one);
    assert_eq!(read(&mut v, first.file, None).bytes, two);

    // The same bytes sent raw are the head's own; no bytes either way are an empty file.
    let raw = Upload {
        bytes: two.clone(),
        bytes_b64: None,
        ..b64_upload(Some(first.file), b"")
    };
    let same: Uploaded = v.owner(verbs::UPLOAD, &raw, home());
    assert_eq!((same.version, same.new_version), (2, false));
    for empty in [
        b64_upload(None, b""),
        Upload {
            bytes_b64: None,
            ..b64_upload(None, b"")
        },
    ] {
        let empty: Uploaded = v.owner(verbs::UPLOAD, &empty, home());
        assert_eq!(
            (empty.version, empty.hash, empty.bytes),
            (1, BlobHash::of(b""), 0)
        );
    }
}

#[test]
fn an_upload_with_bytes_in_both_fields_or_with_bad_base64_is_refused() {
    let mut v = vault();
    let both = Upload {
        bytes: b"raw".to_vec(),
        ..b64_upload(None, b"raw")
    };
    assert_eq!(word(&mut v, verbs::UPLOAD, &both), words::FORM_REFUSED);
    let both = UploadChunk {
        bytes_b64: Some(String::new()),
        ..piece(None, 0, b"raw")
    };
    assert_eq!(chunk_word(&mut v, &both), words::FORM_REFUSED);
    for bad in ["not base64!", "QUJ", "QUI=\n", "-_-_"] {
        let upload = Upload {
            bytes_b64: Some(bad.into()),
            ..b64_upload(None, b"")
        };
        assert_eq!(
            word(&mut v, verbs::UPLOAD, &upload),
            words::INVALID_ENCODING,
            "{bad:?}"
        );
        let chunk = UploadChunk {
            bytes_b64: Some(bad.into()),
            ..nothing()
        };
        assert_eq!(
            chunk_word(&mut v, &chunk),
            words::INVALID_ENCODING,
            "{bad:?}"
        );
    }
    nothing_is_kept(&mut v);
}

/// The form as it was written before it had `bytes_b64`.
#[derive(Serialize)]
struct UploadBefore {
    file: Option<Id>,
    name: String,
    media_type: String,
    bytes: Vec<u8>,
    fork_from: Option<u64>,
    made_from: Option<VersionAsked>,
}

#[test]
fn the_wire_of_an_upload_written_before_base64_still_reads_and_is_still_what_is_written() {
    let asked = VersionAsked {
        artifact: RowKey::new(tables::VERSION, b"key".to_vec()),
        version: 3,
    };
    for made_from in [None, Some(asked)] {
        let before = UploadBefore {
            file: Some(id("file")),
            name: "old.bin".into(),
            media_type: "application/octet-stream".into(),
            bytes: b"old bytes".to_vec(),
            fork_from: Some(7),
            made_from: made_from.clone(),
        };
        let wire = postcard::to_allocvec(&before).unwrap();
        let now: Upload = postcard::from_bytes(&wire).unwrap();
        let expected = Upload {
            file: before.file,
            name: before.name,
            media_type: before.media_type,
            bytes: before.bytes,
            fork_from: before.fork_from,
            made_from,
            bytes_b64: None,
        };
        assert_eq!(now, expected);
        assert_eq!(
            postcard::to_allocvec(&now).unwrap(),
            wire,
            "no base64 adds no byte"
        );
        let with = Upload {
            bytes: Vec::new(),
            bytes_b64: Some("QUJD".into()),
            ..now
        };
        let wire = postcard::to_allocvec(&with).unwrap();
        assert_eq!(postcard::from_bytes::<Upload>(&wire).unwrap(), with);
    }

    // A frame of the old wire through the Gate.
    let mut v = vault();
    let before = UploadBefore {
        file: None,
        name: "old.bin".into(),
        media_type: "application/octet-stream".into(),
        bytes: b"old bytes".to_vec(),
        fork_from: None,
        made_from: None,
    };
    let kept: Uploaded = v.owner(verbs::UPLOAD, &before, home());
    assert_eq!(read(&mut v, kept.file, None).bytes, b"old bytes");
}

/// Every field is on the wire whatever it holds: `bytes_b64` lies in the middle, and one left out would shift the rest.
#[test]
fn a_piece_reads_back_from_its_wire_with_and_without_base64() {
    let full = UploadChunk {
        fork_from: Some(2),
        expected_blake3: Some("ab".into()),
        expected_bytes: Some(9),
        ..last(Some(id("upload")), 5, b"four")
    };
    let b64 = UploadChunk {
        bytes: Vec::new(),
        bytes_b64: Some("QUJD".into()),
        ..full.clone()
    };
    for chunk in [nothing(), full, b64, cancel(id("upload"))] {
        let wire = postcard::to_allocvec(&chunk).unwrap();
        assert_eq!(postcard::from_bytes::<UploadChunk>(&wire).unwrap(), chunk);
    }
}

#[test]
fn a_door_over_json_takes_base64_alone_and_gives_the_gate_what_it_reads() {
    let mut v = vault();
    let said = json!({
        "file": null, "name": "j.bin", "media_type": "application/octet-stream",
        "fork_from": null, "made_from": null, "bytes_b64": STANDARD.encode(b"from json"),
    });
    let upload: Upload = serde_json::from_value(said.clone()).unwrap();
    assert_eq!(
        (upload.bytes.len(), upload.bytes_b64.as_deref()),
        (0, said["bytes_b64"].as_str())
    );
    let frame = |args| ActInput {
        args,
        ..ActInput::default()
    };
    let args = door_args(&verbs::UPLOAD, said);
    assert_eq!(decode::<Upload>(&args), upload);
    let (bytes, _) = done(
        v.owner_frame(verbs::UPLOAD, frame(args), home()),
        &verbs::UPLOAD,
    );
    assert_eq!(
        read(&mut v, decode::<Uploaded>(&bytes).file, None).bytes,
        b"from json"
    );

    // JSON as it was written before `bytes_b64`.
    let old = json!({
        "file": null, "name": "j.bin", "media_type": "text/plain", "bytes": [1, 2],
        "fork_from": null, "made_from": null
    });
    let old: Upload = decode(&door_args(&verbs::UPLOAD, old));
    assert_eq!((old.bytes, old.bytes_b64), (vec![1, 2], None));

    // A piece leaves out all it does not say.
    let args = door_args(&verbs::UPLOAD_CHUNK, json!({"bytes_b64": "QUJD"}));
    assert_eq!(
        decode::<UploadChunk>(&args),
        UploadChunk {
            bytes_b64: Some("QUJD".into()),
            ..nothing()
        }
    );
    let (bytes, _) = done(
        v.owner_frame(verbs::UPLOAD_CHUNK, frame(args), home()),
        &verbs::UPLOAD_CHUNK,
    );
    let shown = door()
        .output(&verbs::UPLOAD_CHUNK, &bytes)
        .expect("the door shows the answer");
    assert_eq!(
        (&shown["offset"], &shown["done"], &shown["uploaded"]),
        (&json!(3), &json!(false), &json!(null))
    );
    let args = door_args(
        &verbs::UPLOAD_CHUNK,
        json!({
            "upload_id": shown["upload_id"], "offset": 3, "bytes": [68], "finish": true, "name": "abcd", "media_type": "text/plain",
        }),
    );
    let (bytes, _) = done(
        v.owner_frame(verbs::UPLOAD_CHUNK, frame(args), home()),
        &verbs::UPLOAD_CHUNK,
    );
    let kept = decode::<UploadChunked>(&bytes).uploaded.expect("a version");
    assert_eq!(read(&mut v, kept.file, None).bytes, b"ABCD");

    let schema = door().schema(&names::UPLOAD_CHUNK).expect("a walked form");
    let fields = schema["properties"].as_object().expect("fields");
    assert_eq!(fields.len(), 14, "{schema}");
    assert!(
        schema["required"].as_array().is_none_or(Vec::is_empty),
        "{schema}"
    );
    let upload = door().schema(&names::UPLOAD).expect("a walked form");
    assert!(upload["properties"]["bytes_b64"].is_object(), "{upload}");
    let required = upload["required"].as_array().expect("required fields");
    assert!(
        !required.contains(&json!("bytes")) && !required.contains(&json!("bytes_b64")),
        "{upload}"
    );
}

#[test]
fn many_unaligned_pieces_of_a_large_file_are_kept_as_one_version() {
    let mut v = vault();
    let whole = noise(LARGE);
    let lengths = [
        1,
        100_003,
        BLOCK - 1,
        BLOCK,
        BLOCK + 1,
        3 * BLOCK + 17,
        65_537,
        700_001,
    ];
    let (mut at, mut upload, mut pieces) = (0, None, 0);
    for len in lengths.into_iter().cycle() {
        let end = (at + len).min(LARGE);
        let part = &whole[at..end];
        let mut asked = if end == LARGE {
            last(upload, at, part)
        } else {
            piece(upload, at, part)
        };
        asked.expected_bytes = Some(LARGE as u64);
        if pieces % 2 == 1 {
            asked.bytes_b64 = Some(STANDARD.encode(std::mem::take(&mut asked.bytes)));
        }
        pieces += 1;
        if end < LARGE {
            let went = sent(&mut v, &asked);
            assert_eq!((went.offset, went.done), (end as u64, false));
            assert_eq!(*upload.get_or_insert(went.upload_id), went.upload_id);
            at = end;
            continue;
        }
        assert_eq!(files(&mut v), [], "nothing is kept before the finish");
        asked.expected_blake3 = Some(BlobHash::of(&whole).to_hex().to_uppercase());
        asked.expected_sha256 = Some(LARGE_SHA256.into());
        let (bytes, receipt) = done(
            v.owner_answer(verbs::UPLOAD_CHUNK, &asked, home()),
            &verbs::UPLOAD_CHUNK,
        );
        assert_eq!(receipt.word, Some(receipts::UPLOADED));
        let end: UploadChunked = decode(&bytes);
        assert_eq!(
            (Some(end.upload_id), end.offset, end.done, end.cancelled),
            (upload, LARGE as u64, true, false)
        );
        let kept = end.uploaded.expect("a version");
        assert_eq!(
            (kept.version, kept.hash, kept.bytes, kept.new_version),
            (1, BlobHash::of(&whole), LARGE as u64, true)
        );

        let seen = versions(&mut v, kept.file);
        assert_eq!(seen.len(), 1, "one version, not one a piece");
        assert_eq!(
            (seen[0].hash, seen[0].bytes, seen[0].name.as_str()),
            (kept.hash, LARGE as u64, "large.bin")
        );
        assert_eq!(
            on_disk(&v),
            [kept.hash.to_hex()],
            "one file, and none of the upload's own"
        );
        assert!(
            read(&mut v, kept.file, None).bytes == whole,
            "byte for byte"
        );
        v.reopen();
        assert!(
            read(&mut v, kept.file, None).bytes == whole,
            "and after the vault opens again"
        );
        break;
    }
    assert!(pieces > lengths.len());
}

#[test]
fn one_call_may_open_and_finish_an_upload() {
    let mut v = vault();
    for bytes in [Vec::new(), noise(10), noise(BLOCK), noise(BLOCK + 1)] {
        let went = sent(&mut v, &last(None, 0, &bytes));
        assert_eq!((went.offset, went.done), (bytes.len() as u64, true));
        let kept = went.uploaded.expect("a version");
        assert_eq!((kept.version, kept.hash), (1, BlobHash::of(&bytes)));
        assert!(read(&mut v, kept.file, None).bytes == bytes);
    }
    assert_eq!(files(&mut v).len(), 4);
}

#[test]
fn an_empty_last_piece_finishes_only_at_the_offset_where_the_upload_stands() {
    let mut v = vault();
    let bytes = noise(BLOCK + 500);
    let upload = opened(&mut v, &bytes, 200_000);
    for wrong in [0, bytes.len() - 1, bytes.len() + 1] {
        assert_eq!(
            chunk_word(&mut v, &last(Some(upload), wrong, b"")).as_str(),
            WRONG_OFFSET
        );
        assert_eq!(
            chunk_word(&mut v, &piece(Some(upload), wrong, b"more")).as_str(),
            WRONG_OFFSET
        );
    }
    assert_eq!(files(&mut v), []);
    let kept = sent(&mut v, &last(Some(upload), bytes.len(), b""))
        .uploaded
        .expect("a version");
    assert!(
        read(&mut v, kept.file, None).bytes == bytes,
        "the refused pieces changed nothing"
    );
    assert_eq!(
        chunk_word(&mut v, &last(Some(upload), bytes.len(), b"")).as_str(),
        NO_SUCH_UPLOAD,
        "it is over"
    );
}

/// What can be refused without the whole is refused before the upload ends, and a call that says it right finishes.
#[test]
fn a_finish_that_says_something_wrong_leaves_the_upload_open() {
    let mut v = vault();
    let bytes = noise(BLOCK + 9);
    let at = bytes.len();
    let upload = Some(opened(&mut v, &bytes, BLOCK));
    let good = last(upload, at, b"");
    let missing = VersionAsked {
        artifact: file_key(id("nobody")),
        version: 1,
    };
    let wrong = [
        (
            UploadChunk {
                name: None,
                ..good.clone()
            },
            words::FORM_REFUSED,
        ),
        (
            UploadChunk {
                media_type: None,
                ..good.clone()
            },
            words::FORM_REFUSED,
        ),
        (
            UploadChunk {
                name: Some(String::new()),
                ..good.clone()
            },
            words::FORM_REFUSED,
        ),
        (
            UploadChunk {
                cancel: true,
                ..good.clone()
            },
            words::FORM_REFUSED,
        ),
        (
            UploadChunk {
                expected_blake3: Some("abc".into()),
                ..good.clone()
            },
            words::FORM_REFUSED,
        ),
        (
            UploadChunk {
                expected_sha256: Some("g".repeat(64)),
                ..good.clone()
            },
            words::FORM_REFUSED,
        ),
        (
            UploadChunk {
                expected_bytes: Some(at as u64 + 1),
                ..good.clone()
            },
            words::FORM_REFUSED,
        ),
        (
            UploadChunk {
                expected_bytes: Some(at as u64 - 1),
                ..good.clone()
            },
            words::FORM_REFUSED,
        ),
        (
            UploadChunk {
                file: Some(id("nobody")),
                ..good.clone()
            },
            words::NO_SUCH_ARTIFACT,
        ),
        (
            UploadChunk {
                made_from: Some(missing),
                ..good.clone()
            },
            words::NO_SUCH_ARTIFACT,
        ),
        (
            UploadChunk {
                fork_from: Some(1),
                ..good.clone()
            },
            words::VERSION_REFUSED,
        ),
    ];
    for (asked, why) in wrong {
        assert_eq!(chunk_word(&mut v, &asked), why, "{asked:?}");
    }
    let first = sent(&mut v, &good)
        .uploaded
        .expect("the upload still stood");
    assert_eq!(first.hash, BlobHash::of(&bytes));

    // A fork and an origin of a file that stands.
    let upload = Some(opened(&mut v, b"second", 6));
    let no_fork = UploadChunk {
        file: Some(first.file),
        fork_from: Some(9),
        ..last(upload, 6, b"")
    };
    assert_eq!(chunk_word(&mut v, &no_fork), words::VERSION_REFUSED);
    let asked = |version| VersionAsked {
        artifact: file_key(first.file),
        version,
    };
    let no_version = UploadChunk {
        made_from: Some(asked(2)),
        ..last(upload, 6, b"")
    };
    assert_eq!(chunk_word(&mut v, &no_version), words::NO_SUCH_VERSION);
    let fork = UploadChunk {
        file: Some(first.file),
        fork_from: Some(1),
        made_from: Some(asked(1)),
        ..last(upload, 6, b"")
    };
    assert_eq!(sent(&mut v, &fork).uploaded.expect("a version").version, 2);
    let seen = versions(&mut v, first.file);
    assert_eq!(
        (seen[1].before, seen[1].made_from.clone()),
        (Some(1), Some(asked(1)))
    );
}

#[test]
fn an_opening_call_that_is_refused_leaves_no_upload_open() {
    let mut v = vault();
    let bytes = noise(BLOCK + 1);
    assert_eq!(
        chunk_word(&mut v, &piece(None, 1, &bytes)),
        words::FORM_REFUSED,
        "an upload opens at 0"
    );
    let over = UploadChunk {
        expected_bytes: Some(BLOCK as u64),
        ..piece(None, 0, &bytes)
    };
    assert_eq!(chunk_word(&mut v, &over), words::FORM_REFUSED);
    let past = UploadChunk {
        expected_bytes: Some(u64::MAX),
        offset: u64::MAX,
        ..piece(Some(id("u")), 0, b"ab")
    };
    assert_eq!(
        chunk_word(&mut v, &past),
        words::FORM_REFUSED,
        "an end past every number"
    );
    nothing_is_kept(&mut v);
    // 32 uploads are the most one caller has open: each refused opening would take one place.
    v.put_setting(
        Name::new("gate.large_bytes_one_max_bytes"),
        core_pack_api::decls::setting::Value::Int(1_000),
    );
    for _ in 0..40 {
        assert_eq!(
            chunk_word(&mut v, &piece(None, 0, &bytes)).as_str(),
            "gate.large_bytes_over_bound"
        );
    }
    sent(&mut v, &piece(None, 0, b"room is left"));
}

#[test]
fn a_digest_that_differs_at_the_finish_keeps_nothing() {
    let mut v = vault();
    let bytes = noise(2 * BLOCK + 3);
    let other = hex::encode(&[7; 32]);
    for (blake3, sha256) in [
        (Some(other.clone()), None),
        (None, Some(other.clone())),
        (Some(BlobHash::of(&bytes).to_hex()), Some(other)),
    ] {
        let upload = opened(&mut v, &bytes, 300_000);
        assert_eq!(on_disk(&v).len(), 1, "the upload's own file");
        let asked = UploadChunk {
            expected_blake3: blake3,
            expected_sha256: sha256,
            ..last(Some(upload), bytes.len(), b"")
        };
        assert_eq!(chunk_word(&mut v, &asked), words::FORM_REFUSED);
        nothing_is_kept(&mut v);
        assert_eq!(
            chunk_word(&mut v, &last(Some(upload), bytes.len(), b"")).as_str(),
            NO_SUCH_UPLOAD
        );
    }
}

#[test]
fn a_length_that_differs_at_the_finish_keeps_nothing_and_the_rest_may_still_come() {
    let mut v = vault();
    let bytes = noise(2 * BLOCK + 3);
    let sent_first = 2 * BLOCK;
    let upload = Some(opened(&mut v, &bytes[..sent_first], BLOCK));
    let short = UploadChunk {
        expected_bytes: Some(bytes.len() as u64),
        ..last(upload, sent_first, b"")
    };
    assert_eq!(chunk_word(&mut v, &short), words::FORM_REFUSED);
    assert_eq!(files(&mut v), []);
    let over = UploadChunk {
        bytes: noise(4),
        ..short.clone()
    };
    assert_eq!(chunk_word(&mut v, &over), words::FORM_REFUSED);
    let rest = UploadChunk {
        bytes: bytes[sent_first..].to_vec(),
        ..short
    };
    let kept = sent(&mut v, &rest).uploaded.expect("a version");
    assert_eq!(
        (kept.hash, on_disk(&v)),
        (BlobHash::of(&bytes), vec![kept.hash.to_hex()])
    );
}

#[test]
fn the_heads_own_bytes_are_no_new_version_and_other_bytes_are_the_next() {
    let mut v = vault();
    let bytes = noise(BLOCK + 77);
    let first = sent(&mut v, &last(None, 0, &bytes))
        .uploaded
        .expect("a version");
    let upload = Some(opened(&mut v, &bytes, 100_000));
    let again = UploadChunk {
        file: Some(first.file),
        ..last(upload, bytes.len(), b"")
    };
    let (answer, receipt) = done(
        v.owner_answer(verbs::UPLOAD_CHUNK, &again, home()),
        &verbs::UPLOAD_CHUNK,
    );
    let same = decode::<UploadChunked>(&answer).uploaded.expect("the head");
    assert_eq!(
        same,
        Uploaded {
            new_version: false,
            ..first.clone()
        }
    );
    assert_ne!(receipt.word, Some(receipts::UPLOADED));
    assert_eq!(versions(&mut v, first.file).len(), 1);
    assert_eq!(
        on_disk(&v),
        [first.hash.to_hex()],
        "the head keeps its bytes"
    );
    assert!(read(&mut v, first.file, None).bytes == bytes);

    let next = UploadChunk {
        file: Some(first.file),
        ..last(None, 0, b"second")
    };
    let next = sent(&mut v, &next).uploaded.expect("a version");
    assert_eq!(
        (next.file, next.version, next.new_version),
        (first.file, 2, true)
    );
    assert_eq!(versions(&mut v, first.file)[1].before, Some(1));
}

#[test]
fn a_cancel_drops_the_upload_and_its_bytes() {
    let mut v = vault();
    let bytes = noise(2 * BLOCK);
    let upload = opened(&mut v, &bytes, BLOCK);
    assert_eq!(on_disk(&v).len(), 1);
    for bad in [
        UploadChunk {
            upload_id: None,
            ..cancel(upload)
        },
        UploadChunk {
            finish: true,
            ..cancel(upload)
        },
        UploadChunk {
            bytes: vec![1],
            ..cancel(upload)
        },
        UploadChunk {
            bytes_b64: Some(String::new()),
            ..cancel(upload)
        },
    ] {
        assert_eq!(chunk_word(&mut v, &bad), words::FORM_REFUSED);
    }
    let ended = sent(&mut v, &cancel(upload));
    assert_eq!(
        ended,
        UploadChunked {
            upload_id: upload,
            offset: 0,
            done: true,
            cancelled: true,
            uploaded: None
        }
    );
    for after in [
        piece(Some(upload), bytes.len(), b"more"),
        last(Some(upload), bytes.len(), b""),
        cancel(upload),
    ] {
        assert_eq!(chunk_word(&mut v, &after).as_str(), NO_SUCH_UPLOAD);
    }
    nothing_is_kept(&mut v);
}

/// An upload is its caller's at its place. Anyone else, and its caller elsewhere, is told what is told of an id that
/// was never given out.
#[test]
fn another_member_another_place_and_a_guest_reach_no_upload() {
    let mut v = vault();
    let world = home().world;
    let (here, there) = (
        v.start_project("here", world),
        v.start_project("there", world),
    );
    let (ann, bob, gus) = (
        v.let_in("Ann", Some(here)),
        v.let_in("Bob", Some(here)),
        v.let_in("Gus", None),
    );
    v.give(
        Holder::person(ann.person),
        Some(roles::MEMBER),
        &[],
        Reach::At(there),
    );
    v.give(
        Holder::person(gus.person),
        Some(roles::GUEST),
        &[],
        Reach::At(here),
    );
    let bytes = noise(1_000);
    let opened: UploadChunked = v.done_by(
        Some(ann.key),
        verbs::UPLOAD_CHUNK,
        &piece(None, 0, &bytes),
        here,
    );
    let upload = opened.upload_id;
    let asks = [
        piece(Some(upload), bytes.len(), b"more"),
        last(Some(upload), bytes.len(), b""),
        cancel(upload),
    ];
    for asked in &asks {
        let never = UploadChunk {
            upload_id: Some(id("never given out")),
            ..asked.clone()
        };
        let never = refused(v.call_as(&ann.key, verbs::UPLOAD_CHUNK, &never, here));
        assert_eq!(never.word.as_str(), NO_SUCH_UPLOAD);
        for (key, place) in [(&bob.key, here), (&ann.key, there)] {
            assert_eq!(
                refused(v.call_as(key, verbs::UPLOAD_CHUNK, asked, place)),
                never
            );
        }
        assert_eq!(
            refused(v.owner_answer(verbs::UPLOAD_CHUNK, asked, here)),
            never,
            "nor the Owner"
        );
        let guest = refused(v.call_as(&gus.key, verbs::UPLOAD_CHUNK, asked, here));
        assert_eq!(guest.word, core_grant::words::MISSING_POWER);
    }
    let guest = refused(v.call_as(&gus.key, verbs::UPLOAD_CHUNK, &last(None, 0, b"mine"), here));
    assert_eq!(
        guest.word,
        core_grant::words::MISSING_POWER,
        "a guest opens none"
    );
    let done: UploadChunked = v.done_by(Some(ann.key), verbs::UPLOAD_CHUNK, &asks[1], here);
    assert_eq!(
        done.uploaded.expect("a version").hash,
        BlobHash::of(&bytes),
        "nobody changed it"
    );
}

#[test]
fn a_secret_cut_by_two_pieces_is_refused_at_the_finish_and_keeps_nothing() {
    let mut v = vault();
    // Put together here so that no file of the repository holds one.
    let secret = ["AK", "IA", "QWERTYUIOP234567"].concat();
    for lead in [
        b"key: ".to_vec(),
        [b"row 17: nothing of note; ".repeat(12_000), b" ".to_vec()].concat(),
    ] {
        let bytes = [lead.clone(), secret.clone().into_bytes(), b" end".to_vec()].concat();
        let (first, second) = bytes.split_at(lead.len() + 9);
        let upload = sent(&mut v, &piece(None, 0, first)).upload_id;
        assert_eq!(
            chunk_word(&mut v, &last(Some(upload), first.len(), second)).as_str(),
            HOLDS_A_SECRET
        );
        nothing_is_kept(&mut v);
        let clean = sent(&mut v, &last(None, 0, first))
            .uploaded
            .expect("half of it is no secret");
        v.erase(&file_key(clean.file), home());
        nothing_is_kept(&mut v);
    }
}

#[test]
fn an_erase_takes_a_file_uploaded_in_pieces_with_its_rows_and_its_bytes() {
    let mut v = vault();
    let bytes = noise(4 * BLOCK + 11);
    let upload = opened(&mut v, &bytes, 333_333);
    let kept = sent(&mut v, &last(Some(upload), bytes.len(), b""))
        .uploaded
        .expect("a version");
    let rows = |v: &mut Vault| {
        v.host()
            .gate()
            .store_snapshot()
            .scan(&tables::VERSION, b"")
            .len()
    };
    assert_eq!(
        (rows(&mut v), on_disk(&v)),
        (2, vec![kept.hash.to_hex()]),
        "its version, its numbering and its bytes"
    );
    v.erase(&file_key(kept.file), home());
    nothing_is_kept(&mut v);
    let gone = ReadAsked {
        artifact: file_key(kept.file),
        version: None,
        from: 0,
        len: None,
        encoding: None,
    };
    assert_eq!(word(&mut v, verbs::READ, &gone), words::NO_SUCH_ARTIFACT);
    assert_eq!(v.large_bytes_holding(&bytes[..64]), Vec::<String>::new());
}

#[test]
fn a_page_takes_no_uploaded_version_and_the_upload_still_stands() {
    let mut v = vault();
    let revise = Revise {
        previous: None,
        name: "page.txt".into(),
        blocks: vec![Block {
            id: "a".into(),
            producer_id: None,
            text: "words".into(),
        }],
        replacements: Vec::new(),
        code_digest: BlobHash::of(b"code"),
        schema_digest: BlobHash::of(b"schema"),
        meaning_hash: BlobHash::of(b"meaning"),
        clean: true,
    };
    let page: Revised = v.owner(verbs::REVISE, &revise, home());
    let page = page.manifest.file;
    let upload = opened(&mut v, b"not a revision", 14);
    let onto_page = UploadChunk {
        file: Some(page),
        ..last(Some(upload), 14, b"")
    };
    assert_eq!(chunk_word(&mut v, &onto_page), words::FORM_REFUSED);
    let in_one = UploadChunk {
        file: Some(page),
        ..last(None, 0, b"nor this")
    };
    assert_eq!(chunk_word(&mut v, &in_one), words::FORM_REFUSED);
    assert_eq!(versions(&mut v, page).len(), 1);
    let beside = sent(&mut v, &last(Some(upload), 14, b""))
        .uploaded
        .expect("a file of its own");
    assert_ne!(beside.file, page);
}

/// P1 #4 regression: `expected_bytes` declared on open (or any earlier chunk) persists in the Gate
/// upload session across requests — conflicting totals, overshoot without repeating `expected_bytes`,
/// and short finishes that omit `expected_bytes` are all refused without corrupting the open upload.
#[test]
fn promised_expected_bytes_persists_across_chunk_requests() {
    let mut v = vault();
    // Open with expected_bytes = 10 and 5 bytes.
    let first = UploadChunk {
        expected_bytes: Some(10),
        ..piece(None, 0, b"12345")
    };
    let upload = sent(&mut v, &first).upload_id;

    // A short finish omitting expected_bytes must be refused (leaves upload intact at offset 5).
    let short_finish = last(Some(upload), 5, b"678");
    assert_eq!(chunk_word(&mut v, &short_finish), words::FORM_REFUSED);

    // A conflicting expected_bytes on a later chunk is refused.
    let conflicting = UploadChunk {
        expected_bytes: Some(12),
        ..piece(Some(upload), 5, b"67890")
    };
    assert_eq!(chunk_word(&mut v, &conflicting), words::FORM_REFUSED);

    // Overshooting past 10 bytes without repeating expected_bytes is refused.
    let overshoot = piece(Some(upload), 5, b"678901");
    assert_eq!(chunk_word(&mut v, &overshoot), words::FORM_REFUSED);

    // Finishing at exact byte 10 without repeating expected_bytes succeeds.
    let exact_finish = last(Some(upload), 5, b"67890");
    let uploaded = sent(&mut v, &exact_finish)
        .uploaded
        .expect("exact length succeeds");
    assert_eq!(uploaded.bytes, 10);
    assert_eq!(read(&mut v, uploaded.file, None).bytes, b"1234567890");
}
