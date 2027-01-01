//! Cases excluded from a writer's run must remain unavailable through every holder.

mod fixture;

use super::seat::*;
use core_grant::Reach;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::{Holder, powers};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::store::RowKey;
use core_pack_api::{AnswerNotAtHand, InnerCall};
use fixture::*;
use pack_agent_definitions::{forms::Saved, verbs as defs};
use pack_agent_dispatch::forms::{Narrowing, SpawnArgs};
use pack_agent_dispatch::{child_id, verbs as dispatch};
use pack_experiment_loop::forms::{
    CandidateRef, CandidateState, CasePurpose, CohortRef, CohortShown, ForkArgs, Measured,
    ScoreArgs, VerdictAsk, VerdictWord, Verdicts, VersionHash, output_digest,
};
use pack_experiment_loop::{keys, verbs as exp};
use pack_notes::forms::{EditArgs, Edited, NoteNamed};
use pack_notes::verbs as notes;
use proofs_host::{Vault, models::Rows};

fn resident(vault: &mut Vault, name: &str, verbs: &[Name]) -> (Saved, Id) {
    let fields = definition_fields(name, verbs.to_vec(), Some(pack_agent_loop::PACK));
    save_and_admit(vault, fields, home())
}

const MISSING: &str = "notes.no_such_note";
const MAY_NOT_SCORE: &str = "experiment.writer_may_not_score";

#[test]
fn sealed_sources_are_absent() {
    let script = ScriptedSeat::default();
    let log = Log::default();
    let mut vault = vault(&script, &log, pack_agent_dispatch::body());
    vault.put_setting(keys::CONFIRM_MIN_FAMILIES, Value::Int(2));
    vault.put_setting(keys::COHORT_RETIRE_AFTER, Value::Int(1));
    let campaign = Campaign::open(&mut vault);
    let at = home();
    let owner = vault.owner_person().0;
    let note = |vault: &mut Vault, title, text| create_note(vault, title, text, at);
    let dev_note = note(
        &mut vault,
        "Dev",
        "harbour visible development control alpha",
    );
    let sealed_note = note(
        &mut vault,
        "Held out",
        "harbour sealed heldout secret alpha one",
    );
    let pre_seal = note(
        &mut vault,
        "Pre-seal",
        "harbour preseal heldout secret beta two",
    );
    let reference = note(
        &mut vault,
        "Reference",
        "harbour reference fixed secret gamma three",
    );
    let near_copy = note(
        &mut vault,
        "Dev probe",
        "harbour sealed heldout secret alpha one probe",
    );
    let dev = record(&mut vault, "dev", "harbour holder visible control record");
    let sealed = record(
        &mut vault,
        "sealed",
        "harbour holder sealed secret record v1",
    );
    let fixed = record(
        &mut vault,
        "reference",
        "harbour holder reference secret record",
    );
    let secret = derived(
        &mut vault,
        "derived-sealed",
        &sealed,
        "derived plain row from sealed record v1",
    );
    let visible = derived(
        &mut vault,
        "derived-dev",
        &dev,
        "derived plain row from visible dev record",
    );
    let pass = Some(output_digest("candidate-pass"));
    use CasePurpose::{Development, HeldOut, Reference};
    let development = campaign.cut(&mut vault, Development, &[&dev_note, &dev], pass);
    let held = campaign.cut(&mut vault, HeldOut, &[&sealed_note, &sealed], pass);
    campaign.seal(&mut vault, &held);
    campaign.cut(&mut vault, HeldOut, &[&pre_seal], pass);
    let references = campaign.cut(&mut vault, Reference, &[&reference, &fixed], pass);
    campaign.seal(&mut vault, &references);
    let probe = campaign.cut(&mut vault, Development, &[&near_copy], None);

    let child_powers = [
        exp::EXPOSE,
        exp::CONFIRM,
        exp::CASES_GET,
        exp::CASES_AUDIT,
        notes::BRIEF_VIEW,
        GET,
        LIST,
        MEMORY,
        CASES,
        powers::READ,
    ];
    let mut writer_powers = child_powers.to_vec();
    writer_powers.extend([
        exp::FORK,
        notes::FIND,
        notes::LIST,
        dispatch::SPAWN,
        defs::GET,
        defs::SEAT_OF,
        MAKE,
        COMPARE,
    ]);
    let (writer_def, writer) = resident(&mut vault, "writer", &writer_powers);
    let (child_def, descendant) = resident(&mut vault, "descendant", &child_powers);
    let (sibling_def, sibling) = resident(
        &mut vault,
        "sibling",
        &[exp::CASES_AUDIT, notes::BRIEF_VIEW, GET, powers::READ],
    );
    let candidate = CandidateRef {
        campaign: campaign.id,
        hash: version(&[INCUMBENT], &Some(campaign.change.clone())),
    };
    let score = ScoreArgs {
        candidate,
        cohort: held.cohort,
    };
    let mid_note = note(
        &mut vault,
        "Mid-run",
        "harbour midrun sealed secret delta four",
    );
    let mid = record(&mut vault, "mid", "harbour holder midrun sealed secret");
    let hidden = [
        &sealed_note,
        &pre_seal,
        &reference,
        &sealed,
        &fixed,
        &secret,
    ];
    let controls = [&dev_note, &dev, &visible];
    let sources: Vec<_> = controls.into_iter().chain(hidden).collect();
    let note_id = |row: &RowKey| Id::from_stored(&row.key).unwrap();
    let brief = |row: &RowKey| call(notes::BRIEF_VIEW, &NoteNamed { note: note_id(row) });
    let inspect = |who: &str| {
        vec![
            call(LIST, &who),
            call(GET, &(format!("{who}-sealed"), &sealed)),
            call(GET, &(format!("{who}-dev"), &dev)),
            brief(&sealed_note),
            brief(&dev_note),
        ]
    };
    let mut actions = inspect("child");
    actions.extend([
        call(exp::EXPOSE, &score),
        wait(call(exp::CASES_AUDIT, &held), 50_000, "wait-confirm"),
        last(call(exp::CONFIRM, &score)),
    ]);
    let spawn = child(
        &script,
        writer,
        &child_def,
        &campaign.prompt,
        "dispatch.writer_child",
        actions,
    );
    let mut actions = inspect("writer");
    actions.extend([
        call(MEMORY, &sources),
        call(CASES, &("dev", probe)),
        wait(call(exp::FORK, &campaign.fork()), 100_000, "after-fork"),
        call(GET, &("mid", &mid)),
        call(GET, &("updated", &secret)),
        brief(&mid_note),
        brief(&sealed_note),
        call(exp::CASES_AUDIT, &held),
        call(exp::EXPOSE, &score),
        wait(call(dispatch::SPAWN, &spawn), 5_000_000, "wait-retirement"),
        call(GET, &("retired", &sealed)),
        call(CASES, &("retired", held)),
        wait(brief(&sealed_note), 100_000, "wait-switch-off"),
        call(GET, &("off", &sealed)),
        last(brief(&sealed_note)),
    ]);
    let write = child(
        &script,
        owner,
        &writer_def,
        &campaign.prompt,
        "dispatch.writer",
        actions,
    );
    launch(&mut vault, write);
    vault.tick_reports(12);

    let check_reads = |who: &str| {
        let seen = log.lock().unwrap();
        let list = &seen.listed[who];
        assert!(list.contains(&dev) && list.contains(&visible));
        for row in [&sealed, &fixed, &secret] {
            assert!(!list.contains(row), "{who}: {row:?}");
        }
        assert_eq!(seen.found[&format!("{who}-sealed")], None);
        assert_eq!(
            seen.found[&format!("{who}-dev")].as_deref(),
            Some("harbour holder visible control record")
        );
    };
    check_reads("writer");
    {
        let seen = log.lock().unwrap();
        for row in controls {
            assert!(seen.direct.contains(row), "{row:?}");
        }
        for row in hidden {
            assert!(!seen.direct.contains(row), "{row:?}");
            assert!(!seen.search.contains(row), "{row:?}");
        }
        assert!(seen.search.contains(&dev_note) || seen.search.contains(&dev));
        assert_eq!(
            seen.cases["dev"],
            (false, 1, 0),
            "no near-copy flags for hidden cases"
        );
    }
    let snapshot = vault.rows_and_reopen();
    Receipts::read(&snapshot).expect(Some(writer), exp::FORK, 1, &[]);
    let rows = Rows(snapshot.into_iter().collect());
    let scan = core_gate::view::case_sources::scan_candidate_writers(&rows);
    assert!(!scan.incomplete && scan.writers.contains(&writer));

    // Both the source set and the protected rows change after this writer has already run.
    let added = campaign.cut(&mut vault, HeldOut, &[&mid_note, &mid], pass);
    campaign.seal(&mut vault, &added);
    assert_eq!(
        derived(
            &mut vault,
            "derived-sealed",
            &sealed,
            "derived plain row from sealed record v2 UPDATED"
        ),
        secret
    );
    let edit = EditArgs {
        note: note_id(&sealed_note),
        text: "harbour sealed heldout secret alpha v2 UPDATED".into(),
    };
    let _: Edited = vault.owner(notes::EDIT, &edit, at);
    vault.reopen();
    vault.tick_after(110_000);
    vault.tick_reports(20);
    check_reads("child");
    {
        let seen = log.lock().unwrap();
        assert_eq!(seen.found["mid"], None);
        assert_eq!(seen.found["updated"], None);
        assert!(!seen.listed["child"].contains(&mid));
        assert!(
            !seen
                .scored
                .iter()
                .any(|(_, row)| row == &sealed || row == &sealed_note)
        );
    }
    let effects = Receipts::read(&vault.rows_and_reopen());
    for (actor, count) in [(writer, 3), (descendant, 1)] {
        let who = Some(actor);
        effects.expect(who, notes::BRIEF_VIEW, 1, &[(MISSING, count)]);
        effects.expect(who, exp::EXPOSE, 0, &[(MAY_NOT_SCORE, 1)]);
        effects.expect(who, exp::CASES_AUDIT, 0, &[("gate.carry_would_hold", 1)]);
    }

    let actions = vec![
        call(GET, &("sibling", &sealed)),
        last(call(exp::CASES_AUDIT, &held)),
    ];
    let independent = child(
        &script,
        owner,
        &sibling_def,
        &campaign.prompt,
        "dispatch.sibling",
        actions,
    );
    launch(&mut vault, independent);
    vault.tick_reports(5);
    assert_eq!(
        log.lock().unwrap().found["sibling"].as_deref(),
        Some("harbour holder sealed secret record v1")
    );
    Receipts::read(&vault.rows_and_reopen()).expect(Some(sibling), exp::CASES_AUDIT, 1, &[]);

    let measure = ScoreArgs {
        candidate,
        cohort: development.cohort,
    };
    let _: Measured = vault.owner(exp::MEASURE, &measure, at);
    let _: CandidateState = vault.owner(exp::READY, &candidate, at);
    let expose = vault.owner_answer(exp::EXPOSE, &score, at);
    vault.done_or_confirmed(expose, &exp::EXPOSE);
    vault.tick_after(60_000);
    vault.tick_reports(10);
    vault.tick_after(3_600_000);
    vault.tick_reports(5);
    let effects = Receipts::read(&vault.rows_and_reopen());
    effects.expect(Some(descendant), exp::CONFIRM, 0, &[(MAY_NOT_SCORE, 1)]);

    for row in [&sealed, &sealed_note] {
        for hash in [INCUMBENT, candidate.hash] {
            assert!(
                log.lock().unwrap().scored.contains(&(hash, row.clone())),
                "scorer did not read {row:?}"
            );
        }
    }
    let verdicts: Verdicts = vault.owner(exp::VERDICT_GET, &VerdictAsk::OfCandidate(candidate), at);
    assert_eq!(verdicts.verdicts.len(), 1);
    assert_eq!(verdicts.verdicts[0].word, VerdictWord::Better);
    let retired: CohortShown = vault.owner(exp::CASES_GET, &held, at);
    assert!(retired.state.retired);
    assert_eq!(retired.cases.len(), 2);

    vault.tick_after(2_000_000);
    vault.tick_reports(8);
    {
        let seen = log.lock().unwrap();
        assert_eq!(seen.found["retired"], None);
        assert_eq!(seen.cases["retired"], (true, 0, 0));
    }
    let off = core_pack::verbs::SWITCH_OFF;
    let switch = vault.owner_answer(
        off.clone(),
        &pack_experiment_loop::PACK,
        core_vault::log::log_place(),
    );
    vault.done_or_confirmed(switch, &off);
    vault.tick_after(110_000);
    vault.tick_reports(8);
    assert_eq!(log.lock().unwrap().found["off"], None);
    let effects = Receipts::read(&vault.stored_rows());
    effects.expect(Some(writer), notes::BRIEF_VIEW, 1, &[(MISSING, 5)]);
}

#[test]
fn recorded_writer_narrow_rerun_and_replay_withhold_sealed_sources() {
    let script = ScriptedSeat::default();
    let log = Log::default();
    let mut vault = vault(&script, &log, replay_dispatch());
    let campaign = Campaign::open(&mut vault);
    let owner = vault.owner_person().0;
    let dev = record(&mut vault, "dev", "visible dev");
    let sealed = record(&mut vault, "sealed", "secret sealed");
    let target = record(&mut vault, "replay", "later sealed text");
    let seal = |vault: &mut Vault, key: &RowKey| {
        let cohort = campaign.cut(vault, CasePurpose::HeldOut, &[key], None);
        campaign.seal(vault, &cohort);
    };
    seal(&mut vault, &sealed);
    let (writer, agent) = resident(
        &mut vault,
        "recorded writer",
        &[exp::FORK, GET, KEEP, REPLAY, powers::READ, MAKE, COMPARE],
    );
    let plan = |need, actions| child(&script, owner, &writer, &campaign.prompt, need, actions);
    let narrow = |verbs| {
        Some(Narrowing {
            verbs,
            places: vec![home()],
        })
    };
    let fork = plan(
        "dispatch.fork",
        vec![last(call(exp::FORK, &campaign.fork()))],
    );
    launch(&mut vault, fork);
    vault.tick_reports(6);
    Receipts::read(&vault.rows_and_reopen()).expect(Some(agent), exp::FORK, 1, &[]);

    let read = plan(
        "dispatch.read_only",
        vec![
            wait(call(GET, &("rerun-sealed", &sealed)), 0, "step2"),
            last(call(GET, &("rerun-dev", &dev))),
        ],
    );
    launch(
        &mut vault,
        SpawnArgs {
            narrowing: narrow(vec![GET]),
            ..read
        },
    );
    vault.tick_reports(6);
    {
        let seen = log.lock().unwrap();
        assert_eq!(seen.found["rerun-sealed"], None);
        assert_eq!(seen.found["rerun-dev"].as_deref(), Some("visible dev"));
    }

    let replay = plan(
        "dispatch.replay",
        vec![
            wait(call(GET, &("warmup", &dev)), 0, "step-1"),
            wait(call(REPLAY, &target), 50_000, "redeliver"),
            last(call(REPLAY, &target)),
        ],
    );
    launch(
        &mut vault,
        SpawnArgs {
            narrowing: narrow(vec![GET, KEEP, REPLAY]),
            ..replay
        },
    );
    vault.tick_reports(6);
    let answered = InnerCall::Done(postcard::to_allocvec("later sealed text").unwrap());
    assert_eq!(
        log.lock().unwrap().replay.as_slice(),
        std::slice::from_ref(&answered)
    );
    seal(&mut vault, &target);
    vault.tick_after(60_000);
    vault.tick_reports(4);
    let seen = log.lock().unwrap();
    assert_eq!(seen.found["warmup"].as_deref(), Some("visible dev"));
    assert_eq!(
        seen.replay,
        [answered, InnerCall::DoneNotAtHand(AnswerNotAtHand::NotKept)]
    );
}
