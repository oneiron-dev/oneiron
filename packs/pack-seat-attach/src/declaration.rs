//! The declaration of the seat: data only. Two kinds (the attachment, the log of `alive` calls), seven verbs, three entries of the port `dispatch.seat`, three normal keys and five risky opening keys.

use crate::forms::names as form;
use crate::{ATTACHMENT_ROWS, PACK, keys, kinds, outside, verbs, words};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::grant::roles::{DELEGATE, MEMBER};
use core_pack_api::decls::setting::{
    AbsentEnd, CompareRule, KeyDecl, Loss, Value, ValueType,
};
use core_pack_api::rows::store::{KindDecl, Shape};
use core_pack_api::{
    ActPowerDecl, BodyForm, Declaration, EffectDecl, FileDecl, GrantAsked, RolePreset, Undo,
    VerbDecl, VerbMark, Version, Words, act_power_name,
};

pub const VERSION: Version = Version::new(0, 7, 0);

pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

/// The old bridge kept 256 pending wakes per connection (`CHOICE[DISP-8]`: a page size now, never a drop).
pub const WAKES_PAGE: i64 = 256;
/// Five minutes without a recorded `alive`, an ack or a result, and a carried try ends as "seat gone". No old wait stands behind it: the old delivery kept a connection's wakes until it closed, and its only
/// waits are a helper's 5 s and a poll's 8 s (`wake_adapters/delivery.rs`, `mcp_bridge/wake.rs`). A NORMAL key.
// CHOICE[SEATATTACH-lease]
pub const LEASE_MS: i64 = 300_000;

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    // The attachment stays on the machine that carries the connection and goes with the erase of the agent: its key
    // hangs on the agent's person row (`<agent id>/attachment`).
    d.kinds = vec![
        KindDecl::new(kinds::ATTACHMENT, kinds::ATTACHMENT, Shape::Table)
            .goes_with(&[kinds::PERSON])
            .stays_on_one_machine("an attachment is the connection of a harness on this machine"),
        // The Gate's row of each answered `alive` (who, for whom, when, the agent and try asked); every hand-over and
        // detach of that agent copies the newest into the attachment and deletes all of that agent's rows.
        KindDecl::new(kinds::ALIVE_LOG, kinds::ALIVE_LOG, Shape::Table)
            .stays_on_one_machine("an alive is a call of a harness on this machine"),
    ];
    // Every write reaches one effect, unguarded: the pack's own attachment rows (the Gate asks a write to name one).
    d.effects = vec![EffectDecl {
        name: ATTACHMENT_ROWS,
        guarded: false,
    }];
    let mut attach = VerbDecl::write(
        verbs::ATTACH,
        form::ATTACH_ARGS,
        form::ATTACHED,
        REVERSIBLE_WORK,
        Undo::ByVerb {
            verb: verbs::DETACH,
        },
        &[ATTACHMENT_ROWS],
    );
    // A program then acts under the agent's whole Grant: a secret leaving (design 3.9, the class of naming a machine).
    attach.losses = vec![Loss::SecretLeaving];
    d.verbs = vec![
        attach,
        VerbDecl::write(
            verbs::DETACH,
            form::AGENT_ARGS,
            form::DETACHED,
            REVERSIBLE_WORK,
            Undo::ByVerb {
                verb: verbs::ATTACH,
            },
            &[ATTACHMENT_ROWS],
        ),
        VerbDecl::read(verbs::TAKE, form::TAKE_ARGS, form::WAKES_TAKEN),
        VerbDecl::read(verbs::ALIVE, form::ALIVE_ARGS, form::ALIVE).logged_in(kinds::ALIVE_LOG),
        VerbDecl::write(
            verbs::ACK,
            form::ACK_ARGS,
            form::ACKED,
            REVERSIBLE_WORK,
            Undo::OneWay,
            &[ATTACHMENT_ROWS],
        ),
        VerbDecl::write(
            verbs::RESULT,
            form::RESULT_ARGS,
            form::RESULT_TAKEN,
            REVERSIBLE_WORK,
            Undo::OneWay,
            &[ATTACHMENT_ROWS],
        ),
        VerbDecl::write(
            verbs::CANCEL,
            form::CANCEL_ARGS,
            form::CANCELLED,
            REVERSIBLE_WORK,
            Undo::OneWay,
            &[ATTACHMENT_ROWS],
        ),
        VerbDecl::read(
            verbs::SEAT_DESCRIBE,
            form::SEAT_NOTHING,
            form::SEAT_DESCRIBED,
        )
        .filling(outside::DISPATCH_SEAT, outside::DISPATCH_SEAT_DESCRIBE),
        run_entry(),
        // A note between two tries, declared as the port's names say (a WRITE of reversible work); the harness takes
        // wakes, not notes, so nothing is written.
        VerbDecl::write(
            verbs::SEAT_NOTE,
            form::SEAT_NOTE,
            form::SEAT_NOTED,
            REVERSIBLE_WORK,
            Undo::Unstated,
            &[ATTACHMENT_ROWS],
        )
        .filling(outside::DISPATCH_SEAT, outside::DISPATCH_SEAT_NOTE),
    ];
    d.verb_marks = vec![(verbs::ATTACH, VerbMark::AsksLiveAgent)];
    d.ports_filled = vec![outside::DISPATCH_SEAT];
    // A bound dispatch seat cannot write rows. The harness reads pending child wakes
    // through dispatch.inbox as the caller, never with a Grant of this pack.
    d.runs_caller_program = vec![
        verbs::ATTACH,
        verbs::TAKE,
        verbs::ALIVE,
        verbs::ACK,
        verbs::RESULT,
        verbs::DETACH,
        verbs::CANCEL,
    ];
    d.keys = vec![
        int(keys::WAKES_PAGE, WAKES_PAGE),
        int(keys::LEASE_MS, LEASE_MS),
        // Ended tries kept with their end until their run's next try is answered with it, the carried try counted. No
        // end is ever dropped: with a number set, a new run is given back (`GaveBack`) while they fill it. Not set by
        // default: every end is kept and no new run is given back.
        // CHOICE[SEATATTACH-ended-kept]
        KeyDecl::new(
            keys::ENDED_KEPT,
            Value::Absent,
            Value::Int(1),
            CompareRule::SmallerIsStricter,
        )
        .absent(AbsentEnd::Loosest, ValueType::Int),
    ];
    let act_verbs = [
        verbs::TAKE,
        verbs::ALIVE,
        verbs::ACK,
        verbs::RESULT,
        verbs::DETACH,
        verbs::CANCEL,
    ];
    d.act_powers = act_verbs.iter().cloned().map(ActPowerDecl::open).collect();
    d.words = Words {
        purposes: Vec::new(),
        receipt_words: vec![words::ATTACHED, words::DETACHED, words::TAKEN, words::ENDED],
        error_words: vec![
            words::NOT_ATTACHED,
            words::AGENT_NOT_NAMED_HERE,
            words::ATTACHED_BY_ANOTHER,
            words::NOT_THIS_TRY,
            words::SEAT_GONE,
            words::CANCELLED,
            words::REASON_TOO_LONG,
            words::UNREADABLE,
            words::NO_SUCH_AGENT,
            words::TRY_CARRIED,
        ],
        // Detach, take, alive, ack, result and cancel: an agent's Grant and a member's, and the body binds each call to
        // the agent itself or its attacher while an Owner (detach and cancel also to any Owner). Attach: the Owner (every power); "the
        // holder of an agent, for it" names no role a preset can give (see NOTES.md).
        role_presets: [DELEGATE, MEMBER]
            .into_iter()
            .map(|role| RolePreset {
                role,
                powers: [
                    verbs::DETACH,
                    verbs::TAKE,
                    verbs::ALIVE,
                    verbs::ACK,
                    verbs::RESULT,
                    verbs::CANCEL,
                ]
                .into_iter()
                .chain(
                    act_verbs
                        .iter()
                        .map(|v| act_power_name(v.as_str()).expect("seatattach act power")),
                )
                .collect(),
            })
            .collect(),
    };
    d.grant_asked = GrantAsked {
        powers: [verbs::SEAT_DESCRIBE, verbs::SEAT_RUN, verbs::SEAT_NOTE]
            .into_iter()
            .collect(),
    };
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT)];
    d
}

/// The entry of `dispatch.seat.run`: a write of reversible work done once per try (the port's own rule). Its answer
/// carries the harness's streams, so the Gate keeps none of it.
fn run_entry() -> VerbDecl {
    let mut entry = VerbDecl::write(
        verbs::SEAT_RUN,
        form::SEAT_RUN,
        form::SEAT_ENDED,
        REVERSIBLE_WORK,
        Undo::Unstated,
        &[ATTACHMENT_ROWS],
    )
    .filling(outside::DISPATCH_SEAT, outside::DISPATCH_SEAT_RUN);
    entry.answer_not_kept = true;
    entry
}

fn int(name: core_pack_api::base::register::Name, value: i64) -> KeyDecl {
    KeyDecl::new(
        name,
        Value::Int(value),
        Value::Int(value),
        CompareRule::NotComparable,
    )
}
