//! The declaration of the GCE pack: everything the core carries it by. Data only.

mod account_source;

use super::forms::names as form;
use super::{PACK, effects, keys, kinds, ports, purposes, verbs, words};
use crate::rent_port as rent;
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes::{DELETE_ITEMS, OUTBOUND_SEND, REVERSIBLE_WORK};
use core_pack_api::decls::schedule::{JobDecl, Trigger, When};
use core_pack_api::decls::setting::{ChangeHook, CompareRule, KeyDecl, Loss, Value};
use core_pack_api::rows::store::{KindDecl, Shape};
use core_pack_api::{
    BodyForm, Callers, Declaration, EffectDecl, FileDecl, GrantAsked, PortDecl, PortOperation,
    Reach, Undo, VerbDecl, Words,
};
use std::collections::BTreeMap;

pub use crate::VERSION;

/// The text for models that says what the pack is for, and GCE's own terms as defaults with their reasons.
pub const PACK_TEXT: &[u8] = include_bytes!("../../PACK.md");

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    d.kinds = vec![
        KindDecl::new(kinds::ACCOUNT, kinds::ACCOUNT, Shape::Table).both_stand(),
        KindDecl::new(kinds::CREATE, kinds::CREATE, Shape::Table),
        KindDecl::new(kinds::DELETE_ASKED, kinds::DELETE_ASKED, Shape::Table),
        KindDecl::new(kinds::BOX_STOPPED, kinds::BOX_STOPPED, Shape::Table),
    ];
    d.effects = [
        effects::ACCOUNT_ROWS,
        effects::BOX_AT_GCE,
        effects::REQUEST_ROWS,
    ]
    .into_iter()
    .map(|name| EffectDecl {
        name,
        guarded: false,
    })
    .collect();
    d.verbs = declared_verbs();
    d.keys = declared_keys();
    d.ports_offered = vec![compute_port()];
    // NAMES[gpu-jobs]: one entry per operation of `gpu.rent`, the port by its name, the entries' powers asked for the
    // pack itself; no role preset (people place orders through gpu-jobs).
    d.ports_filled = vec![rent::PORT];
    d.grant_asked = GrantAsked {
        powers: [
            verbs::QUOTE,
            verbs::UP,
            verbs::DOWN,
            verbs::LOOK_UP,
            verbs::BOX_OUTCOME,
            verbs::BOX_SWEEP,
        ]
        .into_iter()
        .collect(),
    };
    d.jobs = vec![
        JobDecl::new(verbs::BOX_SWEEP, When::Setting(keys::SWEEP_EVERY))
            .may_be_taken_again()
            .under_power(verbs::BOX_SWEEP),
    ];
    d.words = Words {
        purposes: purposes::ALL
            .iter()
            .map(|p| Name::parse(p.as_str()).expect("a purpose of the pack is a name"))
            .collect(),
        receipt_words: vec![words::SWEEP_NOT_WHOLE],
        error_words: words::ERROR_WORDS
            .iter()
            .chain(words::STATE_WORDS.iter())
            .cloned()
            .collect(),
        role_presets: Vec::new(),
    };
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT)];
    d.requests = super::wire::requests();
    d
}

/// The port to GCE's compute interface. A get and a find are reads outside; the create and the delete are effects
/// outside that GCE can be asked about again by the box's name.
fn compute_port() -> PortDecl {
    let read = |name: Name| {
        PortOperation::new(
            name,
            Reach::ReadOutside,
            form::REQUEST_FRAME,
            form::FAR_ANSWER,
        )
    };
    let effect = |name: Name| PortOperation {
        look_up: true,
        ..PortOperation::new(
            name,
            Reach::EffectOutside,
            form::REQUEST_FRAME,
            form::FAR_ANSWER,
        )
    };
    PortDecl::new(ports::COMPUTE, form::REQUEST_FRAME, form::FAR_ANSWER)
        .with(read(ports::GET))
        .with(read(ports::FIND))
        .with(read(ports::OPERATIONS))
        .with(effect(ports::INSERT))
        .with(effect(ports::DELETE))
}

/// The verbs. The four entries of `gpu.rent` are `Callers::CoreOnly` by `.filling`.
fn declared_verbs() -> Vec<VerbDecl> {
    let quote = VerbDecl::read(verbs::QUOTE, rent::FORM_QUOTE_ASK, rent::FORM_TERMS)
        .filling(rent::PORT, rent::QUOTE);
    // Up spends money (the box bills from its create) and sends the pairing link off the vault: Down gives no money
    // back and takes no link back, so it is one-way (the lead's ruling 4).
    // NOT PASSED G103/MW-1: `Loss::MoneyLeaving` with `MoneyOut { quote: Quote::Input, payer: PayerLine::Input }`
    // is not declared yet: a filler's frame carries no amount, and the core refuses such an entry at its frame
    // (`pack.input_frame`) before its body runs. gpu-jobs' `gpu.box.rent` holds the money until then.
    let mut up = VerbDecl::write(
        verbs::UP,
        rent::FORM_UP,
        rent::FORM_STATE,
        OUTBOUND_SEND,
        Undo::OneWay,
        &[effects::BOX_AT_GCE, effects::REQUEST_ROWS],
    )
    .calling(ports::COMPUTE, ports::GET)
    .calling(ports::COMPUTE, ports::OPERATIONS)
    .calling(ports::COMPUTE, ports::INSERT)
    .filling(rent::PORT, rent::UP);
    up.losses = vec![Loss::SecretLeaving];
    up.on_outcome = Some(verbs::BOX_OUTCOME);
    // Down deletes the box and, with `autoDelete`, its boot disk: what was on that disk and not fetched is gone. It is
    // declared as what it is: a delete, one-way. gpu-jobs asks it only after the outputs are home or the kept time
    // passed (GPU-12).
    let mut down = VerbDecl::write(
        verbs::DOWN,
        rent::FORM_DOWN,
        rent::FORM_STATE,
        DELETE_ITEMS,
        Undo::OneWay,
        &[effects::BOX_AT_GCE, effects::REQUEST_ROWS],
    )
    .calling(ports::COMPUTE, ports::FIND)
    .calling(ports::COMPUTE, ports::OPERATIONS)
    .calling(ports::COMPUTE, ports::DELETE)
    .filling(rent::PORT, rent::DOWN);
    down.losses = vec![Loss::DataWithNoCopy];
    down.on_outcome = Some(verbs::BOX_OUTCOME);
    let look_up = VerbDecl::read(verbs::LOOK_UP, rent::FORM_LOOK_UP, rent::FORM_STATE)
        .calling(ports::COMPUTE, ports::FIND)
        .calling(ports::COMPUTE, ports::OPERATIONS)
        .filling(rent::PORT, rent::LOOK_UP);
    // The outcome of a create or a delete: only the core calls it; never held, no guarded effect. A create's outcome
    // is told to gpu-jobs (`gpu.rent.up_told`) and its row deleted; a delete's keeps nothing.
    let outcome = VerbDecl {
        callers: Callers::CoreOnly,
        ..VerbDecl::write(
            verbs::BOX_OUTCOME,
            form::OUTCOME_TOLD,
            form::NOTHING,
            REVERSIBLE_WORK,
            Undo::Unstated,
            &[effects::REQUEST_ROWS],
        )
    }
    .calling(rent::PORT, rent::UP_TOLD);
    // A connect again replaces the login's handle; no verb takes the first connect back.
    let connect = VerbDecl::write(
        verbs::ACCOUNT_CONNECT,
        form::CONNECT_ARGS,
        form::ACCOUNT_SEEN,
        REVERSIBLE_WORK,
        Undo::Unstated,
        &[effects::ACCOUNT_ROWS],
    );
    let list = VerbDecl::read(verbs::ACCOUNT_LIST, form::NOTHING, form::ACCOUNTS);
    // The sweep's listing for one account, read by the Owner.
    let boxes = VerbDecl::read(verbs::BOX_LIST, form::ACCOUNT_ASK, form::BOXES_SEEN)
        .calling(ports::COMPUTE, ports::FIND);
    // The sweep job (an act of the pack's own, asked of nobody): the same listing, reported to gpu-jobs.
    let sweep = VerbDecl::write(
        verbs::BOX_SWEEP,
        form::NOTHING,
        form::NOT_SWEPT,
        REVERSIBLE_WORK,
        Undo::Unstated,
        &[effects::REQUEST_ROWS],
    )
    .calling(ports::COMPUTE, ports::FIND)
    .calling(rent::PORT, rent::REPORT);
    vec![
        quote, up, down, look_up, outcome, connect, list, boxes, sweep,
    ]
}

/// The Setting keys. CHOICE[price-rows]: the price is answered from rows of `rented.gce.classes`, not read from
/// GCE's price list in this build. Its default is today's value: no offer (the old `[gpu_jobs]` section posted none
/// by default, old `crates/oneiron-server/src/config/gpu_jobs.rs`, its head).
fn declared_keys() -> Vec<KeyDecl> {
    let empty = Value::Map(BTreeMap::new());
    let unset = Value::Text(String::new());
    vec![
        KeyDecl::new(
            keys::CLASSES,
            empty.clone(),
            empty,
            CompareRule::NotComparable,
        ),
        // RISKY (the owner's ruling of 1 Dec): the host on the image pairs and is then sent the vault's rows.
        KeyDecl::new(
            keys::BOOT_IMAGE,
            unset.clone(),
            unset,
            CompareRule::NotComparable,
        )
        .risky(),
        KeyDecl::new(
            keys::SWEEP_EVERY,
            sweep_every(),
            sweep_every(),
            CompareRule::NotComparable,
        )
        .on_change(ChangeHook {
            jobs_armed_again: vec![verbs::BOX_SWEEP],
            waits_cleared: Vec::new(),
        }),
        account_source::key(),
    ]
}

fn sweep_every() -> Value {
    Trigger::Every {
        period_ms: 600_000,
        first: None,
    }
    .to_value()
}
