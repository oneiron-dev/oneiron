//! Real model declaration and Gate. The provider boundary records requests without making an outbound call.
use crate::set_up::*;
use core_gate::types::CallAnswer;
use core_grant::words::MISSING_POWER;
use core_pack_api::decls::grant::{Reach, pack_holder};
use core_pack_api::{ActInput, Answer, InnerCall};
use pack_experiment_loop::forms::{CasePurpose, RunRequest, ScoreArgs};
use pack_experiment_loop::{PACK, model, verbs};
use pack_model_routing::{self as hub, verbs::ATTEMPT_PAID_UNKEPT};
use proofs_host::{Build, decode, models::encode, openings::overlaid, refused};
use std::sync::{Arc, Mutex};

#[test]
fn a_campaign_whose_targets_run_asks_a_paid_attempt_is_refused_by_the_power_the_loops_grant_does_not_name_and_passes_once_the_loop_holds_it()
 {
    let sent = Arc::new(Mutex::new(Vec::new()));
    let calls = sent.clone();
    let model = hub::declaration();
    let stand_in = overlaid(&model, hub::body(), move |_, name, _, _, input, _| {
        let output = if *name == model::OFFERS {
            encode(&["local"])
        } else if [model::ATTEMPT_FREE_UNKEPT, ATTEMPT_PAID_UNKEPT].contains(name) {
            calls.lock().unwrap().push((name.clone(), decode::<ActInput>(input).args));
            encode(&"an output nobody taught")
        } else {
            return None;
        };
        Some(Ok(Answer { output, ..Answer::default() }))
    });

    let mut target = bench();
    target.grant_asked.powers.extend([model::OFFERS, model::ATTEMPT_FREE_UNKEPT, ATTEMPT_PAID_UNKEPT]);
    let seat = overlaid(&target, Bench(target.clone()), |_, name, _, _, input, core| {
        if *name != BENCH_RUN {
            return None;
        }
        let run: RunRequest = decode(&decode::<ActInput>(input).args);
        let paid = run.version != INCUMBENT;
        let attempt = if paid { ATTEMPT_PAID_UNKEPT } else { model::ATTEMPT_FREE_UNKEPT };
        for (verb, args, amount) in
            [(model::OFFERS, encode(&()), None), (attempt, encode(&run.case), paid.then_some(1_000))]
        {
            let request = ActInput { args, amount, ..ActInput::default() };
            match core.call_verb(&verb, &request.encode()) {
                InnerCall::Done(_) => {}
                InnerCall::Refused(error) => return Some(Err(error)),
                InnerCall::Held(held) => return Some(Ok(Answer::waiting_on(held))),
                InnerCall::DoneNotAtHand(why) => panic!("{verb}: {why:?}"),
            }
        }
        None
    });

    let mut bed = bed_with(
        Build::default()
            .with_pack(pack_experiment_loop::declaration(), pack_experiment_loop::body())
            .with_pack(model, stand_in)
            .with_pack(target, seat),
    );
    let campaign = bed.open();
    let candidate = bed.fork(campaign, INCUMBENT, "paid");
    let (cohort, cases) = bed.cohort(CasePurpose::Development, "one shown case", 1);
    let args = ScoreArgs { candidate, cohort };
    let measure = |bed: &mut Bed| {
        let ask = |bed: &mut Bed| bed.vault.owner_answer(verbs::MEASURE, &args, home());
        let result = match ask(bed) {
            CallAnswer::Held { .. } => {
                bed.vault.confirm_the_one_open_ask();
                ask(bed)
            }
            other => other,
        };
        let dispatched = sent.lock().unwrap();
        assert!(!dispatched.is_empty(), "the incumbent used the free attempt");
        for (verb, input) in dispatched.iter() {
            assert_eq!(*verb, model::ATTEMPT_FREE_UNKEPT);
            assert_eq!(input, &encode(&cases[0]));
        }
        refused(result)
    };
    let denial = measure(&mut bed);
    assert_eq!(denial.word, MISSING_POWER);
    assert!(denial.why.contains(ATTEMPT_PAID_UNKEPT.as_str()), "{denial:?}");
    bed.vault.give(pack_holder(&PACK), None, &[ATTEMPT_PAID_UNKEPT], Reach::Vault);
    assert_eq!(measure(&mut bed).word.as_str(), "gate.no_line_of_place");
}
