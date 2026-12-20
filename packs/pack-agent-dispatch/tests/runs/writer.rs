//! Client contract check for a second real pack target (`pack-experiment-loop`, dev-dependency
//! only) reached under an actual Grant by a bound child through real `dispatch` and `loop`.

use crate::seat::*;
use core_gate::types::ReceiptEnd;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::grant::{Holder, powers};
use core_pack_api::rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
    HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version,
};
use pack_agent_dispatch::child_id;
use pack_agent_dispatch::forms::{Narrowing, SpawnArgs};
use pack_agent_loop::body::carry::{CarriedCall, LocalStepPlan};
use pack_agent_loop::forms::SeatEnd;
use pack_experiment_loop::forms::{
    AxisFrom, AxisKind, CampaignRef, CampaignState, CompareBytes, CompareRequest, ForkArgs,
    GoalAxis, Made, MakeRequest, OpenArgs, Ran, RunRequest, Scorer, Target, VersionHash,
    names as exp_form,
};
use pack_experiment_loop::{target as exp_target, verbs as exp_verbs};

const BENCH: Name = Name::new("bench");
const BENCH_MAKE: Name = Name::new("bench.make");
const BENCH_RUN: Name = Name::new("bench.run");
const BENCH_COMPARE: Name = Name::new("bench.compare");
const BENCH_VERSION: Name = Name::new("bench.version");
const BENCH_ROWS: Name = Name::new("bench.rows");
const BENCH_UNREADABLE: Name = Name::new("bench.unreadable");

struct MinimalBench(Declaration);

fn minimal_bench() -> (Declaration, MinimalBench) {
    let mut d = Declaration::new(BENCH, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(BENCH_VERSION, BENCH_VERSION, Shape::Table)];
    d.effects = vec![EffectDecl {
        name: BENCH_ROWS,
        guarded: false,
    }];
    let write = |name: Name, input: Name, output: Name| {
        VerbDecl::write(
            name,
            input,
            output,
            REVERSIBLE_WORK,
            Undo::Unstated,
            &[BENCH_ROWS],
        )
    };
    d.verbs = vec![
        write(BENCH_MAKE, exp_form::MAKE_REQUEST, exp_form::MADE)
            .filling(exp_target::PORT, exp_target::MAKE),
        write(BENCH_RUN, exp_form::RUN_REQUEST, exp_form::RAN)
            .filling(exp_target::PORT, exp_target::RUN),
        VerbDecl::read(
            BENCH_COMPARE,
            exp_form::COMPARE_REQUEST,
            exp_form::COMPARE_BYTES,
        )
        .filling(exp_target::PORT, exp_target::COMPARE),
    ];
    d.ports_filled = vec![exp_target::PORT];
    d.grant_asked.powers = [BENCH_MAKE, BENCH_RUN, BENCH_COMPARE, powers::READ]
        .into_iter()
        .collect();
    d.words.error_words = vec![BENCH_UNREADABLE];
    (d.clone(), MinimalBench(d))
}

impl CompiledBody for MinimalBench {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        _core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let bad = || Refusal::new(BENCH_UNREADABLE, "unreadable bench request");
        let args = postcard::from_bytes::<ActInput>(input)
            .map_err(|_| bad())?
            .args;
        let compared_by = |v: &VersionHash| {
            view.get(&RowKey::new(BENCH_VERSION, v.to_vec()))
                .and_then(|row| row.read::<Vec<u8>>())
                .unwrap_or_else(|| v.to_vec())
        };
        if name == &BENCH_MAKE {
            let req: MakeRequest = postcard::from_bytes(&args).map_err(|_| bad())?;
            let hash = *Id::of(
                Purpose::new("dispatch.runs.writer.bench"),
                &[
                    &postcard::to_allocvec(&req.parents).unwrap(),
                    &postcard::to_allocvec(&req.change).unwrap(),
                ],
            )
            .as_bytes();
            let kept = if req.change.is_none() {
                compared_by(&req.parents[0])
            } else {
                hash.to_vec()
            };
            let key = RowKey::new(BENCH_VERSION, hash.to_vec());
            let output = postcard::to_allocvec(&Made {
                hash,
                version: key.clone(),
            })
            .unwrap();
            return Ok(Answer {
                output,
                batch: Batch::new().put(Draft::of(key, BENCH_VERSION, cx.place, &kept)),
                ..Answer::default()
            });
        }
        if name == &BENCH_COMPARE {
            let req: CompareRequest = postcard::from_bytes(&args).map_err(|_| bad())?;
            let output = postcard::to_allocvec(&CompareBytes {
                bytes: compared_by(&req.version),
            })
            .unwrap();
            return Ok(Answer {
                output,
                ..Answer::default()
            });
        }
        if name == &BENCH_RUN {
            let req: RunRequest = postcard::from_bytes(&args).map_err(|_| bad())?;
            let output = postcard::to_allocvec(&Ran {
                output: req.case,
                digest: req.version,
                measures: Vec::new(),
            })
            .unwrap();
            return Ok(Answer {
                output,
                ..Answer::default()
            });
        }
        Err(bad())
    }

    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(vec![HookOutcome::Continue])
    }
}

#[test]
fn writer_child_reaches_real_experiment_target_under_actual_grant_and_cut() {
    let script = ScriptedSeat::new();
    let (bench_decl, bench_body) = minimal_bench();
    let mut vault = open_vault_with(
        script.clone(),
        vec![
            (
                pack_experiment_loop::declaration(),
                Box::new(pack_experiment_loop::body()),
            ),
            (bench_decl, Box::new(bench_body)),
        ],
    );
    let place = home();

    // Create a real goal note and open a real experiment campaign as Owner.
    let goal = create_note(&mut vault, "Campaign goal", "raise score", place);
    let thing = create_note(&mut vault, "Target artifact", "v0", place);
    let incumbent = [0x11; 32];
    let opened: CampaignState = vault.owner(
        exp_verbs::OPEN,
        &OpenArgs {
            target: Target {
                filler: BENCH,
                thing,
            },
            goal: goal.clone(),
            goal_revision: 1,
            axes: vec![GoalAxis {
                name: "quality".to_string(),
                kind: AxisKind::Primary,
                from: AxisFrom::Cases,
            }],
            incumbent,
            scorer: Scorer::Digest,
            axis_filler: None,
            replaces: None,
        },
        place,
    );

    // Save and admit a writer agent definition whose bound permits `experiment.fork`,
    // `experiment.close`, and `memory.read`, then narrow the child start to `experiment.fork`
    // (plus the target filler's make/compare operations used by `experiment.fork`).
    let (saved, admitted) = save_and_admit(
        &mut vault,
        definition_fields(
            "writer-agent",
            vec![exp_verbs::FORK, exp_verbs::CLOSE, powers::READ],
            Some(pack_agent_loop::PACK),
        ),
        place,
    );

    let key = Id::of(Purpose::new("dispatch.runs.writer"), &[b"writer-run-1"]);
    let expected = child_id(&vault.owner_person().0, &key);
    let change_note = create_note(&mut vault, "Candidate diff", "improved draft", place);

    let fork_args = postcard::to_allocvec(&ForkArgs {
        campaign: opened.campaign,
        parent: incumbent,
        change: Some(change_note),
    })
    .expect("ForkArgs encodes");
    let close_args = postcard::to_allocvec(&CampaignRef {
        campaign: opened.campaign,
    })
    .expect("CampaignRef encodes");

    script.script_child(
        expected,
        vec![
            // Step 0: permitted `experiment.fork` -> lands as bound writer agent.
            LocalStepPlan {
                call: Some(CarriedCall {
                    verb: exp_verbs::FORK,
                    args: fork_args,
                    place: None,
                }),
                narrowing_place: Some(place),
                end: SeatEnd::Parked {
                    after_ms: 0,
                    left: b"after-fork".to_vec(),
                },
            },
            // Step 1: excluded `experiment.close` -> fails by receipt `gate.run_narrowed`.
            LocalStepPlan {
                call: Some(CarriedCall {
                    verb: exp_verbs::CLOSE,
                    args: close_args,
                    place: None,
                }),
                narrowing_place: Some(place),
                end: SeatEnd::Ended,
            },
        ],
    );

    let spawned = start_child(
        &mut vault,
        None,
        &SpawnArgs {
            definition: saved.made.definition,
            version: Some(saved.made.version),
            need: Name::new("dispatch.writer"),
            prompt: goal,
            narrowing: Some(Narrowing {
                verbs: vec![exp_verbs::FORK, BENCH_MAKE, BENCH_COMPARE],
                places: vec![place],
            }),
            id: Some(key),
        },
        place,
    );
    assert_eq!(spawned.child, expected);

    vault.tick_reports(6);

    let writer_holder = Holder::person(core_pack_api::decls::people::PersonId(admitted.agent));
    let loop_pin = pack_agent_loop::declaration().pin();

    let fork_receipts: Vec<_> = receipts_for(&mut vault, &exp_verbs::FORK)
        .into_iter()
        .filter(|r| r.actor == writer_holder)
        .collect();
    assert_eq!(
        fork_receipts.len(),
        1,
        "bound writer must reach real experiment.fork: {fork_receipts:?}"
    );
    assert_eq!(
        fork_receipts[0].end,
        ReceiptEnd::Applied,
        "fork receipt refused: {:?}",
        fork_receipts[0]
    );
    assert_eq!(
        fork_receipts[0]
            .carried
            .as_ref()
            .map(|c| (&c.bridge, &c.pin)),
        Some((&pack_agent_loop::PACK, &loop_pin))
    );

    // Verify the forked candidate row actually landed in `experiment.candidate`.
    let candidate_count = vault
        .stored_rows()
        .into_iter()
        .filter(|(k, _)| k.table == pack_experiment_loop::kinds::CANDIDATE)
        .count();
    assert_eq!(
        candidate_count, 1,
        "forked candidate row must stand in experiment.candidate (found {candidate_count})"
    );

    // Excluded `experiment.close` must fail by receipt `gate.run_narrowed`.
    let close_receipts: Vec<_> = receipts_for(&mut vault, &exp_verbs::CLOSE)
        .into_iter()
        .filter(|r| r.actor == writer_holder)
        .collect();
    assert_eq!(close_receipts.len(), 1);
    assert_eq!(close_receipts[0].end, ReceiptEnd::Refused);
    assert_eq!(
        close_receipts[0].word.as_ref().map(|w| w.as_str()),
        Some("gate.run_narrowed")
    );
}
