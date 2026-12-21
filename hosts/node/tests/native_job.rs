//! End-to-end integration tests for `m3-native-one-box-for-the-order`:
//! real `Host`, `Gate`, `host_node::outside::local_scope::install`, `OutsidePort`
//! (`linux-scope.host`), `host_node::native_job`, `pack-gpu-jobs`, `pack-model-routing`,
//! and `pack-budget-presets` exercising a real bounded local unit with an inert pinned payload.

use core_checkin::{Author, Mode, ModeRow, ProofKind, Reply, Subject, Whom, classes, mode_row_id};
use core_gate::core_body::part_a::scope as core_scope;
use core_gate::core_body::part_a::setting::{self as setting_verbs, SlotValue};
use core_gate::core_body::part_b::checkin::{
    self as checkin_verbs, AnswerArgs, ModeChange, OpenAskSeen,
};
use core_gate::core_body::part_b::grant::{GIVE, SHOW, Shown};
use core_gate::core_body::part_b::line::{self as line_verbs, LineArgs, LineSeen};
use core_gate::core_body::part_b::people::{
    self as people_verbs, EnrolKeyArgs, InvitationArgs, InviteArgs, Invited,
};
use core_gate::effect::{LookUp, OutsidePort, RequestFrame, SendOutcome, WireRequest};
use core_gate::tick::TickBudget;
use core_gate::types::{CallAnswer, CallId, CallReq, ReadState};
use core_grant::fold::Give;
use core_grant::{GrantKind, GrantState, Reach};
use core_line::{LineId, LineSpec, Unit, UnitClass};
use core_pack_api::base::fingerprint::{Id, Purpose, file_hash};
use core_pack_api::base::hex;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::{REVERSIBLE_WORK, STANDING_GRANT_WORK};
use core_pack_api::decls::grant::{Holder, pack_holder, powers};
use core_pack_api::decls::secret::{RequestClass, RequestShape};
use core_pack_api::decls::setting::{CompareRule, KeyDecl, PlaceKind, Value as SettingValue};
use core_pack_api::rows::memory::{
    EntityId, NewEntity, Source, TABLE_ENTITY, WriteContext, Writer, WriterClass,
};
use core_pack_api::rows::scope::{Moment, Place, level};
use core_pack_api::rows::store::{
    Batch, DocumentForm, Draft, Expected, KindDecl, RowKey, Shape, View,
};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, Callers, CompiledBody, ContentHash, CoreCalls,
    Declaration, EffectDecl, FarAnswer, HookOutcome, HookPoint, LookUpFrame, OutcomeTold,
    OutsideOutcome, Pin, PortCall, PortDecl, PortOperation, Reach as PortReach, RequestKey, Undo,
    VerbDecl, Version, read_input,
};
use core_people::acts::{KeyClass, PURPOSE_KEY_POSSESSION, possession_message};
use core_people::{PersonId, PersonKind, Presented};
use core_secret::{KeyHandle, Keystore};
use core_setting::SettingPlace;
use host_job_unit::{Backend, Cause, End as UnitEnd, Error as UnitError, Observation, Plan};
use host_node::Host;
use host_node::detached::{Completion, Dispatch, Product, prepare};
use host_node::native_job::{
    self, BindRequest, BoundJob, Error as NativeError, MAX_EXCHANGE_BYTES, MAX_EXCHANGE_ORDINALS,
    WinAuthority,
};
use host_node::outside::local_scope::{self, LocalScope, UNIT, UnitSpec};
use pack_budget_presets::policy::{
    Change as PolicyChange, Class as PolicyClass, Kind as PolicyKind, Limit as PolicyLimit,
    LineKey, Scope as PolicyScope,
};
use pack_gpu_jobs::forms::*;
use pack_gpu_jobs::{keys as gpu_keys, kinds as gpu_kinds, verbs as gpu_verbs, words as gpu_words};
use pack_model_routing::forms::{
    CacheWindows, CallKind, Locality, LoginHandle, Model, OfferAble, OfferRoute, OfferRow,
    OffersAsked, OffersShown, OffersShownOnRoutes, PaidBy, Provider, RowsChanged, route_name_of,
};
use pack_model_routing::job_offer::{AccountTime, Catalogue, LiveFacts, OfferFacts, PlanRefusal};
use pack_model_routing::{keys as model_keys, verbs as model_verbs};
use proofs_host::{Machine, decode};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

const WORKER_ACCOUNT: &str = "worker-acct";

fn tid(label: &str) -> Id {
    Id::of(Purpose::new("test.native_job.e2e"), &[label.as_bytes()])
}

fn zero_id() -> Id {
    let mut raw = [0u8; 33];
    raw[0] = core_base::fingerprint::RULE_VERSION;
    Id::from_stored(&raw).expect("zero id")
}

fn enc<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("plain postcard data")
}

fn dec_exact<T: DeserializeOwned + Serialize>(bytes: &[u8]) -> Option<T> {
    let value = postcard::from_bytes::<T>(bytes).ok()?;
    (postcard::to_allocvec(&value).ok()? == bytes).then_some(value)
}

fn make_protected_dir(path: &Path) {
    fs::create_dir_all(path).expect("create protected dir");
    fs::set_permissions(path, fs::Permissions::from_mode(0o700)).expect("chmod 0700");
}

fn gpu_part(kind: Name, order: Id, rest: &[u8]) -> RowKey {
    let mut key = Vec::with_capacity(34 + rest.len());
    key.extend_from_slice(&order.to_stored());
    key.push(b'/');
    key.extend_from_slice(rest);
    RowKey::new(kind, key)
}

// =================================================================================================
// Minimal fixture packs: talk (wake clock key), notes, tasks, and linux-scope port filler.
// Every product rule under test runs in the real pack-gpu-jobs, pack-model-routing,
// pack-budget-presets, Gate, Host, LocalScope, JobControl, and native_job crates.
// =================================================================================================

fn talk_clock_decl() -> Declaration {
    let mut d = Declaration::new(Name::new("talk"), Version::new(0, 1, 0));
    d.body = BodyForm::None;
    d.keys = vec![
        KeyDecl::new(
            Name::new("talk.wake.clock"),
            SettingValue::Map(BTreeMap::new()),
            SettingValue::Map(BTreeMap::new()),
            CompareRule::NotComparable,
        )
        .at(&[PlaceKind::Vault])
        .risky(),
    ];
    d
}

const NOTES_PACK: Name = Name::new("notes");
const NOTE_KIND: Name = Name::new("notes.note");
const NOTE_PUT: Name = Name::new("notes.put");
const NOTE_ARCHIVE: Name = Name::new("notes.archive");
const NOTE_FORM: Name = Name::new("notes.form");
const NOTE_ROWS: Name = Name::new("notes.rows");
const NOTE_BAD: Name = Name::new("notes.bad");

#[derive(Clone, Debug, Serialize, Deserialize)]
struct NotePutArgs {
    origin: String,
    title: String,
    tags: Vec<String>,
    text: String,
    kind_field: Option<String>,
}

fn notes_decl() -> Declaration {
    let mut d = Declaration::new(NOTES_PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(
        NOTE_KIND,
        TABLE_ENTITY,
        Shape::Entity {
            document: Some(DocumentForm::Text),
        },
    )];
    d.effects = vec![EffectDecl {
        name: NOTE_ROWS,
        guarded: false,
    }];
    d.verbs = vec![
        VerbDecl::write(
            NOTE_PUT,
            NOTE_FORM,
            NOTE_FORM,
            REVERSIBLE_WORK,
            Undo::Unstated,
            &[NOTE_ROWS],
        ),
        VerbDecl::write(
            NOTE_ARCHIVE,
            NOTE_FORM,
            NOTE_FORM,
            REVERSIBLE_WORK,
            Undo::Unstated,
            &[NOTE_ROWS],
        ),
    ];
    d.words.error_words = vec![NOTE_BAD];
    d
}

struct NotesBody;

impl CompiledBody for NotesBody {
    fn pin(&self) -> Pin {
        notes_decl().pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let bad = || Refusal::new(NOTE_BAD, "notes fixture input unreadable");
        let args = postcard::from_bytes::<ActInput>(input)
            .map_err(|_| bad())?
            .args;
        let kind_decl = notes_decl().kinds.into_iter().next().unwrap();
        let wcx = WriteContext {
            writer: Writer {
                id: cx.actor.id,
                class: WriterClass::Human,
            },
            at: cx.at,
        };
        if name == &NOTE_PUT {
            let note: NotePutArgs = postcard::from_bytes(&args).map_err(|_| bad())?;
            let mut fields = BTreeMap::from([("tags".to_owned(), note.tags.join("\n"))]);
            if let Some(kf) = note.kind_field {
                fields.insert("kind".to_owned(), kf);
            }
            let new = NewEntity {
                origin: [b"act/".as_slice(), &cx.act.to_stored()].concat(),
                place: cx.place,
                label: note.title,
                fields,
                level: level::PRIVATE,
                document: Some(note.text),
                source: Source::UserStated,
                written_from: Vec::new(),
            };
            let (EntityId(id), batch) = core.memory().put_entity(view, &kind_decl, &wcx, new)?;
            return Ok(Answer {
                output: enc(&id),
                batch,
                ..Answer::default()
            });
        }
        if name == &NOTE_ARCHIVE {
            let id: Id = postcard::from_bytes(&args).map_err(|_| bad())?;
            let key = RowKey::by_id(TABLE_ENTITY, id);
            let batch = core.memory().archive(view, &wcx, &key).map_err(|_| bad())?;
            return Ok(Answer {
                output: enc(&id),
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
        Ok(Vec::new())
    }
}

const TASKS_PACK: Name = Name::new("tasks");
const TASK_KIND: Name = Name::new("tasks.task");
const TASK_FACT: Name = Name::new("tasks.fact");
const TASK_PUT: Name = Name::new("tasks.put");
const TASK_EDIT: Name = Name::new("tasks.edit");
const TASK_GET: Name = Name::new("tasks.get");
const TASK_BRIEF: Name = Name::new("tasks.brief");
const TASK_FORM: Name = Name::new("tasks.form");
const TASK_ROWS: Name = Name::new("tasks.rows");
const TASK_BAD: Name = Name::new("tasks.bad");

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Brief {
    objective: String,
    intent: String,
    limits: Vec<String>,
    read_first: Vec<String>,
    done_means: Vec<String>,
    ask_when: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct TaskPutArgs {
    origin: String,
    given: Id,
    by: Id,
    to: Id,
    objective: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct TaskEditArgs {
    task: Id,
    objective: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct StoredTaskFact {
    given: Id,
    by: Id,
    to: Id,
    revision: u32,
    brief: Brief,
}

fn tasks_decl() -> Declaration {
    let mut d = Declaration::new(TASKS_PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![
        KindDecl::new(
            TASK_KIND,
            TABLE_ENTITY,
            Shape::Entity {
                document: Some(DocumentForm::Text),
            },
        ),
        KindDecl::new(TASK_FACT, TASK_FACT, Shape::Table)
            .read_by(core_pack_api::rows::store::ReaderRule::AnyoneInThePlace),
        KindDecl::new(
            Name::new("tasks.report"),
            Name::new("tasks.report"),
            Shape::Table,
        )
        .read_by(core_pack_api::rows::store::ReaderRule::AnyoneInThePlace),
        KindDecl::new(
            Name::new("tasks.result"),
            Name::new("tasks.result"),
            Shape::Table,
        )
        .read_by(core_pack_api::rows::store::ReaderRule::AnyoneInThePlace),
    ];
    d.effects = vec![EffectDecl {
        name: TASK_ROWS,
        guarded: false,
    }];
    d.verbs = vec![
        VerbDecl::write(
            TASK_PUT,
            TASK_FORM,
            TASK_FORM,
            REVERSIBLE_WORK,
            Undo::Unstated,
            &[TASK_ROWS],
        ),
        VerbDecl::write(
            TASK_EDIT,
            TASK_FORM,
            TASK_FORM,
            REVERSIBLE_WORK,
            Undo::Unstated,
            &[TASK_ROWS],
        ),
        VerbDecl::read(TASK_GET, TASK_FORM, TASK_FORM),
        VerbDecl::read(TASK_BRIEF, TASK_FORM, TASK_FORM),
    ];
    d.words.error_words = vec![TASK_BAD];
    d
}

fn task_fact_key(task: Id, rev: u32) -> RowKey {
    let mut k = Vec::with_capacity(48);
    k.extend_from_slice(&task.to_stored());
    k.extend_from_slice(format!("/r{rev:08}").as_bytes());
    RowKey::new(TASK_FACT, k)
}

fn latest_task_fact(view: &dyn View, task: Id) -> Option<StoredTaskFact> {
    let mut best: Option<StoredTaskFact> = None;
    for (_, row) in view.scan(&TASK_FACT, &task.to_stored()) {
        if let Ok(fact) = row.read_in_form::<StoredTaskFact>()
            && best.as_ref().is_none_or(|b| fact.revision > b.revision)
        {
            best = Some(fact);
        }
    }
    best
}

fn collect_task_versions(view: &dyn View, task: Id) -> Option<Vec<(RowKey, Id)>> {
    let mut keys = BTreeSet::from([RowKey::by_id(TABLE_ENTITY, task)]);
    for table in [
        "tasks.fact",
        "tasks.result",
        "tasks.report",
        "memory.document",
    ]
    .map(Name::new)
    {
        for (k, _) in view.scan(&table, &task.to_stored()) {
            keys.insert(RowKey::new(table.clone(), k));
        }
    }
    let mut versions = Vec::with_capacity(keys.len());
    for key in keys {
        let row = view.get(&key)?;
        versions.push((key, row.version()));
    }
    Some(versions)
}

struct TasksBody;

impl CompiledBody for TasksBody {
    fn pin(&self) -> Pin {
        tasks_decl().pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let bad = || Refusal::new(TASK_BAD, "tasks fixture input unreadable");
        let args = postcard::from_bytes::<ActInput>(input)
            .map_err(|_| bad())?
            .args;
        if name == &TASK_PUT {
            let req: TaskPutArgs = postcard::from_bytes(&args).map_err(|_| bad())?;
            let kind_decl = tasks_decl().kinds.into_iter().next().unwrap();
            let wcx = WriteContext {
                writer: Writer {
                    id: cx.actor.id,
                    class: WriterClass::Human,
                },
                at: cx.at,
            };
            let new = NewEntity {
                origin: [b"task/".as_slice(), &cx.act.to_stored()].concat(),
                place: cx.place,
                label: req.objective.clone(),
                fields: BTreeMap::new(),
                level: level::PRIVATE,
                document: None,
                source: Source::UserStated,
                written_from: Vec::new(),
            };
            let (EntityId(task_id), batch) =
                core.memory().put_entity(view, &kind_decl, &wcx, new)?;
            let fact = StoredTaskFact {
                given: req.given,
                by: req.by,
                to: req.to,
                revision: 1,
                brief: Brief {
                    objective: req.objective,
                    intent: "deliver bounded native result".into(),
                    limits: vec!["no network".into()],
                    read_first: vec!["in/brief.txt".into()],
                    done_means: vec!["verified RESULT".into()],
                    ask_when: vec![],
                },
            };
            let draft = Draft::in_form(task_fact_key(task_id, 1), TASK_FACT, cx.place, &fact)
                .map_err(|_| bad())?;
            return Ok(Answer {
                output: enc(&task_id),
                batch: batch.put(draft),
                ..Answer::default()
            });
        }
        if name == &TASK_EDIT {
            let req: TaskEditArgs = postcard::from_bytes(&args).map_err(|_| bad())?;
            let mut fact = latest_task_fact(view, req.task).ok_or_else(bad)?;
            fact.revision += 1;
            fact.brief.objective = req.objective;
            let draft = Draft::in_form(
                task_fact_key(req.task, fact.revision),
                TASK_FACT,
                cx.place,
                &fact,
            )
            .map_err(|_| bad())?;
            return Ok(Answer {
                output: enc(&fact.revision),
                batch: Batch::new().put(draft),
                ..Answer::default()
            });
        }
        if name == &TASK_GET {
            let query: DispatchQuery = postcard::from_bytes(&args).map_err(|_| bad())?;
            let entity = view
                .get(&RowKey::by_id(TABLE_ENTITY, query.task))
                .ok_or_else(bad)?;
            let fact = latest_task_fact(view, query.task).ok_or_else(bad)?;
            let versions = collect_task_versions(view, query.task).ok_or_else(bad)?;
            let seen = DispatchSeen {
                task: query.task,
                place: entity.place,
                given: fact.given,
                by: fact.by,
                to: fact.to,
                attempt: None,
                revision: fact.revision,
                digest: file_hash(&enc(&fact.brief)),
                versions,
            };
            let tail = enc(&Some(seen));
            let mut out = Vec::with_capacity(tail.len() + 4);
            out.extend_from_slice(&tail);
            out.extend_from_slice(&(tail.len() as u32).to_le_bytes());
            return Ok(Answer {
                output: out,
                ..Answer::default()
            });
        }
        if name == &TASK_BRIEF {
            let (task_id, _rev): (Id, u32) = postcard::from_bytes(&args).map_err(|_| bad())?;
            let fact = latest_task_fact(view, task_id).ok_or_else(bad)?;
            let payload = (
                task_id,
                fact.revision,
                fact.revision,
                fact.brief,
                None::<u8>,
            );
            return Ok(Answer {
                output: enc(&payload),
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
        Ok(Vec::new())
    }
}

const LS_PACK: Name = Name::new("linux-scope");
const LS_HOST: &str = "linux-scope.host";
const LS_PORT: Name = Name::new(LS_HOST);
const LS_SCOPE: Name = Name::new("gpu.scope");
const LS_JOURNAL: Name = Name::new("linux-scope.journal");
const LS_OUTCOME: Name = Name::new("linux-scope.outcome");
const LS_RECEIPT: &str = "/scope/receipt";
const LS_BAD: Name = Name::new("linux-scope.bad");

#[derive(Clone, Debug, Serialize, Deserialize)]
struct LsPending {
    operation: Name,
    request: RequestKey,
    at: Moment,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct LsJournalRow {
    key: Id,
    state: ScopeState,
    pending: Option<LsPending>,
    updated_at: Moment,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LsOp {
    Describe,
    Launch,
    LookUp,
    Stop,
    Signal,
    Output,
    Forget,
}

impl LsOp {
    const ALL: [Self; 7] = [
        Self::Describe,
        Self::Launch,
        Self::LookUp,
        Self::Stop,
        Self::Signal,
        Self::Output,
        Self::Forget,
    ];

    fn suffix(self) -> &'static str {
        match self {
            Self::Describe => "describe",
            Self::Launch => "launch",
            Self::LookUp => "look_up",
            Self::Stop => "stop",
            Self::Signal => "signal",
            Self::Output => "output",
            Self::Forget => "forget",
        }
    }

    fn under(self, parent: Name) -> Name {
        Name::parse(&format!("{parent}.{}", self.suffix())).unwrap()
    }

    fn path(self) -> String {
        format!("/scope/{}", self.suffix())
    }

    fn class(self) -> RequestClass {
        match self {
            Self::Describe | Self::LookUp | Self::Output => RequestClass::Read,
            Self::Launch | Self::Stop | Self::Signal => RequestClass::Write,
            Self::Forget => RequestClass::Destructive,
        }
    }
}

fn linux_scope_decl() -> Declaration {
    let nothing = Name::new("linux-scope.form.nothing");
    let frame = Name::new("linux-scope.form.frame");
    let far = Name::new("linux-scope.form.far");
    let form = Name::new("linux-scope.form.any");
    let mut d = Declaration::new(LS_PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds
        .push(KindDecl::new(LS_JOURNAL, LS_JOURNAL, Shape::Table));
    d.effects.push(EffectDecl {
        name: LS_JOURNAL,
        guarded: false,
    });
    d.ports_filled.push(LS_SCOPE);
    let mut host = PortDecl::new(LS_PORT, frame.clone(), far.clone());
    for op in LsOp::ALL {
        let name = op.under(LS_PACK);
        let operation = op.under(LS_PORT);
        let effect = op.class() != RequestClass::Read;
        let mut entry = match op {
            LsOp::Describe | LsOp::Output => VerbDecl::read(name, form.clone(), form.clone()),
            LsOp::LookUp => VerbDecl::write(
                name,
                form.clone(),
                form.clone(),
                REVERSIBLE_WORK,
                Undo::Unstated,
                &[LS_JOURNAL],
            ),
            LsOp::Launch | LsOp::Signal | LsOp::Stop | LsOp::Forget => {
                let mut v = VerbDecl::write(
                    name,
                    form.clone(),
                    form.clone(),
                    REVERSIBLE_WORK,
                    Undo::Unstated,
                    &[LS_JOURNAL],
                );
                v.on_outcome = Some(LS_OUTCOME);
                v
            }
        }
        .filling(LS_SCOPE, op.under(LS_SCOPE))
        .calling(LS_PORT, operation.clone());
        if effect {
            d.effects.push(EffectDecl {
                name: operation.clone(),
                guarded: true,
            });
            entry.effects.push(operation.clone());
            d.never_sent_again.push((LS_PORT, operation.clone()));
        }
        d.verbs.push(entry);
        let reach = if effect {
            PortReach::EffectOutside
        } else {
            PortReach::ReadOutside
        };
        host.operations.push(PortOperation {
            look_up: effect,
            ..PortOperation::new(operation, reach, frame.clone(), far.clone())
        });
        d.requests.shapes.push(RequestShape {
            host: LS_HOST.into(),
            method: "POST".into(),
            path: op.path(),
            class: op.class(),
        });
    }
    d.ports_offered.push(host);
    d.requests.shapes.push(RequestShape {
        host: LS_HOST.into(),
        method: "GET".into(),
        path: LS_RECEIPT.into(),
        class: RequestClass::Read,
    });
    d.verbs.push(VerbDecl {
        callers: Callers::CoreOnly,
        ..VerbDecl::write(
            LS_OUTCOME,
            form,
            nothing,
            STANDING_GRANT_WORK,
            Undo::Unstated,
            &[LS_JOURNAL],
        )
    });
    d.grant_asked.powers = d.verbs.iter().map(|v| v.power.clone()).collect();
    d.words.error_words = vec![LS_BAD];
    d
}

struct LinuxScopeBody {
    decl: Declaration,
}

impl LinuxScopeBody {
    fn new() -> Self {
        Self {
            decl: linux_scope_decl(),
        }
    }
}

impl CompiledBody for LinuxScopeBody {
    fn pin(&self) -> Pin {
        self.decl.pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        bytes: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let bad = || Refusal::new(LS_BAD, "linux-scope fixture error");
        let entry = self
            .decl
            .verbs
            .iter()
            .find(|v| &v.name == name)
            .ok_or_else(bad)?;
        let _ = read_input(entry, &cx.place, bytes).map_err(|_| bad())?;
        let args = postcard::from_bytes::<ActInput>(bytes)
            .map_err(|_| bad())?
            .args;

        if name == &LS_OUTCOME {
            let told: OutcomeTold = dec_exact(&args).ok_or_else(bad)?;
            let OutsideOutcome::Sent { answer } = told.outcome else {
                return Ok(Answer::default());
            };
            let far = FarAnswer::read(&answer).ok_or_else(bad)?;
            if far.status != 200 || told.port != LS_PORT {
                return Ok(Answer::default());
            }
            let observed: ScopeState = dec_exact(&far.body).ok_or_else(bad)?;
            let req_key = RequestKey {
                act: told.act,
                number: told.request,
            };
            for (_, row) in view.scan(&LS_JOURNAL, &[]) {
                if !row.place.is_inside(&cx.place) {
                    continue;
                }
                let Ok(mut journal) = row.read_in_form::<LsJournalRow>() else {
                    continue;
                };
                if journal.pending.as_ref().map(|p| p.request) != Some(req_key) {
                    continue;
                }
                let forget = LsOp::Forget.under(LS_PORT);
                let settles = match &observed {
                    ScopeState::Running { .. }
                    | ScopeState::Stopping
                    | ScopeState::Ended { .. } => true,
                    ScopeState::NotKnown => {
                        journal.pending.as_ref().map(|p| &p.operation) == Some(&forget)
                            && matches!(journal.state, ScopeState::Ended { .. })
                    }
                    ScopeState::CannotTell => false,
                };
                if !settles {
                    return Ok(Answer::default());
                }
                if !matches!(journal.state, ScopeState::Ended { .. }) {
                    journal.state = observed;
                }
                journal.pending = None;
                journal.updated_at = cx.at;
                let key = RowKey::by_id(LS_JOURNAL, journal.key);
                let draft = Draft::in_form(key.clone(), LS_JOURNAL, row.place, &journal)
                    .map_err(|_| bad())?;
                return Ok(Answer {
                    batch: Batch::new()
                        .expect(key, Expected::Version(row.version()))
                        .put(draft),
                    ..Answer::default()
                });
            }
            return Ok(Answer::default());
        }

        let op = LsOp::ALL
            .into_iter()
            .find(|o| &o.under(LS_PACK) == name)
            .ok_or_else(bad)?;
        let call_host = |body: Vec<u8>, look_up: Option<LookUpFrame>| {
            let request = RequestFrame {
                host: LS_HOST.into(),
                method: "POST".into(),
                path: op.path(),
                body,
                look_up,
                ..RequestFrame::default()
            };
            core.call_port(
                &PortCall::new(LS_PORT, op.under(LS_PORT)),
                &request.encode(),
                None,
            )
        };
        match op {
            LsOp::Describe | LsOp::Output => {
                let resp = call_host(args, None).answered()?;
                let far = FarAnswer::read(&resp).ok_or_else(bad)?;
                if far.status != 200 {
                    return Err(bad());
                }
                Ok(Answer {
                    output: far.body,
                    ..Answer::default()
                })
            }
            LsOp::LookUp => {
                let ScopeKey { key } = dec_exact(&args).ok_or_else(bad)?;
                let resp = call_host(args, None).answered()?;
                let far = FarAnswer::read(&resp).ok_or_else(bad)?;
                if far.status != 200 {
                    return Err(bad());
                }
                let observed: ScopeState = dec_exact(&far.body).ok_or_else(bad)?;
                let rkey = RowKey::by_id(LS_JOURNAL, key);
                let stored = view.get(&rkey);
                let mut journal = match &stored {
                    Some(r) => r.read_in_form::<LsJournalRow>().map_err(|_| bad())?,
                    None => LsJournalRow {
                        key,
                        state: observed.clone(),
                        pending: None,
                        updated_at: cx.at,
                    },
                };
                if stored.is_some() {
                    journal.state = match (&journal.state, &observed) {
                        (ScopeState::Ended { .. }, _) => journal.state.clone(),
                        (_, ScopeState::NotKnown) if journal.pending.is_some() => {
                            journal.state.clone()
                        }
                        (ScopeState::NotKnown, ScopeState::NotKnown) => ScopeState::NotKnown,
                        (_, ScopeState::NotKnown) => ScopeState::CannotTell,
                        _ => observed,
                    };
                    journal.updated_at = cx.at;
                }
                let (exp, place) = match &stored {
                    Some(r) => (Expected::Version(r.version()), r.place),
                    None => (Expected::Absent, cx.place),
                };
                let draft =
                    Draft::in_form(rkey.clone(), LS_JOURNAL, place, &journal).map_err(|_| bad())?;
                Ok(Answer {
                    output: far.body,
                    batch: Batch::new().expect(rkey, exp).put(draft),
                    ..Answer::default()
                })
            }
            LsOp::Launch | LsOp::Stop | LsOp::Signal | LsOp::Forget => {
                let key = match op {
                    LsOp::Launch => dec_exact::<ScopeLaunch>(&args).ok_or_else(bad)?.key,
                    LsOp::Signal => dec_exact::<ScopeSignal>(&args).ok_or_else(bad)?.key,
                    LsOp::Stop | LsOp::Forget => dec_exact::<ScopeKey>(&args).ok_or_else(bad)?.key,
                    _ => unreachable!(),
                };
                let rkey = RowKey::by_id(LS_JOURNAL, key);
                let stored = view.get(&rkey);
                let mut journal = match &stored {
                    Some(r) => r.read_in_form::<LsJournalRow>().map_err(|_| bad())?,
                    None => LsJournalRow {
                        key,
                        state: ScopeState::CannotTell,
                        pending: None,
                        updated_at: cx.at,
                    },
                };
                let unconfirmed = if op == LsOp::Launch {
                    ScopeState::NotKnown
                } else {
                    ScopeState::CannotTell
                };
                if stored.is_some() {
                    if let Some(p) = &journal.pending {
                        let waits = matches!(op, LsOp::Launch | LsOp::Forget)
                            || p.operation == op.under(LS_PORT);
                        if waits {
                            return Ok(Answer {
                                output: enc(&unconfirmed),
                                ..Answer::default()
                            });
                        }
                    } else {
                        match (op, &journal.state) {
                            (LsOp::Launch, ScopeState::NotKnown) => {}
                            (LsOp::Launch, state)
                            | (
                                LsOp::Stop | LsOp::Signal,
                                state @ (ScopeState::Stopping | ScopeState::Ended { .. }),
                            ) => {
                                return Ok(Answer {
                                    output: enc(state),
                                    ..Answer::default()
                                });
                            }
                            _ => {}
                        }
                    }
                }
                let look_up = LookUpFrame {
                    method: "GET".into(),
                    path: LS_RECEIPT.into(),
                    query: vec![
                        ("key".into(), key.to_hex()),
                        ("op".into(), op.suffix().into()),
                        ("act".into(), cx.act.to_hex()),
                    ],
                    headers: Vec::new(),
                };
                let request = call_host(args, Some(look_up)).journalled()?;
                if matches!(journal.state, ScopeState::NotKnown) {
                    journal.state = ScopeState::CannotTell;
                }
                journal.pending = Some(LsPending {
                    operation: op.under(LS_PORT),
                    request,
                    at: cx.at,
                });
                journal.updated_at = cx.at;
                let (exp, place) = match &stored {
                    Some(r) => (Expected::Version(r.version()), r.place),
                    None => (Expected::Absent, cx.place),
                };
                let draft =
                    Draft::in_form(rkey.clone(), LS_JOURNAL, place, &journal).map_err(|_| bad())?;
                Ok(Answer {
                    output: enc(&unconfirmed),
                    batch: Batch::new().expect(rkey, exp).put(draft),
                    ..Answer::default()
                })
            }
        }
    }

    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

// =================================================================================================
// Real bounded local-unit test backend (no model, no network; supports stop & lost-ack faults).
// =================================================================================================

#[derive(Default)]
struct ControlledBackend {
    plans: Mutex<BTreeMap<Id, Vec<Plan>>>,
    observations: Mutex<BTreeMap<Id, Observation>>,
    stops: Mutex<BTreeMap<Id, usize>>,
    fail_exec_keys: Mutex<BTreeSet<Id>>,
}

impl ControlledBackend {
    fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    fn exec_count(&self, key: Id) -> usize {
        self.plans
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&key)
            .map_or(0, Vec::len)
    }

    fn total_execs(&self) -> usize {
        self.plans
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .values()
            .map(Vec::len)
            .sum()
    }

    fn stop_count(&self, key: Id) -> usize {
        self.stops
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&key)
            .copied()
            .unwrap_or(0)
    }

    fn last_plan(&self, key: Id) -> Option<Plan> {
        self.plans
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&key)
            .and_then(|v| v.last())
            .cloned()
    }

    fn inject_lost_ack_and_negative_lookup(&self, key: Id) {
        self.fail_exec_keys
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(key);
        self.observations
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(key, Observation::Unknown);
    }

    fn finish_exited(&self, key: Id, exit_code: i32, measured_ms: u64) -> UnitEnd {
        let plan = self
            .last_plan(key)
            .expect("unit must have executed before finishing");
        let empty = Moment(plan.start.0.saturating_add(measured_ms));
        let end = UnitEnd {
            key,
            unit: plan.unit.clone(),
            cause: Cause::Exited,
            exit: Some(exit_code),
            start: plan.start,
            empty,
            release: Id::of(
                Purpose::new("test.native_job.unit.release"),
                &[key.as_bytes(), &empty.0.to_be_bytes()],
            ),
        };
        self.observations
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(key, Observation::Empty(end.clone()));
        end
    }
}

impl Backend for ControlledBackend {
    fn isolate(&self, _plan: &Plan) -> Result<(), UnitError> {
        Ok(())
    }

    fn arm(&self, _plan: &Plan, _journal: &Path) -> Result<(), UnitError> {
        Ok(())
    }

    fn exec(&self, plan: &Plan) -> Result<(), UnitError> {
        self.plans
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .entry(plan.request.key)
            .or_default()
            .push(plan.clone());
        if self
            .fail_exec_keys
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .contains(&plan.request.key)
        {
            return Err(UnitError::Io);
        }
        self.observations
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .entry(plan.request.key)
            .or_insert(Observation::Live);
        Ok(())
    }

    fn observe(&self, plan: &Plan) -> Result<Observation, UnitError> {
        Ok(self
            .observations
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&plan.request.key)
            .cloned()
            .unwrap_or(Observation::Unknown))
    }

    fn stop(&self, plan: &Plan) -> Result<(), UnitError> {
        *self
            .stops
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .entry(plan.request.key)
            .or_insert(0) += 1;
        Ok(())
    }
}

// =================================================================================================
// Disposable per-case harness with distinct owner, lead, carrier, resident, and unentitled peer.
// =================================================================================================

#[derive(Clone, Copy)]
struct Seat {
    person: PersonId,
    key: KeyHandle,
}

struct TestHarness {
    _tmp: tempfile::TempDir,
    machine: Machine,
    host: Option<Host>,
    port: Arc<dyn OutsidePort + Send + Sync>,
    spy: Arc<SpyPort>,
    backend: Arc<ControlledBackend>,
    device: Keystore,
    scope: LocalScope,
    place: Place,
    control_place: Place,
    vault_id: Option<core_vault::VaultId>,
    machine_id: Id,
    owner: PersonId,
    lead: Seat,
    carrier: Seat,
    resident: Seat,
    peer: Seat,
    lead_grant: Id,
    room: Id,
    line: LineId,
    acct_alpha: Id,
    native_entry_rel: String,
    native_entry_hash: ContentHash,
    attached_entry_rel: String,
    attached_entry_hash: ContentHash,
    input_rel: String,
    input_hash: ContentHash,
    input_file_hash: [u8; 32],
    rule_rev: Id,
    offer_rev: Id,
    offer_beta_rev: Id,
    rev_place: Id,
    rev_ctrl: Id,
    seq: AtomicU64,
}

struct LiveCatalogue {
    facts: LiveFacts,
    shown: OffersShownOnRoutes,
}

impl Catalogue for LiveCatalogue {
    fn facts(&self) -> Result<LiveFacts, PlanRefusal> {
        Ok(self.facts.clone())
    }

    fn offers(&self, _asked: &OffersAsked) -> Result<OffersShownOnRoutes, PlanRefusal> {
        Ok(self.shown.clone())
    }
}

struct PreparedNative {
    ticket: JobTicket,
    workload_pin: WorkloadPin,
    order: Id,
    key: Id,
    bind_req: BindRequest,
    task_id: Id,
    request_note: Id,
}

impl TestHarness {
    fn new(tag: &str, with_wake_clock: bool) -> Self {
        let tmp = tempfile::tempdir().expect("tempdir");
        let mirror = tmp.path().join("mirror");
        let state = tmp.path().join("state");
        let scratch = tmp.path().join("scratch");
        fs::create_dir_all(mirror.join("bin")).expect("mirror/bin");
        fs::create_dir_all(mirror.join("in")).expect("mirror/in");
        make_protected_dir(&state);
        make_protected_dir(&scratch);

        let native_entry_rel = "bin/native_worker".to_string();
        let attached_entry_rel = "bin/attached_worker".to_string();
        let input_rel = "in/brief.txt".to_string();

        let native_bytes = format!("#!/bin/sh\n# inert native payload {tag}\n").into_bytes();
        let attached_bytes = format!("#!/bin/sh\n# inert attached payload {tag}\n").into_bytes();
        let input_bytes = format!("inert-input-{tag}\n").into_bytes();

        fs::write(mirror.join(&native_entry_rel), &native_bytes).expect("write native payload");
        fs::write(mirror.join(&attached_entry_rel), &attached_bytes)
            .expect("write attached payload");
        fs::write(mirror.join(&input_rel), &input_bytes).expect("write input");

        let native_entry_hash = ContentHash::of(&native_bytes);
        let attached_entry_hash = ContentHash::of(&attached_bytes);
        let input_hash = ContentHash::of(&input_bytes);
        let input_file_hash = file_hash(&input_bytes);

        let machine = Machine::new();
        machine.at(100_000);
        let mut device = Keystore::open(&tmp.path().join("device-keys")).expect("device keystore");
        let placeholder_key = device.generate();

        let place = Place::whole_world(tid(&format!("world-{tag}")));
        let control_place = Place::whole_world(tid(&format!("control-world-{tag}")));
        let backend = ControlledBackend::new();

        // First open once to discover machine_id, vault_id, owner, seats, room, and line, then
        // reopen with LocalScope installed on exact vault ids.
        let compiled_packs = || {
            vec![
                talk_clock_decl(),
                notes_decl(),
                tasks_decl(),
                pack_model_routing::declaration(),
                pack_budget_presets::declaration(),
                pack_gpu_jobs::declaration(),
                linux_scope_decl(),
            ]
        };
        let pack_bodies = || -> Vec<Arc<dyn CompiledBody + Send + Sync>> {
            vec![
                Arc::new(NotesBody),
                Arc::new(TasksBody),
                Arc::new(pack_model_routing::body()),
                Arc::new(pack_budget_presets::BudgetBody::new()),
                Arc::new(pack_gpu_jobs::body()),
                Arc::new(LinuxScopeBody::new()),
            ]
        };

        let mut opening = machine.opening();
        opening.compiled = compiled_packs();
        opening.bodies = pack_bodies();
        let host = Host::open(opening).expect("initial host open");
        let report = host.gate().open_report().expect("open report");
        let machine_id = host.gate().machine();
        let vault_id = report.vault;
        let owner = host.gate().first_person().expect("first person owner");
        let dummy_port: Arc<dyn OutsidePort + Send + Sync> = Arc::new(DummyPort);
        let dummy_spy = SpyPort::new(dummy_port.clone());

        let mut h = Self {
            _tmp: tmp,
            machine,
            host: Some(host),
            port: dummy_port,
            spy: dummy_spy,
            backend: backend.clone(),
            device,
            scope: LocalScope {
                machine: machine_id,
                place,
                room: tid("placeholder-room"),
                lead: tid("placeholder-lead"),
                mirror: mirror.clone(),
                state: state.clone(),
                scratch: scratch.clone(),
                account: WORKER_ACCOUNT.into(),
                line: tid("placeholder-line"),
                unit: Name::new("second"),
            },
            place,
            control_place,
            vault_id,
            machine_id,
            owner,
            lead: Seat {
                person: PersonId(tid("tmp-l")),
                key: placeholder_key,
            },
            carrier: Seat {
                person: PersonId(tid("tmp-c")),
                key: placeholder_key,
            },
            resident: Seat {
                person: PersonId(tid("tmp-r")),
                key: placeholder_key,
            },
            peer: Seat {
                person: PersonId(tid("tmp-p")),
                key: placeholder_key,
            },
            lead_grant: tid("tmp-g"),
            room: tid("tmp-room"),
            line: LineId(tid("tmp-line")),
            acct_alpha: tid(&format!("acct-alpha-{tag}")),
            native_entry_rel,
            native_entry_hash,
            attached_entry_rel,
            attached_entry_hash,
            input_rel,
            input_hash,
            input_file_hash,
            rule_rev: tid("tmp-rule"),
            offer_rev: tid("tmp-offer"),
            offer_beta_rev: tid("tmp-offer-beta"),
            rev_place: tid("tmp-rp"),
            rev_ctrl: tid("tmp-rc"),
            seq: AtomicU64::new(1),
        };

        // Install all packs and set reversible work to NeverAsk for clean host execution.
        for decl in compiled_packs() {
            let call = h.next_call("pack.install");
            let input = ActInput {
                args: decl.encode(),
                ..ActInput::default()
            }
            .encode();
            let ans = h
                .host
                .as_mut()
                .unwrap()
                .call_with_this_machines_key(
                    call,
                    Name::new("pack.install"),
                    input,
                    core_vault::log::log_place(),
                )
                .expect("pack.install");
            h.confirm_if_held(ans, "pack.install");
            h.step_ticks(2, 100);
        }
        h.never_ask_reversible();

        // Provision distinct seats with fresh private keys.
        h.lead = h.enrol_person("ordering-lead");
        h.carrier = h.enrol_person("carrier");
        h.resident = h.enrol_person("resident-builder");
        h.peer = h.enrol_person("unentitled-peer");
        assert_eq!(
            BTreeSet::from([
                h.owner.0,
                h.lead.person.0,
                h.carrier.person.0,
                h.resident.person.0,
                h.peer.person.0,
            ])
            .len(),
            5
        );

        // Make return room and admit lead, carrier, resident.
        let room: Id = h.owner_done_at(Name::new("scope.make_room"), &(), place);
        for who in [h.lead.person.0, h.carrier.person.0, h.resident.person.0] {
            let add = core_scope::RoomAdd {
                room,
                who,
                history: core_scope::History::Full,
                role: None,
            };
            let _: () = h.owner_done_at(Name::new("scope.add_to_room"), &add, place);
        }
        h.room = room;

        // Open ComputeSeconds line issued by this machine with cap = 300s.
        let line: LineId = h.owner_done(
            line_verbs::OPEN,
            &LineSpec {
                payer: owner.0,
                unit: Unit {
                    class: UnitClass::ComputeSeconds,
                    name: Name::new("second"),
                },
                place,
                issuer: None,
            },
            core_vault::log::log_place(),
        );
        h.line = line;
        h.set_setting(
            Name::new("line.cap"),
            SettingPlace::Item(line.0),
            SettingValue::Int(300),
        );

        // Fast loop cadences + local-scope execution settings.
        let fast_every = core_pack_api::decls::schedule::Trigger::Every {
            period_ms: 50,
            first: None,
        }
        .to_value();
        h.set_setting(
            gpu_keys::LOOP_PLACE_EVERY,
            SettingPlace::Vault,
            fast_every.clone(),
        );
        h.set_setting(gpu_keys::LOOP_SERVE_EVERY, SettingPlace::Vault, fast_every);
        h.set_setting(
            gpu_keys::SCOPE_FILLED_BY,
            SettingPlace::Machine(machine_id),
            SettingValue::Text("linux-scope".into()),
        );
        h.set_setting(
            gpu_keys::MACHINE_EXECUTION,
            SettingPlace::Machine(machine_id),
            SettingValue::Name(Name::new("on")),
        );

        if with_wake_clock {
            let wake_map = SettingValue::Map(BTreeMap::from([(
                place.world.to_hex(),
                SettingValue::Map(BTreeMap::from([
                    ("gap_s".into(), SettingValue::Int(1)),
                    ("per_hour".into(), SettingValue::Int(60)),
                    ("deadline_s".into(), SettingValue::Int(300)),
                ])),
            )]));
            h.set_setting(Name::new("talk.wake.clock"), SettingPlace::Vault, wake_map);
        }

        // Write initial Owner "resumed" wake-pause notes at both place and control_place.
        h.rev_place = h.owner_wake_pause(place, "resumed");
        h.rev_ctrl = h.owner_wake_pause(control_place, "resumed");

        // Populate model catalogue (PaidBy::Plan) + roles.
        let prov = Provider {
            name: "prov-alpha".into(),
            filler: Name::new("wire_chat"),
            locality: Locality::ThirdParty,
            host: Some("alpha.invalid".into()),
            base_path: "/v1".into(),
            login: Some(LoginHandle {
                login: tid(&format!("login-alpha-{tag}")),
                account: h.acct_alpha,
            }),
            codecs: BTreeMap::from([(CallKind::Generate, "openai.chat".into())]),
            requests_a_minute: 0,
            cache: CacheWindows::default(),
            prepaid: false,
            sends_output_cap: false,
            max_output_tokens: 0,
        };
        let _: RowsChanged = h.owner_done(model_verbs::PROVIDER_PUT, &prov, place);

        for (model_id, offer_name) in [("fam/alpha-1", "offer-alpha"), ("fam/beta-2", "offer-beta")]
        {
            let model = Model {
                id: model_id.into(),
                kinds: vec![CallKind::Generate],
                takes_images: false,
                takes_audio: false,
                context_tokens: 32_768,
                max_output_tokens: 4_096,
                prices: Default::default(),
                descriptions: [model_id.into(), String::new(), String::new(), String::new()],
                scores: vec![],
                retires_at: None,
                abilities: vec![],
            };
            let _: RowsChanged = h.owner_done(model_verbs::MODEL_PUT, &model, place);
            let offer = OfferRow {
                name: offer_name.into(),
                model: model_id.into(),
                provider: "prov-alpha".into(),
                wire_model: offer_name.into(),
                kinds: vec![CallKind::Generate],
                paid: PaidBy::Plan,
                outside_agent: false,
            };
            let _: RowsChanged = h.owner_done(model_verbs::OFFER_PUT, &offer, place);
        }

        h.set_setting(
            model_keys::ROLES,
            SettingPlace::Vault,
            SettingValue::Map(BTreeMap::from([(
                "build.hardest".into(),
                SettingValue::List(vec![
                    SettingValue::Text("offer-alpha".into()),
                    SettingValue::Text("offer-beta".into()),
                ]),
            )])),
        );

        let snap = h.host.as_ref().unwrap().gate().store_snapshot();
        for (_, row) in snap.scan(&pack_model_routing::kinds::OFFER, &[]) {
            if let Ok(o) = row.read_in_form::<OfferRow>() {
                if o.name == "offer-alpha" {
                    h.offer_rev = row.version();
                } else if o.name == "offer-beta" {
                    h.offer_beta_rev = row.version();
                }
            }
        }

        // Signed budget authority limit for linux-scope ComputeSeconds.
        let change = PolicyChange {
            source: "home-policy".into(),
            place,
            revision: 1,
            replaces: None,
            words: "Local scope ComputeSeconds authority".into(),
            spoken_at: Moment(h.machine.now()),
            limits: vec![PolicyLimit {
                scope: PolicyScope {
                    line: LineKey {
                        provider: "linux-scope".into(),
                        payer: owner.0,
                        class: PolicyClass::ComputeSeconds,
                        unit: Name::new("second"),
                    },
                    place,
                    account: None,
                    person: None,
                    tree: None,
                    project: None,
                    purpose: None,
                },
                aliases: vec![],
                owner: owner.0,
                kind: PolicyKind::Authority,
                from: Moment(0),
                until: Moment(u64::MAX / 4),
                zone: "UTC".into(),
                windows: vec![],
                cap: 200,
                max_price: None,
                slots: None,
                permission: tid("budget-perm"),
            }],
        };
        let ans = h.owner_call(pack_budget_presets::verbs::LIMITS_CHANGE, &change, place);
        h.confirm_if_held(ans, "budget.limits.change");

        // Grants: gpu pack, issuer machine, ordering lead (with line maximum), narrow carrier.
        h.give_grant(
            pack_holder(&pack_gpu_jobs::PACK),
            &[TASK_GET, TASK_BRIEF, powers::READ, model_verbs::OFFERS],
            Reach::At(place),
            BTreeMap::new(),
        );
        h.give_grant(
            Holder::machine(machine_id),
            &[gpu_verbs::RESULT_OBSERVE, gpu_verbs::RESULT_FINISH],
            Reach::At(place),
            BTreeMap::new(),
        );
        h.lead_grant = h.give_grant(
            Holder::person(h.lead.person),
            &[
                powers::READ,
                model_verbs::OFFERS,
                TASK_PUT,
                TASK_EDIT,
                TASK_GET,
                TASK_BRIEF,
                NOTE_PUT,
                NOTE_ARCHIVE,
                gpu_verbs::WORKLOAD_PIN,
                gpu_verbs::ORDER_AUTHORIZE,
                gpu_verbs::ORDER_PLACE,
                gpu_verbs::ORDER_READ,
                gpu_verbs::ORDER_BY_KEY,
                gpu_verbs::ORDER_BOUND,
                gpu_verbs::ORDER_FOR_TICKET,
                gpu_verbs::ORDER_CANCEL,
                gpu_verbs::OUTPUT_READ,
                gpu_verbs::RESULT_READ,
            ],
            Reach::At(place),
            BTreeMap::from([(line.0, 200)]),
        );
        h.give_grant(
            Holder::person(h.carrier.person),
            &[
                powers::READ,
                TASK_GET,
                TASK_BRIEF,
                gpu_verbs::ORDER_BY_KEY,
                gpu_verbs::ORDER_PLACE_BOUND,
                gpu_verbs::RESULT_DELIVERY,
                gpu_verbs::RESULT_RECONCILE,
            ],
            Reach::At(place),
            BTreeMap::new(),
        );
        h.give_grant(
            Holder::person(h.peer.person),
            &[powers::READ, gpu_verbs::ORDER_READ, gpu_verbs::RESULT_READ],
            Reach::At(place),
            BTreeMap::new(),
        );

        // Close and reopen Host with the real LocalScope adapter installed.
        h.scope = LocalScope {
            machine: machine_id,
            place,
            room,
            lead: h.lead.person.0,
            mirror,
            state,
            scratch,
            account: WORKER_ACCOUNT.into(),
            line: line.0,
            unit: Name::new("second"),
        };
        if let Some(old_host) = h.host.take() {
            old_host.close();
        }
        let mut reopen = h.machine.opening();
        reopen.compiled = compiled_packs();
        reopen.bodies = pack_bodies();
        local_scope::install(&mut reopen, h.scope.clone(), backend).expect("install LocalScope");
        let real_port = reopen
            .ports
            .outside
            .get(&Name::new("linux-scope.host"))
            .cloned()
            .expect("linux-scope.host outside port");
        let spy = SpyPort::new(real_port.clone());
        reopen
            .ports
            .outside
            .insert(Name::new("linux-scope.host"), spy.clone());
        h.port = real_port;
        h.spy = spy;
        h.host = Some(Host::open(reopen).expect("reopen with LocalScope"));
        let rev_slot: Arc<Mutex<Option<Id>>> = Arc::new(Mutex::new(None));
        let rev_out = rev_slot.clone();
        let lead_id = h.lead.person.0;
        h.spy.set_probe(Box::new(move |read: &ReadState| {
            let rev =
                core_gate::effective_setting_value(read, &model_keys::ROLES, place, Some(lead_id))
                    .and_then(|(_, r)| r)
                    .expect("effective model.roles revision");
            *rev_out.lock().unwrap_or_else(PoisonError::into_inner) = Some(rev);
        }));
        h.sync_port();
        h.rule_rev = rev_slot
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
            .expect("captured rule_rev");
        h
    }

    fn next_call(&self, label: &str) -> CallId {
        let n = self.seq.fetch_add(1, Ordering::Relaxed);
        CallId::of(&[label.as_bytes(), &n.to_le_bytes()])
    }

    fn owner_call<T: Serialize>(&mut self, verb: Name, args: &T, place: Place) -> CallAnswer {
        let call = self.next_call(verb.as_str());
        let input = ActInput {
            args: enc(args),
            ..ActInput::default()
        }
        .encode();
        self.host
            .as_mut()
            .unwrap()
            .call_with_this_machines_key(call, verb, input, place)
            .expect("owner key call")
    }

    fn owner_done_at<T: Serialize, O: DeserializeOwned>(
        &mut self,
        verb: Name,
        args: &T,
        place: Place,
    ) -> O {
        let call = self.next_call(verb.as_str());
        let input = ActInput {
            place: Some(place),
            args: enc(args),
            ..ActInput::default()
        }
        .encode();
        let ans = self
            .host
            .as_mut()
            .unwrap()
            .call_with_this_machines_key(call, verb.clone(), input, place)
            .expect("owner key call");
        match ans {
            CallAnswer::Done { output, .. } => decode(&output),
            other => panic!("owner call {verb} expected Done, got {other:?}"),
        }
    }

    fn owner_done<T: Serialize, O: DeserializeOwned>(
        &mut self,
        verb: Name,
        args: &T,
        place: Place,
    ) -> O {
        let ans = self.owner_call(verb.clone(), args, place);
        match ans {
            CallAnswer::Done { output, .. } => decode(&output),
            other => panic!("owner call {verb} expected Done, got {other:?}"),
        }
    }

    fn seat_call<T: Serialize>(
        &mut self,
        seat: Seat,
        verb: Name,
        args: &T,
        place: Place,
    ) -> CallAnswer {
        let call = self.next_call(verb.as_str());
        let challenge = self.host.as_mut().unwrap().challenge(call);
        let public = self.device.public(&seat.key).expect("seat public");
        let signature = self
            .device
            .sign(
                &seat.key,
                core_people::proof::PURPOSE_CALLER_PROOF,
                &challenge.message(),
            )
            .expect("sign challenge");
        let input = ActInput {
            args: enc(args),
            ..ActInput::default()
        }
        .encode();
        self.host.as_mut().unwrap().call(CallReq {
            call,
            verb,
            input,
            presented: Presented::Key {
                key: public,
                signature,
            },
            for_whom: None,
            place,
        })
    }

    fn seat_done<T: Serialize, O: DeserializeOwned>(
        &mut self,
        seat: Seat,
        verb: Name,
        args: &T,
        place: Place,
    ) -> O {
        let ans = self.seat_call(seat, verb.clone(), args, place);
        match ans {
            CallAnswer::Done { output, .. } => decode(&output),
            other => panic!("seat call {verb} expected Done, got {other:?}"),
        }
    }

    fn seat_refused<T: Serialize>(
        &mut self,
        seat: Seat,
        verb: Name,
        args: &T,
        place: Place,
    ) -> Name {
        let ans = self.seat_call(seat, verb.clone(), args, place);
        match ans {
            CallAnswer::Refused { refusal, .. } => refusal.word,
            other => panic!("seat call {verb} expected Refused, got {other:?}"),
        }
    }

    fn confirm_if_held(&mut self, ans: CallAnswer, label: &str) {
        match ans {
            CallAnswer::Done { .. } => {}
            CallAnswer::Held { .. } => {
                let asks: Vec<OpenAskSeen> =
                    self.owner_done(checkin_verbs::OPEN_ASKS, &(), core_vault::log::log_place());
                for ask in asks {
                    let reply = AnswerArgs {
                        ask: ask.ask,
                        reply: Reply::ApproveOnce,
                        proof: ProofKind::ConfirmByHand,
                        effect: ask.effect,
                    };
                    let r = self.owner_call(
                        checkin_verbs::ANSWER,
                        &reply,
                        core_vault::log::log_place(),
                    );
                    assert!(
                        matches!(r, CallAnswer::Done { .. }),
                        "{label} answer: {r:?}"
                    );
                }
                self.step_ticks(4, 100);
            }
            other => panic!("{label} unexpected: {other:?}"),
        }
    }

    fn never_ask_reversible(&mut self) {
        let (about, whom, author) = (
            Subject::Class(classes::REVERSIBLE_WORK),
            Whom::Everyone,
            Author::PolicyHolder(self.owner),
        );
        let row = ModeRow {
            id: mode_row_id(&about, &Reach::Vault, &whom, &author),
            about,
            at: Reach::Vault,
            whom,
            mode: Mode::NeverAsk,
            author,
        };
        let ans = self.owner_call(
            checkin_verbs::WRITE_MODE_ROW,
            &ModeChange::Put(row),
            core_vault::log::log_place(),
        );
        self.confirm_if_held(ans, "checkin.write_mode_row");
    }

    fn enrol_person(&mut self, label: &str) -> Seat {
        let vault_place = core_vault::log::log_place();
        let invited: Invited = self.owner_done(
            people_verbs::INVITE,
            &InviteArgs {
                kind: PersonKind::Human,
                label: label.into(),
                lasts: 86_400_000,
                by_link: false,
                asks_account: false,
            },
            vault_place,
        );
        let _: () = self.owner_done(
            people_verbs::ACCEPT,
            &InvitationArgs {
                invitation: invited.invitation,
            },
            vault_place,
        );
        let key = self.device.generate();
        let public = self.device.public(&key).expect("public");
        let possession = self
            .device
            .sign(
                &key,
                PURPOSE_KEY_POSSESSION,
                &possession_message(self.vault_id, invited.person, public, KeyClass::Device),
            )
            .expect("possession");
        let ans = self.owner_call(
            people_verbs::ENROL_KEY,
            &EnrolKeyArgs {
                person: invited.person,
                key: public,
                class: KeyClass::Device,
                possession: Some(possession),
            },
            vault_place,
        );
        self.confirm_if_held(ans, "people.enrol_key");
        Seat {
            person: invited.person,
            key,
        }
    }

    fn give_grant(
        &mut self,
        holder: Holder,
        grant_powers: &[Name],
        reach: Reach,
        line_maxima: BTreeMap<Id, u64>,
    ) -> Id {
        let give = Give::new(
            holder,
            None,
            grant_powers.iter().cloned().collect(),
            reach,
            GrantKind::Ordinary,
        )
        .with_line_maxima(line_maxima);
        let ans = self.owner_call(GIVE, &give, core_vault::log::log_place());
        self.confirm_if_held(ans, "grant.give");
        let shown: Shown = self.owner_done(SHOW, &(), core_vault::log::log_place());
        shown
            .grants
            .into_iter()
            .rev()
            .find(|(g, st)| g.holder == holder && *st == GrantState::Standing)
            .expect("standing grant")
            .0
            .id
            .0
    }

    fn set_setting(&mut self, key: Name, place: SettingPlace, value: SettingValue) {
        let slot = SlotValue { key, place, value };
        let ans = self.owner_call(setting_verbs::SET, &slot, core_vault::log::log_place());
        self.confirm_if_held(ans, "setting.set");
    }

    fn owner_wake_pause(&mut self, place: Place, state: &str) -> Id {
        self.machine.later(10);
        let n = self.seq.fetch_add(1, Ordering::Relaxed);
        self.owner_done(
            NOTE_PUT,
            &NotePutArgs {
                origin: format!("wake-pause-{state}-{n}"),
                title: state.into(),
                tags: vec!["wake-pause".into()],
                text: format!("wake control decision: {state}"),
                kind_field: Some("observation".into()),
            },
            place,
        )
    }

    fn step_ticks(&mut self, count: usize, step_ms: u64) {
        for _ in 0..count {
            self.machine.later(step_ms);
            let _ = self.host.as_mut().unwrap().tick(TickBudget::default());
        }
    }

    fn sync_port(&mut self) {
        let _ = self.host.as_mut().unwrap().tick(TickBudget {
            max_steps: 0,
            ..TickBudget::default()
        });
    }

    fn read_line(&mut self) -> LineSeen {
        self.owner_done(
            line_verbs::READ,
            &LineArgs { line: self.line },
            core_vault::log::log_place(),
        )
    }

    fn make_catalogue(&self) -> LiveCatalogue {
        let now = Moment(self.machine.now());
        LiveCatalogue {
            facts: LiveFacts {
                at: now,
                person: self.lead.person.0,
                roles: SettingValue::Map(BTreeMap::from([(
                    "build.hardest".into(),
                    SettingValue::List(vec![
                        SettingValue::Text("offer-alpha".into()),
                        SettingValue::Text("offer-beta".into()),
                    ]),
                )])),
                rule_revision: self.rule_rev,
                total_room: 16,
                reviewers: BTreeMap::new(),
                offers: BTreeMap::from([
                    (
                        "offer-alpha".into(),
                        OfferFacts {
                            account: self.acct_alpha.to_hex(),
                            revision: self.offer_rev,
                            gate_open: true,
                            allowed_needs: vec!["source".into()],
                            quota_left: 100,
                            model_room: 16,
                            family: "fam".into(),
                            reviewer: None,
                            subscription: Some(AccountTime {
                                seconds_left: 86_400,
                                in_use: 0,
                                concurrent_cap: 1,
                            }),
                            cost_micro_usd: 0,
                        },
                    ),
                    (
                        "offer-beta".into(),
                        OfferFacts {
                            account: self.acct_alpha.to_hex(),
                            revision: self.offer_beta_rev,
                            gate_open: true,
                            allowed_needs: vec!["source".into()],
                            quota_left: 100,
                            model_room: 16,
                            family: "fam".into(),
                            reviewer: None,
                            subscription: Some(AccountTime {
                                seconds_left: 86_400,
                                in_use: 0,
                                concurrent_cap: 1,
                            }),
                            cost_micro_usd: 0,
                        },
                    ),
                ]),
            },
            shown: OffersShownOnRoutes {
                offers: OffersShown {
                    role: "build.hardest".into(),
                    able: vec![
                        OfferAble {
                            offer: "offer-alpha".into(),
                            model: "fam/alpha-1".into(),
                            provider: "prov-alpha".into(),
                            locality: Locality::ThirdParty,
                            paid: PaidBy::Plan,
                        },
                        OfferAble {
                            offer: "offer-beta".into(),
                            model: "fam/beta-2".into(),
                            provider: "prov-alpha".into(),
                            locality: Locality::ThirdParty,
                            paid: PaidBy::Plan,
                        },
                    ],
                    unable: vec![],
                },
                routes: vec![
                    OfferRoute {
                        offer: "offer-alpha".into(),
                        route_name: route_name_of("offer-alpha"),
                        host: Some("alpha.invalid".into()),
                    },
                    OfferRoute {
                        offer: "offer-beta".into(),
                        route_name: route_name_of("offer-beta"),
                        host: Some("alpha.invalid".into()),
                    },
                ],
            },
        }
    }

    fn prepare_and_authorize(
        &mut self,
        tag: &str,
        entry_rel: &str,
        entry_hash: ContentHash,
        control_place: Option<Place>,
        stop_revisions: Vec<(Place, Id)>,
    ) -> PreparedNative {
        let given = tid(&format!("given-{tag}"));
        let task_id: Id = self.seat_done(
            self.lead,
            TASK_PUT,
            &TaskPutArgs {
                origin: format!("task-{tag}"),
                given,
                by: self.lead.person.0,
                to: self.resident.person.0,
                objective: format!("Build native task {tag}"),
            },
            self.place,
        );
        let get_raw: Vec<u8> = match self.seat_call(
            self.lead,
            TASK_GET,
            &DispatchQuery {
                task: task_id,
                dispatch_view: true,
            },
            self.place,
        ) {
            CallAnswer::Done { output, .. } => output,
            other => panic!("tasks.get failed: {other:?}"),
        };
        let (body, len_bytes) = get_raw.split_last_chunk::<4>().unwrap();
        let start = body.len() - u32::from_le_bytes(*len_bytes) as usize;
        let assignment: DispatchSeen = postcard::from_bytes::<Option<DispatchSeen>>(&body[start..])
            .unwrap()
            .expect("dispatch projection");

        let ticket_id = tid(&format!("ticket-{tag}"));
        let reference = format!("ticket:{}", ticket_id.to_hex());
        let request_note: Id = self.seat_done(
            self.lead,
            NOTE_PUT,
            &NotePutArgs {
                origin: format!("req-{tag}"),
                title: format!("request job: {reference}"),
                tags: vec!["request".into(), "request-job".into()],
                text: reference,
                kind_field: Some("observation".into()),
            },
            self.place,
        );

        let cutoff_ms = 30_000u64;
        let grace_ms = 2_000u64;
        let spec = UnitSpec {
            entry: entry_rel.to_string(),
            pin: entry_hash,
            inputs: vec![(self.input_rel.clone(), self.input_hash)],
            tasks: 16,
            grace_ms,
        };
        let workload_pin = WorkloadPin {
            scope_form: UNIT,
            spec: enc(&spec),
            args: vec![
                entry_rel.to_string(),
                self.input_rel.clone(),
                hex::encode(&self.input_file_hash),
            ],
            outputs: vec!["RESULT".into(), "VERDICT".into(), "COMPLETE".into()],
            network: NETWORK_NONE,
            require: vec![],
            request: Request {
                threads: 2,
                memory_mib: 64,
                disk_mib: 128,
                devices: vec![],
                tools: vec![],
                whole_machine: false,
            },
            retry_safe: false,
            resumable: false,
        };
        let workload: WorkloadRef = self.seat_done(
            self.lead,
            gpu_verbs::WORKLOAD_PIN,
            &workload_pin,
            self.place,
        );

        let now = self.machine.now();
        let place_args = PlaceArgs {
            workload: workload.workload,
            request: None,
            cutoff_ms: Some(cutoff_ms),
            limits: Limits {
                machines: vec![self.machine_id],
                ..Limits::default()
            },
            wishes: Wishes::default(),
            class: OrderClass::Normal,
            wait: Wait::Until(Moment(now.saturating_add(cutoff_ms).saturating_add(60_000))),
            retry_on: vec![],
            rent_from: None,
            after: None,
            output_to: Some(request_note),
        };
        let dispatch = Dispatch {
            ticket: ticket_id,
            target: ReturnPath {
                place: self.place,
                lead: self.lead.person.0,
                carrier: self.carrier.person.0,
                room: self.room,
                request: request_note,
                task: task_id,
                dispatch: given,
                attempt: None,
                grant: self.lead_grant,
            },
            assignment,
            role: "build".into(),
            need: "source".into(),
            prompt: format!("execute native order {tag}"),
            difficulty: Difficulty::Hardest,
            effort: Some("high".into()),
            offer: None,
            product: Product::Result,
            entry: entry_rel.to_string(),
            inputs: vec![(self.input_rel.clone(), self.input_file_hash)],
            order: place_args,
            deadline: Moment(now.saturating_add(cutoff_ms).saturating_add(120_000)),
            unit: "second".into(),
        };

        let cat = self.make_catalogue();
        let ticket = prepare(&dispatch, &cat).expect("detached::prepare");
        let selection = native_job::decode_selection(&ticket.rule).expect("decode_selection");
        let auth_ticket: Id =
            self.seat_done(self.lead, gpu_verbs::ORDER_AUTHORIZE, &ticket, self.place);
        assert_eq!(auth_ticket, ticket.ticket);

        let order = native_job::order_id_for_ticket(&ticket);
        let key = native_job::attempt_key_for(order, 1);
        let bind_req = BindRequest {
            dispatch: dispatch.clone(),
            selection,
            ticket: ticket.clone(),
            spec: spec.clone(),
            key,
            control_place,
            stop_revisions,
        };
        PreparedNative {
            ticket,
            workload_pin,
            order,
            key,
            bind_req,
            task_id,
            request_note,
        }
    }

    fn redeem(&mut self, prep: &PreparedNative) -> OrderOutcome {
        let redemption = Redemption {
            ticket: prep.ticket.ticket,
            request: prep.ticket.target.request,
            expected: Some(prep.ticket.clone()),
        };
        self.seat_done(
            self.carrier,
            gpu_verbs::ORDER_PLACE_BOUND,
            &redemption,
            self.place,
        )
    }

    fn launch_ask(&self, prep: &PreparedNative) -> ScopeLaunch {
        ScopeLaunch {
            key: prep.key,
            scope_form: prep.workload_pin.scope_form.clone(),
            spec: prep.workload_pin.spec.clone(),
            args: prep.workload_pin.args.clone(),
            request: prep.workload_pin.request.clone(),
            devices: vec![],
            cutoff_at: Some(Moment(self.machine.now() + 30_000)),
            require: vec![],
            network: NETWORK_NONE,
            outputs: prep.workload_pin.outputs.clone(),
        }
    }

    fn call_meter_quote(
        &mut self,
        person: Id,
        ask: &ScopeLaunch,
    ) -> Result<core_gate::meter::Quote, Refusal> {
        let frame_bytes = RequestFrame {
            host: LS_HOST.into(),
            method: "POST".into(),
            path: "/scope/launch".into(),
            body: enc(ask),
            ..RequestFrame::default()
        }
        .encode();
        let call_id = CallId::of(&[b"direct-quote", ask.key.as_bytes()]);
        let place = self.place;
        let now = Moment(self.machine.now());
        let port = self.port.clone();
        let slot: Arc<Mutex<Option<Result<core_gate::meter::Quote, Refusal>>>> =
            Arc::new(Mutex::new(None));
        let slot_out = slot.clone();
        self.spy.set_probe(Box::new(move |read: &ReadState| {
            let op = Name::new("linux-scope.host.launch");
            let res = port.meter_quote(read, call_id, person, place, Some(&op), &frame_bytes, now);
            *slot_out.lock().unwrap_or_else(PoisonError::into_inner) = Some(res);
        }));
        self.sync_port();
        slot.lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
            .expect("meter_quote probe ran")
    }

    fn send_direct_launch(&mut self, act_label: &str, ask: &ScopeLaunch) -> SendOutcome {
        self.sync_port();
        let act = tid(act_label);
        let wire = WireRequest {
            act,
            number: 1,
            destination: LS_HOST.into(),
            method: "POST".into(),
            path: "/scope/launch".into(),
            query: vec![],
            headers: vec![],
            header: None,
            payload: enc(ask),
            is_look_up: false,
            within_ms: None,
        };
        self.port.send(act, &enc(&wire))
    }

    fn write_completion_outputs(
        &self,
        key: Id,
        ticket_id: Id,
        result_text: &str,
        verdict: &str,
        reported_model: &str,
    ) {
        let dir = self.scope.scratch.join(key.to_hex());
        fs::create_dir_all(&dir).expect("scratch attempt dir");
        fs::write(dir.join("RESULT"), result_text.as_bytes()).expect("write RESULT");
        fs::write(dir.join("VERDICT"), format!("{verdict}\n")).expect("write VERDICT");
        let completion = Completion {
            ticket: ticket_id,
            product: Product::Result,
            digest: file_hash(result_text.as_bytes()),
            reported_model: reported_model.to_string(),
        };
        let json = serde_json::to_vec(&completion).expect("completion json");
        fs::write(dir.join("COMPLETE"), json).expect("write COMPLETE");
    }

    fn order_state(&self, order: Id) -> Option<OrderState> {
        self.host
            .as_ref()
            .unwrap()
            .gate()
            .store_snapshot()
            .get(&gpu_part(gpu_kinds::ORDER_STATE, order, &[]))
            .and_then(|r| r.read_in_form::<OrderStateRow>().ok())
            .map(|r| r.state)
    }

    fn attempt_rows(&self, order: Id) -> Vec<AttemptRow> {
        let prefix = order.to_stored();
        self.host
            .as_ref()
            .unwrap()
            .gate()
            .store_snapshot()
            .scan(&gpu_kinds::ATTEMPT, &prefix)
            .into_iter()
            .filter_map(|(_, r)| r.read_in_form::<AttemptRow>().ok())
            .collect()
    }

    fn cost_rows(&self, order: Id) -> Vec<Cost> {
        let prefix = order.to_stored();
        self.host
            .as_ref()
            .unwrap()
            .gate()
            .store_snapshot()
            .scan(&gpu_kinds::COST, &prefix)
            .into_iter()
            .filter_map(|(_, r)| r.read_in_form::<Cost>().ok())
            .collect()
    }

    fn result_row(&self, order: Id) -> Option<ResultRecord> {
        self.host
            .as_ref()
            .unwrap()
            .gate()
            .store_snapshot()
            .get(&gpu_part(gpu_kinds::RESULT, order, &[]))
            .and_then(|r| r.read_in_form::<ResultRecord>().ok())
    }

    fn report_rows(&self, order: Id) -> Vec<Report> {
        let prefix = order.to_stored();
        self.host
            .as_ref()
            .unwrap()
            .gate()
            .store_snapshot()
            .scan(&gpu_kinds::REPORT, &prefix)
            .into_iter()
            .filter_map(|(_, r)| r.read_in_form::<Report>().ok())
            .collect()
    }

    fn accepted_output_names(&self, order: Id) -> Vec<String> {
        let mut prefix = gpu_part(gpu_kinds::OUTPUT, order, &1u16.to_be_bytes()).key;
        prefix.push(b'/');
        self.host
            .as_ref()
            .unwrap()
            .gate()
            .store_snapshot()
            .scan(&gpu_kinds::OUTPUT, &prefix)
            .into_iter()
            .filter_map(|(raw_k, row)| {
                let stored = row.read_in_form::<OutputStored>().ok()?;
                if stored.refused.is_some() {
                    return None;
                }
                String::from_utf8(raw_k.strip_prefix(prefix.as_slice())?.to_vec()).ok()
            })
            .collect()
    }

    fn win_for(
        &self,
        tag: &str,
        prep: &PreparedNative,
        stop_revisions: Vec<(Place, Id)>,
    ) -> WinAuthority {
        WinAuthority {
            win_id: tid(&format!("win-{tag}")),
            place: self.place,
            control_place: prep.bind_req.control_place,
            ordering_person: self.lead.person.0,
            carrier: self.carrier.person.0,
            stop_revisions,
            active: true,
        }
    }
}

type ReadProbe = Box<dyn FnOnce(&ReadState) + Send>;

struct SpyPort {
    inner: Arc<dyn OutsidePort + Send + Sync>,
    probe: Mutex<Option<ReadProbe>>,
}

impl SpyPort {
    fn new(inner: Arc<dyn OutsidePort + Send + Sync>) -> Arc<Self> {
        Arc::new(Self {
            inner,
            probe: Mutex::new(None),
        })
    }

    fn set_probe(&self, f: ReadProbe) {
        *self.probe.lock().unwrap_or_else(PoisonError::into_inner) = Some(f);
    }
}

impl OutsidePort for SpyPort {
    fn send(&self, act: Id, request: &[u8]) -> SendOutcome {
        self.inner.send(act, request)
    }

    fn look_up(&self, act: Id, request: &[u8]) -> LookUp {
        self.inner.look_up(act, request)
    }

    fn on_open(&self, read: &ReadState) -> Result<(), Refusal> {
        self.inner.on_open(read)
    }

    fn observes_vault(&self) -> bool {
        self.inner.observes_vault()
    }

    fn observe_vault(&self, read: &ReadState) {
        self.inner.observe_vault(read);
    }

    fn on_tick(&self, read: &ReadState) {
        self.inner.on_tick(read);
        let probe = self
            .probe
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(f) = probe {
            f(read);
        }
    }

    fn reconcile_tick(&self, gate: &mut core_gate::Gate) {
        self.inner.reconcile_tick(gate);
    }

    fn has_live_work(&self) -> bool {
        self.inner.has_live_work()
    }

    fn meters_operation(&self, operation: Option<&Name>) -> bool {
        self.inner.meters_operation(operation)
    }

    fn meter_quote(
        &self,
        read: &ReadState,
        call: CallId,
        person: Id,
        place: Place,
        operation: Option<&Name>,
        request: &[u8],
        now: Moment,
    ) -> Result<core_gate::meter::Quote, Refusal> {
        self.inner
            .meter_quote(read, call, person, place, operation, request, now)
    }
}

struct DummyPort;
impl OutsidePort for DummyPort {
    fn send(&self, _: Id, _: &[u8]) -> SendOutcome {
        SendOutcome::Failed {
            why: "dummy".into(),
        }
    }
    fn look_up(&self, _: Id, _: &[u8]) -> LookUp {
        LookUp::CannotTell
    }
}

// =================================================================================================
// Proof 1: Keyed CPU placement waiting for permit; race duplicate redemption & two launch
// contestants -> at most one local box, no attached worker launch or time debit.
// =================================================================================================

fn prove_placement_wait_duplicate_redemption_and_contestants() {
    let mut h = TestHarness::new("suite1", true);
    let stop_revs = vec![(h.place, h.rev_place), (h.control_place, h.rev_ctrl)];
    let prep = h.prepare_and_authorize(
        "s1",
        &h.native_entry_rel.clone(),
        h.native_entry_hash,
        Some(h.control_place),
        stop_revs.clone(),
    );

    // Reserve distinct immutable native pin BEFORE redemption, initially unarmed.
    assert!(!native_job::is_native_pin(&h.scope, &h.native_entry_rel).unwrap());
    let bound: BoundJob = native_job::bind(&h.scope, &prep.bind_req).expect("bind before redeem");
    assert!(bound.armed.is_none());
    assert_eq!(bound.order, prep.order);
    assert_eq!(bound.key, prep.key);
    assert_eq!(bound.attempt, 1);
    assert_eq!(bound.ordering_person, h.lead.person.0);
    assert_eq!(bound.carrier, h.carrier.person.0);
    assert_eq!(bound.builder, h.resident.person.0);
    assert!(native_job::is_native_pin(&h.scope, &h.native_entry_rel).unwrap());
    assert!(!native_job::is_native_pin(&h.scope, &h.attached_entry_rel).unwrap());

    // Carrier redeems; racing duplicate redemption returns the exact same order idempotently.
    let first = h.redeem(&prep);
    assert_eq!(first.order, prep.order);
    let duplicate = h.redeem(&prep);
    assert_eq!(duplicate.order, prep.order);

    // Conflicting expected ticket on duplicate redemption is refused with conflict.
    let mut forged_expected = prep.ticket.clone();
    forged_expected.prompt = "altered prompt".into();
    let conflict_word = h.seat_refused(
        h.carrier,
        gpu_verbs::ORDER_PLACE_BOUND,
        &Redemption {
            ticket: prep.ticket.ticket,
            request: prep.ticket.target.request,
            expected: Some(forged_expected),
        },
        h.place,
    );
    assert_eq!(conflict_word, gpu_words::KEY_OF_ANOTHER_ORDER);

    // Step loops while unarmed: placement is created and HELD via gate.meter_unavailable without
    // recording a failed attempt, releasing a unit, or debiting ComputeSeconds.
    h.step_ticks(6, 100);
    assert!(matches!(
        h.order_state(prep.order),
        Some(OrderState::Placed { .. })
    ));
    let ask = h.launch_ask(&prep);
    let quote_err = h
        .call_meter_quote(h.lead.person.0, &ask)
        .expect_err("unarmed native job must defer");
    assert_eq!(quote_err.word, Name::new("gate.meter_unavailable"));
    assert!(matches!(
        h.send_direct_launch("unarmed-direct", &ask),
        SendOutcome::Failed { .. }
    ));
    assert_eq!(h.backend.total_execs(), 0);
    assert!(h.attempt_rows(prep.order).is_empty());
    assert_eq!(h.read_line().spent, 0);
    assert_eq!(h.read_line().held, 0);

    // Arm with current WinAuthority, then race TWO concurrent launch contestants for the same key.
    let win = h.win_for("s1", &prep, stop_revs);
    let armed = native_job::arm(&h.scope, prep.key, win.clone()).expect("arm native job");
    assert_eq!(armed.armed, Some(win));
    assert!(h.call_meter_quote(h.lead.person.0, &ask).is_ok());

    h.sync_port();
    let wire_a = enc(&WireRequest {
        act: tid("contestant-a"),
        number: 1,
        destination: LS_HOST.into(),
        method: "POST".into(),
        path: "/scope/launch".into(),
        query: vec![],
        headers: vec![],
        header: None,
        payload: enc(&ask),
        is_look_up: false,
        within_ms: None,
    });
    let wire_b = enc(&WireRequest {
        act: tid("contestant-b"),
        number: 1,
        destination: LS_HOST.into(),
        method: "POST".into(),
        path: "/scope/launch".into(),
        query: vec![],
        headers: vec![],
        header: None,
        payload: enc(&ask),
        is_look_up: false,
        within_ms: None,
    });
    let port_a = h.port.clone();
    let port_b = h.port.clone();
    let (out_a, out_b) = std::thread::scope(|s| {
        let ta = s.spawn(move || port_a.send(tid("contestant-a"), &wire_a));
        let tb = s.spawn(move || port_b.send(tid("contestant-b"), &wire_b));
        (ta.join().unwrap(), tb.join().unwrap())
    });
    assert!(matches!(out_a, SendOutcome::Sent { .. }));
    assert!(matches!(out_b, SendOutcome::Sent { .. }));
    assert_eq!(
        h.backend.exec_count(prep.key),
        1,
        "at most one local box released across concurrent contestants"
    );
    assert_eq!(h.backend.total_execs(), 1);

    // Host-owned bounded exchange records by attempt and monotonic ordinal.
    let ex0 = native_job::record_exchange(&h.scope, prep.key, 0, b"step-req-0", b"step-res-0")
        .expect("record ordinal 0");
    assert_eq!(ex0.ordinal, 0);
    assert_eq!(
        native_job::record_exchange(&h.scope, prep.key, 0, b"step-req-0", b"step-res-0"),
        Ok(ex0.clone())
    );
    assert_eq!(
        native_job::record_exchange(&h.scope, prep.key, 0, b"tampered", b"step-res-0"),
        Err(NativeError::Conflict)
    );
    assert_eq!(
        native_job::record_exchange(&h.scope, prep.key, 2, b"skip", b"skip"),
        Err(NativeError::Invalid)
    );
    assert_eq!(
        native_job::record_exchange(&h.scope, prep.key, MAX_EXCHANGE_ORDINALS, b"a", b"b"),
        Err(NativeError::Invalid)
    );
    assert_eq!(
        native_job::record_exchange(
            &h.scope,
            prep.key,
            1,
            &vec![b'z'; MAX_EXCHANGE_BYTES + 1],
            b"ok"
        ),
        Err(NativeError::Invalid)
    );
    assert_eq!(
        native_job::read_exchanges(&h.scope, h.lead.person.0, prep.key),
        Ok(vec![ex0])
    );
    assert_eq!(
        native_job::read_exchanges(&h.scope, h.carrier.person.0, prep.key),
        Err(NativeError::Denied)
    );
    assert_eq!(
        native_job::read_exchanges(&h.scope, h.peer.person.0, prep.key),
        Err(NativeError::Denied)
    );
}

// =================================================================================================
// Proof 2: Identity & pause isolation: request under carrier, recover under ordering lead;
// forged target/brief/key never releases; pausing either place blocks (and stops live units);
// changed manifest, brief revision, or return path refused.
// =================================================================================================

fn prove_identity_pause_and_tamper_isolation() {
    let mut h = TestHarness::new("suite2-main", true);
    let stop_revs = vec![(h.place, h.rev_place), (h.control_place, h.rev_ctrl)];
    let prep = h.prepare_and_authorize(
        "s2",
        &h.native_entry_rel.clone(),
        h.native_entry_hash,
        Some(h.control_place),
        stop_revs.clone(),
    );

    // Order id never derives from carrier; forged key / conflated persona rejected before bind.
    let mut diff_carrier_ticket = prep.ticket.clone();
    diff_carrier_ticket.target.carrier = h.peer.person.0;
    assert_eq!(
        native_job::order_id_for_ticket(&prep.ticket),
        native_job::order_id_for_ticket(&diff_carrier_ticket)
    );

    let mut wrong_key_req = prep.bind_req.clone();
    wrong_key_req.key = native_job::attempt_key_for(prep.order, 2);
    assert_eq!(
        native_job::bind(&h.scope, &wrong_key_req),
        Err(NativeError::KeyMismatch)
    );

    let mut conflated_req = prep.bind_req.clone();
    conflated_req.dispatch.target.carrier = conflated_req.dispatch.target.lead;
    conflated_req.ticket.target.carrier = conflated_req.ticket.target.lead;
    assert_eq!(
        native_job::bind(&h.scope, &conflated_req),
        Err(NativeError::Invalid)
    );

    let bound = native_job::bind(&h.scope, &prep.bind_req).expect("bind s2");

    // Non-carrier cannot redeem; carrier redeems; only ordering lead recovers.
    let bad_redeem = h.seat_refused(
        h.peer,
        gpu_verbs::ORDER_PLACE_BOUND,
        &Redemption {
            ticket: prep.ticket.ticket,
            request: prep.ticket.target.request,
            expected: Some(prep.ticket.clone()),
        },
        h.place,
    );
    assert!(!bad_redeem.as_str().is_empty());
    let _ = h.redeem(&prep);
    h.step_ticks(4, 100);

    assert_eq!(
        native_job::recover_for_lead(&h.scope, h.lead.person.0, prep.key),
        Ok(bound.clone())
    );
    assert_eq!(
        native_job::recover_for_lead(&h.scope, h.carrier.person.0, prep.key),
        Err(NativeError::Denied)
    );
    assert_eq!(
        native_job::recover_for_lead(&h.scope, h.resident.person.0, prep.key),
        Err(NativeError::Denied)
    );
    assert_eq!(
        native_job::recover_for_lead(&h.scope, h.peer.person.0, prep.key),
        Err(NativeError::Denied)
    );

    // Invalid WinAuthority (zero id, inactive, wrong person) rejected.
    let mut bad_win = h.win_for("s2-bad", &prep, stop_revs.clone());
    bad_win.win_id = zero_id();
    assert_eq!(
        native_job::arm(&h.scope, prep.key, bad_win),
        Err(NativeError::Invalid)
    );

    // Forged launch spec/args/beneficiary refused with gpu.invalid_binding & SendOutcome::Failed.
    let win1 = h.win_for("s2-w1", &prep, stop_revs.clone());
    let _ = native_job::arm(&h.scope, prep.key, win1).expect("arm w1");

    let mut forged_ask = h.launch_ask(&prep);
    forged_ask.args.push("--extra-command".into());
    assert_eq!(
        h.call_meter_quote(h.lead.person.0, &forged_ask)
            .expect_err("forged args refused")
            .word,
        gpu_words::INVALID_BINDING
    );
    assert!(matches!(
        h.send_direct_launch("forged-args", &forged_ask),
        SendOutcome::Failed { .. }
    ));

    let ask = h.launch_ask(&prep);
    assert_eq!(
        h.call_meter_quote(h.carrier.person.0, &ask)
            .expect_err("carrier as beneficiary refused")
            .word,
        gpu_words::INVALID_BINDING
    );

    // Pausing control_place blocks even while place is resumed.
    let _ = h.owner_wake_pause(h.control_place, "paused");
    assert_eq!(
        h.call_meter_quote(h.lead.person.0, &ask)
            .expect_err("paused control_place holds")
            .word,
        Name::new("gate.meter_unavailable")
    );
    assert!(matches!(
        h.send_direct_launch("ctrl-paused", &ask),
        SendOutcome::Failed { .. }
    ));
    assert_eq!(h.backend.exec_count(prep.key), 0);

    // Resuming control_place produces a NEW stop revision; stale WinAuthority STILL blocked!
    let rev_ctrl_2 = h.owner_wake_pause(h.control_place, "resumed");
    assert_ne!(rev_ctrl_2, h.rev_ctrl);
    assert_eq!(
        h.call_meter_quote(h.lead.person.0, &ask)
            .expect_err("stale stop revision after resume must still hold")
            .word,
        Name::new("gate.meter_unavailable")
    );
    assert!(matches!(
        h.send_direct_launch("ctrl-stale-rev", &ask),
        SendOutcome::Failed { .. }
    ));
    assert_eq!(h.backend.exec_count(prep.key), 0);

    // Renew WinAuthority to rev_ctrl_2, then pause `place` -> blocked.
    let win2 = h.win_for(
        "s2-w2",
        &prep,
        vec![(h.place, h.rev_place), (h.control_place, rev_ctrl_2)],
    );
    let _ = native_job::arm(&h.scope, prep.key, win2).expect("renew w2");
    let _ = h.owner_wake_pause(h.place, "paused");
    assert_eq!(
        h.call_meter_quote(h.lead.person.0, &ask)
            .expect_err("paused place holds")
            .word,
        Name::new("gate.meter_unavailable")
    );
    assert!(matches!(
        h.send_direct_launch("place-paused", &ask),
        SendOutcome::Failed { .. }
    ));
    assert_eq!(h.backend.exec_count(prep.key), 0);

    // Resume `place` with rev_place_2, renew WinAuthority -> launches, then live pause on
    // control_place causes Host::tick (`run_on_tick`) to stop the running unit!
    let rev_place_2 = h.owner_wake_pause(h.place, "resumed");
    let win3 = h.win_for(
        "s2-w3",
        &prep,
        vec![(h.place, rev_place_2), (h.control_place, rev_ctrl_2)],
    );
    let _ = native_job::arm(&h.scope, prep.key, win3).expect("renew w3");
    h.step_ticks(4, 100);
    assert_eq!(h.backend.exec_count(prep.key), 1);
    assert_eq!(h.backend.stop_count(prep.key), 0);

    let _ = h.owner_wake_pause(h.control_place, "paused");
    h.step_ticks(2, 100);
    assert!(
        h.backend.stop_count(prep.key) >= 1,
        "pausing control_place while live must stop the running native unit"
    );

    // Changed manifest (mirror file tampered), changed brief revision, archived request note,
    // and removed room lead are each refused with gpu.invalid_binding / SendOutcome::Failed.
    {
        let mut h_man = TestHarness::new("suite2-manifest", true);
        let revs = vec![(h_man.place, h_man.rev_place)];
        let p = h_man.prepare_and_authorize(
            "man",
            &h_man.native_entry_rel.clone(),
            h_man.native_entry_hash,
            None,
            revs.clone(),
        );
        let _ = native_job::bind(&h_man.scope, &p.bind_req).unwrap();
        let _ = h_man.redeem(&p);
        h_man.step_ticks(4, 100);
        let _ = native_job::arm(&h_man.scope, p.key, h_man.win_for("man", &p, revs)).unwrap();
        fs::write(h_man.scope.mirror.join(&h_man.input_rel), b"tampered-input").unwrap();
        let ask = h_man.launch_ask(&p);
        assert_eq!(
            h_man
                .call_meter_quote(h_man.lead.person.0, &ask)
                .unwrap_err()
                .word,
            gpu_words::INVALID_BINDING
        );
        assert!(matches!(
            h_man.send_direct_launch("man-tamper", &ask),
            SendOutcome::Failed { .. }
        ));
        assert_eq!(h_man.backend.total_execs(), 0);
    }

    {
        let mut h_brief = TestHarness::new("suite2-brief", true);
        let revs = vec![(h_brief.place, h_brief.rev_place)];
        let p = h_brief.prepare_and_authorize(
            "brief",
            &h_brief.native_entry_rel.clone(),
            h_brief.native_entry_hash,
            None,
            revs.clone(),
        );
        let _ = native_job::bind(&h_brief.scope, &p.bind_req).unwrap();
        let _ = h_brief.redeem(&p);
        h_brief.step_ticks(4, 100);
        let _ = native_job::arm(&h_brief.scope, p.key, h_brief.win_for("br", &p, revs)).unwrap();
        let new_rev: u32 = h_brief.seat_done(
            h_brief.lead,
            TASK_EDIT,
            &TaskEditArgs {
                task: p.task_id,
                objective: "mutated brief objective".into(),
            },
            h_brief.place,
        );
        assert_eq!(new_rev, 2);
        let ask = h_brief.launch_ask(&p);
        assert_eq!(
            h_brief
                .call_meter_quote(h_brief.lead.person.0, &ask)
                .unwrap_err()
                .word,
            gpu_words::INVALID_BINDING
        );
        assert!(matches!(
            h_brief.send_direct_launch("brief-tamper", &ask),
            SendOutcome::Failed { .. }
        ));
        assert_eq!(h_brief.backend.total_execs(), 0);
    }

    {
        let mut h_note = TestHarness::new("suite2-retpath", true);
        let revs = vec![(h_note.place, h_note.rev_place)];
        let p = h_note.prepare_and_authorize(
            "retpath",
            &h_note.native_entry_rel.clone(),
            h_note.native_entry_hash,
            None,
            revs.clone(),
        );
        let _ = native_job::bind(&h_note.scope, &p.bind_req).unwrap();
        let _ = h_note.redeem(&p);
        h_note.step_ticks(4, 100);
        let _ = native_job::arm(&h_note.scope, p.key, h_note.win_for("rp", &p, revs)).unwrap();
        let _: Id = h_note.seat_done(h_note.lead, NOTE_ARCHIVE, &p.request_note, h_note.place);
        let ask = h_note.launch_ask(&p);
        assert_eq!(
            h_note
                .call_meter_quote(h_note.lead.person.0, &ask)
                .unwrap_err()
                .word,
            gpu_words::INVALID_BINDING
        );
        assert!(matches!(
            h_note.send_direct_launch("retpath-archived", &ask),
            SendOutcome::Failed { .. }
        ));
        assert_eq!(h_note.backend.total_execs(), 0);
    }

    {
        let mut h_room = TestHarness::new("suite2-room", true);
        let revs = vec![(h_room.place, h_room.rev_place)];
        let p = h_room.prepare_and_authorize(
            "room",
            &h_room.native_entry_rel.clone(),
            h_room.native_entry_hash,
            None,
            revs.clone(),
        );
        let _ = native_job::bind(&h_room.scope, &p.bind_req).unwrap();
        let _ = h_room.redeem(&p);
        h_room.step_ticks(4, 100);
        let _ = native_job::arm(&h_room.scope, p.key, h_room.win_for("rm", &p, revs)).unwrap();
        let _: () = h_room.owner_done_at(
            Name::new("scope.remove_from_room"),
            &core_scope::RoomMember {
                room: h_room.room,
                who: h_room.lead.person.0,
            },
            h_room.place,
        );
        let ask = h_room.launch_ask(&p);
        assert_eq!(
            h_room
                .call_meter_quote(h_room.lead.person.0, &ask)
                .unwrap_err()
                .word,
            gpu_words::INVALID_BINDING
        );
        assert!(matches!(
            h_room.send_direct_launch("room-removed", &ask),
            SendOutcome::Failed { .. }
        ));
        assert_eq!(h_room.backend.total_execs(), 0);
    }
}

// =================================================================================================
// Proof 3: Outcome & exact model match: verified scanned product & empty scope yield one cost and
// one owed bound report; held yields none; lost acknowledgement / unknown launch cannot retry on
// negative lookup; swapping reported_model to a different nonempty string fails against the
// frozen selected model.
// =================================================================================================

fn prove_outcome_exact_model_and_unknown_launch() {
    // 3a & 3b: Held yields none; armed + exact reported_model yields 1 cost and 1 owed bound report.
    {
        let mut h = TestHarness::new("suite3-ok", true);
        let revs = vec![(h.place, h.rev_place)];
        let prep = h.prepare_and_authorize(
            "s3-ok",
            &h.native_entry_rel.clone(),
            h.native_entry_hash,
            None,
            revs.clone(),
        );
        let bound = native_job::bind(&h.scope, &prep.bind_req).expect("bind s3-ok");
        let _ = h.redeem(&prep);

        // Held while unarmed -> 0 execs, 0 cost, 0 result, 0 report, 0 debit.
        h.step_ticks(5, 100);
        assert_eq!(h.backend.total_execs(), 0);
        assert!(h.cost_rows(prep.order).is_empty());
        assert!(h.result_row(prep.order).is_none());
        assert!(h.report_rows(prep.order).is_empty());
        assert_eq!(h.read_line().spent, 0);

        // Arm -> launches once through real serving pass -> write verified outputs with exact model.
        let _ = native_job::arm(&h.scope, prep.key, h.win_for("s3-ok", &prep, revs)).unwrap();
        h.step_ticks(4, 100);
        assert_eq!(h.backend.exec_count(prep.key), 1);

        h.write_completion_outputs(
            prep.key,
            prep.ticket.ticket,
            "verified native product\n",
            "passed",
            &bound.selected_model,
        );
        let _ = h.backend.finish_exited(prep.key, 0, 5_000);
        h.machine.later(5_100);
        h.step_ticks(8, 200);

        assert_eq!(h.order_state(prep.order), Some(OrderState::Done));
        let outputs = h.accepted_output_names(prep.order);
        assert_eq!(outputs.len(), 3);
        assert!(outputs.contains(&"RESULT".to_string()));
        assert!(outputs.contains(&"VERDICT".to_string()));
        assert!(outputs.contains(&"COMPLETE".to_string()));

        let costs = h.cost_rows(prep.order);
        assert_eq!(costs.len(), 1, "exactly one cost row");
        assert_eq!(
            costs[0].observed.worker_model.as_deref(),
            Some(bound.selected_model.as_str())
        );
        let result = h.result_row(prep.order).expect("one terminal ResultRecord");
        assert_eq!(result.state, OrderState::Done);
        assert_eq!(result.verdict, "passed");
        let reports = h.report_rows(prep.order);
        assert_eq!(reports.len(), 1, "exactly one owed bound report");
        assert_eq!(reports[0].order, prep.order);
        assert_eq!(h.read_line().spent, 5, "one ComputeSeconds charge settled");
        assert_eq!(h.read_line().held, 0);
    }

    // 3c: Swapping reported_model to a different nonempty string fails with OUTPUT_MISMATCH
    // and zero accepted outputs.
    {
        let mut h = TestHarness::new("suite3-wrong-model", true);
        let revs = vec![(h.place, h.rev_place)];
        let prep = h.prepare_and_authorize(
            "s3-badmodel",
            &h.native_entry_rel.clone(),
            h.native_entry_hash,
            None,
            revs.clone(),
        );
        let bound = native_job::bind(&h.scope, &prep.bind_req).expect("bind s3-badmodel");
        assert_eq!(bound.selected_model, "fam/alpha-1");
        let _ = h.redeem(&prep);
        let _ = native_job::arm(&h.scope, prep.key, h.win_for("s3-bm", &prep, revs)).unwrap();
        h.step_ticks(4, 100);
        assert_eq!(h.backend.exec_count(prep.key), 1);

        h.write_completion_outputs(
            prep.key,
            prep.ticket.ticket,
            "product from wrong model\n",
            "passed",
            "fam/beta-2",
        );
        let _ = h.backend.finish_exited(prep.key, 0, 3_000);
        h.machine.later(3_100);
        h.step_ticks(8, 200);

        assert_eq!(
            h.order_state(prep.order),
            Some(OrderState::GivenUp {
                why: gpu_words::OUTPUT_MISMATCH
            }),
            "swapped nonempty reported_model must fail against frozen selected_model"
        );
        assert!(
            h.accepted_output_names(prep.order).is_empty(),
            "zero accepted outputs on model mismatch"
        );
    }

    // 3d: Lost acknowledgement / unknown launch cannot retry on negative lookup.
    {
        let mut h = TestHarness::new("suite3-lost-ack", true);
        let revs = vec![(h.place, h.rev_place)];
        let prep = h.prepare_and_authorize(
            "s3-lost",
            &h.native_entry_rel.clone(),
            h.native_entry_hash,
            None,
            revs.clone(),
        );
        let _ = native_job::bind(&h.scope, &prep.bind_req).expect("bind s3-lost");
        let _ = h.redeem(&prep);
        let _ = native_job::arm(&h.scope, prep.key, h.win_for("s3-lost", &prep, revs)).unwrap();
        h.backend.inject_lost_ack_and_negative_lookup(prep.key);

        h.step_ticks(6, 500);
        h.machine.later(15_000);
        h.step_ticks(6, 500);

        assert_eq!(
            h.backend.exec_count(prep.key),
            1,
            "lost ack + negative lookup must never retry launch"
        );
        let attempts = h.attempt_rows(prep.order);
        assert_eq!(attempts.len(), 1);
        assert!(matches!(
            attempts[0].phase,
            AttemptPhase::Asked | AttemptPhase::Unconfirmed
        ));
        assert!(h.result_row(prep.order).is_none());
        assert!(h.report_rows(prep.order).is_empty());
    }
}

// =================================================================================================
// Proof 4: Pin isolation: pre-authorized native pin with clock omitted cannot be launched by the
// ordinary dispatcher, while unchanged attached pins still run normally.
// =================================================================================================

fn prove_pin_isolation_and_attached_unaffected() {
    // 4a: Vault with `talk.wake.clock` omitted cannot launch a pre-authorized native pin.
    {
        let mut h = TestHarness::new("suite4-no-clock", false);
        let revs = vec![(h.place, h.rev_place)];
        let prep = h.prepare_and_authorize(
            "s4-noclock",
            &h.native_entry_rel.clone(),
            h.native_entry_hash,
            None,
            revs.clone(),
        );
        let _ = native_job::bind(&h.scope, &prep.bind_req).expect("bind s4-noclock");
        let _ = native_job::arm(&h.scope, prep.key, h.win_for("s4-nc", &prep, revs)).unwrap();
        let _ = h.redeem(&prep);
        h.step_ticks(6, 100);
        assert_eq!(h.backend.total_execs(), 0);
        assert!(h.attempt_rows(prep.order).is_empty());
        assert_eq!(
            h.call_meter_quote(h.lead.person.0, &h.launch_ask(&prep))
                .unwrap_err()
                .word,
            Name::new("gate.meter_unavailable")
        );
    }

    // 4b: Vault with clock configured for ordinary dispatcher:
    //   (i)  pre-authorized native pin with clock win omitted (`armed: None`) is held (never launched),
    //   (ii) another ordinary/non-native order attempting to execute the reserved native pin is
    //        refused (`gpu.invalid_binding` / `SendOutcome::Failed`),
    //   (iii) an unchanged attached pin runs normally on the ordinary dispatcher and completes.
    {
        let mut h = TestHarness::new("suite4-isolation", true);
        let revs = vec![(h.place, h.rev_place)];

        // (i) Reserve native pin via bind (unarmed: clock win omitted), redeem & place.
        let native_prep = h.prepare_and_authorize(
            "s4-native",
            &h.native_entry_rel.clone(),
            h.native_entry_hash,
            None,
            revs.clone(),
        );
        let _ = native_job::bind(&h.scope, &native_prep.bind_req).expect("bind native pin");
        assert!(native_job::is_native_pin(&h.scope, &h.native_entry_rel).unwrap());
        let _ = h.redeem(&native_prep);

        // (ii) Ordinary (non-native-bound) order trying to execute the reserved native pin.
        let hijack_prep = h.prepare_and_authorize(
            "s4-hijack",
            &h.native_entry_rel.clone(),
            h.native_entry_hash,
            None,
            revs.clone(),
        );
        let _ = h.redeem(&hijack_prep);

        // (iii) Unchanged attached pin on a separate non-native entry.
        let attached_prep = h.prepare_and_authorize(
            "s4-attached",
            &h.attached_entry_rel.clone(),
            h.attached_entry_hash,
            None,
            revs,
        );
        assert!(!native_job::is_native_pin(&h.scope, &h.attached_entry_rel).unwrap());
        let _ = h.redeem(&attached_prep);

        // Step ordinary dispatcher ticks.
        h.step_ticks(6, 100);

        // Native pin (unarmed) held: 0 execs, 0 attempts.
        assert_eq!(h.backend.exec_count(native_prep.key), 0);
        assert!(h.attempt_rows(native_prep.order).is_empty());
        assert_eq!(
            h.call_meter_quote(h.lead.person.0, &h.launch_ask(&native_prep))
                .unwrap_err()
                .word,
            Name::new("gate.meter_unavailable")
        );

        // Non-native order targeting reserved native pin refused: 0 execs, invalid_binding.
        assert_eq!(h.backend.exec_count(hijack_prep.key), 0);
        assert_eq!(
            h.call_meter_quote(h.lead.person.0, &h.launch_ask(&hijack_prep))
                .unwrap_err()
                .word,
            gpu_words::INVALID_BINDING
        );
        assert!(matches!(
            h.send_direct_launch("hijack-direct", &h.launch_ask(&hijack_prep)),
            SendOutcome::Failed { .. }
        ));
        assert_eq!(
            h.order_state(hijack_prep.order),
            Some(OrderState::GivenUp {
                why: gpu_words::INVALID_BINDING
            })
        );

        // Unchanged attached pin ran normally!
        assert_eq!(h.backend.exec_count(attached_prep.key), 1);
        h.write_completion_outputs(
            attached_prep.key,
            attached_prep.ticket.ticket,
            "attached output\n",
            "passed",
            "fam/beta-2", // Non-native detached attempts retain existing nonempty reported_model check
        );
        let _ = h.backend.finish_exited(attached_prep.key, 0, 2_000);
        h.machine.later(2_100);
        h.step_ticks(8, 200);
        assert_eq!(h.order_state(attached_prep.order), Some(OrderState::Done));
        assert_eq!(h.backend.exec_count(native_prep.key), 0);
        assert_eq!(h.backend.exec_count(hijack_prep.key), 0);
    }
}

#[test]
fn native_job() {
    prove_placement_wait_duplicate_redemption_and_contestants();
    prove_identity_pause_and_tamper_isolation();
    prove_outcome_exact_model_and_unknown_launch();
    prove_pin_isolation_and_attached_unaffected();
}

struct PreparedOrdinary {
    ticket: JobTicket,
    workload_pin: WorkloadPin,
    order: Id,
    key: Id,
}

impl TestHarness {
    fn prepare_and_authorize_ordinary(
        &mut self,
        tag: &str,
        entry_rel: &str,
        entry_hash: ContentHash,
    ) -> PreparedOrdinary {
        let given = tid(&format!("ord-given-{tag}"));
        let task_id: Id = self.seat_done(
            self.lead,
            TASK_PUT,
            &TaskPutArgs {
                origin: format!("ord-task-{tag}"),
                given,
                by: self.lead.person.0,
                to: self.resident.person.0,
                objective: format!("Build ordinary task {tag}"),
            },
            self.place,
        );
        let get_raw: Vec<u8> = match self.seat_call(
            self.lead,
            TASK_GET,
            &DispatchQuery {
                task: task_id,
                dispatch_view: true,
            },
            self.place,
        ) {
            CallAnswer::Done { output, .. } => output,
            other => panic!("tasks.get failed: {other:?}"),
        };
        let (body, len_bytes) = get_raw.split_last_chunk::<4>().unwrap();
        let start = body.len() - u32::from_le_bytes(*len_bytes) as usize;
        let assignment: DispatchSeen = postcard::from_bytes::<Option<DispatchSeen>>(&body[start..])
            .unwrap()
            .expect("dispatch projection");

        let ticket_id = tid(&format!("ord-ticket-{tag}"));
        let reference = format!("ticket:{}", ticket_id.to_hex());
        let request_note: Id = self.seat_done(
            self.lead,
            NOTE_PUT,
            &NotePutArgs {
                origin: format!("ord-req-{tag}"),
                title: format!("request job: {reference}"),
                tags: vec!["request".into(), "request-job".into()],
                text: reference,
                kind_field: Some("observation".into()),
            },
            self.place,
        );

        let cutoff_ms = 30_000u64;
        let grace_ms = 2_000u64;
        let model = "ordinary-local-model".to_string();
        let revision = "rev-1".to_string();
        let rule = "local".to_string();
        let spec = UnitSpec {
            entry: entry_rel.to_string(),
            pin: entry_hash,
            inputs: vec![(self.input_rel.clone(), self.input_hash)],
            tasks: 16,
            grace_ms,
        };
        let workload_pin = WorkloadPin {
            scope_form: UNIT,
            spec: enc(&spec),
            args: vec![
                entry_rel.to_string(),
                model.clone(),
                revision.clone(),
                rule.clone(),
                self.input_rel.clone(),
                hex::encode(&self.input_file_hash),
            ],
            outputs: vec!["RESULT".into(), "VERDICT".into()],
            network: NETWORK_NONE,
            require: vec![],
            request: Request {
                threads: 2,
                memory_mib: 64,
                disk_mib: 128,
                devices: vec![],
                tools: vec![],
                whole_machine: false,
            },
            retry_safe: false,
            resumable: false,
        };
        let workload: WorkloadRef = self.seat_done(
            self.lead,
            gpu_verbs::WORKLOAD_PIN,
            &workload_pin,
            self.place,
        );

        let now = self.machine.now();
        let place_args = PlaceArgs {
            workload: workload.workload,
            request: None,
            cutoff_ms: Some(cutoff_ms),
            limits: Limits {
                machines: vec![self.machine_id],
                ..Limits::default()
            },
            wishes: Wishes::default(),
            class: OrderClass::Normal,
            wait: Wait::Until(Moment(now.saturating_add(cutoff_ms).saturating_add(60_000))),
            retry_on: vec![],
            rent_from: None,
            after: None,
            output_to: Some(request_note),
        };
        let ticket = JobTicket {
            ticket: ticket_id,
            target: ReturnPath {
                place: self.place,
                lead: self.lead.person.0,
                carrier: self.carrier.person.0,
                room: self.room,
                request: request_note,
                task: task_id,
                dispatch: given,
                attempt: None,
                grant: self.lead_grant,
            },
            assignment,
            need: "source".into(),
            prompt: format!("execute ordinary order {tag}"),
            difficulty: Difficulty::Hardest,
            deliverable: "RESULT".into(),
            budget: cutoff_ms.div_ceil(1_000),
            unit: "second".into(),
            deadline: Moment(now.saturating_add(cutoff_ms).saturating_add(120_000)),
            entry: entry_rel.to_string(),
            inputs: vec![(self.input_rel.clone(), self.input_file_hash)],
            model,
            revision,
            rule,
            verdict_file: "VERDICT".into(),
            recipient: self.lead.person.0,
            order: place_args,
        };
        let auth_ticket: Id =
            self.seat_done(self.lead, gpu_verbs::ORDER_AUTHORIZE, &ticket, self.place);
        assert_eq!(auth_ticket, ticket.ticket);

        let order = native_job::order_id_for_ticket(&ticket);
        let key = native_job::attempt_key_for(order, 1);
        PreparedOrdinary {
            ticket,
            workload_pin,
            order,
            key,
        }
    }

    fn redeem_ordinary(&mut self, prep: &PreparedOrdinary) -> OrderOutcome {
        let redemption = Redemption {
            ticket: prep.ticket.ticket,
            request: prep.ticket.target.request,
            expected: Some(prep.ticket.clone()),
        };
        self.seat_done(
            self.carrier,
            gpu_verbs::ORDER_PLACE_BOUND,
            &redemption,
            self.place,
        )
    }

    fn launch_ask_ordinary(&self, prep: &PreparedOrdinary) -> ScopeLaunch {
        ScopeLaunch {
            key: prep.key,
            scope_form: prep.workload_pin.scope_form.clone(),
            spec: prep.workload_pin.spec.clone(),
            args: prep.workload_pin.args.clone(),
            request: prep.workload_pin.request.clone(),
            devices: vec![],
            cutoff_at: Some(Moment(self.machine.now() + 30_000)),
            require: vec![],
            network: NETWORK_NONE,
            outputs: prep.workload_pin.outputs.clone(),
        }
    }

    fn write_ordinary_outputs(&self, key: Id, result_text: &str, verdict: &str) {
        let dir = self.scope.scratch.join(key.to_hex());
        fs::create_dir_all(&dir).expect("scratch attempt dir");
        fs::write(dir.join("RESULT"), result_text.as_bytes()).expect("write RESULT");
        fs::write(dir.join("VERDICT"), format!("{verdict}\n")).expect("write VERDICT");
    }
}

#[test]
fn non_canonical_pin_spelling_isolated() {
    // 1. Multi-component reserved native pin ("bin/native_worker"): non-canonical plain spellings
    //    are recognized as reserved pins and refused on ordinary non-`plan-v1:` orders, while an
    //    unreserved ordinary entry on the same scope continues to quote, launch, and complete.
    {
        let mut h = TestHarness::new("non-canon-multi", true);
        let revs = vec![(h.place, h.rev_place)];

        let native_prep = h.prepare_and_authorize(
            "nc-multi-native",
            &h.native_entry_rel.clone(),
            h.native_entry_hash,
            None,
            revs,
        );
        // Strict bind validation continues to reject non-canonical spec.entry spellings.
        let mut bad_bind = native_prep.bind_req.clone();
        bad_bind.spec.entry = "bin//native_worker".into();
        assert_eq!(
            native_job::bind(&h.scope, &bad_bind),
            Err(NativeError::Invalid)
        );

        let _ = native_job::bind(&h.scope, &native_prep.bind_req).expect("bind multi-component");
        for reserved in [
            "bin/native_worker",
            "bin//native_worker",
            "bin/./native_worker",
            "bin/native_worker/",
            "bin/native_worker/.",
        ] {
            assert!(
                native_job::is_native_pin(&h.scope, reserved).unwrap(),
                "expected is_native_pin=true for {reserved:?}"
            );
        }
        for not_reserved in [
            "/bin/native_worker",
            "../bin/native_worker",
            "./bin/native_worker",
            "",
        ] {
            assert!(
                !native_job::is_native_pin(&h.scope, not_reserved).unwrap(),
                "expected is_native_pin=false for {not_reserved:?}"
            );
        }

        let bad_spellings = [
            ("dbl-slash", "bin//native_worker"),
            ("mid-dot", "bin/./native_worker"),
            ("trail-slash", "bin/native_worker/"),
            ("trail-dot", "bin/native_worker/."),
        ];
        let mut refused_orders = Vec::new();
        for (tag, spelling) in bad_spellings {
            let ord = h.prepare_and_authorize_ordinary(tag, spelling, h.native_entry_hash);
            let _ = h.redeem_ordinary(&ord);
            refused_orders.push((tag, ord));
        }

        h.step_ticks(6, 100);
        assert_eq!(
            h.read_line().held,
            0,
            "zero ComputeSeconds held on refusals"
        );
        assert_eq!(
            h.read_line().spent,
            0,
            "zero ComputeSeconds spent on refusals"
        );

        for (tag, ord) in &refused_orders {
            let ask = h.launch_ask_ordinary(ord);
            assert_eq!(h.backend.exec_count(ord.key), 0, "zero execs for {tag}");
            let err = h
                .call_meter_quote(h.lead.person.0, &ask)
                .expect_err("meter_quote must refuse non-canonical reserved pin");
            assert_eq!(err.word, gpu_words::INVALID_BINDING);
            assert_eq!(
                err.why,
                "reserved native entry pin cannot run on the ordinary path"
            );
            assert_eq!(
                h.send_direct_launch(&format!("nc-direct-{tag}"), &ask),
                SendOutcome::Failed {
                    why: "reserved native entry pin cannot run on the ordinary path".into(),
                }
            );
            assert_eq!(h.backend.exec_count(ord.key), 0);
            assert_eq!(
                h.order_state(ord.order),
                Some(OrderState::GivenUp {
                    why: gpu_words::INVALID_BINDING,
                })
            );
        }
        assert_eq!(h.read_line().held, 0);
        assert_eq!(h.read_line().spent, 0);

        // Unrelated unreserved ordinary entry on the same scope quotes, launches, and completes.
        let ok_entry = h.attached_entry_rel.clone();
        assert!(!native_job::is_native_pin(&h.scope, &ok_entry).unwrap());
        let ok_ord =
            h.prepare_and_authorize_ordinary("nc-multi-ordinary", &ok_entry, h.attached_entry_hash);
        let _ = h.redeem_ordinary(&ok_ord);
        h.step_ticks(6, 100);

        let ok_ask = h.launch_ask_ordinary(&ok_ord);
        let quote = h
            .call_meter_quote(h.lead.person.0, &ok_ask)
            .expect("unreserved ordinary entry quotes");
        assert!(quote.request.hold.amount > 0);
        assert_eq!(h.backend.exec_count(ok_ord.key), 1);

        h.write_ordinary_outputs(ok_ord.key, "ordinary multi output\n", "passed");
        let _ = h.backend.finish_exited(ok_ord.key, 0, 2_000);
        h.machine.later(2_100);
        h.step_ticks(8, 200);
        assert_eq!(h.order_state(ok_ord.order), Some(OrderState::Done));
        for (_, ord) in &refused_orders {
            assert_eq!(h.backend.exec_count(ord.key), 0);
        }
    }

    // 2. Single-component reserved native pin ("worker" at <mirror>/worker): "worker/" and
    //    "worker/." are recognized as reserved pins and refused on ordinary non-`plan-v1:` orders,
    //    while an unreserved ordinary entry on the same scope still quotes, launches, and completes.
    {
        let mut h = TestHarness::new("non-canon-single", true);
        let revs = vec![(h.place, h.rev_place)];

        let worker_bytes = b"#!/bin/sh\n# inert single-component native worker\n";
        fs::write(h.scope.mirror.join("worker"), worker_bytes).expect("write mirror/worker");
        let worker_hash = ContentHash::of(worker_bytes);

        let native_prep =
            h.prepare_and_authorize("nc-single-native", "worker", worker_hash, None, revs);
        let _ = native_job::bind(&h.scope, &native_prep.bind_req).expect("bind single-component");

        for reserved in ["worker", "worker/", "worker/."] {
            assert!(
                native_job::is_native_pin(&h.scope, reserved).unwrap(),
                "expected is_native_pin=true for {reserved:?}"
            );
        }
        for not_reserved in ["/worker", "../worker", "./worker", ""] {
            assert!(
                !native_job::is_native_pin(&h.scope, not_reserved).unwrap(),
                "expected is_native_pin=false for {not_reserved:?}"
            );
        }

        let ord_dot = h.prepare_and_authorize_ordinary("single-dot", "worker/.", worker_hash);
        let ord_slash = h.prepare_and_authorize_ordinary("single-slash", "worker/", worker_hash);
        let _ = h.redeem_ordinary(&ord_dot);
        let _ = h.redeem_ordinary(&ord_slash);

        h.step_ticks(6, 100);
        assert_eq!(
            h.read_line().held,
            0,
            "zero ComputeSeconds held on refusals"
        );
        assert_eq!(
            h.read_line().spent,
            0,
            "zero ComputeSeconds spent on refusals"
        );

        for (tag, ord) in [("single-dot", &ord_dot), ("single-slash", &ord_slash)] {
            let ask = h.launch_ask_ordinary(ord);
            assert_eq!(h.backend.exec_count(ord.key), 0, "zero execs for {tag}");
            let err = h
                .call_meter_quote(h.lead.person.0, &ask)
                .expect_err("meter_quote must refuse single-component non-canonical pin");
            assert_eq!(err.word, gpu_words::INVALID_BINDING);
            assert_eq!(
                err.why,
                "reserved native entry pin cannot run on the ordinary path"
            );
            assert_eq!(
                h.send_direct_launch(&format!("nc-direct-{tag}"), &ask),
                SendOutcome::Failed {
                    why: "reserved native entry pin cannot run on the ordinary path".into(),
                }
            );
            assert_eq!(h.backend.exec_count(ord.key), 0);
            assert_eq!(
                h.order_state(ord.order),
                Some(OrderState::GivenUp {
                    why: gpu_words::INVALID_BINDING,
                })
            );
        }
        assert_eq!(h.read_line().held, 0);
        assert_eq!(h.read_line().spent, 0);

        // Unrelated unreserved ordinary entry on the same scope quotes, launches, and completes.
        let ok_entry = h.attached_entry_rel.clone();
        assert!(!native_job::is_native_pin(&h.scope, &ok_entry).unwrap());
        let ok_ord = h.prepare_and_authorize_ordinary(
            "nc-single-ordinary",
            &ok_entry,
            h.attached_entry_hash,
        );
        let _ = h.redeem_ordinary(&ok_ord);
        h.step_ticks(6, 100);

        let ok_ask = h.launch_ask_ordinary(&ok_ord);
        let quote = h
            .call_meter_quote(h.lead.person.0, &ok_ask)
            .expect("unreserved ordinary entry quotes");
        assert!(quote.request.hold.amount > 0);
        assert_eq!(h.backend.exec_count(ok_ord.key), 1);

        h.write_ordinary_outputs(ok_ord.key, "ordinary single output\n", "passed");
        let _ = h.backend.finish_exited(ok_ord.key, 0, 2_000);
        h.machine.later(2_100);
        h.step_ticks(8, 200);
        assert_eq!(h.order_state(ok_ord.order), Some(OrderState::Done));
        assert_eq!(h.backend.exec_count(ord_dot.key), 0);
        assert_eq!(h.backend.exec_count(ord_slash.key), 0);
    }
}
