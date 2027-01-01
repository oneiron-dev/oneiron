//! Pre-effect act-power selection and direct missing-power Check-in holds:
//! an uncovered call requiring a declared act power enters Check-in directly without probing the body;
//! optional/masked branches run without asking; unrelated body refusals keep their own error words;
//! and once granted, a call proceeds to ordinary Check-in waits.

use crate::laboratory::*;
use core_base::register::{Name, Refusal};
use core_decls::grant::roles;
use core_decls::setting::{SlotValue, Value};
use core_gate::core_body::part_b::machine::{NameArgs, SET_NAME};
use core_pack_api::{Answer, InnerCall, PowerRequirement};
use core_setting::SettingPlace;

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
    d.act_powers = shut([REQUIRES, LESS, READ]);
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
            v if *v == LESS => Ok(says(&"less")),
            _ => Err(closed()),
        }
    };
    pack_with_select_power(d, run, |verb, _, _, _, _| {
        Ok(if *verb == REQUIRES || *verb == READ {
            PowerRequirement::act_power()
        } else if *verb == LESS {
            PowerRequirement::optional_act_power()
        } else {
            PowerRequirement::ordinary()
        })
    })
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
    for verb in [REQUIRES, READ] {
        lab.assert_needs_power(&bob, verb, &());
    }

    // A nested non-forwarded body call without the pack holding the power refuses (never holds).
    let handed: (Name, String) = lab.read(&bob, OUTER, &());
    assert_eq!(handed.0, core_grant::words::MISSING_POWER);

    // Unrelated body errors keep their own error words; masked lesser branch runs without asking.
    for verb in [NO_ACT_POWER, OWN_WORD] {
        assert_eq!(
            refused(lab.call(&bob, verb.clone(), &())),
            closed(),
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
    lab.assert_needs_power(&bob, REQUIRES, &());
    lab.assert_needs_power(&bob, SET_NAME, &name);

    // Once granted, enters ordinary Check-in wait and runs once approved.
    let opening = lab.open_to(&bob, &REQUIRES);
    let waits = lab.call(&bob, REQUIRES, &());
    let (h, _) = held(waits.clone());
    let ask = lab.ask_of(h);
    assert_eq!(ask.missing_power(), None, "ordinary Check-in ask");
    assert_eq!(lab.settled(waits).actor, bob.holder());
    let row = core_rows::store::View::get(&lab.rows(), &item(&ITEM)).unwrap();
    assert_eq!(row.read::<Name>(), Some(REQUIRES));
    lab.take_back(opening);
    lab.assert_needs_power(&bob, REQUIRES, &());
}

#[test]
fn named_readers_setting_guards_owned_risky_read_only() {
    use core_decls::setting::{CompareRule, KeyDecl};
    const READER_PACK: Name = Name::new("books");
    const BOOK_READ: Name = Name::new("books.read");
    const BOOK_WRITE: Name = Name::new("books.write");
    const KEY_RISKY: Name = Name::new("books.readers");
    const KEY_NORMAL: Name = Name::new("books.normal_readers");
    const OTHER_PACK: Name = Name::new("other");
    const KEY_OTHER: Name = Name::new("other.readers");

    let mut books_decl = declared(READER_PACK, &[BOOK_READ]);
    books_decl.verbs.push(writes(&READER_PACK, &BOOK_WRITE));
    books_decl.act_powers = shut([BOOK_READ, BOOK_WRITE]);
    let readers = |key| {
        let empty = Value::Text(String::new());
        KeyDecl::new(key, empty.clone(), empty, CompareRule::NotComparable)
    };
    books_decl.keys = vec![readers(KEY_RISKY).risky(), readers(KEY_NORMAL)];
    let books = pack_with_select_power(
        books_decl,
        |run| Ok(says(&run.core.grant_basis().is_granted())),
        |_verb, _cx, _view, input, _pick| {
            let frame: core_pack_api::ActInput = decode(input);
            let key: Name = decode(&frame.args);
            Ok(PowerRequirement::act_power_or_named_readers(key))
        },
    );

    let mut other_decl = declared(OTHER_PACK, &[]);
    other_decl.keys = vec![readers(KEY_OTHER).risky()];
    let other = pack_of(other_decl, |_| Ok(says(&())));

    let mut lab = Lab::with_packs(vec![books, other]);
    let bob = lab.let_in("Bob", &[]);
    let bob_hex = core_base::hex::encode(&bob.person.0.to_stored());
    for key in [KEY_RISKY, KEY_NORMAL, KEY_OTHER] {
        lab.set(key, Value::Text(bob_hex.clone()));
    }

    // Without the ordinary verb power, even the owned risky key does not admit the read.
    lab.assert_needs_power(&bob, BOOK_READ, &KEY_RISKY);

    lab.give(bob.holder(), &[BOOK_READ, BOOK_WRITE]);
    assert!(lab.read::<_, bool>(&bob, BOOK_READ, &KEY_RISKY));
    for (verb, key) in [
        (BOOK_READ, KEY_NORMAL),
        (BOOK_READ, KEY_OTHER),
        (BOOK_WRITE, KEY_RISKY),
    ] {
        lab.assert_needs_power(&bob, verb, &key);
    }
}
