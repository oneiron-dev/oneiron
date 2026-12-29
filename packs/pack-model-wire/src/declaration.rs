//! The declarations of the wires, item by item: one for each protocol. Data only.

use crate::forms::names as form;
use crate::requests::{SERVERS, awaits_answer, has_class, requests, servers_path};
use crate::{Wire, keys, kinds, ports, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes::{
    DELETE_ITEMS, OUTBOUND_SEND, REVERSIBLE_WORK, STANDING_GRANT_WORK,
};
use core_pack_api::decls::secret::RequestClass;
use core_pack_api::decls::setting::{
    AbsentEnd, CompareRule, KeyDecl, Loss, PlaceKind, Value, ValueType,
};
use core_pack_api::rows::store::{KindDecl, Shape, Travel};
use core_pack_api::{
    BodyForm, Callers, Declaration, EffectDecl, FileDecl, PortDecl, PortOperation, Reach, Undo,
    VerbDecl, Version,
};

pub const VERSION: Version = Version::new(0, 6, 0);

/// The text for models that says what the wires are for.
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

/// Every declaration of the crate, in the order of [`Wire::ALL`].
pub fn declarations() -> Vec<Declaration> {
    Wire::ALL.into_iter().map(declaration).collect()
}

/// The declaration of one wire.
pub fn declaration(wire: Wire) -> Declaration {
    let mut d = Declaration::new(wire.pack(), VERSION);
    d.body = BodyForm::Compiled;
    let requests = requests(wire);
    let leaves = !requests.shapes.is_empty();
    let mut effects = Vec::new();
    if leaves {
        effects.push(wire.request_effect());
    }
    // The provider sees the user's request: a write that cannot be taken back. Never keep
    // the model's words past an erase. Only the socket sessions (G25) send nothing.
    let mut serve = if leaves {
        VerbDecl::write(
            wire.serve(),
            form::SLOT_REQUEST,
            form::SLOT_ANSWER,
            REVERSIBLE_WORK,
            Undo::OneWay,
            &effects,
        )
    } else {
        VerbDecl::read(wire.serve(), form::SLOT_REQUEST, form::SLOT_ANSWER)
    }
    .filling(ports::SLOT, ports::SERVE);
    serve.answer_not_kept = true;
    if leaves && has_class(wire, RequestClass::Send) {
        serve = serve.calling(wire.provider_port(), operation(wire, ports::OP_SEND));
    }
    if leaves && has_class(wire, RequestClass::Read) {
        serve = serve.calling(wire.provider_port(), operation(wire, ports::OP_READ));
    }
    // A request to a server the Owner names in `<pack>.servers` leaves by its own awaited send.
    if leaves && servers_path(wire).is_some() {
        serve = serve.calling(wire.provider_port(), operation(wire, OP_NAMED_SEND));
    }
    // The Gate can resume only one awaited outside send per act. Give each
    // intermediate send its own fill; the last send belongs to serve itself.
    if let Some(step) = intermediate(wire) {
        serve = serve.calling(wire.provider_port(), operation(wire, step));
    }
    // `describe` answers what this wire serves from its own declaration: it reads nothing outside.
    let describe = VerbDecl::read(wire.describe(), form::NOTHING, form::SLOT_DESCRIBED)
        .filling(ports::SLOT, ports::DESCRIBE);
    d.verbs = vec![describe, serve];
    d.ports_filled = vec![ports::SLOT];
    if let Some(step) = intermediate(wire) {
        d.ports_filled.push(wire.provider_port());
        let send = VerbDecl::write(
            wire.name(step),
            wire.name(form::REQUEST_FRAME),
            wire.name(form::FAR_ANSWER),
            REVERSIBLE_WORK,
            Undo::OneWay,
            &effects,
        )
        .filling(wire.provider_port(), operation(wire, step))
        .calling(wire.provider_port(), operation(wire, ports::OP_SEND));
        d.verbs.push(send);
    }
    if wire.fills_cloner() {
        d.verbs.extend(cloner_entries(wire));
        d.ports_filled.push(ports::CLONER);
        // CHOICE[WIRE-I2]: the offerer's act id waits in a plain row of this wire until the core tells the end of
        // the request it was sent with; it stays on the machine whose Gate journalled that request.
        let reason = "the end of a request is told on the machine that journalled it".to_string();
        d.kinds.push(KindDecl {
            travel: Travel::StaysOnOneMachine { reason },
            ..KindDecl::new(kinds::CLONE_SENT, kinds::CLONE_SENT, Shape::Table)
        });
        effects.push(kinds::CLONE_SENT_ROWS);
    }
    if wire == Wire::Responses {
        // CHOICE[WIRE-I1]: the chain is one plain row keyed by run and provider; it holds no content and stays on
        // the machine whose broker holds the provider's socket.
        let reason =
            "the provider's id of the earlier answer is good only where that answer was asked for"
                .to_string();
        d.kinds = vec![KindDecl {
            travel: Travel::StaysOnOneMachine { reason },
            ..KindDecl::new(
                kinds::RESPONSES_CHAIN,
                kinds::TABLE_RESPONSES_CHAIN,
                Shape::Table,
            )
        }];
        effects.push(kinds::RESPONSES_CHAIN_ROWS);
        if let Some(serve) = d.verbs.iter_mut().find(|verb| verb.name == wire.serve()) {
            serve.effects.push(kinds::RESPONSES_CHAIN_ROWS);
        }
    }
    d.effects = effects
        .into_iter()
        .map(|name| EffectDecl {
            name,
            guarded: false,
        })
        .collect();
    // The port of a wire's table, an operation for each class of its rows; only an entry that leaves calls it.
    if !requests.shapes.is_empty() {
        d.ports_offered = vec![provider_port(wire)];
    }
    d.requests = requests;
    d.keys = declared_keys(wire);
    d.words.error_words = words::ALL.iter().map(|last| wire.name(last)).collect();
    d.grant_asked.powers = d.verbs.iter().map(|verb| verb.name.clone()).collect();
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT)];
    d
}

/// `<pack>.provider.<last>`.
pub fn operation(wire: Wire, last: &str) -> Name {
    wire.name(&format!("provider.{last}"))
}

/// The last segment of the operation that sends a request to a server the Owner names in
/// `<pack>.servers`.
pub(crate) const OP_NAMED_SEND: &str = "named_send";

pub(crate) fn intermediate(wire: Wire) -> Option<&'static str> {
    match wire {
        Wire::ImageComfyui => Some("upload"),
        Wire::Rerank => Some("batch"),
        _ => None,
    }
}

/// The port a wire's requests leave through: a read sent inside the act, a send and a delete journalled with it. The
/// send of a wire that awaits its answer is journalled with the commit that keeps the act waiting, and the act runs
/// again with the far side's answer (MW-1).
fn provider_port(wire: Wire) -> PortDecl {
    let (frame, answer) = (wire.name(form::REQUEST_FRAME), wire.name(form::FAR_ANSWER));
    let op = |last: &str, reach: Reach| {
        PortOperation::new(operation(wire, last), reach, frame.clone(), answer.clone())
    };
    let mut port = PortDecl::new(wire.provider_port(), frame.clone(), answer.clone());
    if has_class(wire, RequestClass::Read) {
        port = port.with(op(ports::OP_READ, Reach::ReadOutside));
    }
    if has_class(wire, RequestClass::Send) {
        let send = op(ports::OP_SEND, Reach::EffectOutside);
        port = port.with(if awaits_answer(wire) {
            send.awaited()
        } else {
            send
        });
    }
    if let Some(step) = intermediate(wire) {
        port = port.with(op(step, Reach::Inside));
    }
    // A hosted speech attempt waits for audio or text. Making a clone must still
    // journal the request and tell its outcome under the make's act id.
    if wire.fills_cloner() {
        port = port.with(op(ports::OP_CLONE_MAKE, Reach::EffectOutside));
    }
    if has_class(wire, RequestClass::Destructive) {
        port = port.with(op(ports::OP_DELETE, Reach::EffectOutside));
    }
    // The send to a server the Owner names: awaited, not declared safe to repeat.
    if servers_path(wire).is_some() {
        port = port.with(op(OP_NAMED_SEND, Reach::EffectOutside).awaited());
    }
    port
}

/// The three entries of `agentvoice.cloner` (NAMES[agent-voices], as published since its change MW-17): the make
/// is an outbound send that spends (undo one-way), the look a read that changes nothing at the provider, the delete
/// a delete of items (undo one-way: the provider's copy is gone), the class of `agentvoice.target.drop`.
fn cloner_entries(wire: Wire) -> Vec<VerbDecl> {
    let effect = [wire.request_effect(), kinds::CLONE_SENT_ROWS];
    let make = VerbDecl::write(
        wire.name("clone_make"),
        form::CLONE_MAKE,
        form::CLONE_MADE,
        OUTBOUND_SEND,
        Undo::OneWay,
        &effect,
    )
    .calling(wire.provider_port(), operation(wire, ports::OP_CLONE_MAKE))
    .filling(ports::CLONER, ports::CLONE_MAKE);
    let look = VerbDecl::read(wire.name("clone_look"), form::CLONE_LOOK, form::CLONE_SEEN)
        .calling(wire.provider_port(), operation(wire, ports::OP_READ))
        .filling(ports::CLONER, ports::CLONE_LOOK);
    // A DELETE of a voice at the provider is data with no copy: its own entry, the only one that reaches the delete
    // operation and the table's destructive rows.
    let mut delete = VerbDecl::write(
        wire.name("clone_delete"),
        form::CLONE_DELETE,
        form::CLONE_DELETED,
        DELETE_ITEMS,
        Undo::OneWay,
        &effect,
    )
    .calling(wire.provider_port(), operation(wire, ports::OP_DELETE))
    .filling(ports::CLONER, ports::CLONE_DELETE);
    delete.losses = vec![Loss::DataWithNoCopy];
    // The make's and the delete's request leaves after the commit: the core tells its end at an entry only it calls
    // (no guarded effect, never held), which tells the offerer by `agentvoice.cloner.told` (NAMES[agent-voices]).
    let mut make = make;
    let ends = ["clone_make", "clone_delete"].map(|last| {
        let end = VerbDecl::write(
            wire.clone_end_entry(last),
            wire.name("form.outcome_told"),
            form::NOTHING,
            STANDING_GRANT_WORK,
            Undo::OneWay,
            &[kinds::CLONE_SENT_ROWS],
        );
        VerbDecl {
            callers: Callers::CoreOnly,
            ..end
        }
        .calling(ports::CLONER, ports::CLONE_TOLD)
    });
    make.on_outcome = Some(wire.clone_end_entry("clone_make"));
    delete.on_outcome = Some(wire.clone_end_entry("clone_delete"));
    let [make_end, delete_end] = ends;
    vec![make, look, delete, make_end, delete_end]
}

/// Today's values of the numbers the old code held as constants; the file each comes from is in `NOTES.md`.
pub mod defaults {
    pub const CHAT_REFUSAL_MESSAGE_MAX_BYTES: i64 = 2048;
    pub const MESSAGES_MAX_OUTPUT_TOKENS: i64 = 4096;
    pub const SYSTEM_ONE_IMAGE_EDGE_MAX: i64 = 1568;
    pub const RERANK_BATCH_DOCUMENTS: i64 = 50;
    pub const COMFYUI_POLL_EVERY_SECS: i64 = 1;
    pub const IRODORI_TEXT_MAX_BYTES: i64 = 8192;
    pub const SONIOX_KEEP_ALIVE_SECS: i64 = 5;
    pub const SONIOX_CONNECT_WAIT_MAX_SECS: i64 = 30;
}

/// The keys of one wire, each at the vault (one at a project too). Naming servers and
/// letting a Responses provider keep answers are risky changes.
fn declared_keys(wire: Wire) -> Vec<KeyDecl> {
    use defaults::*;
    let int = |name: Name, value: i64| {
        KeyDecl::new(
            name,
            Value::Int(value),
            Value::Int(value),
            CompareRule::NotComparable,
        )
        .at(&[PlaceKind::Vault])
    };
    // A cap nobody has set is no cap; one that is set binds.
    let not_set = |name: Name| {
        KeyDecl::new(
            name,
            Value::Absent,
            Value::Int(0),
            CompareRule::SmallerIsStricter,
        )
        .absent(AbsentEnd::Loosest, ValueType::Int)
        .at(&[PlaceKind::Vault])
    };
    let mut declared = match wire {
        Wire::Responses => vec![
            KeyDecl::new(
                keys::RESPONSES_SOCKET,
                Value::Bool(true),
                Value::Bool(true),
                CompareRule::NotComparable,
            )
            .at(&[PlaceKind::Vault]),
            KeyDecl::new(
                keys::RESPONSES_STORE_AT_PROVIDER,
                Value::Bool(false),
                Value::Bool(false),
                CompareRule::FalseIsStricter,
            )
            .at(&[PlaceKind::Vault])
            .risky(),
        ],
        Wire::Chat => vec![
            int(
                keys::CHAT_REFUSAL_MESSAGE_MAX_BYTES,
                CHAT_REFUSAL_MESSAGE_MAX_BYTES,
            ),
            // MW-1: where a request without a key may go, the Owner's own act names (owner decision 1 A).
            KeyDecl::new(
                keys::CHAT_OWN_SERVER,
                Value::Text(String::new()),
                Value::Text(String::new()),
                CompareRule::NotComparable,
            )
            .at(&[PlaceKind::Vault])
            .risky(),
        ],
        Wire::Messages => vec![
            int(keys::MESSAGES_MAX_OUTPUT_TOKENS, MESSAGES_MAX_OUTPUT_TOKENS)
                .at(&[PlaceKind::Vault, PlaceKind::Project]),
        ],
        Wire::SystemOne => vec![
            not_set(keys::SYSTEM_ONE_RESPONSE_MAX_BYTES),
            int(keys::SYSTEM_ONE_IMAGE_EDGE_MAX, SYSTEM_ONE_IMAGE_EDGE_MAX),
        ],
        Wire::Rerank => vec![int(keys::RERANK_BATCH_DOCUMENTS, RERANK_BATCH_DOCUMENTS)],
        Wire::ImageComfyui => vec![
            not_set(keys::COMFYUI_POLLS_MAX),
            int(keys::COMFYUI_POLL_EVERY_SECS, COMFYUI_POLL_EVERY_SECS),
            not_set(keys::COMFYUI_IMAGE_MAX_BYTES),
        ],
        Wire::SpeechIrodori => vec![
            int(keys::IRODORI_TEXT_MAX_BYTES, IRODORI_TEXT_MAX_BYTES),
            not_set(keys::IRODORI_VOICE_MAX_BYTES),
            not_set(keys::IRODORI_PENDING_MAX),
        ],
        Wire::SpeechVoxcpm2 => vec![not_set(keys::VOXCPM2_FRAME_MAX_BYTES)],
        Wire::SpeechSoniox => vec![
            int(keys::SONIOX_KEEP_ALIVE_SECS, SONIOX_KEEP_ALIVE_SECS),
            int(
                keys::SONIOX_CONNECT_WAIT_MAX_SECS,
                SONIOX_CONNECT_WAIT_MAX_SECS,
            ),
        ],
        Wire::SpeechHosted => vec![not_set(keys::CLONE_LOOK_PAGES_MAX)],
        Wire::Gemini
        | Wire::Embed
        | Wire::ImageOpenai
        | Wire::ImageGemini
        | Wire::ImageOpenrouter => Vec::new(),
    };
    declared.extend(servers_path(wire).map(|_| servers_key(wire)));
    declared
}

/// `<pack>.servers`: the Owner's own servers of a wire, a map at the vault alone, empty by default
/// and at its strictest (no such server). No value is stricter than another, and it is RISKY: only
/// the Owner, or one under a Grant of his that names it, changes it.
fn servers_key(wire: Wire) -> KeyDecl {
    let (default, strictest) = (
        Value::Map(Default::default()),
        Value::Map(Default::default()),
    );
    KeyDecl::new(
        wire.name(SERVERS),
        default,
        strictest,
        CompareRule::NotComparable,
    )
    .at(&[PlaceKind::Vault])
    .risky()
}
