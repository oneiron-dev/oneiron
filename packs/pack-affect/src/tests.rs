//! The declaration and the pure sums, the old rules as properties (the brief, section 3: fixes 10169, 10706,
//! 9553 and 9598 of the rating; the coping ledger's rules; the page's scale).

use crate::forms::{ClaimVadRow, CopingValue, RateOutcome, Standing, Vad, Way};
use crate::sums::{Head, Reading, affect_part, composite, coping_helped, coping_of_text, coping_text, mean, offered_ways, out_of_range, plan_rating, rating, with_outcome};
use crate::{declaration, kinds, verbs};
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::RowKey;
use proptest::prelude::*;

fn on_scale() -> impl Strategy<Value = Vad> {
    (-1.0f32..=1.0, 0.0f32..=1.0, 0.0f32..=1.0).prop_map(|(valence, arousal, dominance)| Vad { valence, arousal, dominance })
}

fn reading() -> impl Strategy<Value = Reading> {
    (on_scale(), any::<bool>()).prop_map(|(vad, stale)| Reading { vad, stale })
}

fn turn(n: u8) -> RowKey {
    RowKey::new(core_pack_api::base::register::Name::new("talk.turn"), vec![n])
}

fn claim() -> RowKey {
    RowKey::new(core_pack_api::rows::memory::TABLE_CLAIM, vec![7; 66])
}

#[test]
fn the_declaration_validates_and_its_pin_is_stable() {
    let d = declaration();
    assert_eq!(d.pin(), declaration().pin());
}

/// Sentence 8, its declared half: the declaration names no money, no request outside, no secret, no port; every
/// key is NORMAL (ruling (a)); every write's class is reversible work but the entry only the core calls.
#[test]
fn the_declaration_names_no_money_no_outside_request_and_no_secret() {
    let d = declaration();
    assert!(d.requests.shapes.is_empty() && d.ports_offered.is_empty() && d.ports_filled.is_empty());
    assert!(d.sealed_formats.is_empty() && d.words.purposes.is_empty());
    assert!(d.effects.iter().all(|e| !e.guarded), "no guarded effect");
    assert!(d.keys.iter().all(|k| k.set_by != core_pack_api::decls::setting::SetBy::Risky), "every key is NORMAL");
    assert!(d.verbs.iter().all(|v| v.money.is_none() && v.losses.is_empty()), "no money and no loss");
    for v in &d.verbs {
        if let core_pack_api::Access::Write { class, .. } = &v.access {
            let want = if v.name == verbs::MARK { "checkin.class.standing_grant_work" } else { "checkin.class.reversible_work" };
            assert_eq!(class.as_str(), want, "{}", v.name);
        }
    }
    assert!(d.kinds.iter().all(|k| k.name.as_str().starts_with("affect.")), "it declares only kinds of its own");
    assert!(d.kinds.iter().filter(|k| [kinds::VAD, kinds::CLAIM_VAD, kinds::PROCESSED].contains(&k.name)).count() == 3);
}

proptest! {
    /// The page's scale (the dropped `annotation.rs`' invariant): valence -1 to +1, arousal and dominance 0 to 1.
    #[test]
    fn a_reading_is_on_the_scale_exactly_when_each_part_is_finite_and_within(v in any::<f32>(), a in any::<f32>(), d in any::<f32>()) {
        let inside = v.is_finite() && (-1.0..=1.0).contains(&v) && a.is_finite() && (0.0..=1.0).contains(&a) && d.is_finite() && (0.0..=1.0).contains(&d);
        prop_assert_eq!(out_of_range(&Vad { valence: v, arousal: a, dominance: d }).is_none(), inside);
    }

    /// No evidence is not zero; a mean of readings on the scale stays on the scale.
    #[test]
    fn the_mean_of_readings_on_the_scale_is_on_the_scale(readings in prop::collection::vec(on_scale(), 0..40)) {
        match mean(&readings) {
            None => prop_assert!(readings.is_empty()),
            Some(m) => prop_assert!(out_of_range(&m).is_none()),
        }
    }

    /// FIX 10169: a stale reading is averaged only when no current one is; FIX 10706: all stale, all kept, marked.
    #[test]
    fn a_stale_reading_never_pulls_a_current_one(readings in prop::collection::vec(reading(), 1..20)) {
        let (vad, count, stale) = rating(&readings).expect("a reading gives a rating");
        let current: Vec<Vad> = readings.iter().filter(|r| !r.stale).map(|r| r.vad).collect();
        if current.is_empty() {
            prop_assert!(stale);
            prop_assert_eq!(count as usize, readings.len());
        } else {
            prop_assert!(!stale);
            prop_assert_eq!(count as usize, current.len());
            prop_assert_eq!(Some(vad), mean(&current));
        }
    }

    /// The rating's generations: one live after any new rating; the next generation is one past the highest; the
    /// same value and evidence again write nothing; no reading writes nothing (`affect.no_evidence`).
    #[test]
    fn a_new_rating_supersedes_and_the_same_one_writes_nothing(first in prop::collection::vec(on_scale(), 0..6), second in prop::collection::vec(on_scale(), 1..6)) {
        let readings = |vads: &[Vad]| vads.iter().enumerate().map(|(i, v)| (turn(i as u8), Reading { vad: *v, stale: false })).collect::<Vec<_>>();
        let (outcome, writes) = plan_rating(&[], &claim(), &readings(&first), Moment(1));
        if first.is_empty() {
            prop_assert_eq!((outcome, writes.len()), (RateOutcome::NoEvidence, 0));
            return Ok(());
        }
        prop_assert_eq!(outcome, RateOutcome::Rated);
        prop_assert_eq!(writes.len(), 1);
        prop_assert_eq!((writes[0].generation, writes[0].standing), (1, Standing::Live));
        let (again, none) = plan_rating(&writes, &claim(), &readings(&first), Moment(2));
        prop_assert_eq!((again, none.len()), (RateOutcome::Unchanged, 0));
        let (next, rows) = plan_rating(&writes, &claim(), &readings(&second), Moment(3));
        if next == RateOutcome::Rated {
            let live: Vec<&ClaimVadRow> = rows.iter().filter(|r| r.standing == Standing::Live).collect();
            prop_assert_eq!(live.len(), 1);
            prop_assert_eq!(live[0].generation, 2);
            prop_assert!(rows.iter().any(|r| r.generation == 1 && r.standing == Standing::Superseded), "the old rating stays in history");
        }
    }

    /// The coping value's text reads back to the same value, bit for bit.
    #[test]
    fn a_coping_value_reads_back_from_its_text(before in on_scale(), after in on_scale(), confidence in 0u32..=1000, seen in 1u32..1000, w in 0usize..6) {
        let delta = crate::sums::delta(&before, &after);
        let value = CopingValue { way: Way::ALL[w], delta, confidence, helped: coping_helped(&delta), seen, before };
        prop_assert_eq!(coping_of_text(&coping_text(&value)), Some(value));
    }

    /// The ledger's running mean (old `with_observation`): the count rises by one; the delta stays between the old
    /// mean and the new outcome; "helped" is the rule of the new mean.
    #[test]
    fn one_more_outcome_raises_the_count_and_keeps_a_running_mean(before in on_scale(), d1 in on_scale(), d2 in on_scale(), c1 in 0u32..=1000, c2 in 0u32..=1000, seen in 1u32..50) {
        let old = CopingValue { way: Way::SitMod, delta: d1, confidence: c1, helped: coping_helped(&d1), seen, before };
        let new = with_outcome(&old, d2, c2).expect("no overflow");
        prop_assert_eq!(new.seen, seen + 1);
        let between = |a: f32, b: f32, x: f32| x >= a.min(b) - 1e-5 && x <= a.max(b) + 1e-5;
        prop_assert!(between(d1.valence, d2.valence, new.delta.valence));
        prop_assert!(new.confidence >= c1.min(c2) && new.confidence <= c1.max(c2));
        prop_assert_eq!(new.helped, coping_helped(&new.delta));
    }

    /// The lookup (old `coping_lookup.rs`): nearest state first; below the cold-start count of outcomes in all, the
    /// six general ways follow at the prior confidence; at or above it, none.
    #[test]
    fn the_lookup_is_nearest_first_and_offers_the_general_ways_below_the_cold_start(now in on_scale(), states in prop::collection::vec((on_scale(), 1u32..4), 0..5), cold in 0i64..10) {
        let heads: Vec<Head> = states.iter().enumerate().map(|(i, (s, seen))| Head {
            claim: turn(i as u8),
            learned_at: Moment(i as u64),
            value: CopingValue { way: Way::AttDep, delta: Vad { valence: 0.1, arousal: 0.0, dominance: 0.0 }, confidence: 500, helped: true, seen: *seen, before: *s },
        }).collect();
        let observed: i64 = states.iter().map(|(_, n)| i64::from(*n)).sum();
        let ways = offered_ways(&now, heads.clone(), cold, 200);
        let general = ways.iter().filter(|w| w.general).count();
        prop_assert_eq!(general, if observed < cold { 6 } else { 0 });
        let own: Vec<f64> = ways.iter().filter(|w| !w.general).map(|w| {
            let h = heads.iter().find(|h| Some(&h.claim) == w.claim.as_ref()).expect("an own way names its claim");
            crate::sums::distance(&now, &h.value.before)
        }).collect();
        prop_assert!(own.windows(2).all(|p| p[0] <= p[1]), "nearest first");
        prop_assert!(ways.iter().filter(|w| w.general).all(|w| w.confidence == 200));
    }

    /// The state's join (old `affect/state_index.rs`): no reading, no state; the affect part and the composite are
    /// unit numbers; with equal weights the composite is the plain mean of the three parts.
    #[test]
    fn the_state_joins_three_unit_parts_and_needs_a_reading(readings in prop::collection::vec(on_scale(), 0..10), goal in 0u32..=1000, engaged in 0u32..=1000) {
        let Some(affect) = affect_part(&readings) else {
            prop_assert!(readings.is_empty());
            return Ok(());
        };
        prop_assert!(affect <= 1000);
        let joined = composite([affect, goal, engaged], [1, 1, 1]).expect("unit parts join");
        let plain = (f64::from(affect) + f64::from(goal) + f64::from(engaged)) / 3.0;
        prop_assert!((f64::from(joined) - plain).abs() <= 1.0);
        prop_assert_eq!(composite([1001, goal, engaged], [1, 1, 1]), None);
        prop_assert_eq!(composite([affect, goal, engaged], [0, 0, 0]), None);
    }
}
