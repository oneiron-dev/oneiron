//! A plain read's commit waits for the disk (row read-receipts-reach-disk-as-one-group): on the journal, the receipts
//! of plain reads reach the disk in the one sync of the next record that must be durable, and a read that is recorded
//! (`VerbDecl::logged_in`) syncs before its answer. The bench of `bench`, on a journal in a folder whose syncs are
//! counted.

use super::*;
use core_store::{FolderFiles, StoreFiles};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};

const LEDGER: Name = Name::new("ledger");
const LOOK: Name = Name::new("ledger.look");
const READ_LOG: Name = Name::new("ledger.read_log");
const FORM: Name = Name::new("ledger.form");

/// A pack with one read that is recorded.
fn ledger() -> Declaration {
    let mut d = Declaration::new(LEDGER, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(READ_LOG, READ_LOG, Shape::Table)];
    d.verbs = vec![VerbDecl::read(LOOK, FORM, FORM).logged_in(READ_LOG)];
    d
}

/// The compiled body of `ledger`: its read answers and writes nothing.
struct LedgerBody;

impl CompiledBody for LedgerBody {
    fn pin(&self) -> Pin {
        ledger().pin()
    }
    fn call(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &[u8],
        _: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        Ok(Answer {
            output: b"looked".to_vec(),
            ..Answer::default()
        })
    }
    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(vec![HookOutcome::Continue])
    }
}

/// The files of a store in a folder, counting the syncs of a file (a commit's journal sync is one).
struct CountedFlushes {
    folder: FolderFiles,
    flushes: Arc<AtomicUsize>,
}

impl StoreFiles for CountedFlushes {
    fn read(&self, name: &str) -> std::io::Result<Option<Vec<u8>>> {
        self.folder.read(name)
    }
    fn exists(&self, name: &str) -> std::io::Result<bool> {
        self.folder.exists(name)
    }
    fn list(&self, under: &str) -> std::io::Result<Vec<String>> {
        self.folder.list(under)
    }
    fn make_folder(&self, under: &str) -> std::io::Result<()> {
        self.folder.make_folder(under)
    }
    fn write_new(&self, name: &str, bytes: &[u8]) -> std::io::Result<()> {
        self.folder.write_new(name, bytes)
    }
    fn append(&self, name: &str, bytes: &[u8]) -> std::io::Result<()> {
        self.folder.append(name, bytes)
    }
    fn flush(&self, name: &str) -> std::io::Result<()> {
        self.flushes.fetch_add(1, Ordering::SeqCst);
        self.folder.flush(name)
    }
    fn cut(&self, name: &str, len: u64) -> std::io::Result<()> {
        self.folder.cut(name, len)
    }
    fn rename(&self, from: &str, to: &str) -> std::io::Result<()> {
        self.folder.rename(from, to)
    }
    fn remove(&self, name: &str) -> std::io::Result<()> {
        self.folder.remove(name)
    }
    fn flush_folder(&self, under: &str) -> std::io::Result<()> {
        self.folder.flush_folder(under)
    }
    fn list_folders(&self, under: &str) -> std::io::Result<Vec<String>> {
        self.folder.list_folders(under)
    }
    fn remove_tree(&self, under: &str) -> std::io::Result<()> {
        self.folder.remove_tree(under)
    }
    fn read_beneath(&self, under: &str, name: &Path) -> std::io::Result<Option<Vec<u8>>> {
        self.folder.read_beneath(under, name)
    }
    fn size(&self, name: &str) -> std::io::Result<Option<u64>> {
        self.folder.size(name)
    }
    fn walk_beneath(&self, under: &str) -> std::io::Result<Vec<std::path::PathBuf>> {
        self.folder.walk_beneath(under)
    }
    fn lock_writer(&self) -> Result<Box<dyn Send + Sync>, Refusal> {
        self.folder.lock_writer()
    }
    fn folder(&self) -> Option<&Path> {
        self.folder.folder()
    }
}

/// The vault of [`bench`], with `ledger` besides, on the journal in `dir`: `flushes` counts its syncs.
fn journal_bench(dir: &Path, flushes: &Arc<AtomicUsize>) -> Gate {
    let core_verbs = crate::core_body::all();
    let decls: Vec<VerbDecl> = core_verbs.iter().map(|v| v.decl.clone()).collect();
    let core = merged_core(&decls);
    let compiled = vec![notes(), other(), ledger()];
    let tables = crate::tables::put_together(&core, &compiled)
        .expect("the core and the test packs put together");
    let files = CountedFlushes {
        folder: FolderFiles::new(dir),
        flushes: flushes.clone(),
    };
    let (store, mut w) = Store::open_on(
        Arc::new(files),
        core_secret::FileKey::generate(),
        "read group bench",
    )
    .expect("the journal opens");
    w.set_kinds(&tables.kinds)
        .expect("the kinds are handed to the Store");
    let copy = CopyState {
        storage: id("copy"),
        joined: true,
    };

    apply(
        &mut w,
        Batch::new().put(core_rows::store::storage_id_draft(copy.storage, world())),
    );
    apply(
        &mut w,
        core_pack::first_commit(&core, world()).expect("the core's catalogue row"),
    );
    apply(&mut w, core_setting::first_commit(&tables.keys));
    apply(
        &mut w,
        first_person(ann(), PersonKind::Human, "ann", world()),
    );
    let people = part_from_rows(&store.snapshot());
    let (_, grants) = core_grant::rows::first_commit(
        ann(),
        Vec::new(),
        [1; 32],
        &core_vault::log::log_place(),
        id("receipt one"),
        &people,
    )
    .expect("the first Grants");
    apply(&mut w, grants);
    for decl in &compiled[..] {
        install_active(&store, &mut w, decl);
    }

    let bodies: Vec<Arc<dyn CompiledBody + Send + Sync>> =
        vec![Arc::new(NotesBody), Arc::new(LedgerBody)];
    let verbs = build_verb_table(&tables, &core_verbs, &bodies, &store.snapshot())
        .expect("the table of verbs");
    let snapshot = store.snapshot();
    let cx = FoldContext {
        tables: &tables,
        times: at(10),
        machine: id("machine"),
        copy: &copy,
    };
    let folded = Folded::from_rows(&snapshot, &cx).expect("no root: the parts from rows");
    let mut gate = Gate::from_parts(
        store,
        w,
        core_secret::Keystore::in_memory(),
        folded,
        Arc::new(tables),
        Arc::new(verbs),
        id("machine"),
        copy,
        Ports::default(),
    );
    gate.bodies = bodies;
    gate.compiled = compiled;
    gate
}

#[test]
fn plain_reads_wait_for_one_sync_and_a_logged_read_syncs_before_reply() {
    let dir = tempfile::tempdir().expect("a folder");
    let flushes = Arc::new(AtomicUsize::new(0));
    let mut gate = journal_bench(dir.path(), &flushes);
    flushes.store(0, Ordering::SeqCst);
    let synced = || flushes.load(Ordering::SeqCst);
    let before = gate.seq();

    // Two plain reads: answered, each with its receipt in the vault, and no sync.
    let list = |call: &str| req(call, NOTES_LIST, ActInput::default().encode(), None);
    let (_, first) = done(gate.call(list("list one"), at(30)));
    let (_, second) = done(gate.call(list("list two"), at(31)));
    assert_eq!(synced(), 0, "two plain reads wait for the disk");
    assert_eq!(
        (gate.seq(), gate.durable_seq()),
        (before + 2, before),
        "both commits are published, neither is on the disk"
    );
    let ids: Vec<_> = receipts(&gate)
        .into_iter()
        .map(|receipt| receipt.id)
        .collect();
    assert!(
        ids.contains(&first.id) && ids.contains(&second.id),
        "each read's receipt is in the vault at its answer"
    );

    // The next write takes them to the disk with its own commit: one sync.
    done(gate.call(
        req("write", NOTES_WRITE, text_frame("a note"), None),
        at(32),
    ));
    assert_eq!(
        synced(),
        1,
        "the write and the two reads before it: one sync"
    );
    assert_eq!(
        gate.durable_seq(),
        gate.seq(),
        "every commit is on the disk"
    );

    // A read that is recorded leaves its row of who read besides its receipt: its commit syncs before its answer.
    flushes.store(0, Ordering::SeqCst);
    let answer = gate.call(
        req("look", LOOK, args_frame(&"what".to_string()), None),
        at(33),
    );
    assert_eq!(
        synced(),
        1,
        "a read that is recorded syncs before its answer"
    );
    assert_eq!(gate.durable_seq(), gate.seq());
    let (output, _) = done(answer);
    assert_eq!(output, b"looked");
}
