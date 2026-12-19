//! The declaration of the RunPod pack: everything the core carries it by. Data only.

use super::forms::names as form;
use super::{PACK, effects, keys, kinds, ports, purposes, verbs, words};
use crate::rent_port as rent;
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes::{DELETE_ITEMS, OUTBOUND_SEND, REVERSIBLE_WORK};
use core_pack_api::decls::schedule::{JobDecl, When};
use core_pack_api::decls::setting::{Carrier, CompareRule, KeyDecl, Loss, Value, WorkBound};
use core_pack_api::rows::store::{KindDecl, Shape};
use core_pack_api::{BodyForm, Callers, Declaration, EffectDecl, FileDecl, GrantAsked};
use core_pack_api::{PortDecl, PortOperation, Reach, Undo, VerbDecl, Version, Words};
use std::collections::BTreeMap;

pub const VERSION: Version = Version::new(0, 1, 0);

/// The text for models that says what the pack is for, what its policy holds and why.
pub const PACK_TEXT: &[u8] = include_bytes!("PACK.md");

/// The one number of the two count Settings, by default: two leases open, two ever made.
const TWO_LEASES: i64 = 2;

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    d.kinds = vec![
        KindDecl::new(kinds::LEASE, kinds::LEASE, Shape::Table),
        KindDecl::new(kinds::QUOTE_LOG, kinds::QUOTE_LOG, Shape::Table),
    ];
    let effects = [effects::POD, effects::LEASE_ROWS];
    d.effects = effects
        .into_iter()
        .map(|name| EffectDecl {
            name,
            guarded: false,
        })
        .collect();
    d.verbs = declared_verbs();
    d.keys = declared_keys();
    d.ports_offered = vec![provider_port()];
    d.ports_filled = vec![rent::PORT];
    // Never send a paid create or an end twice when nobody can tell what became of it.
    d.never_sent_again = vec![
        (ports::PROVIDER, ports::CREATE),
        (ports::PROVIDER, ports::END),
    ];
    let powers = [
        verbs::QUOTE,
        verbs::UP,
        verbs::DOWN,
        verbs::LOOK_UP,
        verbs::OUTCOME,
        verbs::GUARD,
    ];
    d.grant_asked = GrantAsked {
        powers: powers.into_iter().collect(),
    };
    let guard = JobDecl::new(verbs::GUARD, When::PerArming).at_its_subject();
    d.jobs = vec![guard.under_power(verbs::GUARD)];
    let purpose = |p: &core_pack_api::base::fingerprint::Purpose| {
        Name::parse(p.as_str()).expect("a purpose of the pack is a name")
    };
    d.words = Words {
        purposes: purposes::ALL.iter().map(purpose).collect(),
        receipt_words: Vec::new(),
        error_words: words::ALL.to_vec(),
        role_presets: Vec::new(),
    };
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT)];
    d.requests = super::wire::requests();
    d
}

/// The port to RunPod. The snapshot is a read outside; the create and the end are effects outside
/// that RunPod can be asked about again by the lease's idempotency key.
fn provider_port() -> PortDecl {
    let operation = |name: Name, reach: Reach| {
        PortOperation::new(name, reach, form::REQUEST_FRAME, form::FAR_ANSWER)
    };
    let effect = |name: Name| PortOperation {
        look_up: true,
        ..operation(name, Reach::EffectOutside)
    };
    PortDecl::new(ports::PROVIDER, form::REQUEST_FRAME, form::FAR_ANSWER)
        .with(operation(ports::SNAPSHOT, Reach::ReadOutside))
        .with(effect(ports::CREATE))
        .with(effect(ports::END))
}

/// The verbs. The four entries of `gpu.rent` are `Callers::CoreOnly` by `.filling`; the outcome is
/// the core's alone.
fn declared_verbs() -> Vec<VerbDecl> {
    let snapshot = |verb: VerbDecl| verb.calling(ports::PROVIDER, ports::SNAPSHOT);
    let pod = [effects::POD, effects::LEASE_ROWS];
    let quote = VerbDecl::read(verbs::QUOTE, rent::FORM_QUOTE_ASK, rent::FORM_TERMS);
    let quote = snapshot(quote)
        .filling(rent::PORT, rent::QUOTE)
        .logged_in(kinds::QUOTE_LOG);
    // Up spends money from the pod's create: Down gives none back, so it is one-way.
    let up = VerbDecl::write(
        verbs::UP,
        rent::FORM_UP,
        rent::FORM_STATE,
        OUTBOUND_SEND,
        Undo::OneWay,
        &pod,
    );
    let mut up = snapshot(up)
        .calling(ports::PROVIDER, ports::CREATE)
        .filling(rent::PORT, rent::UP);
    up.on_outcome = Some(verbs::OUTCOME);
    // Down ends the pod, and its scratch disk with it: what was on it and not streamed home is
    // gone.
    let down = VerbDecl::write(
        verbs::DOWN,
        rent::FORM_DOWN,
        rent::FORM_STATE,
        DELETE_ITEMS,
        Undo::OneWay,
        &pod,
    );
    let mut down = snapshot(down)
        .calling(ports::PROVIDER, ports::END)
        .filling(rent::PORT, rent::DOWN);
    down.losses = vec![Loss::DataWithNoCopy];
    down.on_outcome = Some(verbs::OUTCOME);
    // LookUp records the seen pod id and measured bill on the lease row so subsequent calls never
    // lose correlation or re-query once measured.
    let look_up = VerbDecl::write(
        verbs::LOOK_UP,
        rent::FORM_LOOK_UP,
        rent::FORM_STATE,
        REVERSIBLE_WORK,
        Undo::Unstated,
        &[effects::LEASE_ROWS],
    );
    let look_up = snapshot(look_up).filling(rent::PORT, rent::LOOK_UP);
    // The outcome of a create or an end: only the core calls it; it records the created pod id or
    // clears the in-flight end marker on the lease row.
    let outcome = VerbDecl::write(
        verbs::OUTCOME,
        form::OUTCOME_TOLD,
        form::NOTHING,
        REVERSIBLE_WORK,
        Undo::Unstated,
        &[effects::LEASE_ROWS],
    );
    let outcome = VerbDecl {
        callers: Callers::CoreOnly,
        ..outcome
    };
    vec![quote, up, down, look_up, outcome, guard(), statement()]
}

/// The guard: the pack's own job, armed for each open lease. It ends a pod past its `stopAt`, one
/// a Down asked to end, or one RunPod bills above its listed rate plus 5 % and a cent an hour, and
/// disarms once the bill is measured.
fn guard() -> VerbDecl {
    let pod = [effects::POD, effects::LEASE_ROWS];
    let guard = VerbDecl::write(
        verbs::GUARD,
        form::ARMED_LEASE,
        form::NOTHING,
        REVERSIBLE_WORK,
        Undo::Unstated,
        &pod,
    );
    let mut guard = guard
        .calling(ports::PROVIDER, ports::SNAPSHOT)
        .calling(ports::PROVIDER, ports::END);
    guard.losses = vec![Loss::DataWithNoCopy];
    guard.on_outcome = Some(verbs::OUTCOME);
    guard
}

/// The statement of one lease, asked by gpu-jobs' look-up form (its key and the account), read by
/// whoever may read the pack's rows.
fn statement() -> VerbDecl {
    VerbDecl::read(verbs::STATEMENT, rent::FORM_LOOK_UP, form::STATEMENT)
        .calling(ports::PROVIDER, ports::SNAPSHOT)
}

/// The Setting keys. No bound on price, run length or spend is compiled in: the policy holds them,
/// and the two counts are Settings of their own.
fn declared_keys() -> Vec<KeyDecl> {
    let leases = Value::Int(TWO_LEASES);
    let none = Value::Int(0);
    let empty = Value::Map(BTreeMap::new());
    let count = |key: Name| {
        KeyDecl::new(
            key,
            leases.clone(),
            none.clone(),
            CompareRule::SmallerIsStricter,
        )
        .refuses_work(WorkBound::Count, Some(Carrier::Loss(Loss::MoneyLeaving)))
    };
    vec![
        count(keys::MAX_OPEN),
        count(keys::MAX_NEW),
        // RISKY: it holds the campaign ceiling and the permission: changed only by the Owner, or
        // under a Grant of his that names it (the issuer's own facts come that way).
        KeyDecl::new(
            keys::POLICY,
            empty.clone(),
            empty,
            CompareRule::NotComparable,
        )
        .risky(),
    ]
}
