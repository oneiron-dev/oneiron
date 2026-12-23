//! The git bridge (pack brief `git-bridge`): what a stock git peer reads and writes. Refs are rows and git objects
//! are large bytes (CHOICE[GIT-1]); a push is one commit of the Gate. This build holds the pure modules ported ahead
//! of it and the first body: the refs read through the caller's view, the ref moves of a push whose objects are
//! already here, and the origin's move. The half that runs stock git is an organ no host starts yet
//! (CHOICE[GIT-2], NEEDS[NEW organ host]); staged pack bytes in a verb's input wait for G3.
//! Every name the pack declares, or names for a later build, is a constant here; the forms are in [`forms`].

pub mod advertisement_rewrite;
pub mod body;
pub mod cgi_response_head;
pub mod conflict_tree_drawing;
pub mod declaration;
pub mod door_window_records;
pub mod exchange_idle_clock;
pub mod export_tree_plan;
pub mod forms;
pub mod http_backend_invocation;
pub mod lfs_batch_wire;
pub mod lfs_path_rules;
pub mod pre_receive_hook;
pub mod push_ref_requests;
pub mod ref_landing_rules;
pub mod repository_maintenance;
pub mod served_repository_name;
pub mod worktree;

#[cfg(test)]
mod tests;

pub use body::{GitBody, body};
pub use declaration::declaration;

/// Every form the declaration names, with its Rust type: the door reads the verbs' arguments as JSON through them.
pub fn forms<W: core_pack_api::FormWalker>(w: &mut W) {
    forms::walk(w)
}

use core_pack_api::base::register::Name;

/// The pack's name. Its crate is `pack-git-bridge`; every declared name sits under `git`.
pub const PACK: Name = Name::new("git");

/// The effect of the pack's writes: its own rows.
pub const EFFECT_ROWS: Name = Name::new("git.rows");
/// The effect of `git.mirror.push` (named; declared with the mirror, G7).
pub const EFFECT_SENT_OUTSIDE: Name = Name::new("git.sent_outside");

pub mod kinds {
    use core_pack_api::base::register::Name;
    /// A repository's origin: the machine that is its origin and the origin's number. Table `git.origin`, keyed by
    /// the repository's stored id, written FROM the repository's row (`code.repository`): its erase takes it.
    pub const ORIGIN: Name = Name::new("git.origin");
    /// A ref of a repository: its full name to a git id. Table `git.ref`, keyed `<repository stored id>/<ref name>`,
    /// written FROM the repository's row.
    pub const REF: Name = Name::new("git.ref");
    /// A git commit the vault still needs. Table `git.keep`, keyed `<repository stored id>/<git id>`, written FROM
    /// the repository's row (what needs it is named in the row). Only what brings the objects writes one (the
    /// export, a push's pack: G32, G3); no verb of this build does, so a push reads none yet.
    pub const KEEP: Name = Name::new("git.keep");
    /// Named for a later build (G3): a set of git objects as large bytes.
    pub const PACK_BYTES: Name = Name::new("git.pack");
    /// Named for a later build: a commit of `code` and the git commit it was exported as or imported from.
    pub const MAP: Name = Name::new("git.map");
    /// A large file of a repository: git's id (a SHA-256), its length and the Store's hash of the same bytes, which
    /// the row uses. Table `git.lfs`, keyed `<repository stored id>/<fingerprint of the id>`, written FROM the
    /// repository's row: its erase takes the row, and the bytes go with the last row that uses them.
    pub const LFS: Name = Name::new("git.lfs");
    /// Named for a later build (G7): a mirror outside.
    pub const MIRROR: Name = Name::new("git.mirror");
    /// A worktree a seat asked for (`git.worktree`): the repository's folder, the branch, the worktree's folder, who
    /// asked and how the making reads. Table `git.worktree_kept`, keyed by the worktree's folder, at the act's place.
    pub const WORKTREE: Name = Name::new("git.worktree_kept");
    /// Which worktree a request sent to the host's port belongs to, by the act it was sent under.
    pub const WORKTREE_SENT: Name = Name::new("git.worktree_sent");
}

pub mod verbs {
    use core_pack_api::base::register::Name;
    /// Read: the refs of a repository the caller is shown, whose objects are here.
    pub const REFS: Name = Name::new("git.refs");
    /// Write: the ref moves of one push, in one commit, expecting the origin's number. The Owner's own direct push
    /// moves and deletes standing refs as they are; anyone else's move of a standing ref or delete is refused here
    /// (`git.needs_push_force`): this build holds no commit graph, so it cannot tell a fast-forward from a rewrite.
    pub const PUSH: Name = Name::new("git.push");
    /// Write: any ref moves of one push (a rewrite or a delete among them), in one commit. It declares the core's
    /// guarded effect on a protected ref, so Check-in asks at every call until the Owner relaxes that guard.
    pub const PUSH_FORCE: Name = Name::new("git.push.force");
    /// Write, an Owner's act: the repository's origin moves to a machine; its number grows by one.
    pub const ORIGIN_MOVE: Name = Name::new("git.origin.move");
    /// Write: one large file's bytes, checked against the SHA-256 and the size they claim.
    pub const LFS_PUT: Name = Name::new("git.lfs.put");
    /// Read: a stretch of a large file's bytes.
    pub const LFS_GET: Name = Name::new("git.lfs.get");
    /// Read: whether a large file with an id and a size is here.
    pub const LFS_VERIFY: Name = Name::new("git.lfs.verify");
    /// Write: a worktree of a repository on the machine whose door is asked, on a new branch of the caller's own,
    /// made by stock git through the host's process port (`program.process`) at the host's next turn. A commit in it
    /// is on that branch in the repository (git's worktrees share the repository's refs and objects).
    pub const WORKTREE: Name = Name::new("git.worktree");
    /// Read: the worktree kept under a folder, and how its making reads (`making`, `made`, `failed`, `cut`).
    pub const WORKTREE_READ: Name = Name::new("git.worktree.read");
    /// The entry only the core calls: what became of the making.
    pub const WORKTREE_OUTCOME: Name = Name::new("git.worktree.outcome");
    /// Named for later builds (section 2 of the brief); not declared in this one.
    pub const FETCH: Name = Name::new("git.fetch");
    pub const LFS_BATCH: Name = Name::new("git.lfs.batch");
    pub const EXPORT: Name = Name::new("git.export");
    pub const IMPORT: Name = Name::new("git.import");
    pub const MIRROR_SET: Name = Name::new("git.mirror.set");
    pub const MIRROR_PUSH: Name = Name::new("git.mirror.push");
    pub const MIRROR_SETTLED: Name = Name::new("git.mirror.settled");
    pub const MIRROR_SYNC: Name = Name::new("git.mirror.sync");
    pub const MAINTAIN: Name = Name::new("git.maintain");
}

/// The verbs of other packs this one calls (their names files).
pub mod leaned {
    use core_pack_api::base::register::Name;
    /// The kind of a repository's row (`code`, an Entity in Memory's entity table).
    pub use forms_code_history::kinds::REPOSITORY as CODE_REPOSITORY;
    /// `queue.withdraw` (`merge-queue`): the undo the brief names for `git.push` once a push is a change (G3).
    pub const QUEUE_WITHDRAW: Name = Name::new("queue.withdraw");
    /// The host's port that runs one program on this machine (offered by the pack `program`; the host fills it), and
    /// its one operation: stock git runs through it.
    pub const PROCESS_PORT: Name = Name::new("program.process");
    pub const PROCESS_RUN: Name = Name::new("program.process.run");
}

/// The request a making of a worktree sends through the host's port: the machine's own marker host (no host of the
/// network), its method and path.
pub mod request {
    pub const HOST: &str = "@this-machine";
    pub const METHOD: &str = "POST";
    pub const PATH: &str = "/git/worktree";
}

pub mod keys {
    use core_pack_api::base::register::Name;
    // Named for later builds (section 2 of the brief); no code of this build reads one, so none is declared.
    pub const MIRROR_STRATEGY: Name = Name::new("git.mirror.strategy");
    pub const MIRROR_SEND_MARKED_KEYS: Name = Name::new("git.mirror.send_marked_keys");
    pub const MIRROR_EVERY: Name = Name::new("git.mirror.every");
    pub const MIRROR_MISSING_LISTED: Name = Name::new("git.mirror.missing_listed");
    pub const LFS_NEEDED_TO_BUILD: Name = Name::new("git.lfs.needed_to_build");
    pub const LFS_BATCH_OBJECTS: Name = Name::new("git.lfs.batch_objects");
    pub const MAINTAIN_EVERY: Name = Name::new("git.maintain.every");
}

pub mod words {
    use core_pack_api::base::register::Name;
    pub const PUSHED: Name = Name::new("git.pushed");
    pub const ORIGIN_MOVED: Name = Name::new("git.origin_moved");
    pub const LFS_STORED: Name = Name::new("git.lfs_stored");
    pub const RECEIPTS: &[Name] = &[PUSHED, ORIGIN_MOVED, LFS_STORED];
    /// A ref write that expects an origin number other than the repository's, or where no origin is set.
    pub const NOT_ORIGIN_HERE: Name = Name::new("git.not_origin_here");
    /// A ref move whose old id is not the ref's id now (another push moved it first).
    pub const REF_MOVED: Name = Name::new("git.ref_moved");
    /// A push the ref rules refuse (a name outside git's grammar, a ref twice, `refs/replace/`, an object not here).
    pub const REF_REFUSED: Name = Name::new("git.ref_refused");
    /// A move of a standing ref or a delete sent to `git.push`: `git.push.force` carries it, and asks first.
    pub const NEEDS_PUSH_FORCE: Name = Name::new("git.needs_push_force");
    /// An Owner's verb called by someone else, or by a body inside an Owner's act.
    pub const NOT_THE_OWNER: Name = Name::new("git.not_the_owner");
    pub const NOT_THERE: Name = Name::new("git.not_there");
    pub const INVALID: Name = Name::new("git.invalid");
    /// A large file's bytes whose length or SHA-256 is not what its pointer claims.
    pub const LFS_DIGEST_DIFFERS: Name = Name::new("git.lfs_digest_differs");
    /// `git.worktree` named a folder that is not absolute, a branch outside git's grammar, or a base that is no
    /// revision's name: nothing is sent to the host.
    pub const WORKTREE_REFUSED: Name = Name::new("git.worktree_refused");
    /// `git.worktree.read` of a folder no worktree is kept under.
    pub const NO_SUCH_WORKTREE: Name = Name::new("git.no_such_worktree");
    pub const ERRORS: &[Name] = &[NOT_ORIGIN_HERE, REF_MOVED, REF_REFUSED, NEEDS_PUSH_FORCE, NOT_THE_OWNER, NOT_THERE, INVALID, LFS_DIGEST_DIFFERS, WORKTREE_REFUSED, NO_SUCH_WORKTREE];
    /// Named for a later build (G7, G97).
    pub const MIRROR_HAS_MARKED_KEY: Name = Name::new("git.mirror_has_marked_key");
}
