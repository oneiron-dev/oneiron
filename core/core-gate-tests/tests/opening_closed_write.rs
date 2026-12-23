//! Pre-effect act-power selection and direct missing-power Check-in holds:
//! an uncovered call requiring a declared act power enters Check-in directly without probing the body;
//! optional/masked branches run without asking; unrelated body refusals keep their own error words;
//! and once granted, a call proceeds to ordinary Check-in waits.

mod laboratory;
use core_base::register::{Name, Refusal};
use core_decls::grant::roles;
use core_decls::setting::{SlotValue, Value};
use core_gate::core_body::part_b::machine::{NameArgs, SET_NAME};
use core_gate::open::vault_place;
use core_pack_api::decls::setting::Loss;
use core_pack_api::{ActPowerDecl, Answer, InnerCall, PowerRequirement};
use core_setting::SettingPlace;
use laboratory::*;

const PROBE: Name = Name::new("probe");
const ITEM: Name = Name::new("probe.item");
const REQUIRES: Name = Name::new("probe.requires");
const NO_ACT_POWER: Name = Name::new("probe.no_act_power");
const OWN_WORD: Name = Name::new("probe.own_word");
const LESS: Name = Name::new("probe.less");
const OUTER: Name = Name::new("probe.outer");
const READ: Name = Name::new("probe.look");
const CLOSED: Name = Name::new("probe.closed");
const WRITES: [Name; 5] = [REQUIRES, NO_ACT_POWER, OWN_WORD, LESS, OUTER];

fn closed() -> Refusal {
    Refusal::new(CLOSED, "the body refused for its own reason")
}

fn probing() -> Pack {
    let mut d = declared(PROBE, &[READ]);
    d.kinds = vec![table(&ITEM)];
    d.verbs
        .extend(WRITES.iter().map(|verb| writes(&PROBE, verb)));
    d.act_powers = [REQUIRES, LESS, READ]
        .into_iter()
        .map(|v| ActPowerDecl::shut(v, Loss::SecretLeaving))
        .collect();
    d.words.error_words = vec![CLOSED];
    d.grant_asked.powers.insert(REQUIRES);
    let run = |run: Run| -> Result<Answer, Refusal> {
        if run.core.grant_basis().is_granted() && *run.verb != OUTER {
            return Ok(run.put(&ITEM, run.verb));
        }
        match run.verb {
            v if *v == OUTER => match run.core.call_verb(&REQUIRES, run.input) {
                InnerCall::Refused(refusal) => Ok(says(&(refusal.word, refusal.why))),
                _ => Ok(says(&"done")),
            },
            v if *v == OWN_WORD || *v == NO_ACT_POWER => Err(closed()),
            v if *v == LESS => Ok(says(&"less")),
            _ => Err(closed()),
        }
    };
    let select = |verb: &Name,
                  _: &core_pack_api::ActContext,
                  _: &dyn core_rows::store::View,
                  _: &[u8],
                  _: &dyn core_pack_api::PowerSelect| {
        if *verb == REQUIRES || *verb == READ {
            Ok(PowerRequirement::act_power())
        } else if *verb == LESS {
            Ok(PowerRequirement::optional_act_power())
        } else {
            Ok(PowerRequirement::ordinary())
        }
    };
    pack_with_select_power(d, run, select)
}

fn vault() -> (Lab, Device) {
    let mut lab = Lab::with_packs(vec![probing()]);
    let mut powers = WRITES.to_vec();
    powers.push(READ);
    let bob = lab.let_in("Bob", &powers);
    lab.give_role(bob.holder(), roles::MEMBER);
    (lab, bob)
}

#[test]
fn opening_closed_write() {
    let (mut lab, bob) = vault();
    // Uncovered write enters Check-in directly for probe.power.requires without running the body.
    let ans = lab.call(&bob, REQUIRES, &());
    lab.assert_held_for_power(ans, &REQUIRES);

    // Uncovered read requiring act power enters Check-in directly.
    let ans = lab.call(&bob, READ, &());
    lab.assert_held_for_power(ans, &READ);

    // A nested non-forwarded body call without the pack holding the power refuses (never holds).
    let handed: (Name, String) = lab.read(&bob, OUTER, &());
    assert_eq!(handed.0, core_grant::words::MISSING_POWER);

    // Unrelated body errors keep their own error words; masked lesser branch runs without asking.
    for verb in [NO_ACT_POWER, OWN_WORD] {
        assert_eq!(
            refused(lab.call(&bob, verb.clone(), &())).word,
            CLOSED,
            "{verb}"
        );
    }
    assert_eq!(lab.read::<_, String>(&bob, LESS, &()), "less");
    assert!(lab.asks(OWNER).is_empty());

    // Retired live owner_open Setting key is refused even for Owner.
    let retired = SlotValue {
        key: opening_of(&REQUIRES).0,
        place: SettingPlace::Vault,
        value: Value::Bool(true),
    };
    refused(lab.call(OWNER, Name::new("setting.set"), &retired));

    // Role switch opens REQUIRES for bob (MEMBER); pack still needs its own grant for OUTER.
    lab.open_to_all(&REQUIRES, true);
    done(lab.call(&bob, REQUIRES, &()));
}

#[test]
fn opening_before_the_wait() {
    let (mut lab, bob) = vault();
    lab.give(bob.holder(), &[SET_NAME]);
    lab.asks_first(bob.person, true);
    let name = NameArgs {
        machine: lab.machine(),
        name: "Workbench".into(),
    };
    // Without act power: enters missing-power Check-in (NOT ordinary Check-in!).
    let ans = lab.call(&bob, REQUIRES, &());
    lab.assert_held_for_power(ans, &REQUIRES);
    let ans = lab.call(&bob, SET_NAME, &name);
    lab.assert_held_for_power(ans, &SET_NAME);

    // Once granted, enters ordinary Check-in wait and runs once approved.
    let opening = lab.open_to(&bob, &REQUIRES);
    let waits = lab.call(&bob, REQUIRES, &());
    let (h, _) = held(waits.clone());
    let (hrow, _) = core_gate::call::read_held(&lab.rows(), &h).unwrap();
    let (ask, _) = core_checkin::read_ask(&lab.rows(), hrow.ask).unwrap();
    assert_eq!(ask.missing_power(), None, "ordinary Check-in ask");
    assert_eq!(lab.settled(waits).actor, bob.holder());
    let row = core_rows::store::View::get(&lab.rows(), &item(&ITEM)).unwrap();
    assert_eq!(row.read::<Name>(), Some(REQUIRES));
    lab.take_back(opening);
    let ans = lab.call(&bob, REQUIRES, &());
    lab.assert_held_for_power(ans, &REQUIRES);
}
