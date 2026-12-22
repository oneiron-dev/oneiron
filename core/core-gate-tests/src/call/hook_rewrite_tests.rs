//! A blocking hook is asked again after a later hook's rewrite (the second reading of the fan-out's third run of
//! the Gate's chain, MED 2, as the lead ruled it): through a rooted vault in a temporary folder, by `open`, `call`
//! and `tick`. The pack `mender` holds the power of the diary's write and declares three hooks before it, run in
//! this order: `mender.twist` and `mender.check`, which may stop the act, then `mender.reword`, which rewrites.

use super::hook_reach_tests::{READ, WRITE, hook, home, on};
use crate::g1::{at, call, done};
use crate::Gate;
use core_base::register::{Name};
use core_pack_api::{BodyForm, Declaration, HookAt, HookDecl, OutcomeKind, VerbPattern, Version};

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

fn entries(gate: &mut Gate, ms: u64) -> Vec<u8> {
    done(call(gate, &format!("read at {ms}"), READ.as_str(), &(), home(), at(ms))).0
}
