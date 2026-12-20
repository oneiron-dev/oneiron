//! Owner-access openings for `pack-browser-automation`: all 18 verbs, risky keys,
//! flagged-step settlement on human hand-back, authoritative listing provenance
//! (including post-revoke read-back and forged-label rejection), and boundary invariants.

#[rustfmt::skip]
#[allow(dead_code)]
#[path = "browser/harness.rs"]
mod harness;
#[rustfmt::skip]
#[allow(dead_code)]
#[path = "browser/seat_caller.rs"]
mod seat_caller;

use core_gate::core_body::part_a::{
    memory::{PUT_RECORD, PutRecordInput},
    setting,
};
use core_gate::core_body::part_b::{grant, machine::NAME_AGENT};
use core_gate::host::CallAnswer;
use core_gate::kinds::TABLE_RECEIPT;
use core_gate::{Receipt, ReceiptEnd};
use core_grant::fold::{Give, TakeBack};
use core_grant::{GrantId, GrantKind, GrantState, Holder, Reach};
use core_pack::validate;
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{owner_open_key, owner_open_setting_basis, powers, roles};
use core_pack_api::decls::setting::{CompareRule, KeyDecl, PlaceKind, SetBy, Value, ValueType};
use core_pack_api::rows::memory::{RecordBody, RecordId, Source, record_key};
use core_pack_api::rows::scope::level;
use core_pack_api::rows::store::RowKey;
use core_vault::log::log_place;
use harness::{SITE, Vault, decode, done, home, refused, started};
use pack_browser_automation::forms::{
    Act, ActArgs, FillArgs, ObserveArgs, Observed, OfferArgs, PictureArgs, PictureTrigger,
    Pictured, PressArgs, PressStep, Recorded, ReleaseArgs, SeatHolder, SeatRef, SeatSeen,
    SiteAction, SiteActionPut, StepSeen, StepStarted, Steps,
};
use pack_browser_automation::{declaration, keys, kinds, verbs, words};
use proofs_host::{LetIn, Unit, UnitClass, setting_key_power};
use serde_json::json;
use std::collections::BTreeMap;

const TEST_PURPOSE: Purpose = Purpose::new("browser.owner_key_test");

const ALL_VERBS: [(Name, &str); 18] = [
    (verbs::SEAT_READ, "browser.owner_open.seat.read"),
    (verbs::OBSERVE, "browser.owner_open.observe"),
    (verbs::PICTURE_READ, "browser.owner_open.picture.read"),
    (verbs::STEP_LIST, "browser.owner_open.step.list"),
    (verbs::RECORDED_READ, "browser.owner_open.recorded.read"),
    (verbs::CLOSE, "browser.owner_open.close"),
    (verbs::TAKEOVER_OFFER, "browser.owner_open.takeover.offer"),
    (verbs::TAKEOVER_TAKE, "browser.owner_open.takeover.take"),
    (
        verbs::TAKEOVER_RELEASE,
        "browser.owner_open.takeover.release",
    ),
    (verbs::ACT, "browser.owner_open.act"),
    (verbs::PRESS_PREPARE, "browser.owner_open.press.prepare"),
    (verbs::PRESS_SEND, "browser.owner_open.press.send"),
    (verbs::PRESS_PUBLISH, "browser.owner_open.press.publish"),
    (verbs::PRESS_ACCOUNT, "browser.owner_open.press.account"),
    (
        verbs::PRESS_DESTRUCTIVE,
        "browser.owner_open.press.destructive",
    ),
    (verbs::PRESS_PAY, "browser.owner_open.press.pay"),
    (verbs::FILL_SECRET, "browser.owner_open.fill_secret"),
    (verbs::SITE_ACTION_PUT, "browser.owner_open.site_action.put"),
];

#[derive(Clone, Copy)]
enum Caller {
    Owner,
    Actor(LetIn),
}

impl Caller {
    fn key(self) -> Option<core_secret::KeyHandle> {
        match self {
            Caller::Owner => None,
            Caller::Actor(who) => Some(who.key),
        }
    }

    fn holder(self, vault: &mut Vault) -> Holder {
        match self {
            Caller::Owner => Holder::person(vault.owner_person()),
            Caller::Actor(who) => Holder::person(who.person),
        }
    }

    fn id(self, vault: &mut Vault) -> Id {
        match self {
            Caller::Owner => vault.owner_person().0,
            Caller::Actor(who) => who.person.0,
        }
    }
}

struct Outcome {
    output: Option<Vec<u8>>,
    receipt: Receipt,
}

fn check_declaration() {
    let decl = declaration();
    validate(&decl).expect("pack-browser-automation declaration validates");
    let original_keys = [
        keys::SIGNED_IN_UNLISTED_EFFECT,
        keys::MASK_SECRET_FIELDS,
        keys::PERSON_HOLDS_KEEPS_SCREEN,
        keys::STEP_PICTURE,
        keys::ENGINE_FIRST,
        keys::NO_PROGRESS_STEPS,
        keys::SEAT_IDLE_END_S,
        keys::SEAT_AWAITS_PERSON_END_S,
        keys::DRIVER_WAITS,
        keys::GUEST_SIZES,
    ];
    assert_eq!(decl.keys.len(), original_keys.len() + ALL_VERBS.len());
    for original in &original_keys {
        assert!(decl.keys.iter().any(|k| &k.name == original), "{original}");
    }
    for (verb, expected_key) in &ALL_VERBS {
        assert!(decl.verbs.iter().any(|v| &v.name == verb), "{verb}");
        let key_name = Name::parse(expected_key).expect("valid key name");
        assert_eq!(owner_open_key(verb.as_str()), Some(key_name.clone()));
        let matching: Vec<&KeyDecl> = decl.keys.iter().filter(|k| k.name == key_name).collect();
        assert_eq!(matching.len(), 1, "key declared once: {key_name}");
        let k = matching[0];
        assert_eq!(k.value_type, ValueType::Bool);
        assert_eq!(k.default, Value::Bool(false));
        assert_eq!(k.strictest, Value::Bool(false));
        assert_eq!(k.rule, CompareRule::FalseIsStricter);
        assert_eq!(k.set_by, SetBy::Risky);
        assert_eq!(k.places, [PlaceKind::Vault]);
        let power = setting_key_power(&key_name).expect("setting key power");
        assert!(!decl.grant_asked.powers.contains(&power));
        for preset in &decl.words.role_presets {
            assert!(!preset.powers.contains(&power));
            assert!(!preset.powers.contains(&key_name));
            assert!(!preset.powers.contains(&verbs::PRESS_PAY));
        }
    }
    for excluded in [
        verbs::OPEN,
        verbs::STEP_SETTLE,
        verbs::TAKEOVER_ASK,
        verbs::WEB_RENDER,
    ] {
        let key = owner_open_key(excluded.as_str()).expect("key shape");
        assert!(
            !decl.keys.iter().any(|k| k.name == key),
            "non-listed verb must not declare owner_open key: {excluded}"
        );
    }
}

fn setup_vault() -> Vault {
    let mut vault = Vault::installed();
    proofs_host::Vault::install(&mut vault, &seat_caller::declaration());
    vault.never_ask_for_reversible_work();
    // Add an account-class control ("Sign in") so `browser.press.account` has an eligible target.
    vault.guest.lock().expect("guest").rows.push(json!({
        "ref": "e12",
        "locator": "loc-e12",
        "role": "button",
        "name": "Sign in",
        "depth": 1
    }));
    vault
}

fn owner_root_grant(vault: &mut Vault) -> Id {
    let owner = Holder::person(vault.owner_person());
    let shown: grant::Shown = vault.owner(grant::SHOW, &(), log_place());
    let (root, _) = shown
        .grants
        .iter()
        .find(|(g, state)| {
            g.holder == owner && g.role == Some(roles::OWNER) && *state == GrantState::Standing
        })
        .expect("standing owner root grant");
    root.id.0
}

fn give(vault: &mut Vault, who: LetIn, role: Option<Name>, granted: &[Name]) -> GrantId {
    let args = Give::new(
        Holder::person(who.person),
        role,
        granted.iter().cloned().collect(),
        Reach::Vault,
        GrantKind::Ordinary,
    );
    let (_, receipt) = done(
        vault.owner_answer(grant::GIVE, &args, log_place()),
        &grant::GIVE,
    );
    GrantId::of(&[&receipt.acts[0].0.to_stored()])
}

fn revoke(vault: &mut Vault, id: GrantId) {
    let answer = vault.owner_answer(grant::TAKE_BACK, &TakeBack { grant: id }, log_place());
    vault.done_or_confirmed(answer, &grant::TAKE_BACK);
}

fn set_key(vault: &mut Vault, key: Name, open: bool) {
    let answer = vault.set(None, key, Value::Bool(open));
    vault.done_or_confirmed(answer, &setting::SET);
}

fn give_indirect(vault: &mut Vault, giver: LetIn, to: LetIn, power: Name) {
    let pass = Give::new(
        Holder::person(to.person),
        None,
        [power].into(),
        Reach::Vault,
        GrantKind::Ordinary,
    );
    let answer = vault.call_signed(&giver.key, grant::GIVE, &pass, log_place());
    match answer {
        CallAnswer::Done { receipt, .. } => assert_eq!(receipt.verb, grant::GIVE),
        CallAnswer::Held { held, .. } => {
            vault.answer_the_ask_of(held);
            vault.ticks_and_refusals(8);
        }
        CallAnswer::Refused { .. } => {}
    }
}

fn all_stored_rows(vault: &mut Vault) -> Vec<(RowKey, core_pack_api::rows::store::Row)> {
    let rows = vault.stored_rows();
    vault.reopen();
    rows
}

fn stored_receipt(vault: &mut Vault, id: Id) -> Receipt {
    let key = RowKey::by_id(TABLE_RECEIPT, id);
    all_stored_rows(vault)
        .into_iter()
        .find(|(k, _)| *k == key)
        .expect("receipt row stored in TABLE_RECEIPT")
        .1
        .read_in_form()
        .expect("stored receipt decodes")
}

fn stored_receipts_for_call(vault: &mut Vault, call: core_gate::CallId) -> Vec<Receipt> {
    all_stored_rows(vault)
        .into_iter()
        .filter(|(k, _)| k.table == TABLE_RECEIPT)
        .filter_map(|(_, row)| row.read_in_form::<Receipt>().ok())
        .filter(|r| r.call == call)
        .collect()
}

/// Resolves a call answer, confirming any Check-in hold as Owner and ticking to completion,
/// then reading the final stored receipt back from `TABLE_RECEIPT`.
fn resolve(vault: &mut Vault, answer: CallAnswer) -> Outcome {
    match answer {
        CallAnswer::Done { output, receipt } => {
            let stored = stored_receipt(vault, receipt.id.0);
            Outcome {
                output: Some(output),
                receipt: stored,
            }
        }
        CallAnswer::Refused {
            refusal: _,
            receipt,
        } => {
            let receipt = stored_receipt(vault, receipt.expect("refusal receipt").id.0);
            Outcome {
                output: None,
                receipt,
            }
        }
        CallAnswer::Held { held, receipt } => {
            vault.answer_the_ask_of(held);
            let _ = vault.ticks_and_refusals(8);
            let matching: Vec<Receipt> = stored_receipts_for_call(vault, receipt.call)
                .into_iter()
                .filter(|r| {
                    r.verb == receipt.verb
                        && matches!(
                            r.end,
                            ReceiptEnd::Applied | ReceiptEnd::IntentWritten | ReceiptEnd::Refused
                        )
                })
                .collect();
            let final_receipt = matching
                .iter()
                .find(|r| matches!(r.end, ReceiptEnd::IntentWritten | ReceiptEnd::Refused))
                .or_else(|| matching.iter().max_by_key(|r| r.at))
                .cloned()
                .expect("resumed receipt stored in TABLE_RECEIPT");
            Outcome {
                output: None,
                receipt: final_receipt,
            }
        }
    }
}

fn call_resolved<T: serde::Serialize>(
    vault: &mut Vault,
    who: Option<core_secret::KeyHandle>,
    verb: Name,
    args: &T,
) -> Outcome {
    let answer = vault.call_with(who, verb, args, home());
    resolve(vault, answer)
}

fn frame_resolved(
    vault: &mut Vault,
    who: Option<core_secret::KeyHandle>,
    verb: Name,
    frame: ActInput,
) -> Outcome {
    let answer = vault.call(who, verb, frame, home());
    resolve(vault, answer)
}

fn assert_receipt_identity(
    vault: &mut Vault,
    receipt: &Receipt,
    caller: Caller,
    verb: &Name,
    expected_under: &[Id],
) {
    let holder = caller.holder(vault);
    assert_eq!(receipt.actor, holder, "receipt actor for {verb}");
    assert_eq!(receipt.for_whom, holder, "receipt for_whom for {verb}");
    assert_eq!(&receipt.verb, verb, "receipt verb");
    assert_eq!(receipt.outer, None, "direct call has no outer act");
    assert_eq!(
        receipt.under, expected_under,
        "receipt.under for {verb} (caller={holder:?})"
    );
}

fn open_seat_with_step(vault: &mut Vault, opener: LetIn) -> Id {
    let seat = vault.open_seat(Some(opener.key)).seat;
    started(
        vault.act(
            Some(opener.key),
            seat,
            Act::Click {
                target: "e1".into(),
            },
        ),
        &verbs::ACT,
    );
    vault.ticks(4);
    seat
}

fn control_press_for_help(vault: &mut Vault, owner_seat: Id) -> Option<Name> {
    let page: Observed = vault.observed(None, owner_seat);
    page.rows
        .into_iter()
        .find(|r| r.name == "Help")
        .expect("Help row")
        .press
}

fn create_flagged_seat(vault: &mut Vault, opener: LetIn) -> (Id, Id) {
    let seat = vault.open_seat(Some(opener.key)).seat;
    started(
        vault.press(None, verbs::PRESS_SEND, seat, "e5"),
        &verbs::PRESS_SEND,
    );
    vault.guest.lock().expect("guest").receipt_of_another_act = true;
    vault.service.set_for_next(proofs_host::Mode::AnswerTooLate);
    vault.ticks_and_refusals(6);
    vault.reopen();
    vault.ticks_and_refusals(4);
    vault.guest.lock().expect("guest").receipt_of_another_act = false;
    let step: StepSeen = vault
        .steps(None, seat)
        .into_iter()
        .next()
        .expect("flagged step");
    assert_eq!(
        (step.state.clone(), step.flagged.clone()),
        (words::UNKNOWN, Some(words::RECEIPT_OF_ANOTHER_ACT))
    );
    // Clear the activity-show work item ask if one opened so later open-ask helpers stay unambiguous.
    vault.confirm_every_open_ask();
    vault.reopen();
    (seat, step.step)
}

#[allow(clippy::too_many_arguments)]
fn verify_verb_open_and_closed(
    vault: &mut Vault,
    verb: &Name,
    opener: LetIn,
    ordinary: Id,
    owner_line: Id,
    actor_line: Id,
    caller: Caller,
    expected_open: bool,
    expected_under: &[Id],
) {
    let who = caller.key();
    let actor_id = caller.id(vault);
    if verb == &verbs::SEAT_READ {
        let seat = vault.open_seat(Some(opener.key)).seat;
        let out = call_resolved(vault, who, verb.clone(), &SeatRef { seat });
        if expected_open {
            assert_eq!(out.receipt.end, ReceiptEnd::Applied);
            assert_receipt_identity(vault, &out.receipt, caller, verb, expected_under);
            let seen: SeatSeen = decode(out.output.as_ref().expect("seat.read output"));
            assert_eq!((seen.seat, seen.holder), (seat, SeatHolder::Agent));
        } else {
            assert_eq!(out.receipt.end, ReceiptEnd::Refused);
            assert_eq!(out.receipt.word, Some(words::NO_SUCH_SEAT));
            assert_receipt_identity(vault, &out.receipt, caller, verb, &[ordinary]);
        }
    } else if verb == &verbs::OBSERVE {
        let seat = vault.open_seat(Some(opener.key)).seat;
        let args = ObserveArgs {
            seat,
            full: true,
            cursor: None,
        };
        let out = call_resolved(vault, who, verb.clone(), &args);
        if expected_open {
            assert_eq!(out.receipt.end, ReceiptEnd::Applied);
            assert_receipt_identity(vault, &out.receipt, caller, verb, expected_under);
            let page: Observed = decode(out.output.as_ref().expect("observe output"));
            assert!(page.rows.iter().any(|r| r.name == "Help"));
        } else {
            assert_eq!(out.receipt.end, ReceiptEnd::Refused);
            assert_eq!(out.receipt.word, Some(words::NO_SUCH_SEAT));
            assert_receipt_identity(vault, &out.receipt, caller, verb, &[ordinary]);
        }
    } else if verb == &verbs::PICTURE_READ {
        let seat = vault.open_seat(Some(opener.key)).seat;
        let args = PictureArgs {
            seat,
            trigger: PictureTrigger::OutlineThin,
        };
        let out = call_resolved(vault, who, verb.clone(), &args);
        if expected_open {
            assert_eq!(out.receipt.end, ReceiptEnd::Applied);
            assert_receipt_identity(vault, &out.receipt, caller, verb, expected_under);
            let pic: Pictured = decode(out.output.as_ref().expect("picture.read output"));
            assert!(!pic.bytes.is_empty());
        } else {
            assert_eq!(out.receipt.end, ReceiptEnd::Refused);
            assert_eq!(out.receipt.word, Some(words::NO_SUCH_SEAT));
            assert_receipt_identity(vault, &out.receipt, caller, verb, &[ordinary]);
        }
    } else if verb == &verbs::STEP_LIST {
        let seat = open_seat_with_step(vault, opener);
        let out = call_resolved(vault, who, verb.clone(), &SeatRef { seat });
        if expected_open {
            assert_eq!(out.receipt.end, ReceiptEnd::Applied);
            assert_receipt_identity(vault, &out.receipt, caller, verb, expected_under);
            let listed: Steps = decode(out.output.as_ref().expect("step.list output"));
            assert!(!listed.steps.is_empty());
        } else {
            assert_eq!(out.receipt.end, ReceiptEnd::Refused);
            assert_eq!(out.receipt.word, Some(words::NO_SUCH_SEAT));
            assert_receipt_identity(vault, &out.receipt, caller, verb, &[ordinary]);
        }
    } else if verb == &verbs::RECORDED_READ {
        let seat = open_seat_with_step(vault, opener);
        let out = call_resolved(vault, who, verb.clone(), &SeatRef { seat });
        if expected_open {
            assert_eq!(out.receipt.end, ReceiptEnd::Applied);
            assert_receipt_identity(vault, &out.receipt, caller, verb, expected_under);
            let rec: Recorded = decode(out.output.as_ref().expect("recorded.read output"));
            assert!(String::from_utf8_lossy(&rec.trail).contains("Help"));
        } else {
            assert_eq!(out.receipt.end, ReceiptEnd::Refused);
            assert_eq!(out.receipt.word, Some(words::NO_SUCH_SEAT));
            assert_receipt_identity(vault, &out.receipt, caller, verb, &[ordinary]);
        }
    } else if verb == &verbs::CLOSE {
        let seat = vault.open_seat(Some(opener.key)).seat;
        let out = call_resolved(vault, who, verb.clone(), &SeatRef { seat });
        let after: SeatSeen = vault.done_by(None, verbs::SEAT_READ, &SeatRef { seat }, home());
        if expected_open {
            assert_eq!(out.receipt.end, ReceiptEnd::Applied);
            assert_eq!(out.receipt.word, Some(words::ENDED));
            assert_receipt_identity(vault, &out.receipt, caller, verb, expected_under);
            assert_eq!(
                (after.holder, after.state),
                (SeatHolder::Nobody, words::ENDED)
            );
        } else {
            assert_eq!(out.receipt.end, ReceiptEnd::Refused);
            assert_eq!(out.receipt.word, Some(words::NO_SUCH_SEAT));
            assert_receipt_identity(vault, &out.receipt, caller, verb, &[ordinary]);
            assert_eq!(after.holder, SeatHolder::Agent);
        }
    } else if verb == &verbs::TAKEOVER_OFFER {
        let seat = vault.open_seat(Some(opener.key)).seat;
        let args = OfferArgs {
            seat,
            reason: "human verification required".into(),
        };
        let out = call_resolved(vault, who, verb.clone(), &args);
        let after: SeatSeen = vault.done_by(None, verbs::SEAT_READ, &SeatRef { seat }, home());
        if expected_open {
            assert_eq!(out.receipt.end, ReceiptEnd::Applied);
            assert_eq!(out.receipt.word, Some(words::NEEDS_PERSON));
            assert_receipt_identity(vault, &out.receipt, caller, verb, expected_under);
            assert_eq!(
                (after.holder, after.state),
                (SeatHolder::Awaited, words::NEEDS_PERSON)
            );
        } else {
            assert_eq!(out.receipt.end, ReceiptEnd::Refused);
            assert_eq!(out.receipt.word, Some(words::NO_SUCH_SEAT));
            assert_receipt_identity(vault, &out.receipt, caller, verb, &[ordinary]);
            assert_eq!(after.holder, SeatHolder::Agent);
        }
    } else if verb == &verbs::TAKEOVER_TAKE {
        let seat = vault.open_seat(Some(opener.key)).seat;
        let out = call_resolved(vault, who, verb.clone(), &SeatRef { seat });
        let after: SeatSeen = vault.done_by(None, verbs::SEAT_READ, &SeatRef { seat }, home());
        if expected_open {
            assert_eq!(out.receipt.end, ReceiptEnd::Applied);
            assert_eq!(out.receipt.word, Some(words::TAKEN_OVER));
            assert_receipt_identity(vault, &out.receipt, caller, verb, expected_under);
            assert_eq!(
                (after.holder, after.state),
                (SeatHolder::Person(actor_id), words::TAKEN_OVER)
            );
        } else {
            assert_eq!(out.receipt.end, ReceiptEnd::Refused);
            assert_eq!(out.receipt.word, Some(words::NO_SUCH_SEAT));
            assert_receipt_identity(vault, &out.receipt, caller, verb, &[ordinary]);
            assert_eq!(after.holder, SeatHolder::Agent);
        }
    } else if verb == &verbs::TAKEOVER_RELEASE {
        let seat = vault.open_seat(Some(opener.key)).seat;
        let _: SeatSeen = vault.done_by(
            Some(opener.key),
            verbs::TAKEOVER_OFFER,
            &OfferArgs {
                seat,
                reason: "awaiting person".into(),
            },
            home(),
        );
        let args = ReleaseArgs {
            seat,
            signed_in: None,
        };
        let out = call_resolved(vault, who, verb.clone(), &args);
        let after: SeatSeen = vault.done_by(None, verbs::SEAT_READ, &SeatRef { seat }, home());
        if expected_open {
            assert_eq!(out.receipt.end, ReceiptEnd::Applied);
            assert_eq!(out.receipt.word, Some(words::RELEASED));
            assert_receipt_identity(vault, &out.receipt, caller, verb, expected_under);
            assert_eq!(after.holder, SeatHolder::Agent);
        } else {
            assert_eq!(out.receipt.end, ReceiptEnd::Refused);
            assert_eq!(out.receipt.word, Some(words::NO_SUCH_SEAT));
            assert_receipt_identity(vault, &out.receipt, caller, verb, &[ordinary]);
            assert_eq!(after.holder, SeatHolder::Awaited);
        }
    } else if verb == &verbs::ACT {
        let seat = vault.open_seat(Some(opener.key)).seat;
        let before = vault.acts_seen();
        let args = ActArgs {
            seat,
            act: Act::Click {
                target: "e1".into(),
            },
        };
        let out = call_resolved(vault, who, verb.clone(), &args);
        if expected_open {
            assert_eq!(out.receipt.end, ReceiptEnd::IntentWritten);
            assert_receipt_identity(vault, &out.receipt, caller, verb, expected_under);
            vault.ticks(4);
            assert_eq!(vault.acts_seen(), before + 1);
            assert_eq!(vault.steps(None, seat)[0].state, words::ACTED);
        } else {
            assert_eq!(out.receipt.end, ReceiptEnd::Refused);
            assert_eq!(out.receipt.word, Some(words::NO_SUCH_SEAT));
            assert_receipt_identity(vault, &out.receipt, caller, verb, &[ordinary]);
            assert_eq!(vault.acts_seen(), before);
        }
    } else if verb == &verbs::PRESS_PREPARE {
        let seat = vault.open_seat(Some(opener.key)).seat;
        let args = PressArgs {
            seat,
            target: "e5".into(),
        };
        let out = call_resolved(vault, who, verb.clone(), &args);
        if expected_open {
            assert_eq!(out.receipt.end, ReceiptEnd::Applied);
            assert_eq!(out.receipt.word, Some(words::PREPARED));
            assert_receipt_identity(vault, &out.receipt, caller, verb, expected_under);
            let prep: StepStarted = decode(out.output.as_ref().expect("prepare output"));
            assert_eq!(prep.state, words::PREPARED);
            assert!(
                vault
                    .all_steps(None, seat)
                    .iter()
                    .any(|s| s.step == prep.step)
            );
        } else {
            assert_eq!(out.receipt.end, ReceiptEnd::Refused);
            assert_eq!(out.receipt.word, Some(words::NO_SUCH_SEAT));
            assert_receipt_identity(vault, &out.receipt, caller, verb, &[ordinary]);
            assert!(vault.all_steps(None, seat).is_empty());
        }
    } else if verbs::PRESSES.contains(verb) {
        let target = if verb == &verbs::PRESS_SEND {
            "e5"
        } else if verb == &verbs::PRESS_PUBLISH {
            "e9"
        } else if verb == &verbs::PRESS_ACCOUNT {
            "e12"
        } else if verb == &verbs::PRESS_DESTRUCTIVE {
            "e6"
        } else {
            "e8"
        };
        let seat = vault.open_seat(Some(opener.key)).seat;
        let step = started(
            vault.prepare(Some(opener.key), seat, target),
            &verbs::PRESS_PREPARE,
        )
        .step;
        let before = vault.presses_seen();
        let line = match caller {
            Caller::Owner => owner_line,
            Caller::Actor(_) => actor_line,
        };
        let frame = if verb == &verbs::PRESS_PAY {
            ActInput {
                args: postcard::to_allocvec(&PressStep { seat, step }).expect("encode"),
                amount: Some(1_999),
                payer: Some(line),
                binds: vec![record_key(RecordId(step))],
                ..ActInput::default()
            }
        } else {
            ActInput {
                args: postcard::to_allocvec(&PressStep { seat, step }).expect("encode"),
                binds: vec![record_key(RecordId(step))],
                ..ActInput::default()
            }
        };
        let out = frame_resolved(vault, who, verb.clone(), frame);
        if expected_open {
            assert_eq!(out.receipt.end, ReceiptEnd::IntentWritten);
            assert_receipt_identity(vault, &out.receipt, caller, verb, expected_under);
            vault.ticks(6);
            assert_eq!(vault.presses_seen(), before + 1);
            let steps = vault.steps(None, seat);
            assert_eq!(steps.len(), 1);
            assert_eq!(
                (steps[0].state.clone(), steps[0].verb.clone()),
                (words::PRESSED, verb.clone())
            );
        } else {
            assert_eq!(out.receipt.end, ReceiptEnd::Refused);
            assert_eq!(out.receipt.word, Some(words::NO_SUCH_SEAT));
            assert_receipt_identity(vault, &out.receipt, caller, verb, &[ordinary]);
            assert_eq!(vault.presses_seen(), before);
        }
    } else if verb == &verbs::FILL_SECRET {
        let seat = vault.open_seat(Some(opener.key)).seat;
        let login = Id::of(TEST_PURPOSE, &[b"login-handle"]);
        let args = FillArgs {
            seat,
            target: "e3".into(),
            login,
            origin: SITE.into(),
        };
        let before = (vault.acts_seen(), vault.presses_seen());
        let out = call_resolved(vault, who, verb.clone(), &args);
        assert_eq!(out.receipt.end, ReceiptEnd::Refused);
        assert_eq!((vault.acts_seen(), vault.presses_seen()), before);
        if expected_open {
            assert_eq!(
                out.receipt.word,
                Some(words::FILL_NOT_BUILT),
                "opened fill_secret passes seat admission and ends at FILL_NOT_BUILT"
            );
            let wrong_origin = FillArgs {
                origin: "https://other.example".into(),
                ..args
            };
            let bad = call_resolved(vault, who, verb.clone(), &wrong_origin);
            assert_eq!(bad.receipt.end, ReceiptEnd::Refused);
            assert_eq!(bad.receipt.word, Some(words::ORIGIN_DIFFERS));
        } else {
            assert_eq!(out.receipt.word, Some(words::NO_SUCH_SEAT));
            assert_receipt_identity(vault, &out.receipt, caller, verb, &[ordinary]);
        }
    } else if verb == &verbs::SITE_ACTION_PUT {
        let owner_seat = vault.open_seat(None).seat;
        // Raise "Help" to pay as Owner so we test whether caller can lower it back to None.
        let _: SiteActionPut = vault.done_by(
            None,
            verbs::SITE_ACTION_PUT,
            &SiteAction {
                origin: SITE.into(),
                control: "Help".into(),
                class: Some(Name::new("browser.pay")),
            },
            home(),
        );
        assert_eq!(
            control_press_for_help(vault, owner_seat),
            Some(verbs::PRESS_PAY)
        );
        let lower = SiteAction {
            origin: SITE.into(),
            control: "Help".into(),
            class: None,
        };
        let out = call_resolved(vault, who, verb.clone(), &lower);
        assert_eq!(out.receipt.end, ReceiptEnd::Applied);
        let put: SiteActionPut = decode(out.output.as_ref().expect("site_action.put output"));
        let row = all_stored_rows(vault)
            .into_iter()
            .find(|(k, _)| *k == record_key(RecordId(put.action)))
            .expect("site action row stored")
            .1;
        assert_eq!(row.stamp.who, actor_id);
        let body: RecordBody = row.read().expect("record body");
        if expected_open {
            assert_receipt_identity(vault, &out.receipt, caller, verb, expected_under);
            assert_eq!(body.fields.get("by").map(String::as_str), Some("owner"));
            assert_eq!(
                control_press_for_help(vault, owner_seat),
                None,
                "authoritative site_action.put lowers class on read-back"
            );
        } else {
            assert_receipt_identity(vault, &out.receipt, caller, verb, &[ordinary]);
            assert_eq!(body.fields.get("by"), None);
            assert_eq!(
                control_press_for_help(vault, owner_seat),
                Some(verbs::PRESS_PAY),
                "unprivileged site_action.put cannot lower class"
            );
        }
    } else {
        panic!("unexpected verb in matrix: {verb}");
    }
}

fn exercise_verb_matrix(vault: &mut Vault) {
    let owner_root = owner_root_grant(vault);
    let opener = vault.let_in("Opener", Some(home()));
    let actor = vault.let_in("Operator", None);
    let intermediary = vault.let_in("Courier", None);

    let mut actor_powers: Vec<Name> = ALL_VERBS.iter().map(|(v, _)| v.clone()).collect();
    actor_powers.extend([powers::READ, seat_caller::READ_SEAT, PUT_RECORD]);
    let ordinary = give(vault, actor, Some(roles::MEMBER), &actor_powers).0;

    let unit = Unit::new(UnitClass::Cash, Name::new("line.unit_of_payer"));
    let owner_person = vault.owner_person();
    let owner_line = vault
        .open_line_with_cap(owner_person, unit.clone(), home(), 1_000_000)
        .0;
    let actor_line = vault
        .open_line_with_cap(actor.person, unit, home(), 1_000_000)
        .0;

    for (verb, key_str) in &ALL_VERBS {
        let key = Name::parse(key_str).expect("key name");
        let power = setting_key_power(&key).expect("setting key power");

        // 1. Owner direct -> original result and identity, no named Grant slot.
        verify_verb_open_and_closed(
            vault,
            verb,
            opener,
            ordinary,
            owner_line,
            actor_line,
            Caller::Owner,
            true,
            &[owner_root],
        );

        // 2. Non-Owner with ordinary power explicitly from Owner, no K -> closed.
        verify_verb_open_and_closed(
            vault,
            verb,
            opener,
            ordinary,
            owner_line,
            actor_line,
            Caller::Actor(actor),
            false,
            &[ordinary],
        );

        // 3. Distinct non-Owner attempting to grant setting.key.<K> -> closed.
        let giver_grant = give(
            vault,
            intermediary,
            Some(roles::MEMBER),
            &[powers::GIVE, power.clone()],
        );
        give_indirect(vault, intermediary, actor, power.clone());
        verify_verb_open_and_closed(
            vault,
            verb,
            opener,
            ordinary,
            owner_line,
            actor_line,
            Caller::Actor(actor),
            false,
            &[ordinary],
        );
        revoke(vault, giver_grant);

        // 4. Direct Owner Grant naming setting.key.<K> -> succeeds with [ordinary, opening].
        let opening = give(vault, actor, None, std::slice::from_ref(&power));
        verify_verb_open_and_closed(
            vault,
            verb,
            opener,
            ordinary,
            owner_line,
            actor_line,
            Caller::Actor(actor),
            true,
            &[ordinary, opening.0],
        );

        // 5. Owner takes back the Grant once -> fresh call closes while ordinary power stands.
        revoke(vault, opening);
        if verb == &verbs::SITE_ACTION_PUT {
            // Prior granted listing MUST STILL count on read-back AFTER Grant revocation!
            let owner_seat = vault.open_seat(None).seat;
            vault.reopen();
            assert_eq!(
                control_press_for_help(vault, owner_seat),
                None,
                "granted site_action listing stays authoritative on read-back after revoke"
            );
        }
        verify_verb_open_and_closed(
            vault,
            verb,
            opener,
            ordinary,
            owner_line,
            actor_line,
            Caller::Actor(actor),
            false,
            &[ordinary],
        );

        // 6. Setting K = true (Change One) -> opens with Setting basis.
        set_key(vault, key.clone(), true);
        verify_verb_open_and_closed(
            vault,
            verb,
            opener,
            ordinary,
            owner_line,
            actor_line,
            Caller::Actor(actor),
            true,
            &[ordinary, owner_open_setting_basis(&key)],
        );

        // 7. Setting K = false -> closes again.
        set_key(vault, key.clone(), false);
        if verb == &verbs::SITE_ACTION_PUT {
            let owner_seat = vault.open_seat(None).seat;
            assert_eq!(
                control_press_for_help(vault, owner_seat),
                None,
                "setting-opened site_action listing stays authoritative after K returns to false"
            );
        }
        verify_verb_open_and_closed(
            vault,
            verb,
            opener,
            ordinary,
            owner_line,
            actor_line,
            Caller::Actor(actor),
            false,
            &[ordinary],
        );
    }
}

fn exercise_flagged_step_settlement() {
    let mut vault = setup_vault();
    let owner_root = owner_root_grant(&mut vault);
    let opener = vault.let_in("Holder", None);
    let outsider = vault.let_in("Outsider", None);
    let base_powers = [
        verbs::OPEN,
        verbs::SEAT_READ,
        verbs::TAKEOVER_TAKE,
        verbs::TAKEOVER_RELEASE,
        verbs::STEP_LIST,
        verbs::PRESS_PREPARE,
        verbs::PRESS_SEND,
        powers::READ,
    ];
    let opener_ordinary = give(&mut vault, opener, Some(roles::MEMBER), &base_powers).0;
    let outsider_ordinary = give(&mut vault, outsider, Some(roles::MEMBER), &base_powers).0;
    let release_key = owner_open_key(verbs::TAKEOVER_RELEASE.as_str()).expect("release key");
    let release_power = setting_key_power(&release_key).expect("release power");
    let take_key = owner_open_key(verbs::TAKEOVER_TAKE.as_str()).expect("take key");
    let take_power = setting_key_power(&take_key).expect("take power");

    // (a) Ordinary holder release leaves flagged step UNKNOWN.
    let (seat, _) = create_flagged_seat(&mut vault, opener);
    let _: SeatSeen = vault.done_by(
        Some(opener.key),
        verbs::TAKEOVER_TAKE,
        &SeatRef { seat },
        home(),
    );
    let out = call_resolved(
        &mut vault,
        Some(opener.key),
        verbs::TAKEOVER_RELEASE,
        &ReleaseArgs {
            seat,
            signed_in: None,
        },
    );
    assert_eq!(out.receipt.end, ReceiptEnd::Applied);
    assert_receipt_identity(
        &mut vault,
        &out.receipt,
        Caller::Actor(opener),
        &verbs::TAKEOVER_RELEASE,
        &[opener_ordinary],
    );
    assert_eq!(vault.steps(None, seat)[0].state, words::UNKNOWN);

    // (b) Outsider with release opening CANNOT release a seat held by opener (`HELD_BY_PERSON`).
    let _: SeatSeen = vault.done_by(
        Some(opener.key),
        verbs::TAKEOVER_TAKE,
        &SeatRef { seat },
        home(),
    );
    let outsider_release = give(
        &mut vault,
        outsider,
        None,
        std::slice::from_ref(&release_power),
    );
    let refused_hold = refused(vault.call_with(
        Some(outsider.key),
        verbs::TAKEOVER_RELEASE,
        &ReleaseArgs {
            seat,
            signed_in: None,
        },
        home(),
    ));
    assert_eq!(refused_hold.word, words::HELD_BY_PERSON);
    assert_eq!(vault.steps(Some(opener.key), seat)[0].state, words::UNKNOWN);

    // (c) Actual holder (`opener`) with Named Grant settles flagged unknown to `browser.unknown_seen`.
    let opener_release = give(
        &mut vault,
        opener,
        None,
        std::slice::from_ref(&release_power),
    );
    let settled = call_resolved(
        &mut vault,
        Some(opener.key),
        verbs::TAKEOVER_RELEASE,
        &ReleaseArgs {
            seat,
            signed_in: None,
        },
    );
    assert_eq!(settled.receipt.end, ReceiptEnd::Applied);
    assert_receipt_identity(
        &mut vault,
        &settled.receipt,
        Caller::Actor(opener),
        &verbs::TAKEOVER_RELEASE,
        &[opener_ordinary, opener_release.0],
    );
    let step = &vault.steps(None, seat)[0];
    assert_eq!(
        (step.state.clone(), step.flagged.clone()),
        (words::UNKNOWN_SEEN, Some(words::RECEIPT_OF_ANOTHER_ACT))
    );

    // (d) Ordinary release with NO remaining flagged steps does NOT charge the standing opening.
    let _: SeatSeen = vault.done_by(
        Some(opener.key),
        verbs::TAKEOVER_TAKE,
        &SeatRef { seat },
        home(),
    );
    let plain = call_resolved(
        &mut vault,
        Some(opener.key),
        verbs::TAKEOVER_RELEASE,
        &ReleaseArgs {
            seat,
            signed_in: None,
        },
    );
    assert_eq!(plain.receipt.end, ReceiptEnd::Applied);
    assert_receipt_identity(
        &mut vault,
        &plain.receipt,
        Caller::Actor(opener),
        &verbs::TAKEOVER_RELEASE,
        &[opener_ordinary],
    );

    // (e) After revoking opener Grant, fresh flagged step stays UNKNOWN on opener release.
    revoke(&mut vault, opener_release);
    let (seat2, _) = create_flagged_seat(&mut vault, opener);
    let _: SeatSeen = vault.done_by(
        Some(opener.key),
        verbs::TAKEOVER_TAKE,
        &SeatRef { seat: seat2 },
        home(),
    );
    let _: SeatSeen = vault.done_by(
        Some(opener.key),
        verbs::TAKEOVER_RELEASE,
        &ReleaseArgs {
            seat: seat2,
            signed_in: None,
        },
        home(),
    );
    assert_eq!(vault.steps(None, seat2)[0].state, words::UNKNOWN);

    // (f) Unrelated actor who took seat2 (actual holder) with `takeover.release` Named Grant settles it.
    let outsider_take = give(
        &mut vault,
        outsider,
        None,
        std::slice::from_ref(&take_power),
    );
    let _: SeatSeen = vault.done_by(
        Some(outsider.key),
        verbs::TAKEOVER_TAKE,
        &SeatRef { seat: seat2 },
        home(),
    );
    let settled2 = call_resolved(
        &mut vault,
        Some(outsider.key),
        verbs::TAKEOVER_RELEASE,
        &ReleaseArgs {
            seat: seat2,
            signed_in: None,
        },
    );
    assert_eq!(settled2.receipt.end, ReceiptEnd::Applied);
    assert_receipt_identity(
        &mut vault,
        &settled2.receipt,
        Caller::Actor(outsider),
        &verbs::TAKEOVER_RELEASE,
        &[outsider_ordinary, outsider_release.0],
    );
    assert_eq!(vault.steps(None, seat2)[0].state, words::UNKNOWN_SEEN);
    revoke(&mut vault, outsider_take);
    revoke(&mut vault, outsider_release);

    // (g) Setting K = true lets actual holder settle with Setting basis; K = false closes it.
    let (seat3, _) = create_flagged_seat(&mut vault, opener);
    set_key(&mut vault, release_key.clone(), true);
    let _: SeatSeen = vault.done_by(
        Some(opener.key),
        verbs::TAKEOVER_TAKE,
        &SeatRef { seat: seat3 },
        home(),
    );
    let settled3 = call_resolved(
        &mut vault,
        Some(opener.key),
        verbs::TAKEOVER_RELEASE,
        &ReleaseArgs {
            seat: seat3,
            signed_in: None,
        },
    );
    assert_eq!(settled3.receipt.end, ReceiptEnd::Applied);
    assert_receipt_identity(
        &mut vault,
        &settled3.receipt,
        Caller::Actor(opener),
        &verbs::TAKEOVER_RELEASE,
        &[opener_ordinary, owner_open_setting_basis(&release_key)],
    );
    assert_eq!(vault.steps(None, seat3)[0].state, words::UNKNOWN_SEEN);
    set_key(&mut vault, release_key, false);

    // (h) Owner direct still settles with owner_root only.
    let (seat4, _) = create_flagged_seat(&mut vault, opener);
    let _: SeatSeen = vault.done_by(None, verbs::TAKEOVER_TAKE, &SeatRef { seat: seat4 }, home());
    let owner_settled = call_resolved(
        &mut vault,
        None,
        verbs::TAKEOVER_RELEASE,
        &ReleaseArgs {
            seat: seat4,
            signed_in: None,
        },
    );
    assert_eq!(owner_settled.receipt.end, ReceiptEnd::Applied);
    assert_receipt_identity(
        &mut vault,
        &owner_settled.receipt,
        Caller::Owner,
        &verbs::TAKEOVER_RELEASE,
        &[owner_root],
    );
    assert_eq!(vault.steps(None, seat4)[0].state, words::UNKNOWN_SEEN);
}

fn exercise_boundaries() {
    let mut vault = setup_vault();
    let opener = vault.let_in("Opener", Some(home()));
    let actor = vault.let_in("Observer", None);
    let mut all_powers: Vec<Name> = ALL_VERBS.iter().map(|(v, _)| v.clone()).collect();
    all_powers.extend([powers::READ, seat_caller::READ_SEAT, PUT_RECORD]);
    give(&mut vault, actor, Some(roles::MEMBER), &all_powers);

    let seat = open_seat_with_step(&mut vault, opener);
    let absent_seat = Id::of(TEST_PURPOSE, &[b"absent-seat"]);

    // 1. Absent-seat observation matches closed non-Owner observation byte-for-byte for all 5 read verbs.
    for (verb, real_ans, absent_ans) in [
        (
            verbs::SEAT_READ,
            vault.call_with(Some(actor.key), verbs::SEAT_READ, &SeatRef { seat }, home()),
            vault.call_with(
                Some(actor.key),
                verbs::SEAT_READ,
                &SeatRef { seat: absent_seat },
                home(),
            ),
        ),
        (
            verbs::OBSERVE,
            vault.call_with(
                Some(actor.key),
                verbs::OBSERVE,
                &ObserveArgs {
                    seat,
                    full: true,
                    cursor: None,
                },
                home(),
            ),
            vault.call_with(
                Some(actor.key),
                verbs::OBSERVE,
                &ObserveArgs {
                    seat: absent_seat,
                    full: true,
                    cursor: None,
                },
                home(),
            ),
        ),
        (
            verbs::PICTURE_READ,
            vault.call_with(
                Some(actor.key),
                verbs::PICTURE_READ,
                &PictureArgs {
                    seat,
                    trigger: PictureTrigger::OutlineThin,
                },
                home(),
            ),
            vault.call_with(
                Some(actor.key),
                verbs::PICTURE_READ,
                &PictureArgs {
                    seat: absent_seat,
                    trigger: PictureTrigger::OutlineThin,
                },
                home(),
            ),
        ),
        (
            verbs::STEP_LIST,
            vault.call_with(Some(actor.key), verbs::STEP_LIST, &SeatRef { seat }, home()),
            vault.call_with(
                Some(actor.key),
                verbs::STEP_LIST,
                &SeatRef { seat: absent_seat },
                home(),
            ),
        ),
        (
            verbs::RECORDED_READ,
            vault.call_with(
                Some(actor.key),
                verbs::RECORDED_READ,
                &SeatRef { seat },
                home(),
            ),
            vault.call_with(
                Some(actor.key),
                verbs::RECORDED_READ,
                &SeatRef { seat: absent_seat },
                home(),
            ),
        ),
    ] {
        let r1 = refused(real_ans);
        let r2 = refused(absent_ans);
        assert_eq!(r1.word, words::NO_SUCH_SEAT, "{verb}");
        assert_eq!(
            r1, r2,
            "closed read must match absent-seat refusal for {verb}"
        );
    }

    // 2. Sibling key separation, nested call isolation, and human-held seat constraints.
    let seat_read_key = owner_open_key(verbs::SEAT_READ.as_str()).expect("seat.read key");
    let seat_read_power = setting_key_power(&seat_read_key).expect("seat.read power");
    let seat_read_grant = give(
        &mut vault,
        actor,
        None,
        std::slice::from_ref(&seat_read_power),
    );

    // Actor can read `seat` directly with `browser.owner_open.seat.read`...
    let seen: SeatSeen =
        vault.done_by(Some(actor.key), verbs::SEAT_READ, &SeatRef { seat }, home());
    assert_eq!(seen.seat, seat);

    // ...but NOT through nested `seat_caller::READ_SEAT` (while opener's own nested call still works!).
    let nested_denied = refused(vault.call_with(
        Some(actor.key),
        seat_caller::READ_SEAT,
        &SeatRef { seat },
        home(),
    ));
    assert_eq!(nested_denied.word, words::NO_SUCH_SEAT);
    let opener_nested: SeatSeen = vault.done_by(
        Some(opener.key),
        seat_caller::READ_SEAT,
        &SeatRef { seat },
        home(),
    );
    assert_eq!(opener_nested.seat, seat);

    // ...and `seat.read` opening NEVER opens presses, observe, step.list, takeover.take, or act!
    let step = started(
        vault.prepare(Some(opener.key), seat, "e5"),
        &verbs::PRESS_PREPARE,
    )
    .step;
    let press_frame = ActInput {
        args: postcard::to_allocvec(&PressStep { seat, step }).expect("encode"),
        binds: vec![record_key(RecordId(step))],
        ..ActInput::default()
    };
    let press_out = frame_resolved(
        &mut vault,
        Some(actor.key),
        verbs::PRESS_SEND,
        press_frame.clone(),
    );
    assert_eq!(press_out.receipt.end, ReceiptEnd::Refused);
    assert_eq!(press_out.receipt.word, Some(words::NO_SUCH_SEAT));
    assert_eq!(
        refused(vault.call_with(
            Some(actor.key),
            verbs::TAKEOVER_TAKE,
            &SeatRef { seat },
            home(),
        ))
        .word,
        words::NO_SUCH_SEAT
    );
    assert_eq!(
        refused(vault.observe(Some(actor.key), seat)).word,
        words::NO_SUCH_SEAT
    );

    // Human-held seat: opener takes seat; actor with `seat.read` STILL reads it, CANNOT press or take it,
    // and even WITH `press.send` / `takeover.take` openings gets `HELD_BY_PERSON`!
    let _: SeatSeen = vault.done_by(
        Some(opener.key),
        verbs::TAKEOVER_TAKE,
        &SeatRef { seat },
        home(),
    );
    let held_seen: SeatSeen =
        vault.done_by(Some(actor.key), verbs::SEAT_READ, &SeatRef { seat }, home());
    assert_eq!(held_seen.holder, SeatHolder::Person(opener.person.0));
    let take_power =
        setting_key_power(&owner_open_key(verbs::TAKEOVER_TAKE.as_str()).unwrap()).unwrap();
    let send_power =
        setting_key_power(&owner_open_key(verbs::PRESS_SEND.as_str()).unwrap()).unwrap();
    let take_grant = give(&mut vault, actor, None, &[take_power]);
    let send_grant = give(&mut vault, actor, None, &[send_power]);
    assert_eq!(
        refused(vault.call_with(
            Some(actor.key),
            verbs::TAKEOVER_TAKE,
            &SeatRef { seat },
            home(),
        ))
        .word,
        words::HELD_BY_PERSON
    );
    let held_press = frame_resolved(&mut vault, Some(actor.key), verbs::PRESS_SEND, press_frame);
    assert_eq!(held_press.receipt.end, ReceiptEnd::Refused);
    assert_eq!(held_press.receipt.word, Some(words::HELD_BY_PERSON));
    revoke(&mut vault, seat_read_grant);
    revoke(&mut vault, take_grant);
    revoke(&mut vault, send_grant);

    // 3. Forged owner label via `memory.put_record` NEVER lowers class (even with `site_action.put` Grant!).
    let owner_seat = vault.open_seat(None).seat;
    let _: SiteActionPut = vault.done_by(
        None,
        verbs::SITE_ACTION_PUT,
        &SiteAction {
            origin: SITE.into(),
            control: "Help".into(),
            class: Some(Name::new("browser.pay")),
        },
        home(),
    );
    assert_eq!(
        control_press_for_help(&mut vault, owner_seat),
        Some(verbs::PRESS_PAY)
    );
    let site_put_power =
        setting_key_power(&owner_open_key(verbs::SITE_ACTION_PUT.as_str()).unwrap()).unwrap();
    for with_opening in [false, true] {
        let opening = with_opening.then(|| {
            give(
                &mut vault,
                actor,
                None,
                std::slice::from_ref(&site_put_power),
            )
        });
        let forged = PutRecordInput {
            kind: kinds::SITE_ACTION,
            text: "help at https://shop.example".into(),
            fields: BTreeMap::from([
                ("origin".to_string(), SITE.to_string()),
                ("control".to_string(), "help".to_string()),
                ("class".to_string(), String::new()),
                ("by".to_string(), "owner".to_string()),
            ]),
            source: Source::UserStated,
            level: level::PRIVATE,
            written_from: Vec::new(),
            origin: format!("forged-site-action-{with_opening}").into_bytes(),
        };
        let frame = ActInput {
            place: Some(home()),
            args: postcard::to_allocvec(&forged).expect("encode"),
            ..ActInput::default()
        };
        let forged_out = frame_resolved(&mut vault, Some(actor.key), PUT_RECORD, frame);
        assert_eq!(forged_out.receipt.end, ReceiptEnd::Applied);
        assert_eq!(
            control_press_for_help(&mut vault, owner_seat),
            Some(verbs::PRESS_PAY),
            "forged by=owner via PUT_RECORD must never lower class (with_opening={with_opening})"
        );
        if let Some(g) = opening {
            revoke(&mut vault, g);
        }
    }
    // Unprivileged `site_action.put` CAN still tighten (raise) a control's class.
    let _: SiteActionPut = vault.done_by(
        None,
        verbs::SITE_ACTION_PUT,
        &SiteAction {
            origin: SITE.into(),
            control: "Help".into(),
            class: None,
        },
        home(),
    );
    assert_eq!(control_press_for_help(&mut vault, owner_seat), None);
    let _: SiteActionPut = vault.done_by(
        Some(actor.key),
        verbs::SITE_ACTION_PUT,
        &SiteAction {
            origin: SITE.into(),
            control: "Help".into(),
            class: Some(Name::new("browser.send")),
        },
        home(),
    );
    assert_eq!(
        control_press_for_help(&mut vault, owner_seat),
        Some(verbs::PRESS_SEND),
        "unprivileged listing can tighten class"
    );

    // 4. Agent eligibility & human-only constraint on takeover verbs.
    let agent = vault.let_in_agent("Analyst", None);
    let machine = vault.host().gate().machine();
    let named = vault.owner_answer(
        NAME_AGENT,
        &(agent.person.0, machine, None::<Id>),
        log_place(),
    );
    vault.done_or_confirmed(named, &NAME_AGENT);
    let agent_ordinary = give(
        &mut vault,
        agent,
        Some(roles::MEMBER),
        &[
            verbs::SEAT_READ,
            verbs::TAKEOVER_TAKE,
            verbs::TAKEOVER_RELEASE,
            powers::READ,
        ],
    )
    .0;
    let agent_seat_read = give(
        &mut vault,
        agent,
        None,
        std::slice::from_ref(&seat_read_power),
    );
    let agent_take_grant = give(
        &mut vault,
        agent,
        None,
        &[
            setting_key_power(&owner_open_key(verbs::TAKEOVER_TAKE.as_str()).unwrap()).unwrap(),
            setting_key_power(&owner_open_key(verbs::TAKEOVER_RELEASE.as_str()).unwrap()).unwrap(),
        ],
    );
    let agent_seat = vault.open_seat(Some(opener.key)).seat;
    let agent_read = call_resolved(
        &mut vault,
        Some(agent.key),
        verbs::SEAT_READ,
        &SeatRef { seat: agent_seat },
    );
    assert_eq!(agent_read.receipt.end, ReceiptEnd::Applied);
    assert_receipt_identity(
        &mut vault,
        &agent_read.receipt,
        Caller::Actor(agent),
        &verbs::SEAT_READ,
        &[agent_ordinary, agent_seat_read.0],
    );
    assert_eq!(
        refused(vault.call_with(
            Some(agent.key),
            verbs::TAKEOVER_TAKE,
            &SeatRef { seat: agent_seat },
            home(),
        ))
        .word,
        words::PERSON_ONLY
    );
    assert_eq!(
        refused(vault.call_with(
            Some(agent.key),
            verbs::TAKEOVER_RELEASE,
            &ReleaseArgs {
                seat: agent_seat,
                signed_in: None,
            },
            home(),
        ))
        .word,
        words::PERSON_ONLY
    );
    // While a human holds the seat, even an agent with `browser.owner_open.seat.read` gets `HELD_BY_PERSON`.
    let _: SeatSeen = vault.done_by(
        Some(opener.key),
        verbs::TAKEOVER_TAKE,
        &SeatRef { seat: agent_seat },
        home(),
    );
    assert_eq!(
        refused(vault.call_with(
            Some(agent.key),
            verbs::SEAT_READ,
            &SeatRef { seat: agent_seat },
            home(),
        ))
        .word,
        words::HELD_BY_PERSON
    );
    revoke(&mut vault, agent_seat_read);
    revoke(&mut vault, agent_take_grant);
}

#[test]
fn owner_key_browser() {
    check_declaration();
    let mut vault = setup_vault();
    exercise_verb_matrix(&mut vault);
    exercise_flagged_step_settlement();
    exercise_boundaries();
}
