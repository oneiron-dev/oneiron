//! A blocking hook is asked again after a later hook's rewrite (the second reading of the fan-out's third run of
//! the Gate's chain, MED 2, as the lead ruled it): through a rooted vault in a temporary folder, by `open`, `call`
//! and `tick`. The pack `mender` holds the power of the diary's write and declares three hooks before it, run in
//! this order: `mender.twist` and `mender.check`, which may stop the act, then `mender.reword`, which rewrites.

use super::hook_reach_tests::{READ, WRITE, hook, holds, home, installed_with, on, write};
use crate::g1::{at, call, done, refused};
use crate::Gate;
use core_base::register::{Name, Refusal};
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, HookAt, HookDecl, HookOutcome, HookPoint, OutcomeKind, Pin, VerbPattern, Version};
use core_rows::store::View;
use std::sync::Arc;

fn mender() -> Declaration {
    let mut d = Declaration::new(Name::new("mender"), Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.grant_asked.powers = [WRITE].into_iter().collect();
    let before = || HookAt::Before(on(&[VerbPattern::Exact(WRITE)]));
    // A higher priority runs first.
    d.hooks = vec![
        HookDecl { priority: 30, ..hook("mender.twist", before(), &[OutcomeKind::Continue, OutcomeKind::Skip, OutcomeKind::Rewrite]) },
        HookDecl { priority: 20, ..hook("mender.check", before(), &[OutcomeKind::Continue, OutcomeKind::Skip]) },
        HookDecl { priority: 10, ..hook("mender.reword", before(), &[OutcomeKind::Continue, OutcomeKind::Rewrite]) },
    ];
    d
}

struct Mender;

/// The input's frame with its text replaced.
fn reworded(args: &[u8], text: &str) -> Vec<HookOutcome> {
    let mut frame: ActInput = postcard::from_bytes(args).expect("the input's frame");
    frame.args = postcard::to_allocvec(&text.to_string()).expect("a text encodes");
    vec![HookOutcome::Rewrite(postcard::to_allocvec(&frame).expect("a frame encodes"))]
}

impl CompiledBody for Mender {
    fn pin(&self) -> Pin {
        mender().pin()
    }
    fn call(&self, name: &Name, _: &ActContext, _: &dyn View, _: &[u8], _: &dyn CoreCalls) -> Result<Answer, Refusal> {
        Err(Refusal::new(Name::new("mender.no_verb"), format!("{name} is no verb of this pack")))
    }
    fn hook(&self, hook: &Name, _: &ActContext, _: &dyn View, point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        let says = |word: &[u8]| holds(&point.args, word);
        Ok(match hook.as_str() {
            // The check that may stop: it forbids one word.
            "mender.check" if says(b"banned") => vec![HookOutcome::Skip { reason: "the check forbids it".into() }],
            // The rewriter, asked last: three words it changes into others.
            "mender.reword" if says(b"reword-a") => reworded(&point.args, "banned"),
            "mender.reword" if says(b"reword-b") => reworded(&point.args, "twist"),
            "mender.reword" if says(b"reword-c") => reworded(&point.args, "calm"),
            // A hook that may stop and also rewrites: it changes one word, which it first sees after the rewriter.
            "mender.twist" if says(b"twist") && !says(b"twisted") => reworded(&point.args, "twisted"),
            _ => vec![HookOutcome::Continue],
        })
    }
}

fn entries(gate: &mut Gate, ms: u64) -> Vec<u8> {
    done(call(gate, &format!("read at {ms}"), READ.as_str(), &(), home(), at(ms))).0
}

/// The promise "a blocking hook stops a send": the check passes the text as the caller sent it; a later hook
/// rewrites the text into one the check forbids. The check is asked again for the act as rewritten and stops it:
/// nothing lands. A rewrite the hooks that may stop still pass lands as rewritten. And the one more pass is no
/// loop: a hook that may stop and, asked again, rewrites once more, refuses the act with a word of its own.
#[test]
fn a_blocking_hook_that_passed_is_asked_again_after_a_later_hooks_rewrite_and_a_second_rewrite_refuses_the_act() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed_with(&dir, mender(), Arc::new(Mender));
    done(write(&mut gate, "plain", "plain", 2_000));
    done(write(&mut gate, "passes", "reword-c", 2_100));
    let after_two = entries(&mut gate, 2_200);
    assert!(holds(&after_two, b"plain") && holds(&after_two, b"calm") && !holds(&after_two, b"reword-c"), "a rewrite the check passes lands as rewritten");

    let stopped = refused(write(&mut gate, "stopped", "reword-a", 2_300));
    assert_eq!(stopped.word, super::words::SKIPPED_BY_HOOK, "the check, asked again for the rewritten text, stops the act: {stopped}");
    let twice = refused(write(&mut gate, "twice", "reword-b", 2_400));
    assert_eq!(twice.word, crate::words::HOOK_REWROTE_AGAIN, "a second rewrite in the one more pass refuses the act: {twice}");
    let after_all = entries(&mut gate, 2_500);
    for word in [&b"banned"[..], b"twist", b"reword-a", b"reword-b"] {
        assert!(!holds(&after_all, word), "nothing of a stopped act landed: {}", String::from_utf8_lossy(word));
    }
}
