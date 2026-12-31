//! Resident access, the lineage a campaign sees and graduation of the same skill to a verb.

use crate::gate::{
    get, hold_code, home, installed, list, run, save_args, skill_file, skill_file_at,
};
use core_grant::words::MISSING_POWER;
use core_pack_api::base::hex;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, Reach, roles};
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::store::RowKey;
use pack_skills::experiment_forms::{Made, MakeRequest};
use pack_skills::forms::{
    CallArgs, FilePart, FindArgs, ForkArgs, GetArgs, Got, ListArgs, LoadArgs, Moved, Resolved,
    SaveArgs, Saved, SkillFound, SkillSeen, SkillState, VersionArgs,
};
use pack_skills::{body, verbs};
use proofs_host::models::{BodyAlone, Rows, call_of_a_person, encode};
use proofs_host::{decode, refused};

#[test]
fn up1_skills_delegate_resident_finds_and_saves_without_admit_power() {
    let mut vault = installed();
    let resident = vault.let_in_agent("Resident", None);
    vault.give(
        Holder::person(resident.person),
        Some(roles::DELEGATE),
        &[],
        Reach::At(home()),
    );
    let key = Some(resident.key);
    let file = skill_file("triage-inbox", "Sort the plover mail first.");
    let saved: Saved = vault.owner(verbs::SAVE, &save_args(file), home());
    let find = FindArgs {
        words: "plover".into(),
        ..FindArgs::default()
    };
    let found: Vec<SkillFound> = vault.done_by(key, verbs::FIND, &find, home());
    assert_eq!(found[0].seen.skill, saved.skill);
    let args = GetArgs {
        skill: saved.skill,
        text: true,
    };
    let got: Got = vault.done_by(key, verbs::GET, &args, home());
    assert_eq!(got.seen, found[0].seen);
    let seen: Vec<SkillSeen> = vault.done_by(key, verbs::LIST, &ListArgs::default(), home());
    assert_eq!(seen, [got.seen]);
    let load = LoadArgs {
        run: run("morning"),
        skill: saved.skill,
        hash: saved.hash,
        whole: true,
    };
    let answer = vault.call_as(&resident.key, verbs::LOAD, &load, home());
    vault.done_or_confirmed(answer, &verbs::LOAD);
    let next = save_args(skill_file_at(
        "triage-inbox",
        "2",
        "Start with urgent mail.",
    ));
    let answer = vault.call_as(&resident.key, verbs::SAVE, &next, home());
    vault.done_or_confirmed(answer, &verbs::SAVE);
    let candidates = list(&mut vault, &[SkillState::Candidate]);
    let [candidate] = candidates.as_slice() else {
        panic!("expected the resident's candidate: {candidates:?}");
    };
    assert_eq!(candidate.version, "2");
    for (verb, skill) in [
        (verbs::ADMIT, candidate.skill),
        (verbs::REJECT, candidate.skill),
        (verbs::REVERT, saved.skill),
        (verbs::MARK_STALE, saved.skill),
    ] {
        let answer = vault.call_as(
            &resident.key,
            verb,
            &VersionArgs {
                skill,
                replaced_by: None,
            },
            home(),
        );
        assert_eq!(refused(answer).word, MISSING_POWER);
    }
}

#[test]
fn up1_skills_save_inherits_intent_and_preserves_lineage_for_training_cases() {
    let mut vault = installed();
    vault.never_ask_for_reversible_work();
    let author = vault.let_in_agent("Writer", Some(home()));
    let goal = vault.keep_record("Count notes daily.", home());
    let revision = vault
        .stored_rows()
        .into_iter()
        .find(|(k, _)| k == &goal)
        .unwrap()
        .1
        .version();
    vault.reopen();
    let link = format!(
        "intent: \"Daily report needs count.\"\ngoal_key: {}\ngoal_revision: {}\n",
        serde_json::to_string(&goal).unwrap(),
        revision.to_hex(),
    );
    let save = |vault: &mut proofs_host::Vault, version, extra| {
        let file = format!(
            "---\nname: count\ndescription: Count notes.\nversion: {version}\n{extra}---\nCount them.\n"
        );
        let saved: Saved = vault.done_by(Some(author.key), verbs::SAVE, &save_args(file), home());
        assert_eq!(saved.state, SkillState::Candidate);
        saved
    };
    let v1 = save(&mut vault, 1, link.as_str());
    assert!(!v1.inherited_intent);
    let first = get(&mut vault, v1.skill);
    assert_eq!(first.goal_key, Some(goal));
    assert_eq!(first.goal_revision, Some(revision));
    assert_eq!(first.continues, None);
    let admit = |vault: &mut proofs_host::Vault, skill| {
        let moved: Moved = vault.owner(
            verbs::ADMIT,
            &VersionArgs {
                skill,
                replaced_by: None,
            },
            home(),
        );
        assert_eq!(moved.state, SkillState::InUse);
    };
    admit(&mut vault, v1.skill);
    let v2 = save(&mut vault, 2, "");
    assert!(v2.inherited_intent);
    let second = get(&mut vault, v2.skill);
    assert_eq!(second.intent.as_deref(), Some("Daily report needs count."));
    assert_eq!(second.continues, Some(v1.skill));
    assert_eq!(second.seen.parent, None);
    admit(&mut vault, v2.skill);
    let v3 = save(&mut vault, 3, "intent: Weekly report needs count.\n");
    assert!(!v3.inherited_intent);
    let third = get(&mut vault, v3.skill);
    assert_eq!(third.intent.as_deref(), Some("Weekly report needs count."));
    assert_eq!(third.continues, Some(v2.skill));
    let fork = ForkArgs {
        parent: v3.skill,
        name: "count-by-folder".into(),
        version: "1".into(),
        file: None,
        files: None,
        also: None,
    };
    let branch: Saved = vault.done_by(Some(author.key), verbs::FORK, &fork, home());

    // Ask the training entry about these actual stored versions, with the campaign still
    // rooted at v1. The fork's line crosses both sorts of link.
    let skills = body();
    let cx = call_of_a_person(home(), vault.now(), Default::default());
    let rows = Rows(vault.stored_rows().into_iter().collect());
    let training = BodyAlone::new(&skills, cx, rows, []);
    for (parent, change) in [(&v2, &v3), (&v3, &branch)] {
        let key = RowKey::by_id(TABLE_ENTITY, change.skill);
        let request = MakeRequest {
            campaign: run("daily"),
            thing: RowKey::by_id(TABLE_ENTITY, v1.skill),
            parents: vec![hex::decode(&parent.hash).unwrap()],
            change: Some(key.clone()),
        };
        let answer = training
            .call(&verbs::TARGET_MAKE, encode(&request))
            .unwrap();
        let made: Made = decode(&answer.output);
        assert_eq!(made.version, key);
        assert_eq!(hex::encode(&made.hash), change.hash);
    }
}

#[test]
fn up1_skills_verb_tier_graduation_admit_revert_and_legacy_got_wire_compat() {
    let mut vault = installed();
    let file = |version, extra: &str, target: &str| {
        format!(
            "---\nname: count\nversion: {version}\ndescription: Count notes.\n{extra}\
             role: callable\ncall:\n  {target}\n  arguments: {{}}\n  returns: number\n---\nCount notes.\n"
        )
    };
    let original = SaveArgs {
        files: vec![FilePart {
            path: "run.js".into(),
            bytes: b"return 1;".to_vec(),
        }],
        ..save_args(file(
            1,
            "intent: Report the daily total.\n",
            "reference: run.js",
        ))
    };
    let reference: Saved = vault.owner(verbs::SAVE, &original, home());
    hold_code(&mut vault);
    let next = save_args(file(2, "", "verb: tally.count_notes"));
    let verb: Saved = vault.owner(verbs::SAVE, &next, home());
    assert_eq!(verb.state, SkillState::Candidate);
    assert!(verb.inherited_intent);
    let got = get(&mut vault, verb.skill);
    assert!(got.files.is_empty());
    assert_eq!(got.intent.as_deref(), Some("Report the daily total."));
    assert_eq!(got.continues, Some(reference.skill));
    let version = VersionArgs {
        skill: verb.skill,
        replaced_by: None,
    };
    let admitted: Moved = vault.owner(verbs::ADMIT, &version, home());
    assert_eq!(admitted.other, Some(reference.skill));
    let call = |saved: &Saved| CallArgs {
        skill: saved.skill,
        hash: saved.hash.clone(),
        arguments: "{}".into(),
    };
    let resolved: Resolved = vault.owner(verbs::CALL, &call(&verb), home());
    assert_eq!(resolved.verb, Some(Name::new("tally.count_notes")));
    let reverted: Moved = vault.owner(verbs::REVERT, &version, home());
    assert_eq!(reverted.state, SkillState::Candidate);
    assert_eq!(reverted.other, Some(reference.skill));
    let prior: Resolved = vault.owner(verbs::CALL, &call(&reference), home());
    assert_eq!(prior.verb, None);
    assert!(prior.script.contains("return 1;"));

    let kept = include_str!("../../../forms-skills/kept_bytes.tsv");
    for mark in ["Got, before `files`", "Got"] {
        let line = kept
            .lines()
            .find(|line| line.split('\t').next() == Some(mark))
            .unwrap();
        let mut columns = line.split('\t').skip(1);
        let bytes = hex::decode_vec(columns.next().unwrap()).unwrap();
        let legacy: Got = postcard::from_bytes(&bytes).expect(mark);
        let expected: Got = serde_json::from_str(columns.next().unwrap()).unwrap();
        assert_eq!(legacy, expected);
        assert_eq!(legacy.intent, None);
        assert_eq!(legacy.goal_key, None);
        assert_eq!(legacy.goal_revision, None);
        assert_eq!(legacy.continues, None);
    }
}
