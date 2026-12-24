//! What a cut's audit computed across the seal is kept from the two who could use it, the one who cut the cohort
//! and the writer of a candidate for its thing, unless the Owner grants `experiment.power.cases.audit`.

#[allow(dead_code)]
#[path = "experiment/set_up.rs"]
mod set_up;

use core_gate::core_body::part_a::memory::{STATE_CLAIM, StateClaimInput};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, Reach, powers};
use core_pack_api::rows::memory::{EntityId, Source, Stake, TABLE_CLAIM};
use core_pack_api::rows::scope::{Window, level};
use core_pack_api::rows::store::RowKey;
use pack_experiment_loop::forms::*;
use pack_experiment_loop::{body, declaration, verbs, words};
use proofs_host::openings::{Openings, at, opening_of, plain};
use proofs_host::{LetIn, Vault, decode, done};
use set_up::*;

/// A cohort of these sources, each a family of its own, cut by `who`.
fn cut(
    v: &mut Vault,
    who: Option<LetIn>,
    thing: &RowKey,
    purpose: CasePurpose,
    sources: &[&RowKey],
) -> CohortRef {
    let family = |source: &RowKey| Id::of(Purpose::new("experiment.audit_test"), &[&source.key]);
    let cases = sources
        .iter()
        .map(|source| CaseDraft {
            source: (*source).clone(),
            family: family(source),
            label: None,
        })
        .collect();
    let thing = thing.clone();
    let args = AuthorArgs {
        thing,
        purpose,
        cases,
    };
    let made: CohortState = v.done_by(who.map(|p| p.key), verbs::CASES_AUTHOR, &args, home());
    CohortRef {
        cohort: made.cohort,
    }
}

#[test]
fn owner_key_audit() {
    Openings::of(declaration(), body())
        .beside(
            proofs_test_client::declaration(),
            proofs_test_client::body(),
        )
        .ordinary(&[verbs::CASES_AUTHOR, powers::READ, powers::WORK], home())
        .verb_for(
            verbs::CASES_AUDIT,
            words::AUDIT_IS_THE_ASSESSORS,
            |v, n, who| {
                let thing = note(v, &format!("the skill {n}"), home());
                let source = note(v, &format!("the task {n}"), home());
                plain(&cut(v, who, &thing, CasePurpose::Development, &[&source]))
            },
        )
        .hold();
}

/// An assessor needs no opening. Whoever reads the audit is shown its counts, a case with no text among them, and, of the near copies, the pairs
/// whose two sources they read; `cases.get` shows neither to anyone.
#[test]
fn an_assessor_reads_the_counts_and_the_pairs_they_may_see_and_a_candidates_writer_nothing() {
    let mut bed = bed();
    let (thing, wren) = (bed.thing.clone(), bed.writer);
    let v = &mut bed.vault;
    let text = "summarise the meeting notes of the roadmap review for the whole team";
    let [here, there, copy] = [
        (format!("{text} now"), home()),
        (format!("{text} now"), elsewhere()),
        (format!("{text} today"), home()),
    ]
    .map(|(text, place)| note(v, &text, place));
    let sealed = cut(v, None, &thing, CasePurpose::HeldOut, &[&here, &there]);
    owner_confirming(v, verbs::CASES_SEAL, &sealed, home());
    let claim = StateClaimInput {
        kind: TABLE_CLAIM,
        subject: EntityId(wren.person.0),
        predicate: Name::new("bench.said"),
        value: "a claim, and no text of a case".into(),
        holds: Window::ALWAYS,
        source: Source::UserStated,
        stake: Stake::Ordinary,
        level: level::PRIVATE,
        written_from: Vec::new(),
        origin: b"claim".to_vec(),
    };
    let stated = v.owner_frame(STATE_CLAIM, at(home(), &claim), home());
    let no_text: RowKey = decode(&done(stated, &STATE_CLAIM).0);
    let probe = cut(
        v,
        None,
        &thing,
        CasePurpose::Development,
        &[&copy, &no_text],
    );
    let holder = Holder::person(wren.person);
    v.give(holder, None, &[verbs::CASES_AUDIT], Reach::Vault);

    let by_the_owner: CutAuditShown = v.owner(verbs::CASES_AUDIT, &probe, home());
    assert_eq!(by_the_owner.flags.len(), 2);
    let audit = |v: &mut Vault| v.call_as(&wren.key, verbs::CASES_AUDIT, &probe, home());
    let read = |v: &mut Vault| -> CutAuditShown { decode(&done(audit(v), &verbs::CASES_AUDIT).0) };
    let seen = read(v);
    let counted = (seen.audit.comparisons, seen.audit.flagged, seen.audit.gaps);
    assert_eq!((seen.audit, counted), (by_the_owner.audit, (2, 2, 1)));
    let [pair] = seen.flags.as_slice() else {
        panic!("one pair is hers to see: {:?}", seen.flags)
    };
    assert_eq!((&pair.member, &pair.other), (&copy, &here));
    let shown: CohortShown = v.owner(verbs::CASES_GET, &probe, home());
    assert_eq!((shown.audit.flagged, shown.flags.len()), (0, 0));

    let campaign = bed.open();
    bed.fork(campaign, INCUMBENT, "her change");
    let v = &mut bed.vault;
    // Without `experiment.power.cases.audit`, a candidate writer's `experiment.cases.audit` holds
    // for that act power and never reaches the body when denied (objective 46, d5f74465b).
    let unapproved = audit(v);
    v.deny_held_power(unapproved, &verbs::CASES_AUDIT);
    v.give(
        holder,
        None,
        &[opening_of(&verbs::CASES_AUDIT)],
        Reach::Vault,
    );
    assert_eq!(read(v), seen);
}
