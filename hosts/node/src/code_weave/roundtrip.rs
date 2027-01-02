//! A frontier written as real Git objects, and a stock `git push` read back as operations on the same documents.
//!
//! OUT ([`CodeWeave::export`]): every ancestor the repository does not hold yet, then the frontier: blobs, trees and a
//! commit whose every byte follows from the vault's rows, so two exports of one frontier are one commit. Author and
//! committer are an opaque name for the actor; the typed actor stays in the vault.
//!
//! IN ([`CodeWeave::import_push`]): each pushed commit, parents first, compared with its first parent's frontier. A file
//! that stood as a document is edited by the smallest change, under the PUSHER's name; one whose path moved keeps its
//! document; a mode, a deletion and a file of bytes are each one operation. The raw commit is kept, so an export of
//! what was pushed writes the very commit the peer made. What a writer of the vault has not committed stays beside what
//! is pushed, in the one document of its file, and a merge that keeps one file at two paths makes it two documents.
//!
//! THE MAP (`git.map`): a frontier and its commit, both ways, and the vault's hash of a file and Git's.
//!
//! A push is checked whole before its first operation. Its frontiers land one by one and the head moves once, last: a
//! failure of the disk in between leaves operations nobody's head names, never a head that names half a push.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use core_base::fingerprint::{Id, Purpose, file_hash};
use core_rows::document::Version;
use core_rows::memory::EntityId;
use serde::{Deserialize, Serialize};

use super::git_object::{self, GitOid, ObjectKind, ObjectWriter, TreeEntry};
use super::weave::{
    Act, CodeWeave, Entry, Frontier, FrontierId, FrontierKind, MetaChange, RenameOp,
    TABLE_GIT_BLOB, TABLE_GIT_COMMIT, WeaveError, Woven, check_path, text_of,
};

const AUTHOR: Purpose = Purpose::new("code.weave.git_author");

/// The least share of lines a moved and changed file keeps to be the same file (Git's own default for a rename).
const RENAME_KEEPS: f64 = 0.5;

/// A frontier's row in the map. `raw` is the commit's own bytes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitMapped {
    pub frontier: FrontierId,
    pub commit: GitOid,
    pub tree: GitOid,
    pub raw: Vec<u8>,
}

/// What an export wrote.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Exported {
    pub commit: GitOid,
    pub tree: GitOid,
    /// Objects the repository did not hold as loose files before.
    pub objects_written: usize,
}

/// What a push became.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Landed {
    /// One for each pushed commit, parents first.
    pub frontiers: Vec<FrontierId>,
    pub opened: BTreeSet<EntityId>,
    pub edited: BTreeSet<EntityId>,
    /// Each document whose path moved: from where, to where.
    pub renamed: Vec<(EntityId, String, String)>,
    pub deleted: Vec<String>,
    /// Paths put as bytes.
    pub bytes: Vec<String>,
}

/// What a push reached: the documents and the paths whose standing is brought to its last commit at the end.
#[derive(Default)]
struct Touched {
    files: BTreeSet<EntityId>,
    paths: BTreeSet<String>,
    /// The documents a writer of the vault opened for files the head holds as something else and has not committed,
    /// by path, each at the version that reads as the head does: what is pushed to the path joins it from there.
    opened: BTreeMap<String, (EntityId, Version)>,
    /// The path each document is at in the commit that is landing: one document never stands at two.
    claimed: BTreeMap<EntityId, String>,
}

/// A pushed commit, read and checked.
struct Pushed {
    oid: GitOid,
    raw: Vec<u8>,
    parents: Vec<GitOid>,
    tree: GitOid,
    message: String,
    files: BTreeMap<String, TreeEntry>,
}

impl CodeWeave {
    /// The commit a frontier was written as or came from.
    pub fn git_of(&self, frontier: FrontierId) -> Option<GitMapped> {
        self.git_row(TABLE_GIT_COMMIT, &frontier.0.to_stored())
    }

    /// The frontier of a commit the vault wrote or took in.
    pub fn frontier_of(&self, commit: GitOid) -> Option<FrontierId> {
        self.git_row::<GitMapped>(TABLE_GIT_COMMIT, &commit.0)
            .map(|mapped| mapped.frontier)
    }

    fn map_commit(&mut self, mapped: &GitMapped, act: &Act) -> Woven<()> {
        self.put_git_row(
            TABLE_GIT_COMMIT,
            &[&mapped.frontier.0.to_stored(), &mapped.commit.0],
            mapped,
            act,
        )
    }

    /// Git's name of the bytes an entry reads as, from the map or computed and kept there.
    fn blob_oid(&mut self, entry: &Entry, act: &Act) -> Woven<GitOid> {
        if let Some(known) = self.git_row(TABLE_GIT_BLOB, &entry.hash()) {
            return Ok(known);
        }
        let oid = git_object::oid_of(ObjectKind::Blob, &self.bytes_of(entry)?);
        self.put_git_row(TABLE_GIT_BLOB, &[&entry.hash()], &oid, act)?;
        Ok(oid)
    }

    /// [`CodeWeave::export`] of a frontier a test receipt stands for; refused for any other.
    pub fn export_tested(
        &mut self,
        id: FrontierId,
        bare: &Path,
        name: &str,
        act: &Act,
    ) -> Woven<Exported> {
        act.by.check()?;
        self.tested(id).ok_or(WeaveError::NotTested(id))?;
        self.export(id, bare, name, act)
    }

    /// Writes a frontier and its ancestors into the bare repository at `bare` and points the ref `name` at it. The ref
    /// moves only from where it was read: two exports at once never undo each other.
    pub fn export(
        &mut self,
        id: FrontierId,
        bare: &Path,
        name: &str,
        act: &Act,
    ) -> Woven<Exported> {
        self.writing()?;
        act.by.check()?;
        let branch = name.strip_prefix("refs/heads/").unwrap_or("main");
        git_object::open_bare(bare, branch)?;
        git_object::run(bare, ["check-ref-format", name])?;
        let stands = git_object::ref_oid(bare, name)?;
        let mut writer = ObjectWriter::new(bare);
        let (mut waits, mut done) = (vec![(id, false)], BTreeMap::<FrontierId, GitMapped>::new());
        while let Some((next, parents_done)) = waits.pop() {
            if done.contains_key(&next) {
                continue;
            }
            let frontier = self.frontier(next)?;
            if parents_done {
                let mapped = self.write_commit(&frontier, &done, &mut writer, act)?;
                done.insert(next, mapped);
            } else {
                waits.push((next, true));
                waits.extend(frontier.parents.iter().map(|parent| (*parent, false)));
            }
        }
        let written = &done[&id];
        let from = stands.map_or_else(|| "0".repeat(40), |oid| oid.to_string());
        git_object::run(
            bare,
            ["update-ref", name, &written.commit.to_string(), &from],
        )?;
        Ok(Exported {
            commit: written.commit,
            tree: written.tree,
            objects_written: writer.written,
        })
    }

    fn write_commit(
        &mut self,
        frontier: &Frontier,
        parents: &BTreeMap<FrontierId, GitMapped>,
        writer: &mut ObjectWriter,
        act: &Act,
    ) -> Woven<GitMapped> {
        let mut files = BTreeMap::new();
        for (path, entry) in &frontier.entries {
            let bytes = self.bytes_of(entry)?;
            if file_hash(&bytes) != entry.hash() {
                return Err(WeaveError::TreeDiffers {
                    frontier: frontier.id,
                });
            }
            let oid = writer.write(ObjectKind::Blob, &bytes)?;
            if self
                .git_row::<GitOid>(TABLE_GIT_BLOB, &entry.hash())
                .is_none()
            {
                self.put_git_row(TABLE_GIT_BLOB, &[&entry.hash()], &oid, act)?;
            }
            files.insert(path.clone(), (entry.mode(), oid));
        }
        let tree = writer.write_trees(&files)?;
        let parents: Vec<GitOid> = frontier
            .parents
            .iter()
            .map(|parent| parents[parent].commit)
            .collect();
        let mapped = match self.git_of(frontier.id) {
            Some(kept) => kept,
            None => {
                let raw = self.raw_commit(frontier, tree, &parents);
                let commit = git_object::oid_of(ObjectKind::Commit, &raw);
                let mapped = GitMapped {
                    frontier: frontier.id,
                    commit,
                    tree,
                    raw,
                };
                self.map_commit(&mapped, act)?;
                mapped
            }
        };
        let read =
            git_object::parse_commit(&mapped.raw).ok_or(WeaveError::Unreadable("a kept commit"))?;
        if mapped.tree != tree || read.tree != tree || read.parents != parents {
            return Err(WeaveError::TreeDiffers {
                frontier: frontier.id,
            });
        }
        if writer.write(ObjectKind::Commit, &mapped.raw)? != mapped.commit {
            return Err(WeaveError::Unreadable("a kept commit"));
        }
        Ok(mapped)
    }

    /// The bytes of a commit no peer made: every one of them follows from the frontier's rows.
    fn raw_commit(&self, frontier: &Frontier, tree: GitOid, parents: &[GitOid]) -> Vec<u8> {
        let who = Id::of(
            AUTHOR,
            &[&self.repository().to_stored(), frontier.by.actor.as_bytes()],
        )
        .to_hex();
        let who = &who[2..18];
        let signed = format!(
            "actor-{who} <{who}@actor.invalid> {} +0000",
            frontier.at.0 / 1_000
        );
        let parents: String = parents
            .iter()
            .map(|parent| format!("parent {parent}\n"))
            .collect();
        let message = frontier.message.replace('\0', "\u{fffd}");
        format!(
            "tree {tree}\n{parents}author {signed}\ncommitter {signed}\n\n{}\n",
            message.trim_end_matches('\n')
        )
        .into_bytes()
    }

    /// Takes in what a stock peer pushed to the bare repository at `bare`: the commits from `old` (the commit the head
    /// stands at; `None`: nothing was there) to `new`. `act` is the pusher's, proved by the door that took the push.
    pub fn import_push(
        &mut self,
        bare: &Path,
        old: Option<GitOid>,
        new: GitOid,
        act: &Act,
    ) -> Woven<Landed> {
        self.writing()?;
        act.by.check()?;
        let found = self
            .head()
            .and_then(|head| self.git_of(head))
            .map(|mapped| mapped.commit);
        if old != found || (old.is_none() && self.head().is_some()) {
            return Err(WeaveError::Stale {
                expected: old,
                found,
            });
        }
        if let Some(old) = old
            && !git_object::git(bare)
                .args([
                    "merge-base",
                    "--is-ancestor",
                    &old.to_string(),
                    &new.to_string(),
                ])
                .status()?
                .success()
        {
            return Err(WeaveError::NotFastForward);
        }
        let pushed = self.read_push(bare, old, new)?;
        // A new file of the vault's own that no commit holds yet, where the push puts one: neither may hide the other.
        let held = self
            .head()
            .map(|head| self.frontier(head))
            .transpose()?
            .map(|head| head.entries)
            .unwrap_or_default();
        let tip = pushed.last().map(|commit| &commit.files);
        if let Some(path) = self.live().keys().find(|path| {
            !held.contains_key(*path) && tip.is_some_and(|files| files.contains_key(*path))
        }) {
            return Err(WeaveError::PathTaken(path.clone()));
        }
        let mut landed = Landed::default();
        let mut touched = Touched {
            opened: self.opened_over(&held, bare, &pushed, act)?,
            ..Touched::default()
        };
        for commit in &pushed {
            let id = self.land_commit(bare, commit, &mut landed, &mut touched, act)?;
            landed.frontiers.push(id);
        }
        let Some(tip) = landed.frontiers.last().copied() else {
            return Ok(landed);
        };
        let entries = self.frontier(tip)?.entries;
        self.settle(&entries, &touched.files, Some(&touched.paths), act)?;
        self.move_head(tip, None, Vec::new(), act)?;
        Ok(landed)
    }

    /// The documents a writer of the vault opened at paths the head holds otherwise and has not committed: the first
    /// edit of a file kept as bytes opens one. What is pushed to such a path joins the document where it reads as the
    /// head does. A document that never read so, and a pushed file that is no text, have nothing to join: the push is
    /// refused, for neither may hide the other.
    fn opened_over(
        &mut self,
        held: &BTreeMap<String, Entry>,
        bare: &Path,
        pushed: &[Pushed],
        act: &Act,
    ) -> Woven<BTreeMap<String, (EntityId, Version)>> {
        let mut opened = BTreeMap::new();
        for (path, entry) in held {
            let Some(file) = self
                .file_at(path)
                .filter(|file| entry.file() != Some(*file))
            else {
                continue;
            };
            let stands = TreeEntry {
                mode: entry.mode(),
                oid: self.blob_oid(entry, act)?,
            };
            let put: Vec<TreeEntry> = pushed
                .iter()
                .filter_map(|commit| commit.files.get(path).copied())
                .filter(|put| *put != stands)
                .collect();
            let blobs = git_object::read_objects(
                bare,
                ObjectKind::Blob,
                &put.iter().map(|put| put.oid).collect(),
            )?;
            let texts = put
                .iter()
                .all(|put| text_of(put.mode, &blobs[&put.oid]).is_some());
            match self.first_read_as(file, entry.hash())? {
                Some(version) if texts => {
                    opened.insert(path.clone(), (file, version));
                }
                _ if put.is_empty() => {}
                _ => return Err(WeaveError::PathTaken(path.clone())),
            }
        }
        Ok(opened)
    }

    /// The earliest version of a document that reads as the bytes with this hash, from its opening on. (A long first
    /// text is several operations, each made on the one before.)
    fn first_read_as(&self, file: EntityId, hash: [u8; 32]) -> Woven<Option<Version>> {
        let ops = self.provenance(file)?;
        let mut at = Version::default();
        loop {
            let read = self
                .read(file, Some(&at))
                .ok_or(WeaveError::Unreadable("a pinned version"))?;
            if file_hash(read.text.as_bytes()) == hash {
                return Ok(Some(at));
            }
            let Some(next) = ops.iter().find(|op| op.cause == at) else {
                return Ok(None);
            };
            at = Version::of([next.op]);
        }
    }

    /// Every pushed commit, parents first, each checked: nothing is written for a push this tree cannot hold.
    fn read_push(&self, bare: &Path, old: Option<GitOid>, new: GitOid) -> Woven<Vec<Pushed>> {
        let mut args = vec![
            "rev-list".to_owned(),
            "--topo-order".to_owned(),
            "--reverse".to_owned(),
            new.to_string(),
        ];
        args.extend(old.map(|old| format!("^{old}")));
        let listed = String::from_utf8(git_object::run(bare, &args)?)
            .map_err(|_| WeaveError::Unreadable("git's list of commits"))?;
        let oids = listed
            .lines()
            .map(GitOid::parse)
            .collect::<Option<Vec<GitOid>>>()
            .ok_or(WeaveError::Unreadable("git's list of commits"))?;
        // A commit the vault holds already (an older branch point) is a parent, never taken in twice.
        let oids: Vec<GitOid> = oids
            .into_iter()
            .filter(|oid| self.frontier_of(*oid).is_none())
            .collect();
        let mut raws =
            git_object::read_objects(bare, ObjectKind::Commit, &oids.iter().copied().collect())?;
        let (mut pushed, mut known) = (Vec::with_capacity(oids.len()), BTreeSet::new());
        for oid in oids {
            let raw = raws
                .remove(&oid)
                .ok_or(WeaveError::Unreadable("a pushed commit"))?;
            let read =
                git_object::parse_commit(&raw).ok_or(WeaveError::Unreadable("a pushed commit"))?;
            for parent in &read.parents {
                if !known.contains(parent) && self.frontier_of(*parent).is_none() {
                    return Err(WeaveError::UnknownParent(*parent));
                }
            }
            let mut files = BTreeMap::new();
            for (path, entry) in git_object::list_tree(bare, oid)? {
                let path = String::from_utf8(path).map_err(|raw| WeaveError::Unsupported {
                    path: String::from_utf8_lossy(raw.as_bytes()).into_owned(),
                    why: "the path is not UTF-8",
                })?;
                check_path(&path)?;
                match entry.mode {
                    git_object::MODE_FILE | git_object::MODE_EXEC | git_object::MODE_LINK => {}
                    0o160000 => {
                        return Err(WeaveError::Unsupported {
                            path,
                            why: "a submodule is a commit of another repository",
                        });
                    }
                    _ => {
                        return Err(WeaveError::Unsupported {
                            path,
                            why: "a mode stock git writes no more",
                        });
                    }
                }
                files.insert(path, entry);
            }
            known.insert(oid);
            let message = String::from_utf8_lossy(&read.message).into_owned();
            pushed.push(Pushed {
                oid,
                raw,
                parents: read.parents,
                tree: read.tree,
                message,
                files,
            });
        }
        Ok(pushed)
    }

    fn land_commit(
        &mut self,
        bare: &Path,
        commit: &Pushed,
        landed: &mut Landed,
        touched: &mut Touched,
        act: &Act,
    ) -> Woven<FrontierId> {
        // The pusher wrote it; why is what the commit says. What the commit says of its author is the peer's word and
        // stays in the kept commit.
        let mut act = act.clone();
        if let Some(subject) = commit
            .message
            .lines()
            .next()
            .filter(|subject| !subject.trim().is_empty())
        {
            act.by.intent = subject.to_owned();
        }
        let act = &act;
        let parents: Vec<FrontierId> = commit
            .parents
            .iter()
            .map(|parent| {
                self.frontier_of(*parent)
                    .ok_or(WeaveError::UnknownParent(*parent))
            })
            .collect::<Woven<_>>()?;
        let before: Vec<BTreeMap<String, Entry>> = parents
            .iter()
            .map(|parent| Ok(self.frontier(*parent)?.entries))
            .collect::<Woven<_>>()?;
        let empty = BTreeMap::new();
        let first = before.first().unwrap_or(&empty);

        // What stands unchanged, first.
        let (mut entries, mut changed) = (BTreeMap::new(), Vec::new());
        for (path, file) in &commit.files {
            match first.get(path) {
                // Every parent holds the same file at the same version: nothing to join.
                Some(entry)
                    if before.iter().all(|side| side.get(path) == Some(entry))
                        && entry.mode() == file.mode
                        && self.blob_oid(entry, act)? == file.oid =>
                {
                    entries.insert(path.clone(), entry.clone());
                }
                _ => changed.push((path, *file)),
            }
        }
        let gone: Vec<(&String, &Entry)> = first
            .iter()
            .filter(|(path, _)| !commit.files.contains_key(*path))
            .collect();
        let added: Vec<(&String, TreeEntry)> = changed
            .iter()
            .filter(|(path, _)| !first.contains_key(*path))
            .map(|(path, file)| (*path, *file))
            .collect();
        let blobs = git_object::read_objects(
            bare,
            ObjectKind::Blob,
            &changed.iter().map(|(_, file)| file.oid).collect(),
        )?;
        let moved = self.renames(&gone, &added, &blobs, act)?;
        for (path, _) in &gone {
            if !moved.values().any(|from| from == *path) {
                landed.deleted.push((*path).clone());
            }
        }
        touched
            .files
            .extend(gone.iter().filter_map(|(_, entry)| entry.file()));
        touched.paths.extend(
            gone.iter()
                .map(|(path, _)| (*path).clone())
                .chain(changed.iter().map(|(path, _)| (*path).clone())),
        );
        // A merge may keep one file at two paths. Its document stays at the path the first parent holds it at, or else
        // at the first path that takes it, and the other path opens a document of its own.
        touched.claimed = entries
            .iter()
            .filter_map(|(path, entry)| Some((entry.file()?, path.clone())))
            .collect();
        for (path, _) in &changed {
            if let Some((file, _)) = touched.opened.get(*path) {
                touched
                    .claimed
                    .entry(*file)
                    .or_insert_with(|| (*path).clone());
            }
        }
        for (path, file) in &changed {
            let Some(held) = first.get(*path).and_then(Entry::file) else {
                continue;
            };
            let bytes = blobs
                .get(&file.oid)
                .ok_or(WeaveError::Unreadable("a pushed file"))?;
            let sides = sides_at(&before, path, path);
            if text_of(file.mode, bytes).is_some()
                && document_of(&sides, file.mode, file_hash(bytes)) == Some(held)
            {
                touched
                    .claimed
                    .entry(held)
                    .or_insert_with(|| (*path).clone());
            }
        }
        for (path, file) in changed {
            let bytes = blobs
                .get(&file.oid)
                .ok_or(WeaveError::Unreadable("a pushed file"))?;
            let from = moved.get(path).unwrap_or(path);
            let entry = self.land_file(path, from, file, bytes, &before, landed, touched, act)?;
            entries.insert(path.clone(), entry);
        }
        let id = self.put_frontier(
            FrontierKind::Pushed,
            parents,
            entries,
            commit.message.clone(),
            act,
        )?;
        self.map_commit(
            &GitMapped {
                frontier: id,
                commit: commit.oid,
                tree: commit.tree,
                raw: commit.raw.clone(),
            },
            act,
        )?;
        Ok(id)
    }

    /// One pushed file whose path, mode or bytes its first parent did not hold, or any file of a merge.
    #[allow(clippy::too_many_arguments)]
    fn land_file(
        &mut self,
        path: &str,
        from: &str,
        file: TreeEntry,
        bytes: &[u8],
        before: &[BTreeMap<String, Entry>],
        landed: &mut Landed,
        touched: &mut Touched,
        act: &Act,
    ) -> Woven<Entry> {
        let hash = file_hash(bytes);
        if self.git_row::<GitOid>(TABLE_GIT_BLOB, &hash).is_none() {
            self.put_git_row(TABLE_GIT_BLOB, &[&hash], &file.oid, act)?;
        }
        let mut sides = sides_at(before, path, from);
        touched
            .files
            .extend(sides.iter().filter_map(|entry| entry.file()));
        // A document another path of this commit holds is not this path's.
        let free = |file: EntityId| touched.claimed.get(&file).is_none_or(|at| at == path);
        sides.retain(|entry| entry.file().is_none_or(free));
        let same = sides
            .iter()
            .find(|entry| entry.hash() == hash && entry.mode() == file.mode);
        // What a writer of the vault has open at this path is the file; then what the parents say; then what he has
        // open where the file came from.
        let open_at = |at: &str| {
            let (file, _) = touched.opened.get(at)?;
            free(*file).then_some(*file)
        };
        let document = open_at(path)
            .or_else(|| document_of(&sides, file.mode, hash))
            .or_else(|| open_at(from));
        let as_bytes = Entry::Bytes {
            mode: file.mode,
            hash,
            len: bytes.len() as u64,
        };
        let Some(text) = text_of(file.mode, bytes) else {
            if same.is_none() {
                self.keep_bytes(path, file.mode, bytes, (from != path).then_some(from), act)?;
                landed.bytes.push(path.to_owned());
            }
            return Ok(as_bytes);
        };
        let Some(stands) = document else {
            // Text nobody edited stays as it was brought in, wherever it stands and whatever its mode.
            if sides.iter().any(|entry| entry.hash() == hash) {
                if same.is_none() {
                    self.keep_bytes(path, file.mode, bytes, (from != path).then_some(from), act)?;
                    landed.bytes.push(path.to_owned());
                }
                return Ok(as_bytes);
            }
            let old = sides
                .first()
                .map(|entry| Ok::<_, WeaveError>((entry.mode(), self.bytes_of(entry)?)))
                .transpose()?;
            let (id, version) = match old.as_ref().and_then(|(mode, old)| text_of(*mode, old)) {
                Some(old) => {
                    let (id, base) = self.promote(from, file.mode, old, act)?;
                    if from != path {
                        self.moved(id, from, path, landed, act)?;
                    }
                    landed.edited.insert(id);
                    (id, self.edit_document(id, &base, text, act)?)
                }
                None => {
                    let (id, version) = self.open_document(path, file.mode, text, act)?;
                    landed.opened.insert(id);
                    (id, version)
                }
            };
            touched.files.insert(id);
            return self.entry_of(id, version, file.mode);
        };
        touched.files.insert(stands);
        touched.claimed.insert(stands, path.to_owned());
        // Every side that holds the document is a cause: a merge's operation joins the two lines of its parents.
        let mut causes = BTreeSet::new();
        for side in before {
            for entry in side.values() {
                if let Entry::Document { file, version, .. } = entry
                    && *file == stands
                {
                    causes.extend(version.heads.iter().copied());
                }
            }
        }
        // A document no commit holds yet is at no parent: the push is made on what it read where the head holds the file.
        let opened = touched.opened.values().find(|(file, _)| *file == stands);
        let base = match opened {
            Some((_, at)) if causes.is_empty() => at.clone(),
            _ => Version::of(causes),
        };
        let version = self.edit_document(stands, &base, text, act)?;
        if version != base {
            landed.edited.insert(stands);
        }
        let meta = self
            .meta(stands)?
            .ok_or(WeaveError::Unreadable("a file's path"))?;
        if meta.path != path {
            self.moved(stands, &meta.path, path, landed, act)?;
        }
        if meta.mode != file.mode {
            self.meta_op(
                stands,
                MetaChange::Mode {
                    from: meta.mode,
                    to: file.mode,
                },
                act,
            )?;
        }
        self.entry_of(stands, version, file.mode)
    }

    fn moved(
        &mut self,
        file: EntityId,
        from: &str,
        to: &str,
        landed: &mut Landed,
        act: &Act,
    ) -> Woven<()> {
        landed.renamed.push((file, from.to_owned(), to.to_owned()));
        self.meta_op(
            file,
            MetaChange::Renamed(RenameOp {
                from: from.to_owned(),
                to: to.to_owned(),
            }),
            act,
        )
    }

    fn keep_bytes(
        &mut self,
        path: &str,
        mode: u32,
        bytes: &[u8],
        from: Option<&str>,
        act: &Act,
    ) -> Woven<()> {
        self.bytes_op(path, Some((mode, bytes)), from, act)
    }

    /// Which added path is which gone one: first the same bytes, then the most lines kept. Two files that could each
    /// be it are neither: a history is never given to the wrong file.
    fn renames(
        &mut self,
        gone: &[(&String, &Entry)],
        added: &[(&String, TreeEntry)],
        blobs: &BTreeMap<GitOid, Vec<u8>>,
        act: &Act,
    ) -> Woven<BTreeMap<String, String>> {
        let mut pairs = BTreeMap::new();
        if gone.is_empty() || added.is_empty() {
            return Ok(pairs);
        }
        let mut olds = Vec::new();
        for (path, entry) in gone {
            olds.push((
                path.as_str(),
                self.blob_oid(entry, act)?,
                self.bytes_of(entry)?,
            ));
        }
        let score = |old: &(&str, GitOid, Vec<u8>), new: &(&String, TreeEntry)| -> f64 {
            let bytes = &blobs[&new.1.oid];
            if old.2.is_empty() || bytes.is_empty() {
                0.0
            } else if old.1 == new.1.oid {
                2.0
            } else {
                lines_kept(&old.2, bytes)
            }
        };
        let table: Vec<Vec<f64>> = olds
            .iter()
            .map(|old| added.iter().map(|new| score(old, new)).collect())
            .collect();
        // The one best partner of each side, where it is one.
        let best = |scores: &mut dyn Iterator<Item = f64>| -> Option<usize> {
            let (mut at, mut top, mut tied) = (None, 0.0, false);
            for (index, score) in scores
                .enumerate()
                .filter(|(_, score)| *score >= RENAME_KEEPS)
            {
                if score > top {
                    (at, top, tied) = (Some(index), score, false);
                } else if score == top {
                    tied = true;
                }
            }
            at.filter(|_| !tied)
        };
        for (row, old) in olds.iter().enumerate() {
            let Some(column) = best(&mut table[row].iter().copied()) else {
                continue;
            };
            if best(&mut table.iter().map(|scores| scores[column])) == Some(row) {
                pairs.insert(added[column].0.clone(), old.0.to_owned());
            }
        }
        Ok(pairs)
    }
}

/// What each parent holds at `path`, or else where the file came from.
fn sides_at<'a>(before: &'a [BTreeMap<String, Entry>], path: &str, from: &str) -> Vec<&'a Entry> {
    before
        .iter()
        .filter_map(|side| side.get(path).or_else(|| side.get(from)))
        .collect()
}

/// The side that already holds these very bytes says which document a file is; else the first that has one.
fn document_of(sides: &[&Entry], mode: u32, hash: [u8; 32]) -> Option<EntityId> {
    sides
        .iter()
        .find(|entry| entry.hash() == hash && entry.mode() == mode)
        .and_then(|entry| entry.file())
        .or_else(|| sides.iter().find_map(|entry| entry.file()))
}

/// The share of the longer file's bytes that stand in lines both files hold.
fn lines_kept(old: &[u8], new: &[u8]) -> f64 {
    let mut counts: BTreeMap<&[u8], usize> = BTreeMap::new();
    for line in old.split_inclusive(|byte| *byte == b'\n') {
        *counts.entry(line).or_default() += 1;
    }
    let mut kept = 0;
    for line in new.split_inclusive(|byte| *byte == b'\n') {
        if let Some(left) = counts.get_mut(line).filter(|left| **left > 0) {
            *left -= 1;
            kept += line.len();
        }
    }
    kept as f64 / old.len().max(new.len()) as f64
}
