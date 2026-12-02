//! PK17, PK20, PK21, PK22 for the hooks at one point.
use super::{AtPoint, Notice, Owed, Stop, Taken};
use crate::build::{HookEntry, put_together};
use crate::declaration::{BodyForm, ContentHash, Declaration, HookAt, HookDecl, OutcomeKind, Phase, VerbPattern, VerbSelector, Version};
use crate::tests::mail;
use core_base::register::Name;
use core_pack_api::{HookEnd, HookOutcome};
use proptest::prelude::*;

fn n(s: &'static str) -> Name {
    Name::new(s)
}

fn hook(name: &'static str, phase: Phase, outcomes: &[OutcomeKind]) -> HookEntry {
    let on = VerbSelector { verbs: vec![VerbPattern::Under(n("mail"))], keys: vec![] };
    let at = match phase {
        Phase::Before => HookAt::Before(on),
        Phase::After => HookAt::After(on),
    };
    let decl = HookDecl { name: n(name), at, actors: vec![], priority: 0, outcomes: outcomes.to_vec() };
    HookEntry { owner: n("guard"), decl, tie: ContentHash::of(name.as_bytes()) }
}

#[test]
fn pk20_a_before_hooks_rewrite_or_skip_takes_effect_before_the_body_and_nothing_after_a_stop_changes_it() {
    use OutcomeKind::*;
    let rewrite = hook("guard.rewrite", Phase::Before, &[Rewrite, AddNote]);
    let skip = hook("guard.skip", Phase::Before, &[Skip]);
    let note = hook("guard.note", Phase::Before, &[AddNote]);
    let mut point = AtPoint::before(b"as sent".to_vec());
    assert_eq!(point.take(&rewrite, HookEnd::Returned(vec![HookOutcome::Rewrite(b"as rewritten".to_vec())])), Taken::Rewritten);
    assert_eq!(point.bytes, b"as rewritten", "the body is called with the rewritten input, judged again first");
    assert_eq!(point.take(&skip, HookEnd::Returned(vec![HookOutcome::Skip { reason: "kept out".into() }])), Taken::Stopped);
    assert_eq!(point.take(&note, HookEnd::Returned(vec![HookOutcome::AddNote("late".into())])), Taken::Stopped);
    assert_eq!(point.stop, Some(Stop::Skip { hook: n("guard.skip"), reason: "kept out".into() }));
    assert!(point.notices.is_empty(), "a hook after the stop is not heard");

    // A decision at a step its hook is not declared for, or an outcome its declaration does not name: the hook failed
    // and nothing it returned applies. A BLOCKING hook (it declares `Skip` or `Ask`) that fails stops the act: a
    // before-point does not go on unguarded. Any other fails open: a notice by its name, and the act goes on. It is
    // the rule the Gate's own loop before a verb runs by (`blocks`).
    let after = hook("guard.after", Phase::After, &[AddNote]);
    let mut point = AtPoint::before(b"as sent".to_vec());
    assert_eq!(point.take(&after, HookEnd::Returned(vec![HookOutcome::AddNote("wrong step".into())])), Taken::Same);
    assert_eq!((point.stop.clone(), point.notices.clone()), (None, vec![Notice::Failed { hook: n("guard.after") }]));
    assert_eq!(point.take(&note, HookEnd::Returned(vec![HookOutcome::Rewrite(b"undeclared".to_vec())])), Taken::Same);
    assert_eq!((point.bytes.as_slice(), point.stop.clone()), (&b"as sent"[..], None), "an undeclared rewrite rewrites nothing and stops nothing");
    for end in [HookEnd::Failed { why: "the guard's own words".into() }, HookEnd::Returned(vec![HookOutcome::Rewrite(b"undeclared".to_vec())])] {
        let mut point = AtPoint::before(b"as sent".to_vec());
        assert_eq!(point.take(&skip, end), Taken::Stopped);
        assert_eq!((point.stop, point.bytes.as_slice()), (Some(Stop::Failed { hook: n("guard.skip") }), &b"as sent"[..]));
    }
    assert!((super::blocks(&skip.decl), super::blocks(&note.decl), super::blocks(&rewrite.decl)) == (true, false, false));
    // A hook that could not start did not fail: the act goes on.
    let mut point = AtPoint::before(b"as sent".to_vec());
    assert_eq!(point.take(&skip, HookEnd::CouldNotStart { why: "no body here".into() }), Taken::Same);
    assert_eq!((point.stop, point.notices), (None, vec![Notice::CouldNotStart { hook: n("guard.skip") }]));
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]
    #[test]
    fn pk21_pk22_an_after_point_keeps_the_bodys_whole_result_and_reports_the_hooks_apart(
        result in proptest::collection::vec(any::<u8>(), 0..200_000),
        texts in proptest::collection::vec("[a-z ]{0,40}", 0..6),
    ) {
        use OutcomeKind::*;
        let speaker = hook("guard.speaker", Phase::After, &[AddNote, Annotate, Redact, Enqueue]);
        let mut point = AtPoint::after(result.clone());
        let mut outcomes: Vec<HookOutcome> = texts.iter().map(|t| HookOutcome::AddNote(t.clone())).collect();
        outcomes.push(HookOutcome::Annotate("sent".into()));
        outcomes.push(HookOutcome::Redact { fields: vec!["to".into()] });
        outcomes.push(HookOutcome::Enqueue { verb: n("mail.message.list"), input: result.clone() });
        prop_assert_eq!(point.take(&speaker, HookEnd::Returned(outcomes)), Taken::Same);
        // A rewrite at the after-step is a failure of that hook, a content-free notice; it rewrites nothing.
        prop_assert_eq!(point.take(&speaker, HookEnd::Returned(vec![HookOutcome::Rewrite(b"other".to_vec())])), Taken::Same);
        prop_assert_eq!(point.take(&speaker, HookEnd::Failed { why: "the hook's own words".into() }), Taken::Same);
        prop_assert_eq!(&point.bytes, &result);
        prop_assert!(point.stop.is_none());
        prop_assert_eq!(point.notices.len(), texts.len() + 4);
        prop_assert_eq!(&point.notices[texts.len() + 2..], &[Notice::Failed { hook: n("guard.speaker") }, Notice::Failed { hook: n("guard.speaker") }][..]);
        prop_assert_eq!(&point.owed, &vec![Owed::Enqueue { hook: n("guard.speaker"), verb: n("mail.message.list"), input: result.clone() }]);
    }
}

#[test]
fn pk17_a_pack_switched_off_takes_its_hooks_out_of_the_next_act_and_leaves_another_packs_hook_on_the_same_verb() {
    let mut audit = Declaration::new(n("audit"), Version::new(1, 0, 0));
    audit.body = BodyForm::Compiled;
    audit.hooks = vec![HookDecl {
        name: n("audit.sent"),
        at: HookAt::After(VerbSelector { verbs: vec![VerbPattern::Under(n("mail.message"))], keys: vec![] }),
        actors: vec![],
        priority: 5,
        outcomes: vec![OutcomeKind::AddNote],
    }];
    let core = crate::tests::core();
    let send = n("mail.message.send");
    let names = |t: &crate::Tables| t.hooks_on(&send, Phase::After).map(|h| h.decl.name.to_string()).collect::<Vec<_>>();
    let both = put_together(&core, &[mail(Version::new(1, 0, 0)), audit.clone()]).expect("a build");
    assert_eq!(names(&both), ["audit.sent", "mail.audit"], "higher priority first");
    let audit_off = put_together(&core, &[mail(Version::new(1, 0, 0))]).expect("a build");
    assert_eq!(names(&audit_off), ["mail.audit"], "the hook of the pack still on stays");
    assert_eq!(audit_off.hooks_on(&send, Phase::Before).count(), 0);
}
