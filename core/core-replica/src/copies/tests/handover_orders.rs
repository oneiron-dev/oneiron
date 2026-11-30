//! Card T26, the cancel of a hand-over: over every order of the offer leaving, its arrival, the
//! adopt, the cancel on either machine and the arrival of the next home's answer, no moment has two
//! machines that do home work. The next home decides between "adopted" and "cancel taken"; the old
//! home serves again only on the next home's signed word, or while its offer never left.

use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    /// A signs that the offer leaves it: the image may be sent from then on.
    Leave,
    /// The offer that left arrives at B.
    OfferArrives,
    /// B tries to adopt the offer it was handed.
    Adopt,
    /// The owner's cancel on A, by A's own write.
    CancelOnA,
    /// The owner's cancel arrives at B, which takes it or refuses.
    CancelArrives,
    /// B's record of the hand-over arrives at A.
    AnswerArrives,
}

const STEPS: [Step; 6] = [Step::Leave, Step::OfferArrives, Step::Adopt, Step::CancelOnA, Step::CancelArrives, Step::AnswerArrives];

/// One hand-over, frozen on A and not yet landed: every walk starts from it on two fresh copies.
struct Stage {
    t: Two,
    kinds: Vec<KindDecl>,
    handed: HandedOver,
}

fn stage() -> Stage {
    let t = two_machines();
    let kinds = kinds_here();
    let record = t.compare((&t.a, t.ma), (&t.b, t.mb), 5);
    let facts = HandOverOnCompare { kinds: &kinds, local: &[], machines: &t.machines, me: t.ma, to: t.mb, compare: &record };
    let handed = hand_over_on_compare(&t.a.snapshot(), &facts, &t.seal(), &t.ks, &t.ka, Moment(7)).expect("hand over");
    Stage { t, kinds, handed }
}

/// The second reader on card T26: a cancel by the old home's own write stands on the sealed record
/// that machine holds, never on the caller's copy of it.
#[test]
fn a_cancel_on_the_old_home_needs_the_sealed_record_it_holds() {
    let s = stage();
    let (empty, _) = new_store("a");
    assert_eq!(cancel_handover(&empty.snapshot(), &s.handed.record).unwrap_err().word, words::HANDOVER_STATE, "no record held here");
    let (a, mut awh) = new_store("a");
    apply(&mut awh, s.handed.batch.clone());
    cancel_handover(&a.snapshot(), &s.handed.record).expect("the sealed record held here, and the offer never left");
}

/// What decides every later step: each copy's record of the hand-over, whether the offer left A,
/// whether it reached B.
fn shape(store: &Store, id: Id) -> Option<(HomeState, bool, bool)> {
    let held = rows::handovers(&store.snapshot()).into_iter().find(|h| h.id == id);
    held.map(|h| (h.state, h.left_by_from.is_some(), h.cancel_taken_by_to.is_some()))
}

/// The steps of `path` in order, on two fresh copies with the freeze landed on A. After each step:
/// never two machines that do home work. Gives the shape at the end, and who serves there.
fn walk(s: &Stage, path: &[Step]) -> (String, bool, bool) {
    let (t, handed) = (&s.t, &s.handed);
    let ((a, mut awh), (b, mut bwh)) = (new_store("a"), new_store("b"));
    for wh in [&mut awh, &mut bwh] {
        put(wh, row(NOTE, "a", &"shared".to_string()));
        put(wh, row(RULE, "r", &1u32));
    }
    apply(&mut awh, handed.batch.clone());
    let custody = KeyCustody::default();
    let rf = RestoreFacts { kinds: &s.kinds, custody: &custody, now: Moment(9), by: id("owner"), zones: &core_schedule::NO_ZONE };
    let serve = |a: &Store, b: &Store| (home_work_allowed(&a.snapshot(), &t.machines, t.ma), home_work_allowed(&b.snapshot(), &t.machines, t.mb));
    let (mut left_a, mut at_b): (Option<rows::HandOverRecord>, Option<rows::HandOverRecord>) = (None, None);
    for (n, step) in path.iter().enumerate() {
        match step {
            Step::Leave => {
                if let Ok((offer, batch)) = offer_leaves(&a.snapshot(), &handed.record, &t.ks, &t.ka) {
                    apply(&mut awh, batch);
                    left_a = Some(offer);
                }
            }
            Step::OfferArrives => at_b = at_b.or(left_a.clone()),
            Step::Adopt => {
                // B is handed what arrived; with nothing arrived, the frozen record as a carrier might show it.
                let offer = at_b.clone().unwrap_or(handed.record.clone());
                if let Ok((_, restored)) = adopt(&b.snapshot(), &offer, &handed.image, &OpenHere(&t.eb), &rf, &t.machines, t.mb, &t.ks, &t.kb) {
                    assert!(at_b.is_some(), "an offer that never arrived is never adopted");
                    apply(&mut bwh, restored.batch());
                }
            }
            Step::CancelOnA => {
                if let Ok(batch) = cancel_handover(&a.snapshot(), &handed.record) {
                    apply(&mut awh, batch);
                }
            }
            Step::CancelArrives => {
                let named = left_a.clone().unwrap_or(handed.record.clone());
                if let Ok((_, batch)) = take_cancel(&b.snapshot(), &named, t.mb, &t.ks, &t.kb) {
                    apply(&mut bwh, batch);
                }
            }
            Step::AnswerArrives => match rows::handovers(&b.snapshot()).into_iter().find(|h| h.id == handed.record.id) {
                Some(answer) if answer.state == HomeState::HomeIsB => apply(&mut awh, Batch::new().put(rows::handover_draft(&answer))),
                Some(answer) => {
                    if let Ok(batch) = cancel_taken(&a.snapshot(), &answer, &t.machines) {
                        apply(&mut awh, batch);
                    }
                }
                None => {}
            },
        }
        let (a_serves, b_serves) = serve(&a, &b);
        assert!(!(a_serves && b_serves), "two homes serve after step {n} of {path:?}");
    }
    let (a_serves, b_serves) = serve(&a, &b);
    let id = handed.record.id;
    (format!("{:?} {:?} {} {}", shape(&a, id), shape(&b, id), left_a.is_some(), at_b.is_some()), a_serves, b_serves)
}

/// Every order of the six steps, each any number of times: from each shape the two copies can
/// reach, every step is tried, until no step leads to a new shape.
#[test]
fn in_every_order_of_offer_adopt_cancel_and_their_arrivals_never_two_homes_serve() {
    let s = stage();
    let mut seen = BTreeSet::from([walk(&s, &[]).0]);
    let mut open: Vec<Vec<Step>> = vec![Vec::new()];
    let (mut walks, mut a_again, mut b_home) = (0, false, false);
    while let Some(path) = open.pop() {
        for step in STEPS {
            let next: Vec<Step> = path.iter().copied().chain([step]).collect();
            let (shape, a, b) = walk(&s, &next);
            walks += 1;
            a_again |= a;
            b_home |= b;
            if seen.insert(shape) {
                open.push(next);
            }
        }
    }
    assert_eq!(walks, seen.len() * STEPS.len(), "every step was tried from every shape");
    assert!(seen.len() >= 8, "the walk reached the shapes of a cancel and of an adopt: {seen:?}");
    assert!(a_again && b_home, "the cancel wins in some orders and the adopt in others");
    // The order the second reader named: the offer left and arrived, the owner cancels on A, B adopts.
    let named = [Step::Leave, Step::OfferArrives, Step::CancelOnA, Step::Adopt, Step::CancelArrives, Step::AnswerArrives];
    let (_, a, b) = walk(&s, &named);
    assert_eq!((a, b), (false, true), "A stays frozen though it was told to cancel; B adopted and serves");
}
