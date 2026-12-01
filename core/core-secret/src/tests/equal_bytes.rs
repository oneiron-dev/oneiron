//! The second reader's HIGH on the index of known values: equal bytes kept by two values hold one
//! share per id. Over every order of two deposits of equal bytes, each kept or dropped, and an erase
//! of a kept or pending value, the bytes are masked as the least id that a settled version backs, a
//! pending deposit never in its place (the second reader's MED on the least-id rule), and they
//! leave the index when the last id goes (SE-4 over SE-6).

use super::*;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug)]
enum Step {
    Deposit,
    Keep,
    Drop,
    Erase,
}

const SCRIPTS: [&[Step]; 4] = [&[Step::Deposit, Step::Keep], &[Step::Deposit, Step::Drop], &[Step::Deposit, Step::Keep, Step::Erase], &[Step::Deposit, Step::Erase]];

/// Every order of `a` steps of the first value and `b` of the second, each value's own order kept.
fn orders(a: usize, b: usize) -> Vec<Vec<bool>> {
    if a == 0 || b == 0 {
        return vec![vec![a > 0; a + b]];
    }
    let mut all = Vec::new();
    for (first, rest) in [(true, orders(a - 1, b)), (false, orders(a, b - 1))] {
        all.extend(rest.into_iter().map(|mut o| {
            o.insert(0, first);
            o
        }));
    }
    all
}

#[test]
fn equal_bytes_of_two_values_stay_masked_as_a_value_that_holds_them_in_any_order_of_deposits_keeps_drops_and_erases() {
    let value = fake_openai_key('q');
    let values = [SecretId(id("first value")), SecretId(id("second value"))];
    let mut runs = 0;
    for a in SCRIPTS {
        for b in SCRIPTS {
            for order in orders(a.len(), b.len()) {
                let mut ks = Keystore::in_memory();
                let mut next = [0usize; 2];
                let mut pending = [None, None];
                let mut holds: BTreeMap<SecretId, u32> = BTreeMap::new();
                let mut committed: BTreeSet<SecretId> = BTreeSet::new();
                for first in order {
                    let who = usize::from(!first);
                    let step = [a, b][who][next[who]];
                    next[who] += 1;
                    let secret = values[who];
                    match step {
                        Step::Deposit => {
                            let wrap = ks.make_wrapping_key_from(&mut getrandom::SysRng).unwrap();
                            let known = ks.remember_value_from(secret, value.as_bytes(), &mut getrandom::SysRng);
                            ks.add_deposit(wrap, secret, Vec::new(), known);
                            pending[who] = Some(wrap);
                            *holds.entry(secret).or_default() += 1;
                        }
                        Step::Keep => {
                            ks.settle_deposit(&pending[who].take().unwrap(), true);
                            committed.insert(secret);
                        }
                        Step::Drop => {
                            ks.settle_deposit(&pending[who].take().unwrap(), false);
                            holds.remove(&secret);
                        }
                        Step::Erase => {
                            ks.forget_values_of(&secret);
                            pending[who] = None;
                            holds.remove(&secret);
                        }
                    }
                    if !holds.contains_key(&secret) {
                        committed.remove(&secret);
                    }
                    // Masked as the least id a settled version backs; a deposit still pending
                    // never takes its place. Only pending deposits: the least of their ids.
                    let expected = holds.keys().find(|s| committed.contains(*s)).or_else(|| holds.keys().next()).map_or(value.clone(), |s| Handle(*s).text());
                    assert_eq!(ks.mask_known_values(&value), expected, "after {step:?} of value {who} in {a:?} / {b:?}");
                    for s in values {
                        assert_eq!(ks.known_value_count(&s), usize::from(holds.contains_key(&s)), "the index names {s:?} only while it holds the bytes");
                    }
                }
                runs += 1;
            }
        }
    }
    assert!(runs > 100, "{runs} orders");
}
