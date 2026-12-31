use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_checkin::{
    Author, ChangeVerdict, Changer, Mode, ModeRow, RowChange, Subject, Whom, classes, effects,
    judge_row_change, mode_row_id, shipped_role_defaults, words,
};
use core_decls::grant::roles;
use core_grant::Reach;
use core_people::{PersonId, PersonKind};
use core_rows::scope::{Axis, Place};

const TEST_PURPOSE: Purpose = Purpose::new("test.checkin.power_not_writer_kind");

fn person(label: &str) -> PersonId {
    PersonId::of(&[label.as_bytes()])
}

fn project_place(label: &str) -> Place {
    Place {
        world: Id::of(TEST_PURPOSE, &[b"world"]),
        facet: Axis::Whole,
        relationship: Axis::Whole,
        project: Axis::One(Id::of(TEST_PURPOSE, &[label.as_bytes()])),
    }
}

fn mode_row(about: Subject, at: Reach, whom: Whom, mode: Mode, author: Author) -> ModeRow {
    let id = mode_row_id(&about, &at, &whom, &author);
    ModeRow {
        id,
        about,
        at,
        whom,
        mode,
        author,
    }
}

/// A member lacking the policy-holder power (`policy_holder: false`, `!is_owner`) gets
/// `ChangeVerdict::Asks(LOOSENING_OWN_ROW)` on `RowChange::Clear` and on `Author::Itself`
/// loosening, and `ChangeVerdict::Refused(NOT_A_POLICY_HOLDER)` on `Author::PolicyHolder`,
/// identically for `PersonKind::Human` and `PersonKind::Agent`.
#[test]
fn member_lacking_power_gets_identical_verdicts_for_human_and_agent() {
    let defaults = shipped_role_defaults();
    let send = Subject::Class(classes::OUTBOUND_SEND);
    let holder = person("existing-policy-holder");
    let existing = mode_row(
        send.clone(),
        Reach::Vault,
        Whom::Role(roles::MEMBER),
        Mode::AlwaysAsk,
        Author::PolicyHolder(holder),
    );

    let verdicts: Vec<(ChangeVerdict, ChangeVerdict, ChangeVerdict)> =
        [PersonKind::Human, PersonKind::Agent]
            .into_iter()
            .map(|kind| {
                let who = person("member");
                let changer = Changer {
                    person: who,
                    kind,
                    is_owner: false,
                    loosens_guard: false,
                    policy_holder: false,
                    parent_of: Vec::new(),
                };
                let clear = judge_row_change(
                    &RowChange::Clear(existing.id),
                    Some(&existing),
                    &changer,
                    &defaults,
                );
                assert!(
                    matches!(&clear, ChangeVerdict::Asks(r) if r.word == words::LOOSENING_OWN_ROW),
                    "clear without power asks for {kind:?}: {clear:?}",
                );

                let strict_own = mode_row(
                    send.clone(),
                    Reach::Vault,
                    Whom::Person(who),
                    Mode::AlwaysAsk,
                    Author::Itself(who),
                );
                let loose_own = mode_row(
                    send.clone(),
                    Reach::Vault,
                    Whom::Person(who),
                    Mode::NeverAsk,
                    Author::Itself(who),
                );
                let loosen_own = judge_row_change(
                    &RowChange::Put(loose_own),
                    Some(&strict_own),
                    &changer,
                    &defaults,
                );
                assert!(
                    matches!(
                        &loosen_own,
                        ChangeVerdict::Asks(r) if r.word == words::LOOSENING_OWN_ROW
                    ),
                    "loosening own row asks for {kind:?}: {loosen_own:?}",
                );

                let unauthorized_policy = mode_row(
                    send.clone(),
                    Reach::Vault,
                    Whom::Role(roles::MEMBER),
                    Mode::NeverAsk,
                    Author::PolicyHolder(who),
                );
                let as_policy_holder = judge_row_change(
                    &RowChange::Put(unauthorized_policy),
                    None,
                    &changer,
                    &defaults,
                );
                assert!(
                    matches!(
                        &as_policy_holder,
                        ChangeVerdict::Refused(r) if r.word == words::NOT_A_POLICY_HOLDER
                    ),
                    "Author::PolicyHolder without power refuses for {kind:?}: {as_policy_holder:?}",
                );

                (clear, loosen_own, as_policy_holder)
            })
            .collect();

    assert_eq!(verdicts[0], verdicts[1]);
}

/// A member holding the policy-holder power (`policy_holder: true`, `!is_owner`) lands both
/// loosening (`Author::PolicyHolder`) and clearing (`RowChange::Clear`), identically for
/// `PersonKind::Human` and `PersonKind::Agent`.
#[test]
fn policy_holder_lands_loosening_and_clear_for_human_and_agent_alike() {
    let defaults = shipped_role_defaults();
    let send = Subject::Class(classes::OUTBOUND_SEND);
    let prior_holder = person("prior-holder");

    for kind in [PersonKind::Human, PersonKind::Agent] {
        let who = person("holder");
        let changer = Changer {
            person: who,
            kind,
            is_owner: false,
            loosens_guard: false,
            policy_holder: true,
            parent_of: Vec::new(),
        };

        // Vault row looser than the shipped role default (MEMBER OUTBOUND_SEND is AlwaysAsk).
        let looser_than_default = mode_row(
            send.clone(),
            Reach::Vault,
            Whom::Role(roles::MEMBER),
            Mode::NeverAsk,
            Author::PolicyHolder(who),
        );
        assert_eq!(
            judge_row_change(
                &RowChange::Put(looser_than_default),
                None,
                &changer,
                &defaults,
            ),
            ChangeVerdict::Lands,
            "loosening below role default lands for policy holder {kind:?}",
        );

        // Replacing a stricter existing row with a looser mode.
        let strict = mode_row(
            send.clone(),
            Reach::Vault,
            Whom::Role(roles::MEMBER),
            Mode::AlwaysAsk,
            Author::PolicyHolder(who),
        );
        let relaxed = mode_row(
            send.clone(),
            Reach::Vault,
            Whom::Role(roles::MEMBER),
            Mode::AskWhenUnsure,
            Author::PolicyHolder(who),
        );
        assert_eq!(
            judge_row_change(&RowChange::Put(relaxed), Some(&strict), &changer, &defaults,),
            ChangeVerdict::Lands,
            "relaxing an existing row lands for policy holder {kind:?}",
        );

        // Clearing an existing non-OwnerLoosening row.
        for old_author in [
            Author::PolicyHolder(prior_holder),
            Author::Itself(prior_holder),
            Author::Parent(prior_holder),
            Author::StopAsking(prior_holder),
        ] {
            let existing = mode_row(
                send.clone(),
                Reach::Vault,
                Whom::Person(prior_holder),
                Mode::AlwaysAsk,
                old_author,
            );
            assert_eq!(
                judge_row_change(
                    &RowChange::Clear(existing.id),
                    Some(&existing),
                    &changer,
                    &defaults,
                ),
                ChangeVerdict::Lands,
                "clearing {old_author:?} lands for policy holder {kind:?}",
            );
        }

        // Guarded-effect floor still holds for non-owner policy holders of both kinds.
        let floor_break = mode_row(
            Subject::Effect(effects::ERASE),
            Reach::Vault,
            Whom::Everyone,
            Mode::NeverAsk,
            Author::PolicyHolder(who),
        );
        assert!(
            matches!(
                judge_row_change(&RowChange::Put(floor_break), None, &changer, &defaults),
                ChangeVerdict::Refused(r) if r.word == words::FLOOR_NOT_LOOSENED
            ),
            "guarded floor still holds for {kind:?}",
        );
    }
}

/// Exhaustive non-interference over the finite equivalence classes of `judge_row_change`:
/// flipping `changer.kind` between `PersonKind::Human` and `PersonKind::Agent` never alters
/// the `ChangeVerdict`, and `AGENT_LOOSENING_ASKS` is never emitted.
#[test]
fn judge_row_change_verdict_is_invariant_under_person_kind() {
    let defaults = shipped_role_defaults();
    let actor = person("actor");
    let other = person("other");
    let child = person("child");
    let project = project_place("p1");

    let subjects = [
        Subject::Class(classes::OUTBOUND_SEND),
        Subject::Class(classes::REVERSIBLE_WORK),
        Subject::Effect(effects::ERASE),
        Subject::Effect(effects::WORLD_WIDENING),
        Subject::Effect(Name::new("custom.unguarded")),
    ];
    let reaches = [Reach::Vault, Reach::At(project)];
    let whom_cases = [
        Whom::Everyone,
        Whom::Role(roles::MEMBER),
        Whom::Person(actor),
        Whom::Person(child),
    ];
    let modes = [Mode::NeverAsk, Mode::AskWhenUnsure, Mode::AlwaysAsk];
    let authors = [
        Author::OwnerLoosening(actor),
        Author::OwnerLoosening(other),
        Author::PolicyHolder(actor),
        Author::PolicyHolder(other),
        Author::Itself(actor),
        Author::Itself(other),
        Author::Parent(actor),
        Author::Parent(other),
        Author::StopAsking(actor),
        Author::StopAsking(other),
    ];

    let changers: Vec<(Changer, Changer)> = [false, true]
        .into_iter()
        .flat_map(|is_owner| {
            [false, true].into_iter().flat_map(move |loosens_guard| {
                [false, true].into_iter().flat_map(move |policy_holder| {
                    [Vec::new(), vec![child]].into_iter().map(move |parent_of| {
                        let human = Changer {
                            person: actor,
                            kind: PersonKind::Human,
                            is_owner,
                            loosens_guard,
                            policy_holder,
                            parent_of: parent_of.clone(),
                        };
                        let agent = Changer {
                            kind: PersonKind::Agent,
                            ..human.clone()
                        };
                        (human, agent)
                    })
                })
            })
        })
        .collect();

    let assert_kind_invariant = |change: &RowChange, replaced: Option<&ModeRow>| {
        for (human, agent) in &changers {
            let v_human = judge_row_change(change, replaced, human, &defaults);
            let v_agent = judge_row_change(change, replaced, agent, &defaults);
            assert_eq!(
                v_human, v_agent,
                "verdict differed by kind for {change:?} / {replaced:?} / {human:?}",
            );
            assert!(
                !matches!(
                    &v_agent,
                    ChangeVerdict::Asks(r) | ChangeVerdict::Refused(r)
                        if r.word == words::AGENT_LOOSENING_ASKS
                ),
                "AGENT_LOOSENING_ASKS must never be emitted: {v_agent:?}",
            );
        }
    };

    // Clear: absent row and every author variant.
    let sentinel = mode_row(
        Subject::Class(classes::OUTBOUND_SEND),
        Reach::Vault,
        Whom::Person(other),
        Mode::AlwaysAsk,
        Author::PolicyHolder(other),
    );
    assert_kind_invariant(&RowChange::Clear(sentinel.id), None);
    for &author in &authors {
        let old = mode_row(
            Subject::Class(classes::OUTBOUND_SEND),
            Reach::Vault,
            Whom::Person(child),
            Mode::AlwaysAsk,
            author,
        );
        assert_kind_invariant(&RowChange::Clear(old.id), Some(&old));
    }

    // Put: every equivalence class of (about, at, whom, author, mode, replaced).
    for about in &subjects {
        for at in &reaches {
            for whom in &whom_cases {
                for &author in &authors {
                    let id = mode_row_id(about, at, whom, &author);
                    let old_strict = ModeRow {
                        id,
                        about: about.clone(),
                        at: *at,
                        whom: whom.clone(),
                        mode: Mode::AlwaysAsk,
                        author,
                    };
                    let old_loose = ModeRow {
                        mode: Mode::NeverAsk,
                        ..old_strict.clone()
                    };
                    let replaced_cases =
                        [None, Some(&old_strict), Some(&old_loose), Some(&sentinel)];
                    for &mode in &modes {
                        let row = ModeRow {
                            mode,
                            ..old_strict.clone()
                        };
                        let change = RowChange::Put(row);
                        for replaced in replaced_cases {
                            assert_kind_invariant(&change, replaced);
                        }
                    }
                }
            }
        }
    }
}
