//! Merge and split real versions and ask the experiment target about their stored lineage.

use crate::gate::{elsewhere, get, home, installed, run, save_args, skill_file};
use core_pack_api::base::hex;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::store::RowKey;
use pack_skills::experiment_forms::{CompareRequest, Made, MakeRequest};
use pack_skills::forms::{ForkArgs, Moved, SaveArgs, Saved, SkillState, VersionArgs};
use pack_skills::{SkillsBody, body, verbs, words};
use proofs_host::models::{BodyAlone, Rows, call_of_a_person, encode};
use proofs_host::{Vault, decode, refused};

fn fork(parent: &Saved, also: Option<&Saved>, name: &str) -> ForkArgs {
    ForkArgs {
        parent: parent.skill,
        name: name.into(),
        version: "1".into(),
        file: None,
        files: None,
        also: also.map(|one| one.skill),
    }
}

fn target<'a>(skills: &'a SkillsBody, vault: &mut Vault) -> BodyAlone<'a> {
    let cx = call_of_a_person(home(), vault.now(), Default::default());
    let rows = Rows(vault.stored_rows().into_iter().collect());
    BodyAlone::new(skills, cx, rows, [])
}

fn request(parent: &Saved, change: &Saved) -> MakeRequest {
    MakeRequest {
        campaign: run(&parent.hash),
        thing: RowKey::by_id(TABLE_ENTITY, parent.skill),
        parents: vec![hex::decode(&parent.hash).unwrap()],
        change: Some(RowKey::by_id(TABLE_ENTITY, change.skill)),
    }
}

fn assert_descends(training: &BodyAlone<'_>, parent: &Saved, change: &Saved) {
    let ask = request(parent, change);
    let answer = training.call(&verbs::TARGET_MAKE, encode(&ask)).unwrap();
    let made: Made = decode(&answer.output);
    assert_eq!(Some(made.version), ask.change);
    assert_eq!(hex::encode(&made.hash), change.hash);
}

#[test]
fn up7_two_parent_fork_descends_from_both_campaigns_and_archives_replaced_skill() {
    let mut vault = installed();
    let first = save_args(skill_file("urgent", "Sort urgent mail."));
    let second = save_args(skill_file("bills", "Sort bills."));
    let a: Saved = vault.owner(verbs::SAVE, &first, home());
    let b: Saved = vault.owner(verbs::SAVE, &second, home());
    let hidden: Saved = vault.owner(verbs::SAVE, &second, elsewhere());
    let merge = fork(&a, Some(&b), "inbox");
    for (id, word) in [
        (a.skill, words::INPUT_UNREADABLE),
        (hidden.skill, words::NO_SUCH_SKILL),
        (run("missing"), words::NO_SUCH_SKILL),
    ] {
        let invalid = ForkArgs {
            also: Some(id),
            ..merge.clone()
        };
        let answer = vault.owner_answer(verbs::FORK, &invalid, home());
        assert_eq!(refused(answer).word, word);
    }
    let merged: Saved = vault.owner(verbs::FORK, &merge, home());
    let got = get(&mut vault, merged.skill);
    assert_eq!(got.seen.parent, Some(a.skill));
    assert_eq!(got.also, Some(b.skill));
    assert_eq!(got.continues, None);
    assert_eq!(got.replaced_by, None);
    // The final None is explicit when the second parent is present.
    let prior = (
        &got.seen,
        &got.text,
        &got.files,
        &got.intent,
        &got.goal_key,
        got.goal_revision,
        got.continues,
    );
    assert_eq!(
        encode(&got),
        encode(&(prior, Some(b.skill), None::<String>))
    );

    let archive = |name: &str| VersionArgs {
        skill: b.skill,
        replaced_by: Some(name.into()),
    };
    for name in [" \t ", "\u{7}"] {
        let answer = vault.owner_answer(verbs::ARCHIVE, &archive(name), home());
        assert_eq!(refused(answer).word, words::INPUT_UNREADABLE);
    }
    for verb in [
        verbs::ADMIT,
        verbs::REJECT,
        verbs::REVERT,
        verbs::RESTORE,
        verbs::MARK_STALE,
    ] {
        let answer = vault.owner_answer(verb, &archive("inbox"), home());
        assert_eq!(refused(answer).word, words::INPUT_UNREADABLE);
    }
    let moved: Moved = vault.owner(verbs::ARCHIVE, &archive("  inbox  "), home());
    assert_eq!(moved.state, SkillState::Archived);
    let archived = get(&mut vault, b.skill);
    assert_eq!(archived.replaced_by.as_deref(), Some("inbox"));
    assert_eq!(archived.also, None);

    // Archiving one parent does not cut either campaign off from the merge.
    let skills = body();
    let training = target(&skills, &mut vault);
    for parent in [&a, &b] {
        assert_descends(&training, parent, &merged);
    }
    vault.reopen();
    let restore = VersionArgs {
        skill: b.skill,
        replaced_by: None,
    };
    let back: Moved = vault.owner(verbs::RESTORE, &restore, home());
    assert_eq!(back.state, b.state);
    assert_eq!(get(&mut vault, b.skill).replaced_by, None);
}

#[test]
fn up7_protected_second_parent_cannot_be_smuggled_into_campaign() {
    let mut vault = installed();
    let first = save_args(skill_file("urgent", "Sort urgent mail."));
    let second = SaveArgs {
        protected: true,
        ..save_args(skill_file("private", "Sort private mail."))
    };
    let a: Saved = vault.owner(verbs::SAVE, &first, home());
    let b: Saved = vault.owner(verbs::SAVE, &second, home());
    let merged: Saved = vault.owner(verbs::FORK, &fork(&a, Some(&b), "inbox"), home());
    let child: Saved = vault.owner(verbs::FORK, &fork(&merged, None, "daily"), home());
    let skills = body();
    let training = target(&skills, &mut vault);
    // Starting another campaign at the merge must not hide its protected ancestor either.
    for (root, change) in [(&a, &merged), (&merged, &child)] {
        let ask = request(root, change);
        let denial = training
            .call(&verbs::TARGET_MAKE, encode(&ask))
            .unwrap_err();
        assert_eq!(denial.word, words::PROTECTED);
        let compare = CompareRequest {
            thing: ask.thing,
            version: hex::decode(&change.hash).unwrap(),
        };
        let denial = training
            .call(&verbs::TARGET_COMPARE, encode(&compare))
            .unwrap_err();
        assert_eq!(denial.word, words::PROTECTED);
    }
}

#[test]
fn up7_split_creates_two_narrower_intent_forks_descending_from_parent() {
    let mut vault = installed();
    let file = |intent: &str| {
        format!("---\nname: inbox\ndescription: Sort mail.\nintent: {intent}\n---\nSort by date.\n")
    };
    let broad = save_args(file("Sort all mail."));
    let parent: Saved = vault.owner(verbs::SAVE, &broad, home());
    let branches = [
        ("bills", "Sort bills only."),
        ("news", "Sort newsletters only."),
    ]
    .map(|(name, intent)| {
        let args = ForkArgs {
            file: Some(file(intent)),
            ..fork(&parent, None, name)
        };
        let branch: Saved = vault.owner(verbs::FORK, &args, home());
        let got = get(&mut vault, branch.skill);
        assert_eq!(got.intent.as_deref(), Some(intent));
        assert_eq!(got.seen.parent, Some(parent.skill));
        assert_eq!(got.also, None);
        assert_eq!(got.continues, None);
        branch
    });
    let original = get(&mut vault, parent.skill);
    assert_eq!(original.intent.as_deref(), Some("Sort all mail."));
    let skills = body();
    let training = target(&skills, &mut vault);
    for branch in branches {
        assert_descends(&training, &parent, &branch);
    }
}
