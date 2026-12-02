//! What the power to run before a verb does NOT give (the second reading of the run that built it): a rewrite.
//! Through a rooted vault in a temporary folder, by `open`, `call` and `tick` only, with the diary of
//! `hook_reach_tests`.

use super::hook_reach_tests::{READ, WRITE, hook, holds, home, installed_with, on, write};
use crate::g1::{at, call, done, refused};
use core_base::register::{Name, Refusal};
use core_pack::hooks::run_before;
use core_pack_api::{ActContext, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, HookAt, HookOutcome, HookPoint, OutcomeKind, Pin, VerbPattern, Version};
use core_rows::store::View;
use std::sync::Arc;

const EDITOR: Name = Name::new("editor");

/// A pack of one hook before the diary's write that may stop it or rewrite it, and that asks the narrower power alone.
fn editor() -> Declaration {
    let mut d = Declaration::new(EDITOR, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.grant_asked.powers = [run_before(&WRITE)].into_iter().collect();
    d.hooks = vec![hook("editor.improve", HookAt::Before(on(&[VerbPattern::Exact(WRITE)])), &[OutcomeKind::Continue, OutcomeKind::Skip, OutcomeKind::Rewrite])];
    d
}

/// The editor's body: an entry that holds "draft" is handed back rewritten (the same bytes: a rewrite all the same).
struct Editor;

impl CompiledBody for Editor {
    fn pin(&self) -> Pin {
        editor().pin()
    }
    fn call(&self, name: &Name, _: &ActContext, _: &dyn View, _: &[u8], _: &dyn CoreCalls) -> Result<Answer, Refusal> {
        Err(Refusal::new(Name::new("editor.no_verb"), format!("{name} is no verb of this pack")))
    }
    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(if holds(&point.args, b"draft") { vec![HookOutcome::Rewrite(point.args.clone())] } else { vec![HookOutcome::Continue] })
    }
}

/// The promise "the power to run before a verb is not the power to choose what the verb does": a pack that holds
/// it alone is run before the write and lets an entry pass; its rewrite of an entry refuses the act with the word
/// of a rewrite out of reach, and nothing of that write lands.
#[test]
fn a_hook_under_the_power_to_run_before_a_verb_may_pass_an_act_and_may_not_rewrite_it() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed_with(&dir, editor(), Arc::new(Editor));
    done(write(&mut gate, "plain", "plain", 2_000));
    let rewritten = refused(write(&mut gate, "rewritten", "a draft", 2_100));
    assert_eq!(rewritten.word, crate::words::HOOK_REWROTE_OUT_OF_REACH, "a rewrite needs the verb's own power: {rewritten}");
    let entries = done(call(&mut gate, "read", READ.as_str(), &(), home(), at(2_200))).0;
    assert!(holds(&entries, b"plain") && !holds(&entries, b"draft"), "the entry that passed landed, the rewritten one did not");
}
