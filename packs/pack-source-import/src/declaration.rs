//! The declaration of the import pack: data only; the core installs, pins and judges by it.

use crate::forms::names as form;
use crate::{EFFECT_IMPORT_ROWS, PACK, keys, kinds, port, receipts, verbs, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::roles;
use core_pack_api::decls::setting::{CompareRule, KeyDecl, Value};
use core_pack_api::rows::memory::{KIND_ARCHIVE_MARK, KIND_LINEAGE, TABLE_ENTITY};
use core_pack_api::rows::store::{DocumentForm, Indexed, KindDecl, Shape};
use core_pack_api::{BodyForm, Declaration, EffectDecl, FileDecl, PortDecl, PortOperation, Reach, RolePreset, Undo, VerbDecl, Version, Words};
use std::collections::BTreeMap;

/// The version of this pack's declaration.
pub const VERSION: Version = Version::new(0, 1, 0);

/// The text for models that says what the pack is for.
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

/// The defaults of `import.parse.bounds`, each the old code's number (the old notes import, the history decoders'
/// record bound, the hook transcript's log bound, a title's length).
pub const PARSE_BOUNDS_DEFAULT: [(&str, i64); 4] =
    [("note_bytes", 1_048_576), ("record_bytes", 134_217_728), ("hook_log_bytes", 67_108_864), ("title_bytes", 256)];

/// The default of `import.archive.entries_ask`, the old archive check's cap on declared entries.
pub const ARCHIVE_ENTRIES_DEFAULT: i64 = 262_144;

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    d.kinds = declared_kinds();
    d.effects = vec![EffectDecl { name: EFFECT_IMPORT_ROWS, guarded: false }];
    d.verbs = declared_verbs();
    d.keys = declared_keys();
    d.ports_offered = vec![PortDecl::new(port::SOURCE, form::READ_ASKED, form::ITEM_READ)
        .with(PortOperation::new(port::DESCRIBE, Reach::Inside, form::DESCRIBE_ASKED, form::DESCRIBED))
        .with(PortOperation::new(port::LIST, Reach::Inside, form::LIST_ASKED, form::LISTED))
        .with(PortOperation::new(port::READ, Reach::Inside, form::READ_ASKED, form::ITEM_READ))];
    d.words = Words {
        purposes: Vec::new(),
        receipt_words: receipts::ALL.to_vec(),
        error_words: words::ALL.to_vec(),
        role_presets: role_presets(),
    };
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT)];
    d
}

fn declared_kinds() -> Vec<KindDecl> {
    // What an item became: an Entity with a text document, found by the core's search, erased with its lineage and
    // archive mark; its original is the row's large bytes and goes with it.
    let mut document = KindDecl::new(kinds::DOCUMENT, TABLE_ENTITY, Shape::Entity { document: Some(DocumentForm::Text) });
    document.indexed = Indexed { words: true, vector: false, graph: false };
    document.erased_with = vec![KIND_LINEAGE, KIND_ARCHIVE_MARK];
    // Tables of the pack's own: ids, hashes, counts, states and moments; no word of the material.
    let plain = |kind: Name| KindDecl::new(kind.clone(), kind, Shape::Table);
    vec![document, plain(kinds::UPLOAD), plain(kinds::SOURCE), plain(kinds::BATCH), plain(kinds::ITEM)]
}

fn declared_verbs() -> Vec<VerbDecl> {
    let fx = [EFFECT_IMPORT_ROWS];
    let write = |name: Name, input: Name, output: Name, undo: Undo| VerbDecl::write(name, input, output, classes::REVERSIBLE_WORK, undo, &fx);
    vec![
        write(verbs::UPLOAD_PUT, form::UPLOAD_PUT, form::UPLOADED, Undo::ByVerb { verb: verbs::UPLOAD_DISCARD }),
        // A discard removes the bytes: no verb brings them back.
        write(verbs::UPLOAD_DISCARD, form::UPLOAD_NAMED, form::UPLOADED, Undo::Unstated),
        write(verbs::SOURCE_ATTACH, form::ATTACH, form::SOURCE_STATED, Undo::ByVerb { verb: verbs::SOURCE_DETACH }).calling(port::SOURCE, port::DESCRIBE),
        // A detach keeps what the source brought; attaching again is `import.source.attach` of a new source.
        write(verbs::SOURCE_DETACH, form::SOURCE_NAMED, form::SOURCE_STATED, Undo::Unstated),
        write(verbs::RUN, form::RUN, form::RAN, Undo::ByVerb { verb: verbs::BATCH_UNDO })
            .calling(port::SOURCE, port::LIST)
            .calling(port::SOURCE, port::READ),
        // The way back of an archive is Memory's restore, which an undo cannot name; a later run lands the items again
        // as new versions, which is no exact undo: said Unstated.
        write(verbs::BATCH_UNDO, form::BATCH_NAMED, form::UNDONE, Undo::Unstated),
        VerbDecl::read(verbs::PLAN, form::RUN, form::PLANNED).calling(port::SOURCE, port::LIST),
        VerbDecl::read(verbs::READ, form::READ, form::READ_ANSWER),
        VerbDecl::read(verbs::ARCHIVE_CHECK, form::UPLOAD_NAMED, form::ARCHIVE_CHECKED),
    ]
}

fn declared_keys() -> Vec<KeyDecl> {
    let bounds = Value::Map(PARSE_BOUNDS_DEFAULT.iter().map(|(name, n)| (name.to_string(), Value::Int(*n))).collect::<BTreeMap<_, _>>());
    vec![
        KeyDecl::new(keys::PARSE_BOUNDS, bounds.clone(), bounds, CompareRule::NotComparable),
        KeyDecl::new(keys::ARCHIVE_ENTRIES_ASK, Value::Int(ARCHIVE_ENTRIES_DEFAULT), Value::Int(ARCHIVE_ENTRIES_DEFAULT), CompareRule::NotComparable),
    ]
}

/// A member imports into a place they may write to and reads what the view gives them there.
fn role_presets() -> Vec<RolePreset> {
    let all = [verbs::UPLOAD_PUT, verbs::UPLOAD_DISCARD, verbs::SOURCE_ATTACH, verbs::SOURCE_DETACH, verbs::RUN, verbs::PLAN, verbs::BATCH_UNDO, verbs::READ, verbs::ARCHIVE_CHECK];
    vec![RolePreset { role: roles::MEMBER, powers: all.to_vec() }, RolePreset { role: roles::ADMIN, powers: all.to_vec() }]
}
