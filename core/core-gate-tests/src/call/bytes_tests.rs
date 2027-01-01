use crate::g1::{at, call, done, refused, with_packs};
use crate::laboratory::{Pack, declared, pack_of, table, world, writes};
use crate::tick::TickBudget;
use crate::{CallAnswer, Gate};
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

pub(super) fn installed(dir: &tempfile::TempDir) -> Gate {
    with_packs(dir, &[keeper("shelf"), keeper("bin")])
}

pub(super) fn ask(
    gate: &mut Gate,
    id: &str,
    pack: &str,
    item: &str,
    ask: Ask,
    ms: u64,
) -> CallAnswer {
    call(
        gate,
        id,
        of(pack, item).as_str(),
        &ask,
        world("keeper"),
        at(ms),
    )
}

pub(super) fn named(name: &str) -> Ask {
    Ask {
        name: name.into(),
        ..Ask::default()
    }
}

fn keep(gate: &mut Gate, pack: &str, name: &str, bytes: &[u8], ms: u64) -> BlobHash {
    let output = done(ask(
        gate,
        &format!("keep {name} in {pack}"),
        pack,
        "keep",
        Ask {
            bytes: bytes.to_vec(),
            ..named(name)
        },
        ms,
    ))
    .0;
    assert_eq!(output, BlobHash::of(bytes).0, "the answer is the hash");
    BlobHash::of(bytes)
}

pub(super) fn files_under(dir: &std::path::Path) -> Vec<(String, Vec<u8>)> {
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

pub(super) fn kept_on_disk(dir: &tempfile::TempDir, bytes: &[u8]) -> bool {
    files_under(&dir.path().join("vault"))
        .iter()
        .any(|(name, _)| name.starts_with(&BlobHash::of(bytes).to_hex()))
}

use crate::g1::kept::holds;

#[test]
fn g3_a_reader_whose_view_hides_the_row_is_refused_as_for_a_row_that_does_not_exist() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    let bytes = b"for the shelf alone".repeat(20);
    let hash = keep(&mut gate, "shelf", "page", &bytes, 2_000);
    let other = keep(
        &mut gate,
        "shelf",
        "other",
        b"other bytes of the shelf",
        2_050,
    );
    let hidden = refused(ask(
        &mut gate,
        "another pack's row",
        "bin",
        "read",
        Ask {
            hash: Some(hash),
            of: Some("shelf".into()),
            len: 4,
            ..named("page")
        },
        2_100,
    ));
    let absent = refused(ask(
        &mut gate,
        "no such row",
        "bin",
        "read",
        Ask {
            hash: Some(hash),
            of: Some("shelf".into()),
            len: 4,
            ..named("never written")
        },
        2_200,
    ));
    assert_eq!(hidden.word, super::words::NO_SUCH_LARGE_BYTES, "{hidden}");
    assert_eq!(
        (hidden.word.clone(), hidden.why.clone()),
        (absent.word, absent.why),
        "the hidden row and the row that is not there are told alike"
    );
    let not_its_bytes = refused(ask(
        &mut gate,
        "bytes of another row",
        "shelf",
        "read",
        Ask {
            hash: Some(other),
            len: 4,
            ..named("page")
        },
        2_300,
    ));
    assert_eq!(
        (not_its_bytes.word, not_its_bytes.why),
        (hidden.word, hidden.why),
        "a row that does not use those bytes is told alike"
    );
}

#[test]
fn g3_the_bytes_are_in_no_receipt_no_row_and_no_kept_answer() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    let bytes: Vec<u8> = b"the words of a private letter, page "
        .iter()
        .copied()
        .cycle()
        .take(4_000)
        .collect();
    keep(&mut gate, "shelf", "letter", &bytes, 2_000);
    let read = ask(
        &mut gate,
        "read once",
        "shelf",
        "read",
        Ask {
            len: 64,
            ..named("letter")
        },
        2_100,
    );
    assert_eq!(done(read).0, &bytes[..64]);
    gate.tick(at(2_200), TickBudget::default());
    let marker = &bytes[..24];
    let snapshot = gate.store.snapshot();
    let in_a_row: Vec<Name> = core_rows::store::WholeView::raw_rows(&snapshot)
        .filter(|(_, row)| holds(&row.body, marker))
        .map(|(key, _)| key.table.clone())
        .collect();
    assert!(
        in_a_row.is_empty(),
        "a row holds a stretch of the bytes: {in_a_row:?}"
    );
    drop(snapshot);
    drop(gate);
    let in_a_file: Vec<String> = files_under(&dir.path().join("vault"))
        .into_iter()
        .filter(|(_, body)| holds(body, marker))
        .map(|(name, _)| name)
        .collect();
    assert!(
        in_a_file.is_empty(),
        "a file of the vault's folder holds a stretch of the bytes in the clear: {in_a_file:?}"
    );
}
