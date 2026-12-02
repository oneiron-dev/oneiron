//! The declaration of the identity pack: data only. The core installs it, pins it, shows its verbs, arms its job
//! and judges every call from it.

use std::collections::BTreeMap;

use crate::forms::names as form;
use crate::rule_rows::rules_to_value;
use crate::selection::default_rules;
use crate::standing::{Marks, Warmup};
use crate::{PACK, effects, keys, kinds, port, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::{powers, roles};
use core_pack_api::decls::schedule::{JobDecl, When};
use core_pack_api::decls::setting::{CompareRule, KeyDecl, PlaceKind, Value};
use core_pack_api::rows::store::{KindDecl, ReaderRule, Shape};
use core_pack_api::{BodyForm, Declaration, EffectDecl, FileDecl, GrantAsked, PortDecl, PortOperation, Reach, RolePreset, Undo, VerbDecl, Version, Words};

pub const VERSION: Version = Version::new(0, 1, 0);

/// 90 days in seconds: how long a released address of the vault's own is given to nobody else.
pub const RELEASE_HOLD_SECS: i64 = 7_776_000;
/// The mode a newly bound account of the owner's starts at for sends.
pub const START_MODE_ALWAYS_ASK: Name = Name::new("always_ask");
/// After how long a request with no known outcome is looked up: one minute.
pub const SETTLE_AFTER_MS: i64 = 60_000;

/// The text for models that says what the pack is for.
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    d.kinds = declared_kinds();
    d.effects = [effects::ADDRESS_ROWS, effects::PASSPORT_ROWS, effects::SIGNAL_ROWS, effects::PROVISION].into_iter().map(|name| EffectDecl { name, guarded: false }).collect();
    d.verbs = declared_verbs();
    d.keys = declared_keys();
    // The one job: armed for one requested address, it asks the provider's `prove` and settles the row.
    // CHOICE[chid-settle]: an armed job of the pack's own, not a verb the Gate calls with a request's outcome.
    d.jobs = vec![JobDecl::new(verbs::SETTLE, When::PerArming).at_its_subject().under_power(verbs::SETTLE)];
    d.ports_offered = vec![provider_port()];
    d.ports_filled = vec![port::PROVIDER];
    d.words = Words { purposes: Vec::new(), receipt_words: words::RECEIPTS.to_vec(), error_words: words::ERRORS.to_vec(), role_presets: role_presets() };
    // The Grant it asks for itself: its job, the read its job needs, and the provider's `prove` it calls there.
    d.grant_asked = GrantAsked { powers: [verbs::SETTLE, verbs::MAKE_TOLD, powers::READ].into_iter().collect() };
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT)];
    d
}

fn declared_kinds() -> Vec<KindDecl> {
    // An address: one row per platform and address, so an address has one holder (the row's key is the address).
    // Its signals sit under its key and go with it, on an erase and on a delete.
    let mut address = KindDecl::new(kinds::ADDRESS, kinds::ADDRESS, Shape::Table);
    address.erased_with = vec![kinds::SIGNAL];
    // The passport is written from the thread's row: it is read by who reads the thread, and an erase of the
    // thread takes it. One row per thread, under a key made from the thread's key.
    // CHOICE[chid-passport-row]: a row of a table, not a Claim: a thread is another pack's row, and one key per
    // thread is what makes "one passport" hold when two machines write first.
    let passport = KindDecl::new(kinds::PASSPORT, kinds::PASSPORT, Shape::Table).read_by(ReaderRule::ReadersOfSources);
    let signal = KindDecl::new(kinds::SIGNAL, kinds::SIGNAL, Shape::Table);
    vec![address, passport, signal]
}

fn declared_verbs() -> Vec<VerbDecl> {
    let rows = [effects::ADDRESS_ROWS];
    let asked = [effects::ADDRESS_ROWS, effects::PROVISION];
    let work = classes::REVERSIBLE_WORK;
    vec![
        VerbDecl::read(verbs::SELECT, form::SELECT_ARGS, form::SELECTED),
        VerbDecl::read(verbs::READ, form::READ_ARGS, form::READ_ANSWER),
        // The first pin of a thread never changes a passport that stands; the owner's change (`repin`) writes the
        // one row again, and a second repin puts the first address back.
        VerbDecl::write(verbs::PIN, form::PIN_ARGS, form::PINNED, work.clone(), Undo::ByVerb { verb: verbs::REPIN }, &[effects::PASSPORT_ROWS]),
        VerbDecl::write(verbs::REPIN, form::PIN_ARGS, form::PINNED, work.clone(), Undo::ByVerb { verb: verbs::REPIN }, &[effects::PASSPORT_ROWS]),
        VerbDecl::write(verbs::BIND, form::BIND_ARGS, form::CHANGED, work.clone(), Undo::ByVerb { verb: verbs::UNBIND }, &rows),
        VerbDecl::write(verbs::UNBIND, form::ADDRESS_REF, form::CHANGED, work.clone(), Undo::ByVerb { verb: verbs::BIND }, &rows),
        // A request leaves the vault through the pack that provides the address, and what a provider makes (a
        // mailbox, a number) may have no way back: the class and the undo are the strictest of what a filler does,
        // so one yes of the Owner's covers the filler's own send and no other is asked.
        VerbDecl::write(verbs::REQUEST, form::REQUEST_ARGS, form::CHANGED, classes::OUTBOUND_SEND, Undo::OneWay, &asked)
            .calling(port::PROVIDER, port::DESCRIBE)
            .calling(port::PROVIDER, port::PROVISION),
        // Inside the hold the last holder asks for the address again; after it the address may be another's.
        VerbDecl::write(verbs::RELEASE, form::ADDRESS_REF, form::CHANGED, work.clone(), Undo::ByVerbWithin { verb: verbs::REQUEST, window: keys::RELEASE_HOLD }, &asked)
            .calling(port::PROVIDER, port::RELEASE),
        VerbDecl::write(verbs::ROTATE, form::ADDRESS_REF, form::CHANGED, classes::OUTBOUND_SEND, Undo::OneWay, &asked)
            .calling(port::PROVIDER, port::DESCRIBE)
            .calling(port::PROVIDER, port::PROVISION),
        // The job's verb: a row is settled from the provider's answer and can be settled again; no way back is named.
        VerbDecl::write(verbs::SETTLE, form::ARMED, form::CHANGED, work.clone(), Undo::Unstated, &rows).calling(port::PROVIDER, port::PROVE),
        VerbDecl::write(verbs::SIGNAL, form::SIGNAL_ARGS, form::SIGNAL_NOTED, work.clone(), Undo::Unstated, &[effects::SIGNAL_ROWS]),
        // A provider's own act tells what became of its make: rows of this pack change, nothing leaves. It is the
        // entry of an operation of the pack's own port, so a provider's outcome entry reaches it as a fill, with
        // no ask (a nested call of a verb from another pack's own act would be held for one).
        VerbDecl::write(verbs::MAKE_TOLD, form::MAKE_TOLD, form::NOTHING, work, Undo::Unstated, &rows).filling(port::PROVIDER, port::MAKE_TOLD),
    ]
}

/// The port: five operations, each answered inside the vault by the pack that provides this kind of address.
fn provider_port() -> PortDecl {
    PortDecl::new(port::PROVIDER, form::PROVISION_REQUEST, form::PROVISIONED)
        .with(PortOperation::new(port::DESCRIBE, Reach::Inside, form::NOTHING, form::DESCRIBED))
        .with(PortOperation::new(port::PROVISION, Reach::Inside, form::PROVISION_REQUEST, form::PROVISIONED))
        .with(PortOperation::new(port::PROVE, Reach::Inside, form::PROVE_REQUEST, form::PROVED))
        .with(PortOperation::new(port::RELEASE, Reach::Inside, form::RELEASE_REQUEST, form::RELEASED))
        .with(PortOperation::new(port::SIGNALS, Reach::Inside, form::SIGNALS_REQUEST, form::SIGNALS_SEEN))
        .with(PortOperation::new(port::MAKE_TOLD, Reach::Inside, form::MAKE_TOLD, form::NOTHING))
}

fn int_map(entries: &[(&str, u64)]) -> Value {
    Value::Map(entries.iter().map(|(name, number)| ((*name).to_owned(), Value::Int(i64::try_from(*number).unwrap_or(i64::MAX)))).collect::<BTreeMap<_, _>>())
}

/// The default of `identity.standing.marks`.
pub fn marks_value(marks: Marks) -> Value {
    int_map(&[
        ("complaints_constrained", marks.complaints_constrained),
        ("bounces_constrained", marks.bounces_constrained),
        ("complaints_degraded", marks.complaints_degraded),
        ("bounces_degraded", marks.bounces_degraded),
    ])
}

/// The default of `identity.standing.warmup`.
pub fn warmup_value(warmup: Warmup) -> Value {
    int_map(&[
        ("warming_deliveries", warmup.warming_deliveries),
        ("warming_replies", warmup.warming_replies),
        ("good_deliveries", warmup.good_deliveries),
        ("good_replies", warmup.good_replies),
    ])
}

fn declared_keys() -> Vec<KeyDecl> {
    let vault = [PlaceKind::Vault];
    // The six rule rows. A preference: the nearest place's value is read, then the row's priority. Refuses nothing.
    let rules = rules_to_value(&default_rules::<Id>(), |_| None);
    let select_rules = KeyDecl::new(keys::SELECT_RULES, rules.clone(), rules, CompareRule::NotComparable).at(&[PlaceKind::Vault, PlaceKind::Project, PlaceKind::Person]);
    // RISKY (a secret leaving): mail meant for the last holder would reach the next one. The longer is stricter.
    let hold = KeyDecl::new(keys::RELEASE_HOLD, Value::Int(RELEASE_HOLD_SECS), Value::Int(i64::MAX), CompareRule::LargerIsStricter).at(&vault).risky();
    // RISKY (who can reach his accounts): it stands before a send under the owner's own name.
    let start_mode = Value::Name(START_MODE_ALWAYS_ASK);
    let start = KeyDecl::new(keys::DELEGATED_START_MODE, start_mode.clone(), start_mode, CompareRule::NotComparable).at(&vault).risky();
    // The engine's numbers, kept as defaults: other mail services block an address that bounces. They refuse nothing.
    let marks = marks_value(Marks::DEFAULT);
    let standing_marks = KeyDecl::new(keys::STANDING_MARKS, marks.clone(), marks, CompareRule::NotComparable).at(&vault);
    let warmup = warmup_value(Warmup::DEFAULT);
    let standing_warmup = KeyDecl::new(keys::STANDING_WARMUP, warmup.clone(), warmup, CompareRule::NotComparable).at(&vault);
    let settle_after = KeyDecl::new(keys::SETTLE_AFTER_MS, Value::Int(SETTLE_AFTER_MS), Value::Int(SETTLE_AFTER_MS), CompareRule::NotComparable).at(&vault);
    vec![select_rules, hold, start, standing_marks, standing_warmup, settle_after]
}

/// The Owner holds every verb by his role. An admin manages addresses; a member reads, selects, pins and binds an
/// account of their own; a delegate (an agent) reads and selects.
fn role_presets() -> Vec<RolePreset> {
    let reads = [verbs::READ, verbs::SELECT];
    let own = [verbs::PIN, verbs::BIND, verbs::UNBIND, verbs::SIGNAL];
    let manage = [verbs::REQUEST, verbs::RELEASE, verbs::ROTATE];
    vec![
        RolePreset { role: roles::ADMIN, powers: reads.iter().chain(&own).chain(&manage).cloned().collect() },
        RolePreset { role: roles::MEMBER, powers: reads.iter().chain(&own).cloned().collect() },
        RolePreset { role: roles::DELEGATE, powers: reads.to_vec() },
    ]
}

