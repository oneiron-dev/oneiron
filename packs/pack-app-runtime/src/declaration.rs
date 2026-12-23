//! The declaration of the app pack: data the core carries it by.

use crate::forms::artifacts;
use crate::forms::names as form;
use crate::{EFFECT_APP_ROWS, PACK, POWER_ADMIN, kinds, verbs, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::grant;
use core_pack_api::decls::grant::roles::MEMBER;
use core_pack_api::rows::store::{KindDecl, ReaderRule, Shape};
use core_pack_api::runner;
use core_pack_api::{BodyForm, Declaration, EffectDecl, FileDecl, RolePreset, Undo, VerbDecl, Version, Words};

/// The version of this pack's declaration. 0.2.0 (the minor number, after the landing of 0.1.0): `app.enable` lost
/// its handler, `app.handle`, `app.enable` and `app.disable` their undos, and the stored `app.backend` row its form
/// (NOTES.md, "A backend row of the landed form").
pub const VERSION: Version = Version::new(0, 2, 0);

/// The text for models (`PACK.md`).
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    // CHOICE[APP-2]: one pack for the handler and the state.
    d.kinds = vec![app_kind(kinds::BACKEND).both_stand(), app_kind(kinds::STATE).both_stand()];
    d.effects = vec![EffectDecl { name: EFFECT_APP_ROWS, guarded: false }];
    d.verbs = declared_verbs();
    // No Setting: which runner and fence serve the core's runner port is the core's and the host's (J1), never a
    // key of this pack.
    // CHOICE[APP-3]: it fills no port (an app's body is code; `artifacts` fills the port for its files).
    // CHOICE[APP-4]: an app holds a Grant as a row of this pack, not as a person (G39, not built). The pack asks
    // only the two reads of `artifacts` its body calls inside `app.handle` and `app.enable` (whether the published
    // pointer admits the caller; an entry of the pinned tree, each judged for the proved caller) and the core's read
    // power, without which an inner act's view is narrowed to no row.
    d.grant_asked.powers = [artifacts::ADMITS, artifacts::TREE_READ, grant::powers::READ].into_iter().collect();
    d.words = Words {
        purposes: Vec::new(),
        receipt_words: Vec::new(),
        error_words: words::ERROR_ALL.to_vec(),
        // `app.enable`, the power of every verb but `app.handle` (the brief's `app.admin`), is given by name, in no
        // preset; a caller of the app needs `app.handle`. The preset alone opens no app: the body answers only a
        // caller the artifact's published pointer admits (`artifacts.admits`).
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
    // The guide's part 3 over the brief's line: a request declares NO undo. `app.state.clear` would take the state
    // other requests wrote and bring no overwritten value back; it stays a verb of its own.
    let mut handle = VerbDecl::write(verbs::HANDLE, form::REQUEST, form::RESPONSE, REVERSIBLE_WORK, Undo::Unstated, &fx)
    .calling(runner::PORT, runner::START)
    .calling(runner::PORT, runner::RESUME)
    .calling(runner::PORT, runner::DROP);
    // The answer is the app's response, content: the Gate keeps it for no repeat. A repeat of an applied call is
    // answered done with empty output and the handler does not run again; a new request is a new call.
    handle.answer_not_kept = true;
    vec![
        // CHOICE[APP-5]: a server side is off for each artifact until a person turns it on. Neither verb declares an
        // undo: an enable over an off row pins the tree published NOW (not the pin the row held), and a disable's
        // reverse would pin it again the same way; neither restores the row as it stood.
        admin(VerbDecl::write(verbs::ENABLE, form::ENABLE, form::BACKEND_STATE, REVERSIBLE_WORK, Undo::Unstated, &fx)),
        admin(VerbDecl::write(verbs::DISABLE, form::APP_NAMED, form::BACKEND_STATE, REVERSIBLE_WORK, Undo::Unstated, &fx)),
        handle,
        admin(VerbDecl::read(verbs::STATE_READ, form::APP_NAMED, form::STATES)),
        admin(VerbDecl::write(verbs::STATE_CLEAR, form::APP_NAMED, form::STATE_CLEARED, REVERSIBLE_WORK, Undo::OneWay, &fx)),
    ]
}
