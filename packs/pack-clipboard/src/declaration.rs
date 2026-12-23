//! The declaration of the clipboard pack: data the core carries it by.

use crate::forms::names as form;
use crate::{EFFECT_CLIP_ROWS, JOB_CLEANUP, PACK, keys, kinds, verbs, words};
use core_pack_api::decls::checkin::classes::{DELETE_ITEMS, REVERSIBLE_WORK};
use core_pack_api::decls::grant::roles::MEMBER;
use core_pack_api::decls::schedule::{JobDecl, Trigger, When};
use core_pack_api::decls::setting::{AbsentEnd, ChangeHook, CompareRule, KeyDecl, PlaceKind, Value, ValueType};
use core_pack_api::rows::memory::{KIND_ARCHIVE_MARK, KIND_LINEAGE, TABLE_RECORD};
use core_pack_api::rows::store::{Indexed, KindDecl, ReaderRule, Shape};
use core_pack_api::{BodyForm, Declaration, EffectDecl, FileDecl, GrantAsked, RolePreset, Undo, VerbDecl, Version, Words};

/// The version of this pack's declaration.
pub const VERSION: Version = Version::new(0, 3, 0);

/// The text for models (`PACK.md`).
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

/// The old watcher's clean-up timer: every 60 seconds (old `CLEANUP_INTERVAL`).
pub const CLEANUP_EVERY_MS: u64 = 60_000;
/// The old watcher's look at the pasteboard: every 500 ms (old `POLL_INTERVAL`).
pub const WATCH_POLL_MS: i64 = 500;
/// The marks a password manager puts on a copy it wants kept private (old `CONCEALED_TYPE`, `ONE_PASSWORD_TYPE`).
pub const PRIVATE_MARKS: [&str; 2] = ["org.nspasteboard.ConcealedType", "com.agilebits.onepassword"];

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    d.kinds = vec![clip_kind(), asked_kind()];
    d.effects = vec![EffectDecl { name: EFFECT_CLIP_ROWS, guarded: false }];
    d.verbs = declared_verbs();
    d.keys = declared_keys();
    // The cadence is a key; a late firing runs once. It runs where it fires: on every machine that has the body.
    // NEED[G154]: one claim for each machine is not built; today the job is the vault's one job.
    d.jobs = vec![JobDecl::new(JOB_CLEANUP, When::Setting(keys::CLEANUP_EVERY)).may_be_taken_again()];
    d.words = Words {
        purposes: Vec::new(),
        receipt_words: Vec::new(),
        error_words: words::ERROR_ALL.to_vec(),
        role_presets: vec![RolePreset {
            role: MEMBER,
            powers: [verbs::CAPTURE, verbs::LIST, verbs::FIND, verbs::REMOVE].into_iter().collect(),
        }],
    };
    // The job reads the clips its Grant reaches (`memory.read`) and deletes those it selects by the core's verb.
    use core_pack_api::decls::grant::powers::{DELETE, READ};
    d.grant_asked = GrantAsked { powers: [JOB_CLEANUP, READ, DELETE].into_iter().collect() };
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT)];
    d
}

/// A clip is a record of Memory's: found by the core's search, reached by an erase with the body switched off.
fn clip_kind() -> KindDecl {
    let mut clip = KindDecl::new(kinds::CLIP, TABLE_RECORD, Shape::Record);
    clip.indexed = Indexed { words: true, vector: false, graph: false };
    clip.erased_with = vec![KIND_LINEAGE, KIND_ARCHIVE_MARK, kinds::DELETE_ASKED];
    clip
}

/// A clip's `asked` row is written from its clip: read by whoever reads the clip, and by no other caller's view.
fn asked_kind() -> KindDecl {
    let mut asked = KindDecl::new(kinds::DELETE_ASKED, kinds::TABLE_DELETE_ASKED, Shape::Table);
    asked.readers = ReaderRule::ReadersOfSources;
    asked
}

fn declared_verbs() -> Vec<VerbDecl> {
    let fx = [EFFECT_CLIP_ROWS];
    vec![
        VerbDecl::write(verbs::CAPTURE, form::CAPTURE_ARGS, form::CAPTURED, REVERSIBLE_WORK, Undo::ByVerb { verb: verbs::REMOVE }, &fx),
        VerbDecl::read(verbs::LIST, form::LIST_ARGS, form::CLIPS),
        VerbDecl::read(verbs::FIND, form::FIND_ARGS, form::FOUND),
        // A removed clip has no copy left here: the core's delete, no way back of this pack's.
        VerbDecl::write(verbs::REMOVE, form::REMOVE_ARGS, form::REMOVED, DELETE_ITEMS, Undo::Unstated, &fx),
        // CHOICE[cleanup-class], ruled by the lead: reversible work on ONE condition, which a test proves: the verb's
        // own batch removes nothing, and every removal is an inner call of the core's `memory.delete`, judged by the
        // Gate under the delete's own class. When the core lets a person's own Setting approve these
        // deletes (CLIP-N1), the approval is the core's rule, and this verb's class is judged again; if the job ever
        // deletes in its own batch its class is `delete_items`.
        VerbDecl::write(verbs::CLEANUP, form::CLEANUP_ARGS, form::CLEANED, REVERSIBLE_WORK, Undo::Unstated, &fx),
    ]
}

fn declared_keys() -> Vec<KeyDecl> {
    use PlaceKind::{Machine, Person, Vault};
    let marks = Value::List(PRIVATE_MARKS.iter().map(|m| Value::Text((*m).to_owned())).collect());
    let every = Trigger::Every { period_ms: CLEANUP_EVERY_MS, first: None }.to_value();
    // The job reads the values of its one act at the vault: the clean-up's keys sit at the vault alone.
    vec![
        KeyDecl::new(keys::TRANSIENT_IS_PRIVATE, Value::Bool(true), Value::Bool(true), CompareRule::TrueIsStricter)
            .at(&[Vault, Person])
            .risky(),
        KeyDecl::new(keys::PRIVATE_MARKS, marks.clone(), marks, CompareRule::SupersetIsStricter).at(&[Vault, Person]).risky(),
        KeyDecl::new(keys::CAPTURE, Value::Bool(true), Value::Bool(true), CompareRule::NotComparable).at(&[Vault, Person]),
        // An absent value needs an order to stand in (the core refuses `NotComparable` here). These caps delete a
        // person's only copy, so the larger keeps more and is stricter, and absent (clean nothing) is the strictest
        // end: an unreadable row reads as absent and nothing is deleted behind it.
        KeyDecl::new(keys::CLEANUP_SIZE_BYTES, Value::Absent, Value::Absent, CompareRule::LargerIsStricter)
            .absent(AbsentEnd::Strictest, ValueType::Int)
            .risky(),
        KeyDecl::new(keys::CLEANUP_AGE_DAYS, Value::Absent, Value::Absent, CompareRule::LargerIsStricter)
            .absent(AbsentEnd::Strictest, ValueType::Int)
            .risky(),
        KeyDecl::new(keys::CLEANUP_LOW_DISK, Value::Bool(true), Value::Bool(true), CompareRule::NotComparable),
        // Not set: nothing is cleaned for want of room. 0, what an unreadable row reads as, cleans nothing either.
        KeyDecl::new(
            keys::CLEANUP_LOW_DISK_FREE_BYTES,
            Value::Absent,
            Value::Int(0),
            CompareRule::SmallerIsStricter,
        )
        .absent(AbsentEnd::Loosest, ValueType::Int),
        KeyDecl::new(keys::CLEANUP_EVERY, every.clone(), every, CompareRule::NotComparable)
            .on_change(ChangeHook { jobs_armed_again: vec![JOB_CLEANUP], waits_cleared: Vec::new() }),
        KeyDecl::new(keys::WATCH_POLL_MS, Value::Int(WATCH_POLL_MS), Value::Int(WATCH_POLL_MS), CompareRule::NotComparable).at(&[Vault, Machine]),
    ]
}
