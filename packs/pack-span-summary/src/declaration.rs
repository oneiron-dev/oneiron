//! The declaration of the summary pack: data only; the core installs, pins and judges by it.

use crate::forms::names as form;
use crate::{EFFECT_SPAN_ROWS, PACK, calls, keys, kinds, verbs, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::roles;
use core_pack_api::decls::setting::{CompareRule, KeyDecl, PlaceKind, Value};
use core_pack_api::rows::memory::{KIND_ARCHIVE_MARK, KIND_LINEAGE, TABLE_ENTITY};
use core_pack_api::rows::store::{DocumentForm, Indexed, KindDecl, ReaderRule, Shape};
use core_pack_api::{
    BodyForm, Declaration, EffectDecl, FileDecl, GrantAsked, RolePreset, Undo, VerbDecl, Version,
    Words, shipped_texts,
};
use std::collections::BTreeMap;

/// The version of this pack's declaration.
pub const VERSION: Version = Version::new(0, 2, 0);

/// The writer's instruction as the pack ships it: the system part of every call of the writer, whose words are those in
/// force (`CoreCalls::text_in_force`). The core stores and hashes it.
pub const WRITER_TEXT: &str = include_str!("../WRITER.md");
/// The path it is declared under.
pub const WRITER_FILE: &str = "WRITER.md";

/// The text for models that says what the pack is for.
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

/// The default of `summary.model.effort`.
pub const EFFORT_DEFAULT: Name = Name::new("medium");

/// The default of `summary.level`: what is read for each kind of span (the level below; never the span's own text).
pub fn level_default() -> BTreeMap<String, Value> {
    [("session", "turns"), ("branch", "turns"), ("arc", "sessions"), ("period", "arcs"), ("notes", "notes")]
        .into_iter()
        .map(|(span, below)| (span.to_string(), Value::Text(below.to_string())))
        .collect()
}

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    // The one text a request carries, which a vault may fork (`documents.edit` by pack and path).
    let (text, preset) = shipped_texts(kinds::TEXT, &[WRITER_FILE]);
    d.kinds = declared_kinds();
    d.kinds.push(text);
    d.definitions = vec![preset];
    d.effects = vec![EffectDecl { name: EFFECT_SPAN_ROWS, guarded: false }];
    d.verbs = declared_verbs();
    d.keys = declared_keys();
    // CHOICE[SUM-3]: the pack has no job; when a summary is due is `dreamer`'s.
    // CHOICE[SUM-G1]: no work is declared: the request composes nested in its own act until a try of owed work may
    // wait on the writer's held call (need SUM-TRY-HOLD); then `summary.compose` is declared as work here.
    d.words = Words {
        purposes: Vec::new(),
        receipt_words: words::RECEIPTS.to_vec(),
        error_words: words::ERRORS.to_vec(),
        role_presets: role_presets(),
    };
    // The Grant it asks for itself: what its body calls nested (every holder on the way of a nested call holds it).
    d.grant_asked = GrantAsked { powers: [calls::MEMORY_READ, calls::TALK_READ_THREAD, calls::TALK_READ_SPAN, calls::MODEL_GENERATE].into_iter().chain(calls::MODEL_INSIDE_GENERATE).collect() };
    d.files = vec![
        FileDecl::of("PACK.md", PACK_TEXT),
        FileDecl::of(WRITER_FILE, WRITER_TEXT.as_bytes()),
    ];
    d
}

fn declared_kinds() -> Vec<KindDecl> {
    // A summary: an Entity with a text document, derived from its covers (its lineage), read by the readers of
    // every cover, erased with any of them; its cover list goes with it.
    let mut span = KindDecl::new(kinds::SPAN, TABLE_ENTITY, Shape::Entity { document: Some(DocumentForm::Text) });
    span.indexed = Indexed { words: true, vector: false, graph: false };
    span.erased_with = vec![kinds::COVER_LIST, KIND_LINEAGE, KIND_ARCHIVE_MARK];
    // Ids and versions only, keyed `<summary id>/covers`, written naming the covers as its sources.
    let cover_list = KindDecl::new(kinds::COVER_LIST, kinds::COVER_LIST, Shape::Table).read_by(ReaderRule::ReadersOfSources);
    // A composing's text beside a person's edit: ONE entity for each summary (its origin is the summary's id), with
    // a text document written from the covers, so the newest composing replaces the last.
    let mut proposal = KindDecl::new(kinds::PROPOSAL, TABLE_ENTITY, Shape::Entity { document: Some(DocumentForm::Text) });
    proposal.erased_with = vec![KIND_LINEAGE, KIND_ARCHIVE_MARK];
    vec![span.both_stand(), cover_list, proposal.both_stand()]
}

fn declared_verbs() -> Vec<VerbDecl> {
    let fx = [EFFECT_SPAN_ROWS];
    let write = |name: Name, input: Name, output: Name, undo: Undo| VerbDecl::write(name, input, output, classes::REVERSIBLE_WORK, undo, &fx);
    // Money leaves only through the nested call of the writer (`model.generate.unkept`), which declares and
    // holds it; a verb that declares a money loss must quote an amount and a payer it does not have
    // (`pack.money_without_quote`), so neither the request nor the work declares one of its own.
    // No undo is named: a withdraw is none (beside a person's edit it would archive the edit and leave the proposal).
    let request = write(verbs::REQUEST, form::REQUEST_ASKED, form::REQUESTED, Undo::Unstated);
    vec![
        request,
        // The way back of an archive is Memory's restore, a core verb an undo cannot name: said Unstated.
        write(verbs::WITHDRAW, form::SUMMARY_NAMED, form::CHANGED, Undo::Unstated),
        // A keep line is undone by setting the earlier line again.
        write(verbs::KEEP, form::KEEP_ASKED, form::CHANGED, Undo::ByVerb { verb: verbs::KEEP }),
        // The core's undo of an edit is no declared verb of this pack.
        write(verbs::EDIT, form::EDIT_ASKED, form::CHANGED, Undo::Unstated),
        VerbDecl::read(verbs::READ, form::SUMMARY_NAMED, form::SUMMARY_READ),
        VerbDecl::read(verbs::STATUS, form::SUMMARY_NAMED, form::STATUS),
        VerbDecl::read(verbs::COVERS, form::SUMMARY_NAMED, form::COVERS_SHOWN),
    ]
}

fn declared_keys() -> Vec<KeyDecl> {
    let places = [PlaceKind::Vault, PlaceKind::Project, PlaceKind::Person];
    let level = Value::Map(level_default());
    let effort = Value::Name(EFFORT_DEFAULT);
    vec![
        KeyDecl::new(keys::LEVEL, level.clone(), level, CompareRule::NotComparable).at(&places),
        KeyDecl::new(keys::MODEL_EFFORT, effort.clone(), effort, CompareRule::NotComparable).at(&places),
    ]
}

fn role_presets() -> Vec<RolePreset> {
    let member = vec![verbs::REQUEST, verbs::READ, verbs::STATUS, verbs::COVERS, verbs::KEEP, verbs::EDIT];
    let steward = member.iter().cloned().chain([verbs::WITHDRAW]).collect();
    vec![RolePreset { role: roles::MEMBER, powers: member }, RolePreset { role: roles::STEWARD, powers: steward }]
}
