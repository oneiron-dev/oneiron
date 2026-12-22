//! The sentences of the gate the core lets pass today, and the doors every pack owes. A try is handed to the seat
//! by the stand-in of agent-dispatch's try (`dispatch.try`), as a fill of `dispatch.seat.run`.

use crate::stand_ins::*;
use core_pack_api::base::fingerprint::Id;
use pack_agent_loop::forms::{Projection, SeatEnd, StepPart, StepShown, StepsAsked, StepsShown};
use pack_agent_loop::{verbs};
use proofs_host::{Vault, done, refused};

/// The program's words, distinctive enough that no other row holds them by chance.
const PROGRAM: &str = "const answer = 4271;";
/// The console block the model made up: it must reach no row.
const MADE_UP_CONSOLE: &str = "MADE-UP-CONSOLE-6b2e";

fn fenced_with_a_made_up_console() -> pack_model_routing::forms::SlotAnswer {
    replies(&format!("```ts\n{PROGRAM}\n<console>\n{MADE_UP_CONSOLE}\n</console>\n```"))
}

fn steps_of(vault: &mut Vault, run: Id, place: core_pack_api::rows::scope::Place) -> StepsShown {
    vault.owner(verbs::STEPS, &StepsAsked { run, from: 0, size: None, projection: Projection::Whole }, place)
}

/// Sentence 6, whole: a second reader with no Grant at the run's place gets no step from `loop.steps`; a reader at
/// that place gets them.
#[test]
fn a_second_reader_with_no_grant_at_the_runs_place_gets_no_step_and_a_reader_at_that_place_gets_them() {
    let mut vault = vault(fenced_with_a_made_up_console);
    let cause = message(&mut vault, "a message at home", home());
    let run = the_try(&cause);
    let _ = drive(&mut vault, run.clone());
    assert_eq!(steps_of(&mut vault, run.id, home()).count, 1, "the Owner reads the step");
    let dee = vault.let_in("Dee", Some(home()));
    let shown: StepsShown = postcard::from_bytes(&done(vault.call_as(&dee.key, verbs::STEPS, &StepsAsked { run: run.id, from: 0, size: None, projection: Projection::Whole }, home()), &verbs::STEPS).0).expect("the answer");
    assert_eq!(shown.count, 1, "a member at the run's place reads its step");
    assert!(matches!(&shown.steps[..], [StepShown::Whole { step: 0, opened: Some(_), closed: Some(_) }]), "{shown:?}");
    // A member of another place: refused at the run's place, and shown nothing at his own.
    let cal = vault.let_in("Cal", Some(elsewhere()));
    let refusal = refused(vault.call_as(&cal.key, verbs::STEPS, &StepsAsked { run: run.id, from: 0, size: None, projection: Projection::Whole }, home()));
    assert_eq!(refusal.word.as_str(), "grant.missing_power", "{refusal:?}");
    let shown: StepsShown = postcard::from_bytes(&done(vault.call_as(&cal.key, verbs::STEPS, &StepsAsked { run: run.id, from: 0, size: None, projection: Projection::CountOnly }, elsewhere()), &verbs::STEPS).0).expect("the answer");
    assert_eq!((shown.count, shown.steps.len()), (0, 0), "no step is shown outside its place");
}

/// A door every pack owes: close, reopen and tick, then the same try again: the closed step is not run again, the
/// model is not called again, and the try ends as it ended.
#[test]
fn a_try_made_again_after_a_close_a_reopen_and_a_tick_makes_no_second_step_and_no_second_model_call() {
    let mut vault = vault(fenced_with_a_made_up_console);
    let cause = message(&mut vault, "wake once", home());
    let (first, next) = drive(&mut vault, the_try(&cause));
    vault.reopen();
    vault.ticks(2);
    // The next try of the run, as the dispatcher hands it: one more try landed, so the request's bytes differ
    // and the Gate's repeat of the earlier act cannot answer it: the entry itself finds the closed step.
    let (again, _) = drive(&mut vault, next);
    assert_eq!(again.end, first.end);
    assert_eq!(requests(&mut vault), 1, "one model call in all");
    assert_eq!(step_rows(&mut vault).len(), 2, "one step in all");
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|window| window == needle)
}

/// A key-shaped value of the scan's patterns, assembled at run time from short parts (no literal of it in the code).
fn planted() -> String {
    ["AK", "IA", "7Q3M", "X9P2", "R4T8", "V6W5"].concat()
}

fn repeats_the_planted_value() -> pack_model_routing::forms::SlotAnswer {
    replies(&format!("```ts\nconst found = \"{}\";\n```", planted()))
}

/// Sentence 9 (the half the core lets pass): a reply that repeats a planted secret meets the core's write-time scan
/// at `loop.step`: the step is not written, no row holds the value, and the run fails with the scan's word. The
/// turn's half is NOT PASSED with CARRY-SEAT (no turn is posted yet).
#[test]
fn a_reply_that_repeats_a_planted_secret_meets_the_cores_write_time_scan_at_loop_step() {
    let mut vault = vault(repeats_the_planted_value);
    let cause = message(&mut vault, "find the value", home());
    let (ended, _) = drive(&mut vault, the_try(&cause));
    assert_eq!(requests(&mut vault), 1, "the model was called and its reply came back");
    assert_eq!(ended.end, SeatEnd::Failed { word: core_pack_api::base::register::Name::new("secret.content_holds_a_secret") });
    let rows = step_rows(&mut vault);
    assert!(rows.iter().all(|row| matches!(row.part, StepPart::Opened(_))), "no closed part, so no reply, was written: {rows:?}");
    let stored = vault.stored_rows();
    vault.reopen();
    let holding: Vec<_> = stored.iter().filter(|(key, row)| contains(&row.body, planted().as_bytes()) || contains(&key.key, planted().as_bytes())).map(|(key, _)| key.table.clone()).collect();
    assert!(holding.is_empty(), "no row holds the planted value: {holding:?}");
}
