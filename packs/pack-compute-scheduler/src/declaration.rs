//! The declaration of the compute pack: everything the core carries it by. Data only.

use crate::body::METER_EVERY_MS;
use crate::names::{RENT, effect, form, key, kind, op, unit, verb, words};
use crate::{ORDER_HOME, PACK, VERSION, gpu, purposes};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes::{
    BILLING, DELETE_ITEMS, OUTBOUND_SEND, REVERSIBLE_WORK, SPEND_ABOVE_CAP, STANDING_GRANT_WORK,
};
use core_pack_api::decls::grant::roles::{ADMIN, DELEGATE, MEMBER};
use core_pack_api::decls::schedule::{JobDecl, Trigger, When};
use core_pack_api::decls::setting::{ChangeHook, CompareRule, KeyDecl, Loss, Value};
use core_pack_api::gate_facts;
use core_pack_api::rows::store::{KindDecl, Shape};
use core_pack_api::{
    BodyForm, Declaration, EffectDecl, FileDecl, GrantAsked, MoneyOut, PayerLine, PortDecl,
    PortOperation, Quote, Reach, RolePreset, Undo, VerbDecl, Words,
};

/// The text for models that says what the pack is for and what it never does by itself.
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

/// The most candidates one plan lists.
const CANDIDATES: i64 = 32;
/// The most output one command answers: 4 MiB.
const EXEC_OUT_BYTES: i64 = 4 << 20;
/// The longest one command runs: an hour.
const EXEC_MS: i64 = 3_600_000;

/// The acts of a person alone: no program calls one while it runs.
const DIRECT: [Name; 14] = [
    verb::LEASE_RENT_CREDIT_USD,
    verb::LEASE_RENT_CREDIT_JPY,
    verb::LEASE_RENT_SECONDS,
    verb::LEASE_RENT_CASH_USD,
    verb::CASH_REQUEST,
    verb::ACCOUNT_BIND,
    verb::BUCKET_ENROLL,
    verb::POLICY_PUT,
    verb::POLICY_REVOKE,
    verb::DRAW_RULE_PUT,
    verb::PROVIDER_DRAIN,
    verb::LEASE_RELEASE,
    verb::VOLUME_DESTROY,
    verb::UNKNOWN_LET_GO,
];

/// The work no person starts.
const OWN: [Name; 8] = [
    verb::LOOP_PLACE,
    verb::LOOP_METER,
    verb::LOOP_SWEEP,
    verb::METER_ACCOUNT,
    verb::LEASE_EXPIRE,
    ORDER_HOME,
    verb::RENT_TOLD,
    verb::EXEC_TOLD,
];

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    d.kinds = kind::ALL.into_iter().map(declared_kind).collect();
    let effect = |name: Name| EffectDecl {
        name,
        guarded: false,
    };
    d.effects = effect::ALL.into_iter().map(effect).collect();
    d.verbs = [reads(), orders(), paid(), owners(), jobs(), told()].concat();
    d.direct_only = DIRECT.to_vec();
    d.keys = declared_keys();
    d.jobs = declared_jobs();
    d.ports_offered = vec![rent_port()];
    // Two operations of its own port are filled here: what a provider tells of a create and of a command.
    d.ports_filled = vec![RENT];
    // No paid act, and no change of an account, a bucket or a rule, is ever this pack's own.
    d.grant_asked = GrantAsked {
        powers: OWN.into_iter().chain(gpu::ALL).collect(),
    };
    d.words = Words {
        purposes: purposes::ALL
            .iter()
            .map(|p| Name::parse(p.as_str()).expect("a purpose of the pack is a name"))
            .collect(),
        receipt_words: Vec::new(),
        error_words: words::ALL.to_vec(),
        role_presets: role_presets(),
    };
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT)];
    d
}

/// Each kind has its own table. A lease that is erased takes its state and its commands' output with it; what it cost
/// and what stands at the provider are other rows, which stay.
fn declared_kind(name: Name) -> KindDecl {
    let erased_with = if name == kind::LEASE {
        vec![kind::LEASE_STATE, kind::EXEC]
    } else {
        Vec::new()
    };
    KindDecl {
        erased_with,
        ..KindDecl::new(name.clone(), name, Shape::Table)
    }
}

/// How a provider's pack is asked. Every operation answers while the caller's body runs, and the caller names the
/// filler.
fn rent_port() -> PortDecl {
    let op = |name, request, answer| PortOperation::new(name, Reach::Inside, request, answer);
    PortDecl::new(RENT, form::UP, form::RENT_STATE)
        .with(op(op::QUOTE, form::QUOTE_ASK, form::QUOTE_REPLY))
        .with(op(op::UP, form::UP, form::RENT_STATE))
        .with(op(op::DOWN, form::DOWN, form::RENT_STATE))
        .with(op(op::LOOK_UP, form::LOOK_UP, form::LOOKUP_REPLY))
        .with(op(op::METER, form::METER_ASK, form::METER_PAGE))
        .with(op(op::EXEC, form::EXEC_ASK, form::EXEC_SEEN))
        .with(op(op::EXEC_READ, form::EXEC_READ, form::EXEC_SEEN))
        .with(op(op::WARM_CLAIM, form::WARM_CLAIM, form::RENT_STATE))
        .with(op(op::SNAPSHOT, form::SNAPSHOT_ASK, form::RENT_STATE))
        // Filled by this pack itself: a provider hands on what became of a create and of a command.
        .with(op(op::UP_TOLD, form::UP_TOLD, form::ACK))
        .with(op(op::EXEC_TOLD, form::EXEC_TOLD, form::ACK))
}

/// The verb, allowed to call these operations of the port.
fn renting(verb: VerbDecl, operations: &[Name]) -> VerbDecl {
    let call = |verb: VerbDecl, operation: &Name| verb.calling(RENT, operation.clone());
    operations.iter().fold(verb, call)
}

/// The verb, allowed to ask the Gate how the money of one effect stands.
fn money_seen(verb: VerbDecl) -> VerbDecl {
    verb.calling(gate_facts::PORT, gate_facts::EFFECT_MONEY)
}

fn by(verb: Name) -> Undo {
    Undo::ByVerb { verb }
}

fn reads() -> Vec<VerbDecl> {
    let plan = VerbDecl::read(verb::PLAN, form::COMPUTE_ASK, form::PLAN);
    let explain = VerbDecl::read(verb::CASH_EXPLAIN, form::CASH_EXPLAIN, form::ASK_EXPLAINED);
    let exec = VerbDecl::read(verb::EXEC_READ, form::EXEC_READ_ARGS, form::EXEC_SEEN);
    vec![
        renting(plan, &[op::QUOTE]),
        VerbDecl::read(verb::ORDER_STATUS, form::ORDER_ASK, form::ORDER_STATUS),
        VerbDecl::read(verb::CREDITS_STATUS, form::CREDITS_ASK, form::CREDITS_SEEN),
        VerbDecl::read(verb::LEASES_LIST, form::LEASES_ASK, form::LEASES_SEEN),
        VerbDecl::read(verb::LEASE_READ, form::LEASE_ASK, form::LEASE_SEEN),
        renting(exec, &[op::EXEC_READ]),
        VerbDecl::read(verb::VOLUMES_AUDIT, form::VOLUMES_ASK, form::VOLUMES_SEEN),
        VerbDecl::read(verb::PROVIDERS_LIST, form::NOTHING, form::PROVIDERS_SEEN),
        // Whether the offer still stands exactly as it was asked about is the provider's to say.
        renting(explain, &[op::QUOTE]),
        VerbDecl::read(verb::SETUP_DRAFT, form::SETUP_ASK, form::SETUP_DRAFT),
    ]
}

/// A write of the pack's own rows, which asks nobody.
fn plain(name: Name, input: Name, undo: Undo) -> VerbDecl {
    VerbDecl::write(
        name,
        input,
        form::WRITTEN,
        REVERSIBLE_WORK,
        undo,
        &[effect::ROWS],
    )
}

fn orders() -> Vec<VerbDecl> {
    // A command runs in a box of somebody else and may reach out of it: a send, which nothing takes back.
    let exec = VerbDecl::write(
        verb::LEASE_EXEC,
        form::LEASE_EXEC,
        form::EXEC_SEEN,
        OUTBOUND_SEND,
        Undo::OneWay,
        &[effect::ROWS],
    );
    vec![
        plain(
            verb::ORDER_SUBMIT,
            form::ORDER_SUBMIT,
            by(verb::ORDER_CANCEL),
        ),
        // A cancelled order is not opened again: a new one is placed.
        plain(verb::ORDER_CANCEL, form::ORDER_CANCEL, Undo::Unstated),
        plain(
            verb::LEASE_DONE,
            form::LEASE_DONE,
            by(verb::LEASE_UNDO_DONE),
        ),
        plain(verb::LEASE_UNDO_DONE, form::LEASE_DONE, Undo::Unstated),
        renting(exec, &[op::EXEC]),
    ]
}

/// The acts that pay. Each takes its amount in ONE unit, from the frame, on the line the frame names; the hold stands
/// on that line before the body runs, and the body reads it back from the Gate before it asks the provider.
fn paid() -> Vec<VerbDecl> {
    let paid = |verb: VerbDecl, unit: Name| {
        let mut verb = money_seen(renting(verb, &[op::UP]));
        verb.losses = vec![Loss::MoneyLeaving];
        verb.money = Some(MoneyOut {
            quote: Quote::Input { unit },
            payer: PayerLine::Input,
        });
        verb
    };
    let credit = |name: Name, unit: Name| {
        let verb = VerbDecl::write(
            name,
            form::RENT_CREDIT,
            form::WRITTEN,
            REVERSIBLE_WORK,
            Undo::Unstated,
            &[effect::ROWS, effect::RENT],
        );
        paid(verb, unit)
    };
    let cash = VerbDecl::write(
        verb::LEASE_RENT_CASH_USD,
        form::RENT_CASH,
        form::WRITTEN,
        SPEND_ABOVE_CAP,
        Undo::OneWay,
        &[effect::ROWS, effect::RENT, effect::CASH],
    );
    vec![
        credit(verb::LEASE_RENT_CREDIT_USD, unit::USD_MICRO),
        credit(verb::LEASE_RENT_CREDIT_JPY, unit::JPY_MICRO),
        credit(verb::LEASE_RENT_SECONDS, unit::SECOND),
        // It asks, and holds and pays nothing: the Owner's yes to it lets the Owner pay, in an act of his own.
        VerbDecl::write(
            verb::CASH_REQUEST,
            form::CASH_REQUEST,
            form::WRITTEN,
            SPEND_ABOVE_CAP,
            Undo::OneWay,
            &[effect::ROWS, effect::CASH_REQUEST],
        ),
        paid(cash, unit::USD_CENT),
    ]
}

/// The Owner's own acts.
fn owners() -> Vec<VerbDecl> {
    let policy = |name: Name, input: Name| {
        VerbDecl::write(
            name,
            input,
            form::WRITTEN,
            BILLING,
            Undo::Unstated,
            &[effect::POLICY],
        )
    };
    let deletes = |name: Name, input: Name, what: Name| {
        deleting(VerbDecl::write(
            name,
            input,
            form::WRITTEN,
            DELETE_ITEMS,
            Undo::OneWay,
            &[effect::ROWS, what],
        ))
    };
    vec![
        policy(verb::ACCOUNT_BIND, form::ACCOUNT_BIND),
        policy(verb::BUCKET_ENROLL, form::BUCKET_ENROLL),
        policy(verb::POLICY_PUT, form::POLICY_PUT),
        policy(verb::POLICY_REVOKE, form::POLICY_REVOKE),
        policy(verb::DRAW_RULE_PUT, form::DRAW_RULE_PUT),
        policy(verb::PROVIDER_DRAIN, form::PROVIDER_DRAIN),
        deletes(verb::LEASE_RELEASE, form::LEASE_RELEASE, effect::RELEASE),
        deletes(verb::VOLUME_DESTROY, form::VOLUME_DESTROY, effect::DESTROY),
        deletes(verb::UNKNOWN_LET_GO, form::UNKNOWN_LET_GO, effect::DESTROY),
    ]
}

/// A verb that takes a box, a volume or a snapshot down: what stood on it and nowhere else is gone.
fn deleting(verb: VerbDecl) -> VerbDecl {
    let mut verb = renting(verb, &[op::LOOK_UP, op::DOWN]);
    verb.losses = vec![Loss::DataWithNoCopy];
    verb
}

/// What the pack's own jobs run.
fn jobs() -> Vec<VerbDecl> {
    let pass = |name: Name, input: Name| {
        VerbDecl::write(
            name,
            input,
            form::PASS_SEEN,
            REVERSIBLE_WORK,
            Undo::Unstated,
            &[effect::ROWS],
        )
    };
    // The end of one lease is the class of act it is, also when nobody is there to ask: a row of the Owner's for this
    // pack alone lets it pass.
    let expire = VerbDecl::write(
        verb::LEASE_EXPIRE,
        form::ARMED,
        form::PASS_SEEN,
        DELETE_ITEMS,
        Undo::OneWay,
        &[effect::ROWS, effect::RELEASE],
    );
    vec![
        money_seen(renting(pass(verb::LOOP_PLACE, form::NOTHING), &[op::QUOTE])),
        pass(verb::LOOP_METER, form::NOTHING),
        money_seen(renting(
            pass(verb::LOOP_SWEEP, form::NOTHING),
            &[op::LOOK_UP],
        )),
        // One account a firing: what one provider fails at stops no other account.
        renting(pass(verb::METER_ACCOUNT, form::ARMED), &[op::METER]),
        // One attempt that an owned machine may take, at its own place: a call of the pack `gpu` runs there alone.
        money_seen(renting(pass(ORDER_HOME, form::ARMED), &[op::QUOTE])),
        deleting(expire),
    ]
}

/// What a provider's pack tells back.
fn told() -> Vec<VerbDecl> {
    let told = |name: Name, input: Name, operation: Name| {
        VerbDecl::write(
            name,
            input,
            form::ACK,
            STANDING_GRANT_WORK,
            Undo::Unstated,
            &[effect::ROWS],
        )
        .filling(RENT, operation)
    };
    vec![
        told(verb::RENT_TOLD, form::UP_TOLD, op::UP_TOLD),
        told(verb::EXEC_TOLD, form::EXEC_TOLD, op::EXEC_TOLD),
    ]
}

/// The loops and the guards run where the lines are issued. None of them is a loop of a provider's pack. Each may be
/// taken again: a firing writes rows, and an end it asks for leaves as a request of its own, which one id names.
fn declared_jobs() -> Vec<JobDecl> {
    let every = |name: Name, key: Name| {
        JobDecl::new(name.clone(), When::Setting(key))
            .on_the_home_machine()
            .may_be_taken_again()
            .under_power(name)
    };
    let armed = |name: Name| {
        JobDecl::new(name.clone(), When::PerArming)
            .on_the_home_machine()
            .may_be_taken_again()
            .at_its_subject()
            .under_power(name)
    };
    vec![
        every(verb::LOOP_PLACE, key::LOOP_PLACE_EVERY),
        every(verb::LOOP_METER, key::LOOP_METER_EVERY),
        every(verb::LOOP_SWEEP, key::LOOP_SWEEP_EVERY),
        armed(verb::METER_ACCOUNT),
        armed(ORDER_HOME),
        armed(verb::LEASE_EXPIRE),
    ]
}

/// The Setting keys: the switches, and a few bounds. Which accounts, buckets and rules there are is in rows, never
/// here. Everything that lets money or a provider in is off until the Owner sets it, and RISKY.
fn declared_keys() -> Vec<KeyDecl> {
    let off = |key: Name| {
        let no = Value::Bool(false);
        KeyDecl::new(key, no.clone(), no, CompareRule::FalseIsStricter).risky()
    };
    let nobody = |key: Name| {
        let none = Value::List(Vec::new());
        KeyDecl::new(key, none.clone(), none, CompareRule::SubsetIsStricter).risky()
    };
    let at_most = |key: Name, usual: i64| {
        KeyDecl::new(
            key,
            Value::Int(usual),
            Value::Int(0),
            CompareRule::SmallerIsStricter,
        )
    };
    let every = |key: Name, period_ms: u64, job: Name| {
        let value = Trigger::Every {
            period_ms,
            first: None,
        }
        .to_value();
        KeyDecl::new(key, value.clone(), value, CompareRule::NotComparable).on_change(ChangeHook {
            jobs_armed_again: vec![job],
            waits_cleared: Vec::new(),
        })
    };
    vec![
        off(key::ENABLED),
        off(key::CASH_ENABLED),
        at_most(key::CASH_CAP, 0).risky(),
        nobody(key::PROVIDERS_ALLOWED),
        nobody(key::RENT_FILLED_BY_TRUSTED),
        at_most(key::BURN_WINDOW_MS, 0).risky(),
        every(key::LOOP_PLACE_EVERY, 15_000, verb::LOOP_PLACE),
        every(key::LOOP_METER_EVERY, METER_EVERY_MS, verb::LOOP_METER),
        every(key::LOOP_SWEEP_EVERY, 60_000, verb::LOOP_SWEEP),
        at_most(key::PLAN_CANDIDATES_MAX, CANDIDATES),
        at_most(key::EXEC_OUT_MAX_BYTES, EXEC_OUT_BYTES),
        at_most(key::EXEC_TIMEOUT_MAX_MS, EXEC_MS),
    ]
}

/// Who may do what by default: plan, order, and follow and end what is one's own. No command in a box, no act that
/// pays or asks for cash, and none of the Owner's own acts is in a preset.
fn role_presets() -> Vec<RolePreset> {
    let usual = [
        verb::PLAN,
        verb::ORDER_STATUS,
        verb::CREDITS_STATUS,
        verb::LEASES_LIST,
        verb::LEASE_READ,
        verb::EXEC_READ,
        verb::VOLUMES_AUDIT,
        verb::PROVIDERS_LIST,
        verb::CASH_EXPLAIN,
        verb::ORDER_SUBMIT,
        verb::ORDER_CANCEL,
        verb::LEASE_DONE,
        verb::LEASE_UNDO_DONE,
    ];
    let preset = |role: Name, more: &[Name]| RolePreset {
        role,
        powers: [&usual, more].concat(),
    };
    vec![
        preset(MEMBER, &[]),
        preset(DELEGATE, &[]),
        preset(ADMIN, &[verb::SETUP_DRAFT]),
    ]
}
