//! Large files in a test's vault (objective 52, the move): a small pack that files bytes as a LARGE FILE of one row
//! and opens them again ([`filing`], [`Vault::file`], [`Vault::open_file`]), how the open vault's Store keeps such
//! a file and what it reads of it ([`Vault::file_kept`], [`Vault::file_bytes`]), a tick whose budget cuts the
//! mover's pass ([`Vault::tick_of_steps`]), what lies in the closed vault's folder, opened with its key and unpacked
//! ([`Vault::folder_seen`], [`Machine::folder_seen`]), and the Store of the closed vault with its write handle, on
//! files that stop it after a named step ([`Machine::closed_store_writing`]).

use crate::{
    FORMAT_STAMP, Machine, NO_STARTED_PROCESS_RUNS, Vault, keystore_again,
    once_a_started_copy_lets_go,
};
use core_gate::tick::{TickBudget, TickReport};
use core_gate::tier_of::{copies_for, pair_kept};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{
    Batch, BlobHash, ByteRange, Draft, KindDecl, ReaderRule, RowKey, Shape, View,
};
use core_pack_api::tier_of::Pair;
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
    HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version,
};
use core_secret::FileKey;
use core_store::{CopyPair, FolderFiles, StepFiles, Store, Unpacked, WriteHandle};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::{Arc, PoisonError};

pub use core_store::StopAfter;

pub const PACK: Name = Name::new("filing");
/// Files bytes as the large file of one row ([`Put`], answers [`Filed`]).
pub const PUT: Name = Name::new("filing.put");
/// Opens a file by its name: its bytes.
pub const READ: Name = Name::new("filing.read");
pub const KIND_FILE: Name = Name::new("filing.file");
pub const TABLE_FILE: Name = Name::new("filing.file");
const EFFECT_FILE_ROWS: Name = Name::new("filing.file_rows");

/// The arguments of [`PUT`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Put {
    pub name: String,
    pub bytes: Vec<u8>,
}

/// A file's row: the hash of its large bytes, and their length.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Filed {
    pub hash: BlobHash,
    pub bytes: u64,
}

/// The key of the row of the file `name`.
pub fn file_key(name: &str) -> RowKey {
    RowKey::new(TABLE_FILE, name.as_bytes().to_vec())
}

/// The pack's body.
pub struct FilingPack(Declaration);

/// The declaration and the body of the pack: hand both to `Build::with_pack`, and the declaration to
/// `Vault::install`.
pub fn filing() -> (Declaration, FilingPack) {
    let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![
        KindDecl::new(KIND_FILE, TABLE_FILE, Shape::Table).read_by(ReaderRule::AnyoneInThePlace),
    ];
    d.effects = vec![EffectDecl {
        name: EFFECT_FILE_ROWS,
        guarded: false,
    }];
    d.verbs = vec![
        VerbDecl::write(
            PUT,
            Name::new("filing.put_args"),
            Name::new("filing.filed"),
            Name::new("checkin.class.reversible_work"),
            Undo::Unstated,
            &[EFFECT_FILE_ROWS],
        ),
        VerbDecl::read(
            READ,
            Name::new("filing.read_args"),
            Name::new("filing.bytes"),
        ),
    ];
    (d.clone(), FilingPack(d))
}

impl CompiledBody for FilingPack {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let frame: ActInput = postcard::from_bytes(input).expect("the frame of a call");
        if name == &PUT {
            let put: Put = postcard::from_bytes(&frame.args).expect("the arguments of filing.put");
            let key = file_key(&put.name);
            // A name that stands is filed again: the act is given the row before it puts it again, and the row
            // keeps the files it had (a use of large bytes goes only with its row).
            let _stands = view.get(&key);
            // Staged through the contract and bound to the row this batch puts: the bytes go when the row goes.
            let hash = core.stage_blob(&put.bytes)?;
            let filed = Filed {
                hash,
                bytes: put.bytes.len() as u64,
            };
            let batch = Batch::new()
                .put(Draft::of(key.clone(), KIND_FILE, cx.place, &filed))
                .use_blob(key, hash);
            return Ok(Answer {
                output: postcard::to_allocvec(&filed).expect("plain data"),
                batch,
                ..Answer::default()
            });
        }
        let asked: String =
            postcard::from_bytes(&frame.args).expect("the arguments of filing.read");
        let key = file_key(&asked);
        let filed: Filed = view
            .get(&key)
            .and_then(|row| row.read())
            .expect("the file was put");
        let bytes = core.read_blob(
            view,
            &key,
            &filed.hash,
            ByteRange {
                from: 0,
                len: filed.bytes,
            },
        )?;
        Ok(Answer {
            output: postcard::to_allocvec(&bytes).expect("plain data"),
            ..Answer::default()
        })
    }

    fn hook(
        &self,
        _hook: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        _point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

/// The folder of a closed vault's Store, as it lies and as its key opens it.
pub struct FolderSeen {
    /// The names of the files in the folder itself.
    pub names: Vec<String>,
    /// The names of the files in its folder of large bytes as they were staged (`blobs/`).
    pub staged: Vec<String>,
    /// Every sealed piece of the folder, opened and unpacked (`core_store::unpack`).
    pub unpacked: Unpacked,
}

impl FolderSeen {
    /// The bytes on the disk of every copy of a large file: those as they were staged, and the files of pieces
    /// the journal's head names.
    pub fn large_bytes(&self, folder: &Path) -> u64 {
        let staged = self
            .staged
            .iter()
            .map(|name| folder.join("blobs").join(name));
        let staged: u64 = staged
            .map(|file| std::fs::metadata(file).map_or(0, |file| file.len()))
            .sum();
        let pieces = self.unpacked.listed.iter().filter(|file| file.of_large);
        staged + pieces.map(|file| file.bytes).sum::<u64>()
    }

    /// The files of pieces the journal's head names, by name.
    pub fn files_of_pieces(&self) -> Vec<String> {
        let pieces = self.unpacked.listed.iter().filter(|file| file.of_large);
        pieces.map(|file| file.name.clone()).collect()
    }

    /// True when nothing lies in the folder that a write cut short left: no file under a temporary name, and no
    /// file of pages that the journal's head does not name.
    pub fn nothing_left_over(&self) -> bool {
        let temporary = |name: &String| name.ends_with(".tmp");
        self.unpacked.unlisted.is_empty() && !self.names.iter().chain(&self.staged).any(temporary)
    }
}

fn names_in(folder: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    let files = entries
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()));
    let mut names: Vec<String> = files
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

impl Machine {
    /// The file key of the CLOSED vault's Store, found by its folder in the machine's keystore.
    fn store_key(&self) -> Arc<FileKey> {
        let mut keystore = keystore_again(&self.keys());
        let (_, key) = keystore
            .file_key_for_folder(&self.data())
            .expect("the Store's file key, found by the folder");
        Arc::new(key)
    }

    /// The Store of the CLOSED vault WITH ITS WRITE HANDLE, on files that stop it after a named step
    /// ([`StopAfter`]): for what only the Store's own door does (a move cut at a step, the Store's part of an
    /// erase). The host must be closed first, and the two values dropped before it opens again: the folder has one
    /// writer.
    pub fn closed_store_writing(&self) -> (Store, WriteHandle) {
        let _no_started_process_runs = NO_STARTED_PROCESS_RUNS
            .read()
            .unwrap_or_else(PoisonError::into_inner);
        let key = self.store_key();
        let open = || {
            Store::open_on(
                Arc::new(StepFiles::new(&self.data())),
                key.clone(),
                FORMAT_STAMP,
            )
        };
        once_a_started_copy_lets_go(core_store::words::WRITER_LOCKED, open)
            .expect("the Store opens again")
    }

    /// What lies in the folder of the CLOSED vault's Store ([`FolderSeen`]). Nothing is written.
    pub fn folder_seen(&self) -> FolderSeen {
        let _no_started_process_runs = NO_STARTED_PROCESS_RUNS
            .read()
            .unwrap_or_else(PoisonError::into_inner);
        let key = self.store_key();
        let unpacked =
            core_store::unpack(&FolderFiles::new(&self.data()), &key).expect("the folder is read");
        FolderSeen {
            names: names_in(&self.data()),
            staged: names_in(&self.data().join("blobs")),
            unpacked,
        }
    }
}

impl Vault {
    /// The Owner files `bytes` as the large file `name` at `place` (the pack of [`filing`] is installed): the key of
    /// its row, and the hash of its bytes. Filed again under a name that stands, the row keeps the files it had and
    /// uses ONE MORE (a use of large bytes goes only with its row), and [`Vault::open_file`] opens the newest.
    pub fn file(&mut self, name: &str, bytes: &[u8], place: Place) -> (RowKey, BlobHash) {
        let filed: Filed = self.owner(
            PUT,
            &Put {
                name: name.to_owned(),
                bytes: bytes.to_vec(),
            },
            place,
        );
        (file_key(name), filed.hash)
    }

    /// The Owner opens the large file `name` at `place`: its bytes, through the Gate.
    pub fn open_file(&mut self, name: &str, place: Place) -> Vec<u8> {
        self.owner(READ, &name.to_owned(), place)
    }

    /// How the open vault's Store keeps the large bytes `hash`: the pairs of their copies, in the order a read takes
    /// them, and the bytes those copies take in the folder. `None` when no row uses them.
    pub fn file_kept(&mut self, hash: &BlobHash) -> Option<(Vec<Pair>, u64)> {
        let kept = self.host().gate().store.large_kept(hash)?;
        let pairs = kept
            .copies
            .iter()
            .map(|copy| pair_kept(&copy.pair))
            .collect();
        let in_folder = kept
            .copies
            .iter()
            .filter(|copy| copy.pair.place == core_store::CopyPlace::Folder);
        Some((pairs, in_folder.map(|copy| copy.bytes).sum()))
    }

    /// The bytes of the large file `hash` as the open vault's Store reads them, by its door for large bytes, which
    /// marks no use: any file of a row, where [`Vault::open_file`] opens the one its row names. `None` when no row
    /// uses them.
    pub fn file_bytes(&mut self, hash: &BlobHash) -> Option<Vec<u8>> {
        let read = self.host().gate().store.blob(hash);
        read.expect("the Store reads the large bytes")
    }

    /// One tick `ms` after now that may take `steps` steps of its budget and no more: with one step the mover's
    /// pass is cut after the first file it moves. No act of it may be refused.
    pub fn tick_of_steps(&mut self, ms: u64, steps: usize) -> TickReport {
        self.machine.later(ms);
        let report = self.host().tick(TickBudget { max_steps: steps });
        assert!(report.refused.is_empty(), "{:?}", report.refused);
        report
    }

    /// Why the mover's last ask of the port `store.tier_of` moved nothing, when it was refused.
    pub fn tiers_last_refused(&mut self) -> Option<Refusal> {
        self.host().gate().tiers_last_refused().cloned()
    }

    /// What lies in the folder of the vault's Store ([`FolderSeen`]). The vault is closed for the look and opened
    /// again.
    pub fn folder_seen(&mut self) -> FolderSeen {
        self.close();
        let seen = self.machine.folder_seen();
        self.reopen();
        seen
    }
}

/// The copies the Store keeps for the pairs of a tier, as the mover hands them to it.
pub fn copies(pairs: &[Pair]) -> Vec<CopyPair> {
    copies_for(pairs).expect("pairs the Store keeps copies as")
}
