//! Need G38, the ORDER of a folder's steps as a small machine. Every fault the four earlier passes
//! of folder custody left was one of order (a step after another that the code did not foresee),
//! so this file does not pick sequences: it ENUMERATES every sequence of the steps below up to
//! [`DEPTH`], on one machine with two leases and two source rows, a crash (drop and open again)
//! being one of the steps, and checks after EVERY step the three sentences:
//!
//! (a) bytes of an erased row are never staged, bound or served after its erase is reported done,
//!     and a save of a lease laid from the erased row stages none of its bytes, exact or edited;
//! (b) a lease an erase revoked is never served again (mounted or resumed) until its end;
//! (c) an erase's debt retires (its proof `folder_copies_of` answers empty) only when no tree
//!     can still hold its bytes: every lease live at the erase has ended.
//!
//! The lease `A` (row `area-a`) is laid from the row `X` at `x.txt`; the lease `B` (row
//! `area-b`) from the row `Y` at `y.txt`. A holder that runs may write an exact and an edited
//! copy of `X`'s bytes into its tree (`B`'s holder only while `A`'s tree stands: no isolation
//! between holders on one machine is assumed). A sequence whose step is refused is not
//! extended (the store is where it was), and a state already reached by a shorter sequence is
//! not explored again (the state is the model's and the store's own answers, see [`Run::state`]).
//! What a pass of this machine does NOT cover: a crash inside a step (`tests_folder_crash_points.rs`
//! cuts every write of an erase), and an edited copy a holder of a lease NOT laid from the erased
//! row saves (it is that lease's work: isolation between holders is J5's).

use crate::tests::*;
use crate::tests_folder::{id, lease, open_unflushed, put_op, source};
use crate::*;
use core_secret::FileKey;
use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The depth of the enumeration: every sequence of up to this many steps.
const DEPTH: usize = 6;
const X_BYTES: &[u8] = b"bytes-of-row-x-0001";
const Y_BYTES: &[u8] = b"bytes-of-row-y-0001";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    /// The holder of the lease writes an exact and an edited copy of `X`'s bytes at new paths.
    Write(usize),
    /// The host stops the holder; the Gate saves the folder.
    Save(usize),
    /// The Gate binds the last save of the lease in one commit.
    Bind(usize),
    /// The host lets the holder run again.
    Resume(usize),
    /// The host stops the holder; the Gate ends the lease.
    End(usize),
    /// A change deletes the row `X`.
    Erase,
    /// A later change puts the row `X` back (with no bytes).
    PutBack,
    /// The process dies between two steps; the store is opened again.
    Crash,
    /// A tick finishes what the folders owe.
    Tick,
}

const ALPHABET: [Step; 14] = [
    Step::Write(0),
    Step::Write(1),
    Step::Save(0),
    Step::Save(1),
    Step::Bind(0),
    Step::Bind(1),
    Step::Resume(0),
    Step::Resume(1),
    Step::End(0),
    Step::End(1),
    Step::Erase,
    Step::PutBack,
    Step::Crash,
    Step::Tick,
];

/// One run of a sequence: the store, and the model of what happened that the sentences need.
struct Run {
    dir: tempfile::TempDir,
    fk: Arc<FileKey>,
    handle: Option<(Store, WriteHandle)>,
    leases: [FolderLease; 2],
    x_hash: BlobHash,
    live: [bool; 2],
    stopped: [bool; 2],
    last_save: [Vec<FolderEntry>; 2],
    writes: usize,
    /// The hashes of every copy of `X`'s bytes a holder wrote (exact or edited).
    derived: BTreeSet<BlobHash>,
    erased: bool,
    put_back: bool,
    /// The leases live when the erase landed.
    live_at_erase: [bool; 2],
    /// `X`'s bytes were bound to another row before the erase: the erase erases no bytes.
    x_bound_elsewhere: bool,
    /// The erase was reported done (its proof answered empty) at some step.
    done: bool,
}

impl Run {
    fn new(fk: &Arc<FileKey>) -> Run {
        // A folder in memory where the host has one: thousands of stores are made and removed.
        let dir = tempfile::tempdir_in("/dev/shm").or_else(|_| tempfile::tempdir()).unwrap();
        let (store, mut w) = open_unflushed(dir.path(), fk);
        let x = source(&mut w, "row-x", "x.txt", X_BYTES);
        let y = source(&mut w, "row-y", "y.txt", Y_BYTES);
        ops(&mut w, vec![put_op("area-a"), put_op("area-b")]).unwrap();
        let leases = [lease("area-a", "machine-1", "try-1"), lease("area-b", "machine-1", "try-1")];
        w.materialize_folder(&id("machine-1"), &leases[0], &[x.clone()]).unwrap();
        w.materialize_folder(&id("machine-1"), &leases[1], &[y]).unwrap();
        Run {
            dir,
            fk: fk.clone(),
            handle: Some((store, w)),
            leases,
            x_hash: x.hash,
            live: [true; 2],
            stopped: [false; 2],
            last_save: [vec![], vec![]],
            writes: 0,
            derived: BTreeSet::from([x.hash]),
            erased: false,
            put_back: false,
            live_at_erase: [false; 2],
            x_bound_elsewhere: false,
            done: false,
        }
    }

    fn w(&mut self) -> &mut WriteHandle {
        &mut self.handle.as_mut().unwrap().1
    }

    fn tree(&self, i: usize) -> PathBuf {
        self.dir.path().join("folders").join(self.leases[i].id().to_hex())
    }

    /// The lease `i` is revoked by the erase: laid from `X`, live when `X` was erased, not ended.
    fn revoked(&self, i: usize) -> bool {
        i == 0 && self.erased && self.live_at_erase[0] && self.live[0]
    }

    /// Runs one step: `Ok(true)` when it acted, `Ok(false)` when it was refused or does not
    /// apply (the store is where it was), `Err` with the sentence a step broke.
    fn step(&mut self, step: Step) -> Result<bool, String> {
        match step {
            Step::Write(i) => {
                if !self.live[i] || self.stopped[i] || !self.live[0] || self.writes >= 2 {
                    return Ok(false);
                }
                self.writes += 1;
                let edited = [X_BYTES, format!("+edit-{}", self.writes).as_bytes()].concat();
                std::fs::write(self.tree(i).join(format!("copy-{}.txt", self.writes)), X_BYTES).unwrap();
                std::fs::write(self.tree(i).join(format!("edit-{}.txt", self.writes)), &edited).unwrap();
                self.derived.insert(BlobHash::of(&edited));
                Ok(true)
            }
            Step::Save(i) => {
                if !self.live[i] {
                    return Ok(false);
                }
                let lease = self.leases[i].clone();
                self.w().suspend_folder(&lease).map_err(|r| format!("a live lease could not be stopped: {r:?}"))?;
                self.stopped[i] = true;
                let Ok(delta) = self.w().collect_folder(&lease) else { return Ok(true) };
                if self.erased && !self.x_bound_elsewhere {
                    let x_hash = self.x_hash;
                    if delta.staged.iter().any(|e| e.hash == x_hash || (self.revoked(i) && self.derived.contains(&e.hash))) {
                        let paths: Vec<&str> = delta.staged.iter().map(|e| e.relative_path.as_str()).collect();
                        return Err(format!("(a) a save after the erase staged bytes of the erased row: {paths:?}"));
                    }
                }
                self.last_save[i] = delta.staged;
                Ok(true)
            }
            Step::Bind(i) => {
                if self.last_save[i].is_empty() {
                    return Ok(false);
                }
                let entries = std::mem::take(&mut self.last_save[i]);
                let change = entries.iter().map(|e| Op::UseBlobFor { key: e.row.clone(), hash: e.hash }).collect();
                if ops(self.w(), change).is_err() {
                    return Ok(true);
                }
                let x_hash = self.x_hash;
                if !self.erased && entries.iter().any(|e| e.hash == x_hash) {
                    self.x_bound_elsewhere = true;
                }
                if self.erased && !self.x_bound_elsewhere && entries.iter().any(|e| e.hash == x_hash || (self.done && self.derived.contains(&e.hash))) {
                    let paths: Vec<&str> = entries.iter().map(|e| e.relative_path.as_str()).collect();
                    return Err(format!("(a) a commit bound bytes of the erased row after its erase: {paths:?}"));
                }
                Ok(true)
            }
            Step::Resume(i) => {
                if !self.live[i] || !self.stopped[i] {
                    return Ok(false);
                }
                let lease = self.leases[i].clone();
                let resumed = self.w().resume_folder(&lease);
                if resumed.is_ok() && self.revoked(i) {
                    return Err("(b) a lease the erase revoked was resumed".into());
                }
                self.stopped[i] = resumed.is_err();
                Ok(resumed.is_ok())
            }
            Step::End(i) => {
                if !self.live[i] {
                    return Ok(false);
                }
                let lease = self.leases[i].clone();
                self.w().suspend_folder(&lease).map_err(|r| format!("a live lease could not be stopped: {r:?}"))?;
                self.stopped[i] = true;
                if self.w().revoke_folder(&lease).is_ok() {
                    self.live[i] = false;
                    self.stopped[i] = false;
                }
                Ok(true)
            }
            Step::Erase => {
                if self.erased {
                    return Ok(false);
                }
                ops(self.w(), vec![Op::Delete { key: key("row-x") }]).map_err(|r| format!("the erase did not land: {r:?}"))?;
                self.erased = true;
                self.live_at_erase = self.live;
                Ok(true)
            }
            Step::PutBack => {
                if !self.erased || self.put_back {
                    return Ok(false);
                }
                ops(self.w(), vec![put_op("row-x")]).map_err(|r| format!("the put back did not land: {r:?}"))?;
                self.put_back = true;
                Ok(true)
            }
            Step::Crash => {
                self.handle = None;
                self.handle = Some(open_unflushed(self.dir.path(), &self.fk));
                self.stopped = [false; 2];
                Ok(true)
            }
            Step::Tick => {
                let _ = self.w().finish_owed_folders();
                Ok(true)
            }
        }
    }

    /// The three sentences, after every step.
    fn check(&mut self) -> Result<(), String> {
        for i in 0..2 {
            if self.revoked(i) {
                let lease = self.leases[i].clone();
                if self.w().folder_place(&lease).is_ok() {
                    return Err("(b) a lease the erase revoked is mounted".into());
                }
            }
        }
        if !self.erased || self.x_bound_elsewhere {
            return Ok(());
        }
        let proof = self.w().folder_copies_of(&key("row-x"));
        let reported_done = proof.as_ref().is_ok_and(Vec::is_empty);
        if reported_done && (0..2).any(|i| self.live_at_erase[i] && self.live[i]) {
            return Err("(c) the erase was reported done while a lease live at the erase stands".into());
        }
        self.done |= reported_done;
        if self.done {
            let folders = self.dir.path().join("folders");
            if folders.exists() && any_file_holds(&folders, X_BYTES) {
                return Err("(a) bytes of the erased row are on disk after its erase was reported done".into());
            }
            if self.dir.path().join("blobs").join(self.x_hash.to_hex()).exists() {
                return Err("(a) the erased bytes are kept after the erase was reported done".into());
            }
        }
        Ok(())
    }

    /// The state a sequence reached, for the pruning of states already explored: the model's
    /// facts, the store's proof of the erase, and the names in each tree.
    fn state(&mut self) -> String {
        let proof = self.w().folder_copies_of(&key("row-x")).map(|l| l.len()).map_err(|r| r.word);
        let names = |dir: &Path| -> BTreeSet<String> {
            std::fs::read_dir(dir).map(|d| d.map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect()).unwrap_or_default()
        };
        let trees: Vec<BTreeSet<String>> = (0..2).map(|i| names(&self.tree(i))).collect();
        let saves: Vec<Vec<&str>> = self.last_save.iter().map(|s| s.iter().map(|e| e.relative_path.as_str()).collect()).collect();
        format!(
            "{:?}|{:?}|{saves:?}|{:?}|{}|{}|{proof:?}|{}|{}|{}|{trees:?}",
            self.live, self.stopped, self.live_at_erase, self.erased, self.put_back, self.x_bound_elsewhere, self.done, self.writes,
        )
    }
}

/// Runs `sequence` on a fresh store: the index and sentence of the first step that broke one,
/// or the state reached when every step acted (None when a step was refused).
fn replay(fk: &Arc<FileKey>, sequence: &[Step]) -> Result<Option<String>, (usize, String)> {
    let mut run = Run::new(fk);
    run.check().map_err(|e| (0, e))?;
    for (at, step) in sequence.iter().enumerate() {
        let acted = run.step(*step).map_err(|e| (at, e))?;
        run.check().map_err(|e| (at, e))?;
        if !acted {
            return Ok(None);
        }
    }
    Ok(Some(run.state()))
}

/// The promise of the order: across every sequence of up to [`DEPTH`] steps, the three
/// sentences hold after every step. A broken sentence names the shortest sequence that broke it.
#[test]
fn g38_every_order_of_six_steps_after_two_lays_keeps_the_three_sentences() {
    let started = Instant::now();
    let fk = Arc::new(FileKey::generate());
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    let mut broken: BTreeMap<String, Vec<Step>> = BTreeMap::new();
    let mut runs = 0usize;
    let mut frontier: Vec<Vec<Step>> = vec![vec![]];
    for depth in 0..=DEPTH {
        let mut next = Vec::new();
        for sequence in frontier {
            runs += 1;
            match replay(&fk, &sequence) {
                Err((at, sentence)) => {
                    broken.entry(sentence).or_insert_with(|| sequence[..=at.min(sequence.len().saturating_sub(1))].to_vec());
                }
                Ok(None) => {}
                Ok(Some(state)) => {
                    if seen.get(&state).is_some_and(|d| *d <= depth) {
                        continue;
                    }
                    seen.insert(state, depth);
                    if depth < DEPTH {
                        next.extend(ALPHABET.iter().map(|s| [sequence.as_slice(), &[*s]].concat()));
                    }
                }
            }
        }
        frontier = next;
    }
    let report: Vec<String> = broken.iter().map(|(sentence, seq)| format!("{sentence}: {seq:?}")).collect();
    eprintln!("the order machine: {runs} sequences run, {} states, {:?}", seen.len(), started.elapsed());
    assert!(report.is_empty(), "{} sequences run, {} states; broken:\n{}", runs, seen.len(), report.join("\n"));
    assert!(seen.len() > 100, "the machine explored only {} states", seen.len());
}
