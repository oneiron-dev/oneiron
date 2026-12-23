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
    AxisFrom, AxisKind, CampaignState, CompareBytes, CompareRequest, ForkArgs, GoalAxis, Made,
    MakeRequest, OpenArgs, Ran, RunRequest, Scorer, Target, VersionHash, names as exp_form,
};
use pack_experiment_loop::{target as exp_target, verbs as exp_verbs};

mod sealed_source_support {
    use super::*;
    pub use core_gate::CallAnswer;
    pub use core_grant::Reach;
    pub use core_pack_api::decls::setting::Value as SettingValue;
    pub use core_pack_api::rows::memory::{
        EntityId, Filter, NewRecord, Query, RecordBody, Source, TABLE_ENTITY, TABLE_RECORD,
        WriteContext, Writer, WriterClass, record_key,
    };
    pub use core_pack_api::rows::scope::{Place, level};
    pub use core_pack_api::rows::store::ReaderRule;
    pub use core_pack_api::{AnswerNotAtHand, InnerCall, NextMove, WorkTry};
    pub use pack_agent_definitions::verbs as agentdef_verbs;
    pub use pack_agent_dispatch::verbs as dispatch_verbs;
    pub use pack_experiment_loop::forms::{
        AuthorArgs, CandidateRef, CandidateState, CaseDraft, CasePurpose, CohortRef, CohortShown,
        CohortState, ScoreArgs, VerdictAsk, VerdictWord, Verdicts, output_digest,
    };
    pub use pack_experiment_loop::keys as exp_keys;
    pub use pack_notes::forms::{EditArgs, NoteNamed};
    pub use pack_notes::verbs as note_verbs;
    pub use proofs_host::{Build, LetIn, Vault};
    pub use serde::{Deserialize, Serialize};
    pub use std::collections::{BTreeMap, BTreeSet};
    pub use std::sync::{Arc, Mutex};

    pub const SBENCH: Name = Name::new("sbench");
    pub const SBENCH_MAKE: Name = Name::new("sbench.make");
    pub const SBENCH_RUN: Name = Name::new("sbench.run");
    pub const SBENCH_COMPARE: Name = Name::new("sbench.compare");
    pub const SBENCH_VERSION: Name = Name::new("sbench.version");
    pub const SBENCH_OUTPUT: Name = Name::new("sbench.output");
    pub const SBENCH_ROWS: Name = Name::new("sbench.rows");
    pub const SBENCH_UNREADABLE: Name = Name::new("sbench.unreadable");

    pub const HOLDER: Name = Name::new("holder");
    pub const HOLDER_RECORD: Name = Name::new("holder.record");
    pub const HOLDER_DERIVED: Name = Name::new("holder.derived");
    pub const HOLDER_ROWS: Name = Name::new("holder.rows");
    pub const HOLDER_PUT_RECORD: Name = Name::new("holder.put_record");
    pub const HOLDER_PUT_DERIVED: Name = Name::new("holder.put_derived");
    pub const HOLDER_GET: Name = Name::new("holder.get");
    pub const HOLDER_READ_AND_KEEP: Name = Name::new("holder.read_and_keep");
    pub const HOLDER_LIST: Name = Name::new("holder.list");
    pub const HOLDER_PROBE_MEMORY: Name = Name::new("holder.probe_memory");
    pub const HOLDER_PROBE_CASES: Name = Name::new("holder.probe_cases");
    pub const HOLDER_REPLAY_CHECK: Name = Name::new("holder.replay_check");
    pub const HOLDER_NOT_FOUND: Name = Name::new("holder.not_found");
    pub const HOLDER_UNREADABLE: Name = Name::new("holder.unreadable");

    pub const SBENCH_INCUMBENT: VersionHash = [0x22; 32];
    pub const HOUR_MS: u64 = 3_600_000;

    #[derive(Clone, Debug, Default)]
    pub struct BenchLog {
        pub source_reads: Arc<Mutex<BTreeMap<(VersionHash, RowKey), usize>>>,
    }

    impl BenchLog {
        pub fn reads_of(&self, case: &RowKey) -> usize {
            self.source_reads
                .lock()
                .unwrap()
                .iter()
                .filter(|((_, k), _)| k == case)
                .map(|(_, c)| *c)
                .sum()
        }
    }

    pub struct ScoringBench {
        decl: Declaration,
        log: BenchLog,
    }

    pub fn scoring_bench(log: BenchLog) -> (Declaration, ScoringBench) {
        let mut d = Declaration::new(SBENCH, Version::new(0, 1, 0));
        d.body = BodyForm::Compiled;
        d.kinds = vec![
            KindDecl::new(SBENCH_VERSION, SBENCH_VERSION, Shape::Table),
            KindDecl::new(SBENCH_OUTPUT, TABLE_RECORD, Shape::Record),
        ];
        d.effects = vec![EffectDecl {
            name: SBENCH_ROWS,
            guarded: false,
        }];
        let write = |name: Name, input: Name, output: Name| {
            VerbDecl::write(
                name,
                input,
                output,
                REVERSIBLE_WORK,
                Undo::Unstated,
                &[SBENCH_ROWS],
            )
        };
        d.verbs = vec![
            write(SBENCH_MAKE, exp_form::MAKE_REQUEST, exp_form::MADE)
                .filling(exp_target::PORT, exp_target::MAKE),
            write(SBENCH_RUN, exp_form::RUN_REQUEST, exp_form::RAN)
                .filling(exp_target::PORT, exp_target::RUN),
            VerbDecl::read(
                SBENCH_COMPARE,
                exp_form::COMPARE_REQUEST,
                exp_form::COMPARE_BYTES,
            )
            .filling(exp_target::PORT, exp_target::COMPARE),
        ];
        d.ports_filled = vec![exp_target::PORT];
        d.grant_asked.powers = [SBENCH_MAKE, SBENCH_RUN, SBENCH_COMPARE, powers::READ]
            .into_iter()
            .collect();
        d.words.error_words = vec![SBENCH_UNREADABLE];
        (d.clone(), ScoringBench { decl: d, log })
    }

    impl CompiledBody for ScoringBench {
        fn pin(&self) -> Pin {
            self.decl.pin()
        }

        fn call(
            &self,
            name: &Name,
            cx: &ActContext,
            view: &dyn View,
            input: &[u8],
            core: &dyn CoreCalls,
        ) -> Result<Answer, Refusal> {
            let bad = || Refusal::new(SBENCH_UNREADABLE, "unreadable sbench request");
            let args = postcard::from_bytes::<ActInput>(input)
                .map_err(|_| bad())?
                .args;
            let compared_by = |v: &VersionHash| {
                view.get(&RowKey::new(SBENCH_VERSION, v.to_vec()))
                    .and_then(|row| row.read::<Vec<u8>>())
                    .unwrap_or_else(|| v.to_vec())
            };
            if name == &SBENCH_MAKE {
                let req: MakeRequest = postcard::from_bytes(&args).map_err(|_| bad())?;
                let hash = *Id::of(
                    Purpose::new("dispatch.runs.writer.sbench"),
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
                let key = RowKey::new(SBENCH_VERSION, hash.to_vec());
                let output = postcard::to_allocvec(&Made {
                    hash,
                    version: key.clone(),
                })
                .unwrap();
                return Ok(Answer {
                    output,
                    batch: Batch::new().put(Draft::of(key, SBENCH_VERSION, cx.place, &kept)),
                    ..Answer::default()
                });
            }
            if name == &SBENCH_COMPARE {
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
            if name == &SBENCH_RUN {
                let req: RunRequest = postcard::from_bytes(&args).map_err(|_| bad())?;
                let saw_source = if req.case.table == TABLE_ENTITY {
                    Id::from_stored(&req.case.key)
                        .and_then(|id| core.memory().read_document(view, EntityId(id)))
                        .is_some()
                } else {
                    view.get(&req.case).is_some()
                };
                if saw_source {
                    *self
                        .log
                        .source_reads
                        .lock()
                        .unwrap()
                        .entry((req.version, req.case.clone()))
                        .or_default() += 1;
                }
                let text = if req.version == SBENCH_INCUMBENT {
                    "incumbent-fail"
                } else {
                    "candidate-pass"
                };
                let digest = output_digest(text);
                let out_kind = self
                    .decl
                    .kinds
                    .iter()
                    .find(|k| k.name == SBENCH_OUTPUT)
                    .expect("sbench.output declared");
                let writer = core.memory().writer().unwrap_or(Writer {
                    id: cx.actor.id,
                    class: WriterClass::Agent,
                });
                let origin = postcard::to_allocvec(&(req.version, &req.case, cx.act)).unwrap();
                let (rec_id, batch) = core.memory().put_record(
                    view,
                    out_kind,
                    &WriteContext { writer, at: cx.at },
                    NewRecord {
                        place: cx.place,
                        text: text.to_string(),
                        fields: BTreeMap::new(),
                        source: Source::ToolOutput,
                        level: level::PRIVATE,
                        written_from: Vec::new(),
                        origin,
                        occurred: None,
                    },
                )?;
                let output = postcard::to_allocvec(&Ran {
                    output: record_key(rec_id),
                    digest,
                    measures: Vec::new(),
                })
                .unwrap();
                return Ok(Answer {
                    output,
                    batch,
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

    #[derive(Clone, Debug, Serialize, Deserialize)]
    pub struct PutHolderRecord {
        pub origin: Vec<u8>,
        pub text: String,
    }

    #[derive(Clone, Debug, Serialize, Deserialize)]
    pub struct PutHolderDerived {
        pub key: Vec<u8>,
        pub from: RowKey,
        pub text: String,
    }

    #[derive(Clone, Debug, Serialize, Deserialize)]
    pub struct HolderGetArgs {
        pub tag: String,
        pub key: RowKey,
    }

    #[derive(Clone, Debug, Serialize, Deserialize)]
    pub struct HolderListArgs {
        pub tag: String,
    }

    #[derive(Clone, Debug, Serialize, Deserialize)]
    pub struct HolderProbeArgs {
        pub tag: String,
        pub entities: Vec<RowKey>,
        pub records: Vec<RowKey>,
        pub search_words: String,
    }

    #[derive(Clone, Debug, Serialize, Deserialize)]
    pub struct HolderProbeCasesArgs {
        pub tag: String,
        pub cohort: Id,
    }

    #[derive(Clone, Debug, Serialize, Deserialize)]
    pub struct HolderReplayArgs {
        pub tag: String,
        pub key: RowKey,
    }

    #[derive(Clone, Debug, Default)]
    pub struct HolderLog {
        gets: Arc<Mutex<Vec<(String, Id, RowKey, Option<String>)>>>,
        lists: Arc<Mutex<Vec<(String, Id, BTreeSet<RowKey>)>>>,
        probes: Arc<Mutex<Vec<(String, Id, BTreeSet<RowKey>, BTreeSet<RowKey>)>>>,
        cases: Arc<Mutex<Vec<(String, Id, bool, usize, usize)>>>,
        replays: Arc<Mutex<Vec<(String, String)>>>,
    }

    impl HolderLog {
        pub fn get_result(&self, tag: &str) -> Option<String> {
            self.gets
                .lock()
                .unwrap()
                .iter()
                .find(|(t, _, _, _)| t == tag)
                .map(|(_, _, _, v)| v.clone())
                .unwrap_or_else(|| panic!("no holder.get recorded for tag {tag:?}"))
        }

        pub fn list_keys(&self, tag: &str) -> BTreeSet<RowKey> {
            self.lists
                .lock()
                .unwrap()
                .iter()
                .find(|(t, _, _)| t == tag)
                .map(|(_, _, keys)| keys.clone())
                .unwrap_or_else(|| panic!("no holder.list recorded for tag {tag:?}"))
        }

        pub fn probe_result(&self, tag: &str) -> (BTreeSet<RowKey>, BTreeSet<RowKey>) {
            self.probes
                .lock()
                .unwrap()
                .iter()
                .find(|(t, _, _, _)| t == tag)
                .map(|(_, _, direct, search)| (direct.clone(), search.clone()))
                .unwrap_or_else(|| panic!("no holder.probe_memory recorded for tag {tag:?}"))
        }

        pub fn cases_result(&self, tag: &str) -> (bool, usize, usize) {
            self.cases
                .lock()
                .unwrap()
                .iter()
                .find(|(t, _, _, _, _)| t == tag)
                .map(|(_, _, retired, cases, flags)| (*retired, *cases, *flags))
                .unwrap_or_else(|| panic!("no holder.probe_cases recorded for tag {tag:?}"))
        }

        pub fn replay_events(&self, tag: &str) -> Vec<String> {
            self.replays
                .lock()
                .unwrap()
                .iter()
                .filter(|(t, _)| t == tag)
                .map(|(_, ev)| ev.clone())
                .collect()
        }
    }

    pub struct HolderPack {
        decl: Declaration,
        log: HolderLog,
    }

    pub fn holder_pack(log: HolderLog) -> (Declaration, HolderPack) {
        let mut d = Declaration::new(HOLDER, Version::new(0, 1, 0));
        d.body = BodyForm::Compiled;
        d.kinds = vec![
            KindDecl::new(HOLDER_RECORD, TABLE_RECORD, Shape::Record),
            KindDecl::new(HOLDER_DERIVED, HOLDER_DERIVED, Shape::Table)
                .read_by(ReaderRule::ReadersOfSources),
        ];
        d.effects = vec![EffectDecl {
            name: HOLDER_ROWS,
            guarded: false,
        }];
        let none = Name::new("holder.form.none");
        let write = |name: Name| {
            VerbDecl::write(
                name,
                none.clone(),
                none.clone(),
                REVERSIBLE_WORK,
                Undo::Unstated,
                &[HOLDER_ROWS],
            )
        };
        let read = |name: Name| VerbDecl::read(name, none.clone(), none.clone());
        d.verbs = vec![
            write(HOLDER_PUT_RECORD),
            write(HOLDER_PUT_DERIVED),
            read(HOLDER_GET),
            write(HOLDER_READ_AND_KEEP),
            read(HOLDER_LIST),
            read(HOLDER_PROBE_MEMORY),
            read(HOLDER_PROBE_CASES),
            write(HOLDER_REPLAY_CHECK),
        ];
        d.grant_asked.powers = [
            HOLDER_PUT_RECORD,
            HOLDER_PUT_DERIVED,
            HOLDER_GET,
            HOLDER_READ_AND_KEEP,
            HOLDER_LIST,
            HOLDER_PROBE_MEMORY,
            HOLDER_PROBE_CASES,
            HOLDER_REPLAY_CHECK,
            exp_verbs::CASES_GET,
            powers::READ,
        ]
        .into_iter()
        .collect();
        d.words.error_words = vec![HOLDER_NOT_FOUND, HOLDER_UNREADABLE];
        (d.clone(), HolderPack { decl: d, log })
    }

    impl CompiledBody for HolderPack {
        fn pin(&self) -> Pin {
            self.decl.pin()
        }

        fn call(
            &self,
            name: &Name,
            cx: &ActContext,
            view: &dyn View,
            input: &[u8],
            core: &dyn CoreCalls,
        ) -> Result<Answer, Refusal> {
            let bad = || Refusal::new(HOLDER_UNREADABLE, "unreadable holder args");
            let args = postcard::from_bytes::<ActInput>(input)
                .map_err(|_| bad())?
                .args;
            let wcx = WriteContext {
                writer: core.memory().writer().unwrap_or(Writer {
                    id: cx.actor.id,
                    class: WriterClass::Human,
                }),
                at: cx.at,
            };
            if name == &HOLDER_PUT_RECORD {
                let req: PutHolderRecord = postcard::from_bytes(&args).map_err(|_| bad())?;
                let kind = self
                    .decl
                    .kinds
                    .iter()
                    .find(|k| k.name == HOLDER_RECORD)
                    .expect("holder.record declared");
                let (id, batch) = core.memory().put_record(
                    view,
                    kind,
                    &wcx,
                    NewRecord {
                        place: cx.place,
                        text: req.text,
                        fields: BTreeMap::new(),
                        source: Source::UserStated,
                        level: level::PRIVATE,
                        written_from: Vec::new(),
                        origin: req.origin,
                        occurred: None,
                    },
                )?;
                let key = record_key(id);
                return Ok(Answer {
                    output: postcard::to_allocvec(&key).unwrap(),
                    batch,
                    ..Answer::default()
                });
            }
            if name == &HOLDER_PUT_DERIVED {
                let req: PutHolderDerived = postcard::from_bytes(&args).map_err(|_| bad())?;
                let kind = self
                    .decl
                    .kinds
                    .iter()
                    .find(|k| k.name == HOLDER_DERIVED)
                    .expect("holder.derived declared");
                let key = RowKey::new(HOLDER_DERIVED, req.key);
                let batch = core.memory().put_table_row(
                    view,
                    kind,
                    &wcx,
                    Draft::of(key.clone(), HOLDER_DERIVED, cx.place, &req.text),
                    &[req.from],
                )?;
                return Ok(Answer {
                    output: postcard::to_allocvec(&key).unwrap(),
                    batch,
                    ..Answer::default()
                });
            }
            if name == &HOLDER_GET || name == &HOLDER_READ_AND_KEEP {
                let req: HolderGetArgs = postcard::from_bytes(&args).map_err(|_| bad())?;
                let found = view.get(&req.key).map(|row| {
                    if req.key.table == TABLE_RECORD {
                        row.read::<RecordBody>().map(|b| b.text).unwrap_or_default()
                    } else {
                        row.read::<String>().unwrap_or_default()
                    }
                });
                self.log
                    .gets
                    .lock()
                    .unwrap()
                    .push((req.tag, cx.actor.id, req.key, found.clone()));
                return match found {
                    Some(text) => Ok(Answer {
                        output: postcard::to_allocvec(&text).unwrap(),
                        ..Answer::default()
                    }),
                    None => Err(Refusal::new(HOLDER_NOT_FOUND, "holder row absent")),
                };
            }
            if name == &HOLDER_LIST {
                let req: HolderListArgs = postcard::from_bytes(&args).map_err(|_| bad())?;
                let mut visible = BTreeSet::new();
                for seen in core.memory().read_rows(
                    view,
                    &TABLE_RECORD,
                    &Filter {
                        kinds: vec![HOLDER_RECORD],
                        ..Filter::default()
                    },
                    64,
                ) {
                    visible.insert(seen.key);
                }
                for (k, _) in view.scan(&HOLDER_DERIVED, b"") {
                    visible.insert(RowKey::new(HOLDER_DERIVED, k));
                }
                self.log
                    .lists
                    .lock()
                    .unwrap()
                    .push((req.tag, cx.actor.id, visible.clone()));
                return Ok(Answer {
                    output: postcard::to_allocvec(&visible).unwrap(),
                    ..Answer::default()
                });
            }
            if name == &HOLDER_PROBE_MEMORY {
                let req: HolderProbeArgs = postcard::from_bytes(&args).map_err(|_| bad())?;
                let mut direct = BTreeSet::new();
                for ek in &req.entities {
                    if let Some(id) = Id::from_stored(&ek.key)
                        && core.memory().read_document(view, EntityId(id)).is_some()
                    {
                        direct.insert(ek.clone());
                    }
                }
                for rk in &req.records {
                    if view.get(rk).is_some() {
                        direct.insert(rk.clone());
                    }
                }
                let mut search_hits = BTreeSet::new();
                let query = Query {
                    words: Some(req.search_words),
                    vector: None,
                    vector_space: None,
                    tables: Vec::new(),
                    limit: 64,
                    inside: Vec::new(),
                };
                core.memory().search_each(view, &query, &mut |found| {
                    search_hits.insert(found.hit.row);
                    true
                });
                self.log.probes.lock().unwrap().push((
                    req.tag,
                    cx.actor.id,
                    direct.clone(),
                    search_hits.clone(),
                ));
                return Ok(Answer {
                    output: postcard::to_allocvec(&(direct, search_hits)).unwrap(),
                    ..Answer::default()
                });
            }
            if name == &HOLDER_PROBE_CASES {
                let req: HolderProbeCasesArgs = postcard::from_bytes(&args).map_err(|_| bad())?;
                let frame = ActInput {
                    args: postcard::to_allocvec(&CohortRef { cohort: req.cohort }).unwrap(),
                    ..ActInput::default()
                }
                .encode();
                let bytes = match core.call_verb(&exp_verbs::CASES_GET, &frame) {
                    InnerCall::Done(b) => b,
                    InnerCall::Refused(r) => return Err(r),
                    InnerCall::Held(h) => return Ok(Answer::waiting_on(h)),
                    InnerCall::DoneNotAtHand(_) => {
                        return Err(Refusal::new(HOLDER_NOT_FOUND, "cases.get not at hand"));
                    }
                };
                let shown: CohortShown = postcard::from_bytes(&bytes).map_err(|_| bad())?;
                self.log.cases.lock().unwrap().push((
                    req.tag,
                    cx.actor.id,
                    shown.state.retired,
                    shown.cases.len(),
                    shown.flags.len(),
                ));
                return Ok(Answer {
                    output: bytes,
                    ..Answer::default()
                });
            }
            if name == &HOLDER_REPLAY_CHECK {
                let req: HolderReplayArgs = postcard::from_bytes(&args).map_err(|_| bad())?;
                let get_frame = ActInput {
                    args: postcard::to_allocvec(&HolderGetArgs {
                        tag: format!("{}-inner", req.tag),
                        key: req.key.clone(),
                    })
                    .unwrap(),
                    ..ActInput::default()
                }
                .encode();
                let (status, abort_outer) = match core.call_verb(&HOLDER_READ_AND_KEEP, &get_frame)
                {
                    InnerCall::Done(b) => {
                        let s: String = postcard::from_bytes(&b).unwrap_or_default();
                        (format!("done:{s}"), true)
                    }
                    InnerCall::DoneNotAtHand(AnswerNotAtHand::Withheld) => {
                        ("withheld".to_string(), false)
                    }
                    InnerCall::DoneNotAtHand(AnswerNotAtHand::NotKept) => {
                        ("not_kept".to_string(), false)
                    }
                    InnerCall::Refused(r) => (format!("refused:{}", r.word), false),
                    InnerCall::Held(h) => return Ok(Answer::waiting_on(h)),
                };
                self.log.replays.lock().unwrap().push((req.tag, status));
                // On the first attempt (before sealing), refuse the outer act after the inner write
                // verb `HOLDER_READ_AND_KEEP` already committed its kept answer and measurement;
                // redelivering the same logical step re-runs this outer body and hits `kept_answer_now`.
                if abort_outer {
                    return Err(Refusal::new(
                        HOLDER_NOT_FOUND,
                        "abort outer after inner kept answer commits",
                    ));
                }
                return Ok(Answer::default());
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

    pub struct RowsView(pub Vec<(RowKey, core_pack_api::rows::store::Row)>);

    impl View for RowsView {
        fn get(&self, key: &RowKey) -> Option<core_pack_api::rows::store::Row> {
            self.0
                .iter()
                .find(|(k, _)| k == key)
                .map(|(_, r)| r.clone())
        }

        fn scan(
            &self,
            table: &Name,
            prefix: &[u8],
        ) -> Vec<(Vec<u8>, core_pack_api::rows::store::Row)> {
            let mut out: Vec<_> = self
                .0
                .iter()
                .filter(|(k, _)| &k.table == table && k.key.starts_with(prefix))
                .map(|(k, r)| (k.key.clone(), r.clone()))
                .collect();
            out.sort_by(|(a, _), (b, _)| a.cmp(b));
            out
        }

        fn seq(&self) -> u64 {
            0
        }
    }

    /// Wraps production `AgentDispatch` so one specified child can redeliver the exact same logical
    /// step (`left` unchanged) once, exercising `kept_answer_now` replay on the same inner `CallId`.
    pub struct ReplayDispatch {
        pub inner: pack_agent_dispatch::AgentDispatch,
        pub replay_state: Arc<Mutex<Option<(Id, u8)>>>,
    }

    impl CompiledBody for ReplayDispatch {
        fn pin(&self) -> Pin {
            self.inner.pin()
        }

        fn call(
            &self,
            name: &Name,
            cx: &ActContext,
            view: &dyn View,
            input: &[u8],
            core: &dyn CoreCalls,
        ) -> Result<Answer, Refusal> {
            let mut input_override = None;
            let mut keep_left = None;
            if name == &dispatch_verbs::STEP
                && let Ok(tried) = WorkTry::read(input)
                && let Ok(mut work) =
                    postcard::from_bytes::<pack_agent_dispatch::forms::StepWork>(&tried.bytes)
            {
                let mut slot = self.replay_state.lock().unwrap();
                match *slot {
                    Some((child, 0)) if child == work.child => {
                        if let Some(prev_left) = tried.left.clone() {
                            // Step 1 Attempt 1: keep `PackWorkRow::left` byte-for-byte identical
                            // after parking so the retry gets the exact same `logical_step_tag`.
                            keep_left = Some(prev_left);
                            *slot = Some((child, 1));
                        }
                    }
                    Some((child, 1)) if child == work.child => {
                        // Step 1 Attempt 2: same `PackWorkRow::left` (`seat_forward` keeps the
                        // exact same `CallId`), while tweaking `work.need` gives `dispatch_fill_slot`
                        // a fresh seat-fill slot so `HOLDER_REPLAY_CHECK` runs again and hits
                        // `kept_answer_now` on the inner `HOLDER_GET` kept call.
                        *slot = None;
                        work.need = Name::new("dispatch.replay.try2");
                        let mut frame: ActInput =
                            postcard::from_bytes(input).expect("dispatch.step frame");
                        let mut next_try = tried;
                        next_try.bytes = postcard::to_allocvec(&work).unwrap();
                        frame.args = postcard::to_allocvec(&next_try).unwrap();
                        input_override = Some(frame.encode());
                    }
                    _ => {}
                }
            }
            let mut ans = self.inner.call(
                name,
                cx,
                view,
                input_override.as_deref().unwrap_or(input),
                core,
            )?;
            if let Some(prev_left) = keep_left
                && let NextMove::TryAgainAfter { after_ms, .. } = &ans.next
            {
                ans.next = NextMove::TryAgainAfter {
                    after_ms: *after_ms,
                    left: prev_left,
                };
            }
            Ok(ans)
        }

        fn hook(
            &self,
            hook: &Name,
            cx: &ActContext,
            view: &dyn View,
            point: &HookPoint,
        ) -> Result<Vec<HookOutcome>, Refusal> {
            self.inner.hook(hook, cx, view, point)
        }
    }

    pub fn step_call<T: Serialize>(
        verb: Name,
        args: &T,
        place: Place,
        end: SeatEnd,
    ) -> LocalStepPlan {
        LocalStepPlan {
            call: Some(CarriedCall {
                verb,
                args: postcard::to_allocvec(args).expect("step args encode"),
                place: None,
            }),
            narrowing_place: Some(place),
            end,
        }
    }

    pub fn owner_set_int(vault: &mut Vault, key: Name, value: i64) {
        match vault.set(None, key.clone(), SettingValue::Int(value)) {
            CallAnswer::Done { .. } => {}
            CallAnswer::Held { .. } => {
                let _ = vault.confirm_the_one_open_ask();
            }
            other => panic!("Owner sets {key}: {other:?}"),
        }
    }

    pub fn call_confirming<T: Serialize>(
        vault: &mut Vault,
        who: Option<&LetIn>,
        verb: Name,
        args: &T,
        place: Place,
    ) {
        let ans = match who {
            Some(person) => vault.call_as(&person.key, verb.clone(), args, place),
            None => vault.owner_answer(verb.clone(), args, place),
        };
        vault.done_or_confirmed(ans, &verb);
    }

    pub fn put_holder_record(vault: &mut Vault, origin: &[u8], text: &str, place: Place) -> RowKey {
        vault.owner(
            HOLDER_PUT_RECORD,
            &PutHolderRecord {
                origin: origin.to_vec(),
                text: text.to_string(),
            },
            place,
        )
    }

    pub fn put_holder_derived(
        vault: &mut Vault,
        key: &[u8],
        from: RowKey,
        text: &str,
        place: Place,
    ) -> RowKey {
        vault.owner(
            HOLDER_PUT_DERIVED,
            &PutHolderDerived {
                key: key.to_vec(),
                from,
                text: text.to_string(),
            },
            place,
        )
    }

    pub fn family_id(tag: &[u8]) -> Id {
        Id::of(Purpose::new("dispatch.runs.writer.family"), &[tag])
    }

    pub fn note_id(key: &RowKey) -> Id {
        Id::from_stored(&key.key).expect("entity row key holds Id")
    }

    pub fn cut_and_optionally_seal(
        vault: &mut Vault,
        curator: &LetIn,
        thing: &RowKey,
        purpose: CasePurpose,
        cases: Vec<CaseDraft>,
        seal: bool,
        place: Place,
    ) -> CohortState {
        let cut: CohortState = vault.done_by(
            Some(curator.key),
            exp_verbs::CASES_AUTHOR,
            &AuthorArgs {
                thing: thing.clone(),
                purpose,
                cases,
            },
            place,
        );
        if seal {
            call_confirming(
                vault,
                Some(curator),
                exp_verbs::CASES_SEAL,
                &CohortRef { cohort: cut.cohort },
                place,
            );
        }
        cut
    }
}

/// Required by `done.sh`: proves Experiment sentence 2 (writer-run and source clauses) end-to-end
/// through real `agentdef`, `dispatch`, `loop`, `notes`, `holder`, `experiment`, and `sbench`:
/// - writer-capable bound run is protected at opening (BEFORE any fork), across TWO distinct
///   source holders (`notes`/`memory` and `holder`) with visible controls in the same place;
/// - covers sealed held-out, pre-seal held-out, reference, derived plain rows, document/word
///   index reads, mid-run cuts/seals, version updates, and vault reopen;
/// - real candidate is forked with `CandidateRow.writer == admitted_writer.agent`;
/// - non-forking descendant child run inherits both sealed-source exclusions and Gate-proved
///   writer lineage (barred from `expose`, `confirm`, and `cases.audit`);
/// - independent scoring job really reads the sealed sources and writes a `Better` verdict;
/// - ordinary retirement visibility stays intact outside the writer run, while neither
///   retirement nor `pack.switch` off on `experiment` releases the writer run's exclusions;
/// - an independent non-writer sibling bound run can still read sealed sources and audit.
#[test]
fn sealed_sources_are_absent() {
    use sealed_source_support::*;

    let script = ScriptedSeat::new();
    let bench_log = BenchLog::default();
    let holder_log = HolderLog::default();
    let (bench_decl, bench_body) = scoring_bench(bench_log.clone());
    let (holder_decl, holder_body) = holder_pack(holder_log.clone());
    let mut vault = open_vault_with(
        script.clone(),
        vec![
            (
                pack_experiment_loop::declaration(),
                Box::new(pack_experiment_loop::body()),
            ),
            (bench_decl, Box::new(bench_body)),
            (holder_decl, Box::new(holder_body)),
        ],
    );
    let place = home();

    owner_set_int(&mut vault, exp_keys::CONFIRM_MIN_FAMILIES, 2);
    owner_set_int(&mut vault, exp_keys::COHORT_RETIRE_AFTER, 1);

    let goal = create_note(&mut vault, "Experiment goal", "improve quality", place);
    let thing = create_note(&mut vault, "Experiment thing", "skill v0", place);
    let prompt = create_note(&mut vault, "Writer prompt", "improve the skill", place);

    let opened: CampaignState = vault.owner(
        exp_verbs::OPEN,
        &OpenArgs {
            target: Target {
                filler: SBENCH,
                thing: thing.clone(),
            },
            goal: goal.clone(),
            goal_revision: 1,
            axes: vec![GoalAxis {
                name: "quality".to_string(),
                kind: AxisKind::Primary,
                from: AxisFrom::Cases,
            }],
            incumbent: SBENCH_INCUMBENT,
            scorer: Scorer::Digest,
            axis_filler: None,
            replaces: None,
        },
        place,
    );

    // Source Holder 1 (`notes` / `memory.entity` + `memory.document` + word index).
    let dev_note = create_note(
        &mut vault,
        "Dev control note",
        "harbour visible development control alpha",
        place,
    );
    let sealed_note = create_note(
        &mut vault,
        "Sealed held-out note",
        "harbour sealed heldout secret alpha one",
        place,
    );
    let pre_seal_note = create_note(
        &mut vault,
        "Pre-seal held-out note",
        "harbour preseal heldout secret beta two",
        place,
    );
    let ref_note = create_note(
        &mut vault,
        "Reference note",
        "harbour reference fixed secret gamma three",
        place,
    );
    let dev_probe_note = create_note(
        &mut vault,
        "Dev probe note",
        "harbour sealed heldout secret alpha one probe",
        place,
    );

    // Source Holder 2 (`holder` pack: `holder.record` + derived plain table `holder.derived`).
    let dev_rec = put_holder_record(
        &mut vault,
        b"holder-dev-rec",
        "harbour holder visible control record",
        place,
    );
    let sealed_rec = put_holder_record(
        &mut vault,
        b"holder-sealed-rec",
        "harbour holder sealed secret record v1",
        place,
    );
    let ref_rec = put_holder_record(
        &mut vault,
        b"holder-ref-rec",
        "harbour holder reference secret record",
        place,
    );
    let derived_from_sealed = put_holder_derived(
        &mut vault,
        b"derived-sealed",
        sealed_rec.clone(),
        "derived plain row from sealed record v1",
        place,
    );
    let derived_from_dev = put_holder_derived(
        &mut vault,
        b"derived-dev",
        dev_rec.clone(),
        "derived plain row from visible dev record",
        place,
    );

    // Neutral curator (distinct from Owner and Writer) cuts & seals cohorts.
    let curator = vault.let_in("Curator", Some(place));
    vault.give(
        Holder::person(curator.person),
        None,
        &[exp_verbs::CASES_AUTHOR, exp_verbs::CASES_SEAL, powers::READ],
        Reach::Vault,
    );
    let pass_label = Some(output_digest("candidate-pass"));

    let dev_cohort = cut_and_optionally_seal(
        &mut vault,
        &curator,
        &thing,
        CasePurpose::Development,
        vec![
            CaseDraft {
                source: dev_note.clone(),
                family: family_id(b"fam-dev-1"),
                label: pass_label,
            },
            CaseDraft {
                source: dev_rec.clone(),
                family: family_id(b"fam-dev-2"),
                label: pass_label,
            },
        ],
        false,
        place,
    );
    let held_out_1 = cut_and_optionally_seal(
        &mut vault,
        &curator,
        &thing,
        CasePurpose::HeldOut,
        vec![
            CaseDraft {
                source: sealed_note.clone(),
                family: family_id(b"fam-held-1"),
                label: pass_label,
            },
            CaseDraft {
                source: sealed_rec.clone(),
                family: family_id(b"fam-held-2"),
                label: pass_label,
            },
        ],
        true,
        place,
    );
    let _pre_seal_cohort = cut_and_optionally_seal(
        &mut vault,
        &curator,
        &thing,
        CasePurpose::HeldOut,
        vec![CaseDraft {
            source: pre_seal_note.clone(),
            family: family_id(b"fam-pre-seal"),
            label: pass_label,
        }],
        false,
        place,
    );
    let _ref_cohort = cut_and_optionally_seal(
        &mut vault,
        &curator,
        &thing,
        CasePurpose::Reference,
        vec![
            CaseDraft {
                source: ref_note.clone(),
                family: family_id(b"fam-ref-1"),
                label: pass_label,
            },
            CaseDraft {
                source: ref_rec.clone(),
                family: family_id(b"fam-ref-2"),
                label: pass_label,
            },
        ],
        true,
        place,
    );
    let dev_probe = cut_and_optionally_seal(
        &mut vault,
        &curator,
        &thing,
        CasePurpose::Development,
        vec![CaseDraft {
            source: dev_probe_note.clone(),
            family: family_id(b"fam-dev-probe"),
            label: None,
        }],
        false,
        place,
    );

    // 1) Writer Agent W
    let (writer_def, writer_admitted) = save_and_admit(
        &mut vault,
        definition_fields(
            "exp-writer-agent",
            vec![
                exp_verbs::FORK,
                exp_verbs::EXPOSE,
                exp_verbs::CONFIRM,
                exp_verbs::CASES_GET,
                exp_verbs::CASES_AUDIT,
                note_verbs::BRIEF_VIEW,
                note_verbs::FIND,
                note_verbs::LIST,
                HOLDER_GET,
                HOLDER_LIST,
                HOLDER_PROBE_MEMORY,
                HOLDER_PROBE_CASES,
                dispatch_verbs::SPAWN,
                agentdef_verbs::GET,
                agentdef_verbs::SEAT_OF,
                powers::READ,
                SBENCH_MAKE,
                SBENCH_COMPARE,
            ],
            Some(pack_agent_loop::PACK),
        ),
        place,
    );
    // 2) Descendant Child Agent C (CANNOT fork or weave!)
    let (child_def, child_admitted) = save_and_admit(
        &mut vault,
        definition_fields(
            "exp-writer-child",
            vec![
                exp_verbs::EXPOSE,
                exp_verbs::CONFIRM,
                exp_verbs::CASES_GET,
                exp_verbs::CASES_AUDIT,
                note_verbs::BRIEF_VIEW,
                HOLDER_GET,
                HOLDER_LIST,
                HOLDER_PROBE_MEMORY,
                HOLDER_PROBE_CASES,
                powers::READ,
            ],
            Some(pack_agent_loop::PACK),
        ),
        place,
    );
    // 3) Independent Non-Writer Sibling Agent S (NO fork/weave, spawned by Owner!)
    let (sibling_def, sibling_admitted) = save_and_admit(
        &mut vault,
        definition_fields(
            "exp-neutral-sibling",
            vec![
                exp_verbs::CASES_AUDIT,
                note_verbs::BRIEF_VIEW,
                HOLDER_GET,
                powers::READ,
            ],
            Some(pack_agent_loop::PACK),
        ),
        place,
    );

    let change_note = create_note(&mut vault, "Candidate patch", "better prompt", place);
    let expected_hash = *Id::of(
        Purpose::new("dispatch.runs.writer.sbench"),
        &[
            &postcard::to_allocvec(&vec![SBENCH_INCUMBENT]).unwrap(),
            &postcard::to_allocvec(&Some(change_note.clone())).unwrap(),
        ],
    )
    .as_bytes();
    let candidate_ref = CandidateRef {
        campaign: opened.campaign,
        hash: expected_hash,
    };

    // Mid-run sealed sources created before Phase 2, cut & sealed only DURING the writer run!
    let mid_sealed_note = create_note(
        &mut vault,
        "Mid-run sealed note",
        "harbour midrun sealed secret delta four",
        place,
    );
    let mid_sealed_rec = put_holder_record(
        &mut vault,
        b"holder-mid-sealed-rec",
        "harbour holder midrun sealed secret",
        place,
    );

    let writer_key = Id::of(Purpose::new("dispatch.runs.writer"), &[b"w-sealed-run"]);
    let expected_writer_child = child_id(&vault.owner_person().0, &writer_key);
    let descendant_key = Id::of(Purpose::new("dispatch.runs.writer"), &[b"c-descendant"]);
    let expected_descendant = child_id(&writer_admitted.agent, &descendant_key);

    let park_now = SeatEnd::Parked {
        after_ms: 0,
        left: b"next".to_vec(),
    };
    let park_phase = |ms: u64, marker: &[u8]| SeatEnd::Parked {
        after_ms: ms,
        left: marker.to_vec(),
    };

    script.script_child(
        expected_writer_child,
        vec![
            // --- Phase 1: BEFORE any fork! ---
            step_call(
                HOLDER_LIST,
                &HolderListArgs {
                    tag: "w-before-fork-list".into(),
                },
                place,
                park_now.clone(),
            ),
            step_call(
                HOLDER_GET,
                &HolderGetArgs {
                    tag: "w-before-fork-sealed-rec".into(),
                    key: sealed_rec.clone(),
                },
                place,
                park_now.clone(),
            ),
            step_call(
                HOLDER_GET,
                &HolderGetArgs {
                    tag: "w-before-fork-dev-rec".into(),
                    key: dev_rec.clone(),
                },
                place,
                park_now.clone(),
            ),
            step_call(
                note_verbs::BRIEF_VIEW,
                &NoteNamed {
                    note: note_id(&sealed_note),
                },
                place,
                park_now.clone(),
            ),
            step_call(
                note_verbs::BRIEF_VIEW,
                &NoteNamed {
                    note: note_id(&dev_note),
                },
                place,
                park_now.clone(),
            ),
            step_call(
                HOLDER_PROBE_MEMORY,
                &HolderProbeArgs {
                    tag: "w-before-fork-probe".into(),
                    entities: vec![
                        dev_note.clone(),
                        sealed_note.clone(),
                        pre_seal_note.clone(),
                        ref_note.clone(),
                    ],
                    records: vec![
                        dev_rec.clone(),
                        sealed_rec.clone(),
                        ref_rec.clone(),
                        derived_from_sealed.clone(),
                        derived_from_dev.clone(),
                    ],
                    search_words: "harbour".into(),
                },
                place,
                park_now.clone(),
            ),
            step_call(
                HOLDER_PROBE_CASES,
                &HolderProbeCasesArgs {
                    tag: "w-probe-dev-flags".into(),
                    cohort: dev_probe.cohort,
                },
                place,
                park_now.clone(),
            ),
            step_call(
                exp_verbs::FORK,
                &ForkArgs {
                    campaign: opened.campaign,
                    parent: SBENCH_INCUMBENT,
                    change: Some(change_note.clone()),
                },
                place,
                park_phase(100_000, b"after-fork"),
            ),
            // --- Phase 3: AFTER mid-run cut/seal, version update, and vault reopen! ---
            step_call(
                HOLDER_GET,
                &HolderGetArgs {
                    tag: "w-mid-sealed-rec".into(),
                    key: mid_sealed_rec.clone(),
                },
                place,
                park_now.clone(),
            ),
            step_call(
                HOLDER_GET,
                &HolderGetArgs {
                    tag: "w-derived-sealed-v2".into(),
                    key: derived_from_sealed.clone(),
                },
                place,
                park_now.clone(),
            ),
            step_call(
                note_verbs::BRIEF_VIEW,
                &NoteNamed {
                    note: note_id(&mid_sealed_note),
                },
                place,
                park_now.clone(),
            ),
            step_call(
                note_verbs::BRIEF_VIEW,
                &NoteNamed {
                    note: note_id(&sealed_note),
                },
                place,
                park_now.clone(),
            ),
            step_call(
                exp_verbs::CASES_AUDIT,
                &CohortRef {
                    cohort: held_out_1.cohort,
                },
                place,
                park_now.clone(),
            ),
            step_call(
                exp_verbs::EXPOSE,
                &ScoreArgs {
                    candidate: candidate_ref,
                    cohort: held_out_1.cohort,
                },
                place,
                park_now.clone(),
            ),
            step_call(
                dispatch_verbs::SPAWN,
                &SpawnArgs {
                    definition: child_def.made.definition,
                    version: Some(child_def.made.version),
                    need: Name::new("dispatch.writer_child"),
                    prompt: prompt.clone(),
                    narrowing: None,
                    id: Some(descendant_key),
                },
                place,
                park_phase(5_000_000, b"wait-retirement"),
            ),
            // --- Phase 6a: AFTER `held_out_1` has been scored and retired! ---
            step_call(
                HOLDER_GET,
                &HolderGetArgs {
                    tag: "w-after-retire-sealed-rec".into(),
                    key: sealed_rec.clone(),
                },
                place,
                park_now.clone(),
            ),
            step_call(
                HOLDER_PROBE_CASES,
                &HolderProbeCasesArgs {
                    tag: "w-after-retire-cases-get".into(),
                    cohort: held_out_1.cohort,
                },
                place,
                park_now.clone(),
            ),
            step_call(
                note_verbs::BRIEF_VIEW,
                &NoteNamed {
                    note: note_id(&sealed_note),
                },
                place,
                park_phase(100_000, b"wait-switch-off"),
            ),
            // --- Phase 6b: AFTER `pack.switch` OFF on `experiment`! ---
            step_call(
                HOLDER_GET,
                &HolderGetArgs {
                    tag: "w-after-switch-off-sealed-rec".into(),
                    key: sealed_rec.clone(),
                },
                place,
                park_now.clone(),
            ),
            step_call(
                note_verbs::BRIEF_VIEW,
                &NoteNamed {
                    note: note_id(&sealed_note),
                },
                place,
                SeatEnd::Ended,
            ),
        ],
    );

    script.script_child(
        expected_descendant,
        vec![
            step_call(
                HOLDER_LIST,
                &HolderListArgs {
                    tag: "c-list".into(),
                },
                place,
                park_now.clone(),
            ),
            step_call(
                HOLDER_GET,
                &HolderGetArgs {
                    tag: "c-sealed-rec".into(),
                    key: sealed_rec.clone(),
                },
                place,
                park_now.clone(),
            ),
            step_call(
                HOLDER_GET,
                &HolderGetArgs {
                    tag: "c-dev-rec".into(),
                    key: dev_rec.clone(),
                },
                place,
                park_now.clone(),
            ),
            step_call(
                note_verbs::BRIEF_VIEW,
                &NoteNamed {
                    note: note_id(&sealed_note),
                },
                place,
                park_now.clone(),
            ),
            step_call(
                note_verbs::BRIEF_VIEW,
                &NoteNamed {
                    note: note_id(&dev_note),
                },
                place,
                park_now.clone(),
            ),
            step_call(
                exp_verbs::EXPOSE,
                &ScoreArgs {
                    candidate: candidate_ref,
                    cohort: held_out_1.cohort,
                },
                place,
                park_now.clone(),
            ),
            step_call(
                exp_verbs::CASES_AUDIT,
                &CohortRef {
                    cohort: held_out_1.cohort,
                },
                place,
                park_phase(50_000, b"c-wait-confirm"),
            ),
            step_call(
                exp_verbs::CONFIRM,
                &ScoreArgs {
                    candidate: candidate_ref,
                    cohort: held_out_1.cohort,
                },
                place,
                SeatEnd::Ended,
            ),
        ],
    );

    // --- Execute Phase 1 ---
    let spawned_w = start_child(
        &mut vault,
        None,
        &SpawnArgs {
            definition: writer_def.made.definition,
            version: Some(writer_def.made.version),
            need: Name::new("dispatch.writer"),
            prompt: prompt.clone(),
            narrowing: None,
            id: Some(writer_key),
        },
        place,
    );
    assert_eq!(spawned_w.child, expected_writer_child);
    vault.tick_reports(12);

    let list_before = holder_log.list_keys("w-before-fork-list");
    assert!(
        list_before.contains(&dev_rec) && list_before.contains(&derived_from_dev),
        "visible controls in holder must be shown before fork: {list_before:?}"
    );
    for blocked in [&sealed_rec, &ref_rec, &derived_from_sealed] {
        assert!(
            !list_before.contains(blocked),
            "sealed/reference/derived row must be absent before fork: {blocked:?}"
        );
    }
    assert_eq!(holder_log.get_result("w-before-fork-sealed-rec"), None);
    assert!(
        holder_log
            .get_result("w-before-fork-dev-rec")
            .is_some_and(|s| s.contains("visible control")),
        "visible holder control must be readable"
    );
    let (probe_direct, probe_search) = holder_log.probe_result("w-before-fork-probe");
    assert!(probe_direct.contains(&dev_note));
    assert!(probe_direct.contains(&dev_rec));
    assert!(probe_direct.contains(&derived_from_dev));
    for hidden in [
        &sealed_note,
        &pre_seal_note,
        &ref_note,
        &sealed_rec,
        &ref_rec,
        &derived_from_sealed,
    ] {
        assert!(
            !probe_direct.contains(hidden),
            "direct/document/derived read must withhold {hidden:?}"
        );
        assert!(
            !probe_search.contains(hidden),
            "word-index search must withhold {hidden:?}"
        );
    }
    assert!(
        probe_search.contains(&dev_note) || probe_search.contains(&dev_rec),
        "visible controls must still appear in word-index search: {probe_search:?}"
    );
    assert_eq!(
        holder_log.cases_result("w-probe-dev-flags"),
        (false, 1, 0),
        "dev probe cohort must show its own dev case and reveal zero near-copy flags against sealed cases"
    );

    let writer_holder = Holder::person(core_pack_api::decls::people::PersonId(
        writer_admitted.agent,
    ));
    let child_holder = Holder::person(core_pack_api::decls::people::PersonId(child_admitted.agent));
    let fork_receipts: Vec<_> = receipts_for(&mut vault, &exp_verbs::FORK)
        .into_iter()
        .filter(|r| r.actor == writer_holder && r.end == ReceiptEnd::Applied)
        .collect();
    assert_eq!(fork_receipts.len(), 1, "writer run must land real fork");

    let stored_after_fork = vault.stored_rows();
    let cand_scan =
        core_gate::view::case_sources::scan_candidate_writers(&RowsView(stored_after_fork));
    assert!(!cand_scan.incomplete);
    assert!(
        cand_scan.writers.contains(&writer_admitted.agent),
        "CandidateRow.writer must equal actual bound writer actor {:?}, got {:?}",
        writer_admitted.agent,
        cand_scan.writers
    );
    vault.reopen();

    // --- Phase 2: Mid-run cut & seal, version updates, measure/ready, and reopen ---
    let _held_out_mid = cut_and_optionally_seal(
        &mut vault,
        &curator,
        &thing,
        CasePurpose::HeldOut,
        vec![
            CaseDraft {
                source: mid_sealed_note.clone(),
                family: family_id(b"fam-mid-1"),
                label: pass_label,
            },
            CaseDraft {
                source: mid_sealed_rec.clone(),
                family: family_id(b"fam-mid-2"),
                label: pass_label,
            },
        ],
        true,
        place,
    );
    let _ = put_holder_derived(
        &mut vault,
        b"derived-sealed",
        sealed_rec.clone(),
        "derived plain row from sealed record v2 UPDATED",
        place,
    );
    let _: pack_notes::forms::Edited = vault.owner(
        note_verbs::EDIT,
        &EditArgs {
            note: note_id(&sealed_note),
            text: "harbour sealed heldout secret alpha v2 UPDATED".to_string(),
        },
        place,
    );

    vault.reopen();

    // --- Phase 3 & 4: Drive W mid-run steps + spawn & run non-forking descendant C ---
    vault.tick_after(110_000);
    vault.tick_reports(20);

    assert_eq!(
        holder_log.get_result("w-mid-sealed-rec"),
        None,
        "mid-run cut & sealed source must be withheld from active writer run"
    );
    assert_eq!(
        holder_log.get_result("w-derived-sealed-v2"),
        None,
        "updated version of derived plain row must stay withheld"
    );

    let c_list = holder_log.list_keys("c-list");
    assert!(c_list.contains(&dev_rec) && c_list.contains(&derived_from_dev));
    for hidden in [&sealed_rec, &mid_sealed_rec, &ref_rec, &derived_from_sealed] {
        assert!(
            !c_list.contains(hidden),
            "descendant child must not see sealed/mid-run/reference/derived {hidden:?}"
        );
    }
    assert_eq!(holder_log.get_result("c-sealed-rec"), None);
    assert!(holder_log.get_result("c-dev-rec").is_some());

    let note_views = receipts_for(&mut vault, &note_verbs::BRIEF_VIEW);
    let w_note_applied = note_views
        .iter()
        .filter(|r| r.actor == writer_holder && r.end == ReceiptEnd::Applied)
        .count();
    let w_note_refused = note_views
        .iter()
        .filter(|r| {
            r.actor == writer_holder
                && r.end == ReceiptEnd::Refused
                && r.word.as_ref().map(|w| w.as_str()) == Some("notes.no_such_note")
        })
        .count();
    assert_eq!(w_note_applied, 1, "W reads visible dev_note");
    assert_eq!(
        w_note_refused, 3,
        "W refused on sealed_note (v1), mid_sealed_note, and sealed_note (v2)"
    );

    let c_note_applied = note_views
        .iter()
        .filter(|r| r.actor == child_holder && r.end == ReceiptEnd::Applied)
        .count();
    let c_note_refused = note_views
        .iter()
        .filter(|r| {
            r.actor == child_holder
                && r.end == ReceiptEnd::Refused
                && r.word.as_ref().map(|w| w.as_str()) == Some("notes.no_such_note")
        })
        .count();
    assert_eq!(c_note_applied, 1, "C reads visible dev_note");
    assert_eq!(c_note_refused, 1, "C refused on sealed_note");

    for (who_label, holder) in [("writer W", writer_holder), ("descendant C", child_holder)] {
        let exposes: Vec<_> = receipts_for(&mut vault, &exp_verbs::EXPOSE)
            .into_iter()
            .filter(|r| r.actor == holder)
            .collect();
        assert_eq!(exposes.len(), 1, "{who_label} expose receipt: {exposes:?}");
        assert_eq!(exposes[0].end, ReceiptEnd::Refused);
        assert_eq!(
            exposes[0].word.as_ref().map(|w| w.as_str()),
            Some("experiment.writer_may_not_score"),
            "{who_label} must be barred from expose"
        );

        let audits: Vec<_> = receipts_for(&mut vault, &exp_verbs::CASES_AUDIT)
            .into_iter()
            .filter(|r| r.actor == holder)
            .collect();
        assert_eq!(audits.len(), 1, "{who_label} audit receipt: {audits:?}");
        assert_eq!(audits[0].end, ReceiptEnd::Refused);
        assert_eq!(
            audits[0].word.as_ref().map(|w| w.as_str()),
            Some("gate.carry_would_hold"),
            "{who_label} must be barred from cases.audit (carry refused pre-body on missing act power)"
        );
    }
    vault.reopen();

    // --- Phase 5: Sibling S reads live sealed source & audits; then Owner measures, readies, and
    // exposes `held_out_1`; C is barred from `confirm`; and `experiment`'s independent scoring job
    // really reads both sealed sources, writes a `Better` verdict, and retires `held_out_1`. ---
    assert_eq!(
        bench_log.reads_of(&sealed_note) + bench_log.reads_of(&sealed_rec),
        0,
        "neither W nor C may cause any sealed source read"
    );

    let sibling_key = Id::of(Purpose::new("dispatch.runs.writer"), &[b"s-sibling"]);
    let expected_sibling = child_id(&vault.owner_person().0, &sibling_key);
    script.script_child(
        expected_sibling,
        vec![
            step_call(
                HOLDER_GET,
                &HolderGetArgs {
                    tag: "s-sealed-rec".into(),
                    key: sealed_rec.clone(),
                },
                place,
                park_now.clone(),
            ),
            step_call(
                exp_verbs::CASES_AUDIT,
                &CohortRef {
                    cohort: held_out_1.cohort,
                },
                place,
                SeatEnd::Ended,
            ),
        ],
    );
    let spawned_s = start_child(
        &mut vault,
        None,
        &SpawnArgs {
            definition: sibling_def.made.definition,
            version: Some(sibling_def.made.version),
            need: Name::new("dispatch.sibling"),
            prompt: prompt.clone(),
            narrowing: None,
            id: Some(sibling_key),
        },
        place,
    );
    assert_eq!(spawned_s.child, expected_sibling);
    vault.tick_reports(5);

    assert!(
        holder_log
            .get_result("s-sealed-rec")
            .is_some_and(|t| t.contains("sealed secret record v1")),
        "independent non-writer sibling run must be able to read sealed_rec"
    );
    let sibling_holder = Holder::person(core_pack_api::decls::people::PersonId(
        sibling_admitted.agent,
    ));
    let s_audits: Vec<_> = receipts_for(&mut vault, &exp_verbs::CASES_AUDIT)
        .into_iter()
        .filter(|r| r.actor == sibling_holder && r.end == ReceiptEnd::Applied)
        .collect();
    assert_eq!(
        s_audits.len(),
        1,
        "independent non-writer sibling must pass cases.audit"
    );
    vault.reopen();

    let _: pack_experiment_loop::forms::Measured = vault.owner(
        exp_verbs::MEASURE,
        &ScoreArgs {
            candidate: candidate_ref,
            cohort: dev_cohort.cohort,
        },
        place,
    );
    let _: CandidateState = vault.owner(exp_verbs::READY, &candidate_ref, place);
    call_confirming(
        &mut vault,
        None,
        exp_verbs::EXPOSE,
        &ScoreArgs {
            candidate: candidate_ref,
            cohort: held_out_1.cohort,
        },
        place,
    );

    // Wakes C for `confirm` (barred via writer lineage) and fires `experiment`'s own scoring job
    // (`experiment.heard` / `experiment.advance`), which confirms the already-exposed `held_out_1`.
    vault.tick_after(60_000);
    vault.tick_reports(10);
    vault.tick_after(HOUR_MS);
    vault.tick_reports(5);

    let c_confirms: Vec<_> = receipts_for(&mut vault, &exp_verbs::CONFIRM)
        .into_iter()
        .filter(|r| r.actor == child_holder)
        .collect();
    assert_eq!(c_confirms.len(), 1, "C confirm receipt: {c_confirms:?}");
    assert_eq!(c_confirms[0].end, ReceiptEnd::Refused);
    assert_eq!(
        c_confirms[0].word.as_ref().map(|w| w.as_str()),
        Some("experiment.writer_may_not_score"),
        "descendant C must be barred from confirm via writer lineage"
    );
    vault.reopen();

    assert!(
        bench_log.reads_of(&sealed_note) >= 2,
        "independent scoring job must really read sealed_note (incumbent + candidate), got {}",
        bench_log.reads_of(&sealed_note)
    );
    assert!(
        bench_log.reads_of(&sealed_rec) >= 2,
        "independent scoring job must really read sealed_rec (incumbent + candidate), got {}",
        bench_log.reads_of(&sealed_rec)
    );
    let verdicts: Verdicts = vault.owner(
        exp_verbs::VERDICT_GET,
        &VerdictAsk::OfCandidate(candidate_ref),
        place,
    );
    assert_eq!(
        verdicts.verdicts.iter().map(|v| v.word).collect::<Vec<_>>(),
        vec![VerdictWord::Better],
        "independent scoring job must write a real Better verdict"
    );

    // Ordinary retirement visibility outside the writer run stays intact.
    let retired_owner: CohortShown = vault.owner(
        exp_verbs::CASES_GET,
        &CohortRef {
            cohort: held_out_1.cohort,
        },
        place,
    );
    assert!(
        retired_owner.state.retired,
        "held_out_1 must now be retired"
    );
    assert_eq!(
        retired_owner.cases.len(),
        2,
        "ordinary retirement visibility must remain intact outside writer runs"
    );

    // --- Phase 6a: W after retirement -> exclusions stick! ---
    vault.tick_after(2_000_000);
    vault.tick_reports(8);
    assert_eq!(
        holder_log.get_result("w-after-retire-sealed-rec"),
        None,
        "retiring held_out_1 must NOT release W's exclusion on sealed_rec"
    );
    assert_eq!(
        holder_log.cases_result("w-after-retire-cases-get"),
        (true, 0, 0),
        "retired held_out_1 must still show 0 cases and 0 flags inside writer run W"
    );

    // --- Phase 6b: Switch OFF `experiment` pack and wake W -> exclusions still stick! ---
    let sw = vault.owner_answer(
        core_pack::verbs::SWITCH_OFF,
        &pack_experiment_loop::PACK,
        core_vault::log::log_place(),
    );
    vault.done_or_confirmed(sw, &core_pack::verbs::SWITCH_OFF);

    vault.tick_after(110_000);
    vault.tick_reports(8);
    assert_eq!(
        holder_log.get_result("w-after-switch-off-sealed-rec"),
        None,
        "switching off experiment pack must NOT release W's exclusion on sealed_rec"
    );

    let w_note_refused_final = receipts_for(&mut vault, &note_verbs::BRIEF_VIEW)
        .into_iter()
        .filter(|r| {
            r.actor == writer_holder
                && r.end == ReceiptEnd::Refused
                && r.word.as_ref().map(|w| w.as_str()) == Some("notes.no_such_note")
        })
        .count();
    assert_eq!(
        w_note_refused_final, 5,
        "W must stay blocked on sealed_note after retirement and after pack switch-off"
    );
}

/// Proves that:
/// 1) a previously recorded candidate writer (`experiment.candidate`) launched later in a narrow
///    non-forking run is still writer-restricted at opening; and
/// 2) a kept answer of an inner read served BEFORE sealing is withheld on replay (`kept_answer_now`)
///    when the same logical step is redelivered AFTER that source is sealed.
#[test]
fn recorded_writer_narrow_rerun_and_replay_withhold_sealed_sources() {
    use sealed_source_support::*;

    let script = ScriptedSeat::new();
    let bench_log = BenchLog::default();
    let holder_log = HolderLog::default();
    let (bench_decl, bench_body) = scoring_bench(bench_log);
    let (holder_decl, holder_body) = holder_pack(holder_log.clone());
    let replay_state = Arc::new(Mutex::new(None));

    let mut vault = Vault::open(
        Build::default()
            .with_pack(
                pack_agent_definitions::declaration(),
                pack_agent_definitions::body(),
            )
            .with_pack(
                pack_agent_dispatch::declaration(),
                ReplayDispatch {
                    inner: pack_agent_dispatch::body(),
                    replay_state: replay_state.clone(),
                },
            )
            .with_pack(
                pack_agent_loop::declaration(),
                pack_agent_loop::body::body_with_local_steps(script.clone()),
            )
            .with_pack(pack_notes::declaration(), pack_notes::body())
            .with_pack(
                pack_experiment_loop::declaration(),
                pack_experiment_loop::body(),
            )
            .with_pack(bench_decl.clone(), bench_body)
            .with_pack(holder_decl.clone(), holder_body),
    );
    for decl in [
        pack_agent_definitions::declaration(),
        pack_agent_dispatch::declaration(),
        pack_agent_loop::declaration(),
        pack_notes::declaration(),
        pack_experiment_loop::declaration(),
        bench_decl,
        holder_decl,
    ] {
        vault.install(&decl);
    }
    vault.never_ask_for_reversible_work();
    let place = home();

    let goal = create_note(&mut vault, "Goal", "score", place);
    let thing = create_note(&mut vault, "Thing", "v0", place);
    let prompt = create_note(&mut vault, "Prompt", "work", place);
    let change = create_note(&mut vault, "Diff", "patch", place);

    let opened: CampaignState = vault.owner(
        exp_verbs::OPEN,
        &OpenArgs {
            target: Target {
                filler: SBENCH,
                thing: thing.clone(),
            },
            goal,
            goal_revision: 1,
            axes: vec![GoalAxis {
                name: "quality".to_string(),
                kind: AxisKind::Primary,
                from: AxisFrom::Cases,
            }],
            incumbent: SBENCH_INCUMBENT,
            scorer: Scorer::Digest,
            axis_filler: None,
            replaces: None,
        },
        place,
    );

    let dev_rec = put_holder_record(&mut vault, b"narrow-dev", "visible dev", place);
    let sealed_rec = put_holder_record(&mut vault, b"narrow-sealed", "secret sealed", place);
    let replay_rec = put_holder_record(&mut vault, b"replay-target", "later sealed text", place);
    let curator = vault.let_in("Curator2", Some(place));
    vault.give(
        Holder::person(curator.person),
        None,
        &[exp_verbs::CASES_AUTHOR, exp_verbs::CASES_SEAL, powers::READ],
        Reach::Vault,
    );
    let _ = cut_and_optionally_seal(
        &mut vault,
        &curator,
        &thing,
        CasePurpose::HeldOut,
        vec![CaseDraft {
            source: sealed_rec.clone(),
            family: family_id(b"narrow-fam"),
            label: None,
        }],
        true,
        place,
    );

    let (writer_def, writer_admitted) = save_and_admit(
        &mut vault,
        definition_fields(
            "recorded-writer",
            vec![
                exp_verbs::FORK,
                HOLDER_GET,
                HOLDER_READ_AND_KEEP,
                HOLDER_REPLAY_CHECK,
                powers::READ,
                SBENCH_MAKE,
                SBENCH_COMPARE,
            ],
            Some(pack_agent_loop::PACK),
        ),
        place,
    );
    let k1 = Id::of(Purpose::new("dispatch.runs.writer"), &[b"rec-w-1"]);
    let c1 = child_id(&vault.owner_person().0, &k1);
    script.script_child(
        c1,
        vec![step_call(
            exp_verbs::FORK,
            &ForkArgs {
                campaign: opened.campaign,
                parent: SBENCH_INCUMBENT,
                change: Some(change),
            },
            place,
            SeatEnd::Ended,
        )],
    );
    let _ = start_child(
        &mut vault,
        None,
        &SpawnArgs {
            definition: writer_def.made.definition,
            version: Some(writer_def.made.version),
            need: Name::new("dispatch.fork"),
            prompt: prompt.clone(),
            narrowing: None,
            id: Some(k1),
        },
        place,
    );
    vault.tick_reports(6);

    // Run 2: SAME agent launched later with a narrow non-forking cut (NO fork/weave!).
    let k2 = Id::of(Purpose::new("dispatch.runs.writer"), &[b"rec-w-2"]);
    let c2 = child_id(&vault.owner_person().0, &k2);
    script.script_child(
        c2,
        vec![
            step_call(
                HOLDER_GET,
                &HolderGetArgs {
                    tag: "rerun-sealed".into(),
                    key: sealed_rec.clone(),
                },
                place,
                SeatEnd::Parked {
                    after_ms: 0,
                    left: b"step2".to_vec(),
                },
            ),
            step_call(
                HOLDER_GET,
                &HolderGetArgs {
                    tag: "rerun-dev".into(),
                    key: dev_rec.clone(),
                },
                place,
                SeatEnd::Ended,
            ),
        ],
    );
    let _ = start_child(
        &mut vault,
        None,
        &SpawnArgs {
            definition: writer_def.made.definition,
            version: Some(writer_def.made.version),
            need: Name::new("dispatch.read_only"),
            prompt: prompt.clone(),
            narrowing: Some(Narrowing {
                verbs: vec![HOLDER_GET],
                places: vec![place],
            }),
            id: Some(k2),
        },
        place,
    );
    vault.tick_reports(6);

    assert_eq!(
        holder_log.get_result("rerun-sealed"),
        None,
        "recorded candidate writer {:?} must remain excluded from sealed sources even in a later narrow non-forking run",
        writer_admitted.agent
    );
    assert_eq!(
        holder_log.get_result("rerun-dev").as_deref(),
        Some("visible dev"),
        "visible control must stay readable in later narrow run"
    );

    // Run 3: kept-answer replay test. Warm-up step 0 establishes a persisted `PackWorkRow::left`.
    // Step 1 Attempt 1 reads `replay_rec` BEFORE sealing (inner `HOLDER_GET` commits its kept
    // answer, outer `HOLDER_REPLAY_CHECK` fails `STALE` with no receipt), and `ReplayDispatch`
    // keeps `PackWorkRow::left` byte-for-byte identical. After sealing `replay_rec`, redelivering
    // step 1 hits `kept_answer_now` on the exact same inner `CallId` -> must withhold!
    let k3 = Id::of(Purpose::new("dispatch.runs.writer"), &[b"rec-w-3"]);
    let c3 = child_id(&vault.owner_person().0, &k3);
    *replay_state.lock().unwrap() = Some((c3, 0));
    script.script_child(
        c3,
        vec![
            step_call(
                HOLDER_GET,
                &HolderGetArgs {
                    tag: "replay-warmup-dev".into(),
                    key: dev_rec.clone(),
                },
                place,
                SeatEnd::Parked {
                    after_ms: 0,
                    left: b"step-1".to_vec(),
                },
            ),
            step_call(
                HOLDER_REPLAY_CHECK,
                &HolderReplayArgs {
                    tag: "replay-sealed".into(),
                    key: replay_rec.clone(),
                },
                place,
                SeatEnd::Parked {
                    after_ms: 50_000,
                    left: b"redeliver".to_vec(),
                },
            ),
            step_call(
                HOLDER_REPLAY_CHECK,
                &HolderReplayArgs {
                    tag: "replay-sealed".into(),
                    key: replay_rec.clone(),
                },
                place,
                SeatEnd::Ended,
            ),
        ],
    );
    let _ = start_child(
        &mut vault,
        None,
        &SpawnArgs {
            definition: writer_def.made.definition,
            version: Some(writer_def.made.version),
            need: Name::new("dispatch.replay"),
            prompt,
            narrowing: Some(Narrowing {
                verbs: vec![HOLDER_GET, HOLDER_READ_AND_KEEP, HOLDER_REPLAY_CHECK],
                places: vec![place],
            }),
            id: Some(k3),
        },
        place,
    );
    vault.tick_reports(6);

    assert_eq!(
        holder_log.replay_events("replay-sealed"),
        vec!["done:later sealed text".to_string()],
        "before sealing, inner read completes and commits its kept answer"
    );

    // Seal `replay_rec` before logical step 0 is redelivered.
    let _ = cut_and_optionally_seal(
        &mut vault,
        &curator,
        &thing,
        CasePurpose::HeldOut,
        vec![CaseDraft {
            source: replay_rec,
            family: family_id(b"replay-fam"),
            label: None,
        }],
        true,
        place,
    );

    vault.tick_after(60_000);
    vault.tick_reports(4);

    assert_eq!(
        holder_log.replay_events("replay-sealed"),
        vec!["done:later sealed text".to_string(), "not_kept".to_string()],
        "after sealing, replay of the same inner CallId under a carried writer run must not leak the pre-seal answer (G34 keeps no answer -> NotKept)"
    );
}
