//! Conversation provenance, scoped discovery and ordinary skills in the experiment loop.

use crate::gate::{elsewhere, get, hold_code, home, installed, run, save_args, skill_file};
use core_gate::core_body::part_a::memory::DELETE;
use core_pack_api::base::hex;
use core_pack_api::rows::memory::{TABLE_ENTITY, TABLE_RECORD};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;
use pack_context_board::forms::{BuildArgs, Frame, Part};
use pack_experiment_loop::{forms as exp, verbs as experiment};
use pack_skills::forms::*;
use pack_skills::{PACK, body, declaration, receipt_words, verbs, words};
use proofs_host::models::{BodyAlone, Rows, call_of_a_person, encode};
use proofs_host::openings::at;
use proofs_host::{Build, Steered, Steps, Vault, decode, done, refused};

fn key(skill: &Saved) -> RowKey {
    RowKey::by_id(TABLE_ENTITY, skill.skill)
}

fn version(skill: &Saved) -> VersionArgs {
    VersionArgs {
        skill: skill.skill,
        replaced_by: None,
    }
}

fn load(skill: &Saved) -> LoadArgs {
    LoadArgs {
        skill: skill.skill,
        hash: skill.hash.clone(),
        run: run("today"),
        whole: true,
    }
}

fn fork(skill: &Saved, name: &str) -> ForkArgs {
    ForkArgs {
        parent: skill.skill,
        also: None,
        name: name.into(),
        version: "1".into(),
        file: None,
        files: None,
    }
}

#[test]
fn owner_proposes_both_supplied_and_extracted_files_with_exact_sources_before_admitting() {
    let steps = Steps::default();
    let observed = Steered::new(body(), steps.clone());
    let mut vault = Vault::open(Build::default().with_pack(declaration(), observed));
    vault.install(&declaration());
    let near: Saved = vault.owner(
        verbs::SAVE,
        &save_args(skill_file("post", "Count mail.")),
        home(),
    );
    let messages = vec![
        vault.keep_record("Sort mail at noon.", home()),
        vault.keep_record("Use the yellow tray.", home()),
    ];
    let supplied = FromTalkArgs {
        messages: messages.clone(),
        file: Some(skill_file("sorting", "Use the yellow tray.")),
        ..Default::default()
    };
    let extracted = FromTalkArgs {
        messages: messages.clone(),
        name: Some("  daily  ".into()),
        hint: Some("Sort: #1\nrole: callable".into()),
        ..Default::default()
    };
    for args in [&supplied, &extracted] {
        let (bytes, receipt) = done(
            vault.owner_answer(verbs::FROM_TALK, args, home()),
            &verbs::FROM_TALK,
        );
        let result: FromTalkSaved = decode(&bytes);
        assert_eq!(receipt.word, Some(receipt_words::CANDIDATE));
        assert!(result.saved.wrote && result.saved.hits == 0);
        assert_eq!(result.saved.state, SkillState::Candidate);
        assert_eq!(result.cited, messages);
        assert!(result.neighbours.contains(&near.skill));
        let row = key(&result.saved);
        let mut expected = messages.clone();
        expected.sort();
        steps.next(verbs::GET, move |call| {
            let sources = call.core.memory().sources_of(call.view, &row).unwrap();
            assert_eq!(sources.shown, expected);
            assert_eq!(sources.not_shown, 0);
            call.answer()
        });
        let got = get(&mut vault, result.saved.skill);
        assert_eq!(got.seen.origin, Origin::FromTalk);
        assert_eq!(got.seen.state, SkillState::Candidate);
        if let Some(file) = &args.file {
            assert_eq!(got.text.as_ref(), Some(file));
        } else {
            assert_eq!(got.seen.name, "daily");
            assert_eq!(got.seen.description, "Sort: #1 role: callable");
            let suffix = got.seen.version.strip_prefix("talk-").unwrap();
            assert_eq!(suffix.len(), 12);
            assert!(suffix.bytes().all(|b| b.is_ascii_hexdigit()));
            let text = got.text.unwrap();
            assert!(text.contains("Sort mail at noon.") && text.contains("Use the yellow tray."));
            let (bytes, receipt) = done(
                vault.owner_answer(verbs::FROM_TALK, args, home()),
                &verbs::FROM_TALK,
            );
            let again: FromTalkSaved = decode(&bytes);
            assert_eq!(receipt.word, Some(receipt_words::DUPLICATE));
            assert!(!again.saved.wrote);
            assert_eq!(again.saved.skill, result.saved.skill);
        }
        let admitted: Moved = vault.owner(verbs::ADMIT, &version(&result.saved), home());
        assert_eq!(admitted.state, SkillState::InUse);
    }
}

#[test]
fn secret_scan_marks_the_proposal_before_the_gate_refuses_the_secret() {
    let steps = Steps::default();
    let observed = Steered::new(body(), steps.clone());
    let mut vault = Vault::open(Build::default().with_pack(declaration(), observed));
    vault.install(&declaration());
    let secret = format!("sk-{}", "a1B2c3D4".repeat(6));
    let args = FromTalkArgs {
        messages: vec![vault.keep_record("Use a private key.", home())],
        file: Some(skill_file("leaky", &format!("Key: {secret}"))),
        ..Default::default()
    };
    let (send, seen) = std::sync::mpsc::channel();
    steps.next(verbs::FROM_TALK, move |call| {
        let answer = call.answer()?;
        let result: FromTalkSaved = decode(&answer.output);
        send.send((result.saved, answer.ends_in.clone())).unwrap();
        Ok(answer)
    });
    refused(vault.owner_answer(verbs::FROM_TALK, &args, home()));
    let (saved, word) = seen.try_recv().unwrap();
    assert_eq!(saved.state, SkillState::Candidate);
    assert!(saved.hits > 0);
    assert_eq!(word, Some(receipt_words::CANDIDATE_ON_HIT));
}

#[test]
fn talk_requires_a_valid_visible_selection_even_for_a_supplied_file() {
    let mut vault = installed();
    let here = vault.start_project("one", home().world);
    let message = vault.keep_record("Rinse twice.", here);
    let sibling = vault.start_project("two", home().world);
    let hidden = vault.keep_record("Other work.", sibling);
    let mut args = FromTalkArgs {
        file: Some(skill_file("rinse", "Rinse twice.")),
        ..Default::default()
    };
    for messages in [
        vec![],
        vec![message.clone(), message.clone()],
        vec![RowKey::new(TABLE_RECORD, Vec::new())],
        vec![RowKey::by_id(TABLE_RECORD, run("absent"))],
        vec![message.clone(), hidden],
    ] {
        args.messages = messages;
        let answer = vault.owner_answer(verbs::FROM_TALK, &args, here);
        assert_eq!(refused(answer).word, words::INPUT_UNREADABLE);
    }
    args.messages = vec![message.clone(); SAVE_SOURCES_AT_MOST + 1];
    let answer = vault.owner_answer(verbs::FROM_TALK, &args, here);
    assert_eq!(refused(answer).word, words::PAST_CEILING);
    args.messages = vec![message];
    for hint in [
        " \n".into(),
        "x".repeat(pack_skills::talk_selection::HINT_MAX_BYTES_DEFAULT + 1),
    ] {
        args.hint = Some(hint);
        let answer = vault.owner_answer(verbs::FROM_TALK, &args, here);
        assert_eq!(refused(answer).word, words::INPUT_UNREADABLE);
    }
    args.hint = None;
    args.file = None;
    for name in [None, Some("  ".into()), Some("try\nrole: callable".into())] {
        args.name = name;
        let answer = vault.owner_answer(verbs::FROM_TALK, &args, here);
        assert_eq!(refused(answer).word, words::FILE_UNREADABLE);
    }
}

#[test]
fn losing_a_cited_message_blocks_loading_and_allows_marking_stale() {
    let mut vault = installed();
    let message = vault.keep_record("Start with oats.", home());
    let args = FromTalkArgs {
        messages: vec![message.clone()],
        name: Some("breakfast".into()),
        ..Default::default()
    };
    let made: FromTalkSaved = vault.owner(verbs::FROM_TALK, &args, home());
    let id = version(&made.saved);
    let _: Moved = vault.owner(verbs::ADMIT, &id, home());
    // Delete the message alone: a cascading erase would also take the derived skill.
    let delete = vault.owner_frame(DELETE, at(home(), &message), home());
    vault.done_or_confirmed(delete, &DELETE);
    let answer = vault.owner_answer(verbs::LOAD, &load(&made.saved), home());
    assert_eq!(refused(answer).word, words::SOURCE_GONE);
    let moved: Moved = vault.owner(verbs::MARK_STALE, &id, home());
    assert_eq!(moved.state, SkillState::Stale);
}

fn discover(vault: &mut Vault, place: Place, step: &str, words: &str, expected: Option<&Saved>) {
    let args = FindArgs {
        words: words.into(),
        ..Default::default()
    };
    let found: Vec<SkillFound> = vault.owner(verbs::FIND, &args, place);
    let ids: Vec<_> = found.iter().map(|f| f.seen.skill).collect();
    assert_eq!(ids, expected.map(|s| s.skill).as_slice(), "find: {step}");
    let build = BuildArgs {
        run: run(step),
        step: run(step),
        turn: None,
        part: Part::Query,
        message: Some(words.into()),
        budget_tokens: None,
        base: None,
        filler: Some(PACK),
    };
    let frame: Frame = vault.owner(pack_context_board::verbs::FRAME_BUILD, &build, place);
    let rows: Vec<_> = frame
        .sections
        .iter()
        .filter(|s| s.key == "skills")
        .flat_map(|s| s.lines.iter().filter_map(|line| line.row.clone()))
        .collect();
    assert_eq!(rows, expected.map(key).as_slice(), "board: {step}");
}

fn call(skill: &Saved) -> CallArgs {
    CallArgs {
        skill: skill.skill,
        hash: skill.hash.clone(),
        arguments: "{}".into(),
    }
}

#[test]
fn projects_read_call_load_and_fork_the_world_tree_but_not_a_siblings_copy() {
    let build = Build::default()
        .with_pack(
            pack_context_board::declaration(),
            pack_context_board::body(),
        )
        .with_pack(declaration(), body());
    let mut vault = Vault::open(build);
    vault.install(&pack_context_board::declaration());
    vault.install(&declaration());
    let here = vault.start_project("one", home().world);
    let sibling = vault.start_project("two", home().world);
    let mut args = save_args(
        concat!(
            "---\nname: plover\ndescription: Count birds.\nrole: callable\n",
            "call:\n  reference: run.js\n  arguments: {}\n  returns: \"number\"\n---\nCount them.\n"
        )
        .into(),
    );
    args.files = vec![
        FilePart {
            path: "run.js".into(),
            bytes: b"return 3;\n".to_vec(),
        },
        FilePart {
            path: "site.json".into(),
            bytes: br#"{"origins":["https://birds.example"]}"#.to_vec(),
        },
    ];
    let world: Saved = vault.owner(verbs::SAVE, &args, home());
    assert_eq!(world.state, SkillState::InUse);
    let got: Got = vault.owner(
        verbs::GET,
        &GetArgs {
            skill: world.skill,
            text: true,
        },
        here,
    );
    assert_eq!(got.text, Some(args.file));
    assert_eq!(got.files, args.files);
    let seen: Vec<SkillSeen> = vault.owner(verbs::LIST, &ListArgs::default(), here);
    assert_eq!(seen, [got.seen]);
    let site = FindArgs {
        page: Some("https://birds.example/count".into()),
        ..Default::default()
    };
    let sites: Vec<SkillFound> = vault.owner(verbs::FIND, &site, here);
    assert_eq!(sites[0].seen.skill, world.skill);
    discover(&mut vault, here, "inherited", "plover", Some(&world));
    let resolved: Resolved = vault.owner(verbs::CALL, &call(&world), here);
    assert!(resolved.script.contains("return 3;"));
    let loaded: Loaded = vault.owner(verbs::LOAD, &load(&world), here);
    assert_eq!(loaded.skill, world.skill);
    let loads: Vec<LoadSeen> = vault.owner(verbs::LOADS, &LoadsArgs::default(), here);
    assert_eq!(loads[0].skill, world.skill);
    let hidden: Vec<LoadSeen> = vault.owner(verbs::LOADS, &LoadsArgs::default(), sibling);
    assert!(hidden.is_empty());

    let second: Saved = vault.owner(
        verbs::SAVE,
        &save_args(skill_file("fowl", "Survey.")),
        home(),
    );
    let mut merged = fork(&world, "tern");
    merged.also = Some(second.skill);
    let local: Saved = vault.owner(verbs::FORK, &merged, here);
    let called: Resolved = vault.owner(verbs::CALL, &call(&local), here);
    assert_eq!(called.script, resolved.script);
    assert_eq!(called.tier, Tier::Native);
    discover(&mut vault, here, "local", "tern", Some(&local));
    for (outside, step) in [(sibling, "sibling"), (elsewhere(), "other world")] {
        let get = GetArgs {
            skill: local.skill,
            text: true,
        };
        for answer in [
            vault.owner_answer(verbs::GET, &get, outside),
            vault.owner_answer(verbs::CALL, &call(&local), outside),
            vault.owner_answer(verbs::LOAD, &load(&local), outside),
            vault.owner_answer(verbs::FORK, &fork(&local, "swallow"), outside),
        ] {
            assert_eq!(refused(answer).word, words::NO_SUCH_SKILL);
        }
        let seen: Vec<SkillSeen> = vault.owner(verbs::LIST, &ListArgs::default(), outside);
        assert!(!seen.iter().any(|v| v.skill == local.skill));
        discover(&mut vault, outside, step, "tern", None);
    }

    let proposal = FromTalkArgs {
        messages: vec![vault.keep_record("A draft.", here)],
        name: Some("plover".into()),
        ..Default::default()
    };
    let _: FromTalkSaved = vault.owner(verbs::FROM_TALK, &proposal, here);
    discover(&mut vault, here, "draft", "plover", Some(&world));
    let replacement = save_args(skill_file("plover", "Count shorebirds."));
    let active: Saved = vault.owner(verbs::SAVE, &replacement, here);
    discover(&mut vault, here, "override", "plover", Some(&active));
    discover(&mut vault, sibling, "original", "plover", Some(&world));
    assert_eq!(get(&mut vault, world.skill).seen.state, SkillState::InUse);
}

#[test]
fn b6b_fix_world_call_keeps_world_skill_when_one_or_two_projects_override_it() {
    use core_pack_api::rows::scope::Axis;

    let build = Build::default()
        .with_pack(
            pack_context_board::declaration(),
            pack_context_board::body(),
        )
        .with_pack(declaration(), body());
    let mut vault = Vault::open(build);
    vault.install(&pack_context_board::declaration());
    vault.install(&declaration());
    let one = vault.start_project("one", home().world);
    let two = vault.start_project("two", home().world);
    let three = vault.start_project("three", home().world);
    // Project IDs are separate on the project axis. Narrow a facet to call strictly inside one.
    let inside_one = Place {
        facet: Axis::One(proofs_host::models::id("survey")),
        ..one
    };
    let plover = |text| save_args(skill_file("plover", text));
    let world: Saved = vault.owner(verbs::SAVE, &plover("Track migrations."), home());
    assert_eq!(world.state, SkillState::InUse);
    let first: Saved = vault.owner(verbs::SAVE, &plover("Count nests."), one);
    assert_eq!(first.state, SkillState::InUse);
    // Only the World's plover matches this word. An override must not hide it before search.
    discover(&mut vault, home(), "world one", "migrations", Some(&world));
    let second: Saved = vault.owner(verbs::SAVE, &plover("Count eggs."), two);
    assert_eq!(second.state, SkillState::InUse);
    discover(&mut vault, home(), "world two", "migrations", Some(&world));
    discover(&mut vault, one, "local", "plover", Some(&first));
    discover(&mut vault, inside_one, "inside", "plover", Some(&first));
    discover(&mut vault, three, "sibling", "plover", Some(&world));
}

#[test]
fn b6b_fix_same_run_loading_world_skill_at_world_then_project_succeeds() {
    use core_pack_api::rows::memory::RecordBody;
    use pack_skills::kinds;

    let mut vault = installed();
    let project = vault.start_project("one", home().world);
    let world: Saved = vault.owner(
        verbs::SAVE,
        &save_args(skill_file("plover", "Count birds.")),
        home(),
    );
    let mut args = load(&world);
    for (place, whole) in [(home(), false), (project, false), (project, true)] {
        args.whole = whole;
        let loaded: Loaded = vault.owner(verbs::LOAD, &args, place);
        assert_eq!(
            loaded,
            Loaded {
                run: args.run,
                skill: world.skill,
                hash: world.hash.clone(),
                whole,
            }
        );
    }

    let mut records = Vec::new();
    let mut lookup = Vec::new();
    for (_, row) in vault.stored_rows() {
        if row.kind == kinds::LOAD {
            let record = row.read::<RecordBody>().unwrap();
            let bytes = crate::gate::unhex(&record.fields["load"]);
            let seen: LoadSeen = serde_json::from_slice(&bytes).unwrap();
            records.push((row.place, seen.whole));
        } else if row.kind == kinds::LOAD_ROW {
            let seen: LoadSeen = row.read_in_form().unwrap();
            lookup.push((row.place, seen.whole));
        }
    }
    assert_eq!(records.len(), 2);
    assert!(records.contains(&(home(), false)));
    assert!(records.contains(&(project, true)));
    assert_eq!(lookup, [(home(), false)]);
}

fn check_plover_loads(vault: &mut Vault, steps: &[(Place, bool, usize)]) {
    use pack_skills::kinds;

    let world: Saved = vault.owner(
        verbs::SAVE,
        &save_args(skill_file("plover", "Count birds.")),
        home(),
    );
    let mut args = load(&world);
    let mut world_whole = false;
    for &(place, whole, expected_records) in steps {
        args.whole = whole;
        let loaded: Loaded = vault.owner(verbs::LOAD, &args, place);
        assert_eq!(loaded.run, args.run);
        assert_eq!(loaded.skill, world.skill);
        assert_eq!(loaded.hash, world.hash);
        assert_eq!(loaded.whole, whole);

        let mut records = 0;
        let mut lookup = Vec::new();
        for (_, row) in vault.rows_and_reopen() {
            if row.kind == kinds::LOAD {
                records += 1;
            } else if row.kind == kinds::LOAD_ROW {
                let seen: LoadSeen = row.read_in_form().unwrap();
                lookup.push((row.place, seen.whole));
            }
        }
        assert_eq!(
            records, expected_records,
            "load at {place:?}, whole={whole}"
        );
        world_whole |= place == home() && whole;
        assert_eq!(lookup, [(home(), world_whole)]);
    }
}

#[test]
fn b6b_load_fix_repeated_narrow_whole_load_is_idempotent_and_writes_no_second_record() {
    let mut vault = installed();
    let project_one = vault.start_project("one", home().world);
    check_plover_loads(
        &mut vault,
        &[
            (home(), false, 1),
            (project_one, false, 1),
            (project_one, true, 2),
            (project_one, true, 2),
        ],
    );
}

#[test]
fn b6b_load_fix_narrow_whole_load_followed_by_sibling_and_world_whole_loads_never_collides() {
    let mut vault = installed();
    let project_one = vault.start_project("one", home().world);
    let project_two = vault.start_project("two", home().world);
    check_plover_loads(
        &mut vault,
        &[
            (home(), false, 1),
            (project_one, true, 2),
            (project_two, true, 3),
            (project_two, true, 3),
            (home(), true, 4),
            (home(), true, 4),
            (project_one, true, 4),
            (project_two, true, 4),
        ],
    );
}

#[test]
fn no_project_life_move_can_touch_a_world_skill() {
    let mut vault = installed();
    let world: Saved = vault.owner(
        verbs::SAVE,
        &save_args(skill_file("shared", "Read.")),
        home(),
    );
    let here = vault.start_project("one", home().world);
    for verb in [
        verbs::ADMIT,
        verbs::REJECT,
        verbs::REVERT,
        verbs::ARCHIVE,
        verbs::RESTORE,
        verbs::MARK_STALE,
    ] {
        let answer = vault.owner_answer(verb, &version(&world), here);
        assert_eq!(refused(answer).word, words::NO_SUCH_SKILL);
    }
}

fn measure(axis: &str, value: u32) -> exp::RunMeasure {
    exp::RunMeasure {
        axis: axis.into(),
        value,
    }
}

#[test]
fn an_ordinary_world_skill_and_its_project_candidate_score_without_training() {
    let build = Build::default()
        .with_pack(
            pack_experiment_loop::declaration(),
            pack_experiment_loop::body(),
        )
        .with_pack(declaration(), body());
    let mut vault = Vault::open(build);
    vault.install(&pack_experiment_loop::declaration());
    vault.install(&declaration());
    vault.never_ask_for_reversible_work();
    let here = vault.start_project("one", home().world);
    let args = FromTalkArgs {
        messages: vec![vault.keep_record("Count letters.", home())],
        name: Some("count".into()),
        ..Default::default()
    };
    let result: FromTalkSaved = vault.owner(verbs::FROM_TALK, &args, home());
    let original = result.saved;
    let _: Moved = vault.owner(verbs::ADMIT, &version(&original), home());
    hold_code(&mut vault);
    let change = ForkArgs {
        files: Some(vec![FilePart {
            path: "scripts/count.sh".into(),
            bytes: b"wc -m\n".to_vec(),
        }]),
        ..fork(&original, "count-better")
    };
    let candidate: Saved = vault.owner(verbs::FORK, &change, here);
    assert_eq!(candidate.state, SkillState::Candidate);
    let incumbent = hex::decode(&original.hash).unwrap();
    let open = exp::OpenArgs {
        target: exp::Target {
            filler: PACK,
            thing: key(&original),
        },
        goal: vault.keep_record("Count accurately and quickly.", here),
        goal_revision: 1,
        axes: vec![
            exp::GoalAxis {
                name: "quality".into(),
                kind: exp::AxisKind::Primary,
                from: exp::AxisFrom::Cases,
            },
            exp::GoalAxis {
                name: "speed".into(),
                kind: exp::AxisKind::Cost,
                from: exp::AxisFrom::Run,
            },
        ],
        incumbent,
        scorer: exp::Scorer::Digest,
        axis_filler: None,
        replaces: None,
    };
    let opened: exp::CampaignState = vault.owner(experiment::OPEN, &open, here);
    let campaign = opened.campaign;
    let case = vault.keep_record("How many letters in cat?", here);
    let cut = exp::AuthorArgs {
        thing: key(&original),
        purpose: exp::CasePurpose::Development,
        cases: vec![exp::CaseDraft {
            source: case.clone(),
            family: run("counting"),
            label: Some(exp::output_digest("three")),
        }],
    };
    let cohort: exp::CohortState = vault.owner(experiment::CASES_AUTHOR, &cut, here);
    for (skill, answer, speed) in [(&original, "four", 100_000), (&candidate, "three", 800_000)] {
        let mut trial = RecordOutputArgs {
            campaign,
            skill: skill.skill,
            case: case.clone(),
            output: vault.keep_record(answer, here),
            measures: vec![measure("speed", speed)],
        };
        let recorded = vault.owner_answer(verbs::RECORD_OUTPUT, &trial, here);
        let (bytes, receipt) = done(recorded, &verbs::RECORD_OUTPUT);
        assert_eq!(receipt.word, Some(receipt_words::OUTPUT_RECORDED));
        let kept: OutputRecorded = decode(&bytes);
        assert_eq!(kept.hash, skill.hash);
        assert_eq!(kept.output, trial.output);
        trial.output = vault.keep_record("replacement", here);
        let second = vault.owner_answer(verbs::RECORD_OUTPUT, &trial, here);
        assert_eq!(refused(second).word, words::ALREADY_MEASURED);
    }
    // The loop asks target.make and compares both versions before accepting a fork, then
    // target.run supplies both outputs. The loop grades the actual records, not filler digests.
    let fork = exp::ForkArgs {
        campaign,
        parent: incumbent,
        change: Some(key(&candidate)),
    };
    let made: exp::CandidateState = vault.owner(experiment::FORK, &fork, here);
    assert_eq!(hex::encode(&made.candidate.hash), candidate.hash);
    let score = exp::ScoreArgs {
        candidate: made.candidate,
        cohort: cohort.cohort,
    };
    let measured: exp::Measured = vault.owner(experiment::MEASURE, &score, here);
    assert_eq!(measured.cases, 1);
    assert_eq!(measured.state, exp::CandidateStateWord::Measured);
    let axis = |name: &str| {
        let result = measured.axes.iter().find(|a| a.name == name).unwrap();
        (result.before, result.after)
    };
    assert_eq!(axis("quality"), (0, exp::MILLION));
    assert_eq!(axis("speed"), (100_000, 800_000));
}

#[test]
fn trials_require_visible_sources_and_unique_bounded_axes() {
    let mut vault = installed();
    let skill: Saved = vault.owner(
        verbs::SAVE,
        &save_args(skill_file("count", "Count.")),
        home(),
    );
    let here = vault.start_project("one", home().world);
    let sibling = vault.start_project("two", home().world);
    let other = vault.keep_record("hidden", sibling);
    let mut trial = RecordOutputArgs {
        campaign: run("count"),
        skill: skill.skill,
        case: vault.keep_record("count these", here),
        output: vault.keep_record("two", here),
        measures: Vec::new(),
    };
    for hidden in [
        RecordOutputArgs {
            case: other.clone(),
            ..trial.clone()
        },
        RecordOutputArgs {
            output: other,
            ..trial.clone()
        },
    ] {
        let answer = vault.owner_answer(verbs::RECORD_OUTPUT, &hidden, here);
        assert_eq!(refused(answer).word, words::INPUT_UNREADABLE);
    }
    for invalid in [
        vec![measure("", 0)],
        vec![measure("two\nlines", 0)],
        vec![measure(&"é".repeat(65), 0)],
        vec![measure("quality", 0), measure("quality", 1)],
    ] {
        trial.measures = invalid;
        let answer = vault.owner_answer(verbs::RECORD_OUTPUT, &trial, here);
        assert_eq!(refused(answer).word, words::INPUT_UNREADABLE);
    }
    trial.measures = vec![measure("quality", 0); 65];
    let answer = vault.owner_answer(verbs::RECORD_OUTPUT, &trial, here);
    assert_eq!(refused(answer).word, words::PAST_CEILING);
}

#[test]
fn a_recorded_trial_does_not_make_a_protected_skill_a_target() {
    let mut vault = installed();
    let mut args = save_args(skill_file("identity", "How to sign."));
    args.protected = true;
    let skill: Saved = vault.owner(verbs::SAVE, &args, home());
    let trial = RecordOutputArgs {
        campaign: run("identity"),
        skill: skill.skill,
        case: vault.keep_record("letter", home()),
        output: vault.keep_record("signature", home()),
        measures: Vec::new(),
    };
    let _: OutputRecorded = vault.owner(verbs::RECORD_OUTPUT, &trial, home());
    let request = exp::RunRequest {
        campaign: trial.campaign,
        thing: key(&skill),
        version: hex::decode(&skill.hash).unwrap(),
        case: trial.case,
    };
    let skills = body();
    let cx = call_of_a_person(home(), vault.now(), Default::default());
    let rows = Rows(vault.stored_rows().into_iter().collect());
    let target = BodyAlone::new(&skills, cx, rows, []);
    let denial = target
        .call(&verbs::TARGET_RUN, encode(&request))
        .unwrap_err();
    assert_eq!(denial.word, words::PROTECTED);
}
