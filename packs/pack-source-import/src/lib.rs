//! The **import** pack: material made outside the vault (an export of another tool's history, a folder of text
//! files, a dropped transcript) comes in as evidence: once for each id the source gave an item, at the importer's
//! place, and a batch can be undone.
//!
//! A host adds the pack with two calls: [`declaration`] (the data the core carries it by) and [`body`] (the compiled
//! body). Every name the pack declares is a constant of this file. The decoders and parsers are the pure modules
//! below (values in, values out; `PORTED.md` says which old file each stands for). The body calls the history
//! decoders, the archive check, the note's front matter, the transcript, provider and documents readers and the OKF
//! form. NOT called by the body yet, kept with their cases for the build that lands them: `speech_steps` (a
//! recording's steps wait for the model ports), `normalized::exports` (the nine export layouts that are not wired)
//! and the screen events' normaliser (`normalized::ag_ui`).

pub mod archive_precheck;
pub mod history;
pub mod ingest_error;
pub mod normalized;
pub mod note_markdown;
pub mod okf_form;
pub mod session;
pub mod speech_steps;

mod body;
mod declaration;
pub mod forms;

#[cfg(test)]
mod tests;

pub use body::ImportBody;
pub use declaration::{RESCAN_EVERY_MS, VERSION, declaration};

use core_pack_api::base::fingerprint::Purpose;
use core_pack_api::base::register::Name;

/// The pack's own name: every name it declares sits under it.
pub const PACK: Name = Name::new("import");

/// Its kinds of row. Each plain kind is a table of its own, of the same name.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// A file handed in, as large bytes, until a run or a discard takes it. No word of it is in the row.
    pub const UPLOAD: Name = Name::new("import.upload");
    /// Where material comes from: the adapter, whether it stays attached, its state.
    pub const SOURCE: Name = Name::new("import.source");
    /// One run of an import: its source, its counts, its state.
    pub const BATCH: Name = Name::new("import.batch");
    /// One item of a source, by the source's own id for it: the row it became, its state, its batch. It stays
    /// after an erase of that row, with ids alone, so that an erased item does not land again from that source.
    pub const ITEM: Name = Name::new("import.item");
    /// A tool call found in an imported history (a send, a run of a command): which turn of the document called
    /// which tool, keyed under the document and erased with it. Inert: nothing hears it and no job is armed for it.
    pub const FOUND_CALL: Name = Name::new("import.found_call");
    /// The hash of a document's text as it landed, keyed under the document: by it a run knows the same words.
    /// It goes with the document's erase, so nothing made from erased words stays.
    pub const LANDED: Name = Name::new("import.landed");
    /// What an item became: an Entity with a text document, its original as large bytes. It is source content.
    pub const DOCUMENT: Name = Name::new("import.document");
    /// Native session ledger: content-free ids, hashes and room links for `import.session`, staying after an erase.
    pub const SESSION_LEDGER: Name = Name::new("import.session_ledger");
}

/// Its verbs. Each is also the power a caller's Grant must name.
pub mod verbs {
    use core_pack_api::base::register::Name;
    pub const UPLOAD_PUT: Name = Name::new("import.upload.put");
    pub const UPLOAD_DISCARD: Name = Name::new("import.upload.discard");
    pub const SOURCE_ATTACH: Name = Name::new("import.source.attach");
    pub const SOURCE_DETACH: Name = Name::new("import.source.detach");
    pub const RUN: Name = Name::new("import.run");
    /// The dry run: what `import.run` of the same input would do; nothing is written.
    pub const PLAN: Name = Name::new("import.plan");
    pub const BATCH_UNDO: Name = Name::new("import.batch.undo");
    pub const READ: Name = Name::new("import.read");
    /// The caller's own view at the call's place as an Open Knowledge Format bundle (one zip).
    pub const OKF_WRITE: Name = Name::new("import.okf.write");
    /// The check of an archive before a byte of it is inflated, for a pack that reads an archive itself.
    pub const ARCHIVE_CHECK: Name = Name::new("import.archive.check");
    /// Import or resume one whole coding-agent session through Talk's keeper.
    pub const SESSION: Name = Name::new("import.session");
}

/// Its Setting keys.
pub mod keys {
    use core_pack_api::base::register::Name;
    /// The bounds of the parsers (a map: `note_bytes`, `record_bytes`, `hook_log_bytes`, `title_bytes`). The map names
    /// none by default, and one it does not name is no bound; an item past one that is set is left out with its reason.
    pub const PARSE_BOUNDS: Name = Name::new("import.parse.bounds");
    /// The cadence of the rescan job.
    pub const RESCAN_EVERY: Name = Name::new("import.rescan.every");
    /// The most entries an archive may declare before the import refuses and names this key. Not set by default: an
    /// archive may hold any number.
    pub const ARCHIVE_ENTRIES_ASK: Name = Name::new("import.archive.entries_ask");
    /// Whether a tool call found in an imported history lands as an inert row (`import.found_call`), as it does by
    /// default. Off, the calls are counted in the run's answer and no row of them is written.
    pub const TOOLS_LAND: Name = Name::new("import.tools.land");
    /// How far what one attached source brings is trusted, `standard` until it is set: one value at the row of each
    /// source ([`super::kinds::SOURCE`]), and none that covers two.
    pub const SOURCE_LEVEL: Name = Name::new("import.source.level");
}

/// The job that rescans every standing source another pack fills: new lands, changed supersedes, gone retracts.
/// Also the name of its verb: called by hand it rescans the sources of the call's place alone.
pub const JOB_RESCAN: Name = Name::new("import.rescan");

/// The port a source's adapter fills when it is another pack: `describe`, `list`, `read`.
pub mod port {
    use core_pack_api::base::register::Name;
    pub const SOURCE: Name = Name::new("import.source");
    pub const DESCRIBE: Name = Name::new("describe");
    pub const LIST: Name = Name::new("list");
    pub const READ: Name = Name::new("read");
}

/// The one effect its writes reach: rows of the import change. Unguarded.
pub const EFFECT_IMPORT_ROWS: Name = Name::new("import.import_rows");

/// The purposes of its ids.
pub mod purposes {
    use super::Purpose;
    pub const UPLOAD: Purpose = Purpose::new("import.upload");
    pub const SOURCE: Purpose = Purpose::new("import.source");
    pub const BATCH: Purpose = Purpose::new("import.batch");
    /// The key of an item: the source and the source's own id of it.
    pub const ITEM_KEY: Purpose = Purpose::new("import.item_key");
    /// The key of a session ledger row: the harness source and canonical native session id.
    pub const SESSION_KEY: Purpose = Purpose::new("import.session_key");
}

/// The words a receipt of this pack ends in.
pub mod receipts {
    use core_pack_api::base::register::Name;
    /// A run that landed, superseded or retracted at least one item.
    pub const LANDED: Name = Name::new("import.landed");
    /// A run that found nothing new: every item was known.
    pub const KNOWN: Name = Name::new("import.known");
    /// A batch was undone.
    pub const UNDONE: Name = Name::new("import.undone");

    pub const ALL: &[Name] = &[LANDED, KNOWN, UNDONE];
}

/// The words a refusal of this pack can end in.
pub mod words {
    use core_pack_api::base::register::Name;
    pub const INPUT_UNREADABLE: Name = Name::new("import.input_unreadable");
    pub const NO_SUCH_ENTRY: Name = Name::new("import.no_such_entry");
    pub const NO_SUCH_UPLOAD: Name = Name::new("import.no_such_upload");
    pub const NO_SUCH_SOURCE: Name = Name::new("import.no_such_source");
    pub const NO_SUCH_BATCH: Name = Name::new("import.no_such_batch");
    pub const NO_SUCH_DOCUMENT: Name = Name::new("import.no_such_document");
    /// The source is detached: attach it again before a run.
    pub const SOURCE_DETACHED: Name = Name::new("import.source_detached");
    /// A standing attach of a source whose adapter says it cannot stay attached.
    pub const CANNOT_STAY_ATTACHED: Name = Name::new("import.cannot_stay_attached");
    /// The source's adapter cannot read what was handed in (no upload for a shipped adapter; a filler that is not
    /// installed).
    pub const NO_ADAPTER: Name = Name::new("import.no_adapter");
    /// An archive that holds a link, a device, a pipe or a socket, a path that leaves it, or entries that overlap.
    pub const UNSAFE_ARCHIVE: Name = Name::new("import.unsafe_archive");
    /// The bytes are not an archive this pack reads.
    pub const NOT_AN_ARCHIVE: Name = Name::new("import.not_an_archive");
    /// An archive declares more entries than `import.archive.entries_ask`.
    pub const ARCHIVE_ENTRIES_OVER: Name = Name::new("import.archive_entries_over");
    /// The export does not read as its format.
    pub const EXPORT_UNREADABLE: Name = Name::new("import.export_unreadable");
    /// A ceiling in code on the bytes, the entries or the decoded size handed in.
    pub const OVER_CEILING: Name = Name::new("import.over_ceiling");
    /// A PDF: its reader is not carried in this build.
    pub const PDF_NOT_CARRIED: Name = Name::new("import.pdf_not_carried");
    /// The batch was undone before.
    pub const BATCH_UNDONE_BEFORE: Name = Name::new("import.batch_undone_before");
    /// A file, a source or a batch of another person: its importer or an Owner takes, detaches, discards or undoes
    /// it.
    pub const NOT_THE_IMPORTERS: Name = Name::new("import.not_the_importers");
    /// A file holds bytes its run does not land and cannot be kept (it also holds an item erased here, or a document
    /// that cannot be named as its source): the run takes it only on the caller's word (`Run::lose_unlanded`).
    pub const UPLOAD_CANNOT_BE_KEPT: Name = Name::new("import.upload_cannot_be_kept");
    /// Talk's conversation keeper is not installed or available for `import.session`.
    pub const KEEPER_UNAVAILABLE: Name = Name::new("import.keeper_unavailable");
    /// A supplied room/turn or trusted work id does not match the caller or visible work.
    pub const ATTACH_REFUSED: Name = Name::new("import.attach_refused");

    pub const ALL: &[Name] = &[
        INPUT_UNREADABLE,
        NO_SUCH_ENTRY,
        NO_SUCH_UPLOAD,
        NO_SUCH_SOURCE,
        NO_SUCH_BATCH,
        NO_SUCH_DOCUMENT,
        SOURCE_DETACHED,
        CANNOT_STAY_ATTACHED,
        NO_ADAPTER,
        UNSAFE_ARCHIVE,
        NOT_AN_ARCHIVE,
        ARCHIVE_ENTRIES_OVER,
        EXPORT_UNREADABLE,
        OVER_CEILING,
        PDF_NOT_CARRIED,
        BATCH_UNDONE_BEFORE,
        NOT_THE_IMPORTERS,
        UPLOAD_CANNOT_BE_KEPT,
        KEEPER_UNAVAILABLE,
        ATTACH_REFUSED,
    ];
}

/// The compiled body a host adds beside [`declaration`].
pub fn body() -> ImportBody {
    ImportBody::new()
}

/// Walks every form this pack's declaration names, once each, with its Rust type (the FormWalker seam).
pub fn forms<W: core_pack_api::FormWalker>(w: &mut W) {
    forms::walk(w)
}
