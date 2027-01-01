use super::*;
use core_pack_api::rows::memory::{
    EntityId, Filter, NewRecord, Query, RecordBody, Source, TABLE_ENTITY, TABLE_RECORD,
    WriteContext, record_key,
};
use core_pack_api::rows::scope::level;
use core_pack_api::rows::store::{Batch, Draft, KindDecl, ReaderRule, Shape};
use core_pack_api::{
    ActInput, Answer, BodyForm, CompiledBody, Declaration, InnerCall, NextMove, VerbDecl, Version,
    WorkTry,
};
use pack_agent_dispatch::forms::StepWork;
use pack_agent_loop::body::carry::LocalStepPlan;
use pack_agent_loop::forms::SeatEnd;
use pack_experiment_loop::forms::{
    AuthorArgs, AxisFrom, AxisKind, CampaignState, CaseDraft, CohortState, CompareBytes,
    CompareRequest, GoalAxis, Made, MakeRequest, OpenArgs, Ran, RunRequest, Scorer, Target, names,
};
use pack_experiment_loop::target;
use proofs_host::{LetIn, decode, frame, models::encode};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

const BENCH: Name = Name::new("sbench");
pub const MAKE: Name = Name::new("sbench.make");
pub const COMPARE: Name = Name::new("sbench.compare");
const RUN: Name = Name::new("sbench.run");
const VERSION: Name = Name::new("sbench.version");
const OUTPUT: Name = Name::new("sbench.output");
const RECORD: Name = Name::new("holder.record");
const DERIVED: Name = Name::new("holder.derived");
const PUT_RECORD: Name = Name::new("holder.put_record");
const PUT_DERIVED: Name = Name::new("holder.put_derived");
const ABSENT: Name = Name::new("holder.not_found");
pub const GET: Name = Name::new("holder.get");
pub const KEEP: Name = Name::new("holder.read_and_keep");
pub const LIST: Name = Name::new("holder.list");
pub const MEMORY: Name = Name::new("holder.probe_memory");
pub const CASES: Name = Name::new("holder.probe_cases");
pub const REPLAY: Name = Name::new("holder.replay_check");
pub const INCUMBENT: VersionHash = [0x22; 32];

#[derive(Default)]
pub struct Evidence {
    pub scored: BTreeSet<(VersionHash, RowKey)>,
    pub found: BTreeMap<String, Option<String>>,
    pub listed: BTreeMap<String, BTreeSet<RowKey>>,
    pub direct: BTreeSet<RowKey>,
    pub search: BTreeSet<RowKey>,
    pub cases: BTreeMap<String, (bool, usize, usize)>,
    pub replay: Vec<InnerCall>,
}

pub type Log = Arc<Mutex<Evidence>>;

fn store(
    call: &Call<'_>,
    kind: &KindDecl,
    origin: Vec<u8>,
    source: Source,
    text: String,
) -> Result<(RowKey, Batch), Refusal> {
    let writer = WriteContext {
        writer: call.core.memory().writer().unwrap(),
        at: call.cx.at,
    };
    let record = NewRecord {
        place: call.cx.place,
        text,
        fields: BTreeMap::new(),
        source,
        level: level::PRIVATE,
        written_from: Vec::new(),
        origin,
        occurred: None,
    };
    let (id, batch) = call
        .core
        .memory()
        .put_record(call.view, kind, &writer, record)?;
    Ok((record_key(id), batch))
}

pub fn version(parents: &[VersionHash], change: &Option<RowKey>) -> VersionHash {
    let parents = postcard::to_allocvec(parents).unwrap();
    let change = postcard::to_allocvec(change).unwrap();
    *Id::of(
        Purpose::new("dispatch.runs.writer.sbench"),
        &[&parents, &change],
    )
    .as_bytes()
}

fn bench(log: Log) -> (Declaration, impl CompiledBody + Send + Sync) {
    const FX: Name = Name::new("sbench.rows");
    let mut d = Declaration::new(BENCH, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    let output = KindDecl::new(OUTPUT, TABLE_RECORD, Shape::Record);
    d.kinds = vec![
        KindDecl::new(VERSION, VERSION, Shape::Table),
        output.clone(),
    ];
    d.effects = vec![effect(FX)];
    d.verbs = vec![
        write(MAKE, names::MAKE_REQUEST, names::MADE, &[FX]).filling(target::PORT, target::MAKE),
        write(RUN, names::RUN_REQUEST, names::RAN, &[FX]).filling(target::PORT, target::RUN),
        VerbDecl::read(COMPARE, names::COMPARE_REQUEST, names::COMPARE_BYTES)
            .filling(target::PORT, target::COMPARE),
    ];
    d.ports_filled = vec![target::PORT];
    d.grant_asked.powers = [MAKE, RUN, COMPARE, powers::READ].into_iter().collect();

    let body = probe(&d, move |call| {
        let compared = |hash: &VersionHash| {
            call.view
                .get(&RowKey::new(VERSION, hash.to_vec()))
                .map_or_else(|| hash.to_vec(), |row| row.read::<Vec<u8>>().unwrap())
        };
        if call.name == &MAKE {
            let req: MakeRequest = call.args();
            let hash = version(&req.parents, &req.change);
            let kept = if req.change.is_none() {
                compared(&req.parents[0])
            } else {
                hash.to_vec()
            };
            let key = RowKey::new(VERSION, hash.to_vec());
            let draft = Draft::of(key.clone(), VERSION, call.cx.place, &kept);
            return Ok(Answer {
                batch: Batch::new().put(draft),
                ..answer(&Made { hash, version: key })
            });
        }
        if call.name == &COMPARE {
            let req: CompareRequest = call.args();
            return Ok(answer(&CompareBytes {
                bytes: compared(&req.version),
            }));
        }
        assert_eq!(call.name, &RUN);
        let req: RunRequest = call.args();
        if visible(&call, &req.case) {
            log.lock()
                .unwrap()
                .scored
                .insert((req.version, req.case.clone()));
        }
        let text = if req.version == INCUMBENT {
            "incumbent-fail"
        } else {
            "candidate-pass"
        };
        let origin = postcard::to_allocvec(&(req.version, &req.case, call.cx.act)).unwrap();
        let (key, batch) = store(&call, &output, origin, Source::ToolOutput, text.into())?;
        Ok(Answer {
            batch,
            ..answer(&Ran {
                output: key,
                digest: output_digest(text),
                measures: vec![],
            })
        })
    });
    (d, body)
}

fn visible(call: &Call<'_>, key: &RowKey) -> bool {
    if key.table == TABLE_ENTITY {
        let entity = EntityId(Id::from_stored(&key.key).unwrap());
        call.core
            .memory()
            .read_document(call.view, entity)
            .is_some()
    } else {
        call.view.get(key).is_some()
    }
}

fn holder(log: Log) -> (Declaration, impl CompiledBody + Send + Sync) {
    const FX: Name = Name::new("holder.rows");
    const FORM: Name = Name::new("holder.form.none");
    let mut d = Declaration::new(Name::new("holder"), Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    let record = KindDecl::new(RECORD, TABLE_RECORD, Shape::Record);
    let derived =
        KindDecl::new(DERIVED, DERIVED, Shape::Table).read_by(ReaderRule::ReadersOfSources);
    d.kinds = vec![record.clone(), derived.clone()];
    d.effects = vec![effect(FX)];
    d.verbs = [PUT_RECORD, PUT_DERIVED, KEEP, REPLAY]
        .map(|v| write(v, FORM, FORM, &[FX]))
        .into();
    d.verbs
        .extend([GET, LIST, MEMORY, CASES].map(|v| VerbDecl::read(v, FORM, FORM)));
    d.grant_asked.powers = d
        .verbs
        .iter()
        .map(|v| v.name.clone())
        .chain([exp::CASES_GET, powers::READ])
        .collect();
    d.words.error_words = vec![ABSENT];
    let body = probe(&d, move |call| {
        let Call {
            name,
            cx,
            core,
            view,
            ..
        } = call;
        if name == &PUT_RECORD {
            let (origin, text) = call.args();
            let (key, batch) = store(&call, &record, origin, Source::UserStated, text)?;
            return Ok(Answer {
                batch,
                ..answer(&key)
            });
        }
        if name == &PUT_DERIVED {
            let (id, from, text): (Vec<u8>, RowKey, String) = call.args();
            let writer = WriteContext {
                writer: core.memory().writer().unwrap(),
                at: cx.at,
            };
            let key = RowKey::new(DERIVED, id);
            let draft = Draft::of(key.clone(), DERIVED, cx.place, &text);
            let batch = core
                .memory()
                .put_table_row(view, &derived, &writer, draft, &[from])?;
            return Ok(Answer {
                batch,
                ..answer(&key)
            });
        }
        if name == &GET || name == &KEEP {
            let (tag, key): (String, RowKey) = call.args();
            let text = view.get(&key).map(|row| {
                if key.table == TABLE_RECORD {
                    row.read::<RecordBody>().unwrap().text
                } else {
                    row.read::<String>().unwrap()
                }
            });
            log.lock().unwrap().found.insert(tag, text.clone());
            return text
                .map(|text| answer(&text))
                .ok_or_else(|| Refusal::new(ABSENT, "holder row absent"));
        }
        if name == &LIST {
            let filter = Filter {
                kinds: vec![RECORD],
                ..Filter::default()
            };
            let records = core.memory().read_rows(view, &TABLE_RECORD, &filter, 64);
            let derived = view
                .scan(&DERIVED, b"")
                .into_iter()
                .map(|(key, _)| RowKey::new(DERIVED, key));
            let keys: BTreeSet<_> = records
                .into_iter()
                .map(|seen| seen.key)
                .chain(derived)
                .collect();
            let out = answer(&keys);
            log.lock().unwrap().listed.insert(call.args(), keys);
            return Ok(out);
        }
        if name == &MEMORY {
            let keys: Vec<RowKey> = call.args();
            let direct: BTreeSet<_> = keys.into_iter().filter(|key| visible(&call, key)).collect();
            let query = Query {
                words: Some("harbour".into()),
                vector: None,
                vector_space: None,
                tables: vec![],
                limit: 64,
                inside: vec![],
            };
            let mut search = BTreeSet::new();
            core.memory().search_each(view, &query, &mut |hit| {
                search.insert(hit.hit.row);
                true
            });
            let out = answer(&(&direct, &search));
            let mut evidence = log.lock().unwrap();
            evidence.direct = direct;
            evidence.search = search;
            return Ok(out);
        }
        if name == &CASES {
            let (tag, cohort): (String, CohortRef) = call.args();
            let ask = frame(encode(&cohort));
            let got = core.call_verb(&exp::CASES_GET, &ask);
            let InnerCall::Done(output) = got else {
                panic!("expected visible cohort metadata: {got:?}")
            };
            let shown: CohortShown = decode(&output);
            log.lock().unwrap().cases.insert(
                tag,
                (shown.state.retired, shown.cases.len(), shown.flags.len()),
            );
            return Ok(Answer {
                output,
                ..Answer::default()
            });
        }
        assert_eq!(name, &REPLAY);
        let key: RowKey = call.args();
        let ask = frame(encode(&("inner", key)));
        let result = core.call_verb(&KEEP, &ask);
        let committed = matches!(result, InnerCall::Done(_));
        log.lock().unwrap().replay.push(result);
        if committed {
            // Leave the nested read committed and its parent unsettled until redelivery.
            Err(Refusal::new(ABSENT, "abort after committed inner read"))
        } else {
            Ok(Answer::default())
        }
    });
    (d, body)
}

pub fn vault(
    script: &ScriptedSeat,
    log: &Log,
    dispatch: impl CompiledBody + Send + Sync + 'static,
) -> Vault {
    let (bench, scorer) = bench(log.clone());
    let (holder, reader) = holder(log.clone());
    let build = scripted(script.clone(), dispatch)
        .with_pack(
            pack_experiment_loop::declaration(),
            pack_experiment_loop::body(),
        )
        .with_pack(bench, scorer)
        .with_pack(holder, reader);
    installed(build)
}

pub fn replay_dispatch() -> impl CompiledBody + Send + Sync {
    let dispatch = pack_agent_dispatch::body();
    let parked = Mutex::new(None);
    probe(&pack_agent_dispatch::declaration(), move |call| {
        let run = |bytes| dispatch.call(call.name, call.cx, call.view, bytes, call.core);
        if call.name != &dispatch::STEP {
            return run(call.input);
        }
        let mut tried = WorkTry::read(call.input)?;
        let mut work: StepWork = decode(&tried.bytes);
        if work.need.as_str() != "dispatch.replay" || tried.left.is_none() {
            return run(call.input);
        }
        let mut prior = parked.lock().unwrap();
        if let Some(previous) = prior.take() {
            // A fresh seat fill, with the same continuation and therefore the same forwarded CallId.
            assert_eq!(tried.left.as_ref(), Some(&previous));
            work.need = Name::new("dispatch.replay.try2");
            tried.bytes = encode(&work);
            let mut input: ActInput = decode(call.input);
            input.args = encode(&tried);
            return run(&input.encode());
        }
        let mut out = run(call.input)?;
        let NextMove::TryAgainAfter { left, .. } = &mut out.next else {
            panic!("expected park")
        };
        *left = tried.left.unwrap();
        *prior = Some(left.clone());
        Ok(out)
    })
}

pub struct Campaign {
    pub id: Id,
    pub change: RowKey,
    pub prompt: RowKey,
    thing: RowKey,
    curator: LetIn,
}

impl Campaign {
    pub fn open(vault: &mut Vault) -> Self {
        let goal = create_note(vault, "Goal", "improve quality", home());
        let thing = create_note(vault, "Thing", "skill v0", home());
        let prompt = create_note(vault, "Prompt", "improve the skill", home());
        let change = create_note(vault, "Change", "better prompt", home());
        let args = OpenArgs {
            target: Target {
                filler: BENCH,
                thing: thing.clone(),
            },
            goal,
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
        };
        let state: CampaignState = vault.owner(exp::OPEN, &args, home());
        let curator = vault.let_in("Curator", Some(home()));
        vault.give(
            Holder::person(curator.person),
            None,
            &[exp::CASES_AUTHOR, exp::CASES_SEAL, powers::READ],
            Reach::Vault,
        );
        Campaign {
            id: state.campaign,
            thing,
            curator,
            prompt,
            change,
        }
    }

    pub fn cut(
        &self,
        vault: &mut Vault,
        purpose: CasePurpose,
        sources: &[&RowKey],
        label: Option<VersionHash>,
    ) -> CohortRef {
        let cases = sources
            .iter()
            .map(|source| CaseDraft {
                source: (*source).clone(),
                family: Id::of(Purpose::new("dispatch.runs.writer.family"), &[&source.key]),
                label,
            })
            .collect();
        let args = AuthorArgs {
            thing: self.thing.clone(),
            purpose,
            cases,
        };
        let cut: CohortState =
            vault.done_by(Some(self.curator.key), exp::CASES_AUTHOR, &args, home());
        CohortRef { cohort: cut.cohort }
    }

    pub fn seal(&self, vault: &mut Vault, cohort: &CohortRef) {
        let answer = vault.call_as(&self.curator.key, exp::CASES_SEAL, cohort, home());
        vault.done_or_confirmed(answer, &exp::CASES_SEAL);
    }

    pub fn fork(&self) -> ForkArgs {
        ForkArgs {
            campaign: self.id,
            parent: INCUMBENT,
            change: Some(self.change.clone()),
        }
    }
}

pub fn record(vault: &mut Vault, id: &str, text: &str) -> RowKey {
    vault.owner(PUT_RECORD, &(id.as_bytes(), text), home())
}

pub fn derived(vault: &mut Vault, id: &str, from: &RowKey, text: &str) -> RowKey {
    vault.owner(PUT_DERIVED, &(id.as_bytes(), from, text), home())
}

pub fn call(verb: Name, args: &impl Serialize) -> LocalStepPlan {
    step(verb, encode(args), home())
}

pub fn wait(mut action: LocalStepPlan, after_ms: u64, marker: &str) -> LocalStepPlan {
    action.end = SeatEnd::Parked {
        after_ms,
        left: marker.as_bytes().to_vec(),
    };
    action
}
pub fn last(mut action: LocalStepPlan) -> LocalStepPlan {
    action.end = SeatEnd::Ended;
    action
}

pub fn child(
    script: &ScriptedSeat,
    asker: Id,
    saved: &Saved,
    prompt: &RowKey,
    need: &'static str,
    steps: Vec<LocalStepPlan>,
) -> SpawnArgs {
    let key = Id::of(Purpose::new("dispatch.runs.writer"), &[need.as_bytes()]);
    script.script_child(child_id(&asker, &key), steps);
    SpawnArgs {
        need: Name::new(need),
        id: Some(key),
        ..named(&saved.made, prompt)
    }
}

pub fn launch(vault: &mut Vault, args: SpawnArgs) {
    let owner = vault.owner_person().0;
    assert_eq!(
        start_child(vault, None, &args, home()).child,
        child_id(&owner, &args.id.unwrap())
    );
}
