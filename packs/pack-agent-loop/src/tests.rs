//! The declaration and the pure parts of the spine.

use crate::declaration;
use crate::steps::{Half, page_size, step_key};
use core_pack_api::base::fingerprint::{Id, Purpose};

#[test]
fn the_declarations_pin_is_stable() {
    assert_eq!(declaration().pin(), declaration().pin());
}

#[test]
fn the_keys_of_one_run_sort_by_step_with_the_opened_part_first() {
    let run = Id::of(Purpose::new("loop.test.run"), &[b"one"]);
    let keys = [step_key(&run, 0, Half::Opened), step_key(&run, 0, Half::Closed), step_key(&run, 1, Half::Opened), step_key(&run, 256, Half::Opened)];
    assert!(keys.windows(2).all(|pair| pair[0].key < pair[1].key));
}

#[test]
fn a_page_is_never_above_its_most_nor_below_one() {
    assert_eq!(page_size(None, 32, 128), 32);
    assert_eq!(page_size(Some(500), 32, 128), 128);
    assert_eq!(page_size(Some(0), 32, 128), 1);
    // A stored 0 for the most reads as 1.
    assert_eq!(page_size(Some(10), 32, 0), 1);
}

use crate::body::run::{opened_from, retry_wait_ms};
use crate::forms::{EarlierLines, RequestAction, RequestMade};
use crate::{outside, verbs};
use core_pack_api::decls::grant::powers::READ;
use proptest::prelude::*;

fn made() -> RequestMade {
    RequestMade { digest: Id::of(Purpose::new("loop.test.request"), &[b"r"]), earlier: EarlierLines::Cold, board_rode: false, action: RequestAction::First }
}

proptest! {
    /// The wait before the next try is one of the key's waits, the last one again past its end (no count ends a
    /// try, LOOP-I5); an empty list waits nothing.
    #[test]
    fn a_retry_waits_one_of_the_keys_waits_and_the_last_again_past_its_end(waits in proptest::collection::vec(0u64..100_000, 0..6), k in 0usize..20) {
        let wait = retry_wait_ms(&waits, k);
        match waits.last() {
            None => prop_assert_eq!(wait, 0),
            Some(last) if k >= waits.len() => prop_assert_eq!(wait, *last),
            Some(_) => prop_assert_eq!(wait, waits[k]),
        }
    }

    /// LOOP-I4 as a property: a console block the model made up, inside a fence or after the speech, is in neither
    /// the program, the speech nor the reply the step keeps.
    #[test]
    fn a_made_up_console_reaches_no_part_of_the_opened_step(made_up in "[A-Z]{6}-[0-9]{4}", n in 0u32..1000, after_speech in any::<bool>()) {
        let program = format!("const answer = {n};");
        let reply = if after_speech {
            format!("```ts\n{program}\n```\nDone.\n<console>{made_up}</console>")
        } else {
            format!("```ts\n{program}\n<console>\n{made_up}\n</console>\n```")
        };
        let opened = opened_from(&[reply.as_str()], true, made());
        prop_assert_eq!(opened.program.as_deref(), Some(program.as_str()));
        prop_assert_eq!(opened.heal.discarded_console_blocks, 1);
        prop_assert!(!opened.reply.contains(&made_up), "{:?}", opened.reply);
        prop_assert!(!opened.speech.unwrap_or_default().contains(&made_up));
    }

    /// The keys of one run sort by step, the opened part before the closed one, whatever the numbers.
    #[test]
    fn the_keys_sort_by_step_then_part(a in any::<u64>(), b in any::<u64>()) {
        let run = Id::of(Purpose::new("loop.test.run"), &[b"one"]);
        let (low, high) = (a.min(b), a.max(b));
        prop_assert!(step_key(&run, low, Half::Opened).key < step_key(&run, low, Half::Closed).key);
        if low < high {
            prop_assert!(step_key(&run, low, Half::Closed).key < step_key(&run, high, Half::Opened).key);
        }
    }
}

/// A reply cut before its end is not a whole program: it is kept as a refused step, with no program.
#[test]
fn a_reply_that_did_not_finish_cleanly_keeps_no_program() {
    let opened = opened_from(&["const answer = 1;"], false, made());
    assert!(opened.program.is_none());
    assert!(opened.heal.refusal.is_some());
}

/// Sentence 9's own-row half, on the declaration: the Grant the pack asks for itself holds its own entries and
/// moments, the seat's model call and the core's read, and nothing that deletes another pack's row or gives a Grant.
#[test]
fn the_packs_own_grant_holds_nothing_that_deletes_another_packs_row_or_gives_a_grant() {
    let d = declaration();
    let allowed: Vec<_> = [verbs::SEAT_DESCRIBE, verbs::SEAT_RUN, verbs::SEAT_NOTE, verbs::MOMENT_WAKE, verbs::MOMENT_GENERATE, verbs::MOMENT_REPLY, verbs::MOMENT_REST, READ].into_iter().chain(outside::MODEL_CALL_POWERS).collect();
    for power in &d.grant_asked.powers {
        assert!(allowed.contains(power), "{power} is not a power the pack needs");
        assert!(!power.as_str().starts_with("grant."), "{power} gives a Grant");
    }
    // Every write of the pack's own writes only `loop.*` rows: its effects are its own.
    assert!(d.effects.iter().all(|effect| effect.name.as_str().starts_with("loop.") && !effect.guarded));
}
