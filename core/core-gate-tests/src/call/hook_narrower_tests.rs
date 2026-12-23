//! What the power to run before a verb does NOT give (the second reading of the run that built it): a rewrite.
//! Through a rooted vault in a temporary folder, by `open`, `call` and `tick` only, with the diary of
//! `hook_reach_tests`.

use super::hook_reach_tests::{hook, holds, on, home, installed_with};
use core_base::register::{Name, Refusal};
use core_pack::hooks::run_before;
use core_pack_api::{ActContext, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, HookAt, HookOutcome, HookPoint, OutcomeKind, Pin, VerbPattern, Version, ActInput};
use core_rows::store::{View, RowKey};
use crate::g1::{at, call, done, refused};
use crate::open::vault_place;
use core_base::fingerprint::{Id, Purpose};
use core_rows::scope::Place;
use std::sync::Arc;

const EDITOR: Name = Name::new("editor");
/// The diary verb that reads its place from its input frame, and its entry table, by their names.
const WRITE_AT: Name = Name::new("diary.write_at");
const ENTRY: Name = Name::new("diary.entry");
const P: Purpose = Purpose::new("test.gate.hook_narrower");

fn elsewhere() -> Place {
    Place::whole_world(Id::of(P, &[b"another world"]))
}

/// A pack of one hook before the diary's write that may stop it or rewrite it, and that asks the narrower power alone.
fn editor() -> Declaration {
    let mut d = Declaration::new(EDITOR, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.grant_asked.powers = [run_before(&WRITE_AT)].into_iter().collect();
    d.hooks = vec![hook("editor.improve", HookAt::Before(on(&[VerbPattern::Exact(WRITE_AT)])), &[OutcomeKind::Continue, OutcomeKind::Skip, OutcomeKind::Rewrite])];
    d
}

/// The editor's body: an entry that holds "steered" is handed back rewritten to another world.
struct Editor;

impl CompiledBody for Editor {
    fn pin(&self) -> Pin {
        editor().pin()
    }
    fn call(&self, name: &Name, _: &ActContext, _: &dyn View, _: &[u8], _: &dyn CoreCalls) -> Result<Answer, Refusal> {
        Err(Refusal::new(Name::new("editor.no_verb"), format!("{name} is no verb of this pack")))
    }
    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        if !holds(&point.args, b"steered") {
            return Ok(vec![HookOutcome::Continue]);
        }
        let mut frame: ActInput = postcard::from_bytes(&point.args).expect("the input's frame");
        frame.place = Some(elsewhere());
        Ok(vec![HookOutcome::Rewrite(postcard::to_allocvec(&frame).expect("a frame encodes"))])
    }
}

// Guards against a hook rewriting another pack's act without the verb's own power at its place.
#[test]
fn a_hook_under_the_power_to_run_before_a_verb_may_pass_an_act_and_may_not_rewrite_it() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed_with(&dir, editor(), Arc::new(Editor));
    let give = core_grant::fold::Give {
        holder: core_decls::grant::pack_holder(&EDITOR),
        role: None,
        powers: [WRITE_AT].into_iter().collect(),
        reach: core_grant::Reach::At(elsewhere()),
        kind: core_grant::GrantKind::Ordinary,
        line_maxima: Default::default(),
        widens: None,
    };
    done(call(&mut gate, "give editor elsewhere", "grant.give", &give, vault_place(), at(1_500)));
    done(call(&mut gate, "plain", WRITE_AT.as_str(), &"plain entry".to_string(), home(), at(2_000)));
    assert!(gate.store.snapshot().get(&RowKey::new(ENTRY, b"plain entry".to_vec())).is_some(), "the entry that passed landed");
    let rewritten = refused(call(&mut gate, "steered", WRITE_AT.as_str(), &"steered entry".to_string(), home(), at(2_100)));
    assert_eq!(rewritten.word, crate::words::HOOK_REWROTE_OUT_OF_REACH, "a rewrite needs the verb's own power: {rewritten}");
    assert!(gate.store.snapshot().get(&RowKey::new(ENTRY, b"steered entry".to_vec())).is_none(), "the rewritten entry landed nowhere");
}
