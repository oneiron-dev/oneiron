//! The declaration of the app pack: data the core carries it by.

use crate::forms::names as form;
use crate::{EFFECT_APP_ROWS, PACK, POWER_ADMIN, keys, kinds, verbs, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::grant::roles::MEMBER;
use core_pack_api::decls::setting::{CompareRule, KeyDecl, PlaceKind, Value};
use core_pack_api::rows::store::{KindDecl, ReaderRule, Shape};
use core_pack_api::runner;
use core_pack_api::{BodyForm, Declaration, EffectDecl, FileDecl, RolePreset, Undo, VerbDecl, Version, Words};

/// The version of this pack's declaration.
pub const VERSION: Version = Version::new(0, 1, 0);

/// The text for models (`PACK.md`).
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

/// The runner pack asked for by default, and its fence for a handler.
// NAMES[sandbox-runner]: no names file yet; these are the names the contract's own example gives
// (`core_pack_api::runner`): the pack `sandbox`, the fence `sandbox.fence.in_program`.
pub const RUNNER_DEFAULT: Name = Name::new("sandbox");
pub const RUNNER_FENCE_DEFAULT: Name = Name::new("sandbox.fence.in_program");

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    // CHOICE[APP-2]: one pack for the handler and the state.
    d.kinds = vec![app_kind(kinds::BACKEND), app_kind(kinds::STATE)];
    d.effects = vec![EffectDecl { name: EFFECT_APP_ROWS, guarded: false }];
    d.verbs = declared_verbs();
    d.keys = declared_keys();
    // CHOICE[APP-3]: it fills no port (an app's body is code; `artifacts` fills the port for its files).
    // CHOICE[APP-4]: an app holds a Grant as a row of this pack, not as a person (G39, not built): the pack asks
    // for no Grant of its own.
    d.words = Words {
        purposes: Vec::new(),
        receipt_words: Vec::new(),
        error_words: words::ERROR_ALL.to_vec(),
        // `app.enable`, the power of every verb but `app.handle` (the brief's `app.admin`), is given by name, in no preset; a caller of the app needs `app.handle`.
        role_presets: vec![RolePreset { role: MEMBER, powers: [verbs::HANDLE].into_iter().collect() }],
    };
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT)];
    d
}

/// Both kinds are rows of a table of their own, written from the artifact's row: shown to its readers, erased
/// with it.
fn app_kind(name: Name) -> KindDecl {
    let mut kind = KindDecl::new(name.clone(), name, Shape::Table);
    kind.readers = ReaderRule::ReadersOfSources;
    kind
}

fn admin(mut verb: VerbDecl) -> VerbDecl {
    verb.power = POWER_ADMIN;
    verb
}

fn declared_verbs() -> Vec<VerbDecl> {
    let fx = [EFFECT_APP_ROWS];
    let mut handle = VerbDecl::write(
        verbs::HANDLE,
        form::REQUEST,
        form::RESPONSE,
        REVERSIBLE_WORK,
        Undo::ByVerb { verb: verbs::STATE_CLEAR },
        &fx,
    )
    .calling(runner::PORT, runner::START)
    .calling(runner::PORT, runner::RESUME)
    .calling(runner::PORT, runner::DROP);
    // The answer is the app's response, content: not kept for a repeat (a repeat runs the handler again).
    handle.answer_not_kept = true;
    vec![
        // CHOICE[APP-5]: a server side is off for each artifact until a person turns it on.
        admin(VerbDecl::write(verbs::ENABLE, form::ENABLE, form::BACKEND_STATE, REVERSIBLE_WORK, Undo::ByVerb { verb: verbs::DISABLE }, &fx)),
        admin(VerbDecl::write(verbs::DISABLE, form::APP_NAMED, form::BACKEND_STATE, REVERSIBLE_WORK, Undo::ByVerb { verb: verbs::ENABLE }, &fx)),
        handle,
        admin(VerbDecl::read(verbs::STATE_READ, form::APP_NAMED, form::STATES)),
        // A swap replaces a value of the app's scratch state; no verb of this pack puts the old value back.
        admin(VerbDecl::write(verbs::STATE_COMPARE_AND_SET, form::STATE_SWAP_ASKED, form::STATE_WRITTEN, REVERSIBLE_WORK, Undo::Unstated, &fx)),
        admin(VerbDecl::write(verbs::STATE_CLEAR, form::APP_NAMED, form::STATE_CLEARED, REVERSIBLE_WORK, Undo::OneWay, &fx)),
    ]
}

fn declared_keys() -> Vec<KeyDecl> {
    // Both guard what a guest can reach (a weaker fence, another runner): risky, the Owner's to change.
    vec![
        KeyDecl::new(keys::RUNNER, Value::Name(RUNNER_DEFAULT), Value::Name(RUNNER_DEFAULT), CompareRule::NotComparable)
            .at(&[PlaceKind::Vault])
            .risky(),
        KeyDecl::new(keys::RUNNER_FENCE, Value::Name(RUNNER_FENCE_DEFAULT), Value::Name(RUNNER_FENCE_DEFAULT), CompareRule::NotComparable)
            .at(&[PlaceKind::Vault])
            .risky(),
    ]
}
