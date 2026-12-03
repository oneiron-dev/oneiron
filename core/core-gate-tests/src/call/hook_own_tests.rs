//! A pack of hooks that judges ANOTHER pack's verb (the packs' needs of the two policy packs: a hook's own
//! Settings, the power to run before a verb, a hook on a verb of a pack that is not in the build): through a
//! rooted vault in a temporary folder, by `open`, `call` and `tick` only, with the diary of `hook_reach_tests`.
//!
//! The pack `censor` declares a Setting of its own, the word no entry may hold. Of the diary it asks ONE power: to
//! run before the diary's write. It declares a hook before that write, which may stop it; a hook after it; and a
//! hook before the verb of a pack `courier` that nobody installed.

use super::hook_reach_tests::{READ, WRITE, hook, holds, home, installed_with, on, write};
use crate::g1::{at, call, done, refused};
use core_base::register::{Name, Refusal};
use core_decls::setting::{CompareRule, KeyDecl, Value};
use core_pack::hooks::run_before;
use core_pack_api::{ActContext, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, HookAt, HookDecl, HookOutcome, HookPoint, OutcomeKind, Pin, VerbPattern, Version};
use core_rows::store::View;
use std::sync::{Arc, Mutex};

const CENSOR: Name = Name::new("censor");
/// The censor's own Setting: the word no entry of the diary may hold.
const FORBIDDEN: Name = Name::new("censor.forbidden");
/// A verb of a pack that is not in the build.
const COURIER_SEND: Name = Name::new("courier.send");

fn censor() -> Declaration {
    let mut d = Declaration::new(CENSOR, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.keys = vec![KeyDecl::new(FORBIDDEN, Value::Text("contraband".into()), Value::Text("contraband".into()), CompareRule::NotComparable)];
    // The narrower power, for each verb it stands before. Not the power of the diary's write.
    d.grant_asked.powers = [run_before(&WRITE), run_before(&COURIER_SEND)].into_iter().collect();
    let stops = [OutcomeKind::Continue, OutcomeKind::Skip];
    d.hooks = vec![
        hook("censor.check", HookAt::Before(on(&[VerbPattern::Exact(WRITE)])), &stops),
        hook("censor.listen", HookAt::After(on(&[VerbPattern::Exact(WRITE)])), &[OutcomeKind::Continue]),
        HookDecl { priority: 5, ..hook("censor.check_courier", HookAt::Before(on(&[VerbPattern::Exact(COURIER_SEND)])), &stops) },
    ];
    d
}

/// The censor's body: it keeps the name of every hook it was run as, and stops a write that holds the word its
/// OWN Setting forbids. With no value of that Setting in its context it stops nothing.
struct Censor(Arc<Mutex<Vec<String>>>);

impl CompiledBody for Censor {
    fn pin(&self) -> Pin {
        censor().pin()
    }
    fn call(&self, name: &Name, _: &ActContext, _: &dyn View, _: &[u8], _: &dyn CoreCalls) -> Result<Answer, Refusal> {
        Err(Refusal::new(Name::new("censor.no_verb"), format!("{name} is no verb of this pack")))
    }
    fn hook(&self, hook: &Name, cx: &ActContext, _: &dyn View, point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        self.0.lock().expect("the cell").push(hook.as_str().to_string());
        Ok(match cx.settings.get(&FORBIDDEN) {
            Some(Value::Text(word)) if holds(&point.args, word.as_bytes()) => vec![HookOutcome::Skip { reason: format!("the censor forbids {word}") }],
            _ => vec![HookOutcome::Continue],
        })
    }
}

/// Three promises of a hook before another pack's verb, at one door.
/// - It installs with a hook on a verb of a pack that is not in the build, and that hook stays idle.
/// - It is run under the power to run before the verb alone: the pack's own Grant holds no power of the diary's,
///   and its hook AFTER the write, which would be handed the write's result, is not run under that power.
/// - It is handed the Settings of ITS OWN pack's keys: the word its Setting forbids stops the write, and nothing of
///   the stopped write lands; an entry without the word lands.
#[test]
fn a_hook_before_another_packs_verb_runs_under_the_power_to_run_before_it_and_reads_its_own_packs_settings() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let ran = Arc::new(Mutex::new(Vec::new()));
    let mut gate = installed_with(&dir, censor(), Arc::new(Censor(ran.clone())));
    let own: Vec<Name> = gate.folded.grant.standing_of(&crate::judge::pack_holder(&CENSOR)).iter().flat_map(|grant| grant.powers.iter().cloned()).collect();
    assert_eq!(own, vec![run_before(&COURIER_SEND), run_before(&WRITE)], "the pack's own Grant: the two powers to run before a verb, and no power of the diary's");

    done(write(&mut gate, "plain", "plain", 2_000));
    let stopped = refused(write(&mut gate, "stopped", "contraband", 2_100));
    assert_eq!(stopped.word, super::words::SKIPPED_BY_HOOK, "the hook read its own pack's Setting and stopped the write: {stopped}");
    let entries = done(call(&mut gate, "read", READ.as_str(), &(), home(), at(2_200))).0;
    assert!(holds(&entries, b"plain") && !holds(&entries, b"contraband"), "the entry without the word landed, the stopped one did not");
    let ran = ran.lock().expect("the cell").clone();
    assert_eq!(ran, vec!["censor.check", "censor.check"], "the hook before the write ran for each write; the hook after it and the hook on the absent pack's verb never ran");
}
