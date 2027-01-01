use super::home;
use super::model_hub::{self, Ask, asker, hub};
use core_gate::core_body::part_b::line::{self, LineArgs, LineSeen};
use core_gate::types::CallAnswer;
use core_pack_api::ActInput;
use core_pack_api::base::register::Name;
use proofs_host::openings::plain;
use proofs_host::{LetIn, Unit, UnitClass, Vault, refused};

fn vault() -> (Vault, LetIn) {
    let mut vault = model_hub::vault();
    let bea = vault.let_in("Bea", Some(home()));
    (vault, bea)
}

fn ask(verb: Name, text: impl Into<String>) -> Ask {
    Ask {
        verb,
        filler: Name::new("server"),
        text: text.into(),
    }
}

#[test]
fn a_paid_verb_below_a_held_act_whose_own_hold_is_the_amount_of_the_ask_asks_again() {
    let (mut vault, bea) = vault();
    let unit = Unit::new(UnitClass::Credit, hub::CREDIT);
    let line = vault.open_line_with_cap(bea.person, unit, home(), 100);
    let seen: LineSeen = vault.owner(line::READ, &LineArgs { line }, crate::vault_place());
    assert_eq!((seen.held, seen.spent), (0, 0), "{seen:?}");
    let frame = ActInput {
        amount: Some(10),
        ..plain(&ask(hub::NOTE, "a petrel"))
    };
    let answer = vault.call(Some(bea.key), hub::TAG_PAID, frame, home());
    assert!(matches!(answer, CallAnswer::Held { .. }), "{answer:?}");
    // The first hold spends the entire amount on its ask.
    for verb in [hub::TAG_PAID, hub::PAID_FIRST, hub::PAID_SECOND] {
        let asks = vault.open_asks();
        let [pending] = asks.as_slice() else {
            panic!("one ask for {verb}: {asks:?}")
        };
        assert_eq!(pending.verb.as_ref(), Some(&verb));
        vault.confirm_the_one_open_ask();
    }
    assert!(vault.open_asks().is_empty());
    let cap = core_setting::value_row_key(&core_line::KEY_CAP, &core_line::cap_place(&line));
    assert!(vault.stored_rows().iter().any(|(key, _)| *key == cap));
}

#[test]
fn a_pack_input_is_scanned_before_a_held_or_waiting_row_keeps_it() {
    // The relay sends clean text onward. Only its own waiting input contains the marker.
    for verb in [hub::NOTE, hub::RELAY_CLEAN] {
        let (mut vault, bea) = vault();
        let call = |vault: &mut Vault, text| {
            vault.call_as(&bea.key, asker::ASK, &ask(verb.clone(), text), home())
        };
        let refusal = refused(call(
            &mut vault,
            format!("a note with {}", hub::key_shaped()),
        ));
        assert_eq!(
            refusal.word,
            core_secret::words::CONTENT_HOLDS_A_SECRET,
            "{verb}: {refusal:?}"
        );
        if verb == hub::RELAY_CLEAN {
            assert!(
                refusal.why.contains("the input a pack wrote"),
                "{refusal:?}"
            );
        } else {
            assert!(vault.open_asks().is_empty());
        }
        let clean = call(&mut vault, "a heron".to_string());
        assert!(
            matches!(clean, CallAnswer::Held { .. }),
            "{verb}: {clean:?}"
        );
        assert_eq!(vault.open_asks().len(), 1, "{verb}");
    }
}
