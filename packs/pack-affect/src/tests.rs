//! The declaration and the pure sums, the old rules as properties (the brief, section 3: fixes 10169, 10706,
//! 9553 and 9598 of the rating; the coping ledger's rules; the page's scale).

use crate::forms::{ClaimVadRow, CopingValue, RateOutcome, Standing, Vad, Way};
use crate::sums::{Head, MAX_COPING_TEXT, Reading, affect_part, composite, coping_helped, coping_of_text, coping_text, mean, offered_ways, ordered, out_of_range, plan_rating, ratable, rating, with_outcome};
use crate::{declaration, kinds, receipts};
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::RowKey;
use proptest::prelude::*;

fn on_scale() -> impl Strategy<Value = Vad> {
    (-1.0f32..=1.0, 0.0f32..=1.0, 0.0f32..=1.0).prop_map(|(valence, arousal, dominance)| Vad { valence, arousal, dominance })
}

fn reading() -> impl Strategy<Value = Reading> {
    (on_scale(), any::<bool>(), 0u64..9).prop_map(|(vad, stale, at)| Reading { vad, stale, at: Moment(at) })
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
            assert_eq!(class.as_str(), "checkin.class.reversible_work", "{}", v.name);
        }
    }
    assert!(d.kinds.iter().all(|k| k.name.as_str().starts_with("affect.")), "it declares only kinds of its own");
    assert!(d.kinds.iter().filter(|k| [kinds::VAD, kinds::CLAIM_VAD, kinds::PROCESSED].contains(&k.name)).count() == 3);
}

/// It declares nothing no code ends in: no entry that hears while it can arm nothing (a heard stretch acknowledged
/// without its work is lost), no kind, verb or key of the state, and the one receipt word a done act ends in.
#[test]
fn it_declares_no_entry_that_hears_and_nothing_of_the_state_until_code_ends_in_them() {
    let d = declaration();
    assert!(d.hears.is_empty(), "{:?}", d.hears);
    assert!(d.jobs.iter().all(|j| j.name == crate::verbs::RATE_PAY), "the one job is the rating of one claim");
    let named = |name: &str| name.starts_with("affect.state") || name == "affect.mark";
    assert!(!d.kinds.iter().any(|k| named(k.name.as_str())) && !d.verbs.iter().any(|v| named(v.name.as_str())) && !d.keys.iter().any(|k| named(k.name.as_str())));
    assert_eq!(d.words.receipt_words, vec![receipts::CLEARED]);
}

/// Old `claim_consolidatable`: only an APPROVED claim that is still believed is rated, offered, counted and updated.
#[test]
fn only_an_approved_claim_that_is_still_believed_is_rated_offered_and_updated() {
    use core_pack_api::rows::memory::{ApprovalState, BeliefState, ClaimBody, EntityId, Source, Writer, WriterClass};
    use core_pack_api::rows::scope::{Window, level};
    let id = core_pack_api::base::fingerprint::Id::of(core_pack_api::base::fingerprint::Purpose::new("affect.unit_test"), &[b"a person"]);
    let claim = |approval: ApprovalState, belief: BeliefState| ClaimBody {
        subject: EntityId(id),
        predicate: kinds::COPING,
        value: String::new(),
        holds: Window::ALWAYS,
        believed: Window { from: Some(Moment(1)), until: None },
        writer: Writer { id, class: WriterClass::Agent },
        source: Source::Observed,
        level: level::PRIVATE,
        belief,
        approval,
        supersedes: None,
        replaced_by: None,
    };
    assert!(ratable(&claim(ApprovalState::Approved, BeliefState::Believed), Moment(5)));
    for waiting in [ApprovalState::Written, ApprovalState::Proposed, ApprovalState::Rejected] {
        assert!(!ratable(&claim(waiting, BeliefState::Believed), Moment(5)), "{waiting:?}");
    }
    for closed in [BeliefState::Replaced, BeliefState::Withdrawn] {
        assert!(!ratable(&claim(ApprovalState::Approved, closed), Moment(5)), "{closed:?}");
    }
    assert!(!ratable(&claim(ApprovalState::Approved, BeliefState::Believed), Moment(0)), "before it was believed");
}

/// A coping claim's text is read by a person at an approval: plain decimal numbers under their names.
#[test]
fn a_coping_claims_text_is_plain_numbers_a_person_can_read() {
    let delta = Vad { valence: 0.75, arousal: -0.5, dominance: 0.25 };
    let text = coping_text(&CopingValue { way: Way::CogChg, delta, confidence: 700, helped: true, seen: 1, baseline: turn(1) });
    assert!(text.starts_with("way=CogChg valence=0.75 arousal=-0.5 dominance=0.25 confidence=700 helped=true seen=1 baseline="), "{text}");
    assert_eq!(coping_of_text(&format!("{text}{}", "0".repeat(MAX_COPING_TEXT))), None, "a text over the ceiling is not parsed");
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
        let readings = |vads: &[Vad]| vads.iter().enumerate().map(|(i, v)| (turn(i as u8), Reading { vad: *v, stale: false, at: Moment(0) })).collect::<Vec<_>>();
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
    fn a_coping_value_reads_back_from_its_text(before in on_scale(), after in on_scale(), confidence in 0u32..=1000, seen in 1u32..1000, w in 0usize..6, key in prop::collection::vec(any::<u8>(), 0..40)) {
        let delta = crate::sums::delta(&before, &after);
        let baseline = RowKey::new(core_pack_api::rows::memory::TABLE_ENTITY, key);
        let value = CopingValue { way: Way::ALL[w], delta, confidence, helped: coping_helped(&delta), seen, baseline };
        prop_assert_eq!(coping_of_text(&coping_text(&value)), Some(value));
    }

    /// Old `affect/coping.rs`, "ordered, non-future turns": two different turns, the baseline's reading no newer
    /// than the later one's, none from after now.
    #[test]
    fn an_outcome_is_ordered_exactly_when_its_turns_differ_and_their_readings_are_in_order_and_not_from_the_future(b in reading(), a in reading(), same in any::<bool>(), now in 0u64..9) {
        let (first, second) = (turn(1), if same { turn(1) } else { turn(2) });
        prop_assert_eq!(ordered((&first, &b), (&second, &a), Moment(now)), !same && b.at <= a.at && a.at.0 <= now);
    }

    /// The ledger's running mean (old `with_observation`): the count rises by one; the delta stays between the old
    /// mean and the new outcome; "helped" is the rule of the new mean.
    #[test]
    fn one_more_outcome_raises_the_count_and_keeps_a_running_mean(d1 in on_scale(), d2 in on_scale(), c1 in 0u32..=1000, c2 in 0u32..=1000, seen in 1u32..50) {
        let old = CopingValue { way: Way::SitMod, delta: d1, confidence: c1, helped: coping_helped(&d1), seen, baseline: turn(1) };
        let new = with_outcome(&old, d2, c2).expect("no overflow");
        prop_assert_eq!((new.seen, &new.baseline), (seen + 1, &old.baseline));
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
            value: CopingValue { way: Way::AttDep, delta: Vad { valence: 0.1, arousal: 0.0, dominance: 0.0 }, confidence: 500, helped: true, seen: *seen, baseline: turn(i as u8) },
            state: *s,
        }).collect();
        let observed: i64 = states.iter().map(|(_, n)| i64::from(*n)).sum();
        let ways = offered_ways(&now, heads.clone(), cold, 200);
        let general = ways.iter().filter(|w| w.general).count();
        prop_assert_eq!(general, if observed < cold { 6 } else { 0 });
        let own: Vec<f64> = ways.iter().filter(|w| !w.general).map(|w| {
            let h = heads.iter().find(|h| Some(&h.claim) == w.claim.as_ref()).expect("an own way names its claim");
            crate::sums::distance(&now, &h.state)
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
