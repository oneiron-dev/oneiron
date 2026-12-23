//! The declaration of the pack `code`: everything the core carries it by. Data only.

use crate::{EFFECT_ROWS, PACK, keys, kinds, leaned, verbs, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes::{REVERSIBLE_WORK, STANDING_GRANT_WORK};
use core_pack_api::decls::grant::{powers, roles};
use core_pack_api::decls::schedule::JobDecl;
use core_pack_api::decls::setting::{CompareRule, KeyDecl, PlaceKind, Value};
use core_pack_api::rows::memory::{KIND_ARCHIVE_MARK, KIND_LINEAGE, TABLE_CLAIM, TABLE_EDGE, TABLE_ENTITY, TABLE_RECORD};
use core_pack_api::rows::store::{DocumentForm, KindDecl, ReaderRule, Shape};
use core_pack_api::{BodyForm, Callers, Declaration, EffectDecl, GrantAsked, PlaceFrom, RolePreset, Undo, VerbDecl, Version, Words};

/// 0.2.0 since the landing of 0.1.0 (batch 119): the key `code.chain.commits` changed meaning (an unreadable row
/// reads as no ceiling, and it no longer says that its default refuses work), and the kind `code.ingest` gained the
/// row of a refused ingest. The rule by which a vault of 0.1.0 reads on: `NOTES.md`, "From 0.1.0 to 0.2.0".
pub const VERSION: Version = Version::new(0, 4, 0);

/// The name of a verb's input or output form: `code.form.<last>`.
fn form(last: &str) -> Name {
    Name::parse(&format!("code.form.{last}")).expect("a form's name")
}

/// The kinds. A commit, a snapshot and a change are written FROM their repository, so its erase takes them; a
/// pointer and the ingest's row are keyed under the repository's stored id and go with it.
pub fn declared_kinds() -> Vec<KindDecl> {
    let record = |name: Name| KindDecl { erased_with: vec![KIND_LINEAGE, KIND_ARCHIVE_MARK], ..KindDecl::new(name, TABLE_RECORD, Shape::Record) };
    let mut repository = KindDecl::new(kinds::REPOSITORY, TABLE_ENTITY, Shape::Entity { document: None });
    repository.erased_with = vec![kinds::POINTER, kinds::INGEST, kinds::BLOB, KIND_LINEAGE, KIND_ARCHIVE_MARK];
    vec![
        repository,
        record(kinds::SNAPSHOT),
        // A name row is written from its file and its repository: the erase of either takes it.
        record(kinds::PATH_NAME),
        record(kinds::COMMIT),
        record(kinds::CHANGE),
        KindDecl::new(kinds::CONFLICT, TABLE_CLAIM, Shape::Claim).both_stand(),
        // CHOICE[CODEH-4]: a symbol is written from its repository and goes with it; its edges go with either end.
        KindDecl::new(kinds::SYMBOL, TABLE_ENTITY, Shape::Entity { document: None }),
        KindDecl::new(kinds::EDGE, TABLE_EDGE, Shape::Table),
        KindDecl::new(kinds::POINTER, kinds::POINTER, Shape::Table)
            .read_by(ReaderRule::AnyoneInThePlace)
            .both_stand(),
        // No reader rule on the two below: a rule would hand a file's length and bytes, or what the ingest made, to
        // any pack that lists the kind in `hears`. They are given to this pack's body alone; a verb's read of a
        // file is cut to its caller by the repository's row, the commit and the snapshot, which Memory judges.
        KindDecl::new(kinds::INGEST, kinds::INGEST, Shape::Table),
        KindDecl::new(kinds::BLOB, kinds::BLOB, Shape::Table),
        // A file as a document: the pack `documents` is admitted to its text (edit, fork, accept) and to nothing
        // else of it; its row is written from the repository, so the repository's erase takes it.
        KindDecl { writer_admission: vec![crate::FILE_WRITERS], ..KindDecl::new(kinds::FILE, TABLE_ENTITY, Shape::Entity { document: Some(DocumentForm::Text) }).both_stand() },
    ]
}

/// The verbs. Every one acts at the place its input's frame names: the repository's project.
pub fn declared_verbs() -> Vec<VerbDecl> {
    let at_input = |verb: VerbDecl| VerbDecl { place: PlaceFrom::Input, ..verb };
    let write = |name: Name, input: &str, output: &str, undo: Name| at_input(VerbDecl::write(name, form(input), form(output), REVERSIBLE_WORK, Undo::ByVerb { verb: undo }, &[EFFECT_ROWS]));
    let read = |name: Name, input: &str, output: &str| at_input(VerbDecl::read(name, form(input), form(output)));
    vec![
        // CHOICE[CODEH-9]: the archive and the withdrawal are declared verbs, because an undo is a declared verb.
        write(verbs::REPO_REGISTER, "register", "repository", verbs::REPO_ARCHIVE),
        write(verbs::REPO_CAPTURE, "capture", "captured", verbs::REPO_ARCHIVE),
        write(verbs::REPO_ARCHIVE, "repository", "repository", verbs::REPO_RESTORE),
        // No verb takes one file document back yet, and the repository's archive would take far more than the act:
        // its undo is unstated.
        at_input(VerbDecl::write(verbs::FILE_OPEN, form("file_open"), form("file_opened"), REVERSIBLE_WORK, Undo::Unstated, &[EFFECT_ROWS])),
        write(verbs::REPO_RESTORE, "repository", "repository", verbs::REPO_ARCHIVE),
        write(verbs::CHANGE_OPEN, "change_open", "change", verbs::CHANGE_WITHDRAW),
        write(verbs::CHANGE_WITHDRAW, "change", "change", verbs::CHANGE_OPEN),
        write(verbs::COMMIT_RECORD, "commit_record", "commit", verbs::REVERT),
        write(verbs::REVERT, "revert", "commit", verbs::REVERT),
        write(verbs::POINTER_ADVANCE, "pointer_advance", "pointer_advanced", verbs::POINTER_ADVANCE),
        write(verbs::CONFLICT_RECORD, "conflict_record", "conflict", verbs::CONFLICT_RESOLVE),
        write(verbs::CONFLICT_RESOLVE, "conflict_resolve", "conflict", verbs::CONFLICT_RECORD),
        read(verbs::READ, "read", "read_answer"),
        read(verbs::DIFF, "diff", "path_diffs"),
        read(verbs::BLAME, "blame", "unit_blames"),
        read(verbs::VERIFY, "verify", "verified"),
        read(verbs::POINTER_READ, "pointer_read", "pointer_seen"),
        // CHOICE[CODEH-8]: the design's job `code.symbols.refresh` and its verb are one entry of this name.
        VerbDecl { callers: Callers::CoreOnly, ..VerbDecl::write(verbs::SYMBOLS_INGEST, form("heard"), form("ingested"), STANDING_GRANT_WORK, Undo::Unstated, &[EFFECT_ROWS]) },
        VerbDecl::read(verbs::ARTIFACT_VERSIONS, leaned::FORM_ARTIFACT_ASKED, leaned::FORM_VERSIONS).filling(leaned::ARTIFACTS_KIND, leaned::ARTIFACTS_KIND_VERSIONS),
    ]
}

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    d.kinds = declared_kinds();
    d.effects = vec![EffectDecl { name: EFFECT_ROWS, guarded: false }];
    d.verbs = declared_verbs();
    // Ruling (a) of the brief: every key is NORMAL; none stands before one of the four losses. A key is offered
    // where its reader reads it: a verb's act at a project reads the first and the last; the ingest is a job that
    // hears at the vault and reads the values of its one act, so the key it reads sits at the vault ALONE.
    let key = |name: Name, default: i64, strictest: i64| KeyDecl::new(name, Value::Int(default), Value::Int(strictest), CompareRule::NotComparable);
    let verbs_place = [PlaceKind::Vault, PlaceKind::Project];
    // The chain's ceiling refuses work only when the Owner sets one: its default sets none, so it declares no
    // work-refusal (a default that refuses nothing has no carrier to name), and an unreadable row reads as its
    // default, no ceiling. A file's ceiling starts at none too; an unreadable row of it reads as the old 64 MiB.
    d.keys = vec![
        key(keys::SNAPSHOT_FILES, keys::SNAPSHOT_FILES_DEFAULT, 1).at(&verbs_place),
        key(
            keys::FILE_DOCUMENT_BYTES,
            keys::FILE_DOCUMENT_BYTES_DEFAULT,
            64 << 20,
        ),
        key(keys::CHAIN_COMMITS, keys::CHAIN_COMMITS_DEFAULT, keys::CHAIN_COMMITS_DEFAULT).at(&verbs_place),
    ];
    d.hears = vec![kinds::POINTER];
    d.jobs = vec![JobDecl::hearing(verbs::SYMBOLS_INGEST).under_power(verbs::SYMBOLS_INGEST)];
    d.ports_filled = vec![leaned::ARTIFACTS_KIND];
    // The work no person starts: the ingest that hears a pointer's move, the filler's entry, and the read that
    // reaches the rows both look at.
    d.grant_asked = GrantAsked { powers: [verbs::SYMBOLS_INGEST, verbs::ARTIFACT_VERSIONS, powers::READ].into_iter().collect() };
    let member = [verbs::FILE_OPEN, verbs::CHANGE_OPEN, verbs::CHANGE_WITHDRAW, verbs::COMMIT_RECORD, verbs::REVERT, verbs::CONFLICT_RECORD, verbs::CONFLICT_RESOLVE, verbs::READ, verbs::DIFF, verbs::BLAME, verbs::VERIFY, verbs::POINTER_READ];
    d.words = Words {
        purposes: vec![Name::new(crate::commit_chain::COMMIT_FOLD_PURPOSE.as_str()), Name::new(crate::SYMBOL_ID.as_str())],
        receipt_words: words::RECEIPT_WORDS.to_vec(),
        error_words: words::ERROR_WORDS.to_vec(),
        // A member reads and writes code. What the design gives by name, not by a role: a repository's registration,
        // capture, archive and restore (its `code.admin`) and the move of a pointer (its `code.head.advance`).
        role_presets: vec![RolePreset { role: roles::MEMBER, powers: member.to_vec() }],
    };
    d
}
