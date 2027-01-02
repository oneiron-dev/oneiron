//! The declaration of the artifacts pack: everything the core carries it by. Data only.

use crate::forms::names as form;
use crate::{EFFECT_PUBLISHED, EFFECT_ROWS, PACK, fills, keys, kinds, port, receipts, tables, verbs, words};
use core_pack_api::decls::checkin::classes::{OUTBOUND_SEND, REVERSIBLE_WORK};
use core_pack_api::decls::grant::roles::{DELEGATE, GUEST, MEMBER};
use core_pack_api::decls::setting::{
    AbsentEnd, CompareRule, KeyDecl, Loss, PlaceKind, Value, ValueType,
};
use core_pack_api::rows::memory::{KIND_ARCHIVE_MARK, KIND_LINEAGE, TABLE_ENTITY};
use core_pack_api::rows::store::{KindDecl, ReaderRule, Shape};
use core_pack_api::{
    BodyForm, Declaration, EffectDecl, PortDecl, PortOperation, Reach, RolePreset, ShownTo, Undo,
    VerbDecl, VerbMark, Version, Words,
};
use std::collections::BTreeMap;

/// The version of this pack's declaration.
pub const VERSION: Version = Version::new(0, 11, 0);

/// The tier a new pointer starts at, as the Setting `artifacts.publish.tier` spells the tiers.
pub const TIER_PRIVATE: &str = "private";
pub const TIER_NAMED: &str = "named";
pub const TIER_PLACE_MEMBERS: &str = "place_members";

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    d.kinds = declared_kinds();
    d.file_kinds = vec![declared_file_kind()];
    d.effects = vec![EffectDecl { name: EFFECT_ROWS, guarded: false }, EffectDecl { name: EFFECT_PUBLISHED, guarded: false }];
    d.ports_offered = vec![declared_port()];
    d.ports_filled = vec![port::KIND];
    d.verbs = declared_verbs();
    d.verb_marks = declared_verb_marks();
    d.keys = declared_keys();
    d.words = Words {
        purposes: [
            crate::purposes::SHARE,
            crate::purposes::PICK,
            crate::purposes::BATCH,
            crate::purposes::DELIVERY,
            crate::purposes::THREAD,
            crate::purposes::COMMENT,
            crate::purposes::EXPORT,
        ]
        .iter()
        .map(|purpose| {
            core_pack_api::base::register::Name::parse(purpose.as_str())
                .expect("a purpose under the pack's name")
        })
        .collect(),
        receipt_words: receipts::ALL.to_vec(),
        error_words: words::ALL.to_vec(),
        role_presets: role_presets(),
    };
    // The entries that fill the port for plain files are reached through the port alone: their powers are asked for
    // the pack itself and given to no role. An entry's view is narrowed by the filler's own Grant too, so the pack
    // asks the core's read power: without it its entries are shown no file.
    d.grant_asked.powers = fill_entries().into_iter().map(|(entry, ..)| entry).chain([core_pack_api::decls::grant::powers::READ]).collect();
    d
}

/// The kinds. A file is an Entity of Memory's; every other row is keyed under the row it hangs on, names that row
/// as its source (so it is read by the readers of that row and erased with it), and is declared to go with a file.
fn declared_kinds() -> Vec<KindDecl> {
    let mut file = KindDecl::new(kinds::FILE, TABLE_ENTITY, Shape::Entity { document: None });
    file.indexed.words = true;
    file.erased_with = vec![
        kinds::MANIFEST,
        kinds::SHARE,
        kinds::REVIEW_ANCHOR,
        kinds::REVIEW_PICK,
        kinds::REVIEW_BATCH,
        kinds::REVIEW_DELIVERY,
        kinds::VERSION,
        kinds::NUMBERING,
        kinds::DATA_SLOT,
        kinds::THREAD,
        kinds::COMMENT,
        kinds::POINTER,
        kinds::POINTER_TREE,
        KIND_LINEAGE,
        KIND_ARCHIVE_MARK,
    ];
    let derived = |kind, table| KindDecl::new(kind, table, Shape::Table).read_by(ReaderRule::ReadersOfSources);
    vec![
        file,
        derived(kinds::MANIFEST, kinds::MANIFEST).both_stand(),
        derived(kinds::SHARE, kinds::SHARE).both_stand(),
        derived(kinds::REVIEW_ANCHOR, kinds::REVIEW_ANCHOR).both_stand(),
        derived(kinds::REVIEW_PICK, kinds::REVIEW_PICK).both_stand(),
        derived(kinds::REVIEW_BATCH, kinds::REVIEW_BATCH).both_stand(),
        derived(kinds::REVIEW_DELIVERY, kinds::REVIEW_DELIVERY).both_stand(),
        derived(kinds::VERSION, tables::VERSION).both_stand(),
        derived(kinds::NUMBERING, tables::VERSION),
        derived(kinds::DATA_SLOT, tables::DATA_SLOT).both_stand(),
        derived(kinds::THREAD, tables::THREAD).both_stand(),
        derived(kinds::COMMENT, tables::COMMENT).both_stand(),
        // A pointer is given to the artifact's readers; the body judges its tier at every serve (a private pointer
        // is served to its publisher alone).
        derived(kinds::POINTER, tables::POINTER).both_stand(),
        // A pointer's tree: read only through its pointer, after the tier let the reader through.
        derived(kinds::POINTER_TREE, tables::POINTER).both_stand(),
    ]
}

/// What the core reads a person's picture face and pack file checks by: a file of this pack and
/// one version of it. The fields are those of [`crate::forms::VersionRow`].
fn declared_file_kind() -> core_pack_api::FileKindDecl {
    core_pack_api::FileKindDecl {
        kind: kinds::FILE,
        version_kind: kinds::VERSION,
        number_field: "number".into(),
        bytes_field: "hash".into(),
        archived_field: "archived".into(),
        read_verb: verbs::READ,
    }
}

/// The port and its five operations, with this pack's own entry for each (for plain files).
fn fill_entries() -> Vec<(core_pack_api::base::register::Name, core_pack_api::base::register::Name, core_pack_api::base::register::Name, core_pack_api::base::register::Name)> {
    vec![
        (fills::VERSIONS, port::VERSIONS, form::ARTIFACT_ASKED, form::VERSIONS),
        (fills::UNITS, port::UNITS, form::VERSION_ASKED, form::UNITS),
        (fills::CARRY, port::CARRY, form::CARRY_ASKED, form::CARRIED),
        (fills::FILE, port::FILE, form::VERSION_ASKED, form::FILE_MADE),
        (fills::PIN, port::PIN, form::VERSION_ASKED, form::PINNED),
    ]
}

/// The port: the five operations this pack fills for plain files, and the entry of a tree, which a kind that pins a
/// tree fills (a plain file pins none).
fn declared_port() -> PortDecl {
    let operations = fill_entries().into_iter().map(|(_, operation, request, answer)| (operation, request, answer)).chain([(port::ENTRY, form::ENTRY_ASKED, form::ENTRY_MADE)]);
    operations.fold(PortDecl::new(port::KIND, form::VERSION_ASKED, form::FILE_MADE), |port, (operation, request, answer)| port.with(PortOperation::new(operation, Reach::Inside, request, answer)))
}

fn declared_verbs() -> Vec<VerbDecl> {
    let work = |name, input, output, undo| VerbDecl::write(name, input, output, REVERSIBLE_WORK, undo, &[EFFECT_ROWS]);
    let by = |verb| Undo::ByVerb { verb };
    // A pointer the audience can read: a send, asked every time unless a row of the Owner's says otherwise.
    // CHOICE[ART-7]: every publish is judged by the Gate, on the Owner's own machine too.
    let send = |name, input, undo| VerbDecl {
        losses: vec![Loss::SecretLeaving],
        shows_to: ShownTo::Input { people: true, contacts: false },
        ..VerbDecl::write(name, input, form::POINTED, OUTBOUND_SEND, undo, &[EFFECT_PUBLISHED])
    };
    let feedback = |verb, input, output| VerbDecl {
        shows_to: ShownTo::Input {
            people: true,
            contacts: false,
        },
        ..work(verb, input, output, Undo::Unstated)
    };
    let mut verbs = vec![
        work(
            verbs::REVISE,
            form::REVISE,
            form::REVISED,
            by(verbs::VERSION_ARCHIVE),
        ),
        VerbDecl::read(verbs::REVISION, form::FILE_VERSION, form::MANIFEST),
        VerbDecl::read(verbs::PAGE_READ, form::PAGE_READ, form::BYTES_READ),
        VerbDecl::read(verbs::REVIEW_VIEW, form::ARTIFACT_ASKED, form::REVIEW_VIEW),
        VerbDecl {
            output: form::SHARED,
            ..send(verbs::SHARE, form::SHARE, Undo::Unstated)
        },
        work(
            verbs::REVIEW_PICK,
            form::PICK_ASKED,
            form::REVIEW_PICK,
            Undo::Unstated,
        ),
        feedback(verbs::REVIEW_BATCH_SETTLE, form::SETTLE, form::REVIEW_BATCH),
        feedback(verbs::REVIEW_BATCH_DELIVER, form::DELIVER, form::DELIVERIES),
        VerbDecl::read(verbs::LIST, form::LIST_ASKED, form::FILES),
        VerbDecl::read(verbs::VERSIONS, form::ARTIFACT_ASKED, form::VERSIONS).calling(port::KIND, port::VERSIONS),
        VerbDecl::read(verbs::READ, form::READ_ASKED, form::BYTES_READ).calling(port::KIND, port::VERSIONS).calling(port::KIND, port::FILE),
        VerbDecl::read(verbs::UNITS, form::VERSION_ASKED, form::UNITS).calling(port::KIND, port::UNITS),
        work(
            verbs::DATA_SET,
            form::DATA_SET_ARGS,
            form::DATA_SLOT_SEEN,
            Undo::Unstated,
        ),
        VerbDecl::read(verbs::DATA_GET, form::DATA_GET_ARGS, form::DATA_SLOT_FOUND),
        VerbDecl::read(verbs::DATA_LIST, form::DATA_LIST_ARGS, form::DATA_SLOT_LIST),
        VerbDecl {
            answer_not_kept: true,
            ..VerbDecl::read(verbs::BROADCAST, form::BROADCAST_ARGS, form::BROADCAST_ACK)
        },
        VerbDecl::read(verbs::PRESENCE, form::PRESENCE_ARGS, form::PRESENCE_READ),
        VerbDecl::read(verbs::THREADS, form::ARTIFACT_ASKED, form::THREADS),
        VerbDecl::read(verbs::THREAD_BRIEF, form::THREAD_NAMED, form::BRIEFING),
        // An upload that says what it was made from asks the kind's filler whether that version stands.
        work(verbs::UPLOAD, form::UPLOAD, form::UPLOADED, by(verbs::VERSION_ARCHIVE)).calling(port::KIND, port::VERSIONS),
        // The same over several calls: each call is one piece, and the one that finishes writes one version.
        work(verbs::UPLOAD_CHUNK, form::UPLOAD_CHUNK, form::UPLOAD_CHUNKED, by(verbs::VERSION_ARCHIVE)).calling(port::KIND, port::VERSIONS),
        // A new file at the call's place, from a version its caller is shown at any place. It asks no filler: a plain file.
        work(verbs::COPY, form::VERSION_ASKED, form::UPLOADED, by(verbs::VERSION_ARCHIVE)),
        work(verbs::EXPORT, form::VERSION_ASKED, form::UPLOADED, by(verbs::VERSION_ARCHIVE)).calling(port::KIND, port::FILE),
        work(verbs::VERSION_ARCHIVE, form::FILE_VERSION, form::FILE_VERSION, by(verbs::VERSION_RESTORE)),
        work(verbs::VERSION_RESTORE, form::FILE_VERSION, form::FILE_VERSION, by(verbs::VERSION_ARCHIVE)),
        work(verbs::COMMENT, form::COMMENT_ASKED, form::COMMENTED, by(verbs::COMMENT_REMOVE)).calling(port::KIND, port::VERSIONS),
        // A removed comment keeps its row under a removed mark: the restore is its undo, and no words are lost.
        work(verbs::COMMENT_REMOVE, form::COMMENTED, form::COMMENTED, by(verbs::COMMENT_RESTORE)),
        work(verbs::COMMENT_RESTORE, form::COMMENTED, form::COMMENTED, by(verbs::COMMENT_REMOVE)),
        work(verbs::THREAD_RESOLVE, form::THREAD_NAMED, form::THREAD_STATE, by(verbs::THREAD_REOPEN)),
        work(verbs::THREAD_REOPEN, form::THREAD_NAMED, form::THREAD_STATE, by(verbs::THREAD_RESOLVE)),
        // CHOICE[ART-4]: a thread records a task the caller made; this pack calls no pack of tasks.
        work(verbs::THREAD_ASSIGN, form::ASSIGN, form::ASSIGNED, by(verbs::THREAD_ASSIGN)),
        // CHOICE[ART-6]: a thread is carried by this verb when a reader asks, by no job.
        work(verbs::THREAD_CARRY, form::CARRY_THREAD, form::THREAD_CARRIED, by(verbs::THREAD_CARRY)).calling(port::KIND, port::VERSIONS).calling(port::KIND, port::CARRY),
        // A pointer to a tree pins each entry's bytes, asked of the filler one by one.
        send(verbs::PUBLISH, form::PUBLISH, by(verbs::UNPUBLISH)).calling(port::KIND, port::PIN).calling(port::KIND, port::FILE).calling(port::KIND, port::ENTRY),
        send(verbs::REPOINT, form::REPOINT, by(verbs::REPOINT)).calling(port::KIND, port::PIN).calling(port::KIND, port::FILE).calling(port::KIND, port::ENTRY),
        VerbDecl::write(verbs::UNPUBLISH, form::POINTER_NAMED, form::POINTED, REVERSIBLE_WORK, by(verbs::PUBLISH), &[EFFECT_ROWS]),
        // NEED[ART-N1]: both reads hand out pinned bytes (a secret leaving), and a core read takes no loss today.
        VerbDecl::read(verbs::SERVE, form::SERVE, form::BYTES_READ),
        // A tree is read from the bytes its pointer pinned, never from the filler: the tier judges every read.
        VerbDecl::read(verbs::TREE_READ, form::TREE_READ_ASKED, form::ENTRY_READ),
        VerbDecl::read(verbs::ADMITS, form::POINTER_NAMED, form::ADMISSION),
    ];
    // This pack's own entries for the port: reads, each filling one operation for a plain file.
    verbs.extend(fill_entries().into_iter().map(|(entry, operation, request, answer)| VerbDecl::read(entry, request, answer).filling(port::KIND, operation)));
    verbs
}

/// Pure read verbs without inner port calls, blob reads, or non-default receipt endings:
/// safe to execute concurrently on `Gate::recall_reads` worker threads today.
fn declared_verb_marks() -> Vec<(core_pack_api::base::register::Name, VerbMark)> {
    [
        verbs::ADMITS,
        verbs::REVIEW_VIEW,
        verbs::DATA_GET,
        verbs::DATA_LIST,
        verbs::PRESENCE,
        verbs::THREADS,
        verbs::THREAD_BRIEF,
    ]
    .into_iter()
    .map(|verb| (verb, VerbMark::ReadBeside))
    .collect()
}

fn declared_keys() -> Vec<KeyDecl> {
    // A limit nobody set: `Absent`, the loosest. A smaller number is stricter, down to `strictest`.
    let not_set = |name, strictest: i64| {
        KeyDecl::new(
            name,
            Value::Absent,
            Value::Int(strictest),
            CompareRule::SmallerIsStricter,
        )
        .absent(AbsentEnd::Loosest, ValueType::Int)
    };
    let flag = |name, seed| {
        KeyDecl::new(
            name,
            Value::Bool(seed),
            Value::Bool(false),
            CompareRule::FalseIsStricter,
        )
        .risky()
    };
    // Which pack fills the port for a kind of row. A plain file is this pack's own. The filler answers `pin` and
    // `file`, so the key decides which bytes a publish sends out: it is risky (the Owner's, or a Grant of his).
    let fillers = Value::Map(BTreeMap::from([(kinds::FILE.as_str().to_owned(), Value::Name(PACK))]));
    vec![
        flag(keys::FOLLOW_LATEST_PRIVATE, true),
        flag(keys::FOLLOW_LATEST_CIRCLE, true),
        flag(keys::EXTERNAL_FOLLOW_LIVE, false),
        flag(keys::REVIEW_ALLOW_TYPO_RECONFIRM, true),
        flag(keys::PUBLISH_ALLOW_STALE_TAINT, false),
        KeyDecl::new(
            keys::REVIEW_SETTLE_MODE,
            Value::Text("live".into()),
            Value::Text("draft".into()),
            CompareRule::NotComparable,
        ).risky(),
        KeyDecl::new(keys::KIND_FILLERS, fillers.clone(), fillers, CompareRule::NotComparable).risky(),
        // Where a new pointer starts; a wider start still meets the send's ask.
        KeyDecl::new(keys::PUBLISH_TIER, Value::Text(TIER_PRIVATE.into()), Value::Text(TIER_PRIVATE.into()), CompareRule::NotComparable).at(&[PlaceKind::Vault, PlaceKind::Project]),
        // A person's own: how many places a detached comment is offered. Not set: every place.
        not_set(keys::CARRY_OFFERS, 1).at(&[PlaceKind::Vault, PlaceKind::Person]),
        // Not set: a briefing holds the whole thread, and a name and a media type are of any length.
        not_set(keys::BRIEFING_MAX_BYTES, 0),
        not_set(keys::EXPORT_NAME_MAX_BYTES, 0),
        not_set(keys::EXPORT_MEDIA_TYPE_MAX_BYTES, 0),
    ]
}

/// All three roles read. Members and delegates update slots and broadcast; members also write
/// files and review. Publish, repoint and unpublish are given by name.
fn role_presets() -> Vec<RolePreset> {
    let reads = [
        verbs::REVISION,
        verbs::PAGE_READ,
        verbs::REVIEW_VIEW,
        verbs::LIST,
        verbs::VERSIONS,
        verbs::READ,
        verbs::DATA_GET,
        verbs::DATA_LIST,
        verbs::PRESENCE,
        verbs::UNITS,
        verbs::THREADS,
        verbs::THREAD_BRIEF,
        verbs::SERVE,
        verbs::TREE_READ,
        verbs::ADMITS,
    ];
    let writes = [
        verbs::REVISE,
        verbs::REVIEW_PICK,
        verbs::REVIEW_BATCH_SETTLE,
        verbs::REVIEW_BATCH_DELIVER,
        verbs::UPLOAD,
        verbs::UPLOAD_CHUNK,
        verbs::COPY,
        verbs::EXPORT,
        verbs::VERSION_ARCHIVE,
        verbs::VERSION_RESTORE,
        verbs::COMMENT,
        verbs::COMMENT_REMOVE,
        verbs::COMMENT_RESTORE,
        verbs::THREAD_RESOLVE,
        verbs::THREAD_REOPEN,
        verbs::THREAD_ASSIGN,
        verbs::THREAD_CARRY,
    ];
    let live = reads.iter().cloned().chain([verbs::DATA_SET, verbs::BROADCAST]);
    vec![
        RolePreset {
            role: MEMBER,
            powers: live.clone().chain(writes).collect(),
        },
        RolePreset {
            role: DELEGATE,
            powers: live.collect(),
        },
        RolePreset { role: GUEST, powers: reads.to_vec() },
    ]
}
