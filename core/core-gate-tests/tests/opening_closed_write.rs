//! What a person is told whom a write of the Owner's refuses: where the body says that its Owner's branch is closed,
//! one word (`gate.opening_required`) and the key that opens it, before the write asks anybody and wherever the write
//! was called from. Whatever else a body refuses with is its own.

mod laboratory;
use core_base::register::{Name, Refusal};
use core_gate::CallAnswer;
use core_gate::call::{deny_opening, opening_key};
use core_gate::commit::read_receipt;
use core_gate::core_body::part_b::machine::{NameArgs, SET_NAME};
use core_gate::words::OPENING_REQUIRED;
use core_pack_api::{Answer, InnerCall};
use laboratory::*;

const PROBE: Name = Name::new("probe");
const ITEM: Name = Name::new("probe.item");
/// Says that its Owner's branch is closed, also before it waits.
const DENIES: Name = Name::new("probe.denies");
/// The same, but says nothing before it waits.
const DENIES_LATE: Name = Name::new("probe.denies_late");
/// Says it before it waits, after a call that may not be made there: what it says is not listened to.
const MEDDLES: Name = Name::new("probe.meddles");
/// The same as [`DENIES_LATE`], and has no key by which the Owner opens it.
const NO_KEY: Name = Name::new("probe.no_key");
/// Refuses in its own word and says nothing of the branch.
const OWN_WORD: Name = Name::new("probe.own_word");
/// Says that the branch is closed and refuses for another reason.
const OTHER_REASON: Name = Name::new("probe.other_reason");
/// Does less instead of refusing.
const LESS: Name = Name::new("probe.less");
/// Calls [`DENIES`] and answers with what it was handed.
const OUTER: Name = Name::new("probe.outer");
/// A read that says its branch is closed.
const READ: Name = Name::new("probe.look");
const CLOSED: Name = Name::new("probe.closed");
const WRITES: [Name; 8] = [
    MEDDLES,
    DENIES,
    DENIES_LATE,
    NO_KEY,
    OWN_WORD,
    OTHER_REASON,
    LESS,
    OUTER,
];

fn closed() -> Refusal {
    Refusal::new(CLOSED, "the Owner's alone")
}

fn probing() -> Pack {
    let mut d = declared(PROBE, &[READ]);
    d.kinds = vec![table(&ITEM)];
    d.verbs
        .extend(WRITES.iter().map(|verb| writes(&PROBE, verb)));
    let keyed = WRITES
        .into_iter()
        .chain([READ])
        .filter(|verb| *verb != NO_KEY);
    d.keys = keyed.map(|verb| owner_key(&verb)).collect();
    d.words.error_words = vec![CLOSED];
    d.grant_asked.powers.insert(DENIES);
    let run = |run: Run| -> Result<Answer, Refusal> {
        if run.core.owner_access().is_open() && *run.verb != OUTER {
            return Ok(run.put(&ITEM, run.verb));
        }
        match run.verb {
            v if *v == OUTER => match run.core.call_verb(&DENIES, run.input) {
                InnerCall::Refused(refusal) => Ok(says(&(refusal.word, refusal.why))),
                _ => Ok(says(&"done")),
            },
            v if *v == OWN_WORD => Err(closed()),
            v if *v == LESS => Ok(says(&"less")),
            v if *v == OTHER_REASON => {
                let _ = deny_opening(closed());
                Err(Refusal::new(CLOSED, "another reason"))
            }
            _ => Err(deny_opening(closed())),
        }
    };
    let before = |run: Run| {
        if *run.verb == MEDDLES {
            let _ = run.core.call_verb(&DENIES, run.input);
        }
        let says = [DENIES, MEDDLES].contains(run.verb);
        match says && !run.core.owner_access().is_open() {
            true => Err(run.core.deny_opening(closed())),
            false => Ok(()),
        }
    };
    pack_with_before_wait(d, run, before)
}

fn vault() -> (Lab, Device) {
    let mut lab = Lab::with_packs(vec![probing()]);
    let mut powers = WRITES.to_vec();
    powers.push(READ);
    let bob = lab.let_in("Bob", &powers);
    (lab, bob)
}

/// Refused with the one word: its why, which names the key.
#[track_caller]
fn required(answer: CallAnswer, verb: &Name) -> String {
    let refusal = refused(answer);
    assert_eq!(refusal.word, OPENING_REQUIRED);
    assert_eq!(opening_key(&refusal, verb), Some(opening_of(verb).0));
    refusal.why
}

#[test]
fn opening_closed_write() {
    let (mut lab, bob) = vault();
    let request = lab.step(&DENIES, &());
    let request = lab.request(request.0, request.1, core_gate::open::vault_place());
    let first = lab.tell(&bob, &request);
    let CallAnswer::Refused { receipt, .. } = &first else {
        panic!("{first:?}")
    };
    let kept = read_receipt(&lab.rows(), &receipt.as_ref().unwrap().id).unwrap();
    assert_eq!(kept.word, Some(OPENING_REQUIRED));
    let why = required(first, &DENIES);
    assert_eq!(
        required(lab.tell(&bob, &request), &DENIES),
        why,
        "told again"
    );
    required(lab.call(&bob, DENIES_LATE, &()), &DENIES_LATE);
    // A body that calls the write is handed the same word and why.
    let handed: (Name, String) = lab.read(&bob, OUTER, &());
    assert_eq!(handed, (OPENING_REQUIRED, why));

    for verb in [NO_KEY, OWN_WORD, OTHER_REASON, READ] {
        assert_eq!(
            refused(lab.call(&bob, verb.clone(), &())).word,
            CLOSED,
            "{verb}"
        );
    }
    assert_eq!(lab.read::<_, String>(&bob, LESS, &()), "less");
    assert!(lab.asks(OWNER).is_empty());

    lab.open_to_all(&DENIES, true);
    done(lab.call(&bob, DENIES, &()));
    assert_eq!(lab.read::<_, String>(&bob, OUTER, &()), "done");
}

/// A person whose writes ask first is told of the closed branch at once: nobody is asked to approve what the branch
/// would refuse afterwards. An open branch waits as every write does and runs once it is approved.
#[test]
fn opening_before_the_wait() {
    let (mut lab, bob) = vault();
    lab.give(bob.holder(), &[SET_NAME]);
    lab.asks_first(bob.person, true);
    let name = NameArgs {
        machine: lab.machine(),
        name: "Workbench".into(),
    };
    required(lab.call(&bob, DENIES, &()), &DENIES);
    required(lab.call(&bob, SET_NAME, &name), &SET_NAME);
    assert!(lab.asks(OWNER).is_empty());
    for verb in [DENIES_LATE, MEDDLES] {
        held(lab.call(&bob, verb, &()));
    }

    let opening = lab.open_to(&bob, &DENIES);
    let waits = lab.call(&bob, DENIES, &());
    held(waits.clone());
    assert_eq!(lab.settled(waits).actor, bob.holder());
    let row = core_rows::store::View::get(&lab.rows(), &item(&ITEM)).unwrap();
    assert_eq!(row.read::<Name>(), Some(DENIES));
    lab.take_back(opening);
    required(lab.call(&bob, DENIES, &()), &DENIES);
}
