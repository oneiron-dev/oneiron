//! The warm trees below this machine's mapped template roots: who uses them, what they take, and their reclaim.
//!
//! Every use, booking, fill and reclaim takes one lock on the state folder: the use fence. The [`Book`] in that folder
//! names the holders, so a job that outlives this process still holds its tree. The one [`Carrier`] of the machine
//! reports what it measured and serves the request the vault holds for it, one tree at a time: it asks the vault
//! again, takes the fence, checks the tree, writes the intent, moves the tree out of its place, lets go of the fence,
//! removes it and writes what came of it. The vault is asked before the fence is taken: a launch may hold the vault
//! while it waits for the fence.
//!
//! Nothing here follows a link, and a removal goes from open folder to open folder: a job that lingers and puts a link
//! in its way leads it nowhere. The vault is told opaque keys and never a name or a path.

use core_base::register::Refusal;
use core_base::{Id, Purpose};
use core_pack_api::ContentHash;
use core_rows::scope::{Moment, Place};
use pack_gpu_jobs::fleet::cache::{
    self, Cleared, End, Ended, Found, Inventory, Keep, Pick, Policy, Request, Root, Sample, Served,
    Skip, Stage, Tree, checked_prune,
};
use pack_gpu_jobs::fleet::snapshot::Stamp;
use rustix::fs::{AtFlags, CWD, Dir, FileType, Mode, OFlags, fchmod, openat, statat, unlinkat};
use rustix::path::Arg;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, Metadata, TryLockError};
use std::io::{self, ErrorKind, Write};
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Component, Path, PathBuf};
use std::time::UNIX_EPOCH;

const VOLUME: Purpose = Purpose::new("host.cache.volume");
/// The cache's own folder in a root: the root's marker, the trees being filled and those being removed.
const OWN: &str = ".oneiron-cache";
const MARKER: &str = "root";

/// A template root and the place whose work it serves. Each folder right below it is one warm tree, under the name
/// that orders wish for.
#[derive(Clone, Debug)]
pub struct Mapped {
    pub id: Id,
    pub lane: Place,
    pub path: PathBuf,
}

#[derive(Clone, Debug)]
pub struct Config {
    pub machine: Id,
    /// The folder of the book, this cache's alone.
    pub state: PathBuf,
    pub roots: Vec<Mapped>,
    /// Folders of model files. A tree that shares a file with one of them is never reclaimed.
    pub models: Vec<PathBuf>,
}

/// The vault as this machine's own key reaches it. Every call is judged by the Gate: there is no other key to try.
pub trait Vault {
    /// Whether the copy here holds the orders of every lane: a full copy, under a Grant over the whole vault.
    fn is_whole(&self) -> bool;
    /// `gpu.cache.report`.
    fn report(&mut self, sample: &Sample) -> Result<(), Refusal>;
    /// `gpu.cache.inventory` of this machine, whole, judged at `lane`.
    fn inventory(&mut self, lane: Place) -> Result<Option<Inventory>, Refusal>;
}

#[derive(Debug)]
pub enum Error {
    Io(io::Error),
    /// The folders are not plain, lie in one another, or are not the ones the book was made for.
    Invalid,
    /// Another carrier runs on this machine.
    Busy,
    /// No tree that can be taken so.
    Absent,
    /// The vault refused the report.
    Vault(Refusal),
}

impl From<io::Error> for Error {
    fn from(error: io::Error) -> Error {
        Error::Io(error)
    }
}

/// How a job, by its key, holds a tree.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Hold {
    /// It makes the tree.
    Fills,
    /// A start to come counts on it.
    Booked,
    Uses,
}

/// A folder's inode, and its birth where the volume tells it: a folder made again under the old name is another one.
type Folder = (u64, Option<u64>);

fn folder(meta: &Metadata) -> Folder {
    let born = meta.created().ok();
    let since = born.and_then(|born| born.duration_since(UNIX_EPOCH).ok());
    let nanos = since.and_then(|since| u64::try_from(since.as_nanos()).ok());
    (meta.ino(), nanos)
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Entry {
    root: Id,
    name: String,
    stage: Stage,
    folder: Folder,
    made_at: Moment,
    last_use: Moment,
    uses: u64,
    holds: BTreeMap<Id, Hold>,
}

impl Entry {
    fn held(&self, how: Hold) -> u32 {
        let holds = self.holds.values().filter(|hold| **hold == how);
        u32::try_from(holds.count()).unwrap_or(u32::MAX)
    }
}

/// What must outlive this process.
#[derive(Serialize, Deserialize)]
struct Book {
    machine: Id,
    roots: BTreeMap<Id, Folder>,
    /// How many carriers have run.
    boot: u64,
    /// The last generation given out.
    generation: u64,
    trees: BTreeMap<u64, Entry>,
    /// The request and the generation of a reclaim that has begun and whose outcome is not written.
    intent: Option<(Id, Ended)>,
    served: Option<Served>,
}

/// A handle, not a copy of the book: every call reads it anew, under the fence.
#[derive(Debug)]
pub struct Cache {
    config: Config,
}

struct Fenced<'a> {
    config: &'a Config,
    state: File,
    book: Book,
}

/// Absolute, and made of folders alone: no link on the way, no `..`.
fn is_plain(path: &Path) -> bool {
    let mut parts = path.components();
    let named = parts.next() == Some(Component::RootDir)
        && parts.all(|part| matches!(part, Component::Normal(_)));
    let is_folder = |at: &Path| fs::symlink_metadata(at).is_ok_and(|meta| meta.is_dir());
    named && path.ancestors().all(is_folder)
}

fn sync_folder(path: &Path) -> io::Result<()> {
    File::open(path)?.sync_all()
}

/// Opens a folder from the one that holds it, and never a link.
fn open_folder(dir: impl AsFd, name: impl Arg) -> io::Result<OwnedFd> {
    let plain = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    Ok(openat(dir, name, plain, Mode::empty())?)
}

/// Moves a tree. Its `..` changes with it, so a tree that is kept read-only is writable for that long.
fn move_tree(from: &Path, to: &Path) -> io::Result<()> {
    let tree = File::from(open_folder(CWD, from)?);
    let kept = tree.metadata()?.permissions();
    tree.set_permissions(fs::Permissions::from_mode(kept.mode() | 0o200))?;
    let moved = fs::rename(from, to);
    tree.set_permissions(kept)?;
    moved?;
    let folders = [from.parent(), to.parent()].into_iter().flatten();
    folders.map(sync_folder).collect()
}

impl Cache {
    /// Maps the roots for the first time. The state folder is empty, and each root gets its marker.
    pub fn init(config: Config) -> Result<Cache, Error> {
        let cache = Cache::of(config)?;
        let state = File::open(&cache.config.state)?;
        state.lock()?;
        if fs::read_dir(&cache.config.state)?.next().is_some() {
            return Err(Error::Invalid);
        }
        let mut roots = BTreeMap::new();
        for root in &cache.config.roots {
            let own = root.path.join(OWN);
            match fs::create_dir(&own) {
                Err(error) if error.kind() != ErrorKind::AlreadyExists => return Err(error.into()),
                _ => fs::set_permissions(&own, fs::Permissions::from_mode(0o700))?,
            }
            let marker = own.join(MARKER);
            match File::create_new(&marker) {
                Ok(mut file) => {
                    file.write_all(&root.id.to_stored())?;
                    file.sync_all()?;
                }
                // Mapped before, by an init that was cut short.
                Err(_) if fs::read(&marker)? == root.id.to_stored() => {}
                Err(_) => return Err(Error::Invalid),
            }
            sync_folder(&own)?;
            sync_folder(&root.path)?;
            roots.insert(root.id, folder(&fs::symlink_metadata(&root.path)?));
        }
        let book = Book {
            machine: cache.config.machine,
            roots,
            boot: 0,
            generation: 0,
            trees: BTreeMap::new(),
            intent: None,
            served: None,
        };
        let config = &cache.config;
        Fenced {
            config,
            state,
            book,
        }
        .sync()?;
        Ok(cache)
    }

    pub fn open(config: Config) -> Result<Cache, Error> {
        let cache = Cache::of(config)?;
        let Fenced { book, .. } = cache.fence()?;
        let mapped = cache.config.roots.iter().map(|root| root.id);
        if book.machine != cache.config.machine || !book.roots.into_keys().eq(sorted(mapped)) {
            return Err(Error::Invalid);
        }
        Ok(cache)
    }

    /// No folder may lie in another one: a model folder below a root would look like a tree.
    fn of(config: Config) -> Result<Cache, Error> {
        let roots = config.roots.iter().map(|root| &root.path);
        let all: Vec<&PathBuf> = [&config.state]
            .into_iter()
            .chain(roots)
            .chain(&config.models)
            .collect();
        let apart = |(at, path): (usize, &&PathBuf)| {
            let others = all[..at].iter();
            is_plain(path)
                && !others
                    .copied()
                    .any(|other| path.starts_with(other) || other.starts_with(path))
        };
        let ids = sorted(config.roots.iter().map(|root| root.id));
        if !all.iter().enumerate().all(apart) || ids.len() != config.roots.len() {
            return Err(Error::Invalid);
        }
        Ok(Cache { config })
    }

    /// The use fence: it is held until the value is dropped.
    fn fence(&self) -> Result<Fenced<'_>, Error> {
        let state = File::open(&self.config.state)?;
        state.lock()?;
        self.read(state)
    }

    /// The same, unless another holds it.
    fn free_fence(&self) -> Result<Option<Fenced<'_>>, Error> {
        let state = File::open(&self.config.state)?;
        match state.try_lock() {
            Ok(()) => self.read(state).map(Some),
            Err(TryLockError::WouldBlock) => Ok(None),
            Err(TryLockError::Error(error)) => Err(error.into()),
        }
    }

    fn read(&self, state: File) -> Result<Fenced<'_>, Error> {
        let bytes = fs::read(self.config.state.join("book"))?;
        let (digest, body) = bytes.split_first_chunk::<32>().ok_or(Error::Invalid)?;
        if ContentHash::of(body).0 != *digest {
            return Err(Error::Invalid);
        }
        let book = postcard::from_bytes(body).map_err(|_| Error::Invalid)?;
        let config = &self.config;
        Ok(Fenced {
            config,
            state,
            book,
        })
    }

    /// Takes hold of the tree `name` for the job `holder` until [`Cache::let_go`], and tells where it is. A job that
    /// fills a tree is told an empty folder, and puts it in its place with [`Cache::ready`].
    pub fn take(
        &self,
        root: Id,
        name: &str,
        holder: Id,
        hold: Hold,
        now: Moment,
    ) -> Result<PathBuf, Error> {
        let mut fenced = self.fence()?;
        fenced.look(now)?;
        let mapped = fenced.root(root).ok_or(Error::Absent)?;
        let is_it = |tree: &Entry| (tree.root, tree.name.as_str()) == (root, name);
        let at = if hold == Hold::Fills {
            let mut parts = Path::new(name).components();
            let one = matches!(parts.next(), Some(Component::Normal(part)) if part == name);
            let there = |tree: &Entry| is_it(tree) && tree.stage != Stage::Left;
            if !one || name == OWN || fenced.book.trees.values().any(there) {
                return Err(Error::Absent);
            }
            // A crash right here leaves an empty folder that the book does not know: its number is passed over.
            let mut generation = fenced.book.generation + 1;
            while fs::symlink_metadata(own_place(mapped, generation)).is_ok() {
                generation += 1;
            }
            let at = own_place(mapped, generation);
            fs::create_dir(&at)?;
            let made = Entry {
                root,
                name: name.to_string(),
                stage: Stage::Filling,
                folder: folder(&fs::symlink_metadata(&at)?),
                made_at: now,
                last_use: now,
                uses: 0,
                holds: BTreeMap::from([(holder, hold)]),
            };
            fenced.book.generation = generation;
            fenced.book.trees.insert(generation, made);
            at
        } else {
            let ready = |tree: &&mut Entry| is_it(tree) && tree.stage == Stage::Ready;
            let mut trees = fenced.book.trees.values_mut();
            let tree = trees.find(ready).ok_or(Error::Absent)?;
            if hold == Hold::Uses {
                tree.last_use = now;
                tree.uses += 1;
            }
            tree.holds.insert(holder, hold);
            mapped.path.join(name)
        };
        fenced.sync()?;
        Ok(at)
    }

    /// The tree `name` that `holder` filled is whole: it moves into its place, and jobs may use it. What else `holder`
    /// still fills stays where it is.
    pub fn ready(&self, root: Id, name: &str, holder: Id, now: Moment) -> Result<PathBuf, Error> {
        let mut fenced = self.fence()?;
        fenced.look(now)?;
        let trees = &fenced.book.trees;
        let fills = |tree: &Entry| {
            (tree.root, tree.name.as_str()) == (root, name)
                && tree.stage == Stage::Filling
                && tree.holds.get(&holder) == Some(&Hold::Fills)
        };
        let filled = trees.iter().find(|(_, tree)| fills(tree));
        let (&generation, tree) = filled.ok_or(Error::Absent)?;
        let mapped = fenced.root(tree.root).ok_or(Error::Absent)?;
        let at = mapped.path.join(&tree.name);
        if fs::symlink_metadata(&at).is_ok() {
            return Err(Error::Absent);
        }
        move_tree(&own_place(mapped, generation), &at)?;
        if let Some(tree) = fenced.book.trees.get_mut(&generation) {
            tree.holds.remove(&holder);
            (tree.stage, tree.made_at, tree.last_use) = (Stage::Ready, now, now);
        }
        fenced.sync()?;
        Ok(at)
    }

    /// The job is over: it holds nothing any more. What it was still filling is no warm tree.
    pub fn let_go(&self, holder: Id, now: Moment) -> Result<(), Error> {
        let mut fenced = self.fence()?;
        for tree in fenced.book.trees.values_mut() {
            match tree.holds.remove(&holder) {
                Some(Hold::Fills) if tree.stage == Stage::Filling => tree.stage = Stage::Left,
                Some(Hold::Uses) => tree.last_use = now,
                _ => {}
            }
        }
        fenced.sync()
    }

    /// Every root as it is measured now. The fence is held only to read who holds what: measuring takes long.
    fn roots(&self, now: Moment) -> Result<Vec<Root>, Error> {
        let (trees, stand) = {
            let mut fenced = self.fence()?;
            fenced.look(now)?;
            fenced.sync()?;
            let stand = |root: &Mapped| fenced.root(root.id).is_some();
            let stand: Vec<bool> = self.config.roots.iter().map(stand).collect();
            (fenced.book.trees, stand)
        };
        let models = self.models();
        let mut counted = Inodes::new();
        let mut roots = Vec::new();
        for (root, stands) in self.config.roots.iter().zip(stand) {
            let device = fs::metadata(&root.path).map_or(0, |meta| meta.dev());
            let below = trees.iter().filter(|(_, tree)| tree.root == root.id);
            let mut tell = |(generation, tree): (&u64, &Entry)| {
                let at = place(root, *generation, tree);
                let tally = models.as_ref().ok().and_then(|models| {
                    let tally = measure(&at, models, &mut counted);
                    tally.ok()
                });
                Tree {
                    key: cache::key(&tree.name),
                    generation: *generation,
                    stage: tree.stage,
                    charge: tally.as_ref().map(|tally| tally.bytes),
                    made_at: tree.made_at,
                    last_use: tree.last_use,
                    uses: tree.uses,
                    live: tree.held(Hold::Uses),
                    bookings: tree.held(Hold::Booked),
                    kept: tally.is_some_and(|tally| tally.model),
                }
            };
            roots.push(Root {
                id: root.id,
                volume: Id::of(
                    VOLUME,
                    &[&self.config.machine.to_stored(), &device.to_be_bytes()],
                ),
                lane: root.lane,
                trees: stands.then(|| below.map(&mut tell).collect()),
            });
        }
        Ok(roots)
    }

    /// Every inode in the model folders.
    fn models(&self) -> io::Result<Inodes> {
        let mut found = Inodes::new();
        for path in &self.config.models {
            for meta in below(path) {
                let (_, meta) = meta?;
                found.insert((meta.dev(), meta.ino()));
            }
        }
        Ok(found)
    }

    /// The machine's one carrier. What an earlier one began and did not finish is looked up and told as unknown.
    pub fn carrier(&self, now: Moment) -> Result<Carrier<'_>, Error> {
        let only = File::create(self.config.state.join("carrier"))?;
        match only.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => return Err(Error::Busy),
            Err(TryLockError::Error(error)) => return Err(error.into()),
        }
        let mut fenced = self.fence()?;
        fenced.look(now)?;
        if let Some((request, mut ended)) = fenced.book.intent.take() {
            let tree = fenced.book.trees.get(&ended.generation);
            let found = match tree.map(|tree| tree.stage) {
                _ if fenced.root(ended.root).is_none() => Found::Unseen,
                None => Found::Gone,
                Some(Stage::Left) => Found::Left,
                Some(_) => Found::Untouched,
            };
            ended.end = End::Unknown(found);
            fenced.tell(request, ended, now);
        }
        fenced.book.boot += 1;
        let boot = fenced.book.boot;
        fenced.sync()?;
        Ok(Carrier {
            cache: self,
            boot,
            seq: 0,
            told: None,
            _only: only,
        })
    }
}

fn sorted<T: Ord>(all: impl Iterator<Item = T>) -> BTreeSet<T> {
    all.collect()
}

/// A tree that is ready stands under its name. Any other is in the cache's own folder, where no job looks for one.
fn place(root: &Mapped, generation: u64, tree: &Entry) -> PathBuf {
    match tree.stage {
        Stage::Ready => root.path.join(&tree.name),
        Stage::Filling | Stage::Left => own_place(root, generation),
    }
}

fn own_place(root: &Mapped, generation: u64) -> PathBuf {
    root.path.join(OWN).join(generation.to_string())
}

impl<'a> Fenced<'a> {
    /// Only the renamed file counts: a crash leaves the book as it was before.
    fn sync(&self) -> Result<(), Error> {
        let body = postcard::to_allocvec(&self.book).map_err(|_| Error::Invalid)?;
        let next = self.config.state.join("book.next");
        let mut file = File::create(&next)?;
        file.write_all(&ContentHash::of(&body).0)?;
        file.write_all(&body)?;
        file.sync_all()?;
        fs::rename(next, self.config.state.join("book"))?;
        Ok(self.state.sync_all()?)
    }

    /// The root, while its path still leads to the very folder that was mapped. A volume that is not mounted, or a
    /// folder or a link put in its place, is not an empty root.
    fn root(&self, id: Id) -> Option<&'a Mapped> {
        let config: &'a Config = self.config;
        let root = config.roots.iter().find(|root| root.id == id)?;
        let own = root.path.join(OWN);
        let stands = is_plain(&own)
            && folder(&fs::symlink_metadata(&root.path).ok()?) == *self.book.roots.get(&id)?
            && fs::read(own.join(MARKER)).ok()? == id.to_stored();
        stands.then_some(root)
    }

    /// Brings the book in line with the folders. What it did not know counts as used now.
    fn look(&mut self, now: Moment) -> Result<(), Error> {
        let config = self.config;
        for mapped in &config.roots {
            if self.root(mapped.id).is_none() {
                continue;
            }
            let mut there = BTreeMap::new();
            for entry in fs::read_dir(&mapped.path)? {
                let entry = entry?;
                // This does not follow a link either.
                let meta = entry.metadata()?;
                if let Ok(name) = entry.file_name().into_string()
                    && name != OWN
                    && meta.is_dir()
                {
                    there.insert(name, folder(&meta));
                }
            }
            let mut holds = BTreeMap::new();
            self.book.trees.retain(|generation, tree| {
                if tree.root != mapped.id {
                    return true;
                }
                // It stands in its place: filled and not yet booked so, or to be reclaimed and not yet touched.
                if there.get(&tree.name) == Some(&tree.folder) {
                    there.remove(&tree.name);
                    tree.stage = Stage::Ready;
                    return true;
                }
                let own = fs::symlink_metadata(own_place(mapped, *generation));
                let stays = tree.stage != Stage::Ready && own.is_ok();
                if !stays {
                    holds.insert(tree.name.clone(), std::mem::take(&mut tree.holds));
                }
                stays
            });
            for (name, folder) in there {
                self.book.generation += 1;
                let made = Entry {
                    root: mapped.id,
                    holds: holds.remove(&name).unwrap_or_default(),
                    name,
                    stage: Stage::Ready,
                    folder,
                    made_at: now,
                    last_use: now,
                    uses: 0,
                };
                self.book.trees.insert(self.book.generation, made);
            }
        }
        Ok(())
    }

    /// Writes down what came of one pick. The first one of another request starts the account anew.
    fn tell(&mut self, request: Id, ended: Ended, at: Moment) {
        self.book.intent = None;
        let served = self.book.served.take();
        let mut served = served
            .filter(|served| served.request == request)
            .unwrap_or(Served {
                request,
                at,
                ended: Vec::new(),
            });
        served.at = at;
        served.ended.push(ended);
        self.book.served = Some(served);
    }

    /// Where the tree of `pick` is, when it is still the one that was picked and nothing on this machine holds it.
    fn free(&self, cache: &Cache, pick: &Pick) -> Result<(PathBuf, PathBuf), Skip> {
        let root = self.root(pick.root).ok_or(Skip::Root)?;
        let tree = self.book.trees.get(&pick.generation);
        let same = |tree: &&Entry| {
            (tree.root, cache::key(&tree.name), tree.last_use)
                == (pick.root, pick.key, pick.last_use)
        };
        let tree = tree.filter(same).ok_or(Skip::Changed)?;
        if tree.held(Hold::Uses) > 0 {
            return Err(Skip::Held(Keep::Live));
        }
        if tree.held(Hold::Booked) > 0 {
            return Err(Skip::Held(Keep::Booked));
        }
        if tree.stage == Stage::Filling || !tree.holds.is_empty() {
            return Err(Skip::Held(Keep::Filling));
        }
        let at = place(root, pick.generation, tree);
        let unmeasured = |_| Skip::Held(Keep::Unmeasured);
        let models = cache.models().map_err(unmeasured)?;
        let tally = measure(&at, &models, &mut Inodes::new()).map_err(unmeasured)?;
        if tally.model {
            return Err(Skip::Held(Keep::Protected));
        }
        Ok((at, own_place(root, pick.generation)))
    }
}

type Inodes = BTreeSet<(u64, u64)>;

/// Everything at and below `top` with what the folder says of it. No link is followed.
fn below(top: &Path) -> impl Iterator<Item = io::Result<(PathBuf, Metadata)>> {
    let mut left = vec![top.to_path_buf()];
    std::iter::from_fn(move || {
        let path = left.pop()?;
        let mut look = || -> io::Result<Metadata> {
            let meta = fs::symlink_metadata(&path)?;
            if meta.is_dir() {
                for entry in fs::read_dir(&path)? {
                    left.push(entry?.path());
                }
            }
            Ok(meta)
        };
        let meta = look();
        Some(meta.map(|meta| (path, meta)))
    })
}

struct Tally {
    bytes: u64,
    /// It shares a folder or a file with a model folder.
    model: bool,
}

/// The bytes that so many blocks take on the disk, whatever length the file claims.
fn bytes_of(blocks: u64) -> u64 {
    blocks * 512
}

/// Measures one tree. A file with several links counts once in all of `counted`.
fn measure(top: &Path, models: &Inodes, counted: &mut Inodes) -> io::Result<Tally> {
    let device = fs::symlink_metadata(top)?.dev();
    let mut tally = Tally {
        bytes: 0,
        model: false,
    };
    for found in below(top) {
        let (_, meta) = found?;
        if meta.dev() != device {
            return Err(io::Error::other("another volume is mounted in the tree"));
        }
        let inode = (meta.dev(), meta.ino());
        tally.model |= models.contains(&inode);
        if meta.is_dir() || meta.nlink() == 1 || counted.insert(inode) {
            tally.bytes += bytes_of(meta.blocks());
        }
    }
    Ok(tally)
}

/// Removes `name` from the open folder `dir` with everything below it, and adds up what each removal gives back: a file
/// with another link gives nothing. False: it was stopped, and the rest stands.
fn remove(
    dir: &OwnedFd,
    name: impl Arg + Copy,
    stop: &dyn Fn() -> bool,
    freed: &mut u64,
) -> io::Result<bool> {
    if stop() {
        return Ok(false);
    }
    let meta = statat(dir, name, AtFlags::SYMLINK_NOFOLLOW)?;
    let is_folder = FileType::from_raw_mode(meta.st_mode as _) == FileType::Directory;
    let how = if is_folder {
        let folder = open_folder(dir, name)?;
        // A mirror is kept read-only.
        fchmod(&folder, Mode::RWXU)?;
        for entry in Dir::read_from(&folder)? {
            let entry = entry?;
            let below = entry.file_name();
            if below != c"." && below != c".." && !remove(&folder, below, stop, freed)? {
                return Ok(false);
            }
        }
        AtFlags::REMOVEDIR
    } else {
        AtFlags::empty()
    };
    unlinkat(dir, name, how)?;
    if is_folder || meta.st_nlink == 1 {
        *freed += bytes_of(meta.st_blocks as u64);
    }
    Ok(true)
}

/// The one that reports and reclaims on this machine. A supervisor calls [`Carrier::turn`] at every tick.
#[derive(Debug)]
pub struct Carrier<'a> {
    cache: &'a Cache,
    boot: u64,
    seq: u64,
    /// This carrier's last report, and the Settings it was read back with.
    told: Option<Option<Policy>>,
    _only: File,
}

impl Carrier<'_> {
    /// One tick: a report when one is due, the request that stands, and a report of what came of it. `stop` is asked
    /// before every pick and every file: a pause ends the work within the tick, wherever it is.
    pub fn turn(
        &mut self,
        now: Moment,
        membership: u64,
        vault: &mut dyn Vault,
        stop: &dyn Fn() -> bool,
    ) -> Result<(), Error> {
        let mut own = self.own(vault);
        if self.is_due(own.as_ref()) {
            own = self.report(now, membership, vault)?;
        }
        let Some(request) = own.and_then(|own| own.request) else {
            return Ok(());
        };
        if self.serve(&request, now, vault, stop)? {
            self.report(now, membership, vault)?;
        }
        Ok(())
    }

    /// The home machine plans by the Settings of the last report, so a change of them is told at once. A machine
    /// that may not read its own list reports once and does no more.
    fn is_due(&self, own: Option<&Inventory>) -> bool {
        let Some(own) = own else {
            return self.told.is_none();
        };
        own.stale || own.age_ms >= own.policy.every_ms || self.told != Some(Some(own.policy))
    }

    /// This machine's own list, at the first lane where its Grant answers.
    fn own(&self, vault: &mut dyn Vault) -> Option<Inventory> {
        let mut lanes = self.cache.config.roots.iter().map(|root| root.lane);
        lanes.find_map(|lane| vault.inventory(lane).ok().flatten())
    }

    fn report(
        &mut self,
        now: Moment,
        membership: u64,
        vault: &mut dyn Vault,
    ) -> Result<Option<Inventory>, Error> {
        self.seq += 1;
        let sample = Sample {
            stamp: Stamp {
                machine: self.cache.config.machine,
                membership,
                boot: self.boot,
                seq: self.seq,
                at: now,
            },
            roots: self.cache.roots(now)?,
            served: self.cache.fence()?.book.served,
        };
        vault.report(&sample).map_err(Error::Vault)?;
        let own = self.own(vault);
        self.told = Some(own.as_ref().map(|own| own.policy));
        Ok(own)
    }

    /// Tries every pick of the request once. True: there is something to tell.
    fn serve(
        &self,
        request: &Request,
        now: Moment,
        vault: &mut dyn Vault,
        stop: &dyn Fn() -> bool,
    ) -> Result<bool, Error> {
        let served = self.cache.fence()?.book.served;
        let served = served.filter(|served| served.request == request.id);
        let tried: BTreeSet<u64> = served
            .iter()
            .flat_map(|served| &served.ended)
            .map(|ended| ended.generation)
            .collect();
        let mut any = false;
        for pick in &request.picks {
            if tried.contains(&pick.generation) {
                continue;
            }
            any = true;
            let end = match self.clear(request.id, pick, vault, stop) {
                Ok(cleared) => self.reclaim(cleared, now, stop)?,
                Err(skip) => End::Skipped(skip),
            };
            let mut fenced = self.cache.fence()?;
            if let End::Freed { .. } = end {
                fenced.book.trees.remove(&pick.generation);
            }
            fenced.tell(request.id, ended(pick, end), now);
            fenced.sync()?;
        }
        Ok(any)
    }

    /// Asks the vault once more, at the lane of the root.
    fn clear<'a>(
        &self,
        request: Id,
        pick: &'a Pick,
        vault: &mut dyn Vault,
        stop: &dyn Fn() -> bool,
    ) -> Result<Cleared<'a>, Skip> {
        if stop() {
            return Err(Skip::Paused);
        }
        let mut roots = self.cache.config.roots.iter();
        let root = roots.find(|root| root.id == pick.root).ok_or(Skip::Root)?;
        let now = vault.inventory(root.lane).map_err(|_| Skip::Authority)?;
        checked_prune(request, pick, now.as_ref().filter(|_| vault.is_whole()))
    }

    /// Reclaims one tree the vault cleared. The intent is on the disk before the tree is touched.
    fn reclaim(
        &self,
        cleared: Cleared<'_>,
        now: Moment,
        stop: &dyn Fn() -> bool,
    ) -> Result<End, Error> {
        let pick = cleared.pick();
        let Some(mut fenced) = self.cache.free_fence()? else {
            return Ok(End::Skipped(Skip::Fenced));
        };
        fenced.look(now)?;
        let (at, own) = match fenced.free(self.cache, pick) {
            Ok(places) => places,
            Err(skip) => return Ok(End::Skipped(skip)),
        };
        let intent = ended(pick, End::Unknown(Found::Untouched));
        fenced.book.intent = Some((cleared.request(), intent));
        if let Some(tree) = fenced.book.trees.get_mut(&pick.generation) {
            tree.stage = Stage::Left;
        }
        fenced.sync()?;
        let moved = if at == own {
            Ok(())
        } else {
            move_tree(&at, &own)
        };
        // No job finds it any more, so none has to wait while it is removed.
        drop(fenced);
        let mut bytes = 0;
        let whole = moved.and_then(|()| {
            let folder = open_folder(CWD, own.parent().unwrap_or(&own))?;
            remove(
                &folder,
                own.file_name().unwrap_or_default(),
                stop,
                &mut bytes,
            )
        });
        Ok(match whole {
            Ok(true) => End::Freed { bytes },
            Ok(false) | Err(_) => End::Cut { bytes },
        })
    }
}

fn ended(pick: &Pick, end: End) -> Ended {
    Ended {
        root: pick.root,
        key: pick.key,
        generation: pick.generation,
        end,
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    use std::process::Command;

    const TOP: &str = "CACHE_MEASURE_GUARD_TOP";
    const SUB: &str = "CACHE_MEASURE_GUARD_SUB";

    // A reclaim must not cross into a mounted volume inside its tree.
    #[test]
    fn measuring_a_tree_with_a_mounted_volume_inside_refuses_it() {
        if let Ok(top) = std::env::var(TOP) {
            // This run is already in its own user and mount namespace (`unshare -rm`
            // below): mount the other volume, then measure as a caller measures.
            let sub = PathBuf::from(std::env::var(SUB).expect("the mounted folder is named"));
            let source = CString::new("tmpfs").expect("a volume name");
            let target = CString::new(sub.as_os_str().as_bytes()).expect("a folder name");
            let kind = CString::new("tmpfs").expect("a volume kind");
            // SAFETY: the three C strings live through mount; tmpfs accepts a null options pointer.
            let mounted = unsafe {
                libc::mount(
                    source.as_ptr(),
                    target.as_ptr(),
                    kind.as_ptr(),
                    0,
                    std::ptr::null(),
                )
            };
            assert_eq!(
                mounted,
                0,
                "tmpfs mounts at {}: {}",
                sub.display(),
                io::Error::last_os_error()
            );
            let top = Path::new(&top);
            assert_ne!(
                fs::symlink_metadata(top).expect("the tree").dev(),
                fs::symlink_metadata(&sub)
                    .expect("the mounted folder")
                    .dev(),
                "no other volume is mounted inside the tree"
            );
            std::fs::write(sub.join("on another volume"), b"x")
                .expect("a file on the other volume");
            let refused = measure(top, &Inodes::new(), &mut Inodes::new())
                .err()
                .expect("measuring crossed into the mounted volume");
            assert!(
                refused
                    .to_string()
                    .contains("another volume is mounted in the tree"),
                "{refused}"
            );
            return;
        }

        let dir = tempfile::tempdir().expect("a folder");
        let top = dir.path().join("tree");
        let sub = top.join("sub");
        std::fs::create_dir_all(&sub).expect("a tree with a folder inside it");
        std::fs::write(top.join("in the tree"), b"x").expect("a file in the tree");
        let exe = std::env::current_exe().expect("this test program");
        let out = Command::new("unshare")
            .args([
                "-rm",
                exe.to_str().expect("this test program's path"),
                "measuring_a_tree_with_a_mounted_volume_inside_refuses_it",
                "--nocapture",
                "--test-threads=1",
            ])
            .env(TOP, &top)
            .env(SUB, &sub)
            .output()
            .expect("unshare runs the mounted measure");
        assert!(
            out.status.success(),
            "the mounted measure was not refused: {}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
    }
}
