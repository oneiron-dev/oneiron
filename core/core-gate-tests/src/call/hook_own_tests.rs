//! A pack of hooks that judges ANOTHER pack's verb (the packs' needs of the two policy packs: a hook's own
//! Settings, the power to run before a verb, a hook on a verb of a pack that is not in the build): through a
//! rooted vault in a temporary folder, by `open`, `call` and `tick` only, with the diary of `hook_reach_tests`.
//!
//! The pack `censor` declares a Setting of its own, the word no entry may hold. Of the diary it asks ONE power: to
//! run before the diary's write. It declares a hook before that write, which may stop it; a hook after it; and a
//! hook before the verb of a pack `courier` that nobody installed.

use super::hook_reach_tests::{WRITE, hook, on};
use core_base::register::{Name};
use core_decls::setting::{CompareRule, KeyDecl, Value};
use core_pack::hooks::run_before;
use core_pack_api::{BodyForm, Declaration, HookAt, HookDecl, OutcomeKind, VerbPattern, Version};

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
