//! Owner-key opening matrix and boundary checks for `experiment.cases.audit`.

use core_gate::core_body::part_a::{
    memory::{PUT_ENTITY, PutEntityInput, STATE_CLAIM, StateClaimInput},
    setting,
};
use core_gate::core_body::part_b::{grant, machine::NAME_AGENT};
use core_gate::kinds::TABLE_RECEIPT;
use core_gate::{Receipt, ReceiptEnd};
use core_grant::fold::{Give, TakeBack};
use core_grant::{GrantId, GrantKind, GrantState, Holder, Reach};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::{
    owner_open_key, owner_open_setting_basis, pack_holder, powers, roles,
};
use core_pack_api::decls::setting::{CompareRule, KeyDecl, PlaceKind, Value};
use core_pack_api::rows::memory::{
    EntityId, RecordId, Source, Stake, TABLE_CLAIM, TABLE_ENTITY, record_key,
};
use core_pack_api::rows::scope::{Place, Window, level};
use core_pack_api::rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
    HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version,
};
use pack_experiment_loop::forms::{
    AuthorArgs, AxisFrom, AxisKind, AxisRequest, AxisSubject, AxisValue, CampaignState,
    CandidateState, CaseDraft, CasePurpose, CohortRef, CohortShown, CohortState, CompareBytes,
    CompareRequest, CutAudit, CutAuditShown, ForkArgs, GoalAxis, Made, MakeRequest, NearCopy,
    OpenArgs, Ran, RunRequest, Scorer, Target, VersionHash, names as form,
};
use pack_experiment_loop::{axis, body, declaration, keys, kinds, target, verbs, words};
use proofs_host::{
    Build, LetIn, Vault, calling_pack, decode, done, refused, refused_with_receipt,
    setting_key_power,
};
use proofs_test_client::forms::{PutArgs, PutOutput};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::collections::BTreeMap;

const KEY: Name = Name::new("experiment.owner_open.cases.audit");
const TEST: Purpose = Purpose::new("experiment.owner_key_audit.test");
const INCUMBENT: VersionHash = [7; 32];

const BENCH: Name = Name::new("bench");
const BENCH_ROWS: Name = Name::new("bench.rows");
const BENCH_VERSION: Name = Name::new("bench.version");
const BENCH_ENTITY: Name = Name::new("bench.entity");
const BENCH_UNREADABLE: Name = Name::new("bench.unreadable");

fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"home"]))
}

fn elsewhere() -> Place {
    Place::whole_world(Id::of(TEST, &[b"elsewhere"]))
}

fn family(tag: &[u8]) -> Id {
    Id::of(TEST, &[b"family", tag])
}

fn encode<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("plain data")
}

struct Bench(Declaration);

fn bench() -> (Declaration, Bench) {
    let mut d = Declaration::new(BENCH, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![
        KindDecl::new(BENCH_VERSION, BENCH_VERSION, Shape::Table),
        KindDecl::new(BENCH_ENTITY, TABLE_ENTITY, Shape::Entity { document: None }),
    ];
    d.effects = vec![EffectDecl {
        name: BENCH_ROWS,
        guarded: false,
    }];
    let write = |name: &str, input: Name, output: Name| {
        VerbDecl::write(
            Name::parse(name).expect("valid verb name"),
            input,
            output,
            classes::REVERSIBLE_WORK,
            Undo::Unstated,
            &[BENCH_ROWS],
        )
    };
    d.verbs = vec![
        write("bench.make", form::MAKE_REQUEST, form::MADE).filling(target::PORT, target::MAKE),
        write("bench.run", form::RUN_REQUEST, form::RAN).filling(target::PORT, target::RUN),
        VerbDecl::read(
            Name::new("bench.compare"),
            form::COMPARE_REQUEST,
            form::COMPARE_BYTES,
        )
        .filling(target::PORT, target::COMPARE),
        VerbDecl::read(
            Name::new("bench.axis_value"),
            form::AXIS_REQUEST,
            form::AXIS_VALUE,
        )
        .filling(axis::PORT, axis::VALUE),
    ];
    d.ports_filled = vec![target::PORT, axis::PORT];
    d.grant_asked.powers = [
        Name::new("bench.make"),
        Name::new("bench.run"),
        Name::new("bench.compare"),
        Name::new("bench.axis_value"),
        powers::READ,
    ]
    .into_iter()
    .collect();
    d.words.error_words = vec![BENCH_UNREADABLE];
    (d.clone(), Bench(d))
}

impl CompiledBody for Bench {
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
        let unreadable = || Refusal::new(BENCH_UNREADABLE, format!("bad input for {name}"));
        let request = postcard::from_bytes::<ActInput>(input)
            .map_err(|_| unreadable())?
            .args;
        fn read<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, Refusal> {
            postcard::from_bytes(bytes).map_err(|_| Refusal::new(BENCH_UNREADABLE, "bad form"))
        }
        let answer = |output: Vec<u8>, batch: Batch| {
            Ok(Answer {
                output,
                batch,
                ..Answer::default()
            })
        };
        let compared_by = |version: &VersionHash| {
            view.get(&RowKey::new(BENCH_VERSION, version.to_vec()))
                .and_then(|row| row.read::<Vec<u8>>())
                .unwrap_or_else(|| version.to_vec())
        };
        match name.as_str() {
            "bench.make" => {
                let make: MakeRequest = read(&request)?;
                let hash = *Id::of(
                    TEST,
                    &[b"made", &encode(&make.parents), &encode(&make.change)],
                )
                .as_bytes();
                let kept = if make.change.is_none() {
                    compared_by(&make.parents[0])
                } else {
                    hash.to_vec()
                };
                let key = RowKey::new(BENCH_VERSION, hash.to_vec());
                answer(
                    encode(&Made {
                        hash,
                        version: key.clone(),
                    }),
                    Batch::new().put(Draft::of(key, BENCH_VERSION, cx.place, &kept)),
                )
            }
            "bench.run" => {
                let run: RunRequest = read(&request)?;
                answer(
                    encode(&Ran {
                        output: run.case,
                        digest: [0; 32],
                        measures: Vec::new(),
                    }),
                    Batch::new(),
                )
            }
            "bench.compare" => {
                let compare: CompareRequest = read(&request)?;
                answer(
                    encode(&CompareBytes {
                        bytes: compared_by(&compare.version),
                    }),
                    Batch::new(),
                )
            }
            "bench.axis_value" => {
                let asked: AxisRequest = read(&request)?;
                let AxisSubject::Version { .. } = asked.subject else {
                    return Err(unreadable());
                };
                answer(
                    encode(&AxisValue {
                        value: None,
                        basis: 0,
                    }),
                    Batch::new(),
                )
            }
            _ => Err(unreadable()),
        }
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

fn check_declaration() -> Declaration {
    let d = declaration();
    assert_eq!(owner_open_key(verbs::CASES_AUDIT.as_str()), Some(KEY));
    let original = [
        keys::ADVANCE_EVERY,
        keys::COHORT_RETIRE_AFTER,
        keys::CONFIRM_MIN_FAMILIES,
        keys::PASS_MAX_STEPS,
        keys::PASS_MAX_ROOTS,
        keys::CASES_AUTHORING_MAX_CANDIDATES,
        keys::CASES_NEAR_COPY_THRESHOLD,
        keys::CASES_SHINGLE_SIZE,
    ];
    assert_eq!(
        d.keys.len(),
        original.len() + 1,
        "declaration adds only the one risky owner_open key"
    );
    for name in original {
        assert!(d.keys.iter().any(|k| k.name == name));
    }
    let expected = KeyDecl::new(
        KEY,
        Value::Bool(false),
        Value::Bool(false),
        CompareRule::FalseIsStricter,
    )
    .at(&[PlaceKind::Vault])
    .risky();
    assert!(d.keys.contains(&expected));

    let power = setting_key_power(&KEY).expect("valid setting key power");
    assert!(!d.grant_asked.powers.contains(&power));
    for preset in &d.words.role_presets {
        assert!(
            !preset.powers.contains(&power),
            "no role preset carries the risky opening key"
        );
        if preset.role == roles::ADMIN {
            assert!(preset.powers.contains(&verbs::CASES_AUDIT));
        } else {
            assert!(!preset.powers.contains(&verbs::CASES_AUDIT));
        }
    }
    assert!(d.kinds.iter().any(|k| k.name == kinds::CASES));
    d
}

fn open_vault() -> Vault {
    let d = check_declaration();
    let (bench_decl, bench_body) = bench();
    let (caller_decl, caller_body) = calling_pack::calling(verbs::CASES_AUDIT);
    let mut v = Vault::open(
        Build::default()
            .with_pack(d.clone(), body())
            .with_pack(bench_decl.clone(), bench_body)
            .with_pack(
                proofs_test_client::declaration(),
                proofs_test_client::body(),
            )
            .with_pack(pack_tasks::declaration(), pack_tasks::body())
            .with_pack(caller_decl.clone(), caller_body),
    );
    for decl in [
        d,
        bench_decl,
        proofs_test_client::declaration(),
        pack_tasks::declaration(),
        caller_decl,
    ] {
        v.install(&decl);
    }
    v.never_ask_for_reversible_work();
    // Give the nested-call test pack read reach at home() so inner CASES_AUDIT reaches the cohort
    // and tests Owner-access isolation rather than missing read scope.
    v.give(
        pack_holder(&calling_pack::PACK),
        None,
        &[powers::READ],
        Reach::At(home()),
    );
    v
}

fn note(v: &mut Vault, text: &str, place: Place) -> RowKey {
    let out: PutOutput = v.owner(
        proofs_test_client::verbs::PUT,
        &PutArgs {
            text: text.to_string(),
        },
        place,
    );
    record_key(RecordId(out.note))
}

fn gap_subject(v: &mut Vault, place: Place) -> EntityId {
    let input = PutEntityInput {
        kind: BENCH_ENTITY,
        origin: b"origin:gap-subject".to_vec(),
        label: "gap subject".into(),
        fields: BTreeMap::new(),
        level: level::PRIVATE,
        written_from: Vec::new(),
    };
    let frame = ActInput {
        place: Some(place),
        args: encode(&input),
        ..ActInput::default()
    };
    let key: RowKey = decode(&done(v.owner_frame(PUT_ENTITY, frame, place), &PUT_ENTITY).0);
    EntityId(Id::from_stored(&key.key).expect("entity id"))
}

fn gap_row(v: &mut Vault, subject: EntityId, tag: &str, place: Place) -> RowKey {
    let input = StateClaimInput {
        kind: TABLE_CLAIM,
        subject,
        predicate: Name::new("bench.gap_note"),
        value: format!("claim value {tag}"),
        holds: Window::ALWAYS,
        source: Source::UserStated,
        stake: Stake::Ordinary,
        level: level::PRIVATE,
        written_from: Vec::new(),
        origin: format!("origin:claim:{tag}").into_bytes(),
    };
    let frame = ActInput {
        place: Some(place),
        args: encode(&input),
        ..ActInput::default()
    };
    decode(&done(v.owner_frame(STATE_CLAIM, frame, place), &STATE_CLAIM).0)
}

fn give(v: &mut Vault, who: LetIn, role: Option<Name>, powers: &[Name]) -> GrantId {
    let args = Give::new(
        Holder::person(who.person),
        role,
        powers.iter().cloned().collect(),
        Reach::Vault,
        GrantKind::Ordinary,
    );
    let (_, receipt) = done(
        v.owner_answer(grant::GIVE, &args, core_vault::log::log_place()),
        &grant::GIVE,
    );
    GrantId::of(&[&receipt.acts[0].0.to_stored()])
}

fn take_back(v: &mut Vault, grant_id: GrantId) {
    let answer = v.owner_answer(
        grant::TAKE_BACK,
        &TakeBack { grant: grant_id },
        core_vault::log::log_place(),
    );
    v.done_or_confirmed(answer, &grant::TAKE_BACK);
}

fn set_open(v: &mut Vault, open: bool) {
    let answer = v.set(None, KEY, Value::Bool(open));
    v.done_or_confirmed(answer, &setting::SET);
}

fn open_campaign(v: &mut Vault, thing: &RowKey, goal: &RowKey) -> Id {
    let opened: CampaignState = v.owner(
        verbs::OPEN,
        &OpenArgs {
            target: Target {
                filler: BENCH,
                thing: thing.clone(),
            },
            goal: goal.clone(),
            goal_revision: 1,
            axes: vec![GoalAxis {
                name: "quality".into(),
                kind: AxisKind::Primary,
                from: AxisFrom::Cases,
            }],
            incumbent: INCUMBENT,
            scorer: Scorer::Digest,
            axis_filler: None,
            replaces: None,
        },
        home(),
    );
    opened.campaign
}

fn seal_cohort(v: &mut Vault, cohort: Id) {
    let answer = v.owner_answer(verbs::CASES_SEAL, &CohortRef { cohort }, home());
    v.done_or_confirmed(answer, &verbs::CASES_SEAL);
}

fn stored_receipt(v: &mut Vault, id: Id) -> Receipt {
    let rows: BTreeMap<_, _> = v.stored_rows().into_iter().collect();
    v.reopen();
    rows[&RowKey::by_id(TABLE_RECEIPT, id)]
        .read_in_form()
        .expect("stored receipt")
}

fn assert_audit_ok(
    v: &mut Vault,
    who: Option<LetIn>,
    cohort: Id,
    expected_audit: CutAudit,
    expected_flags: &[(&RowKey, &RowKey)],
    expected_under: &[Id],
) -> CutAuditShown {
    let (actor_id, answer) = match who {
        Some(person) => (
            person.person.0,
            v.call_signed(
                &person.key,
                verbs::CASES_AUDIT,
                &CohortRef { cohort },
                home(),
            ),
        ),
        None => (
            v.owner_person().0,
            v.owner_answer(verbs::CASES_AUDIT, &CohortRef { cohort }, home()),
        ),
    };
    let (bytes, receipt) = done(answer, &verbs::CASES_AUDIT);
    let shown: CutAuditShown = decode(&bytes);
    assert_eq!(shown.audit, expected_audit);
    assert_eq!(shown.flags.len(), expected_flags.len());
    for (flag, (member, other)) in shown.flags.iter().zip(expected_flags) {
        let NearCopy {
            member: m,
            other: o,
            intersection,
            union,
        } = flag;
        assert_eq!(m, *member);
        assert_eq!(o, *other);
        assert!(*intersection > 0 && *intersection <= *union);
    }
    let stored = stored_receipt(v, receipt.id.0);
    assert_eq!(stored.actor, Holder::person(actor_id));
    assert_eq!(stored.for_whom, stored.actor);
    assert_eq!(stored.verb, verbs::CASES_AUDIT);
    assert_eq!(stored.end, ReceiptEnd::Applied);
    assert_eq!(stored.outer, None);
    assert_eq!(stored.under, expected_under);
    shown
}

fn assert_audit_closed(v: &mut Vault, who: LetIn, cohort: Id, ordinary: Id) {
    let (denial, receipt) = refused_with_receipt(v.call_signed(
        &who.key,
        verbs::CASES_AUDIT,
        &CohortRef { cohort },
        home(),
    ));
    assert_eq!(denial.word, words::AUDIT_IS_THE_ASSESSORS, "{denial}");
    let receipt = receipt.expect("refusal receipt");
    assert_eq!(receipt.end, ReceiptEnd::Refused);
    assert_eq!(receipt.actor, Holder::person(who.person));
    assert_eq!(receipt.verb, verbs::CASES_AUDIT);
    assert_eq!(receipt.under, [ordinary]);
}

fn assert_nested_audit(
    v: &mut Vault,
    who: Option<LetIn>,
    cohort: Id,
    expected_refusal: Option<Name>,
    expected_audit: Option<CutAudit>,
) {
    let answer = match who {
        Some(person) => v.call_signed(
            &person.key,
            calling_pack::CALL,
            &CohortRef { cohort },
            home(),
        ),
        None => v.owner_answer(calling_pack::CALL, &CohortRef { cohort }, home()),
    };
    let (bytes, outer) = done(answer, &calling_pack::CALL);
    assert_eq!(outer.under.len(), 1);
    let called: calling_pack::Called = decode(&bytes);
    assert_eq!(called.verb, verbs::CASES_AUDIT);
    match expected_refusal {
        Some(word) => {
            assert_eq!(called.refused.as_deref(), Some(word.as_str()));
            assert_eq!(called.done, None);
        }
        None => {
            assert_eq!(called.refused, None);
            let shown: CutAuditShown = decode(&called.done.expect("nested audit output"));
            assert_eq!(shown.audit, expected_audit.expect("expected audit"));
        }
    }
}

fn assert_cases_get_masked(
    v: &mut Vault,
    who: Option<LetIn>,
    held_out: Id,
    dev: Id,
    dev_cases: usize,
) {
    let call_get = |v: &mut Vault, cohort: Id| -> CohortShown {
        match who {
            Some(person) => v.done_by(
                Some(person.key),
                verbs::CASES_GET,
                &CohortRef { cohort },
                home(),
            ),
            None => v.owner(verbs::CASES_GET, &CohortRef { cohort }, home()),
        }
    };
    let sealed_seen = call_get(v, held_out);
    assert!(sealed_seen.state.sealed);
    assert!(
        sealed_seen.cases.is_empty(),
        "cases.get never discloses sealed cases"
    );
    assert!(sealed_seen.flags.is_empty());
    assert_eq!(
        (
            sealed_seen.audit.comparisons,
            sealed_seen.audit.flagged,
            sealed_seen.audit.gaps
        ),
        (0, 0, 0)
    );
    let dev_seen = call_get(v, dev);
    assert_eq!(dev_seen.cases.len(), dev_cases);
    assert!(
        dev_seen.flags.is_empty(),
        "cases.get never lists flags against sealed cohorts"
    );
    assert_eq!(
        (
            dev_seen.audit.comparisons,
            dev_seen.audit.flagged,
            dev_seen.audit.gaps
        ),
        (0, 0, 0)
    );
    assert_eq!(
        (
            dev_seen.audit.shingle_size,
            dev_seen.audit.threshold_per_mille
        ),
        (5, 800)
    );
}

#[test]
fn owner_key_audit() {
    let mut v = open_vault();
    let owner_holder = Holder::person(v.owner_person());
    let shown: grant::Shown = v.owner(grant::SHOW, &(), core_vault::log::log_place());
    let (owner_root, _) = shown
        .grants
        .iter()
        .find(|(g, state)| {
            g.holder == owner_holder
                && g.role == Some(roles::OWNER)
                && *state == GrantState::Standing
        })
        .expect("standing Owner root grant");
    let owner_root_id = owner_root.id.0;

    // Two distinct targets and goals at home(); one private sealed source at elsewhere().
    let thing = note(&mut v, "primary target skill", home());
    let goal = note(&mut v, "primary goal", home());
    let other_thing = note(&mut v, "secondary target skill", home());
    let other_goal = note(&mut v, "secondary goal", home());

    let sealed_text = "summarise the meeting notes of the roadmap review for the whole team now";
    let near_copy_text =
        "summarise the meeting notes of the roadmap review for the whole team today";

    let sealed_public = note(&mut v, sealed_text, home());
    let sealed_private = note(&mut v, sealed_text, elsewhere());
    let other_sealed = note(&mut v, sealed_text, home());

    // Owner cuts and seals the held-out cohort for `thing` (one public source, one elsewhere source).
    let held_out: CohortState = v.owner(
        verbs::CASES_AUTHOR,
        &AuthorArgs {
            thing: thing.clone(),
            purpose: CasePurpose::HeldOut,
            cases: vec![
                CaseDraft {
                    source: sealed_public.clone(),
                    family: family(b"sealed-public"),
                    label: None,
                },
                CaseDraft {
                    source: sealed_private.clone(),
                    family: family(b"sealed-private"),
                    label: None,
                },
            ],
        },
        home(),
    );
    seal_cohort(&mut v, held_out.cohort);

    let other_held_out: CohortState = v.owner(
        verbs::CASES_AUTHOR,
        &AuthorArgs {
            thing: other_thing.clone(),
            purpose: CasePurpose::HeldOut,
            cases: vec![CaseDraft {
                source: other_sealed.clone(),
                family: family(b"other-sealed"),
                label: None,
            }],
        },
        home(),
    );
    seal_cohort(&mut v, other_held_out.cohort);

    // Actors (invented neutral personas):
    // - cutter: cuts `cutter_dev`, writes NO candidates for `thing`.
    // - writer: writes a candidate for `thing`, cuts NO cohorts.
    // - neutral: writes a candidate only for `other_thing`, cuts NO cohorts for `thing`.
    // - agent_cutter: eligible agent who cuts `agent_dev`.
    let cutter = v.let_in("Cutter", Some(home()));
    let writer = v.let_in("Writer", Some(home()));
    let neutral = v.let_in("Assessor", Some(home()));
    let agent_cutter = v.let_in_agent("AgentCutter", Some(home()));
    let machine = v.host().gate().machine();
    let named_agent = v.owner_answer(
        NAME_AGENT,
        &(agent_cutter.person.0, machine, None::<Id>),
        core_vault::log::log_place(),
    );
    v.done_or_confirmed(named_agent, &NAME_AGENT);

    let cutter_ord = give(
        &mut v,
        cutter,
        None,
        &[verbs::CASES_AUTHOR, verbs::CASES_AUDIT, calling_pack::CALL],
    )
    .0;
    let writer_ord = give(
        &mut v,
        writer,
        None,
        &[verbs::FORK, verbs::CASES_AUDIT, calling_pack::CALL],
    )
    .0;
    let neutral_ord = give(
        &mut v,
        neutral,
        None,
        &[verbs::FORK, verbs::CASES_AUDIT, calling_pack::CALL],
    )
    .0;
    let agent_ord = give(
        &mut v,
        agent_cutter,
        None,
        &[verbs::CASES_AUTHOR, verbs::CASES_AUDIT, calling_pack::CALL],
    )
    .0;

    let subject = gap_subject(&mut v, home());

    // 1. Cutter cuts `cutter_dev` (one near-copy probe + one non-text gap source).
    let probe_cutter = note(&mut v, near_copy_text, home());
    let gap_cutter = gap_row(&mut v, subject, "gap-cutter", home());
    let cutter_dev: CohortState = v.done_by(
        Some(cutter.key),
        verbs::CASES_AUTHOR,
        &AuthorArgs {
            thing: thing.clone(),
            purpose: CasePurpose::Development,
            cases: vec![
                CaseDraft {
                    source: probe_cutter.clone(),
                    family: family(b"cutter-probe"),
                    label: None,
                },
                CaseDraft {
                    source: gap_cutter,
                    family: family(b"cutter-gap"),
                    label: None,
                },
            ],
        },
        home(),
    );
    let expected_cutter_audit = CutAudit {
        comparisons: 1,
        flagged: 1,
        gaps: 1,
        shingle_size: 5,
        threshold_per_mille: 800,
    };

    // 2. Owner cuts `owner_dev` (one probe matching BOTH sealed_public and sealed_private + one gap).
    let probe_owner = note(&mut v, near_copy_text, home());
    let gap_owner = gap_row(&mut v, subject, "gap-owner", home());
    let owner_dev: CohortState = v.owner(
        verbs::CASES_AUTHOR,
        &AuthorArgs {
            thing: thing.clone(),
            purpose: CasePurpose::Development,
            cases: vec![
                CaseDraft {
                    source: probe_owner.clone(),
                    family: family(b"owner-probe"),
                    label: None,
                },
                CaseDraft {
                    source: gap_owner,
                    family: family(b"owner-gap"),
                    label: None,
                },
            ],
        },
        home(),
    );
    let expected_owner_audit = CutAudit {
        comparisons: 2,
        flagged: 2,
        gaps: 1,
        shingle_size: 5,
        threshold_per_mille: 800,
    };

    // 3. Owner cuts `other_dev` on `other_thing` so writer's ordinary power can be verified after revoke.
    let probe_other = note(&mut v, near_copy_text, home());
    let other_dev: CohortState = v.owner(
        verbs::CASES_AUTHOR,
        &AuthorArgs {
            thing: other_thing.clone(),
            purpose: CasePurpose::Development,
            cases: vec![CaseDraft {
                source: probe_other.clone(),
                family: family(b"other-probe"),
                label: None,
            }],
        },
        home(),
    );
    let expected_other_audit = CutAudit {
        comparisons: 1,
        flagged: 1,
        gaps: 0,
        shingle_size: 5,
        threshold_per_mille: 800,
    };

    // 4. Agent cutter cuts `agent_dev` on `thing`.
    let probe_agent = note(&mut v, near_copy_text, home());
    let gap_agent = gap_row(&mut v, subject, "gap-agent", home());
    let agent_dev: CohortState = v.done_by(
        Some(agent_cutter.key),
        verbs::CASES_AUTHOR,
        &AuthorArgs {
            thing: thing.clone(),
            purpose: CasePurpose::Development,
            cases: vec![
                CaseDraft {
                    source: probe_agent.clone(),
                    family: family(b"agent-probe"),
                    label: None,
                },
                CaseDraft {
                    source: gap_agent,
                    family: family(b"agent-gap"),
                    label: None,
                },
            ],
        },
        home(),
    );
    let expected_agent_audit = CutAudit {
        comparisons: 1,
        flagged: 1,
        gaps: 1,
        shingle_size: 5,
        threshold_per_mille: 800,
    };

    // 5. Independent candidate writer forks a candidate on `thing`; neutral forks only on `other_thing`.
    let campaign = open_campaign(&mut v, &thing, &goal);
    let writer_change = note(&mut v, "candidate change for primary thing", home());
    let _: CandidateState = v.done_by(
        Some(writer.key),
        verbs::FORK,
        &ForkArgs {
            campaign,
            parent: INCUMBENT,
            change: Some(writer_change),
        },
        home(),
    );
    let other_campaign = open_campaign(&mut v, &other_thing, &other_goal);
    let neutral_change = note(&mut v, "candidate change for secondary thing", home());
    let _: CandidateState = v.done_by(
        Some(neutral.key),
        verbs::FORK,
        &ForkArgs {
            campaign: other_campaign,
            parent: INCUMBENT,
            change: Some(neutral_change),
        },
        home(),
    );

    let owner_all_flags = if sealed_public < sealed_private {
        vec![
            (&probe_owner, &sealed_public),
            (&probe_owner, &sealed_private),
        ]
    } else {
        vec![
            (&probe_owner, &sealed_private),
            (&probe_owner, &sealed_public),
        ]
    };

    // --- Matrix 1: Owner direct -> original result & identity, no named Grant slot ---
    // Owner cut `owner_dev` directly, so this exercises the Owner-direct branch.
    assert_audit_ok(
        &mut v,
        None,
        owner_dev.cohort,
        expected_owner_audit,
        &owner_all_flags,
        &[owner_root_id],
    );
    assert_audit_ok(
        &mut v,
        None,
        cutter_dev.cohort,
        expected_cutter_audit,
        &[(&probe_cutter, &sealed_public)],
        &[owner_root_id],
    );
    assert_cases_get_masked(&mut v, None, held_out.cohort, owner_dev.cohort, 2);

    // --- Neutral assessor & boundary checks without K ---
    // Neutral sees both `cutter_dev` and `owner_dev` (with only view-eligible flag, never `sealed_private`),
    // even though neutral wrote a candidate for `other_thing`.
    assert_audit_ok(
        &mut v,
        Some(neutral),
        cutter_dev.cohort,
        expected_cutter_audit,
        &[(&probe_cutter, &sealed_public)],
        &[neutral_ord],
    );
    assert_audit_ok(
        &mut v,
        Some(neutral),
        owner_dev.cohort,
        expected_owner_audit,
        &[(&probe_owner, &sealed_public)],
        &[neutral_ord],
    );
    // Cutter is neutral on `owner_dev` (cut by Owner, and cutter wrote no candidate for `thing`).
    assert_audit_ok(
        &mut v,
        Some(cutter),
        owner_dev.cohort,
        expected_owner_audit,
        &[(&probe_owner, &sealed_public)],
        &[cutter_ord],
    );
    // Ordinary nested call by neutral succeeds without any opening.
    assert_nested_audit(
        &mut v,
        Some(neutral),
        cutter_dev.cohort,
        None,
        Some(expected_cutter_audit),
    );

    // --- Unknown cut & wrong place comparison ---
    let unknown_cohort = Id::of(TEST, &[b"no-such-cohort"]);
    for who in [None, Some(neutral), Some(cutter), Some(writer)] {
        let answer = match who {
            Some(p) => v.call_signed(
                &p.key,
                verbs::CASES_AUDIT,
                &CohortRef {
                    cohort: unknown_cohort,
                },
                home(),
            ),
            None => v.owner_answer(
                verbs::CASES_AUDIT,
                &CohortRef {
                    cohort: unknown_cohort,
                },
                home(),
            ),
        };
        assert_eq!(refused(answer).word, words::NO_SUCH_COHORT);
    }
    assert_eq!(
        refused(v.call_signed(
            &cutter.key,
            verbs::CASES_AUDIT,
            &CohortRef {
                cohort: cutter_dev.cohort
            },
            elsewhere(),
        ))
        .word,
        words::NO_SUCH_COHORT
    );

    // --- Matrix 2: Excluded non-Owners with ordinary power from Owner, no K -> closed ---
    assert_audit_closed(&mut v, cutter, cutter_dev.cohort, cutter_ord);
    assert_audit_closed(&mut v, writer, owner_dev.cohort, writer_ord);
    assert_audit_closed(&mut v, writer, cutter_dev.cohort, writer_ord);
    assert_audit_closed(&mut v, writer, held_out.cohort, writer_ord);
    assert_audit_closed(&mut v, agent_cutter, agent_dev.cohort, agent_ord);
    assert_cases_get_masked(&mut v, Some(cutter), held_out.cohort, cutter_dev.cohort, 2);
    assert_cases_get_masked(&mut v, Some(writer), held_out.cohort, owner_dev.cohort, 2);

    // --- Matrix 7a: Sibling key separation ---
    let sibling_key = owner_open_key("vault.receipts").expect("sibling owner_open key");
    let sibling_power = setting_key_power(&sibling_key).expect("sibling key power");
    give(&mut v, cutter, None, &[sibling_power.clone()]);
    give(&mut v, writer, None, &[sibling_power]);
    assert_audit_closed(&mut v, cutter, cutter_dev.cohort, cutter_ord);
    assert_audit_closed(&mut v, writer, owner_dev.cohort, writer_ord);

    // --- Matrix 4: Distinct non-Owner attempting to grant setting.key.<K> -> closed ---
    let key_power = setting_key_power(&KEY).expect("opening key power");
    let intermediary = v.let_in("Intermediary", Some(home()));
    give(
        &mut v,
        intermediary,
        Some(roles::MEMBER),
        &[powers::GIVE, key_power.clone()],
    );
    for recipient in [cutter, writer] {
        let pass = Give::new(
            Holder::person(recipient.person),
            None,
            [key_power.clone()].into(),
            Reach::Vault,
            GrantKind::Ordinary,
        );
        let (_, passed) = done(
            v.call_signed(
                &intermediary.key,
                grant::GIVE,
                &pass,
                core_vault::log::log_place(),
            ),
            &grant::GIVE,
        );
        assert_eq!(passed.actor, Holder::person(intermediary.person));
    }
    assert_audit_closed(&mut v, cutter, cutter_dev.cohort, cutter_ord);
    assert_audit_closed(&mut v, writer, owner_dev.cohort, writer_ord);

    // --- Matrix 3: Separate direct Owner Grant naming setting.key.<K> -> opens ---
    let cutter_opening = give(&mut v, cutter, None, &[key_power.clone()]);
    let writer_opening = give(&mut v, writer, None, &[key_power.clone()]);
    let agent_opening = give(&mut v, agent_cutter, None, &[key_power]);

    assert_audit_ok(
        &mut v,
        Some(cutter),
        cutter_dev.cohort,
        expected_cutter_audit,
        &[(&probe_cutter, &sealed_public)],
        &[cutter_ord, cutter_opening.0],
    );
    // Independent candidate writer sees nonempty audit comparisons/gaps and ONLY view-eligible flags.
    assert_audit_ok(
        &mut v,
        Some(writer),
        owner_dev.cohort,
        expected_owner_audit,
        &[(&probe_owner, &sealed_public)],
        &[writer_ord, writer_opening.0],
    );
    // Eligible agent opens its own cut with exact agent attribution and Grant basis.
    assert_audit_ok(
        &mut v,
        Some(agent_cutter),
        agent_dev.cohort,
        expected_agent_audit,
        &[(&probe_agent, &sealed_public)],
        &[agent_ord, agent_opening.0],
    );
    // Opening `cases.audit` never leaks sealed examples via `cases.get`.
    assert_cases_get_masked(&mut v, Some(cutter), held_out.cohort, cutter_dev.cohort, 2);
    assert_cases_get_masked(&mut v, Some(writer), held_out.cohort, owner_dev.cohort, 2);
    // Unknown cut still answers NO_SUCH_COHORT when opened.
    assert_eq!(
        refused(v.call_signed(
            &cutter.key,
            verbs::CASES_AUDIT,
            &CohortRef {
                cohort: unknown_cohort
            },
            home(),
        ))
        .word,
        words::NO_SUCH_COHORT
    );

    // --- Matrix 7b: Nested call isolation (Grant opening never passes through another body) ---
    assert_nested_audit(
        &mut v,
        Some(cutter),
        cutter_dev.cohort,
        Some(words::AUDIT_IS_THE_ASSESSORS),
        None,
    );
    assert_nested_audit(
        &mut v,
        Some(writer),
        owner_dev.cohort,
        Some(words::AUDIT_IS_THE_ASSESSORS),
        None,
    );
    // Owner direct also does not carry through a nested call while K = false.
    assert_nested_audit(
        &mut v,
        None,
        owner_dev.cohort,
        Some(words::AUDIT_IS_THE_ASSESSORS),
        None,
    );
    // Neutral ordinary nested call still succeeds.
    assert_nested_audit(
        &mut v,
        Some(neutral),
        owner_dev.cohort,
        None,
        Some(expected_owner_audit),
    );

    // --- Matrix 5: Owner takes back the Grant once -> closes while ordinary power stands ---
    take_back(&mut v, cutter_opening);
    take_back(&mut v, writer_opening);
    take_back(&mut v, agent_opening);

    assert_audit_closed(&mut v, cutter, cutter_dev.cohort, cutter_ord);
    assert_audit_closed(&mut v, writer, owner_dev.cohort, writer_ord);
    assert_audit_closed(&mut v, agent_cutter, agent_dev.cohort, agent_ord);
    // Ordinary power still stands for neutral cohorts:
    assert_audit_ok(
        &mut v,
        Some(cutter),
        owner_dev.cohort,
        expected_owner_audit,
        &[(&probe_owner, &sealed_public)],
        &[cutter_ord],
    );
    assert_audit_ok(
        &mut v,
        Some(writer),
        other_dev.cohort,
        expected_other_audit,
        &[(&probe_other, &other_sealed)],
        &[writer_ord],
    );

    // --- Matrix 6: Setting K = true (Change One) opens with Setting basis; K = false closes ---
    // A non-Owner cannot set the risky opening key to true.
    let non_owner_set = v.set(Some(intermediary.key), KEY, Value::Bool(true));
    let _ = refused(non_owner_set);
    assert_audit_closed(&mut v, cutter, cutter_dev.cohort, cutter_ord);

    let setting_basis = owner_open_setting_basis(&KEY);
    set_open(&mut v, true);
    assert_audit_ok(
        &mut v,
        Some(cutter),
        cutter_dev.cohort,
        expected_cutter_audit,
        &[(&probe_cutter, &sealed_public)],
        &[cutter_ord, setting_basis],
    );
    assert_audit_ok(
        &mut v,
        Some(writer),
        owner_dev.cohort,
        expected_owner_audit,
        &[(&probe_owner, &sealed_public)],
        &[writer_ord, setting_basis],
    );
    assert_audit_ok(
        &mut v,
        Some(agent_cutter),
        agent_dev.cohort,
        expected_agent_audit,
        &[(&probe_agent, &sealed_public)],
        &[agent_ord, setting_basis],
    );
    // Neutral assessor still succeeds without consuming the Setting opening basis.
    assert_audit_ok(
        &mut v,
        Some(neutral),
        owner_dev.cohort,
        expected_owner_audit,
        &[(&probe_owner, &sealed_public)],
        &[neutral_ord],
    );
    // Owner direct still uses no Setting opening basis.
    assert_audit_ok(
        &mut v,
        None,
        owner_dev.cohort,
        expected_owner_audit,
        &owner_all_flags,
        &[owner_root_id],
    );
    // Setting K = true never leaks sealed examples via `cases.get`.
    assert_cases_get_masked(&mut v, Some(writer), held_out.cohort, owner_dev.cohort, 2);

    // Setting K = false closes it again while neutral access stays intact.
    set_open(&mut v, false);
    assert_audit_closed(&mut v, cutter, cutter_dev.cohort, cutter_ord);
    assert_audit_closed(&mut v, writer, owner_dev.cohort, writer_ord);
    assert_audit_closed(&mut v, agent_cutter, agent_dev.cohort, agent_ord);
    assert_audit_ok(
        &mut v,
        Some(neutral),
        cutter_dev.cohort,
        expected_cutter_audit,
        &[(&probe_cutter, &sealed_public)],
        &[neutral_ord],
    );
}
