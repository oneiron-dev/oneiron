//! The declaration of the share pack: everything the core carries it by. Data only.

use crate::forms::names as form;
use crate::{JOB_ASSEMBLE, PACK, STATUS_LINE, effects, intake, keys, kinds, ports, purposes, verbs, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::powers::DELETE_OWN;
use core_pack_api::decls::checkin::classes::{OUTBOUND_SEND, REVERSIBLE_WORK, STANDING_GRANT_WORK};
use core_pack_api::decls::schedule::{JobDecl, When};
use core_pack_api::decls::secret::{CapsuleClass, RequestClass, RequestShape, RequestTable, SealedFormatDecl};
use core_pack_api::decls::setting::{CompareRule, KeyDecl, Loss, PlaceKind, Value};
use core_pack_api::rows::memory::TABLE_RECORD;
use core_pack_api::rows::store::{KindDecl, Shape};
use core_pack_api::{BodyForm, Callers, Declaration, EffectDecl, FileDecl, GrantAsked, PortDecl, PortOperation, Reach, RiskyAsked, RolePreset, ShownTo, Undo, VerbDecl, Version, Words};

pub const VERSION: Version = Version::new(0, 1, 0);

/// The text for models that says what the pack is for.
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

/// The defaults of the keys. `// CHOICE[share-4]`: one batch a month with a preview, not an offer every 15 minutes.
pub mod defaults {
    /// The JOB'S OWN look, not a person's key: every day, so the UTC calendar month a batch is for (its id is its
    /// month) is never missed; a fixed thirty-day period skips one (31 Jan, then 2 Mar). A switch turned off retires
    /// a batch in preview within a day.
    pub const LOOK_MS: u64 = DAY_MS;
    /// The cadence of the key `share.every` (brief, section 2: Text, default one month): one batch per UTC calendar
    /// month, as old `CT/link.rs` `training_month` names a month. The body knows no other cadence; a value it does
    /// not know reads as this one.
    pub const EVERY: &str = "month";
    /// The window of the preview, in days (ruled on OF-626, 3 Nov 2026: an Admin may change it).
    pub const PREVIEW_DAYS: i64 = 7;
    pub use core_pack_api::decls::schedule::DAY_MS;
    /// The purpose of the pack `model` whose role binds the tag slot: `tag`, a default entry of `model.purposes`
    /// bound to the role `extraction_encoder` (`shared/names/model-routing.md`, the tag slot).
    pub const FILTER_PURPOSE: &str = "tag";
}

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    d.kinds = declared_kinds();
    d.effects = vec![EffectDecl { name: effects::BATCH_ROWS, guarded: false }, EffectDecl { name: effects::INTAKE, guarded: false }];
    d.verbs = declared_verbs();
    d.keys = declared_keys();
    // On the home machine; not taken again while a batch is in preview (the body answers `share.in_preview`).
    d.jobs = vec![JobDecl::new(JOB_ASSEMBLE, When::Every { period_ms: defaults::LOOK_MS }).on_the_home_machine().may_be_taken_again().under_power(JOB_ASSEMBLE)];
    d.ports_offered = vec![intake_port()];
    d.words = Words {
        purposes: purposes::ALL.iter().map(|p| Name::parse(p.as_str()).expect("a purpose of the pack is a name")).collect(),
        receipt_words: words::RECEIPT_WORDS.to_vec(),
        error_words: words::ERROR_WORDS.to_vec(),
        role_presets: role_presets(),
    };
    // The work no person starts: the monthly assemble, the send it calls (held for the window), the outcome entry,
    // and the core's `memory.delete_own` by which the job deletes the pieces it wrote. `model.tag` (the nested call
    // of the filter, bound to a local route: G35) and the release of ground (c) of G29 wait for the core and the
    // pack `model`: see NOTES.md.
    d.grant_asked = GrantAsked { powers: [JOB_ASSEMBLE, verbs::SEND, verbs::SEND_SETTLE, crate::model::TAG, DELETE_OWN].into_iter().collect() };
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT), FileDecl::of("status-line.txt", STATUS_LINE.as_bytes())];
    d.requests = RequestTable { shapes: requests() };
    // A piece is a capsule to a key the intake published. The seal is the core's (need SHARE-SEAL).
    // The install's one ask: the Owner is asked once whether to let `share.on` through; the switch stays off.
    d.risky_asked = vec![RiskyAsked { key: keys::ON, why: "a monthly share of the vault's talk, with what identifies a person removed, leaves to the engine's maker".into() }];
    d.sealed_formats = vec![SealedFormatDecl { purpose: Name::parse(purposes::SEALED_PIECE.as_str()).expect("a purpose is a name"), class: CapsuleClass::ToSomeoneElse }];
    d
}

/// The table of outside requests (brief section 2, D10): no secret, no account, no vault id.
pub fn requests() -> Vec<RequestShape> {
    let shape = |method: &str, path: &str, class| RequestShape { host: intake::HOST.into(), method: method.into(), path: path.into(), class };
    vec![shape("GET", intake::KEYS_PATH, RequestClass::Read), shape("POST", intake::BATCHES_PATH, RequestClass::Send), shape("POST", intake::RECEIPTS_PATH, RequestClass::Read)]
}

/// The kinds. A piece holds content: it is a record of Memory's whose lineage names its sources, so the view gives it
/// only to the readers of every source and an erase of a source takes it (the guide, part 3). A batch and a code name
/// the vault's sources, messages and pieces by key: they stay on the home machine (brief, section 2).
fn declared_kinds() -> Vec<KindDecl> {
    const HOME: &str = "it names the vault's sources, messages and pieces by key: it stays on the home machine";
    vec![
        KindDecl::new(kinds::BATCH, kinds::BATCH, Shape::Table).stays_on_one_machine(HOME),
        KindDecl::new(kinds::PIECE, TABLE_RECORD, Shape::Record),
        KindDecl::new(kinds::CODE, kinds::CODE, Shape::Table).stays_on_one_machine(HOME),
        KindDecl::new(kinds::RECEIPT, kinds::RECEIPT, Shape::Table),
    ]
}

/// The port a request to the intake leaves through.
fn intake_port() -> PortDecl {
    let read = |name: Name| PortOperation::new(name, Reach::ReadOutside, form::REQUEST_FRAME, form::FAR_ANSWER);
    // No look-up: "taken" or "not there" needs an answer whose signature is CHECKED (SHARE-SEAL), and the intake's
    // `unknown` never says a code was not seen; an unknown outcome goes to the Owner.
    let send = PortOperation::new(ports::SEND, Reach::EffectOutside, form::REQUEST_FRAME, form::FAR_ANSWER);
    PortDecl::new(ports::INTAKE, form::REQUEST_FRAME, form::FAR_ANSWER).with(read(ports::KEYS)).with(send).with(read(ports::RECEIPTS))
}

/// The verbs. Every one acts at the call's place.
fn declared_verbs() -> Vec<VerbDecl> {
    let one_way = |name: Name, input: Name| VerbDecl::write(name, input, form::BATCH_STATE, REVERSIBLE_WORK, Undo::OneWay, &[effects::BATCH_ROWS]);
    // No undo is named: the brief's `share.skip` takes the batch out of preview but withdraws no hold of the Gate's
    // (SHARE-DELAY-WINDOW), so it is no true undo of the assemble yet.
    let assemble = VerbDecl::write(JOB_ASSEMBLE, form::NOTHING, form::ASSEMBLED, REVERSIBLE_WORK, Undo::Unstated, &[effects::BATCH_ROWS]);
    let mut send = VerbDecl::write(verbs::SEND, form::BATCH_REF, form::BATCH_STATE, OUTBOUND_SEND, Undo::OneWay, &[effects::INTAKE, effects::BATCH_ROWS])
        .calling(ports::INTAKE, ports::KEYS)
        .calling(ports::INTAKE, ports::SEND);
    send.losses = vec![Loss::SecretLeaving];
    // Shown to contacts: the intake, as one contact (the brief: "shows to contacts (us, as a contact)"); bound to
    // the one named contact when the release of ground (c) lands (G29).
    send.shows_to = ShownTo::Input { people: false, contacts: true };
    send.on_outcome = Some(verbs::SEND_SETTLE);
    let mut withdraw = VerbDecl::write(verbs::WITHDRAW, form::WITHDRAW_ARGS, form::BATCH_STATE, OUTBOUND_SEND, Undo::OneWay, &[effects::INTAKE, effects::BATCH_ROWS]).calling(ports::INTAKE, ports::SEND);
    withdraw.on_outcome = Some(verbs::SEND_SETTLE);
    // The entry that hears the outcome of a send or a withdrawal: only the core calls it. It reads the intake's
    // signed receipts and settles the batch once; no verb takes a settlement back.
    let settle = VerbDecl { callers: Callers::CoreOnly, ..VerbDecl::write(verbs::SEND_SETTLE, form::OUTCOME_TOLD, form::NOTHING, STANDING_GRANT_WORK, Undo::OneWay, &[effects::BATCH_ROWS]).calling(ports::INTAKE, ports::RECEIPTS) };
    vec![
        assemble,
        VerbDecl::read(verbs::PREVIEW, form::BATCH_REF, form::PREVIEW),
        one_way(verbs::DROP, form::DROP_ARGS),
        one_way(verbs::REDACT, form::REDACT_ARGS),
        // CHOICE[share-7]: the skip is the pack's own verb, by which it withdraws its own held send.
        one_way(verbs::SKIP, form::BATCH_REF),
        send,
        settle,
        withdraw,
        VerbDecl::read(verbs::STATUS, form::NOTHING, form::STATUS),
    ]
}

/// The Setting keys, each with its default and its mark.
fn declared_keys() -> Vec<KeyDecl> {
    let off = |name: Name| KeyDecl::new(name, Value::Bool(false), Value::Bool(false), CompareRule::FalseIsStricter);
    let every = Value::Text(defaults::EVERY.into());
    vec![
        // CHOICE[share-admin]: RISKY, it stands before a secret leaving; the Owner, or a Grant of his that names it.
        off(keys::ON).risky(),
        KeyDecl::new(keys::MEMBER_MAY_LEAVE, Value::Bool(false), Value::Bool(false), CompareRule::NotComparable),
        // One person's own choice about their own data: NORMAL, at the person. "out" (true) is stricter.
        KeyDecl::new(keys::MEMBER_OUT, Value::Bool(false), Value::Bool(true), CompareRule::TrueIsStricter).at(&[PlaceKind::Person]),
        KeyDecl::new(keys::EVERY, every.clone(), every, CompareRule::NotComparable),
        KeyDecl::new(keys::PREVIEW_DAYS, Value::Int(defaults::PREVIEW_DAYS), Value::Int(defaults::PREVIEW_DAYS), CompareRule::LargerIsStricter),
    ]
}

/// Admin and Owner hold preview, drop, redact, skip, withdraw; a Member and a Guest hold `share.status`.
fn role_presets() -> Vec<RolePreset> {
    use core_pack_api::decls::grant::roles::{ADMIN, GUEST, MEMBER};
    use verbs::*;
    let admin = vec![PREVIEW, DROP, REDACT, SKIP, WITHDRAW, STATUS];
    vec![RolePreset { role: ADMIN, powers: admin }, RolePreset { role: MEMBER, powers: vec![STATUS] }, RolePreset { role: GUEST, powers: vec![STATUS] }]
}
