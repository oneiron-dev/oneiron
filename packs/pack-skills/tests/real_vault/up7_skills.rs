//! Merge and split real versions and ask the experiment target about their stored lineage.

use crate::gate::{
    elsewhere, get, hold_code, home, installed, run, save_args, skill_file, skill_file_at,
};
use core_pack_api::base::hex;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::store::{RowKey, View};
use core_pack_api::{
    ActContext, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome,
    HookPoint, Pin, PortCall, PortDecl, PortOperation, Reach, Undo, VerbDecl, Version, read_input,
};
use pack_skills::experiment_forms::{CompareRequest, Made, MakeRequest};
use pack_skills::forms::{
    CallArgs, ExpectedPackage, Fetched, FilePart, ForkArgs, HubTrust, Moved, Origin, Resolved,
    SaveArgs, Saved, SkillState, Taken, Tier, VersionArgs,
};
use pack_skills::{
    HUB_TAKER, HUB_TAKER_TAKE, PACK, SkillsBody, body, declaration, kinds, verbs, words,
};
use proofs_host::models::{BodyAlone, Rows, call_of_a_person, encode};
use proofs_host::{Build, Vault, decode, refused};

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

const TEST_HUB: Name = Name::new("hubs");
const HUB_TAKE_SKILL: Name = Name::new("hubs.take_skill");
const HUB_ROWS: Name = Name::new("hubs.rows");

fn hub_decl() -> Declaration {
    use pack_skills::forms::names as form;
    let mut d = Declaration::new(TEST_HUB, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.effects = vec![EffectDecl {
        name: HUB_ROWS,
        guarded: false,
    }];
    let op = PortOperation::new(HUB_TAKER_TAKE, Reach::Inside, form::FETCHED, form::TAKEN);
    let port = PortDecl::new(HUB_TAKER, form::FETCHED, form::TAKEN).with(op);
    d.ports_offered = vec![port];
    let take = VerbDecl::write(
        HUB_TAKE_SKILL,
        form::FETCHED,
        form::TAKEN,
        classes::REVERSIBLE_WORK,
        Undo::Unstated,
        &[HUB_ROWS],
    )
    .calling(HUB_TAKER, HUB_TAKER_TAKE);
    d.verbs = vec![take];
    d
}

struct HubBody(Declaration);

impl CompiledBody for HubBody {
    fn pin(&self) -> Pin {
        self.0.pin()
    }
    fn call(
        &self,
        _name: &Name,
        cx: &ActContext,
        _view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let fetched = read_input(&self.0.verbs[0], &cx.place, input)?.args;
        let call = PortCall::new(HUB_TAKER, HUB_TAKER_TAKE).filled_by(PACK);
        let bytes = core.call_port(&call, &fetched, None).answered()?;
        Ok(Answer {
            output: bytes,
            ..Answer::default()
        })
    }
    fn hook(
        &self,
        _hook: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        _point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

fn installed_with_hub() -> Vault {
    let hub = hub_decl();
    let mut vault = Vault::open(
        Build::default()
            .with_pack(declaration(), body())
            .with_pack(hub.clone(), HubBody(hub.clone())),
    );
    vault.install(&declaration());
    vault.install(&hub);
    vault
}

#[test]
fn up7_fix_hold_merged_callable_inherits_foreign_tier_in_either_parent_order() {
    let mut vault = installed_with_hub();

    // Take a hub skill through `verbs::TAKE_FETCHED` (`Origin::FromHub`).
    let hub_md = concat!(
        "---\n",
        "name: hub-math\n",
        "description: Hub math helper.\n",
        "version: 1.0.0\n",
        "---\n",
        "# Hub math\n",
        "Add numbers.\n",
    );
    let fetched = Fetched {
        kind: kinds::SKILL,
        bytes: hub_md.as_bytes().to_vec(),
        files: Vec::new(),
        content_hash: "a".repeat(64),
        hub_ref: "quill:skills/hub-math".into(),
        trust: HubTrust::Community,
        scan: None,
        advisory_ids: Vec::new(),
        expected: Some(ExpectedPackage {
            name: "hub-math".into(),
            description: "Hub math helper.".into(),
            version: Some("1.0.0".into()),
        }),
    };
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

    let callable_file = |name: &str| {
        format!(
            concat!(
                "---\n",
                "name: {}\n",
                "description: Adds two numbers.\n",
                "role: callable\n",
                "call:\n",
                "  reference: run.js\n",
                "  arguments: {{\"a\":\"number\",\"b\":\"number\"}}\n",
                "  returns: \"number\"\n",
                "---\n",
                "Call it with a and b.\n",
            ),
            name,
        )
    };
    let program = || {
        vec![FilePart {
            path: "run.js".into(),
            bytes: b"return skillArgs.a + skillArgs.b;\n".to_vec(),
        }]
    };
    let admit = |vault: &mut Vault, saved: &Saved| {
        assert_eq!(saved.state, SkillState::Candidate);
        let moved: Moved = vault.owner(
            verbs::ADMIT,
            &VersionArgs {
                skill: saved.skill,
                replaced_by: None,
            },
            home(),
        );
        assert_eq!(moved.state, SkillState::InUse);
    };
    let call_of = |saved: &Saved| CallArgs {
        skill: saved.skill,
        hash: saved.hash.clone(),
        arguments: "{\"a\":1,\"b\":2}".into(),
    };

    // Merge in BOTH orders: (parent: local, also: hub) and (parent: hub, also: local).
    let local_then_hub: Saved = vault.owner(
        verbs::FORK,
        &ForkArgs {
            parent: local.skill,
            name: "merge-local-hub".into(),
            version: "1.0.0".into(),
            file: Some(callable_file("merge-local-hub")),
            files: Some(program()),
            also: Some(taken.version),
        },
        home(),
    );
    admit(&mut vault, &local_then_hub);
    assert_eq!(
        get(&mut vault, local_then_hub.skill).seen.origin,
        Origin::Written
    );

    let hub_then_local: Saved = vault.owner(
        verbs::FORK,
        &ForkArgs {
            parent: taken.version,
            name: "merge-hub-local".into(),
            version: "1.0.0".into(),
            file: Some(callable_file("merge-hub-local")),
            files: Some(program()),
            also: Some(local.skill),
        },
        home(),
    );
    admit(&mut vault, &hub_then_local);
    assert_eq!(
        get(&mut vault, hub_then_local.skill).seen.origin,
        Origin::Written
    );

    let resolved_lh: Resolved = vault.owner(verbs::CALL, &call_of(&local_then_hub), home());
    assert_eq!(resolved_lh.tier, Tier::Foreign);
    let resolved_hl: Resolved = vault.owner(verbs::CALL, &call_of(&hub_then_local), home());
    assert_eq!(resolved_hl.tier, Tier::Foreign);

    // Two-parent local diamond merge (root -> a, root -> b, fork(a, also: b)) resolves Tier::Native.
    let root: Saved = vault.owner(
        verbs::SAVE,
        &save_args(skill_file("diamond-root", "Shared local root.")),
        home(),
    );
    let branch_a: Saved = vault.owner(verbs::FORK, &fork(&root, None, "diamond-a"), home());
    let branch_b: Saved = vault.owner(verbs::FORK, &fork(&root, None, "diamond-b"), home());
    let diamond: Saved = vault.owner(
        verbs::FORK,
        &ForkArgs {
            parent: branch_a.skill,
            name: "diamond-callable".into(),
            version: "1.0.0".into(),
            file: Some(callable_file("diamond-callable")),
            files: Some(program()),
            also: Some(branch_b.skill),
        },
        home(),
    );
    admit(&mut vault, &diamond);
    let resolved_diamond: Resolved = vault.owner(verbs::CALL, &call_of(&diamond), home());
    assert_eq!(resolved_diamond.tier, Tier::Native);

    // Erasing the `also` parent causes `verbs::CALL` to refuse with `words::NOT_CALLABLE`.
    vault.erase(&RowKey::by_id(TABLE_ENTITY, branch_b.skill), home());
    let diamond_missing = refused(vault.owner_answer(verbs::CALL, &call_of(&diamond), home()));
    assert_eq!(diamond_missing.word, words::NOT_CALLABLE);

    vault.erase(&RowKey::by_id(TABLE_ENTITY, taken.version), home());
    let hub_missing = refused(vault.owner_answer(verbs::CALL, &call_of(&local_then_hub), home()));
    assert_eq!(hub_missing.word, words::NOT_CALLABLE);
}

#[test]
fn up7_fix_hold_protected_second_parent_marks_fork_at_birth_and_after_fork() {
    let mut vault = installed();

    // (1) At birth, order-independent: (unprotected parent, protected also) AND (protected parent, unprotected also).
    let plain: Saved = vault.owner(
        verbs::SAVE,
        &save_args(skill_file("plain-base", "Plain rules.")),
        home(),
    );
    let guarded: Saved = vault.owner(
        verbs::SAVE,
        &SaveArgs {
            protected: true,
            ..save_args(skill_file("guarded-base", "Protected rules."))
        },
        home(),
    );
    let unprot_then_prot: Saved = vault.owner(
        verbs::FORK,
        &fork(&plain, Some(&guarded), "merge-plain-guarded"),
        home(),
    );
    let prot_then_unprot: Saved = vault.owner(
        verbs::FORK,
        &fork(&guarded, Some(&plain), "merge-guarded-plain"),
        home(),
    );
    assert!(get(&mut vault, unprot_then_prot.skill).seen.protected);
    assert!(get(&mut vault, prot_then_unprot.skill).seen.protected);

    // Also verify `fold_tier` on the second parent: v1 unprotected, v2 of same name protected -> fork(plain, also: v1) is protected at birth.
    let folded_v1: Saved = vault.owner(
        verbs::SAVE,
        &save_args(skill_file_at("folded-second", "1.0.0", "Initial.")),
        home(),
    );
    let _folded_v2: Saved = vault.owner(
        verbs::SAVE,
        &SaveArgs {
            protected: true,
            ..save_args(skill_file_at("folded-second", "1.0.1", "Marked protected."))
        },
        home(),
    );
    let from_folded_also: Saved = vault.owner(
        verbs::FORK,
        &fork(&plain, Some(&folded_v1), "merge-folded-second"),
        home(),
    );
    assert!(get(&mut vault, from_folded_also.skill).seen.protected);

    // Erasing the protected second parent cannot strip protection from its fork.
    vault.erase(&RowKey::by_id(TABLE_ENTITY, guarded.skill), home());
    assert!(get(&mut vault, unprot_then_prot.skill).seen.protected);

    // (2) Marking `also` protected *after* a merge still refuses TARGET_MAKE and TARGET_COMPARE with PROTECTED.
    let open_a: Saved = vault.owner(
        verbs::SAVE,
        &save_args(skill_file_at("open-a", "1.0.0", "Open A.")),
        home(),
    );
    let open_b: Saved = vault.owner(
        verbs::SAVE,
        &save_args(skill_file_at("open-b", "1.0.0", "Open B.")),
        home(),
    );
    let merged_before_mark: Saved = vault.owner(
        verbs::FORK,
        &fork(&open_a, Some(&open_b), "open-merged"),
        home(),
    );
    assert!(!get(&mut vault, merged_before_mark.skill).seen.protected);

    let _open_b_marked: Saved = vault.owner(
        verbs::SAVE,
        &SaveArgs {
            protected: true,
            ..save_args(skill_file_at("open-b", "1.0.1", "Protected later."))
        },
        home(),
    );
    assert!(get(&mut vault, open_b.skill).seen.protected);

    let skills = body();
    let training = target(&skills, &mut vault);
    for (root, change) in [(&open_a, &merged_before_mark), (&plain, &unprot_then_prot)] {
        let ask = request(root, change);
        let make_denial = training
            .call(&verbs::TARGET_MAKE, encode(&ask))
            .unwrap_err();
        assert_eq!(make_denial.word, words::PROTECTED);
        let compare = CompareRequest {
            thing: ask.thing,
            version: hex::decode(&change.hash).unwrap(),
        };
        let compare_denial = training
            .call(&verbs::TARGET_COMPARE, encode(&compare))
            .unwrap_err();
        assert_eq!(compare_denial.word, words::PROTECTED);
    }
}
