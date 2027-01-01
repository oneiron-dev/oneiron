use crate::laboratory::*;
use core_base::register::Name;
use core_decls::grant::powers;
use core_pack_api::{ActInput, Answer};
use core_rows::store::{Batch, BlobHash, ByteRange, Draft, KindDecl, RowKey, Shape};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(super) struct Ask {
    pub(super) name: String,
    pub(super) bytes: Vec<u8>,
    pub(super) hash: Option<BlobHash>,
    /// The pack whose table the row is in, when it is not the pack that is called.
    pub(super) of: Option<String>,
    pub(super) from: u64,
    pub(super) len: u64,
}

fn of(pack: &str, item: &str) -> Name {
    Name::parse(&format!("{pack}.{item}")).expect("a name of a test pack")
}

fn scan_kind(pack: &str) -> KindDecl {
    KindDecl::new(
        of(pack, "scan"),
        core_rows::memory::TABLE_RECORD,
        Shape::Record,
    )
}

pub(super) fn scan_key(pack: &str, name: &str) -> RowKey {
    RowKey::by_id(
        core_rows::memory::TABLE_RECORD,
        core_memory::record_id(&of(pack, "scan"), name.as_bytes()).0,
    )
}

fn keeper(pack: &'static str) -> Pack {
    let name = Name::new(pack);
    let mut d = declared(name.clone(), &[of(pack, "read")]);
    d.kinds = vec![table(&of(pack, "file")), scan_kind(pack)];
    d.grant_asked.powers.extend([powers::READ, powers::WORK]);
    for verb in ["keep", "keep_scan", "keep_by_core"] {
        d.verbs.push(writes(&name, &of(pack, verb)));
    }
    pack_of(d, move |run| {
        let ask: Ask = run.args();
        let (core, view, cx) = (run.core, run.view, run.cx);
        let table = of(ask.of.as_deref().unwrap_or(pack), "file");
        let key = RowKey::new(table.clone(), ask.name.clone().into_bytes());
        let file = |hash: BlobHash| {
            Draft::of(
                key.clone(),
                of(pack, "file"),
                cx.place,
                &(hash, ask.bytes.len() as u64),
            )
        };
        let item = run.verb.as_str().rsplit('.').next().unwrap();
        match item {
            "keep" => {
                let hash = core.stage_blob(&ask.bytes)?;
                Ok(Answer {
                    output: hash.0.to_vec(),
                    batch: Batch::new().put(file(hash)).use_blob(key, hash),
                    ..Answer::default()
                })
            }
            "keep_scan" => {
                use core_rows::memory::RecordId;
                let hash = core.stage_blob(&ask.bytes)?;
                let new = run.record(
                    ask.name.clone().into_bytes(),
                    format!("the scan {}", ask.name),
                );
                let writer = crate::laboratory::human_writer(cx);
                let (RecordId(record), put) =
                    core.memory()
                        .put_record(view, &scan_kind(pack), &writer, new)?;
                Ok(Answer {
                    batch: put
                        .use_blob(RowKey::by_id(core_rows::memory::TABLE_RECORD, record), hash),
                    ..Answer::default()
                })
            }
            "keep_by_core" => {
                use crate::core_body::part_a::memory::PutRecordInput;
                let args = PutRecordInput {
                    kind: of(pack, "scan"),
                    ..crate::laboratory::stated_record(
                        &ask.name,
                        ask.name.bytes().rev().collect::<Vec<_>>(),
                    )
                };
                let frame = ActInput {
                    place: Some(cx.place),
                    ..crate::laboratory::plain_input(&args)
                };
                run.nested(
                    &crate::core_body::part_a::memory::PUT_RECORD,
                    &frame.encode(),
                )?;
                Ok(Answer::default())
            }
            // A stretch of the bytes the row uses; the hash is the caller's, or the one the row holds.
            "read" => {
                let held = view
                    .get(&key)
                    .and_then(|row| row.read::<(BlobHash, u64)>())
                    .map(|(hash, _)| hash);
                let hash = ask.hash.or(held).unwrap_or(BlobHash::of(b"no such bytes"));
                core.read_blob(
                    view,
                    &key,
                    &hash,
                    ByteRange {
                        from: ask.from,
                        len: ask.len,
                    },
                )
                .map(|output| Answer {
                    output,
                    ..Answer::default()
                })
            }
            _ => unreachable!("unknown file verb {item}"),
        }
    })
}

pub(super) fn shelves() -> Lab {
    super::installed(vec![keeper("shelf"), keeper("bin")])
}

impl Ask {
    pub(super) fn named(name: &str) -> Self {
        Self {
            name: name.into(),
            ..Self::default()
        }
    }

    pub(super) fn bytes(name: &str, bytes: &[u8]) -> Self {
        Self {
            bytes: bytes.to_vec(),
            ..Self::named(name)
        }
    }

    pub(super) fn call(&self, lab: &mut Lab, pack: &str, verb: &str) -> crate::CallAnswer {
        lab.call_at(OWNER, of(pack, verb), self, world("keeper"))
    }
}

fn keep(lab: &mut Lab, name: &str, bytes: &[u8]) -> BlobHash {
    let answer = Ask::bytes(name, bytes).call(lab, "shelf", "keep");
    let hash = BlobHash::of(bytes);
    assert_eq!(done(answer).0, hash.0);
    hash
}

fn files_under(dir: &std::path::Path) -> Vec<(String, Vec<u8>)> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(dir)
        .expect("a folder of the vault")
        .map(Result::unwrap)
    {
        let path = entry.path();
        if path.is_dir() {
            found.extend(files_under(&path));
        } else {
            found.push((
                entry.file_name().to_string_lossy().to_string(),
                std::fs::read(&path).unwrap(),
            ));
        }
    }
    found
}

pub(super) fn kept_on_disk(lab: &Lab, bytes: &[u8]) -> bool {
    files_under(&lab.store_folder())
        .iter()
        .any(|(name, _)| name.starts_with(&BlobHash::of(bytes).to_hex()))
}

use crate::g1::kept::holds;

#[test]
fn g3_a_reader_whose_view_hides_the_row_is_refused_as_for_a_row_that_does_not_exist() {
    let mut lab = shelves();
    let hash = keep(&mut lab, "page", &b"for the shelf alone".repeat(20));
    let other = keep(&mut lab, "other", b"other bytes of the shelf");
    let mut read = |pack: &str, name: &str, hash, of| {
        let ask = Ask {
            hash: Some(hash),
            of,
            len: 4,
            ..Ask::named(name)
        };
        refused(ask.call(&mut lab, pack, "read"))
    };
    let hidden = read("bin", "page", hash, Some("shelf".into()));
    assert_eq!(hidden.word, super::words::NO_SUCH_LARGE_BYTES);
    assert_eq!(
        hidden,
        read("bin", "never written", hash, Some("shelf".into()))
    );
    assert_eq!(hidden, read("shelf", "page", other, None));
}

#[test]
fn g3_the_bytes_are_in_no_receipt_no_row_and_no_kept_answer() {
    let mut lab = shelves();
    let bytes: Vec<u8> = b"the words of a private letter, page "
        .iter()
        .copied()
        .cycle()
        .take(4_000)
        .collect();
    keep(&mut lab, "letter", &bytes);
    let ask = Ask {
        len: 64,
        ..Ask::named("letter")
    };
    assert_eq!(done(ask.call(&mut lab, "shelf", "read")).0, &bytes[..64]);
    lab.tick_ok();
    let marker = &bytes[..24];
    let snapshot = lab.rows();
    let in_a_row: Vec<Name> = core_rows::store::WholeView::raw_rows(&snapshot)
        .filter(|(_, row)| holds(&row.body, marker))
        .map(|(key, _)| key.table.clone())
        .collect();
    assert!(
        in_a_row.is_empty(),
        "a row holds a stretch of the bytes: {in_a_row:?}"
    );
    drop(snapshot);
    let folder = lab.store_folder();
    drop(lab.gate);
    let in_a_file: Vec<String> = files_under(&folder)
        .into_iter()
        .filter(|(_, body)| holds(body, marker))
        .map(|(name, _)| name)
        .collect();
    assert!(
        in_a_file.is_empty(),
        "a file of the vault's folder holds a stretch of the bytes in the clear: {in_a_file:?}"
    );
}
