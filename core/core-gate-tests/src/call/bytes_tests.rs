//! Need G3, the doors of "large bytes in a body's hands": each through a rooted vault in a temporary folder, by
//! `open`, `call` and `tick` only. The packs are installed by `pack.install` and brought into force by the tick's own
//! test run; their Grants come with the install. Nothing here stages a byte, writes a row or lifts a bound by hand.
//!
//! Two small packs with one body, `shelf` and `bin`. Each keeps files: a row of its own kind, keyed by the file's
//! name, that holds the hash and the length, and uses the bytes.

use crate::g1::{at, call, call_framed, done, refused};
use crate::open::{OpenArgs, Start, StoreAt, vault_place};
use crate::tick::TickBudget;
use crate::types::{CallAnswer, Ports, Times};
use crate::Gate;
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version};
use core_rows::scope::Place;
use core_rows::store::{Batch, BlobHash, ByteRange, Draft, KindDecl, RowKey, Shape, View};
use core_secret::Keystore;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// What every verb of the two packs is handed: a file's name, bytes, a hash and a stretch; each verb reads its part.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) struct Ask {
    pub(crate) name: String,
    pub(crate) bytes: Vec<u8>,
    pub(crate) hash: Option<BlobHash>,
    /// The pack whose table the row is in, when it is not the pack that is called.
    pub(crate) of: Option<String>,
    pub(crate) from: u64,
    pub(crate) len: u64,
}

pub(crate) fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("test.gate.bytes"), &[b"home world"]))
}

fn of(pack: &str, item: &str) -> Name {
    Name::parse(&format!("{pack}.{item}")).expect("a name of a test pack")
}

pub(crate) fn keeper(pack: &'static str) -> Declaration {
    let mut d = Declaration::new(Name::new(pack), Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    // A plain table of its own, and a kind of record that Memory keeps (so the Owner can erase one).
    d.kinds = vec![KindDecl::new(of(pack, "file"), of(pack, "file"), Shape::Table), scan_kind(pack)];
    d.grant_asked.powers.insert(core_decls::grant::powers::READ);
    d.grant_asked.powers.insert(core_decls::grant::powers::WORK);
    // Its body may call this verb of its own (`staged_on_disk_tests`).
    d.grant_asked.powers.insert(of(pack, "stage_and_refuse"));
    d.grant_asked.powers.insert(of(pack, "drop"));
    d.grant_asked.powers.insert(of(pack, "keep"));
    d.grant_asked.powers.insert(of(pack, "draw_and_refuse"));
    d.effects = vec![EffectDecl { name: of(pack, "keep"), guarded: false }];
    let form = of(pack, "form");
    let work = |item: &str| VerbDecl::write(of(pack, item), form.clone(), form.clone(), core_checkin::classes::REVERSIBLE_WORK, Undo::ByVerb { verb: of(pack, item) }, &[of(pack, "keep")]);
    d.verbs = vec![work("keep"), work("stage_only"), work("stage_and_refuse"), work("claim"), work("use_elsewhere"), work("drop"), work("replace"), work("keep_scan"), work("keep_by_core"), work("echo"), work("draw_and_refuse"), work("draw_inside"), work("copy_scan"), work("keep_parts"), work("move"), work("keep_through"), VerbDecl::read(of(pack, "read_scan"), form.clone(), form.clone()), VerbDecl::read(of(pack, "read"), form.clone(), form.clone())];
    d
}

fn scan_kind(pack: &str) -> KindDecl {
    KindDecl::new(of(pack, "scan"), core_rows::memory::TABLE_RECORD, Shape::Record)
}

/// The key of the record a pack keeps for the scan of this name.
pub(crate) fn scan_key(pack: &str, name: &str) -> RowKey {
    RowKey::by_id(core_rows::memory::TABLE_RECORD, core_memory::record_id(&of(pack, "scan"), name.as_bytes()).0)
}

pub(crate) struct Keeper(pub(crate) &'static str);

impl CompiledBody for Keeper {
    fn pin(&self) -> Pin {
        keeper(self.0).pin()
    }
    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let bad = || Refusal::new(Name::new("shelf.bad_input"), "no ask");
        let frame: ActInput = postcard::from_bytes(input).map_err(|_| bad())?;
        let ask: Ask = postcard::from_bytes(&frame.args).map_err(|_| bad())?;
        let table = of(ask.of.as_deref().unwrap_or(self.0), "file");
        let key = RowKey::new(table.clone(), ask.name.clone().into_bytes());
        let file = |hash: BlobHash| Draft::of(key.clone(), of(self.0, "file"), cx.place, &(hash, ask.bytes.len() as u64));
        let item = name.as_str().rsplit('.').next().unwrap_or_default();
        match item {
            // The file's row holds the hash and the length, and uses the bytes; the answer is the hash, never the bytes.
            "keep" => {
                let hash = core.stage_blob(&ask.bytes)?;
                Ok(Answer { output: hash.0.to_vec(), batch: Batch::new().put(file(hash)).use_blob(key, hash), ..Answer::default() })
            }
            // `from` parts of `len` bytes each, made here one at a time, staged, and all bound to the file's row.
            "keep_parts" => {
                let mut batch = Batch::new().put(file(BlobHash::of(b"")));
                for n in 0..ask.from {
                    batch = batch.use_blob(key.clone(), core.stage_blob(&vec![n as u8; usize::try_from(ask.len).map_err(|_| bad())?])?);
                }
                Ok(Answer { batch, ..Answer::default() })
            }
            // Staged, and no row of the batch uses them.
            "stage_only" => {
                let hash = core.stage_blob(&ask.bytes)?;
                Ok(Answer { batch: Batch::new().put(file(hash)), ..Answer::default() })
            }
            "stage_and_refuse" => {
                core.stage_blob(&ask.bytes)?;
                Err(Refusal::new(Name::new("shelf.changed_its_mind"), "the body staged bytes and refused"))
            }
            // A use of bytes this act never staged: the hash alone, of bytes another row keeps.
            "claim" => {
                let hash = ask.hash.ok_or_else(bad)?;
                Ok(Answer { batch: Batch::new().put(file(hash)).use_blob(key, hash), ..Answer::default() })
            }
            // Staged here, and bound to a row this batch does not put.
            "use_elsewhere" => {
                let hash = core.stage_blob(&ask.bytes)?;
                Ok(Answer { batch: Batch::new().use_blob(key, hash), ..Answer::default() })
            }
            // A record Memory keeps, with the bytes bound to it: put by Memory's own move, through the contract.
            "keep_scan" => {
                use core_rows::memory::{NewRecord, RecordId, Source, WriteContext, Writer, WriterClass};
                let hash = core.stage_blob(&ask.bytes)?;
                let new = NewRecord { place: cx.place, text: format!("the scan {}", ask.name), fields: Default::default(), source: Source::UserStated, level: core_rows::scope::level::PRIVATE, written_from: Vec::new(), origin: ask.name.clone().into_bytes() };
                let writer = WriteContext { writer: Writer { id: cx.actor.id, class: WriterClass::Human }, at: cx.at };
                let (RecordId(record), put) = core.memory().put_record(view, &scan_kind(self.0), &writer, new)?;
                Ok(Answer { batch: put.use_blob(RowKey::by_id(core_rows::memory::TABLE_RECORD, record), hash), ..Answer::default() })
            }
            // A record put by the core's own write verb `memory.put_record`, which the body calls (`call_verb`); its
            // text is the name, whole, and its origin the name backwards (Memory makes no id from a record's text).
            "keep_by_core" => {
                use crate::core_body::part_a::memory::PutRecordInput;
                let args = PutRecordInput { kind: of(self.0, "scan"), text: ask.name.clone(), fields: Default::default(), source: core_rows::memory::Source::UserStated, level: core_rows::scope::level::PRIVATE, written_from: Vec::new(), origin: ask.name.bytes().rev().collect() };
                let frame = ActInput { place: Some(cx.place), args: postcard::to_allocvec(&args).map_err(|_| bad())?, ..ActInput::default() };
                match core.call_verb(&Name::new("memory.put_record"), &frame.encode()) {
                    core_pack_api::InnerCall::Refused(refusal) => Err(refusal),
                    core_pack_api::InnerCall::Done(_) => Ok(Answer::default()),
                    other => Err(Refusal::new(Name::new("shelf.inner_not_done"), format!("{other:?}"))),
                }
            }
            // Calls `draw_and_refuse` of its own pack and ends with its refusal (the door of the seed an inner act keeps).
            "draw_inside" => match core.call_verb(&of(self.0, "draw_and_refuse"), input) {
                core_pack_api::InnerCall::Refused(refusal) => Err(refusal),
                other => Err(Refusal::new(Name::new("shelf.inner_not_refused"), format!("{other:?}"))),
            },
            // Draws the act's random bytes and refuses, naming them (the door of the seed a refusal keeps).
            "draw_and_refuse" => Err(Refusal::new(Name::new("shelf.drawn"), format!("{:?}", core.act_random()?))),
            // A write that answers the name it was handed: the answer of a write verb is a kept one.
            "echo" => Ok(Answer { output: ask.name.clone().into_bytes(), ..Answer::default() }),
            // A WRITE verb that answers a stretch of the bytes it read: the answer of a write verb is a kept one.
            "copy_scan" => {
                let hash = ask.hash.ok_or_else(bad)?;
                core.read_blob(view, &scan_key(self.0, &ask.name), &hash, ByteRange { from: ask.from, len: ask.len }).map(|output| Answer { output, ..Answer::default() })
            }
            "read_scan" => {
                let hash = ask.hash.ok_or_else(bad)?;
                core.read_blob(view, &scan_key(ask.of.as_deref().unwrap_or(self.0), &ask.name), &hash, ByteRange { from: ask.from, len: ask.len }).map(|output| Answer { output, ..Answer::default() })
            }
            "drop" => Ok(Answer { batch: Batch::new().delete(key), ..Answer::default() }),
            // New bytes for a file that stands: the row is deleted and put again in ONE batch, with its new use.
            "replace" => {
                let hash = core.stage_blob(&ask.bytes)?;
                Ok(Answer { batch: Batch::new().delete(key.clone()).put(file(hash)).use_blob(key, hash), ..Answer::default() })
            }
            // A stretch of the bytes the row uses; the hash is the caller's, or the one the row holds.
            _ => {
                let held = view.get(&key).and_then(|row| row.read::<(BlobHash, u64)>()).map(|(hash, _)| hash);
                let hash = ask.hash.or(held).unwrap_or(BlobHash::of(b"no such bytes"));
                core.read_blob(view, &key, &hash, ByteRange { from: ask.from, len: ask.len }).map(|output| Answer { output, ..Answer::default() })
            }
        }
    }
    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

fn open(dir: &tempfile::TempDir, t: Times) -> Gate {
    open_with(dir, t, vec![Arc::new(Keeper("shelf")), Arc::new(Keeper("bin"))])
}

/// The vault of [`open`], with other bodies for the two packs.
pub(crate) fn open_with(dir: &tempfile::TempDir, t: Times, bodies: Vec<Arc<dyn CompiledBody + Send + Sync>>) -> Gate {
    let args = OpenArgs {
        store: StoreAt::Folder(dir.path().join("vault")),
        keystore: Keystore::open(&dir.path().join("keys")).expect("the keystore opens"),
        compiled: vec![keeper("shelf"), keeper("bin")],
        bodies,
        ports: Ports::default(),
        start: Start::OwnersKey,
        first_person: "Owner".to_string(),
        times: t,
    };
    let gate = Gate::open(args).unwrap_or_else(|r| panic!("the vault opens: {r}"));
    assert!(gate.folded.rooted, "the vault is rooted");
    gate
}

pub(crate) fn installed(dir: &tempfile::TempDir) -> Gate {
    install(open(dir, at(1_000)))
}

/// Installs the two packs in `gate` and brings them into force by the tick's own test run.
pub(crate) fn install(mut gate: Gate) -> Gate {
    for (n, decl) in [keeper("shelf"), keeper("bin")].into_iter().enumerate() {
        let frame = ActInput { args: decl.encode(), ..ActInput::default() };
        done(call_framed(&mut gate, &format!("install {}", decl.name), &Name::new("pack.install"), frame, vault_place(), at(1_100 + n as u64)));
    }
    let report = gate.tick(at(1_150), TickBudget::default());
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    gate
}

/// One call by the Owner of a verb of a pack; the call's name is its id.
pub(crate) fn ask(gate: &mut Gate, id: &str, pack: &str, item: &str, ask: Ask, ms: u64) -> CallAnswer {
    call(gate, id, of(pack, item).as_str(), &ask, home(), at(ms))
}

pub(crate) fn named(name: &str) -> Ask {
    Ask { name: name.into(), ..Ask::default() }
}

fn keep(gate: &mut Gate, pack: &str, name: &str, bytes: &[u8], ms: u64) -> BlobHash {
    let output = done(ask(gate, &format!("keep {name} in {pack}"), pack, "keep", Ask { bytes: bytes.to_vec(), ..named(name) }, ms)).0;
    assert_eq!(output, BlobHash::of(bytes).0, "the answer is the hash");
    BlobHash::of(bytes)
}

fn stretch(gate: &mut Gate, id: &str, pack: &str, name: &str, from: u64, len: u64, ms: u64) -> CallAnswer {
    ask(gate, id, pack, "read", Ask { from, len, ..named(name) }, ms)
}

/// Every file under the vault's folder: its name and its bytes.
pub(crate) fn files_under(dir: &std::path::Path) -> Vec<(String, Vec<u8>)> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(dir).expect("a folder of the vault").flatten() {
        let path = entry.path();
        if path.is_dir() {
            found.extend(files_under(&path));
        } else {
            found.push((entry.file_name().to_string_lossy().to_string(), std::fs::read(&path).unwrap_or_default()));
        }
    }
    found
}

/// True when a file of the vault's folder is the Store's file of these bytes (it is named by their hash).
pub(crate) fn kept_on_disk(dir: &tempfile::TempDir, bytes: &[u8]) -> bool {
    files_under(&dir.path().join("vault")).iter().any(|(name, _)| name.starts_with(&BlobHash::of(bytes).to_hex()))
}

use crate::g1::kept::holds;

/// Bytes that are staged and used are read back by range, also after a close and a reopen. A stretch that ends past
/// the end is refused; so is a row that does not exist.
#[test]
fn g3_staged_and_used_bytes_are_read_back_by_range_after_close_and_reopen() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    let page: Vec<u8> = (0..5_000u32).flat_map(|n| n.to_le_bytes()).collect();
    let hash = keep(&mut gate, "shelf", "page", &page, 2_000);
    assert_eq!(gate.store.blob_uses(&hash), 1, "one row uses the bytes");
    assert_eq!(done(stretch(&mut gate, "a stretch", "shelf", "page", 100, 40, 2_100)).0, page[100..140]);
    drop(gate);
    let mut gate = open(&dir, at(3_000));
    assert_eq!(done(stretch(&mut gate, "after the reopen", "shelf", "page", 19_990, 10, 3_100)).0, page[19_990..], "the last ten bytes");
    assert_eq!(done(stretch(&mut gate, "all of it", "shelf", "page", 0, 20_000, 3_200)).0, page);
    let past = refused(stretch(&mut gate, "past the end", "shelf", "page", 19_990, 11, 3_300));
    assert_eq!(past.word, super::words::RANGE_PAST_THE_END, "{past}");
    let huge = refused(stretch(&mut gate, "a stretch no memory holds", "shelf", "page", 1, u64::MAX, 3_400));
    assert_eq!(huge.word, super::words::RANGE_PAST_THE_END, "{huge}");
}

/// Staged bytes that no row of the act's batch uses are gone after the act, and so are the bytes of an act that
/// refused, of a use of a row the batch does not put, and of a use of bytes the act never staged: no file of them
/// is in the Store's folder and no use is counted.
#[test]
fn g3_staged_bytes_that_no_row_uses_leave_nothing_after_the_act() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    let bytes = b"bytes that were staged and never used".repeat(40);
    done(ask(&mut gate, "staged only", "shelf", "stage_only", Ask { bytes: bytes.clone(), ..named("unused") }, 2_000));
    let changed = refused(ask(&mut gate, "staged and refused", "shelf", "stage_and_refuse", Ask { bytes: bytes.clone(), ..named("refused") }, 2_100));
    assert_eq!(changed.word, Name::new("shelf.changed_its_mind"));
    let elsewhere = refused(ask(&mut gate, "a row not put", "shelf", "use_elsewhere", Ask { bytes: bytes.clone(), ..named("nowhere") }, 2_200));
    assert_eq!(elsewhere.word, super::words::LARGE_BYTES_USE_REFUSED, "{elsewhere}");
    assert!(gate.store.blobs_in_use().is_empty(), "no use is counted");
    assert!(!kept_on_disk(&dir, &bytes), "no file of the staged bytes is in the Store's folder");

    // The hash alone opens nothing: `bin` names the hash of bytes a row of `shelf` keeps, which it never held.
    let hash = keep(&mut gate, "shelf", "kept", &bytes, 3_000);
    let claimed = refused(ask(&mut gate, "by the hash alone", "bin", "claim", Ask { hash: Some(hash), ..named("mine now") }, 3_100));
    assert_eq!(claimed.word, super::words::LARGE_BYTES_USE_REFUSED, "{claimed}");
    assert_eq!(gate.store.blob_uses(&hash), 1, "the one row that staged them uses them");
}

/// A reader whose view hides the row is refused with the same word, and the same sentence, as for a row that does
/// not exist; and so is a row that does not use the bytes named. `bin` asks for the bytes of a row of `shelf` by
/// its key and its hash: its view gives no row of another pack.
#[test]
fn g3_a_reader_whose_view_hides_the_row_is_refused_as_for_a_row_that_does_not_exist() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    let bytes = b"for the shelf alone".repeat(20);
    let hash = keep(&mut gate, "shelf", "page", &bytes, 2_000);
    let other = keep(&mut gate, "shelf", "other", b"other bytes of the shelf", 2_050);
    let hidden = refused(ask(&mut gate, "another pack's row", "bin", "read", Ask { hash: Some(hash), of: Some("shelf".into()), len: 4, ..named("page") }, 2_100));
    let absent = refused(ask(&mut gate, "no such row", "bin", "read", Ask { hash: Some(hash), of: Some("shelf".into()), len: 4, ..named("never written") }, 2_200));
    assert_eq!(hidden.word, super::words::NO_SUCH_LARGE_BYTES, "{hidden}");
    assert_eq!((hidden.word.clone(), hidden.why.clone()), (absent.word, absent.why), "the hidden row and the row that is not there are told alike");
    let not_its_bytes = refused(ask(&mut gate, "bytes of another row", "shelf", "read", Ask { hash: Some(other), len: 4, ..named("page") }, 2_300));
    assert_eq!((not_its_bytes.word, not_its_bytes.why), (hidden.word, hidden.why), "a row that does not use those bytes is told alike");
}

/// The bytes go with the LAST row that uses them. Two rows, of two packs, use the same bytes; neither learns of the
/// other. The delete of one leaves the bytes, readable through the other; the delete of the last leaves no file of
/// them in the Store's folder, also after a close and a reopen.
#[test]
fn g3_the_bytes_go_with_the_last_row_that_uses_them() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    let bytes = b"one scanned page, kept by two packs".repeat(30);
    let hash = keep(&mut gate, "shelf", "page", &bytes, 2_000);
    assert_eq!(keep(&mut gate, "bin", "copy", &bytes, 2_100), hash);
    assert_eq!(gate.store.blob_uses(&hash), 2, "two rows, one copy of the bytes");
    assert!(kept_on_disk(&dir, &bytes));

    done(ask(&mut gate, "the shelf drops its file", "shelf", "drop", named("page"), 3_000));
    assert_eq!(done(stretch(&mut gate, "the other row still reads", "bin", "copy", 0, 9, 3_100)).0, bytes[..9]);
    assert!(kept_on_disk(&dir, &bytes), "the bytes survive the delete of one of two rows");
    let gone = refused(stretch(&mut gate, "the dropped row", "shelf", "page", 0, 9, 3_200));
    assert_eq!(gone.word, super::words::NO_SUCH_LARGE_BYTES);

    done(ask(&mut gate, "the bin drops its file", "bin", "drop", named("copy"), 4_000));
    assert_eq!(gate.store.blob_uses(&hash), 0);
    assert!(!kept_on_disk(&dir, &bytes), "no file of the bytes is left after the commit that dropped the last use");
    drop(gate);
    let gate = open(&dir, at(5_000));
    assert!(gate.store.blobs_in_use().is_empty() && !kept_on_disk(&dir, &bytes), "nor after a close and a reopen");
}

/// One byte over the bound is refused, and the refusal names the Setting that would let it through. The Owner sets
/// the bound on one staging to 1,000 bytes: 1,000 are kept, 1,001 are refused. The bound on an act's sum holds too.
#[test]
fn g3_one_byte_over_the_bound_is_refused_and_the_refusal_names_the_setting() {
    use crate::tables::keys;
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    let bound = |key: Name, bytes: i64| crate::core_body::part_a::setting::SlotValue { key, place: core_setting::SettingPlace::Vault, value: core_decls::setting::Value::Int(bytes) };
    done(call(&mut gate, "one staging", "setting.set", &bound(keys::LARGE_BYTES_ONE_MAX, 1_000), vault_place(), at(1_500)));
    keep(&mut gate, "shelf", "at the bound", &[7u8; 1_000], 2_000);
    let over = refused(ask(&mut gate, "one byte over", "shelf", "keep", Ask { bytes: vec![7u8; 1_001], ..named("over") }, 2_100));
    assert_eq!(over.word, super::words::LARGE_BYTES_OVER_BOUND, "{over}");
    assert!(over.why.contains(keys::LARGE_BYTES_ONE_MAX.as_str()), "the refusal names the Setting: {over}");
    done(call(&mut gate, "an act's sum", "setting.set", &bound(keys::LARGE_BYTES_ACT_MAX, 999), vault_place(), at(2_200)));
    let sum = refused(ask(&mut gate, "over the act's sum", "shelf", "keep", Ask { bytes: vec![8u8; 1_000], ..named("sum") }, 2_300));
    assert!(sum.word == super::words::LARGE_BYTES_OVER_BOUND && sum.why.contains(keys::LARGE_BYTES_ACT_MAX.as_str()), "{sum}");
    assert_eq!(gate.store.blobs_in_use().len(), 1, "only the bytes at the bound were kept");
}

/// The bytes are in no row: not in a receipt, a row of the journal, a measurement or the act's kept answer. Every
/// row of the Store is scanned for a stretch of them, and every file of the vault's folder: the Store's file of the
/// bytes is sealed.
#[test]
fn g3_the_bytes_are_in_no_receipt_no_row_and_no_kept_answer() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    let bytes: Vec<u8> = b"the words of a private letter, page ".iter().copied().cycle().take(4_000).collect();
    keep(&mut gate, "shelf", "letter", &bytes, 2_000);
    done(stretch(&mut gate, "read once", "shelf", "letter", 0, 64, 2_100));
    gate.tick(at(2_200), TickBudget::default());
    let marker = &bytes[..24];
    let snapshot = gate.store.snapshot();
    let in_a_row: Vec<Name> = core_rows::store::WholeView::raw_rows(&snapshot).filter(|(_, row)| holds(&row.body, marker)).map(|(key, _)| key.table.clone()).collect();
    assert!(in_a_row.is_empty(), "a row holds a stretch of the bytes: {in_a_row:?}");
    drop(snapshot);
    drop(gate);
    let in_a_file: Vec<String> = files_under(&dir.path().join("vault")).into_iter().filter(|(_, body)| holds(body, marker)).map(|(name, _)| name).collect();
    assert!(in_a_file.is_empty(), "a file of the vault's folder holds a stretch of the bytes in the clear: {in_a_file:?}");
}

/// A batch drops a use by deleting the row: new bytes for a file that stands are one batch that deletes the row,
/// puts it again and uses the new bytes. The old bytes leave the Store's folder with that commit.
#[test]
fn g3_a_batch_that_puts_a_row_again_with_new_bytes_leaves_no_file_of_the_old() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    let (old, new) = (b"the first draft of the page".repeat(20), b"the page as it was sent".repeat(20));
    keep(&mut gate, "shelf", "page", &old, 2_000);
    done(ask(&mut gate, "new bytes", "shelf", "replace", Ask { bytes: new.clone(), ..named("page") }, 2_100));
    assert_eq!(done(stretch(&mut gate, "the new bytes", "shelf", "page", 0, 8, 2_200)).0, new[..8]);
    assert!(!kept_on_disk(&dir, &old) && kept_on_disk(&dir, &new), "the old bytes left with the commit that put the row again");
    assert_eq!(gate.store.blobs_in_use().len(), 1);
}

/// The ERASE of the row leaves no byte. A pack keeps a record with Memory and binds bytes to it; the Owner erases
/// the record (held for his own confirm, answered by hand, then the tick). The commit that takes the record away
/// drops the last use: no file of the bytes is in the Store's folder, no use is counted, and a read is refused as
/// for a row that was never there; the same after a close and a reopen.
#[test]
fn g3_the_erase_of_the_row_leaves_no_file_of_its_bytes_in_the_stores_folder() {
    use crate::core_body::part_b::checkin::AnswerArgs;
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    let bytes = b"a scan of a passport, kept with Memory".repeat(50);
    let hash = BlobHash::of(&bytes);
    done(ask(&mut gate, "keep a scan", "shelf", "keep_scan", Ask { bytes: bytes.clone(), ..named("passport") }, 2_000));
    let read = |gate: &mut Gate, id: &str, ms: u64| ask(gate, id, "shelf", "read_scan", Ask { hash: Some(hash), len: 16, ..named("passport") }, ms);
    assert_eq!(done(read(&mut gate, "before the erase", 2_100)).0, bytes[..16]);
    assert!(kept_on_disk(&dir, &bytes) && gate.store.blob_uses(&hash) == 1);
    // How one pack hands large bytes to another: by a row the other may read. `bin` holds Memory's read, so its
    // own view gives the record `shelf` keeps, and it reads a stretch by that row's key and the hash.
    let across = ask(&mut gate, "another pack reads the record", "bin", "read_scan", Ask { hash: Some(hash), of: Some("shelf".into()), from: 16, len: 16, ..named("passport") }, 2_200);
    assert_eq!(done(across).0, bytes[16..32], "a pack reads the bytes of a record of another pack that its view gives");

    let CallAnswer::Held { receipt, .. } = call(&mut gate, "erase", "memory.erase", &scan_key("shelf", "passport"), home(), at(3_000)) else { panic!("an erase waits for the Owner's own confirm") };
    let (held, _) = crate::call::read_held(&gate.store.snapshot(), &crate::judge::held_of(receipt.call)).expect("the held erase is a row");
    let go = AnswerArgs { ask: held.ask, reply: core_checkin::Reply::ApproveOnce, proof: core_checkin::ProofKind::ConfirmByHand, effect: held.effect };
    done(call(&mut gate, "go erase", "checkin.answer", &go, vault_place(), at(3_100)));
    for tick in 0..8 {
        gate.tick(at(3_200 + tick), TickBudget::default());
    }
    assert!(gate.store.snapshot().get(&scan_key("shelf", "passport")).is_none(), "the record is erased");
    assert_eq!(gate.store.blob_uses(&hash), 0, "the erase dropped the last use");
    assert!(!kept_on_disk(&dir, &bytes), "a file of the erased row's bytes is still in the Store's folder");
    let after = refused(read(&mut gate, "after the erase", 4_000));
    assert_eq!(after.word, super::words::NO_SUCH_LARGE_BYTES, "{after}");
    drop(gate);
    let gate = open(&dir, at(5_000));
    assert!(gate.store.blobs_in_use().is_empty() && !kept_on_disk(&dir, &bytes), "nor after a close and a reopen");
}

/// The second reading of need G3: bytes do not outlive their erase in a kept answer. A WRITE verb reads a stretch
/// of a record's bytes and answers it; the answer of an act that read large bytes is kept nowhere, so after the
/// record's erase no row of the Store holds the stretch, and a repeat of the same call is not handed it.
#[test]
fn g3_a_write_verb_that_answers_bytes_it_read_keeps_no_answer_past_the_erase() {
    use crate::core_body::part_b::checkin::AnswerArgs;
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    let bytes: Vec<u8> = b"the pages of a will, kept with Memory, page ".iter().copied().cycle().take(3_000).collect();
    let hash = BlobHash::of(&bytes);
    done(ask(&mut gate, "keep a scan", "shelf", "keep_scan", Ask { bytes: bytes.clone(), ..named("will") }, 2_000));
    let copy = |gate: &mut Gate, ms: u64| ask(gate, "a write verb answers the bytes", "shelf", "copy_scan", Ask { hash: Some(hash), len: 64, ..named("will") }, ms);
    assert_eq!(done(copy(&mut gate, 2_100)).0, bytes[..64], "the caller is handed the stretch once");

    let CallAnswer::Held { receipt, .. } = call(&mut gate, "erase", "memory.erase", &scan_key("shelf", "will"), home(), at(3_000)) else { panic!("an erase waits for the Owner's own confirm") };
    let (held, _) = crate::call::read_held(&gate.store.snapshot(), &crate::judge::held_of(receipt.call)).expect("the held erase is a row");
    let go = AnswerArgs { ask: held.ask, reply: core_checkin::Reply::ApproveOnce, proof: core_checkin::ProofKind::ConfirmByHand, effect: held.effect };
    done(call(&mut gate, "go erase", "checkin.answer", &go, vault_place(), at(3_100)));
    for tick in 0..8 {
        gate.tick(at(3_200 + tick), TickBudget::default());
    }
    assert!(gate.store.snapshot().get(&scan_key("shelf", "will")).is_none(), "the record is erased");
    let snapshot = gate.store.snapshot();
    let in_a_row: Vec<Name> = core_rows::store::WholeView::raw_rows(&snapshot).filter(|(_, row)| holds(&row.body, &bytes[..24])).map(|(key, _)| key.table.clone()).collect();
    assert!(in_a_row.is_empty(), "a row holds a stretch of the erased bytes: {in_a_row:?}");
    drop(snapshot);
    assert!(done(copy(&mut gate, 4_000)).0.is_empty(), "the repeat of the applied act is handed no kept bytes");
}
