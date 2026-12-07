//! Code work areas (`workspace`): a folder of real files on one machine, made from code the vault keeps, for a tool
//! that needs paths. The pack decides how an area is made, who holds it and when it may go; the lease is Run's and
//! the try is `tasks`' (CHOICE[CWS-1]: the pack keeps no holder, fence number or clock of its own). An area is a ROW:
//! its state, its task and try, the commit it was opened at, why it is kept. The folder is the Store's (need G38).
//! Every name the pack declares is a constant here; the forms other packs build against are in [`forms`].

pub mod blueprint;
pub mod blueprint_values;
pub mod body;
pub mod declaration;
pub mod folder;
pub mod forms;
pub mod leaned;
pub mod save_plan;
pub mod teardown;

#[cfg(test)]
mod tests;

pub use body::{WorkspaceBody, body};
pub use declaration::declaration;

/// Every form a door reads as JSON, with its Rust type.
pub fn forms<W: core_pack_api::FormWalker>(w: &mut W) {
    forms::walk(w)
}

use core_pack_api::base::register::Name;

/// The pack's name. Its crate is `pack-code-workspace`; every declared name sits under `workspace`.
pub const PACK: Name = Name::new("workspace");

/// The one effect of the pack's writes: its own rows.
pub const EFFECT_ROWS: Name = Name::new("workspace.rows");
/// The effect of `workspace.drop`: a folder whose changes were not saved is deleted (data with no copy).
pub const EFFECT_UNSAVED_DELETED: Name = Name::new("workspace.unsaved_deleted");

pub mod kinds {
    use core_pack_api::base::register::Name;
    /// An area: a row of the table `workspace.area`, keyed by the area's stored id, written FROM the repository's row
    /// (so a reader who is not shown the repository is not shown the area, and the repository's erase takes it).
    pub const AREA: Name = Name::new("workspace.area");
    /// A folder area: a folder's files in one row (a folder is a row), keyed by the area's stored id, at the place of
    /// the fill. It declares no reader rule: only this pack's verbs read it, each by the caller's Grant.
    pub const FOLDER: Name = Name::new("workspace.folder");
}

pub mod verbs {
    use core_pack_api::base::register::Name;
    pub const LIST: Name = Name::new("workspace.list");
    pub const READ: Name = Name::new("workspace.read");
    pub const OPEN: Name = Name::new("workspace.open");
    pub const ADOPT: Name = Name::new("workspace.adopt");
    pub const SAVE: Name = Name::new("workspace.save");
    pub const CLOSE: Name = Name::new("workspace.close");
    pub const DROP: Name = Name::new("workspace.drop");
    /// The job's verb: for each area whose try is no longer open, save, then close; kept with the reason when not.
    pub const SALVAGE: Name = Name::new("workspace.salvage");
    /// The entry of the work `workspace.fill` (only the core calls it): asks the area's filler to lay the version.
    pub const FILL: Name = Name::new("workspace.fill");
    /// A folder is a row: a seat's folder laid into a new folder area by the filler of plain files.
    pub const FOLDER_FILL: Name = Name::new("workspace.folder.fill");
    /// The holder hands the folder in again: the changed files are written into the row.
    pub const FOLDER_SAVE: Name = Name::new("workspace.folder.save");
    /// One file of a folder area, as its row holds it.
    pub const FOLDER_READ: Name = Name::new("workspace.folder.read");
}

/// The port `workspace.form` this pack offers: how an area's folder is laid, compared and read back. `git-bridge`
/// fills it for a git checkout; this pack fills it for plain files once a folder the Store knows exists (G38).
pub mod port {
    use core_pack_api::base::register::Name;
    pub const FORM: Name = Name::new("workspace.form");
    /// Lay a version (a commit of a repository) into the area's folder.
    pub const LAY: Name = Name::new("workspace.form.lay");
    /// Say which files changed since the commit the area was opened at.
    pub const CHANGED: Name = Name::new("workspace.form.changed");
    /// Read the changed files back, as large bytes staged in the calling act.
    pub const READ_BACK: Name = Name::new("workspace.form.read_back");
    pub const FORM_LAY: Name = Name::new("workspace.form.lay_request");
    pub const FORM_LAID: Name = Name::new("workspace.form.laid");
    pub const FORM_CHANGED: Name = Name::new("workspace.form.changed_request");
    pub const FORM_CHANGED_SINCE: Name = Name::new("workspace.form.changed_since");
    pub const FORM_READ_BACK: Name = Name::new("workspace.form.read_back_request");
    pub const FORM_READ_BACKS: Name = Name::new("workspace.form.read_back_answer");
    /// The filler of plain files: this pack (G38). The filler of a git checkout: the pack `git` (`git-bridge`).
    pub const FILLER_FILES: Name = crate::PACK;
    pub const FILLER_GIT: Name = Name::new("git");
}

pub mod keys {
    use core_pack_api::base::register::Name;
    /// `files` (plain files, this pack's filler) or `git` (a checkout, `git-bridge`'s filler). At the vault and a project.
    pub const FORM: Name = Name::new("workspace.form");
    pub const FORM_FILES: &str = "files";
    pub const FORM_GIT: &str = "git";
    /// `save_then_delete` or `keep`: what the salvage does with an area whose try ended. At the vault alone (the job reads it).
    pub const AT_END: Name = Name::new("workspace.at_end");
    pub const AT_END_SAVE_THEN_DELETE: &str = "save_then_delete";
    pub const AT_END_KEEP: &str = "keep";
    /// The cadence of `workspace.salvage` (`every_ms`; a minute by default). Vault.
    pub const SALVAGE_EVERY: Name = Name::new("workspace.salvage.every");
    /// Per mille of the machine's disk the areas may take; 1000 is no bound. Vault. Read when G38 lands.
    pub const DISK_SHARE: Name = Name::new("workspace.disk.share");
}

pub mod words {
    use core_pack_api::base::register::Name;
    pub const OPENED: Name = Name::new("workspace.opened");
    pub const FILLED: Name = Name::new("workspace.filled");
    pub const SAVED: Name = Name::new("workspace.saved");
    pub const KEPT: Name = Name::new("workspace.kept");
    pub const ADOPTED: Name = Name::new("workspace.adopted");
    pub const CLOSED: Name = Name::new("workspace.closed");
    pub const DROPPED: Name = Name::new("workspace.dropped");
    pub const RECEIPTS: [Name; 7] = [OPENED, FILLED, SAVED, KEPT, ADOPTED, CLOSED, DROPPED];

    /// The area's folder is on another machine (G13: a verb is not passed to that machine).
    pub const NOT_ON_THIS_MACHINE: Name = Name::new("workspace.not_on_this_machine");
    /// The caller does not hold the open try the area is held by.
    pub const HELD_BY_ANOTHER: Name = Name::new("workspace.held_by_another");
    /// The changed files could not be read back and written as forks; the area is kept with the reason.
    pub const SAVE_FAILED: Name = Name::new("workspace.save_failed");
    /// The disk share is spent (`workspace.disk.share`).
    pub const DISK_FULL: Name = Name::new("workspace.disk_full");
    /// No such area, or not shown to this caller.
    pub const NOT_THERE: Name = Name::new("workspace.not_there");
    /// An input that breaks a rule of its form, or a state the verb does not act on.
    pub const INVALID: Name = Name::new("workspace.invalid");
    /// The task named holds no open try of the caller's (an area is opened and adopted only by that try's holder).
    pub const NO_OPEN_TRY: Name = Name::new("workspace.no_open_try");
    /// An area is opened at the repository's place: a task read at a wider place may sit outside the repository's
    /// project, where the job (which reads at the row's place) is not shown it and would keep a live area.
    pub const OUTSIDE_THE_REPOSITORY: Name = Name::new("workspace.outside_the_repository");
    /// The declared refusals: the words some code ends in. `NOT_ON_THIS_MACHINE` (G13) and `DISK_FULL` (G38) are named
    /// for the packs that lean on this one and are declared when code answers them.
    pub const ERRORS: [Name; 6] = [HELD_BY_ANOTHER, SAVE_FAILED, NOT_THERE, INVALID, NO_OPEN_TRY, OUTSIDE_THE_REPOSITORY];
}
