//! Parent links, concurrent heads and campaign eligibility.

use super::other_packs::{HUB_TAKE_SKILL, package, with_hub};
use crate::gate::{
    add_numbers, admit, call, elsewhere, fork, get, hold_code, home, installed, key, run,
    save_args, skill_file, skill_file_at, version,
};
use core_pack_api::base::{fingerprint::Id, hex};
use core_pack_api::rows::{memory::TABLE_ENTITY, store::RowKey};
use pack_skills::experiment_forms::{CompareRequest, Made, MakeRequest, Ran, RunRequest};
use pack_skills::forms::*;
use pack_skills::{SkillsBody, body, verbs, words};
use proofs_host::models::{BodyAlone, Rows, call_of_a_person, encode};
use proofs_host::{Vault, decode, refused};

pub(super) fn target<'a>(skills: &'a SkillsBody, vault: &mut Vault) -> BodyAlone<'a> {
    let cx = call_of_a_person(home(), vault.now(), Default::default());
    let rows = Rows(vault.stored_rows().into_iter().collect());
    BodyAlone::new(skills, cx, rows, [])
}

fn request(root: &Saved, parent: &Saved, change: &Saved) -> MakeRequest {
    MakeRequest {
        campaign: run(&root.hash),
        thing: key(root),
        parents: vec![hex::decode(&parent.hash).unwrap()],
        change: Some(key(change)),
    }
}

fn descends(training: &BodyAlone<'_>, ask: &MakeRequest, change: &Saved) {
    let answer = training.call(&verbs::TARGET_MAKE, encode(ask)).unwrap();
    let made: Made = decode(&answer.output);
    assert_eq!(made.version, key(change));
    assert_eq!(hex::encode(&made.hash), change.hash);
}

pub(super) fn lineage(training: &BodyAlone<'_>, root: &Saved, parent: &Saved, change: &Saved) {
    descends(training, &request(root, parent, change), change)
}

#[test]
fn when_two_machines_each_admitted_another_candidate_the_version_both_saw_stays_in_use_and_both_newcomers_are_candidates()
 {
    use core_pack_api::decls::grant::{Holder, Reach};
    let mut here = installed();
    let writer = here.let_in("Writer", Some(home()));
    here.give(
        Holder::person(writer.person),
        None,
        &[verbs::ADMIT],
        Reach::At(home()),
    );
    let writer = Some(writer.key);
    let [shared, alone] = ["triage-inbox", "sort-piles"].map(|name| {
        let args = save_args(skill_file(name, "Sort the mail."));
        let saved: Saved = here.owner(verbs::SAVE, &args, home());
        assert_eq!(saved.state, SkillState::InUse);
        saved.skill
    });
    hold_code(&mut here);
    let mut there = here.pair_a_second_machine();
    here.give_a_full_copy(&mut there);
    there.reopen();
    let lookup = |vault: &mut Vault, skill| {
        let got: Got = vault.done_by(writer, verbs::GET, &GetArgs { skill, text: false }, home());
        assert_eq!(got.seen.skill, skill);
        got.seen.state
    };
    let mut rivals = Vec::new();
    for (vault, label) in [(&mut here, "2.0.0"), (&mut there, "3.0.0")] {
        for name in ["triage-inbox", "plain-advice"] {
            let mut args = save_args(skill_file_at(name, label, "Sort the mail."));
            args.files.push(FilePart {
                path: "scripts/sort.sh".into(),
                bytes: b"sort\n".to_vec(),
            });
            let saved: Saved = vault.done_by(writer, verbs::SAVE, &args, home());
            assert_eq!(saved.state, SkillState::Candidate);
            let moved: Moved = vault.done_by(writer, verbs::ADMIT, &version(saved.skill), home());
            assert_eq!(moved.state, SkillState::InUse);
            rivals.push(saved.skill);
        }
        assert_eq!(lookup(vault, shared), SkillState::Replaced);
    }
    here.exchange_with(&mut there);
    for vault in [&mut here, &mut there] {
        for (ids, state) in [
            (&[shared, alone][..], SkillState::InUse),
            (&rivals[..], SkillState::Candidate),
        ] {
            for &skill in ids {
                assert_eq!(lookup(vault, skill), state);
            }
            let list = if state == SkillState::InUse {
                ListArgs::default()
            } else {
                ListArgs {
                    states: vec![state],
                    ..Default::default()
                }
            };
            let seen: Vec<SkillSeen> = vault.done_by(writer, verbs::LIST, &list, home());
            assert_eq!(seen.len(), ids.len());
            assert!(ids.iter().all(|id| {
                seen.iter()
                    .any(|one| one.skill == *id && one.state == state)
            }));
        }
    }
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
    let child: Saved = vault.owner(verbs::FORK, &fork(&merged, None, "daily"), home());
    let skills = body();
    let training = target(&skills, &mut vault);
    for root in [&a, &b] {
        lineage(&training, root, root, &merged);
        lineage(&training, root, &merged, &child);
    }
    let mut ask = request(&a, &a, &child);
    ask.parents.push(hex::decode(&merged.hash).unwrap());
    descends(&training, &ask, &child);
    for (root, parent, change, word) in [
        (&a, &a, None, words::NOT_A_FORK),
        (&a, &a, Some(key(&a)), words::NOT_A_FORK),
        (&a, &a, Some(key(&child)), words::NOT_A_FORK),
        (&a, &b, Some(key(&b)), words::NO_SUCH_SKILL),
        (
            &a,
            &a,
            Some(RowKey::by_id(TABLE_ENTITY, run("missing"))),
            words::NO_SUCH_SKILL,
        ),
        (&merged, &a, Some(key(&a)), words::NO_SUCH_SKILL),
    ] {
        let ask = MakeRequest {
            change,
            ..request(root, parent, &child)
        };
        let denial = training
            .call(&verbs::TARGET_MAKE, encode(&ask))
            .unwrap_err();
        assert_eq!(denial.word, word);
    }
    let unrelated = CompareRequest {
        thing: key(&a),
        version: hex::decode(&b.hash).unwrap(),
    };
    let denial = training
        .call(&verbs::TARGET_COMPARE, encode(&unrelated))
        .unwrap_err();
    assert_eq!(denial.word, words::NO_SUCH_SKILL);
    vault.reopen();
    let back: Moved = vault.owner(verbs::RESTORE, &version(b.skill), home());
    assert_eq!(back.state, b.state);
    assert_eq!(get(&mut vault, b.skill).replaced_by, None);
}

fn protected(training: &BodyAlone<'_>, root: &Saved, parent: &Saved, change: &Saved) {
    let ask = request(root, parent, change);
    let compare = CompareRequest {
        thing: key(root),
        version: hex::decode(&change.hash).unwrap(),
    };
    for (verb, input) in [
        (verbs::TARGET_MAKE, encode(&ask)),
        (verbs::TARGET_COMPARE, encode(&compare)),
    ] {
        assert_eq!(
            training.call(&verb, input).unwrap_err().word,
            words::PROTECTED
        );
    }
}

#[test]
fn a_protected_branch_excludes_the_entire_lineage_even_when_marked_later() {
    let mut vault = installed();
    let save = |v: &mut Vault, name, protected| -> Saved {
        let label = if protected { "1.0.1" } else { "1.0.0" };
        let mut args = save_args(skill_file_at(name, label, "Sort private mail."));
        args.protected = protected;
        v.owner(verbs::SAVE, &args, home())
    };
    let a = save(&mut vault, "urgent", false);
    let b = save(&mut vault, "private", true);
    let merge: Saved = vault.owner(verbs::FORK, &fork(&a, Some(&b), "inbox"), home());
    let reverse: Saved = vault.owner(verbs::FORK, &fork(&b, Some(&a), "reverse"), home());
    let child: Saved = vault.owner(verbs::FORK, &fork(&merge, None, "daily"), home());
    for one in [&merge, &reverse] {
        assert!(get(&mut vault, one.skill).seen.protected);
    }
    let trial = RecordOutputArgs {
        campaign: run("identity"),
        skill: b.skill,
        case: vault.keep_record("letter", home()),
        output: vault.keep_record("signature", home()),
        measures: Vec::new(),
    };
    let _: OutputRecorded = vault.owner(verbs::RECORD_OUTPUT, &trial, home());
    let request = RunRequest {
        campaign: trial.campaign,
        thing: key(&b),
        version: hex::decode(&b.hash).unwrap(),
        case: trial.case,
    };
    let skills = body();
    let training = target(&skills, &mut vault);
    let denial = training
        .call(&verbs::TARGET_RUN, encode(&request))
        .unwrap_err();
    assert_eq!(denial.word, words::PROTECTED);
    for (root, parent, change) in [
        (&a, &a, &merge),
        (&merge, &merge, &child),
        (&a, &merge, &child),
    ] {
        protected(&training, root, parent, change);
    }
    vault.reopen();
    vault.erase(&key(&b), home());
    assert!(get(&mut vault, merge.skill).seen.protected);

    let open = save(&mut vault, "open", false);
    let before: Saved = vault.owner(verbs::FORK, &fork(&a, Some(&open), "before"), home());
    assert!(!get(&mut vault, before.skill).seen.protected);
    save(&mut vault, "open", true);
    assert!(get(&mut vault, open.skill).seen.protected);
    let after: Saved = vault.owner(verbs::FORK, &fork(&a, Some(&open), "after"), home());
    assert!(get(&mut vault, after.skill).seen.protected);
    let training = target(&skills, &mut vault);
    for change in [&merge, &before, &after] {
        protected(&training, &a, &a, change);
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
        lineage(&training, &parent, &parent, &branch);
    }
}

#[test]
fn up7_fix_hold_merged_callable_inherits_foreign_tier_in_either_parent_order() {
    let mut vault = with_hub(body());

    // Take a hub skill through `verbs::TAKE_FETCHED` (`Origin::FromHub`).
    let fetched = package("hub-math", "Hub math helper.", "1.0.0");
    let taken: Taken = vault.owner(HUB_TAKE_SKILL, &fetched, home());
    assert_eq!(
        get(&mut vault, taken.version).seen.origin,
        Origin::FromHub {
            hub_ref: "quill:skills/hub-math".into(),
        }
    );

    // Create a local skill and hold code so every merged callable is explicitly admitted.
    let local: Saved = vault.owner(
        verbs::SAVE,
        &save_args(skill_file("local-math", "Local math helper.")),
        home(),
    );
    assert_eq!(get(&mut vault, local.skill).seen.origin, Origin::Written);
    hold_code(&mut vault);

    let merge = |v: &mut Vault, parent: Id, also: Id, name: &str, tier| {
        let add = add_numbers(name);
        let args = ForkArgs {
            parent,
            also: Some(also),
            name: name.into(),
            version: "1.0.0".into(),
            file: Some(add.file),
            files: Some(add.files),
        };
        let saved: Saved = v.owner(verbs::FORK, &args, home());
        admit(v, &saved);
        assert_eq!(get(v, saved.skill).seen.origin, Origin::Written);
        let args = call(&saved, r#"{"a":1,"b":2}"#);
        let resolved: Resolved = v.owner(verbs::CALL, &args, home());
        assert_eq!(resolved.tier, tier);
        args
    };
    let foreign = [
        (local.skill, taken.version, "merge-local-hub"),
        (taken.version, local.skill, "merge-hub-local"),
    ]
    .map(|(parent, also, name)| merge(&mut vault, parent, also, name, Tier::Foreign));
    let root: Saved = vault.owner(
        verbs::SAVE,
        &save_args(skill_file("diamond-root", "Shared local root.")),
        home(),
    );
    let a: Saved = vault.owner(verbs::FORK, &fork(&root, None, "diamond-a"), home());
    let b: Saved = vault.owner(verbs::FORK, &fork(&root, None, "diamond-b"), home());
    let diamond = merge(
        &mut vault,
        a.skill,
        b.skill,
        "diamond-callable",
        Tier::Native,
    );
    vault.erase(&key(&b), home());
    let denial = refused(vault.owner_answer(verbs::CALL, &diamond, home()));
    assert_eq!(denial.word, words::NOT_CALLABLE);
    vault.erase(&RowKey::by_id(TABLE_ENTITY, taken.version), home());
    for args in foreign {
        assert_eq!(
            refused(vault.owner_answer(verbs::CALL, &args, home())).word,
            words::NOT_CALLABLE
        );
    }
}

#[test]
fn an_identical_hash_in_an_unrelated_line_with_missing_ancestors_cannot_steal_a_trial() {
    let mut vault = installed();
    let project = vault.start_project("local", home().world);
    let campaign = run("counting");
    let case = vault.keep_record("How many?", home());
    let lines = [home(), project].map(|at| {
        let [old, root, next] = ["1", "2", "3"].map(|v| -> Saved {
            vault.owner(
                verbs::SAVE,
                &save_args(skill_file_at("count", v, "Count mail.")),
                at,
            )
        });
        let outputs = [&root, &next].map(|saved| {
            let output = vault.keep_record("three", at);
            let trial = RecordOutputArgs {
                campaign,
                skill: saved.skill,
                case: case.clone(),
                output: output.clone(),
                measures: vec![],
            };
            let _: OutputRecorded = vault.owner(verbs::RECORD_OUTPUT, &trial, at);
            output
        });
        (old, root, next, outputs)
    });
    assert_ne!(lines[0].1.skill, lines[1].1.skill);
    assert_ne!(lines[0].2.skill, lines[1].2.skill);
    assert_eq!(lines[0].2.hash, lines[1].2.hash);
    assert_ne!(lines[0].3, lines[1].3);
    let skills = body();
    let mut training = target(&skills, &mut vault);
    training.cx.place = project;
    for (old, _, _, _) in &lines {
        training.rows.0.remove(&key(old)).unwrap();
    }
    for (_, root, next, outputs) in &lines {
        lineage(&training, root, root, next);
        for (version, expected) in [root, next].into_iter().zip(outputs) {
            let ask = RunRequest {
                campaign,
                case: case.clone(),
                thing: key(root),
                version: hex::decode(&version.hash).unwrap(),
            };
            let answer = training.call(&verbs::TARGET_RUN, encode(&ask)).unwrap();
            assert_eq!(decode::<Ran>(&answer.output).output, *expected);
        }
    }
}
