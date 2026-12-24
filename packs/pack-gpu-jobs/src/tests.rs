//! The pack's own tests, run alone: the declaration and what it promises. The pure modules bring their own
//! properties with their bodies; the pack in a real vault is `tests/gpu_jobs/`.

use crate::forms::{RentTerms, RentUp};
use crate::*;
use core_pack::validate;
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes;
use core_pack_api::{CompiledBody, Declaration, NameTable, NameTables, Reach};

/// The names owned outside this pack that its declaration uses: Check-in's classes and the
/// declared external ports (`gate.facts`, `model.catalogue`, `talk.room`).
struct TheCore;

impl NameTables for TheCore {
    fn holds(&self, table: NameTable, name: &Name) -> bool {
        match table {
            NameTable::CheckinClass => classes::ALL.contains(name),
            NameTable::Port => [
                core_pack_api::gate_facts::PORT,
                ports::MODEL_CATALOGUE,
                ports::TALK_ROOM,
                ports::LANE_SHARE_USED,
            ]
            .contains(name),
            _ => false,
        }
    }
}

/// The promise of the declaration: it validates, its pin is stable and the body's, its bytes read back, and every
/// name it uses is its own or the core's.
#[test]
fn the_declaration_validates_its_pin_is_stable_and_every_name_resolves() {
    let decl = declaration();
    validate(&decl).expect("the pack's declaration validates");
    assert_eq!((declaration().pin(), body().pin()), (decl.pin(), decl.pin()), "one pin, made twice and held by the body");
    assert_eq!(Declaration::decode(&decl.encode()), Ok(decl.canonical()));
    assert_eq!(decl.unresolved(&TheCore), Vec::new(), "every class, effect, power and port it names is declared");
    for word in words::ALL {
        assert!(word.is_under(&PACK), "{word} sits under the pack's name");
    }
}

/// What the Gate reads off the declaration: every operation a verb calls is one a port of the pack offers, and
/// answers inside the vault; the two loops are verbs of their own name, reversible work and not one-way, so they
/// run with no ask; an order that opens a network is a send in no role's preset; only the rent can make money
/// leave.
#[test]
fn the_ports_the_loops_the_send_and_the_money_are_declared_as_the_gate_reads_them() {
    let decl = declaration();
    let gate_facts = core_pack_api::gate_facts::port_decl();
    for verb in &decl.verbs {
        for call in &verb.ports {
            if let Some(port) = decl.ports_offered.iter().find(|port| port.name == call.port) {
                assert_eq!(
                    port.operation(&call.operation).map(|operation| operation.reach),
                    Some(Reach::Inside),
                    "{} calls {}",
                    verb.name,
                    call.operation
                );
            } else if call.port == gate_facts.name {
                assert_eq!(
                    gate_facts.operation(&call.operation).map(|operation| operation.reach),
                    Some(Reach::Inside),
                    "{} calls {}",
                    verb.name,
                    call.operation
                );
            } else {
                assert!(
                    (call.port == ports::MODEL_CATALOGUE && call.operation == ports::MODEL_CATALOGUE_FOR_LEAD)
                        || (call.port == ports::TALK_ROOM && call.operation == ports::TALK_ROOM_STANDING)
                        || (call.port == ports::LANE_SHARE_USED && call.operation == ports::LANE_SHARE_USED),
                    "{} calls unexpected external port line {} {}",
                    verb.name,
                    call.port,
                    call.operation
                );
            }
        }
    }
    let verb = |name: &Name| decl.verbs.iter().find(|verb| &verb.name == name).expect("declared");
    for job in &decl.jobs {
        assert!(verb(&job.name).is_write() && !matches!(verb(&job.name).access, core_pack_api::Access::Write { undo: core_pack_api::Undo::OneWay, .. }), "{} runs with no ask", job.name);
        assert!(decl.grant_asked.powers.contains(&job.name), "the pack asks the power of {}", job.name);
    }
    assert!(matches!(&verb(&verbs::ORDER_PLACE_OPEN).access, core_pack_api::Access::Write { class, .. } if class == &classes::OUTBOUND_SEND));
    assert!(decl.words.role_presets.iter().all(|preset| !preset.powers.contains(&verbs::ORDER_PLACE_OPEN)), "an order that opens a network is in no preset");
    let paid: Vec<Name> = decl.verbs.iter().filter(|verb| verb.can_make_money_leave()).map(|verb| verb.name.clone()).collect();
    assert_eq!(paid, vec![verbs::BOX_RENT], "money can leave through a rent alone");
    assert!(verb(&verbs::BOX_RENT).money.is_some(), "and the rent says how its amount and its payer are read");
    // The placing loop sends the same let-go as `gpu.box.let_go` under the same rule: it declares the same loss.
    assert_eq!((verb(&jobs::LOOP_PLACE).losses.clone(), verb(&verbs::BOX_LET_GO).losses.clone()), (vec![core_pack_api::decls::setting::Loss::DataWithNoCopy], vec![core_pack_api::decls::setting::Loss::DataWithNoCopy]));
}

/// The port `gpu.rent`, as its filler's page reads it: the terms a start is handed and the rate of a kept disk stand
/// at the END of their forms; absent, each writes nothing, so the bytes are those of the form before it; present,
/// each writes `1` and then its value. Both ways read back, and so do the bytes of the form before.
#[test]
fn the_terms_of_a_start_and_the_rate_of_a_kept_disk_are_left_out_of_the_bytes_when_absent_and_the_form_before_them_still_reads() {
    use core_pack_api::rows::scope::Moment;
    fn bytes<T: serde::Serialize>(value: &T) -> Vec<u8> {
        postcard::to_allocvec(value).expect("plain data")
    }
    let terms = RentTerms { class: "a-class".into(), region: "a-zone".into(), rate: 3, startup_ms: 60_000, teardown_ms: 30_000, rounding_ms: 1_000, provider_ends_box: true, quoted_at: Moment(1_000), kept_disk_rate: None };
    let terms_before = bytes(&("a-class", "a-zone", 3u64, 60_000u64, 30_000u64, 1_000u64, true, Moment(1_000)));
    assert_eq!(bytes(&terms), terms_before);
    let kept = RentTerms { kept_disk_rate: Some(2), ..terms.clone() };
    assert_eq!(bytes(&kept), [terms_before.clone(), vec![1, 2]].concat());
    assert_eq!((postcard::from_bytes(&terms_before), postcard::from_bytes(&bytes(&kept))), (Ok(terms), Ok(kept.clone())));
    let key = core_pack_api::base::fingerprint::Id::of(purposes::BOX, &[b"a box"]);
    let up = RentUp { key, account: key, class: "a-class".into(), region: "a-zone".into(), ends_at: Moment(9), link: Vec::new(), terms: None };
    let up_before = bytes(&(key, key, "a-class", "a-zone", Moment(9), Vec::<u8>::new()));
    assert_eq!(bytes(&up), up_before);
    let handed = RentUp { terms: Some(kept.clone()), ..up.clone() };
    assert_eq!(bytes(&handed), [up_before.clone(), vec![1], bytes(&kept)].concat());
    assert_eq!((postcard::from_bytes(&up_before), postcard::from_bytes(&bytes(&handed))), (Ok(up), Ok(handed)));
}

/// The three words on a create each have their own bytes: a doubt writes one byte after the form of before, the two
/// certain words write that form unchanged, and a byte there that is not "false" reads as a doubt, never as "not
/// sent". The caller's key of a cancel is left out of the bytes when absent, and the form before it still reads.
#[test]
fn a_create_not_confirmed_and_a_cancels_key_stand_at_the_end_of_their_forms_and_are_left_out_of_the_bytes_when_absent() {
    use crate::forms::{CancelArgs, UpTold};
    fn bytes<T: serde::Serialize>(value: &T) -> Vec<u8> {
        postcard::to_allocvec(value).expect("plain data")
    }
    let key = core_pack_api::base::fingerprint::Id::of(purposes::BOX, &[b"a box"]);
    let not_sent = UpTold { key, sent: false, word: "failed".into(), not_confirmed: false };
    let before = bytes(&(key, false, "failed"));
    assert_eq!(bytes(&not_sent), before);
    let doubt = UpTold { not_confirmed: true, ..not_sent.clone() };
    assert_eq!(bytes(&doubt), [before.clone(), vec![1]].concat());
    assert_eq!((postcard::from_bytes(&before), postcard::from_bytes(&bytes(&doubt))), (Ok(not_sent), Ok(doubt.clone())));
    assert_eq!(postcard::from_bytes(&[before, vec![7]].concat()), Ok(doubt), "a byte that does not read is a doubt");
    let by_id = CancelArgs { order: key, why: words::STOPPED, key: None };
    let cancel_before = bytes(&(key, words::STOPPED));
    assert_eq!(bytes(&by_id), cancel_before);
    let by_key = CancelArgs { key: Some(b"run-0001".to_vec()), ..by_id.clone() };
    assert_eq!(bytes(&by_key), [cancel_before.clone(), vec![1], bytes(&b"run-0001".to_vec())].concat());
    assert_eq!((postcard::from_bytes(&cancel_before), postcard::from_bytes(&bytes(&by_key))), (Ok(by_id), Ok(by_key)));
}

/// The label a provider puts on a box and reports back: the 32 bytes of the key in base32, 52 characters of `a` to
/// `z` and `2` to `7`, which read back as the key's bytes.
#[test]
fn the_label_of_a_key_is_its_32_bytes_in_base32_and_reads_back_as_the_key() {
    let key = core_pack_api::base::fingerprint::Id::of(purposes::BOX, &[b"a box"]);
    let label = crate::forms::key_label(key);
    assert_eq!(label.len(), 52);
    let index = |letter: u8| b"abcdefghijklmnopqrstuvwxyz234567".iter().position(|own| *own == letter).expect("a letter of the alphabet") as u8;
    let bits: Vec<u8> = label.bytes().flat_map(|letter| (0..5).rev().map(move |bit| index(letter) >> bit & 1)).collect();
    let bytes: Vec<u8> = bits.chunks_exact(8).map(|eight| eight.iter().fold(0, |byte, bit| byte << 1 | bit)).collect();
    assert_eq!(bytes, key.as_bytes().to_vec());
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[crate::declaration()],
        "0.31.0 bafbb3b9dd26588d1687d2a346309c678ca5f583ba658d3d729b5ac0d1c96662",
    );
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
