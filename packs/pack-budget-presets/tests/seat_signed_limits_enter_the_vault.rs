//! Signed limit changes go through the Gate. Steered injects only inputs the Gate cannot produce.
pub mod support;
use core_pack_api::{
    ActInput, CompiledBody, SigningAct,
    base::register::Name,
    decls::grant::{Holder, Reach},
};
use pack_budget_presets::policy::{Entry, Kind, Limit, Snapshot};
use pack_budget_presets::{
    body, declaration, limits_snapshot,
    verbs::{LIMITS_CHANGE, LIMITS_READ},
    words,
};
use proofs_host::{Build, Steered, Steps, Vault, refused};
use support::*;

fn installed() -> (Vault, Steps) {
    let steps = Steps::default();
    let budget = Steered::new(body(), steps.clone());
    let mut vault = Vault::open(Build::default().with_pack(declaration(), budget));
    vault.install(&declaration());
    vault.never_ask_for_reversible_work();
    (vault, steps)
}

fn retell(steps: &Steps, signed: SigningAct, input: Vec<u8>) {
    steps.next(LIMITS_CHANGE, move |call| {
        let mut cx = call.cx.clone();
        cx.act = signed.act;
        cx.at = signed.at;
        let replay = body().call(&LIMITS_CHANGE, &cx, call.view, &input, call.core)?;
        assert!(replay.batch.is_empty(), "replay appends no new row");
        Ok(replay)
    });
}

fn kept(vault: &mut Vault) -> Snapshot {
    vault.close();
    let snapshot = limits_snapshot(&vault.machine.closed_store().snapshot()).unwrap();
    vault.reopen();
    snapshot
}

#[test]
fn the_owners_authority_is_kept_and_read_back_the_same_after_a_reopen() {
    let (mut vault, steps) = installed();
    let authority = document("card", vec![limit(Kind::Authority, 40)]);
    let entry: Entry = vault.owner(LIMITS_CHANGE, &authority, place());
    assert_eq!(entry.change, authority);
    assert_eq!(entry.signed.who, Holder::person(vault.owner_person()));

    retell(&steps, entry.signed, proofs_host::frame(encode(&authority)));
    let replay: Entry = vault.owner(LIMITS_CHANGE, &authority, place());
    assert_eq!(entry, replay);
    vault.reopen();
    let read: Snapshot = vault.owner(LIMITS_READ, &(), place());
    assert_eq!(read.history, [entry]);
    assert_eq!(kept(&mut vault), read);
}

#[test]
fn each_policy_refusal_returns_its_declared_word_and_leaves_history_unchanged() {
    let (mut vault, steps) = installed();
    let lead = vault.let_in("lead", Some(place()));
    vault.give(Holder::person(lead.person), None, &[LIMITS_CHANGE], Reach::At(place()));
    let first: Entry = vault.owner(LIMITS_CHANGE, &document("card", vec![limit(Kind::Authority, 40)]), place());
    let priced = Limit { max_price: Some(rate(2, 2)), ..limit(Kind::Ceiling, u64::MAX) };
    let power: Entry = vault.owner(LIMITS_CHANGE, &document("power", vec![priced]), place());
    let before = kept(&mut vault);
    assert_eq!(before.history, [first.clone(), power.clone()]);

    let declared = declaration().words.error_words;
    let check = |vault: &mut Vault, actual: Name, expected: &str| {
        assert_eq!(actual.as_str(), format!("budget.limits_{expected}"));
        assert!(words::ERRORS.contains(&actual) && declared.contains(&actual));
        assert_eq!(kept(vault), before);
    };
    let empty = document("", vec![limit(Kind::Authority, 1)]);
    let again = document("card", vec![limit(Kind::Authority, 30)]);
    let mut wider = next(&first);
    wider.limits[0].cap += 1;
    let mut swapped = next(&first);
    swapped.limits[0].scope.line.unit = Name::new("eur");
    let mut higher = next(&power);
    higher.limits[0].max_price = Some(rate(u64::MAX, 1));
    higher.limits.push(limit(Kind::Authority, 1));
    for (who, args, word) in [
        (None, encode(&empty), "invalid"),
        (None, b"no change".to_vec(), "invalid"),
        (None, encode(&again), "conflict"),
        (Some(lead.key), encode(&wider), "widening"),
        (None, encode(&swapped), "wrong_unit"),
        (Some(lead.key), encode(&higher), "overflow"),
    ] {
        let answer = vault.call(who, LIMITS_CHANGE, ActInput { args, ..Default::default() }, place());
        check(&mut vault, refused(answer).word, word);
    }

    // Reusing an act with different bytes and bypassing the frame must both fail closed.
    let stale = proofs_host::frame(encode(&next(&first)));
    for (input, expected) in [(stale, "unauthenticated"), (b"no frame".to_vec(), "invalid")] {
        retell(&steps, first.signed, input);
        let answer = vault.owner_answer(LIMITS_CHANGE, &next(&first), place());
        check(&mut vault, refused(answer).word, expected);
    }
}
