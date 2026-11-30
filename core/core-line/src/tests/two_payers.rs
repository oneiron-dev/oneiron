//! Gate G1, case 4, in Line, for any order of steps: two payers, each with a line of its own, hold, settle and let go in
//! any order; naming the other payer's line neither spends from it nor slips the caller's own maximum. A model of the two
//! counts runs beside the Store, and each answer of `hold_as` and each count is compared with it after every step.

use super::*;
use proptest::prelude::*;

/// One step of the two payers.
#[derive(Clone, Debug)]
enum Step {
    /// Payer `by` asks to hold `amount` on the line of payer `names` (its own when the two are the same).
    Hold { by: usize, names: usize, amount: u64 },
    /// The issuer settles the `pick`-th hold that is out at `cost` (none: the reply reported no usage).
    Settle { pick: usize, cost: Option<u64> },
    /// The `pick`-th hold that is out is let go: its effect surely did not happen.
    LetGo { pick: usize },
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        3 => (0usize..2, 0usize..2, 1u64..60).prop_map(|(by, names, amount)| Step::Hold { by, names, amount }),
        1 => (0usize..8, proptest::option::of(0u64..80)).prop_map(|(pick, cost)| Step::Settle { pick, cost }),
        1 => (0usize..8).prop_map(|pick| Step::LetGo { pick }),
    ]
}

/// What the model says a hold must answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Want {
    AskPayer,
    OverMaximum,
    OverCap,
    Held,
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Gate G1, case 4: for any order of holds, settles and lets-go by two payers, a hold that names the other payer's
    /// line without that payer's permission asks that payer and holds and spends nothing anywhere; a hold that is
    /// admitted never passes the maximum the caller's own Grants carry on the line it names, whatever the caller held,
    /// settled or let go before; and each line's count moves only by the holds the model admits on that line.
    #[test]
    fn naming_another_payers_line_neither_spends_nor_slips_the_callers_maximum_in_any_order_of_two_payers(
        steps in proptest::collection::vec(step(), 1..24),
        maxima in proptest::collection::vec(proptest::option::of(1u64..50), 4),
        permitted in (any::<bool>(), any::<bool>()),
        caps in (proptest::option::of(0i64..150), proptest::option::of(0i64..150)),
    ) {
        let mut w = World::new();
        let payers = [id("me"), id("someone else")];
        let lines = [w.open_for(payers[0], usd(), None), w.open_for(payers[1], usd(), None)];
        let caps = [caps.0, caps.1];
        for (line, cap) in lines.iter().zip(caps) {
            if let Some(cap) = cap {
                w.set_cap(line, cap);
            }
        }
        let permitted = [permitted.0, permitted.1];
        // Payer `i`'s maxima: an entry on each line, its own and the other's, or none.
        let maxima: Vec<BTreeMap<Id, u64>> =
            (0..2).map(|i| (0..2).filter_map(|j| maxima[i * 2 + j].map(|m| (lines[j].0, m))).collect()).collect();
        let permission: Vec<PayerPermission> = (0..2)
            .map(|i| if permitted[i] { PayerPermission::from([(lines[1 - i], payers[1 - i])]) } else { PayerPermission::new() })
            .collect();
        let mut model = [LineCount::default(); 2];
        let mut out: Vec<(HoldId, usize, u64)> = Vec::new();
        let a = w.a;
        for step in steps {
            match step {
                Step::Hold { by, names, amount } => {
                    let act = w.act();
                    let request = w.request(&lines[names], amount, HeldFor::Act(act));
                    let cap = w.cap(&lines[names]);
                    let maximum = maxima[by].get(&lines[names].0).copied();
                    let room = caps[names].map(|c| c as u64);
                    let want = if by != names && !permitted[by] {
                        Want::AskPayer
                    } else if maximum.is_some_and(|m| amount > m) {
                        Want::OverMaximum
                    } else if room.is_some_and(|c| model[names].held + model[names].spent + amount > c) {
                        Want::OverCap
                    } else {
                        Want::Held
                    };
                    let caller = Caller { person: payers[by], permission: &permission[by], maxima: &maxima[by] };
                    let answer = w.with(a, |view, here| hold_as(view, here, &caller, &request, cap));
                    match answer {
                        Ok(CallerHoldAnswer::AskPayer(asked)) => {
                            prop_assert_eq!(want, Want::AskPayer, "asked a payer whose word stands");
                            prop_assert_eq!(asked.payer, payers[names], "the payer asked is the named line's");
                        }
                        Ok(CallerHoldAnswer::Answer(HoldAnswer::Held { batch, hold })) => {
                            prop_assert_eq!(want, Want::Held, "held {} by payer {} on line {}", amount, by, names);
                            prop_assert!(maximum.is_none_or(|m| amount <= m), "the caller's maximum was slipped");
                            prop_assert_eq!((hold.line, hold.payer), (lines[names], payers[names]), "held on the line named");
                            w.apply(batch, a).expect("lands");
                            model[names].held += amount;
                            out.push((hold.hold, names, amount));
                        }
                        Ok(other) => prop_assert!(false, "a first hold answered {:?}", other),
                        Err(r) => {
                            let word = if want == Want::OverMaximum { words::OVER_GRANT_MAXIMUM } else { words::OVER_CAP };
                            prop_assert!(matches!(want, Want::OverMaximum | Want::OverCap), "refused with {:?}", r);
                            prop_assert_eq!(r.word, word);
                        }
                    }
                    prop_assert!(read_hold_row(&w.view(), &HeldFor::Act(act).hold_id()).is_some() == (want == Want::Held));
                }
                Step::Settle { pick, cost } if !out.is_empty() => {
                    let (hold, line, amount) = out.remove(pick % out.len());
                    let batch = w.with(a, |view, here| settle(view, here, &hold, cost)).expect("a held hold settles");
                    w.apply(batch, a).expect("lands");
                    model[line].held -= amount;
                    model[line].spent += cost.map_or(amount, |c| c.min(amount));
                }
                Step::LetGo { pick } if !out.is_empty() => {
                    let (hold, line, amount) = out.remove(pick % out.len());
                    let batch = w
                        .with(a, |view, here| give_back(view, here, &hold, NotHappened::SurelyNotSent))
                        .expect("a held hold is let go");
                    w.apply(batch, a).expect("lands");
                    model[line].held -= amount;
                }
                Step::Settle { .. } | Step::LetGo { .. } => {}
            }
            for (line, counted) in lines.iter().zip(model) {
                prop_assert_eq!(w.count(line), counted, "each line moves only by the holds admitted on it");
            }
        }
    }
}
