//! What the power to run before a verb does NOT give (the second reading of the run that built it): a rewrite.
//! Through a rooted vault in a temporary folder, by `open`, `call` and `tick` only, with the diary of
//! `hook_reach_tests`.

use super::hook_reach_tests::{WRITE, hook, holds, on};
use core_base::register::{Name, Refusal};
use core_pack::hooks::run_before;
use core_pack_api::{ActContext, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, HookAt, HookOutcome, HookPoint, OutcomeKind, Pin, VerbPattern, Version};
use core_rows::store::View;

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
